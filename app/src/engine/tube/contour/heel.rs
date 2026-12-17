//! TU353–357. The outside and inside of an angle or channel have
//! independent bend radii. Follow both strips from one toe to the
//! other, without periodic copies or a closing line at the opening.
use super::super::{CutPoint, V3, add, dist, mul, norm, sub};
use super::{EPS, Face, Feature, On, Point, Section, surface::Station};
use std::f64::consts::FRAC_PI_2;

#[derive(Clone, Copy)]
pub(super) struct Skin<'a> {
    section: &'a Section,
    radius: f64,
    depth: f64,
    pub pitch: f64,
}
impl<'a> Skin<'a> {
    pub(super) fn new(s: &'a Section, inside: bool) -> Self {
        let (depth, radius) = if inside { (s.wall, s.inner_corner()) } else { (0., s.corner_radius()) };
        let pitch = 0.5 * (s.width + s.height) - 2. * (depth + radius) + FRAC_PI_2 * radius;
        Self { section: s, radius, depth, pitch }
    }
    fn centre(self, i: usize) -> f64 {
        i as f64 * self.pitch
    }

    // TU353. The first face centre is station zero. The last toe has
    // its own limit, even on a channel with two identical flanges.
    pub(super) fn limits(self) -> [f64; 2] {
        let s = self.section;
        let faces = s.shape.faces();
        let i = faces.len() - 1;
        [-s.half_span(faces[0]) + s.toe_at(false), self.centre(i) + s.half_span(faces[i]) - s.toe_at(true)]
    }
    fn tangents(self, i: usize) -> [f64; 2] {
        let start = self.centre(i) + self.section.half_span(self.section.shape.faces()[i]) - self.depth - self.radius;
        [start, start + FRAC_PI_2 * self.radius]
    }
    // The direction within the current segment distinguishes two
    // normals at a single sharp vertex.
    pub(super) fn at(self, u: f64, toward: f64) -> (V3, V3) {
        let s = self.section;
        let faces = s.shape.faces();
        let flat = |i: usize| {
            let f = faces[i];
            (add(mul(f.normal(), s.face_out(f) - self.depth), mul(f.across(), self.centre(i) - u)), f.normal())
        };
        for (i, pair) in faces.windows(2).enumerate() {
            let [a, b] = self.tangents(i);
            if toward <= a {
                return flat(i);
            }
            if toward < b && self.radius > 0. {
                let (f, g) = (pair[0], pair[1]);
                let t = ((u - a) / self.radius).clamp(0., FRAC_PI_2);
                let n = add(mul(f.normal(), t.cos()), mul(g.normal(), t.sin()));
                let centre = sub(s.heel(f, g), mul(add(f.normal(), g.normal()), self.depth + self.radius));
                return (add(centre, mul(n, self.radius)), n);
            }
        }
        flat(faces.len() - 1)
    }
}

pub(in crate::engine) fn centre(s: &Section, face: Face) -> f64 {
    let i = s.shape.faces().iter().position(|&v| v == face).unwrap_or_default();
    Skin::new(s, false).centre(i)
}

// Only a contour continuing beyond a bend can use the second face.
// Existing openings on a single flat still use its through limits.
pub(super) fn crosses(s: &Section, f: &Feature) -> bool {
    let On::Face(face) = f.on else { return false };
    let faces = s.shape.faces();
    if !faces.contains(&face) {
        return false;
    }
    let [lo, hi] = f.kind.limits();
    let (a, b) = s.flat_limits(face, false);
    (Some(&face) != faces.last() && f.across + lo[1] < a - EPS)
        || (Some(&face) != faces.first() && f.across + hi[1] > b + EPS)
}

pub(super) fn placement(s: &Section, f: &Feature) -> Result<(), String> {
    let On::Face(face) = f.on else { return Err("Choose a face on the open section.".into()) };
    let [lo, hi] = f.kind.limits();
    let c = centre(s, face) - f.across;
    let [a, b] = Skin::new(s, false).limits();
    if c - hi[1] <= a + EPS || c - lo[1] >= b - EPS {
        return Err("The contour runs into a free edge. Move it away from the toes or use a setback at the end.".into());
    }
    if c - lo[1] <= c - hi[1] + EPS
        || !(0..s.shape.faces().len() - 1).any(|i| {
            let [x, y] = Skin::new(s, false).tangents(i);
            c - lo[1] > x + EPS && c - hi[1] < y - EPS
        })
    {
        return Err("Choose the face that carries the contour. Start on a flat or cross a heel.".into());
    }
    // Stop an outline which zigzags across the bends before building
    // a large mesh. Even the nominal path needs a point at every split.
    if let super::Kind::Contour { points } = &f.kind {
        let levels = levels(s);
        let mut count = points.len();
        for pair in points.windows(2) {
            let (u, v) = (c - pair[0][1], c - pair[1][1]);
            let first = levels.partition_point(|&q| q <= u.min(v) + 1e-9);
            let last = levels.partition_point(|&q| q < u.max(v) - 1e-9);
            count += last.saturating_sub(first);
            if count > crate::engine::tubeprogram::MAX_POINTS {
                return Err("Too many bend crossings for one program. Simplify this window.".into());
            }
        }
    }
    Ok(())
}

// TU354. Keep the same across coordinate on the unaffected flats.
// At the bend join the two developed strips in proportion to the
// distance travelled. For a sharp bend this gives the box pivot.
// The turn must include both tangencies and end before the next turn.
fn limits(s: &Section, i: usize) -> (f64, f64) {
    let faces = s.shape.faces();
    let last = faces.len() - 1;
    let a = s.half_span(faces[i]);
    let b = s.half_span(faces[i + 1]);
    let before = if i == 0 { 2. * a - s.toe_at(false) } else { a };
    let after = if i + 1 == last { 2. * b - s.toe_at(true) } else { b };
    let p = (1.5 * s.wall).max(s.wall + s.inner_corner()).max(s.corner_radius()).min(before).min(after);
    (a - p, b - p)
}
fn map(s: &Section, u: f64, reverse: bool) -> f64 {
    let from = Skin::new(s, reverse);
    let to = Skin::new(s, !reverse);
    for i in 0..s.shape.faces().len() - 1 {
        let (a, b) = limits(s, i);
        let lo = from.centre(i) + a;
        if u <= lo {
            return to.centre(i) + (u - from.centre(i));
        }
        let hi = from.centre(i + 1) - b;
        if u < hi {
            return to.centre(i) + a + (u - lo) * (to.pitch - a - b) / (hi - lo);
        }
    }
    let last = s.shape.faces().len() - 1;
    to.centre(last) + (u - from.centre(last))
}
pub(in crate::engine::tube) fn inside_station(s: &Section, u: f64) -> f64 {
    map(s, u, false)
}
pub(super) fn outside_station(s: &Section, u: f64) -> f64 {
    map(s, u, true)
}

// TU355. Split at both skins' tangencies and at the pivot limits.
// A straight edge across a sharp heel needs intermediate poses even
// when none of its outside points lie on a radius.
pub(super) fn levels(s: &Section) -> Vec<f64> {
    let surface = Skin::new(s, false);
    let mut out = surface.limits().to_vec();
    for i in 0..s.shape.faces().len() - 1 {
        let (a, b) = limits(s, i);
        let lo = surface.centre(i) + a;
        let hi = surface.centre(i + 1) - b;
        for k in 0..=24 {
            out.push(lo + (hi - lo) * k as f64 / 24.)
        }
        for inside in [false, true] {
            let skin = Skin::new(s, inside);
            let [start, finish] = skin.tangents(i);
            let r = skin.radius;
            let count = if r > 0. {
                let max_angle = 2. * (1. - (0.004 / r).min(1.)).acos();
                ((FRAC_PI_2 / max_angle).ceil() as usize).clamp(18, 4096)
            } else {
                1
            };
            for k in 0..=count {
                let t = start + (finish - start) * k as f64 / count as f64;
                out.push(if inside { outside_station(s, t) } else { t });
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    out
}

// TU356. The outside normal still selects the surface. Aim through
// the corresponding position on the root, including on the flanks.
pub(super) fn sample(s: &Section, [x, u]: Point, toward: f64) -> Station {
    let outer = Skin::new(s, false);
    let inner = Skin::new(s, true);
    let (mut p, normal) = outer.at(u, toward);
    let (q, _) = inner.at(inside_station(s, u), inside_station(s, toward));
    let wall = dist(p, q);
    let tool = norm(sub(p, q));
    let curve = (0..s.shape.faces().len() - 1).any(|i| {
        let (a, b) = limits(s, i);
        toward > outer.centre(i) + a && toward < outer.centre(i + 1) - b
    });
    p[0] = x;
    Station { cut: CutPoint { p, normal, tool }, wall, radius: curve.then_some(s.corner_radius()) }
}

pub(super) fn inner_centre(s: &Section, face: Face) -> f64 {
    let i = s.shape.faces().iter().position(|&v| v == face).unwrap_or_default();
    Skin::new(s, true).centre(i)
}

// Flat neighbours pass straight through. A bent path can therefore
// intersect another opening on just one surface near the heel.
pub(super) fn inner(s: &Section, f: &Feature, path: &[Point]) -> Vec<Point> {
    if super::wraps(s, f) {
        // Only the limits of a turn change the slope of the map.
        let mut levels = Vec::new();
        let skin = Skin::new(s, false);
        for i in 0..s.shape.faces().len() - 1 {
            let (a, b) = limits(s, i);
            levels.extend([skin.centre(i) + a, skin.centre(i + 1) - b]);
        }
        levels.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        let pts = path.iter().map(|&[x, u]| [u, x]).collect();
        return super::profile::EndProfile { points: pts }
            .split(&levels)
            .into_iter()
            .map(|[u, x]| [x, inside_station(s, u)])
            .collect();
    }
    let On::Face(face) = f.on else { return vec![] };
    let d = inner_centre(s, face) - centre(s, face);
    path.iter().map(|&[x, u]| [x, u + d]).collect()
}

// TU359. Display the reach of an entered window in the same coordinates
// as the point editor. Each toe is a limit excluded from this range.
impl Section {
    pub fn window_across(&self, face: Face) -> Option<[f64; 2]> {
        if !self.shape.is_open() || !self.shape.faces().contains(&face) {
            return None;
        }
        let c = centre(self, face);
        let [lo, hi] = Skin::new(self, false).limits();
        Some([c - hi, c - lo])
    }
    pub fn heel_pitch(&self) -> Option<f64> {
        self.shape.is_open().then(|| Skin::new(self, false).pitch)
    }
}

// TU360. Invert a point on the actual open strip. Project onto each
// finite segment, including the two points at a sharp heel. The caller
// checks the residual, normal and tool on the selected surface.
pub(in crate::engine) fn station(s: &Section, p: V3) -> f64 {
    let skin = Skin::new(s, false);
    closest(s, p, skin.limits())
}

// TU831. The end follows the outside to the actual toes. A window
// through the wall still uses the inset limits above.
pub(in crate::engine) fn end_station(s: &Section, p: V3) -> f64 {
    let [lo, hi] = Skin::new(s, false).limits();
    closest(s, p, [lo - s.toe_at(false), hi + s.toe_at(true)])
}

pub(in crate::engine) fn end_position(s: &Section, u: f64) -> V3 {
    Skin::new(s, false).at(u, u).0
}

fn closest(s: &Section, [_, y, z]: V3, [mut lo, last]: [f64; 2]) -> f64 {
    use super::super::dot;
    let skin = Skin::new(s, false);
    let faces = s.shape.faces();
    let p = [0., y, z];
    let mut best = (f64::INFINITY, 0.);
    let mut take = |u: f64, mid: f64| {
        let d = dist(skin.at(u, mid).0, p);
        if d < best.0 {
            best = (d, u)
        }
    };
    for (i, &f) in faces.iter().enumerate() {
        let next = faces.get(i + 1);
        let [a, b] = if next.is_some() { skin.tangents(i) } else { [last, last] };
        let u = skin.centre(i) - dot(p, f.across());
        take(u.clamp(lo, a.max(lo)), 0.5 * (lo + a));
        if let Some(&g) = next
            && skin.radius > 0.
        {
            let v = sub(p, sub(s.heel(f, g), mul(add(f.normal(), g.normal()), skin.radius)));
            let t = dot(v, g.normal()).atan2(dot(v, f.normal())).clamp(0., FRAC_PI_2);
            take(a + t * skin.radius, 0.5 * (a + b));
        }
        lo = b;
    }
    best.1
}

// TU360. A chord between distant flanges can have both endpoints on
// the stock and still cut through empty space. Split at tangencies and
// compare each curved piece with the chord before offering a copy.
pub(in crate::engine) fn chord(s: &Section, u: f64, v: f64, tolerance: f64) -> bool {
    let skin = Skin::new(s, false);
    let (lo, hi) = (u.min(v), u.max(v));
    if hi - lo < tolerance {
        return true;
    }
    let (a, b) = (skin.at(lo, lo).0, skin.at(hi, hi).0);
    let test = |d: f64| {
        let w = (d - lo) / (hi - lo);
        dist(skin.at(d, d).0, add(a, mul(sub(b, a), w))) <= tolerance
    };
    for i in 0..s.shape.faces().len() - 1 {
        let [start, end] = skin.tangents(i);
        if start > hi || end < lo {
            continue;
        }
        let (l, h) = (start.max(lo), end.min(hi));
        if !test(l) || !test(h) || !test((l + h) * 0.5) {
            return false;
        }
        if skin.radius == 0. && lo + tolerance < start && start < hi - tolerance {
            return false;
        }
    }
    true
}
pub(super) fn root_normal(s: &Section, u: f64) -> V3 {
    let t = inside_station(s, u);
    Skin::new(s, true).at(t, t).1
}
