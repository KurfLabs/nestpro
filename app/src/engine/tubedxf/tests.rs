use super::*;
use tube::{Face, Section};

fn entities(paths: &str) -> String {
    format!("0\nSECTION\n2\nENTITIES\n{paths}0\nENDSEC\n0\nEOF\n")
}
fn line(layer: &str, x: f64, y: f64, u: f64, v: f64) -> String {
    format!("0\nLINE\n8\n{layer}\n10\n{x}\n20\n{y}\n11\n{u}\n21\n{v}\n")
}
fn circle(layer: &str, x: f64, y: f64, r: f64) -> String {
    format!("0\nCIRCLE\n8\n{layer}\n10\n{x}\n20\n{y}\n40\n{r}\n")
}
fn arc(x: f64, a: i32, b: i32) -> String {
    format!("0\nARC\n8\nCut\n10\n{x}\n20\n0\n40\n4\n50\n{a}\n51\n{b}\n")
}
fn read(paths: &str) -> Source {
    Source::read(entities(paths).as_bytes(), 1.).unwrap()
}
fn tube(shape: Shape) -> TubePart {
    let h = match shape {
        Shape::Round | Shape::Square => None,
        _ => Some(50.),
    };
    let corner = (shape != Shape::Round).then_some(0.);
    let s = Section::new(shape, 80., h, 3., corner).unwrap();
    TubePart::new("DEMO", 0, "Steel", s, 360., 1).unwrap()
}
fn place() -> Placement {
    Placement { on: On::Face(Face::Bottom), along: 120., across: 0., angle: 0., drawing_zero: false, mirror: false }
}
fn on(src: &Source, shape: Shape, v: Placement) -> Result<Proposal, String> {
    src.propose(&tube(shape), &src.defaults, v)
}
fn issue(src: &Source) -> String {
    on(src, Shape::Channel, place()).err().expect("should have been refused")
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-7, "{a} vs {b}")
}
pub(crate) fn demo() -> String {
    entities(&(circle("Drill", -18., -3., 4.) + &circle("Drill", 18., 3., 4.) + &line("ETCH", -4., -1., 4., 1.)))
}

#[test]
fn a_pattern_keeps_its_pitch_mark_and_order_on_open_and_closed_faces() {
    let src = Source::read(demo().as_bytes(), 1.).unwrap();
    for (shape, face) in [
        (Shape::Channel, Face::Bottom),
        (Shape::CChannel, Face::Side),
        (Shape::CChannelMirrored, Face::OtherSide),
        (Shape::Angle, Face::Bottom),
        (Shape::AngleMirrored, Face::OtherSide),
        (Shape::Rectangular, Face::Top),
        (Shape::Square, Face::Side),
    ] {
        let v = Placement { on: On::Face(face), ..place() };
        let p = on(&src, shape, v).unwrap();
        assert_eq!((p.report.openings, p.report.marks), (2, 1));
        let [m, a, b] = &p.part.features[..] else { panic!() };
        assert!(m.kind.marking());
        assert!(matches!(a.kind, Kind::Hole{diameter} if diameter==8.));
        near(a.along, 102.);
        near(a.across, -3.);
        near(b.along, 138.);
        near(b.across, 3.);
        assert_eq!(p.report.features[0].layer, "ETCH");
        assert_eq!(p.report.features[0].number, 1);
        assert_eq!(p.report.features[2].number, 3);
        assert_ne!(p.report.review_sha256, p.report.source.source_sha256);
        assert_eq!(p.report.review_sha256.len(), 64);
    }
    assert!(on(&src, Shape::Angle, Placement { on: On::Face(Face::Top), ..place() }).is_err());
}

#[test]
fn reference_is_shared_by_all_objects_and_mirror_precedes_rotation() {
    let src = read(&(circle("A", 10., 2., 3.) + &circle("A", 28., 6., 4.)));
    let p =
        on(&src, Shape::Channel, Placement { mirror: true, angle: 90., drawing_zero: true, across: -15., ..place() })
            .unwrap();
    assert_eq!(p.report.reference_mm, [0.; 2]);
    let [a, b] = &p.part.features[..] else { panic!() };
    near(a.along, 122.);
    near(a.across, -5.);
    near(b.along, 126.);
    near(b.across, 13.);
    let r = on(&src, Shape::Channel, place()).unwrap();
    assert_eq!(r.report.reference_mm, [19.5, 4.5]);
    near(r.part.features[0].along, 110.5);
    assert_ne!(p.report.review_sha256, r.report.review_sha256);
}

#[test]
fn round_patterns_use_arc_length_or_one_projection_direction() {
    let src = Source::read(demo().as_bytes(), 1.).unwrap();
    let v = Placement { on: On::Around(1.), ..place() };
    let p = on(&src, Shape::Round, v).unwrap();
    for (a, offset) in p.part.features[1..].iter().zip([-3., 3.]) {
        let On::Around(deg) = a.on else { panic!() };
        near(deg, (1. - (offset / 40f64).to_degrees()).rem_euclid(360.));
        near(a.across, 0.);
    }
    assert!(on(&src, Shape::Round, Placement { across: 1., ..v }).is_err());
    let r = on(&src, Shape::Round, Placement { on: On::Projected(1.), across: 1., ..v }).unwrap();
    for (a, offset) in r.part.features[1..].iter().zip([-2., 4.]) {
        assert_eq!(a.on, On::Projected(1.));
        near(a.across, offset);
    }
    let src = read(&(circle("A", 0., -125., 3.) + &circle("A", 25., 125., 3.)));
    assert!(on(&src, Shape::Round, v).err().unwrap().contains("full turn"));
}

fn window(gap: f64, layer: &str) -> String {
    line("Cut", 0., 0., 12., 0.)
        + &line("Cut", 12., 9., 12. + gap, 0.)
        + &line("Cut", 0., 9., 0., 0.)
        + &line(layer, 0., 9., 12., 9.)
}

#[test]
fn reversed_lines_join_only_within_tolerance_and_layer() {
    let r = on(&read(&window(0., "Cut")), Shape::Channel, place()).unwrap();
    let f = &r.report.features[0];
    assert_eq!(f.kind, "rectangle");
    assert_eq!(f.objects.len(), 4);
    assert_eq!(
        on(&read(&window(0., "Cut")), Shape::Channel, Placement { angle: 34., ..place() }).unwrap().report.features[0]
            .kind,
        "contour"
    );
    let r = on(&read(&window(0.009, "Cut")), Shape::Channel, place()).unwrap();
    near(r.report.largest_join_mm, 0.009);
    assert!(issue(&read(&window(0.011, "Cut"))).contains("open cut"));
    assert!(issue(&read(&window(0., "Other"))).contains("open cut"));
}

#[test]
fn branches_are_ambiguous_for_cuts_and_separate_strokes_for_marks() {
    let branch = line("A", 0., 0., 10., 0.) + &line("A", 0., 0., 0., 4.) + &line("A", 0., 0., -8., 0.);
    let mut src = read(&branch);
    assert!(issue(&src).contains("branches"));
    src.defaults.insert("A".into(), Role::Mark);
    assert_eq!(on(&src, Shape::Channel, place()).unwrap().report.marks, 3);
}

#[test]
fn only_true_circles_and_tangent_obrounds_become_primitives() {
    let circle = arc(0., 0, 180) + &arc(0., 180, 360);
    assert_eq!(on(&read(&circle), Shape::Channel, place()).unwrap().report.features[0].kind, "hole");
    assert!(on(&read(&(arc(0., 0, 180) + &arc(0., 0, 180))), Shape::Channel, place()).is_err());
    let slot = arc(0., 90, 270) + &line("Cut", 0., 4., 12., 4.) + &line("Cut", 0., -4., 12., -4.) + &arc(12., 270, 90);
    let p = on(&read(&slot), Shape::Channel, Placement { angle: 25., ..place() }).unwrap();
    let Kind::Slot { length, width, angle } = p.part.features[0].kind else { panic!() };
    near(length, 20.);
    near(width, 8.);
    near(angle, 25.);
    let inset = slot.replacen("50\n90\n51\n270", "50\n270\n51\n90", 1);
    assert_eq!(on(&read(&inset), Shape::Channel, place()).unwrap().report.features[0].kind, "contour");
}

#[test]
fn declared_units_override_the_fallback_and_unlabelled_drawings_can_use_inches() {
    let body = entities(&circle("A", 0., 0., 0.2));
    for (units, fallback, mm, declared) in [
        ("", 25.4, 25.4, false),
        ("0", 1., 1., false),
        ("1", 1., 25.4, true),
        ("4", 25.4, 1., true),
        ("5", 1., 10., true),
    ] {
        let header = if units.is_empty() {
            String::new()
        } else {
            format!("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n{units}\n0\nENDSEC\n")
        };
        let src = Source::read((header + &body).as_bytes(), fallback).unwrap();
        assert_eq!(src.units(), (mm, declared));
        let p = on(&src, Shape::Channel, place()).unwrap();
        let Kind::Hole { diameter } = p.part.features[0].kind else { panic!() };
        near(diameter, 0.4 * mm);
    }
}

#[test]
fn no_silent_flattening_or_incomplete_layer() {
    let c = circle("A", 0., 0., 4.);
    let s = read(&(c.clone() + "30\n10\n"));
    near(on(&s, Shape::Angle, place()).unwrap().report.elevation_mm, 10.);
    let s = read(&(c.clone() + &line("ETCH", 12., 2., 18., 2.) + "30\n0\n31\n1\n"));
    assert!(issue(&s).contains("Z level"));
    let mut s = read(&(c.clone() + "0\nTEXT\n8\nA\n10\n0\n20\n2\n40\n1\n1\nDEMO\n" + &circle("B", 20., 0., 4.)));
    assert!(issue(&s).contains("text"));
    s.defaults.insert("A".into(), Role::Ignore);
    assert_eq!(on(&s, Shape::Angle, place()).unwrap().report.openings, 1);
    let s = read(&(c.clone() + &circle("P", 40., 0., 2.) + "67\n1\n"));
    assert_eq!(s.inventory(&s.defaults).paper_space_omitted, 1);
    assert_eq!(s.defaults.len(), 1);
    let body = entities(&c);
    assert!(Source::read(body.trim_end_matches("0\nEOF\n").as_bytes(), 1.).is_err());
    assert!(Source::read(body.replace("10\n0", "a\n0").as_bytes(), 1.).is_err());
}

fn insert(path: &str, sx: f64, sy: f64) -> String {
    let blocks = format!("0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nB\n10\n0\n20\n0\n{path}0\nENDBLK\n0\nENDSEC\n");
    blocks + &entities(&format!("0\nINSERT\n8\nDrill\n2\nB\n10\n16\n20\n2\n41\n{sx}\n42\n{sy}\n"))
}
#[test]
fn inserts_preserve_reflected_holes_and_keep_a_stretched_one_as_an_outline() {
    let path = circle("0", 4., 0., 3.);
    for (x, y, kind) in [(-2., 2., "hole"), (2., 1., "contour")] {
        let s = Source::read(insert(&path, x, y).as_bytes(), 1.).unwrap();
        let p = on(&s, Shape::Channel, Placement { drawing_zero: true, ..place() }).unwrap();
        assert_eq!(p.report.features[0].layer, "Drill");
        assert_eq!(p.report.features[0].kind, kind);
        near(p.part.features[0].along, 120. + 16. + 4. * x);
        near(p.part.features[0].across, 2.);
        match &p.part.features[0].kind {
            Kind::Hole { diameter } => near(*diameter, 12.),
            Kind::Contour { points } => {
                assert!(points.len() > 10);
                for &[x, y] in points {
                    assert!(((x / 6.).powi(2) + (y / 3.).powi(2) - 1.).abs() < 0.01);
                }
            }
            _ => panic!(),
        }
    }
    let s = read(&(path + "210\n0\n220\n0\n230\n-1\n"));
    let p = on(&s, Shape::Channel, Placement { drawing_zero: true, ..place() }).unwrap();
    near(p.part.features[0].along, 116.);
}

#[test]
fn broken_sections_blocks_vertices_and_ambiguous_values_cannot_change_a_cut() {
    let c = circle("A", 1., 2., 3.);
    let blocks = insert(&c, 1., 1.);
    let old_poly = "0\nPOLYLINE\n8\nETCH\n70\n0\n0\nVERTEX\n10\n0\n20\n0\n0\nVERTEX\n10\n1\n20\n1\n0\nSEQEND\n";
    assert!(Source::read(entities(old_poly).as_bytes(), 1.).is_ok());
    for path in [
        blocks.replace("0\nENDBLK\n", ""),
        blocks.replace("41\n1", "41\n0"),
        blocks.replace("41\n1", "41\n1\n70\n-1"),
        blocks.replace("41\n1", "41\n1\n71\nNaN"),
        blocks.replace("BLOCK\n2\nB", "BLOCK\n2\nB\n0\nENDBLK\n0\nBLOCK\n2\nb"),
        entities(&c).replace("10\n1", "10\n1\n10\n12"),
        entities(&c).replace("10\n1", "10\n1\n39\n1"),
        entities(&c).replace("10\n1", "10\n1\n67\n2"),
        entities(&c).replace("10\n1", "10\n1\n210\n0\n220\n0\n230\n0"),
        entities(old_poly).replace("0\nSEQEND\n", ""),
        entities(&c).replace("0\nEOF\n", "0\nENDSEC\n0\nEOF\n"),
        entities(&c).replace("0\nEOF\n", "0\nLINE\n0\nEOF\n"),
        entities(&c).replace("0\nEOF\n", &entities(&c)),
        entities(&c).replace("0\nEOF\n", "0\nEOF\n2\nEXTRA\n"),
        format!("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n99\n0\nENDSEC\n{}", entities(&c)),
    ] {
        assert!(Source::read(path.as_bytes(), 1.).is_err(), "{path}");
    }
}

#[test]
fn invisible_marking_missing_block_and_bend_objects_are_explained_before_import() {
    let data = circle("A", 0., 0., 4.)
        + &line("ETCH", 0., 2., 2., 1.)
        + "60\n1\n"
        + &line("BEND", 0., 0., 12., 0.)
        + "0\nINSERT\n8\nDetail\n2\nMISSING\n10\n15\n20\n1\n";
    let mut s = read(&data);
    let inv = s.inventory(&s.defaults);
    assert_eq!(inv.layers.iter().filter(|v| v.role == "ignore").count(), 2);
    assert_eq!(inv.layers.iter().find(|v| v.name == "Detail").unwrap().omitted, 1);
    assert!(issue(&s).contains("Detail"));
    s.defaults.insert("Detail".into(), Role::Ignore);
    let proposal = on(&s, Shape::Channel, place()).unwrap();
    assert_eq!(proposal.report.openings, 1);
    assert_eq!(proposal.report.marks, 0);
}

#[test]
fn a_repeated_block_never_leaves_a_partial_pattern() {
    let file = insert(&line("0", 0., 0., 1., 0.), 1., 1.).replace("41\n1", "70\n5000\n44\n4\n41\n1");
    let err = Source::read(file.as_bytes(), 1.).err().unwrap();
    assert!(err.contains("4096"));
}

fn rectangular_path(layer: &str, x: f64, y: f64) -> String {
    format!("0\nLWPOLYLINE\n8\n{layer}\n90\n4\n70\n1\n10\n0\n20\n0\n10\n{x}\n20\n0\n10\n{x}\n20\n{y}\n10\n0\n20\n{y}\n")
}

#[test]
fn use_a_window_over_two_channel_heels_but_stop_before_a_free_edge() {
    let s = Section::with_radii(Shape::Channel, 100., Some(60.), 4., Some(2.), Some(6.), Some(2.)).unwrap();
    let p = TubePart::new("DEMO", 0, "Steel", s, 360., 1).unwrap();
    let v = Placement { on: On::Face(Face::Side), drawing_zero: true, ..place() };
    let s = read(&rectangular_path("Cut", 24., -2. * p.section.heel_pitch().unwrap()));
    let w = s.propose(&p, &s.defaults, v).unwrap();
    assert_eq!(w.report.features[0].kind, "contour");
    assert!(w.report.features[0].crosses_corner);
    assert!(tubeprogram::part(&w.part).is_ok());
    let s = read(&rectangular_path("Cut", 24., -190.));
    assert!(s.propose(&p, &s.defaults, v).err().unwrap().contains("free edge"));
    assert!(p.features.is_empty());
}

#[test]
fn refuse_crossed_paths_overlaps_full_turns_and_incomplete_roles() {
    let a = rectangular_path("Cut", 12., 8.);
    let crossed = a.replace("10\n12\n20\n0\n10\n12\n20\n8", "10\n12\n20\n8\n10\n12\n20\n0");
    assert!(issue(&read(&crossed)).contains("cross"));
    let s = read(&(a + &circle("B", 12., 4., 4.)));
    assert!(on(&s, Shape::Channel, place()).is_err());
    let mut layers = s.defaults.clone();
    layers.remove("B");
    assert!(s.propose(&tube(Shape::Channel), &layers, place()).is_err());
    let s = read(&circle("A", 0., 0., 4.));
    let first = on(&s, Shape::Angle, place()).unwrap();
    let original = first.part.clone();
    assert!(s.propose(&first.part, &s.defaults, place()).is_err());
    assert_eq!(first.part, original);
    assert!(on(&s, Shape::Channel, Placement { angle: 361., ..place() }).is_err());
}

#[test]
fn only_a_complete_face_pattern_can_be_read_back_after_the_source_changes() {
    let d = crate::testdir::TestDir::made("face_dxf_digest");
    let path = d.join("DEMO.dxf");
    let body = demo();
    std::fs::write(&path, &body).unwrap();
    let s = Source::open(&path, 1.).unwrap();
    s.unchanged(&path).unwrap();
    std::fs::write(&path, body.replace("Drill", "PATCH")).unwrap();
    assert!(s.unchanged(&path).is_err());
    std::fs::remove_file(&path).unwrap();
    assert!(s.unchanged(&path).is_err());
}
