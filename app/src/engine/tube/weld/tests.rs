use super::super::{Kind, MarkJoins};
use super::*;
fn sample(s: Shape) -> TubePart {
    let section = Section::new(s, 80., Some(50.), 4., None).unwrap();
    TubePart::new("DEMO", 1, "Steel", section, 300., 1).unwrap()
}
fn hole(on: On, across: f64, d: f64) -> Feature {
    Feature {
        on,
        along: 100.,
        across,
        kind: Kind::Hole { diameter: d },
        tabs: None,
        lead: None,
        entry_angle: None,
        finish: None,
    }
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} vs {b}")
}
#[test]
fn only_a_common_flat_can_take_a_box_weld() {
    let mut p = sample(Shape::Rectangular);
    for across in [-32., 32.] {
        let w = Weld::new(&p.section, On::Face(Face::Top), across, 5.).unwrap();
        assert_ne!(w.key(), Weld::new(&p.section, On::Face(Face::Bottom), across, 0.).unwrap().key());
    }
    for (on, across, c) in
        [(On::Face(Face::Side), 17.001, 0.), (On::Around(0.), 0., 1.), (On::Face(Face::Top), 0., -1.)]
    {
        assert!(Weld::new(&p.section, on, across, c).is_err())
    }
    p.add_feature(hole(On::Face(Face::Side), -10., 8.)).unwrap();
    p.weld = Some(Weld::new(&p.section, On::Face(Face::Side), -2., 4.).unwrap());
    let report = p.weld_check().unwrap().unwrap();
    near(report.closest.unwrap().gap(), 4.);
    assert!(report.conflicts.is_empty());
    assert!(sample(Shape::Channel).suggest_weld(0.).is_err());
}
#[test]
fn projected_opening_crosses_the_weld_between_the_two_surfaces() {
    let mut p = sample(Shape::Round);
    p.add_feature(hole(On::Projected(0.), 30., 1.)).unwrap();
    let angle = -(30. / 38_f64).asin().to_degrees();
    p.weld = Some(Weld::new(&p.section, On::Around(angle), 0., 0.3).unwrap());
    let r = p.weld_check().unwrap().unwrap();
    let g = r.closest.unwrap();
    assert!(g.inside_mm.unwrap() > 1. && g.outside_mm > 1.);
    near(g.gap(), 0.);
    assert_eq!(r.crossing, [1]);
    assert_eq!(r.conflicts, [g]);
    assert!(super::super::problems(&p).iter().any(|p| p.rule == "TU339"));
    p.weld.as_mut().unwrap().clearance_mm = 0.;
    let r = p.weld_check().unwrap().unwrap();
    assert_eq!(r.crossing, [1]);
    assert!(r.conflicts.is_empty());
}
#[test]
fn a_wrapped_mark_has_no_bore_and_angular_zero_is_a_real_seam() {
    let mut p = sample(Shape::Round);
    let mut f = hole(On::Around(0.), 0., 1.);
    f.kind = Kind::Mark { points: vec![[-10., -4.], [10., 4.]], joins: MarkJoins::default(), heights: Default::default() };
    p.add_feature(f).unwrap();
    p.weld = Some(Weld::new(&p.section, On::Around(360.), 0., 2.).unwrap());
    let current = p.weld_check().unwrap().unwrap();
    assert_eq!(current.position.on, On::Around(0.));
    assert_eq!(current.closest.unwrap().inside_mm, None);
    let suggested = p.suggest_weld(2.).unwrap();
    let On::Around(a) = suggested.position.on else { panic!() };
    near(a, 180.);
    near(suggested.closest.unwrap().gap(), 40. * std::f64::consts::PI - 4.);
    assert_eq!(p.weld_check().unwrap().unwrap(), current);
}
#[test]
fn automatic_choice_respects_both_skins_the_zero_lap_and_real_flats() {
    for shape in [Shape::Round, Shape::Square, Shape::Rectangular] {
        let mut p = sample(shape);
        let on = if shape == Shape::Round { On::Around(180.) } else { On::Face(Face::Bottom) };
        p.add_feature(hole(on, 0., 8.)).unwrap();
        let r = p.suggest_weld(5.).unwrap();
        assert_eq!(r.conflicts.len(), 0);
        let c = r.closest.unwrap();
        if shape == Shape::Round {
            let On::Around(a) = r.position.on else { panic!() };
            near(a.min(360. - a), 0.);
            near(c.gap(), 36. * (std::f64::consts::PI - 0.1));
        } else {
            assert_eq!(r.position.on, On::Face(Face::Top));
            near(r.position.across, 0.);
            near(c.gap(), 0.5 * web::skin_turn(&p.section, true) - 4.);
        }
        assert!(p.suggest_weld(c.gap() + 0.01).is_err());
    }
}
#[test]
fn the_critical_radius_can_set_a_smaller_web_than_either_face() {
    let mut p = sample(Shape::Round);
    p.add_feature(hole(On::Projected(0.), -29., 2.)).unwrap();
    let u = 28_f64;
    let r = 38_f64;
    let alpha = (u / r).asin() - u / (r * r - u * u).sqrt();
    // The nearest edge here is at offset -28, on the positive
    // side of the weld. The minimum is inside the metal.
    p.weld = Some(Weld::new(&p.section, On::Around(alpha.to_degrees()), 0., 0.).unwrap());
    let c = p.weld_check().unwrap().unwrap().closest.unwrap();
    let gap = u / (1. - (u / r).powi(2)).sqrt();
    near(c.gap(), gap);
    assert!(c.outside_mm > gap + 0.01 && c.inside_mm.unwrap() > gap + 0.01);
}
#[test]
fn a_window_can_reach_a_weld_on_the_next_flat() {
    let mut p = sample(Shape::Rectangular);
    let mut f = hole(On::Face(Face::Top), -27., 10.);
    f.kind = Kind::Contour { points: vec![[-4., 0.], [-4., -30.], [4., -30.], [4., 0.], [-4., 0.]] };
    p.add_feature(f).unwrap();
    p.weld = Some(Weld::new(&p.section, On::Face(Face::Side), 12., 1.5).unwrap());
    let c = p.weld_check().unwrap().unwrap();
    assert_eq!(c.crossing, [1]);
    assert_eq!(c.conflicts.len(), 1);
    p.weld = Some(p.suggest_weld(1.5).unwrap().position);
    assert!(p.weld_check().unwrap().unwrap().crossing.is_empty());
}

#[test]
fn a_weld_proposal_cannot_escape_a_complete_band_of_marks() {
    let mut p = sample(Shape::Round);
    for a in [0., 90., 180., 270.] {
        let mut f = hole(On::Around(a), 0., 10.);
        f.kind = Kind::Mark { points: vec![[-1., -35.], [1., 35.]], joins: MarkJoins::default(), heights: Default::default() };
        p.add_feature(f).unwrap();
    }
    assert!(p.suggest_weld(0.).unwrap_err().contains("Every possible"));
    assert!(p.weld.is_none());
}

#[test]
fn weld_line_uses_the_same_station_as_the_drawing_and_keeps_the_trim() {
    let mut p = sample(Shape::Rectangular);
    p.weld = Some(Weld::new(&p.section, On::Face(Face::Side), -6., 0.).unwrap());
    p.ends[0].top = 22.;
    let line = p.weld_lines();
    assert_eq!(line.len(), 1);
    assert_eq!(line[0].band, 1);
    near(line[0].station, -6.);
    near(line[0].start[0], super::super::end_x(&p, false, -40., -6.));
    assert_eq!(line[0].end, [300., -40., -6.]);
    let mut p = sample(Shape::Round);
    p.weld = Some(Weld::new(&p.section, On::Around(270.), 0., 0.).unwrap());
    let line = p.weld_lines();
    near(line[0].station, 60. * std::f64::consts::PI);
    near(line[0].start[1], 40.);
    near(line[0].end[2], 0.);
}
