//! TU702–708. An arc grid and a finishing boundary can share a point.
use super::*;
use crate::engine::tube::{ClosingSpans, Face, Kind, On, Section};

fn opening(shape: Shape, kind: Kind, entry_angle: Option<f64>, finish: ClosingSpans) -> Vec<CamFace> {
    let s = Section::new(shape, 100., Some(70.), 4., None).unwrap();
    let mut p = TubePart::new("DEMO", 1, "Demo", s, 300., 1).unwrap();
    p.add_feature(Feature {
        along: 100.,
        across: 0.,
        on: On::Face(Face::Side),
        kind,
        entry_angle,
        lead: None,
        tabs: None,
        finish: Some(finish),
    })
    .unwrap();
    let tech = super::super::Choices::default().resolve(4., "FE").unwrap();
    let mut cut = feature(&p, &p.features[0], tech).unwrap();
    let cam = stock(&p.section, p.length, "02.01.00", "FE").unwrap();
    super::finish(&cam, &mut cut, None, None).unwrap();
    cut.faces.into_iter().filter(|q| q.kind == face::CUT).collect()
}

#[test]
fn a_single_flat_face_can_cross_the_axial_radius() {
    for shape in [Shape::Angle, Shape::Channel, Shape::CChannel, Shape::Rectangular] {
        for (kind, count, x) in
            [(Kind::Hole { diameter: 20. }, 6, 190.), (Kind::Slot { length: 40., width: 20., angle: 0. }, 8, 180.)]
        {
            let span = ClosingSpans { intermediate_mm: [Some(1.0025), None], ..Default::default() };
            let faces = opening(shape, kind, Some(355.), span);
            assert_eq!(faces.len(), count);
            let first = &faces[0].points;
            let axis = |q: &&CamPoint| (q.p[0] - x).hypot(q.p[2]) < 1e-7;
            assert_eq!(first[1..first.len() - 1].iter().filter(axis).count(), 1);
            assert_eq!(first[0].p, faces.last().unwrap().points.last().unwrap().p);
            for pair in faces.windows(2) {
                assert_eq!(pair[0].points.last().unwrap().p, pair[1].start.p);
            }
            let short = &faces[count - 2];
            assert!((distance(short.start.p, short.points.last().unwrap().p) - 0.0025).abs() < 1e-7);
        }
    }
}

#[test]
fn keep_a_selected_join_or_explicit_stop_at_zero() {
    for span in [
        ClosingSpans { join_along: true, ..Default::default() },
        ClosingSpans { begin_mm: 350_f64.to_radians() * 10., ..Default::default() },
    ] {
        let faces = opening(Shape::Channel, Kind::Hole { diameter: 20. }, Some(350.), span);
        assert!((faces[1].start.p[0] - 190.).hypot(faces[1].start.p[2]) < 1e-7);
    }
}

#[test]
fn a_split_slot_keeps_the_short_grid_step_on_the_correct_side() {
    for sign in [-1., 1.] {
        let angle = sign * 0.0000001;
        let faces = opening(Shape::Angle, Kind::Slot { length: 40., width: 20., angle }, None, Default::default());
        let a = &faces[0].points;
        let b = &faces.last().unwrap().points;
        let d = distance(a[0].p, a[1].p);
        let e = distance(b[b.len() - 2].p, b.last().unwrap().p);
        let (short, long) = if sign > 0. { (d, e) } else { (e, d) };
        assert!((short - angle.abs().to_radians() * 10.).abs() < 1e-10);
        assert!(long > 0.1);
    }
}
