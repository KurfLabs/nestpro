//! TU292–299. The same head circle cuts a different curve at the bore.
use super::*;
use crate::engine::tube::{ClosingSpans, Kind, On, Section};
use std::f64::consts::TAU;

fn projected(outer: f64, wall: f64, r: f64, offset: f64, entry: f64, finish: Option<ClosingSpans>) -> CamContour {
    let s = Section::new(Shape::Round, 2. * outer, None, wall, None).unwrap();
    let mut p = TubePart::new("DEMO", 1, "Demo", s, 500., 1).unwrap();
    p.add_feature(Feature {
        kind: Kind::Hole { diameter: r * 2. },
        on: On::Projected(0.),
        along: 200.,
        across: offset,
        lead: None,
        finish,
        entry_angle: Some(entry),
        tabs: None,
    })
    .unwrap();
    let tech = super::super::Choices::default().resolve(wall, "FE").unwrap();
    let mut cut = feature(&p, &p.features[0], tech).unwrap();
    let cam = stock(&p.section, p.length, "02.01.00", "FE").unwrap();
    super::finish(&cam, &mut cut, None, None).unwrap();
    cut
}

fn hole_faces(c: &CamContour) -> Vec<&CamFace> {
    c.faces.iter().filter(|f| f.kind == face::CUT).collect()
}

#[test]
fn changing_the_wall_alone_can_subdivide_a_projected_circle() {
    let count = |wall| {
        let c = projected(20., wall, 6., 0., 0., None);
        let faces = hole_faces(&c);
        let a = faces[0];
        assert_eq!(a.start.p, faces.last().unwrap().points.last().unwrap().p);
        assert!((a.points.last().unwrap().p[1] - 6.).abs() < 1e-8);
        a.points.len() - 1
    };
    assert_eq!(count(1.), 16);
    assert!(count(5.) > count(1.));
}

#[test]
fn projected_entry_between_oblique_joins_and_all_four_finish_positions_stays_editable() {
    let prep =
        ClosingSpans { arc_joins_deg: Some([48., 227.9]), intermediate_mm: [Some(4.), Some(3.)], ..Default::default() };
    let c = projected(28., 3., 7., 1., 15., Some(prep.clone()));
    let faces = hole_faces(&c);
    assert_eq!(faces.len(), 7);
    for (f, deg) in faces.iter().zip([15_f64, 48., 227.9]) {
        let (s, c) = deg.to_radians().sin_cos();
        assert!((f.start.p[0] - (300. - 7. * c)).abs() < 1e-8);
        assert!((f.start.p[1] - (1. + 7. * s)).abs() < 1e-8);
    }
    assert_eq!(faces[0].start.p, faces.last().unwrap().points.last().unwrap().p);
    for pair in faces.windows(2) {
        assert_eq!(pair[0].points.last().unwrap().p, pair[1].start.p);
    }
    // A join coincident with entry counts only once.
    let c = projected(28., 3., 7., 1., 48., Some(prep));
    assert_eq!(hole_faces(&c).len(), 6);
}

fn to_chord(a: V3, b: V3, p: V3) -> f64 {
    let v: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
    let h = v.map(|x| x * x).into_iter().sum::<f64>();
    if h <= 1e-20 {
        return distance(p, a);
    }
    let t = ((0..3).map(|i| v[i] * (p[i] - a[i])).sum::<f64>() / h).clamp(0., 1.);
    distance(p, std::array::from_fn(|i| a[i] + t * v[i]))
}

#[test]
fn both_projected_edges_stay_within_tolerance_between_near_tangent_contacts() {
    // TU294. A midpoint-only test misses the worst part of these arcs.
    for (outer, wall, fraction, entry) in [
        (10., 4., 0.996, 15.),
        (10., 4., 0.996, 352.),
        (46., 0.92, -0.9999, 15.),
        (46., 0.92, -0.9999, 135.),
        (46., 0.92, -0.9999, 352.),
    ] {
        let inner = outer - wall;
        let r = inner * 0.9999;
        let h = fraction * (inner - r);
        let finish = Some(ClosingSpans {
            arc_joins_deg: Some([15., 194.8]),
            intermediate_mm: [Some(4.12), Some(3.19)],
            ..Default::default()
        });
        let c = projected(outer, wall, r, h, entry, finish);
        let mut swept = 0.;
        for f in hole_faces(&c) {
            for pair in f.points.windows(2) {
                let angle = |q: &CamPoint| (q.p[1] - h).atan2(300. - q.p[0]);
                let start = angle(&pair[0]);
                let span = (angle(&pair[1]) - start).rem_euclid(TAU);
                swept += span;
                for (rad, inside) in [(outer, false), (inner, true)] {
                    let hit = |q: &CamPoint| [q.p[0], q.p[1], q.p[2] - if inside { q.wall } else { 0. }];
                    let a = hit(&pair[0]);
                    let b = hit(&pair[1]);
                    assert!(distance(a, b) <= 10. + 1e-8);
                    for j in 1..32 {
                        let (s, c) = (start + span * j as f64 / 32.).sin_cos();
                        let y = h + r * s;
                        let p = [300. - r * c, y, (rad * rad - y * y).sqrt()];
                        let miss = to_chord(a, b, p);
                        assert!(miss <= tube::TOL, "{miss} mm at {entry}° at radius {rad}");
                    }
                }
            }
        }
        assert!((swept - TAU).abs() < 1e-8);
    }
}

#[test]
fn the_signed_projected_front_uses_the_edge_tangent_including_both_sides_of_closure() {
    for (outer, wall, r, h) in [(28., 3., 7., 1.), (20., 2., 6., 11.8), (20., 2., 6., -11.8)] {
        let spans = ClosingSpans {
            arc_joins_deg: Some([48., 227.9]),
            intermediate_mm: [Some(4.), Some(3.)],
            ..Default::default()
        };
        let cut = projected(outer, wall, r, h, 15., Some(spans));
        let mut extreme = [0_f64, 0.];
        for f in hole_faces(&cut) {
            assert_eq!(f.start.front, f.points[0].front);
            for q in &f.points {
                let a = (q.p[1] - h).atan2(300. - q.p[0]);
                // An independent, very short symmetric secant on the
                // exact curve, away from the sampled chord endpoints.
                let projected_at = |a: f64| {
                    let y = h + r * a.sin();
                    [300. - r * a.cos(), y, (outer * outer - y * y).sqrt()]
                };
                let d = projected_at(a + 1e-5);
                let b = projected_at(a - 1e-5);
                let angle = (b[2] - d[2]).atan2((d[0] - b[0]).hypot(d[1] - b[1])).to_degrees();
                let v = q.front.unwrap();
                assert!((angle - v).abs() < 1e-6, "{v} {angle}");
                extreme[0] = extreme[0].min(v);
                extreme[1] = extreme[1].max(v);
            }
        }
        assert!(extreme[0] < -1. && extreme[1] > 1.);
        let f = hole_faces(&cut);
        assert!((f[0].start.front.unwrap() - f.last().unwrap().points.last().unwrap().front.unwrap()).abs() < 1e-8);
    }
}

// TU325–328. Reconstruct both edges from the drawing alone.
fn projected_slot(outer: f64, wall: f64, half: f64, r: f64, angle: f64, across: f64, entry: f64) -> CamContour {
    let section = Section::new(Shape::Round, outer * 2., None, wall, None).unwrap();
    let mut part = TubePart::new("DEMO", 1, "Demo", section, 500., 1).unwrap();
    part.add_feature(Feature {
        kind: Kind::Slot { length: 2. * (half + r), width: 2. * r, angle },
        along: 200.,
        across,
        on: On::Projected(0.),
        tabs: None,
        lead: None,
        entry_angle: Some(entry),
        finish: Some(ClosingSpans { begin_mm: 5.1, last_mm: 1.25, ..Default::default() }),
    })
    .unwrap();
    let tech = super::super::Choices::default().resolve(wall, "FE").unwrap();
    let mut c = feature(&part, &part.features[0], tech).unwrap();
    let stock = stock(&part.section, part.length, "02.01.00", "FE").unwrap();
    super::finish(&stock, &mut c, None, None).unwrap();
    c
}

#[test]
fn both_edges_of_rotated_projected_slots_follow_the_drawing_between_contacts() {
    for (angle, entry, offset) in [
        (0_f64, 0., 0.),
        (17., 15., -6.),
        (43., 153., 5.),
        (90., 355., 0.),
        (90., 9., 0.),
        (126., 244., -1.),
        (90., 270., 7.99999),
    ] {
        let (outer, wall, h, r) = (25_f64, 5., 7., 5.);
        let c = projected_slot(outer, wall, h, r, angle, offset, entry);
        let (s, t) = angle.to_radians().sin_cos();
        let xy = |p: &CamPoint| {
            let x = 300. - p.p[0];
            let y = p.p[1] - offset;
            [t * x + s * y, t * y - s * x]
        };
        let faces = hole_faces(&c);
        assert_eq!(faces[0].start.p, faces.last().unwrap().points.last().unwrap().p);
        let mut moves = 0;
        for f in &faces {
            for q in &f.points {
                let [x, y] = xy(q);
                assert!(((x.abs() - h).max(0.).hypot(y) - r).abs() < 1e-8);
                assert!((q.p[1].hypot(q.p[2]) - outer).abs() < 1e-8);
                assert!((q.p[1].hypot(q.p[2] - q.wall) - (outer - wall)).abs() < 1e-8);
                assert!(q.front.is_some_and(f64::is_finite));
            }
            for pair in f.points.windows(2) {
                let [a, b] = [xy(&pair[0]), xy(&pair[1])];
                let cap = if a[0].min(b[0]) >= h - 1e-8 {
                    h
                } else if a[0].max(b[0]) <= -h + 1e-8 {
                    -h
                } else {
                    0.
                };
                let from = a[1].atan2(a[0] - cap);
                let arc = (b[1].atan2(b[0] - cap) - from + TAU / 2.).rem_euclid(TAU) - TAU / 2.;
                for bore in [false, true] {
                    let point = |p: &CamPoint| [p.p[0], p.p[1], p.p[2] - if bore { p.wall } else { 0. }];
                    let p = point(&pair[0]);
                    let q = point(&pair[1]);
                    assert!(distance(p, q) <= 10. + 1e-8);
                    for i in 1..16 {
                        let w = i as f64 / 16.;
                        let [x, y] = if cap == 0. {
                            assert!((a[1] - b[1]).abs() < 1e-8);
                            [a[0] + w * (b[0] - a[0]), a[1]]
                        } else {
                            let theta = from + w * arc;
                            [cap + r * theta.cos(), r * theta.sin()]
                        };
                        let u = offset + s * x + t * y;
                        let radius = if bore { outer - wall } else { outer };
                        let target = [300. - (t * x - s * y), u, (radius * radius - u * u).sqrt()];
                        assert!(to_chord(p, q, target) <= tube::TOL + 1e-8, "{angle}°, {entry}°, {bore:?}");
                    }
                }
                moves += 1;
            }
        }
        assert!(moves > 40);
    }
}

#[test]
fn a_projected_flank_crosses_the_crown_and_uses_a_separate_tangent_for_each_side() {
    let c = projected_slot(30., 3., 3., 4., 90., 0., 0.);
    let f = hole_faces(&c);
    assert_eq!(f.len(), 8);
    let crown =
        f.iter().position(|face| (face.start.p[0] - 304.).abs() < 1e-8 && face.start.p[1].abs() < 1e-8).unwrap();
    let prev = f[crown - 1].points.last().unwrap();
    let next = &f[crown].start;
    assert_eq!(prev.p, next.p);
    assert!(prev.front.unwrap() < 0. && next.front.unwrap() > 0.);
    assert_eq!(next.v, prev.v);
    assert!((f.last().unwrap().start.p[1] + 30. * (1.25_f64 / 30.).sin()).abs() < 1e-8);
    let a = projected_slot(30., 3., 3., 4., 90., 0., 10.);
    let b = projected_slot(30., 3., 3., 4., 90., 0., 350.);
    let first = |c: &CamContour| hole_faces(c)[0].start.front.unwrap();
    assert!((first(&a) + first(&b)).abs() < 1e-7);
}

#[test]
fn a_measured_wall_returns_to_the_same_contact_and_keeps_extra_lead_stations_local() {
    use crate::engine::{tube::StraightLead, tubelt8::slot_projection::LIMIT};
    let section = Section::new(Shape::Round, 40., None, 2.5, None).unwrap();
    for sign in [-1., 1.] {
        let mut finish_spans = ClosingSpans::example_projection();
        finish_spans.projection_reading.as_mut().unwrap().entry_across_mm *= sign;
        for axis in [0., 35., 180., 275.] {
            let mut part = TubePart::new("DEMO", 1, "Demo", section.clone(), 500., 1).unwrap();
            let lead = StraightLead::from_delta([3., sign * (0.9 - 0.8999781959457858)]);
            let mut f = Feature {
                kind: Kind::Slot { length: 16., width: 12., angle: 90. },
                along: 123.,
                across: 0.,
                on: On::Projected(axis),
                tabs: None,
                lead: Some(crate::engine::tube::Lead::Straight(lead)),
                entry_angle: Some((sign * 0.9_f64).atan2(6.).to_degrees().rem_euclid(360.)),
                finish: Some(finish_spans.clone()),
            };
            part.add_feature(f.clone()).unwrap();
            let tech = super::super::Choices::default().resolve(2.5, "FE").unwrap();
            let study = |f: &Feature| {
                let mut c = feature(&part, f, tech).unwrap();
                let stock = stock(&part.section, part.length, "02.01.00", "FE").unwrap();
                super::finish(&stock, &mut c, None, None).unwrap();
                c
            };
            let c = study(&f);
            let entry = &c.faces[0];
            assert_eq!(entry.points.len(), 7);
            let a = c.faces[1].start.p;
            assert_eq!(entry.points.last().unwrap().p, a);
            assert_eq!(a, c.faces.last().unwrap().points.last().unwrap().p);
            assert!((a[1].hypot(a[2]) - 20. - 0.000484546277).abs() < 1e-8);
            for (q, t) in entry.points.iter().zip([0., 0.11, 0.22, 0.5, 0.72, 0.86, 1.]) {
                assert!((entry.start.p[0] - q.p[0] - 3. * t).abs() < 1e-9);
                assert!(super::distance(q.n, entry.start.n) < 1e-8);
            }
            for face in hole_faces(&c) {
                for q in &face.points {
                    assert!((q.p[1].hypot(q.p[2]) - 20.).abs() <= LIMIT);
                    assert!(((q.p[1] - q.wall * q.v[1]).hypot(q.p[2] - q.wall * q.v[2]) - 17.5).abs() <= LIMIT);
                }
            }
            f.lead = None;
            let basic = study(&f);
            assert_eq!(basic.faces[0].points.last().unwrap().p, a);
            f.finish.as_mut().unwrap().projection_reading = None;
            let nominal = study(&f);
            assert_eq!(nominal.faces[0].points.len(), 3);
            for q in nominal.faces.iter().flat_map(|f| &f.points) {
                assert!((q.p[1].hypot(q.p[2]) - 20.).abs() < 1e-8);
            }
        }
    }
}

#[test]
fn near_axial_entry_stays_at_the_actual_contact_without_a_sliver() {
    let counts = |g: &CamContour| hole_faces(g).iter().map(|f| f.points.len()).collect::<Vec<_>>();
    for a in [-1., 1.] {
        let angle = (a * 0.0000006_f64 / 4.).to_degrees();
        let basic = projected(30., 3., 4., 0., 0., None);
        let cut = projected(30., 3., 4., 0., angle, None);
        assert_eq!(counts(&basic), counts(&cut));
        let f = hole_faces(&cut);
        assert!((f[0].start.p[1] - a * 0.0000006).abs() < 1e-9);
        assert_eq!(f[0].start.p, f.last().unwrap().points.last().unwrap().p);
        assert_eq!(cut.faces[0].points.last().unwrap().p, f[0].start.p);
        assert!((cut.faces[0].start.p[1] - a * 0.0000006).abs() < 1e-9);
    }
}
