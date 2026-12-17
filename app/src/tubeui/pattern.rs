//! TU408–413. Review the whole pattern before changing the job.
use super::{App, Camera, Shape, Tone, TubePart, design, egui, feature_field, step_preview, tube};
use crate::engine::tubeprogram::MAX_FEATURES;
use tube::pattern::{Pattern, Proposal};

pub(super) struct Draft {
    job: usize,
    part: usize,
    feature: usize,
    source: TubePart,
    input: Pattern,
    measured: bool,
    camera: Camera,
    selected: usize,
    review: Option<(Pattern, Result<Proposal, String>)>,
    error: Option<String>,
}

impl Draft {
    // ui-check tube-pattern inspect_a_feature_pattern_and_undo_the_whole_pair_series
    fn controls(&mut self, ui: &mut egui::Ui) {
        let seed = &self.source.features[self.feature];
        let round = self.source.section.shape == Shape::Round;
        let units = if round { "°" } else { " mm" };
        let v = &mut self.input;
        ui.horizontal_wrapped(|ui| {
            ui.strong("Along the bar");
            if ui.checkbox(&mut self.measured, "Exact positions").changed() && self.measured && v.positions.is_empty() {
                v.positions = (0..v.stations)
                    .map(|i| (seed.along + i as f64 * v.pitch).to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
            }
        });
        if self.measured {
            ui.horizontal(|ui| {
                feature_field(ui, "Along (mm)", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut v.positions)
                            .desired_width(ui.available_width().clamp(120., 390.)),
                    )
                });
            });
            ui.label(design::caption(
                ui,
                format!("Begin at {} mm. Separate distances from the left end with commas.", seed.along),
            ));
        } else {
            ui.horizontal_wrapped(|ui| {
                egui::Grid::new("pattern_count").show(ui, |ui| {
                    feature_field(ui, "Stations", |ui| {
                        ui.add(egui::DragValue::new(&mut v.stations).range(1..=MAX_FEATURES))
                    });
                });
                egui::Grid::new("pattern_pitch").show(ui, |ui| {
                    feature_field(ui, "Pitch along", |ui| {
                        ui.add(egui::DragValue::new(&mut v.pitch).speed(0.5).suffix(" mm").max_decimals(6))
                    });
                });
            });
        }
        ui.add_space(6.);
        ui.strong(if round { "Around the tube" } else { "Across the face" });
        ui.horizontal_wrapped(|ui| {
            egui::Grid::new("pattern_rows").show(ui, |ui| {
                feature_field(ui, "Rows", |ui| ui.add(egui::DragValue::new(&mut v.rows).range(1..=MAX_FEATURES)));
            });
            egui::Grid::new("pattern_spacing").show(ui, |ui| {
                feature_field(ui, "Spacing", |ui| {
                    ui.add(egui::DragValue::new(&mut v.spacing).speed(0.25).max_decimals(6).suffix(units))
                });
            });
            if round && v.rows > 1 && ui.button("Full ring").clicked() {
                v.spacing = 360. / v.rows as f64;
            }
        });
        ui.horizontal_wrapped(|ui| {
            egui::Grid::new("pattern_stagger").show(ui, |ui| {
                feature_field(ui, "Advance", |ui| {
                    ui.add(egui::DragValue::new(&mut v.advance).speed(0.25).max_decimals(6).suffix(units))
                });
            });
            ui.checkbox(&mut v.alternate, "Shift even stations only");
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut v.snake, "Reverse even stations");
            let mut change = v.alternate_rows.is_some();
            if ui.checkbox(&mut change, "Change even row count").changed() {
                v.alternate_rows = change.then_some(v.rows);
            }
            if let Some(n) = &mut v.alternate_rows {
                egui::Grid::new("pattern_even").show(ui, |ui| {
                    feature_field(ui, "Even rows", |ui| ui.add(egui::DragValue::new(n).range(1..=MAX_FEATURES)));
                });
            }
        });
        ui.horizontal(|ui| {
            feature_field(ui, "First picks", |ui| {
                ui.add(egui::TextEdit::singleline(&mut v.starts).desired_width(ui.available_width().min(235.)).hint_text("Optional, e.g. 1, -3"))
            });
        });
        ui.label(design::caption(ui,"One starting row per station. Negative picks go backwards."));
        ui.checkbox(&mut v.opposite, "Pair on opposite wall");
    }

    // ui-check tube-pattern inspect_a_feature_pattern_and_undo_the_whole_pair_series
    fn proposal(&mut self, ui: &mut egui::Ui) -> bool {
        let mut spec = self.input.clone();
        if self.measured {
            spec.stations = 1;
            spec.pitch = 0.;
        } else {
            spec.positions.clear();
            if spec.stations == 1 {
                spec.pitch = 0.;
            }
        }
        if self.review.as_ref().is_none_or(|(old, _)| *old != spec) {
            let result = if self.measured && spec.positions.trim().is_empty() {
                Err("Enter the positions along the bar, including the picked feature first.".to_owned())
            } else {
                spec.propose(&self.source, self.feature)
            };
            self.review = Some((spec, result));
            self.error = None;
        }
        let Some((_, review)) = &self.review else { return false };
        let proposal = match review {
            Err(reason) => {
                design::message(ui, Tone::Warning, reason);
                return false;
            }
            Ok(v) => v,
        };
        ui.horizontal_wrapped(|ui| {
            design::badge(ui, Tone::Good, "Drawing checked");
            ui.label(proposal.message());
        });
        self.selected = self.selected.clamp(1, proposal.copies);
        ui.horizontal_wrapped(|ui| {
            egui::Grid::new("pattern_view").show(ui, |ui| {
                feature_field(ui, "Show pick", |ui| {
                    ui.add(egui::DragValue::new(&mut self.selected).range(1..=proposal.copies))
                });
            });
            if let Some((_, f)) = proposal.placements().nth(self.selected - 1) {
                ui.label(design::secondary(f.label()));
            }
        });
        let mut highlight = proposal.placements().nth(self.selected - 1).map(|(k, _)| k);
        step_preview(ui, 150., &proposal.part, &mut self.camera, &mut highlight);
        ui.label(design::caption(ui, "Drag to turn. Double-click to reset. Each copy can be edited separately."));
        true
    }
}

impl App {
    pub(crate) fn begin_tube_pattern(&mut self, part: usize, feature: usize) {
        let Some(source) = self.tube_parts().get(part) else { return };
        let Some(seed) = source.features.get(feature) else { return };
        let forward = seed.along <= source.length * 0.5;
        let space = if forward { source.length - seed.along } else { seed.along };
        let pitch = (space / 3.).floor().max(1.) * if forward { 1. } else { -1. };
        self.tube.pattern = Some(Draft {
            job: self.cur_job,
            part,
            feature,
            source: source.clone(),
            input: Pattern { stations: 3, pitch, ..Default::default() },
            measured: false,
            camera: Camera::for_section(source.section.shape),
            selected: 1,
            review: None,
            error: None,
        });
        self.tube.run = None;
    }

    fn apply_tube_pattern(&mut self, d: &mut Draft) -> Result<(), String> {
        if self.cur_job != d.job || self.tube_parts().get(d.part) != Some(&d.source) {
            return Err("This part changed. Close the pattern and select the feature again.".into());
        }
        let Some((_, Ok(proposal))) = d.review.take() else { return Err("Review the pattern first.".into()) };
        let message = proposal.message();
        self.change_tubes(|list| {
            list[d.part] = proposal.part;
            Ok(())
        })?;
        self.pick_tube(d.part);
        self.tube.sel_feature = Some(proposal.last);
        self.tube.adding = false;
        self.tube.said = None;
        self.status = if self.bar_error.is_some() { format!("{message} · Nest bars again.") } else { message };
        Ok(())
    }

    // ui-check tube-pattern inspect_a_feature_pattern_and_undo_the_whole_pair_series
    pub(crate) fn tube_pattern_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.tube.pattern.take() else { return };
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("tube_feature_pattern")).show(ctx, |ui| {
            design::window_body(ui);
            let size = ctx.content_rect().size();
            ui.set_width((size.x - 64.).clamp(250., 536.));
            ui.horizontal_wrapped(|ui| {
                ui.label(design::heading(ui, "Feature pattern", 19.));
                design::badge(ui, Tone::Info, &d.source.section.label());
            });
            ui.label(design::secondary(format!(
                "{} · {} · Counts include the original.",
                d.source.name,
                d.source.features[d.feature].label()
            )));
            ui.separator();
            let ok = egui::ScrollArea::vertical()
                .max_height((size.y - 210.).max(110.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    d.controls(ui);
                    ui.separator();
                    d.proposal(ui)
                })
                .inner;
            ui.separator();
            if let Some(reason) = &d.error {
                design::message(ui, Tone::Warning, reason);
            }
            ui.horizontal_wrapped(|ui| {
                if design::primary(ui, "Apply pattern", ok).clicked() {
                    match self.apply_tube_pattern(&mut d) {
                        Ok(()) => close = true,
                        Err(e) => d.error = Some(e),
                    }
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if !close && !modal.should_close() {
            self.tube.pattern = Some(d)
        }
    }
}
