//! TU32–TU34: save the bar nest with the job and review paths before writing.
use crate::design::{self, Tone};
use crate::engine::tubebpx;
use crate::{
    App, Screen, Tab,
    engine::{
        bars,
        tube::fmt,
        tubelt8,
        tubeplan::{self, Plan, Target},
    },
    theme::th,
    ui_parts::{Icon, ribbon_button, ribbon_group},
};
use eframe::egui;
use std::path::{Path, PathBuf};

mod bpx;
mod barcheck;
mod drawing;
mod exchange;
mod prepared;
pub(crate) mod presets;
mod ends;
mod fresh;
mod head;
mod matrix;
mod path;
mod playback;
mod setup;
mod rebuild;
mod offsets;
mod step;
mod stock;
mod status;
mod target;

#[derive(Clone, Copy)]
pub enum TargetUse {
    Program,
    Study(Target),
    Inspect,
}

pub enum Review {
    Status(Box<status::Panel>),
    ReadingSet(matrix::Reading),
    Coverage(Box<matrix::Panel>),
    CheckTarget(Box<tubelt8::target::Report>),
    CheckingCam(std::sync::mpsc::Receiver<Result<tubelt8::Review, String>>),
    ReadingStep(std::sync::mpsc::Receiver<Result<Box<step::Form>, String>>),
    Step(Box<step::Form>),
    StepError(String),
    Native(tubeplan::Review, usize),
    Presets(Box<presets::Manager>, Target),
    Section(Box<crate::engine::tube::stock::Review>, usize, Option<usize>),
    SavedNest(Box<tubebpx::Review>, usize),
    Design(Box<crate::engine::tubebench::design::Report>),
    Lt8(Box<tubeplan::Lt8Review>, usize, path::Cursor, CopyForm),
    Targets(PathBuf, Vec<u32>, TargetUse),
    Material(Box<tubelt8::Profile>, Target),
    Study(Box<tubelt8::Review>, usize, usize, path::Cursor),
    Problem(String),
}

// ui-check tube-program choose_tools_by_code_and_see_the_result_in_the_post
pub(crate) fn lt8_choice(ui: &mut egui::Ui, label: &str, selected: bool, text: String) -> bool {
    ui.selectable_label(selected, text).on_hover_text(label).clicked()
}

impl App {
    pub(crate) fn bar_plan(&self) -> Option<&Plan> {
        self.jobs.get(self.cur_job)?.bar_plan.as_deref()
    }

    pub fn bar_settings(&self) -> Option<&bars::Settings> {
        self.bar_plan().map(|p| &p.settings)
    }

    pub fn bar_layout(&self) -> Result<&[bars::Bar], String> {
        if let Some(e) = &self.bar_error {
            return Err(e.clone());
        }
        self.bar_plan().map(|p| p.bars.as_slice()).ok_or_else(|| tubeplan::NO_PLAN.into())
    }

    pub fn reset_bars(&mut self) {
        self.bars_ui = Default::default();
        self.recheck_bars();
    }

    pub fn recheck_bars(&mut self) {
        self.tube_review = None;
        self.bar_error = self.bar_plan().and_then(|p| p.check(self.tube_parts()).err());
    }

    pub fn nest_bars(&mut self, settings: bars::Settings) {
        if self.read_only().is_some() || self.cur_job >= self.jobs.len() {
            self.status = "Open an editable job to nest bars.".into();
            return;
        }
        match Plan::new(self.tube_parts(), settings) {
            Ok(plan) => {
                let n = plan.bars.len();
                if self.bar_plan() != Some(&plan) {
                    self.checkpoint();
                    self.jobs[self.cur_job].bar_plan = Some(plan);
                }
                self.tube_review = None;
                self.bar_error = None;
                self.bars_ui.selected = 0;
                self.status = format!(
                    "Nested {} on {}.",
                    design::count(self.job_work().tube_pieces, "piece"),
                    design::count(n, "bar")
                );
            }
            Err(e) => self.status = e,
        }
    }

    // ui-check tube-bar-review inspect_bar_links_open_the_package_for_each_placement
    pub fn tube_program_buttons(&mut self, ui: &mut egui::Ui, part: Option<usize>) {
        ribbon_group(ui, "Programming", |ui| {
            if self.screen == Screen::Part3D
                && ribbon_button(ui, Icon::Import, "Import\nSTEP", false, true, "Review a solid as an editable tube, angle or channel").clicked()
            {
                self.choose_step_part(ui.ctx());
            }
            let hint = "Review one copy of the selected design without nesting";
            if ribbon_button(ui, Icon::Program, "Create part\nprogram", false, part.is_some(), hint).clicked() {
                self.create_tube_program(part, None);
            }
            let hint = "Nest all ordered tube pieces and create bar programs";
            if ribbon_button(ui, Icon::Bars, "Open\nbars", false, true, hint).clicked() {
                self.screen = Screen::Bars;
                self.tab = Tab::Home;
            }
            let hint =
                "Regenerate and compare the LT8 programs and tables using the BPF's own CAM and machine settings";
            if ribbon_button(ui, Icon::Folder, "LT8 from\nBPF", false, true, hint).clicked()
                && let Some(path) =
                    rfd::FileDialog::new().add_filter("Tube part with LT8 settings", &["bpf", "BPF"]).pick_file()
            {
                self.status.clear();
                self.tube_review = Some(Review::open_lt8(&path));
            }
            let hint = "Inspect LT8 stock, material, hardware and tool tables before choosing a drawing";
            if ribbon_button(ui, Icon::Gear, "LT8\ntarget", false, true, hint).clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("LT8 settings", &["ini", "INI", "bpf", "BPF"]).pick_file()
            {
                self.status.clear();
                self.tube_review = Some(Review::open_target(&path));
            }
            let hint = "Check a BPF folder by stock section, target and operation. Count distinct LT8 examples.";
            if ribbon_button(ui, Icon::Folder, "LT8\ncoverage", false, true, hint).clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                self.status.clear();
                self.tube_review = Some(matrix::Reading::start(dir, ui.ctx()));
            }
            let hint = "Inspect the saved ArTube preview, dimensions and CAM projects";
            if ribbon_button(ui, Icon::Import, "Check\ndesign", false, true, hint).clicked()
                && let Some(path) = drawing::choose()
            {
                self.status.clear();
                self.tube_review = Some(Review::open_design(&path));
            }
            let hint = "Check a saved BPX layout, its bar lengths and piece counts";
            if ribbon_button(ui, Icon::Bars, "Check bar\nnest", false, true, hint).clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("Saved bar nest", &["bpx", "BPX"]).pick_file()
            {
                self.status.clear();
                self.tube_review = Some(Review::open_nest(&path));
            }
        });
    }

    pub fn create_tube_program(&mut self, part: Option<usize>, bar: Option<usize>) {
        self.status.clear();
        let target = if let Some(i) = part {
            Target::Part(i)
        } else if let Some(i) = bar {
            Target::Bar(i)
        } else {
            Target::All
        };
        let result = if part.is_none() && self.bars_draft_changed() {
            Err("Nest bars with the new settings before creating a program.".into())
        } else {
            tubeplan::Review::make(&self.job_name, self.tube_parts(), self.bar_plan(), target)
        };
        self.tube_review = Some(result.map_or_else(Review::Problem, |r| Review::Native(r, 0)));
    }

    // ui-check tube-bar-review inspect_bar_links_open_the_package_for_each_placement
    pub fn tube_review_window(&mut self, ctx: &egui::Context) {
        let Some(mut review) = self.tube_review.take() else { return };
        if let Review::ReadingSet(scan) = &mut review && let Some(result) = scan.poll() {
            review = result;
        }
        if let Review::ReadingStep(rx) = &review {
            match rx.try_recv() {
                Ok(item) => review = item.map_or_else(Review::StepError, Review::Step),
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(_) => review = Review::StepError("STEP review stopped before the solid was checked.".into()),
            }
        }
        if let Review::CheckingCam(rx) = &review {
            match rx.try_recv() {
                Ok(result) => review = Review::study(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(_) => review = Review::Problem("CAM review stopped before the program was checked.".into()),
            }
        }
        let mut close = false;
        let mut next = None;
        let modal = egui::Modal::new(egui::Id::unique("tube_program_review")).show(ctx, |ui| {
            design::window_body(ui);
            let size = ctx.content_rect().size();
            ui.set_width((size.x - 70.0).clamp(260.0, 790.0));
            let height = (size.y - 348.0).clamp(90.0, 402.0);
            match &mut review {
                Review::Status(panel) => panel.show(self, ui, height),
                Review::ReadingSet(scan) => scan.show(ui),
                Review::Coverage(panel) => next = panel.show(ui, height),
                Review::CheckingCam(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Reading the new CAM and comparing LT8 programs…");
                    });
                }
                Review::ReadingStep(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Checking STEP faces and openings…");
                    });
                }
                Review::StepError(e) => {
                    ui.label(design::heading(ui, "Check the STEP solid", 19.));
                    design::message(ui, Tone::Warning, e);
                    ui.label("The job is unchanged.");
                }
                Review::Step(form) => form.show(self, ui, height),
                Review::Section(r, selected, edge) => stock::show(ui, r, selected, edge, height),
                Review::Problem(e) => {
                    ui.label(design::heading(ui, "Check the tube program", 19.0));
                    design::message(ui, Tone::Warning, e);
                }
                Review::Design(r) => drawing::show(ui, r, height + 56.),
                Review::SavedNest(r, index) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(design::heading(ui, format!("Bar nest  ·  {}", r.source), 18.0));
                        design::badge(ui, Tone::Good, "Lengths and quantities match");
                    });
                    ui.horizontal_wrapped(|ui| {
                        if r.patterns.len() > 1 {
                            if ui.add_enabled_ui(*index > 0, |ui| ui.button("Previous layout").clicked()).inner {
                                *index -= 1;
                            }
                            if ui
                                .add_enabled_ui(*index + 1 < r.patterns.len(), |ui| ui.button("Next layout").clicked())
                                .inner
                            {
                                *index += 1;
                            }
                        }
                        ui.label(format!(
                            "Layout {} of {}  ·  {} bars  ·  {} pieces in the order",
                            *index + 1,
                            r.patterns.len(),
                            r.bars,
                            r.pieces
                        ));
                    });
                    bpx::layout(ui, r, *index, height);
                    design::message(ui, Tone::Warning, r.warning);
                }
                Review::CheckTarget(r) => target::catalogue(ui, r, height),
                Review::Targets(path, targets, target) => {
                    ui.label(design::heading(ui, "Choose the LT8 settings to review", 19.0));
                    ui.label(design::secondary("Each target has separate settings and reference programs."));
                    egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                        for &slot in targets.iter() {
                            if lt8_choice(ui, "LT8 machine", false, format!("Machine {slot}")) {
                                next = Some(Review::load_lt8(path, Some(slot), *target));
                            }
                        }
                    });
                }
                Review::Presets(panel, target) => {
                    let part = match *target {
                        Target::Part(i) => self.tube_parts().get(i),
                        Target::Bar(i) => self
                            .bar_plan()
                            .and_then(|p| p.bars.get(i))
                            .and_then(|b| b.pieces.first())
                            .and_then(|p| self.tube_parts().get(p.part)),
                        Target::All => None,
                    };
                    if let Some(p) = part {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(design::heading(ui, "LT8 presets", 19.));
                            design::badge(ui, Tone::Info, "Offline study");
                            let material = crate::engine::material::name_or(p.material, &p.material_name);
                            ui.label(format!("{}  ·  {material}", p.section.label()));
                        });
                        let library = self.library_at();
                        let study = egui::ScrollArea::vertical().id_salt("lt8_presets")
                            .max_height((size.y - 203.).clamp(135., 654.))
                            .show(ui, |ui| panel.show(ui, &library, Some(p))).inner;
                        if let Some((profile, grade)) = study {
                            next = Some(if profile.check_cam || profile.check_package {
                                exchange::start(self, ctx, *target, &profile, &grade)
                            } else {
                                Review::study(tubelt8::Review::make(
                                    &self.job_name, self.tube_parts(), self.bar_plan(), *target, &profile, &grade,
                                ))
                            });
                        }
                    } else {
                        design::message(ui, Tone::Warning, "Review a part or bar before choosing a preset.");
                    }
                }
                Review::Material(profile, target) => {
                    ui.label(design::heading(ui, format!("LT8 {}  ·  Match the stock", profile.software), 18.0));
                    let part = match *target {
                        Target::Part(i) => self.tube_parts().get(i),
                        Target::Bar(i) => self
                            .bar_plan()
                            .and_then(|p| p.bars.get(i))
                            .and_then(|b| b.pieces.first())
                            .and_then(|p| self.tube_parts().get(p.part)),
                        Target::All => None,
                    };
                    if let Some(p) = part {
                        let material = crate::engine::material::name_or(p.material, &p.material_name);
                        ui.label(format!("{}  ·  {material}", p.section.label()));
                        study_settings(ui,profile,p.section.wall);
                    }
                    transfer_field(ui, &mut profile.down_before);
                    ui.horizontal_wrapped(|ui| checks(ui, profile));
                    let valid = part.map(|p| profile.check_travel().and_then(|_| profile.choices.resolve(p.section.wall, "")));
                    if let Some(Err(why)) = &valid { design::message(ui, Tone::Warning, why); }
                    ui.label(design::secondary("Choose the LT8 material code to generate an offline study."));
                    egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for grade in &profile.grades {
                                if ui.add_enabled_ui(matches!(valid, Some(Ok(_))), |ui| lt8_choice(ui, "LT8 material", false, grade.clone())).inner {
                                    next = Some(if profile.check_cam || profile.check_package {
                                        exchange::start(self, ctx, *target, profile, grade)
                                    } else {
                                        Review::study(tubelt8::Review::make(
                                            &self.job_name, self.tube_parts(), self.bar_plan(), *target, profile, grade,
                                        ))
                                    });
                                }
                            }
                        });
                    });
                    design::message(ui, Tone::Warning, tubelt8::WARNING);
                }
                Review::Study(r, program, selected, cursor) => study_panel(ui, r, program, selected, cursor, height),
                Review::Lt8(p, selected, cursor, form) => {
                    close = lt8_panel(self, ui, p, selected, cursor, form, height);
                }
                Review::Native(r, i) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(design::heading(ui, "Tube program", 19.0));
                        design::badge(ui, Tone::Info, "Offline review");
                        if ui.button("LT8 presets…").clicked() {
                            let target = r.part.map(Target::Part)
                                .unwrap_or_else(|| Target::Bar(r.first_bar.unwrap_or(1) - 1 + *i));
                            next = Some(Review::Presets(presets::Manager::new(&self.library_dir(), None), target));
                        }
                        if let Some(why) = tubelt8::STUDY_HOLD {
                            ui.add_enabled(false, egui::Button::new("Study on LT8…")).on_disabled_hover_text(why);
                        } else if ui
                            .button("Study on LT8…")
                            .on_hover_text("Choose LT8 settings for the displayed design or bar")
                            .clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter("LT8 settings", &["ini", "bpf", "INI", "BPF"])
                                .pick_file()
                        {
                            let target = r
                                .part
                                .map(Target::Part)
                                .unwrap_or_else(|| Target::Bar(r.first_bar.unwrap_or(1) - 1 + *i));
                            next = Some(Review::open_study(&path, target));
                        }
                        if r.programs.len() > 1 {
                            ui.separator();
                            if ui.add_enabled_ui(*i > 0, |ui| ui.button("Previous bar").clicked()).inner {
                                *i -= 1;
                            }
                            if ui.add_enabled_ui(*i + 1 < r.programs.len(), |ui| ui.button("Next bar").clicked()).inner
                            {
                                *i += 1;
                            }
                            ui.label(design::secondary(format!("{} of {}", *i + 1, r.programs.len())));
                        }
                    });
                    // Derive the heading and rows from the same selection.
                    let p = &r.programs[*i];
                    let scope = p.program_name.as_deref().unwrap_or(&p.pieces[0].name);
                    let source = r.plan_sha256.as_deref().map_or_else(|| r.job.clone(), |s| format!("Plan {}", &s[..12]));
                    design::toolbar().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(design::heading(ui, scope, 15.0));
                            ui.label(design::secondary(format!(
                                "{}  ·  {} mm  ·  {}  ·  {} mm",
                                source,
                                p.section.label(),
                                p.material,
                                fmt(p.length)
                            )));
                        });
                        ui.label(design::heading(ui, p.summary(), 13.5).color(th().accent_fg));
                        if let Some(position) = &p.weld_position {
                            ui.label(design::secondary(format!("Check weld on stock  ·  {position}")));
                        }
                        let tabs = p.cuts.iter().map(|cut| cut.tabs.len()).sum::<usize>();
                        if tabs > 0 {
                            ui.label(design::secondary(format!(
                                "{} retained. The laser is off across each tab. Optional tabs are shown in place.",
                                design::count(tabs, "tab")
                            )));
                        }
                        if r.first_bar.is_none() {
                            ui.label(design::secondary(format!(
                                "Reviewing one copy of {} ordered.",
                                p.pieces[0].ordered
                            )));
                        }
                    });
                    ui.add_space(4.0);
                    egui::ScrollArea::both().id_salt(("program_cuts", *i)).max_height(height).show(ui, |ui| {
                        egui::Grid::new(("cut_order", *i))
                            .striped(true)
                            .spacing([16.0, 6.0])
                            .min_row_height(23.0)
                            .show(ui, |ui| {
                                for label in [
                                    "Cut",
                                    "Piece",
                                    "Reference",
                                    "Piece X (mm)",
                                    "Cut path",
                                    "Start X (mm)",
                                    "Cut (mm)",
                                    "Points",
                                ] {
                                    ui.label(design::caption(ui, label));
                                }
                                ui.end_row();
                                for (k, cut) in p.cuts.iter().enumerate() {
                                    let piece = &p.pieces[cut.piece - 1];
                                    ui.label((k + 1).to_string());
                                    ui.label(cut.piece.to_string());
                                    ui.label(&piece.name);
                                    ui.label(format!("{} to {}", fmt(piece.start), fmt(piece.end)));
                                    ui.label(if !cut.closed {
                                        format!("{} · toe to toe", cut.label)
                                    } else if !cut.tabs.is_empty() {
                                        format!("{} · {}", cut.label, design::count(cut.tabs.len(), "tab"))
                                    } else {
                                        cut.label.clone()
                                    });
                                    ui.label(fmt(cut.points[0].position[0]));
                                    ui.label(fmt(cut.length));
                                    ui.label(cut.points.len().to_string());
                                    ui.end_row();
                                }
                            });
                    });
                    design::message(ui, Tone::Warning, p.warning);
                    if r.programs.len() > 1 {
                        ui.label(design::heading(ui, format!("Saving includes all {} bars.", r.programs.len()), 13.5));
                    }
                }
            }
            if self.status.starts_with("Review not saved.") {
                design::message(ui, Tone::Danger, &self.status);
            }
            design::actions(ui, |ui| {
                if let Review::Step(form) = &mut review {
                    close |= form.action(self, ui);
                }
                if matches!(review, Review::Coverage(..) | Review::CheckTarget(..) | Review::Native(..) | Review::Lt8(..) | Review::Study(..) | Review::SavedNest(..) | Review::Design(..) | Review::Section(..) | Review::Step(..))
                    && design::primary(ui, "Save review…", true).clicked()
                {
                    let name = match &review {
                        Review::Native(r, _) if r.first_bar.is_none() => "part-review.json",
                        Review::Native(..) => "bar-review.json",
                        Review::Study(..) => "lt8-study.json",
                        Review::Coverage(..) => "lt8-coverage.json",
                        Review::CheckTarget(..) => "lt8-target.json",
                        Review::Design(..) => "design-review.json",
                        Review::Section(..) => "stock-properties.json",
                        Review::SavedNest(..) => "bar-layout.json",
                        Review::Step(..) => "step-review.json",
                        _ => "lt8-review.json",
                    };
                    if let Some(out) =
                        rfd::FileDialog::new().set_file_name(name).add_filter("Tube review", &["json"]).save_file()
                    {
                        let out = if out.extension().is_none() { out.with_extension("json") } else { out };
                        match crate::shared::may_write_in(&out, &self.versions(), "Tube review")
                            .and_then(|_| review.save(&out))
                        {
                            Ok(()) => {
                                self.status = format!("Saved offline review to {}.", out.display());
                                close = true;
                            }
                            Err(e) => self.status = format!("Review not saved. {e}"),
                        }
                    }
                }
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });
        if !close && !modal.should_close() {
            self.tube_review = Some(next.unwrap_or(review));
        }
    }
}

// TU893. Keep explicit cut numbers intact when switching studies.
// Program status uses exactly the same choice as the review.
// ui-check tube-program choose_tools_by_code_and_see_the_result_in_the_post
fn checks(ui: &mut egui::Ui, profile: &mut tubelt8::Profile) {
    let mut cam = profile.check_cam || profile.check_package;
    ui.add_enabled_ui(!profile.check_package, |ui| {
        if ui
            .checkbox(&mut cam, "Check CAM read-back")
            .on_hover_text("Read the packed CAM again and compare both sets of programs. Included in Check package.")
            .changed()
        {
            profile.check_cam = cam;
        }
    });
    ui.checkbox(&mut profile.check_package, "Check package")
        .on_hover_text("Check each part and start treatment in memory. On a bar also reopen the layout, verify program links and compare both walls. No machine file is written.");
}

// ui-check tube-program inspect_cam_with_a_second_post_without_changing_the_drawing
fn transfer_field(ui: &mut egui::Ui, value: &mut String) {
    let mut estimate = value.trim().eq_ignore_ascii_case("estimate");
    copy_field(ui, "Head down before", |ui| {
        ui.add_enabled(
            !estimate,
            egui::TextEdit::singleline(&mut *value).desired_width(166.).hint_text("Lift between cuts"),
        )
        .on_hover_text("Request by program and cut number. Use 2,4 in program 1 or 2:3 for program 2 cut 3.");
    });
    ui.horizontal_wrapped(|ui| {
        ui.add_enabled_ui(estimate || value.trim().is_empty(), |ui| {
            if ui
                .checkbox(&mut estimate, "Estimate lifts")
                .on_hover_text(
                    "Study short transfers on one wall. Keep lifts on open stock. Check the actual lift in Path.",
                )
                .on_disabled_hover_text("Clear the numbered requests first.")
                .changed()
            {
                *value = if estimate { "estimate".into() } else { String::new() };
            }
        });
    });
    if estimate {
        ui.label(design::secondary("Offline estimate only. Check every lift and clearance before use."));
    }
}

fn transfer_result(ui: &mut egui::Ui, name: &str, result: &tubelt8::transfers::Comparison) {
    let n = &result.counts;
    ui.label(format!(
        "{name} lift requests  ·  {}/{} agree  ·  {} estimated down, {} saved down",
        n.matched, n.moves, n.estimated_down, n.recorded_down
    ));
    if let Some(m) = &result.first_difference {
        let action = if m.request_down { "stay down" } else { "lift" };
        design::message(
            ui,
            Tone::Warning,
            &format!("Cut {} to {}  ·  Estimate would {action}. {}. Check the saved move.", m.from, m.to, m.reason()),
        );
    }
}

// ui-check tube-program choose_tools_by_code_and_see_the_result_in_the_post
fn lt8_size(ui: &mut egui::Ui, name: &str, prefix: &str, value: &mut f64) {
    ui.add(egui::DragValue::new(value).speed(0.1).range(0.01..=f64::MAX).prefix(prefix).suffix(" mm"))
        .accessible_name(name);
}

/// TU119. Edits are scoped to this study. Keep the effective values
/// visible on the resulting review and in the exported report.
pub(crate) fn study_settings(ui: &mut egui::Ui, profile: &mut tubelt8::Profile, wall: f64) {
    lt8_settings(ui, &mut profile.choices, wall);
    target::choose_tools(ui, profile);
}

// ui-check tube-program choose_tools_by_code_and_see_the_result_in_the_post
fn lt8_settings(ui: &mut egui::Ui, choices: &mut tubelt8::Choices, wall: f64) {
    use tubelt8::MarkGas;
    let Ok(auto) = tubelt8::Choices::default().resolve(wall, "") else { return };
    ui.separator();
    ui.label(design::heading(ui, "Opening and mark estimates", 15.));
    ui.checkbox(&mut choices.controller_kerf, "Request controller kerf for untabbed openings")
        .on_hover_text("The drawing remains nominal. A target can suppress the request. Check the posted side in Path.");
    ui.horizontal_wrapped(|ui| {
        let mut change = choices.lead_limit_mm.is_some();
        if ui.checkbox(&mut change, "Set lead limit").changed() {
            choices.lead_limit_mm = change.then_some(auto.lead_limit_mm);
        }
        if let Some(v) = &mut choices.lead_limit_mm {
            lt8_size(ui, "Lead limit", "", v);
        } else {
            ui.label(format!("Automatic  ·  {} mm", fmt(auto.lead_limit_mm)));
        }
        ui.label(design::secondary("Shortened to fit the waste."));
    });
    ui.horizontal_wrapped(|ui| {
        let mut change = choices.short_mm.is_some();
        if ui.checkbox(&mut change, "Set speed limits").changed() {
            choices.short_mm = change.then_some(auto.short_mm);
            choices.medium_mm = change.then_some(auto.medium_mm);
        }
        if let (Some(short), Some(medium)) = (&mut choices.short_mm, &mut choices.medium_mm) {
            lt8_size(ui, "Short limit", "Short ", short);
            lt8_size(ui, "Medium limit", "Medium ", medium);
        } else {
            ui.label(format!("Automatic  ·  {} / {} mm", fmt(auto.short_mm), fmt(auto.medium_mm)));
        }
    });
    ui.label(design::secondary(
        "Path length sets the level. Below short uses 1, through medium uses 2 and longer uses 3.",
    ));
    ui.horizontal_wrapped(|ui| {
        ui.label("Marking gas");
        for gas in [MarkGas::Auto, MarkGas::Standard, MarkGas::Nitrogen] {
            if lt8_choice(ui, "Marking gas", choices.mark_gas == gas, gas.label().into()) {
                choices.mark_gas = gas;
            }
        }
    });
    ui.label(design::secondary("Automatic selects the nitrogen row for AISI and the standard row for other grades."));
    ui.horizontal_wrapped(|ui| {
        use crate::lt8::rapid::Mode;
        ui.label("Rapid cutting");
        for mode in [Mode::Auto, Mode::Off, Mode::Mark, Mode::Cut, Mode::Both] {
            if lt8_choice(ui, "Rapid cutting", choices.rapid_cut == mode, mode.label().into()) {
                choices.rapid_cut = mode;
            }
        }
    });
    ui.label(design::secondary("Changes tool angles during a cut. Automatic follows the selected target and wall thickness."));
    ui.separator();
}

// ui-check tube-program inspect_cam_with_a_second_post_without_changing_the_drawing
fn study_panel(
    ui: &mut egui::Ui,
    r: &mut tubelt8::Review,
    program: &mut usize,
    selected: &mut usize,
    cursor: &mut path::Cursor,
    height: f32,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(design::heading(ui, format!("LT8 {}  ·  {}  ·  {}", r.software, r.section.label(), r.grade), 18.0));
        design::badge(ui, Tone::Warning, "Estimated CAM");
        if let Some(position) = &r.weld_position {
            ui.label(format!("Check weld on stock  ·  {position}")).on_hover_text("Drawing requirement only. This review adds no weld search command.");
        }
    });
    if let Some(n) = r.bar {
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "Bar {n}  ·  {} pieces  ·  {}",
                r.placements.len(),
                design::count(r.programs.len(), "program")
            ));
            if let (Some(name), Some(code)) = (&r.program_name, &r.plan_sha256) {
                ui.label(design::secondary(format!("{name}  ·  Plan {}", &code[..12])));
            }
        });
    }
    if *selected != 18 || r.bar_check.is_none() {
        ui.horizontal_wrapped(|ui| {
            if r.programs.len() > 1 {
                if ui.add_enabled_ui(*program > 0, |ui| ui.button("Previous program").clicked()).inner {
                    *program -= 1;
                    let head = std::mem::take(&mut cursor.head);
                    *cursor = path::Cursor::default();
                    cursor.head = head;
                }
                if ui.add_enabled_ui(*program + 1 < r.programs.len(), |ui| ui.button("Next program").clicked()).inner {
                    *program += 1;
                    let head = std::mem::take(&mut cursor.head);
                    *cursor = path::Cursor::default();
                    cursor.head = head;
                }
                ui.label(format!("{} of {}", *program + 1, r.programs.len()));
            }
            let p = &r.programs[*program];
            let treatment = if p.shared_start {
                "  ·  Shared start"
            } else if p.stock_trim_start {
                "  ·  Start from stock trim"
            } else {
                ""
            };
            ui.label(format!(
                "{}{}  ·  {}  ·  {}{}",
                p.name,
                if p.reversed{"  ·  Reversed"}else{""},
                design::count(p.copies, "piece"),
                {
                    let n = p.cuts.iter().filter(|c| c.marking).count();
                    let mut s = design::count(p.cuts.len() - n, "cut");
                    if n > 0 {
                        s.push_str(&format!("  ·  {}", design::count(n, "mark")));
                    }
                    s
                },
                treatment
            ));
        });
    }
    let p = &r.programs[*program];
    ui.horizontal_wrapped(|ui| {
        for (i, name) in ["Cuts", "Main", "Straight trim", "Supports", "Scrap", "Weld pre-clean"].iter().enumerate() {
            if (i == 0 || r.text(*program, i - 1).is_some())
                && lt8_choice(ui, "LT8 study view", *selected == i, name.to_string())
            {
                *selected = i;
            }
        }
        if lt8_choice(ui, "Study settings", *selected == 14, "Target".into()) {
            *selected = 14;
        }
        if lt8_choice(ui, "Study ends", *selected == 13, "Part ends".into()) {
            *selected = 13;
        }
        if p.cam_check.is_some() && lt8_choice(ui, "CAM read-back", *selected == 7, "CAM read-back".into()) {
            *selected = 7;
        }
        if p.package_check.is_some() && lt8_choice(ui, "Package read-back", *selected == 17, "Package".into()) {
            *selected = 17;
        }
        if r.bar_check.is_some() && lt8_choice(ui, "Bar read-back", *selected == 18, "Bar layout".into()) {
            *selected = 18;
        }
        path_tabs(ui, selected, !r.trim_trace.is_empty());
    });
    if !matches!(*selected, 6 | 9) {cursor.leave_path()}
    if *selected == 18 && let Some(c) = &r.bar_check {
        if let Some(index) = barcheck::show(ui, r, c, height) {
            *program = index;
            *selected = 17;
            let head = std::mem::take(&mut cursor.head);
            *cursor = path::Cursor::default();
            cursor.head = head;
        }
        return;
    }
    if *selected == 16 {
        head::study(ui, r, program, selected, cursor, height);
        return;
    }
    if *selected == 14 {
        target::applied(ui, &p.calculated.setting_check, &r.settings_sha256, height);
    } else if *selected == 13 {
        if ends::show(ui, &p.end_check, &p.trace, false, cursor, height) {
            *selected = 6;
        }
    } else if *selected == 7 && let Some(check) = &p.cam_check {
        exchange::show(ui, check, height);
    } else if *selected == 17 && let Some(check) = &p.package_check {
        if prepared::show(ui, check, &p.notices, height, cursor) {
            *selected = 6;
        }
    } else if matches!(*selected, 6 | 9) {
        let trim = *selected == 9;
        let trace = if trim { &r.trim_trace } else { &p.trace };
        if !trim && let Some(m) = cursor.cut.checked_sub(1).and_then(|i|p.estimated_transfers.as_ref()?.get(i)) {
            ui.label(design::secondary(format!("Estimated move {} to {}  ·  {}. Check clearance separately.",m.from,m.to,m.reason())));
        }
        if trace_panel(ui, trace, Some(&r.section), cursor, height, trim, true, *program + 1) {
            *selected = if trim { 2 } else { 1 };
        }
    } else if *selected == 0 {
        let [lo, hi] = p.programmed_x_mm;
        ui.label(design::secondary(format!(
            "Drawing {} mm  ·  Programmed X {} to {} mm  ·  X starts at separation and increases toward the stock front.",
            fmt(p.length), fmt(lo), fmt(hi)
        )));
        let tech = r.technology;
        ui.label(format!("Opening lead limit {} mm  ·  Speed limits {} / {} mm  ·  Marking row {}",
            fmt(tech.lead_limit_mm), fmt(tech.short_mm), fmt(tech.medium_mm), tech.marking_row));
        egui::ScrollArea::both().id_salt(("lt8_moves",*program)).max_height(height).show(ui,|ui| {
            if let Some(moves) = &p.estimated_transfers {
                ui.label(format!("Estimated travel  ·  {} low requests in {} moves  ·  Check clearance separately",
                    moves.iter().filter(|m| m.request_down).count(), moves.len()));
            }
            setup::overall(ui,&r.setup,None);
                            egui::Grid::new(("lt8_cuts",*program)).striped(true).max_col_width(230.).spacing([12.0,6.0]).show(ui,|ui| {
                                for text in ["Cut","Operation","X range (mm)","Lead","Level","Drawing tilt","Head tilt","Height sample"] {ui.label(design::caption(ui,text));}
                                ui.end_row();
                                for (i,c) in p.cuts.iter().enumerate() {
                                    ui.label((i+1).to_string());
                                    let prepared = p.trace.get(i);
                                    ui.vertical(|ui| {
                                        ui.add(egui::Label::new(&c.label).truncate()).on_hover_text(&c.label);
                                        if let Some(m) = p.estimated_transfers.as_ref().and_then(|moves| i.checked_sub(1).and_then(|j|moves.get(j))) {
                                            let action = if !m.request_down { "Lift" }
                                                else if prepared.is_some_and(|t| !t.head_down) { "Lift overrides request" }
                                                else { "Request down" };
                                            let length = m.developed_mm.map(|v| format!("  ·  {} mm",fmt(v))).unwrap_or_default();
                                            ui.label(design::secondary(format!("{action}{length}"))).on_hover_text(m.reason());
                                        }
                                        if let Some(edge) = c.end_readings {
                                            if edge.chamfer_guides > 0 {
                                                ui.label(design::secondary(format!("{} · cutting front only", design::count(edge.chamfer_guides,"chamfer"))))
                                                    .on_hover_text("The tool still follows the drawn chamfer. The measured chord refines its local cutting angle.");
                                            } else {
                                                ui.label(design::secondary(format!("{} / {} positions measured",edge.matched,edge.candidates)))
                                                    .on_hover_text(format!("{} saved readings · {} adjusted positions · largest change {:.9} mm",edge.readings,edge.changed,edge.largest_shift_mm));
                                            }
                                        }
                                        if let Some(reading) = c.finish_plan.as_ref().and_then(|p|p.spans.wrapped_reading.as_ref()) {
                                            ui.label(design::secondary("Measured wrapped sides")).on_hover_text(reading.description());
                                        }
                                        if let Some(reading) = c.finish_plan.as_ref().and_then(|p|p.spans.rectangle_reading) {
                                            ui.label(design::secondary("Measured rectangular returns")).on_hover_text(reading.description());
                                        }
                                        if let Some(reading) = c.finish_plan.as_ref().and_then(|p|p.spans.arc_spacing.as_ref()) {
                                            ui.label(design::secondary(format!("Measured arc spacing · {} stations",reading.knot_count())))
                                                .on_hover_text(format!("Largest shift {:.7} mm · fit error {:.7} mm", reading.max_shift_mm(), reading.max_error_mm));
                                        }
                                        if let Some(reading) = c.finish_plan.as_ref().and_then(|p|p.spans.projection_reading) {
                                            ui.label(design::secondary(format!("Measured wall · {:.7} mm",reading.entry_height_mm)))
                                                .on_hover_text("Height at the slot entry. The wall guide and the spacing around the rounded ends are estimated.");
                                        }
                                        if let Some(plan) = &c.finish_plan && plan.spans.cap_run_mm > 0. {
                                            let label = if plan.spans.cap_reading.is_some() { "Measured caps" } else { "Cap run" };
                                            ui.label(design::secondary(format!("{label} · {:.7} mm",plan.spans.cap_run_mm)));
                                        }
                                        if let Some(plan) = &c.finish_plan && plan.basis == crate::engine::tube::FinishBasis::EstimatedQuarter {
                                            ui.label(design::secondary(format!("Est. finish {:.6} / {:.6} mm",
                                                plan.spans.begin_mm, plan.spans.last_mm)))
                                                .on_hover_text("Estimated distances from closure. Use Set finish on the feature for a measured pair.");
                                        }
                                    });
                                    ui.label(format!("{} – {}",fmt(c.minimum_x),fmt(c.maximum_x)));
                                    ui.label(if c.marking {"—".into()}else{format!("{} mm",fmt(c.lead))});
                                    ui.label(c.speed_level.to_string());
                                    ui.label(format!("{}°",fmt(c.max_tilt)));
                                    match prepared {
                                        Some(t) if t.rapid_cut => {
                                            design::badge(ui, Tone::Info, &format!("{}° rapid",crate::lt8::num3(t.max_head_tilt_degrees)));
                                        }
                                        Some(t) => {ui.label(format!("{}°",crate::lt8::num3(t.max_head_tilt_degrees)));}
                                        None => {ui.label("—");}
                                    }
                                    ui.label(if c.height_sample.is_some() {"Yes"}else{"—"});
                                    ui.end_row();
                                }
                            });
                            if p.cuts.iter().any(|c|c.standard_joints+c.optional_joints>0) {
                                ui.label(design::secondary("Tabs use a direct restart at the far edge. Tab size and restart settings need process verification."));
                            }
                            for note in r.assumptions {ui.label(design::secondary(*note));}
                        });
    } else if let Some(text) = r.text(*program, *selected - 1) {
        program_lines(ui, text, height, *selected, *program, cursor);
    }
    if p.calculated.rapid_cut.available && p.calculated.rapid_cut.warning.is_none() {
        ui.label(p.calculated.rapid_cut.description());
    }
    for note in &p.notices {
        if *selected == 17 && p.package_check.as_ref().and_then(|c| c.error.as_ref()) == Some(note) {
            continue;
        }
        design::message(ui, Tone::Warning, note);
    }
    design::message(ui, Tone::Warning, r.warning);
}

/// TU57. The BPF grade is only a hint. Choose a material from this job's catalogue.
pub struct CopyForm {
    name: String,
    leads: bool,
    finishes: bool,
    mark_heights: bool,
    end_readings: bool,
    repair: bool,
    qty: u32,
    material: usize,
    error: Option<String>,
}

impl Default for CopyForm {
    fn default() -> Self {
        Self { name: String::new(), leads: false, finishes: false, mark_heights: false, end_readings: true, repair: false, qty: 1, material: crate::engine::material::UNRESOLVED, error: None }
    }
}

fn copy_field(ui: &mut egui::Ui, label: &str, edit: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.label(label);
        edit(ui);
    });
}

impl CopyForm {
    // ui-check tube-program inspect_design_dimensions_and_block_a_copy_until_the_conflict_is_cleared
    fn show(
        &mut self, app: &mut App, ui: &mut egui::Ui, review: &tubeplan::Lt8Review, height: f32,
        selected: &mut usize, cursor: &mut path::Cursor,
    ) -> bool {
        use crate::engine::{material, tube};
        let v = &review.programs.verification;
        if let Some(reason) = tubelt8::COPY_HOLD {
            design::message(ui, Tone::Warning, reason);
            if review.require_design_match().is_err() {
                ui.label("Use Compare design to review the source.");
            }
            return false;
        }
        let repair = v.repair.as_ref().filter(|r| r.fit.available);
        let Some(d) = review.programs.drawing.as_ref().or(review.programs.repair_drawing.as_ref()) else {
            let reason =
                review.programs.verification.editable_copy.reason.as_deref().unwrap_or("Check the original drawing.");
            design::message(ui, Tone::Warning, reason);
            return false;
        };
        let mut close = false;
        let next = tube::next_name(app.tube_parts());
        let unavailable =
            app.read_only().or_else(|| (app.cur_job >= app.jobs.len()).then(|| "Open a job first.".into()));
        egui::ScrollArea::vertical().id_salt("copy_drawing").max_height(height).show(ui, |ui| {
            ui.label(design::heading(
                ui,
                format!("{}  ·  {} mm", d.section.label(), fmt(d.length_mm)),
                15.0,
            ));
            if d.ends.iter().all(tube::EndCut::is_square) {
                ui.label("Square ends");
            } else {
                for (label,end) in ["Left","Right"].into_iter().zip(&d.ends) {
                    ui.label(format!("{label}  ·  {}",end.label_on(&d.section)));
                }
            }
            ui.label(design::secondary(format!(
                "Source grade {}  ·  {}  ·  New part for {}",
                d.source_grade,
                design::count(d.features.len(), "feature"),
                app.job_name
            )));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                copy_field(ui, "Copy name", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(144.0).hint_text(&next))
                        .accessible_name("Copy name");
                });
                copy_field(ui, "Copy quantity", |ui| {
                    ui.add(egui::DragValue::new(&mut self.qty).range(1..=100_000)).accessible_name("Copy quantity");
                });
                copy_field(ui, "Job material", |ui| {
                    crate::matpick::combo(ui, "tube_bpf_material", &mut self.material, 180.0, &[]);
                });
            });
            if let Some(r) = repair {
                design::message(ui, Tone::Warning, v.editable_copy.reason.as_deref().unwrap_or("Strict copy unavailable."));
                ui.label(design::heading(ui, format!("Proposed round ends  ·  {}",design::count(r.changes.len(),"change")), 14.));
                ui.label(design::secondary("Distances in mm. Each location gives the station from the top and the setback from the end."));
                if r.changes.iter().any(|c| c.kind == tube::EndAdjustment::PostedJoin) {
                    design::message(ui, Tone::Warning, "At each posted join, the saved main program uses the next face start. Check the replacement against the drawing before accepting.");
                }
                for change in &r.changes {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(change.description());
                        if let (Some(point), Some(line)) = (change.prepared_point, change.program_line)
                            && let Some(k) = review.programs.trace.iter().position(|c| c.number == change.cut)
                            && review.programs.trace[k].at(point.saturating_sub(1)).is_some()
                            && ui.small_button("Show posted join")
                                .on_hover_text(format!("Cut {}, prepared point {point}, main line {line}", change.cut))
                                .clicked()
                        {
                            cursor.select_path(false);
                            cursor.cut = k;
                            cursor.point = point - 1;
                            cursor.jump = None;
                            cursor.show_setup = false;
                            *selected = 6;
                        }
                    });
                }
                if r.changes.iter().any(|c| c.kind == tube::EndAdjustment::Bridge) {
                    design::message(ui, Tone::Warning, "The original has gaps. The point comparison assumes a direct join. Check each missing span against the drawing.");
                }
                ui.checkbox(&mut self.repair, "Use repaired ends")
                    .on_hover_text("Accept all listed changes for this new part. The source file remains unchanged.");
            }
            let fit = repair.map_or(&v.editable_copy, |r| &r.fit);
            if let Some(m) = &fit.comparison {
                ui.label(format!(
                    "{} checked  ·  Largest point gap {:.4} mm to drawing, {:.4} mm to original",
                    design::count(m.contours, "product path"),
                    m.original_to_drawing_mm,
                    m.drawing_to_original_mm
                ));
            }
            let [left, right] = tube::readings::counts(&d.end_readings);
            if left + right > 0 {
                ui.checkbox(&mut self.end_readings, "Keep measured end positions")
                    .on_hover_text("Keep measured box edges, run breaks, corner closing points, round separations and stepped round ends. On an angle or channel, a chamfer reading guides the cutting front only. Clear to use only the fitted end.");
                ui.label(design::secondary(format!("Left {left} · Right {right} · Changes to an end discard its readings.")));
                if d.round_end_gauges.iter().any(|g| !g.is_empty()) {
                    ui.label(design::secondary("Keeping positions also keeps local CAM gauges. The stock thickness stays the same."));
                    for (name, values) in ["Left", "Right"].into_iter().zip(&d.round_end_gauges) {
                        for v in values {
                            ui.label(format!("{name} · {}", v.description()));
                        }
                    }
                }
                for (name, values) in ["Left", "Right"].into_iter().zip(&d.round_end_chords) {
                    for v in values {
                        ui.label(design::secondary(format!("{name} · {}", v.description())));
                    }
                }
                for (name,values) in ["Left","Right"].into_iter().zip(&d.round_end_returns) {
                    for v in values {
                        ui.label(design::secondary(format!("{name} · {}",v.description())));
                    }
                }
                for (name,stations) in ["Left","Right"].into_iter().zip(&d.end_corner_stations_mm) {
                    for v in stations {
                        ui.label(design::secondary(format!("{name} corner · {v:.6} mm before entry")));
                    }
                }
            }
            if d.straight_leads.available() {
                ui.checkbox(&mut self.leads, "Copy straight lead dimensions")
                    .on_hover_text("Copy each straight lead and any measured midpoint on a projected hole. Leave clear for automatic leads.");
                if self.leads {
                    ui.label(design::secondary(format!("{} straight leads  ·  Check each pierce before cutting.",d.straight_leads.openings)));
                }
            } else if let Some(why)=&d.straight_leads.error {
                ui.label(design::secondary(why));
            }
            if !d.mark_heights.measured.is_empty() {
                ui.checkbox(&mut self.mark_heights, "Copy mark heights")
                    .on_hover_text("Copy checked chord starts, radial offsets and verified half CAM gauges on wrapped marks. Leave clear for the nominal cylinder and full gauge.");
                ui.label(design::secondary(format!("Heights on {} of {} wrapped marks", d.mark_heights.measured.len(), d.mark_heights.wrapped)));
            } else {
                self.mark_heights = false;
            }
            if let Some(skip) = d.mark_heights.skipped.first() {
                ui.label(design::secondary(format!("{} kept nominal. Mark {} · {}",d.mark_heights.skipped.len(),skip.feature,skip.reason)));
            }
            if !d.finishes.measured.is_empty() {
                ui.checkbox(&mut self.finishes, "Copy measured finishing spans")
                    .on_hover_text("Keep closing distances and compatible measurements for holes, slot caps and short rectangular returns. Unmeasured openings stay automatic.");
                ui.label(design::secondary(format!("{} of {} openings measured  ·  {} unavailable",
                    d.finishes.measured.len(), d.finishes.openings, d.finishes.skipped.len())));
            } else if d.finishes.openings > 0 {
                ui.label(design::secondary("No complete set of closing distances on an eligible opening. Finishing spans stay automatic."));
            }
            design::message(ui, Tone::Warning, d.notice);
            if let Some(reason) = &unavailable {
                design::message(ui, Tone::Warning, reason);
            } else if !material::exists(self.material) {
                ui.label(design::secondary("Choose the material in this job to enable the copy."));
            }
            if let Some(reason) = &self.error {
                design::message(ui, Tone::Danger, reason);
            }
            if design::primary(ui, "Add editable copy", unavailable.is_none() && material::exists(self.material) && (repair.is_none() || self.repair))
                .clicked()
            {
                let name = if self.name.trim().is_empty() { next.as_str() } else { self.name.trim() };
                let options = tubeplan::CopySettings {
                    leads: self.leads, finishes: self.finishes, mark_heights: self.mark_heights,
                    repair: self.repair && repair.is_some(), end_readings: self.end_readings,
                };
                match review.editable_part(name, self.material, self.qty, options).and_then(|part| app.add_tube_part(part)) {
                    Ok(i) => {
                        app.open_tube(Some(i));
                        close = true;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            if !d.features.is_empty() {
                ui.separator();
                for (i, f) in d.features.iter().enumerate() {
                    ui.label(format!("{}  ·  {}", i + 1, f.label()));
                    if self.mark_heights && let Some(m) = d.mark_heights.measured.iter().find(|m| m.feature == i+1) {
                        ui.label(design::secondary(m.heights.label()));
                    }
                    if self.finishes {
                        if let Some(m) = d.finishes.measured.iter().find(|m| m.feature == i+1) {
                            let join = if let Some(r) = m.spans.projection_reading {
                                    format!("  ·  Measured wall {:.7} mm · estimated guide",r.entry_height_mm)
                                } else if m.spans.cap_run_mm>0. {
                                    let suffix=if m.spans.cap_reading.is_some() {" · Measured caps"} else {""};
                                    format!("  ·  Cap run {:.7} mm{suffix}",m.spans.cap_run_mm)
                                } else if let Some([a,b]) = m.spans.arc_joins_deg { format!("  ·  Joins at {a:.6}° and {b:.6}°") }
                                else if !matches!(f.kind, tube::Kind::Hole{..}) { String::new() }
                                else if m.spans.join_along { "  ·  Join along bar".into() } else { "  ·  Join across face".into() };
                            let stops = m.spans.stations().map(|d| format!("{d:.6}")).collect::<Vec<_>>().join(", ");
                            let gap = m.spans.arc_spacing.as_ref().map_or(String::new(), |v|format!("  ·  Measured arc spacing at {} stations",v.knot_count()));
                            ui.label(design::secondary(format!("Finish {stops} mm before closure{join}{gap}")));
                            if let Some(reading) = &m.spans.wrapped_reading {
                                ui.label(design::secondary("Measured wrapped sides")).on_hover_text(reading.description());
                            }
                            if let Some(reading) = m.spans.rectangle_reading {
                                ui.label(design::secondary("Measured rectangular returns")).on_hover_text(reading.description());
                            }
                        } else if d.finishes.skipped.contains(&(i+1)) {
                            ui.label(design::secondary("Finishing spans stay automatic on this opening."));
                        }
                    }
                    if self.leads && let Some(l) = d.straight_leads.measured.iter().find(|m| m.feature == i+1) {
                        ui.label(design::secondary(format!("Lead {:.4} mm at {:.4}°",l.line.length_mm,l.line.angle)));
                        if let Some(m) = l.line.midpoint {
                            ui.label(design::secondary("Measured lead midpoint")).on_hover_text(m.description());
                        }
                    }
                }
            }
        });
        close
    }
}

/// TU245–246. Keep the drawing comparison distinct from the saved CAM.
// ui-check tube-program inspect_trim_and_return_to_the_saved_part_point_in_both_lt8_reviews
fn compare_cuts(ui: &mut egui::Ui, p: &tubeplan::Lt8Review, selected: &mut usize, cursor: &mut path::Cursor) {
    let v = &p.programs.verification;
    let study = &v.native_study;
    if study.status == "match" {
        let d = &study.distances;
        ui.label(format!("Fresh LT8 geometry  ·  {} paths  ·  {:.5} / {:.5} mm",d.paths,d.source_to_prepared_mm,d.prepared_to_source_mm))
                    .on_hover_text("Largest point gap from the original product paths to the prepared drawing and back. Leads, process settings and machine motion are outside this comparison.");
    } else if let Some(e) = &study.error {
        let cut = study.cut.map_or(String::new(), |n| format!(" · Cut {n}"));
        design::message(ui, Tone::Warning, &format!("Fresh LT8 study{cut} · {e}"));
    }
    if let Some(reason) = &study.preparation.error {
        design::message(ui, Tone::Warning, reason);
    } else if study.preparation.summary.cuts > 0 {
        let report = &study.preparation;
        let counts = &report.summary;
        ui.label(format!(
            "Matches across {} cuts  ·  Travel order {}  ·  Entry {}  ·  Row sequence {}",
            counts.cuts,
            counts.count("ordered"),
            counts.count("entry"),
            counts.count("rows")
        ))
        .on_hover_text(
            "Counts use the new drawing and the selected target. Each extra input below builds on the previous row.",
        );
        egui::Grid::new("cut_comparison").striped(true).spacing([17., 4.]).show(ui, |ui| {
            for (label, tip) in [
                ("Inputs", "Each row adds to the previous one."),
                (
                    "Contacts",
                    "Every product position, tool direction and surface normal in order, including repeated points.",
                ),
                ("Faces", "Same product faces, types and point counts."),
                ("Front angle", "All signed cutting-front angles within 0.0001° at corresponding product contacts. Missing values and different face divisions receive no credit."),
                ("CAM gauge", "All product readings within 0.0002 mm at matching contacts and faces. Scrap splits can be explicitly blank on both sides. The uncut stock check is separate."),
                ("Restarts", "All restart lines in the cut match exactly."),
                ("Sides", "Each restart at the same contact and direction uses the same side."),
                ("Setup", "Everything from the cut heading through cut start, including measurements and approach."),
                ("Exact blocks", "All lines in the cut match, including the lead, technology and restarts."),
                ("Other checks", "Additional matches particular to this run."),
            ] {
                ui.label(design::secondary(label)).on_hover_text(tip);
            }
            ui.end_row();
            let mut row = |prefix: &str, title: &str, detail: String| {
                ui.label(title);
                for key in ["contacts", "faces", "front-angles", "depths", "restarts", "restart-sides", "setup", "blocks"] {
                    let n = counts.count(&format!("{prefix}{key}"));
                    ui.label(format!("{n} / {}", counts.cuts));
                }
                ui.label(design::secondary(detail));
                ui.end_row();
            };
            row("", "Drawing", format!("Lifts {}", counts.count("lift")));
            if counts.original_down_requests > 0
                && report.supplied_error.is_none()
                && report.cuts.iter().all(|c| c.supplied_contacts.is_some())
            {
                row("supplied-", "+ Lift requests", format!("Lifts {}", counts.count("supplied-lift")));
            }
            if counts.measured_leads > 0
                && report.process_error.is_none()
                && report.cuts.iter().all(|c| c.process.is_some())
            {
                row("process-", "+ Straight leads", format!("Turns {}", counts.count("process-turn")));
            }
            if (counts.measured_finishes > 0 || counts.measured_marks > 0)
                && report.span_error.is_none()
                && report.cuts.iter().all(|c| c.spans.is_some())
            {
                row("span-", if counts.measured_marks>0 { "+ Finishes and marks" } else { "+ Finishing spans" }, format!("Point counts {}", counts.count("span-points")));
            }
        });
        let openings = counts.flat_openings + counts.projected_openings + counts.contour_openings + counts.wrapped_openings;
        ui.label(design::secondary(format!(
            "Head-down requests {}  ·  Measured leads {}  ·  Measured finishes {} of {}  ·  Exact finished openings {}",
            counts.original_down_requests,
            counts.measured_leads,
            counts.measured_finishes,
            openings,
            counts.matching_finishes
        )));
        if counts.measured_marks + counts.skipped_mark_heights > 0 {
            ui.label(design::secondary(format!(
                "Measured marks {}  ·  Exact {}  ·  Chord starts {}  ·  Radial offsets {}  ·  Skipped {}",
                counts.measured_marks, counts.matching_measured_marks, counts.chord_starts, counts.mark_offsets, counts.skipped_mark_heights
            )));
        }
        let mut seen = Vec::new();
        for reason in [&report.supplied_error, &report.process_error, &report.span_error].into_iter().flatten() {
            if !seen.contains(&reason) {
                design::message(ui, Tone::Warning, reason);
                seen.push(reason);
            }
        }
        let marks = &counts.restarts;
        for (name, m) in [("Drawing", marks), ("With inputs", &counts.span_restarts)] {
            if name == "With inputs"
                && (report.span_error.is_some() || m == marks || report.cuts.iter().any(|c| c.spans.is_none()))
            {
                continue;
            }
            let missing = m.original_contacts + m.native_contacts - 2 * m.paired_contacts;
            ui.label(design::secondary(format!("{name}  ·  Restart marks {} → {}  ·  {} identical  ·  {} paired positions  ·  {} unpaired  ·  {} side changes",
               m.original_marks,m.native_marks,m.identical_marks,m.paired_contacts,missing,m.changed_sides))).on_hover_text(m.summary());
            if m.opposite_sides > 0 && m.traced_changes > 0 {
                ui.label(design::secondary(format!("{name} · {} opposite · {} tied on one path · {} reversed at the left end on one path",
                    m.opposite_sides, m.opposite_tie_changes, m.opposite_limit_changes)));
            }
        }
        if marks.opposite_sides + counts.span_restarts.opposite_sides > 0 {
            design::message(
                ui,
                Tone::Warning,
                "A restart points to the opposite side. Check the affected cut and its restart lines below.",
            );
        } else if marks.invalid_cuts + counts.span_restarts.invalid_cuts > 0 {
            design::message(ui, Tone::Warning, "Incomplete restart sequence. Inspect the individual cuts below.");
        }
    }
    for notice in &study.notices {
        design::message(ui, Tone::Warning, notice);
    }
    let paths = &v.editable_copy.paths;
    if !paths.is_empty() {
        let matched = paths.iter().filter(|p| p.comparison.is_some()).count();
        ui.label(format!("{} of {} product paths fit individually", matched, paths.len()));
        ui.label(design::secondary(
            "Inspect cut opens the saved path at the first failed contact when the counts agree.",
        ));
        for item in paths {
            ui.separator();
            ui.push_id(item.cut, |ui| {
                let comparison = study.preparation.cuts.get(item.cut.saturating_sub(1)).filter(|c| c.cut == item.cut);
                ui.horizontal_wrapped(|ui| {
                    ui.label(design::heading(ui, format!("Cut {} · {}", item.cut, item.role), 14.));
                    if let Some(c) = comparison {
                        if c.first_different_line.is_none() {
                            design::badge(ui, Tone::Good, "Exact block");
                        } else {
                            design::badge(ui, Tone::Warning, "Check block");
                        }
                    }
                    if let Some(m) = &item.comparison {
                        ui.label(format!(
                            "{} · {:.4} / {:.4} mm",
                            item.geometry.as_deref().unwrap_or("Path"),
                            m.original_to_drawing_mm,
                            m.drawing_to_original_mm
                        ))
                        .on_hover_text("Largest point gap to the drawing and back to the original");
                    }
                    if let Some(k) = p.programs.trace.iter().position(|c| c.number == item.cut)
                        && ui.small_button("Inspect cut").clicked()
                    {
                        cursor.select_path(false);
                        cursor.cut = k;
                        cursor.point =
                            comparison.and_then(|c| c.contacts.original_point).unwrap_or(1).saturating_sub(1);
                        cursor.jump = None;
                        *selected = 6;
                    }
                });
                if let Some(c) = comparison {
                    ui.label(design::secondary(format!(
                        "Travel gap {:.4} mm  ·  Entry {:.4} mm  ·  Tool {:.3}°  ·  Points {} → {}",
                        c.ordered_gap_mm, c.entry_gap_mm, c.tool_gap_degrees, c.original_points, c.native_points
                    )));
                    if !c.differences.is_empty() {
                        let fields = c
                            .differences
                            .iter()
                            .copied()
                            .filter(|k| {
                                !k.starts_with("supplied-") && !k.starts_with("process-") && !k.starts_with("span-")
                            })
                            .map(|s| s.replace('-', " "))
                            .collect::<Vec<_>>();
                        let message = if fields.is_empty() {
                            "Differences with added inputs".to_string()
                        } else {
                            format!("Drawing differs in {}", fields.join(", "))
                        };
                        ui.label(message).on_hover_text(format!(
                            "All checks that differ, including extra inputs\n{}",
                            c.differences.join(", ")
                        ));
                    }
                    let mut last_contacts = None;
                    for (label, data) in [
                        ("Drawing", Some(&c.contacts)),
                        ("With lift requests", c.supplied_contacts.as_ref()),
                        ("With leads", c.process.as_ref().map(|s| &s.contacts)),
                        ("With finishes", c.spans.as_ref().map(|s| &s.contacts)),
                    ] {
                        let Some(data) = data else { continue };
                        if last_contacts != Some(data) {
                            ui.label(design::secondary(format!("{label} · {}", data.note())));
                        }
                        last_contacts = Some(data);
                    }
                    let mut previous = None;
                    for (label, check) in [
                        ("Drawing", Some(&c.restarts)),
                        ("With lift requests", c.supplied_restarts.as_ref()),
                        ("With leads", c.process.as_ref().map(|s| &s.restarts)),
                        ("With finishes", c.spans.as_ref().map(|s| &s.restarts)),
                    ] {
                        let Some(r) = check else { continue };
                        let next = r.note(true).or_else(|| r.note(false));
                        if next != previous
                            && let Some(note) = &next
                        {
                            let text = format!("{label} · {note}");
                            let change = r.side_changes.iter().find(|d| d.opposite).or_else(|| r.side_changes.first());
                            let text = if let Some(d) = change { format!("{text}\n{}", d.summary()) } else { text };
                            if r.first_opposite.is_some() || r.error.is_some() {
                                design::message(ui, Tone::Warning, &text);
                            } else {
                                ui.label(design::secondary(text));
                            }
                        }
                        previous = next;
                    }
                    if let Some(span) = &c.spans
                        && (span.measured || span.mark_heights)
                    {
                        let result = span
                            .first_different_line
                            .map_or_else(|| "exact cut block".to_string(), |n| format!("first difference at line {n}"));
                        let what = if span.mark_heights { "mark heights" } else { "finishing spans" };
                        ui.label(format!("With measured {what}  ·  {} points  ·  {result}", span.points));
                    }
                    if c.original_down_request {
                        let lift = |down| if down { "down" } else { "lift" };
                        ui.label(format!(
                            "Travel requested down  ·  Original {}  ·  New {}  ·  With request {}",
                            lift(c.original_head_down),
                            lift(c.native_head_down),
                            c.supplied_head_down.map(lift).unwrap_or("unavailable")
                        ));
                    }
                    let mut previous = None;
                    for (label, data) in [
                        ("Drawing", c.setup.as_ref()),
                        ("With lift requests", c.supplied_setup.as_ref()),
                        ("With leads", c.process.as_ref().and_then(|s| s.setup.as_ref())),
                        ("With finishes", c.spans.as_ref().and_then(|s| s.setup.as_ref())),
                    ] {
                        let Some(data) = data else { continue };
                        let mut notes = if data.changes.is_empty() {
                            data.note()
                        } else {
                            data.changes.iter().map(|d| d.note()).collect::<Vec<_>>().join("\n")
                        };
                        if let Some(diff) = data.travel {
                            notes.push('\n');
                            notes.push_str(&diff.note());
                        }
                        if previous.as_ref() != Some(&notes) && (!data.exact || data.travel.is_some() || previous.is_some()) {
                            ui.label(design::secondary(format!("{label} · Setup · {notes}")));
                        }
                        previous = Some(notes);
                    }
                    if c.original_kerf_side != c.native_kerf_side {
                        ui.label(format!("Kerf side {} → {}", c.original_kerf_side, c.native_kerf_side));
                    }
                    if c.original_rows != c.native_rows {
                        ui.label(format!("Rows {:?} → {:?}", c.original_rows, c.native_rows));
                    }
                    if let Some(n) = c.first_different_line {
                        ui.label(design::secondary(format!("First difference at line {n} of this cut")));
                    }
                }
                if let Some(reason) = &item.reason {
                    design::message(ui, Tone::Warning, reason);
                }
            });
        }
    }
}

fn lt8_panel(
    app: &mut App,
    ui: &mut egui::Ui,
    p: &mut tubeplan::Lt8Review,
    selected: &mut usize,
    cursor: &mut path::Cursor,
    form: &mut CopyForm,
    height: f32,
) -> bool {
    let mut close = false;
    let v = &p.programs.verification;
    let blocked = p.require_design_match().err();
    ui.horizontal_wrapped(|ui| {
        ui.label(design::heading(ui, format!("LT8 {}  ·  {}", v.software, p.source), 18.0));
        if v.verified() {
            design::badge(ui, Tone::Good, "Saved CAM matches").on_hover_text(
                "The programs, checked index fields and coordinates agree with the original CAM. New cuts are checked separately.");
            let c=&v.native_study.preparation.summary;
            if c.cuts>0 && v.native_study.preparation.error.is_none(){
                let n=c.count("blocks");
                design::badge(ui, if n==c.cuts {Tone::Good} else {Tone::Warning}, &format!("New drawing · {n}/{} exact cuts",c.cuts))
                    .on_hover_text("Complete cut blocks built from the drawing alone. See Compare cuts for the separate process checks.");
            }
        } else if v.frames.error.is_some(){
            design::badge(ui, Tone::Warning, "Check path coordinates");
        } else {
            design::badge(ui, Tone::Warning, "Check programs or indexes");
        }
        if blocked.is_some() {
            design::badge(ui, Tone::Danger, "Check design before copying");
        } else if p.design.is_some() {
            design::badge(ui, Tone::Good, "Design sizes agree");
        }
        if let Some(r) = &v.rebuild && r.status != "match" {
            design::badge(ui, Tone::Warning, "Check stored records").on_hover_text(r.message());
        }
        if v.nesting.error.is_some() {
            design::badge(ui, Tone::Warning, "Check nesting");
        }
        if v.stock_profile.error.is_some() {
            design::badge(ui, Tone::Warning, "Check stock");
        }
    });
    ui.label(design::secondary(format!(
        "Machine {}  ·  Section {}  ·  {}  ·  {}",
        v.machine,
        v.section,
        design::count(v.contours, "contour"),
        design::count(v.height_samples, "height sample")
    )));
    ui.horizontal_wrapped(|ui| {
        let names = ["Main", "Straight trim", "Supports", "Scrap", "Weld pre-clean"];
        for (i, check) in v.outputs.iter().enumerate() {
            let suffix = match check.status {
                "match" => "",
                "not_applicable" => " (n/a)",
                _ => " !",
            };
            if lt8_choice(ui, "LT8 output", *selected == i, format!("{}{suffix}", names[i])) {
                *selected = i;
            }
        }
        if lt8_choice(ui, "LT8 checks", *selected == 5, "Checks".into()) {
            *selected = 5;
        }
        if !v.editable_copy.paths.is_empty() && lt8_choice(ui, "Drawing comparison", *selected == 8, "Compare cuts".into()) {
            *selected = 8;
        }
        if (v.editable_copy.available || v.repair.is_some()) && lt8_choice(ui, "Fresh outputs", *selected == 15, "Fresh outputs".into()) {
            *selected = 15;
        }
        if v.calculated.is_some() && lt8_choice(ui, "Saved settings", *selected == 14, "Target".into()) {
            *selected = 14;
        }
        if lt8_choice(ui, "Saved ends", *selected == 13, "Part ends".into()) {
            *selected = 13;
        }
        if v.offsets.table && lt8_choice(ui, "Cut shifts", *selected == 12, "Cut shifts".into()) {
            *selected = 12;
        }
        if v.rebuild.is_some() && lt8_choice(ui, "Stored records", *selected == 11, "Stored records".into()) {
            *selected = 11;
        }
        if lt8_choice(ui, "Compare design", *selected == 10, "Compare design".into()) {
            *selected = 10;
        }
        path_tabs(ui, selected, !p.programs.stock_path().is_empty());
        if p.programs.repair_drawing.is_some() && lt8_choice(ui, "Review repair", *selected == 7, "Review repair".into()) {
            *selected = 7;
        }
        if p.programs.drawing.is_some() && lt8_choice(ui, "Copy to job", *selected == 7, "Copy to job".into()) {
            *selected = 7;
        }
    });
    if !matches!(*selected, 6 | 9) {cursor.leave_path()}
    if *selected == 16 {
        head::saved(ui, &mut p.programs, selected, cursor, height);
        return false;
    }
    if *selected == 10 {
        drawing::compare(ui, p, height);
        design::message(ui, Tone::Warning, p.warning);
        return false;
    }
    if *selected == 15 {
        fresh::show(ui, v, height);
        design::message(ui, Tone::Warning, p.warning);
        return false;
    }
    if *selected == 14 && let Some(c) = &v.calculated {
        target::applied(ui, &c.setting_check, &v.settings_sha256, height);
        design::message(ui, Tone::Warning, p.warning);
        return false;
    }
    if *selected == 13 {
        if ends::show(ui, &v.end_check, &p.programs.trace, v.offsets.applied, cursor, height) {
            *selected = 6;
        }
        design::message(ui, Tone::Warning, p.warning);
        return false;
    }
    if *selected == 12 {
        if let Some(cut) = offsets::show(ui, &p.programs, height) {
            cursor.select_path(false);
            cursor.cut = cut;
            cursor.point = 0;
            cursor.jump = None;
            *selected = 6;
        }
        design::message(ui, Tone::Warning, p.warning);
        return false;
    }
    if *selected == 11 && let Some(r) = &v.rebuild {
        rebuild::show(ui, r, height);
        design::message(ui, Tone::Warning, p.warning);
        return false;
    }
    if *selected == 7 {
        if let Some(reason) = &blocked {
            design::message(ui, Tone::Danger, reason);
            ui.label("Use Compare design to review the source.");
        } else {
            close = form.show(app, ui, p, height, selected, cursor);
        }
    } else if matches!(*selected, 6 | 9) {
        let trim = *selected == 9;
        let trace = if trim { p.programs.stock_path() } else { &p.programs.trace };
        if trim && p.programs.trim_trace.is_empty() {
            ui.label(design::secondary("This part serves as the stock trim. Both views use the same program."));
        }
        if trace_panel(ui, trace, p.programs.section.as_ref(), cursor, height, trim, false, 1) {
            *selected = usize::from(trim);
        }
    } else if *selected == 8 {
        egui::ScrollArea::vertical().id_salt("lt8_drawn_cuts").max_height(height).show(ui, |ui| {
            compare_cuts(ui,p,selected,cursor);
        });
    } else if *selected == 5 {
        egui::ScrollArea::vertical().id_salt("lt8_checks").max_height(height).show(ui, |ui| {
            if let Some(f)=&v.calculated {
                if !f.intermediate_unloads.is_empty() {
                    let cuts=f.intermediate_unloads.iter().take(10).map(usize::to_string).collect::<Vec<_>>().join(", ");
                    let more=if f.intermediate_unloads.len()>10 {", …"}else{""};
                    design::message(ui,Tone::Warning,&format!("Intermediate unload · Cut {cuts}{more}. Check the release turns and clearances. Synthetic tests only."));
                }
                if let Some(warning)=f.compensation.warning(){
                    design::message(ui,Tone::Warning,&warning);
                }
            }
            let summary=&v.native_study.preparation.summary;
            if summary.cuts>0 && v.native_study.preparation.error.is_none(){
                ui.label(format!("New drawing  ·  {} of {} contact sequences  ·  {} matching face divisions  ·  {} exact cut blocks",
                    summary.count("contacts"),summary.cuts,summary.count("faces"),summary.count("blocks")))
                    .on_hover_text("See Compare cuts to check individual contacts, lead and finish choices, restart marks and program lines.");
                if summary.restarts.opposite_sides + summary.span_restarts.opposite_sides>0{
                    design::message(ui,Tone::Warning,"Opposite restart directions. Review the affected cuts under Compare cuts.");
                }
            }
            setup::overall(ui, &v.setup, Some(&v.saved_setup));
            ui.label(format!("CAM {}  ·  Paths in {}  ·  Drawing in {}  ·  Programs in mm", v.cam_format, v.cam_unit, v.drawing_unit));
            ui.label(design::secondary(format!("Cases  ·  {}", v.cases.iter().copied().collect::<Vec<_>>().join(", "))));
            if let Some(e)=&v.frames.error{
                design::message(ui,Tone::Warning,e);
            }else{
                ui.label(format!("{} saved positions agree  ·  {} face starts  ·  {} reverse records",v.frames.points,v.frames.face_starts,v.frames.reverse_points));
                ui.label(format!("{} reference angles checked  ·  {} angle maxima  ·  {} incomplete maxima",
                    v.frames.reference_angles, v.frames.angle_peaks, v.frames.incomplete_peaks));
                ui.label(format!("{} of {} cutting-front angles recorded  ·  Largest magnitude {:.5}°", v.frames.front_angles, v.frames.points, v.frames.max_abs_front_deg));
                let links = &v.frames.travel;
                ui.label(format!("{} signed angle limits  ·  {} incomplete limits  ·  {} forward and {} reverse travel endpoints",
                    v.frames.signed_limits, v.frames.incomplete_limits, links.forward_endpoints, links.reverse_endpoints));
                if links.head_flags > 0 {
                    ui.label(format!("{} of {} head flags checked  ·  {} requested head-down transfers",
                        links.head_flags, 2 * v.contours, links.requested_transfers));
                }
                exchange::route(ui,&v.frames,false);
                if let Some(c) = &v.transfer_estimates.forward { transfer_result(ui, "Forward", c); }
                if let Some(c) = &v.transfer_estimates.reverse { transfer_result(ui, "Reverse", c); }
            }
            if v.package.status=="match" {
                ui.label(format!("Compact structure  ·  {} blocks checked",v.package.blocks));
            } else if let Some(reason)=&v.package.error {
                design::message(ui, Tone::Warning, &format!("Package unverified. {reason}"));
            }
            if let Some(r) = &v.rebuild {
                ui.label(r.message());
                if let Some(reason) = &r.error {
                    design::message(ui, Tone::Warning, reason);
                }
            }
            for index in &v.indexes {
                let name=match index.name { "part_index"=>"Part geometry", "machine_index"=>"Machine calculations", _=>"Effective options" };
                let state=match index.status { "match"=>format!("{} fields match",index.checked), "not_applicable"=>"No applicable fields".into(), _=>index.reason() };
                let extra=if index.unchecked>0 {format!("  ·  {} unchecked",index.unchecked)}else{String::new()};
                ui.label(format!("{name}  ·  {state}{extra}"));
            }
            ui.separator();
            ui.label(design::heading(ui, "Stock profile", 14.0));
            let w = &v.wall_check;
            if w.samples > 0 {
                ui.label(format!("Uncut stock  ·  {} of {} cut points measured  ·  {} facing another wall", w.measured, w.samples, w.next_wall));
                if w.compared > 0 {
                    ui.label(design::secondary(format!(
                        "Saved depth  ·  {} of {} within 0.0002 mm  ·  Largest difference {:.4} mm",
                        w.within_band, w.compared, w.max_difference_mm
                    ))).on_hover_text("The saved depth can be interpolated between contacts. This comparison leaves the program unchanged.");
                }
            }
            let geometry = &v.stock_geometry;
            if let Some(s) = geometry.calculated {
                let [y,z] = s.centre_yz_mm;
                ui.label(format!("Redrawn section  ·  {:.3} mm²  ·  Balance Y {y:.3}, Z {z:.3} mm  ·  Outer radius {:.5} mm",
                    s.area_mm2, s.outer_radius_mm));
            }
            let edges=&geometry.outline;
            if edges.status=="match" {
                ui.label(format!("Material outline  ·  {} lines, {} arcs and {} circles agree  ·  Largest difference {:.6} mm",
                    edges.lines,edges.arcs,edges.circles,edges.max_error_mm));
            }
            if geometry.status == "match" {
                ui.label(format!("{} transverse reaches, both radii and {} resting lines agree with the drawing.",
                    geometry.across_positions, geometry.planes));
            } else if let Some(e) = &geometry.error {
                design::message(ui, Tone::Warning, &format!("Stock geometry {}. {e}", geometry.status));
            }
            let profile = &v.stock_profile;
            if let Some(e) = &profile.error {
                design::message(ui, Tone::Warning, e);
            } else if profile.status == "match" {
                ui.label(format!("{} heights match  ·  {} to {} mm  ·  {} border elements",profile.support_positions,
                    fmt(profile.min_mm),fmt(profile.max_mm),profile.border_elements));
                let mass = if profile.mass_centre=="both" { "stock and part" } else { profile.mass_centre };
                ui.label(format!("{}  ·  Centre of mass matches the {mass}",design::count(profile.resting_planes,"resting plane")));
            } else {
                ui.label(design::secondary("No stock profile to compare."));
            }
            ui.separator();
            ui.label(design::heading(ui, "Part nesting", 14.0));
            if let Some(n) = &v.nesting.record {
                ui.label(format!("Drawing {} mm  ·  Geometry span {} mm", fmt(n.drawing_mm), fmt(n.cut_span_mm)));
                ui.label(design::secondary(format!("Saved weld angle {}°  ·  Check alignment separately", fmt(n.weld_degrees))));
                for (label, end) in [("Start", &n.start), ("Separation", &n.separation)] {
                    let mut detail = format!("{label}  ·  {}", end.kind);
                    if let Some(i) = end.cut {
                        detail.push_str(&format!("  ·  Cut {i}"));
                    }
                    if let Some(check) = &end.profile {
                        detail.push_str(&format!("  ·  {} stored  ·  {} positions checked",end.shape_samples,check.positions_checked));
                        if check.positions_checked > 0 {
                            detail.push_str(&format!("  ·  Max gap {:.4} mm",check.max_error_mm));
                        }
                    }
                    if end.common_cut {
                        detail.push_str("  ·  Common-cut data");
                    }
                    ui.label(detail);
                }
            } else if v.nesting.status == "missing" {
                ui.label(design::secondary("No part nesting record."));
            }
            if let Some(reason) = &v.nesting.error {
                design::message(ui, Tone::Warning, reason);
            }
            ui.separator();
            if let Some(reason)=&v.editable_copy.reason {
                ui.label(design::secondary(format!("Strict copy unavailable. {reason}")));
                if let Some(r)=&v.repair {
                    if r.fit.available {
                        ui.label(format!("Review repair  ·  {}  ·  Fresh geometry {} on {} paths",design::count(r.changes.len(),"change"), r.study.status, r.study.distances.paths));
                        if let Some(msg)=&r.study.error { design::message(ui,Tone::Warning,msg); }
                    } else if let Some(msg)=&r.fit.reason {
                        ui.label(design::secondary(format!("No complete repair. {msg}")));
                    }
                }
            } else if let Some(reason) = &blocked {
                design::message(ui, Tone::Danger, reason);
            } else if v.editable_copy.available {
                ui.label(format!("Copy to job available  ·  {}",design::count(v.editable_copy.features,"feature")));
            }
            ui.label(design::heading(ui, "Cutting and scrap", 14.0));
            if v.standard_joints+v.optional_joints>0 {
                ui.label(format!("Micro-joints  ·  {} standard  ·  {} optional",v.standard_joints,v.optional_joints));
            }
            if v.offsets.applied {
                ui.label(format!("{} shifted  ·  Net X {} mm  ·  Net turn {}°",design::count(v.offsets.shifted_cuts, "cut"),fmt(v.offsets.x_mm),fmt(v.offsets.a_deg)));
            }
            if let Some(f)=&v.calculated {
                if !f.intermediate_unloads.is_empty() {
                    ui.label(format!("{} before the last cut",design::count(f.intermediate_unloads.len(),"intermediate unload")));
                }
                if f.rapid_cut.available || f.rapid_cut.requested != crate::lt8::rapid::Mode::Auto {
                    if let Some(warning) = f.rapid_cut.warning {
                        design::message(ui, Tone::Warning, &format!("{}. {warning}", f.rapid_cut.description()));
                    } else {
                        ui.label(f.rapid_cut.description());
                    }
                }
                ui.label(format!("Controller kerf  ·  {} left  ·  {} right  ·  {} reported CAM offsets", f.compensation.controller_left, f.compensation.controller_right, f.compensation.applied.len()));
                let reduction=&f.scrap_reduction;
                let state=if !reduction.requested {"Not requested"}else if reduction.effective {"Enabled"}else{"Disabled"};
                ui.label(format!("Scrap reduction  ·  {state}"));
                for reason in &reduction.reasons {ui.label(*reason);}
                ui.label(format!("Cutting rows {:?}  ·  Straight trim {:?}",f.rows,f.trim_rows));
                ui.label(format!("Spindle allowance {} mm  ·  Tilt allowance {} mm",fmt(f.bounds.spindle_shift),fmt(f.bounds.tilt_bound)));
            }
            ui.separator();
            ui.label(design::heading(ui,"Stock rebuilt from dimensions",14.0));
            ui.label(design::secondary("A separate check using new drawing tolerances and no stored support heights or toolpaths."));
            for item in &v.native_stock {
                let label=match item.output { "support"=>"Supports", "straight_trim"=>"Straight trim", _=>"Weld pre-clean" };
                let state=match item.status {
                    "match"=>format!("{} lines match",item.our_lines),
                    "not_applicable"=>"No program needed".into(),
                    _=>item.error.clone().unwrap_or_else(||item.status.replace('_'," ")),
                };
                ui.label(format!("{label}  ·  {state}"));
            }
            ui.label(design::secondary("Only the listed output types and selected index fields are checked. Program times are aligned independently."));
        });
    } else {
        let check = &v.outputs[*selected];
        let label = match check.status {
            "match" => "Matches the source",
            "not_applicable" => "Not used for this section",
            "line_endings" => "Line endings differ",
            "missing" => "No reference in this file",
            "unexpected" => "Unexpected output in the source",
            "different" => "Differs from the source",
            _ => "Cannot compare",
        };
        let first =
            check.first_different_line.map(|n| format!("  ·  First difference on line {n}")).unwrap_or_default();
        ui.label(design::heading(ui, format!("{label}  ·  {} lines{first}", check.our_lines), 13.5));
        if let Some(e) = &check.error {
            design::message(ui, Tone::Danger, e);
        }
        if let Some(text) = p.programs.text(*selected) {
            program_lines(ui, text, (height - 70.0).max(70.0), *selected, 0, cursor);
        }
    }
    for note in &v.notices {
        design::message(ui, Tone::Warning, note);
    }
    design::message(ui, Tone::Warning, p.warning);
    close
}

fn path_tabs(ui: &mut egui::Ui, selected: &mut usize, trim: bool) {
    if lt8_choice(ui, "Cut trace", *selected == 6, "Path".into()) {
        *selected = 6;
    }
    if trim && lt8_choice(ui, "Trim path", *selected == 9, "Trim path".into()) {
        *selected = 9;
    }
    if lt8_choice(ui, "Head clearance", *selected == 16, "Head".into()) {
        *selected = 16;
    }
}

/// TU55. The same trace is attached to a paired repost and to an
/// estimated native design. Switch to Main to inspect the exact block.
/// TU324. Point indices refer to the full prepared path, including
/// repeated starts. Select the exact occurrence before inspecting a row.
pub(crate) fn rest_note(p: &crate::lt8calc::rest::Position) -> String {
    let prior = if let (Some(n), Some(edge)) = (p.earlier_cut, p.earlier_edge_mm) {
        format!("Edge from cut {n} at {} mm · extra {} mm", fmt(edge), fmt(p.extra_mm))
    } else {
        "No earlier edge".into()
    };
    let output = match p.commanded_mm {
        Some(v) => format!("Command {} mm", fmt(v)),
        None => "Normal position · no command".into(),
    };
    format!(
        "Steady rest · {} of {} mm\nHead {} · jet {} · waste {} mm\n{prior}\nShift {} + offset {} mm\n{output}",
        fmt(p.required_mm), fmt(p.limit_mm), fmt(p.head_mm), fmt(p.jet_mm),
        fmt(p.slug_mm), fmt(p.shift_mm), fmt(p.offset_mm),
    )
}

// ui-check tube-program inspect_trim_and_return_to_the_saved_part_point_in_both_lt8_reviews
fn restart_controls(ui: &mut egui::Ui, cut: &crate::lt8::trace::Cut, cursor: &mut path::Cursor) -> bool {
    let r = &cut.restarts;
    if let Some(msg) = &r.error {
        design::message(ui, Tone::Warning, msg);
        return false;
    }
    if r.decisions.is_empty() { return false; }
    let mut jump = false;
    ui.horizontal_wrapped(|ui| {
        let (before, _, after) = r.around(cursor.point + 1);
        if ui.add_enabled(before.is_some(), egui::Button::new("Previous restart")).clicked()
            && let Some(p) = before { cursor.point = p - 1; }
        if ui.add_enabled(after.is_some(), egui::Button::new("Next restart")).clicked()
            && let Some(p) = after { cursor.point = p - 1; }
        if let Some(d) = r.around(cursor.point + 1).1 {
            ui.label(format!("Restart {} of {}  ·  Line {}  ·  Row {}", d.number, r.decisions.len(), d.line, d.row))
                .on_hover_text(format!("Source face {}, point {}. The restart row comes from face {}.", d.at[0], d.at[1], d.row_face));
            if ui.button("Restart line").clicked() {
                cursor.jump = Some([d.line, d.line]);
                jump = true;
            }
        } else {
            ui.label(design::secondary(format!("{} restart markers  ·  {} tied  ·  {} reversed at left end",
                r.totals.contacts, r.totals.tied, r.totals.reversed))).on_hover_text(r.totals.summary());
        }
    });
    if let Some(d) = r.around(cursor.point + 1).1 {
        let step = d.step;
        let [u, v, w] = step.direction.map(crate::lt8::num3);
        let limit = if step.reversed { "reversed at left end" } else { "side kept" };
        let [x, y, z] = r.anchor_mm.map(fmt);
        let next = match step.next {
            Some([f, p]) => format!("Next contact on face {f}, point {p}."),
            None => "No next contact over 0.1 mm away. Using the Y axis.".to_string(),
        };
        ui.label(format!("From {}  ·  {}  ·  {limit}  ·  Side [{u}, {v}, {w}]", r.anchor, step.pick.label()))
            .on_hover_text(format!("Incoming point [{x}, {y}, {z}] mm. {next} Side step {} mm. Part starts at X {} mm.",
                fmt(r.step_mm), fmt(r.min_x_mm)));
        let measure = |v: f64| if v != 0. && v.abs() < 1e-6 { format!("{v:.3e}") } else { crate::lt8::num(v, 7) };
        let text = format!("Projection {} mm  ·  Proposed left clearance {} mm", measure(step.projection_mm), measure(step.margin_mm));
        let tone = if step.small_projection() || step.near_limit() { ui.visuals().warn_fg_color } else { ui.visuals().text_color() };
        ui.colored_label(tone, text).on_hover_text("The projection measures the approach along the first side. A negative clearance reverses the proposed step. Values within 0.0001 mm of either threshold are highlighted for review.");
    }
    jump
}

/// TU421–422. A printed point may own multiple separated ranges.
/// The cut inspection includes references that have no movement line.
// ui-check tube-program inspect_trim_and_return_to_the_saved_part_point_in_both_lt8_reviews
fn motion_controls(ui: &mut egui::Ui, cut: &crate::lt8::trace::Cut, cursor: &mut path::Cursor) -> bool {
    if let Some(reason) = &cut.motion.issue {
        design::message(ui, Tone::Warning, reason);
        return false;
    }
    let counts = cut.motion.totals;
    let mut jump = false;
    ui.horizontal_wrapped(|ui| {
        let (back, next) = cut.printed_neighbors(cursor.point);
        if ui.add_enabled(back.is_some(), egui::Button::new("Previous move")).clicked()
            && let Some(k) = back
        {
            cursor.point = k;
        }
        if ui.add_enabled(next.is_some(), egui::Button::new("Next move")).clicked()
            && let Some(k) = next
        {
            cursor.point = k;
        }
        if let Some(link) = cut.at(cursor.point).and_then(|(_, _, p)| p.output.as_ref()) {
            let label = if let Some(n) = link.previous {
                if link.status == "Move" {
                    format!("From point {n}")
                } else {
                    format!("{} · From point {n}", link.status)
                }
            } else {
                link.status.to_owned()
            };
            ui.label(design::secondary(label)).on_hover_text(counts.summary());
            if link.spans.is_empty() {
                ui.label(design::secondary("No separate move"));
            }
            let all_conditional = !link.spans.is_empty() && link.spans.iter().all(|s| s.conditional);
            if all_conditional {
                ui.label(design::secondary("Conditional")).on_hover_text("The control selects which conditions apply.");
            }
            for (i, span) in link.spans.iter().enumerate() {
                let [a, b] = span.program_lines;
                let group = if a == b { a.to_string() } else { format!("{a}–{b}") };
                let guard = if span.conditional && !all_conditional { " · Conditional" } else { "" };
                if ui.available_width() < 166. + if guard.is_empty() { 0. } else { 90. } {
                    ui.end_row();
                }
                ui.label(format!("{group}{guard}")).on_hover_text(format!("{} · {} cycles", span.name, span.cycles));
                let response = ui
                    .push_id((a, b), |ui| {
                        let button =
                            if i == 0 { egui::Button::new("Move lines") } else { egui::Button::new("Boundary lines") };
                        ui.add(button.wrap_mode(egui::TextWrapMode::Extend))
                    })
                    .inner;
                if response
                    .on_hover_text("Open the printed range for this point. Conditional calls depend on the control.")
                    .clicked()
                {
                    cursor.jump = Some([a, b]);
                    jump = true;
                }
            }
        }
    });
    jump
}

// ui-check tube-program inspect_trim_and_return_to_the_saved_part_point_in_both_lt8_reviews
fn trace_panel(
    ui: &mut egui::Ui,
    trace: &[crate::lt8::trace::Cut],
    section: Option<&crate::engine::tube::Section>,
    cursor: &mut path::Cursor,
    height: f32,
    trim: bool,
    estimated: bool,
    program: usize,
) -> bool {
    cursor.select_path(trim);
    if cursor.playback.is_some() {
        return playback::show(ui, trace, section, cursor, height)
    }
    if trace.is_empty() {
        ui.label("No prepared cuts.");
        return false;
    }
    let mut jump = false;
    cursor.cut = cursor.cut.min(trace.len() - 1);
    egui::ScrollArea::vertical().id_salt(("lt8_path_controls", trim)).max_height(height).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            let before = cursor.cut;
            if ui.add_enabled(cursor.cut > 0, egui::Button::new("Previous cut")).clicked() {
                cursor.cut -= 1;
            }
            let mut n = cursor.cut + 1;
            if ui.add(egui::DragValue::new(&mut n).range(1..=trace.len()).prefix("Cut ")).changed() {
                cursor.cut = n - 1;
            }
            ui.label(format!("of {}", trace.len()));
            if ui.add_enabled(cursor.cut + 1 < trace.len(), egui::Button::new("Next cut")).clicked() {
                cursor.cut += 1;
            }
            if cursor.cut != before {
                cursor.point = 0;
            }
            if ui.button("Play path").on_hover_text("Review all prepared cuts from this point, including conditional commands").clicked(){
                cursor.play(trace,trim,program,None);
            }
            if ui.selectable_label(cursor.show_setup, "Cut setup").on_hover_text("Switch between setup fields and prepared points").clicked() {
                cursor.show_setup = !cursor.show_setup;
            }
            let c = &trace[cursor.cut];
            ui.label(design::heading(ui, c.operation, 14.0));
            ui.label(format!("Lines {}–{}", c.program_lines[0], c.program_lines[1]));
            if c.motion.totals.complete() {
                let t = c.motion.totals;
                design::badge(ui, Tone::Good, &format!("{} moves checked", t.moves))
                    .on_hover_text(format!("{} · {} numeric fields checked",t.summary(),t.fields));
            }
            let show = if trim { ui.button("Show in trim") } else { ui.button("Show in main") };
            if show.clicked() {
                cursor.jump = Some(c.program_lines);
                jump = true;
            }
        });
        if let Some(issue)=&cursor.play_issue {design::message(ui,Tone::Warning,issue);}
        let cut = &trace[cursor.cut];
        if cursor.show_setup {
            jump |= setup::show(ui, cut, cursor);
            return;
        }
        if let Some(reason) = &cut.setup.issue { design::message(ui, Tone::Warning, reason); }
        let last = cut.points.saturating_sub(1);
        cursor.point = cursor.point.min(last);
        ui.horizontal_wrapped(|ui| {
            ui.label(design::secondary(format!(
                "X {} to {} mm  ·  Turn {}°  ·  Max head tilt {}°  ·  Kerf side {}",
                fmt(cut.x_range_mm[0]),
                fmt(cut.x_range_mm[1]),
                fmt(cut.turn_degrees),
                fmt(cut.max_head_tilt_degrees),
                cut.kerf_side
            )));
            let rest = &cut.steady_rest;
            ui.label(format!("Steady rest {} / {} mm", fmt(rest.required_mm), fmt(rest.limit_mm)))
                .on_hover_text(rest_note(rest));
            if cut.cam_kerf_applied { design::badge(ui, Tone::Warning, "CAM offset reported"); }
            if cut.rapid_cut { design::badge(ui, Tone::Info, "Rapid cutting"); }
            if cut.number > 1 {
                ui.label(if cut.head_down { "Travel with head down" }
                    else if cut.requested_head_down { "Lift overrides head-down request" } else { "Lift before cut" });
            }
            for role in ["Lead", "Cut", "Exit", "Tab", "Mark"] {
                if role == "Mark" && cut.operation != "Mark" || role == "Tab" && !cut.faces.iter().any(|f| f.code == 11)
                {
                    continue;
                }
                ui.colored_label(path::colour(role), role);
            }
            if cut.height_sample_mm.is_some() {
                ui.label("○ Height sample");
            }
        });
        let Some((_, _, q)) = cut.at(cursor.point) else {
            ui.label("Use paths=true to include point details.");
            return;
        };
        let reserve = if cut.restarts.decisions.is_empty() { 221.0 } else { 321.0 };
        path::draw(ui, section, cut, q, cursor, (height - reserve).clamp(125.0, 265.0));
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(cursor.point > 0, egui::Button::new("Previous point")).clicked() {
                cursor.point -= 1;
            }
            let mut n = cursor.point + 1;
            ui.spacing_mut().slider_width = (ui.available_width() - 255.0).clamp(80.0, 340.0);
            if ui.add(egui::Slider::new(&mut n, 1..=last + 1).show_value(false)).changed() {
                cursor.point = n - 1;
            }
            ui.label(format!("Point {} of {}", cursor.point + 1, cut.points));
            if ui.add_enabled(cursor.point < last, egui::Button::new("Next point")).clicked() {
                cursor.point += 1;
            }
        });
        jump |= motion_controls(ui, cut, cursor);
        jump |= restart_controls(ui, cut, cursor);
        if let Some((i, f, q)) = cut.at(cursor.point) {
            let [x, y, z] = q.position_mm.map(fmt);
            let [u, v, w] = q.tool.map(|x| crate::lt8::num(x,5));
            let [r, s, t] = q.normal.map(|x| crate::lt8::num(x,5));
            let tracking = if f.tracking { "on" } else { "off" };
            let switch = match q.laser_switch {
                1 => "  ·  Laser on request",
                2 => "  ·  Laser off request",
                _ => "",
            };
            let join = if q.joined { "  ·  Join" } else { "" };
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(path::colour(f.role), egui::RichText::new(f.role).strong());
                ui.label(format!(
                    "Face {i} of {}  ·  Row {}  ·  {}  ·  Tracking {tracking}{switch}{join}",
                    cut.faces.len(),
                    f.assigned_row,
                    f.row_selection.description()
                )).on_hover_text(format!("Maximum face angle {}° between the tool and the surface normal. The head tilt is measured along the bar.", crate::lt8::num3(f.max_surface_angle_degrees)));
            });
            ui.label(design::secondary(format!(
                "X {x}   Y {y}   Z {z} mm  ·  Axis [{u}, {v}, {w}]  ·  Normal [{r}, {s}, {t}]  ·  Turn {}°  ·  Face max {}°",
                fmt(q.turn_degrees),
                crate::lt8::num3(f.max_surface_angle_degrees)
            )));
            if let Some(a) = q.cam_front_degrees {
                let source = if estimated { "Estimated" } else { "Saved" };
                ui.label(format!("{source} cutting-front angle  {a:.5}°"))
                    .on_hover_text("Angle along the direction of the cut before post adjustments. The tool tilt and the row selection are separate.");
            }
            if let Some(p) = &q.before_join {
                let [x,y,z] = p.position_mm;
                ui.label(format!("Before join  ·  X {x:.5}   Y {y:.5}   Z {z:.5} mm  ·  Gap {:.5} mm  ·  Axis change {:.5}°", p.gap_mm, p.tool_gap_deg))
                    .on_hover_text("The post closed a small gap to the next start. These coordinates, the cutting-front angle and the original wall measurement belong to the earlier endpoint.");
            }
            let gauge = q.saved_wall_mm.map(|v| ("Saved", v)).or_else(|| q.prepared_wall_mm.map(|v| ("Prepared", v)));
            if let Some(wall) = q.stock {
                let mut text = format!("Uncut section  ·  Through {:.4} mm", wall.through_mm);
                if let Some(next) = wall.next_wall_mm {
                    text.push_str(&format!("  ·  Next wall at {next:.4} mm"));
                }
                if let Some((source, saved)) = gauge {
                    text.push_str(&format!("  ·  {source} CAM {saved:.4} mm"));
                    if (saved - wall.through_mm).abs() > 0.0002 {
                        text.push_str(&format!("  ·  Difference {:.4} mm", (saved - wall.through_mm).abs()));
                    }
                }
                ui.label(text).on_hover_text("Estimated from the contact along the tool line. The dashed line reaches a further wall on intact stock. Prior cuts and end shapes are excluded. The CAM gauge can be interpolated. It does not change the stock.");
            } else if let Some((source, value)) = gauge {
                ui.label(format!("{source} CAM {value:.4} mm  ·  No through measurement at this position"))
                    .on_hover_text("The CAM point gauge on a mark does not set engraving depth.");
            }
            if q.split_gauge_unset {
                ui.label(design::secondary("Scrap split  ·  CAM gauge explicitly blank"));
            }
        }
        ui.label(design::secondary(
            "Prepared positions before controller cycles. Repeated positions can change the row or tool direction.",
        ));
    });
    jump
}

fn program_lines(
    ui: &mut egui::Ui,
    text: &str,
    height: f32,
    selected: usize,
    program: usize,
    cursor: &mut path::Cursor,
) {
    let jump = cursor.jump.take();
    if let Some(range) = jump { cursor.highlight = Some((selected, program, range)); }
    let focus = cursor.highlight.filter(|(tab, id, _)| (*tab, *id) == (selected,program)).map(|(_,_,range)|range);
    let lines: Vec<_> = text.lines().collect();
    let row = ui.text_style_height(&egui::TextStyle::Monospace);
    let mut scroll = egui::ScrollArea::both().id_salt(("lt8_output", selected, program)).max_height(height);
    if let Some([line, _]) = jump {
        scroll = scroll.vertical_scroll_offset(line.saturating_sub(1) as f32 * (row + ui.spacing().item_spacing.y));
    }
    scroll.show_rows(ui, row, lines.len(), |ui, range| {
        for i in range {
            let mut label = egui::RichText::new(format!("{:>5}   {}", i + 1, lines[i])).monospace();
            if focus.is_some_and(|[a,b]| (a..=b).contains(&(i+1))) {
                label = label.background_color(th().accent_soft).color(th().accent_fg);
            }
            ui.add(egui::Label::new(label).extend());
        }
    });
}

impl Review {
    pub fn open_step(path: &Path) -> Self {
        step::Form::read(path).map_or_else(Self::StepError, Self::Step)
    }

    pub fn open_design(path: &Path) -> Self {
        crate::engine::tubebench::design::Report::read(path).map_or_else(Self::Problem, |r| Self::Design(Box::new(r)))
    }

    pub fn open_nest(path: &Path) -> Self {
        tubebpx::Review::read(path).map_or_else(Self::Problem, |r| Self::SavedNest(Box::new(r), 0))
    }

    pub fn study(result: Result<tubelt8::Review, String>) -> Self {
        result.map_or_else(Self::Problem, |r| {
            let tab = match r.programs.first() {
                _ if r.bar_check.is_some() => 18,
                Some(p) if p.package_check.is_some() => 17,
                Some(p) if p.cam_check.is_some() => 7,
                _ => 0,
            };
            Self::Study(Box::new(r), 0, tab, path::Cursor::default())
        })
    }

    fn load_lt8(path: &Path, slot: Option<u32>, target: TargetUse) -> Self {
        if let TargetUse::Inspect = target {
            return tubelt8::target::Report::read(path, slot)
                .map_or_else(Self::Problem, |p| Self::CheckTarget(Box::new(p)));
        }
        if let TargetUse::Study(t) = target {
            return tubelt8::Profile::read(path, slot).map_or_else(Self::Problem, |p| Self::Material(Box::new(p), t));
        }
        tubeplan::lt8_review(path, slot, true).map_or_else(Self::Problem, |p| {
            let v = &p.programs.verification;
            let selected = v
                .outputs
                .iter()
                .position(|o| !matches!(o.status, "match" | "not_applicable"))
                .unwrap_or(if v.verified() { 0 } else { 5 });
            Self::Lt8(Box::new(p), selected, path::Cursor::default(), CopyForm::default())
        })
    }

    pub fn open_lt8(path: &Path) -> Self {
        Self::open(path, TargetUse::Program)
    }

    pub fn open_coverage(dir: &Path) -> Self {
        matrix::Panel::finish(crate::engine::tubebench::Inspection::read(dir, None, |_, _| true).map(Box::new))
    }

    pub fn open_target(path: &Path) -> Self {
        Self::open(path, TargetUse::Inspect)
    }

    pub fn open_study(path: &Path, target: Target) -> Self {
        if let Some(why) = tubelt8::STUDY_HOLD {
            return Self::Problem(why.into());
        }
        Self::open(path, TargetUse::Study(target))
    }

    fn open(path: &Path, target: TargetUse) -> Self {
        if !matches!(target, TargetUse::Program) && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ini")) {
            return Self::load_lt8(path, None, target);
        }
        match std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| crate::engine::tubebench::slots(&b)) {
            Ok(slots) if slots.len() == 1 => Self::load_lt8(path, Some(slots[0]), target),
            Ok(slots) => Self::Targets(path.into(), slots, target),
            Err(e) => Self::Problem(e),
        }
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        match self {
            Review::Status(_) => Err("Choose the individual program reviews to save.".into()),
            Review::ReadingSet(_) => Err("Wait for the reference folder check to finish.".into()),
            Review::Coverage(panel) => tubeplan::save(path, &panel.report),
            Review::CheckingCam(_) => Err("Wait for the CAM review to finish.".into()),
            Review::ReadingStep(_) => Err("Wait for the STEP review to finish.".into()),
            Review::Step(form) => form.save(path),
            Review::StepError(e) => Err(e.clone()),
            Review::Native(r, _) => tubeplan::save_with(path, r, Some(&r.receipt)),
            Review::Lt8(p, ..) => tubeplan::save(path, p),
            Review::CheckTarget(r) => tubeplan::save(path, r),
            Review::Study(r, ..) => tubeplan::save_with(path, r, Some(&r.saved_receipt())),
            Review::SavedNest(r, _) => tubeplan::save(path, r),
            Review::Design(r) => tubeplan::save(path, r),
            Review::Section(r, ..) => tubeplan::save(path, r),
            Review::Targets(..) | Review::Material(..) | Review::Presets(..) => Err("Choose the LT8 target first.".into()),
            Review::Problem(e) => Err(e.clone()),
        }
    }
}
