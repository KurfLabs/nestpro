//! Pictures of sheet stock for the Sheet stock window: a swatch for each
//! material and a to-scale drawing of a sheet or remnant in its material's look.
//! Drawn, not photos: mild steel blue-grey with mill scale, stainless brushed,
//! aluminium light and brushed.

use crate::engine::material::{kind, Kind};
use crate::stock::Item;
use crate::theme::th;
use eframe::egui;
use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

/// Base, light and dark tone of a material, by its kind.
fn tones(material: usize) -> (Color32, Color32, Color32) {
    let c = Color32::from_rgb;
    match kind(material) {
        Kind::MildSteel => (c(0x4a, 0x53, 0x5e), c(0x66, 0x71, 0x7d), c(0x33, 0x39, 0x41)),
        Kind::Stainless => (c(0xbd, 0xc3, 0xc9), c(0xe2, 0xe6, 0xe9), c(0x98, 0x9f, 0xa6)),
        Kind::Aluminium => (c(0xdd, 0xe1, 0xe5), c(0xf6, 0xf7, 0xf8), c(0xc4, 0xc9, 0xce)),
    }
}

/// The edge drawn around a remnant: amber, so remnants stand out from sheets.
pub fn remnant_edge() -> Color32 {
    if th().dark { Color32::from_rgb(232, 184, 96) } else { Color32::from_rgb(190, 125, 20) }
}

fn mix(a: Color32, b: Color32, f: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// A small repeatable hash, so the texture doesn't flicker between frames.
fn hash(n: i64) -> f32 {
    let mut x = (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    (x & 0xFFFF) as f32 / 65535.0
}

/// The colour of one pixel row of the material, `k` rows from the top.
/// Stainless and aluminium are brushed along their length, so row by row
/// streaks give the grain; mild steel gets soft bands.
fn row_colour(material: usize, k: i64, seed: i64) -> Color32 {
    let (base, light, dark) = tones(material);
    let n = hash(k + seed * 7919);
    match kind(material) {
        Kind::MildSteel => {
            let wave = ((k as f32 + seed as f32) * 0.21).sin() * 0.5 + 0.5;
            if wave > 0.5 { mix(base, light, (wave - 0.5) * 0.9 + n * 0.08) } else { mix(base, dark, (0.5 - wave) * 0.9 + n * 0.08) }
        }
        _ => {
            if n > 0.5 { mix(base, light, (n - 0.5) * 1.6) } else { mix(base, dark, (0.5 - n) * 1.2) }
        }
    }
}

/// UX10: adjoining faces share a boundary. Separately antialiased rectangles
/// left a bright seam between rows at fractional display scales.
fn sheet_mesh(rings: &[Vec<Pos2>], material: usize, seed: i64) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let (mut y0, mut y1) = (f32::MAX, f32::MIN);
    for q in rings.iter().flatten() {
        y0 = y0.min(q.y);
        y1 = y1.max(q.y);
    }
    if y0 >= y1 || !y0.is_finite() || !y1.is_finite() {
        return mesh;
    }
    let mut xs: Vec<f32> = Vec::new();
    let mut y = y0;
    let mut k = 0i64;
    while y < y1 {
        let end = (y + 1.0).min(y1);
        if end <= y { break; }
        let mid = y + (end - y) * 0.5;
        xs.clear();
        for r in rings {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                if (a.y <= mid) != (b.y <= mid) {
                    xs.push(a.x + (mid - a.y) / (b.y - a.y) * (b.x - a.x));
                }
            }
        }
        xs.sort_by(f32::total_cmp);
        let c = row_colour(material, k, seed);
        for s in xs.chunks_exact(2) {
            mesh.add_colored_rect(Rect::from_min_max(pos2(s[0], y), pos2(s[1], end)), c);
        }
        y = end;
        k += 1;
    }
    mesh
}

fn fill_rings(p: &Painter, rings: &[Vec<Pos2>], material: usize, seed: i64) {
    p.add(egui::Shape::mesh(sheet_mesh(rings, material, seed)));
}

/// Mill scale on mild steel: a few soft darker and lighter patches.
fn mill_scale(p: &Painter, rect: Rect, seed: i64) {
    let p = p.with_clip_rect(rect.intersect(p.clip_rect()));
    let (_, light, dark) = tones(0);
    let n = ((rect.width() * rect.height()) / 300.0).clamp(3.0, 30.0) as i64;
    for i in 0..n {
        let x = rect.left() + hash(seed * 31 + i * 3) * rect.width();
        let y = rect.top() + hash(seed * 31 + i * 3 + 1) * rect.height();
        let r = (rect.height().min(rect.width()) * (0.06 + 0.14 * hash(seed * 31 + i * 3 + 2))).max(1.5);
        let c = if i % 2 == 0 { dark } else { light };
        for scale in [1.0, 0.78, 0.56] {
            p.circle_filled(pos2(x, y), r * scale, Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 14));
        }
    }
}

/// Fill `rect` with the material's look.
pub fn paint_swatch(p: &Painter, rect: Rect, material: usize) {
    let ring = vec![rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
    fill_rings(p, &[ring], material, 1);
    if kind(material) == Kind::MildSteel {
        mill_scale(p, rect, 1);
    }
    p.rect_stroke(rect, 2.0, Stroke::new(1.0, Color32::from_black_alpha(90)), egui::StrokeKind::Inside);
}

/// A material swatch of the given size.
pub fn swatch(ui: &mut Ui, material: usize, size: Vec2) -> Response {
    let (rect, r) = ui.allocate_exact_size(size, Sense::hover());
    paint_swatch(ui.painter(), rect, material);
    r
}

/// A swatch for every material at once (the "All materials" row).
pub fn paint_all_swatch(p: &Painter, rect: Rect) {
    let ids = crate::engine::material::ids();
    let n = ids.len();
    for (k, m) in ids.into_iter().enumerate() {
        let w = rect.width() / n as f32;
        let r = Rect::from_min_size(pos2(rect.left() + w * k as f32, rect.top()), vec2(w, rect.height()));
        let ring = vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()];
        fill_rings(p, &[ring], m, 1);
    }
    p.rect_stroke(rect, 2.0, Stroke::new(1.0, Color32::from_black_alpha(90)), egui::StrokeKind::Inside);
}

/// Points per mm that fit every item into `size` (to the same scale).
pub fn common_scale<'a>(items: impl IntoIterator<Item = &'a Item>, size: Vec2) -> f32 {
    let (mut l, mut w) = (1.0f64, 1.0f64);
    for it in items {
        l = l.max(it.length);
        w = w.max(it.width);
    }
    ((size.x as f64 / l).min(size.y as f64 / w)) as f32
}

/// Seed for an item's texture, from its reference.
fn seed_of(it: &Item) -> i64 {
    it.reference.bytes().fold(7i64, |h, b| h.wrapping_mul(31).wrapping_add(b as i64)).rem_euclid(10_000)
}

/// Draw the item to `scale` (points per mm) with its lower-left corner at
/// `origin` (Y up, as on the sheet): its real shape for a remnant with one,
/// otherwise its rectangle. Returns the drawing's screen box.
pub fn paint_item(p: &Painter, origin: Pos2, scale: f32, it: &Item) -> Rect {
    let to = |q: [f64; 2]| pos2(origin.x + q[0] as f32 * scale, origin.y - q[1] as f32 * scale);
    let rings: Vec<Vec<Pos2>> = match &it.outline {
        Some(o) if o.outer.len() >= 3 => std::iter::once(&o.outer).chain(o.holes.iter()).map(|r| r.iter().map(|&q| to(q)).collect()).collect(),
        _ => vec![vec![to([0.0, 0.0]), to([it.length, 0.0]), to([it.length, it.width]), to([0.0, it.width])]],
    };
    let bx = Rect::from_two_pos(to([0.0, 0.0]), to([it.length, it.width]));
    let seed = seed_of(it);
    fill_rings(p, &rings, it.material, seed);
    if kind(it.material) == Kind::MildSteel && it.outline.is_none() {
        mill_scale(p, bx, seed);
    }
    let edge = if it.kind.is_remnant() { Stroke::new(1.2, remnant_edge()) } else { Stroke::new(1.0, Color32::from_black_alpha(140)) };
    for r in &rings {
        let mut pts = r.clone();
        pts.extend(r.first().copied());
        p.add(egui::Shape::line(pts, edge));
    }
    bx
}

/// The item drawn to fit `size`, centred, with Sense::click.
pub fn item_fit(ui: &mut Ui, it: &Item, size: Vec2) -> Response {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let s = common_scale([it], size - vec2(2.0, 2.0));
    let d = vec2(it.length as f32 * s, it.width as f32 * s);
    let origin = pos2(rect.center().x - d.x / 2.0, rect.center().y + d.y / 2.0);
    paint_item(&ui.painter_at(rect.expand(1.0)), origin, s, it);
    r
}

/// Draw to a shared scale, lower-left aligned so sizes can be compared.
/// The row owns the hit target, including its thumbnail.
pub fn paint_scaled(ui: &Ui, it: &Item, rect: Rect, scale: f32) {
    let h = it.width as f32 * scale;
    let origin = pos2(rect.left() + 1.0, rect.center().y + h / 2.0);
    paint_item(&ui.painter_at(rect.expand(1.0)), origin, scale, it);
}

/// The item to fit `size` with its length and width written along the
/// bottom and left edges (the New sheet preview and the picked item).
pub fn item_dimensioned(ui: &mut Ui, it: &Item, size: Vec2, u: crate::units::LenUnit) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(rect);
    let dim = th().text_dim;
    let font = egui::FontId::proportional(11.0);
    // The width label stands rotated left of its dimension line: leave room
    // for its height there, so it isn't clipped at the picture's edge.
    let g = ui.painter().layout_no_wrap(u.len(it.width, 0), font.clone(), dim);
    let inner = Rect::from_min_max(rect.min + vec2(12.0 + g.size().y, 4.0), rect.max - vec2(4.0, 18.0));
    let s = common_scale([it], inner.size());
    let d = vec2(it.length as f32 * s, it.width as f32 * s);
    let origin = pos2(inner.center().x - d.x / 2.0, inner.center().y + d.y / 2.0);
    let bx = paint_item(&p, origin, s, it);
    let y = bx.bottom() + 8.0;
    p.line_segment([pos2(bx.left(), y), pos2(bx.right(), y)], Stroke::new(1.0, dim));
    for x in [bx.left(), bx.right()] {
        p.line_segment([pos2(x, y - 3.0), pos2(x, y + 3.0)], Stroke::new(1.0, dim));
    }
    p.text(pos2(bx.center().x, y + 1.0), egui::Align2::CENTER_TOP, u.len(it.length, 0), font.clone(), dim);
    let x = bx.left() - 8.0;
    p.line_segment([pos2(x, bx.top()), pos2(x, bx.bottom())], Stroke::new(1.0, dim));
    for yy in [bx.top(), bx.bottom()] {
        p.line_segment([pos2(x - 3.0, yy), pos2(x + 3.0, yy)], Stroke::new(1.0, dim));
    }
    let at = pos2(x - 2.0 - g.size().y, bx.center().y + g.size().x / 2.0);
    p.add(egui::epaint::TextShape::new(at, g, dim).with_angle(-std::f32::consts::FRAC_PI_2));
}

/// A dashed rectangle (the "New sheet" card).
pub fn dashed_rect(p: &Painter, r: Rect, stroke: Stroke) {
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    p.extend(egui::Shape::dashed_line(&pts, stroke, 5.0, 4.0));
}

/// UX10: one fixed example makes all four area measurements and all nine
/// cutting lines comparable. It never reads, edits or re-nests the open job.
struct Example {
    spec: crate::nest::SheetSpec,
    parts: Vec<crate::nest::Part>,
    placed: Vec<crate::nest::Placed>,
}

fn example() -> &'static Example {
    use crate::nest::{Part, Placed, Shape, SheetSpec};
    static EXAMPLE: std::sync::LazyLock<Example> = std::sync::LazyLock::new(|| {
        let spec = SheetSpec { w: 2000.0, h: 1000.0, margin: 10.0, gap: 10.0, material: 0, thickness: 3.0, level: 1,
            machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let mut parts = vec![];
        let mut placed = vec![];
        for (shape, x, w, h) in [
            (Shape::PlateHole, 30.0, 490.0, 710.0),
            (Shape::Disc, 550.0, 490.0, 490.0),
            (Shape::LBracket, 1070.0, 420.0, 260.0),
        ] {
            placed.push(Placed { part: parts.len(), x, y: 30.0, w, h, turns: 0, spin: Default::default(), mirror: false });
            parts.push(Part { name: String::new(), shape, w, h, qty: 1, rotate: false, color: 0,
                tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] });
        }
        Example { spec, parts, placed }
    });
    &EXAMPLE
}

impl Example {
    fn area(&self, mode: crate::stock::EffMode) -> f64 {
        let sheet = crate::nest::SheetFormat::rect(self.spec.w, self.spec.h);
        crate::engine::stockflow::used_area(&self.parts, &self.placed, &sheet, mode)
    }

    fn lines(&self, settings: &crate::remline::LineSettings) -> Vec<Vec<crate::nest::P>> {
        crate::remline::auto_lines(&self.parts, &self.placed, &self.spec, settings, 1.0).into_iter()
            .map(|l| crate::remline::with_bridges(&l.pts, self.spec.w, self.spec.h, settings.edge_offset)).collect()
    }

    fn paint(&self, ui: &mut Ui, mode: crate::stock::EffMode) -> crate::view::Map {
        use crate::stock::EffMode;
        let t = th();
        let w = (ui.available_width() - 4.0).clamp(80.0, 422.0);
        let scale = w / self.spec.w as f32;
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), self.spec.h as f32 * scale + 6.0), Sense::hover());
        let r = Rect::from_center_size(area.center(), vec2(w, area.height() - 6.0));
        let map = crate::view::Map::scaled(r.left_bottom(), scale, area);
        let p = ui.painter_at(area);
        p.rect(r, 1, t.field, Stroke::new(1.0, t.control_edge), egui::StrokeKind::Inside);
        let fill = t.accent_border;
        let bounds = |lo, hi| {
            p.rect(Rect::from_two_pos(map.pt(lo), map.pt(hi)), 0, fill, Stroke::new(1.0, t.accent_fg), egui::StrokeKind::Inside);
        };
        if mode == EffMode::PartsBox {
            let hi = self.placed.iter().fold([0.0_f64; 2], |[x, y], v| [x.max(v.x + v.w), y.max(v.y + v.h)]);
            bounds([0.0, 0.0], hi);
        }
        let hole = if mode == EffMode::RealArea { t.field } else { fill };
        for v in &self.placed {
            if mode == EffMode::RectangularArea { bounds([v.x, v.y], [v.x + v.w, v.y + v.h]); }
            crate::ui_parts::paint_part_placed(&p, &self.parts[v.part], v, &map, fill, Stroke::new(1.3, t.text_strong), hole);
        }
        map
    }
}

/// SS7: fill only what the selected method counts, including the space
/// between parts for a single box measured from the origin.
pub(crate) fn efficiency(ui: &mut Ui, settings: &crate::stock::StockSettings, unit: crate::units::LenUnit) {
    use crate::design::{self, Tone};
    use crate::stock::EffMode;
    let e = example();
    let mode = settings.eff_mode;
    let area = e.area(mode);
    let total = e.spec.w * e.spec.h;
    ui.horizontal_wrapped(|ui| {
        ui.label(design::heading(ui, format!("{:.1}% used", 100.0 * area / total), 18.0));
        if !settings.use_stock {
            design::badge(ui, Tone::Neutral, "Stock off");
        } else if settings.min_efficiency <= 0.0 {
            design::badge(ui, Tone::Neutral, "No minimum");
        } else if crate::stock::keeps_sheet(area, total, settings.min_efficiency) {
            design::badge(ui, Tone::Good, "Meets minimum");
        } else {
            design::badge(ui, Tone::Warning, "Below minimum");
        }
    });
    ui.label(design::secondary(format!("{}  ·  {}", unit.size(e.spec.w, e.spec.h, 0), mode.label())));
    e.paint(ui, mode);
    ui.label(design::secondary(match mode {
        EffMode::RealArea => "The shaded area excludes holes.",
        EffMode::ExternalArea => "The shaded area includes holes inside each outer profile.",
        EffMode::RectangularArea => "Each shaded rectangle encloses one part.",
        EffMode::PartsBox => "The shaded rectangle runs from the sheet origin to the farthest edges of the layout.",
    }));
}

/// ST8, ST11: cache the computed paths between edits. Even on the irregular
/// shapes a hover or repaint must not run the geometry calculation again.
pub(crate) fn cutting_line(ui: &mut Ui, settings: &crate::remline::LineSettings, unit: crate::units::LenUnit) {
    use crate::design::{self, Tone};
    use crate::remline::{LineSettings, LineShape};
    use std::sync::Arc;
    let e = example();
    let id = ui.make_persistent_id("stock_line_example");
    type Paths = Arc<Vec<Vec<crate::nest::P>>>;
    let cached = ui.data(|d| d.get_temp::<(LineSettings, Paths)>(id));
    let paths = match cached {
        Some((previous, paths)) if previous == *settings => paths,
        _ => {
            let paths = Arc::new(e.lines(settings));
            ui.data_mut(|d| d.insert_temp(id, (settings.clone(), paths.clone())));
            paths
        }
    };
    ui.label(design::secondary(format!("{}  ·  {}", unit.size(e.spec.w, e.spec.h, 0), settings.shape.label())));
    let map = e.paint(ui, crate::stock::EffMode::RealArea);
    if paths.is_empty() {
        design::message(ui, Tone::Warning, "No line fits this example. Check the width and offsets.");
    } else {
        for path in paths.iter() {
            map.line(ui.painter(), path, false, Stroke::new(2.6, th().warn_fg));
        }
        ui.label(design::secondary(match settings.shape {
            LineShape::VerticalStrip => "A vertical cut leaves a strip beside the parts.",
            LineShape::HorizontalStrip => "A horizontal cut leaves a strip above the parts.",
            LineShape::LVerticalFirst => "Cut the full height first, then across the parts side.",
            LineShape::LHorizontalFirst => "Cut the full width first, then down the parts side.",
            LineShape::LAuto => "Choose the L that leaves the two most square remnants.",
            LineShape::OneStep => "A single step leaves more of the sheet above shorter parts.",
            LineShape::Staircase => "Right-angle steps follow the boxes around the parts.",
            LineShape::Optimized => "Follow the outer profiles at the selected offset.",
            LineShape::Exact => "Follow the cut at the cutter radius. Corners stay unrounded.",
        }));
        if settings.cutter_radius || settings.shape == LineShape::Exact {
            ui.label(design::secondary(format!("Example cutter radius  ·  {}", unit.show(1.0))));
        }
    }
}


/// RF10: use the same strokes as a 500 × 1000 mm remnant. A fixed
/// position can put the text past the edge, unlike Find room.
fn mark_bounds(settings: &crate::remmark::MarkSettings, text: &str) -> Option<[f64; 4]> {
    let piece = crate::stock::Outline {
        outer: vec![[0.0, 0.0], [500.0, 0.0], [500.0, 1000.0], [0.0, 1000.0]], holes: vec![],
    };
    if settings.margin_x < 0.0 || settings.margin_y < 0.0 { return None; }
    let strokes = crate::remmark::place(&piece, text, settings)?;
    (!strokes.is_empty()).then(|| crate::nest::bbox_of(strokes.iter().flatten()))
}

/// Keep the expanded text readable in the example above and show the
/// position here. Recompute the search only when the mark changes.
pub(crate) fn mark_example(ui: &mut Ui, settings: &crate::remmark::MarkSettings, text: &str) {
    use crate::design::{self, Tone};
    type Saved = (crate::remmark::MarkSettings, String, Option<[f64; 4]>);
    let id = ui.make_persistent_id("stock_mark_example");
    let bounds = match ui.data(|d| d.get_temp::<Saved>(id)) {
        Some((previous, value, bounds)) if previous == *settings && value == text => bounds,
        _ => {
            let bounds = mark_bounds(settings, text);
            ui.data_mut(|d| d.insert_temp(id, (settings.clone(), text.to_owned(), bounds)));
            bounds
        }
    };
    let Some([x0, y0, x1, y1]) = bounds else {
        let msg = if text.trim().is_empty() { "Type a mark to see its position." }
            else { "No mark fits this example. Try a shorter mark or smaller letters." };
        design::message(ui, Tone::Warning, msg);
        return;
    };
    let fits = x0 >= 0.0 && y0 >= 0.0 && x1 <= 500.0 && y1 <= 1000.0;
    let t = th();
    ui.horizontal_top(|ui| {
        let (area, _) = ui.allocate_exact_size(vec2(74.0, 124.0), Sense::hover());
        let piece = Rect::from_center_size(area.center(), vec2(60.0, 120.0));
        let p = ui.painter_at(area);
        p.rect(piece, 1, t.accent_soft, Stroke::new(1.0, t.control_edge), egui::StrokeKind::Inside);
        let map = crate::view::Map::scaled(piece.left_bottom(), 0.12, area);
        let spot = Rect::from_two_pos(map.pt([x0, y0]), map.pt([x1, y1]));
        let spot = Rect::from_center_size(spot.center(), spot.size().max(Vec2::splat(3.0)));
        if spot.intersects(area) { p.rect_filled(spot.intersect(area), 1, if fits { t.accent_fg } else { t.warn_fg }); }
        ui.vertical(|ui| {
            ui.label(design::caption(ui, "Mark on example remnant"));
            if fits {
                design::badge(ui, Tone::Good, "Fits example");
                let text = if settings.position == 0 {
                    "Find room can turn the text or reduce its height on a smaller offcut."
                } else {
                    "A fixed position stays in place. Check the fit on irregular offcuts."
                };
                ui.label(design::secondary(text));
            } else {
                design::badge(ui, Tone::Warning, "Past the edge");
                ui.label(design::secondary("Shorten the mark, reduce its height or choose Find room."));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mark_example_checks_the_position_against_the_piece() {
        use crate::remmark::MarkSettings;
        let mut mark = MarkSettings { on: true, position: 1, ..Default::default() };
        let low = mark_bounds(&mark, "DEMO-R1").unwrap();
        mark.position = 9;
        let high = mark_bounds(&mark, "DEMO-R1").unwrap();
        assert!(low[2] < high[0] && low[3] < high[1] && high[2] < 500.0 && high[3] < 1000.0);
        mark.height = 150.0;
        assert!(mark_bounds(&mark, "DEMO-VERY-LONG-REFERENCE").unwrap()[0] < 0.0);
        mark.position = 0;
        let [x0, y0, x1, y1] = mark_bounds(&mark, "DEMO-VERY-LONG-REFERENCE").unwrap();
        assert!(x0 >= 0.0 && y0 >= 0.0 && x1 <= 500.0 && y1 <= 1000.0);
        assert!(mark_bounds(&mark, " ").is_none());
    }

    #[test]
    fn stock_illustration_distinguishes_all_measures_and_handles_a_line_that_cannot_fit() {
        use crate::remline::{LineSettings, LineShape};
        let e = example();
        let areas = crate::stock::EffMode::ALL.map(|mode| e.area(mode));
        assert!(areas.windows(2).all(|a| a[0] < a[1]), "{areas:?}");
        for shape in LineShape::ALL {
            let paths = e.lines(&LineSettings { shape, ..Default::default() });
            assert!(!paths.is_empty() && paths.iter().all(|p| p.len() >= 2 && p.iter().flatten().all(|x| x.is_finite())), "{shape:?}");
        }
        assert!(e.lines(&LineSettings { min_width: e.spec.w, ..Default::default() }).is_empty());
    }

    #[test]
    fn fractional_sheet_rows_cover_the_area_and_leave_remnant_holes_open() {
        let rect = |x, y, w, h| vec![pos2(x, y), pos2(x + w, y), pos2(x + w, y + h), pos2(x, y + h)];
        let rings = [rect(0.25, 0.35, 10.0, 6.25), rect(2.25, 1.35, 3.0, 3.0)];
        let mesh = sheet_mesh(&rings, 0, 1);
        let mut area = 0.0;
        for triangle in mesh.indices.chunks_exact(3) {
            let at = |idx: u32| mesh.vertices[idx as usize].pos;
            let a = at(triangle[0]);
            let b = at(triangle[1]);
            let c = at(triangle[2]);
            area += ((a.x - c.x) * (b.y - c.y) - (b.x - c.x) * (a.y - c.y)).abs() * 0.5;
            let bounds = Rect::from_points(&[a, b, c]);
            assert!(!bounds.contains(pos2(3.75, 2.85)));
        }
        assert!((area - (10.0 * 6.25 - 3.0 * 3.0)).abs() < 0.001, "{area}");
    }
}
