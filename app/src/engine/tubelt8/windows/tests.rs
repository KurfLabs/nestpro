use super::*;
use crate::engine::tube::{ClosingSpans, Face, FinishBasis, Kind, On, Section, Shape};

fn window(s: Section, on: On, pts: Vec<Uv>, span: Option<(f64, f64)>) -> TubePart {
    let mut p = TubePart::new("Demo", 1, "Steel", s, 360., 1).unwrap();
    p.add_feature(Feature {
        on,
        kind: Kind::Contour { points: pts },
        along: 165.,
        across: 0.,
        lead: None,
        entry_angle: None,
        tabs: None,
        finish: span.map(|(begin_mm, last_mm)| ClosingSpans { begin_mm, last_mm, ..Default::default() }),
    })
    .unwrap();
    p
}

fn prepared(p: &TubePart) -> CamContour {
    let tech = super::super::Choices::default().resolve(p.section.wall, "FE").unwrap();
    opening(p, &p.features[0], tech).unwrap()
}

#[test]
fn the_last_two_runs_do_not_absorb_a_corner_or_the_start_of_a_flat() {
    for face in Face::ALL {
        let s = Section::new(Shape::Square, 100., None, 3., Some(0.)).unwrap();
        let mut points = vec![[0., -6.], [28., -6.], [24., 11.], [-24., 11.], [-28., -6.], [0., -6.]];
        for span in [None, Some((28., 7.)), Some((28.25, 7.))] {
            for _ in 0..2 {
                let p = window(s.clone(), On::Face(face), points.clone(), span);
                let cam = prepared(&p);
                let cuts = cam.faces.iter().filter(|q| q.kind == face::CUT).collect::<Vec<_>>();
                let count = if span == Some((28., 7.)) { 6 } else { 7 };
                assert_eq!(cuts.len(), count);
                let start = cuts[0].points[0].p;
                let end = cuts.last().unwrap();
                assert_eq!(end.points.len(), 2);
                assert!(distance(start, end.points[1].p) < 1e-9);
                assert!((distance(start, end.points[0].p) - span.unwrap_or((5., 1.)).1).abs() < 1e-9);
                for c in cuts {
                    assert!(c.flat && c.points.windows(2).all(|w| distance(w[0].p, w[1].p) > 1e-8));
                }
                points.reverse();
            }
        }
    }
}

#[test]
fn both_directions_keep_the_pivot_the_wall_and_every_finish() {
    for shape in [
        Shape::Square,
        Shape::Rectangular,
        Shape::Channel,
        Shape::CChannel,
        Shape::Angle,
        Shape::AngleMirrored,
        Shape::CChannelMirrored,
    ] {
        let open = shape.is_open();
        for (r, root) in [(0., 0.), (0., 8.), (2., 6.), (8., 4.)] {
            if !open && (r == 2. || root == 8.) {
                continue;
            }
            let s = Section::with_radii(
                shape,
                100.,
                Some(if shape == Shape::Square { 100. } else { 60. }),
                4.,
                Some(r),
                open.then_some(root),
                open.then_some(0.),
            )
            .unwrap();
            let u =
                if open { s.heel_pitch().unwrap() * (shape.faces().len() - 1) as f64 } else { s.perimeter() * 0.25 };
            let on = On::Face(shape.faces()[0]);
            for slope in [0., -11., 13.] {
                let mut pts = vec![[-15., 0.], [15., 0.], [15. + slope, -u], [-15. + slope, -u], [-15., 0.]];
                for _ in 0..2 {
                    let p = window(s.clone(), on, pts.clone(), Some((u * 0.42, 1.)));
                    let f = &p.features[0];
                    let c = prepared(&p);
                    let sample = contour::sampler(&s, f);
                    for d in [u * 0.42, 1.] {
                        let (_, uv) = contour::before_end(&contour::drawing(&s, f), d).unwrap();
                        let mut at = sample(uv, uv[1]).cut.p;
                        at[0] = p.length - at[0];
                        assert!(c.faces.iter().any(|r| r.kind == face::CUT && distance(r.points[0].p, at) < 1e-7));
                    }
                    let material = s.inside();
                    let mut prev = None;
                    for side in &c.faces {
                        for q in &side.points {
                            if let Some((a, b)) = prev {
                                assert!(distance(q.p, a) < 8.334);
                                let angle = 2. * (0.5 * distance(q.v, b)).asin().to_degrees();
                                assert!(
                                    angle <= if !open && r == 0. { 6.3500001 } else { 6.0000001 },
                                    "{shape:?} {angle}"
                                );
                            }
                            prev = Some((q.p, q.v));
                            assert!((material.travel(q.p, q.v).unwrap().through_mm - q.wall).abs() < 1e-7);
                        }
                    }
                    for w in c.faces.windows(2) {
                        assert!(distance(w[0].points.last().unwrap().p, w[1].points[0].p) < 1e-7);
                    }
                    pts.reverse();
                }
            }
        }
    }
}

#[test]
fn a_full_square_turn_divides_in_travel_order_and_keeps_both_normals() {
    let s = Section::new(Shape::Square, 80., None, 3., Some(0.)).unwrap();
    let p = window(s, On::Face(Face::Top), vec![[-15., 0.], [15., 0.], [15., -80.], [-15., -80.], [-15., 0.]], None);
    let cam = prepared(&p);
    let legs = cam.faces.iter().filter(|g| !g.flat).collect::<Vec<_>>();
    assert_eq!(legs.len(), 4);
    for a in legs.iter() {
        assert_eq!(a.points.len(), 11);
        let at = |i: usize| distance(a.points[0].p, a.points[i].p);
        assert!((at(6) - 4.5 * 0.56).abs() < 1e-9);
        for i in 1..=10 {
            let delta = if i <= 6 { 4.5 * 0.56 / 6. } else { 4.5 * 0.44 / 4. };
            assert!((at(i) - at(i - 1) - delta).abs() < 1e-9);
        }
    }
    for (a, b) in [(legs[0], legs[3]), (legs[1], legs[2])] {
        for i in [0, 10] {
            let (u, v) = (&a.points[i], &b.points[10 - i]);
            assert!(distance(u.v, v.v) < 1e-10);
            assert!((u.p[1] - v.p[1]).hypot(u.p[2] - v.p[2]) < 1e-8);
        }
    }
    let q = legs[0].points.last().unwrap();
    assert!(distance(q.p, legs[1].points[0].p) < 1e-8);
    assert!(distance(q.n, legs[1].points[0].n) > 1.);
}

#[test]
fn a_tiny_window_and_a_round_window_report_the_drawing_positions_used() {
    for (w, h) in [(0.45, 0.65), (10., 8.)] {
        let p = window(
            Section::new(Shape::Round, 80., None, 3., None).unwrap(),
            On::Around(359.),
            vec![[-w, -h], [w, -h], [w, h], [-w, h], [-w, -h]],
            None,
        );
        let f = &p.features[0];
        let result = ClosingSpans::plan(f);
        assert_eq!(result.basis, if w < 1. { FinishBasis::EstimatedWindow } else { FinishBasis::Nominal });
        let before = prepared(&p);
        let entries = before.faces.iter().filter(|g| g.kind == face::CUT).collect::<Vec<_>>();
        assert!(entries.len() >= 6);
        let pts = result.spans.contact_points(f, &p.section).unwrap();
        let at = contour::sampler(&p.section, f);
        for [x, y] in pts {
            let u = 359_f64.to_radians() * 40. - y;
            let mut q = at([f.along + x, u], u).cut.p;
            q[0] = p.length - q[0];
            assert!(entries.iter().any(|g| distance(g.points[0].p, q) < 1e-7));
        }
    }
}
