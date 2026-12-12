//! Look-and-feel pieces: ribbon, docked panes, explorer tree, part tiles and
//! the status bar. All colours come from the light/dark theme in `theme.rs`.

use crate::controls::Mark;
use crate::engine::arrange::Dir;
use crate::nest::{Part, Shape, P};
use crate::theme::{is_dark, paint_gradient, small_column, th};
use crate::widgets::{grid_head, grid_row, hrow, pick_list};
use crate::{cnc, engine, App, BottomTab, Tab};
use eframe::egui;
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape as EShape, Stroke, Vec2};

// Modern part colours that read well on the dark sheet.
pub const PALETTE: [(u8, u8, u8); 10] = [
    (16, 185, 129),  // emerald
    (251, 146, 60),  // orange
    (244, 114, 182), // pink
    (168, 162, 158), // stone
    (56, 189, 248),  // sky
    (167, 139, 250), // violet
    (251, 113, 133), // rose
    (99, 102, 241),  // indigo
    (217, 160, 70),  // amber
    (45, 212, 191),  // teal
];

pub fn part_color(i: usize) -> Color32 {
    let (r, g, b) = PALETTE[i % PALETTE.len()];
    Color32::from_rgb(r, g, b)
}

pub fn darker(c: Color32, f: f32) -> Color32 {
    Color32::from_rgb((c.r() as f32 * f) as u8, (c.g() as f32 * f) as u8, (c.b() as f32 * f) as u8)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    New,
    Prev,
    Next,
    NestAll,
    AddPart,
    Hole,
    Slot,
    Rectangle,
    FullView,
    Unrolled,
    Rotate,
    /// Rotate drawn counter-clockwise.
    RotateLeft,
    /// Wavy lines running across: the sheet's grain (GR6).
    Grain,
    Remove,
    Clear,
    Collision,
    Snap,
    Mirror,
    /// Mirror about a level axis (top↔bottom).
    MirrorTb,
    Times,
    Program,
    CutPath,
    Fit,
    Numbers,
    Grid,
    Undo,
    Redo,
    Compact,
    Copy,
    /// A pair of triangles repeated: copy a pattern again and again.
    Pattern,
    Export,
    Import,
    LeadIn,
    Joint,
    Loop,
    CutTech,
    /// A brush (paint contours with the cut technology panel).
    Brush,
    /// An open folder (open a saved job).
    Folder,
    /// An arrow down into a tray (save).
    Save,
    /// Book spines (the library).
    Library,
    /// Book spines with an arrow in (save to the library).
    LibrarySave,
    /// A cylinder (a database).
    Database,
    /// A plug (database connections).
    Plug,
    /// A clipboard of work orders (an ERP / MES system's jobs).
    WorkOrders,
    /// A ticket (the labor ticket).
    Tag,
    /// A tick in a circle (check / verify).
    Verify,
    /// Play and pause (simulation).
    Play,
    Pause,
    /// Step back / forward one move (simulation).
    StepBack,
    StepFwd,
    /// A letter T (texts).
    Text,
    /// A cog (settings).
    Gear,
    /// A measured length between two ticks (dimensions).
    Dimension,
    /// A cross-hair on a point.
    Points,
    /// A window with a side pane.
    Panels,
    /// A dashed box with a question mark (commands not built yet).
    Missing,
    /// A circle and a square (recognise standard shapes).
    Shapes,
    /// One sheet with two parts on it (nest this sheet).
    NestSheet,
    /// Two stacked sheets with a turning arrow: a sheet cut several times (SR1).
    Cycles,
    /// A stack of sheets (sheet stock).
    Stock,
    /// A right angle with its square mark (orthogonal mode).
    Ortho,
    /// Skip to the start / end (simulation Beginning / End).
    SkipStart,
    SkipEnd,
    /// A filled square (stop).
    Stop,
    /// A part with an arrow out of it (open the part on its own).
    OpenPart,
    /// A part with a tool path running round it (machine automatically).
    Toolpath,
    /// A contour and its offset (kerf compensation).
    Kerf,
    /// A sheet with a cut line and the hatched remnant beyond it.
    CutLine,
    /// A pointer and a numbered pick (pick the cut order by hand).
    PickOrder,
    /// UX4: the effect on the selected edge.
    PlaceLead,
    PlaceJoint,
    TextOnEdge,
    EditText,
    /// A part with a hole (its contours).
    Contours,
    /// A small window with a play mark (the simulation window).
    SimWindow,
    /// An "i" in a circle (status / information).
    Info,
    Appearance,
    Keyboard,
    Preferences,
    Arrow(Dir),
    Refresh,
    Shop,
    /// Book spines with a plus (add parts from the library).
    LibraryAdd,
    /// A magnifier over a part (check the drawing).
    CheckDrawing,
    /// A magnifier with a plus / minus (zoom in / out).
    ZoomIn,
    ZoomOut,
    /// Bands of growing size (cut quality by contour size).
    SizeBands,
    /// A contour with arrows both ways (reverse the cutting direction).
    Reverse,
    /// Two sheets with arrows either side (go between the sheets).
    SheetNav,
    /// A radius drawn as a few straight lines, and the true arc they become
    /// (smooth a drawing).
    Smooth,
    /// Arrows in four directions (move parts).
    MoveArrows,
    /// A plate edge cut at an angle, with the angle marked (bevels).
    Bevel,
    /// A cutting head inside view corners (keep the head in view).
    FollowHead,
    /// A lead-in on a corner, taken from a small table (the machine's
    /// standard leads).
    StandardLeads,
    /// A plate with an etched line across it (every mark into the cut order).
    OrderMarks,
    /// A plate with its holes picked out (every cut contour into the cut order).
    OrderCut,
    /// A list of colour swatches (contours of one cut quality).
    OrderQuality,
    /// A line with a gap and a dot in it: break an element at a point.
    BreakAt,
    /// A line crossing another, its overhang dashed: cut one piece back.
    Trim,
    /// Several lines crossing one, their overhangs dashed: cut several.
    TrimMany,
    /// Two lines meeting at a corner, the crossed-out ends dashed: join.
    Corner,
    /// A slot split by a strip of material: a bridge.
    Bridge,
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

pub fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// A job's gas where room is short (the gas pick, Home's material button):
/// "Oxygen"; the machine's, for a job without a gas of its own, marked so:
/// "Nitrogen · machine's", with its number when the machine's saved number
/// and name aren't the list's pair: "Oxygen (2) · machine's" (GS15).
fn gas_short(g: &crate::gas::JobGas) -> String {
    match (g.own, g.listed()) {
        (true, _) => g.name.clone(),
        (false, Some(l)) => format!("{} · machine's", l.name()),
        (false, None) => format!("{} ({}) · machine's", g.name, g.number),
    }
}

/// A selection window while it is dragged (SW4), as CAD programs draw it: a
/// window (dragged to the right, takes what is wholly inside) with a solid
/// light indigo edge, a crossing window (to the left, takes what it touches)
/// with a dashed green edge. The drawing canvas is dark in both themes, so
/// both take the dark theme's bright colours.
pub fn paint_select_window(painter: &egui::Painter, r: Rect, take: crate::engine::selection::Take) {
    use crate::engine::selection::Take;
    let col = match take {
        Take::Inside => crate::theme::DARK.accent_fg,
        Take::Touching => crate::theme::DARK.ok_fg,
    };
    // A window started before a zoom can reach far past the canvas: only
    // the part on show is drawn, its far edges just off screen.
    let r = r.intersect(painter.clip_rect().expand(8.0));
    if !r.is_positive() {
        return;
    }
    painter.rect_filled(r, CornerRadius::ZERO, with_alpha(col, 28));
    let ring = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    let edge = Stroke::new(1.5, col);
    match take {
        Take::Inside => {
            painter.add(EShape::line(ring.to_vec(), edge));
        }
        Take::Touching => painter.extend(EShape::dashed_line(&ring, edge, 6.0, 4.0)),
    }
}

/// Draw a part's geometry through `map` (part mm to the screen).
pub fn paint_part(painter: &egui::Painter, part: &Part, map: &crate::view::Map, fill: Color32, edge: Stroke, hole: Color32) {
    paint_part_geo(painter, part, &part.geometry(), map, fill, edge, hole, true);
}

/// Draw a small picture of a part inside `r`, its edge `edge_dark` darker than
/// its colour, its holes in `hole`.
pub(crate) fn part_thumb(p: &egui::Painter, part: &Part, r: Rect, edge_dark: f32, hole: Color32) {
    let (w, h) = part.bbox();
    let s = (r.width() / w.max(1e-6) as f32).min(r.height() / h.max(1e-6) as f32);
    let o = r.center() + Vec2::new(-(w as f32) * s / 2.0, h as f32 * s / 2.0);
    paint_part(p, part, &crate::view::Map::scaled(o, s, r), part_color(part.color), Stroke::new(1.0, darker(part_color(part.color), edge_dark)), hole);
}

/// A placed part on the sheet: its texts stay readable (see `PartText::sheet_strokes`).
/// `map` takes sheet mm to the screen.
pub fn paint_part_placed(painter: &egui::Painter, part: &Part, pl: &crate::nest::Placed, map: &crate::view::Map, fill: Color32, edge: Stroke, hole: Color32) {
    paint_part_placed_geo(painter, part, &part.geometry(), pl, map, fill, edge, hole);
}

/// `paint_part_placed` with the part's geometry `g` (`Part::geometry`) given.
#[allow(clippy::too_many_arguments)]
pub fn paint_part_placed_geo(painter: &egui::Painter, part: &Part, g: &crate::nest::Geo, pl: &crate::nest::Placed, map: &crate::view::Map, fill: Color32, edge: Stroke, hole: Color32) {
    paint_part_geo(painter, part, g, &map.then(|q| pl.map(q)), fill, edge, hole, false);
    for t in &part.texts {
        let st = match t.kind {
            crate::nest::TextKind::Mark => Stroke::new(1.2, darker(fill, 0.55)),
            crate::nest::TextKind::Special => Stroke::new(1.2, Color32::from_rgb(124, 58, 237)),
            crate::nest::TextKind::Note => Stroke::new(0.8, with_alpha(darker(fill, 0.5), 150)),
        };
        for s in t.sheet_strokes(&t.text, pl, crate::nest::TEXT_ANGLE_STEP) {
            map.line(painter, &s, false, st);
        }
    }
}

/// The selection glow's rings: (width in screen pixels, centred on the outline;
/// white opacity). A wide faint ring under a narrower brighter one, so the glow
/// fades away from the part's edge.
const HALO_RINGS: [(f32, u8); 2] = [(12.0, 24), (7.0, 40)];

/// The soft glow round a selected part on the sheet. It follows the part's own
/// outer profile (a disc gets a round glow, an L-bracket an L-shaped one), never
/// its bounding box, which would wash over the parts beside it. Paint it under
/// every part: each part's fill then hides the inner half of the rings, and a
/// neighbour closer than the glow covers it rather than being lightened by it.
/// `g` is the part's geometry (`Part::geometry`); `map` takes sheet mm to the screen.
pub fn selection_halo_geo(g: &crate::nest::Geo, pl: &crate::nest::Placed, map: &crate::view::Map) -> Vec<EShape> {
    if g.outline.len() < 3 {
        return vec![];
    }
    let m = map.then(|q| pl.map(q));
    HALO_RINGS.iter().flat_map(|&(w, a)| m.line_shapes(&g.outline, true, Stroke::new(w, Color32::from_rgba_unmultiplied(255, 255, 255, a)))).collect()
}

/// `paint_part` with the part's geometry `g` (`Part::geometry`) given, its
/// texts drawn when `with_texts`.
#[allow(clippy::too_many_arguments)]
fn paint_part_geo(painter: &egui::Painter, part: &Part, g: &crate::nest::Geo, map: &crate::view::Map, fill: Color32, edge: Stroke, hole: Color32, with_texts: bool) {
    let win = map.window();
    let ppm = map.ppm();
    // Imported drawings are filled from triangles; paint them as one seamless mesh
    // (separate anti-aliased triangles leave hairline seams).
    if let (Shape::Custom, Some(c)) = (part.shape, &part.custom) {
        let mesh_of = |tris: &[Vec<P>], col: Color32| {
            let mut m = egui::Mesh::default();
            for t in tris.iter().filter(|t| t.len() == 3) {
                map.add_triangle(&mut m, [t[0], t[1], t[2]], col);
            }
            m
        };
        painter.add(EShape::mesh(mesh_of(&c.fills, fill)));
        painter.add(EShape::mesh(mesh_of(&c.hole_fills, hole)));
        paint_round_edges(painter, g, map, fill, edge, hole);
        // CS7: No cut contours thin, Bend lines dashed, marks solid, each in
        // its state's colour, as the cut technology panel shows them; neither
        // No cut nor Bend line is machined.
        for shown in c.shown_only() {
            let pts = crate::engine::arcview::display_path_in(&shown.pts, shown.closed, ppm, Some(&win));
            if shown.state == crate::dxf::ContourState::BendLine {
                map.dashed(painter, &pts, false, Stroke::new(1.3, crate::cutpanel::BEND), 7.0, 3.0);
            } else {
                map.line(painter, &pts, false, Stroke::new(1.0, crate::cutpanel::NO_CUT));
            }
        }
        for m in &c.marks {
            map.line(painter, m, false, Stroke::new(1.2, crate::cutpanel::MARK));
        }
        // CS9: an open line cut through is drawn like the part's other cut edges.
        for k in crate::dxf::open_cuts(&c.contours) {
            let pts = crate::engine::arcview::display_path_in(&c.contours[k].pts, false, ppm, Some(&win));
            map.line(painter, &pts, false, edge);
        }
        if with_texts {
            paint_texts(painter, part, map, fill);
        }
        return;
    }
    for f in &g.fills {
        map.convex(painter, f, fill, Stroke::NONE);
    }
    for h in &g.holes {
        map.convex(painter, h, hole, Stroke::NONE);
    }
    paint_round_edges(painter, g, map, fill, edge, hole);
    if with_texts {
        paint_texts(painter, part, map, fill);
    }
}

/// A part's outline and holes drawn round where the machine cuts them as
/// arcs (DR12). The fill follows its stored pieces, so the thin sliver
/// between each piece and its arc is painted in what lies on the arc's
/// centre side: the part where the curve bends round the part, the
/// background (`hole`) where it bends round empty space.
fn paint_round_edges(painter: &egui::Painter, g: &crate::nest::Geo, map: &crate::view::Map, fill: Color32, edge: Stroke, hole: Color32) {
    use crate::engine::arcview;
    let ppm = map.ppm();
    let win = map.window();
    let round = arcview::writes_arcs() && crate::blm::ARC_SPAN_TOL * ppm >= arcview::SKIP_BELOW_PX;
    for (ring, is_hole) in g.holes.iter().map(|h| (h, true)).chain(std::iter::once((&g.outline, false))) {
        if !round || ring.len() < 4 {
            // An edge of no width or no colour draws nothing.
            if edge.width != 0.0 && edge.color != Color32::TRANSPARENT {
                map.line(painter, ring, true, edge);
            }
            continue;
        }
        let f = arcview::fitted(ring, true);
        // Which side of the ring is inside it: a ring running anticlockwise
        // has its inside on the left, where an anticlockwise arc's centre is.
        let area2: f64 = f.path.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum();
        for &(i, j, c, ccw) in &f.arcs {
            let centre_inside = ccw == (area2 > 0.0);
            // Inside the outline is the part; inside a hole is empty space.
            let col = if centre_inside != is_hole { fill } else { hole };
            for q in i..j {
                let mut sliver = vec![f.path[q]];
                sliver.extend(arcview::chord_arc_in(f.path[q], f.path[q + 1], c, ccw, ppm, Some(&win)));
                if sliver.len() >= 3 {
                    map.convex(painter, &sliver, col, Stroke::NONE);
                }
            }
        }
        let mut line = arcview::display_path_in(ring, true, ppm, Some(&win));
        line.pop();
        map.line(painter, &line, true, edge);
    }
}

/// `name` shortened from its end, with "…", until `fits` it (a part tile's
/// label); never below three characters.
pub fn fit_label(name: &str, fits: impl Fn(&str) -> bool) -> String {
    let mut label = name.to_string();
    while label.chars().count() > 3 && !fits(&label) {
        // Take the ellipsis off first, so each step drops a real character.
        while label.ends_with('…') {
            label.pop();
        }
        label.pop();
        label.push('…');
    }
    label
}

/// Texts on a part: marking and special texts as solid strokes (what the laser
/// marks), notes as thin dashed strokes (drawn only, never machined).
pub fn paint_texts(painter: &egui::Painter, part: &Part, map: &crate::view::Map, fill: Color32) {
    for t in &part.texts {
        let (st, dashed) = match t.kind {
            crate::nest::TextKind::Mark => (Stroke::new(1.4, darker(fill, 0.55)), false),
            crate::nest::TextKind::Special => (Stroke::new(1.4, Color32::from_rgb(124, 58, 237)), false),
            crate::nest::TextKind::Note => (Stroke::new(1.0, with_alpha(darker(fill, 0.5), 170)), true),
        };
        for s in t.strokes(&t.text) {
            if dashed {
                map.dashed(painter, &s, false, st, 2.0, 2.0);
            } else {
                map.line(painter, &s, false, st);
            }
        }
    }
}

pub fn draw_icon(p: &egui::Painter, r: Rect, icon: Icon, dim: bool) {
    let t = th();
    let (ink, accent) = if dim { (with_alpha(t.text_dim, 140), with_alpha(t.text_dim, 140)) } else { (t.text, t.accent_fg) };
    draw_icon_with(p, r, icon, ink, accent, false);
}

/// Clean line-style icons. `mono` draws everything in `ink` (used on the
/// filled accent button).
/// Outline of a crescent moon of radius `r` centred on `c`: the outer circle's
/// arc away from the bite, then the bite's arc back inside it.
pub fn crescent(c: Pos2, r: f32) -> Vec<Pos2> {
    use std::f32::consts::TAU;
    let ic = c + Vec2::new(0.48, -0.40) * r; // centre of the bite
    let ir = 0.85 * r;
    let d = (ic - c).length();
    let u = (ic - c) / d;
    let a = (r * r - ir * ir + d * d) / (2.0 * d);
    let h = (r * r - a * a).max(0.0).sqrt();
    let base = c + u * a;
    let perp = Vec2::new(-u.y, u.x);
    let (p1, p2) = (base + perp * h, base - perp * h);
    // Points along a circle from one angle to another, going the way that passes `via`.
    let arc = |ctr: Pos2, rad: f32, from: f32, to: f32, via: f32| -> Vec<Pos2> {
        let ccw = (to - from).rem_euclid(TAU);
        let sweep = if (via - from).rem_euclid(TAU) < ccw { ccw } else { ccw - TAU };
        (0..=18).map(|i| from + sweep * i as f32 / 18.0).map(|t| ctr + Vec2::new(t.cos(), t.sin()) * rad).collect()
    };
    let away = (c - ic).angle();
    let mut pts = arc(c, r, (p1 - c).angle(), (p2 - c).angle(), away);
    pts.extend(arc(ic, ir, (p2 - ic).angle(), (p1 - ic).angle(), away).into_iter().skip(1));
    pts.pop();
    pts
}

pub fn draw_icon_with(p: &egui::Painter, r: Rect, icon: Icon, ink: Color32, accent: Color32, mono: bool) {
    let c = r.center();
    let s = Stroke::new(1.7, ink);
    let a = Stroke::new(1.9, accent);
    let v = |x: f32, y: f32| c + Vec2::new(x, y);
    let rr = |rect: Rect, st: Stroke| p.rect_stroke(rect, CornerRadius::same(3), st, egui::StrokeKind::Middle);
    let poly = |pts: Vec<Pos2>, st: Stroke| {
        p.add(EShape::line(pts, st));
    };
    // A turning arrow round `ctr`: an arc of radius `rad` through `sweep`
    // radians, and its head.
    let turn = |ctr: Pos2, rad: f32, sweep: f32, st: Stroke| {
        let pts: Vec<Pos2> = (0..=12).map(|i| {
            let t = -0.3 + i as f32 / 12.0 * sweep;
            ctr + Vec2::new(t.cos(), t.sin()) * rad
        }).collect();
        let end = *pts.last().unwrap();
        poly(pts, st);
        poly(vec![end + Vec2::new(-2.5, -1.0), end, end + Vec2::new(0.5, -3.0)], st);
    };
    match icon {
        Icon::New => {
            poly(vec![v(-8.0, -10.0), v(3.0, -10.0), v(8.0, -5.0), v(8.0, 10.0), v(-8.0, 10.0), v(-8.0, -10.0)], s);
            poly(vec![v(3.0, -10.0), v(3.0, -5.0), v(8.0, -5.0)], s);
            p.line_segment([v(-4.0, 2.0), v(4.0, 2.0)], a);
            p.line_segment([v(0.0, -2.0), v(0.0, 6.0)], a);
        }
        Icon::Shop => {
            poly(vec![v(-11.0, 9.0), v(-11.0, -10.0), v(-7.0, -10.0), v(-7.0, -1.0), v(2.0, -6.0), v(2.0, -1.0), v(11.0, -6.0), v(11.0, 9.0), v(-11.0, 9.0)], s);
            for x in [-6.0, 0.0, 6.0] {
                p.line_segment([v(x - 1.5, 4.0), v(x + 1.5, 4.0)], a);
            }
        }
        Icon::Refresh => Mark::Refresh.paint(p, Rect::from_center_size(c, Vec2::splat(20.0)), ink, accent),
        Icon::Arrow(dir) => Mark::Arrow(dir).paint(p, Rect::from_center_size(c, Vec2::splat(20.0)), ink, accent),
        Icon::Preferences => Mark::Settings.paint(p, Rect::from_center_size(c, Vec2::splat(22.0)), ink, accent),
        Icon::Appearance => {
            p.circle_stroke(c, 9.0, s);
            let pts = (0..=16).map(|i| {
                let t = std::f32::consts::PI * (i as f32 / 16.0 - 0.5);
                v(t.cos() * 7.0, t.sin() * 7.0)
            }).collect();
            p.add(EShape::convex_polygon(pts, accent, Stroke::NONE));
        }
        Icon::Keyboard => {
            rr(Rect::from_center_size(c, Vec2::new(22.0, 15.0)), s);
            for x in [-7.5, -2.5, 2.5, 7.5] {
                for y in [-3.5, 0.0] { p.circle_filled(v(x, y), 1.0, ink); }
            }
            p.line_segment([v(-5.0, 4.0), v(5.0, 4.0)], a);
        }
        Icon::Prev | Icon::Next => {
            rr(Rect::from_center_size(c, Vec2::new(24.0, 18.0)), s);
            let d = if icon == Icon::Next { 1.0 } else { -1.0 };
            poly(vec![v(-2.5 * d, -5.0), v(2.5 * d, 0.0), v(-2.5 * d, 5.0)], a);
        }
        Icon::NestAll => {
            // Packed sheet, with a second sheet behind it.
            poly(vec![v(-7.0, -6.0), v(-7.0, -10.0), v(12.0, -10.0), v(12.0, 5.0), v(8.0, 5.0)], s);
            rr(Rect::from_min_max(v(-12.0, -6.0), v(8.0, 10.0)), s);
            for (x, y, w, h) in [(-9.0, -3.0, 6.0, 10.0), (-1.0, -3.0, 6.0, 4.0), (-1.0, 3.0, 6.0, 4.0)] {
                p.rect_filled(Rect::from_min_size(v(x, y), Vec2::new(w, h)), 1, accent);
            }
        }
        Icon::AddPart => {
            // A drilled angle and a separate plus.
            poly(vec![v(-10.0, -8.0), v(-3.0, -8.0), v(-3.0, 3.0), v(9.0, 3.0), v(9.0, 10.0), v(-10.0, 10.0), v(-10.0, -8.0)], s);
            for (x, y) in [(-6.5, -4.0), (5.0, 6.5)] { p.circle_filled(v(x, y), 1.4, ink); }
            p.line_segment([v(6.0, -10.0), v(6.0, -1.0)], a);
            p.line_segment([v(1.5, -5.5), v(10.5, -5.5)], a);
        }
        Icon::Hole | Icon::Slot | Icon::Rectangle => {
            // The three features offered on a tube face, at the same scale.
            let fill = with_alpha(accent, 35);
            if icon == Icon::Hole {
                p.circle(c, 9.0, fill, a);
                p.circle_filled(c, 1.7, ink);
            } else {
                let slot = icon == Icon::Slot;
                let profile = Rect::from_center_size(c, Vec2::new(24.0, if slot { 11.0 } else { 16.0 }));
                p.rect(profile, if slot { 6 } else { 2 }, fill, a, egui::StrokeKind::Middle);
                if slot {
                    p.line_segment([v(-6.5, 0.0), v(6.5, 0.0)], s);
                }
            }
        }
        Icon::FullView => {
            for x in [-1.0, 1.0] {
                for y in [-1.0, 1.0] {
                    poly(vec![v(x * 4.0, y * 10.0), v(x * 10.0, y * 10.0), v(x * 10.0, y * 4.0)], s);
                    p.line_segment([v(x * 3.0, y * 3.0), v(x * 8.5, y * 8.5)], a);
                }
            }
        }
        Icon::Unrolled => {
            // The faces as strips, with a hole on top and a slot on the side.
            rr(Rect::from_min_max(v(-11.0, -10.0), v(11.0, 10.0)), s);
            for y in [-3.5, 3.5] {
                p.line_segment([v(-11.0, y), v(11.0, y)], s);
            }
            p.circle_filled(v(-5.0, -6.5), 1.6, accent);
            p.rect_filled(Rect::from_min_max(v(-2.0, -1.5), v(6.0, 1.5)), 2, accent);
        }
        Icon::Rotate | Icon::RotateLeft => {
            let side = if icon == Icon::RotateLeft { -1.0 } else { 1.0 };
            let pts = (0..=24).map(|i| {
                let ang = 0.3 + i as f32 / 24.0 * 5.2;
                v(side * ang.cos() * 8.5, ang.sin() * 8.5)
            }).collect();
            poly(pts, s);
            poly(vec![v(6.0 * side, -11.0), v(6.0 * side, -6.0), v(1.0 * side, -6.0)], a);
            p.circle_filled(c, 1.7, accent);
        }
        Icon::Grain => {
            // Three wavy lines running across, the middle one in the accent.
            for (k, y) in [-6.0f32, 0.0, 6.0].into_iter().enumerate() {
                let pts: Vec<Pos2> = (0..=20).map(|i| {
                    let t = i as f32 / 20.0;
                    v(-10.0 + 20.0 * t, y + 1.6 * (t * std::f32::consts::TAU * 1.5).sin())
                }).collect();
                poly(pts, if k == 1 { a } else { s });
            }
        }
        Icon::Remove => {
            p.line_segment([v(-8.0, -6.0), v(8.0, -6.0)], s);
            poly(vec![v(-3.0, -6.0), v(-3.0, -9.0), v(3.0, -9.0), v(3.0, -6.0)], s);
            rr(Rect::from_min_max(v(-6.0, -6.0), v(6.0, 9.0)), s);
            p.line_segment([v(-2.0, -2.0), v(-2.0, 5.0)], a);
            p.line_segment([v(2.0, -2.0), v(2.0, 5.0)], a);
        }
        Icon::Clear => {
            // A sheet with a waste bin: take every part off the sheets.
            rr(Rect::from_min_size(v(-11.0, -9.0), Vec2::new(17.0, 13.0)), s);
            p.rect_filled(Rect::from_min_size(v(-8.0, -6.0), Vec2::new(5.0, 7.0)), CornerRadius::same(1), with_alpha(ink, 90));
            // Bin.
            let b = Rect::from_min_max(v(2.0, -1.0), v(10.0, 10.0));
            p.rect_filled(b, CornerRadius::same(2), if mono { with_alpha(ink, 60) } else { th().panel });
            p.rect_stroke(b, CornerRadius::same(2), a, egui::StrokeKind::Middle);
            p.line_segment([v(0.5, -2.5), v(11.5, -2.5)], a);
            p.line_segment([v(4.5, -4.5), v(7.5, -4.5)], a);
            p.line_segment([v(5.0, 1.5), v(5.0, 7.5)], Stroke::new(1.2, accent));
            p.line_segment([v(7.0, 1.5), v(7.0, 7.5)], Stroke::new(1.2, accent));
        }
        Icon::Collision => {
            // Two parts kept apart, with a "no" sign where they would meet:
            // parts may not overlap.
            rr(Rect::from_min_size(v(-11.0, -9.0), Vec2::splat(11.0)), s);
            rr(Rect::from_min_size(v(0.0, -2.0), Vec2::splat(11.0)), s);
            let ctr = v(0.5, -0.5);
            p.circle_filled(ctr, 5.0, if mono { with_alpha(ink, 60) } else { th().panel });
            p.circle_stroke(ctr, 5.0, Stroke::new(1.7, accent));
            p.line_segment([ctr + Vec2::new(-3.4, 3.4), ctr + Vec2::new(3.4, -3.4)], Stroke::new(1.7, accent));
        }
        Icon::Snap => {
            // A magnet.
            let mut pts = vec![v(-7.0, -9.0), v(-7.0, 1.0)];
            pts.extend((1..16).map(|i| {
                let t = std::f32::consts::PI * i as f32 / 16.0;
                v(-7.0 * t.cos(), 1.0 + 7.0 * t.sin())
            }));
            pts.extend([v(7.0, 1.0), v(7.0, -9.0)]);
            poly(pts, Stroke::new(2.4, ink));
            p.rect_filled(Rect::from_min_max(v(-9.0, -10.5), v(-5.0, -6.5)), CornerRadius::same(1), accent);
            p.rect_filled(Rect::from_min_max(v(5.0, -10.5), v(9.0, -6.5)), CornerRadius::same(1), accent);
        }
        Icon::Mirror => {
            p.extend(EShape::dashed_line(&[v(0.0, -11.0), v(0.0, 11.0)], Stroke::new(1.3, accent), 2.5, 2.0));
            poly(vec![v(-3.0, -7.0), v(-11.0, 6.0), v(-3.0, 6.0), v(-3.0, -7.0)], s);
            poly(vec![v(3.0, -7.0), v(11.0, 6.0), v(3.0, 6.0), v(3.0, -7.0)], a);
        }
        Icon::MirrorTb => {
            p.extend(EShape::dashed_line(&[v(-11.0, 0.0), v(11.0, 0.0)], Stroke::new(1.3, accent), 2.5, 2.0));
            poly(vec![v(-7.0, -3.0), v(6.0, -11.0), v(6.0, -3.0), v(-7.0, -3.0)], s);
            poly(vec![v(-7.0, 3.0), v(6.0, 11.0), v(6.0, 3.0), v(-7.0, 3.0)], a);
        }
        Icon::Times => {
            p.circle_stroke(c, 9.0, s);
            p.line_segment([c, v(0.0, -5.5)], a);
            p.line_segment([c, v(4.0, 2.0)], a);
        }
        Icon::Program => {
            poly(vec![v(-5.0, -6.0), v(-10.0, 0.0), v(-5.0, 6.0)], s);
            poly(vec![v(5.0, -6.0), v(10.0, 0.0), v(5.0, 6.0)], s);
            p.line_segment([v(2.0, -8.0), v(-2.0, 8.0)], a);
        }
        Icon::CutPath => {
            p.extend(EShape::dashed_line(&[v(-10.0, 8.0), v(-2.0, 0.0)], Stroke::new(1.5, ink), 2.5, 2.0));
            p.line_segment([v(-2.0, 0.0), v(8.0, -6.0)], a);
            p.circle_filled(v(-2.0, 0.0), 2.4, accent);
        }
        Icon::Fit => {
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let cn = v(9.0 * dx, 9.0 * dy);
                poly(vec![cn - Vec2::new(0.0, 5.0 * dy), cn, cn - Vec2::new(5.0 * dx, 0.0)], s);
            }
            rr(Rect::from_center_size(c, Vec2::splat(7.0)), a);
        }
        Icon::Numbers => {
            p.text(c, Align2::CENTER_CENTER, "123", FontId::proportional(12.5), ink);
            p.line_segment([v(-9.0, 8.0), v(9.0, 8.0)], a);
        }
        Icon::Grid => {
            let g = Rect::from_center_size(c, Vec2::new(20.0, 16.0));
            rr(g, s);
            for k in 1..3 {
                let x = g.left() + g.width() * k as f32 / 3.0;
                p.line_segment([Pos2::new(x, g.top()), Pos2::new(x, g.bottom())], Stroke::new(1.0, accent));
            }
            p.line_segment([Pos2::new(g.left(), c.y), Pos2::new(g.right(), c.y)], Stroke::new(1.0, accent));
        }
        Icon::Undo | Icon::Redo => {
            let dir = if icon == Icon::Undo { -1.0 } else { 1.0 };
            let ctr = v(0.0, 3.0);
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let ang = std::f32::consts::PI * (i as f32 / 16.0);
                    ctr + Vec2::new(-dir * ang.cos() * 8.0, -ang.sin() * 7.0)
                })
                .collect();
            let end = *pts.last().unwrap();
            poly(pts, s);
            poly(vec![end + Vec2::new(-3.5, 3.5), end + Vec2::new(0.0, 0.5), end + Vec2::new(3.5, 3.5)], a);
        }
        Icon::Compact => {
            // Parts pushed against the left edge, leaving room on the right.
            p.line_segment([v(-10.0, -10.0), v(-10.0, 10.0)], Stroke::new(2.0, ink));
            rr(Rect::from_min_size(v(-8.0, -7.0), Vec2::new(6.0, 6.0)), s);
            rr(Rect::from_min_size(v(-8.0, 1.0), Vec2::new(6.0, 6.0)), s);
            p.line_segment([v(10.0, 0.0), v(1.0, 0.0)], a);
            poly(vec![v(4.5, -3.5), v(1.0, 0.0), v(4.5, 3.5)], a);
        }
        Icon::Copy => {
            rr(Rect::from_min_size(v(-9.0, -9.0), Vec2::new(12.0, 14.0)), s);
            rr(Rect::from_min_size(v(-3.0, -4.0), Vec2::new(12.0, 14.0)), a);
        }
        Icon::Pattern => {
            // Two squares, each split into a pair of triangles: the one
            // placed, and its copy waiting on the pointer.
            for (x, st) in [(-10.0, s), (1.0, a)] {
                rr(Rect::from_min_size(v(x, -5.0), Vec2::new(9.0, 9.0)), st);
                p.line_segment([v(x, -5.0), v(x + 9.0, 4.0)], st);
            }
            p.line_segment([v(-5.5, 8.0), v(5.5, 8.0)], Stroke::new(1.0, accent));
        }
        Icon::Export => {
            poly(vec![v(-9.0, 2.0), v(-9.0, 8.0), v(9.0, 8.0), v(9.0, 2.0)], s);
            p.line_segment([v(0.0, 4.0), v(0.0, -9.0)], a);
            poly(vec![v(-4.0, -5.0), v(0.0, -9.0), v(4.0, -5.0)], a);
        }
        Icon::LeadIn => {
            // Part corner with a lead coming in on the bisector.
            poly(vec![v(-10.0, -2.0), v(4.0, -2.0), v(4.0, 10.0)], s);
            p.line_segment([v(10.0, -9.0), v(4.0, -2.0)], a);
            p.circle_filled(v(10.0, -9.0), 2.2, accent);
        }
        Icon::Joint => {
            // Contour with a small uncut bridge.
            rr(Rect::from_center_size(c, Vec2::new(20.0, 16.0)), s);
            p.rect_filled(Rect::from_center_size(v(0.0, -8.0), Vec2::new(5.0, 4.0)), CornerRadius::ZERO, accent);
            p.rect_filled(Rect::from_center_size(v(0.0, 8.0), Vec2::new(5.0, 4.0)), CornerRadius::ZERO, accent);
        }
        Icon::Loop => {
            // Corner with a loop outside it.
            poly(vec![v(-4.0, 10.0), v(-4.0, -3.0), v(10.0, -3.0)], s);
            p.circle_stroke(v(-6.7, -5.7), 3.9, a);
        }
        Icon::CutTech => {
            // Laser head and beam.
            poly(vec![v(-6.0, -10.0), v(6.0, -10.0), v(3.0, -2.0), v(-3.0, -2.0), v(-6.0, -10.0)], s);
            p.line_segment([v(0.0, -2.0), v(0.0, 7.0)], a);
            p.line_segment([v(-8.0, 9.0), v(8.0, 9.0)], s);
        }
        Icon::Brush => {
            // A brush stroke on a contour: handle, ferrule and tip.
            p.line_segment([v(9.0, -10.0), v(2.0, -3.0)], s);
            poly(vec![v(2.0, -6.0), v(5.0, -3.0), v(1.0, 1.0), v(-2.0, -2.0), v(2.0, -6.0)], s);
            poly(vec![v(-2.0, -2.0), v(1.0, 1.0), v(-3.0, 5.0), v(-7.0, 6.0), v(-6.0, 2.0), v(-2.0, -2.0)], a);
            p.line_segment([v(-11.0, 10.0), v(11.0, 10.0)], a);
        }
        Icon::Import => {
            // A drawing, with an arrow into the page.
            poly(vec![v(5.0, -6.0), v(5.0, -10.0), v(-11.0, -10.0), v(-11.0, 10.0), v(5.0, 10.0), v(5.0, 6.0)], s);
            poly(vec![v(-7.0, 6.0), v(-7.0, -6.0), v(-2.0, -6.0)], s);
            p.line_segment([v(12.0, 0.0), v(-2.0, 0.0)], a);
            poly(vec![v(2.5, -4.5), v(-2.0, 0.0), v(2.5, 4.5)], a);
        }
        Icon::Folder => {
            poly(vec![v(-11.0, 7.0), v(-11.0, -8.0), v(-4.0, -8.0), v(-2.0, -5.0), v(9.0, -5.0), v(9.0, -1.0)], s);
            poly(vec![v(-11.0, 7.0), v(-7.0, -1.0), v(12.0, -1.0), v(8.0, 7.0), v(-11.0, 7.0)], a);
        }
        Icon::Save => {
            // A floppy disk: everyone's "save".
            poly(vec![v(-9.0, -9.0), v(5.0, -9.0), v(9.0, -5.0), v(9.0, 9.0), v(-9.0, 9.0), v(-9.0, -9.0)], s);
            rr(Rect::from_min_max(v(-5.0, -9.0), v(3.0, -4.0)), s);
            rr(Rect::from_min_max(v(-6.0, 1.0), v(6.0, 9.0)), a);
        }
        Icon::Library | Icon::LibrarySave | Icon::LibraryAdd => {
            rr(Rect::from_min_size(v(-11.0, -8.0), Vec2::new(5.0, 17.0)), s);
            rr(Rect::from_min_size(v(-5.0, -8.0), Vec2::new(5.0, 17.0)), s);
            if icon == Icon::Library {
                // A third book leaning on the others.
                poly(vec![v(2.0, -6.5), v(6.5, -8.0), v(11.0, 7.5), v(6.5, 9.0), v(2.0, -6.5)], a);
            } else if icon == Icon::LibraryAdd {
                p.line_segment([v(7.0, -5.0), v(7.0, 5.0)], Stroke::new(2.0, accent));
                p.line_segment([v(2.0, 0.0), v(12.0, 0.0)], Stroke::new(2.0, accent));
            } else {
                p.line_segment([v(7.0, -9.0), v(7.0, 4.0)], a);
                poly(vec![v(3.5, 0.5), v(7.0, 4.0), v(10.5, 0.5)], a);
                p.line_segment([v(3.0, 9.0), v(11.0, 9.0)], a);
            }
        }
        Icon::Database => {
            let ell = |y: f32, half: bool| -> Vec<Pos2> {
                let n = 20;
                (0..=n).map(|i| {
                    let t = if half { std::f32::consts::PI * i as f32 / n as f32 } else { std::f32::consts::TAU * i as f32 / n as f32 };
                    v(9.0 * t.cos(), y + 3.5 * t.sin())
                }).collect()
            };
            poly(ell(-7.0, false), s);
            p.line_segment([v(-9.0, -7.0), v(-9.0, 7.0)], s);
            p.line_segment([v(9.0, -7.0), v(9.0, 7.0)], s);
            poly(ell(7.0, true), s);
            poly(ell(0.0, true), a);
        }
        Icon::Plug => {
            rr(Rect::from_min_max(v(-7.0, -3.0), v(7.0, 5.0)), s);
            p.line_segment([v(-3.0, -3.0), v(-3.0, -9.0)], s);
            p.line_segment([v(3.0, -3.0), v(3.0, -9.0)], s);
            poly(vec![v(0.0, 5.0), v(0.0, 8.0), v(5.0, 10.0), v(10.0, 10.0)], a);
        }
        Icon::WorkOrders => {
            // A clipboard of work orders (the ERP's jobs).
            rr(Rect::from_min_max(v(-8.0, -8.0), v(8.0, 10.0)), s);
            p.rect_filled(Rect::from_min_max(v(-4.0, -11.0), v(4.0, -6.5)), CornerRadius::same(1), ink);
            for (y, x1) in [(-3.0, 5.0), (1.0, 5.0), (5.0, 2.0)] {
                p.line_segment([v(-5.0, y), v(x1, y)], a);
            }
        }
        Icon::Tag => {
            // A labor ticket: a sheet of paper with a bar code.
            rr(Rect::from_min_max(v(-8.0, -10.0), v(8.0, 10.0)), s);
            p.line_segment([v(-5.0, -6.0), v(5.0, -6.0)], Stroke::new(1.2, ink));
            p.line_segment([v(-5.0, -3.0), v(2.0, -3.0)], Stroke::new(1.2, ink));
            for (k, x) in [-5.0f32, -3.5, -1.5, 0.0, 1.0, 3.0, 4.5].into_iter().enumerate() {
                let w = if k % 3 == 0 { 1.6 } else { 0.9 };
                p.line_segment([v(x, 1.5), v(x, 7.0)], Stroke::new(w, accent));
            }
        }
        Icon::Verify => {
            p.circle_stroke(c, 9.5, s);
            poly(vec![v(-4.5, 0.0), v(-1.0, 4.0), v(5.0, -4.0)], Stroke::new(2.2, accent));
        }
        Icon::Play => {
            p.add(EShape::convex_polygon(vec![v(-5.0, -8.0), v(8.0, 0.0), v(-5.0, 8.0)], if mono { ink } else { accent }, Stroke::NONE));
        }
        Icon::Pause => {
            let col = if mono { ink } else { accent };
            p.rect_filled(Rect::from_min_size(v(-6.0, -8.0), Vec2::new(4.0, 16.0)), CornerRadius::same(1), col);
            p.rect_filled(Rect::from_min_size(v(2.0, -8.0), Vec2::new(4.0, 16.0)), CornerRadius::same(1), col);
        }
        Icon::StepBack | Icon::StepFwd => {
            // One step: a single outlined triangle (Beginning / End add a bar).
            let d = if icon == Icon::StepFwd { 1.0 } else { -1.0 };
            let tri = if d > 0.0 { vec![v(-5.0, -8.0), v(6.0, 0.0), v(-5.0, 8.0), v(-5.0, -8.0)] } else { vec![v(5.0, -8.0), v(5.0, 8.0), v(-6.0, 0.0), v(5.0, -8.0)] };
            poly(tri, Stroke::new(1.9, accent));
        }
        Icon::Text => {
            p.line_segment([v(-8.0, -8.0), v(8.0, -8.0)], Stroke::new(2.0, ink));
            p.line_segment([v(0.0, -8.0), v(0.0, 7.0)], Stroke::new(2.0, ink));
            p.line_segment([v(-4.0, 7.0), v(4.0, 7.0)], s);
            p.line_segment([v(-10.0, 11.0), v(10.0, 11.0)], a);
        }
        Icon::Gear => {
            let pts: Vec<Pos2> = (0..32)
                .map(|i| {
                    let t = i as f32 / 32.0 * std::f32::consts::TAU;
                    let tooth = matches!(i % 4, 0 | 1);
                    let rad = if tooth { 10.0 } else { 7.2 };
                    v(rad * t.cos(), rad * t.sin())
                })
                .collect();
            p.add(EShape::closed_line(pts, s));
            p.circle_stroke(c, 3.2, a);
        }
        Icon::Dimension => {
            p.line_segment([v(-10.0, -7.0), v(-10.0, 7.0)], s);
            p.line_segment([v(10.0, -7.0), v(10.0, 7.0)], s);
            p.line_segment([v(-9.0, 0.0), v(9.0, 0.0)], a);
            poly(vec![v(-5.5, -3.0), v(-9.0, 0.0), v(-5.5, 3.0)], a);
            poly(vec![v(5.5, -3.0), v(9.0, 0.0), v(5.5, 3.0)], a);
        }
        Icon::Points => {
            p.circle_stroke(c, 6.5, s);
            for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                p.line_segment([v(dx * 8.0, dy * 8.0), v(dx * 11.0, dy * 11.0)], s);
            }
            p.circle_filled(c, 2.4, accent);
        }
        Icon::Panels => {
            let w = Rect::from_center_size(c, Vec2::new(22.0, 18.0));
            p.rect_filled(Rect::from_min_max(w.min, Pos2::new(w.left() + 7.0, w.bottom())), CornerRadius::same(3), with_alpha(accent, 70));
            rr(w, s);
            p.line_segment([Pos2::new(w.left() + 7.0, w.top()), Pos2::new(w.left() + 7.0, w.bottom())], a);
        }
        Icon::Missing => {
            let w = Rect::from_center_size(c, Vec2::new(20.0, 20.0));
            let q = [w.left_top(), w.right_top(), w.right_bottom(), w.left_bottom(), w.left_top()];
            p.extend(EShape::dashed_line(&q, Stroke::new(1.4, ink), 3.0, 2.0));
            p.text(c, Align2::CENTER_CENTER, "?", FontId::proportional(14.0), accent);
        }
        Icon::Shapes => {
            p.circle_stroke(v(-3.5, 3.0), 6.5, s);
            rr(Rect::from_min_size(v(0.0, -10.0), Vec2::splat(10.0)), a);
        }
        Icon::Stock => {
            // Three sheets, each a little higher and further left.
            for k in 0..3 {
                let off = Vec2::new(3.0 - 3.0 * k as f32, 5.0 - 5.0 * k as f32);
                let r = Rect::from_center_size(c + off, Vec2::new(18.0, 8.0));
                let st = if k == 2 { a } else { s };
                if k < 2 {
                    p.rect_filled(r, CornerRadius::same(2), th().panel);
                }
                p.rect_stroke(r, CornerRadius::same(2), st, egui::StrokeKind::Middle);
            }
        }
        Icon::Ortho => {
            // A right angle marked 90°: lines go straight across or straight up.
            poly(vec![v(-9.0, -10.0), v(-9.0, 8.0), v(10.0, 8.0)], s);
            poly(vec![v(-9.0, 3.0), v(-4.0, 3.0), v(-4.0, 8.0)], a);
            p.text(v(3.0, -2.0), Align2::CENTER_CENTER, "90°", FontId::proportional(9.0), accent);
        }
        Icon::SkipStart | Icon::SkipEnd => {
            let d = if icon == Icon::SkipEnd { 1.0 } else { -1.0 };
            for k in 0..2 {
                let x0 = -8.0 + 7.0 * k as f32;
                let tri = if d > 0.0 { vec![v(x0, -6.5), v(x0 + 7.0, 0.0), v(x0, 6.5)] } else { vec![v(-x0, -6.5), v(-x0, 6.5), v(-x0 - 7.0, 0.0)] };
                p.add(EShape::convex_polygon(tri, accent, Stroke::NONE));
            }
            p.line_segment([v(9.5 * d, -7.0), v(9.5 * d, 7.0)], Stroke::new(2.2, ink));
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_center_size(c, Vec2::splat(14.0)), CornerRadius::same(2), accent);
        }
        Icon::OpenPart => {
            // A window holding one part: open the part in its own view.
            let w = Rect::from_min_max(v(-11.0, -9.0), v(11.0, 9.0));
            rr(w, s);
            p.line_segment([v(-11.0, -5.0), v(11.0, -5.0)], s);
            poly(vec![v(-5.0, -2.0), v(1.0, -2.0), v(1.0, 2.0), v(5.0, 2.0), v(5.0, 6.0), v(-5.0, 6.0), v(-5.0, -2.0)], a);
        }
        Icon::Toolpath => {
            // A part with the cutting path running round it, arrows showing the
            // direction, and the pierce point: machine automatically.
            rr(Rect::from_center_size(c, Vec2::splat(10.0)), Stroke::new(1.4, ink));
            let o = Rect::from_center_size(c, Vec2::splat(19.0));
            poly(vec![v(-9.5, 2.0), o.left_top(), o.right_top(), o.right_bottom(), o.left_bottom(), v(-9.5, 5.0)], a);
            for (tip, l, r) in [((0.0, -9.5), (-3.0, -12.0), (-3.0, -7.0)), ((9.5, 0.0), (7.0, -3.0), (12.0, -3.0)), ((0.0, 9.5), (3.0, 7.0), (3.0, 12.0))] {
                poly(vec![v(l.0, l.1), v(tip.0, tip.1), v(r.0, r.1)], a);
            }
            p.circle_filled(v(-9.5, 2.0), 2.4, accent);
        }
        Icon::Kerf => {
            // The contour, the beam's centre line offset from it by half the
            // kerf (dashed), and the offset marked with an arrow.
            let inner = Rect::from_center_size(c + Vec2::new(-1.0, 0.0), Vec2::new(13.0, 13.0));
            rr(inner, s);
            let o = inner.expand(4.0);
            let q = [o.left_top(), o.right_top(), o.right_bottom(), o.left_bottom(), o.left_top()];
            p.extend(EShape::dashed_line(&q, Stroke::new(1.5, accent), 2.5, 2.0));
            p.line_segment([Pos2::new(inner.right(), c.y), Pos2::new(o.right() + 2.5, c.y)], Stroke::new(1.3, accent));
            poly(vec![Pos2::new(o.right(), c.y - 2.5), Pos2::new(o.right() + 2.5, c.y), Pos2::new(o.right(), c.y + 2.5)], Stroke::new(1.3, accent));
        }
        Icon::CutLine => {
            let sh = Rect::from_center_size(c, Vec2::new(24.0, 18.0));
            rr(sh, s);
            for (x0, y0, x1, y1) in [(5.5, 8.0, 11.0, 2.5), (5.5, 1.0, 11.0, -4.5), (5.5, -6.0, 8.5, -9.0)] {
                p.line_segment([v(x0, y0), v(x1, y1)], Stroke::new(1.0, with_alpha(accent, 170)));
            }
            p.line_segment([v(3.5, -9.0), v(3.5, 9.0)], Stroke::new(2.2, accent));
        }
        Icon::PickOrder => {
            poly(vec![v(-9.0, -9.0), v(-9.0, 5.0), v(-5.5, 1.5), v(-2.5, 8.0), v(0.0, 7.0), v(-3.0, 0.5), v(2.0, 0.5), v(-9.0, -9.0)], s);
            p.circle_stroke(v(6.0, -5.0), 5.0, a);
            p.text(v(6.0, -5.0), Align2::CENTER_CENTER, "1", FontId::proportional(8.5), accent);
        }
        Icon::PlaceLead => {
            poly(vec![v(-10.0, 9.0), v(-10.0, 1.0), v(10.0, 1.0), v(10.0, 9.0)], s);
            p.circle_filled(v(-7.0, -8.0), 2.4, accent);
            p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [v(-7.0, -8.0), v(-1.0, -8.0), v(-5.0, 1.0), v(3.0, 1.0)], false, Color32::TRANSPARENT, a,
            ));
            p.line_segment([v(3.0, 1.0), v(9.0, 1.0)], a);
            poly(vec![v(5.5, -2.5), v(9.0, 1.0), v(5.5, 4.5)], a);
        }
        Icon::PlaceJoint => {
            p.rect_filled(Rect::from_min_max(v(-3.5, -5.0), v(3.5, 6.0)), 0, with_alpha(accent, 45));
            for d in [-1.0, 1.0] {
                poly(vec![v(d * 10.0, 9.0), v(d * 10.0, 0.0), v(d * 3.5, 0.0)], s);
                p.line_segment([v(d * 3.5, -5.0), v(d * 3.5, 6.0)], a);
                p.line_segment([v(d * 5.5, 4.5), v(d * 8.0, 7.0)], Stroke::new(1.1, ink));
            }
        }
        Icon::TextOnEdge => {
            p.line_segment([v(-6.0, -9.0), v(6.0, -9.0)], s);
            p.line_segment([v(0.0, -9.0), v(0.0, 3.0)], s);
            p.line_segment([v(-10.0, 8.0), v(10.0, 8.0)], a);
            for x in [-9.0, 9.0] { p.circle_filled(v(x, 8.0), 2.1, accent); }
        }
        Icon::EditText => {
            p.line_segment([v(-10.0, -8.0), v(1.0, -8.0)], s);
            p.line_segment([v(-4.5, -8.0), v(-4.5, 6.0)], s);
            poly(vec![v(-1.0, 9.5), v(0.0, 5.0), v(8.0, -5.0), v(11.0, -2.5), v(3.0, 7.5), v(-1.0, 9.5)], a);
        }
        Icon::Contours => {
            // An L-shaped part with a square hole: its outer and inner contours.
            poly(vec![v(-10.0, -9.0), v(2.0, -9.0), v(2.0, -1.0), v(10.0, -1.0), v(10.0, 9.0), v(-10.0, 9.0), v(-10.0, -9.0)], s);
            rr(Rect::from_min_size(v(-6.0, -1.0), Vec2::new(6.0, 6.0)), a);
        }
        Icon::SimWindow => {
            rr(Rect::from_min_max(v(-11.0, -8.0), v(11.0, 9.0)), s);
            p.line_segment([v(-11.0, -4.0), v(11.0, -4.0)], s);
            p.add(EShape::convex_polygon(vec![v(-3.0, -1.0), v(4.0, 2.5), v(-3.0, 6.0)], accent, Stroke::NONE));
        }
        Icon::Info => {
            p.circle_stroke(c, 9.5, s);
            p.circle_filled(v(0.0, -4.5), 1.5, accent);
            p.line_segment([v(0.0, -1.0), v(0.0, 5.5)], Stroke::new(2.0, accent));
        }
        Icon::SizeBands => {
            for (k, (w, y)) in [(6.0, -7.0), (12.0, 0.0), (20.0, 7.0)].into_iter().enumerate() {
                let r = Rect::from_min_size(v(-10.0, y - 2.5), Vec2::new(w, 5.0));
                if k == 2 {
                    p.rect_filled(r, CornerRadius::same(2), accent);
                } else {
                    p.rect_stroke(r, CornerRadius::same(2), s, egui::StrokeKind::Middle);
                }
            }
        }
        Icon::Smooth => {
            // A radius drawn as three straight lines with their points, and
            // inside it the true arc they become.
            let arc = |r: f32, n: usize| -> Vec<Pos2> {
                (0..=n)
                    .map(|k| {
                        let t = std::f32::consts::FRAC_PI_2 * k as f32 / n as f32;
                        v(-10.0 + r * t.sin(), 10.0 - r * t.cos())
                    })
                    .collect()
            };
            let facets = arc(19.0, 3);
            for q in &facets {
                p.circle_filled(*q, 1.6, ink);
            }
            poly(facets, Stroke::new(1.3, ink));
            poly(arc(12.0, 24), a);
        }
        Icon::SheetNav => {
            let back = Rect::from_center_size(v(2.0, -2.0), Vec2::new(14.0, 11.0));
            p.rect_filled(back, CornerRadius::same(2), with_alpha(accent, 60));
            rr(back, Stroke::new(1.3, ink));
            let front = Rect::from_center_size(v(-1.0, 2.0), Vec2::new(14.0, 11.0));
            p.rect_filled(front, CornerRadius::same(2), th().card);
            rr(front, s);
            poly(vec![v(-10.0, -1.0), v(-13.0, 2.0), v(-10.0, 5.0)], a);
            poly(vec![v(11.0, -1.0), v(14.0, 2.0), v(11.0, 5.0)], a);
        }
        Icon::MoveArrows => {
            p.line_segment([v(-10.0, 0.0), v(10.0, 0.0)], s);
            p.line_segment([v(0.0, -10.0), v(0.0, 10.0)], s);
            for (dx, dy) in [(1.0f32, 0.0f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                let tip = v(dx * 11.0, dy * 11.0);
                let side = Vec2::new(-dy, dx) * 3.5;
                let back = Vec2::new(dx, dy) * -4.0;
                poly(vec![tip + back + side, tip, tip + back - side], a);
            }
        }
        Icon::Bevel => {
            // A plate in section with one edge cut at an angle.
            let pts = vec![v(-11.0, -5.0), v(4.0, -5.0), v(10.0, 6.0), v(-11.0, 6.0), v(-11.0, -5.0)];
            p.add(EShape::convex_polygon(pts[..4].to_vec(), with_alpha(accent, 45), Stroke::NONE));
            poly(pts, s);
            p.line_segment([v(4.0, -5.0), v(4.0, 9.0)], Stroke::new(1.0, ink.gamma_multiply(0.6)));
            let arc: Vec<Pos2> = (0..=6).map(|i| {
                let t = (i as f32 / 6.0) * 0.5;
                v(4.0, -5.0) + Vec2::new(t.sin() * 9.0, t.cos() * 9.0)
            }).collect();
            poly(arc, a);
        }
        Icon::FollowHead => {
            // View corners round a cutting head.
            for (dx, dy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let k = v(dx * 11.0, dy * 10.0);
                poly(vec![k + Vec2::new(-dx * 5.0, 0.0), k, k + Vec2::new(0.0, -dy * 5.0)], s);
            }
            let head = vec![v(-4.0, -6.0), v(4.0, -6.0), v(4.0, -1.0), v(1.5, 4.0), v(-1.5, 4.0), v(-4.0, -1.0)];
            p.add(EShape::convex_polygon(head, accent, Stroke::NONE));
            p.circle_filled(v(0.0, 6.5), 1.6, accent);
        }
        Icon::StandardLeads => {
            // A lead-in on a part corner, and a small table it comes from.
            poly(vec![v(-11.0, 1.0), v(1.0, 1.0), v(1.0, 11.0)], s);
            p.line_segment([v(-6.0, 6.0), v(1.0, 1.0)], a);
            p.circle_filled(v(-6.0, 6.0), 2.0, accent);
            let t = Rect::from_min_size(v(2.0, -11.0), Vec2::new(10.0, 9.0));
            rr(t, Stroke::new(1.3, ink));
            p.line_segment([Pos2::new(t.left(), t.top() + 3.0), Pos2::new(t.right(), t.top() + 3.0)], Stroke::new(1.0, ink));
            p.line_segment([Pos2::new(t.left(), t.top() + 6.0), Pos2::new(t.right(), t.top() + 6.0)], Stroke::new(1.0, ink));
            p.line_segment([Pos2::new(t.center().x, t.top()), Pos2::new(t.center().x, t.bottom())], Stroke::new(1.0, ink));
        }
        Icon::OrderMarks => {
            rr(Rect::from_center_size(c, Vec2::new(22.0, 18.0)), s);
            poly(vec![v(-7.0, 4.0), v(-3.0, -3.0), v(1.0, 3.0), v(5.0, -4.0), v(8.0, 1.0)], a);
        }
        Icon::OrderCut => {
            rr(Rect::from_center_size(c, Vec2::new(22.0, 18.0)), s);
            for x in [-5.0, 5.0] {
                p.circle_stroke(v(x, 0.0), 3.5, a);
            }
            p.extend(EShape::dashed_line(&[v(-1.5, 0.0), v(1.5, 0.0)], Stroke::new(1.0, accent), 1.5, 1.5));
        }
        Icon::BreakAt => {
            // A line with a break in it, the break point marked.
            p.line_segment([v(-11.0, 4.0), v(-2.0, 4.0)], s);
            p.line_segment([v(2.0, 4.0), v(11.0, 4.0)], s);
            p.circle_filled(v(0.0, 4.0), 2.4, accent);
            poly(vec![v(-3.0, -9.0), v(0.0, -3.0), v(3.0, -9.0)], a);
        }
        Icon::Trim | Icon::TrimMany => {
            // The base line across, and lines that should stop on it; what
            // runs past it is dashed (cut away).
            p.line_segment([v(-11.0, -2.0), v(11.0, -2.0)], a);
            let xs: &[f32] = if icon == Icon::Trim { &[0.0] } else { &[-6.0, 0.0, 6.0] };
            for &x in xs {
                p.line_segment([v(x, -2.0), v(x, 10.0)], s);
                for y in [-5.0f32, -9.5] {
                    p.line_segment([v(x, y), v(x, y - 2.5)], Stroke::new(1.3, ink));
                }
            }
        }
        Icon::Corner => {
            // Two lines meeting at a corner, their crossed ends dashed.
            poly(vec![v(-7.0, 10.0), v(-7.0, -4.0), v(10.0, -4.0)], s);
            p.circle_filled(v(-7.0, -4.0), 2.0, accent);
            for y in [-7.0f32, -11.0] {
                p.line_segment([v(-7.0, y), v(-7.0, y - 2.0)], Stroke::new(1.3, ink));
            }
            for x in [-10.0f32, -14.0] {
                p.line_segment([v(x, -4.0), v(x + 2.0, -4.0)], Stroke::new(1.3, ink));
            }
        }
        Icon::Bridge => {
            // A slot cut in two by a strip of material.
            rr(Rect::from_min_max(v(-11.0, -6.0), v(-2.5, 6.0)), s);
            rr(Rect::from_min_max(v(2.5, -6.0), v(11.0, 6.0)), s);
            p.rect_filled(Rect::from_min_max(v(-1.5, -6.0), v(1.5, 6.0)), CornerRadius::ZERO, accent);
        }
        Icon::OrderQuality => {
            for (k, y) in [-6.0f32, 0.0, 6.0].into_iter().enumerate() {
                let sw = Rect::from_center_size(v(-6.0, y), Vec2::splat(4.5));
                if k == 1 {
                    p.rect_filled(sw, CornerRadius::same(1), accent);
                    p.line_segment([v(-1.0, y), v(9.0, y)], a);
                } else {
                    p.rect_stroke(sw, CornerRadius::same(1), Stroke::new(1.2, ink), egui::StrokeKind::Middle);
                    p.line_segment([v(-1.0, y), v(7.0, y)], Stroke::new(1.3, ink));
                }
            }
        }
        Icon::Reverse => {
            p.circle_stroke(c, 8.0, Stroke::new(1.4, ink));
            poly(vec![v(-3.0, -11.0), v(1.0, -8.0), v(-3.0, -5.0)], a);
            poly(vec![v(3.0, 5.0), v(-1.0, 8.0), v(3.0, 11.0)], a);
        }
        Icon::ZoomIn | Icon::ZoomOut => {
            p.circle_stroke(v(-2.0, -2.0), 6.5, s);
            p.line_segment([v(3.0, 3.0), v(9.0, 9.0)], Stroke::new(2.2, ink));
            p.line_segment([v(-5.5, -2.0), v(1.5, -2.0)], Stroke::new(1.6, accent));
            if icon == Icon::ZoomIn {
                p.line_segment([v(-2.0, -5.5), v(-2.0, 1.5)], Stroke::new(1.6, accent));
            }
        }
        Icon::CheckDrawing => {
            poly(vec![v(-10.0, -9.0), v(0.0, -9.0), v(0.0, -3.0), v(4.0, -3.0)], Stroke::new(1.3, ink));
            p.circle_stroke(v(1.0, 0.0), 6.0, a);
            p.line_segment([v(5.5, 4.5), v(10.0, 9.5)], Stroke::new(2.4, accent));
        }
        Icon::Cycles => {
            // Two sheets, one behind the other, and a loop: the same sheet again.
            let back = Rect::from_center_size(c + Vec2::new(2.5, -2.5), Vec2::new(16.0, 12.0));
            p.rect_stroke(back, CornerRadius::same(2), s, egui::StrokeKind::Middle);
            let front = Rect::from_center_size(c + Vec2::new(-2.5, 2.5), Vec2::new(16.0, 12.0));
            p.rect_filled(front, CornerRadius::same(2), th().panel);
            p.rect_stroke(front, CornerRadius::same(2), s, egui::StrokeKind::Middle);
            turn(front.center(), 3.5, 4.6, Stroke::new(1.5, if mono { ink } else { accent }));
        }
        Icon::NestSheet => {
            // The return arrow occupies the open corner of the sheet.
            poly(vec![v(11.0, -3.0), v(11.0, -9.0), v(-11.0, -9.0), v(-11.0, 8.0), v(-2.0, 8.0)], s);
            p.rect_filled(Rect::from_min_max(v(-8.0, -6.0), v(-3.0, 5.0)), 1, ink);
            p.rect_filled(Rect::from_min_max(v(-1.0, -6.0), v(7.0, -3.0)), 1, ink);
            Mark::Refresh.paint(p, Rect::from_center_size(v(6.0, 5.5), Vec2::splat(15.0)), accent, accent);
        }
    }
}

/// Keep the picture used in the ribbon beside the same action in a menu.
pub fn action_button(ui: &mut egui::Ui, label: &str, icon: Icon) -> egui::Response {
    let mark = egui::Atom::paint(Vec2::splat(23.0), move |ui, a| draw_icon(ui.painter(), a.rect, icon, !ui.is_enabled()));
    let title = if icon == Icon::Remove { RichText::new(label).color(th().warn_fg) } else { RichText::new(label) };
    ui.button((mark, title))
}

/// Give custom-painted buttons the same keyboard cues as native controls.
fn command_focus(ui: &egui::Ui, resp: &egui::Response, label: &str, enabled: bool) {
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label.replace('\n', " ")));
    if enabled && resp.has_focus() {
        ui.painter().rect_stroke(resp.rect, 7, Stroke::new(1.5, th().accent_fg), egui::StrokeKind::Inside);
    }
}

fn command_label(ui: &egui::Ui, label: &str, ink: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(label.to_string(), FontId::proportional(12.0), ink, width);
    job.halign = egui::Align::Center;
    ui.painter().layout_job(job)
}

/// Big ribbon button: a picture with a (possibly two-line) caption below.
pub(crate) fn ribbon_button(ui: &mut egui::Ui, icon: Icon, label: &str, active: bool, enabled: bool) -> egui::Response {
    ribbon_button_ex(ui, icon, label, active, enabled, false)
}

/// Modern ribbon button: flat until hovered, a soft tint when hovered,
/// an accent tint with a pill marker when switched on, and a solid accent
/// fill for the main action (`primary`).
pub(crate) fn ribbon_button_ex(ui: &mut egui::Ui, icon: Icon, label: &str, active: bool, enabled: bool, primary: bool) -> egui::Response {
    // The first big button of a ribbon group lends the group its icon for
    // when the group has to fold into one button.
    ui.ctx().data_mut(|d| {
        let first = d.get_temp_mut_or_default::<Option<Option<Icon>>>(egui::Id::unique(GROUP_ICON));
        if let Some(None) = first {
            *first = Some(Some(icon));
        }
    });
    let t = th();
    let text_col = if !enabled {
        with_alpha(t.text_dim, 160)
    } else if primary {
        Color32::WHITE
    } else if active {
        t.accent_fg
    } else {
        t.text
    };
    let galley = command_label(ui, label, text_col, 70.0);
    let w = galley.size().x.max(36.0) + 12.0;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 70.0), sense);
    let hover = ui.ctx().animate_bool_with_time(resp.id.with("hover"), enabled && resp.hovered(), 0.12);
    let pressed = enabled && resp.is_pointer_button_down_on();
    let p = ui.painter();
    let card = rect.shrink(1.0);
    let radius = CornerRadius::same(8);
    let ir = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 21.0), Vec2::new(32.0, 32.0));
    if primary && enabled {
        let base = if pressed { darker(t.accent, 0.85) } else { lerp_color(t.accent, Color32::WHITE, 0.10 * hover) };
        p.rect_filled(card.translate(Vec2::new(0.0, 2.0)), radius, with_alpha(t.accent, (50.0 + 50.0 * hover) as u8));
        p.rect_filled(card, radius, base);
        draw_icon_with(p, ir, icon, Color32::WHITE, Color32::WHITE, true);
    } else {
        if active {
            p.rect_filled(card, radius, t.accent_soft);
            p.rect_stroke(card, radius, Stroke::new(1.0, t.accent_border), egui::StrokeKind::Inside);
            // The "on" marker always sits at the top edge, the same place on
            // every button whatever its label (it never covers text there).
            let y = rect.top() + 3.5;
            let pill = Rect::from_center_size(Pos2::new(rect.center().x, y), Vec2::new(16.0, 3.0));
            p.rect_filled(pill, CornerRadius::same(2), t.accent_fg);
            // And a tick in the corner: this setting is ON (not a command).
            let cc = Pos2::new(rect.right() - 8.0, rect.top() + 9.0);
            p.circle_filled(cc, 5.5, t.accent);
            let st = Stroke::new(1.4, Color32::WHITE);
            p.line_segment([cc + Vec2::new(-2.5, 0.2), cc + Vec2::new(-0.7, 2.0)], st);
            p.line_segment([cc + Vec2::new(-0.7, 2.0), cc + Vec2::new(2.6, -1.8)], st);
        } else if hover > 0.0 || pressed {
            let fill = if pressed { t.pressed } else { with_alpha(t.hover, (hover * 255.0) as u8) };
            p.rect_filled(card, radius, fill);
        }
        let lift = if pressed { 1.0 } else { -1.0 * hover };
        draw_icon(p, ir.translate(Vec2::new(0.0, lift)), icon, !enabled);
    }
    let gpos = Pos2::new(rect.center().x, rect.top() + 39.0);
    p.galley(gpos, galley, text_col);
    command_focus(ui, &resp, label, enabled);
    resp
}

/// A command in a ribbon button's menu: its picture and name on one line,
/// `width` wide; a submenu's (`more`) with an arrow at the right. Its hover
/// card says what it does; one that can't be used now (`why_not`) is greyed
/// out and its card says why.
pub(crate) fn menu_item(ui: &mut egui::Ui, icon: Icon, label: &str, sentence: &str, why_not: Option<&str>, width: f32, more: bool) -> egui::Response {
    let t = th();
    let enabled = why_not.is_none();
    let col = if enabled { t.text } else { with_alpha(t.text_dim, 160) };
    let galley = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(13.0), col);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width.max(galley.size().x + 52.0), 24.0), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    if enabled && resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(5), t.hover);
    }
    let ir = Rect::from_center_size(Pos2::new(rect.left() + 14.0, rect.center().y), Vec2::splat(22.0));
    let (ink, acc) = if enabled { (t.text, t.accent_fg) } else { (with_alpha(t.text_dim, 150), with_alpha(t.text_dim, 150)) };
    draw_icon_with(&p.clone().with_clip_rect(rect), ir, icon, ink, acc, false);
    p.galley(Pos2::new(rect.left() + 30.0, rect.center().y - galley.size().y / 2.0), galley, col);
    if more {
        let a = Pos2::new(rect.right() - 10.0, rect.center().y);
        Mark::Chevron(Dir::Right).paint(p, Rect::from_center_size(a, Vec2::splat(15.0)), col, col);
    }
    command_focus(ui, &resp, label, enabled);
    resp.on_hover_ui(|ui| command_card(ui, icon, label, sentence, why_not))
}

/// A command's hover card: its name in bold beside its picture, one plain
/// sentence on what it does, and why it can't be used now (`why_not`).
pub(crate) fn command_card(ui: &mut egui::Ui, icon: Icon, title: &str, sentence: &str, why_not: Option<&str>) {
    let t = th();
    ui.set_max_width(290.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(26.0, 24.0), Sense::hover());
        draw_icon_with(ui.painter(), r, icon, t.text, t.accent_fg, false);
        ui.label(RichText::new(title).strong().size(13.5).color(t.text_strong));
    });
    ui.label(RichText::new(sentence).size(12.5));
    if let Some(w) = why_not {
        ui.label(RichText::new(w).size(12.0).color(t.warn_fg));
    }
}

/// A small ribbon button: its picture and label on one line, three to a
/// column (Office's small buttons), for groups that would be too wide with
/// big ones. Lit like a big button when `active`.
pub(crate) fn ribbon_small(ui: &mut egui::Ui, icon: Icon, label: &str, active: bool, enabled: bool) -> egui::Response {
    let t = th();
    let col = if !enabled { with_alpha(t.text_dim, 160) } else if active { t.accent_fg } else { t.text };
    let galley = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(12.5), col);
    // Open job has a menu chevron after its label.
    let extra = if icon == Icon::Folder { 48.0 } else { 36.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(galley.size().x + extra, 22.0), if enabled { Sense::click() } else { Sense::hover() });
    let hover = ui.ctx().animate_bool_with_time(resp.id.with("h"), enabled && resp.hovered(), 0.1);
    let p = ui.painter();
    if active {
        p.rect_filled(rect, CornerRadius::same(6), t.accent_soft);
    } else if hover > 0.0 {
        p.rect_filled(rect, CornerRadius::same(6), with_alpha(t.hover, (hover * 255.0) as u8));
    }
    let ir = Rect::from_center_size(Pos2::new(rect.left() + 13.0, rect.center().y), Vec2::splat(22.0));
    let (ink, acc) = if enabled { (t.text, t.accent_fg) } else { (with_alpha(t.text_dim, 150), with_alpha(t.text_dim, 150)) };
    draw_icon_with(&p.clone().with_clip_rect(rect.expand(1.0)), ir, icon, ink, acc, false);
    p.galley(Pos2::new(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0), galley, col);
    command_focus(ui, &resp, label, enabled);
    resp
}

/// How one ribbon fits its window, Office-style: the width each group took
/// when last shown in full, and which groups are folded into a single
/// drop-down button because the window is too narrow for all of them.
#[derive(Clone, Default)]
struct RibbonFit {
    full: Vec<f32>,
    folded: Vec<f32>,
    /// Each group's first big button's icon (shown on its folded button).
    icons: Vec<Option<Icon>>,
    /// Each group's fold priority (see `fold_priority`).
    prio: Vec<u8>,
    fold: Vec<bool>,
    next: usize,
}

/// Which groups fold first when a ribbon is too wide: the least needed (low
/// numbers) go first, so what starts or finishes a job — the job itself,
/// nesting, output, and on the Technology tab what the commands apply to —
/// stays open longest.
fn fold_priority(title: &str) -> u8 {
    match title {
        "Move" => 0,
        "Sheets" => 1,
        "Edit" => 2,
        "Remnants" => 3,
        "Modify" => 6,
        "Insert" => 7,
        "Job" | "Output" | "Jobs" => 8,
        "Nest" | "Apply to" | "Machining" | "Simulate" => 9,
        _ => 5,
    }
}

/// Where `ribbon_group` finds the fit of the ribbon being drawn (only set
/// while `App::ribbon` draws, so groups elsewhere never fold).
const RIBBON_FIT_CUR: &str = "ribbon_fit_cur";
/// Collects the icon of the first big button drawn in a group: `None` when not
/// collecting, `Some(None)` while waiting for it.
const GROUP_ICON: &str = "ribbon_group_icon";
/// Width of a folded group before it has been measured.
const FOLDED_W: f32 = 84.0;

/// Which groups fold so the ribbon fits `avail`: none when everything fits;
/// otherwise the lowest-priority groups first (the rightmost among equals),
/// one at a time, until the rest fits.
pub(crate) fn ribbon_fit_plan(full: &[f32], folded: &[f32], prio: &[u8], avail: f32) -> Vec<bool> {
    let n = full.len();
    let fw = |i: usize| folded.get(i).copied().filter(|w| *w > 0.0).unwrap_or(FOLDED_W);
    let mut fold = vec![false; n];
    let mut total: f32 = full.iter().sum();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| (prio.get(i).copied().unwrap_or(5), std::cmp::Reverse(i)));
    let mut folded_order = vec![];
    for i in order {
        if total <= avail {
            break;
        }
        total += fw(i) - full[i];
        fold[i] = true;
        folded_order.push(i);
    }
    // A wide group may have had to fold after smaller ones: open those smaller,
    // less needed groups again where they fit in the room it left.
    if let Some(&last) = folded_order.last() {
        let p_last = prio.get(last).copied().unwrap_or(5);
        for &i in folded_order.iter().rev().skip(1) {
            if prio.get(i).copied().unwrap_or(5) < p_last && total + full[i] - fw(i) <= avail {
                total += full[i] - fw(i);
                fold[i] = false;
            }
        }
    }
    fold
}

/// A ribbon group: its controls with the group's name centred underneath —
/// or, when the window is too narrow, one button with the group's name that
/// shows the group's controls in a drop-down.
pub(crate) fn ribbon_group(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    ribbon_group_noted(ui, title, None, add)
}

/// `ribbon_group` with a short note after the group's name in the accent
/// colour (e.g. "all parts", when the group's commands change every part).
pub(crate) fn ribbon_group_noted(ui: &mut egui::Ui, title: &str, note: Option<&str>, add: impl FnOnce(&mut egui::Ui)) {
    let slot = ui.ctx().data_mut(|d| {
        let cur = d.get_temp::<Option<egui::Id>>(egui::Id::unique(RIBBON_FIT_CUR)).flatten()?;
        let f = d.get_temp_mut_or_default::<RibbonFit>(cur);
        let i = f.next;
        f.next += 1;
        let icon = f.icons.get(i).copied().flatten();
        if f.prio.len() <= i {
            f.prio.resize(i + 1, 5);
        }
        f.prio[i] = fold_priority(title);
        Some((cur, i, i < f.full.len() && f.fold.get(i).copied().unwrap_or(false), icon))
    });
    let folded = slot.is_some_and(|s| s.2);
    let group_icon = slot.and_then(|s| s.3);
    let top = ui.cursor().top();
    let x0 = ui.cursor().left();
    ui.vertical(|ui| {
        if folded {
            let resp = ui.horizontal(|ui| {
                ui.set_min_height(70.0);
                folded_group_button(ui, title, group_icon)
            });
            let resp = resp.inner;
            // The button carries the group's name, so the caption row stays empty.
            ui.add_space(14.0 + ui.spacing().item_spacing.y);
            egui::Popup::from_toggle_button_response(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ui.vertical(|ui| {
                    let inner = ui.horizontal(|ui| {
                        ui.set_min_height(70.0);
                        ui.spacing_mut().item_spacing.x = 2.0;
                        add(ui);
                    });
                    let w = inner.response.rect.width().max(40.0);
                    ui.add_sized([w, 14.0], egui::Label::new(RichText::new(title).size(11.5).color(th().text_dim)));
                });
            });
        } else {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(GROUP_ICON), Some(None::<Icon>)));
            let inner = ui.horizontal(|ui| {
                ui.set_min_height(70.0);
                ui.spacing_mut().item_spacing.x = 2.0;
                add(ui);
            });
            let first = ui.ctx().data_mut(|d| d.get_temp::<Option<Option<Icon>>>(egui::Id::unique(GROUP_ICON)).flatten().flatten());
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(GROUP_ICON), None::<Option<Icon>>));
            if let Some((id, i, _, _)) = slot {
                ui.ctx().data_mut(|d| {
                    let f = d.get_temp_mut_or_default::<RibbonFit>(id);
                    if f.icons.len() <= i {
                        f.icons.resize(i + 1, None);
                    }
                    f.icons[i] = first;
                });
            }
            // Every group's caption sits on one line across the ribbon, even
            // when a group of form fields is a little taller than the buttons.
            let w = inner.response.rect.width().max(40.0);
            let font = FontId::proportional(12.0);
            let mut job = egui::text::LayoutJob::default();
            job.append(title, 0.0, egui::TextFormat::simple(font.clone(), th().text_dim));
            if let Some(n) = note {
                job.append(&format!(" · {n}"), 0.0, egui::TextFormat::simple(font.clone(), th().accent_fg));
            }
            let galley = ui.painter().layout_job(job);
            let tw = galley.size().x;
            let (cap, _) = ui.allocate_exact_size(Vec2::new(w.max(tw), 14.0), Sense::hover());
            let y = top + 70.0 + ui.spacing().item_spacing.y + 7.0;
            ui.painter().galley(Pos2::new(cap.center().x - tw / 2.0, y - galley.size().y / 2.0), galley, th().text_dim);
        }
    });
    ui.add_space(5.0);
    let x = ui.cursor().left();
    ui.painter().line_segment([Pos2::new(x, top + 8.0), Pos2::new(x, top + 78.0)], Stroke::new(1.0, th().border));
    ui.add_space(7.0);
    if let Some((id, i, folded, _)) = slot {
        let w = ui.cursor().left() - x0;
        ui.ctx().data_mut(|d| {
            let f = d.get_temp_mut_or_default::<RibbonFit>(id);
            let v = if folded { &mut f.folded } else { &mut f.full };
            if v.len() <= i {
                v.resize(i + 1, 0.0);
            }
            v[i] = w;
        });
    }
}

/// The button a folded ribbon group shows: the group's own icon (its first
/// command's) and its name with a caret — click for the group's commands.
fn folded_group_button(ui: &mut egui::Ui, title: &str, icon: Option<Icon>) -> egui::Response {
    let t = th();
    let galley = command_label(ui, title, t.text, 90.0);
    let w = galley.size().x.max(38.0) + 18.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 70.0), Sense::click());
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let hover = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered(), 0.12);
    let p = ui.painter();
    let card = rect.shrink(1.0);
    if open {
        p.rect_filled(card, CornerRadius::same(8), t.accent_soft);
        p.rect_stroke(card, CornerRadius::same(8), Stroke::new(1.0, t.accent_border), egui::StrokeKind::Inside);
    } else if hover > 0.0 {
        p.rect_filled(card, CornerRadius::same(8), with_alpha(t.hover, (hover * 255.0) as u8));
    }
    let ir = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 21.0), Vec2::new(32.0, 32.0));
    // Groups whose first command's icon would mislead when folded.
    let icon = match title {
        "Sheets" => Some(Icon::SheetNav),
        "Move" => Some(Icon::MoveArrows),
        _ => icon,
    };
    match icon {
        Some(i) => draw_icon(p, ir, i, false),
        None => {
            for (k, (dx, dy)) in [(-5.5, -5.5), (5.5, -5.5), (-5.5, 5.5), (5.5, 5.5)].into_iter().enumerate() {
                let tile = Rect::from_center_size(ir.center() + Vec2::new(dx, dy), Vec2::splat(8.5));
                if k == 0 {
                    p.rect_filled(tile, CornerRadius::same(2), t.accent_fg);
                } else {
                    p.rect_stroke(tile, CornerRadius::same(2), Stroke::new(1.4, t.text), egui::StrokeKind::Inside);
                }
            }
        }
    }
    let gpos = Pos2::new(rect.center().x, rect.top() + 39.0);
    let cc = if galley.rows.len() > 1 {
        Pos2::new(rect.right() - 10.0, ir.center().y)
    } else {
        Pos2::new(rect.center().x, gpos.y + galley.size().y + 6.0)
    };
    p.galley(gpos, galley, t.text);
    Mark::Chevron(Dir::Down).paint(p, Rect::from_center_size(cc, Vec2::splat(16.0)), t.text_dim, t.text_dim);
    command_focus(ui, &resp, title, true);
    resp.on_hover_text(format!("{title}: its commands (the window is too narrow to show them all)"))
}

/// UX2: the part's settings, not a count of cuts in a generated program.
pub fn cut_settings(part: &Part) -> String {
    let mut text = match part.tech {
        None => "Automatic settings".to_owned(),
        Some(t) => {
            let mut detail = if t.joint_every > 0.0 {
                "Custom settings · Automatic joint spacing".to_owned()
            } else {
                format!("Custom settings · {} micro-joint{}", t.micro_joints, if t.micro_joints == 1 { "" } else { "s" })
            };
            let picked = t.joint_picks.iter().flatten().count();
            if picked > 0 { detail.push_str(&format!(" + {picked} by hand")); }
            detail
        }
    };
    if part.rots.grain {
        text.push_str(&format!(" · Grain {}", engine::grain::lock_of(part).label()));
    }
    text
}

/// Title bar of a docked pane.
pub fn pane_header(ui: &mut egui::Ui, title: &str) {
    let t = th();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::ZERO, t.pane_header);
    p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, t.border));
    p.text(rect.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, title, FontId::proportional(13.0), t.text_strong);
}

pub(crate) fn check_mark(p: &egui::Painter, at: Pos2, size: f32) {
    p.add(EShape::line(
        vec![at + Vec2::new(-size * 0.5, 0.0), at + Vec2::new(-size * 0.1, size * 0.45), at + Vec2::new(size * 0.6, -size * 0.55)],
        Stroke::new(2.2, th().ok_fg),
    ));
}

/// Small rounded label "chip".
pub(crate) fn chip(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) -> egui::Response {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(9, 2))
        .show(ui, |ui| ui.label(RichText::new(text).size(12.0).color(fg)))
        .response
}

fn row(ui: &mut egui::Ui, k: &str, v: String) {
    // A detail row (label starting with spaces) is dimmer than a total.
    let detail = k.starts_with("  ");
    // The row's stripe runs edge to edge; the text keeps a little inset.
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.label(if detail { RichText::new(k).color(th().text_dim) } else { RichText::new(k) });
    });
    // Numbers line up on the right of their column.
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.add_space(6.0);
        ui.label(if detail { RichText::new(v).color(th().text_dim) } else { RichText::new(v).strong() });
    });
    ui.end_row();
}

/// A small ▾ button beside a field that opens a list under it (the Sheet
/// tab's common thicknesses and sheet sizes); a click in the list closes it.
fn drop_list(ui: &mut egui::Ui, tip: &str, add: impl FnOnce(&mut egui::Ui)) {
    let resp = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding.x = 4.0;
            ui.add(egui::Button::new(Mark::Chevron(Dir::Down).atom(14.0)).min_size(Vec2::new(20.0, 20.0)))
        })
        .inner
        .on_hover_text(tip);
    egui::Popup::from_toggle_button_response(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClick).show(|ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        add(ui);
    });
}

/// Height of one row of a ribbon form (the Sheet tab): a field's name above
/// the field. Two rows fill a group exactly, so the rows of every group line
/// up across the ribbon.
const FORM_ROW_H: f32 = 34.0;

/// A ribbon form: rows of named fields (`form_row`, `form_field`), with the
/// fields a little lower than elsewhere so two rows fit a group.
pub(crate) fn form(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.spacing_mut().interact_size.y = 20.0;
        ui.spacing_mut().button_padding.y = 2.0;
        add(ui);
    });
}

/// One row of a ribbon form, top-aligned at its fixed height.
pub(crate) fn form_row(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
        ui.set_min_height(FORM_ROW_H);
        ui.spacing_mut().item_spacing.x = 10.0;
        add(ui);
    });
}

/// A field with its name above it. The response covers both (for its tooltip).
pub(crate) fn form_field<R>(ui: &mut egui::Ui, name: impl Into<egui::WidgetText>, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        let name: egui::WidgetText = name.into();
        ui.label(match name {
            egui::WidgetText::Text(t) => egui::WidgetText::from(RichText::new(t).size(10.5).color(th().text_dim)),
            other => other,
        });
        add(ui)
    })
}

/// Height of the ribbon bar: a group (big buttons and caption) plus the bar's margins.
pub const RIBBON_H: f32 = 98.0;

/// A soft fade along the bottom of a scrolled area when more content is below,
/// so a pane or dialog that ends mid-form says "there's more" (with its scroll bar).
pub(crate) fn fade_if_more<R>(ui: &egui::Ui, out: &egui::scroll_area::ScrollAreaOutput<R>) {
    let r = out.inner_rect;
    let hidden = out.content_size.y - out.state.clamped_offset().y - r.height();
    if hidden > 2.0 {
        let h = 26.0_f32.min(hidden + 6.0);
        let bg = ui.visuals().panel_fill;
        let strip = Rect::from_min_max(Pos2::new(r.left(), r.bottom() - h), Pos2::new(r.right() - 10.0, r.bottom()));
        paint_gradient(ui.painter(), strip, [with_alpha(bg, 0), with_alpha(bg, 0), bg, bg]);
    }
}

/// Where a main dialog first opens: centred across the window, just below the
/// ribbon, so it never covers the title row, the workspace switch or the tabs.
pub(crate) fn dialog_pos(ctx: &egui::Context) -> Pos2 {
    let r = ctx.content_rect();
    Pos2::new(r.center().x, r.top() + 176.0)
}

/// A bold section title with a little room above the rows it heads.
fn section_heading(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).size(13.5).strong().color(th().text_strong));
    ui.add_space(2.0);
}

fn fmt_time(secs: f64) -> String {
    let s = secs.round() as u64;
    if s >= 3600 { format!("{} h {:02} min", s / 3600, (s % 3600) / 60) } else { format!("{} min {:02} s", s / 60, s % 60) }
}

/// Gallery of part shapes (like a parametric-parts library): click one to add it.
/// Most library parts shown in the Add product menu (the rest via search
/// or the Library window).
pub const MENU_LIBRARY_PARTS: usize = 8;

/// Add product's "From the library" part: the library's parts of the job's
/// material and thickness to pick from, or why the Library can't be listed.
pub(crate) fn library_parts_section(app: &mut App, ui: &mut egui::Ui) {
    // Preprogrammed parts from this app's library (as Lantek's "Parts
    // From Database": products with their own technology).
    hrow(ui, RichText::new("From the library").strong().color(th().text_strong), |ui| ui.add(egui::TextEdit::singleline(&mut app.libui.part_search).hint_text("🔍 name or folder").desired_width(150.0)));
    // Lantek lists products of the job's material and thickness
    // (PK3); "all" drops both filters.
    let job_mat = app.mat_thk(app.spec.material, app.spec.thickness);
    ui.checkbox(&mut app.libui.part_all, RichText::new(format!("Every material — not only {job_mat}")).size(11.5));
    ui.add_space(4.0);
    let needle = app.libui.part_search.to_lowercase();
    let (mat, thk) = if app.libui.part_all { (None, crate::library::THICKNESS_FILTER_MIN - 1.0) } else { (Some(app.spec.material), app.spec.thickness) };
    // Each part with its folder: its path in the Library's part folders
    // (JX20), searched by too.
    let found: Vec<(u64, crate::nest::Part, bool, String, String, String)> = app
        .libui
        .products
        .iter()
        .map(|(e, p)| (e, p, app.libui.part_folder(e.id)))
        .filter(|(e, _, folder)| crate::library::product_matches(e, folder, mat, thk, &needle))
        .take(MENU_LIBRARY_PARTS)
        .map(|(e, p, folder)| (e.id, p.clone(), e.tech, app.mat_thk(e.material, e.thickness), e.saved_note(&app.clock), folder))
        .collect();
    if let Some(e) = app.libui.error.clone() {
        // Unreachable, not empty (LB11).
        let (again, folder) = ui
            .scope(|ui| {
                ui.set_max_width(440.0);
                crate::libui::unreachable_note(ui, &e)
            })
            .inner;
        if again {
            app.lib_retry();
        }
        if folder {
            app.open_settings(crate::settings_ui::Section::Folders);
            ui.close();
        }
    } else if app.libui.products.is_empty() {
        ui.label(RichText::new("No parts in the library yet — set a part's technology, then \"Save to library\" in Part Properties.").size(11.5).color(th().text_dim));
    } else if found.is_empty() {
        ui.label(RichText::new("No library part matches.").size(11.5).color(th().text_dim));
    }
    let mut pick: Option<u64> = None;
    egui::Grid::new("lib_gallery").spacing([6.0, 6.0]).show(ui, |ui| {
        for (k, (id, part, tech, info, saved, folder)) in found.iter().enumerate() {
            let (r, cell) = ui.allocate_exact_size(Vec2::new(104.0, 104.0), Sense::click());
            let hov = ui.ctx().animate_bool_with_time(cell.id.with("lg"), cell.hovered(), 0.1);
            let p = ui.painter();
            p.rect_filled(r, CornerRadius::same(8), lerp_color(th().hover, th().accent_soft, hov));
            // Its folder (JX20) in a small line on top, the end of a long path kept.
            let top = if folder.is_empty() { 10.0 } else { 20.0 };
            if !folder.is_empty() {
                // Clear of the technology mark in the corner.
                let room = if *tech { 13 } else { 17 };
                let shown: String = if folder.chars().count() > room { format!("…{}", folder.chars().skip(folder.chars().count() + 1 - room).collect::<String>()) } else { folder.clone() };
                p.text(Pos2::new(r.left() + 6.0, r.top() + 9.0), Align2::LEFT_CENTER, shown, FontId::proportional(9.5), th().text_dim);
            }
            let area = Rect::from_min_max(r.min + Vec2::new(14.0, top), Pos2::new(r.right() - 14.0, r.bottom() - 38.0));
            part_thumb(p, part, area, 0.5, lerp_color(th().hover, th().accent_soft, hov));
            let name: String = if part.name.chars().count() > 14 { format!("{}…", part.name.chars().take(13).collect::<String>()) } else { part.name.clone() };
            p.text(Pos2::new(r.center().x, r.bottom() - 25.0), Align2::CENTER_CENTER, name, FontId::proportional(11.5), th().text_strong);
            p.text(Pos2::new(r.center().x, r.bottom() - 11.0), Align2::CENTER_CENTER, info, FontId::proportional(10.0), th().text_dim);
            if *tech {
                let b = Rect::from_min_size(Pos2::new(r.right() - 20.0, r.top() + 4.0), Vec2::new(16.0, 16.0));
                crate::controls::settings_mark(p, b.center());
            }
            // Its folder (JX20), and who last saved it, and when (LB6).
            let folder = if folder.is_empty() { "\nAt the top of the part folders".to_string() } else { format!("\nIn part folder {folder}") };
            let saved = if saved.is_empty() { String::new() } else { format!("\n{saved}") };
            if cell.on_hover_text(format!("{} — {info}{}{folder}{saved}", part.name, if *tech { " · with its technology" } else { "" })).clicked() {
                pick = Some(*id);
            }
            if k % 4 == 3 {
                ui.end_row();
            }
        }
    });
    let mut all = false;
    all |= !app.libui.products.is_empty() && ui.button(format!("All {} library parts…", app.libui.products.len())).clicked();
    if let Some(id) = pick {
        app.add_library_product(id);
        ui.close();
    }
    if all {
        app.open_library_products();
        ui.close();
    }
}

pub(crate) fn add_part_menu(app: &mut App, resp: &egui::Response) {
    if resp.clicked() && !app.libui.loaded {
        app.lib_refresh();
    }
    egui::Popup::menu(resp).show(|ui| {
        library_parts_section(app, ui);
        ui.separator();
        ui.label(RichText::new("Blank shapes").strong().color(th().text_strong));
        ui.add_space(4.0);
        egui::Grid::new("part_gallery").spacing([6.0, 6.0]).show(ui, |ui| {
            for (k, sh) in Shape::ALL.into_iter().enumerate() {
                let (w, h) = match sh {
                    Shape::Strip => (600.0, 60.0),
                    Shape::SlottedPlate => (400.0, 140.0),
                    Shape::LBracket => (200.0, 160.0),
                    _ => (200.0, 200.0),
                };
                let sample = Part { name: String::new(), shape: sh, w, h, qty: 1, rotate: true, color: k + 4, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![] };
                let (r, cell) = ui.allocate_exact_size(Vec2::new(104.0, 92.0), Sense::click());
                let hov = ui.ctx().animate_bool_with_time(cell.id.with("g"), cell.hovered(), 0.1);
                let p = ui.painter();
                p.rect_filled(r, CornerRadius::same(8), lerp_color(th().hover, th().accent_soft, hov));
                if hov > 0.0 {
                    p.rect_stroke(r, CornerRadius::same(8), Stroke::new(1.0, with_alpha(th().accent_border, (hov * 255.0) as u8)), egui::StrokeKind::Inside);
                }
                let area = Rect::from_min_max(r.min + Vec2::new(14.0, 10.0), Pos2::new(r.right() - 14.0, r.bottom() - 26.0));
                part_thumb(p, &sample, area, 0.5, lerp_color(th().hover, th().accent_soft, hov));
                p.text(Pos2::new(r.center().x, r.bottom() - 13.0), Align2::CENTER_CENTER, sh.label(), FontId::proportional(11.5), th().text);
                if cell.clicked() {
                    app.add_part(sh);
                    ui.close();
                }
                if k % 4 == 3 {
                    ui.end_row();
                }
            }
        });
    });
}

impl App {
    /// Window title row with a small quick-access toolbar on the left.
    pub fn title_row(&mut self, ui: &mut egui::Ui) {
        let full = ui.max_rect();
        let narrow = ui.ctx().content_rect().width() < 1200.0;
        let left = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            // File commands first, as in most desktop programs; then editing,
            // then the job's own commands.
            let small = [Icon::New, Icon::Folder, Icon::Save, Icon::Undo, Icon::Redo, Icon::NestAll, Icon::Export, Icon::Times, Icon::Fit];
            let tips = ["New job", "Open job: recent job files and Library jobs (Ctrl+O browses for a file)", "Save job (Ctrl+S)", "Undo (Ctrl+Z)", "Redo (Ctrl+Y)", "Nest all (F5)", "Export CNC for every sheet", "Times and costs", "Fit sheet"];
            for (ic, tip) in small.into_iter().zip(tips) {
                if matches!(ic, Icon::Undo | Icon::NestAll) {
                    // A thin divider between file, editing and job commands.
                    let (r, _) = ui.allocate_exact_size(Vec2::new(5.0, 22.0), Sense::hover());
                    ui.painter().line_segment([Pos2::new(r.center().x, r.top() + 4.0), Pos2::new(r.center().x, r.bottom() - 4.0)], Stroke::new(1.0, th().border));
                }
                let enabled = match ic {
                    Icon::Undo => !self.undo.is_empty(),
                    Icon::Redo => !self.redo.is_empty(),
                    _ => true,
                };
                let (r, resp) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::click());
                let hov = ui.ctx().animate_bool_with_time(resp.id.with("qa"), enabled && resp.hovered(), 0.1);
                if hov > 0.0 {
                    ui.painter().rect_filled(r, CornerRadius::same(5), with_alpha(th().hover, (hov * 255.0) as u8));
                }
                command_focus(ui, &resp, tip, enabled);
                draw_icon(&ui.painter_at(r.expand(2.0)), r, ic, !enabled);
                if ic == Icon::Folder {
                    // The same recent-jobs list as Home › Open job ▾.
                    let resp = resp.on_hover_text(tip);
                    egui::Popup::from_toggle_button_response(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| self.open_job_menu(ui));
                    continue;
                }
                if resp.on_hover_text(tip).clicked() && enabled {
                    match ic {
                        Icon::NestAll => self.run_nesting(),
                        Icon::New => self.new_job(),
                        Icon::Folder => self.open_job_dialog(),
                        Icon::Save => self.save_job(false),
                        Icon::Export => self.export_checked(),
                        Icon::Undo => self.undo(),
                        Icon::Redo => self.redo(),
                        Icon::Times => self.show_times = !self.show_times,
                        _ => {
                            self.sheet_view = crate::view::ViewState::Fit;
                        }
                    }
                }
            }
            let left = ui.next_widget_position().x + 10.0;
            if narrow {
                self.window_commands(ui);
            }
            left
        }).inner;
        let n = self.result.sheets.len();
        let title = if let (crate::Screen::Part, Some(i)) = (self.screen, self.shown_part()) {
            // Like the original drawing module: "Drawing - <part> (<machine> / <material> / <thickness>) - [<database>]".
            format!(
                "Drawing - {} ({} / {} / {:.4}) - [{}]",
                self.parts[i].name,
                self.machine_name(),
                crate::engine::material::name_or(self.spec.material, "?").to_uppercase(),
                self.spec.thickness / self.unit().factor(),
                self.db_label()
            )
        } else if self.screen == crate::Screen::Part3D {
            let part = self.shown_tube().map_or(String::new(), |i| format!(" - {}", self.tube_parts()[i].name));
            format!("Tube cutting - Part 3D - {}{part}", self.job_name)
        } else if self.screen == crate::Screen::Jobs {
            // Original title rule (MECHANICS.md "Mechanics read from the original" #8): "(screen) - " prefix, then
            // "<order> - [<database>] - <app>", or "[<database>] - <app>" with no order.
            if self.job_name.is_empty() {
                format!("Jobs (CAM) - [{}] - Sheet Nesting", self.db_label())
            } else {
                format!("Jobs (CAM) - {} - [{}] - Sheet Nesting", self.job_name, self.db_label())
            }
        } else {
            format!(
                "Nesting and machining - {} - {}{} [sheet {} of {}]",
                self.job_name,
                if n > 0 { "1W " } else { "" },
                self.sheet_label(self.cur_sheet, 0),
                if n > 0 { self.cur_sheet + 1 } else { 0 },
                n
            )
        };
        // Keep even long job and library names clear of both toolbars.
        let right = full.right() - if narrow { 235.0 } else { 10.0 };
        let mut job = egui::text::LayoutJob::simple_singleline(title.clone(), FontId::proportional(13.0), th().text_dim);
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - left).max(1.0));
        let galley = ui.painter().layout_job(job);
        let x = (full.center().x - galley.size().x * 0.5).min(right - galley.size().x).max(left);
        let r = Rect::from_min_size(Pos2::new(x, full.center().y - galley.size().y * 0.5), galley.size());
        ui.painter().galley(r.min, galley, th().text_dim);
        ui.interact(r, ui.make_persistent_id("window_title"), Sense::hover()).on_hover_text(title);
    }

    pub fn ribbon_tabs(&mut self, ui: &mut egui::Ui) {
        let narrow = ui.ctx().content_rect().width() < 1200.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(4.0);
            // APP-37: the workspace first (2D cutting or Tube cutting); its
            // screens follow. A screen only one workspace has brings that
            // workspace with it, whatever opened it.
            if let Some(w) = crate::Workspace::of(self.screen) {
                self.workspace = w;
            }
            let pick = egui::Frame::new().fill(th().hover).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::same(2)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let mut pick = None;
                for w in crate::Workspace::ALL {
                    let on = self.workspace == w;
                    let label = match w {
                        crate::Workspace::Cutting2D => ui.selectable_label(on, RichText::new("2D cutting").size(13.0).strong()),
                        crate::Workspace::Tube => ui.selectable_label(on, RichText::new("Tube cutting").size(13.0).strong()),
                    };
                    if label.clicked() && !on {
                        pick = Some(w);
                    }
                }
                pick
            });
            if let Some(w) = pick.inner {
                self.store_job();
                self.workspace = w;
                // The Jobs screen is in both; another screen goes to the
                // workspace's own work.
                if self.screen != crate::Screen::Jobs {
                    self.screen = if w == crate::Workspace::Tube { crate::Screen::Part3D } else { crate::Screen::Nesting };
                }
                if !matches!(self.tab, Tab::Home | Tab::Sheet | Tab::Technology | Tab::View | Tab::Machining | Tab::Simulation) || w == crate::Workspace::Tube {
                    self.tab = Tab::Home;
                }
            }
            ui.add_space(10.0);
            // Segmented switch: the workspace's screens (2D: Jobs, Nesting,
            // Part; Tube: Jobs, Part 3D).
            let screens = self.workspace.screens();
            let (track, _) = ui.allocate_exact_size(Vec2::new((if narrow { 62.0 } else { 72.0 }) * screens.len() as f32, 26.0), Sense::hover());
            ui.painter().rect_filled(track, CornerRadius::same(8), th().hover);
            let seg_w = track.width() / screens.len() as f32;
            let target = screens.iter().position(|s| s.0 == self.screen).unwrap_or(0) as f32;
            let k = ui.ctx().animate_value_with_time(ui.make_persistent_id(("ws_knob", self.workspace as u8)), target, 0.18);
            let knob = Rect::from_min_size(Pos2::new(track.left() + 2.0 + k * seg_w, track.top() + 2.0), Vec2::new(seg_w - 4.0, track.height() - 4.0));
            ui.painter().rect_filled(knob, CornerRadius::same(6), th().accent);
            for (idx, &(ws, label)) in screens.iter().enumerate() {
                let r = Rect::from_min_size(Pos2::new(track.left() + idx as f32 * seg_w, track.top()), Vec2::new(seg_w, track.height()));
                let resp = ui.interact(r, ui.make_persistent_id(("ws", idx)), Sense::click());
                let on = self.screen == ws;
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, label));
                if resp.has_focus() {
                    ui.painter().rect_stroke(r, 6, Stroke::new(1.5, th().accent_fg), egui::StrokeKind::Inside);
                }
                let col = if on { Color32::WHITE } else if resp.hovered() { th().text_strong } else { th().text_dim };
                ui.painter().text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(13.0), col);
                if resp.clicked() && !on {
                    self.store_job();
                    if ws == crate::Screen::Part {
                        if let Some(i) = self.sel_part.filter(|&i| i < self.parts.len()).or((!self.parts.is_empty()).then_some(0)) {
                            self.open_part(i);
                        }
                    } else if ws == crate::Screen::Part3D {
                        self.screen = ws;
                        self.tab = Tab::Home;
                    } else {
                        self.screen = ws;
                        // The Drawing-only tabs don't exist outside an opened part.
                        if matches!(self.tab, Tab::Notes | Tab::Utilities) {
                            self.tab = Tab::Home;
                        }
                    }
                }
            }
            // A divider: the switch picks the screen, the tabs pick the ribbon.
            ui.add_space(10.0);
            let (d, _) = ui.allocate_exact_size(Vec2::new(1.0, 22.0), Sense::hover());
            ui.painter().rect_filled(d, CornerRadius::ZERO, th().border);
            ui.add_space(10.0);
            // An opened part has the Drawing module's own tabs (Ui\Drawing.xml).
            let tabs: &[(Tab, &str)] = if self.screen == crate::Screen::Part {
                let all: &[(Tab, &str)] = &[(Tab::Home, "Home"), (Tab::Technology, "Technology"), (Tab::Machining, "Machining"), (Tab::View, "View"), (Tab::Simulation, "Simulation"), (Tab::Notes, "Notes"), (Tab::Utilities, "Utilities")];
                if crate::drawing::utility_tab_shown(&self.dv) { all } else { &all[..6] }
            } else if matches!(self.screen, crate::Screen::Jobs | crate::Screen::Part3D) {
                // The job manager has one ribbon; the sheet tabs belong to
                // Nesting. Part 3D has the job's commands.
                &[(Tab::Home, "Home")]
            } else {
                &[(Tab::Home, "Home"), (Tab::Sheet, "Sheet"), (Tab::Technology, "Technology"), (Tab::Machining, "Machining"), (Tab::View, "View"), (Tab::Simulation, "Simulation")]
            };
            for &(t, name) in tabs {
                let selected = self.tab == t || tabs.len() == 1;
                let col = if selected { th().text_strong } else { th().text_dim };
                let galley = ui.painter().layout_no_wrap(name.to_string(), FontId::proportional(13.0), col);
                let gap = if narrow { 16.0 } else { 28.0 };
                let (r, resp) = ui.allocate_exact_size(Vec2::new(galley.size().x + gap, 24.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, name));
                if resp.has_focus() {
                    ui.painter().rect_stroke(r, 6, Stroke::new(1.5, th().accent_fg), egui::StrokeKind::Inside);
                }
                let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered() && !selected, 0.12);
                if !selected && h > 0.0 {
                    ui.painter().rect_filled(r.shrink2(Vec2::new(2.0, 2.0)), CornerRadius::same(6), with_alpha(th().hover, (h * 255.0) as u8));
                }
                // Animated underline that grows from the centre.
                let u = ui.ctx().animate_bool_with_time(resp.id.with("u"), selected, 0.18);
                if u > 0.0 {
                    let line = Rect::from_center_size(Pos2::new(r.center().x, r.bottom() - 2.0), Vec2::new((r.width() - 16.0) * u, 3.0));
                    ui.painter().rect_filled(line, CornerRadius::same(2), th().accent_fg);
                }
                ui.painter().galley(r.center() - galley.size() / 2.0 - Vec2::new(0.0, 1.0), galley, col);
                if resp.clicked() {
                    self.tab = t;
                }
            }
            if !narrow {
                self.window_commands(ui);
            }
        });
    }

    fn window_commands(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(8.0);
            self.theme_switch(ui);
            ui.add_space(8.0);
            let resp = ui.add(egui::Button::new("Options").selected(self.options_open));
            self.options_open ^= resp.clicked();
            let mut go: Option<crate::settings_ui::Section> = None;
            let mut browse = false;
            egui::Popup::from_response(&resp)
                .kind(egui::PopupKind::Menu)
                .open_bool(&mut self.options_open)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .width(270.0)
                .show(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if menu_row(ui, Icon::Gear, "All settings…", "Ctrl + ,") {
                        go = Some(crate::settings_ui::Section::General);
                    }
                    browse |= menu_row(ui, Icon::Database, "Browse database", "");
                    // Light / dark is the switch beside this menu (and
                    // Settings → Appearance, which also follows Windows).
                    ui.separator();
                    ui.label(RichText::new("Go to settings").size(12.0).color(th().text_dim));
                    use crate::settings_ui::Section::*;
                    for (icon, label, hint, section) in [(Icon::Preferences, "General", "warnings, commands", General), (Icon::Appearance, "Appearance", "light, dark or Windows", Appearance), (Icon::CutTech, "Machines & output", "", Machines), (Icon::Keyboard, "Shortcuts", "keys and mouse", Shortcuts), (Icon::Info, "About", "", About)] {
                        if menu_row(ui, icon, label, hint) {
                            go = Some(section);
                        }
                    }
                });
            if let Some(s) = go {
                self.options_open = false;
                self.open_settings(s);
            }
            if browse {
                self.options_open = false;
                self.open_db_browser();
            }
            // FB1: Feedback on every screen, beside Options.
            ui.add_space(4.0);
            if ui.button("Feedback").on_hover_text("Tell us about a problem, an idea or a question").clicked() {
                self.open_feedback(ui.ctx());
            }
        });
    }

    /// Sliding sun / moon switch between light and dark mode.
    fn theme_switch(&mut self, ui: &mut egui::Ui) {
        let t = th();
        let (r, resp) = ui.allocate_exact_size(Vec2::new(58.0, 28.0), Sense::click());
        let dark = is_dark();
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, dark, "Dark mode"));
        let k = ui.ctx().animate_bool_with_time(resp.id.with("knob"), dark, 0.2);
        let hover = resp.hovered();
        let p = ui.painter();
        // Track: a pill, slightly tinted on hover.
        let track = if hover { lerp_color(t.hover, t.accent, 0.12) } else { t.hover };
        p.rect_filled(r, CornerRadius::same(14), track);
        p.rect_stroke(r, CornerRadius::same(14), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
        // Two slots; the round knob slides from the sun (light) to the moon (dark).
        let (ls, rs) = (Pos2::new(r.left() + 14.0, r.center().y), Pos2::new(r.right() - 14.0, r.center().y));
        let kc = ls + (rs - ls) * k;
        p.circle_filled(kc + Vec2::new(0.0, 1.0), 11.5, Color32::from_black_alpha(t.shadow.saturating_add(20)));
        p.circle_filled(kc, 11.0, t.card);
        p.circle_stroke(kc, 11.0, Stroke::new(1.0, with_alpha(t.accent, 90)));
        let sun_col = if dark { t.text_dim } else { Color32::from_rgb(245, 158, 11) };
        let moon_col = if dark { t.accent_fg } else { t.text_dim };
        // Sun: a small disc and eight short rays.
        let w = Stroke::new(1.5, sun_col);
        p.circle_filled(ls, 3.0, sun_col);
        for i in 0..8 {
            let d = Vec2::angled(i as f32 / 8.0 * std::f32::consts::TAU);
            p.line_segment([ls + d * 5.0, ls + d * 7.0], w);
        }
        // Moon: a crescent, filled when it's the active mode.
        if dark {
            p.circle_filled(rs, 6.0, moon_col);
            // The bite takes the colour of whatever is under it (knob or track).
            let under = lerp_color(track, t.card, ((k - 0.5) * 2.0).clamp(0.0, 1.0));
            p.circle_filled(rs + Vec2::new(2.9, -2.4), 5.1, under);
        } else {
            p.add(EShape::closed_line(crescent(rs, 6.0), Stroke::new(1.4, moon_col)));
        }
        if resp.on_hover_text(if dark { "Switch to light mode" } else { "Switch to dark mode" }).clicked() {
            crate::theme::set_dark(ui.ctx(), !is_dark());
            // A choice made by hand stops following Windows.
            self.follow_system = false;
        }
    }

    pub fn ribbon(&mut self, ui: &mut egui::Ui) {
        // Groups that don't fit fold, from the right, into one drop-down button
        // each (measured last frame). If even that is too wide the ribbon
        // scrolls sideways rather than squeezing labels into tall columns.
        let tab = if matches!(self.screen, crate::Screen::Jobs | crate::Screen::Part3D) { Tab::Home } else { self.tab };
        let fit = egui::Id::unique(("ribbon_fit", self.screen as u8, tab as u8));
        let avail = ui.available_width() - 4.0;
        ui.ctx().data_mut(|d| {
            let f = d.get_temp_mut_or_default::<RibbonFit>(fit);
            f.fold = ribbon_fit_plan(&f.full, &f.folded, &f.prio, avail);
            f.next = 0;
            d.insert_temp(egui::Id::unique(RIBBON_FIT_CUR), Some(fit));
        });
        egui::ScrollArea::horizontal()
            .id_salt(("ribbon", self.tab as u8))
            .auto_shrink([false, true])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ui.horizontal(|ui| {
                    ui.add_space(2.0);
                    match self.tab {
                        _ if self.screen == crate::Screen::Jobs => self.ribbon_jobs(ui),
                        _ if self.screen == crate::Screen::Part => self.ribbon_drawing(ui),
                        _ if self.screen == crate::Screen::Part3D => self.ribbon_tube(ui),
                        Tab::Home => self.ribbon_home(ui),
                        Tab::Sheet => self.ribbon_technology(ui),
                        Tab::Technology => self.ribbon_part_tech(ui),
                        Tab::View => self.ribbon_view(ui),
                        Tab::Machining if self.screen == crate::Screen::Nesting => self.ribbon_nest_machining(ui),
                        Tab::Simulation if self.screen == crate::Screen::Nesting => self.ribbon_nest_sim(ui),
                        _ => self.ribbon_home(ui),
                    }
                });
            });
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::unique(RIBBON_FIT_CUR), None::<egui::Id>);
            let f = d.get_temp_mut_or_default::<RibbonFit>(fit);
            let n = f.next;
            f.full.truncate(n);
            f.folded.truncate(n);
            f.icons.truncate(n);
            f.prio.truncate(n);
        });
    }

    /// The Job group: small buttons, as the job commands are also in the
    /// quick-access bar. `save_tip`: Save job's hover text, made as it is
    /// drawn.
    pub(crate) fn ribbon_job_group(&mut self, ui: &mut egui::Ui, save_tip: impl FnOnce(&App) -> String) {
        ribbon_group(ui, "Job", |ui| {
            small_column(ui, |ui| {
                if ribbon_small(ui, Icon::New, "New job", false, true).on_hover_text("Start an empty job").clicked() {
                    self.new_job();
                }
                let r = ribbon_small(ui, Icon::Folder, "Open job", false, true).on_hover_text("Recent jobs, the Library, or any job file (Ctrl + O)");
                Mark::Chevron(Dir::Down).paint(ui.painter(), Rect::from_center_size(r.rect.right_center() - Vec2::new(10.0, 0.0), Vec2::splat(15.0)), th().text_dim, th().text_dim);
                egui::Popup::menu(&r).show(|ui| self.open_job_menu(ui));
                if ribbon_small(ui, Icon::Save, "Save job", false, true).on_hover_text(save_tip(self)).clicked() {
                    self.save_job(false);
                }
            });
        });
    }

    fn ribbon_home(&mut self, ui: &mut egui::Ui) {
        let has_sheets = !self.result.sheets.is_empty();
        // The groups follow the job: the job itself, its parts, nesting, editing,
        // remnants, output; nudging (least used) comes last, so it is the first
        // to fold when the window is narrow.
        self.ribbon_job_group(ui, |a| {
            let saved = a.job_path.as_ref().map_or("not saved yet".to_string(), |p| p.display().to_string());
            format!("Save the job — products, sheets and cut lines (Ctrl + S; Ctrl + Shift + S to choose where)\n{saved}")
        });
        ribbon_group(ui, "Insert", |ui| {
            if ribbon_button(ui, Icon::Import, "Import\ndrawings", false, true)
                .on_hover_text("Add part drawings: DXF, DWG, Lantek MEC, IGES, PDF, ESSI, DSTV or GEO files (or drop them on the window)")
                .clicked()
            {
                self.import_dialog();
            }
            let r = ribbon_button(ui, Icon::AddPart, "Add\npart", false, true);
            add_part_menu(self, &r);
            let can_open = self.sel_part.is_some_and(|i| i < self.parts.len());
            if ribbon_button(ui, Icon::OpenPart, "Open\npart", false, can_open)
                .on_hover_text(if can_open { "Open the selected part on its own to apply technology (or double-click a part)" } else { "Pick a part first (in the list, on the sheet or in Parts View), or double-click one" })
                .clicked()
            {
                if let Some(i) = self.sel_part {
                    self.open_part(i);
                }
            }
        });
        ribbon_group(ui, "Nest", |ui| {
            if ribbon_button_ex(ui, Icon::NestAll, "Nest\nall", false, !self.parts.is_empty(), true).on_hover_text("Place every part (F5)").clicked() {
                self.run_nesting();
            }
            if ribbon_button(ui, Icon::NestSheet, "Re-nest\nsheet", false, self.result.sheets.get(self.cur_sheet).is_some_and(|s| !s.is_empty()))
                .on_hover_text("Nest only this sheet again: the parts already on it, on the same sheet — the other sheets stay as they are")
                .clicked()
            {
                self.renest_sheet();
            }
            if ribbon_button(ui, Icon::Stock, "Sheet\nstock", self.stockui.open, true).on_hover_text("Sheets and remnants in stock: put one on this sheet, or manage the stock").clicked() {
                self.stockui.open = !self.stockui.open;
                self.stockui.loaded = false;
            }
            // What Nest all will nest in, in view before nesting.
            ui.vertical(|ui| {
                ui.add_space(8.0);
                // A material the list doesn't have (deleted, or from another
                // Library) shows `?`, as every Material ▾ does (JOB-86, MA23).
                let mat = format!("{} · {} · {}", crate::engine::material::name_or(self.spec.material, "?"), self.unit().thickness(self.spec.thickness), gas_short(&engine::job_gas(&self.spec, &self.blm)));
                let resp = ui.add(egui::Button::new((RichText::new(mat).strong(), Mark::Chevron(Dir::Down).atom(15.0))).min_size(Vec2::new(120.0, 26.0))).on_hover_text("The job's material, thickness and gas — click to change them");
                // Change them in place; the rest of the sheet set-up is on the Sheet tab.
                egui::Popup::from_toggle_button_response(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    let before = self.spec.clone();
                    ui.set_min_width(300.0);
                    ui.label(RichText::new("Material").strong());
                    // MA23: the same grouped, searchable list as every Material ▾.
                    let in_stock = self.materials_in_stock(ui.ctx());
                    crate::matpick::list(ui, "home", &mut self.spec.material, &in_stock, 300.0, 220.0);
                    ui.add_space(4.0);
                    ui.label(RichText::new("Thickness").strong());
                    crate::units::thickness_inline(ui, &mut self.spec.thickness, self.cfg.nesting.units);
                    ui.add_space(4.0);
                    ui.label(RichText::new("Gas").strong()).on_hover_text(self.gas_tip());
                    let picked = ui.horizontal_wrapped(|ui| self.gas_choices(ui)).inner;
                    if let Some(g) = picked {
                        self.pick_gas(g);
                    }
                    let g = engine::job_gas(&self.spec, &self.blm);
                    if !g.own {
                        ui.label(RichText::new(format!("No gas of its own: cut with the machine's, {}.", gas_short(&g).trim_end_matches(" · machine's"))).size(11.5).color(th().text_dim));
                    }
                    ui.add_space(4.0);
                    ui.separator();
                    if ui.link("Sheet size, machine and spacing — Sheet tab").clicked() {
                        self.tab = Tab::Sheet;
                    }
                    self.after_material_edit(before);
                });
                ui.add_space(2.0);
                // Where the sheets come from, as the Sheet tab says (stock first, or this size).
                let on = self.nest_on(ui.ctx());
                let size = self.unit().size(self.spec.w, self.spec.h, 0);
                let colour = if on.warn() { th().warn_fg } else { th().text_dim };
                ui.label(RichText::new(on.short(&size)).size(11.5).color(colour)).on_hover_text(on.explain());
            });
        });
        ribbon_group(ui, "Edit", |ui| {
            small_column(ui, |ui| {
                if ribbon_small(ui, Icon::Undo, "Undo", false, !self.undo.is_empty()).on_hover_text("Ctrl+Z").clicked() {
                    self.undo();
                }
                if ribbon_small(ui, Icon::Redo, "Redo", false, !self.redo.is_empty()).on_hover_text("Ctrl+Y").clicked() {
                    self.redo();
                }
            });
        });
        let has = self.sel_placed.is_some();
        // Greyed-out part commands say why: they act on parts picked on the sheet.
        let need = |t: &str| if has { t.to_string() } else { format!("Click a part on the sheet first (Ctrl+A picks them all).\n{t}") };
        ribbon_group(ui, "Modify", |ui| {
            if ribbon_button(ui, Icon::Collision, "Collision", self.collision, true)
                .on_hover_text("Stop moved parts from overlapping")
                .clicked()
            {
                self.collision = !self.collision;
            }
            if ribbon_button(ui, Icon::Snap, "Snap", self.cfg.nesting.snap, true)
                .on_hover_text("Dragged parts snap to one part gap from a neighbour or to the margin when they come near (hold Alt while dragging to place freely)")
                .clicked()
            {
                self.cfg.nesting.snap = !self.cfg.nesting.snap;
                self.save_prefs();
            }
            // The part commands as small buttons, three to a column, so the
            // whole group fits beside the others on a 1440 px screen.
            small_column(ui, |ui| {
                if ribbon_small(ui, Icon::Copy, "Copy part", false, has).on_hover_text(need("Ctrl+D — copy the selected parts to the first free spot (or Ctrl+drag them to where you want the copy)")).clicked() {
                    self.duplicate_selected();
                }
                if ribbon_small(ui, Icon::RotateLeft, "Rotate 90°", false, has).on_hover_text(need("R — turn to the next allowed quarter turn about the selection's centre. Any angle: the turn bar under the selected parts, its round handle, Ctrl+Q / Ctrl+W (by the turn step) or Ctrl+T (type an angle)")).clicked() {
                    self.rotate_selected();
                }
                if ribbon_small(ui, Icon::Mirror, "Mirror", false, has).on_hover_text(need("M — mirror left↔right about the selection's centre; Shift+M top↔bottom")).clicked() {
                    self.mirror_selected(true);
                }
            });
            small_column(ui, |ui| {
                if ribbon_small(ui, Icon::Remove, "Remove part", false, has).on_hover_text(need("Del — take the selected parts off the sheet")).clicked() {
                    self.remove_selected();
                }
                if ribbon_small(ui, Icon::Clear, "Clear sheets", false, has_sheets).on_hover_text("Take every part off every sheet (Ctrl+Z undoes it)").clicked() {
                    self.clear();
                }
                let on = self.pattern_on();
                if ribbon_small(ui, Icon::Pattern, "Copy pattern", on, has || on)
                    .on_hover_text(need("Ctrl+C — the selected parts go on the pointer as a pattern: each click drops a copy and the pattern stays for the next. Copies use the pieces still to place; when one needs more than are left it asks: add extras or place just those left. Esc puts it away."))
                    .clicked()
                {
                    if on {
                        self.cancel_carry();
                    } else {
                        self.start_pattern(None);
                    }
                }
            });
        });
        ribbon_group(ui, "Remnants", |ui| {
            if ribbon_button(ui, Icon::Compact, "Compact\nto left", false, has_sheets)
                .on_hover_text("Slide parts left and down so one large remnant is left on the right")
                .clicked()
            {
                self.compact();
            }
            if ribbon_button(ui, Icon::CutLine, "Cut off\nleftover", false, has_sheets)
                .on_hover_text("Add a remnant line: the leftover part of the sheet is cut off and kept as a remnant in stock (more remnant tools on the Sheet tab)")
                .clicked()
            {
                self.auto_remnant_edge();
            }
        });
        ribbon_group(ui, "Output", |ui| {
            if ribbon_button(ui, Icon::Export, "Export\nCNC", false, has_sheets)
                .on_hover_text(crate::export_tip(self))
                .clicked()
            {
                self.export_checked();
            }
            // Cutting path and Machine program are on the View tab.
            self.show_times ^= ribbon_button(ui, Icon::Times, "Times and\ncosts", self.show_times, true).on_hover_text("How long the job takes on the machine, sheet by sheet, and what it costs (a panel beside the sheet)").clicked();
        });
        // Going between sheets is on the View tab, the drawing's ‹ › and the
        // right-click ring, so Home keeps room for its commands.
        let has = self.sel_placed.is_some();
        ribbon_group(ui, "Move", |ui| self.move_group(ui, has));
    }

    /// GS15: the job's gas pick, the five gases by name. A job without a gas
    /// of its own shows the machine's, marked so. Picking changes the job as
    /// the agents' `set-sheet gas=` does (`pick_job_gas`).
    pub(crate) fn gas_combo(&mut self, ui: &mut egui::Ui, id: &str, width: f32) {
        let shown = gas_short(&engine::job_gas(&self.spec, &self.blm));
        let mut picked = None;
        egui::ComboBox::from_id_salt(id)
            .width(width)
            .selected_text(shown)
            .show_ui(ui, |ui| picked = self.gas_choices(ui))
            .response
            .on_hover_text(self.gas_tip());
        if let Some(gas) = picked {
            self.pick_gas(gas);
        }
    }

    /// The five gases to pick from, the job's own marked; the one clicked.
    fn gas_choices(&self, ui: &mut egui::Ui) -> Option<crate::gas::Gas> {
        let g = engine::job_gas(&self.spec, &self.blm);
        let own = g.own.then(|| g.listed()).flatten();
        let mut picked = None;
        for gas in crate::gas::Gas::ALL {
            let what = if gas.program_name() == gas.name() { format!("{}: gas {} in the LC5 program", gas.name(), gas.number()) } else { format!("{}: gas {} in the LC5 program, written {}", gas.name(), gas.number(), gas.program_name()) };
            if ui.selectable_label(own == Some(gas), gas.name()).on_hover_text(what).clicked() {
                picked = Some(gas);
            }
        }
        picked
    }

    /// What the gas pick's hover says: the job's gas and what follows it, or
    /// that the job has none of its own.
    fn gas_tip(&self) -> String {
        let g = engine::job_gas(&self.spec, &self.blm);
        if g.own {
            format!("The gas this job is cut with: {}. Its LC5 programs name it, and it picks the machine table section and the technology record, so leads, automatic micro-joints, speeds and times follow it. Changing it keeps the nested sheets.", g.label())
        } else {
            format!(
                "This job has no gas of its own: it was saved before jobs carried one, so it is cut with the machine's gas from Settings → Machines, {} (gas {}). Pick a gas to give the job its own; the nested sheets stay.",
                g.listed().map_or(g.name.as_str(), |l| l.name()),
                g.number
            )
        }
    }

    /// GS15: give the job the gas `gas`, as `set-sheet gas=` does: the nested
    /// sheets and leads moved by hand stay, the technology follows, and the
    /// status line says what changed. Picking the gas it has adds no undo step.
    pub(crate) fn pick_gas(&mut self, gas: crate::gas::Gas) {
        let (mut spec, mut parts) = (self.spec.clone(), self.parts.clone());
        let p = engine::pick_job_gas(&mut spec, gas, &mut parts, &self.result.sheets, &self.result.formats, &self.manual_cuts, &self.blm);
        if p.changed {
            self.checkpoint();
            self.spec = spec;
            self.parts = parts;
            self.refresh();
        }
        self.status = p.note;
    }

    /// After the material or thickness was changed outside the Sheet tab:
    /// with parts nested, ask first (PT4) as the Sheet tab does; else refresh.
    pub(crate) fn after_material_edit(&mut self, before: crate::nest::SheetSpec) {
        if self.spec.material == before.material && self.spec.thickness == before.thickness {
            return;
        }
        if !self.result.sheets.is_empty() {
            let new_spec = self.spec.clone();
            self.spec = before;
            if self.pending.is_none() {
                self.pending = Some(crate::Pending::NestedSpecChange { new_spec });
            }
            return;
        }
        self.refresh();
    }

    fn ribbon_technology(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut cost_changed = false;
        let spec_before = self.spec.clone();
        let u = self.cfg.nesting.units;
        // The stock's thicknesses of this material (STK-21, ST19).
        let stocked = self.stock_thicknesses(ui.ctx());
        // The set-up groups are one grid: each field has its name above it,
        // and every group's two rows line up across the ribbon.
        ribbon_group(ui, "Material & machine", |ui| {
            form(ui, |ui| {
                form_row(ui, |ui| {
                    form_field(ui, "Material", |ui| {
                        // MA23: grouped by kind, filtered as you type.
                        let in_stock = self.materials_in_stock(ui.ctx());
                        cost_changed |= crate::matpick::combo(ui, "sheet_tab", &mut self.spec.material, 118.0, &in_stock);
                    });
                    // Typed (decimal, fraction, gauge, either unit) or picked
                    // from the common ones (TH1, TH2).
                    form_field(ui, "Thickness", |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            ui.spacing_mut().interact_size.x = 74.0;
                            let thk = &mut self.spec.thickness;
                            cost_changed |= crate::units::drag_len_in(ui, thk, u, crate::units::MIN_THICKNESS, crate::units::MAX_THICKNESS).changed();
                            drop_list(ui, "Thicknesses: the ones in stock for this material, then common ones", |ui| {
                                // STK-21: what the stock holds of this material,
                                // picked at the stock's own thickness so it matches.
                                if !stocked.is_empty() {
                                    ui.label(RichText::new("In stock").size(11.0).color(th().text_dim));
                                    for t in &stocked {
                                        let cur = (t.thickness - *thk).abs() <= crate::stock::TOL;
                                        if ui.selectable_label(cur, format!("{}   ·  {}", u.show(t.thickness), t.counts())).clicked() {
                                            *thk = t.thickness;
                                            cost_changed = true;
                                        }
                                    }
                                    ui.separator();
                                    ui.label(RichText::new("Common thicknesses").size(11.0).color(th().text_dim));
                                }
                                for (t, name) in u.thickness_presets() {
                                    if ui.selectable_label((t - *thk).abs() < 1e-6, name).clicked() {
                                        *thk = t;
                                        cost_changed = true;
                                    }
                                }
                            });
                        });
                    })
                    .response
                    .on_hover_text("Type it (0.25, 3/16, 10ga, 6mm…) or choose from the list");
                    // GS15: the job's gas, beside the thickness.
                    form_field(ui, "Gas", |ui| self.gas_combo(ui, "gas", 140.0)).response.on_hover_text(self.gas_tip());
                });
                form_row(ui, |ui| {
                    let (name, tip) = self.machine_field_name();
                    form_field(ui, name, |ui| {
                        if self.machine_combo(ui, 225.0) {
                            self.refresh();
                        }
                    })
                    .response
                    .on_hover_text(tip);
                });
            });
        });
        ribbon_group(ui, "Sheet", |ui| {
            form(ui, |ui| {
                let on = self.nest_on(ui.ctx());
                form_row(ui, |ui| {
                    // A size typed is picked for the job (ST18).
                    for (name, len, max) in [("Length X", &mut self.spec.w, 12000.0), ("Width Y", &mut self.spec.h, 3000.0)] {
                        form_field(ui, name, |ui| {
                            ui.spacing_mut().interact_size.x = 82.0;
                            if crate::units::drag_len_in(ui, len, u, 200.0, max).changed() {
                                self.spec.pick = crate::nest::SheetPick::Size;
                                changed = true;
                            }
                        });
                    }
                    form_field(ui, " ", |ui| {
                        changed |= self.sheet_size_list(ui, &on);
                    });
                });
                form_row(ui, |ui| {
                    let size = u.dims(self.spec.w, self.spec.h, 0);
                    let colour = if on.warn() { th().warn_fg } else { th().text };
                    // ST19: none at this thickness, but a stocked one close by.
                    let near = crate::engine::stockflow::nearest_stocked(&stocked, self.spec.thickness).filter(|_| !on.from_stock());
                    // Where the sheets come from is a list (STK-22: the shop's
                    // Do All choice), showing what it means for this job; the
                    // stock itself opens from its own button.
                    form_field(ui, "Nest on", |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let text = RichText::new(on.line(&size)).size(12.0).color(colour);
                            let w = ui.painter().layout_no_wrap(text.text().to_string(), FontId::proportional(12.0), colour).size().x;
                            let mut mode = self.cfg.stock.mode();
                            egui::ComboBox::from_id_salt("nest_on_mode")
                                .width(w + 28.0)
                                .selected_text(text)
                                .show_ui(ui, |ui| {
                                    for m in crate::stock::StockMode::ALL {
                                        ui.selectable_value(&mut mode, m, m.label()).on_hover_text(m.help());
                                    }
                                })
                                .response
                                .on_hover_text(format!("{}\n\nThe dropdown changes it for every job on this PC (also in Sheet stock → Options).", on.explain()));
                            if mode != self.cfg.stock.mode() {
                                self.cfg.stock.set_mode(mode);
                                let _ = self.cfg.save();
                                self.status = format!("Nest all: {}", mode.label().to_lowercase());
                            }
                            if let Some(t) = &near {
                                if ui
                                    .small_button(RichText::new(format!("Use {}", u.show(t.thickness))).size(12.0))
                                    .on_hover_text(format!(
                                        "None in stock at {}, but {} is ({}). Use the stock's thickness for this job; check the technology still fits.",
                                        u.show(self.spec.thickness),
                                        u.show(t.thickness),
                                        t.counts()
                                    ))
                                    .clicked()
                                {
                                    self.spec.thickness = t.thickness;
                                    cost_changed = true;
                                }
                            }
                            if ui
                                .small_button(RichText::new("Stock…").size(12.0))
                                .on_hover_text("Open the sheet stock: the sheets and remnants Nest all takes first, and its options")
                                .clicked()
                            {
                                self.stockui.open = true;
                                self.stockui.loaded = false;
                            }
                        });
                    });
                });
            });
        });
        ribbon_group(ui, "Spacing", |ui| {
            form(ui, |ui| {
                form_row(ui, |ui| {
                    for (name, len, max, tip) in [("Edge margin", &mut self.spec.margin, 100.0, "Distance every part keeps from the sheet edge (type 1/4 or 6.35mm…)"), ("Part gap", &mut self.spec.gap, 50.0, "Smallest distance between two parts (type 1/4 or 6.35mm…)")] {
                        form_field(ui, name, |ui| {
                            ui.spacing_mut().interact_size.x = 74.0;
                            changed |= crate::units::drag_len(ui, len, u, max).changed();
                        })
                        .response
                        .on_hover_text(tip);
                    }
                });
                form_row(ui, |ui| {
                    // The machine's gap and margin for this material and
                    // thickness (MTL9): offered, never applied by themselves.
                    form_field(ui, "Machine values", |ui| {
                        let (g, m) = crate::engine::machine_spacing(&self.spec);
                        let fmt = |v: Option<f64>| v.map_or("—".to_string(), |v| u.show(v));
                        if g.is_none() && m.is_none() {
                            ui.label(RichText::new("none for this thickness").size(12.0).color(th().text_dim))
                                .on_hover_text("The machine file gives no part gap or margin for this material and thickness.");
                            return;
                        }
                        let same = g.is_none_or(|g| (g - self.spec.gap).abs() < 1e-9) && m.is_none_or(|m| (m - self.spec.margin).abs() < 1e-9);
                        let txt = format!("gap {} · margin {}", fmt(g), fmt(m));
                        if same {
                            ui.label(RichText::new(format!("✓ in use ({txt})")).size(12.0).color(th().ok_fg))
                                .on_hover_text("The sheet already uses the machine's part gap and margin for this material and thickness.");
                        } else if ui
                            .small_button(RichText::new(format!("Use {txt}")).size(12.0))
                            .on_hover_text("Take the machine's part gap and margin for this material and thickness (the widest of its four margins)")
                            .clicked()
                        {
                            match crate::engine::use_machine_spacing(&mut self.spec, true, true) {
                                Ok(s) => {
                                    self.status = s;
                                    changed = true;
                                }
                                Err(e) => self.status = e,
                            }
                        }
                    });
                });
            });
        });
        ribbon_group(ui, "Nest", |ui| {
            if ribbon_button_ex(ui, Icon::NestAll, "Nest\nall", false, !self.parts.is_empty(), true).clicked() {
                self.run_nesting();
            }
            ui.add_space(6.0);
            // On the set-up groups' grid; the methods count is in the level's tooltip.
            form(ui, |ui| {
                let cur = self.spec.nest_level().name;
                let level_tip = if self.result.method.is_empty() {
                    format!("{} methods tried. {}", self.spec.nest_level().methods, level_summary(self.spec.nest_level()))
                } else {
                    format!("{} methods tried. {}\n\nLast run won with: {}.", self.spec.nest_level().methods, level_summary(self.spec.nest_level()), self.result.method)
                };
                form_row(ui, |ui| {
                    form_field(ui, "Automatic level", |ui| {
                        egui::ComboBox::from_id_salt("nest_level").width(140.0).selected_text(cur).show_ui(ui, |ui| {
                            for (k, lv) in crate::nest::LEVELS.iter().enumerate() {
                                let tip = level_summary(lv);
                                if ui.selectable_label(self.spec.level as usize == k + 1, lv.name).on_hover_text(tip).clicked() {
                                    self.spec.level = k as u8 + 1;
                                    changed = true;
                                }
                            }
                        });
                    })
                    .response
                    .on_hover_text(level_tip.as_str());
                });
                form_row(ui, |ui| {
                    let ng = crate::nest::part_groups(&self.parts).len();
                    if ui
                        .checkbox(&mut self.group_nest, RichText::new("Group by attribute").size(11.5))
                        .on_hover_text(format!("Nest each group of parts (Part Properties → Group: customer, order, date…) in its own zone of the sheet, one after another. {ng} group(s) now. Groups don't take sheets from stock."))
                        .changed()
                    {
                        changed = true;
                    }
                });
            });
        });
        self.ribbon_cutoff(ui);
        // Material or thickness changed while parts are nested: ask first
        // (PT4: keep nestings / remove them / cancel).
        let mat_changed = self.spec.material != spec_before.material || self.spec.thickness != spec_before.thickness;
        if mat_changed && !self.result.sheets.is_empty() {
            return self.after_material_edit(spec_before);
        }
        self.stale |= changed;
        if changed || cost_changed {
            self.refresh();
        }
    }

    /// The name over the Sheet tab's machine list: the process and whether a
    /// machine table for this material applies (MTL1–MTL6), or a warning when
    /// the job is set for another kind of machine; and its tooltip.
    fn machine_field_name(&self) -> (RichText, String) {
        let mt = crate::ct1::for_spec(&self.spec);
        let table = if mt.applied().is_some() { "material table" } else { "global table" };
        let tables = format!(
            "{}.\nLeads, micro-joints, joint gap and pierce radius come from it; the part gap and margin are offered in Spacing.",
            mt.table_label()
        );
        let dim = |t: String| RichText::new(t).size(10.5).color(th().text_dim);
        match self.cfg.machines.get(self.cfg.active_machine).map(|m| (m.kind, m.output)) {
            // A job made for another kind of machine says so; picking the
            // machine again sets the job to it.
            Some((kind, _)) if kind != self.spec.machine => (
                RichText::new(format!("Machine · ⚠ job set for {}", self.spec.machine.process().to_lowercase())).size(10.5).color(th().warn_fg),
                format!(
                    "This job is machined as on a {} ({}). Pick the machine in the list to set the job to it.\n\n{tables}",
                    self.spec.machine.process().to_lowercase(),
                    self.spec.machine.describe().to_lowercase()
                ),
            ),
            Some((kind, out)) => (dim(format!("Machine · {} · {table}", kind.process())), format!("{} · {}.\n{tables}", kind.describe(), crate::settings_ui::output_name(out))),
            None => (dim("Machine".into()), tables),
        }
    }

    /// What Nest all will nest on (`engine::stockflow::nest_on`). It reads
    /// the stock file, so it is asked again only when the material,
    /// thickness, grouping or picked size change, or every few seconds
    /// (another PC may take sheets).
    pub(crate) fn nest_on(&self, ctx: &egui::Context) -> crate::engine::stockflow::NestOn {
        let grouped = self.group_nest && crate::nest::part_groups(&self.parts).len() > 1;
        let key = (self.spec.material, self.spec.thickness.to_bits(), grouped, self.cfg.stock.use_stock, self.cfg.stock.fallback_job_size, self.held.len(), self.spec.w.to_bits(), self.spec.h.to_bits(), self.spec.pick, self.spec.sheet_list.len());
        memo3(ctx, "nest_on_memo", key, || crate::engine::stockflow::nest_on(&self.spec, &self.stock_use(), grouped))
    }

    /// The thicknesses of this material in stock, with counts (STK-21), for
    /// the ▾ thickness list. Read again when the material or the Do All
    /// options change, or every few seconds, like `nest_on`.
    fn stock_thicknesses(&self, ctx: &egui::Context) -> Vec<crate::engine::stockflow::StockThickness> {
        let key = (self.spec.material, self.cfg.stock.use_stock, self.held.len());
        memo3(ctx, "stock_thicknesses_memo", key, || crate::engine::stockflow::stock_thicknesses(&self.spec, &self.stock_use()))
    }

    /// MA23: how many sheets and remnants of each material Nest all could
    /// take at the job's thickness, for the Material ▾ (read again at most
    /// every 3 s, as `nest_on`).
    pub(crate) fn materials_in_stock(&self, ctx: &egui::Context) -> Vec<(usize, i32)> {
        let grouped = self.group_nest && crate::nest::part_groups(&self.parts).len() > 1;
        let key = (self.spec.thickness.to_bits(), grouped, self.cfg.stock.use_stock, self.held.len(), crate::engine::material::count(), self.library_dir().display().to_string());
        memo3(ctx, "materials_in_stock_memo", key, || crate::engine::stockflow::in_stock_by_material(&self.spec, &self.stock_use(), grouped))
    }

    /// The ▾ list beside the sheet size: *Any size in stock* when the stock
    /// is used, the sizes in stock for this material and thickness with how
    /// many, then the standard sizes. Picking a size makes it the one Nest
    /// all nests on (ST18). True when it changed.
    fn sheet_size_list(&mut self, ui: &mut egui::Ui, on: &crate::engine::stockflow::NestOn) -> bool {
        use crate::nest::SheetPick;
        let u = self.cfg.nesting.units;
        let use_stock = self.cfg.stock.use_stock;
        let spec = self.spec.clone();
        // None = Any size in stock; Some = that size.
        let mut chosen: Option<Option<(f64, f64)>> = None;
        let row = |ui: &mut egui::Ui, w: f64, h: f64, text: String| {
            // With the stock used, a size is Nest all's only once picked.
            let cur = spec.is_size(w, h) && (spec.pick == SheetPick::Size || !use_stock);
            ui.selectable_label(cur, text).clicked().then_some(Some((w, h)))
        };
        drop_list(ui, "Sheet sizes: any size in stock, the ones in stock for this material and thickness, then standard ones. The size you pick is the one Nest all nests on.", |ui| {
            ui.set_min_width(220.0);
            if use_stock {
                let any = ui
                    .selectable_label(spec.pick == SheetPick::Stock, "Any size in stock")
                    .on_hover_text("Nest all takes the sheets and remnants in stock for this material and thickness in the stock's order (Sheet stock → Options), then this size when they run out.");
                if any.clicked() {
                    chosen = Some(None);
                }
                ui.separator();
            }
            if !on.sizes.is_empty() {
                ui.label(RichText::new("In stock").size(11.0).color(th().text_dim));
                for s in &on.sizes {
                    chosen = row(ui, s.length, s.width, format!("{}   ·  {} on hand", u.size(s.length, s.width, 0), s.qty)).or(chosen);
                }
                ui.separator();
                ui.label(RichText::new("Standard sizes").size(11.0).color(th().text_dim));
            }
            for &(w, h) in u.sheet_presets() {
                chosen = row(ui, w, h, u.size(w, h, 0)).or(chosen);
            }
        });
        let before = (self.spec.w, self.spec.h, self.spec.pick);
        match chosen {
            Some(Some((w, h))) => self.spec.pick_size(w, h),
            Some(None) => self.spec.pick = SheetPick::Stock,
            None => {}
        }
        (self.spec.w, self.spec.h, self.spec.pick) != before
    }

    fn ribbon_view(&mut self, ui: &mut egui::Ui) {
        ribbon_group(ui, "Show", |ui| {
            self.show_path ^= ribbon_button(ui, Icon::CutPath, "Cutting\npath", self.show_path, true).clicked();
            self.show_numbers ^= ribbon_button(ui, Icon::Numbers, "Part\nnumbers", self.show_numbers, true).clicked();
            let step = self.unit().len(self.unit().grid_step(), 0);
            self.show_grid ^= ribbon_button(ui, Icon::Grid, "Sheet\ngrid", self.show_grid, true).on_hover_text(format!("Lines across the sheet every {step}")).clicked();
        });
        ribbon_group(ui, "Panes", |ui| {
            self.show_program ^= ribbon_button(ui, Icon::Program, "CNC\nprogram", self.show_program, true).clicked();
            self.show_times ^= ribbon_button(ui, Icon::Times, "Times and\ncosts", self.show_times, true).clicked();
            let resp = ribbon_button(ui, Icon::Panels, "Side\npanels", false, true)
                .on_hover_text("Show or hide side panels. Drag a panel's title to move it: drop it in another place in its column, on the left or right edge to dock it there, or anywhere else to float it.");
            egui::Popup::menu(&resp).show(|ui| {
                ui.label(RichText::new("Side panels").strong().color(th().text_strong));
                self.panels_menu(ui);
            });
        });
        ribbon_group(ui, "Zoom", |ui| {
            if ribbon_button(ui, Icon::Fit, "Fit\nsheet", false, true).clicked() {
                self.sheet_view = crate::view::ViewState::Fit;
            }
        });
        let n = self.result.sheets.len();
        ribbon_group(ui, "Sheets", |ui| {
            if ribbon_button(ui, Icon::Prev, "Previous\nsheet", false, self.cur_sheet > 0).on_hover_text("Show the previous sheet").clicked() {
                self.select_sheet(self.cur_sheet - 1);
            }
            if ribbon_button(ui, Icon::Next, "Next\nsheet", false, self.cur_sheet + 1 < n).on_hover_text("Show the next sheet").clicked() {
                self.select_sheet(self.cur_sheet + 1);
            }
            if ribbon_button(ui, Icon::Cycles, "Sheet\ncycles", self.cycles_dlg.is_some(), self.cur_sheet < n)
                .on_hover_text("How many times this sheet is cut: the same layout run as several identical sheets")
                .clicked()
            {
                self.open_cycles(self.cur_sheet);
            }
        });
    }

    pub fn nest_tree_body(&mut self, ui: &mut egui::Ui) {
        let mut pick_sheet = None;
        let mut pick_part = None;
        let mut renest = None;
        let mut add_size = false;
        let mut count_added: Option<()> = None;
        // JS15: the job has sheets added by hand to turn into a count.
        let any_own = (0..self.result.sheets.len()).any(|k| self.result.format(k, &self.spec).own);
        let mut cycles = None;
        let mut take_off = None;
        let mut remove = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let job = egui::CollapsingHeader::new(RichText::new(&self.job_name).strong())
                .id_salt("job_node")
                .default_open(true)
                .show(ui, |ui| {
                    if self.result.sheets.is_empty() {
                        ui.label(RichText::new("No sheets — Nest all, or + Sheet below").weak());
                    }
                    for (i, s) in self.result.sheets.iter().enumerate() {
                        // JS9: a sheet added by hand carries a pin; an empty one says so.
                        let own = self.result.format(i, &self.spec).own;
                        let title = format!("{}{}W {}{}", if own { "📌 " } else { "" }, i + 1, self.sheet_label(i, 3), if s.is_empty() { " · empty" } else { "" });
                        let txt = if i == self.cur_sheet {
                            RichText::new(title).background_color(th().accent_soft)
                        } else if s.is_empty() {
                            RichText::new(title).color(th().text_dim)
                        } else {
                            RichText::new(title)
                        };
                        let resp = egui::CollapsingHeader::new(txt).id_salt(("sheet_node", i)).default_open(i == 0).show(ui, |ui| {
                            if s.is_empty() {
                                ui.label(RichText::new("Drag parts here from Parts View, or Nest all fills it").size(11.0).color(th().text_dim));
                            }
                            for (pi, part) in self.parts.iter().enumerate() {
                                let count = s.iter().filter(|p| p.part == pi).count();
                                if count == 0 {
                                    continue;
                                }
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                    let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
                                    ui.painter().rect_filled(r.shrink(1.0), CornerRadius::ZERO, part_color(part.color));
                                    let (r2, _) = ui.allocate_exact_size(Vec2::new(16.0, 14.0), Sense::hover());
                                    check_mark(ui.painter(), r2.center(), 10.0);
                                    if ui.selectable_label(self.sel_part == Some(pi), format!("{}, {}", part.name, count)).clicked() {
                                        pick_part = Some(pi);
                                        pick_sheet = Some(i);
                                    }
                                });
                            }
                        });
                        if resp.header_response.clicked() {
                            pick_sheet = Some(i);
                        }
                        let header = if own {
                            resp.header_response.on_hover_text("You added this sheet: it stays while empty, Nest all fills it first and keeps it as it is once it has parts.")
                        } else {
                            resp.header_response
                        };
                        header.context_menu(|ui| {
                            menu_pick(ui.button("Nest this sheet again").on_hover_text("Only the parts already on this sheet; the other sheets stay as they are").clicked(), ui, &mut renest, || i);
                            menu_pick(ui.button("Cycles…").on_hover_text("How many times this sheet is cut: the same layout run as several identical sheets").clicked(), ui, &mut cycles, || i);
                            ui.separator();
                            let tip = if own { "Its parts are no longer nested; the sheet stays, empty, and Nest all fills it first" } else { "Its parts are no longer nested and the sheet goes; Nest all nests them again" };
                            menu_pick(ui.add_enabled_ui(!s.is_empty(), |ui| ui.button("Take the parts off").on_hover_text(tip).clicked()).inner, ui, &mut take_off, || i);
                            menu_pick(ui.button("Remove this sheet").on_hover_text("The sheet goes; its parts are no longer nested").clicked(), ui, &mut remove, || i);
                        });
                    }
                });
            // JS7: right-click the job to add sheets: a size, stock sheet or drop.
            job.header_response.on_hover_text("Right-click to add sheets to this job").context_menu(|ui| {
                if ui.button("Add sheets…").on_hover_text("Add the sheets this job has: a size, stock sheet, remnant or drop, and how many. Nest all nests on them first; tick \"Empty in the job\" to place parts on them by hand").clicked() {
                    add_size = true;
                    ui.close();
                }
                let tip = if any_own { "The sheets you added go onto the job's sheet list as how many of each sheet the job has, and leave the tree; their parts are nested again by Nest all" } else { "The job has no sheets you added" };
                menu_pick(ui.add_enabled_ui(any_own, |ui| ui.button("Make the added sheets a sheet count").on_hover_text(tip).clicked()).inner, ui, &mut count_added, || ());
            });
        });
        if add_size {
            self.open_sheet_list_add();
        }
        if count_added.is_some() {
            self.count_added_sheets();
        }
        if let Some(i) = pick_sheet {
            self.select_sheet(i);
        }
        if let Some(p) = pick_part {
            self.sel_part = Some(p);
        }
        if let Some(i) = renest {
            self.select_sheet(i);
            self.renest_sheet();
        }
        if let Some(i) = cycles {
            self.select_sheet(i);
            self.open_cycles(i);
        }
        if let Some(i) = take_off {
            self.take_parts_off_sheet(i);
        }
        if let Some(i) = remove {
            self.remove_sheet(i);
        }
    }

    pub(crate) fn part_editor(&mut self, ui: &mut egui::Ui) {
        let Some(i) = self.sel_part.filter(|&i| i < self.parts.len()) else {
            ui.label(RichText::new("Select a part in the tree or in Parts View.").weak());
            return;
        };
        ui.horizontal(|ui| {
            if action_button(ui, "Save part to library", Icon::LibrarySave).on_hover_text("Keep this part — shape, technology and texts — in the library, ready to add to any job (to save the whole job, use Save job)").clicked() {
                self.save_part_to_library(i);
            }
            if self.parts[i].tech.is_some() {
                crate::controls::settings_badge(ui).on_hover_text(cut_settings(&self.parts[i]));
            }
        });
        ui.add_space(2.0);
        let before = self.snapshot();
        let now = ui.input(|inp| inp.time);
        let mut changed = false;
        // Edit a draft so a geometry change on a part with technology can be held
        // back and questioned first (PT1–PT3).
        let mut draft = self.parts[i].clone();
        let u = self.unit();
        egui::Grid::new("part_edit").num_columns(2).spacing([10.0, 5.0]).show(ui, |ui| {
            let p = &mut draft;
            changed |= grid_row(ui, "Reference", |ui| ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(110.0))).changed();
            ui.label("Group").on_hover_text("Customer, order, delivery date… — with Group by attribute on, each group is nested in its own zone");
            changed |= ui.add(egui::TextEdit::singleline(&mut p.group).desired_width(110.0).hint_text("none")).changed();
            ui.end_row();
            changed |= grid_row(ui, "Shape", |ui| pick_list(ui, "shape_combo", Some(110.0), p.shape.label(), &mut p.shape, Shape::ALL, |sh| sh.label())).changed();
            if p.shape == Shape::Custom {
                // Size comes from the drawing; it can't be stretched here.
                grid_row(ui, "Size", |ui| ui.label(RichText::new(u.size(p.w, p.h, 1)).strong()));
                grid_row(ui, "", |ui| ui.label(RichText::new("from the drawing").size(11.0).color(th().text_dim)));
            } else if p.shape == Shape::Disc {
                if grid_row(ui, "Diameter", |ui| crate::units::drag_len_in(ui, &mut p.w, u, 0.5, 3000.0)).changed() {
                    p.h = p.w;
                    changed = true;
                }
            } else {
                changed |= grid_row(ui, "Width", |ui| crate::units::drag_len_in(ui, &mut p.w, u, 0.5, 6000.0)).changed();
                changed |= grid_row(ui, "Height", |ui| crate::units::drag_len_in(ui, &mut p.h, u, 0.5, 3000.0)).changed();
            }
            changed |= grid_row(ui, "Quantity", |ui| ui.add(egui::DragValue::new(&mut p.qty).range(0..=99999).clamp_existing_to_range(false))).changed();
            // GR2: a part kept to the grain is never turned 90°, whatever
            // its own rotations say; they come back with Free.
            let lock = engine::grain::lock_of(p);
            grid_row(ui, "Grain", |ui| egui::ComboBox::from_id_salt("part_grain").selected_text(lock.label()).show_ui(ui, |ui| {
                for l in engine::grain::Lock::ALL {
                    if ui.selectable_label(lock == l, l.label()).on_hover_text(l.help()).clicked() && l != lock {
                        engine::grain::set_lock(p, l);
                        changed = true;
                    }
                }
            }).response.on_hover_text("The sheet's grain runs along its length (X). Turn the part's drawing on the Part screen (Home → Grain) so its X is the way the grain must run."));
            changed |= grid_row(ui, "Rotation", |ui| ui.add_enabled(!p.rots.grain, egui::Checkbox::new(&mut p.rotate, "may turn 90°")).on_disabled_hover_text("Kept to the grain: never turned 90°")).changed();
            // The original's eight rotation permissions: 0/90/180/270°, plain and mirrored.
            grid_row(ui, "Angles", |ui| ui.horizontal(|ui| {
                // Narrow buttons, so all four fit a default-width pane.
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.spacing_mut().button_padding = Vec2::new(6.0, 3.0);
                for (k, a) in ["0", "90", "180", "270"].iter().enumerate() {
                    let enabled = if k % 2 == 0 { k == 0 || lock != engine::grain::Lock::Fixed } else { p.may_turn_90() };
                    let r = ui.add_enabled(enabled, egui::Button::selectable(p.rots.plain[k], format!("{a}°")));
                    if r.on_hover_text("Allowed rotation when nesting").clicked() {
                        p.rots.plain[k] = !p.rots.plain[k];
                        // At least one way to place it, counting the grain (GR1).
                        p.rots.plain[0] |= !(0..4u8).any(|t| crate::nest::turn_allowed(p, t, false));
                        changed = true;
                    }
                }
            }));
            grid_row(ui, "Mirror", |ui| ui.horizontal(|ui| {
                let mut m = p.rots.mirrored.iter().any(|&b| b);
                if ui.checkbox(&mut m, "may be flipped").on_hover_text("Lets the nester flip the part (mirrored pairs fit some shapes tighter)").changed() {
                    p.rots.mirrored = if m { p.rots.plain } else { [false; 4] };
                    changed = true;
                }
            }));
        });

        // ---- Part technology ----
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Technology").strong().color(th().text_strong));
            let mut own = draft.tech.is_some();
            if ui.checkbox(&mut own, "part's own").on_hover_text("Off = the sheet's automatic technology").changed() {
                draft.tech = if own { Some(crate::nest::PartTech::default()) } else { None };
                changed = true;
            }
        });
        if let Some(t) = draft.tech.as_mut() {
            // The machine's names and colours for its cut qualities (CQ4, CQ5).
            let mt = crate::ct1::for_spec(&self.spec);
            let names = mt.qualities.clone();
            let guide = crate::engine::qualityguide::guide(&self.spec, &mt, &self.cfg.machine());
            let ex = crate::cutpanel::Explain { guide: &guide, unit: u };
            egui::Grid::new("tech_edit").num_columns(2).spacing([10.0, 5.0]).show(ui, |ui| {
                for (name, len, max) in [("Lead-in", &mut t.lead_in, 30.0), ("Lead-out", &mut t.lead_out, 20.0)] {
                    changed |= grid_row(ui, name, |ui| crate::units::drag_len_in(ui, len, u, 0.0, max)).changed();
                }
                ui.label("Overlap").on_hover_text("Cut on past the start before the lead-out, so the contour closes cleanly");
                changed |= crate::units::drag_len_in(ui, &mut t.overlap, u, 0.0, 10.0).changed();
                ui.end_row();
                changed |= grid_row(ui, "Micro-joints", |ui| ui.add(egui::DragValue::new(&mut t.micro_joints).range(0..=12).clamp_existing_to_range(false))).changed();
                if grid_row(ui, "Joint width", |ui| crate::units::drag_len_in(ui, &mut t.joint_width, u, 0.1, 5.0)).changed() {
                    // The programmer's own gap: a gas change leaves it (GS14).
                    t.joint_width_machine = None;
                    changed = true;
                }
                ui.label("Cut quality").on_hover_text("The quality for this part's contours. Auto lets the machine pick. Hover a quality in the list to see what it does.");
                let combo = egui::ComboBox::from_id_salt("quality").width(130.0);
                let combo = match t.quality {
                    Some(q) => combo.selected_text(crate::techui::quality_text(&names, q)),
                    None => combo.selected_text(crate::techui::part_quality_label(None, &names)),
                };
                combo.show_ui(ui, |ui| {
                    changed |= ui.selectable_value(&mut t.quality, None, crate::techui::part_quality_label(None, &names)).on_hover_text(guide.auto_sentence(u, &names)).changed();
                    for q in crate::techui::offered_qualities(&names) {
                        changed |= ui.selectable_value(&mut t.quality, Some(q), crate::techui::quality_text(&names, q)).on_hover_ui(|ui| crate::techui::quality_card(ui, ex, &names, q)).changed();
                    }
                });
                ui.end_row();
            });
        } else {
            ui.label(RichText::new(format!("Automatic: {} lead-in, no micro-joints.", u.show(5.0))).size(11.5).color(th().text_dim));
        }

        if changed {
            let old = &self.parts[i];
            let geometry_changed = old.shape != draft.shape || old.w != draft.w || old.h != draft.h;
            if geometry_changed && old.tech.is_some() && self.warn_tech {
                // Part with technology: warn and ask what to do, or reuse the answer
                // given "for all" earlier (original: warn, then ask; PT1–PT2).
                match self.tech_answer_all {
                    Some(choice) => self.apply_tech_choice(i, draft.clone(), choice),
                    None if self.pending.is_none() => {
                        self.pending = Some(crate::Pending::TechPartEdit { idx: i, draft: draft.clone() });
                    }
                    None => {}
                }
                changed = false;
            } else {
                self.parts[i] = draft;
                if geometry_changed {
                    // NST-2: its nested copies take the new size where they stand.
                    engine::refit_placed(&self.parts, &mut self.result.sheets, i);
                }
            }
        }
        let p = &self.parts[i];
        let area = p.net_area();
        ui.add_space(2.0);
        ui.label(
            RichText::new(format!(
                "Area {} · cut {} · {} pierce(s) · {:.2} kg",
                match u {
                    crate::units::LenUnit::Mm => format!("{:.0} cm²", area / 100.0),
                    crate::units::LenUnit::Inch => format!("{:.1} in²", area / (25.4 * 25.4)),
                },
                u.len(p.cut_length(), 0),
                p.pierces(),
                cnc::weight_kg(self.spec.material, area, self.spec.thickness)
            ))
            .size(11.5),
        );
        let (remove, export, open) = ui
            .horizontal(|ui| {
                let r = action_button(ui, "Delete part", Icon::Remove).clicked();
                let e = ui.button("Export DXF").on_hover_text("Save this part as a DXF drawing (with a .txt note beside it)").clicked();
                let o = self.screen != crate::Screen::Part
                    && ui.button("Open part").on_hover_text("Open this part on its own to apply technology").clicked();
                (r, e, o)
            })
            .inner;
        if export {
            self.export_part_dxf(i);
        }
        if open {
            self.open_part(i);
            return;
        }
        if changed {
            // Rapid edits (dragging a number) collapse into one undo step.
            self.push_undo_coalesced(before, now);
            self.stale = true;
            self.refresh_after_drag();
        }
        if remove {
            self.remove_part(i);
        }
    }

    pub fn parts_view(&mut self, ui: &mut egui::Ui) {
        pane_header(ui, if self.bottom == BottomTab::PartsView { "Parts View" } else { "Parts List" });
        ui.add_space(3.0);
        match self.bottom {
            BottomTab::PartsView => self.part_tiles(ui),
            BottomTab::PartsList => self.parts_table(ui),
        }
    }

    /// Placed parts on the shown sheet that overlap another part or stick out
    /// past the sheet's margin: (number of overlapping pairs, number off the
    /// sheet, the part types involved).
    pub fn sheet_problems(&self) -> (usize, usize, std::collections::HashSet<usize>) {
        let Some(sheet) = self.result.sheets.get(self.cur_sheet) else { return (0, 0, Default::default()) };
        let spec = self.cur_spec();
        let mut types: std::collections::HashSet<usize> = self.overlaps.iter().flat_map(|&(i, j)| [i, j]).filter_map(|i| sheet.get(i).map(|p| p.part)).collect();
        let off: Vec<&crate::nest::Placed> = sheet.iter().filter(|p| !spec.fits(p)).collect();
        types.extend(off.iter().map(|p| p.part));
        (self.overlaps.len(), off.len(), types)
    }

    /// Placed parts (indices on the shown sheet) that overlap another part or
    /// stick out past the sheet, in order.
    pub fn problem_parts(&self) -> Vec<usize> {
        let Some(sheet) = self.result.sheets.get(self.cur_sheet) else { return vec![] };
        let spec = self.cur_spec();
        let mut v: Vec<usize> = self.overlaps.iter().flat_map(|&(i, j)| [i, j]).filter(|&i| i < sheet.len()).collect();
        v.extend(sheet.iter().enumerate().filter(|(_, p)| !spec.fits(p)).map(|(i, _)| i));
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Search box and summary chips, shown in the bottom tab strip.
    pub fn parts_search_bar(&mut self, ui: &mut egui::Ui) {
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text("🔍 Search parts…")
                .desired_width(200.0)
                .margin(egui::Margin::symmetric(8, 3)),
        );
        if !self.search.is_empty() && ui.small_button("✖").on_hover_text("Clear search").clicked() {
            self.search.clear();
        }
        let need: u32 = self.parts.iter().map(|p| p.qty).sum();
        let placed = self.total_placed() as u32;
        ui.add_space(8.0);
        chip(ui, &format!("{} types", self.parts.len()), th().hover, th().text);
        chip(ui, &format!("{} pieces", need), th().hover, th().text);
        // A sheet with overlapping parts or parts off the sheet is never
        // "all nested", even when every part has a place.
        let (pairs, off, _) = self.sheet_problems();
        if pairs > 0 || off > 0 {
            let mut t = vec![];
            if pairs > 0 {
                t.push(format!("{pairs} overlap{}", if pairs == 1 { "" } else { "s" }));
            }
            if off > 0 {
                t.push(format!("{off} off the sheet"));
            }
            chip(ui, &format!("⚠ {}", t.join(" · ")), Color32::from_rgb(254, 226, 226), Color32::from_rgb(185, 28, 28))
                .on_hover_text("This sheet can't be cut like this: move the red parts apart (or turn Collision on and nest again).");
        } else if placed >= need && need > 0 {
            chip(ui, "✔ all nested", th().ok_bg, th().ok_fg);
        } else {
            chip(ui, &format!("{} pending", need.saturating_sub(placed)), th().warn_bg, th().warn_fg);
        }
        if let Some(part) = self.sel_part.and_then(|i| self.parts.get(i)) {
            ui.separator();
            let detail = format!("{}  ·  {}", part.name, cut_settings(part));
            if part.tech.is_some() {
                crate::controls::settings_badge(ui).on_hover_text(&detail);
            }
            ui.add(egui::Label::new(RichText::new(&detail).size(12.5)).truncate()).on_hover_text(detail);
        }
    }

    fn part_tiles(&mut self, ui: &mut egui::Ui) {
        let mut pick = None;
        let mut add_resp = None;
        let mut qty_change: Option<(usize, i32)> = None;
        let mut open_tile: Option<usize> = None;
        let needle = self.search.to_lowercase();
        let (_, _, trouble) = self.sheet_problems();
        egui::ScrollArea::horizontal().id_salt("tiles").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.spacing_mut().item_spacing.x = 6.0;
                for (i, part) in self.parts.iter().enumerate() {
                    if !needle.is_empty() && !part.name.to_lowercase().contains(&needle) && !part.shape.label().to_lowercase().contains(&needle) {
                        continue;
                    }
                    let nested = self.placed_of(i) as u32;
                    let pending = part.qty.saturating_sub(nested);
                    let (slot, resp) = ui.allocate_exact_size(Vec2::new(116.0, 92.0), Sense::click_and_drag());
                    if self.scroll_to_part == Some(i) {
                        ui.scroll_to_rect(slot, Some(egui::Align::Center));
                    }
                    let hover = ui.ctx().animate_bool_with_time(resp.id.with("lift"), resp.hovered() || ui.rect_contains_pointer(slot), 0.12);
                    let r = slot.shrink2(Vec2::new(0.0, 3.0));
                    let p = ui.painter();
                    let t = th();
                    let sel = self.sel_part == Some(i);
                    let dropping = self.ghost.is_some_and(|g| g.part == i);
                    let active = sel || dropping;
                    let bg = if active { t.accent_soft } else { lerp_color(t.card, t.hover, hover) };
                    let stroke = if active { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, lerp_color(t.border, t.control_edge, hover)) };
                    p.rect(r, 7, bg, stroke, egui::StrokeKind::Inside);

                    // UX2: reserve a row each for the name, drawing and count.
                    let mut right = r.right() - 8.0;
                    let top = r.top() + 14.0;
                    if part.tech.is_some() {
                        crate::controls::settings_mark(p, Pos2::new(right - 8.0, top));
                        right -= 21.0;
                    }
                    if part.rots.grain {
                        let b = Rect::from_center_size(Pos2::new(right - 12.0, top), Vec2::splat(24.0));
                        draw_icon_with(p, b, Icon::Grain, t.warn_fg, t.warn_fg, true);
                        right -= 27.0;
                    }
                    let font = FontId::proportional(13.0);
                    let name = fit_label(&part.name, |l| p.layout_no_wrap(l.to_owned(), font.clone(), t.text).size().x <= right - r.left() - 8.0);
                    p.text(Pos2::new(r.left() + 8.0, top), Align2::LEFT_CENTER, name, font, t.text_strong);
                    let body = r.shrink2(Vec2::new(10.0, 26.0));
                    part_thumb(p, part, body, 0.45, bg);

                    let bad = trouble.contains(&i);
                    let (fill, ink) = if bad {
                        if t.dark { (Color32::from_rgb(70, 24, 34), Color32::from_rgb(255, 161, 170)) }
                        else { (Color32::from_rgb(254, 226, 226), Color32::from_rgb(185, 28, 28)) }
                    } else if dropping {
                        (t.accent, Color32::WHITE)
                    } else if pending > 0 {
                        (t.warn_bg, t.warn_fg)
                    } else {
                        (t.ok_bg, t.ok_fg)
                    };
                    let center = r.center_bottom() - Vec2::new(0.0, 14.0);
                    let counts = format!("{nested}/{}", part.qty);
                    let status = if bad { format!("! {counts}  Check") } else if dropping { "Dropping".to_owned() }
                        else if pending > 0 { format!("{counts}  ·  {pending} left") } else { format!("{counts} placed") };
                    let check_space = if pending == 0 && !bad && !dropping { 28.0 } else { 6.0 };
                    let compact = hover > 0.05 || p.layout_no_wrap(status.clone(), FontId::proportional(11.5), ink).size().x > 102.0 - check_space;
                    let text = if compact && !dropping { if bad { format!("! {counts}") } else { counts } } else { status };
                    let pill = Rect::from_center_size(center, Vec2::new(if hover > 0.05 { 60.0 } else { 102.0 }, 19.0));
                    p.rect_filled(pill, 5, fill);
                    let checked = !compact && pending == 0 && !bad && !dropping;
                    if checked {
                        Mark::Check.paint(p, Rect::from_center_size(center - Vec2::new(36.0, 0.0), Vec2::splat(14.0)), ink, ink);
                    }
                    let label = fit_label(&text, |l| p.layout_no_wrap(l.to_owned(), FontId::proportional(11.5), ink).size().x < pill.width() - 3.0);
                    p.text(center + Vec2::new(if checked { 7.0 } else { 0.0 }, 0.0), Align2::CENTER_CENTER, label, FontId::proportional(11.5), ink);
                    let (w, h) = part.bbox();
                    let warn = if bad { " · Check overlap or sheet margin" } else { "" };
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, sel, format!("{}, {nested} of {} placed{warn}", part.name, part.qty)));
                    let resp = resp.on_hover_text(format!("{} · {} · {nested}/{} placed{warn}\n{}\nClick or drag to place · Double-click to open", part.name, self.unit().size(w, h, 0), part.qty, cut_settings(part)));
                    if resp.clicked() {
                        pick = Some((i, false));
                    }
                    if resp.drag_started_by(egui::PointerButton::Primary) {
                        pick = Some((i, true));
                    }
                    if resp.double_clicked() {
                        open_tile = Some(i);
                    }
                    // Round −/+ quantity steppers appear on hover.
                    if hover > 0.05 {
                        let a = (hover * 255.0) as u8;
                        for (k, (label, delta)) in [("−", -1), ("+", 1)].into_iter().enumerate() {
                            let c = Pos2::new(if k == 0 { r.left() + 13.0 } else { r.right() - 13.0 }, r.bottom() - 13.0);
                            let br = Rect::from_center_size(c, Vec2::splat(20.0));
                            let bresp = ui.interact(br, ui.scope_id().with(("qty", i, k)), Sense::click());
                            let tip = if delta < 0 { "One less" } else { "One more" };
                            bresp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{tip} {}", part.name)));
                            let fill = if bresp.hovered() { th().accent } else { with_alpha(th().accent, (a as f32 * 0.85) as u8) };
                            ui.painter().circle_filled(c, 10.0, fill);
                            ui.painter().text(c, Align2::CENTER_CENTER, label, FontId::proportional(15.0), Color32::from_rgba_unmultiplied(255, 255, 255, a));
                            if bresp.on_hover_text(tip).clicked() {
                                qty_change = Some((i, delta));
                            }
                        }
                    }
                }
                let (slot, resp) = ui.allocate_exact_size(Vec2::new(64.0, 92.0), Sense::click());
                let r = Rect::from_min_size(slot.min + Vec2::new(0.0, 4.0), Vec2::new(64.0, 86.0));
                let hov = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
                let g = lerp_color(th().text_dim, th().accent_fg, hov);
                ui.painter().rect_filled(r, CornerRadius::same(8), with_alpha(th().accent, (hov * 24.0) as u8));
                ui.painter().extend(EShape::dashed_line(
                    &[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()],
                    Stroke::new(1.2, g),
                    5.0,
                    3.0,
                ));
                ui.painter().text(r.center() - Vec2::new(0.0, 8.0), Align2::CENTER_CENTER, "+", FontId::proportional(28.0), g);
                ui.painter().text(r.center() + Vec2::new(0.0, 18.0), Align2::CENTER_CENTER, "New part", FontId::proportional(11.0), g);
                add_resp = Some(resp.on_hover_text("Add a part"));
            });
            self.scroll_to_part = None;
        });
        if let Some(r) = add_resp {
            add_part_menu(self, &r);
        }
        if let Some((i, dragging)) = pick {
            self.sel_part = Some(i);
            // Clicking the tile that is already dropping puts it away again.
            if !dragging && self.ghost.is_some_and(|g| g.part == i && !g.dragging) {
                self.stop_ghost();
            } else if self.screen == crate::Screen::Nesting {
                self.start_ghost(i, dragging);
            }
        }
        if let Some(i) = open_tile {
            self.ghost = None;
            self.open_part(i);
        }
        if let Some((i, d)) = qty_change {
            let q = self.parts[i].qty as i32 + d;
            if q >= 0 {
                self.checkpoint();
                self.parts[i].qty = q as u32;
                self.sel_part = Some(i);
                self.stale = true;
            }
        }
    }

    fn parts_table(&mut self, ui: &mut egui::Ui) {
        let mut clicked = None;
        egui::ScrollArea::vertical().id_salt("parts_scroll").show(ui, |ui| {
            egui::Grid::new("parts_grid").striped(true).num_columns(8).spacing([18.0, 3.0]).show(ui, |ui| {
                let u = self.cfg.nesting.units;
                let size_head = format!("Size {}", u.suffix());
                grid_head(ui, ["", "Reference", "Shape", size_head.as_str(), "Quantity", "Nested", "Pending", "Rotation"], |h| RichText::new(h).strong());
                let needle = self.search.to_lowercase();
                for (i, p) in self.parts.iter().enumerate() {
                    if !needle.is_empty() && !p.name.to_lowercase().contains(&needle) && !p.shape.label().to_lowercase().contains(&needle) {
                        continue;
                    }
                    let (r, _) = ui.allocate_exact_size(Vec2::new(46.0, 22.0), Sense::hover());
                    part_thumb(ui.painter(), p, r.shrink(2.0), 0.45, th().panel);
                    if ui.selectable_label(self.sel_part == Some(i), &p.name).clicked() {
                        clicked = Some(i);
                    }
                    ui.label(p.shape.label());
                    let (w, h) = p.bbox();
                    ui.label(u.dims(w, h, 0));
                    ui.label(format!("{}", p.qty));
                    let n = self.placed_of(i) as u32;
                    ui.label(format!("{n}"));
                    let pend = p.qty.saturating_sub(n);
                    let col = if pend == 0 { th().ok_fg } else { th().warn_fg };
                    ui.label(RichText::new(format!("{pend}")).color(col));
                    ui.label(if p.rotate { "90°" } else { "none" });
                    ui.end_row();
                }
            });
        });
        if let Some(i) = clicked {
            self.sel_part = Some(i);
        }
    }

    pub fn results(&mut self, ui: &mut egui::Ui) {
        // SR1: the whole job counts every sheet as often as it is cut; the
        // sheet's own figures are for one sheet (SR18).
        let sheets = self.sheets_cut();
        let parts_area = self.parts_area_cut();
        let util = if sheets > 0 { parts_area / self.total_sheet_area().max(1.0) * 100.0 } else { 0.0 };
        let cut: f64 = self.plans.iter().enumerate().map(|(k, p)| p.cut_len * self.runs(k) as f64).sum();
        let secs = self.job_seconds();
        let mut split = cnc::TimeSplit::default();
        for (k, p) in self.plans.iter().enumerate() {
            for _ in 0..self.runs(k) {
                split += p.times;
            }
        }
        let pierces: usize = self.plans.iter().enumerate().map(|(k, p)| p.pierces * self.runs(k)).sum();
        let need: u32 = self.parts.iter().map(|p| p.qty).sum();
        let placed = self.total_placed();
        let (m, t) = (self.spec.material, self.spec.thickness);
        // The answer first: how long the machine runs for the whole job.
        hrow(ui, RichText::new(fmt_time(secs)).size(22.0).strong().color(th().text_strong), |ui| ui.label(RichText::new(format!("estimated machine time · {sheets} sheet(s)")).color(th().text_dim)).on_hover_text("Worked out from the cut length, rapids and pierces with the speeds noted at the bottom; the machine itself may differ."));
        ui.add_space(6.0);
        section_heading(ui, "Whole job");
        egui::Grid::new("res_grid").num_columns(2).spacing([0.0, 3.0]).min_col_width(130.0).striped(true).show(ui, |ui| {
            row(ui, "Sheets", format!("{sheets}"));
            row(ui, "Parts nested", format!("{placed} / {need}"));
            row(ui, "Usage", format!("{util:.1} %"));
            row(ui, "Cut length", format!("{:.1} m", cut / 1000.0));
            row(ui, "Pierces", format!("{pierces}"));
            row(ui, "Machine time", fmt_time(secs));
            row(ui, "  Cutting", fmt_time(split.cut));
            if split.mark > 0.0 {
                row(ui, "  Marking", fmt_time(split.mark));
            }
            row(ui, "  Rapids", fmt_time(split.rapid));
            row(ui, "  Pierces", fmt_time(split.pierce));
            if split.head > 0.0 {
                row(ui, "  Head up / down", fmt_time(split.head));
            }
            row(ui, "Sheet weight", format!("{:.1} kg", cnc::weight_kg(m, self.total_sheet_area(), t)));
            row(ui, "Parts weight", format!("{:.1} kg", cnc::weight_kg(m, parts_area, t)));
        });
        if let Some(pl) = self.plans.get(self.cur_sheet) {
            ui.add_space(10.0);
            section_heading(ui, &format!("Sheet {} of {}", self.cur_sheet + 1, self.result.sheets.len()));
            let (u, _, _) = self.sheet_usage(self.cur_sheet);
            let count = self.result.sheets[self.cur_sheet].len();
            let runs = self.runs(self.cur_sheet);
            egui::Grid::new("cur_grid").num_columns(2).spacing([0.0, 3.0]).min_col_width(130.0).striped(true).show(ui, |ui| {
                if runs > 1 {
                    row(ui, "Cycles", format!("cut {runs} times"));
                }
                row(ui, "Parts", format!("{count}"));
                row(ui, "Usage", format!("{u:.1} %"));
                row(ui, "Cut length", format!("{:.1} m", pl.cut_len / 1000.0));
                row(ui, "Rapid moves", format!("{:.1} m", pl.rapid_len / 1000.0));
                row(ui, "Time", fmt_time(pl.seconds));
            });
        }
        ui.add_space(8.0);
        if let Some(pl) = self.plans.get(self.cur_sheet).or(self.plans.first()) {
            // How the times were worked out: readable, not fine print.
            ui.set_max_width(270.0);
            ui.label(RichText::new(pl.timing.speeds.label()).size(11.5).color(th().text_dim));
            ui.label(RichText::new(pl.timing.settings.label()).size(11.5).color(th().text_dim));
        }
    }

    pub fn program_panel(&mut self, ui: &mut egui::Ui) {
        pane_header(ui, &format!("Machine Program — sheet {}", self.cur_sheet + 1));
        ui.horizontal(|ui| {
            if ui.button("Copy").clicked() {
                ui.ctx().copy_text(self.program_text().to_string());
                self.status = "Program copied to the clipboard.".into();
            }
            ui.label(RichText::new(format!("{} lines", self.program_text().lines().count())).weak());
        });
        egui::ScrollArea::vertical().id_salt("prog").auto_shrink([false, false]).show(ui, |ui| {
            let text: String = self.program_text().lines().take(2000).collect::<Vec<_>>().join("\n");
            ui.label(RichText::new(text).monospace().size(11.5));
        });
    }

    pub fn status_bar(&mut self, ui: &mut egui::Ui) {
        // The cursor position keeps its place on the right; the message on the
        // left gets what is left and is shortened with "…" (full text on hover).
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let u = self.unit();
            ui.label(u.suffix()).on_hover_text("Lengths are shown in this unit — Settings → Nesting → Units");
            ui.separator();
            // Zoomed in, the position gets the decimals the view can show.
            let dp = self.sheet_frame.map_or(2, |f| crate::view::readout_dp(f.view.s, 2));
            let (x, y) = match self.cursor_mm {
                Some(p) => (format!("X: {}", u.num_dp(p[0], dp)), format!("Y: {}", u.num_dp(p[1], dp))),
                None => ("X: —".to_string(), "Y: —".to_string()),
            };
            ui.add_sized([110.0, 16.0], egui::Label::new(y));
            ui.separator();
            ui.add_sized([110.0, 16.0], egui::Label::new(x));
            ui.separator();
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let (u, rem, cut_x) = self.sheet_usage(self.cur_sheet);
                let n = if self.result.sheets.is_empty() { 0 } else { self.cur_sheet + 1 };
                ui.label(format!("{n}"));
                ui.label(self.sheet_label(self.cur_sheet, 3));
                ui.add_space(8.0);
                let cnc = self.cnc_name(self.cur_sheet + 1);
                let free = self.unit().len(cut_x, 0);
                ui.label(format!("Usage {u:.1} %")).on_hover_text(format!("Without remnant {rem:.1} %\nFree X {free}\nCNC: {cnc}"));
                // At small widths the usage tooltip keeps the secondary figures
                // available while the message and live coordinates stay visible.
                if ui.available_width() > 520.0 {
                    let (bar, _) = ui.allocate_exact_size(Vec2::new(70.0, 6.0), Sense::hover());
                    ui.painter().rect_filled(bar, CornerRadius::same(3), th().border);
                    let mut fill = bar;
                    fill.set_width(bar.width() * (u as f32 / 100.0).clamp(0.0, 1.0));
                    ui.painter().rect_filled(fill, CornerRadius::same(3), th().accent);
                    ui.add_space(8.0);
                    ui.label(format!("without remnant {rem:.1} %")).on_hover_text("Usage of the sheet up to Free X, excluding the remnant");
                    ui.add_space(8.0);
                    ui.label(format!("Free X {free}")).on_hover_text("Everything right of this X is left over");
                    ui.add_space(12.0);
                }
                let name = format!("CNC: {cnc}");
                let label = ui.painter().layout_no_wrap(name.clone(), FontId::proportional(14.0), th().text);
                if ui.available_width() > label.size().x + 170.0 {
                    ui.label(name);
                    ui.add_space(16.0);
                }
                if !self.status.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&self.status).color(th().text_dim)).truncate()).on_hover_text(&self.status);
                }
            });
        });
    }
}

/// What `make` gives, kept in egui's memory under `name` and made again only
/// when `key` changes or it is 3 s old (another PC may take sheets).
fn memo3<K: Clone + PartialEq + Send + Sync + 'static, V: Clone + Send + Sync + 'static>(ctx: &egui::Context, name: &str, key: K, make: impl FnOnce() -> V) -> V {
    let now = ctx.input(|i| i.time);
    let id = egui::Id::unique(name);
    if let Some(m) = ctx.data(|d| d.get_temp::<(K, f64, V)>(id)).filter(|m| m.0 == key && now - m.1 < 3.0) {
        return m.2;
    }
    let v = make();
    ctx.data_mut(|d| d.insert_temp(id, (key, now, v.clone())));
    v
}

/// What an automatic nesting level does, in words.
pub fn level_summary(lv: &crate::nest::NestLevel) -> String {
    use crate::nest::NestDir;
    let mut s = vec![format!("Tries {} methods and keeps the best", lv.methods)];
    s.push(match lv.dir {
        NestDir::Vertical => "fills columns from the left (remnant on the right)".into(),
        NestDir::Horizontal => "fills rows from the bottom (remnant at the top)".into(),
        NestDir::Both => "tries columns and rows".into(),
    });
    if lv.regular {
        s.push("tidy arrays of identical parts".into());
    }
    if lv.modules {
        s.push(format!("pairs parts turned 180° when the pair uses ≥ {:.0}% of its box", lv.min_module_eff * 100.0));
    }
    if lv.semi_complex {
        s.push("mirrored pairs (for parts that may be flipped)".into());
    }
    if lv.staggered {
        s.push("staggered rows of discs".into());
    }
    if lv.fill_holes || crate::ct1::active().parts_in_holes {
        s.push("puts small parts in the holes of big ones".into());
    }
    if lv.corners {
        s.push("tries every corner of each free space".into());
    }
    s.join("; ") + "."
}

/// One row of a menu: icon, label, and a dim hint on the right.
pub fn menu_row(ui: &mut egui::Ui, icon: Icon, label: &str, hint: &str) -> bool {
    let t = th();
    let title = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(13.5), t.text_strong);
    let note = ui.painter().layout_no_wrap(hint.to_string(), FontId::proportional(11.5), t.text_dim);
    let w = ui.available_width().max(260.0).max(title.size().x + note.size().x + 64.0);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), Sense::click());
    command_focus(ui, &resp, label, true);
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r.shrink(1.0), 5, t.hover);
    }
    draw_icon(ui.painter(), Rect::from_center_size(r.left_center() + Vec2::new(18.0, 0.0), Vec2::splat(24.0)), icon, false);
    ui.painter().galley(r.left_center() + Vec2::new(38.0, -title.size().y / 2.0), title, t.text_strong);
    ui.painter().galley(r.right_center() - Vec2::new(10.0 + note.size().x, note.size().y / 2.0), note, t.text_dim);
    resp.clicked()
}

/// A menu entry: when it was `clicked`, ask for what `then` makes and close the menu.
pub(crate) fn menu_pick<T>(clicked: bool, ui: &mut egui::Ui, act: &mut Option<T>, then: impl FnOnce() -> T) {
    if clicked {
        *act = Some(then());
        ui.close();
    }
}

/// The text a frame drew (tests: what a window or list says).
#[cfg(test)]
pub fn shown_text(out: &egui::FullOutput) -> String {
    fn walk(s: &egui::Shape, t: &mut String) {
        match s {
            egui::Shape::Text(x) => {
                t.push_str(x.galley.text());
                t.push('\n');
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, t)),
            _ => {}
        }
    }
    let mut t = String::new();
    for c in &out.shapes {
        walk(&c.shape, &mut t);
    }
    t
}

#[cfg(test)]
mod part_editor_tests {
    use crate::nest::Shape;
    use crate::App;
    use eframe::egui;

    #[test]
    fn selected_part_details_distinguish_counts_from_automatic_spacing() {
        let mut a = App::new(None);
        let p = &mut a.parts[0];
        p.tech = None;
        assert_eq!(super::cut_settings(p), "Automatic settings");
        let mut t = crate::nest::PartTech { micro_joints: 6, ..Default::default() };
        p.tech = Some(t);
        assert_eq!(super::cut_settings(p), "Custom settings · 6 micro-joints");
        t.joint_every = 100.0;
        t.joint_picks[0] = Some((0, [0.0, 5.0]));
        p.tech = Some(t);
        let detail = super::cut_settings(p);
        assert!(detail.contains("Automatic joint spacing") && detail.contains("1 by hand"), "{detail}");
        assert!(!detail.contains("6 micro-joints"));
    }

    #[test]
    fn looking_at_a_part_never_changes_it() {
        // A quantity over the box's old 999 and a disc under its old 10 mm.
        let mut a = App::new(None);
        let p = &mut a.parts[0];
        (p.shape, p.w, p.h, p.qty) = (Shape::Disc, 8.0, 8.0, 1000);
        a.sel_part = Some(0);
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| a.part_editor(ui));
            out.textures_delta.clear();
        }
        assert_eq!((a.parts[0].qty, a.parts[0].w, a.parts[0].h), (1000, 8.0, 8.0));
    }
}

#[cfg(test)]
mod ribbon_fit_tests {
    use super::ribbon_fit_plan;

    #[test]
    fn groups_fold_least_needed_first_only_when_needed() {
        let full = [200.0, 300.0, 250.0, 150.0];
        let same = [5, 5, 5, 5];
        // Room for all: nothing folds.
        assert_eq!(ribbon_fit_plan(&full, &[], &same, 900.0), vec![false; 4]);
        // Equal priority: the rightmost folds first (84 px when not yet measured).
        assert_eq!(ribbon_fit_plan(&full, &[], &same, 850.0), vec![false, false, false, true]);
        assert_eq!(ribbon_fit_plan(&full, &[], &same, 800.0), vec![false, false, true, true]);
        // A measured folded width is used instead of the estimate.
        assert_eq!(ribbon_fit_plan(&full, &[0.0, 0.0, 70.0, 60.0], &same, 630.0), vec![false, false, true, true]);
        // The least needed group folds first wherever it is.
        assert_eq!(ribbon_fit_plan(&full, &[], &[0, 8, 8, 8], 850.0), vec![true, false, false, false]);
        // A wide group that had to fold leaves room: a smaller, less needed one
        // folded before it opens again.
        assert_eq!(ribbon_fit_plan(&[100.0, 400.0, 300.0], &[], &[0, 3, 9], 560.0), vec![false, true, false]);
        // Never measured yet (first frame of a ribbon): nothing to fold.
        assert!(ribbon_fit_plan(&[], &[], &[], 100.0).is_empty());
        // Too narrow for anything: all fold.
        assert_eq!(ribbon_fit_plan(&full, &[], &same, 50.0), vec![true; 4]);
    }
}

#[cfg(test)]
mod tile_label_tests {
    #[test]
    fn a_long_reference_is_shortened_with_one_ellipsis_and_never_hangs() {
        // At most 8 characters fit: a long made-up reference loses its end.
        let fits = |s: &str| s.chars().count() <= 8;
        assert_eq!(super::fit_label("DEMO-BEND-PLATE", fits), "DEMO-BE…");
        assert_eq!(super::fit_label("DEMO-1", fits), "DEMO-1");
        // Nothing fits: it stops at three characters.
        assert_eq!(super::fit_label("DEMO-BEND-PLATE", |_| false), "DE…");
    }
}

#[cfg(test)]
mod selection_halo_tests {
    use super::selection_halo_geo;
    use crate::nest::{Part, Placed, Shape};
    use crate::partview::curved_text_tests::part;
    use eframe::egui::{Pos2, Shape as EShape};

    /// Every ring of the glow, as screen points (1 px per mm).
    fn rings(part: &Part, pl: &Placed) -> Vec<Vec<Pos2>> {
        let shapes = selection_halo_geo(&part.geometry(), pl, &crate::view::Map::identity());
        assert!(!shapes.is_empty(), "a selected part has a glow");
        shapes
            .into_iter()
            .map(|s| match s {
                EShape::Path(p) => {
                    assert!(p.closed, "the glow goes all the way round the part");
                    p.points
                }
                other => panic!("the glow is drawn along the outline, not as {other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_disc_glows_in_a_circle_not_a_square() {
        let disc = part(Shape::Disc, 100.0, 100.0);
        let pl = Placed { part: 0, x: 200.0, y: 50.0, w: 100.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() };
        for ring in rings(&disc, &pl) {
            for q in ring {
                assert!(((q - Pos2::new(250.0, 100.0)).length() - 50.0).abs() < 0.5, "{q:?} is off the disc's edge");
                // The box corners, where a neighbour sits, stay clear.
                assert!((q - Pos2::new(200.0, 50.0)).length() > 20.0);
            }
        }
    }

    #[test]
    fn a_turned_l_bracket_glows_round_its_l_and_leaves_the_notch_clear() {
        // 100 × 60, legs 24 thick, turned a quarter: a 60 × 100 footprint
        // with the notch at the bottom left.
        let l = part(Shape::LBracket, 100.0, 60.0);
        let pl = Placed { part: 0, x: 0.0, y: 0.0, w: 60.0, h: 100.0, turns: 1, mirror: false, spin: Default::default() };
        let near = |ring: &[Pos2], p: Pos2| ring.iter().any(|&q| (q - p).length() < 0.01);
        for ring in rings(&l, &pl) {
            assert_eq!(ring.len(), 6, "an L has six corners");
            assert!(near(&ring, Pos2::new(36.0, 24.0)), "the glow turns the notch's inner corner");
            assert!(!near(&ring, Pos2::new(0.0, 100.0)), "the footprint's corner in the notch is not part of the glow");
        }
    }
}
