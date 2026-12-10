//! Tube cutting's Part 3D tab (TUB-4, TUB-6, APP-37): the open job's tube
//! parts with a form for a new one; the picked part's features with a form
//! to add one and the problems with where they are; and the part drawn as a
//! solid that turns (drag), zooms (scroll) and pans (right or middle drag).
//! Every change goes through `engine::tube`, the same as the agents'
//! `tube-…` operations.

use crate::engine::tube::{self, Camera, Face, Feature, Kind, On, Section, Shape, Skin, TubePart};
use crate::theme::th;
use crate::App;
use eframe::egui;
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};

/// The New tube part form.
#[derive(Clone)]
pub struct NewTube {
    pub name: String,
    pub shape: Shape,
    pub width: f64,
    pub height: f64,
    pub wall: f64,
    /// Empty: 2 × the wall (TU2).
    pub corner: String,
    pub length: f64,
    /// None: the job's material.
    pub material: Option<usize>,
    pub qty: u32,
}

impl Default for NewTube {
    fn default() -> NewTube {
        NewTube { name: String::new(), shape: Shape::Square, width: 50.0, height: 30.0, wall: 3.0, corner: String::new(), length: 600.0, material: None, qty: 1 }
    }
}

/// The Add feature form.
#[derive(Clone)]
pub struct NewFeature {
    /// "hole", "slot" or "rectangle".
    pub kind: &'static str,
    pub face: Face,
    pub around: f64,
    pub along: f64,
    pub across: f64,
    pub diameter: f64,
    pub slot_length: f64,
    pub slot_width: f64,
    pub angle: f64,
    pub rect_width: f64,
    pub rect_height: f64,
    pub corner: f64,
}

impl Default for NewFeature {
    fn default() -> NewFeature {
        NewFeature { kind: "hole", face: Face::Top, around: 0.0, along: 100.0, across: 0.0, diameter: 10.0, slot_length: 30.0, slot_width: 10.0, angle: 0.0, rect_width: 40.0, rect_height: 20.0, corner: 0.0 }
    }
}

impl NewFeature {
    /// The feature the form describes, as `tube-feature` builds it.
    fn feature(&self, shape: Shape) -> Feature {
        let kind = match self.kind {
            "slot" => Kind::Slot { length: self.slot_length, width: self.slot_width, angle: self.angle },
            "rectangle" => Kind::Rectangle { width: self.rect_width, height: self.rect_height, corner: self.corner },
            _ => Kind::Hole { diameter: self.diameter },
        };
        let (on, across) = if shape == Shape::Round { (On::Around(self.around), 0.0) } else { (On::Face(self.face), self.across) };
        Feature { kind, on, along: self.along, across }
    }
}

/// Which form a refusal belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Part,
    Feature,
}

/// The Part 3D tab's state.
pub struct TubeView {
    /// The tube part shown, by its place in the job's list.
    pub sel: Option<usize>,
    /// The feature picked on it (its cut path drawn in the accent colour).
    pub sel_feature: Option<usize>,
    pub cam: Camera,
    /// Pixels per mm; 0 fits the part at the next frame.
    pub zoom: f32,
    pub pan: Vec2,
    pub new: NewTube,
    pub feat: NewFeature,
    /// A form's last refusal, shown under it.
    pub said: Option<(Form, String)>,
}

impl Default for TubeView {
    fn default() -> TubeView {
        TubeView { sel: None, sel_feature: None, cam: Camera::default(), zoom: 0.0, pan: Vec2::ZERO, new: NewTube::default(), feat: NewFeature::default(), said: None }
    }
}

/// The tube's grey, its inside, its ends and a cut-out (the same as an
/// agent's picture, engine::render).
const OUTER: [f32; 3] = [178.0, 186.0, 198.0];
const INNER: [f32; 3] = [118.0, 126.0, 138.0];
const END: [f32; 3] = [150.0, 158.0, 170.0];
const HOLE: Color32 = Color32::from_rgb(30, 33, 40);
const CUT: Color32 = Color32::from_rgb(220, 38, 38);

/// A size in mm (0 or more).
fn size(v: &mut f64) -> egui::DragValue<'_> {
    egui::DragValue::new(v).speed(0.2).range(0.0..=100_000.0).max_decimals(2).suffix(" mm")
}

/// A place in mm (along or across; may be less than 0).
fn place(v: &mut f64) -> egui::DragValue<'_> {
    egui::DragValue::new(v).speed(0.5).range(-100_000.0..=100_000.0).max_decimals(2).suffix(" mm")
}

fn shaded(base: [f32; 3], light: f64) -> Color32 {
    let l = light as f32;
    Color32::from_rgb((base[0] * l).min(255.0) as u8, (base[1] * l).min(255.0) as u8, (base[2] * l).min(255.0) as u8)
}

impl App {
    /// The open job's tube parts.
    pub fn tube_parts(&self) -> &[TubePart] {
        self.jobs.get(self.cur_job).map_or(&[], |j| j.tube_parts.as_slice())
    }

    /// The tube part shown on Part 3D, if any.
    pub fn shown_tube(&self) -> Option<usize> {
        self.tube.sel.filter(|&i| i < self.tube_parts().len())
    }

    /// Change the open job's tube parts (undo keeps the step before).
    fn change_tubes<T>(&mut self, f: impl FnOnce(&mut Vec<TubePart>) -> Result<T, String>) -> Result<T, String> {
        let Some(mut list) = self.jobs.get(self.cur_job).map(|j| j.tube_parts.clone()) else { return Err("Open a job first.".into()) };
        let out = f(&mut list)?;
        self.checkpoint();
        if let Some(j) = self.jobs.get_mut(self.cur_job) {
            j.tube_parts = list;
        }
        Ok(out)
    }

    /// New tube part (`tube-add`): refused with what to change, as there.
    pub fn add_tube_part(&mut self, p: TubePart) -> Result<usize, String> {
        let name = p.name.clone();
        let i = self.change_tubes(|list| tube::add_part(list, p))?;
        self.tube.sel = Some(i);
        self.tube.sel_feature = None;
        self.tube.zoom = 0.0;
        self.status = format!("Tube part {} '{name}' added to {}.", i + 1, self.job_name);
        Ok(i)
    }

    /// Remove tube part (`tube-remove`).
    pub fn remove_tube_part(&mut self, i: usize) {
        if let Ok(p) = self.change_tubes(|list| if i < list.len() { Ok(list.remove(i)) } else { Err(String::new()) }) {
            self.status = format!("Tube part '{}' removed.", p.name);
            let n = self.tube_parts().len();
            self.tube.sel = if n == 0 { None } else { Some(i.min(n - 1)) };
            self.tube.sel_feature = None;
            self.tube.zoom = 0.0;
        }
    }

    /// Add feature (`tube-feature`): refused with what to change, as there.
    pub fn add_tube_feature(&mut self, i: usize, f: Feature) -> Result<usize, String> {
        let k = self.change_tubes(|list| list.get_mut(i).ok_or_else(|| "Pick a tube part first.".to_string())?.add_feature(f))?;
        self.tube.sel_feature = Some(k);
        let p = &self.tube_parts()[i];
        self.status = format!("Feature {} on '{}': {}.", k + 1, p.name, p.features[k].label());
        Ok(k)
    }

    /// Remove a feature (`tube-feature-remove`).
    pub fn remove_tube_feature(&mut self, i: usize, k: usize) {
        if let Ok(f) = self.change_tubes(|list| tube::remove_feature(list.get_mut(i).ok_or_else(String::new)?, k)) {
            self.status = format!("Feature {} ({}) removed.", k + 1, f.kind.label());
            self.tube.sel_feature = None;
        }
    }

    /// The Part 3D tab: the list and forms on the left, the solid on the right.
    pub fn part3d_screen(&mut self, ui: &mut egui::Ui) {
        if self.tube.sel.is_none_or(|i| i >= self.tube_parts().len()) {
            self.tube.sel = (!self.tube_parts().is_empty()).then_some(0);
        }
        egui::Panel::left("tube_parts")
            .resizable(true)
            .default_size(330.0)
            .min_size(270.0)
            .frame(egui::Frame::new().fill(th().panel).inner_margin(egui::Margin::same(10)).stroke(Stroke::new(1.0, th().border)))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.tube_panel(ui));
            });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(th().panel)).show(ui, |ui| self.tube_view(ui));
    }

    fn tube_panel(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.label(RichText::new("Tube parts").size(15.0).strong().color(th().text_strong));
        let rows: Vec<String> = self.tube_parts().iter().map(|p| format!("{}   {}   {} mm × {}", p.name, p.section.label(), tube::fmt(p.length), p.qty)).collect();
        for (i, row) in rows.iter().enumerate() {
            let on = self.tube.sel == Some(i);
            if ui.selectable_label(on, RichText::new(row).color(if on { th().text_strong } else { th().text })).clicked() && !on {
                self.tube.sel = Some(i);
                self.tube.sel_feature = None;
                self.tube.zoom = 0.0;
            }
        }
        if let Some(i) = self.shown_tube() {
            if ui.button("Remove tube part").clicked() {
                self.remove_tube_part(i);
            }
        }
        ui.add_space(4.0);
        egui::CollapsingHeader::new(RichText::new("New tube part").strong()).id_salt("tube_new").default_open(self.tube_parts().is_empty()).show(ui, |ui| self.new_tube_form(ui));
        let Some(i) = self.shown_tube() else { return };
        ui.separator();
        let p = self.tube_parts()[i].clone();
        ui.label(RichText::new(&p.name).size(15.0).strong().color(th().text_strong));
        egui::Grid::new("tube_facts").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            let mut row = |k: &str, v: String| {
                ui.label(RichText::new(k).color(th().text_dim));
                ui.label(v);
                ui.end_row();
            };
            let corner = match (p.section.shape, p.section.corner) {
                (Shape::Round, _) => String::new(),
                (_, Some(_)) => String::new(),
                (_, None) => format!(" R{}", tube::fmt(p.section.corner_radius())),
            };
            row("Section", format!("{} {}{corner}", p.section.shape.name(), p.section.label()));
            row("Length", format!("{} mm", tube::fmt(p.length)));
            row("Material", crate::engine::material::name_or(p.material, if p.material_name.is_empty() { "?" } else { &p.material_name }));
            row("Quantity", p.qty.to_string());
            row("Cut length", format!("{} mm", tube::fmt((p.cut_length() * 10.0).round() / 10.0)));
        });
        ui.add_space(4.0);
        ui.label(RichText::new("Features").strong());
        let problems = tube::problems(&p);
        let mut remove = None;
        for (k, f) in p.features.iter().enumerate() {
            ui.horizontal(|ui| {
                let on = self.tube.sel_feature == Some(k);
                let warn = problems.iter().any(|x| x.feature == k);
                let text = format!("{}  {}", k + 1, f.label());
                let col = if warn { th().warn_fg } else if on { th().text_strong } else { th().text };
                if ui.selectable_label(on, RichText::new(text).color(col)).clicked() {
                    self.tube.sel_feature = if on { None } else { Some(k) };
                }
                if ui.small_button("Remove").clicked() {
                    remove = Some(k);
                }
            });
        }
        if let Some(k) = remove {
            self.remove_tube_feature(i, k);
        }
        egui::CollapsingHeader::new(RichText::new("Add feature").strong()).id_salt("tube_feat").default_open(true).show(ui, |ui| self.new_feature_form(ui, i, p.section.shape));
        if !problems.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new("Problems").strong().color(th().warn_fg));
            for x in &problems {
                ui.label(RichText::new(format!("⚠ {}", x.text)).color(th().warn_fg));
            }
        }
    }

    fn new_tube_form(&mut self, ui: &mut egui::Ui) {
        let next = tube::next_name(self.tube_parts());
        let mut material = self.tube.new.material.unwrap_or(self.spec.material);
        let f = &mut self.tube.new;
        let mm = size;
        egui::Grid::new("tube_new_grid").num_columns(2).spacing([10.0, 5.0]).show(ui, |ui| {
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut f.name).hint_text(next.as_str()).desired_width(170.0));
            ui.end_row();
            ui.label("Section");
            egui::ComboBox::from_id_salt("tube_shape").selected_text(f.shape.name()).width(170.0).show_ui(ui, |ui| {
                for s in Shape::ALL {
                    ui.selectable_value(&mut f.shape, s, s.name());
                }
            });
            ui.end_row();
            match f.shape {
                Shape::Round => {
                    ui.label("Diameter");
                    ui.add(mm(&mut f.width));
                    ui.end_row();
                }
                Shape::Square => {
                    ui.label("Side");
                    ui.add(mm(&mut f.width));
                    ui.end_row();
                }
                Shape::Rectangular => {
                    ui.label("Width");
                    ui.add(mm(&mut f.width));
                    ui.end_row();
                    ui.label("Height");
                    ui.add(mm(&mut f.height));
                    ui.end_row();
                }
            }
            ui.label("Wall");
            ui.add(egui::DragValue::new(&mut f.wall).speed(0.1).range(0.0..=1000.0).max_decimals(2).suffix(" mm"));
            ui.end_row();
            if f.shape != Shape::Round {
                ui.label("Corner radius");
                let hint = format!("{} (2 × wall)", tube::fmt(tube::CORNER_PER_WALL * f.wall));
                ui.add(egui::TextEdit::singleline(&mut f.corner).hint_text(hint).desired_width(120.0));
                ui.end_row();
            }
            ui.label("Length");
            ui.add(mm(&mut f.length));
            ui.end_row();
            ui.label("Material");
            if crate::matpick::combo(ui, "tube_new", &mut material, 170.0, &[]) {
                f.material = Some(material);
            }
            ui.end_row();
            ui.label("Quantity");
            ui.add(egui::DragValue::new(&mut f.qty).range(1..=100_000));
            ui.end_row();
        });
        if ui.button("Add tube part").clicked() {
            let f = self.tube.new.clone();
            let made = (|| {
                let corner = match f.corner.trim() {
                    "" => None,
                    t => Some(crate::engine::ops::finite(t).ok_or_else(|| format!("Corner radius: '{t}' isn't a number of mm (leave it empty for 2 × the wall)."))?),
                };
                let height = (f.shape == Shape::Rectangular).then_some(f.height);
                let s = Section::new(f.shape, f.width, height, f.wall, if f.shape == Shape::Round { None } else { corner })?;
                let name = if f.name.trim().is_empty() { next.clone() } else { f.name.clone() };
                TubePart::new(&name, material, &crate::engine::material::stored_name(material, ""), s, f.length, f.qty)
            })();
            match made.and_then(|p| self.add_tube_part(p)) {
                Ok(_) => {
                    self.tube.said = None;
                    self.tube.new.name.clear();
                }
                Err(e) => self.tube.said = Some((Form::Part, e)),
            }
        }
        if let Some((Form::Part, e)) = &self.tube.said {
            ui.label(RichText::new(e).color(th().warn_fg));
        }
    }

    fn new_feature_form(&mut self, ui: &mut egui::Ui, i: usize, shape: Shape) {
        let f = &mut self.tube.feat;
        let mm = place;
        egui::Grid::new("tube_feat_grid").num_columns(2).spacing([10.0, 5.0]).show(ui, |ui| {
            ui.label("Kind");
            let name = |k: &str| match k {
                "slot" => "Slot",
                "rectangle" => "Rectangle",
                _ => "Round hole",
            };
            egui::ComboBox::from_id_salt("tube_feat_kind").selected_text(name(f.kind)).width(150.0).show_ui(ui, |ui| {
                for k in ["hole", "slot", "rectangle"] {
                    ui.selectable_value(&mut f.kind, k, name(k));
                }
            });
            ui.end_row();
            if shape == Shape::Round {
                ui.label("Around");
                ui.add(egui::DragValue::new(&mut f.around).speed(1.0).range(0.0..=359.99).max_decimals(2).suffix("°"));
                ui.end_row();
            } else {
                ui.label("Face");
                egui::ComboBox::from_id_salt("tube_feat_face").selected_text(f.face.name()).width(150.0).show_ui(ui, |ui| {
                    for face in Face::ALL {
                        ui.selectable_value(&mut f.face, face, face.name());
                    }
                });
                ui.end_row();
            }
            ui.label("Along");
            ui.add(mm(&mut f.along));
            ui.end_row();
            if shape != Shape::Round {
                ui.label("Across");
                ui.add(mm(&mut f.across));
                ui.end_row();
            }
            match f.kind {
                "slot" => {
                    ui.label("Length");
                    ui.add(size(&mut f.slot_length));
                    ui.end_row();
                    ui.label("Width");
                    ui.add(size(&mut f.slot_width));
                    ui.end_row();
                    ui.label("Angle");
                    ui.add(egui::DragValue::new(&mut f.angle).speed(1.0).range(-360.0..=360.0).max_decimals(2).suffix("°"));
                    ui.end_row();
                }
                "rectangle" => {
                    ui.label("Width");
                    ui.add(size(&mut f.rect_width));
                    ui.end_row();
                    ui.label("Height");
                    ui.add(size(&mut f.rect_height));
                    ui.end_row();
                    ui.label("Corner radius");
                    ui.add(size(&mut f.corner));
                    ui.end_row();
                }
                _ => {
                    ui.label("Diameter");
                    ui.add(size(&mut f.diameter));
                    ui.end_row();
                }
            }
        });
        if ui.button("Add feature").clicked() {
            let f = self.tube.feat.feature(shape);
            match self.add_tube_feature(i, f) {
                Ok(_) => self.tube.said = None,
                Err(e) => self.tube.said = Some((Form::Feature, e)),
            }
        }
        if let Some((Form::Feature, e)) = &self.tube.said {
            ui.label(RichText::new(e).color(th().warn_fg));
        }
    }

    /// The solid, with its cut paths and face names.
    fn tube_view(&mut self, ui: &mut egui::Ui) {
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let mut bg = egui::Mesh::default();
        bg.colored_vertex(rect.left_top(), th().canvas_a);
        bg.colored_vertex(rect.right_top(), th().canvas_b);
        bg.colored_vertex(rect.right_bottom(), th().canvas_b);
        bg.colored_vertex(rect.left_bottom(), th().canvas_a);
        bg.add_triangle(0, 1, 2);
        bg.add_triangle(0, 2, 3);
        painter.add(egui::Shape::mesh(bg));
        let Some(i) = self.shown_tube() else {
            painter.text(rect.center(), Align2::CENTER_CENTER, "No tube parts in this job", FontId::proportional(15.0), Color32::from_gray(170));
            return;
        };
        let part = self.tube_parts()[i].clone();
        let v = &mut self.tube;
        // Turn (drag), pan (right or middle drag), zoom (scroll, about the pointer).
        if resp.dragged_by(egui::PointerButton::Primary) {
            let d = resp.drag_delta();
            v.cam.yaw -= f64::from(d.x) * 0.4;
            v.cam.pitch = (v.cam.pitch + f64::from(d.y) * 0.4).clamp(-89.0, 89.0);
        }
        if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
            v.pan += resp.drag_delta();
        }
        if resp.double_clicked() {
            v.zoom = 0.0;
        }
        let pic = tube::picture(&part, &v.cam);
        let (w, h) = ((pic.max[0] - pic.min[0]).max(1.0) as f32, (pic.max[1] - pic.min[1]).max(1.0) as f32);
        if v.zoom <= 0.0 {
            v.zoom = ((rect.width() - 80.0) / w).min((rect.height() - 100.0) / h).max(0.01);
            v.pan = Vec2::ZERO;
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let k = (scroll * 0.0015).exp();
                let z = (v.zoom * k).clamp(0.005, 400.0);
                if let Some(p) = resp.hover_pos() {
                    let c = rect.center();
                    v.pan = (p - c) - (p - c - v.pan) * (z / v.zoom);
                }
                v.zoom = z;
            }
        }
        let (cx, cy) = (((pic.min[0] + pic.max[0]) / 2.0) as f32, ((pic.min[1] + pic.max[1]) / 2.0) as f32);
        let (zoom, pan) = (v.zoom, v.pan);
        let at = |q: [f64; 2]| rect.center() + pan + Vec2::new((q[0] as f32 - cx) * zoom, -(q[1] as f32 - cy) * zoom);
        let sel = v.sel_feature;
        let mut mesh = egui::Mesh::default();
        for t in &pic.tris {
            let c = match t.skin {
                // The picked feature's cut-out takes a touch of the accent.
                Skin::Hole if Some(t.feature) == sel => Color32::from_rgb(52, 48, 110),
                Skin::Hole => HOLE,
                Skin::Inner => shaded(INNER, t.light),
                Skin::End => shaded(END, t.light),
                Skin::Outer => shaded(OUTER, t.light),
            };
            let n = mesh.vertices.len() as u32;
            for q in t.pts {
                mesh.colored_vertex(at(q), c);
            }
            mesh.add_triangle(n, n + 1, n + 2);
        }
        painter.add(egui::Shape::mesh(mesh));
        // The picked feature's path last, so it is drawn over the others.
        let mut runs: Vec<&tube::PathRun> = pic.paths.iter().collect();
        runs.sort_by_key(|r| Some(r.feature) == sel);
        for run in runs {
            let on = Some(run.feature) == sel;
            let (col, wid) = if on { (th().accent, 3.2) } else { (CUT, 2.0) };
            painter.add(egui::Shape::line(run.pts.iter().map(|&q| at(q)).collect(), Stroke::new(wid, col)));
        }
        for (q, text) in &pic.labels {
            let p = at(*q);
            let g = painter.layout_no_wrap(text.clone(), FontId::proportional(12.5), Color32::WHITE);
            let r = Rect::from_center_size(p, g.size() + Vec2::new(14.0, 6.0));
            painter.rect_filled(r, CornerRadius::same(8), th().overlay);
            painter.galley(r.min + Vec2::new(7.0, 3.0), g, Color32::WHITE);
        }
        // A click on a cut path picks its feature; on the solid elsewhere, none.
        if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                let hit = pic.paths.iter().flat_map(|r| r.pts.iter().map(move |&q| (r.feature, q))).map(|(k, q)| (k, at(q).distance(p))).filter(|x| x.1 < 9.0).min_by(|a, b| a.1.total_cmp(&b.1));
                self.tube.sel_feature = hit.map(|x| x.0);
            }
        }
        self.axes(&painter, rect);
        // The view's own buttons, top left.
        let bar = Rect::from_min_size(rect.left_top() + Vec2::new(10.0, 10.0), Vec2::new(300.0, 28.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(bar), |ui| {
            ui.horizontal(|ui| {
                if ui.button("Fit").on_hover_text("Fit the part in the view (or double-click it)").clicked() {
                    self.tube.zoom = 0.0;
                }
                ui.label(RichText::new(format!("{}   {} {}   {} mm", part.name, part.section.shape.name(), part.section.label(), tube::fmt(part.length))).color(Color32::from_gray(225)));
            });
        });
    }

    /// The part's X (along the bar), Y and Z, bottom left, as the view turns.
    fn axes(&self, painter: &egui::Painter, rect: Rect) {
        let o = Pos2::new(rect.left() + 46.0, rect.bottom() - 46.0);
        for (dir, name, col) in [([1.0, 0.0, 0.0], "X", Color32::from_rgb(239, 68, 68)), ([0.0, 1.0, 0.0], "Y", Color32::from_rgb(34, 197, 94)), ([0.0, 0.0, 1.0], "Z", Color32::from_rgb(96, 165, 250))] {
            let q = self.tube.cam.project(dir);
            let e = o + Vec2::new(q[0] as f32, -q[1] as f32) * 28.0;
            painter.line_segment([o, e], Stroke::new(2.0, col));
            painter.text(e + (e - o).normalized() * 9.0, Align2::CENTER_CENTER, name, FontId::proportional(11.5), col);
        }
    }

    /// The status bar on Part 3D: the job's tube parts, the one shown.
    pub fn tube_status_bar(&mut self, ui: &mut egui::Ui) {
        let parts = self.tube_parts();
        let qty: u32 = parts.iter().map(|p| p.qty).sum();
        let (n, shown) = (parts.len(), self.shown_tube().map(|i| parts[i].clone()));
        ui.horizontal(|ui| {
            ui.label(format!("Tube parts: {n} / Total Qty: {qty}"));
            ui.separator();
            if let Some(p) = shown {
                ui.label(RichText::new(format!("{} / {} / {} / {} mm", p.name, p.qty, p.section.label(), tube::fmt(p.length))).monospace().color(th().text_strong));
                ui.separator();
            }
            ui.add_space(8.0);
            ui.label(RichText::new(&self.status).color(th().text_dim));
        });
    }

    /// Screenshots (`--workspace=tube`): made-up tube parts in the open job,
    /// Part 3D in front; `--tube-part=N` shows the Nth, `--tube-feature=N`
    /// picks a feature, `--tube-screen=jobs` the Jobs tab instead.
    pub fn demo_tubes(&mut self) {
        let square = Section::new(Shape::Square, 50.0, None, 3.0, None).expect("a 50 × 50 × 3 tube");
        let mut a = TubePart::new("DEMO-TUBE-1", self.spec.material, "", square, 600.0, 4).expect("a part");
        let hole = |along: f64, d: f64, on: On| Feature { kind: Kind::Hole { diameter: d }, on, along, across: 0.0 };
        for f in [
            hole(120.0, 12.0, On::Face(Face::Top)),
            hole(480.0, 12.0, On::Face(Face::Top)),
            Feature { kind: Kind::Slot { length: 60.0, width: 14.0, angle: 0.0 }, on: On::Face(Face::Side), along: 300.0, across: 0.0 },
            Feature { kind: Kind::Rectangle { width: 40.0, height: 24.0, corner: 4.0 }, on: On::Face(Face::Top), along: 300.0, across: 0.0 },
        ] {
            a.add_feature(f).expect("a feature");
        }
        let round = Section::new(Shape::Round, 48.3, None, 3.0, None).expect("a 48.3 × 3 tube");
        let mut b = TubePart::new("DEMO-TUBE-2", self.spec.material, "", round, 400.0, 2).expect("a part");
        for f in [hole(80.0, 16.0, On::Around(0.0)), Feature { kind: Kind::Slot { length: 40.0, width: 12.0, angle: 90.0 }, on: On::Around(60.0), along: 220.0, across: 0.0 }, hole(330.0, 10.0, On::Around(90.0))] {
            b.add_feature(f).expect("a feature");
        }
        let rect = Section::new(Shape::Rectangular, 80.0, Some(40.0), 3.0, Some(5.0)).expect("an 80 × 40 × 3 tube");
        let mut c = TubePart::new("DEMO-TUBE-3", self.spec.material, "", rect, 500.0, 1).expect("a part");
        c.add_feature(hole(60.0, 30.0, On::Face(Face::Side))).expect("a feature");
        c.add_feature(Feature { kind: Kind::Rectangle { width: 30.0, height: 30.0, corner: 0.0 }, on: On::Face(Face::Side), along: 75.0, across: 0.0 }).expect("a feature");
        if let Some(j) = self.jobs.get_mut(self.cur_job) {
            j.tube_parts = vec![a, b, c];
        }
        let arg = |k: &str| std::env::args().find_map(|a| a.strip_prefix(k).and_then(|v| v.parse::<usize>().ok()));
        self.tube.sel = Some(arg("--tube-part=").unwrap_or(1).saturating_sub(1));
        self.tube.sel_feature = arg("--tube-feature=").map(|k| k.saturating_sub(1));
        self.tube.zoom = 0.0;
        self.workspace = crate::Workspace::Tube;
        self.screen = if std::env::args().any(|a| a == "--tube-screen=jobs") { crate::Screen::Jobs } else { crate::Screen::Part3D };
        self.tab = crate::Tab::Home;
    }

    /// The Part 3D tab's ribbon: the job's commands.
    pub fn ribbon_tube(&mut self, ui: &mut egui::Ui) {
        use crate::ui_parts::{ribbon_group, ribbon_small, Icon};
        ribbon_group(ui, "Job", |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(1.0);
                if ribbon_small(ui, Icon::New, "New job", false, true).on_hover_text("Start an empty job").clicked() {
                    self.new_job();
                }
                let r = ribbon_small(ui, Icon::Folder, "Open job ▾", false, true).on_hover_text("Recent jobs, the Library, or any job file (Ctrl + O)");
                egui::Popup::menu(&r).show(|ui| self.open_job_menu(ui));
                if ribbon_small(ui, Icon::Save, "Save job", false, true).on_hover_text("Save the job — its sheet parts, sheets and tube parts (Ctrl + S)").clicked() {
                    self.save_job(false);
                }
            });
        });
    }
}
