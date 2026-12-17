//! TU202. A square or stepped end can have an extra drawing vertex
//! on the flat beside each bend. It changes neither the stock radius
//! nor the continuous cut. The two ends are independent.
use super::{CutPoint, EndCut, Section, Shape, V3, add, mul, sub};

const EPS: f64 = 1e-6;
impl Section {
    pub fn corner_run_limit(&self) -> f64 {
        let r = self.corner_radius();
        if matches!(self.shape, Shape::Square | Shape::Rectangular) && r >= 1.5 * self.wall {
            (self.width.min(self.height) * 0.5 - r - EPS).max(0.)
        } else {
            0.
        }
    }

    /// Return the fixed axis, moving axis and half the flat length.
    pub(in crate::engine) fn flat_run(&self, a: V3, b: V3) -> Option<(usize, usize, f64)> {
        if (a[0] - b[0]).abs() > EPS {
            return None;
        }
        for (i, depth, width) in [(1, self.width, self.height), (2, self.height, self.width)] {
            let j = 3 - i;
            if (a[i].abs() - depth * 0.5).abs() < EPS && (a[i] - b[i]).abs() < EPS && (a[j] - b[j]).abs() > EPS {
                return Some((i, j, width * 0.5 - self.corner_radius()));
            }
        }
        None
    }
}

impl EndCut {
    pub(super) fn check_corner_run(&self, s: &Section) -> Result<(), String> {
        let Some(mm) = self.corner_run_mm else { return Ok(()) };
        let limit = s.corner_run_limit();
        if limit <= EPS || !(self.is_square() || self.stepped()) {
            return Err("Set a corner run on a square or stepped box end with outside radius at least 1.5 walls. Clear it with corner_run=0.".into());
        }
        if !mm.is_finite() || mm <= EPS || mm > limit {
            return Err(
                "Keep the corner run above 0.000001 mm and below half the shortest flat. Set corner_run=0 to clear it."
                    .into(),
            );
        }
        Ok(())
    }

    /// Interior divisions only, ordered with the cut. A shoulder or
    /// shifted start already at a division gets no duplicate point.
    pub(in crate::engine) fn corner_divisions(&self, s: &Section, a: V3, b: V3) -> Vec<f64> {
        let Some(d) = self.corner_run_mm else { return vec![] };
        let Some((_, i, h)) = s.flat_run(a, b) else { return vec![] };
        let step = b[i] - a[i];
        let u = (h - d).copysign(step);
        [-u, u]
            .into_iter()
            .filter_map(|v| {
                let t = (v - a[i]) / step;
                (t > 0. && t < 1. && (v - a[i]).abs() > EPS && (b[i] - v).abs() > EPS).then_some(t)
            })
            .collect()
    }

    pub(super) fn divide_corners(&self, s: &Section, pts: Vec<CutPoint>) -> Vec<CutPoint> {
        if self.corner_run_mm.is_none() || pts.len() < 2 {
            return pts;
        }
        let mut out = Vec::with_capacity(pts.len() + 8);
        out.push(pts[0]);
        for pair in pts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            for t in self.corner_divisions(s, a.p, b.p) {
                out.push(CutPoint { p: add(a.p, mul(sub(b.p, a.p), t)), ..a });
            }
            out.push(b);
        }
        out
    }
}
