//! TL193, TL476–479. Visit each degree in travel order. Position
//! and axial tilt are independent extrema, even at the same degree.
use super::{WINDOW, ends::six};
use crate::engine::tubecam::{CamContour, CamPoint, face};
use serde::Serialize;
use std::f64::consts::FRAC_PI_2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Station {
    pub x: f64,
    pub tilt: f64, // radians
}

pub(super) type Positions = [Option<Station>; 360];

pub(super) struct Projection {
    pub positions: Positions,
    pub max_shift_mm: f64,
}

impl Projection {
    pub(super) fn limits(&self) -> [f64; 2] {
        self.positions.iter().flatten().fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], p| [a.min(p.x), b.max(p.x)])
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Comparison {
    pub limits_only: bool,
    pub positions_checked: usize,
    pub max_error_mm: f64,
    pub angles_checked: usize,
    pub tilted_degrees: usize,
    pub max_angle_error_deg: f64,
    pub max_shift_mm: f64,
    pub error: Option<String>,
}

fn keep(rows: &mut Positions, high: bool, degree: i32, point: Station) {
    let slot = &mut rows[degree.rem_euclid(360) as usize];
    let limit = if high { f64::max } else { f64::min };
    let value = slot.get_or_insert(point);
    value.x = limit(value.x, point.x);
    value.tilt = limit(value.tilt, point.tilt);
}

// TL476–477. Use the axial component in machine coordinates. The wall
// correction applies only towards the outside of this end. The tilt
// survives even when its shift is below the threshold.
fn contact(q: &CamPoint, high: bool, wall: f64) -> Result<(i32, Station), &'static str> {
    let [x, y, z] = q.p;
    if !q.p.iter().all(|v| v.is_finite()) || y.hypot(z) < 1e-8 {
        return Err("Cannot place an end point on the bar centreline at a rotary angle.");
    }
    let [vx, vy, vz] = q.v;
    let d = vx * vx + vy * vy + vz * vz;
    if !d.is_finite() || (d - 1.).abs() > 0.002 || vy.hypot(vz) < 1e-8 {
        return Err("Check the tool direction at every contact on this end.");
    }
    let tilt = FRAC_PI_2 - (vx / d.sqrt()).clamp(-1., 1.).acos();
    let sign = if high { 1. } else { -1. };
    let shift = if -sign * vx > 0.100001 + 1e-8 {
        if !wall.is_finite() || wall <= 0. {
            return Err("A tilted end needs a positive wall thickness.");
        }
        sign * wall * tilt.abs().tan().min(1.)
    } else {
        0.
    };
    let degree = (-y.atan2(z) * 180. / std::f64::consts::PI).round() as i32;
    Ok((degree, Station { x: x + shift, tilt }))
}

fn span(
    rows: &mut Positions,
    high: bool,
    mut a: i32,
    mut p: Station,
    mut b: i32,
    mut q: Station,
    record: bool,
) -> Result<(), &'static str> {
    if (a - b).abs() == 180 {
        return Err("Two end points are half a turn apart. Check the missing path between them.");
    }
    if a - b > 180 {
        b += 360;
    }
    if b - a > 180 {
        a += 360;
    }
    if b < a {
        std::mem::swap(&mut a, &mut b);
        std::mem::swap(&mut p, &mut q);
    }
    if a == b {
        keep(rows, high, a, p);
        keep(rows, high, a, q);
        return Ok(());
    }
    // TL336, TL478. Keep the order of the floating point operations,
    // including both ends of a line. Check with fractional interpolation
    // separately from the reconstruction of printed decimal values.
    let line = |v: f64, w: f64| {
        let slope = (w - v) / f64::from(b - a);
        let intercept = v - slope * f64::from(a);
        move |i: i32| {
            if record {
                slope * f64::from(i) + intercept
            } else if i == a {
                v
            } else if i == b {
                w
            } else {
                v + (w - v) * (f64::from(i - a) / f64::from(b - a))
            }
        }
    };
    let x = line(p.x, q.x);
    let tilt = line(p.tilt, q.tilt);
    for i in a..=b {
        keep(rows, high, i, Station { x: x(i), tilt: tilt(i) })
    }
    Ok(())
}

pub(super) fn project(cut: &CamContour, high: bool, wall: f64, record: bool) -> Result<Projection, &'static str> {
    let mut out = Projection { positions: [None; 360], max_shift_mm: 0. };
    let mut previous = None;
    for f in &cut.faces {
        if !matches!(f.kind, face::LEAD_OUTSIDE | face::CUT | face::EXIT_OUTSIDE) {
            return Err("Check this type of entry, exit or joint on the shaped end separately.");
        }
        for q in &f.points {
            let (b, p) = contact(q, high, wall)?;
            out.max_shift_mm = out.max_shift_mm.max((q.p[0] - p.x).abs());
            if let Some((a, prev)) = previous {
                span(&mut out.positions, high, a, prev, b, p, record)?;
            }
            previous = Some((b, p));
        }
    }
    if out.positions.iter().all(Option::is_none) {
        return Err("A shaped end needs at least two cutting contacts.");
    }
    Ok(out)
}

// TU62, TL480. Only occupied stations receive a value. When the
// writer skips an empty sector and the next pair is identical there
// is no repeat. Reject a missing change or a value in the opening.
pub(super) fn compare(cut: &CamContour, high: bool, wall: f64, saved: &[Option<(f64, f64)>; 360]) -> Comparison {
    let mut out = Comparison::default();
    let projected = match project(cut, high, wall, false) {
        Ok(v) => v,
        Err(e) => return Comparison { error: Some(e.into()), ..out },
    };
    out.max_shift_mm = projected.max_shift_mm;
    let mut last = None;
    let mut worst = 0;
    for (i, (expected, stored)) in projected.positions.into_iter().zip(saved).enumerate() {
        let Some(p) = expected else {
            if stored.is_some() {
                out.error = Some(format!("The saved end includes {i}° outside the programmed path."));
                return out;
            }
            continue;
        };
        last = stored.or(last);
        let Some((v, deg)) = last else {
            out.error = Some(format!("The saved end has no value for the path at {i}°."));
            return out;
        };
        let x = p.x;
        out.positions_checked += 1;
        let gap = (x - v).abs();
        if gap > out.max_error_mm {
            out.max_error_mm = gap;
            worst = i;
        }
        let ulps = 4. * f64::EPSILON * x.abs().max(v.abs()).max(1.);
        if gap > WINDOW + ulps {
            out.error = Some(format!("End profile differs by {:.4} mm at {worst}°.", out.max_error_mm));
        }
        let angle = p.tilt.to_degrees();
        out.angles_checked += 1;
        out.tilted_degrees += usize::from(angle.abs() > 1e-8);
        out.max_angle_error_deg = out.max_angle_error_deg.max((angle - deg).abs());
        if (angle - deg).abs() > 1e-8 && ((angle - deg).abs() > 0.00005001 || angle * deg <= 0.) {
            out.error = Some(format!("End tilt differs at {i}°. Saved {deg}°, calculated {angle:.6}°."));
            return out;
        }
    }
    out
}

// TL480. The short end record has no degree list when the range
// in X is at most a tenth. Verify the two limits independently.
pub(super) fn limits_only(cut: &CamContour, high: bool, wall: f64, limits: [f64; 2]) -> Result<Comparison, String> {
    let table = project(cut, high, wall, true)?;
    let [a, b] = table.limits();
    if b - a > 0.1 || limits != [six(a), six(b)] {
        return Err("Missing shaped end stations or different end limits. Check the path and wall.".into());
    }
    Ok(Comparison { limits_only: true, max_shift_mm: table.max_shift_mm, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubecam::{CamFace, CamPoint};

    fn end(rows: &[(f64, f64)]) -> CamContour {
        let points = rows
            .iter()
            .map(|&(deg, x)| {
                let (s, c) = deg.to_radians().sin_cos();
                CamPoint { p: [x, -30. * s, 30. * c], v: [0., 0., 1.], ..Default::default() }
            })
            .collect();
        CamContour { faces: vec![CamFace { kind: face::CUT, points, ..Default::default() }], ..Default::default() }
    }

    #[test]
    fn crossing_zero_and_doubling_back_selects_the_outer_edge_on_each_end() {
        let cut = end(&[(358., 10.), (2., 14.), (2., 4.), (359., 1.)]);
        let lo = project(&cut, false, 3., false).unwrap().positions.map(|s| s.map(|p| p.x));
        let hi = project(&cut, true, 3., false).unwrap().positions.map(|s| s.map(|p| p.x));
        assert_eq!(lo.iter().flatten().count(), 5);
        assert_eq!(hi.iter().flatten().count(), 5);
        for (i, l, h) in [(358, 10., 10.), (359, 1., 11.), (0, 2., 12.), (1, 3., 13.), (2, 4., 14.)] {
            assert_eq!((lo[i], hi[i]), (Some(l), Some(h)));
        }
        assert_eq!(lo[180], None);
    }

    #[test]
    fn interior_values_gaps_and_restart_positions_matter_even_with_unchanged_limits() {
        let cut = end(&[(5., 8.), (7., 8.), (10., 11.)]);
        let mut record = [None; 360];
        record[5] = Some((8., 0.));
        record[8] = Some((9., 0.));
        record[9] = Some((10., 0.));
        record[10] = Some((11., 0.));
        let v = compare(&cut, false, 3., &record);
        assert_eq!(v.positions_checked, 6);
        assert_eq!(v.error, None);
        for (i, val) in [(5, None), (8, None), (9, Some(10.01)), (20, Some(9.))] {
            let mut bad = record;
            bad[i] = val.map(|x| (x, 0.));
            assert!(compare(&cut, false, 3., &bad).error.is_some());
        }
        let mut wrong = record;
        wrong[5].as_mut().unwrap().1 = 1.;
        assert!(compare(&cut, false, 3., &wrong).error.is_some());
        let mut tilted = cut;
        tilted.faces[0].points[0].v[0] = 0.1;
        assert!(compare(&tilted, false, 3., &record).error.is_some());
    }

    #[test]
    fn the_decimal_rounding_boundary_is_inclusive_at_bar_lengths() {
        let cut = end(&[(7., 1777.425), (10., 1777.425)]);
        let mut saved = [None; 360];
        saved[7] = Some((1777.43, 0.));
        assert!(compare(&cut, true, 3., &saved).error.is_none());
        saved[7] = Some((1777.43001, 0.));
        assert!(compare(&cut, true, 3., &saved).error.is_some());
    }

    #[test]
    fn outward_shift_uses_the_end_sign_and_saturates_at_one_wall() {
        for high in [false, true] {
            let sign = if high { 1. } else { -1. };
            for (tilt, shift) in [(0., 0.), (-5., 0.), (30., 0.), (-30., 3. / 3f64.sqrt()), (-45., 3.), (-60., 3.)] {
                let mut cut = end(&[(11., 22.), (13., 22.)]);
                let angle: f64 = tilt * sign;
                let (s, c) = angle.to_radians().sin_cos();
                for q in &mut cut.faces[0].points {
                    q.v = [s, 0., c];
                }
                let proj = project(&cut, high, 3., true).unwrap();
                assert!((proj.max_shift_mm - shift).abs() < 1e-10);
                let p = proj.positions[12].unwrap();
                assert!((p.x - 22. - shift * sign).abs() < 1e-10);
                assert!((p.tilt.to_degrees() - angle).abs() < 1e-10);
                let mut saved = [None; 360];
                saved[11] = Some((six(p.x), six(angle)));
                let check = compare(&cut, high, 3., &saved);
                assert_eq!(check.error, None);
                assert_eq!(check.angles_checked, 3);
                assert_eq!(check.tilted_degrees, if tilt == 0. { 0 } else { 3 });
                if angle != 0. {
                    saved[12] = Some((six(p.x), -angle));
                    assert!(compare(&cut, high, 3., &saved).error.is_some());
                }
            }
        }
    }

    #[test]
    fn the_wall_starts_moving_after_the_direction_threshold() {
        for high in [false, true] {
            let sign = if high { 1. } else { -1. };
            for (amount, moves) in [(0.1, false), (0.100001, false), (0.100001009, false), (0.100001011, true)] {
                let v = [-sign * amount, 0., (1f64 - amount * amount).sqrt()];
                let q = CamPoint { p: [9., 0., 20.], v, ..Default::default() };
                let (_, point) = contact(&q, high, 4.).unwrap();
                assert_eq!(point.x != 9., moves);
                assert!(point.tilt.abs() > 0.09);
                assert_eq!(contact(&q, high, 0.).is_err(), moves);
            }
        }
    }

    #[test]
    fn repeated_degree_retains_separate_x_and_tilt_extremes() {
        let mut cut = end(&[(358., 40.), (2., 44.), (2., 42.), (359., 41.)]);
        for (q, deg) in cut.faces[0].points.iter_mut().zip([0f64, -20., 10., -2.]) {
            let (s, c) = deg.to_radians().sin_cos();
            q.v = [s, 0., c];
        }
        for high in [false, true] {
            let projection = project(&cut, high, 3., true).unwrap();
            assert_eq!(projection.positions.iter().flatten().count(), 5);
            let p = projection.positions[2].unwrap();
            let (x, angle) = if high {
                (44. + 3. * 20f64.to_radians().tan(), 10.)
            } else {
                (42. - 3. * 10f64.to_radians().tan(), -20.)
            };
            assert!((p.x - x).abs() < 1e-10);
            assert!((p.tilt.to_degrees() - angle).abs() < 1e-10);
            let at_zero = projection.positions[0].unwrap();
            assert!((at_zero.tilt.to_degrees() - if high { 2. } else { -10. }).abs() < 1e-10);
        }
    }

    #[test]
    fn no_table_requires_a_verified_short_range_and_exact_printed_limits() {
        let cut = end(&[(7., 0.), (9., 0.1)]);
        assert!(limits_only(&cut, true, 2., [0., 0.1]).unwrap().limits_only);
        assert!(limits_only(&cut, true, 2., [0., 0.0999]).is_err());
        let bigger = end(&[(7., 0.), (9., 0.10001)]);
        assert!(limits_only(&bigger, true, 2., [0., 0.10001]).is_err());
    }
    #[test]
    fn a_tilt_change_on_a_flat_still_needs_a_row_after_rounding() {
        let mut cut = end(&[(20., 40.), (21., 40.), (22., 40.)]);
        let (s, c) = 4f64.to_radians().sin_cos();
        cut.faces[0].points[1].v = [s, 0., c];
        let mut saved = [None; 360];
        saved[20] = Some((40., 0.));
        assert!(compare(&cut, true, 2., &saved).error.is_some());
        saved[21] = Some((40., 4.));
        assert!(compare(&cut, true, 2., &saved).error.is_some());
        saved[22] = Some((40., 0.));
        let result = compare(&cut, true, 2., &saved);
        assert!(result.error.is_none() && result.tilted_degrees == 1);
    }

    #[test]
    fn ambiguous_spans_and_unusable_tool_vectors_stay_unverified() {
        assert!(project(&end(&[(0., 1.), (180., 1.)]), true, 2., true).is_err());
        for vector in [[0., 0., 0.], [f64::NAN, 0., 1.], [1., 0., 0.], [0., 1.2, 0.]] {
            let mut cut = end(&[(0., 1.), (4., 1.)]);
            cut.faces[0].points[0].v = vector;
            assert!(project(&cut, true, 2., true).is_err());
        }
    }
}
