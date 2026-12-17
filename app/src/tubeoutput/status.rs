//! TU810. Inspect only the files chosen for this job. Closing releases the list.
use super::{App, Review, Tone, design, egui, lt8_choice, study_settings, tubelt8};
use crate::engine::{
    self,
    programstatus::{self, Report, SheetSetup},
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Default)]
pub struct Panel {
    files: Vec<PathBuf>,
    base: Option<PathBuf>,
    settings: Option<PathBuf>,
    slots: Vec<u32>,
    selected: Option<u32>,
    picker: super::presets::Picker,
    bad_preset: bool,
    profile: Option<tubelt8::Profile>,
    grade: String,
    report: Option<Report>,
    error: Option<String>,
    running: Option<Receiver<Result<Report, String>>>,
}

impl App {
    pub(crate) fn show_program_status(&mut self) {
        self.status.clear();
        self.tube_review = Some(Review::Status(Box::default()));
    }

    pub(crate) fn demo_program_status(
        &mut self,
        files: Option<&str>,
        settings: Option<&str>,
        grade: Option<String>,
        base: Option<PathBuf>,
    ) {
        let mut p = Panel {
            base,
            files: files.into_iter().flat_map(|s| s.split(';')).map(PathBuf::from).collect(),
            ..Default::default()
        };
        if let Some(file) = settings {
            p.choose(file.into());
            p.grade = grade.unwrap_or_default();
        }
        if p.error.is_none() {
            let check = p.prepare(self);
            p.finish(check.and_then(|f| f()));
        }
        self.tube_review = Some(Review::Status(Box::new(p)));
    }
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}
fn file_label(ui: &mut egui::Ui, path: &Path) {
    ui.label(design::secondary(name(path))).on_hover_text(path.display().to_string());
}

impl Panel {
    fn choose(&mut self, path: PathBuf) {
        self.bad_preset = false;
        self.picker = Default::default();
        self.selected = None;
        self.profile = None;
        self.slots.clear();
        self.grade.clear();
        self.error = None;
        self.settings = Some(path.clone());
        if path.extension().is_some_and(|s| s.eq_ignore_ascii_case("bpf")) {
            match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| engine::tubebench::slots(&b)) {
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
                Ok(slots) => self.slots = slots,
            }
            if self.slots.len() != 1 {
                return;
            }
        }
        self.select(self.slots.first().copied());
    }

    fn select(&mut self, slot: Option<u32>) {
        self.grade.clear();
        self.error = None;
        self.selected = slot;
        self.profile = None;
        let Some(path) = &self.settings else { return };
        match tubelt8::Profile::read(path, slot) {
            Ok(p) => self.profile = Some(p),
            Err(e) => self.error = Some(e),
        }
    }

    fn prepare(&self, app: &mut App) -> Result<impl FnOnce() -> Result<Report, String> + Send + use<>, String> {
        if self.bad_preset {
            return Err("Choose another preset or open a settings file to replace the unavailable preset.".into());
        }
        self.picker.verify(&app.library_dir())?;
        let target = if let Some(path) = &self.settings {
            let p = self.profile.as_ref().ok_or("Choose the LT8 machine or check the settings file.")?;
            if self.grade.is_empty() {
                return Err("Choose the LT8 material code first.".into());
            }
            p.check_travel()?;
            Some((path.clone(), p.review_target(&self.grade)?, p.choices, p.down_before.clone()))
        } else {
            None
        };
        let files = self.files.clone();
        let job = app.current_jobfile();
        let base = self.base.clone();
        let library = app.library_dir();
        let stock = app.cfg.stock.clone();
        let post = app.post.clone();
        let blm = app.blm.clone();
        let list = engine::material::current();
        Ok(move || {
            engine::material::reading_shared(list, || {
                // A file may have changed while the programmer picked the reviews.
                let selected = if let Some((path, expected, choices, travel)) = target {
                    let mut p = tubelt8::Profile::read(&path, expected.machine)?;
                    p.choices = choices;
                    p.down_before = travel;
                    if p.review_target(&expected.grade)? != expected {
                        return Err("LT8 settings changed. Select the settings file again.".into());
                    }
                    Some(expected)
                } else {
                    None
                };
                let setup = base.as_deref().map(|base| SheetSetup {
                    base,
                    library: &library,
                    stock: &stock,
                    post: &post,
                    blm: &blm,
                });
                programstatus::inspect(&job, &files, selected, setup)
            })
        })
    }

    // ui-check tube-program-status inspect_program_status_from_jobs_and_detect_a_changed_settings_file
    fn inputs(&mut self, app: &App, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Tube reviews…").on_hover_text("Select all saved reviews together.").clicked()
                && let Some(paths) = rfd::FileDialog::new().add_filter("Saved reviews", &["json", "JSON"]).pick_files()
            {
                self.files = paths;
            }
            ui.label(design::count(self.files.len(), "file"));
            for file in self.files.iter().take(3) {
                file_label(ui, file)
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("LT8 settings…").clicked()
                && let Some(path) =
                    rfd::FileDialog::new().add_filter("LT8 settings", &["bpf", "BPF", "ini", "INI"]).pick_file()
            {
                self.choose(path)
            }
            if let Some(result) = self.picker.show(ui, &app.library_dir()) {
                self.slots.clear();
                match result {
                    Ok((preset, profile)) => {
                        self.settings = Some(preset.settings);
                        self.bad_preset = false;
                        self.selected = preset.machine;
                        self.grade = preset.grade;
                        self.profile = Some(profile);
                        self.error = None;
                    }
                    Err(e) => {
                        self.picker = Default::default();
                        self.settings = None;
                        self.bad_preset = true;
                        self.selected = None;
                        self.profile = None;
                        self.grade.clear();
                        self.error = Some(e);
                    }
                }
            }
            if let Some(path) = &self.settings {
                file_label(ui, path)
            } else {
                ui.label(design::secondary("Select to check LT8 study files."));
            }
        });
        if self.slots.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                for i in 0..self.slots.len() {
                    let slot = self.slots[i];
                    if lt8_choice(ui, "Status machine", self.selected == Some(slot), format!("Machine {slot}")) {
                        self.select(Some(slot))
                    }
                }
            });
        }
        if let Some(p) = &mut self.profile {
            ui.horizontal_wrapped(|ui| {
                ui.label("Material code");
                for g in &p.grades {
                    if lt8_choice(ui, "Status grade", &self.grade == g, g.clone()) {
                        self.grade = g.clone()
                    }
                }
            });
            egui::CollapsingHeader::new("Process choices").show(ui, |ui| {
                let wall = app.tube_parts().first().map_or(1., |p| p.section.wall);
                ui.label(design::secondary(
                    "Match the study options. The examples below use the first wall thickness.",
                ));
                study_settings(ui, p, wall);
                super::transfer_field(ui, &mut p.down_before);
            });
        }
        if !app.parts.is_empty() || !app.result.sheets.is_empty() {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui.button("Sheet export…").on_hover_text("Choose the base folder above the job directory.").clicked()
                    && let Some(path) = rfd::FileDialog::new().set_directory(app.export_dir()).pick_folder()
                {
                    self.base = Some(path)
                }
                if let Some(path) = &self.base {
                    file_label(ui, path)
                } else {
                    ui.label(design::secondary("Choose the export base folder for the active sheet machine."));
                }
            });
        }
    }

    fn finish(&mut self, result: Result<Report, String>) {
        self.running = None;
        self.report = None;
        self.error = None;
        match result {
            Ok(r) => self.report = Some(r),
            Err(e) => self.error = Some(e),
        }
    }

    fn start(&mut self, app: &mut App, ctx: &egui::Context) {
        self.report = None;
        self.error = None;
        match self.prepare(app) {
            Err(e) => self.error = Some(e),
            Ok(work) => {
                let (tx, rx) = mpsc::channel();
                let ctx = ctx.clone();
                match std::thread::Builder::new().name("Program status".into()).spawn(move || {
                    let _ = tx.send(work());
                    ctx.request_repaint()
                }) {
                    Err(e) => self.error = Some(e.to_string()),
                    Ok(_) => self.running = Some(rx),
                }
            }
        }
    }

    // ui-check tube-program-status inspect_program_status_from_jobs_and_detect_a_changed_settings_file
    pub(super) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, height: f32) {
        if let Some(rx) = &self.running {
            match rx.try_recv() {
                Ok(r) => self.finish(r),
                Err(TryRecvError::Disconnected) => self.finish(Err("The check stopped. Try fewer files.".into())),
                Err(TryRecvError::Empty) => {}
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(design::heading(ui, "Program status", 19.));
            ui.label(design::secondary(&app.job_name));
        });
        if self.running.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Checking the selected files against the job…");
            });
            return;
        }
        if let Some(report) = &self.report {
            show_report(ui, report, height);
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui.button("Change selection").clicked() {
                    self.report = None
                }
                if ui.button("Check again").clicked() {
                    self.start(app, ui.ctx())
                }
            });
        } else {
            ui.label(design::secondary(
                "Choose the files to compare. Drawings count once. Only nested bars cover ordered pieces.",
            ));
            egui::ScrollArea::vertical().id_salt("program_status_setup").max_height(height + 56.).show(ui, |ui| {
                self.inputs(app, ui);
            });
            if let Some(e) = &self.error {
                design::message(ui, Tone::Warning, e)
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if design::primary(ui, "Check programs", true).clicked() {
                    self.start(app, ui.ctx())
                }
                if ui.button("Clear selection").clicked() {
                    *self = Panel::default()
                }
            });
        }
        ui.label(design::secondary(programstatus::WARNING));
    }
}

fn show_report(ui: &mut egui::Ui, r: &Report, height: f32) {
    egui::ScrollArea::vertical().id_salt("status_results").max_height(height + 66.).show(ui, |ui| {
        if r.sheets.present {
            ui.horizontal_wrapped(|ui| {
                design::badge(ui, if r.sheets.matches { Tone::Good } else { Tone::Warning }, "Sheets");
                let summary = r.sheets.summary();
                ui.label(summary.trim_start_matches("Sheets · "));
            });
            for issue in &r.sheets.issues {
                design::message(ui, Tone::Warning, issue)
            }
            for f in &r.sheets.files {
                if let Some(issue) = &f.issue {
                    ui.label(format!("{} · {issue}", f.name));
                }
            }
        }
        if !r.parts.is_empty() {
            ui.label(design::heading(
                ui,
                format!(
                    "Tube work   ·   {} ordered   ·   {}",
                    design::count(r.ordered, "piece"),
                    design::count(r.bars, "bar")
                ),
                16.,
            ));
            if let Some(e) = &r.plan_issue {
                design::message(ui, Tone::Warning, e)
            }
            for (label, c) in [("Path reviews", &r.paths), ("LT8 studies", &r.lt8)] {
                ui.horizontal_wrapped(|ui| {
                    design::badge(
                        ui,
                        if c.pieces == r.ordered && r.bars != 0 { Tone::Info } else { Tone::Neutral },
                        label,
                    );
                    ui.label(format!("{} / {} bars   ·   {} / {} pieces", c.bars.len(), r.bars, c.pieces, r.ordered));
                    if !c.designs.is_empty() {
                        ui.label(design::secondary(design::count(c.designs.len(), "individual drawing")));
                    }
                    if !c.missing_bars.is_empty() {
                        let first = c.missing_bars.iter().take(8).map(|n| n.to_string()).collect::<Vec<_>>().join(", ");
                        let noun = if c.missing_bars.len() == 1 { "bar" } else { "bars" };
                        let more = if c.missing_bars.len() > 8 { "…" } else { "" };
                        design::badge(ui, Tone::Warning, &format!("Missing {noun} {first}{more}"));
                    }
                });
            }
            if let Some(t) = &r.target {
                ui.label(design::secondary(format!(
                    "LT8 {}   ·   {}   ·   Settings {}   ·   {} with checked packages",
                    t.software,
                    t.grade,
                    &t.settings_sha256[..12],
                    design::count(r.package_bars.len(), "bar")
                )));
            }
            ui.separator();
            egui::Grid::new("program_status_pieces").striped(true).spacing([20., 5.]).show(ui, |ui| {
                for h in ["Tube part", "Order", "In path reviews", "In LT8 studies"] {
                    ui.strong(h);
                }
                ui.end_row();
                for p in &r.parts {
                    ui.label(format!("{}   {}", p.part, p.name));
                    ui.label(p.ordered.to_string());
                    ui.label(p.path_pieces.to_string());
                    ui.label(p.lt8_pieces.to_string());
                    ui.end_row();
                }
            });
        }
        if !r.files.is_empty() {
            ui.separator();
            ui.label(design::heading(ui, "Selected reviews", 15.));
            for f in &r.files {
                ui.horizontal_wrapped(|ui| {
                    let issue = f
                        .record
                        .as_ref()
                        .and_then(|rec| rec.diagnostics.as_ref())
                        .is_some_and(|d| d.notices > 0 || !d.issues.is_empty());
                    let tone = if f.status == "current" && !issue { Tone::Good } else { Tone::Warning };
                    design::badge(ui, tone, f.status);
                    file_label(ui, &f.file);
                    if let Some(rec) = &f.record {
                        ui.label(rec.label());
                    }
                    ui.label(&f.message);
                });
                if let Some(d) = f.record.as_ref().and_then(|r| r.diagnostics.as_ref()) {
                    if d.notices > 0 {
                        design::message(
                            ui,
                            Tone::Warning,
                            &format!("{} in the saved study.", design::count(d.notices, "notice")),
                        )
                    }
                    for issue in &d.issues {
                        design::message(ui, Tone::Warning, issue)
                    }
                }
            }
        }
        if r.parts.is_empty() && !r.sheets.present {
            ui.label("No sheet or tube work in this job.");
        }
    });
}
