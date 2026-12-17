//! TU59. Compare each explicit cut only with its own regenerated path.
//! Ordered shape tests precede this check. A nearest distance alone can
//! miss a double pass, reversed segment or omitted cut.
use super::{CamContour, FIT, V3, face};
use crate::engine::tube;
use serde::Serialize;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Measure {
    pub contours: usize,
    pub original_points: usize,
    pub drawing_points: usize,
    pub original_to_drawing_mm: f64,
    pub drawing_to_original_mm: f64,
}

/// Estimated work budget per part. The ordinary review remains available
/// independently of whether a full comparison is practical.
pub(super) const MAX_PAIRS: usize = 8_000_000;
const LIMIT: f64 = tube::TOL + FIT;

fn max_distance(points: &[V3], line: &[V3]) -> f64 {
    let dot = |a: V3, b: V3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let sub = |a: V3, b: V3| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let mut max: f64 = 0.0;
    for p in points {
        let mut best = f64::INFINITY;
        for edge in line.windows(2) {
            let v = sub(edge[1], edge[0]);
            let offset = sub(*p, edge[0]);
            let t = (dot(v, offset) / dot(v, v).max(1e-20)).clamp(0.0, 1.0);
            let delta = sub(offset, v.map(|x| x * t));
            best = best.min(dot(delta, delta));
        }
        max = max.max(best);
    }
    max.sqrt()
}

impl Measure {
    pub(super) fn compare(
        length: f64,
        g: &CamContour,
        path: &[tube::CutPoint],
        work: &mut usize,
    ) -> Result<Self, String> {
        Self::positions(length, g, &path.iter().map(|q| q.p).collect::<Vec<_>>(), work)
    }

    pub(super) fn positions(length: f64, g: &CamContour, drawing: &[V3], work: &mut usize) -> Result<Self, String> {
        let original: Vec<_> = g
            .faces
            .iter()
            .filter(|f| f.kind == if super::windows::is_split(g) { face::SCRAP_SPLIT } else { face::CUT })
            .flat_map(|f| f.points.iter().map(|q| [length - q.p[0], q.p[1], q.p[2]]))
            .collect();
        if drawing.len() < 2 || original.len() < 2 {
            return Err("The saved or redrawn path has no complete segment.".into());
        }
        *work = work
            .checked_sub(original.len().saturating_mul(drawing.len()))
            .ok_or("Too many points to check a complete editable copy. Use the original path review.")?;
        let a = max_distance(&original, drawing);
        let b = max_distance(drawing, &original);
        if !a.is_finite() || !b.is_finite() || a.max(b) > LIMIT {
            return Err(format!(
                "The maximum point gap is {:.4} mm, above {LIMIT} mm. Keep the original path.",
                a.max(b)
            ));
        }
        Ok(Self {
            contours: 1,
            original_points: original.len(),
            drawing_points: drawing.len(),
            original_to_drawing_mm: a,
            drawing_to_original_mm: b,
        })
    }
    pub(super) fn add(&mut self, item: &Self) {
        self.contours += item.contours;
        self.original_points += item.original_points;
        self.drawing_points += item.drawing_points;
        self.original_to_drawing_mm = self.original_to_drawing_mm.max(item.original_to_drawing_mm);
        self.drawing_to_original_mm = self.drawing_to_original_mm.max(item.drawing_to_original_mm);
    }
}

#[test]
fn a_missing_corner_can_have_zero_error_in_only_one_direction() {
    let a = [[0., 0., 0.], [0., 1., 0.], [0., 1., 1.]];
    let b = [a[0], a[0], a[2]];
    assert_eq!(max_distance(&b, &a), 0.0);
    assert!((max_distance(&a, &b) - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-10);
}
