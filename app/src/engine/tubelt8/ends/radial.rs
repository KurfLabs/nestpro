//! TL262, TU233. Estimate angular spacing on a whole sloped box
//! bend. The end plane fixes X. The timing model can only move a
//! station along that curve. It never adjusts a posted coordinate.
use super::{CamFace, CamPoint, TubePart, distance, point, tube};
use std::f64::consts::FRAC_PI_2;

const EPS: f64 = 1e-7;

// Start at the tangent with zero X gradient. At angle u the slopes
// along the outside and inside arcs are k sin(u) and 2 k sin(u).
// Begin with their mean square. The last term is an empirical
// correction for the unequal angular speeds, limited to TU233.
fn weight(k: f64, u: f64) -> f64 {
    let q = (k * u.sin()).powi(2);
    (1. + q * (2.5 + 0.77 * q / (1. + 1.78 * q))).sqrt()
}

fn angles(k: f64) -> Vec<(f64, f64)> {
    const N: usize = 180;
    let step = FRAC_PI_2 / N as f64;
    let mut arc = [0.; N + 1];
    for i in 0..N {
        arc[i + 1] = arc[i] + weight(k, step * (i as f64 + 0.5));
    }
    let invert = |t: f64| {
        let d = t * arc[N];
        let i = arc.partition_point(|&s| s < d).clamp(1, N);
        step * (i as f64 - 1. + (d - arc[i - 1]) / (arc[i] - arc[i - 1]))
    };
    // Resolve the faster portion first. Prefer the coarser of the
    // observed divisions that keeps its first step near 4.5 degrees.
    let (split, first, last) = if invert(1. / 20.).to_degrees() <= 4.55 {
        (0.5, 10, 10)
    } else if invert(1. / 24.).to_degrees() <= 4.55 {
        (0.5, 12, 10)
    } else {
        (0.25, 8, 15)
    };
    (0..first)
        .map(|i| split * i as f64 / first as f64)
        .chain((0..=last).map(|i| split + (1. - split) * i as f64 / last as f64))
        .map(|t| (invert(t), t))
        .collect()
}

pub(super) fn bend(part: &TubePart, right: bool, f: &CamFace) -> Option<Vec<CamPoint>> {
    let end = &part.ends[usize::from(right)];
    let s = &part.section;
    let r = s.corner_radius();
    if !end.radial || r <= 0. || (r - 2. * s.wall).abs() > EPS || (f.r_mid - r).abs() > EPS {
        return None;
    }
    let (mut a, mut b) = (f.points.first()?, f.points.last()?);
    let reverse = if end.top != 0. { a.v[1].abs() < 0.5 } else { a.v[2].abs() < 0.5 };
    if reverse {
        std::mem::swap(&mut a, &mut b);
    }
    let k = (a.p[0] - b.p[0]).abs() / r;
    if k > 1. + EPS || (a.v[1] * b.v[1] + a.v[2] * b.v[2]).abs() > EPS {
        return None;
    }
    let centre = |q: &CamPoint| [0., q.p[1] - q.v[1] * r, q.p[2] - q.v[2] * r];
    let c = centre(a);
    if f.points.iter().any(|q| q.v[0].abs() > EPS || distance(q.n, q.v) > EPS || distance(centre(q), c) > EPS) {
        return None;
    }
    let guide = angles(k);
    let max_step = guide.windows(2).map(|q| q[1].0 - q[0].0).fold(0., f64::max);
    if max_step.to_degrees() > 6. || r * k.hypot(1.) * (1. - (max_step / 2.).cos()) > tube::TOL {
        return None;
    }
    let mut out = Vec::with_capacity(guide.len());
    out.push(a.clone());
    for (theta, _) in &guide[1..guide.len() - 1] {
        let (sin, cos) = theta.sin_cos();
        let v = [0., a.v[1] * cos + b.v[1] * sin, a.v[2] * cos + b.v[2] * sin];
        let y = c[1] + v[1] * r;
        let z = c[2] + v[2] * r;
        let (depth, tool, wall) = end.radial_cut(s, [y, z]);
        let x = if right { depth } else { part.length - depth };
        out.push(point([x, y, z], tool, v, wall, r));
    }
    out.push(b.clone());
    super::super::front::ellipse(&mut out, k, guide.iter().map(|x| x.1), weight);
    if reverse {
        out.reverse();
        for q in &mut out {
            q.front = q.front.map(|a| -a);
        }
    }
    Some(out)
}
// TL261, TL264, TU232, TU234. Some sloping sharp flanks are close
// to two runs with five equal intervals each. An exit through one
// of these runs gets its own intervals on either side of the split.
// The switch between this and TL226 is an estimate.
fn flank(part: &TubePart, right: bool, f: &CamFace) -> Option<Vec<CamPoint>> {
    let pivot = 1.5 * part.section.wall;
    let (a, b) = (f.points.first()?, f.points.last()?);
    if part.section.corner_radius() != 0.
        || pivot <= 0.
        || distance(a.n, b.n) > EPS
        || f.points.iter().any(|q| distance(q.n, a.n) > EPS)
    {
        return None;
    }
    let span = (b.p[1] - a.p[1]).hypot(b.p[2] - a.p[2]);
    if span < EPS || !(0.25..=1.25).contains(&((b.p[0] - a.p[0]).abs() / span)) {
        return None;
    }
    // Distance from the tangency in units of pivot reach.
    let x = |q: &CamPoint| q.ang_yz.to_radians().tan().abs();
    let (s, e) = (x(a), x(b));
    if (e - s).abs() < 1e-12 || (pivot * (e - s).abs() - span).abs() > EPS || s.max(e) > 1. + EPS {
        return None;
    }
    let mut points = vec![a.clone()];
    let mut from = s;
    let middle = (s.min(e) < 0.5 - EPS && s.max(e) > 0.5 + EPS).then_some(0.5);
    for to in middle.into_iter().chain([e]) {
        let count = ((to - from).abs() * 10.).round().max(1.) as usize;
        for i in 1..=count {
            if to == e && i == count {
                points.push(b.clone());
            } else {
                let t = (from + (to - from) * i as f64 / count as f64 - s) / (e - s);
                let at = super::finish::between(part, right, a, b, t, 0.);
                points.push(point(at.p, at.v, a.n, at.wall, 0.));
            }
        }
        from = to;
    }
    Some(points)
}

/// TU234. A steep mitre stretches a circular stock bend into a spatial
/// curve. Check distance, chord and the relevant angular limit.
/// A closing boundary stays fixed, even where that costs another point.
pub(super) fn refine(part: &TubePart, right: bool, f: &mut CamFace) -> Result<(), String> {
    if f.flat || f.points.len() < 2 {
        return Ok(());
    }
    if let Some(samples) = flank(part, right, f) {
        f.points = samples;
    }
    let mut points = Vec::with_capacity(f.points.len());
    points.push(f.points[0].clone());
    for pair in f.points.windows(2) {
        subdivide(part, right, &pair[0], &pair[1], &mut points, 0)?;
    }
    f.points = points;
    Ok(())
}

fn subdivide(
    part: &TubePart,
    right: bool,
    a: &CamPoint,
    b: &CamPoint,
    out: &mut Vec<CamPoint>,
    level: u8,
) -> Result<(), String> {
    if level > 20 || out.len() >= crate::engine::tubeprogram::MAX_POINTS {
        return Err("This mitre needs too many corner points. Check the stock dimensions and end angle.".into());
    }
    let turn = ((a.a - b.a + 180.).rem_euclid(360.) - 180.).abs();
    let r = part.section.corner_radius();
    // At a fixed slope, the midpoint of the arc projects to its
    // largest departure from the line of the chord.
    let mid = super::finish::between(part, right, a, b, 0.5, r);
    let limit = if r == 0. { super::SHARP_STEP } else { 6. };
    if turn > limit + EPS || distance(a.p, b.p) > 10. + EPS || distance(mid.p, super::lerp(a.p, b.p, 0.5)) > tube::TOL {
        subdivide(part, right, a, &mid, out, level + 1)?;
        subdivide(part, right, &mid, b, out, level + 1)?;
    } else {
        out.push(b.clone());
    }
    Ok(())
}
