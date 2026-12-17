//! TL413–415, TU626–629. Divide a square product end independently
//! of the stock trim. Angles below are tool bearings. Distances advance
//! in the cutting direction from the selected entry.
use super::super::{circular, front};
use super::{CamFace, CamPoint, TubePart, face, face_on, point, tube};
use std::f64::consts::{FRAC_PI_2, TAU};

const KNOT: f64 = TAU / 16.;
const EPS: f64 = 1e-11;

fn contact(x: f64, radius: f64, wall: f64, angle: f64, sign: f64) -> CamPoint {
    let ([c, s], [dc, ds]) = circular::frame(angle);
    let fraction = s.hypot(c);
    let axis = [0., s / fraction, c / fraction];
    let mut p = point([x, radius * s, radius * c], axis, axis, wall * fraction, radius);
    p.front = front::signed(axis, [0., sign * ds, sign * dc]).map(tube::precision::metric);
    p
}

pub(in crate::engine::tubelt8) fn square(part: &TubePart, right: bool, speed: u8) -> Result<Vec<CamFace>, String> {
    let r = part.section.corner_radius();
    let i = usize::from(right);
    let sign = if right { -1. } else { 1. };
    let x = if right { 0. } else { part.length };
    let mut start = -part.ends[i].start_at_mm.unwrap_or(0.) / r;
    if !r.is_finite() || r * TAU <= 5. + 1e-7 || !start.is_finite() || start.abs() > TAU + EPS {
        return Err(
            "Check the diameter and start position. The round end needs more than 5 mm around the outside.".into()
        );
    }
    let mut splits = vec![0., TAU];
    let measured = part.end_readings[i].is_some();
    if let Some(edge) = part.end_readings[i].as_deref() {
        // Invert the small angular error of the unit cubic. Keep an
        // exactly reproducible drawing entry on the same decimal grid.
        let phase = |a: f64| {
            let [c, s] = circular::unit(a);
            a + (a.sin() * c - a.cos() * s).atan2(a.cos() * c + a.sin() * s)
        };
        let mut stations = edge.round_stations().map(phase);
        let entry = stations.next().ok_or("Clear the missing round end readings or import the part again.")?;
        let radial = |a: f64| circular::unit(a).map(|v| tube::precision::metric(r * v));
        if radial(entry) != radial(start) {
            start = entry;
        }
        splits.extend(stations.map(|a| ((a - start) * sign).rem_euclid(TAU)));
    } else {
        splits.extend([TAU - 5. / r, TAU - 1. / r]);
    }
    for side in [-FRAC_PI_2, FRAC_PI_2] {
        splits.push(((side - start) * sign).rem_euclid(TAU));
    }
    splits.sort_by(f64::total_cmp);
    let margin = if measured { EPS } else { EPS.max(1e-7 / r) };
    splits.dedup_by(|a, b| (*a - *b).abs() < margin);
    if let Some(last) = splits.last_mut() {
        *last = TAU;
    }

    // Full 22.5 degree spans take five steps on the observed sizes.
    // Also respect the chord and maximum travel for larger sections.
    let step =
        5.4_f64.to_radians().min(10. / r).min(2. * (1. - (tube::TOL - 1e-6 - 4e-9 * r) / r).clamp(-1., 1.).acos());
    if !step.is_finite() || step <= 0. || TAU / step > 65500. {
        return Err("Too many points on the round end. Check the tube diameter.".into());
    }
    let sample = |t: f64| contact(x, r, part.section.wall, if t == TAU { start } else { start + sign * t }, sign);
    let mut faces = Vec::new();
    for pair in splits.windows(2) {
        let mut a = pair[0];
        let end = pair[1];
        let mut points = vec![sample(a)];
        // A separately measured closing point can lie very close to
        // an axis. Preserve that real interval when it is resolvable.
        let first = (a + sign * start) / KNOT;
        let mut k = first.floor() as i32 + 1;
        loop {
            let mut b = k as f64 * KNOT - sign * start;
            k += 1;
            if b >= end - margin {
                b = end;
            } else if b <= a + margin {
                continue;
            }
            let count = (((b - a) / step - 1e-10).ceil() as usize).max(1);
            for j in 1..=count {
                let t = if j == count { b } else { a + (b - a) * (j as f64 / count as f64) };
                points.push(sample(t));
            }
            if b == end {
                break;
            }
            a = b;
        }
        faces.push(face_on(face::CUT, true, Some(r), points, speed));
    }
    Ok(faces)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{
        tube::{EndCut, Section, Shape, readings::Edge},
        tubecam::CamContour,
    };
    use std::f64::consts::PI;

    fn part(radius: f64, at: f64) -> TubePart {
        let section = Section::new(Shape::Round, radius * 2., None, 1.5, None).unwrap();
        let mut p = TubePart::new("Demo", 1, "Demo", section, 240., 1).unwrap();
        let e = EndCut { start_at_mm: Some(radius * at), ..Default::default() };
        p.set_ends([e.clone(), e]).unwrap_or_else(|msg| panic!("{radius} {at} {msg}"));
        p
    }

    #[test]
    fn product_stations_use_the_outside_and_respect_both_limits() {
        for r in [3., 8., 12., 22., 25.4, 32., 100., 1000.] {
            for at in [0., PI, 0.35, FRAC_PI_2, FRAC_PI_2 + 1e-10, TAU - 0.14, FRAC_PI_2 + 5. / r] {
                let p = part(r, at);
                for right in [false, true] {
                    let faces = square(&p, right, 3).unwrap();
                    let first = &faces[0].points[0];
                    assert_eq!(first.p, faces.last().unwrap().points.last().unwrap().p);
                    assert!((first.p[1] + at.sin() * r).abs() < 5e-6);
                    let mut turn = 0.;
                    let mut prev = first;
                    let mut stops = Vec::new();
                    for face in &faces {
                        assert!(face.sensor && !face.flat && face.kind == face::CUT && face.speed == 3);
                        assert_eq!(prev.p, face.points[0].p);
                        assert!(face.points.len() >= 2);
                        for q in &face.points[1..] {
                            let mut delta = (q.a - prev.a + 180.).rem_euclid(360.) - 180.;
                            if right {
                                delta = -delta;
                            }
                            assert!(delta > 0. && delta <= 5.400001, "{r} {at} {right} {delta}");
                            let middle = (q.p[1] + prev.p[1]).hypot(q.p[2] + prev.p[2]) * 0.5;
                            assert!(r - middle <= tube::TOL);
                            assert!(super::super::distance(prev.p, q.p) <= 10.);
                            assert_eq!(q.p[0], if right { 0. } else { p.length });
                            assert_eq!(q.n, q.v);
                            assert!(q.front.unwrap().abs() < 0.00003);
                            assert!((q.wall - p.section.wall).abs() < 1e-8);
                            prev = q;
                            turn += delta.to_radians();
                        }
                        stops.push((TAU - turn) * r);
                    }
                    assert!((turn - TAU).abs() < 1e-10);
                    for mm in [1., 5.] {
                        assert!(stops.iter().any(|d| (*d - mm).abs() < 2e-7));
                    }
                }
            }
        }
    }

    #[test]
    fn only_the_entry_and_validated_closing_stations_survive() {
        let mut p = part(15., PI + 7e-10);
        let mut edge = CamContour { faces: square(&p, true, 2).unwrap(), ..Default::default() };
        assert_eq!(edge.faces.len(), 5);
        assert_eq!(edge.faces[0].points.len(), 21);
        assert_eq!(edge.faces[1].points.len(), 41);
        assert_eq!(edge.faces[0].points[1].front, Some(0.0000190446));
        let read =
            |p: &TubePart, edge: &CamContour| Edge::recover(&p.section, p.length, true, &p.ends[1], edge).unwrap();
        p.end_readings[1] = read(&p, &edge);
        assert_eq!(p.end_reading_counts(), [0, 3]);
        let same: TubePart = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        same.check_end_readings().unwrap();
        let fitted = square(&same, true, 2).unwrap();
        assert_eq!(fitted[4].points.len(), edge.faces[4].points.len() + 1);
        assert!(super::super::distance(fitted[4].points.last().unwrap().p, fitted[0].points[0].p) < EPS);
        assert!(Edge::recover(&p.section, p.length, false, &p.ends[0], &edge).unwrap().is_none());
        let mut changed = same.clone();
        changed.section.wall += 0.001;
        assert!(changed.check_end_readings().is_err());
        let mut changed = same.clone();
        changed.ends[1].start_at_mm = None;
        assert!(changed.check_end_readings().is_err());
        let mut changed = same;
        changed.length += 0.01;
        assert!(changed.check_end_readings().is_err());
        assert_eq!(changed.clear_end_readings(&[true]), 3);
        changed.check_end_readings().unwrap();
        let wrong = contact(0., 15., 1.5, PI + 5.006 / 15., -1.);
        *edge.faces[2].points.last_mut().unwrap() = wrong.clone();
        edge.faces[3].points[0] = wrong;
        assert!(read(&p, &edge).is_none());
        edge.faces[2].points[1].n = [1., 0., 0.];
        assert!(read(&p, &edge).is_none());
    }
}
