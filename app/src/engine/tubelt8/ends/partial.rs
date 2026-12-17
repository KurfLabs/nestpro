//! TL429–431, TU684–688. A constant-depth product turn that is
//! shortened by the selected entry or the two closing spans.
use super::super::{circular, front};
use super::{CamFace, CamPoint, TubePart, distance, point, tube};
use std::f64::consts::FRAC_PI_2;
const EPS: f64 = 1e-8;
const STEP: f64 = FRAC_PI_2 / 4.;

/// TU684. Convert from the physical bearing at a split to the
/// parameter of the two-degree spline between the two flats.
fn parameter(angle: f64) -> f64 {
    let mut t = angle;
    for _ in 0..5 {
        let [z, y] = circular::quarter(t);
        t = (t + angle - y.atan2(z)).clamp(0., FRAC_PI_2);
    }
    t
}

/// TU685. Always keep an intermediate 22.5-degree boundary.
/// Divide each remaining interval on its own, in travel order.
fn angles(a: f64, b: f64, r: f64) -> Option<Vec<f64>> {
    if !(r > 0. && r.is_finite()) || ![a, b].iter().all(|v| (0. ..=FRAC_PI_2).contains(v)) {
        return None;
    }
    let sag = tube::TOL / r - 0.00007;
    if sag <= 0. || (a - b).abs() < 1e-12 {
        return None;
    }
    let max = (2. * (1. - sag).clamp(-1., 1.).acos()).min(5_f64.to_radians());
    let mut out = vec![a];
    let mut from = a;
    let boundaries = (1..4).map(|i| if a < b { STEP * i as f64 } else { STEP * (4 - i) as f64 });
    let between = |&edge: &f64| edge > a.min(b) + 1e-10 && edge < a.max(b) - 1e-10;
    for to in boundaries.filter(between).chain(std::iter::once(b)) {
        let n = ((to - from).abs() / max - 1e-10).ceil().max(1.);
        if !n.is_finite() || n > 16_384. {
            return None;
        }
        for j in 1..n as usize {
            out.push(from + (to - from) * j as f64 / n);
        }
        out.push(to);
        from = to;
    }
    Some(out)
}

pub(super) fn sample(part: &TubePart, right: bool, f: &CamFace) -> Option<Vec<CamPoint>> {
    let s = &part.section;
    let r = s.corner_radius();
    let end = &part.ends[usize::from(right)];
    if r < 1.5 * s.wall || f.flat || (f.r_mid - r).abs() > EPS || end.radial || !end.stepped() {
        return None;
    }
    let (a, b) = (f.points.first()?, f.points.last()?);
    let sy = (a.v[1] + b.v[1]).signum();
    let sz = (a.v[2] + b.v[2]).signum();
    let cy = sy * (s.width * 0.5 - r);
    let cz = sz * (s.height * 0.5 - r);
    // TU686. Both ends and all intervening points must be on the
    // very same rounded corner, with the tool normal to its surface.
    if f.points.iter().any(|q| {
        !q.p.iter().chain(&q.n).chain(&q.v).all(|v| v.is_finite())
            || q.v[0].abs() > EPS
            || distance(q.v, q.n) > EPS
            || q.v[1] * sy < -EPS
            || q.v[2] * sz < -EPS
            || distance(q.p, [a.p[0], cy + r * q.v[1], cz + r * q.v[2]]) > EPS
    }) {
        return None;
    }
    let angle = |q: &CamPoint| {
        let radial = part.end_readings[usize::from(right)]
            .as_ref()
            .and_then(|edge| edge.corner_normal(s, q.p, q.v))
            .unwrap_or(q.v);
        parameter(radial[1].abs().atan2(radial[2].abs()))
    };
    let (lo, hi) = (angle(a), angle(b));
    let stations = angles(lo, hi, r)?;
    let mut points = Vec::with_capacity(stations.len());
    for &u in &stations {
        let [z, y] = circular::quarter(u);
        let k = y.hypot(z);
        let n = [0., sy * y / k, sz * z / k];
        points.push(point([a.p[0], cy + r * sy * y, cz + r * sz * z], n, n, s.wall * k, r));
    }
    let times = stations.iter().map(|&u| if lo < hi { u / FRAC_PI_2 } else { 1. - u / FRAC_PI_2 });
    front::ellipse(&mut points, 0., times, |_, _| 1.);
    Some(points)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{
        tube::{EndCut, EndStep, Face, Section, Shape, StepKind, readings::Edge},
        tubecam::{CamContour, face},
        tubelt8::paths,
    };

    fn part(right: bool, start: f64) -> TubePart {
        let s = Section::new(Shape::Square, 60., Some(60.), 3., Some(8.)).unwrap();
        let mut p = TubePart::new("DEMO", 1, "Steel", s, 320., 1).unwrap();
        let mut e = EndCut::default();
        e.set_step(
            &p.section,
            0,
            Some(EndStep { kind: StepKind::Tongue, face: Face::Top, across: 0., width: 12., depth: 5. }),
        )
        .unwrap();
        e.start_at_mm = Some(start);
        p.set_end(right, e).unwrap();
        p
    }
    fn end(p: &TubePart, side: bool) -> CamContour {
        let mut c = paths::make(p, false, &crate::engine::tubelt8::tests::profile(), "FE", &mut 250000)
            .unwrap()
            .0
            .contours
            .remove(usize::from(side));
        c.faces.retain(|f| f.kind == face::CUT);
        c
    }
    #[test]
    fn a_shortened_quarter_retains_its_boundaries_in_both_directions() {
        let r = 8.;
        for (start, stop, n) in
            [(1.5, 90., 21), (68., 0., 17), (90., 74.2, 5), (73.5, 67.8, 3), (0., 81.7, 19), (81.7, 90., 3)]
        {
            for (a, b) in [(start, stop), (stop, start)] {
                let (a, b) = (f64::to_radians(a), f64::to_radians(b));
                let v = angles(a, b, r).unwrap();
                assert_eq!(v.len(), n);
                assert_eq!(v[0], a);
                assert_eq!(v[n - 1], b);
                for w in v.windows(2) {
                    assert!((w[1] - w[0]) * (b - a) > 0.);
                    assert!((w[1] - w[0]).abs().to_degrees() <= 5.000001);
                }
            }
        }
        for v in [0.0, 1e-11, -1e-11] {
            assert_eq!(angles(STEP + v, 2. * STEP - v, r).unwrap().len(), 6);
        }
        assert!(angles(0., 0., r).is_none());
        assert!(angles(0., 0.5, f64::NAN).is_none());
        assert!(angles(0., FRAC_PI_2, 1e5).is_none());
    }
    #[test]
    fn a_tongue_end_on_a_bend_recovers_only_compatible_stations() {
        for right in [true, false] {
            let i = usize::from(right);
            let mut p = part(right, 24.5);
            let mut cam = end(&p, right);
            let read =
                |p: &TubePart, c: &CamContour| Edge::recover(&p.section, p.length, right, &p.ends[i], c).unwrap();
            let n = cam.faces.len();
            assert!(!cam.faces[n - 1].flat && !cam.faces[n - 2].flat);
            let a = cam.faces[n - 1].points[0].clone();
            let [x, y, z] = a.p;
            let u = (-y - 22.).atan2(z - 22.) + 0.0013 / 8.;
            let set = |c: &mut CamContour, t: f64| {
                let (sin, cos) = t.sin_cos();
                let v = [0., -sin, cos];
                let q = point([x, -22. - 8. * sin, 22. + 8. * cos], v, v, 3., 8.);
                c.faces[n - 1].points[0] = q.clone();
                *c.faces[n - 2].points.last_mut().unwrap() = q;
            };
            set(&mut cam, u);
            p.end_readings[i] = read(&p, &cam);
            assert_eq!(p.end_reading_counts()[i], if right { 1 } else { 2 });
            let restored: TubePart = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
            let cut = end(&restored, right);
            let q = &cut.faces[n - 1].points[0];
            assert!(distance(q.p, a.p) > 0.0012);
            assert!((q.v[2].atan2(-q.v[1]) - (FRAC_PI_2 - u)).abs() < 1e-8);
            assert_eq!(q.p, cut.faces[n - 2].points.last().unwrap().p);
            assert!(q.front.is_some());
            let mut bad = cam.clone();
            bad.faces[n - 1].points[0].p[0] += 0.01;
            assert!(read(&p, &bad).is_none());
            let mut bad = cam.clone();
            bad.faces[n - 1].points[0].v[0] = f64::NAN;
            assert!(read(&p, &bad).is_none());
            let mut bad = cam.clone();
            bad.faces[n - 1].points.last_mut().unwrap().p[0] += 0.01;
            assert!(read(&p, &bad).is_none());
            let mut bad = cam.clone();
            bad.joints[0] = 1;
            assert!(read(&p, &bad).is_none());
            let mut bad = cam.clone();
            set(&mut bad, u + 0.002);
            if right {
                assert!(read(&p, &bad).is_none());
            }
            p.clear_end_readings(&[right]);
            assert_eq!(end(&p, right).faces[n - 1].points[0].p, a.p);
        }
    }
}
