//! TU58. Check the *ordered* cut against the outside flats and arcs.
//! Finding a bounding box or a circle through the vertices is insufficient.
use super::{Face, Kind, Section, Shape};
use std::f64::consts::FRAC_PI_2;

mod profile;
#[cfg(test)]
pub(super) use profile::lap as profile_lap;
pub(super) use profile::{append_window, checked_station, chord_lap, recover as measured};

type Point = [f64; 2];

/// Estimated positional tolerance for original, unsmoothed CAM points.
pub(super) const FIT: f64 = 0.005;

fn plus(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1]]
}
fn minus(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}
fn scale(p: Point, s: f64) -> Point {
    [s * p[0], s * p[1]]
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn normal(f: Face) -> Point {
    let [_, a, b] = f.normal();
    [a, b]
}

struct Edge {
    origin: Point,
    u: Point,
    v: Point,
    radius: f64,
    start: f64,
    length: f64,
}

impl Edge {
    fn at(&self, d: f64) -> Point {
        if self.radius == 0.0 {
            return plus(self.origin, scale(self.u, d));
        }
        let (sin, cos) = (d / self.radius).sin_cos();
        plus(self.origin, plus(scale(self.u, cos * self.radius), scale(self.v, sin * self.radius)))
    }

    fn nearest(&self, p: Point) -> (f64, f64) {
        let rel = minus(p, self.origin);
        let along =
            if self.radius == 0.0 { dot(rel, self.u) } else { self.radius * dot(rel, self.v).atan2(dot(rel, self.u)) }
                .clamp(0.0, self.length);
        (distance(self.at(along), p), self.start + along)
    }
}

/// An outside contour in the plane of the stock or an unrolled feature.
/// Start at the high-across end of the first face, travel towards low across.
/// Each arc spans the two adjacent outward normals.
struct Outline {
    edges: Vec<Edge>,
    total: f64,
    open: bool,
}

impl Outline {
    fn new(half: Point, r: f64, faces: &[Face], open: bool) -> Self {
        let mut edges = Vec::with_capacity(8);
        let mut total = 0.0;
        let mut add = |origin, u, v, radius, length| {
            if length > 1e-10 {
                edges.push(Edge { origin, u, v, radius, start: total, length });
                total += length;
            }
        };
        let out = |face| dot(half, normal(face)).abs();
        for (i, &face) in faces.iter().enumerate() {
            let next = faces[(i + 1) % faces.len()];
            let n = normal(face);
            let across = [n[1], -n[0]];
            let side = dot(half, across).abs();
            let last = open && i + 1 == faces.len();
            let high = side - if open && i == 0 { 0.0 } else { r };
            let low = -side + if last { 0.0 } else { r };
            add(plus(scale(n, out(face)), scale(across, high)), scale(across, -1.0), [0.0; 2], 0.0, high - low);
            if !last && r > 0.0 {
                let centre = plus(scale(n, out(face) - r), scale(normal(next), out(next) - r));
                add(centre, n, normal(next), r, r * FRAC_PI_2);
            }
        }
        Self { edges, total, open }
    }

    fn station(&self, p: Point) -> Option<f64> {
        self.edges
            .iter()
            .map(|e| e.nearest(p))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|&(d, _)| d <= FIT)
            .map(|(_, s)| s)
    }

    // Check straight jumps at every crossed tangent or sharp corner and
    // inside the intervening arcs. This catches a skipped side even when
    // both endpoints are exactly on the stock.
    fn follows(&self, a: Point, b: Point, from: f64, to: f64, limit: f64) -> bool {
        let (lo, hi) = (from.min(to), from.max(to));
        let span = hi - lo;
        if span < 1e-10 {
            return true;
        }
        let s = if lo < 0.0 {
            self.total
        } else if hi > self.total {
            -self.total
        } else {
            0.0
        };
        let at = |pos: f64| plus(a, scale(minus(b, a), (pos - from) / (to - from)));
        let mut arc = false;
        for e in &self.edges {
            let left = e.start;
            let right = e.start + e.length;
            for shift in [0.0, s] {
                let x = lo.max(left - shift);
                let y = hi.min(right - shift);
                if x >= y {
                    continue;
                }
                if e.radius > 0.0 {
                    arc = true;
                }
                for z in [x, (x + y) * 0.5, y] {
                    if distance(e.at(z + shift - left), at(z)) > limit {
                        return false;
                    }
                }
                if s == 0.0 {
                    break;
                }
            }
        }
        !arc || span - distance(a, b) <= 2.0 * FIT + span * 0.003
    }

    fn matches(&self, points: &[Point], chord: f64) -> bool {
        if points.len() < 2 || self.total < 4.0 * FIT || !self.total.is_finite() {
            return false;
        }
        let Some(first) = self.station(points[0]) else { return false };
        let mut prev = first;
        let (mut travel, mut absolute) = (0.0, 0.0);
        for pair in points.windows(2) {
            let Some(next) = self.station(pair[1]) else { return false };
            let mut delta = next - prev;
            if !self.open && delta.abs() > self.total / 2.0 {
                delta -= delta.signum() * self.total;
            }
            if !self.follows(pair[0], pair[1], prev, prev + delta, chord) {
                return false;
            }
            travel += delta;
            absolute += delta.abs();
            prev = next;
        }
        let closed = self.open || distance(points[0], *points.last().unwrap()) <= FIT;
        closed && (travel.abs() - self.total).abs() <= 2.0 * FIT && absolute - travel.abs() <= 2.0 * FIT
    }
}

pub(super) fn end(s: &Section, points: &[Point]) -> bool {
    let r = if s.shape == Shape::Round { s.width * 0.5 } else { s.corner_radius() };
    Outline::new([s.width * 0.5, s.height * 0.5], r, s.shape.boundary_faces(), s.shape.is_open()).matches(points, 0.035)
}

fn circle(points: &[Point]) -> Option<(Point, Kind)> {
    let a = points[0];
    let b = *points.iter().max_by(|&&p, &&q| distance(a, p).total_cmp(&distance(a, q)))?;
    let u = minus(b, a);
    let cross = |v: Point| u[0] * v[1] - u[1] * v[0];
    let v = points.iter().map(|&p| minus(p, a)).max_by(|&p, &q| cross(p).abs().total_cmp(&cross(q).abs()))?;
    let d = 2.0 * cross(v);
    if d.abs() < FIT * FIT {
        return None;
    }
    let (uu, vv) = (dot(u, u), dot(v, v));
    let centre = plus(a, [(uu * v[1] - vv * u[1]) / d, (vv * u[0] - uu * v[0]) / d]);
    let r = distance(a, centre);
    if !r.is_finite() || r <= FIT || points.iter().any(|&p| (distance(centre, p) - r).abs() > FIT) {
        return None;
    }
    let q: Vec<_> = points.iter().map(|&p| minus(p, centre)).collect();
    Outline::new([r, r], r, &Face::ALL, false).matches(&q, 0.021).then_some((centre, Kind::Hole { diameter: 2.0 * r }))
}

fn aligned(points: &[Point], angle: f64, slot_only: bool) -> Option<(Point, Kind)> {
    let (s, c) = angle.sin_cos();
    let mut uv: Vec<_> = points.iter().map(|&[x, y]| [c * x + s * y, c * y - s * x]).collect();
    let mut lo = uv[0];
    let mut hi = uv[0];
    for p in &uv {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    let centre = scale(plus(lo, hi), 0.5);
    let [a, b] = scale(minus(hi, lo), 0.5);
    if a.min(b) <= FIT {
        return None;
    }
    // There may be no point at the extreme tip of a semicircle. Infer
    // the two centres from its chord widths before testing a rounded box.
    if (a - b).abs() > FIT {
        let long = usize::from(a < b);
        let short = 1 - long;
        let radius = a.min(b);
        let mut left = f64::INFINITY;
        let mut right = f64::NEG_INFINITY;
        for q in &uv {
            let offset = q[short] - centre[short];
            let dx = (radius * radius - offset * offset).max(0.0).sqrt();
            left = left.min(q[long] + dx);
            right = right.max(q[long] - dx);
        }
        // TU189. Chord widths become ill-conditioned at tangency.
        // Use both complete straight sides when their ends agree.
        let side = |at: f64| {
            let mut ends = (f64::INFINITY, f64::NEG_INFINITY);
            for q in uv.iter().filter(|q| (q[short] - at).abs() < 1e-7) {
                ends.0 = ends.0.min(q[long]);
                ends.1 = ends.1.max(q[long]);
            }
            ends
        };
        let (a0, a1) = side(lo[short]);
        let (b0, b1) = side(hi[short]);
        if a1 - a0 > FIT
            && b1 - b0 > FIT
            && (a0 - b0).abs() < 1e-7
            && (a1 - b1).abs() < 1e-7
            && (a0 - left).abs() < FIT
            && (a1 - right).abs() < FIT
        {
            left = (a0 + b0) * 0.5;
            right = (a1 + b1) * 0.5;
        }
        if right - left > FIT {
            let mut middle = centre;
            middle[long] = (left + right) / 2.0;
            let mut half = [radius; 2];
            half[long] += (right - left) / 2.0;
            let q: Vec<_> = uv.iter().map(|&p| minus(p, middle)).collect();
            if Outline::new(half, radius, &Face::ALL, false).matches(&q, 0.021) {
                let [x, y] = middle;
                let angle = (angle.to_degrees() + 90.0 * long as f64).rem_euclid(180.0);
                return Some((
                    [c * x - s * y, s * x + c * y],
                    Kind::Slot { length: 2.0 * half[long], width: 2.0 * radius, angle },
                ));
            }
        }
    }
    if slot_only {
        return None;
    }
    // For a tangent corner, the two distances to the bounding edges
    // satisfy (r - dx)^2 + (r - dy)^2 = r^2. A flat gives an upper bound.
    let mut r = a.min(b);
    for p in &mut uv {
        *p = minus(*p, centre);
        let (x, y) = ((a - p[0].abs()).max(0.0), (b - p[1].abs()).max(0.0));
        r = r.min(x + y + (2.0 * x * y).sqrt());
    }
    if r < FIT {
        r = 0.0;
    }
    let kind = Kind::Rectangle { width: 2.0 * a, height: 2.0 * b, corner: r };
    if !Outline::new([a, b], r, &Face::ALL, false).matches(&uv, 0.021) {
        return None;
    }
    let [x, y] = centre;
    Some(([c * x - s * y, s * x + c * y], kind))
}

/// TL436, TU708. An almost axial flat slot can have a very short
/// interval on either side of entry. Keep the recovered cap direction
/// only if the two ends of its diameter and the interval agree.
pub(super) fn cap_direction(points: &[Point], centre: Point, kind: &Kind) -> Option<Kind> {
    let Kind::Slot { length, width, angle: 0. } = *kind else { return None };
    let [first, next, .., prev, last] = points else { return None };
    let near = |q: Point, at: Point| distance(q, at) < 1e-6;
    if !near(*first, plus(centre, [length * 0.5, 0.])) || !near(*first, *last) {
        return None;
    }
    let side = |sign| {
        let tip = plus(centre, [(length - width) * 0.5, sign * width * 0.5]);
        points.iter().find(|&&q| near(q, tip)).map(|q| q[0])
    };
    let shift = (side(-1.)? - side(1.)?) * 0.5;
    if !(1e-9..=1e-6).contains(&shift.abs()) {
        return None;
    }
    let q = if shift > 0. { next } else { prev };
    if !near(*q, *first) || (q[1] - first[1] - shift).abs() > 1e-9 || (q[0] - first[0]).abs() > 1e-9 {
        return None;
    }
    let tilt = (shift * 2.).atan2(width);
    if (length * tilt.sin()).abs() > 1e-6 {
        return None;
    }
    // The direction refines the sampling grid. Keep the fitted size.
    Some(Kind::Slot { length, width, angle: tilt.to_degrees().rem_euclid(180.) })
}

pub(super) fn feature(points: &[Point]) -> Option<(Point, Kind)> {
    if points.len() < 5 || points.iter().flatten().any(|v| !v.is_finite()) {
        return None;
    }
    circle(points).or_else(|| aligned(points, 0.0, false)).or_else(|| {
        let longest = points.windows(2).map(|p| minus(p[1], p[0])).max_by(|&p, &q| dot(p, p).total_cmp(&dot(q, q)))?;
        aligned(points, longest[1].atan2(longest[0]), true)
    })
}

/// TU66. Walk inward from each free toe as far as the first full-length
/// point. A cope has a constant setback, an optional axial step and a
/// 45° transition. A second pass compares the complete 3D paths.
pub(super) fn copes(s: &Section, points: &[&super::CamPoint], limit: f64) -> Result<super::EndCut, String> {
    let mut end = super::EndCut::default();
    let unsupported = "The end does not match a leg cope. Keep the original path.";
    let Some(legs) = s.free_legs() else { return Err(unsupported.into()) };
    if points.len() < 3 {
        return Err(unsupported.into());
    }
    let depth = |p: &super::CamPoint| if limit > 0. { limit - p.p[0] } else { p.p[0] };
    for (slot, leg) in legs.into_iter().enumerate() {
        let n = leg.normal();
        let half = if n[1] == 0. { s.height * 0.5 } else { s.width * 0.5 };
        let edge = leg.across();
        let across = (if edge[1] == 0. { s.height * 0.5 } else { s.width * 0.5 }) * if slot == 0 { 1. } else { -1. };
        let toe = [n[1] * half + edge[1] * across, n[2] * half + edge[2] * across];
        let last = points.len() - 1;
        let reverse = distance(toe, [points[0].p[1], points[0].p[2]]) > FIT;
        let at = |i: usize| points[if reverse { last - i } else { i }];
        if distance(toe, [at(0).p[1], at(0).p[2]]) > FIT {
            return Err(unsupported.into());
        }
        let setback = depth(at(0));
        if setback.abs() <= FIT {
            continue;
        }
        let inward = |p: &super::CamPoint| half - p.p[1] * n[1] - p.p[2] * n[2];
        let begin = (1..=last).find(|&i| (depth(at(i)) - setback).abs() > FIT).ok_or(unsupported)?;
        let finish = (begin..=last).find(|&i| depth(at(i)).abs() <= FIT).ok_or(unsupported)?;
        let mut land = inward(at(begin - 1));
        if (land - s.wall).abs() < 1e-7 {
            land = s.wall;
        }
        let chamfer = (inward(at(finish)) - land).max(0.);
        let mut prior = setback;
        for i in begin..=finish {
            let pos = inward(at(i)) - land;
            let x = depth(at(i));
            let vertical = pos.abs() <= FIT && x >= chamfer - FIT;
            if x > prior + FIT || (!vertical && (x + pos - chamfer).abs() > FIT) {
                return Err(unsupported.into());
            }
            prior = x;
        }
        end.set_cope(s, leg, Some(setback), Some(land), Some(chamfer))?;
    }
    if !end.coped() {
        return Err(unsupported.into());
    }
    Ok(end)
}

/// TU73. Check every saved point and tool direction after deriving
/// each possible single slope from the axial span. A square-to-wall
/// projection has one wall less run than the full outside width.
pub(super) fn radial(s: &Section, path: &[&super::CamPoint], x: f64) -> Option<super::EndCut> {
    use crate::engine::tube::{EndCut, MITRE_MAX};
    let depth = path.iter().map(|q| (q.p[0] - x).abs()).fold(0., f64::max);
    if depth <= FIT {
        return None;
    }
    let mut found = None;
    for (side, span) in [(false, s.width), (true, s.height)] {
        let travel = span - s.wall;
        if travel <= 0. || depth > travel * MITRE_MAX.to_radians().tan() + FIT {
            continue;
        }
        let angle = (depth / travel).atan().to_degrees().min(MITRE_MAX);
        for a in [angle, -angle] {
            let e = EndCut {
                top: if side { 0. } else { a },
                side: if side { a } else { 0. },
                radial: true,
                ..Default::default()
            };
            let valid = path.iter().all(|q| {
                let (d, tool, wall) = e.radial_cut(s, [q.p[1], q.p[2]]);
                let position = if x == 0. { d } else { x - d };
                (position - q.p[0]).abs() <= FIT && super::distance(tool, q.v) <= 0.0001 && (wall - q.wall).abs() <= FIT
            });
            if valid {
                if found.is_some() {
                    return None;
                }
                found = Some(e);
            }
        }
    }
    found
}

/// TL200, TU77. Infer the base from the corners, never the first
/// point (which can be halfway along a tongue). Continuous spans can
/// wrap through the first point and have intermediate axial samples.
pub(super) fn steps(s: &Section, path: &[&super::CamPoint], x: f64) -> Option<super::EndCut> {
    use crate::engine::tube::{EndCut, EndStep, MAX_STEPS, StepKind};
    if s.shape == Shape::Round {
        return arc_steps(s, path, x);
    }
    if !matches!(s.shape, Shape::Square | Shape::Rectangular | Shape::FlatOval) {
        return None;
    }
    let depth = |p: &super::CamPoint| if x == 0. { p.p[0] } else { x - p.p[0] };
    let flat = |q: &super::CamPoint| {
        let [_, y, z] = q.p;
        let (w, h) = (s.width * 0.5, s.height * 0.5);
        let bend = s.corner_radius().max(1.5 * s.wall);
        if z.abs() < h - bend && (y.abs() - w).abs() <= FIT {
            Some(if y < 0. { (Face::Side, z) } else { (Face::OtherSide, -z) })
        } else if y.abs() < w - bend && (z.abs() - h).abs() <= FIT {
            Some(if z > 0. { (Face::Top, y) } else { (Face::Bottom, -y) })
        } else {
            None
        }
    };
    let base = depth(path.iter().find(|p| flat(p).is_none())?);
    if base < -FIT {
        return None;
    }
    let mut axial = 0.;
    let mut groups = Vec::<EndStep>::new();
    for pair in path.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (da, db) = (depth(a), depth(b));
        let travel = (a.p[1] - b.p[1]).hypot(a.p[2] - b.p[2]);
        if travel <= 1e-7 {
            axial += (da - db).abs();
            if (da - db).abs() < 1e-7 {
                continue;
            }
        } else if (da - db).abs() > FIT {
            return None;
        } else if (da - base).abs().max((db - base).abs()) <= FIT {
            continue;
        }
        let (face, u) = flat(a)?;
        let (other, v) = flat(b)?;
        if face != other
            || [a, b].iter().any(|p| super::distance(p.v, face.normal()) > 0.0001 || (p.wall - s.wall).abs() > FIT)
        {
            return None;
        }
        if travel <= 1e-7 {
            continue;
        }
        let diff = (da + db) * 0.5 - base;
        let kind = if diff > 0. { StepKind::Notch } else { StepKind::Tongue };
        let mut step = EndStep { face, kind, across: (u + v) * 0.5, width: (u - v).abs(), depth: diff.abs() };
        while let Some(k) = groups.iter().position(|f| {
            f.face == face
                && f.kind == kind
                && (f.depth - step.depth).abs() <= FIT
                && ((f.across - step.across).abs() - (f.width + step.width) * 0.5).abs() <= 1e-6
        }) {
            let old = groups.remove(k);
            step.across = (step.across * step.width + old.across * old.width) / (step.width + old.width);
            step.width += old.width;
        }
        groups.push(step);
        if groups.len() > MAX_STEPS + 1 {
            return None;
        }
    }
    if groups.is_empty() || groups.len() > MAX_STEPS {
        return None;
    }
    if (axial - 2. * groups.iter().map(|f| f.depth).sum::<f64>()).abs() > FIT {
        return None;
    }
    let mut end = EndCut::default();
    for (i, f) in groups.into_iter().enumerate() {
        end.set_step(s, i, Some(f)).ok()?;
    }
    ((base - end.step_base()).abs() <= FIT).then_some(end)
}

/// TL204, TU93. For a two-level round end take the full-length arcs
/// as tongues. Cutting complementary notches would leave the same part.
fn arc_steps(s: &Section, path: &[&super::CamPoint], x: f64) -> Option<super::EndCut> {
    use crate::engine::tube::{EndCut, EndStep, MAX_STEPS, StepKind};
    let r = s.width * 0.5;
    let depth = |q: &super::CamPoint| if x == 0. { q.p[0] } else { x - q.p[0] };
    let base = path.iter().map(|p| depth(p)).fold(0., f64::max);
    if base <= 2. * FIT || super::distance(path.first()?.p, path.last()?.p) > FIT {
        return None;
    }
    let az = |q: &super::CamPoint| (-q.p[1]).atan2(q.p[2]);
    for q in path {
        let radius = q.p[1].hypot(q.p[2]);
        let n = [0., q.p[1] / radius, q.p[2] / radius];
        if radius <= 0.
            || (radius - r).abs() > FIT
            || super::distance(n, q.v) > super::AXIS
            || super::distance(n, q.n) > super::AXIS
            || (q.wall - s.wall).abs() > FIT
            || depth(q) < -FIT
        {
            return None;
        }
    }
    let mut arcs = Vec::new();
    let mut axial = 0.;
    let mut total = 0.;
    for pair in path.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (da, db) = (depth(a), depth(b));
        let d = az(b) - az(a);
        let turn = d.sin().atan2(d.cos());
        // TL454. Two bearings on the same level can differ by less
        // than a millionth of a millimetre near a displaced entry.
        // Keep that arc in the width. An axial return changes depth.
        if turn.abs() * r <= 1e-10 || (turn.abs() * r <= 1e-6 && (db - da).abs() > 1e-9) {
            axial += (db - da).abs();
            continue;
        }
        if (db - da).abs() > FIT || total * turn < -1e-8 {
            return None;
        }
        let at_base = (da - base).abs().max((db - base).abs()) <= FIT;
        if !at_base && da.abs().max(db.abs()) > FIT {
            return None;
        }
        total += turn;
        arcs.push((az(a), turn, at_base));
    }
    if (total.abs() - std::f64::consts::TAU).abs() * r > FIT {
        return None;
    }
    // Start in a recess so a tongue crossing the file's seam stays whole.
    let first = arcs.iter().position(|a| a.2)?;
    arcs.rotate_left(first);
    let mut groups: Vec<(f64, f64)> = Vec::new();
    let mut join = false;
    for (start, sweep, at_base) in arcs {
        if !at_base {
            if join {
                groups.last_mut()?.1 += sweep;
            } else {
                groups.push((start, sweep));
            }
        }
        join = !at_base;
    }
    if groups.is_empty() || groups.len() > MAX_STEPS || (axial - 2. * base * groups.len() as f64).abs() > FIT {
        return None;
    }
    let mut end = EndCut::default();
    for (i, (start, sweep)) in groups.into_iter().enumerate() {
        let mut f =
            EndStep { face: Face::Top, across: 0., kind: StepKind::Tongue, width: sweep.abs() * r, depth: base };
        f.set_around(s, (start + sweep * 0.5).to_degrees());
        end.set_step(s, i, Some(f)).ok()?;
    }
    Some(end)
}
