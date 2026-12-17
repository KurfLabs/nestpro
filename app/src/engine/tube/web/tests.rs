use super::super::{Face, Feature, Kind, On, Section, Shape, TubePart, move_feature, problems};
use super::WebPair;
use std::f64::consts::{FRAC_PI_2, PI};

fn tube(s: Section) -> TubePart {
    TubePart::new("DEMO", 1, "Steel", s, 400., 1).unwrap()
}
fn cut(on: On, along: f64, across: f64, kind: Kind) -> Feature {
    Feature { kind, on, along, across, finish: None, lead: None, entry_angle: None, tabs: None }
}
fn hole(on: On, x: f64, y: f64, d: f64) -> Feature {
    cut(on, x, y, Kind::Hole { diameter: d })
}
fn closest(p: &TubePart) -> WebPair {
    p.web_check().unwrap().closest.unwrap()
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 0.000001, "{a} vs {b}")
}
fn round() -> TubePart {
    tube(Section::new(Shape::Round, 60., None, 3., None).unwrap())
}

#[test]
fn equality_is_allowed_and_marks_and_scrap_do_not_consume_the_web() {
    let mut p = tube(Section::new(Shape::Rectangular, 100., Some(50.), 4., None).unwrap());
    let top = On::Face(Face::Top);
    p.add_feature(hole(top, 80., 0., 10.)).unwrap();
    p.add_feature(cut(top, 90., 24., Kind::Mark { points: vec![[0., 0.], [3., 0.]], joins: Default::default(), heights: Default::default() }))
        .unwrap();
    p.add_feature(hole(top, 90., 10., 14.)).unwrap();
    p.split_scrap(2, Face::Top, 10., 2.).unwrap();
    let gap = 200_f64.sqrt() - 12.;
    let c = closest(&p);
    assert_eq!((c.first, c.second), (1, 4));
    near(c.outside_mm, gap);
    near(c.inside_mm, gap);
    p.set_min_web(gap).unwrap();
    assert_eq!(p.web_check().unwrap().below_minimum, 0);
    p.set_min_web(gap + 0.00001).unwrap();
    assert_eq!(p.web_check().unwrap().below_minimum, 1);
    assert!(problems(&p).iter().any(|v| v.rule == "TU330" && v.feature == 3));
    assert!(p.set_min_web(-1.).is_err());
    assert!(p.set_min_web(f64::NAN).is_err());
    p.set_min_web(0.).unwrap();
    assert_eq!(p.min_web, None);
    assert!(!problems(&p).iter().any(|v| v.rule == "TU330"));
}

#[test]
fn a_channel_has_two_free_edges_and_two_real_heels() {
    for shape in Shape::ALL.into_iter().filter(|s| s.is_open()) {
        let s = Section::with_radii(shape, 100., Some(60.), 4., Some(2.), Some(6.), Some(2.)).unwrap();
        let faces = shape.faces();
        let mut p = tube(s);
        let (first, second) = (faces[0], faces[1]);
        let a = p.section.half_span(first);
        let b = p.section.half_span(second);
        p.add_feature(hole(On::Face(first), 100., -a + 16., 8.)).unwrap();
        p.add_feature(hole(On::Face(second), 100., b - 16., 8.)).unwrap();
        let c = closest(&p);
        near(c.outside_mm, 2. * (16. - 2.) + FRAC_PI_2 * 2. - 8.);
        near(c.inside_mm, 2. * (16. - 4. - 6.) + FRAC_PI_2 * 6. - 8.);
        assert_eq!(c.surface(), "inside");
        if faces.len() == 3 {
            let last = faces[2];
            p.features.clear();
            p.add_feature(hole(On::Face(first), 100., a - 8., 8.)).unwrap();
            p.add_feature(hole(On::Face(last), 100., -a + 8., 8.)).unwrap();
            let c = closest(&p);
            near(c.outside_mm, 4. * a + 2. * b - 8. + PI * 2. - 24.);
            near(c.inside_mm, 4. * a + 2. * b - 40. + PI * 6. - 24.);
            assert!(c.gap() > 100.);
        }
    }
}

#[test]
fn either_wall_can_set_the_gap_on_round_tube_including_a_lap() {
    let mut p = round();
    p.add_feature(hole(On::Around(350.), 100., 0., 6.)).unwrap();
    p.add_feature(hole(On::Around(10.), 100., 0., 6.)).unwrap();
    let c = closest(&p);
    near(c.outside_mm, 30. * 20_f64.to_radians() - 6.);
    near(c.inside_mm, 0.9 * c.outside_mm);
    p.features[1] = hole(On::Projected(10.), 100., 0., 6.);
    let c = closest(&p);
    near(c.outside_mm, 30. * (20_f64.to_radians() - (3. / 30_f64).asin()) - 3.);
    near(c.inside_mm, 27. * (20_f64.to_radians() - (3. / 27_f64).asin()) - 2.7);
    p.features[0] = hole(On::Projected(0.), 100., 16., 6.);
    p.features[1] = hole(On::Projected(0.), 100., 4., 6.);
    let c = closest(&p);
    near(c.outside_mm, 30. * ((13. / 30_f64).asin() - (7. / 30_f64).asin()));
    near(c.inside_mm, 27. * ((13. / 27_f64).asin() - (7. / 27_f64).asin()));
    assert_eq!(c.surface(), "outside");
    p.features[0].across = 24.;
    assert!(p.web_check().unwrap_err().contains("bore"));
}

fn window(face: Face, u0: f64, u1: f64) -> Feature {
    cut(
        On::Face(face),
        100.,
        0.,
        Kind::Contour { points: vec![[-10., -u0], [-10., -u1], [10., -u1], [10., -u0], [-10., -u0]] },
    )
}

#[test]
fn two_parts_of_a_box_bend_have_less_material_on_the_inner_wall() {
    for (r, a, b, expected) in [(6., 36., 38., 1.), (0., 42., 44., 2. / 3.)] {
        let mut p = tube(Section::new(Shape::Rectangular, 80., Some(50.), 3., Some(r)).unwrap());
        let q = p.section.perimeter() / 4.;
        p.add_feature(window(Face::Top, 22., a)).unwrap();
        p.add_feature(window(Face::Side, b - q, 51. - q)).unwrap();
        let c = closest(&p);
        near(c.outside_mm, 2.);
        near(c.inside_mm, expected);
        p.set_min_web(1.5).unwrap();
        assert!(problems(&p).iter().any(|v| v.rule == "TU330"));
        move_feature(&mut p, 0, 1).unwrap();
        near(closest(&p).gap(), expected);
        p.features[1] = window(Face::Top, 22., b + 1.);
        near(closest(&p).gap(), 0.);
    }
}

#[test]
fn taking_the_nearest_copy_handles_windows_across_the_top() {
    let mut p = tube(Section::new(Shape::Square, 100., None, 5., Some(10.)).unwrap());
    let q = p.section.perimeter() / 4.;
    p.add_feature(window(Face::OtherSide, q - 46., q - 1.)).unwrap();
    p.add_feature(window(Face::Top, 1., 16.)).unwrap();
    let c = closest(&p);
    near(c.inside_mm, 2.);
    near(c.outside_mm, 2.);
    p.features[0] = window(Face::OtherSide, q - 46., q + 1.);
    near(closest(&p).gap(), 0.);
}

#[test]
fn rounded_windows_oblique_slots_and_contained_cuts_use_real_edges() {
    let mut p = tube(Section::new(Shape::Angle, 100., Some(55.), 3., None).unwrap());
    let face = On::Face(Face::Bottom);
    p.add_feature(cut(face, 100., 0., Kind::Rectangle { width: 30., height: 20., corner: 4. })).unwrap();
    p.add_feature(cut(face, 121., 16., Kind::Slot { length: 14., width: 6., angle: 45. })).unwrap();
    near(closest(&p).gap(), 200_f64.sqrt() - 11.);
    p.features[1] = hole(face, 100., 0., 6.);
    near(closest(&p).gap(), 0.);
    p.features[1] = hole(face, 115., 0., 5.);
    near(closest(&p).gap(), 0.);
    p.features[1] = hole(face, 118., 0., 6.);
    near(closest(&p).gap(), 0.);
}

#[test]
fn report_follows_order_and_keeps_a_representative_for_each_bad_opening() {
    let mut p = round();
    assert_eq!(p.web_check().unwrap().pairs, 0);
    for x in [250., 90., 106., 100., 196., 208.] {
        p.add_feature(hole(On::Around(30.), x, 0., 4.)).unwrap();
    }
    p.set_min_web(13.).unwrap();
    let check = p.web_check().unwrap();
    assert_eq!(check.pairs, 15);
    assert_eq!(check.below_minimum, 4);
    near(check.closest.unwrap().gap(), 2.);
    assert_eq!(check.conflicts.iter().map(|q| (q.first, q.second)).collect::<Vec<_>>(), vec![(2, 4), (3, 4), (5, 6)]);
    assert_eq!(serde_json::from_value::<TubePart>(serde_json::to_value(&p).unwrap()).unwrap(), p);
    let mut old = serde_json::to_value(&p).unwrap();
    old.as_object_mut().unwrap().remove("min_web");
    let q = serde_json::from_value::<TubePart>(old).unwrap();
    assert_eq!(q.min_web, None);
    assert_eq!(q.web_check().unwrap().below_minimum, 0);
}

#[test]
fn a_tangent_does_not_open_a_crack_in_an_otherwise_closed_outline() {
    for angle in [0., 1.7, 5.5, 45., 180., 359.8] {
        for corner in [0., 3.2, 4.] {
            let mut p = round();
            p.add_feature(cut(On::Around(angle), 90., 0., Kind::Rectangle { width: 16., height: 8., corner })).unwrap();
            p.add_feature(hole(On::Around(angle), 113., 0., 12.)).unwrap();
            let pair = closest(&p);
            near(pair.outside_mm, 9.);
            near(pair.inside_mm, 9.);
        }
    }
}
