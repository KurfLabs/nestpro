//! Tube cutting's Part 3D tab, the workbench (TUB-4, TUB-5, TUB-6, TUB-16,
//! APP-37): the job's tube parts with each one's cuts in order on the left;
//! the part as a solid in the middle (turn: drag, zoom: wheel, pan: right
//! or middle drag) with the cutting run's play bar, and its faces laid out
//! flat under it; the part, the picked feature and the checks on the right.
//! Full view hides the side panels and floats the part and the inspector
//! over the solid. Every change goes through `engine::tube`, the same as the
//! agents' `tube-…` operations.

use crate::engine::tube::{self, Camera, Cut, Doing, Face, Feature, Kind, On, Run, Section, Shape, Skin, TubePart};
use crate::theme::th;
use crate::ui_parts::{draw_icon_with, with_alpha, Icon};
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
    /// The picked feature's fields.
    Edit,
    /// The end cuts' angles.
    Ends,
}

/// The cutting run on the screen: how far in (s) and whether it plays.
#[derive(Clone, Copy, Debug)]
pub struct RunPlay {
    pub t: f64,
    pub playing: bool,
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
    /// Full view: the solid alone, the part and the inspector floating over it.
    pub full: bool,
    /// The faces laid out flat under the solid.
    pub strip: bool,
    /// The cutting run, while one is on the screen (None: the part as made).
    pub run: Option<RunPlay>,
    /// How fast the run plays: 1, 4 or 10 × its own time.
    pub speed: f64,
    /// A view being turned to: (yaw, pitch).
    goal: Option<(f64, f64)>,
    /// Open the Add feature form at the next frame.
    pub adding: bool,
    /// An undo step was taken for the feature field being changed now;
    /// for the end cut's.
    editing: bool,
    editing_ends: bool,
    /// The view's size at the last frame: a new size fits the part again;
    /// so does the run coming on or off (room for the head, or none).
    shown_size: Vec2,
    shown_run: bool,
}

impl Default for TubeView {
    fn default() -> TubeView {
        TubeView {
            sel: None,
            sel_feature: None,
            cam: Camera::default(),
            zoom: 0.0,
            pan: Vec2::ZERO,
            new: NewTube::default(),
            feat: NewFeature::default(),
            said: None,
            full: false,
            strip: true,
            run: None,
            speed: 1.0,
            goal: None,
            adding: false,
            editing: false,
            editing_ends: false,
            shown_size: Vec2::ZERO,
            shown_run: false,
        }
    }
}

/// The tube's grey, its inside and its ends (lighter than an agent's
/// picture, engine::render, for the light view), and a cut-out.
const OUTER: [f32; 3] = [208.0, 215.0, 226.0];
const INNER: [f32; 3] = [128.0, 136.0, 148.0];
const END: [f32; 3] = [176.0, 184.0, 196.0];
const HOLE: Color32 = Color32::from_rgb(30, 33, 40);
const HOLE_PICKED: Color32 = Color32::from_rgb(52, 48, 110);
const CUT: Color32 = Color32::from_rgb(220, 38, 38);
/// A cut the run has made, and the one it is making.
const DONE: Color32 = Color32::from_rgb(96, 106, 124);
const GLOW: Color32 = Color32::from_rgb(249, 115, 22);
/// The beam from the nozzle to the point it cuts.
const BEAM: Color32 = Color32::from_rgb(255, 150, 40);

/// The named views: (label, yaw, pitch).
const ISO: (f64, f64) = (28.0, 30.0);
const FRONT: (f64, f64) = (0.0, 0.0);
const TOP: (f64, f64) = (0.0, 89.9);
const END_VIEW: (f64, f64) = (80.0, 12.0);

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

/// An angle brought to −180 … 180 degrees.
fn wrap180(a: f64) -> f64 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

/// A feature as a row of the cut list: "Ø12 hole · Top · 120".
fn row_text(f: &Feature) -> String {
    format!("{} · {} · {}", f.kind.label(), f.on.label(), tube::fmt(f.along))
}

/// Is `p` inside the closed outline `ring`?
fn inside(p: Pos2, ring: &[Pos2]) -> bool {
    let mut odd = false;
    let n = ring.len();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            odd = !odd;
        }
    }
    odd
}

/// A small icon button (the play bar's).
fn icon_button(ui: &mut egui::Ui, icon: Icon, enabled: bool) -> egui::Response {
    let t = th();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 26.0), if enabled { Sense::click() } else { Sense::hover() });
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), t.hover);
    }
    let (ink, acc) = if enabled { (t.text, t.accent_fg) } else { (with_alpha(t.text_dim, 150), with_alpha(t.text_dim, 150)) };
    draw_icon_with(&ui.painter().with_clip_rect(rect.expand(1.0)), Rect::from_center_size(rect.center(), Vec2::splat(22.0)), icon, ink, acc, false);
    resp
}

/// A floating card over the solid.
fn card() -> egui::Frame {
    let t = th();
    egui::Frame::new()
        .fill(t.card)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .shadow(egui::Shadow { offset: [0, 3], blur: 14, spread: 0, color: Color32::from_black_alpha(50) })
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

    /// The picked feature of the part shown: (part, feature).
    fn picked_feature(&self) -> Option<(usize, usize)> {
        let i = self.shown_tube()?;
        self.tube.sel_feature.filter(|&k| k < self.tube_parts()[i].features.len()).map(|k| (i, k))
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

    /// The same without an undo step: the step was taken when the change
    /// (a drag, a typed value) began.
    fn change_tubes_quiet<T>(&mut self, f: impl FnOnce(&mut Vec<TubePart>) -> Result<T, String>) -> Result<T, String> {
        let Some(j) = self.jobs.get_mut(self.cur_job) else { return Err("Open a job first.".into()) };
        let mut list = j.tube_parts.clone();
        let out = f(&mut list)?;
        j.tube_parts = list;
        Ok(out)
    }

    /// Show tube part `i`: its run off, fitted in the view.
    fn pick_tube(&mut self, i: usize) {
        self.tube.sel = Some(i);
        self.tube.sel_feature = None;
        self.tube.run = None;
        self.tube.zoom = 0.0;
    }

    /// New tube part (`tube-add`): refused with what to change, as there.
    pub fn add_tube_part(&mut self, p: TubePart) -> Result<usize, String> {
        let name = p.name.clone();
        let i = self.change_tubes(|list| tube::add_part(list, p))?;
        self.pick_tube(i);
        self.status = format!("Tube part {} '{name}' added to {}.", i + 1, self.job_name);
        Ok(i)
    }

    /// Remove tube part (`tube-remove`).
    pub fn remove_tube_part(&mut self, i: usize) {
        if let Ok(p) = self.change_tubes(|list| if i < list.len() { Ok(list.remove(i)) } else { Err(String::new()) }) {
            self.status = format!("Tube part '{}' removed.", p.name);
            let n = self.tube_parts().len();
            self.pick_tube(i.min(n.saturating_sub(1)));
            if n == 0 {
                self.tube.sel = None;
            }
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

    /// Move a feature in the cut order (`tube-order`, TU13).
    pub fn move_tube_feature(&mut self, i: usize, k: usize, to: usize) {
        match self.change_tubes(|list| tube::move_feature(list.get_mut(i).ok_or_else(|| "Pick a tube part first.".to_string())?, k, to)) {
            Ok(()) => {
                self.tube.sel_feature = Some(to);
                let f = &self.tube_parts()[i].features[to];
                self.status = format!("{} is cut {} of {} now.", f.kind.label(), to + 1, self.tube_parts()[i].features.len());
            }
            Err(e) => self.status = e,
        }
    }

    /// Open the Add feature form for a kind ("hole", "slot", "rectangle").
    fn open_add(&mut self, kind: &'static str) {
        self.tube.feat.kind = kind;
        self.tube.adding = true;
    }

    /// Put the run at `t` s, paused if it wasn't on.
    fn seek_run(&mut self, t: f64) {
        match &mut self.tube.run {
            Some(r) => r.t = t,
            None => self.tube.run = Some(RunPlay { t, playing: false }),
        }
    }

    /// The Part 3D tab: the cut list, the solid over its faces laid out
    /// flat, the inspector; in full view the solid alone.
    pub fn part3d_screen(&mut self, ui: &mut egui::Ui) {
        if self.tube.sel.is_none_or(|i| i >= self.tube_parts().len()) {
            self.tube.sel = (!self.tube_parts().is_empty()).then_some(0);
        }
        if self.picked_feature().is_none() {
            self.tube.sel_feature = None;
        }
        let run = self.shown_tube().map(|i| tube::run(&self.tube_parts()[i])).unwrap_or_default();
        if let Some(r) = &mut self.tube.run {
            r.t = r.t.clamp(0.0, run.total);
        }
        if !self.tube.full {
            let frame = egui::Frame::new().fill(th().panel).inner_margin(egui::Margin::same(10)).stroke(Stroke::new(1.0, th().border));
            egui::Panel::left("tube_parts").resizable(true).default_size(270.0).min_size(220.0).frame(frame).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.tube_tree(ui, &run));
            });
            egui::Panel::right("tube_inspector").resizable(true).default_size(310.0).min_size(260.0).frame(frame).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.tube_inspector(ui, &run));
            });
            if self.tube.strip {
                egui::Panel::bottom("tube_strip")
                    .resizable(true)
                    .default_size(200.0)
                    .min_size(110.0)
                    .frame(egui::Frame::new().fill(th().panel).inner_margin(egui::Margin::symmetric(10, 6)).stroke(Stroke::new(1.0, th().border)))
                    .show(ui, |ui| self.tube_strip(ui, &run));
            }
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(th().panel)).show(ui, |ui| self.tube_view(ui, &run));
    }

    /// The job's tube parts; under the one shown, its cuts in the order
    /// they are made (TU13, TU14), ticked off as the run makes them.
    fn tube_tree(&mut self, ui: &mut egui::Ui, run: &Run) {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(RichText::new("Tube parts").size(15.0).strong().color(th().text_strong));
        let parts: Vec<TubePart> = self.tube_parts().to_vec();
        let now = self.tube.run.map(|r| r.t);
        for (i, p) in parts.iter().enumerate() {
            let on = self.tube.sel == Some(i);
            let row = format!("{}   {} · {} mm × {}", p.name, p.section.label(), tube::fmt(p.length), p.qty);
            if ui.selectable_label(on, RichText::new(row).strong().color(if on { th().text_strong } else { th().text })).clicked() && !on {
                self.pick_tube(i);
            }
            if !on {
                continue;
            }
            let at = now.and_then(|t| run.at(&p.section, t));
            let problems = tube::problems(p);
            ui.indent(("tube_cuts", i), |ui| {
                for (n, c) in run.cuts.iter().enumerate() {
                    let mark = match (now, at) {
                        (Some(t), _) if c.end <= t => "✔ ",
                        (_, Some(a)) if a.cut == n => "▶ ",
                        _ => "",
                    };
                    let (text, picked, warn) = match c.cut {
                        Cut::Feature(k) => (format!("{mark}{}  {}", k + 1, row_text(&p.features[k])), self.tube.sel_feature == Some(k), problems.iter().any(|x| x.feature == k)),
                        cut => (format!("{mark}{}", cut.name(p)), false, false),
                    };
                    let col = if warn { th().warn_fg } else if picked || at.is_some_and(|a| a.cut == n) { th().text_strong } else { th().text };
                    if ui.selectable_label(picked, RichText::new(text).color(col)).clicked() {
                        if let Cut::Feature(k) = c.cut {
                            self.tube.sel_feature = if picked && now.is_none() { None } else { Some(k) };
                        }
                        if self.tube.run.is_some() {
                            self.seek_run(c.pierce);
                        }
                    }
                }
            });
        }
        if parts.is_empty() {
            ui.label(RichText::new("No tube parts in this job").color(th().text_dim));
        }
        ui.add_space(6.0);
        egui::CollapsingHeader::new(RichText::new("New tube part").strong()).id_salt("tube_new").default_open(parts.is_empty()).show(ui, |ui| self.new_tube_form(ui));
    }

    /// The part, the picked feature (its fields change it), the Add
    /// feature form and the checks.
    fn tube_inspector(&mut self, ui: &mut egui::Ui, run: &Run) {
        ui.spacing_mut().item_spacing.y = 5.0;
        let Some(i) = self.shown_tube() else {
            ui.label(RichText::new("No tube parts in this job").color(th().text_dim));
            return;
        };
        let p = self.tube_parts()[i].clone();
        ui.label(RichText::new(&p.name).size(15.0).strong().color(th().text_strong));
        egui::Grid::new("tube_facts").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            let mut row = |k: &str, v: String| {
                ui.label(RichText::new(k).color(th().text_dim));
                ui.label(v);
                ui.end_row();
            };
            let corner = match (p.section.shape, p.section.corner) {
                (Shape::Round, _) | (_, Some(_)) => String::new(),
                (_, None) => format!(" R{}", tube::fmt(p.section.corner_radius())),
            };
            row("Section", format!("{} {}{corner}", p.section.shape.name(), p.section.label()));
            row("Length", format!("{} mm", tube::fmt(p.length)));
            row("Material", crate::engine::material::name_or(p.material, if p.material_name.is_empty() { "?" } else { &p.material_name }));
            row("Quantity", p.qty.to_string());
            row("Cut length", format!("{} mm", tube::fmt((p.cut_length() * 10.0).round() / 10.0)));
            row("Pierces", run.cuts.len().to_string());
        });
        if ui.button("Remove tube part").clicked() {
            self.remove_tube_part(i);
            return;
        }
        ui.separator();
        self.end_fields(ui, i, &p);
        let problems = tube::problems(&p);
        if let Some((_, k)) = self.picked_feature() {
            ui.separator();
            ui.label(RichText::new(format!("Feature {} · {}", k + 1, p.features[k].kind.label())).size(14.0).strong().color(th().text_strong));
            self.feature_fields(ui, i, k, &p);
            let n = p.features.len();
            let (mut to, mut remove) = (None, false);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(k > 0, |ui| {
                    if ui.button("Cut earlier").on_hover_text("Cut this feature before the one above it").clicked() {
                        to = Some(k - 1);
                    }
                });
                ui.add_enabled_ui(k + 1 < n, |ui| {
                    if ui.button("Cut later").on_hover_text("Cut this feature after the one below it").clicked() {
                        to = Some(k + 1);
                    }
                });
                if ui.button("Remove").clicked() {
                    remove = true;
                }
            });
            for x in problems.iter().filter(|x| x.feature == k) {
                ui.label(RichText::new(format!("⚠ {}", x.text)).color(th().warn_fg));
            }
            if let Some(to) = to {
                self.move_tube_feature(i, k, to);
            }
            if remove {
                self.remove_tube_feature(i, k);
            }
        }
        ui.separator();
        let open = std::mem::take(&mut self.tube.adding).then_some(true);
        egui::CollapsingHeader::new(RichText::new("Add feature").strong()).id_salt("tube_feat").default_open(p.features.is_empty()).open(open).show(ui, |ui| self.new_feature_form(ui, i, p.section.shape));
        ui.separator();
        ui.label(RichText::new("Checks").strong());
        if problems.is_empty() {
            ui.label(RichText::new("✔ No problems").color(th().ok_fg));
        }
        for x in &problems {
            ui.label(RichText::new(format!("⚠ {}", x.text)).color(th().warn_fg));
        }
    }

    /// The two ends' mitre and bevel angles (TUB-7, `tube-end`); a change
    /// is made at once, one undo step for each drag or typing.
    fn end_fields(&mut self, ui: &mut egui::Ui, i: usize, p: &TubePart) {
        ui.label(RichText::new("Ends").strong());
        let mut ends = p.ends;
        let mut busy = false;
        egui::Grid::new(("tube_ends", i)).num_columns(4).spacing([8.0, 4.0]).show(ui, |ui| {
            ui.label("");
            for h in ["Top", "Side", "Bevel"] {
                ui.label(RichText::new(h).color(th().text_dim)).on_hover_text(match h {
                    "Top" => "The mitre seen from the Top: + makes the Side the short side",
                    "Side" => "The mitre seen from the Side: + makes the Top the short side",
                    _ => "The cut leaning back for a weld: the outside shorter than the inside",
                });
            }
            ui.end_row();
            for (e, name) in ends.iter_mut().zip(["Left end", "Right end"]) {
                ui.label(name);
                let m = tube::MITRE_MAX;
                for (v, lo, hi) in [(&mut e.top, -m, m), (&mut e.side, -m, m), (&mut e.bevel, 0.0, tube::BEVEL_MAX)] {
                    let r = ui.add(egui::DragValue::new(v).speed(0.5).range(lo..=hi).max_decimals(2).suffix("°"));
                    busy |= r.dragged() || r.has_focus();
                }
                ui.end_row();
            }
        });
        if ends != p.ends {
            // A refused change leaves no undo step.
            let res = p.clone().set_ends(ends).and_then(|()| {
                if !self.tube.editing_ends {
                    self.checkpoint();
                    self.tube.editing_ends = true;
                }
                self.change_tubes_quiet(|list| list.get_mut(i).ok_or_else(String::new)?.set_ends(ends))
            });
            match res {
                Ok(()) => {
                    if matches!(self.tube.said, Some((Form::Ends, _))) {
                        self.tube.said = None;
                    }
                }
                Err(e) => self.tube.said = Some((Form::Ends, e)),
            }
        }
        if !busy {
            self.tube.editing_ends = false;
        }
        if let Some((Form::Ends, e)) = &self.tube.said {
            ui.label(RichText::new(e).color(th().warn_fg));
        }
    }

    /// The picked feature's place and sizes; a change is made at once
    /// (`tube-feature-change`, TU17), one undo step for each drag or typing.
    fn feature_fields(&mut self, ui: &mut egui::Ui, i: usize, k: usize, p: &TubePart) {
        let before = p.features[k].clone();
        let mut f = before.clone();
        let mut busy = false;
        egui::Grid::new(("tube_edit", k)).num_columns(2).spacing([10.0, 5.0]).show(ui, |ui| {
            let mut track = |r: egui::Response| busy |= r.dragged() || r.has_focus();
            match &mut f.on {
                On::Around(a) => {
                    ui.label("Around");
                    track(ui.add(egui::DragValue::new(a).speed(1.0).range(0.0..=359.99).max_decimals(2).suffix("°")));
                    ui.end_row();
                }
                On::Face(face) => {
                    ui.label("Face");
                    egui::ComboBox::from_id_salt(("tube_edit_face", k)).selected_text(face.name()).width(150.0).show_ui(ui, |ui| {
                        for g in Face::ALL {
                            ui.selectable_value(face, g, g.name());
                        }
                    });
                    ui.end_row();
                }
            }
            ui.label("Along");
            track(ui.add(place(&mut f.along)));
            ui.end_row();
            if matches!(f.on, On::Face(_)) {
                ui.label("Across");
                track(ui.add(place(&mut f.across)));
                ui.end_row();
            }
            match &mut f.kind {
                Kind::Hole { diameter } => {
                    ui.label("Diameter");
                    track(ui.add(size(diameter)));
                    ui.end_row();
                }
                Kind::Slot { length, width, angle } => {
                    ui.label("Length");
                    track(ui.add(size(length)));
                    ui.end_row();
                    ui.label("Width");
                    track(ui.add(size(width)));
                    ui.end_row();
                    ui.label("Angle");
                    // An agent's angle past a turn is kept as given until edited.
                    track(ui.add(egui::DragValue::new(angle).speed(1.0).range(-360.0..=360.0).clamp_existing_to_range(false).max_decimals(2).suffix("°")));
                    ui.end_row();
                }
                Kind::Rectangle { width, height, corner } => {
                    ui.label("Width");
                    track(ui.add(size(width)));
                    ui.end_row();
                    ui.label("Height");
                    track(ui.add(size(height)));
                    ui.end_row();
                    ui.label("Corner radius");
                    track(ui.add(size(corner)));
                    ui.end_row();
                }
            }
        });
        if f != before {
            // A refused change leaves no undo step.
            let res = p.clone().change_feature(k, f.clone()).and_then(|()| {
                if !self.tube.editing {
                    self.checkpoint();
                    self.tube.editing = true;
                }
                self.change_tubes_quiet(|list| list.get_mut(i).ok_or_else(String::new)?.change_feature(k, f))
            });
            match res {
                Ok(()) => {
                    if matches!(self.tube.said, Some((Form::Edit, _))) {
                        self.tube.said = None;
                    }
                }
                Err(e) => self.tube.said = Some((Form::Edit, e)),
            }
        }
        if !busy {
            self.tube.editing = false;
        }
        if let Some((Form::Edit, e)) = &self.tube.said {
            ui.label(RichText::new(e).color(th().warn_fg));
        }
    }

    fn new_tube_form(&mut self, ui: &mut egui::Ui) {
        let next = tube::next_name(self.tube_parts());
        let mut material = self.tube.new.material.unwrap_or(self.spec.material);
        let f = &mut self.tube.new;
        let mm = size;
        egui::Grid::new("tube_new_grid").num_columns(2).spacing([10.0, 5.0]).show(ui, |ui| {
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut f.name).hint_text(next.as_str()).desired_width(150.0));
            ui.end_row();
            ui.label("Section");
            egui::ComboBox::from_id_salt("tube_shape").selected_text(f.shape.name()).width(150.0).show_ui(ui, |ui| {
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
            if crate::matpick::combo(ui, "tube_new", &mut material, 150.0, &[]) {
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

    /// TUB-5: the part's faces laid out flat, one over the other (a round
    /// tube's surface from 0° round to 360°), its features numbered; during
    /// the run the cut-outs open as they are cut and the head is a dot.
    /// A click on a feature picks it.
    fn tube_strip(&mut self, ui: &mut egui::Ui, run: &Run) {
        let Some(i) = self.shown_tube() else {
            ui.label(RichText::new("No tube parts in this job").color(th().text_dim));
            return;
        };
        let part = self.tube_parts()[i].clone();
        let round = part.section.shape == Shape::Round;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Unrolled").strong().color(th().text_strong));
            ui.label(RichText::new(if round { "the surface from 0° round to 360°" } else { "the flat of each face" }).color(th().text_dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Hide").on_hover_text("Hide the unrolled faces (Unrolled on the ribbon shows them again)").clicked() {
                    self.tube.strip = false;
                }
            });
        });
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click());
        let painter = ui.painter_at(rect);
        let bands = tube::unrolled(&part);
        if bands.is_empty() {
            return;
        }
        let (names_w, gap) = (84.0f32, 10.0f32);
        let total: f64 = bands.iter().map(|b| b.hi - b.lo).sum();
        let avail_w = f64::from((rect.width() - names_w - 12.0).max(40.0));
        let avail_h = f64::from((rect.height() - 8.0 - gap * (bands.len() - 1) as f32).max(20.0));
        let s = (avail_w / part.length).min(avail_h / total.max(1e-9));
        let used = (total * s) as f32 + gap * (bands.len() - 1) as f32;
        let mut top = rect.top() + ((rect.height() - used) / 2.0).max(4.0);
        let x0 = rect.left() + names_w;
        let now = self.tube.run.map(|r| r.t);
        let at = now.and_then(|t| run.at(&part.section, t));
        let click = if resp.clicked() { resp.interact_pointer_pos() } else { None };
        let mut hit = None;
        let dark = th().dark;
        let (band_fill, hole_fill) = if dark { (Color32::from_rgb(44, 48, 60), Color32::from_rgb(16, 18, 24)) } else { (Color32::from_rgb(228, 233, 240), Color32::from_rgb(40, 44, 54)) };
        for (bi, b) in bands.iter().enumerate() {
            let h = ((b.hi - b.lo) * s) as f32;
            let br = Rect::from_min_size(Pos2::new(x0, top), Vec2::new((b.length * s) as f32, h));
            let map = |q: [f64; 2], sh: f64| Pos2::new(x0 + (q[0] * s) as f32, br.bottom() - ((q[1] + sh - b.lo) * s) as f32);
            // The part between its two ends (slanted on a mitre, TU19).
            let mut fill = egui::Mesh::default();
            for (l, r) in b.ends[0].iter().zip(&b.ends[1]) {
                fill.colored_vertex(map(*l, 0.0), band_fill);
                fill.colored_vertex(map(*r, 0.0), band_fill);
            }
            for k in 0..b.ends[0].len().saturating_sub(1) as u32 {
                fill.add_triangle(2 * k, 2 * k + 1, 2 * k + 3);
                fill.add_triangle(2 * k, 2 * k + 3, 2 * k + 2);
            }
            painter.add(egui::Shape::mesh(fill));
            painter.text(Pos2::new(rect.left() + 2.0, br.center().y), Align2::LEFT_CENTER, &b.name, FontId::proportional(12.5), th().text);
            let clip = painter.with_clip_rect(br);
            if round {
                for deg in [90.0f64, 180.0, 270.0] {
                    let y = map([0.0, deg.to_radians() * part.section.width / 2.0], 0.0).y;
                    clip.add(egui::Shape::dashed_line(&[Pos2::new(br.left(), y), Pos2::new(br.right(), y)], Stroke::new(1.0, th().control_edge), 6.0, 4.0));
                    clip.text(Pos2::new(br.left() + 4.0, y - 2.0), Align2::LEFT_BOTTOM, format!("{deg}°"), FontId::proportional(10.5), th().text_dim);
                }
            }
            let shifts: &[f64] = if round { &[-(b.hi - b.lo), 0.0, b.hi - b.lo] } else { &[0.0] };
            for (k, pts) in &b.features {
                let open = now.is_none_or(|t| run.feature_done(*k, t));
                let picked = self.tube.sel_feature == Some(*k);
                for &sh in shifts {
                    let ring: Vec<Pos2> = pts.iter().map(|&q| map(q, sh)).collect();
                    if !ring.iter().any(|p| br.expand(1.0).contains(*p)) {
                        continue;
                    }
                    let stroke = Stroke::new(if picked { 2.4 } else { 1.3 }, if picked { th().accent } else { CUT });
                    clip.add(egui::Shape::convex_polygon(ring.clone(), if open { hole_fill } else { Color32::TRANSPARENT }, stroke));
                    if click.is_some_and(|c| br.contains(c) && inside(c, &ring)) {
                        hit = Some(*k);
                    }
                    let c = ring.iter().fold(Vec2::ZERO, |a, p| a + p.to_vec2()) / ring.len().max(1) as f32;
                    if br.contains(c.to_pos2()) {
                        let label_col = if open { Color32::WHITE } else { th().text_strong };
                        clip.text(c.to_pos2(), Align2::CENTER_CENTER, (k + 1).to_string(), FontId::proportional(11.5), label_col);
                    }
                }
            }
            painter.add(egui::Shape::closed_line(b.outline().into_iter().map(|q| map(q, 0.0)).collect(), Stroke::new(1.0, th().control_edge)));
            if let Some(a) = at {
                let (hb, q) = tube::flat_at(&part, a.head, a.normal);
                if hb == bi {
                    let p = map([q[0], q[1].clamp(b.lo, b.hi)], 0.0);
                    painter.circle_filled(p, 7.0, with_alpha(GLOW, 70));
                    painter.circle_filled(p, 3.5, GLOW);
                }
            }
            top += h + gap;
        }
        if resp.clicked() {
            self.tube.sel_feature = hit;
        }
    }

    /// The solid, with its cut paths and face names; the cutting run's
    /// head, trail and turning tube (TU16); the play bar and the views.
    fn tube_view(&mut self, ui: &mut egui::Ui, run: &Run) {
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let (ca, cb) = if th().dark { (th().canvas_a, th().canvas_b) } else { (Color32::from_rgb(249, 250, 252), Color32::from_rgb(220, 226, 234)) };
        let mut bg = egui::Mesh::default();
        bg.colored_vertex(rect.left_top(), ca);
        bg.colored_vertex(rect.right_top(), ca);
        bg.colored_vertex(rect.right_bottom(), cb);
        bg.colored_vertex(rect.left_bottom(), cb);
        bg.add_triangle(0, 1, 2);
        bg.add_triangle(0, 2, 3);
        painter.add(egui::Shape::mesh(bg));
        let Some(i) = self.shown_tube() else {
            painter.text(rect.center(), Align2::CENTER_CENTER, "No tube parts in this job", FontId::proportional(15.0), th().text_dim);
            return;
        };
        let part = self.tube_parts()[i].clone();
        let dt = f64::from(ui.input(|x| x.stable_dt).clamp(0.0, 0.1));
        let mut moving = false;
        // The run's clock.
        let speed = self.tube.speed;
        if let Some(r) = &mut self.tube.run {
            if r.playing {
                r.t += dt * speed;
                if r.t >= run.total {
                    r.t = run.total;
                    r.playing = false;
                }
                moving = true;
            }
        }
        let now = self.tube.run.map(|r| r.t);
        let state = now.and_then(|t| run.at(&part.section, t));
        let typing = ui.ctx().memory(|m| m.focused().is_some());
        if self.tube.full && !typing && ui.input(|x| x.key_pressed(egui::Key::Escape)) {
            self.tube.full = false;
        }
        let v = &mut self.tube;
        // TU16: the tube turns so the head is straight above the point it
        // cuts; with the run off it turns back square.
        let target = state.map_or(0.0, |a| a.roll);
        let d = wrap180(target - v.cam.roll);
        if d.abs() > 0.05 {
            v.cam.roll = wrap180(v.cam.roll + d * (1.0 - (-dt * 8.0).exp()));
            moving = true;
        } else {
            v.cam.roll = target;
        }
        if let Some((gy, gp)) = v.goal {
            let k = 1.0 - (-dt * 9.0).exp();
            let dy = wrap180(gy - v.cam.yaw);
            v.cam.yaw += dy * k;
            v.cam.pitch += (gp - v.cam.pitch) * k;
            v.zoom = 0.0;
            if dy.abs() < 0.05 && (gp - v.cam.pitch).abs() < 0.05 {
                (v.cam.yaw, v.cam.pitch, v.goal) = (gy, gp, None);
            }
            moving = true;
        }
        // Turn (drag), pan (right or middle drag), zoom (scroll, about the pointer).
        if resp.dragged_by(egui::PointerButton::Primary) {
            let d = resp.drag_delta();
            v.goal = None;
            v.cam.yaw -= f64::from(d.x) * 0.4;
            v.cam.pitch = (v.cam.pitch + f64::from(d.y) * 0.4).clamp(-89.0, 89.9);
        }
        if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
            v.pan += resp.drag_delta();
        }
        if resp.double_clicked() {
            v.zoom = 0.0;
        }
        // A new size (the window, a panel, full view) fits the part again.
        if (rect.size() - v.shown_size).length() > 0.5 || v.run.is_some() != v.shown_run {
            v.shown_size = rect.size();
            v.shown_run = v.run.is_some();
            v.zoom = 0.0;
        }
        let pic = tube::picture(&part, &v.cam);
        // During the run, room for the head above the tube and leaning out
        // past its ends.
        let room = if v.run.is_some() { tube::head_room(&part, &v.cam) } else { [0.0; 3] };
        let (w, h) = ((pic.max[0] - pic.min[0] + room[1] + room[2]).max(1.0) as f32, (pic.max[1] - pic.min[1] + room[0]).max(1.0) as f32);
        // The room the cards leave: the name or the part card above, the
        // play bar below, in full view the inspector on the right.
        let free = Rect::from_min_max(rect.min + Vec2::new(0.0, 56.0), rect.max - Vec2::new(if v.full { 336.0 } else { 0.0 }, 72.0));
        let origin = free.center();
        if v.zoom <= 0.0 {
            v.zoom = ((free.width() - 60.0) / w).min((free.height() - 40.0) / h).max(0.01);
            v.pan = Vec2::ZERO;
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let k = (scroll * 0.0015).exp();
                let z = (v.zoom * k).clamp(0.005, 400.0);
                if let Some(p) = resp.hover_pos() {
                    v.pan = (p - origin) - (p - origin - v.pan) * (z / v.zoom);
                }
                v.zoom = z;
            }
        }
        // Centred on the middle of the axis, which stays put as the tube
        // turns (and on the head's room with it).
        let c = v.cam.project([part.length / 2.0, 0.0, 0.0]);
        let (cx, cy) = ((c[0] + (room[2] - room[1]) / 2.0) as f32, (c[1] + room[0] / 2.0) as f32);
        let (zoom, pan, cam) = (v.zoom, v.pan, v.cam);
        let sp = |q: [f64; 2]| origin + pan + Vec2::new((q[0] as f32 - cx) * zoom, -(q[1] as f32 - cy) * zoom);
        let sel = v.sel_feature;
        let mut mesh = egui::Mesh::default();
        for t in &pic.tris {
            let c = match t.skin {
                // A feature's cut-out opens when the run has cut it.
                Skin::Hole if now.is_some_and(|x| !run.feature_done(t.feature, x)) => continue,
                Skin::Hole if Some(t.feature) == sel => HOLE_PICKED,
                Skin::Hole => HOLE,
                Skin::Inner => shaded(INNER, t.light),
                Skin::End => shaded(END, t.light),
                Skin::Outer => shaded(OUTER, t.light),
            };
            let n = mesh.vertices.len() as u32;
            for q in t.pts {
                mesh.colored_vertex(sp(q), c);
            }
            mesh.add_triangle(n, n + 1, n + 2);
        }
        painter.add(egui::Shape::mesh(mesh));
        // The cut paths: during the run, the cuts made in grey, the one
        // being made faint under its trail, the rest in red; the picked
        // feature's last, so it is drawn over the others.
        let cur = state.map(|a| run.cuts[a.cut].cut);
        let mut runs: Vec<&tube::PathRun> = pic.paths.iter().collect();
        runs.sort_by_key(|r| Some(r.feature) == sel);
        for r in runs {
            let on = Some(r.feature) == sel;
            let (col, wid) = match now {
                _ if on => (th().accent, 3.2),
                None => (CUT, 2.0),
                Some(t) if run.feature_done(r.feature, t) => (DONE, 1.6),
                Some(_) if cur == Some(Cut::Feature(r.feature)) => (with_alpha(CUT, 110), 1.6),
                Some(_) => (CUT, 1.8),
            };
            painter.add(egui::Shape::line(r.pts.iter().map(|&q| sp(q)).collect(), Stroke::new(wid, col)));
        }
        if let Some(a) = state {
            // The trail of the cut being made, as far as the head has gone.
            let frac = match a.doing {
                Doing::Cutting => a.along,
                Doing::Done => 1.0,
                _ => 0.0,
            };
            if frac > 0.0 {
                let trail = tube::path_until(&run.cuts[a.cut].path, frac);
                let mut line: Vec<Pos2> = vec![];
                for w in trail.windows(2) {
                    let n = [w[0].normal[0] + w[1].normal[0], w[0].normal[1] + w[1].normal[1], w[0].normal[2] + w[1].normal[2]];
                    if cam.sees(n) {
                        if line.is_empty() {
                            let q = cam.project(w[0].p);
                            line.push(sp([q[0], q[1]]));
                        }
                        let q = cam.project(w[1].p);
                        line.push(sp([q[0], q[1]]));
                    } else if !line.is_empty() {
                        painter.add(egui::Shape::line(std::mem::take(&mut line), Stroke::new(3.0, GLOW)));
                    }
                }
                if !line.is_empty() {
                    painter.add(egui::Shape::line(line, Stroke::new(3.0, GLOW)));
                }
            }
            // The head over the point it cuts.
            let hp = tube::head_picture(&cam, &part.section, a.head, a.axis, th().dark);
            if matches!(a.doing, Doing::Cutting | Doing::Piercing) {
                let p = sp(hp.point);
                painter.line_segment([sp(hp.tip), p], Stroke::new(2.0, BEAM));
                painter.circle_filled(p, 7.0, with_alpha(BEAM, 80));
                painter.circle_filled(p, 3.0, Color32::from_rgb(255, 236, 170));
            }
            // Filled as one mesh (no seams between a round part's facets),
            // each solid's edges over it.
            let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
            for f in &hp.faces {
                let pts: Vec<Pos2> = f.pts.iter().map(|&q| sp(q)).collect();
                let mut mesh = egui::Mesh::default();
                for &p in &pts {
                    mesh.colored_vertex(p, rgb(f.rgb));
                }
                for k in 1..pts.len().saturating_sub(1) as u32 {
                    mesh.add_triangle(0, k, k + 1);
                }
                painter.add(egui::Shape::mesh(mesh));
                if let Some(e) = f.edge {
                    painter.add(egui::Shape::closed_line(pts, Stroke::new(1.0, rgb(e))));
                }
            }
        }
        for (q, text) in &pic.labels {
            let p = sp(*q);
            let g = painter.layout_no_wrap(text.clone(), FontId::proportional(12.5), Color32::WHITE);
            let r = Rect::from_center_size(p, g.size() + Vec2::new(14.0, 6.0));
            painter.rect_filled(r, CornerRadius::same(8), th().overlay);
            painter.galley(r.min + Vec2::new(7.0, 3.0), g, Color32::WHITE);
        }
        // A click on a cut path picks its feature; on the solid elsewhere, none.
        if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                let hit = pic.paths.iter().flat_map(|r| r.pts.iter().map(move |&q| (r.feature, q))).map(|(k, q)| (k, sp(q).distance(p))).filter(|x| x.1 < 9.0).min_by(|a, b| a.1.total_cmp(&b.1));
                self.tube.sel_feature = hit.map(|x| x.0);
            }
        }
        self.axes(&painter, rect);
        if !self.tube.full {
            let text = format!("{}   {} {}   {} mm", part.name, part.section.shape.name(), part.section.label(), tube::fmt(part.length));
            painter.text(rect.left_top() + Vec2::new(14.0, 12.0), Align2::LEFT_TOP, text, FontId::proportional(13.5), th().text);
        }
        self.view_card(ui, rect);
        self.play_card(ui, rect, run, &part);
        if self.tube.full {
            self.full_cards(ui, rect, run, i);
        }
        if moving {
            ui.ctx().request_repaint();
        }
    }

    /// The named views and Fit.
    fn view_card(&mut self, ui: &mut egui::Ui, rect: Rect) {
        // Top right; in full view left of the floating inspector.
        let right = if self.tube.full { 12.0 + 310.0 + 10.0 } else { 12.0 };
        egui::Area::new(egui::Id::unique("tube_views")).order(egui::Order::Middle).fixed_pos(rect.right_top() + Vec2::new(-right, 12.0)).pivot(Align2::RIGHT_TOP).show(ui.ctx(), |ui| {
            card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let mut go = None;
                    if ui.button("Iso").on_hover_text("From above the left end: Top, Side and the end").clicked() {
                        go = Some(ISO);
                    }
                    if ui.button("Front").on_hover_text("Straight at the Side face").clicked() {
                        go = Some(FRONT);
                    }
                    if ui.button("Top").on_hover_text("From straight above").clicked() {
                        go = Some(TOP);
                    }
                    if ui.button("End").on_hover_text("At the left end").clicked() {
                        go = Some(END_VIEW);
                    }
                    if ui.button("Fit").on_hover_text("Fit the part in the view (or double-click it)").clicked() {
                        self.tube.zoom = 0.0;
                    }
                    if go.is_some() {
                        self.tube.goal = go;
                    }
                });
            });
        });
    }

    /// TUB-16: the cutting run's play bar, bottom middle: to the start, the
    /// cut before, play or pause, the next cut, to the end (every cut made),
    /// stop (the part as made); the speed; where the run is.
    fn play_card(&mut self, ui: &mut egui::Ui, rect: Rect, run: &Run, part: &TubePart) {
        let total = run.total;
        let now = self.tube.run.map(|r| r.t);
        let playing = self.tube.run.is_some_and(|r| r.playing);
        let has = !run.cuts.is_empty();
        egui::Area::new(egui::Id::unique("tube_play")).order(egui::Order::Middle).fixed_pos(Pos2::new(rect.center().x, rect.bottom() - 12.0)).pivot(Align2::CENTER_BOTTOM).show(ui.ctx(), |ui| {
            card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if icon_button(ui, Icon::SkipStart, has).on_hover_text("To the start of the run").clicked() {
                        self.seek_run(0.0);
                    }
                    if icon_button(ui, Icon::StepBack, has).on_hover_text("The cut before").clicked() {
                        let x = now.unwrap_or(0.0);
                        self.seek_run(run.cuts.iter().rev().map(|c| c.pierce).find(|&p| p < x - 0.05).unwrap_or(0.0));
                    }
                    let tip = if playing { "Pause" } else { "Play the cutting run" };
                    if icon_button(ui, if playing { Icon::Pause } else { Icon::Play }, has).on_hover_text(tip).clicked() {
                        match &mut self.tube.run {
                            Some(r) if r.playing => r.playing = false,
                            Some(r) => {
                                if r.t >= total {
                                    r.t = 0.0;
                                }
                                r.playing = true;
                            }
                            None => self.tube.run = Some(RunPlay { t: 0.0, playing: true }),
                        }
                    }
                    if icon_button(ui, Icon::StepFwd, has).on_hover_text("The next cut").clicked() {
                        let x = now.unwrap_or(0.0);
                        self.seek_run(run.cuts.iter().map(|c| c.pierce).find(|&p| p > x + 0.01).unwrap_or(total));
                    }
                    if icon_button(ui, Icon::SkipEnd, has).on_hover_text("To the end: every cut made").clicked() {
                        self.seek_run(total);
                    }
                    if icon_button(ui, Icon::Stop, now.is_some()).on_hover_text("Stop: the part as made").clicked() {
                        self.tube.run = None;
                    }
                    ui.separator();
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if ui.selectable_label(self.tube.speed == 1.0, "1×").on_hover_text("The run at its own speed").clicked() {
                        self.tube.speed = 1.0;
                    }
                    if ui.selectable_label(self.tube.speed == 4.0, "4×").clicked() {
                        self.tube.speed = 4.0;
                    }
                    if ui.selectable_label(self.tube.speed == 10.0, "10×").clicked() {
                        self.tube.speed = 10.0;
                    }
                    ui.separator();
                    // How far in: drag or click to go there.
                    let (r, sr) = ui.allocate_exact_size(Vec2::new(150.0, 22.0), if has { Sense::click_and_drag() } else { Sense::hover() });
                    let p = ui.painter();
                    let track = Rect::from_center_size(r.center(), Vec2::new(r.width(), 4.0));
                    p.rect_filled(track, CornerRadius::same(2), th().pressed);
                    let frac = if total > 0.0 { (now.unwrap_or(0.0) / total).clamp(0.0, 1.0) as f32 } else { 0.0 };
                    p.rect_filled(Rect::from_min_max(track.min, Pos2::new(track.left() + track.width() * frac, track.bottom())), CornerRadius::same(2), th().accent);
                    for c in &run.cuts {
                        let x = track.left() + track.width() * (c.pierce / total.max(1e-9)) as f32;
                        p.line_segment([Pos2::new(x, track.top() - 3.0), Pos2::new(x, track.bottom() + 3.0)], Stroke::new(1.0, th().control_edge));
                    }
                    if now.is_some() {
                        p.circle_filled(Pos2::new(track.left() + track.width() * frac, track.center().y), 5.5, th().accent);
                    }
                    if sr.dragged() || sr.clicked() {
                        if let Some(q) = sr.interact_pointer_pos() {
                            self.seek_run(f64::from(((q.x - track.left()) / track.width()).clamp(0.0, 1.0)) * total);
                        }
                    }
                    let what = match now.and_then(|x| run.at(&part.section, x)) {
                        Some(a) => match a.doing {
                            Doing::Done => "Every cut made".to_string(),
                            Doing::Moving => format!("To {}", run.cuts[a.cut].cut.name(part)),
                            _ => run.cuts[a.cut].cut.name(part),
                        },
                        None => format!("{} cuts", run.cuts.len()),
                    };
                    ui.add_space(4.0);
                    // A fixed width, so the bar doesn't move as the text changes.
                    let text = RichText::new(format!("{what}   {:.1} / {:.1} s", now.unwrap_or(0.0), total)).color(th().text);
                    ui.allocate_ui_with_layout(Vec2::new(270.0, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(270.0);
                        ui.add(egui::Label::new(text).truncate());
                    });
                });
            });
        });
    }

    /// Full view's cards: the part (and the one before and after it) with
    /// Panels to go back, top left; the inspector, on the right.
    fn full_cards(&mut self, ui: &mut egui::Ui, rect: Rect, run: &Run, i: usize) {
        let n = self.tube_parts().len();
        let p = self.tube_parts()[i].clone();
        egui::Area::new(egui::Id::unique("tube_full_part")).order(egui::Order::Middle).fixed_pos(rect.left_top() + Vec2::new(12.0, 12.0)).show(ui.ctx(), |ui| {
            card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    if icon_button(ui, Icon::Prev, i > 0).on_hover_text("The tube part before").clicked() {
                        self.pick_tube(i - 1);
                    }
                    ui.label(RichText::new(&p.name).strong().color(th().text_strong));
                    ui.label(RichText::new(format!("{} {} · {} mm", p.section.shape.name(), p.section.label(), tube::fmt(p.length))).color(th().text_dim));
                    if icon_button(ui, Icon::Next, i + 1 < n).on_hover_text("The next tube part").clicked() {
                        self.pick_tube(i + 1);
                    }
                    ui.separator();
                    if ui.button("Panels").on_hover_text("Show the side panels again (Esc)").clicked() {
                        self.tube.full = false;
                    }
                });
            });
        });
        let h = (rect.height() - 110.0).max(160.0);
        egui::Area::new(egui::Id::unique("tube_full_inspector")).order(egui::Order::Middle).fixed_pos(rect.right_top() + Vec2::new(-12.0, 12.0)).pivot(Align2::RIGHT_TOP).show(ui.ctx(), |ui| {
            card().inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.set_width(290.0);
                egui::ScrollArea::vertical().max_height(h).auto_shrink([false, true]).show(ui, |ui| self.tube_inspector(ui, run));
            });
        });
    }

    /// The part's X (along the bar), Y and Z, bottom left above the play
    /// bar, as the view and the tube turn.
    fn axes(&self, painter: &egui::Painter, rect: Rect) {
        let o = Pos2::new(rect.left() + 46.0, rect.bottom() - 110.0);
        for (dir, name, col) in [([1.0, 0.0, 0.0], "X", Color32::from_rgb(239, 68, 68)), ([0.0, 1.0, 0.0], "Y", Color32::from_rgb(34, 197, 94)), ([0.0, 0.0, 1.0], "Z", Color32::from_rgb(59, 130, 246))] {
            let q = self.tube.cam.project(dir);
            let e = o + Vec2::new(q[0] as f32, -q[1] as f32) * 28.0;
            painter.line_segment([o, e], Stroke::new(2.0, col));
            painter.text(e + (e - o).normalized() * 9.0, Align2::CENTER_CENTER, name, FontId::proportional(11.5), col);
        }
    }

    /// The status bar on Part 3D: the job's tube parts, the one shown, the run.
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
    /// picks a feature, `--tube-run=S` puts the cutting run S seconds in,
    /// `--tube-full` opens full view, `--tube-screen=jobs` the Jobs tab
    /// instead.
    pub fn demo_tubes(&mut self) {
        let square = Section::new(Shape::Square, 50.0, None, 3.0, None).expect("a 50 × 50 × 3 tube");
        let mut a = TubePart::new("DEMO-TUBE-1", self.spec.material, "", square, 600.0, 4).expect("a part");
        let hole = |along: f64, d: f64, on: On| Feature { kind: Kind::Hole { diameter: d }, on, along, across: 0.0 };
        for f in [
            hole(120.0, 12.0, On::Face(Face::Top)),
            Feature { kind: Kind::Rectangle { width: 40.0, height: 24.0, corner: 4.0 }, on: On::Face(Face::Top), along: 300.0, across: 0.0 },
            hole(480.0, 12.0, On::Face(Face::Top)),
            Feature { kind: Kind::Slot { length: 60.0, width: 14.0, angle: 0.0 }, on: On::Face(Face::Side), along: 300.0, across: 0.0 },
            hole(300.0, 16.0, On::Face(Face::OtherSide)),
        ] {
            a.add_feature(f).expect("a feature");
        }
        // A mitre at the right end, cut with the head tilted (TU19).
        a.set_end(true, tube::EndCut { side: 30.0, ..Default::default() }).expect("a mitre");
        let round = Section::new(Shape::Round, 48.3, None, 3.0, None).expect("a 48.3 × 3 tube");
        let mut b = TubePart::new("DEMO-TUBE-2", self.spec.material, "", round, 400.0, 2).expect("a part");
        for f in [hole(80.0, 16.0, On::Around(0.0)), Feature { kind: Kind::Slot { length: 40.0, width: 12.0, angle: 90.0 }, on: On::Around(60.0), along: 220.0, across: 0.0 }, hole(330.0, 10.0, On::Around(90.0))] {
            b.add_feature(f).expect("a feature");
        }
        // Both ends bevelled for a weld (TU20).
        for right in [false, true] {
            b.set_end(right, tube::EndCut { bevel: 30.0, ..Default::default() }).expect("a bevel");
        }
        let rect = Section::new(Shape::Rectangular, 80.0, Some(40.0), 3.0, Some(5.0)).expect("an 80 × 40 × 3 tube");
        let mut c = TubePart::new("DEMO-TUBE-3", self.spec.material, "", rect, 500.0, 1).expect("a part");
        for f in [
            hole(60.0, 30.0, On::Face(Face::Side)),
            Feature { kind: Kind::Rectangle { width: 30.0, height: 30.0, corner: 0.0 }, on: On::Face(Face::Side), along: 75.0, across: 0.0 },
            Feature { kind: Kind::Slot { length: 60.0, width: 12.0, angle: 30.0 }, on: On::Face(Face::Top), along: 300.0, across: 10.0 },
            Feature { kind: Kind::Hole { diameter: 14.0 }, on: On::Face(Face::Top), along: 420.0, across: -15.0 },
        ] {
            c.add_feature(f).expect("a feature");
        }
        if let Some(j) = self.jobs.get_mut(self.cur_job) {
            j.tube_parts = vec![a, b, c];
        }
        let arg = |k: &str| std::env::args().find_map(|a| a.strip_prefix(k).and_then(|v| v.parse::<f64>().ok()));
        self.tube.sel = Some((arg("--tube-part=").unwrap_or(1.0) as usize).saturating_sub(1));
        self.tube.sel_feature = arg("--tube-feature=").map(|k| (k as usize).saturating_sub(1));
        self.tube.run = arg("--tube-run=").map(|t| RunPlay { t, playing: false });
        if let (Some(r), Some(i)) = (self.tube.run, self.shown_tube()) {
            // The tube already turned for the picture.
            if let Some(a) = tube::run(&self.tube_parts()[i]).at(&self.tube_parts()[i].section, r.t) {
                self.tube.cam.roll = a.roll;
            }
        }
        self.tube.full = std::env::args().any(|a| a == "--tube-full");
        self.tube.zoom = 0.0;
        self.workspace = crate::Workspace::Tube;
        self.screen = if std::env::args().any(|a| a == "--tube-screen=jobs") { crate::Screen::Jobs } else { crate::Screen::Part3D };
        self.tab = crate::Tab::Home;
    }

    /// The Part 3D tab's ribbon: the job, features, the cut order, the view.
    pub fn ribbon_tube(&mut self, ui: &mut egui::Ui) {
        use crate::ui_parts::{ribbon_group, ribbon_small};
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
        let part = self.shown_tube();
        let feat = self.picked_feature();
        let n = part.map_or(0, |i| self.tube_parts()[i].features.len());
        ribbon_group(ui, "Feature", |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add_space(1.0);
                    if ribbon_small(ui, Icon::AddPart, "Hole", false, part.is_some()).on_hover_text("Put a round hole on the part").clicked() {
                        self.open_add("hole");
                    }
                    if ribbon_small(ui, Icon::AddPart, "Slot", false, part.is_some()).on_hover_text("Put a slot on the part").clicked() {
                        self.open_add("slot");
                    }
                    if ribbon_small(ui, Icon::AddPart, "Rectangle", false, part.is_some()).on_hover_text("Put a rectangle with corner radii on the part").clicked() {
                        self.open_add("rectangle");
                    }
                });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add_space(1.0);
                    if ribbon_small(ui, Icon::Remove, "Remove feature", false, feat.is_some()).on_hover_text("Take the picked feature off the part").clicked() {
                        if let Some((i, k)) = feat {
                            self.remove_tube_feature(i, k);
                        }
                    }
                });
            });
        });
        ribbon_group(ui, "Cut order", |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(1.0);
                if ribbon_small(ui, Icon::Prev, "Cut earlier", false, feat.is_some_and(|f| f.1 > 0)).on_hover_text("Cut the picked feature before the one above it").clicked() {
                    if let Some((i, k)) = feat {
                        self.move_tube_feature(i, k, k - 1);
                    }
                }
                if ribbon_small(ui, Icon::Next, "Cut later", false, feat.is_some_and(|f| f.1 + 1 < n)).on_hover_text("Cut the picked feature after the one below it").clicked() {
                    if let Some((i, k)) = feat {
                        self.move_tube_feature(i, k, k + 1);
                    }
                }
            });
        });
        ribbon_group(ui, "Tube view", |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(1.0);
                if ribbon_small(ui, Icon::Panels, "Full view", self.tube.full, true).on_hover_text("The solid alone, the part and the inspector floating over it (Esc goes back)").clicked() {
                    self.tube.full = !self.tube.full;
                }
                if ribbon_small(ui, Icon::Contours, "Unrolled", self.tube.strip, true).on_hover_text("The faces laid out flat under the solid").clicked() {
                    self.tube.strip = !self.tube.strip;
                }
            });
        });
    }
}
