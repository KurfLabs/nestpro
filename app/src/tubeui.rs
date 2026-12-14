//! Tube cutting's Part 3D tab, the workbench (TUB-4, TUB-5, TUB-6, TUB-16,
//! APP-37): the job's tube parts with each one's cuts in order on the left;
//! the part as a solid in the middle (turn: drag, zoom: wheel, pan: right
//! or middle drag) with the cutting run's play bar, and its faces laid out
//! flat under it; the part, the picked feature and the checks on the right.
//! Full view hides the side panels and floats the part and the inspector
//! over the solid. Every change goes through `engine::tube`, the same as the
//! agents' `tube-…` operations.

use crate::engine::tube::{self, Camera, Cut, Doing, Face, Feature, Kind, On, Run, Section, Shape, Skin, TubePart};
use crate::theme::{icon_button, paint_gradient, th};
use crate::design::{self, Tone};
use crate::ui_parts::{with_alpha, Icon};
use crate::widgets::{grid_row, pick_list, value_row as field};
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
    /// Each kind's sizes, kept while another kind is picked.
    pub hole: Kind,
    pub slot: Kind,
    pub rect: Kind,
}

impl Default for NewFeature {
    fn default() -> NewFeature {
        NewFeature { kind: "hole", face: Face::Top, around: 0.0, along: 100.0, across: 0.0, hole: Kind::Hole { diameter: 10.0 }, slot: Kind::Slot { length: 30.0, width: 10.0, angle: 0.0 }, rect: Kind::Rectangle { width: 40.0, height: 20.0, corner: 0.0 } }
    }
}

impl NewFeature {
    /// The sizes of the kind picked.
    fn picked(&mut self) -> &mut Kind {
        match self.kind {
            "slot" => &mut self.slot,
            "rectangle" => &mut self.rect,
            _ => &mut self.hole,
        }
    }

    /// The feature the form describes, as `tube-feature` builds it.
    fn feature(&mut self, shape: Shape) -> Feature {
        let kind = self.picked().clone();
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

/// UX10: keep a usable solid at high display scales. Only the side panel
/// switches pages. The current part, camera and playback belong to the view.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TubePanel {
    Parts,
    Details,
    Unrolled,
}

fn compact_panels(ctx: &egui::Context) -> bool {
    let view = ctx.content_rect();
    // Two inspectors, a usable view and four full unrolled faces must
    // fit at once. On a laptop share the side column among the three.
    view.width() < 1024.0 || view.height() < 650.0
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
    pub(crate) panel: TubePanel,
    /// The cutting run, while one is on the screen (None: the part as made).
    pub run: Option<RunPlay>,
    /// How fast the run plays: 1, 4 or 10 × its own time.
    pub speed: f64,
    /// A view being turned to: (yaw, pitch).
    goal: Option<(f64, f64)>,
    /// Open the Add feature form at the next frame.
    pub adding: bool,
    /// Show the creation form above the cut list (also opened from Jobs and Bars).
    pub adding_part: bool,
    /// TU24: checking a design compares pairs of features. Keep the
    /// results while the rows are unchanged, including across repaints.
    pub job_checks: Vec<(TubePart, Vec<tube::Problem>)>,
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
            panel: TubePanel::Parts,
            run: None,
            speed: 1.0,
            goal: None,
            adding: false,
            adding_part: false,
            job_checks: Vec::new(),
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

/// A feature's sizes, a row each; `track` sees each field's response.
fn kind_fields(ui: &mut egui::Ui, kind: &mut Kind, keep_angle: bool, mut track: impl FnMut(egui::Response)) {
    match kind {
        Kind::Hole { diameter } => track(field(ui, "Diameter", |ui| ui.add(size(diameter)))),
        Kind::Slot { length, width, angle } => {
            track(field(ui, "Length", |ui| ui.add(size(length))));
            track(field(ui, "Width", |ui| ui.add(size(width))));
            // An agent's angle past a turn is kept as given until edited
            // (`keep_angle`: the picked feature's fields).
            track(field(ui, "Angle", |ui| ui.add(egui::DragValue::new(angle).speed(1.0).range(-360.0..=360.0).clamp_existing_to_range(!keep_angle).max_decimals(2).suffix("°"))));
        }
        Kind::Rectangle { width, height, corner } => {
            track(field(ui, "Width", |ui| ui.add(size(width))));
            track(field(ui, "Height", |ui| ui.add(size(height))));
            track(field(ui, "Corner radius", |ui| ui.add(size(corner))));
        }
    }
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
        odd ^= (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x);
    }
    odd
}

/// Screen-space distance to the visible cut, including the middle of a
/// straight edge. Projected edges can shrink to a point in the end view.
fn path_distance(p: Pos2, points: &[Pos2]) -> f32 {
    let mut best = points.first().map_or(f32::INFINITY, |q| q.distance_sq(p));
    for edge in points.windows(2) {
        let d = edge[1] - edge[0];
        let t = ((p - edge[0]).dot(d) / d.length_sq().max(f32::EPSILON)).clamp(0.0, 1.0);
        best = best.min((edge[0] + d * t).distance_sq(p));
    }
    best.sqrt()
}

/// A number that would mask the cut goes alongside it. On a crowded
/// face leave the geometry intact and show the number on hover.
fn number_box(bounds: Rect, row: Rect, size: Vec2, occupied: &[Rect]) -> Option<Rect> {
    if bounds.width() >= size.x + 3.0 && bounds.height() >= size.y + 3.0 {
        return Some(Rect::from_center_size(bounds.center(), size));
    }
    let delta = (bounds.width() + size.x) * 0.5 + 3.0;
    // A round tube has one tall band. Keep an offset number at the cut's
    // angular position, including near the seam at 0° and 360°.
    let room = ((row.height() - size.y) * 0.5).max(0.0);
    let y = bounds.center().y.clamp(row.center().y - room, row.center().y + room);
    [delta, -delta].into_iter().map(|dx| {
        Rect::from_center_size(Pos2::new(bounds.center().x + dx, y), size)
    }).find(|r| row.left() <= r.left() && r.right() <= row.right() && !occupied.iter().any(|occ| r.expand(1.0).intersects(*occ)))
}

fn feature_tip(response: egui::Response, feature: usize, part: &TubePart) {
    if let Some(f) = part.features.get(feature) {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("Feature {}  ·  {} mm\nClick to edit in the panel", feature + 1, row_text(f)));
    }
}

/// A floating card over the solid.
fn card() -> egui::Frame {
    design::surface()
        .inner_margin(egui::Margin::symmetric(8, 6))
        .shadow(egui::Shadow { offset: [0, 3], blur: 14, spread: 0, color: Color32::from_black_alpha(50) })
}

// Reserve space for the timeline below the transport controls on a narrow canvas.
const STACK_PLAY_BELOW: f32 = 710.0;
const MIN_VIEW_WIDTH: f32 = 340.0;

/// UX10: the model, camera presets, timeline and optional inspector
/// have separate places even at 130% on a short screen.
fn model_area(rect: Rect, full: bool) -> Rect {
    let right = if full && rect.width() >= 910.0 { 336.0 } else { 0.0 };
    let bottom = if rect.width() < STACK_PLAY_BELOW { 86.0 } else { 64.0 };
    Rect::from_min_max(rect.min + Vec2::new(0.0, 56.0), rect.max - Vec2::new(right, bottom))
}

fn model_zoom(area: Rect, w: f32, h: f32) -> f32 {
    let padding = (area.height() * 0.14).clamp(10.0, 40.0);
    ((area.width() - 60.0) / w).min((area.height() - padding) / h).max(0.01)
}

/// UX10: two short lines keep quantity attached to the part even in a
/// narrow tree. Show the complete reference and section on hover.
fn tube_row(ui: &mut egui::Ui, p: &TubePart, selected: bool) -> egui::Response {
    let subtitle = format!("{}  ·  {} mm", p.section.label(), tube::fmt(p.length));
    design::record(ui, &p.name, &subtitle, &format!("× {}", p.qty), Some(crate::controls::Mark::Tube), selected)
}

/// Compare both angles. Dragging away from a preset clears the selection.
fn preset(ui: &mut egui::Ui, label: &str, cam: &Camera, direction: (f64, f64)) -> egui::Response {
    let on = wrap180(cam.yaw - direction.0).abs() < 0.1 && (cam.pitch - direction.1).abs() < 0.1;
    ui.selectable_label(on, label)
}

/// Same solid in Jobs and Part 3D. During playback the holes open in cut order.
fn paint_solid(painter: &egui::Painter, pic: &tube::Picture, sp: impl Fn([f64; 2]) -> Pos2, sel: Option<usize>, open: impl Fn(usize) -> bool) {
    let mut mesh = egui::Mesh::default();
    for t in &pic.tris {
        let c = match t.skin {
            // A feature's cut-out opens when the run has cut it.
            Skin::Hole if !open(t.feature) => continue,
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
}

pub(crate) fn job_preview(ui: &mut egui::Ui, part: &TubePart) {
    let (r, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    let painter = ui.painter_at(r);
    let pic = tube::picture(part, &Camera::default());
    let mid = [(pic.min[0] + pic.max[0]) * 0.5, (pic.min[1] + pic.max[1]) * 0.5];
    let scale = ((r.width() - 48.0) / (pic.max[0] - pic.min[0]).max(1.0) as f32)
        .min((r.height() - 32.0) / (pic.max[1] - pic.min[1]).max(1.0) as f32).max(0.01);
    let sp = |q: [f64; 2]| r.center() + Vec2::new((q[0] - mid[0]) as f32, (mid[1] - q[1]) as f32) * scale;
    paint_solid(&painter, &pic, sp, None, |_| true);
    for path in &pic.paths {
        painter.add(egui::Shape::line(path.pts.iter().copied().map(sp).collect(), Stroke::new(1.5, CUT)));
    }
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
        self.recheck_bars();
        Ok(out)
    }

    /// The same without an undo step: the step was taken when the change
    /// (a drag, a typed value) began.
    fn change_tubes_quiet<T>(&mut self, f: impl FnOnce(&mut Vec<TubePart>) -> Result<T, String>) -> Result<T, String> {
        let Some(j) = self.jobs.get_mut(self.cur_job) else { return Err("Open a job first.".into()) };
        let mut list = j.tube_parts.clone();
        let out = f(&mut list)?;
        j.tube_parts = list;
        self.recheck_bars();
        Ok(out)
    }

    /// Show tube part `i`: its run off, fitted in the view.
    pub(crate) fn pick_tube(&mut self, i: usize) {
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
    pub(crate) fn open_add(&mut self, kind: &'static str) {
        self.tube.panel = TubePanel::Details;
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
        let compact = compact_panels(ui.ctx());
        let empty = self.tube_parts().is_empty();
        let mut find = None;
        if !self.tube.full {
            let frame = egui::Frame::new().fill(th().pane_header).inner_margin(egui::Margin::same(8)).stroke(Stroke::new(1.0, th().border));
            if compact || empty {
                let max_tree = (ui.available_width() - MIN_VIEW_WIDTH).max(280.0);
                egui::Panel::left("tube_tools").resizable(true).default_size(310.0).size_range(280.0..=max_tree).frame(frame).show(ui, |ui| {
                    if empty {
                        self.tube.panel = TubePanel::Parts;
                    } else {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().button_padding.x = 8.0;
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let panel = &mut self.tube.panel;
                            if design::tab(ui, "Parts", *panel == TubePanel::Parts).on_hover_text("Tube parts and cut order").clicked() {
                                *panel = TubePanel::Parts;
                            }
                            if design::tab(ui, "Details", *panel == TubePanel::Details).on_hover_text("Edit features, end cuts and review checks").clicked() {
                                *panel = TubePanel::Details;
                            }
                            if design::tab(ui, "Unrolled", *panel == TubePanel::Unrolled).on_hover_text("Pick a cut on the flat faces").clicked() {
                                *panel = TubePanel::Unrolled;
                            }
                            find = self.tube_finder(ui);
                        });
                        ui.separator();
                    }
                    match self.tube.panel {
                        TubePanel::Parts => self.tube_tree_panel(ui, &run, &mut find),
                        TubePanel::Details => self.tube_detail_panel(ui, &run),
                        TubePanel::Unrolled => self.tube_strip(ui, &run),
                    }
                });
            } else {
                let max_tree = (ui.available_width() - MIN_VIEW_WIDTH - 282.0).max(220.0);
                let tree_w = (ui.available_width() * 0.245).clamp(220.0, 274.0);
                egui::Panel::left("tube_parts").resizable(true).default_size(tree_w).size_range(220.0..=max_tree).frame(frame)
                    .show(ui, |ui| self.tube_tree_panel(ui, &run, &mut find));
                let max_inspector = (ui.available_width() - MIN_VIEW_WIDTH).max(260.0);
                egui::Panel::right("tube_inspector").resizable(true).default_size(326.0).size_range(260.0..=max_inspector).frame(frame)
                    .show(ui, |ui| self.tube_detail_panel(ui, &run));
                if self.tube.strip && !self.tube_parts().is_empty() {
                    egui::Panel::bottom("tube_strip")
                        .resizable(true)
                        .default_size(200.0)
                        .size_range(110.0..=(ui.available_height() - 310.0).max(110.0))
                        .frame(egui::Frame::new().fill(th().panel).inner_margin(egui::Margin::symmetric(10, 6)).stroke(Stroke::new(1.0, th().border)))
                        .show(ui, |ui| self.tube_strip(ui, &run));
                }
            }
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(th().panel)).show(ui, |ui| self.tube_view(ui, &run));
        // Finish this frame with the run belonging to the displayed part.
        if let Some(i) = find.filter(|&i| i < self.tube_parts().len()) {
            if self.shown_tube() != Some(i) { self.pick_tube(i); }
            self.tube.panel = TubePanel::Parts;
            self.tube.adding_part = false;
        }
    }

    pub(crate) fn tube_finder(&self, ui: &mut egui::Ui) -> Option<usize> {
        let parts = self.tube_parts();
        if parts.len() < 2 { return None; }
        let rows = parts.iter().enumerate().map(|(i, p)| (i, p.name.as_str()));
        design::reference_menu(ui, "Find tube by reference", self.shown_tube(), rows, |i| {
            let p = &parts[i];
            (format!("{}  ·  {} mm", p.section.label(), tube::fmt(p.length)), format!("× {}", p.qty))
        })
    }

    fn tube_tree_panel(&mut self, ui: &mut egui::Ui, run: &Run, find: &mut Option<usize>) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(design::heading(ui, "Tube parts", 15.0));
            design::badge(ui, Tone::Neutral, &self.tube_parts().len().to_string());
            if !self.tube_parts().is_empty() {
                let new = &mut self.tube.adding_part;
                if design::tab(ui, "+ New", *new).on_hover_text("Show or hide the new tube part form").clicked() {
                    *new = !*new;
                }
                if !compact_panels(ui.ctx()) { *find = self.tube_finder(ui); }
            }
        });
        let creating = self.tube.adding_part || self.tube_parts().is_empty();
        let out = egui::ScrollArea::vertical().id_salt(("tube_tree_body", creating)).auto_shrink([false, false]).show(ui, |ui| {
            if creating {
                let before = self.tube_parts().len();
                design::inset(ui, "New tube part", |ui| self.new_tube_form(ui));
                if before != self.tube_parts().len() { return; } // The new part has its own run next frame.
            }
            self.tube_tree(ui, run);
        });
        crate::ui_parts::fade_if_more(ui, &out);
    }

    fn tube_detail_panel(&mut self, ui: &mut egui::Ui, run: &Run) {
        // Reuse the same editor and scroll state when a resize moves it
        // between the right column and the Details tab.
        let scope = egui::Id::unique(("tube_inspector_body", self.shown_tube()));
        ui.scope_builder(egui::UiBuilder::new().scope_id(scope), |ui| {
            let out = egui::ScrollArea::vertical().id_salt("details")
                .auto_shrink([false, false]).show(ui, |ui| self.tube_inspector(ui, run));
            crate::ui_parts::fade_if_more(ui, &out);
        });
    }

    /// The job's tube parts; under the one shown, its cuts in the order
    /// they are made (TU13, TU14), ticked off as the run makes them.
    fn tube_tree(&mut self, ui: &mut egui::Ui, run: &Run) {
        ui.spacing_mut().item_spacing.y = 4.0;
        let parts: Vec<TubePart> = self.tube_parts().to_vec();
        let now = self.tube.run.map(|r| r.t);
        let selection = (self.tube.sel, self.tube.sel_feature);
        let playing = selection.0.and_then(|i| parts.get(i)).and_then(|p| now.and_then(|t| run.at(&p.section, t)));
        let active_cut = playing.map(|a| a.cut);
        let reveal = !self.tube.adding_part && design::reveal_selection(ui, (self.cur_job, selection, active_cut));
        for (i, p) in parts.iter().enumerate() {
            let on = selection.0 == Some(i);
            let row = tube_row(ui, p, on);
            if reveal && on && selection.1.is_none() && active_cut.is_none() { design::reveal_row(ui, &row); }
            if row.clicked() && !on {
                self.pick_tube(i);
                self.tube.adding_part = false;
                return; // The run still belongs to the previous part.
            }
            if !on {
                continue;
            }
            let problems = tube::problems(p);
            ui.indent(("tube_cuts", i), |ui| {
                ui.label(design::caption(ui, "Cut sequence"));
                for (n, c) in run.cuts.iter().enumerate() {
                    let mark = match (now, active_cut) {
                        (Some(t), _) if c.end <= t => "✔ ",
                        (_, Some(k)) if k == n => "▶ ",
                        _ => "",
                    };
                    let (text, picked, warn) = match c.cut {
                        Cut::Feature(k) => (format!("{mark}{}  {}", k + 1, row_text(&p.features[k])), self.tube.sel_feature == Some(k), problems.iter().any(|x| x.feature == k)),
                        cut => (format!("{mark}{}", cut.name(p)), false, false),
                    };
                    // Keep the blue feature being edited distinct from the
                    // moving head. The active cut has its own mark and tint.
                    let current = active_cut == Some(n);
                    let col = if warn { th().warn_fg } else if current { th().ok_fg } else if picked { th().accent_fg } else { th().text };
                    let title = if picked || current { design::heading(ui, text, 13.0) } else { RichText::new(text).size(13.0) };
                    let end = !matches!(c.cut, Cut::Feature(_));
                    let tip = if end || now.is_some() { "Go to this cut in the run" } else if warn { "Select to review this feature" } else { "Select a feature to edit it" };
                    let response = if current {
                        ui.scope(|ui| {
                            let selection = &mut ui.visuals_mut().selection;
                            selection.bg_fill = if warn { th().warn_bg } else { th().ok_bg };
                            selection.stroke.color = col;
                            ui.selectable_label(true, title.color(col))
                        }).inner
                    } else {
                        ui.selectable_label(picked, title.color(col))
                    }.on_hover_text(tip);
                    if reveal && (current || (active_cut.is_none() && picked)) { design::reveal_row(ui, &response); }
                    if response.clicked() {
                        if let Cut::Feature(k) = c.cut {
                            self.tube.sel_feature = if picked && now.is_none() { None } else { Some(k) };
                            if now.is_none() && !picked { self.tube.panel = TubePanel::Details; }
                        }
                        if end || self.tube.run.is_some() {
                            self.seek_run(c.pierce);
                        }
                    }
                }
            });
        }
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
        let problems = tube::problems(&p);
        let picked = self.picked_feature().map(|(_, k)| k);
        let scroll_key = ui.scope_id().with("focus_feature");
        let changed = ui.data_mut(|d| {
            let old = d.get_temp::<Option<usize>>(scroll_key).flatten();
            d.insert_temp(scroll_key, picked);
            old != picked
        });
        if changed && !self.tube.adding { ui.scroll_to_cursor(Some(egui::Align::TOP)); }
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Label::new(design::heading(ui, &p.name, 15.0)).wrap());
            if problems.is_empty() {
                design::badge(ui, Tone::Good, "Checks passed");
            } else {
                design::badge(ui, Tone::Warning, &format!("{} to review", problems.len()));
            }
        });
        // Keep what the programmer picked in view, even on a short display.
        if let Some(k) = picked {
            let title = format!("Feature {} · {}", k + 1, p.features[k].kind.label());
            let (mut to, mut remove) = (None, false);
            design::inset(ui, &title, |ui| {
                self.feature_fields(ui, i, k, &p);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().button_padding.x = 6.0;
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.add_enabled_ui(k > 0, |ui| {
                        if ui.button("Cut earlier").on_hover_text("Cut this feature before the one above it")
                            .on_disabled_hover_text("Already the first feature").clicked() { to = Some(k - 1); }
                    });
                    ui.add_enabled_ui(k + 1 < p.features.len(), |ui| {
                        if ui.button("Cut later").on_hover_text("Cut this feature after the one below it")
                            .on_disabled_hover_text("Already the last feature").clicked() { to = Some(k + 1); }
                    });
                    remove |= design::danger(ui, "Remove").on_hover_text("Remove this feature from the tube").clicked();
                });
                for x in problems.iter().filter(|x| x.feature == k) {
                    design::message(ui, Tone::Warning, &x.text);
                }
            });
            if let Some(to) = to { self.move_tube_feature(i, k, to); }
            if remove { self.remove_tube_feature(i, k); }
        }
        let add = std::mem::take(&mut self.tube.adding);
        let form = design::inset(ui, "", |ui| {
            egui::CollapsingHeader::new(design::heading(ui, "Add feature", 14.0))
                .id_salt(("tube_feat", i)).default_open(p.features.is_empty()).open(add.then_some(true))
                .show(ui, |ui| self.new_feature_form(ui, i, p.section.shape))
        });
        if add { form.header_response.scroll_to_me(Some(egui::Align::Min)); }
        for x in problems.iter().filter(|x| Some(x.feature) != picked) {
            design::message(ui, Tone::Warning, &x.text);
        }
        design::inset(ui, "End cuts", |ui| {
            design::overflow(ui, "tube_end_controls", |ui| self.end_fields(ui, i, &p));
        });
        design::inset(ui, "Part details", |ui| {
            let width = (ui.available_width() - 95.0).max(85.0);
            egui::Grid::new("tube_facts").num_columns(2).spacing([12.0, 4.0]).max_col_width(width).show(ui, |ui| {
                let mut row = |k: &str, v: String| grid_row(ui, design::secondary(k), |ui| ui.add(egui::Label::new(v).wrap()));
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
            ui.add_space(3.0);
            if design::danger(ui, "Remove tube part").on_hover_text("Remove this design and all its features from the job").clicked() {
                self.remove_tube_part(i);
            }
        });
    }

    /// Both ends of the tube, in degrees (TU19, TU20).
    fn end_fields(&mut self, ui: &mut egui::Ui, i: usize, p: &TubePart) {
        ui.spacing_mut().button_padding.x = 5.0;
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
                for (angle, v, lo, hi) in [("top mitre", &mut e.top, -m, m), ("side mitre", &mut e.side, -m, m), ("bevel", &mut e.bevel, 0.0, tube::BEVEL_MAX)] {
                    let r = ui.add(egui::DragValue::new(v).speed(0.5).range(lo..=hi).max_decimals(2).suffix("°"))
                        .accessible_name(format!("{name} {angle}"));
                    busy |= r.dragged() || r.has_focus();
                }
                ui.end_row();
            }
        });
        self.live_edit(ui, i, p, Form::Ends, ends != p.ends, busy, |p| p.set_ends(ends));
    }

    /// The picked feature's place and sizes; a change is made at once
    /// (`tube-feature-change`, TU17), one undo step for each drag or typing.
    fn feature_fields(&mut self, ui: &mut egui::Ui, i: usize, k: usize, p: &TubePart) {
        let mut f = p.features[k].clone();
        let mut busy = false;
        let pick_width = (ui.available_width() - 95.0).clamp(84.0, 150.0);
        egui::Grid::new(("tube_edit", k)).num_columns(2).spacing([10.0, 5.0]).show(ui, |ui| {
            let mut track = |r: egui::Response| busy |= r.dragged() || r.has_focus();
            match &mut f.on {
                On::Around(a) => track(field(ui, "Around", |ui| ui.add(egui::DragValue::new(a).speed(1.0).range(0.0..=359.99).max_decimals(2).suffix("°")))),
                On::Face(face) => grid_row(ui, "Face", |ui| {
                    pick_list(ui, ("tube_edit_face", k), Some(pick_width), face.name(), face, Face::ALL, |g| g.name());
                }),
            }
            track(field(ui, "Along", |ui| ui.add(place(&mut f.along))));
            if matches!(f.on, On::Face(_)) {
                track(field(ui, "Across", |ui| ui.add(place(&mut f.across))));
            }
            kind_fields(ui, &mut f.kind, true, track);
        });
        self.live_edit(ui, i, p, Form::Edit, f != p.features[k], busy, |p| p.change_feature(k, f.clone()));
    }

    /// A change of a part's fields (`form`, Edit or Ends), made at once:
    /// tried on a copy first, then one undo step for each drag or typing
    /// (`busy` while it goes on); a refused change leaves no undo step and
    /// is shown under the fields.
    #[allow(clippy::too_many_arguments)]
    fn live_edit(&mut self, ui: &mut egui::Ui, i: usize, p: &TubePart, form: Form, changed: bool, busy: bool, apply: impl Fn(&mut TubePart) -> Result<(), String>) {
        let editing: fn(&mut TubeView) -> &mut bool = if form == Form::Ends { |v| &mut v.editing_ends } else { |v| &mut v.editing };
        if changed {
            let res = apply(&mut p.clone()).and_then(|()| {
                if !*editing(&mut self.tube) {
                    self.checkpoint();
                    *editing(&mut self.tube) = true;
                }
                self.change_tubes_quiet(|list| apply(list.get_mut(i).ok_or_else(String::new)?))
            });
            match res {
                Ok(()) => {
                    if self.tube.said.as_ref().is_some_and(|(f, _)| *f == form) {
                        self.tube.said = None;
                    }
                }
                Err(e) => self.tube.said = Some((form, e)),
            }
        }
        if !busy {
            *editing(&mut self.tube) = false;
        }
        self.said_line(ui, form);
    }

    /// The last refusal of `form`, under it.
    fn said_line(&self, ui: &mut egui::Ui, form: Form) {
        if let Some((_, e)) = self.tube.said.as_ref().filter(|(f, _)| *f == form) {
            design::message(ui, Tone::Warning, e);
        }
    }

    fn new_tube_form(&mut self, ui: &mut egui::Ui) {
        let next = tube::next_name(self.tube_parts());
        let mut material = self.tube.new.material.unwrap_or(self.spec.material);
        let f = &mut self.tube.new;
        let mm = size;
        let pick_width = (ui.available_width() - 95.0).clamp(84.0, 150.0);
        egui::Grid::new("tube_new_grid").num_columns(2).spacing([10.0, 5.0]).show(ui, |ui| {
            field(ui, "Name", |ui| ui.add(egui::TextEdit::singleline(&mut f.name).hint_text(next.as_str()).desired_width(pick_width)));
            field(ui, "Section", |ui| pick_list(ui, "tube_shape", Some(pick_width), f.shape.name(), &mut f.shape, Shape::ALL, |s| s.name()));
            match f.shape {
                Shape::Round => field(ui, "Diameter", |ui| ui.add(mm(&mut f.width))),
                Shape::Square => field(ui, "Side", |ui| ui.add(mm(&mut f.width))),
                Shape::Rectangular => {
                    field(ui, "Width", |ui| ui.add(mm(&mut f.width)));
                    field(ui, "Height", |ui| ui.add(mm(&mut f.height)))
                }
            };
            field(ui, "Wall", |ui| ui.add(egui::DragValue::new(&mut f.wall).speed(0.1).range(0.0..=1000.0).max_decimals(2).suffix(" mm")));
            if f.shape != Shape::Round {
                let hint = format!("{} (2 × wall)", tube::fmt(tube::CORNER_PER_WALL * f.wall));
                field(ui, "Corner radius", |ui| ui.add(egui::TextEdit::singleline(&mut f.corner).hint_text(hint).desired_width(pick_width.min(120.0))));
            }
            field(ui, "Length", |ui| ui.add(mm(&mut f.length)));
            if grid_row(ui, "Material", |ui| crate::matpick::combo(ui, "tube_new", &mut material, pick_width, &[])) {
                f.material = Some(material);
            }
            field(ui, "Quantity", |ui| ui.add(egui::DragValue::new(&mut f.qty).range(1..=100_000)));
        });
        if design::primary(ui, "Add tube part", true).clicked() {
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
                    self.tube.adding_part = false;
                }
                Err(e) => self.tube.said = Some((Form::Part, e)),
            }
        }
        self.said_line(ui, Form::Part);
    }

    fn new_feature_form(&mut self, ui: &mut egui::Ui, i: usize, shape: Shape) {
        let f = &mut self.tube.feat;
        let pick_width = (ui.available_width() - 95.0).clamp(84.0, 150.0);
        egui::Grid::new("tube_feat_grid").num_columns(2).spacing([10.0, 5.0]).show(ui, |ui| {
            let name = |k: &str| match k {
                "slot" => "Slot",
                "rectangle" => "Rectangle",
                _ => "Round hole",
            };
            field(ui, "Kind", |ui| pick_list(ui, "tube_feat_kind", Some(pick_width), name(f.kind), &mut f.kind, ["hole", "slot", "rectangle"], |k| name(k)));
            if shape == Shape::Round {
                field(ui, "Around", |ui| ui.add(egui::DragValue::new(&mut f.around).speed(1.0).range(0.0..=359.99).max_decimals(2).suffix("°")));
            } else {
                field(ui, "Face", |ui| pick_list(ui, "tube_feat_face", Some(pick_width), f.face.name(), &mut f.face, Face::ALL, |face| face.name()));
            }
            field(ui, "Along", |ui| ui.add(place(&mut f.along)));
            if shape != Shape::Round {
                field(ui, "Across", |ui| ui.add(place(&mut f.across)));
            }
            kind_fields(ui, f.picked(), false, |_| ());
        });
        if design::primary(ui, "Add feature", true).clicked() {
            let f = self.tube.feat.feature(shape);
            match self.add_tube_feature(i, f) {
                Ok(_) => self.tube.said = None,
                Err(e) => self.tube.said = Some((Form::Feature, e)),
            }
        }
        self.said_line(ui, Form::Feature);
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
            ui.label(design::heading(ui, "Unrolled", 14.0));
            if ui.available_width() > 185.0 {
                ui.label(design::secondary(if round { "0° to 360°" } else { "Flat faces" }));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !compact_panels(ui.ctx()) && ui.small_button("Hide").on_hover_text("Hide the unrolled faces (Unrolled on the ribbon shows them again)").clicked() {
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
        let (names_w, gap) = (75.0f32, 10.0f32);
        let total: f64 = bands.iter().map(|b| b.hi - b.lo).sum();
        let avail_w = f64::from((rect.width() - names_w - 12.0).max(40.0));
        let avail_h = f64::from((rect.height() - 8.0 - gap * (bands.len() - 1) as f32).max(20.0));
        let s = (avail_w / part.length).min(avail_h / total.max(1e-9));
        // Very long parts produce thin bands. Distribute spare space
        // between them so their face names and numbers stay distinct.
        let rows = (bands.len() - 1) as f32;
        let gap = ((rect.height() - 8.0 - (total * s) as f32) / rows.max(1.0)).clamp(gap, 22.0);
        let used = (total * s) as f32 + gap * rows;
        let mut top = rect.top() + ((rect.height() - used) / 2.0).max(4.0);
        let x0 = rect.left() + names_w;
        let now = self.tube.run.map(|r| r.t);
        let at = now.and_then(|t| run.at(&part.section, t));
        let pointer = resp.hover_pos().or_else(|| resp.interact_pointer_pos());
        let mut hit: Option<(usize, f32)> = None;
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
            let mut numbers = Vec::new();
            let mut numbered = vec![false; part.features.len()];
            let mut occupied = Vec::new();
            for (k, pts) in &b.features {
                let open = now.is_none_or(|t| run.feature_done(*k, t));
                let picked = self.tube.sel_feature == Some(*k);
                for &sh in shifts {
                    let ring: Vec<Pos2> = pts.iter().map(|&q| map(q, sh)).collect();
                    if !ring.iter().any(|p| br.expand(1.0).contains(*p)) {
                        continue;
                    }
                    let bounds = Rect::from_points(&ring).intersect(br);
                    if let Some(pos) = pointer.filter(|q| bounds.expand(6.0).contains(*q)) {
                        let d = if br.contains(pos) && inside(pos, &ring) { 0.0 } else { path_distance(pos, &ring) };
                        if d <= 6.0 && hit.is_none_or(|(_, dist)| d < dist) { hit = Some((*k, d)); }
                    }
                    let stroke = Stroke::new(if picked { 2.4 } else { 1.3 }, if picked { th().accent } else { CUT });
                    clip.add(egui::Shape::convex_polygon(ring, if open { hole_fill } else { Color32::TRANSPARENT }, stroke));
                    occupied.push(bounds);
                    if !numbered[*k] {
                        numbered[*k] = true;
                        numbers.push((*k, bounds, picked, open));
                    }
                }
            }
            for (k, bounds, picked, open) in numbers {
                let label = (k + 1).to_string();
                let font = design::weight(ui, 11.5);
                let size = painter.layout_no_wrap(label.clone(), font.clone(), th().text).size() + Vec2::new(6.0, 1.0);
                let Some(r) = number_box(bounds, br, size, &occupied) else { continue };
                let inside_hole = bounds.contains_rect(r);
                let color = if picked {
                    painter.rect_filled(r, 4, th().accent);
                    Color32::WHITE
                } else if inside_hole && open {
                    Color32::WHITE
                } else {
                    if !inside_hole { painter.rect_filled(r, 4, band_fill); }
                    th().text_strong
                };
                painter.text(r.center(), Align2::CENTER_CENTER, label, font, color);
                if pointer.is_some_and(|p| r.contains(p)) { hit = Some((k, 0.0)); }
                occupied.push(r);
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
            self.tube.sel_feature = hit.map(|(k, _)| k);
            if hit.is_some() { self.tube.panel = TubePanel::Details; }
        }
        if let Some((k, _)) = hit {
            feature_tip(resp, k, &part);
        }
    }

    /// The solid, with its cut paths and face names; the cutting run's
    /// head, trail and turning tube (TU16); the play bar and the views.
    fn tube_view(&mut self, ui: &mut egui::Ui, run: &Run) {
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let (ca, cb) = if th().dark { (th().canvas_a, th().canvas_b) } else { (Color32::from_rgb(249, 250, 252), Color32::from_rgb(220, 226, 234)) };
        paint_gradient(&painter, rect, [ca, ca, cb, cb]);
        let Some(i) = self.shown_tube() else {
            let mid = rect.center();
            crate::controls::Mark::Tube.paint(&painter, Rect::from_center_size(mid - Vec2::new(0.0, 42.0), Vec2::splat(44.0)), th().text, th().accent_fg);
            painter.text(mid, Align2::CENTER_CENTER, "Create the first tube part", design::weight(ui, 18.0), th().text_strong);
            painter.text(mid + Vec2::new(0.0, 27.0), Align2::CENTER_CENTER, "Enter its section and length on the left.", FontId::proportional(13.5), th().text_dim);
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
        if self.tube.full && !typing && !design::dialog_active(ui.ctx()) && ui.input(|x| x.key_pressed(egui::Key::Escape)) {
            self.tube.full = false;
        }
        let v = &mut self.tube;
        // TU16: the tube turns so the head is straight above the point it
        // cuts, and TU21: the chuck feeds it in or out so that point stands
        // at the head; with the run off it eases back square and in place.
        // During the run they follow it exactly, so the head stays put.
        let (roll, slide) = state.map_or((0.0, 0.0), |a| (a.roll, a.slide()));
        let (d, ds) = (wrap180(roll - v.cam.roll), slide - v.cam.slide);
        if state.is_some() || (d.abs() <= 0.05 && ds.abs() <= 0.05) {
            (v.cam.roll, v.cam.slide) = (roll, slide);
        } else {
            let k = 1.0 - (-dt * 8.0).exp();
            v.cam.roll = wrap180(v.cam.roll + d * k);
            v.cam.slide += ds * k;
            moving = true;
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
        // During the run, the machine as the tube is fed in and out under
        // the head (TU21, TU22); with it off, the part.
        let (lo, hi) = if v.run.is_some() { tube::machine_box(&part, run, &v.cam) } else { (pic.min, pic.max) };
        let (w, h) = ((hi[0] - lo[0]).max(1.0) as f32, (hi[1] - lo[1]).max(1.0) as f32);
        // The room the cards leave: the name or the part card above, the
        // play bar below, in full view the inspector on the right.
        let free = model_area(rect, v.full);
        #[cfg(feature = "ui-checks")]
        crate::ui_checks::canvas(ui.ctx(), free);
        let origin = free.center();
        if v.zoom <= 0.0 {
            v.zoom = model_zoom(free, w, h);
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
        // turns; during the run on the machine's middle, which stays put
        // as the tube turns and slides.
        let (cx, cy) = if v.run.is_some() {
            (((lo[0] + hi[0]) / 2.0) as f32, ((lo[1] + hi[1]) / 2.0) as f32)
        } else {
            let c = v.cam.project([part.length / 2.0, 0.0, 0.0]);
            (c[0] as f32, c[1] as f32)
        };
        let (zoom, pan, cam) = (v.zoom, v.pan, v.cam);
        let sp = |q: [f64; 2]| origin + pan + Vec2::new((q[0] as f32 - cx) * zoom, -(q[1] as f32 - cy) * zoom);
        let sel = v.sel_feature;
        let solid = |pic: &tube::Picture| {
            paint_solid(&painter, pic, sp, sel, |k| now.is_none_or(|x| run.feature_done(k, x)));
        };
        // Solids of the head and the machine: filled as one mesh each (no
        // seams between a round part's facets), each one's edges over it.
        let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
        let faces = |list: &[tube::HeadFace]| {
            for f in list {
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
        };
        // TU22: during the run, the machine behind the tube, the bar on to
        // the chuck and the part in the order the eye sees them.
        let machine = state.map(|_| tube::machine_picture(&part, run, &cam, th().dark));
        match &machine {
            Some(m) => {
                faces(&m.behind);
                if m.bar_first {
                    solid(&m.bar);
                    solid(&pic);
                } else {
                    solid(&pic);
                    solid(&m.bar);
                }
            }
            None => solid(&pic),
        }
        // The cut paths: during the run, the cuts made in grey, the one
        // being made faint under its trail, the rest in red; the picked
        // feature's last, so it is drawn over the others.
        let cur = state.map(|a| run.cuts[a.cut].cut);
        let pointer = resp.hover_pos().or_else(|| resp.interact_pointer_pos());
        let mut hit: Option<(usize, f32)> = None;
        let mut runs: Vec<&tube::PathRun> = pic.paths.iter().collect();
        runs.sort_by_key(|r| Some(r.feature) == sel);
        for r in runs {
            let pts = r.pts.iter().map(|&q| sp(q)).collect::<Vec<_>>();
            if let Some(p) = pointer {
                let dist = path_distance(p, &pts);
                if dist < 9.0 && hit.is_none_or(|(_, d)| dist <= d) { hit = Some((r.feature, dist)); }
            }
            let on = Some(r.feature) == sel;
            let (col, wid) = match now {
                _ if on => (th().accent, 3.2),
                None => (CUT, 2.0),
                Some(t) if run.feature_done(r.feature, t) => (DONE, 1.6),
                Some(_) if cur == Some(Cut::Feature(r.feature)) => (with_alpha(CUT, 110), 1.6),
                Some(_) => (CUT, 1.8),
            };
            painter.add(egui::Shape::line(pts, Stroke::new(wid, col)));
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
                for line in tube::seen_runs(&cam, &trail, false) {
                    painter.add(egui::Shape::line(line.iter().map(|&q| sp(q)).collect(), Stroke::new(3.0, GLOW)));
                }
            }
            // The machine in front of the tube, then the head over the
            // point it cuts.
            if let Some(m) = &machine {
                faces(&m.front);
            }
            let hp = tube::head_picture(&cam, &part.section, a.head, a.axis, th().dark);
            if matches!(a.doing, Doing::Cutting | Doing::Piercing) {
                let p = sp(hp.point);
                painter.line_segment([sp(hp.tip), p], Stroke::new(2.0, BEAM));
                painter.circle_filled(p, 7.0, with_alpha(BEAM, 80));
                painter.circle_filled(p, 3.0, Color32::from_rgb(255, 236, 170));
            }
            faces(&hp.faces);
        }
        let mut last_label: Option<Rect> = None;
        for (q, text) in &pic.labels {
            let p = sp(*q);
            let g = painter.layout_no_wrap(text.clone(), FontId::proportional(12.5), Color32::WHITE);
            let mut r = Rect::from_center_size(p, g.size() + Vec2::new(14.0, 6.0));
            // On a thin face the label would cover the material. Use a leader.
            if !free.contains(p) { continue; }
            let outside = (part.section.width as f32 * zoom) < 46.0;
            if outside {
                let above = pic.labels.len() == 1 || q[1] >= pic.labels.iter().map(|(at, _)| at[1]).fold(f64::NEG_INFINITY, f64::max);
                let dy = if above { -31.0 } else { 31.0 };
                r = r.translate(Vec2::new(0.0, dy));
            }
            if let Some(prev) = last_label.filter(|prev| prev.expand(2.0).intersects(r)) {
                let side = if p.y < prev.center().y { -1.0 } else { 1.0 };
                r = r.translate(Vec2::new(0.0, prev.center().y + side * (r.height() + 2.0) - p.y));
            }
            if r.width() > free.width() || r.height() > free.height() { continue; }
            r = r.translate(free.shrink2(r.size() * 0.5).clamp(r.center()) - r.center());
            if last_label.is_some_and(|prev| prev.intersects(r)) { continue; }
            if outside {
                painter.line_segment([p, r.center()], Stroke::new(1.0, th().text_dim));
                painter.circle_filled(p, 2.0, th().text_strong);
            }
            last_label = Some(r);
            painter.rect_filled(r, CornerRadius::same(6), th().overlay);
            painter.galley(r.min + Vec2::new(7.0, 3.0), g, Color32::WHITE);
        }
        // Give the same target and feature reference in the solid and the unrolled view.
        if resp.clicked() {
            self.tube.sel_feature = hit.map(|(k, _)| k);
            if hit.is_some() { self.tube.panel = TubePanel::Details; }
        }
        if let Some((k, _)) = hit {
            feature_tip(resp, k, &part);
        }
        self.axes(ui, &painter, free);
        if !self.tube.full {
            let text = format!("{}   {} {}   {} mm", part.name, part.section.shape.name(), part.section.label(), tube::fmt(part.length));
            // The side panels already identify the part when only the view buttons fit.
            let title = painter.layout_no_wrap(text, design::weight(ui, 13.0), th().text);
            if title.size().x + 282.0 <= rect.width() {
                painter.galley(rect.left_top() + Vec2::new(14.0, 12.0), title, th().text);
            }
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
        let right = if self.tube.full && rect.width() >= 910.0 { 12.0 + 310.0 + 10.0 } else { 12.0 };
        crate::design::canvas_area(ui.ctx(), egui::Id::unique("tube_views")).fixed_pos(rect.right_top() + Vec2::new(-right, 12.0)).pivot(Align2::RIGHT_TOP).show(ui.ctx(), |ui| {
            card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let mut go = None;
                    ui.spacing_mut().button_padding.x = 7.0;
                    if preset(ui, "Iso", &self.tube.cam, ISO).on_hover_text("From above the left end: Top, Side and the end").clicked() {
                        go = Some(ISO);
                    }
                    if preset(ui, "Front", &self.tube.cam, FRONT).on_hover_text("Straight at the Side face").clicked() {
                        go = Some(FRONT);
                    }
                    if preset(ui, "Top", &self.tube.cam, TOP).on_hover_text("From straight above").clicked() {
                        go = Some(TOP);
                    }
                    if preset(ui, "End", &self.tube.cam, END_VIEW).on_hover_text("At the left end").clicked() {
                        go = Some(END_VIEW);
                    }
                    ui.separator();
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
        crate::design::canvas_area(ui.ctx(), egui::Id::unique("tube_play")).fixed_pos(Pos2::new(rect.center().x, rect.bottom() - 12.0)).pivot(Align2::CENTER_BOTTOM).show(ui.ctx(), |ui| {
            card().show(ui, |ui| {
                let stacked = rect.width() < STACK_PLAY_BELOW;
                ui.set_width((rect.width() - 36.0).clamp(280.0, 750.0));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if stacked {
                        ui.spacing_mut().button_padding.x = 4.0;
                    }
                    if icon_button(ui, Icon::SkipStart, has, 26.0, "To the start of the run").clicked() {
                        self.seek_run(0.0);
                    }
                    if icon_button(ui, Icon::StepBack, has, 26.0, "The cut before").clicked() {
                        let x = now.unwrap_or(0.0);
                        self.seek_run(run.cuts.iter().rev().map(|c| c.pierce).find(|&p| p < x - 0.05).unwrap_or(0.0));
                    }
                    let tip = if playing { "Pause" } else { "Play the cutting run" };
                    if icon_button(ui, if playing { Icon::Pause } else { Icon::Play }, has, 26.0, tip).clicked() {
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
                    if icon_button(ui, Icon::StepFwd, has, 26.0, "The next cut").clicked() {
                        let x = now.unwrap_or(0.0);
                        self.seek_run(run.cuts.iter().map(|c| c.pierce).find(|&p| p > x + 0.01).unwrap_or(total));
                    }
                    if icon_button(ui, Icon::SkipEnd, has, 26.0, "To the end: every cut made").clicked() {
                        self.seek_run(total);
                    }
                    if icon_button(ui, Icon::Stop, now.is_some(), 26.0, "Stop: the part as made").clicked() {
                        self.tube.run = None;
                    }
                    ui.separator();
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if ui.selectable_label(self.tube.speed == 1.0, "1×").on_hover_text("The run at its own speed").clicked() {
                        self.tube.speed = 1.0;
                    }
                    if ui.selectable_label(self.tube.speed == 4.0, "4×").on_hover_text("Play at four times the cutting speed").clicked() {
                        self.tube.speed = 4.0;
                    }
                    if ui.selectable_label(self.tube.speed == 10.0, "10×").on_hover_text("Play at ten times the cutting speed").clicked() {
                        self.tube.speed = 10.0;
                    }
                    if stacked {
                        ui.end_row();
                    } else {
                        ui.separator();
                    }
                    // How far in: drag or click to go there.
                    // Keep elapsed time beside the timeline in both layouts.
                    let track_width = if stacked { ((rect.width() - 36.0) * 0.42).clamp(102.0, 178.0) } else { 150.0 };
                    let (r, sr) = ui.allocate_exact_size(Vec2::new(track_width, 22.0), if has { Sense::click_and_drag() } else { Sense::hover() });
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
                    let sr = sr.on_hover_text("Click or drag to seek. Each tick marks the start of a cut.");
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
                    // Reserve one row so a long cut name never moves the controls.
                    let text = format!("{:.1} / {:.1} s  ·  {what}", now.unwrap_or(0.0), total);
                    ui.allocate_ui_with_layout(Vec2::new(ui.available_size_before_wrap().x.floor(), 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(&text).color(th().text)).truncate());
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
        crate::design::canvas_area(ui.ctx(), egui::Id::unique("tube_full_part")).fixed_pos(rect.left_top() + Vec2::new(12.0, 12.0)).show(ui.ctx(), |ui| {
            card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    if icon_button(ui, Icon::Prev, i > 0, 26.0, "The tube part before").clicked() {
                        self.pick_tube(i - 1);
                    }
                    let details = format!("{} {} · {} mm", p.section.shape.name(), p.section.label(), tube::fmt(p.length));
                    let width = (rect.width() - 770.0).clamp(90.0, 440.0);
                    let title = if width < 320.0 { p.name.clone() } else { format!("{}   {details}", p.name) };
                    ui.add_sized([width, 24.0], egui::Label::new(RichText::new(title).strong().color(th().text_strong)).truncate().show_tooltip_when_elided(false))
                        .on_hover_text(format!("{}   {details}", p.name));
                    if icon_button(ui, Icon::Next, i + 1 < n, 26.0, "The next tube part").clicked() {
                        self.pick_tube(i + 1);
                    }
                    ui.separator();
                    if rect.width() < 910.0 && ui.button("Details").on_hover_text("Open the feature inspector").clicked() {
                        self.tube.full = false;
                        self.tube.panel = TubePanel::Details;
                    }
                    if ui.button("Panels").on_hover_text("Show the side panels again (Esc)").clicked() {
                        self.tube.full = false;
                    }
                });
            });
        });
        if rect.width() < 910.0 { return; }
        let h = (rect.height() - 110.0).max(160.0);
        crate::design::canvas_area(ui.ctx(), egui::Id::unique("tube_full_inspector")).fixed_pos(rect.right_top() + Vec2::new(-12.0, 12.0)).pivot(Align2::RIGHT_TOP).show(ui.ctx(), |ui| {
            card().fill(th().pane_header).inner_margin(egui::Margin::same(9)).show(ui, |ui| {
                ui.set_width(290.0);
                egui::ScrollArea::vertical().max_height(h).auto_shrink([false, true]).show(ui, |ui| self.tube_inspector(ui, run));
            });
        });
    }

    /// Put the axes opposite the nearest end of the model. Keep their
    /// labels clear of the playback controls as the camera moves.
    fn axes(&self, ui: &egui::Ui, painter: &egui::Painter, area: Rect) {
        let short = area.height() < 158.0;
        let offset = if short { 32.0 } else { 45.0 };
        let projection = Camera { slide: 0.0, ..self.tube.cam }.project([1.0, 0.0, 0.0]);
        let above = projection[0] * projection[1] > 0.0;
        let y = if above { area.top() + offset } else { area.bottom() - offset };
        let o = Pos2::new(area.left() + offset, y);
        let [x, y, z] = if th().dark {
            [Color32::from_rgb(255, 134, 139), Color32::from_rgb(76, 220, 160), Color32::from_rgb(124, 183, 255)]
        } else {
            [Color32::from_rgb(192, 38, 54), Color32::from_rgb(0, 114, 78), Color32::from_rgb(20, 85, 177)]
        };
        for (dir, name, col) in [([1.0, 0.0, 0.0], "X", x), ([0.0, 1.0, 0.0], "Y", y), ([0.0, 0.0, 1.0], "Z", z)] {
            // Directions: as the tube turns, not as it slides.
            let q = Camera { slide: 0.0, ..self.tube.cam }.project(dir);
            let e = o + Vec2::new(q[0] as f32, -q[1] as f32) * (offset - 16.0);
            painter.line_segment([o, e], Stroke::new(2.0, col));
            painter.text(e + (e - o).normalized() * 9.0, Align2::CENTER_CENTER, name, design::weight(ui, 11.5), col);
        }
    }

    /// The status bar on Part 3D: the job's tube parts, the one shown, the run.
    pub fn tube_status_bar(&mut self, ui: &mut egui::Ui) {
        let parts = self.tube_parts();
        let qty = self.job_work().tube_pieces;
        ui.horizontal(|ui| {
            design::parts_badge(ui, parts.len(), qty, "tube part");
            if let Some(p) = self.shown_tube().and_then(|i| parts.get(i)) {
                let line = format!("{} / {} / {} / {} mm", p.name, p.qty, p.section.label(), tube::fmt(p.length));
                design::status_item(ui, &line, 235.0);
                ui.separator();
            }
            design::status_message(ui, &self.status);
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
            // The tube already turned and fed for the picture.
            if let Some(a) = tube::run(&self.tube_parts()[i]).at(&self.tube_parts()[i].section, r.t) {
                (self.tube.cam.roll, self.tube.cam.slide) = (a.roll, a.slide());
            }
        }
        self.tube.full = std::env::args().any(|a| a == "--tube-full");
        self.tube.zoom = 0.0;
        self.status.clear();
        self.workspace = crate::Workspace::Tube;
        self.screen = if std::env::args().any(|a| a == "--tube-screen=jobs") { crate::Screen::Jobs } else { crate::Screen::Part3D };
        self.tab = crate::Tab::Home;
    }

    /// The Part 3D tab's ribbon: the job, features, the cut order, the view.
    pub fn ribbon_tube(&mut self, ui: &mut egui::Ui) {
        use crate::engine::arrange::Dir;
        use crate::ui_parts::{ribbon_button, ribbon_group};
        self.ribbon_job_group(ui, |_| "Save the job — its sheet parts, sheets and tube parts (Ctrl + S)".into());
        let part = self.shown_tube();
        let feat = self.picked_feature();
        let n = part.map_or(0, |i| self.tube_parts()[i].features.len());
        self.tube_program_buttons(ui, part);
        ribbon_group(ui, "Feature", |ui| {
            if ribbon_button(ui, Icon::Hole, "Hole", false, part.is_some(),
                "Put a round hole on the part").clicked() {
                self.open_add("hole");
            }
            if ribbon_button(ui, Icon::Slot, "Slot", false, part.is_some(),
                "Put a slot on the part").clicked() {
                self.open_add("slot");
            }
            if ribbon_button(ui, Icon::Rectangle, "Rectangle", false, part.is_some(),
                "Put a rectangle with corner radii on the part").clicked() {
                self.open_add("rectangle");
            }
            if ribbon_button(ui, Icon::Remove, "Remove feature", false, feat.is_some(),
                "Take the picked feature off the part").clicked() {
                if let Some((i, k)) = feat {
                    self.remove_tube_feature(i, k);
                }
            }
        });
        ribbon_group(ui, "Cut order", |ui| {
            if ribbon_button(ui, Icon::Arrow(Dir::Up), "Cut earlier", false, feat.is_some_and(|f| f.1 > 0),
                "Cut the picked feature before the one above it").clicked() {
                if let Some((i, k)) = feat {
                    self.move_tube_feature(i, k, k - 1);
                }
            }
            if ribbon_button(ui, Icon::Arrow(Dir::Down), "Cut later", false, feat.is_some_and(|f| f.1 + 1 < n),
                "Cut the picked feature after the one below it").clicked() {
                if let Some((i, k)) = feat {
                    self.move_tube_feature(i, k, k + 1);
                }
            }
        });
        ribbon_group(ui, "Tube view", |ui| {
            self.tube.full ^= ribbon_button(ui, Icon::FullView, "Full view", self.tube.full, part.is_some(),
                "Expand the solid and hide the side panels (Esc goes back)").clicked();
            let compact = compact_panels(ui.ctx());
            let unrolled = if compact { self.tube.panel == TubePanel::Unrolled } else { self.tube.strip };
            if ribbon_button(ui, Icon::Unrolled, "Unrolled", unrolled && part.is_some(), part.is_some(),
                "Lay the tube faces out flat to see and pick their cuts").clicked()
            {
                if compact {
                    self.tube.panel = if unrolled { TubePanel::Parts } else { TubePanel::Unrolled };
                } else {
                    self.tube.strip = !self.tube.strip;
                }
            }
        });
    }
}


#[cfg(test)]
mod picking_tests {
    use super::*;

    #[test]
    fn a_short_tube_view_leaves_the_model_room_between_presets_and_playback() {
        for (width, height) in [(378.0, 255.0), (340.0, 248.0), (598.0, 442.0), (1160.0, 620.0)] {
            let rect = Rect::from_min_size(Pos2::new(310.0, 173.0), Vec2::new(width, height));
            for full in [false, true] {
                let free = model_area(rect, full);
                assert!(free.top() > rect.top() + 50.0 && free.bottom() <= rect.bottom() - 64.0);
                assert!(free.is_positive());
                let zoom = model_zoom(free, 512.0, 168.0);
                assert!(512.0 * zoom > 240.0);
                assert!(168.0 * zoom < free.height());
                if full && width >= 910.0 { assert!(free.right() <= rect.right() - 332.0); }
            }
        }
    }

    #[test]
    fn selecting_a_feature_command_opens_details_in_either_layout() {
        let mut a = App::new(Some("demo.png".into()));
        a.demo_tubes();
        for kind in ["slot", "rectangle", "hole"] {
            a.tube.panel = TubePanel::Parts;
            a.open_add(kind);
            assert!(a.tube.panel == TubePanel::Details && a.tube.adding);
            assert_eq!(a.tube.feat.kind, kind);
        }
    }

    #[test]
    fn select_the_visible_cut_including_straight_sides_and_edges_seen_end_on() {
        let line = [Pos2::ZERO, Pos2::new(100.0, 0.0)];
        assert_eq!(path_distance(Pos2::new(50.0, 4.0), &line), 4.0);
        assert_eq!(path_distance(Pos2::new(-3.0, 4.0), &line), 5.0);
        assert_eq!(path_distance(Pos2::new(103.0, 4.0), &line), 5.0);
        assert_eq!(path_distance(Pos2::new(3.0, 4.0), &[Pos2::ZERO; 2]), 5.0);
        assert!(path_distance(Pos2::ZERO, &[]).is_infinite());
    }

    #[test]
    fn small_holes_keep_their_number_outside_the_cut_and_clear_of_neighbours() {
        let face = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 20.0));
        let hole = Rect::from_center_size(face.center(), Vec2::splat(4.0));
        let size = Vec2::new(14.0, 16.0);
        let first = number_box(hole, face, size, &[hole]).unwrap();
        assert!(first.left() > hole.right());
        let second = number_box(hole, face, size, &[hole, first]).unwrap();
        assert!(second.right() < hole.left());
        assert!(number_box(hole, face, size, &[first, second]).is_none());
        assert!(face.contains_rect(number_box(face, face, size, &[face]).unwrap()));
    }

    #[test]
    fn numbers_stay_aligned_with_round_tube_cuts_and_within_the_seam() {
        let band = Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 150.0));
        for (y, tag_y) in [(1.0, 8.0), (32.0, 32.0), (109.0, 109.0), (149.0, 142.0)] {
            let ring = Rect::from_center_size(Pos2::new(150.0, y), Vec2::splat(2.0));
            let tag = number_box(ring, band, Vec2::new(16.0, 16.0), &[ring]).unwrap();
            assert_eq!(tag.center().y, tag_y);
            assert!(band.contains_rect(tag));
        }
    }
}
