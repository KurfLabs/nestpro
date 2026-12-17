//! TL442–443. Keep the two halves of a sharp turn distinct.
use crate::engine::{
    tube::{Section, Shape},
    tubecam::{CamFace, CamPoint},
};

pub(super) fn supported(s: &Section) -> bool {
    matches!(s.shape, Shape::Square | Shape::Rectangular)
        && s.corner_radius() == 0.
        && s.width.min(s.height) > 3. * s.wall
}

pub(super) fn stops(a: &CamPoint, b: &CamPoint, length: f64) -> Result<Vec<f64>, String> {
    let turn = ((b.a - a.a + 180.).rem_euclid(360.) - 180.).abs();
    let scale = if (a.p[0] - b.p[0]).abs() < 1e-6 || turn > super::super::ends::SHARP_STEP {
        length.max(turn * (10. / 6.))
    } else {
        length
    };
    super::super::linear::stops(scale)
}

pub(super) fn smooth(faces: &mut Vec<CamFace>, start: &mut usize) {
    if *start > 0 {
        let mut run = faces.split_off(*start);
        super::super::ends::measured::smooth(&mut run);
        faces.extend(run);
    }
    *start = faces.len();
}

// Continue a smooth turn but retain an actual bend or a reversal
// inside the pivot region. Use the common flat as the drawing plane.
pub(super) fn continues(prev: &CamFace, a: &CamPoint, b: &CamPoint) -> bool {
    let [.., p, q] = &prev.points[..] else { return false };
    let step = |p: &CamPoint, q: &CamPoint| [q.p[0] - p.p[0], q.p[1] - p.p[1] + q.p[2] - p.p[2]];
    let [x, y] = step(p, q);
    let [u, v] = step(a, b);
    let length = x.hypot(y) * u.hypot(v);
    length > 1e-12 && x * u + y * v > 0. && (x * v - y * u).abs() < 0.001 * length
}

pub(super) fn full(a: &CamPoint, b: &CamPoint) -> bool {
    let sweep = ((b.a - a.a + 180.).rem_euclid(360.) - 180.).abs();
    (a.p[0] - b.p[0]).abs() < 1e-9 && (sweep - 45.).abs() < 1e-7
}

/// Calculate on the actual side, in distance from the pivot.
/// The first six intervals follow travel in either direction.
/// Avoid subtracting a small step from the full perimeter.
pub(super) fn step(s: &Section, a: &CamPoint, b: &CamPoint, i: usize) -> CamPoint {
    let (k, half) = if a.n[1].abs() > 0.5 { (2, s.height * 0.5) } else { (1, s.width * 0.5) };
    let outward = a.p[k].abs() < b.p[k].abs();
    let fraction = match (outward, i <= 6) {
        (true, true) => 0.56 * i as f64 / 6.,
        (true, false) => 0.56 + 0.44 * (i - 6) as f64 / 4.,
        (false, true) => 0.44 + 0.56 * (6 - i) as f64 / 6.,
        (false, false) => 0.44 * (10 - i) as f64 / 4.,
    };
    let mut p = a.p;
    let pivot = 1.5 * s.wall;
    p[k] = (half - pivot + pivot * fraction).copysign(p[k]);
    let (inside, v) = crate::engine::tube::radial::contact(s, [p[1], p[2]]);
    super::point(p, v, a.n, (p[1] - inside[0]).hypot(p[2] - inside[1]), a.radius)
}
