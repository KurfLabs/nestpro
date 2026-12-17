//! TL464–465. Find the two ends of a straight stroke on the unrolled
//! tube before estimating its front. A face boundary, even the start
//! of the closed mark, may lie partway along that stroke.

use super::super::paths::distance;
use super::{Guide, V3, bearing, parameter, signed};
use crate::engine::tubecam::{CamFace, CamPoint};
use std::ops::Range;

// TU791. A pronounced turn at a join starts a new stroke. The fine
// changes in bearing on a smooth edge do not.
fn corner(left: &[CamPoint], right: &[CamPoint]) -> bool {
    let end = left.len() - 1;
    let a = left[end - 1].p;
    let b = left[end].p;
    let c = right[1].p;
    let dot = (0..3).map(|i| (b[i] - a[i]) * (c[i] - b[i])).sum::<f64>();
    dot < 10_f64.to_radians().cos() * distance(a, b) * distance(b, c)
}

fn stroke(faces: &[CamFace], range: Range<usize>) -> impl Iterator<Item = &CamPoint> {
    range.flat_map(move |i| faces[i % faces.len()].points.iter())
}

// TU793. Restrict the unequal steps to narrow rectangular marks with
// just two contacts on each of the two cross strokes.
fn narrow_rectangle(faces: &[CamFace], corners: &[usize]) -> bool {
    if corners.len() != 5 {
        return false;
    }
    let mut axial = [false; 4];
    for (i, ends) in corners.windows(2).enumerate() {
        let a = faces[ends[0] % faces.len()].points[0].p;
        let b = faces[ends[1] % faces.len()].points[0].p;
        let span = bearing(a, b).abs().to_degrees();
        axial[i] = span < 1e-7;
        if axial[i] {
            if (a[0] - b[0]).abs() < 1e-7
                || !stroke(faces, ends[0]..ends[1])
                    .all(|q| bearing(a, q.p).abs() < 1e-9 && (q.p[0] - a[0]) * (q.p[0] - b[0]) <= 0.)
            {
                return false;
            }
        } else if ends[1] - ends[0] != 1
            || faces[ends[0] % faces.len()].points.len() != 2
            || (a[0] - b[0]).abs() > 1e-7
            || !(2. + 1e-8..4.).contains(&span)
        {
            return false;
        }
    }
    axial == [true, false, true, false] || axial == [false, true, false, true]
}

fn tangent_guide(a: V3, b: V3, r: f64, sweep: f64, steps: usize, rectangle: bool) -> Option<Guide> {
    let mut xyz = Vec::with_capacity(steps + 1);
    let mut at = Vec::with_capacity(steps + 1);
    let mut along = 0.;
    for k in 0..=steps {
        let t = k as f64 / steps as f64;
        let delta = if rectangle && k == 1 { sweep - sweep.signum() * 2_f64.to_radians() } else { sweep * t };
        let (s, c) = (a[2].atan2(a[1]) + delta).sin_cos();
        let p = [a[0] + t * (b[0] - a[0]), r * c, r * s];
        if let Some(&previous) = xyz.last() {
            along += distance(previous, p);
        }
        at.push(along);
        xyz.push(p);
    }
    Guide::fit(at, xyz)
}

// TU792. Recover the parameter from the bearing, independently of
// the drawn height. Check the height and axial coordinate afterwards.
fn angles(faces: &[CamFace], span: Range<usize>, r: f64, rectangle: bool) -> Option<Vec<f64>> {
    let a = faces[span.start % faces.len()].points[0].p;
    let b = faces[span.end % faces.len()].points[0].p;
    let sweep = bearing(a, b);
    if !(1e-8..=24_f64.to_radians()).contains(&sweep.abs())
        || [a, b].iter().any(|p| (p[1].hypot(p[2]) - r).abs() > 1e-7)
    {
        return None;
    }
    let intervals = |turn: f64| (turn.to_degrees() / 2. - 1e-10).ceil() as usize;
    let steps = intervals(sweep.abs());
    let fit = |steps: usize| -> Option<Vec<f64>> {
        let guide = if steps > 1 { Some(tangent_guide(a, b, r, sweep, steps, rectangle)?) } else { None };
        let chord: V3 = std::array::from_fn(|k| b[k] - a[k]);
        let mut previous = -1.;
        let mut result = Vec::new();
        for q in stroke(faces, span.clone()) {
            let mut t = bearing(a, q.p) / sweep;
            if !(-1e-9..=1. + 1e-9).contains(&t) || t < previous {
                return None;
            }
            previous = t;
            let tangent = if let Some(g) = &guide {
                t = parameter(g, a, sweep, t);
                if distance(q.p, g.sample(t)) > 1.1e-6 {
                    return None;
                }
                g.tangent(t)
            } else {
                let u = std::array::from_fn::<_, 3, _>(|k| q.p[k] - a[k]);
                let dot = |x: V3| (0..3).map(|k| x[k] * chord[k]).sum::<f64>();
                let h = dot(u) / dot(chord);
                if distance(q.p, std::array::from_fn(|k| a[k] + h * chord[k])) > 1.1e-6 {
                    return None;
                }
                chord
            };
            result.push(signed(q.v, tangent)?);
        }
        Some(result)
    };
    if let Some(values) = fit(steps) {
        return Some(values);
    }
    // TL492–493, TU884–885. On a diagonal the tangent turns by
    // less than the bearing around the stock. Demand a distinct
    // interior reading before accepting this second guide.
    let dx = (b[0] - a[0]).abs();
    let arc = sweep.abs() * r;
    let turns = intervals(sweep.abs() * arc / arc.hypot(dx));
    if rectangle || dx <= 1e-8 || turns < 2 || turns >= steps {
        return None;
    }
    let inside = stroke(faces, span.clone()).any(|q| {
        let t = bearing(a, q.p) / sweep;
        t > 1e-7 && t < 1. - 1e-7
    });
    if !inside {
        return None;
    }
    fit(turns)
}

pub(in crate::engine::tubelt8) fn wrapped_mark(faces: &mut [CamFace], r: f64) {
    let n = faces.len();
    if n < 2 || faces.iter().any(|face| face.points.len() < 2) {
        return;
    }
    let mut corners = Vec::new();
    for i in 0..n {
        let left = &faces[(i + n - 1) % n].points;
        let right = &faces[i].points;
        if distance(left.last().unwrap().p, right[0].p) > 1e-9 {
            return;
        }
        if corner(left, right) {
            corners.push(i);
        }
    }
    if corners.len() < 2 {
        return;
    }
    corners.push(corners[0] + n);
    let rectangle = narrow_rectangle(faces, &corners);
    for pair in corners.windows(2) {
        let span = pair[0]..pair[1];
        if let Some(values) = angles(faces, span.clone(), r, rectangle) {
            let mut values = values.into_iter();
            for i in span {
                for q in &mut faces[i % n].points {
                    q.front = values.next();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: f64 = 30.;

    fn at(x: f64, deg: f64) -> CamPoint {
        let (s, c) = deg.to_radians().sin_cos();
        let n = [0., c, s];
        super::super::super::paths::point([x, R * c, R * s], n, n, 2., R)
    }
    fn side(a: CamPoint, b: CamPoint) -> CamFace {
        CamFace { points: vec![a, b], ..Default::default() }
    }
    fn box_mark(span: f64) -> Vec<CamFace> {
        vec![
            side(at(20., 179.), at(90., 179.)),
            side(at(90., 179.), at(90., 179. + span)),
            side(at(90., 179. + span), at(20., 179. + span)),
            side(at(20., 179. + span), at(20., 179.)),
        ]
    }

    #[test]
    fn a_diagonal_with_a_measured_middle_uses_the_turn_of_the_tangent() {
        for dx in [3.5, -3.5] {
            for sweep in [9., -9.] {
                let p = |t| at(15. + dx * t, 179. + sweep * t);
                let mut sides = vec![
                    side(p(0.5), p(1.)),
                    side(p(1.), at(15. + dx, 179.)),
                    side(at(15. + dx, 179.), p(0.)),
                    side(p(0.), p(0.5)),
                ];
                let values = angles(&sides, 3..5, R, false).unwrap();
                for (v, target) in values.iter().zip([0.5161952116, 0., 0., -0.5161952116]) {
                    assert!((*v - target).abs() < 1e-8);
                }
                let contacts =
                    |f: &[CamFace]| f.iter().flat_map(|s| s.points.iter().map(|q| (q.p, q.v))).collect::<Vec<_>>();
                let before = contacts(&sides);
                wrapped_mark(&mut sides, R);
                assert_eq!(contacts(&sides), before);
                assert_eq!(sides[3].points[0].front, Some(values[0]));
                assert_eq!(sides[0].points[1].front, Some(values[3]));
                sides[3].points[1].p[0] += 0.002;
                assert!(angles(&sides, 3..5, R, false).is_none());
            }
        }
    }

    #[test]
    fn narrow_box_sides_end_with_a_full_step_in_both_directions() {
        for span in [3., -3.] {
            let mut f = box_mark(span);
            let before: Vec<_> = f.iter().flat_map(|s| s.points.iter().map(|q| (q.p, q.v))).collect();
            wrapped_mark(&mut f, R);
            for i in [1, 3] {
                let q = &f[i].points;
                assert!((q[0].front.unwrap() - 0.25).abs() < 0.0002);
                assert!((q[1].front.unwrap() + 0.5).abs() < 0.0002);
            }
            for i in [0, 2] {
                assert!(f[i].points.iter().all(|q| q.front.is_none()));
            }
            let after: Vec<_> = f.iter().flat_map(|s| s.points.iter().map(|q| (q.p, q.v))).collect();
            assert_eq!(before, after);
        }
    }

    #[test]
    fn corners_bound_the_guide_across_a_cyclic_join_and_a_changed_point_rejects_it() {
        let mut f = vec![
            side(at(90., -179.), at(90., -177.)),
            side(at(90., -177.), at(20., -177.)),
            side(at(20., -177.), at(20., 179.)),
            side(at(20., 179.), at(90., 179.)),
            side(at(90., 179.), at(90., -179.)),
        ];
        let mut changed = f.clone();
        wrapped_mark(&mut f, R);
        assert!(f[0].points[0].front.unwrap().abs() < 1e-9);
        assert_eq!(f[0].points[0].front, f[4].points[1].front);
        assert!((f[4].points[0].front.unwrap() - 0.5).abs() < 0.0003);
        assert!((f[0].points[1].front.unwrap() + 0.5).abs() < 0.0003);
        changed[0].points[0].p[0] += 0.00001;
        changed[4].points[1].p[0] += 0.00001;
        wrapped_mark(&mut changed, R);
        for i in [0, 4] {
            assert!(changed[i].points.iter().all(|q| q.front.is_none()));
        }
        assert!(changed[2].points[0].front.is_some());
    }

    #[test]
    fn chord_rejects_an_on_surface_midpoint_and_the_guide_rejects_a_reversal() {
        let mut f = box_mark(1.8);
        f[1].points.insert(1, at(90., 179.9));
        wrapped_mark(&mut f, R);
        assert!(f[1].points.iter().all(|q| q.front.is_none()));
        assert!((f[3].points[0].front.unwrap() - 0.9).abs() < 1e-9);
        let mut f = box_mark(6.);
        f[1].points.insert(1, at(90., 183.));
        f[1].points.insert(2, at(90., 181.));
        wrapped_mark(&mut f, R);
        assert!(f[1].points.iter().all(|q| q.front.is_none()));
        assert!(f[3].points[0].front.is_some());
    }
}
