use super::*;
use crate::engine::{Ctx, session::Session};
use serde_json::json;

/// A job of plates and discs on sheets of 1000 × 500.
fn job(folder: &str, parts: &[(&str, u32)]) -> JobFile {
    let mut s = Session::new(Ctx::builtin());
    let d = crate::testdir::TestDir::made(folder);
    let file = d.join("DEMO-001.snjob");
    let mut call = |op: &str, args: serde_json::Value| s.call(op, file.to_str(), &args).unwrap_or_else(|e| panic!("{op}: {e}"));
    call("new", json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    for (name, qty) in parts {
        call("add-shape", json!({"name": name, "shape": "rectangle", "w": 300, "h": 200, "qty": qty}));
    }
    call("nest", json!({}));
    serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap()
}

#[test]
fn np1_repeats_are_one_page_and_every_nested_piece_is_counted() {
    let mut j = job("nest_report_repeats", &[("DEMO-A", 40), ("DEMO-B", 3)]);
    // One of the sheets spelled out as sheets of its own, and an empty one.
    let first = j.sheets[0].clone();
    j.formats.resize_with(j.sheets.len(), || nest::SheetFormat::rect(1000.0, 500.0));
    j.sheets.insert(1, vec![]);
    j.formats.insert(1, j.formats[0].clone());
    j.sheets.push(first);
    j.formats.push(j.formats[0].clone());
    let (r, pdf) = render(&j, LenUnit::Mm, Paper::A4, "2026-01-02 03:04").unwrap();
    assert!(pdf.starts_with(b"%PDF-") && pdf.ends_with(b"%%EOF"));
    assert_eq!(r.sheets[0].sheets, vec![1, j.sheets.len()], "the same layout twice is one entry, the empty sheet none");
    assert!(r.sheets.iter().all(|s| !s.sheets.contains(&2)));
    for (i, p) in j.parts.iter().enumerate() {
        let total: usize = r.sheets.iter().flat_map(|s| &s.parts).filter(|x| x.part_number == p.name).map(|x| x.total).sum();
        assert_eq!(total, nest::placed_on(&j.sheets, &j.formats, i) as usize, "{}", p.name);
    }
    assert_eq!(r.sheets_cut, r.sheets.iter().map(|s| s.count).sum::<usize>());

    // Cut off along another line, the same layout is a sheet of its own.
    j.cut_lines = vec![vec![crate::cutoff::CutLine { pts: vec![[950.0, 0.0], [950.0, 500.0]], kind: crate::cutoff::CutKind::Remnant }]];
    let (cut, _) = render(&j, LenUnit::Mm, Paper::A4, "").unwrap();
    assert_eq!(cut.sheets.len(), r.sheets.len() + 1);
    assert_eq!(cut.sheets_cut, r.sheets_cut);
}

#[test]
fn np3_long_and_many_names_print_whole_and_the_table_goes_on() {
    let mut j = job("nest_report_names", &[("DEMO-A", 4)]);
    let part = j.parts[0].clone();
    let at = j.sheets[0][0].clone();
    j.sheets = vec![vec![]];
    j.formats.truncate(1);
    j.parts.clear();
    for i in 0..90 {
        j.parts.push(nest::Part { name: format!("DEMO-{i:03}{}", "-LONG".repeat(if i % 9 == 0 { 40 } else { 1 })), ..part.clone() });
        j.sheets[0].push(nest::Placed { part: i, ..at.clone() });
    }
    j.name = "DEMO ".repeat(80);
    for paper in [Paper::A4, Paper::Letter] {
        let (r, _) = render(&j, LenUnit::Inch, paper, "").unwrap();
        assert_eq!((r.sheets.len(), r.sheets[0].parts.len()), (1, 90));
        assert!(r.pages > 2, "{}", r.pages);
    }
    let mut book = Book::new([612., 792.]).unwrap();
    for name in j.parts.iter().map(|p| &p.name) {
        assert_eq!(&book.lines(bold(10., INK), 330., name).unwrap().concat(), name, "a part number is never cut short");
    }
    assert_eq!(book.lines(bold(10., INK), 330., "").unwrap(), vec![""]);
}

#[test]
fn np3_every_row_is_on_one_page_and_none_runs_into_the_foot() {
    let mixed: Vec<f32> = (0..60).map(|i| if i % 7 == 0 { ROW + 3. * LINE } else { ROW }).collect();
    for heights in [vec![ROW], vec![ROW; 11], vec![ROW; 12], vec![ROW; 200], mixed] {
        let (first, next) = (12. * ROW, 30. * ROW);
        let pages = paginate(&heights, first, next);
        let mut at = 0;
        for (k, &(a, b)) in pages.iter().enumerate() {
            assert_eq!(a, at);
            assert!(b > a);
            let total = if b == heights.len() { ROW } else { 0. };
            assert!(heights[a..b].iter().sum::<f32>() + total <= if k == 0 { first } else { next });
            at = b;
        }
        assert_eq!(at, heights.len());
    }
}

#[test]
fn sheets_are_named_in_runs() {
    assert_eq!(sheet_names(&[2]), "Sheet 2");
    assert_eq!(sheet_names(&[1, 2, 3, 4, 7]), "Sheets 1 to 4 and 7");
    assert_eq!(sheet_names(&[1, 3, 5]), "Sheets 1, 3 and 5");
}

#[test]
fn a_job_with_nothing_nested_has_no_report() {
    let mut j = job("nest_report_nothing", &[("DEMO-A", 1)]);
    j.sheets.clear();
    assert!(render(&j, LenUnit::Mm, Paper::A4, "").unwrap_err().contains("nothing nested"));
}

/// NP2: a number stands on its own part, not in a hole another part can fill.
#[test]
fn np2_a_number_stands_on_its_parts_own_material() {
    let mut s = Session::new(Ctx::builtin());
    let d = crate::testdir::TestDir::made("nest_report_numbers");
    let file = d.join("DEMO-002.snjob");
    let mut call = |op: &str, args: serde_json::Value| s.call(op, file.to_str(), &args).unwrap_or_else(|e| panic!("{op}: {e}"));
    call("new", json!({"w": 2000, "h": 1000, "material": "steel", "thickness": 3}));
    for shape in ["flange", "plate-hole", "triangle", "l-bracket", "slotted-plate", "disc"] {
        call("add-shape", json!({"shape": shape, "w": 300, "h": 200, "qty": 3}));
    }
    call("nest", json!({}));
    let j: JobFile = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for (k, sheet) in j.sheets.iter().enumerate() {
        let picture = ReportPicture::new(&j, k, [540., 330.]);
        let f = j.format(k);
        let scale = (picture.size[0] as f64 - 2.0) / f.w;
        for (pl, &([x, y], room)) in sheet.iter().zip(&picture.parts) {
            let at = [(x as f64 - 1.0) / scale, f.h - (y as f64 - 1.0) / scale];
            let (outline, holes) = nest::placed_shape(&j.parts, pl);
            assert!(room > 0. && nest::point_in_poly(&outline, at) && !holes.iter().any(|h| nest::point_in_poly(h, at)), "{} at {at:?}", j.parts[pl.part].name);
        }
    }
}
