//! TL259. The stored contact, surface normal and design angles stay fixed.
//! Only the direction and its corresponding rotated frame change.
use super::{Contact, Run, groups::Group};
use crate::{
    engine::tubecam::CamPoint,
    lt8::{angle_deg, length, turn_of, unit},
};
use std::f64::consts::PI;

pub(super) fn lean(q: &CamPoint) -> f64 {
    (q.v[0] / length(q.v)).clamp(-1., 1.).asin()
}

fn direct(q: &mut CamPoint, b: f64) -> Result<f64, String> {
    if !b.is_finite() || b.abs() >= PI / 2. {
        return Err("Rapid cutting would turn the head out of its working range. Review with rapid_cut=off.".into());
    }
    let (sa, ca) = (q.a * PI / 180.).sin_cos();
    let (sb, cb) = b.sin_cos();
    let v = unit([sb, sa * cb, ca * cb]);
    let change = angle_deg(v, q.v);
    q.v = v;
    q.a = turn_of(v);
    let (sa, ca) = (q.a * PI / 180.).sin_cos();
    q.y2d = ca * q.p[1] - sa * q.p[2];
    q.z2d = sa * q.p[1] + ca * q.p[2];
    Ok(change)
}

/// Return the angular change in degrees, including small changes that
/// do not set the final rapid-cut mode.
fn aim(p: &mut CamPoint, centre: f64, gain: f64, reach: f64, cap: f64) -> Result<f64, String> {
    let b = -((p.p[0] - centre) * gain / reach).asin();
    if b.abs() - cap > 0.05_f64.to_radians() {
        return Err("The rapid-cut group exceeds its permitted angle by more than 0.05°. Check the gain and the spacing or choose rapid_cut=off.".into());
    }
    direct(p, b)
}

#[derive(Default)]
pub(super) struct Changes {
    pub cuts: bool,
    pub marks: bool,
    pub groups: usize,
    pub bridges: usize,
}

fn bridge(points: &mut [Contact<'_>], runs: &[Run], start: usize, end: usize) -> Result<bool, String> {
    if start >= end {
        return Ok(false);
    }
    let first = points[start].cut;
    let last = points[end].cut;
    if first + 1 == last && start == runs[first].last && end == runs[last].first {
        return Ok(false);
    }
    let x0 = points[start].point.p[0];
    let dx = points[end].point.p[0] - x0;
    if dx == 0. {
        return Ok(false);
    }
    let from = lean(points[start].point);
    let rate = (lean(points[end].point) - from) / dx;
    for p in &mut points[start..=end] {
        if runs[p.cut].fixed {
            return Err(format!("Rapid cutting would turn into excluded cut {}. Use rapid_cut=off.", p.cut + 1));
        }
        let angle = (p.point.p[0] - x0) * rate + from;
        direct(p.point, angle)?;
    }
    Ok(true)
}

pub(super) fn apply(
    points: &mut [Contact<'_>],
    runs: &[Run],
    groups: &[Group],
    gain: f64,
    reach: f64,
) -> Result<Changes, String> {
    let mut active = Changes::default();
    // The ranges follow the cutting order. Bound the total work even
    // when an imported path alternates direction at every contact.
    let mut budget = points.len().saturating_mul(8);
    for g in groups {
        let Some(target) = g.aim else {
            continue;
        };
        if g.first > g.last {
            continue;
        }
        budget = budget
            .checked_sub(g.last - g.first + 1)
            .ok_or("Too many overlapping rapid-cut groups. Review with rapid_cut=off.")?;
        let mut changed = false;
        for p in &mut points[g.first..=g.last] {
            if runs[p.cut].fixed {
                continue;
            }
            changed |= aim(p.point, target.centre, gain, reach, target.cap)? > 0.01;
        }
        if changed {
            active.groups += 1;
            if target.mark {
                active.marks = true;
            } else {
                active.cuts = true;
            }
        }
    }
    if active.groups > 0 {
        for pair in groups.windows(2) {
            let (a, b) = (pair[0].last, pair[1].first);
            budget = budget
                .checked_sub(b.saturating_sub(a))
                .ok_or("Too many rapid-cut transitions. Review with rapid_cut=off.")?;
            if bridge(points, runs, a, b)? {
                active.bridges += 1;
            }
        }
    }
    Ok(active)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_preserves_the_contact_and_keeps_the_head_near_the_group_centre() {
        let mut point = CamPoint { p: [342., 22., 38.], a: 30., v: [0., 0.5, 3f64.sqrt() / 2.], ..Default::default() };
        let diff = aim(&mut point, 334., 1., 246., 10f64.to_radians()).unwrap();
        assert_eq!(point.p, [342., 22., 38.]);
        assert!((diff - 1.863605963796).abs() < 1e-9);
        assert!((point.p[0] + 246. * point.v[0] - 334.).abs() < 1e-12);
        assert!((point.y2d - 0.0525588832577).abs() < 1e-10);
        assert!((point.z2d - 43.9089653438087).abs() < 1e-10);
        assert!((point.a - 30.).abs() < 1e-10);
        assert!(aim(&mut point, 0., 1., 246., 10f64.to_radians()).is_err());
        assert!(aim(&mut point, 334., 1., 246., 0.1f64.to_radians()).is_err());
    }
}
