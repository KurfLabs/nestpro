use super::*;
use crate::engine::{
    tubebench::{demo, fixture},
    tubecam,
};
use crate::lt8::{self, Face, Machine, Settings, inspect, set_paths, set_trc};

fn point(x: f64, turn: f64) -> Pt {
    let (y, z) = turn.to_radians().sin_cos();
    Pt { p: [x, 0., 20.], n: [0., 0., 1.], v: [0., y, z], ..Default::default() }
}
fn test_group<'a>(s: &'a Settings) -> (Writer<'a>, Geo, trace::Cut) {
    let make = |kind, xs: &[f64]| Face {
        kind,
        row: 12,
        flat: true,
        sensor: true,
        pts: xs.iter().map(|x| point(*x, 0.)).collect(),
        ..Default::default()
    };
    let mut g = Geo {
        faces: vec![
            make(face::LEAD_LINE, &[0., 0., 2., 3.]),
            make(face::CUT, &[3., 3., 15., 21., 23., 24., 25.]),
            make(face::EXIT_ALONG, &[25., 25., 27., 28.]),
        ],
        len: 25.,
        first_cut: 1,
        last_cut: 1,
        ..Default::default()
    };
    g.faces[1].pts[3].v = point(0., 12.).v;
    let mut w = Writer { s: Some(s), motion_sources: Some(vec![]), ..Default::default() };
    set_paths(&mut g, &[], false, s);
    set_trc(&mut g, s.trc_len, &point(-3., 0.), &point(30., 0.), -6.);
    w.contour(&mut g, 0, &[], &[], None).unwrap();
    let settings = crate::lt8calc::CutSettings {
        rapid_cut: false,
        kerf_side: 0,
        requested_head_down: false,
        head_down: false,
        sample_turn: None,
    };
    let mut cut = trace::capture(
        trace::Level::Points,
        &tubecam::CamContour::default(),
        &g,
        None,
        1,
        [1, w.lines.len()],
        settings,
    );
    review(&w, &g, None, &mut cut);
    assert!(cut.motion.totals.complete(), "{:?}", cut.motion.issue);
    (w, g, cut)
}

#[test]
fn read_back_each_field_and_reject_wrong_line_ownership() {
    let s = Settings::of(&Machine::default());
    let (mut w, g, mut cut) = test_group(&s);
    let mut tested = 0;
    let mut guards = 0;
    for i in 0..w.lines.len() {
        let line = w.lines[i].clone();
        if !decode::outside(&line) {
            continue;
        }
        let (guard, body) = decode::command(&line);
        let mut corrupt = vec![String::new(), line.replace(body, &format!("{body} X888"))];
        if !guard.is_empty() {
            corrupt.push(body.to_string());
            guards += 1;
        }
        if let Some((name, args)) = body.split_once('(') {
            let columns: Vec<_> = args.strip_suffix(')').unwrap().split(',').collect();
            for k in 0..columns.len() {
                let mut words = columns.clone();
                words[k] = "936";
                corrupt.push(line.replace(body, &format!("{name}({})", words.join(","))));
            }
        } else {
            for token in body.split_ascii_whitespace() {
                corrupt.push(line.replacen(token, "", 1));
            }
        }
        for bad in corrupt {
            w.lines[i] = bad;
            assert!(
                check::run(&w, &g, None, &mut cut, &mut Stats::default()).is_err(),
                "Accepted changed line {}",
                i + 1
            );
            tested += 1;
        }
        w.lines[i] = line;
    }
    assert!(tested > 140 && guards >= 5);
    let last = w.lines.len() - 1;
    let old = std::mem::replace(&mut w.lines[last], "X2".into());
    assert!(check::run(&w, &g, None, &mut cut, &mut Stats::default()).is_err());
    w.lines[last] = old;
    let before = cut.motion.totals;
    review(&w, &g, None, &mut cut);
    assert_eq!(before, cut.motion.totals);
    w.motion_sources.as_mut().unwrap()[0].at[1] += 1;
    review(&w, &g, None, &mut cut);
    assert!(!cut.motion.totals.complete());
    assert!(cut.motion.issue.unwrap().contains("point"));
}

#[test]
fn no_independent_move_for_a_reference_or_skipped_sample() {
    let s = Settings::of(&Machine::default());
    let f = Face {
        kind: face::CUT,
        flat: true,
        row: 12,
        sensor: true,
        pts: vec![
            point(0., 0.),
            point(0., 0.),
            point(0.003, 0.),
            point(0.005, 0.),
            point(0.006, 0.099),
            point(0.0065, 0.1),
            point(3., 0.),
        ],
        ..Default::default()
    };
    let mut g = Geo { faces: vec![f], len: 3., ..Default::default() };
    let mut w = Writer { s: Some(&s), motion_sources: Some(vec![]), ..Default::default() };
    set_paths(&mut g, &[], false, &s);
    set_trc(&mut g, s.trc_len, &point(-3., 0.), &point(5., 0.), -20.);
    w.contour(&mut g, 0, &[], &[], None).unwrap();
    let settings = crate::lt8calc::CutSettings {
        rapid_cut: false,
        kerf_side: 0,
        requested_head_down: false,
        head_down: false,
        sample_turn: None,
    };
    let mut cut = trace::capture(
        trace::Level::Points,
        &tubecam::CamContour::default(),
        &g,
        None,
        1,
        [1, w.lines.len()],
        settings,
    );
    review(&w, &g, None, &mut cut);
    let t = cut.motion.totals;
    assert!(t.complete(), "{:?} {:?}", cut.motion.issue, w.lines);
    assert_eq!((t.references, t.skipped, t.moves), (2, 2, 3));
    let link = |k: usize| cut.faces[0].path[k].output.as_deref().unwrap();
    assert_eq!(link(0).spans[0].name, "Initial entry");
    assert!(link(1).spans.is_empty() && link(2).spans.is_empty());
    assert_eq!(link(3).previous, Some(1));
    assert_eq!(link(5).previous, Some(4));
    assert_eq!(link(6).spans.len(), 2);
    assert_eq!(link(6).spans[1].name, "Extension boundary");
    assert_eq!(cut.printed_neighbors(0), (None, Some(3)));
    assert_eq!(cut.printed_neighbors(2), (Some(0), Some(3)));
    assert_eq!(cut.printed_neighbors(3), (Some(0), Some(5)));
    assert_eq!(cut.printed_neighbors(6), (Some(5), None));
}

#[test]
fn motion_inspection_preserves_program_text_and_summary_and_requires_every_cut() {
    let cam = tubecam::from_xml(&demo::cam_xml()).unwrap();
    let m = Machine::from_ini(demo::MACHINE_INI);
    let mut counts = Stats::default();
    for trim in [false, true] {
        let run = |level| {
            if trim {
                lt8::inspect_trim(&cam, &m, "DEMO", level).unwrap()
            } else {
                inspect(&cam, &m, "DEMO", level).unwrap()
            }
        };
        let full = run(trace::Level::Points);
        let brief = run(trace::Level::Summary);
        let off = run(trace::Level::Off);
        assert_eq!(full.main, brief.main);
        assert_eq!(full.main, off.main);
        assert_eq!(totals(&full.trace), totals(&brief.trace));
        let (t, issue) = totals(&full.trace);
        assert!(t.complete(), "{issue:?}");
        assert!(brief.trace.iter().flat_map(|x| &x.faces).all(|x| x.path.is_empty()));
        for cut in &full.trace {
            let [lo, hi] = cut.program_lines;
            for p in cut.faces.iter().flat_map(|f| &f.path) {
                let link = p.output.as_ref().unwrap();
                for span in &link.spans {
                    let [a, b] = span.program_lines;
                    assert!(lo <= a && a <= b && b <= hi);
                }
            }
        }
        let n = full.trace.len();
        assert!(Programs::inspect([(&full.trace[..], n)], &[], false).complete());
        assert!(!Programs::inspect([(&full.trace[..], n + 1)], &[], false).complete());
        assert!(!Programs::inspect([(&full.trace[..], n)], &[], true).complete());
        counts.add(t);
    }
    assert!(counts.lead_out > 0 && counts.guarded > 0);
    assert!(Programs::default().require().is_err());
    let data = fixture::compact(|_| {});
    let v = crate::engine::tubebench::review_paths(&data, None, true).unwrap();
    assert!(v.verification.motion.complete(), "{:?}", v.verification.motion.issue);
}

#[test]
fn reject_an_empty_move_instead_of_counting_precision_loss_as_a_skip() {
    let mut s = Settings::of(&Machine::default());
    s.nd = 0;
    let mut stats = Stats::default();
    let a = point(0., 0.);
    let b = point(0.02, 0.);
    assert!(decode::movement("", &s, &b, &a, false, &mut stats).is_err());
    assert_eq!(stats.rounded_away, 1);
    assert_eq!(stats.skipped, 0);
    assert!(decode::movement("X1e0", &s, &point(1., 0.), &a, false, &mut stats).is_err());
    assert!(decode::movement("XNaN", &s, &point(1., 0.), &a, false, &mut stats).is_err());
}
