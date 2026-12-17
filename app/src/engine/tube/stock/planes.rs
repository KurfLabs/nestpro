//! TL297–298, TU285. Resting lines for the uncut section. A line can
//! bridge the opening even though no cutting path runs across the gap.
use super::super::{dot, norm};
use super::{Section, Shape, V3, add, mul, sub};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Plane {
    pub angle_deg: f64,
    /// Endpoints in the saved direction. The first is on the positive side.
    pub contacts_yz_mm: [[f64; 2]; 2],
    /// In each pair the negative limit comes first.
    pub local_deg: [f64; 2],
    pub global_deg: [f64; 2],
}

fn angle(v: V3) -> f64 {
    v[1].atan2(-v[2]).to_degrees().rem_euclid(360.)
}

fn seat(origin: V3, n: V3, p: V3, q: V3) -> Option<Plane> {
    let tangent = [0., n[2], -n[1]];
    let span = |point| dot(sub(point, origin), tangent);
    let (first, last) = if span(p) <= span(q) { (p, q) } else { (q, p) };
    let h = dot(sub(p, origin), n);
    let (lo, hi) = (span(first), span(last));
    if !(lo < -1e-10 && hi > 1e-10 && h > 0.) {
        return None;
    }
    let local_deg = [hi.atan2(h).to_degrees(), (-lo).atan2(h).to_degrees()];
    let compass = angle(n);
    Some(Plane {
        angle_deg: if compass == 0. || compass == 360. { 0. } else { compass },
        contacts_yz_mm: [first, last].map(|p| [p[1], p[2]]),
        local_deg,
        global_deg: local_deg,
    })
}

// For a sector of circle, only its ends and the radial maximum can
// set the farthest bearing. Snap the latter to the half-degree grid.
fn bend(out: &mut Vec<V3>, origin: V3, c: V3, a: V3, b: V3, r: f64) {
    out.push(add(c, mul(a, r)));
    if r <= 0. {
        return;
    }
    out.push(add(c, mul(b, r)));
    let d = sub(c, origin);
    let phase = dot(d, b).atan2(dot(d, a)).to_degrees();
    if phase > 0. && phase < 90. {
        let (s, v) = ((phase * 2.).round() * 0.5).to_radians().sin_cos();
        out.push(add(c, add(mul(a, r * v), mul(b, r * s))));
    }
}

pub(super) fn calculate(s: &Section, centre: [f64; 2]) -> Vec<Plane> {
    if s.shape == Shape::Round {
        return Vec::new();
    }
    let origin = [0., centre[0], centre[1]];
    let mut lines = Vec::with_capacity(5);
    let mut extremes = Vec::with_capacity(20);
    let faces = s.shape.boundary_faces();
    let outer = s.corner_radius();
    for (i, &f) in faces.iter().enumerate() {
        let n = f.normal();
        let (lo, hi) = s.flat_limits(f, false);
        let at = |u| add(mul(n, s.face_out(f)), mul(f.across(), u));
        lines.extend(seat(origin, n, at(lo), at(hi)));
        if i + 1 < faces.len() || !s.shape.is_open() {
            let other = faces[(i + 1) % faces.len()];
            let m = other.normal();
            let c = sub(s.heel(f, other), mul(add(n, m), outer));
            bend(&mut extremes, origin, c, n, m, outer);
        }
    }
    if s.shape.is_open() {
        let ends = [s.tip(false), s.tip(true)];
        let radii = [s.toe_at(false), s.toe_at(true)];
        let centres = [0, 1].map(|i| {
            let (face, p, cap) = ends[i];
            sub(sub(p, mul(face, s.wall - radii[i])), mul(cap, radii[i]))
        });
        let bridge = ends[0].2 == ends[1].2;
        for (i, (face, p, cap)) in ends.into_iter().enumerate() {
            let r = radii[i];
            extremes.push(p);
            bend(&mut extremes, origin, centres[i], cap, mul(face, -1.), r);
            if !bridge {
                lines.extend(seat(origin, cap, p, sub(p, mul(face, s.wall - r))));
            }
        }
        if bridge {
            lines.extend(seat(origin, ends[0].2, ends[0].1, ends[1].1));
        } else {
            // The common tangent has the same support distance at both toes.
            let d = sub(centres[1], centres[0]);
            let mut n = norm([0., d[2], -d[1]]);
            if dot(n, add(ends[0].2, ends[1].2)) < 0. {
                n = mul(n, -1.);
            }
            let tilt = (radii[0] - radii[1]) / dot(d, d).sqrt();
            n = add(mul(n, (1. - tilt * tilt).max(0.).sqrt()), mul(norm(d), tilt));
            let [p, q] = [0, 1].map(|i| add(centres[i], mul(n, radii[i])));
            lines.extend(seat(origin, n, p, q));
        }
    }
    lines.sort_by(|a, b| a.angle_deg.total_cmp(&b.angle_deg));
    // TU285. A tie in the source can place either side first. Match by
    // normal, never by a generated index. Walk increasing polar angle.
    for i in 0..lines.len() {
        let j = (i + 1) % lines.len();
        let start = lines[i].angle_deg;
        let sweep = (lines[j].angle_deg - start).rem_euclid(360.);
        let mut best = 0.;
        for &p in &extremes {
            let d = sub(p, origin);
            let offset = (angle(d) - start).rem_euclid(360.);
            let distance = dot(d, d);
            if offset + 1e-9 >= lines[i].local_deg[1]
                && offset + lines[j].local_deg[0] <= sweep + 1e-9
                && distance > best
            {
                lines[i].global_deg[1] = offset.max(lines[i].local_deg[1]);
                lines[j].global_deg[0] = (sweep - offset).max(lines[j].local_deg[0]);
                best = distance;
            }
        }
    }
    lines
}
