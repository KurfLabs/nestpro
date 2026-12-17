//! TL225, TU151–154. The finishing spans of a part end belong to the
//! final path. They can cross onto the turn at a corner. The stock
//! trim has its own, fixed seam and never comes through here.
use super::{CamFace, CamPoint, TubePart, distance, surface, tube};

const EPS: f64 = 1e-7;

/// Remove the two artificial divisions at the old trim seam before
/// applying a slope, steps or a different start. Keep every sample.
pub(in crate::engine::tubelt8) fn ungroup(faces: &mut Vec<CamFace>, round: bool) {
    for _ in 0..2 {
        let n = faces.len();
        if n < 2 || !(round || (faces[n - 2].flat && faces[n - 1].flat)) {
            break;
        }
        let b = faces.pop().unwrap();
        let a = faces.last_mut().unwrap();
        a.points.extend(b.points.into_iter().skip(1));
    }
}

/// Signed distance around the wall, with continuous travel through
/// station zero. Axial returns have zero change in this coordinate.
fn stations(s: &tube::Section, a: &CamPoint, b: &CamPoint) -> (f64, f64) {
    let station = |p: &CamPoint| tube::profile::station(s, [p.p[1], p.p[2]]);
    let u = station(a);
    let lap = s.perimeter();
    (u, (station(b) - u + lap / 2.).rem_euclid(lap) - lap / 2.)
}

fn length(s: &tube::Section, a: &CamPoint, b: &CamPoint) -> f64 {
    let (_, du) = stations(s, a, b);
    du.hypot(b.p[0] - a.p[0])
}

pub(super) fn between(part: &TubePart, right: bool, a: &CamPoint, b: &CamPoint, fraction: f64, radius: f64) -> CamPoint {
    let s = &part.section;
    let (u, du) = stations(s, a, b);
    let station = (u + fraction * du).rem_euclid(s.perimeter());
    let cut = tube::start::Start { segment: 0, station, fraction };
    let q = cut.contact(part, right, part.length - a.p[0], part.length - b.p[0]);
    let mut at = surface(part, &q, radius);
    let end = &part.ends[usize::from(right)];
    if end.profile.is_some() || end.radial {
        let v = tube::profile::at(s, station, station);
        at.wall = distance(v.outside, v.inside);
    }
    at
}

/// Count backwards over the actual metal only. Split at an existing
/// vertex once, or insert the contact on the surface if it lies inside
/// a sampled segment. The new faces inherit the existing speed and row.
pub(super) fn split(part: &TubePart, right: bool, faces: &mut Vec<CamFace>, mut left: f64) {
    for i in (0..faces.len()).rev() {
        let f = &mut faces[i];
        for j in (1..f.points.len()).rev() {
            let (a, b) = (&f.points[j - 1], &f.points[j]);
            let span = length(&part.section, a, b);
            if left > span + EPS {
                left -= span;
                continue;
            }
            let index = if left <= EPS {
                j
            } else if left >= span - EPS {
                j - 1
            } else {
                let at = between(part, right, a, b, 1. - left / span, f.r_mid);
                f.points.insert(j, at);
                j
            };
            if index > 0 && index + 1 < f.points.len() {
                let tail = f.points.split_off(index);
                f.points.push(tail[0].clone());
                let mut next = f.clone();
                next.points = tail;
                faces.insert(i + 1, next);
            }
            return;
        }
    }
}
pub(in crate::engine::tubelt8) fn apply(part: &TubePart, right: bool, faces: &mut Vec<CamFace>) {
    for left in [5., 1.] {
        split(part, right, faces, left);
    }
}

/// TU155–156. The trim can describe both 45 degree turns as one
/// face. A measured end already has a boundary at the sharp edge.
pub(in crate::engine::tubelt8) fn turns(part: &TubePart, right: bool, faces: &mut Vec<CamFace>) {
    let section = &part.section;
    if !matches!(section.shape, tube::Shape::Square | tube::Shape::Rectangular) || section.corner_radius() != 0. {
        return;
    }
    let pivot = 1.5 * section.wall;
    let radial = part.ends[usize::from(right)].radial;
    let mut out = Vec::with_capacity(faces.len() + 4);
    for mut f in faces.drain(..) {
        let Some((a, b)) = f.points.first().zip(f.points.last()) else {
            out.push(f);
            continue;
        };
        let (u, du) = stations(section, a, b);
        let halves = if distance(a.n, b.n) < EPS { 1 } else { 2 };
        let angle = ((a.a - b.a + 180.).rem_euclid(360.) - 180.).abs();
        let n = halves as f64;
        if (du.abs() - pivot * n).abs() > EPS
            || (angle - 45. * n).abs() > EPS
            || f.points.iter().any(|q| (!radial && (q.p[0] - a.p[0]).abs() > EPS) || q.v[0].abs() > EPS)
        {
            out.push(f);
            continue;
        }
        let runs: Vec<_> = (0..halves)
            .map(|i| {
                let toward = (u + du * (i as f64 + 0.5) / n).rem_euclid(section.perimeter());
                let normal = tube::profile::at(section, toward, toward).normal;
                tube::profile::sharp_fractions()
                    .map(|v| {
                        let t = (i as f64 + v) / n;
                        let q = between(part, right, a, b, t, 0.);
                        super::point(q.p, q.v, normal, q.wall, 0.)
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        for points in runs {
            f.points = points;
            out.push(f.clone());
        }
    }
    *faces = out;
}
