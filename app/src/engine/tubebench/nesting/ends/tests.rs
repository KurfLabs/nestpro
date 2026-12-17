use super::*;
use crate::engine::tubebench::{fixture, input::Input};
use crate::engine::tubecam::{CamContour, CamFace, CamPoint, face};

#[test]
fn the_end_pair_determines_the_code_and_an_unknown_target_must_stay_unresolved() {
    for (code, right, left) in [(1, 3, 1), (2, 2, 1), (3, 2, 2), (4, 1, 1), (5, 3, 2)] {
        assert_eq!(inferred(right, left), code);
        let mut c = TubeCam { part_kind: 99, ..Default::default() };
        let ix = tubecam::parse_xml(&format!("<index><PartType>{code}</PartType></index>")).unwrap();
        resolve(&mut c, &ix).unwrap();
        assert_eq!((c.part_kind, c.end_right, c.end_left), (code, right, left));
    }
    // TL481–482. Preserve a real mixed pair and never re-derive
    // the start from the type alone on a classified record.
    assert_eq!(inferred(1, 2), 3);
    let ix = tubecam::parse_xml("<index><PartType>3</PartType></index>").unwrap();
    let mut mixed = TubeCam { part_kind: 3, end_right: 1, end_left: 2, ..Default::default() };
    resolve(&mut mixed, &ix).unwrap();
    assert_eq!((mixed.end_right, mixed.end_left), (1, 2));
    assert!(Report::new(&mixed, 3, "cam").type_alone_loses_start);
    mixed.part_kind = 99;
    resolve(&mut mixed, &ix).unwrap();
    assert_eq!((mixed.end_right, mixed.end_left), (2, 2));
    assert!(!Report::new(&mixed, 99, "target").type_alone_loses_start);
    for (a, b) in [(0, 0), (2, 3), (1, 3), (3, 3), (0, 1), (3, 0)] {
        assert_eq!(inferred(a, b), 99)
    }
    for n in [0, 1, 4, 100, 101] {
        let mut c = TubeCam { part_kind: n, ..Default::default() };
        let ix = tubecam::parse_xml("<index><PartType>2</PartType></index>").unwrap();
        resolve(&mut c, &ix).unwrap();
        assert_eq!(c.part_kind, n);
    }
    for text in [
        "<index><PartType>6</PartType></index>",
        "<index><PartType>4</PartType><parttype>2</parttype></index>",
        "<index><PartType>1.5</PartType></index>",
    ] {
        let mut c = TubeCam { part_kind: 99, ..Default::default() };
        let ix = tubecam::parse_xml(text).unwrap();
        assert!(resolve(&mut c, &ix).is_err());
        assert_eq!(c.part_kind, 99);
    }
}

#[test]
fn only_a_target_end_index_can_complete_an_unknown_cam_type() {
    let missing = |v: &mut Vec<(String, String)>| {
        let t = &mut v.iter_mut().find(|r| r.0 == "0.1.0.0").unwrap().1;
        *t = t
            .replace("<tipo_pezzo>4", "<tipo_pezzo>99")
            .replace("<tipo_intestatura_dx>1", "<tipo_intestatura_dx>0")
            .replace("<tipo_intestatura_sx>1", "<tipo_intestatura_sx>0");
    };
    let bytes = fixture::square_ends(missing, false);
    let input = Input::read(&bytes, None).unwrap();
    assert!(!input.end_check.complete());
    assert_eq!(input.cam.part_kind, 99);
    let bytes = fixture::square_ends(
        |v| {
            missing(v);
            v.push(("1.4.0.0".into(), "<index><PartType>4</PartType></index>".into()));
        },
        false,
    );
    let input = Input::read(&bytes, None).unwrap();
    assert_eq!((input.cam.part_kind, input.cam.end_right, input.cam.end_left), (4, 1, 1));
    let r = &input.end_check;
    assert_eq!((r.recorded_type, r.origin, r.status), (99, "target", "match"), "{:?}", r.issue);
}

#[test]
fn printed_degrees_and_printed_distances_retain_the_last_digit() {
    for (x, expected) in [
        (392.0625, 392.063),
        (802.3225, 802.322),
        (1777.425, 1777.43),
        (368.5675, 368.568),
        (0.000001234565, 0.00000123457),
        (999999.5, 1000000.),
    ] {
        assert_eq!(six(x), expected, "{x}");
        assert_eq!(six(-x), -expected);
    }
    assert_eq!(six(six(399.123672) - six(-0.001726)), 399.126);
    assert_eq!(six(399.123672 + 0.001726), 399.125);
    let points = [(148f64, 2.38125), (153., 0.), (154., 0.)]
        .into_iter()
        .map(|(a, x)| {
            let (s, c) = a.to_radians().sin_cos();
            CamPoint { p: [x, -25. * s, 25. * c], v: [0., 0., 1.], ..Default::default() }
        })
        .collect();
    let cut = CamContour {
        kind: geo::OPEN_EDGE,
        faces: vec![CamFace { kind: face::CUT, points, ..Default::default() }],
        xmin: 0.,
        xmax: 2.38125,
        ..Default::default()
    };
    let cam = TubeCam { contours: vec![cut], end_left: 2, ..Default::default() };
    let mut end = End::new(&cam, false);
    end.derive(&cam, false).unwrap();
    assert_eq!(end.positions, 7);
    assert_eq!(end.runs, vec![[148, 154]]);
    assert_eq!(&end.profile[end.profile.len() - 2..], &[(153, -1.42109e-14), (154, 0.)]);
}

#[test]
fn independently_packed_square_ends_rebuild_and_report_both_shared_cuts() {
    let bytes = fixture::square_ends(|_| {}, true);
    let input = Input::read(&bytes, None).unwrap();
    let r = &input.end_check;
    assert!(r.complete(), "{:?}", r.issue);
    assert_eq!((r.status, r.packed_match, r.header_fields), ("match", Some(true), 31));
    assert_eq!((r.start.cut, r.separation.cut), (Some(1), Some(3)));
    assert_eq!(r.start.common.as_ref().unwrap().angle_deg, 359.);
    assert_eq!(r.separation.common.as_ref().unwrap().normal_offset_mm, 0.);
    assert_eq!(r.start.angle_deg, Some(180.));
    assert!(r.start.profile.is_empty());
    let mut draft = input.cam.clone();
    draft.part_kind = 2;
    assert!(!Report::estimate(&draft).complete());
}

fn mutate(block: &str, from: &str, to: &str) -> Report {
    let data = fixture::square_ends(
        |v| {
            let text = &mut v.iter_mut().find(|r| r.0 == block).unwrap().1;
            assert!(text.contains(from), "{from}");
            *text = text.replacen(from, to, 1)
        },
        false,
    );
    Input::read(&data, None).unwrap().end_check
}

#[test]
fn one_corrupt_entry_never_becomes_a_complete_end_check() {
    for (from, to) in [
        ("<Geo>1", "<Geo>3"),
        ("<AngIn>180", "<AngIn>179.99999"),
        ("<AngOut>180", "<AngOut>270"),
        ("DEMO-A", "DEMO-B"),
        ("<Gain>0", "<Gain>0.01"),
        ("<Ang>359", "<Ang>0"),
        ("<OffX>0", "<OffX>2"),
        ("<OffN>0", "<OffN>2"),
        ("<Reversed>0", "<Reversed>1"),
        ("<WeldAngle>0", "<WeldAngle>90"),
        ("<OffsetX>0", "<OffsetX>0.01"),
        ("<OffsetA>0", "<OffsetA>0.01"),
        ("<PartType>4", "<PartType>3"),
        ("<AngIn>", "<AngIn>180</AngIn><AngIn>"),
    ] {
        let r = mutate("0.3.0.0", from, to);
        assert!(!r.complete() && r.issue.is_some(), "{from}");
    }
    assert!(!mutate("0.2.0.0", "<Trim1>1", "<Trim1>2").complete());
    assert!(!mutate("0.1.0.0", "<irc_flag>1", "<irc_flag>0").complete());
}

#[test]
fn geometry_and_cutting_limits_cannot_be_exchanged_inside_the_old_tolerance() {
    for swapped in [false, true] {
        let bytes = fixture::square_ends(
            |v| {
                let field = if swapped { "XCutMin" } else { "XMin" };
                for (id, t) in v {
                    if id == "0.1.0.0" {
                        *t = t.replace("<x_min_geo>0", "<x_min_geo>-0.001").replace("<xmingeo>0", "<xmingeo>-0.001");
                    } else if id == "0.3.0.0" {
                        *t = t
                            .replacen(&format!("<{field}>0"), &format!("<{field}>-0.001"), 1)
                            .replace("<Length>300", "<Length>300.001")
                            .replace("<Geo>3</Geo><XMin>0", "<Geo>3</Geo><XMin>-0.001");
                    }
                }
            },
            false,
        );
        let input = Input::read(&bytes, None).unwrap();
        let r = &input.end_check;
        assert_eq!(r.complete(), !swapped, "{:?}", r.issue);
        assert_eq!(r.span_mm, 300.001);
        assert_eq!(r.geometry_mm, [-0.001, 300.]);
        assert_eq!(r.cut_limits_mm, [0., 300.]);
        if swapped {
            assert!(r.issue.as_ref().unwrap().contains("XMin"))
        }
    }
}
