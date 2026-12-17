use super::*;
use crate::engine::tube::{self, Shape::*, V3};
fn part(shape: Shape) -> TubePart {
    let h = if matches!(shape, Round | Square) { 80. } else { 50. };
    let stock = Section::new(shape, 80., Some(h), 3., None).unwrap();
    let mut p = TubePart::new("DEMO", 1, "Steel", stock, 480., 3).unwrap();
    let mut left = EndCut::default();
    if let Some([a, b]) = p.section.free_legs() {
        left.set_cope(&p.section, a, Some(25.), Some(12.), Some(4.)).unwrap();
        if shape.faces().len() == 3 {
            left.set_cope(&p.section, b, Some(32.), Some(13.), Some(6.)).unwrap();
        }
    } else {
        let (on, across) = match shape {
            Round => (On::Around(135.), 0.),
            FlatOval => (On::Face(Face::Bottom), 3.),
            _ => (On::Face(Face::Side), 3.),
        };
        p.weld = Some(Weld::new(&p.section, on, across, 0.).unwrap());
    }
    p.set_ends([left, EndCut { top: 15., side: -7., bevel: 4., ..Default::default() }]).unwrap();
    for (i, &face) in shape.faces().iter().enumerate() {
        let on = if shape == Round {
            if i % 2 == 0 { On::Around(20. + face.angle()) } else { On::Projected(20. + face.angle()) }
        } else {
            On::Face(face)
        };
        let f = Feature {
            on,
            along: 90. + 60. * i as f64,
            across: if matches!(on, On::Around(_)) { 0. } else { 3. },
            kind: Kind::Slot { length: 22., width: 8., angle: 30. },
            entry_angle: Some(52.),
            finish: None,
            lead: None,
            tabs: Some(tube::Tabs { positions: vec![], count: 2, width: 1., position: 37., optional: true }),
        };
        p.add_feature(f).unwrap();
    }
    let mut mark = p.features[0].clone();
    mark.along = 365.;
    mark.entry_angle = None;
    mark.tabs = None;
    mark.kind = Kind::Mark {
        points: vec![[0., 0.], [9., 1.], [10., 4.]],
        joins: Default::default(),
        heights: Default::default(),
    };
    p.add_feature(mark).unwrap();
    p
}

fn vector(s: Shape, [x, y, z]: V3) -> V3 {
    // Independent rigid half-turn by an axis bisecting the two legs,
    // along the base of C, or along the vertical axis through the bar.
    let v = match s {
        Angle => [0., 1., 1.],
        AngleMirrored => [0., -1., 1.],
        CChannel | CChannelMirrored => [0., 1., 0.],
        _ => [0., 0., 1.],
    };
    let q = [x, y, z];
    let scale = 2. * tube::dot(v, q) / tube::dot(v, v);
    std::array::from_fn(|i| v[i] * scale - q[i])
}

fn audit(p: &TubePart, b: &TubePart) {
    let s = p.section.shape;
    let rotated = |v| vector(s, v);
    let position = |q| {
        let [x, y, z] = rotated(q);
        [p.length + x, y, z]
    };
    assert!((tube::shortest(p) - tube::shortest(b)).abs() < 1e-7);
    for right in [true, false] {
        let a = tube::end_path(p, right);
        let z = tube::end_path(b, !right);
        let matches = |a: &tube::CutPoint, b: &tube::CutPoint| {
            tube::dist(position(a.p), b.p) < 1e-7
                && tube::dist(rotated(a.normal), b.normal) < 1e-7
                && tube::dist(rotated(a.tool), b.tool) < 1e-7
        };
        for q in &a {
            assert!(z.iter().any(|r| matches(q, r)), "{s:?} {right} end {q:?}");
        }
        for q in &z {
            assert!(a.iter().any(|r| matches(r, q)), "{s:?} {right} extra {q:?}");
        }
    }
    for (f, g) in p.features.iter().zip(&b.features) {
        let a = tube::feature_path(&p.section, f);
        let z = tube::feature_path(&b.section, g);
        assert_eq!(a.points.len(), z.points.len(), "{s:?}");
        assert_eq!(a.tabs.len(), z.tabs.len());
        for (q, r) in a.points.iter().zip(&z.points) {
            assert!(tube::dist(position(q.p), r.p) < 1e-7, "{s:?} feature {:?} {:?}", position(q.p), r.p);
            assert!(tube::dist(rotated(q.normal), r.normal) < 1e-7);
            assert!(tube::dist(rotated(q.tool), r.tool) < 1e-7);
        }
    }
}

#[test]
fn turn_every_wall_and_every_cope_together() {
    for s in Shape::ALL {
        let a = part(s);
        let b = a.reversed().unwrap_or_else(|e| panic!("{s:?} {e}"));
        assert_eq!(b.section.width, if matches!(s, Angle | AngleMirrored) { 50. } else { 80. });
        audit(&a, &b);
        assert_eq!(a, b.reversed().unwrap());
    }
}
#[test]
fn a_return_and_selected_start_keep_their_setbacks() {
    for s in [Round, Rectangular, Square] {
        let mut p = part(s);
        p.features.clear();
        let mut e = tube::EndProfile::end(
            &p.section,
            vec![[0., 5.], [9., 5.], [9., 0.], [20., 0.], [20., 5.], [p.section.perimeter(), 5.]],
        )
        .unwrap();
        e.start_at_mm = Some(16.);
        p.set_ends([e, EndCut::default()]).unwrap();
        let b = p.reversed().unwrap();
        assert!((b.ends[1].start_at_mm.unwrap() + 16. - p.section.perimeter()).abs() < 1e-8);
        audit(&p, &b);
    }
}
#[test]
fn steps_weld_and_manual_lead_turn_with_their_face() {
    let mut p = part(Rectangular);
    let mut e = EndCut::default();
    e.set_step(
        &p.section,
        0,
        Some(tube::EndStep { face: Face::Top, across: 6., width: 9., depth: 10., kind: tube::StepKind::Notch }),
    )
    .unwrap();
    p.set_end(false, e).unwrap();
    let f = &mut p.features[0];
    f.tabs = None;
    f.kind = Kind::Hole { diameter: 12. };
    f.entry_angle = Some(35.);
    f.lead = Some(tube::Lead::Straight(tube::StraightLead { length_mm: 2., angle: 39., midpoint: None }));
    let b = p.reversed().unwrap();
    let g = &b.features[0];
    assert_eq!(g.entry_angle, Some(215.));
    assert_eq!(g.straight_lead().unwrap().angle, 219.);
    let w = b.weld.unwrap();
    assert_eq!(w.on, On::Face(Face::OtherSide));
    assert_eq!(w.across, -3.);
    let step = b.ends[1].steps[0].unwrap();
    assert_eq!(step.across, -6.);
    audit(&p, &b);
}
