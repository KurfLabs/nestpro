//! Synthetic shared-edge solids. The generator works in global
//! coordinates and does not use the recognition or section routines.
use super::*;
use geometry::V;
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Default)]
struct Model {
    data: String,
    next: usize,
    points: Vec<(V, usize, usize)>,
    edges: BTreeMap<(usize, usize), usize>,
    faces: Vec<usize>,
}
impl Model {
    fn item(&mut self, record: String) -> usize {
        self.next += 1;
        writeln!(self.data, "#{} = {record};", self.next).unwrap();
        self.next
    }
    fn point(&mut self, p: V) -> usize {
        self.item(format!("CARTESIAN_POINT('',({},{},{}))", p.0, p.1, p.2))
    }
    fn dir(&mut self, p: V) -> usize {
        self.item(format!("DIRECTION('',({},{},{}))", p.0, p.1, p.2))
    }
    fn vertex(&mut self, p: V) -> (usize, usize) {
        if let Some(&(_, v, q)) = self.points.iter().find(|&&(a, _, _)| a == p) {
            return (v, q);
        }
        let q = self.point(p);
        let v = self.item(format!("VERTEX_POINT('',#{q})"));
        self.points.push((p, v, q));
        (v, q)
    }
    fn link(&mut self, a: V, b: V) -> (usize, bool) {
        let (v, p) = self.vertex(a);
        let (w, _) = self.vertex(b);
        if let Some(&e) = self.edges.get(&(w, v)) {
            return (e, false);
        }
        let d = self.dir(b - a);
        let vct = self.item(format!("VECTOR('',#{d},1.)"));
        let line = self.item(format!("LINE('',#{p},#{vct})"));
        let e = self.item(format!("EDGE_CURVE('',#{v},#{w},#{line},.T.)"));
        self.edges.insert((v, w), e);
        (e, true)
    }
    fn place(&mut self, c: V, n: V) -> usize {
        let p = self.point(c);
        let normal = self.dir(n);
        let r = self.dir(if n.0.abs() > 0.5 { V::Y } else { V::X });
        self.item(format!("AXIS2_PLACEMENT_3D('',#{p},#{normal},#{r})"))
    }
    fn bound(&mut self, edges: &[(usize, bool)]) -> usize {
        let mut chain = Vec::new();
        for &(e, d) in edges {
            let f = if d { "T" } else { "F" };
            chain.push(self.item(format!("ORIENTED_EDGE('',*,*,#{e},.{f}.)")));
        }
        let ring = self.item(format!("EDGE_LOOP('',({}))", refs(&chain)));
        self.item(format!("FACE_BOUND('',#{ring},.T.)"))
    }
    fn face(&mut self, wires: &[usize], surface: usize, sense: bool) {
        let f =
            self.item(format!("ADVANCED_FACE('',({}),#{surface},.{}.)", refs(wires), if sense { "T" } else { "F" }));
        self.faces.push(f)
    }
    fn plane(&mut self, p: &[V], n: V, extra: Option<(usize, bool)>) {
        let axes = self.place(p[0], n);
        let surface = self.item(format!("PLANE('',#{axes})"));
        let edges: Vec<_> = (0..p.len()).map(|i| self.link(p[i], p[(i + 1) % p.len()])).collect();
        let mut bounds = vec![self.bound(&edges)];
        if let Some(other) = extra {
            bounds.push(self.bound(&[other]))
        }
        self.face(&bounds, surface, true)
    }
    fn circle(&mut self, c: V, n: V, r: f64) -> usize {
        let axes = self.place(c, n);
        let shape = self.item(format!("CIRCLE('',#{axes},{r})"));
        let (v, _) = self.vertex(c + if n.0.abs() > 0.5 { V::Y } else { V::X } * r);
        self.item(format!("EDGE_CURVE('',#{v},#{v},#{shape},.T.)"))
    }
    fn bore(&mut self) -> [usize; 2] {
        let a = V(60., 7., -25.);
        let b = a + V::Z * 4.;
        let lo = self.circle(a, V::Z, 5.);
        let hi = self.circle(b, V::Z, 5.);
        let axes = self.place(a, V::Z);
        let cyl = self.item(format!("CYLINDRICAL_SURFACE('',#{axes},5.)"));
        let seam = self.link(a + V::X * 5., b + V::X * 5.).0;
        let wire = self.bound(&[(lo, false), (seam, true), (hi, true), (seam, false)]);
        self.face(&[wire], cyl, false);
        [lo, hi]
    }
    fn finish(mut self) -> String {
        let shell = self.item(format!("CLOSED_SHELL('',({}))", refs(&self.faces)));
        let solid = self.item(format!("MANIFOLD_SOLID_BREP('',#{shell})"));
        let units = self.item("(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.))".into());
        let ctx=self.item(format!("(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNIT_ASSIGNED_CONTEXT((#{units})) REPRESENTATION_CONTEXT('',''))"));
        self.item(format!("ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{solid}),#{ctx})"));
        format!(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('Demo''s profile'),'2;1');\nFILE_NAME('DEMO','',(''),(''),'','','');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n/* sample */\n{}ENDSEC;\nEND-ISO-10303-21;",
            self.data
        )
    }
}
fn refs(ids: &[usize]) -> String {
    ids.iter().map(|v| format!("#{v}")).collect::<Vec<_>>().join(",")
}

pub(crate) fn sample(channel: bool, mitre: bool, hole: bool) -> String {
    open_sample(channel, mitre, hole, 25.)
}
fn open_sample(channel: bool, mitre: bool, hole: bool, lip_z: f64) -> String {
    let mut m = Model::default();
    let bore = hole.then(|| m.bore());
    let mut profile = vec![(-40., -25.), (40., -25.)];
    if channel {
        profile.extend([(40., lip_z), (36., lip_z), (36., -21.)])
    } else {
        profile.push((40., -21.))
    }
    profile.extend([(-36., -21.), (-36., lip_z), (-40., lip_z)]);
    let left: Vec<_> = profile.iter().map(|&(y, z)| V(0., y, z)).collect();
    let k = if mitre { 0.5 } else { 0. };
    let right: Vec<_> = left.iter().map(|&q| q + V::X * (300. + k * (q.1 - 40.))).collect();
    for i in 0..left.len() {
        let j = (i + 1) % left.len();
        let normal = (left[j] - left[i]).cross(V::X).unit().unwrap();
        let extra = bore.and_then(|[lo, hi]| {
            if i == 0 {
                Some((lo, true))
            } else if i == left.len() - 4 {
                Some((hi, false))
            } else {
                None
            }
        });
        m.plane(&[left[i], left[j], right[j], right[i]], normal, extra);
    }
    m.plane(&left.into_iter().rev().collect::<Vec<_>>(), -V::X, None);
    m.plane(&right, V(1., -k, 0.), None);
    m.finish()
}

#[test]
fn complete_ends_and_both_sides_of_a_through_hole() {
    for channel in [false, true] {
        for mitre in [false, true] {
            let text = sample(channel, mitre, true);
            let src = Source::parse(r"C:\Demo\DEMO.stp", text.as_bytes()).unwrap();
            let auto = src.review(None).unwrap();
            assert_eq!(auto.source, "DEMO.stp");
            assert_eq!(auto.drawing.section.shape, if channel { Shape::Channel } else { Shape::Angle });
            assert_eq!(auto.drawing.section.width, 80.);
            assert_eq!(auto.drawing.section.height, 50.);
            assert_eq!(auto.drawing.section.wall, 4.);
            let p = &auto.drawing;
            assert_eq!(p.length, 300.);
            assert_eq!(p.ends[1].is_square(), !mitre);
            if mitre {
                assert!((p.ends[1].top - 0.5f64.atan().to_degrees()).abs() < 1e-6)
            }
            assert_eq!(p.features[0].along, 60.);
            assert_eq!(p.features[0].across, -7.);
            assert_eq!(p.features[0].on, tube::On::Face(tube::Face::Bottom));
            for &shape in auto.orientations {
                let r = src.review(Some(shape)).unwrap();
                assert_eq!(r.drawing.section.shape, shape);
                assert_eq!(r.drawing.features.len(), 1);
                assert_eq!(r.drawing.features[0].kind, tube::Kind::Hole { diameter: 10. });
                let f = &r.drawing.features[0];
                let tube::On::Face(face) = f.on else { panic!() };
                let n = V::of(face.normal());
                let across = V::of(face.across());
                let a = V::of(r.frame.along);
                let b = V::of(r.frame.across);
                let c = V::of(r.frame.up);
                assert!(a.cross(b).same(c));
                let q = V::X * f.along + n * 25. + across * f.across;
                assert!((V::of(r.frame.origin_mm) + a * q.0 + b * q.1 + c * q.2).near(V(60., 7., -25.)));
            }
        }
    }
}

#[test]
fn prefer_a_wide_channel_and_flag_only_the_incompatible_rolls() {
    use Shape::*;
    for (height, preferred) in [(50., Channel), (80., Channel), (110., CChannel)] {
        let file = open_sample(true, true, true, height - 25.);
        let src = Source::parse("DEMO.step", file.as_bytes()).unwrap();
        let auto = src.review(None).unwrap();
        assert_eq!(auto.drawing.section.shape, preferred);
        assert!(auto.lt8_orientation_problem.is_none());
        for &shape in auto.orientations {
            let r = src.review(Some(shape)).unwrap();
            assert_eq!(r.drawing.section.shape, shape);
            assert_eq!(r.drawing.features.len(), 1);
            assert_eq!(r.drawing.features[0].along, 60.);
            let allowed = shape == preferred || (height == 80. && shape == CChannel);
            assert_eq!(r.lt8_orientation_problem.is_none(), allowed);
            if !allowed {
                let turn = if height == 80. { CChannel } else { preferred };
                assert!(r.lt8_orientation_problem.unwrap().contains(turn.name()));
            }
        }
    }
}

// TU827–828. The large diameter is absent from all vertices on an
// unsplit return. The outside and the bore can have different seams.
pub(crate) fn flat_oval_sample(split: bool, offset: f64) -> String {
    hollow_sample(split, offset, None)
}

// Four quarter bends or two half turns, with an independent bore.
fn hollow_sample(split: bool, offset: f64, box_radii: Option<[f64; 2]>) -> String {
    let mut m = Model::default();
    let end = V::X * 300.;
    let mut caps = [Vec::new(), Vec::new()];
    for (height, outside) in [(25., true), (22., false)] {
        let c = V(0., if outside { 0. } else { offset }, 0.);
        let r = box_radii.map_or(height, |pair| pair[usize::from(!outside)]);
        let side = V::Y * (15. + height - r);
        let up = V::Z * height;
        let corner = V::Z * (height - r);
        let mut spans = vec![(c + side + up, None), (c - side + up, Some(c - side + corner))];
        if box_radii.is_some() {
            let left = c - side - V::Y * r;
            spans.extend([(left + corner, None), (left - corner, Some(c - side - corner))]);
        } else if split && outside {
            spans.push((c - side - V::Y * r, Some(c - side)));
        }
        spans.extend([(c - side - up, None), (c + side - up, Some(c + side - corner))]);
        if box_radii.is_some() {
            let right = c + side + V::Y * r;
            spans.extend([(right - corner, None), (right + corner, Some(c + side + corner))]);
        } else if split && !outside {
            spans.push((c + side + V::Y * r, Some(c + side)));
        }
        let seams: Vec<_> = spans.iter().map(|&(p, _)| m.link(p, p + end).0).collect();
        let mut rings = [Vec::new(), Vec::new()];
        for (i, &(p, pivot)) in spans.iter().enumerate() {
            let j = (i + 1) % spans.len();
            let q = spans[j].0;
            let mut edge = |d: V| {
                let Some(o) = pivot else { return m.link(p + d, q + d).0 };
                let axis = m.place(o + d, V::X);
                let circle = m.item(format!("CIRCLE('',#{axis},{r})"));
                let a = m.vertex(p + d).0;
                let b = m.vertex(q + d).0;
                m.item(format!("EDGE_CURVE('',#{a},#{b},#{circle},.T.)"))
            };
            let lo = edge(V(0., 0., 0.));
            let hi = edge(end);
            rings[0].push((lo, !outside));
            rings[1].push((hi, outside));
            let (a, b) = if outside { (i, j) } else { (j, i) };
            let wire = m.bound(&[(lo, outside), (seams[b], true), (hi, !outside), (seams[a], false)]);
            let surface = if let Some(o) = pivot {
                let axis = m.place(o, V::X);
                m.item(format!("CYLINDRICAL_SURFACE('',#{axis},{r})"))
            } else {
                let axis = m.place(p, (q - p).cross(V::X));
                m.item(format!("PLANE('',#{axis})"))
            };
            m.face(&[wire], surface, outside);
        }
        for (cap, mut ring) in caps.iter_mut().zip(rings) {
            if !ring[0].1 {
                ring.reverse();
            }
            cap.push(m.bound(&ring));
        }
    }
    for (i, (c, n)) in [(V(0., 0., 0.), -V::X), (end, V::X)].into_iter().enumerate() {
        let axis = m.place(c, n);
        let plane = m.item(format!("PLANE('',#{axis})"));
        m.face(&caps[i], plane, true);
    }
    m.finish()
}

#[test]
fn a_flat_oval_reconstructs_only_with_both_concentric_returns() {
    for split in [false, true] {
        let src = Source::parse("Demo.step", flat_oval_sample(split, 0.).as_bytes()).unwrap();
        for shape in [None, Some(Shape::FlatOval)] {
            let review = src.review(shape).unwrap();
            assert_eq!(review.orientations, &[Shape::FlatOval]);
            let p = review.drawing;
            assert_eq!(p.section, tube::Section::new(Shape::FlatOval, 80., Some(50.), 3., None).unwrap());
            assert_eq!(p.length, 300.);
        }
        for shape in [Shape::Round, Shape::Rectangular, Shape::CChannel] {
            assert!(src.review(Some(shape)).is_err());
        }
        assert!(check(&flat_oval_sample(split, 0.5)).is_err());
    }
}

fn pipe() -> String {
    let mut m = Model::default();
    let a = V(12., 3., 7.);
    let b = a + V::X * 300.;
    let mut caps = [Vec::new(), Vec::new()];
    for (radius, outside) in [(25., true), (22., false)] {
        let lo = m.circle(a, V::X, radius);
        let hi = m.circle(b, V::X, radius);
        let seam = m.link(a + V::Y * radius, b + V::Y * radius).0;
        let axes = m.place(a, V::X);
        let cyl = m.item(format!("CYLINDRICAL_SURFACE('',#{axes},{radius})"));
        let wire = m.bound(&[(lo, outside), (seam, true), (hi, !outside), (seam, false)]);
        m.face(&[wire], cyl, outside);
        caps[0].push(m.bound(&[(lo, !outside)]));
        caps[1].push(m.bound(&[(hi, outside)]));
    }
    for (i, (c, n)) in [(a, -V::X), (b, V::X)].into_iter().enumerate() {
        let axes = m.place(c, n);
        let plane = m.item(format!("PLANE('',#{axes})"));
        m.face(&caps[i], plane, true);
    }
    m.finish()
}

fn check(src: &str) -> Result<Review> {
    Source::parse("Demo/part.step", src.as_bytes())?.review(None)
}

#[test]
fn the_solid_context_controls_the_units_even_with_other_metric_units() {
    let src = pipe();
    let part = check(&src).unwrap();
    assert_eq!(part.drawing.section.shape, Shape::Round);
    assert_eq!(part.drawing.section.wall, 3.);
    assert_eq!(part.frame.origin_mm, [12., 3., 7.]);
    let text = src.replace("SI_UNIT(.MILLI.,.METRE.)", "CONVERSION_BASED_UNIT('INCH',#9002)").replace(
        "DATA;",
        "DATA;
 #9001=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));
 #9002=MEASURE_WITH_UNIT(LENGTH_MEASURE(2.54E1),#9001);",
    );
    let inch = check(&text).unwrap();
    assert_eq!(inch.mm_per_source_unit, 25.4);
    assert!(inch.drawing.cad_inch);
    assert_eq!(inch.drawing.length, 7620.);
    assert_eq!(inch.drawing.section.wall, 76.2);
    assert_eq!(inch.drawing.section.width, 1270.);
    assert!(check(&text.replace("SI_UNIT(.MILLI.,.METRE.)", "CONVERSION_BASED_UNIT('INCH',#9002)")).is_err());
    assert!(check(&text.replace("2.54E1", "-2.54E1")).is_err());
    assert!(check(&src.replace("LENGTH_UNIT()", "PLANE_ANGLE_UNIT()")).is_err());
}

#[test]
fn accept_mechanical_schema_names_with_or_without_a_numeric_identifier() {
    let src = sample(true, false, true);
    for schema in [
        "CONFIG_CONTROL_DESIGN",
        "AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }",
        "AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF",
    ] {
        assert!(check(&src.replace("AUTOMOTIVE_DESIGN", schema)).is_ok());
    }
}

#[test]
fn wrong_units_open_loops_and_other_bodies_cannot_add_a_partial_drawing() {
    let text = sample(false, false, true);
    let mut rows = vec![
        text.replace("AUTOMOTIVE_DESIGN", "UNKNOWN"),
        text.replace("AUTOMOTIVE_DESIGN", "AUTOMOTIVE_DESIGN_EXT"),
        text.replace("AUTOMOTIVE_DESIGN", "AUTOMOTIVE_DESIGN {1} OTHER"),
        text.replace("LENGTH_UNIT()", ""),
        text.replace("/* sample */", "/* sample"),
        text.replace("CYLINDRICAL_SURFACE", "CONICAL_SURFACE"),
        text.replacen("CIRCLE", "IMPOSSIBLE", 1),
        text.replacen(",5.)", ",4.)", 1),
        text.replacen(",.T.);", ",.F.);", 1),
        text.replacen("EDGE_CURVE(''", "EDGE_CURVE('',#12345", 1),
        text.replace("END-ISO-10303-21;", ""),
        text.replace("5.)", "1E9999)"),
        text.replace("CLOSED_SHELL", "OPEN_SHELL"),
        text.replace("#1 =", "#123456 ="),
        format!("{}{}", text, text),
    ];
    for item in [
        "#1=PLANE('',#1);",
        "#8001=MANIFOLD_SOLID_BREP('',#11);",
        "#8001=MAPPED_ITEM('',#21,#22);",
        "#8001=OPEN_SHELL('',(#12345));",
        "#8001=ADVANCED_FACE('',(),#2,.T.);",
    ] {
        rows.push(text.replace("DATA;", &format!("DATA;\n{item}")));
    }
    rows.push(text.replace("DATA;", &format!("DATA;\n#9999=TEST({}{});", "(".repeat(40), ")".repeat(40))));
    for (i, src) in rows.iter().enumerate() {
        assert_ne!(&text, src, "mutation {i}");
        assert!(check(src).is_err(), "unrecognised damage accepted at {i}");
    }
    let source = Source::parse("DEMO.step", text.as_bytes()).unwrap();
    assert!(source.review(Some(Shape::Channel)).is_err());
    assert!(source.review(Some(Shape::Rectangular)).is_err());
    assert!(source.review(Some(Shape::Round)).is_err());
}

#[test]
fn both_sides_must_follow_the_whole_slot_and_rectangle() {
    use super::opening::{Stroke, identify};
    use std::f64::consts::PI;
    let line = |a, b| Stroke { a, b, arc: None };
    let p = |x, y| V(x, y, 0.);
    let on = tube::On::Face(tube::Face::Side);
    let arc = |x, y| Stroke { a: p(x, y), b: p(x, -y), arc: Some((p(x, 0.), 5., PI)) };
    let slot = [arc(22., -5.), line(p(22., 5.), p(8., 5.)), arc(8., 5.), line(p(8., -5.), p(22., -5.))];
    let got = identify(on, &slot, &slot).unwrap();
    assert_eq!(got.kind, tube::Kind::Slot { length: 24., width: 10., angle: 0. });
    assert_eq!(got.along, 15.);
    assert!(identify(on, &slot, &slot[1..]).is_err());
    let mut altered = slot;
    altered[2].arc.as_mut().unwrap().2 += 0.1;
    assert!(identify(on, &slot, &altered).is_err());
    let points = [p(10., 3.), p(10., 8.), p(1., 8.), p(1., 3.)];
    let rect: Vec<_> = (0..4).map(|i| line(points[i], points[(i + 1) % 4])).collect();
    assert_eq!(identify(on, &rect, &rect).unwrap().kind, tube::Kind::Rectangle { width: 9., height: 5., corner: 0. });
    let tri = [rect[0], rect[1], line(rect[2].a, rect[0].a)];
    assert!(matches!(identify(on, &tri, &tri).unwrap().kind, tube::Kind::Contour { .. }));
    assert!(identify(on, &tri, &rect).is_err());
}

#[test]
fn spline_span_must_follow_both_cylinders_between_the_vertices() {
    use super::geometry::{Model as Geometry, Surface};
    let wall = Surface { origin: V(0., 0., 0.), axis: V::X, radius: Some(40.), convex: true };
    let cut = Surface { origin: V(0., 0., 0.), axis: V::Z, radius: Some(5.), convex: false };
    let probe = |x: f64, y: f64, z: f64, forward: bool| -> Result<f64> {
        let mut m = Model::default();
        let a = m.point(V(5., 0., 40.));
        let b = m.point(V(x, y, z));
        let c = m.point(V((25. - 0.04_f64.powi(2)).sqrt(), 0.04, (1600. - 0.04_f64.powi(2)).sqrt()));
        let r = m.item(format!(
            "B_SPLINE_CURVE_WITH_KNOTS('',2,(#{a},#{b},#{c}),.UNSPECIFIED.,.F.,.F.,(3,3),(0.,1.),.UNSPECIFIED.)"
        ));
        let src = m.finish();
        let doc = p21::Document::parse(src.as_bytes())?;
        let model = Geometry { doc: &doc, scale: 1. };
        let s = super::spline::Spline::read(&model, doc.one(r as u64)?, true, &mut 1000)?;
        s.sweep(wall, cut, V::Z, forward)
    };
    assert!((probe(5., 0.02, 40., true).unwrap() - 0.008_f64.asin()).abs() < 1e-8);
    assert!(probe(5., 0.02, 40., false).is_err());
    assert!(probe(4.98, 0.02, 40., true).is_err());
    assert!(probe(5., 0.02, 40.1, true).is_err());
    assert!(probe(5., -0.01, 40., true).is_err());
}

// A sharp L with a hole through its wide leg. The short leg either
// finishes on a quarter circle or stops at a chamfered shoulder.
pub(crate) fn trimmed_angle(round: bool) -> String {
    let mut m = Model::default();
    let [hole, exit] = m.bore();
    let p = |x: f64, y: f64, z: f64| V(x, y - 40., z - 25.);
    let [a, b, c, d, e, f] = [(0., 0.), (80., 0.), (80., 4.), (4., 4.), (4., 50.), (0., 50.)].map(|(y, z)| p(0., y, z));
    let far = |q| q + V::X * 300.;
    m.plane(&[f, e, d, c, b, a], -V::X, None);
    m.plane(&[b, c, far(c), far(b)], V::Y, None);
    if round {
        let [top, inside, back, out] = [p(290., 0., 50.), p(290., 4., 50.), p(300., 4., 40.), p(300., 0., 40.)];
        let mut arc = |u, v, y, n| {
            let axis = m.place(p(290., y, 40.), n);
            let geom = m.item(format!("CIRCLE('',#{axis},10.)"));
            let (i, j) = (m.vertex(u).0, m.vertex(v).0);
            let edge = m.item(format!("EDGE_CURVE('',#{i},#{j},#{geom},.T.)"));
            m.edges.insert((i, j), edge);
            (edge, true)
        };
        let one = arc(back, inside, 4., -V::Y);
        let two = arc(top, out, 0., V::Y);
        let rim = [one, m.link(inside, top), two, m.link(out, back)];
        let wire = m.bound(&rim);
        let cyl = m.place(p(290., 0., 40.), V::Y);
        let surf = m.item(format!("CYLINDRICAL_SURFACE('',#{cyl},10.)"));
        m.face(&[wire], surf, true);
        m.plane(&[a, b, far(b), far(a)], -V::Z, Some((hole, true)));
        m.plane(&[c, d, far(d), far(c)], V::Z, Some((exit, false)));
        m.plane(&[d, e, inside, back, far(d)], V::Y, None);
        m.plane(&[e, f, top, inside], V::Z, None);
        m.plane(&[f, a, far(a), out, top], -V::Y, None);
        m.plane(&[far(a), far(b), far(c), far(d), back, out], V::X, None);
    } else {
        let short = |q| q + V::X * 270.;
        let [g, h, i] = [p(270., 10., 0.), p(295., 10., 0.), p(300., 15., 0.)];
        let up = |q| q + V::Z * 4.;
        m.plane(&[a, b, far(b), i, h, g, short(a)], -V::Z, Some((hole, true)));
        m.plane(&[c, d, short(d), up(g), up(h), up(i), far(c)], V::Z, Some((exit, false)));
        m.plane(&[d, e, short(e), short(d)], V::Y, None);
        m.plane(&[e, f, short(f), short(e)], V::Z, None);
        m.plane(&[f, a, short(a), short(f)], -V::Y, None);
        m.plane(&[short(a), g, up(g), short(d), short(e), short(f)], V::X, None);
        m.plane(&[g, h, up(h), up(g)], -V::Y, None);
        m.plane(&[h, i, up(i), up(h)], V::X - V::Y, None);
        m.plane(&[i, far(b), far(c), up(i)], V::X, None);
    }
    m.finish().replace("ADVANCED_BREP_SHAPE_REPRESENTATION", "SHAPE_REPRESENTATION")
}

#[test]
fn the_entire_leg_end_and_the_through_hole_survive_both_presentations() {
    for round in [false, true] {
        let text = trimmed_angle(round);
        let src = Source::parse("DEMO.step", text.as_bytes()).unwrap();
        for shape in [Shape::Angle, Shape::AngleMirrored] {
            let p = src.review(Some(shape)).unwrap().drawing;
            assert_eq!(p.length, 300.);
            assert_eq!(p.features.len(), 1);
            let end = p.ends.iter().find(|e| e.coped()).unwrap();
            if round {
                assert_eq!(end.tip_radius, Some(10.));
                let right = p.ends[1].coped();
                let path = tube::end_path(&p, right);
                let xs: Vec<_> = path.iter().map(|q| if right { p.length - q.p[0] } else { q.p[0] }).collect();
                assert!(xs.iter().any(|&v| (v - 10.).abs() < 1e-7));
                assert!(xs.iter().filter(|&&v| v > 0.1 && v < 9.9).count() > 5);
            } else {
                let cope = end.copes.iter().flatten().next().unwrap();
                assert_eq!((cope.setback, cope.land, cope.chamfer), (30., 10., 5.));
            }
        }
    }
    assert!(check(&trimmed_angle(true).replacen("10.)", "11.)", 1)).is_err());
}

#[test]
fn single_span_rational_edge_must_reduce_to_one_conic() {
    let input = pipe().replace(
        "/* sample */",
        "
        #9001=CARTESIAN_POINT('',(1.,0.,0.));
        #9002=CARTESIAN_POINT('',(1.,0.585786437626905,0.));
        #9003=CARTESIAN_POINT('',(0.585786437626905,1.,0.));
        #9004=CARTESIAN_POINT('',(0.,1.,0.));
        #9005=(BOUNDED_CURVE() B_SPLINE_CURVE(3,(#9001,#9002,#9003,#9004),.UNSPECIFIED.,.F.,.T.)
          B_SPLINE_CURVE_WITH_KNOTS((4,4),(0.,1.),.UNSPECIFIED.) CURVE() GEOMETRIC_REPRESENTATION_ITEM()
          RATIONAL_B_SPLINE_CURVE((1.,0.804737854124365,0.804737854124365,1.)) REPRESENTATION_ITEM(''));",
    );
    let read = |text: &str| {
        let doc = p21::Document::parse(text.as_bytes())?;
        spline::conic(&geometry::Model { doc: &doc, scale: 1. }, 9005, false)
    };
    let arc = read(&input).unwrap();
    assert!(arc.at(0.).near(V::Y) && arc.at(1.).near(V::X));
    assert!(arc.at(0.5).near((V::X + V::Y).unit().unwrap()));
    assert!(read(&input.replacen("0.585786437626905", "0.55", 1)).is_err());
    assert!(read(&input.replace("(4,4)", "(3,4)")).is_err());
}

#[test]
fn direct_solid_keeps_independent_bore_corners_and_checks_the_context() {
    let input = hollow_sample(false, 0., Some([2., 2.]));
    let plain = input.replace("ADVANCED_BREP_SHAPE_REPRESENTATION", "SHAPE_REPRESENTATION");
    let stock = check(&plain).unwrap().drawing.section;
    assert_eq!(stock.shape, Shape::Rectangular);
    assert_eq!((stock.width, stock.height, stock.wall), (80., 50., 3.));
    assert_eq!((stock.corner, stock.root), (Some(2.), Some(2.)));
    assert_eq!(stock.flat_limits(tube::Face::Top, true), (-35., 35.));
    let rep = plain.lines().find(|s| s.contains("SHAPE_REPRESENTATION(")).unwrap().split_once('=').unwrap().1;
    assert!(check(&input.replace("/* sample */", &format!("#9001={rep}"))).is_err());
    assert!(check(&hollow_sample(false, 0.5, Some([2., 2.]))).is_err());
}
