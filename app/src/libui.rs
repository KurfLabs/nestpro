//! The Library window and actions: save the open job or its products to the
//! app's own library (library.rs), browse and search it, open jobs and add
//! stored products to the open job.

use crate::design::{self, Tone};
use crate::engine::folderops::Stage;
use crate::library::{Changed, Entry, Kind, Library, Record, Refused, SaveTo};
use crate::libtree::{TreeAct, TreeLook};
use crate::theme::th;
use crate::ui_parts::*;
use crate::App;
use eframe::egui;
use egui::RichText;

struct Removal {
    dir: std::path::PathBuf,
    entry: Entry,
    record: Record,
    from_window: bool,
    // Signature and edit state of the open job, if any, at review time.
    open: Option<(u64, bool)>,
}

#[derive(Default)]
pub struct LibUi {
    pub browser: crate::repeatui::Browser,
    pub open: bool,
    /// 0 jobs, 1 products.
    pub tab: usize,
    pub search: String,
    pub entries: Vec<Entry>,
    /// The exact record and Library shown when the operator chose Delete.
    removal: Option<Removal>,
    removal_error: Option<String>,
    pub loaded: bool,
    /// Library products with their parts, for the Add product menu.
    pub products: Vec<(Entry, crate::nest::Part)>,
    /// The Library folder `products` were read from: only parts read from
    /// the Library in use now are kept after an own save.
    pub products_dir: Option<std::path::PathBuf>,
    /// Search text in the Add product menu.
    pub part_search: String,
    /// Show library parts of every material and thickness, not only the job's.
    pub part_all: bool,
    /// A save the Library refused because someone else saved it since it was
    /// read, waiting for this user's choice (LB9).
    pub question: Option<SaveQuestion>,
    /// Overwrite was chosen: the open job's next save replaces this save of
    /// its record, their stock booking included (LB9). Nothing in the job
    /// changes until that save is under the write lock.
    pub overwrite: Option<Changed>,
    /// The Library's job folders (JX10), shown in the Library section, with
    /// what is cut or being named there; `reveal_all` opens out every folder
    /// (for screenshots).
    pub jobs: FolderView,
    pub reveal_all: bool,
    /// The Library's part folders (JX18), shown in the Library window's
    /// Products tab, with what is cut or being named there.
    pub parts: FolderView,
    /// Why the Library can't be listed (LB11, LB12): its folder can't be
    /// reached or holds no Library. The lists say this instead of looking
    /// empty.
    pub error: Option<String>,
    /// Which recent job files are still there, as last looked at.
    pub recent: RecentLook,
}

/// Which of the recent job files are still where they were saved, for the
/// Job Explorer's Recent job files. A new list is looked at at once; the
/// same list is looked at again about once a second, in the background, so a
/// shared drive that is slow or down never holds the window up.
#[derive(Default)]
pub struct RecentLook {
    paths: Vec<String>,
    modified: Vec<Option<u64>>,
    at: Option<std::time::Instant>,
    looking: Option<(Vec<String>, std::thread::JoinHandle<Vec<Option<u64>>>)>,
}

/// How long a look at the recent job files is kept before the next.
const RECENT_LOOK_AGAIN: std::time::Duration = std::time::Duration::from_secs(1);

/// One lookup per path supplies both its availability and the file date
/// used by Open job. A file with no modification date still opens.
fn recent_times(paths: &[String]) -> Vec<Option<u64>> {
    paths.iter().map(|path| {
        let meta = std::fs::metadata(path).ok()?;
        let stamp = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        Some(stamp.map_or(0, |t| t.as_secs()))
    }).collect()
}

impl RecentLook {
    /// Is each of `paths` there? A look in the background asks `wake` for
    /// a new frame when it's done, so what it found is shown at once.
    pub fn there(&mut self, paths: &[String], wake: Option<&egui::Context>) -> Vec<bool> {
        self.modified(paths, wake).iter().map(Option::is_some).collect()
    }

    pub fn modified(&mut self, paths: &[String], wake: Option<&egui::Context>) -> &[Option<u64>] {
        if self.looking.as_ref().is_some_and(|(_, h)| h.is_finished()) {
            let (asked, h) = self.looking.take().unwrap();
            if let Ok(there) = h.join()
                && asked == paths
                && self.paths == paths
            {
                self.modified = there;
            }
        }
        if self.paths != paths || self.at.is_none() {
            self.paths = paths.to_vec();
            self.modified = recent_times(paths);
            self.at = Some(std::time::Instant::now());
            self.looking = None;
        } else if self.looking.is_none() && self.at.is_some_and(|t| t.elapsed() >= RECENT_LOOK_AGAIN) {
            let asked = paths.to_vec();
            let p = asked.clone();
            let wake = wake.cloned();
            self.looking = Some((
                asked,
                std::thread::spawn(move || {
                    let there = recent_times(&p);
                    if let Some(ctx) = wake {
                        ctx.request_repaint();
                    }
                    there
                }),
            ));
            self.at = Some(std::time::Instant::now());
        }
        &self.modified
    }
}

/// Job files saved on a different platform keep their path separators.
pub(crate) fn recent_name(path: &str) -> (&str, &str) {
    let (dir, file) = path.rsplit_once(['/', '\\']).unwrap_or(("", path));
    (dir, std::path::Path::new(file).file_stem().and_then(|n| n.to_str()).unwrap_or(file))
}

/// What an open job read from the Library (LB7): the revision of its
/// record, and the record and revision of each library part in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LibRead {
    pub revision: u64,
    /// BK12: the shop's restore generation the job was read or saved in.
    pub restore: u64,
    pub parts: std::collections::BTreeMap<String, Record>,
    pub repeats: crate::engine::repeats::Links,
}

/// One of the decisions available for a specific Library conflict.
struct SaveChoice {
    label: &'static str,
    detail: &'static str,
    tone: Tone,
    apply: fn(&mut App),
}

impl SaveChoice {
    fn new(label: &'static str, detail: &'static str, tone: Tone, apply: fn(&mut App)) -> Self {
        Self { label, detail, tone, apply }
    }
}

/// A save someone else's newer save stopped (LB7), and what it asks (LB9).
#[derive(Clone, Debug, PartialEq)]
pub enum SaveQuestion {
    /// The open job: Reload theirs, Save mine as a copy, or Overwrite.
    Job(Changed),
    /// The job's part `part` (its index): Keep theirs, Overwrite, or Save
    /// mine under a new name. `added`: the job's part was added from that
    /// library part (else it only has its name).
    Part { part: usize, changed: Changed, added: bool },
    /// An open job with unsaved changes here that someone else saved since
    /// it was opened, found by a refresh (LB15): Reload theirs, Keep mine,
    /// or Save mine as a copy.
    Theirs(Changed),
}

/// A job, part or folder in one of the Library's trees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibItem {
    /// A saved job, by its record number.
    Job(u64),
    /// A library part, by its record number.
    Part(u64),
    Folder(u64),
}

impl LibItem {
    /// The record `id` of a `kind` tree.
    pub fn record(kind: Kind, id: u64) -> LibItem {
        match kind {
            Kind::Job => LibItem::Job(id),
            Kind::Product => LibItem::Part(id),
        }
    }
}

/// One of the Library's folder trees as this window shows it: the tree as
/// last read, what is cut waiting for Paste (JX14), the folder whose name is
/// being typed, and the folders to open out next time it's drawn.
#[derive(Clone, Default)]
pub struct FolderView {
    pub tree: crate::folders::Tree,
    pub cut: Option<LibItem>,
    pub edit: Option<(u64, String)>,
    pub reveal: Vec<u64>,
    /// Scroll to the job just moved even when a different job is active.
    pub focus: Option<u64>,
}

impl LibUi {
    /// The jobs' (JX10) or the parts' (JX18) folder tree as last read.
    pub fn tree_of(&self, kind: Kind) -> &crate::folders::Tree {
        match kind {
            Kind::Job => &self.jobs.tree,
            Kind::Product => &self.parts.tree,
        }
    }

    /// The jobs' or the parts' tree view, to change.
    pub fn view(&mut self, kind: Kind) -> &mut FolderView {
        match kind {
            Kind::Job => &mut self.jobs,
            Kind::Product => &mut self.parts,
        }
    }

    /// A library part's folder, as the parts tree shows it (JX20): its path,
    /// "" at the top.
    pub fn part_folder(&self, id: u64) -> String {
        self.parts.tree.path(self.parts.tree.folder_of(id))
    }
}

/// The Library can't be listed (LB11, LB12): the message naming the folder,
/// then Try again and the Settings page. Returns (Try again, Settings) clicks.
pub fn unreachable_note(ui: &mut egui::Ui, msg: &str) -> (bool, bool) {
    let mut out = (false, false);
    design::message(ui, Tone::Warning, msg);
    ui.horizontal_wrapped(|ui| {
        out.0 = ui.button("Try again").on_hover_text("Look for the Library again").clicked();
        out.1 = ui.button("Library folder…").on_hover_text("Settings → Folders: where the Library is").clicked();
    });
    out
}

/// The folder a Library folder setting names (empty: the default one on
/// this PC).
pub fn library_dir_of(setting: &str) -> std::path::PathBuf {
    if setting.trim().is_empty() { crate::library::default_dir() } else { std::path::PathBuf::from(setting.trim()) }
}

impl App {
    pub fn library_dir(&self) -> std::path::PathBuf {
        library_dir_of(&self.cfg.library_dir)
    }

    /// Point the Library at a folder picked in Settings (LB12). A folder that
    /// holds a Library is used at once. Any other (new, empty, not there yet,
    /// or on a share that's down) is asked about first: the Library stays
    /// where it was until the answer is yes.
    pub fn pick_library_folder(&mut self, setting: String) {
        let setting = setting.trim().to_string();
        if setting == self.cfg.library_dir.trim() {
            return;
        }
        let dir = library_dir_of(&setting);
        if crate::library::holds_library(&dir) {
            self.cfg.library_dir = setting;
            self.library_folder_changed();
            self.status = format!("The Library is now the one on {}.", dir.display());
        } else {
            self.lib_new_ask = Some(setting);
        }
    }

    /// Yes: make a new, empty Library in the folder asked about, and use it
    /// (LB12). If it can't be made, the Library stays where it was.
    pub fn confirm_new_library(&mut self) {
        let Some(setting) = self.lib_new_ask.take() else { return };
        let dir = library_dir_of(&setting);
        match crate::library::create(&dir) {
            Ok(()) => {
                self.cfg.library_dir = setting;
                self.library_folder_changed();
                self.status = format!("A new, empty Library was made on {}. Every PC that shares it picks this same folder.", dir.display());
            }
            Err(e) => self.status = format!("{e} The Library stays on {}.", self.library_dir().display()),
        }
    }

    /// No: nothing is made, and the Library stays where it was (LB12).
    pub fn cancel_new_library(&mut self) {
        if self.lib_new_ask.take().is_some() {
            self.status = format!("No new Library made. The Library stays on {}.", self.library_dir().display());
        }
    }

    /// The question before a new Library is made in a folder picked in
    /// Settings (LB12).
    pub fn new_library_window(&mut self, ctx: &egui::Context) {
        let Some(setting) = self.lib_new_ask.clone() else { return };
        let dir = library_dir_of(&setting);
        let what = if !crate::library::reachable(&dir) {
            format!("There's no folder {} yet.", dir.display())
        } else if std::fs::read_dir(&dir).map_or(false, |mut d| d.next().is_none()) {
            format!("{} is empty: there's no Library in it.", dir.display())
        } else {
            format!("{} holds other files, but no Library.", dir.display())
        };
        let said = crate::widgets::ask(ctx, "new_library_question", "Make a new Library?", 520.0, "Make a new Library", &format!("Cancel — keep the Library on {}", self.library_dir().display()), |ui| {
            ui.label(RichText::new(what).color(th().text_strong));
            ui.add_space(6.0);
            ui.label(RichText::new("Make a new, empty Library there? Every programming PC that should share it then picks this same folder.").color(th().text));
            ui.add_space(4.0);
            ui.label(RichText::new("If the shop's Library is somewhere else, or on a share that can't be reached just now, cancel and pick that folder instead.").size(11.5).color(th().text_dim));
        });
        match said {
            Some(true) => self.confirm_new_library(),
            Some(false) => self.cancel_new_library(),
            None => {}
        }
    }

    /// The name shown in brackets in the title bar, as the original shows its
    /// database there: the library folder's name.
    pub fn db_label(&self) -> String {
        self.library_dir().file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Library".into())
    }

    /// The Library, as whoever works at this window (LB5).
    /// Holds are judged by what this window has seen of them (CU7).
    pub fn library(&self) -> Result<Library, String> {
        Library::open(&self.library_dir(), &self.who, &self.clock).map(|l| l.watching(&self.inuse.watch))
    }

    /// The Library to save to; None, with the reason on the status line,
    /// when it can't be opened.
    fn library_for_save(&mut self) -> Option<Library> {
        self.library().map_err(|e| self.status = format!("Couldn't save to the library: {e}")).ok()
    }

    pub fn lib_refresh(&mut self) {
        self.lib_refresh_with(false, &[]);
    }

    /// `lib_refresh` after this window's own save or delete: a library part
    /// whose list line is the same as when it was last read is kept as read,
    /// the others are read again (as the timed refresh's quick check does).
    /// The parts this save wrote (`written`) are always read again: a part
    /// saved twice in one second can keep its list line with a new shape or
    /// technology. Refresh, Rescan and Try again read them all
    /// (`lib_refresh`): a file replaced by hand or a restored backup keeps
    /// its list line.
    pub fn lib_refresh_kept(&mut self, written: &[u64]) {
        self.lib_refresh_with(true, written);
    }

    fn lib_refresh_with(&mut self, keep: bool, written: &[u64]) {
        match self.library() {
            Ok(l) => {
                self.libui.entries = l.entries();
                self.lib_reload_tree(&l);
                let keep = keep && self.libui.products_dir.as_ref() == Some(&l.dir);
                let mut old: std::collections::HashMap<u64, (Entry, crate::nest::Part)> = if keep { std::mem::take(&mut self.libui.products).into_iter().map(|p| (p.0.id, p)).collect() } else { Default::default() };
                self.libui.products = self
                    .libui
                    .entries
                    .iter()
                    .filter(|e| e.kind == Kind::Product)
                    .filter_map(|e| match old.remove(&e.id) {
                        Some(p) if p.0 == *e && !written.contains(&e.id) => Some(p),
                        // A part whose file can't be read is left out.
                        _ => l.load_product(e.id).ok().map(|pf| (e.clone(), pf.part)),
                    })
                    .collect();
                self.libui.products.sort_by(|a, b| b.0.updated.cmp(&a.0.updated));
                self.libui.products_dir = Some(l.dir.clone());
                self.libui.error = None;
                // Which jobs other PCs have in use, for the lists (CU10).
                self.look_at_holds();
            }
            // The lists show the Library as unreachable, not empty (LB11).
            // Not tried again every frame (a share that's down can take
            // seconds to answer): Try again, or another folder, looks again.
            Err(e) => {
                self.libui.entries.clear();
                self.libui.products.clear();
                self.libui.products_dir = None;
                self.libui.error = Some(e);
            }
        }
        self.libui.loaded = true;
        // Settings → Materials looks again whether its list can be changed (MA21).
        self.setui.mat_recheck = true;
    }

    /// Look for the Library again (Try again).
    pub fn lib_retry(&mut self) {
        // LB18: asked again now, not only by the look in the background.
        crate::library::look_again(&self.library_dir());
        self.lib_refresh();
        if let Some(e) = &self.libui.error {
            self.status = e.clone();
        }
    }

    pub(crate) fn current_jobfile(&mut self) -> crate::jobfile::JobFile {
        self.store_job();
        crate::jobfile::JobFile {
            week: self.jobs.get(self.cur_job).map_or(String::new(), |j| j.week.clone()),
            parts: self.parts.clone(),
            sheets: self.result.sheets.clone(),
            formats: self.result.formats.clone(),
            held: self.held.clone(),
            cut_lines: self.cut_lines.clone(),
            method: self.result.method.clone(),
            manual_cuts: self.manual_cuts.clone(),
            stale: self.stale,
            zoned: self.zoned,
            // The window books the stock on every save (stock_on_save).
            booked: true,
            erp: self.erp_job.clone(),
            review: self.review.clone(),
            library: self.job_lib_id.map(|id| Record { id, revision: self.lib_read.revision, restore: self.lib_read.restore }),
            // The library parts it read, and at which revision (LB7).
            library_parts: self.lib_read.parts.clone(),
            repeats: self.lib_read.repeats.clone(),
            material_name: crate::engine::material::read_name(self.spec.material, &self.job_material_names),
            tube_parts: self.jobs.get(self.cur_job).map_or_else(Vec::new, |j| j.tube_parts.clone()),
            bar_plan: self.jobs.get(self.cur_job).and_then(|j| j.bar_plan.clone()),
            ..crate::jobfile::JobFile::new_job(&self.job_name, self.spec.clone())
        }
    }

    /// Another library folder: the open jobs' record numbers belong to the old
    /// one, so saving would replace whatever has that number in the new one.
    /// They become new records there.
    /// Read the material list again from where it lives (MA14); while it
    /// can't be read the list in use stays (`first`: this PC's settings seed
    /// it, MA15).
    /// Returns why the list couldn't be read, or this PC's materials couldn't
    /// join it, when so (SH10 shows it after joining a shop).
    pub fn reload_materials(&mut self, first: bool) -> Option<String> {
        let pc_dir = crate::settings::AppSettings::file().parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        let dir = self.library_dir();
        let lib = crate::library::Library::at(&dir, &self.who, &self.clock);
        // A screenshot run writes to no Library: it never joins one.
        let by = || lib.saved();
        let shot = self.shot_mode_now();
        let cfg = self.cfg.clone();
        let mut failed = None;
        let joined = self.install_materials(|| match crate::engine::load_materials(&dir, &pc_dir, &cfg, first, (!shot).then_some(&by as &dyn Fn() -> crate::shared::Saved)) {
            Ok(j) => j,
            Err(e) => {
                failed = Some(e);
                None
            }
        });
        if let Some(n) = &joined {
            self.status = n.note();
        }
        failed
    }

    /// Every new material list this window answers from goes in through
    /// here (`put` installs it: read again, joined, or as Save materials or
    /// Add stored it), so the open jobs follow it. MA34: whether each open
    /// job's material was in the list before is taken before `put`; one
    /// that wasn't is found again by the name it came with, never by its
    /// number, which the new list may give another material. MA28: one that
    /// was keeps its number (the Library's when this PC's list joined it).
    pub(crate) fn install_materials(&mut self, put: impl FnOnce() -> Option<crate::materials::JoinedNow>) -> Option<crate::materials::JoinedNow> {
        let known = crate::engine::material::exists(self.spec.material);
        let known_jobs: Vec<bool> = self.jobs.iter().map(|j| crate::engine::material::exists(j.spec.material)).collect();
        let joined = put();
        relist(&mut self.spec.material, &mut self.job_material_names, joined.as_ref(), known);
        for (j, known) in self.jobs.iter_mut().zip(known_jobs) {
            relist(&mut j.spec.material, &mut j.material_names, joined.as_ref(), known);
        }
        joined
    }

    /// MA30: while the open job's material isn't in the list, a notice over
    /// the sheet names it and offers to add it; the job keeps its material
    /// until another is picked. Closed, it stays closed for that job and
    /// material while the window runs; the field still shows `?`.
    pub fn unknown_material_card(&mut self, ctx: &egui::Context) {
        let id = self.spec.material;
        let read = crate::engine::material::read_name(id, &self.job_material_names);
        let Some(note) = crate::engine::material::unknown_note(id, &read) else { return };
        let closed = egui::Id::unique(("unknown_material_closed", self.job_name.clone(), id));
        if ctx.data(|d| d.get_temp::<bool>(closed)).unwrap_or(false) {
            return;
        }
        let name = read.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut add = false;
        let top = 70.0 + crate::ui_parts::RIBBON_H;
        let close = crate::widgets::top_note(ctx, "unknown_material", top, th().warn_bg, th().warn_fg, RichText::new("⚠ Unknown material").strong().color(th().warn_fg), RichText::new(&note).color(th().text), "Close this note (the material stays unknown: pick one on the Sheet tab)", |ui| {
            // A material that can't be told (MA31): adding one by
            // that name wouldn't say which; pick one instead.
            if !name.is_empty() && !crate::engine::material::cant_tell(id, &name) {
                add = design::named_button(ui, "Add material", &format!("Add {name} to the list")).on_hover_text("Adds it to the material list, based on mild steel (0010) until you set its standard and values in Settings → Materials").clicked();
            }
        });
        if add {
            self.add_job_material(&name);
        }
        if close {
            ctx.data_mut(|d| d.insert_temp(closed, true));
        }
    }

    /// Screenshots: the `--library-dir=` a demo for `flag` fills, when it is
    /// a new, empty folder; else None, said on the status line.
    pub(crate) fn demo_library_dir(&mut self, flag: &str) -> Option<std::path::PathBuf> {
        let dir = self.library_dir();
        if self.cfg.library_dir.is_empty() || dir == crate::library::default_dir() || crate::library::holds_library(&dir) {
            self.status = format!("{flag} needs --library-dir= set to a new, empty folder");
            return None;
        }
        Some(dir)
    }

    /// Screenshots: this job as a new library job `name` in folder Acme.
    pub(crate) fn demo_job(&mut self, name: &str) -> crate::jobfile::JobFile {
        let mut j = self.current_jobfile();
        j.name = name.into();
        j.week = "Acme".into();
        j.library = None;
        j.held.clear();
        j
    }

    /// Screenshots (`--unknown-material` with `--library-dir=` a new, empty
    /// folder): a made-up job from elsewhere, DEMO-904 in DEMO 904L
    /// (material 41), which the list has by neither number nor name, opened
    /// with its notice (MA30).
    pub fn demo_unknown_material(&mut self) {
        let Some(dir) = self.demo_library_dir("--unknown-material") else { return };
        let r = (|| -> Result<std::path::PathBuf, String> {
            crate::library::create(&dir)?;
            self.reload_materials(false);
            let mut j = self.demo_job("DEMO-904");
            j.spec.material = 41;
            j.material_name = "DEMO 904L".into();
            let path = dir.join("DEMO-904.snjob");
            crate::jobfile::save(&path, &j)?;
            Ok(path)
        })();
        match r {
            Ok(path) => self.open_job_file(&path),
            Err(e) => self.status = e,
        }
    }

    /// MA30: add the open job's unknown material to the list, as it is named
    /// there, and give the job that material.
    pub fn add_job_material(&mut self, name: &str) {
        let (home, pc_dir) = self.material_home();
        let lib = crate::library::Library::at(&self.library_dir(), &self.who, &self.clock);
        let m = crate::engine::material::for_unknown(name);
        match crate::materials::apply(&home, &pc_dir, &self.cfg, || lib.saved(), &lib, &[crate::engine::materialedit::Change::Add(m)], &[]) {
            Ok((_, l)) => {
                // MA30: the job takes it, found by its name (MA34).
                self.install_materials(|| {
                    crate::engine::material::install(l);
                    None
                });
                self.status = format!("Added {name} to the material list, based on mild steel (0010): set its standard and values in Settings → Materials.");
                self.refresh();
            }
            Err(e) => self.status = format!("{name} wasn't added: {e}"),
        }
    }

    /// Returns why the new Library's material list couldn't be read or
    /// joined, when so.
    pub fn library_folder_changed(&mut self) -> Option<String> {
        // The materials are the new Library's (MA14).
        let failed = self.reload_materials(false);
        self.setui.mat_recheck = true;
        // The holds belong to the old Library: let go of them there (CU5).
        self.release_holds();
        self.inuse.watch.done_with_all();
        self.inuse = crate::inuseui::InUseUi { watch: self.inuse.watch.clone(), ..Default::default() };
        self.libui.loaded = false;
        // The Sheet stock window lists the new Library's stock (LB12).
        self.stockui.loaded = false;
        self.stockui.sel = None;
        self.job_lib_id = None;
        self.pending_job_move = None;
        self.reveal_job = true;
        self.lib_read = Default::default();
        // Undo may bring back a design, never a link to the previous Library.
        for step in self.undo.iter_mut().chain(&mut self.redo) {
            step.library_parts.clear();
            step.repeats.clear();
        }
        self.libui.question = None;
        self.libui.overwrite = None;
        // What auto-refresh saw was the old Library's (LB14).
        self.autorefresh.forget();
        for j in &mut self.jobs {
            j.lib_id = None;
            j.library_sig = None;
            j.lib_read = Default::default();
            // Its folder's number is the old Library's too (JX15).
            j.lib_folder = None;
        }
        // A cut, or a name being typed, belongs to the old Library's tree.
        self.libui.jobs = FolderView { tree: std::mem::take(&mut self.libui.jobs.tree), ..Default::default() };
        self.libui.parts = Default::default();
        failed
    }

    /// Where the open job saves to in the Library: over its record as it was
    /// read, or a new record.
    fn job_save_to(&self) -> SaveTo {
        self.job_lib_id.map_or(SaveTo::New, |id| {
            // Overwrite (LB9) goes over their save as the question saw it.
            let (revision, restore) = self.libui.overwrite.as_ref().filter(|o| o.id == id).map_or((self.lib_read.revision, self.lib_read.restore), |o| (o.revision, o.restore));
            SaveTo::Read(Record { id, revision, restore })
        })
    }

    /// A save that stopped before Overwrite changed any stock: the job is as
    /// it was, and the question is back (LB9, LB13).
    fn overwrite_not_done(&mut self) {
        if let Some(c) = self.libui.overwrite.take().filter(|c| Some(c.id) == self.job_lib_id) {
            self.libui.question = Some(SaveQuestion::Job(c));
        }
    }

    /// Save to library refused because the Library can't be reached (LB11):
    /// the lists say so, and the open job stays as it is, unsaved, and open
    /// (LB13).
    fn library_save_unreachable(&mut self, e: String) {
        self.libui.error = Some(e.clone());
        self.status = format!("Couldn't save to the library: {e} Nothing was saved to it; Save job keeps a copy in a file on this PC.");
    }

    /// Save the open job into the library (over its record if it came from
    /// there). When someone else saved that record since it was read, nothing
    /// is saved and the window asks what to do (LB7, LB9): before remnants
    /// are named, and under the write lock before any stock is booked (LB8).
    pub fn save_job_to_library(&mut self) {
        self.save_library_job(None);
    }

    /// JX23: a normal save updates the record in its current stage. An
    /// explicit move files edited WIP only after the save has succeeded.
    pub(crate) fn save_library_job(&mut self, stage: Option<Stage>) {
        // UP9: a job a newer version saved is never saved by this one.
        if let Some(why) = self.read_only() {
            self.libui.overwrite = None;
            self.status = format!("Not saved to the library: this job is read-only on this PC. {why}");
            return;
        }
        // A Library that can't be reached refuses the save before anything
        // else happens (LB11, LB13).
        let lib = match self.library() {
            Ok(l) => l,
            Err(e) => {
                self.overwrite_not_done();
                return self.library_save_unreachable(e);
            }
        };
        let to = self.job_save_to();
        // Not over a job taken over from this PC, nor under a new name over
        // one someone else has in use (CU9, CU11): asked first, before
        // anything else, and checked again under the write lock. A job
        // opened anyway, or with warn off, saves as usual (CU3).
        if let Some(id) = to.id() {
            if let Err(u) = crate::engine::inuse::may_save_as(&lib, id, &self.job_name) {
                self.ask_in_use(u);
                return;
            }
        }
        if let Err(c) = lib.check(Kind::Job, to) {
            self.ask_about_job(c);
            return;
        }
        if !self.ready_to_save(crate::stockui::SaveTarget::Library { stage }) {
            return;
        }
        crate::shared::pause("library reached");
        // Under the Library's write lock (LB1), held until the job is stored
        // and filed: the revision (LB7), then the name, which no other job may
        // hold (JX16), then the stock (LB8), then the record, a new one going
        // into the folder of the library job it was opened or copied from
        // (JX15). A save refused for either reason takes nothing from stock,
        // and no other PC saves in between. The lock is let go before the
        // lists are read again (LB2).
        let mut stock_note = String::new();
        let name = self.job_name.clone();
        let folder = self.jobs.get(self.cur_job).and_then(|j| j.lib_folder);
        // JX23: keep the save and filing under one write lock. A PC that
        // may save a job opened anyway still can't move someone else's job.
        let change_stage = stage.filter(|&s| to.id().is_some() || s == Stage::Wip);
        let filing = if change_stage.is_some() {
            let lock = match lib.lock() {
                Ok(lock) => lock,
                Err(e) => {
                    self.status = e;
                    return;
                }
            };
            if let Some(id) = to.id() && let Err(u) = crate::engine::inuse::may_change(&lib, id) {
                self.status = format!("{} Close it there before moving it. Nothing was saved.", u.said(&self.clock));
                return;
            }
            Some(lock)
        } else {
            None
        };
        let materials = crate::jobfile::materials(self.spec.material, self.tube_parts());
        let r = lib.save_job_with(to, &name, folder, &materials, || {
            // Overwrite (LB9): their sheets go back to stock and their unused
            // remnants come out, then this job is booked as a new one. Done
            // once: saving again after a failure books only what changed.
            if let Some(o) = self.libui.overwrite.take().filter(|o| Some(o.id) == self.job_lib_id) {
                // BK12: a job a restore took out has no save to give back:
                // what this job booked before the restore isn't trusted
                // either, so its sheets are taken afresh from the stock as
                // restored.
                if !o.gone {
                    let mut theirs = lib.load_job(o.id)?;
                    crate::engine::stockflow::release(&lib, &mut theirs.formats, &mut theirs.held)?;
                }
                crate::engine::stockflow::forget_booking(&mut self.result.formats, &mut self.held);
                // From here the job goes over their save as Overwrite saw it:
                // if storing it fails, saving again finishes it without
                // asking, and gives their sheets back only this once.
                self.lib_read.revision = o.revision;
                self.lib_read.restore = o.restore;
            }
            stock_note = self.stock_on_save();
            Ok(self.current_jobfile())
        });
        let moved = r.as_ref().ok().zip(change_stage).map(|(rec, dest)| {
            crate::folders::change(&lib, Kind::Job, |t, es| dest.assign(t, es, rec.id))
        });
        drop(filing);
        match r {
            Ok(rec) => {
                self.job_lib_id = Some(rec.id);
                self.lib_read.revision = rec.revision;
                self.lib_read.restore = rec.restore;
                self.mark_library_saved(self.cur_job);
                self.lib_refresh_kept(&[]);
                self.reveal_job = true;
                let f = self.libui.jobs.tree.folder_of(rec.id);
                if let Some(j) = self.jobs.get_mut(self.cur_job) {
                    j.lib_folder = Some(f);
                }
                self.status = format!("Saved job {} to the library as {} ({}).{stock_note}", self.job_name, crate::library::auto_ref(Kind::Job, rec.id), self.library_dir().display());
                // Saved over a job taken over from here once it was free again:
                // it's this PC's to hold again. A new record (a copy) is in
                // use now, and held (CU5).
                self.inuse.lost.remove(&rec.id);
                self.sync_holds();
                if let Some(dest) = stage {
                    self.job_search.clear();
                    if let Some(Err(e)) = moved {
                        self.status.push_str(&format!(" Could not move to {}. {}", dest.label(), e.say(Kind::Job, false)));
                    } else {
                        self.job_stage = dest;
                        self.status = format!("{} is now in {} in the Library.{stock_note}", self.job_name, dest.label());
                    }
                }
            }
            Err(Refused::Changed(c)) => self.ask_about_job(c),
            Err(Refused::InUse(u)) => self.ask_in_use(u),
            // Gone since it was found: said the same way, with nothing taken
            // or made (LB11, LB13).
            Err(Refused::Failed(e)) => {
                self.overwrite_not_done();
                match crate::library::usable(&lib.dir) {
                    Err(gone) => self.library_save_unreachable(gone),
                    Ok(()) => self.status = format!("Couldn't save to the library: {e}"),
                }
            }
        }
    }

    /// Reload theirs (LB9): the open job becomes its record as saved now;
    /// this window's changes to it are dropped. The stock isn't touched: the
    /// job holds what their save holds.
    pub fn reload_theirs(&mut self) {
        let Some(c) = self.job_question() else { return };
        let (j, newer) = match self.library().and_then(|l| l.load_job_read(c.id)) {
            Ok(j) => j,
            Err(e) => {
                self.status = format!("Couldn't reload {}: {e}", self.job_name);
                return;
            }
        };
        let cur = self.cur_job;
        let name = if self.jobs.iter().enumerate().any(|(k, o)| k != cur && o.name == j.name) { self.job_name.clone() } else { j.name.clone() };
        let place = self.lib_place(c.id);
        self.jobs[cur] = job_from_library(c.id, name, j, place, newer);
        self.open_job_forced(cur);
        self.mark_library_saved(cur);
        self.lib_refresh();
        self.status = format!("Reloaded {} as {} saved it; your changes were dropped.", self.job_name, c.saved_by(&self.clock));
    }

    /// Save mine as a copy (LB9): the open job is saved as a new job under
    /// the first free name. Like Copy job, the copy takes its own sheets from
    /// stock and stores its own remnants; their job keeps its own.
    pub fn save_mine_as_copy(&mut self) {
        let Some(c) = self.job_question() else { return };
        let theirs = self.job_name.clone();
        if self.save_copy() && !c.gone {
            self.status = format!("{} The original job {theirs} is unchanged.", self.status);
        }
    }

    /// Save the open job as a new job under the first free name (LB9; also
    /// for a job someone else has in use, CU9). Like Copy job, the copy takes
    /// its own sheets from stock and stores its own remnants. Saved or not.
    pub fn save_copy(&mut self) -> bool {
        let Some(lib) = self.library_for_save() else { return false };
        let cur = self.cur_job;
        let open: Vec<String> = self.jobs.iter().enumerate().filter(|(k, _)| *k != cur).map(|(_, j)| j.name.to_lowercase()).collect();
        let theirs = self.job_name.clone();
        self.job_name = lib.free_name(Kind::Job, &theirs, |n| open.contains(&n.to_lowercase()));
        self.job_lib_id = None;
        self.lib_read.revision = 0;
        crate::engine::stockflow::forget_booking(&mut self.result.formats, &mut self.held);
        if let Some(e) = self.erp_job.as_mut() {
            e.work_order = None;
            e.sent = None;
        }
        self.save_job_to_library();
        self.job_lib_id.is_some()
    }

    /// Overwrite (LB9): the open job is saved over their save as it is now
    /// (asked again if someone saves in between). Their sheets go back to
    /// stock and their unused remnants come out; this job's are booked as
    /// new.
    pub fn overwrite_theirs(&mut self) {
        let Some(c) = self.job_question() else { return };
        self.libui.overwrite = Some(c);
        self.save_job_to_library();
    }

    /// The job question being answered, while the open job is still the job
    /// it's about (the window isn't modal: another job may be open by now).
    fn job_question(&mut self) -> Option<Changed> {
        match self.libui.question.take() {
            Some(SaveQuestion::Job(c)) if self.job_lib_id == Some(c.id) => {
                self.libui.overwrite = None;
                Some(c)
            }
            Some(q @ SaveQuestion::Part { .. }) => {
                self.libui.question = Some(q);
                None
            }
            _ => None,
        }
    }

    /// Someone else saved the open job since it was read: nothing was saved;
    /// ask (LB9).
    fn ask_about_job(&mut self, c: Changed) {
        self.libui.overwrite = None;
        self.status = job_changed(&self.job_name, &c, &self.clock);
        self.libui.question = Some(SaveQuestion::Job(c));
    }

    /// Where a library part saved from the open job for the first time goes
    /// (JX19): the part folder named like the job's folder.
    pub fn parts_folder_of_job(&self) -> crate::folders::PartsFolder {
        let j = self.jobs.get(self.cur_job);
        crate::folders::PartsFolder::LikeJob { record: self.job_lib_id, folder: j.and_then(|j| j.lib_folder), week: j.map_or_else(String::new, |j| j.week.clone()) }
    }

    /// "in part folder Acme/2026-11", or "at the top of the part folders".
    fn part_place_words(&self, id: u64) -> String {
        let f = self.libui.part_folder(id);
        if f.is_empty() { "at the top of the part folders".into() } else { format!("in part folder {f}") }
    }

    /// Store the open job's products in the library (group = the job's
    /// folder), each new one in the part folder named like the job's folder
    /// (JX19).
    pub fn add_products_to_library(&mut self) {
        let folder = self.jobs.get(self.cur_job).map_or(String::new(), |j| j.week.clone());
        let to = self.parts_folder_of_job();
        let Some(lib) = self.library().map_err(|e| self.status = e).ok() else { return };
        // PK1: two of the job's parts of one reference would make two
        // library parts of it: refused, as for agents (LIB-4).
        if let Some(two) = crate::engine::same_reference(self.parts.iter().enumerate().map(|(i, p)| (i + 1, p.name.as_str()))) {
            self.status = format!("Library: {two} Give one a new reference or take it out, then add the products again.");
            return;
        }
        let known: Vec<String> = lib.entries().iter().filter(|e| e.kind == Kind::Product).map(|e| e.name.clone()).collect();
        let (mut added, mut skipped, mut last, mut refused) = (0, 0, None, None);
        let mut written = Vec::new();
        for p in &self.parts {
            // A reference already stored is the same product (as in Lantek,
            // PK1): keep the stored one, where it is.
            if known.contains(&p.name) {
                skipped += 1;
                continue;
            }
            match lib.save_product_in(p, &folder, (self.spec.material, &crate::engine::material::read_name(self.spec.material, &self.job_material_names)), self.spec.thickness, SaveTo::New, &to) {
                Ok(rec) => {
                    // The job's part is that library part now, as saved (LB7).
                    self.lib_read.parts.insert(p.name.clone(), rec);
                    added += 1;
                    last = Some(rec.id);
                    written.push(rec.id);
                }
                // Why one wasn't added (a list a newer version wrote, UP7;
                // the share): said, never left out silently.
                Err(e) => {
                    refused.get_or_insert_with(|| (p.name.clone(), e.words(&self.clock)));
                }
            }
        }
        self.lib_refresh_kept(&written);
        let place = last.map_or_else(String::new, |id| format!(" {}", self.part_place_words(id)));
        self.status = format!("Library: {added} product(s) added{place}{}.", if skipped > 0 { format!(", {skipped} already there") } else { String::new() });
        if let Some((name, why)) = refused {
            self.status.push_str(&format!(" Not added: {name} — {why}"));
        }
    }

    /// Save one product (with its technology and texts) to the library,
    /// over the stored one with the same reference (its material and
    /// thickness become this job's, as one Lantek product has one of each).
    /// When that library part was saved by someone else since it was added
    /// to this job, or this job's part never came from it, nothing is saved
    /// and the window asks what to do (LB7, LB9).
    pub fn save_part_to_library(&mut self, i: usize) {
        let Some(lib) = self.library_for_save() else { return };
        let Some(name) = self.parts.get(i).map(|p| p.name.clone()) else { return };
        let to = match lib.find_product(&name) {
            None => SaveTo::New,
            Some(id) => self.lib_read.parts.get(&name).filter(|r| r.id == id).map_or(SaveTo::Unread(id), |r| SaveTo::Read(*r)),
        };
        self.save_part_over(&lib, i, to);
    }

    /// Save the job's part `i` to the library (`to`), and take it as that
    /// library part as saved; or ask, when someone else saved it (LB7).
    fn save_part_over(&mut self, lib: &Library, i: usize, to: SaveTo) {
        let Some(p) = self.parts.get(i).cloned() else { return };
        let folder = self.jobs.get(self.cur_job).map_or(String::new(), |j| j.week.clone());
        // A new part goes into the part folder named like the job's folder,
        // in the same hold of the write lock as the revision check; saving
        // over one never moves it (JX19).
        let into = self.parts_folder_of_job();
        match lib.save_product_in(&p, &folder, (self.spec.material, &crate::engine::material::read_name(self.spec.material, &self.job_material_names)), self.spec.thickness, to, &into) {
            Ok(rec) => {
                self.lib_read.parts.insert(p.name.clone(), rec);
                self.lib_refresh_kept(&[rec.id]);
                let new = to == SaveTo::New;
                self.status = format!(
                    "{} {} as {}{}, {}{}.",
                    if new { "Saved" } else { "Updated" },
                    p.name,
                    crate::library::auto_ref(Kind::Product, rec.id),
                    if p.tech.is_some() { " with its technology" } else { "" },
                    if new { "" } else { "where it was: " },
                    self.part_place_words(rec.id)
                );
            }
            Err(Refused::Changed(mut c)) => {
                // BK12: a removed record only supplies its Library number.
                // Keep the drawing reference that this question must still match.
                if c.gone { c.name = p.name.clone(); }
                let added = !matches!(to, SaveTo::Unread(_));
                self.status = part_changed(&c, added, &self.clock);
                self.libui.question = Some(SaveQuestion::Part { part: i, changed: c, added });
            }
            Err(Refused::Failed(e)) => self.status = format!("Couldn't save to the library: {e}"),
            // Library parts have no in-use state (spec #44): never said.
            Err(r @ Refused::InUse(_)) => self.status = r.words(&self.clock),
        }
    }

    /// The part a part question is about, while the job still has it under
    /// that name.
    fn part_question(&mut self) -> Option<(usize, Changed)> {
        match self.libui.question.take() {
            Some(SaveQuestion::Part { part, changed, .. }) if self.parts.get(part).is_some_and(|p| p.name == changed.name) => Some((part, changed)),
            other => {
                self.libui.question = other.filter(|q| matches!(q, SaveQuestion::Job(_) | SaveQuestion::Theirs(_)));
                None
            }
        }
    }

    /// Keep theirs (LB9): nothing is saved, and the job's part stays as it
    /// is; saving it again asks again.
    pub fn keep_theirs(&mut self) {
        if let Some((_, c)) = self.part_question() {
            self.status = format!("Kept {} in this job. The Library is unchanged.", c.name);
        }
    }

    /// Overwrite (LB9): the job's part replaces theirs, as saved now (asked
    /// again if someone saves it in between).
    pub fn overwrite_part(&mut self) {
        let Some((i, c)) = self.part_question() else { return };
        if let Some(lib) = self.library_for_save() {
            self.save_part_over(&lib, i, SaveTo::Read(c.record()));
        }
    }

    /// Save mine under a new name (LB9): the job's part takes the first free
    /// name ("DEMO-P1 (1)") and is saved as a new library part; theirs stays.
    pub fn save_part_under_new_name(&mut self) {
        let Some((i, c)) = self.part_question() else { return };
        let Some(lib) = self.library_for_save() else { return };
        let names: Vec<String> = self.parts.iter().map(|p| p.name.to_lowercase()).collect();
        let name = lib.free_name(Kind::Product, &c.name, |n| names.contains(&n.to_lowercase()));
        self.checkpoint();
        self.parts[i].name = name;
        self.save_part_over(&lib, i, SaveTo::New);
    }

    /// RP4: both product pickers open the quantity and setup workspace.
    pub fn open_library_products(&mut self) {
        self.open_repeat_library(false);
    }

    /// Where library job `id` sits: its folder in the Library's job folders
    /// and the name of that folder, which its Open jobs folder takes; a copy
    /// of it saved into the Library goes into that folder too (JX15).
    fn lib_place(&mut self, id: u64) -> (u64, String) {
        if !self.libui.loaded {
            self.lib_refresh();
        }
        place_in(&self.libui.jobs.tree, id)
    }

    /// Open library job `id` now, whoever has it in use (asked before,
    /// `open_library_job`, CU8).
    pub fn open_library_job_now(&mut self, id: u64) {
        let (j, newer) = match self.library().and_then(|l| l.load_job_read(id)) {
            Ok(j) => j,
            Err(e) => {
                self.status = format!("Couldn't open library job {id}: {e}");
                return;
            }
        };
        // Already open (linked to this record): just switch to it.
        self.store_job();
        if let Some(i) = self.jobs.iter().position(|x| x.lib_id == Some(id)) {
            self.open_job(i);
            self.status = format!("{} is already open — switched to it.", self.job_name);
            return;
        }
        let name = self.unique_job_name(&j.name).unwrap_or_else(|| j.name.clone());
        let place = self.lib_place(id);
        self.jobs.push(job_from_library(id, name, j, place, newer));
        let i = self.jobs.len() - 1;
        self.open_job_then(i, false);
        self.refresh();
        self.mark_library_saved(self.cur_job);
        self.status = format!("Opened library job {id}: {}.", self.job_name);
    }

    pub fn add_library_product(&mut self, id: u64) {
        // UP9: a part a newer version saved is used as it is; saving it back
        // is refused (UP7), and the status says so now.
        let newer = self.library().ok().and_then(|l| l.product_newer(id)).map_or_else(String::new, |n| format!(" It is read-only on this PC: {} Saving it back to the library is refused.", n.message()));
        // BK12: the generation first: a restore landing between the two
        // reads makes saving it back ask.
        let generation = self.library().map_or(0, |l| l.restore_generation());
        match self.library().and_then(|l| l.load_product(id)) {
            Ok(pf) => {
                // PL5: undo this add separately from any earlier removal of the same reference.
                self.checkpoint();
                let process=crate::engine::repeats::Process::new(&self.spec,&self.cfg.machine());
                let record=Record{id,revision:pf.revision,restore:generation};
                let mut p=crate::engine::repeats::quick(&pf,record,&process,&mut self.lib_read.repeats);
                p.color = self.color_seq_next();
                let name = p.name.clone();
                // Saved back later, it goes over that part as read here (LB7).
                // A part of that name already in the job keeps what it read:
                // taken as read now, saving it would go over a newer save
                // unasked.
                if !self.parts.iter().any(|q| q.name == name) {
                    self.lib_read.parts.insert(name.clone(), Record { id, revision: pf.revision, restore: generation });
                }
                self.parts.push(p);
                self.follow_product(self.parts.len().checked_sub(1));
                self.stale = true;
                self.status = format!("Added {name} from the library — nest to place it.{newer}");
            }
            Err(e) => self.status = format!("Couldn't add library product {id}: {e}"),
        }
    }

    /// Ribbon group (Jobs screen): Library.
    pub fn ribbon_library(&mut self, ui: &mut egui::Ui) {
        ribbon_group(ui, "Library", |ui| {
            if ribbon_button(ui, Icon::Library, "Library", self.libui.open, true, "This app's own product and job database — a folder you can share").clicked() {
                self.libui.open = !self.libui.open;
                if self.libui.open {
                    self.lib_refresh();
                }
            }
            let tip = match self.job_lib_id {
                Some(id) => format!("Save the open job over library job {id}"),
                None => "Save the open job into the library".into(),
            };
            if ribbon_button(ui, Icon::LibrarySave, "Save to\nlibrary", false, true, tip).clicked() {
                self.save_job_to_library();
            }
        });
    }

    pub fn library_window(&mut self, ctx: &egui::Context) {
        if !self.libui.open {
            self.library_removal(ctx);
            return;
        }
        if !self.libui.loaded {
            self.lib_refresh();
        }
        let mut open = !crate::design::escape(ctx, "library_window");
        // What a row or a part folder's menu asked for, and in which tab.
        let mut acted: Option<(Kind, TreeAct)> = None;
        // What a button asked for, done after the window.
        let mut action: Option<fn(&mut App)> = None;
        let folders: fn(&mut App) = |a| a.open_settings_at(crate::settings_ui::Section::Folders, "Library folder");
        let dir = self.library_dir();
        let error = self.libui.error.clone();
        design::window(ctx, "library_window", "Library", [970.0, 574.0], [604.0, 340.0]).open(&mut open).show(ctx, |ui| {
            design::window_body(ui);
            ui.horizontal_wrapped(|ui| {
                let short = dir.file_name().map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().to_string());
                ui.label(design::caption(ui, "Library folder"));
                let font = design::weight(ui, 13.5);
                let (title, _) = design::elide(ui, &short, font.clone(), (ui.available_width() - 215.0).max(100.0));
                ui.label(RichText::new(title).font(font).color(th().text_strong)).on_hover_text(dir.display().to_string());
                if error.is_some() {
                    return;
                }
                if ui.button("Folder…").on_hover_text("Settings → Folders: put the library on a shared drive for the whole shop").clicked() {
                    action = Some(folders);
                }
                if ui.button("Rescan").on_hover_text("Rebuild the list from the record files").clicked() {
                    action = Some(|a| {
                        match a.library().and_then(|l| l.rebuild_index()) {
                            Ok(n) => a.status = format!("Library rescanned: {n} record(s)."),
                            Err(e) => a.status = e,
                        }
                        a.lib_refresh();
                    });
                }
            });
            ui.add_space(4.0);
            // Unreachable, not empty (LB11): the message instead of the lists.
            if let Some(e) = &error {
                ui.add_space(12.0);
                match unreachable_note(ui, e) {
                    (true, _) => action = Some(App::lib_retry),
                    (_, true) => action = Some(folders),
                    _ => {}
                }
                ui.add_space(8.0);
                ui.label(RichText::new("Open jobs stay open. Save job keeps a copy of a job in a file on this PC until the Library can be reached again.").size(11.5).color(th().text_dim));
                return;
            }
            design::strip(ui, "", |ui| {
                let nj = self.libui.entries.iter().filter(|e| e.kind == Kind::Job).count();
                let np = self.libui.entries.len() - nj;
                let tube = self.in_tube();
                if tube {
                    self.libui.tab = 0;
                }
                if design::tab(ui, "Jobs", self.libui.tab == 0).clicked() {
                    self.libui.tab = 0;
                }
                design::badge(ui, Tone::Neutral, &nj.to_string());
                if !tube {
                    if design::tab(ui, "Products", self.libui.tab == 1).clicked() {
                        self.libui.tab = 1;
                    }
                    design::badge(ui, Tone::Neutral, &np.to_string());
                }
                ui.separator();
                design::search(ui, &mut self.libui.search, "Name, reference or folder", 242.0);
                // An empty list offers this itself, in the middle of the window.
                let empty = !self.libui.entries.iter().any(|e| e.kind == if self.libui.tab == 0 { Kind::Job } else { Kind::Product });
                if !empty {
                    if self.libui.tab == 0 {
                        if design::primary(ui, "Save open job", true).clicked() {
                            action = Some(App::save_job_to_library);
                        }
                    } else if design::primary(ui, "Add open job's products", true).clicked() {
                        action = Some(App::add_products_to_library);
                    }
                }
            });
            self.removal_notice(ui);
            let kind = if self.libui.tab == 0 { Kind::Job } else { Kind::Product };
            let needle = self.libui.search.trim().to_lowercase();
            let un = self.unit();
            if !self.libui.entries.iter().any(|e| e.kind == kind) {
                // Empty: say what the library is for and offer the next step.
                let (title, msg, btn) = if kind == Kind::Job {
                    ("No jobs in the Library yet", "Jobs saved to this Library are available on every PC that shares the folder. Use Open job for jobs saved to individual files.", "Save open job to the Library")
                } else {
                    ("No products in the Library yet", "Save the open job’s products to reuse them in other jobs.", "Add open job's products")
                };
                design::section(ui, title, msg, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if design::named_primary(ui, "Save to empty Library", btn, true).clicked() {
                            action = Some(if kind == Kind::Job { App::save_job_to_library } else { App::add_products_to_library });
                        }
                        if kind == Kind::Job && ui.button("Open a job file…").clicked() {
                            action = Some(App::open_job_dialog);
                        }
                    });
                });
            }
            if kind == Kind::Product {
                // The Library's part folders (JX18, JX20): in each folder its
                // folders, then its parts; a search lists the matching parts
                // with their folders.
                let parts = self.libui.entries.iter().filter(|e| e.kind == Kind::Product).count();
                let (cut, clock, base) = (self.libui.parts.cut, self.clock.clone(), self.blm.clone());
                let row = move |ui: &mut egui::Ui, e: &Entry, path: Option<&str>, act: &mut Option<TreeAct>| {
                    lib_row(ui, e, path, None, None, &record_info(e, un, &base), &e.saved_note(&clock), cut == Some(LibItem::Part(e.id)), act);
                };
                let look = TreeLook {
                    title: format!("📦 Library parts ({parts})"),
                    tip: "Library parts, filed in the Library's part folders: the same on every PC that shares it. Right-click: New → Folder, Paste, Refresh".into(),
                    empty: "📦 Part folders — none yet".into(),
                    empty_tip: "Library parts go into the part folder named like their job's folder. Right-click here for New → Folder.".into(),
                    salt: "lib_parts_root",
                };
                if needle.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        if !self.libui.parts.tree.folders.is_empty() && ui.button("Expand folders").clicked() {
                            let parts = &mut self.libui.parts;
                            parts.reveal.extend(parts.tree.folders.iter().map(|f| f.id));
                        }
                        ui.label(design::secondary("Right-click a folder to create, rename or move it."));
                    });
                }
                egui::ScrollArea::vertical().id_salt(("lib_parts", needle.is_empty())).auto_shrink([false, false]).show(ui, |ui| {
                    if let Some(a) = self.lib_tree(ui, Kind::Product, &needle, &look, &row) {
                        acted = Some((Kind::Product, a));
                    }
                });
                return;
            }
            // Jobs, newest first. A job's folder is its place in the
            // Library's job folders (JX10).
            let tree = &self.libui.jobs.tree;
            let folder = |e: &Entry| tree.path(tree.folder_of(e.id));
            let mut rows: Vec<&Entry> = self.libui.entries.iter().filter(|e| {
                e.kind == Kind::Job && (needle.is_empty() || e.name.to_lowercase().contains(&needle)
                    || folder(e).to_lowercase().contains(&needle)
                    || crate::library::auto_ref(e.kind, e.id).to_lowercase().contains(&needle))
            }).collect();
            rows.sort_by(|a, b| b.updated.cmp(&a.updated));
            if rows.is_empty() && self.libui.entries.iter().any(|e| e.kind == Kind::Job) {
                design::message(ui, Tone::Neutral, "No jobs match. Clear the search to see all Library jobs.");
            } else if !rows.is_empty() {
                let count = crate::folders::noun(Kind::Job, rows.len());
                ui.label(design::secondary(format!("{count} · Most recently saved first")));
            }
            // Jobs that share their name with another job: Libraries saved
            // before names were unique (JX17). Marked so one can be renamed.
            let twins = crate::library::shared_job_names(&self.libui.entries);
            let mut act = None;
            egui::ScrollArea::vertical().id_salt(("lib_rows", needle.is_empty())).auto_shrink([false, false]).show_rows(ui, RECORD_HEIGHT, rows.len(), |ui, range| {
                for e in &rows[range] {
                    let same = twins.get(&e.id).map(|others| {
                        let which: Vec<String> = others
                            .iter()
                            .map(|o| {
                                // Its folder as the tree shows it (JX10).
                                let f = folder(o);
                                format!("{} '{}' ({})", crate::library::auto_ref(o.kind, o.id), o.name, if f.trim().is_empty() { "no folder".to_string() } else { format!("folder {f}") })
                            })
                            .collect();
                        format!(
                            "Another job in the Library has this name: {}.\nJob names are unique across the Library, whatever their capitals. These jobs were saved before that, so each still saves under its own name: open one, change its name and save it to the library.",
                            which.join(", ")
                        )
                    });
                    // Another PC has it in use (CU10).
                    let in_use = self.in_use_note(e.id);
                    lib_row(ui, e, Some(&folder(e)), same.as_deref(), in_use.as_deref(), &record_info(e, un, &self.blm), &e.saved_note(&self.clock), false, &mut act);
                }
            });
            if let Some(a) = act {
                acted = Some((Kind::Job, a));
            }
        });
        if !open {
            self.libui.open = false;
        }
        if let Some(a) = action {
            a(self);
        }
        match acted {
            Some((Kind::Job, TreeAct::Open(id))) => self.open_library_job(id),
            Some((Kind::Product, TreeAct::Open(id))) => self.add_library_product(id),
            Some((kind, TreeAct::Remove(id))) => {
                self.review_removal(kind, id, true);
            }
            _ => {}
        }
        self.library_removal(ctx);
    }

    fn removal_failed(&mut self, reason: String) {
        self.libui.removal_error = Some(reason.clone());
        self.status = reason;
    }

    /// Show the full refusal beside the list, even on a short status bar.
    pub(crate) fn removal_notice(&self, ui: &mut egui::Ui) {
        if self.libui.removal_error.as_ref() == Some(&self.status) {
            design::message(ui, Tone::Warning, &self.status);
        }
    }

    fn removal_job(&self, kind: Kind, id: u64) -> Option<usize> {
        if kind != Kind::Job { return None; }
        (0..self.jobs.len()).find(|&i| self.job_record(i) == Some(id))
    }

    fn removal_state(&mut self, kind: Kind, id: u64) -> Option<(u64, bool)> {
        let i = self.removal_job(kind, id)?;
        let sig = crate::engine::imports::job_sig(&self.job_file_at(i));
        Some((sig, self.jobs[i].library_sig != Some(sig)))
    }

    /// JX26: Job Explorer and Library review the same saved record.
    pub(crate) fn review_removal(&mut self, kind: Kind, id: u64, from_window: bool) {
        self.libui.removal = None;
        self.libui.removal_error = None;
        let Some(entry) = self.libui.entries.iter().find(|e| e.kind == kind && e.id == id).cloned() else { return };
        let record = match self.library().and_then(|lib| lib.deletion_record(&entry)) {
            Ok(r) => r,
            Err(e) => {
                self.lib_refresh();
                self.removal_failed(e);
                return;
            }
        };
        let open = self.removal_state(kind, id);
        if let Some(i) = self.removal_job(kind, id) {
            let read = &self.jobs[i].lib_read;
            if (read.revision, read.restore) != (record.revision, record.restore) {
                self.lib_refresh();
                self.removal_failed(format!("{} changed in the Library. Close this copy and review the saved job before deleting it.", entry.name));
                return;
            }
        }
        self.libui.removal = Some(Removal { dir: self.library_dir(), entry, record, from_window, open });
    }

    fn library_removal(&mut self, ctx: &egui::Context) {
        let Some(review) = self.libui.removal.take() else { return };
        if review.from_window && !self.libui.open { return; }
        let entry = &review.entry;
        if review.dir != self.library_dir() || !self.libui.entries.contains(entry) {
            self.removal_failed("The Library changed. Review the record again. Nothing was deleted.".into());
            return;
        }
        let (kind, id) = (entry.kind, entry.id);
        let noun = if kind == Kind::Job { "job" } else { "product" };
        let consequence = match review.open {
            Some((_, true)) => "This closes the job, discards your unsaved edits and deletes it for every PC sharing this Library.",
            Some(_) => "This closes the job and deletes it for every PC sharing this Library.",
            None if kind == Kind::Job => "This deletes the job for every PC sharing this Library.",
            None => "This deletes the product for every PC sharing this Library. Parts already in jobs stay there.",
        };
        let extra = if kind == Kind::Job { " Stock and separate job files stay unchanged." } else { "" };
        let mut detail = crate::library::auto_ref(kind, id);
        if kind == Kind::Job {
            detail.push_str(&format!("  ·  {}  ·  {}", design::count(entry.count_a, "sheet part"), design::count(entry.count_b, "sheet")));
            if let Some(n) = entry.tube_parts.filter(|&n| n > 0) {
                detail.push_str(&format!("  ·  {}", design::count(n, "tube part")));
            }
        }
        let answer = design::removal(ctx, "delete_library_record",
            &format!("Delete this {noun} from the Library?"), &entry.name, &detail,
            &format!("{consequence}{extra} You cannot undo this here."),
            |ui| design::danger(ui, "Delete from the library"));
        if answer == Some(true) {
            self.finish_removal(review);
        } else if answer.is_none() {
            self.libui.removal = Some(review);
        }
    }

    fn finish_removal(&mut self, review: Removal) -> bool {
        let entry = review.entry;
        let (kind, id) = (entry.kind, entry.id);
        if review.dir != self.library_dir() || review.open != self.removal_state(kind, id) {
            self.removal_failed("The job or Library changed. Review it again. Nothing was deleted.".into());
            return false;
        }
        if let Err(e) = self.library().and_then(|lib| crate::engine::folderops::delete_reviewed(&lib, &entry, review.record)) {
            self.lib_refresh_kept(&[]);
            self.removal_failed(e);
            return false;
        }
        if let Some(i) = self.removal_job(kind, id) {
            self.remove_open_job(i);
        }
        let v = self.libui.view(kind);
        if v.cut == Some(LibItem::record(kind, id)) {
            v.cut = None;
        }
        self.lib_refresh_kept(&[]);
        self.status = format!("Deleted {} from the Library.", entry.name);
        true
    }

    #[cfg(test)]
    pub fn delete_from_library(&mut self, kind: Kind, id: u64) -> bool {
        self.review_removal(kind, id, false);
        self.libui.removal.take().is_some_and(|review| self.finish_removal(review))
    }

    /// The question a save asks when someone else saved the job or library
    /// part since it was read (LB9): who and when, and the choices.
    pub fn save_question_window(&mut self, ctx: &egui::Context) {
        let Some(q) = self.libui.question.clone() else { return };
        // UX11: distinguish edits still in the job from the Library version.
        // A copy uses its own stock. After a restore there may be no original.
        let reload = "Open the saved version and discard your edits to this job.";
        let copy = "Create a separate job with its own sheets. The original stays unchanged.";
        let part_copy = "Rename the part in this job and save it as a new Library part.";
        let (title, text, choices) = match &q {
            SaveQuestion::Job(c) if c.gone => (
                "Job missing after restore",
                job_changed(&self.job_name, c, &self.clock),
                vec![
                    SaveChoice::new("Save mine as a copy", "Create a new job and book its sheets from the restored stock.", Tone::Info, App::save_mine_as_copy),
                    SaveChoice::new("Save it again", "Use the original job number and book its sheets from the restored stock.", Tone::Danger, App::overwrite_theirs),
                ],
            ),
            SaveQuestion::Job(c) => (
                "Someone else saved this job",
                job_changed(&self.job_name, c, &self.clock),
                vec![
                    SaveChoice::new("Reload theirs", reload, Tone::Warning, App::reload_theirs),
                    SaveChoice::new("Save mine as a copy", copy, Tone::Info, App::save_mine_as_copy),
                    SaveChoice::new("Overwrite", "Replace the saved job. Return its sheets to stock and book yours.", Tone::Danger, App::overwrite_theirs),
                ],
            ),
            SaveQuestion::Theirs(c) => (
                "Someone else saved a job you edited",
                job_changed(self.jobs.iter().find(|j| j.lib_id == Some(c.id)).map_or(&c.name, |j| &j.name), c, &self.clock),
                vec![
                    SaveChoice::new("Reload theirs", reload, Tone::Warning, App::refresh_reload_theirs),
                    SaveChoice::new("Keep mine", "Continue editing. You’ll be asked again before saving over their work.", Tone::Neutral, App::keep_mine),
                    SaveChoice::new("Save mine as a copy", copy, Tone::Info, App::refresh_copy_mine),
                ],
            ),
            SaveQuestion::Part { changed: c, added, .. } if c.gone => (
                "Part missing after restore",
                part_changed(c, *added, &self.clock),
                vec![
                    SaveChoice::new("Keep in job only", "Leave the restored Library unchanged.", Tone::Neutral, App::keep_theirs),
                    SaveChoice::new("Save it again", "Put this part back in the Library under its original number.", Tone::Warning, App::overwrite_part),
                    SaveChoice::new("Save mine under a new name", part_copy, Tone::Info, App::save_part_under_new_name),
                ],
            ),
            SaveQuestion::Part { changed: c, added, .. } => (
                if *added { "Someone else saved this Library part" } else { "Part reference already in use" },
                part_changed(c, *added, &self.clock),
                vec![
                    SaveChoice::new("Keep theirs", "Keep the Library version and leave the part in this job unchanged.", Tone::Neutral, App::keep_theirs),
                    SaveChoice::new("Overwrite", "Replace the Library part with the version in this job.", Tone::Danger, App::overwrite_part),
                    SaveChoice::new("Save mine under a new name", part_copy, Tone::Info, App::save_part_under_new_name),
                ],
            ),
        };
        let mut pick: Option<fn(&mut App)> = None;
        let can_cancel = matches!(q, SaveQuestion::Job(_));
        let mut cancel = can_cancel && design::escape(ctx, "save_question");
        design::prompt(ctx, "save_question", title, 554.0).show(ctx, |ui| {
            design::window_body(ui);
            let reserved = if can_cancel { 162.0 } else { 101.0 };
            egui::ScrollArea::vertical().id_salt("save_choices").auto_shrink([false, true])
                .max_height((ctx.content_rect().height() - reserved).max(120.0)).show(ui, |ui| {
                    design::message(ui, Tone::Warning, &text);
                    for choice in &choices {
                        if design::choice(ui, choice.label, choice.detail, choice.tone).clicked() {
                            pick = Some(choice.apply);
                        }
                    }
                });
            if can_cancel {
                design::actions(ui, |ui| {
                    cancel |= ui.button("Cancel").on_hover_text("Keep working without saving").clicked();
                });
            }
        });
        if let Some(f) = pick {
            f(self);
        } else if cancel {
            self.libui.question = None;
            self.status = format!("{} is still open with unsaved edits. The Library is unchanged.", self.job_name);
        }
    }

    /// Recent files are shortcuts, separate from the shared job counts.
    /// An open file is already in the explorer. Never offer it twice.
    fn recent_job_files(&mut self, ui: &mut egui::Ui, needle: &str, act: &mut Option<crate::jobs::Act>) {
        let recent: Vec<_> = self.cfg.recent_jobs.iter().enumerate().filter(|(_, r)| {
            let p = std::path::Path::new(r);
            (needle.is_empty() || r.to_lowercase().contains(needle)) && self.open_file_index(p).is_none()
        }).collect();
        if recent.is_empty() {
            return;
        }
        let mut h = egui::CollapsingHeader::new(format!("Recent job files ({})", recent.len())).id_salt("recent_files_root");
        if !needle.is_empty() {
            h = h.open(Some(true));
        }
        h.show(ui, |ui| {
            // Share one snapshot with Open job even as the explorer filter changes.
            let there = self.libui.recent.there(&self.cfg.recent_jobs, Some(ui.ctx()));
            for (i, r) in recent {
                let p = std::path::PathBuf::from(r);
                let (_, name) = recent_name(r);
                let row = ui.add_enabled_ui(there[i], |ui| action_button(ui, name, Icon::Folder)).inner;
                if row.on_hover_text(r).on_disabled_hover_text(format!("{r}\nFile moved or unavailable")).clicked() {
                    *act = Some(crate::jobs::Act::OpenFile(p));
                }
            }
        });
    }

    pub(crate) fn library_job_tree(&mut self, ui: &mut egui::Ui, list: &crate::jobs::JobList, act: &mut Option<crate::jobs::Act>) {
        if let Some(e) = self.libui.error.clone() {
            ui.label(RichText::new("Saved jobs — can't be reached").color(th().text_dim));
            let (again, folder) = unreachable_note(ui, &e);
            if again {
                self.lib_retry();
            }
            if folder {
                self.open_settings_at(crate::settings_ui::Section::Folders, "Library folder");
            }
        } else if self.job_stage == Stage::Saved || list.wip > list.local.len() {
            if let Some(a) = self.library_folder_tree(ui, list) {
                *act = Some(a);
            }
        }
        if self.job_stage == Stage::Saved {
            self.recent_job_files(ui, &list.needle, act);
        }
    }
}

/// MA28, MA34: an open job's material once the list was read again
/// (`materials::after_reload`); the name it was read with goes with its new
/// number, so it is saved with it (MA17).
fn relist(id: &mut crate::engine::material::Id, names: &mut crate::engine::material::ReadNames, joined: Option<&crate::materials::JoinedNow>, known: bool) {
    let name = crate::engine::material::read_name(*id, names);
    let now = crate::materials::after_reload(joined, *id, &name, known);
    if now != *id {
        crate::engine::material::remember_read(names, now, &name);
        *id = now;
    }
}

/// What a library record is, for its row: its material, thickness and size,
/// and its products and sheets (a job) or its quantity (a part). A job's gas
/// follows its thickness (GS16): its own, or the machine's (`base`, from
/// Settings → Machines) for a job saved before jobs carried a gas. A part
/// carries none.
fn record_info(e: &Entry, un: crate::units::LenUnit, base: &crate::blm::BlmSettings) -> String {
    let mat = crate::engine::material::name_or(e.material, "");
    if e.kind == Kind::Job {
        let gas = crate::gas::JobGas::of(e.gas, base.gas_id, &base.gas_name).shown();
        let products = design::count(e.count_a, "product");
        let sheets = design::count(e.count_b, "sheet");
        let sheet = format!("{mat} {} · {gas} · {} · {products} · {sheets}", un.thickness(e.thickness), un.size(e.w, e.h, 0));
        match e.tube_parts {
            Some(n) if n > 0 && e.count_a == 0 && e.count_b == 0 => format!("Tube · {}", design::count(n, "tube part")),
            Some(n) if n > 0 => format!("Sheet + Tube · {} · {sheet}", design::count(n, "tube part")),
            _ => sheet,
        }
    } else {
        format!("{mat} {} · {} · qty {}", un.thickness(e.thickness), un.size(e.w, e.h, 0), e.count_a)
    }
}

const RECORD_HEIGHT: f32 = 68.0;

/// One record's row in the Library window: its reference, name and chips
/// ("same name", JX17, with `same_name` on hover; a job another PC has in
/// use, `in_use`, CU10), its folder's path when given (JX10, JX20), what it
/// is (`info`), then its buttons and who last
/// saved it (`saved`, LB6). A part's name has a menu: Add to job, Cut
/// (`cut`: shown cut), Delete from the library (JX20).
#[allow(clippy::too_many_arguments)]
fn lib_row(ui: &mut egui::Ui, e: &Entry, folder: Option<&str>, same_name: Option<&str>, in_use: Option<&str>, info: &str, saved: &str, cut: bool, act: &mut Option<TreeAct>) {
    let part = e.kind == Kind::Product;
    let reference = crate::library::auto_ref(e.kind, e.id);
    let name = if cut { format!("✂ {}", e.name) } else { e.name.clone() };
    // Culling an earlier row also omits its child buttons. Keep focus on
    // this record when those auto-generated ids shift during a scroll.
    let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), RECORD_HEIGHT));
    let row_id = ui.make_persistent_id(("library_row", part, e.id));
    let row = ui.interact(rect, row_id, egui::Sense::click());
    if !ui.is_rect_visible(rect) { return; }
    row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let t = th();
    let edge = if row.has_focus() { t.accent } else { t.border };
    ui.painter().rect(rect, 6, if row.hovered() { t.hover } else { t.card }, egui::Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    if row.double_clicked() {
        *act = Some(TreeAct::Open(e.id));
    }
    let tip = format!("{name}  ·  {reference}\n{info}\n{saved}");
    row.on_hover_text(&tip).context_menu(|ui| {
        design::menu_header(ui, &name);
        if part {
            menu_pick(action_button(ui, "Add to job", Icon::AddPart).clicked(), ui, act, || TreeAct::Open(e.id));
            menu_pick(action_button(ui, "Cut", Icon::Cut).on_hover_text("Then right-click a folder and Paste to move this product").clicked(), ui, act, || TreeAct::Cut(LibItem::Part(e.id)));
        } else {
            menu_pick(action_button(ui, "Open", Icon::Folder).clicked(), ui, act, || TreeAct::Open(e.id));
        }
        ui.separator();
        menu_pick(action_button(ui, "Delete from the library", Icon::Remove).clicked(), ui, act, || TreeAct::Remove(e.id));
    });
    let body = rect.shrink2(egui::vec2(11.0, 5.0));
    let mut line = ui.new_child(egui::UiBuilder::new().scope_id(row_id.with("actions")).max_rect(body));
    // Labels must leave double-click and secondary click to the row.
    line.style_mut().interaction.selectable_labels = false;
    line.spacing_mut().item_spacing.y = 3.0;
    line.horizontal(|ui| {
        let reserve = if part { 184.0 } else { 150.0 }
            + if same_name.is_some() { 95.0 } else { 0.0 }
            + if in_use.is_some() { 65.0 } else { 0.0 }
            + if e.tech { 90.0 } else { 0.0 };
        ui.label(design::caption(ui, reference));
        let font = design::weight(ui, 14.0);
        let (short, _) = design::elide(ui, &name, font.clone(), (ui.available_width() - reserve).max(34.0));
        ui.label(RichText::new(short).font(font).color(if cut { t.text_dim } else { t.text_strong })).on_hover_text(&tip);
        if e.tech { design::badge(ui, Tone::Info, "Technology"); }
        if let Some(words) = same_name { design::badge(ui, Tone::Warning, "Same name").on_hover_text(words); }
        if let Some(note) = in_use { design::badge(ui, Tone::Warning, "In use").on_hover_text(note); }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if design::danger(ui, "Delete…").on_hover_text("Review deletion from the shared Library").clicked() {
                *act = Some(TreeAct::Remove(e.id));
            }
            let open = if part { ui.button("Add to job") } else { ui.button("Open") };
            if open.clicked() { *act = Some(TreeAct::Open(e.id)); }
        });
    });
    line.horizontal(|ui| {
        let font = egui::FontId::proportional(12.5);
        let measured = ui.painter().layout_no_wrap(saved.to_owned(), font.clone(), t.text_dim).size().x;
        let limit = (ui.available_width() * 0.35).min(measured.ceil() + 2.0);
        let (when, _) = design::elide(ui, saved, font.clone(), limit);
        let details = match folder.filter(|f| !f.is_empty()) {
            Some(path) => format!("{path}  ·  {info}"),
            None => info.to_owned(),
        };
        let (label, _) = design::elide(ui, &details, font, ui.available_width() - limit - 16.0);
        ui.label(design::secondary(label)).on_hover_text(details);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(design::secondary(when)).on_hover_text(saved);
        });
    });
}

impl App {
    /// Screenshots (`--save-question=job|part` with `--library-dir=` a new,
    /// empty folder): sam on PROG-1 saved library job DEMO-7, or library part
    /// DEMO-P1, after this window (kim on PROG-2) read it, and this window's
    /// save asks (LB9). Made-up users and PCs on a clock set to 9 Nov 09:20.
    pub fn demo_save_question(&mut self, what: &str) {
        let Some(dir) = self.demo_library_dir("--save-question") else { return };
        let clock = crate::shared::Clock::at(1_794_216_000);
        self.clock = clock.clone();
        self.who = crate::shared::Who::new("kim", "PROG-2");
        let r = (|| -> Result<(), String> {
            // A new Library there, as Settings makes one (LB12).
            crate::library::create(&dir)?;
            let sam = Library::open(&dir, &crate::shared::Who::new("sam", "PROG-1"), &clock)?;
            let later = |m: u64| clock.advance(std::time::Duration::from_secs(m * 60));
            if what == "part" {
                let mut p = self.parts.first().cloned().ok_or("no part")?;
                p.name = "DEMO-P1".into();
                let rec = sam.save_product(&p, "Acme", self.spec.material, self.spec.thickness, SaveTo::New)?;
                self.add_library_product(rec.id);
                later(10);
                let pf = sam.load_product(rec.id)?;
                let mut q = pf.part.clone();
                q.qty += 1;
                sam.save_product(&q, "Acme", pf.material, pf.thickness, SaveTo::Read(Record { id: rec.id, revision: pf.revision, restore: 0 }))?;
                later(5);
                let i = self.parts.len() - 1;
                self.parts[i].qty += 3;
                self.save_part_to_library(i);
            } else {
                let rec = sam.save_job(&self.demo_job("DEMO-7"), SaveTo::New)?;
                self.open_library_job(rec.id);
                later(10);
                let mut theirs = sam.load_job(rec.id)?;
                if let Some(p) = theirs.parts.first_mut() {
                    p.qty += 5;
                }
                sam.save_job(&theirs, SaveTo::Read(theirs.library.ok_or("no record")?))?;
                later(5);
                if let Some(p) = self.parts.first_mut() {
                    p.qty += 2;
                }
                self.save_job_to_library();
            }
            Ok(())
        })();
        if let Err(e) = r {
            self.status = format!("--save-question: {e}");
        }
    }
}

/// UX11, LB9: make clear whose changes reached the Library.
fn job_changed(name: &str, c: &Changed, clock: &crate::shared::Clock) -> String {
    let by = c.saved_by(clock);
    if c.gone {
        format!("{name} was taken out of the library by a restore ({by}). Your edits are unsaved.")
    } else {
        format!("{name} has a newer version in the Library ({by}). Your edits are unsaved.")
    }
}

fn part_changed(c: &Changed, added: bool, clock: &crate::shared::Clock) -> String {
    let by = c.saved_by(clock);
    let name = &c.name;
    if c.gone {
        format!("A restore removed {name} from the Library ({by}). The part is still in this job.")
    } else if added {
        format!("{name} changed in the Library after you added it to this job ({by}). Your edits are still in this job only.")
    } else {
        format!("The Library already has a part named {name} ({by}). This job uses a different part with that reference.")
    }
}

/// Where library job `id` sits in the job folders `tree`: its folder, and
/// that folder's name, the Open jobs folder it sits in (JX15).
pub(crate) fn place_in(tree: &crate::folders::Tree, id: u64) -> (u64, String) {
    let folder = tree.folder_of(id);
    (folder, tree.get(folder).map_or_else(|| "Library".to_string(), |f| f.name.clone()))
}

/// An open job made from library job `id` as read (`j`), named `name`:
/// linked to its record and the revisions read (LB7).
/// `place`: its folder in the Library's job folders and that folder's name,
/// the Open jobs folder it sits in (JX15).
/// `newer`: why it is read-only here, when a newer version saved it (UP9).
pub(crate) fn job_from_library(id: u64, name: String, j: crate::jobfile::JobFile, place: (u64, String), newer: Option<crate::shared::Newer>) -> crate::Job {
    let lib_read = LibRead { revision: j.library.map_or(0, |r| r.revision), restore: j.library.map_or(0, |r| r.restore), parts: j.library_parts, repeats: j.repeats };
    let mut result = crate::nest::NestResult { sheets: j.sheets, formats: j.formats, method: j.method, tried: 0 };
    result.normalise(&j.spec);
    let (folder, week) = place;
    let material_names = crate::engine::material::names_read(j.spec.material, &j.material_name);
    crate::Job { week, name, parts: j.parts, spec: j.spec, result, stale: j.stale, zoned: j.zoned, lib_id: Some(id), cut_lines: j.cut_lines, manual_cuts: j.manual_cuts, held: j.held, erp: j.erp, review: j.review, lib_read, lib_folder: Some(folder), material_names, read_only: newer.map(|n| n.message()), tube_parts: j.tube_parts, bar_plan: j.bar_plan, ..Default::default() }
}

#[cfg(test)]
pub(crate) mod libui_tests {
    use super::SaveQuestion;
    use crate::jobfile::JobFile;
    use crate::library::{self, Kind, Library};
    use crate::nest::{Part, Shape};
    use crate::shared::{Clock, Who};
    use crate::stock::{Item, Stock};
    use crate::ui_parts::shown_text;
    use crate::App;
    use eframe::egui;
    use std::path::Path;
    use std::time::Duration;

    /// 2026-11-09 09:20 UTC: a test clock shows UTC.
    pub(crate) const NOV_9_0920: u64 = 1_794_216_000;

    /// A window on PC `pc`, working on the Library in `dir`. Its warn switch
    /// is off (CU1): these PCs hold nothing, so two of them can open one job
    /// and what's tested is the save check alone, which stays on whatever
    /// the holds say (LB7–LB10). With holds: `inuseui.rs`.
    pub(crate) fn window(dir: &Path, user: &str, pc: &str, clock: &Clock) -> App {
        let mut a = App::new(None);
        a.cfg.in_use_warn = false;
        a.cfg.library_dir = dir.display().to_string();
        a.who = Who::new(user, pc);
        a.clock = clock.clone();
        a
    }

    /// What the Library window shows of each record of `kind`: its name and
    /// who saved it, and when.
    pub(crate) fn listed(a: &App, kind: Kind) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = a.libui.entries.iter().filter(|e| e.kind == kind).map(|e| (e.name.clone(), e.saved_note(&a.clock))).collect();
        v.sort();
        v
    }

    /// A new, empty Library of the test's own (made as Settings would).
    pub(crate) fn new_library(tag: &str) -> crate::testdir::TestDir {
        let dir = crate::testdir::TestDir::new(&format!("libui_{tag}"));
        library::create(&dir).unwrap();
        dir
    }

    /// A window that keeps sheet stock in the Library (remnants stored on
    /// save), with job DEMO-7 open: DEMO-P1 ×`qty` nested on sheets from
    /// stock.
    pub(crate) fn stock_window(dir: &std::path::Path, user: &str, pc: &str, clock: &Clock) -> App {
        let mut a = window(dir, user, pc, clock);
        a.cfg.stock = crate::stock::StockSettings { remnants_on_save: true, ..Default::default() };
        a.group_nest = false;
        a
    }

    /// PROG-1 makes DEMO-7 (DEMO-P1 ×20 on 10 mm steel) from a stock of twelve
    /// 3000 × 1500 sheets, and saves it to the Library.
    pub(crate) fn demo7(dir: &std::path::Path, clock: &Clock) -> App {
        let mut s = crate::stock::Stock::default();
        s.add_sheet(crate::stock::Item::sheet("S3000", 0, 10.0, 3000.0, 1500.0, 12), true).unwrap();
        s.save(dir).unwrap();
        let mut a = stock_window(dir, "sam", "PROG-1", clock);
        a.job_name = "DEMO-7".into();
        a.spec.material = 0;
        a.spec.thickness = 10.0;
        a.spec.w = 3000.0;
        a.spec.h = 1500.0;
        a.parts = vec![crate::nest::Part { name: "DEMO-P1".into(), shape: crate::nest::Shape::Rectangle, w: 600.0, h: 400.0, qty: 20, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        a.held.clear();
        a.cut_lines.clear();
        a.run_nesting();
        a.save_job_to_library();
        assert!(a.job_lib_id.is_some(), "{}", a.status);
        a
    }

    /// The stock file as it is now.
    pub(crate) fn stock_file(dir: &std::path::Path) -> Vec<u8> {
        std::fs::read(crate::stock::Stock::file(dir)).unwrap()
    }

    /// A remnant line across the last sheet, right of its parts.
    pub(crate) fn remnant_line(a: &mut App) {
        let last = a.result.sheets.len() - 1;
        let x = a.result.sheets[last].iter().map(|p| p.x + p.w).fold(0.0, f64::max) + 20.0;
        a.cut_lines.resize(last + 1, vec![]);
        a.cut_lines[last] = vec![crate::cutoff::CutLine { pts: vec![[x, 0.0], [x, 1500.0]], kind: crate::cutoff::CutKind::Remnant }];
    }

    /// Two PCs after a refused save (LB7): PROG-1 and PROG-2 opened library
    /// job DEMO-7; PROG-1 saved it at 09:30 with 25 parts and a remnant
    /// line; PROG-2's save at 09:35, with 40 parts and a remnant line, was
    /// refused.
    struct Refusal {
        dir: crate::testdir::TestDir,
        clock: Clock,
        prog1: App,
        prog2: App,
        /// DEMO-7's record.
        id: u64,
        /// The stock file and DEMO-7's record just before PROG-2 saved.
        stock: Vec<u8>,
        record: Vec<u8>,
    }

    fn refusal(tag: &str) -> Refusal {
        let dir = new_library(tag);
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = demo7(&dir, &clock);
        let id = prog1.job_lib_id.unwrap();
        let mut prog2 = stock_window(&dir, "kim", "PROG-2", &clock);
        prog2.open_library_job(id);
        assert_eq!(prog2.job_name, "DEMO-7");
        clock.advance(Duration::from_secs(10 * 60));
        prog1.parts[0].qty = 25;
        prog1.run_nesting();
        remnant_line(&mut prog1);
        prog1.save_job_to_library();
        assert!(prog1.result.formats.iter().any(|f| !f.made.is_empty()), "PROG-1 stored a remnant: {}", prog1.status);
        let stock = stock_file(&dir);
        let record = std::fs::read(prog1.library().unwrap().path(Kind::Job, id)).unwrap();
        clock.advance(Duration::from_secs(5 * 60));
        prog2.parts[0].qty = 40;
        prog2.run_nesting();
        remnant_line(&mut prog2);
        prog2.save_job_to_library();
        Refusal { dir, clock, prog1, prog2, id, stock, record }
    }

    /// How many of DEMO-7's 3000 × 1500 sheets are left in stock, and the
    /// references of the remnants in stock.
    pub(crate) fn in_stock(dir: &std::path::Path) -> (i32, Vec<String>) {
        let s = crate::stock::Stock::load(dir).unwrap();
        (s.get("S3000").map_or(0, |i| i.qty), s.items.iter().filter(|i| i.kind == crate::stock::Kind::NestRemnant).map(|i| i.reference.clone()).collect())
    }

    /// The remnants a window's job stored.
    pub(crate) fn made(a: &App) -> Vec<String> {
        a.result.formats.iter().flat_map(|f| f.made.iter().cloned()).collect()
    }

    /// How many of DEMO-7's 3000 × 1500 sheets a window's job holds (its
    /// remnant sheets aside).
    pub(crate) fn holds(a: &App) -> i32 {
        a.held.get("S3000").copied().unwrap_or(0)
    }

    #[test]
    fn removed_part_forgets_its_library_revision_until_undo() {
        let dir = new_library("remove_read");
        let mut a = window(&dir, "sam", "PROG-1", &Clock::at(NOV_9_0920));
        a.open_job(0);
        a.save_part_to_library(0);
        let name = a.parts[0].name.clone();
        let read = a.lib_read.parts[&name];
        let other = a.parts[1].name.clone();
        a.save_part_to_library(1);
        a.remove_part(0);
        assert!(!a.lib_read.parts.contains_key(&name));
        a.save_part_to_library(0);
        let latest = a.lib_read.parts[&other];
        a.undo();
        assert_eq!(a.lib_read.parts[&name], read);
        assert_eq!(a.lib_read.parts[&other], latest);
        a.redo();
        assert!(!a.lib_read.parts.contains_key(&name));
        assert_eq!(a.lib_read.parts[&other], latest);
        let next = new_library("remove_read_other");
        a.cfg.library_dir = next.display().to_string();
        a.library_folder_changed();
        a.undo();
        assert!(a.lib_read.parts.is_empty());
    }

    #[test]
    fn undoing_a_library_replacement_restores_the_old_revision_with_the_drawing() {
        let dir = new_library("undo_replacement");
        let clock = Clock::at(NOV_9_0920);
        let mut a = window(&dir, "sam", "PROG-1", &clock);
        let mut b = window(&dir, "kim", "PROG-2", &clock);
        a.open_job(0);
        b.open_job(0);
        a.parts[0].name = "DEMO-A".into();
        a.save_part_to_library(0);
        let id = a.lib_read.parts["DEMO-A"].id;
        b.add_library_product(id);
        let i = b.parts.len() - 1;
        b.remove_part(i);
        a.parts[0].w += 10.0;
        a.save_part_to_library(0);
        b.add_library_product(id);
        b.undo();
        assert_eq!(b.parts.len(), i);
        b.undo();
        assert_ne!(b.parts[i].w, a.parts[0].w);
        b.save_part_to_library(i);
        assert!(matches!(b.libui.question, Some(SaveQuestion::Part { added: true, .. })), "{}", b.status);
        assert_eq!(a.library().unwrap().load_product(id).unwrap().part.w, a.parts[0].w);
    }

    #[test]
    fn a_product_listed_by_rescan_can_still_be_deleted() {
        let dir = new_library("delete_rescanned");
        let mut a = window(&dir, "sam", "PROG-1", &Clock::at(NOV_9_0920));
        a.open_job(0);
        a.save_part_to_library(0);
        let id = a.lib_read.parts[&a.parts[0].name].id;
        std::fs::write(dir.join(library::INDEX), "{").unwrap();
        a.lib_refresh();
        assert!(a.delete_from_library(Kind::Product, id), "{}", a.status);
        assert!(a.library().unwrap().load_product(id).is_err());
    }

    #[test]
    fn a_delete_review_cannot_remove_a_newer_save_or_new_local_edits() {
        let dir = new_library("delete_review");
        let clock = Clock::at(NOV_9_0920);
        let mut a = demo7(&dir, &clock);
        let id = a.job_lib_id.unwrap();
        a.review_removal(Kind::Job, id, false);
        let first = a.libui.removal.take().unwrap();
        a.parts[0].qty += 1;
        assert!(!a.finish_removal(first));
        assert_eq!(a.job_lib_id, Some(id));
        a.review_removal(Kind::Job, id, false);
        let second = a.libui.removal.take().unwrap();
        assert!(second.open.unwrap().1);
        let lib = a.library().unwrap();
        let mut job = lib.load_job(id).unwrap();
        job.parts[0].qty += 2;
        lib.save_job(&job, library::SaveTo::Over(id)).unwrap();
        assert!(lib.entries().contains(&second.entry), "same name, counts, writer and second");
        assert!(!a.finish_removal(second));
        assert!(a.status.contains("Nothing was deleted"), "{}", a.status);
        assert_eq!(lib.load_job(id).unwrap().parts[0].qty, 22);
        assert_eq!(a.parts[0].qty, 21);
    }

    #[test]
    fn deleting_the_last_shared_job_leaves_stock_and_opens_a_blank_draft() {
        let dir = new_library("delete_last");
        let mut a = demo7(&dir, &Clock::at(NOV_9_0920));
        let stock = stock_file(&dir);
        a.jobs.truncate(1);
        let id = a.job_lib_id.unwrap();
        assert!(a.delete_from_library(Kind::Job, id), "{}", a.status);
        assert_eq!(a.jobs.len(), 1);
        assert!(a.job_lib_id.is_none() && a.parts.is_empty() && a.held.is_empty());
        assert_eq!(stock_file(&dir), stock);
        assert!(a.library().unwrap().load_job(id).is_err());
    }

    #[test]
    fn escape_from_the_save_review_keeps_my_edits_and_the_other_pcs_stock() {
        let Refusal { dir, mut prog2, stock, record, id, .. } = refusal("conflict_escape");
        let qty = prog2.parts[0].qty;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(692.0, 461.0));
        let mut frame = |events| {
            let raw = egui::RawInput { events, screen_rect: Some(bounds), ..Default::default() };
            let mut out = ctx.run_pass(raw, |c| prog2.save_question_window(c));
            out.textures_delta.clear();
            shown_text(&out)
        };
        for _ in 0..4 { frame(vec![]); }
        let text = frame(vec![]);
        for hint in ["DEMO-7", "sam on PROG-1", "Your edits are unsaved", "discard your edits", "its own sheets", "Return its sheets", "Cancel"] {
            assert!(text.contains(hint), "{text}");
        }
        frame(vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert!(prog2.libui.question.is_none());
        assert_eq!(prog2.parts[0].qty, qty);
        assert_eq!(stock_file(&dir), stock);
        assert_eq!(std::fs::read(prog2.library().unwrap().path(Kind::Job, id)).unwrap(), record);
    }

    #[test]
    fn a_restore_during_a_part_save_keeps_the_reference_for_review() {
        let dir = new_library("restore_part_prompt");
        let clock = Clock::at(NOV_9_0920);
        let sam = Who::new("sam", "PROG-1");
        crate::engine::shop::start(&dir, "Acme", &sam, &clock, crate::updates::VERSION).unwrap();
        let backup = crate::engine::shop::backup_now(&dir, &Default::default(), &sam, &clock).unwrap().entry.name;
        let mut app = window(&dir, "kim", "PROG-2", &clock);
        app.open_job(0);
        app.parts[0].name = "DEMO-P1".into();
        app.save_part_to_library(0);
        let read = app.lib_read.parts["DEMO-P1"];
        clock.advance(Duration::from_secs(60));
        crate::engine::shop::restore(&dir, &backup, &sam, &clock, crate::updates::VERSION).unwrap();
        // The restore landed between finding the part and taking the write lock.
        let lib = app.library().unwrap();
        app.save_part_over(&lib, 0, library::SaveTo::Read(read));
        assert!(matches!(&app.libui.question, Some(SaveQuestion::Part { changed, .. })
            if changed.gone && changed.name == "DEMO-P1"));
        assert!(!lib.path(Kind::Product, read.id).exists());
        let ctx = egui::Context::default();
        for _ in 0..3 { ctx.run_pass(Default::default(), |c| app.save_question_window(c)).textures_delta.clear(); }
        let mut out = ctx.run_pass(Default::default(), |c| app.save_question_window(c));
        let text = shown_text(&out);
        out.textures_delta.clear();
        assert!(text.contains("Keep in job only") && text.contains("Save it again") && !text.contains("Overwrite"), "{text}");
        let review = app.libui.question.clone();
        app.keep_theirs();
        assert!(app.libui.question.is_none() && !lib.path(Kind::Product, read.id).exists());
        app.libui.question = review;
        app.overwrite_part();
        assert!(app.libui.question.is_none(), "{}", app.status);
        assert_eq!(app.library().unwrap().load_product(read.id).unwrap().part.name, "DEMO-P1");
    }

    /// LB7, LB8: PROG-1 and PROG-2 open library job DEMO-7; PROG-1 saves;
    /// PROG-2's save is refused, naming PROG-1 and the time, and asks what
    /// to do. It took nothing from stock and stored no remnants.
    #[test]
    fn a_save_over_a_job_another_pc_saved_since_takes_nothing_from_stock() {
        let r = refusal("refused_save");
        assert!(r.prog2.status.contains("sam on PROG-1, 9 Nov 09:30"), "{}", r.prog2.status);
        let q = r.prog2.libui.question.as_ref().expect("PROG-2 is asked what to do");
        assert!(matches!(q, SaveQuestion::Job(c) if c.saved_by(&r.clock) == "sam on PROG-1, 9 Nov 09:30"), "{q:?}");
        assert_eq!(stock_file(&r.dir), r.stock, "PROG-2's refused save changed the stock");
        assert!(made(&r.prog2).is_empty(), "PROG-2's refused save stored remnants");
        assert_eq!(std::fs::read(r.prog1.library().unwrap().path(Kind::Job, r.id)).unwrap(), r.record, "PROG-2's refused save wrote the job");
    }

    /// LB9 Reload theirs: PROG-2's job becomes the job as PROG-1 saved it,
    /// with nothing unsaved; the stock stays as it is; PROG-2's next save
    /// goes over the record.
    #[test]
    fn reload_theirs_takes_their_job_and_drops_mine() {
        let Refusal { dir, clock, prog1, mut prog2, id, stock, .. } = refusal("reload");
        prog2.reload_theirs();
        assert!(prog2.libui.question.is_none());
        assert_eq!((prog2.job_name.as_str(), prog2.parts[0].qty, prog2.job_lib_id), ("DEMO-7", 25, Some(id)));
        assert_eq!((&prog2.held, made(&prog2)), (&prog1.held, made(&prog1)), "it holds what PROG-1's save holds");
        assert!(!prog2.job_unsaved(prog2.cur_job));
        assert!(prog2.status.contains("sam on PROG-1"), "{}", prog2.status);
        assert_eq!(stock_file(&dir), stock);
        clock.advance(Duration::from_secs(60));
        prog2.parts[0].qty = 30;
        prog2.run_nesting();
        prog2.save_job_to_library();
        assert!(prog2.libui.question.is_none(), "{}", prog2.status);
        assert_eq!(prog2.job_lib_id, Some(id));
        prog2.lib_refresh();
        assert_eq!(listed(&prog2, Kind::Job), vec![("DEMO-7".to_string(), "Saved by kim on PROG-2, 9 Nov 09:36".to_string())]);
    }

    /// LB9 Save mine as a copy: PROG-2's job is saved as a new job under the
    /// first free name, which takes its own sheets from stock and stores its
    /// own remnant; PROG-1's DEMO-7 stays as PROG-1 saved it, with its
    /// sheets and remnant.
    #[test]
    fn save_mine_as_a_copy_makes_a_new_job_with_its_own_sheets() {
        let Refusal { dir, prog1, mut prog2, id, record, .. } = refusal("copy");
        let (sheets, remnants) = in_stock(&dir);
        prog2.save_mine_as_copy();
        assert!(prog2.libui.question.is_none(), "{}", prog2.status);
        assert_eq!((prog2.job_name.as_str(), prog2.parts[0].qty), ("DEMO-7 (1)", 40));
        assert!(prog2.job_lib_id.is_some_and(|c| c != id), "{}", prog2.status);
        assert_eq!(std::fs::read(prog1.library().unwrap().path(Kind::Job, id)).unwrap(), record, "PROG-1's DEMO-7 changed");
        prog2.lib_refresh();
        let mut names: Vec<String> = listed(&prog2, Kind::Job).into_iter().map(|(n, by)| format!("{n}: {by}")).collect();
        names.sort();
        assert_eq!(names, ["DEMO-7 (1): Saved by kim on PROG-2, 9 Nov 09:35", "DEMO-7: Saved by sam on PROG-1, 9 Nov 09:30"]);
        // The copy took its own sheets and stored its own remnant.
        let (left, now) = in_stock(&dir);
        assert!(holds(&prog2) > 0);
        assert_eq!(left, sheets - holds(&prog2));
        assert_eq!(made(&prog2).len(), 1, "{}", prog2.status);
        assert!(remnants.iter().all(|r| now.contains(r)) && now.contains(&made(&prog2)[0]), "{remnants:?} → {now:?}");
    }

    /// LB9 with JX16: a copy takes a name no other job in the Library holds,
    /// whatever its capitals. With "demo-7 (1)" saved in another folder,
    /// Save mine as a copy saves "DEMO-7 (2)".
    #[test]
    fn save_mine_as_a_copy_skips_a_name_another_job_holds() {
        let Refusal { dir, mut prog2, id, .. } = refusal("copy_taken");
        let taken = saved_elsewhere(&dir, "demo-7 (1)", "Acme");
        prog2.save_mine_as_copy();
        assert!(prog2.libui.question.is_none(), "{}", prog2.status);
        assert_eq!(prog2.job_name, "DEMO-7 (2)", "{}", prog2.status);
        assert!(prog2.job_lib_id.is_some_and(|c| c != id && c != taken), "{}", prog2.status);
    }

    /// LB9 Overwrite: PROG-2's job replaces PROG-1's. PROG-1's sheets go back
    /// to stock and its unused remnant comes out; PROG-2's are booked. If
    /// someone saves again before it is saved, it asks again.
    #[test]
    fn overwrite_replaces_their_job_and_their_stock() {
        let Refusal { dir, clock, mut prog1, mut prog2, id, .. } = refusal("overwrite");
        // PROG-1 saves once more while PROG-2 is choosing: asked again.
        clock.advance(Duration::from_secs(60));
        prog1.parts[0].qty = 26;
        prog1.run_nesting();
        remnant_line(&mut prog1);
        prog1.save_job_to_library();
        prog2.overwrite_theirs();
        let q = prog2.libui.question.as_ref().expect("asked again");
        assert!(matches!(q, SaveQuestion::Job(c) if c.saved_by(&clock) == "sam on PROG-1, 9 Nov 09:36"), "{q:?}");
        let theirs = made(&prog1);
        assert!(!theirs.is_empty());
        let (sheets, _) = in_stock(&dir);
        let before = sheets + holds(&prog1);
        prog2.overwrite_theirs();
        assert!(prog2.libui.question.is_none(), "{}", prog2.status);
        assert_eq!(prog2.job_lib_id, Some(id));
        let lib = prog2.library().unwrap();
        let rec = lib.load_job(id).unwrap();
        assert_eq!((rec.parts[0].qty, rec.saved.map(|s| s.by.label())), (40, Some("kim on PROG-2".to_string())));
        assert_eq!(lib.entries().iter().filter(|e| e.kind == Kind::Job).count(), 1);
        let (left, now) = in_stock(&dir);
        assert_eq!(left, before - holds(&prog2), "PROG-1's sheets went back, PROG-2's were taken");
        assert!(theirs.iter().all(|r| !now.contains(r)), "PROG-1's remnants are still in stock: {theirs:?} in {now:?}");
        assert_eq!(made(&prog2).len(), 1);
        assert!(now.contains(&made(&prog2)[0]));
    }

    /// BK12 (review S1): DEMO-7 is saved after the shop's backup, taking
    /// sheets from stock; restoring the backup takes it out and puts the
    /// sheets back. PROG-1, which still has it open, is asked before saving
    /// (a restore took it out, with no "Reload theirs"); nothing is written
    /// and nothing taken. "Save it again" puts it back under its number,
    /// its sheets taken afresh from the stock as restored.
    #[test]
    fn a_job_a_restore_took_out_asks_and_saved_again_books_its_sheets_afresh() {
        let dir = new_library("restore_gone");
        let clock = Clock::at(NOV_9_0920);
        let sam = Who::new("sam", "PROG-1");
        crate::engine::shop::start(&dir, "Acme", &sam, &clock, crate::updates::VERSION).unwrap();
        let mut s = crate::stock::Stock::default();
        s.add_sheet(crate::stock::Item::sheet("S3000", 0, 10.0, 3000.0, 1500.0, 12), true).unwrap();
        s.save(&dir).unwrap();
        let backup = crate::engine::shop::backup_now(&dir, &Default::default(), &sam, &clock).unwrap().entry.name;
        clock.advance(Duration::from_secs(10 * 60));
        let mut prog1 = demo7(&dir, &clock);
        let id = prog1.job_lib_id.unwrap();
        assert!(holds(&prog1) > 0);
        assert_eq!(in_stock(&dir).0, 12 - holds(&prog1));
        clock.advance(Duration::from_secs(60));
        crate::engine::shop::restore(&dir, &backup, &sam, &clock, crate::updates::VERSION).unwrap();
        assert_eq!(in_stock(&dir).0, 12, "the restore put the sheets back");
        let record = prog1.library().unwrap().path(Kind::Job, id);
        assert!(!record.exists());
        clock.advance(Duration::from_secs(60));
        prog1.parts[0].qty = 25;
        prog1.run_nesting();
        prog1.save_job_to_library();
        assert!(matches!(&prog1.libui.question, Some(SaveQuestion::Job(c)) if c.gone && c.id == id), "it didn't ask: {}", prog1.status);
        assert!(prog1.status.contains("taken out of the library by a restore"), "{}", prog1.status);
        assert!(!record.exists(), "saved without asking");
        assert_eq!(in_stock(&dir).0, 12, "a refused save took sheets");
        prog1.overwrite_theirs();
        assert!(prog1.libui.question.is_none(), "{}", prog1.status);
        assert_eq!(prog1.job_lib_id, Some(id));
        assert_eq!(prog1.library().unwrap().load_job(id).unwrap().parts[0].qty, 25);
        assert!(holds(&prog1) > 0);
        assert_eq!(in_stock(&dir).0, 12 - holds(&prog1), "its sheets weren't taken afresh from the stock as restored");
    }

    /// LB9, JX15: DEMO-7 sits in folder Acme/2026-11. Each answer to PROG-2's
    /// refused save leaves it there: Save mine as a copy files the copy next
    /// to it, Overwrite saves over it where it is, and a job reloaded from
    /// there saves over it where it is too.
    #[test]
    fn the_answers_keep_the_job_in_its_folder_and_file_the_copy_next_to_it() {
        use crate::folders::TOP;
        let dir = new_library("answer_folders");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = demo7(&dir, &clock);
        let id = prog1.job_lib_id.unwrap();
        let acme = prog1.lib_new_folder(Kind::Job, TOP).unwrap();
        assert!(prog1.lib_rename_folder(Kind::Job, acme, "Acme"), "{}", prog1.status);
        let nov = prog1.lib_new_folder(Kind::Job, acme).unwrap();
        assert!(prog1.lib_rename_folder(Kind::Job, nov, "2026-11"), "{}", prog1.status);
        prog1.lib_cut(Kind::Job, super::LibItem::Job(id));
        assert!(prog1.lib_paste(Kind::Job, nov), "{}", prog1.status);
        let outline = |a: &mut App| {
            a.lib_refresh();
            // The jobs in Acme/2026-11 (the folder's own line left out).
            a.library_outline().into_iter().filter(|l| l.starts_with("Acme/2026-11/") && !l.ends_with('/')).collect::<Vec<_>>()
        };
        // PROG-2 opens it from there; PROG-1 saves it; PROG-2's save is refused.
        let mut prog2 = stock_window(&dir, "kim", "PROG-2", &clock);
        let refused = |prog1: &mut App, prog2: &mut App| {
            clock.advance(Duration::from_secs(60));
            prog1.parts[0].qty += 1;
            prog1.save_job_to_library();
            assert!(prog1.libui.question.is_none(), "{}", prog1.status);
            prog2.parts[0].qty += 2;
            prog2.save_job_to_library();
            assert!(matches!(prog2.libui.question, Some(SaveQuestion::Job(_))), "{}", prog2.status);
        };
        prog2.open_library_job(id);
        refused(&mut prog1, &mut prog2);
        // Save mine as a copy: next to theirs.
        prog2.save_mine_as_copy();
        assert_eq!(prog2.job_name, "DEMO-7 (1)", "{}", prog2.status);
        assert_eq!(outline(&mut prog2), ["Acme/2026-11/DEMO-7", "Acme/2026-11/DEMO-7 (1)"]);
        // Overwrite: over theirs, where it is.
        prog2.open_library_job(id);
        refused(&mut prog1, &mut prog2);
        prog2.overwrite_theirs();
        assert!(prog2.libui.question.is_none() && prog2.job_lib_id == Some(id), "{}", prog2.status);
        assert_eq!(outline(&mut prog2), ["Acme/2026-11/DEMO-7", "Acme/2026-11/DEMO-7 (1)"]);
        // Reload theirs (PROG-1, which still has DEMO-7 open): it sits in an
        // Open jobs folder named like its Library folder, and its next save
        // goes over it, where it is.
        refused(&mut prog2, &mut prog1);
        prog1.reload_theirs();
        assert_eq!((prog1.job_lib_id, prog1.jobs[prog1.cur_job].week.as_str()), (Some(id), "2026-11"));
        prog1.parts[0].qty += 1;
        prog1.save_job_to_library();
        assert!(prog1.libui.question.is_none() && prog1.job_lib_id == Some(id), "{}", prog1.status);
        assert_eq!(outline(&mut prog1), ["Acme/2026-11/DEMO-7", "Acme/2026-11/DEMO-7 (1)"]);
        assert_eq!(prog1.library().unwrap().entries().iter().filter(|e| e.kind == Kind::Job).count(), 2);
    }

    /// LB5, LB6: two windows on two PCs, one Library: each saves a job, and
    /// both Library lists show each job with who saved it and when.
    #[test]
    fn two_pcs_saving_jobs_see_who_saved_each_and_when() {
        let dir = new_library("jobs");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = window(&dir, "sam", "PROG-1", &clock);
        let mut prog2 = window(&dir, "kim", "PROG-2", &clock);
        prog1.open_job(0);
        prog1.save_job_to_library();
        let first = prog1.job_name.clone();
        clock.advance(Duration::from_secs(25 * 60));
        prog2.open_job(1);
        prog2.save_job_to_library();
        let second = prog2.job_name.clone();
        assert_ne!(first, second);
        for a in [&mut prog1, &mut prog2] {
            a.lib_refresh();
            assert_eq!(
                listed(a, Kind::Job),
                {
                    let mut v = vec![(first.clone(), "Saved by sam on PROG-1, 9 Nov 09:20".to_string()), (second.clone(), "Saved by kim on PROG-2, 9 Nov 09:45".to_string())];
                    v.sort();
                    v
                }
            );
        }
    }

    /// LB5, LB6: the same for library parts, in the Library window and in
    /// Add product's library list.
    #[test]
    fn two_pcs_saving_library_parts_see_who_saved_each_and_when() {
        let dir = new_library("parts");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = window(&dir, "sam", "PROG-1", &clock);
        let mut prog2 = window(&dir, "kim", "PROG-2", &clock);
        prog1.open_job(0);
        prog1.save_part_to_library(0);
        let first = prog1.parts[0].name.clone();
        clock.advance(Duration::from_secs(10 * 60));
        prog2.open_job(0);
        prog2.parts[1].name = "DEMO-P2".into();
        prog2.save_part_to_library(1);
        let mut want = vec![(first.clone(), "Saved by sam on PROG-1, 9 Nov 09:20".to_string()), ("DEMO-P2".to_string(), "Saved by kim on PROG-2, 9 Nov 09:30".to_string())];
        want.sort();
        for a in [&mut prog1, &mut prog2] {
            a.lib_refresh();
            assert_eq!(listed(a, Kind::Product), want);
            let mut menu: Vec<(String, String)> = a.libui.products.iter().map(|(e, p)| (p.name.clone(), e.saved_note(&a.clock))).collect();
            menu.sort();
            assert_eq!(menu, want, "Add product's library list");
        }
        // PROG-2 saves its own part of that name over PROG-1's (asked first,
        // LB7): it's PROG-2's now.
        clock.advance(Duration::from_secs(60));
        prog2.save_part_to_library(0);
        prog2.overwrite_part();
        prog1.lib_refresh();
        assert!(listed(&prog1, Kind::Product).contains(&(first, "Saved by kim on PROG-2, 9 Nov 09:31".to_string())), "{:?}", listed(&prog1, Kind::Product));
    }

    #[test]
    fn recent_job_titles_use_either_style_of_folder_separator() {
        assert_eq!(super::recent_name(r"C:\Jobs\DEMO.v2.snjob"), (r"C:\Jobs", "DEMO.v2"));
        assert_eq!(super::recent_name("Samples/DEMO.snjob"), ("Samples", "DEMO"));
        assert_eq!(super::recent_name("DEMO"), ("", "DEMO"));
    }

    /// Recent job files: a new list is looked at at once; the same list is
    /// looked at again in the background, so a file deleted since shows as
    /// gone within a second or so, and one put back as there.
    #[test]
    fn recent_job_files_are_looked_at_again_in_the_background() {
        let d = crate::testdir::TestDir::made("libui_recent_look");
        let (a, b) = (d.join("DEMO-1.snjob"), d.join("DEMO-2.snjob"));
        std::fs::write(&a, "x").unwrap();
        let list = vec![a.display().to_string(), b.display().to_string()];
        let mut look = super::RecentLook::default();
        assert_eq!(look.there(&list, None), [true, false]);
        let wait_for = |look: &mut super::RecentLook, want: [bool; 2]| {
            let t = std::time::Instant::now();
            while look.there(&list, None) != want {
                assert!(t.elapsed() < Duration::from_secs(20), "never saw {want:?}");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        std::fs::write(&b, "x").unwrap();
        std::fs::remove_file(&a).unwrap();
        wait_for(&mut look, [false, true]);
        // Another list: looked at at once.
        let other = vec![b.display().to_string()];
        assert_eq!(look.there(&other, None), [true]);
        assert_eq!(look.there(&list, None), [false, true]);
        std::fs::write(&a, "x").unwrap();
        wait_for(&mut look, [true, true]);
    }

    /// Add product's library parts as a window holds them: each list line
    /// with its part as written to a job.
    fn held_parts(a: &App) -> Vec<(library::Entry, String)> {
        a.libui.products.iter().map(|(e, p)| (e.clone(), serde_json::to_string(p).unwrap())).collect()
    }

    /// After this window's own saves and deletes, the library parts it keeps
    /// from before are what a full read of the Library gives: after adding
    /// a job's products, saving one over (here and on another PC), saving a
    /// new one, saving a job, deleting a part, and a part whose file can no
    /// longer be read.
    #[test]
    fn library_parts_kept_after_own_saves_match_a_full_read() {
        let dir = new_library("kept_parts");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = window(&dir, "sam", "PROG-1", &clock);
        let mut prog2 = window(&dir, "kim", "PROG-2", &clock);
        let same_as_full = |a: &App, what: &str| {
            let mut fresh = window(&dir, "sam", "PROG-1", &clock);
            fresh.lib_refresh();
            assert_eq!(held_parts(a), held_parts(&fresh), "{what}");
        };
        prog1.open_job(0);
        prog1.lib_refresh();
        prog1.add_products_to_library();
        assert!(prog1.libui.products.len() >= 2, "{}", prog1.status);
        same_as_full(&prog1, "products added");
        clock.advance(Duration::from_secs(60));
        prog1.parts[0].w += 7.0;
        prog1.save_part_to_library(0);
        same_as_full(&prog1, "one saved over");
        // Saved over again in the same second with a change its list line
        // doesn't show: the part as saved now, not as first saved.
        prog1.parts[0].rotate = !prog1.parts[0].rotate;
        prog1.save_part_to_library(0);
        same_as_full(&prog1, "saved over twice in one second");
        // Another PC saves a part over: this window's next own save reads it.
        clock.advance(Duration::from_secs(60));
        prog2.open_job(0);
        prog2.lib_refresh();
        prog2.parts[1].w += 11.0;
        prog2.save_part_to_library(1);
        if prog2.libui.question.is_some() {
            prog2.overwrite_part();
        }
        clock.advance(Duration::from_secs(60));
        prog1.parts[0].name = "DEMO-NEW".into();
        prog1.save_part_to_library(0);
        same_as_full(&prog1, "a new one saved after another PC's save");
        prog1.save_job_to_library();
        same_as_full(&prog1, "a job saved");
        let id = prog1.libui.products.last().unwrap().0.id;
        assert!(prog1.delete_from_library(Kind::Product, id), "{}", prog1.status);
        same_as_full(&prog1, "a part deleted");
        // A part saved by another PC whose file can't be read: left out.
        clock.advance(Duration::from_secs(60));
        prog2.parts[0].name = "DEMO-BROKEN".into();
        prog2.save_part_to_library(0);
        let broken = prog2.library().unwrap().entries().into_iter().find(|e| e.name == "DEMO-BROKEN").unwrap();
        std::fs::write(prog2.library().unwrap().path(Kind::Product, broken.id), "not a part").unwrap();
        prog1.save_job_to_library();
        assert!(!prog1.libui.products.iter().any(|p| p.0.id == broken.id));
        same_as_full(&prog1, "a part that can't be read");
    }

    /// Another Library folder holding a copy of this one, where the same
    /// person on this PC saved one part over in the same second (its list
    /// line is the same, the part isn't): after picking that folder, the
    /// first own save holds that Library's parts, not the first one's.
    #[test]
    fn library_parts_kept_are_the_library_folders_in_use() {
        let dir = new_library("kept_parts_folder");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = window(&dir, "sam", "PROG-1", &clock);
        prog1.open_job(0);
        prog1.lib_refresh();
        prog1.add_products_to_library();
        assert!(!prog1.libui.products.is_empty(), "{}", prog1.status);
        let copy = new_library("kept_parts_folder_copy");
        fn copy_all(from: &Path, to: &Path) {
            std::fs::create_dir_all(to).unwrap();
            for f in std::fs::read_dir(from).unwrap().flatten() {
                let t = to.join(f.file_name());
                if f.file_type().unwrap().is_dir() { copy_all(&f.path(), &t) } else { std::fs::copy(f.path(), &t).map(|_| ()).unwrap() }
            }
        }
        copy_all(&dir, &copy);
        let mut there = window(&copy, "sam", "PROG-1", &clock);
        there.open_job(0);
        let name = there.parts[0].name.clone();
        let line = |a: &App| a.library().unwrap().entries().into_iter().find(|e| e.kind == Kind::Product && e.name == name).unwrap();
        let before = line(&there);
        there.parts[0].rotate = !there.parts[0].rotate;
        there.save_part_to_library(0);
        if there.libui.question.is_some() {
            there.overwrite_part();
        }
        assert_eq!(line(&there), before, "the same line: {}", there.status);
        prog1.cfg.library_dir = copy.display().to_string();
        prog1.library_folder_changed();
        // Saved there as a new job: job names are unique in a Library.
        prog1.job_name = "DEMO-OTHER-LIBRARY".into();
        prog1.save_job_to_library();
        assert_eq!(prog1.libui.products_dir.as_deref(), Some(prog1.library_dir().as_path()), "{}", prog1.status);
        let mut fresh = window(&copy, "sam", "PROG-1", &clock);
        fresh.lib_refresh();
        assert_eq!(held_parts(&prog1), held_parts(&fresh));
    }

    /// The library part named `name`, as PROG-1 sees it: its width, and who
    /// saved it when.
    fn library_part(a: &App, name: &str) -> Option<(f64, String)> {
        let lib = a.library().unwrap();
        let e = lib.entries().into_iter().find(|e| e.kind == Kind::Product && e.name == name)?;
        Some((lib.load_product(e.id).unwrap().part.w, e.saved_note(&a.clock)))
    }

    /// LB7: a library part added to a job a second time, after someone saved
    /// it again, leaves the first one as it read it: saving that one asks,
    /// and their save stays.
    #[test]
    fn a_library_part_added_twice_keeps_what_the_first_one_read() {
        let dir = new_library("part_twice");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = window(&dir, "sam", "PROG-1", &clock);
        let mut prog2 = window(&dir, "kim", "PROG-2", &clock);
        prog1.open_job(0);
        prog1.parts[0].name = "DEMO-P1".into();
        prog1.save_part_to_library(0);
        let id = prog1.library().unwrap().find_product("DEMO-P1").unwrap();
        prog2.open_job(0);
        prog2.add_library_product(id);
        let first = prog2.parts.len() - 1;
        clock.advance(Duration::from_secs(10 * 60));
        prog1.parts[0].w += 10.0;
        prog1.save_part_to_library(0);
        let theirs = library_part(&prog1, "DEMO-P1");
        prog2.add_library_product(id);
        prog2.save_part_to_library(first);
        assert!(matches!(&prog2.libui.question, Some(SaveQuestion::Part { part, .. }) if *part == first), "{}", prog2.status);
        prog2.switch_workspace(crate::Workspace::Tube);
        assert!(prog2.libui.question.is_none());
        assert_eq!(library_part(&prog1, "DEMO-P1"), theirs);
    }

    /// LB9: a part question is about the job it was asked in. Answered once
    /// another job is in front, it saves nothing: that job's part of the
    /// same name never replaces the library part, or takes a new name.
    #[test]
    fn a_part_question_answered_in_another_job_saves_nothing() {
        let dir = new_library("part_question_other_job");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = window(&dir, "sam", "PROG-1", &clock);
        let mut prog2 = window(&dir, "kim", "PROG-2", &clock);
        prog1.open_job(0);
        prog1.parts[0].name = "DEMO-P1".into();
        prog1.save_part_to_library(0);
        let theirs = library_part(&prog1, "DEMO-P1");
        prog2.open_job(1);
        prog2.parts[0].name = "DEMO-P1".into();
        prog2.parts[0].w += 70.0;
        prog2.open_job(0);
        prog2.parts[0].name = "DEMO-P1".into();
        prog2.save_part_to_library(0);
        assert!(matches!(prog2.libui.question, Some(SaveQuestion::Part { part: 0, .. })), "{}", prog2.status);
        prog2.open_job(1);
        prog2.overwrite_part();
        assert_eq!(library_part(&prog1, "DEMO-P1"), theirs, "the other job's part replaced the library part");
        prog2.save_part_under_new_name();
        assert_eq!((prog2.parts[0].name.as_str(), library_part(&prog1, "DEMO-P1 (1)")), ("DEMO-P1", None));
    }

    /// LB8, LB13: a Library job saved to a file on this PC leaves the stock
    /// alone: its sheets are booked when it's saved to the Library, after
    /// the revision check. The file is a copy holding none of its sheets, so
    /// opening and saving it can never give back a sheet the record holds.
    #[test]
    fn a_library_job_saved_to_a_file_leaves_the_stock_alone() {
        let dir = new_library("lib_job_to_file");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = demo7(&dir, &clock);
        let (held, stock) = (holds(&prog1), in_stock(&dir));
        assert!(held > 1, "DEMO-7 holds {held} sheets");
        prog1.parts[0].qty = 5;
        prog1.run_nesting();
        let file = crate::testdir::run_dir().join("libui_lib_job_to_file.snjob");
        prog1.save_job_to(&file);
        assert_eq!(in_stock(&dir), stock, "saving to a file changed the stock: {}", prog1.status);
        let copy = crate::jobfile::load(&file).unwrap();
        assert!(copy.held.is_empty() && !copy.booked && copy.library.is_none(), "the file holds stock: {:?}", copy.held);
        // The open job still holds what its record holds; Save to library books the change.
        assert_eq!(holds(&prog1), held);
        prog1.save_job_to_library();
        assert_eq!(holds(&prog1), prog1.result.sheets.len() as i32, "{}", prog1.status);
        assert_eq!(in_stock(&dir).0, stock.0 + held - holds(&prog1));
        let _ = std::fs::remove_file(&file);
    }

    /// LB9: a part question goes with the job it was asked in, also when
    /// that job is deleted or closed: the next job's part of the same name
    /// never replaces the library part.
    #[test]
    fn a_part_question_dropped_with_its_deleted_job_saves_nothing() {
        let dir = new_library("part_question_deleted_job");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = window(&dir, "sam", "PROG-1", &clock);
        let mut prog2 = window(&dir, "kim", "PROG-2", &clock);
        prog1.open_job(0);
        prog1.parts[0].name = "DEMO-P1".into();
        prog1.save_part_to_library(0);
        let theirs = library_part(&prog1, "DEMO-P1");
        prog2.open_job(1);
        prog2.parts[0].name = "DEMO-P1".into();
        prog2.parts[0].w += 70.0;
        prog2.open_job(0);
        prog2.parts[0].name = "DEMO-P1".into();
        prog2.save_part_to_library(0);
        assert!(matches!(prog2.libui.question, Some(SaveQuestion::Part { part: 0, .. })), "{}", prog2.status);
        prog2.delete_job(0);
        assert_eq!(prog2.parts[0].name, "DEMO-P1", "the next job's part has the same name");
        prog2.overwrite_part();
        assert_eq!(library_part(&prog1, "DEMO-P1"), theirs, "the next job's part replaced the library part");
        prog2.save_part_under_new_name();
        assert_eq!((prog2.parts[0].name.as_str(), library_part(&prog1, "DEMO-P1 (1)")), ("DEMO-P1", None));
    }

    /// LB13: a Library job's file is a copy; the window doesn't follow it.
    /// An agent's change to the copy never reaches the Library job, so its
    /// next Save to library takes from stock only what the change needs, not
    /// its sheets again.
    #[test]
    fn an_agents_change_to_a_library_jobs_file_copy_takes_no_sheets_twice() {
        let dir = new_library("lib_job_file_agent");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = demo7(&dir, &clock);
        let held = holds(&prog1);
        assert_eq!(12 - in_stock(&dir).0, held, "DEMO-7 took its sheets");
        let file = crate::testdir::run_dir().join("libui_lib_job_file_agent.snjob");
        prog1.save_job_to(&file);
        assert!(prog1.job_path.is_none() && prog1.job_link.is_none(), "the copy became the job's own file");
        // An agent adds a part to the file (the CLI's way); the window looks.
        crate::filewatch::filewatch_tests::wait_tick(&file);
        let mut s = crate::engine::session::Session::new(crate::engine::Ctx::builtin());
        s.call("add-shape", Some(file.to_str().unwrap()), &serde_json::json!({"shape": "disc", "w": 150, "qty": 2, "name": "From agent"})).unwrap();
        prog1.disk_poll = -10.0;
        prog1.watch_job_file(&egui::Context::default());
        assert!(!prog1.parts.iter().any(|p| p.name == "From agent"), "the window followed the copy: {}", prog1.status);
        assert_eq!(holds(&prog1), held, "the job's booking was dropped");
        prog1.save_job_to_library();
        assert_eq!(12 - in_stock(&dir).0, holds(&prog1), "the sheets were taken twice: {}", prog1.status);
        let _ = std::fs::remove_file(&file);
    }

    /// LB7: a job saved to a file and opened again still knows the library
    /// parts it read: saving one back goes over it without asking.
    #[test]
    fn a_job_file_remembers_the_library_parts_it_read() {
        let dir = new_library("part_in_file");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = window(&dir, "sam", "PROG-1", &clock);
        let mut prog2 = window(&dir, "kim", "PROG-2", &clock);
        prog1.open_job(0);
        prog1.parts[0].name = "DEMO-P1".into();
        prog1.save_part_to_library(0);
        let id = prog1.library().unwrap().find_product("DEMO-P1").unwrap();
        prog2.open_job(0);
        prog2.add_library_product(id);
        let path = dir.join("DEMO-8.snjob");
        prog2.save_job_to(&path);
        prog2.open_job_file(&path);
        let mine = prog2.parts.iter().position(|p| p.name == "DEMO-P1").unwrap();
        prog2.parts[mine].w += 50.0;
        prog2.save_part_to_library(mine);
        assert!(prog2.libui.question.is_none(), "{}", prog2.status);
        assert_eq!(library_part(&prog1, "DEMO-P1").map(|t| t.0), Some(prog2.parts[mine].w));
    }

    /// LB13: Overwrite answered once the Library can't be reached changes
    /// nothing in the job, and the question stays.
    #[test]
    fn overwrite_once_the_library_cant_be_reached_changes_nothing() {
        let dir = new_library("overwrite_gone");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = demo7(&dir, &clock);
        let id = prog1.job_lib_id.unwrap();
        let mut prog2 = stock_window(&dir, "kim", "PROG-2", &clock);
        prog2.open_library_job(id);
        clock.advance(Duration::from_secs(60));
        prog1.parts[0].qty += 1;
        prog1.save_job_to_library();
        prog2.parts[0].qty += 2;
        prog2.save_job_to_library();
        assert!(matches!(prog2.libui.question, Some(SaveQuestion::Job(_))), "{}", prog2.status);
        let job = serde_json::to_string(&prog2.current_jobfile()).unwrap();
        let away = dir.with_extension("away");
        std::fs::rename(&dir, &away).unwrap();
        prog2.overwrite_theirs();
        assert!(prog2.status.contains("can't be reached"), "{}", prog2.status);
        assert!(matches!(prog2.libui.question, Some(SaveQuestion::Job(_))), "the question went: {}", prog2.status);
        assert_eq!(serde_json::to_string(&prog2.current_jobfile()).unwrap(), job, "the refused Overwrite changed the job");
        let _ = std::fs::remove_dir_all(&away);
    }

    /// LB13: the share drops while Overwrite is saving, just after it found
    /// the Library: the job, its stock and the question stay as they were.
    #[test]
    fn overwrite_cut_off_while_saving_changes_nothing() {
        let dir = new_library("overwrite_cut_off");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = demo7(&dir, &clock);
        let id = prog1.job_lib_id.unwrap();
        let mut prog2 = stock_window(&dir, "kim", "PROG-2", &clock);
        prog2.open_library_job(id);
        clock.advance(Duration::from_secs(60));
        prog1.parts[0].qty += 1;
        prog1.save_job_to_library();
        prog2.parts[0].qty += 2;
        prog2.save_job_to_library();
        assert!(matches!(prog2.libui.question, Some(SaveQuestion::Job(_))), "{}", prog2.status);
        let job = serde_json::to_string(&prog2.current_jobfile()).unwrap();
        let stock = std::fs::read_to_string(Stock::file(&dir)).unwrap();
        let away = dir.with_extension("away");
        {
            let (dir, away) = (dir.to_path_buf(), away.clone());
            crate::shared::hooks::set(move |s| {
                if s == "library reached" {
                    std::fs::rename(&dir, &away).unwrap();
                }
            });
        }
        prog2.overwrite_theirs();
        crate::shared::hooks::clear();
        assert!(prog2.status.contains("can't be reached"), "{}", prog2.status);
        assert!(matches!(prog2.libui.question, Some(SaveQuestion::Job(_))), "the question went: {}", prog2.status);
        assert!(prog2.libui.overwrite.is_none());
        assert_eq!(serde_json::to_string(&prog2.current_jobfile()).unwrap(), job, "the refused Overwrite changed the job");
        assert_eq!(std::fs::read_to_string(Stock::file(&away)).unwrap(), stock, "the refused Overwrite changed the stock");
        // Back again: a plain Save still asks, it doesn't overwrite unasked.
        std::fs::rename(&away, &dir).unwrap();
        prog2.libui.question = None;
        prog2.save_job_to_library();
        assert!(matches!(prog2.libui.question, Some(SaveQuestion::Job(_))), "{}", prog2.status);
    }

    /// LB9: Overwrite gave their sheets back and booked this job, then its
    /// record couldn't be stored (the Library's list was in the way). Saving
    /// again finishes it without asking: their sheets went back once and
    /// this job's were taken once.
    #[test]
    fn overwrite_whose_record_couldnt_be_stored_finishes_on_the_next_save() {
        let Refusal { dir, prog1, mut prog2, id, .. } = refusal("overwrite_store_fails");
        let (sheets, _) = in_stock(&dir);
        let before = sheets + holds(&prog1);
        {
            let index = dir.join(crate::library::INDEX);
            crate::shared::hooks::set(move |s| {
                if s == "record written" && index.is_file() {
                    std::fs::remove_file(&index).unwrap();
                    std::fs::create_dir_all(index.join("in the way")).unwrap();
                }
            });
        }
        prog2.overwrite_theirs();
        crate::shared::hooks::clear();
        assert!(prog2.status.contains("Couldn't save"), "{}", prog2.status);
        assert_eq!(prog2.library().unwrap().load_job(id).unwrap().parts[0].qty, 25, "their save was replaced");
        std::fs::remove_dir_all(dir.join(crate::library::INDEX)).unwrap();
        prog2.library().unwrap().rebuild_index().unwrap();
        prog2.save_job_to_library();
        assert!(prog2.libui.question.is_none(), "asked again: {}", prog2.status);
        assert_eq!(prog2.library().unwrap().load_job(id).unwrap().parts[0].qty, 40);
        let (left, _) = in_stock(&dir);
        assert_eq!(left, before - holds(&prog2), "PROG-1's sheets went back once, PROG-2's were taken once");
    }

    /// LB9 with Prompt for references: Overwrite books the job as a new one,
    /// so the remnants it had stored are named again before anything is
    /// saved.
    #[test]
    fn overwrite_asks_for_the_names_of_every_remnant_it_stores() {
        let dir = new_library("overwrite_names");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = demo7(&dir, &clock);
        let id = prog1.job_lib_id.unwrap();
        remnant_line(&mut prog1);
        prog1.save_job_to_library();
        assert!(!made(&prog1).is_empty(), "{}", prog1.status);
        let mut prog2 = stock_window(&dir, "kim", "PROG-2", &clock);
        prog2.open_library_job(id);
        assert_eq!(made(&prog2), made(&prog1));
        clock.advance(Duration::from_secs(60));
        prog1.save_job_to_library();
        prog2.save_job_to_library();
        assert!(matches!(prog2.libui.question, Some(SaveQuestion::Job(_))), "{}", prog2.status);
        prog2.cfg.stock.prompt_remnant_ref = true;
        let stock = stock_file(&dir);
        prog2.overwrite_theirs();
        let nm = prog2.naming.as_ref().expect("asked for the remnants' names");
        assert_eq!(nm.rows.len(), made(&prog2).len());
        assert_eq!(stock_file(&dir), stock, "something was saved before they were named");
    }

    /// LB7, LB9: PROG-1 and PROG-2 added library part DEMO-P1 to their jobs;
    /// PROG-1 saved it again. PROG-2's Save to library of its DEMO-P1 asks,
    /// naming PROG-1 and the time, and saves nothing until answered: Keep
    /// theirs, Save mine under a new name, or Overwrite.
    #[test]
    fn saving_a_library_part_someone_saved_since_it_was_added_asks_first() {
        let dir = new_library("part_question");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = window(&dir, "sam", "PROG-1", &clock);
        let mut prog2 = window(&dir, "kim", "PROG-2", &clock);
        prog1.open_job(0);
        prog1.parts[0].name = "DEMO-P1".into();
        prog1.save_part_to_library(0);
        let id = prog1.library().unwrap().find_product("DEMO-P1").unwrap();
        prog2.open_job(0);
        prog2.add_library_product(id);
        let mine = prog2.parts.len() - 1;
        // PROG-1 saves it again (its own, as it last saved it: no question).
        clock.advance(Duration::from_secs(10 * 60));
        prog1.parts[0].w += 10.0;
        prog1.save_part_to_library(0);
        assert!(prog1.libui.question.is_none(), "{}", prog1.status);
        let theirs = library_part(&prog1, "DEMO-P1");
        assert_eq!(theirs.as_ref().map(|t| t.1.as_str()), Some("Saved by sam on PROG-1, 9 Nov 09:30"));
        // PROG-2 changes its copy and saves it: asked, nothing saved.
        clock.advance(Duration::from_secs(5 * 60));
        prog2.parts[mine].w += 50.0;
        prog2.save_part_to_library(mine);
        assert!(prog2.status.contains("sam on PROG-1, 9 Nov 09:30"), "{}", prog2.status);
        assert!(matches!(&prog2.libui.question, Some(SaveQuestion::Part { part, changed, added: true }) if *part == mine && changed.name == "DEMO-P1"), "{:?}", prog2.libui.question);
        assert_eq!(library_part(&prog1, "DEMO-P1"), theirs);
        // Keep theirs: nothing saved, the job's part as it was; asked again
        // on the next save.
        let kept = prog2.parts[mine].clone();
        prog2.keep_theirs();
        assert!(prog2.libui.question.is_none());
        assert_eq!(library_part(&prog1, "DEMO-P1"), theirs);
        assert_eq!((prog2.parts[mine].name.as_str(), prog2.parts[mine].w), (kept.name.as_str(), kept.w));
        prog2.save_part_to_library(mine);
        assert!(prog2.libui.question.is_some(), "{}", prog2.status);
        // Save mine under a new name: the job's part takes the first free
        // name and is saved as a new library part; theirs stays.
        prog2.save_part_under_new_name();
        assert!(prog2.libui.question.is_none(), "{}", prog2.status);
        assert_eq!(prog2.parts[mine].name, "DEMO-P1 (1)");
        assert_eq!(library_part(&prog1, "DEMO-P1"), theirs);
        assert_eq!(library_part(&prog1, "DEMO-P1 (1)"), Some((kept.w, "Saved by kim on PROG-2, 9 Nov 09:35".to_string())));
        // Saved again, it goes over its own new record without asking.
        prog2.parts[mine].w += 5.0;
        prog2.save_part_to_library(mine);
        assert!(prog2.libui.question.is_none(), "{}", prog2.status);
        assert_eq!(library_part(&prog1, "DEMO-P1 (1)").map(|p| p.0), Some(kept.w + 5.0));
        // Overwrite: PROG-2 adds DEMO-P1 again, PROG-1 saves it again, PROG-2
        // saves its changed copy and overwrites theirs.
        prog2.add_library_product(id);
        let again = prog2.parts.len() - 1;
        clock.advance(Duration::from_secs(60));
        prog1.parts[0].w += 10.0;
        prog1.save_part_to_library(0);
        clock.advance(Duration::from_secs(60));
        prog2.parts[again].w = 777.0;
        prog2.save_part_to_library(again);
        assert!(prog2.status.contains("sam on PROG-1, 9 Nov 09:36"), "{}", prog2.status);
        prog2.overwrite_part();
        assert!(prog2.libui.question.is_none(), "{}", prog2.status);
        assert_eq!(library_part(&prog1, "DEMO-P1"), Some((777.0, "Saved by kim on PROG-2, 9 Nov 09:37".to_string())));
    }

    /// LB7: a part that wasn't added from the Library, saved under a name a
    /// library part already has, asks too: it would replace that part.
    #[test]
    fn saving_a_part_under_a_library_parts_name_asks_first() {
        let dir = new_library("part_unread");
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = window(&dir, "sam", "PROG-1", &clock);
        let mut prog2 = window(&dir, "kim", "PROG-2", &clock);
        prog1.open_job(0);
        prog1.save_part_to_library(0);
        let name = prog1.parts[0].name.clone();
        let theirs = library_part(&prog1, &name);
        prog2.open_job(0);
        assert_eq!(prog2.parts[0].name, name);
        prog2.parts[0].w += 50.0;
        prog2.save_part_to_library(0);
        assert!(matches!(&prog2.libui.question, Some(SaveQuestion::Part { part: 0, added: false, .. })), "{}", prog2.status);
        assert!(prog2.status.contains("sam on PROG-1, 9 Nov 09:20"), "{}", prog2.status);
        assert_eq!(library_part(&prog1, &name), theirs);
    }

    /// A folder of the test's own; the Library folder in it isn't made.
    fn scratch(tag: &str) -> crate::testdir::TestDir {
        let d = crate::testdir::TestDir::made(&format!("unreachable_{tag}"));
        d
    }

    /// The text a few frames of `f` leave on screen (the last frame's).
    fn shown(ctx: &egui::Context, mut f: impl FnMut(&egui::Context)) -> String {
        let mut text = String::new();
        for _ in 0..3 {
            let mut out = ctx.run_pass(egui::RawInput::default(), |c| f(c));
            out.textures_delta.clear();
            text = shown_text(&out);
        }
        text
    }

    /// The text a few frames of `f` in a panel leave on screen.
    fn shown_in_panel(ctx: &egui::Context, mut f: impl FnMut(&mut egui::Ui)) -> String {
        let mut text = String::new();
        for _ in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| f(ui));
            out.textures_delta.clear();
            text = shown_text(&out);
        }
        text
    }

    /// LB11: with the Library folder missing, the Library window, the Job
    /// Explorer, Add product and the Sheet stock say so, naming the folder,
    /// instead of an empty list; no folder is made. Once it's back, Try
    /// again lists it.
    #[test]
    fn a_library_that_cant_be_reached_is_said_so_in_every_list_and_never_made() {
        let d = scratch("lists");
        let dir = d.join("Nesting");
        let mut a = App::new(None);
        a.cfg.library_dir = dir.display().to_string();
        let said = format!("The Library on {} can't be reached", dir.display());
        let ctx = egui::Context::default();
        a.libui.open = true;
        let window = shown(&ctx, |c| a.library_window(c));
        assert!(window.contains(&said), "Library window:\n{window}");
        assert!(!window.contains("No jobs in the Library yet"), "shown as empty:\n{window}");
        let explorer = shown_in_panel(&ctx, |ui| a.job_tree_body(ui));
        assert!(explorer.contains(&said), "Job Explorer:\n{explorer}");
        assert!(!explorer.contains("Saved jobs — none yet"), "shown as empty:\n{explorer}");
        let add = shown_in_panel(&ctx, |ui| {
            crate::ui_parts::library_parts_section(&mut a, ui);
        });
        assert!(add.contains(&said), "Add product:\n{add}");
        assert!(!add.contains("No parts in the library yet"), "shown as empty:\n{add}");
        a.stockui.open = true;
        let stock = shown(&ctx, |c| a.stock_window(c));
        assert!(stock.contains(&said), "Sheet stock:\n{stock}");
        assert!(!stock.contains("Reference"), "the stock shown as an empty list:\n{stock}");
        // Settings → Folders and the Open job menu say so too, each looking
        // for the Library itself when nothing else has yet.
        for which in ["Settings", "Open job"] {
            let mut b = App::new(None);
            b.cfg.library_dir = dir.display().to_string();
            let text = shown_in_panel(&ctx, |ui| if which == "Settings" { b.settings_folders(ui) } else { b.open_job_menu(ui) });
            assert!(text.contains(&said) && text.contains("Try again"), "{which}:\n{text}");
        }
        assert!(!dir.exists(), "looking at the lists made the Library folder");
        // The share is back: Try again lists what's there.
        library::create(&dir).unwrap();
        Library::open(&dir, &a.who, &a.clock).unwrap().save_job(&crate::jobfile::JobFile::new_job("DEMO-001", a.spec.clone()), crate::library::SaveTo::New).unwrap();
        a.lib_retry();
        assert!(a.libui.error.is_none());
        assert!(a.libui.entries.iter().any(|e| e.kind == Kind::Job && e.name == "DEMO-001"));
    }

    /// The Job Explorer with one new job and nothing saved yet: the job sits
    /// straight under On this PC (no nameless folder row above it), with no
    /// sheet count, and no empty "Job files" row.
    #[test]
    fn a_new_job_sits_in_wip_without_empty_rows() {
        let d = scratch("explorer_tidy");
        let dir = d.join("Library");
        library::create(&dir).unwrap();
        let mut a = App::new(None);
        a.cfg.library_dir = dir.display().to_string();
        a.cfg.recent_jobs.clear();
        a.cfg.connections.clear();
        a.jobs.truncate(1);
        a.jobs[0].week = String::new();
        a.jobs[0].name = "DEMO-NEW".into();
        a.cur_job = 0;
        a.job_name = "DEMO-NEW".into();
        a.result = Default::default();
        let ctx = egui::Context::default();
        let text = shown_in_panel(&ctx, |ui| a.job_tree_body(ui));
        let lines: Vec<&str> = text.lines().collect();
        let head = lines.iter().position(|l| *l == "On this PC").unwrap_or_else(|| panic!("no local heading:\n{text}"));
        assert_eq!(lines.get(head + 1), Some(&"DEMO-NEW"), "the job right under On this PC:\n{text}");
        for gone in ["this window", "Job files", " sh", "(Library)"] {
            assert!(!text.contains(gone), "{gone:?} still shown:\n{text}");
        }
        assert!(text.contains("WIP   1") && text.contains("Saved   0"), "{text}");
    }

    /// LB12: picking a folder in Settings that holds no Library (new, empty,
    /// or not there yet) asks before a new Library is made there, and the
    /// Library stays where it was until the answer is yes. A folder that
    /// holds a Library is used without asking.
    #[test]
    fn picking_a_new_empty_folder_asks_before_making_a_library_there() {
        let d = scratch("pick");
        let shop = d.join("Shop");
        library::create(&shop).unwrap();
        let mut a = App::new(None);
        a.cfg.library_dir = shop.display().to_string();
        let empty = d.join("Empty");
        std::fs::create_dir_all(&empty).unwrap();
        a.pick_library_folder(empty.display().to_string());
        assert_eq!(a.lib_new_ask.as_deref(), Some(empty.display().to_string().as_str()), "no question");
        assert_eq!(a.cfg.library_dir, shop.display().to_string(), "switched before the answer");
        assert_eq!(std::fs::read_dir(&empty).unwrap().count(), 0, "made a Library before the answer");
        let ctx = egui::Context::default();
        let q = shown(&ctx, |c| a.new_library_window(c));
        assert!(q.contains(&empty.display().to_string()) && q.contains("Make a new Library"), "the question:\n{q}");
        // No: nothing is made and the Library stays where it was.
        a.cancel_new_library();
        assert!(a.lib_new_ask.is_none());
        assert_eq!(a.cfg.library_dir, shop.display().to_string());
        assert_eq!(std::fs::read_dir(&empty).unwrap().count(), 0);
        // Yes: a new, empty Library there, and it's the Library from now on.
        a.pick_library_folder(empty.display().to_string());
        a.confirm_new_library();
        assert_eq!(a.cfg.library_dir, empty.display().to_string(), "{}", a.status);
        assert!(Library::open(&empty, &a.who, &a.clock).unwrap().entries().is_empty());
        // A folder that holds a Library is used without asking, and the
        // Sheet stock window shows its stock, not the last folder's.
        a.stockui.open = true;
        a.stockui.sel = Some("S1".into());
        let _ = shown(&ctx, |c| a.stock_window(c));
        crate::stock::Stock::update(&Library::at(&shop, &a.who, &a.clock), |s| s.add_sheet(crate::stock::Item::sheet("SHOP-SHEET", 0, 3.0, 3000.0, 1500.0, 1), true)).unwrap();
        a.pick_library_folder(shop.display().to_string());
        assert!(a.lib_new_ask.is_none());
        assert_eq!(a.cfg.library_dir, shop.display().to_string());
        assert!(a.stockui.sel.is_none(), "a sheet picked in the last Library is still selected");
        let _ = shown(&ctx, |c| a.stock_window(c));
        assert!(a.stockui.stock.get("SHOP-SHEET").is_some(), "the stock window still shows the last Library's stock");
        // A folder that isn't there is asked about too, and not made before.
        let new = d.join("New");
        a.pick_library_folder(new.display().to_string());
        assert_eq!(a.lib_new_ask.as_deref(), Some(new.display().to_string().as_str()));
        assert!(!new.exists());
    }

    /// LB11, LB13: Save to library with the folder missing is refused with
    /// the message; the open job is as it was, stays open, keeps its link to
    /// its Library record, and Save job still keeps a copy on this PC. The
    /// program never switches to another Library.
    #[test]
    fn save_to_library_is_refused_while_it_cant_be_reached_and_save_job_still_works() {
        let d = scratch("save");
        let dir = d.join("Nesting");
        library::create(&dir).unwrap();
        let mut a = App::new(None);
        // No in-use hold (as `window`): its background write would race the
        // share going away below.
        a.cfg.in_use_warn = false;
        a.cfg.library_dir = dir.display().to_string();
        a.open_job(0);
        a.save_job_to_library();
        let id = a.job_lib_id.expect("saved while the Library was there");
        a.parts[0].qty += 2;
        // The share goes away.
        std::fs::remove_dir_all(&dir).unwrap();
        let before = serde_json::to_string(&a.current_jobfile()).unwrap();
        let (jobs, cur) = (a.jobs.len(), a.cur_job);
        a.save_job_to_library();
        assert!(a.status.contains(&format!("The Library on {} can't be reached", dir.display())), "{}", a.status);
        assert_eq!(serde_json::to_string(&a.current_jobfile()).unwrap(), before, "the refused save changed the job");
        assert_eq!((a.jobs.len(), a.cur_job, a.job_lib_id), (jobs, cur, Some(id)), "the open job was closed or unlinked");
        assert!(a.job_unsaved(a.cur_job), "a refused save marked the job saved");
        assert_eq!(a.cfg.library_dir, dir.display().to_string(), "switched to another Library");
        assert!(!dir.exists(), "saving made the Library folder");
        // Save job keeps a copy on this PC.
        let file = d.join("DEMO-001.snjob");
        a.save_job_to(&file);
        assert_eq!(crate::jobfile::load(&file).unwrap().parts[0].qty, a.parts[0].qty, "{}", a.status);
        assert!(!dir.exists(), "saving the file made the Library folder");
    }

    /// `user`'s window on PC `pc`, working on the Library in `dir`, with the
    /// open job named `name`: one kind of part, 10 mm, nested from a stock
    /// of two 3000 × 1500 sheets ("S-1").
    fn app_on(dir: &Path, name: &str, user: &str, pc: &str, clock: &Clock) -> App {
        let mut a = window(dir, user, pc, clock);
        a.cfg.stock = crate::stock::StockSettings::default();
        a.job_name = name.into();
        a.spec.material = 0;
        a.spec.thickness = 10.0;
        a.spec.w = 3000.0;
        a.spec.h = 1500.0;
        a.parts = vec![Part { name: "DEMO-P1".into(), shape: Shape::Rectangle, w: 300.0, h: 200.0, qty: 4, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        a.group_nest = false;
        a.held.clear();
        a
    }

    fn stock_of_two(dir: &Path) {
        let mut s = Stock::default();
        s.add_sheet(Item::sheet("S-1", 0, 10.0, 3000.0, 1500.0, 2), true).unwrap();
        s.save(dir).unwrap();
    }

    /// A job kim saved on PROG-3 into the Library, in `folder`.
    fn saved_elsewhere(dir: &Path, name: &str, folder: &str) -> u64 {
        let mut j = JobFile::new_job(name, crate::nest::SheetSpec { w: 3000.0, h: 1500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 10.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] });
        j.week = folder.into();
        Library::open(dir, &Who::new("kim", "PROG-3"), &Clock::at(NOV_9_0920)).unwrap().save_job(&j, crate::library::SaveTo::New).unwrap().id
    }

    /// JX16: saving the open job into the Library under a name another job
    /// holds is refused before the job's sheets are taken from stock, so the
    /// refused save takes nothing.
    #[test]
    fn a_save_refused_for_its_name_takes_nothing_from_stock() {
        let dir = new_library("refused_stock");
        stock_of_two(&dir);
        saved_elsewhere(&dir, "DEMO-001 frames", "Acme");
        let mut a = app_on(&dir, "DEMO-001 FRAMES", "sam", "PROG-1", &Clock::at(NOV_9_0920));
        a.run_nesting();
        assert_eq!(a.result.formats.first().map(|f| f.stock_ref.as_str()), Some("S-1"), "{}", a.status);
        let before = std::fs::read_to_string(Stock::file(&dir)).unwrap();
        a.save_job_to_library();
        assert!(a.status.contains("folder Acme") && a.status.contains("Nothing was saved"), "{}", a.status);
        assert_eq!(a.job_lib_id, None);
        assert_eq!(std::fs::read_to_string(Stock::file(&dir)).unwrap(), before, "the refused save took sheets from stock");
        assert!(a.held.is_empty(), "the job counts sheets as taken: {:?}", a.held);
        // Under a name of its own it's saved, and takes its sheet.
        assert!(a.rename_job(a.cur_job, "DEMO-002 frames"), "{}", a.status);
        a.save_job_to_library();
        assert!(a.job_lib_id.is_some(), "{}", a.status);
        assert_eq!(Stock::load(&dir).unwrap().get("S-1").map(|s| s.qty), Some(1));
    }

    /// LB11, LB13 with JX16: the Library goes away after Save to library
    /// found it, before the write lock is taken for the name check. The save
    /// is still refused with the message naming the folder, the lists say
    /// so, nothing is taken from stock or stored, no folder is made, and the
    /// open job is as it was, unsaved.
    #[test]
    fn a_library_that_goes_away_during_save_to_library_is_said_so_and_takes_nothing() {
        let dir = new_library("gone_mid_save");
        stock_of_two(&dir);
        let mut a = app_on(&dir, "DEMO-001 frames", "sam", "PROG-1", &Clock::at(NOV_9_0920));
        a.run_nesting();
        assert_eq!(a.result.formats.first().map(|f| f.stock_ref.as_str()), Some("S-1"), "{}", a.status);
        let stock = std::fs::read_to_string(Stock::file(&dir)).unwrap();
        let job = serde_json::to_string(&a.current_jobfile()).unwrap();
        assert!(a.job_unsaved(a.cur_job));
        // The share drops (the folder is moved away) just after the save
        // found the Library.
        let away = dir.with_extension("away");
        {
            let (dir, away) = (dir.to_path_buf(), away.clone());
            crate::shared::hooks::set(move |s| {
                if s == "library reached" {
                    std::fs::rename(&dir, &away).unwrap();
                }
            });
        }
        a.save_job_to_library();
        crate::shared::hooks::clear();
        let said = format!("The Library on {} can't be reached", dir.display());
        assert!(a.status.contains(&said) && a.status.contains("Save job keeps a copy"), "{}", a.status);
        assert!(a.libui.error.as_ref().is_some_and(|e| e.contains(&said)), "the lists don't say so: {:?}", a.libui.error);
        assert_eq!(serde_json::to_string(&a.current_jobfile()).unwrap(), job, "the refused save changed the job");
        assert!(a.held.is_empty(), "the job counts sheets as taken: {:?}", a.held);
        assert_eq!(a.job_lib_id, None);
        assert!(a.job_unsaved(a.cur_job), "a refused save marked the job saved");
        assert!(!dir.exists(), "saving made the Library folder again");
        assert_eq!(std::fs::read_to_string(Stock::file(&away)).unwrap(), stock, "the refused save took sheets from stock");
        assert!(Library::open(&away, &a.who, &a.clock).unwrap().entries().is_empty(), "a job was stored");
        let _ = std::fs::remove_dir_all(&away);
    }

    /// JX16 with two PCs: both save a new job under one name (in other
    /// capitals) at the same moment. PROG-1 checks the name first and is
    /// held up just after; PROG-2 saves meanwhile. One job is stored, the
    /// other save is refused naming the first one's folder, and only the
    /// stored one took a sheet from stock.
    #[test]
    fn two_pcs_saving_one_new_name_at_the_same_moment_store_one_and_refuse_the_other() {
        use std::sync::mpsc::channel;
        let dir = new_library("same_moment");
        stock_of_two(&dir);
        let clock = Clock::at(NOV_9_0920);
        let (checked, checked_rx) = channel::<()>();
        let (waiting, waiting_rx) = channel::<()>();
        let prog1 = {
            let (dir, clock) = (dir.to_path_buf(), clock.clone());
            std::thread::spawn(move || {
                let mut a = app_on(&dir, "DEMO-001 frames", "sam", "PROG-1", &clock);
                a.jobs[a.cur_job].week = "Acme".into();
                a.run_nesting();
                let mut first = true;
                crate::shared::hooks::set(move |s| {
                    if s == "job name checked" && std::mem::take(&mut first) {
                        let _ = checked.send(());
                        // Held here until PROG-2 waits for the write lock.
                        waiting_rx.recv_timeout(Duration::from_secs(60)).expect("PROG-2 waits for the write lock");
                    }
                });
                a.save_job_to_library();
                crate::shared::hooks::clear();
                (a.job_lib_id, a.status)
            })
        };
        let prog2 = {
            let (dir, clock) = (dir.to_path_buf(), clock.clone());
            std::thread::spawn(move || {
                let mut a = app_on(&dir, "demo-001 FRAMES", "kim", "PROG-2", &clock);
                a.jobs[a.cur_job].week = "W12".into();
                a.run_nesting();
                checked_rx.recv_timeout(Duration::from_secs(60)).expect("PROG-1 checked the name");
                crate::shared::hooks::set(move |s| {
                    if s == "lock busy" {
                        let _ = waiting.send(());
                    }
                });
                a.save_job_to_library();
                crate::shared::hooks::clear();
                (a.job_lib_id, a.status)
            })
        };
        let (one, two) = (prog1.join().unwrap(), prog2.join().unwrap());
        assert!(one.0.is_some(), "PROG-1: {}", one.1);
        assert!(two.0.is_none() && two.1.contains("DEMO-001 frames") && two.1.contains("folder Acme"), "PROG-2: {}", two.1);
        // The one stored is PROG-1's, signed by it (LB5).
        let lib = Library::open(&dir, &Who::new("sam", "PROG-1"), &clock).unwrap();
        let jobs: Vec<(String, Option<Who>)> = lib.entries().into_iter().filter(|e| e.kind == Kind::Job).map(|e| (e.name, e.saved_by)).collect();
        assert_eq!(jobs, [("DEMO-001 frames".to_string(), Some(Who::new("sam", "PROG-1")))]);
        assert_eq!(Stock::load(&dir).unwrap().get("S-1").map(|s| s.qty), Some(1), "the refused save took a sheet too");
    }

    /// JX16: renaming a Library job in the Job Explorer to a name another
    /// job in the Library holds is refused at once, naming that job's
    /// folder. A free name is taken, and the record takes it on the next
    /// save.
    #[test]
    fn renaming_a_library_job_to_a_name_another_job_holds_is_refused() {
        let dir = new_library("rename");
        saved_elsewhere(&dir, "DEMO-001 frames", "Acme");
        let clock = Clock::at(NOV_9_0920);
        let mut a = app_on(&dir, "DEMO-002 brackets", "sam", "PROG-1", &clock);
        a.save_job_to_library();
        let id = a.job_lib_id.expect("saved");
        let i = a.cur_job;
        assert!(!a.rename_job(i, "Demo-001 Frames"));
        assert!(a.status.contains("DEMO-001 frames") && a.status.contains("folder Acme") && !a.status.contains("Nothing was saved"), "{}", a.status);
        assert_eq!(a.job_name, "DEMO-002 brackets");
        assert!(a.rename_job(i, "DEMO-003 brackets"), "{}", a.status);
        a.save_job_to_library();
        assert_eq!(a.job_lib_id, Some(id), "{}", a.status);
        let mut names: Vec<String> = Library::open(&dir, &Who::new("sam", "PROG-1"), &clock).unwrap().entries().into_iter().map(|e| e.name).collect();
        names.sort();
        assert_eq!(names, ["DEMO-001 frames", "DEMO-003 brackets"]);
    }

    /// MA30: a job whose material the list doesn't have opens on it, with
    /// the notice; Add puts it in the Library's list and the job takes it.
    #[test]
    fn a_job_whose_material_is_missing_offers_to_add_it_and_then_uses_it() {
        use crate::engine::material;
        let dir = new_library("unknown_material");
        let mut a = window(&dir, "demo", "DEMO-PC", &Clock::pc());
        a.reload_materials(true);
        let mut j = a.current_jobfile();
        j.name = "DEMO-904".into();
        j.library = None;
        j.held.clear();
        j.spec.material = 41;
        j.material_name = "DEMO 904L".into();
        let path = dir.with_extension("snjob");
        crate::jobfile::save(&path, &j).unwrap();
        a.open_job_file(&path);
        assert_eq!(a.spec.material, 41, "never switched");
        let read = material::read_name(41, &a.job_material_names);
        assert_eq!(material::unknown_note(41, &read).as_deref(), Some("This job's material, DEMO 904L, isn't in the material list. The job keeps it (number 41) until another material is picked, or DEMO 904L is added to the list."));
        a.add_job_material(&read);
        assert_eq!((a.spec.material, material::name(a.spec.material).as_deref()), (3, Some("DEMO 904L")), "{}", a.status);
        assert!(a.status.starts_with("Added DEMO 904L to the material list"), "{}", a.status);
        let stored = crate::materials::read(&crate::materials::Home::Library(dir.to_path_buf()).file()).unwrap().unwrap();
        assert_eq!(stored.get(3).map(|m| (m.name.as_str(), m.standard)), Some(("DEMO 904L", 10)));
        assert_eq!(material::unknown_note(a.spec.material, ""), None, "no notice any more");
        let _ = std::fs::remove_file(&path);
    }
    /// MA34: a job whose material the list doesn't have keeps it when
    /// another PC adds a material that takes its number; once its own is
    /// added, the job finds it by its name.
    #[test]
    fn an_unknown_jobs_number_given_to_another_material_elsewhere_doesnt_switch_it() {
        use crate::engine::material;
        let dir = new_library("unknown_number_taken");
        let mut a = window(&dir, "demo", "DEMO-PC", &Clock::pc());
        a.reload_materials(true);
        let next = material::current().next_id;
        let mut j = a.current_jobfile();
        j.name = "DEMO-2507".into();
        j.library = None;
        j.held.clear();
        j.spec.material = next;
        j.material_name = "DEMO 2507".into();
        let path = dir.with_extension("snjob");
        crate::jobfile::save(&path, &j).unwrap();
        a.open_job_file(&path);
        assert_eq!(a.spec.material, next);
        // Another PC adds a material: its list never reaches this window's.
        let other = |name: &str| {
            let lib = Library::at(&dir, &Who::new("sam", "PROG-2"), &Clock::pc());
            let add = crate::engine::materialedit::Change::Add(material::for_unknown(name));
            crate::materials::apply(&crate::materials::Home::Library(dir.to_path_buf()), &dir.with_extension("pc2"), &crate::settings::AppSettings::default(), || lib.saved(), &lib, &[add], &[]).unwrap();
        };
        other("DEMO A");
        a.reload_materials(false);
        assert_eq!(material::name(next).as_deref(), Some("DEMO A"));
        assert!(!material::exists(a.spec.material), "still unknown, not DEMO A");
        assert_eq!(material::file_id(a.spec.material), next);
        let saved = a.current_jobfile();
        assert_eq!(saved.material_name, "DEMO 2507", "saved with its own name");
        other("DEMO 2507");
        a.reload_materials(false);
        assert_eq!(material::name(a.spec.material).as_deref(), Some("DEMO 2507"));
        let _ = std::fs::remove_file(&path);
    }

    /// A job file from elsewhere, `name` in material `number` named
    /// `material` (which the list hasn't), opened in `a`.
    fn open_unknown(a: &mut App, dir: &std::path::Path, name: &str, number: usize, material: &str) -> std::path::PathBuf {
        let mut j = a.current_jobfile();
        j.name = name.into();
        j.library = None;
        j.held.clear();
        j.spec.material = number;
        j.material_name = material.into();
        let path = dir.with_extension(format!("{name}.snjob"));
        crate::jobfile::save(&path, &j).unwrap();
        a.open_job_file(&path);
        assert!(!crate::engine::material::exists(a.spec.material), "{name} opens unknown");
        path
    }

    /// MA34: a job whose material the list doesn't have, open while this
    /// window's Settings → Materials adds a material that takes its number,
    /// stays unknown (and keeps it on every read after, and when saved).
    #[test]
    fn a_material_added_in_settings_never_takes_an_unknown_jobs_number() {
        use crate::engine::material;
        let dir = new_library("settings_add_unknown_number");
        let mut a = window(&dir, "demo", "DEMO-PC", &Clock::pc());
        a.reload_materials(true);
        let next = material::current().next_id;
        let path = open_unknown(&mut a, &dir, "DEMO-304-JOB", next, "DEMO 304");
        a.open_settings(crate::settings_ui::Section::Materials);
        a.materials_page_ready();
        let d = a.setui.mat_draft.as_mut().unwrap();
        let k = d.add_blank();
        d.rows[k].m.name = "DEMO 316".into();
        a.save_materials();
        assert_eq!(material::name(next).as_deref(), Some("DEMO 316"), "{:?}", a.setui.mat_note);
        let cur = a.cur_job;
        for m in [a.spec.material, a.jobs[cur].spec.material] {
            assert!(!material::exists(m), "still unknown, not DEMO 316");
            assert_eq!(material::file_id(m), next);
        }
        a.reload_materials(false);
        assert!(!material::exists(a.spec.material), "and on the next read");
        let saved = a.current_jobfile();
        assert_eq!((material::file_id(saved.spec.material), saved.material_name.as_str()), (next, "DEMO 304"));
        crate::jobfile::save(&path, &saved).unwrap();
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!((v["spec"]["material"].as_u64(), v["material_name"].as_str()), (Some(next as u64), Some("DEMO 304")), "saved with its own name");
        let _ = std::fs::remove_file(&path);
    }

    /// MA30, MA34: adding the open job's unknown material from its notice
    /// gives it that material; another open job whose number the new
    /// material takes stays unknown.
    #[test]
    fn adding_one_jobs_unknown_material_never_switches_another_open_job() {
        use crate::engine::material;
        let dir = new_library("add_unknown_other_job");
        let mut a = window(&dir, "demo", "DEMO-PC", &Clock::pc());
        a.reload_materials(true);
        let next = material::current().next_id;
        let p1 = open_unknown(&mut a, &dir, "DEMO-304-JOB", next, "DEMO 304");
        let first = a.cur_job;
        let p2 = open_unknown(&mut a, &dir, "DEMO-904-JOB", 41, "DEMO 904L");
        assert_ne!(a.cur_job, first, "both open");
        a.add_job_material("DEMO 904L");
        assert_eq!((a.spec.material, material::name(a.spec.material).as_deref()), (next, Some("DEMO 904L")), "{}", a.status);
        let other = a.jobs[first].spec.material;
        assert!(!material::exists(other), "DEMO-304-JOB stays unknown, not DEMO 904L");
        assert_eq!(material::file_id(other), next);
        for p in [p1, p2] {
            let _ = std::fs::remove_file(&p);
        }
    }
}
