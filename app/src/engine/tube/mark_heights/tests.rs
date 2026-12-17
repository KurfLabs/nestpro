use super::*;

fn stroke(half: f64) -> Feature {
    Feature {
        kind: Kind::Mark {
            points: vec![[0., 0.], [0., half], [3., half], [3., -half], [0., -half], [0., 0.]],
            joins: MarkJoins::parse("2,5").unwrap(),
            heights: Default::default(),
        },
        along: 40.,
        across: 0.,
        on: On::Around(359.8),
        tabs: None,
        finish: None,
        lead: None,
        entry_angle: None,
    }
}
fn read(s: &Section, f: &Feature, chord: bool, delta: f64) -> MarkHeights {
    let Kind::Mark { points, .. } = &f.kind else { panic!() };
    let mut xyz: Vec<_> = points.iter().map(|&q| place(s, f, q).0).collect();
    if chord {
        xyz[0] = midpoint(xyz[1], xyz[4]);
        xyz[5] = xyz[0];
    }
    for i in 1..=2 {
        xyz[2][i] *= 1. + 2. * delta / s.width;
    }
    MarkHeights::recover(s, f, &xyz).unwrap()
}
fn heights(f: &mut Feature) -> &mut MarkHeights {
    let Kind::Mark { heights, .. } = &mut f.kind else { panic!() };
    heights
}

#[test]
fn a_flattened_midpoint_alone_cannot_decide_the_mark_start() {
    for r in [6., 12., 19., 25., 38., 41., 64., 85., 101.] {
        let section = Section::new(Shape::Round, r * 2., None, 1., None).unwrap();
        let half = (r * 0.0024_f64).sqrt();
        for angle in [0., 0.1, 85., 90., 179.95, 180., 235., 270., 359.9] {
            let mut f = stroke(half);
            f.on = On::Around(angle);
            assert!(read(&section, &f, false, 0.).is_empty());
            for chord in [false, true] {
                for delta in [-0.0024, -0.0000113, 0.0000013, 0.00197] {
                    let h = read(&section, &f, chord, delta);
                    assert_eq!(h.chord_start, chord);
                    let m = h.measured.as_ref().unwrap();
                    assert_eq!(m.offsets.len(), 1);
                    assert_eq!(m.offsets[0].point, 3);
                    let mut g = f.clone();
                    *heights(&mut g) = h;
                    let q = path(&section, &g).unwrap().unwrap();
                    assert_eq!(q.first(), q.last());
                    let radius = |i: usize| q[i].p[1].hypot(q[i].p[2]);
                    assert!((radius(0) - if chord { r * (half / r).cos() } else { r }).abs() < 1e-9);
                    assert!((radius(2) - r - delta).abs() < STEP);
                    assert_eq!(serde_json::from_str::<Feature>(&serde_json::to_string(&g).unwrap()).unwrap(), g);
                }
            }
        }
    }
}

#[test]
fn reject_bad_point_numbers_changed_strokes_and_a_repeated_closing_height() {
    let s = Section::new(Shape::Round, 50., None, 2., None).unwrap();
    let mut f = stroke(0.25);
    let h = read(&s, &f, true, 0.0013);
    *heights(&mut f) = h;
    let mut g = f.clone();
    g.along += 10.;
    g.on = On::Around(33.);
    assert!(path(&s, &g).is_ok());
    let mut other = s.clone();
    other.width += 1.;
    assert!(path(&other, &f).is_err());
    g.on = On::Projected(20.);
    assert!(path(&s, &g).is_err());
    let mut g = f.clone();
    if let Kind::Mark { points, .. } = &mut g.kind {
        points[2][0] += 0.001;
    }
    assert!(path(&s, &g).is_err());
    for (point, delta) in [
        (0, 0.001),
        (1, 0.001),
        (2, 0.001),
        (5, 0.001),
        (6, 0.001),
        (3, 0.003),
        (3, 0.),
        (3, f64::NAN),
        (usize::MAX, 0.001),
    ] {
        let mut g = f.clone();
        heights(&mut g).measured.as_mut().unwrap().offsets[0] = Height { point, offset_mm: delta };
        assert!(path(&s, &g).is_err());
    }
    for point in [3, 4] {
        let mut g = f.clone();
        heights(&mut g).measured.as_mut().unwrap().offsets.insert(0, Height { point, offset_mm: 0.001 });
        assert!(path(&s, &g).is_err());
    }
}

#[test]
fn bound_the_inside_of_the_move_and_refuse_extra_interpolation() {
    let s = Section::new(Shape::Round, 50., None, 2., None).unwrap();
    for (half, why) in [(0.99, "strays"), (1.01, "extra contacts")] {
        let mut f = stroke(half);
        let Kind::Mark { points, heights, .. } = &mut f.kind else { panic!() };
        heights.measured = Some(Box::new(Readings {
            diameter_mm: 50.,
            drawing_crc32: stamp(points),
            offsets: vec![Height { point: 3, offset_mm: -0.001 }, Height { point: 4, offset_mm: -0.001 }],
        }));
        assert!(path(&s, &f).unwrap_err().contains(why));
    }
}
