//! TU222–TU224. A private draft until the proposed part passes its checks.
use super::{App, NewTube, Tone, TubePart, design, tube};
use crate::tubeoutput::lt8_choice;

pub(super) struct Draft {
    job: usize,
    index: usize,
    source: TubePart,
    form: NewTube,
    sizes: super::sizes::Panel,
    copy: bool,
    from_right: bool,
    roll: bool,
    reverse: bool,
    error: Option<String>,
}

impl Draft {
    fn choose_turn(&mut self, to: tube::Shape) {
        let from = self.source.section.shape;
        let swap = |shape| tube::Roll::new(from, shape).is_ok_and(|r| r.swaps_sizes());
        if (self.roll && swap(self.form.shape)) != swap(to) {
            std::mem::swap(&mut self.form.width, &mut self.form.height);
        }
        if self.form.shape != to && let Ok(roll) = tube::Roll::new(self.form.shape, to) {
            self.form.square_toe = self.form.square_toe.and_then(|face| roll.faces().find(|&(a, _)| a == face).map(|(_, b)| b));
        }
        self.form.shape = to;
        self.roll = from != to;
        self.error = None;
    }

    // ui-check tube-copy-part inspect_roll_then_turn_the_copy_with_its_cuts
    fn turns(&mut self, ui: &mut egui::Ui) {
        let from = self.source.section.shape;
        if self.roll || self.form.shape == from {
            let angle = matches!(from, tube::Shape::Angle | tube::Shape::AngleMirrored);
            if ui.checkbox(&mut self.reverse,"Reverse ends")
                .on_hover_text("Turn the complete part end for end before other edits. The two ends trade places. The bar layout may change.")
                .changed(){
                self.form.square_toe = self.form.square_toe.map(|face| self.form.shape.reverse_face(face));
                if angle{std::mem::swap(&mut self.form.width,&mut self.form.height);}
                self.error=None;
            }
            if self.reverse {
                let note = if angle {
                    "The angle legs trade sizes."
                } else if from == tube::Shape::Round {
                    "The stations around the tube run the other way."
                } else {
                    "Across changes sign on each face."
                };
                ui.label(design::secondary(format!("Left becomes right. {note}")));
                if !self.roll && from != tube::Shape::Round {
                    let map = from
                        .faces()
                        .iter()
                        .map(|&f| format!("{} → {}", f.name(), from.reverse_face(f).name()))
                        .collect::<Vec<_>>()
                        .join("  ·  ");
                    ui.label(design::secondary(map));
                }
            }
        }
        if !from.is_open() || !from.presentations().contains(&self.form.shape) {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Turn with cuts");
            if ui.selectable_label(!self.roll, "Keep faces").clicked() && self.roll {
                self.choose_turn(from);
            }
            for &to in from.presentations() {
                if to != from && lt8_choice(ui, "Turn with cuts", self.roll && self.form.shape == to, to.name().into())
                {
                    self.choose_turn(to);
                }
            }
        });
        if self.roll
            && let Ok(turn) = tube::Roll::new(from, self.form.shape)
        {
            let map = turn
                .faces()
                .map(|(a, b)| {
                    let src = if self.reverse { from.reverse_face(a) } else { a };
                    format!("{} → {}", src.name(), b.name())
                })
                .collect::<Vec<_>>()
                .join("  ·  ");
            ui.label(design::secondary(map));
        }
    }
}

impl App {
    pub(crate) fn begin_tube_revision(&mut self, index: usize, copy: bool) {
        let Some(p) = self.tube_parts().get(index) else {
            return;
        };
        let s = &p.section;
        let radius = |r: Option<f64>| r.map(|v| v.to_string()).unwrap_or_default();
        let form = NewTube {
            name: if copy { tube::copy_name(self.tube_parts(), &p.name) } else { p.name.clone() },
            shape: s.shape,
            width: s.width,
            height: s.height,
            wall: s.wall,
            corner: radius(s.corner),
            root: radius(s.root),
            toe: radius(s.toe),
            square_toe: s.square_toe,
            length: p.length,
            qty: p.qty,
            material: None,
        };
        self.tube.revision = Some(Draft {
            job: self.cur_job,
            index,
            source: p.clone(),
            sizes: Default::default(),
            form,
            copy,
            roll: false,
            reverse: false,
            from_right: false,
            error: None,
        });
        if let Some(run) = &mut self.tube.run {
            run.playing = false;
        }
    }

    fn save_tube_revision(&mut self, d: &Draft) -> Result<(), String> {
        if self.cur_job != d.job || self.tube_parts().get(d.index) != Some(&d.source) {
            return Err("This design changed while the form was open. Close it and select the part again.".into());
        }
        let f = &d.form;
        let candidate = tube::Revision {
            name: f.name.clone(),
            material: f.material.map(|id| (id, crate::engine::material::stored_name(id, ""))),
            section: f.section()?,
            length: f.length,
            qty: f.qty,
            copy: d.copy,
            roll: d.roll,
            reverse: d.reverse,
            from_right: d.from_right,
        };
        let size = d.sizes.picker.verified(&self.library_dir())?;
        let index = self.change_tubes(|parts| match size {
            Some(choice) => choice.revise(parts, d.index, candidate),
            None => tube::revise_part(parts, d.index, candidate),
        })?;
        self.pick_tube(index);
        self.tube.adding = false;
        self.tube.adding_part = false;
        self.tube.said = None;
        self.status = format!(
            "{} '{}'. {}",
            if d.copy { "Copied to" } else { "Updated" },
            self.tube_parts()[index].name,
            if self.bar_error.is_some() { "Nest bars again." } else { "Checks refreshed." }
        );
        Ok(())
    }

    // ui-check tube-copy-part inspect_roll_then_turn_the_copy_with_its_cuts
    pub(crate) fn tube_revision_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.tube.revision.take() else {
            return;
        };
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("revise_tube_part")).show(ctx, |ui| {
            design::window_body(ui);
            let size = ctx.content_rect().size();
            ui.set_width((size.x - 64.).clamp(260., 452.));
            ui.horizontal_wrapped(|ui| {
                ui.label(design::heading(ui, if d.copy { "Copy tube part" } else { "Edit tube part" }, 19.));
                design::badge(ui, Tone::Info, &format!("{} features", d.source.features.len()));
            });
            ui.label(design::secondary(format!(
                "{}  ·  {}  ·  {} mm",
                d.source.name,
                d.source.section.label(),
                tube::fmt(d.source.length)
            )));
            ui.separator();
            egui::ScrollArea::vertical().max_height((size.y - 225.).max(142.)).auto_shrink([false, true]).show(
                ui,
                |ui| {
                    let mut material = d.form.material.unwrap_or(d.source.material);
                    if !d.sizes.editing() && !d.sizes.picker.active() { d.turns(ui); }
                    d.sizes.fields(ui, &self.library_at(), &mut d.form, &mut material,
                        Some(&d.source), "Part reference", d.roll || d.reverse);
                    if d.sizes.editing() { return; }
                    if d.sizes.picker.active() {
                        ui.checkbox(&mut d.reverse, "Reverse ends");
                        let from = d.source.section.shape;
                        if from != d.form.shape && from.is_open() && from.presentations().contains(&d.form.shape) {
                            ui.checkbox(&mut d.roll, "Turn cuts with size");
                        } else {
                            d.roll = false;
                        }
                    }
                    if d.form.qty == 0 {
                        design::message(ui, Tone::Info, "Quantity zero keeps this design out of the bar order.");
                    }
                    if !d.source.features.is_empty() {
                        ui.separator();
                        ui.label(design::heading(ui, "Feature positions", 14.));
                        ui.checkbox(&mut d.from_right, "Measure from the right end");
                        let shift = if d.from_right { d.form.length - d.source.length } else { 0. };
                        let info = if d.reverse && shift == 0. {
                            "Measure from the opposite end.".to_owned()
                        } else if shift == 0. {
                            "Along positions stay the same.".to_owned()
                        } else {
                            format!(
                                "All features move {} mm {}.",
                                tube::fmt(shift.abs()),
                                if shift > 0. { "right" } else { "left" }
                            )
                        };
                        let keep = if d.reverse {
                            "Turn features and ends together. Keep feature order."
                        } else if d.roll {
                            "Ends and cuts turn together in the same order."
                        } else {
                            "Keep faces, rotations and cut order."
                        };
                        ui.label(design::secondary(format!("{info} {keep}")));
                    }
                    if d.copy {
                        ui.label(design::secondary("Both designs will be in this job."));
                    }
                },
            );
            ui.separator();
            if let Some(reason) = &d.error {
                design::message(ui, Tone::Warning, reason);
            }
            ui.horizontal_wrapped(|ui| {
                let apply = if d.copy {
                    design::primary(ui, "Create copy", !d.sizes.editing())
                } else {
                    design::primary(ui, "Apply changes", !d.sizes.editing())
                };
                if apply.clicked() {
                    match self.save_tube_revision(&d) {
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
            self.tube.revision = Some(d);
        }
    }
}
