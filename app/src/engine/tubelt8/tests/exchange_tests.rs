use super::*;

#[test]
fn forward_paths_keep_the_signed_face_limits_and_all_programs_after_packing() {
    let target = Profile { check_cam: true, ..profile() };
    for shape in [
        Shape::Round,
        Shape::Square,
        Shape::Rectangular,
        Shape::Angle,
        Shape::AngleMirrored,
        Shape::Channel,
        Shape::CChannel,
    ] {
        let mut p = design(shape);
        p.set_end(false, EndCut { bevel: 9., ..Default::default() }).unwrap();
        p.set_end(true, EndCut { bevel: 7., ..Default::default() }).unwrap();
        let (cam, _) = paths::make(&p, false, &target, "FE", &mut 250000).unwrap();
        for f in cam.contours.iter().flat_map(|c| &c.faces) {
            let bounds = |g: fn(&crate::engine::tubecam::CamPoint) -> f64| {
                f.points.iter().map(g).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), a| (lo.min(a), hi.max(a)))
            };
            assert_eq!(bounds(|q| q.ang_xz), (f.xz_min, f.xz_max));
            assert_eq!(bounds(|q| q.ang_yz), (f.yz_min, f.yz_max));
            assert_eq!(bounds(|q| q.tilt).1, f.cone_max);
            assert_eq!(bounds(|q| q.tilt_sr).1, f.cone_sr_max);
            assert_eq!(f.start, f.points[0]);
        }
        let mut study = Review::make("Demo", &[p], None, Target::Part(0), &target, "FE").unwrap();
        study.require_cam_check().unwrap();
        let c = study.programs[0].cam_check.as_mut().unwrap();
        assert_eq!(c.cuts, 5);
        assert_eq!(c.moves, 6);
        assert_eq!(c.samples, if shape.is_open() { 2 } else { 0 });
        assert!(c.packed_bytes > 0 && c.xml_bytes > c.packed_bytes && c.streams > 0);
        assert_eq!(c.frames.points, c.faces + c.points + 2 * c.samples + c.cuts * 4);
        assert_eq!(c.frames.reverse_points, c.cuts * 2 + c.samples);
        assert_eq!(c.frames.travel.reverse_endpoints, c.cuts * 2);
        c.frames.travel.require_recorded_travel(c.cuts, c.samples).unwrap();
        assert_eq!(c.frames.front_angles, c.frames.points);
        assert_eq!(c.frames.signed_limits, 4 * (c.faces + c.cuts + 1));
        assert_eq!(c.frames.angle_peaks, 2 * (c.faces + c.cuts + 1));
        assert_eq!(c.frames.incomplete_limits, 0);
        assert_eq!(c.frames.travel.forward_endpoints, 10);
        assert_eq!(c.outputs.len(), if shape.is_open() { 4 } else { 5 });
        assert_eq!(c.matched_outputs, c.outputs.len());
        c.status = "different";
        c.error = Some("Wrong cut.".into());
        assert!(study.require_cam_check().unwrap_err().contains("Wrong cut."));
        study.programs[0].cam_check = None;
        assert!(study.require_cam_check().is_err());
    }
}

#[test]
fn a_broken_travel_link_an_inherited_range_and_changed_lines_are_detected() {
    let target = profile();
    let m = &target.machine;
    let (cam, _) = paths::make(&design(Shape::Angle), false, &target, "FE", &mut 250000).unwrap();
    let mut posted = lt8::inspect(&cam, m, DATE, lt8::trace::Level::Off).unwrap();
    let trim = lt8::straight_trim(&cam, m, DATE).unwrap();
    let support = lt8calc::support_table(&cam, m).unwrap();
    let stock = (trim.main.as_str(), support.as_str(), None);
    let mut broken = cam.clone();
    broken.rapids[1].end.as_mut().unwrap().p[0] += 0.3;
    let r = exchange::Check::run(&broken, m, &posted, stock);
    assert_eq!(r.status, "unverified", "{r:?}");
    assert!(r.error.as_deref().unwrap().contains("Move 2"));
    assert_eq!(r.packed_bytes, 0);
    let mut broken = cam.clone();
    broken.contours[0].faces[0].xz_min -= 1.;
    let r = exchange::Check::run(&broken, m, &posted, stock);
    assert_eq!(r.status, "different", "{r:?}");
    assert!(r.error.unwrap().contains("angle range"));
    let i = posted.main.find('\n').unwrap() + 1;
    posted.main.insert_str(i, "changed");
    let r = exchange::Check::run(&cam, m, &posted, (stock.0, "different", None));
    assert_eq!(r.status, "different", "{r:?}");
    assert!(r.calculations_match && r.fields_match);
    assert_eq!(r.matched_outputs, 2);
    assert_eq!(r.outputs[0].first_different_line, Some(2));
    assert_eq!(r.outputs[2].first_different_line, Some(1));
}

#[test]
fn stock_check_needs_every_measurement_and_matches_resting_lines_by_angle() {
    use crate::engine::{
        bpf::{self, repack::draft},
        tubecam::{parse_xml, stock::Check},
    };
    let (cam, _) = paths::make(&design(Shape::CChannel), false, &profile(), "FE", &mut 250000).unwrap();
    let xml = String::from_utf8(bpf::unpack_xml(&draft::encode(&cam).unwrap().bytes).unwrap()).unwrap();
    let mut root = parse_xml(&xml).unwrap();
    let check = Check::inspect(&root, &cam);
    assert_eq!(check.status, "match");
    assert_eq!(check.planes, 4);
    assert_eq!(check.across_positions, 360);
    assert_eq!(check.support_positions, 360);
    fn at<'a>(n: &'a mut crate::engine::tubecam::Node, keys: &str) -> &'a mut crate::engine::tubecam::Node {
        let mut at = n;
        for tag in keys.split('/') {
            at = at.kids.iter_mut().find(|q| q.tag == tag).unwrap();
        }
        at
    }
    let planes = "info_tubo/sezione/piani_equilibrio";
    let list = at(&mut root, planes);
    list.kids.swap(0, 2);
    for (i, item) in list.kids.iter_mut().enumerate() {
        item.attrs = vec![("id".into(), (i + 1).to_string())];
    }
    assert_eq!(Check::inspect(&root, &cam).status, "match");
    for key in ["angolo", "angolo_glob_neg", "angolo_glob_pos", "angolo_loc_neg", "angolo_loc_pos"] {
        let mut other = root.clone();
        at(&mut other, &format!("{planes}/piano_equilibrio/{key}")).text = "30.12".to_string();
        assert_eq!(Check::inspect(&other, &cam).status, "different", "{key}");
    }
    for key in [
        "info_tubo/raggio_ingombro",
        "info_tubo/raggio_svincolo",
        "info_tubo/ingombri/ingombro/w",
        "info_tubo/ingombri/ingombro/w1",
        "info_tubo/sezione/superficie",
    ] {
        let mut other = root.clone();
        at(&mut other, key).text = "1111".into();
        assert_eq!(Check::inspect(&other, &cam).status, "different", "{key}");
    }
    for key in [
        "info_tubo/sezione/baricentro",
        "info_tubo/sezione/piani_equilibrio/piano_equilibrio/p_ini",
        "info_tubo/sezione/piani_equilibrio/piano_equilibrio/p_fin",
    ] {
        let mut other = root.clone();
        at(&mut other, key).attrs.retain(|(k, _)| k != "x");
        assert_eq!(Check::inspect(&other, &cam).status, "different");
    }
    at(&mut root, "info_tubo/ingombri/ingombro").kids.retain(|n| n.tag != "w1");
    let missing = Check::inspect(&root, &cam);
    assert_eq!(missing.status, "incomplete");
    assert_eq!(missing.across_positions, 359);
    let mut inch = cam;
    inch.cam_inch = true;
    assert_eq!(Check::inspect(&root, &inch).status, "unverified");
}

#[test]
fn a_reversed_stock_arc_matches_but_the_wrong_quadrant_or_a_duplicate_flat_fails() {
    use crate::engine::{
        bpf::{self, repack::draft},
        tubecam::{Node, parse_xml, stock::Check},
    };
    let mut p = design(Shape::Channel);
    p.section = Section::with_radii(Shape::Channel, 80., Some(50.), 3., Some(2.), Some(5.), Some(2.)).unwrap();
    let (cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
    let xml = String::from_utf8(bpf::unpack_xml(&draft::encode(&cam).unwrap().bytes).unwrap()).unwrap();
    let root = parse_xml(&xml).unwrap();
    let status = |n: &Node| Check::inspect(n, &cam).outline;
    let report = status(&root);
    assert_eq!(report.status, "match", "{report:?}");
    assert_eq!((report.inside, report.outside, report.lines, report.arcs), (0, 14, 8, 6));
    fn child<'a>(p: &'a mut Node, key: &str) -> &'a mut Node {
        p.kids.iter_mut().find(|n| n.tag == key).unwrap()
    }
    fn edges(p: &mut Node) -> &mut Vec<Node> {
        let mut n = p;
        for tag in ["info_tubo", "sezione", "profili", "profilo_esterno", "topologie"] {
            n = child(n, tag)
        }
        &mut n.kids
    }
    fn xyz(n: &mut Node, key: &str, v: [f64; 3]) {
        child(n, key).attrs = ["x", "y", "z"].into_iter().zip(v).map(|(k, x)| (k.into(), x.to_string())).collect();
    }
    let mut changed = root.clone();
    let list = edges(&mut changed);
    let i = list.iter().position(|n| n.child("asse_rif").is_some()).unwrap();
    // Bottom left outer turn. Traverse it from the bottom instead of the side.
    let arc = &mut list[i];
    xyz(arc, "normale", [-1., 0., 0.]);
    xyz(arc, "asse_rif", [0., 0., -0.002]);
    assert_eq!(status(&changed).status, "match");
    for (key, vector) in [
        ("normale", [0., 0., 1.]),
        ("normale", [1., 0., 0.]),
        ("centro", [1., -38., -23.]),
        ("asse_rif", [0., 0., -2.]),
        ("asse_rif", [0., 0., 0.]),
        ("asse_rif", [0., 0., 0.002]),
    ] {
        let mut bad = changed.clone();
        xyz(&mut edges(&mut bad)[i], key, vector);
        assert_eq!(status(&bad).status, "different", "{key} {vector:?}");
    }
    for (key, text) in [("angolo", "-90"), ("raggio", "2.1"), ("tipot", "2"), ("angolo", "NaN")] {
        let mut bad = changed.clone();
        child(&mut edges(&mut bad)[i], key).text = text.into();
        assert_eq!(status(&bad).status, "different");
    }
    let mut duplicate = root.clone();
    let list = edges(&mut duplicate);
    let l = list.iter().position(|n| n.child("p_ini").is_some()).unwrap();
    let m = list.iter().rposition(|n| n.child("p_ini").is_some()).unwrap();
    list[m].kids = list[l].kids.clone();
    assert!(status(&duplicate).error.unwrap().contains("repeated"));
    edges(&mut duplicate).remove(m);
    assert!(status(&duplicate).error.unwrap().contains("count"));
    let mut missing = root;
    child(child(&mut missing, "info_tubo"), "sezione").kids.retain(|n| n.tag != "profili");
    assert_eq!(status(&missing).status, "missing");
    assert_eq!(Check::inspect(&missing, &cam).status, "incomplete");

    // TU824. Reversing the sweep alone on a semicircle leaves both
    // endpoints in place but cuts the wrong half of the circle.
    let (oval, _) = paths::make(&design(Shape::FlatOval), false, &profile(), "FE", &mut 250000).unwrap();
    let xml = String::from_utf8(bpf::unpack_xml(&draft::encode(&oval).unwrap().bytes).unwrap()).unwrap();
    let root = parse_xml(&xml).unwrap();
    let read = |n: &Node| Check::inspect(n, &oval).outline;
    let report = read(&root);
    assert_eq!(report.status, "match", "{report:?}");
    assert_eq!((report.inside, report.outside, report.lines, report.arcs), (4, 4, 4, 4));
    for angle in ["-180", "90", "179.9", "360"] {
        let mut damaged = root.clone();
        child(&mut edges(&mut damaged)[1], "angolo").text = angle.into();
        assert_eq!(read(&damaged).status, "different", "{angle}");
    }
    let mut reversed = root;
    xyz(&mut edges(&mut reversed)[1], "normale", [-1., 0., 0.]);
    assert_eq!(read(&reversed).status, "different");
    xyz(&mut edges(&mut reversed)[1], "asse_rif", [0., 0., -0.025]);
    assert_eq!(read(&reversed).status, "match");
}

#[test]
fn reverse_samples_follow_the_destination_and_detect_a_valid_point_on_the_wrong_cut() {
    use crate::engine::{
        bpf::{self, repack::draft},
        tubecam::{self, Node},
    };
    let mut p = design(Shape::Channel);
    p.split_scrap(0, Face::Bottom, 0., 0.15).unwrap();
    let (mut cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
    cam.rapids[1].kind = 10;
    let xml = String::from_utf8(bpf::unpack_xml(&draft::encode(&cam).unwrap().bytes).unwrap()).unwrap();
    let mut root = tubecam::parse_xml(&xml).unwrap();
    fn child<'a>(n: &'a mut Node, key: &str) -> &'a mut Node {
        n.kids.iter_mut().find(|v| v.tag == key).unwrap()
    }
    fn reverse(n: &mut Node, i: usize) -> &mut Node {
        &mut child(n, "rapidi_invertiti").kids[i]
    }
    let inspect = |n: &Node| tubecam::from_root(n, "", "").unwrap().frame_check.travel;
    let t = inspect(&root);
    assert_eq!(t.error, None);
    t.require_travel(6, 2).unwrap();
    assert_eq!(t.reverse_order, [6, 5, 4, 2, 3, 1]);
    assert_eq!(t.split_pairs, 1);
    assert_eq!(t.reverse_samples, [6, 1]);
    assert_eq!(t.requested_transfers, 1);
    assert!(t.reverse_down_before.is_empty());
    assert_eq!((t.reverse_modes, t.forward_modes), (7, 7));
    assert_eq!((t.forward_endpoints, t.reverse_endpoints), (12, 12));
    // A valid alternate request describes this destination only.
    child(reverse(&mut root, 2), "tipo").text = "10".into();
    let t = inspect(&root);
    assert_eq!(t.reverse_down_before, [4]);
    assert_eq!(t.requested_transfers, 1);
    let mut swapped = root.clone();
    let a = child(reverse(&mut swapped, 5), "funzioni").clone();
    *child(reverse(&mut swapped, 0), "funzioni") = a;
    assert!(inspect(&swapped).error.unwrap().contains("height sample for cut 6"));
    let mut missing = root.clone();
    reverse(&mut missing, 0).kids.retain(|n| n.tag != "funzioni");
    assert!(inspect(&missing).error.unwrap().contains("cut 6"));
    let mut duplicate = root.clone();
    let a = child(reverse(&mut duplicate, 5), "funzioni");
    a.kids.push(a.kids[0].clone());
    assert!(inspect(&duplicate).error.unwrap().contains("matching machine"));
    let group = child(reverse(&mut duplicate, 5), "funzioni");
    group.kids[1].attrs = vec![("id".into(), "2".into())];
    child(&mut group.kids[1], "funzione").attrs = vec![("id".into(), "123".into())];
    assert!(inspect(&duplicate).error.is_none());
    for (j, mode) in [(0, "10"), (1, "99"), (2, "0"), (3, "bad"), (5, "40"), (6, "10")] {
        let mut broken = root.clone();
        child(reverse(&mut broken, j), "tipo").text = mode.into();
        assert!(inspect(&broken).error.unwrap().contains("travel type"), "{j}");
    }
    for key in ["accensione", "spessore", "raggiatura", "ang_fronte"] {
        let mut broken = root.clone();
        let v = child(child(reverse(&mut broken, 2), "pt_inizio"), key);
        v.text = if key != "accensione" {
            "8.5"
        } else if v.text.trim() == "0" {
            "2"
        } else {
            "0"
        }
        .into();
        assert!(inspect(&broken).error.unwrap().contains("endpoint of cut 5"), "{key}");
    }
    let mut wrong = root.clone();
    let outward = child(&mut wrong, "rapidi").kids.clone();
    child(&mut wrong, "rapidi_invertiti").kids = outward;
    let t = inspect(&wrong);
    assert_eq!(t.error, None);
    assert_eq!(t.order_matches, Some(false));
    assert!(t.require_travel(6, 2).unwrap_err().contains("alternate order"));
    let mut early = root;
    let r = early.kids.pop().unwrap();
    early.kids.insert(1, r);
    assert!(inspect(&early).error.unwrap().contains("reader stops"));
}
