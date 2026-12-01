//! The measuring tools on a drawing (DR7–DR11), for every screen that shows
//! a part's drawing: the part screen (Home, Technology and Machining tabs)
//! and the Import drawings preview, so a drawing can be checked against its
//! print before and after it is imported. The geometry and the snapping are
//! in `engine::measure`; this is the clicking, the marker and the readouts.

use crate::drawing::{choice, dropdown, minis, MEASURE_DECIMALS, SNAP_PX};
use crate::dxf::Contour;
use crate::engine::measure::{self, Feature, Shape, Snap};
use crate::nest::P;
use crate::theme::th;
use crate::ui_parts::*;
use crate::units::LenUnit;
use crate::App;
use eframe::egui;
use egui::{Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, Vec2};
use std::sync::Arc;

/// What a measuring click is for (one tool at a time).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MeasureKind {
    /// Distance and angle: two points (DR7).
    Distance,
    /// Angle between three points (DR8).
    Angle3,
    /// A line's length and angle, an arc's or circle's radius (DR11).
    Radius,
}

impl MeasureKind {
    /// Points one measurement takes.
    fn need(self) -> usize {
        match self {
            MeasureKind::Distance => 2,
            MeasureKind::Angle3 => 3,
            MeasureKind::Radius => 1,
        }
    }

    /// What the status line asks for when the tool is picked.
    pub fn prompt(self, snap: Snap) -> String {
        match self {
            MeasureKind::Distance => format!("Distance and angle: click two points ({}). Esc stops.", snap.label()),
            MeasureKind::Angle3 => format!("Angle between three points: click a point, the corner, then another point ({}). Esc stops.", snap.label()),
            MeasureKind::Radius => "Radius: point at an arc, circle or line to read it; click to keep it on screen. Esc stops.".into(),
        }
    }
}

/// One screen's measuring tool: which tool is on, how clicks snap, the
/// points picked so far, and the drawing's lines, arcs and circles (DR9),
/// worked out again only when the drawing changes.
#[derive(Clone, Debug)]
pub struct Measurer {
    pub on: bool,
    pub kind: MeasureKind,
    /// Access to points (DR10). Default End point.
    pub snap: Snap,
    /// Orthogonal: a free point goes straight across or straight up from the last.
    pub ortho: bool,
    pub pts: Vec<P>,
    /// Where a click would land now, and what it snaps to.
    pub snap_at: Option<(P, Snap)>,
    /// Radius: the line, arc or circle under the pointer.
    pub hover_feat: Option<usize>,
    feats: Option<(u64, Arc<Vec<Feature>>)>,
    /// Which part or drawing is shown (see `showing`).
    seen: u64,
}

impl Default for Measurer {
    fn default() -> Self {
        Measurer { on: false, kind: MeasureKind::Distance, snap: Snap::End, ortho: false, pts: vec![], snap_at: None, hover_feat: None, feats: None, seen: 0 }
    }
}

/// A length in the window's unit for a readout (UN1): two decimals in mm
/// (DR7), one more in inches.
pub fn len_text(unit: LenUnit, mm: f64) -> String {
    let p = if unit == LenUnit::Inch { MEASURE_DECIMALS + 1 } else { MEASURE_DECIMALS };
    format!("{:.p$}", mm / unit.factor())
}

/// The readout of one line, arc or circle (DR11), short for the card on the
/// drawing; `long` adds the centre, for the status line.
pub fn feature_text(f: &Feature, long: bool, unit: LenUnit) -> String {
    let (l, p, u) = (|v: f64| len_text(unit, v), MEASURE_DECIMALS, unit.suffix());
    let centre = |c: P| if long { format!("  ·  centre X {} Y {}", l(c[0]), l(c[1])) } else { String::new() };
    match f.shape {
        Shape::Line { .. } => format!("Line  L {} {u}  ·  A {:.p$}°", l(f.length()), measure::line_angle(f).unwrap_or(0.0)),
        Shape::Arc { center, r, .. } => format!("Arc  R {} {u}  ·  Ø {}  ·  {:.p$}°  ·  L {}{}", l(r), l(2.0 * r), f.sweep_deg().unwrap_or(0.0), l(f.length()), centre(center)),
        Shape::Circle { center, r } => format!("Circle  Ø {} {u}  ·  R {}{}", l(2.0 * r), l(r), centre(center)),
    }
}

/// DR10: the marker of what a click would snap to, in the usual drafting
/// shapes (a square for an end, a triangle for a middle, a circle for a
/// centre, a diamond for a quadrant, an hourglass for a near point), with its
/// name beside it.
pub fn paint_snap_marker(painter: &egui::Painter, at: Pos2, kind: Snap) {
    let c = Color32::from_rgb(255, 196, 0);
    let st = Stroke::new(2.0, c);
    let r = 6.0;
    let v = |x: f32, y: f32| at + Vec2::new(x, y);
    match kind {
        Snap::Picked | Snap::Mixed => return,
        Snap::End => {
            painter.rect_stroke(Rect::from_center_size(at, Vec2::splat(2.0 * r)), CornerRadius::ZERO, st, egui::StrokeKind::Middle);
        }
        Snap::Mid => {
            painter.add(egui::Shape::closed_line(vec![v(0.0, -r), v(r, r * 0.8), v(-r, r * 0.8)], st));
        }
        Snap::Center => {
            painter.circle_stroke(at, r, st);
        }
        Snap::Quadrant => {
            painter.add(egui::Shape::closed_line(vec![v(0.0, -r), v(r, 0.0), v(0.0, r), v(-r, 0.0)], st));
        }
        Snap::Near => {
            painter.add(egui::Shape::closed_line(vec![v(-r, -r), v(r, -r), v(-r, r), v(r, r)], st));
        }
    }
    painter.text(v(r + 4.0, r + 2.0), egui::Align2::LEFT_TOP, kind.tag(), FontId::proportional(11.5), c);
}

impl Measurer {
    /// Turn tool `k` on, or off when it is the one on. The status to show.
    pub fn toggle(&mut self, k: MeasureKind) -> String {
        self.on = !(self.on && self.kind == k);
        self.kind = k;
        self.pts.clear();
        if self.on { k.prompt(self.snap) } else { String::new() }
    }

    pub fn stop(&mut self) {
        self.on = false;
        self.pts.clear();
        self.snap_at = None;
        self.hover_feat = None;
    }

    /// Another part or drawing is shown (DR11): the points picked on the
    /// last one go, even when it looks the same. Some("") when they went,
    /// so the last readout goes too.
    pub fn showing(&mut self, id: impl std::hash::Hash) -> Option<String> {
        use std::hash::{BuildHasher, BuildHasherDefault};
        let h = BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default().hash_one(id);
        // Nothing seen yet (a screenshot's pinned points stay on the first).
        let gone = self.seen != 0 && self.seen != h && !self.pts.is_empty();
        self.seen = h;
        if gone {
            self.pts.clear();
        }
        gone.then(String::new)
    }

    /// The drawing's lines, arcs and circles (DR9), kept while the drawing
    /// stays the same; true when it changed and the points picked went.
    pub fn features(&mut self, contours: &[Contour]) -> (Arc<Vec<Feature>>, bool) {
        // Every point, and where each contour ends and whether it closes.
        let mix = |h: u64, a: u64, b: u64| (h ^ a).wrapping_mul(0x100_0000_01b3).rotate_left(7) ^ b;
        let key = contours.iter().fold(contours.len() as u64, |h, c| c.pts.iter().fold(mix(h, c.pts.len() as u64, c.closed as u64), |h, q| mix(h, q[0].to_bits(), q[1].to_bits())));
        match &self.feats {
            Some((k, f)) if *k == key => (f.clone(), false),
            _ => {
                // Another part or drawing: points picked on the last one go.
                let gone = self.feats.is_some() && !self.pts.is_empty();
                if self.feats.is_some() {
                    self.pts.clear();
                }
                let f = Arc::new(measure::features(contours));
                self.feats = Some((key, f.clone()));
                (f, gone)
            }
        }
    }

    /// Every frame while the tool is on (DR7, DR8, DR10, DR11): where a
    /// click would land and what it snaps to, so the marker and the line
    /// follow the pointer; a press takes the point (a click that wanders a
    /// little still counts); Esc stops. `scale` is screen px per mm. Returns
    /// the status line to show when it changes.
    pub fn canvas(&mut self, ui: &egui::Ui, resp: &egui::Response, contours: &[Contour], to_w: &dyn Fn(Pos2) -> P, scale: f32, unit: LenUnit) -> Option<String> {
        self.snap_at = None;
        self.hover_feat = None;
        if !self.on {
            return None;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.stop();
            return Some(String::new());
        }
        let (feats, gone) = self.features(contours);
        // The last readout goes with the points it was read from.
        let cleared = gone.then(String::new);
        let tol = (SNAP_PX / scale.max(1e-6)) as f64;
        let need = self.kind.need();
        let space = !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_down(egui::Key::Space));
        let at = resp.hover_pos().filter(|_| !space).map(|hp| {
            let w = to_w(hp);
            let (mut q, kind) = measure::snap(&feats, w, tol, self.snap);
            // Orthogonal squares a free point; a snapped point stays where it snapped.
            let from = if self.pts.len() < need { self.pts.last() } else { None };
            if let (true, Snap::Picked, Some(&a)) = (self.ortho, kind, from) {
                if (q[0] - a[0]).abs() >= (q[1] - a[1]).abs() { q[1] = a[1] } else { q[0] = a[0] }
            }
            (q, kind, w)
        });
        if self.kind == MeasureKind::Radius {
            self.hover_feat = at.and_then(|(_, _, w)| measure::feature_at(&feats, w, tol));
        } else {
            self.snap_at = at.map(|(q, k, _)| (q, k));
        }
        let pressed = resp.hovered() && !space && ui.input(|i| i.pointer.primary_pressed());
        let (true, Some((q, _, w))) = (pressed, at) else { return cleared };
        if self.pts.len() >= need {
            self.pts.clear();
        }
        let p = MEASURE_DECIMALS;
        let l = |v: f64| len_text(unit, v);
        match self.kind {
            MeasureKind::Radius => match self.hover_feat.and_then(|i| feats.get(i)) {
                Some(f) => {
                    self.pts.push(w);
                    Some(format!("Contour {}: {}", f.contour + 1, feature_text(f, true, unit)))
                }
                None => Some("Radius: point at an arc, circle or line.".into()),
            },
            MeasureKind::Angle3 => {
                self.pts.push(q);
                let m = &self.pts;
                (m.len() == 3).then(|| format!("Angle between three points: {:.p$}°", measure::angle3(m[0], m[1], m[2])))
            }
            MeasureKind::Distance => {
                self.pts.push(q);
                let m = &self.pts;
                (m.len() == 2).then(|| {
                    let (d, dx, dy, ang) = measure::distance(m[0], m[1]);
                    format!("Distance {} {}  ·  dX {}  dY {}  ·  angle {ang:.p$}°", l(d), unit.suffix(), l(dx), l(dy))
                })
            }
        }
    }

    /// The points picked so far, the line or angle to where the next click
    /// lands, the snap marker there, and the readout in the window's unit;
    /// drawn over the part.
    pub fn paint(&self, painter: &egui::Painter, to_s: &dyn Fn(P) -> Pos2, unit: LenUnit) {
        if !self.on {
            return;
        }
        let col = Color32::from_rgb(56, 220, 230);
        // A card beside the point, on the side that keeps it on the drawing
        // (clear of the zoom buttons on the right).
        let clip = painter.clip_rect();
        let card = |at: Pos2, txt: String| {
            let g = painter.layout_no_wrap(txt, FontId::proportional(12.5), Color32::WHITE);
            let size = g.size() + Vec2::new(14.0, 8.0);
            let mut min = at + Vec2::new(14.0, -26.0);
            if min.x + size.x > clip.right() - 72.0 {
                min.x = at.x - 14.0 - size.x;
            }
            min.x = min.x.max(clip.left() + 6.0);
            min.y = min.y.clamp(clip.top() + 6.0, (clip.bottom() - size.y - 6.0).max(clip.top() + 6.0));
            let r = Rect::from_min_size(min, size);
            painter.rect_filled(r, CornerRadius::same(6), th().overlay);
            painter.galley(r.min + Vec2::new(7.0, 4.0), g, Color32::WHITE);
        };
        let feats = self.feats.as_ref().map(|f| f.1.clone()).unwrap_or_default();
        if self.kind == MeasureKind::Radius {
            // The one kept by a click, then the one under the pointer.
            let kept = self.pts.first().and_then(|&q| measure::feature_at(&feats, q, f64::MAX));
            for (i, strong) in [(kept, true), (self.hover_feat.filter(|h| Some(*h) != kept), false)] {
                let Some(f) = i.and_then(|i| feats.get(i)) else { continue };
                let c = if strong { col } else { with_alpha(col, 170) };
                painter.add(egui::Shape::line(f.pts.iter().map(|&q| to_s(q)).collect(), Stroke::new(if strong { 3.0 } else { 2.4 }, c)));
                let at = if let Some((ctr, _)) = f.circle() {
                    let m = f.mid().or_else(|| f.quadrants().first().copied()).unwrap_or(f.pts[0]);
                    let (cs, ms) = (to_s(ctr), to_s(m));
                    painter.extend(egui::Shape::dashed_line(&[cs, ms], Stroke::new(1.2, c), 5.0, 3.0));
                    painter.line_segment([cs - Vec2::new(6.0, 0.0), cs + Vec2::new(6.0, 0.0)], Stroke::new(1.4, c));
                    painter.line_segment([cs - Vec2::new(0.0, 6.0), cs + Vec2::new(0.0, 6.0)], Stroke::new(1.4, c));
                    ms
                } else {
                    to_s(f.mid().unwrap_or(f.pts[0]))
                };
                card(at, feature_text(f, false, unit));
            }
            return;
        }
        let need = self.kind.need();
        let mut all: Vec<P> = self.pts.clone();
        if all.len() < need {
            all.extend(self.snap_at.map(|s| s.0));
        }
        for w in all.windows(2) {
            painter.line_segment([to_s(w[0]), to_s(w[1])], Stroke::new(1.6, col));
        }
        for &q in &all {
            painter.circle_stroke(to_s(q), 4.0, Stroke::new(1.5, col));
        }
        let p = MEASURE_DECIMALS;
        if self.kind == MeasureKind::Angle3 && all.len() == 3 {
            card(to_s(all[1]), format!("Angle {:.p$}°", measure::angle3(all[0], all[1], all[2])));
        } else if self.kind == MeasureKind::Distance && all.len() == 2 {
            let (d, dx, dy, ang) = measure::distance(all[0], all[1]);
            let l = |v: f64| len_text(unit, v);
            card(to_s(all[1]), format!("D {} {}   dX {}   dY {}   A {ang:.p$}°", l(d), unit.suffix(), l(dx), l(dy)));
        }
        if let (Some((q, kind)), true) = (self.snap_at, self.pts.len() < need) {
            paint_snap_marker(painter, to_s(q), kind);
        }
    }

    /// The snap modes as a menu (Access to points).
    fn snap_menu(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Access to points").strong().color(th().text_strong));
        for m in Snap::ALL {
            if ui.selectable_label(self.snap == m, m.label()).clicked() {
                self.snap = m;
            }
        }
    }

    /// A compact row of the measuring tools for a screen with no ribbon (the
    /// Import drawings preview). Returns the status to show. The tools wrap
    /// onto a second line in a narrow column: a row wider than its column
    /// makes the window grow wider every frame.
    pub fn toolbar(&mut self, ui: &mut egui::Ui) -> Option<String> {
        let mut out = None;
        ui.horizontal_wrapped(|ui| {
            // Each tool stays whole and moves down; its words don't break.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.label(RichText::new("Measure").size(11.5).color(th().text_dim));
            for (k, label, tip) in [
                (MeasureKind::Distance, "Distance", "Distance and angle: click two points (they snap as Points says)"),
                (MeasureKind::Angle3, "Angle", "Angle between three points: a point, the corner, another point"),
                (MeasureKind::Radius, "Radius", "Point at an arc or circle for its radius and diameter, or at a line for its length"),
            ] {
                if ui.selectable_label(self.on && self.kind == k, label).on_hover_text(tip).clicked() {
                    out = Some(self.toggle(k));
                }
            }
            let r = ui.button(format!("Points: {} ⏷", self.snap.label())).on_hover_text("Access to points: what each measuring click snaps to");
            egui::Popup::menu(&r).show(|ui| self.snap_menu(ui));
            if ui.selectable_label(self.ortho, "Orthogonal").on_hover_text("A point that doesn't snap goes straight across or straight up from the last").clicked() {
                self.ortho = !self.ortho;
            }
        });
        out
    }
}

/// The contours as the drawing shows them (DR11): Leave out ones are hidden
/// unless `left_out` (the cut technology panel is open), and are kept empty
/// so the contours keep their numbers.
pub fn shown(part: &crate::nest::Part, left_out: bool) -> Vec<Contour> {
    let mut list = crate::engine::contours::list(part);
    for c in list.iter_mut().filter(|c| !left_out && c.state == crate::dxf::ContourState::LeaveOut) {
        c.pts.clear();
    }
    list
}

/// Screenshots: a measurement kept on screen, "<distance|angle|radius>:x,y;x,y"
/// in part mm (no pointer hovers in a screenshot).
pub fn pin_for_screenshot(m: &mut Measurer, arg: &str) {
    let (kind, pts) = arg.split_once(':').unwrap_or((arg, ""));
    m.on = true;
    m.kind = match kind {
        "angle" => MeasureKind::Angle3,
        "radius" => MeasureKind::Radius,
        _ => MeasureKind::Distance,
    };
    m.pts = pts
        .split(';')
        .filter_map(|q| q.split_once(',').and_then(|(x, y)| Some([x.trim().parse().ok()?, y.trim().parse().ok()?])))
        .collect();
    // No drawing seen yet, so the first one keeps the points.
    m.feats = None;
}

impl App {
    /// The ribbon's Measure group on the part screen (DR7, DR8, DR11), on
    /// the Home, Technology and Machining tabs; `points` adds the Access to
    /// points menu (Home has it in its Draw group, as the original).
    pub fn measure_group(&mut self, ui: &mut egui::Ui, points: bool) {
        ribbon_group(ui, "Measure", |ui| {
            let m = &self.dv.meas;
            let on = |k: MeasureKind| m.on && m.kind == k;
            let items = [
                choice("Distance and angle", on(MeasureKind::Distance), "Click two points: distance, dX, dY and angle. Each click snaps as set in Points (End point, Mid-point, Center point…)"),
                choice("Angle, 3 points", on(MeasureKind::Angle3), "Angle between three points: a point, the corner, another point. Each click snaps as set in Points"),
                choice("Radius", on(MeasureKind::Radius), "Point at an arc or circle for its radius, diameter, centre and sweep, or at a line for its length and angle; click to keep it on screen"),
            ];
            let kinds = [MeasureKind::Distance, MeasureKind::Angle3, MeasureKind::Radius];
            if let Some(k) = minis(ui, &items).and_then(|i| kinds.get(i).copied()) {
                self.status = self.dv.meas.toggle(k);
                self.dv.zoom_window = false;
                // One pointer tool at a time: measuring ends contour painting.
                if self.dv.meas.on {
                    self.cut_panel.row = None;
                    self.placing_text = false;
                }
            }
            if points {
                let r = dropdown(ui, Icon::Points, "Points", true).on_hover_text(format!("Access to points — snap: {}", self.dv.meas.snap.label()));
                egui::Popup::menu(&r).show(|ui| self.dv.meas.snap_menu(ui));
            }
            if ribbon_button(ui, Icon::Ortho, "Orthogonal", self.dv.meas.ortho, true).on_hover_text("Orthogonal: a measured point that doesn't snap goes straight across or straight up").clicked() {
                self.dv.meas.ortho = !self.dv.meas.ortho;
            }
        });
    }

    /// The Access to points menu of the Home tab's Draw group.
    pub fn snap_menu(&mut self, ui: &mut egui::Ui) {
        self.dv.meas.snap_menu(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readouts_follow_the_unit() {
        assert_eq!(len_text(LenUnit::Mm, 25.4), "25.40");
        assert_eq!(len_text(LenUnit::Inch, 25.4), "1.000");
        let f = measure::features(&[Contour::new(crate::nest::circle(0.0, 0.0, 12.7, 16), true, crate::dxf::ContourState::Cut)]);
        assert_eq!(feature_text(&f[0], false, LenUnit::Inch), "Circle  Ø 1.000 in  ·  R 0.500");
    }

    #[test]
    fn a_tool_toggles_on_and_off() {
        let mut m = Measurer::default();
        assert_eq!(m.snap, Snap::End);
        assert!(m.toggle(MeasureKind::Radius).starts_with("Radius"));
        assert!(m.on);
        assert_eq!(m.toggle(MeasureKind::Radius), "");
        assert!(!m.on);
    }

    #[test]
    fn points_go_when_another_part_is_shown() {
        let mut m = Measurer::default();
        m.pts.push([1.0, 2.0]);
        assert_eq!(m.showing(3usize), None, "the first part shown keeps its points");
        assert_eq!(m.showing(3usize), None);
        assert_eq!(m.showing(4usize), Some(String::new()), "the next part, even one that looks the same");
        assert!(m.pts.is_empty());
    }
}
