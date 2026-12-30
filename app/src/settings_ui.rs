//! The Settings window: database connections, machines and how their
//! programs are written, material codes and folders. Every value is
//! editable and saved (settings.rs); Lantek Expert is only an import source.

use crate::design::ChoiceList;
use crate::settings::{AppSettings, Connection, Machine, Output};
use crate::shared::cap;

/// A machine's post, for machine lists (PO1).
pub fn output_name(o: Output) -> &'static str {
    crate::engine::posts::of(o).name
}
use crate::theme::th;
use crate::design::{self, Tone};
use crate::ui_parts::*;
use crate::widgets::{grid_head, value_row, pick_list};
use crate::App;
use eframe::egui;
use egui::{CornerRadius, RichText, Stroke};
use std::sync::mpsc::Receiver;

pub(crate) const ACCENT_FIELD: &str = "Accent hex";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Section {
    /// SH5: the shop this PC's Library belongs to, at the top of the list.
    Shop,
    #[default]
    General,
    Appearance,
    Shortcuts,
    Connections,
    Machines,
    /// PO1–PO5: the posts machines can use, each on or off.
    Posts,
    Nesting,
    Materials,
    Folders,
    Integrations,
    /// AG5–AG8: connecting an AI agent.
    Agents,
    About,
}

impl Section {
    /// The navigation, in groups.
    pub(crate) const GROUPS: [(&'static str, &'static [Section]); 3] = [
        ("Workspace", &[Section::Shop, Section::General, Section::Appearance, Section::Shortcuts]),
        ("Production", &[Section::Machines, Section::Posts, Section::Nesting, Section::Materials, Section::Folders]),
        ("Connections & support", &[Section::Connections, Section::Integrations, Section::Agents, Section::About]),
    ];

    /// UX8: match tasks as well as page names. Never index field values
    /// or start a connection just to populate the navigation.
    fn matches(self, query: &str) -> bool {
        if query.is_empty() { return true; }
        let keys = match self {
            Self::Shop => "library pcs share backup restore admin version update rollback",
            Self::General => "dxf import file name smoothing text example jobs concurrency in use database",
            Self::Appearance => "theme size zoom text scrolling wheel",
            Self::Shortcuts => "keyboard hotkeys gestures",
            Self::Connections => "sql server password database login",
            Self::Machines => "program folder cut order qualities quality size gas switches technology head post",
            Self::Posts => "machine format output g-code waterjet",
            Self::Nesting => "spacing margin metric inch mm snap movement turn step rotate",
            Self::Materials => "standard density codes catalogue",
            Self::Folders => "paths directory library programs",
            Self::Integrations => "fulcrum erp mes connector token work order jobs stations equipment mapping drawing reporting",
            Self::Agents => "mcp codex cursor script terminal",
            Self::About => "release settings file locations",
        };
        let (name, hint, _) = self.info();
        let text = format!("{name} {hint} {keys}").to_lowercase();
        query.split_whitespace().all(|word| text.contains(&word.to_lowercase())) || self.target(query).is_some()
    }

    /// UX8: a search for a specific task can enter the matching section.
    /// Only stable destinations go here. Machine-specific and conditional
    /// cards are listed by On this page once the page has been drawn.
    fn target(self, query: &str) -> Option<&'static str> {
        let query = query.trim();
        if query.len() < 3 { return None; }
        let topics: &[(&str, &str)] = match self {
            Self::General => &[
                ("Part technology", "technology warnings"),
                ("Jobs in use", "concurrency ownership"),
                ("Part data from the file name", "dxf pattern prefix suffix naming filename"),
                ("Smoothing on import", "arcs smooth"),
                ("Marking text", "mark height"),
                ("Example jobs", "sample"),
                ("Database jobs", "startup"),
                ("Commands", "unavailable hidden"),
            ],
            Self::Appearance => &[
                ("Theme", "light dark follow system desktop windows"),
                ("Accent color", "accent color colour hex swatch orange copper gold leaf teal blue violet rose silver"),
                ("Scrolling", "wheel scroll"),
                ("Interface size", "zoom scale larger text"),
            ],
            Self::Machines => &[
                ("Machine", "gas process tilting head bevel"),
                ("Programs folder", "program path directory"),
                ("Program preview", "output file contents g-code spf xml zip"),
                ("Cut qualities", "quality names notes"),
                ("Pick quality by size", "size bands radius"),
                ("Cut order", "sheet sequence zones zigzag"),
                ("Hole order", "holes sequence direction proximity small"),
            ],
            Self::Nesting => &[
                ("Units", "inch millimetre metric gauge"),
                ("New jobs start with", "part gap spacing margin"),
                ("Moving parts by hand", "snap step rotate turn movement drag"),
            ],
            Self::Folders => &[
                ("Library folder", "shared directory"),
                ("Export folder", "output folder"),
                ("Auto-refresh", "automatic refresh reload"),
                ("Lantek Expert install (optional)", "installation"),
            ],
            Self::Integrations => &[
                ("Connection test", "test"),
                ("Work stations", "equipment operation mapping workstation"),
                ("Work orders", "ownership planner"),
                ("Nest reporting", "report send"),
                ("Drawing import", "drawing"),
            ],
            Self::Agents => &[
                ("Claude Desktop", "desktop"),
                ("Claude Code", "terminal"),
                ("Codex", "openai"),
                ("VS Code", "vscode visual studio code"),
                ("Other agents", "cursor windsurf"),
                ("Scripts", "script command line"),
            ],
            _ => return None,
        };
        let words = query.to_lowercase();
        topics.iter().find_map(|&(title, terms)| {
            let label = title.to_lowercase();
            words.split_whitespace().all(|word| label.contains(word) || terms.contains(word)).then_some(title)
        })
    }

    /// The title, hint and icon of its navigation entry.
    pub(crate) fn info(self) -> (&'static str, &'static str, Icon) {
        match self {
            Section::Shop => ("Shop", "This shop and its PCs", Icon::Shop),
            Section::General => ("General", "Warnings and commands", Icon::Preferences),
            Section::Appearance => ("Appearance", "Light, dark or system theme", Icon::Appearance),
            Section::Shortcuts => ("Shortcuts", "Keys and mouse", Icon::Keyboard),
            Section::Connections => ("Connections", "Databases to open", Icon::Database),
            Section::Machines => ("Machines & output", "How programs are written", Icon::CutTech),
            Section::Posts => ("Posts", "Which posts are on", Icon::Program),
            Section::Nesting => ("Nesting", "Units, part gap, moving parts", Icon::NestAll),
            Section::Materials => ("Materials", "The shop's material list", Icon::Stock),
            Section::Folders => ("Folders", "Imports and exports", Icon::Folder),
            Section::Integrations => ("ERP / MES", "Work orders, work stations and reporting", Icon::WorkOrders),
            Section::Agents => ("Agents", "Connect Claude and others", Icon::Plug),
            Section::About => ("About", "Version and files", Icon::Info),
        }
    }
}

/// The keyboard and mouse shortcuts (shown in Settings → Shortcuts).
pub const SHORTCUTS: &[(&str, &str)] = &[
    ("F5", "Nest all"),
    ("Ctrl + Z  /  Ctrl + Y", "Undo / redo"),
    ("Click / Shift or Ctrl + click", "Select a part / add it to the selection or take it out"),
    ("Drag right on empty sheet", "Select the parts wholly inside the window (Shift or Ctrl adds)"),
    ("Drag left on empty sheet", "Select every part the window touches (Shift or Ctrl adds)"),
    ("Ctrl + E  /  Ctrl + A", "Select every part on the sheet"),
    ("Alt + arrow keys", "Move the selected parts by the step (Settings → Nesting, or Ctrl + R); like the original, this move doesn't stop at other parts"),
    ("Ctrl + arrow keys", "Slide the selected parts to the next part (at the part gap) or the margin"),
    ("Arrow keys  /  Page Down, Page Up", "Look around the sheet / zoom in, out"),
    ("Ctrl + R", "Set the step (movement value)"),
    ("Drag a part", "Move the selection; it snaps one part gap from a neighbour and slides along parts it meets (hold Alt for no snap)"),
    ("Ctrl + drag a part", "Drag a copy of the selection"),
    ("Ctrl + D", "Copy the selected parts to the first free spot"),
    ("R", "Turn the selection to its next allowed quarter turn"),
    ("Ctrl + Q  /  Ctrl + W", "Turn the selection left / right by the turn step (the turn bar's Snap, or Settings → Nesting; 1° when Free)"),
    ("Ctrl + 1 / 5 / 0 / 3 / 4 / 9", "Turn the selection 1° / 5° / 10° / 30° / 45° / 90° (direction in Settings → Nesting)"),
    ("Ctrl + T", "Type an angle for the selection (the turn bar's angle box)"),
    ("Drag the round handle", "Turn the selection about its centre, snapping to the turn step (hold Alt to turn freely)"),
    ("M  /  Shift + M", "Mirror the selection left↔right / top↔bottom"),
    ("Del", "Nesting: take selected copies off the sheet"),
    ("Del  /  Ctrl + A", "Jobs → Sheet parts: remove selected designs and their nested copies / select all designs"),
    ("Up / Down  ·  Shift + Up / Down", "Jobs → Sheet parts: move the selection / extend it"),
    ("Esc", "Clear the selection"),
    ("Ctrl + S", "Save the job"),
    ("Ctrl + Shift + S", "Save the job as…"),
    ("Ctrl + O", "Open a saved job"),
    ("Ctrl + ,", "Settings"),
    ("Ctrl + F", "Find in the current list or settings window. Type to replace the selected search text."),
    ("Ctrl + F1", "Collapse or show the ribbon"),
    ("Middle button / Space + drag", "Pan"),
    ("Mouse wheel", "Zoom"),
    ("Right-click (or S) on a part", "Quick ring: turn, turn back, copy on the pointer, mirror, delete, undo, fit (flick toward a tool, or click it)"),
    ("Right-click (or S) on empty sheet", "Quick ring: re-nest sheet, cut off leftover, sheet stock, next / previous sheet, undo, redo, fit"),
    ("Right-click (or S) in the Part view", "Quick ring: lead-ins, micro-joints, texts, loops, fit"),
];

const PREVIEW_LINES: usize = 18;

/// UX8: only keep the opening lines, in program order. The ZIP file list
/// has its own picker and never consumes any of the available lines.
struct Excerpt {
    name: String,
    text: String,
    lines: usize,
    more: bool,
}

impl Excerpt {
    fn new(name: String, source: &str) -> Self {
        let mut rows = source.lines();
        let first = rows.by_ref().take(PREVIEW_LINES).collect::<Vec<_>>();
        Self { name, text: first.join("\n"), lines: first.len(), more: rows.next().is_some() }
    }

    fn show(&self, ui: &mut egui::Ui) {
        if self.lines == 0 {
            ui.label(design::secondary("This file has no program lines."));
            return;
        }
        let label = if self.more { format!("First {} lines", self.lines) } else { design::count(self.lines, "line") };
        ui.label(design::caption(ui, label));
        let t = th();
        egui::Frame::new().fill(t.field).stroke(Stroke::new(1.0, t.border)).corner_radius(5).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width().max(1.0));
            ui.horizontal_top(|ui| {
                let font = egui::FontId::monospace(12.5);
                let numbers = (1..=self.lines).map(|n| format!("{n:>2}")).collect::<Vec<_>>().join("\n");
                ui.add(egui::Label::new(RichText::new(numbers).font(font.clone()).color(t.text_dim)).selectable(false).extend());
                ui.separator();
                egui::ScrollArea::horizontal().id_salt(("excerpt", &self.name)).auto_shrink([false, true]).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(&self.text).font(font)).extend());
                });
            });
        });
    }
}

pub(crate) struct PackagePreview {
    settings: crate::blm::BlmSettings,
    marks: Vec<Vec<crate::nest::P>>,
    files: Vec<Excerpt>,
    warning: Option<String>,
    selected: usize,
}

impl PackagePreview {
    fn new(settings: crate::blm::BlmSettings, marks: Vec<Vec<crate::nest::P>>, set: crate::blm::BlmSet) -> Self {
        let mut files: Vec<_> = set.spf.into_iter().map(|(name, text)| Excerpt::new(name, &text)).collect();
        files.push(Excerpt::new(format!("{}.XML", set.nest), &set.xml));
        Self { settings, marks, files, warning: set.warning, selected: 0 }
    }

    fn show(&mut self, ui: &mut egui::Ui) {
        if let Some(note) = &self.warning { design::message(ui, Tone::Warning, note); }
        let files = &self.files;
        crate::widgets::picker_row(ui, "Preview file", |ui| {
            let width = ui.available_width().clamp(140.0, 318.0);
            let name = &files[self.selected].name;
            design::filtered_picker(ui, "Find a file by name or extension", "preview_file", width, name, &mut self.selected, |query| {
                let key = query.trim().to_lowercase();
                files.iter().enumerate().filter(|(_, f)| f.name.to_lowercase().contains(&key)).map(|(k, f)| (k, f.name.clone())).collect()
            }).on_hover_text(name)
        });
        self.files[self.selected].show(ui);
    }
}

#[derive(Default)]
pub struct SettingsUi {
    pub open: bool,
    /// UX8: a second request may come from a queue or a browser in front.
    raise: bool,
    pub section: Section,
    pub filter: String,
    pub jump: Option<String>,
    /// UX8: a jump near the foot of a page cannot always put its card at
    /// the top. Mark the destination until the next jump or manual scroll.
    destination: Option<String>,
    shortcuts_filter: String,
    accent_text: [Option<String>; 2],
    /// Local filters only. Editing the filter must never edit a post or material.
    pub switch_filter: String,
    pub switches_changed: bool,
    pub materials_filter: String,
    revealed: Option<(Section, i32)>,
    /// Never hold credentials in a pending confirmation.
    removal: Option<(Section, usize, String)>,
    // Index of the actual cards shown, including machine-specific options.
    contents: Option<(Section, Vec<String>)>,
    /// Connection / machine being edited.
    pub sel_conn: usize,
    pub sel_machine: usize,
    tube_presets: Option<Box<crate::tubeoutput::presets::Manager>>,
    /// Password typed for the selected connection (never saved as text).
    pub pw_input: String,
    pub note: String,
    pub test: String,
    pub pending: Option<Receiver<String>>,
    /// Materials page: a name typed to see which material it means.
    pub mat_probe: String,
    /// Materials page: the list as the page is editing it (None until the
    /// page is shown, and again after a save or Undo changes).
    pub mat_draft: Option<crate::engine::materialedit::Draft>,
    /// Materials page: the row picked to edit.
    pub mat_sel: Option<usize>,
    /// Materials page: the catalogue standard Add from standard adds.
    pub mat_add: u32,
    /// Materials page: why the list can't be changed now (MA14), looked at
    /// when the page is read and on Try again; None: it can.
    pub mat_locked: Option<String>,
    /// Materials page: look again whether the list can be changed before
    /// it is next drawn (set on opening it and when the Library is looked
    /// at again).
    pub mat_recheck: bool,
    /// Materials page: the last result of Save or Delete (true: done), shown
    /// by the buttons.
    pub mat_note: Option<(bool, String)>,
    /// Machines page: the machine file's own sheet and hole order of the
    /// machine being edited, read once per file: (which files, its values,
    /// its start bottom is off, the file's name).
    pub order_file: Option<(String, crate::ct1::OrderSettings, bool, Option<String>)>,
    /// Scroll the Machines page down to the cut order (`--settings=machines-order`).
    pub show_order: bool,
    /// Screenshots: scroll a ByStar Fiber laser's page to its switches.
    pub show_switches: bool,
    /// Screenshots: scroll it on to this app's own switches (X001–X009).
    pub show_own_switches: bool,
    /// Machines page: the machine file's own quality names of the machine
    /// being edited, read once per file (which files, the names).
    pub quality_file: Option<(String, crate::qualities::CutQualities)>,
    /// Scroll the Machines page down to its cut qualities (`--settings=machines-qualities`).
    pub show_qualities: bool,
    /// Scroll the Machines page down to its pick-by-size rows (`--settings=machines-sizes`).
    pub show_sizes: bool,
    /// Shop page (SH5): the shop as last read: Err when the Library can't
    /// be reached, Ok(None) when it's no shop. None: read it when the page is
    /// next drawn (on opening Settings and on Try again, never every frame:
    /// a share that's down can take seconds to answer, LB11).
    pub shop: Option<Result<Option<crate::engine::shop::Status>, String>>,
    /// Shop page: Start a shop here was pressed, and the name typed for it.
    pub shop_start: Option<String>,
    /// Shop page: Make this PC the admin PC was pressed; the warning is open
    /// (SH7), about the shop folder shown then and the admin PC it named.
    /// Yes changes it only while both are still so.
    pub shop_admin_ask: Option<(std::path::PathBuf, String)>,
    /// Shop page: the last result of a change (true: done).
    pub shop_note: Option<(bool, String)>,
    /// Backups card (BK7): the backups as last read, with the shop (when
    /// the page is opened, on Try again and when a backup ends).
    pub backups: Option<Result<crate::backup::Overview, String>>,
    /// Backups card: Keep and the second place as typed, before Save
    /// backup settings.
    pub backup_edit: Option<crate::backup::Settings>,
    /// The backup running in the background, and how the last one went.
    pub backup_run: std::sync::Arc<std::sync::Mutex<BackupRun>>,
    /// The `BackupRun::ended` the card has seen.
    pub backup_seen: u64,
    /// BK8: Restore… was pressed: the list of backups is open, with the
    /// one picked, and whether it asks once more.
    pub restore: Option<RestoreAsk>,
    /// SH4: this PC adding itself to its shop in the background (at
    /// start-up, or Add this PC): the answer to come, and whether a person
    /// pressed Add this PC.
    pub shop_adding: Option<(Receiver<Result<bool, String>>, bool)>,
    /// SH4: why this PC's last try to add itself to the shop failed; shown on
    /// the PCs card with Add this PC until a try succeeds.
    pub shop_unrecorded: Option<String>,
    /// Updates on a PC of its own (UP11–UP14): the banner, What's new and
    /// the Updates card.
    pub upd: UpdateState,
    /// Agents page (AG5–AG8).
    pub agents: crate::agentsui::AgentsUi,
}

/// UP11–UP14: what this window knows about releases.
#[derive(Default)]
pub struct UpdateState {
    /// Where releases come from. None: this window never checks (tests, and
    /// screenshots without a made-up list).
    pub source: Option<crate::updates::Source>,
    /// A check running off the window's thread.
    pub checking: Option<Receiver<crate::updates::Found>>,
    /// When the last check started (UP11: again a day later).
    pub checked_at: Option<std::time::Instant>,
    /// What the last check found.
    pub found: Option<crate::updates::Found>,
    /// UP12: the release offered, from the latest check.
    pub offer: Option<crate::engine::updates::Offer>,
    /// UP14: Update when I close.
    pub fetch: Fetch,
    /// The release chosen with Update when I close (the banner shows it
    /// while it downloads and waits for the program to close).
    pub chosen: Option<crate::engine::updates::Offer>,
    /// The Library folder this was found for: another one withdraws it all
    /// (S2).
    pub library: Option<std::path::PathBuf>,
    /// The banner was put away for this version (Later): it comes back for a
    /// newer one.
    pub later: Option<String>,
    /// What's new is open, with the notes of this release (the one the
    /// banner or the card showed when it was pressed).
    pub whats_new: Option<crate::engine::updates::Offer>,
    /// Screenshots: (press Update when I close, open What's new) once the
    /// check has answered.
    pub demo: (bool, bool),
}

impl UpdateState {
    /// S2: the Library folder these updates are for. When it changes (Settings
    /// → Folders, or joining a shop) everything found, offered and chosen
    /// for the other one is withdrawn, and this one is checked anew.
    pub fn follow_library(&mut self, dir: &std::path::Path, h: &crate::updates::Handoff) {
        if self.library.as_deref() == Some(dir) {
            return;
        }
        if self.library.is_some() {
            self.withdraw(h);
        }
        self.library = Some(dir.to_path_buf());
    }

    /// S2: forget what was found, offered and chosen (the Library changed or
    /// became a shop's): a running check's or download's answer is dropped,
    /// nothing installs on close, and the next frame checks again.
    pub fn withdraw(&mut self, h: &crate::updates::Handoff) {
        // S1: only a public release chosen here; a trial's or the shop's
        // (rolloutui) stays.
        h.withdraw_for(crate::updates::Why::Public);
        self.checking = None;
        self.checked_at = None;
        self.found = None;
        self.offer = None;
        self.fetch = Fetch::No;
        self.chosen = None;
        self.later = None;
        self.whats_new = None;
    }

    /// UP11, UP12: a check answered. A PC whose Library is a shop's now
    /// withdraws a release it chose from the public ones (S2).
    pub fn receive(&mut self, found: crate::updates::Found, h: &crate::updates::Handoff) {
        use crate::updates::Found;
        self.checking = None;
        self.offer = match &found {
            Found::Releases(l) => crate::engine::updates::offer(crate::updates::VERSION, l, None),
            _ => None,
        };
        // A public release chosen is withdrawn; the shop's own (UP21) is
        // left alone.
        if matches!(found, Found::InShop(_)) && self.chosen.is_some() {
            h.withdraw_for(crate::updates::Why::Public);
            self.fetch = Fetch::No;
            self.chosen = None;
            self.whats_new = None;
        }
        self.found = Some(found);
    }

    /// UP13: the release the banner is about: the chosen one while it
    /// downloads or waits for the program to close (even when a later check
    /// couldn't answer), else the one offered.
    pub fn banner_release(&self) -> Option<crate::engine::updates::Offer> {
        let fetching = !matches!(self.fetch, Fetch::No);
        (if fetching { self.chosen.clone() } else { None }).or_else(|| self.offer.clone())
    }

    /// S6: the newest release in the latest check.
    pub fn newest(&self) -> Option<&str> {
        match &self.found {
            Some(crate::updates::Found::Releases(l)) => crate::engine::updates::newest(l).map(|r| r.version.as_str()),
            _ => None,
        }
    }

    /// UP14: Update when I close: download the offered release in the
    /// background (`own`: this PC's own Library folder). It installs when the
    /// program closes, never before.
    pub fn choose(&mut self, own: std::path::PathBuf, h: &'static crate::updates::Handoff) {
        let (Some(src), Some(o), Some(dir)) = (self.source.clone(), self.offer.clone(), self.library.clone()) else { return };
        if matches!(self.fetch, Fetch::Running(..) | Fetch::Ready(_)) {
            return;
        }
        let c = crate::updates::Chosen { version: o.version.clone(), dir, own, src, why: crate::updates::Why::Public };
        self.fetch = Fetch::Running(o.version.clone(), crate::updates::download_in_background(h, c));
        self.chosen = Some(o);
    }
}

/// UP14: the release chosen with Update when I close.
#[derive(Default)]
pub enum Fetch {
    #[default]
    No,
    /// Being downloaded, in the background.
    Running(String, Receiver<Result<(), String>>),
    /// Downloaded: it installs when the program closes.
    Ready(String),
    Failed(String, String),
}

impl Fetch {
    /// UP14: pick up the download's answer; `verb`: what a download that
    /// stopped couldn't do. True while it runs.
    pub fn poll(&mut self, verb: &str) -> bool {
        let Fetch::Running(v, rx) = self else { return false };
        match rx.try_recv() {
            Ok(Ok(())) => *self = Fetch::Ready(v.clone()),
            Ok(Err(e)) => *self = Fetch::Failed(v.clone(), e),
            Err(std::sync::mpsc::TryRecvError::Empty) => return true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => *self = Fetch::Failed(v.clone(), format!("Couldn't {verb} version {v}.")),
        }
        false
    }
}

/// A backup taken in the background (BK3, BK7): it's never taken on the
/// window's own thread, so a big Library never holds the window up.
#[derive(Default)]
pub struct BackupRun {
    /// Running since then (this PC's clock).
    pub since: Option<u64>,
    /// Counts the backups that ended.
    pub ended: u64,
    /// How the last one went (true: taken, or today's was there).
    pub note: Option<(bool, String)>,
    /// Save backup settings is waiting for the write lock (BK7).
    pub saving: bool,
    /// A restore running in the background since then (BK8).
    pub restoring: Option<u64>,
    /// What saving gave, for the window to take: whether they were the
    /// shop's, and this PC's own settings after it.
    pub saved: Option<(Result<bool, String>, crate::backup::Settings)>,
}

/// BK8: the Restore window: the backup picked, and whether the person
/// was asked once more (Restore pressed).
#[derive(Clone, Debug, Default)]
pub struct RestoreAsk {
    pub pick: Option<String>,
    pub sure: bool,
}

/// A small "changed" tag after a value changed for this machine, with the
/// machine file's value on hover (CO16, CO17).
fn changed_tag(ui: &mut egui::Ui, changed: bool, file: &str) {
    if changed {
        design::badge(ui, Tone::Info, "Changed").on_hover_text(format!("Default   {file}. Reset cut order restores all defaults for this machine."));
    }
}

/// UX8: collect only sections drawn by the current page. This keeps the
/// jump menu in sync with conditional forms without running a form twice.
#[derive(Clone, Default)]
struct Contents {
    titles: Vec<String>,
    jump: Option<String>,
    destination: Option<String>,
    marker: Option<egui::Rect>,
}

fn contents_id() -> egui::Id {
    egui::Id::unique("settings_contents")
}

/// Return true only while jumping here. A folded section can open on
/// navigation and still respect a later click to close it.
pub(crate) fn anchor(ui: &mut egui::Ui, title: &str) -> bool {
    let at = ui.next_widget_position();
    let jump = ui.data_mut(|data| {
        let Some(page) = data.get_temp_mut_or_default::<Option<Contents>>(contents_id()).as_mut() else { return false };
        page.titles.push(title.into());
        if page.destination.as_deref() == Some(title) {
            page.marker = Some(egui::Rect::from_min_size(at + egui::vec2(1.0, 8.0), egui::vec2(4.0, 25.0)));
        }
        page.jump.as_deref() == Some(title)
    });
    if jump { ui.scroll_to_cursor(Some(egui::Align::TOP)); }
    jump
}

pub(crate) fn card<R>(ui: &mut egui::Ui, title: &str, sub: &str, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    anchor(ui, title);
    design::section(ui, title, sub, |ui| {
        design::overflow(ui, ("settings_card", title), body)
    })
}

/// A button on a Settings page. `page` and `label` name it in
/// `engine::ops::GUI_MAP` ("Settings → Materials/Add blank"), so agents
/// keep up with it.
pub(crate) fn page_button(ui: &mut egui::Ui, page: &str, label: &str, enabled: bool) -> egui::Response {
    let _ = page;
    ui.add_enabled(enabled, egui::Button::new(label))
}

/// A labelled row inside a card.
pub(crate) fn row(ui: &mut egui::Ui, label: &str, body: impl FnOnce(&mut egui::Ui)) {
    let stacked = ui.available_width() < 460.0;
    if stacked {
        let label = ui.label(design::caption(ui, label));
        ui.horizontal_wrapped(|ui| ui.label_inputs_by(label.id, body));
    } else {
        ui.horizontal_top(|ui| {
            let label = ui.vertical(|ui| {
                ui.set_width(148.0);
                ui.add_space(5.0);
                ui.add(egui::Label::new(design::secondary(label)).wrap())
            }).inner;
            ui.horizontal_wrapped(|ui| ui.label_inputs_by(label.id, body));
        });
    }
}

/// Leave room for Browse and Reset even while the field is empty. Typing
/// the first character must not move the field or push an action below it.
pub(crate) fn path_width(ui: &egui::Ui) -> f32 {
    (ui.available_width() - 160.0).clamp(115.0, 480.0)
}

/// A file path box with Browse… and a "built-in" reset.
fn file_row(ui: &mut egui::Ui, label: &str, path: &mut String, filter: (&str, &[&str]), start: &str) -> bool {
    let mut changed = false;
    row(ui, label, |ui| {
        changed |= ui.add(egui::TextEdit::singleline(path).layouter(&mut design::wrap_input).desired_width(path_width(ui)).hint_text("built-in values")).accessible_name(label).changed();
        changed |= browse_clear(ui, path, Some(filter), start, "", "Use the built-in values");
    });
    changed
}

/// Browse… for a file of `filter` (starting in `start` when set) or, without
/// a filter, a folder (the dialog titled `title` when set) into `path`; and
/// Reset to empty `path` while it isn't (`clear_hover` on hover when set).
/// Gives whether `path` changed.
pub(crate) fn browse_clear(ui: &mut egui::Ui, path: &mut String, filter: Option<(&str, &[&str])>, start: &str, title: &str, clear_hover: &str) -> bool {
    let mut changed = false;
    if ui.button("Browse…").clicked() {
        let d = rfd::FileDialog::new();
        let d = if title.is_empty() { d } else { d.set_title(title) };
        let d = if start.is_empty() { d } else { d.set_directory(start) };
        let picked = match filter {
            Some((name, exts)) => d.add_filter(name, exts).pick_file(),
            None => d.pick_folder(),
        };
        if let Some(f) = picked {
            *path = f.display().to_string();
            changed = true;
        }
    }
    if !path.is_empty() {
        let help = if clear_hover.is_empty() { "Clear this path to use the default folder." } else { clear_hover };
        if ui.button("Reset").on_hover_text(help).clicked() {
            path.clear();
            changed = true;
        }
    }
    changed
}

/// A clickable tile in a list of connections / machines.
pub(crate) fn tile(ui: &mut egui::Ui, selected: bool, active: bool, title: &str, sub: &str) -> bool {
    let t = th();
    let w = 201.0;
    let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 54.0), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, title));
    let fill = if selected { t.accent_soft } else if resp.hovered() { t.hover } else { t.card };
    let border = if selected || resp.has_focus() { Stroke::new(1.5, t.accent) } else { Stroke::new(1.0, t.border) };
    ui.painter().rect(r, design::RADIUS, fill, border, egui::StrokeKind::Inside);
    let name = design::weight(ui, 13.5);
    let detail = egui::FontId::proportional(12.0);
    let (short, _) = design::elide(ui, title, name.clone(), w - if active { 70.0 } else { 24.0 });
    let (second, _) = design::elide(ui, sub, detail.clone(), w - 24.0);
    ui.painter().text(r.min + egui::vec2(11.0, 8.0), egui::Align2::LEFT_TOP, short, name, if selected { t.accent_fg } else { t.text_strong });
    ui.painter().text(r.min + egui::vec2(11.0, 28.0), egui::Align2::LEFT_TOP, second, detail, t.text_dim);
    if active {
        let c = r.right_top() + egui::vec2(-32.0, 17.0);
        ui.painter().rect_filled(egui::Rect::from_center_size(c, egui::vec2(45.0, 19.0)), 4, t.ok_bg);
        ui.painter().text(c, egui::Align2::CENTER_CENTER, "In use", design::weight(ui, 11.5), t.ok_fg);
    }
    resp.on_hover_text(format!("{title}\n{sub}{}", if active { "\nIn use" } else { "" })).clicked()
}

/// A group's heading on a Settings page ("IN USE").
fn group_label(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(design::caption(ui, text));
    ui.add_space(4.0);
}

/// One post on Settings → Posts: its name (and New), a line under it, and
/// its buttons on the right.
fn post_row(ui: &mut egui::Ui, name: &str, new: Option<String>, line: impl FnOnce(&mut egui::Ui), buttons: impl FnOnce(&mut egui::Ui)) {
    let t = th();
    egui::Frame::new().fill(t.card).stroke(Stroke::new(1.0, t.border)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(design::heading(ui, name, 15.0));
                    if let Some(n) = &new {
                        chip(ui, n, t.accent_soft, t.accent_fg);
                    }
                });
                ui.horizontal(line);
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), buttons);
        });
    });
    ui.add_space(8.0);
}

/// "Used by LC5, Laser 01": each machine a link that opens it.
fn used_by(ui: &mut egui::Ui, cfg: &AppSettings, users: &[usize], open: &mut Option<usize>) {
    ui.add_space(4.0);
    ui.spacing_mut().item_spacing.x = 0.0;
    ui.label(RichText::new("Used by ").size(12.5).color(th().text_dim));
    for (n, &i) in users.iter().enumerate() {
        if n > 0 {
            ui.label(RichText::new(", ").size(12.5).color(th().text_dim));
        }
        if ui.link(RichText::new(&cfg.machines[i].name).size(12.5)).on_hover_text("Open this machine").clicked() {
            *open = Some(i);
        }
    }
}

/// UX8: the same live example in General and the drawing browser. Use
/// the importer’s parser, including wildcards and reference shortening.
fn name_example(format: &str, prefix: &str, suffix: &str) -> Result<String, String> {
    use crate::filename::{Field, parse_format, part_reference, read};
    let mut stem = String::new();
    let data = if format.trim().is_empty() {
        stem.push_str("PLATE7");
        crate::filename::NameData::default()
    } else {
        let pattern = parse_format(format)?;
        for (field, separator) in &pattern.items {
            stem.push_str(match field {
                Field::Reference => "PLATE7",
                Field::Quantity => "12",
                Field::Material => "S235",
                Field::Thickness => "3",
                Field::Ignore => "JOB88",
            });
            stem.push_str(separator);
        }
        read(&pattern, &stem).ok_or("Choose a separator that does not occur in the example fields.")?
    };
    let reference = part_reference(prefix, data.reference.as_deref().unwrap_or(&stem), suffix);
    let quantity = data.quantity.map_or(String::new(), |q| format!(" × {q}"));
    Ok(format!("Example   {stem}.dxf  →  {reference}{quantity}"))
}

pub(crate) fn name_preview(ui: &mut egui::Ui, format: &str, prefix: &str, suffix: &str) {
    let (text, color) = match name_example(format, prefix, suffix) {
        Ok(example) => (example, th().accent_fg),
        Err(reason) => (format!("Check pattern — {reason}"), th().warn_fg),
    };
    ui.add(egui::Label::new(RichText::new(&text).size(12.5).color(color)).truncate());
}

/// The connection string, as Expert builds it (DB2, CN1: no user → OLE DB with Windows
/// sign-in, otherwise the ODBC "SQL Server" driver), password masked.
pub fn conn_string(c: &Connection) -> String {
    let db = crate::dbconn::LantekDb {
        server: c.server.clone(),
        database: c.database.clone(),
        user: if c.windows { String::new() } else { c.user.clone() },
        has_password: !c.password_enc.is_empty(),
        ..Default::default()
    };
    db.connection_string()
}

impl SettingsUi {
    /// UX8: an unsaved login and a server result belong to one connection.
    fn select_connection(&mut self, index: usize) {
        self.sel_conn = index;
        self.pw_input.clear();
        self.test.clear();
        self.pending = None;
    }
}

impl App {
    pub fn open_settings_at(&mut self, section: Section, title: &str) {
        self.open_settings(section);
        self.setui.jump = Some(title.into());
    }

    pub fn open_settings(&mut self, s: Section) {
        self.setui.raise = self.setui.open;
        self.setui.tube_presets = None;
        self.setui.open = true;
        self.setui.filter.clear();
        self.setui.removal = None;
        self.setui.switch_filter.clear();
        self.setui.switches_changed = false;
        self.setui.materials_filter.clear();
        self.setui.jump = None;
        self.setui.destination = None;
        self.setui.revealed = None;
        self.setui.section = s;
        if self.setui.sel_conn != self.cfg.active_conn {
            self.setui.select_connection(self.cfg.active_conn);
        }
        self.setui.sel_machine = self.cfg.active_machine;
        // Read the machine files again: they may have changed.
        self.setui.order_file = None;
        // The Materials page looks again whether the list can be changed (MA21).
        self.setui.mat_recheck = true;
        // The Shop page reads the shop again (SH5).
        self.setui.shop = None;
    }

    /// Apply the settings: the active machine's post library and BLM post
    /// files, its output kind and gas; saves when anything changed.
    pub fn apply_settings(&mut self, force: bool) {
        let m = self.cfg.machine();
        // Only the shop's quality names, notes or size rows changed (CQ7,
        // CQ9): put them on the machine in use without reading its files
        // again, so typing or dragging in those tables stays quick.
        let only_qualities = !force && self.applied_machine.as_ref().is_some_and(|a| a != &m && crate::settings::Machine { qualities: m.qualities.clone(), sizes: m.sizes.clone(), ..a.clone() } == m);
        if only_qualities {
            crate::ct1::set_shop_qualities(&m);
            self.applied_machine = Some(m.clone());
            self.refresh();
        }
        if force || self.applied_machine.as_ref() != Some(&m) {
            let reload_post = force || self.applied_machine.as_ref().map(|a| &a.post_lib) != Some(&m.post_lib);
            if reload_post {
                self.post = crate::engine::load_post(&m);
            }
            // The machine's program format may have changed without its library.
            self.post.omax = m.output == Output::Omax;
            // BV61: and its ByStar Fiber post, its switches as set now.
            self.post.bystar = crate::engine::bystar_post(&m);
            // EXP2: and with it which post files it needs.
            self.post.missing = crate::engine::unreadable_post_files(&m);
            // PO5: and whether this version has its post.
            self.post.unknown = m.unknown_post.clone();
            // BLM post values and the machine's technology file: cutting zones
            // and their order (B110–B123), leads, joints, grouping.
            crate::engine::install_machine(&m, &self.cfg.lantek_dir);
            self.blm.on = m.output == Output::BlmSiemens;
            self.blm.machine = m.name.clone();
            self.blm.gas_id = m.gas_id;
            self.blm.gas_name = m.gas_name.clone();
            self.applied_machine = Some(m);
            self.refresh();
        }
        self.cfg.warn_tech = self.warn_tech;
        self.cfg.show_unbuilt = self.dv.show_unbuilt;
        self.cfg.theme = if self.follow_system { "system" } else if crate::theme::is_dark() { "dark" } else { "light" }.into();
        if self.cfg != self.cfg_saved {
            if !self.shot_mode_now() {
                if let Err(e) = self.cfg.save() {
                    self.setui.note = format!("Couldn't save settings: {e}");
                }
            }
            self.cfg_saved = self.cfg.clone();
        }
    }

    /// A screenshot run (--screenshot), which never saves the settings.
    pub(crate) fn shot_mode_now(&self) -> bool {
        self.shot.is_some() || std::env::args().any(|a| a == "--screenshot")
    }

    /// Scrolls the page to here once `flag` is set. A screenshot keeps it
    /// in view; a person can scroll on.
    fn scroll_once(&mut self, ui: &mut egui::Ui, flag: impl Fn(&mut SettingsUi) -> &mut bool) {
        if *flag(&mut self.setui) {
            ui.scroll_to_cursor(Some(egui::Align::TOP));
            *flag(&mut self.setui) = self.shot_mode_now();
        }
    }

    pub fn settings_window(&mut self, ctx: &egui::Context) {
        // SH4: this PC adding itself to its shop, whether Settings is open
        // or not (it starts when the program opens).
        if self.poll_add_this_pc() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        // BK7: Save backup settings' answer, whatever page is open or with
        // Settings closed, so this PC's own settings are always stored.
        self.backup_settings_saved();
        if self.setui.backup_run.lock().is_ok_and(|r| r.saving) {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        if let Some(rx) = &self.setui.pending {
            use std::sync::mpsc::TryRecvError;
            match rx.try_recv() {
                Ok(r) => {
                    self.setui.test = r;
                    self.setui.pending = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.setui.test = "The server test stopped. Choose Test server to try again.".into();
                    self.setui.pending = None;
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            }
        }
        if !self.setui.open {
            self.apply_settings(false);
            return;
        }
        design::raise(ctx, "settings_window", &mut self.setui.raise);
        let mut open = !crate::design::escape(ctx, "settings_window");
        let post_before = self.post.clone();
        design::window(ctx, "settings_window", "Settings", [1120.0, 788.0], [700.0, 390.0])
            .open(&mut open)
            .max_width(1320.0)
            .resizable(true)
            .show(ctx, |ui| {
                design::window_body(ui);
                let note = !self.setui.note.is_empty();
                let h = (ui.available_height() - if note { 44.0 } else { 0.0 }).max(140.0);
                ui.horizontal_top(|ui| {
                    let rail = if ui.available_width() < 760.0 { 180.0 } else { 204.0 };
                    ui.allocate_ui_with_layout(egui::vec2(rail, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                        self.settings_navigation(ui, rail);
                    });
                    ui.add_sized([1.0, h], egui::Separator::default().vertical());
                    ui.vertical(|ui| {
                        ui.set_height(h);
                        let section = self.setui.section;
                        // Account for type scaling and a resized window on the first
                        // layout. A pending deep link must use the settled section heights.
                        let mut jump = if !self.review_shot && !ui.is_sizing_pass()
                            && self.setui.contents.as_ref().is_some_and(|p| p.0 == section)
                        {
                            self.setui.jump.take()
                        } else {
                            if self.setui.jump.is_some() { ui.ctx().request_repaint(); }
                            self.setui.jump.clone()
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.label(design::heading(ui, section.info().0, 20.0));
                            if let Some((page, titles)) = &self.setui.contents
                                && *page == section && titles.len() > 1
                            {
                                design::menu(ui, "On this page", |ui| {
                                    ui.set_min_width(200.0);
                                    if ui.button("Back to top").clicked() {
                                        jump = Some(String::new());
                                        ui.close();
                                    }
                                    ui.separator();
                                    let h = (ui.ctx().content_rect().height() - 285.0).clamp(132.0, 444.0);
                                    egui::ScrollArea::vertical().id_salt("section_menu").max_height(h).show(ui, |ui| {
                                        ui.set_max_width(335.0);
                                        for title in titles {
                                            let selected = self.setui.destination.as_ref() == Some(title);
                                            if ui.add(egui::Button::selectable(selected, title).wrap()).clicked() {
                                                jump = Some(title.clone());
                                                ui.close();
                                            }
                                        }
                                    });
                                });
                            }
                            self.editing_profile(ui, section);
                        });
                        ui.add_space(5.0);
                        // Keep a little room for the scrollbar beside the cards.
                        let body_width = (ui.available_width() - 18.0).max(220.0);
                        let top = jump.as_deref() == Some("") || (jump.is_none() && self.setui.contents.as_ref().is_some_and(|p| p.0 != section));
                        if top || ui.input(|i| i.smooth_scroll_delta.y != 0.0) {
                            self.setui.destination = None;
                        }
                        if let Some(title) = jump.as_ref().filter(|s| !s.is_empty()) {
                            self.setui.destination = Some(title.clone());
                        }
                        let contents = Contents { jump, destination: self.setui.destination.clone(), ..Default::default() };
                        ui.data_mut(|d| d.insert_temp(contents_id(), Some(contents)));
                        let out = egui::ScrollArea::vertical().id_salt(("settings_body", section as u8)).animated(!self.review_shot).auto_shrink([false, false]).show(ui, |ui| {
                            ui.set_width(body_width);
                            design::form_spacing(ui);
                            if top {
                                ui.scroll_to_cursor(Some(egui::Align::TOP));
                            }
                            match self.setui.section {
                                Section::Shop => self.settings_shop(ui),
                                Section::General => self.settings_general(ui),
                                Section::Appearance => self.settings_appearance(ui),
                                Section::Shortcuts => self.settings_shortcuts(ui),
                                Section::About => self.settings_about(ui),
                                Section::Connections => self.settings_connections(ui),
                                Section::Machines => self.settings_machines(ui),
                                Section::Posts => self.settings_posts(ui),
                                Section::Nesting => self.settings_nesting(ui),
                                Section::Materials => self.settings_materials(ui),
                                Section::Folders => self.settings_folders(ui),
                                Section::Integrations => self.settings_integrations(ui),
                                Section::Agents => self.settings_agents(ui),
                            }
                            ui.add_space(6.0);
                            #[cfg(feature = "ui-checks")]
                            crate::ui_checks::settings_body(ui);
                            let contents = ui.data_mut(|d| d.remove_temp::<Option<Contents>>(contents_id())).flatten().unwrap_or_default();
                            // Paint inside the page clip, over the card and clear of its text.
                            if let Some(rect) = contents.marker {
                                ui.painter().rect_filled(rect, 2, th().accent_fg);
                            }
                            contents
                        });
                        let contents = &out.inner;
                        crate::ui_parts::fade_if_more(ui, &out);
                        if contents.marker.is_none() { self.setui.destination = None; }
                        self.setui.contents = Some((section, out.inner.titles));
                    });
                });
                if note {
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.small_button("Dismiss").clicked() { self.setui.note.clear(); }
                        ui.add(egui::Label::new(&self.setui.note).truncate());
                    });
                }
            });
        if !open {
            self.setui.open = false;
            self.setui.removal = None;
        }
        if self.post != post_before {
            self.refresh();
        }
        self.apply_settings(false);
    }

    /// UX8: the selected profile can differ from the one in use. Keep
    /// that distinction visible even at the bottom of a long form.
    fn editing_profile(&self, ui: &mut egui::Ui, section: Section) {
        let (name, active) = match section {
            Section::Machines => {
                let Some(m) = self.cfg.machines.get(self.setui.sel_machine) else { return };
                (m.name.as_str(), self.setui.sel_machine == self.cfg.active_machine)
            }
            Section::Connections => {
                let Some(c) = self.cfg.connections.get(self.setui.sel_conn) else { return };
                (c.name.as_str(), self.setui.sel_conn == self.cfg.active_conn)
            }
            _ => return,
        };
        let name = if name.trim().is_empty() { "Unnamed" } else { name };
        let (status, tone, help) = if active {
            ("In use", Tone::Neutral, "Editing the profile in use")
        } else {
            ("Editing", Tone::Info, "This profile is being edited. Another profile is in use")
        };
        let left = ui.available_size_before_wrap().x;
        let room = if left < 144.0 { ui.max_rect().width() } else { left };
        let label = format!("{status}  ·  {name}");
        let (short, _) = design::elide(ui, &label, design::weight(ui, 12.0), (room - 25.0).max(90.0));
        design::badge(ui, tone, &short).on_hover_text(format!("{name}\n{help}."));
    }

    fn settings_navigation(&mut self, ui: &mut egui::Ui, rail: f32) {
        let t = th();
        ui.set_width(rail);
        let enter = design::search(ui, &mut self.setui.filter, "Find settings", rail - 4.0);
        let h = (ui.available_height() - 49.0).max(60.0);
        let view = (self.setui.section, h.round() as i32);
        let reveal = self.setui.revealed != Some(view);
        self.setui.revealed = Some(view);
        let mut choice = None;
        let post = self.cfg.machines.get(self.setui.sel_machine)
            .filter(|m| m.output == Output::ByStar).and_then(|_| switch_topic(&self.setui.filter));
        egui::ScrollArea::vertical().id_salt("settings_sections").max_height(h)
            .auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let mut found = false;
                for (group, items) in Section::GROUPS {
                    let mut first = true;
                    for &s in items {
                        let extra = if s == Section::Machines { post } else { None };
                        if extra.is_none() && !s.matches(&self.setui.filter) { continue; }
                        if first {
                            ui.add_space(6.0);
                            ui.label(design::caption(ui, group));
                            ui.add_space(2.0);
                            first = false;
                        }
                        let (title, hint, icon) = s.info();
                        let target = extra.map(|(topic, _)| topic).or_else(|| s.target(&self.setui.filter));
                        let sel = self.setui.section == s;
                        let row_h = if target.is_some() { 49.0 } else { 32.0 };
                        let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width() - 6.0, row_h), egui::Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, sel, title));
                        if sel || resp.hovered() || resp.has_focus() {
                            ui.painter().rect_filled(r, 5, if sel { t.accent_soft } else { t.hover });
                        }
                        if resp.has_focus() {
                            ui.painter().rect_stroke(r, 5, Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
                        }
                        if sel {
                            ui.painter().rect_filled(egui::Rect::from_min_size(r.min + egui::vec2(0.0, 6.0), egui::vec2(3.0, 20.0)), 2, t.accent);
                            if reveal { resp.scroll_to_me(Some(egui::Align::Center)); }
                        }
                        let ink = if sel { t.accent_fg } else { t.text };
                        let ir = egui::Rect::from_center_size(r.left_center() + egui::vec2(20.0, 0.0), egui::Vec2::splat(20.0));
                        draw_icon_with(ui.painter(), ir, icon, ink, t.accent_fg, false);
                        let face = if sel { design::weight(ui, 13.5) } else { egui::FontId::proportional(13.5) };
                        let at = r.left_top() + egui::vec2(37.0, 16.0);
                        ui.painter().text(at, egui::Align2::LEFT_CENTER, title, face, ink);
                        if let Some(topic) = target {
                            let font = egui::FontId::proportional(12.0);
                            let (short, _) = design::elide(ui, topic, font.clone(), r.width() - 43.0);
                            ui.painter().text(at + egui::vec2(0.0, 17.0), egui::Align2::LEFT_CENTER, short, font, t.text_dim);
                        }
                        if resp.on_hover_text(target.unwrap_or(hint)).clicked() || (enter && !found) { choice = Some((s, target)); }
                        found = true;
                    }
                }
                if !found { design::message(ui, Tone::Info, "No settings found. Try a page name or task."); }
            });
        if let Some((s, target)) = choice {
            self.setui.section = s;
            if s == Section::Machines && let Some((_, Some(code))) = post {
                self.setui.switch_filter = code.into();
                self.setui.switches_changed = false;
            }
            self.setui.jump = target.map(str::to_owned);
            self.setui.filter.clear();
            self.setui.revealed = None;
            self.setui.mat_recheck = true;
            self.setui.shop = None;
            self.setui.agents.desktop = None;
        }
        ui.separator();
        let tip = match self.setui.section {
            Section::Materials => "Use Save materials to keep edits.",
            Section::Shop => "Save changes in each section.",
            Section::Integrations => "Choose how to keep the token.",
            _ => "Settings save automatically.",
        };
        ui.label(design::secondary(tip)).on_hover_text(AppSettings::file().display().to_string());
    }

    fn settings_general(&mut self, ui: &mut egui::Ui) {
        card(ui, "Part technology", "When you change a part that has its own technology (leads, micro-joints, texts).", |ui| {
            ui.checkbox(&mut self.warn_tech, "Ask before changing a part that has technology");
            if self.tech_answer_all.is_some() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("You chose an answer for the rest of the parts.").size(11.5).color(th().text_dim));
                    if ui.button("Ask again").clicked() {
                        self.tech_answer_all = None;
                    }
                });
            }
        });
        ui.add_space(10.0);
        // CU1: the original's Concurrency management, kept on this PC only.
        card(ui, "Jobs in use", "When several PCs share one Library, a job open on one of them is in use there: the others see who has it and since when. Kept on this PC only.", |ui| {
            ui.checkbox(&mut self.cfg.in_use_warn, "Warn when opening a job someone else has in use").on_hover_text("Also marks the jobs open here as in use for the other PCs. Off: this PC neither marks its jobs nor asks; a job someone else has in use still can't be deleted, renamed or moved from here.");
            // Allow is only shown while warn is on (CU1).
            if self.cfg.in_use_warn {
                ui.checkbox(&mut self.cfg.in_use_allow, "Allow opening it anyway").on_hover_text("Off: a job someone else has in use can only be taken over, after a warning, or left closed.");
            }
        });
        ui.add_space(10.0);
        card(ui, "Part data from the file name", "Use [Reference], [Quantity], [Material] and [Thickness] in the order they appear in the DXF name. Keep the separators and use * to skip a field.", |ui| {
            ui.horizontal_wrapped(|ui| {
                let width = (ui.available_width() - 132.0).clamp(140.0, 440.0);
                ui.add(egui::TextEdit::singleline(&mut self.cfg.name_format).hint_text("e.g. [Reference]_[Quantity]_[Material]").desired_width(width)).accessible_name("File name pattern");
                if ui.button("Use example").on_hover_text("Replace the pattern above with [Reference]_[Quantity]_[Material].").clicked() {
                    self.cfg.name_format = "[Reference]_[Quantity]_[Material]".into();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Reference");
                ui.add(egui::TextEdit::singleline(&mut self.cfg.ref_prefix).hint_text("prefix").desired_width(90.0)).accessible_name("Reference prefix");
                ui.label(design::secondary("+ name +"));
                ui.add(egui::TextEdit::singleline(&mut self.cfg.ref_suffix).hint_text("suffix").desired_width(90.0)).accessible_name("Reference suffix");
            });
            ui.label(design::secondary(format!("The name is shortened if the reference exceeds {} characters.", crate::filename::REF_MAX_CHARS)));
            name_preview(ui, &self.cfg.name_format, &self.cfg.ref_prefix, &self.cfg.ref_suffix);
        });
        ui.add_space(10.0);
        // SM10: smoothing on import, off as in the original.
        card(ui, "Smoothing on import", "Some drawings come with radii and round holes drawn as many short straight lines. Smoothing turns each run of lines that lies on one circle into a true arc, so it cuts smooth instead of in facets. The part screen's Smooth does the same to one part.", |ui| {
            let unit = self.cfg.nesting.units;
            let sm = &mut self.cfg.smooth;
            ui.checkbox(&mut sm.on_import, "Smooth every drawing when it is imported");
            ui.add_enabled_ui(sm.on_import, |ui| {
                egui::Grid::new("smooth_import").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    value_row(ui, "Tolerance", |ui| ui.add(crate::smoothui::tol_drag(&mut sm.import.tol, unit)).on_hover_text("The largest gap allowed between a line and its arc, its middle included (0.05 mm by default: only finely drawn radii are smoothed)"));
                    value_row(ui, "Largest radius", |ui| ui.add(crate::units::len_drag(&mut sm.import.max_r, unit, 1.0, 1_000_000.0)).on_hover_text("Lines that would need a larger radius stay straight lines"));
                    value_row(ui, "Fewest lines per arc", |ui| ui.add(egui::DragValue::new(&mut sm.import.min_lines).range(0..=crate::engine::smooth::MAX_MIN_LINES).speed(0.2)).on_hover_text("An arc replaces at least this many lines (never fewer than 2)"));
                });
            });
        });
        ui.add_space(10.0);
        // TX2: the smallest marking text an agent makes.
        card(ui, "Marking text", "An agent that adds a marking text makes it smaller when the spot is tight, so it stays clear of holes and bend lines. It never goes below this height: smaller letters burn shut. Text you place yourself is not limited.", |ui| {
            let unit = self.cfg.nesting.units;
            egui::Grid::new("mark_text").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                value_row(ui, "Smallest height an agent makes", |ui| ui.add(crate::units::len_drag(&mut self.cfg.mark_text_min, unit, 0.5, 50.0)).on_hover_text("Capital height. 2 mm (0.08 in) until you set what reads on your machine"));
            });
        });
        ui.add_space(10.0);
        card(ui, "Example jobs", "Five example jobs to try the app with. Turn off to start with one empty job.", |ui| {
            ui.checkbox(&mut self.cfg.examples, "Start with the example jobs (takes effect next start)");
        });
        ui.add_space(10.0);
        card(ui, "Database jobs", "The Job Explorer can list the jobs of the connection in use, next to this PC's jobs.", |ui| {
            ui.checkbox(&mut self.cfg.auto_db, "Load them at start-up when the connection can sign in by itself (Windows account or remembered password)");
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Connection in use: {}", self.cfg.conn().map_or("none".to_string(), |c| c.name.clone()))).size(11.5).color(th().text_dim));
                if ui.small_button("Connections…").clicked() {
                    self.setui.section = Section::Connections;
                }
            });
        });
        ui.add_space(10.0);
        card(ui, "Commands", "Some commands aren't available yet.", |ui| {
            ui.checkbox(&mut self.dv.show_unbuilt, "Show them greyed out in the ribbons");
            self.dv.show_missing |= ui.button("Drawing commands coming soon…").clicked();
        });
    }

    fn settings_appearance(&mut self, ui: &mut egui::Ui) {
        use egui::ThemePreference::{Dark, Light, System};
        let compact = ui.clip_rect().height() < 520.0;
        let help = if compact { "" } else { "Use the sun and moon in the title bar to switch between Light and Dark." };
        card(ui, "Theme", help, |ui| {
            ui.horizontal_wrapped(|ui| {
                // Leave room for rounding each card to physical pixels at fractional zoom.
                let space = ui.available_width() - 2.0 * ui.spacing().item_spacing.x;
                let width = (space / 3.0 - 1.0).floor().clamp(120.0, 190.0);
                let desktop = if cfg!(windows) { "Match Windows" } else { "Match desktop" };
                self.theme_choice(ui, "Light", "Bright rooms", Light, width);
                self.theme_choice(ui, "Dark", "Low light", Dark, width);
                self.theme_choice(ui, "Follow system", desktop, System, width);
            });
        });
        ui.add_space(10.0);
        self.accent_choice(ui, compact);
        ui.add_space(10.0);
        self.settings_ui_size(ui, compact);
    }

    fn theme_choice(&mut self, ui: &mut egui::Ui, name: &str, sub: &str, mode: egui::ThemePreference, width: f32) {
        let system = mode == egui::ThemePreference::System;
        let dark = mode == egui::ThemePreference::Dark;
        let sel = if system { self.follow_system } else { !self.follow_system && crate::theme::is_dark() == dark };
        let t = th();
        let (r, resp) = ui.allocate_exact_size(egui::vec2(width, 84.0), egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, sel, name));
        let edge = if sel || resp.has_focus() { Stroke::new(1.5, t.accent_fg) } else { Stroke::new(1.0, t.control_edge) };
        ui.painter().rect(r, 10, if sel { t.accent_soft } else if resp.hovered() { t.hover } else { t.card }, edge, egui::StrokeKind::Inside);
        // Show both palettes for a setting that can switch during the day.
        let preview = egui::Rect::from_min_size(r.min + egui::vec2(14.0, 10.0), egui::vec2(68.0, 26.0));
        for theme in [false, true].map(|mode| crate::theme::palette(mode, self.cfg.accents[mode as usize])) {
            if !system && theme.dark != dark { continue; }
            let mut clip = preview;
            if system {
                if !theme.dark { clip.max.x = preview.center().x; } else { clip.min.x = preview.center().x; }
            }
            let p = ui.painter_at(clip);
            let at = |x, y| preview.min + egui::vec2(x, y);
            let (active, _) = theme.workspace_colors();
            p.rect_filled(preview, 4, theme.chrome);
            p.rect_filled(egui::Rect::from_min_max(preview.min, at(68.0, 8.0)), CornerRadius { sw: 0, se: 0, ..CornerRadius::same(4) }, theme.title);
            p.rect_filled(egui::Rect::from_min_max(at(4.0, 2.0), at(18.0, 6.0)), 1, active);
            p.rect_filled(egui::Rect::from_min_max(at(0.0, 8.0), at(68.0, 11.0)), 0, theme.pane_header);
            p.rect_filled(egui::Rect::from_min_max(at(4.0, 15.0), at(18.0, 19.0)), 1, theme.accent_soft);
            p.rect_filled(egui::Rect::from_min_max(at(21.0, 14.0), at(65.0, 23.0)), 2, theme.canvas_b);
            p.rect_stroke(preview, 4, Stroke::new(1.0, theme.control_edge), egui::StrokeKind::Inside);
        }
        if sel {
            let c = r.right_top() + egui::vec2(-19.0, 19.0);
            ui.painter().circle_filled(c, 9.0, t.accent);
            crate::controls::Mark::Check.paint(ui.painter(), egui::Rect::from_center_size(c, egui::Vec2::splat(15.0)), egui::Color32::WHITE, egui::Color32::WHITE);
        }
        ui.painter().text(r.left_top() + egui::vec2(14.0, 42.0), egui::Align2::LEFT_TOP, name, design::weight(ui, 14.0), if sel { t.accent_fg } else { t.text_strong });
        ui.painter().text(r.left_top() + egui::vec2(14.0, 61.0), egui::Align2::LEFT_TOP, sub, egui::FontId::proportional(12.0), t.text_dim);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.follow_system = system;
            if !system { crate::theme::apply(ui.ctx(), dark, self.cfg.accents[dark as usize]); }
        }
    }

    /// UX13: each desktop mode remembers its own choice, even on Follow system.
    // ui-check settings-appearance accent_and_agent_shortcuts_work_on_the_desktop
    fn accent_choice(&mut self, ui: &mut egui::Ui, compact: bool) {
        use crate::settings::{accent_hex, parse_accent};
        use crate::theme::{ACCENTS, default_accent};
        let t = th();
        let i = t.dark as usize;
        let default = default_accent(t.dark);
        let current = self.cfg.accents[i].unwrap_or(default);
        let mut chosen = None;
        let sub = if compact { "" } else if t.dark {
            "Dark mode · Choose a swatch or enter a hex color. Light keeps its own choice."
        } else {
            "Light mode · Choose a swatch or enter a hex color. Dark keeps its own choice."
        };
        card(ui, "Accent color", sub, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (name, rgb) in ACCENTS {
                    let on = current == rgb;
                    let (r, response) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::click());
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
                    let [r8, g, b] = rgb;
                    let fill = egui::Color32::from_rgb(r8, g, b);
                    let ink = crate::theme::swatch_ink(fill);
                    let p = ui.painter();
                    if on || response.hovered() || response.has_focus() {
                        let focus = response.has_focus();
                        p.rect_stroke(r, 8, Stroke::new(if focus { 2.0 } else { 1.0 },
                            if focus || on { t.text_strong } else { t.control_edge }), egui::StrokeKind::Inside);
                    }
                    p.rect_filled(r.shrink(3.0), 5, fill);
                    if on {
                        crate::controls::Mark::Check.paint(p, r.shrink(6.0), ink, ink);
                    }
                    if response.on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!("{name} · {}", accent_hex(rgb))).clicked() {
                        chosen = Some(rgb);
                    }
                }
            });
            ui.add_space(4.0);
            let draft = self.setui.accent_text[i].get_or_insert_with(|| accent_hex(current));
            ui.horizontal_wrapped(|ui| {
                ui.label(if !compact { "Hex" } else if t.dark { "Dark hex" } else { "Light hex" });
                let edit = ui.add(egui::TextEdit::singleline(draft).id_salt(("accent_hex", i))
                    .desired_width(82.0).font(egui::TextStyle::Monospace)).accessible_name(ACCENT_FIELD);
                let parsed = parse_accent(draft);
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if page_button(ui, "Appearance", "Apply color", parsed.is_some() && parsed != Some(current)).clicked() || enter {
                    chosen = parsed;
                }
                if page_button(ui, "Appearance", "Reset color", current != default || parsed != Some(current)).clicked() {
                    chosen = Some(default);
                }
                if parsed.is_none() {
                    ui.colored_label(t.warn_fg, "Use six hex digits, e.g. #D97757.");
                }
            });
            if !compact {
                ui.label(design::secondary("Button and text shades adjust for contrast. Drawing and cut colors stay the same."));
            }
        });
        if let Some(rgb) = chosen {
            self.cfg.accents[i] = (rgb != default).then_some(rgb);
            self.setui.accent_text[i] = None;
            crate::theme::apply(ui.ctx(), t.dark, self.cfg.accents[i]);
            ui.ctx().request_repaint();
        }
    }

    fn settings_ui_size(&mut self, ui: &mut egui::Ui, compact: bool) {
        let help = "How far one turn of the mouse wheel scrolls lists and panels.";
        let mut speed = |ui: &mut egui::Ui| {
            ui.add(egui::Slider::new(&mut self.cfg.scroll_speed, 1.0..=5.0).step_by(0.5).suffix("×"))
                .accessible_name("Scroll speed").on_hover_text(help);
        };
        if compact {
            anchor(ui, "Scrolling");
            ui.horizontal_wrapped(|ui| {
                ui.label(design::heading(ui, "Scrolling", 15.0));
                speed(ui);
            });
        } else {
            card(ui, "Scrolling", help, speed);
        }
        ui.add_space(10.0);
        card(ui, "Interface size", "Bigger text and buttons for shop-floor screens (Expert's ribbon font sizes).", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (k, name) in crate::settings::UI_SIZES.iter().enumerate() {
                    if ui.add(egui::Button::new(*name).selected(self.cfg.ui_size as usize == k).min_size(egui::vec2(120.0, 30.0))).clicked() {
                        self.cfg.ui_size = k as u8;
                    }
                }
            });
        });
    }

    fn settings_nesting(&mut self, ui: &mut egui::Ui) {
        use crate::units::{drag_len, LenUnit};
        card(ui, "Units", "Every length in the app is shown and typed in this unit: sheet sizes, thickness, part sizes, gap and margin, the cursor position, the stock list and remnants. Inches can be typed as fractions (1/4, 1 1/2), decimals or steel gauges (10ga); either unit can be typed with its suffix (6.35mm, 1/4in). DXF and DWG drawings that don't say their unit are read in it too. Machine programs keep the unit set for the machine (Machines & output).", |ui| {
            ui.horizontal(|ui| {
                for u in [LenUnit::Mm, LenUnit::Inch] {
                    ui.radio_value(&mut self.cfg.nesting.units, u, u.label());
                }
            });
        });
        ui.add_space(10.0);
        let u = self.cfg.nesting.units;
        card(ui, "New jobs start with", "The smallest distance between two parts, and the distance every part keeps from the sheet edge. A job keeps its own values (Nesting screen → Spacing).", |ui| {
            row(ui, "Part gap", |ui| {
                drag_len(ui, &mut self.cfg.nesting.part_gap, u, 50.0);
                ui.label(RichText::new(u.other(self.cfg.nesting.part_gap)).size(11.5).color(th().text_dim));
            });
            row(ui, "Edge margin", |ui| {
                drag_len(ui, &mut self.cfg.nesting.edge_margin, u, 100.0);
                ui.label(RichText::new(u.other(self.cfg.nesting.edge_margin)).size(11.5).color(th().text_dim));
            });
            ui.horizontal(|ui| {
                let same = self.spec.gap == self.cfg.nesting.part_gap && self.spec.margin == self.cfg.nesting.edge_margin;
                if ui.add_enabled(!same, egui::Button::new("Use for the open job too")).on_hover_text("Set the open job's part gap and edge margin to these (nest again afterwards)").clicked() {
                    self.checkpoint();
                    self.spec.gap = self.cfg.nesting.part_gap;
                    self.spec.margin = self.cfg.nesting.edge_margin;
                    self.stale = true;
                    self.refresh();
                    self.setui.note = "The open job now uses these — nest again to apply them to its sheets.".into();
                }
                ui.label(RichText::new(format!("Open job: gap {}, margin {}", u.show(self.spec.gap), u.show(self.spec.margin))).size(11.5).color(th().text_dim));
            });
        });
        ui.add_space(10.0);
        card(ui, "Moving parts by hand", "Select parts on the sheet (click, Shift/Ctrl + click, or drag a window on empty sheet), then: Ctrl + arrow keys slide them until they meet the next part at the part gap (or the margin); Alt + arrow keys move them exactly by the step — like the original, that move doesn't stop at other parts (the status line warns when they end up closer than the part gap). Lantek's own values are taken from its install the first time the app starts.", |ui| {
            row(ui, "Step (Alt + arrows)", |ui| {
                if drag_len(ui, &mut self.cfg.nesting.step, u, 1000.0).changed() {
                    self.cfg.nesting.step = self.cfg.nesting.step.max(0.001);
                }
                ui.label(RichText::new(u.other(self.cfg.nesting.step)).size(11.5).color(th().text_dim));
            });
            ui.checkbox(&mut self.cfg.nesting.snap, "Snap dragged parts to one part gap from a neighbour or to the margin (hold Alt while dragging to place freely)");
            ui.add_enabled_ui(self.cfg.nesting.snap, |ui| {
                row(ui, "Snap reach", |ui| {
                    ui.add(egui::DragValue::new(&mut self.cfg.nesting.snap_px).range(2.0..=60.0).speed(0.5).suffix(" px on screen")).accessible_name("Snap reach");
                });
            });
            ui.checkbox(&mut self.cfg.nesting.halo, "Show the part gap as a dashed outline around parts being dragged");
            ui.checkbox(&mut self.cfg.nesting.keys_clockwise, "Ctrl + 1/5/0/3/4/9 turn clockwise (off: counter-clockwise)");
            row(ui, "Turn step", |ui| {
                ui.horizontal_wrapped(|ui| {
                    for v in crate::turnbar::STEPS {
                        let label = if v == 0.0 { "Free".to_string() } else { crate::nest::angle_text(v) };
                        if ui.selectable_label((self.cfg.nesting.turn_step - v).abs() < 1e-9, label).clicked() {
                            self.cfg.nesting.turn_step = v;
                        }
                    }
                    let mut v = if crate::turnbar::STEPS.iter().any(|&s| (s - self.cfg.nesting.turn_step).abs() < 1e-9) { self.turn_custom } else { self.cfg.nesting.turn_step };
                    if ui.add(egui::DragValue::new(&mut v).range(0.1..=crate::settings::TURN_STEP_MAX).speed(0.25).max_decimals(2).suffix("°")).accessible_name("Custom turn step").on_hover_text("Your own step").changed() {
                        self.turn_custom = v;
                        self.cfg.nesting.turn_step = v;
                    }
                });
            });
            ui.label(RichText::new("What Ctrl + Q / Ctrl + W and the turn bar's buttons turn by, and what a turn by the round handle snaps to (Free: any angle, to 0.1°; the keys then turn 1°).").size(11.5).color(th().text_dim));
            ui.checkbox(&mut self.cfg.nesting.turn_bar, "Show the turn bar under selected parts (turn by the step, type an angle, choose the step)");
        });
    }

    fn settings_shortcuts(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            design::search(ui, &mut self.setui.shortcuts_filter, "Find a key, gesture or action", 280.0);
            if design::copy_button(ui, "Copy list", "Copy all keyboard and mouse shortcuts", || {
                let w = SHORTCUTS.iter().map(|s| s.0.len()).max().unwrap_or(0);
                SHORTCUTS.iter().map(|(k, d)| format!("{k:<w$}  {d}\n")).collect()
            }) {
                self.setui.note = "Shortcut list copied.".into();
            }
        });
        let query = self.setui.shortcuts_filter.trim().to_lowercase();
        card(ui, "Keyboard and mouse", "", |ui| {
            let mut count = 0;
            for &(key, action) in SHORTCUTS {
                if !key.to_lowercase().contains(&query) && !action.to_lowercase().contains(&query) { continue; }
                if count > 0 { ui.separator(); }
                let width = (ui.available_width() * 0.36).min(274.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        egui::Frame::new().fill(th().hover).corner_radius(4).inner_margin(egui::Margin::symmetric(7, 3)).show(ui, |ui| {
                            ui.add(egui::Label::new(design::heading(ui, key, 12.5)).wrap());
                        });
                    });
                    ui.add(egui::Label::new(action).wrap());
                });
                count += 1;
            }
            if count == 0 { ui.label(design::secondary("No shortcuts match this search.")); }
        });
    }

    fn settings_about(&mut self, ui: &mut egui::Ui) {
        card(ui, "Sheet nesting", "A rebuild of a sheet-metal CAD/CAM nesting system.", |ui| {
            // UP3: the version is the package version a release is tagged with.
            row(ui, "Version", |ui| {
                ui.label(RichText::new(crate::updates::VERSION).strong());
            });
            if let Some(note) = crate::updates::install_note() {
                row(ui, "Installer", |ui| {
                    ui.label(RichText::new(note).color(th().text_dim));
                });
            }
            row(ui, "Settings file", |ui| {
                ui.label(RichText::new(AppSettings::file().display().to_string()).monospace().size(11.5));
            });
            row(ui, "Machine in use", |ui| {
                ui.label(self.cfg.machine().name);
            });
            row(ui, "Database in use", |ui| {
                ui.label(self.cfg.conn().map_or("none".to_string(), |c| c.name.clone()));
            });
            egui::CollapsingHeader::new("Compression notices").show(ui, |ui| {
                ui.label(RichText::new(include_str!("../assets/zlib-bitexact-LICENSE.txt")).size(11.5));
            });
        });
        ui.add_space(10.0);
        card(ui, "Compared with the original", "", |ui| {
            self.dv.show_missing |= ui.button("Drawing commands coming soon…").clicked();
        });
    }

    pub(crate) fn import_lantek_ui(&mut self) {
        let start = if self.cfg.lantek_dir.is_empty() { crate::settings::lantek_default_dir() } else { self.cfg.lantek_dir.clone() };
        if let Some(d) = rfd::FileDialog::new().set_title("Lantek Expert folder (with LANTEKIN.CNI)").set_directory(&start).pick_folder() {
            let before = self.cfg.conn().cloned();
            self.setui.note = self.cfg.import_lantek(&d.display().to_string());
            self.setui.select_connection(self.cfg.active_conn);
            if before.as_ref() != self.cfg.conn() { self.dbb.reset_connection(); }
            self.setui.sel_machine = self.cfg.active_machine;
        }
    }

    /// UX11: both the setup and Settings automatically save local changes.
    /// Identify the exact entry and any replacement before removing it.
    pub(crate) fn confirm_config_removal(&mut self, ctx: &egui::Context, page: Section, k: usize, ask: bool) -> bool {
        if !ask && self.setui.removal.is_none() { return false; }
        let machine = page == Section::Machines;
        let (name, active, next) = if machine {
            let list = &self.cfg.machines;
            if k >= list.len() || list.len() <= 1 { self.setui.removal = None; return false; }
            let next = if k + 1 < list.len() { k + 1 } else { k - 1 };
            (&list[k].name, self.cfg.active_machine, Some(&list[next].name))
        } else {
            let list = &self.cfg.connections;
            if k >= list.len() { self.setui.removal = None; return false; }
            let other = list.get(k + 1).or_else(|| k.checked_sub(1).and_then(|i| list.get(i)));
            (&list[k].name, self.cfg.active_conn, other.map(|c| &c.name))
        };
        let target = (page, k, name.clone());
        if !ask && self.setui.removal.as_ref() != Some(&target) {
            self.setui.removal = None;
            return false;
        }
        let (title, mut message) = if machine {
            ("Remove this machine?", "This PC will lose the machine setup. Program folders and post files stay on disk.".to_owned())
        } else {
            ("Remove this connection?", "This PC will lose the connection and any remembered sign-in. The database stays in place.".to_owned())
        };
        if active == k {
            if let Some(next) = next {
                message.push_str(&format!(" This PC will use “{next}” instead."));
            } else {
                message.push_str(" No database connection will be selected.");
            }
        }
        let which = if active == k { "In use on this PC" } else { "On this PC" };
        let answer = design::removal(ctx, "remove_config", title, name, which, &message, |ui| {
            if machine { design::danger(ui, "Remove machine") } else { design::danger(ui, "Remove connection") }
        });
        self.setui.removal = answer.is_none().then_some(target);
        answer == Some(true)
    }

    fn settings_connections(&mut self, ui: &mut egui::Ui) {
        let active = self.cfg.conn().cloned();
        let editing = self.cfg.connections.get(self.setui.sel_conn).cloned();
        ui.horizontal_wrapped(|ui| {
            if ui.button("+ New connection").clicked() {
                self.cfg.connections.push(Connection::default());
                self.setui.select_connection(self.cfg.connections.len() - 1);
            }
            if ui.button("Import from Lantek…").on_hover_text("Add the database and machines of a Lantek Expert install, and its settings for moving parts by hand (step, turn direction, gap outline)").clicked() {
                self.import_lantek_ui();
            }
        });
        ui.label(design::secondary("Browse database opens the SQL Server connection marked In use. Select a connection to edit it."));
        ui.add_space(8.0);
        if self.cfg.connections.is_empty() {
            card(ui, "No connections yet", "Add one, or import the database a Lantek Expert install uses.", |_| {});
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for k in 0..self.cfg.connections.len() {
                let c = &self.cfg.connections[k];
                let sub = if c.server.is_empty() { "not set up".to_string() } else { format!("{} · {}", c.database, c.server) };
                if tile(ui, self.setui.sel_conn == k, self.cfg.active_conn == k, &c.name, &sub) {
                    self.setui.select_connection(k);
                }
            }
        });
        ui.add_space(10.0);
        let k = self.setui.sel_conn.min(self.cfg.connections.len() - 1);
        self.setui.sel_conn = k;
        let mut delete = false;
        let mut use_it = false;
        let mut browse = false;
        let mut test = false;
        card(ui, "Connection", "Where the database is and how to sign in.", |ui| {
            let c = &mut self.cfg.connections[k];
            row(ui, "Name", |ui| {
                ui.add(egui::TextEdit::singleline(&mut c.name).desired_width(280.0));
            });
            row(ui, "Server", |ui| {
                ui.add(egui::TextEdit::singleline(&mut c.server).desired_width(280.0).hint_text("host\\instance, host or host,port")).accessible_name("Server");
            });
            row(ui, "Database", |ui| {
                ui.add(egui::TextEdit::singleline(&mut c.database).desired_width(280.0).hint_text("database name")).accessible_name("Database name");
            });
            row(ui, "Sign in with", |ui| {
                ui.radio_value(&mut c.windows, true, "My Windows account");
                ui.radio_value(&mut c.windows, false, "SQL Server login");
            });
            if !c.windows {
                row(ui, "User name", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut c.user).desired_width(200.0).hint_text("e.g. sa or lantek")).accessible_name("Database user name");
                });
                row(ui, "Password", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.setui.pw_input).password(true).desired_width(200.0).hint_text(if c.password_enc.is_empty() { "password" } else { "remembered — type to change" })).accessible_name("Database password");
                    if ui.add_enabled(!self.setui.pw_input.is_empty(), egui::Button::new("Remember")).on_hover_text("Saved encrypted for your Windows account on this PC").clicked() {
                        match crate::settings::protect(&self.setui.pw_input) {
                            Ok(enc) => {
                                c.password_enc = enc;
                                self.setui.pw_input.clear();
                                self.setui.note = "Password remembered (encrypted for your Windows account).".into();
                            }
                            Err(e) => self.setui.note = e,
                        }
                    }
                    if !c.password_enc.is_empty() {
                        chip(ui, "remembered", th().ok_bg, th().ok_fg);
                        if ui.small_button("Forget").clicked() {
                            c.password_enc.clear();
                        }
                    }
                });
            }
            let hint = crate::dbbrowse::connection_hint(c);
            if let Some(text) = hint {
                design::message(ui, design::Tone::Info, text);
            } else {
                ui.add(egui::Label::new(RichText::new(conn_string(c)).monospace().size(12.0).color(th().text_dim)).wrap());
            }
            design::actions(ui, |ui| {
                let active = self.cfg.active_conn == k;
                if active { design::badge(ui, Tone::Good, "In use"); }
                else { use_it |= ui.button("Use this connection").clicked(); }
                let server = !c.server.trim().is_empty();
                test |= ui.add_enabled(server && self.setui.pending.is_none(), egui::Button::new("Test server"))
                    .on_hover_text("Check the server responds without signing in")
                    .on_disabled_hover_text(if server { "Testing this server." } else { "Enter a server first." }).clicked();
                browse |= design::primary(ui, "Open database…", hint.is_none())
                    .on_hover_text("Use this connection, sign in and browse jobs and tables")
                    .on_disabled_hover_text(hint.unwrap_or_default()).clicked();
                delete |= design::danger(ui, "Remove connection…").clicked();
            });
            if editing.as_ref().is_some_and(|old| old.server != c.server || old.database != c.database || old.windows != c.windows || old.user != c.user) {
                self.setui.pw_input.clear();
            }
            if editing.as_ref().is_none_or(|old| old.server != c.server || old.database != c.database) {
                self.setui.test.clear();
                self.setui.pending = None;
            }
            if self.setui.pending.is_some() {
                ui.horizontal(|ui| { ui.spinner(); ui.label("Testing server…"); });
            } else if !self.setui.test.is_empty() {
                let tone = if self.setui.test.starts_with('✔') { design::Tone::Good } else { design::Tone::Warning };
                design::message(ui, tone, &self.setui.test);
            }
        });
        if test {
            let c = self.cfg.connections[k].clone();
            let db = crate::dbconn::LantekDb { server: c.server, database: c.database, ..Default::default() };
            self.setui.pending = Some(crate::shared::in_background(move || crate::dbconn::test_reach(&db)));
            self.setui.test = "Testing…".into();
        }
        if use_it || browse {
            self.cfg.active_conn = k;
        }
        let delete = self.confirm_config_removal(ui.ctx(), Section::Connections, k, delete);
        if delete {
            self.cfg.connections.remove(k);
            self.setui.select_connection(k.saturating_sub(1));
            if self.cfg.active_conn > k || self.cfg.active_conn >= self.cfg.connections.len() {
                self.cfg.active_conn = self.cfg.active_conn.saturating_sub(1);
            }
        }
        if self.cfg.conn() != active.as_ref() {
            self.dbb.reset_connection();
        }
        if browse && !delete {
            if !self.setui.pw_input.is_empty() {
                self.dbb.password = self.setui.pw_input.clone();
            }
            // Request exactly once. Opening a ready browser can itself start
            // a read, and a login without a password should first prompt.
            self.dbb.page = 0;
            if self.db_ready() && self.dbb.pending.is_none() && !self.shot_mode_now() {
                self.dbb.show();
                self.db_open_now();
            } else {
                self.open_db_browser();
            }
        }
    }

    // ui-check settings-machines inspect_machine_presets_and_return_without_changing_the_machine
    fn settings_machines(&mut self, ui: &mut egui::Ui) {
        if let Some(mut panel) = self.setui.tube_presets.take() {
            if ui.button("Back to machines").clicked() {
                return;
            }
            ui.label(design::heading(ui, "LT8 presets", 19.));
            panel.show(ui, &self.library_at(), None);
            self.setui.tube_presets = Some(panel);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("LT8 presets…").clicked() {
                self.setui.tube_presets = Some(crate::tubeoutput::presets::Manager::new(&self.library_dir(), None));
            }
            if ui.button("+ New machine").clicked() {
                // PO3: on the first post that is on.
                self.cfg.machines.push(Machine { name: format!("Machine {}", self.cfg.machines.len() + 1), output: crate::engine::posts::first_on(&self.cfg), ..Default::default() });
                self.setui.sel_machine = self.cfg.machines.len() - 1;
            }
            if ui.button("Import from Lantek…").clicked() {
                self.import_lantek_ui();
            }
        });
        ui.label(design::secondary("Select a machine to edit it. Use this machine changes which machine cuts the open job."));
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for k in 0..self.cfg.machines.len() {
                let m = &self.cfg.machines[k];
                let sub = format!("{} · {}", m.kind.process(), m.post_name());
                if tile(ui, self.setui.sel_machine == k, self.cfg.active_machine == k, &m.name, &sub) {
                    self.setui.sel_machine = k;
                }
            }
        });
        ui.add_space(10.0);
        let k = self.setui.sel_machine.min(self.cfg.machines.len() - 1);
        self.setui.sel_machine = k;
        let start = self.cfg.lantek_dir.clone();
        let mut delete = false;
        let mut use_now = false;
        let kind_before = self.cfg.machines[k].kind;
        let export_dir = if self.cfg.export_dir.is_empty() { "Documents\\Sheet Nesting".to_string() } else { self.cfg.export_dir.clone() };
        // PO3: a machine picks a post that is on.
        let posts_on: Vec<&'static crate::engine::posts::Post> = crate::engine::posts::POSTS.iter().filter(|p| crate::engine::posts::is_on(&self.cfg, p)).collect();
        let some_off = posts_on.len() < crate::engine::posts::POSTS.len();
        let mut to_posts = false;
        card(ui, "Machine", "", |ui| {
            let can_delete = self.cfg.machines.len() > 1;
            let active = self.cfg.active_machine == k;
            let m = &mut self.cfg.machines[k];
            row(ui, "Name", |ui| {
                ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(280.0));
            });
            // What it does: picking the machine on the Sheet tab sets the job to it (MK1).
            row(ui, "Process", |ui| {
                ui.vertical(|ui| {
                    egui::ComboBox::from_id_salt("machine_kind").width(180.0).selected_text(m.kind.process()).show_choices(ui, |ui| {
                        for k in crate::machine::MachineKind::ALL {
                            ui.selectable_value(&mut m.kind, k, k.process()).on_hover_text(k.describe());
                        }
                    });
                    ui.add(egui::Label::new(design::secondary(m.kind.describe())).wrap());
                });
            });
            row(ui, "Post", |ui| {
                ui.vertical(|ui| {
                    for p in &posts_on {
                        let sel = m.unknown_post.is_empty() && m.output == p.output;
                        if ui.radio(sel, p.name).on_hover_text(format!("Writes {} per sheet", p.writes)).clicked() {
                            m.output = p.output;
                            m.unknown_post.clear();
                        }
                    }
                    to_posts |= some_off && ui.link(RichText::new("More posts").size(12.0)).on_hover_text("Settings → Posts").clicked();
                });
            });
            // PO5: saved by a newer version with a post this one doesn't have.
            if !m.unknown_post.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(154.0);
                    ui.add(egui::Label::new(RichText::new(format!("⚠ Set to the post \"{}\", which this version doesn't have: its programs are refused. Update this PC, or pick a post.", m.unknown_post)).size(11.5).color(th().warn_fg)).wrap());
                });
            }
            // GS17: the machine's gas, a pick from the list: the gas a new
            // job starts with (GS12). A saved number and name that aren't the
            // list's pair stay as saved until a gas is picked; nothing is
            // written by just looking.
            row(ui, "Gas", |ui| {
                let shown = m.gas().map_or_else(|| format!("{} \"{}\" (as saved)", m.gas_id, m.gas_name), |g| g.name().to_string());
                let mut picked = None;
                egui::ComboBox::from_id_salt("machine_gas")
                    .width(180.0)
                    .selected_text(shown)
                    .show_choices(ui, |ui| {
                        for g in crate::gas::Gas::ALL {
                            let what = if g.program_name() == g.name() { format!("Gas {} in the LC5 program", g.number()) } else { format!("Gas {} in the LC5 program, written {}", g.number(), g.program_name()) };
                            if ui.selectable_label(m.gas() == Some(g), g.name()).on_hover_text(what).clicked() {
                                picked = Some(g);
                            }
                        }
                    })
                    .response
                    .accessible_name("Default gas for new jobs")
                    .on_hover_text("The gas a new job on this machine starts with; each job keeps its own, picked on the Sheet tab. Jobs saved before jobs carried a gas are cut with this one.");
                if let Some(g) = picked {
                    m.pick_gas(g);
                }
            });
            if let Some(note) = m.gas_mismatch() { design::message(ui, Tone::Warning, &note); }
            // BEV3: whether this waterjet's head tilts, and how far.
            // ui-check settings-tilting-head a_machine_that_cuts_upright_sends_you_to_its_tilting_head
            if m.output == Output::Omax {
                row(ui, "Tilting head", |ui| {
                    let mut on = m.head_tilt > 0.0;
                    if ui.checkbox(&mut on, "Cuts bevels").on_hover_text("The machine has a head that tilts (OMAX A-Jet). Programs for beveled parts are refused while this is off.").changed() {
                        m.head_tilt = if on { crate::engine::bevel::HEAD_LEAN } else { 0.0 };
                    }
                    if on {
                        ui.label(design::secondary("up to"));
                        ui.add(egui::DragValue::new(&mut m.head_tilt).range(1.0..=crate::engine::bevel::HEAD_LEAN).speed(0.25).max_decimals(1).suffix("°")).accessible_name("Most the head tilts");
                    }
                });
            }
            design::actions(ui, |ui| {
                if active { design::badge(ui, Tone::Good, "In use"); }
                else {
                    use_now |= design::primary(ui, "Use this machine", true)
                        .on_hover_text("Cut the open job on this machine, as on the Sheet tab").clicked();
                }
                if can_delete { delete |= design::danger(ui, "Remove machine…").clicked(); }
            });
        });
        if to_posts {
            self.setui.section = Section::Posts;
            return;
        }
        // In use = the open job is cut on it too (MK1).
        if use_now || (self.cfg.active_machine == k && self.spec.machine != self.cfg.machines[k].kind && kind_before != self.cfg.machines[k].kind) {
            self.cfg.active_machine = k;
            self.spec.machine = self.cfg.machines[k].kind;
            self.refresh();
        }
        if self.confirm_config_removal(ui.ctx(), Section::Machines, k, delete) {
            self.remove_configured_machine(k);
            self.setui.sel_machine = k.min(self.cfg.machines.len() - 1);
            return;
        }
        ui.add_space(10.0);
        // EXP3: the selected machine's output can have a separate destination.
        let machine = &mut self.cfg.machines[k];
        let hint = format!("Export writes programs for {} in a subfolder per job. Leave this blank to use the export folder in Folders.", machine.name);
        card(ui, "Programs folder", &hint, |ui| {
            row(ui, "Folder", |ui| {
                ui.add(egui::TextEdit::singleline(&mut machine.programs_dir).layouter(&mut design::wrap_input).desired_width(path_width(ui)).hint_text(&export_dir))
                    .accessible_name("Programs folder for this machine")
                    .on_hover_text("Give this machine a folder of its own to also write a copy of the programs for it when another machine is busy.");
                browse_clear(ui, &mut machine.programs_dir, None, "", "", "");
            });
        });
        ui.add_space(10.0);
        let output = self.cfg.machines[k].output;
        if output == Output::Iso {
            card(ui, "Post library", "Block numbers, units, axis signs and file name. Load a .CFF / .CF1 library or edit the values.", |ui| {
                let m = &mut self.cfg.machines[k];
                file_row(ui, "Library file", &mut m.post_lib, ("Post library", &["CFF", "cff", "CF1", "cf1", "CF2", "cf2"]), &start);
                let editing_active = self.cfg.active_machine == k;
                if !editing_active {
                    ui.label(RichText::new("Use this machine to edit its values below.").size(11.5).color(th().text_dim));
                    return;
                }
                let p = &mut self.post;
                ui.add_space(4.0);
                row(ui, "Block prefix", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut p.prefix).desired_width(60.0));
                });
                row(ui, "First block / step", |ui| {
                    ui.add(egui::DragValue::new(&mut p.first).range(0..=99999)).accessible_name("First block number");
                    ui.add(egui::DragValue::new(&mut p.step).range(1..=1000)).accessible_name("Block number step");
                });
                row(ui, "Digits", |ui| {
                    ui.add(egui::DragValue::new(&mut p.block_digits).range(1..=9));
                    let mut keep = p.zero_suppress == 0;
                    if ui.checkbox(&mut keep, "keep leading zeros (N00010)").changed() {
                        p.zero_suppress = if keep { 0 } else { 1 };
                    }
                });
                row(ui, "Units", |ui| {
                    ui.radio_value(&mut p.units, 1.0, "mm");
                    ui.radio_value(&mut p.units, 25.4, "inch");
                });
                row(ui, "Axes", |ui| {
                    let mut fx = p.sign_x < 0.0;
                    let mut fy = p.sign_y < 0.0;
                    if ui.checkbox(&mut fx, "flip X").changed() {
                        p.sign_x = if fx { -1.0 } else { 1.0 };
                    }
                    if ui.checkbox(&mut fy, "flip Y").changed() {
                        p.sign_y = if fy { -1.0 } else { 1.0 };
                    }
                });
                row(ui, "Circles", |ui| {
                    ui.checkbox(&mut p.circles_one_move, "full circle as one G2/G3");
                });
                row(ui, "File extension", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut p.extension).desired_width(80.0));
                });
            });
        } else if output == Output::ByStar {
            ui.push_id(("post_parameters", k), |ui| self.settings_bystar(ui, k, &start));
        } else if output == Output::BlmSiemens {
            card(ui, "BLM / Siemens post", "The post's own settings files give the cut-off overruns, CORNER angle and arc tolerance.", |ui| {
                let m = &mut self.cfg.machines[k];
                file_row(ui, "Post settings (.PS1)", &mut m.blm_ps1, ("BLM post settings", &["PS1", "ps1"]), &start);
                file_row(ui, "Post library (.CF1)", &mut m.blm_cf1, ("BLM post library", &["CF1", "cf1"]), &start);
                let a = crate::blm::AdiParams::from_files(&m.blm_ps1, &m.blm_cf1);
                row(ui, "Values in use", |ui| {
                    ui.label(RichText::new(format!("overrun −{} / +{} mm · CORNER ≤ {}° · arcs within {} mm", a.trim_neg, a.trim_pos, a.corner_deg, a.arc_tol)).size(12.0));
                });
            });
        }
        ui.add_space(10.0);
        self.settings_cut_qualities(ui, k);
        ui.add_space(10.0);
        self.settings_quality_sizes(ui, k);
        ui.add_space(10.0);
        self.settings_cut_order(ui, k);
        ui.add_space(10.0);
        self.settings_program_preview(ui, k);
    }

    fn settings_program_preview(&mut self, ui: &mut egui::Ui, machine: usize) {
        let title = "Program preview";
        anchor(ui, title);
        design::section(ui, title, "", |ui| {
            if self.cfg.active_machine != machine {
                let m = self.cfg.machine();
                ui.label(design::secondary(format!("This job uses {}. You can inspect its program without changing machines.", m.name)));
                if ui.button("View active machine").clicked() {
                    self.setui.sel_machine = self.cfg.active_machine;
                    self.setui.jump = Some(title.into());
                }
                return;
            }
            let k = self.cur_sheet;
            let (Some(sheet), Some(plan)) = (self.result.sheets.get(k), self.plans.get(k)) else {
                ui.label(design::secondary("Nest a sheet to preview its program."));
                return;
            };
            if let Some(reason) = self.post.refusal() {
                design::message(ui, Tone::Warning, &reason);
                return;
            }
            // UX8: when unopened, keep room for the excerpt without generating
            // a whole set of files while editing a field at the top of the page.
            if ui.next_widget_position().y > ui.clip_rect().bottom() && self.program.package.is_none() && self.program.text.get().is_none() {
                ui.add_space(ui.text_style_height(&egui::TextStyle::Monospace) * PREVIEW_LINES as f32 + 124.0);
                return;
            }
            let name = self.cnc_name(k + 1);
            ui.horizontal_wrapped(|ui| {
                design::badge(ui, Tone::Info, &format!("Sheet {}", k + 1));
                ui.label(design::heading(ui, &name, 14.0));
                if let Some(p) = &self.program.package { design::badge(ui, Tone::Neutral, &design::count(p.files.len(), "file")); }
            });
            ui.label(design::secondary(format!("{}  ·  Preview only. No files are written.", self.cfg.machines[machine].name)));
            if self.blm.on {
                // Marks can change in the Library even without a refresh.
                let marks = self.remnant_marks_shown(ui.ctx(), k);
                let settings = self.blm_now();
                if self.program.package.as_ref().is_none_or(|p| p.settings != settings || p.marks != marks) {
                    let layout = self.result.formats.get(k).map(|f| f.layout_in(sheet)).unwrap_or_default();
                    let set = crate::blm::sheet_set(k + 1, &self.parts, sheet, &self.sheet_spec(k), plan, self.cut_list(), &marks, &layout, &settings, self.runs(k));
                    self.program.package = Some(PackagePreview::new(settings, marks, set));
                    ui.ctx().request_repaint();
                }
                if let Some(package) = &mut self.program.package { package.show(ui); }
            } else if let Some((tone, reason)) = self.program.notice() {
                design::message(ui, tone, reason);
            } else {
                Excerpt::new(name, self.program_text()).show(ui);
            }
        });
    }

    /// Settings → Posts (PO1–PO5): the posts machines use, with the machines
    /// that use each, then the others, each on or off.
    fn settings_posts(&mut self, ui: &mut egui::Ui) {
        use crate::engine::posts::{self, Post, POSTS};
        let t = th();
        ui.label(RichText::new("Each machine writes its programs with one of these. A machine can use a post that is on.").size(11.5).color(t.text_dim));
        ui.add_space(10.0);
        let version = crate::updates::VERSION;
        let new = |p: &Post| posts::is_new(p, version).then(|| format!("New in {}", p.since));
        let mut open_machine = None;
        let mut switch: Option<(&'static str, bool)> = None;
        let mut add: Option<Output> = None;
        let (used, free): (Vec<&'static Post>, Vec<&'static Post>) = POSTS.iter().partition(|p| !posts::users(&self.cfg, p).is_empty());
        let lost = posts::unknown(&self.cfg);
        if !used.is_empty() || !lost.is_empty() {
            group_label(ui, "IN USE");
            for p in used {
                let users = posts::users(&self.cfg, p);
                post_row(ui, p.name, new(p), |ui| used_by(ui, &self.cfg, &users, &mut open_machine), |_| {});
            }
            // PO5: saved by a newer version with a post this one doesn't have.
            for (key, users) in &lost {
                post_row(
                    ui,
                    &format!("\"{key}\""),
                    None,
                    |ui| {
                        chip(ui, "Not in this version", t.warn_bg, t.warn_fg);
                        used_by(ui, &self.cfg, users, &mut open_machine);
                    },
                    |_| {},
                );
            }
        }
        if !free.is_empty() {
            group_label(ui, "AVAILABLE");
            for p in free {
                let on = posts::is_on(&self.cfg, p);
                post_row(
                    ui,
                    p.name,
                    new(p),
                    |ui| {
                        if on {
                            chip(ui, "On", t.ok_bg, t.ok_fg);
                        } else {
                            chip(ui, "Off", t.hover, t.text_dim);
                        }
                        ui.label(RichText::new("No machine uses it").size(12.5).color(t.text_dim));
                    },
                    |ui| {
                        if on {
                            if ui.button("Turn off").clicked() {
                                switch = Some((p.id, false));
                            }
                            if ui.button("Add a machine").clicked() {
                                add = Some(p.output);
                            }
                        } else if ui.button("Turn on").clicked() {
                            switch = Some((p.id, true));
                        }
                    },
                );
            }
        }
        if let Some((id, on)) = switch {
            if let Err(e) = posts::set_on(&mut self.cfg, id, on) {
                self.setui.note = e;
            }
        }
        if let Some(o) = add {
            self.cfg.machines.push(Machine { name: format!("Machine {}", self.cfg.machines.len() + 1), output: o, ..Default::default() });
            open_machine = Some(self.cfg.machines.len() - 1);
        }
        if let Some(i) = open_machine {
            self.setui.sel_machine = i;
            self.setui.section = Section::Machines;
        }
    }

    /// Machine `k`'s cut qualities (CQ7): the shop's own name for each and a
    /// note on what it is for, over the machine file's names. What each
    /// gives for a sheet (speed, size bands) shows where qualities are
    /// picked (CQ8).
    fn settings_cut_qualities(&mut self, ui: &mut egui::Ui, k: usize) {
        let m = self.cfg.machines[k].clone();
        let key = format!("{}|{}|{}|{}", m.post_lib, m.blm_ps1, m.blm_cf1, self.cfg.lantek_dir);
        if self.setui.quality_file.as_ref().is_none_or(|c| c.0 != key) {
            let file = crate::ct1::MachineTech::for_machine(&crate::settings::Machine { qualities: Default::default(), ..m.clone() }, &self.cfg.lantek_dir);
            self.setui.quality_file = Some((key, file.qualities.as_ref().clone()));
        }
        let Some((_, file)) = self.setui.quality_file.clone() else { return };
        self.scroll_once(ui, |s| &mut s.show_qualities);
        let lc5 = m.output == Output::BlmSiemens;
        let sub = if lc5 {
            "Give each quality your shop uses a name and a short note. The program only sends the number, so this is how people and agents know what each one is for."
        } else {
            "Give each quality your shop uses a name and a short note, so people and agents know what each one is for."
        };
        // Every frame applies the settings (`apply_settings`), so a name or
        // note shows at once wherever a quality is picked.
        card(ui, "Cut qualities", sub, |ui| {
            let mq = &mut self.cfg.machines[k].qualities;
            let room = (ui.available_width() - 76.0).max(224.0);
            let name_w = (room * 0.36).clamp(106.0, 205.0);
            let note_w = (room - name_w).min(560.0);
            egui::Grid::new(("machine_qualities", k)).num_columns(3).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("");
                ui.label(RichText::new("Name").size(12.0).strong());
                ui.label(RichText::new("What it is for").size(12.0).strong());
                ui.end_row();
                for q in crate::nest::CutQuality::all() {
                    let i = q.number() - 1;
                    ui.horizontal(|ui| {
                        crate::techui::quality_dot(ui, &file, q);
                        ui.label(q.number().to_string());
                    });
                    let hint = match file.file_name(q) {
                        Some(n) => format!("{n} (machine file)"),
                        None if lc5 && q.number() == crate::blm::QUALITY_MARK => "e.g. Etching".to_string(),
                        None => format!("Quality {}", q.number()),
                    };
                    ui.add(egui::TextEdit::singleline(&mut mq.names[i])
                        .desired_width(name_w).min_size(egui::vec2(name_w, design::CONTROL))
                        .layouter(&mut design::wrap_input).char_limit(crate::qualities::MAX_NAME).hint_text(&hint))
                        .accessible_name(format!("Quality {} name", q.number()))
                        .on_hover_text(if mq.names[i].is_empty() { &hint } else { &mq.names[i] });
                    let note_hint = match q.number() {
                        n if n == crate::nest::CutQuality::FALLBACK.number() => "e.g. outsides and big holes (Auto's default)",
                        n if lc5 && n == crate::blm::QUALITY_MARK => "etchings are made at this one",
                        1 => "e.g. small holes that must be round",
                        _ => "",
                    };
                    let note = ui.add(egui::TextEdit::singleline(&mut mq.notes[i])
                        .desired_width(note_w).min_size(egui::vec2(note_w, design::CONTROL))
                        .layouter(&mut design::wrap_input).char_limit(crate::qualities::MAX_NOTE).hint_text(note_hint))
                        .accessible_name(format!("Quality {} purpose", q.number()));
                    if !mq.notes[i].is_empty() { note.on_hover_text(&mq.notes[i]); }
                    ui.end_row();
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Leave a name empty to keep the machine file's. Type <HIDE> to take a quality out of the lists.").size(11.5).color(th().text_dim));
        });
    }

    /// Machine `k`'s own "pick quality by size" rows (CQ9): for a material
    /// and thickness, contours up to a size are cut at a quality on Auto.
    /// The first row that fits wins; rows that fit a sheet replace the
    /// machine file's sizes for it.
    fn settings_quality_sizes(&mut self, ui: &mut egui::Ui, k: usize) {
        let unit = self.cfg.nesting.units;
        let names = self.setui.quality_file.as_ref().map(|f| f.1.clone()).unwrap_or_default().with_shop(&self.cfg.machines[k].qualities);
        let materials: Vec<String> = crate::engine::material::current().materials.iter().map(|m| m.name.clone()).collect();
        let sub = "Auto uses the first matching row. Size is the radius of a circle with the same area as the contour. If no row matches the sheet, the machine file or the default quality applies.";
        let fb = names.label(crate::nest::CutQuality::FALLBACK);
        self.scroll_once(ui, |s| &mut s.show_sizes);
        card(ui, "Pick quality by size", sub, |ui| {
            use crate::controls::{mark_button, Mark};
            use crate::engine::arrange::Dir;
            use crate::qualities::SizeRule;
            let rules = &mut self.cfg.machines[k].sizes;
            let count = rules.len();
            let mut remove = None;
            let mut swap = None;
            let actions = |ui: &mut egui::Ui, i: usize, swap: &mut Option<(usize, usize)>, remove: &mut Option<usize>| {
                if mark_button(ui, "Move row up", Mark::Arrow(Dir::Up), i > 0, 26.0)
                    .on_hover_text("Check this row earlier. The first match wins.").on_disabled_hover_text("This is already the first row.").clicked() {
                    *swap = Some((i, i - 1));
                }
                if mark_button(ui, "Move row down", Mark::Arrow(Dir::Down), i + 1 < count, 26.0)
                    .on_hover_text("Check this row later. The first match wins.").on_disabled_hover_text("This is already the last row.").clicked() {
                    *swap = Some((i, i + 1));
                }
                if design::danger(ui, "Remove row").on_hover_text(format!("Remove row {} from this machine's automatic quality rules.", i + 1)).clicked() {
                    *remove = Some(i);
                }
            };
            let material = |ui: &mut egui::Ui, r: &mut SizeRule, i, width| {
                let shown = if r.material.trim().is_empty() { "Any material" } else { &r.material }.to_owned();
                egui::ComboBox::from_id_salt(("size_material", k, i)).width(width).truncate().selected_text(&shown).show_choices(ui, |ui| {
                    ui.selectable_value(&mut r.material, String::new(), "Any material");
                    for m in &materials {
                        ui.selectable_value(&mut r.material, m.clone(), m);
                    }
                }).response.accessible_name(format!("Rule {} material", i + 1)).on_hover_text(shown);
            };
            let quality = |ui: &mut egui::Ui, r: &mut SizeRule, i, width| {
                egui::ComboBox::from_id_salt(("size_quality", k, i)).width(width).truncate()
                    .selected_text(crate::techui::quality_text(&names, r.quality)).show_choices(ui, |ui| {
                        for q in crate::techui::offered_qualities(&names) {
                            let resp = ui.selectable_value(&mut r.quality, q, crate::techui::quality_text(&names, q));
                            if let Some(note) = names.note(q).filter(|s| !s.is_empty()) { resp.on_hover_text(note); }
                        }
                    }).response.accessible_name(format!("Rule {} cut quality", i + 1)).on_hover_text(names.label(r.quality));
            };
            let limits = |ui: &mut egui::Ui, from: &mut f64, to: &mut f64, thickness: bool, compact: bool, i: usize| {
                let field = if thickness { "thickness" } else { "radius" };
                let max = if thickness { 999.0 } else { 99999.0 };
                let size = [if compact { 88.0 } else { 72.0 }, design::CONTROL];
                ui.add_sized(size, crate::units::len_drag(from, unit, 0.0, max))
                    .accessible_name(format!("Rule {} minimum {field}", i + 1))
                    .on_hover_text(if thickness { "Minimum sheet thickness" } else { "Minimum equivalent radius, included" });
                if compact { ui.label(design::secondary(if thickness { "to" } else { "up to" })); }
                ui.add_sized(size, crate::units::len_drag_word(to, unit, 0.0, max, "any", |v| v <= 0.0, 0.0))
                    .accessible_name(format!("Rule {} upper {field} limit", i + 1))
                    .on_hover_text(if thickness { "Maximum sheet thickness. Zero means any." } else { "Upper radius, excluded. Zero means any." });
            };
            if count == 0 {
                ui.label(design::secondary(format!("No rows. Auto uses {fb} unless the machine file picks by size.")));
            } else if ui.available_width() < 796.0 {
                // UX8: the limits, assigned quality and priority belong together.
                for (i, r) in rules.iter_mut().enumerate() {
                    ui.push_id(("quality_rule", k, i), |ui| {
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            ui.label(design::heading(ui, format!("Row {}", i + 1), 13.5));
                            actions(ui, i, &mut swap, &mut remove);
                        });
                        ui.columns(2, |cols| {
                            cols[0].label(design::caption(&cols[0], "Material"));
                            cols[1].label(design::caption(&cols[1], "Quality"));
                            let width = cols[0].available_width();
                            material(&mut cols[0], r, i, width);
                            quality(&mut cols[1], r, i, width);
                        });
                        egui::Grid::new("limits").num_columns(4).spacing([8.0, 4.0]).show(ui, |ui| {
                            ui.label(design::secondary("Thickness"));
                            limits(ui, &mut r.t_from, &mut r.t_to, true, true, i);
                            ui.end_row();
                            ui.label(design::secondary("Size"));
                            limits(ui, &mut r.r_from, &mut r.r_to, false, true, i);
                            ui.end_row();
                        });
                    });
                }
            } else {
                let quality_w = (ui.available_width() - 650.0).clamp(128.0, 210.0);
                egui::Grid::new(("quality_sizes", k)).num_columns(8).min_col_width(15.0).spacing([6.0, 4.0]).show(ui, |ui| {
                    grid_head(ui, ["", "Material", "Thickness from", "to", "Size from", "up to", "Quality", ""], |h| RichText::new(h).size(12.0).color(th().text_dim));
                    for (i, r) in rules.iter_mut().enumerate() {
                        ui.label(design::secondary((i + 1).to_string()));
                        material(ui, r, i, 120.0);
                        limits(ui, &mut r.t_from, &mut r.t_to, true, false, i);
                        limits(ui, &mut r.r_from, &mut r.r_to, false, false, i);
                        quality(ui, r, i, quality_w);
                        ui.horizontal(|ui| actions(ui, i, &mut swap, &mut remove));
                        ui.end_row();
                    }
                });
            }
            if let Some((a, b)) = swap { rules.swap(a, b); }
            if let Some(i) = remove { rules.remove(i); }
            // A row that can never be used (a renamed material, a range that
            // ends where it starts), or one an earlier row partly hides.
            let warn = |ui: &mut egui::Ui, s: String| {
                ui.add(egui::Label::new(RichText::new(format!("⚠ {s}")).size(11.5).color(th().warn_fg)).wrap());
            };
            for (i, r) in rules.iter().enumerate() {
                if let Some(why) = r.problem(&materials) {
                    warn(ui, format!("Row {}: {why}", i + 1));
                }
            }
            if let Some((a, b)) = crate::qualities::sizes_overlap(rules, &materials) {
                warn(ui, format!("Rows {} and {} overlap: where both fit, row {} is used.", a + 1, b + 1, a + 1));
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("+ Add row").on_hover_text("A new row: any material and thickness, holes up to 5 mm radius at quality 1. Change it to suit.").clicked() {
                    rules.push(crate::qualities::SizeRule::default());
                }
                ui.label(design::secondary("Any means no upper limit."));
            });
        });
    }

    /// Machine `k`'s sheet order and hole order (CO16, CO17): each value
    /// starts as its machine file's; a change is kept for this machine and
    /// wins over the file. Reset restores both groups together.
    fn settings_cut_order(&mut self, ui: &mut egui::Ui, k: usize) {
        use crate::ct1::{HoleMode, OrderChanges, SheetOrder};
        let m = self.cfg.machines[k].clone();
        let key = format!("{}|{}|{}|{}", m.post_lib, m.blm_ps1, m.blm_cf1, self.cfg.lantek_dir);
        if self.setui.order_file.as_ref().is_none_or(|c| c.0 != key) {
            let t = crate::ct1::MachineTech::for_machine(&m, &self.cfg.lantek_dir);
            let name = t.source.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
            self.setui.order_file = Some((key, t.file_order(), t.file_says_top(), name));
        }
        let Some((_, file, says_top, file_name)) = self.setui.order_file.clone() else { return };
        let unit = self.cfg.nesting.units;
        let mut now = m.order.apply(file);
        let (mut edited, mut reset) = (false, false);
        let from = match &file_name {
            Some(n) => format!("Defaults come from {n}. Changes override that file for this machine."),
            None => "No machine file found. Changes override the built-in defaults for this machine.".to_string(),
        };
        self.scroll_once(ui, |s| &mut s.show_order);
        card(ui, "Cut order", &from, |ui| {
            // The sheet's order (CZ1–CZ6, CO31).
            let f = &file.sheet;
            design::form_columns(ui, &mut now.sheet, [472.0, 230.0], |ui, s| {
                row(ui, "Sheet order", |ui| {
                    edited |= ui.radio_value(&mut s.as_placed, true, "Sheet list").on_hover_text("Use the order created by nesting, opening or placing parts").changed();
                    edited |= ui.radio_value(&mut s.as_placed, false, "By zone").on_hover_text("Follow rows or columns from a start corner").changed();
                    changed_tag(ui, s.as_placed != f.as_placed, if f.as_placed { "Sheet list" } else { "By zone" });
                });
                let by_zones = !s.as_placed;
                ui.add_enabled_ui(by_zones, |ui| {
                    row(ui, "Start corner", |ui| {
                        egui::ComboBox::from_id_salt("sheet_start_corner").width(150.0).selected_text(cap(s.corner_label())).show_choices(ui, |ui| {
                            for (l, b) in [(true, true), (false, true), (true, false), (false, false)] {
                                let o = SheetOrder { start_left: l, start_bottom: b, ..*s };
                                if ui.selectable_label(s.start_left == l && s.start_bottom == b, cap(o.corner_label())).clicked() {
                                    (s.start_left, s.start_bottom) = (l, b);
                                    edited = true;
                                }
                            }
                        })
                        .response
                        .accessible_name("Sheet start corner").on_hover_text("The corner of the sheet the first zone is in");
                        changed_tag(ui, (s.start_left, s.start_bottom) != (f.start_left, f.start_bottom), &cap(f.corner_label()));
                    });
                    if says_top && s.start_bottom {
                        ui.label(design::secondary("The file specifies a top start. This machine starts at the bottom unless you choose an upper corner."));
                    }
                    row(ui, "Direction", |ui| {
                        edited |= ui.radio_value(&mut s.horizontal, false, "Columns").on_hover_text("Up or down the sheet, then the next column").changed();
                        edited |= ui.radio_value(&mut s.horizontal, true, "Rows").on_hover_text("Across the sheet, then the next row").changed();
                        changed_tag(ui, s.horizontal != f.horizontal, if f.horizontal { "Rows" } else { "Columns" });
                    });
                    row(ui, "Zig-zag", |ui| {
                        edited |= ui.checkbox(&mut s.zigzag, "Reverse every other pass").changed();
                        changed_tag(ui, s.zigzag != f.zigzag, if f.zigzag { "on" } else { "off" });
                    });
                    row(ui, "Cutting zones", |ui| {
                        let max = crate::ct1::MAX_ZONES;
                        edited |= ui.add(egui::DragValue::new(&mut s.zones_x).range(0..=max).clamp_existing_to_range(false)).accessible_name("Zones across the sheet").on_hover_text("Zones across the sheet (0 or 1 = one)").changed();
                        ui.label("across  ×");
                        edited |= ui.add(egui::DragValue::new(&mut s.zones_y).range(0..=max).clamp_existing_to_range(false)).accessible_name("Zones up the sheet").on_hover_text("Zones up the sheet (0 or 1 = one)").changed();
                        ui.label("up");
                        changed_tag(ui, (s.zones_x, s.zones_y) != (f.zones_x, f.zones_y), &format!("{} across × {} up", f.zones_x, f.zones_y));
                    });
                });
            }, |ui, s| crate::orderpick::sheet_example(ui, s));
            ui.label(design::secondary("Parts inside a hole are cut before the hole, in either order."));
        });
        // The part's automatic hole order (CO14, CO15, CO20).
        ui.add_space(10.0);
        card(ui, "Hole order", "Applies to holes without a manual order. Choose By direction to set the start corner and direction.", |ui| {
            let f = &file.holes;
            design::form_columns(ui, &mut now.holes, [472.0, 230.0], |ui, h| {
                let mode_text = |m: HoleMode| match m {
                    HoleMode::None => "None",
                    HoleMode::Proximity => "By proximity",
                    HoleMode::Direction => "By direction",
                    HoleMode::MinimumHeat => "Minimum heat",
                };
                row(ui, "Order mode", |ui| {
                    egui::ComboBox::from_id_salt("hole_order_mode").width(150.0).selected_text(mode_text(h.mode)).show_choices(ui, |ui| {
                        let mut modes = vec![
                            (HoleMode::None, "The part's own contour order, as drawn"),
                            (HoleMode::Proximity, "The nearest hole next, from where the head is"),
                            (HoleMode::Direction, "In rows or columns from a start corner, every other one back"),
                        ];
                        // Offered while in use or set by the machine file (MAC-62), so
                        // choosing another mode can be taken back here.
                        if h.mode == HoleMode::MinimumHeat || f.mode == HoleMode::MinimumHeat {
                            modes.push((HoleMode::MinimumHeat, "Not built yet: the part's own contour order"));
                        }
                        for (md, tip) in modes {
                            edited |= ui.selectable_value(&mut h.mode, md, mode_text(md)).on_hover_text(tip).changed();
                        }
                    });
                    changed_tag(ui, h.mode != f.mode, mode_text(f.mode));
                });
                let corners = ["Nearest the head", "Lower left", "Lower right", "Upper right", "Upper left"];
                let corner = |c: u8| corners.get(c as usize).copied().unwrap_or(corners[0]);
                ui.add_enabled_ui(h.mode == HoleMode::Direction, |ui| {
                    row(ui, "Start corner", |ui| {
                        edited |= pick_list(ui, "hole_start_corner", Some(150.0), corner(h.corner), &mut h.corner, 0..=4u8, |&c| corner(c)).accessible_name("Hole start corner").on_hover_text("Start from this corner of each part when ordering holes by direction").changed();
                        changed_tag(ui, h.corner != f.corner, corner(f.corner));
                    });
                    row(ui, "Direction", |ui| {
                        edited |= ui.radio_value(&mut h.columns, false, "Rows").changed();
                        edited |= ui.radio_value(&mut h.columns, true, "Columns").changed();
                        changed_tag(ui, h.columns != f.columns, if f.columns { "Columns" } else { "Rows" });
                    });
                    row(ui, "Alignment tolerance", |ui| {
                        edited |= crate::units::drag_len(ui, &mut h.ortho_tol, unit, 100.0).accessible_name("Hole row tolerance").on_hover_text("Holes whose edges are this close are in one row or column (orthogonality tolerance)").changed();
                        changed_tag(ui, (h.ortho_tol - f.ortho_tol).abs() > 1e-6, &unit.show(f.ortho_tol));
                    });
                });
                row(ui, "Small holes first", |ui| {
                    edited |= ui.checkbox(&mut h.small_first, "Before a nearby big hole").on_hover_text("Cut small holes beside a big hole before cutting that big hole.").changed();
                    changed_tag(ui, h.small_first != f.small_first, if f.small_first { "on" } else { "off" });
                });
                ui.add_enabled_ui(h.small_first, |ui| {
                    row(ui, "Big hole minimum", |ui| {
                        edited |= crate::units::drag_len(ui, &mut h.big_length, unit, 10_000.0).accessible_name("Minimum length of a big hole").on_hover_text("A hole this long along X is big (0 = every hole)").changed();
                        ui.label("long, or");
                        edited |= crate::units::drag_len(ui, &mut h.big_width, unit, 10_000.0).accessible_name("Minimum width of a big hole").on_hover_text("A hole this wide along Y is big (0 = every hole)").changed();
                        ui.label("wide");
                        let ch = (h.big_length - f.big_length).abs() > 1e-6 || (h.big_width - f.big_width).abs() > 1e-6;
                        changed_tag(ui, ch, &format!("{} long, or {} wide", unit.show(f.big_length), unit.show(f.big_width)));
                    });
                    row(ui, "Nearby within", |ui| {
                        edited |= crate::units::drag_len(ui, &mut h.big_offset, unit, 1_000.0).accessible_name("Nearby hole distance").on_hover_text("A small hole this close to a big hole's box is cut before it").changed();
                        changed_tag(ui, (h.big_offset - f.big_offset).abs() > 1e-6, &unit.show(f.big_offset));
                    });
                });
            }, |ui, h| crate::orderpick::hole_example(ui, h, unit));
            design::actions(ui, |ui| {
                reset = ui.add_enabled(!m.order.is_empty(), egui::Button::new("Reset cut order"))
                    .on_disabled_hover_text("This machine already uses its default sheet and hole order.")
                    .on_hover_text("Remove all sheet and hole order overrides on this machine.").clicked();
                let source = if file_name.is_some() { "the machine file" } else { "built-in defaults" };
                let note = if m.order.is_empty() {
                    format!("Sheet and hole order follow {source}.")
                } else {
                    format!("Reset restores both sheet and hole order from {source}.")
                };
                ui.label(design::secondary(note));
            });
        });
        // A value set back to the file's follows the file again (CO16, CO17).
        if reset {
            self.cfg.machines[k].order = OrderChanges::default();
        } else if edited {
            self.cfg.machines[k].order = OrderChanges::between(&file, &now);
        }
    }

    /// Where this PC's material list lives (MA14), and its settings folder.
    pub(crate) fn material_home(&self) -> (crate::materials::Home, std::path::PathBuf) {
        let pc_dir = crate::settings::AppSettings::file().parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        (crate::materials::Home::of(&self.library_dir(), &pc_dir), pc_dir)
    }

    /// The jobs open in this window, as what uses a material counts them
    /// (MA20, JOB-88).
    fn open_material_jobs(&mut self) -> Vec<crate::materials::Open> {
        self.store_job();
        // MA35: with the name each was read with and whether the list has
        // it, so an unknown one is found again against the list as stored.
        self.jobs.iter().map(|j| crate::materials::Open::new(&j.name, j.spec.material, &crate::engine::material::read_name(j.spec.material, &j.material_names), &j.tube_parts, j.lib_id)).collect()
    }

    /// Settings → Materials: the material list (MA21). The page edits a copy
    /// of the list (`Draft`); Save materials stores every change together
    /// under the Library's write lock, Undo changes throws them away.
    /// The Materials page before it is drawn: its draft (the list as
    /// stored, read again when nothing is typed and another PC or an agent
    /// changed it), and whether the list can be changed now (MA14, MA21),
    /// looked at again when the page is opened, when the Library was looked
    /// at again or changed, and after a refused save. Unsaved changes stay.
    pub fn materials_page_ready(&mut self) {
        let list = crate::engine::material::current();
        match self.setui.mat_draft.as_mut() {
            Some(d) => d.follow(&list),
            None => {
                self.setui.mat_draft = Some(crate::engine::materialedit::Draft::of(&list));
                self.setui.mat_recheck = true;
            }
        }
        if std::mem::take(&mut self.setui.mat_recheck) {
            self.setui.mat_locked = crate::materials::can_change(&self.material_home().0).err();
        }
    }

    /// The window's automatic look at the Library found it gone (`Some`,
    /// why) or back (`None`): the Materials page follows at once, without
    /// looking at the Library again itself; what was typed stays (MA14,
    /// MA21). A PC with no Library keeps its own list and can always edit.
    pub(crate) fn materials_reach(&mut self, unreachable: Option<&str>) {
        if let crate::materials::Home::Library(_) = self.material_home().0 {
            self.setui.mat_locked = unreachable.map(crate::materials::cant_change);
        }
    }

    fn settings_materials(&mut self, ui: &mut egui::Ui) {
        use crate::engine::catalogue;
        use crate::engine::materialedit::Field;
        let t = th();
        let (home, _) = self.material_home();
        self.materials_page_ready();
        if self.setui.mat_add == 0 {
            self.setui.mat_add = 100;
        }
        ui.label(design::secondary("Each grade has its own settings. Save materials applies the changes to the whole list."));
        ui.add_space(8.0);

        enum Act {
            TryAgain,
            Delete(usize),
            Keep(usize),
            Save,
            Undo,
            Reset,
        }
        let mut act = None;
        // MA14: while the Library can't be reached, the page says why and
        // nothing on it can be changed.
        let can = self.setui.mat_locked.is_none();
        if let Some(why) = &self.setui.mat_locked {
            egui::Frame::new().fill(t.warn_bg).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(why).color(t.warn_fg));
                    if page_button(ui, "Materials", "Try again", true).clicked() {
                        act = Some(Act::TryAgain);
                    }
                });
            });
            ui.add_space(8.0);
        }

        let su = &mut self.setui;
        let d = su.mat_draft.as_mut().unwrap();
        let where_ = match home {
            crate::materials::Home::Library(_) => "The Library's list",
            crate::materials::Home::Pc(_) => "This PC's own list (it has no Library)",
        };
        let mut reveal = false;
        let count = d.rows.iter().filter(|r| !r.delete).count();
        let mut focused_list = None;
        card(ui, "Material list", &format!("{where_} · {}. Select a row to edit its properties.", design::count(count, "grade")), |ui| {
            ui.add_enabled_ui(can, |ui| {
                let combo_width = (ui.available_width() - 248.0).clamp(146.0, 230.0);
                ui.horizontal_wrapped(|ui| {
                    crate::matpick::standard(ui, "mat_add_standard", &mut su.mat_add, combo_width);
                    if page_button(ui, "Materials", "Add from standard", true).on_hover_text("A new material based on the standard picked: named as it, its weight, machine table key and codes in programs the standard's until you type its own.").clicked() {
                        if let Ok(k) = d.add_from_standard(su.mat_add) {
                            su.mat_sel = Some(k);
                            reveal = true;
                        }
                    }
                    ui.add_space(8.0);
                    if page_button(ui, "Materials", "Add blank", true).on_hover_text("A new material with no name yet, on standard 0010 until you pick another.").clicked() {
                        su.mat_sel = Some(d.add_blank());
                        reveal = true;
                    }
                });
            });
            if reveal { su.materials_filter.clear(); }
            ui.separator();
            let enter = design::search(ui, &mut su.materials_filter, "Material, alias or standard", 306.0);
            let filter = su.materials_filter.trim().to_lowercase();
            let rows = d.rows.iter().enumerate().filter(|(_, r)| matches_material(r, &filter)).collect::<Vec<_>>();
            if rows.is_empty() {
                design::message(ui, Tone::Info, "No materials match. Clear the filter to see all grades.");
                return;
            }
            // Bound the picker so a long catalogue cannot bury the editor.
            let max_h = (ui.ctx().content_rect().height() * 0.30).clamp(152.0, 290.0);
            let mut focus_list = false;
            let out = egui::ScrollArea::vertical().id_salt(("material_rows", !filter.is_empty())).max_height(max_h).animated(false)
                .auto_shrink([false, true]).show(ui, |ui| {
                for (index, &(k, r)) in rows.iter().enumerate() {
                    let state = if r.delete { " · Will be deleted" } else if r.is_new() { " · New" } else if r.changed() { " · Changed" } else { "" };
                    let name = format!("{}{state}", r.label());
                    let standard = catalogue::label(r.m.standard);
                    let mut detail = catalogue::kind_name(r.m.standard).to_owned();
                    let aliases = r.other_names.trim();
                    if !aliases.is_empty() { detail.push_str(&format!("  ·  {aliases}")); }
                    let item = design::record(ui, &name, &detail, &standard, None, su.mat_sel == Some(k));
                    focus_list |= design::reveal_nested_row(ui, &item);
                    if item.clicked() || (enter && index == 0) {
                        su.mat_sel = Some(k);
                        reveal = true;
                    }
                }
            });
            if focus_list { focused_list = Some(out.inner_rect); }
            crate::ui_parts::fade_if_more(ui, &out);
        });
        // The card's horizontal scroll area consumes both scroll axes.
        // Reveal the list on the page after leaving that area.
        if let Some(rect) = focused_list {
            ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
        }

        // The material picked, every value editable; a blank one shows its
        // standard's, greyed (MA16).
        if let Some(k) = su.mat_sel.filter(|&k| k < d.rows.len()) {
            ui.add_space(10.0);
            if reveal { ui.scroll_to_cursor(Some(egui::Align::TOP)); }
            let r = &mut d.rows[k];
            let title = if r.is_new() { format!("{} (new)", r.label()) } else { format!("{} (material {})", r.label(), r.m.id) };
            card(ui, &title, "A blank field takes the standard's value, shown grey. Type a value to give the material its own; clear it to go back to the standard's.", |ui| {
                if r.delete {
                    design::message(ui, Tone::Warning, "Saving will remove this material. Choose Keep to cancel its deletion.");
                } else if r.changed() {
                    design::badge(ui, Tone::Info, if r.is_new() { "New · Unsaved" } else { "Unsaved changes" });
                }
                ui.add_enabled_ui(can && !r.delete, |ui| {
                    row(ui, "Name", |ui| {
                        ui.add(egui::TextEdit::singleline(&mut r.m.name).desired_width(260.0).hint_text("Required")).accessible_name("Material name");
                    });
                    row(ui, "Standard", |ui| {
                        crate::matpick::standard(ui, ("mat_standard", r.key), &mut r.m.standard, 260.0);
                        ui.label(RichText::new(catalogue::kind_name(r.m.standard)).color(t.text_dim));
                    });
                    let field = |ui: &mut egui::Ui, r: &mut crate::engine::materialedit::Row, label: &str, f: Field, w: f32, unit: &str| {
                        // Blank: the standard's value, grey; an empty value of
                        // its own: what is really used (MA15, MA21).
                        let hint = r.hint(f);
                        let mut typed = r.text(f).to_string();
                        row(ui, label, |ui| {
                            if ui.add(egui::TextEdit::singleline(&mut typed).desired_width(w).hint_text(if hint.is_empty() { "empty".to_string() } else { hint })).accessible_name(label).changed() {
                                r.set(f, &typed);
                            }
                            if !unit.is_empty() {
                                ui.label(RichText::new(unit).color(t.text_dim));
                            }
                            if r.is_own(f) && page_button(ui, "Materials", "Use standard", true).on_hover_text(format!("Use the standard's value: {}", r.standard_value(f))).clicked() {
                                r.use_standard(f);
                            }
                        });
                    };
                    field(ui, r, "Weight per volume", Field::Density, 80.0, "g/cm³");
                    field(ui, r, "Name in programs", Field::ProgramName, 180.0, "");
                    field(ui, r, "Code in programs", Field::ProgramCode, 80.0, "");
                    field(ui, r, "Machine table key", Field::MachineRef, 120.0, "catalogue number, or the name the machine file uses");
                    row(ui, "Also called", |ui| {
                        ui.add(egui::TextEdit::singleline(&mut r.other_names).desired_width(400.0).hint_text("Grades, norms or shop names, separated by commas")).accessible_name("Material aliases");
                    });
                });
                ui.add_space(4.0);
                ui.add_enabled_ui(can, |ui| {
                    if r.delete {
                        if page_button(ui, "Materials", "Keep", true).on_hover_text("Keep this material: it isn't deleted when you save.").clicked() {
                            act = Some(Act::Keep(k));
                        }
                    } else if page_button(ui, "Materials", "Delete", true).on_hover_text("Delete this material when you save. Refused for the first three materials and while a job, library part or stock sheet uses it.").clicked() {
                        act = Some(Act::Delete(k));
                    }
                });
            });
        }

        ui.add_space(10.0);
        anchor(ui, "Review materials");
        design::inset(ui, "Review materials", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(design::secondary("Look up a saved name"));
                ui.add(egui::TextEdit::singleline(&mut su.mat_probe).desired_width(160.0).hint_text("e.g. S355")).accessible_name("Test a material name");
                if !su.mat_probe.trim().is_empty() {
                    let txt = match crate::engine::material::find(&su.mat_probe) {
                        Some(k) => format!("→ {}", crate::engine::material::name_or(k, "?")),
                        None => "→ not a known material".into(),
                    };
                    ui.label(RichText::new(txt).size(11.5));
                }
            });
            ui.add_space(6.0);
            let changed = d.changed();
            if changed {
                let count = d.rows.iter().filter(|r| r.changed()).count();
                design::badge(ui, Tone::Warning, &format!("{} with unsaved changes", design::count(count, "grade")));
            }
            design::actions(ui, |ui| {
                if design::primary(ui, "Save materials", can && changed)
                    .on_hover_text("Keep all changes to the shared material list. Duplicate names prevent the save.")
                    .on_disabled_hover_text(if can { "Change a material to enable saving." } else { "Restore access to the Library to save changes." }).clicked()
                {
                    act = Some(Act::Save);
                }
                if page_button(ui, "Materials", "Undo changes", changed).on_hover_text("Throws away the changes not saved yet.").clicked() {
                    act = Some(Act::Undo);
                }
                if page_button(ui, "Materials", "Reset to defaults", can).on_hover_text("Puts the first three materials' names and codes in programs, machine table keys and other names back as a new install has them. Save materials keeps it.").clicked() {
                    act = Some(Act::Reset);
                }
            });
            if let Some((ok, note)) = &su.mat_note {
                ui.add_space(4.0);
                design::message(ui, if *ok { Tone::Good } else { Tone::Warning }, note);
            }
        });

        match act {
            Some(Act::TryAgain) => {
                // LB18: asked again now.
                crate::library::look_again(&self.library_dir());
                self.reload_materials(false);
                self.setui.mat_locked = crate::materials::can_change(&home).err();
            }
            Some(Act::Delete(k)) => {
                let open = self.open_material_jobs();
                let lib = crate::library::Library::at(&self.library_dir(), &self.who, &self.clock);
                let list = crate::engine::material::current();
                if let Some(d) = self.setui.mat_draft.as_mut() {
                    let r = d.delete(k, |id| crate::engine::materialedit::check_delete(&list, id, |id| crate::materials::uses(&lib, id, &open)));
                    if d.rows.len() <= k {
                        self.setui.mat_sel = None;
                    }
                    self.setui.mat_note = r.err().map(|e| (false, e));
                }
            }
            Some(Act::Keep(k)) => {
                if let Some(d) = self.setui.mat_draft.as_mut() {
                    d.keep(k);
                }
            }
            Some(Act::Save) => self.save_materials(),
            Some(Act::Undo) => {
                self.setui.mat_draft = None;
                self.setui.mat_sel = None;
                self.setui.mat_note = None;
            }
            Some(Act::Reset) => {
                let defaults = crate::engine::material::List::seed(&crate::settings::AppSettings::default());
                if let Some(d) = self.setui.mat_draft.as_mut() {
                    d.reset_first_three(&defaults);
                }
            }
            None => {}
        }
    }

    /// Save materials: every change of the page together, under the write
    /// lock of the list (MA14, MA21); refused (and kept for another try)
    /// when a name is taken, a material is used, or the Library can't be
    /// reached, with nothing stored.
    pub(crate) fn save_materials(&mut self) {
        let Some(d) = self.setui.mat_draft.clone() else { return };
        let (home, pc_dir) = self.material_home();
        let open = self.open_material_jobs();
        let lib = crate::library::Library::at(&self.library_dir(), &self.who, &self.clock);
        let r = d.changes().and_then(|c| crate::materials::apply(&home, &pc_dir, &self.cfg, || lib.saved(), &lib, &c, &open));
        match r {
            Ok((_, l)) => {
                // MA34: the open jobs follow the list as stored.
                self.install_materials(|| {
                    crate::engine::material::install(l);
                    None
                });
                self.setui.mat_draft = None;
                self.setui.mat_sel = None;
                self.setui.mat_note = Some((true, "Materials saved.".into()));
                self.refresh();
            }
            Err(e) => {
                self.setui.mat_note = Some((false, e));
                self.setui.mat_locked = crate::materials::can_change(&home).err();
            }
        }
    }

    pub(crate) fn settings_folders(&mut self, ui: &mut egui::Ui) {
        // Looked for once, as the lists do; Try again looks again (LB11).
        if !self.libui.loaded {
            self.lib_refresh();
        }
        card(ui, "Export folder", "Where Export CNC writes programs (a sub-folder per job). Empty = Documents\\Sheet Nesting.", |ui| {
            row(ui, "Folder", |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.cfg.export_dir).layouter(&mut design::wrap_input).desired_width(path_width(ui)).hint_text("Documents\\Sheet Nesting")).accessible_name("Export folder");
                browse_clear(ui, &mut self.cfg.export_dir, None, "", "", "");
            });
        });
        ui.add_space(10.0);
        card(ui, "Library folder", "This app's own product and job database. Put it on a shared drive and everyone in the shop sees the same products and jobs. Empty = Documents\\Sheet Nesting\\Library.", |ui| {
            row(ui, "Folder", |ui| {
                // Typed: it's another folder once the typing is done, never
                // while half a name is in the box (LB12).
                let mut text = self.lib_dir_edit.clone().unwrap_or_else(|| self.cfg.library_dir.clone());
                let r = ui.add(egui::TextEdit::singleline(&mut text).layouter(&mut design::wrap_input).desired_width(path_width(ui)).hint_text("Documents\\Sheet Nesting\\Library")).accessible_name("Library folder");
                if r.has_focus() || r.changed() {
                    self.lib_dir_edit = Some(text);
                }
                if r.lost_focus() {
                    if let Some(t) = self.lib_dir_edit.take() {
                        self.pick_library_folder(t);
                    }
                }
                if ui.button("Browse…").clicked() {
                    if let Some(d) = rfd::FileDialog::new().pick_folder() {
                        self.pick_library_folder(d.display().to_string());
                    }
                }
                if !self.cfg.library_dir.is_empty() && ui.button("Reset").on_hover_text("Back to Documents\\Sheet Nesting\\Library on this PC").clicked() {
                    self.pick_library_folder(String::new());
                }
            });
            // The Library can't be reached or isn't there (LB11, LB12).
            if let Some(e) = self.libui.error.clone() {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("⚠ {e}")).size(11.5).color(th().warn_fg));
                ui.horizontal(|ui| {
                    if ui.small_button("Try again").clicked() {
                        self.lib_retry();
                    }
                    // Asked first, as for any folder that holds no Library.
                    if ui.small_button("Make a new Library here…").on_hover_text("Only for a new Library: the shop's own may just be out of reach").clicked() {
                        self.lib_new_ask = Some(self.cfg.library_dir.clone());
                    }
                });
            }
        });
        ui.add_space(10.0);
        // JX8, JX9: one setting, off on a new install; ticking it starts the
        // period at 1 minute; whole minutes, 1 to 1440. LB14: while it's on,
        // a quick look every few seconds shows other PCs' saves.
        card(ui, "Auto-refresh", "Show what other PCs save to the Library without pressing Refresh: the Job Explorer, the Library window, Add product, the sheet stock, and open jobs someone else saved. Off on a new install. Each PC sets its own.", |ui| {
            let mut on = self.cfg.refresh_minutes > 0;
            row(ui, "Auto-refresh", |ui| {
                if ui.checkbox(&mut on, "Update the lists and open jobs by themselves").changed() {
                    self.cfg.refresh_minutes = if on { 1 } else { 0 };
                }
            });
            row(ui, "Full reload every", |ui| {
                let mut m = self.cfg.refresh_minutes.max(1);
                let r = ui.add_enabled(on, egui::DragValue::new(&mut m).range(1..=crate::engine::refresh::PERIOD_MAX).speed(1.0).suffix(" min")).accessible_name("Full reload interval");
                if on && r.changed() {
                    self.cfg.refresh_minutes = crate::engine::refresh::period(m as i64);
                }
                ui.label(RichText::new("whole minutes, 1 to 1440").size(11.5).color(th().text_dim));
            });
            ui.label(
                RichText::new(format!(
                    "While it's on, the program also looks every {} seconds whether another PC saved something, and at once when this window comes back to the front; the period reads everything again.",
                    crate::engine::refresh::QUICK_S
                ))
                .size(11.5)
                .color(th().text_dim),
            );
        });
        ui.add_space(10.0);
        card(ui, "Lantek Expert install (optional)", "Only used to import its database connection, machines and post files.", |ui| {
            row(ui, "Folder", |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.cfg.lantek_dir).layouter(&mut design::wrap_input).desired_width((ui.available_width() - 95.0).clamp(150.0, 480.0)).hint_text("not used")).accessible_name("Expert installation folder");
                if ui.button("Import…").clicked() {
                    self.import_lantek_ui();
                }
            });
        });
    }
}

#[cfg(test)]
mod settings_ui_tests {
    use super::*;

    #[test]
    fn removing_a_profile_requires_a_current_selection_and_escape_cancels() {
        let mut a = App::new(Some("demo.png".into()));
        a.cfg.machines = ["Laser 01", "Laser 02"].map(|name| Machine { name: name.into(), ..Default::default() }).to_vec();
        a.cfg.active_machine = 0;
        let ctx = egui::Context::default();
        for frame in 0..4 {
            let mut input = egui::RawInput::default();
            if frame == 3 {
                input.events.push(egui::Event::Key { key: egui::Key::Escape, physical_key: None,
                    pressed: true, repeat: false, modifiers: egui::Modifiers::NONE });
            }
            let mut out = ctx.run_pass(input, |ctx| {
                assert!(!a.confirm_config_removal(ctx, Section::Machines, 0, frame == 0));
            });
            out.textures_delta.clear();
            if frame == 2 {
                let text = crate::ui_parts::shown_text(&out);
                assert!(text.contains("Laser 01") && text.contains("Laser 02") && text.contains("Cancel"), "{text}");
                assert!(a.setui.removal.is_some());
            }
        }
        assert!(a.setui.removal.is_none() && a.cfg.machines.len() == 2);
        a.setui.removal = Some((Section::Machines, 0, "Laser 01".into()));
        a.cfg.machines.swap(0, 1);
        assert!(!a.confirm_config_removal(&ctx, Section::Machines, 0, false));
        assert!(a.setui.removal.is_none());
        a.cfg.machines.truncate(1);
        assert!(!a.confirm_config_removal(&ctx, Section::Machines, 0, true));
    }

    /// MA20: Settings → Materials counts the open jobs' tube parts too.
    #[test]
    fn the_materials_page_sees_an_open_jobs_tube_material() {
        let dir = crate::libui::libui_tests::new_library("materials_tube");
        let mut a = crate::libui::libui_tests::window(&dir, "demo", "DEMO-PC", &crate::shared::Clock::pc());
        a.jobs.truncate(1);
        a.job_name = "DEMO-11".into();
        let section = crate::engine::tube::Section::new(crate::engine::tube::Shape::Square, 50.0, None, 3.0, None).unwrap();
        a.add_tube_part(crate::engine::tube::TubePart::new("DEMO-TUBE-1", 2, "", section, 600.0, 1).unwrap()).unwrap();
        assert_ne!(a.spec.material, 2);
        let open = a.open_material_jobs();
        let lib = crate::library::Library::at(&a.library_dir(), &a.who, &a.clock);
        assert_eq!(crate::materials::uses(&lib, 2, &open).unwrap().open, ["DEMO-11"]);
    }

    #[test]
    fn settings_preview_preserves_file_order_empty_rows_and_xml() {
        let set = crate::blm::BlmSet {
            nest: "DEMO".into(),
            spf: vec![("A.SPF".into(), "A\r\n\r\nB\r\n".into()), ("B.SPF".into(), "ROW\r\n".repeat(19))],
            xml: "<Example/>".into(), warning: Some("Example".into()),
        };
        let p = PackagePreview::new(crate::blm::BlmSettings::for_machine("Demo"), vec![], set);
        assert_eq!(p.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["A.SPF", "B.SPF", "DEMO.XML"]);
        assert_eq!(p.files[0].text, "A\n\nB");
        assert!(!p.files[0].more);
        assert_eq!(p.files[1].text.lines().count(), 18);
        assert!(p.files[1].more);
        assert_eq!(p.files[2].text, "<Example/>");
        assert_eq!(p.warning.as_deref(), Some("Example"));
        assert_eq!(Excerpt::new(String::new(), "").lines, 0);
        assert!(!Excerpt::new(String::new(), &"ROW\n".repeat(18)).more);
    }

    #[test]
    fn file_name_preview_uses_the_importer_for_blank_skipped_and_invalid_fields() {
        assert_eq!(name_example("", "A-", "-L").unwrap(), "Example   PLATE7.dxf  →  A-PLATE7-L");
        assert_eq!(name_example("*-[Reference]_[Quantity]_[Material]", "", "-R").unwrap(), "Example   JOB88-PLATE7_12_S235.dxf  →  PLATE7-R × 12");
        assert_eq!(name_example("[Quantity]_[Thickness]", "", "").unwrap(), "Example   12_3.dxf  →  12_3 × 12");
        assert!(name_example("[Reference][Quantity]", "", "").is_err());
    }

    #[test]
    fn material_search_includes_draft_names_aliases_and_standards() {
        let mut d = crate::engine::materialedit::Draft::of(&crate::engine::material::current());
        let k = d.add_blank();
        let r = &mut d.rows[k];
        r.m.name = "Demo Plate".into();
        r.other_names = "P-01, Sample".into();
        assert!(matches_material(r, "demo plate"));
        assert!(matches_material(r, "sample"));
        assert!(matches_material(r, &crate::engine::catalogue::label(r.m.standard).to_lowercase()));
        assert!(!matches_material(r, "p-99"));
    }

    #[test]
    fn post_switch_search_understands_codes_and_shop_labels() {
        let pierce = crate::bystar::switch("B014").unwrap();
        assert!(matches_switch(pierce, "b014"));
        assert!(matches_switch(pierce, "piercing"));
        assert!(matches_switch(pierce, "technology table"));
        assert!(!matches_switch(pierce, "b015"));
        assert_eq!(switch_topic(" b014 "), Some(("Post switches", Some("B014"))));
        assert_eq!(switch_topic("POST CODES"), Some(("Post codes", None)));
        assert_eq!(switch_topic("Technology table"), Some((TECHNOLOGY_TABLE, None)));
        assert_eq!(switch_topic("program units"), Some(("Post switches", Some("program unit"))));
        assert_eq!(switch_topic("B997"), None);
        assert!(matches_switch(crate::bystar::switch("B001").unwrap(), "program unit"));
        assert!(crate::bystar::SWITCHES.iter().all(|d| matches_switch(d, "")));
    }

    #[test]
    fn post_links_fit_and_an_explicit_unit_owns_the_unit_code() {
        let mut a = App::new(Some("demo.png".into()));
        a.cfg.machines[0].output = Output::ByStar;
        a.cfg.machines[0].bystar.set_unit(Some(true));
        a.setui.switch_filter = "B001".into();
        let before = a.cfg.machines[0].bystar.clone();
        for width in [387.0, 446.0, 595.0, 812.0] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            for frame in 0..5 {
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    ui.set_width(width);
                    design::form_spacing(ui);
                    a.settings_bystar(ui, 0, "");
                });
                out.textures_delta.clear();
                if frame < 4 { continue; }
                let nodes = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
                for label in ["Find B015", "Find B014", "inch · Units"] {
                    let (_, node) = nodes.iter().find(|(_, n)| n.label() == Some(label)).unwrap_or_else(|| panic!("Missing {label} at {width}"));
                    let rect = node.bounds().unwrap();
                    assert!(rect.x0 >= 0.0 && rect.x1 <= width as f64 + 1.0, "{label} at {width}: {rect:?}");
                }
                assert!(!nodes.iter().any(|(_, n)| n.label().is_some_and(|s| s.starts_with("B001 ·") || s.starts_with("Reset B001"))));
            }
        }
        assert_eq!(before, a.cfg.machines[0].bystar);
    }

    #[test]
    fn a_local_change_and_reset_leave_the_next_switch_in_place() {
        use crate::bystar::{MachinePost, Post, switch};
        let mut m = MachinePost::default();
        m.set_switch("C004", "DEMO").unwrap();
        for width in [321.0, 385.0, 528.0, 810.0] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let draw = |m: &mut MachinePost| {
                let p = Post::load(m);
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    ui.set_width(width);
                    design::form_spacing(ui);
                    for key in ["B014", "X003", "C004"] {
                        let d = switch(key).unwrap();
                        ui.push_id(key, |ui| switch_row(ui, m, &p, d, d.what));
                    }
                });
                out.textures_delta.clear();
                let nodes = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
                let bounds = |key: &str| nodes.iter().find(|(_, n)| n.label().is_some_and(|t| t.starts_with(key))).unwrap().1.bounds().unwrap();
                let reset = bounds("Reset C004");
                assert!(reset.x1 <= width as f64 + 1.0, "Prefix reset at {width}: {reset:?}");
                (bounds("B014 ·"), bounds("X003 ·"))
            };
            let initial = draw(&mut m);
            m.set_switch("B014", "1").unwrap();
            assert_eq!(draw(&mut m), initial, "first local change at {width}");
            m.set_switch("B014", "0").unwrap();
            assert_eq!(draw(&mut m), initial, "back to the default at {width}");
        }
    }

    #[test]
    fn accent_and_agent_shortcuts_work_on_the_desktop() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::new(Some("demo.png".into()));
        crate::theme::set_dark(&ctx, true);
        app.cfg.accents = [None; 2];
        app.follow_system = false;
        app.open_settings(Section::Appearance);
        let frame = |app: &mut App, events| {
            let input = RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 880.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_pass(input, |ctx| app.settings_window(ctx));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap().nodes
        };
        let click = |app: &mut App, label: &str| {
            for _ in 0..3 { frame(app, vec![]); }
            let nodes = frame(app, vec![]);
            let r = nodes.iter().find(|(_, n)| n.label() == Some(label))
                .and_then(|(_, n)| n.bounds()).unwrap_or_else(|| panic!("missing {label}"));
            let pos = egui::pos2((r.x0 + r.x1) as f32 / 2.0, (r.y0 + r.y1) as f32 / 2.0);
            frame(app, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(app, vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]);
            }
        };
        click(&mut app, "Violet");
        let violet = Some([153, 112, 235]);
        assert_eq!(app.cfg.accents, [None, violet]);
        click(&mut app, "Light");
        assert!(!th().dark);
        assert_eq!(crate::theme::default_accent(false), [255, 120, 14]);
        let orange = crate::theme::palette(false, Some([255, 120, 14]));
        assert_eq!(th().accent, orange.accent);
        click(&mut app, "Blue");
        assert_eq!(app.cfg.accents, [Some([20, 94, 208]), violet]);
        assert_eq!(th().accent, egui::Color32::from_rgb(20, 94, 208));
        click(&mut app, "Orange");
        assert_eq!(app.cfg.accents, [None, violet]);
        assert_eq!(th().accent, orange.accent);
        app.setui.accent_text[0] = Some("#aBcDeF".into());
        click(&mut app, "Apply color");
        assert_eq!(app.cfg.accents, [Some([171, 205, 239]), violet]);
        click(&mut app, "Reset color");
        assert_eq!(app.cfg.accents, [None, violet]);
        assert_eq!(th().accent, orange.accent);
        click(&mut app, "Dark");
        assert_eq!(th().accent, crate::theme::palette(true, violet).accent);
        app.open_settings(Section::Agents);
        click(&mut app, "VS Code");
        frame(&mut app, vec![]);
        assert_eq!(app.setui.destination.as_deref(), Some("VS Code"));
    }

    #[test]
    fn theme_previews_stay_together_on_short_and_enlarged_displays() {
        for (w, h) in [(692.0, 462.0), (900.0, 600.0), (1440.0, 880.0)] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut app = App::new(Some("demo.png".into()));
            app.open_settings(Section::Appearance);
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            for frame in 0..6 {
                let input = egui::RawInput { screen_rect: Some(rect), ..Default::default() };
                let mut out = ctx.run_pass(input, |ctx| app.settings_window(ctx));
                out.textures_delta.clear();
                if frame < 5 { continue; }
                let controls = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
                let cards = ["Light", "Dark", "Follow system"].map(|label| {
                    controls.iter().find(|(_, node)| node.label() == Some(label))
                        .and_then(|(_, node)| node.bounds()).expect("theme choice")
                });
                for card in &cards {
                    assert!((card.y0 - cards[0].y0).abs() < 1.0, "{w} {cards:?}");
                    assert!(card.y1 < h as f64 && card.x1 < w as f64, "{w} {card:?}");
                }
                assert!(cards[0].x1 < cards[1].x0 && cards[1].x1 < cards[2].x0);
            }
        }
    }

    #[test]
    fn settings_directory_matches_the_work_and_has_no_duplicate_pages() {
        let pages: Vec<_> = Section::GROUPS.iter().flat_map(|(_, pages)| pages.iter().copied()).collect();
        assert_eq!(pages.len(), 13);
        for &page in &pages {
            assert_eq!(pages.iter().filter(|&&other| other == page).count(), 1);
            assert!(page.matches(page.info().0));
        }
        for (query, want) in [
            ("  CUT  quality ", Section::Machines),
            ("token", Section::Integrations),
            ("backUP", Section::Shop),
            ("materials", Section::Materials),
            ("dxf", Section::General),
            ("scrolling", Section::Appearance),
            ("accent color", Section::Appearance),
            ("orange", Section::Appearance),
            ("windsurf", Section::Agents),
            ("follow system", Section::Appearance),
            ("Windows theme", Section::Appearance),
            ("quality by size", Section::Machines),
            ("equipment mapping", Section::Integrations),
            ("file name pattern", Section::General),
            ("keyboard", Section::Shortcuts),
        ] {
            let found: Vec<_> = pages.iter().copied().filter(|page| page.matches(query)).collect();
            assert_eq!(found, [want], "{query}");
        }
    }

    #[test]
    fn connection_selection_keeps_temporary_input_and_tests_with_the_right_profile() {
        let mut a = App::new(Some("demo.png".into()));
        a.demo_database("login");
        a.cfg.connections.push(Connection::default());
        a.setui.select_connection(1);
        a.setui.pw_input = "demo".into();
        a.setui.test = "Testing…".into();
        let (sender, receiver) = std::sync::mpsc::channel();
        a.setui.pending = Some(receiver);
        a.open_settings(Section::Connections);
        assert!(a.setui.test.is_empty() && a.setui.pw_input.is_empty());
        assert!(sender.send("late".into()).is_err());
        let ctx = egui::Context::default();
        a.setui.pending = Some(std::sync::mpsc::channel().1);
        ctx.run_pass(Default::default(), |ctx| a.settings_window(ctx)).textures_delta.clear();
        assert!(a.setui.pending.is_none() && a.setui.test.contains("stopped"));
    }

    #[test]
    fn opening_settings_again_brings_it_above_the_queue_only_once() {
        let mut app = App::new(Some("demo.png".into()));
        let ctx = egui::Context::default();
        let draw = |app: &mut App, raise_queue| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 680.0))), ..Default::default() };
            ctx.run_pass(input, |ctx| {
                app.settings_window(ctx);
                app.erp_window(ctx);
                if raise_queue {
                    ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, egui::Id::unique("erp_window")));
                }
            }).textures_delta.clear();
        };
        app.open_settings(Section::General);
        app.erp.open = true;
        for _ in 0..4 { draw(&mut app, true); }
        assert!(design::window_keys(&ctx, "erp_window"));
        app.open_settings_at(Section::Integrations, "Work stations");
        for _ in 0..4 { draw(&mut app, false); }
        assert!(design::window_keys(&ctx, "settings_window"));
        assert_eq!(app.setui.destination.as_deref(), Some("Work stations"));
        assert!(app.erp.open && app.erp.load.is_none() && app.erp.stations_task.is_none() && app.erp.check.is_none());
        draw(&mut app, true);
        draw(&mut app, false);
        assert!(design::window_keys(&ctx, "erp_window"));
    }

    #[test]
    fn finding_a_code_from_a_short_workspace_reveals_the_switch_without_editing_it() {
        use egui::{Event, Key, Modifiers, RawInput};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::new(Some("demo.png".into()));
        app.cfg.machines[0].output = Output::ByStar;
        let before = app.cfg.machines[0].bystar.clone();
        app.open_settings(Section::General);
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(692.0, 462.0));
        let mut pos = None;
        for frame in 0..16 {
            let key = |key, modifiers| Event::Key { key, modifiers, physical_key: None, pressed: true, repeat: false };
            let events = match frame {
                3 => vec![Event::ModifiersChanged(Modifiers::COMMAND), key(Key::F, Modifiers::COMMAND)],
                4 => vec![Event::ModifiersChanged(Modifiers::NONE), Event::Text("b014".into())],
                6 => vec![key(Key::Enter, Modifiers::NONE)],
                _ => vec![],
            };
            let input = RawInput { screen_rect: Some(bounds), time: Some(frame as f64 * 0.13), events, ..Default::default() };
            let mut out = ctx.run_pass(input, |ctx| app.settings_window(ctx));
            out.textures_delta.clear();
            if frame == 15 {
                let controls = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
                pos = controls.iter().find(|(_, n)| n.label().is_some_and(|s| s.starts_with("B014 ·")))
                    .and_then(|(_, n)| n.bounds());
            }
        }
        assert_eq!(app.setui.section, Section::Machines);
        assert_eq!(app.setui.switch_filter, "B014");
        let field = pos.expect("matching switch");
        assert!(field.y0 > 100.0 && field.y1 < 445.0, "{field:?}");
        assert_eq!(app.cfg.machines[0].bystar, before);
    }

    #[test]
    fn specific_search_results_identify_the_target_before_enter() {
        for (query, page, title) in [
            ("  CUT  quality ", Section::Machines, "Cut qualities"),
            ("quality by size", Section::Machines, "Pick quality by size"),
            ("sheet order", Section::Machines, "Cut order"),
            ("program preview", Section::Machines, "Program preview"),
            ("spf", Section::Machines, "Program preview"),
            ("hole order", Section::Machines, "Hole order"),
            ("small holes", Section::Machines, "Hole order"),
            ("bevel", Section::Machines, "Machine"),
            ("tilting head", Section::Machines, "Machine"),
            ("equipment mapping", Section::Integrations, "Work stations"),
            ("reporting", Section::Integrations, "Nest reporting"),
            ("DXF", Section::General, "Part data from the file name"),
            ("prefix", Section::General, "Part data from the file name"),
            ("snap", Section::Nesting, "Moving parts by hand"),
            ("Library folder", Section::Folders, "Library folder"),
            ("scale", Section::Appearance, "Interface size"),
        ] {
            assert!(page.matches(query));
            assert_eq!(page.target(query), Some(title), "{query}");
        }
        assert_eq!(Section::Integrations.target("ERP"), None);
        assert_eq!(Section::Machines.target(""), None);
    }

    #[test]
    fn quality_fields_leave_space_for_the_longer_value_in_either_column() {
        let mut a = App::new(Some("demo.png".into()));
        let fields = &mut a.cfg.machines[0].qualities;
        fields.names[0] = "Quality for small and medium holes".into();
        fields.notes[0] = "Fine contours and slots. ".repeat(7);
        fields.names[1] = "A quality with a longer name".into();
        fields.notes[1] = "Large contours".into();
        for width in [405.0, 531.0, 840.0] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            for frame in 0..4 {
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    ui.set_width(width);
                    a.settings_cut_qualities(ui, 0);
                });
                out.textures_delta.clear();
                if frame < 3 { continue; }
                let controls = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
                let bounds = |label: &str| controls.iter().find(|(_, node)| node.label() == Some(label)).unwrap().1.bounds().unwrap();
                let mut bottom = 0.0;
                for i in 1..=3 {
                    let name = bounds(&format!("Quality {i} name"));
                    let note = bounds(&format!("Quality {i} purpose"));
                    assert!(name.x1 < note.x0 && note.x1 <= width as f64 + 1.0, "{width} {name:?} {note:?}");
                    assert!(name.y0.min(note.y0) > bottom + 2.0, "{width} {bottom} {name:?} {note:?}");
                    bottom = name.y1.max(note.y1);
                }
            }
        }
    }

    #[test]
    fn settings_jump_and_page_scroll_stay_local_on_a_small_display() {
        let mut a = App::new(Some("demo.png".into()));
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 680.0));
        let mut time = 0.0;
        let mut draw = |a: &mut App| {
            let mut text = String::new();
            for _ in 0..8 {
                time += 0.1;
                let input = egui::RawInput { screen_rect: Some(screen), time: Some(time), ..Default::default() };
                let mut out = ctx.run_pass(input, |c| a.settings_window(c));
                out.textures_delta.clear();
                text = crate::ui_parts::shown_text(&out);
            }
            let area = ctx.memory(|m| m.area_rect(egui::Id::unique("settings_window")).unwrap());
            assert!(screen.expand(1.0).contains_rect(area), "{area:?}");
            text
        };
        a.open_settings(Section::General);
        assert!(draw(&mut a).contains("Part technology"));
        a.setui.jump = Some("Commands".into());
        assert!(draw(&mut a).contains("Commands"));
        assert_eq!(a.setui.destination.as_deref(), Some("Commands"));
        a.setui.section = Section::Integrations;
        let text = draw(&mut a);
        assert_eq!(a.setui.destination, None);
        assert!(text.contains("Fulcrum connector") && text.contains("API address"), "{text}");
        let titles = &a.setui.contents.as_ref().unwrap().1;
        assert!(titles.iter().any(|t| t == "Work stations"));
        assert!(!titles.iter().any(|t| t == "Part technology"));
        assert!(a.erp.load.is_none() && a.erp.check.is_none() && a.erp.stations_task.is_none());
        a.setui.section = Section::Shortcuts;
        a.setui.shortcuts_filter = "redo".into();
        let text = draw(&mut a);
        assert!(text.contains("Undo / redo") && !text.contains("Nest all"), "{text}");
        for (page, title) in [
            (Section::Machines, "Programs folder"),
            (Section::Machines, "Program preview"),
            (Section::Integrations, "Work stations"),
            (Section::Folders, "Library folder"),
            (Section::Folders, "Export folder"),
            (Section::Nesting, "Units"),
            (Section::General, "Part data from the file name"),
        ] {
            a.open_settings_at(page, title);
            let text = draw(&mut a);
            assert_eq!(a.setui.destination.as_deref(), Some(title));
            assert!(text.contains(title), "{title} is out of view: {text}");
        }
    }

    /// SH16: Join a shop… is offered on a PC whose Library is no shop, and
    /// on one whose Library can't be reached or used, not only on a working
    /// one.
    #[test]
    fn join_a_shop_is_offered_when_this_pcs_library_cant_be_used() {
        assert!(join_offered(&Err("The Library on \\\\srv\\Nesting can't be reached.".into())).contains("asked first whether to join instead"));
        assert!(join_offered(&Ok(None)).contains("left as it is"));
    }

    /// SH14, SH16: a PC in a shop is offered Join a shop… too, which asks
    /// first whether to leave its shop.
    #[test]
    fn join_a_shop_is_offered_on_a_pc_in_a_shop() {
        use crate::shared::{Clock, Who};
        let d = crate::testdir::TestDir::new("join_offered");
        crate::library::create(&d).unwrap();
        crate::engine::shop::start(&d, "Other", &Who::new("kim", "PC-B"), &Clock::at(1_794_216_000), "0.1.0").unwrap();
        let st = crate::engine::shop::status(&d);
        assert!(matches!(st, Ok(Some(_))), "no shop");
        assert!(join_offered(&st).contains("asked first whether to leave Other"));
    }

    /// Wait for the made-up download to answer.
    fn wait_fetch(u: &mut UpdateState) {
        for _ in 0..500 {
            if !u.fetch.poll("download") {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the download never answered");
    }

    fn rel(v: &str) -> crate::engine::updates::Release {
        crate::engine::updates::Release { version: v.into(), notes: String::new() }
    }

    /// A PC of its own on a test Library, with 0.2.0 chosen and downloaded
    /// (a made-up list: nothing is fetched).
    fn chosen_and_ready(d: &std::path::Path) -> (UpdateState, &'static crate::updates::Handoff, std::path::PathBuf) {
        let lib = d.join("Library");
        crate::library::create(&lib).unwrap();
        let h: &'static crate::updates::Handoff = Box::leak(Box::new(crate::updates::Handoff::new()));
        let mut u = UpdateState { source: Some(crate::updates::Source::Fake(d.join("releases.json"))), ..Default::default() };
        u.follow_library(&lib, h);
        u.receive(crate::updates::Found::Releases(vec![rel("9.2.0")]), h);
        u.choose(d.join("own"), h);
        wait_fetch(&mut u);
        assert!(matches!(&u.fetch, Fetch::Ready(v) if v == "9.2.0"));
        (u, h, lib)
    }

    fn tmp(name: &str) -> crate::testdir::TestDir {
        crate::testdir::TestDir::made(&format!("upd_state_{name}"))
    }

    /// S2: pointing the Library elsewhere withdraws the release chosen for
    /// the old one: nothing installs on close, and it is checked anew.
    #[test]
    fn another_library_withdraws_the_chosen_update() {
        let d = tmp("library");
        let (mut u, h, lib) = chosen_and_ready(&d);
        u.follow_library(&lib, h);
        assert!(matches!(u.fetch, Fetch::Ready(_)), "the same Library changed nothing");
        u.follow_library(&d.join("Other"), h);
        assert!(matches!(u.fetch, Fetch::No) && u.offer.is_none() && u.chosen.is_none() && u.checked_at.is_none());
        assert_eq!(h.take_ready(std::time::Duration::ZERO), None);
    }

    /// S2: a check that finds the Library is a shop's now withdraws it too.
    #[test]
    fn a_library_that_became_a_shops_withdraws_the_chosen_update() {
        let d = tmp("shop");
        let (mut u, h, _) = chosen_and_ready(&d);
        u.receive(crate::updates::Found::InShop("Acme".into()), h);
        assert!(matches!(u.fetch, Fetch::No) && u.offer.is_none());
        assert_eq!(h.take_ready(std::time::Duration::ZERO), None);
    }

    /// S6: a newer release found while one is ready: "Newest release" is
    /// the newer one, and the chosen one keeps its own line.
    #[test]
    fn the_newest_release_follows_the_latest_check() {
        let d = tmp("newest");
        let (mut u, h, _) = chosen_and_ready(&d);
        u.receive(crate::updates::Found::Releases(vec![rel("9.3.0"), rel("9.2.0")]), h);
        assert_eq!(u.newest(), Some("9.3.0"));
        assert_eq!(u.offer.as_ref().map(|o| o.version.as_str()), Some("9.3.0"));
        assert!(matches!(&u.fetch, Fetch::Ready(v) if v == "9.2.0"));
        assert_eq!(u.chosen.as_ref().map(|o| o.version.as_str()), Some("9.2.0"));
        // A check that couldn't answer withdraws nothing chosen.
        u.receive(crate::updates::Found::NotChecked("Couldn't check for updates".into()), h);
        assert!(matches!(&u.fetch, Fetch::Ready(v) if v == "9.2.0"));
        // N1: the banner still shows the chosen release, so its What's new
        // has that release's notes even with nothing offered now.
        assert!(u.offer.is_none());
        assert_eq!(u.banner_release().map(|o| o.version), Some("9.2.0".to_string()));
        // The dialog opened from that banner shows those notes.
        let mut app = crate::App::new(None);
        app.setui.upd = u;
        app.setui.upd.whats_new = app.setui.upd.banner_release();
        let ctx = egui::Context::default();
        let mut text = String::new();
        for _ in 0..3 {
            let mut out = ctx.run_pass(egui::RawInput::default(), |c| app.whats_new_window(c));
            out.textures_delta.clear();
            text = crate::ui_parts::shown_text(&out);
        }
        assert!(text.contains("What's new in 9.2.0"), "{text}");
    }

    #[test]
    fn connection_string_masks_the_password() {
        let mut c = Connection { server: "srv".into(), database: "DB".into(), windows: false, user: "u".into(), password_enc: "0100abc".into(), ..Default::default() };
        assert_eq!(conn_string(&c), "DRIVER=SQL SERVER;SERVER=srv;DATABASE=DB;User ID=u;Password=••••••");
        c.windows = true;
        assert_eq!(conn_string(&c), "Provider=sqloledb;Data Source=srv;Initial Catalog=DB;Persist Security Info=False;Integrated Security=SSPI");
    }

    #[test]
    fn the_materials_page_looks_again_whether_it_can_edit_and_keeps_what_was_typed() {
        // MA14, MA21: the page was opened with the Library in reach, then the
        // Library went away. Opening the page again (or the window looking
        // at the Library again) says why it can't edit; the edit typed
        // before stays, and is saved once the Library is back.
        use crate::libui::libui_tests::{new_library, window};
        use crate::shared::Clock;
        let dir = new_library("materials_page_reach");
        let mut a = window(&dir, "demo", "DEMO-PC", &Clock::pc());
        a.reload_materials(true);
        a.open_settings(Section::Materials);
        a.materials_page_ready();
        assert_eq!(a.setui.mat_locked, None);
        a.setui.mat_draft.as_mut().unwrap().rows[1].m.name = "DEMO Inox".into();
        let away = dir.with_extension("away");
        let _ = std::fs::remove_dir_all(&away);
        std::fs::rename(&dir, &away).unwrap();
        a.materials_page_ready();
        assert_eq!(a.setui.mat_locked, None, "not looked at again every frame");
        // Settings opened again: it looks again.
        a.setui.open = false;
        a.open_settings(Section::Materials);
        a.materials_page_ready();
        let why = a.setui.mat_locked.clone().expect("the page says why it can't edit");
        assert!(why.contains("can't be reached"), "{why}");
        assert_eq!(a.setui.mat_draft.as_ref().unwrap().rows[1].m.name, "DEMO Inox", "what was typed stays");
        // Back again, found when the window looks at the Library again.
        std::fs::rename(&away, &dir).unwrap();
        a.lib_refresh();
        a.materials_page_ready();
        assert_eq!(a.setui.mat_locked, None);
        a.save_materials();
        assert_eq!(crate::engine::material::name(1).as_deref(), Some("DEMO Inox"));
        let stored = crate::materials::read(&crate::materials::Home::Library(dir.to_path_buf()).file()).unwrap().unwrap();
        assert_eq!(stored.get(1).unwrap().name, "DEMO Inox");
    }

    /// Wait for the backup settings being saved to be stored.
    fn wait_saved(a: &crate::App) {
        let t = std::time::Instant::now();
        while a.setui.backup_run.lock().unwrap().saved.is_none() {
            assert!(t.elapsed() < std::time::Duration::from_secs(20), "never saved");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// BK7, review S9: Save backup settings waits for the Library's write
    /// lock in the background (a backup can hold it a while): the window
    /// carries on, says it's saving, and takes the result when it's done.
    #[test]
    fn saving_backup_settings_never_holds_the_window_up() {
        use crate::libui::libui_tests::window;
        use crate::shared::{Clock, Who, WriteLock};
        let root = crate::testdir::TestDir::new("backup_save");
        let lib = root.join("Library");
        crate::library::create(&lib).unwrap();
        crate::engine::shop::start(&lib, "Acme", &Who::new("sam", "PC-A"), &Clock::pc(), "0.1.0").unwrap();
        let mut a = window(&lib, "sam", "PC-A", &Clock::pc());
        // Another writer (a backup) holds the lock.
        let lock = WriteLock::take(&lib).unwrap();
        let t = std::time::Instant::now();
        a.save_backup_settings(&lib, &crate::backup::Settings { keep_days: 14, second_place: String::new() });
        assert!(t.elapsed() < std::time::Duration::from_secs(1), "the window waited for the lock");
        assert!(a.setui.backup_run.lock().unwrap().saving, "the card doesn't say it's saving");
        drop(lock);
        wait_saved(&a);
        a.backup_settings_saved();
        assert_eq!(crate::shop::read(&lib).unwrap().unwrap().backups.keep_days, 14);
        assert!(matches!(&a.setui.shop_note, Some((true, _))), "{:?}", a.setui.shop_note);
    }

    /// BK7, review round 2 (N2): on a PC of its own, backup settings saved
    /// and then Settings closed are still stored: the window takes the
    /// answer every frame, whatever page is open.
    #[test]
    fn backup_settings_saved_with_settings_closed_are_kept() {
        use crate::libui::libui_tests::window;
        use crate::shared::Clock;
        let root = crate::testdir::TestDir::new("backup_save_closed");
        let lib = root.join("Library");
        crate::library::create(&lib).unwrap();
        let mut a = window(&lib, "sam", "PC-A", &Clock::pc());
        a.save_backup_settings(&lib, &crate::backup::Settings { keep_days: 9, second_place: String::new() });
        wait_saved(&a);
        a.setui.open = false;
        let ctx = egui::Context::default();
        let mut out = ctx.run_pass(egui::RawInput::default(), |c| a.settings_window(c));
        out.textures_delta.clear();
        assert_eq!(a.cfg.backups.keep_days, 9, "the save was lost with Settings closed");
        assert_eq!(a.cfg_saved.backups.keep_days, 9, "not stored in this PC's settings");
    }
}

// ---------------------------------------------------------------------------
// Settings → Shop (spec #178, SH5–SH8): this shop and its PCs. Short lines,
// details on hover. The rules are in engine::shop; agents have `shop` and
// `setup`.
// ---------------------------------------------------------------------------

impl App {
    fn settings_shop(&mut self, ui: &mut egui::Ui) {
        let dir = self.library_dir();
        // A backup that ended: read the shop and its backups again (BK7).
        let ended = self.setui.backup_run.lock().map_or(0, |r| r.ended);
        if ended != self.setui.backup_seen {
            self.setui.backup_seen = ended;
            self.setui.shop = None;
        }
        if self.setui.shop.is_none() {
            self.setui.backups = Some(crate::backup::overview(&dir, &self.cfg.backups));
            #[cfg(feature = "ui-checks")]
            if self.review_shot && let Some(Ok(overview)) = &mut self.setui.backups
                && let Ok(folder) = &mut overview.folder
                && let Some(root) = crate::ui_checks::labels::DemoFolders::current()
            {
                root.folder(folder);
            }
            // A Library that is no shop must be one to start a shop in
            // (LB12): read once with the shop, not at every frame.
            self.setui.shop = Some(crate::engine::shop::status(&dir).and_then(|s| match s {
                None => crate::library::usable(&dir).map(|()| None),
                s => Ok(s),
            }));
        }
        let t = th();
        match self.setui.shop.clone().unwrap_or(Ok(None)) {
            // SH8 (LB11): said, naming the folder; nothing is offered that
            // would make a shop or a Library in its place.
            Err(e) => {
                let join_hover = join_offered(&Err(e.clone()));
                card(ui, "This shop", "This PC's Library can't be used just now.", |ui| {
                    ui.label(RichText::new(format!("⚠ {e}")).size(12.0).color(t.warn_fg));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if page_button(ui, "Shop", "Try again", true).clicked() {
                            self.setui.shop = None;
                        }
                        // SH16: a PC whose Library is gone (or never was)
                        // can still join a shop, after the checks; nothing is
                        // made in place of the folder it can't reach.
                        if page_button(ui, "Shop", "Join a shop…", true).on_hover_text(join_hover).clicked() {
                            self.firstrun = Some(crate::startup::FirstRun::join_from_settings());
                            self.setui.shop_note = None;
                        }
                    });
                });
            }
            Ok(None) => {
                self.shop_not_started(ui, &dir);
                ui.add_space(10.0);
                self.backups_card(ui, &dir, None);
            }
            Ok(Some(st)) => {
                self.shop_cards(ui, &dir, &st);
                ui.add_space(10.0);
                self.backups_card(ui, &dir, Some(&st.shop));
            }
        }
        ui.add_space(10.0);
        // UP15: a PC in a shop updates from the shop folder: its own card.
        match self.setui.shop.clone() {
            Some(Ok(Some(st))) => self.shop_updates_card(ui, &st),
            _ => self.updates_card(ui),
        }
        if let Some((ok, note)) = &self.setui.shop_note {
            ui.add_space(6.0);
            ui.label(RichText::new(note).size(11.5).color(if *ok { t.ok_fg } else { t.warn_fg }));
        }
    }

    /// SH1: a Library that is no shop yet, with Start a shop here.
    fn shop_not_started(&mut self, ui: &mut egui::Ui, dir: &std::path::Path) {
        card(ui, "This shop", "This PC's Library isn't in a shop.", |ui| {
            row(ui, "Library folder", |ui| {
                ui.label(RichText::new(dir.display().to_string()).monospace().size(11.5));
            });
            let start_hover = "The Library's folder becomes the shop folder where it is: the shop file and the Shop, Updates and Backups folders are added in it. Nothing moves, and every PC keeps its path. This PC becomes the admin PC.";
            match self.setui.shop_start.clone() {
                None => {
                    ui.horizontal(|ui| {
                        if page_button(ui, "Shop", "Start a shop here…", true).on_hover_text(start_hover).clicked() {
                            self.setui.shop_start = Some(String::new());
                            self.setui.shop_note = None;
                        }
                        // SH16: join a shop started on another PC; its
                        // folder becomes this PC's Library, after the checks.
                        if page_button(ui, "Shop", "Join a shop…", true).on_hover_text(join_offered(&Ok(None))).clicked() {
                            self.firstrun = Some(crate::startup::FirstRun::join_from_settings());
                            self.setui.shop_note = None;
                        }
                    });
                }
                Some(mut name) => {
                    row(ui, "Shop name", |ui| {
                        ui.add(egui::TextEdit::singleline(&mut name).desired_width(220.0).hint_text("Acme")).accessible_name("Shop name");
                        let go = page_button(ui, "Shop", "Start the shop", !name.trim().is_empty()).on_hover_text(start_hover).clicked();
                        let cancel = ui.button("Cancel").clicked();
                        if go {
                            self.start_shop_here(name.trim());
                        } else if cancel {
                            self.setui.shop_start = None;
                        } else {
                            self.setui.shop_start = Some(name.clone());
                        }
                    });
                }
            }
        });
    }

    /// SH1: start a shop in this PC's Library folder, this PC its admin PC.
    /// When this PC can't be added to the PCs list, the shop is started and
    /// the PCs card says why, with Add this PC (SH4).
    pub(crate) fn start_shop_here(&mut self, name: &str) {
        let dir = self.library_dir();
        self.setui.shop_note = Some(match crate::engine::shop::start_shop(&dir, name, &self.who, &self.clock, crate::updates::VERSION) {
            Ok(st) => {
                self.setui.shop_start = None;
                self.setui.shop_unrecorded = st.unrecorded;
                // S2: a PC in a shop never takes a public release: whatever
                // was offered or chosen from them is withdrawn.
                self.setui.upd.withdraw(self.handoff);
                (true, format!("Started shop {} in {}. This PC is its admin PC.", st.shop.name, dir.display()))
            }
            Err(e) => (false, e),
        });
        self.setui.shop = None;
    }

    /// SH5: This shop, and PCs in this shop.
    fn shop_cards(&mut self, ui: &mut egui::Ui, dir: &std::path::Path, st: &crate::engine::shop::Status) {
        let t = th();
        let s = &st.shop;
        let this_admin = s.admin.pc == self.who.pc;
        card(ui, "This shop", "The PCs that share this Library.", |ui| {
            row(ui, "Name", |ui| {
                ui.label(RichText::new(&s.name).strong());
            });
            row(ui, "Folder", |ui| {
                ui.label(RichText::new(dir.display().to_string()).monospace().size(11.5))
                    .on_hover_text("The shop folder is the Library's folder. It also holds the shop file and the Shop, Updates and Backups folders.");
            });
            row(ui, "Admin PC", |ui| {
                let me = if this_admin { " (this PC)" } else { "" };
                ui.label(format!("{}{me}", s.admin.pc)).on_hover_text(format!("{}. The admin PC rolls out updates and restores backups.", st.admin_note(&self.clock)));
                if !this_admin && page_button(ui, "Shop", "Make this PC the admin PC", true).on_hover_text("For when the admin PC is gone or replaced. Asks first, and records who did it and when.").clicked() {
                    self.setui.shop_admin_ask = Some((dir.to_path_buf(), s.admin.pc.clone()));
                }
            });
            row(ui, "Shop settings", |ui| {
                ui.label(cap(s.settings_by.words())).on_hover_text("Who may change the settings every PC in the shop shares: only on the admin PC, or from any PC. A new shop: only the admin PC.");
            });
            // SH14, SH16: joining another shop from here asks first whether
            // to leave this one.
            if page_button(ui, "Shop", "Join a shop…", true).on_hover_text(join_offered(&Ok(Some(st.clone())))).clicked() {
                self.firstrun = Some(crate::startup::FirstRun::join_from_settings());
                self.setui.shop_note = None;
            }
        });
        ui.add_space(10.0);
        card(ui, "PCs in this shop", "Each PC adds itself when the program opens.", |ui| {
            egui::Grid::new("shop_pcs").num_columns(4).spacing([28.0, 6.0]).show(ui, |ui| {
                grid_head(ui, ["PC", "Who", "Version", "Last seen"], |h| RichText::new(h).size(11.5).strong().color(t.text_dim));
                for p in &st.pcs {
                    let mut tags = vec![];
                    if p.pc == self.who.pc {
                        tags.push("this PC");
                    }
                    if p.pc == s.admin.pc {
                        tags.push("admin");
                    }
                    let tag = if tags.is_empty() { String::new() } else { format!("  ({})", tags.join(", ")) };
                    let hover = format!("{} opened the program on {} {} with version {}.", p.user, p.pc, self.clock.when(p.last_seen), p.version);
                    ui.label(RichText::new(format!("{}{tag}", p.pc)).color(t.text_strong)).on_hover_text(&hover);
                    ui.label(&p.user).on_hover_text(&hover);
                    // UP22: the PCs behind the shop version are marked.
                    match crate::engine::shop::against(&p.version, s.shop_version()) {
                        (true, _) => ui.label(RichText::new(format!("{}  ⬇ behind", p.version)).color(t.warn_fg)).on_hover_text(format!("{hover} The shop is on {}: it installs that from the shop folder when its program closes.", s.shop_version().unwrap_or_default())),
                        (_, true) => ui.label(RichText::new(format!("{}  ahead", p.version)).color(t.warn_fg)).on_hover_text(format!("{hover} Newer than the shop version {}: the shop is read-only on it until it goes back, when its program closes.", s.shop_version().unwrap_or_default())),
                        _ => ui.label(&p.version).on_hover_text(&hover),
                    };
                    ui.label(self.clock.shown(p.last_seen)).on_hover_text(&hover);
                    ui.end_row();
                }
            });
            if st.pcs.is_empty() {
                ui.label(RichText::new("No PC has opened the program in this shop yet.").size(11.5).color(t.text_dim));
            }
            // SH4: this PC couldn't add itself (the share was busy or
            // read-only when the program opened, or its row couldn't be
            // brought up to date): one line saying so, and Add this PC.
            let adding = self.setui.shop_adding.is_some();
            let listed = st.pcs.iter().any(|p| p.pc == self.who.pc);
            if adding || !listed || self.setui.shop_unrecorded.is_some() {
                let _ = dir;
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let (line, hover) = match &self.setui.shop_unrecorded {
                        _ if adding => (format!("Adding {}…", self.who.pc), String::new()),
                        Some(e) => (format!("{} couldn't be added to the PCs list just now.", self.who.pc), e.clone()),
                        None => (format!("{} isn't in the list yet.", self.who.pc), String::new()),
                    };
                    let l = ui.label(RichText::new(line).size(11.5).color(if adding { t.text_dim } else { t.warn_fg }));
                    if !hover.is_empty() {
                        l.on_hover_text(hover);
                    }
                    if page_button(ui, "Shop", "Add this PC", !adding).on_hover_text("Adds this PC, its user and version to the shop's PCs list. Each PC adds itself when the program opens; this tries again.").clicked() {
                        self.add_this_pc(true);
                    }
                });
            }
        });
    }

    /// SH7: the warning before this PC becomes the admin PC. Yes records who
    /// did it and when; agents can't do this.
    pub fn shop_admin_window(&mut self, ctx: &egui::Context) {
        let Some((dir, replacing)) = self.setui.shop_admin_ask.clone() else { return };
        let Some(Ok(Some(st))) = self.setui.shop.clone() else {
            // Not read yet: asked once the page has read the shop. No shop,
            // or it can't be reached: nothing to ask.
            if self.setui.shop.is_some() {
                self.setui.shop_admin_ask = None;
            }
            return;
        };
        let me = self.who.pc.clone();
        let said = crate::widgets::ask(ctx, "shop_admin_question", "Make this PC the admin PC?", 480.0, "Make this PC the admin PC", &format!("Cancel — keep {replacing}"), |ui| {
            ui.label(RichText::new(format!("{me} becomes the admin PC of {} in place of {replacing}.", st.shop.name)).color(th().text_strong));
            ui.add_space(6.0);
            ui.label(RichText::new("The admin PC rolls out updates and restores backups. Do this only when the admin PC is gone or replaced.").color(th().text));
            ui.add_space(4.0);
            ui.label(RichText::new(format!("The shop records that {} did it, and when.", self.who.label())).size(11.5).color(th().text_dim));
        });
        if said == Some(true) {
            self.setui.shop_admin_ask = None;
            // SH7: about the shop folder and admin PC the question named,
            // checked again under the lock; if either changed, nothing is
            // changed and the page shows the shop as it is now.
            let r = if self.library_dir() != dir {
                Err(format!("This PC's Library folder changed while you were asking (now {}). Nothing was changed. Look again and ask again if this PC should still be the admin PC.", self.library_dir().display()))
            } else {
                crate::engine::shop::replace_admin(&dir, &self.who, &self.clock, &replacing)
            };
            self.setui.shop_note = Some(match r {
                Ok(s) => (true, format!("{} is now the admin PC of {}.", s.admin.pc, s.name)),
                Err(e) => (false, e),
            });
            self.setui.shop = None;
        } else if said == Some(false) {
            self.setui.shop_admin_ask = None;
        }
    }

    /// SH4: add this PC to its shop's PCs list in the background: the write
    /// lock can be busy for up to 2 minutes, and the window never waits for
    /// it. `asked`: a person pressed Add this PC (its result is said).
    pub fn add_this_pc(&mut self, asked: bool) {
        if self.setui.shop_adding.is_some() {
            return;
        }
        let (dir, who, clock) = (self.library_dir(), self.who.clone(), self.clock.clone());
        self.setui.shop_adding = Some((crate::shared::in_background(move || crate::engine::shop::record_pc(&dir, &who, &clock, crate::updates::VERSION)), asked));
    }

    /// Takes in the answer of adding this PC once it has come. True while
    /// it is still on its way.
    pub fn poll_add_this_pc(&mut self) -> bool {
        let Some((rx, asked)) = &self.setui.shop_adding else { return false };
        let asked = *asked;
        let r = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(format!("{} couldn't be added to the shop's PCs list: the try stopped. Try again.", self.who.pc)),
        };
        self.setui.shop_adding = None;
        let (unrecorded, note) = added_note(&self.who.pc, r, asked);
        self.setui.shop_unrecorded = unrecorded;
        if note.is_some() {
            self.setui.shop_note = note;
        }
        // The page shows the list as it is now.
        self.setui.shop = None;
        false
    }

    /// `--shop-demo` (screenshot runs only): a made-up shop Acme with three
    /// PCs in a temporary Library of its own (`shop_demo_dir`), this window
    /// on PC-B (not the admin PC). `--shop-demo=none`: a Library that isn't a
    /// shop yet, with Start a shop here pressed; `--shop-demo=unrecorded`:
    /// PC-B isn't in the PCs list. Never the configured Library or one named
    /// with `--library-dir`, and nothing at all outside a screenshot run, so
    /// no real Library or shop ever gets made-up PCs.
    pub fn demo_shop(&mut self, what: &str) {
        use crate::shared::{Clock, Who};
        // Only the folder allocated for this run, fresh and empty; nothing
        // is ever deleted to make room for it.
        let Some(dir) = shop_demo_dir() else { return };
        if !self.shot_mode_now() || self.library_dir() != dir {
            return;
        }
        if crate::library::create(&dir).is_err() {
            return;
        }
        self.who = Who::new("kim", "PC-B");
        if what == "none" {
            self.setui.shop_start = Some("Acme".into());
            return;
        }
        let now = self.clock.now();
        let at = |ago: u64| Clock::at(now - ago);
        // A backup's label includes the first eight digits of its Library id.
        // Seed only this just-created demo Library, before its first backup.
        if self.review_shot && let Ok(lock) = crate::shared::WriteLock::take(&dir) {
            let _ = crate::shared::write_existing(&dir.join(crate::backup::ID_FILE),
                b"0123456789abcdef0123456789abcdef", &lock);
        }
        let _ = crate::engine::shop::start(&dir, "Acme", &Who::new("sam", "PC-A"), &at(40 * 86400), "0.1.0");
        let _ = crate::engine::shop::record_pc(&dir, &Who::new("sam", "PC-A"), &at(25 * 60), "0.1.0");
        if what != "unrecorded" {
            let _ = crate::engine::shop::record_pc(&dir, &Who::new("kim", "PC-B"), &at(0), crate::updates::VERSION);
        } else {
            self.setui.shop_unrecorded = Some("PC-B couldn't be added to the shop's PCs list (Permission denied). It adds itself again when the program next opens, or with Add this PC on Settings → Shop.".into());
        }
        let _ = crate::engine::shop::record_pc(&dir, &Who::new("lee", "PC-C"), &at(2 * 86400 + 3 * 3600), "0.0.9");
        // Backups (BK7): the day's backups of the last days, the newest
        // taken on this PC, and a second place that can't be reached.
        let own = crate::backup::Settings::default();
        for (who, ago) in [("PC-A", 3 * 86400), ("PC-C", 2 * 86400 + 3 * 3600), ("PC-A", 86400 + 1800)] {
            let _ = crate::backup::take(&dir, &own, &Who::new("sam", who), &at(ago), crate::backup::Why::Daily);
        }
        if let Ok(Some(mut s)) = crate::shop::read(&dir)
            && let Ok(lock) = crate::shared::WriteLock::take(&dir)
        {
            s.backups.second_place = r"\\nas\Backups".into();
            let _ = crate::shop::write(&dir, &s, &lock, crate::updates::VERSION);
        }
        if let Ok(d) = crate::engine::shop::backup_now(&dir, &own, &self.who, &at(25 * 60))
            && let Ok(mut r) = self.setui.backup_run.lock()
        {
            r.note = Some(backup_note(&d));
        }
        self.setui.shop = None;
        if std::env::args().any(|a| a == "--settings=shop-admin") {
            self.setui.shop_admin_ask = Some((dir.clone(), "PC-A".into()));
        }
        // `--shop-demo=restore` (BK8): this window on the admin PC, PC-A,
        // with the Restore list open on the backup of two days ago;
        // `--shop-demo=restore-ask`: asking once more.
        if what == "restore" || what == "restore-ask" {
            self.who = Who::new("sam", "PC-A");
            let all = crate::backup::overview(&dir, &own).map(|o| o.all).unwrap_or_default();
            let pick = all.iter().find(|e| e.pc == "PC-C").or(all.first()).map(|e| e.name.clone());
            self.setui.restore = Some(RestoreAsk { pick, sure: what == "restore-ask" });
        }
        // `--shop-demo=restore-stopped` (BK13): the admin PC's restore of the
        // backup of two days ago stopped halfway 20 minutes ago; the Backups
        // card says so from the shop file.
        if what == "restore-stopped" {
            self.who = Who::new("sam", "PC-A");
            let all = crate::backup::overview(&dir, &own).map(|o| o.all).unwrap_or_default();
            if let (Some(e), Ok(Some(mut s)), Ok(lock)) = (all.iter().find(|e| e.pc == "PC-C"), crate::shop::read(&dir), crate::shared::WriteLock::take(&dir)) {
                let id8 = e.name.split(' ').nth(2).unwrap_or_default();
                let before = format!("Backup Acme {id8} {} PC-A before restore.zip", self.clock.stamp(now - 20 * 60).replace(':', ""));
                s.restored = Some(crate::shop::Restore { backup: e.name.clone(), backup_when: e.stamp(), before, by: Who::new("sam", "PC-A"), at: now - 20 * 60, finished: false, revision_floor: 0, generation: 1, lock: String::new() });
                let _ = crate::shop::write(&dir, &s, &lock, crate::updates::VERSION);
            }
            self.setui.shop = None;
        }
    }

    // -----------------------------------------------------------------------
    // Backups (BK1–BK7): the rules are in crate::backup and engine::shop.
    // -----------------------------------------------------------------------

    /// BK7: the Backups card: the last backup (when, which PC), where they
    /// go, Keep, the second place and Back up now. `shop`: the shop file
    /// when the Library is a shop.
    fn backups_card(&mut self, ui: &mut egui::Ui, dir: &std::path::Path, shop: Option<&crate::shop::ShopFile>) {
        let t = th();
        let (since, note, saving, restoring) = self.setui.backup_run.lock().map(|r| (r.since, r.note.clone(), r.saving, r.restoring)).unwrap_or_default();
        // Who may change Keep and the second place (SH3).
        let may = match shop {
            Some(s) if s.settings_by == crate::shop::SettingsBy::AdminPc && s.admin.pc != self.who.pc => Err(format!("Shop settings are changed only on the admin PC ({}).", s.admin.pc)),
            _ => Ok(()),
        };
        let sub = if shop.is_some() { "One zip of the shop a day, by the first PC to open the program." } else { "One zip of this PC's Library a day, kept beside it." };
        card(ui, "Backups", sub, |ui| {
            let ov = match self.setui.backups.clone() {
                Some(Ok(o)) => o,
                Some(Err(e)) => {
                    design::message(ui, Tone::Warning, &e);
                    return;
                }
                None => return,
            };
            row(ui, "Last backup", |ui| {
                if let Some(at) = since {
                    ui.spinner();
                    ui.label(RichText::new(format!("Backing up… (since {})", self.clock.shown(at)))).on_hover_text("The program takes it in the background: carry on working. Saves from other PCs wait until it's done.");
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
                } else if let Some(e) = &ov.last {
                    let hover = format!("{} — {:.1} MB. {} backup{} kept.", e.name, e.bytes as f64 / 1e6, ov.count, if ov.count == 1 { "" } else { "s" });
                    ui.label(RichText::new(format!("{} on {}", e.shown(), e.pc)).color(t.text_strong)).on_hover_text(hover);
                } else {
                    ui.label(RichText::new("None yet").color(t.text_dim));
                }
            });
            // BK12, BK13: the shop's last restore, as the shop file says,
            // whatever this window saw: running, stopped halfway (with the
            // backup that holds the Library as it was), or done.
            if let Some(r) = shop.and_then(|s| s.restored.as_ref()) {
                let state = crate::engine::shop::restore_state(dir, r);
                let (warn, line) = restore_line(r, state, &self.clock);
                row(ui, "Last restore", |ui| {
                    ui.label(RichText::new(line).size(11.5).color(if warn { t.warn_fg } else { t.text })).on_hover_text(format!("{} — restored from {} by {}. The Library as it was before is in {}.", backup_day(r), r.backup, r.by.label(), r.before));
                });
            }
            row(ui, "Folder", |ui| match &ov.folder {
                Ok(f) => {
                    ui.label(RichText::new(f.display().to_string()).monospace().size(11.5)).on_hover_text("Each backup is one zip, named by its day and the PC that took it. Other files kept here are never touched.");
                }
                Err(e) => {
                    design::message(ui, Tone::Warning, e);
                }
            });
            let mut edit = self.setui.backup_edit.clone().unwrap_or_else(|| ov.settings.clone());
            let lock_hover = may.as_ref().err().cloned();
            if let Some(reason) = &lock_hover {
                design::message(ui, Tone::Info, reason);
            }
            row(ui, "Keep", |ui| {
                ui.add_enabled_ui(may.is_ok(), |ui| {
                    let r = ui.add(egui::DragValue::new(&mut edit.keep_days).range(1..=crate::backup::MOST_KEEP).suffix(" days")).accessible_name("Backup retention in days");
                    r.on_hover_text(lock_hover.clone().unwrap_or_else(|| "Older backups are removed after each new one. The newest is always kept.".into()));
                });
            });
            row(ui, "Second place", |ui| {
                ui.add_enabled_ui(may.is_ok(), |ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut edit.second_place).desired_width(260.0).hint_text("None (e.g. \\\\nas\\Backups)")).accessible_name("Second backup folder");
                    r.on_hover_text(lock_hover.clone().unwrap_or_else(|| "Another drive or a NAS: each backup is copied there too, so a dead server doesn't take the backups with it. If it can't be reached, it's said here.".into()));
                });
            });
            let changed = edit != ov.settings;
            self.setui.backup_edit = changed.then_some(edit.clone());
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if page_button(ui, "Shop", "Back up now", since.is_none() && restoring.is_none()).on_hover_text("Take a backup now, whatever was taken today: before a big change, say.").clicked() {
                    self.start_backup(crate::backup::Why::Now);
                }
                // BK8: offered only on the admin PC, whatever the shop says
                // about who changes shop settings.
                if shop.is_some_and(|s| s.admin.pc == self.who.pc)
                    && page_button(ui, "Shop", "Restore…", since.is_none() && restoring.is_none() && ov.count > 0)
                        .on_disabled_hover_text(if ov.count == 0 { "Make a backup before restoring." } else { "Wait for the current backup or restore to finish." })
                        .on_hover_text("Put the shop back as it was in an earlier backup. The Library as it is now is kept first, as a backup named \"before restore\".")
                        .clicked()
                {
                    self.setui.restore = Some(RestoreAsk { pick: ov.all.first().map(|e| e.name.clone()), sure: false });
                }
                if let Some(at) = restoring {
                    ui.spinner();
                    ui.label(RichText::new(format!("Restoring… (since {})", self.clock.shown(at)))).on_hover_text("The Library is being put back from the backup. Other PCs wait until it's done.");
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
                }
                if changed && page_button(ui, "Shop", "Save backup settings", may.is_ok() && !saving).clicked() {
                    self.save_backup_settings(dir, &edit);
                }
                if saving {
                    ui.spinner();
                    ui.label(RichText::new("Saving…").color(t.text_dim)).on_hover_text("Waiting for the Library: another PC, or a backup, is writing to it.");
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
                }
            });
            if let Some((ok, n)) = note {
                ui.add_space(4.0);
                design::message(ui, if ok { Tone::Good } else { Tone::Warning }, &n);
            }
        });
    }

    /// BK4, BK5: save Keep and the second place: in the shop file, or this
    /// PC's settings for a PC of its own.
    /// In the background: a shop's settings wait for the write lock, which
    /// a backup can hold for a while; the card says it's saving meanwhile.
    pub(crate) fn save_backup_settings(&mut self, dir: &std::path::Path, edit: &crate::backup::Settings) {
        let run = self.setui.backup_run.clone();
        {
            let Ok(mut r) = run.lock() else { return };
            if r.saving {
                return;
            }
            r.saving = true;
        }
        let (dir, who, edit, mut own) = (dir.to_path_buf(), self.who.clone(), edit.clone(), self.cfg.backups.clone());
        std::thread::spawn(move || {
            let got = crate::engine::shop::set_backup_settings(&dir, &mut own, &who, &edit, crate::updates::VERSION);
            if let Ok(mut r) = run.lock() {
                r.saving = false;
                r.saved = Some((got, own));
            }
        });
    }

    /// Take what saving backup settings gave, once it's done (BK7): this
    /// PC's own settings go in its settings file.
    pub(crate) fn backup_settings_saved(&mut self) {
        let Some((got, own)) = self.setui.backup_run.lock().ok().and_then(|mut r| r.saved.take()) else { return };
        match got {
            Ok(in_shop) => {
                if !in_shop {
                    self.cfg.backups = own;
                    self.apply_settings(false);
                }
                self.setui.backup_edit = None;
                self.setui.shop_note = Some((true, "Saved the backup settings.".into()));
            }
            Err(e) => self.setui.shop_note = Some((false, e)),
        }
        self.setui.shop = None;
    }

    /// BK2, BK3: take a backup in the background: the day's when the program
    /// opens, or Back up now. One at a time.
    pub fn start_backup(&self, why: crate::backup::Why) {
        let run = self.setui.backup_run.clone();
        // S9: a PC newer than the shop version writes nothing in the shop:
        // no daily backup (said only when asked for one).
        if let Some(ahead) = crate::engine::shop::ahead_of_shop(&self.library_dir(), crate::updates::VERSION) {
            if why == crate::backup::Why::Now
                && let Ok(mut r) = run.lock()
            {
                r.note = Some((false, format!("No backup was taken: the shop is read-only on this PC. {ahead}")));
                r.ended += 1;
            }
            return;
        }
        {
            let Ok(mut r) = run.lock() else { return };
            if r.since.is_some() {
                return;
            }
            r.since = Some(self.clock.now());
        }
        let (dir, who, clock, own) = (self.library_dir(), self.who.clone(), self.clock.clone(), self.cfg.backups.clone());
        // S2: closing the program waits for it.
        let working = self.handoff.begin(crate::updates::Work::Backup);
        std::thread::spawn(move || {
            let _working = working;
            use crate::backup::Daily;
            let got = match why {
                crate::backup::Why::Daily => crate::backup::take(&dir, &own, &who, &clock, crate::backup::Why::Daily),
                crate::backup::Why::Now => crate::engine::shop::backup_now(&dir, &own, &who, &clock).map(Daily::Taken),
            };
            let note = match got {
                Ok(Daily::Taken(d)) => Some(backup_note(&d)),
                // Today's was there: said only when its copy to the second
                // place can't be made (BK5).
                Ok(Daily::AlreadyToday { second: Some(Err(e)), .. }) => Some((false, e)),
                Ok(Daily::AlreadyToday { .. }) => None,
                // No Library on this PC yet: nothing to back up, nothing said.
                Err(_) if why == crate::backup::Why::Daily && !dir.is_dir() => None,
                Err(e) => Some((false, e)),
            };
            if let Ok(mut r) = run.lock() {
                r.since = None;
                r.ended += 1;
                r.note = note;
            }
        });
    }
}

// ---------------------------------------------------------------------------
// Restore (BK8–BK13): the rules are in crate::backup and engine::shop.
// ---------------------------------------------------------------------------

impl App {
    /// BK8: the Restore window: the backups by date, newest first, one
    /// picked; Restore asks once more, then restores in the background.
    pub fn restore_window(&mut self, ctx: &egui::Context) {
        let Some(mut ask) = self.setui.restore.clone() else { return };
        let all = match &self.setui.backups {
            Some(Ok(o)) => o.all.clone(),
            _ => vec![],
        };
        let shop = match &self.setui.shop {
            Some(Ok(Some(st))) => st.shop.name.clone(),
            _ => String::new(),
        };
        let mut open = !crate::design::escape(ctx, "restore_window");
        let (mut go, mut cancel) = (false, false);
        design::prompt(ctx, "restore_window", "Restore a backup", 548.0).open(&mut open)
            .show(ctx, |ui| {
                design::window_body(ui);
                let selected = |name: &Option<String>| all.iter().find(|e| Some(&e.name) == name.as_ref());
                if ask.sure {
                    let Some(e) = selected(&ask.pick) else {
                        ask.sure = false;
                        return;
                    };
                    design::prompt_body(ui, |ui| {
                        ui.label(design::heading(ui, format!("Restore {shop} to {}?", e.stamp()), 16.0));
                        ui.label(design::secondary(format!("{}   ·   {}", e.pc, e.name)));
                        design::message(ui, Tone::Warning, "This replaces jobs, parts and sheets across the shop. Work saved since this backup will leave the Library on every PC. Have everyone save and close their jobs first.");
                        ui.label("A new backup called “before restore” keeps the current Library so you can undo the restore.");
                    });
                    design::actions(ui, |ui| {
                        go = design::danger(ui, "Restore the Library").clicked();
                        cancel = ui.button("Cancel").clicked();
                    });
                    return;
                }
                ui.label(design::secondary("Choose a backup. You’ll review the change before restoring anything."));
                ui.add_space(6.0);
                design::prompt_body(ui, |ui| {
                    for e in &all {
                        let source = if e.before_restore { "Before restore" } else { "Backup" };
                        let copy = if e.seq > 1 { format!("   ·   Copy {}", e.seq) } else { String::new() };
                        let detail = format!("{source}   ·   {}{copy}", e.pc);
                        let bytes = if e.bytes < 100_000 { format!("{:.1} KB", e.bytes as f64 / 1e3) } else { format!("{:.1} MB", e.bytes as f64 / 1e6) };
                        let on = ask.pick.as_ref() == Some(&e.name);
                        if design::record_with_hint(ui, &e.stamp(), &detail, &bytes, None, on, &format!("{detail}\n{}", e.name)).clicked() {
                            ask.pick = Some(e.name.clone());
                        }
                    }
                    if all.is_empty() {
                        design::message(ui, Tone::Info, "No backups are available. Check the backup folder in Settings → Shop.");
                    }
                });
                design::actions(ui, |ui| {
                    let picked = selected(&ask.pick);
                    ask.sure |= design::primary(ui, "Review restore…", picked.is_some()).on_disabled_hover_text("Select a backup first").clicked();
                    cancel = ui.button("Cancel").clicked();
                    if let Some(e) = picked { ui.label(design::secondary(e.stamp())); }
                });
            });
        if go {
            self.setui.restore = None;
            if let Some(name) = ask.pick {
                self.start_restore(&name);
            }
        } else if cancel || !open {
            self.setui.restore = None;
        } else {
            self.setui.restore = Some(ask);
        }
    }

    /// BK8: restore the backup named `name`, in the background (it zips and
    /// unpacks the whole Library). The card says how it went, and the page
    /// reads the shop and its backups again when it's done.
    pub(crate) fn start_restore(&self, name: &str) {
        let run = self.setui.backup_run.clone();
        {
            let Ok(mut r) = run.lock() else { return };
            if r.since.is_some() || r.restoring.is_some() {
                return;
            }
            r.restoring = Some(self.clock.now());
        }
        let (dir, who, clock, name) = (self.library_dir(), self.who.clone(), self.clock.clone(), name.to_string());
        // S2: closing the program waits for it.
        let working = self.handoff.begin(crate::updates::Work::Restore);
        std::thread::spawn(move || {
            let _working = working;
            let got = crate::engine::shop::restore(&dir, &name, &who, &clock, crate::updates::VERSION);
            if let Ok(mut r) = run.lock() {
                r.restoring = None;
                r.ended += 1;
                r.note = Some(restore_note(got));
            }
        });
    }
}

/// "9 Nov 09:20": the day of the backup a restore put back.
fn backup_day(r: &crate::shop::Restore) -> String {
    crate::backup::shown_stamp(&r.backup_when)
}

/// BK12, BK13: the Backups card's line for the shop's last restore, from
/// the shop file (true: a warning).
pub(crate) fn restore_line(r: &crate::shop::Restore, state: crate::engine::shop::RestoreState, clock: &crate::shared::Clock) -> (bool, String) {
    use crate::engine::shop::RestoreState::*;
    match state {
        Finished => (false, format!("Back to {}, by {}, {}", backup_day(r), r.by.pc, clock.shown(r.at))),
        Running => (false, format!("Restoring to {} on {} (since {})…", backup_day(r), r.by.pc, clock.shown(r.at))),
        Stopped => (true, format!("⚠ Restore to {} stopped halfway ({}, {}): restore its \"before restore\" backup", backup_day(r), r.by.pc, clock.shown(r.at))),
    }
}

/// BK8, BK9: what the Backups card says of a restore this PC made.
pub(crate) fn restore_note(got: Result<crate::engine::shop::RestoreDone, String>) -> (bool, String) {
    match got {
        Ok(r) => {
            let d = &r.done;
            let mut n = format!("Restored the shop to {}: {} file{} put back, {} taken out. The Library as it was is kept in {}.", d.from.shown(), d.files, if d.files == 1 { "" } else { "s" }, d.removed, d.before.name);
            let mut ok = true;
            if let Some(Err(e)) = &r.second {
                n.push_str(&format!(" {e}"));
                ok = false;
            }
            (ok, n)
        }
        Err(e) => (false, e),
    }
}

/// BK5, BK7: what the Backups card says of a backup this PC took: what it
/// is, and a second place that let it down (true: nothing did).
fn backup_note(d: &crate::backup::Done) -> (bool, String) {
    let mut n = format!("Backup taken: {}.", d.entry.name);
    let mut ok = true;
    if let Some(Err(e)) = &d.second {
        n.push_str(&format!(" {e}"));
        ok = false;
    }
    (ok, n)
}

// ---------------------------------------------------------------------------
// Updates on a PC of its own (spec #178, UP11–UP14): the check against the
// public releases, the banner, What's new and the Updates card. The rules
// are in engine::updates; the installer's calls in crate::updates. Agents
// have `shop mode=updates`; installing stays a person's choice, here.
// ---------------------------------------------------------------------------

impl App {
    /// UP11: start a check when the program opens and once a day after, and
    /// pick up its answer and a download's, never holding up the window.
    pub fn update_tick(&mut self, ctx: &egui::Context) {
        if self.setui.upd.source.is_none() {
            return;
        }
        let dir = self.library_dir();
        let h = self.handoff;
        let u = &mut self.setui.upd;
        let Some(src) = u.source.clone() else { return };
        u.follow_library(&dir, h);
        if u.checking.is_some() {
            match crate::shared::take_done(&mut u.checking) {
                Some(Ok(found)) => {
                    u.receive(found, h);
                    let (chosen, whats) = std::mem::take(&mut u.demo);
                    if whats && u.offer.is_some() {
                        u.whats_new = u.offer.clone();
                    }
                    if chosen {
                        self.update_when_closed();
                    }
                    return;
                }
                Some(Err(())) => u.found = Some(crate::updates::Found::NotChecked(crate::updates::COULDNT_CHECK.into())),
                None => ctx.request_repaint_after(std::time::Duration::from_millis(250)),
            }
        } else if u.checked_at.is_none_or(|t| t.elapsed() >= crate::updates::CHECK_EVERY) {
            u.checked_at = Some(std::time::Instant::now());
            u.checking = Some(crate::updates::check_in_background(dir, crate::library::default_dir(), src));
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        } else if let Some(t) = u.checked_at {
            // Wake for the next day's check even if nobody touches the window.
            ctx.request_repaint_after(crate::updates::CHECK_EVERY.saturating_sub(t.elapsed()));
        }
        if u.fetch.poll("download") {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    /// UP14: Update when I close: download the offered release in the
    /// background; it installs when the program closes, never before.
    fn update_when_closed(&mut self) {
        self.setui.upd.choose(crate::library::default_dir(), self.handoff);
    }

    /// UP13: the banner under the ribbon while a newer release is offered.
    pub fn update_banner(&mut self, ui: &mut egui::Ui) {
        let u = &self.setui.upd;
        let fetching = !matches!(u.fetch, Fetch::No);
        // While a chosen release downloads or waits, the banner is about it.
        let Some(o) = u.banner_release() else { return };
        if !fetching && u.later.as_deref() == Some(o.version.as_str()) {
            return;
        }
        let t = th();
        egui::Panel::top("update_banner")
            .frame(egui::Frame::new().fill(t.accent_soft).stroke(Stroke::new(1.0, t.accent_border)).inner_margin(egui::Margin::symmetric(10, 5)))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let v = &o.version;
                    let compact = ui.available_width() < 820.0;
                    if compact { ui.spacing_mut().item_spacing.x = 6.0; }
                    match &self.setui.upd.fetch {
                        Fetch::No => {
                            let version = if compact { format!("Update {v}") } else { format!("Version {v} available") };
                            ui.label(design::heading(ui, version, 13.5));
                        }
                        Fetch::Running(..) => {
                            ui.spinner();
                            ui.label(design::heading(ui, format!("Downloading {v}…"), 13.5)).on_hover_text("Installs after you close the program.");
                        }
                        Fetch::Ready(_) => {
                            design::badge(ui, Tone::Good, &format!("Version {v} ready"));
                            ui.label("Installs when you close.");
                        }
                        Fetch::Failed(_, e) => {
                            ui.add(egui::Label::new(RichText::new(e).color(t.warn_fg)).wrap());
                        }
                    }
                    if !o.machine_changes.is_empty() {
                        let change = if compact { "CNC changes · test-cut first" } else { "Machine program changes · test-cut first" };
                        design::badge(ui, Tone::Warning, change).on_hover_text(o.machine_changes.join("\n"));
                    }
                    if ui.button("What's new").clicked() {
                        self.setui.upd.whats_new = Some(o.clone());
                    }
                    if matches!(self.setui.upd.fetch, Fetch::No | Fetch::Failed(..)) {
                        let again = matches!(self.setui.upd.fetch, Fetch::Failed(..));
                        let label = if again { "Try again" } else { "Update when I close" };
                        if design::primary(ui, label, true).on_hover_text("Downloads in the background. Installs when you close the program.").clicked() {
                            self.setui.upd.fetch = Fetch::No;
                            self.update_when_closed();
                        }
                        if !again && ui.button("Later").on_hover_text("Hide until a newer version is offered or you open the program again.").clicked() {
                            self.setui.upd.later = Some(v.clone());
                        }
                    }
                });
            });
    }

    /// UP13: What's new: the release's notes, its changes to machine programs
    /// first.
    pub fn whats_new_window(&mut self, ctx: &egui::Context) {
        let Some(o) = self.setui.upd.whats_new.clone() else { return };
        let mut open = !crate::design::escape(ctx, "whats_new");
        let mut update = false;
        let mut close = false;
        design::prompt(ctx, "whats_new", format!("What's new in {}", o.version), 560.0).open(&mut open)
            .show(ctx, |ui| {
                design::window_body(ui);
                ui.label(design::secondary(format!("Installed on this PC   ·   {}", crate::updates::VERSION)));
                design::prompt_body(ui, |ui| {
                    if !o.machine_changes.is_empty() {
                        let heading = crate::engine::updates::MACHINE_SECTION;
                        let changes = o.machine_changes.join("\n• ");
                        design::message(ui, Tone::Warning, &format!("{heading}\nTest-cut before using this release on the machine.\n• {changes}"));
                    }
                    notes_text(ui, &o.notes);
                });
                // UP15: only a standalone PC may install a public release directly.
                let offered = self.setui.upd.offer.as_ref().is_some_and(|x| x.version == o.version);
                design::actions(ui, |ui| {
                    if offered && matches!(self.setui.upd.fetch, Fetch::No | Fetch::Failed(..)) {
                        update = design::primary(ui, "Update when I close", true)
                            .on_hover_text("Download now and install when you close the program.").clicked();
                    }
                    close = ui.button("Close").clicked();
                });
            });
        if close { open = false; }
        if update {
            self.setui.upd.fetch = Fetch::No;
            self.update_when_closed();
        }
        if !open || update {
            self.setui.upd.whats_new = None;
        }
    }

    /// UP11, UP14: Settings → Shop → Updates: this PC's version and the
    /// newest release.
    fn updates_card(&mut self, ui: &mut egui::Ui) {
        use crate::updates::{Found, Source};
        let t = th();
        let (mut check, mut update, mut whats) = (false, false, false);
        card(ui, "Updates", "This PC's version and the newest release.", |ui| {
            row(ui, "This PC", |ui| {
                ui.label(RichText::new(crate::updates::VERSION).strong());
            });
            let u = &self.setui.upd;
            row(ui, "Newest release", |ui| match (&u.source, &u.found) {
                (Some(Source::Off(why)), _) => {
                    ui.label(RichText::new(*why).color(t.text_dim));
                }
                _ if u.checking.is_some() => {
                    ui.spinner();
                    ui.label(RichText::new("Checking…").color(t.text_dim));
                }
                (_, Some(Found::Releases(_))) => match (&u.offer, u.newest()) {
                    (Some(_), Some(n)) => {
                        ui.label(RichText::new(n).strong().color(t.accent_fg));
                        ui.label(RichText::new("is out").color(t.text));
                    }
                    (_, n) => {
                        ui.label(cap(&crate::engine::updates::up_to_date(crate::updates::VERSION, n)));
                    }
                },
                (_, Some(Found::InShop(name))) => {
                    ui.label(RichText::new(format!("From the shop folder: {name}'s admin PC rolls out releases.")).color(t.text_dim))
                        .on_hover_text("A PC in a shop never checks GitHub: it installs the release the admin PC rolled out, from the shop folder.");
                }
                (_, Some(Found::NotChecked(e))) => {
                    // UP11: no connection is said here only: no banner, no dialog.
                    let short = if e.starts_with(crate::updates::COULDNT_CHECK) { crate::updates::COULDNT_CHECK } else { e.as_str() };
                    ui.label(RichText::new(short).color(t.warn_fg)).on_hover_text(e);
                }
                (None, None) => {
                    ui.label(RichText::new("Not checked").color(t.text_dim));
                }
                (Some(_), None) => {
                    ui.label(RichText::new("Checking…").color(t.text_dim));
                }
            });
            if let Some(o) = &u.offer {
                if !o.machine_changes.is_empty() {
                    ui.label(RichText::new(format!("⚠ It changes machine programs ({}): test-cut before using it.", o.machine_changes.len())).size(11.5).color(t.warn_fg))
                        .on_hover_text(o.machine_changes.join("\n"));
                }
                if matches!(u.fetch, Fetch::No | Fetch::Failed(..)) {
                    row(ui, "", |ui| {
                        update = page_button(ui, "Shop", "Update when I close", true).on_hover_text("Downloads it now, in the background. It installs when you close the program, never while a job is open.").clicked();
                        whats = page_button(ui, "Shop", "What's new", true).clicked();
                    });
                }
            }
            // S6: the chosen release keeps its own line; "Newest release"
            // above is the latest check's.
            match &u.fetch {
                Fetch::No => {}
                Fetch::Failed(_, e) => {
                    ui.label(RichText::new(format!("⚠ {e}")).size(11.5).color(t.warn_fg));
                }
                Fetch::Running(v, _) => {
                    ui.label(RichText::new(format!("Downloading version {v}…")).size(11.5).color(t.text_dim));
                }
                Fetch::Ready(v) => {
                    ui.label(RichText::new(format!("Version {v} installs when you close the program.")).size(11.5).color(t.ok_fg));
                }
            }
            let can_check = matches!(u.source, Some(Source::Github | Source::Fake(_))) && u.checking.is_none();
            if can_check {
                ui.add_space(4.0);
                check = page_button(ui, "Shop", "Check now", true).on_hover_text("This PC checks by itself when the program opens and once a day.").clicked();
            }
        });
        if check {
            self.setui.upd.checked_at = None;
        }
        if whats {
            self.setui.upd.whats_new = self.setui.upd.offer.clone();
        }
        if update {
            self.setui.upd.fetch = Fetch::No;
            self.update_when_closed();
        }
    }

    /// `--fake-releases=<file>` (screenshots) or `NESTPRO_FAKE_RELEASES`: a
    /// made-up release list in place of GitHub, on any system. Without one, a
    /// screenshot never checks.
    pub fn start_update_checks(&mut self, fake: Option<std::path::PathBuf>) {
        let src = crate::updates::source(fake.clone());
        if fake.is_none() && self.shot_mode_now() && src == crate::updates::Source::Github {
            return;
        }
        self.setui.upd.source = Some(src);
    }
}

/// UP13: release notes as written (UP1): headings, list lines and text.
fn notes_text(ui: &mut egui::Ui, notes: &str) {
    let t = th();
    let mut skip = false;
    for line in notes.lines() {
        let l = line.trim();
        if let Some(h) = l.strip_prefix('#') {
            let h = h.trim_start_matches('#').trim();
            // The machine-program changes are shown above, on their own.
            skip = h.eq_ignore_ascii_case(crate::engine::updates::MACHINE_SECTION);
            if !skip {
                ui.add_space(4.0);
                ui.label(design::heading(ui, h, 14.5));
            }
            continue;
        }
        if skip || l.is_empty() {
            continue;
        }
        let text = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")).map_or(l.to_string(), |e| format!("• {e}"));
        ui.add(egui::Label::new(RichText::new(text).size(13.0).color(t.text)).wrap());
    }
}

/// SH16: Settings → Shop offers Join a shop… whatever this PC's Library is:
/// no shop, a shop (joining another asks first whether to leave it, SH14),
/// or a folder that can't be reached or used (gone, or never made). Its
/// hover text for each.
pub fn join_offered(shop: &Result<Option<crate::engine::shop::Status>, String>) -> String {
    let base = "Use the shop's folder on the share, e.g. \\\\srv\\Nesting. The folder is checked first";
    match shop {
        Ok(Some(st)) => format!("Join another shop instead of {}: {base}, and this PC is asked first whether to leave {}.", st.shop.name, st.shop.name),
        Ok(None) => format!("{base}; this PC's own Library is left as it is."),
        Err(_) => format!("{base}. This PC's Library can't be reached just now, so you are asked first whether to join instead."),
    }
}

/// `--shop-demo[=…]` on the command line.
pub fn shop_demo_arg() -> Option<String> {
    std::env::args().find(|a| a == "--shop-demo" || a.starts_with("--shop-demo=")).map(|a| a.strip_prefix("--shop-demo=").unwrap_or("").to_string())
}

/// SH4: what to keep and say after this PC tried to add itself to its shop:
/// why it failed (kept for the PCs card until a try succeeds), and the note
/// for a person who pressed Add this PC. Only a record written counts:
/// `Ok(false)` (the folder was no shop when it looked) is no success.
pub fn added_note(pc: &str, r: Result<bool, String>, asked: bool) -> (Option<String>, Option<(bool, String)>) {
    match r {
        Ok(true) => (None, asked.then(|| (true, format!("{pc} is in the shop's PCs list.")))),
        Ok(false) => (None, asked.then(|| (false, format!("{pc} wasn't added: this PC's Library isn't a shop any more.")))),
        Err(e) => (Some(e), None),
    }
}

/// The temporary Library `--shop-demo` works in: `Nesting` inside a folder
/// made fresh for this run in the system's temporary folder (never one that
/// was there before, and never a real Library). Made once, the first time
/// it is asked for; None when no folder could be made.
pub fn shop_demo_dir() -> Option<std::path::PathBuf> {
    static DIR: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| new_temp_folder("nestpro-shop-demo").map(|d| d.join("Nesting"))).clone()
}

/// A folder made just now in the system's temporary folder, under a name no
/// folder had: made with create-dir, so a folder already there (another
/// run's, whatever it holds) is never used, and nothing is deleted.
pub fn new_temp_folder(stem: &str) -> Option<std::path::PathBuf> {
    // In desktop CI each process starts in a new, disposable directory.
    // Keep folder labels stable and still refuse any existing directory.
    #[cfg(feature = "ui-checks")]
    if std::env::var_os("NESTPRO_UI_FIXTURE").is_some()
        && std::env::args().any(|s| s == "--ui-review")
        && std::env::args().any(|s| s == "--screenshot")
    {
        let dir = std::path::PathBuf::from(if stem == "nestpro-shop-demo" { "Demo shop" } else { "Demo setup" });
        return std::fs::create_dir(&dir).ok().map(|_| dir);
    }
    // A test's demo shop goes in the test run's folder, deleted after the run.
    let base = if cfg!(test) { crate::testdir::run_dir().to_path_buf() } else { std::env::temp_dir() };
    for n in 0..1000u32 {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        let d = base.join(format!("{stem}-{}-{nanos:09}-{n}", std::process::id()));
        match std::fs::create_dir(&d) {
            Ok(()) => return Some(d),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

const TECHNOLOGY_TABLE: &str = "Technology table: ByStar Fiber columns";

/// Look up a code only when the machine being edited has that post.
/// Entering a code never changes the active machine or a program value.
fn switch_topic(query: &str) -> Option<(&'static str, Option<&'static str>)> {
    let query = query.trim();
    if let Some(d) = crate::bystar::switch(query) { return Some(("Post switches", Some(d.key))); }
    match query.to_lowercase().as_str() {
        "switch" | "switches" | "post switch" | "post switches" => Some(("Post switches", None)),
        "post code" | "post codes" => Some(("Post codes", None)),
        "program unit" | "program units" => Some(("Post switches", Some("program unit"))),
        "technology table" | "pierce table" => Some((TECHNOLOGY_TABLE, None)),
        _ => None,
    }
}

impl App {
    /// BV61: a ByStar Fiber laser's post: its files, every switch with its
    /// default and what this app does with it, and the technology table's
    /// ByStar Fiber columns (BV58).
    fn settings_bystar(&mut self, ui: &mut egui::Ui, k: usize, start: &str) {
        use crate::bystar::{Post, Status, PIERCES, SWITCHES};
        card(ui, "ByStar Fiber laser post", "Without post files the machine uses the post's built-in defaults. A switch changed here wins over the files.", |ui| {
            let m = &mut self.cfg.machines[k];
            file_row(ui, "Post settings (.ps1)", &mut m.bystar.ps1, ("Post settings", &["ps1", "PS1"]), start);
            file_row(ui, "Post library (.CF1)", &mut m.bystar.cf1, ("Post library", &["CF1", "cf1"]), start);
            let p = Post::load(&m.bystar);
            row(ui, "Values in use", |ui| {
                let unit = if (p.unit - 25.4).abs() < 1e-9 { "inch".to_string() } else if (p.unit - 1.0).abs() < 1e-9 { "mm".to_string() } else { format!("{} mm per unit", p.unit) };
                ui.label(RichText::new(format!("Tolerance {} mm · program unit {unit} · {} changed here", p.tol, m.bystar.set.len())).size(12.0));
            });
            if let Some(e) = &p.file_error {
                ui.label(RichText::new(format!("⚠ Can't read a post file: {e}. Programs aren't written until it reads or is cleared.")).size(11.5).color(th().warn_fg));
            }
            if ui.add_enabled(!m.bystar.set.is_empty(), egui::Button::new("Use the files' values for every switch"))
                .on_disabled_hover_text("All switches already follow the post files or built-in defaults.")
                .on_hover_text("Remove this machine’s switch overrides. The technology table stays as entered.").clicked()
            {
                m.bystar.set.clear();
            }
        });
        ui.add_space(10.0);
        self.scroll_once(ui, |s| &mut s.show_switches);
        // UX8, BV61: the filter applies to both the grouped rows and the
        // complete code list. A search also reaches ungrouped parameters.
        anchor(ui, "Post switches");
        let post = &self.cfg.machines[k].bystar;
        let p = Post::load(post);
        design::surface().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(design::heading(ui, "Post switches", 15.0));
                if design::action_link(ui, "Post codes").on_hover_text("Show the list by code with these filters.").clicked() {
                    self.setui.jump = Some("Post codes".into());
                }
                if design::action_link(ui, "Technology table").on_hover_text("Show operation mode and pierce for each quality").clicked() {
                    self.setui.jump = Some(TECHNOLOGY_TABLE.into());
                }
            });
            ui.horizontal_wrapped(|ui| {
                let width = (ui.available_width() - 126.0).clamp(142.0, 254.0);
                design::search(ui, &mut self.setui.switch_filter, "Find a switch or code", width);
                ui.checkbox(&mut self.setui.switches_changed, "Changed here")
                    .on_hover_text("Only values set on this PC, including values equal to the default.");
            });
            if self.setui.switch_filter.trim().is_empty() {
                ui.label(design::secondary("Machine CAM identifies options that use the format written by the machine maker’s software."));
            }
        });
        let query = self.setui.switch_filter.trim().to_lowercase();
        let changed = self.setui.switches_changed;
        let filtered = changed || !query.is_empty();
        let matches: std::collections::HashSet<_> = SWITCHES.iter()
            .filter(|d| (!changed || p.from.get(d.key) == Some(&"set")) && matches_switch(d, &query)).map(|d| d.key).collect();
        let unit = (!changed || post.unit.is_some()) && ["units", "program unit", "mm", "inch", "b001"].iter().any(|s| s.contains(&query));
        let also = matches.iter().any(|key| !crate::bystar::GROUPS.iter().any(|(_, _, rows)| rows.iter().any(|(k, _)| k == key)));
        if matches.is_empty() && !unit {
            design::message(ui, Tone::Info, "No matching post switches. Clear the search or turn off Changed here.");
        }
        ui.add_space(6.0);
        for (gi, (group, sub, rows)) in crate::bystar::GROUPS.iter().enumerate() {
            if !(gi == 0 && unit) && !rows.iter().any(|(key, _)| matches.contains(key)) { continue; }
            if gi == 0 && self.setui.show_own_switches {
                ui.scroll_to_cursor(Some(egui::Align::TOP));
            }
            card(ui, group, sub, |ui| {
                let m = &mut self.cfg.machines[k];
                if gi == 0 && unit {
                    // BV70: the program unit (B001 follows it).
                    row(ui, "Program unit", |ui| {
                        let inch = (p.unit - 25.4).abs() < 1e-9;
                        let mut pick: Option<Option<bool>> = None;
                        egui::ComboBox::from_id_salt(("bystar_unit", k)).width(90.0).selected_text(if inch { "inch" } else if (p.unit - 1.0).abs() < 1e-9 { "mm" } else { "other" }).show_choices(ui, |ui| {
                            if ui.selectable_label(!inch, "mm").clicked() {
                                pick = Some(Some(false));
                            }
                            if ui.selectable_label(inch, "inch").clicked() {
                                pick = Some(Some(true));
                            }
                        });
                        let from = match p.unit_from {
                            "set" => "picked here",
                            "file" => "from the post library",
                            _ => "default",
                        };
                        ui.label(RichText::new(from).size(11.5).color(th().text_dim));
                        if p.unit_from == "set" && crate::controls::mark_button(ui, "Reset unit", crate::controls::Mark::Reset, true, 23.0).on_hover_text("Use the post library's unit (else mm)").clicked() {
                            pick = Some(None);
                        }
                        if let Some(u) = pick {
                            m.bystar.set_unit(u);
                        }
                    });
                }
                for (key, label) in rows.iter() {
                    if !matches.contains(key) { continue; }
                    let Some(d) = crate::bystar::switch(key) else { continue };
                    ui.push_id(d.key, |ui| switch_row(ui, &mut m.bystar, &p, d, label));
                }
            });
            ui.add_space(8.0);
        }
        let jump = anchor(ui, "Post codes");
        let title = if filtered { format!("Matching post codes ({})", matches.len()) } else { format!("All post codes ({})", SWITCHES.len()) };
        design::surface().show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::CollapsingHeader::new(design::heading(ui, title, 14.0)).id_salt(("bystar_all", k, filtered, also))
                .default_open(filtered && also).open(jump.then_some(true)).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if design::action_link(ui, "Filter codes").on_hover_text("Find a switch or code, or show only changes made here.").clicked() {
                        self.setui.jump = Some("Post switches".into());
                    }
                    if !query.is_empty() { design::badge(ui, Tone::Info, &self.setui.switch_filter); }
                    if changed { design::badge(ui, Tone::Info, "Changed here"); }
                });
                if matches.is_empty() {
                    ui.label(design::secondary("Clear the search or turn off Changed here to see more codes."));
                    return;
                }
                ui.label(design::secondary("Written options affect the program. Changing an unsupported option can prevent export. Reset returns a local change to the file or built-in value."));
                let m = &mut self.cfg.machines[k];
                let entries = SWITCHES.iter().filter(|d| matches.contains(d.key));
                let mut find_unit = false;
                let status = |ui: &mut egui::Ui, d: &crate::bystar::SwitchDef| {
                    let (txt, tone) = match d.status {
                        Status::Built => ("Written", Tone::Neutral),
                        Status::Later => ("Unsupported", if p.changed(d.key) { Tone::Warning } else { Tone::Neutral }),
                        Status::NoEffect => ("No effect", Tone::Neutral),
                    };
                    design::badge(ui, tone, txt);
                };
                let code = |ui: &mut egui::Ui, d: &crate::bystar::SwitchDef| {
                    let ink = if p.from.get(d.key) == Some(&"set") { th().accent_fg } else { th().text_strong };
                    ui.label(RichText::new(d.key).monospace().size(12.5).color(ink)).on_hover_text(format!("{} · {}", d.what, d.rule));
                };
                if ui.available_width() < 695.0 {
                    // Narrow screens keep the value and its effect together.
                    for d in entries {
                        ui.push_id(d.key, |ui| {
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                code(ui, d);
                                status(ui, d);
                                ui.label(design::secondary(format!("Default {}", if d.default.is_empty() { "empty" } else { d.default })));
                                switch_reset(ui, &mut m.bystar, d);
                            });
                            ui.horizontal_wrapped(|ui| {
                                find_unit |= switch_value(ui, &mut m.bystar, &p, d);
                                ui.add(egui::Label::new(d.what).wrap());
                            });
                        });
                    }
                } else {
                    design::overflow(ui, "all_post_codes", |ui| {
                        let meaning_w = (ui.available_width() - 356.0).clamp(238.0, 535.0);
                        egui::Grid::new("bystar_switches").striped(true).num_columns(6).spacing([10.0, 4.0]).show(ui, |ui| {
                            grid_head(ui, ["Code", "What it does", "Value", "Default", "Effect", "Reset"], |h| RichText::new(h).strong().size(12.0));
                            for d in entries {
                                code(ui, d);
                                ui.vertical(|ui| {
                                    ui.set_width(meaning_w);
                                    ui.add(egui::Label::new(d.what).wrap().halign(egui::Align::Min));
                                });
                                ui.push_id(d.key, |ui| find_unit |= switch_value(ui, &mut m.bystar, &p, d));
                                ui.label(design::secondary(if d.default.is_empty() { "empty" } else { d.default }));
                                status(ui, d);
                                ui.push_id(("restore", d.key), |ui| switch_reset(ui, &mut m.bystar, d));
                                ui.end_row();
                            }
                        });
                    });
                }
                if find_unit {
                    self.setui.switch_filter = "program unit".into();
                    self.setui.switches_changed = false;
                    self.setui.jump = Some("Post switches".into());
                }
            });
        });
        ui.add_space(10.0);
        card(ui, TECHNOLOGY_TABLE, "Set an operation mode and pierce for each quality. The two switches control the columns independently.", |ui| {
            let m = &mut self.cfg.machines[k];
            let p = Post::load(&m.bystar);
            // BV32, BV33: these are links, not toggles. Reading the table
            // must never enable a column or alter a machine setting.
            let mut find = None;
            let stack = ui.available_width() < 480.0;
            ui.horizontal_wrapped(|ui| {
                for (key, title) in [("B015", "Operation mode"), ("B014", "Pierce")] {
                    if stack && key == "B014" { ui.end_row(); }
                    let on = p.on(key);
                    ui.horizontal(|ui| {
                        design::badge(ui, if on { Tone::Info } else { Tone::Neutral },
                            &format!("{title} table {}", if on { "on" } else { "off" }));
                        if design::named_button(ui, "Find table switch", &format!("Find {key}"))
                            .on_hover_text(format!("Show {key} in Post switches. Leave its value unchanged.")).clicked()
                        {
                            find = Some(key);
                        }
                    });
                }
            });
            if let Some(key) = find {
                self.setui.switch_filter = key.into();
                self.setui.switches_changed = false;
                self.setui.jump = Some("Post switches".into());
            }
            ui.separator();
            let wide = ui.available_width() >= 510.0;
            let show_names = ui.available_width() >= 645.0 && m.qualities.names.iter().any(|s| !s.is_empty());
            let cols = 3 + usize::from(wide) + usize::from(show_names);
            let space = if wide { 22.0 } else { 10.0 };
            egui::Grid::new(("bystar_table", cols)).striped(true).num_columns(cols).spacing([space, 4.0]).show(ui, |ui| {
                let mut heads = vec!["Quality", "Operation mode", "Pierce"];
                if wide { heads.push("Built-in table"); }
                if show_names { heads.push("Shop name"); }
                let font = design::weight(ui, 12.0);
                grid_head(ui, heads, |h| RichText::new(h).font(font.clone()).color(th().text_dim));
                for q in 0..=12usize {
                    let name = if q == 0 { "Marking".to_string() } else { format!("Quality {q}") };
                    let own = m.bystar.modes.contains_key(&(q as u8)) || m.bystar.pierces.contains_key(&(q as u8));
                    let mode = if q == 0 { 2 } else { crate::bystar::seed_mode(q) };
                    let original = format!("{mode}  ·  {}", crate::bystar::seed_pierce(q));
                    let label = if own { format!("{name} •") } else { name.clone() };
                    let ink = if own { th().accent_fg } else { th().text_strong };
                    ui.label(design::heading(ui, label, 12.5).color(ink)).on_hover_text(format!("Built-in table for {name}  ·  {original}"));
                    if q == 0 {
                        ui.label(RichText::new("2").size(12.0).color(th().text_dim));
                    } else {
                        let mut mode = p.modes[q];
                        if ui.add(egui::DragValue::new(&mut mode).range(0..=99)).accessible_name(format!("{name} operation mode")).changed() {
                            if mode == crate::bystar::seed_mode(q) {
                                m.bystar.modes.remove(&(q as u8));
                            } else {
                                m.bystar.modes.insert(q as u8, mode);
                            }
                        }
                    }
                    let cur = p.pierces[q].clone();
                    egui::ComboBox::from_id_salt(("bystar_pierce", q)).width(110.0).selected_text(if cur.is_empty() { "no pierce".to_string() } else { cur.clone() }).show_choices(ui, |ui| {
                        for o in PIERCES.iter().map(|s| s.to_string()).chain(std::iter::once(String::new())) {
                            let label = if o.is_empty() { "no pierce".to_string() } else { o.clone() };
                            if ui.selectable_label(cur == o, label).clicked() {
                                if o == crate::bystar::seed_pierce(q) {
                                    m.bystar.pierces.remove(&(q as u8));
                                } else {
                                    m.bystar.pierces.insert(q as u8, o.clone());
                                }
                            }
                        }
                    }).response.accessible_name(format!("{name} pierce"));
                    if wide { ui.label(design::secondary(original)); }
                    if show_names {
                        let label = if q == 0 { "" } else { &m.qualities.names[q - 1] };
                        let font = egui::FontId::proportional(12.5);
                        let (shown, _) = design::elide(ui, label, font, 148.0);
                        ui.label(design::secondary(shown)).on_hover_text(label);
                    }
                    ui.end_row();
                }
            });
            if !m.bystar.modes.is_empty() || !m.bystar.pierces.is_empty() {
                ui.label(design::secondary("A dot marks a local value. Set it back to the built-in value to remove the override."));
            }
        });
    }
}

fn matches_material(r: &crate::engine::materialedit::Row, query: &str) -> bool {
    use crate::engine::catalogue;
    query.is_empty()
        || r.label().to_lowercase().contains(query)
        || r.other_names.to_lowercase().contains(query)
        || catalogue::label(r.m.standard).to_lowercase().contains(query)
        || catalogue::kind_name(r.m.standard).to_lowercase().contains(query)
}

/// Search both names. The shop label can be more useful than the shorter
/// description in the complete code list.
fn matches_switch(d: &crate::bystar::SwitchDef, query: &str) -> bool {
    query.is_empty() || d.key.to_lowercase().contains(query) || d.what.to_lowercase().contains(query)
        || (d.key == "B001" && ["units", "program unit", "mm", "inch"].iter().any(|s| s.contains(query)))
        || crate::bystar::GROUPS.iter().any(|(group, _, rows)| rows.iter().any(|(key, label)| {
            *key == d.key && (group.to_lowercase().contains(query) || label.to_lowercase().contains(query))
        }))
}

/// UX8, BV61: the grouped view and full list edit the same value.
/// BV70: when the program unit sets B001, link to its controlling field.
fn switch_value(ui: &mut egui::Ui, m: &mut crate::bystar::MachinePost, p: &crate::bystar::Post, d: &crate::bystar::SwitchDef) -> bool {
    if d.key == "B001" && p.unit_from == "set" {
        let label = if p.on(d.key) { "inch · Units" } else { "mm · Units" };
        return design::named_button(ui, "Program unit source", label)
            .on_hover_text("B001 follows this machine’s program unit. Show it in Post switches.").clicked();
    }
    let warning = ui.scope_id().with(("switch_problem", d.key));
    if let Some(v) = switch_control(ui, p, d) {
        let result = m.set_switch(d.key, &v);
        let until = ui.input(|i| i.time) + 6.0;
        ui.data_mut(|data| {
            if let Err(why) = result { data.insert_temp(warning, (until, why)); }
            else { data.remove::<(f64, String)>(warning); }
        });
    }
    if let Some((until, why)) = ui.data(|data| data.get_temp::<(f64, String)>(warning))
        && let left = until - ui.input(|i| i.time) && left > 0.0
    {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left));
        ui.label(RichText::new("Value not saved").color(th().warn_fg)).on_hover_text(why);
    }
    false
}

/// Only an override needs an action. Reserve its place so resetting or
/// changing a value does not displace the next switch.
fn switch_reset(ui: &mut egui::Ui, m: &mut crate::bystar::MachinePost, d: &crate::bystar::SwitchDef) {
    if !m.set.contains_key(d.key) || (d.key == "B001" && m.unit.is_some()) {
        ui.allocate_space(egui::Vec2::splat(23.0));
        return;
    }
    let fallback = if d.default.is_empty() { "empty" } else { d.default };
    if crate::controls::mark_button(ui, "Reset to post value", crate::controls::Mark::Reset, true, 23.0)
        .accessible_name(format!("Reset {} to post value", d.key))
        .on_hover_text(format!("Reset {} to the post file’s value or the built-in default ({fallback}).", d.key)).clicked()
    {
        m.set.remove(d.key);
    }
}

/// A switch's control for its kind (BV61); the new value when changed.
fn switch_control(ui: &mut egui::Ui, p: &crate::bystar::Post, d: &crate::bystar::SwitchDef) -> Option<String> {
    use crate::bystar::Kind;
    let short = d.what.split_once(':').map_or(d.what, |(title, _)| title);
    let name = format!("{} · {short}", d.key);
    match d.kind {
        Kind::OnOff => {
            let mut on = p.on(d.key);
            let r = ui.checkbox(&mut on, "");
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, r.enabled(), on, &name));
            r.on_hover_text(d.what).changed().then(|| if on { "1" } else { "0" }.to_string())
        }
        Kind::Quality => {
            let mut q = p.num(d.key).trunc().clamp(0.0, 12.0) as i64;
            let dv = egui::DragValue::new(&mut q).range(0..=12).custom_formatter(|v, _| if v < 0.5 { "none".into() } else { format!("{v:.0}") }).custom_parser(|s| if s.trim().eq_ignore_ascii_case("none") { Some(0.0) } else { s.trim().parse().ok() });
            ui.add(dv).accessible_name(name).on_hover_text("A cut quality 1–12; none = no quality").changed().then(|| q.to_string())
        }
        Kind::Choice => {
            let mut c = p.num(d.key).round().clamp(0.0, 2.0) as i64;
            ui.add(egui::DragValue::new(&mut c).range(0..=2)).accessible_name(name).on_hover_text(d.what).changed().then(|| c.to_string())
        }
        Kind::Length | Kind::Size => {
            let unit = if (p.unit - 25.4).abs() < 1e-9 { " in" } else { " mm" };
            let mut v = p.num(d.key);
            ui.add(egui::DragValue::new(&mut v).speed(0.1).max_decimals(4).suffix(unit)).accessible_name(name).changed().then(|| crate::bystar::num(v))
        }
        Kind::Text => {
            let mut t = p.raw(d.key).to_string();
            ui.add(egui::TextEdit::singleline(&mut t).desired_width(120.0)).accessible_name(name)
                .on_hover_text("One line without quotation marks.").changed().then_some(t)
        }
    }
}

/// One switch on the grouped page (BV61): its name in shop words, its
/// control, a mark when it writes the machine maker's CAM form, its post
/// code in grey, and a reset when it is changed here.
fn switch_row(ui: &mut egui::Ui, m: &mut crate::bystar::MachinePost, p: &crate::bystar::Post, d: &crate::bystar::SwitchDef, label: &str) {
    let width = ui.available_width();
    // Leave room for the longest editor, its code and Reset. The
    // description on the left can wrap without hiding the last action.
    let left = (width * 0.57).clamp(132.0, 470.0).min((width - 211.0).max(102.0));
    let tip = format!("{} ({}, rule {})", d.what, d.key, d.rule);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(left);
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(label).size(13.0).color(th().text_strong)).wrap()).on_hover_text(&tip);
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            switch_value(ui, m, p, d);
            ui.label(RichText::new(d.key).monospace().size(11.5).color(th().text_dim)).on_hover_text(tip);
            switch_reset(ui, m, d);
            if crate::bystar::cam_form(d.key) {
                design::badge(ui, Tone::Info, "Machine CAM").on_hover_text("Writes the format used by the machine maker’s own software.");
            }
        });
    });
}
