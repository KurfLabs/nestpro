//! TU214–217. Keep the actual vertices of a developed profile on
//! sharp box tube. Choose the start and closing spans before sampling
//! the straight runs. A seam in the drawing need not split a run.
use super::{CamFace, CamPoint, FLAT, TubePart, distance, face, face_on, finish, move_start, point};
use crate::engine::{tube::profile, tubeprogram::MAX_POINTS};
mod breaks;
const EPS: f64 = 1e-8;

pub(super) fn continuous(a: &CamPoint, b: &CamPoint, c: &CamPoint, turning: bool) -> bool {
    let ab = distance(a.p, b.p);
    let bc = distance(b.p, c.p);
    if ab < EPS || bc < EPS {
        return false;
    }
    let dir = |a: &CamPoint, b: &CamPoint, l: f64| std::array::from_fn(|i| (b.p[i] - a.p[i]) / l);
    let error = distance(dir(a, b, ab), dir(b, c, bc));
    if turning { error < 0.01 } else { error < 1e-7 && error * ab.min(bc) < 1e-6 }
}

/// Keep every actual transition on the section. A split on the same
/// straight (for example, at station zero) can disappear when the start
/// is moved. A thin bend on a turning flank retains all its coordinates.
fn join(faces: &mut Vec<CamFace>) {
    let mut joined = Vec::<CamFace>::with_capacity(faces.len());
    for mut f in faces.drain(..) {
        if let Some(prev) = joined.last_mut() {
            let b = prev.points.last().unwrap();
            if prev.flat == f.flat && distance(b.n, f.points[0].n) < EPS && distance(b.p, f.points[0].p) < EPS {
                if !f.flat && continuous(&prev.points[prev.points.len() - 2], b, &f.points[1], true) {
                    prev.points.extend(f.points.into_iter().skip(1));
                    continue;
                }
                if f.flat && continuous(&prev.points[0], b, &f.points[1], false) {
                    prev.points[1] = f.points.pop().unwrap();
                    continue;
                }
            }
        }
        joined.push(f);
    }
    *faces = joined;
}

/// TU217. Join neighbouring chords of the same smooth run on a flat.
/// This is a grouping only. Keep every drawn vertex and do not fit a
/// replacement circle. The radius may change along a rounded shoulder.
fn bend(a: &CamPoint, b: &CamPoint, c: &CamPoint) -> Option<f64> {
    let scale = distance(a.p, b.p) * distance(b.p, c.p);
    if scale < 1e-12 {
        return None;
    }
    let delta = |p: &CamPoint, q: &CamPoint| [q.p[0] - p.p[0], (q.p[1] - p.p[1]) + (q.p[2] - p.p[2])];
    let [x, y] = delta(a, b);
    let [u, v] = delta(b, c);
    if x * u + y * v < 15_f64.to_radians().cos() * scale {
        return None;
    }
    let sin = (x * v - y * u) / scale;
    (sin.abs() > 1e-6).then(|| distance(a.p, c.p) / (2. * sin))
}

pub(in crate::engine::tubelt8) fn smooth(faces: &mut Vec<CamFace>) {
    let mut joins = vec![false; faces.len()];
    for (i, fs) in faces.windows(3).enumerate() {
        let a = &fs[0].points[0];
        if !fs.iter().all(|f| f.flat && f.points.len() == 2 && distance(f.points[0].n, a.n) < EPS) {
            continue;
        }
        let (b, c, d) = (&fs[0].points[1], &fs[1].points[1], &fs[2].points[1]);
        if let (Some(r), Some(s)) = (bend(a, b, c), bend(b, c, d))
            && (r - s).abs() <= 0.35 * r.abs().max(s.abs())
        {
            joins[i + 1] = true;
            joins[i + 2] = true;
        }
    }
    let mut result = Vec::<CamFace>::with_capacity(faces.len());
    for (f, merge) in faces.drain(..).zip(joins) {
        if merge {
            result.last_mut().unwrap().points.extend(f.points.into_iter().skip(1));
        } else {
            result.push(f);
        }
    }
    *faces = result;
}

/// On a smooth drawn run the straight chords understate travel on the
/// original curve. Estimate the missing length from adjacent chords.
/// Return a distance along the actual polyline for the normal splitter.
fn closing_distance(faces: &[CamFace], mut left: f64) -> f64 {
    let mut travelled = 0.;
    for f in faces.iter().rev() {
        let v = &f.points;
        for i in (1..v.len()).rev() {
            let chord = distance(v[i - 1].p, v[i].p);
            let mut span = chord;
            if f.flat && v.len() >= 4 {
                let j = i.clamp(1, v.len() - 2);
                if let Some(r) = bend(&v[j - 1], &v[j], &v[j + 1]).map(f64::abs) {
                    let sine = chord / (2. * r);
                    if sine > 0. && sine < 0.2 {
                        span = 2. * r * sine.asin();
                    }
                }
                // A measured point very close to a break takes priority
                // over adding a short extra chord to the same curve.
                if (left - span).abs() < 0.0025 {
                    return travelled + chord;
                }
            }
            if left <= span {
                return travelled + chord * left / span;
            }
            left -= span;
            travelled += chord;
        }
    }
    travelled + left
}

fn sample(part: &TubePart, right: bool, f: &mut CamFace, remaining: &mut usize) -> Result<(), String> {
    let too_many = "Too many LT8 points in this end profile. Shorten its returns.";
    let mut points = vec![f.points[0].clone()];
    *remaining = remaining.checked_sub(1).ok_or(too_many)?;
    for pair in f.points.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let mut span = distance(a.p, b.p);
        if !f.flat {
            let turn = ((b.a - a.a + 180.).rem_euclid(360.) - 180.).abs();
            // TL253, TU216. Retain the measured slopes, with an
            // estimated 6.35 degree limit on a single given step.
            if (a.p[0] - b.p[0]).abs() < 1e-6 || turn > super::SHARP_STEP {
                // The count for five degrees follows the same subdivision
                // as a straight of 10/1.2 mm. Apply the tighter limit.
                span = span.max(turn / 5. * (10. / 1.2));
            }
        }
        let stops = super::super::linear::stops(span)?;
        *remaining = remaining.checked_sub(stops.len()).ok_or(too_many)?;
        for t in stops {
            points.push(if t == 1. {
                b.clone()
            } else {
                let q = finish::between(part, right, a, b, t, f.r_mid);
                point(q.p, q.v, a.n, q.wall, f.r_mid)
            });
        }
    }
    f.points = points;
    Ok(())
}

pub(in crate::engine::tubelt8) fn sharp(
    part: &TubePart,
    right: bool,
    path: &profile::EndProfile,
    speed: u8,
) -> Result<Vec<CamFace>, String> {
    let s = &part.section;
    let mut out = Vec::new();
    for pair in path.pivot_spans(s, right).windows(2) {
        let middle = (pair[0][0] + pair[1][0]) * 0.5;
        let m = profile::at(s, middle, middle);
        let curve = distance(m.normal, m.tool) > EPS;
        let radius = if curve { 0. } else { FLAT };
        let at = |[u, d]: [f64; 2]| {
            let q = profile::at(s, u, middle);
            let x = if right { d } else { part.length - d };
            point([x, q.outside[1], q.outside[2]], q.tool, q.normal, distance(q.outside, q.inside), radius)
        };
        let a = at(pair[0]);
        let b = at(pair[1]);
        if distance(a.p, b.p) > 1e-9 {
            out.push(face_on(face::CUT, true, curve.then_some(radius), vec![a, b], speed));
        }
    }
    move_start(part, right, &mut out)?;
    join(&mut out);
    smooth(&mut out);
    let distances = [5., 1.].map(|v| closing_distance(&out, v));
    for depth in distances {
        finish::split(part, right, &mut out, depth);
    }
    if let Some(edge) = part.end_readings[usize::from(right)].as_ref() {
        breaks::apply(&mut out, &edge.breaks()?);
        // TU711. Subdivide the existing chord. Contact matching checks
        // the final positions, the axis and both directions of travel.
        if let Some(f) = out.first_mut()
            && f.flat
            && f.points.len() > 2
            && let [a, b, ..] = &f.points[..]
            && let Some(t) = edge.first_fraction(a.p, b.p, a.n)
        {
            let q = point(super::lerp(a.p, b.p, t), a.v, a.n, a.wall, a.radius);
            f.points.insert(1, q);
        }
    }
    let mut remaining = MAX_POINTS;
    for f in &mut out {
        sample(part, right, f, &mut remaining)?;
    }
    Ok(out)
}
