//! TL244, TU204. A repeated division on a flat is a drawing
//! dimension only when it is consistent around all four bends.
use super::{CamContour, EndCut, Section, face};

const EPS: f64 = 1e-6;

pub(super) fn run(s: &Section, end: &EndCut, g: &CamContour) -> Option<f64> {
    let limit = s.corner_run_limit();
    if limit <= EPS || !(end.is_square() || end.stepped()) {
        return None;
    }
    let mut by_tangent = [None; 8];
    for f in g.faces.iter().filter(|v| v.kind == face::CUT) {
        let (a, b) = (f.points.first()?.p, f.points.last()?.p);
        let Some((i, j, h)) = s.flat_run(a, b) else { continue };
        let dir = (b[j] - a[j]).signum();
        let mut prev = a[j];
        for q in &f.points {
            if (q.p[0] - a[0]).abs() > EPS || (q.p[i] - a[i]).abs() > EPS || (q.p[j] - prev) * dir < -EPS {
                return None;
            }
            prev = q.p[j];
        }
        for v in [a, b] {
            if (v[j].abs() - h).abs() > EPS {
                continue;
            }
            let k = 4 * (i - 1) + 2 * usize::from(v[i] > 0.) + usize::from(v[j] > 0.);
            if by_tangent[k].replace((b[j] - a[j]).abs()).is_some() {
                return None;
            }
        }
    }
    let mut spans = by_tangent.into_iter().collect::<Option<Vec<_>>>()?;
    spans.sort_by(f64::total_cmp);
    // One shoulder, start or closing span may shorten the first run.
    // A longer unbroken run contradicts the candidate at that corner.
    let d = spans[4];
    (d > EPS && d <= limit && spans[7] - spans[1] < EPS).then_some(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{
        tube::Shape,
        tubecam::{CamFace, CamPoint},
    };
    #[test]
    fn require_all_four_bends_and_reject_an_unbroken_flat_over_the_dimension() {
        let s = Section::new(Shape::Rectangular, 90., Some(50.), 3., Some(8.)).unwrap();
        let end = EndCut::default();
        let mut g = CamContour::default();
        for (i, depth, h) in [(1usize, 45., 17.), (2, 25., 37.)] {
            for sign in [1., -1.] {
                for turn in [1., -1.] {
                    let at = |mm| {
                        let mut p = [0.; 3];
                        p[i] = depth * sign;
                        p[3 - i] = (h - mm) * turn;
                        CamPoint { p, ..Default::default() }
                    };
                    g.faces.push(CamFace {
                        kind: face::CUT,
                        points: vec![at(0.), at(1.), at(3.)],
                        ..Default::default()
                    });
                }
            }
        }
        assert_eq!(run(&s, &end, &g), Some(3.));
        g.faces[0].points[2].p[2] = 15.;
        assert_eq!(run(&s, &end, &g), Some(3.));
        g.faces[0].points[2].p[2] = 13.;
        assert_eq!(run(&s, &end, &g), None);
        g.faces[0].points[2].p[2] = 15.;
        g.faces[1].points[2].p[2] = -15.;
        assert_eq!(run(&s, &end, &g), None);
        g.faces.pop();
        assert_eq!(run(&s, &end, &g), None);
    }
}
