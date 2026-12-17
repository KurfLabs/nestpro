//! TL367–369, TL378–379, TU476–478, TU492–495. A sharp box's outside size and two opposite
//! flat readings can each have ten decimal places. Halving the size
//! sometimes needs an eleventh. Retain only a resolved rounding tie.
use super::{Section, Shape};
use crate::engine::tubecam::{CamContour, face};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FlatReadings {
    pub y_mm: Option<f64>,
    pub z_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support_y_mm: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support_z_mm: Option<[f64; 2]>,
}

const SCALE: f64 = 1e10;
pub(in crate::engine) fn metric(x: f64) -> f64 {
    (x * SCALE).round_ties_even() / SCALE
}

fn on_grid(x: f64) -> bool {
    x.is_finite() && x > 0. && x <= 10_000. && (x - metric(x)).abs() <= 2. * f64::EPSILON * x
}

fn tie(size: f64, plane: f64) -> bool {
    on_grid(size) && on_grid(plane) && ((size * SCALE).round() - 2. * (plane * SCALE).round()).abs() == 1.
}

/// TU493. Let each wall vote separately. A dense cut on a single
/// face must never settle the rounding for the opposite one.
fn consensus(cuts: &[CamContour], axis: usize, size: f64, pair: [f64; 2]) -> Option<f64> {
    let mut counts = [[0usize; 3]; 2];
    for p in cuts
        .iter()
        .flat_map(|c| &c.faces)
        .filter(|f| matches!(f.kind, face::CUT | face::SCRAP_SPLIT))
        .flat_map(|f| &f.points)
    {
        let coord = p.p[axis];
        if (p.n[axis].abs() - 1.).abs() > 1e-10 || (coord.abs() - size * 0.5).abs() > 0.0001 {
            continue;
        }
        let choice = pair.iter().position(|v| *v == coord.abs()).unwrap_or(2);
        counts[usize::from(coord > 0.)][choice] += 1;
    }
    let strict = |[a, b, other]: [usize; 3]| {
        if a >= 2 && a > b + other {
            Some(pair[0])
        } else if b >= 2 && b > a + other {
            Some(pair[1])
        } else {
            None
        }
    };
    let first = strict(counts[0])?;
    (strict(counts[1])? == first).then_some(first)
}

impl FlatReadings {
    fn applicable(stock: &Section) -> bool {
        matches!(stock.shape, Shape::Square | Shape::Rectangular) && stock.corner_radius() == 0.
    }
    pub(in crate::engine) fn recover(stock: &Section, heights: &[f64], cuts: &[CamContour]) -> Option<Self> {
        if !Self::applicable(stock) || heights.len() != 360 {
            return None;
        }
        let read = |axis: usize, i: usize, size: f64| {
            let [a, b] = [heights[i], heights[i + 180]];
            if !tie(size, a) || !tie(size, b) {
                return (None, None);
            }
            let pair = [metric(a), metric(b)];
            let plane = if pair[0] == pair[1] { Some(pair[0]) } else { consensus(cuts, axis, size, pair) };
            (plane.filter(|&v| v != metric(size * 0.5)), Some(pair))
        };
        let (y_mm, support_y_mm) = read(1, 90, stock.width);
        let (z_mm, support_z_mm) = read(2, 0, stock.height);
        (support_y_mm.is_some() || support_z_mm.is_some()).then_some(Self { y_mm, z_mm, support_y_mm, support_z_mm })
    }
    pub(in crate::engine) fn check(self, stock: &Section) -> Result<(), String> {
        let valid = |size: f64, plane: Option<f64>, pair: Option<[f64; 2]>| {
            plane.is_none_or(|v| tie(size, v))
                && pair.is_none_or(|p| p.iter().all(|&v| tie(size, v)) && plane.is_none_or(|v| p.contains(&v)))
        };
        if !Self::applicable(stock)
            || self == Self::default()
            || !valid(stock.width, self.y_mm, self.support_y_mm)
            || !valid(stock.height, self.z_mm, self.support_z_mm)
        {
            return Err("These imported flat readings do not fit this section. Check the original drawing or recreate the part on the new section.".into());
        }
        Ok(())
    }

    /// TU492. The four heights for the support can differ on two
    /// opposing flats. Only replace the corresponding whole degrees.
    pub(in crate::engine) fn apply(self, stock: &Section, heights: &mut [f64]) -> Result<(), String> {
        self.check(stock)?;
        if heights.len() != 360 {
            return Err("Check the 360 support heights before applying imported flat readings.".into());
        }
        for (i, value) in [(90, self.support_y_mm), (0, self.support_z_mm)] {
            if let Some([a, b]) = value {
                heights[i] = a;
                heights[i + 180] = b;
            }
        }
        Ok(())
    }

    /// Only round coordinates that actually lie on the indicated
    /// outside plane. Keep inside contacts and offsets independent.
    pub(in crate::engine) fn round_point(self, [width, height]: [f64; 2], p: [f64; 3]) -> [f64; 3] {
        let mut out = p.map(metric);
        for (k, size, value) in [(1, width, self.y_mm), (2, height, self.z_mm)] {
            if let Some(v) = value
                && (2. * p[k].abs() - size).abs() <= 16. * f64::EPSILON * size
            {
                out[k] = metric(v).copysign(p[k]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn different_supports_need_an_independent_majority_to_change_the_contact_plane() {
        use crate::engine::tubecam::{CamFace, CamPoint};
        let h = 30.0000000001;
        let top = 15.0000000001;
        let stock = Section::new(Shape::Rectangular, 60., Some(h), 2., Some(0.)).unwrap();
        let mut readings = vec![30.; 360];
        readings[0] = 15.;
        readings[180] = top;
        let wall = |sign: f64, accepted: usize, other: usize| {
            let points = (0..accepted + other)
                .map(|i| CamPoint {
                    p: [i as f64, 1., sign * if i < accepted { top } else { 15. }],
                    n: [0., 0., sign],
                    ..Default::default()
                })
                .collect();
            CamFace { points, kind: face::CUT, ..Default::default() }
        };
        let data = |a, b| {
            FlatReadings::recover(&stock, &readings, &[CamContour { faces: vec![a, b], ..Default::default() }]).unwrap()
        };
        let settled = data(wall(1., 2, 1), wall(-1., 4, 1));
        assert_eq!(settled.z_mm, Some(top));
        assert_eq!(settled.support_z_mm, Some([15., top]));
        for candidate in [wall(-1., 1, 0), wall(-1., 2, 2), wall(-1., 2, 3), wall(1., 10, 0)] {
            let unresolved = data(wall(1., 6, 1), candidate);
            assert_eq!(unresolved.z_mm, None);
            let mut target = vec![100.; 360];
            unresolved.apply(&stock, &mut target).unwrap();
            assert_eq!([target[0], target[180]], [15., top]);
            assert_eq!(target.iter().filter(|&&v| v == 100.).count(), 358);
        }
        let bad = FlatReadings { support_z_mm: Some([15., 40.]), ..settled };
        let mut original = vec![20.; 360];
        assert!(bad.apply(&stock, &mut original).is_err());
        assert_eq!(original, vec![20.; 360]);
        assert!(settled.apply(&stock, &mut original[..359]).is_err());
    }
    #[test]
    fn opposite_planes_must_agree_at_a_real_tie() {
        let h = 30.0000000001;
        let top = 15.0000000001;
        let stock = Section::new(Shape::Rectangular, 60., Some(h), 2., Some(0.)).unwrap();
        let mut heights = vec![18.; 360];
        heights[0] = top;
        heights[180] = top;
        heights[90] = 30.;
        heights[270] = 30.;
        let data = FlatReadings::recover(&stock, &heights, &[]).unwrap();
        data.check(&stock).unwrap();
        assert_eq!(data.z_mm, Some(top));
        assert_eq!(data.y_mm, None);
        for sign in [-1., 1.] {
            assert_eq!(data.round_point([stock.width, stock.height], [1., 30., sign * h * 0.5]), [1., 30., sign * top]);
            assert_eq!(data.round_point([stock.width, stock.height], [1., 25., sign * 14.]), [1., 25., sign * 14.]);
        }
        for altered in [top + 1e-10, top + 1e-12, f64::NAN, f64::INFINITY] {
            heights[180] = altered;
            assert!(FlatReadings::recover(&stock, &heights, &[]).is_none());
        }
        heights[180] = top;
        assert!(FlatReadings::recover(&stock, &heights[..359], &[]).is_none());
        let old = Section::new(Shape::Rectangular, 60., Some(30.), 2., Some(0.)).unwrap();
        assert!(data.check(&old).is_err());
        let rounded = Section::new(Shape::Rectangular, 60., Some(h), 2., Some(3.)).unwrap();
        assert!(FlatReadings::recover(&rounded, &heights, &[]).is_none());
        assert!(data.check(&rounded).is_err());
    }
}
