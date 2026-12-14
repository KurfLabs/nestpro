//! TU32–TU34: save the bar nest with the job and review paths before writing.
use crate::{App, Screen, Tab, engine::{bars, tube::fmt, tubeplan::{self, Plan, Target}}, theme::th, ui_parts::{Icon, ribbon_button, ribbon_group}};
use crate::design::{self, Tone};
use eframe::egui;
use std::path::Path;

pub enum Review {
    Native(tubeplan::Review, usize),
    Lt8(tubeplan::MainProgram),
    Problem(String),
}

impl App {
    fn bar_plan(&self) -> Option<&Plan> {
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
                self.status = format!("Nested {} on {}.", design::count(self.job_work().tube_pieces, "piece"), design::count(n, "bar"));
            }
            Err(e) => self.status = e,
        }
    }

    pub fn tube_program_buttons(&mut self, ui: &mut egui::Ui, part: Option<usize>) {
        ribbon_group(ui, "Programming", |ui| {
            if ribbon_button(ui, Icon::Program, "Create part\nprogram", false, part.is_some(),
                "Review one copy of the selected design without nesting").clicked() {
                self.create_tube_program(part, None);
            }
            if ribbon_button(ui, Icon::Bars, "Open\nbars", false, true,
                "Nest all ordered tube pieces and create bar programs").clicked() {
                self.screen = Screen::Bars;
                self.tab = Tab::Home;
            }
            if ribbon_button(ui, Icon::Folder, "LT8 from\nBPF", false, true,
                "Regenerate the LT8 main program for review from a separate BPF file with its own CAM and machine settings").clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("Tube part with LT8 settings", &["bpf","BPF"]).pick_file() {
                self.status.clear();
                self.tube_review = Some(tubeplan::lt8_review(&path).map_or_else(Review::Problem, Review::Lt8));
            }
        });
    }

    pub fn create_tube_program(&mut self, part: Option<usize>, bar: Option<usize>) {
        self.status.clear();
        let target = if let Some(i) = part { Target::Part(i) } else if let Some(i) = bar { Target::Bar(i) } else { Target::All };
        let result = if part.is_none() && self.bars_draft_changed() {
            Err("Nest bars with the new settings before creating a program.".into())
        } else {
            tubeplan::Review::make(&self.job_name, self.tube_parts(), self.bar_plan(), target)
        };
        self.tube_review = Some(result.map_or_else(Review::Problem, |r| Review::Native(r, 0)));
    }

    pub fn tube_review_window(&mut self, ctx: &egui::Context) {
        let Some(mut review) = self.tube_review.take() else { return };
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("tube_program_review")).show(ctx, |ui| {
            design::window_body(ui);
            let size = ctx.content_rect().size();
            ui.set_width((size.x - 70.0).clamp(260.0, 790.0));
            let height = (size.y - 348.0).clamp(90.0, 402.0);
            match &mut review {
                Review::Problem(e) => {
                    ui.label(design::heading(ui, "Check the tube program", 19.0));
                    design::message(ui, Tone::Warning, e);
                }
                Review::Lt8(p) => {
                    ui.label(design::heading(ui, format!("LT8 main program  ·  {}", p.source), 19.0));
                    design::message(ui, Tone::Warning, p.warning);
                    egui::ScrollArea::both().max_height(height).show(ui, |ui| { ui.monospace(&p.main_program); });
                }
                Review::Native(r, i) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(design::heading(ui, "Tube program", 19.0));
                        design::badge(ui, Tone::Info, "Offline review");
                        if r.programs.len() > 1 {
                            ui.separator();
                            if ui.add_enabled_ui(*i > 0, |ui| ui.button("Previous bar").clicked()).inner { *i -= 1; }
                            if ui.add_enabled_ui(*i + 1 < r.programs.len(), |ui| ui.button("Next bar").clicked()).inner { *i += 1; }
                            ui.label(design::secondary(format!("{} of {}", *i + 1, r.programs.len())));
                        }
                    });
                    // Derive the heading and rows from the same selection.
                    let p = &r.programs[*i];
                    let scope = if let Some(first) = r.first_bar { format!("Bar {}", first + *i) } else { p.pieces[0].name.clone() };
                    design::toolbar().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(design::heading(ui, scope, 15.0));
                            ui.label(design::secondary(format!("{}  ·  {} mm  ·  {}  ·  {} mm", r.job, p.section.label(), p.material, fmt(p.length))));
                        });
                        ui.label(design::heading(ui, p.summary(), 13.5).color(th().accent_fg));
                        if r.first_bar.is_none() {
                            ui.label(design::secondary(format!("Reviewing one copy of {} ordered.", p.pieces[0].ordered)));
                        }
                    });
                    ui.add_space(4.0);
                    egui::ScrollArea::both().id_salt(("program_cuts", *i)).max_height(height).show(ui, |ui| {
                        egui::Grid::new(("cut_order", *i)).striped(true).spacing([16.0, 6.0]).min_row_height(23.0).show(ui, |ui| {
                            for label in ["Cut", "Piece", "Reference", "Piece X (mm)", "Cut path", "Start X (mm)", "Cut (mm)", "Points"] {
                                ui.label(design::caption(ui, label));
                            }
                            ui.end_row();
                            for (k, cut) in p.cuts.iter().enumerate() {
                                let piece = &p.pieces[cut.piece - 1];
                                ui.label((k+1).to_string());
                                ui.label(cut.piece.to_string());
                                ui.label(&piece.name);
                                ui.label(format!("{} to {}", fmt(piece.start), fmt(piece.end)));
                                ui.label(&cut.label);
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
            if self.status.starts_with("Review not saved.") { design::message(ui, Tone::Danger, &self.status); }
            design::actions(ui, |ui| {
                if !matches!(review, Review::Problem(_)) && design::primary(ui, "Save review…", true).clicked() {
                    let name = match &review {
                        Review::Native(r, _) if r.first_bar.is_none() => "part-review.json",
                        Review::Native(..) => "bar-review.json",
                        _ => "lt8-review.json",
                    };
                    if let Some(out) = rfd::FileDialog::new().set_file_name(name).add_filter("Tube review", &["json"]).save_file() {
                        let out = if out.extension().is_none() { out.with_extension("json") } else { out };
                        match crate::shared::may_write_in(&out, &self.versions(), "Tube review").and_then(|_| review.save(&out)) {
                            Ok(()) => {
                                self.status = format!("Saved offline review to {}.", out.display());
                                close = true;
                            }
                            Err(e) => self.status = format!("Review not saved. {e}"),
                        }
                    }
                }
                if ui.button("Close").clicked() { close = true; }
            });
        });
        if !close && !modal.should_close() { self.tube_review = Some(review); }
    }
}

impl Review {
    fn save(&self, path: &Path) -> Result<(), String> {
        match self {
            Review::Native(r, _) => tubeplan::save(path, r),
            Review::Lt8(p) => tubeplan::save(path, p),
            Review::Problem(e) => Err(e.clone()),
        }
    }
}
