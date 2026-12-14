//! Zooming and moving the drawing views (V1–V4), and drawing through them.
//!
//! A view is the point of the drawing (mm) at the middle of its canvas and a
//! scale (screen points per mm), both in f64, so it holds still at any zoom
//! down to V2's 0.000001 mm. Everything drawn in mm goes through a [`Map`]:
//! points go to the screen in f64 and are cut to the canvas (plus a margin)
//! before they become egui's f32 points. A line, fill or dash pattern far
//! bigger than the screen is then drawn where it really is, and only the part
//! that shows costs any work.

use crate::engine::arcview::SCREEN_SAG_PX;
use crate::nest::P;
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2};

/// V2: a view narrower or lower than this (mm) is not zoomed to; there is
/// no other limit on zooming in.
pub const MIN_VIEW_MM: f64 = 1e-6;
/// Zooming out stops at this part of the fitted scale (ours).
pub const MIN_ZOOM: f64 = 0.3;
/// How far past the canvas (screen points) lines and fills are still drawn
/// before they are cut, so wide strokes, joins and anti-aliasing at the edge
/// look as if nothing were cut.
pub const CLIP_MARGIN_PX: f64 = 64.0;
/// The most dashes one dashed line draws (a line across the whole canvas has
/// a few hundred).
const MAX_DASHES: usize = 20_000;

/// What a canvas shows: the drawing's point at the canvas's middle and the
/// scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The point (mm) at the middle of the canvas.
    pub c: [f64; 2],
    /// Screen points per mm.
    pub s: f64,
}

/// A canvas's view as kept between frames.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum ViewState {
    /// Fitted (V4): follows the canvas's size and what is shown.
    #[default]
    Fit,
    /// `zoom` times the fitted scale about `at` (the fitted centre when
    /// none), moved by `pan` screen points (start-up flags and screenshots
    /// ask for this; it is read against the fit of each frame until the
    /// view is moved).
    Rel { zoom: f64, pan: [f64; 2], at: Option<P> },
    /// Zoomed or moved by hand: stays where it is when the canvas changes size.
    At(View),
}

impl ViewState {
    /// UX10: in Fit the whole cut is visible. Only follow the head in a
    /// zoomed or panned view, or when it would actually leave the canvas.
    pub fn follow_head(&self, rect: Rect, head: Pos2) -> bool {
        let visible = if matches!(self, Self::Fit) { rect } else { rect.shrink2(rect.size() * 0.2) };
        !visible.contains(head)
    }

    /// This view zoomed to `zoom` times the fitted scale and/or its fitted
    /// centre moved `pan` screen points, as the start-up flags ask.
    pub fn rel(self, zoom: Option<f64>, pan: Option<[f64; 2]>) -> ViewState {
        let (z0, p0, at) = match self {
            ViewState::Rel { zoom, pan, at } => (zoom, pan, at),
            _ => (1.0, [0.0, 0.0], None),
        };
        ViewState::Rel { zoom: zoom.unwrap_or(z0).max(MIN_ZOOM), pan: pan.unwrap_or(p0), at }
    }

    /// This view centred on the drawing's point `at`, as `--part-at` asks.
    pub fn centred(self, at: P) -> ViewState {
        match self.rel(None, None) {
            ViewState::Rel { zoom, pan, .. } => ViewState::Rel { zoom, pan, at: Some(at) },
            v => v,
        }
    }

    /// The view to draw on `rect`, given the fitted one; never narrower
    /// than V2 allows.
    pub fn resolve(&self, fit: View, rect: Rect) -> View {
        let v = match *self {
            ViewState::Fit => fit,
            ViewState::Rel { zoom, pan, at } => {
                // Past V2 the scale stops, and the pan (in pixels) with it.
                let s = (fit.s * zoom).min(View::max_s(rect));
                let c = at.unwrap_or(fit.c);
                View { c: [c[0] - pan[0] / s, c[1] + pan[1] / s], s }
            }
            ViewState::At(v) => v,
        };
        View { s: v.s.min(View::max_s(rect)), ..v }
    }
}

/// A canvas's view as drawn this frame: its rect, the view, and the fitted
/// view (for the zoom shown and the zoom-out floor).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub rect: Rect,
    pub view: View,
    pub fit: View,
}

impl Frame {
    /// The view zoomed by `f` about `at` (the canvas's middle when none):
    /// none when V2 refuses it or nothing changes.
    pub fn zoomed(&self, at: Option<Pos2>, f: f64) -> Option<View> {
        let mut v = self.view;
        v.zoom_about(self.rect, at.unwrap_or(self.rect.center()), f, self.fit.s * MIN_ZOOM).then_some(v)
    }
    /// The zoom as a part of the fitted size.
    pub fn ratio(&self) -> f64 {
        self.view.s / self.fit.s
    }
}

impl View {
    /// The view that fits the box `ext` ([x0, y0, x1, y1] mm) in `rect`,
    /// leaving `pad` screen points free across and down (both sides
    /// together), at no less than `min_s` points per mm (V4).
    pub fn fit(ext: [f64; 4], rect: Rect, pad: Vec2, min_s: f64) -> View {
        let (w, h) = ((ext[2] - ext[0]).max(1e-9), (ext[3] - ext[1]).max(1e-9));
        let s = (f64::from(rect.width() - pad.x) / w).min(f64::from(rect.height() - pad.y) / h).max(min_s);
        View { c: [(ext[0] + ext[2]) / 2.0, (ext[1] + ext[3]) / 2.0], s }
    }

    /// The finest scale `rect` may show: its shorter side `MIN_VIEW_MM` wide (V2).
    pub fn max_s(rect: Rect) -> f64 {
        f64::from(rect.width().min(rect.height()).max(1.0)) / MIN_VIEW_MM
    }

    /// The drawing's point under the screen point `q`.
    pub fn to_w(&self, rect: Rect, q: Pos2) -> P {
        let vc = rect.center();
        [self.c[0] + f64::from(q.x - vc.x) / self.s, self.c[1] - f64::from(q.y - vc.y) / self.s]
    }

    /// Zoom by `f` about the screen point `at`, which stays over the same
    /// point of the drawing (V1). Zooming in is refused, leaving the view
    /// as it was, when the view would be narrower than V2 allows; zooming
    /// out stops at `floor` points per mm. Says whether the view changed.
    pub fn zoom_about(&mut self, rect: Rect, at: Pos2, f: f64, floor: f64) -> bool {
        if !(f.is_finite() && f > 0.0) {
            return false;
        }
        let mut s1 = self.s * f;
        if f > 1.0 && s1 > Self::max_s(rect) {
            return false;
        }
        if f < 1.0 && s1 < floor {
            s1 = floor.min(self.s);
        }
        if s1 == self.s {
            return false;
        }
        let w = self.to_w(rect, at);
        let vc = rect.center();
        self.s = s1;
        self.c = [w[0] - f64::from(at.x - vc.x) / s1, w[1] + f64::from(at.y - vc.y) / s1];
        true
    }

    /// Move the drawing by `d` screen points.
    pub fn pan(&mut self, d: Vec2) {
        self.c[0] -= f64::from(d.x) / self.s;
        self.c[1] += f64::from(d.y) / self.s;
    }

    /// Zoom window: the view that frames the box `b` (mm) in `rect` with
    /// `pad` points free across and down, at no less than `floor` points
    /// per mm; none when that view would be narrower or lower than V2
    /// allows.
    pub fn frame(rect: Rect, b: [f64; 4], pad: Vec2, floor: f64) -> Option<View> {
        let ext = [b[0].min(b[2]), b[1].min(b[3]), b[0].max(b[2]), b[1].max(b[3])];
        let v = View::fit(ext, rect, pad, 0.0);
        // (A view framed exactly at V2 may come out a rounding error over.)
        (v.s.is_finite() && v.s > 0.0 && v.s <= Self::max_s(rect) * (1.0 + 1e-9)).then_some(View { s: v.s.min(Self::max_s(rect)).max(floor), ..v })
    }

    /// The map from the drawing to the screen for `rect`.
    pub fn map(&self, rect: Rect) -> Map {
        self.map_clip(rect, rect)
    }

    /// The map for `rect`, drawing out to `clip` (a canvas whose view
    /// leaves room for something else, centred on `rect`).
    pub fn map_clip(&self, rect: Rect, clip: Rect) -> Map {
        let vc = rect.center();
        Map { q: self.c, o: [f64::from(vc.x), f64::from(vc.y)], l: [self.s, 0.0, 0.0, -self.s], clip: clip_box(clip) }
    }
}

/// The zoom shown on a zoom bar: a percentage of the fitted size, in at
/// most five characters ("40%", "4000%", "12k%", "3.4M%").
pub fn zoom_label(ratio: f64) -> String {
    let pc = ratio * 100.0;
    if !pc.is_finite() {
        return "—".into();
    }
    if pc < 9999.5 {
        return format!("{pc:.0}%");
    }
    let (v, unit) = [(1e15, "P"), (1e12, "T"), (1e9, "G"), (1e6, "M"), (1e3, "k")].into_iter().find(|&(d, _)| pc >= d * 0.9995).map_or((pc, ""), |(d, u)| (pc / d, u));
    if v < 9.95 {
        format!("{v:.1}{unit}%")
    } else {
        format!("{v:.0}{unit}%")
    }
}

/// Decimals for a length read off a view at `ppm` points per mm: enough
/// that the last digit moves about once a screen point, never fewer than
/// `base`, at most 7 (0.1 nm).
pub fn readout_dp(ppm: f64, base: usize) -> usize {
    if !(ppm.is_finite() && ppm > 1.0) {
        return base;
    }
    (ppm.log10().ceil() as usize).clamp(base, 7.max(base))
}

/// Tests: one frame of `ui_fn` on a 1200 × 800 screen, drawn to triangles
/// as the renderer gets them; the number of vertices.
#[cfg(test)]
pub fn frame_vertices(ctx: &egui::Context, mut ui_fn: impl FnMut(&mut egui::Ui)) -> usize {
    let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))), ..Default::default() };
    let mut out = ctx.run_ui(raw, |ui| ui_fn(ui));
    out.textures_delta.clear();
    ctx.tessellate(out.shapes, out.pixels_per_point)
        .iter()
        .map(|c| match &c.primitive {
            egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
            egui::epaint::Primitive::Callback(_) => 0,
        })
        .sum()
}

fn clip_box(r: Rect) -> [f64; 4] {
    let m = CLIP_MARGIN_PX;
    [f64::from(r.min.x) - m, f64::from(r.min.y) - m, f64::from(r.max.x) + m, f64::from(r.max.y) + m]
}

/// A map from drawing mm to the screen, worked in f64, that cuts what it
/// draws to its canvas. Points are taken relative to a point near the view,
/// so they keep their precision however far the drawing reaches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Map {
    /// The point (mm) the map is taken about, and where it lands on the screen.
    q: [f64; 2],
    o: [f64; 2],
    /// screen = o + L·(p − q), L = [[l0, l1], [l2, l3]].
    l: [f64; 4],
    /// The screen box things are cut to: the canvas plus CLIP_MARGIN_PX.
    clip: [f64; 4],
}

impl Map {
    /// A plain map for fitted pictures (thumbnails, previews): a drawing
    /// point p lands at `o` + (p.x·s, −p.y·s), cut to `clip`.
    pub fn scaled(o: Pos2, s: f32, clip: Rect) -> Map {
        let s = f64::from(s);
        Map { q: [0.0, 0.0], o: [f64::from(o.x), f64::from(o.y)], l: [s, 0.0, 0.0, -s], clip: clip_box(clip) }
    }

    /// Drawing mm as screen points, one to one and the right way up, cut
    /// nowhere near (tests).
    #[cfg(test)]
    pub fn identity() -> Map {
        Map { q: [0.0, 0.0], o: [0.0, 0.0], l: [1.0, 0.0, 0.0, 1.0], clip: [-1e9, -1e9, 1e9, 1e9] }
    }

    /// This map after `f`, a move, turn or mirror of the drawing (a placed
    /// part's `Placed::map`): points of the part go through `f` first.
    pub fn then(&self, f: impl Fn(P) -> P) -> Map {
        let t = f([0.0, 0.0]);
        let (ex, ey) = (f([1.0, 0.0]), f([0.0, 1.0]));
        let r = [ex[0] - t[0], ey[0] - t[0], ex[1] - t[1], ey[1] - t[1]];
        let det = r[0] * r[3] - r[1] * r[2];
        if !(det.is_finite() && det.abs() > 1e-12) {
            return *self;
        }
        // The part's point that lands on this map's q, so points near the
        // view stay small numbers.
        let d = [self.q[0] - t[0], self.q[1] - t[1]];
        let q = [(r[3] * d[0] - r[1] * d[1]) / det, (-r[2] * d[0] + r[0] * d[1]) / det];
        let l = self.l;
        Map {
            q,
            o: self.o,
            l: [l[0] * r[0] + l[1] * r[2], l[0] * r[1] + l[1] * r[3], l[2] * r[0] + l[3] * r[2], l[2] * r[1] + l[3] * r[3]],
            clip: self.clip,
        }
    }

    /// This map with everything drawn `dy` screen points higher (a part
    /// lifted while it is dragged).
    pub fn lifted(&self, dy: f32) -> Map {
        self.shifted(Vec2::new(0.0, -dy))
    }

    /// This map with everything drawn moved `d` screen points.
    pub fn shifted(&self, d: Vec2) -> Map {
        Map { o: [self.o[0] + f64::from(d.x), self.o[1] + f64::from(d.y)], ..*self }
    }

    /// `p` on the screen, in f64.
    pub fn screen(&self, p: P) -> [f64; 2] {
        let d = [p[0] - self.q[0], p[1] - self.q[1]];
        [self.o[0] + self.l[0] * d[0] + self.l[1] * d[1], self.o[1] + self.l[2] * d[0] + self.l[3] * d[1]]
    }

    /// `p` on the screen. Far off the canvas this is only roughly placed:
    /// draw lines and fills with the methods below, which cut them first.
    pub fn pt(&self, p: P) -> Pos2 {
        let s = self.screen(p);
        Pos2::new(s[0] as f32, s[1] as f32)
    }

    /// The drawing's point under the screen point `q`.
    pub fn world(&self, q: Pos2) -> P {
        let l = self.l;
        let det = l[0] * l[3] - l[1] * l[2];
        let d = [f64::from(q.x) - self.o[0], f64::from(q.y) - self.o[1]];
        [self.q[0] + (l[3] * d[0] - l[1] * d[1]) / det, self.q[1] + (-l[2] * d[0] + l[0] * d[1]) / det]
    }

    /// The screen box drawing is cut to ([x0, y0, x1, y1]): the canvas
    /// plus the margin.
    pub fn clip(&self) -> [f64; 4] {
        self.clip
    }

    /// A map for drawing in screen points themselves (y down), cut to
    /// `clip`: for overlays whose points are worked out on the screen.
    pub fn screen_space(clip: Rect) -> Map {
        Map { q: [0.0, 0.0], o: [0.0, 0.0], l: [1.0, 0.0, 0.0, 1.0], clip: clip_box(clip) }
    }

    /// Screen points per mm.
    pub fn ppm(&self) -> f64 {
        (self.l[0] * self.l[3] - self.l[1] * self.l[2]).abs().sqrt()
    }

    /// The box of the drawing (mm, [x0, y0, x1, y1]) that can show: the
    /// canvas plus the margin, taken back into the drawing.
    pub fn window(&self) -> [f64; 4] {
        let c = self.clip;
        let pts = [[c[0], c[1]], [c[2], c[1]], [c[2], c[3]], [c[0], c[3]]].map(|s| self.world(Pos2::new(s[0] as f32, s[1] as f32)));
        // f32 corners are fine here: the box is only a cull.
        bbox(&pts).map_or([0.0; 4], |b| grow(b, 1.0 / self.ppm().max(1e-300)))
    }

    /// Whether anything inside the drawing box `b` (mm) can show, with
    /// `reach` screen points of stroke, glow or bulge round it.
    pub fn sees(&self, b: [f64; 4], reach: f64) -> bool {
        let pts = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]].map(|p| self.screen(p));
        match bbox(&pts) {
            Some(s) => s[0] - reach <= self.clip[2] && s[2] + reach >= self.clip[0] && s[1] - reach <= self.clip[3] && s[3] + reach >= self.clip[1],
            None => false,
        }
    }

    fn inside(&self, p: [f64; 2]) -> bool {
        p[0] >= self.clip[0] && p[0] <= self.clip[2] && p[1] >= self.clip[1] && p[1] <= self.clip[3]
    }

    /// The runs of the polyline `pts` (closed back to its start when
    /// `closed`) that show, on the screen; a closed line wholly on show
    /// comes back as one run ending where it starts.
    pub fn runs(&self, pts: &[P], closed: bool) -> Vec<Vec<Pos2>> {
        let mut sp: Vec<[f64; 2]> = pts.iter().map(|&p| self.screen(p)).filter(|s| s[0].is_finite() && s[1].is_finite()).collect();
        if closed && sp.len() > 2 && sp[0] != sp[sp.len() - 1] {
            sp.push(sp[0]);
        }
        if sp.len() < 2 {
            return vec![];
        }
        if sp.iter().all(|&p| self.inside(p)) {
            return vec![dedup(sp.iter().map(|s| to_pos(*s)))];
        }
        let mut out: Vec<Vec<[f64; 2]>> = vec![];
        let mut run: Vec<[f64; 2]> = vec![];
        // Whether the first run starts at the line's start, so a closed
        // line's last run can carry on into it.
        let mut from_start = false;
        let n = sp.len() - 1;
        for (k, w) in sp.windows(2).enumerate() {
            match clip_seg(w[0], w[1], &self.clip) {
                Some((t0, t1)) => {
                    if t0 > 0.0 || run.is_empty() {
                        out.push(std::mem::take(&mut run));
                        run.push(lerp(w[0], w[1], t0));
                        from_start |= k == 0 && t0 == 0.0;
                    }
                    run.push(lerp(w[0], w[1], t1));
                    if t1 < 1.0 {
                        out.push(std::mem::take(&mut run));
                    }
                }
                None => out.push(std::mem::take(&mut run)),
            }
            if k + 1 == n && !run.is_empty() {
                // The last run reaches the end of the line.
                out.retain(|r| r.len() > 1);
                if closed && from_start && !out.is_empty() {
                    let first = out.remove(0);
                    run.extend(first.into_iter().skip(1));
                }
                out.push(std::mem::take(&mut run));
            }
        }
        out.retain(|r| r.len() > 1);
        out.into_iter().map(|r| dedup(r.into_iter().map(to_pos))).filter(|r| r.len() > 1).collect()
    }

    /// The polyline `pts` as egui shapes, cut to the canvas.
    pub fn line_shapes(&self, pts: &[P], closed: bool, stroke: Stroke) -> Vec<Shape> {
        let runs = self.runs(pts, closed);
        let whole = closed && runs.len() == 1 && runs[0].len() > 3 && runs[0].first() == runs[0].last();
        runs.into_iter()
            .map(|mut r| {
                if whole {
                    r.pop();
                    Shape::closed_line(r, stroke)
                } else {
                    Shape::line(r, stroke)
                }
            })
            .collect()
    }

    /// Draw the polyline `pts` (closed back to its start when `closed`).
    pub fn line(&self, painter: &Painter, pts: &[P], closed: bool, stroke: Stroke) {
        painter.extend(self.line_shapes(pts, closed, stroke));
    }

    /// Draw the line from `a` to `b`.
    pub fn segment(&self, painter: &Painter, a: P, b: P, stroke: Stroke) {
        if let Some((t0, t1)) = clip_seg(self.screen(a), self.screen(b), &self.clip) {
            let (sa, sb) = (self.screen(a), self.screen(b));
            painter.line_segment([to_pos(lerp(sa, sb, t0)), to_pos(lerp(sa, sb, t1))], stroke);
        }
    }

    /// The polyline `pts` dashed (`dash` on, `gap` off, screen points),
    /// cut to the canvas. The pattern is laid from the line's start, so it
    /// stays on the drawing while the view moves.
    pub fn dashed_shapes(&self, pts: &[P], closed: bool, stroke: Stroke, dash: f32, gap: f32) -> Vec<Shape> {
        let (dash, gap) = (f64::from(dash.max(0.1)), f64::from(gap.max(0.0)));
        let period = dash + gap;
        let mut sp: Vec<[f64; 2]> = pts.iter().map(|&p| self.screen(p)).filter(|s| s[0].is_finite() && s[1].is_finite()).collect();
        if closed && sp.len() > 2 && sp[0] != sp[sp.len() - 1] {
            sp.push(sp[0]);
        }
        let mut out = vec![];
        let mut along = 0.0;
        for w in sp.windows(2) {
            let len = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
            if len <= 0.0 {
                continue;
            }
            if let Some((t0, t1)) = clip_seg(w[0], w[1], &self.clip) {
                let (u0, u1) = (along + t0 * len, along + t1 * len);
                let first = (u0 / period).floor() * period;
                // As many periods as the part on show holds, never more.
                let count = (((u1 - first) / period).ceil().max(0.0) as usize).min(MAX_DASHES.saturating_sub(out.len()));
                for k in 0..count {
                    let d0 = first + k as f64 * period;
                    let (e0, e1) = (d0.max(u0), (d0 + dash).min(u1));
                    if e1 > e0 {
                        let (a, b) = (lerp(w[0], w[1], (e0 - along) / len), lerp(w[0], w[1], (e1 - along) / len));
                        out.push(Shape::line_segment([to_pos(a), to_pos(b)], stroke));
                    }
                }
            }
            along += len;
        }
        out
    }

    /// Draw the polyline `pts` dashed; see `dashed_shapes`.
    pub fn dashed(&self, painter: &Painter, pts: &[P], closed: bool, stroke: Stroke, dash: f32, gap: f32) {
        painter.extend(self.dashed_shapes(pts, closed, stroke, dash, gap));
    }

    /// The convex polygon `pts`, cut to the canvas, on the screen.
    fn convex_screen(&self, pts: &[P]) -> Vec<Pos2> {
        let sp: Vec<[f64; 2]> = pts.iter().map(|&p| self.screen(p)).filter(|s| s[0].is_finite() && s[1].is_finite()).collect();
        if sp.iter().all(|&p| self.inside(p)) {
            return sp.into_iter().map(to_pos).collect();
        }
        clip_poly(sp, &self.clip).into_iter().map(to_pos).collect()
    }

    /// Draw the convex polygon `pts`, filled and edged.
    pub fn convex(&self, painter: &Painter, pts: &[P], fill: Color32, stroke: Stroke) {
        let s = self.convex_screen(pts);
        if s.len() >= 3 {
            painter.add(Shape::convex_polygon(s, fill, stroke));
        }
    }

    /// Add the triangle `t` to `mesh` in `col`, cut to the canvas.
    pub fn add_triangle(&self, mesh: &mut egui::Mesh, t: [P; 3], col: Color32) {
        let s = self.convex_screen(&t);
        if s.len() < 3 {
            return;
        }
        let base = mesh.vertices.len() as u32;
        for &q in &s {
            mesh.colored_vertex(q, col);
        }
        for k in 1..s.len() as u32 - 1 {
            mesh.add_triangle(base, base + k, base + k + 1);
        }
    }

    /// Draw the path `pts` as a band `width` mm wide with round ends and
    /// joins, as a beam of that width leaves it (only what shows).
    pub fn band(&self, painter: &Painter, pts: &[P], width: f64, col: Color32) {
        let r = width / 2.0;
        if !(r > 0.0) || pts.is_empty() {
            return;
        }
        for &v in pts {
            if self.sees([v[0] - r, v[1] - r, v[0] + r, v[1] + r], 1.0) {
                self.convex(painter, &self.circle_pts(v, r), col, Stroke::NONE);
            }
        }
        for w in pts.windows(2) {
            let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let len = dx.hypot(dy);
            if len <= 0.0 {
                continue;
            }
            let (nx, ny) = (-dy / len * r, dx / len * r);
            let quad = [[w[0][0] + nx, w[0][1] + ny], [w[1][0] + nx, w[1][1] + ny], [w[1][0] - nx, w[1][1] - ny], [w[0][0] - nx, w[0][1] - ny]];
            self.convex(painter, &quad, col, Stroke::NONE);
        }
    }

    /// The points round the circle of radius `r` (mm) about `c`, as fine as
    /// a curve drawn on the screen and fine only where it shows.
    pub fn circle_pts(&self, c: P, r: f64) -> Vec<P> {
        let win = self.window();
        let mut out = vec![[c[0] + r, c[1]]];
        arc_into(&mut out, c, r, r, 0.0, std::f64::consts::PI, self.ppm(), Some(&win));
        arc_into(&mut out, c, r, r, std::f64::consts::PI, std::f64::consts::PI, self.ppm(), Some(&win));
        out
    }
}

/// Add to `out` the points along the arc about `c` from angle `t0` turning
/// `sw` (radians, + anticlockwise), its radius going evenly from `ra` to
/// `rb`, without the first point: within SCREEN_SAG_PX of the curve at `ppm`
/// points per mm, and only as fine as that where it meets `win` (mm; the
/// rest as coarse chords, which stay outside `win`).
pub fn arc_into(out: &mut Vec<P>, c: P, ra: f64, rb: f64, t0: f64, sw: f64, ppm: f64, win: Option<&[f64; 4]>) {
    let r_px = ra.max(rb) * ppm;
    let step = if r_px > SCREEN_SAG_PX { 2.0 * (1.0 - SCREEN_SAG_PX / r_px).acos() } else { sw.abs().max(1e-9) };
    let at = |u: f64| -> P {
        let (r, ang) = (ra + (rb - ra) * u, t0 + sw * u);
        [c[0] + r * ang.cos(), c[1] + r * ang.sin()]
    };
    let Some(win) = win else {
        let n = ((sw.abs() / step.max(1e-6)).ceil() as usize).clamp(1, 512);
        out.extend((1..=n).map(|k| at(k as f64 / n as f64)));
        return;
    };
    // Halve the arc until each piece either misses the window (one chord)
    // or needs few enough points.
    let mut stack = vec![(0.0_f64, 1.0_f64)];
    let mut budget: usize = 1 << 16;
    while let Some((u0, u1)) = stack.pop() {
        let span = (u1 - u0) * sw.abs();
        let n = (span / step.max(1e-12)).ceil();
        let (a, b) = (at(u0), at(u1));
        let sag = ra.max(rb) * (1.0 - (span / 2.0).min(std::f64::consts::PI).cos()) + (rb - ra).abs() * (u1 - u0);
        let reach = sag + if span > std::f64::consts::PI { ra.max(rb) } else { 0.0 };
        let bx = [a[0].min(b[0]) - reach, a[1].min(b[1]) - reach, a[0].max(b[0]) + reach, a[1].max(b[1]) + reach];
        let meets = bx[0] <= win[2] && bx[2] >= win[0] && bx[1] <= win[3] && bx[3] >= win[1];
        if n <= 1.0 || !meets || budget == 0 {
            out.push(b);
        } else if n <= 64.0 {
            let n = n as usize;
            out.extend((1..=n).map(|k| at(u0 + (u1 - u0) * k as f64 / n as f64)));
            budget = budget.saturating_sub(n);
        } else {
            let m = (u0 + u1) / 2.0;
            // Last in, first out: the first half comes off first.
            stack.push((m, u1));
            stack.push((u0, m));
        }
    }
}

fn to_pos(s: [f64; 2]) -> Pos2 {
    Pos2::new(s[0] as f32, s[1] as f32)
}

fn lerp(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// [min x, min y, max x, max y] of the finite points; None with none.
pub fn bbox(pts: &[[f64; 2]]) -> Option<[f64; 4]> {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in pts.iter().filter(|p| p[0].is_finite() && p[1].is_finite()) {
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    }
    (b[0] <= b[2]).then_some(b)
}

fn grow(b: [f64; 4], by: f64) -> [f64; 4] {
    [b[0] - by, b[1] - by, b[2] + by, b[3] + by]
}

/// Screen points closer together than this are drawn as one (egui turns
/// three points in a row on one spot into a gap in the line).
const SAME_PX: f32 = 1e-3;

fn dedup(it: impl Iterator<Item = Pos2>) -> Vec<Pos2> {
    let mut v: Vec<Pos2> = Vec::new();
    for p in it {
        if v.last().is_none_or(|l| (*l - p).length() > SAME_PX) {
            v.push(p);
        }
    }
    v
}

/// The part of the segment a→b inside the box (Liang–Barsky), as
/// parameters t0 ≤ t1 along it.
fn clip_seg(a: [f64; 2], b: [f64; 2], c: &[f64; 4]) -> Option<(f64, f64)> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [(-dx, a[0] - c[0]), (dx, c[2] - a[0]), (-dy, a[1] - c[1]), (dy, c[3] - a[1])] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
        }
    }
    (t0 <= t1 && t0.is_finite() && t1.is_finite()).then_some((t0, t1))
}

/// The polygon cut to the box (Sutherland–Hodgman); a convex polygon stays
/// convex.
fn clip_poly(mut pts: Vec<[f64; 2]>, c: &[f64; 4]) -> Vec<[f64; 2]> {
    let edges: [(usize, f64, bool); 4] = [(0, c[0], true), (0, c[2], false), (1, c[1], true), (1, c[3], false)];
    for (axis, v, keep_above) in edges {
        if pts.len() < 3 {
            return vec![];
        }
        let ins = |p: &[f64; 2]| if keep_above { p[axis] >= v } else { p[axis] <= v };
        let mut out = Vec::with_capacity(pts.len() + 4);
        for k in 0..pts.len() {
            let (a, b) = (pts[k], pts[(k + 1) % pts.len()]);
            let (ia, ib) = (ins(&a), ins(&b));
            if ia {
                out.push(a);
            }
            if ia != ib {
                let t = (v - a[axis]) / (b[axis] - a[axis]);
                out.push(lerp(a, b, t));
            }
        }
        pts = out;
    }
    pts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas() -> Rect {
        Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(1200.0, 700.0))
    }

    #[test]
    fn a_point_goes_to_the_screen_and_back_exactly_at_any_zoom() {
        let r = canvas();
        for s in [0.4, 1e3, 1e6, 1e9] {
            let v = View { c: [2999.123456789, 1499.987654321], s };
            let m = v.map(r);
            let p = [v.c[0] + 300.0 / s, v.c[1] - 200.0 / s];
            let q = m.pt(p);
            assert!((q - (r.center() + Vec2::new(300.0, 200.0))).length() < 1e-3, "{s}: {q:?}");
            let back = m.world(q);
            assert!(((back[0] - p[0]) * s).abs() < 1e-3 && ((back[1] - p[1]) * s).abs() < 1e-3, "{s}");
            let w = v.to_w(r, q);
            assert!(((w[0] - p[0]) * s).abs() < 1e-3, "{s}");
        }
    }

    #[test]
    fn wheel_zoom_keeps_the_point_under_the_pointer_and_undoes_itself() {
        let r = canvas();
        let at = Pos2::new(900.0, 150.0);
        let mut v = View { c: [1500.0, 750.0], s: 0.4 };
        let under = v.to_w(r, at);
        let start = v;
        let mut steps = 0;
        while v.zoom_about(r, at, 1.127, 0.1) {
            steps += 1;
            let w = v.to_w(r, at);
            assert!(((w[0] - under[0]) * v.s).abs() < 0.01 && ((w[1] - under[1]) * v.s).abs() < 0.01, "drifted at {}", v.s);
        }
        // Stopped by V2: one more step would be narrower than 0.000001 mm.
        assert!(steps > 150);
        assert!(f64::from(r.height()) / v.s >= MIN_VIEW_MM && f64::from(r.height()) / (v.s * 1.127) < MIN_VIEW_MM);
        for _ in 0..steps {
            assert!(v.zoom_about(r, at, 1.0 / 1.127, 0.1));
        }
        assert!((v.s / start.s - 1.0).abs() < 1e-9 && (v.c[0] - start.c[0]).abs() < 1e-6 && (v.c[1] - start.c[1]).abs() < 1e-6, "{v:?}");
        // Zooming out stops at the floor.
        while v.zoom_about(r, at, 0.5, 0.12) {}
        assert_eq!(v.s, 0.12);
    }

    #[test]
    fn a_drag_moves_the_view_by_the_drag_at_any_zoom() {
        let r = canvas();
        for s in [1.0, 1e5, 1e9] {
            let mut v = View { c: [3000.0, 1500.0], s };
            let before = v.map(r).pt([3000.0, 1500.0]);
            v.pan(Vec2::new(1.0, -0.5));
            let after = v.map(r).pt([3000.0, 1500.0]);
            assert!((after - before - Vec2::new(1.0, -0.5)).length() < 1e-3, "{s}: {:?}", after - before);
        }
    }

    #[test]
    fn a_zoom_window_under_v2_is_refused() {
        let r = canvas();
        // The view it would make, not the box, is held to V2: a thin box
        // frames its length.
        assert!(View::frame(r, [10.0, 10.0, 10.0 + 5e-7, 10.0 + 5e-7], Vec2::ZERO, 0.0).is_none());
        assert!(View::frame(r, [10.0, 10.0, 10.0, 10.0], Vec2::ZERO, 0.0).is_none());
        assert!(View::frame(r, [10.0, 10.0, 10.0 + 5e-7, 11.0], Vec2::ZERO, 0.0).is_some());
        let v = View::frame(r, [10.0, 10.0, 10.0 + 2e-6, 10.0 + 1e-6], Vec2::ZERO, 0.0).unwrap();
        assert!((v.c[0] - (10.0 + 1e-6)).abs() < 1e-12 && v.s <= View::max_s(r));
        // Nor does it zoom out past the floor.
        assert_eq!(View::frame(r, [0.0, 0.0, 1e6, 1e6], Vec2::ZERO, 0.25).unwrap().s, 0.25);
    }

    #[test]
    fn a_relative_view_reads_like_the_old_zoom_and_pan() {
        let fit = View { c: [100.0, 50.0], s: 2.0 };
        let r = canvas();
        let v = ViewState::Rel { zoom: 2.0, pan: [40.0, -10.0], at: None }.resolve(fit, r);
        // The fitted centre sits 40 px right and 10 px up of the middle.
        assert_eq!(v.s, 4.0);
        assert!((v.c[0] - 90.0).abs() < 1e-12 && (v.c[1] - 47.5).abs() < 1e-12);
        // Centred on a point, at a deep zoom: exactly there.
        let v = ViewState::Fit.rel(Some(1e8), None).centred([12.345678, -0.000123]).resolve(fit, r);
        assert_eq!((v.c, v.s), ([12.345678, -0.000123], 2e8));
        // A zoom asked past V2 stops there.
        assert_eq!(ViewState::Fit.rel(Some(1e30), None).resolve(fit, r).s, View::max_s(r));
    }

    #[test]
    fn a_long_line_through_the_view_is_cut_and_stays_true() {
        let r = canvas();
        let v = View { c: [1500.0, 750.0], s: 1e9 };
        let m = v.map(r);
        // A sheet-long diagonal through the middle of the view.
        let (a, b) = ([0.0, 0.0], [3000.0, 1500.0]);
        let runs = m.runs(&[a, b], false);
        assert_eq!(runs.len(), 1);
        for q in &runs[0] {
            assert!(q.x.abs() < 2000.0 && q.y.abs() < 2000.0, "{q:?}");
            // Each end is on the true line: y - cy = (x - cx) / 2 in screen terms, flipped.
            let (dx, dy) = (q.x - r.center().x, q.y - r.center().y);
            assert!((dy + dx / 2.0).abs() < 0.01, "{dx} {dy}");
        }
        // A line that misses the view draws nothing.
        assert!(m.runs(&[[0.0, 0.0], [1000.0, 0.0]], false).is_empty());
        // A closed ring wholly on show comes back closed.
        let m0 = View { c: [0.0, 0.0], s: 10.0 }.map(r);
        let ring = m0.line_shapes(&[[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]], true, Stroke::new(1.0, Color32::WHITE));
        assert_eq!(ring.len(), 1);
    }

    #[test]
    fn dashes_are_only_drawn_where_they_show() {
        let r = canvas();
        let line = [[0.0, 750.0], [3000.0, 750.0]];
        let starts = |cx: f64| -> Vec<f32> {
            let m = View { c: [cx, 750.0], s: 1e9 }.map(r);
            m.dashed_shapes(&line, false, Stroke::new(1.0, Color32::WHITE), 4.0, 4.0)
                .iter()
                .map(|d| match d {
                    Shape::LineSegment { points, .. } => points[0].x,
                    _ => unreachable!(),
                })
                .collect()
        };
        let d = starts(1500.0);
        // About the canvas width plus margins over 8 points.
        assert!(d.len() > 100 && d.len() < 200, "{}", d.len());
        // The pattern sits on the drawing: inside the canvas every dash
        // starts on the same 8-point beat, wherever the view is.
        for cx in [1500.0, 1500.0 + 3.0 / 1e9, 1234.5678] {
            let d = starts(cx);
            let inner: Vec<f32> = d.iter().copied().filter(|x| *x > r.min.x + 10.0 && *x < r.max.x - 10.0).collect();
            let beat = |x: f32| (x - inner[0]).rem_euclid(8.0);
            assert!(inner.iter().all(|&x| beat(x) < 0.01 || beat(x) > 7.99), "{cx}");
        }
        let (a, b) = (starts(1500.0), starts(1500.0 + 3.0 / 1e9));
        let ia = a.iter().copied().find(|x| *x > r.center().x).unwrap();
        let ib = b.iter().copied().find(|x| *x > r.center().x - 3.0).unwrap();
        assert!((ia - 3.0 - ib).abs() < 0.01, "{ia} {ib}");
    }

    #[test]
    fn a_fill_is_cut_to_the_canvas() {
        let r = canvas();
        let m = View { c: [10.0, 10.0], s: 1e6 }.map(r);
        let sq = [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]];
        let s = m.convex_screen(&sq);
        assert!(s.len() >= 4);
        for q in s {
            assert!(q.x >= r.min.x - 65.0 && q.x <= r.max.x + 65.0 && q.y >= r.min.y - 65.0 && q.y <= r.max.y + 65.0);
        }
    }

    #[test]
    fn a_placed_part_maps_like_its_placement_then_the_view() {
        let r = canvas();
        let v = View { c: [2500.0, 1200.0], s: 3e5 };
        let m = v.map(r);
        let place = |p: P| -> P {
            let (s, c) = 30f64.to_radians().sin_cos();
            [2400.0 + p[0] * c - p[1] * s, 1100.0 + p[0] * s + p[1] * c]
        };
        let mp = m.then(place);
        let p = [130.0, 30.0];
        let (a, b) = (mp.screen(p), m.screen(place(p)));
        assert!((a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3, "{a:?} {b:?}");
        // A point of the part on show goes to the screen and back exactly.
        let (s, c) = 30f64.to_radians().sin_cos();
        let d = [2500.0 + 100.0 / 3e5 - 2400.0, 1200.0 - 50.0 / 3e5 - 1100.0];
        let p = [d[0] * c + d[1] * s, -d[0] * s + d[1] * c];
        let q = mp.pt(p);
        assert!((q - (r.center() + Vec2::new(100.0, 50.0))).length() < 1e-3, "{q:?}");
        let back = mp.world(q);
        assert!(((back[0] - p[0]) * 3e5).abs() < 0.01 && ((back[1] - p[1]) * 3e5).abs() < 0.01);
        assert!((mp.ppm() - 3e5).abs() < 1e-3);
    }

    #[test]
    fn an_arc_is_only_cut_fine_where_it_shows() {
        let r = canvas();
        // Deep in on the edge of a 100 mm disc: few points, true where they show.
        let m = View { c: [50.0, 0.0], s: 1e9 }.map(r);
        let pts = m.circle_pts([0.0, 0.0], 50.0);
        assert!(pts.len() < 1000, "{}", pts.len());
        let shown: Vec<&[P]> = pts.windows(2).filter(|w| m.sees([w[0][0], w[0][1], w[0][0], w[0][1]], 0.0)).collect();
        assert!(!shown.is_empty());
        for w in shown {
            let mid = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
            assert!((50.0 - mid[0].hypot(mid[1])) * 1e9 < 0.3);
        }
        // A small circle wholly on show is round all the way.
        let m = View { c: [0.0, 0.0], s: 1e5 }.map(r);
        let pts = m.circle_pts([0.0, 0.0], 0.002);
        assert!(pts.len() > 50);
        for w in pts.windows(2) {
            let mid = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
            assert!((0.002 - mid[0].hypot(mid[1])) * 1e5 < 0.3);
        }
    }

    #[test]
    fn the_zoom_label_stays_short() {
        assert_eq!(zoom_label(0.3), "30%");
        assert_eq!(zoom_label(40.0), "4000%");
        assert_eq!(zoom_label(99.99), "9999%");
        assert_eq!(zoom_label(100.0), "10k%");
        assert_eq!(zoom_label(346.0), "35k%");
        assert_eq!(zoom_label(34_000.0), "3.4M%");
        assert_eq!(zoom_label(3e9), "300G%");
        for z in [1.0, 77.7, 1234.5, 9.99e6, 5e12] {
            assert!(zoom_label(z).chars().count() <= 5, "{}", zoom_label(z));
        }
    }

    #[test]
    fn readouts_gain_decimals_as_the_view_zooms_in() {
        assert_eq!(readout_dp(0.4, 2), 2);
        assert_eq!(readout_dp(15.0, 2), 2);
        assert_eq!(readout_dp(5e3, 2), 4);
        assert_eq!(readout_dp(1e9, 2), 7);
        assert_eq!(readout_dp(50.0, 3), 3);
    }
}
