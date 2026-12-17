use super::*;
const SQUARE: &[[f64; 2]] = &[[0., 0.], [2., 0.], [2., 2.], [0., 2.], [0., 0.]];
const MAIN: &str = ";pRst(0,0)\r\npath\r\n;pRst(-1,8)\r\n";
fn cut(path: &[[f64; 2]]) -> Cut {
    let path: Vec<_> = path
        .iter()
        .map(|&[x, y]| Point {
            output: None,
            position_mm: [x, y, 0.],
            tool: [0., 0., 1.],
            normal: [0., 0., 1.],
            turn_degrees: 0.,
            laser_switch: 0,
            joined: false,
            saved_wall_mm: Some(1.5),
            prepared_wall_mm: Some(1.5),
            split_gauge_unset: false,
            cam_front_degrees: Some(0.),
            before_join: None,
            stock: None,
        })
        .collect();
    Cut {
        motion: Default::default(),
        number: 1,
        operation: "Closed cut",
        kerf_side: 0,
        cam_kerf_requested: false,
        cam_kerf_applied: false,
        requested_head_down: false,
        head_down: false,
        program_lines: [1, 3],
        restarts: Default::default(),
        steady_rest: Default::default(),
        setup: Default::default(),
        x_range_mm: [0., 2.],
        from_mm: path[0].position_mm,
        to_mm: path.last().unwrap().position_mm,
        height_sample_mm: None,
        height_sample_tool: None,
        turned_sample_tool: None,
        turn_degrees: 0.,
        max_head_tilt_degrees: 0.,
        rapid_cut: false,
        release_face: None,
        points: path.len(),
        faces: vec![Face {
            role: "Cut",
            code: face::CUT,
            max_surface_angle_degrees: 0.,
            row_selection: Default::default(),
            assigned_row: 17,
            tracking: true,
            point_count: path.len(),
            path,
        }],
    }
}
fn report(a: Cut, b: Cut) -> Report {
    Report::compare(&[a], MAIN, &[b], MAIN)
}

#[test]
fn a_different_start_is_kept_even_when_the_entire_ordered_path_agrees() {
    let other = [[1., 0.], [2., 0.], [2., 2.], [0., 2.], [0., 0.], [1., 0.]];
    for (a, b) in [(SQUARE, other.as_slice()), (other.as_slice(), SQUARE)] {
        let r = report(cut(a), cut(b));
        Required::parse(" ordered, rows,tool, blocks").unwrap().check(&r).unwrap();
        assert!(Required::parse("entry,exit").unwrap().check(&r).is_err());
        let d = &r.cuts[0];
        assert!(d.ordered_gap_mm < 1e-9);
        assert!(d.phase_mm > 0.);
        assert_eq!(d.entry_gap_mm, 1.);
        assert_eq!(
            d.differences,
            [
                "approach",
                "entry",
                "finish",
                "exit",
                "changes",
                "points",
                "contacts",
                "faces",
                "front-angles",
                "depths",
                "supplied-contacts",
                "supplied-faces",
                "supplied-front-angles",
                "supplied-depths",
                "process-approach",
                "process-contacts",
                "process-faces",
                "process-front-angles",
                "process-depths",
                "span-points",
                "span-contacts",
                "span-faces",
                "span-front-angles",
                "span-depths"
            ]
        );
        let mut a = cut(a);
        let mut b = cut(b);
        a.operation = "Mark";
        b.operation = "Mark";
        assert!(!report(a, b).summary.all("ordered"));
    }
}

#[test]
fn same_edge_reversed_doubled_or_backtracked_is_a_different_pass() {
    let mut reversed = SQUARE.to_vec();
    reversed.reverse();
    let mut twice = SQUARE.to_vec();
    twice.extend_from_slice(&SQUARE[1..]);
    let mut back = SQUARE.to_vec();
    back.splice(1..1, [[1., 0.], [0., 0.]]);
    for p in [reversed, twice, back] {
        let r = report(cut(SQUARE), cut(&p));
        assert!(r.summary.all("entry") && r.summary.all("finish"));
        assert!(!r.summary.all("ordered"));
        assert!(r.summary.max_ordered_gap_mm > 0.1);
    }
}

#[test]
fn every_knot_counts_and_the_tool_can_differ_on_the_same_positions() {
    let a = [[0., 0.], [200., 0.]];
    let b = [[0., 0.], [0.9, 0.], [1., 0.1], [1.1, 0.], [200., 0.]];
    let r = report(cut(&a), cut(&b));
    assert!(r.summary.max_ordered_gap_mm >= 0.1);
    let mut b = cut(&a);
    b.faces[0].path[1].tool = [0., 1., 0.];
    let r = report(cut(&a), b);
    assert_eq!(
        r.cuts[0].differences,
        [
            "tool",
            "contacts",
            "front-angles",
            "depths",
            "supplied-contacts",
            "supplied-front-angles",
            "supplied-depths",
            "process-contacts",
            "process-front-angles",
            "process-depths",
            "span-contacts",
            "span-front-angles",
            "span-depths"
        ]
    );
    assert!((r.summary.max_tool_gap_degrees - 90.).abs() < 1e-8);
}

#[test]
fn starts_of_stages_switch_requests_and_release_positions_are_independent() {
    let split = |i: usize| {
        let mut c = cut(SQUARE);
        let tail = c.faces[0].path.split_off(i);
        c.faces[0].point_count = i;
        c.faces.push(Face {
            role: "Cut",
            code: face::CUT,
            max_surface_angle_degrees: 0.,
            row_selection: Default::default(),
            assigned_row: 18,
            tracking: false,
            point_count: tail.len(),
            path: tail,
        });
        c.faces[1].path[0].laser_switch = 2;
        c.release_face = Some(2);
        c
    };
    let mut b = split(3);
    b.height_sample_mm = Some([0.; 3]);
    let r = report(split(2), b);
    assert_eq!(
        r.cuts[0].differences,
        [
            "changes",
            "events",
            "sample",
            "release",
            "faces",
            "front-angles",
            "depths",
            "supplied-faces",
            "supplied-front-angles",
            "supplied-depths",
            "process-faces",
            "process-front-angles",
            "process-depths",
            "span-faces",
            "span-front-angles",
            "span-depths"
        ]
    );
    assert!(r.summary.all("contacts"));
    assert_eq!(r.cuts[0].contacts.first_changed_face, Some(1));
    assert!(Required::parse("stages,rows,switches,points,faces").unwrap().check(&r).is_err());
    Required::parse("stages,rows,switches,points").unwrap().check(&r).unwrap();
    assert!(Required::parse("all").unwrap().check(&r).is_err());
    let mut b = split(2);
    b.faces[1].assigned_row = 14;
    assert_eq!(report(split(2), b).cuts[0].differences, ["rows", "stages", "changes"]);
}

#[test]
fn cut_blocks_include_endings_but_exclude_program_headers() {
    let mut b = cut(SQUARE);
    b.program_lines = [2, 4];
    let b = [b];
    let a = [cut(SQUARE)];
    let whole = Report::compare(&a, MAIN, &b, &format!("other\r\n{MAIN}footer\r\n"));
    // A three-line example has no decoded cut setup. It may pass the other
    // checks but never the check for a complete program.
    Required(keys().filter(|key| !setup::KEYS.contains(key)).collect()).check(&whole).unwrap();
    assert!(Required::parse("all").unwrap().check(&whole).unwrap_err().contains("setup"));
    assert!(!whole.summary.all("setup"));
    assert!(whole.summary.all("blocks"));
    let different = Report::compare(&a, MAIN, &b, "header\n;pRst(0,0)\r\npath\n;pRst(-1,8)\r\n");
    assert_eq!(different.cuts[0].first_different_line, Some(2));
    assert_eq!(different.cuts[0].differences, ["blocks", "supplied-blocks", "process-blocks", "span-blocks"]);
    assert!(Required::parse("ordered,").is_err());
    assert!(Required::parse("entry,ure").is_err());
    for r in [Report::default(), Report::compare(&a, MAIN, &b, MAIN), Report::compare(&[], MAIN, &[], MAIN)] {
        assert!(!r.summary.all("blocks"));
        assert!(Required::parse("all").unwrap().check(&r).is_err());
    }
    let mut b = cut(SQUARE);
    b.faces[0].path.pop();
    assert!(report(cut(SQUARE), b).error.is_some());
}

#[test]
fn synthetic_angle_preparation_does_not_depend_on_output_detail() {
    use crate::engine::tubebench::{fixture, review, review_paths, score_file};
    let data = fixture::compact(|_| {});
    let summary = review(&data, None).unwrap();
    let detail = review_paths(&data, None, true).unwrap();
    let batch = score_file("DEMO", &data, None, 0);
    assert!(summary.trace[0].faces[0].path.is_empty());
    assert!(!detail.trace[0].faces[0].path.is_empty());
    let a = &summary.verification.native_study.preparation;
    assert_eq!(a, &detail.verification.native_study.preparation);
    assert_eq!(a, &batch.verification.native_study.preparation);
    assert_eq!(a.summary.cuts, 3, "{:?}", a.error);
    assert!(a.summary.all("release"));
    assert!(!a.summary.all("blocks"));
    assert!(a.cuts.iter().any(|item| item.differences.contains(&"ordered")));
    assert_eq!(a.cuts.len(), 3);
}

#[test]
fn supplying_the_requested_move_keeps_the_automatic_lift_result_independent() {
    let mut saved = cut(SQUARE);
    saved.requested_head_down = true;
    saved.head_down = true;
    let mut supplied = cut(SQUARE);
    supplied.requested_head_down = true;
    supplied.head_down = true;
    let a = [saved];
    let b = [cut(SQUARE)];
    let c = [supplied];
    let other = ";pRst(0,0)\r\nraised\r\n;pRst(-1,8)\r\n";
    let r = Report::with_travel(&a, MAIN, &b, other, Ok((&c, MAIN)));
    assert_eq!(
        (
            r.summary.original_down_requests,
            r.summary.original_head_down,
            r.summary.native_head_down,
            r.summary.supplied_head_down
        ),
        (1, 1, 0, 1)
    );
    assert_eq!(r.cuts[0].differences, ["blocks", "lift"]);
    Required::parse("supplied-lift,supplied-blocks").unwrap().check(&r).unwrap();
    assert!(Required::parse("all").unwrap().check(&r).is_err());
    let missing = Report::with_travel(&a, MAIN, &b, other, Ok((&b, MAIN)));
    assert!(missing.supplied_error.is_some());
    assert_eq!(missing.summary.count("supplied-blocks"), 0);
    let blocked = Report::with_travel(&a, MAIN, &b, other, Err("missing choice".into()));
    assert_eq!(blocked.cuts[0].supplied_head_down, None);
    Required::parse("ordered,entry").unwrap().check(&blocked).unwrap();
    assert!(Required::parse("supplied-lift").unwrap().check(&blocked).unwrap_err().contains("missing choice"));
    let different = Report::with_travel(&a, MAIN, &b, other, Ok((&c, ";pRst(0,0)\r\npath\n;pRst(-1,8)\r\n")));
    assert_eq!(different.cuts[0].supplied_first_different_line, Some(2));
    assert!(!different.summary.all("supplied-blocks"));
}

#[test]
fn matching_drawings_can_have_a_reversed_restart_side() {
    let mut a = cut(SQUARE);
    a.program_lines = [2, 5];
    let mut b = cut(SQUARE);
    b.program_lines = [1, 4];
    let first = ";pRst(0,0)\r\n;pRst(1,1,0,1,0,0,0,1,-1,0,0,21)\r\n;pRst(2,6,4,1,0,0,0,1,0,1,0,21)\r\n;pRst(-3,8)\r\n";
    let other = first.replace("(1,1,", "(1,1.001,").replace("1,0,1,0,21)", "1,0,-1,0,21)");
    let result = Report::compare(&[a], &format!("head\r\n{first}"), &[b], &other);
    assert!(result.summary.all("ordered"));
    assert!(!result.summary.all("restarts"));
    let t = &result.summary.span_restarts;
    assert_eq!(t.original_marks, 4);
    assert_eq!(t.identical_marks, 2);
    assert_eq!(t.paired_contacts, 2);
    assert_eq!((t.changed_sides, t.opposite_sides), (1, 1));
    let check = &result.cuts[0].restarts;
    assert_eq!(check.first_difference.as_ref().unwrap().fields, ["travel"]);
    let flipped = check.first_opposite.as_ref().unwrap();
    assert_eq!(flipped.fields, ["side"]);
    assert_eq!(flipped.original.as_ref().unwrap().line, 4);
    assert_eq!(flipped.native.as_ref().unwrap().line, 3);
    assert_eq!(flipped.original.as_ref().unwrap().contact.as_ref().unwrap().side, [0., 1., 0.]);
    for prefix in ["", "supplied-", "process-", "span-"] {
        let key = format!("{prefix}restart-sides");
        let error = Required::parse(&key).unwrap().check(&result).unwrap_err();
        assert!(error.contains("opposite") && error.contains("Restart 2") && error.contains("line 4"), "{error}");
    }
    let mut total = Counts::default();
    total.add(&result.summary);
    total.add(&result.summary);
    assert_eq!(total.restarts.opposite_sides, 2);
    assert_eq!(total.span_restarts.native_marks, 8);
}

#[test]
fn restart_lines_and_side_comparisons_have_separate_acceptance_criteria() {
    let a = ";pRst(0,0)\r\n;pRst(1,2,0,0,0,0,0,1,1,0,0,21)\r\n;pRst(-2,8)\r\n";
    let compare = |b: &str| Report::compare(&[cut(SQUARE)], a, &[cut(SQUARE)], b);
    let changed = a.replace("1,2,0", "1,2.1,0").replace("21)", "22)");
    for b in [changed, a.replace("\r\n", "\n")] {
        let r = compare(&b);
        assert!(r.summary.all("restart-sides"));
        assert!(!r.summary.all("restarts"));
        assert!(!r.summary.all("blocks"));
        assert_eq!(r.summary.restarts.paired_contacts, 1);
    }
    for b in [a.replace("(1,2,0", "(1,2,1"), a.replace(",1,1,0,0,21)", ",-1,1,0,0,21)"), MAIN.into()] {
        let r = compare(&b);
        assert!(!r.summary.all("restart-sides"));
        assert_eq!(r.summary.restarts.opposite_sides, 0);
        assert_eq!(r.summary.restarts.paired_contacts, 0);
        assert_eq!(r.summary.restarts.invalid_cuts, 0);
    }
    for invalid in [
        "head\r\ncut\r\nend\r\n".into(),
        a.replace("1,2,", "1,NaN,"),
        a.replace("1,2,", "3,2,"),
        a.replace("1,2,", "1,9,"),
        a.replace("21)", "21,0)"),
        a.replace("-2,8", "2,8"),
    ] {
        let r = compare(&invalid);
        assert!(r.summary.all("ordered"));
        assert!(!r.summary.all("restarts"));
        assert!(!r.summary.all("restart-sides"));
        assert_eq!(r.summary.restarts.invalid_cuts, 1, "{invalid}");
        assert!(r.cuts[0].restarts.error.is_some());
    }
}

#[test]
fn compare_contacts_without_rotation_interpolation_or_skipping_repeats() {
    let same = report(cut(SQUARE), cut(SQUARE));
    Required::parse(
        "contacts,supplied-contacts,process-contacts,span-contacts,faces,supplied-faces,process-faces,span-faces",
    )
    .unwrap()
    .check(&same)
    .unwrap();
    let a = [[0., 0.], [1., 0.], [2., 0.], [2., 0.]];
    let b = [[0., 0.], [1.05, 0.], [2., 0.], [2., 0.]];
    let r = report(cut(&a), cut(&b));
    Required::parse("points,ordered,entry,exit,faces,blocks").unwrap().check(&r).unwrap();
    assert!(!r.summary.all("contacts"));
    let data = &r.cuts[0].contacts;
    assert_eq!(data.first_failed_contact, Some(2));
    assert_eq!(data.gaps.as_ref().unwrap().position_mm.contact, 2);
    assert!((data.gaps.as_ref().unwrap().position_mm.gap - 0.05).abs() < 1e-9);
    assert!(Required::parse("span-contacts").unwrap().check(&r).unwrap_err().contains("contact 2"));
    let r = report(cut(&a), cut(&a[..3]));
    assert!(r.summary.all("ordered") && r.summary.all("blocks"));
    assert!(!r.summary.all("contacts"));
    assert!(r.cuts[0].contacts.gaps.is_none());
    assert_eq!((r.cuts[0].contacts.original, r.cuts[0].contacts.prepared), (4, 3));
    let mut c = cut(&a);
    c.faces[0].path[3].normal = [0., 1., 0.];
    let r = report(cut(&a), c);
    assert_eq!(r.cuts[0].contacts.first_failed_contact, Some(4));
    assert_eq!(r.cuts[0].contacts.gaps.as_ref().unwrap().normal_degrees.gap, 90.);
    assert!(r.summary.all("tool") && r.summary.all("faces") && !r.summary.all("contacts"));
    let mut c = cut(&a);
    c.faces[0].path[2].normal = [0.; 3];
    let r = report(cut(&a), c);
    assert!(r.cuts[0].contacts.gaps.is_none());
    assert!(!r.summary.all("contacts"));
}

#[test]
fn the_failed_contact_has_a_point_on_each_full_trace_including_the_lead() {
    let mut a = cut(SQUARE);
    let mut b = cut(SQUARE);
    let mut lead = cut(&[[-1., 0.], [0., 0.]]).faces.pop().unwrap();
    lead.code = face::LEAD_LINE;
    a.points += lead.point_count;
    a.faces.insert(0, lead);
    b.faces[0].path[2].position_mm[0] += 0.1;
    let data = contacts::Check::compare(&a, &b);
    assert_eq!(data.first_failed_contact, Some(3));
    assert_eq!((data.original_point, data.prepared_point), (Some(5), Some(3)));
    b.faces[0].path.pop();
    let mismatch = contacts::Check::compare(&a, &b);
    assert!(mismatch.original_point.is_none() && mismatch.prepared_point.is_none());
}

#[test]
fn gauge_readings_require_the_right_source_on_both_sides() {
    let keys = Required::parse("depths,supplied-depths,process-depths,span-depths").unwrap();
    let draw = |saved: bool, value, shift| {
        let mut c = cut(SQUARE);
        for p in &mut c.faces[0].path {
            p.prepared_wall_mm = (!saved).then_some(1.5);
            p.saved_wall_mm = saved.then_some(1.5);
        }
        let q = &mut c.faces[0].path[2];
        if saved {
            q.saved_wall_mm = value;
        } else {
            q.prepared_wall_mm = value;
        }
        q.position_mm[0] += shift;
        c
    };
    let original = || draw(true, Some(1.5), 0.);
    for (v, shift, status) in [
        (Some(1.500199), 0., "match"),
        (Some(1.500201), 0., "different"),
        (Some(-1.), 0., "missing"),
        (Some(f64::NAN), 0., "missing"),
        (None, 0., "missing"),
        (Some(1.5), 0.2, "unaligned"),
    ] {
        let r = report(original(), draw(false, v, shift));
        Required::parse("blocks").unwrap().check(&r).unwrap();
        let d = &r.cuts[0].contacts.depths;
        assert_eq!(d.status, status);
        assert_eq!(keys.check(&r).is_ok(), status == "match");
        if status == "different" {
            assert_eq!((d.first_difference, d.peak_mm.contact), (Some(3), 3));
            assert!(keys.check(&r).unwrap_err().contains("contact 3"));
        }
        if status == "missing" {
            assert_eq!((d.missing, d.first_missing), (1, Some(3)));
        }
        if status == "unaligned" {
            assert_eq!(d.compared, 0);
        }
    }
    assert!(keys.check(&report(original(), original())).is_err());
    let mut joined = draw(false, Some(1.5), 0.);
    joined.faces[0].path[2].joined = true;
    assert!(keys.check(&report(original(), joined)).is_err());
    let split = |unset| {
        let mut c = cut(SQUARE);
        c.faces[0].code = face::SCRAP_SPLIT;
        for p in &mut c.faces[0].path {
            p.saved_wall_mm = None;
            p.prepared_wall_mm = None;
            p.split_gauge_unset = unset;
        }
        c
    };
    let valid = report(split(true), split(true));
    let d = &valid.cuts[0].contacts.depths;
    assert_eq!((d.compared, d.unspecified_splits, d.missing), (0, 5, 0));
    keys.check(&valid).unwrap();
    assert!(keys.check(&report(split(true), split(false))).is_err());
    assert!(keys.check(&report(split(false), split(false))).is_err());
}

#[test]
fn missing_opposite_and_displaced_front_angles_never_earn_a_match() {
    let keys = Required::parse("front-angles,supplied-front-angles,process-front-angles,span-front-angles").unwrap();
    let draw = |v: Option<f64>, delta: f64| {
        let mut c = cut(SQUARE);
        c.faces[0].path[2].cam_front_degrees = v;
        c.faces[0].path[2].position_mm[0] += delta;
        c
    };
    let compare = |v, d| report(draw(Some(32.), 0.), draw(v, d));
    keys.check(&compare(Some(32.00009), 0.)).unwrap();
    for (v, d, status) in [
        (Some(32.00011), 0., "different"),
        (Some(-32.), 0., "different"),
        (None, 0., "missing"),
        (Some(32.), 0.5, "unaligned"),
    ] {
        let r = compare(v, d);
        Required::parse("blocks").unwrap().check(&r).unwrap();
        let f = &r.cuts[0].contacts.front;
        assert_eq!(f.status, status);
        if status == "missing" {
            assert_eq!((f.compared, f.missing), (4, 1))
        }
        if status == "different" {
            assert_eq!((f.first_difference, f.peak_degrees.contact), (Some(3), 3))
        }
        if status == "unaligned" {
            assert_eq!(f.compared, 0)
        }
        assert!(keys.check(&r).unwrap_err().contains("front"));
    }
    assert!(keys.check(&report(draw(None, 0.), draw(None, 0.))).is_err());
}

#[test]
fn a_tie_or_a_limit_reversal_can_explain_but_never_excuse_an_opposite_restart() {
    use crate::lt8::restart::{Decision, Pick, Step};
    let sample = |pick, rev, side| {
        let mut c = cut(SQUARE);
        let anchor = matches!(pick, Pick::Tie);
        c.restarts.totals.cuts = 1;
        c.restarts.totals.contacts = 1;
        c.restarts.totals.verified = 1;
        c.restarts.decisions.push(Decision {
            number: 1,
            line: 2,
            point: 1,
            row: 21,
            at: [1, 1],
            row_face: 1,
            step: Step {
                next: Some([1, 2]),
                fallback_axis: false,
                pick,
                projection_mm: if anchor { 0. } else { -1e-8 },
                margin_mm: if rev { -1e-8 } else { 0. },
                reversed: rev,
                direction: [side, 0., 0.],
            },
        });
        c
    };
    let base = ";pRst(0,0)\r\n;pRst(1,1,0,0,0,0,0,1,1,0,0,21)\r\n;pRst(-2,8)\r\n";
    let changed = base.replace("1,1,0,0,21)", "1,-1,0,0,21)");
    for (pick, rev) in [(Pick::Tie, false), (Pick::Second, true)] {
        let result = Report::compare(&[sample(pick, rev, 1.)], base, &[sample(Pick::Second, false, -1.)], &changed);
        let t = &result.summary.restarts;
        assert_eq!((t.traced_changes, t.opposite_sides), (1, 1));
        assert_eq!(t.opposite_tie_changes, usize::from(!rev));
        assert_eq!(t.opposite_limit_changes, usize::from(rev));
        assert!(!result.summary.all("restart-sides"));
        assert!(!result.summary.all("restarts"));
        let pair = &result.cuts[0].restarts.side_changes[0];
        assert!(pair.opposite);
        assert!(pair.summary().contains(if rev { "reversed" } else { "equal angles" }));
        assert_eq!(pair.original.step.direction[0], 1.);
    }
}
