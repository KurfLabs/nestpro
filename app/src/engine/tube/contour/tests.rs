use super::super::{EndProfile, Skin, cut_path, mesh as body, problems, unrolled};
use super::*;
const BOX: &str = "-18,-18 18,-18 18,12 -18,12 -18,-18";

fn part(shape: Shape, r: Option<f64>) -> TubePart {
    TubePart::new("DEMO", 1, "Steel", Section::new(shape, 80., Some(50.), 3., r).unwrap(), 250., 2).unwrap()
}
fn window(on: On, along: f64, across: f64, path: &str) -> Feature {
    Feature {
        kind: Kind::Contour { points: parse(path).unwrap() },
        on,
        along,
        across,
        finish: None,
        lead: None,
        entry_angle: None,
        tabs: None,
    }
}

#[test]
fn a_skew_window_must_be_one_simple_closed_stroke() {
    for p in [
        "",
        "0,0 20,5 0,0",
        "0,0 1,0 1,1 0.1,0",
        "0,0 12,5 0,5 12,0 0,0",
        "0,0 10,5 4,2 10,20 0,0",
        "0,0 0,0 4,2 10,20 0,0",
        "0,0 0,10 12,4 0,2 0,0",
        "NaN,0 0,1 1,0 NaN,0",
    ] {
        assert!(parse(p).is_err(), "{p}");
    }
    assert!(parse("0,0 16,1 15,12 0,12 0,0").is_ok());
    let mut p = part(Shape::Rectangular, Some(0.));
    assert!(p.add_feature(window(On::Face(Face::Top), 100., 0., "0,0 11,0 0,260 0,0")).is_err());
    let mut f = window(On::Face(Face::Top), 100., 0., BOX);
    f.tabs = Some(super::super::Tabs { positions: vec![], count: 1, optional: false, width: 2., position: 50. });
    assert!(p.add_feature(f).is_err());
}

#[test]
fn a_corner_opening_has_one_cut_two_visible_faces_and_no_extra_edge() {
    for r in [0., 6.] {
        let mut p = part(Shape::Rectangular, Some(r));
        p.add_feature(window(On::Face(Face::Top), 100., -34., BOX)).unwrap();
        let s = &p.section;
        assert!(problems(&p).is_empty());
        let path = cut_path(&p, 0);
        assert_eq!(path.first().unwrap().p, path.last().unwrap().p);
        assert!(path.iter().any(|q| q.normal == Face::Side.normal()));
        assert!(path.iter().any(|q| q.normal == Face::Top.normal()));
        if r == 0. {
            let pivots = path.windows(2).filter(|q| dist(q[0].normal, q[1].normal) > 1.).collect::<Vec<_>>();
            assert_eq!(pivots.len(), 2);
            for q in pivots {
                assert!(dist(q[0].p, q[1].p) < 1e-8 && dist(q[0].tool, q[1].tool) < 1e-8);
                assert!((q[0].tool[2] - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-8);
            }
        }
        let mut total = 0.;
        for b in unrolled(&p) {
            if b.name == "Top" || b.name == "Side" {
                assert!(!b.patches.is_empty());
                for (_, chain) in b.features {
                    assert_ne!(chain.first(), chain.last());
                    for pair in chain.windows(2) {
                        assert!(pair[0][1] != pair[1][1] || pair[0][1] > b.lo + EPS && pair[0][1] < b.hi - EPS);
                        total += length(pair[0], pair[1])
                    }
                }
            } else {
                assert!(b.features.is_empty() && b.patches.is_empty())
            }
        }
        assert!((total - (132. - std::f64::consts::PI * r)).abs() < 1e-6);
        let holes = body(&p).into_iter().filter(|t| t.skin == Skin::Hole).collect::<Vec<_>>();
        assert!(holes.iter().any(|t| t.n[1] < -0.99));
        assert!(holes.iter().any(|t| t.n[2] > 0.99));
        for t in holes {
            for point in t.p {
                let u = profile::station(s, [point[1], point[2]]);
                assert!((22. - EPS..=52. + EPS).contains(&u));
            }
        }
    }
}

#[test]
fn a_scratch_a_hole_and_a_shoulder_can_come_from_another_face() {
    let mut p = part(Shape::Rectangular, Some(0.));
    p.add_feature(window(On::Face(Face::Top), 100., -34., BOX)).unwrap();
    p.add_feature(Feature {
        kind: Kind::Hole { diameter: 4. },
        on: On::Face(Face::Side),
        along: 100.,
        across: 18.,
        lead: None,
        finish: None,
        entry_angle: None,
        tabs: None,
    })
    .unwrap();
    assert!(problems(&p).iter().any(|v| v.rule == "TU108"));
    p.features[1].kind = Kind::Mark { joins: Default::default(), heights: Default::default(), points: vec![[-22., 0.], [22., 0.]] };
    assert!(problems(&p).iter().any(|v| v.rule == "TU108"));
    p.features[1].across = 0.;
    assert!(problems(&p).is_empty());
    p.set_end(false, EndProfile::parse(&p.section, "0,0 43,0 45,81 47,0 end,0").unwrap()).unwrap();
    assert!(problems(&p).iter().any(|v| v.rule == "TU7" && v.feature == 0));
    let mut seam = part(Shape::Square, Some(0.));
    seam.add_feature(window(On::Face(Face::Top), 100., 35., BOX)).unwrap();
    seam.add_feature(window(On::Face(Face::OtherSide), 100., -32., BOX)).unwrap();
    assert!(problems(&seam).iter().any(|v| v.rule == "TU108"));
}

#[test]
fn a_scrap_split_is_open_inside_one_window_and_must_stay_with_it() {
    let mut p = part(Shape::Rectangular, Some(0.));
    p.add_feature(window(On::Face(Face::Top), 100., -34., BOX)).unwrap();
    for (face, across, gap) in [
        (Face::OtherSide, 0., 1.),
        (Face::Side, 0., 1.),
        (Face::Top, -22., 1.),
        (Face::Top, -34., 0.),
        (Face::Top, -34., 16.),
    ] {
        assert!(p.split_scrap(0, face, across, gap).is_err());
        assert_eq!(p.features.len(), 1);
    }
    p.split_scrap(0, Face::Side, 19., 0.1).unwrap();
    assert_eq!(cut_path(&p, 0).len(), 2);
    assert_eq!(p.features[0].kind, Kind::ScrapSplit { length: 35.8 });
    assert!(problems(&p).is_empty());
    assert!(!p.features[0].kind.closed());
    assert!(p.split_scrap(1, Face::Side, 19., 0.1).is_err());
    p.features[1].along += 1.;
    assert!(problems(&p).iter().any(|v| v.rule == "TU112"));
    p.features.swap(0, 1);
    assert!(problems(&p).iter().any(|v| v.rule == "TU112"));
}

#[test]
fn flat_contours_on_angle_and_channel_stay_clear_of_the_root_and_toe() {
    for shape in [Shape::Angle, Shape::Channel, Shape::CChannel, Shape::AngleMirrored, Shape::CChannelMirrored] {
        let mut p = part(shape, None);
        let face = shape.faces()[0];
        p.add_feature(window(On::Face(face), 100., 0., "-10,0 6,-7 5,7 -7,4 -10,0")).unwrap();
        assert!(problems(&p).is_empty());
        assert!(cut_path(&p, 0).iter().all(|q| q.normal == face.normal()));
        assert!(body(&p).iter().any(|t| t.skin == Skin::InsideHole));
        p.features[0].across = 40.;
        assert!(problems(&p).iter().any(|v| v.rule == "TU36"));
    }
}

const OPEN_STOCK: [Shape; 5] =
    [Shape::Angle, Shape::AngleMirrored, Shape::Channel, Shape::CChannel, Shape::CChannelMirrored];
fn across_heels(shape: Shape, r: f64, root: f64, toe: f64) -> TubePart {
    let s = Section::with_radii(shape, 100., Some(60.), 4., Some(r), Some(root), Some(toe)).unwrap();
    let pitch = 80. - 2. * r + std::f64::consts::FRAC_PI_2 * r;
    let d = (shape.faces().len() - 1) as f64 * pitch;
    let mut p = TubePart::new("DEMO", 1, "Steel", s, 250., 1).unwrap();
    p.add_feature(window(On::Face(shape.faces()[0]), 110., 0., &format!("-12,0 12,0 12,-{d} -12,-{d} -12,0"))).unwrap();
    p
}

#[test]
fn one_window_crosses_every_heel_and_reaches_the_root_from_either_hand() {
    for shape in OPEN_STOCK {
        for (r, root, toe) in [(0., 0., 0.), (8., 4., 1.), (2., 6., 2.), (0., 8., 3.)] {
            let p = across_heels(shape, r, root, toe);
            let (s, f) = (&p.section, &p.features[0]);
            assert!(problems(&p).is_empty(), "{:?}", problems(&p));
            assert!(crosses_corner(s, f));
            let cut = cut_path(&p, 0);
            assert_eq!(cut.first().unwrap().p, cut.last().unwrap().p);
            let faces = shape.faces();
            for &face in faces {
                assert!(cut.iter().any(|q| q.normal == face.normal()))
            }
            let wall = s.inside();
            for [a, b] in spans(s, f) {
                let mid = 0.5 * (a[1] + b[1]);
                for k in 0..=4 {
                    let t = k as f64 * 0.25;
                    let u = a[1] + t * (b[1] - a[1]);
                    let v = heel::inside_station(s, u);
                    assert!((u - heel::outside_station(s, v)).abs() < 1e-7);
                    let q = sampler(s, f)([110., u], mid);
                    let through = wall.travel(q.cut.p, q.cut.tool).unwrap().through_mm;
                    assert!((through - q.wall).abs() < 1e-6, "{shape:?} {r} {root} {u} {through} {}", q.wall);
                    assert!(q.wall >= s.wall - 1e-7);
                    if r == 8. {
                        assert!((through - 4.).abs() < 1e-6)
                    }
                }
            }
            let mut total = 0.;
            for band in unrolled(&p) {
                assert!(!band.patches.is_empty());
                for (_, chain) in band.features {
                    assert_ne!(chain.first(), chain.last());
                    total += chain.windows(2).map(|w| length(w[0], w[1])).sum::<f64>();
                }
            }
            assert!((total - 48. - 2. * (faces.len() - 1) as f64 * (80. - 2. * r)).abs() < 1e-6, "{shape:?} {total}");
            assert!(body(&p).iter().any(|q| q.skin == Skin::InsideHole));
        }
    }
}

#[test]
fn heel_windows_have_two_free_edges_and_a_split_can_be_on_a_different_flat() {
    for shape in OPEN_STOCK {
        let mut p = across_heels(shape, 2., 6., 2.);
        let faces = shape.faces();
        let original = p.features[0].clone();
        let low = original.kind.limits()[0][1];
        for (i, edge) in
            [(0., p.section.half_span(faces[0]) - 2.), (low, low + 2. - p.section.half_span(*faces.last().unwrap()))]
        {
            if let Kind::Contour { points } = &mut p.features[0].kind {
                for point in points.iter_mut().filter(|q| q[1] == i) {
                    point[1] = edge
                }
            }
            assert!(problems(&p).iter().any(|v| v.rule == "TU357"), "{shape:?} {edge} {:?}", problems(&p));
            p.features[0] = original.clone();
        }
        let last = *faces.last().unwrap();
        let mut q = window(On::Face(last), 110., 6., BOX);
        q.kind = Kind::Hole { diameter: 4. };
        p.features.push(q);
        assert!(problems(&p).iter().any(|v| v.rule == "TU108"));
        p.features[1].kind = Kind::Mark { joins: Default::default(), heights: Default::default(), points: vec![[-18., 0.], [18., 0.]] };
        assert!(problems(&p).iter().any(|v| v.rule == "TU108"));
        p.features.pop();
        assert!(p.split_scrap(0, last, -10., 0.1).is_err());
        p.split_scrap(0, last, 10., 0.1).unwrap();
        assert!(problems(&p).is_empty());
        assert_eq!(p.features[0].on, On::Face(last));
        if faces.len() == 3 {
            let mut q = across_heels(shape, 2., 6., 2.);
            q.split_scrap(0, faces[1], 0., 0.1).unwrap();
            assert!(problems(&q).is_empty());
        }
    }
}

#[test]
fn both_ends_are_checked_along_the_full_span_of_a_window() {
    for shape in OPEN_STOCK {
        for right in [false, true] {
            let mut p = across_heels(shape, 2., 6., 2.);
            let k = usize::from(right);
            let err = |p: &TubePart| problems(p).iter().any(|v| v.rule == "TU7");
            let face = shape.faces()[0];
            let at = |x| if right { 250. - x } else { x };
            p.features[0].along = at(16.);
            assert!(!err(&p));
            p.features[0].along = at(15.99);
            assert!(err(&p));
            p.ends[k].set_cope(&p.section, face, Some(26.), Some(12.), Some(3.)).unwrap();
            p.features[0].along = at(40.);
            assert!(err(&p));
            p.features[0].along = at(43.);
            assert!(!err(&p), "{shape:?} {:?}", problems(&p));
            p.ends[k] = Default::default();
            p.ends[k].top = 25.;
            p.ends[k].side = -17.;
            p.features[0].along = at(17.);
            assert!(err(&p), "{shape:?} {right}");
            p.features[0].along = at(110.);
            assert!(!err(&p));
        }
    }
}

#[test]
fn a_flat_hole_can_reach_the_inside_only_of_a_bent_window() {
    let mut p = across_heels(Shape::Angle, 0., 0., 0.);
    let on = On::Face(Face::Side);
    p.features[0] = window(on, 110., 0., "-12,-29.5 12,-29.5 12,-60 -12,-60 -12,-29.5");
    let mut q = window(on, 110., -21., BOX);
    q.kind = Kind::Hole { diameter: 8. };
    p.add_feature(q).unwrap();
    let v = p.web_check().unwrap().closest.unwrap();
    assert!((v.outside_mm - 4.5).abs() < 1e-6);
    assert!((v.inside_mm - 5. / 6.).abs() < 1e-6);
    assert!(problems(&p).is_empty(), "{:?}", problems(&p));
    p.set_min_web(1.).unwrap();
    assert!(problems(&p).iter().any(|q| q.rule == "TU330"));
    p.set_min_web(0.).unwrap();
    p.features[0] = window(on, 110., 0., "-12,-26.5 12,-26.5 12,-60 -12,-60 -12,-26.5");
    assert!(problems(&p).iter().any(|q| q.rule == "TU108"));
}

#[test]
fn turning_the_section_keeps_every_contact_and_the_waste_split() {
    use super::super::Roll;
    for shape in OPEN_STOCK {
        let mut p = across_heels(shape, 2., 6., 2.);
        p.split_scrap(0, *shape.faces().last().unwrap(), 9., 0.1).unwrap();
        for &to in shape.presentations().iter().filter(|&&s| s != shape) {
            let q = Roll::new(shape, to).unwrap().apply(&p).unwrap();
            assert!(problems(&q).is_empty());
            let angle = to.faces()[0].angle() - shape.faces()[0].angle();
            let (sin, cos) = angle.to_radians().sin_cos();
            let turn = |[x, y, z]: [f64; 3]| [x, y * cos - z * sin, y * sin + z * cos];
            for k in [0, 1] {
                let a = cut_path(&p, k);
                let b = cut_path(&q, k);
                assert_eq!(a.len(), b.len());
                for (u, v) in a.iter().zip(b.iter()) {
                    assert!(
                        dist(turn(u.p), v.p) < 1e-7
                            && dist(turn(u.tool), v.tool) < 1e-7
                            && dist(turn(u.normal), v.normal) < 1e-7
                    );
                }
            }
        }
    }
}

#[test]
fn a_shoulder_between_the_skew_edges_vertices_counts_against_the_web() {
    for right in [false, true] {
        let mut p = across_heels(Shape::Angle, 2., 6., 2.);
        let on = On::Face(Face::Side);
        p.features[0] = if right {
            window(on, 210., 0., "0,-17 -22,-17 -10,-65 20,-65 0,-17")
        } else {
            window(on, 40., 0., "0,-17 22,-17 10,-65 -20,-65 0,-17")
        };
        let end = &mut p.ends[usize::from(right)];
        end.set_cope(&p.section, Face::Side, Some(26.), Some(12.), None).unwrap();
        assert!(problems(&p).iter().any(|q| q.rule == "TU7"));
        p.features[0].along += if right { -8. } else { 8. };
        assert!(problems(&p).is_empty());
    }
}
