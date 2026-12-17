//! TU869–880. Place a complete DXF face drawing as one undoable change.
use super::*;
use crate::{
    dxf::LayerRole,
    engine::tubedxf::{Inventory, Placement, Proposal, Report, Source},
};
use std::{collections::BTreeMap, path::PathBuf};

type Roles = BTreeMap<String, LayerRole>;
struct Review {
    placement: Placement,
    roles: Roles,
    work: Result<Proposal, String>,
}

pub(super) struct Draft {
    job: usize,
    part: usize,
    original: TubePart,
    path: PathBuf,
    drawing: Source,
    inventory: Inventory,
    roles: Roles,
    placement: Placement,
    review: Option<Review>,
    camera: Camera,
    error: Option<String>,
}

// Aim the preview at the wall the operator selected.
fn face_camera(on: On) -> Camera {
    let angle = match on {
        On::Face(f) => f.angle(),
        On::Around(a) | On::Projected(a) => a,
    };
    Camera { yaw: 12., pitch: 58., roll: -angle, ..Default::default() }
}

impl Draft {
    fn open(job: usize, part: usize, original: &TubePart, path: PathBuf) -> Result<Self, String> {
        let drawing = Source::open(&path, 1.)?;
        let roles = drawing.defaults.clone();
        let shape = original.section.shape;
        let on = match shape {
            Shape::Channel | Shape::Angle | Shape::AngleMirrored => On::Face(Face::Bottom),
            Shape::CChannel => On::Face(Face::Side),
            Shape::CChannelMirrored => On::Face(Face::OtherSide),
            Shape::Round => On::Around(0.),
            _ => On::Face(Face::Top),
        };
        Ok(Self {
            job,
            part,
            original: original.clone(),
            path,
            inventory: drawing.inventory(&roles),
            drawing,
            roles,
            placement: Placement {
                on,
                along: original.length * 0.5,
                across: 0.,
                angle: 0.,
                mirror: false,
                drawing_zero: false,
            },
            review: None,
            camera: face_camera(on),
            error: None,
        })
    }
    fn read(&mut self, fallback: f64) {
        match Source::open(&self.path, fallback) {
            Err(e) => self.error = Some(e),
            Ok(source) => {
                if self.drawing.sha256 != source.sha256 {
                    self.roles = source.defaults.clone();
                }
                self.inventory = source.inventory(&self.roles);
                self.drawing = source;
                self.review = None;
                self.error = None;
            }
        }
    }
    fn check(&mut self) {
        let placement = self.placement;
        if self.review.as_ref().is_some_and(|r| r.placement.on != placement.on) {
            self.camera = face_camera(placement.on);
        }
        if self.review.as_ref().is_none_or(|r| r.placement != placement || r.roles != self.roles) {
            self.review = Some(Review {
                placement,
                roles: self.roles.clone(),
                work: self.drawing.propose(&self.original, &self.roles, placement),
            });
        }
    }

    // ui-check tube-part cancel_face_dxf_and_size_edits_keeps_the_drawing
    fn layers(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(design::heading(ui, "Drawing layers", 15.));
            if ui
                .small_button("Read again")
                .on_hover_text("Read current file. If it changed, check all layer choices again.")
                .clicked()
            {
                self.read(if self.drawing.units() == (25.4, false) { 25.4 } else { 1. });
            }
        });
        let (mm, declared) = self.drawing.units();
        if declared {
            ui.label(design::secondary(format!("1 drawing unit = {} mm", tube::fmt(mm))));
        } else {
            let mut inch = mm == 25.4;
            egui::Grid::new("fallback").show(ui, |ui| {
                feature_field(ui, "Fallback units", |ui| {
                    pick_list(ui, "units", Some(72.), if inch { "inch" } else { "mm" }, &mut inch, [false, true], |v| {
                        if *v { "inch" } else { "mm" }
                    })
                })
                .on_hover_text("The drawing has no declared unit.");
                if inch != (mm == 25.4) {
                    self.read(if inch { 25.4 } else { 1. });
                }
            });
        }
        if self.inventory.paper_space_omitted > 0 {
            ui.label(design::caption(
                ui,
                format!("Paper space objects left out · {}", self.inventory.paper_space_omitted),
            ));
        }
        ui.add_space(3.);
        egui::ScrollArea::vertical().id_salt("face_layers").max_height(232.).auto_shrink([false, true]).show(
            ui,
            |ui| {
                for row in &self.inventory.layers {
                    ui.push_id(&row.name, |ui| {
                        let role = self.roles.get_mut(&row.name).unwrap();
                        let mut count = format!("{} {}", row.paths, if row.paths == 1 { "path" } else { "paths" });
                        if row.text > 0 {
                            count.push_str(&format!(" · {} text", row.text));
                        }
                        let details = format!("{} · {}", row.name, count);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.;
                            let w = (ui.available_width() - 178.).max(112.);
                            ui.add_sized(
                                [w, ui.spacing().interact_size.y],
                                egui::Label::new(RichText::new(&details).strong()).truncate().halign(egui::Align::Min),
                            )
                            .on_hover_text(&details);
                            ui.selectable_value(role, LayerRole::Cut, "Cut");
                            ui.selectable_value(role, LayerRole::Mark, "Mark");
                            ui.selectable_value(role, LayerRole::Ignore, "Leave out");
                        });
                        if !row.warnings.is_empty() {
                            ui.label(design::caption(ui, row.warnings.join(", ")));
                        }
                        ui.add_space(1.);
                    });
                }
            },
        );
        ui.label(design::caption(ui, "Only select features. Leave out borders, dimensions and construction lines."));
    }

    // ui-check tube-part cancel_face_dxf_and_size_edits_keeps_the_drawing
    fn controls(&mut self, ui: &mut egui::Ui) {
        let shape = self.original.section.shape;
        let v = &mut self.placement;
        ui.label(design::heading(ui, "Position on stock", 15.));
        egui::Grid::new("face_position").spacing([12., 5.]).num_columns(2).show(ui, |ui| {
            match v.on {
                On::Around(mut deg) | On::Projected(mut deg) => {
                    feature_field(ui, "Around", |ui| {
                        ui.add(egui::DragValue::new(&mut deg).speed(1.).max_decimals(2).range(0.0..=359.99).suffix("°"))
                    });
                    let mut fixed = matches!(v.on, On::Projected(_));
                    feature_field(ui, "Fixed head", |ui| ui.checkbox(&mut fixed, ""))
                        .on_hover_text("Project the drawing in one direction. Leave clear to wrap it round the tube.");
                    v.on = if fixed {
                        On::Projected(deg)
                    } else {
                        v.across = 0.;
                        On::Around(deg)
                    };
                }
                On::Face(mut face) => {
                    feature_field(ui, "Face", |ui| {
                        pick_list(ui, "wall", Some(125.), face.name(), &mut face, shape.faces().iter().copied(), |p| {
                            p.name()
                        })
                    });
                    v.on = On::Face(face);
                }
            }
            feature_field(ui, "Reference", |ui| {
                pick_list(
                    ui,
                    "origin",
                    Some(125.),
                    if v.drawing_zero { "Drawing zero" } else { "Pattern centre" },
                    &mut v.drawing_zero,
                    [false, true],
                    |b| if *b { "Drawing zero" } else { "Pattern centre" },
                )
            });
            feature_field(ui, "Along", |ui| ui.add(place(&mut v.along)));
            if !matches!(v.on, On::Around(_)) {
                feature_field(ui, "Across", |ui| ui.add(place(&mut v.across)));
            }
            feature_field(ui, "Rotate", |ui| {
                ui.add(egui::DragValue::new(&mut v.angle).speed(1.).range(-360.0..=360.).max_decimals(3).suffix("°"))
            });
        });
        ui.checkbox(&mut v.mirror, "Mirror across length")
            .on_hover_text("Reverse Across before rotating the complete drawing.");
        ui.separator();
        self.layers(ui);
        self.check();
    }

    fn show_review(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(review) = self.review.as_ref() else {
            return false;
        };
        let work = match &review.work {
            Err(e) => {
                ui.label(design::heading(ui, "Check the placement", 15.));
                design::message(ui, Tone::Warning, e);
                step_preview(ui, 180., &self.original, &mut self.camera, &mut None);
                ui.label(design::secondary("Original part · No features added"));
                return false;
            }
            Ok(work) => work,
        };
        let report = &work.report;
        ui.horizontal_wrapped(|ui| {
            design::badge(ui, Tone::Good, "Drawing checked");
            ui.label(report.counts());
        });
        plan(ui, report);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Cut").strong().color(th().accent_fg));
            ui.label(RichText::new("Mark").strong().color(th().warn_fg));
            ui.label(design::secondary("+ Reference"));
            if report.largest_join_mm > 1e-7 {
                ui.label(format!("Largest join {:.5} mm", report.largest_join_mm));
            }
        });
        ui.add_space(4.);
        step_preview(ui, 162., &work.part, &mut self.camera, &mut None);
        ui.label(design::caption(ui, "Drag to turn the part. Double-click to reset."));
        let corners = report.features.iter().filter(|i| i.crosses_corner).count();
        if corners > 0 {
            ui.label(RichText::new(format!("Over a corner · {corners} openings")).color(th().warn_fg));
        }
        egui::ScrollArea::vertical().id_salt("face_items").max_height(121.).auto_shrink([false, true]).show(ui, |ui| {
            for item in &report.features {
                let label = format!(
                    "#{}   {}   ·   {}   ·   {} mm along",
                    item.number,
                    item.layer,
                    item.feature.kind.label(),
                    tube::fmt(item.feature.along)
                );
                ui.add(egui::Label::new(&label).truncate()).on_hover_text(format!(
                    "{}\n{} · {}",
                    label,
                    item.feature.label(),
                    item.objects.join(", ")
                ));
            }
        });
        true
    }
}

// The unwrapped view keeps the position relative to the reference even
// when the round part's zero line runs through the group.
fn plan(ui: &mut egui::Ui, report: &Report) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 148.), Sense::hover());
    let paint = ui.painter_at(rect);
    paint.rect_filled(rect, 5., th().bg);
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    let mut paths = Vec::with_capacity(report.features.len());
    for item in &report.features {
        let mut path = item.feature.kind.outline(0.03);
        // Keep the dimension label independent of screen tessellation.
        let [a, b] = item.feature.kind.limits();
        for i in 0..2 {
            min[i] = min[i].min(a[i] + item.center_from_reference_mm[i]);
            max[i] = max[i].max(b[i] + item.center_from_reference_mm[i]);
        }
        for p in &mut path {
            p[0] += item.center_from_reference_mm[0];
            p[1] += item.center_from_reference_mm[1];
        }
        paths.push((item.feature.kind.marking(), path));
    }
    let width = max[0] - min[0];
    let height = max[1] - min[1];
    let scale =
        ((rect.width() - 44.) / width.max(1.) as f32).min((rect.height() - 52.) / height.max(1.) as f32).max(1e-8);
    let point = |p: [f64; 2]| {
        rect.center() + Vec2::new((p[0] - min[0] - 0.5 * width) as f32, (max[1] - p[1] - 0.5 * height) as f32) * scale
    };
    let origin = point([0.; 2]);
    if rect.shrink(6.).contains(origin) {
        for axis in [Vec2::X, Vec2::Y] {
            paint.line_segment([origin - axis * 6., origin + axis * 6.], Stroke::new(1.5, th().text_dim));
        }
    }
    for (mark, path) in paths {
        let color = if mark { th().warn_fg } else { th().accent_fg };
        paint.add(egui::Shape::line(path.into_iter().map(point).collect(), Stroke::new(1.9, color)));
    }
    paint.text(
        rect.left_top() + Vec2::new(9., 5.),
        Align2::LEFT_TOP,
        format!("{} × {} mm", tube::fmt(width), tube::fmt(height)),
        FontId::proportional(12.),
        th().text_strong,
    );
    let note = if rect.shrink(6.).contains(origin) { "Along →" } else { "Reference outside view  ·  Along →" };
    paint.text(
        rect.right_bottom() - Vec2::new(9., 5.),
        Align2::RIGHT_BOTTOM,
        note,
        FontId::proportional(12.),
        th().text_dim,
    );
}

impl App {
    pub(super) fn pick_tube_dxf(&mut self, part: usize) {
        if let Some(path) = rfd::FileDialog::new().add_filter("DXF face drawing", &["dxf", "DXF"]).pick_file() {
            self.begin_tube_dxf(part, path);
        }
    }
    pub(crate) fn begin_tube_dxf(&mut self, part: usize, path: PathBuf) {
        let Some(p) = self.tube_parts().get(part) else { return };
        match Draft::open(self.cur_job, part, p, path) {
            Ok(d) => {
                self.tube.run = None;
                self.tube.face_dxf = Some(d);
            }
            Err(reason) => {
                self.status = reason.clone();
                self.tube.said = Some((Form::Feature, reason));
            }
        }
    }
    fn apply_face_dxf(&mut self, d: &Draft) -> Result<(), String> {
        if self.cur_job != d.job || self.tube_parts().get(d.part) != Some(&d.original) {
            return Err("This tube part changed. Open the drawing on the current part again.".into());
        }
        let Some(review) = d.review.as_ref().filter(|r| r.placement == d.placement && r.roles == d.roles) else {
            return Err("Check the current placement before adding the drawing.".into());
        };
        let proposal = review.work.as_ref().map_err(Clone::clone)?;
        d.drawing.unchanged(&d.path)?;
        self.change_tubes(|parts| {
            parts[d.part] = proposal.part.clone();
            Ok(())
        })?;
        self.pick_tube(d.part);
        self.look_at_wall(d.placement.on);
        self.tube.sel_feature = Some(d.original.features.len());
        self.tube.adding = false;
        self.tube.panel = TubePanel::Details;
        self.tube.said = None;
        self.status = proposal.report.message();
        if self.bar_error.is_some() {
            self.status.push_str(" · Nest bars again.")
        }
        Ok(())
    }

    // ui-check tube-part cancel_face_dxf_and_size_edits_keeps_the_drawing
    pub(super) fn tube_dxf_window(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.tube.face_dxf.take() else { return };
        let mut done = false;
        let result = egui::Modal::new(egui::Id::unique("tube_dxf")).show(ctx, |ui| {
            design::window_body(ui);
            let size = ctx.content_rect().size();
            ui.set_width((size.x - 58.).clamp(268., 792.));
            ui.horizontal_wrapped(|ui| {
                ui.label(design::heading(ui, "Place face DXF", 19.));
                design::badge(ui, Tone::Info, &draft.original.section.label());
            });
            let name = draft.path.file_name().unwrap_or_default().to_string_lossy();
            ui.add(
                egui::Label::new(design::secondary(format!(
                    "{}   ·   {}   ·   {} mm long",
                    name,
                    draft.original.name,
                    tube::fmt(draft.original.length)
                )))
                .truncate(),
            )
            .on_hover_text(draft.path.display().to_string());
            ui.separator();
            let ok = egui::ScrollArea::vertical()
                .id_salt("face_dxf_content")
                .auto_shrink([false, true])
                .max_height((size.y - 200.).max(128.))
                .show(ui, |ui| {
                    if ui.available_width() >= 625. {
                        ui.columns(2, |u| {
                            draft.controls(&mut u[0]);
                            draft.show_review(&mut u[1])
                        })
                    } else {
                        draft.controls(ui);
                        ui.separator();
                        draft.show_review(ui)
                    }
                })
                .inner;
            ui.separator();
            if let Some(e) = &draft.error {
                design::message(ui, Tone::Warning, e);
            }
            ui.horizontal_wrapped(|ui| {
                if design::primary(ui, "Add to part", ok && draft.error.is_none()).clicked() {
                    match self.apply_face_dxf(&draft) {
                        Ok(()) => done = true,
                        Err(e) => draft.error = Some(e),
                    }
                }
                if ui.button("Cancel").clicked() {
                    done = true;
                }
                ui.label(design::secondary("Adds all selected features in one undo step."));
            });
        });
        if !done && !result.should_close() {
            self.tube.face_dxf = Some(draft);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubedxf::tests::demo;

    #[test]
    fn place_a_dxf_as_one_edit_and_refuse_a_stale_preview() {
        let mut a = App::new(Some("demo.png".into()));
        a.demo_tubes();
        let section = Section::new(Shape::Angle, 80., Some(60.), 3., None).unwrap();
        let p = TubePart::new("DEMO-ANGLE", 0, "Steel", section, 440., 1).unwrap();
        let i = a.add_tube_part(p.clone()).unwrap();
        let d = crate::testdir::TestDir::made("face_drawing_undo");
        let path = d.join("DEMO.dxf");
        std::fs::write(&path, demo()).unwrap();
        a.begin_tube_dxf(i, path.clone());
        let mut draft = a.tube.face_dxf.take().unwrap();
        assert_eq!(draft.placement.on, On::Face(Face::Bottom));
        draft.check();
        draft.placement.along += 30.;
        assert!(a.apply_face_dxf(&draft).is_err());
        draft.check();
        std::fs::write(&path, demo().replace("Drill", "New")).unwrap();
        assert!(a.apply_face_dxf(&draft).unwrap_err().contains("DXF changed"));
        assert_eq!(a.tube_parts()[i], p);
        draft.read(1.);
        assert!(!draft.roles.contains_key("Drill"));
        draft.check();
        a.apply_face_dxf(&draft).unwrap();
        assert_eq!(a.tube.goal, Some((0., -89.9)));
        assert_eq!(a.tube.sel_feature, Some(0));
        assert_eq!(a.tube_parts()[i].features.len(), 3);
        assert!(a.apply_face_dxf(&draft).unwrap_err().contains("part changed"));
        a.undo();
        assert_eq!(a.tube_parts()[i], p);
    }
}
