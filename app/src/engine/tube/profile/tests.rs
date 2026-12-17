use super::super::{Feature, Kind, On, Skin, add, dot, end_path, mesh as stock, mul, problems, sub, unrolled};
use super::*;
const RETURN: &str = "0,0 8,0 16,10 12,18 22,18 30,0 end,0";

fn blank(shape: Shape, r: Option<f64>) -> TubePart {
    let s = Section::new(shape, 80., Some(50.), 3., r).unwrap();
    TubePart::new("DEMO", 1, "Steel", s, 100., 1).unwrap()
}

#[test]
fn stations_match_all_four_faces_tangencies_and_both_sides_of_the_seam() {
    for (shape, r) in [
        (Shape::Rectangular, Some(0.)),
        (Shape::Square, Some(7.)),
        (Shape::Rectangular, Some(6.)),
        (Shape::Round, None),
    ] {
        let s = blank(shape, r).section;
        let mut stations = rim::stations(&s);
        stations.extend((0..=997).map(|i| s.perimeter() * i as f64 / 997.));
        for u in stations {
            let q = at(&s, u, u);
            let v = station(&s, [q.outside[1], q.outside[2]]);
            let diff = (v - u).abs();
            assert!(diff.min((diff - s.perimeter()).abs()) < 1e-7, "{shape:?} {u} {v}");
            let bore = add(q.inside, mul(q.tool, dist(q.outside, q.inside)));
            assert!(dist(bore, q.outside) < 1e-7);
            assert!((dot(q.normal, q.normal) - 1.).abs() < 1e-7);
            assert!((dot(sub(q.outside, q.inside), q.normal) - s.wall).abs() < 1e-7);
        }
    }
}

#[test]
fn measured_end_rejects_unclosed_crossing_retraced_and_incomplete_profiles() {
    let s = blank(Shape::Rectangular, Some(0.)).section;
    for path in [
        "",
        "0,0 end,0",
        "1,0 10,5 end,0",
        "0,0 10,1 end,3",
        "0,0 0,1 end,0",
        "0,2 10,1 end,2",
        "0,0 5,-1 end,0",
        "0,0 NaN,1 end,0",
        "0,0 20,inf end,0",
        "0,0 261,3 end,0",
        "0,0 10,2 10,2 end,0",
        "0,0 20,20 5,20 20,5 end,0",
        "0,0 20,20 15,15 end,0",
        "0,0 50,8 30,11 end,0",
        "0,0 40,8 39,12 end,0",
    ] {
        assert!(EndProfile::parse(&s, path).is_err(), "{path}");
    }
    assert!(EndProfile::parse(&s, &"0,0 ".repeat(1025)).unwrap_err().contains("1024"));
    for s in [blank(Shape::Channel, None).section, blank(Shape::Rectangular, Some(2.)).section] {
        assert!(EndProfile::parse(&s, RETURN).is_err());
    }
    let mut points = vec![[0., 0.]];
    for i in 1..=20 {
        points.push([if i % 2 == 0 { 10. } else { 20. }, i as f64]);
    }
    points.extend([[30., 22.], [s.perimeter(), 0.]]);
    assert!(EndProfile::end(&s, points).unwrap_err().contains("eight returns"));
}

#[test]
fn a_return_has_two_strips_and_no_skin_across_its_opening() {
    let mut p = blank(Shape::Rectangular, Some(0.));
    p.set_end(false, EndProfile::parse(&p.section, RETURN).unwrap()).unwrap();
    let b = &unrolled(&p)[0];
    let slices = b.strips();
    let mut spans = vec![];
    for [a, c, d, e] in slices {
        let at = |p: Point, q: Point| p[0] + (q[0] - p[0]) * (-14. - p[1]) / (q[1] - p[1]);
        if a[1] < -14. && d[1] > -14. {
            spans.push([at(a, e), at(c, d)])
        }
    }
    assert_eq!(spans, vec![[7.5, 14.], [18., 100.]]);
    let surface = stock(&p);
    assert!(!surface.is_empty());
    let mut count = 0;
    for tri in &surface {
        assert!((dot(tri.n, tri.n) - 1.).abs() < 1e-8);
        if tri.skin == Skin::Outer && tri.n[2] > 0.999 {
            let [a, b, c] = tri.p;
            let cross = |q: [f64; 3], r: [f64; 3]| (r[0] - q[0]) * (-14. - q[1]) - (16. - q[0]) * (r[1] - q[1]);
            let sides = [cross(a, b), cross(b, c), cross(c, a)];
            assert!(!sides.iter().all(|&v| v >= 0.) && !sides.iter().all(|&v| v <= 0.));
            count += 1;
        }
    }
    assert!(count >= 6);
    for q in end_path(&p, false) {
        assert!(surface.iter().any(|t| t.skin == Skin::End && t.p.iter().any(|&a| dist(a, q.p) < 1e-7)));
    }
}

#[test]
fn both_ends_and_the_middle_of_a_mark_clear_every_shoulder() {
    let mut p = blank(Shape::Rectangular, Some(0.));
    let end = EndProfile::parse(&p.section, RETURN).unwrap();
    p.set_ends([end.clone(), end.clone()]).unwrap();
    assert!((super::shortest(&p) - 64.).abs() < 1e-9);
    let deep = EndProfile::parse(&p.section, "0,0 14,82 end,0").unwrap();
    assert!(p.set_end(true, deep).is_err());
    assert_eq!(p.ends[1], end);
    assert!(p.set_end(true, EndCut { bevel: 3., ..Default::default() }).is_err());
    let mark = Kind::Mark { joins: Default::default(), heights: Default::default(), points: vec![[0., -31.], [0., -2.]] };
    p.add_feature(Feature { finish: None, lead: None, entry_angle: None, tabs: None, on: On::Face(Face::Top), along: 16., across: 0., kind: mark }).unwrap();
    assert!(problems(&p).iter().any(|v| v.rule == "TU7"));
    p.features[0].along = 22.;
    assert!(problems(&p).is_empty());
    p.features[0].along = 84.;
    assert!(problems(&p).iter().any(|v| v.rule == "TU7"));
    let encoded = serde_json::to_vec(&p).unwrap();
    let stored: TubePart = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(stored.ends, p.ends);
}

#[test]
fn measured_end_keeps_the_actual_turn_and_axial_shoulders_for_both_travel_directions() {
    let mut p = blank(Shape::Round, None);
    let t = p.section.perimeter();
    let e = EndProfile::parse(&p.section, "0,3 20,0 20,7 60,7 end,3").unwrap();
    p.set_ends([e.clone(), e]).unwrap();
    let left = end_path(&p, false);
    let right = end_path(&p, true);
    assert_eq!(left.len(), right.len());
    assert!(left.windows(2).any(|w| (w[0].p[0] - w[1].p[0] - 7.).abs() < 1e-7));
    for (a, b) in left.iter().zip(right.iter().rev()) {
        assert!(dist(a.normal, b.normal) < 1e-7 && dist(a.tool, a.normal) < 1e-7);
        assert!((a.p[0] + b.p[0] - p.length).abs() < 1e-7);
    }
    let b = &unrolled(&p)[0];
    assert_eq!(b.height_at(&p.section, 0.), t);
    assert_eq!(b.height_at(&p.section, t), 0.);
    assert!(web_gap(&p, false, None, &[[5., -1.], [5., 1.]], 3.) < 3.);
    for right in [false, true] {
        for d in [5., 9.5, 10., 10.1, 100.] {
            let x=along(&p, right, d);
            let points = [[x, 14.], [x, 42.]];
            let full = web_gap(&p, right, None, &points, f64::INFINITY);
            let bounded = web_gap(&p, right, None, &points, 3.);
            assert!(bounded <= full + 1e-8);
            assert_eq!(full.min(3.), bounded.min(3.));
        }
    }
}
