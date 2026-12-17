//! TL484–488. Compare the facing cuts in the feed direction. A degree
//! table describes the nesting record. It cannot certify clearance
//! between stations, at the other wall or through a free tip.
use super::{Report, profile::Positions};
use crate::engine::tube::{Section, Shape};
use serde::Serialize;

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize)]
pub struct Reading {
    pub rotation_deg: usize,
    pub gain_mm: f64,
    pub mean_extra_mm: f64,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize)]
pub struct Fit {
    pub common_degrees: usize,
    pub step_deg: usize,
    pub current: Reading,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub best: Option<Reading>,
    pub test_depth_mm: f64,
    pub peak_tilt_mm: f64,
    pub past_limit_mm: f64,
}

#[derive(Default)]
struct Search {
    offset: i32,
    step: usize,
    depth: f64,
    minimum: f64,
    // TL484. The two reversed orientations differ by a half turn.
    reversed: [u8; 2],
}

struct Face<'a> {
    cells: &'a Positions,
    direction: i32,
    shift: i32,
    limit: f64,
}
impl<'a> Face<'a> {
    fn new(cells: &'a Positions, mode: u8, high: bool) -> Self {
        let direction = if mode == 0 { 1 } else { -1 };
        let mut limit = if high { f64::NEG_INFINITY } else { f64::INFINITY };
        for q in cells.iter().flatten() {
            let x = q.x * direction as f64;
            limit = if high { limit.max(x) } else { limit.min(x) };
        }
        Self { cells, direction, shift: if mode == 1 { 180 } else { 0 }, limit }
    }
    fn index(&self, angle: i32) -> usize {
        (self.shift + self.direction * angle).rem_euclid(360) as usize
    }
}

fn compare(high: &Positions, low: &Positions, q: Search) -> Option<Fit> {
    let a = Face::new(high, q.reversed[0], true);
    let b = Face::new(low, q.reversed[1], false);
    let mut fit = Fit { test_depth_mm: q.depth, ..Default::default() };
    // TL487–488. The through-wall extension and how far it projects
    // beyond the high end are different readings.
    let mut extension = [0.; 360];
    for (i, c) in high.iter().enumerate() {
        if let Some(p) = c
            && p.tilt > 0.
            && q.depth > 0.
        {
            extension[i] = q.depth * p.tilt.tan();
            if a.direction == 1 {
                fit.past_limit_mm = fit.past_limit_mm.max(p.x + extension[i] - a.limit);
            }
        }
    }
    // TU850. Skip open sectors on both profiles. Only a complete pair
    // can be compared at several rotations on the same set of degrees.
    let offset = q.offset.rem_euclid(360);
    let mut best = Reading::default();
    let mut sum = f64::INFINITY;
    let mut turn = 0;
    loop {
        let mut least = f64::INFINITY;
        let mut total = 0.;
        let mut count = 0;
        for i in 0..360 {
            let j = a.index(i + offset + turn as i32);
            let (Some(x), Some(y)) = (a.cells[j], b.cells[b.index(i)]) else { continue };
            let gap = (a.limit - x.x * a.direction as f64) + (y.x * b.direction as f64 - b.limit);
            fit.peak_tilt_mm = fit.peak_tilt_mm.max(extension[j]);
            if gap < least {
                least = gap;
                if turn > 0 && least + 0.02 < best.gain_mm {
                    break;
                }
            }
            total += gap;
            count += 1;
        }
        if turn == 0 {
            if count == 0 {
                return None;
            }
            fit.common_degrees = count;
            if count == 360 && (1..360).contains(&q.step) {
                fit.step_deg = q.step
            }
        }
        // TL485–486. Sum in station order. Even for a near tie
        // the original pass uses the unrounded sum.
        if turn == 0
            || least > best.gain_mm
            || (least - best.gain_mm).abs() <= 0.01000001
                && (total < sum || best.rotation_deg % 90 != 0 && turn % 90 == 0)
        {
            sum = total;
            best =
                Reading { rotation_deg: turn, gain_mm: least, mean_extra_mm: (total / count as f64 - least).max(0.) };
            if turn == 0 {
                fit.current = best
            }
        }
        if fit.step_deg == 0 || turn + 2 * fit.step_deg > 360 {
            break;
        }
        turn += fit.step_deg;
    }
    if fit.step_deg > 0 {
        fit.best = Some(if best.gain_mm < q.minimum { fit.current } else { best });
    }
    Some(fit)
}

impl Report {
    /// TU851. Prepared programs already include any deliberate reversal.
    /// The optional rotation is a study only. Keep the actual orientation.
    pub(in crate::engine) fn fit_after(&self, previous: &Self, section: &Section, weld: bool) -> Option<Fit> {
        let step = match section.shape {
            _ if weld => 0,
            Shape::Round => 1,
            Shape::Square => 90,
            Shape::Rectangular | Shape::FlatOval => 180,
            _ => 0,
        };
        compare(
            previous.separation.stations.as_deref()?,
            self.start.stations.as_deref()?,
            Search { step, depth: section.wall, ..Default::default() },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::profile::Station;
    use super::*;

    fn cell(x: f64) -> Option<Station> {
        Some(Station { x, tilt: 0. })
    }

    #[test]
    fn rotate_the_first_profile_and_keep_the_zero_pass_below_threshold() {
        let mut high = [cell(0.); 360];
        high[0] = cell(1.);
        let mut low = [cell(0.); 360];
        low[90] = cell(1.);
        let solve =
            |offset, minimum| compare(&high, &low, Search { offset, step: 90, minimum, ..Default::default() }).unwrap();
        let v = solve(0, 1.);
        assert_eq!(v.current.gain_mm, 0.);
        assert_eq!(v.current.mean_extra_mm, 1.);
        assert_eq!(v.best, Some(Reading { rotation_deg: 270, gain_mm: 1., mean_extra_mm: 0. }));
        assert_eq!(solve(-90, 0.).current.gain_mm, 1.);
        assert_eq!(solve(0, 1.01).best, Some(v.current));
    }

    #[test]
    fn empty_sectors_are_never_empty_space_to_nest_into() {
        let mut high = [None; 360];
        let mut low = [None; 360];
        high[0] = cell(10.);
        high[15] = cell(9.);
        low[10] = cell(5.);
        let solve = |a: &Positions, b: &Positions| compare(a, b, Search { step: 1, depth: 3., ..Default::default() });
        assert!(solve(&high, &low).is_none());
        low[15] = cell(7.);
        high[15].as_mut().unwrap().tilt = 45f64.to_radians();
        let v = solve(&high, &low).unwrap();
        assert_eq!(v.common_degrees, 1);
        assert_eq!(v.step_deg, 0);
        assert!(v.best.is_none());
        assert_eq!(v.current.gain_mm, 3.);
        assert_eq!(v.current.mean_extra_mm, 0.);
        assert!((v.peak_tilt_mm - 3.).abs() < 1e-9);
        assert!((v.past_limit_mm - 2.).abs() < 1e-9);
        high[15].as_mut().unwrap().tilt = -45f64.to_radians();
        let v = solve(&high, &low).unwrap();
        assert_eq!((v.peak_tilt_mm, v.past_limit_mm), (0., 0.));
    }

    #[test]
    fn quarter_turn_tie_and_reversed_references() {
        let mut high = [cell(1.); 360];
        high[0] = cell(0.);
        let mut low = [cell(0.); 360];
        low[0] = cell(1.);
        let solve = |reversed| compare(&high, &low, Search { step: 30, reversed, ..Default::default() }).unwrap();
        assert_eq!(solve([1, 0]).best.unwrap().rotation_deg, 180);
        assert_eq!(solve([2, 0]).best.unwrap().rotation_deg, 0);
        assert_eq!(solve([2, 0]).current.gain_mm, 1.);
        assert_eq!(solve([0, 1]).best.unwrap().rotation_deg, 180);
        assert_eq!(solve([0, 2]).best.unwrap().rotation_deg, 0);
        // 30° first clears the minimum. 90° is the first equally good quadrant.
        high = [cell(0.); 360];
        high[0] = cell(1.);
        low = [cell(1.); 360];
        low[0] = cell(0.);
        let q = compare(&high, &low, Search { step: 30, ..Default::default() }).unwrap();
        assert_eq!(q.best.unwrap().rotation_deg, 90);
    }
}
