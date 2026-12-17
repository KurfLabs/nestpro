//! TU105–TU115. Closed developed openings and the separate process
//! cut through the waste of the following opening.
use super::{
    CutPoint, Face, Feature, Kind, On, Section, Shape, TubePart, add, dist, flat_outline, inside, marks, mul, overlap,
    profile, segments_meet,
};
type Point = [f64; 2];
const EPS: f64 = 1e-7;
pub const MAX_POINTS: usize = 1024;

mod gap;
pub(in crate::engine) mod heel;
pub(in crate::engine::tube) use gap::end_gap;
pub(in crate::engine::tube) use heel::inside_station;
mod split;
mod surface;
#[cfg(test)]
mod tests;
pub use split::DEFAULT_GAP;
pub(super) use split::check_split;
pub(super) use surface::{band, mesh};
pub(in crate::engine) use surface::{divided, entry, sampler, spans};

impl Kind {
    pub fn contour(&self) -> bool {
        matches!(self, Self::Contour { .. })
    }
    pub fn scrap_split(&self) -> bool {
        matches!(self, Self::ScrapSplit { .. })
    }
}

pub fn parse(text: &str) -> Result<Vec<Point>, String> {
    let mut pts = Vec::new();
    for pair in text.split_whitespace() {
        let (x, y) = pair.split_once(',').ok_or("Give along,across pairs in mm, for example 0,0 8,0 5,6 0,0.")?;
        let number = |v: &str| v.parse::<f64>().map_err(|_| "Use numbers for both coordinates of every contour point.");
        pts.push([number(x)?, number(y)?]);
        if pts.len() > MAX_POINTS {
            break;
        }
    }
    check(&pts)?;
    Ok(pts)
}

fn length(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub(super) fn check(pts: &[Point]) -> Result<(), String> {
    if !(4..=MAX_POINTS).contains(&pts.len()) || pts.first() != pts.last() {
        return Err(format!("Use 4 to {MAX_POINTS} contour points, repeating the first at the end."));
    }
    if !pts.iter().flatten().all(|v| v.is_finite() && v.abs() <= 100000.) {
        return Err("Use finite contour coordinates within 100000 mm of the anchor.".into());
    }
    let mut area = 0.;
    let mut events = Vec::new();
    let mut perimeter = 0.;
    for (i, pair) in pts.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        let before = pts[if i == 0 { pts.len() - 2 } else { i - 1 }];
        if length(a, b) < EPS || profile::retraces([before, a, b]) {
            return Err(format!("Remove the repeat or reversal at contour point {}.", i + 1));
        }
        area += (a[0] - pts[0][0]) * (b[1] - pts[0][1]) - (a[1] - pts[0][1]) * (b[0] - pts[0][0]);
        perimeter += length(a, b);
        if (b[1] - a[1]).abs() > 1e-9 {
            events.extend([(a[1].min(b[1]), 1_i32), (a[1].max(b[1]), -1)]);
        }
        for (j, q) in pts.windows(2).take(i.saturating_sub(1)).enumerate() {
            if j == 0 && i == pts.len() - 2 {
                continue;
            }
            if segments_meet(a, b, q[0], q[1]) {
                return Err(format!(
                    "Contour edges {} and {} touch or cross. Give a single simple opening.",
                    j + 1,
                    i + 1
                ));
            }
        }
    }
    if area.abs() <= EPS || perimeter > 200000. {
        return Err("Use a contour with positive area and a perimeter no longer than 200000 mm.".into());
    }
    events.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut count = 0;
    for (_, step) in events {
        count += step;
        if count > 32 {
            return Err("Limit a contour to 16 separate openings along any one line down the bar.".into());
        }
    }
    Ok(())
}

pub(super) fn split_length(v: f64) -> Result<(), String> {
    if !v.is_finite() || v <= 5. + EPS || v > 100000. {
        Err("Use a scrap split longer than 5 mm and no longer than 100000 mm.".into())
    } else {
        Ok(())
    }
}

pub(super) fn wraps(s: &Section, f: &Feature) -> bool {
    if s.shape.is_open() {
        return f.kind.contour() && heel::crosses(s, f);
    }
    let r = s.corner_radius();
    f.kind.contour() && s.shape != Shape::Round && (r == 0. || r >= 1.5 * s.wall) && s.width.min(s.height) > 3. * s.wall
}

/// TU110. A face names the anchor even when the cut continues
/// beyond either end of the flat.
pub fn crosses_corner(s: &Section, f: &Feature) -> bool {
    let On::Face(face) = f.on else { return false };
    let (a, b) = s.flat_limits(face, false);
    let [lo, hi] = f.kind.limits();
    wraps(s, f) && (lo[1] + f.across < a - EPS || hi[1] + f.across > b + EPS)
}

pub(super) fn placement(s: &Section, f: &Feature) -> Result<(), String> {
    if f.kind.scrap_split() && !matches!(f.on, On::Face(_)) {
        return Err("Use an axial scrap split on a flat face.".into());
    }
    if !f.kind.contour() {
        return Ok(());
    }
    if matches!(f.on, On::Projected(_)) {
        return Err("Wrap the contour around the tube. Clear Fixed head for an entered contour.".into());
    }
    if s.shape.is_open() && wraps(s, f) {
        return heel::placement(s, f);
    }
    if wraps(s, f) || s.shape == Shape::Round {
        let [lo, hi] = f.kind.limits();
        if hi[1] - lo[1] >= s.perimeter() - EPS
            || (f.across + lo[1]).abs().max((f.across + hi[1]).abs()) > s.perimeter() + EPS
        {
            return Err(
                "Keep the entire opening within one turn. Choose a face nearer to the opening or reduce Across.".into(),
            );
        }
    }
    Ok(())
}

/// TU106, TU353. Use [drawing X, developed distance]. The positive
/// across direction runs opposite to travel on every face.
fn develop(s: &Section, f: &Feature, flat: &[Point]) -> Vec<Point> {
    if let On::Face(face) = f.on {
        let c = if s.shape.is_open() { heel::centre(s, face) } else { profile::centre(s, face) };
        flat.iter().map(|p| [p[0], c - p[1]]).collect()
    } else {
        flat.to_vec()
    }
}

pub(in crate::engine) fn drawing(s: &Section, f: &Feature) -> Vec<Point> {
    develop(s, f, &flat_outline(s, f))
}

/// TL442. Limit a developed window on sharp box stock to
/// the true surface and pivot transitions over its actual turns.
pub(in crate::engine) fn sharp_path(s: &Section, f: &Feature) -> Vec<Point> {
    let turn = s.perimeter();
    let mut levels = Vec::new();
    let base = profile::EndProfile::pivot_limits(s);
    for k in -1..=1 {
        levels.extend(base.iter().map(|q| q + k as f64 * turn));
    }
    let points = drawing(s, f)
        .into_iter()
        .map(|[x, u]| {
            let close = levels.iter().filter(|&&a| (u - a).abs() < 1e-7).copied().next().unwrap_or(u);
            [close, x]
        })
        .collect();
    profile::EndProfile { points }.split(&levels).into_iter().map(|[u, x]| [x, u]).collect()
}

/// TU713, TU718. Follow the entered outline backwards. The
/// distance is measured on the outside in the developed view.
/// Return the next vertex index so either side can keep a stop
/// already on a drawing corner without inserting it a second time.
pub(in crate::engine) fn before_end(path: &[Point], mut remaining: f64) -> Option<(usize, Point)> {
    for i in (1..path.len()).rev() {
        let a = path[i - 1];
        let b = path[i];
        let len = length(a, b);
        if remaining > len + 1e-8 {
            remaining -= len;
            continue;
        }
        if remaining <= 1e-8 {
            return Some((i, b));
        }
        if len - remaining <= 1e-8 {
            return Some((i - 1, a));
        }
        let t = remaining / len;
        return Some((i, std::array::from_fn(|k| b[k] + t * (a[k] - b[k]))));
    }
    None
}

pub(super) fn cut(s: &Section, f: &Feature) -> Vec<CutPoint> {
    let mut out = Vec::new();
    let at = sampler(s, f);
    for [a, b] in spans(s, f) {
        let mid = (a[1] + b[1]) * 0.5;
        for q in [a, b] {
            let next = at(q, mid).cut;
            if out.last().is_none_or(|p: &CutPoint| dist(p.p, next.p) > 1e-9 || dist(p.normal, next.normal) > 1e-9) {
                out.push(next)
            }
        }
    }
    out
}

/// TU108. A feature anchored on a different face or across the seam
/// can occupy the same metal. Compare in a common development.
pub(super) fn clash(s: &Section, f: &Feature, a: &[Point], g: &Feature, b: &[Point]) -> bool {
    let a = develop(s, f, a);
    let b = develop(s, g, b);
    if s.shape.is_open() {
        if f.kind.marking() {
            return marks::touches(s, &a, &b);
        }
        if g.kind.marking() {
            return marks::touches(s, &b, &a);
        }
        return overlap(&a, &b) || overlap(&heel::inner(s, f, &a), &heel::inner(s, g, &b));
    }
    let c = s.perimeter();
    let middle = |v: &[Point]| {
        let [lo, hi] = marks::bounds(v);
        (lo[1] + hi[1]) / 2.
    };
    let shift = ((middle(&a) - middle(&b)) / c).round();
    [shift, shift - 1., shift + 1.].into_iter().any(|k| {
        let b = b.iter().map(|p| [p[0], p[1] + k * c]).collect::<Vec<_>>();
        if f.kind.marking() {
            marks::touches(s, &a, &b)
        } else if g.kind.marking() {
            marks::touches(s, &b, &a)
        } else {
            overlap(&a, &b)
        }
    })
}
