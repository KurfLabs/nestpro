use super::*;
use crate::engine::{
    tube,
    tubebench::{fixture, review},
};

#[test]
fn angle_recovers_one_rectangle_from_the_opposite_end_in_drawing_coordinates() {
    let result = review(&fixture::angle(|_, _| {}), None).unwrap();
    let v = &result.verification;
    assert_eq!(v.nesting.status, "match", "{:?}", v.nesting);
    assert!(v.editable_copy.available, "{:?}", v.editable_copy);
    let d = result.drawing.unwrap();
    assert_eq!(d.length_mm, 300.0);
    assert_eq!(d.section.shape, Shape::Angle);
    assert_eq!((d.section.root, d.section.toe), (Some(4.0), Some(1.0)));
    let p = d.part("Bracket", 1, "Demo", 3).unwrap();
    assert_eq!(
        p.features,
        vec![Feature {
            along: 90.,
            across: 3.,
            on: On::Face(Face::Side),
            lead: None,
            finish: None,
            entry_angle: Some(270.),
            tabs: None,
            kind: Kind::Rectangle { width: 20., height: 10., corner: 0. }
        }]
    );
    assert_eq!(tubeprogram::part(&p).unwrap().cuts.len(), 3);
    assert!(d.part("Bracket", 1, "Demo", 0).is_err());
}

#[test]
fn a_closed_mark_never_becomes_a_window() {
    let b = fixture::angle(|xml, _| *xml = xml.replace("<tipogeo>1", "<tipogeo>5"));
    let p = review(&b, None).unwrap().drawing.unwrap().part("DEMO", 1, "Steel", 1).unwrap();
    let f = &p.features[0];
    assert!(f.kind.marking() && f.kind.closed());
    assert_eq!(p.cut_length(), 0.);
    assert_eq!(p.mark_length(), 60.);
    assert!(tube::mesh(&p).iter().all(|t| !matches!(t.skin, tube::Skin::Hole | tube::Skin::InsideHole)));
}

#[test]
fn missing_metal_open_cuts_a_wrong_length_or_a_changed_axis_prevent_a_partial_copy() {
    for (from, to) in [
        ("<tipogeo>1", "<tipogeo>3"),
        ("x=\"220\" y=\"-40\" z=\"8\"", "x=\"219\" y=\"-40\" z=\"8\""),
        ("<DrawLen>300", "<DrawLen>298"),
        ("<WeldAngle>0", "<WeldAngle>90"),
        ("x=\"300\" y=\"40\"", "x=\"300\" y=\"37\""),
        ("<versore x=\"0\" y=\"-1\"", "<versore x=\"0.001\" y=\"-1\""),
    ] {
        let b = fixture::angle(|xml, nest| {
            assert!(xml.contains(from) || nest.contains(from));
            *xml = xml.replace(from, to);
            *nest = nest.replace(from, to);
        });
        let input = Input::read(&b, None).unwrap();
        let check = nesting::Check::for_input(&input);
        let (v, d) = inspect(&input, &check, &Default::default());
        assert!(!v.available && d.is_none() && v.reason.is_some(), "{from} {v:?}");
    }
}

#[test]
fn open_stock_must_reach_each_toe_once_and_closed_stock_must_make_a_whole_lap() {
    for shape in Shape::ALL {
        let w = 80.;
        let s = Section::new(shape, w, Some(55.), 3., (!shape.fixed_radius()).then_some(7.)).unwrap();
        let p = TubePart::new("Demo", 1, "Demo", s.clone(), 300., 1).unwrap();
        for right in [false, true] {
            let mut q: Vec<_> = tube::end_path(&p, right).iter().map(|q| [q.p[1], q.p[2]]).collect();
            assert!(fit::end(&s, &q), "{shape:?} {right}");
            q.reverse();
            assert!(fit::end(&s, &q), "{shape:?} reverse");
            let mut double = q.clone();
            double.extend(&q);
            assert!(!fit::end(&s, &double));
            let last = q.len() - 1;
            q.drain(1..last);
            assert!(!fit::end(&s, &q));
        }
    }
}

#[test]
fn bowed_edges_stars_shortcuts_and_double_traversals_are_not_holes() {
    let p = Kind::Hole { diameter: 18. }.outline(0.002);
    let mut star = p.clone();
    let middle = star.len() / 2;
    star.swap(4, middle);
    assert!(fit::feature(&star).is_none());
    assert!(fit::feature(&p[1..]).is_none());
    let mut double = p.clone();
    double.extend(&p);
    assert!(fit::feature(&double).is_none());
    let mut gap = p.clone();
    gap.drain(2..30);
    assert!(fit::feature(&gap).is_none());
    let mut fold = p.clone();
    fold.swap(4, 5);
    assert!(fit::feature(&fold).is_none());
    let mut corner = Kind::Rectangle { width: 14., height: 9., corner: 0. }.outline(0.01);
    corner.insert(1, [6.7, 0.]);
    assert!(fit::feature(&corner).is_none());
}

#[test]
fn a_flat_hole_needs_the_axial_sample_to_join_arcs_across_the_start() {
    for (stops, zero, keep) in [
        (&[5.008, 4., 1.0024, 1.][..], true, true),
        (&[5.008, 4., 1.0024, 1.], false, false),
        (&[5.008, 4., 2., 1.0024, 1.], true, false),
        (&[5.008, 1.0003, 1.], true, false),
    ] {
        let raw = fixture::finishing_angle_at(false, -0.04, stops, zero);
        let copy = review(&raw, None).unwrap().drawing.unwrap();
        let fits = copy.finishes;
        assert_eq!(fits.openings, 1);
        assert_eq!(fits.measured.len(), usize::from(keep), "{stops:?} {zero}");
        if keep {
            let spans = &fits.measured[0].spans;
            assert_eq!(spans.stations().count(), stops.len());
            for (a, b) in spans.stations().zip(stops) {
                assert!((a - b).abs() < 1e-7);
            }
        } else {
            assert_eq!(fits.skipped, vec![1]);
        }
    }
}

#[test]
fn preserve_a_short_cap_interval_only_with_the_same_skew_at_the_tangencies() {
    let kind = Kind::Slot { length: 40., width: 20., angle: 0. };
    let entry = [20., 0.];
    for sign in [-1., 1.] {
        let shift = sign * 2e-8;
        let near = [20., shift];
        let mut p = [entry, near, [10. - shift, 10.], [-10., 10.], [-10., -10.], [10. + shift, -10.], entry];
        if sign < 0. {
            p[1..6].rotate_left(1);
        }
        let Some(Kind::Slot { length, width, angle }) = fit::cap_direction(&p, [0.; 2], &kind) else { panic!() };
        assert_eq!((length, width), (40., 20.));
        assert!((angle.to_radians().tan() * 10. - shift).abs() < 1e-12);
        let i = if sign < 0. { 5 } else { 1 };
        p[i][1] *= -1.;
        assert!(fit::cap_direction(&p, [0.; 2], &kind).is_none());
        p[i] = near;
        p[if sign < 0. { 1 } else { 2 }][0] = 10.;
        assert!(fit::cap_direction(&p, [0.; 2], &kind).is_none());
    }
}

#[test]
fn rigid_transforms_and_reversed_point_order_keep_the_dimensions() {
    for kind in [
        Kind::Hole { diameter: 17. },
        Kind::Rectangle { width: 17., height: 12., corner: 0. },
        Kind::Rectangle { width: 17., height: 12., corner: 2.5 },
        Kind::Slot { length: 35., width: 9., angle: 0. },
        Kind::Slot { length: 35., width: 9., angle: 36. },
    ] {
        let mut p: Vec<_> = kind.outline(0.001).iter().map(|q| [63. + q[0], -8. + q[1]]).collect();
        p.reverse();
        let (centre, got) = fit::feature(&p).unwrap_or_else(|| panic!("cannot fit {kind:?}"));
        assert!((centre[0] - 63.).abs() <= FIT && (centre[1] + 8.).abs() <= FIT);
        assert_eq!(kind.key(), got.key(), "{got:?}");
        let a = kind.reach();
        let b = got.reach();
        assert!((a.0 - b.0).abs() <= FIT && (a.1 - b.1).abs() <= FIT, "{kind:?} => {got:?}");
    }
}

#[test]
fn a_stepped_leg_with_a_chamfer_over_the_root_survives_a_complete_redraw() {
    let bytes = fixture::coped_angle(|_, _| {});
    let r = review(&bytes, None).unwrap();
    assert_eq!(r.verification.nesting.status, "match", "{:?}", r.verification.nesting);
    assert!(r.verification.cases.contains("shaped-end"));
    let saved = r.verification.nesting.record.as_ref().unwrap();
    assert_eq!(saved.separation.profile.as_ref().unwrap().positions_checked, 189);
    let copy = r.verification.editable_copy;
    assert!(copy.available, "{copy:?}");
    let d = r.drawing.unwrap();
    assert!(d.ends[0].is_square());
    let c = d.ends[1].copes[0].unwrap();
    assert_eq!((c.leg, c.setback, c.land, c.chamfer), (Face::Side, 30., 6., 4.));
    let check = copy.comparison.unwrap();
    assert!(check.original_to_drawing_mm < 1e-7 && check.drawing_to_original_mm < 1e-7);
    let altered = fixture::coped_angle(|_, n| *n = n.replace(">2</Val>", ">2.2</Val>"));
    let r = review(&altered, None).unwrap();
    assert_eq!(r.verification.nesting.status, "review");
    assert!(!r.verification.cases.contains("shaped-end"));
    assert!(r.drawing.is_none());
}

#[test]
fn a_tongue_around_the_start_point_merges_once_and_rejects_extra_travel() {
    let s = Section::new(Shape::Rectangular, 80., Some(50.), 3., Some(0.)).unwrap();
    for x in [0., 300.] {
        let q = |d: f64, y| CamPoint {
            p: [if x == 0. { d } else { x - d }, y, 25.],
            v: [0., 0., 1.],
            wall: 3.,
            ..CamPoint::default()
        };
        let mut pts = vec![
            q(0., 0.),
            q(0., 8.),
            q(0., 12.7),
            q(5., 12.7),
            q(10., 12.7),
            q(10., 40.),
            q(10., -40.),
            q(10., -12.7),
            q(0., -12.7),
            q(0., 0.),
        ];
        if x != 0. {
            pts.reverse();
        }
        let fit = |pts: &[CamPoint]| fit::steps(&s, &pts.iter().collect::<Vec<_>>(), x);
        let e = fit(&pts).unwrap();
        assert_eq!(e.step_count(), 1);
        let step = e.steps[0].unwrap();
        assert_eq!(step.kind, tube::StepKind::Tongue);
        assert!(step.across.abs() < 1e-7 && (step.width - 25.4).abs() < 1e-7 && (step.depth - 10.).abs() < 1e-7);
        pts[1].v = [0., 1., 0.];
        assert!(fit(&pts).is_none());
        pts[1].v = [0., 0., 1.];
        let k = pts.iter().position(|p| (p.p[0] - x).abs() == 5.).unwrap();
        pts.insert(k, q(1., 12.7));
        pts.insert(k, q(8., 12.7));
        assert!(fit(&pts).is_none());
    }
}

#[test]
fn radial_mitre_is_measured_through_both_walls_and_requires_the_matching_axis() {
    let s = Section::new(Shape::Rectangular, 80., Some(50.), 3., Some(6.)).unwrap();
    let m = 30_f64.to_radians().tan();
    for x in [0., 300.] {
        let mut pts =
            [(40., 0., 1., 0., 0.), (-40., 0., -1., 0., 77.), (0., 25., 0., 1., 37.), (12., -25., 0., -1., 25.)].map(
                |(y, z, vy, vz, d)| CamPoint {
                    p: [if x == 0. { m * d } else { x - m * d }, y, z],
                    v: [0., vy, vz],
                    wall: 3.,
                    ..CamPoint::default()
                },
            );
        let fit = |pts: &[CamPoint]| fit::radial(&s, &pts.iter().collect::<Vec<_>>(), x);
        let e = fit(&pts).unwrap();
        assert!(e.radial && (e.top - 30.).abs() < 1e-7 && e.side == 0.);
        pts[2].v[0] = 0.02;
        assert!(fit(&pts).is_none());
        pts[2].v[0] = 0.;
        pts[3].p[0] += 0.1;
        assert!(fit(&pts).is_none());
    }
}

#[test]
fn a_refused_drawing_reports_each_cut_and_never_discards_one() {
    let b = fixture::angle(|xml, _| *xml = xml.replace("<tipogeo>1", "<tipogeo>3"));
    let input = Input::read(&b, None).unwrap();
    let check = nesting::Check::for_input(&input);
    let (v, d) = inspect(&input, &check, &Default::default());
    assert!(!v.available && d.is_none() && v.comparison.is_none());
    assert_eq!(v.paths.len(), 3);
    for (i, role) in ["start", "open", "separation"].into_iter().enumerate() {
        let fit = &v.paths[i];
        assert_eq!(fit.cut, i + 1);
        assert_eq!(fit.role, role);
        assert_eq!(fit.reason.is_some(), i == 1);
        assert_eq!(fit.comparison.is_some(), i != 1);
        assert_eq!(fit.geometry.as_deref(), (i != 1).then_some("square-end"));
    }
    let b = fixture::angle(|_, nest| *nest = nest.replace("<DrawLen>300", "<DrawLen>298"));
    let input = Input::read(&b, None).unwrap();
    let (v, d) = inspect(&input, &nesting::Check::for_input(&input), &Default::default());
    assert!(!v.available && d.is_none() && v.paths.is_empty());
}

#[test]
fn two_level_round_steps_are_checked_for_the_complete_turn_and_all_axial_travel() {
    use tube::{EndStep, StepKind};
    let s = Section::new(Shape::Round, 60., None, 3., None).unwrap();
    let mut p = TubePart::new("DEMO", 1, "Steel", s.clone(), 300., 1).unwrap();
    let mut e = EndCut::default();
    for (i, (a, w)) in [(0., 25.), (120., 20.), (246., 8.)].into_iter().enumerate() {
        let mut step = EndStep { face: Face::Top, kind: StepKind::Tongue, across: 0., depth: 8., width: w };
        step.set_around(&s, a);
        e.set_step(&s, i, Some(step)).unwrap();
    }
    p.set_ends([e.clone(), e.clone()]).unwrap();
    for right in [false, true] {
        let x = if right { 0. } else { p.length };
        let mut path: Vec<_> = tube::end_path(&p, right)
            .into_iter()
            .map(|q| CamPoint {
                p: [p.length - q.p[0], q.p[1], q.p[2]],
                n: q.normal,
                v: q.tool,
                wall: s.wall,
                ..Default::default()
            })
            .collect();
        let fit = |v: &[CamPoint]| fit::steps(&s, &v.iter().collect::<Vec<_>>(), x);
        let shape = fit(&path).unwrap();
        assert_eq!(shape.step_count(), 3);
        for f in e.steps.iter().flatten() {
            assert!(
                shape.steps.iter().flatten().any(|k| (k.width - f.width).abs() < 1e-7
                    && (k.around(&s) - f.around(&s)).to_radians().sin().abs() < 1e-8)
            );
        }
        let k = path.windows(2).position(|p| (p[0].p[0] - p[1].p[0]).abs() > 1.).unwrap();
        let mut mid = path[k].clone();
        mid.p[0] = 0.5 * (mid.p[0] + path[k + 1].p[0]);
        path.insert(k + 1, mid);
        assert!(fit(&path).is_some());
        path.insert(k + 2, path[k].clone());
        assert!(fit(&path).is_none());
        path.remove(k + 2);
        path[k].v[1] += 0.01;
        assert!(fit(&path).is_none());
        path[k].v = path[k].n;
        path.pop();
        assert!(fit(&path).is_none());
    }
}

#[test]
fn measured_end_checks_the_wall_both_normals_and_one_ordered_lap() {
    let s = Section::new(Shape::Rectangular, 80., Some(50.), 3., Some(0.)).unwrap();
    // Start mid-side and run through both normal choices at sharp corners.
    let mut path = Vec::new();
    for (u, d) in [
        (65., 6.),
        (90., 10.),
        (130., 10.),
        (170., 7.),
        (210., 0.),
        (220., 0.),
        (0., 0.),
        (8., 0.),
        (16., 10.),
        (12., 18.),
        (22., 18.),
        (30., 0.),
        (40., 0.),
        (65., 6.),
    ] {
        let q = tube::profile::at(&s, u, u);
        path.push(CamPoint {
            p: [d, q.outside[1], q.outside[2]],
            n: q.normal,
            v: q.tool,
            wall: distance(q.outside, q.inside),
            ..Default::default()
        });
    }
    let fit = |path: &[CamPoint]| fit::measured(&s, &path.iter().collect::<Vec<_>>(), 0.);
    let e = fit(&path).unwrap();
    let pts = &e.profile.unwrap().points;
    assert_eq!(pts.first(), Some(&[0., 0.]));
    assert_eq!(pts.last(), Some(&[260., 0.]));
    assert!(pts.contains(&[12., 18.]));
    let mut reversed = path.clone();
    reversed.reverse();
    assert_eq!(fit(&reversed).unwrap().profile.unwrap().points, *pts);
    let mut twice = path.clone();
    twice.extend_from_slice(&path[1..]);
    assert!(fit(&twice).is_err());
    assert!(fit(&path[1..]).is_err());
    for i in 0..5 {
        let mut wrong = path.clone();
        match i {
            0 => wrong[1].wall -= 0.1,
            1 => wrong[1].v[1] += 0.02,
            2 => wrong[2].n[1] += 0.02,
            3 => wrong[6].p[2] += 0.01,
            _ => {
                wrong.remove(3);
            }
        }
        assert!(fit(&wrong).is_err(), "mutation {i}");
    }
}

#[test]
fn a_shallow_turn_next_to_the_top_of_a_round_profile_is_a_real_vertex() {
    let s = Section::new(Shape::Round, 40., None, 2., None).unwrap();
    let lap = s.perimeter();
    let build = |u, d| {
        let q = tube::profile::at(&s, u, u);
        CamPoint { p: [d, q.outside[1], q.outside[2]], n: q.normal, v: q.tool, wall: s.wall, ..Default::default() }
    };
    let path = [
        build(0.01, 4.001),
        build(0.5, 4.0501),
        build(0.4 * lap, 0.),
        build(0.7 * lap, 1.),
        build(lap - 0.5, 3.95),
        build(0.01, 4.001),
    ];
    let e = fit::chord_lap(&s, &path.iter().collect::<Vec<_>>(), 0.).unwrap();
    let points = &e.profile.unwrap().points;
    assert!((points[0][1] - 4.).abs() < 1e-9);
    assert!((points[1][0] - 0.01).abs() < 1e-9);
    assert!((points[1][1] - 4.001).abs() < 1e-9);
}

#[test]
fn measured_end_can_join_inside_a_span_without_moving_a_shoulder() {
    let turn = 260.;
    let mut path = vec![[13., 4.], [19., 20.], [19., 0.], [turn - 5., 0.], [turn + 13., 4.]];
    let result = fit::profile_lap(path.clone(), turn).unwrap();
    assert!((result[0][1] - 20. / 18.).abs() < 1e-8);
    assert_eq!(result[0][1], result.last().unwrap()[1]);
    assert!(result.contains(&[19., 0.]) && result.contains(&[19., 20.]));
    path.reverse();
    assert_eq!(fit::profile_lap(path, turn).unwrap(), result);
}

#[test]
fn a_synthetic_multi_face_opening_preserves_every_sharp_corner_and_the_split_role() {
    use crate::engine::tubecam::CamFace;
    let s = Section::new(Shape::Rectangular, 80., Some(50.), 3., Some(0.)).unwrap();
    let make = |code, u, x| {
        let q = tube::profile::at(&s, u, u);
        CamPoint {
            p: [300. - x, q.outside[1], q.outside[2]],
            n: q.normal,
            v: q.tool,
            wall: if code == 13 { -1. } else { distance(q.outside, q.inside) },
            ..Default::default()
        }
    };
    let contour = |kind, code, positions: &[[f64; 2]]| {
        let points = positions.iter().map(|&[u, x]| make(code, u, x)).collect::<Vec<CamPoint>>();
        CamContour {
            kind,
            faces: vec![CamFace { kind: code, start: points[0].clone(), points, ..Default::default() }],
            ..Default::default()
        }
    };
    let window =
        contour(1, 10, &[[24., 75.], [40., 75.], [70., 75.], [70., 110.], [40., 110.], [24., 110.], [24., 75.]]);
    let f = windows::opening(&s, &window, 300.).unwrap();
    assert!(f.kind.contour() && tube::contour::crosses_corner(&s, &f));
    let split = contour(3, 13, &[[65., 75.1], [65., 85.], [65., 109.9]]);
    let scrap = windows::split(&s, &split, 300.).unwrap();
    let mut part = TubePart::new("DEMO", 1, "Demo", s.clone(), 300., 1).unwrap();
    part.add_feature(scrap).unwrap();
    part.add_feature(f).unwrap();
    assert!(tube::problems(&part).is_empty());
    let mut work = 10000;
    let m = measure::Measure::compare(300., &split, &tube::cut_path(&part, 0), &mut work).unwrap();
    assert_eq!(m.original_points, 3);
    assert_eq!(m.drawing_points, 2);
    for i in 0..5 {
        let mut wrong = window.clone();
        let pts = &mut wrong.faces[0].points;
        match i {
            0 => {
                pts.remove(1);
            }
            1 => pts[2].v[2] += 0.1,
            2 => pts[4].wall = 0.,
            3 => {
                pts.pop();
            }
            _ => pts[3].laser = 2,
        }
        assert!(windows::opening(&s, &wrong, 300.).is_err(), "mutation {i}");
    }
    for i in 0..5 {
        let mut wrong = split.clone();
        let side = &mut wrong.faces[0];
        match i {
            0 => side.kind = 10,
            1 => side.points[1].p[0] += 20.,
            2 => side.points[1].p[2] += 0.02,
            3 => side.points[1].wall = -2.,
            _ => side.points[1].laser = 2,
        }
        assert!(windows::split(&s, &wrong, 300.).is_err(), "mutation {i}");
    }
}

#[test]
fn curved_entries_do_not_silently_transfer_as_lines_or_block_a_drawing_only_copy() {
    let data = fixture::angle(|xml, _| {
        *xml = xml.replacen("<tipo_faccia>2</tipo_faccia>", "<tipo_faccia>3</tipo_faccia>", 1);
    });
    let result = review(&data, None).unwrap();
    let d = result.drawing.unwrap();
    assert_eq!(d.straight_leads.openings, 1);
    assert!(!d.straight_leads.available());
    assert!(d.straight_leads.measured.is_empty());
    assert!(d.copy("DEMO", 1, "Steel", 1, true, false).unwrap_err().contains("straight lead"));
    assert!(d.part("DEMO", 1, "Steel", 1).unwrap().features[0].lead.is_none());
    let r = &result.verification.native_study.preparation;
    assert!(r.error.is_none());
    assert!(r.process_error.is_some());
    assert!(preparation::Required::parse("process-turn").unwrap().check(r).is_err());
    assert_eq!(r.summary.count("process-blocks"), 0);
}

#[test]
fn opening_breaks_transfer_as_dimensions_without_the_original_chords() {
    for along in [false, true] {
        let bytes = fixture::finishing_angle(along, 5.011, 0.996);
        let r = crate::engine::tubebench::review_paths(&bytes, None, true).unwrap();
        let d = r.drawing.as_ref().unwrap_or_else(|| panic!("{:?}", r.verification.editable_copy.reason));
        let m = &d.finishes;
        assert_eq!((m.openings, m.measured.len(), m.skipped.len()), (1, 1, 0));
        let v = &m.measured[0];
        assert_eq!((v.cut, v.feature, v.spans.join_along), (2, 1, along));
        assert!((v.spans.begin_mm - 5.011).abs() < 1e-7);
        assert!((v.spans.last_mm - 0.996).abs() < 1e-7);
        assert!(d.part("DEMO", 1, "Steel", 1).unwrap().features[0].finish.is_none());
        let p = d.copy("DEMO", 1, "Steel", 1, false, true).unwrap();
        assert_eq!(p.features[0].finish.as_ref(), Some(&v.spans));
        assert!(p.features[0].lead.is_none());
        let study = &r.verification.native_study;
        assert_eq!(study.status, "match", "{:?}", study.error);
        let prep = &study.preparation;
        assert!(prep.span_error.is_none(), "{:?}", prep.span_error);
        assert_eq!(prep.summary.measured_finishes, 1);
        assert_eq!(prep.summary.matching_finishes, 0);
        let c = &prep.cuts[1];
        let extra = c.spans.as_ref().unwrap();
        assert!(extra.measured);
        assert_ne!(extra.points, c.original_points);
        assert!(extra.first_different_line.is_some());
        assert!(!prep.cuts[0].spans.as_ref().unwrap().measured);
        assert!(crate::engine::tubebench::RequiredPreparation::parse("span-blocks").unwrap().check(prep).is_err());
    }
}

#[test]
fn ambiguous_or_unexpected_closing_boundaries_stay_automatic() {
    for bytes in [
        fixture::angle(|_, _| {}),
        fixture::finishing_angle(false, 5.05, 1.),
        fixture::finishing_angle(true, 4.99, 0.9),
    ] {
        let r = crate::engine::tubebench::review(&bytes, None).unwrap();
        let d = r.drawing.unwrap();
        assert!(d.finishes.measured.is_empty());
        assert_eq!(d.finishes.skipped, [1]);
        assert!(d.copy("DEMO", 1, "Steel", 1, false, true).unwrap_err().contains("finishing spans"));
        assert!(d.copy("DEMO", 1, "Steel", 1, true, false).unwrap().features[0].finish.is_none());
    }
}

#[test]
fn joined_marks_keep_vertices_but_refuse_a_gap_or_an_interrupted_stroke() {
    use crate::engine::tubecam::CamFace;
    let s = Section::new(Shape::Channel, 80., Some(50.), 3., None).unwrap();
    let point = |x| CamPoint { p: [x, 0., -25.], v: [0., 0., -1.], n: [0., 0., -1.], ..Default::default() };
    let segment = |x: f64, y: f64| CamFace {
        kind: face::CUT,
        start: point(x),
        points: vec![point(x), point(y)],
        ..Default::default()
    };
    let mut g = CamContour {
        kind: geo::MARK,
        faces: vec![segment(150., 145.), segment(145., 144.998), segment(144.998, 140.)],
        ..Default::default()
    };
    g.faces[0].points[0].laser = 1;
    g.faces[2].points[1].laser = 2;
    let f = feature(&s, &g, 300.).unwrap();
    assert_eq!(f.along, 155.);
    let Kind::Mark { points, joins, .. } = f.kind else { panic!() };
    assert_eq!(points.len(), 4);
    assert!((points[2][0] - 0.002).abs() < 1e-8);
    assert_eq!(joins, MarkJoins::parse("2,3").unwrap());
    let mut changed = g.clone();
    changed.faces[1].points[0].laser = 1;
    assert!(feature(&s, &changed, 300.).unwrap_err().contains("restart"));
    let mut changed = g.clone();
    changed.faces[1].start.p[0] -= 0.001;
    changed.faces[1].points[0].p[0] -= 0.001;
    assert!(feature(&s, &changed, 300.).unwrap_err().contains("gap"));
    g.faces[1].points.pop();
    assert!(feature(&s, &g, 300.).is_err());
}

#[test]
fn short_returns_are_measured_independently_on_an_angle() {
    let rev = review(&fixture::narrow_window(4e-10, -3e-10), None).unwrap();
    let d = rev.drawing.unwrap();
    assert_eq!(d.finishes.measured.len(), 1, "{:?}", d.finishes);
    let r = d.finishes.measured[0].spans.rectangle_reading.unwrap();
    assert!((r.first_mm - 1.5).abs() < 1e-9);
    assert!((r.to_corner_mm - 3.5).abs() < 1e-9);
    assert!((r.from_corner_mm - 0.5).abs() < 1e-9);
    assert!((r.closure_mm - 1.).abs() < 1e-9);
    assert!((r.first_join_mm - 4e-10).abs() < 1e-12);
    assert!((r.last_join_mm + 3e-10).abs() < 1e-12);
    let p = d.copy("Demo", 1, "Demo", 1, true, true).unwrap();
    let f = &p.features[0];
    let spans = f.finish.as_ref().unwrap();
    let s = &p.section;
    assert!(spans.check(f, s).is_ok());
    for delta in [0.1, 1e-6, f64::NAN, f64::INFINITY] {
        let mut bad = spans.clone();
        bad.rectangle_reading.as_mut().unwrap().first_join_mm = delta;
        assert!(bad.check(f, s).is_err());
        let mut bad = spans.clone();
        bad.rectangle_reading.as_mut().unwrap().closure_mm += delta;
        assert!(bad.check(f, s).is_err());
    }
    let mut other = f.clone();
    if let Kind::Rectangle { width, .. } = &mut other.kind {
        *width += 12.
    }
    assert!(spans.check(&other, s).is_err());
    let mut moved = f.clone();
    moved.along += 10.;
    assert!(spans.check(&moved, s).is_ok());
    let mismatch = review(&fixture::narrow_window(2e-7, 0.), None).unwrap().drawing.unwrap();
    assert!(mismatch.finishes.measured.iter().all(|m| m.spans.rectangle_reading.is_none()));
}

#[test]
fn an_angle_compares_the_gauge_field_even_when_the_cut_lines_match() {
    use crate::engine::{tubebench, tubelt8};
    let mut cam = tubelt8::chamfered_angle();
    for change in [0., 0.02] {
        let first = cam.contours[0].faces.iter_mut().find(|f| f.kind == face::CUT).unwrap();
        first.start.wall += change;
        if change > 0. {
            let damaged = review(&tubebench::fixture::demo_cut(&cam), None).unwrap();
            assert!(damaged.drawing.is_none());
            assert!(damaged.verification.editable_copy.reason.unwrap().contains("first point"));
            cam.contours[0].faces.iter_mut().find(|f| f.kind == face::CUT).unwrap().points[0].wall += change;
        }
        let r = review(&tubebench::fixture::demo_cut(&cam), None).unwrap();
        assert!(r.drawing.is_some(), "{:?}", r.verification.editable_copy.reason);
        let data = serde_json::to_value(r.verification.native_study).unwrap();
        let cut = &data["preparation"]["cuts"][0];
        let gauge = &cut["spans"]["contacts"]["depths"];
        assert_eq!(gauge["status"], if change == 0. { "match" } else { "different" }, "{}", cut["spans"]["contacts"]);
        if change > 0. {
            assert_eq!(gauge["first_difference"], 1);
        }
    }
}

#[test]
fn a_half_gauge_requires_every_reading_on_the_wrapped_mark() {
    for changed in [false, true] {
        let result = review(&fixture::mark_gauge(0.0013, true, changed), None).unwrap();
        assert!(result.drawing.is_some(), "{:?}, changed={changed}", result.verification.editable_copy.reason);
        let d = result.drawing.as_ref().unwrap();
        let reading = &d.mark_heights.measured[0];
        assert_eq!(reading.heights.half_gauge, !changed);
        let data = serde_json::to_value(result.verification.native_study).unwrap();
        let cut = &data["preparation"]["cuts"][1];
        assert_ne!(cut["contacts"]["depths"]["status"], "match");
        assert_eq!(cut["spans"]["contacts"]["depths"]["status"], if changed { "different" } else { "match" }, "{cut}");
    }
}

#[test]
fn a_wrapped_mark_measures_the_chord_once_and_keeps_the_ordinary_drawing_nominal() {
    let result = review(&fixture::wrapped_mark(0.0013), None).unwrap();
    assert!(result.verification.editable_copy.available, "{:?}", result.verification.editable_copy);
    let d = result.drawing.unwrap();
    assert_eq!(d.mark_heights.wrapped, 1);
    assert!(d.mark_heights.skipped.is_empty(), "{:?}", d.mark_heights.skipped);
    let [measurement] = d.mark_heights.measured.as_slice() else { panic!() };
    assert_eq!((measurement.feature, measurement.cut), (1, 2));
    assert!(measurement.heights.chord_start);
    let offsets = &measurement.heights.measured.as_ref().unwrap().offsets;
    assert_eq!(offsets.len(), 1);
    assert_eq!(offsets[0].point, 3);
    assert!((offsets[0].offset_mm - 0.0013).abs() < 1e-12);
    let mut p = d.part("DEMO", 1, "Steel", 1).unwrap();
    let nominal = tube::cut_path(&p, 0);
    let radial = |q: &tube::CutPoint| q.p[1].hypot(q.p[2]);
    assert!(nominal.iter().all(|q| (radial(q) - 25.).abs() < 1e-9));
    d.mark_heights.apply(&mut p).unwrap();
    let new = tube::cut_path(&p, 0);
    assert_eq!(new.len(), 6);
    assert_eq!(new.first(), new.last());
    assert!((radial(&new[0]) - (625. - 0.0625f64).sqrt()).abs() < 1e-9);
    assert!((radial(&new[2]) - 25.0013).abs() < 1e-9);
    let paths = tube::mark_paths(&p.section, &p.features[0]).unwrap();
    assert_eq!(paths.len(), 3);
    assert_eq!(paths[0].last(), paths[1].first());
    assert_eq!(paths[1].last(), paths[2].first());
    assert_eq!(paths[0].first(), paths[2].last());
    assert!(new.iter().zip(&nominal).all(|(a, b)| a.tool == b.tool && a.normal == b.normal));
    let prep = &result.verification.native_study.preparation;
    assert!(!prep.cuts.is_empty(), "{:?}", result.verification.native_study.error);
    assert_eq!(prep.summary.measured_marks, 1);
    assert_eq!((prep.summary.mark_offsets, prep.summary.chord_starts), (1, 1));
    assert!(prep.cuts[1].spans.as_ref().unwrap().mark_heights);
    let other = review(&fixture::wrapped_mark(-0.003), None).unwrap().drawing.unwrap();
    assert_eq!(other.mark_heights.skipped.len(), 1);
    assert!(other.mark_heights.measured.is_empty());
    assert!(other.mark_heights.apply(&mut p).is_err());
}

#[test]
fn a_measured_window_needs_both_straights_and_the_true_last_drawing_edge() {
    use crate::engine::tubecam::CamFace;
    let s = Section::with_radii(Shape::Channel, 100., Some(60.), 4., Some(0.), Some(0.), Some(0.)).unwrap();
    let f = Feature {
        on: On::Face(s.shape.faces()[0]),
        kind: Kind::Contour { points: vec![[-12., 0.], [12., 0.], [12., -160.], [-12., -160.], [-12., 0.]] },
        along: 140.,
        across: 0.,
        lead: None,
        entry_angle: None,
        tabs: None,
        finish: None,
    };
    let q = |x: f64, d: f64| {
        let path = tube::contour::drawing(&s, &f);
        let (mut pt, normal) = {
            let pos = [path[0][0] + x, path[0][1] + d];
            let v = tube::contour::sampler(&s, &f)(pos, pos[1]);
            (v.cut.p, v.cut.normal)
        };
        pt[0] = 360. - pt[0];
        CamPoint { p: pt, v: normal, n: normal, wall: 4., ..Default::default() }
    };
    let span = |a: CamPoint, b: CamPoint| CamFace {
        kind: face::CUT,
        flat: true,
        start: a.clone(),
        points: vec![a, b],
        ..Default::default()
    };
    let end = q(0., 0.);
    let a = q(0., 5.0004);
    let b = q(0., 1.0002);
    let g = CamContour {
        kind: geo::CLOSED,
        faces: vec![
            span(end.clone(), q(15., 0.)),
            span(q(0., 15.), a.clone()),
            span(a.clone(), b.clone()),
            span(b.clone(), end),
        ],
        ..Default::default()
    };
    let result = windows::finish(&s, &g, &f, 360.).unwrap();
    assert!((result.begin_mm - 5.0004).abs() < 1e-10 && (result.last_mm - 1.0002).abs() < 1e-10);
    for k in 0..9 {
        let mut bad = g.clone();
        let mut path = f.clone();
        match k {
            0 => bad.faces[1].points[1].p[0] += 0.04,
            1 => bad.faces[2].points.push(b.clone()),
            2 => bad.faces[2].flat = false,
            3 => bad.faces[3].start.p[0] += 0.01,
            4 => bad.faces[3].points[1].v[0] += 0.2,
            5 => bad.faces[3].points[1].wall = 3.,
            6 => bad.faces[3].points[1].p[0] += 0.01,
            7 => {
                if let Kind::Contour { points } = &mut path.kind {
                    points[3][0] += 1.
                }
            }
            _ => bad.faces[2].points[1].p[0] += 0.1,
        }
        assert!(windows::finish(&s, &bad, &path, 360.).is_none(), "{k}");
    }
}

#[test]
fn copy_an_open_window_only_if_both_walls_and_every_turn_agree() {
    use crate::engine::tubecam::CamFace;
    for shape in [Shape::Channel, Shape::Angle, Shape::AngleMirrored, Shape::CChannel, Shape::CChannelMirrored] {
        for (corner, root) in [(0., 0.), (0., 7.), (8., 4.), (3., 5.)] {
            let s = Section::with_radii(shape, 100., Some(60.), 4., Some(corner), Some(root), Some(1.)).unwrap();
            let d = s.heel_pitch().unwrap() * (shape.faces().len() - 1) as f64;
            let mut p = TubePart::new("DEMO", 1, "Demo", s.clone(), 300., 1).unwrap();
            p.add_feature(Feature {
                on: On::Face(shape.faces()[0]),
                kind: Kind::Contour { points: vec![[-12., 0.], [11., 0.], [12., -d], [-12., -d], [-12., 0.]] },
                along: 120.,
                across: 0.,
                finish: None,
                lead: None,
                tabs: None,
                entry_angle: None,
            })
            .unwrap();
            let wall = s.inside();
            let path = tube::cut_path(&p, 0);
            let points = path
                .iter()
                .map(|q| CamPoint {
                    p: [300. - q.p[0], q.p[1], q.p[2]],
                    n: q.normal,
                    v: q.tool,
                    wall: wall.travel(q.p, q.tool).unwrap().through_mm,
                    ..Default::default()
                })
                .collect::<Vec<_>>();
            let side = CamFace {
                kind: face::CUT,
                start: points[0].clone(),
                xmin: 168.,
                xmax: 192.,
                len: points.windows(2).map(|w| distance(w[0].p, w[1].p)).sum(),
                points,
                ..Default::default()
            };
            let mut g = CamContour { kind: geo::CLOSED, faces: vec![side], ..Default::default() };
            let f = windows::opening(&s, &g, 300.).unwrap();
            assert!(tube::contour::crosses_corner(&s, &f));
            p.features[0] = f;
            assert!(tube::problems(&p).is_empty());
            let redraw = tube::cut_path(&p, 0);
            assert_eq!(redraw.len(), path.len());
            for (a, b) in path.iter().zip(&redraw) {
                assert!(
                    distance(a.p, b.p) < 1e-7 && distance(a.normal, b.normal) < 1e-7 && distance(a.tool, b.tool) < 1e-7
                );
            }
            for i in 0..6 {
                let mut bad = g.clone();
                let side = &mut bad.faces[0];
                let m = side.points.len() / 4;
                match i {
                    0 => side.points[m].wall += 0.02,
                    1 => side.points[m].n[1] += 0.01,
                    2 => side.points[m].v[2] += 0.01,
                    3 => side.xmin += 0.02,
                    4 => side.len -= 0.03,
                    _ => side.start.p[0] += 0.02,
                }
                assert!(windows::opening(&s, &bad, 300.).is_err());
            }
            let side = &mut g.faces[0];
            let len = side.points.len();
            side.points.drain(2..len / 2 - 1);
            side.len = side.points.windows(2).map(|w| distance(w[0].p, w[1].p)).sum();
            assert!(windows::opening(&s, &g, 300.).unwrap_err().contains("skips"));
        }
    }
}
