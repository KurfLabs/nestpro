//! Drawing a sheet or a part without a window, to PNG (tiny-skia) or SVG, so
//! an agent can look at its work: parts with their numbers, cut path, leads,
//! micro-joints, cut order, cut/remnant lines; for a part, its numbered
//! elements (the numbers `lead-at` and `joint-at` take).

use super::*;
use std::fmt::Write as _;

type Rgba = [u8; 4];

enum Prim {
    /// Filled area; several rings with the even-odd rule (outline + holes).
    Fill { rings: Vec<Vec<P>>, color: Rgba },
    /// A line in mm; `px` wide on the image.
    Line { pts: Vec<P>, closed: bool, color: Rgba, px: f32, dash: bool },
    Dot { at: P, px: f32, color: Rgba },
}

/// A drawing in mm, Y up.
pub struct Scene {
    min: P,
    max: P,
    prims: Vec<Prim>,
    /// Pixels per mm, fixed when the image size is chosen (texts need it).
    scale: f64,
    pad: f64,
}

const BG: Rgba = [255, 255, 255, 255];
const SHEET: Rgba = [226, 232, 240, 255];
const EDGE: Rgba = [71, 85, 105, 255];
const INK: Rgba = [15, 23, 42, 255];
const LEAD: Rgba = [22, 163, 74, 255];
const EXIT: Rgba = [76, 84, 200, 255];
const CUT: Rgba = [220, 38, 38, 255];
const RAPID: Rgba = [37, 99, 235, 160];
const JOINT: Rgba = [234, 179, 8, 255];
const CUTLINE: Rgba = [192, 38, 211, 255];
const REMNANT: Rgba = [134, 239, 172, 120];
const MARK: Rgba = [8, 145, 178, 255];
const ELEM: Rgba = [29, 78, 216, 255];
/// No cut contours and Bend lines (CS3): drawn, never machined.
const NO_CUT: Rgba = [148, 163, 184, 255];
const BEND: Rgba = [147, 51, 234, 255];

/// A part's No cut contours (thin) and Bend lines (dashed), each point taken
/// through `map` (CS3), and its open lines cut through as its edges (CS9).
fn draw_shown_only(sc: &mut Scene, part: &nest::Part, map: impl Fn(P) -> P) {
    let Some(c) = &part.custom else { return };
    for k in crate::dxf::open_cuts(&c.contours) {
        sc.line(c.contours[k].pts.iter().map(|&q| map(q)).collect(), false, EDGE, 1.0);
    }
    for shown in c.shown_only() {
        let pts: Vec<P> = shown.path().into_iter().map(&map).collect();
        if shown.state == crate::dxf::ContourState::BendLine {
            sc.dashed(pts, BEND, 1.2);
        } else {
            sc.line(pts, false, NO_CUT, 0.8);
        }
    }
}

fn part_rgba(color: usize, a: u8) -> Rgba {
    let (r, g, b) = crate::ui_parts::PALETTE[color % crate::ui_parts::PALETTE.len()];
    [r, g, b, a]
}

impl Scene {
    fn new(min: P, max: P, width_px: u32) -> Scene {
        let pad = 24.0;
        let w = (max[0] - min[0]).max(1.0);
        let scale = (width_px as f64 - 2.0 * pad).max(50.0) / w;
        Scene { min, max, prims: vec![], scale, pad }
    }

    fn size_px(&self) -> (u32, u32) {
        let w = (self.max[0] - self.min[0]) * self.scale + 2.0 * self.pad;
        let h = (self.max[1] - self.min[1]) * self.scale + 2.0 * self.pad;
        (w.ceil().max(16.0) as u32, h.ceil().max(16.0) as u32)
    }

    fn to_px(&self, p: P) -> (f32, f32) {
        (((p[0] - self.min[0]) * self.scale + self.pad) as f32, ((self.max[1] - p[1]) * self.scale + self.pad) as f32)
    }

    fn fill(&mut self, rings: Vec<Vec<P>>, color: Rgba) {
        self.prims.push(Prim::Fill { rings, color });
    }
    fn line(&mut self, pts: Vec<P>, closed: bool, color: Rgba, px: f32) {
        self.prims.push(Prim::Line { pts, closed, color, px, dash: false });
    }
    fn dashed(&mut self, pts: Vec<P>, color: Rgba, px: f32) {
        self.prims.push(Prim::Line { pts, closed: false, color, px, dash: true });
    }
    fn dot(&mut self, at: P, px: f32, color: Rgba) {
        self.prims.push(Prim::Dot { at, px, color });
    }

    /// Text centred on `at`, `px` pixels high (the app's stroke font).
    fn label(&mut self, text: &str, at: P, px: f64, color: Rgba) {
        let h = px / self.scale;
        let w = crate::font::width(text, h);
        let start = [at[0] - w / 2.0, at[1] - h / 2.0];
        let lw = (px / 7.0).clamp(1.0, 3.0) as f32;
        // A white halo first so numbers read on top of the parts.
        for s in crate::font::strokes(text, start, h, 0.0) {
            self.line(s, false, [255, 255, 255, 220], lw + 2.5);
        }
        for s in crate::font::strokes(text, start, h, 0.0) {
            self.line(s, false, color, lw);
        }
    }

    /// Whether `png` can make the picture at this size: its only refusal
    /// ("image too large"), without drawing it.
    pub fn png_fits(&self) -> Result<(), String> {
        let (w, h) = self.size_px();
        tiny_skia::Pixmap::new(w, h).map(drop).ok_or_else(|| "image too large".to_string())
    }

    pub fn png(&self) -> Result<Vec<u8>, String> {
        use tiny_skia::*;
        let (w, h) = self.size_px();
        let mut pm = Pixmap::new(w, h).ok_or("image too large")?;
        pm.fill(Color::from_rgba8(BG[0], BG[1], BG[2], BG[3]));
        let paint = |c: Rgba| {
            let mut p = Paint::default();
            p.set_color_rgba8(c[0], c[1], c[2], c[3]);
            p.anti_alias = true;
            p
        };
        let path_of = |rings: &[Vec<P>], closed: bool| -> Option<tiny_skia::Path> {
            let mut pb = PathBuilder::new();
            for r in rings {
                for (i, &q) in r.iter().enumerate() {
                    let (x, y) = self.to_px(q);
                    if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
                }
                if closed {
                    pb.close();
                }
            }
            pb.finish()
        };
        for pr in &self.prims {
            match pr {
                Prim::Fill { rings, color } => {
                    if let Some(p) = path_of(rings, true) {
                        pm.fill_path(&p, &paint(*color), FillRule::EvenOdd, Transform::identity(), None);
                    }
                }
                Prim::Line { pts, closed, color, px, dash } => {
                    if pts.len() < 2 {
                        continue;
                    }
                    if let Some(p) = path_of(std::slice::from_ref(pts), *closed) {
                        let mut st = Stroke { width: *px, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
                        if *dash {
                            st.dash = StrokeDash::new(vec![6.0, 5.0], 0.0);
                        }
                        pm.stroke_path(&p, &paint(*color), &st, Transform::identity(), None);
                    }
                }
                Prim::Dot { at, px, color } => {
                    let (x, y) = self.to_px(*at);
                    if let Some(p) = PathBuilder::from_circle(x, y, *px) {
                        pm.fill_path(&p, &paint(*color), FillRule::Winding, Transform::identity(), None);
                    }
                }
            }
        }
        pm.encode_png().map_err(|e| e.to_string())
    }

    pub fn svg(&self) -> String {
        let (w, h) = self.size_px();
        // `attr="rgb(…)" attr-opacity="…"`
        let col = |attr: &str, c: Rgba| format!("{attr}=\"rgb({},{},{})\" {attr}-opacity=\"{:.3}\"", c[0], c[1], c[2], c[3] as f64 / 255.0);
        let mut s = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n<rect width=\"100%\" height=\"100%\" fill=\"white\"/>\n");
        let d = |pts: &[P], closed: bool| {
            let mut t = String::new();
            for (i, &q) in pts.iter().enumerate() {
                let (x, y) = self.to_px(q);
                let _ = write!(t, "{}{x:.1},{y:.1} ", if i == 0 { "M" } else { "L" });
            }
            if closed {
                t.push('Z');
            }
            t
        };
        for pr in &self.prims {
            match pr {
                Prim::Fill { rings, color } => {
                    let path: String = rings.iter().map(|r| d(r, true)).collect();
                    let _ = writeln!(s, "<path d=\"{path}\" fill-rule=\"evenodd\" {}/>", col("fill", *color));
                }
                Prim::Line { pts, closed, color, px, dash } => {
                    let _ = writeln!(
                        s,
                        "<path d=\"{}\" fill=\"none\" {} stroke-width=\"{px}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"{}/>",
                        d(pts, *closed),
                        col("stroke", *color),
                        if *dash { " stroke-dasharray=\"6 5\"" } else { "" }
                    );
                }
                Prim::Dot { at, px, color } => {
                    let (x, y) = self.to_px(*at);
                    let _ = writeln!(s, "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"{px}\" {}/>", col("fill", *color));
                }
            }
        }
        s.push_str("</svg>\n");
        s
    }
}

/// `c` as it looks printed over `under`.
fn flat(c: Rgba, under: Rgba) -> [u8; 3] {
    let a = c[3] as f32 / 255.0;
    std::array::from_fn(|i| (c[i] as f32 * a + under[i] as f32 * (1.0 - a)).round() as u8)
}

impl Scene {
    /// NP2: the drawing as lines and areas on a PDF page, its top left corner
    /// at `x`, `y`; a pixel of the drawing is a point of the page.
    fn print(&self, page: &mut super::pdf::Page<'_>, x: f32, y: f32) {
        let at = |pts: &[P]| -> Vec<[f32; 2]> {
            pts.iter()
                .map(|&p| {
                    let (u, v) = self.to_px(p);
                    [x + u, y + v]
                })
                .collect()
        };
        for pr in &self.prims {
            match pr {
                Prim::Fill { rings, color } => page.area(&rings.iter().map(|r| at(r)).collect::<Vec<_>>(), flat(*color, SHEET)),
                Prim::Line { pts, closed, color, px, dash } => page.stroke(&at(pts), *closed, dash.then_some([4.0, 3.0]), *px, flat(*color, BG)),
                Prim::Dot { at: p, px, color } => {
                    let c = at(&[*p]);
                    page.stroke(&[c[0], c[0]], false, None, px * 2.0, flat(*color, BG));
                }
            }
        }
    }
}

/// Cut path of a plan: lead-ins, contours, joints, rapids between them, and
/// (when there aren't too many) the cut order next to each pierce.
fn draw_plan(sc: &mut Scene, plan: &SheetPlan, numbers: bool) {
    let mut at: Option<P> = None;
    let order = numbers && plan.contours.len() <= 400;
    for (k, c) in plan.contours.iter().enumerate() {
        if let Some(prev) = at {
            sc.dashed(vec![prev, c.lead_in], RAPID, 1.0);
        }
        if c.punch.is_none() {
            sc.line(c.points.clone(), true, CUT, 1.2);
        }
        if c.lead_path.len() >= 2 {
            sc.line(c.lead_path.clone(), false, LEAD, 2.0);
        }
        if c.lead_out_path.len() >= 2 {
            sc.line(c.lead_out_path.clone(), false, EXIT, 2.0);
        }
        sc.dot(c.lead_in, 2.5, LEAD);
        for (a, b) in &c.joints {
            let m = cnc::point_at(&c.points, (a + b) / 2.0);
            sc.dot(m, 3.5, JOINT);
        }
        for (o, i) in &c.joint_leads {
            sc.line(o.clone(), false, LEAD, 1.2);
            sc.line(i.clone(), false, LEAD, 1.2);
        }
        if order {
            let p = c.lead_in;
            sc.label(&(k + 1).to_string(), [p[0], p[1] + 9.0 / sc.scale], 9.0, LEAD);
        }
        at = Some(if c.punch.is_some() { c.punch.as_ref().and_then(|p| p.hits.last().copied()).unwrap_or(c.lead_in) } else { cnc::beam_end(c) });
    }
    // Marks in their own colour; an open line cut through (CS9) as a cut.
    for m in &plan.paths {
        sc.line(m.pts.clone(), false, if m.cut.is_some() { CUT } else { MARK }, 1.2);
    }
}

/// Sheet `k` itself, its edge `px` wide, and the remnants its lines cut off.
fn draw_sheet(sc: &mut Scene, job: &JobFile, k: usize, px: f32) {
    let f = job.format(k);
    // A remnant sheet shows its own shape; the rest of its box stays blank.
    let outline = crate::remnant::sheet_outline(&f);
    sc.fill(std::iter::once(outline.outer.clone()).chain(outline.holes.iter().cloned()).collect(), SHEET);
    for r in super::remnant_pieces(&job.parts, &job.sheets[k], &f, job.cuts(k), crate::kerf::kerf_mm(&job.spec_at(k))) {
        sc.fill(std::iter::once(r.outer).chain(r.holes).collect(), REMNANT);
    }
    for ring in std::iter::once(&outline.outer).chain(outline.holes.iter()) {
        sc.line(ring.clone(), true, EDGE, px);
    }
}

/// The parts on sheet `k` in their colours, as strong as `a`, their
/// outlines `px` wide.
fn draw_parts(sc: &mut Scene, job: &JobFile, k: usize, a: u8, px: f32) {
    for pl in &job.sheets[k] {
        let (o, holes) = nest::placed_shape(&job.parts, pl);
        sc.fill(std::iter::once(o.clone()).chain(holes.iter().cloned()).collect(), part_rgba(job.parts[pl.part].color, a));
        sc.line(o, true, INK, px);
        for h in holes {
            sc.line(h, true, INK, 0.8 * px);
        }
        draw_shown_only(sc, &job.parts[pl.part], |q| pl.map(q));
    }
}

/// NP2: a spot on the part's own material, never in one of its holes (where
/// another part may sit), far from its edges and near its middle; and its
/// distance from the nearest edge. In part coordinates.
fn roomiest(g: &nest::Geo) -> (P, f64) {
    const STEPS: usize = 24;
    let (min, max) = g.outline.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(a, b), p| ([a[0].min(p[0]), a[1].min(p[1])], [b[0].max(p[0]), b[1].max(p[1])]));
    let mid = [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0];
    let mut best = (mid, 0.0);
    let mut score = f64::MIN;
    for i in 1..STEPS {
        for j in 1..STEPS {
            let t = |a: usize, n: usize| min[a] + (max[a] - min[a]) * n as f64 / STEPS as f64;
            let p = [t(0, i), t(1, j)];
            if !nest::point_in_poly(&g.outline, p) || g.holes.iter().any(|h| nest::point_in_poly(h, p)) {
                continue;
            }
            let room = std::iter::once(&g.outline).chain(&g.holes).map(|r| ring_distance(r, p)).fold(f64::MAX, f64::min);
            let s = room - 0.05 * (p[0] - mid[0]).hypot(p[1] - mid[1]);
            if s > score {
                (score, best) = (s, (p, room));
            }
        }
    }
    best
}

fn ring_distance(ring: &[P], p: P) -> f64 {
    (0..ring.len()).map(|i| nest::seg_dist(p, ring[i], ring[(i + 1) % ring.len()])).fold(f64::MAX, f64::min)
}

/// NP2: sheet `k` for the nest report, as large as fits in `room` (points):
/// the sheet, its remnants, cut-off lines and parts.
pub(super) struct ReportPicture {
    scene: Scene,
    pub size: [f32; 2],
    /// Per part on the sheet, in its order: where its number goes, and how
    /// far that is from the part's nearest edge.
    pub parts: Vec<([f32; 2], f32)>,
}

impl ReportPicture {
    pub fn new(job: &JobFile, k: usize, room: [f32; 2]) -> Self {
        const PAD: f64 = 1.0;
        let f = job.format(k);
        let scale = ((room[0] as f64 - 2.0 * PAD) / f.w.max(1.0)).min((room[1] as f64 - 2.0 * PAD) / f.h.max(1.0));
        let mut sc = Scene { min: [0.0, 0.0], max: [f.w, f.h], prims: vec![], scale, pad: PAD };
        draw_sheet(&mut sc, job, k, 1.0);
        draw_parts(&mut sc, job, k, 105, 0.5);
        for l in job.cuts(k) {
            sc.line(l.pts.clone(), false, CUTLINE, 1.2);
        }
        let mut spots = std::collections::BTreeMap::new();
        let parts = job.sheets[k]
            .iter()
            .map(|pl| {
                let (at, room) = *spots.entry(pl.part).or_insert_with(|| roomiest(&job.parts[pl.part].geometry()));
                let (x, y) = sc.to_px(pl.map(at));
                ([x, y], (room * scale) as f32)
            })
            .collect();
        Self { size: [(f.w * scale + 2.0 * PAD) as f32, (f.h * scale + 2.0 * PAD) as f32], scene: sc, parts }
    }

    pub fn print(&self, page: &mut super::pdf::Page<'_>, x: f32, y: f32) {
        self.scene.print(page, x, y);
    }
}

/// One sheet: parts filled in their colours with #numbers, cut lines, the
/// remnant shaded, and (with `path`) the cut path (that sheet's plan only,
/// from `plans`).
pub fn sheet_scene(job: &JobFile, k: usize, width_px: u32, path: bool, plans: &super::planmemo::PlanMemo) -> Result<Scene, String> {
    let sheet = job.sheets.get(k).ok_or_else(|| format!("there is no sheet {} (the job has {})", k + 1, job.sheets.len()))?;
    let f = job.format(k);
    let spec = &job.spec_at(k);
    let mut sc = Scene::new([0.0, 0.0], [spec.w, spec.h], width_px);
    draw_sheet(&mut sc, job, k, 1.5);
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64| vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    if spec.margin > 0.0 && f.outline.is_none() {
        let m = spec.margin;
        let mut r = rect(m, m, spec.w - m, spec.h - m);
        r.push([m, m]);
        sc.dashed(r, [148, 163, 184, 255], 0.8);
    }
    draw_parts(&mut sc, job, k, 200, 1.0);
    if path {
        draw_plan(&mut sc, &plans.plan_of(job, k), true);
    }
    for (i, pl) in sheet.iter().enumerate() {
        let px = (pl.w.min(pl.h) * sc.scale * 0.35).clamp(10.0, 22.0);
        sc.label(&format!("#{}", i + 1), [pl.x + pl.w / 2.0, pl.y + pl.h / 2.0], px, INK);
    }
    for l in job.cuts(k) {
        sc.line(l.pts.clone(), false, CUTLINE, 2.5);
    }
    if !f.stock_ref.is_empty() {
        let what = if f.remnant { "remnant" } else { "stock sheet" };
        sc.label(&format!("{what} {}", f.stock_ref), [spec.w / 2.0, spec.h - 14.0 / sc.scale], 14.0, EDGE);
    }
    Ok(sc)
}

/// How `render` looks at a sheet's run in 3D (SM5–SM9).
#[derive(Clone, Copy, Debug)]
pub struct RunView {
    /// Seconds into the run (none: its end).
    pub at: Option<f64>,
    /// Degrees round, and above the plate.
    pub turn: f64,
    pub above: f64,
    /// mm of the plate across the picture, round the head (none: all of it).
    pub across: Option<f64>,
    pub lift: bool,
    pub glass: bool,
}

/// SM5–SM9: a sheet's cutting run in 3D at a moment, and that moment in words
/// and as data.
pub fn run_scene(job: &JobFile, k: usize, width_px: u32, v: RunView, plans: &super::planmemo::PlanMemo) -> Result<(Scene, String, serde_json::Value), String> {
    use super::cut3d::{self, Draw};
    let sheet = job.sheets.get(k).ok_or_else(|| format!("there is no sheet {} (the job has {})", k + 1, job.sheets.len()))?;
    let plan = plans.plan_of(job, k);
    let names: Vec<String> = sheet.iter().map(|p| job.parts[p.part].name.clone()).collect();
    let ops = crate::sheetsim::ops(&plan, &names);
    let m = cut3d::Model::of(&plan, &ops, sheet, &job.parts, &job.format(k), &job.spec_at(k));
    let total = m.total();
    let t = v.at.unwrap_or(total);
    if !t.is_finite() || t < 0.0 {
        return Err(format!("run= is seconds into the sheet's cutting run: 0 to {total:.1} for sheet {}.", k + 1));
    }
    let t = t.min(total);
    let now = m.at(t).ok_or_else(|| format!("sheet {} has nothing to cut. Nest parts on it first.", k + 1))?;
    let cam = cut3d::camera(v.turn, v.above);
    // The whole plate, or a stretch of it round the head.
    let ([lo, hi], pad) = match v.across {
        Some(a) => {
            let c = cut3d::flat(&cam, now.jet.at);
            // The head stands above the point it cuts.
            ([[c[0] - a / 2.0, c[1] - a * 0.28], [c[0] + a / 2.0, c[1] + a * 0.38]], 0.0)
        }
        None => (m.extent(&cam), 24.0),
    };
    let mut sc = Scene::new(lo, hi, width_px);
    if pad == 0.0 {
        (sc.pad, sc.scale) = (0.0, f64::from(width_px) / (hi[0] - lo[0]));
    } else {
        // Room for the head over the plate's far edge.
        sc.max[1] += 90.0 / sc.scale;
    }
    let view = cut3d::View { cam, zoom: sc.scale, lift: v.lift, glass: v.glass, night: false };
    for d in cut3d::picture(&m, t, &view) {
        match d {
            Draw::Area { rings, rgba, .. } => sc.fill(rings, rgba),
            Draw::Faces(list) => {
                for (q, c) in list {
                    let ring = q.to_vec();
                    // The same colour round its edge hides the seams between faces.
                    if c[3] == 255 {
                        sc.line(ring.clone(), true, c, 0.6);
                    }
                    sc.fill(vec![ring], c);
                }
            }
            Draw::Line { pts, closed, rgba, px } => sc.line(pts, closed, rgba, px),
            Draw::Dashed { pts, rgba, px } => sc.dashed(pts, rgba, px),
            Draw::Dot { at, px, rgba } => sc.dot(at, px, rgba),
            Draw::Solids(f, 255) => solid_faces(&mut sc, &f),
            Draw::Solids(f, a) => {
                for f in f {
                    sc.fill(vec![f.pts.clone()], [f.rgb[0], f.rgb[1], f.rgb[2], a]);
                    if let Some(e) = f.edge {
                        sc.line(f.pts, true, [e[0], e[1], e[2], a], 1.0);
                    }
                }
            }
        }
    }
    let (step, done, free) = (&ops[now.op], crate::sheetsim::contours_done(&ops, plan.contours.len(), t), m.parts_free(t));
    let lean = now.jet.tilt();
    let leaning = if lean > 0.05 { format!(", head leaning {lean:.1}°") } else { String::new() };
    let said = format!(
        "sheet {} in 3D at {t:.1} s of its {total:.1} s run: {} at X {:.2} Y {:.2}{leaning}. {done} of {} contours cut, {free} of {} parts free",
        k + 1, step.label, now.jet.at[0], now.jet.at[1], plan.contours.len(), sheet.len()
    );
    let data = serde_json::json!({
        "sheet": k + 1, "seconds": t, "total_seconds": total, "step": step.label, "x": now.jet.at[0], "y": now.jet.at[1],
        "lean_deg": lean, "contours_cut": done, "contours": plan.contours.len(), "parts_free": free, "beveled": m.tilts(),
    });
    Ok((sc, said, data))
}

/// One part at its own origin: outline, holes, numbered elements, texts and
/// (with `path`) its leads, joints and cut order.
pub fn part_scene(job: &JobFile, i: usize, width_px: u32, path: bool) -> Scene {
    let p = &job.parts[i];
    let (w, h) = p.bbox();
    let m = (w.max(h) * 0.06).max(4.0);
    let mut sc = Scene::new([-m, -m], [w + m, h + m], width_px);
    let g = p.geometry();
    sc.fill(std::iter::once(g.outline.clone()).chain(g.holes.iter().cloned()).collect(), part_rgba(p.color, 90));
    sc.line(g.outline.clone(), true, INK, 1.5);
    for hh in &g.holes {
        sc.line(hh.clone(), true, INK, 1.2);
    }
    draw_shown_only(&mut sc, p, |q| q);
    for t in &p.texts {
        let col = if t.kind.machined() { MARK } else { [100, 116, 139, 255] };
        for s in t.strokes(&t.text) {
            sc.line(s, false, col, 1.0);
        }
    }
    if path {
        let plan = cnc::plan_part(&job.parts, i, &job.spec);
        draw_plan(&mut sc, &plan, false);
    }
    for (k, e) in nest::elements_of(&g).iter().enumerate() {
        let mid = e.midpoint();
        sc.dot(mid, 2.5, ELEM);
        sc.label(&(k + 1).to_string(), mid, 12.0, ELEM);
    }
    sc
}

/// How a tube part is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TubeView {
    /// From the front, above and left: Top, Side and the left end.
    Front,
    /// From behind, below and right: Bottom, Other side and the right end.
    Back,
    /// True end view, looking towards the start of the bar.
    End,
    /// TU883. The selected surface, feature number counted from zero.
    Feature(usize),
    /// Each face laid out flat, one above the other.
    Unrolled,
}

impl TubeView {
    pub fn parse(s: Option<&str>) -> Result<TubeView, String> {
        match s.map(|s| s.trim().to_lowercase()).as_deref() {
            None | Some("front") | Some("3d") => Ok(TubeView::Front),
            Some("back") => Ok(TubeView::Back),
            Some("end") => Ok(TubeView::End),
            Some("unrolled") | Some("flat") => Ok(TubeView::Unrolled),
            Some(o) => Err(format!("view: '{o}' isn't one of front, back, end, unrolled")),
        }
    }
    pub fn says(self, open: bool) -> &'static str {
        match self {
            TubeView::End => "from the right end, Y right and Z up",
            TubeView::Front if open => "from above the left end",
            TubeView::Back if open => "from below the right end",
            TubeView::Front => "from the front: Top, Side and the left end",
            TubeView::Back => "from the back: Bottom, Other side and the right end",
            TubeView::Feature(_) => "looking at the selected wall",
            TubeView::Unrolled => "its faces laid out flat",
        }
    }
}

/// The tube's grey, its inside, its ends and a cut-out.
const TUBE_OUTER: [f64; 3] = [178.0, 186.0, 198.0];
const TUBE_INNER: [f64; 3] = [118.0, 126.0, 138.0];
const TUBE_END: [f64; 3] = [150.0, 158.0, 170.0];
const TUBE_HOLE: Rgba = [30, 33, 40, 255];
const TUBE_BAND: Rgba = [226, 232, 240, 255];

/// The cutting run's colours (TU15, TU16): a cut made, the trail of the
/// one being made, the beam. The head is painted by tube::head_picture.
const TUBE_MARK:Rgba=[0,125,98,255];
const TUBE_DONE: Rgba = [96, 106, 124, 255];
const TUBE_GLOW: Rgba = [249, 115, 22, 255];
const TUBE_BEAM: Rgba = [255, 150, 40, 255];

/// A tube part drawn as a solid (front or back) or its faces laid out flat;
/// with `run_at`, that many seconds into its cutting run (TU15, TU16).
pub fn tube_scene(part: &super::tube::TubePart, view: TubeView, width_px: u32, run_at: Option<f64>) -> Scene {
    use super::tube::{self, Camera, Cut, Doing, Skin};
    let run = run_at.map(|t| (tube::run(part), t));
    if view == TubeView::Unrolled {
        return unrolled_scene(part, width_px, run.as_ref());
    }
    let state = run.as_ref().and_then(|(r, t)| r.at(&part.section, *t));
    let mut cam = match view {
        TubeView::Feature(k) => part.features[k].on.wall_view(),
        TubeView::Back => Camera { yaw: 208.0, pitch: -30.0, ..Camera::default() },
        TubeView::End => Camera { yaw: -90.0, pitch: 0.0, ..Camera::default() },
        _ => Camera::default(),
    };
    if let Some(a) = state {
        // TU16: the tube turned so the head is straight above its point;
        // TU21: fed by the chuck so that point stands at the head.
        (cam.roll, cam.slide) = (a.roll, a.slide());
    }
    let pic = tube::picture(part, &cam);
    // An agent's picture is on white: the head's and the machine's light
    // paint (TU18, TU22).
    let head = state.map(|a| tube::head_picture(&cam, &part.section, a.head, a.axis, false));
    let machine = state.zip(run.as_ref()).map(|(_, (r, _))| tube::machine_picture(part, r, &cam, false));
    // During the run, framed on the machine over the whole run, so every
    // moment of it is drawn the same size and place (TU21, TU22).
    let (lo, hi) = match &run {
        Some((r, _)) if state.is_some() => tube::machine_box(part, r, &cam),
        _ => (pic.min, pic.max),
    };
    let m = ((hi[0] - lo[0]).max(hi[1] - lo[1]) * 0.04).max(4.0);
    let mut sc = Scene::new([lo[0] - m, lo[1] - m], [hi[0] + m, hi[1] + m], width_px);
    let open = |k: usize| !part.features[k].kind.marking() && !part.features[k].kind.scrap_split() && part.features[k].tabs.is_none() && run.as_ref().is_none_or(|(r, t)| r.feature_done(k, *t));
    let solid = |sc: &mut Scene, pic: &tube::Picture| {
        for t in &pic.tris {
            let c = match t.skin {
                // A feature's cut-out opens when the run has cut it.
                Skin::Hole | Skin::InsideHole if !open(t.feature) => continue,
                Skin::Hole | Skin::InsideHole => TUBE_HOLE,
                k => {
                    let base = match k {
                        Skin::Inner => TUBE_INNER,
                        Skin::End => TUBE_END,
                        _ => TUBE_OUTER,
                    };
                    let l = t.light;
                    [(base[0] * l).min(255.0) as u8, (base[1] * l).min(255.0) as u8, (base[2] * l).min(255.0) as u8, 255]
                }
            };
            let ring = t.pts.to_vec();
            sc.fill(vec![ring.clone()], c);
            // The same colour round its edge hides the seams between triangles.
            sc.line(ring, true, c, 0.6);
        }
    };
    // TU22: the machine behind the tube, the bar on to the chuck and the
    // part in the order the eye sees them.
    match &machine {
        Some(mp) => {
            solid_faces(&mut sc, &mp.behind);
            if mp.bar_first {
                solid(&mut sc, &mp.bar);
                solid(&mut sc, &pic);
            } else {
                solid(&mut sc, &pic);
                solid(&mut sc, &mp.bar);
            }
        }
        None => solid(&mut sc, &pic),
    }
    let cur = state.and_then(|a| run.as_ref().map(|(r, _)| r.cuts[a.cut].cut));
    for r in &pic.paths {
        let (col, px) = match &run {
            _ if view == TubeView::Feature(r.feature) => ([0, 91, 192, 255], 3.0),
            _ if part.features[r.feature].kind.marking()=> (TUBE_MARK,2.1),
            Some(_) if open(r.feature) => (TUBE_DONE, 1.6),
            Some(_) if cur == Some(Cut::Feature(r.feature)) => ([220, 38, 38, 110], 1.6),
            _ => (CUT, 2.0),
        };
        sc.line(r.pts.clone(), false, col, px);
    }
    for tab in &pic.tabs {
        sc.line(tab.pts.clone(), false, [235, 154, 18, 255], 4.5);
    }
    if let (Some(a), Some((r, _))) = (state, &run) {
        let frac = match a.doing {
            Doing::Cutting | Doing::Tab | Doing::Piercing => a.along,
            Doing::Done => 1.0,
            _ => 0.0,
        };
        if frac > 0.0 {
            for trail in r.cuts[a.cut].trails(frac) {
                for line in tube::seen_runs(&cam, &trail, false) {
                    sc.line(line, false, TUBE_GLOW, 3.0);
                }
            }
        }
    }
    if let Some(mp) = &machine {
        solid_faces(&mut sc, &mp.front);
    }
    if let (Some(a), Some(h)) = (state, &head) {
        if matches!(a.doing, Doing::Cutting | Doing::Piercing) {
            sc.line(vec![h.tip, h.point], false, TUBE_BEAM, 2.0);
            sc.dot(h.point, 7.0, TUBE_BEAM);
        }
        solid_faces(&mut sc, &h.faces);
    }
    for (at, text) in &pic.labels {
        // The drawing's letters have no degree sign: a round tube's angles
        // are plain numbers.
        sc.label(&text.replace('°', ""), *at, 13.0, INK);
    }
    sc
}

/// The head's or the machine's faces, far first (TU18, TU22).
fn solid_faces(sc: &mut Scene, faces: &[super::tube::HeadFace]) {
    for f in faces {
        let c = [f.rgb[0], f.rgb[1], f.rgb[2], 255];
        sc.fill(vec![f.pts.clone()], c);
        match f.edge {
            Some(e) => sc.line(f.pts.clone(), true, [e[0], e[1], e[2], 255], 1.0),
            // The same colour round a round part's facets hides the seams.
            None => sc.line(f.pts.clone(), true, c, 0.6),
        }
    }
}

/// Each face of a tube part laid out flat, the first at the top, its name
/// above it: its flat in light grey, the features' outlines in red with
/// their numbers. A round tube's surface runs from 0° (its lower edge) to
/// 360°, the quarter angles dashed and named; a feature across the seam
/// shows at both edges.
fn unrolled_scene(part: &super::tube::TubePart, width_px: u32, run: Option<&(super::tube::Run, f64)>) -> Scene {
    let bands = super::tube::unrolled(part);
    // TU15: during the run, a feature not cut yet is its outline alone.
    let open = |k: usize| !part.features[k].kind.marking() && !part.features[k].kind.scrap_split() && part.features[k].tabs.is_none() && run.is_none_or(|(r, t)| r.feature_done(k, *t));
    let head = run.and_then(|(r, t)| r.at(&part.section, *t)).map(|a| super::tube::flat_at(part, a.head, a.normal));
    let round = part.section.shape == super::tube::Shape::Round;
    let m = (part.length * 0.02).max(4.0);
    // Pixels per mm as Scene::new will make it, so the names fit between bands.
    let scale = (width_px as f64 - 48.0).max(50.0) / (part.length + 2.0 * m);
    let text_h = 13.0 / scale;
    let gap = (part.section.width.max(part.section.height) * 0.4).max(text_h * 2.2);
    let total: f64 = bands.iter().map(|b| b.hi - b.lo + gap).sum();
    let mut sc = Scene::new([-m, -m], [part.length + m, total + m], width_px);
    let mut top = total;
    for (bi, b) in bands.iter().enumerate() {
        let h = b.hi - b.lo;
        let y0 = top - gap - h;
        // This band's y on the drawing for a y across it.
        let at = |q: [f64; 2], shift: f64| [q[0], y0 + b.height_at(&part.section,q[1]+shift)];
        // The part between its two ends (slanted on a mitre, TU19).
        let rect: Vec<P> = b.outline().into_iter().map(|q| at(q, 0.0)).collect();
        sc.fill(vec![rect.clone()], TUBE_BAND);
        let mut marks = vec![];
        if round {
            // The quarter angles round the tube, dashed, named at the left.
            let r = part.section.width / 2.0;
            for deg in [90.0f64, 180.0, 270.0] {
                let y = y0 + b.height_at(&part.section,deg.to_radians()*r);
                sc.dashed(vec![[0.0, y], [b.length, y]], NO_CUT, 0.8);
                marks.push((deg.to_string(), y));
            }
        }
        // One turn on or back, where a feature crosses the seam.
        let shifts: &[f64] = if round { &[-h, 0.0, h] } else { &[0.0] };
        let mut numbers = vec![];
        for (k, quad) in &b.patches {
            if !open(*k) { continue }
            for &sh in shifts {
                let ring=quad.map(|q| at(q,sh));
                if ring.iter().any(|p|p[1]>=y0-1e-9 && p[1]<=y0+h+1e-9) {
                    sc.fill(vec![ring.to_vec()], TUBE_HOLE);
                }
            }
        }
        for (k, pts) in &b.features {
            let tabs = super::tube::flat_tabs(&part.section, &part.features[*k]);
            for &sh in shifts {
                let ring: Vec<P> = pts.iter().map(|&q| at(q, sh)).collect();
                if ring.iter().all(|q| q[1] < y0 - 1e-9) || ring.iter().all(|q| q[1] > y0 + h + 1e-9) {
                    continue;
                }
                let kind=&part.features[*k].kind;
                if open(*k) && !kind.contour() {
                    sc.fill(vec![ring.clone()], TUBE_HOLE);
                }
                let marking=kind.marking();
                sc.line(ring.clone(), !marking && !kind.contour() && !kind.scrap_split(), if marking{TUBE_MARK}else{CUT}, 1.5);
                for tab in &tabs {
                    sc.line(tab.iter().map(|&q| at(q, sh)).collect(), false, [235, 154, 18, 255], 4.0);
                }
                // Numbers on short strokes hide the letters they form.
                if marking || kind.scrap_split() || numbers.iter().any(|(idx,_)|*idx==k+1) { continue; }
                let c = ring.iter().fold([0.0, 0.0], |s, q| [s[0] + q[0], s[1] + q[1]]);
                let n = ring.len().max(1) as f64;
                let c = [c[0] / n, c[1] / n];
                if !round || (c[1] >= y0 && c[1] <= y0 + h) {
                    numbers.push((k + 1, c));
                }
            }
        }
        if round {
            // What runs past the seam is drawn at the other edge: cover it here.
            // (Past the drawing's own margin too: the picture has a border.)
            let far = m + h + total;
            sc.fill(vec![vec![[-far, y0 - far], [b.length + far, y0 - far], [b.length + far, y0], [-far, y0]]], BG);
            sc.fill(vec![vec![[-far, y0 + h], [b.length + far, y0 + h], [b.length + far, y0 + h + far], [-far, y0 + h + far]]], BG);
        }
        sc.line(rect, true, EDGE, 1.0);
        if let Some((_, q)) = head.filter(|h| h.0 == bi) {
            sc.dot(at([q[0], q[1].clamp(b.lo, b.hi)], 0.0), 9.0, TUBE_GLOW);
        }
        for (t, y) in marks {
            let tw = crate::font::width(&t, text_h * 0.85);
            sc.label(&t, [tw / 2.0 + text_h * 0.4, y + text_h * 0.7], 11.0, EDGE);
        }
        for (n, c) in numbers {
            sc.label(&n.to_string(), c, 12.0, ELEM);
        }
        let w = crate::font::width(&b.name, text_h);
        sc.label(&b.name, [w / 2.0, y0 + h + text_h * 0.9], 13.0, INK);
        top = y0;
    }
    sc
}

/// Write a scene as .svg or .png (by the extension); returns the PNG bytes
/// when it was a PNG.
pub fn write(sc: &Scene, out: &Path) -> Result<Option<Vec<u8>>, String> {
    if let Some(d) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    if out.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
        std::fs::write(out, sc.svg()).map_err(|e| format!("Couldn't write {}: {e}", out.display()))?;
        Ok(None)
    } else {
        let png = sc.png()?;
        std::fs::write(out, &png).map_err(|e| format!("Couldn't write {}: {e}", out.display()))?;
        Ok(Some(png))
    }
}

/// A plain line drawing with texts, in mm, Y up: black lines on white. The
/// practice shop's made-up prints are drawn with it (AG14).
#[derive(Default)]
pub struct LineDrawing {
    /// Each line: its points, closed, dashed.
    pub lines: Vec<(Vec<P>, bool, bool)>,
    /// Each text: the text, the lower-left of its first letter, its height.
    pub texts: Vec<(String, P, f64)>,
}

/// A line drawing as a one-page PDF that fills `min`..`max` (mm), the way a
/// CAD program prints one: lines as lines, texts as text that can be read
/// out of the file.
pub fn line_drawing_pdf(d: &LineDrawing, min: P, max: P) -> Vec<u8> {
    const PT: f64 = 72.0 / 25.4;
    let at = |p: P| ((p[0] - min[0]) * PT, (p[1] - min[1]) * PT);
    let mut c = String::from("0.6 w 0 G 0 g\n");
    for (pts, closed, dashed) in &d.lines {
        if pts.len() < 2 {
            continue;
        }
        c.push_str(if *dashed { "[4 3] 0 d\n" } else { "[] 0 d\n" });
        for (k, p) in pts.iter().enumerate() {
            let (x, y) = at(*p);
            c.push_str(&format!("{x:.2} {y:.2} {}\n", if k == 0 { "m" } else { "l" }));
        }
        c.push_str(if *closed { "s\n" } else { "S\n" });
    }
    for (text, p, h) in &d.texts {
        let (x, y) = at(*p);
        // Capitals of Helvetica are 0.72 of the font size.
        let size = h * PT / 0.72;
        let safe: String = text.chars().filter(|ch| ch.is_ascii() && !ch.is_ascii_control()).flat_map(|ch| if matches!(ch, '(' | ')' | '\\') { vec!['\\', ch] } else { vec![ch] }).collect();
        c.push_str(&format!("BT /F1 {size:.2} Tf {x:.2} {y:.2} Td ({safe}) Tj ET\n"));
    }
    let (w, h) = ((max[0] - min[0]) * PT, (max[1] - min[1]) * PT);
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.2} {h:.2}] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"),
        format!("<< /Length {} >>\nstream\n{c}endstream", c.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = vec![];
    for (k, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj\n{o}\nendobj\n", k + 1));
    }
    let xref = out.len();
    out.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1));
    for o in offsets {
        out.push_str(&format!("{o:010} 00000 n \n"));
    }
    out.push_str(&format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1));
    out.into_bytes()
}

/// The picture of a line drawing that fills `min`..`max`, `width_px` wide.
pub fn line_drawing_png(d: &LineDrawing, min: P, max: P, width_px: u32) -> Result<Vec<u8>, String> {
    let mut sc = Scene::new(min, max, width_px);
    for (pts, closed, dashed) in &d.lines {
        if *dashed {
            sc.dashed(pts.clone(), INK, 1.5);
        } else {
            sc.line(pts.clone(), *closed, INK, 1.5);
        }
    }
    for (text, at, h) in &d.texts {
        let lw = ((h * sc.scale) / 7.0).clamp(1.0, 3.0) as f32;
        for s in crate::font::strokes(text, *at, *h, 0.0) {
            sc.line(s, false, INK, lw);
        }
    }
    sc.png()
}
