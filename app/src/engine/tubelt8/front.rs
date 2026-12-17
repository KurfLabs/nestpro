//! TL312–314, TU313–314. The CAM front follows the direction of
//! the cut. Keep it local to each face, including its two ends.
//! The post uses the tool and contact geometry independently.
mod marks;
mod rings;
pub(super) use rings::round_end;
pub(super) use marks::wrapped_mark;

use super::spline::Guide;
use crate::engine::{
    tube::{V3, entry::Edge},
    tubecam::CamPoint,
};
use std::f64::consts::FRAC_PI_2;

fn bearing(a: V3, b: V3) -> f64 {
    (a[1] * b[2] - a[2] * b[1]).atan2(a[1] * b[1] + a[2] * b[2])
}

// Locate a contact on a monotone cylindrical guide shorter than half
// a turn. Verify its measured position separately.
fn parameter(g: &Guide, start: V3, sweep: f64, u: f64) -> f64 {
    if u <= 1e-10 || u >= 1. - 1e-10 {
        return u;
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..42 {
        let mid = 0.5 * (lo + hi);
        if bearing(start, g.sample(mid)) / sweep < u { lo = mid } else { hi = mid }
    }
    (lo + hi) * 0.5
}

/// TL321, TU328. A centred transverse slot can start partway along
/// a flank. Its tangent guide continues back to the preceding crown
/// or cap, even if the entry or a finishing station splits that flank.
/// Use the guide for angles only unless the two sides were measured.
pub(super) struct Flank {
    guide: Guide,
    increasing: bool,
}

impl Flank {
    pub fn for_slot(
        feature: &crate::engine::tube::Feature,
        radius: Option<f64>,
        first: Edge,
        edge: Edge,
    ) -> Option<Self> {
        use crate::engine::tube::{Kind, On};
        let (On::Projected(_), Kind::Slot { length, width, angle }, Edge::Line(start, end), Edge::Line(a, b)) =
            (feature.on, &feature.kind, first, edge)
        else {
            return None;
        };
        if feature.across.abs() > 1e-6 || angle.to_radians().cos().abs() > 1e-9 {
            return None;
        }
        let r = radius?;
        let h = (length - width) / 2.;
        if !(h > 0. && h < r) || (a[1] - b[1]).abs() < 1e-7 {
            return None;
        }
        // TU328. Estimate the guide order from the initial approach
        // to the crown. A mirrored entry reverses the knot order.
        let reverse = start[1] * (end[1] - start[1]) < 0.;
        let sign = (a[1] + b[1]).signum();
        let span = (h / r).asin();
        let step = 2_f64.to_radians();
        let n = ((span / step - 1e-10).ceil() as usize).max(1);
        if n < 2 {
            return None;
        }
        let rising = a[1].abs() < b[1].abs();
        let mut xyz = Vec::with_capacity(n + 1);
        let mut at = Vec::with_capacity(n + 1);
        let mut dist = 0.;
        for i in 0..=n {
            let k = if reverse { n - i } else { i };
            let delta = if k == n { span } else { k as f64 * step };
            let t = if rising != reverse { delta } else { span - delta };
            let p = [0., sign * r * t.sin(), r * t.cos()];
            if let Some(&prev) = xyz.last() {
                dist += super::paths::distance(p, prev);
            }
            at.push(dist);
            xyz.push(p);
        }
        Some(Self { guide: Guide::fit(at, xyz)?, increasing: a[1] < b[1] })
    }
    fn parameter(&self, across: f64) -> f64 {
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if (self.guide.sample(mid)[1] < across) == self.increasing {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    }
    pub fn angle(&self, across: f64) -> Option<f64> {
        signed([0., 0., 1.], self.guide.tangent(self.parameter(across)))
    }
    pub fn height(&self, across: f64) -> f64 {
        self.guide.sample(self.parameter(across))[2]
    }
    pub fn between(&self, a: f64, b: f64, t: f64) -> f64 {
        let start = self.parameter(a);
        let end = self.parameter(b);
        self.guide.sample(start + t * (end - start))[1]
    }
}

pub(super) fn signed(v: V3, t: V3) -> Option<f64> {
    let [x, y, z] = t;
    let [a, b, c] = v;
    let along = a * x + b * y + c * z;
    let across = (a * y - b * x).hypot(a * z - c * x).hypot(b * z - c * y);
    (along.hypot(across) > 1e-14).then(|| (-along).atan2(across).to_degrees())
}

// Differentiate the intersection with the outside cylinder in the
// plane of the projection. The tool can still be turning on a lead.
fn projected(q: &CamPoint, axis: V3, dx: f64, du: f64) -> Option<f64> {
    let [_, s, c] = axis;
    let [_, y, z] = q.p;
    let height = s * y + c * z;
    if height <= 0. {
        return None;
    }
    let dz = -(c * y - s * z) * du / height;
    signed(q.v, [dx, c * du + s * dz, -s * du + c * dz])
}

pub(super) fn edge(q: &mut CamPoint, edge: Edge, t: f64) {
    let (dx, du) = match edge {
        Edge::Line(a, b) => (b[0] - a[0], b[1] - a[1]),
        Edge::Arc { from, sweep, .. } => {
            let (s, c) = (from + t * sweep).sin_cos();
            (-s * sweep, c * sweep)
        }
    };
    // The post's axial origin is at the other end of the part.
    q.front = projected(q, q.v, -dx, du);
}

pub(super) fn lead(points: &mut [CamPoint], axis: V3) {
    let (Some(a), Some(b)) = (points.first(), points.last()) else { return };
    let dx = b.p[0] - a.p[0];
    let du = axis[2] * (b.p[1] - a.p[1]) - axis[1] * (b.p[2] - a.p[2]);
    for q in points {
        q.front = projected(q, axis, dx, du);
    }
}

/// TL313, TL315, TU319. Parameterize a complete quarter at two
/// degrees in the inclined plane. The ray bearing in that plane
/// differs from the bearing on the section. Reuse the guide timing
/// when finding the tangent, leaving the path coordinates alone.
pub(super) fn ellipse(points: &mut [CamPoint], k: f64, times: impl Iterator<Item = f64>, weight: fn(f64, f64) -> f64) {
    const STEPS: usize = 45;
    let mut lengths = Vec::with_capacity(STEPS + 1);
    let mut knots = Vec::with_capacity(STEPS + 1);
    let mut previous = 0.;
    let mut length = 0.;
    for i in 0..=STEPS {
        let (s, c) = (FRAC_PI_2 * i as f64 / STEPS as f64).sin_cos();
        let angle = s.atan2(c * k.hypot(1.));
        let (s, c) = angle.sin_cos();
        length += (0.5 * (angle - previous)).sin() * weight(k, (angle + previous) * 0.5);
        lengths.push(length);
        knots.push([k * (1. - c), c, s]);
        previous = angle;
    }
    if let Some(g) = Guide::fit(lengths, knots) {
        for (q, t) in points.iter_mut().zip(times) {
            let [_, y, z] = g.sample(t);
            q.front = signed([0., y, z], g.tangent(t));
        }
    }
}

pub(super) fn quarter(points: &mut [CamPoint]) {
    let steps = points.len() - 1;
    ellipse(points, 0., (0..=steps).map(|i| i as f64 / steps as f64), |_, _| 1.);
}

/// TU314. When there is no fitted curve, take the local direction
/// in this face. A radial tool on an ideal surface is square to its
/// tangent. A repeated pole carries no direction of its own.
pub(super) fn estimate(points: &mut [CamPoint]) {
    estimate_with_chord(points, None);
}

pub(super) fn estimate_with_chord(points: &mut [CamPoint], chord: Option<(usize, V3)>) {
    for i in 0..points.len() {
        let q = &points[i];
        if q.front.is_some() {
            continue;
        }
        let position = |k: usize| match chord {
            Some((j, p)) if j == k => p,
            _ => points[k].p,
        };
        let a = position(i.saturating_sub(1));
        let b = position((i + 1).min(points.len() - 1));
        let t = std::array::from_fn(|j| b[j] - a[j]);
        let angle = if super::paths::distance(q.v, q.n) < 1e-9 { 0. } else { signed(q.v, t).unwrap_or(0.) };
        points[i].front = Some(angle);
    }
}
