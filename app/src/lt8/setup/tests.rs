use super::*;
use crate::{
    engine::{tubebench::demo, tubecam},
    lt8::{self, Machine},
};

fn tested() -> lt8::Posted {
    let mut cam = tubecam::from_xml(&demo::cam_xml()).unwrap();
    cam.contours[0].faces[0].options = vec![(3, "True".into()), (4, "0.75".into()), (5, "0.6".into())];
    cam.contours[0].options = [
        (4, "1"),
        (10, "1"),
        (15, "2"),
        (30, "1"),
        (31, "1"),
        (32, "0"),
        (33, "0"),
        (34, "1"),
        (36, "4"),
        (37, "5"),
        (38, "1"),
        (39, "3"),
        (40, "2"),
        (53, "True"),
        (54, "DEMO, A"),
        (55, "2"),
    ]
    .into_iter()
    .map(|(n, v)| (n, v.into()))
    .collect();
    lt8::inspect(&cam, &Machine::from_ini(demo::MACHINE_INI), "DEMO", Level::Points).unwrap()
}

#[test]
fn setup_decodes_measurement_order_following_and_quoted_names() {
    let post = tested();
    let c = &post.trace[0];
    let t = c.setup.totals;
    assert!(t.complete(), "{:?}", c.setup.issue);
    assert_eq!((t.gains, t.pierce, t.user_calls, t.measurement_modes, t.following), (1, 1, 1, 1, 1));
    for row in [
        "pSetNum(OPT_CONCAVITY_CLC_GAIN,0.6)",
        "pSetNum(OPT_PIERCE_TYPE,2)",
        "pSetStr(OPT_USER_PROG_NAME,\"DEMO, A\")",
        "pSetNums(OPT_MEAS_MODE,5,4,3,2,5,1)",
        "pSetNums(OPT_FW,6,1,0,1,1,1,0)",
    ] {
        assert!(post.main.lines().any(|s| s == row), "{row}");
    }
    let mut cam = tubecam::from_xml(&demo::cam_xml()).unwrap();
    cam.contours[0].options =
        vec![(38, "1".into()), (40, "2".into()), (55, "1".into()), (31, "1".into()), (54, "DEMO".into())];
    let m = Machine::from_ini(demo::MACHINE_INI);
    let brief = lt8::inspect(&cam, &m, "DEMO", Level::Summary).unwrap();
    let full = lt8::inspect(&cam, &m, "DEMO", Level::Points).unwrap();
    assert_eq!(brief.main, full.main);
    assert_eq!(full.main, lt8::main_program(&cam, &m, "DEMO").unwrap());
    assert_eq!(brief.trace[0].setup.totals, full.trace[0].setup.totals);
    assert!(brief.trace[0].setup.rows.is_empty());
    assert!(brief.trace[0].setup.totals.complete());
    for key in ["OPT_MEAS_MODE", "OPT_FW", "OPT_USER_PROG_NAME", "OPT_PIERCE_TYPE"] {
        assert!(!full.main.contains(key));
    }
}

#[test]
fn setup_detects_each_missing_extra_shifted_or_changed_field() {
    let post = tested();
    let c = &post.trace[0];
    let text: Vec<_> = post.main.lines().collect();
    let reject = |line: usize, replacement: &str| {
        let mut t = text.clone();
        t[line - 1] = replacement;
        let result = inspect(c, &t, 1, false);
        assert!(!result.totals.complete() && result.issue.is_some(), "accepted {replacement}");
        result.issue.unwrap()
    };
    for row in &c.setup.rows {
        let line = text[row.line - 1];
        let other = row.line + 1;
        reject(row.line, "");
        reject(row.line, text[other - 1]);
        reject(row.line, &line.replace(')', ",0)"));
        if let Some(start) = line.strip_prefix("pSetNums(") {
            let name = start.split(',').next().unwrap();
            reject(row.line, &line.replace(&format!("{name},{},", row.fields.len()), &format!("{name},99,")));
        }
        if row.command == "OPT_USER_PROG_NAME" {
            reject(row.line, "pSetStr(OPT_USER_PROG_NAME,DEMO, A)");
            reject(row.line, "pSetStr(OPT_USER_PROG_NAME,\"DEMO, B\")");
        } else {
            let (head, tail) = line.split_once('(').unwrap();
            let mut args: Vec<_> = tail.strip_suffix(')').unwrap().split(',').collect();
            let base = args.len() - row.fields.len();
            for (i, field) in row.fields.iter().enumerate() {
                let prev = args[base + i];
                assert_eq!(prev, field.printed);
                args[base + i] = if prev == "0" { "1" } else { "0" };
                let problem = reject(row.line, &format!("{head}({})", args.join(",")));
                assert!(problem.contains(field.label), "{problem}");
                args[base + i] = prev;
            }
        }
    }
    for bad in ["00", "1.0", "+1", "1e0", "-0", "NaN", "Inf", "0.0001"] {
        let row = c.setup.rows.iter().find(|r| r.command == "pGeoInit").unwrap();
        reject(row.line, &text[row.line - 1].replacen("(1,", &format!("({bad},"), 1));
    }
    reject(c.program_lines[0], ";bad");
    reject(c.program_lines[0] + 1, ";pRst(1,0)");
    reject(c.program_lines[1] - 1, "pSetNums(OPT_X1_POS,1,10)");
    reject(c.program_lines[1], "pTerm");
    let mut extra = text.clone();
    extra.push("pSetNums(OPT_X1_POS,1,1)");
    assert!(read::ranges(&post.trace, &extra).is_err());
}

#[test]
fn setup_requires_both_paths_and_recognises_a_shared_trim() {
    let p = tested();
    let n = p.trace.len();
    let mut a = Programs::saved_main(&p.trace, n, Some(&p.main));
    a.saved_trim(&[], false, Some(&p.main), &p.main);
    a.require().unwrap();
    let b = Programs::generated([(p.trace.as_slice(), n)], &[], false);
    assert_eq!(a, b);
    assert!(Programs::generated([(p.trace.as_slice(), n + 1)], &[], false).require().is_err());
    assert!(Programs::generated([(p.trace.as_slice(), n)], &[], true).require().is_err());
    assert!(Programs::saved_main(&p.trace, n, None).require().is_err());
    a.saved_trim(&[], false, None, &p.main);
    assert!(a.require().is_err());
    let mut other = b.clone();
    other.main.fields += 1;
    assert!(other.require().is_err());
    let mut missing = b;
    missing.saved_trim(&[], true, None, &p.main);
    assert!(missing.require().is_err());
}
