//! The set-up (SH17–SH21): the whole window, before the program itself
//! shows, walks a new PC through how it keeps its work (start a shop, join
//! one, or this PC only), its machines and where their post files live,
//! where programs go and the backups, then lists every folder the program
//! keeps. The rules are in `engine::setup`; starting and joining a shop are
//! the first-run screen's (`startup.rs`, SH9–SH16).

use crate::engine::setup::{self, Area, PostHome, Step, Way};
use crate::settings::{Machine, Output};
use crate::startup::{Asked, FirstRun};
use crate::theme::th;
use crate::App;
use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

/// The set-up guide, for the link under the list of screens.
const GUIDE: &str = "https://github.com/KurfLabs/nestpro/blob/main/docs/shop-setup.md";
/// The widest the page's column gets.
const COLUMN: f32 = 780.0;

/// The set-up's state while it is open.
pub struct Wizard {
    pub step: Step,
    /// The Library screen: the way picked (`fr.pick`), the folder and name
    /// typed, a start or join on its way, its checks and what it answered.
    pub fr: FirstRun,
    /// The Library screen is done: settings are saved from here on (SH9),
    /// and Back stops after it (SH17).
    pub library_done: bool,
    /// The machine shown on the Machines screen.
    pub machine: usize,
    /// What the last action on a screen said: (good, words).
    pub note: Option<(bool, String)>,
    /// Where each post file was found, by its path (SH18), looked up once
    /// per path: a server name half typed can take seconds to answer.
    homes: HashMap<String, PostHome>,
    /// A post file box is being typed in (SH18): settings are neither
    /// applied nor saved until it is left, so no half-typed name is read.
    pub typing: bool,
    /// The Backups screen's values, read when it opens.
    backups: Option<BackupEdit>,
    /// The last screen's review, read when it opens.
    review: Option<Review>,
    /// Screenshots: made-up folders for this PC (never the real ones).
    roots: Option<setup::Roots>,
    /// Closed: the program opens.
    closed: bool,
}

struct BackupEdit {
    folder: Result<PathBuf, String>,
    shop: bool,
    keep: u32,
    second: String,
    saving: Option<Receiver<(Result<bool, String>, crate::backup::Settings)>>,
}

struct Review {
    library: PathBuf,
    shop: Option<crate::shop::ShopFile>,
    backups: crate::backup::Settings,
    places: Vec<setup::Place>,
    /// Each machine's name, and whether its post files are all on the
    /// server or built in (SH18).
    machines: Vec<(String, bool)>,
}

impl Wizard {
    /// A new PC's set-up, at its first screen.
    pub fn new() -> Wizard {
        Wizard { step: Step::Welcome, fr: FirstRun::default(), library_done: false, machine: 0, note: None, homes: HashMap::new(), typing: false, backups: None, review: None, roots: None, closed: false }
    }

    pub fn way(&self) -> Option<Way> {
        self.fr.pick
    }

    fn busy(&self) -> bool {
        self.fr.pending.is_some() || self.backups.as_ref().is_some_and(|b| b.saving.is_some())
    }

    /// Where post file `path` is (SH18), looked up the first time it is asked.
    fn home(&mut self, path: &str) -> PostHome {
        self.homes.entry(path.trim().to_string()).or_insert_with(|| setup::post_home(path)).clone()
    }
}

impl Default for Wizard {
    fn default() -> Self {
        Wizard::new()
    }
}

impl App {
    /// SH20: a set-up left unfinished goes on at the Machines screen, the
    /// way told from this PC's Library (a shop it is the admin PC of, another
    /// shop, or its own).
    pub fn resume_setup(&self) -> Wizard {
        let lib = self.library_dir();
        let way = match crate::shop::read(&lib) {
            Ok(s) => setup::resume_way(s.as_ref().map(|s| s.admin.pc.as_str()), &self.who.pc),
            // A Library that can't be reached just now: a shop's, unless it is
            // this PC's own default one.
            Err(_) if lib != crate::library::default_dir() => Way::Join,
            Err(_) => Way::ThisPc,
        };
        let mut wz = Wizard::new();
        wz.fr.pick = Some(way);
        wz.fr.done = Some(format!("This PC works in {}.", lib.display()));
        wz.library_done = true;
        wz.step = Step::Machines;
        wz
    }

    /// SH17: the set-up, drawn over the whole window while it is open.
    pub fn setup_window(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(mut wz) = self.wizard.take() else { return };
        self.first_run_poll(&mut wz.fr, &ctx);
        if !wz.library_done && wz.fr.done.is_some() {
            wz.library_done = true;
        }
        self.poll_backups(&mut wz, &ctx);
        wz.typing = false;
        let t = th();
        egui::Panel::left("setup_rail")
            .exact_size(286.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(t.chrome).inner_margin(egui::Margin { left: 30, right: 22, top: 30, bottom: 22 }))
            .show(ui, |ui| rail(ui, &wz));
        egui::Panel::bottom("setup_nav")
            .exact_size(76.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(t.chrome).inner_margin(egui::Margin::symmetric(0, 0)))
            .show(ui, |ui| {
                let r = ui.max_rect();
                ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, t.border));
                column(ui, |ui, _| self.setup_nav(ui, &mut wz));
            });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(t.bg)).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("setup_page").auto_shrink([false, false]).show(ui, |ui| {
                ui.add_space(44.0);
                column(ui, |ui, w| self.setup_page(ui, &mut wz, w));
                ui.add_space(36.0);
            });
        });
        if !wz.closed {
            self.wizard = Some(wz);
        }
    }

    /// The screen's own part.
    fn setup_page(&mut self, ui: &mut egui::Ui, wz: &mut Wizard, w: f32) {
        let way = wz.way();
        let steps = setup::steps(way);
        let n = steps.iter().position(|s| *s == wz.step).unwrap_or(0);
        if wz.step != Step::Welcome {
            ui.label(RichText::new(format!("STEP {} OF {}", n + 1, steps.len())).size(11.5).strong().color(th().accent_fg));
            ui.add_space(6.0);
        }
        match wz.step {
            Step::Welcome => self.page_welcome(ui, w),
            Step::Way => page_way(ui, wz, w),
            Step::Library => self.page_library(ui, wz),
            Step::Machines => self.page_machines(ui, wz, w),
            Step::Programs => self.page_programs(ui, wz),
            Step::Backups => page_backups(ui, wz),
            Step::Finish => self.page_finish(ui, wz, w),
        }
        if let Some((good, said)) = &wz.note {
            ui.add_space(12.0);
            note_box(ui, if *good { Tone::Ok } else { Tone::Warn }, said);
        }
    }

    // --- the bar at the bottom: Back, the step, Skip and the main action ---

    fn setup_nav(&mut self, ui: &mut egui::Ui, wz: &mut Wizard) {
        let way = wz.way();
        let steps = setup::steps(way);
        let busy = wz.busy();
        ui.add_space(19.0);
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 38.0), Layout::left_to_right(Align::Center), |ui| {
            let back = setup::back(way, wz.step, wz.library_done);
            if back.is_some() && wiz_secondary(ui, "Back", !busy).clicked() {
                if let Some(to) = back {
                    self.setup_go(wz, to);
                }
            }
            let n = steps.iter().position(|s| *s == wz.step).unwrap_or(0);
            ui.add_space(14.0);
            ui.label(RichText::new(format!("{} of {}", n + 1, steps.len())).size(12.5).color(th().text_dim));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.setup_primary(ui, wz);
                if busy {
                    ui.add_space(10.0);
                    ui.spinner();
                }
                // SH20: once the Library is set, the rest can wait for Settings.
                if wz.library_done && wz.step != Step::Finish && !busy {
                    ui.add_space(12.0);
                    if wiz_link(ui, "Skip the rest").on_hover_text("Open the program now. Machines, programs and backups are in Settings any time.").clicked() {
                        self.setup_close(wz, false);
                    }
                }
            });
        });
    }

    /// The screen's main button: what it does, then the next screen.
    fn setup_primary(&mut self, ui: &mut egui::Ui, wz: &mut Wizard) {
        let busy = wz.busy();
        let way = wz.way();
        match wz.step {
            Step::Welcome => {
                if wiz_primary(ui, "Get started", true).clicked() {
                    self.setup_go(wz, Step::Way);
                }
            }
            Step::Way => {
                if wiz_primary(ui, "Continue", way.is_some()).clicked() {
                    self.setup_go(wz, Step::Library);
                }
            }
            Step::Library if wz.library_done => {
                if wiz_primary(ui, "Continue", !busy).clicked() {
                    self.setup_next(wz);
                }
            }
            Step::Library => match way {
                Some(Way::Start) => {
                    let ready = !busy && !wz.fr.folder.trim().is_empty() && !wz.fr.name.trim().is_empty();
                    if let Some(Asked::MakeLibrary(d)) = wz.fr.asked().cloned() {
                        if wiz_primary(ui, "Make a Library there and start the shop", ready).clicked() {
                            self.first_run_start(&mut wz.fr, Some(d));
                        }
                    } else if wiz_primary(ui, "Start the shop", ready).clicked() {
                        self.first_run_start(&mut wz.fr, None);
                    }
                }
                Some(Way::Join) => {
                    let ready = !busy && !wz.fr.folder.trim().is_empty();
                    match wz.fr.asked() {
                        Some(Asked::Leave { name: Some(_), .. }) => {
                            if wiz_primary(ui, "Leave that shop and join", ready).clicked() {
                                self.first_run_join(&mut wz.fr, true);
                            }
                        }
                        Some(Asked::Leave { name: None, .. }) => {
                            if wiz_primary(ui, "Join this shop instead", ready).clicked() {
                                self.first_run_join(&mut wz.fr, true);
                            }
                        }
                        _ => {
                            if wiz_primary(ui, "Join the shop", ready).clicked() {
                                self.first_run_join(&mut wz.fr, false);
                            }
                        }
                    }
                }
                Some(Way::ThisPc) => {
                    if wiz_primary(ui, "Use this PC only", !busy).clicked() {
                        self.setup_this_pc(wz);
                    }
                }
                None => {}
            },
            Step::Machines | Step::Programs => {
                if wiz_primary(ui, "Continue", !busy).clicked() {
                    self.setup_next(wz);
                }
            }
            Step::Backups => {
                if wiz_primary(ui, "Save and continue", !busy && wz.backups.is_some()).clicked() {
                    self.save_setup_backups(wz);
                }
            }
            Step::Finish => {
                if wiz_primary(ui, "Start working", true).clicked() {
                    self.setup_close(wz, true);
                }
            }
        }
    }

    fn setup_next(&mut self, wz: &mut Wizard) {
        if let Some(to) = setup::next(wz.way(), wz.step) {
            self.setup_go(wz, to);
        }
    }

    /// Go to screen `to`; what a screen shows that is read from disk is read
    /// once, when it opens.
    fn setup_go(&mut self, wz: &mut Wizard, to: Step) {
        wz.step = to;
        wz.note = None;
        match to {
            Step::Programs => {
                // SH21: programs go in a folder of their own by default.
                if self.cfg.export_dir.trim().is_empty() {
                    self.cfg.export_dir = setup_documents(wz).join("Programs").display().to_string();
                }
            }
            Step::Backups => {
                let lib = self.library_dir();
                let shop = crate::shop::read(&lib).ok().flatten();
                let s = shop.as_ref().map_or_else(|| self.cfg.backups.clone(), |s| s.backups.clone());
                wz.backups = Some(BackupEdit { folder: crate::backup::folder(&lib, shop.is_some()), shop: shop.is_some(), keep: s.keep(), second: s.second_place, saving: None });
            }
            Step::Finish => {
                let lib = self.library_dir();
                let shop = crate::shop::read(&lib).ok().flatten();
                let roots = match &wz.roots {
                    Some(r) => setup::Roots { library: lib.clone(), shop: shop.is_some(), ..r.clone() },
                    None => setup::Roots::of(&lib, &crate::feedbackui::pc_dir()),
                };
                let backups = shop.as_ref().map_or_else(|| self.cfg.backups.clone(), |s| s.backups.clone());
                let machines = self.cfg.machines.iter().map(|m| (m.name.clone(), setup::post_files(m).iter().all(|(_, f)| wz.home(f).good()))).collect();
                wz.review = Some(Review { places: setup::places(&self.cfg, &roots), library: lib, shop, backups, machines });
            }
            _ => {}
        }
    }

    /// SH16: Just this PC: its Library in the default place, then the
    /// choice saved.
    fn setup_this_pc(&mut self, wz: &mut Wizard) {
        let lib = crate::library::default_dir();
        let mut save = |c: &crate::settings::AppSettings| c.save().map_err(|e| e.to_string());
        match crate::library::create(&lib).and_then(|()| self.use_library(Path::new(""), &mut save)) {
            Ok(_) => {
                wz.fr.done = Some(format!("This PC keeps its own Library, in {}.", lib.display()));
                wz.fr.refused = None;
                wz.library_done = true;
            }
            Err(e) => wz.fr.refused = Some(e),
        }
    }

    /// Close the set-up (SH20): finished, or the rest skipped. It won't
    /// open again by itself.
    fn setup_close(&mut self, wz: &mut Wizard, finished: bool) {
        // SH20: closed for good once that is saved; a save that fails is
        // said here and the set-up stays open, to try again.
        self.cfg.setup_open = false;
        if !self.shot_mode_now() {
            if let Err(e) = self.cfg.save() {
                self.cfg.setup_open = true;
                wz.note = Some((false, format!("Couldn't save this PC's settings: {e}. Nothing set up here is lost while the program is open: try again.")));
                return;
            }
        }
        wz.closed = true;
        self.status = if finished {
            "This PC is set up. Everything set up here is in Settings, any time.".into()
        } else {
            "Set-up skipped: machines, programs and backups are on the Machines & output, Folders and Shop pages of Settings.".into()
        };
    }

    // --- Welcome ---

    fn page_welcome(&mut self, ui: &mut egui::Ui, w: f32) {
        let t = th();
        ui.label(RichText::new("SHOP SET-UP").size(11.5).strong().color(t.accent_fg));
        ui.add_space(6.0);
        title(ui, "Welcome to Sheet Nesting", "Let's get this PC ready for your shop. It takes a few minutes, and everything you choose here can be changed later in Settings.");
        let items = [
            (Icon::Server, "Shop folder", "Where the shop's jobs, parts and sheet stock live: a folder on your server that every programming PC shares."),
            (Icon::Machine, "Machines & posts", "The machines you cut on, and the post files each one writes its programs with."),
            (Icon::Program, "Programs", "Where finished programs are saved for each machine, such as the folder its control reads."),
            (Icon::Backup, "Backups", "A zip of the shop's work every day, with a second copy on another drive if you like."),
        ];
        let gap = 14.0;
        let cw = ((w - gap) / 2.0).floor();
        for pair in items.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (icon, head, line) in pair {
                    feature_tile(ui, Vec2::new(cw, 104.0), *icon, head, line);
                }
            });
            ui.add_space(gap);
        }
        ui.add_space(6.0);
        crate::settings_ui::card(ui, "Have these ready", "", |ui| {
            bullet(ui, "The shop folder on the server, shared with every programming PC (e.g. \\\\srv\\Nesting). The set-up guide says how to share it.");
            bullet(ui, "Each machine's post files (.CFF, .CF1, .PS1), or the Lantek Expert install they're in.");
            bullet(ui, "The folder each machine's control reads its programs from.");
        });
        if !self.cfg.lantek_dir.is_empty() && !self.cfg.machines.is_empty() {
            ui.add_space(12.0);
            note_box(ui, Tone::Ok, &format!("Lantek Expert was found in {}: its {} machine(s) and database connection are already brought over.", self.cfg.lantek_dir, self.cfg.machines.len()));
        }
    }

    // --- the Library / shop folder ---

    fn page_library(&mut self, ui: &mut egui::Ui, wz: &mut Wizard) {
        let t = th();
        let busy = wz.busy();
        match wz.way() {
            Some(Way::Start) => {
                title(ui, "Where will the shop's work live?", "The shop folder is a shared folder on your server. Every programming PC reads and saves its jobs, parts and sheet stock there, so all of them must be able to reach it.");
                if !wz.library_done {
                    crate::settings_ui::card(ui, "Before you start, on the server", "", |ui| {
                        numbered(ui, 1, "Make a folder and share it, e.g. D:\\Nesting shared as \\\\srv\\Nesting.");
                        numbered(ui, 2, "Give the programmers' Windows group Modify rights on it, not only Write.");
                        numbered(ui, 3, "Pick it below by its \\\\server\\share path rather than a drive letter, so every PC names it the same.");
                    });
                    ui.add_space(14.0);
                }
                crate::settings_ui::card(ui, "The shop", "", |ui| {
                    ui.add_enabled_ui(!busy && !wz.library_done, |ui| {
                        folder_field(ui, "Shop folder", &mut wz.fr.folder, "\\\\srv\\Nesting", "The shop folder on the server");
                        crate::settings_ui::row(ui, "Shop name", |ui| {
                            ui.add(egui::TextEdit::singleline(&mut wz.fr.name).desired_width(240.0).hint_text("Acme").font(FontId::proportional(14.0)));
                        });
                    });
                    ui.add_space(4.0);
                    dim(ui, "This PC becomes the shop's admin PC: it rolls out updates to the other PCs and restores backups.");
                });
                if let Some(Asked::MakeLibrary(d)) = wz.fr.asked() {
                    ui.add_space(12.0);
                    note_box(ui, Tone::Info, &format!("{} holds no Library yet. Make a new, empty Library there and start the shop in it? Every PC that joins then uses that folder.", d.display()));
                }
            }
            Some(Way::Join) => {
                title(ui, "Join your shop", "Pick the shop folder your admin PC set up. The program checks the folder first, and changes nothing there unless every check passes.");
                crate::settings_ui::card(ui, "The shop folder", "", |ui| {
                    ui.add_enabled_ui(!busy && !wz.library_done, |ui| {
                        folder_field(ui, "Shop folder", &mut wz.fr.folder, "\\\\srv\\Nesting", "The shop folder on the server");
                    });
                    ui.add_space(2.0);
                    dim(ui, "Pick it by its full \\\\server\\share path. A mapped drive works too: the program uses the path behind the letter.");
                });
                if let Some(Asked::Leave { name, from }) = wz.fr.asked() {
                    ui.add_space(12.0);
                    note_box(ui, Tone::Info, &crate::startup::leave_question(name.as_deref(), from));
                }
            }
            Some(Way::ThisPc) => {
                title(ui, "This PC's Library", "Jobs, parts and sheet stock are kept on this PC only, and other PCs can't see them. You can start or join a shop later on the Shop page of Settings.");
                let lib = wz.roots.as_ref().map_or_else(crate::library::default_dir, |r| r.documents.join("Library"));
                crate::settings_ui::card(ui, "Library folder", "", |ui| {
                    ui.label(RichText::new(lib.display().to_string()).monospace().size(13.0).color(t.text_strong));
                    ui.add_space(4.0);
                    dim(ui, if wz.library_done { "Made." } else { "Made when you press Use this PC only. Another folder can be picked later on the Folders page of Settings." });
                });
            }
            None => {}
        }
        if busy {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Checking the folder… a server can take a few seconds to answer.").color(t.text_dim));
            });
        }
        if let Some(why) = &wz.fr.refused {
            ui.add_space(12.0);
            note_box(ui, Tone::Warn, why);
        }
        if let Some(done) = &wz.fr.done {
            ui.add_space(12.0);
            note_box(ui, Tone::Ok, done);
        }
        if !wz.fr.checks.is_empty() {
            ui.add_space(12.0);
            crate::settings_ui::card(ui, "Checks", "", |ui| check_rows(ui, &wz.fr.checks));
        }
    }

    // --- Machines & posts ---

    fn page_machines(&mut self, ui: &mut egui::Ui, wz: &mut Wizard, w: f32) {
        title(ui, "Machines & posts", "Add each machine you cut on: what it does, the post that writes the programs its control reads, and the post files its programs are written with.");
        ui.horizontal(|ui| {
            if wiz_secondary(ui, "Bring machines over from Lantek Expert…", true).on_hover_text("Adds the machines and the database connection of a Lantek Expert install, with their post files").clicked() {
                let before = self.cfg.machines.len();
                self.import_lantek_ui();
                let said = std::mem::take(&mut self.setui.note);
                if !said.is_empty() {
                    wz.note = Some((self.cfg.machines.len() >= before, said));
                }
                wz.homes.clear();
            }
            if wiz_secondary(ui, "+ Add a machine", true).clicked() {
                self.cfg.machines.push(Machine { name: format!("Machine {}", self.cfg.machines.len() + 1), output: crate::engine::posts::first_on(&self.cfg), ..Default::default() });
                wz.machine = self.cfg.machines.len() - 1;
            }
        });
        if !self.cfg.lantek_dir.is_empty() {
            ui.add_space(6.0);
            dim(ui, &format!("Lantek Expert install: {}", self.cfg.lantek_dir));
        }
        ui.add_space(16.0);
        if self.cfg.machines.is_empty() {
            note_box(ui, Tone::Info, "No machines yet. Bring them over from Lantek Expert, or add one.");
            return;
        }
        wz.machine = wz.machine.min(self.cfg.machines.len() - 1);
        let sel = wz.machine;
        let items: Vec<(String, String, Option<bool>)> = (0..self.cfg.machines.len())
            .map(|k| {
                let m = &self.cfg.machines[k];
                // SH18: the machine open below is looked up by its own boxes
                // once they are left; until then it is not known.
                let known: Vec<Option<bool>> = setup::post_files(m).iter().map(|(_, f)| if k == sel { wz.homes.get(f.trim()).map(PostHome::good) } else { Some(wz.home(f).good()) }).collect();
                let good = if known.contains(&Some(false)) { Some(false) } else if known.contains(&None) { None } else { Some(true) };
                (m.name.clone(), format!("{} · {}", m.kind.process(), crate::settings_ui::output_name(m.output)), good)
            })
            .collect();
        let mut picked = None;
        let mut list = |ui: &mut egui::Ui| {
            for (k, (name, sub, good)) in items.iter().enumerate() {
                if machine_tile(ui, sel == k, name, sub, *good).clicked() {
                    picked = Some(k);
                }
                ui.add_space(6.0);
            }
        };
        // The list beside the machine picked, or above it on a narrow window.
        if w >= 700.0 {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(220.0);
                    list(ui);
                });
                ui.add_space(14.0);
                ui.vertical(|ui| self.machine_card(ui, wz));
            });
        } else {
            list(ui);
            ui.add_space(8.0);
            self.machine_card(ui, wz);
        }
        if let Some(k) = picked {
            wz.machine = k;
        }
        ui.add_space(14.0);
        let shared = if wz.way() == Some(Way::Join) {
            "Each PC keeps its own list of machines for now: set up the same machines as the admin PC, picking the same post files on the server."
        } else {
            "Each PC keeps its own list of machines for now: keep the post files in a folder on the server, so every programming PC picks the same ones."
        };
        dim(ui, shared);
        dim(ui, "Post values (block numbers, units, axes), cut qualities and the gas are fine-tuned later on the Machines & output page of Settings.");
    }

    /// The machine picked on the Machines screen.
    fn machine_card(&mut self, ui: &mut egui::Ui, wz: &mut Wizard) {
        let k = wz.machine;
        // Browse… starts in the shop folder, where post files every PC can
        // read belong; on a PC of its own, in the Lantek install.
        let start = if wz.way() == Some(Way::ThisPc) { self.cfg.lantek_dir.clone() } else { self.library_dir().display().to_string() };
        let can_remove = self.cfg.machines.len() > 1;
        let mut remove = false;
        let kind_before = self.cfg.machines[k].kind;
        let posts_on: Vec<&'static crate::engine::posts::Post> = crate::engine::posts::POSTS.iter().filter(|p| crate::engine::posts::is_on(&self.cfg, p)).collect();
        let homes = &mut wz.homes;
        let mut typing = false;
        crate::settings_ui::card(ui, "Machine", "", |ui| {
            let m = &mut self.cfg.machines[k];
            crate::settings_ui::row(ui, "Name", |ui| {
                let w = (ui.available_width() - 8.0).clamp(160.0, 260.0);
                ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(w).font(FontId::proportional(14.0)));
            });
            crate::settings_ui::row(ui, "What it does", |ui| {
                egui::ComboBox::from_id_salt("setup_machine_kind").width(200.0).selected_text(m.kind.process()).show_ui(ui, |ui| {
                    for kind in crate::machine::MachineKind::ALL {
                        ui.selectable_value(&mut m.kind, kind, kind.process()).on_hover_text(kind.describe());
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.add_space(154.0);
                ui.label(RichText::new(m.kind.describe()).size(11.5).color(th().text_dim));
            });
            ui.add_space(4.0);
            // PO3: a machine picks a post that is on (Settings → Posts).
            crate::settings_ui::row(ui, "Post", |ui| {
                ui.vertical(|ui| {
                    for p in &posts_on {
                        let sel = m.unknown_post.is_empty() && m.output == p.output;
                        if ui.radio(sel, format!("{}: {}", p.name, p.writes)).clicked() {
                            m.output = p.output;
                            m.unknown_post.clear();
                        }
                    }
                });
            });
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);
            ui.label(RichText::new("Post files").size(14.0).strong().color(th().text_strong));
            ui.add_space(4.0);
            match m.output {
                Output::Iso => typing |= post_field(ui, k, "Post library", &mut m.post_lib, &["CFF", "cff", "CF1", "cf1", "CF2", "cf2"], &start, homes),
                Output::BlmSiemens => {
                    typing |= post_field(ui, k, "Post settings (.PS1)", &mut m.blm_ps1, &["PS1", "ps1"], &start, homes);
                    typing |= post_field(ui, k, "Post library (.CF1)", &mut m.blm_cf1, &["CF1", "cf1"], &start, homes);
                }
                Output::ByStar => {
                    typing |= post_field(ui, k, "Post settings (.ps1)", &mut m.bystar.ps1, &["ps1", "PS1"], &start, homes);
                    typing |= post_field(ui, k, "Post library (.CF1)", &mut m.bystar.cf1, &["CF1", "cf1"], &start, homes);
                }
                Output::Omax => dim(ui, "An OMAX machine needs no post file: each sheet is written as an .omx path file."),
            }
            // EXP2: an ISO post library this machine still names is read on
            // export too, so it can be replaced or cleared here (its box
            // stays while it is typed in, emptied or not).
            if m.output != Output::Iso && (!m.post_lib.is_empty() || ui.memory(|mem| mem.has_focus(post_box(k, "ISO post library")))) {
                typing |= post_field(ui, k, "ISO post library", &mut m.post_lib, &["CFF", "cff", "CF1", "cf1", "CF2", "cf2"], &start, homes);
            }
            if can_remove {
                ui.add_space(8.0);
                if wiz_link(ui, "Remove this machine").clicked() {
                    remove = true;
                }
            }
        });
        wz.typing = typing;
        if remove {
            self.setup_remove_machine(k);
            wz.machine = k.saturating_sub(1);
        } else if self.cfg.active_machine == k && kind_before != self.cfg.machines[k].kind {
            // MK1: the open job is cut on the machine in use.
            self.spec.machine = self.cfg.machines[k].kind;
            self.refresh();
        }
    }

    /// Remove machine `k`: the machine in use stays the same one; when it is
    /// the one removed, the one after it (or the last) takes over, and the
    /// open job is cut on that (MK1).
    fn setup_remove_machine(&mut self, k: usize) {
        self.cfg.machines.remove(k);
        let was = self.cfg.active_machine;
        if was > k {
            self.cfg.active_machine -= 1;
        }
        self.cfg.active_machine = self.cfg.active_machine.min(self.cfg.machines.len() - 1);
        if was == k {
            self.spec.machine = self.cfg.machines[self.cfg.active_machine].kind;
            self.refresh();
        }
    }

    // --- Programs ---

    fn page_programs(&mut self, ui: &mut egui::Ui, wz: &mut Wizard) {
        title(ui, "Where do programs go?", "Export CNC writes each job's programs into a folder of its own, named after the job. Point each machine at the folder its control reads, or keep one folder for all of them.");
        crate::settings_ui::card(ui, "Programs folder", "For every machine without a folder of its own.", |ui| {
            folder_field(ui, "Folder", &mut self.cfg.export_dir, "Documents\\Sheet Nesting\\Programs", "Where programs are written");
            let base = if self.cfg.export_dir.trim().is_empty() { setup_documents(wz) } else { PathBuf::from(self.cfg.export_dir.trim()) };
            example(ui, &base);
        });
        ui.add_space(14.0);
        let export = self.cfg.export_dir.clone();
        crate::settings_ui::card(ui, "Each machine", "A machine can write into the folder its control reads, e.g. a share on the machine's PC.", |ui| {
            for k in 0..self.cfg.machines.len() {
                if k > 0 {
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);
                }
                let m = &mut self.cfg.machines[k];
                ui.label(RichText::new(format!("{}  ·  {}", m.name, m.kind.process())).size(13.5).strong().color(th().text_strong));
                ui.add_space(2.0);
                let hint = if export.trim().is_empty() { "Same as the programs folder".to_string() } else { format!("Same as {}", export.trim()) };
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 130.0).clamp(160.0, 380.0);
                    ui.add(egui::TextEdit::singleline(&mut m.programs_dir).desired_width(w).hint_text(hint).font(FontId::proportional(13.5)));
                    if ui.button("Browse…").clicked() {
                        if let Some(d) = rfd::FileDialog::new().set_title("The folder this machine's programs go in").pick_folder() {
                            m.programs_dir = d.display().to_string();
                        }
                    }
                    if !m.programs_dir.is_empty() && ui.small_button("✖").on_hover_text("Use the programs folder above").clicked() {
                        m.programs_dir.clear();
                    }
                });
                let base = crate::engine::overflow::programs_base(&self.cfg, k);
                example(ui, &base);
            }
        });
        ui.add_space(10.0);
        dim(ui, "A folder that isn't there yet is made at the first Export CNC. Nothing is ever sent to a machine by itself.");
    }

    // --- Review & finish ---

    fn page_finish(&mut self, ui: &mut egui::Ui, wz: &mut Wizard, w: f32) {
        let t = th();
        title(ui, "You're all set", "Here is how this PC is set up, and every folder the program keeps with what it holds. Everything can be changed later in Settings.");
        let Some(r) = &wz.review else { return };
        let gap = 14.0;
        let cw = ((w - gap) / 2.0).floor();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            summary(ui, cw, Icon::Server, if r.shop.is_some() { "Shop" } else { "Library" }, |ui| {
                match &r.shop {
                    Some(s) => {
                        kv(ui, "Name", &s.name);
                        kv(ui, "Folder", &r.library.display().to_string());
                        kv(ui, "Admin PC", &s.admin.pc);
                    }
                    None => {
                        kv(ui, "Folder", &r.library.display().to_string());
                        kv(ui, "Shared", "No: this PC only");
                    }
                }
            });
            summary(ui, cw, Icon::Machine, "Machines", |ui| {
                for (name, good) in &r.machines {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(name).size(13.0).color(t.text));
                        tag(ui, if *good { "posts ok" } else { "check posts" }, if *good { Tone::Ok } else { Tone::Warn });
                    });
                }
            });
        });
        ui.add_space(gap);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            summary(ui, cw, Icon::Program, "Programs", |ui| {
                for k in 0..self.cfg.machines.len() {
                    kv(ui, &self.cfg.machines[k].name, &crate::engine::overflow::programs_base(&self.cfg, k).display().to_string());
                }
            });
            summary(ui, cw, Icon::Backup, "Backups", |ui| {
                kv(ui, "Keep", &format!("{} days", r.backups.keep()));
                kv(ui, "Second place", if r.backups.second_place.is_empty() { "none" } else { r.backups.second_place.as_str() });
            });
        });
        ui.add_space(24.0);
        ui.label(RichText::new("Folders the program keeps").size(18.0).strong().color(t.text_strong));
        ui.add_space(4.0);
        dim(ui, "Each is made when it is first needed; \"made when needed\" ones aren't there yet.");
        ui.add_space(10.0);
        for area in [Area::Library, Area::ThisPc, Area::Programs] {
            let list: Vec<&setup::Place> = r.places.iter().filter(|p| p.area == area).collect();
            if list.is_empty() {
                continue;
            }
            ui.label(RichText::new(area.title(r.shop.is_some()).to_uppercase()).size(11.5).strong().color(t.text_dim));
            ui.add_space(4.0);
            egui::Frame::new().fill(t.card).stroke(Stroke::new(1.0, t.border)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (i, p) in list.iter().enumerate() {
                    if i > 0 {
                        let y = ui.cursor().top();
                        ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, t.border));
                    }
                    place_row(ui, p);
                }
            });
            if area == Area::Library {
                ui.add_space(4.0);
                dim(ui, setup::LIBRARY_FILES);
            }
            ui.add_space(14.0);
        }
    }

    // --- Backups ---

    /// Save Keep and the second place (BK4, BK5) in the background: in the
    /// shop file, or this PC's settings; then the next screen.
    fn save_setup_backups(&mut self, wz: &mut Wizard) {
        let Some(b) = &mut wz.backups else { return };
        let (tx, rx) = std::sync::mpsc::channel();
        let (dir, who, mut own) = (self.library_dir(), self.who.clone(), self.cfg.backups.clone());
        let new = crate::backup::Settings { keep_days: b.keep, second_place: b.second.trim().to_string() };
        std::thread::spawn(move || {
            let got = crate::engine::shop::set_backup_settings(&dir, &mut own, &who, &new, crate::updates::VERSION);
            let _ = tx.send((got, own));
        });
        b.saving = Some(rx);
        wz.note = None;
    }

    fn poll_backups(&mut self, wz: &mut Wizard, ctx: &egui::Context) {
        let Some(b) = &mut wz.backups else { return };
        let Some(rx) = &b.saving else { return };
        match rx.try_recv() {
            Ok((got, own)) => {
                b.saving = None;
                match got {
                    Ok(in_shop) => {
                        if !in_shop {
                            self.cfg.backups = own;
                        }
                        self.setup_next(wz);
                    }
                    Err(e) => wz.note = Some((false, e)),
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(150)),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                b.saving = None;
                wz.note = Some((false, "Saving the backup settings stopped before it answered. Nothing was changed. Try again.".into()));
            }
        }
    }

    // --- screenshots ---

    /// `--first-run[=<screen>]` (screenshot runs only): the set-up at one of
    /// its screens (welcome, way, start, join, this-pc, machines, programs,
    /// backups, finish), on a made-up shop Acme in a temporary folder and
    /// made-up machines. Never a real Library, shop or folder of this PC.
    pub fn demo_setup(&mut self, what: &str) {
        let mut wz = Wizard::new();
        // Never this PC's own folders, nor a person's name.
        let home = if cfg!(windows) { PathBuf::from("%USERPROFILE%") } else { PathBuf::from("~") };
        let (docs, pc) = if cfg!(windows) {
            (home.join("Documents").join("Sheet Nesting"), home.join("AppData").join("Roaming").join("nestpro"))
        } else {
            (home.join("Documents").join("Sheet Nesting"), home.join(".config").join("nestpro"))
        };
        wz.roots = Some(setup::Roots { library: PathBuf::new(), shop: false, trials: pc.join("Trials"), pc_dir: pc, documents: docs });
        self.cfg.lantek_dir.clear();
        self.cfg.export_dir.clear();
        self.cfg.machines = vec![Machine::default()];
        let step = match what {
            "way" => {
                wz.fr.pick = Some(Way::Start);
                Step::Way
            }
            "start" => {
                wz.fr.pick = Some(Way::Start);
                wz.fr.folder = "\\\\srv\\Nesting".into();
                wz.fr.name = "Acme".into();
                Step::Library
            }
            "this-pc" => {
                wz.fr.pick = Some(Way::ThisPc);
                Step::Library
            }
            "join" | "machines" | "programs" | "finish" => {
                let Some(dir) = self.demo_acme_shop() else { return };
                wz.fr.pick = Some(Way::Join);
                wz.fr.folder = dir.display().to_string();
                let a = match crate::engine::shop::join(&wz.fr.folder, &self.library_dir(), &self.who, &self.clock, crate::updates::VERSION, false) {
                    Ok(j) => crate::startup::Answer::Joined(j),
                    Err(r) => crate::startup::Answer::Refused(r, wz.fr.folder.clone()),
                };
                self.first_run_answer(&mut wz.fr, a);
                wz.library_done = wz.fr.done.is_some();
                if what != "join" {
                    self.demo_machines(&dir);
                }
                if what == "programs" || what == "finish" {
                    self.cfg.export_dir = wz.roots.as_ref().map(|r| r.documents.join("Programs").display().to_string()).unwrap_or_default();
                    if let Some(m) = self.cfg.machines.get_mut(1) {
                        m.programs_dir = "\\\\srv\\CNC\\LC5".into();
                    }
                }
                match what {
                    "join" => Step::Library,
                    "machines" => Step::Machines,
                    "programs" => Step::Programs,
                    _ => Step::Finish,
                }
            }
            "backups" => {
                use crate::shared::Who;
                let Some(base) = crate::settings_ui::new_temp_folder("nestpro-first-run-demo") else { return };
                let dir = base.join("Nesting");
                if crate::library::create(&dir).is_err() {
                    return;
                }
                self.who = Who::new("sam", "PC-A");
                wz.fr.pick = Some(Way::Start);
                wz.fr.folder = dir.display().to_string();
                wz.fr.name = "Acme".into();
                let a = match crate::engine::shop::start_shop(&dir, "Acme", &self.who, &self.clock, crate::updates::VERSION) {
                    Ok(st) => crate::startup::Answer::Started { folder: dir.clone(), name: st.shop.name, unrecorded: st.unrecorded },
                    Err(e) => crate::startup::Answer::Failed(e),
                };
                self.first_run_answer(&mut wz.fr, a);
                wz.library_done = wz.fr.done.is_some();
                Step::Backups
            }
            _ => Step::Welcome,
        };
        self.setup_go(&mut wz, step);
        if let Some(b) = &mut wz.backups {
            b.second = "\\\\nas\\Backups".into();
        }
        self.wizard = Some(wz);
    }

    /// Screenshots: three made-up machines, one with its post in the shop
    /// folder `dir`, one whose post files aren't there, one on built-in values.
    fn demo_machines(&mut self, dir: &Path) {
        let posts = dir.join("Posts");
        let _ = std::fs::create_dir_all(&posts);
        let cff = posts.join("Laser01.CFF");
        let _ = std::fs::write(&cff, "; made-up post\n");
        self.cfg.machines = vec![
            Machine { name: "Laser 01".into(), post_lib: cff.display().to_string(), ..Default::default() },
            Machine { name: "LC5".into(), output: Output::BlmSiemens, blm_ps1: "C:\\Lantek\\Expert\\MchFiles\\PstAdi06.PS1".into(), blm_cf1: "C:\\Lantek\\Expert\\MchFiles\\PstAdi06.CF1".into(), ..Default::default() },
            Machine { name: "Plasma 01".into(), kind: crate::machine::MachineKind::Plasma, ..Default::default() },
        ];
        self.cfg.active_machine = 0;
    }
}

/// This PC's `Documents\Sheet Nesting` (made-up in a screenshot).
fn setup_documents(wz: &Wizard) -> PathBuf {
    wz.roots.as_ref().map_or_else(crate::library::documents_dir, |r| r.documents.clone())
}

// ---------------------------------------------------------------------------
// The screens that need only the set-up's own state.
// ---------------------------------------------------------------------------

fn page_way(ui: &mut egui::Ui, wz: &mut Wizard, w: f32) {
    title(ui, "How will this PC work?", "Pick how this PC keeps its jobs, parts and sheet stock. You can change it later on the Shop page of Settings.");
    let enabled = !wz.library_done && !wz.busy();
    let gap = 14.0;
    let wide = w >= 600.0;
    let size = if wide { Vec2::new(((w - 2.0 * gap) / 3.0).floor(), 236.0) } else { Vec2::new(w, 104.0) };
    let mut picked = None;
    let mut cards = |ui: &mut egui::Ui| {
        if way_card(ui, "Start a shop", Way::Start, wz.fr.pick == Some(Way::Start), size, wide, enabled) {
            picked = Some(Way::Start);
        }
        if way_card(ui, "Join a shop", Way::Join, wz.fr.pick == Some(Way::Join), size, wide, enabled) {
            picked = Some(Way::Join);
        }
        if way_card(ui, "Just this PC", Way::ThisPc, wz.fr.pick == Some(Way::ThisPc), size, wide, enabled) {
            picked = Some(Way::ThisPc);
        }
    };
    if wide {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            cards(ui);
        });
    } else {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = gap;
            cards(ui);
        });
    }
    if let Some(p) = picked {
        if wz.fr.pick != Some(p) {
            wz.fr.pick = Some(p);
            wz.fr.checks.clear();
            wz.fr.refused = None;
            wz.fr.ask = None;
        }
    }
    ui.add_space(18.0);
    dim(ui, "Not sure? Start the shop on the PC that will be its admin PC, then join it from every other programming PC.");
}

fn page_backups(ui: &mut egui::Ui, wz: &mut Wizard) {
    title(ui, "Backups", "Each day the first PC to open the program zips the whole Library into the backup folder. Keep a second copy on another drive or a NAS, so a dead server doesn't take the backups with it.");
    let busy = wz.busy();
    let Some(b) = &mut wz.backups else { return };
    crate::settings_ui::card(ui, "Daily backup", "", |ui| {
        crate::settings_ui::row(ui, "Backup folder", |ui| match &b.folder {
            Ok(f) => {
                ui.label(RichText::new(f.display().to_string()).monospace().size(12.5).color(th().text_strong));
            }
            Err(e) => {
                ui.label(RichText::new(format!("⚠ {e}")).size(12.5).color(th().warn_fg));
            }
        });
        ui.add_enabled_ui(!busy, |ui| {
            crate::settings_ui::row(ui, "Keep backups for", |ui| {
                ui.add(egui::DragValue::new(&mut b.keep).range(1..=crate::backup::MOST_KEEP).speed(0.5));
                ui.label("days");
            });
            folder_field(ui, "Second place", &mut b.second, "\\\\nas\\Backups (optional)", "Another drive or a NAS for a second copy");
        });
        ui.add_space(2.0);
        dim(ui, if b.shop { "These are the shop's settings: every PC in the shop backs up the same way." } else { "These are this PC's own settings." });
    });
}

// ---------------------------------------------------------------------------
// The list of screens on the left.
// ---------------------------------------------------------------------------

fn rail(ui: &mut egui::Ui, wz: &Wizard) {
    let t = th();
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
        draw_icon(ui.painter(), r, Icon::Logo, Color32::WHITE);
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.add_space(1.0);
            ui.label(RichText::new("Sheet Nesting").size(17.0).strong().color(t.text_strong));
            ui.label(RichText::new("Shop set-up").size(12.0).color(t.text_dim));
        });
    });
    ui.add_space(34.0);
    let way = wz.way();
    let steps = setup::steps(way);
    let at = steps.iter().position(|s| *s == wz.step).unwrap_or(0);
    for (i, s) in steps.iter().enumerate() {
        let done = i < at || (*s == Step::Library && wz.library_done);
        let now = i == at;
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 56.0), Sense::hover());
        let p = ui.painter();
        let c = Pos2::new(r.left() + 13.0, r.top() + 14.0);
        if i + 1 < steps.len() {
            p.line_segment([Pos2::new(c.x, c.y + 15.0), Pos2::new(c.x, r.bottom() + 1.0)], Stroke::new(2.0, if done { t.accent } else { t.border }));
        }
        if done {
            p.circle_filled(c, 13.0, t.accent);
            check_mark(p, c, 6.0, Color32::WHITE);
        } else if now {
            p.circle_filled(c, 13.0, t.accent_soft);
            p.circle_stroke(c, 12.0, Stroke::new(2.0, t.accent));
            p.text(c, Align2::CENTER_CENTER, (i + 1).to_string(), FontId::proportional(12.5), t.accent_fg);
        } else {
            p.circle_filled(c, 13.0, t.card);
            p.circle_stroke(c, 12.5, Stroke::new(1.0, t.control_edge));
            p.text(c, Align2::CENTER_CENTER, (i + 1).to_string(), FontId::proportional(12.5), t.text_dim);
        }
        let x = r.left() + 40.0;
        let head = if now { t.text_strong } else if done { t.text } else { t.text_dim };
        p.text(Pos2::new(x, r.top() + 4.0), Align2::LEFT_TOP, s.title(way), if now { FontId::proportional(14.5) } else { FontId::proportional(14.0) }, head);
        p.text(Pos2::new(x, r.top() + 24.0), Align2::LEFT_TOP, s.line(way), FontId::proportional(11.5), t.text_dim);
    }
    ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
        ui.label(RichText::new(format!("Version {}", crate::updates::VERSION)).size(11.0).color(t.text_dim));
        ui.hyperlink_to(RichText::new("Set-up guide").size(12.0), GUIDE);
    });
}

// ---------------------------------------------------------------------------
// Pieces of the screens.
// ---------------------------------------------------------------------------

/// A column of at most `COLUMN` points, in the middle of the space left.
fn column(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui, f32)) {
    let avail = ui.available_width();
    let w = (avail - 80.0).clamp(360.0, COLUMN);
    let side = ((avail - w) / 2.0).max(20.0);
    ui.horizontal_top(|ui| {
        ui.add_space(side);
        ui.vertical(|ui| {
            ui.set_width(w);
            body(ui, w);
        });
    });
}

fn title(ui: &mut egui::Ui, head: &str, sub: &str) {
    let t = th();
    ui.label(RichText::new(head).size(28.0).strong().color(t.text_strong));
    ui.add_space(8.0);
    ui.label(RichText::new(sub).size(14.5).color(t.text_dim));
    ui.add_space(26.0);
}

fn dim(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(th().text_dim));
}

fn bullet(ui: &mut egui::Ui, text: &str) {
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, 18.0), Sense::hover());
        ui.painter().circle_filled(Pos2::new(r.left() + 4.0, r.center().y), 2.5, th().accent);
        ui.add(egui::Label::new(RichText::new(text).size(13.0).color(th().text)).wrap());
    });
    ui.add_space(4.0);
}

fn numbered(ui: &mut egui::Ui, n: usize, text: &str) {
    let t = th();
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(26.0, 22.0), Sense::hover());
        let c = Pos2::new(r.left() + 10.0, r.center().y);
        ui.painter().circle_filled(c, 10.0, t.accent_soft);
        ui.painter().text(c, Align2::CENTER_CENTER, n.to_string(), FontId::proportional(11.5), t.accent_fg);
        ui.add(egui::Label::new(RichText::new(text).size(13.0).color(t.text)).wrap());
    });
    ui.add_space(5.0);
}

/// The kinds of message box.
#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Ok,
    Warn,
    Info,
}

fn note_box(ui: &mut egui::Ui, tone: Tone, text: &str) {
    let t = th();
    let (fill, fg, mark) = match tone {
        Tone::Ok => (t.ok_bg, t.ok_fg, "✔"),
        Tone::Warn => (t.warn_bg, t.warn_fg, "⚠"),
        Tone::Info => (t.accent_soft, t.accent_fg, "?"),
    };
    egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, fg.gamma_multiply(0.35))).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.label(RichText::new(mark).size(14.0).strong().color(fg));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(text).size(13.0).color(t.text)).wrap());
        });
    });
}

fn tag(ui: &mut egui::Ui, text: &str, tone: Tone) -> egui::Response {
    let t = th();
    let (fill, fg) = match tone {
        Tone::Ok => (t.ok_bg, t.ok_fg),
        Tone::Warn => (t.warn_bg, t.warn_fg),
        Tone::Info => (t.hover, t.text_dim),
    };
    egui::Frame::new().fill(fill).corner_radius(CornerRadius::same(9)).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
        ui.label(RichText::new(text).size(11.0).color(fg));
    })
    .response
}

/// A label, a folder box and Browse….
fn folder_field(ui: &mut egui::Ui, label: &str, folder: &mut String, hint: &str, pick_title: &str) {
    crate::settings_ui::row(ui, label, |ui| {
        let w = (ui.available_width() - 96.0).clamp(160.0, 360.0);
        ui.add(egui::TextEdit::singleline(folder).desired_width(w).hint_text(hint).font(FontId::proportional(14.0)));
        if ui.button("Browse…").clicked() {
            if let Some(d) = rfd::FileDialog::new().set_title(pick_title).pick_folder() {
                *folder = d.display().to_string();
            }
        }
    });
}

/// A post file of machine `k`: its box, Browse… and where it is (SH18),
/// looked up once the box is left (a server name half typed can take
/// seconds to answer). Gives whether the box is being typed in.
fn post_field(ui: &mut egui::Ui, k: usize, label: &str, path: &mut String, exts: &[&str], start: &str, homes: &mut HashMap<String, PostHome>) -> bool {
    let mut typing = false;
    crate::settings_ui::row(ui, label, |ui| {
        let w = (ui.available_width() - 130.0).clamp(160.0, 330.0);
        let r = ui.add(egui::TextEdit::singleline(path).id(post_box(k, label)).desired_width(w).hint_text("built-in values").font(FontId::proportional(13.0)));
        // The box's own focus, kept while the window is in the background.
        typing = ui.memory(|mem| mem.has_focus(r.id));
        if ui.button("Browse…").clicked() {
            let mut d = rfd::FileDialog::new().add_filter("Post files", exts);
            if !start.is_empty() {
                d = d.set_directory(start);
            }
            if let Some(f) = d.pick_file() {
                *path = f.display().to_string();
            }
        }
        if !path.is_empty() && ui.small_button("✖").on_hover_text("Use the built-in values").clicked() {
            path.clear();
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(154.0);
        if typing {
            tag(ui, "checked when you leave the box", Tone::Info);
            return;
        }
        let h = homes.entry(path.trim().to_string()).or_insert_with(|| setup::post_home(path)).clone();
        let tone = match h {
            PostHome::BuiltIn => Tone::Info,
            _ if h.good() => Tone::Ok,
            _ => Tone::Warn,
        };
        tag(ui, h.tag(), tone);
        ui.add(egui::Label::new(RichText::new(h.meaning()).size(11.5).color(th().text_dim)).wrap());
    });
    ui.add_space(6.0);
    typing
}

/// The box of machine `k`'s post file `label`.
fn post_box(k: usize, label: &str) -> egui::Id {
    egui::Id::new(("setup_post", k, label))
}

/// "A job's programs go in …\<job name>".
fn example(ui: &mut egui::Ui, base: &Path) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("A job's programs go in").size(11.5).color(th().text_dim));
        ui.label(RichText::new(base.join("<job name>").display().to_string()).monospace().size(11.5).color(th().text));
    });
}

fn kv(ui: &mut egui::Ui, k: &str, v: &str) {
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(96.0, 18.0), Sense::hover());
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, k, FontId::proportional(12.0), th().text_dim);
        ui.add(egui::Label::new(RichText::new(v).size(12.5).color(th().text_strong)).wrap());
    });
}

/// A card of the review, with its icon.
fn summary(ui: &mut egui::Ui, w: f32, icon: Icon, head: &str, body: impl FnOnce(&mut egui::Ui)) {
    let t = th();
    ui.vertical(|ui| {
        ui.set_width(w);
        egui::Frame::new().fill(t.card).stroke(Stroke::new(1.0, t.border)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(108.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 14.0, t.accent_soft);
                draw_icon(ui.painter(), r.shrink(6.0), icon, t.accent_fg);
                ui.label(RichText::new(head).size(14.5).strong().color(t.text_strong));
            });
            ui.add_space(6.0);
            body(ui);
        });
    });
}

/// One folder of the review: its name, what it holds, where it is, and
/// whether it is there yet.
fn place_row(ui: &mut egui::Ui, p: &setup::Place) {
    let t = th();
    ui.add_space(8.0);
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(22.0, 20.0), Sense::hover());
        draw_icon(ui.painter(), r.shrink(2.0), Icon::Folder, if p.there { t.accent_fg } else { t.text_dim });
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 132.0).max(160.0));
            ui.label(RichText::new(&p.name).size(13.5).strong().color(t.text_strong));
            ui.label(RichText::new(&p.holds).size(12.0).color(t.text));
            ui.label(RichText::new(p.path.display().to_string()).monospace().size(11.0).color(t.text_dim)).on_hover_text(format!("Made: {}", p.made));
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if p.there {
                tag(ui, "there", Tone::Ok);
            } else {
                tag(ui, "made when needed", Tone::Info).on_hover_text(format!("Made: {}", p.made));
            }
        });
    });
    ui.add_space(8.0);
}

/// Each check of a join or start, one per row, marked.
fn check_rows(ui: &mut egui::Ui, checks: &[crate::engine::shop::Check]) {
    use crate::engine::shop::Mark;
    let t = th();
    for c in checks {
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(22.0, 18.0), Sense::hover());
            let cp = Pos2::new(r.left() + 8.0, r.center().y);
            match c.mark {
                Mark::Ok => {
                    ui.painter().circle_filled(cp, 8.0, t.ok_bg);
                    check_mark(ui.painter(), cp, 4.0, t.ok_fg);
                }
                Mark::Note => {
                    ui.painter().circle_filled(cp, 8.0, t.warn_bg);
                    ui.painter().text(cp, Align2::CENTER_CENTER, "!", FontId::proportional(11.0), t.warn_fg);
                }
                Mark::No => {
                    ui.painter().circle_filled(cp, 8.0, t.warn_bg);
                    ui.painter().text(cp, Align2::CENTER_CENTER, "×", FontId::proportional(12.0), t.warn_fg);
                }
            }
            ui.add(egui::Label::new(RichText::new(&c.said).size(12.5).color(t.text)).wrap());
        });
        ui.add_space(3.0);
    }
}

/// A filled button for a screen's main action. Its label names it in
/// `engine::ops::GUI_MAP` as "setupui.rs/<label>".
fn wiz_primary(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let t = th();
    let text = RichText::new(label).size(14.0).strong().color(if enabled { Color32::WHITE } else { t.text_dim });
    let b = egui::Button::new(text).fill(if enabled { t.accent } else { t.hover }).stroke(Stroke::NONE).corner_radius(CornerRadius::same(8)).min_size(Vec2::new(150.0, 38.0));
    ui.add_enabled(enabled, b)
}

/// An outlined button; named in GUI_MAP like `wiz_primary`.
fn wiz_secondary(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let t = th();
    let b = egui::Button::new(RichText::new(label).size(13.5).color(t.text_strong)).fill(t.card).stroke(Stroke::new(1.0, t.control_edge)).corner_radius(CornerRadius::same(8)).min_size(Vec2::new(96.0, 36.0));
    ui.add_enabled(enabled, b)
}

/// A button that looks like a link; named in GUI_MAP like `wiz_primary`.
fn wiz_link(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(label).size(13.0).color(th().accent_fg)).frame(false))
}

/// One of the three ways, as a card (SH9, SH17); named in GUI_MAP by its
/// title like `wiz_primary`.
fn way_card(ui: &mut egui::Ui, title: &str, way: Way, picked: bool, size: Vec2, tall: bool, enabled: bool) -> bool {
    let t = th();
    let (r, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let hover = enabled && resp.hovered();
    let p = ui.painter();
    let fill = if picked { t.accent_soft } else if hover { t.hover } else { t.card };
    let stroke = if picked { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, if hover { t.control_edge } else { t.border }) };
    p.rect(r, CornerRadius::same(12), fill, stroke, StrokeKind::Inside);
    let icon = match way {
        Way::Start => Icon::Server,
        Way::Join => Icon::Join,
        Way::ThisPc => Icon::Pc,
    };
    let (ic, text_x, text_y, wrap) = if tall { (Pos2::new(r.left() + 46.0, r.top() + 46.0), r.left() + 22.0, r.top() + 88.0, r.width() - 44.0) } else { (Pos2::new(r.left() + 46.0, r.center().y), r.left() + 90.0, r.top() + 18.0, r.width() - 112.0) };
    p.circle_filled(ic, 26.0, if picked { t.accent } else { t.accent_soft });
    draw_icon(p, Rect::from_center_size(ic, Vec2::splat(30.0)), icon, if picked { Color32::WHITE } else { t.accent_fg });
    if picked {
        let c = Pos2::new(r.right() - 22.0, r.top() + 22.0);
        p.circle_filled(c, 10.0, t.accent);
        check_mark(p, c, 4.5, Color32::WHITE);
    }
    p.text(Pos2::new(text_x, text_y), Align2::LEFT_TOP, title, FontId::proportional(17.0), t.text_strong);
    let line = p.layout(way.words().1.to_string(), FontId::proportional(12.5), t.text, wrap);
    let line_h = line.size().y;
    p.galley(Pos2::new(text_x, text_y + 28.0), line, t.text);
    let best = p.layout(format!("Best for: {}", way.best_for()), FontId::proportional(11.5), t.text_dim, wrap);
    let y = if tall { r.bottom() - 18.0 - best.size().y } else { text_y + 34.0 + line_h };
    p.galley(Pos2::new(text_x, y), best, t.text_dim);
    let resp = resp.on_hover_text(way.words().1);
    enabled && resp.clicked()
}

/// A machine in the Machines screen's list.
fn machine_tile(ui: &mut egui::Ui, picked: bool, name: &str, sub: &str, posts_good: Option<bool>) -> egui::Response {
    let t = th();
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 58.0), Sense::click());
    let hover = resp.hovered();
    let p = ui.painter();
    p.rect(r, CornerRadius::same(10), if picked { t.accent_soft } else if hover { t.hover } else { t.card }, Stroke::new(if picked { 1.5 } else { 1.0 }, if picked { t.accent } else { t.border }), StrokeKind::Inside);
    let ic = Rect::from_center_size(Pos2::new(r.left() + 24.0, r.center().y), Vec2::splat(22.0));
    draw_icon(p, ic, Icon::Machine, if picked { t.accent_fg } else { t.text_dim });
    let (name, _) = crate::settings_ui::elide(ui, name, FontId::proportional(13.5), r.width() - 70.0);
    p.text(Pos2::new(r.left() + 46.0, r.top() + 11.0), Align2::LEFT_TOP, name, FontId::proportional(13.5), if picked { t.accent_fg } else { t.text_strong });
    p.text(Pos2::new(r.left() + 46.0, r.top() + 31.0), Align2::LEFT_TOP, sub, FontId::proportional(11.5), t.text_dim);
    let (dot, said) = match posts_good {
        Some(true) => (t.ok_fg, "Its post files are where every PC can use them"),
        Some(false) => (t.warn_fg, "Check its post files"),
        None => (t.text_dim, "Its post files are checked once their box is left"),
    };
    p.circle_filled(Pos2::new(r.right() - 14.0, r.top() + 14.0), 4.0, dot);
    resp.on_hover_text(said)
}

/// A tile of the welcome screen.
fn feature_tile(ui: &mut egui::Ui, size: Vec2, icon: Icon, head: &str, line: &str) {
    let t = th();
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect(r, CornerRadius::same(12), t.card, Stroke::new(1.0, t.border), StrokeKind::Inside);
    let c = Pos2::new(r.left() + 36.0, r.top() + 36.0);
    p.circle_filled(c, 20.0, t.accent_soft);
    draw_icon(p, Rect::from_center_size(c, Vec2::splat(22.0)), icon, t.accent_fg);
    p.text(Pos2::new(r.left() + 68.0, r.top() + 18.0), Align2::LEFT_TOP, head, FontId::proportional(15.0), t.text_strong);
    let g = p.layout(line.to_string(), FontId::proportional(12.5), t.text_dim, r.width() - 88.0);
    p.galley(Pos2::new(r.left() + 68.0, r.top() + 42.0), g, t.text_dim);
}

// ---------------------------------------------------------------------------
// Our own small line icons.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Icon {
    Logo,
    Server,
    Join,
    Pc,
    Machine,
    Program,
    Backup,
    Folder,
}

fn check_mark(p: &egui::Painter, c: Pos2, s: f32, col: Color32) {
    let pts = vec![Pos2::new(c.x - s, c.y), Pos2::new(c.x - s * 0.3, c.y + s * 0.7), Pos2::new(c.x + s, c.y - s * 0.7)];
    p.add(egui::Shape::line(pts, Stroke::new(2.0, col)));
}

fn draw_icon(p: &egui::Painter, r: Rect, icon: Icon, col: Color32) {
    let s = Stroke::new(1.6, col);
    let at = |x: f32, y: f32| Pos2::new(r.left() + x * r.width(), r.top() + y * r.height());
    let rr = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(at(x0, y0), at(x1, y1));
    match icon {
        Icon::Logo => {
            p.rect_filled(r, CornerRadius::same(9), th().accent);
            // A sheet with parts nested on it.
            let sheet = r.shrink(r.width() * 0.2);
            p.rect_stroke(sheet, CornerRadius::same(2), Stroke::new(1.5, col), StrokeKind::Middle);
            let a = |x: f32, y: f32| Pos2::new(sheet.left() + x * sheet.width(), sheet.top() + y * sheet.height());
            p.rect_filled(Rect::from_min_max(a(0.12, 0.14), a(0.52, 0.48)), CornerRadius::same(1), col);
            p.circle_filled(a(0.74, 0.32), sheet.width() * 0.15, col);
            p.rect_filled(Rect::from_min_max(a(0.12, 0.6), a(0.88, 0.86)), CornerRadius::same(1), col.gamma_multiply(0.75));
        }
        Icon::Server => {
            for k in 0..3 {
                let y0 = 0.1 + k as f32 * 0.28;
                p.rect_stroke(rr(0.12, y0, 0.88, y0 + 0.22), CornerRadius::same(2), s, StrokeKind::Middle);
                p.circle_filled(at(0.26, y0 + 0.11), 1.6, col);
                p.line_segment([at(0.5, y0 + 0.11), at(0.76, y0 + 0.11)], s);
            }
        }
        Icon::Pc => {
            p.rect_stroke(rr(0.08, 0.14, 0.92, 0.7), CornerRadius::same(2), s, StrokeKind::Middle);
            p.line_segment([at(0.5, 0.7), at(0.5, 0.84)], s);
            p.line_segment([at(0.3, 0.86), at(0.7, 0.86)], s);
        }
        Icon::Join => {
            p.rect_stroke(rr(0.02, 0.22, 0.48, 0.6), CornerRadius::same(2), s, StrokeKind::Middle);
            p.line_segment([at(0.25, 0.6), at(0.25, 0.72)], s);
            p.line_segment([at(0.14, 0.74), at(0.36, 0.74)], s);
            for k in 0..2 {
                let y0 = 0.2 + k as f32 * 0.3;
                p.rect_stroke(rr(0.64, y0, 0.98, y0 + 0.24), CornerRadius::same(2), s, StrokeKind::Middle);
                p.circle_filled(at(0.73, y0 + 0.12), 1.4, col);
            }
            p.line_segment([at(0.5, 0.41), at(0.62, 0.41)], s);
            p.add(egui::Shape::line(vec![at(0.57, 0.35), at(0.62, 0.41), at(0.57, 0.47)], s));
        }
        Icon::Machine => {
            // A cutting table: the bed, the gantry and its head.
            p.rect_stroke(rr(0.06, 0.62, 0.94, 0.86), CornerRadius::same(1), s, StrokeKind::Middle);
            p.line_segment([at(0.16, 0.62), at(0.16, 0.18)], s);
            p.line_segment([at(0.84, 0.62), at(0.84, 0.18)], s);
            p.line_segment([at(0.1, 0.18), at(0.9, 0.18)], s);
            p.rect_stroke(rr(0.42, 0.2, 0.6, 0.4), CornerRadius::same(1), s, StrokeKind::Middle);
            p.add(egui::Shape::line(vec![at(0.45, 0.4), at(0.51, 0.54), at(0.57, 0.4)], s));
        }
        Icon::Program => {
            p.add(egui::Shape::line(vec![at(0.2, 0.06), at(0.62, 0.06), at(0.82, 0.26), at(0.82, 0.94), at(0.2, 0.94), at(0.2, 0.06)], s));
            p.add(egui::Shape::line(vec![at(0.62, 0.06), at(0.62, 0.26), at(0.82, 0.26)], s));
            for (k, w) in [0.46, 0.36, 0.42].iter().enumerate() {
                let y = 0.44 + k as f32 * 0.16;
                p.line_segment([at(0.32, y), at(0.32 + w, y)], s);
            }
        }
        Icon::Backup => {
            // A circle of arrows round a box.
            let c = r.center();
            let rad = r.width() * 0.42;
            let pts: Vec<Pos2> = (0..=24).map(|i| {
                let a = std::f32::consts::PI * (0.15 + 1.6 * i as f32 / 24.0);
                Pos2::new(c.x + rad * a.cos(), c.y - rad * a.sin())
            }).collect();
            let end = *pts.last().unwrap_or(&c);
            p.add(egui::Shape::line(pts, s));
            p.add(egui::Shape::line(vec![Pos2::new(end.x - 4.0, end.y - 3.0), end, Pos2::new(end.x + 2.0, end.y - 4.5)], s));
            p.rect_stroke(Rect::from_center_size(c, Vec2::splat(r.width() * 0.3)), CornerRadius::same(1), s, StrokeKind::Middle);
        }
        Icon::Folder => {
            p.add(egui::Shape::line(vec![at(0.04, 0.86), at(0.04, 0.14), at(0.38, 0.14), at(0.48, 0.28), at(0.96, 0.28), at(0.96, 0.86), at(0.04, 0.86)], s));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SH20: finishing or skipping closes the set-up for good.
    #[test]
    fn finishing_or_skipping_closes_the_set_up_for_good() {
        for finished in [true, false] {
            let mut a = App::new(None);
            a.cfg.setup_open = true;
            let mut wz = a.resume_setup();
            a.setup_close(&mut wz, finished);
            assert!(wz.closed && !a.cfg.setup_open);
            assert!(!a.status.contains('→'), "{}", a.status);
        }
    }

    /// SH21: an empty programs folder gets Documents\Sheet Nesting\Programs;
    /// one already set is kept.
    #[test]
    fn the_programs_screen_suggests_a_folder_of_its_own_only_when_none_is_set() {
        let mut a = App::new(None);
        let mut wz = Wizard::new();
        a.cfg.export_dir.clear();
        a.setup_go(&mut wz, Step::Programs);
        assert_eq!(PathBuf::from(&a.cfg.export_dir), crate::library::documents_dir().join("Programs"));
        a.cfg.export_dir = "\\\\srv\\CNC".into();
        a.setup_go(&mut wz, Step::Programs);
        assert_eq!(a.cfg.export_dir, "\\\\srv\\CNC");
    }

    /// SH20: an unfinished set-up goes on at the Machines screen, the way
    /// told from the Library: this PC's own shop, another PC's, or none.
    #[test]
    fn an_unfinished_set_up_goes_on_at_the_machines_screen() {
        use crate::shared::{Clock, Who};
        let d = crate::testdir::TestDir::made("setup_resume");
        let lib = d.join("Nesting");
        crate::library::create(&lib).unwrap();
        let mut a = App::new(None);
        a.cfg.library_dir = lib.display().to_string();
        let wz = a.resume_setup();
        assert_eq!((wz.way(), wz.step, wz.library_done), (Some(Way::ThisPc), Step::Machines, true));
        assert_eq!(setup::back(wz.way(), wz.step, wz.library_done), None, "Back went to the Library screen");
        a.who = Who::new("sam", "PC-A");
        crate::engine::shop::start(&lib, "Acme", &a.who, &Clock::pc(), crate::updates::VERSION).unwrap();
        assert_eq!(a.resume_setup().way(), Some(Way::Start));
        a.who = Who::new("kim", "PC-B");
        assert_eq!(a.resume_setup().way(), Some(Way::Join));
        assert!(!setup::steps(a.resume_setup().way()).contains(&Step::Backups));
    }

    /// Removing a machine never changes which machine is in use, unless it
    /// is the one removed: export would write with another machine's post.
    #[test]
    fn removing_a_machine_keeps_the_machine_in_use() {
        let mut a = App::new(None);
        a.cfg.machines = ["Laser 01", "Plasma 01", "Laser 02", "Waterjet 01"].map(|n| crate::settings::Machine { name: n.into(), ..Default::default() }).to_vec();
        a.cfg.active_machine = 2;
        a.setup_remove_machine(0);
        assert_eq!(a.cfg.machine().name, "Laser 02");
        a.setup_remove_machine(1);
        assert_eq!(a.cfg.machine().name, "Waterjet 01", "the one after the machine removed takes over");
    }
}
