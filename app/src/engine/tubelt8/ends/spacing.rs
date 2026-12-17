//! TL241–242, TU199–200. Rebuild the product stations after the
//! selected start and finish positions are known. The independent
//! stock trimming pass still uses its own angular and linear limits.
use super::super::circular;
use super::{CamFace, CamPoint, TubePart, distance, point, tube};
use std::f64::consts::FRAC_PI_2;
const EPS: f64 = 1e-8;

/// TU231. Join a redundant seam on a straight side even when the
/// section is mitred. Keep changes in X at a tongue or notch.
pub(in crate::engine::tubelt8) fn join_flats(faces: &mut Vec<CamFace>, radial: bool) {
    let mut joined = Vec::<CamFace>::with_capacity(faces.len());
    for f in faces.drain(..) {
        if f.flat
            && let Some(prev) = joined.last_mut()
            && prev.flat
        {
            let (a, b) = (&prev.points[0], prev.points.last().unwrap());
            let (c, d) = (&f.points[0], f.points.last().unwrap());
            let straight = if radial {
                super::measured::continuous(a, b, d, false)
            } else {
                (a.p[0] - b.p[0]).abs() < EPS && (c.p[0] - d.p[0]).abs() < EPS
            };
            if straight
                && distance(b.p, c.p) < EPS
                && distance(a.v, d.v) < EPS
                && distance(a.n, d.n) < EPS
                && distance(a.p, d.p) > distance(a.p, b.p)
            {
                prev.points.extend(f.points.into_iter().skip(1));
                continue;
            }
        }
        joined.push(f);
    }
    *faces = joined;
}

/// TU203. Keep a run beside each corner, including on either side
/// of a tongue. Divide before locating the final two closing spans.
pub(in crate::engine::tubelt8) fn divide(part: &TubePart, right: bool, faces: &mut Vec<CamFace>) -> Result<(), String> {
    let end = &part.ends[usize::from(right)];
    if end.corner_run_mm.is_none() {
        return Ok(());
    }
    let mut out = Vec::with_capacity(faces.len() + 8);
    for f in faces.drain(..) {
        if f.flat {
            let (a, b) = (&f.points[0], f.points.last().unwrap());
            let fractions = end.corner_divisions(&part.section, a.p, b.p);
            if !fractions.is_empty() {
                let mut prev = a.clone();
                for t in fractions {
                    let q = point(super::lerp(a.p, b.p, t), a.v, a.n, a.wall, a.radius);
                    out.push(super::flat(&prev, &q, f.speed)?);
                    prev = q;
                }
                out.push(super::flat(&prev, b, f.speed)?);
                continue;
            }
        }
        out.push(f);
    }
    *faces = out;
    Ok(())
}

/// Complete constant-depth turn only. A partial turn, tilted tool
/// or pivot with a different radius still needs its original samples.
fn turn(f: &CamFace, r: f64) -> Option<Vec<CamPoint>> {
    if r <= 0. || (f.r_mid - r).abs() > EPS {
        return None;
    }
    let (a, b) = (f.points.first()?, f.points.last()?);
    if a.v[0].abs() > EPS
        || b.v[0].abs() > EPS
        || (a.v[1] * b.v[1] + a.v[2] * b.v[2]).abs() > EPS
        || f.points.iter().any(|q| (a.p[0] - q.p[0]).abs() > EPS || distance(q.v, q.n) > EPS)
    {
        return None;
    }
    let centre = |q: &CamPoint| [q.p[0], q.p[1] - q.v[1] * r, q.p[2] - q.v[2] * r];
    let o = centre(a);
    if distance(o, centre(b)) > EPS {
        return None;
    }
    // Keep five steps per 22.5 degrees, or more if the stock size
    // needs them to respect the chord limit. Leave room for the very
    // small spline deviation near a tangency.
    let sag = tube::TOL / r - 0.00007;
    if sag <= 0. {
        return None;
    }
    let angle = 2. * (1. - sag).clamp(-1., 1.).acos();
    let count = (FRAC_PI_2 / 4. / angle).ceil().max(5.);
    if count > 16_384. {
        return None;
    }
    let n = 4 * count as usize;
    let mut samples = Vec::with_capacity(n + 1);
    samples.push(a.clone());
    for i in 1..n {
        let [c, s] = circular::quarter(FRAC_PI_2 * i as f64 / n as f64);
        let y = a.v[1] * c + b.v[1] * s;
        let z = a.v[2] * c + b.v[2] * s;
        let len = y.hypot(z);
        let v = [0., y / len, z / len];
        samples.push(point([o[0], o[1] + r * y, o[2] + r * z], v, v, a.wall, r));
    }
    samples.push(b.clone());
    super::super::front::quarter(&mut samples);
    Some(samples)
}

pub(in crate::engine::tubelt8) fn sample(part: &TubePart, right: bool, faces: &mut [CamFace]) -> Result<(), String> {
    let r = part.section.corner_radius();
    let tight = tube::pivot::applies(&part.section, &part.ends[usize::from(right)])
        .then(|| (tube::pivot::grid(&part.section), part.section.inside()));
    for f in faces {
        if f.flat {
            let (a, b) = (&f.points[0], f.points.last().unwrap());
            if f.points.iter().all(|q| distance(a.n, q.n) < EPS && distance(a.v, q.v) < EPS) {
                f.points = super::flat(a, b, f.speed)?.points;
            }
        } else if let Some((grid, inside)) = &tight {
            super::tight::sample(&part.section, f, grid, inside)?;
        } else if let Some(points) = super::radial::bend(part, right, f)
            .or_else(|| turn(f, r))
            .or_else(|| super::partial::sample(part, right, f))
        {
            f.points = points;
        }
        if part.ends[usize::from(right)].radial {
            super::radial::refine(part, right, f)?;
        }
    }
    Ok(())
}
