//! TU174–175. Measure the incoming cut records before any post joins.
//! Keep discrepancies separate from program and coordinate comparisons.
use super::tubecam::{TubeCam, face, geo};
use crate::engine::tube::Section;
use serde::Serialize;

/// Diagnostic comparison band in mm. This is not a production tolerance.
pub const BAND: f64 = 0.0002;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WallCheck {
    pub samples: usize,
    pub measured: usize,
    pub compared: usize,
    pub within_band: usize,
    pub next_wall: usize,
    pub max_through_mm: f64,
    pub max_difference_mm: f64,
}

impl WallCheck {
    pub fn read(cam: &TubeCam, section: Option<&Section>) -> Self {
        let mut out = Self::default();
        let inside = section.map(Section::inside);
        for c in cam.contours.iter().filter(|c| c.kind != geo::MARK) {
            for q in c.faces.iter().filter(|f| f.kind == face::CUT).flat_map(|f| &f.points) {
                out.samples += 1;
                let Some(w) = inside.as_ref().and_then(|s| s.travel(q.p, q.v)) else { continue };
                out.measured += 1;
                out.next_wall += usize::from(w.next_wall_mm.is_some());
                out.max_through_mm = out.max_through_mm.max(w.through_mm);
                if q.wall.is_finite() && q.wall > 0. {
                    out.compared += 1;
                    let diff = (w.through_mm - q.wall).abs();
                    out.within_band += usize::from(diff <= BAND);
                    out.max_difference_mm = out.max_difference_mm.max(diff);
                }
            }
        }
        out
    }

    pub fn add(&mut self, other: &Self) {
        self.samples += other.samples;
        self.measured += other.measured;
        self.compared += other.compared;
        self.within_band += other.within_band;
        self.next_wall += other.next_wall;
        self.max_through_mm = self.max_through_mm.max(other.max_through_mm);
        self.max_difference_mm = self.max_difference_mm.max(other.max_difference_mm);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{
        tube::Shape,
        tubecam::{CamContour, CamFace, CamPoint},
    };

    #[test]
    fn only_saved_product_points_contribute_to_the_comparison() {
        let pos = |wall: f64| CamPoint { p: [5., 0., 25.], v: [0., 0., 1.], wall, ..Default::default() };
        let f = CamFace {
            kind: face::CUT,
            start: pos(99.),
            points: vec![pos(4.), pos(4.1), pos(-1.), CamPoint::default()],
            ..Default::default()
        };
        let mut entry = f.clone();
        entry.kind = face::LEAD_LINE;
        let cam = TubeCam {
            contours: vec![
                CamContour { kind: geo::CLOSED, faces: vec![entry, f.clone()], ..Default::default() },
                CamContour { kind: geo::MARK, faces: vec![f], ..Default::default() },
            ],
            ..Default::default()
        };
        let s = Section::new(Shape::Rectangular, 80., Some(50.), 4., None).unwrap();
        let w = WallCheck::read(&cam, Some(&s));
        assert_eq!((w.samples, w.measured, w.compared, w.within_band, w.next_wall), (4, 3, 2, 1, 3));
        assert!((w.max_difference_mm - 0.1).abs() < 1e-9);
        let mut missing = WallCheck::read(&cam, None);
        assert_eq!((missing.samples, missing.measured), (4, 0));
        missing.add(&w);
        missing.add(&w);
        assert_eq!(
            (missing.samples, missing.measured, missing.compared, missing.within_band, missing.next_wall),
            (12, 6, 4, 2, 6)
        );
        assert_eq!(missing.max_through_mm, 4.);
        assert_eq!(missing.max_difference_mm, w.max_difference_mm);
    }
}
