//! Engine tests: a whole job programmed through the agent operations, the way
//! the command line and the MCP server run them (job file on disk).

use super::session::{backup_path, Session};
use super::*;
use crate::shared::{Clock, Who};
use serde_json::{json, Value};

fn dir(name: &str) -> crate::testdir::TestDir {
    let d = crate::testdir::TestDir::made(&format!("engine_{name}"));
    d
}

fn call(s: &mut Session, op: &str, job: Option<&str>, args: Value) -> Value {
    match s.call(op, job, &args) {
        Ok(r) => r.json,
        Err(e) => panic!("{op} {args}: {e}"),
    }
}

fn err(s: &mut Session, op: &str, args: Value) -> String {
    match s.call(op, None, &args) {
        Ok(r) => panic!("{op} {args} should be refused, gave {}", r.json),
        Err(e) => e,
    }
}

#[test]
fn an_lc5_export_writes_straight_edges_and_refuses_what_it_cant_carry() {
    let d = dir("lc5_gate");
    let job = d.join("plate.snjob");
    let jp = job.to_str().unwrap();
    // A plate with R1 corners, each object as a CAD program writes it.
    let (w, h, r) = (300.0, 150.0, 1.0);
    let line = |a: [f64; 2], b: [f64; 2]| format!("0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a[0], a[1], b[0], b[1]);
    let arc = |c: [f64; 2], a0: f64, a1: f64| format!("0\nARC\n8\n0\n10\n{}\n20\n{}\n40\n{r}\n50\n{a0}\n51\n{a1}\n", c[0], c[1]);
    let body = [
        line([r, 0.0], [w - r, 0.0]), arc([w - r, r], 270.0, 360.0),
        line([w, r], [w, h - r]), arc([w - r, h - r], 0.0, 90.0),
        line([w - r, h], [r, h]), arc([r, h - r], 90.0, 180.0),
        line([0.0, h - r], [0.0, r]), arc([r, r], 180.0, 270.0),
    ].concat();
    let dxf = d.join("PLATE.dxf");
    std::fs::write(&dxf, format!("0\nSECTION\n2\nENTITIES\n{body}0\nENDSEC\n0\nEOF\n")).unwrap();
    let mut ctx = Ctx::builtin();
    ctx.blm.on = true;
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(jp), json!({"w": 1500, "h": 1000, "material": "steel", "thickness": 5}));
    call(&mut s, "import-drawing", None, json!({"path": dxf.to_str().unwrap(), "qty": 2}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    call(&mut s, "leads", None, json!({"mode": "machine"}));
    let out = d.join("cnc");
    let e = call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    let zip = e["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).find(|f| f.ends_with(".zip")).unwrap().to_string();

    // BL38: no arc in the program is bigger than the part's corners.
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let radii: Vec<f64> = text.lines().filter(|l| l.starts_with("G02") || l.starts_with("G03")).map(|l| {
        let v = |c: char| l.split_whitespace().find_map(|w| w.strip_prefix(c)).and_then(|n| n.parse::<f64>().ok()).unwrap_or(0.0);
        v('I').hypot(v('J'))
    }).collect();
    assert!(!radii.is_empty() && radii.iter().all(|r| *r < 1.5), "{radii:?}\n{text}");

    // BL76: plain micro-joints are written. Each piece between two joints
    // ends with a LASTLINE giving its gap and the next re-pierces after it;
    // the read-back (BL39) passes the pieces.
    call(&mut s, "tech-set", None, json!({"joint_type": "gap", "joint_width": 0.8}));
    call(&mut s, "joints", None, json!({"mode": "auto", "every": 200}));
    call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    assert!(Path::new(&zip).exists());
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let gaps = text.lines().filter(|l| l.starts_with("LASTLINE(0,0,0.8,")).count();
    let pierces = text.lines().filter(|l| l.starts_with("NEXT_L(")).count();
    assert!(gaps >= 2 && pierces >= 2 * (gaps / 2 + 1), "{text}");
    // Each piece runs on its compensation again after the gap.
    assert_eq!(text.lines().filter(|l| l.starts_with("NEXT_L(")).count(), text.lines().filter(|l| l.contains(" G41 ") || l.contains(" G42 ")).count(), "{text}");

    // BL39: joints with their own leads still stop the export and the
    // program, and the set written before is gone, so it can't be run by
    // mistake.
    call(&mut s, "tech-set", None, json!({"joint_type": "leads", "joint_lead": 2}));
    call(&mut s, "joints", None, json!({"mode": "auto", "every": 200}));
    let refused = err(&mut s, "export", json!({"dir": out.to_str().unwrap()}));
    assert!(refused.contains("micro-joints with leads") && refused.contains("nothing was exported"), "{refused}");
    assert!(!Path::new(&zip).exists());
    assert!(err(&mut s, "program", json!({"sheet": 1})).contains("micro-joints"));
}

#[test]
fn an_agent_programs_a_job_from_parts_to_cnc() {
    let d = dir("flow");
    let job = d.join("frames.snjob");
    let jp = job.to_str().unwrap();
    let dxf = d.join("PLATE.dxf");
    std::fs::write(&dxf, crate::dxf::SAMPLE_DXF).unwrap();
    let mut s = Session::new(Ctx::builtin());

    let r = call(&mut s, "new", Some(jp), json!({"w": 1500, "h": 1000, "material": "stainless", "thickness": 2}));
    assert!(job.exists(), "{r}");
    // The file is the truth: the next call opens it from disk.
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "add-shape", Some(jp), json!({"shape": "disc", "w": 200, "qty": 6, "name": "Disc-200"}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 120, "qty": 4}));
    let layers = call(&mut s, "drawing-layers", None, json!({"path": dxf.to_str().unwrap()}));
    assert!(layers["data"]["layers"].as_object().is_some_and(|m| m.contains_key("MARK")), "{layers}");
    // IM10: the part's size before importing, as the import window previews it.
    let size = &layers["data"]["sizes"][0];
    assert!(size["w"].as_f64().is_some_and(|w| w > 0.0) && size["h"].as_f64().is_some_and(|h| h > 0.0), "{layers}");
    let r = call(&mut s, "import-drawing", None, json!({"path": dxf.to_str().unwrap(), "layers": "MARK=mark", "qty": 3}));
    assert_eq!(r["data"]["added"][0]["qty"], 3, "{r}");
    let saved = jobfile::load(&job).unwrap();
    assert_eq!(saved.parts.len(), 3);
    assert!(saved.stale && saved.spec.material == 1 && saved.spec.thickness == 2.0);

    // Nest, then look at it.
    let r = call(&mut s, "nest", None, json!({}));
    assert!(r["message"].as_str().unwrap().contains("13 parts"), "{r}");
    let info = call(&mut s, "info", None, json!({"sheet": 1}));
    assert_eq!(info["data"]["totals"]["nested"], 13);
    assert_eq!(info["data"]["changed_since_nest"], false);
    assert!(info["data"]["sheets"][0]["placed"].as_array().unwrap().len() > 0);

    // Technology: machine leads on everything, automatic joints on the rectangles
    // (one per the machine's 100 mm, spaced by distance rather than a count).
    call(&mut s, "leads", None, json!({"mode": "machine"}));
    call(&mut s, "joints", None, json!({"mode": "auto", "parts": "2"}));
    let j = jobfile::load(&job).unwrap();
    let t = j.parts[1].tech.unwrap();
    assert_eq!((t.micro_joints, t.joint_every), (0, 100.0));
    assert!(j.parts.iter().all(|p| p.tech.is_some()));
    // An element lead on the imported part.
    let pi = call(&mut s, "part-info", None, json!({"part": 3}));
    let n = pi["data"]["elements"].as_array().unwrap().len();
    assert!(n >= 4, "{pi}");
    let long = pi["data"]["elements"].as_array().unwrap().iter().find(|e| e["length_mm"].as_f64().unwrap() > 30.0).unwrap()["element"].as_u64().unwrap();
    call(&mut s, "lead-at", None, json!({"part": 3, "element": long}));
    assert_eq!(jobfile::load(&job).unwrap().parts[2].tech.unwrap().starts.iter().flatten().count(), 1);
    call(&mut s, "text", None, json!({"mode": "add", "parts": "Disc-200", "text": "#REF", "kind": "mark"}));

    // Machining: keep the remnant, verify, read the program, export.
    let r = call(&mut s, "remnant", None, json!({"mode": "auto", "sheet": 1}));
    assert!(r["message"].as_str().unwrap().contains("Remnant"), "{r}");
    let v = call(&mut s, "verify", None, json!({}));
    assert!(v["data"].as_array().unwrap().len() >= 1);
    let p = call(&mut s, "program", None, json!({"sheet": 1}));
    let code = p["data"].as_str().unwrap();
    assert!(code.contains("REMNANT LINE"), "the remnant is cut last");
    let out = d.join("out");
    let e = call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    let files = e["files"].as_array().unwrap();
    assert!(files.iter().any(|f| f.as_str().unwrap().ends_with("parts.csv")));
    assert!(files.iter().all(|f| Path::new(f.as_str().unwrap()).exists()));

    // A picture of the sheet and of a part.
    let r = s.call("render", None, &json!({"sheet": 1})).unwrap();
    let png = r.image.unwrap();
    assert_eq!(&png[1..4], b"PNG");
    let svg = d.join("part.svg");
    s.call("render", None, &json!({"part": 3, "out": svg.to_str().unwrap()})).unwrap();
    assert!(std::fs::read_to_string(&svg).unwrap().starts_with("<svg"));

    // Undo steps back one change at a time, and across runs via <job>~.
    assert!(backup_path(&job).exists());
    call(&mut s, "undo", None, json!({}));
    assert!(jobfile::load(&job).unwrap().cut_lines.iter().all(|c| c.is_empty()), "remnant line undone");
    let mut fresh = Session::new(Ctx::builtin());
    call(&mut fresh, "undo", Some(jp), json!({}));
    assert!(jobfile::load(&job).unwrap().parts[0].texts.is_empty(), "text undone from the file copy");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn refusals_say_what_to_do() {
    let d = dir("refuse");
    let job = d.join("j.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({}));
    assert!(s.call("new", Some(job.to_str().unwrap()), &json!({})).is_err(), "no silent overwrite");
    assert!(err(&mut s, "nest", json!({"levl": 3})).contains("doesn't take 'levl'"));
    assert!(err(&mut s, "nest", json!({})).contains("no parts"));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 2}));
    call(&mut s, "cut-tech", None, json!({"mode": "own"}));
    assert!(err(&mut s, "edit-part", json!({"part": 1, "w": 500})).contains("tech=copy"));
    let r = call(&mut s, "edit-part", None, json!({"part": 1, "w": 500, "tech": "copy"}));
    assert!(r["message"].as_str().unwrap().contains("(1)"), "{r}");
    call(&mut s, "nest", None, json!({}));
    assert!(err(&mut s, "set-sheet", json!({"thickness": 8})).contains("nestings=keep"));
    assert!(err(&mut s, "place", json!({"part": 1, "x": 0, "y": 0})).contains("no room"));
    assert!(err(&mut s, "move", json!({"item": 9})).contains("no #9"));
    assert!(err(&mut s, "add-shape", json!({"shape": "hexagon"})).contains("not one of"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn placing_by_hand_follows_the_sheet_rules() {
    let d = dir("place");
    let job = d.join("p.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 1}));
    call(&mut s, "place", None, json!({"part": 1}));
    let r = call(&mut s, "place", None, json!({"part": 1, "angle": 90}));
    assert!(r["message"].as_str().unwrap().contains("quantity now 2"), "{r}");
    let j = jobfile::load(&job).unwrap();
    assert_eq!(j.sheets[0][0].x, 5.0);
    assert_eq!((j.sheets[0][1].w, j.sheets[0][1].h), (100.0, 200.0));
    call(&mut s, "move", None, json!({"item": 1, "x": 600, "y": 300}));
    call(&mut s, "compact", None, json!({}));
    call(&mut s, "copy", None, json!({"item": 1}));
    call(&mut s, "unplace", None, json!({"item": 3}));
    assert_eq!(jobfile::load(&job).unwrap().sheets[0].len(), 2);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn renesting_a_sheet_keeps_its_parts_and_leaves_the_others_alone() {
    // RN1, RN2
    let d = dir("renest");
    let job = d.join("r.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 3}));
    // Two parts spread out on sheet 1, one on a second sheet: all three would
    // fit on one sheet, so a whole-job nest would empty sheet 2.
    call(&mut s, "place", None, json!({"part": 1, "x": 300, "y": 300}));
    call(&mut s, "place", None, json!({"part": 1, "x": 700, "y": 50}));
    call(&mut s, "place", None, json!({"part": 1, "sheet": "new", "x": 400, "y": 200}));
    let r = call(&mut s, "renest-sheet", None, json!({"sheet": 1}));
    assert!(r["message"].as_str().unwrap().contains("Sheet 1 nested again"), "{r}");
    let j = jobfile::load(&job).unwrap();
    assert_eq!(j.sheets.len(), 2, "the second sheet stays");
    assert_eq!(j.sheets[0].len(), 2);
    assert!(j.sheets[0].iter().all(|p| p.x < 300.0), "packed to the left: {:?}", j.sheets[0]);
    assert_eq!((j.sheets[1].len(), j.sheets[1][0].x, j.sheets[1][0].y), (1, 400.0, 200.0), "sheet 2 untouched");
    assert!(err(&mut s, "renest-sheet", json!({"sheet": 3})).contains("no sheet 3"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn renesting_a_sheet_keeps_each_group_in_its_zone() {
    // RN3
    let d = dir("renest-groups");
    let job = d.join("g.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 150, "h": 100, "qty": 2, "group": "Acme"}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 150, "h": 100, "qty": 2, "group": "Demo"}));
    // Mixed up by hand: Demo parts left of Acme parts.
    call(&mut s, "place", None, json!({"part": 2, "x": 10, "y": 10}));
    call(&mut s, "place", None, json!({"part": 1, "x": 200, "y": 10}));
    call(&mut s, "place", None, json!({"part": 2, "x": 400, "y": 10}));
    call(&mut s, "place", None, json!({"part": 1, "x": 600, "y": 10}));
    call(&mut s, "renest-sheet", None, json!({"sheet": 1, "group": true}));
    let j = jobfile::load(&job).unwrap();
    assert_eq!(j.sheets[0].len(), 4);
    let acme_end = j.sheets[0].iter().filter(|p| p.part == 0).map(|p| p.x + p.w).fold(0.0, f64::max);
    let demo_start = j.sheets[0].iter().filter(|p| p.part == 1).map(|p| p.x).fold(f64::MAX, f64::min);
    assert!(demo_start > acme_end, "Demo's zone after Acme's: {:?}", j.sheets[0]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn every_op_has_a_schema_and_mcp_lists_them() {
    let mut s = Session::new(Ctx::builtin());
    let init = crate::mcp::handle(&mut s, &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}})).unwrap();
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    assert!(crate::mcp::handle(&mut s, &json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
    let list = crate::mcp::handle(&mut s, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), ops::OPS.len());
    for t in tools {
        assert_eq!(t["inputSchema"]["type"], "object", "{t}");
        assert!(t["name"].as_str().unwrap().chars().all(|c| c.is_ascii_lowercase() || c == '_'));
    }
    let bad = crate::mcp::handle(&mut s, &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "nest", "arguments": {}}})).unwrap();
    assert_eq!(bad["result"]["isError"], true, "no job open yet");
    assert_eq!(crate::mcp::base64(b"Man"), "TWFu");
    assert_eq!(crate::mcp::base64(b"Ma"), "TWE=");
}

#[test]
fn an_order_comes_in_as_xml_and_a_machine_program_comes_back_as_a_job() {
    let d = dir("imports");
    std::fs::write(d.join("brk.dxf"), crate::dxf::SAMPLE_DXF).unwrap();
    let xml = d.join("order-77.xml");
    std::fs::write(
        &xml,
        r#"<?xml version="1.0"?><Import>
  <Product Reference="BRK-12" Material="Mild steel" Thickness="3" Quantity="40" Fich="brk.dxf"/>
  <Product Reference="BRK-13" Material="Mild steel" Thickness="3" Quantity="0" Fich="brk.dxf"/>
  <Product Reference="PL-5" Material="AISI304" Thickness="1,5" Quantity="2" Fich="brk.dxf"/>
</Import>"#,
    )
    .unwrap();
    let out = d.join("jobs");
    let mut s = Session::new(Ctx::builtin());
    let r = call(&mut s, "import-xml", None, json!({"path": xml.to_str().unwrap(), "dir": out.to_str().unwrap()}));
    let files = r["files"].as_array().unwrap();
    assert_eq!(files.len(), 2, "one job per material and thickness: {r}");
    assert!(r["message"].as_str().unwrap().contains("2 of 3 product(s)"), "{r}");
    let steel = jobfile::load(Path::new(files[0].as_str().unwrap())).unwrap();
    assert_eq!((steel.spec.material, steel.spec.thickness, steel.parts.len(), steel.parts[0].qty), (0, 3.0, 1, 40));
    let stainless = jobfile::load(Path::new(files[1].as_str().unwrap())).unwrap();
    assert_eq!((stainless.spec.material, stainless.spec.thickness), (1, 1.5));
    // No silent overwrite; the jobs are ordinary job files an agent carries on with.
    assert!(s.call("import-xml", None, &json!({"path": xml.to_str().unwrap(), "dir": out.to_str().unwrap()})).err().unwrap_or_default().contains("exist"));
    call(&mut s, "nest", Some(files[0].as_str().unwrap()), json!({"stock": "off"}));

    // A BLM LC5 set written by the engine reads back as a job.
    let mut ctx = Ctx::builtin();
    ctx.blm.on = true;
    let mut b = Session::new(ctx);
    let e = call(&mut b, "export", Some(files[0].as_str().unwrap()), json!({"dir": d.join("cnc").to_str().unwrap()}));
    let zip = e["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).find(|f| f.ends_with(".zip")).unwrap().to_string();
    let back = d.join("back.snjob");
    let r = call(&mut s, "import-program", Some(back.to_str().unwrap()), json!({"path": zip}));
    assert!(r["message"].as_str().unwrap().contains("placed part"), "{r}");
    let j = jobfile::load(&back).unwrap();
    assert_eq!(j.sheets.len(), 1);
    assert_eq!(j.sheets[0].len(), steel.parts[0].qty.min(j.sheets[0].len() as u32) as usize);
    assert!(!j.parts.is_empty() && j.spec.thickness == 3.0);
    // Exported again as plain G-code: the LC5 set it replaces is gone, so no
    // stale program is left in the folder to run.
    let e2 = call(&mut s, "export", Some(files[0].as_str().unwrap()), json!({"dir": d.join("cnc").to_str().unwrap()}));
    assert!(!Path::new(&zip).exists() && !Path::new(&zip.replace(".zip", ".XML")).exists());
    assert!(e2["files"].as_array().unwrap().iter().all(|f| Path::new(f.as_str().unwrap()).exists()));
    // Every sheet gone: exporting refuses, and takes the old programs away.
    call(&mut s, "clear-sheets", Some(files[0].as_str().unwrap()), json!({}));
    assert!(err(&mut s, "export", json!({"dir": d.join("cnc").to_str().unwrap()})).contains("Nothing to export"));
    let prog = e2["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).find(|f| !f.ends_with(".csv")).unwrap().to_string();
    assert!(!Path::new(&prog).exists(), "{prog}");
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// The sheet stock through the agent operations (the window's stock model:
// stock.rs items, per-sheet formats, `held` reconciled like a window save).
// ---------------------------------------------------------------------------

/// A context whose library folder (and so its stock) is the test's own.
fn stock_ctx(d: &Path) -> Ctx {
    let mut c = Ctx::builtin();
    c.library_dir = d.join("library");
    crate::library::create(&c.library_dir).unwrap();
    c.cfg.stock = crate::stock::StockSettings::default();
    c
}

/// Every part inside its sheet (a remnant's outline too) and clear of the others.
fn check_sheets(j: &JobFile) {
    for (k, s) in j.sheets.iter().enumerate() {
        let sp = j.spec_at(k);
        for (a, p) in s.iter().enumerate() {
            assert!(j.fits(k, p), "sheet {} #{} leaves the sheet {:?}", k + 1, a + 1, p);
            for q in &s[a + 1..] {
                assert!(!nest::clash_exact(&j.parts, p, q, sp.gap - 1e-6), "sheet {} parts overlap", k + 1);
            }
        }
    }
}

#[test]
fn do_all_takes_sheets_from_stock_and_booking_stores_the_remnants() {
    let d = dir("stock_flow");
    let jp = d.join("brackets.snjob");
    let jp = jp.to_str().unwrap();
    let ctx = stock_ctx(&d);
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(jp), json!({"w": 2000, "h": 1000, "thickness": 3}));
    // Stock: 2 small sheets, 1 large one, a locked one, and one for another thickness.
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "S1", "w": 1500, "h": 750, "thickness": 3, "qty": 2}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "BIG", "w": 3000, "h": 1500, "thickness": 3}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "NO", "w": 4000, "h": 2000, "thickness": 3, "blocked": true}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "T5", "w": 4000, "h": 2000, "thickness": 5}));
    let l = call(&mut s, "stock", None, json!({"mode": "list", "thickness": 3}));
    assert_eq!(l["data"]["sheets"].as_array().unwrap().len(), 3, "{l}");
    assert_eq!(l["data"]["rules"]["order"], crate::stock::Order::LargestFirst.label(), "{l}");
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 40}));

    // Largest first: the 3000 × 1500 sheet, then the small ones.
    let r = call(&mut s, "nest", None, json!({}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert_eq!(j.format(0).stock_ref, "BIG", "{r}");
    assert!((0..j.sheets.len()).all(|k| { let f = j.format(k); f.stock_ref != "NO" && f.stock_ref != "T5" }), "locked / other thickness never used");
    let total: usize = j.sheets.iter().map(|s| s.len()).sum();
    assert_eq!(total, 40, "{r}");
    assert_eq!(j.spec_at(0).w, 3000.0);
    check_sheets(&j);
    // Not booked yet: the stock is untouched.
    let st = crate::stock::Stock::load(&lib).unwrap();
    assert_eq!(st.get("BIG").unwrap().qty, 1);

    // Remnant on the last sheet, then book: sheets out, remnant in.
    let last = j.sheets.len();
    let last_ref = j.format(last - 1).stock_ref.clone();
    call(&mut s, "remnant", None, json!({"mode": "auto", "sheet": last}));
    let b = call(&mut s, "stock-book", None, json!({"mode": "book"}));
    let st = crate::stock::Stock::load(&lib).unwrap();
    assert_eq!(st.get("BIG").unwrap().qty, 0, "{b}");
    let rem: Vec<_> = st.items.iter().filter(|x| x.kind.is_remnant()).collect();
    // The automatic line can leave more than one piece (each its own remnant).
    assert!(!rem.is_empty(), "{b}");
    for r in &rem {
        assert!(r.reference.starts_with(&format!("{last_ref}-")), "{}", r.reference);
        assert_eq!((r.from_job.as_str(), r.qty), ("brackets", 1));
    }
    let status = call(&mut s, "stock-book", None, json!({"mode": "status"}));
    assert_eq!(status["data"]["booked"], true, "{status}");

    // Booked: deleting the last sheet gives its stock sheet back.
    let before = st.get(&last_ref).unwrap().qty;
    call(&mut s, "sheet-delete", None, json!({"sheet": last}));
    let st2 = crate::stock::Stock::load(&lib).unwrap();
    assert_eq!(st2.get(&last_ref).unwrap().qty, before + 1);

    // Undo puts the sheet back and takes it from stock again.
    call(&mut s, "undo", None, json!({}));
    let st3 = crate::stock::Stock::load(&lib).unwrap();
    assert_eq!(st3.get(&last_ref).unwrap().qty, before);

    // Release: everything back as it was.
    call(&mut s, "stock-book", None, json!({"mode": "release"}));
    let st4 = crate::stock::Stock::load(&lib).unwrap();
    assert_eq!(st4.get("BIG").unwrap().qty, 1);
    assert_eq!(st4.get("S1").unwrap().qty, 2);
    assert!(!st4.items.iter().any(|x| x.kind.is_remnant()), "the unused remnant is taken out again");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_sheet_tabs_stock_choice_is_the_two_do_all_options() {
    // STK-22: stock first / stock only / this size only, read from and
    // written to the shop's Do All options; agents see it in the rules.
    use crate::stock::{StockMode, StockSettings};
    let mut st = StockSettings::default();
    assert_eq!(st.mode(), StockMode::First);
    st.set_mode(StockMode::Only);
    assert_eq!((st.use_stock, st.fallback_job_size), (true, false));
    st.set_mode(StockMode::Off);
    assert_eq!((st.use_stock, st.fallback_job_size, st.mode()), (false, false, StockMode::Off), "off keeps the run-out choice");
    st.set_mode(StockMode::First);
    assert_eq!((st.use_stock, st.fallback_job_size), (true, true));

    let d = dir("stock_mode");
    let mut s = Session::new(stock_ctx(&d));
    s.ctx.cfg.stock.set_mode(StockMode::Only);
    let r = call(&mut s, "stock", None, json!({"mode": "rules"}));
    assert_eq!(r["data"]["nest_on"], "only", "{r}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn info_says_what_nest_will_nest_on_before_nesting() {
    // The window's "Nest on" line, for agents: the stock first (what it holds
    // for the job's material and thickness), else the job's sheet size and why.
    let d = dir("nest_on");
    let jp = d.join("demo.snjob");
    let jp = jp.to_str().unwrap();
    let ctx = stock_ctx(&d);
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(jp), json!({"w": 2000, "h": 1000, "thickness": 3}));
    let on = |s: &mut Session| call(s, "info", None, json!({}))["data"]["nest_on"].clone();
    let n = on(&mut s);
    assert_eq!((n["mode"].as_str(), n["from_stock"].as_bool()), (Some("size-none-in-stock"), Some(false)), "{n}");
    assert_eq!(n["line"], "2000 × 1000 mm (none in stock)", "{n}");

    // 3 mm: two sheets of one size, one larger, a locked one and a remnant;
    // 5 mm sheets aren't this job's.
    let mut st = crate::stock::Stock::default();
    st.add_sheet(crate::stock::Item::sheet("S1", 0, 3.0, 1500.0, 750.0, 2), true).unwrap();
    st.add_sheet(crate::stock::Item::sheet("S2", 0, 3.0, 1500.0, 750.0, 1), true).unwrap();
    st.add_sheet(crate::stock::Item::sheet("BIG", 0, 3.0, 3000.0, 1500.0, 1), true).unwrap();
    let mut locked = crate::stock::Item::sheet("NO", 0, 3.0, 4000.0, 2000.0, 5);
    locked.locked = true;
    st.add_sheet(locked, true).unwrap();
    st.add_sheet(crate::stock::Item::sheet("T5", 0, 5.0, 4000.0, 2000.0, 9), true).unwrap();
    let rect = crate::stock::Outline { outer: vec![[0.0, 0.0], [800.0, 0.0], [800.0, 600.0], [0.0, 600.0]], holes: vec![] };
    let parent = st.get("BIG").unwrap().clone();
    st.add_remnant(rect, &parent, 1, Some("BIG-1".into()), "old");
    st.save(&lib).unwrap();
    let n = on(&mut s);
    assert_eq!(n["mode"], "stock-then-size", "{n}");
    assert_eq!((n["sheets"].as_i64(), n["remnants"].as_i64()), (Some(4), Some(1)), "locked and 5 mm not counted: {n}");
    assert_eq!(n["stock_sizes"], json!([{"w": 3000.0, "h": 1500.0, "qty": 1}, {"w": 1500.0, "h": 750.0, "qty": 3}]), "largest first, one size once: {n}");
    assert_eq!(n["line"], "Stock first (4 sheets · 1 remnant), then 2000 × 1000 mm", "{n}");

    // STK-21: every thickness of this material in stock, thinnest first; the
    // locked 3 mm sheet isn't counted, other materials aren't listed.
    let mut st = crate::stock::Stock::load(&lib).unwrap();
    st.add_sheet(crate::stock::Item::sheet("SS", 1, 2.0, 2000.0, 1000.0, 4), true).unwrap();
    st.save(&lib).unwrap();
    let n = on(&mut s);
    assert_eq!(
        n["stock_thicknesses"],
        json!([{"thickness": 3.0, "sheets": 4, "remnants": 1}, {"thickness": 5.0, "sheets": 9, "remnants": 0}]),
        "{n}"
    );

    assert_eq!(n["near_stock"], Value::Null, "3 mm is in stock: nothing to offer {n}");

    // ST19: 3.04 mm (11 ga) typed, only 3 mm in stock: offered, not taken.
    call(&mut s, "set-sheet", None, json!({"thickness": 3.04}));
    let n = on(&mut s);
    assert_eq!(n["mode"], "size-none-in-stock", "{n}");
    assert_eq!((n["near_stock"]["thickness"].as_f64(), n["near_stock"]["sheets"].as_i64()), (Some(3.0), Some(4)), "{n}");
    // 1/8 in (3.175 mm) is too far from 3 mm to be the same sheet.
    call(&mut s, "set-sheet", None, json!({"thickness": 3.175}));
    assert_eq!(on(&mut s)["near_stock"], Value::Null);
    call(&mut s, "set-sheet", None, json!({"thickness": 3}));

    // No fall-back to the job's size: stock only; with nothing in stock, nothing.
    s.ctx.cfg.stock.fallback_job_size = false;
    assert_eq!(on(&mut s)["mode"], "stock-only");
    call(&mut s, "set-sheet", None, json!({"thickness": 4}));
    let n = on(&mut s);
    assert_eq!(n["mode"], "nothing", "{n}");
    assert!(n["why"].as_str().unwrap().contains("add sheets to stock"), "{n}");
    s.ctx.cfg.stock.fallback_job_size = true;
    call(&mut s, "set-sheet", None, json!({"thickness": 3}));

    // Stock off in the options, or the Library out of reach: the job's size.
    s.ctx.cfg.stock.use_stock = false;
    let n = on(&mut s);
    assert_eq!(n["mode"], "size-stock-off");
    assert_eq!(n["stock_thicknesses"], json!([]), "stock off: no counts {n}");
    s.ctx.cfg.stock.use_stock = true;
    s.ctx.library_dir = d.join("gone");
    let n = on(&mut s);
    assert_eq!(n["mode"], "size-stock-unreachable", "{n}");
    assert!(n["why"].as_str().unwrap().contains("can't be reached"), "{n}");
    // A PC that never made its Library: no stock yet, not a warning.
    s.ctx.library_dir = crate::library::default_dir();
    assert_eq!(on(&mut s)["mode"], "size-no-library");

    // Part groups in zones never take stock (STK-11).
    s.ctx.library_dir = lib.clone();
    let j = jobfile::load(Path::new(jp)).unwrap();
    let grouped = stockflow::nest_on(&j.spec, &s.ctx.stock_use(&j), true);
    assert_eq!(grouped.mode, stockflow::NestOnMode::Grouped);
    assert_eq!(grouped.short("2000 × 1000 mm"), "2000 × 1000 mm sheet");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_size_picked_for_the_job_is_what_nest_nests_on() {
    // ST18: set-sheet w/h picks the size; nest then takes only the stock's
    // sheets of it, then more of it; pick=stock goes back to the stock's
    // order. A whole stock sheet put on a sheet picks its size, as in the window.
    let d = dir("pick_size");
    let jp = d.join("demo.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(stock_ctx(&d));
    call(&mut s, "new", Some(jp), json!({"w": 3000, "h": 1500, "thickness": 3}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "BIG", "w": 3000, "h": 1500, "thickness": 3, "qty": 5}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "S1", "w": 1500, "h": 750, "thickness": 3, "qty": 1}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 30}));
    let job = || jobfile::load(Path::new(jp)).unwrap();
    let on = |s: &mut Session| call(s, "info", None, json!({}))["data"]["nest_on"].clone();

    // A new job: any size in stock, the largest first.
    assert_eq!(on(&mut s)["picked"], false);
    call(&mut s, "nest", None, json!({}));
    assert_eq!((job().spec.pick, job().formats[0].stock_ref.as_str()), (nest::SheetPick::Stock, "BIG"));

    // 1500 × 750 picked: its one sheet in stock, then more of that size, at any level.
    let r = call(&mut s, "set-sheet", None, json!({"w": 1500, "h": 750}));
    assert!(r["message"].as_str().unwrap().contains("only on this size"), "{r}");
    let n = on(&mut s);
    assert_eq!((n["picked"].as_bool(), n["sheets"].as_i64(), n["remnants"].as_i64()), (Some(true), Some(1), Some(0)), "{n}");
    assert_eq!(n["line"], "1500 × 750 mm only: 1 in stock first, then more", "{n}");
    assert_eq!(n["stock_sizes"].as_array().unwrap().len(), 2, "the size list still offers every stocked size: {n}");
    for level in [1, 3] {
        call(&mut s, "nest", None, json!({"level": level}));
        let j = job();
        assert_eq!(j.formats[0].stock_ref, "S1", "level {level}");
        assert!(j.formats.len() > 1 && j.formats[1..].iter().all(|f| f.stock_ref.is_empty()), "level {level}: the stock has one, the rest are the size");
        assert!(j.formats.iter().all(|f| (f.w, f.h) == (1500.0, 750.0)), "level {level}: {:?}", j.formats);
        assert_eq!(j.sheets.iter().map(|s| s.len()).sum::<usize>(), 30);
    }
    // With stock only, the parts past its one sheet stay unnested.
    let n = call(&mut s, "nest", None, json!({"stock": "only"}));
    assert_eq!(job().sheets.len(), 1, "{n}");

    // Any size in stock again.
    call(&mut s, "set-sheet", None, json!({"pick": "stock"}));
    assert_eq!(on(&mut s)["line"], "Stock first (6 sheets), then 1500 × 750 mm");
    call(&mut s, "nest", None, json!({}));
    assert_eq!(job().formats[0].stock_ref, "BIG");

    // A whole stock sheet added by hand becomes the job's sheet.
    let r = call(&mut s, "sheet-add", None, json!({"ref": "S1"}));
    assert!(r["message"].as_str().unwrap().contains("1500 × 750 mm: nest nests only on that size"), "{r}");
    let j = job();
    assert_eq!((j.spec.pick, j.spec.w, j.spec.h), (nest::SheetPick::Size, 1500.0, 750.0));
    assert_eq!(call(&mut s, "info", None, json!({}))["data"]["sheet"]["pick"], "size");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_jobs_own_sheet_list_is_nested_on_first() {
    // JS1–JS4: the job's sheet list (sizes and stock sheets, each with how
    // many) is filled first, in its order, then the stock and the job's size.
    let d = dir("sheet_list");
    let jp = d.join("demo.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(stock_ctx(&d));
    call(&mut s, "new", Some(jp), json!({"w": 3000, "h": 1500, "thickness": 3}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "BIG", "w": 3000, "h": 1500, "thickness": 3, "qty": 5}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "D1", "w": 1000, "h": 500, "thickness": 3, "qty": 2}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "THICK", "w": 1000, "h": 500, "thickness": 6, "qty": 2}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 30}));
    let job = || jobfile::load(Path::new(jp)).unwrap();
    // Every sheet as often as it is cut (SR1): equal sheets come out as one cut twice.
    let sizes = |j: &JobFile| j.formats.iter().flat_map(|f| std::iter::repeat_n((f.w, f.h, f.stock_ref.clone()), f.runs())).collect::<Vec<_>>();

    let r = call(&mut s, "sheet-list", None, json!({}));
    assert!(r["message"].as_str().unwrap().contains("is empty"), "{r}");

    // A stock drop twice, a size of its own; the same size again adds to its line.
    call(&mut s, "sheet-list", None, json!({"mode": "add", "ref": "D1", "qty": 2}));
    call(&mut s, "sheet-list", None, json!({"mode": "add", "w": 1200, "h": 800}));
    let r = call(&mut s, "sheet-list", None, json!({"mode": "add", "w": 1200, "h": 800}));
    assert!(r["message"].as_str().unwrap().contains("Line 2"), "{r}");
    let list = job().spec.sheet_list;
    assert_eq!(list.len(), 2, "{list:?}");
    assert_eq!((list[0].stock_ref.as_str(), list[0].qty, list[1].qty), ("D1", Some(2), Some(2)));

    let info = call(&mut s, "info", None, json!({}));
    assert_eq!(info["data"]["sheet_list"].as_array().unwrap().len(), 2, "{info}");
    let n = &info["data"]["nest_on"];
    assert_eq!(n["listed"], 2, "{n}");
    assert!(n["line"].as_str().unwrap().starts_with("Job's sheet list (2), then stock first"), "{n}");

    // Nest: the two drops, the two 1200 × 800, then the stock's big sheets.
    let r = call(&mut s, "nest", None, json!({}));
    let j = job();
    let f = sizes(&j);
    assert_eq!(&f[..4], &[(1000.0, 500.0, "D1".to_string()), (1000.0, 500.0, "D1".into()), (1200.0, 800.0, String::new()), (1200.0, 800.0, String::new())], "{r}");
    assert!(f[4..].iter().all(|x| x.2 == "BIG"), "then the stock: {f:?}");
    assert_eq!(f.iter().filter(|x| x.2 == "D1").count(), 2, "the stock doesn't offer the listed drops again");
    assert_eq!(crate::nest::pieces_on(&j.sheets, &j.formats), 30);
    assert!(r["message"].as_str().unwrap().contains("of sizes from the job's sheet list"), "{r}");
    check_sheets(&j);

    // The searches never swap a listed sheet for another, however low its
    // usage: best combination, best format, minimum efficiency (JS3).
    let was = s.ctx.cfg.stock.clone();
    (s.ctx.cfg.stock.best_combination, s.ctx.cfg.stock.combination_min, s.ctx.cfg.stock.best_format, s.ctx.cfg.stock.min_efficiency) = (true, 0.99, true, 0.99);
    call(&mut s, "nest", None, json!({}));
    let j = job();
    assert_eq!(&sizes(&j)[..4], &f[..4], "the list's four sheets first, as listed");
    assert_eq!(crate::nest::pieces_on(&j.sheets, &j.formats), 30);
    s.ctx.cfg.stock = was;

    // The list's order is the nesting order.
    call(&mut s, "sheet-list", None, json!({"mode": "move", "line": 2, "to": 1}));
    call(&mut s, "nest", None, json!({}));
    assert_eq!(sizes(&job())[0], (1200.0, 800.0, String::new()));

    // As many as needed: everything that fits goes on that size.
    call(&mut s, "sheet-list", None, json!({"mode": "qty", "line": 1, "as_needed": true}));
    call(&mut s, "nest", None, json!({}));
    let j = job();
    assert!(j.formats.iter().all(|f| (f.w, f.h) == (1200.0, 800.0)), "{:?}", sizes(&j));
    assert_eq!(crate::nest::pieces_on(&j.sheets, &j.formats), 30);

    // Without the stock (stock=off) a stock line can't be read: said, sizes still used.
    call(&mut s, "sheet-list", None, json!({"mode": "qty", "line": 1, "qty": 1}));
    let r = call(&mut s, "nest", None, json!({"stock": "off"}));
    assert!(r["message"].as_str().unwrap().contains("Line 2 (D1) of the job's sheet list wasn't used"), "{r}");
    let f = sizes(&job());
    assert_eq!(f[0], (1200.0, 800.0, String::new()));
    assert!(f[1..].iter().all(|x| (x.0, x.1, x.2.as_str()) == (3000.0, 1500.0, "")), "then the job's size: {f:?}");

    // Refused: no such sheet, another thickness, too small for the margin, a bad line.
    assert!(err(&mut s, "sheet-list", json!({"mode": "add", "ref": "NOPE"})).contains("No sheet 'NOPE'"));
    assert!(err(&mut s, "sheet-list", json!({"mode": "add", "ref": "THICK"})).contains("the job is"));
    assert!(err(&mut s, "sheet-list", json!({"mode": "add", "w": 8, "h": 8})).contains("edge margin"));
    assert!(err(&mut s, "sheet-list", json!({"mode": "add", "ref": "D1", "w": 8, "h": 8})).contains("not both"));
    assert!(err(&mut s, "sheet-list", json!({"mode": "qty", "line": 9, "qty": 2})).contains("from 1 to 2"));
    assert!(err(&mut s, "sheet-list", json!({"mode": "add", "w": 900, "h": 900, "qty": 0})).contains("1 or more"));

    // A drop gone from stock is left out, and said.
    call(&mut s, "stock", None, json!({"mode": "remove", "ref": "D1", "qty": 2}));
    let r = call(&mut s, "nest", None, json!({}));
    assert!(r["message"].as_str().unwrap().contains("no longer in the sheet stock"), "{r}");

    // Remove, undo brings it back, clear.
    call(&mut s, "sheet-list", None, json!({"mode": "remove", "line": 2}));
    assert_eq!(job().spec.sheet_list.len(), 1);
    call(&mut s, "undo", None, json!({}));
    assert_eq!(job().spec.sheet_list.len(), 2);
    call(&mut s, "sheet-list", None, json!({"mode": "clear"}));
    assert!(job().spec.sheet_list.is_empty());
    assert_eq!(call(&mut s, "info", None, json!({}))["data"]["nest_on"]["listed"], 0);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_empty_sheet_shows_zero_usage_not_minus_zero() {
    let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 10.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
    let (u, w, _) = sheet_usage(&[], &[], &spec, &SheetFormat::rect(spec.w, spec.h));
    assert!(u == 0.0 && u.is_sign_positive() && w.is_sign_positive(), "{u} {w}");
    assert_eq!(format!("{u:.1}%"), "0.0%");
}

#[test]
fn sheets_added_by_hand_are_filled_first_and_kept() {
    // JS7–JS9: sheet-add puts empty sheets in the job; they stay while
    // empty, nest fills them first and keeps them as they are once they have
    // parts, and nests the sheets it made itself again.
    let d = dir("own_sheets");
    let jp = d.join("demo.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(stock_ctx(&d));
    call(&mut s, "new", Some(jp), json!({"w": 3000, "h": 1500, "thickness": 3}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "BIG", "w": 3000, "h": 1500, "thickness": 3, "qty": 5}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "D1", "w": 1000, "h": 500, "thickness": 3, "qty": 2}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 30}));
    let job = || jobfile::load(Path::new(jp)).unwrap();
    call(&mut s, "nest", None, json!({}));
    assert!(job().formats.iter().all(|f| !f.own && f.stock_ref == "BIG"), "nest's own sheets");

    // Two empty 1200 × 800 added by hand: after the nested sheet, kept while empty.
    let r = call(&mut s, "sheet-add", None, json!({"w": 1200, "h": 800, "qty": 2}));
    assert!(r["message"].as_str().unwrap().contains("Added 2 empty 1200 × 800 mm"), "{r}");
    let j = job();
    assert_eq!(j.sheets.len(), 3);
    assert!(j.sheets[1].is_empty() && j.sheets[2].is_empty() && j.formats[1].own && j.formats[2].own);
    assert!(j.stale, "the nesting no longer matches the sheets");

    // Nest: the added sheets first, filled; the stock's sheets made again after them.
    let r = call(&mut s, "nest", None, json!({}));
    let j = job();
    assert!(j.formats[..2].iter().all(|f| f.own && (f.w, f.h) == (1200.0, 800.0)), "{:?}", j.formats);
    assert!(!j.sheets[0].is_empty() && !j.sheets[1].is_empty());
    assert!(j.formats[2..].iter().all(|f| !f.own && f.stock_ref == "BIG"));
    assert_eq!(r["data"]["filled"], json!([1, 2]), "{r}");
    assert_eq!(crate::nest::pieces_on(&j.sheets, &j.formats), 30);
    check_sheets(&j);

    // Sheet 2 keeps its parts as they are; sheet 1 emptied by hand is filled again.
    let two = j.sheets[1].clone();
    let r = call(&mut s, "sheet-empty", None, json!({"sheet": 1}));
    assert!(r["message"].as_str().unwrap().contains("it stays, empty"), "{r}");
    assert!(job().sheets[0].is_empty() && job().formats[0].own);
    let r = call(&mut s, "nest", None, json!({}));
    let j = job();
    assert_eq!(j.sheets[1], two, "kept exactly as it was");
    assert!(!j.sheets[0].is_empty());
    assert_eq!((r["data"]["kept"].clone(), r["data"]["filled"].clone()), (json!([2]), json!([1])), "{r}");
    assert!(r["message"].as_str().unwrap().contains("Sheet 2 you added kept its parts"), "{r}");
    assert_eq!(crate::nest::pieces_on(&j.sheets, &j.formats), 30, "the kept parts aren't nested twice");

    // Emptying a sheet nest made takes it out.
    let n = j.sheets.len();
    let r = call(&mut s, "sheet-empty", None, json!({"sheet": n}));
    assert!(r["message"].as_str().unwrap().contains("took the sheet out"), "{r}");
    assert_eq!(job().sheets.len(), n - 1);

    // A stock drop: at most what is free; a kept one isn't offered again.
    assert!(err(&mut s, "sheet-add", json!({"ref": "D1", "qty": 3})).contains("Only 2 of 'D1'"));
    call(&mut s, "sheet-add", None, json!({"ref": "D1", "qty": 2, "pick": false}));
    let j = job();
    assert_eq!((j.spec.w, j.spec.h), (3000.0, 1500.0), "pick=false: the job's sheet stays");
    call(&mut s, "nest", None, json!({}));
    let j = job();
    assert_eq!(j.formats.iter().take(j.sheets.len()).filter(|f| f.stock_ref == "D1").count(), 2, "{:?}", j.formats);
    assert_eq!(crate::nest::pieces_on(&j.sheets, &j.formats), 30);

    // As many as needed: one empty sheet, and the line on the job's sheet list.
    let before = job().sheets.len();
    call(&mut s, "sheet-add", None, json!({"w": 1000, "h": 1000, "as_needed": true}));
    let j = job();
    assert_eq!(j.sheets.len(), before + 1);
    assert_eq!(j.spec.sheet_list.last().map(|l| (l.w, l.h, l.qty)), Some((1000.0, 1000.0, None)));
    assert!(err(&mut s, "sheet-add", json!({"w": 1000, "h": 1000, "qty": 2, "as_needed": true})).contains("not both"));
    assert!(err(&mut s, "sheet-add", json!({"w": 8, "h": 8})).contains("edge margin"));

    // Removing an added sheet; undo brings it back.
    let n = job().sheets.len();
    call(&mut s, "sheet-delete", None, json!({"sheet": n}));
    assert_eq!(job().sheets.len(), n - 1);
    call(&mut s, "undo", None, json!({}));
    assert_eq!(job().sheets.len(), n);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn added_stock_sheets_share_the_rack_and_empty_sheets_get_no_program() {
    // JS3, JS7: an added stock sheet and its as-many-as-needed line share
    // what is on the rack; a locked item can't be added; JS9: an added sheet
    // left empty gets no CNC program.
    let d = dir("own_sheets_rack");
    let jp = d.join("rack.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(stock_ctx(&d));
    call(&mut s, "new", Some(jp), json!({"w": 3000, "h": 1500, "thickness": 3}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "ONE", "w": 1000, "h": 500, "thickness": 3, "qty": 1}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "LCK", "w": 1000, "h": 500, "thickness": 3, "qty": 3, "blocked": true}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 20}));
    let job = || jobfile::load(Path::new(jp)).unwrap();
    assert!(err(&mut s, "sheet-add", json!({"ref": "LCK", "pick": false})).contains("locked"));
    call(&mut s, "sheet-add", None, json!({"ref": "ONE", "as_needed": true, "pick": false}));
    call(&mut s, "nest", None, json!({}));
    let j = job();
    assert_eq!(j.formats.iter().take(j.sheets.len()).filter(|f| f.stock_ref == "ONE").count(), 1, "one on the rack: {:?}", j.formats);
    assert_eq!(crate::nest::pieces_on(&j.sheets, &j.formats), 20);

    // A 100 × 100 sheet nothing fits stays empty: no program for it.
    call(&mut s, "sheet-add", None, json!({"w": 100, "h": 100}));
    call(&mut s, "nest", None, json!({}));
    let j = job();
    let k = j.formats.iter().position(|f| f.w == 100.0).unwrap();
    assert!(j.sheets[k].is_empty() && j.formats[k].own && k + 1 < j.sheets.len(), "{:?}", j.formats);
    let out = d.join("cnc");
    let e = call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    let progs = e["files"].as_array().unwrap().iter().filter(|f| !f.as_str().unwrap().ends_with(".csv")).count();
    assert_eq!(progs, j.sheets.len() - 1, "{e}");
    let m = e["message"].as_str().unwrap();
    assert!(m.starts_with(&format!("{progs} programs written")), "{m}");
    // A cut line on the empty sheet is something to cut: it gets its program.
    call(&mut s, "sheet-add", None, json!({"w": 1000, "h": 1000}));
    let n = job().sheets.len();
    call(&mut s, "cut-line", None, json!({"sheet": n, "points": "500,0;500,1000"}));
    let e = call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    let files: Vec<&str> = e["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
    assert!(files.iter().any(|f| f.ends_with(&format!("X{n}.CNC"))), "{e}");
    assert!(e["message"].as_str().unwrap().starts_with(&format!("{} programs written", progs + 1)), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_poorly_used_last_stock_sheet_is_dropped_not_the_whole_stock() {
    // NST-3, ST3: under the minimum efficiency only the poorly used sheet is
    // dropped; the well used sheets of the same stock item stay, and the rest
    // goes on the job's sheet size (stock may run out).
    let d = dir("min_eff_one_sheet");
    let jp = d.join("m.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(stock_ctx(&d));
    s.ctx.cfg.stock.min_efficiency = 0.5;
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "BIG", "w": 3000, "h": 1500, "thickness": 3, "qty": 10}));
    call(&mut s, "new", Some(jp), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 500, "h": 400, "qty": 45}));
    let r = call(&mut s, "nest", None, json!({}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    let refs: Vec<&str> = j.formats.iter().map(|f| f.stock_ref.as_str()).collect();
    let big: usize = j.formats.iter().filter(|f| f.stock_ref == "BIG").map(|f| f.runs()).sum();
    assert!(big >= 2, "the well used stock sheets stay: {refs:?} {r}");
    for (k, (sh, f)) in j.sheets.iter().zip(&j.formats).enumerate() {
        let used: f64 = sh.iter().map(|p| j.parts[p.part].net_area()).sum();
        assert!(f.stock_ref.is_empty() || used / f.area_mm2() >= 0.5, "stock sheet {} used under 50 %: {refs:?}", k + 1);
    }
    assert_eq!(nest::pieces_on(&j.sheets, &j.formats), 45, "{r}");
    assert_eq!(big, 2, "{refs:?}");
    assert!(refs.contains(&""), "the rest on the job's sheet size: {refs:?}");
    check_sheets(&j);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn stock_only_keeps_every_part_nested_rather_than_drop_a_low_sheet() {
    // ST3, SV6: with stock only, dropping the poorly used third BIG sheet
    // would leave parts unnested: the nesting that places them all stays.
    let d = dir("min_eff_stock_only");
    let jp = d.join("m.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(stock_ctx(&d));
    s.ctx.cfg.stock.min_efficiency = 0.5;
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "BIG", "w": 3000, "h": 1500, "thickness": 3, "qty": 10}));
    call(&mut s, "new", Some(jp), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 500, "h": 400, "qty": 45}));
    let r = call(&mut s, "nest", None, json!({"stock": "only"}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    let refs: Vec<&str> = j.formats.iter().map(|f| f.stock_ref.as_str()).collect();
    assert_eq!(nest::pieces_on(&j.sheets, &j.formats), 45, "{refs:?} {r}");
    assert!(refs.iter().all(|f| *f == "BIG"), "{refs:?} {r}");
    assert_eq!(nest::sheets_cut(&j.formats, j.sheets.len()), 3, "{r}");
    check_sheets(&j);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn taking_parts_off_keeps_the_jobs_other_empty_sheets() {
    // NST-5: unplace and remove-part take out only the sheets they emptied,
    // and say which; an empty stock sheet added to fill by hand stays booked.
    let d = dir("keep_empty");
    let jp = d.join("e.snjob");
    let jp = jp.to_str().unwrap();
    let ctx = stock_ctx(&d);
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "E1", "w": 2500, "h": 1250, "thickness": 3, "qty": 3}));
    call(&mut s, "new", Some(jp), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 300, "qty": 4}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    call(&mut s, "stock-book", None, json!({"mode": "book"}));
    call(&mut s, "sheet-add", None, json!({"ref": "E1"}));
    let e1 = || crate::stock::Stock::load(&lib).unwrap().get("E1").unwrap().qty;
    assert_eq!(e1(), 2);
    let r = call(&mut s, "unplace", None, json!({"sheet": 1, "item": 4}));
    assert_eq!(jobfile::load(Path::new(jp)).unwrap().sheets.len(), 2, "{r}");
    assert_eq!(e1(), 2, "the empty stock sheet stays taken: {r}");
    let r = call(&mut s, "remove-part", None, json!({"part": 1}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert_eq!((j.sheets.len(), j.format(0).stock_ref.as_str()), (1, "E1"), "{r}");
    assert!(r["message"].as_str().unwrap().contains("Sheet 1 "), "says which sheet went: {r}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn undoing_a_booked_sheet_renest_brings_its_remnant_back() {
    // RN4, RN6: book → re-nest (its remnant is replaced) → undo.
    let d = dir("renest_book");
    let jp = d.join("demo.snjob");
    let jp = jp.to_str().unwrap();
    let ctx = stock_ctx(&d);
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(jp), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "S1", "w": 2000, "h": 1000, "thickness": 3, "qty": 2}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 6}));
    call(&mut s, "nest", None, json!({}));
    call(&mut s, "remnant", None, json!({"mode": "auto", "sheet": 1}));
    call(&mut s, "stock-book", None, json!({"mode": "book"}));
    let remnants = || crate::stock::Stock::load(&lib).unwrap().items.into_iter().filter(|x| x.kind.is_remnant()).map(|x| x.reference).collect::<Vec<_>>();
    let made = jobfile::load(Path::new(jp)).unwrap().formats[0].made.clone();
    assert!(!made.is_empty());
    assert_eq!(remnants(), made);
    // Re-nesting drops the remnant line, so the stored remnant goes.
    call(&mut s, "renest-sheet", None, json!({"sheet": 1}));
    assert!(remnants().is_empty(), "replaced by nothing: no line now");
    call(&mut s, "undo", None, json!({}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert!(!j.formats[0].made.is_empty(), "the restored sheet has its remnant again");
    assert_eq!(remnants(), j.formats[0].made, "in stock, and nothing left behind");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_remnant_is_nested_inside_its_outline_and_used_first() {
    let d = dir("stock_remnant");
    let jp = d.join("r.snjob");
    let jp = jp.to_str().unwrap();
    let mut ctx = stock_ctx(&d);
    // Keep the remnant as stored (no turning for the machine) so the test knows its shape.
    ctx.cfg.stock.remnant_rotation = crate::stock::RemnantRotation::NotAllowed;
    let mut st = crate::stock::Stock::default();
    st.add_sheet(crate::stock::Item::sheet("A", 0, 3.0, 3000.0, 1500.0, 5), true).unwrap();
    // An L-shaped remnant: 1200 wide at the bottom, 400 wide above y = 500.
    let l = crate::stock::Outline { outer: vec![[0.0, 0.0], [1200.0, 0.0], [1200.0, 500.0], [400.0, 500.0], [400.0, 1500.0], [0.0, 1500.0]], holes: vec![] };
    let parent = st.get("A").unwrap().clone();
    st.add_remnant(l, &parent, 1, Some("A-1".into()), "old");
    st.save(&ctx.library_dir).unwrap();
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(jp), json!({"thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 12, "rotate": false}));
    call(&mut s, "nest", None, json!({}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert_eq!(j.format(0).stock_ref, "A-1", "remnants first");
    assert!(j.format(0).remnant);
    assert!(!j.sheets[0].is_empty(), "parts go on the remnant");
    check_sheets(&j);
    // Nothing in the cut-away corner.
    assert!(j.sheets[0].iter().all(|p| !(p.x + p.w > 400.0 && p.y + p.h > 500.0)), "{:?}", j.sheets[0]);
    // A part can't be moved into the missing corner.
    let e = err(&mut s, "move", json!({"sheet": 1, "item": 1, "x": 800, "y": 900}));
    assert!(e.contains("overlap") || e.contains("margin") || e.contains("sheet"), "{e}");
    // The picture draws its outline.
    let png = d.join("r.png");
    call(&mut s, "render", None, json!({"sheet": 1, "out": png.to_str().unwrap()}));
    assert!(png.exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn stock_runs_out_and_sheets_are_picked_by_hand() {
    let d = dir("stock_out");
    let jp = d.join("o.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(stock_ctx(&d));
    call(&mut s, "new", Some(jp), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "ONE", "w": 1000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 450, "h": 450, "qty": 10}));
    // Only stock: 4 fit on the one sheet, the rest wait.
    let r = call(&mut s, "nest", None, json!({"stock": "only"}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert_eq!((j.sheets.len(), j.sheets[0].len()), (1, 4), "{r}");
    assert!(r["message"].as_str().unwrap().contains("4 of 10"), "{r}");
    // Default options: the rest go on the job's sheet size.
    call(&mut s, "nest", None, json!({}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert_eq!(j.sheets.iter().map(|s| s.len()).sum::<usize>(), 10);
    assert!(j.format(1).stock_ref.is_empty(), "the job's own sheet");
    // Off: the job's sheet only.
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert!(j.formats.iter().all(|f| f.stock_ref.is_empty()));
    // Sheets by hand: from stock, a size, refused when the stock has none left.
    call(&mut s, "clear-sheets", None, json!({}));
    call(&mut s, "sheet-add", None, json!({"ref": "ONE"}));
    let e = err(&mut s, "sheet-add", json!({"ref": "ONE"}));
    assert!(e.contains("no more in stock"), "{e}");
    call(&mut s, "sheet-add", None, json!({"w": 1200, "h": 600}));
    call(&mut s, "place", None, json!({"part": 1, "sheet": "2"}));
    let e = err(&mut s, "sheet-change", json!({"sheet": 2, "w": 300, "h": 300}));
    assert!(e.contains("outside"), "{e}");
    call(&mut s, "sheet-delete", None, json!({"sheet": 1}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert_eq!(j.sheets.len(), 1);
    assert_eq!(j.spec_at(0).w, 1200.0);
    // Stock edits: quantity to 0 deletes; the rules are read-only here.
    call(&mut s, "stock", None, json!({"mode": "remove", "ref": "ONE"}));
    assert!(s.ctx.stock().unwrap().get("ONE").is_none());
    let rules = call(&mut s, "stock", None, json!({"mode": "rules"}));
    assert_eq!(rules["data"]["use_stock"], true, "{rules}");
    let _ = std::fs::remove_dir_all(&d);
}

/// The automatic leads, micro-joints and true-shape nesting the window uses are
/// what the agent operations give too (one cut plan, `cnc::plan`).
#[test]
fn agent_leads_and_joints_follow_the_machine_rules() {
    let d = dir("leads_joints");
    let jp = d.join("lj.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1500, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 120, "qty": 2}));
    call(&mut s, "add-shape", None, json!({"shape": "l-bracket", "w": 200, "h": 160, "qty": 4}));
    call(&mut s, "nest", None, json!({}));
    // Leads from the machine's tables (the default type), joints automatic.
    let r = call(&mut s, "leads", None, json!({"mode": "auto", "position": 9}));
    assert!(r["message"].as_str().unwrap().contains("Automatic lead-ins"), "{r}");
    call(&mut s, "joints", None, json!({"mode": "auto"}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert!(j.parts.iter().all(|p| p.tech.is_some_and(|t| t.lead_type == nest::LeadType::Machine && t.corner_start && t.joint_every == 100.0)));
    let info = call(&mut s, "part-info", None, json!({"part": 1}));
    assert_eq!(info["data"]["technology"]["lead_type"], "machine", "{info}");
    // The cut plan: a 300 × 120 rectangle (840 mm round) gets ceil(840 / 100) = 9
    // joints, made even = 10; every contour has a lead.
    let plan = crate::cnc::plan(&j.parts, &j.sheets[0], &j.spec_at(0));
    let rect: Vec<_> = plan.contours.iter().filter(|c| !c.inner && j.sheets[0][c.part_no - 1].part == 0).collect();
    assert!(!rect.is_empty());
    assert!(rect.iter().all(|c| c.joints.len() == 10), "{:?}", rect.iter().map(|c| c.joints.len()).collect::<Vec<_>>());
    assert!(plan.contours.iter().all(|c| c.lead_path.len() >= 2));
    // A given spacing; delete takes the automatic joints away too.
    call(&mut s, "joints", None, json!({"mode": "auto", "parts": "1", "every": 50}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert_eq!(j.parts[0].tech.unwrap().joint_every, 50.0);
    assert!(err(&mut s, "joints", json!({"mode": "auto", "every": 0})).contains("more than 0"));
    call(&mut s, "joints", None, json!({"mode": "delete"}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    let plan = crate::cnc::plan(&j.parts, &j.sheets[0], &j.spec_at(0));
    assert!(plan.contours.iter().all(|c| c.joints.is_empty()));
    // Leads deleted: back to a plain type with no length.
    call(&mut s, "leads", None, json!({"mode": "delete"}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert!(j.parts.iter().all(|p| p.tech.is_some_and(|t| t.lead_type == nest::LeadType::Line && t.lead_in == 0.0)));
    let _ = std::fs::remove_dir_all(&d);
}

/// Nesting by outline through the agent: small L brackets turn into each
/// other's notches, so they need less sheet than their boxes would.
#[test]
fn agent_nest_interlocks_parts_by_their_outline() {
    let d = dir("true_shape");
    let jp = d.join("ts.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "l-bracket", "w": 200, "h": 200, "qty": 12}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    check_sheets(&j);
    // Twelve 200 × 200 boxes need more than one 1000 × 500 sheet (at most 4 × 2 = 8
    // fit); by their outline they all go on one.
    assert_eq!(j.sheets.len(), 1, "{:?}", j.sheets.iter().map(|s| s.len()).collect::<Vec<_>>());
    assert_eq!(j.sheets[0].len(), 12);
    let _ = std::fs::remove_dir_all(&d);
}

/// The window's Do All searches reach agents' `nest`: best sheet combination
/// and best sheet format both take the small sheet that 4 parts fill well.
#[test]
fn agent_nest_follows_best_combination_and_best_format() {
    let d = dir("best_sheets");
    let jp = d.join("b.snjob");
    let jp = jp.to_str().unwrap();
    let mut ctx = stock_ctx(&d);
    ctx.cfg.stock.fallback_job_size = false;
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(jp), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "BIG", "w": 3000, "h": 1500, "thickness": 3, "qty": 5}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "SMALL", "w": 1000, "h": 1000, "thickness": 3, "qty": 5}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 450, "h": 450, "qty": 4}));
    let refs = |jp: &str| jobfile::load(Path::new(jp)).unwrap().formats.iter().map(|f| f.stock_ref.clone()).collect::<Vec<_>>();
    call(&mut s, "nest", None, json!({}));
    assert_eq!(refs(jp), ["BIG"], "largest first without the searches");
    for (combo, format) in [(true, false), (false, true)] {
        s.ctx.cfg.stock.best_combination = combo;
        s.ctx.cfg.stock.combination_min = 0.2;
        s.ctx.cfg.stock.best_format = format;
        call(&mut s, "nest", None, json!({}));
        assert_eq!(refs(jp), ["SMALL"], "combination {combo}, format {format}");
        assert_eq!(jobfile::load(Path::new(jp)).unwrap().sheets[0].len(), 4);
    }
    let rules = call(&mut s, "stock", None, json!({"mode": "rules"}));
    assert_eq!(rules["data"]["best_sheet_format"], true, "{rules}");
    let _ = lib;
    let _ = std::fs::remove_dir_all(&d);
}

/// Booking names the new remnants as told, and a moved remnant line remakes
/// them — until one is used, then they stay.
#[test]
fn agent_booking_names_and_remakes_remnants() {
    let d = dir("remake");
    let jp = d.join("r.snjob");
    let jp = jp.to_str().unwrap();
    let ctx = stock_ctx(&d);
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(jp), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 400, "qty": 4}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    let mx = j.sheets[0].iter().map(|p| p.x + p.w).fold(0.0, f64::max);
    call(&mut s, "remnant", None, json!({"mode": "line", "x": mx + 20.0}));
    let st = call(&mut s, "stock-book", None, json!({"mode": "status"}));
    let rows = st["data"]["would_store_remnants"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 1, "{st}");
    assert!(!rows[0]["ref"].as_str().unwrap().is_empty());
    assert!(err(&mut s, "stock-book", json!({"mode": "book", "refs": "A,B"})).contains("1 new remnant"));
    call(&mut s, "stock-book", None, json!({"mode": "book", "refs": "RACK-C-7"}));
    assert!(crate::stock::Stock::load(&lib).unwrap().get("RACK-C-7").is_some());
    // Booked: moving the line remakes the (unused) remnant.
    call(&mut s, "remnant", None, json!({"mode": "line", "x": mx + 120.0}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    let again = j.formats[0].made.clone();
    assert_eq!(again.len(), 1);
    let st = crate::stock::Stock::load(&lib).unwrap();
    assert!(st.get("RACK-C-7").is_none() && st.get(&again[0]).is_some(), "replaced");
    assert_eq!(st.items.iter().filter(|x| x.kind.is_remnant()).count(), 1);
    // Once it's used, moving the line keeps it, and says so.
    crate::stock::Stock::update(&crate::library::Library::at(&lib, &Who::new("kim", "PROG-2"), &Clock::pc()), |s| s.take(&again[0], 1, false)).unwrap();
    let r = call(&mut s, "remnant", None, json!({"mode": "line", "x": mx + 220.0}));
    assert!(r["message"].as_str().unwrap().contains("already in use"), "{r}");
    assert_eq!(jobfile::load(Path::new(jp)).unwrap().formats[0].made, again);
    let _ = std::fs::remove_dir_all(&d);
}

/// A refused operation changes nothing, not even in the session; an edited
/// disc changes its whole diameter and a quantity edit leaves sizes alone; an
/// MCP call with a job that isn't a path is refused, not run on the open job.
#[test]
fn refusals_change_nothing_and_edits_change_only_what_was_asked() {
    let d = dir("refusals");
    let jp = d.join("r.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "disc", "w": 100, "qty": 1}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let kerf = s.job.as_ref().unwrap().spec.kerf;
    err(&mut s, "compensation", json!({"system": "on", "sheet": 999}));
    assert_eq!(s.job.as_ref().unwrap().spec.kerf, kerf, "refused: nothing kept");
    call(&mut s, "edit-part", None, json!({"part": 1, "w": 200}));
    let p = &jobfile::load(Path::new(jp)).unwrap().parts[0];
    assert_eq!((p.w, p.h), (200.0, 200.0), "a disc's diameter is both sizes");
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100, "qty": 1}));
    s.job.as_mut().unwrap().parts[1].w = 0.5;
    call(&mut s, "edit-part", None, json!({"part": 2, "qty": 10}));
    assert_eq!(jobfile::load(Path::new(jp)).unwrap().parts[1].w, 0.5, "a quantity edit leaves the size");
    let r = crate::mcp::handle(&mut s, &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "clear-sheets", "arguments": {"job": 123}}})).unwrap();
    assert_eq!(r["result"]["isError"], true, "{r}");
    assert!(!jobfile::load(Path::new(jp)).unwrap().sheets.is_empty(), "the open job wasn't touched");
    let _ = std::fs::remove_dir_all(&d);
}

/// Stock only, nothing in stock: no sheet is made up. Two jobs nested on the
/// last sheet: the second booking takes nothing and stores no remnants of a
/// sheet it couldn't take.
#[test]
fn stock_only_never_invents_a_sheet_and_a_failed_booking_stores_no_remnants() {
    let d = dir("stock_last");
    let ctx = stock_ctx(&d);
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    let (ja, jb) = (d.join("a.snjob"), d.join("b.snjob"));
    let (ja, jb) = (ja.to_str().unwrap(), jb.to_str().unwrap());
    call(&mut s, "new", Some(ja), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 2}));
    call(&mut s, "nest", None, json!({"stock": "only"}));
    assert!(jobfile::load(Path::new(ja)).unwrap().sheets.iter().all(|s| s.is_empty()));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "LAST", "w": 2000, "h": 1000, "thickness": 3, "qty": 1}));
    for jp in [ja, jb] {
        if jp == jb {
            call(&mut s, "new", Some(jb), json!({"w": 2000, "h": 1000, "thickness": 3}));
            call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 2}));
        }
        call(&mut s, "nest", Some(jp), json!({"stock": "only"}));
        assert_eq!(jobfile::load(Path::new(jp)).unwrap().formats[0].stock_ref, "LAST");
        call(&mut s, "remnant", None, json!({"mode": "line", "x": 800.0}));
    }
    call(&mut s, "stock-book", Some(ja), json!({"mode": "book"}));
    let remnants = |lib: &Path| crate::stock::Stock::load(lib).unwrap().items.iter().filter(|x| x.kind.is_remnant()).count();
    assert_eq!(remnants(&lib), 1);
    let r = call(&mut s, "stock-book", Some(jb), json!({"mode": "book"}));
    assert!(r["message"].as_str().unwrap().contains("remnants not stored"), "{r}");
    assert_eq!(remnants(&lib), 1, "no remnant of a sheet that wasn't taken");
    let _ = std::fs::remove_dir_all(&d);
}

/// SV10 for agents: two agents on two PCs nest on the last 2000 × 1000
/// sheet. Sam's agent on PROG-1 books first; Kim's agent on PROG-2 books ten
/// minutes later and is told who took the sheet and when. Nothing is taken
/// for it, and nesting again books what's in stock now (SV11).
#[test]
fn an_agents_stock_book_names_who_took_the_last_sheet() {
    let d = dir("stock_gone");
    let clock = Clock::at(1_794_216_000); // 2026-11-09 09:20 UTC
    let agent = |user: &str, pc: &str| {
        let mut ctx = stock_ctx(&d);
        ctx.who = Who::new(user, pc).as_agent();
        ctx.clock = clock.clone();
        Session::new(ctx)
    };
    let (mut prog1, mut prog2) = (agent("sam", "PROG-1"), agent("kim", "PROG-2"));
    let lib = d.join("library");
    let (ja, jb) = (d.join("DEMO-001 frames.snjob"), d.join("DEMO-002 brackets.snjob"));
    let (ja, jb) = (ja.to_str().unwrap(), jb.to_str().unwrap());
    call(&mut prog1, "stock", None, json!({"mode": "create", "ref": "LAST", "w": 2000, "h": 1000, "thickness": 3, "qty": 1}));
    call(&mut prog2, "stock", None, json!({"mode": "create", "ref": "SMALL", "w": 1500, "h": 750, "thickness": 3, "qty": 2}));
    for (s, jp) in [(&mut prog1, ja), (&mut prog2, jb)] {
        call(s, "new", Some(jp), json!({"w": 2000, "h": 1000, "thickness": 3}));
        call(s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 4}));
        call(s, "nest", None, json!({"stock": "only"}));
        assert_eq!(jobfile::load(Path::new(jp)).unwrap().formats[0].stock_ref, "LAST");
    }
    call(&mut prog1, "stock-book", None, json!({"mode": "book"}));
    clock.advance(std::time::Duration::from_secs(10 * 60));
    let r = call(&mut prog2, "stock-book", None, json!({"mode": "book"}));
    let m = r["message"].as_str().unwrap();
    assert!(m.starts_with("Not booked: sam on PROG-1 (agent) took the last 2000 × 1000 (LAST) at 09:20"), "{r}");
    assert!(m.contains("nest again"), "says what to do: {r}");
    let st = crate::stock::Stock::load(&lib).unwrap();
    assert_eq!((st.get("LAST").unwrap().qty, st.get("SMALL").unwrap().qty), (0, 2), "nothing taken for PROG-2");
    // The stock says who changed it, and when (SV9).
    let l = call(&mut prog2, "stock", None, json!({"mode": "list", "show_zero": true}));
    let row = |r: &str| l["data"]["sheets"].as_array().unwrap().iter().find(|x| x["ref"] == r).cloned().unwrap();
    assert_eq!((row("LAST")["changed_by"].as_str(), row("LAST")["changed_at"].as_str()), (Some("sam on PROG-1 (agent)"), Some("2026-11-09 09:20")), "{l}");
    assert_eq!(row("SMALL")["changed_by"].as_str(), Some("kim on PROG-2 (agent)"), "{l}");
    // Nesting again plans from the stock as it is now, and books it.
    let r = call(&mut prog2, "nest", None, json!({"stock": "only"}));
    assert!(jobfile::load(Path::new(jb)).unwrap().formats.iter().all(|f| f.stock_ref == "SMALL"), "{r}");
    assert_eq!(crate::stock::Stock::load(&lib).unwrap().get("SMALL").unwrap().qty, 1, "{r}");
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// The machine file's material × thickness sections (MTL1–MTL9), through the
// agent operations. Each test puts a made-up machine file on its own thread.
// ---------------------------------------------------------------------------

fn demo_machine() {
    crate::ct1::set_thread_active(Some(crate::ct1::MachineTech::from_text(&crate::ct1::demo_sections_file())));
}

#[test]
fn an_agent_sees_which_machine_table_the_job_uses() {
    demo_machine();
    let d = dir("mtl_table");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"material": "mild steel", "thickness": 3, "gap": 5, "margin": 5}));
    let r = call(&mut s, "machine-tech", None, json!({}));
    assert_eq!(r["data"]["section"]["thickness_from"], 2.2, "{r}");
    assert_eq!(r["data"]["table"], "Machine table: 0010 mild steel 2.2–3.2 mm");
    assert_eq!((r["data"]["spacing"]["machine_gap"].as_f64(), r["data"]["spacing"]["machine_margin"].as_f64()), (Some(6.0), Some(12.0)));
    assert_eq!(r["data"]["joints"]["gap"], 0.35);
    assert!(r["message"].as_str().unwrap().contains("Machine part gap 6 mm"), "{r}");
    // Between two ranges: the machine's own values.
    let r = call(&mut s, "machine-tech", None, json!({"thickness": 1.65}));
    assert!(r["data"]["section"].is_null(), "{r}");
    assert!(r["data"]["table"].as_str().unwrap().contains("global"));
    // Another material without touching the job.
    let r = call(&mut s, "machine-tech", None, json!({"material": "stainless", "thickness": 8}));
    assert_eq!(r["data"]["spacing"]["machine_gap"], 9.0, "{r}");
    assert_eq!(jobfile::load(&job).unwrap().spec.material, 0);
}

#[test]
fn use_machine_values_takes_the_plates_gap_and_margin() {
    demo_machine();
    let d = dir("mtl_spacing");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"material": "mild steel", "thickness": 3, "gap": 5, "margin": 5}));
    // Changing the thickness alone never changes the sheet's spacing.
    call(&mut s, "set-sheet", None, json!({"thickness": 15}));
    let j = jobfile::load(&job).unwrap();
    assert_eq!((j.spec.gap, j.spec.margin), (5.0, 5.0));
    // The one-click action: the plate's gap and widest margin.
    let r = call(&mut s, "set-sheet", None, json!({"machine_spacing": true}));
    assert!(r["message"].as_str().unwrap().contains("Machine spacing"), "{r}");
    let j = jobfile::load(&job).unwrap();
    assert_eq!((j.spec.gap, j.spec.margin), (15.0, 10.0));
    // A gap given in the same call wins over the machine's.
    call(&mut s, "set-sheet", None, json!({"thickness": 3, "machine_spacing": true, "gap": 8}));
    let j = jobfile::load(&job).unwrap();
    assert_eq!((j.spec.gap, j.spec.margin), (8.0, 12.0));
    // A machine with no spacing values refuses and says why.
    crate::ct1::set_thread_active(Some(crate::ct1::MachineTech::default()));
    let e = err(&mut s, "set-sheet", json!({"machine_spacing": true}));
    assert!(e.contains("no part gap or margins"), "{e}");
}

#[test]
fn leads_on_thick_plate_are_longer_than_on_thin_sheet() {
    demo_machine();
    let d = dir("mtl_leads");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 1000, "material": "mild steel", "thickness": 1}));
    call(&mut s, "add-shape", None, json!({"shape": "plate-hole", "w": 300, "h": 200, "qty": 1}));
    call(&mut s, "nest", None, json!({}));
    let j = jobfile::load(&job).unwrap();
    let longest = |thk: f64| {
        let spec = SheetSpec { thickness: thk, ..j.spec_at(0) };
        let plan = crate::cnc::plan(&j.parts, &j.sheets[0], &spec);
        plan.contours.iter().map(|c| crate::leads::path_len(&c.lead_path)).fold(0.0, f64::max)
    };
    let (thin, thick, between) = (longest(1.0), longest(15.0), longest(1.65));
    assert!(thin > 0.0 && thick > 3.0 * thin, "plate leads {thick} mm vs sheet leads {thin} mm");
    // No section for 1.65 mm: the machine's own 7 mm tables, between the two.
    assert!(between > thin && between < thick, "{thin} < {between} < {thick}");
}

#[test]
fn automatic_joints_take_the_gap_of_the_plates_table() {
    demo_machine();
    let d = dir("mtl_joints");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"material": "mild steel", "thickness": 15}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 1}));
    call(&mut s, "joints", None, json!({"mode": "auto"}));
    call(&mut s, "leads", None, json!({"mode": "machine"}));
    let t = jobfile::load(&job).unwrap().parts[0].tech.unwrap();
    assert_eq!((t.joint_width, t.lead_in), (0.70, 13.0));
    // Thinner sheet, joints again: that range's gap.
    call(&mut s, "set-sheet", None, json!({"thickness": 3}));
    call(&mut s, "joints", None, json!({"mode": "auto"}));
    assert_eq!(jobfile::load(&job).unwrap().parts[0].tech.unwrap().joint_width, 0.35);
    // Between two ranges the part keeps its gap (the machine's own values, AM rules).
    call(&mut s, "set-sheet", None, json!({"thickness": 1.65}));
    call(&mut s, "joints", None, json!({"mode": "auto"}));
    assert_eq!(jobfile::load(&job).unwrap().parts[0].tech.unwrap().joint_width, 0.35);
}

// ---------------------------------------------------------------------------
// Kerf compensation through the agent operations (KC1–KC18).
// ---------------------------------------------------------------------------

#[test]
fn an_agent_reads_and_sets_the_kerf_compensation() {
    crate::ct1::set_thread_active(None);
    let d = dir("kerf_comp");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "mild steel", "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "plate-hole", "w": 100, "h": 60, "qty": 1}));
    call(&mut s, "nest", None, json!({}));
    // The machine's defaults: control compensation, hole D1, outside D2.
    let r = call(&mut s, "compensation", None, json!({}));
    assert!(r["data"]["status"].as_str().unwrap().contains("control (G41/G42, D1/D2)"), "{r}");
    assert_eq!(r["data"]["job"]["control"], "machine");
    let words: Vec<&str> = r["data"]["contours"].as_array().unwrap().iter().map(|c| c["word"].as_str().unwrap()).collect();
    assert_eq!(words, vec!["G41 D1", "G42 D2"], "{r}");
    // Switch the job to system compensation: offset path, no words.
    let r = call(&mut s, "compensation", None, json!({"control": "off", "system": "on"}));
    assert!(r["message"].as_str().unwrap().starts_with("Compensation set."), "{r}");
    assert!(r["data"]["contours"].as_array().unwrap().iter().all(|c| c["word"].is_null() && c["offset_path"] == true), "{r}");
    let saved = jobfile::load(&job).unwrap();
    assert_eq!(saved.spec.kerf, crate::kerf::KerfChoice { control: Some(false), system: Some(true) });
    let prog = call(&mut s, "program", None, json!({}));
    let text = prog["data"]["program"].as_str().or(prog["message"].as_str()).unwrap_or_default().to_string();
    assert!(!format!("{prog}").contains("G42") && format!("{prog}").contains("OFFSET PATH"), "{text}");
    // Back to the machine's own settings.
    call(&mut s, "compensation", None, json!({"control": "machine", "system": "machine"}));
    assert_eq!(jobfile::load(&job).unwrap().spec.kerf, crate::kerf::KerfChoice::default());
    let e = err(&mut s, "compensation", json!({"system": "maybe"}));
    assert!(e.contains("on, off or machine") || e.contains("maybe"), "{e}");
}

#[test]
fn verify_lists_a_hole_too_small_for_the_kerf() {
    // A plasma-like kerf of 25 mm: the 24 mm hole can't be cut with an offset path.
    crate::ct1::set_thread_active(Some(crate::ct1::MachineTech::from_text("B116 ON\nB117 OFF\nB002 12.5\n")));
    let d = dir("kerf_small_hole");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "mild steel", "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "plate-hole", "w": 100, "h": 60, "qty": 1}));
    call(&mut s, "nest", None, json!({}));
    let r = call(&mut s, "compensation", None, json!({}));
    assert_eq!(r["data"]["not_cut"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(r["data"]["not_cut"][0]["hole"], true);
    assert_eq!(r["data"]["contours"].as_array().unwrap().len(), 1, "only the outside is cut: {r}");
    let v = call(&mut s, "verify", None, json!({}));
    assert!(format!("{v}").contains("no bigger than the 25.00 mm kerf"), "{v}");
    crate::ct1::set_thread_active(None);
}

#[test]
fn a_cut_line_stays_on_the_sheet_and_clear_of_the_parts_by_half_the_kerf() {
    // VP4: a 1.5 mm kerf (cutter radius 0.75): a cut line is cut on its
    // middle, so it must stay 0.75 mm from every part, and on the sheet.
    crate::ct1::set_thread_active(Some(crate::ct1::MachineTech::from_text("B002 0.75\n")));
    let d = dir("cut_line_rule");
    let jp = d.join("cl.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "margin": 10, "gap": 5}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100, "qty": 2}));
    call(&mut s, "place", None, json!({"part": 1, "x": 10, "y": 10}));
    call(&mut s, "place", None, json!({"part": 1, "x": 300, "y": 10}));
    // 0.5 mm from the part's edge at X 110: the kerf would cut into it.
    let e = err(&mut s, "cut-line", json!({"sheet": 1, "points": "110.5,0;110.5,500"}));
    assert!(e.contains("part #1") && e.contains("0.75 mm"), "{e}");
    // Off the sheet (or an X typed for a Y): refused, nothing changes.
    assert!(err(&mut s, "remnant", json!({"mode": "line", "x": 1100})).contains("off the sheet"));
    assert!(err(&mut s, "remnant", json!({"mode": "line", "y": -5})).contains("off the sheet"));
    assert!(err(&mut s, "cut-line", json!({"sheet": 1, "points": "5000,0;5000,500"})).contains("off the sheet"));
    assert_eq!(jobfile::load(&jp).unwrap().cuts(0).len(), 0);
    // The automatic line, edge to edge, still goes on and passes Verify.
    call(&mut s, "remnant", None, json!({"mode": "auto", "sheet": 1}));
    let v = call(&mut s, "verify", None, json!({}));
    assert_eq!(v["data"][0]["correct"], true, "{v}");
    let lx = jobfile::load(&jp).unwrap().cuts(0)[0].pts[0][0];
    // A part moved onto the line later: Verify names the line and the part,
    // and no program is written for the sheet.
    call(&mut s, "move", None, json!({"sheet": 1, "item": 2, "x": lx - 50.0, "y": 10}));
    let v = call(&mut s, "verify", None, json!({}));
    assert!(format!("{v}").contains("remnant line 1") && format!("{v}").contains("#2"), "{v}");
    let e = err(&mut s, "program", json!({"sheet": 1}));
    assert!(e.contains("remnant line 1"), "{e}");
    let out = d.join("out");
    assert!(err(&mut s, "export", json!({"dir": out.to_str().unwrap()})).contains("remnant line 1"));
    // A line left off the sheet (an older job): Verify and export name it.
    call(&mut s, "move", None, json!({"sheet": 1, "item": 2, "x": 300, "y": 10}));
    let mut j = jobfile::load(&jp).unwrap();
    j.cuts_mut(0).push(crate::cutoff::CutLine { pts: vec![[1200.0, 0.0], [1200.0, 500.0]], kind: crate::cutoff::CutKind::Free });
    jobfile::save(&jp, &j).unwrap();
    let v = call(&mut s, "verify", None, json!({}));
    assert!(format!("{v}").contains("cut line 2") && format!("{v}").contains("off the sheet"), "{v}");
    assert!(err(&mut s, "export", json!({"dir": out.to_str().unwrap()})).contains("cut line 2"));
    crate::ct1::set_thread_active(None);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_sheet_cut_three_times_says_so_in_its_program_and_the_export() {
    // SR22: one program per nesting; cut 3 times, its header and the export
    // message say so (a sheet cut once is written as before).
    let d = dir("runs_said");
    let jp = d.join("j2.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 500, "h": 300, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 200, "qty": 6}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    assert_eq!(jobfile::load(&jp).unwrap().runs(0), 3);
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    assert!(text.contains("( RUN 3 TIMES - 3 SHEETS )"), "{text}");
    let out = d.join("out");
    let e = call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    assert!(e["message"].as_str().unwrap().contains("1 program (sheet 1 ×3) written"), "{e}");
    let files: Vec<PathBuf> = e["files"].as_array().unwrap().iter().map(|f| PathBuf::from(f.as_str().unwrap())).collect();
    assert!(std::fs::read_to_string(&files[0]).unwrap().contains("( RUN 3 TIMES - 3 SHEETS )"), "{files:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_part_name_with_brackets_and_accents_keeps_the_program_comment_whole() {
    // EXP9: a control ends a comment at its first ')' and reads plain ASCII.
    let d = dir("comment_names");
    let jp = d.join("j8.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 500, "h": 300}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 50, "qty": 1}));
    call(&mut s, "edit-part", None, json!({"part": 1, "name": "BRACKET (LEFT) Ø20 Müller"}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    assert!(text.contains("( PART 1 : BRACKET [LEFT] O20 Muller"), "{text}");
    assert!(text.is_ascii(), "{text}");
    for l in text.lines().filter(|l| l.contains('(')) {
        assert!(l.matches('(').count() == 1 && l.matches(')').count() == 1 && l.ends_with(')'), "{l}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_post_with_another_extension_leaves_no_old_program_behind() {
    // EXP7: exported as .CNC, then the post writes .NC: the old .CNC goes,
    // a drawing the shop put in the folder stays.
    let d = dir("ext_change");
    let jp = d.join("j1.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 500, "h": 300}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 50, "qty": 1}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let out = d.join("out");
    call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    let folder = out.join("j1");
    assert!(folder.join("J1X1.CNC").is_file());
    std::fs::write(folder.join("J1X1.pdf"), "drawing").unwrap();
    s.ctx.post.extension = ".NC".into();
    call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    assert!(folder.join("J1X1.NC").is_file() && !folder.join("J1X1.CNC").exists());
    assert!(folder.join("J1X1.pdf").is_file(), "not a program: left alone");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn two_jobs_named_alike_never_overwrite_each_others_programs() {
    // EXP8: "Frame 1" and "Frame_1" share a folder and program names: the
    // second is refused before anything is written or removed.
    let d = dir("same_folder");
    let out = d.join("out");
    let mut s = Session::new(Ctx::builtin());
    for (file, name, qty) in [("fa.snjob", "Frame 1", 3), ("fb.snjob", "Frame_1", 1)] {
        call(&mut s, "new", Some(d.join(file).to_str().unwrap()), json!({"w": 500, "h": 300}));
        call(&mut s, "rename", None, json!({"name": name}));
        call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 250, "qty": qty}));
        call(&mut s, "nest", None, json!({"stock": "off", "equal_sheets": false}));
    }
    let folder = out.join("Frame_1");
    call(&mut s, "export", Some(d.join("fa.snjob").to_str().unwrap()), json!({"dir": out.to_str().unwrap()}));
    let first = std::fs::read_to_string(folder.join("FRAME1X1.CNC")).unwrap();
    let e = match s.call("export", Some(d.join("fb.snjob").to_str().unwrap()), &json!({"dir": out.to_str().unwrap()})) {
        Ok(r) => panic!("should be refused, gave {}", r.json),
        Err(e) => e,
    };
    assert!(e.contains("'Frame 1'") && e.contains("rename"), "{e}");
    assert_eq!(std::fs::read_to_string(folder.join("FRAME1X1.CNC")).unwrap(), first);
    assert!(folder.join("FRAME1X2.CNC").is_file() && folder.join("FRAME1X3.CNC").is_file());
    // The same job again is fine; a folder from before the marker is trusted.
    call(&mut s, "export", Some(d.join("fa.snjob").to_str().unwrap()), json!({"dir": out.to_str().unwrap()}));
    std::fs::remove_file(folder.join(JOB_MARKER)).unwrap();
    call(&mut s, "export", Some(d.join("fb.snjob").to_str().unwrap()), json!({"dir": out.to_str().unwrap()}));
    assert!(!folder.join("FRAME1X2.CNC").exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_job_marker_that_cant_be_read_stops_the_export_before_anything_changes() {
    // EXP8: only a folder with no JOB-NAME.txt is taken for one from before
    // the marker. One there that can't be read (here saved as UTF-16 by an
    // editor) stops the export: nothing is written or removed.
    let d = dir("marker_unreadable");
    let out = d.join("out");
    let jp = d.join("fa.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 500, "h": 300}));
    call(&mut s, "rename", None, json!({"name": "Frame 1"}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 250, "qty": 1}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let folder = out.join("Frame_1");
    std::fs::create_dir_all(&folder).unwrap();
    // A sheet 9 an earlier export wrote: a good export takes it out (EXP1).
    std::fs::write(folder.join("FRAME1X9.CNC"), "G0 X0 Y0\n").unwrap();
    let marker: Vec<u8> = [0xFF, 0xFE].into_iter().chain("Frame 1".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
    std::fs::write(folder.join(JOB_MARKER), &marker).unwrap();
    let e = match s.call("export", Some(jp), &json!({"dir": out.to_str().unwrap()})) {
        Ok(r) => panic!("should be refused, gave {}", r.json),
        Err(e) => e,
    };
    assert!(e.contains(JOB_MARKER) && e.contains("couldn't be read") && e.contains("delete"), "{e}");
    assert!(folder.join("FRAME1X9.CNC").is_file() && !folder.join("FRAME1X1.CNC").exists(), "nothing written or removed");
    assert_eq!(std::fs::read(folder.join(JOB_MARKER)).unwrap(), marker);
    // An empty marker names no job: the folder is this job's.
    std::fs::write(folder.join(JOB_MARKER), "").unwrap();
    call(&mut s, "export", Some(jp), json!({"dir": out.to_str().unwrap()}));
    assert!(folder.join("FRAME1X1.CNC").is_file() && !folder.join("FRAME1X9.CNC").exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn another_machines_folder_whose_job_marker_cant_be_read_is_named_not_skipped() {
    // EXP6, EXP8: an export takes this job's earlier programs out of the
    // other machines' folders. One marked for another job is left alone and
    // not named; one whose JOB-NAME.txt can't be read may still hold this
    // job's programs: nothing there is removed, and the export says so.
    use crate::machine::MachineKind;
    use crate::settings::Output;
    let d = dir("other_marker_unreadable");
    let mach = |name: &str, programs: &str| crate::settings::Machine { name: name.into(), output: Output::Iso, kind: MachineKind::Laser, programs_dir: d.join(programs).to_string_lossy().into_owned(), ..Default::default() };
    let cfg = shop_settings(&d.join("Lantek"), "# Demo laser\nB056 6.0\n", vec![mach("Demo laser", "m1"), mach("Demo laser 2", "m2")]);
    let mut s = squares_job(&d, cfg);
    let _m = apply_machine(&mut s);
    let other = d.join("m2").join("squares");
    std::fs::create_dir_all(&other).unwrap();
    let old = other.join("SQUARESX1.CNC");
    std::fs::write(&old, "G0 X0 Y0\n").unwrap();
    // Saved as UTF-16 by an editor: not plain text.
    let marker: Vec<u8> = [0xFF, 0xFE].into_iter().chain("squares".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
    std::fs::write(other.join(JOB_MARKER), &marker).unwrap();
    let e = call(&mut s, "export", None, json!({}));
    let m = e["message"].as_str().unwrap();
    assert!(m.contains("Demo laser 2's folder") && m.contains(JOB_MARKER) && m.contains("can't be read"), "{m}");
    assert!(old.is_file(), "nothing removed: {m}");
    assert_eq!(std::fs::read(other.join(JOB_MARKER)).unwrap(), marker);
    // Marked for another job: none of this job's, left alone and not named.
    std::fs::write(other.join(JOB_MARKER), "Other job\r\n").unwrap();
    let e = call(&mut s, "export", None, json!({}));
    let m = e["message"].as_str().unwrap();
    assert!(!m.contains("Demo laser 2"), "{m}");
    assert!(old.is_file(), "{m}");
    // This job's own marker: its earlier programs there go.
    std::fs::write(other.join(JOB_MARKER), "squares\r\n").unwrap();
    let e = call(&mut s, "export", None, json!({}));
    assert!(!old.exists(), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn another_machine_on_a_post_this_version_lacks_keeps_its_programs() {
    // PO5, EXP6: how that post names its programs isn't known, so an export
    // for another machine removes nothing from its folder and says so.
    use crate::machine::MachineKind;
    let d = dir("other_unknown_post");
    let mach = |name: &str, programs: &str| crate::settings::Machine { name: name.into(), kind: MachineKind::Laser, programs_dir: d.join(programs).to_string_lossy().into_owned(), ..Default::default() };
    let fiber = crate::settings::Machine { unknown_post: "bystar".into(), ..mach("Demo fiber", "m2") };
    let cfg = shop_settings(&d.join("Lantek"), "# Demo laser\n", vec![mach("Demo laser", "m1"), fiber]);
    let mut s = squares_job(&d, cfg);
    let _m = apply_machine(&mut s);
    let other = d.join("m2").join("squares");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join(JOB_MARKER), "squares\r\n").unwrap();
    let old = other.join("SQUARESX1.CNC");
    std::fs::write(&old, "G0 X0 Y0\n").unwrap();
    let e = call(&mut s, "export", None, json!({}));
    let m = e["message"].as_str().unwrap();
    assert!(old.is_file(), "nothing removed: {m}");
    assert!(m.contains("Demo fiber") && m.contains("\"bystar\""), "{m}");
    let _ = std::fs::remove_dir_all(&d);
}

#[cfg(unix)]
#[test]
fn a_programs_folder_that_cant_be_looked_through_is_never_said_to_be_clear() {
    // BL39: a stopped export takes the job's earlier programs out; when it
    // can't list the folder it says some may be left, not that none is.
    use std::os::unix::fs::PermissionsExt;
    let d = dir("unlisted_folder");
    let folder = d.join("DEMO-001");
    std::fs::create_dir_all(&folder).unwrap();
    let post = crate::post::PostConfig::default();
    std::fs::write(folder.join(post.file_name("DEMO-001", 1)), "G0 X0 Y0\n").unwrap();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o300)).unwrap();
    // Run as root, the folder still lists: nothing to show then.
    let listed = std::fs::read_dir(&folder).is_ok();
    let note = remove_programs_note(&folder, "DEMO-001", &post, None);
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    if !listed {
        assert!(note.contains("couldn't be removed") && !note.contains("No program"), "{note}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_corner_loop_never_runs_into_the_next_part_or_off_the_sheet() {
    // VP5: two plates 5 mm apart, the first on the 10 mm margin, loops of
    // 15 mm: each loop is made smaller until it is clear, or left out.
    let d = dir("loop_clear");
    let jp = d.join("lp.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "margin": 10, "gap": 5}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 50, "qty": 2}));
    call(&mut s, "place", None, json!({"part": 1, "x": 10, "y": 10}));
    call(&mut s, "place", None, json!({"part": 1, "x": 115, "y": 10}));
    call(&mut s, "loops", None, json!({"on": true, "size": 15}));
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let num = |l: &str, k: char| l.split_whitespace().find_map(|w| w.strip_prefix(k).and_then(|v| v.parse::<f64>().ok()));
    let lines: Vec<&str> = text.lines().collect();
    let mut loops = 0;
    for (n, _) in lines.iter().enumerate().filter(|(_, l)| l.contains("( LOOP )")) {
        loops += 1;
        for l in &lines[n + 1..n + 4] {
            let (x, y) = (num(l, 'X').unwrap(), num(l, 'Y').unwrap());
            assert!((0.0..=1000.0).contains(&x) && (0.0..=500.0).contains(&y), "loop off the sheet: {l}");
            let on = |x0: f64| x >= x0 - 0.1 && x <= x0 + 100.1 && (9.9..=60.1).contains(&y);
            assert!(!on(10.0) && !on(115.0), "loop on a part: {l}");
        }
    }
    assert!(loops >= 2, "the corners away from the edges and the neighbour keep their loops:\n{text}");
    let v = call(&mut s, "verify", None, json!({}));
    assert_eq!(v["data"][0]["correct"], true, "{v}");
    // A loop that still leaves the sheet (here moved there by hand) is named
    // by Verify and stops the export.
    let j = jobfile::load(&jp).unwrap();
    let mut plans = j.plans();
    let c = plans[0].contours.iter_mut().find(|c| !c.loops.is_empty()).unwrap();
    c.loops[0].1[1] = [-20.0, 30.0];
    let issues = stop_issues(&j.parts, &j.sheets[0], &j.spec_at(0), &plans[0], &[]);
    assert!(issues.iter().any(|i| i.text.contains("loop")), "{:?}", issues.iter().map(|i| &i.text).collect::<Vec<_>>());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_corner_loop_stays_clear_of_the_next_part_with_system_compensation() {
    // VP5: system compensation moves a loop with its corner and the next
    // part's path towards it, so a loop made smaller to clear the drawn
    // part can end up too near. It is left out then (a plain corner): the
    // program is written and Verify finds no loop astray.
    let d = dir("loop_comp");
    let jp = d.join("lc.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "margin": 10, "gap": 5}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 50, "qty": 2}));
    call(&mut s, "place", None, json!({"part": 1, "x": 10, "y": 10}));
    call(&mut s, "place", None, json!({"part": 1, "x": 115, "y": 10}));
    call(&mut s, "loops", None, json!({"on": true, "size": 15}));
    call(&mut s, "compensation", None, json!({"system": "on"}));
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    assert!(text.contains("( LOOP )"), "the loops clear of everything stay:\n{text}");
    let v = call(&mut s, "verify", None, json!({}));
    assert_eq!(v["data"][0]["correct"], true, "{v}");
    let j = jobfile::load(&jp).unwrap();
    let (plans, spec) = (j.plans(), j.spec_at(0));
    assert!(plans[0].contours.iter().all(|c| c.comp.system), "system compensation is on");
    assert_eq!(cnc::loops_astray(&plans[0], spec.w, spec.h, crate::kerf::kerf_mm(&spec) * 0.5), vec![]);
    // A corner whose loop is left out is cut as if it never had one: with
    // the machine's round corners, the offset path there is the same as with
    // loops off for the part, not the sharp corner made for a loop.
    let outline = |plans: Vec<cnc::SheetPlan>| plans.into_iter().next().unwrap().contours.into_iter().find(|c| c.part_no == 1 && !c.inner).unwrap();
    let with_loops = outline(plans);
    call(&mut s, "compensation", None, json!({"system": "off"}));
    let drawn = outline(jobfile::load(&jp).unwrap().plans());
    call(&mut s, "compensation", None, json!({"system": "on"}));
    call(&mut s, "loops", None, json!({"on": false}));
    let bare = outline(jobfile::load(&jp).unwrap().plans());
    assert!(bare.loops.is_empty() && bare.comp.system);
    let near = |c: &cnc::Contour, v: [f64; 2]| -> Vec<[f64; 2]> { c.points.iter().copied().filter(|p| (p[0] - v[0]).hypot(p[1] - v[1]) < 2.0).collect() };
    let mut left_out = 0;
    for (_, lp) in &drawn.loops {
        let v = *lp.last().unwrap();
        if with_loops.loops.iter().any(|(_, l)| { let q = l.last().unwrap(); (q[0] - v[0]).hypot(q[1] - v[1]) < 2.0 }) {
            continue;
        }
        left_out += 1;
        let (a, b) = (near(&with_loops, v), near(&bare, v));
        assert!(!a.is_empty() && a.len() == b.len() && a.iter().zip(&b).all(|(p, q)| (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-9), "corner {v:?}: {a:?} vs loops off {b:?}");
    }
    assert!(left_out > 0, "a loop clear of the drawn parts is left out once the paths are offset");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agent_arranges_parts_by_hand() {
    // HM1–HM10 through the operations: place, slide to the next part, nudge,
    // move and copy a group, turn and mirror it.
    let d = dir("arrange");
    let jp = d.join("a.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "margin": 10, "gap": 6.35}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 40, "qty": 3}));
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 100}));
    call(&mut s, "place", None, json!({"part": 1, "x": 600, "y": 110}));
    call(&mut s, "place", None, json!({"part": 1, "x": 600, "y": 300}));
    let at = |n: usize| {
        let j = jobfile::load(Path::new(jp)).unwrap();
        j.sheets[0][n]
    };
    // Ctrl+arrow: #2 slides left to one part gap from #1.
    let r = call(&mut s, "slide", None, json!({"item": 2, "dir": "left"}));
    assert!(r["message"].as_str().unwrap().contains("meets the next part"), "{r}");
    assert!((at(1).x - 156.35).abs() < 0.01, "{:?}", at(1));
    assert!(err(&mut s, "slide", json!({"item": 2, "dir": "left"})).contains("part gap"));
    // Alt+arrow: by a distance.
    call(&mut s, "slide", None, json!({"items": "2,3", "dir": "up", "by": 6.35}));
    assert!((at(1).y - 116.35).abs() < 0.01 && (at(2).y - 306.35).abs() < 0.01);
    // A group move keeps the layout; refused onto another part.
    call(&mut s, "move", None, json!({"items": "2-3", "dx": 100}));
    assert!((at(1).x - 256.35).abs() < 0.01 && (at(2).x - 700.0).abs() < 0.01);
    assert!(err(&mut s, "move", json!({"items": "2,3", "x": 60, "y": 100})).contains("overlap"));
    // Turn and mirror a group about its centre.
    call(&mut s, "turn", None, json!({"items": "1,2", "angle": -90}));
    assert!(at(0).turns == 3 && at(1).turns == 3);
    assert!(err(&mut s, "turn", json!({"item": 1, "angle": 45, "to": 0})).contains("not both"));
    assert!(err(&mut s, "mirror", json!({"items": "1,2"})).contains("mirrored"));
    call(&mut s, "edit-part", None, json!({"part": 1, "mirror": true}));
    call(&mut s, "mirror", None, json!({"items": "1,2", "axis": "y"}));
    assert!(at(0).mirror && at(1).mirror);
    // Copy a group: three new parts, every part clear of the others.
    let r = call(&mut s, "copy", None, json!({"items": "1-3"}));
    assert!(r["message"].as_str().unwrap().contains("#4–#6"), "{r}");
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert_eq!(j.sheets[0].len(), 6);
    assert_eq!(j.parts[0].qty, 6, "none were left, so each copy adds one to the order");
    for (i, a) in j.sheets[0].iter().enumerate() {
        for b in &j.sheets[0][i + 1..] {
            assert!(!crate::nest::clash_exact(&j.parts, a, b, 6.35 - 1e-6), "{a:?} {b:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agent_repeats_a_pattern_using_the_pieces_left() {
    // HM18–HM20 through `repeat`: copies of a pair take the pieces still to
    // place; a short copy is refused until extras says what to do.
    let d = dir("repeat");
    let jp = d.join("a.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "margin": 10, "gap": 5}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 40, "qty": 7}));
    call(&mut s, "place", None, json!({"part": 1, "x": 10, "y": 10}));
    call(&mut s, "place", None, json!({"part": 1, "x": 10, "y": 55}));
    let job = || jobfile::load(Path::new(jp)).unwrap();
    // Five left: two whole copies of the pair, the order stays at seven.
    let r = call(&mut s, "repeat", None, json!({"items": "1,2"}));
    assert!(r["message"].as_str().unwrap().contains("Placed 2 copies"), "{r}");
    assert!(r["message"].as_str().unwrap().contains("still to place: 1 "), "{r}");
    let j = job();
    assert_eq!((j.sheets[0].len(), j.parts[0].qty), (6, 7));
    for (i, a) in j.sheets[0].iter().enumerate() {
        for b in &j.sheets[0][i + 1..] {
            assert!(!crate::nest::clash_exact(&j.parts, a, b, 5.0 - 1e-6), "{a:?} {b:?}");
        }
    }
    // One left: the next copy is short and is refused, saying what to do.
    let e = err(&mut s, "repeat", json!({"items": "1,2"}));
    assert!(e.contains("needs 2") && e.contains("extras=true") && e.contains("extras=false"), "{e}");
    let e = err(&mut s, "repeat", json!({"items": "1,2", "times": 1}));
    assert!(e.contains("would be short") || e.contains("needs 2"), "{e}");
    assert_eq!(job().sheets[0].len(), 6, "nothing changed");
    // Only those left: one piece, the order stays.
    let r = call(&mut s, "repeat", None, json!({"items": "1,2", "extras": false}));
    assert!(r["message"].as_str().unwrap().contains("(1 piece)"), "{r}");
    assert_eq!((job().sheets[0].len(), job().parts[0].qty), (7, 7));
    // None left: extras add whole copies and grow the order.
    assert!(err(&mut s, "repeat", json!({"items": "1,2", "extras": true})).contains("Nothing"));
    let r = call(&mut s, "repeat", None, json!({"items": "1,2", "times": 1, "extras": true}));
    assert!(r["message"].as_str().unwrap().contains("2 beyond the order"), "{r}");
    assert_eq!((job().sheets[0].len(), job().parts[0].qty), (9, 9));
    // HM10: `copy` counts the same way — with pieces left the order stays.
    call(&mut s, "edit-part", None, json!({"part": 1, "qty": 11}));
    let r = call(&mut s, "copy", None, json!({"item": 1}));
    assert!(r["message"].as_str().unwrap().contains("from the pieces still to place"), "{r}");
    assert_eq!((job().sheets[0].len(), job().parts[0].qty), (10, 11));
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Machining time and speeds (CTM1–CTM16, TT1–TT10) through the agent operations.
// ---------------------------------------------------------------------------

#[test]
fn an_agent_sees_the_table_speeds_and_the_time_split() {
    let mut mt = crate::ct1::MachineTech::from_text("A051 40000\nA058 3000\n");
    let time = crate::cuttime::TimeSettings::from_text("D014 3\nD017 2\nD018 2\nH006 0.7\nP001 0 999999 10000 10000 10000 10000 114000 140000\n");
    mt.speed_files = std::sync::Arc::new(crate::techtable::SpeedFiles { time, table: Some(crate::techtable::Table::from_text(crate::techtable::demo_table())), fields: Default::default(), gas: 1 });
    crate::ct1::set_thread_active(Some(mt));
    let d = dir("speeds");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"material": "stainless", "thickness": 3, "gap": 5, "margin": 5}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 2}));
    call(&mut s, "nest", None, json!({}));
    // The machine's table record for stainless 2.7–3.2 mm with gas 1.
    let r = call(&mut s, "machine-tech", None, json!({}));
    let sp = &r["data"]["speeds"];
    assert!(sp["source"].as_str().unwrap().contains("technology table"), "{r}");
    assert_eq!((sp["cut_mm_min_by_quality"][0].as_f64(), sp["cut_mm_min_by_quality"][2].as_f64()), (Some(1500.0), Some(9500.0)));
    assert_eq!((sp["mark_mm_min"].as_f64(), sp["rapid_mm_min"].as_f64(), sp["gas"].as_u64()), (Some(7500.0), Some(40000.0), Some(1)));
    // The sheet's time by kind adds up to its time; with no quality of their
    // own and no size bands, contours are cut at quality 3 (CQ1): 9500 mm/min.
    let info = call(&mut s, "info", None, json!({}));
    let sh = &info["data"]["sheets"][0];
    let t = &sh["times_s"];
    let sum: f64 = ["cut", "mark", "rapid", "pierce", "head"].iter().map(|k| t[k].as_f64().unwrap()).sum();
    assert!((sum - sh["time_s"].as_f64().unwrap()).abs() < 0.3, "{sh}");
    // Two 600 mm outsides at 9500 mm/min ≈ 7.6 s of cutting; two head-downs of 0.7 s (H006).
    assert!((t["cut"].as_f64().unwrap() - 7.6).abs() < 0.5, "{t}");
    assert!((t["head"].as_f64().unwrap() - 1.4).abs() < 0.05, "{t}");
    crate::ct1::set_thread_active(None);
}

#[test]
fn turning_back_steps_to_the_previous_allowed_turn() {
    // QR3: back from 0° is 270° (a quarter clockwise); with only 0° and 180°
    // allowed, either way goes to 180°.
    let mut p = Part { name: "P".into(), shape: Shape::Rectangle, w: 100.0, h: 40.0, qty: 1, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![] };
    let at = Placed { part: 0, x: 0.0, y: 0.0, w: 100.0, h: 40.0, turns: 0, mirror: false, spin: Default::default() };
    let b = step_turn(&p, at, true).unwrap();
    assert_eq!((b.turns, b.w, b.h), (3, 40.0, 100.0));
    assert_eq!(step_turn(&p, at, false).unwrap().turns, 1);
    p.rots.plain = [true, false, true, false];
    assert_eq!(step_turn(&p, at, true).unwrap().turns, 2);
    p.rotate = false;
    assert!(step_turn(&p, at, true).is_err());
}

#[test]
fn overlapping_parts_are_reported_and_the_export_warns() {
    // QR6: parts cut through each other are named per sheet; touching counts,
    // a part gap of 0 is meant to touch and isn't reported.
    let d = dir("overlap");
    let p = Part { name: "Plate".into(), shape: Shape::Rectangle, w: 100.0, h: 100.0, qty: 3, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![] };
    let at = |x: f64| Placed { part: 0, x, y: 10.0, w: 100.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() };
    let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 10.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
    let parts = vec![p];
    let clear = vec![at(10.0), at(115.0)];
    assert!(overlapping(&parts, &clear, &spec).is_empty());
    let bad = vec![at(10.0), at(115.0), at(150.0)];
    assert_eq!(overlapping(&parts, &bad, &spec), vec![(1, 2)]);
    assert_eq!(overlapping(&parts, &[at(10.0), at(110.0)], &spec), vec![(0, 1)], "touching");
    assert!(overlapping(&parts, &[at(10.0), at(110.0)], &SheetSpec { gap: 0.0, ..spec.clone() }).is_empty());
    let sheets = vec![clear, bad];
    let w = overlap_warning(&parts, &sheets, |_| spec.clone()).unwrap();
    assert!(w.contains("sheet 2: #2 Plate and #3 Plate overlap") && !w.contains("sheet 1"), "{w}");
    let formats = vec![SheetFormat::rect(1000.0, 500.0); 2];
    let plans = plans(&parts, &sheets, &formats, &spec, &[]);
    let ex = export(&d, "DEMO-001", &parts, &sheets, &formats, &plans, &spec, &[], &[], &crate::post::PostConfig::default(), None, 0.0).unwrap();
    assert!(ex.warning.as_deref().is_some_and(|w| w.contains("overlap")), "{:?}", ex.warning);
    assert!(ex.files.len() >= 3, "the programs are still written");
}

#[test]
fn a_nested_part_made_bigger_is_seen_overlapping_its_neighbours() {
    // NST-2: the copies of a resized part take its new size where they stand
    // (same spot, turn and mirror), so the overlap check (QR6) sees them.
    let d = dir("resize_nested");
    let jp = d.join("r.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 2000, "h": 1000, "thickness": 6}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 300, "qty": 12}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let before = jobfile::load(Path::new(jp)).unwrap().sheets;
    call(&mut s, "edit-part", None, json!({"part": 1, "w": 600}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    for (a, b) in before.iter().flatten().zip(j.sheets.iter().flatten()) {
        assert_eq!((a.x, a.y, a.turns, a.mirror), (b.x, b.y, b.turns, b.mirror), "left where it was");
        assert_eq!((b.w, b.h), footprint(&j.parts[0], b.turns), "takes the new size");
    }
    let r = call(&mut s, "program", None, json!({"sheet": 1}));
    assert!(r["message"].as_str().unwrap().contains("overlap"), "{r}");
    // A copy still carrying its old box is checked by its real outline.
    let stale: Vec<Placed> = j.sheets[0].iter().map(|p| Placed { w: 300.0, h: 300.0, ..*p }).filter(|p| p.turns == 0).collect();
    assert!(!overlapping(&j.parts, &stale, &j.spec_at(0)).is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agent_turns_parts_to_any_angle() {
    // HM14 through the operations: turn by any angle or to an angle; the
    // listing, the saved job and the program follow the turned part.
    let d = dir("anyangle");
    let jp = d.join("a.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "margin": 10, "gap": 5}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 40, "qty": 1}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 80, "h": 30, "qty": 1, "rotate": false}));
    call(&mut s, "place", None, json!({"part": 1, "x": 200, "y": 200}));
    call(&mut s, "place", None, json!({"part": 2, "x": 600, "y": 200}));
    let at = |n: usize| jobfile::load(Path::new(jp)).unwrap().sheets[0][n];
    let before = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let r = call(&mut s, "turn", None, json!({"item": 1, "angle": 30}));
    assert!(r["message"].as_str().unwrap().contains("30°"), "{r}");
    let p = at(0);
    assert!((p.angle() - 30.0).abs() < 1e-9, "{p:?}");
    assert!((p.x + p.w / 2.0 - 250.0).abs() < 0.01 && (p.y + p.h / 2.0 - 220.0).abs() < 0.01, "turned about its middle: {p:?}");
    let info = call(&mut s, "info", None, json!({"sheet": 1}));
    assert_eq!(info["data"]["sheets"][0]["placed"][0]["angle"].as_f64(), Some(30.0), "{info}");
    let prog = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    assert!(prog != before && prog.contains("ROT30"), "{prog}");
    // to=: the part sits at the angle asked for, whatever it was at.
    call(&mut s, "turn", None, json!({"item": 1, "to": -15}));
    assert!((at(0).angle() - 345.0).abs() < 1e-9, "{:?}", at(0));
    call(&mut s, "turn", None, json!({"item": 1, "to": 90}));
    let p = at(0);
    assert!(p.turns == 1 && p.spin.is_none() && (p.w - 40.0).abs() < 1e-6, "back on a quarter turn: {p:?}");
    // A part that may not turn 90° takes no other angle, but may turn 180°.
    assert!(err(&mut s, "turn", json!({"item": 2, "angle": 15})).contains("may turn 90°"));
    call(&mut s, "turn", None, json!({"item": 2, "angle": 180}));
    assert_eq!(at(1).turns, 2);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agent_turns_a_part_back_to_its_previous_turn() {
    // QR3 through the operations: rotate back=true is the quick ring's Turn back.
    let d = dir("turnback");
    let job = d.join("turn.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1500, "h": 1000}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 40, "qty": 1}));
    call(&mut s, "nest", None, json!({}));
    let angle = |s: &mut Session| call(s, "info", None, json!({"sheet": 1}))["data"]["sheets"][0]["placed"][0]["angle"].as_f64().unwrap();
    let a0 = angle(&mut s);
    call(&mut s, "rotate", None, json!({"sheet": 1, "item": 1, "back": true}));
    assert_eq!(angle(&mut s), (a0 + 270.0) % 360.0, "a quarter clockwise");
    call(&mut s, "rotate", None, json!({"sheet": 1, "item": 1}));
    assert_eq!(angle(&mut s), a0, "and the next turn brings it back");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agent_imports_dstv_and_essi_drawings() {
    let d = dir("formats");
    let job = d.join("plates.snjob");
    let jp = job.to_str().unwrap();
    // A made-up DSTV plate: 300 × 200, 10 mm S355, 3 off, one round hole.
    let nc1 = "ST\n** demo\n  DEMO-001\n  D-10\n  1\n  P7\n  S355J2\n  3\n  PL10*200\n  B\n    300.00\n    200.00\n     10.00\n     10.00\n     10.00\n\
      0.00\n     15.70\n      0.000\n      0.000\n      0.000\n      0.000\n      0.000\n  \n  \n  \n  \n\
AK\n  v       0.00u      0.00       0.00\n        300.00       0.00       0.00\n        300.00     200.00       0.00\n          0.00     200.00       0.00\n          0.00       0.00       0.00\n\
BO\n  v     150.00s    100.00      22.00       0.00\nKO\n  v     100.00u    150.00       0.00\n        150.00     150.00       0.00\nEN\n";
    std::fs::write(d.join("DEMO-PLATE.nc1"), nc1).unwrap();
    // A made-up ESSI program (0.1 mm units): a 100 × 50 rectangle cut with the oxy torch.
    std::fs::write(d.join("DEMO-RECT.CNC"), "%\n7\n+1000+0\n+0+500\n-1000+0\n+0-500\n8\n0\n").unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1500, "h": 1000, "material": "steel", "thickness": 10}));

    // The DSTV marking block starts as mark.
    let layers = call(&mut s, "drawing-layers", None, json!({"path": d.join("DEMO-PLATE.nc1").to_str().unwrap()}));
    assert_eq!(layers["data"]["default_roles"][crate::formats::dstv::KO], "Mark", "{layers}");

    let paths = format!("{};{}", d.join("DEMO-PLATE.nc1").display(), d.join("DEMO-RECT.CNC").display());
    let r = call(&mut s, "import-drawing", None, json!({"path": paths}));
    let added = r["data"]["added"].as_array().unwrap();
    assert_eq!(added.len(), 2, "{r}");
    // DS8: the quantity comes from the file's header.
    assert_eq!((added[0]["w"].as_f64(), added[0]["h"].as_f64(), added[0]["qty"].as_u64(), added[0]["holes"].as_u64()), (Some(300.0), Some(200.0), Some(3), Some(1)), "{r}");
    // ES2: 0.1 mm per program unit.
    assert_eq!((added[1]["w"].as_f64(), added[1]["h"].as_f64(), added[1]["qty"].as_u64()), (Some(100.0), Some(50.0), Some(1)), "{r}");
    // S355J2 is a mild-steel grade and the plate is 10 mm: nothing to report.
    assert!(!r["data"]["notes"].to_string().contains("the file says"), "{r}");
    let saved = jobfile::load(&job).unwrap();
    assert_eq!(saved.parts.len(), 2);
    assert!(saved.parts[0].custom.as_ref().is_some_and(|c| !c.marks.is_empty()), "the KO marking comes in as marking");

    // A file that is no drawing is refused in plain words.
    std::fs::write(d.join("notes.txt"), "hello").unwrap();
    let e = err(&mut s, "import-drawing", json!({"path": d.join("notes.txt").to_str().unwrap()}));
    assert!(e.contains("not a drawing"), "{e}");
}

#[test]
fn parts_of_one_file_keep_their_own_names() {
    // With name format [Reference]-[Quantity], "DEMO-2" (the second part of DEMO)
    // must not read as reference DEMO, quantity 2: part data comes from the file name.
    let mut cfg = AppSettings::default();
    cfg.name_format = "[Reference]-[Quantity]".into();
    let spec = SheetSpec { w: 2000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
    let square = |x: f64| crate::dxf::Piece { layer: "0".into(), pts: vec![[x, 0.0], [x + 10.0, 0.0], [x + 10.0, 10.0], [x, 10.0]], closed: true };
    let part = |x: f64| crate::formats::ReadPart { drawing: crate::dxf::Drawing { pieces: vec![square(x)], ..Default::default() }, meta: Default::default(), mark_layers: vec![] };
    let inc = crate::formats::incoming("DEMO", vec![part(0.0), part(50.0)]);
    let names: Vec<(String, u32)> = inc
        .iter()
        .map(|i| {
            let (p, _) = part_from_read(&cfg, &spec, &i.file, &i.name, &i.part.drawing, &i.part.meta, &Default::default(), 0).unwrap();
            (p.name, p.qty)
        })
        .collect();
    assert_eq!(names, vec![("DEMO-1".to_string(), 1), ("DEMO-2".to_string(), 1)]);
    // A one-part file still reads its name: BRACKET-40 is BRACKET, 40 off.
    let one = crate::formats::incoming("BRACKET-40", vec![part(0.0)]);
    let (p, _) = part_from_read(&cfg, &spec, &one[0].file, &one[0].name, &one[0].part.drawing, &one[0].part.meta, &Default::default(), 0).unwrap();
    assert_eq!((p.name.as_str(), p.qty), ("BRACKET", 40));
    // Steel grades count as the material of their alias.
    assert_eq!(material_like("S355J2"), Some(0));
    assert_eq!(material_like("Unobtainium"), None);
}

#[test]
fn the_xml_import_names_what_a_drawing_lost_and_refuses_multi_part_files() {
    let d = dir("xmlnotes");
    // A plate whose second object is damaged, and a Lantek file with two different parts.
    std::fs::write(d.join("plate.dxf"), "0\nSECTION\n2\nENTITIES\n0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n50\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\nbad\n21\n5\n0\nENDSEC\n0\nEOF\n").unwrap();
    std::fs::write(d.join("nest.mec"), "0 FILEMECLT 7.00\n3 0 0 0 50 50 40\n3 1 0 0 200 50 30\n999\n").unwrap();
    let xml = d.join("order.xml");
    std::fs::write(
        &xml,
        r#"<?xml version="1.0"?><Import>
  <Product Reference="DEMO-1" Material="Mild steel" Thickness="3" Quantity="2" Fich="plate.dxf"/>
  <Product Reference="DEMO-2" Material="Mild steel" Thickness="3" Quantity="2" Fich="nest.mec"/>
</Import>"#,
    )
    .unwrap();
    let im = imports::xml_import(&AppSettings::default(), None, &xml, 0).unwrap();
    let notes = im.notes.join(" | ");
    assert!(notes.contains("DEMO-1: ignored damaged LINE"), "{notes}");
    assert!(notes.contains("DEMO-2") && notes.contains("holds 2 parts"), "{notes}");
    assert_eq!(im.added, 1);
}

#[test]
fn export_stops_on_a_part_drawn_wrong_or_a_pierce_off_the_sheet() {
    let d = dir("stops");
    let job = d.join("stops.snjob");
    let jp = job.to_str().unwrap();
    let out = d.join("cnc");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 5}));

    // MAC-46, VP2: a plate flush in the sheet's corner with no margin; its
    // machine lead sits on that corner and can only shorten (not move), so it
    // still starts off the sheet.
    call(&mut s, "set-sheet", None, json!({"margin": 0}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100, "qty": 1, "name": "Edge"}));
    call(&mut s, "place", None, json!({"part": 1, "x": 0, "y": 0}));
    call(&mut s, "leads", None, json!({"mode": "machine"}));
    let v = call(&mut s, "verify", None, json!({}));
    assert!(v.to_string().contains("pierces off the sheet"), "{v}");
    let e = err(&mut s, "export", json!({"dir": out.to_str().unwrap()}));
    assert!(e.contains("Export stopped: sheet 1") && e.contains("pierces off the sheet") && e.contains("margin"), "{e}");
    assert!(err(&mut s, "program", json!({"sheet": 1})).contains("pierces off the sheet"));
    // Moved in, the same part exports.
    call(&mut s, "move", None, json!({"sheet": 1, "item": 1, "x": 50, "y": 50}));
    call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));

    // JOB-41, VP1: a plate whose two holes overlap is refused, and so are the
    // job's earlier programs (they'd be run by mistake).
    let sq = "0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n200\n20\n0\n10\n200\n20\n100\n10\n0\n20\n100\n";
    let c = |x: f64| format!("0\nCIRCLE\n8\n0\n10\n{x}\n20\n50\n30\n0\n40\n20\n");
    let dxf = d.join("HOLES.dxf");
    std::fs::write(&dxf, format!("0\nSECTION\n2\nENTITIES\n{sq}{}{}0\nENDSEC\n0\nEOF\n", c(80.0), c(110.0))).unwrap();
    call(&mut s, "import-drawing", None, json!({"path": dxf.to_str().unwrap(), "qty": 1}));
    call(&mut s, "place", None, json!({"part": 2, "x": 300, "y": 50}));
    call(&mut s, "leads", None, json!({"mode": "machine"}));
    let v = call(&mut s, "verify", None, json!({}));
    assert!(v.to_string().contains("holes 1 and 2 overlap"), "{v}");
    let e = err(&mut s, "export", json!({"dir": out.to_str().unwrap()}));
    assert!(e.contains("part 'HOLES': holes 1 and 2 overlap") && e.contains("No program of this job is left"), "{e}");
}

#[test]
fn an_agents_stock_change_waits_for_another_pcs_change_and_both_count() {
    let d = dir("stock_locked");
    let ctx = stock_ctx(&d);
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "S1", "w": 2000, "h": 1000, "thickness": 3, "qty": 1}));
    // The window on another PC is in the middle of a stock change: it has
    // read the stock (1 on the rack) and is about to store 6.
    let (read, go) = std::sync::mpsc::channel();
    let (waiting, agent_waits) = std::sync::mpsc::channel::<()>();
    let other = std::thread::spawn(move || {
        crate::stock::Stock::update(&crate::library::Library::at(&lib, &Who::new("kim", "PROG-2"), &Clock::pc()), |st| {
            read.send(()).unwrap();
            agent_waits.recv_timeout(std::time::Duration::from_secs(60)).expect("the agent waits for the lock");
            st.change_qty("S1", 5)
        })
    });
    go.recv().unwrap();
    crate::shared::hooks::set(move |s| {
        if s == "lock busy" {
            let _ = waiting.send(());
        }
    });
    let r = call(&mut s, "stock", None, json!({"mode": "add", "ref": "S1", "qty": 1}));
    crate::shared::hooks::clear();
    other.join().unwrap().unwrap();
    // The agent's change waited for the other one and counted on top of it.
    assert_eq!(r["message"], "'S1': 7 in stock.", "{r}");
    let l = call(&mut s, "stock", None, json!({"mode": "list"}));
    assert_eq!(l["data"]["sheets"][0]["qty"], 7, "{l}");
}

/// Every file under `dir` with its size, to see that nothing was touched.
fn listing(dir: &Path) -> Vec<(String, u64)> {
    let mut out = vec![];
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for f in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let m = f.metadata().unwrap();
            if m.is_dir() {
                todo.push(f.path());
            } else {
                out.push((f.path().strip_prefix(dir).unwrap().to_string_lossy().into_owned(), m.len()));
            }
        }
    }
    out.sort();
    out
}

/// LB11, LB13: with the Library folder missing, every library and stock
/// operation is refused, naming the folder and what to do instead; the job
/// file is as it was, and no folder is made.
#[test]
fn agents_are_refused_naming_the_folder_while_the_library_cant_be_reached() {
    let d = dir("unreachable");
    let mut ctx = Ctx::builtin();
    ctx.library_dir = d.join("Nesting");
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    let jp = d.join("DEMO-001.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 2, "name": "DEMO-PLATE"}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let job_before = std::fs::read_to_string(&jp).unwrap();
    let said = format!("The Library on {} can't be reached", lib.display());
    for (op, args) in [
        ("library", json!({"mode": "list"})),
        ("library", json!({"mode": "add", "name": "DEMO-PLATE"})),
        ("library", json!({"mode": "save-part", "parts": "1"})),
        ("library", json!({"mode": "save-job"})),
        ("stock", json!({"mode": "list"})),
        ("stock", json!({"mode": "create", "w": 2000, "h": 1000, "thickness": 3})),
        ("stock", json!({"mode": "add", "ref": "S1"})),
        ("stock-book", json!({"mode": "status"})),
        ("stock-book", json!({"mode": "book"})),
    ] {
        let e = err(&mut s, op, args.clone());
        assert!(e.contains(&said), "{op} {args}: {e}");
        assert!(e.contains("try again once it can be reached"), "{op} {args} doesn't say what to do: {e}");
        assert!(!lib.exists(), "{op} {args} made the Library folder");
    }
    assert_eq!(std::fs::read_to_string(&jp).unwrap(), job_before, "a refused operation changed the job file");
    // Do All still nests on the job's sheet, and says the stock wasn't used.
    let r = call(&mut s, "nest", None, json!({}));
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("The sheet stock wasn't used") && m.contains(&said), "{m}");
    assert!(!lib.exists(), "nesting made the Library folder");
    // The two-PC check on a test folder whose share is down: said so, and
    // nothing is made in its place.
    let gone = d.join("Share").join("check");
    let e = err(&mut s, "library-check", json!({"folder": gone.to_str().unwrap(), "rounds": 1}));
    assert!(e.contains(&gone.display().to_string()) && e.contains("can't be reached"), "{e}");
    assert!(!d.join("Share").exists(), "the check made the folders of a share that's down");
}

/// JX16 for agents: saving a job into the Library under a name another job
/// holds (in another folder, in other capitals) is refused, naming that
/// job's folder and saying what to do instead, and nothing is stored.
/// Renamed, it saves.
#[test]
fn an_agent_saving_into_the_library_under_a_name_another_job_holds_is_refused() {
    let d = dir("unique_job_names");
    let mut s = Session::new(stock_ctx(&d));
    // A programmer saved DEMO-001 frames in folder Acme.
    let spec = SheetSpec { w: 3000.0, h: 1500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
    let mut theirs = JobFile::new_job("DEMO-001 frames", spec);
    theirs.week = "Acme".into();
    crate::library::Library::open(&s.ctx.library_dir, &Who::new("sam", "PROG-1"), &Clock::pc()).unwrap().save_job(&theirs, crate::library::SaveTo::New).unwrap();
    let job = d.join("frames.snjob");
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 3000, "h": 1500, "material": "steel", "thickness": 3}));
    call(&mut s, "rename", None, json!({"name": "demo-001 FRAMES", "week": "W12"}));
    let e = err(&mut s, "library", json!({"mode": "save-job"}));
    assert!(e.contains("'DEMO-001 frames'") && e.contains("folder Acme") && e.contains("Nothing was saved") && e.contains("rename"), "{e}");
    let names = |s: &mut Session| call(s, "library", None, json!({"mode": "list"}))["data"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(names(&mut s), ["DEMO-001 frames"]);
    call(&mut s, "rename", None, json!({"name": "DEMO-002 frames"}));
    call(&mut s, "library", None, json!({"mode": "save-job"}));
    assert_eq!(names(&mut s), ["DEMO-001 frames", "DEMO-002 frames"]);
    // A Library saved before names were unique: jobs 1 and 3 share a name.
    // The list marks each with the other's number, as the window does
    // (JX17); the others carry no mark.
    let lib = crate::library::Library::open(&s.ctx.library_dir, &Who::new("sam", "PROG-1"), &Clock::pc()).unwrap();
    let mut twin = theirs.clone();
    twin.name = "demo-001 FRAMES".into();
    std::fs::write(lib.path(crate::library::Kind::Job, 3), serde_json::to_string(&twin).unwrap()).unwrap();
    lib.rebuild_index().unwrap();
    let list = call(&mut s, "library", None, json!({"mode": "list"}))["data"].clone();
    let marks: Vec<(u64, Value)> = list.as_array().unwrap().iter().map(|e| (e["id"].as_u64().unwrap(), e["same_name_as"].clone())).collect();
    assert_eq!(marks, [(1, json!([3])), (2, Value::Null), (3, json!([1]))]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_library_check_refuses_a_real_library() {
    let d = dir("check_refuses");
    let mut s = Session::new(Ctx::builtin());
    // A Library with a real job in it.
    let real = d.join("Library");
    let spec = SheetSpec { w: 2000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
    crate::library::create(&real).unwrap();
    crate::library::Library::open(&real, &Who::new("sam", "PROG-1"), &Clock::pc()).unwrap().save_job(&JobFile::new_job("Frames", spec), crate::library::SaveTo::New).unwrap();
    let before = listing(&real);
    let e = err(&mut s, "library-check", json!({"folder": real.to_str().unwrap(), "rounds": 2}));
    assert!(e.contains("real Library") && e.contains("empty"), "{e}");
    assert_eq!(listing(&real), before, "the check touched a real Library");
    // A folder with other files in it is refused the same way.
    let other = d.join("Drawings");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("bracket.dxf"), "0\nEOF\n").unwrap();
    let e = err(&mut s, "library-check", json!({"folder": other.to_str().unwrap(), "rounds": 2}));
    assert!(e.contains("real Library"), "{e}");
    assert_eq!(listing(&other).len(), 1);
    // So is this PC's own Library, even while it's still empty.
    let own = s.ctx.library_dir.clone();
    let _ = std::fs::remove_dir_all(&own);
    std::fs::create_dir_all(&own).unwrap();
    let e = err(&mut s, "library-check", json!({"folder": own.to_str().unwrap(), "rounds": 2}));
    assert!(e.contains("this PC's Library"), "{e}");
    assert!(listing(&own).is_empty());
    let _ = std::fs::remove_dir_all(&own);
}

#[test]
fn the_library_check_passes_on_a_test_folder_and_fails_on_a_half_written_record() {
    let d = dir("check_runs");
    let mut s = Session::new(Ctx::builtin());
    let folder = d.join("check");
    let r = call(&mut s, "library-check", None, json!({"folder": folder.to_str().unwrap(), "rounds": 6, "pc": "PROG-1"}));
    let report = r["message"].as_str().unwrap();
    assert!(report.contains("PASS") && report.contains("PROG-1") && report.contains("Checked: 6 job(s), 6 library part(s)"), "{report}");
    // Run again on the folder it made: it checks the first run's records too.
    let r = call(&mut s, "library-check", None, json!({"folder": folder.to_str().unwrap(), "rounds": 3, "pc": "PROG-2"}));
    let report = r["message"].as_str().unwrap();
    // Each run's own folder and one folder a round (the spare ones are deleted again).
    assert!(report.contains("PASS") && report.contains("Checked: 9 job(s), 9 library part(s), 2 stock sheet(s) and 11 job folder(s) from 2 run(s) (PROG-1, PROG-2)"), "{report}");
    // Round 1: its own folder, then each round a folder made, renamed and a job
    // moved in, a spare made and deleted; every second round a folder nested.
    assert!(report.contains("3 stock change(s), 17 job folder change(s)"), "{report}");
    // Holds (CU12): taken on each round's job, renewed, and all let go.
    assert!(report.contains("3 hold(s) taken"), "{report}");
    assert_eq!(std::fs::read_dir(folder.join(crate::engine::inuse::FOLDER)).map_or(0, |d| d.count()), 0, "a finished run left a hold");
    // A job record cut off halfway through, as a dropped connection would leave it.
    let lib = crate::library::Library::open(&folder, &Who::new("sam", "PROG-1"), &Clock::pc()).unwrap();
    let rec = lib.path(crate::library::Kind::Job, 2);
    let text = std::fs::read_to_string(&rec).unwrap();
    std::fs::write(&rec, &text[..text.len() / 2]).unwrap();
    // Folder changes lost, as a PC writing the folders without the lock
    // would lose them: a rename undone and a job's place dropped.
    let file = folder.join(crate::folders::file_name(crate::library::Kind::Job));
    let mut t = crate::folders::load(&lib, crate::library::Kind::Job).unwrap();
    let renamed = t.folders.iter().position(|f| f.name.ends_with(" round 1 renamed")).unwrap();
    t.folders[renamed].name = "DEMO-CHECK round 1".into();
    t.placed.remove(&3);
    std::fs::write(&file, serde_json::to_string(&t).unwrap()).unwrap();
    // A library part's place in the part folders lost the same way.
    let parts = folder.join(crate::folders::file_name(crate::library::Kind::Product));
    let mut t = crate::folders::load(&lib, crate::library::Kind::Product).unwrap();
    t.placed.remove(&2);
    std::fs::write(&parts, serde_json::to_string(&t).unwrap()).unwrap();
    // A hold PROG-1's finished run never let go of.
    let left = crate::engine::inuse::Hold { format: crate::engine::inuse::FORMAT.into(), job: 4, name: "DEMO-CHECK left".into(), by: Who::new(&crate::shared::user_name(), "PROG-1"), since: 0, renewed: 0, beat: 1, taken_from: vec![] };
    std::fs::write(crate::engine::inuse::path(&folder, 4), serde_json::to_string(&left).unwrap()).unwrap();
    let e = err(&mut s, "library-check", json!({"folder": folder.to_str().unwrap(), "rounds": 1, "pc": "PROG-1"}));
    assert!(e.contains("FAIL") && e.contains("Job record 2") && e.contains("half-written"), "{e}");
    assert!(e.contains("is 'DEMO-CHECK round 1' in") && e.contains("a folder change was lost"), "{e}");
    assert!(e.contains("(record 3) is in the top of the Library where PROG-1 left it in 'DEMO-CHECK PROG-1"), "{e}");
    assert!(e.contains("(record 2) is in the top of the Library where PROG-1's save filed it in 'DEMO-CHECK': its place in the part folders was lost"), "{e}");
    assert!(e.contains("A hold on 'DEMO-CHECK left' (Holds/4.json) was left by") && e.contains("whose run has finished"), "{e}");
}

/// A test folder the Library check made itself (one round, so it holds the
/// check's own records, list, stock and log).
fn check_folder(s: &mut Session, d: &Path, name: &str) -> PathBuf {
    let f = d.join(name);
    call(s, "library-check", None, json!({"folder": f.to_str().unwrap(), "rounds": 1}));
    f
}

#[test]
fn the_library_check_refuses_a_folder_it_cant_read_or_recognise() {
    let d = dir("check_unsure");
    let mut s = Session::new(Ctx::builtin());
    let spec = SheetSpec { w: 2000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
    let refused = |s: &mut Session, f: &Path, why: &str| {
        let before = listing(f);
        let e = err(s, "library-check", json!({"folder": f.to_str().unwrap(), "rounds": 1}));
        assert!(e.contains(why), "{e}");
        assert_eq!(listing(f), before, "the check touched a folder it refused");
    };
    // A real job was saved into a folder the check made, and the list was
    // lost since: the record itself gives it away.
    let f = check_folder(&mut s, &d, "lost list");
    crate::library::Library::open(&f, &Who::new("sam", "PROG-1"), &Clock::pc()).unwrap().save_job(&JobFile::new_job("Frames", spec.clone()), crate::library::SaveTo::New).unwrap();
    std::fs::remove_file(f.join(crate::library::INDEX)).unwrap();
    refused(&mut s, &f, "'Frames'");
    // A real job's record is there but missing from the list.
    let f = check_folder(&mut s, &d, "unlisted");
    let lib = crate::library::Library::open(&f, &Who::new("sam", "PROG-1"), &Clock::pc()).unwrap();
    let list = std::fs::read(f.join(crate::library::INDEX)).unwrap();
    lib.save_job(&JobFile::new_job("Frames", spec.clone()), crate::library::SaveTo::New).unwrap();
    std::fs::write(f.join(crate::library::INDEX), list).unwrap();
    refused(&mut s, &f, "'Frames'");
    // The list can't be read.
    let f = check_folder(&mut s, &d, "damaged list");
    std::fs::write(f.join(crate::library::INDEX), "{ half a list").unwrap();
    refused(&mut s, &f, "can't be read");
    // The stock can't be read.
    let f = check_folder(&mut s, &d, "damaged stock");
    std::fs::write(crate::stock::Stock::file(&f), "{ half a stock").unwrap();
    refused(&mut s, &f, "can't be read");
    // A record no run of the check saved, and that can't be read.
    let f = check_folder(&mut s, &d, "unknown record");
    std::fs::write(f.join("Jobs").join("0").join("99.snjob"), "{ \"name\": \"Fra").unwrap();
    refused(&mut s, &f, "record 99");
    // Something else the check doesn't make.
    let f = check_folder(&mut s, &d, "other files");
    std::fs::create_dir_all(f.join("Drawings")).unwrap();
    refused(&mut s, &f, "'Drawings'");
    // A job folder the check didn't make, or folders that can't be read.
    let f = check_folder(&mut s, &d, "real folder");
    let lib = crate::library::Library::open(&f, &Who::new("sam", "PROG-1"), &Clock::pc()).unwrap();
    crate::folders::change(&lib, crate::library::Kind::Job, |t, _| t.make(crate::folders::TOP, "Acme")).unwrap();
    refused(&mut s, &f, "the job folder 'Acme'");
    let f = check_folder(&mut s, &d, "damaged folders");
    std::fs::write(f.join(crate::folders::file_name(crate::library::Kind::Job)), "{ half a tree").unwrap();
    refused(&mut s, &f, "folder tree");
    // The same for the part folders (JX18).
    let f = check_folder(&mut s, &d, "real part folder");
    let lib = crate::library::Library::open(&f, &Who::new("sam", "PROG-1"), &Clock::pc()).unwrap();
    crate::folders::change(&lib, crate::library::Kind::Product, |t, _| t.make(crate::folders::TOP, "Acme")).unwrap();
    refused(&mut s, &f, "the part folder 'Acme'");
    let f = check_folder(&mut s, &d, "damaged part folders");
    std::fs::write(f.join(crate::folders::file_name(crate::library::Kind::Product)), "{ half a tree").unwrap();
    refused(&mut s, &f, "part-folders.json");
}

/// The 200 × 100 mm outline of the contour-state tests' made-up plates.
const DEMO_SQUARE: &str = "0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n200\n20\n0\n10\n200\n20\n100\n10\n0\n20\n100\n";

/// A made-up plate for the contour-state tests: a 200 × 100 mm outline, a
/// 30 mm hole and two equal 10 mm holes, a straight line across the plate from
/// edge to edge, and a short stray line on it.
fn contour_plate(d: &Path) -> PathBuf {
    let sq = DEMO_SQUARE.to_string();
    let circle = |x: f64, y: f64, r: f64| format!("0\nCIRCLE\n8\n0\n10\n{x}\n20\n{y}\n30\n0\n40\n{r}\n");
    let line = |a: [f64; 2], b: [f64; 2]| format!("0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a[0], a[1], b[0], b[1]);
    let body = [sq, circle(40.0, 50.0, 15.0), circle(150.0, 25.0, 5.0), circle(150.0, 75.0, 5.0), line([100.0, 0.0], [100.0, 100.0]), line([20.0, 85.0], [70.0, 85.0])].concat();
    let p = d.join("DEMO-PLATE.dxf");
    std::fs::write(&p, format!("0\nSECTION\n2\nENTITIES\n{body}0\nENDSEC\n0\nEOF\n")).unwrap();
    p
}

/// A part's cut contours as part-info lists them: the closed contours set to
/// Cut, the only ones with a cut quality. A mark line, a No cut or a Bend line
/// is a contour too (CS1), so tests about qualities read these, not all.
fn cut_contours(pi: &Value) -> Vec<Value> {
    pi["data"]["contours"].as_array().unwrap_or_else(|| panic!("{pi}")).iter().filter(|c| c["state"] == "cut" && c["closed"] == true).cloned().collect()
}

/// A part's contours as part-info lists them: (number, kind, state, length mm).
fn contour_rows(s: &mut Session, part: usize) -> Vec<(u64, String, String, f64)> {
    let pi = call(s, "part-info", None, json!({"part": part}));
    pi["data"]["contours"]
        .as_array()
        .unwrap_or_else(|| panic!("{pi}"))
        .iter()
        .map(|c| (c["contour"].as_u64().unwrap(), c["kind"].as_str().unwrap().to_string(), c["state"].as_str().unwrap_or_else(|| panic!("no state: {c}")).to_string(), c["length_mm"].as_f64().unwrap()))
        .collect()
}

#[test]
fn open_lines_come_in_as_bend_lines_or_no_cut_and_are_never_cut() {
    let d = dir("contour_states");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": contour_plate(&d).to_str().unwrap(), "qty": 1}));

    // CS2: closed contours start as Cut; the straight line from edge to edge is
    // a Bend line, the stray line No cut. Holes first, the outline, then open lines.
    let rows = contour_rows(&mut s, 1);
    let kinds: Vec<(&str, &str)> = rows.iter().map(|r| (r.1.as_str(), r.2.as_str())).collect();
    assert_eq!(kinds, [("hole", "cut"), ("hole", "cut"), ("hole", "cut"), ("outside", "cut"), ("open", "bend-line"), ("open", "no-cut")], "{rows:?}");
    assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6]);
    assert!((rows[4].3 - 100.0).abs() < 0.1 && (rows[5].3 - 50.0).abs() < 0.1, "{rows:?}");

    // CS3: neither is cut, pierced, timed or checked: four pierces (outline and
    // three holes), 600 mm of outline plus the holes, and Verify Part is clean.
    let pi = call(&mut s, "part-info", None, json!({"part": 1}));
    assert_eq!(pi["data"]["machining"]["pierces"], 4, "{pi}");
    let cut = pi["data"]["cut_len_mm"].as_f64().unwrap();
    assert!((750.0..758.0).contains(&cut), "cut {cut} mm");
    assert_eq!(pi["data"]["machining"]["times_s"]["mark"], 0.0, "{pi}");
    assert_eq!(pi["data"]["verify_part"], json!([]), "{pi}");
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    let code = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    assert!(!code.contains("MARK ON"), "{code}");
    assert_eq!(code.matches("M07").count(), 4, "{code}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn contour_tech_marks_a_bend_line_leaves_out_a_hole_and_sets_every_equal_hole() {
    let d = dir("contour_tech");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": contour_plate(&d).to_str().unwrap(), "qty": 1}));
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    let states = |s: &mut Session| contour_rows(s, 1).into_iter().map(|r| r.2).collect::<Vec<_>>();
    let program = |s: &mut Session| call(s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();

    // CS4: the Bend line (contour 5) made a Mark is marked before the part is
    // cut, along x = 100 of the part (150 on the sheet).
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "5", "state": "mark"}));
    assert_eq!(states(&mut s), ["cut", "cut", "cut", "cut", "mark", "no-cut"]);
    let code = program(&mut s);
    assert_eq!(code.matches("MARK ON").count(), 1, "{code}");
    let mark = &code[code.find("MARK ON").unwrap()..code.find("MARK OFF").unwrap()];
    assert!(mark.contains("X150.00"), "{mark}");
    let pi = call(&mut s, "part-info", None, json!({"part": 1}));
    assert!(pi["data"]["machining"]["times_s"]["mark"].as_f64().unwrap() > 0.0, "{pi}");

    // The 30 mm hole left out is gone from the part and the program; it keeps
    // its number, so it can be set back.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": 1, "state": "leave-out"}));
    assert_eq!(states(&mut s), ["leave-out", "cut", "cut", "cut", "mark", "no-cut"]);
    assert_eq!(program(&mut s).matches("M07").count(), 3);
    let pi = call(&mut s, "part-info", None, json!({"part": 1}));
    // The plate less two 10 mm holes, each 24 straight pieces (DX2).
    let small = 12.0 * 25.0 * (std::f64::consts::PI / 12.0).sin();
    assert!((pi["data"]["area_mm2"].as_f64().unwrap() - (20000.0 - 2.0 * small)).abs() < 0.5, "{pi}");
    // Elements name their contour by the same numbers (the holes are 2 and 3 now).
    let on: std::collections::BTreeSet<u64> = pi["data"]["elements"].as_array().unwrap().iter().map(|e| e["contour"].as_u64().unwrap()).collect();
    assert_eq!(on, [2, 3, 4].into());

    // CS5: same=true marks every hole equal to hole 2; only the outline is cut.
    let r = call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "2", "state": "mark", "same": true}));
    assert!(r["message"].as_str().unwrap().contains("2, 3"), "{r}");
    assert_eq!(states(&mut s), ["leave-out", "mark", "mark", "cut", "mark", "no-cut"]);
    let code = program(&mut s);
    assert_eq!((code.matches("M07").count(), code.matches("MARK ON").count()), (1, 3), "{code}");
    // ... and back to Cut.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "1-3", "state": "cut"}));
    assert_eq!(states(&mut s), ["cut", "cut", "cut", "cut", "mark", "no-cut"]);
    assert_eq!(program(&mut s).matches("M07").count(), 4);

    // The outline is always cut, and an open line from edge to edge would
    // split the part if cut (CS9): refused, saying why, and nothing changes.
    let e = err(&mut s, "contour-tech", json!({"part": 1, "contours": "4", "state": "mark"}));
    assert!(e.contains("outline") && e.contains("no part"), "{e}");
    let e = err(&mut s, "contour-tech", json!({"part": 1, "contours": "5", "state": "cut"}));
    assert!(e.contains("open line") && e.contains("split"), "{e}");
    let e = err(&mut s, "contour-tech", json!({"part": 1, "contours": "7", "state": "mark"}));
    assert!(e.contains("6 contours") && e.contains("part-info"), "{e}");
    assert_eq!(states(&mut s), ["cut", "cut", "cut", "cut", "mark", "no-cut"]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_quality_an_lc5_etches_at_is_set_with_mark_not_given_to_a_cut() {
    // CQ10. On a machine whose post fixes no marking quality, 9 is a cut
    // quality like the others.
    let d = dir("marking_quality");
    let job = d.join("plate.snjob");
    let plate = contour_plate(&d);
    let verify = |s: &mut Session, job: Option<&str>| call(s, "part-info", job, json!({"part": 1}))["data"]["verify_part"].clone();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": plate.to_str().unwrap(), "qty": 1}));
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "2", "quality": 9}));
    assert_eq!(verify(&mut s, None), json!([]));

    // The same job on an LC5, which makes every mark at quality 9 (BL22):
    // Verify Part names the contour cut through at it.
    let mut ctx = Ctx::builtin();
    ctx.cfg.machines = vec![crate::settings::Machine { name: "Demo LC5".into(), output: crate::settings::Output::BlmSiemens, ..Default::default() }];
    ctx.cfg.active_machine = 0;
    let mut s = Session::new(ctx);
    let v = verify(&mut s, Some(job.to_str().unwrap()));
    let line = v[0].as_str().unwrap_or_else(|| panic!("{v}"));
    assert!(line.starts_with("contour 2 cut at Quality 9") && line.contains("set it to Mark to etch it, or give it another cut quality"), "{line}");
    // Giving a contour that quality is refused, with what to do instead.
    for args in [json!({"part": 1, "contours": "3", "quality": 9}), json!({"part": 1, "contours": "3", "state": "cut", "quality": "9"})] {
        let e = err(&mut s, "contour-tech", args);
        assert!(e.contains("Quality 9 is the quality this machine etches at") && e.contains("state=mark"), "{e}");
    }
    let e = err(&mut s, "import-drawing", json!({"path": plate.to_str().unwrap(), "contours": "2=quality 9"}));
    assert!(e.contains("etches at") && e.contains("contours=\"2=mark\""), "{e}");
    // The other qualities are taken as before, and Mark etches the contour.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "3", "quality": 8}));
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "2", "state": "mark"}));
    assert_eq!(verify(&mut s, None), json!([]));
    assert_eq!(contour_rows(&mut s, 1)[1].2, "mark");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_open_line_inside_a_part_set_to_cut_is_cut_through_and_kept_when_the_program_is_opened() {
    let d = dir("open_cut");
    let job = d.join("plate.snjob");
    let mut ctx = Ctx::builtin();
    ctx.blm.on = true;
    let mut s = Session::new(ctx);
    let iso = |s: &mut Session| {
        s.ctx.blm.on = false;
        let code = call(s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
        s.ctx.blm.on = true;
        code
    };
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": contour_plate(&d).to_str().unwrap(), "qty": 1}));
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));

    // CS9: the 50 mm line (contour 6) lies inside the plate, so it can be cut;
    // it takes the outline's quality.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "6", "state": "cut"}));
    let rows = contour_rows(&mut s, 1);
    assert_eq!((rows[5].1.as_str(), rows[5].2.as_str()), ("open", "cut"), "{rows:?}");
    let pi = call(&mut s, "part-info", None, json!({"part": 1}));
    let c6 = &pi["data"]["contours"][5];
    assert_eq!(c6["quality"], pi["data"]["contours"][3]["quality"], "{pi}");

    // CO32: pierced at one end and cut to the other, after the marks and
    // before the holes and the outline; five pierces now.
    let code = iso(&mut s);
    assert_eq!(code.matches("M07").count(), 5, "{code}");
    let open = code.find("PIERCE OPEN LINE").unwrap_or_else(|| panic!("{code}"));
    let run = &code[open..open + code[open..].find("M08").unwrap()];
    assert!(run.contains("X70.00 Y135.00") || run.contains("X120.00 Y135.00"), "{run}");
    assert_eq!(code[..open].matches("M07").count(), 1, "the line is the part's first cut: {code}");

    // BL85: the LC5 cuts it the same way — its own NEXT_L, PROFILE, then its
    // one move as LASTLINE, with no lead and no compensation.
    let lc5 = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let sub = lc5.split("INITPART").nth(1).unwrap();
    let lines: Vec<&str> = sub.lines().map(str::trim).collect();
    let at = lines.iter().position(|l| l.starts_with("NEXT_L(")).unwrap();
    assert_eq!((lines[at + 1], lines[at + 2].starts_with("LASTLINE(0,0,0,1,")), ("PROFILE", true), "{sub}");

    // Opened again from its LC5 set, the part still cuts the line, first.
    let e = call(&mut s, "export", None, json!({"dir": d.join("cnc").to_str().unwrap()}));
    let zip = e["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).find(|f| f.ends_with(".zip")).unwrap().to_string();
    let back = d.join("back.snjob");
    call(&mut s, "import-program", Some(back.to_str().unwrap()), json!({"path": zip}));
    let rows = contour_rows(&mut s, 1);
    assert_eq!(rows.iter().filter(|r| r.1 == "open" && r.2 == "cut").count(), 1, "{rows:?}");
    let again = iso(&mut s);
    assert_eq!(again.matches("M07").count(), 5, "{again}");
    assert_eq!(again[..again.find("PIERCE OPEN LINE").unwrap()].matches("M07").count(), 1, "{again}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn contour_states_are_kept_in_jobs_and_products_and_old_jobs_open_as_before() {
    let d = dir("contour_keep");
    let job = d.join("plate.snjob");
    let jp = job.to_str().unwrap();
    let ctx = || {
        let mut c = Ctx::builtin();
        c.cfg.library_dir = d.join("library").to_string_lossy().into_owned();
        c.library_dir = d.join("library");
        crate::library::create(&c.library_dir).unwrap();
        c
    };
    let mut s = Session::new(ctx());
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": contour_plate(&d).to_str().unwrap(), "qty": 1, "name": "DEMO-001"}));
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "5", "state": "mark"}));
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "2", "state": "no-cut"}));
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "1", "state": "leave-out"}));
    let set = ["leave-out", "no-cut", "cut", "cut", "mark", "no-cut"];
    let states = |s: &mut Session, part: usize| contour_rows(s, part).into_iter().map(|r| r.2).collect::<Vec<_>>();

    // The job reopened from its file keeps every state.
    let mut s = Session::new(ctx());
    call(&mut s, "info", Some(jp), json!({}));
    assert_eq!(states(&mut s, 1), set);
    // So does a product saved to the library and added to a job again.
    call(&mut s, "library", None, json!({"mode": "save-part", "parts": "1"}));
    call(&mut s, "library", None, json!({"mode": "add", "name": "DEMO-001", "qty": 2}));
    assert_eq!(states(&mut s, 2), set);
    call(&mut s, "place", None, json!({"part": 2, "x": 50, "y": 50}));
    let code = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    assert_eq!((code.matches("M07").count(), code.matches("MARK ON").count()), (2, 1), "{code}");

    // A job saved before contour states (no contour list) opens as it was: its
    // holes and outline Cut, its marking lines Mark, the same program.
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    for p in v["parts"].as_array_mut().unwrap() {
        p["custom"].as_object_mut().unwrap().remove("contours");
    }
    std::fs::write(&job, serde_json::to_string(&v).unwrap()).unwrap();
    let mut s = Session::new(ctx());
    call(&mut s, "info", Some(jp), json!({}));
    assert_eq!(states(&mut s, 2), ["cut", "cut", "mark"], "the cut hole, the outline and the mark");
    assert_eq!(call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap(), code);
    // ... and its contours can be set from there.
    call(&mut s, "contour-tech", None, json!({"part": 2, "contours": "1", "state": "mark"}));
    assert_eq!(states(&mut s, 2), ["mark", "cut", "mark"]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn open_lines_start_by_layer_line_type_and_shape() {
    let d = dir("contour_start");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    let sq = DEMO_SQUARE.to_string();
    let line = |layer: &str, ltype: &str, a: [f64; 2], b: [f64; 2]| format!("0\nLINE\n8\n{layer}\n{ltype}10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a[0], a[1], b[0], b[1]);
    // From the left edge and back to it, but not straight.
    let crooked = "0\nLWPOLYLINE\n8\n0\n90\n3\n70\n0\n10\n0\n20\n50\n10\n50\n20\n70\n10\n0\n20\n90\n".to_string();
    let body = [
        sq,
        crooked,
        line("BEND-UP", "", [20.0, 20.0], [60.0, 20.0]),
        line("0", "6\nDASHED\n", [20.0, 40.0], [50.0, 40.0]),
        // A 40 mm square hole drawn dashed, line by line.
        line("0", "6\nDASHED\n", [120.0, 20.0], [160.0, 20.0]),
        line("0", "6\nDASHED\n", [160.0, 20.0], [160.0, 60.0]),
        line("0", "6\nDASHED\n", [160.0, 60.0], [120.0, 60.0]),
        line("0", "6\nDASHED\n", [120.0, 60.0], [120.0, 20.0]),
        line("MARK", "", [20.0, 60.0], [40.0, 60.0]),
        line("0", "", [300.0, 0.0], [400.0, 0.0]),
    ]
    .concat();
    let dxf = d.join("DEMO-LINES.dxf");
    std::fs::write(&dxf, format!("0\nSECTION\n2\nENTITIES\n{body}0\nENDSEC\n0\nEOF\n")).unwrap();
    let by_length = |s: &mut Session, part: usize| -> std::collections::BTreeMap<i64, String> { contour_rows(s, part).into_iter().map(|r| (r.3.round() as i64, r.2)).collect() };

    // CS2: layer roles first — the dashed line's row starts as left out (DX3),
    // the marking layer's line is a Mark; then a bend layer's line is a Bend
    // line, a line that isn't straight is No cut, and one off the part is left out.
    let r = call(&mut s, "import-drawing", None, json!({"path": dxf.to_str().unwrap(), "layers": "MARK=mark"}));
    let notes = r["data"]["notes"].to_string();
    assert!(notes.contains("1 open piece(s) off the part left out") && notes.contains("2 open line(s) kept"), "{notes}");
    let want: std::collections::BTreeMap<i64, String> = [(600, "cut"), (108, "no-cut"), (40, "bend-line"), (20, "mark")].into_iter().map(|(l, st)| (l, st.to_string())).collect();
    assert_eq!(by_length(&mut s, 1), want);
    // The dashed row set to Cut (DX3): its square closes and is a cut hole,
    // its open line a Bend line, never cut.
    call(&mut s, "import-drawing", None, json!({"path": dxf.to_str().unwrap(), "layers": "MARK=mark,0 [DASHED]=cut"}));
    let got = by_length(&mut s, 2);
    assert_eq!((got.get(&160).map(String::as_str), got.get(&30).map(String::as_str)), (Some("cut"), Some("bend-line")), "{got:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_line_across_corners_stays_a_bend_line_and_the_outline_stays_whole() {
    // S1: a 200 × 100 plate drawn as four lines, with a straight line on the
    // same layer ending on its corners (or one corner and the far edge). The
    // outline is the whole rectangle and the line a Bend line, whatever order
    // the drawing lists them in.
    let d = dir("contour_branch");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    let line = |a: [f64; 2], b: [f64; 2]| format!("0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a[0], a[1], b[0], b[1]);
    let edges = [line([0.0, 0.0], [200.0, 0.0]), line([200.0, 0.0], [200.0, 100.0]), line([200.0, 100.0], [0.0, 100.0]), line([0.0, 100.0], [0.0, 0.0])];
    let corner_to_corner = line([0.0, 0.0], [200.0, 100.0]);
    let corner_to_edge = line([0.0, 0.0], [200.0, 50.0]);
    let cases = [(&corner_to_corner, 0, 224), (&corner_to_corner, 2, 224), (&corner_to_corner, 4, 224), (&corner_to_edge, 0, 206), (&corner_to_edge, 4, 206)];
    for (n, (across, at, len)) in cases.into_iter().enumerate() {
        let mut body = edges.to_vec();
        body.insert(at, across.clone());
        let dxf = d.join(format!("DEMO-{n}.dxf"));
        std::fs::write(&dxf, format!("0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n", body.concat())).unwrap();
        call(&mut s, "import-drawing", None, json!({"path": dxf.to_str().unwrap(), "qty": 1}));
        let rows = contour_rows(&mut s, n + 1);
        let got: Vec<(&str, &str, i64)> = rows.iter().map(|r| (r.1.as_str(), r.2.as_str(), r.3.round() as i64)).collect();
        assert_eq!(got, [("outside", "cut", 600), ("open", "bend-line", len)], "case {n}: line at {at}");
        let pi = call(&mut s, "part-info", None, json!({"part": n + 1}));
        assert_eq!((pi["data"]["w"].as_f64(), pi["data"]["h"].as_f64(), pi["data"]["machining"]["pierces"].as_u64()), (Some(200.0), Some(100.0), Some(1)), "case {n}: {pi}");
    }
    // As a flat pattern is often drawn: the edges split where the bend line meets them.
    let split = [
        line([0.0, 0.0], [100.0, 0.0]), line([100.0, 100.0], [100.0, 0.0]), line([100.0, 0.0], [200.0, 0.0]), line([200.0, 0.0], [200.0, 100.0]),
        line([200.0, 100.0], [100.0, 100.0]), line([100.0, 100.0], [0.0, 100.0]), line([0.0, 100.0], [0.0, 0.0]),
    ];
    let dxf = d.join("DEMO-SPLIT.dxf");
    std::fs::write(&dxf, format!("0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n", split.concat())).unwrap();
    call(&mut s, "import-drawing", None, json!({"path": dxf.to_str().unwrap(), "qty": 1}));
    let mut part = cases.len() + 1;
    let got: Vec<(String, String, i64)> = contour_rows(&mut s, part).into_iter().map(|r| (r.1, r.2, r.3.round() as i64)).collect();
    assert_eq!(got, [("outside".to_string(), "cut".to_string(), 600), ("open".to_string(), "bend-line".to_string(), 100)]);

    // With a 0.2 mm gap at a corner (closed by IM8): where the cross line
    // doesn't meet it, and where it does; the cross line first and last.
    let gap_far = [line([0.0, 0.0], [100.0, 0.0]), line([100.0, 0.0], [100.0, 100.0]), line([100.0, 100.0], [0.0, 100.0]), line([0.0, 99.8], [0.0, 0.0])];
    let gap_near = [line([0.0, 0.0], [100.0, 0.0]), line([100.0, 0.0], [100.0, 100.0]), line([100.0, 100.0], [0.0, 100.0]), line([0.0, 100.0], [0.0, 0.2])];
    let across = line([0.0, 0.0], [100.0, 100.0]);
    for (edges, at) in [(&gap_far, 0), (&gap_far, 4), (&gap_near, 0), (&gap_near, 4)] {
        let mut body = edges.to_vec();
        body.insert(at, across.clone());
        part += 1;
        let dxf = d.join(format!("DEMO-GAP-{part}.dxf"));
        std::fs::write(&dxf, format!("0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n", body.concat())).unwrap();
        let r = call(&mut s, "import-drawing", None, json!({"path": dxf.to_str().unwrap(), "qty": 1}));
        assert!(r["data"]["notes"].to_string().contains("1 gap(s) up to 0.5 mm closed"), "part {part}: {r}");
        let got: Vec<(String, String, i64)> = contour_rows(&mut s, part).into_iter().map(|r| (r.1, r.2, r.3.round() as i64)).collect();
        assert_eq!(got, [("outside".to_string(), "cut".to_string(), 400), ("open".to_string(), "bend-line".to_string(), 141)], "part {part}");
        let pi = call(&mut s, "part-info", None, json!({"part": part}));
        assert!((pi["data"]["area_mm2"].as_f64().unwrap() - 10000.0).abs() < 1.0, "part {part}: {pi}");
        assert_eq!(pi["data"]["verify_part"], json!([]), "part {part}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// The machine's numbered cut qualities on the LC5 (MAC-34, MTL10, BL22, BL23).
// ---------------------------------------------------------------------------

/// A made-up laser for 12.9–20.1 mm mild steel: size bands send equivalent
/// radii below 5 mm to quality 1, 5–12 mm to quality 2 and the rest to 3; its
/// technology table pierces quality 1 with code 1, 2 with 4 and 3 with 2.
fn thick_plate_laser() {
    let mut mt = crate::ct1::MachineTech::from_text("A051 40000\nA058 3000\nZ000 \"##MATEXP0010##\"\nZ001 12.9\nZ002 20.1\nZ010 0\nZ011 5\nZ012 0\nZ010 5\nZ011 12\nZ012 1\nZ010 12\nZ011 99999\nZ012 2\nZ999 0\n");
    let table = "#- LASER -#\nW000 3\nA000 \"##MATEXP0010##\"\nA001 12.9\nA002 20.1\nA005 3\nA008 1\nC009 3000\nD007 600\nD026 1\nD057 900\nD076 4\nD107 1200\nD126 2\n";
    mt.speed_files = std::sync::Arc::new(crate::techtable::SpeedFiles { time: Default::default(), table: Some(crate::techtable::Table::from_text(table)), fields: Default::default(), gas: 3 });
    crate::ct1::set_thread_active(Some(mt));
}

/// A 300 × 200 plate with a Ø6 hole, a Ø16 hole and a line on layer MARK.
fn plate_with_two_holes(d: &Path) -> PathBuf {
    let sq = "0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n300\n20\n0\n10\n300\n20\n200\n10\n0\n20\n200\n";
    let hole = |x: f64, r: f64| format!("0\nCIRCLE\n8\n0\n10\n{x}\n20\n100\n30\n0\n40\n{r}\n");
    let mark = "0\nLWPOLYLINE\n8\nMARK\n90\n2\n70\n0\n10\n200\n20\n40\n10\n260\n20\n40\n";
    let dxf = d.join("DEMO-001.dxf");
    std::fs::write(&dxf, format!("0\nSECTION\n2\nENTITIES\n{sq}{}{}{mark}0\nENDSEC\n0\nEOF\n", hole(60.0, 3.0), hole(130.0, 8.0))).unwrap();
    dxf
}

/// (pierce, quality) of every NEXT_L in a program, sorted.
fn next_l_codes(text: &str) -> Vec<(u32, u32)> {
    let mut v: Vec<(u32, u32)> = text
        .lines()
        .filter_map(|l| l.strip_prefix("NEXT_L(")?.strip_suffix(')').map(|a| a.split(',').map(str::trim).collect::<Vec<_>>()))
        .filter(|a| a.len() == 5)
        .map(|a| (a[3].parse().unwrap(), a[4].parse().unwrap()))
        .collect();
    v.sort();
    v
}

#[test]
fn an_lc5_program_cuts_each_contour_at_its_own_quality_and_pierce() {
    thick_plate_laser();
    let d = dir("lc5_qualities");
    let job = d.join("plate.snjob");
    let mut ctx = Ctx::builtin();
    ctx.blm.on = true;
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 15}));
    call(&mut s, "import-drawing", None, json!({"path": plate_with_two_holes(&d).to_str().unwrap(), "qty": 1, "layers": "MARK=mark"}));

    // part-info: each contour's quality from the machine's size bands.
    let info = call(&mut s, "part-info", None, json!({"part": 1}));
    let mut q: Vec<(f64, u64)> = cut_contours(&info).iter().map(|c| (c["length_mm"].as_f64().unwrap(), c["quality"].as_u64().unwrap_or(0))).collect();
    q.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(q.iter().map(|c| c.1).collect::<Vec<_>>(), vec![1, 2, 3], "{info}");

    // The program: the Ø6 hole at quality 1 (pierce 1), the Ø16 hole at 2
    // (pierce 4), the outline at 3 (pierce 2), the mark at pierce 0, quality 9.
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    assert_eq!(next_l_codes(&text), vec![(0, 9), (1, 1), (2, 3), (4, 2)], "{text}");

    // BL23: the job sheet flags exactly the pierce codes and qualities used.
    let out = d.join("cnc");
    let e = call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    let xml = e["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).find(|f| f.to_uppercase().ends_with(".XML")).unwrap().to_string();
    let xml = std::fs::read_to_string(xml).unwrap();
    let flagged = |block: &str| -> Vec<u32> {
        let b = xml.split(&format!("<{block}>")).nth(1).unwrap().split(&format!("</{block}>")).next().unwrap();
        b.lines().filter(|l| l.contains(">1<")).map(|l| l.trim().trim_start_matches("<Id").split('>').next().unwrap().parse().unwrap()).collect()
    };
    assert_eq!((flagged("Foratura"), flagged("Taglio")), (vec![0, 1, 2, 4], vec![1, 2, 3, 9]), "{xml}");
    crate::ct1::set_thread_active(None);
}

#[test]
fn a_job_saved_with_rough_normal_fine_opens_and_exports_with_numbered_qualities() {
    thick_plate_laser();
    let d = dir("old_qualities");
    let job = d.join("old.snjob");
    let jp = job.to_str().unwrap();
    let mut ctx = Ctx::builtin();
    ctx.blm.on = true;
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(jp), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 15}));
    let dxf = plate_with_two_holes(&d);
    for _ in 0..3 {
        call(&mut s, "import-drawing", None, json!({"path": dxf.to_str().unwrap(), "qty": 1, "layers": "MARK=mark"}));
    }
    call(&mut s, "cut-tech", None, json!({"mode": "own"}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    // The file as the app saved it before the machine's numbered qualities:
    // part 1 Normal, part 2 Rough with a Fine row up to r 5 mm and a Normal
    // row from 5 to 12 mm, part 3 Fine.
    let mut old: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    for (k, q) in ["Normal", "Rough", "Fine"].into_iter().enumerate() {
        old["parts"][k]["tech"]["quality"] = json!(q);
    }
    old["parts"][1]["tech"]["cut_ranges"][0] = json!({"on": true, "min_r": 0.0, "max_r": 5.0, "quality": "Fine"});
    old["parts"][1]["tech"]["cut_ranges"][1] = json!({"on": true, "min_r": 5.0, "max_r": 12.0, "quality": "Normal"});
    std::fs::write(&job, serde_json::to_string_pretty(&old).unwrap()).unwrap();

    // Normal leaves the quality to the machine's size bands; Rough is quality
    // 3 where the part's rows (Fine 1, Normal 2) don't hold a contour; Fine is
    // quality 1 on every contour (CQ2).
    let mut s = Session::new({
        let mut c = Ctx::builtin();
        c.blm.on = true;
        c
    });
    let quality = |s: &mut Session, part: usize| {
        let info = call(s, "part-info", Some(jp), json!({"part": part}));
        let mut q: Vec<(f64, u64, String)> = cut_contours(&info).iter().map(|c| (c["length_mm"].as_f64().unwrap(), c["quality"].as_u64().unwrap_or(0), c["quality_from"].as_str().unwrap_or("").to_string())).collect();
        q.sort_by(|a, b| a.0.total_cmp(&b.0));
        (info["data"]["technology"]["quality"].clone(), q.into_iter().map(|c| (c.1, c.2)).collect::<Vec<_>>())
    };
    let from = |v: &[(u64, &str)]| v.iter().map(|&(q, f)| (q, f.to_string())).collect::<Vec<_>>();
    assert_eq!(quality(&mut s, 1), (json!("auto"), from(&[(1, "machine size band"), (2, "machine size band"), (3, "machine size band")])));
    assert_eq!(quality(&mut s, 2), (json!(3), from(&[(1, "part size range"), (2, "part size range"), (3, "part")])));
    assert_eq!(quality(&mut s, 3), (json!(1), from(&[(1, "part"), (1, "part"), (1, "part")])));

    // And it still exports: each part's subprogram at its own codes.
    let text = call(&mut s, "program", Some(jp), json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let mut subs: Vec<Vec<(u32, u32)>> = text.split("; ==== ").map(next_l_codes).filter(|c| !c.is_empty()).collect();
    subs.sort();
    assert_eq!(subs, vec![vec![(0, 9), (1, 1), (1, 1), (1, 1)], vec![(0, 9), (1, 1), (2, 3), (4, 2)], vec![(0, 9), (1, 1), (2, 3), (4, 2)]], "{text}");
    let out = d.join("cnc");
    call(&mut s, "export", Some(jp), json!({"dir": out.to_str().unwrap()}));

    // Agents give a number or auto; an old name is refused with what it is now.
    let e = err(&mut s, "tech-set", json!({"parts": "3", "quality": "fine"}));
    assert!(e.contains("1 to 12") && e.contains("fine are 3 / auto / 1"), "{e}");
    let e = err(&mut s, "cut-tech", json!({"mode": "ranges", "parts": "3", "ranges": "0-5:normal"}));
    assert!(e.contains("1 to 12") && e.contains("fine are 3 / 2 / 1"), "{e}");
    call(&mut s, "tech-set", None, json!({"parts": "3", "quality": 2}));
    assert_eq!(quality(&mut s, 3), (json!(2), from(&[(2, "part"), (2, "part"), (2, "part")])));
    crate::ct1::set_thread_active(None);
}

// ---------------------------------------------------------------------------
// A cut quality set by hand on one contour (TEC-4, CQ6).
// ---------------------------------------------------------------------------

/// A made-up 300 × 200 plate with two equal Ø40 holes (the thick-plate
/// laser's size bands cut them at quality 3) and a line on layer MARK.
/// Contours: 1 and 2 the holes, 3 the outline, 4 the mark.
fn plate_with_equal_holes(d: &Path) -> PathBuf {
    let sq = "0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n300\n20\n0\n10\n300\n20\n200\n10\n0\n20\n200\n";
    let hole = |x: f64| format!("0\nCIRCLE\n8\n0\n10\n{x}\n20\n100\n30\n0\n40\n20\n");
    let mark = "0\nLWPOLYLINE\n8\nMARK\n90\n2\n70\n0\n10\n200\n20\n40\n10\n260\n20\n40\n";
    let dxf = d.join("DEMO-002.dxf");
    std::fs::write(&dxf, format!("0\nSECTION\n2\nENTITIES\n{sq}{}{}{mark}0\nENDSEC\n0\nEOF\n", hole(80.0), hole(200.0))).unwrap();
    dxf
}

/// Each contour's (number, quality, where it came from) as part-info lists
/// them; contours without a quality show 0 and "".
fn contour_qualities(s: &mut Session, part: usize) -> Vec<(u64, u64, String)> {
    let pi = call(s, "part-info", None, json!({"part": part}));
    pi["data"]["contours"].as_array().unwrap_or_else(|| panic!("{pi}")).iter().map(|c| (c["contour"].as_u64().unwrap(), c["quality"].as_u64().unwrap_or(0), c["quality_from"].as_str().unwrap_or("").to_string())).collect()
}

#[test]
fn a_hole_given_a_quality_by_hand_goes_to_the_lc5_at_it_and_same_sets_its_twin() {
    thick_plate_laser();
    let d = dir("hand_quality");
    let job = d.join("plate.snjob");
    let mut ctx = Ctx::builtin();
    ctx.blm.on = true;
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 15}));
    call(&mut s, "import-drawing", None, json!({"path": plate_with_equal_holes(&d).to_str().unwrap(), "qty": 1, "layers": "MARK=mark"}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let program = |s: &mut Session| next_l_codes(call(s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap());
    let band = |n: u64| (n, 3, "machine size band".to_string());
    // Both Ø40 holes and the outline at their size band's quality 3 (pierce 2).
    assert_eq!(program(&mut s), vec![(0, 9), (2, 3), (2, 3), (2, 3)]);

    // CQ6: hole 1 set to quality 1 by hand is written at quality 1 with its
    // pierce code (1); its twin, left alone, keeps its band's quality.
    let r = call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "1", "quality": 1}));
    assert!(r["message"].as_str().unwrap().contains("quality 1"), "{r}");
    assert_eq!(contour_qualities(&mut s, 1), vec![(1, 1, "by hand".to_string()), band(2), band(3), (4, 0, String::new())]);
    assert_eq!(program(&mut s), vec![(0, 9), (1, 1), (2, 3), (2, 3)]);

    // same=true sets every equal hole: both holes now at quality 1.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "2", "quality": 1, "same": true}));
    assert_eq!(contour_qualities(&mut s, 1), vec![(1, 1, "by hand".to_string()), (2, 1, "by hand".to_string()), band(3), (4, 0, String::new())]);
    assert_eq!(program(&mut s), vec![(0, 9), (1, 1), (1, 1), (2, 3)]);
    // CQ4: part-info names a quality set by hand as the machine file does.
    crate::ct1::set_thread_active(Some(laser_install(&d.join("Named"), "A922 \"Slow\"\n")));
    let pi = call(&mut s, "part-info", None, json!({"part": 1}));
    let first = &pi["data"]["contours"][0];
    assert_eq!((first["quality_name"].as_str(), first["quality_from"].as_str()), (Some("Slow (1)"), Some("by hand")), "{pi}");
    crate::ct1::set_thread_active(None);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_mark_or_a_quality_the_machine_doesnt_have_is_refused_with_what_to_do_instead() {
    thick_plate_laser();
    let d = dir("hand_quality_refused");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 15}));
    call(&mut s, "import-drawing", None, json!({"path": plate_with_equal_holes(&d).to_str().unwrap(), "qty": 1, "layers": "MARK=mark"}));
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "1", "state": "mark"}));
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "2", "state": "no-cut"}));
    let before = contour_qualities(&mut s, 1);

    // A mark always uses the machine's marking quality: refused, closed or open.
    let e = err(&mut s, "contour-tech", json!({"part": 1, "contours": "1", "quality": 2}));
    assert!(e.contains("Contour 1 is a mark") && e.contains("marking quality") && e.contains("state=cut quality=2"), "{e}");
    let e = err(&mut s, "contour-tech", json!({"part": 1, "contours": "4", "quality": 2}));
    assert!(e.contains("Contour 4 is a mark") && e.contains("marking quality") && e.contains("state=cut quality=2") && e.contains("open line"), "{e}");
    let e = err(&mut s, "contour-tech", json!({"part": 1, "contours": "3", "state": "mark", "quality": 1}));
    assert!(e.contains("marking quality") && e.contains("state=cut"), "{e}");
    // A contour that isn't cut takes no quality; cutting it with one is the way.
    let e = err(&mut s, "contour-tech", json!({"part": 1, "contours": "2", "quality": 2}));
    assert!(e.contains("No cut") && e.contains("state=cut quality=2"), "{e}");
    // The machine has qualities 1 to 12.
    for q in [json!(0), json!(13), json!("slow")] {
        let e = err(&mut s, "contour-tech", json!({"part": 1, "contours": "3", "quality": q}));
        assert!(e.contains("1 to 12") && e.contains("auto"), "{q}: {e}");
    }
    let e = err(&mut s, "contour-tech", json!({"part": 1, "contours": "3"}));
    assert!(e.contains("state") && e.contains("quality"), "{e}");
    // A built-in shape's contours are always cut at the part's qualities.
    call(&mut s, "add-shape", None, json!({"shape": "disc", "w": 200, "qty": 1}));
    let e = err(&mut s, "contour-tech", json!({"part": 2, "contours": "1", "quality": 1}));
    assert!(e.contains("built-in") && e.contains("import"), "{e}");
    assert_eq!(contour_qualities(&mut s, 1), before, "nothing changed");

    // state=cut with a quality is what to do instead: the mark is cut at 2.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "1", "state": "cut", "quality": 2}));
    assert_eq!(contour_qualities(&mut s, 1)[0], (1, 2, "by hand".to_string()));
    // With same=true and only a quality, the equal hole that isn't cut (No
    // cut) is left as it is, and named.
    let r = call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "1", "quality": 3, "same": true}));
    assert!(r["message"].as_str().unwrap().contains("2 (no-cut) left as it is"), "{r}");
    assert_eq!((r["data"]["contours"].clone(), r["data"]["skipped"].clone()), (json!([1]), json!([2])));
    assert_eq!(contour_rows(&mut s, 1)[1].2, "no-cut");
    assert_eq!(contour_qualities(&mut s, 1)[..2], [(1, 3, "by hand".to_string()), (2, 0, String::new())]);
    crate::ct1::set_thread_active(None);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn hand_set_qualities_beat_the_parts_own_and_are_kept_in_jobs_and_products() {
    thick_plate_laser();
    let d = dir("hand_quality_keep");
    let job = d.join("plate.snjob");
    let jp = job.to_str().unwrap();
    let ctx = || {
        let mut c = Ctx::builtin();
        c.blm.on = true;
        c.cfg.library_dir = d.join("library").to_string_lossy().into_owned();
        c.library_dir = d.join("library");
        crate::library::create(&c.library_dir).unwrap();
        c
    };
    let mut s = Session::new(ctx());
    call(&mut s, "new", Some(jp), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 15}));
    call(&mut s, "import-drawing", None, json!({"path": plate_with_equal_holes(&d).to_str().unwrap(), "qty": 1, "layers": "MARK=mark", "name": "DEMO-002"}));
    // The part's own size range (up to r 50 mm at quality 2) and quality 4.
    call(&mut s, "cut-tech", None, json!({"mode": "ranges", "parts": "1", "ranges": "0-50:2"}));
    call(&mut s, "tech-set", None, json!({"parts": "1", "quality": 4}));
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "1", "quality": 1}));
    let row = |n: u64, q: u64, from: &str| (n, q, from.to_string());
    let set = vec![row(1, 1, "by hand"), row(2, 2, "part size range"), row(3, 4, "part"), row(4, 0, "")];
    assert_eq!(contour_qualities(&mut s, 1), set, "CQ6: by hand first");
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let program = |s: &mut Session| call(s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let code = program(&mut s);
    assert_eq!(next_l_codes(&code), vec![(0, 9), (1, 1), (2, 4), (4, 2)], "{code}");

    // The job reopened from its file keeps the quality set by hand, and its program.
    let mut s = Session::new(ctx());
    call(&mut s, "info", Some(jp), json!({}));
    assert_eq!(contour_qualities(&mut s, 1), set);
    assert_eq!(program(&mut s), code);
    // So does a product saved to the library and added to a job again.
    call(&mut s, "library", None, json!({"mode": "save-part", "parts": "1"}));
    call(&mut s, "library", None, json!({"mode": "add", "name": "DEMO-002", "qty": 1}));
    assert_eq!(contour_qualities(&mut s, 2), set);

    // auto gives the hole back to the part's size range.
    call(&mut s, "contour-tech", None, json!({"part": 2, "contours": "1", "quality": "auto"}));
    assert_eq!(contour_qualities(&mut s, 2)[0], row(1, 2, "part size range"));
    // A hole that stops being cut loses its quality set by hand: cut again,
    // the part's size range decides.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "1", "state": "mark"}));
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "1", "state": "cut"}));
    assert_eq!(contour_qualities(&mut s, 1)[0], row(1, 2, "part size range"));
    crate::ct1::set_thread_active(None);
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// The cut qualities by the machine's names and colours (CQ4, CQ5).
// ---------------------------------------------------------------------------

/// A made-up Lantek folder whose machine file starts with `names` (A922–A933
/// lines, Latin-1 like the original's files) and gives the thick-plate size
/// bands of `thick_plate_laser`; the machine as the app loads it from there.
fn laser_install(root: &Path, names: &str) -> crate::ct1::MachineTech {
    std::fs::create_dir_all(root.join("MchFiles")).unwrap();
    let ct1 = format!("{names}A051 40000\nA058 3000\nZ000 \"##MATEXP0010##\"\nZ001 12.9\nZ002 20.1\nZ010 0\nZ011 5\nZ012 0\nZ010 5\nZ011 12\nZ012 1\nZ010 12\nZ011 99999\nZ012 2\nZ999 0\n");
    let latin1: Vec<u8> = ct1.chars().map(|c| c as u32 as u8).collect();
    std::fs::write(root.join("MchFiles").join("PstAdi06.CT1"), latin1).unwrap();
    crate::ct1::MachineTech::for_machine(&crate::settings::Machine::default(), root.to_str().unwrap())
}

/// Each contour's quality as part-info shows it, smallest contour first.
fn contour_quality_names(s: &mut Session) -> Vec<String> {
    let info = call(s, "part-info", None, json!({"part": 1}));
    let mut q: Vec<(f64, String)> = cut_contours(&info).iter().map(|c| (c["length_mm"].as_f64().unwrap(), c["quality_name"].as_str().unwrap_or("").to_string())).collect();
    q.sort_by(|a, b| a.0.total_cmp(&b.0));
    q.into_iter().map(|c| c.1).collect()
}

#[test]
fn part_info_names_each_contours_quality_as_the_machine_file_does() {
    let d = dir("quality_names");
    let names = "A922 \"Slow\"                ; Nombre para la calidad de corte  1.\nA923 \"Medium\"              ; Nombre para la calidad de corte  2.\nA924 \"R\u{e1}pido  \"           ; Nombre para la calidad de corte  3.\nA930 \"Marking\"             ; Nombre para la calidad de corte  9.\n";
    crate::ct1::set_thread_active(Some(laser_install(&d.join("Named"), names)));
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(d.join("plate.snjob").to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 15}));
    call(&mut s, "import-drawing", None, json!({"path": plate_with_two_holes(&d).to_str().unwrap(), "qty": 1, "layers": "MARK=mark"}));
    // The Ø6 hole Slow (1), the Ø16 hole Medium (2), the outline Rápido (3).
    assert_eq!(contour_quality_names(&mut s), ["Slow (1)", "Medium (2)", "R\u{e1}pido (3)"]);

    // A machine file that leaves the names empty (as the shop's BLM file does).
    crate::ct1::set_thread_active(Some(laser_install(&d.join("Plain"), "A922 \"\"                    ; Nombre para la calidad de corte  1.\n")));
    assert_eq!(contour_quality_names(&mut s), ["Quality 1", "Quality 2", "Quality 3"]);
    crate::ct1::set_thread_active(None);
}

#[test]
fn the_shops_size_table_picks_each_contours_quality_on_auto() {
    // CQ9: the machine file picks nothing by size for 3 mm mild steel; the
    // shop's table says holes up to 5 mm radius are cut at 1 and up to 10 mm
    // at 2 on mild steel up to 6 mm. Ø6 hole (r 3) → 1, Ø16 (r 8) → 2, the
    // outline → Auto's default, 3.
    let d = dir("quality_sizes");
    let root = d.join("Expert");
    laser_install(&root, "");
    let rule = |r_to: f64, n: usize| crate::qualities::SizeRule { material: "mild steel".into(), t_from: 0.0, t_to: 6.0, r_from: 0.0, r_to, quality: crate::nest::CutQuality::new(n).unwrap() };
    let m = crate::settings::Machine { sizes: vec![rule(5.0, 1), rule(10.0, 2)], ..Default::default() };
    crate::ct1::set_thread_active(Some(crate::ct1::MachineTech::for_machine(&m, root.to_str().unwrap())));
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(d.join("plate.snjob").to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": plate_with_two_holes(&d).to_str().unwrap(), "qty": 1, "layers": "MARK=mark"}));
    assert_eq!(contour_quality_names(&mut s), ["Quality 1", "Quality 2", "Quality 3"]);
    // part-info says the holes' qualities come from the shop's table.
    let info = call(&mut s, "part-info", None, json!({"part": 1}));
    let mut from: Vec<(f64, String)> = cut_contours(&info).iter().map(|c| (c["length_mm"].as_f64().unwrap(), c["quality_from"].as_str().unwrap_or("").to_string())).collect();
    from.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(from.into_iter().map(|c| c.1).collect::<Vec<_>>(), ["shop size table", "shop size table", "default"], "{info}");
    let r = call(&mut s, "qualities", None, json!({}));
    assert_eq!(r["data"]["sizes_from"], json!("settings"), "{r}");
    // On 8 mm plate no row fits, so nothing picks by size: everything at 3.
    let r = call(&mut s, "qualities", None, json!({"thickness": 8}));
    assert_eq!(r["data"]["sizes_from"], json!("none"), "{r}");
    crate::ct1::set_thread_active(None);
}

#[test]
fn an_agent_reads_what_each_quality_means_for_the_sheet() {
    // CQ7, CQ8: the machine file names 1 and 3 and has size bands for
    // 12.9–20.1 mm mild steel; the shop names quality 1 its own way and says
    // what 1 and 2 are for. The machine writes LC5 programs.
    let d = dir("quality_guide");
    let root = d.join("Expert");
    laser_install(&root, "A922 \"Slow\"\nA924 \"Fast\"\n");
    let mut m = crate::settings::Machine { name: "Demo LC5".into(), output: crate::settings::Output::BlmSiemens, ..Default::default() };
    m.qualities.names[0] = "Small holes".into();
    m.qualities.notes[0] = "Round holes that must stay round".into();
    m.qualities.notes[1] = "Slots and medium holes".into();
    let mt = crate::ct1::MachineTech::for_machine(&m, root.to_str().unwrap());
    crate::ct1::set_thread_active(Some(mt.clone()));
    let mut ctx = Ctx::builtin();
    ctx.tech = mt;
    ctx.cfg.machines = vec![m];
    ctx.cfg.active_machine = 0;
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(d.join("plate.snjob").to_str().unwrap()), json!({"material": "mild steel", "thickness": 15}));
    let r = call(&mut s, "qualities", None, json!({}));
    let q = r["data"]["qualities"].as_array().unwrap_or_else(|| panic!("{r}"));
    assert_eq!((q[0]["name"].as_str(), q[0]["name_from"].as_str(), q[0]["note"].as_str()), (Some("Small holes (1)"), Some("settings"), Some("Round holes that must stay round")), "{r}");
    assert_eq!((q[2]["name"].as_str(), q[2]["name_from"].as_str()), (Some("Fast (3)"), Some("machine file")));
    // Which sizes Auto cuts at each quality: the machine's size bands.
    assert_eq!(q[0]["auto_bands"], json!([{"from_r": 0.0, "to_r": 5.0}]), "{r}");
    assert_eq!(q[2]["auto_bands"], json!([{"from_r": 12.0, "to_r": null}]));
    assert_eq!((q[2]["fallback"].as_bool(), q[8]["marking"].as_bool()), (Some(true), Some(true)), "quality 3 is the fallback; LC5 programs mark at 9");
    assert_eq!(q[3]["known"], json!(false), "nothing says what quality 4 is for: {r}");
    assert!(r["data"]["auto"].as_str().unwrap().contains("radius up to 5 mm → Small holes (1)"), "{r}");
    assert!(q[0]["explain"].as_array().unwrap().iter().any(|e| e.as_str().unwrap().contains("only sends the number 1")), "{r}");
    assert_eq!(r["data"]["about"].as_array().map(|a| a.len()), Some(5));
    // Another sheet without touching the job: no section, so no size bands.
    let r = call(&mut s, "qualities", None, json!({"thickness": 3}));
    assert!(r["data"]["size_bands"].as_array().unwrap().is_empty() && r["data"]["auto"].as_str().unwrap().contains("nothing picks by size"), "{r}");
    // machine-tech and machines carry the shop's names and notes too.
    let r = call(&mut s, "machine-tech", None, json!({}));
    assert_eq!(r["data"]["qualities"][1]["note"], json!("Slots and medium holes"), "{r}");
    crate::ct1::set_thread_active(None);
}

#[test]
fn machine_tech_lists_the_qualities_by_name_and_leaves_out_hidden_ones() {
    let d = dir("quality_list");
    let names = "A922 \"Slow\"\nA923 \"Medium\"\nA924 \"Fast\"\nA925 \"<HIDE>\"\nA930 \"Marking\"\nA931 \"Center\"\n";
    let mt = laser_install(&d.join("Expert"), names);
    crate::ct1::set_thread_active(Some(mt.clone()));
    let mut ctx = Ctx::builtin();
    ctx.tech = mt;
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(d.join("plate.snjob").to_str().unwrap()), json!({"material": "mild steel", "thickness": 15}));
    let r = call(&mut s, "machine-tech", None, json!({}));
    let q = r["data"]["qualities"].as_array().unwrap_or_else(|| panic!("{r}"));
    let labels: Vec<&str> = q.iter().map(|q| q["name"].as_str().unwrap()).collect();
    assert_eq!(labels, ["Slow (1)", "Medium (2)", "Fast (3)", "Quality 4", "Quality 5", "Quality 6", "Quality 7", "Quality 8", "Marking (9)", "Center (10)", "Quality 11", "Quality 12"]);
    // A quality the file names <HIDE> isn't offered in the pickers (the machine still has it).
    let offered: Vec<u64> = q.iter().filter(|q| q["offered"] == json!(true)).map(|q| q["quality"].as_u64().unwrap()).collect();
    assert_eq!(offered, [1, 2, 3, 5, 6, 7, 8, 9, 10, 11, 12]);
    // The machines list shows the active machine's names too.
    let m = call(&mut s, "machines", None, json!({}));
    assert_eq!(m["data"]["technology"]["qualities"][8]["name"], json!("Marking (9)"), "{m}");
    // MK1: each machine says what it does, in set-sheet's words.
    let does = m["data"]["machines"][0]["does"].as_str().unwrap_or_else(|| panic!("{m}"));
    assert!(crate::machine::MachineKind::from_key(does).is_some(), "{does}");
    crate::ct1::set_thread_active(None);
}

#[test]
fn each_quality_takes_the_colour_of_the_originals_colour_settings_else_its_shipped_one() {
    let d = dir("quality_colours");
    let colours = |s: &mut Session| -> Vec<String> {
        let r = call(s, "machine-tech", None, json!({}));
        r["data"]["qualities"].as_array().unwrap().iter().map(|q| q["colour"].as_str().unwrap_or("").to_string()).collect()
    };
    // A Lantek folder whose colour settings give qualities 1 and 3 their own colours.
    let root = d.join("Expert");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("LANTEKIN.CNI"), "#- Colores: Rojo Verde Azul Estilo Anchura -#\nC008 255 255 0 0 1 ;\nC041 200 10 20 0 1 ;\nC043   0 255   0 0 1       ; x\nC053 0 255 0 0 1 ;\n").unwrap();
    crate::ct1::set_thread_active(Some(laser_install(&root, "")));
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(d.join("plate.snjob").to_str().unwrap()), json!({"material": "mild steel", "thickness": 15}));
    assert_eq!(colours(&mut s), ["#c80a14", "#0080c0", "#00ff00", "#008000", "#800080", "#804040", "#0080ff", "#008080", "#004080", "#8080ff", "#80ffff", "#ff80ff"]);

    // No colour settings: the colours the original ships with.
    crate::ct1::set_thread_active(Some(laser_install(&d.join("Bare"), "")));
    assert_eq!(colours(&mut s)[..3], ["#ff8040", "#0080c0", "#ff00ff"]);
    crate::ct1::set_thread_active(None);
}

/// The made-up layered plate of `examples/drawings`, copied into `d`: a
/// 300 × 160 plate on layer 0 with a 40 mm hole (contour 1), two equal 12 mm
/// holes (2, 3), an etched frame on layer ETCH (4), the outline (5), a bend
/// line from edge to edge (6) and a stray open line (7); centre lines drawn
/// dashed (row `0 [CENTER]`) and an old hole on the frozen layer OLD-REV.
fn layered_plate(d: &Path) -> PathBuf {
    let p = d.join("DEMO-LAYERED-PLATE.dxf");
    std::fs::write(&p, include_str!("../../../examples/drawings/DEMO-LAYERED-PLATE.dxf")).unwrap();
    p
}

/// Each contour's state, and its quality where it is set by hand.
fn painted(s: &mut Session, part: usize) -> Vec<String> {
    let pi = call(s, "part-info", None, json!({"part": part}));
    pi["data"]["contours"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| match (c["state"].as_str().unwrap(), c["quality_from"].as_str()) {
            ("cut", Some("by hand")) => format!("cut {}", c["quality"]),
            (st, _) => st.to_string(),
        })
        .collect()
}

#[test]
fn import_drawing_sets_layers_and_contours_in_one_call() {
    let d = dir("import_choices");
    let job = d.join("plate.snjob");
    let plate = layered_plate(&d);
    let p = plate.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));

    // IM12: drawing-layers numbers the contours the part will have, with the
    // layer roles given, so an agent can choose them before importing.
    let r = call(&mut s, "drawing-layers", None, json!({"path": p}));
    assert_eq!(r["data"]["default_roles"]["0 [CENTER]"], "Leave out", "{r}");
    assert_eq!(r["data"]["default_roles"]["OLD-REV [frozen]"], "Leave out", "{r}");
    let states = |r: &Value| r["data"]["sizes"][0]["contours"].as_array().unwrap_or_else(|| panic!("{r}")).iter().map(|c| c["state"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(states(&r), ["cut", "cut", "cut", "cut", "cut", "bend-line", "no-cut"]);
    let r = call(&mut s, "drawing-layers", None, json!({"path": p, "layers": "ETCH=mark"}));
    assert_eq!(states(&r), ["cut", "cut", "cut", "mark", "cut", "bend-line", "no-cut"]);

    // One call: the etch layer marked, then the stray line marked, the big
    // hole left out and every hole equal to the first small one cut Slow (1).
    let r = call(&mut s, "import-drawing", None, json!({"path": p, "qty": 1, "layers": "ETCH=mark", "contours": "7=mark; 1=leave-out; 2=quality 1 same"}));
    assert_eq!(painted(&mut s, 1), ["leave-out", "cut 1", "cut 1", "mark", "cut", "bend-line", "mark"], "{r}");

    // A choice the part can't take is refused as contour-tech refuses it, and
    // nothing is imported.
    let e = err(&mut s, "import-drawing", json!({"path": p, "contours": "5=mark"}));
    assert!(e.contains("outline") && e.contains("always cut"), "{e}");
    let e = err(&mut s, "import-drawing", json!({"path": p, "contours": "8=mark"}));
    assert!(e.contains("7 contours"), "{e}");
    let e = err(&mut s, "import-drawing", json!({"path": p, "contours": "1=purple"}));
    assert!(e.contains("cut, mark, no-cut, bend-line"), "{e}");
    // Contour numbers belong to one part: two drawings at once are refused.
    let e = err(&mut s, "import-drawing", json!({"path": format!("{p};{p}"), "contours": "1=mark"}));
    assert!(e.contains("one drawing"), "{e}");
    let info = call(&mut s, "info", None, json!({}));
    assert!(info["message"].as_str().unwrap().contains("1 part type(s)"), "{info}");
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// A part's cut order set by hand (MAC-5, CO3–CO7).
// ---------------------------------------------------------------------------

/// While it lives, the test's thread works on a machine whose file holds
/// `codes` (made up); then on the built-in machine again.
struct OnMachine;

fn on_machine(codes: &str) -> OnMachine {
    crate::ct1::set_thread_active(Some(crate::ct1::MachineTech::from_text(codes)));
    OnMachine
}

impl Drop for OnMachine {
    fn drop(&mut self) {
        crate::ct1::set_thread_active(None);
    }
}

/// A machine that cuts the holes nobody ordered by hand in the part's own
/// order (Order mode of the holes None, CO14), as every part was cut before
/// the setting: for the tests of the order set by hand (CO3–CO10), which
/// name the automatic holes in number order.
fn holes_as_drawn() -> OnMachine {
    on_machine("B565 0\n")
}

/// A part's cut order as part-info gives it: the contours in the order they
/// are cut, and the ones set by hand.
fn part_cut_order(s: &mut Session, part: usize) -> (Vec<u64>, Vec<u64>) {
    let pi = call(s, "part-info", None, json!({"part": part}));
    let nums = |v: &Value| v.as_array().unwrap_or_else(|| panic!("{pi}")).iter().map(|n| n.as_u64().unwrap()).collect::<Vec<_>>();
    (nums(&pi["data"]["cut_order"]["contours"]), nums(&pi["data"]["cut_order"]["by_hand"]))
}

/// Each contour's (number, place in the cut order, set by hand) as part-info
/// lists them; a contour that is neither cut nor marked has no place (0).
fn cut_places(s: &mut Session, part: usize) -> Vec<(u64, u64, bool)> {
    let pi = call(s, "part-info", None, json!({"part": part}));
    pi["data"]["contours"]
        .as_array()
        .unwrap_or_else(|| panic!("{pi}"))
        .iter()
        .map(|c| (c["contour"].as_u64().unwrap(), c["cut_order"].as_u64().unwrap_or(0), c["cut_order_by_hand"].as_bool().unwrap_or(false)))
        .collect()
}

#[test]
fn contours_ordered_by_hand_are_cut_first_and_the_outline_last() {
    let d = dir("part_order");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": contour_plate(&d).to_str().unwrap(), "qty": 1}));
    // No order set by hand: the holes in number order, then the outline.
    assert_eq!(part_cut_order(&mut s, 1), (vec![1, 2, 3, 4], vec![]));
    // A start picked on hole 1 (element 1) and a quality set by hand on hole 3.
    call(&mut s, "lead-at", None, json!({"part": 1, "element": 1}));
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "3", "quality": 1}));
    let unchanged = |s: &mut Session| {
        let pi = call(s, "part-info", None, json!({"part": 1}));
        (pi["data"]["elements"].clone(), pi["data"]["technology"].clone(), contour_qualities(s, 1))
    };
    let before = unchanged(&mut s);

    // CO3: holes 3, 1, 2 by hand take places 1–3; the outline follows in the
    // automatic part. The bend line and the no-cut line have no place.
    let r = call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": "3, 1, 2"}));
    assert_eq!(r["data"]["added"], json!([3, 1, 2]), "{r}");
    assert_eq!(cut_places(&mut s, 1), [(1, 2, true), (2, 3, true), (3, 1, true), (4, 4, false), (5, 0, false), (6, 0, false)]);
    assert_eq!(part_cut_order(&mut s, 1), (vec![3, 1, 2, 4], vec![3, 1, 2]));
    // Contour numbers don't change: elements, the picked start and the
    // quality set by hand stay on the same contours.
    assert_eq!(unchanged(&mut s), before);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_outline_is_always_cut_last_and_later_picks_go_in_before_it() {
    let _drawn = holes_as_drawn();
    let d = dir("part_order_outline");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": contour_plate(&d).to_str().unwrap(), "qty": 1}));
    // The line across the plate (contour 5) marked: an etching.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "5", "state": "mark"}));
    assert_eq!(part_cut_order(&mut s, 1), (vec![5, 1, 2, 3, 4], vec![]), "marks first, as today");

    // CO4: a hole named after the outline in one command is refused with the
    // reason, and nothing changes; so is a mark (marks go before the outline).
    let e = err(&mut s, "part-cut-order", json!({"part": 1, "mode": "add", "contours": "4, 1"}));
    assert!(e.contains("Contour 4 is the part's outline") && e.contains("always cut last") && e.contains("drops before its holes are cut"), "{e}");
    let e = err(&mut s, "part-cut-order", json!({"part": 1, "mode": "add", "contours": "2, 4, 5"}));
    assert!(e.contains("contour 5 after it") && e.contains("always cut last"), "{e}");
    assert_eq!(part_cut_order(&mut s, 1), (vec![5, 1, 2, 3, 4], vec![]));

    // The outline named last is taken; it stays last, and what is added
    // later goes in just before it: a hole, then the mark.
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": "2, 4"}));
    assert_eq!(part_cut_order(&mut s, 1), (vec![2, 5, 1, 3, 4], vec![2, 4]));
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": "3"}));
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": "5"}));
    assert_eq!(part_cut_order(&mut s, 1), (vec![2, 3, 5, 1, 4], vec![2, 3, 5, 4]));
    let _ = std::fs::remove_dir_all(&d);
}

/// A made-up 300 × 100 plate: contours 1–5 holes (Ø20, Ø10, Ø20, Ø10, Ø30
/// from left to right), 6 the outline, 7 a line on layer MARK.
fn plate_with_five_holes(d: &Path) -> PathBuf {
    let sq = "0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n300\n20\n0\n10\n300\n20\n100\n10\n0\n20\n100\n";
    let circle = |layer: &str, x: f64, r: f64| format!("0\nCIRCLE\n8\n{layer}\n10\n{x}\n20\n50\n30\n0\n40\n{r}\n");
    let line = "0\nLINE\n8\nMARK\n10\n20\n20\n85\n11\n80\n21\n85\n";
    let body = [sq.to_string(), circle("0", 40.0, 10.0), circle("0", 90.0, 5.0), circle("0", 140.0, 10.0), circle("0", 190.0, 5.0), circle("0", 250.0, 15.0), line.to_string()].concat();
    let p = d.join("DEMO-003.dxf");
    std::fs::write(&p, format!("0\nSECTION\n2\nENTITIES\n{body}0\nENDSEC\n0\nEOF\n")).unwrap();
    p
}

#[test]
fn bulk_commands_add_only_contours_not_yet_ordered_in_the_automatic_order() {
    let _drawn = holes_as_drawn();
    let d = dir("part_order_bulk");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": plate_with_five_holes(&d).to_str().unwrap(), "qty": 1, "layers": "MARK=mark"}));
    // Marks between the holes: the small holes 2 and 4 marked.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "2,4", "state": "mark"}));
    let rows: Vec<(String, String, u64)> = contour_rows(&mut s, 1).into_iter().map(|r| (r.1, r.2, r.3.round() as u64)).collect();
    let row = |k: &str, st: &str, l: u64| (k.to_string(), st.to_string(), l);
    assert_eq!(rows, [row("hole", "cut", 63), row("hole", "mark", 31), row("hole", "cut", 63), row("hole", "mark", 31), row("hole", "cut", 94), row("outside", "cut", 800), row("open", "mark", 60)]);
    // Holes 1 and 5 cut at quality 1 by hand; the rest at the default 3.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "1,5", "quality": 1}));
    assert_eq!(part_cut_order(&mut s, 1), (vec![2, 4, 7, 1, 3, 5, 6], vec![]), "marks first, then holes, then the outline");
    let order = |s: &mut Session, args: Value| {
        let mut a = args;
        a["part"] = json!(1);
        let r = call(s, "part-cut-order", None, a);
        (r["data"]["added"].clone(), r["data"]["skipped"].clone())
    };

    // CO5: All marks adds the marks not yet ordered, in the automatic order
    // (number order), after mark 4 set by hand.
    order(&mut s, json!({"mode": "add", "contours": "4"}));
    assert_eq!(order(&mut s, json!({"mode": "all-marks"})), (json!([2, 7]), json!([4])));
    assert_eq!(part_cut_order(&mut s, 1), (vec![4, 2, 7, 1, 3, 5, 6], vec![4, 2, 7]));
    // All of quality 1: holes 1 and 5.
    assert_eq!(order(&mut s, json!({"mode": "all-quality", "quality": 1})), (json!([1, 5]), json!([])));
    assert_eq!(part_cut_order(&mut s, 1), (vec![4, 2, 7, 1, 5, 3, 6], vec![4, 2, 7, 1, 5]));
    // A contour already in the order is skipped, and so is one named twice.
    assert_eq!(order(&mut s, json!({"mode": "add", "contours": "3, 1, 3"})), (json!([3]), json!([1, 3])));
    // All cut: only the outline is left.
    assert_eq!(order(&mut s, json!({"mode": "all-cut"})), (json!([6]), json!([1, 3, 5])));
    assert_eq!(part_cut_order(&mut s, 1), (vec![4, 2, 7, 1, 5, 3, 6], vec![4, 2, 7, 1, 5, 3, 6]));

    // Nothing left to add: nothing changes, and the job isn't saved again.
    let saved = std::fs::read_to_string(&job).unwrap();
    let r = call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "all-marks"}));
    assert!(r["message"].as_str().unwrap().contains("already in the cut order"), "{r}");
    assert_eq!(std::fs::read_to_string(&job).unwrap(), saved);
    // A quality no contour is cut at, or a part with no marks: refused, saying
    // what the part has.
    let e = err(&mut s, "part-cut-order", json!({"part": 1, "mode": "all-quality", "quality": 7}));
    assert!(e.contains("quality 7") && e.contains("1 and 3") && e.contains("part-info"), "{e}");
    for q in [json!(0), json!(13), json!("auto")] {
        let e = err(&mut s, "part-cut-order", json!({"part": 1, "mode": "all-quality", "quality": q}));
        assert!(e.contains("1 to 12"), "{q}: {e}");
    }
    call(&mut s, "import-drawing", None, json!({"path": contour_plate(&d).to_str().unwrap(), "qty": 1}));
    let e = err(&mut s, "part-cut-order", json!({"part": 2, "mode": "all-marks"}));
    assert!(e.contains("no marks") && e.contains("contour-tech"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn undo_takes_back_the_last_command_and_clear_empties_the_order() {
    let _drawn = holes_as_drawn();
    let d = dir("part_order_undo");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": contour_plate(&d).to_str().unwrap(), "qty": 1}));
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    let program = |s: &mut Session| call(s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let before = program(&mut s);
    let add = |s: &mut Session, c: &str| call(s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": c}));

    // Nothing to undo yet: refused, saying so.
    let e = err(&mut s, "part-cut-order", json!({"part": 1, "mode": "undo"}));
    assert!(e.contains("no cut order set by hand") && e.contains("automatic"), "{e}");

    // CO6: undo takes back exactly the last command, the contours it added
    // in front of the outline too.
    add(&mut s, "2, 4");
    add(&mut s, "3, 1");
    assert_eq!(part_cut_order(&mut s, 1), (vec![2, 3, 1, 4], vec![2, 3, 1, 4]));
    let r = call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "undo"}));
    assert!(r["message"].as_str().unwrap().contains("3 and 1"), "{r}");
    assert_eq!(part_cut_order(&mut s, 1), (vec![2, 1, 3, 4], vec![2, 4]));
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "undo"}));
    assert_eq!(part_cut_order(&mut s, 1), (vec![1, 2, 3, 4], vec![]));
    assert!(err(&mut s, "part-cut-order", json!({"part": 1, "mode": "undo"})).contains("no cut order set by hand"));

    // Clear empties the whole order at once; on an empty order it changes nothing.
    add(&mut s, "3");
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "all-cut"}));
    let r = call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "clear"}));
    assert!(r["message"].as_str().unwrap().contains("automatic"), "{r}");
    assert_eq!(part_cut_order(&mut s, 1), (vec![1, 2, 3, 4], vec![]));
    let saved = std::fs::read_to_string(&job).unwrap();
    let r = call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "clear"}));
    assert!(r["message"].as_str().unwrap().contains("no cut order set by hand"), "{r}");
    assert_eq!(std::fs::read_to_string(&job).unwrap(), saved);
    // With no order set by hand the program is the one from before.
    assert_eq!(program(&mut s), before);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn contours_set_to_another_state_leave_the_order_and_new_cuts_join_the_automatic_part() {
    let _drawn = holes_as_drawn();
    let d = dir("part_order_tech");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": plate_with_five_holes(&d).to_str().unwrap(), "qty": 1, "layers": "MARK=mark"}));
    let tech = |s: &mut Session, c: &str, st: &str| call(s, "contour-tech", None, json!({"part": 1, "contours": c, "state": st}));
    let add = |s: &mut Session, c: &str| call(s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": c}));

    // A contour left out (or No cut, or a Bend line) before ordering has no
    // place in the order: naming it is refused, saying what to do instead.
    tech(&mut s, "3", "leave-out");
    let e = err(&mut s, "part-cut-order", json!({"part": 1, "mode": "add", "contours": "1, 3"}));
    assert!(e.contains("Contour 3 is set to Leave out") && e.contains("contour-tech"), "{e}");
    assert_eq!(part_cut_order(&mut s, 1), (vec![7, 1, 2, 4, 5, 6], vec![]));
    // The open marked line is an etching: it can go first.
    add(&mut s, "7, 1, 2, 4, 5");
    assert_eq!(part_cut_order(&mut s, 1), (vec![7, 1, 2, 4, 5, 6], vec![7, 1, 2, 4, 5]));

    // CO7: set to No cut or Bend line, a contour leaves the order.
    tech(&mut s, "2", "no-cut");
    tech(&mut s, "4", "bend-line");
    assert_eq!(part_cut_order(&mut s, 1), (vec![7, 1, 5, 6], vec![7, 1, 5]));
    assert_eq!(cut_places(&mut s, 1)[1], (2, 0, false), "no place");
    // A cut hole set to Mark leaves the order and joins the automatic marks;
    // a contour newly set to Cut joins the automatic part (after the marks).
    tech(&mut s, "1", "mark");
    tech(&mut s, "3", "cut");
    assert_eq!(part_cut_order(&mut s, 1), (vec![7, 5, 1, 3, 6], vec![7, 5]));
    // An ordered mark set to Cut leaves the order too.
    add(&mut s, "1");
    tech(&mut s, "1", "cut");
    assert_eq!(part_cut_order(&mut s, 1), (vec![7, 5, 1, 3, 6], vec![7, 5]));
    // Setting a contour to the state it has, or only its quality, keeps it.
    tech(&mut s, "7", "mark");
    tech(&mut s, "5", "cut");
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "5", "quality": 2}));
    assert_eq!(part_cut_order(&mut s, 1), (vec![7, 5, 1, 3, 6], vec![7, 5]));
    // The open mark set to No cut leaves; naming it again is refused.
    tech(&mut s, "7", "no-cut");
    assert_eq!(part_cut_order(&mut s, 1), (vec![5, 1, 3, 6], vec![5]));
    let e = err(&mut s, "part-cut-order", json!({"part": 1, "mode": "add", "contours": "7"}));
    assert!(e.contains("Contour 7 is set to No cut"), "{e}");
    // Undo takes back the command the order's contour 5 came from: the
    // contours that left with a technology change are gone from it already.
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "undo"}));
    assert_eq!(part_cut_order(&mut s, 1), (vec![1, 3, 5, 6], vec![]));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_built_in_shape_follows_the_automatic_order_and_ordering_it_is_refused() {
    let d = dir("part_order_shape");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "plate-hole", "w": 200, "h": 100, "qty": 1}));
    // Its hole, then its outline, in the automatic order.
    assert_eq!(part_cut_order(&mut s, 1), (vec![1, 2], vec![]));
    for args in [json!({"mode": "add", "contours": "1"}), json!({"mode": "add", "contours": "5"}), json!({"mode": "all-cut"}), json!({"mode": "undo"}), json!({"mode": "clear"})] {
        let mut a = args.clone();
        a["part"] = json!(1);
        let e = err(&mut s, "part-cut-order", a);
        assert!(e.contains("built-in") && e.contains("automatic order") && e.contains("export-part-dxf") && e.contains("import"), "{args}: {e}");
    }
    assert_eq!(part_cut_order(&mut s, 1), (vec![1, 2], vec![]));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_hand_set_order_is_kept_in_jobs_and_products_and_old_files_open_with_none() {
    let d = dir("part_order_keep");
    let job = d.join("plate.snjob");
    let jp = job.to_str().unwrap();
    let lib = d.join("library");
    crate::library::create(&lib).unwrap();
    let ctx = || {
        let mut c = Ctx::builtin();
        c.library_dir = lib.clone();
        c
    };
    let mut s = Session::new(ctx());
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": contour_plate(&d).to_str().unwrap(), "qty": 1, "name": "DEMO-001"}));
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    let program = |s: &mut Session| call(s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let code = program(&mut s);
    assert!(!std::fs::read_to_string(&job).unwrap().contains("hand_order"), "no order set by hand, nothing written for it");
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": "3, 1"}));
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": "2"}));
    let set = (vec![3, 1, 2, 4], vec![3, 1, 2]);

    // The job reopened from its file keeps the order, command by command:
    // undo in a new run takes back the last one.
    let mut s = Session::new(ctx());
    call(&mut s, "info", Some(jp), json!({}));
    assert_eq!(part_cut_order(&mut s, 1), set);
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "undo"}));
    assert_eq!(part_cut_order(&mut s, 1), (vec![3, 1, 2, 4], vec![3, 1]));
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": "2"}));
    // A product saved to the library and used in a new job keeps it.
    call(&mut s, "library", None, json!({"mode": "save-part", "parts": "1"}));
    let job2 = d.join("other.snjob");
    call(&mut s, "new", Some(job2.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "library", None, json!({"mode": "add", "name": "DEMO-001", "qty": 2}));
    assert_eq!(part_cut_order(&mut s, 1), set);

    // A job saved before cut orders (no order in its file) opens with none,
    // and writes the same program.
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    v["parts"][0]["custom"].as_object_mut().unwrap().remove("hand_order").expect("the order was saved with the part");
    std::fs::write(&job, serde_json::to_string(&v).unwrap()).unwrap();
    let mut s = Session::new(ctx());
    call(&mut s, "info", Some(jp), json!({}));
    assert_eq!(part_cut_order(&mut s, 1), (vec![1, 2, 3, 4], vec![]));
    assert_eq!(program(&mut s), code);
    // So does a product saved before.
    let products = d.join("library").join("Products");
    let file = walk(&products).into_iter().find(|p| p.extension().is_some_and(|e| e == "json")).expect("the product's file");
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    v["part"]["custom"].as_object_mut().unwrap().remove("hand_order").expect("the order was saved with the product");
    std::fs::write(&file, serde_json::to_string(&v).unwrap()).unwrap();
    call(&mut s, "library", None, json!({"mode": "add", "name": "DEMO-001", "qty": 1}));
    assert_eq!(part_cut_order(&mut s, 2), (vec![1, 2, 3, 4], vec![]));
    let _ = std::fs::remove_dir_all(&d);
}

/// Every file under `dir`.
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { out.extend(walk(&p)) } else { out.push(p) }
    }
    out
}

#[test]
fn odd_cut_order_commands_are_refused_or_change_nothing() {
    let d = dir("part_order_odd");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": contour_plate(&d).to_str().unwrap(), "qty": 1}));
    let order = |args: Value| {
        let mut a = args;
        a["part"] = json!(1);
        a
    };
    // Numbers the part doesn't have, none at all, or no mode it knows.
    for c in ["7", "0", "2, 9", "1-7"] {
        let e = err(&mut s, "part-cut-order", order(json!({"mode": "add", "contours": c})));
        assert!(e.contains("6 contours") && e.contains("part-info"), "{c}: {e}");
    }
    for c in ["", " , ", "two"] {
        let e = err(&mut s, "part-cut-order", order(json!({"mode": "add", "contours": c})));
        assert!(e.contains("contour"), "{c:?}: {e}");
    }
    assert!(err(&mut s, "part-cut-order", order(json!({"mode": "add"}))).contains("contours"));
    assert!(err(&mut s, "part-cut-order", order(json!({"mode": "all-quality"}))).contains("quality"));
    let e = err(&mut s, "part-cut-order", order(json!({"mode": "reverse"})));
    assert!(e.contains("add, all-marks, all-cut, all-quality, undo or clear"), "{e}");
    // The open lines (a bend line and a no-cut line) have no place.
    let e = err(&mut s, "part-cut-order", order(json!({"mode": "add", "contours": "5"})));
    assert!(e.contains("Contour 5 is set to Bend line"), "{e}");
    assert_eq!(part_cut_order(&mut s, 1), (vec![1, 2, 3, 4], vec![]), "nothing changed");
    // A range runs the way it is written.
    call(&mut s, "part-cut-order", None, order(json!({"mode": "add", "contours": "3-1"})));
    assert_eq!(part_cut_order(&mut s, 1), (vec![3, 2, 1, 4], vec![3, 2, 1]));

    // A part with only an outline: the outline is its whole order.
    let sq = d.join("DEMO-SQUARE.dxf");
    std::fs::write(&sq, format!("0\nSECTION\n2\nENTITIES\n{DEMO_SQUARE}0\nENDSEC\n0\nEOF\n")).unwrap();
    call(&mut s, "import-drawing", None, json!({"path": sq.to_str().unwrap(), "qty": 1}));
    assert_eq!(part_cut_order(&mut s, 2), (vec![1], vec![]));
    assert!(err(&mut s, "part-cut-order", json!({"part": 2, "mode": "all-marks"})).contains("no marks"));
    call(&mut s, "part-cut-order", None, json!({"part": 2, "mode": "all-cut"}));
    assert_eq!(part_cut_order(&mut s, 2), (vec![1], vec![1]));
    call(&mut s, "part-cut-order", None, json!({"part": 2, "mode": "undo"}));
    assert_eq!(part_cut_order(&mut s, 2), (vec![1], vec![]));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_part_saved_before_contour_states_takes_an_order_and_keeps_its_program() {
    let _drawn = holes_as_drawn();
    let d = dir("part_order_old");
    let job = d.join("plate.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": plate_with_five_holes(&d).to_str().unwrap(), "qty": 1, "layers": "MARK=mark"}));
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    // Saved before contour states: no contour list, only its outline, holes and marks.
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    v["parts"][0]["custom"].as_object_mut().unwrap().remove("contours");
    std::fs::write(&job, serde_json::to_string(&v).unwrap()).unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "info", Some(jp), json!({}));
    let program = |s: &mut Session| call(s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let code = program(&mut s);
    // Its holes, the outline, its marking line: the mark first, as today.
    assert_eq!(part_cut_order(&mut s, 1), (vec![7, 1, 2, 3, 4, 5, 6], vec![]));
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": "5, 3"}));
    assert_eq!(part_cut_order(&mut s, 1), (vec![5, 3, 7, 1, 2, 4, 6], vec![5, 3]));
    // Ordering doesn't remake its outline, holes or marks: cleared again, the
    // program is the one it had.
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "clear"}));
    assert_eq!(program(&mut s), code);
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    assert!(v["parts"][0]["custom"].get("contours").is_none(), "its contours weren't written");
    let _ = std::fs::remove_dir_all(&d);
}

/// LB5, LB6: an agent's Library saves record its user marked as an agent,
/// and `library list` says who saved each record and when, the window's
/// saves and records from before included.
#[test]
fn an_agents_library_saves_say_agent_and_the_list_says_who_and_when() {
    let d = dir("saved_by_agent");
    let clock = Clock::at(1_794_216_000); // 2026-11-09 09:20 UTC
    let mut ctx = stock_ctx(&d);
    ctx.who = Who::new("sam", "PROG-2").as_agent();
    ctx.clock = clock.clone();
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    let jp = d.join("DEMO-001 frames.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 2, "name": "DEMO-P1"}));
    call(&mut s, "library", None, json!({"mode": "save-job"}));
    clock.advance(std::time::Duration::from_secs(5 * 60));
    call(&mut s, "library", None, json!({"mode": "save-part", "folder": "Acme"}));
    // Kim saved a job in the window on PROG-1.
    clock.advance(std::time::Duration::from_secs(60));
    let spec = jobfile::load(&jp).unwrap().spec;
    crate::library::Library::open(&lib, &Who::new("kim", "PROG-1"), &clock).unwrap().save_job(&JobFile::new_job("DEMO-002 brackets", spec), crate::library::SaveTo::New).unwrap();
    let l = call(&mut s, "library", None, json!({"mode": "list"}));
    let row = |name: &str| l["data"].as_array().unwrap().iter().find(|r| r["name"] == name).cloned().unwrap_or_else(|| panic!("{name} isn't listed: {l}"));
    let (job, part, window) = (row("DEMO-001 frames"), row("DEMO-P1"), row("DEMO-002 brackets"));
    assert_eq!((job["saved_by"].as_str(), job["saved_at"].as_str()), (Some("sam on PROG-2 (agent)"), Some("2026-11-09 09:20")), "{job}");
    assert_eq!((part["saved_by"].as_str(), part["saved_at"].as_str()), (Some("sam on PROG-2 (agent)"), Some("2026-11-09 09:25")), "{part}");
    assert_eq!((window["saved_by"].as_str(), window["saved_at"].as_str()), (Some("kim on PROG-1"), Some("2026-11-09 09:26")), "{window}");
    // The record itself says so too.
    let rec = crate::library::Library::open(&lib, &Who::new("kim", "PROG-1"), &clock).unwrap().load_job(job["id"].as_u64().unwrap()).unwrap();
    assert_eq!(rec.saved.map(|s| s.by.label()).as_deref(), Some("sam on PROG-2 (agent)"));
    let _ = std::fs::remove_dir_all(&d);
}

/// LB7, LB10: an agent opens library job DEMO-7 into its job file and saves
/// it twice: one record. Once the window saved it since the agent read it,
/// the agent's save is refused with who, when and what to do instead; save
/// it as a copy, or open it again to take theirs.
#[test]
fn an_agent_saves_its_library_job_over_its_record_unless_someone_saved_it_since() {
    use crate::library::{Library, SaveTo};
    let d = dir("agent_changed_since");
    let clock = Clock::at(1_794_216_000); // 2026-11-09 09:20 UTC
    let mut ctx = stock_ctx(&d);
    ctx.who = Who::new("sam", "PROG-2").as_agent();
    ctx.clock = clock.clone();
    let window = Library::open(&ctx.library_dir, &Who::new("kim", "PROG-1"), &clock).unwrap();
    let mut s = Session::new(ctx);
    let jp = d.join("DEMO-7.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    let spec = jobfile::load(&jp).unwrap().spec;
    let id = window.save_job(&JobFile::new_job("DEMO-7", spec), SaveTo::New).unwrap().id;
    // The agent opens it, adds a part and saves, twice: one record.
    let r = call(&mut s, "library", None, json!({"mode": "open", "name": "DEMO-7"}));
    assert!(r["message"].as_str().unwrap().contains("DEMO-7"), "{r}");
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 2, "name": "DEMO-P1"}));
    let r = call(&mut s, "library", None, json!({"mode": "save-job"}));
    assert_eq!(r["data"]["id"].as_u64(), Some(id), "{r}");
    clock.advance(std::time::Duration::from_secs(60));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 1, "name": "DEMO-P2"}));
    let r = call(&mut s, "library", None, json!({"mode": "save-job"}));
    assert_eq!(r["data"]["id"].as_u64(), Some(id), "{r}");
    let jobs = |s: &mut Session| {
        let l = call(s, "library", None, json!({"mode": "list"}));
        let mut v: Vec<String> = l["data"].as_array().unwrap().iter().filter(|r| r["kind"] == "job").map(|r| format!("{} ({})", r["name"].as_str().unwrap(), r["saved_by"].as_str().unwrap_or(""))).collect();
        v.sort();
        v
    };
    assert_eq!(jobs(&mut s), ["DEMO-7 (sam on PROG-2 (agent))"]);
    // Kim saves it in the window; the agent changes its copy and saves.
    clock.advance(std::time::Duration::from_secs(10 * 60));
    let mut theirs = window.load_job(id).unwrap();
    theirs.week = "W12".into();
    window.save_job(&theirs, SaveTo::Read(theirs.library.unwrap())).unwrap();
    let record = std::fs::read(window.path(crate::library::Kind::Job, id)).unwrap();
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100, "qty": 1, "name": "DEMO-P3"}));
    let e = err(&mut s, "library", json!({"mode": "save-job"}));
    assert!(e.contains("kim on PROG-1 at 2026-11-09 09:31") && e.contains("Nothing was saved"), "{e}");
    assert!(e.contains(&format!("mode=open id={id}")) && e.contains("copy=true"), "{e}");
    assert_eq!(std::fs::read(window.path(crate::library::Kind::Job, id)).unwrap(), record, "a refused save wrote the record");
    // Saved as a copy: a new job under a free name; theirs stays.
    let r = call(&mut s, "library", None, json!({"mode": "save-job", "copy": true}));
    let copy = r["data"]["id"].as_u64().unwrap();
    assert_ne!(copy, id);
    assert_eq!(jobfile::load(&jp).unwrap().name, "DEMO-7 (1)");
    assert_eq!(jobs(&mut s), ["DEMO-7 (1) (sam on PROG-2 (agent))", "DEMO-7 (kim on PROG-1)"]);
    assert_eq!(std::fs::read(window.path(crate::library::Kind::Job, id)).unwrap(), record);
    // A job file holding stock it booked isn't replaced: that stock would be
    // left taken with no job.
    let mut booked = jobfile::load(&jp).unwrap();
    booked.booked = true;
    booked.held.insert("S1".into(), 1);
    jobfile::save(&jp, &booked).unwrap();
    let e = err(&mut s, "library", json!({"mode": "open", "id": id}));
    assert!(e.contains("1 sheet(s)") && e.contains("stock-book mode=release"), "{e}");
    booked.held.clear();
    jobfile::save(&jp, &booked).unwrap();
    // Opened again, the job file is theirs, and saves over their record.
    call(&mut s, "library", None, json!({"mode": "open", "id": id}));
    let j = jobfile::load(&jp).unwrap();
    assert_eq!((j.name.as_str(), j.week.as_str(), j.parts.len()), ("DEMO-7", "W12", 2));
    assert_eq!(call(&mut s, "library", None, json!({"mode": "save-job"}))["data"]["id"].as_u64(), Some(id));
    let _ = std::fs::remove_dir_all(&d);
}

/// LB10: an agent's job file that is a library job isn't booked with
/// stock-book: its sheets are booked when it's saved into the Library. Booked
/// here too, a refused save would leave them taken twice. status still
/// answers.
#[test]
fn an_agent_cant_book_stock_on_a_job_file_opened_from_the_library() {
    let d = dir("agent_library_no_booking");
    let mut ctx = stock_ctx(&d);
    ctx.who = Who::new("sam", "PROG-2").as_agent();
    let stock = crate::stock::Stock::file(&ctx.library_dir);
    let mut s = Session::new(ctx);
    let first = d.join("DEMO-7.snjob");
    call(&mut s, "new", Some(first.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "S1", "w": 2000, "h": 1000, "thickness": 3, "qty": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 12, "name": "DEMO-P1"}));
    call(&mut s, "nest", None, json!({}));
    let id = call(&mut s, "library", None, json!({"mode": "save-job"}))["data"]["id"].as_u64().unwrap();
    // Another job file opens DEMO-7 from the Library.
    let opened = d.join("DEMO-7-agent.snjob");
    call(&mut s, "new", Some(opened.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "library", None, json!({"mode": "open", "id": id}));
    let before = std::fs::read(&stock).unwrap();
    let e = err(&mut s, "stock-book", json!({"mode": "book"}));
    assert!(e.contains("DEMO-7") && e.contains("booked when it's saved into the Library"), "{e}");
    assert_eq!(std::fs::read(&stock).unwrap(), before, "a refused booking changed the stock");
    let e = err(&mut s, "stock-book", json!({"mode": "release"}));
    assert!(e.contains("booked when it's saved into the Library"), "{e}");
    assert_eq!(std::fs::read(&stock).unwrap(), before);
    assert!(!jobfile::load(&opened).unwrap().booked);
    // status still says what booking would take.
    let st = call(&mut s, "stock-book", None, json!({"mode": "status"}));
    assert_eq!(st["data"]["booked"], false, "{st}");
    assert!(st["data"]["would_take"]["S1"].as_u64().unwrap() > 0, "{st}");
    // The job file that saved it into the Library is that library job too.
    let e = match s.call("stock-book", Some(first.to_str().unwrap()), &json!({"mode": "book"})) {
        Ok(r) => panic!("booking the saved job file should be refused, gave {}", r.json),
        Err(e) => e,
    };
    assert!(e.contains("booked when it's saved into the Library"), "{e}");
    assert_eq!(std::fs::read(&stock).unwrap(), before);
    let _ = std::fs::remove_dir_all(&d);
}

/// LB10: an agent books its job file (1 sheet), then saves it into the
/// Library: the save takes nothing twice, the record keeps that booking and
/// the job file stops following the stock. Someone saves the job in the window, the agent's change nests
/// it on 3 sheets and its save is refused: the stock still holds out only
/// the 1 sheet the record holds, and the agent can take theirs.
#[test]
fn a_job_file_booked_before_its_save_into_the_library_leaves_the_stock_to_the_record() {
    use crate::library::{Library, SaveTo};
    let d = dir("agent_booked_then_saved");
    let clock = Clock::at(1_794_216_000); // 2026-11-09 09:20 UTC
    let mut ctx = stock_ctx(&d);
    ctx.who = Who::new("sam", "PROG-2").as_agent();
    ctx.clock = clock.clone();
    let lib = ctx.library_dir.clone();
    let window = Library::open(&lib, &Who::new("kim", "PROG-1"), &clock).unwrap();
    let mut s = Session::new(ctx);
    let jp = d.join("DEMO-7.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "S1", "w": 2000, "h": 1000, "thickness": 3, "qty": 5}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 4, "name": "DEMO-P1"}));
    call(&mut s, "nest", None, json!({}));
    call(&mut s, "stock-book", None, json!({"mode": "book"}));
    let in_stock = || crate::stock::Stock::load(&lib).unwrap().get("S1").unwrap().qty;
    assert_eq!(in_stock(), 4, "booking takes the 1 sheet");
    // Saved into the Library: the record keeps the booking, the job file
    // no longer follows the stock.
    let r = call(&mut s, "library", None, json!({"mode": "save-job"}));
    let id = r["data"]["id"].as_u64().unwrap();
    assert!(r["message"].as_str().unwrap().contains("The record now holds the stock this job file booked"), "{r}");
    assert_eq!(in_stock(), 4, "the save took the booked sheet again");
    assert_eq!(window.load_job(id).unwrap().held.get("S1"), Some(&1));
    assert!(!jobfile::load(&jp).unwrap().booked);
    // Kim saves DEMO-7 in the window; the agent's change nests it on 3
    // sheets, and its save is refused.
    clock.advance(std::time::Duration::from_secs(10 * 60));
    let mut theirs = window.load_job(id).unwrap();
    theirs.week = "W12".into();
    window.save_job(&theirs, SaveTo::Read(theirs.library.unwrap())).unwrap();
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 1900, "h": 900, "qty": 2, "name": "DEMO-P2"}));
    call(&mut s, "nest", None, json!({}));
    assert_eq!(jobfile::load(&jp).unwrap().formats.iter().map(|f| f.runs()).sum::<usize>(), 3, "3 sheets, the 2 equal ones as one cut twice (SR13)");
    let e = err(&mut s, "library", json!({"mode": "save-job"}));
    assert!(e.contains("kim on PROG-1") && e.contains("Nothing was saved"), "{e}");
    // The stock matches the record: 1 sheet out, not 3.
    let held = window.load_job(id).unwrap().held;
    assert_eq!(held.get("S1"), Some(&1));
    assert_eq!(in_stock(), 4, "the stock holds out more sheets than the record");
    // The agent takes theirs; the stock still matches.
    call(&mut s, "library", None, json!({"mode": "open", "id": id}));
    assert_eq!(jobfile::load(&jp).unwrap().week, "W12");
    assert_eq!(in_stock(), 4);
    let _ = std::fs::remove_dir_all(&d);
}

/// LB8, LB10, AGT-9: an agent's save-job books the stock as the window's
/// save does. The first save takes the nested sheet and stores the remnant
/// under its automatic name; saving again unchanged takes nothing; re-nested
/// on 3 sheets, the next save takes only the 2 more. A save refused because
/// someone saved the job since takes nothing. A copy takes its own sheets.
#[test]
fn an_agents_save_job_books_the_stock_as_the_windows_save_does() {
    use crate::library::{Library, SaveTo};
    let d = dir("agent_save_job_books");
    let clock = Clock::at(1_794_216_000); // 2026-11-09 09:20 UTC
    let mut ctx = stock_ctx(&d);
    ctx.who = Who::new("sam", "PROG-2").as_agent();
    ctx.clock = clock.clone();
    ctx.cfg.stock.remnants_on_save = true;
    let lib = ctx.library_dir.clone();
    let stock = crate::stock::Stock::file(&lib);
    let window = Library::open(&lib, &Who::new("kim", "PROG-1"), &clock).unwrap();
    let mut s = Session::new(ctx);
    let jp = d.join("DEMO-8.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "S1", "w": 2000, "h": 1000, "thickness": 3, "qty": 10}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 4, "name": "DEMO-P1"}));
    call(&mut s, "nest", None, json!({}));
    call(&mut s, "remnant", None, json!({"mode": "auto", "sheet": 1}));
    let in_stock = || crate::stock::Stock::load(&lib).unwrap().get("S1").unwrap().qty;
    let remnants = || crate::stock::Stock::load(&lib).unwrap().items.iter().filter(|x| x.kind.is_remnant()).map(|x| x.reference.clone()).collect::<Vec<_>>();
    assert_eq!(in_stock(), 10, "nesting alone took a sheet");

    // The first save takes the sheet and stores the remnant, named S1-<n>.
    let r = call(&mut s, "library", None, json!({"mode": "save-job"}));
    let id = r["data"]["id"].as_u64().unwrap();
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("Stock booked:") && m.contains("remnant(s) put in stock"), "{r}");
    assert_eq!(in_stock(), 9, "{r}");
    let rem = remnants();
    assert!(!rem.is_empty() && rem.iter().all(|r| r.starts_with("S1-")), "{rem:?}");
    let rec = window.load_job(id).unwrap();
    assert_eq!(rec.held.get("S1"), Some(&1));
    assert_eq!(rec.formats[0].made, rem, "the record holds the remnants it stored");
    let j = jobfile::load(&jp).unwrap();
    assert!(!j.booked && j.held.get("S1") == Some(&1), "the job file holds what its record holds");
    // Undo can't step back past the save to a file that holds none of the
    // sheets its record holds (stock-book would take them again).
    assert!(m.contains("Undo can't go back past this save"), "{r}");
    let e = err(&mut s, "undo", json!({}));
    assert!(e.contains("Nothing to undo"), "{e}");
    let j = jobfile::load(&jp).unwrap();
    assert!(j.library.is_some() && j.held.get("S1") == Some(&1));
    assert_eq!(in_stock(), 9);

    // Unchanged, saved again: nothing more taken.
    let r = call(&mut s, "library", None, json!({"mode": "save-job"}));
    assert!(r["message"].as_str().unwrap().contains("Stock: it already matches the job."), "{r}");
    assert_eq!((in_stock(), remnants()), (9, rem.clone()));

    // Re-nested on 3 sheets: the save takes the 2 more, not 3 again.
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 1900, "h": 900, "qty": 2, "name": "DEMO-P2"}));
    call(&mut s, "nest", None, json!({}));
    assert_eq!(jobfile::load(&jp).unwrap().formats.iter().map(|f| f.runs()).sum::<usize>(), 3, "3 sheets, the 2 equal ones as one cut twice (SR13)");
    assert_eq!(in_stock(), 9, "a change to a library job file booked by itself");
    let r = call(&mut s, "library", None, json!({"mode": "save-job"}));
    assert!(r["message"].as_str().unwrap().contains("Stock booked:"), "{r}");
    assert_eq!(in_stock(), 7, "{r}");
    assert_eq!(window.load_job(id).unwrap().held.get("S1"), Some(&3));

    // Kim saves the job in the window; the agent's next save is refused and
    // changes nothing in the stock.
    clock.advance(std::time::Duration::from_secs(10 * 60));
    let mut theirs = window.load_job(id).unwrap();
    theirs.week = "W12".into();
    window.save_job(&theirs, SaveTo::Read(theirs.library.unwrap())).unwrap();
    call(&mut s, "remove-part", None, json!({"part": 2}));
    call(&mut s, "nest", None, json!({}));
    let before = std::fs::read(&stock).unwrap();
    let e = err(&mut s, "library", json!({"mode": "save-job"}));
    assert!(e.contains("kim on PROG-1") && e.contains("Nothing was saved and nothing taken from stock"), "{e}");
    assert_eq!(std::fs::read(&stock).unwrap(), before, "a refused save changed the stock");
    assert_eq!(window.load_job(id).unwrap().held.get("S1"), Some(&3));

    // A copy holds none of the original's stock and takes its own sheet
    // (nested again on 1 sheet: S1 or the remnant).
    let all = || crate::stock::Stock::load(&lib).unwrap().items.iter().map(|x| x.qty).sum::<i32>();
    let before = all();
    let r = call(&mut s, "library", None, json!({"mode": "save-job", "copy": true}));
    let copy = r["data"]["id"].as_u64().unwrap();
    assert_ne!(copy, id);
    assert_eq!(window.load_job(copy).unwrap().held.values().sum::<i32>(), 1, "{r}");
    assert_eq!(all(), before - 1, "{r}");
    assert_eq!(window.load_job(id).unwrap().held.get("S1"), Some(&3), "the original keeps its own");
    let _ = std::fs::remove_dir_all(&d);
}

/// LB17, AGT-10: an agent deletes a library part and a library job, as the
/// window's 🗑 does. The stock is left as it is, as in the window; the job
/// file that was the job is one no longer. A job in use is refused, naming
/// who and since when, and stays.
#[test]
fn an_agent_deletes_library_records_but_not_a_job_in_use() {
    use crate::engine::inuse;
    use crate::library::{Kind, Library};
    let d = dir("agent_library_delete");
    let clock = Clock::at(1_794_215_640); // 2026-11-09 09:14 UTC
    let mut ctx = stock_ctx(&d);
    ctx.who = Who::new("sam", "PROG-1").as_agent();
    ctx.clock = clock.clone();
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    let jp = d.join("DEMO-9.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "rename", None, json!({"name": "DEMO-9"}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "S1", "w": 2000, "h": 1000, "thickness": 3, "qty": 5}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 2, "name": "DEMO-P1"}));
    call(&mut s, "nest", None, json!({}));
    call(&mut s, "library", None, json!({"mode": "save-part", "parts": "1"}));
    let id = call(&mut s, "library", None, json!({"mode": "save-job"}))["data"]["id"].as_u64().unwrap();
    let names = |s: &mut Session| call(s, "library", None, json!({"mode": "list"}))["data"].as_array().unwrap().iter().map(|r| (r["kind"].as_str().unwrap().to_string(), r["name"].as_str().unwrap().to_string())).collect::<Vec<_>>();
    assert_eq!(names(&mut s).len(), 2);
    let in_stock = || crate::stock::Stock::load(&lib).unwrap().get("S1").unwrap().qty;
    assert_eq!(in_stock(), 4);

    // What to delete must be said.
    let e = err(&mut s, "library", json!({"mode": "delete", "name": "DEMO-9"}));
    assert!(e.contains("kind=job or kind=part"), "{e}");
    let e = err(&mut s, "library", json!({"mode": "delete", "kind": "part", "name": "DEMO-NONE"}));
    assert!(e.contains("no library part is called 'DEMO-NONE'") && e.contains("Nothing was deleted"), "{e}");

    // The part, by name. The job file isn't that record, so it's left as
    // it is (not saved again, nor booked).
    let file = std::fs::metadata(&jp).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    let r = call(&mut s, "library", None, json!({"mode": "delete", "kind": "part", "name": "DEMO-P1"}));
    assert!(r["message"].as_str().unwrap().starts_with("Deleted library part 'DEMO-P1'"), "{r}");
    assert_eq!(std::fs::metadata(&jp).unwrap().modified().unwrap(), file, "deleting another record saved the job file");
    assert_eq!(names(&mut s), vec![("job".to_string(), "DEMO-9".to_string())]);

    // Sam has the job open in the window on PROG-2: refused, naming them.
    let window = Library::open(&lib, &Who::new("Sam", "PROG-2"), &clock).unwrap();
    inuse::take(&window, id, "DEMO-9").unwrap();
    clock.advance(std::time::Duration::from_secs(60));
    let e = err(&mut s, "library", json!({"mode": "delete", "kind": "job", "id": id}));
    assert!(e.contains("DEMO-9 is in use by Sam on PROG-2 since 09:14") && e.contains("Nothing was deleted"), "{e}");
    assert!(window.path(Kind::Job, id).exists());
    assert_eq!(names(&mut s).len(), 1);

    // Free again: deleted. The stock is as it was, and the job file is a
    // library job no longer.
    inuse::release(&window, &[id]).unwrap();
    let r = call(&mut s, "library", None, json!({"mode": "delete", "kind": "job", "id": id}));
    let m = r["message"].as_str().unwrap();
    assert!(m.starts_with("Deleted library job 'DEMO-9'") && m.contains("the 1 sheet(s) it took (S1 ×1) stay taken"), "{r}");
    assert!(names(&mut s).is_empty());
    assert!(!window.path(Kind::Job, id).exists());
    assert_eq!(in_stock(), 4);
    let j = jobfile::load(&jp).unwrap();
    assert!(j.library.is_none() && j.held.get("S1") == Some(&1), "{:?}", j.library);
    // Saved again, it's a new record that takes nothing twice.
    let r = call(&mut s, "library", None, json!({"mode": "save-job"}));
    assert_ne!(r["data"]["id"].as_u64().unwrap(), id);
    assert_eq!(in_stock(), 4, "{r}");
    let _ = std::fs::remove_dir_all(&d);
}

/// LIB-5: a library job whose file can't be removed isn't deleted: the
/// refusal says so before the list is touched, and a Rescan keeps it.
#[cfg(unix)]
#[test]
fn a_library_job_whose_file_cant_be_removed_is_not_said_deleted() {
    use crate::library::{Kind, Library};
    use std::os::unix::fs::PermissionsExt;
    let d = dir("agent_delete_cant_remove");
    let mut ctx = stock_ctx(&d);
    ctx.who = Who::new("sam", "PROG-1").as_agent();
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    let jp = d.join("DEMO-001.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "rename", None, json!({"name": "DEMO-001"}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "name": "DEMO-P1"}));
    let id = call(&mut s, "library", None, json!({"mode": "save-job"}))["data"]["id"].as_u64().unwrap();
    let window = Library::open(&lib, &Who::new("kim", "PROG-2"), &Clock::pc()).unwrap();
    let jobs = window.path(Kind::Job, id).parent().unwrap().to_path_buf();
    std::fs::set_permissions(&jobs, std::fs::Permissions::from_mode(0o555)).unwrap();
    let r = s.call("library", None, &json!({"mode": "delete", "kind": "job", "id": id}));
    std::fs::set_permissions(&jobs, std::fs::Permissions::from_mode(0o755)).unwrap();
    // Run as root, the folder can still be written: nothing to show then.
    if window.path(Kind::Job, id).exists() {
        let Err(e) = r else { panic!("said deleted while its file is still there") };
        assert!(e.contains("Nothing was deleted"), "{e}");
        assert_eq!(window.entries().iter().filter(|e| e.kind == Kind::Job).count(), 1, "{e}");
        assert_eq!(window.rescan().iter().filter(|e| e.kind == Kind::Job).count(), 1, "{e}");
    }
    // Once it can be removed, it is, and a Rescan doesn't bring it back.
    call(&mut s, "library", None, json!({"mode": "delete", "kind": "job", "id": id}));
    assert!(!window.path(Kind::Job, id).exists());
    assert!(window.rescan().iter().all(|e| e.kind != Kind::Job));
    let _ = std::fs::remove_dir_all(&d);
}

/// LIB-3: save-part over many parts keeps the write lock renewed between
/// parts, so a slow share doesn't run it out; and when a later part fails,
/// the job keeps the records of the parts saved before it, the reply names
/// which were saved and which weren't, and saving again isn't refused.
#[test]
fn save_part_over_many_parts_keeps_what_was_saved_when_a_later_one_fails() {
    let d = dir("agent_save_part_partial");
    let ctx = stock_ctx(&d);
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    let jp = d.join("DEMO-001.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    for n in ["DEMO-P1", "DEMO-P2", "DEMO-P3"] {
        call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "name": n}));
    }
    // Each part takes 25 s to write: the lock is renewed between parts.
    crate::shared::hooks::set(|step| {
        if step == "record written" {
            crate::shared::play_time(std::time::Duration::from_secs(25));
        }
    });
    let r = s.call("library", None, &json!({"mode": "save-part", "parts": "1,2,3"}));
    crate::shared::hooks::clear();
    let r = r.map(|r| r.json["message"].as_str().unwrap_or_default().to_string()).unwrap_or_else(|e| e);
    assert!(r.starts_with("Saved 3 parts into the library"), "{r}");

    // A fourth and fifth: the fifth can't be written (the part folder
    // turned read-only).
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for n in ["DEMO-P4", "DEMO-P5"] {
            call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "name": n}));
        }
        let parts = crate::library::Library::at(&lib, &Who::new("kim", "PROG-2"), &Clock::pc()).path(crate::library::Kind::Product, 1).parent().unwrap().to_path_buf();
        let ro = parts.clone();
        let mut seen = 0;
        crate::shared::hooks::set(move |step| {
            if step == "revision checked" {
                seen += 1;
                if seen == 2 {
                    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
                }
            }
        });
        let r = s.call("library", None, &json!({"mode": "save-part", "parts": "4,5"}));
        crate::shared::hooks::clear();
        std::fs::set_permissions(&parts, std::fs::Permissions::from_mode(0o755)).unwrap();
        let m = match r {
            Ok(r) => r.json["message"].as_str().unwrap_or_default().to_string(),
            Err(e) => panic!("the saved part was reported as not saved: {e}"),
        };
        // Run as root, the folder can still be written: both are saved.
        if !m.starts_with("Saved 2 parts") {
            assert!(m.contains("Saved 'DEMO-P4'") && m.contains("Not saved: 'DEMO-P5'") && m.contains("parts=5"), "{m}");
            let j = jobfile::load(&jp).unwrap();
            assert!(j.library_parts.contains_key("DEMO-P4") && !j.library_parts.contains_key("DEMO-P5"), "{:?}", j.library_parts);
            // Saving again: DEMO-P4 over its own record, DEMO-P5 new.
            let r = call(&mut s, "library", None, json!({"mode": "save-part", "parts": "4,5"}));
            assert!(r["message"].as_str().unwrap().starts_with("Saved 2 parts into the library"), "{r}");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// LB10, LB13: a save-job whose record can't be written fails, but the job
/// file keeps what it booked; undo can't step back past it, and saving again
/// takes nothing twice.
#[cfg(unix)]
#[test]
fn an_agents_save_job_that_cannot_write_its_record_fails_and_keeps_its_booking() {
    use crate::library::{Kind, Library};
    use std::os::unix::fs::PermissionsExt;
    let d = dir("agent_save_job_write_fails");
    let clock = Clock::at(1_794_216_000);
    let mut ctx = stock_ctx(&d);
    ctx.who = Who::new("sam", "PROG-2").as_agent();
    ctx.clock = clock.clone();
    let lib = ctx.library_dir.clone();
    let window = Library::open(&lib, &Who::new("kim", "PROG-1"), &clock).unwrap();
    let mut s = Session::new(ctx);
    let jp = d.join("DEMO-10.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "S1", "w": 2000, "h": 1000, "thickness": 3, "qty": 10}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 4, "name": "DEMO-P1"}));
    call(&mut s, "nest", None, json!({}));
    let id = call(&mut s, "library", None, json!({"mode": "save-job"}))["data"]["id"].as_u64().unwrap();
    let in_stock = || crate::stock::Stock::load(&lib).unwrap().get("S1").unwrap().qty;
    assert_eq!(in_stock(), 9);
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 1900, "h": 900, "qty": 2, "name": "DEMO-P2"}));
    call(&mut s, "nest", None, json!({}));
    assert_eq!(jobfile::load(&jp).unwrap().formats.iter().map(|f| f.runs()).sum::<usize>(), 3, "3 sheets, the 2 equal ones as one cut twice (SR13)");

    // The jobs folder can't be written: the sheets are booked, the record isn't.
    let jobs = window.path(Kind::Job, id).parent().unwrap().to_path_buf();
    std::fs::set_permissions(&jobs, std::fs::Permissions::from_mode(0o555)).unwrap();
    let e = err(&mut s, "library", json!({"mode": "save-job"}));
    std::fs::set_permissions(&jobs, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(e.contains("Not saved into the library") && e.contains("Undo can't go back past it"), "{e}");
    assert_eq!(in_stock(), 7, "{e}");
    assert_eq!(window.load_job(id).unwrap().held.get("S1"), Some(&1), "the record is as it was");
    assert_eq!(jobfile::load(&jp).unwrap().held.get("S1"), Some(&3), "the job file keeps what was booked");
    let e = err(&mut s, "undo", json!({}));
    assert!(e.contains("Nothing to undo"), "{e}");

    // Saved again: the record is written and nothing more is taken.
    let r = call(&mut s, "library", None, json!({"mode": "save-job"}));
    assert_eq!(in_stock(), 7, "{r}");
    assert_eq!(window.load_job(id).unwrap().held.get("S1"), Some(&3), "{r}");
    let _ = std::fs::remove_dir_all(&d);
}

/// LB7, LB10: an agent's save-part goes through the same check: a library
/// part the window saved since the agent added it is refused with who and
/// when, and nothing is saved.
#[test]
fn an_agents_save_part_is_refused_when_the_library_part_was_saved_since() {
    use crate::library::{Library, SaveTo};
    let d = dir("agent_part_changed_since");
    let clock = Clock::at(1_794_216_000); // 2026-11-09 09:20 UTC
    let mut ctx = stock_ctx(&d);
    ctx.who = Who::new("sam", "PROG-2").as_agent();
    ctx.clock = clock.clone();
    let window = Library::open(&ctx.library_dir, &Who::new("kim", "PROG-1"), &clock).unwrap();
    let mut s = Session::new(ctx);
    let jp = d.join("DEMO-8.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 2, "name": "DEMO-P1"}));
    // Saved by the agent, then saved again: over its own record.
    let first = call(&mut s, "library", None, json!({"mode": "save-part", "folder": "Acme"}))["data"]["ids"][0].as_u64().unwrap();
    let again = call(&mut s, "library", None, json!({"mode": "save-part", "folder": "Acme"}))["data"]["ids"][0].as_u64().unwrap();
    assert_eq!(first, again);
    // Kim saves DEMO-P1 in the window.
    clock.advance(std::time::Duration::from_secs(10 * 60));
    let pf = window.load_product(first).unwrap();
    let mut p = pf.part.clone();
    p.w = 450.0;
    window.save_product(&p, "Acme", pf.material, pf.thickness, SaveTo::Read(crate::library::Record { id: first, revision: pf.revision, restore: 0 })).unwrap();
    let e = err(&mut s, "library", json!({"mode": "save-part", "folder": "Acme"}));
    assert!(e.contains("DEMO-P1") && e.contains("kim on PROG-1 at 2026-11-09 09:30") && e.contains("Nothing was saved"), "{e}");
    assert_eq!(window.load_product(first).unwrap().part.w, 450.0);
    // Theirs added next to the job's own part: two parts of one reference
    // are refused before anything is saved.
    call(&mut s, "library", None, json!({"mode": "add", "id": first}));
    let two = err(&mut s, "library", json!({"mode": "save-part", "folder": "Acme"}));
    assert!(two.contains("Parts 1 and 2 are both 'DEMO-P1'") && two.contains("Nothing was saved"), "{two}");
    assert_eq!(window.load_product(first).unwrap().part.w, 450.0);
    // As the refusal says: the job's part out, theirs in, then it saves.
    assert!(e.contains("remove-part part=1") && e.contains(&format!("library mode=add id={first}")), "{e}");
    call(&mut s, "remove-part", None, json!({"part": 2}));
    call(&mut s, "remove-part", None, json!({"part": 1}));
    call(&mut s, "library", None, json!({"mode": "add", "id": first}));
    call(&mut s, "library", None, json!({"mode": "save-part", "folder": "Acme"}));
    assert_eq!(window.load_product(first).unwrap().part.w, 450.0);
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// The Library's job folders through the agents' `job-folders` (JX10–JX15).
// ---------------------------------------------------------------------------

/// LIB-6: a folder name with / or \ couldn't be reached by its path, so an
/// agent's new or renamed folder is refused, saying which characters.
#[test]
fn agents_folder_names_never_hold_a_slash() {
    let d = dir("job_folders_slash");
    let mut s = Session::new(stock_ctx(&d));
    let e = err(&mut s, "job-folders", json!({"mode": "new", "name": "WO-7/8 Acme"}));
    assert!(e.contains("can't hold / or \\") && e.contains("Pick another name"), "{e}");
    call(&mut s, "job-folders", None, json!({"mode": "new", "name": "WO-7-8 Acme"}));
    let e = err(&mut s, "job-folders", json!({"mode": "rename", "folder": "WO-7-8 Acme", "name": "A\\B"}));
    assert!(e.contains("can't hold / or \\"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

/// LB11 for agents' folders: `job-folders` on a Library that can't be
/// reached is refused naming its folder and saying what to do, as
/// `library save-job` is, and nothing is made.
#[test]
fn agents_job_folders_are_refused_naming_the_folder_while_the_library_cant_be_reached() {
    let d = dir("job_folders_unreachable");
    let mut ctx = Ctx::builtin();
    ctx.library_dir = d.join("Nesting");
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    let said = format!("The Library on {} can't be reached", lib.display());
    for args in [
        json!({"mode": "list"}),
        json!({"mode": "new", "name": "Acme"}),
        json!({"mode": "rename", "folder": "Acme", "name": "Acme Ltd"}),
        json!({"mode": "delete", "folder": "Acme"}),
        json!({"mode": "move", "saved_job": "JOB000001", "to": "Acme"}),
    ] {
        let e = err(&mut s, "job-folders", args.clone());
        assert!(e.contains(&said), "{args}: {e}");
        assert!(e.contains("try again once it can be reached"), "{args} doesn't say what to do: {e}");
        assert!(!lib.exists(), "{args} made the Library folder");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agents_copy_of_a_library_job_goes_into_its_folder() {
    // LB9, LB10, JX15: save-job copy=true files the copy next to the job it
    // was copied from, not by the job's folder name.
    let d = dir("agent_copy_folder");
    let mut s = Session::new(stock_ctx(&d));
    let jp = d.join("frames.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"name": "DEMO-001", "week": "W12"}));
    call(&mut s, "library", None, json!({"mode": "save-job"}));
    call(&mut s, "job-folders", None, json!({"mode": "new", "name": "Acme"}));
    call(&mut s, "job-folders", None, json!({"mode": "new", "folder": "Acme", "name": "2026-11"}));
    call(&mut s, "job-folders", None, json!({"mode": "move", "saved_job": "DEMO-001", "to": "Acme/2026-11"}));
    call(&mut s, "library", None, json!({"mode": "save-job", "copy": true}));
    let l = call(&mut s, "job-folders", None, json!({"mode": "list"}));
    assert_eq!(l["data"]["outline"], json!(["Acme/", "Acme/2026-11/", "Acme/2026-11/DEMO-001", "Acme/2026-11/DEMO-001 (1)", "W12/"]), "{l}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agents_new_library_part_goes_where_its_library_job_is_now() {
    // JX19: a library job moved to another folder since its file was made:
    // its new parts go into the part folder named like where it is now, not
    // by the folder name the file was made with.
    let d = dir("agent_part_follows_job");
    let mut s = Session::new(stock_ctx(&d));
    let jp = d.join("frames.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"name": "DEMO-001", "week": "W12"}));
    call(&mut s, "library", None, json!({"mode": "save-job"}));
    call(&mut s, "job-folders", None, json!({"mode": "new", "name": "Acme"}));
    call(&mut s, "job-folders", None, json!({"mode": "new", "folder": "Acme", "name": "2026-11"}));
    call(&mut s, "job-folders", None, json!({"mode": "move", "saved_job": "DEMO-001", "to": "Acme/2026-11"}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 120, "qty": 4, "name": "DEMO-P1"}));
    let saved = call(&mut s, "library", None, json!({"mode": "save-part", "parts": [1]}));
    assert_eq!(saved["data"]["folders"], json!(["Acme/2026-11"]), "{saved}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agents_copy_of_a_library_job_someone_deleted_goes_by_its_folder_name() {
    // LB9, JX15: the job it was copied from is gone from the Library, so its
    // folder isn't known: the copy goes into the folder its name says.
    let d = dir("agent_copy_deleted");
    let ctx = stock_ctx(&d);
    let lib = crate::library::Library::open(&ctx.library_dir, &Who::new("kim", "PROG-1"), &ctx.clock).unwrap();
    let mut s = Session::new(ctx);
    let jp = d.join("frames.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"name": "DEMO-001", "week": "W12"}));
    let id = call(&mut s, "library", None, json!({"mode": "save-job"}))["data"]["id"].as_u64().unwrap();
    call(&mut s, "job-folders", None, json!({"mode": "new", "name": "Acme"}));
    call(&mut s, "job-folders", None, json!({"mode": "move", "saved_job": "DEMO-001", "to": "Acme"}));
    lib.delete(crate::library::Kind::Job, id).unwrap();
    call(&mut s, "library", None, json!({"mode": "save-job", "copy": true}));
    let l = call(&mut s, "job-folders", None, json!({"mode": "list"}));
    let outline: Vec<String> = serde_json::from_value(l["data"]["outline"].clone()).unwrap();
    assert!(outline.iter().any(|r| r.starts_with("W12/DEMO-001")), "{l}");
    assert!(!outline.iter().any(|r| r.starts_with("Acme/DEMO")) && !outline.iter().any(|r| r.starts_with("DEMO")), "{l}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn agents_make_rename_move_and_delete_job_folders_and_are_told_what_to_do_instead() {
    let d = dir("job_folders");
    let ctx = stock_ctx(&d);
    let mut s = Session::new(ctx);
    let jp = d.join("frames.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"name": "DEMO-001", "week": "W12"}));
    // Saved into the Library, a job goes into the folder named like its week.
    call(&mut s, "library", None, json!({"mode": "save-job"}));
    call(&mut s, "job-folders", None, json!({"mode": "new", "name": "Acme"}));
    let nov = call(&mut s, "job-folders", None, json!({"mode": "new", "folder": "acme", "name": "2026-11"}));
    assert!(nov["message"].as_str().unwrap().contains("Acme/2026-11"), "{nov}");
    // A name taken in the same folder, without case: the original's error 9.
    let e = err(&mut s, "job-folders", json!({"mode": "new", "name": "ACME"}));
    assert!(e.contains("already in the top of the Library") && e.contains("error 9"), "{e}");
    // A saved job, by name, into a folder by its path.
    let moved = call(&mut s, "job-folders", None, json!({"mode": "move", "saved_job": "demo-001", "to": "Acme/2026-11"}));
    assert_eq!(moved["data"]["outline"], json!(["Acme/", "Acme/2026-11/", "Acme/2026-11/DEMO-001", "W12/"]), "{moved}");
    // Refusals say what to do instead.
    let e = err(&mut s, "job-folders", json!({"mode": "delete", "folder": "Acme"}));
    assert!(e.contains("still holds 1 folder") && e.contains("Move or delete what's in it first"), "{e}");
    let e = err(&mut s, "job-folders", json!({"mode": "move", "folder": "Acme", "to": "Acme/2026-11"}));
    assert!(e.contains("can't go into itself or one of its own folders"), "{e}");
    let e = err(&mut s, "job-folders", json!({"mode": "move", "folder": "Beta", "to": "/"}));
    assert!(e.contains("no folder 'Beta'") && e.contains("job-folders mode=list"), "{e}");
    let e = err(&mut s, "job-folders", json!({"mode": "move", "saved_job": "DEMO-404", "to": "/"}));
    assert!(e.contains("JOB000012"), "{e}");
    // Renaming a folder keeps what's in it; an empty one can be deleted.
    call(&mut s, "job-folders", None, json!({"mode": "rename", "folder": "Acme", "name": "Acme Ltd"}));
    call(&mut s, "job-folders", None, json!({"mode": "delete", "folder": "W12"}));
    let l = call(&mut s, "job-folders", None, json!({"mode": "list"}));
    assert_eq!(l["data"]["outline"], json!(["Acme Ltd/", "Acme Ltd/2026-11/", "Acme Ltd/2026-11/DEMO-001"]), "{l}");
    assert_eq!(l["data"]["jobs"][0]["folder"], "Acme Ltd/2026-11", "{l}");
    // By number too, and the job by its reference: to the top.
    let id = l["data"]["folders"][1]["folder"].as_str().unwrap().to_string();
    call(&mut s, "job-folders", None, json!({"mode": "move", "saved_job": "JOB000001", "to": "/"}));
    call(&mut s, "job-folders", None, json!({"mode": "move", "folder": id, "to": "/"}));
    let l = call(&mut s, "job-folders", None, json!({"mode": "list"}));
    assert_eq!(l["data"]["outline"], json!(["2026-11/", "Acme Ltd/", "DEMO-001"]), "{l}");
    // The library listing names a job's folder by its place in the tree.
    call(&mut s, "job-folders", None, json!({"mode": "move", "saved_job": "DEMO-001", "to": "2026-11"}));
    let l = call(&mut s, "library", None, json!({"mode": "list", "find": "2026"}));
    assert_eq!((l["data"][0]["name"].as_str(), l["data"][0]["folder"].as_str()), (Some("DEMO-001"), Some("2026-11")), "{l}");
}

// ---------------------------------------------------------------------------
// The Library's part folders through the agents' `part-folders` (JX18–JX20).
// ---------------------------------------------------------------------------

/// JX19, JX20: an agent's new library parts go into the part folder named
/// like the job's week (or the folder it names), made if missing; `library
/// list` names each part's folder by its path; `part-folders` lists the tree
/// and moves a part, with refusals that say what to do instead.
#[test]
fn agents_list_the_part_folders_and_move_a_library_part() {
    let d = dir("part_folders");
    let mut s = Session::new(stock_ctx(&d));
    let jp = d.join("frames.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"name": "DEMO-001", "week": "Acme"}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 120, "qty": 4, "name": "DEMO-P1"}));
    call(&mut s, "add-shape", None, json!({"shape": "disc", "w": 200, "qty": 2, "name": "DEMO-P2"}));
    // Saved into the Library: filed in the part folder named like the job's week.
    let saved = call(&mut s, "library", None, json!({"mode": "save-part", "parts": [1]}));
    assert!(saved["message"].as_str().unwrap().contains("in part folder 'Acme'"), "{saved}");
    // Or in the folder it names, several levels made.
    let saved = call(&mut s, "library", None, json!({"mode": "save-part", "parts": [2], "folder": "Beta/2026-11"}));
    assert_eq!(saved["data"]["folders"], json!(["Beta/2026-11"]), "{saved}");
    let l = call(&mut s, "part-folders", None, json!({"mode": "list"}));
    assert_eq!(l["data"]["outline"], json!(["Acme/", "Acme/DEMO-P1", "Beta/", "Beta/2026-11/", "Beta/2026-11/DEMO-P2"]), "{l}");
    assert_eq!(l["data"]["parts"][0]["ref"], "SHP000001", "{l}");
    assert_eq!(l["data"]["folders"][0]["parts"], 1, "{l}");
    // The job folders are a tree of their own: none was made.
    let jobs = call(&mut s, "job-folders", None, json!({"mode": "list"}));
    assert_eq!(jobs["data"]["outline"], json!([]), "{jobs}");
    // A part by its name into a folder by its path, then by its reference to the top.
    let moved = call(&mut s, "part-folders", None, json!({"mode": "move", "library_part": "demo-p1", "to": "beta"}));
    assert_eq!(moved["data"]["outline"], json!(["Acme/", "Beta/", "Beta/2026-11/", "Beta/2026-11/DEMO-P2", "Beta/DEMO-P1"]), "{moved}");
    let again = call(&mut s, "part-folders", None, json!({"mode": "move", "library_part": "SHP000001", "to": "Beta"}));
    assert!(again["message"].as_str().unwrap().contains("already in 'Beta': nothing moved"), "{again}");
    // Saving a part over again never moves it.
    call(&mut s, "edit-part", None, json!({"part": 1, "qty": 9}));
    call(&mut s, "library", None, json!({"mode": "save-part", "parts": [1]}));
    // `library list` names a part's folder by its path, and finds by it.
    let found = call(&mut s, "library", None, json!({"mode": "list", "find": "2026-11"}));
    assert_eq!(found["data"].as_array().unwrap().iter().map(|v| (v["name"].as_str().unwrap(), v["folder"].as_str().unwrap())).collect::<Vec<_>>(), [("DEMO-P2", "Beta/2026-11")], "{found}");
    // Refusals say what to do instead.
    let e = err(&mut s, "part-folders", json!({"mode": "delete", "folder": "Beta"}));
    assert!(e.contains("'Beta' still holds 1 part and 1 folder") && e.contains("Move or delete what's in it first"), "{e}");
    let e = err(&mut s, "part-folders", json!({"mode": "move", "library_part": "DEMO-404", "to": "/"}));
    assert!(e.contains("No library part") && e.contains("part-folders mode=list") && e.contains("SHP000012"), "{e}");
    let e = err(&mut s, "part-folders", json!({"mode": "move", "folder": "Gamma", "to": "/"}));
    assert!(e.contains("no folder 'Gamma'") && e.contains("part-folders mode=list"), "{e}");
    let e = err(&mut s, "part-folders", json!({"mode": "new", "name": "ACME"}));
    assert!(e.contains("already in the top of the Library") && e.contains("error 9"), "{e}");
    call(&mut s, "part-folders", None, json!({"mode": "move", "library_part": "SHP000001", "to": "Acme"}));
    let l = call(&mut s, "part-folders", None, json!({"mode": "list"}));
    assert_eq!(l["data"]["outline"], json!(["Acme/", "Acme/DEMO-P1", "Beta/", "Beta/2026-11/", "Beta/2026-11/DEMO-P2"]), "{l}");
    let _ = std::fs::remove_dir_all(&d);
}

/// JX19, LB7: a part saved into the Library stays saved when the part folder
/// tree can't be read afterwards: the agent is told its folder can't be
/// shown, and saving again goes over its own record instead of being refused
/// as someone else's newer save.
#[test]
fn an_agents_saved_part_stays_saved_when_the_part_folders_cant_be_read() {
    let d = dir("part_folders_damaged");
    let ctx = stock_ctx(&d);
    let tree = ctx.library_dir.join(crate::folders::file_name(crate::library::Kind::Product));
    let mut s = Session::new(ctx);
    let jp = d.join("frames.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"name": "DEMO-001", "week": "Acme"}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 120, "qty": 4, "name": "DEMO-P1"}));
    let first = call(&mut s, "library", None, json!({"mode": "save-part", "parts": [1]}))["data"]["ids"][0].as_u64().unwrap();
    std::fs::write(&tree, "{ damaged").unwrap();
    call(&mut s, "edit-part", None, json!({"part": 1, "qty": 9}));
    let saved = call(&mut s, "library", None, json!({"mode": "save-part", "parts": [1]}));
    assert!(saved["message"].as_str().unwrap().contains("part folder can't be shown"), "{saved}");
    assert_eq!(saved["data"]["ids"], json!([first]), "{saved}");
    let again = call(&mut s, "library", None, json!({"mode": "save-part", "parts": [1]}));
    assert_eq!(again["data"]["ids"], json!([first]), "{again}");
    let _ = std::fs::remove_dir_all(&d);
}

/// LB11 for agents' part folders: `part-folders` on a Library that can't be
/// reached is refused naming its folder and saying what to do, and nothing
/// is made.
#[test]
fn agents_part_folders_are_refused_naming_the_folder_while_the_library_cant_be_reached() {
    let d = dir("part_folders_unreachable");
    let mut ctx = Ctx::builtin();
    ctx.library_dir = d.join("Nesting");
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    let said = format!("The Library on {} can't be reached", lib.display());
    for args in [
        json!({"mode": "list"}),
        json!({"mode": "new", "name": "Acme"}),
        json!({"mode": "rename", "folder": "Acme", "name": "Acme Ltd"}),
        json!({"mode": "delete", "folder": "Acme"}),
        json!({"mode": "move", "library_part": "SHP000001", "to": "Acme"}),
    ] {
        let e = err(&mut s, "part-folders", args.clone());
        assert!(e.contains(&said) && e.contains("no part folder was made"), "{args}: {e}");
        assert!(e.contains("try again once it can be reached"), "{args} doesn't say what to do: {e}");
        assert!(!lib.exists(), "{args} made the Library folder");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agent_moves_one_contours_lead_by_hand_and_puts_it_back() {
    let d = dir("lead_edit");
    let job = d.join("plate.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1500, "h": 1000, "material": "steel", "thickness": 5}));
    call(&mut s, "add-shape", None, json!({"shape": "plate-hole", "w": 200, "h": 150, "qty": 3}));
    call(&mut s, "leads", None, json!({"mode": "auto"}));
    // part-info shows each contour's lead as cut (LE1): 1 = the hole, 2 = the outline.
    let info = |s: &mut Session| call(s, "part-info", None, json!({"part": 1}))["data"]["contours"].clone();
    let c = info(&mut s);
    let outline = &c[1]["lead_in"];
    assert!(outline["length_mm"].as_f64().unwrap() > 0.0, "{c}");
    // Its start is a convex corner: the scrap opens 270°, so it can swing round it.
    assert_eq!(outline["angles_deg"], json!([-89.0, 179.0]), "{c}");
    assert_eq!(c[1]["lead_by_hand"], false);

    // Swing the outline's lead-in round the corner and stretch it; shorten the hole's.
    let r = call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 2, "in_length": 10, "in_angle": -45}));
    assert!(r["message"].as_str().unwrap().contains("10 mm at -45°"), "{r}");
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 1, "in_length": 4}));
    let c = info(&mut s);
    assert_eq!((c[1]["lead_in"]["length_mm"].as_f64(), c[1]["lead_in"]["angle_deg"].as_f64(), &c[1]["lead_by_hand"]), (Some(10.0), Some(-45.0), &json!(true)), "{c}");
    assert_eq!(c[0]["lead_in"]["length_mm"].as_f64(), Some(4.0), "{c}");
    let saved = jobfile::load(&job).unwrap().parts[0].tech.unwrap();
    assert_eq!(saved.lead_edits.iter().flatten().count(), 2);

    // Every piece on the sheet takes it, however the nester turned it; one
    // that would reach the sheet's edge or a neighbour is only shortened (LE5).
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let j = jobfile::load(&job).unwrap();
    let plans = j.plans();
    let outlines: Vec<&cnc::Contour> = plans[0].contours.iter().filter(|c| c.contour == 1).collect();
    assert_eq!(outlines.len(), 3);
    for c in outlines {
        let e = lead_ends(c);
        assert!(c.lead_hand, "{e:?}");
        let (l, a) = e.lead_in.unwrap();
        assert!(l > 0.0 && l < 10.0 + 1e-6 && (a + 45.0).abs() < 1e-6, "{e:?}");
    }

    // Refusals say what to do instead.
    assert!(err(&mut s, "lead-edit", json!({"part": 1, "contour": 2, "in_angle": 200})).contains("can lean"));
    assert!(err(&mut s, "lead-edit", json!({"part": 1, "contour": 2, "in_length": 0.4})).contains("at least 1 mm"));
    assert!(err(&mut s, "lead-edit", json!({"part": 1, "contour": 7, "in_length": 5})).contains("isn't one the part cuts"));
    assert!(err(&mut s, "lead-edit", json!({"part": 1, "contour": 2})).contains("in_length"));

    // Back to automatic: one contour, then the rest.
    let r = call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 2, "mode": "reset"}));
    assert!(r["message"].as_str().unwrap().contains("back"), "{r}");
    let c = info(&mut s);
    assert_eq!((&c[1]["lead_by_hand"], &c[0]["lead_by_hand"]), (&json!(false), &json!(true)));
    call(&mut s, "leads", None, json!({"mode": "delete"}));
    assert_eq!(jobfile::load(&job).unwrap().parts[0].tech.unwrap().lead_edits.iter().flatten().count(), 0);
}

#[test]
fn an_agent_puts_leads_on_the_holes_or_the_outline_alone() {
    // LE12: Auto lead-ins and Delete lead-ins on one side of the part.
    let d = dir("lead_scope");
    let job = d.join("plate.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1500, "h": 1000, "material": "steel", "thickness": 5}));
    call(&mut s, "add-shape", None, json!({"shape": "plate-hole", "w": 200, "h": 150, "qty": 2}));
    call(&mut s, "leads", None, json!({"mode": "auto", "type": "line"}));
    // part-info: contour 1 = the hole, 2 = the outline.
    let info = |s: &mut Session| call(s, "part-info", None, json!({"part": 1}))["data"].clone();
    let c = info(&mut s)["contours"].clone();
    let (hole, outline) = (c[0]["lead_in"].clone(), c[1]["lead_in"].clone());
    assert!(hole.is_object() && outline.is_object(), "{c}");

    // Delete on the holes: the hole pierces on its edge, the outline keeps its lead.
    let r = call(&mut s, "leads", None, json!({"mode": "delete", "on": "holes"}));
    assert!(r["message"].as_str().unwrap().contains("on the holes"), "{r}");
    let c = info(&mut s)["contours"].clone();
    assert_eq!((&c[0]["lead_in"], &c[1]["lead_in"]), (&Value::Null, &outline), "{c}");
    assert_eq!(info(&mut s)["technology"]["hole_leads"], json!("none"));
    // Sliding its pierce moves the pierce only: the hole stays without a lead.
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 1, "at": "100,105"}));
    assert!(info(&mut s)["contours"][0]["lead_in"].is_null());

    // Auto on the holes with its own shape: the outline still keeps its own.
    call(&mut s, "leads", None, json!({"mode": "auto", "on": "holes", "type": "perpendicular"}));
    let d1 = info(&mut s);
    let c = &d1["contours"];
    assert_eq!(c[0]["lead_in"]["angle_deg"].as_f64(), Some(90.0), "{c}");
    assert_eq!(c[1]["lead_in"], outline, "{c}");
    assert_eq!(d1["technology"]["hole_leads"], json!({"type": "perpendicular", "position": 1}));

    // Delete on the outline: the hole's perpendicular lead stays.
    call(&mut s, "leads", None, json!({"mode": "delete", "on": "outline"}));
    let c = info(&mut s)["contours"].clone();
    assert_eq!((c[0]["lead_in"]["angle_deg"].as_f64(), &c[1]["lead_in"]), (Some(90.0), &Value::Null), "{c}");

    // After deleting every lead, Auto on the outline brings back the outline's alone,
    // even on a hole whose start was picked on an element.
    call(&mut s, "leads", None, json!({"mode": "delete"}));
    let hole_elem = info(&mut s)["elements"].as_array().map_or(1, |e| e.iter().position(|x| x["contour"] == json!(1)).unwrap_or(0) + 1);
    call(&mut s, "lead-at", None, json!({"part": 1, "element": hole_elem}));
    call(&mut s, "leads", None, json!({"mode": "auto", "on": "outline", "type": "line"}));
    let c = info(&mut s)["contours"].clone();
    assert!(c[0]["lead_in"].is_null() && c[1]["lead_in"].is_object(), "{c}");
    // Sliding a bare hole's pierce moves the pierce only.
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 1, "at": "100,95"}));
    assert!(info(&mut s)["contours"][0]["lead_in"].is_null());
    // Auto on all of them: both sides follow the part's settings again.
    call(&mut s, "leads", None, json!({"mode": "auto", "type": "line"}));
    let d2 = info(&mut s);
    assert!(d2["contours"][0]["lead_in"].is_object() && d2["contours"][1]["lead_in"].is_object(), "{d2}");
    assert_eq!((&d2["technology"]["hole_leads"], &d2["technology"]["outline_leads"]), (&json!("as the part"), &json!("as the part")));
    // Saved with the job: every piece on a sheet is cut this way.
    call(&mut s, "leads", None, json!({"mode": "delete", "on": "holes"}));
    assert!(jobfile::load(&job).unwrap().parts[0].tech.unwrap().hole_leads.off);
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let plans = jobfile::load(&job).unwrap().plans();
    assert!(plans[0].contours.iter().all(|c| (c.lead_path.len() > 1) != c.inner), "holes bare, outlines with a lead");
    assert!(err(&mut s, "leads", json!({"mode": "delete", "on": "inside"})).contains("Use all, holes or outline"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agent_slides_a_lead_along_its_edge_removes_it_and_adds_one_where_it_wants() {
    // LE10, LE11.
    let d = dir("lead_place");
    let job = d.join("plate.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1500, "h": 1000, "material": "steel", "thickness": 5}));
    call(&mut s, "add-shape", None, json!({"shape": "plate-hole", "w": 200, "h": 150, "qty": 2}));
    call(&mut s, "leads", None, json!({"mode": "auto", "type": "line"}));
    let info = |s: &mut Session| call(s, "part-info", None, json!({"part": 1}))["data"]["contours"].clone();
    let before = info(&mut s)[1].clone();

    // Slide the outline's lead to the middle of its bottom edge: same lead, new place.
    let r = call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 2, "at": "120,-3"}));
    assert!(r["message"].as_str().unwrap().contains("lead moved to"), "{r}");
    let c = info(&mut s)[1].clone();
    assert_eq!(c["lead_start"], json!([120.0, 0.0]), "{c}");
    assert_eq!(c["lead_in"]["length_mm"], before["lead_in"]["length_mm"], "{c}");
    assert_eq!(c["lead_type"], before["lead_type"], "{c}");
    assert_eq!(c["lead_by_hand"], json!(true));

    // Remove it: the outline pierces on its edge, where its lead started.
    let r = call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 2, "mode": "remove"}));
    assert!(r["message"].as_str().unwrap().contains("lead removed"), "{r}");
    let c = info(&mut s)[1].clone();
    assert_eq!((&c["lead_in"], &c["lead_out"], &c["lead_removed"], &c["lead_start"]), (&Value::Null, &Value::Null, &json!(true), &json!([120.0, 0.0])), "{c}");
    assert!(err(&mut s, "lead-edit", json!({"part": 1, "contour": 2, "mode": "remove"})).contains("no lead to remove"));
    // Giving it a length brings a lead back, no longer marked removed.
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 2, "in_length": 6}));
    let c = info(&mut s)[1].clone();
    assert_eq!((c["lead_in"]["length_mm"].as_f64(), &c["lead_removed"]), (Some(6.0), &Value::Null), "{c}");
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 2, "mode": "remove"}));
    // The hole keeps its lead.
    assert!(info(&mut s)[0]["lead_in"].is_object());

    // Add one exactly where the agent says, on the left edge.
    let r = call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 2, "mode": "add", "at": "0,40"}));
    assert!(r["message"].as_str().unwrap().contains("lead at 660 mm along it"), "{r}");
    let c = info(&mut s)[1].clone();
    assert_eq!(c["lead_start"], json!([0.0, 40.0]), "{c}");
    assert!(c["lead_in"]["length_mm"].as_f64().unwrap() > 1.0 && c["lead_removed"].is_null(), "{c}");
    assert!(err(&mut s, "lead-edit", json!({"part": 1, "contour": 2, "mode": "add"})).contains("at="));

    // A part whose leads are 0 mm long (deleted) gets a real one where it is added.
    call(&mut s, "leads", None, json!({"mode": "delete"}));
    assert!(info(&mut s)[1]["lead_in"].is_null());
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 2, "mode": "add", "at": "200,75"}));
    let c = info(&mut s)[1].clone();
    assert!(c["lead_in"]["length_mm"].as_f64().unwrap() > 1.0, "{c}");
    assert_eq!(c["lead_start"], json!([200.0, 75.0]), "{c}");
    // Back to automatic puts it back where the technology puts it (none, here).
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 2, "mode": "reset"}));
    assert!(info(&mut s)[1]["lead_in"].is_null());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn dragging_a_leads_foot_slides_it_along_the_edge_and_snaps_to_corners() {
    // LE10: the Part view's drag, frame by frame.
    let mut parts = vec![Part { name: "P".into(), shape: Shape::PlateHole, w: 200.0, h: 150.0, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![] }];
    let spec = SheetSpec { w: 1000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
    let outline = |parts: &[Part]| cnc::plan_part(parts, 0, &spec).contours.into_iter().find(|c| c.contour == 1).unwrap();
    // Swing its lead-in by hand first: sliding keeps that length and angle.
    drag_lead_end(&mut parts, 0, &spec, 1, LeadEnd::In, [-6.0, 4.0], false, crate::units::LenUnit::Mm).unwrap();
    let swung = lead_ends(&outline(&parts)).lead_in.unwrap();
    let m = move_lead_start(&mut parts, 0, &spec, 1, [60.0, 2.0], 0.0, false, crate::units::LenUnit::Mm).unwrap();
    assert!(m.contains("Contour 2's lead moved to 60 mm along it"), "{m}");
    let c = outline(&parts);
    assert_eq!(c.lead_spots[0].frame.0, [60.0, 0.0]);
    let now = lead_ends(&c).lead_in.unwrap();
    // On a straight edge the scrap opens 180°, so an angle swung past it is held inside.
    assert!((now.0 - swung.0).abs() < 1e-6 && (-1.0..=179.0).contains(&now.1), "{swung:?} → {now:?}");
    // Near a corner it snaps onto it; without the snap it stays on the edge.
    move_lead_start(&mut parts, 0, &spec, 1, [198.5, 1.0], 2.0, false, crate::units::LenUnit::Mm).unwrap();
    assert_eq!(outline(&parts).lead_spots[0].frame.0, [200.0, 0.0]);
    move_lead_start(&mut parts, 0, &spec, 1, [198.5, 1.0], 0.0, false, crate::units::LenUnit::Mm).unwrap();
    assert_eq!(outline(&parts).lead_spots[0].frame.0, [198.5, 0.0]);
    // The hole keeps the machine's lead; one moved lead takes one place (LE1).
    assert_eq!(parts[0].tech.unwrap().lead_edits.iter().flatten().count(), 1);
}

#[test]
fn dragging_a_lead_end_in_the_part_view_moves_that_lead_only() {
    // A plate with a hole and no technology of its own: the machine's leads.
    let mut parts = vec![Part { name: "P".into(), shape: Shape::PlateHole, w: 200.0, h: 150.0, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![] }];
    let spec = SheetSpec { w: 1000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
    let before = cnc::plan_part(&parts, 0, &spec);
    let hole0 = before.contours.iter().find(|c| c.contour == 0).unwrap().lead_path.clone();
    // Drag the outline's pierce (it starts at the bottom-left corner) out to the left.
    let to = [-6.0, 4.0];
    let m = drag_lead_end(&mut parts, 0, &spec, 1, LeadEnd::In, to, false, crate::units::LenUnit::Mm).unwrap();
    assert!(m.contains("Contour 2's lead-in moved by hand"), "{m}");
    let t = parts[0].tech.unwrap();
    // The part keeps the machine's leads everywhere else (LE4).
    assert_eq!((t.lead_type, t.corner_start, t.lead_edits.iter().flatten().count()), (nest::LeadType::Machine, true, 1));
    let after = cnc::plan_part(&parts, 0, &spec);
    let c = after.contours.iter().find(|c| c.contour == 1).unwrap();
    // The pierce lands under the pointer, within the 0.1 mm / 1° snap.
    assert!((c.lead_in[0] - to[0]).hypot(c.lead_in[1] - to[1]) < 0.15, "{:?}", c.lead_in);
    assert_eq!(after.contours.iter().find(|c| c.contour == 0).unwrap().lead_path, hole0);
    // Dragging the same point again changes nothing; dragging into the part keeps it in the scrap.
    drag_lead_end(&mut parts, 0, &spec, 1, LeadEnd::In, to, false, crate::units::LenUnit::Mm).unwrap();
    assert_eq!(parts[0].tech.unwrap(), t);
    let m = drag_lead_end(&mut parts, 0, &spec, 1, LeadEnd::In, [5.0, 8.0], false, crate::units::LenUnit::Inch).unwrap();
    // The window's message follows its unit (NST-16).
    assert!(m.contains(" in at "), "{m}");
    let (o, _) = nest::placed_shape(&parts, &Placed { part: 0, x: 0.0, y: 0.0, w: 200.0, h: 150.0, turns: 0, mirror: false, spin: Default::default() });
    let c = cnc::plan_part(&parts, 0, &spec).contours.into_iter().find(|c| c.contour == 1).unwrap();
    assert!(!nest::point_in_poly(&o, c.lead_in), "{:?}", c.lead_in);
    // The lead-out's end too; then double-click (reset) puts the contour back.
    let out = *c.lead_out_path.last().unwrap();
    drag_lead_end(&mut parts, 0, &spec, 1, LeadEnd::Out, [out[0] - 2.0, out[1] - 3.0], false, crate::units::LenUnit::Mm).unwrap();
    assert!(parts[0].tech.unwrap().lead_edit(1).unwrap().lead_out.is_some());
    assert_eq!(reset_lead_edits(&mut parts[0], Some(1), false), 1);
    assert_eq!(cnc::plan_part(&parts, 0, &spec).contours.iter().find(|c| c.contour == 1).unwrap().lead_path, before.contours.iter().find(|c| c.contour == 1).unwrap().lead_path);
}

#[test]
fn an_agent_gives_one_lead_its_own_shape_and_puts_it_back() {
    let d = dir("lead_type");
    let job = d.join("plate.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1500, "h": 1000, "material": "steel", "thickness": 5}));
    call(&mut s, "add-shape", None, json!({"shape": "plate-hole", "w": 200, "h": 150, "qty": 2}));
    call(&mut s, "leads", None, json!({"mode": "auto", "type": "line"}));
    let info = |s: &mut Session| call(s, "part-info", None, json!({"part": 1}))["data"]["contours"].clone();
    let c = info(&mut s);
    assert_eq!((&c[0]["lead_type"], &c[0]["lead_type_own"]), (&json!("line"), &json!(false)), "{c}");
    let before = c[1]["lead_in"].clone();

    // LE9: the hole's lead becomes perpendicular; the outline keeps its own.
    let r = call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 1, "type": "perpendicular"}));
    assert!(r["message"].as_str().unwrap().contains("perpendicular lead"), "{r}");
    let c = info(&mut s);
    assert_eq!((&c[0]["lead_type"], &c[0]["lead_type_own"]), (&json!("perpendicular"), &json!(true)), "{c}");
    assert_eq!(c[0]["lead_in"]["angle_deg"].as_f64(), Some(90.0), "{c}");
    assert_eq!(c[1]["lead_in"], before, "{c}");
    // Saved with the job, so every piece on the sheet is cut with it.
    let t = jobfile::load(&job).unwrap().parts[0].tech.unwrap();
    assert_eq!(t.lead_edit(0).and_then(|e| e.kind), Some(nest::LeadType::Perpendicular));

    // A shape and a length together: the length acts on the new shape.
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 1, "type": "arc", "in_length": 6}));
    let c = info(&mut s);
    assert_eq!((&c[0]["lead_type"], c[0]["lead_in"]["length_mm"].as_f64()), (&json!("arc"), Some(6.0)), "{c}");
    assert!(err(&mut s, "lead-edit", json!({"part": 1, "contour": 1, "type": "spiral"})).contains("lead type"));

    // Back to automatic: the part's own shape again.
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 1, "mode": "reset"}));
    let c = info(&mut s);
    assert_eq!((&c[0]["lead_type"], &c[0]["lead_type_own"]), (&json!("line"), &json!(false)), "{c}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_reshaped_lead_keeps_how_far_it_reaches() {
    use crate::leads::LeadRec;
    // A laser lead reaching 7 mm in (5 straight + 2 arc) and 5 mm out.
    let laser = LeadRec { overlap: 0.5, ..LeadRec::new(13, (5.0, 3.0), (0.0, 0.0), (2.0, 2.0)) };
    let table = LeadRec::new(5, (9.0, 9.0), (45.0, 45.0), (0.0, 0.0));
    let r = cnc::reshaped(laser, nest::LeadType::Perpendicular, table);
    assert_eq!((r.kind, r.d_in, r.d_out, r.overlap), (1, 7.0, 5.0, 0.5));
    // Machine tables: the table's own record.
    assert_eq!(cnc::reshaped(laser, nest::LeadType::Machine, table), table);
    // A contour that had no lead takes the table's reach.
    let none = LeadRec::new(0, (0.0, 0.0), (0.0, 0.0), (0.0, 0.0));
    assert_eq!(cnc::reshaped(none, nest::LeadType::Line, table).d_in, 9.0);
}

/// Each contour part-info gives a lead: (number, moved by hand).
fn leads_by_hand(s: &mut Session, part: usize) -> Vec<(u64, bool)> {
    let pi = call(s, "part-info", None, json!({"part": part}));
    pi["data"]["contours"].as_array().unwrap().iter().filter_map(|c| c["lead_by_hand"].as_bool().map(|b| (c["contour"].as_u64().unwrap(), b))).collect()
}

#[test]
fn a_moved_lead_stays_with_its_contour_when_the_cut_contours_change() {
    let d = dir("lead_edit_states");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": contour_plate(&d).to_str().unwrap(), "qty": 1}));
    call(&mut s, "leads", None, json!({"mode": "auto"}));
    let holes: Vec<u64> = contour_rows(&mut s, 1).into_iter().filter(|r| r.1 == "hole" && r.2 == "cut").map(|r| r.0).collect();
    assert!(holes.len() >= 2, "{holes:?}");
    let (a, b) = (holes[0], holes[1]);
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": b, "in_length": 4}));
    // An earlier hole stops being cut: the moved lead stays on its own hole (LE1, CS4).
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": a.to_string(), "state": "mark"}));
    let moved: Vec<u64> = leads_by_hand(&mut s, 1).into_iter().filter(|r| r.1).map(|r| r.0).collect();
    assert_eq!(moved, vec![b]);
    // Its own hole stops being cut: the moved lead goes with it, to no other contour.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": b.to_string(), "state": "mark"}));
    assert!(leads_by_hand(&mut s, 1).iter().all(|r| !r.1));
    assert_eq!(jobfile::load(&job).unwrap().parts[0].tech.unwrap().lead_edits.iter().flatten().count(), 0);
    let _ = std::fs::remove_dir_all(&d);
}

/// Each contour's lead-in as part-info gives it: (number, length, angle,
/// moved by hand, the contour a shared lead is set on).
fn lead_rows(s: &mut Session, part: usize) -> Vec<(u64, Option<f64>, Option<f64>, bool, Option<u64>)> {
    let pi = call(s, "part-info", None, json!({"part": part}));
    pi["data"]["contours"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["contour"].as_u64().unwrap(), c["lead_in"]["length_mm"].as_f64(), c["lead_in"]["angle_deg"].as_f64(), c["lead_by_hand"] == json!(true), c["lead_same_as"].as_u64()))
        .collect()
}

#[test]
fn an_agent_puts_one_holes_lead_on_every_hole_of_the_same_shape() {
    let d = dir("lead_same");
    let job = d.join("flange.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "steel", "thickness": 5}));
    // A flange plate: four equal corner holes (contours 1–4), a big centre hole (5), the outline (6).
    call(&mut s, "add-shape", None, json!({"shape": "flange", "w": 300, "h": 200, "qty": 2}));
    call(&mut s, "leads", None, json!({"mode": "auto"}));
    let corners = [1u64, 2, 3, 4];

    // One hole's lead, with All the same contours: the other three take it (LE8).
    let r = call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 1, "in_length": 6, "in_angle": 60, "same": true}));
    assert!(r["message"].as_str().unwrap().contains("and on the 3 holes like it too"), "{r}");
    let rows = lead_rows(&mut s, 1);
    for k in corners {
        assert_eq!(rows[k as usize - 1], (k, Some(6.0), Some(60.0), true, Some(1)), "{rows:?}");
    }
    assert_eq!((rows[4].3, rows[4].4), (false, None), "the centre hole isn't the same shape: {rows:?}");
    // It takes one of the 16 places for leads moved by hand, not four.
    assert_eq!(jobfile::load(&job).unwrap().parts[0].tech.unwrap().lead_edits.iter().flatten().count(), 1);
    // Each hole has it at the same place on it.
    let j = jobfile::load(&job).unwrap();
    let plan = cnc::plan_part(&j.parts, 0, &j.spec);
    let from_hole = |ci: usize| {
        let c = plan.contours.iter().find(|c| c.contour == ci).unwrap();
        let b = nest::bbox_of(&c.points);
        [c.lead_in[0] - b[0], c.lead_in[1] - b[1]]
    };
    for ci in 1..4 {
        let (a, b) = (from_hole(0), from_hole(ci));
        assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6, "hole {ci}: {a:?} vs {b:?}");
    }

    // One of them moved alone: it gets its own lead, the others keep the shared one.
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 3, "in_length": 8}));
    let rows = lead_rows(&mut s, 1);
    assert_eq!(rows[2], (3, Some(8.0), Some(60.0), true, None), "{rows:?}");
    assert_eq!((rows[1].1, rows[1].4), (Some(6.0), Some(1)), "{rows:?}");
    // The hole it is set on moved alone: the others keep it, now set on hole 2.
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 1, "in_length": 5}));
    let rows = lead_rows(&mut s, 1);
    assert_eq!(rows[0], (1, Some(5.0), Some(60.0), true, None), "{rows:?}");
    assert_eq!([rows[1].4, rows[3].4], [Some(2), Some(2)], "{rows:?}");
    assert_eq!([rows[1].1, rows[3].1], [Some(6.0), Some(6.0)], "{rows:?}");

    // Putting back a hole that shares a lead puts it back on all that share it.
    let r = call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 4, "mode": "reset"}));
    assert!(r["message"].as_str().unwrap().contains("and 1 more it shared"), "{r}");
    let rows = lead_rows(&mut s, 1);
    assert_eq!(corners.map(|k| rows[k as usize - 1].3), [true, false, true, false], "{rows:?}");

    // Share the lead hole 1 has now: hole 3's own goes, all four cut it.
    let r = call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 1, "same": true}));
    assert!(r["message"].as_str().unwrap().contains("on the 3 holes like it too"), "{r}");
    let rows = lead_rows(&mut s, 1);
    for k in corners {
        assert_eq!((rows[k as usize - 1].1, rows[k as usize - 1].4), (Some(5.0), Some(1)), "{rows:?}");
    }

    // Every piece on the sheet cuts it.
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let j = jobfile::load(&job).unwrap();
    let plans = j.plans();
    let holes: Vec<&cnc::Contour> = plans[0].contours.iter().filter(|c| c.contour < 4).collect();
    assert_eq!(holes.len(), 8);
    assert!(holes.iter().all(|c| c.lead_hand), "every corner hole of both pieces");

    // Refusals say what to do instead.
    assert!(err(&mut s, "lead-edit", json!({"part": 1, "contour": 5, "same": true})).contains("isn't moved by hand"));
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 5, "in_length": 7}));
    assert!(err(&mut s, "lead-edit", json!({"part": 1, "contour": 5, "same": true})).contains("No other hole"));
    // The outline has none like it: same=true moves it alone.
    let r = call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 6, "in_length": 9, "same": true}));
    assert!(!r["message"].as_str().unwrap().contains("like it"), "{r}");

    // With same=true, putting one back puts back every hole of its shape.
    let r = call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 2, "mode": "reset", "same": true}));
    assert!(r["message"].as_str().unwrap().contains("and 3 more"), "{r}");
    let rows = lead_rows(&mut s, 1);
    assert!(corners.iter().all(|&k| !rows[k as usize - 1].3), "{rows:?}");
    assert_eq!((rows[4].3, rows[5].3), (true, true), "the centre hole and the outline keep theirs: {rows:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn dragging_with_all_the_same_contours_moves_every_hole_of_that_shape() {
    // A flange plate with no technology of its own: the machine's leads.
    let mut parts = vec![Part { name: "F".into(), shape: Shape::Flange, w: 300.0, h: 200.0, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![] }];
    let spec = SheetSpec { w: 1000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
    assert!(has_same_holes(&parts[0]));
    assert_eq!(same_holes(&parts[0], 0), vec![1, 2, 3]);
    assert!(same_holes(&parts[0], 4).is_empty() && same_holes(&parts[0], 5).is_empty(), "the centre hole and the outline");
    let centre = cnc::plan_part(&parts, 0, &spec).contours.iter().find(|c| c.contour == 4).unwrap().lead_path.clone();
    // Drag hole 1's pierce up and to the left of its hole.
    let hole = cnc::plan_part(&parts, 0, &spec).contours.iter().find(|c| c.contour == 0).unwrap().points.clone();
    let b = nest::bbox_of(&hole);
    let to = [(b[0] + b[2]) / 2.0 - 3.0, (b[1] + b[3]) / 2.0 + 3.0];
    let m = drag_lead_end(&mut parts, 0, &spec, 0, LeadEnd::In, to, true, crate::units::LenUnit::Mm).unwrap();
    assert!(m.contains("and on the 3 holes like it too"), "{m}");
    let plan = cnc::plan_part(&parts, 0, &spec);
    let rel = |ci: usize| {
        let c = plan.contours.iter().find(|c| c.contour == ci).unwrap();
        assert!(c.lead_hand, "hole {ci}");
        let b = nest::bbox_of(&c.points);
        [c.lead_in[0] - b[0], c.lead_in[1] - b[1]]
    };
    for ci in 1..4 {
        let (a, b) = (rel(0), rel(ci));
        assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6, "hole {ci}: {a:?} vs {b:?}");
    }
    assert_eq!(plan.contours.iter().find(|c| c.contour == 4).unwrap().lead_path, centre, "the centre hole keeps its lead");

    // Without it, a drag on one of them gives that hole its own lead.
    // (Hole 3 sits 252 mm right of and 152 mm above hole 1.)
    drag_lead_end(&mut parts, 0, &spec, 2, LeadEnd::In, [to[0] + 253.0, to[1] + 152.0], false, crate::units::LenUnit::Mm).unwrap();
    assert_eq!(hand_lead(&parts[0], 2).map(|(e, k)| (k, e.same)), Some((2, false)));
    assert_eq!(hand_lead(&parts[0], 1).map(|(_, k)| k), Some(0));

    // A start picked on an element of a hole that shares a lead: that hole
    // takes the start, the others keep the lead; on the hole it is set on,
    // the others keep it too.
    let el = nest::elements_of(&parts[0].geometry());
    let on = |ci: usize| el.iter().position(|e| e.contour == ci).unwrap();
    lead_on_element(&mut parts[0], on(1), None).unwrap();
    assert!(hand_lead(&parts[0], 1).is_none());
    assert_eq!(hand_lead(&parts[0], 3).map(|(_, k)| k), Some(0));
    lead_on_element(&mut parts[0], on(0), None).unwrap();
    assert!(hand_lead(&parts[0], 0).is_none());
    assert_eq!(hand_lead(&parts[0], 3).map(|(_, k)| k), Some(3), "hole 4 holds it now");

    // Double-click with All the same contours: every hole of the shape goes back.
    let n = reset_lead_edits(&mut parts[0], Some(3), true);
    assert_eq!(n, 2, "holes 3 and 4 had a lead moved by hand");
    assert!((0..4).all(|ci| hand_lead(&parts[0], ci).is_none()));
}

#[test]
fn a_shared_lead_stays_on_the_others_when_its_hole_is_no_longer_cut() {
    let d = dir("lead_same_states");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": layered_plate(&d).to_str().unwrap(), "qty": 1}));
    call(&mut s, "leads", None, json!({"mode": "auto"}));
    // Contours 2 and 3 are the two equal 12 mm holes.
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 2, "in_length": 4, "same": true}));
    let shared = |s: &mut Session| lead_rows(s, 1).into_iter().filter(|r| r.4.is_some()).map(|r| (r.0, r.1, r.4)).collect::<Vec<_>>();
    assert_eq!(shared(&mut s), vec![(2, Some(4.0), Some(2)), (3, Some(4.0), Some(2))]);
    // Hole 2 is etched now, not cut: hole 3 keeps the lead (LE8, LE1).
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "2", "state": "mark"}));
    assert_eq!(shared(&mut s), vec![(3, Some(4.0), Some(3))]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_moved_lead_reads_the_same_with_system_compensation() {
    let d = dir("lead_edit_kerf");
    let job = d.join("plate.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "steel", "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 1}));
    call(&mut s, "leads", None, json!({"mode": "auto"}));
    call(&mut s, "compensation", None, json!({"control": "off", "system": "on"}));
    // The lead is measured on the drawn contour, not the offset path (KC8, LE1).
    let lead = |s: &mut Session| {
        let c = call(s, "part-info", None, json!({"part": 1}))["data"]["contours"][0]["lead_in"].clone();
        (c["length_mm"].as_f64().unwrap(), c["angle_deg"].as_f64().unwrap())
    };
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 1, "in_length": 10, "in_angle": 90}));
    assert_eq!(lead(&mut s), (10.0, 90.0));
    // Only the length given: the angle stays.
    call(&mut s, "lead-edit", None, json!({"part": 1, "contour": 1, "in_length": 12}));
    assert_eq!(lead(&mut s), (12.0, 90.0));
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Sheets and machine programs follow a part's cut order (MAC-5, CO8–CO10).
// ---------------------------------------------------------------------------

/// The program written for `name` before a part's hand-set cut order reached
/// the sheet (spec #70): a job with no hand-set order must write it
/// unchanged. `NESTPRO_RECORD=1` writes it anew.
fn same_as_recorded(name: &str, text: &str) {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/engine/testdata").join(name);
    if std::env::var_os("NESTPRO_RECORD").is_some() {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{name}: {e} (NESTPRO_RECORD=1 records it)"));
    if want != text {
        let (a, b): (Vec<&str>, Vec<&str>) = (want.split('\n').collect(), text.split('\n').collect());
        let k = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
        panic!("{name}: line {} was {:?}, now {:?} ({} lines before, {} now)", k + 1, a.get(k), b.get(k), a.len(), b.len());
    }
}

/// A made-up 300 × 200 frame: a 200 × 120 window (contour 1), a Ø16 hole
/// (contour 2), the outline (3) and a line on layer MARK (4).
fn frame_with_window(d: &Path) -> PathBuf {
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64| format!("0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n{x0}\n20\n{y0}\n10\n{x1}\n20\n{y0}\n10\n{x1}\n20\n{y1}\n10\n{x0}\n20\n{y1}\n");
    let hole = "0\nCIRCLE\n8\n0\n10\n270\n20\n100\n30\n0\n40\n8\n";
    let mark = "0\nLINE\n8\nMARK\n10\n20\n20\n185\n11\n120\n21\n185\n";
    let body = [rect(0.0, 0.0, 300.0, 200.0), rect(40.0, 40.0, 240.0, 160.0), hole.to_string(), mark.to_string()].concat();
    let p = d.join("DEMO-FRAME.dxf");
    std::fs::write(&p, format!("0\nSECTION\n2\nENTITIES\n{body}0\nENDSEC\n0\nEOF\n")).unwrap();
    p
}

/// Every sheet's program of the job open in `s`, on the post `ctx` sets.
fn programs(s: &mut Session) -> Vec<String> {
    let n = call(s, "info", None, json!({}))["data"]["sheets"].as_array().map_or(0, Vec::len);
    (1..=n).map(|k| call(s, "program", None, json!({"sheet": k}))["data"].as_str().unwrap().to_string()).collect()
}

/// Made-up jobs with no hand-set cut order, each written on the G-code post
/// and the LC5: a plate with five holes and a marking line turned and
/// mirrored, with a text and a built-in flange; a frame with a part sitting
/// in its window, and a sheet where the window is picked by hand; a part
/// saved before contour states whose marks are listed open line first.
fn no_order_jobs(d: &Path, blm: bool) -> Vec<(String, Vec<String>)> {
    // Order mode of the holes None: the part's own order, as before the
    // setting (CO14); the sheet zone by zone, as before the parts were cut in
    // their order on the sheet (CO31 off).
    let drawn = on_machine("B565 0\nB444 1\n");
    let mut out = vec![];
    let ctx = || {
        let mut c = Ctx::builtin();
        c.blm.on = blm;
        c
    };
    // Five holes, turned and mirrored, with a mark, a text and a flange.
    let job = d.join("demo.snjob");
    let mut s = Session::new(ctx());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 3, "force": true}));
    call(&mut s, "import-drawing", None, json!({"path": plate_with_five_holes(d).to_str().unwrap(), "qty": 4, "layers": "MARK=mark"}));
    call(&mut s, "add-shape", None, json!({"shape": "flange", "w": 200, "h": 200, "qty": 1, "name": "DEMO-FLANGE"}));
    call(&mut s, "text", None, json!({"mode": "add", "parts": "1", "text": "DEMO", "kind": "mark"}));
    call(&mut s, "edit-part", None, json!({"part": 1, "mirror": true}));
    for (x, y, angle, mirror) in [(20, 20, 0, false), (400, 20, 90, false), (20, 400, 180, true), (600, 20, 270, true)] {
        call(&mut s, "place", None, json!({"part": 1, "x": x, "y": y, "angle": angle, "mirror": mirror}));
    }
    call(&mut s, "place", None, json!({"part": 2, "x": 800, "y": 400}));
    out.push(("holes".to_string(), programs(&mut s)));

    // A frame with a part in its window; on sheet 2 the window picked by hand.
    let job = d.join("rings.snjob");
    let mut s = Session::new(ctx());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 3, "force": true}));
    call(&mut s, "import-drawing", None, json!({"path": frame_with_window(d).to_str().unwrap(), "qty": 3, "layers": "MARK=mark"}));
    call(&mut s, "add-shape", None, json!({"shape": "plate-hole", "w": 150, "h": 80, "qty": 2, "name": "DEMO-INNER"}));
    call(&mut s, "edit-part", None, json!({"part": 1, "mirror": true}));
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    call(&mut s, "place", None, json!({"part": 2, "x": 110, "y": 110}));
    call(&mut s, "place", None, json!({"part": 1, "x": 500, "y": 50, "angle": 90, "mirror": true}));
    call(&mut s, "place", None, json!({"part": 1, "sheet": "new", "x": 50, "y": 50}));
    call(&mut s, "place", None, json!({"part": 2, "sheet": "2", "x": 110, "y": 110}));
    call(&mut s, "cut-order", None, json!({"mode": "pick", "sheet": 2, "x": 90, "y": 150}));
    out.push(("rings".to_string(), programs(&mut s)));

    // A part saved before contour states: its marks listed open line first.
    let job = d.join("old.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(ctx());
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "material": "mild steel", "thickness": 3, "force": true}));
    call(&mut s, "import-drawing", None, json!({"path": plate_with_five_holes(d).to_str().unwrap(), "qty": 1, "layers": "MARK=mark"}));
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    let geo = v["parts"][0]["custom"].as_object_mut().unwrap();
    geo.remove("contours");
    let square = json!([[200.0, 60.0], [220.0, 60.0], [220.0, 80.0], [200.0, 80.0], [200.0, 60.0]]);
    geo["marks"].as_array_mut().unwrap().push(square);
    std::fs::write(&job, serde_json::to_string(&v).unwrap()).unwrap();
    let mut s = Session::new(ctx());
    call(&mut s, "info", Some(jp), json!({}));
    out.push(("old".to_string(), programs(&mut s)));

    // A 25 mm kerf with system compensation: both holes of a marked plate
    // can't be cut, so the outline is its first cut (KC18).
    crate::ct1::set_thread_active(Some(crate::ct1::MachineTech::from_text("B565 0\nB444 1\nB116 ON\nB117 OFF\nB002 12.5\n")));
    let job = d.join("kerf.snjob");
    let mut s = Session::new(ctx());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "mild steel", "thickness": 3, "force": true}));
    call(&mut s, "import-drawing", None, json!({"path": plate_with_two_holes(d).to_str().unwrap(), "qty": 2, "layers": "MARK=mark"}));
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    call(&mut s, "place", None, json!({"part": 1, "x": 400, "y": 50, "angle": 180}));
    out.push(("kerf".to_string(), programs(&mut s)));
    drop(drawn);
    out
}

#[test]
fn a_job_with_no_hand_set_order_writes_the_programs_it_wrote_before() {
    for (blm, post) in [(false, "iso"), (true, "lc5")] {
        let d = dir(&format!("no_order_{post}"));
        for (job, texts) in no_order_jobs(&d, blm) {
            for (k, text) in texts.iter().enumerate() {
                same_as_recorded(&format!("no-order-{job}-{post}-sheet{}.txt", k + 1), text);
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// One path a program cuts or marks, as read back from its text: a mark, or
/// a cut with the box of its points and the centres of its arcs.
struct ReadPath {
    mark: bool,
    lo: [f64; 2],
    hi: [f64; 2],
    arcs: Vec<[f64; 2]>,
}

impl ReadPath {
    fn new(mark: bool) -> ReadPath {
        ReadPath { mark, lo: [f64::MAX; 2], hi: [f64::MIN; 2], arcs: vec![] }
    }
    fn add(&mut self, p: [f64; 2]) {
        self.lo = [self.lo[0].min(p[0]), self.lo[1].min(p[1])];
        self.hi = [self.hi[0].max(p[0]), self.hi[1].max(p[1])];
    }
    /// Where it is: the centre of its arcs, else of its box.
    fn centre(&self) -> [f64; 2] {
        match self.arcs.len() {
            0 => [(self.lo[0] + self.hi[0]) / 2.0, (self.lo[1] + self.hi[1]) / 2.0],
            n => [self.arcs.iter().map(|c| c[0]).sum::<f64>() / n as f64, self.arcs.iter().map(|c| c[1]).sum::<f64>() / n as f64],
        }
    }
    fn size(&self) -> f64 {
        (self.hi[0] - self.lo[0]) * (self.hi[1] - self.lo[1])
    }
}

/// The value after `key` in a program word list ("X12.5 Y3" → 12.5 for 'X').
fn word(line: &str, key: char) -> Option<f64> {
    line.split_whitespace().find_map(|w| w.strip_prefix(key)?.parse().ok())
}

/// The paths of a G-code program, part by part in the order the parts
/// first appear: each pierce (M07) or mark (M10) to its end.
fn iso_paths(text: &str) -> Vec<(usize, Vec<ReadPath>)> {
    let mut out: Vec<(usize, Vec<ReadPath>)> = vec![];
    let mut part = 0;
    let mut cur: Option<ReadPath> = None;
    for l in text.lines() {
        if let Some(r) = l.strip_prefix("( PART ") {
            part = r.split(' ').next().unwrap().parse().unwrap();
            continue;
        }
        let body = l.split_once(' ').map_or(l, |x| x.1);
        if body.starts_with("M07 ( PIERCE") || body.starts_with("M10") {
            cur = Some(ReadPath::new(body.starts_with("M10")));
        } else if body == "M08" || body.starts_with("M11") {
            if let Some(p) = cur.take() {
                match out.iter_mut().find(|o| o.0 == part) {
                    Some(o) => o.1.push(p),
                    None => out.push((part, vec![p])),
                }
            }
        } else if let (Some(p), true) = (cur.as_mut(), body.starts_with("G1") || body.starts_with("G2") || body.starts_with("G3")) {
            if let (Some(x), Some(y)) = (word(body, 'X'), word(body, 'Y')) {
                p.add([x, y]);
            }
        }
    }
    out
}

/// The paths of each part's subprogram in an LC5 set as `program` returns
/// it, in the order the subprograms are written: each NEXT_L to its
/// LASTLINE, a mark when its pierce and quality codes are 0 and 9.
fn lc5_paths(text: &str) -> Vec<Vec<ReadPath>> {
    let mut out = vec![];
    for file in text.split("; ==== ").skip(1).filter(|f| f.contains("INITPART")) {
        let mut paths: Vec<ReadPath> = vec![];
        let mut at = [0.0, 0.0];
        let mut profile = false;
        for l in file.lines().map(str::trim) {
            if let Some(a) = l.strip_prefix("NEXT_L(").and_then(|a| a.strip_suffix(')')) {
                let a: Vec<f64> = a.split(',').map(|v| v.parse().unwrap()).collect();
                paths.push(ReadPath::new(a[3] == 0.0 && a[4] == 9.0));
                at = [a[0], a[1]];
                profile = false;
            } else if l == "PROFILE" {
                profile = true;
            } else if let Some(a) = l.strip_prefix("LASTLINE(").and_then(|a| a.strip_suffix(')')) {
                let a: Vec<f64> = a.split(',').map(|v| v.parse().unwrap()).collect();
                let p = paths.last_mut().unwrap();
                p.add([a[4], a[5]]);
                p.add([a[6], a[7]]);
            } else if let (Some(x), Some(y)) = (word(l, 'X'), word(l, 'Y')) {
                let p = paths.last_mut().unwrap();
                if profile {
                    p.add([x, y]);
                    if let (Some(i), Some(j)) = (word(l, 'I'), word(l, 'J')) {
                        p.arcs.push([at[0] + i, at[1] + j]);
                    }
                }
                at = [x, y];
            }
        }
        out.push(paths);
    }
    out
}

/// The contours of DEMO-003 (`plate_with_five_holes`) a part's paths cut, by
/// part-info's numbers: the biggest cut is the outline (6), each hole is
/// known by how far it is from the outline's centre (1–5: 110, 60, 10, 40
/// and 100 mm, however the part is turned or mirrored), a mark is 7.
fn five_holes_numbers(paths: &[ReadPath]) -> Vec<u64> {
    let outline = paths.iter().filter(|p| !p.mark).max_by(|a, b| a.size().total_cmp(&b.size())).unwrap();
    let c = outline.centre();
    paths
        .iter()
        .map(|p| {
            if p.mark {
                return 7;
            }
            if std::ptr::eq(p, outline) {
                return 6;
            }
            let q = p.centre();
            let d = ((q[0] - c[0]).powi(2) + (q[1] - c[1]).powi(2)).sqrt();
            [(1, 110.0), (2, 60.0), (3, 10.0), (4, 40.0), (5, 100.0)].into_iter().min_by(|a, b| (a.1 - d).abs().total_cmp(&(b.1 - d).abs())).unwrap().0
        })
        .collect()
}

/// A job with DEMO-003 (`plate_with_five_holes`, its line on layer MARK)
/// ordered by hand as `order`, `copies` placed at (x, y, angle, mirrored).
fn ordered_plate_job(d: &Path, blm: bool, order: &str, copies: &[(i64, i64, i64, bool)]) -> Session {
    let mut ctx = Ctx::builtin();
    ctx.blm.on = blm;
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(d.join("ordered.snjob").to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 3, "force": true}));
    call(&mut s, "import-drawing", None, json!({"path": plate_with_five_holes(d).to_str().unwrap(), "qty": copies.len(), "layers": "MARK=mark"}));
    call(&mut s, "edit-part", None, json!({"part": 1, "mirror": true}));
    if !order.is_empty() {
        call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": order}));
    }
    for &(x, y, angle, mirror) in copies {
        call(&mut s, "place", None, json!({"part": 1, "x": x, "y": y, "angle": angle, "mirror": mirror}));
    }
    s
}

/// The sheet's G-code program, and each placed part's contours in the order
/// it cuts and marks them (part-info's numbers).
fn iso_order(s: &mut Session, sheet: usize) -> Vec<(usize, Vec<u64>)> {
    let text = call(s, "program", None, json!({"sheet": sheet}))["data"].as_str().unwrap().to_string();
    iso_paths(&text).iter().map(|(p, paths)| (*p, five_holes_numbers(paths))).collect()
}

/// Verify Machining finds nothing wrong on any sheet.
fn verify_clean(s: &mut Session) {
    let v = call(s, "verify", None, json!({}));
    assert!(v["data"].as_array().unwrap().iter().all(|r| r["correct"] == true), "{v}");
}

/// Copies turned 90°, 180° and 270°, and mirrored.
const TURNED: [(i64, i64, i64, bool); 4] = [(50, 50, 90, false), (400, 50, 180, false), (50, 500, 270, true), (400, 500, 0, true)];

#[test]
fn every_copy_of_a_part_is_cut_in_its_hand_set_order_turned_or_mirrored() {
    let d = dir("sheet_order_turned");
    let mut s = ordered_plate_job(&d, false, "3, 1, 2", &TURNED);
    // CO8: holes 3, 1, 2 as set by hand, then the rest in the automatic order
    // (the mark, holes 4 and 5), the outline last: what part-info says.
    let want = vec![3, 1, 2, 7, 4, 5, 6];
    assert_eq!(part_cut_order(&mut s, 1).0, want);
    let got = iso_order(&mut s, 1);
    assert_eq!(got.len(), 4);
    for (part, order) in got {
        assert_eq!(order, want, "copy #{part}");
    }
    verify_clean(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_lc5_set_writes_each_copy_in_its_hand_set_order() {
    let d = dir("sheet_order_lc5");
    let mut s = ordered_plate_job(&d, true, "3, 1, 2", &TURNED);
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    // The plain copies share one subprogram, the mirrored ones another, each
    // called turned for its second copy (BL37, BL81), each writing the
    // contours in the part's cut order (CO8, CO9).
    let subs = lc5_paths(&text);
    assert_eq!(subs.len(), 2, "{text}");
    assert_eq!(text.lines().filter(|l| l.starts_with("ORIG(") && !l.ends_with(",0)")).count(), 2, "{text}");
    for paths in &subs {
        assert_eq!(five_holes_numbers(paths), vec![3, 1, 2, 7, 4, 5, 6], "{text}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// A point on the edge of DEMO-003's hole `k` (1–5) where `pl` puts it.
fn five_holes_edge(pl: Placed, k: usize) -> [f64; 2] {
    let (x, r) = [(40.0, 10.0), (90.0, 5.0), (140.0, 10.0), (190.0, 5.0), (250.0, 15.0)][k - 1];
    pl.map([x + r, 50.0])
}

#[test]
fn a_sheet_pick_wins_on_its_sheet_and_the_rest_follows_the_parts_order() {
    let d = dir("sheet_order_picks");
    // Sheet 1: two copies turned 90°; sheet 2: one mirrored.
    let mut s = ordered_plate_job(&d, false, "3, 1, 2", &[(50, 50, 90, false), (400, 50, 90, false)]);
    call(&mut s, "place", None, json!({"part": 1, "sheet": "new", "x": 50, "y": 50, "mirror": true}));
    let turned = |x: f64| Placed { part: 0, x, y: 50.0, w: 100.0, h: 300.0, turns: 1, mirror: false, spin: Default::default() };
    let mirrored = Placed { part: 0, x: 50.0, y: 50.0, w: 300.0, h: 100.0, turns: 0, mirror: true, spin: Default::default() };
    // CO10: hole 2, which the part's order names, picked on sheet 2: cut
    // first there, then the rest in the part's order (3, 1, the mark, 4, 5),
    // the outline last.
    let at = five_holes_edge(mirrored, 2);
    call(&mut s, "cut-order", None, json!({"mode": "pick", "sheet": 2, "x": at[0], "y": at[1], "tol": 1}));
    assert_eq!(iso_order(&mut s, 2), vec![(1, vec![2, 3, 1, 7, 4, 5, 6])]);
    // Sheet 1 keeps the part's order on the copy nobody picked; on the other
    // copy hole 4, which the order doesn't name, is picked and goes first.
    assert_eq!(iso_order(&mut s, 1), vec![(1, vec![3, 1, 2, 7, 4, 5, 6]), (2, vec![3, 1, 2, 7, 4, 5, 6])]);
    let at = five_holes_edge(turned(400.0), 4);
    call(&mut s, "cut-order", None, json!({"mode": "pick", "sheet": 1, "x": at[0], "y": at[1], "tol": 1}));
    let got = iso_order(&mut s, 1);
    assert_eq!(got, vec![(2, vec![4, 3, 1, 2, 7, 5, 6]), (1, vec![3, 1, 2, 7, 4, 5, 6])]);
    assert_eq!(iso_order(&mut s, 2), vec![(1, vec![2, 3, 1, 7, 4, 5, 6])], "the other sheet keeps its own pick");
    verify_clean(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_part_in_a_hole_of_an_ordered_part_is_cut_before_that_hole() {
    let d = dir("sheet_order_rings");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(d.join("rings.snjob").to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": frame_with_window(&d).to_str().unwrap(), "qty": 3, "layers": "MARK=mark"}));
    call(&mut s, "add-shape", None, json!({"shape": "plate-hole", "w": 150, "h": 80, "qty": 3, "name": "DEMO-INNER"}));
    assert_eq!(part_cut_order(&mut s, 1), (vec![4, 1, 2, 3], vec![]), "the mark, the window, the Ø16 hole, the outline");
    // The Ø16 hole by hand, then the window: the part in the window still
    // goes before the window (CO1, CO2).
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": "2, 1"}));
    for sheet in 1..=3 {
        let new = if sheet == 1 { json!({"part": 1, "x": 50, "y": 50}) } else { json!({"part": 1, "sheet": "new", "x": 50, "y": 50}) };
        call(&mut s, "place", None, new);
        call(&mut s, "place", None, json!({"part": 2, "sheet": sheet.to_string(), "x": 110, "y": 110}));
    }
    // Sheet 2: the frame's outline picked; sheet 3: its window.
    call(&mut s, "cut-order", None, json!({"mode": "pick", "sheet": 2, "x": 50, "y": 150, "tol": 1}));
    call(&mut s, "cut-order", None, json!({"mode": "pick", "sheet": 3, "x": 90, "y": 150, "tol": 1}));
    // The frame's contours by size: outline 3, window 1, hole 2; its mark 4.
    // The inner part: its hole, then its outline.
    let frame = |p: &[ReadPath]| -> Vec<u64> {
        p.iter().map(|q| if q.mark { 4 } else if q.size() > 50_000.0 { 3 } else if q.size() > 10_000.0 { 1 } else { 2 }).collect()
    };
    let inner = |p: &[ReadPath]| -> Vec<&str> { p.iter().map(|q| if q.size() > 10_000.0 { "outline" } else { "hole" }).collect() };
    let runs = |sheet: usize, s: &mut Session| -> Vec<(usize, usize)> {
        // (placed part, paths in a row) as the program cuts them.
        let text = call(s, "program", None, json!({"sheet": sheet}))["data"].as_str().unwrap().to_string();
        let mut out: Vec<(usize, usize)> = vec![];
        let mut part = 0;
        for l in text.lines() {
            if let Some(r) = l.strip_prefix("( PART ") {
                part = r.split(' ').next().unwrap().parse().unwrap();
            }
            if l.contains("M07 ( PIERCE") || l.contains("M10 ( MARK ON )") {
                match out.last_mut() {
                    Some(o) if o.0 == part => o.1 += 1,
                    _ => out.push((part, 1)),
                }
            }
        }
        out
    };
    let paths = |sheet: usize, s: &mut Session| iso_paths(call(s, "program", None, json!({"sheet": sheet}))["data"].as_str().unwrap());
    for sheet in 1..=3 {
        let p = paths(sheet, &mut s);
        let f = p.iter().find(|x| x.0 == 1).unwrap();
        let i = p.iter().find(|x| x.0 == 2).unwrap();
        assert_eq!(inner(&i.1), vec!["hole", "outline"], "sheet {sheet}");
        let (want, order) = match sheet {
            // CO1: the part in the window first, then the frame in its order.
            1 => (vec![2, 1, 4, 3], vec![(2, 2), (1, 4)]),
            // CO10, CO2: the picked outline cuts the frame whole in its order,
            // the part in the window just before the window.
            2 => (vec![2, 1, 4, 3], vec![(1, 1), (2, 2), (1, 3)]),
            // The picked window first, after the part in it; then the rest
            // of the frame in its order.
            _ => (vec![1, 2, 4, 3], vec![(2, 2), (1, 4)]),
        };
        assert_eq!(frame(&f.1), want, "sheet {sheet}");
        assert_eq!(runs(sheet, &mut s), order, "sheet {sheet}");
    }
    verify_clean(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_mark_set_by_hand_between_two_holes_is_made_between_them() {
    for blm in [false, true] {
        let d = dir(&format!("sheet_order_mark_{blm}"));
        let mut s = ordered_plate_job(&d, blm, "3, 7, 1", &[(50, 50, 90, false), (400, 50, 0, true)]);
        // A text marked on the part: not a contour, so it is made with the
        // part's first cut, as before (CO9).
        call(&mut s, "text", None, json!({"mode": "add", "parts": "1", "text": "DEMO", "kind": "mark"}));
        let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
        let copies: Vec<Vec<u64>> = if blm { lc5_paths(&text).iter().map(|p| five_holes_numbers(p)).collect() } else { iso_paths(&text).iter().map(|p| five_holes_numbers(&p.1)).collect() };
        assert_eq!(copies.len(), 2, "{text}");
        for order in copies {
            // The text's strokes, then hole 3, the mark, hole 1 and the rest.
            let strokes = order.iter().take_while(|&&k| k == 7).count();
            assert!(strokes > 1, "{order:?}");
            assert_eq!(order[strokes..], [3, 7, 1, 2, 4, 5, 6], "lc5 {blm}: {order:?}");
        }
        // With no order set by hand, the marks first, as before.
        call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "clear"}));
        let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
        let first = if blm { five_holes_numbers(&lc5_paths(&text)[0]) } else { five_holes_numbers(&iso_paths(&text)[0].1) };
        let strokes = first.iter().take_while(|&&k| k == 7).count();
        assert_eq!(first[strokes..], [1, 2, 3, 4, 5, 6], "lc5 {blm}: {first:?}");
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[test]
fn a_technology_change_after_ordering_reaches_the_program() {
    let _drawn = holes_as_drawn();
    let d = dir("sheet_order_tech");
    let mut s = ordered_plate_job(&d, false, "3, 1, 2", &[(50, 50, 270, true)]);
    // CO7 on the sheet: hole 1 set to No cut leaves the order and isn't cut.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "1", "state": "no-cut"}));
    assert_eq!(iso_order(&mut s, 1), vec![(1, vec![3, 2, 7, 4, 5, 6])]);
    // Cut again, it joins the automatic part after the mark.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "1", "state": "cut"}));
    assert_eq!(iso_order(&mut s, 1), vec![(1, vec![3, 2, 7, 1, 4, 5, 6])]);
    // Hole 2 marked: it joins the automatic marks, made after hole 3.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "2", "state": "mark"}));
    assert_eq!(part_cut_order(&mut s, 1), (vec![3, 2, 7, 1, 4, 5, 6], vec![3]));
    assert_eq!(iso_order(&mut s, 1), vec![(1, vec![3, 7, 7, 1, 4, 5, 6])]);
    verify_clean(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn cut_time_and_rapid_length_follow_the_order() {
    let d = dir("sheet_order_time");
    let mut s = ordered_plate_job(&d, false, "", &[(50, 50, 0, false)]);
    let sheet = |s: &mut Session| {
        let i = call(s, "info", None, json!({}));
        let v = &i["data"]["sheets"][0];
        (v["rapid_len_mm"].as_f64().unwrap(), v["time_s"].as_f64().unwrap(), v["cut_len_mm"].as_f64().unwrap())
    };
    let part = |s: &mut Session| call(s, "part-info", None, json!({"part": 1}))["data"]["machining"]["times_s"]["rapid"].as_f64().unwrap();
    let (rapid, time, cut) = sheet(&mut s);
    let own = part(&mut s);
    // Back and forth across the plate: holes 1, 5, 2, 4, 3, about 300 mm
    // more from centre to centre than left to right.
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": "1, 5, 2, 4, 3"}));
    let (rapid2, time2, cut2) = sheet(&mut s);
    assert!(rapid2 > rapid + 200.0, "rapids {rapid} → {rapid2}");
    assert!(time2 > time, "time {time} → {time2}");
    assert_eq!(cut2, cut, "the same contours are cut");
    assert!(part(&mut s) > own, "the part's own rapid time follows it too");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_part_saved_before_contour_states_is_cut_and_marked_in_its_hand_set_order() {
    let d = dir("sheet_order_old_part");
    let job = d.join("old.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "material": "mild steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": plate_with_five_holes(&d).to_str().unwrap(), "qty": 1, "layers": "MARK=mark"}));
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    // Saved before contour states, with a closed marking square after its
    // marking line: numbered 1–5 holes, 6 the square, 7 the outline, 8 the line.
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    let geo = v["parts"][0]["custom"].as_object_mut().unwrap();
    geo.remove("contours");
    geo["marks"].as_array_mut().unwrap().push(json!([[200.0, 60.0], [220.0, 60.0], [220.0, 80.0], [200.0, 80.0], [200.0, 60.0]]));
    std::fs::write(&job, serde_json::to_string(&v).unwrap()).unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "info", Some(jp), json!({}));
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": "3, 6, 1"}));
    assert_eq!(part_cut_order(&mut s, 1).0, vec![3, 6, 1, 8, 2, 4, 5, 7]);
    // On the sheet: hole 3, the square, hole 1, the line, the rest.
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let paths = &iso_paths(&text)[0].1;
    assert_eq!(five_holes_numbers(paths), vec![3, 7, 1, 7, 2, 4, 5, 6], "{text}");
    let marks: Vec<bool> = paths.iter().filter(|p| p.mark).map(|p| p.size() > 100.0).collect();
    assert_eq!(marks, vec![true, false], "the square, then the line");
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Whole parts swept or boxed into a sheet's cut order (MAC-5, MM8, MM9).
// ---------------------------------------------------------------------------

/// The placed parts in the order a G-code program first cuts them.
fn iso_parts(s: &mut Session, sheet: usize) -> Vec<usize> {
    iso_order(s, sheet).iter().map(|p| p.0).collect()
}

#[test]
fn parts_taken_whole_are_cut_first_in_that_order_each_in_its_own_order() {
    let d = dir("sheet_parts_items");
    let mut s = ordered_plate_job(&d, false, "3, 1, 2", &TURNED);
    let want = vec![3, 1, 2, 7, 4, 5, 6];
    // The automatic order: their order on the sheet (CO31).
    assert_eq!(iso_parts(&mut s, 1), vec![1, 2, 3, 4], "the automatic order");
    // MM8: #4, #2 and #1, as a sweep would take them; #3 follows on its own.
    let r = call(&mut s, "cut-order", None, json!({"mode": "parts", "items": "4, 2, 1"}));
    assert_eq!(r["data"]["added"], json!([4, 2, 1]), "{r}");
    let got = iso_order(&mut s, 1);
    assert_eq!(got.iter().map(|p| p.0).collect::<Vec<_>>(), vec![4, 2, 1, 3]);
    for (part, order) in got {
        assert_eq!(order, want, "copy #{part}, turned or mirrored, in its own order");
    }
    // Their contours start where the automatic ones would: none is a
    // contour picked by hand.
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    assert!(!text.contains("MANUAL CUT"), "{text}");
    verify_clean(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

/// Where `TURNED` puts each copy (#1–#4).
fn turned_copy(k: usize) -> Placed {
    let (x, y, w, h, turns, mirror) = [(50.0, 50.0, 100.0, 300.0, 1, false), (400.0, 50.0, 300.0, 100.0, 2, false), (50.0, 500.0, 100.0, 300.0, 3, true), (400.0, 500.0, 300.0, 100.0, 0, true)][k - 1];
    Placed { part: 0, x, y, w, h, turns, mirror, spin: Default::default() }
}

/// (placed part, paths in a row) in the order a G-code program cuts and
/// marks them.
fn part_runs(s: &mut Session, sheet: usize) -> Vec<(usize, usize)> {
    let text = call(s, "program", None, json!({"sheet": sheet}))["data"].as_str().unwrap().to_string();
    let mut out: Vec<(usize, usize)> = vec![];
    let mut part = 0;
    for l in text.lines() {
        if let Some(r) = l.strip_prefix("( PART ") {
            part = r.split(' ').next().unwrap().parse().unwrap();
        }
        if l.contains("M07 ( PIERCE") || l.contains("M10 ( MARK ON )") {
            match out.last_mut() {
                Some(o) if o.0 == part => o.1 += 1,
                _ => out.push((part, 1)),
            }
        }
    }
    out
}

#[test]
fn a_sweep_and_a_box_take_parts_and_undo_takes_back_one_command() {
    let d = dir("sheet_parts_sweep_box");
    let mut s = ordered_plate_job(&d, false, "3, 1, 2", &TURNED);
    let want = vec![3, 1, 2, 7, 4, 5, 6];
    // A sweep from #2's far edge to the left, over #1, then up over #3.
    let r = call(&mut s, "cut-order", None, json!({"mode": "parts", "points": "700,100; 100,100; 100,650"}));
    assert_eq!(r["data"]["added"], json!([2, 1, 3]), "{r}");
    // Then a click on hole 4 of #4: one contour, cut after the sweep.
    let at = five_holes_edge(turned_copy(4), 4);
    call(&mut s, "cut-order", None, json!({"mode": "pick", "x": at[0], "y": at[1], "tol": 1}));
    assert_eq!(iso_order(&mut s, 1), vec![(2, want.clone()), (1, want.clone()), (3, want.clone()), (4, vec![4, 3, 1, 2, 7, 5, 6])]);
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    assert_eq!(text.matches("MANUAL CUT").count(), 1, "only the clicked hole is a contour picked by hand");
    verify_clean(&mut s);
    // MM9: undo takes back the click, then the whole sweep.
    assert_eq!(call(&mut s, "cut-order", None, json!({"mode": "undo"}))["message"], "Last manual pick removed.");
    assert_eq!(iso_parts(&mut s, 1), vec![2, 1, 3, 4]);
    let r = call(&mut s, "cut-order", None, json!({"mode": "undo"}));
    assert_eq!(r["message"], "Last sweep or box taken back: #2, #1 and #3 back to the automatic order.");
    assert_eq!(iso_parts(&mut s, 1), vec![1, 2, 3, 4]);
    assert!(err(&mut s, "cut-order", json!({"mode": "undo"})).contains("No manual picks"));
    // A box round #1 and #2, and half of #4: #1 and #2, in the automatic order.
    let r = call(&mut s, "cut-order", None, json!({"mode": "parts", "box": "720,0; 0,420"}));
    assert_eq!(r["data"]["added"], json!([1, 2]), "{r}");
    assert_eq!(iso_parts(&mut s, 1), vec![1, 2, 3, 4]);
    for (part, order) in iso_order(&mut s, 1) {
        assert_eq!(order, want, "copy #{part}");
    }
    verify_clean(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_box_with_touching_takes_every_part_it_touches() {
    // SW1: an agent's box takes the parts wholly inside it, or with
    // touching=true every part it touches, as a box dragged to the left on
    // the sheet does; both in the automatic order (MM9).
    let d = dir("sheet_parts_box_touching");
    let mut s = ordered_plate_job(&d, false, "3, 1, 2", &TURNED);
    // Up to Y 550: round #1 and #2, and over the lower ends of #3 and #4.
    let r = call(&mut s, "cut-order", None, json!({"mode": "parts", "box": "0,0; 720,550"}));
    assert_eq!(r["data"]["added"], json!([1, 2]), "{r}");
    call(&mut s, "cut-order", None, json!({"mode": "undo"}));
    let r = call(&mut s, "cut-order", None, json!({"mode": "parts", "box": "0,0; 720,550", "touching": true}));
    assert_eq!(r["data"]["added"], json!([1, 2, 3, 4]), "{r}");
    assert_eq!(iso_parts(&mut s, 1), vec![1, 2, 3, 4]);
    verify_clean(&mut s);
    // Over open sheet it touches nothing: refused, nothing changes.
    call(&mut s, "cut-order", None, json!({"mode": "clear"}));
    let e = err(&mut s, "cut-order", json!({"mode": "parts", "box": "180,400; 350,450", "touching": true}));
    assert!(e.starts_with("No part there"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_sweep_over_parts_already_picked_skips_them_and_takes_the_rest_of_a_part_with_a_hole_picked() {
    let d = dir("sheet_parts_picked");
    let mut s = ordered_plate_job(&d, false, "3, 1, 2", &TURNED);
    // Hole 4 of #2 clicked; #3's outline clicked, which cuts it whole.
    let at = five_holes_edge(turned_copy(2), 4);
    call(&mut s, "cut-order", None, json!({"mode": "pick", "x": at[0], "y": at[1], "tol": 1}));
    call(&mut s, "cut-order", None, json!({"mode": "pick", "x": 50, "y": 650, "tol": 1}));
    // An agent names #3, #2 and #1: #3 is already cut whole by the picks
    // and skipped; the rest of #2 is taken whole here, then #1.
    let r = call(&mut s, "cut-order", None, json!({"mode": "parts", "items": "3, 2, 1"}));
    assert_eq!((r["data"]["added"].clone(), r["data"]["skipped"].clone()), (json!([2, 1]), json!([3])), "{r}");
    assert!(r["message"].as_str().unwrap().contains("#3 is already picked"), "{r}");
    assert_eq!(part_runs(&mut s, 1), vec![(2, 1), (3, 7), (2, 6), (1, 7), (4, 7)]);
    assert_eq!(iso_order(&mut s, 1)[0], (2, vec![4, 3, 1, 2, 7, 5, 6]));
    // Only parts already picked: refused, and nothing changes.
    let e = err(&mut s, "cut-order", json!({"mode": "parts", "items": "3, 1"}));
    assert!(e.contains("#3 and #1 are already picked"), "{e}");
    assert_eq!(part_runs(&mut s, 1), vec![(2, 1), (3, 7), (2, 6), (1, 7), (4, 7)]);
    // A sweep over open sheet takes nothing.
    let e = err(&mut s, "cut-order", json!({"mode": "parts", "points": "800,300; 1400,900"}));
    assert!(e.starts_with("No part there"), "{e}");
    verify_clean(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_sweep_across_a_frame_and_the_part_in_its_window_cuts_that_part_before_the_window() {
    let d = dir("sheet_parts_frame");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(d.join("frames.snjob").to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": frame_with_window(&d).to_str().unwrap(), "qty": 2, "layers": "MARK=mark"}));
    call(&mut s, "add-shape", None, json!({"shape": "plate-hole", "w": 150, "h": 80, "qty": 1, "name": "DEMO-INNER"}));
    // The frame: the Ø16 hole by hand, then the window (the mark, the outline after).
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": "2, 1"}));
    call(&mut s, "place", None, json!({"part": 1, "x": 500, "y": 50}));
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    call(&mut s, "place", None, json!({"part": 2, "x": 110, "y": 110}));
    // Across #2 (the frame at the left), its window and #3 sitting in it,
    // then on to #1: as passed, #2, #3, #1.
    let r = call(&mut s, "cut-order", None, json!({"mode": "parts", "points": "50,150; 200,150; 200,300; 600,300; 600,200"}));
    assert_eq!(r["data"]["added"], json!([2, 3, 1]), "{r}");
    // CO2: #2's Ø16 hole, then #3 whole before the window, then the
    // window, the mark and the outline; then #1.
    assert_eq!(part_runs(&mut s, 1), vec![(2, 1), (3, 2), (2, 3), (1, 4)]);
    verify_clean(&mut s);
    // A box round #3 alone takes it; round #2 and #3, #3 goes first (CO1).
    call(&mut s, "cut-order", None, json!({"mode": "clear"}));
    let r = call(&mut s, "cut-order", None, json!({"mode": "parts", "box": "40,40; 360,260"}));
    assert_eq!(r["data"]["added"], json!([3, 2]), "{r}");
    assert_eq!(part_runs(&mut s, 1), vec![(3, 2), (2, 4), (1, 4)]);
    verify_clean(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

/// The order an LC5 sheet program calls its parts: each call's ORIG.
fn lc5_calls(text: &str) -> Vec<[f64; 2]> {
    let main = text.split("; ==== ").nth(1).unwrap();
    main.lines()
        .filter_map(|l| l.trim().strip_prefix("ORIG(")?.strip_suffix(')').map(|a| a.split(',').map(|v| v.parse::<f64>().unwrap()).collect::<Vec<_>>()))
        .map(|v| [v[0], v[1]])
        .collect()
}

#[test]
fn the_lc5_set_calls_parts_taken_whole_in_that_order_each_in_its_own_order() {
    let d = dir("sheet_parts_lc5");
    let mut s = ordered_plate_job(&d, true, "3, 1, 2", &TURNED);
    let corners = |s: &mut Session| -> Vec<usize> {
        let text = call(s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
        lc5_call_boxes(&text).iter().map(|b| nearest_corner([b[0], b[1]], &(1..=4).map(|k| [turned_copy(k).x, turned_copy(k).y]).collect::<Vec<_>>()).map_or(0, |k| k + 1)).collect()
    };
    // The automatic order: their order on the sheet (CO31).
    assert_eq!(corners(&mut s), vec![1, 2, 3, 4], "the automatic order");
    call(&mut s, "cut-order", None, json!({"mode": "parts", "items": "4, 2, 1"}));
    // `program` reads the set back before showing it (BL39).
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    assert_eq!(corners(&mut s), vec![4, 2, 1, 3], "{text}");
    for paths in lc5_paths(&text) {
        assert_eq!(five_holes_numbers(&paths), vec![3, 1, 2, 7, 4, 5, 6], "{text}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn each_sheet_keeps_its_own_parts_picks_and_taking_parts_off_clears_them() {
    let d = dir("sheet_parts_sheets");
    let mut s = ordered_plate_job(&d, false, "3, 1, 2", &TURNED);
    for (x, y) in [(50, 50), (400, 50), (800, 50)] {
        let sheet = if x == 50 { "new" } else { "2" };
        call(&mut s, "place", None, json!({"part": 1, "sheet": sheet, "x": x, "y": y}));
    }
    call(&mut s, "cut-order", None, json!({"mode": "parts", "sheet": 1, "items": "4, 3"}));
    call(&mut s, "cut-order", None, json!({"mode": "parts", "sheet": 2, "points": "1100,100; 100,100"}));
    assert_eq!(iso_parts(&mut s, 1), vec![4, 3, 1, 2]);
    assert_eq!(iso_parts(&mut s, 2), vec![3, 2, 1]);
    // MM7: taking a part off sheet 1 clears its picks; sheet 2 keeps its own.
    call(&mut s, "unplace", None, json!({"sheet": 1, "item": 1}));
    assert_eq!(iso_parts(&mut s, 1).len(), 3);
    let info = call(&mut s, "info", None, json!({}));
    assert_eq!(info["data"]["sheets"][0]["manual_cuts"], 0, "{info}");
    assert_eq!(info["data"]["sheets"][1]["manual_cuts"], 3, "{info}");
    assert_eq!(iso_parts(&mut s, 2), vec![3, 2, 1]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn picks_save_with_the_job_and_a_click_is_saved_as_before() {
    let d = dir("sheet_parts_saved");
    let job = d.join("ordered.snjob");
    let mut s = ordered_plate_job(&d, false, "3, 1, 2", &TURNED);
    let at = five_holes_edge(turned_copy(1), 2);
    call(&mut s, "cut-order", None, json!({"mode": "pick", "x": at[0], "y": at[1], "tol": 1}));
    call(&mut s, "cut-order", None, json!({"mode": "parts", "items": "4, 2"}));
    let before = programs(&mut s);
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    let picks = v["manual_cuts"][0].as_array().unwrap();
    // A click is saved with the fields it always had; a part taken whole
    // also says by which sweep or box.
    let keys = |p: &Value| p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&picks[0]), vec!["contour", "placed", "reverse", "start"]);
    assert_eq!((picks[1]["placed"].clone(), picks[1]["whole"].clone(), picks[2]["placed"].clone(), picks[2]["whole"].clone()), (json!(3), json!(1), json!(1), json!(1)));
    // Opened again, it writes the same programs.
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "info", Some(job.to_str().unwrap()), json!({}));
    assert_eq!(programs(&mut s), before);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_technology_change_after_a_sweep_keeps_the_parts_taken() {
    let d = dir("sheet_parts_tech");
    let mut s = ordered_plate_job(&d, false, "3, 1, 2", &TURNED);
    call(&mut s, "cut-order", None, json!({"mode": "parts", "items": "4, 2, 1"}));
    // CO7 with the sweep: hole 1 set to No cut leaves every copy's order;
    // the parts taken whole stay where the sweep put them.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": "1", "state": "no-cut"}));
    let got = iso_order(&mut s, 1);
    assert_eq!(got.iter().map(|p| p.0).collect::<Vec<_>>(), vec![4, 2, 1, 3]);
    for (part, order) in got {
        assert_eq!(order.len(), 6, "copy #{part}: {order:?}");
        assert_eq!(order.last(), Some(&6), "copy #{part}: the outline last");
    }
    verify_clean(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// A part's holes ordered by the machine's settings (MAC-53, CO14, CO15).
// ---------------------------------------------------------------------------

/// Where DEMO-HOLES has its six Ø10 holes (contours 1–6); its 300 × 200
/// outline is contour 7. Holes 3 and 6 sit 0.5 mm off their rows.
const SCATTERED: [[f64; 2]; 6] = [[250.0, 150.0], [50.0, 50.0], [150.0, 150.5], [250.0, 50.0], [50.0, 150.0], [150.0, 49.5]];

/// A made-up drawing: a 300 × 200 plate with the holes of `SCATTERED`.
fn scattered_holes(d: &Path) -> PathBuf {
    let sq = "0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n300\n20\n0\n10\n300\n20\n200\n10\n0\n20\n200\n";
    let holes: String = SCATTERED.iter().map(|c| format!("0\nCIRCLE\n8\n0\n10\n{}\n20\n{}\n30\n0\n40\n5\n", c[0], c[1])).collect();
    let p = d.join("DEMO-HOLES.dxf");
    std::fs::write(&p, format!("0\nSECTION\n2\nENTITIES\n{sq}{holes}0\nENDSEC\n0\nEOF\n")).unwrap();
    p
}

/// Where `place` puts a copy of a 300 × 200 part at (x, y), turned `angle`
/// and mirrored or not.
fn copy_at(x: f64, y: f64, angle: i64, mirror: bool) -> Placed {
    let turns = (angle / 90).rem_euclid(4) as u8;
    let (w, h) = if turns % 2 == 1 { (200.0, 300.0) } else { (300.0, 200.0) };
    Placed { part: 0, x, y, w, h, turns, mirror, spin: Default::default() }
}

/// A job with DEMO-HOLES on the machine the thread works on, written on the
/// G-code post or the LC5, with a copy placed for each of `copies` (x, y,
/// angle, mirrored, and "new" to start a new sheet or "" for the last one).
fn scattered_job(d: &Path, blm: bool, copies: &[(f64, f64, i64, bool, &str)]) -> Session {
    let mut ctx = Ctx::builtin();
    ctx.blm.on = blm;
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(d.join("holes.snjob").to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 3, "force": true}));
    call(&mut s, "import-drawing", None, json!({"path": scattered_holes(d).to_str().unwrap(), "qty": copies.len()}));
    call(&mut s, "edit-part", None, json!({"part": 1, "mirror": true}));
    for &(x, y, angle, mirror, sheet) in copies {
        let mut a = json!({"part": 1, "x": x, "y": y, "angle": angle, "mirror": mirror});
        if !sheet.is_empty() {
            a["sheet"] = json!(sheet);
        }
        call(&mut s, "place", None, a);
    }
    s
}

/// The contours of DEMO-HOLES that `paths` cut, by part-info's numbers: the
/// biggest is the outline (7), each hole is known by where `pl` puts it.
/// `origin`: where the paths are read from (an LC5 subprogram's ORIG), else
/// the sheet's origin.
fn scattered_numbers(paths: &[ReadPath], pl: Placed, origin: Option<[f64; 2]>) -> Vec<u64> {
    let outline = paths.iter().max_by(|a, b| a.size().total_cmp(&b.size())).unwrap();
    let off = origin.unwrap_or([0.0, 0.0]);
    paths
        .iter()
        .map(|p| {
            if std::ptr::eq(p, outline) {
                return 7;
            }
            let q = p.centre();
            let d = |k: usize| {
                let c = pl.map(SCATTERED[k]);
                (c[0] - off[0] - q[0]).hypot(c[1] - off[1] - q[1])
            };
            let k = (0..6).min_by(|&a, &b| d(a).total_cmp(&d(b))).unwrap();
            assert!(d(k) < 2.0, "a path at {q:?} isn't one of the holes");
            k as u64 + 1
        })
        .collect()
}

/// Each copy's contours in the order sheet `sheet`'s program cuts them, copy
/// by copy as the program reaches them: (placed part, part-info's numbers).
/// `copies` are where the sheet's copies sit, in the order placed.
fn scattered_program(s: &mut Session, sheet: usize, copies: &[Placed]) -> Vec<(usize, Vec<u64>)> {
    let text = call(s, "program", None, json!({"sheet": sheet}))["data"].as_str().unwrap().to_string();
    if text.contains("INITPART") {
        // One subprogram per copy (BL37), here one copy per sheet.
        let subs = lc5_paths(&text);
        let origins = lc5_calls(&text);
        assert_eq!(subs.len(), copies.len(), "{text}");
        return subs.iter().zip(copies).zip(origins).enumerate().map(|(k, ((p, pl), o))| (k + 1, scattered_numbers(p, *pl, Some(o)))).collect();
    }
    iso_paths(&text).iter().map(|(part, paths)| (*part, scattered_numbers(paths, copies[*part - 1], None))).collect()
}

/// A copy turned 0°, 90°, 180°, 270° and mirrored, each on its own sheet at
/// (20, 20), so the head comes to each from the sheet's origin.
const TURNS: [(i64, bool); 5] = [(0, false), (90, false), (180, false), (270, false), (0, true)];

/// The order every copy of `TURNS` is cut in, sheet by sheet.
fn turned_orders(d: &Path, blm: bool) -> (Session, Vec<Vec<u64>>) {
    let copies: Vec<(f64, f64, i64, bool, &str)> = TURNS.iter().enumerate().map(|(k, &(a, m))| (20.0, 20.0, a, m, if k == 0 { "" } else { "new" })).collect();
    let mut s = scattered_job(d, blm, &copies);
    let got = TURNS
        .iter()
        .enumerate()
        .map(|(k, &(a, m))| {
            let order = scattered_program(&mut s, k + 1, &[copy_at(20.0, 20.0, a, m)]);
            assert_eq!(order.len(), 1);
            order[0].1.clone()
        })
        .collect();
    (s, got)
}

#[test]
fn with_order_mode_none_a_parts_holes_keep_its_own_order_turned_or_not() {
    let _m = on_machine("B565 0\n");
    for blm in [false, true] {
        let d = dir(&format!("holes_none_{blm}"));
        let (mut s, got) = turned_orders(&d, blm);
        // CO14: the part's own contour order, as before the setting.
        assert_eq!(part_cut_order(&mut s, 1), (vec![1, 2, 3, 4, 5, 6, 7], vec![]));
        for (order, turn) in got.iter().zip(TURNS) {
            assert_eq!(order, &vec![1, 2, 3, 4, 5, 6, 7], "lc5 {blm}, {turn:?}");
        }
        verify_clean(&mut s);
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[test]
fn by_proximity_cuts_the_nearest_hole_next_where_each_copy_sits() {
    // No machine file: the original's default, By proximity (CO20).
    for blm in [false, true] {
        let d = dir(&format!("holes_proximity_{blm}"));
        let (mut s, got) = turned_orders(&d, blm);
        // CO21 as drawn, the head at the drawing's origin (CO27): hole 2 at
        // (50, 50), then 5 straight above it (hole 6 is as near, within the
        // linear tolerance, but no nearer sideways, so the first met stays),
        // 3, 1, 4 and 6.
        assert_eq!(part_cut_order(&mut s, 1), (vec![2, 5, 3, 1, 4, 6, 7], vec![]));
        // On the sheet, where each copy sits (CO14): turned 90° hole 5 is
        // nearest the origin; from it holes 2 and 3 are 100 mm away within
        // the tolerance, and 3 is nearer sideways, so it goes first.
        let want: [Vec<u64>; 5] = [vec![2, 5, 3, 1, 4, 6, 7], vec![5, 3, 1, 4, 6, 2, 7], vec![1, 4, 6, 2, 5, 3, 7], vec![4, 6, 2, 5, 3, 1, 7], vec![4, 1, 3, 5, 2, 6, 7]];
        for ((order, want), turn) in got.iter().zip(&want).zip(TURNS) {
            assert_eq!(order, want, "lc5 {blm}, {turn:?}");
        }
        // Both posts write it, and the LC5 reads back as planned (BL39): the
        // program call above would be refused otherwise.
        verify_clean(&mut s);
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[test]
fn the_next_copy_on_a_sheet_starts_from_where_the_head_is_and_ties_keep_the_hole_met_first() {
    let d = dir("holes_proximity_copies");
    // Two copies side by side: the second starts from the first's middle,
    // (170, 120), where its holes 2 and 5 are exactly as far and as far
    // sideways: hole 2, met first, stays.
    let mut s = scattered_job(&d, false, &[(20.0, 20.0, 0, false, ""), (400.0, 20.0, 0, false, "")]);
    let copies = [copy_at(20.0, 20.0, 0, false), copy_at(400.0, 20.0, 0, false)];
    assert_eq!(scattered_program(&mut s, 1, &copies), vec![(1, vec![2, 5, 3, 1, 4, 6, 7]), (2, vec![2, 5, 3, 1, 4, 6, 7])]);
    verify_clean(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn by_direction_cuts_rows_or_columns_from_the_start_corner_every_other_one_back() {
    let d = dir("holes_direction");
    // CO23, CO24 as drawn, from each start corner, in rows and in columns.
    for (codes, want) in [
        // Corner nearest the head (the drawing's origin): lower left. Rows
        // bottom up, every other one back; hole 6 is 0.5 mm below its row
        // and still in it.
        ("B565 2\n", vec![2, 6, 4, 1, 3, 5, 7]),
        ("B565 2\nB567 2\n", vec![2, 5, 3, 6, 4, 1, 7]),
        ("B565 2\nB566 2\nB567 2\n", vec![4, 1, 3, 6, 2, 5, 7]),
        ("B565 2\nB566 3\n", vec![1, 3, 5, 2, 6, 4, 7]),
        ("B565 2\nB566 4\n", vec![5, 3, 1, 4, 6, 2, 7]),
    ] {
        let _m = on_machine(codes);
        let mut s = scattered_job(&d, false, &[(20.0, 20.0, 0, false, "")]);
        assert_eq!(part_cut_order(&mut s, 1).0, want, "{codes:?}");
    }
    // On the sheet each copy goes bottom up from its lower left corner,
    // whichever way it is turned (CO14).
    let _m = on_machine("B565 2\n");
    for blm in [false, true] {
        let (mut s, got) = turned_orders(&d, blm);
        let want: [Vec<u64>; 5] = [vec![2, 6, 4, 1, 3, 5, 7], vec![5, 2, 6, 3, 1, 4, 7], vec![1, 3, 5, 2, 6, 4, 7], vec![4, 1, 3, 6, 2, 5, 7], vec![4, 6, 2, 5, 3, 1, 7]];
        for ((order, want), turn) in got.iter().zip(&want).zip(TURNS) {
            assert_eq!(order, want, "lc5 {blm}, {turn:?}");
        }
        verify_clean(&mut s);
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_start_corner_nearest_the_head_is_chosen_per_copy_and_a_tie_takes_the_lower_left() {
    let d = dir("holes_direction_corners");
    let _m = on_machine("B565 2\n");
    // The copy high up on the left is cut first, from the origin: lower
    // left. The head then stands at its middle (170, 700), nearest the
    // other copy's upper left corner: rows from the top down.
    let placed = [(20.0, 600.0, 0, false, ""), (400.0, 20.0, 0, false, "")];
    let copies = [copy_at(20.0, 600.0, 0, false), copy_at(400.0, 20.0, 0, false)];
    let mut s = scattered_job(&d, false, &placed);
    assert_eq!(scattered_program(&mut s, 1, &copies), vec![(1, vec![2, 6, 4, 1, 3, 5, 7]), (2, vec![5, 3, 1, 4, 6, 2, 7])]);
    // Start corner 1 fixes the lower left for both.
    drop(_m);
    let _m = on_machine("B565 2\nB566 1\n");
    assert_eq!(scattered_program(&mut s, 1, &copies), vec![(1, vec![2, 6, 4, 1, 3, 5, 7]), (2, vec![2, 6, 4, 1, 3, 5, 7])]);
    // A copy above the first: from (170, 120) its lower left and lower
    // right corners are as near, and the lower left wins (lower right
    // would cut 4, 6, 2 first).
    drop(_m);
    let _m = on_machine("B565 2\n");
    let mut s = scattered_job(&d, false, &[(20.0, 20.0, 0, false, ""), (20.0, 300.0, 0, false, "")]);
    let copies = [copy_at(20.0, 20.0, 0, false), copy_at(20.0, 300.0, 0, false)];
    assert_eq!(scattered_program(&mut s, 1, &copies), vec![(1, vec![2, 6, 4, 1, 3, 5, 7]), (2, vec![2, 6, 4, 1, 3, 5, 7])]);
    verify_clean(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_hole_on_the_orthogonality_tolerances_edge_is_in_the_row() {
    let d = dir("holes_direction_tolerance");
    // Holes 3 and 6 are 0.5 mm off their rows: at 0.5 mm they are in them,
    // at 0.49 mm each is a row of its own.
    for (tol, want) in [("1", vec![2, 6, 4, 1, 3, 5, 7]), ("0.5", vec![2, 6, 4, 1, 3, 5, 7]), ("0.49", vec![6, 4, 2, 5, 1, 3, 7])] {
        let _m = on_machine(&format!("B565 2\nB568 {tol}\n"));
        let mut s = scattered_job(&d, false, &[(20.0, 20.0, 0, false, "")]);
        assert_eq!(part_cut_order(&mut s, 1).0, want, "tolerance {tol}");
        assert_eq!(scattered_program(&mut s, 1, &[copy_at(20.0, 20.0, 0, false)]), vec![(1, want)], "tolerance {tol}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_hand_set_order_wins_for_the_holes_it_names_and_the_rest_follow_the_setting() {
    let d = dir("holes_hand_set");
    // By proximity (the default): hole 4 by hand, then the nearest from it.
    let mut s = scattered_job(&d, false, &[(20.0, 20.0, 0, false, ""), (20.0, 20.0, 90, false, "new")]);
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": "4"}));
    assert_eq!(part_cut_order(&mut s, 1), (vec![4, 1, 3, 5, 2, 6, 7], vec![4]));
    assert_eq!(scattered_program(&mut s, 1, &[copy_at(20.0, 20.0, 0, false)]), vec![(1, vec![4, 1, 3, 5, 2, 6, 7])]);
    // Turned 90°: hole 4 still first, the rest by proximity where it sits.
    assert_eq!(scattered_program(&mut s, 2, &[copy_at(20.0, 20.0, 90, false)]), vec![(1, vec![4, 6, 2, 5, 3, 1, 7])]);
    // A bulk command adds the holes in the order part-info shows (CO5).
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "all-cut"}));
    assert_eq!(part_cut_order(&mut s, 1), (vec![4, 1, 3, 5, 2, 6, 7], vec![4, 1, 3, 5, 2, 6, 7]));
    // Now set by hand, every copy keeps it, turned or not.
    assert_eq!(scattered_program(&mut s, 2, &[copy_at(20.0, 20.0, 90, false)]), vec![(1, vec![4, 1, 3, 5, 2, 6, 7])]);
    verify_clean(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_hole_picked_in_manual_cutting_goes_first_and_the_rest_go_nearest_from_it() {
    let d = dir("holes_manual_pick");
    let mut s = scattered_job(&d, false, &[(20.0, 20.0, 0, false, "")]);
    let copies = [copy_at(20.0, 20.0, 0, false)];
    // Hole 3 picked on its right edge (175, 170.5): the head is there after
    // it, nearest hole 1.
    call(&mut s, "cut-order", None, json!({"mode": "pick", "sheet": 1, "x": 175, "y": 170.5, "tol": 1}));
    assert_eq!(scattered_program(&mut s, 1, &copies), vec![(1, vec![3, 1, 4, 6, 2, 5, 7])]);
    let _m = on_machine("B565 0\n");
    assert_eq!(scattered_program(&mut s, 1, &copies), vec![(1, vec![3, 1, 2, 4, 5, 6, 7])]);
    verify_clean(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

/// DEMO-HOLES as drawn at (20, 20) with hole 2 (its lower left) set by
/// hand, and on the sheet hole 2 picked, then hole 4 (its lower right): the
/// head stands at hole 4 when the rest of the part comes (CO10, CO14).
fn hand_set_hole_picked_then_another(d: &Path) -> Session {
    let mut s = scattered_job(d, false, &[(20.0, 20.0, 0, false, "")]);
    call(&mut s, "part-cut-order", None, json!({"part": 1, "mode": "add", "contours": "2"}));
    call(&mut s, "cut-order", None, json!({"mode": "pick", "sheet": 1, "x": 65, "y": 70, "tol": 1}));
    call(&mut s, "cut-order", None, json!({"mode": "pick", "sheet": 1, "x": 265, "y": 70, "tol": 1}));
    s
}

/// By proximity from the pick on hole 4's left edge (265, 70): hole 6 at
/// (170, 69.5), 3 above it, then 1 and 5 exactly as far (1 met first). Taken
/// from hole 2, where the order set by hand put it before the picks, the
/// rest would be 5, 3, 1, 6.
const AFTER_THE_PICKS: [u64; 7] = [2, 4, 6, 3, 1, 5, 7];

#[test]
fn after_picks_the_rest_of_a_part_follows_from_the_last_pick_not_from_a_hand_set_hole_already_cut() {
    let d = dir("holes_after_picks");
    let mut s = hand_set_hole_picked_then_another(&d);
    let copies = [copy_at(20.0, 20.0, 0, false)];
    assert_eq!(scattered_program(&mut s, 1, &copies), vec![(1, AFTER_THE_PICKS.to_vec())]);
    verify_clean(&mut s);
    // None: the rest in the part's own order, as before.
    let _m = on_machine("B565 0\n");
    assert_eq!(scattered_program(&mut s, 1, &copies), vec![(1, vec![2, 4, 1, 3, 5, 6, 7])]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_rest_of_a_part_taken_whole_after_picks_follows_from_the_last_pick() {
    let d = dir("holes_whole_after_picks");
    let copies = [copy_at(20.0, 20.0, 0, false)];
    // A box round the part, then a sweep across it, each after the picks
    // (MM8, MM9): the part is cut whole there, from the last pick.
    for parts in [json!({"mode": "parts", "sheet": 1, "box": "10,10; 330,230"}), json!({"mode": "parts", "sheet": 1, "points": "10,120; 330,120"})] {
        let mut s = hand_set_hole_picked_then_another(&d);
        call(&mut s, "cut-order", None, parts.clone());
        let info = call(&mut s, "info", None, json!({}));
        assert_eq!(info["data"]["sheets"][0]["manual_cuts"], 3, "{parts}: {info}");
        assert_eq!(scattered_program(&mut s, 1, &copies), vec![(1, AFTER_THE_PICKS.to_vec())], "{parts}");
        verify_clean(&mut s);
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_frames_holes_follow_the_setting_and_the_part_in_its_window_still_goes_before_the_window() {
    let d = dir("holes_frame");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(d.join("frame.snjob").to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": frame_with_window(&d).to_str().unwrap(), "qty": 1, "layers": "MARK=mark"}));
    call(&mut s, "add-shape", None, json!({"shape": "plate-hole", "w": 150, "h": 80, "qty": 1, "name": "DEMO-INNER"}));
    call(&mut s, "edit-part", None, json!({"part": 1, "mirror": true}));
    // The frame mirrored: its Ø16 hole on the left (80, 150), the window
    // (110–310, 90–210) holding the inner part. Its outline picked: it is
    // cut whole, its holes nearest first from the origin.
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50, "mirror": true}));
    call(&mut s, "place", None, json!({"part": 2, "x": 130, "y": 110}));
    call(&mut s, "cut-order", None, json!({"mode": "pick", "sheet": 1, "x": 50, "y": 150, "tol": 1}));
    // The frame's paths by size: outline 3, window 1, hole 2; its mark 4.
    let frame = |p: &[ReadPath]| -> Vec<u64> { p.iter().map(|q| if q.mark { 4 } else if q.size() > 50_000.0 { 3 } else if q.size() > 10_000.0 { 1 } else { 2 }).collect() };
    let runs = |s: &mut Session| -> (Vec<u64>, Vec<(usize, usize)>) {
        let text = call(s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
        let paths = iso_paths(&text);
        let order = frame(&paths.iter().find(|x| x.0 == 1).unwrap().1);
        let mut out: Vec<(usize, usize)> = vec![];
        let mut part = 0;
        for l in text.lines() {
            if let Some(r) = l.strip_prefix("( PART ") {
                part = r.split(' ').next().unwrap().parse().unwrap();
            }
            if l.contains("M07 ( PIERCE") || l.contains("M10 ( MARK ON )") {
                match out.last_mut() {
                    Some(o) if o.0 == part => o.1 += 1,
                    _ => out.push((part, 1)),
                }
            }
        }
        (order, out)
    };
    // By proximity: the mark, the Ø16 hole, then the inner part whole
    // (hole, outline) before the window, then the outline (CO2).
    assert_eq!(runs(&mut s), (vec![4, 2, 1, 3], vec![(1, 2), (2, 2), (1, 2)]));
    verify_clean(&mut s);
    // None: the window first, after the part in it.
    let _m = on_machine("B565 0\n");
    assert_eq!(runs(&mut s), (vec![4, 1, 2, 3], vec![(2, 2), (1, 4)]));
    verify_clean(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

/// A made-up 500 × 200 plate: a 60 × 60 hole (contour 1) with Ø6 holes
/// above (2) and below (7) it, a 60 × 40 hole (3) with a Ø6 hole beside it
/// (4) and a 59.9 × 15 slot above it (6), a Ø6 hole between them (5); the
/// outline is 8.
fn plate_with_big_and_small_holes(d: &Path) -> PathBuf {
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64| format!("0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n{x0}\n20\n{y0}\n10\n{x1}\n20\n{y0}\n10\n{x1}\n20\n{y1}\n10\n{x0}\n20\n{y1}\n");
    let small = |x: f64, y: f64| format!("0\nCIRCLE\n8\n0\n10\n{x}\n20\n{y}\n30\n0\n40\n3\n");
    let body = [rect(0.0, 0.0, 500.0, 200.0), rect(40.0, 70.0, 100.0, 130.0), small(70.0, 150.0), rect(300.0, 80.0, 360.0, 120.0), small(380.0, 100.0), small(200.0, 100.0), rect(280.0, 130.0, 339.9, 145.0), small(70.0, 45.0)].concat();
    let p = d.join("DEMO-SMALL.dxf");
    std::fs::write(&p, format!("0\nSECTION\n2\nENTITIES\n{body}0\nENDSEC\n0\nEOF\n")).unwrap();
    p
}

#[test]
fn with_cut_small_holes_first_the_small_holes_next_to_a_big_hole_go_before_it() {
    let d = dir("holes_small_first");
    // Big: 60 mm along X or Y, so the 60 × 60 and 60 × 40 holes are big
    // (exactly at the limit) and the 59.9 mm slot is small; a small hole
    // within 25 mm of a big hole's box is next to it (CO25).
    let limits = "B587 1\nB588 60\nB589 60\nB590 25\n";
    let order = |codes: &str| {
        let _m = on_machine(codes);
        let mut s = Session::new(Ctx::builtin());
        call(&mut s, "new", Some(d.join("small.snjob").to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 3, "force": true}));
        call(&mut s, "import-drawing", None, json!({"path": plate_with_big_and_small_holes(&d).to_str().unwrap(), "qty": 1}));
        call(&mut s, "place", None, json!({"part": 1, "x": 20, "y": 20}));
        let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
        verify_clean(&mut s);
        // The program's holes by size and place, as part-info numbers them.
        let at = [[70.0, 100.0], [70.0, 150.0], [330.0, 100.0], [380.0, 100.0], [200.0, 100.0], [309.95, 137.5], [70.0, 45.0]];
        let cut: Vec<u64> = iso_paths(&text)[0]
            .1
            .iter()
            .map(|p| {
                if p.size() > 50_000.0 {
                    return 8;
                }
                let q = p.centre();
                (0..7).min_by(|&a, &b| (at[a][0] + 20.0 - q[0]).hypot(at[a][1] + 20.0 - q[1]).total_cmp(&(at[b][0] + 20.0 - q[0]).hypot(at[b][1] + 20.0 - q[1]))).unwrap() as u64 + 1
            })
            .collect();
        (part_cut_order(&mut s, 1), cut)
    };
    // Off (the default): the part's own order under None.
    let none = vec![1, 2, 3, 4, 5, 6, 7, 8];
    assert_eq!(order("B565 0\n"), ((none.clone(), vec![]), none.clone()));
    // On, None: holes 2 and 7 before the big hole 1, hole 4 and the slot
    // before the big hole 3; hole 5 is next to neither.
    let want = vec![2, 7, 1, 4, 6, 3, 5, 8];
    assert_eq!(order(&format!("B565 0\n{limits}")), ((want.clone(), vec![]), want));
    // On, By proximity: the nearest hole each time, but a big hole only
    // after the small ones next to it.
    let want = vec![7, 2, 1, 5, 6, 4, 3, 8];
    assert_eq!(order(&format!("B565 1\n{limits}")), ((want.clone(), vec![]), want));
    // Limits at 0 (the original's defaults) make every hole big: no change.
    assert_eq!(order("B565 0\nB587 1\n"), ((none.clone(), vec![]), none));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_part_taken_whole_by_a_sweep_or_a_box_cuts_its_holes_in_the_machines_order_where_it_sits() {
    let d = dir("holes_taken_whole");
    // One copy as drawn at (20, 20) and one turned 90° at (400, 20); the
    // sheet would cut the left one first.
    let placed = [(20.0, 20.0, 0, false, ""), (400.0, 20.0, 90, false, "")];
    let copies = [copy_at(20.0, 20.0, 0, false), copy_at(400.0, 20.0, 90, false)];
    let mut s = scattered_job(&d, false, &placed);
    // A sweep from the turned copy to the other takes both whole, in that
    // order (MM8). The turned copy is cut first, its holes nearest-first
    // from the sheet's origin where it sits (CO14): as on a sheet of its
    // own. The other follows from the turned copy's middle (500, 170): its
    // right-hand hole 1 first.
    call(&mut s, "cut-order", None, json!({"mode": "parts", "sheet": 1, "points": "500,170; 170,120"}));
    let swept = vec![(2, vec![5, 3, 1, 4, 6, 2, 7]), (1, vec![1, 4, 6, 2, 5, 3, 7])];
    assert_eq!(scattered_program(&mut s, 1, &copies), swept);
    verify_clean(&mut s);
    // Order mode None: each part taken whole cuts its holes in its own order.
    {
        let _m = on_machine("B565 0\n");
        assert_eq!(scattered_program(&mut s, 1, &copies), vec![(2, vec![1, 2, 3, 4, 5, 6, 7]), (1, vec![1, 2, 3, 4, 5, 6, 7])]);
        verify_clean(&mut s);
    }
    // A box round the turned copy takes it whole (MM9): the same order.
    call(&mut s, "cut-order", None, json!({"mode": "clear", "sheet": 1}));
    call(&mut s, "cut-order", None, json!({"mode": "parts", "sheet": 1, "box": "390,10; 610,330"}));
    assert_eq!(scattered_program(&mut s, 1, &copies), swept);
    // On the LC5, a box round a turned copy on a sheet of its own; the
    // read-back passes, or the program would be refused (BL39).
    let mut s = scattered_job(&d, true, &[(400.0, 20.0, 90, false, "")]);
    call(&mut s, "cut-order", None, json!({"mode": "parts", "sheet": 1, "box": "390,10; 610,330"}));
    assert_eq!(scattered_program(&mut s, 1, &[copy_at(400.0, 20.0, 90, false)]), vec![(1, vec![5, 3, 1, 4, 6, 2, 7])]);
    verify_clean(&mut s);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_machines_report_shows_how_the_machine_orders_a_parts_holes() {
    let hole_order = |tech: Option<&str>| {
        let mut ctx = Ctx::builtin();
        if let Some(t) = tech {
            ctx.tech = crate::ct1::MachineTech::from_text(t);
        }
        let mut s = Session::new(ctx);
        call(&mut s, "machines", None, json!({}))["data"]["technology"]["hole_order"].clone()
    };
    // No machine file: the original's defaults (CO20).
    let h = hole_order(None);
    assert_eq!(h["mode"], json!("by proximity"), "{h}");
    assert_eq!((h["mode_code"].clone(), h["start_corner"].clone(), h["direction"].clone()), (json!(1), json!("nearest the head"), json!("rows")), "{h}");
    assert_eq!((h["orthogonality_tolerance_mm"].clone(), h["small_holes_first"].clone(), h["big_hole_min_length_mm"].clone()), (json!(1.0), json!(false), json!(0.0)), "{h}");
    // A made-up machine file that sets them.
    let h = hole_order(Some("# Demo laser\nB565 2\nB566 3\nB567 2\nB568 0.5\nB587 1\nB588 40\nB589 30\nB590 2.5\n"));
    assert_eq!((h["mode"].clone(), h["start_corner"].clone(), h["direction"].clone(), h["orthogonality_tolerance_mm"].clone()), (json!("by direction"), json!("upper right"), json!("columns"), json!(0.5)), "{h}");
    assert_eq!((h["small_holes_first"].clone(), h["big_hole_min_length_mm"].clone(), h["big_hole_min_width_mm"].clone(), h["big_hole_offset_mm"].clone()), (json!(true), json!(40.0), json!(30.0), json!(2.5)), "{h}");
    // Minimum heat says what the app does with it.
    let h = hole_order(Some("B565 3\n"));
    assert_eq!(h["mode"], json!("minimum heat"));
    assert!(h["cuts"].as_str().unwrap().contains("own contour order"), "{h}");
}

// ---------------------------------------------------------------------------
// The sheet and hole order changed in Settings → Machines (MAC-53, CO16, CO17).
// ---------------------------------------------------------------------------

/// The app's settings for a made-up Lantek folder in `root` whose machine
/// file holds `codes`, with `machines` (the first in use).
fn shop_settings(root: &Path, codes: &str, machines: Vec<crate::settings::Machine>) -> crate::settings::AppSettings {
    std::fs::create_dir_all(root.join("MchFiles")).unwrap();
    std::fs::write(root.join("MchFiles").join("PstAdi06.CT1"), codes).unwrap();
    crate::settings::AppSettings { lantek_dir: root.to_string_lossy().into_owned(), machines, active_machine: 0, ..Default::default() }
}

/// A made-up machine on the G-code post or the LC5, its order changed by `order`.
fn demo_machine_with(name: &str, blm: bool, order: crate::ct1::OrderChanges) -> crate::settings::Machine {
    let output = if blm { crate::settings::Output::BlmSiemens } else { crate::settings::Output::Iso };
    crate::settings::Machine { name: name.into(), output, order, ..Default::default() }
}

/// Put the session on its settings' active machine as Settings → Apply
/// does (`install_machine`: the machine file with the changes made in
/// Settings → Machines), on this test's thread only.
fn apply_machine(s: &mut Session) -> OnMachine {
    let m = s.ctx.cfg.machine();
    let tech = crate::ct1::MachineTech::for_machine(&m, &s.ctx.cfg.lantek_dir);
    s.ctx.blm = crate::engine::blm_base(&m);
    s.ctx.tech = tech.clone();
    crate::ct1::set_thread_active(Some(tech));
    OnMachine
}

/// Four 100 × 100 squares near the corners of a 1500 × 1000 sheet: #1 lower
/// left, #2 upper left, #3 lower right, #4 upper right.
/// Where each call of an LC5 sheet program puts its subprogram, in call
/// order: the box of its outline (its biggest path) on the sheet, the
/// subprogram placed by the call's ORIG point and turn (BL81).
fn lc5_call_boxes(text: &str) -> Vec<[f64; 4]> {
    let files: Vec<&str> = text.split("; ==== ").skip(1).collect();
    let main = files[0];
    let mut orig = [0.0, 0.0, 0.0];
    let mut out = vec![];
    for l in main.lines().map(str::trim) {
        if let Some(a) = l.strip_prefix("ORIG(").and_then(|a| a.strip_suffix(')')) {
            let v: Vec<f64> = a.split(',').map(|v| v.parse().unwrap()).collect();
            orig = [v[0], v[1], v[2]];
        } else if let Some(q) = l.find("_n_").filter(|_| l.contains("CALL")) {
            let sub = l[q..].rsplit("_n_").next().unwrap().trim_end_matches('"').trim_end_matches("_spf");
            let file = files.iter().find(|f| f.starts_with(&format!("{sub}.SPF"))).unwrap_or_else(|| panic!("{sub}: {text}"));
            let paths = &lc5_paths(&format!("; ==== {file}"))[0];
            let o = paths.iter().filter(|p| !p.mark).max_by(|a, b| a.size().total_cmp(&b.size())).unwrap();
            let (s, c) = orig[2].to_radians().sin_cos();
            let corners = [[o.lo[0], o.lo[1]], [o.hi[0], o.lo[1]], [o.hi[0], o.hi[1]], [o.lo[0], o.hi[1]]].map(|p| [orig[0] + p[0] * c - p[1] * s, orig[1] + p[0] * s + p[1] * c]);
            let (xs, ys) = (corners.map(|p| p[0]), corners.map(|p| p[1]));
            out.push([xs.iter().copied().fold(f64::MAX, f64::min), ys.iter().copied().fold(f64::MAX, f64::min), xs.iter().copied().fold(f64::MIN, f64::max), ys.iter().copied().fold(f64::MIN, f64::max)]);
        }
    }
    out
}

/// Which of `corners` an LC5 call's ORIG point belongs to: the nearest, as
/// the subprogram starts at the lowest-left point it writes, lead-ins
/// included (BL77), a few mm off the copy's corner.
fn nearest_corner(o: [f64; 2], corners: &[[f64; 2]]) -> Option<usize> {
    let d = |k: usize| (corners[k][0] - o[0]).hypot(corners[k][1] - o[1]);
    (0..corners.len()).min_by(|&a, &b| d(a).total_cmp(&d(b))).filter(|&k| d(k) < 25.0)
}

const SQUARES: [[f64; 2]; 4] = [[50.0, 50.0], [50.0, 850.0], [1350.0, 50.0], [1350.0, 850.0]];

fn squares_job(d: &Path, cfg: crate::settings::AppSettings) -> Session {
    let mut s = Session::new(Ctx::builtin());
    s.ctx.cfg = cfg;
    call(&mut s, "new", Some(d.join("squares.snjob").to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 3, "force": true}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100, "qty": 4, "name": "DEMO-SQUARE"}));
    for at in SQUARES {
        call(&mut s, "place", None, json!({"part": 1, "x": at[0], "y": at[1]}));
    }
    s
}

/// The squares in the order sheet 1's program cuts them: the G-code
/// program's parts, or the LC5 set's calls by where each is placed. The LC5
/// set is read back before `program` shows it (BL39).
fn squares_cut(s: &mut Session) -> Vec<usize> {
    let text = call(s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    if !text.contains("INITPART") {
        return iso_parts(s, 1);
    }
    lc5_calls(&text).iter().map(|&o| 1 + nearest_corner(o, &SQUARES).unwrap_or_else(|| panic!("{o:?}: {text}"))).collect()
}

#[test]
fn a_sheet_order_changed_in_settings_changes_the_order_the_program_cuts_the_parts_in() {
    use crate::ct1::OrderChanges;
    for blm in [false, true] {
        let d = dir(&format!("settings_sheet_order_{blm}"));
        // A made-up machine file with start bottom off (not followed, CZ6).
        let cfg = shop_settings(&d.join("Lantek"), "# Demo laser\nB110 ON\nB111 OFF\nB114 OFF\nB115 OFF\nB122 20\nB123 10\nB565 0\n", vec![demo_machine_with("Demo laser", blm, OrderChanges::default())]);
        let mut s = squares_job(&d, cfg);
        // Zone by zone (CO31 off): the zone settings below then apply.
        let cut = |s: &mut Session, c: OrderChanges| {
            s.ctx.cfg.machines[0].order = OrderChanges { as_placed: Some(false), ..c };
            let _m = apply_machine(s);
            squares_cut(s)
        };
        let corner = |left: bool, bottom: bool| OrderChanges { start_left: Some(left), start_bottom: Some(bottom), ..Default::default() };
        // The machine file's: columns from the left, each bottom up.
        assert_eq!(cut(&mut s, OrderChanges::default()), vec![1, 2, 3, 4], "lc5 {blm}");
        // Each start corner (CZ3, CO27 (c)).
        assert_eq!(cut(&mut s, corner(false, true)), vec![3, 4, 1, 2], "lc5 {blm}");
        assert_eq!(cut(&mut s, corner(true, false)), vec![2, 1, 4, 3], "lc5 {blm}");
        assert_eq!(cut(&mut s, corner(false, false)), vec![4, 3, 2, 1], "lc5 {blm}");
        // Rows, then rows and columns zig-zag in 2 × 2 zones: every other one back.
        assert_eq!(cut(&mut s, OrderChanges { rows: Some(true), ..Default::default() }), vec![1, 3, 2, 4], "lc5 {blm}");
        let two = OrderChanges { zones_x: Some(2), zones_y: Some(2), zigzag: Some(true), ..Default::default() };
        assert_eq!(cut(&mut s, OrderChanges { rows: Some(true), ..two }), vec![1, 3, 4, 2], "lc5 {blm}");
        assert_eq!(cut(&mut s, OrderChanges { zigzag: Some(false), ..two }), vec![1, 2, 3, 4], "lc5 {blm}");
        assert_eq!(cut(&mut s, two), vec![1, 2, 4, 3], "lc5 {blm}");
        // No zones (0 or 1 each way): one zone, the nearest part next from
        // the end of the last (CZ1).
        for n in [0, 1] {
            assert_eq!(cut(&mut s, OrderChanges { zones_x: Some(n), zones_y: Some(n), rows: Some(true), ..Default::default() }), vec![1, 2, 4, 3], "lc5 {blm}, {n} zones");
        }
        // Many zones: still columns from the left, each bottom up.
        assert_eq!(cut(&mut s, OrderChanges { zones_x: Some(500), zones_y: Some(500), ..Default::default() }), vec![1, 2, 3, 4], "lc5 {blm}");
        // A change equal to the file's value cuts as the file does.
        assert_eq!(cut(&mut s, OrderChanges { zones_x: Some(20), start_left: Some(true), ..Default::default() }), vec![1, 2, 3, 4], "lc5 {blm}");
        verify_clean(&mut s);
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[test]
fn the_parts_are_cut_in_their_order_on_the_sheet_unless_set_zone_by_zone() {
    use crate::ct1::OrderChanges;
    let file = |criterion: &str| format!("# Demo laser\nB110 ON\nB111 OFF\nB114 OFF\nB115 OFF\nB122 20\nB123 10\n{criterion}");
    for blm in [false, true] {
        let d = dir(&format!("sheet_order_as_placed_{blm}"));
        let mut s = Session::new(Ctx::builtin());
        s.ctx.cfg = shop_settings(&d.join("Lantek"), &file("B444 0\n"), vec![demo_machine_with("Demo laser", blm, OrderChanges::default())]);
        call(&mut s, "new", Some(d.join("placed.snjob").to_str().unwrap()), json!({"w": 1500, "h": 1000, "material": "mild steel", "thickness": 3, "force": true}));
        call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100, "qty": 4, "name": "DEMO-SQUARE"}));
        // Placed by hand: upper right, lower left, lower right, upper left.
        for k in [3, 0, 2, 1] {
            call(&mut s, "place", None, json!({"part": 1, "x": SQUARES[k][0], "y": SQUARES[k][1]}));
        }
        let cut = |s: &mut Session, c: OrderChanges| {
            s.ctx.cfg.machines[0].order = c;
            let _m = apply_machine(s);
            squares_cut(s)
        };
        // The squares by corner: the G-code program numbers them in their
        // order on the sheet, the LC5 set's calls are matched by where they sit.
        let cut = |s: &mut Session, c: OrderChanges| -> Vec<usize> { cut(s, c).into_iter().map(|k| if blm { k } else { [4, 1, 3, 2][k - 1] }).collect() };
        let placed = vec![4, 1, 3, 2];
        // CO31: the machine file's criterion 0 cuts them as placed.
        assert_eq!(cut(&mut s, OrderChanges::default()), placed, "lc5 {blm}");
        // Ticked off in Settings → Machines: zone by zone, columns from the
        // left, each bottom up (CO1, CZ6).
        assert_eq!(cut(&mut s, OrderChanges { as_placed: Some(false), ..Default::default() }), vec![1, 2, 3, 4], "lc5 {blm}");
        // A machine file with another criterion: zone by zone, unless ticked on.
        s.ctx.cfg = shop_settings(&d.join("Other"), &file("B444 1\n"), vec![demo_machine_with("Demo laser", blm, OrderChanges::default())]);
        assert_eq!(cut(&mut s, OrderChanges::default()), vec![1, 2, 3, 4], "lc5 {blm}");
        let r = call(&mut s, "machines", None, json!({}))["data"].clone();
        let sheet = &r["technology"]["sheet_order"];
        assert_eq!((sheet["parts"].clone(), sheet["from"]["parts"].clone()), (json!("zone by zone"), json!("machine file")), "{sheet}");
        assert_eq!(cut(&mut s, OrderChanges { as_placed: Some(true), ..Default::default() }), placed, "lc5 {blm}");
        let r = call(&mut s, "machines", None, json!({}))["data"].clone();
        let sheet = &r["technology"]["sheet_order"];
        assert_eq!((sheet["parts"].clone(), sheet["from"]["parts"].clone(), sheet["machine_file"]["parts"].clone()), (json!("as placed"), json!("Settings → Machines"), json!("zone by zone")), "{sheet}");
        verify_clean(&mut s);
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[test]
fn a_hole_order_changed_in_settings_changes_the_order_the_program_cuts_a_parts_holes_in() {
    use crate::ct1::OrderChanges;
    for blm in [false, true] {
        let d = dir(&format!("settings_hole_order_{blm}"));
        // The machine file: By proximity (CO20).
        let cfg = shop_settings(&d.join("Lantek"), "# Demo laser\nB565 1\n", vec![demo_machine_with("Demo laser", blm, OrderChanges::default())]);
        let mut s = scattered_job(&d, blm, &[(20.0, 20.0, 0, false, "")]);
        s.ctx.cfg = cfg;
        let copies = [copy_at(20.0, 20.0, 0, false)];
        let cut = |s: &mut Session, c: OrderChanges| {
            s.ctx.cfg.machines[0].order = c;
            let _m = apply_machine(s);
            let got = scattered_program(s, 1, &copies);
            verify_clean(s);
            got[0].1.clone()
        };
        let direction = OrderChanges { hole_mode: Some(2), ..Default::default() };
        // The same orders the machine file's settings give (CO14).
        assert_eq!(cut(&mut s, OrderChanges::default()), vec![2, 5, 3, 1, 4, 6, 7], "lc5 {blm}: by proximity");
        assert_eq!(cut(&mut s, OrderChanges { hole_mode: Some(0), ..Default::default() }), vec![1, 2, 3, 4, 5, 6, 7], "lc5 {blm}: none");
        assert_eq!(cut(&mut s, direction), vec![2, 6, 4, 1, 3, 5, 7], "lc5 {blm}: by direction");
        assert_eq!(cut(&mut s, OrderChanges { hole_columns: Some(true), ..direction }), vec![2, 5, 3, 6, 4, 1, 7], "lc5 {blm}: columns");
        assert_eq!(cut(&mut s, OrderChanges { hole_start_corner: Some(3), ..direction }), vec![1, 3, 5, 2, 6, 4, 7], "lc5 {blm}: from the upper right");
        // Holes 3 and 6 are 0.5 mm off their rows: below that each is a row of its own.
        assert_eq!(cut(&mut s, OrderChanges { orthogonality_tolerance: Some(0.49), ..direction }), vec![6, 4, 2, 5, 1, 3, 7], "lc5 {blm}: tolerance");
        // "Use the machine file": by proximity again.
        assert_eq!(cut(&mut s, OrderChanges::default()), vec![2, 5, 3, 1, 4, 6, 7], "lc5 {blm}");
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[test]
fn the_machines_report_shows_each_order_setting_in_use_and_where_it_comes_from() {
    use crate::ct1::OrderChanges;
    let d = dir("settings_order_report");
    let changed = OrderChanges { as_placed: Some(false), start_bottom: Some(false), zones_x: Some(4), zones_y: Some(0), hole_mode: Some(2), hole_columns: Some(true), small_holes_first: Some(true), big_hole_min_length: Some(40.0), ..Default::default() };
    let cfg = shop_settings(&d.join("Lantek"), "# Demo laser\nB110 OFF\nB111 OFF\nB114 ON\nB565 1\n", vec![demo_machine_with("Demo laser", false, changed), demo_machine_with("Demo plasma", false, OrderChanges::default())]);
    let mut s = Session::new(Ctx::builtin());
    s.ctx.cfg = cfg;
    let report = |s: &mut Session| {
        let _m = apply_machine(s);
        call(s, "machines", None, json!({}))["data"].clone()
    };
    let r = report(&mut s);
    let (sheet, holes) = (&r["technology"]["sheet_order"], &r["technology"]["hole_order"]);
    // In use: the file's right-hand start and rows, the top row and zones changed.
    assert_eq!((sheet["start_corner"].clone(), sheet["direction"].clone(), sheet["zigzag"].clone(), sheet["zones"].clone()), (json!("upper right"), json!("rows"), json!(false), json!([4, 0])), "{sheet}");
    assert_eq!(sheet["parts"], json!("zone by zone"), "{sheet}");
    assert_eq!(sheet["from"], json!({"parts": "Settings → Machines", "start_corner": "Settings → Machines", "direction": "machine file", "zigzag": "default", "zones": "Settings → Machines"}), "{sheet}");
    assert_eq!(sheet["machine_file"], json!({"parts": "as placed", "start_corner": "lower right", "direction": "rows", "zigzag": false, "zones": [20, 10]}), "{sheet}");
    // The file's start bottom is off: shown as what the sheet does (CZ6).
    assert!(sheet["note"].as_str().unwrap_or_else(|| panic!("{sheet}")).contains("bottom"), "{sheet}");
    assert_eq!((holes["mode"].clone(), holes["direction"].clone(), holes["small_holes_first"].clone(), holes["big_hole_min_length_mm"].clone()), (json!("by direction"), json!("columns"), json!(true), json!(40.0)), "{holes}");
    assert_eq!(holes["from"]["mode"], json!("Settings → Machines"), "{holes}");
    assert_eq!((holes["from"]["start_corner"].clone(), holes["from"]["orthogonality_tolerance_mm"].clone()), (json!("default"), json!("default")), "{holes}");
    assert_eq!(holes["machine_file"]["mode"], json!("by proximity"), "{holes}");
    // Each machine's own changes; the second has none.
    assert_eq!(r["machines"][0]["order_changes"]["zones_x"], json!(4), "{r}");
    assert_eq!(r["machines"][1]["order_changes"], json!({}), "{r}");
    // Switching the active machine: the second one cuts as its file says.
    s.ctx.cfg.active_machine = 1;
    let r = report(&mut s);
    let sheet = &r["technology"]["sheet_order"];
    assert_eq!((sheet["start_corner"].clone(), sheet["zones"].clone(), r["technology"]["hole_order"]["mode"].clone()), (json!("lower right"), json!([20, 10]), json!("by proximity")), "{r}");
    assert_eq!((sheet["from"]["start_corner"].clone(), sheet["from"]["zones"].clone()), (json!("machine file"), json!("default")), "{sheet}");
    // It cuts the parts in their order on the sheet (CO31), so the file's
    // zones and its start bottom don't matter and no note says so.
    assert_eq!((sheet["parts"].clone(), sheet["from"]["parts"].clone()), (json!("as placed"), json!("default")), "{sheet}");
    assert!(sheet["cuts"].as_str().unwrap_or_default().contains("order they are on the sheet"), "{sheet}");
    assert!(sheet["note"].is_null(), "{sheet}");
    // A machine file that sets nothing: the defaults, said so.
    let mut s = Session::new(Ctx::builtin());
    s.ctx.cfg = shop_settings(&d.join("Empty"), "", vec![demo_machine_with("Demo laser", false, OrderChanges { rows: Some(true), ..Default::default() })]);
    let r = report(&mut s);
    let sheet = &r["technology"]["sheet_order"];
    assert_eq!((sheet["start_corner"].clone(), sheet["direction"].clone(), sheet["zones"].clone()), (json!("lower left"), json!("rows"), json!([20, 10])), "{sheet}");
    assert_eq!((sheet["from"]["direction"].clone(), sheet["from"]["zones"].clone()), (json!("Settings → Machines"), json!("default")), "{sheet}");
    assert!(sheet["note"].is_null(), "{sheet}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_saved_order_value_the_machine_cant_take_is_reported_from_the_file_and_cut_as_the_file_says() {
    use crate::ct1::OrderChanges;
    let d = dir("settings_order_rejected");
    // The machine file: By direction from the upper right, 0.5 mm.
    let codes = "# Demo laser\nB565 2\nB566 3\nB568 0.5\n";
    // Saved changes the settings can't take (a mode and a corner they don't
    // have, a negative tolerance, too many zones) beside one they can.
    let bad = OrderChanges { hole_mode: Some(9), hole_start_corner: Some(9), orthogonality_tolerance: Some(-1.0), zones_x: Some(100_000), hole_columns: Some(true), ..Default::default() };
    let columns = OrderChanges { hole_columns: Some(true), ..Default::default() };
    let copies = [copy_at(20.0, 20.0, 0, false)];
    let mut s = scattered_job(&d, false, &[(20.0, 20.0, 0, false, "")]);
    let on = |s: &mut Session, c: OrderChanges| {
        s.ctx.cfg = shop_settings(&d.join("Lantek"), codes, vec![demo_machine_with("Demo laser", false, c)]);
        let _m = apply_machine(s);
        let r = call(s, "machines", None, json!({}))["data"].clone();
        (r, scattered_program(s, 1, &copies))
    };
    let (r, cut) = on(&mut s, bad);
    // The program cuts as the file says, with the one change it can take.
    assert_eq!(cut, on(&mut s, columns).1);
    assert_ne!(cut, on(&mut s, OrderChanges::default()).1, "the columns change is used");
    // The report says the same: the file's values, from the file.
    let (h, sheet) = (&r["technology"]["hole_order"], &r["technology"]["sheet_order"]);
    assert_eq!((h["mode"].clone(), h["start_corner"].clone(), h["orthogonality_tolerance_mm"].clone(), h["direction"].clone()), (json!("by direction"), json!("upper right"), json!(0.5), json!("columns")), "{h}");
    assert_eq!(
        (h["from"]["mode"].clone(), h["from"]["start_corner"].clone(), h["from"]["orthogonality_tolerance_mm"].clone(), h["from"]["direction"].clone()),
        (json!("machine file"), json!("machine file"), json!("machine file"), json!("Settings → Machines")),
        "{h}"
    );
    assert_eq!((sheet["zones"].clone(), sheet["from"]["zones"].clone()), (json!([20, 10]), json!("default")), "{sheet}");
    assert_eq!(r["machines"][0]["order_changes"], json!({"hole_columns": true}), "{r}");
    let _ = std::fs::remove_dir_all(&d);
}


// Jobs in use (CU5–CU12) through the agents' operations.

/// CU12: an agent never takes a hold. It reads a job someone has in use
/// (`library list` says who and since when, `library open` works and says
/// so), and is refused saving over it (also after renaming it), moving it,
/// and renaming, moving or deleting a folder that holds it several folders
/// down, each refusal naming who and since when and what to do instead. Its
/// own user's window holding the job refuses it too. A copy is allowed, and
/// once the job is free its save goes through.
#[test]
fn agents_are_refused_a_job_in_use_and_never_hold_one() {
    use crate::engine::inuse;
    use crate::library::{Kind, Library};
    let d = dir("agents_in_use");
    let clock = Clock::at(1_794_215_640); // 2026-11-09 09:14 UTC
    let mut ctx = stock_ctx(&d);
    ctx.who = Who::new("sam", "PROG-1").as_agent();
    ctx.clock = clock.clone();
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    let jp = d.join("DEMO-7.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "rename", None, json!({"name": "DEMO-7"}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 2, "name": "DEMO-P1"}));
    let id = call(&mut s, "library", None, json!({"mode": "save-job"}))["data"]["id"].as_u64().unwrap();
    for (folder, name) in [("", "Acme"), ("Acme", "2026-11"), ("Acme/2026-11", "Week 46")] {
        call(&mut s, "job-folders", None, json!({"mode": "new", "folder": folder, "name": name}));
    }
    call(&mut s, "job-folders", None, json!({"mode": "move", "saved_job": "DEMO-7", "to": "Acme/2026-11/Week 46"}));
    assert!(!inuse::path(&lib, id).exists(), "an agent took a hold");
    // Sam opens it in the window on PROG-2.
    let window = Library::open(&lib, &Who::new("Sam", "PROG-2"), &clock).unwrap();
    inuse::take(&window, id, "DEMO-7").unwrap();
    clock.advance(std::time::Duration::from_secs(60));
    // Reading is allowed.
    let l = call(&mut s, "library", None, json!({"mode": "list"}));
    let row = l["data"].as_array().unwrap().iter().find(|r| r["name"] == "DEMO-7").cloned().unwrap();
    assert_eq!((row["in_use"].as_str(), row["in_use_since"].as_str()), (Some("Sam on PROG-2 since 09:14"), Some("2026-11-09 09:14")), "{row}");
    let r = call(&mut s, "library", None, json!({"mode": "open", "id": id}));
    assert!(r["message"].as_str().unwrap().contains("DEMO-7 is in use by Sam on PROG-2 since 09:14."), "{r}");
    // Changing it is refused, naming who and since when.
    let said = "DEMO-7 is in use by Sam on PROG-2 since 09:14. Try again later.";
    let record = std::fs::read(window.path(Kind::Job, id)).unwrap();
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 1, "name": "DEMO-P2"}));
    let e = err(&mut s, "library", json!({"mode": "save-job"}));
    assert!(e.contains(said) && e.contains("Nothing was saved") && e.contains("copy=true"), "{e}");
    call(&mut s, "rename", None, json!({"name": "DEMO-7 frames"}));
    let e = err(&mut s, "library", json!({"mode": "save-job"}));
    assert!(e.contains("is in use by Sam on PROG-2 since 09:14. Try again later."), "{e}");
    assert_eq!(std::fs::read(window.path(Kind::Job, id)).unwrap(), record, "a refused save wrote the record");
    let e = err(&mut s, "job-folders", json!({"mode": "move", "saved_job": "DEMO-7", "to": "/"}));
    assert!(e.starts_with("DEMO-7 is in use by Sam on PROG-2 since 09:14. It can't be moved while it's in use. Try again later. Nothing was changed."), "{e}");
    let deep = "'Acme/2026-11/Week 46' holds DEMO-7, which is in use by Sam on PROG-2 since 09:14.";
    let e = err(&mut s, "job-folders", json!({"mode": "rename", "folder": "Acme", "name": "Acme Ltd"}));
    assert!(e.contains("'Acme' holds DEMO-7, which is in use by Sam on PROG-2 since 09:14.") && e.contains("Try again later"), "{e}");
    let e = err(&mut s, "job-folders", json!({"mode": "move", "folder": "Acme/2026-11", "to": "/"}));
    assert!(e.contains("'Acme/2026-11' holds DEMO-7, which is in use by Sam on PROG-2 since 09:14."), "{e}");
    let e = err(&mut s, "job-folders", json!({"mode": "delete", "folder": "Acme/2026-11/Week 46"}));
    assert!(e.contains(deep) && e.contains("only an empty folder can be deleted"), "{e}");
    let l = call(&mut s, "job-folders", None, json!({"mode": "list"}));
    assert!(l["data"]["outline"].as_array().unwrap().iter().any(|p| p == "Acme/2026-11/Week 46/DEMO-7"), "{l}");
    // Its own user's window holding it refuses it as well.
    inuse::release(&window, &[id]).unwrap();
    inuse::take(&Library::open(&lib, &Who::new("sam", "PROG-1"), &clock).unwrap(), id, "DEMO-7").unwrap();
    let e = err(&mut s, "job-folders", json!({"mode": "move", "saved_job": "DEMO-7", "to": "/"}));
    assert!(e.contains("in use by sam on PROG-1 since 09:15"), "{e}");
    // A copy is no change to it.
    let copy = call(&mut s, "library", None, json!({"mode": "save-job", "copy": true}))["data"]["id"].as_u64().unwrap();
    assert_ne!(copy, id);
    // Free again: the agent's change goes through, and it holds nothing.
    inuse::release(&Library::open(&lib, &Who::new("sam", "PROG-1"), &clock).unwrap(), &[id]).unwrap();
    call(&mut s, "job-folders", None, json!({"mode": "move", "saved_job": "DEMO-7", "to": "/"}));
    call(&mut s, "job-folders", None, json!({"mode": "rename", "folder": "Acme", "name": "Acme Ltd"}));
    assert!(std::fs::read_dir(lib.join(inuse::FOLDER)).map_or(0, |d| d.count()) == 0, "a hold is left");
    let _ = std::fs::remove_dir_all(&d);
}

/// LB16: agents never wait for a refresh. Every `library` read reads the
/// Library as it is now, so a job another PC saved a moment ago is listed,
/// and opened as saved now, at once.
#[test]
fn an_agent_sees_another_pcs_save_at_once() {
    let d = dir("refresh_agent");
    let clock = Clock::at(1_794_216_000);
    let mut ctx = stock_ctx(&d);
    ctx.who = Who::new("kim", "PROG-2").as_agent();
    ctx.clock = clock.clone();
    let lib = crate::library::Library::open(&ctx.library_dir, &Who::new("sam", "PROG-1"), &clock).unwrap();
    let mut s = Session::new(ctx);
    let jp = d.join("DEMO-7.snjob");
    let jp = jp.to_str().unwrap();
    call(&mut s, "new", Some(jp), json!({"w": 3000, "h": 1500, "thickness": 10}));
    let names = |s: &mut Session| call(s, "library", None, json!({"mode": "list"}))["data"].as_array().unwrap().iter().map(|e| format!("{} ({})", e["name"].as_str().unwrap(), e["saved_by"].as_str().unwrap_or("-"))).collect::<Vec<_>>();
    assert!(names(&mut s).is_empty());
    let mut j = JobFile::new_job("DEMO-7", crate::nest::SheetSpec { w: 3000.0, h: 1500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 10.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] });
    let rec = lib.save_job(&j, crate::library::SaveTo::New).unwrap();
    assert_eq!(names(&mut s), ["DEMO-7 (sam on PROG-1)"]);
    j.parts = vec![crate::nest::Part { name: "DEMO-P1".into(), shape: crate::nest::Shape::Rectangle, w: 600.0, h: 400.0, qty: 4, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![] }];
    lib.save_job(&j, crate::library::SaveTo::Read(rec)).unwrap();
    call(&mut s, "library", None, json!({"mode": "open", "name": "DEMO-7"}));
    assert_eq!(jobfile::load(Path::new(jp)).unwrap().parts.iter().map(|p| p.qty).collect::<Vec<_>>(), [4], "opened as saved now");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn files_with_only_a_material_number_open_with_the_same_material() {
    // Spec #142, invariant 1: jobs, library parts and stock saved with only a
    // material number (0, 1, 2) read back as mild steel, stainless steel and
    // aluminium, and reading them rewrites nothing.
    let d = dir("material_numbers");
    let ctx = stock_ctx(&d);
    let lib_dir = ctx.library_dir.clone();
    let mut st = crate::stock::Stock::default();
    for m in 0..3 {
        st.add_sheet(crate::stock::Item::sheet(&format!("DEMO-S{m}"), m, 3.0, 1500.0, 750.0, 1), true).unwrap();
    }
    st.save(&lib_dir).unwrap();
    let lib = crate::library::Library::open(&lib_dir, &Who::new("demo", "DEMO-PC"), &Clock::pc()).unwrap();
    lib.save_product(&shape_part(Shape::Flange, 1, 0), "", 2, 3.0, crate::library::SaveTo::New).unwrap();
    let jobs: Vec<PathBuf> = (0..3).map(|m| d.join(format!("DEMO-{m}.snjob"))).collect();
    for (m, j) in jobs.iter().enumerate() {
        jobfile::save(j, &JobFile::new_job(&format!("DEMO-{m}"), SheetSpec { material: m, ..default_spec() })).unwrap();
        assert!(std::fs::read_to_string(j).unwrap().contains(&format!("\"material\": {m}")), "the file holds the number alone");
    }
    // As saved before names were stored: the number alone.
    strip_material_names(&d);
    // Every file in the folder (jobs, library, stock) and what it holds.
    let files = |d: &Path| -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = vec![];
        let mut todo = vec![d.to_path_buf()];
        while let Some(p) = todo.pop() {
            for e in std::fs::read_dir(&p).unwrap().flatten() {
                if e.path().is_dir() { todo.push(e.path()) } else { out.push((e.path(), std::fs::read(e.path()).unwrap())) }
            }
        }
        out.sort();
        out
    };
    let before = files(&d);

    let mut s = Session::new(ctx);
    let names = ["Mild steel", "Stainless steel", "Aluminium"];
    for (m, j) in jobs.iter().enumerate() {
        let info = call(&mut s, "info", Some(j.to_str().unwrap()), json!({}));
        assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some(names[m]), Some(m as u64)), "{info}");
    }
    let l = call(&mut s, "stock", None, json!({"mode": "list"}));
    let mut on_rack: Vec<(String, String)> = l["data"]["sheets"].as_array().unwrap().iter().map(|i| (i["ref"].as_str().unwrap().to_string(), i["material"].as_str().unwrap().to_string())).collect();
    on_rack.sort();
    assert_eq!(on_rack, names.iter().enumerate().map(|(m, n)| (format!("DEMO-S{m}"), n.to_string())).collect::<Vec<_>>(), "{l}");
    let parts = call(&mut s, "library", None, json!({"mode": "list"}));
    assert!(parts["data"].as_array().unwrap().iter().any(|e| e["kind"] == "product" && e["material"] == "Aluminium"), "{parts}");
    for (p, bytes) in &before {
        assert!(std::fs::read(p).unwrap() == *bytes, "reading rewrote {}", p.display());
    }

    // Saved again, each file has the material's id and its name (invariant 3).
    for (m, j) in jobs.iter().enumerate() {
        call(&mut s, "set-sheet", Some(j.to_str().unwrap()), json!({"gap": 6}));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(j).unwrap()).unwrap();
        assert_eq!((v["spec"]["material"].as_u64(), v["material_name"].as_str()), (Some(m as u64), Some(names[m])));
    }
    call(&mut s, "stock", None, json!({"mode": "add", "ref": "DEMO-S0"}));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(crate::stock::Stock::file(&lib_dir)).unwrap()).unwrap();
    let mut saved: Vec<(u64, String)> = v["items"].as_array().unwrap().iter().map(|i| (i["material"].as_u64().unwrap(), i["material_name"].as_str().unwrap().to_string())).collect();
    saved.sort();
    assert_eq!(saved, names.iter().enumerate().map(|(m, n)| (m as u64, n.to_string())).collect::<Vec<_>>());
    let pid = lib.read_index().unwrap().iter().find(|e| e.kind == crate::library::Kind::Product).unwrap().id;
    let pf = lib.load_product(pid).unwrap();
    assert_eq!((pf.material, pf.material_name.as_str()), (2, ""), "a library part read before names keeps its number");
    lib.save_product(&pf.part, &pf.folder, pf.material, pf.thickness, crate::library::SaveTo::Read(crate::library::Record { id: pid, revision: pf.revision, restore: 0 })).unwrap();
    let v: Value = serde_json::from_str(&std::fs::read_to_string(lib.path(crate::library::Kind::Product, pid)).unwrap()).unwrap();
    assert_eq!((v["material"].as_u64(), v["material_name"].as_str()), (Some(2), Some("Aluminium")));

    // Plain numbers keep meaning the old three; a number past them is refused.
    let jp = d.join("DEMO-new.snjob");
    let jp = jp.to_str().unwrap();
    call(&mut s, "new", Some(jp), json!({"material": 2, "thickness": 3}));
    assert_eq!(call(&mut s, "info", None, json!({}))["data"]["sheet"]["material"], "Aluminium");
    let refused = err(&mut s, "set-sheet", json!({"material": 3}));
    assert!(refused.contains("There's no material 3 in the list: 0 Mild steel, 1 Stainless steel, 2 Aluminium."), "{refused}");
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// The material list (spec #142): a fourth material end to end.
// ---------------------------------------------------------------------------

/// Take every `material_name` out of the JSON files under `d`, as files
/// saved before names were stored are.
fn strip_material_names(d: &Path) {
    fn strip(v: &mut Value) {
        match v {
            Value::Object(m) => {
                m.remove("material_name");
                m.values_mut().for_each(strip);
            }
            Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut todo = vec![d.to_path_buf()];
    while let Some(p) = todo.pop() {
        for e in std::fs::read_dir(&p).unwrap().flatten() {
            let f = e.path();
            if f.is_dir() {
                todo.push(f);
            } else if let Some(mut v) = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
                strip(&mut v);
                std::fs::write(&f, serde_json::to_string_pretty(&v).unwrap()).unwrap();
            }
        }
    }
}

fn add_demo_316(s: &mut Session) -> Value {
    call(s, "material", None, json!({"mode": "add", "name": "DEMO 316 Stainless", "standard": "stainless", "other_names": "DEMO-316, DEMO 1.4401"}))
}

#[test]
fn a_fourth_material_nests_only_on_its_own_sheets() {
    // Ticket #145: DEMO 316, based on stainless, gets its own stock; a job in
    // it, named by its name, never takes a stainless sheet.
    let d = dir("fourth_material");
    let jp = d.join("DEMO-316.snjob");
    let jp = jp.to_str().unwrap();
    let ctx = stock_ctx(&d);
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    let added = add_demo_316(&mut s);
    assert_eq!((added["data"]["material"].as_u64(), added["data"]["kind"].as_str(), added["data"]["density"].as_f64()), (Some(3), Some("stainless steel"), Some(8.0)), "{added}");
    assert!(crate::materials::Home::Library(lib.clone()).file().is_file(), "the list is in the Library");
    // Two stock sheets of each, the same thickness; the stainless ones bigger
    // (largest first would take them first if the material didn't count).
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "DEMO-316-A", "material": "DEMO 316 Stainless", "w": 2000, "h": 1000, "thickness": 3, "qty": 2}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "DEMO-SS-A", "material": "stainless", "w": 3000, "h": 1500, "thickness": 3, "qty": 2}));
    let l = call(&mut s, "stock", None, json!({"mode": "list", "material": "demo-316", "thickness": 3}));
    let refs: Vec<&str> = l["data"]["sheets"].as_array().unwrap().iter().map(|i| i["ref"].as_str().unwrap()).collect();
    assert_eq!(refs, ["DEMO-316-A"], "{l}");
    assert_eq!(l["data"]["sheets"][0]["material"], "DEMO 316 Stainless", "{l}");

    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "thickness": 3}));
    call(&mut s, "set-sheet", None, json!({"material": "DEMO 316 Stainless"}));
    let info = call(&mut s, "info", None, json!({}));
    assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some("DEMO 316 Stainless"), Some(3)), "{info}");
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 20}));
    let r = call(&mut s, "nest", None, json!({}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert!(!j.sheets.is_empty(), "{r}");
    let used: Vec<String> = (0..j.sheets.len()).map(|k| j.format(k).stock_ref).collect();
    assert!(used.iter().all(|r| r == "DEMO-316-A"), "only DEMO 316 sheets: {used:?} {r}");
    assert_eq!(j.material_name, "DEMO 316 Stainless", "saved with its name");
    let total: usize = j.sheets.iter().map(|s| s.len()).sum();
    assert_eq!(total, 20, "{r}");

    // With only stainless sheets in stock, a DEMO 316 job never falls back
    // to them: stock only finds nothing, and auto nests on the job's own sheet.
    call(&mut s, "stock", None, json!({"mode": "delete", "ref": "DEMO-316-A"}));
    let refused = s.call("nest", None, &json!({"stock": "only"}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert!(refused.is_err() || j.sheets.is_empty(), "{:?}", refused.map(|r| r.json));
    call(&mut s, "nest", None, json!({}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert!(!j.sheets.is_empty() && (0..j.sheets.len()).all(|k| j.format(k).stock_ref.is_empty()), "never a stainless stock sheet: {:?}", (0..j.sheets.len()).map(|k| j.format(k).stock_ref).collect::<Vec<_>>());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn stock_remnants_and_library_parts_of_a_new_material_keep_it() {
    let d = dir("fourth_material_keeps");
    let jp = d.join("DEMO-K.snjob");
    let jp = jp.to_str().unwrap();
    let ctx = stock_ctx(&d);
    let lib_dir = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    add_demo_316(&mut s);
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "DEMO-316-B", "material": "DEMO 316 Stainless", "w": 2000, "h": 1000, "thickness": 4}));
    call(&mut s, "new", Some(jp), json!({"w": 2000, "h": 1000, "material": "DEMO-316", "thickness": 4}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 3}));
    call(&mut s, "nest", None, json!({}));
    call(&mut s, "remnant", None, json!({"mode": "auto", "sheet": 1}));
    call(&mut s, "stock-book", None, json!({"mode": "book"}));
    call(&mut s, "library", None, json!({"mode": "save-part", "parts": "1"}));

    // Reopened by a new session (a new PC run): each keeps DEMO 316.
    let mut s = Session::new(stock_ctx_again(&lib_dir));
    let l = call(&mut s, "stock", None, json!({"mode": "list", "material": "DEMO 316 Stainless", "thickness": 4, "show_zero": true}));
    let items = l["data"]["sheets"].as_array().unwrap();
    assert!(items.iter().any(|i| i["ref"] == "DEMO-316-B") && items.iter().any(|i| i["kind"] != "sheet"), "the sheet and its remnant: {l}");
    assert!(items.iter().all(|i| i["material"] == "DEMO 316 Stainless"), "{l}");
    let text = std::fs::read_to_string(crate::stock::Stock::file(&lib_dir)).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    assert!(v["items"].as_array().unwrap().iter().all(|i| i["material"] == 3 && i["material_name"] == "DEMO 316 Stainless"), "{text}");
    let parts = call(&mut s, "library", Some(jp), json!({"mode": "list"}));
    assert!(parts["data"].as_array().unwrap().iter().any(|e| e["kind"] == "product" && e["material"] == "DEMO 316 Stainless"), "{parts}");
    assert_eq!(jobfile::load(Path::new(jp)).unwrap().spec.material, 3);

    // MA17: a job from another Library, where DEMO 316 has another number,
    // finds it by its name; an unknown name keeps its number.
    let other = d.join("DEMO-OTHER.snjob");
    let mut j = jobfile::load(Path::new(jp)).unwrap();
    j.spec.material = 41;
    j.material_name = "demo 316 STAINLESS".into();
    std::fs::write(&other, serde_json::to_string(&j).unwrap()).unwrap();
    let info = call(&mut s, "info", Some(other.to_str().unwrap()), json!({}));
    assert_eq!(info["data"]["sheet"]["material"], "DEMO 316 Stainless", "{info}");
    // Another file: the session reads a job again only when its file's time
    // changed, and two writes within one clock tick (about 16 ms on Windows)
    // can keep the same time.
    let unknown = d.join("DEMO-UNKNOWN.snjob");
    j.material_name = "DEMO 904L".into();
    std::fs::write(&unknown, serde_json::to_string(&j).unwrap()).unwrap();
    let info = call(&mut s, "info", Some(unknown.to_str().unwrap()), json!({}));
    assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some("?"), Some(41)), "{info}");
    call(&mut s, "set-sheet", None, json!({"gap": 7}));
    assert_eq!(jobfile::load(&unknown).unwrap().material_name, "DEMO 904L", "the name it came with stays");
    let _ = std::fs::remove_dir_all(&d);
}

/// Another session's context on the same Library folder.
fn stock_ctx_again(lib: &Path) -> Ctx {
    let mut c = Ctx::builtin();
    c.library_dir = lib.to_path_buf();
    c.cfg.stock = crate::stock::StockSettings::default();
    c
}

#[test]
fn two_sessions_adding_materials_at_once_both_count() {
    // Invariant 5: each add re-reads the list under the Library's write lock.
    let d = dir("materials_two_pcs");
    let lib = stock_ctx(&d).library_dir;
    let go = std::sync::Arc::new(std::sync::Barrier::new(2));
    let runs: Vec<_> = ["DEMO-A", "DEMO-B"]
        .into_iter()
        .map(|pc| {
            let (lib, go) = (lib.clone(), go.clone());
            std::thread::spawn(move || {
                let mut c = stock_ctx_again(&lib);
                c.who = Who::new("demo", pc).as_agent();
                let mut s = Session::new(c);
                go.wait();
                for k in 0..5 {
                    call(&mut s, "material", None, json!({"mode": "add", "name": format!("{pc} grade {k}"), "standard": "0010"}));
                }
            })
        })
        .collect();
    for r in runs {
        r.join().unwrap();
    }
    let mut s = Session::new(stock_ctx_again(&lib));
    let l = call(&mut s, "material", None, json!({"mode": "list"}));
    let ms = l["data"]["materials"].as_array().unwrap();
    assert_eq!(ms.len(), 13, "{l}");
    let mut ids: Vec<u64> = ms.iter().map(|m| m["material"].as_u64().unwrap()).collect();
    ids.sort();
    assert_eq!(ids, (0..13).collect::<Vec<_>>(), "every material its own number");
    for pc in ["DEMO-A", "DEMO-B"] {
        assert_eq!(ms.iter().filter(|m| m["name"].as_str().unwrap().starts_with(pc)).count(), 5, "{l}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_name_or_other_name_already_used_is_refused_naming_its_material() {
    // Invariant 6: names and other names are unique, whatever the capitals
    // or spaces; the refusal names the material that has it.
    let d = dir("material_names");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    add_demo_316(&mut s);
    let before = std::fs::read(crate::materials::Home::Library(lib.clone()).file()).unwrap();
    let add = |s: &mut Session, name: &str, other: &str| err(s, "material", json!({"mode": "add", "name": name, "standard": "stainless", "other_names": other}));
    let e = add(&mut s, "demo 316 stainless", "");
    assert!(e.contains("the name of material 3 (DEMO 316 Stainless)"), "{e}");
    let e = add(&mut s, "  DEMO   316  STAINLESS ", "");
    assert!(e.contains("material 3 (DEMO 316 Stainless)"), "{e}");
    let e = add(&mut s, "Demo-316", "");
    assert!(e.contains("another name of DEMO 316 Stainless (material 3)"), "{e}");
    let e = add(&mut s, "DEMO 304", "DEMO-304, Stainless Steel");
    assert!(e.contains("'Stainless Steel'") && e.contains("material 1 (Stainless steel)"), "{e}");
    let e = add(&mut s, "DEMO 304", "aisi304");
    assert!(e.contains("another name of Stainless steel (material 1)") && e.contains("Take it off Stainless steel first"), "{e}");
    let e = err(&mut s, "material", json!({"mode": "edit", "material": "DEMO 316 Stainless", "other_names": "DEMO-316, mild STEEL"}));
    assert!(e.contains("material 0 (Mild steel)"), "{e}");
    let e = err(&mut s, "material", json!({"mode": "edit", "material": "stainless steel", "name": "DEMO-316"}));
    assert!(e.contains("DEMO 316 Stainless"), "{e}");
    let e = err(&mut s, "material", json!({"mode": "add", "name": "DEMO 2205", "standard": "duplex"}));
    assert!(e.contains("not a standard") && e.contains("0100 Stainless steel"), "{e}");
    assert_eq!(std::fs::read(crate::materials::Home::Library(lib.clone()).file()).unwrap(), before, "nothing refused was stored");
    // Its own name again among its other names is no clash; the list stays clean.
    let ok = call(&mut s, "material", None, json!({"mode": "edit", "material": "demo-316", "other_names": "DEMO-316, demo 316 stainless, DEMO-316 ", "density": 7.98}));
    assert_eq!((ok["data"]["other_names"].clone(), ok["data"]["density"].as_f64()), (json!(["DEMO-316"]), Some(7.98)), "{ok}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn material_changes_are_refused_while_the_library_cant_be_reached() {
    // Invariant 5: the Library's folder disappears mid-session (the share
    // went down): a change is refused, saying what to do; reading goes on
    // with the list read last; once it is back, changes work again.
    let d = dir("material_unreachable");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    add_demo_316(&mut s);
    let away = d.join("library-away");
    std::fs::rename(&lib, &away).unwrap();
    let e = err(&mut s, "material", json!({"mode": "add", "name": "DEMO 2205", "standard": "stainless"}));
    assert!(e.contains("can't be reached") && e.contains("The material list wasn't changed: try again once it can be reached."), "{e}");
    let e = err(&mut s, "material", json!({"mode": "edit", "material": "DEMO-316", "density": 7.9}));
    assert!(e.contains("can't be reached"), "{e}");
    assert!(!lib.exists(), "nothing made in its place");
    let l = call(&mut s, "material", None, json!({"mode": "list"}));
    assert_eq!(l["data"]["materials"].as_array().unwrap().len(), 4, "the list read last: {l}");
    std::fs::rename(&away, &lib).unwrap();
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 2205", "standard": "stainless"}));
    assert_eq!(call(&mut s, "material", None, json!({"mode": "list"}))["data"]["materials"].as_array().unwrap().len(), 5);
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Names from outside find any material (ticket #151, MA32).
// ---------------------------------------------------------------------------

/// DEMO 316, based on stainless, with its own name and code in programs and
/// the other names AISI 316 and DEMO-316.
fn add_demo_316_named(s: &mut Session) -> u64 {
    let r = call(s, "material", None, json!({"mode": "add", "name": "DEMO 316", "standard": "stainless", "other_names": "AISI 316, DEMO-316", "program_name": "DEMO316", "program_code": "0316"}));
    r["data"]["material"].as_u64().unwrap()
}

#[test]
fn an_xml_import_finds_any_material_by_any_of_its_names() {
    let d = dir("xml_any_material");
    std::fs::write(d.join("brk.dxf"), crate::dxf::SAMPLE_DXF).unwrap();
    let mut s = Session::new(stock_ctx(&d));
    assert_eq!(add_demo_316_named(&mut s), 3);
    // One product per material text, each its own thickness so each makes a job.
    let texts = ["aisi 316", "  AISI   316 ", "DEMO316", "0316", "demo 316", "DEMO-316L", "AISI316", "STAINLESS", "1", "", "DEMO-COPPER"];
    let products: String = texts.iter().enumerate().map(|(k, m)| format!("  <Product Reference=\"DEMO-{k}\" Material=\"{m}\" Thickness=\"{}\" Quantity=\"1\" Fich=\"brk.dxf\"/>\n", k + 1)).collect();
    let xml = d.join("DEMO-ORDER.xml");
    std::fs::write(&xml, format!("<?xml version=\"1.0\"?><Import>\n{products}</Import>")).unwrap();
    let r = call(&mut s, "import-xml", None, json!({"path": xml.to_str().unwrap(), "dir": d.join("jobs").to_str().unwrap()}));
    let by_thk = |r: &Value| -> Vec<(u64, String)> { r["data"]["jobs"].as_array().unwrap().iter().map(|j| (j["thickness"].as_f64().unwrap() as u64, j["material"].as_str().unwrap().to_string())).collect() };
    let got = by_thk(&r);
    let want: Vec<(u64, String)> = ["DEMO 316", "DEMO 316", "DEMO 316", "DEMO 316", "DEMO 316", "DEMO 316", "Stainless steel", "Stainless steel", "Mild steel", "Mild steel", "Mild steel"].iter().enumerate().map(|(k, m)| (k as u64 + 1, m.to_string())).collect();
    assert_eq!(got, want, "{r}");
    // The job file is in DEMO 316, by its id and name.
    let j = jobfile::load(Path::new(r["data"]["jobs"][0]["job"].as_str().unwrap())).unwrap();
    assert_eq!((j.spec.material, j.material_name.as_str()), (3, "DEMO 316"));
    // A name that matches nothing keeps the job's material and says so, as
    // before; a plain number is no material number in a file; an empty
    // material says nothing.
    let notes = r["data"]["notes"].to_string();
    assert!(notes.contains("material '1' isn't one of the app's — set to Mild steel") && notes.contains("material 'DEMO-COPPER' isn't one of the app's"), "{notes}");
    assert_eq!(notes.matches("isn't one of the app's").count(), 2, "{notes}");

    // AISI 316 taken off DEMO 316: the same file no longer finds it there.
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 316", "other_names": "DEMO-316"}));
    let r = call(&mut s, "import-xml", None, json!({"path": xml.to_str().unwrap(), "dir": d.join("jobs").to_str().unwrap(), "force": true}));
    assert_eq!(by_thk(&r)[0], (1, "Mild steel".to_string()), "{r}");
    assert!(r["data"]["notes"].to_string().contains("material 'aisi 316' isn't one of the app's"), "{r}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_opened_program_finds_any_material_its_header_names() {
    let d = dir("program_any_material");
    let mut s = Session::new(stock_ctx(&d));
    add_demo_316_named(&mut s);
    // The sheet program's header names the material; a name that matches no
    // material is guessed by its words, as before.
    let cases = [("DEMO316", "DEMO 316"), ("demo 316", "DEMO 316"), ("AISI 316", "DEMO 316"), ("0316", "DEMO 316"), ("STAINLESS", "Stainless steel"), ("STEEL", "Mild steel"), ("X5CRNI18", "Stainless steel"), ("DEMO-COPPER", "Mild steel"), ("", "Mild steel")];
    for (k, (header, want)) in cases.iter().enumerate() {
        let set = lc5_set_of(&d, &format!("DEMOMAT{k}"), header, None, None);
        let job = d.join(format!("DEMO-MAT-{k}.snjob"));
        let r = call(&mut s, "import-program", Some(job.to_str().unwrap()), json!({"path": set.to_str().unwrap()}));
        let info = call(&mut s, "info", None, json!({}));
        assert_eq!(info["data"]["sheet"]["material"].as_str(), Some(*want), "header '{header}': {r}");
    }
    let j = jobfile::load(&d.join("DEMO-MAT-0.snjob")).unwrap();
    assert_eq!((j.spec.material, j.material_name.as_str()), (3, "DEMO 316"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_file_name_naming_the_jobs_material_by_any_name_gives_no_warning() {
    let d = dir("filename_any_material");
    let mut ctx = stock_ctx(&d);
    ctx.cfg.name_format = "[Reference]_[Material]".into();
    let mut s = Session::new(ctx);
    add_demo_316_named(&mut s);
    let jp = d.join("DEMO-316-JOB.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"material": "DEMO 316", "thickness": 3}));
    let import = |s: &mut Session, stem: &str| -> String {
        let f = d.join(format!("{stem}.dxf"));
        std::fs::write(&f, crate::dxf::SAMPLE_DXF).unwrap();
        let r = call(s, "import-drawing", None, json!({"path": f.to_str().unwrap()}));
        r["data"]["notes"].to_string()
    };
    for stem in ["DEMO-A_DEMO 316", "DEMO-B_demo316", "DEMO-C_AISI 316", "DEMO-D_0316", "DEMO-E_DEMO-316L", "DEMO-F_ aisi  316 "] {
        let notes = import(&mut s, stem);
        assert!(!notes.contains("the name says"), "{stem}: {notes}");
    }
    // Another material, or none of the list, still warns.
    for (stem, said) in [("DEMO-G_AISI316", "material AISI316 (the job is DEMO 316 3 mm)"), ("DEMO-H_DEMO-COPPER", "material DEMO-COPPER"), ("DEMO-I_2", "material 2")] {
        let notes = import(&mut s, stem);
        assert!(notes.contains("the name says") && notes.contains(said), "{stem}: {notes}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn this_pcs_settings_seed_the_list_once() {
    // MA15: the three materials as this PC's settings have them (renamed in
    // programs, an empty row, extra other names) start the list with ids 0
    // to 2; once stored, the settings no longer count.
    let d = dir("material_seed");
    let lib = stock_ctx(&d).library_dir;
    let mut c = stock_ctx_again(&lib);
    c.cfg = crate::settings::AppSettings { stock: c.cfg.stock.clone(), ..crate::settings::AppSettings::parse("[general]\nmaterial0 = DEMO-MS|0011\nmaterial_alias0 = DEMO-A36, demo-a36, Stainless\nmaterial1 = |\nmaterial_ref1 =\nmaterial_alias1 =\n") };
    let mut s = Session::new(c);
    let l = call(&mut s, "material", None, json!({"mode": "list"}));
    // The Library had no list: it takes this PC's three, stored (MA28).
    assert!(!l["message"].as_str().unwrap().contains("not stored yet"), "{l}");
    let stored: crate::engine::material::List = serde_json::from_str(&std::fs::read_to_string(crate::materials::Home::Library(lib.clone()).file()).unwrap()).unwrap();
    assert_eq!((stored.materials.len(), stored.materials[0].program_name.as_deref()), (3, Some("DEMO-MS")));
    let ms = l["data"]["materials"].as_array().unwrap();
    assert_eq!(ms.iter().map(|m| m["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Mild steel", "Stainless steel", "Aluminium"]);
    assert_eq!((ms[0]["program_name"].as_str(), ms[0]["program_code"].as_str()), (Some("DEMO-MS"), Some("0011")));
    assert_eq!(ms[0]["other_names"], json!(["DEMO-A36", "Stainless"]), "each other name once");
    assert_eq!((ms[1]["program_name"].as_str(), ms[1]["program_code"].as_str(), ms[1]["machine_key"].as_str()), (Some(""), Some(""), Some("")), "an empty row stays empty");
    assert_eq!(ms[1]["other_names"], json!([]));
    assert_eq!(ms[2]["program_name"], "ALUMINIUM", "a row the file lacks is a new install's");
    // A change stores it with the change.
    add_demo_316(&mut s);
    let stored: crate::engine::material::List = serde_json::from_str(&std::fs::read_to_string(crate::materials::Home::Library(lib.clone()).file()).unwrap()).unwrap();
    assert_eq!((stored.materials.len(), stored.materials[0].program_name.as_deref()), (4, Some("DEMO-MS")));
    // Another PC with other settings now reads the Library's list.
    let mut s = Session::new(stock_ctx_again(&lib));
    let l = call(&mut s, "material", None, json!({"mode": "list"}));
    assert_eq!(l["data"]["materials"][0]["program_name"], "DEMO-MS", "{l}");
    assert_eq!(l["data"]["materials"][3]["name"], "DEMO 316 Stainless");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_pc_without_a_library_keeps_its_own_list() {
    // MA14: no Library made or picked (this PC's own default folder holds
    // none): the list is kept in this PC's settings folder.
    let d = dir("material_pc");
    let mut c = Ctx::builtin();
    c.library_dir = crate::library::default_dir();
    c.pc_dir = d.join("settings");
    assert!(!crate::library::holds_library(&c.library_dir));
    let mut s = Session::new(c);
    add_demo_316(&mut s);
    assert!(d.join("settings").join(crate::materials::FILE).is_file());
    assert!(!crate::library::default_dir().exists(), "no Library made for it");
    let l = call(&mut s, "material", None, json!({"mode": "list"}));
    assert!(l["message"].as_str().unwrap().contains("this PC's own"), "{l}");
    assert_eq!(l["data"]["materials"][3]["name"], "DEMO 316 Stainless");
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Each job is cut with its own gas (MAC-39, GS10–GS14).
// ---------------------------------------------------------------------------

/// A made-up laser's machine file with two sections for 2.2–3.2 mm mild
/// steel: oxygen first (5 mm leads, part gap 9 mm), then nitrogen (2 mm
/// leads, part gap 4 mm).
fn gas_machine_file() -> String {
    // Leads of every contour class (quality 1): distance in/out `d` and arc radius d + 0.5.
    let leads = |d: f64| (0..8).map(|k| format!("Z{:03} {d}\nZ{:03} {d}\nZ{:03} {}\nZ{:03} {}\n", 68 + 6 * k, 69 + 6 * k, 72 + 6 * k, d + 0.5, 73 + 6 * k, d + 0.5)).collect::<String>();
    let section = |gas: u32, lead: f64, gap: f64| format!("Z000 \"##MATEXP0010##\"\nZ001 2.2\nZ002 3.2\nZ343 {gas}\nZ006 {gap}\n{}Z999 0\n", leads(lead));
    format!("# Demo laser\nA051 40000\nA058 3000\nA093 OFF\nB056 6.0\n{}{}", section(3, 5.0, 9.0), section(1, 2.0, 4.0))
}

/// Its technology table: 2.2–3.2 mm mild steel with oxygen (slow, booster
/// pierce at quality 3), then nitrogen (fast, the default record).
const GAS_TABLE: &str = "#- LASER -#\nW000 3\n\
    A000 \"##MATEXP0010##\"\nA001 2.2\nA002 3.2\nA005 3\nA008 0\nC009 3000\nD007 900\nD057 2900\nD107 2000\nD126 4\n\
    A000 \"##MATEXP0010##\"\nA001 2.2\nA002 3.2\nA005 1\nA008 1\nC009 7500\nD007 1500\nD057 5000\nD107 9000\nD126 2\n";

/// Its time settings: times from the table's speeds.
const GAS_TIMES: &str = "D014 3\nD017 2\nD018 2\nH006 0.7\nP001 0 999999 10000 10000 10000 10000 114000 140000\n";

/// A session on that laser in a made-up Lantek folder under `d`: its one
/// machine on the LC5 (`blm`) or the G-code post, saved in Settings →
/// Machines with gas number and name `gas`.
fn gas_session(d: &Path, blm: bool, gas: (u32, &str)) -> (Session, OnMachine) {
    gas_session_on(d, blm, gas, &gas_machine_file())
}

/// `gas_session` with the machine file `file`.
fn gas_session_on(d: &Path, blm: bool, gas: (u32, &str), file: &str) -> (Session, OnMachine) {
    let root = d.join("Lantek");
    let m = crate::settings::Machine { gas_id: gas.0, gas_name: gas.1.into(), ..demo_machine_with("Demo laser", blm, Default::default()) };
    let cfg = shop_settings(&root, file, vec![m]);
    std::fs::write(root.join("MchFiles").join("PstAdi06.TT1"), GAS_TABLE).unwrap();
    std::fs::write(root.join("MchFiles").join("PstAdi06.TM1"), GAS_TIMES).unwrap();
    let mut s = Session::new(Ctx::builtin());
    s.ctx.cfg = cfg;
    let on = apply_machine(&mut s);
    (s, on)
}

/// A made-up job on that laser, as saved before jobs carried a gas: two
/// plates with two holes and a mark, one turned, a hole's lead moved by hand.
fn job_saved_before_gas(d: &Path, s: &mut Session) -> PathBuf {
    let job = d.join("DEMO-GAS.snjob");
    call(s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "mild steel", "thickness": 3, "force": true}));
    call(s, "import-drawing", None, json!({"path": plate_with_two_holes(d).to_str().unwrap(), "qty": 2, "layers": "MARK=mark"}));
    call(s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    call(s, "place", None, json!({"part": 1, "x": 450, "y": 50, "angle": 90}));
    call(s, "lead-edit", None, json!({"part": 1, "contour": 1, "in_length": 4, "in_angle": 90}));
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    v["spec"].as_object_mut().unwrap().remove("gas");
    std::fs::write(&job, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    job
}

/// The programs a job saved before jobs carried a gas writes on the made-up
/// laser: sheet 1's program and, on the LC5, its XML job sheet.
fn programs_of_job_saved_before_gas(post: &str, blm: bool, gas: (u32, &str)) -> (String, Option<String>) {
    let d = dir(&format!("gas_old_{post}"));
    let (mut s, _on) = gas_session(&d, blm, gas);
    let job = job_saved_before_gas(&d, &mut s);
    let saved = std::fs::read(&job).unwrap();
    // Opened afresh, as on the next day.
    let (mut s, _on) = gas_session(&d, blm, gas);
    call(&mut s, "info", Some(job.to_str().unwrap()), json!({}));
    // It opens with the machine's gas, as saved in Settings → Machines.
    assert_eq!(info_gas(&mut s), (gas.1.to_string(), gas.0 as u64, "machine".to_string()), "{post}");
    let text = programs(&mut s).remove(0);
    let xml = blm.then(|| {
        let e = call(&mut s, "export", None, json!({"dir": d.join("cnc").to_str().unwrap()}));
        let f = e["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_string()).find(|f| f.ends_with(".XML")).unwrap();
        std::fs::read_to_string(f).unwrap()
    });
    // Opening it and writing its programs leaves its file as it was.
    assert_eq!(std::fs::read(&job).unwrap(), saved, "{post}: the job file was rewritten");
    let _ = std::fs::remove_dir_all(&d);
    (text, xml)
}

#[test]
fn a_job_saved_before_jobs_carried_a_gas_writes_the_programs_it_wrote_before() {
    // The G-code post and the LC5 on a nitrogen machine, and an LC5 saved in
    // Settings as gas 2 named Oxygen or gas 5 named Water, neither of which
    // is a pair the LC5 list writes (5 is H2O there, GS2).
    for (post, blm, gas) in [("iso", false, (1, "Nitrogen")), ("lc5", true, (1, "Nitrogen")), ("lc5-saved-2-oxygen", true, (2, "Oxygen")), ("lc5-saved-5-water", true, (5, "Water"))] {
        let (text, xml) = programs_of_job_saved_before_gas(post, blm, gas);
        same_as_recorded(&format!("gas-old-{post}-sheet1.txt"), &text);
        if let Some(xml) = xml {
            same_as_recorded(&format!("gas-old-{post}-sheet1.xml"), &xml);
        }
    }
}

/// The job's gas as `info` shows it: (name, number, whose).
fn info_gas(s: &mut Session) -> (String, u64, String) {
    let i = call(s, "info", None, json!({}));
    let sh = &i["data"]["sheet"];
    (sh["gas"].as_str().unwrap_or_else(|| panic!("{i}")).to_string(), sh["gas_no"].as_u64().unwrap(), sh["gas_from"].as_str().unwrap().to_string())
}

#[test]
fn an_agent_sets_the_jobs_gas_by_name_or_number() {
    let d = dir("gas_set");
    let job = d.join("DEMO-1.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"material": "mild steel", "thickness": 12}));
    // A new job starts with the machine's gas (built-in: nitrogen) and keeps it in its file.
    assert_eq!(info_gas(&mut s), ("Nitrogen".into(), 1, "job".into()));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    assert_eq!(v["spec"]["gas"].as_u64(), Some(1));
    let r = call(&mut s, "set-sheet", None, json!({"gas": "oxygen"}));
    assert!(r["message"].as_str().unwrap().contains("Oxygen (3)"), "{r}");
    assert_eq!(info_gas(&mut s), ("Oxygen".into(), 3, "job".into()));
    call(&mut s, "set-sheet", None, json!({"gas": "NITROGEN"}));
    assert_eq!(info_gas(&mut s).1, 1);
    // By number, as a number or as text.
    call(&mut s, "set-sheet", None, json!({"gas": 3}));
    assert_eq!(info_gas(&mut s), ("Oxygen".into(), 3, "job".into()));
    call(&mut s, "set-sheet", None, json!({"gas": "2"}));
    assert_eq!(info_gas(&mut s).0, "Air");
    // The job file keeps the number, beside the material and thickness.
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    assert_eq!((v["spec"]["gas"].as_u64(), v["spec"]["thickness"].as_f64()), (Some(2), Some(12.0)));
    // `new` takes the gas too.
    let other = d.join("DEMO-2.snjob");
    let r = call(&mut s, "new", Some(other.to_str().unwrap()), json!({"material": "mild steel", "thickness": 12, "gas": "Oxygen"}));
    assert!(r["message"].as_str().unwrap().contains("Oxygen (3)"), "{r}");
    assert_eq!(info_gas(&mut s), ("Oxygen".into(), 3, "job".into()));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_unknown_gas_is_refused_with_the_list_of_gases() {
    let d = dir("gas_refused");
    let job = d.join("DEMO-1.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"thickness": 3}));
    let before = std::fs::read(&job).unwrap();
    for bad in [json!("helium"), json!(0), json!(6), json!("2.5"), json!("")] {
        let e = err(&mut s, "set-sheet", json!({"gas": bad}));
        assert!(e.contains("1 Nitrogen, 2 Air, 3 Oxygen, 4 Argon, 5 Water"), "{bad}: {e}");
    }
    assert_eq!(std::fs::read(&job).unwrap(), before, "a refused gas changed the job");
    // `new` refuses it too, and writes no job.
    let other = d.join("DEMO-2.snjob");
    let e = s.call("new", Some(other.to_str().unwrap()), &json!({"gas": "helium"})).err().expect("new with gas helium should be refused");
    assert!(e.contains("5 Water"), "{e}");
    assert!(!other.exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_lc5_job_set_to_oxygen_names_oxygen_3_in_every_program_and_xml() {
    let d = dir("gas_lc5");
    let job = d.join("DEMO-OX.snjob");
    let mut ctx = Ctx::builtin();
    ctx.blm.on = true;
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "mild steel", "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 2, "name": "DEMO-P1"}));
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    call(&mut s, "place", None, json!({"part": 1, "sheet": "new", "x": 50, "y": 50}));
    call(&mut s, "set-sheet", None, json!({"gas": "oxygen"}));
    // Every sheet program of the job names the job's gas (one gas per job).
    for text in programs(&mut s) {
        assert!(text.contains(";IDGAS=3\r\n;NOMEGAS=Oxygen\r\n"), "{text}");
    }
    let e = call(&mut s, "export", None, json!({"dir": d.join("cnc").to_str().unwrap()}));
    let xmls: Vec<String> = e["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).filter(|f| f.ends_with(".XML")).map(|f| std::fs::read_to_string(f).unwrap()).collect();
    assert_eq!(xmls.len(), 2);
    for x in &xmls {
        assert!(x.contains("\t<GasId>3</GasId>\r\n\t<GasName>Oxygen</GasName>\r\n"), "{x}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_lc5_job_set_to_water_names_gas_5_h2o_as_the_lc5_list_does() {
    // GS2: the LC5 names gas 5 H2O; people see Water. Agents may say either.
    for given in ["water", "H2O", "h2o"] {
        let d = dir(&format!("gas_water_{given}"));
        let job = d.join("DEMO-H2O.snjob");
        let mut ctx = Ctx::builtin();
        ctx.blm.on = true;
        let mut s = Session::new(ctx);
        call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "stainless", "thickness": 3}));
        call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 1, "name": "DEMO-P1"}));
        call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
        let r = call(&mut s, "set-sheet", None, json!({"gas": given}));
        assert!(r["message"].as_str().unwrap().contains("Water (5)"), "{r}");
        assert_eq!(info_gas(&mut s), ("Water".into(), 5, "job".into()), "{given}");
        let text = programs(&mut s).remove(0);
        assert!(text.contains(";IDGAS=5\r\n;NOMEGAS=H2O\r\n"), "{given}: {text}");
        let e = call(&mut s, "export", None, json!({"dir": d.join("cnc").to_str().unwrap()}));
        let f = e["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_string()).find(|f| f.ends_with(".XML")).unwrap();
        let x = std::fs::read_to_string(f).unwrap();
        assert!(x.contains("\t<GasId>5</GasId>\r\n\t<GasName>H2O</GasName>\r\n"), "{given}: {x}");
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// A job on the made-up gas laser: plates with two holes and a mark, two on
/// sheet 1 (one turned) and one on sheet 2, a hole's lead moved by hand.
fn gas_job(d: &Path, s: &mut Session) -> PathBuf {
    let job = d.join("DEMO-GAS.snjob");
    call(s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "mild steel", "thickness": 3, "force": true}));
    call(s, "import-drawing", None, json!({"path": plate_with_two_holes(d).to_str().unwrap(), "qty": 3, "layers": "MARK=mark"}));
    call(s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    call(s, "place", None, json!({"part": 1, "x": 450, "y": 50, "angle": 90}));
    call(s, "place", None, json!({"part": 1, "sheet": "new", "x": 50, "y": 50}));
    call(s, "lead-edit", None, json!({"part": 1, "contour": 1, "in_length": 4, "in_angle": 90}));
    job
}

/// Part 1's lead-ins as cut: (the one moved by hand, the longest other one), mm.
fn gas_leads(s: &mut Session) -> (f64, f64) {
    let pi = call(s, "part-info", None, json!({"part": 1}));
    let mut hand = None;
    let mut auto: f64 = 0.0;
    for c in pi["data"]["contours"].as_array().unwrap().iter().filter(|c| c["lead_in"].is_object()) {
        let l = c["lead_in"]["length_mm"].as_f64().unwrap();
        if c["lead_by_hand"] == true {
            hand = Some(l);
        } else {
            auto = auto.max(l);
        }
    }
    (hand.unwrap_or_else(|| panic!("no lead moved by hand: {pi}")), auto)
}

#[test]
fn switching_the_gas_switches_the_section_the_record_the_leads_and_the_cut_time() {
    for blm in [false, true] {
        let d = dir(&format!("gas_switch_{blm}"));
        let (mut s, _on) = gas_session(&d, blm, (1, "Nitrogen"));
        gas_job(&d, &mut s);
        let look = |s: &mut Session| {
            let t = call(s, "machine-tech", None, json!({}));
            let time = call(s, "info", None, json!({}))["data"]["totals"]["time_s"].as_f64().unwrap();
            (t, time)
        };
        // Nitrogen (the machine's): the nitrogen section and record.
        let (t, n_time) = look(&mut s);
        assert_eq!((t["data"]["section"]["number"].as_u64(), t["data"]["section"]["gas"].as_i64()), (Some(2), Some(1)), "{t}");
        assert_eq!((t["data"]["gas"]["number"].as_u64(), t["data"]["speeds"]["gas"].as_u64()), (Some(1), Some(1)), "{t}");
        assert!(t["data"]["speeds"]["source"].as_str().unwrap().contains("Nitrogen (1)"), "{t}");
        assert!(t["message"].as_str().unwrap().contains("Nitrogen (1)"), "{t}");
        assert_eq!(t["data"]["spacing"]["machine_gap"], 4.0);
        assert_eq!(t["data"]["speeds"]["cut_mm_min_by_quality"][2], 9000.0);
        let (n_hand, n_auto) = gas_leads(&mut s);
        // Oxygen: the oxygen section (5 mm leads) and record (slower).
        call(&mut s, "set-sheet", None, json!({"gas": "oxygen"}));
        let (t, o_time) = look(&mut s);
        assert_eq!((t["data"]["section"]["number"].as_u64(), t["data"]["section"]["gas"].as_i64()), (Some(1), Some(3)), "{t}");
        assert_eq!((t["data"]["gas"]["number"].as_u64(), t["data"]["speeds"]["gas"].as_u64()), (Some(3), Some(3)), "{t}");
        assert!(t["data"]["speeds"]["source"].as_str().unwrap().contains("Oxygen (3)"), "{t}");
        assert!(t["data"]["table"].as_str().unwrap().contains("Oxygen (3)"), "{t}");
        assert_eq!(t["data"]["spacing"]["machine_gap"], 9.0);
        assert_eq!(t["data"]["speeds"]["cut_mm_min_by_quality"][2], 2000.0);
        let (o_hand, o_auto) = gas_leads(&mut s);
        assert_eq!(o_hand, n_hand, "the lead moved by hand stays");
        assert!(o_auto > n_auto + 1.0, "oxygen leads {o_auto} mm vs nitrogen {n_auto} mm");
        assert!(o_time > n_time, "oxygen {o_time} s vs nitrogen {n_time} s");
        // The LC5 pierces quality 3 with the record's pierce mode: 4 for oxygen.
        if blm {
            let text = programs(&mut s).remove(0);
            assert!(next_l_codes(&text).contains(&(4, 3)), "{text}");
        }
        // machine-tech looks at another gas without changing the job.
        let t = call(&mut s, "machine-tech", None, json!({"gas": "nitrogen"}));
        assert_eq!(t["data"]["section"]["number"].as_u64(), Some(2), "{t}");
        assert_eq!(info_gas(&mut s).1, 3);
        assert!(err(&mut s, "machine-tech", json!({"gas": "helium"})).contains("3 Oxygen"));
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[test]
fn changing_the_gas_of_a_nested_job_keeps_every_sheet_and_says_what_changed() {
    let d = dir("gas_nested");
    let (mut s, _on) = gas_session(&d, true, (1, "Nitrogen"));
    let job = gas_job(&d, &mut s);
    // Nested afresh on a larger sheet, so nothing is marked changed since;
    // the first piece then turned by hand to 30° (NST-14).
    call(&mut s, "set-sheet", None, json!({"w": 2000, "h": 1000}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    call(&mut s, "turn", None, json!({"sheet": 1, "item": 1, "angle": 30}));
    let placed = |job: &Path| jobfile::load(job).unwrap().sheets.iter().map(|sh| sh.iter().map(|p| (p.x, p.y, p.turns, p.spin)).collect::<Vec<_>>()).collect::<Vec<_>>();
    let before = placed(&job);
    let (spin, turned_hand, turned_auto) = piece_leads(&job, 1);
    assert!(spin.deg > 0.0, "{spin:?}");
    let (hand, _) = gas_leads(&mut s);
    // No question about the nestings, unlike a thickness change.
    let r = call(&mut s, "set-sheet", None, json!({"gas": "oxygen"}));
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("Gas: Nitrogen (1) → Oxygen (3)"), "{m}");
    assert!(m.contains(&format!("{} nested sheet(s) kept", before.len())), "{m}");
    assert!(m.contains("0010 mild steel 2.2–3.2 mm, Nitrogen (1)") && m.contains("0010 mild steel 2.2–3.2 mm, Oxygen (3)"), "{m}");
    assert!(m.contains("lead") && m.contains("time"), "{m}");
    assert_eq!(placed(&job), before, "every sheet and part stays where it was, turned as it was");
    assert_eq!(gas_leads(&mut s).0, hand, "the lead moved by hand stays");
    // The turned piece keeps its turn and its lead moved by hand, point for
    // point; its automatic leads follow the oxygen section.
    let (spin_after, hand_after, auto_after) = piece_leads(&job, 1);
    assert_eq!(spin_after, spin);
    assert_eq!(hand_after, turned_hand, "the turned piece's lead moved by hand stays");
    assert!(auto_after > turned_auto, "oxygen leads {auto_after} mm vs nitrogen {turned_auto} mm on the turned piece");
    let i = call(&mut s, "info", None, json!({}));
    assert_eq!(i["data"]["changed_since_nest"], false, "{i}");
    // The same gas again: nothing changes.
    let r = call(&mut s, "set-sheet", None, json!({"gas": 3}));
    assert!(r["message"].as_str().unwrap().contains("already"), "{r}");
    // With a thickness change too, the nestings question still comes first.
    assert!(err(&mut s, "set-sheet", json!({"gas": "nitrogen", "thickness": 2})).contains("nestings=keep"));
    assert_eq!(info_gas(&mut s).1, 3, "a refused change changed the gas");
    let _ = std::fs::remove_dir_all(&d);
}

/// Sheet 1's piece `item` (from 1) as planned: its turn beyond the quarter
/// turns, the path of its lead-in moved by hand, and its longest other lead-in, mm.
fn piece_leads(job: &Path, item: usize) -> (crate::nest::Spin, Vec<P>, f64) {
    let j = jobfile::load(job).unwrap();
    let plan = j.plans().remove(0);
    let mine: Vec<&crate::cnc::Contour> = plan.contours.iter().filter(|c| c.part_no == item).collect();
    let hand = mine.iter().find(|c| c.lead_hand).unwrap_or_else(|| panic!("no lead moved by hand on #{item}")).lead_path.clone();
    let auto = mine.iter().filter(|c| !c.lead_hand).map(|c| crate::leads::path_len(&c.lead_path)).fold(0.0, f64::max);
    (j.sheets[0][item - 1].spin, hand, auto)
}

#[test]
fn setting_the_sheet_a_job_already_has_saves_nothing_and_adds_no_undo_step() {
    let d = dir("gas_same");
    let job = d.join("DEMO-SAME.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"material": "mild steel", "thickness": 3}));
    call(&mut s, "set-sheet", None, json!({"gas": "oxygen"}));
    let backup = backup_path(&job);
    let (file, kept) = (std::fs::read(&job).unwrap(), std::fs::read(&backup).unwrap());
    // The gas it has, then the material and thickness it has: nothing to save.
    let r = call(&mut s, "set-sheet", None, json!({"gas": "OXYGEN"}));
    assert!(r["message"].as_str().unwrap().contains("Gas: already Oxygen (3)."), "{r}");
    call(&mut s, "set-sheet", None, json!({"material": "mild steel", "thickness": 3}));
    assert_eq!(std::fs::read(&job).unwrap(), file, "the job file was written");
    assert_eq!(std::fs::read(&backup).unwrap(), kept, "the backup was replaced");
    // No undo step either: undo takes back the last real change, oxygen.
    call(&mut s, "undo", None, json!({}));
    assert_eq!(info_gas(&mut s), ("Nitrogen".into(), 1, "job".into()));
    // A job saved before jobs carried a gas: picking the gas it shows (the
    // machine's) is a change, and the job keeps it.
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    v["spec"].as_object_mut().unwrap().remove("gas");
    std::fs::write(&job, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    call(&mut s, "info", Some(jp), json!({}));
    assert_eq!(info_gas(&mut s), ("Nitrogen".into(), 1, "machine".into()));
    let r = call(&mut s, "set-sheet", None, json!({"gas": "nitrogen"}));
    assert!(r["message"].as_str().unwrap().contains("Gas: Nitrogen (1) (the machine's) → Nitrogen (1);"), "{r}");
    assert_eq!(info_gas(&mut s), ("Nitrogen".into(), 1, "job".into()));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    assert_eq!(v["spec"]["gas"].as_u64(), Some(1));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_new_job_starts_with_the_machines_gas_and_keeps_it() {
    let d = dir("gas_new");
    // A machine saved with oxygen: new jobs are oxygen jobs.
    let (mut s, _on) = gas_session(&d, true, (3, "Oxygen"));
    let job = d.join("DEMO-NEW.snjob");
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"material": "mild steel", "thickness": 3}));
    assert_eq!(info_gas(&mut s), ("Oxygen".into(), 3, "job".into()));
    // The machine's gas changed in Settings later: the job keeps its own.
    s.ctx.cfg.machines[0].gas_id = 1;
    s.ctx.cfg.machines[0].gas_name = "Nitrogen".into();
    let _on2 = apply_machine(&mut s);
    assert_eq!(info_gas(&mut s), ("Oxygen".into(), 3, "job".into()));
    // A machine saved as 2 named Oxygen (not the list's pair): a new job has
    // no gas of its own and writes the machine's as saved.
    s.ctx.cfg.machines[0].gas_id = 2;
    s.ctx.cfg.machines[0].gas_name = "Oxygen".into();
    let _on3 = apply_machine(&mut s);
    let other = d.join("DEMO-NEW2.snjob");
    call(&mut s, "new", Some(other.to_str().unwrap()), json!({"material": "mild steel", "thickness": 3}));
    assert_eq!(info_gas(&mut s), ("Oxygen".into(), 2, "machine".into()));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&other).unwrap()).unwrap();
    assert!(v["spec"].get("gas").is_none(), "{}", v["spec"]);
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 1}));
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    assert!(programs(&mut s)[0].contains(";IDGAS=2\r\n;NOMEGAS=Oxygen\r\n"));
    // Saved as 5 named Water: not the LC5's pair (5 is H2O, GS2), so a new
    // job keeps writing it as saved. Saved as 5 named H2O: a water job.
    for (name, own, written) in [("Water", "machine", ";IDGAS=5\r\n;NOMEGAS=Water\r\n"), ("H2O", "job", ";IDGAS=5\r\n;NOMEGAS=H2O\r\n")] {
        s.ctx.cfg.machines[0].gas_id = 5;
        s.ctx.cfg.machines[0].gas_name = name.into();
        let _on = apply_machine(&mut s);
        let job = d.join(format!("DEMO-NEW-{name}.snjob"));
        call(&mut s, "new", Some(job.to_str().unwrap()), json!({"material": "mild steel", "thickness": 3}));
        let (shown, no, from) = info_gas(&mut s);
        assert_eq!((no, from.as_str()), (5, own), "{name}");
        assert_eq!(shown, if own == "job" { "Water" } else { name }, "{name}");
        call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 1}));
        call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
        assert!(programs(&mut s)[0].contains(written), "{name}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_job_saved_with_a_gas_opens_with_it_on_another_pc_sharing_the_library() {
    let d = dir("gas_shared");
    let lib = d.join("Shared").join("Library");
    let pc = |who: Who, gas: (u32, &str)| {
        let (mut s, on) = gas_session(&d.join(&who.pc), true, gas);
        s.ctx.library_dir = lib.clone();
        s.ctx.who = who.as_agent();
        (s, on)
    };
    crate::library::create(&lib).unwrap();
    // PROG-1, its machine on nitrogen, makes an oxygen job and saves it in the Library.
    let (mut one, _on) = pc(Who::new("sam", "PROG-1"), (1, "Nitrogen"));
    let jp = d.join("DEMO-SHARED.snjob");
    call(&mut one, "new", Some(jp.to_str().unwrap()), json!({"material": "mild steel", "thickness": 3, "gas": "oxygen"}));
    call(&mut one, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 1, "name": "DEMO-P1"}));
    let id = call(&mut one, "library", None, json!({"mode": "save-job"}))["data"]["id"].as_u64().unwrap();
    // The part saved in the Library carries no gas.
    call(&mut one, "library", None, json!({"mode": "save-part", "parts": "1"}));
    for e in std::fs::read_dir(&lib).unwrap().flatten().filter(|e| e.path().is_dir()) {
        for f in walk(&e.path()) {
            let t = std::fs::read_to_string(&f).unwrap_or_default();
            if t.contains("DEMO-P1") && !t.contains("DEMO-SHARED") {
                assert!(!t.contains("\"gas\""), "a library part carries a gas: {}", f.display());
            }
        }
    }
    drop(_on);
    // PROG-2, its machine on air, opens it: oxygen still.
    let (mut two, _on2) = pc(Who::new("kim", "PROG-2"), (2, "Air"));
    let jp2 = d.join("DEMO-SHARED-2.snjob");
    call(&mut two, "new", Some(jp2.to_str().unwrap()), json!({}));
    call(&mut two, "library", None, json!({"mode": "open", "id": id}));
    assert_eq!(info_gas(&mut two), ("Oxygen".into(), 3, "job".into()));
    let t = call(&mut two, "machine-tech", None, json!({}));
    assert_eq!(t["data"]["section"]["gas"].as_i64(), Some(3), "{t}");
    let _ = std::fs::remove_dir_all(&d);
}


// ---------------------------------------------------------------------------
// The job's gas on screen (MAC-39, GS15–GS17).
// ---------------------------------------------------------------------------

#[test]
fn picking_oxygen_on_the_sheet_tab_gives_the_same_job_as_set_sheet_gas_oxygen() {
    // GS15: the Sheet tab's pick and set-sheet gas= change the job through
    // one engine function. A nested job with a lead moved by hand.
    let d = dir("gas_pick");
    let (mut s, _on) = gas_session(&d, true, (1, "Nitrogen"));
    let job = gas_job(&d, &mut s);
    let as_saved = jobfile::load(&job).unwrap();
    // The agent.
    let r = call(&mut s, "set-sheet", None, json!({"gas": "oxygen"}));
    let by_agent = jobfile::load(&job).unwrap();
    // The Sheet tab: the window's copy of the job, picked Oxygen.
    let mut spec = as_saved.spec.clone();
    let pick = crate::engine::pick_job_gas(&mut spec, crate::gas::Gas::Oxygen, &mut as_saved.parts.clone(), &as_saved.sheets, &as_saved.formats, &as_saved.manual_cuts, &s.ctx.blm);
    assert!(pick.changed);
    assert_eq!(spec, by_agent.spec, "the same sheet settings");
    assert_eq!(spec.gas, Some(crate::gas::Gas::Oxygen));
    // Nothing else of the job changes: sheets, parts, leads, not marked changed.
    assert_eq!((&by_agent.sheets, by_agent.stale), (&as_saved.sheets, as_saved.stale));
    assert_eq!(serde_json::to_string(&by_agent.parts).unwrap(), serde_json::to_string(&as_saved.parts).unwrap());
    // The same words on screen as in the agent's reply.
    assert!(pick.note.starts_with("Gas: Nitrogen (1) → Oxygen (3)"), "{}", pick.note);
    assert!(r["message"].as_str().unwrap().ends_with(&pick.note), "{r}\n{}", pick.note);
    // Picking the gas it has: no change, so the window adds no undo step.
    let again = crate::engine::pick_job_gas(&mut spec, crate::gas::Gas::Oxygen, &mut by_agent.parts.clone(), &by_agent.sheets, &by_agent.formats, &by_agent.manual_cuts, &s.ctx.blm);
    assert!(!again.changed);
    assert_eq!(again.note, "Gas: already Oxygen (3).");
    assert_eq!(spec, by_agent.spec);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_library_list_shows_each_jobs_gas_and_listing_rewrites_nothing() {
    // GS16: jobs of several gases, and one saved before jobs carried a gas,
    // which shows the machine's (as saved in Settings → Machines).
    let d = dir("gas_lib_list");
    let (mut s, _on) = gas_session(&d, true, (1, "Nitrogen"));
    let lib = d.join("Library");
    crate::library::create(&lib).unwrap();
    s.ctx.library_dir = lib.clone();
    for (name, gas) in [("DEMO-OX", Some("oxygen")), ("DEMO-WATER", Some("H2O")), ("DEMO-AIR", Some("2")), ("DEMO-OLD", None)] {
        let jp = d.join(format!("{name}.snjob"));
        call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"name": name, "material": "mild steel", "thickness": 3, "gas": gas.unwrap_or("nitrogen")}));
        call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 1, "name": format!("{name}-P1")}));
        if gas.is_none() {
            // As saved before jobs carried a gas.
            let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&jp).unwrap()).unwrap();
            v["spec"].as_object_mut().unwrap().remove("gas");
            std::fs::write(&jp, serde_json::to_string_pretty(&v).unwrap()).unwrap();
            call(&mut s, "info", Some(jp.to_str().unwrap()), json!({}));
        }
        call(&mut s, "library", None, json!({"mode": "save-job"}));
    }
    call(&mut s, "library", None, json!({"mode": "save-part", "parts": "1"}));
    let files: Vec<(PathBuf, Vec<u8>)> = walk(&lib).into_iter().map(|f| (f.clone(), std::fs::read(&f).unwrap())).collect();
    let l = call(&mut s, "library", None, json!({"mode": "list"}));
    let rows = l["data"].as_array().unwrap();
    let job = |name: &str| rows.iter().find(|r| r["kind"] == "job" && r["name"] == name).unwrap_or_else(|| panic!("{name}: {l}"));
    let gas = |name: &str| {
        let r = job(name);
        (r["gas"].as_str().unwrap().to_string(), r["gas_no"].as_u64().unwrap(), r["gas_from"].as_str().unwrap().to_string())
    };
    assert_eq!(gas("DEMO-OX"), ("Oxygen".into(), 3, "job".into()));
    assert_eq!(gas("DEMO-WATER"), ("Water".into(), 5, "job".into()));
    assert_eq!(gas("DEMO-AIR"), ("Air".into(), 2, "job".into()));
    assert_eq!(gas("DEMO-OLD"), ("Nitrogen".into(), 1, "machine".into()));
    assert_eq!((job("DEMO-OX")["material"].as_str(), job("DEMO-OX")["thickness"].as_f64()), (Some("Mild steel"), Some(3.0)));
    // A library part never carries a gas.
    let part = rows.iter().find(|r| r["kind"] == "product").unwrap_or_else(|| panic!("{l}"));
    assert!(part.get("gas").is_none() && part.get("gas_no").is_none(), "{part}");
    // Listing reads; it writes no record and no list.
    for (f, bytes) in &files {
        assert_eq!(&std::fs::read(f).unwrap(), bytes, "{} was rewritten by listing", f.display());
    }
    // The machine saved as 2 named Oxygen: the old job shows it as saved.
    s.ctx.cfg.machines[0].gas_id = 2;
    s.ctx.cfg.machines[0].gas_name = "Oxygen".into();
    let _on2 = apply_machine(&mut s);
    let l = call(&mut s, "library", None, json!({"mode": "list"}));
    let old = l["data"].as_array().unwrap().iter().find(|r| r["name"] == "DEMO-OLD").unwrap().clone();
    assert_eq!((old["gas"].as_str(), old["gas_no"].as_u64(), old["gas_from"].as_str()), (Some("Oxygen"), Some(2), Some("machine")), "{old}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_message_after_programs_are_written_names_the_material_thickness_and_gas() {
    // GS16: "3 programs written: Mild steel 12.7 mm, Oxygen".
    for blm in [true, false] {
        let d = dir(&format!("gas_written_{blm}"));
        let (mut s, _on) = gas_session(&d, blm, (1, "Nitrogen"));
        let job = d.join("DEMO-WRITTEN.snjob");
        call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "mild steel", "thickness": 12.7, "gas": "oxygen"}));
        call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 3}));
        // One piece on each of three sheets.
        call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
        for _ in 0..2 {
            call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50, "sheet": "new"}));
        }
        let out = d.join("cnc");
        let e = call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
        let m = e["message"].as_str().unwrap();
        assert!(m.starts_with("3 programs written: Mild steel 12.7 mm, Oxygen. "), "{m}");
        assert!(m.contains("a parts report") && m.contains(&out.join("DEMO-WRITTEN").display().to_string()), "{m}");
        // A job saved before jobs carried a gas names the machine's, as such.
        let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
        v["spec"].as_object_mut().unwrap().remove("gas");
        std::fs::write(&job, serde_json::to_string_pretty(&v).unwrap()).unwrap();
        let e = call(&mut s, "export", Some(job.to_str().unwrap()), json!({"dir": out.to_str().unwrap()}));
        let m = e["message"].as_str().unwrap();
        assert!(m.starts_with("3 programs written: Mild steel 12.7 mm, Nitrogen (the machine's). "), "{m}");
        // ... and a machine saved as 2 named Oxygen, as saved, with its number.
        s.ctx.cfg.machines[0].gas_id = 2;
        s.ctx.cfg.machines[0].gas_name = "Oxygen".into();
        let _on2 = apply_machine(&mut s);
        let e = call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
        let m = e["message"].as_str().unwrap();
        assert!(m.starts_with("3 programs written: Mild steel 12.7 mm, Oxygen (gas 2, the machine's as saved). "), "{m}");
        let _ = std::fs::remove_dir_all(&d);
    }
    // One program, and the thickness in inches as the window shows it.
    let spec = SheetSpec { thickness: 12.7, gas: Some(crate::gas::Gas::Water), ..crate::engine::default_spec() };
    let base = crate::blm::BlmSettings::for_machine("Demo laser");
    let one = vec![Placed { part: 0, x: 0.0, y: 0.0, w: 10.0, h: 10.0, turns: 0, mirror: false, spin: Default::default() }];
    assert_eq!(crate::engine::programs_written(&[one.clone()], &[], &[], &spec, &base, crate::units::LenUnit::Mm), "1 program written: Mild steel 12.7 mm, Water");
    // An empty sheet (one added by hand, JS9) gets no program.
    assert_eq!(crate::engine::programs_written(&[one.clone(), vec![], one], &[], &[], &spec, &base, crate::units::LenUnit::Inch), "2 programs written: Mild steel 0.5 in (1/2\"), Water");
}

#[test]
fn the_machines_report_flags_a_saved_gas_that_isnt_on_the_list() {
    // GS17: as Settings → Machines shows it.
    for (gas, flagged) in [((2, "Oxygen"), true), ((5, "Water"), true), ((5, "H2O"), false), ((3, "Oxygen"), false)] {
        let d = dir(&format!("gas_machines_{}_{}", gas.0, gas.1));
        let (mut s, _on) = gas_session(&d, true, gas);
        let r = call(&mut s, "machines", None, json!({}));
        let m = &r["data"]["machines"][0];
        assert_eq!((m["gas"].as_str(), m["gas_no"].as_u64()), (Some(gas.1), Some(gas.0 as u64)), "{m}");
        assert_eq!(m.get("gas_note").is_some(), flagged, "{m}");
        if flagged {
            assert!(m["gas_note"].as_str().unwrap().contains("until you pick a gas"), "{m}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[test]
fn a_new_gas_with_a_new_thickness_and_nestings_removed_says_no_sheet_was_kept() {
    // GS14: the reply says what the gas changed on the sheets that stay. With
    // nestings=remove there are none left: no sheet kept, no cut time.
    let d = dir("gas_remove");
    let (mut s, _on) = gas_session(&d, true, (1, "Nitrogen"));
    let job = gas_job(&d, &mut s);
    let r = call(&mut s, "set-sheet", None, json!({"thickness": 2.5, "gas": "oxygen", "nestings": "remove"}));
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("Mild steel 2.5 mm, Oxygen (3)") && m.contains("Removed 2 nested sheet(s)"), "{m}");
    assert!(m.contains("Gas: Nitrogen (1) → Oxygen (3)") && m.contains("no nested sheets"), "{m}");
    assert!(!m.contains("kept") && !m.contains("cut time"), "{m}");
    let j = jobfile::load(&job).unwrap();
    assert!(j.sheets.is_empty() && j.formats.is_empty(), "{:?}", j.sheets);
    assert_eq!(info_gas(&mut s), ("Oxygen".into(), 3, "job".into()));
    // nestings=keep: the sheets stay, and the reply says so with their cut time.
    let (mut s, _on) = gas_session(&d, true, (1, "Nitrogen"));
    gas_job(&d, &mut s);
    let r = call(&mut s, "set-sheet", None, json!({"thickness": 2.5, "gas": "oxygen", "nestings": "keep"}));
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("Kept the nested sheets") && m.contains("2 nested sheet(s) kept; cut time"), "{m}");
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// A new job's gas, on every path a job is made (MAC-39, #104: GS12, GS18).
// ---------------------------------------------------------------------------

/// A made-up LC5 program set in `d` as the LC5 post writes it: `<name>.zip`
/// with the sheet program (3 mm STEEL on a 1000 × 500 sheet, a 100 × 50
/// plate placed twice) and `<name>.XML` beside it. `gas` is the sheet
/// program's `;IDGAS=` / `;NOMEGAS=` pair (None: no gas lines), `xml_gas`
/// the job sheet's `GasId` / `GasName` (None: no gas tags).
fn lc5_set(d: &Path, name: &str, gas: Option<(&str, &str)>, xml_gas: Option<(&str, &str)>) -> PathBuf {
    lc5_set_of(d, name, "STEEL", gas, xml_gas)
}

/// `lc5_set` whose sheet program's header (`;<material>,1000,500,3`) names
/// `material`.
fn lc5_set_of(d: &Path, name: &str, material: &str, gas: Option<(&str, &str)>, xml_gas: Option<(&str, &str)>) -> PathBuf {
    let sub = format!("{name}701");
    let gas_lines = gas.map_or(String::new(), |(n, g)| format!(";IDGAS={n}\r\n;NOMEGAS={g}\r\n"));
    let call_at = |k: usize, x: u32| format!("ORIG({x},10,0)\r\nN{k} CALL\"/_n_wks_dir/_n_sheet_wpd/_n_{sub}_spf\"\r\n");
    let sheet = format!(
        ";ADILAS\r\n;{material},1000,500,3\r\n;IDMAT=0010\r\n;NOMEMAT=STEEL\r\n;ALIASMAT=STEEL\r\n{gas_lines};Postprocessor version 2.0.0\r\nR12=3\r\nR21=1000\r\nR22=500\r\nINITNEST\r\n{}{}ENDNEST\r\nRET\r\n",
        call_at(1, 10),
        call_at(2, 200)
    );
    let part = "INITPART(1)\r\nNEXT_L(0,0,0,1,3)\r\nPROFILE\r\nG01 X100. Y0.\r\nG01 X100. Y50.\r\nG01 X0. Y50.\r\nLASTLINE(0,0,0,1,0.,50.,0.,0.,0,0)\r\nENDGEO\r\n";
    let files = vec![(format!("{name}.SPF"), sheet), (format!("{sub}.SPF"), part.to_string())];
    let zip = d.join(format!("{name}.zip"));
    std::fs::write(&zip, crate::blm::zip(&files)).unwrap();
    let gas_tags = xml_gas.map_or(String::new(), |(n, g)| format!("\t<GasId>{n}</GasId>\r\n\t<GasName>{g}</GasName>\r\n"));
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<General>\r\n\t<NestingName>{name}</NestingName>\r\n\t<JobName>DEMO-SET</JobName>\r\n\t<MatName>STEEL</MatName>\r\n\t<Thickness>3</Thickness>\r\n{gas_tags}\t<Files>\r\n\t\t<SubPrg>\r\n\t\t\t<CNCSub>{sub}</CNCSub>\r\n\t\t\t<PartRef>DEMO-PLATE</PartRef>\r\n\t\t</SubPrg>\r\n\t</Files>\r\n</General>\r\n"
    );
    std::fs::write(d.join(format!("{name}.XML")), xml).unwrap();
    zip
}

#[test]
fn a_subprogram_called_turned_opens_as_the_same_part_turned_and_writes_back_the_same_way() {
    // BL81: the second call turns the plate's subprogram 90° about ORIG.
    let d = dir("lc5_turned_call");
    let calls = "ORIG(10,10,0)\r\nN1 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_DEMOTURN701_spf\"\r\nORIG(400,10,90)\r\nN2 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_DEMOTURN701_spf\"\r\n";
    let sheet = format!(";ADILAS\r\n;STEEL,1000,500,3\r\n;IDMAT=0010\r\n;NOMEMAT=STEEL\r\n;ALIASMAT=STEEL\r\n;Postprocessor version 2.0.0\r\nR12=3\r\nR21=1000\r\nR22=500\r\nINITNEST\r\n{calls}ENDNEST\r\nRET\r\n");
    let part = "INITPART(1)\r\nNEXT_L(0,0,0,1,3)\r\nPROFILE\r\nG01 X100. Y0.\r\nG01 X100. Y50.\r\nG01 X0. Y50.\r\nLASTLINE(0,0,0,1,0.,50.,0.,0.,0,0)\r\nENDGEO\r\n";
    let set = d.join("DEMOTURN.zip");
    std::fs::write(&set, crate::blm::zip(&[("DEMOTURN.SPF".into(), sheet), ("DEMOTURN701.SPF".into(), part.into())])).unwrap();
    let mut ctx = Ctx::builtin();
    ctx.blm.on = true;
    let mut s = Session::new(ctx);
    let job = d.join("DEMO-TURN.snjob");
    call(&mut s, "import-program", Some(job.to_str().unwrap()), json!({"path": set.to_str().unwrap()}));
    let j = jobfile::load(&job).unwrap();
    assert_eq!((j.parts.len(), j.parts[0].qty, j.parts[0].w, j.parts[0].h), (1, 2, 100.0, 50.0), "one part, placed twice");
    let turned = j.sheets[0][1];
    assert_eq!(turned.angle(), 90.0);
    let box_ = [turned.x, turned.y, turned.w, turned.h].map(|v| (v * 1000.0).round() / 1000.0);
    assert_eq!(box_, [350.0, 10.0, 50.0, 100.0], "turned about ORIG");
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    assert_eq!(text.matches("INITPART").count(), 1, "{text}");
    assert_eq!(text.lines().filter(|l| l.starts_with("ORIG(") && l.ends_with(",90)")).count(), 1, "{text}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_part_opened_from_a_program_keeps_its_leads_where_the_program_put_them() {
    // AL15: the plate's program starts its outline on the top edge, not on
    // the corner the automatic leads would take. Opened, the part starts
    // there, and written again every copy (one turned 180°) starts there.
    let d = dir("lc5_kept_starts");
    let calls = "ORIG(10,10,0)\r\nN1 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_DEMOKEEP701_spf\"\r\nORIG(400,200,180)\r\nN2 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_DEMOKEEP701_spf\"\r\n";
    let sheet = format!(";ADILAS\r\n;STEEL,1000,500,3\r\n;IDMAT=0010\r\n;NOMEMAT=STEEL\r\n;ALIASMAT=STEEL\r\n;Postprocessor version 2.0.0\r\nR12=3\r\nR21=1000\r\nR22=500\r\nINITNEST\r\n{calls}ENDNEST\r\nRET\r\n");
    let part = "INITPART(1)\r\nNEXT_L(60,55,0,1,3)\r\nG01 G41 X60. Y50.\r\nPROFILE\r\nG01 X0. Y50.\r\nG01 X0. Y0.\r\nG01 X100. Y0.\r\nG01 X100. Y50.\r\nLASTLINE(0,0,0,1,100.,50.,60.,50.,0,0)\r\nENDGEO\r\n";
    let set = d.join("DEMOKEEP.zip");
    std::fs::write(&set, crate::blm::zip(&[("DEMOKEEP.SPF".into(), sheet), ("DEMOKEEP701.SPF".into(), part.into())])).unwrap();
    let mut ctx = Ctx::builtin();
    ctx.blm.on = true;
    let mut s = Session::new(ctx);
    let job = d.join("DEMO-KEEP.snjob");
    call(&mut s, "import-program", Some(job.to_str().unwrap()), json!({"path": set.to_str().unwrap()}));
    let info = call(&mut s, "part-info", None, json!({"part": 1}));
    let outline = info["data"]["contours"].as_array().unwrap().iter().find(|c| c["kind"] == "outside").unwrap().clone();
    assert_eq!(outline["lead_start"], json!([60.0, 50.0]), "{info}");
    assert_eq!(info["data"]["technology"]["corner_start"], json!(false), "{info}");
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let sub = text.split("INITPART").nth(1).unwrap();
    assert_eq!(text.matches("INITPART").count(), 1, "{text}");
    assert!(sub.contains(" X60. Y50.\r\nPROFILE"), "starts on the top edge: {sub}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_part_opened_from_a_program_cuts_its_holes_in_the_programs_order() {
    // CO30: the program cuts the plate's right hole first, then the left,
    // then the middle one, which no automatic order would. Opened and
    // written again, both copies cut them in that order and so share one
    // subprogram.
    let d = dir("lc5_kept_order");
    let calls = "ORIG(10,10,0)\r\nN1 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_DEMOORDER701_spf\"\r\nORIG(10,300,0)\r\nN2 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_DEMOORDER701_spf\"\r\n";
    let sheet = format!(";ADILAS\r\n;STEEL,1000,500,3\r\n;IDMAT=0010\r\n;NOMEMAT=STEEL\r\n;ALIASMAT=STEEL\r\n;Postprocessor version 2.0.0\r\nR12=3\r\nR21=1000\r\nR22=500\r\nINITNEST\r\n{calls}ENDNEST\r\nRET\r\n");
    let hole = |x: f64, first: u8| format!("NEXT_L({x},50,{first},2,1)\r\nG01 G41 X{}. Y50.\r\nPROFILE\r\nG03 X{}. Y50. I-5. J0.\r\nLASTLINE(0,0,0,3,{}.,50.,{}.,50.,5.,0.)\r\n", x + 5.0, x - 5.0, x - 5.0, x + 5.0);
    let outline = "NEXT_L(100,105,1,1,3)\r\nG01 G41 X100. Y100.\r\nPROFILE\r\nG01 X0. Y100.\r\nG01 X0. Y0.\r\nG01 X200. Y0.\r\nG01 X200. Y100.\r\nLASTLINE(0,0,0,1,200.,100.,100.,100.,0,0)\r\n";
    let part = format!("INITPART(1)\r\n{}{}{}{outline}ENDGEO\r\n", hole(170.0, 0), hole(30.0, 1), hole(100.0, 1));
    let set = d.join("DEMOORDER.zip");
    std::fs::write(&set, crate::blm::zip(&[("DEMOORDER.SPF".into(), sheet), ("DEMOORDER701.SPF".into(), part)])).unwrap();
    let mut ctx = Ctx::builtin();
    ctx.blm.on = true;
    let mut s = Session::new(ctx);
    let job = d.join("DEMO-ORDER.snjob");
    call(&mut s, "import-program", Some(job.to_str().unwrap()), json!({"path": set.to_str().unwrap()}));
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    assert_eq!(text.matches("INITPART").count(), 1, "both copies call one subprogram: {text}");
    let sub = text.split("INITPART").nth(1).unwrap();
    let xs: Vec<f64> = sub.match_indices("NEXT_L(").map(|(i, _)| sub[i + 7..].split(',').next().unwrap().parse().unwrap()).collect();
    let near = |x: f64, want: f64| (x - want).abs() < 10.0;
    assert!(xs.len() == 4 && near(xs[0], 170.0) && near(xs[1], 30.0) && near(xs[2], 100.0), "holes in the program's order: {xs:?}\n{sub}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_part_opened_from_a_program_keeps_each_cuts_lead_and_its_arcs() {
    // AL18: each cut keeps the lead-in the program gave it, whatever the
    // tables say now: the left hole a 2.5 mm straight, the middle hole a
    // 2 mm straight and an R1 arc into it, the outline a 7 mm straight.
    // BL83: the right hole was cut as three arcs, where its drawing's arcs
    // met, and is written back as three, not as two halves.
    let d = dir("lc5_kept_leads");
    let sheet = ";ADILAS\r\n;STEEL,1000,500,3\r\n;IDMAT=0010\r\n;NOMEMAT=STEEL\r\n;ALIASMAT=STEEL\r\n;Postprocessor version 2.0.0\r\nR12=3\r\nR21=1000\r\nR22=500\r\nINITNEST\r\nORIG(10,10,0)\r\nN1 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_DEMOLEADS701_spf\"\r\nENDNEST\r\nRET\r\n";
    let left = "NEXT_L(32.5,50.,0,2,1)\r\nG01 G41 X35. Y50.\r\nPROFILE\r\nG03 X25. Y50. I-5. J0.\r\nLASTLINE(0,0,0,3,25.,50.,35.,50.,5.,0.)\r\n";
    let middle = "NEXT_L(102.,49.,1,2,1)\r\nG01 G41 X104. Y49.\r\nPROFILE\r\nG03 X105. Y50. I0. J1.\r\nG03 X95. Y50. I-5. J0.\r\nLASTLINE(0,0,0,3,95.,50.,105.,50.,5.,0.)\r\n";
    let right = "NEXT_L(172.5,50.,1,2,1)\r\nG01 G41 X175. Y50.\r\nPROFILE\r\nG03 X170. Y55. I-5. J0.\r\nG03 X165. Y50. I0. J-5.\r\nLASTLINE(0,0,0,3,165.,50.,175.,50.,5.,0.)\r\n";
    let outline = "NEXT_L(100.,107.,1,1,3)\r\nG01 G42 X100. Y100.\r\nPROFILE\r\nG01 X200. Y100.\r\nG01 X200. Y0.\r\nG01 X0. Y0.\r\nG01 X0. Y100.\r\nLASTLINE(0,0,0,1,0.,100.,100.,100.,0,0)\r\n";
    let part = format!("INITPART(1)\r\n{left}{middle}{right}{outline}ENDGEO\r\n");
    let set = d.join("DEMOLEADS.zip");
    std::fs::write(&set, crate::blm::zip(&[("DEMOLEADS.SPF".into(), sheet.into()), ("DEMOLEADS701.SPF".into(), part)])).unwrap();
    let mut ctx = Ctx::builtin();
    ctx.blm.on = true;
    let mut s = Session::new(ctx);
    let job = d.join("DEMO-LEADS.snjob");
    call(&mut s, "import-program", Some(job.to_str().unwrap()), json!({"path": set.to_str().unwrap()}));
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let sub = text.split("INITPART").nth(1).unwrap();
    for want in [
        "NEXT_L(32.5,50.,",
        "X35. Y50.\r\nPROFILE\r\n",
        "NEXT_L(102.,49.,",
        "X104. Y49.\r\nPROFILE\r\nG03 X105. Y50. I0. J1.\r\n",
        "NEXT_L(172.5,50.,",
        // BL28: no CORNER where the program wrote none.
        "X175. Y50.\r\nPROFILE\r\nG03 X170. Y55. I-5. J0.\r\nG03 X165. Y50. I0. J-5.\r\nLASTLINE(",
        "NEXT_L(100.,107.,",
        "X100. Y100.\r\nPROFILE\r\n",
    ] {
        assert!(sub.contains(want), "the program's own lead or arcs: {want:?} in\n{sub}");
    }
    // The job file keeps them, so agents see them too.
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    let geo = &v["parts"][0]["custom"];
    assert_eq!(geo["program_leads"].as_array().map(Vec::len), Some(4), "{geo}");
    assert!(geo["program_ends"].as_array().is_some_and(|e| e.len() >= 6), "{geo}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_part_opened_from_a_program_keeps_its_end_micro_joints() {
    // BL90: the hole the program ended with LASTLINE(1,…) keeps its
    // automatic end micro-joint and the outline it wrote with 0 keeps none,
    // whatever the size classes say now (the machine here has it off).
    let d = dir("lc5_kept_end_joints");
    let sheet = ";ADILAS\r\n;STEEL,1000,500,3\r\n;IDMAT=0010\r\n;NOMEMAT=STEEL\r\n;ALIASMAT=STEEL\r\n;Postprocessor version 2.0.0\r\nR12=3\r\nR21=1000\r\nR22=500\r\nINITNEST\r\nORIG(10,10,0)\r\nN1 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_DEMOJOINT701_spf\"\r\nENDNEST\r\nRET\r\n";
    let hole = "NEXT_L(32.5,50.,0,2,1)\r\nG01 G41 X35. Y50.\r\nPROFILE\r\nG03 X25. Y50. I-5. J0.\r\nLASTLINE(1,0,0,3,25.,50.,35.,50.,5.,0.)\r\n";
    let outline = "NEXT_L(100.,107.,1,1,3)\r\nG01 G42 X100. Y100.\r\nPROFILE\r\nG01 X200. Y100.\r\nG01 X200. Y0.\r\nG01 X0. Y0.\r\nG01 X0. Y100.\r\nLASTLINE(0,0,0,1,0.,100.,100.,100.,0,0)\r\n";
    let set = d.join("DEMOJOINT.zip");
    std::fs::write(&set, crate::blm::zip(&[("DEMOJOINT.SPF".into(), sheet.into()), ("DEMOJOINT701.SPF".into(), format!("INITPART(1)\r\n{hole}{outline}ENDGEO\r\n"))])).unwrap();
    let mut ctx = Ctx::builtin();
    ctx.blm.on = true;
    let mut s = Session::new(ctx);
    let job = d.join("DEMO-JOINT.snjob");
    call(&mut s, "import-program", Some(job.to_str().unwrap()), json!({"path": set.to_str().unwrap()}));
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let sub = text.split("INITPART").nth(1).unwrap();
    assert!(sub.contains("LASTLINE(1,0.,0,3,25.,50.,35.,50.,"), "{sub}");
    assert!(sub.contains("LASTLINE(0,0,0,1,0.,100.,100.,100.,"), "{sub}");
    // The job file keeps it, so agents see it too.
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    assert_eq!(v["parts"][0]["custom"]["program_end_joints"].as_array().map(Vec::len), Some(1), "{v}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_opened_program_writes_back_what_it_kept() {
    // A made-up program set with no XML, its subprogram's zero 5 mm off
    // the low-left corner of what it cuts. Opened and written again, the
    // subprogram comes back as it was:
    let d = dir("lc5_written_back");
    let sheet = ";ADILAS\r\n;STEEL,1000,500,3\r\n;IDMAT=0010\r\n;NOMEMAT=STEEL\r\n;ALIASMAT=STEEL\r\n;Postprocessor version 2.0.0\r\nR12=3\r\nR21=1000\r\nR22=500\r\nINITNEST\r\nORIG(10,10,0)\r\nN1 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_DEMOPLATE701_spf\"\r\nENDNEST\r\nRET\r\n";
    // BL95: a stroke ended on a plain move, its one move split too.
    let plain = "NEXT_L(20.,80.,0,0,9)\r\nG01 G40 X24. Y80.\r\nPROFILE\r\nG01 X30. Y80.\r\n";
    // BL89: a closed square, then one move run back on from its start: no PROFILE.
    let square = "NEXT_L(20.,40.,1,0,9)\r\nG01 G40 X24. Y40.\r\nPROFILE\r\nG01 X30. Y40.\r\nCORNER\r\nG01 X30. Y50.\r\nCORNER\r\nG01 X20. Y50.\r\nCORNER\r\nLASTLINE(0,0,0,1,20.,50.,20.,40.,0,0)\r\nLASTLINE(0,0,0,1,20.,40.,15.,35.,0,0)\r\n";
    // BL28: a stroke through (140, 70) twice, sharp only the second time.
    let retrace = "NEXT_L(130.,70.,1,0,9)\r\nG01 G40 X134. Y70.\r\nPROFILE\r\nG01 X140. Y70.\r\nG01 X150. Y70.\r\nCORNER\r\nG01 X150. Y80.\r\nCORNER\r\nG01 X140. Y70.\r\nCORNER\r\nLASTLINE(0,0,0,1,140.,70.,150.,62.,0,0)\r\n";
    // BL78: a split the program worked out before rounding, 0.003 mm off.
    let split = "NEXT_L(170.,70.,1,0,9)\r\nG01 G40 X170.003 Y70.025\r\nPROFILE\r\nG01 X170. Y70.05\r\nLASTLINE(0,0,0,1,170.,70.05,175.,70.05,0,0)\r\n";
    // AL19, BL94: a square hole run 1 mm past its start, then a lead-out.
    let hole = "NEXT_L(65.,50.,1,2,1)\r\nG01 G41 X60. Y50.\r\nPROFILE\r\nG01 X60. Y40.\r\nG01 X80. Y40.\r\nG01 X80. Y60.\r\nG01 X60. Y60.\r\nG01 X60. Y50.\r\nLASTLINE(0,0,0,1,60.,50.,60.,49.,0,0)\r\nLASTLINE(0,0,0,1,60.,49.,63.,47.,0,0)\r\n";
    // BL76, BL90: an end micro-joint after a lead arc whose rounded centre
    // is 1.005 from its start and 1.000 from its end: R is the end's.
    let round = "NEXT_L(102.,29.,1,2,1)\r\nG01 G41 X104. Y29.\r\nPROFILE\r\nG03 X105. Y30. I0. J1.005\r\nG03 X95. Y30. I-5. J0.\r\nLASTLINE(1,1.,0,3,95.,30.,105.,30.,5.,0.)\r\n";
    let outline = "NEXT_L(105.,112.,1,2,3)\r\nG01 G41 X105. Y105.\r\nPROFILE\r\nG01 X205. Y105.\r\nG01 X205. Y5.\r\nG01 X5. Y5.\r\nG01 X5. Y105.\r\nLASTLINE(0,0,0,1,5.,105.,105.,105.,0,0)\r\n";
    let part = format!(";M01\r\nR16=chk_pret\r\nCICLA:\r\nINITPART(1)\r\n;DEMO-PLATE\r\n{plain}{square}{retrace}{split}{hole}{round}{outline}ENDGEO\r\n");
    let set = d.join("DEMOPLATE.zip");
    std::fs::write(&set, crate::blm::zip(&[("DEMOPLATE.SPF".into(), sheet.into()), ("DEMOPLATE701.SPF".into(), part)])).unwrap();
    let mut ctx = Ctx::builtin();
    ctx.blm.on = true;
    let mut s = Session::new(ctx);
    let job = d.join("DEMO-PLATE.snjob");
    call(&mut s, "import-program", Some(job.to_str().unwrap()), json!({"path": set.to_str().unwrap()}));
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let (main, sub) = text.split_once("INITPART").unwrap();
    // BL93: called from the program's own zero, not the low-left corner.
    assert!(main.contains("ORIG(10,10,0)\r\n"), "{main}");
    // The part is named as its subprogram names it.
    assert!(sub.starts_with("(1)\r\n;DEMO-PLATE\r\n"), "{sub}");
    for (rule, want) in [
        ("BL95", "NEXT_L(20.,80.,0,0,9)\r\nG01 G40 X24. Y80.\r\nPROFILE\r\nG01 X30. Y80.\r\nNEXT_L("),
        ("BL89", "LASTLINE(0,0,0,1,20.,50.,20.,40.,0,0)\r\nLASTLINE(0,0,0,1,20.,40.,15.,35.,0,0)\r\n"),
        ("BL28", "PROFILE\r\nG01 X140. Y70.\r\nG01 X150. Y70.\r\nCORNER\r\nG01 X150. Y80.\r\nCORNER\r\nG01 X140. Y70.\r\nCORNER\r\nLASTLINE("),
        ("BL78", "G01 G40 X170.003 Y70.025\r\nPROFILE\r\n"),
        ("AL19", "G01 X60. Y50.\r\nLASTLINE(0,0,0,1,60.,50.,60.,49.,0,0)\r\nLASTLINE(0,0,0,1,60.,49.,63.,47.,0,0)\r\n"),
        ("BL76", "LASTLINE(1,1.,0,3,95.,30.,105.,30.,5.,0.)\r\n"),
        ("AL18", "NEXT_L(105.,112.,1,2,3)\r\nG01 G41 X105. Y105.\r\nPROFILE\r\nG01 X205. Y105.\r\n"),
    ] {
        assert!(sub.contains(want), "{rule}: {want:?} in\n{sub}");
    }
    // The job file keeps it all, so agents see it too.
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    let geo = &v["parts"][0]["custom"];
    assert_eq!(v["parts"][0]["name"], "DEMO-PLATE", "{v}");
    assert_eq!(geo["program_plain_ends"].as_array().map(Vec::len), Some(1), "{geo}");
    assert!(geo["program_origin"].is_array(), "{geo}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_sheet_opened_from_a_program_keeps_where_it_called_its_cut_off() {
    // BL91: the program called its cut-off subprogram between its two parts
    // (as the original does once parts are added to a sheet opened from a
    // program); written again, it is called there, right after that part.
    let d = dir("lc5_cut_off_kept");
    let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
    let plan = crate::cnc::plan(&[], &[], &spec);
    let line = crate::cutoff::CutLine { pts: vec![[600.0, 0.0], [600.0, 500.0]], kind: crate::cutoff::CutKind::Remnant };
    let made = crate::blm::sheet_set(1, &[], &[], &spec, &plan, &[line], &[], &Default::default(), &crate::blm::BlmSettings::for_spec(&spec, "LC5", "J-1"), 1);
    let cut = made.spf.iter().find(|f| f.0.ends_with("701.SPF")).unwrap().1.clone();
    let called = |n: usize, at: &str, sub: &str| format!("ORIG({at},0)\r\nN{n} CALL\"/_n_wks_dir/_n_sheet_wpd/_n_DEMOCUT{sub}_spf\"\r\n");
    let sheet = format!(
        ";ADILAS\r\n;STEEL,1000,500,3\r\n;IDMAT=0010\r\n;NOMEMAT=STEEL\r\n;ALIASMAT=STEEL\r\n;Postprocessor version 2.0.0\r\nR12=3\r\nR21=1000\r\nR22=500\r\nINITNEST\r\n{}{}{}ENDNEST\r\nRET\r\n",
        called(1, "10,10", "701"),
        called(2, "600,-0.02", "702"),
        called(3, "200,10", "701")
    );
    let part = "INITPART(1)\r\nNEXT_L(0,0,0,1,3)\r\nPROFILE\r\nG01 X100. Y0.\r\nG01 X100. Y50.\r\nG01 X0. Y50.\r\nLASTLINE(0,0,0,1,0.,50.,0.,0.,0,0)\r\nENDGEO\r\n";
    let set = d.join("DEMOCUT.zip");
    std::fs::write(&set, crate::blm::zip(&[("DEMOCUT.SPF".into(), sheet), ("DEMOCUT701.SPF".into(), part.into()), ("DEMOCUT702.SPF".into(), cut)])).unwrap();
    let mut ctx = Ctx::builtin();
    ctx.blm.on = true;
    let mut s = Session::new(ctx);
    let job = d.join("DEMO-CUT.snjob");
    call(&mut s, "import-program", Some(job.to_str().unwrap()), json!({"path": set.to_str().unwrap()}));
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    let main = text.split("ENDNEST").next().unwrap();
    let calls: Vec<&str> = main.lines().filter(|l| l.contains(" CALL")).collect();
    assert_eq!(calls.len(), 3, "{main}");
    assert!(calls[0].contains("701_spf") && calls[1].contains("702_spf") && calls[2].contains("701_spf"), "{main}");
    // The job file keeps it, so agents see it too.
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    assert!(v["formats"][0]["cut_off_after"].is_array(), "{}", v["formats"]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_job_opened_from_an_lc5_set_written_with_oxygen_is_an_oxygen_job() {
    // GS18: the set names its gas, and the job takes it, whatever the
    // machine's gas (here nitrogen).
    let d = dir("gas_set_oxygen");
    let (mut s, _on) = gas_session(&d, true, (1, "Nitrogen"));
    let set = lc5_set(&d, "DEMOOXY", Some(("3", "Oxygen")), Some(("3", "Oxygen")));
    let job = d.join("DEMO-OXY.snjob");
    let r = call(&mut s, "import-program", Some(job.to_str().unwrap()), json!({"path": set.to_str().unwrap()}));
    assert!(r["message"].as_str().unwrap().contains("Oxygen (3)"), "{r}");
    assert_eq!(info_gas(&mut s), ("Oxygen".into(), 3, "job".into()));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    assert_eq!(v["spec"]["gas"].as_u64(), Some(3), "kept in the job file");
    // Its programs name oxygen again.
    assert!(programs(&mut s)[0].contains(";IDGAS=3\r\n;NOMEGAS=Oxygen\r\n"));
    let _ = std::fs::remove_dir_all(&d);
}

/// Open the made-up set `set` as job `name` in `d`: the reply's message, and
/// the job's gas as `info` shows it.
fn open_set(s: &mut Session, d: &Path, name: &str, set: &Path) -> (String, (String, u64, String)) {
    let job = d.join(format!("{name}.snjob"));
    let r = call(s, "import-program", Some(job.to_str().unwrap()), json!({"path": set.to_str().unwrap()}));
    (r["message"].as_str().unwrap().to_string(), info_gas(s))
}

#[test]
fn a_set_that_names_no_gas_of_the_list_starts_the_job_with_the_machines() {
    // GS18 with GS2: the LC5 writes 5 as H2O, so a set naming 5 H2O is a
    // water job. A set naming no gas (empty, GS2), none at all, or a pair
    // the LC5 list doesn't write gives the job a new job's gas (GS12), and
    // the reply says what the set named.
    let d = dir("gas_set_awkward");
    let (mut s, _on) = gas_session(&d, true, (1, "Nitrogen"));
    let (m, g) = open_set(&mut s, &d, "DEMO-H2O", &lc5_set(&d, "DEMOH2O", Some(("5", "H2O")), Some(("5", "H2O"))));
    assert_eq!(g, ("Water".into(), 5, "job".into()), "{m}");
    assert!(m.contains("Water (5)") && !m.contains("name"), "{m}");
    assert!(programs(&mut s)[0].contains(";IDGAS=5\r\n;NOMEGAS=H2O\r\n"));
    for (name, gas, said) in [
        ("DEMOEMPTY", Some(("", "")), "the programs name no gas, so the job starts with the machine's gas, Nitrogen"),
        ("DEMONONE", None, "the programs name no gas, so the job starts with the machine's gas, Nitrogen"),
        ("DEMOOFF", Some(("7", "Helium")), "the programs name gas 7 \"Helium\", which isn't one of the LC5's gases (1 Nitrogen, 2 Air, 3 Oxygen, 4 Argon, 5 H2O), so the job starts with the machine's gas, Nitrogen"),
        ("DEMOZERO", Some(("0", "")), "the programs name gas 0 \"\", which isn't one of the LC5's gases"),
        ("DEMOWATER", Some(("5", "Water")), "the programs name gas 5 \"Water\", which isn't one of the LC5's gases"),
    ] {
        let (m, g) = open_set(&mut s, &d, name, &lc5_set(&d, name, gas, gas));
        assert_eq!(g, ("Nitrogen".into(), 1, "job".into()), "{name}: {m}");
        assert!(m.contains(said), "{name}: {m}");
    }
    // On a machine saved as 2 named Oxygen (not the list's pair), a set
    // naming no gas gives a job without one of its own, cut with the
    // machine's as saved, as a new job would be.
    let (mut s, _on) = gas_session(&d, true, (2, "Oxygen"));
    let (m, g) = open_set(&mut s, &d, "DEMO-EMPTY-2", &lc5_set(&d, "DEMOEMPTY2", Some(("", "")), Some(("", ""))));
    assert_eq!(g, ("Oxygen".into(), 2, "machine".into()), "{m}");
    assert!(m.contains("so the job has none of its own and is cut with the machine's: Oxygen (gas 2, the machine's as saved)"), "{m}");
    assert!(programs(&mut s)[0].contains(";IDGAS=2\r\n;NOMEGAS=Oxygen\r\n"));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(d.join("DEMO-EMPTY-2.snjob")).unwrap()).unwrap();
    assert!(v["spec"].get("gas").is_none(), "{}", v["spec"]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn when_the_sheet_program_and_its_xml_name_different_gases_the_program_wins() {
    // One gas per job: the sheet program is what the LC5 runs, so its gas
    // decides, and the reply says the XML named another (MAC-71). Without
    // gas lines in the program, the XML's gas decides.
    let d = dir("gas_set_disagree");
    let (mut s, _on) = gas_session(&d, true, (1, "Nitrogen"));
    let (m, g) = open_set(&mut s, &d, "DEMO-MIX", &lc5_set(&d, "DEMOMIX", Some(("3", "Oxygen")), Some(("1", "Nitrogen"))));
    assert_eq!(g, ("Oxygen".into(), 3, "job".into()), "{m}");
    assert!(m.contains("the sheet program names Oxygen (3) and its XML job sheet Nitrogen (1): the job takes the sheet program's"), "{m}");
    let (m, g) = open_set(&mut s, &d, "DEMO-XML", &lc5_set(&d, "DEMOXML", None, Some(("4", "Argon"))));
    assert_eq!(g, ("Argon".into(), 4, "job".into()), "{m}");
    assert!(!m.contains("name"), "{m}");
    // A folder with two sheets' programs naming different gases: only the
    // sheet picked is opened, so each job takes its own sheet's gas.
    let folder = d.join("two-sheets");
    std::fs::create_dir_all(&folder).unwrap();
    for (n, gas) in [("DEMOA", "3\r\n;NOMEGAS=Oxygen"), ("DEMOB", "1\r\n;NOMEGAS=Nitrogen")] {
        std::fs::write(folder.join(format!("{n}.SPF")), format!(";ADILAS\r\n;STEEL,1000,500,3\r\n;IDGAS={gas}\r\nINITNEST\r\nORIG(10,10,0)\r\nN1 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_{n}701_spf\"\r\nENDNEST\r\n")).unwrap();
        std::fs::write(folder.join(format!("{n}701.SPF")), "NEXT_L(0,0,0,1,3)\r\nPROFILE\r\nG01 X100. Y0.\r\nG01 X100. Y50.\r\nG01 X0. Y50.\r\nLASTLINE(0,0,0,1,0.,50.,0.,0.,0,0)\r\nENDGEO\r\n").unwrap();
    }
    let (m, g) = open_set(&mut s, &d, "DEMO-A", &folder.join("DEMOA.SPF"));
    assert_eq!(g, ("Oxygen".into(), 3, "job".into()), "{m}");
    let (m, g) = open_set(&mut s, &d, "DEMO-B", &folder.join("DEMOB.SPF"));
    assert_eq!(g, ("Nitrogen".into(), 1, "job".into()), "{m}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn every_way_an_agent_makes_a_job_gives_it_the_machines_gas() {
    // GS12: `new`, a job per material from `import-xml`, and a job opened
    // from programs that name no gas (GS18), on a machine saved with oxygen:
    // the same machine, material and thickness give the same gas, kept in
    // each job's file.
    let d = dir("gas_paths");
    let (mut s, _on) = gas_session(&d, true, (3, "Oxygen"));
    let job = d.join("DEMO-NEW.snjob");
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"material": "mild steel", "thickness": 3}));
    let xml = d.join("DEMO-ORDER.xml");
    std::fs::write(&xml, "<Import>\n<Product Reference=\"DEMO-1\" Material=\"Mild steel\" Thickness=\"3\" Quantity=\"2\"/>\n<Product Reference=\"DEMO-2\" Material=\"AISI304\" Thickness=\"1.5\" Quantity=\"1\"/>\n</Import>\n").unwrap();
    let r = call(&mut s, "import-xml", None, json!({"path": xml.to_str().unwrap(), "dir": d.join("xml").to_str().unwrap()}));
    let from_xml: Vec<PathBuf> = r["files"].as_array().unwrap().iter().map(|f| PathBuf::from(f.as_str().unwrap())).collect();
    assert_eq!(from_xml.len(), 2, "one job per material: {r}");
    let set = lc5_set(&d, "DEMONOGAS", Some(("", "")), Some(("", "")));
    let opened = d.join("DEMO-OPENED.snjob");
    call(&mut s, "import-program", Some(opened.to_str().unwrap()), json!({"path": set.to_str().unwrap()}));
    for f in [job.clone(), from_xml[0].clone(), from_xml[1].clone(), opened.clone()] {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(v["spec"]["gas"].as_u64(), Some(3), "{}", f.display());
        call(&mut s, "info", Some(f.to_str().unwrap()), json!({}));
        assert_eq!(info_gas(&mut s), ("Oxygen".into(), 3, "job".into()), "{}", f.display());
    }
    // The ones for mild steel 3 mm (new, the XML's first, the programs): one gas.
    for f in [&job, &from_xml[0], &opened] {
        let j = jobfile::load(f).unwrap();
        assert_eq!((j.spec.material, j.spec.thickness, j.spec.gas), (0, 3.0, Some(crate::gas::Gas::Oxygen)), "{}", f.display());
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_job_saved_with_its_gas_keeps_it_when_the_machines_gas_changes() {
    // A new job keeps the gas it started with (GS12): opened again after the
    // machine's gas changed in Settings → Machines, it is still an oxygen
    // job, writes oxygen, and opening it rewrites nothing.
    let d = dir("gas_kept");
    let (mut s, _on) = gas_session(&d, true, (3, "Oxygen"));
    let job = d.join("DEMO-KEPT.snjob");
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "mild steel", "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 1}));
    call(&mut s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    let saved = std::fs::read(&job).unwrap();
    drop(_on);
    // The next day, the machine is saved with nitrogen.
    let (mut s, _on) = gas_session(&d, true, (1, "Nitrogen"));
    call(&mut s, "info", Some(job.to_str().unwrap()), json!({}));
    assert_eq!(info_gas(&mut s), ("Oxygen".into(), 3, "job".into()));
    assert!(programs(&mut s)[0].contains(";IDGAS=3\r\n;NOMEGAS=Oxygen\r\n"));
    assert_eq!(std::fs::read(&job).unwrap(), saved, "opening the job rewrote it");
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Automatic micro-joints follow the job's gas (GS14).
// ---------------------------------------------------------------------------

/// The made-up laser of `gas_machine_file` with micro-joints in its 2.2–3.2
/// mm mild steel sections: oxygen 2 mm joints, one every 40 mm at quality 1
/// and 60 mm at quality 3; nitrogen 0.5 mm joints every 150 and 200 mm; an
/// air section that gives no joint values (the built-in table's then, MTL7);
/// no section for argon or water (the machine's own: 0.8 mm, every 90 and
/// 120 mm).
fn gas_joints_machine_file() -> String {
    let leads = |d: f64| (0..8).map(|k| format!("Z{:03} {d}\nZ{:03} {d}\nZ{:03} {}\nZ{:03} {}\n", 68 + 6 * k, 69 + 6 * k, 72 + 6 * k, d + 0.5, 73 + 6 * k, d + 0.5)).collect::<String>();
    let section = |gas: u32, lead: f64, joints: &str| format!("Z000 \"##MATEXP0010##\"\nZ001 2.2\nZ002 3.2\nZ343 {gas}\nZ006 6\n{}{joints}Z999 0\n", leads(lead));
    format!(
        "# Demo laser\nA051 40000\nA058 3000\nA093 OFF\nB056 6.0\nF005 0.8\nF150 90\nF158 120\n{}{}{}",
        section(3, 5.0, "X005 2.0\nX150 40\nX158 60\n"),
        section(1, 2.0, "X005 0.5\nX150 150\nX158 200\n"),
        section(2, 3.0, "")
    )
}

/// A nitrogen job on that laser: a 300 × 200 mm plate on the sheet.
fn joints_job(d: &Path, s: &mut Session) -> PathBuf {
    let job = d.join("DEMO-JOINTS.snjob");
    call(s, "new", Some(job.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "mild steel", "thickness": 3, "gas": "nitrogen", "force": true}));
    call(s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 1}));
    call(s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
    job
}

/// Piece `item` (from 1) of sheet 1 as cut: how many micro-joints its outline
/// gets, and their gaps in mm (to 0.01 mm).
fn outline_joints(job: &Path, item: usize) -> (usize, Vec<f64>) {
    let plan = jobfile::load(job).unwrap().plans().remove(0);
    let c = plan.contours.iter().find(|c| c.part_no == item && !c.inner).unwrap_or_else(|| panic!("no outline for #{item}"));
    let mut gaps: Vec<f64> = c.joints.iter().map(|(a, b)| ((b - a) * 100.0).round() / 100.0).collect();
    gaps.dedup();
    (c.joints.len(), gaps)
}

#[test]
fn automatic_micro_joints_follow_the_gas_to_the_new_sections_gap_and_spacing() {
    let d = dir("gas_joints_follow");
    let (mut s, _on) = gas_session_on(&d, false, (1, "Nitrogen"), &gas_joints_machine_file());
    let job = joints_job(&d, &mut s);
    call(&mut s, "joints", None, json!({"mode": "auto"}));
    // Nitrogen: 0.5 mm joints, one per 200 mm of the 1000 mm outline, made even (AM1).
    assert_eq!(outline_joints(&job, 1), (6, vec![0.5]));
    let r = call(&mut s, "set-sheet", None, json!({"gas": "oxygen"}));
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("automatic micro-joints follow the new gas on 1 part"), "{m}");
    // Oxygen: 2 mm joints, one per 60 mm (17, made even).
    assert_eq!(outline_joints(&job, 1), (18, vec![2.0]));
    let t = &call(&mut s, "part-info", None, json!({"part": 1}))["data"]["technology"];
    assert_eq!((t["joint_width"].as_f64(), t["joint_every"].as_f64()), (Some(2.0), Some(60.0)), "{t}");
    // The program is the one an oxygen job given Automatic joints writes.
    let oxygen = programs(&mut s);
    let d2 = dir("gas_joints_fresh");
    let (mut s2, _on2) = gas_session_on(&d2, false, (1, "Nitrogen"), &gas_joints_machine_file());
    let fresh = joints_job(&d2, &mut s2);
    call(&mut s2, "set-sheet", None, json!({"gas": "oxygen"}));
    call(&mut s2, "joints", None, json!({"mode": "auto"}));
    assert_eq!(outline_joints(&fresh, 1), (18, vec![2.0]));
    assert_eq!(oxygen, programs(&mut s2));
    // Automatic again: the oxygen spacing it has now stays.
    call(&mut s, "joints", None, json!({"mode": "auto"}));
    assert_eq!(outline_joints(&job, 1), (18, vec![2.0]));
    // Oxygen again: nothing changes, nothing is saved.
    let file = std::fs::read(&job).unwrap();
    let r = call(&mut s, "set-sheet", None, json!({"gas": "oxygen"}));
    assert!(r["message"].as_str().unwrap().contains("Gas: already Oxygen (3)."), "{r}");
    assert_eq!(std::fs::read(&job).unwrap(), file);
    // Back to nitrogen: its joints again.
    call(&mut s, "set-sheet", None, json!({"gas": "nitrogen"}));
    assert_eq!(outline_joints(&job, 1), (6, vec![0.5]));
    let _ = std::fs::remove_dir_all(&d);
    let _ = std::fs::remove_dir_all(&d2);
}

#[test]
fn each_part_takes_the_joint_spacing_of_its_own_cut_quality_for_the_new_gas() {
    let d = dir("gas_joints_quality");
    let (mut s, _on) = gas_session_on(&d, false, (1, "Nitrogen"), &gas_joints_machine_file());
    let job = joints_job(&d, &mut s);
    // A second plate, cut at quality 1; the first is cut at the machine's.
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 1}));
    call(&mut s, "place", None, json!({"part": 2, "x": 450, "y": 50}));
    call(&mut s, "tech-set", None, json!({"parts": 2, "quality": 1}));
    call(&mut s, "joints", None, json!({"mode": "auto"}));
    // Nitrogen: quality 3 one per 200 mm, quality 1 one per 150 mm (7, made even).
    assert_eq!((outline_joints(&job, 1), outline_joints(&job, 2)), ((6, vec![0.5]), (8, vec![0.5])));
    let r = call(&mut s, "set-sheet", None, json!({"gas": "oxygen"}));
    assert!(r["message"].as_str().unwrap().contains("automatic micro-joints follow the new gas on 2 parts"), "{r}");
    // Oxygen: one per 60 mm and one per 40 mm (25, made even).
    assert_eq!((outline_joints(&job, 1), outline_joints(&job, 2)), ((18, vec![2.0]), (26, vec![2.0])));
    let every = |s: &mut Session, p: usize| call(s, "part-info", None, json!({"part": p}))["data"]["technology"]["joint_every"].as_f64();
    assert_eq!((every(&mut s, 1), every(&mut s, 2)), (Some(60.0), Some(40.0)));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_joint_gap_or_spacing_set_by_hand_stays_when_the_gas_changes() {
    let d = dir("gas_joints_hand");
    let (mut s, _on) = gas_session_on(&d, false, (1, "Nitrogen"), &gas_joints_machine_file());
    let job = joints_job(&d, &mut s);
    for (k, (x, y)) in [(450, 50), (50, 280), (450, 280)].into_iter().enumerate() {
        call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 1}));
        call(&mut s, "place", None, json!({"part": k + 2, "x": x, "y": y}));
    }
    // 1: Automatic, one per 100 mm given. 2: Automatic, then a 1 mm gap set.
    // 3: Automatic, then a spacing set: the nitrogen one, 200 mm.
    // 4: two joints placed on its lines, no Automatic: its own 0.5 mm gap.
    call(&mut s, "joints", None, json!({"mode": "auto", "parts": 1, "every": 100}));
    call(&mut s, "joints", None, json!({"mode": "auto", "parts": "2,3"}));
    call(&mut s, "tech-set", None, json!({"parts": 2, "joint_width": 1.0}));
    call(&mut s, "tech-set", None, json!({"parts": 3, "joint_every": 200}));
    call(&mut s, "joint-at", None, json!({"part": 4, "elements": "1,3"}));
    let all = |job: &Path| (1..=4).map(|k| outline_joints(job, k)).collect::<Vec<_>>();
    assert_eq!(all(&job), vec![(10, vec![0.5]), (6, vec![1.0]), (6, vec![0.5]), (2, vec![0.5])]);
    let program = programs(&mut s);
    let r = call(&mut s, "set-sheet", None, json!({"gas": "oxygen"}));
    assert!(r["message"].as_str().unwrap().contains("automatic micro-joints follow the new gas on 3 parts"), "{r}");
    // 1 keeps its spacing and takes oxygen's gap; 2 keeps its gap and takes
    // oxygen's spacing; 3 keeps its spacing; 4 keeps its joints as they were.
    assert_eq!(all(&job), vec![(10, vec![2.0]), (18, vec![1.0]), (6, vec![2.0]), (2, vec![0.5])]);
    // And back: the same joints as before, so the same program.
    call(&mut s, "set-sheet", None, json!({"gas": "nitrogen"}));
    assert_eq!(programs(&mut s), program);
    let _ = std::fs::remove_dir_all(&d);
}

/// Take `keys` out of every part's technology in the job file at `job`, and
/// the gas out of its sheet with `gas`, as a job saved before them reads.
fn saved_before(job: &Path, keys: &[&str], gas: bool) {
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(job).unwrap()).unwrap();
    if gas {
        v["spec"].as_object_mut().unwrap().remove("gas");
    }
    for p in v["parts"].as_array_mut().unwrap() {
        if let Some(t) = p["tech"].as_object_mut() {
            for k in keys {
                t.remove(*k);
            }
        }
    }
    std::fs::write(job, serde_json::to_string_pretty(&v).unwrap()).unwrap();
}

#[test]
fn a_job_saved_before_with_automatic_joints_writes_the_same_program_and_keeps_its_joints() {
    let d = dir("gas_joints_old");
    let (mut s, _on) = gas_session_on(&d, false, (1, "Nitrogen"), &gas_joints_machine_file());
    let job = joints_job(&d, &mut s);
    // Saved before jobs carried a gas: its section is the first for the
    // material and thickness, oxygen's, so Automatic gave oxygen's joints.
    saved_before(&job, &[], true);
    call(&mut s, "joints", Some(job.to_str().unwrap()), json!({"mode": "auto"}));
    assert_eq!(outline_joints(&job, 1), (18, vec![2.0]));
    let program = programs(&mut s);
    // Saved before nestpro kept which joint values were the machine's.
    saved_before(&job, &["joint_width_machine", "joint_every_machine"], false);
    let saved = std::fs::read(&job).unwrap();
    let (mut s, _on) = gas_session_on(&d, false, (1, "Nitrogen"), &gas_joints_machine_file());
    call(&mut s, "info", Some(job.to_str().unwrap()), json!({}));
    assert_eq!(programs(&mut s), program, "the same program as before");
    assert_eq!(std::fs::read(&job).unwrap(), saved, "opening the job rewrote it");
    // A change that isn't about joints writes its parts as they were.
    call(&mut s, "set-sheet", None, json!({"margin": 6}));
    let parts = |b: &[u8]| serde_json::from_slice::<Value>(b).unwrap()["parts"].clone();
    assert_eq!(parts(&std::fs::read(&job).unwrap()), parts(&saved));
    // A gas picked: its joints aren't known to be the machine's, so they stay.
    let r = call(&mut s, "set-sheet", None, json!({"gas": "nitrogen"}));
    assert!(r["message"].as_str().unwrap().contains("automatic micro-joints unchanged"), "{r}");
    assert_eq!(outline_joints(&job, 1), (18, vec![2.0]));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn joints_take_the_built_in_values_or_the_machines_own_when_the_gas_has_none_of_its_own() {
    let d = dir("gas_joints_none");
    let (mut s, _on) = gas_session_on(&d, false, (1, "Nitrogen"), &gas_joints_machine_file());
    let job = joints_job(&d, &mut s);
    call(&mut s, "joints", None, json!({"mode": "auto"}));
    assert_eq!(outline_joints(&job, 1), (6, vec![0.5]));
    // What the machine gives for the job's gas now: (gap, spacing at quality 3).
    let machine = |s: &mut Session| {
        let j = &call(s, "machine-tech", None, json!({}))["data"]["joints"];
        (j["gap"].as_f64().unwrap(), call(s, "part-info", None, json!({"part": 1}))["data"]["technology"]["joint_every"].as_f64().unwrap())
    };
    // Air: a section that gives no joint values, so the built-in table's
    // (MTL7), as Automatic gives there: 5 mm, one per 100 mm.
    let r = call(&mut s, "set-sheet", None, json!({"gas": "air"}));
    assert!(r["message"].as_str().unwrap().contains("automatic micro-joints follow the new gas on 1 part"), "{r}");
    assert_eq!(outline_joints(&job, 1), (10, vec![5.0]));
    assert_eq!(machine(&mut s), (5.0, 100.0));
    // Argon: no section, so the machine's own (MTL6): 0.8 mm, one per 120 mm (9, made even).
    let r = call(&mut s, "set-sheet", None, json!({"gas": "argon"}));
    assert!(r["message"].as_str().unwrap().contains("machine table section 0010 mild steel 2.2–3.2 mm, Air (2) → none"), "{r}");
    assert!(r["message"].as_str().unwrap().contains("automatic micro-joints follow the new gas on 1 part"), "{r}");
    assert_eq!(outline_joints(&job, 1), (10, vec![0.8]));
    assert_eq!(machine(&mut s), (0.8, 120.0));
    // Back to nitrogen: its own joints again.
    call(&mut s, "set-sheet", None, json!({"gas": "nitrogen"}));
    assert_eq!(outline_joints(&job, 1), (6, vec![0.5]));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn picking_the_gas_on_the_sheet_tab_moves_the_joints_as_set_sheet_does() {
    // GS15: the Sheet tab's pick and set-sheet gas= change the joints
    // through one engine function.
    let d = dir("gas_joints_pick");
    let (mut s, _on) = gas_session_on(&d, true, (1, "Nitrogen"), &gas_joints_machine_file());
    let job = joints_job(&d, &mut s);
    call(&mut s, "joints", None, json!({"mode": "auto"}));
    let as_saved = jobfile::load(&job).unwrap();
    let r = call(&mut s, "set-sheet", None, json!({"gas": "oxygen"}));
    let by_agent = jobfile::load(&job).unwrap();
    let (mut spec, mut parts) = (as_saved.spec.clone(), as_saved.parts.clone());
    let pick = crate::engine::pick_job_gas(&mut spec, crate::gas::Gas::Oxygen, &mut parts, &as_saved.sheets, &as_saved.formats, &as_saved.manual_cuts, &s.ctx.blm);
    assert!(pick.changed);
    assert_eq!(spec, by_agent.spec);
    assert_eq!(serde_json::to_string(&parts).unwrap(), serde_json::to_string(&by_agent.parts).unwrap());
    assert_ne!(serde_json::to_string(&parts).unwrap(), serde_json::to_string(&as_saved.parts).unwrap(), "the joints didn't follow");
    assert!(r["message"].as_str().unwrap().ends_with(&pick.note), "{r}\n{}", pick.note);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agent_finds_materials_grouped_by_kind_and_sees_which_are_in_stock() {
    // MA23: `material mode=list find=…` offers what the window's Material ▾
    // offers for the same typed text, grouped by kind; `info` gives the
    // counts it shows beside each material in stock at the job's thickness.
    let d = dir("material_find");
    let jp = d.join("DEMO-002.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(stock_ctx(&d));
    add_demo_316(&mut s);
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 5052 Aluminium", "standard": "aluminium", "other_names": "DEMO-AlMg2.5"}));
    let l = call(&mut s, "material", None, json!({"mode": "list", "find": " 316 "}));
    assert_eq!(
        l["data"]["groups"],
        json!([{"kind": "Stainless steel", "materials": [
            {"material": 3, "name": "DEMO 316 Stainless", "matched": null},
            {"material": 1, "name": "Stainless steel", "matched": "316"},
        ]}]),
        "{l}"
    );
    assert_eq!(l["message"], "2 materials match '316': Stainless steel: DEMO 316 Stainless, Stainless steel (316).", "{l}");
    let l = call(&mut s, "material", None, json!({"mode": "list", "find": "almg2.5"}));
    assert_eq!(l["data"]["groups"], json!([{"kind": "Aluminium", "materials": [{"material": 4, "name": "DEMO 5052 Aluminium", "matched": "DEMO-AlMg2.5"}]}]), "{l}");
    let l = call(&mut s, "material", None, json!({"mode": "list", "find": "DEMO-NOTHING"}));
    assert_eq!((l["data"]["groups"].clone(), l["message"].as_str()), (json!([]), Some("No material matches 'DEMO-NOTHING': try fewer letters, or another name.")), "{l}");
    // Without find: every material, grouped, besides the full list.
    let l = call(&mut s, "material", None, json!({"mode": "list"}));
    let kinds: Vec<&str> = l["data"]["groups"].as_array().unwrap().iter().map(|g| g["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, vec!["Carbon steel", "Stainless steel", "Aluminium"], "{l}");
    assert_eq!(l["data"]["materials"].as_array().unwrap().len(), 5);
    // Deleted (MA20), DEMO 5052 is offered no more; "5052" still finds
    // Aluminium by its other name.
    delete_material(&mut s, "DEMO 5052 Aluminium").unwrap();
    let l = call(&mut s, "material", None, json!({"mode": "list", "find": "5052"}));
    assert_eq!(l["data"]["groups"], json!([{"kind": "Aluminium", "materials": [{"material": 2, "name": "Aluminium", "matched": "5052"}]}]), "{l}");

    // Stock at the job's 3 mm: two DEMO 316, one stainless; a 5 mm mild
    // steel sheet and a locked aluminium sheet don't count.
    call(&mut s, "new", Some(jp), json!({"w": 2000, "h": 1000, "thickness": 3, "material": "DEMO-316"}));
    let on = |s: &mut Session| call(s, "info", None, json!({}))["data"]["nest_on"]["materials_in_stock"].clone();
    assert_eq!(on(&mut s), json!([]), "nothing in stock yet");
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "DEMO-316-A", "material": "DEMO 316 Stainless", "w": 2000, "h": 1000, "thickness": 3, "qty": 2}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "DEMO-SS-A", "material": "stainless", "w": 3000, "h": 1500, "thickness": 3, "qty": 1}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "DEMO-MS-5", "material": "mild steel", "w": 3000, "h": 1500, "thickness": 5, "qty": 4}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "DEMO-AL-L", "material": "aluminium", "w": 3000, "h": 1500, "thickness": 3, "qty": 4}));
    call(&mut s, "stock", None, json!({"mode": "block", "ref": "DEMO-AL-L"}));
    assert_eq!(
        on(&mut s),
        json!([{"material": 1, "name": "Stainless steel", "qty": 1}, {"material": 3, "name": "DEMO 316 Stainless", "qty": 2}]),
    );
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Renaming and deleting materials (spec #142, ticket #146: MA19, MA20).
// ---------------------------------------------------------------------------

/// A job in `material` saved into the Library under `name`, from a job file
/// in `d` that the session then closes (only the Library record is left).
fn library_job_in(s: &mut Session, d: &Path, name: &str, material: &str) {
    let jp = d.join(format!("{name}.snjob"));
    call(s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": material, "thickness": 3}));
    call(s, "library", None, json!({"mode": "save-job"}));
    std::fs::remove_file(&jp).unwrap();
}

fn delete_material(s: &mut Session, which: &str) -> Result<Value, String> {
    s.call("material", None, &json!({"mode": "delete", "material": which})).map(|r| r.json)
}

fn material_names(s: &mut Session) -> Vec<String> {
    call(s, "material", None, json!({"mode": "list"}))["data"]["materials"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).collect()
}

#[test]
fn a_renamed_material_shows_its_new_name_and_no_file_changes_until_saved() {
    // MA19: files point at the material's number, so renaming DEMO 316
    // rewrites nothing; a job and a stock sheet reopened show the new name.
    let d = dir("material_rename");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    add_demo_316(&mut s);
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "DEMO-316-A", "material": "DEMO 316 Stainless", "w": 2000, "h": 1000, "thickness": 3}));
    let jp = d.join("DEMO-R1.snjob");
    let jp = jp.to_str().unwrap();
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "material": "DEMO-316", "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 2}));
    call(&mut s, "library", None, json!({"mode": "save-job"}));
    let stock_file = crate::stock::Stock::file(&lib);
    let record = crate::library::Library::at(&lib, &Who::new("demo", "DEMO-PC"), &Clock::pc()).path(crate::library::Kind::Job, 1);
    let files = [PathBuf::from(jp), stock_file.clone(), record.clone()];
    let bytes = |fs: &[PathBuf]| fs.iter().map(|f| std::fs::read(f).unwrap()).collect::<Vec<_>>();
    let before = bytes(&files);

    // A rename onto another material's name or other name is refused (invariant 6).
    let e = err(&mut s, "material", json!({"mode": "edit", "material": "DEMO 316 Stainless", "name": "stainless STEEL"}));
    assert!(e.contains("material 1 (Stainless steel)"), "{e}");
    let e = err(&mut s, "material", json!({"mode": "edit", "material": "DEMO 316 Stainless", "name": "AISI304"}));
    assert!(e.contains("another name of Stainless steel"), "{e}");
    // Only the capitals: allowed (MA9).
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 316 Stainless", "name": "DEMO 316 STAINLESS"}));
    let r = call(&mut s, "material", None, json!({"mode": "edit", "material": "demo-316", "name": "DEMO 316L Stainless"}));
    assert_eq!((r["data"]["material"].as_u64(), r["data"]["name"].as_str()), (Some(3), Some("DEMO 316L Stainless")), "{r}");
    assert!(r["message"].as_str().unwrap().contains("renamed"), "{r}");
    assert_eq!(bytes(&files), before, "renaming rewrote nothing");

    // Reopened by another session (another PC): the new name everywhere.
    let mut s = Session::new(stock_ctx_again(&lib));
    let info = call(&mut s, "info", Some(jp), json!({}));
    assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some("DEMO 316L Stainless"), Some(3)), "{info}");
    let l = call(&mut s, "stock", None, json!({"mode": "list", "material": "DEMO 316L Stainless", "thickness": 3}));
    assert_eq!((l["data"]["sheets"][0]["ref"].as_str(), l["data"]["sheets"][0]["material"].as_str()), (Some("DEMO-316-A"), Some("DEMO 316L Stainless")), "{l}");
    let lj = call(&mut s, "library", None, json!({"mode": "list"}));
    assert!(lj["data"].as_array().unwrap().iter().any(|e| e["kind"] == "job" && e["material"] == "DEMO 316L Stainless"), "{lj}");
    let parts = info["data"]["parts"].clone();
    assert_eq!(bytes(&files), before, "opening and listing rewrote nothing");

    // Saved again: the new name goes in beside the same number; nothing else moved.
    call(&mut s, "set-sheet", None, json!({"gap": 6}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert_eq!((j.spec.material, j.material_name.as_str(), j.parts.len()), (3, "DEMO 316L Stainless", 1));
    assert_eq!(call(&mut s, "info", None, json!({}))["data"]["parts"], parts);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_material_a_job_and_a_stock_sheet_use_cant_be_deleted_and_the_refusal_names_both() {
    // MA20, invariant 4.
    let d = dir("material_delete_used");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    add_demo_316(&mut s);
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "DEMO-316-A", "material": "DEMO 316 Stainless", "w": 2000, "h": 1000, "thickness": 3}));
    library_job_in(&mut s, &d, "DEMO-J1", "DEMO-316");
    let list_file = crate::materials::Home::Library(lib.clone()).file();
    let before = std::fs::read(&list_file).unwrap();
    let e = delete_material(&mut s, "DEMO 316 Stainless").unwrap_err();
    assert!(e.contains("DEMO 316 Stainless can't be deleted"), "{e}");
    assert!(e.contains("1 job (DEMO-J1)") && e.contains("1 stock item (DEMO-316-A)"), "{e}");
    assert!(!e.contains("library part"), "nothing it doesn't use: {e}");
    assert_eq!(std::fs::read(&list_file).unwrap(), before, "nothing changed");
    assert!(material_names(&mut s).contains(&"DEMO 316 Stainless".to_string()));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_first_three_materials_are_never_deleted() {
    // MA20: 0 mild steel, 1 stainless steel and 2 aluminium are what files
    // saved before the list mean (invariant 1), by name or by number.
    let d = dir("material_delete_old_three");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    for which in ["Mild steel", "1", "aluminum", "0"] {
        let e = delete_material(&mut s, which).unwrap_err();
        assert!(e.contains("can't be deleted") && e.contains("first three materials") && e.contains("rename"), "{which}: {e}");
    }
    // Renamed, it is still kept.
    call(&mut s, "material", None, json!({"mode": "edit", "material": "0", "name": "DEMO Mild"}));
    assert!(delete_material(&mut s, "DEMO Mild").unwrap_err().contains("first three materials"));
    assert_eq!(material_names(&mut s), ["DEMO Mild", "Stainless steel", "Aluminium"]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_material_nothing_uses_is_deleted_by_name_or_number_and_its_number_never_comes_back() {
    let d = dir("material_delete_unused");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    add_demo_316(&mut s);
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 2205", "standard": "stainless"}));
    let e = delete_material(&mut s, "DEMO 9999").unwrap_err();
    assert!(e.contains("'DEMO 9999' isn't in the list"), "{e}");
    let r = delete_material(&mut s, "demo 2205").unwrap();
    assert!(r["message"].as_str().unwrap().contains("Deleted material DEMO 2205 (4)"), "{r}");
    let r = delete_material(&mut s, "3").unwrap();
    assert!(r["message"].as_str().unwrap().contains("DEMO 316 Stainless (3)"), "{r}");
    assert_eq!(material_names(&mut s), ["Mild steel", "Stainless steel", "Aluminium"]);
    let e = delete_material(&mut s, "3").unwrap_err();
    assert!(e.contains("There's no material 3"), "{e}");
    // MA16: a number is never given twice.
    let a = call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 316 Stainless", "standard": "stainless"}));
    assert_eq!(a["data"]["material"].as_u64(), Some(5), "{a}");
    // Its name is free again, and so is a deleted material's other name.
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 316 Stainless", "other_names": "DEMO-316"}));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_material_used_only_by_a_remnant_a_library_part_or_a_library_job_is_kept() {
    // MA20: each of them alone stops the delete.
    let d = dir("material_delete_each_user");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    // A remnant left from a sheet that is gone from stock.
    add_demo_316(&mut s);
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "DEMO-316-B", "material": "DEMO 316 Stainless", "w": 2000, "h": 1000, "thickness": 4}));
    let jp = d.join("DEMO-REM.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "material": "DEMO-316", "thickness": 4}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 3}));
    call(&mut s, "nest", None, json!({}));
    call(&mut s, "remnant", None, json!({"mode": "auto", "sheet": 1}));
    call(&mut s, "stock-book", None, json!({"mode": "book"}));
    call(&mut s, "stock", None, json!({"mode": "delete", "ref": "DEMO-316-B"}));
    std::fs::remove_file(&jp).unwrap();
    let mut s = Session::new(stock_ctx_again(&lib));
    let rem = call(&mut s, "stock", None, json!({"mode": "list", "material": "DEMO-316", "show_zero": true}));
    let rem = rem["data"]["sheets"].as_array().unwrap();
    assert!(rem.len() == 1 && rem[0]["kind"] != "sheet", "only the remnant: {rem:?}");
    let e = delete_material(&mut s, "DEMO-316").unwrap_err();
    assert!(e.contains(&format!("1 stock item ({})", rem[0]["ref"].as_str().unwrap())) && !e.contains("job"), "{e}");

    // A library part whose job was never saved into the Library.
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 2205", "standard": "stainless"}));
    let jp = d.join("DEMO-PART.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "DEMO 2205", "thickness": 2}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 50, "qty": 1, "name": "DEMO-BRACKET"}));
    call(&mut s, "library", None, json!({"mode": "save-part", "parts": "1"}));
    std::fs::remove_file(&jp).unwrap();
    let mut s = Session::new(stock_ctx_again(&lib));
    let e = delete_material(&mut s, "DEMO 2205").unwrap_err();
    assert!(e.contains("1 library part (DEMO-BRACKET)") && !e.contains("stock item") && !e.contains("job"), "{e}");

    // A job in the Library's jobs only.
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 904", "standard": "stainless"}));
    library_job_in(&mut s, &d, "DEMO-J2", "DEMO 904");
    let mut s = Session::new(stock_ctx_again(&lib));
    let e = delete_material(&mut s, "DEMO 904").unwrap_err();
    assert!(e.contains("1 job (DEMO-J2)") && !e.contains("stock item") && !e.contains("library part"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_job_open_in_the_session_keeps_its_material_and_a_job_file_elsewhere_shows_a_question_mark() {
    // JOB-88 (estimated): the job open here counts as a use, saved into the
    // Library or not. A job file outside the Library that nothing has open
    // can't be seen: once its material is gone it keeps its number and
    // name, and shows `?` (JOB-86).
    let d = dir("material_delete_open_job");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 2205", "standard": "stainless"}));
    let jp = d.join("DEMO-OPEN.snjob");
    let jp = jp.to_str().unwrap();
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "material": "DEMO 2205", "thickness": 3}));
    let e = delete_material(&mut s, "DEMO 2205").unwrap_err();
    assert!(e.contains("the job open here (DEMO-OPEN)"), "{e}");
    let before = std::fs::read(jp).unwrap();
    let mut s = Session::new(stock_ctx_again(&lib));
    delete_material(&mut s, "DEMO 2205").unwrap();
    let info = call(&mut s, "info", Some(jp), json!({}));
    assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some("?"), Some(3)), "{info}");
    assert_eq!(std::fs::read(jp).unwrap(), before, "the file is left as it was");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_material_with_many_users_names_the_first_few_and_counts_the_rest() {
    let d = dir("material_delete_many");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    add_demo_316(&mut s);
    for k in 1..=5 {
        call(&mut s, "stock", None, json!({"mode": "create", "ref": format!("DEMO-S{k}"), "material": "DEMO-316", "w": 2000, "h": 1000, "thickness": k}));
    }
    for k in 1..=4 {
        library_job_in(&mut s, &d, &format!("DEMO-J{k}"), "DEMO-316");
    }
    let e = delete_material(&mut s, "DEMO-316").unwrap_err();
    assert!(e.contains("4 jobs (DEMO-J1, DEMO-J2, DEMO-J3 and 1 more)"), "{e}");
    assert!(e.contains("5 stock items (DEMO-S1, DEMO-S2, DEMO-S3 and 2 more)"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn deleting_a_material_is_refused_while_the_library_cant_be_reached() {
    // Invariant 5: nothing changed, nothing made in its place.
    let d = dir("material_delete_unreachable");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 2205", "standard": "stainless"}));
    let away = d.join("library-away");
    std::fs::rename(&lib, &away).unwrap();
    let e = delete_material(&mut s, "DEMO 2205").unwrap_err();
    assert!(e.contains("can't be reached") && e.contains("The material list wasn't changed"), "{e}");
    assert!(!lib.exists(), "nothing made in its place");
    std::fs::rename(&away, &lib).unwrap();
    assert_eq!(material_names(&mut s).len(), 4, "still there");
    delete_material(&mut s, "DEMO 2205").unwrap();
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_undo_copy_beside_a_library_job_is_never_read_as_the_job() {
    // #146 review S1: the record scan reads only `<number>.snjob`. An agent
    // changed a Library job's material from mild steel to DEMO 316 on the
    // record file itself, leaving its undo copy (`1.snjob~`, mild steel)
    // beside it; a stray copy with no record (`2.snjob~`) is no job either.
    let d = dir("material_delete_undo_copy");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    add_demo_316(&mut s);
    let jp = d.join("DEMO-B.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "mild steel", "thickness": 3}));
    call(&mut s, "library", None, json!({"mode": "save-job"}));
    let l = crate::library::Library::at(&lib, &Who::new("demo", "DEMO-PC"), &Clock::pc());
    let record = l.path(crate::library::Kind::Job, 1);
    call(&mut s, "set-sheet", Some(record.to_str().unwrap()), json!({"material": "DEMO-316"}));
    let undo = backup_path(&record);
    assert_eq!(jobfile::load(&undo).unwrap().spec.material, 0, "the undo copy is the mild steel job");
    std::fs::copy(&undo, backup_path(&l.path(crate::library::Kind::Job, 2))).unwrap();
    let jobs: Vec<(u64, usize)> = l.rescan().iter().filter(|e| e.kind == crate::library::Kind::Job).map(|e| (e.id, e.material)).collect();
    assert_eq!(jobs, [(1, 3)], "only the record, as it is now");
    let mut s = Session::new(stock_ctx_again(&lib));
    let e = delete_material(&mut s, "DEMO-316").unwrap_err();
    assert!(e.contains("1 job (DEMO-B)"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_stock_sheet_whose_material_is_deleted_before_it_is_stored_is_refused() {
    // #146 review S2: this session picks DEMO 2205 for a new stock sheet;
    // before it takes the Library's write lock, another session deletes
    // DEMO 2205 (nothing used it yet). The sheet is refused under the lock.
    let d = dir("material_delete_race_stock");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 2205", "standard": "stainless"}));
    let other = lib.clone();
    let mut once = true;
    crate::shared::hooks::set(move |step| {
        if step == "stock material picked" && std::mem::take(&mut once) {
            let lib = other.clone();
            std::thread::spawn(move || delete_material(&mut Session::new(stock_ctx_again(&lib)), "DEMO 2205").unwrap()).join().unwrap();
        }
    });
    let r = s.call("stock", None, &json!({"mode": "create", "ref": "DEMO-2205-A", "material": "DEMO 2205", "w": 2000, "h": 1000, "thickness": 3}));
    crate::shared::hooks::clear();
    let e = r.map(|r| r.json).unwrap_err();
    assert!(e.contains("DEMO 2205 (material 3) was deleted from the material list") && e.contains("Nothing was saved"), "{e}");
    assert!(crate::stock::Stock::load(&lib).unwrap().items.iter().all(|i| i.material != 3), "no sheet in the deleted material");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_job_or_library_part_in_a_material_deleted_elsewhere_isnt_saved_into_the_library() {
    // #146 review S2: a job open in one session (a file outside the
    // Library) can't be seen by another, which deletes its material
    // (JOB-88). Saving the job or one of its parts into the Library is then
    // refused under the lock, so no Library record is in a deleted material.
    let d = dir("material_delete_race_library");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 2205", "standard": "stainless"}));
    let jp = d.join("DEMO-LATE.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "DEMO 2205", "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 50, "qty": 1, "name": "DEMO-LATE-P"}));
    delete_material(&mut Session::new(stock_ctx_again(&lib)), "DEMO 2205").unwrap();
    for args in [json!({"mode": "save-job"}), json!({"mode": "save-part", "parts": "1"})] {
        let e = s.call("library", Some(jp.to_str().unwrap()), &args).map(|r| r.json).unwrap_err();
        assert!(e.contains("was deleted from the material list") && e.contains("Nothing was saved"), "{args}: {e}");
    }
    assert!(crate::library::Library::at(&lib, &Who::new("demo", "DEMO-PC"), &Clock::pc()).rescan().is_empty(), "nothing saved");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_open_jobs_file_is_read_again_before_a_material_is_deleted() {
    // #146 review S3: the window changed the open job's material to DEMO
    // 2205 in its file after this session read it.
    let d = dir("material_delete_open_job_changed");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 2205", "standard": "stainless"}));
    let jp = d.join("DEMO-WIN.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "mild steel", "thickness": 3}));
    let mut j = jobfile::load(&jp).unwrap();
    j.spec.material = 3;
    jobfile::save(&jp, &j).unwrap();
    let e = delete_material(&mut s, "DEMO 2205").unwrap_err();
    assert!(e.contains("the job open here (DEMO-WIN)"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}


// ---------------------------------------------------------------------------
// Settings → Materials, the material list (spec #142, ticket #147: MA21, MA22).
// The page keeps a draft (`Draft`) and Save materials stores every change of
// it together (`crate::materials::apply`), as the `material` operation does
// one change at a time.
// ---------------------------------------------------------------------------

use crate::engine::materialedit::{Draft, Field};

/// The page's Save materials, as the window does it.
fn save_page(s: &Session, draft: &Draft) -> Result<(), String> {
    let changes = draft.changes()?;
    let ctx = &s.ctx;
    let lib = ctx.library_at();
    let (_, l) = crate::materials::apply(&ctx.material_home(), &ctx.pc_dir, &ctx.cfg, || lib.saved(), &lib, &changes, &[])?;
    material::install(l);
    Ok(())
}

/// The page as it opens: the list as stored now.
fn page(s: &Session) -> Draft {
    s.ctx.reload_materials();
    Draft::of(&material::current())
}

fn row_of(d: &Draft, name: &str) -> usize {
    d.rows.iter().position(|r| r.m.name == name).unwrap_or_else(|| panic!("no row {name}"))
}

/// One material as `material mode=list` shows it.
fn listed(s: &mut Session, name: &str) -> Value {
    let l = call(s, "material", None, json!({"mode": "list"}));
    l["data"]["materials"].as_array().unwrap().iter().find(|m| m["name"] == name).cloned().unwrap_or_else(|| panic!("{name} isn't listed: {l}"))
}

fn page_session(name: &str) -> (crate::testdir::TestDir, PathBuf, Session) {
    let d = dir(name);
    let lib = stock_ctx(&d).library_dir;
    let s = Session::new(stock_ctx_again(&lib));
    (d, lib, s)
}

#[test]
fn adding_from_the_catalogue_takes_the_standards_name_and_follows_its_values() {
    // MA21: any of the catalogue's 34 standards, by number or name; named
    // as the standard unless a name is given; every value its standard's.
    let (d, _lib, mut s) = page_session("material_from_catalogue");
    let r = call(&mut s, "material", None, json!({"mode": "add", "standard": "0110"}));
    let m = &r["data"];
    assert_eq!((m["material"].as_u64(), m["name"].as_str(), m["standard"].as_str(), m["standard_kind"].as_str()), (Some(3), Some("X3CrNiMo 17-13-3"), Some("0110 X3CrNiMo 17-13-3"), Some("Stainless steel")), "{r}");
    assert_eq!((m["kind"].as_str(), m["density"].as_f64(), m["machine_key"].as_str()), (Some("stainless steel"), Some(8.0), Some("##MATEXP0110##")), "{r}");
    assert_eq!(m["from_standard"], json!(["density", "program_name", "program_code", "machine_ref"]), "nothing of its own yet: {r}");
    // By name, with the shop's own name; a waterjet standard has no kind.
    let r = call(&mut s, "material", None, json!({"mode": "add", "standard": "copper", "name": "DEMO Cu-ETP"}));
    let m = &r["data"];
    assert_eq!((m["name"].as_str(), m["standard"].as_str(), m["density"].as_f64(), m["standard_kind"].as_str()), (Some("DEMO Cu-ETP"), Some("0510 Copper"), Some(8.9), Some("Copper and brass")), "{r}");
    // The list offers the whole catalogue to add from.
    let l = call(&mut s, "material", None, json!({"mode": "list"}));
    assert_eq!(l["data"]["standards"].as_array().unwrap().len(), 34);
    assert_eq!((l["data"]["standards"][9]["standard"].as_str(), l["data"]["standards"][9]["kind"].as_str()), (Some("0110 X3CrNiMo 17-13-3"), Some("Stainless steel")));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_standard_whose_name_is_taken_is_refused_naming_the_material_that_has_it() {
    // MA16 + MA21: adding from a standard whose name another material has,
    // as its name or one of its other names, is refused; given a name of
    // its own it is added.
    let (d, lib, mut s) = page_session("material_standard_taken");
    call(&mut s, "material", None, json!({"mode": "add", "standard": "0110"}));
    let file = crate::materials::Home::Library(lib.clone()).file();
    let before = std::fs::read(&file).unwrap();
    let e = err(&mut s, "material", json!({"mode": "add", "standard": "0110"}));
    assert!(e.contains("the name of material 3 (X3CrNiMo 17-13-3)"), "{e}");
    // AlMg3 is one of aluminium's other names (a new install's).
    let e = err(&mut s, "material", json!({"mode": "add", "standard": "AlMg3"}));
    assert!(e.contains("another name of Aluminium (material 2)"), "{e}");
    // The same from the page: nothing is stored.
    let mut p = page(&s);
    p.add_from_standard(210).unwrap();
    let e = save_page(&s, &p).unwrap_err();
    assert!(e.contains("another name of Aluminium (material 2)"), "{e}");
    assert_eq!(std::fs::read(&file).unwrap(), before, "nothing refused was stored");
    let r = call(&mut s, "material", None, json!({"mode": "add", "standard": "AlMg3", "name": "DEMO 5754"}));
    assert_eq!((r["data"]["name"].as_str(), r["data"]["standard"].as_str()), (Some("DEMO 5754"), Some("0210 AlMg3")), "{r}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_blank_material_needs_a_name_of_its_own_and_starts_on_the_first_standard() {
    // MA22: no standard given, a blank material; it needs a name, which no
    // other material may have.
    let (d, _lib, mut s) = page_session("material_blank");
    let e = err(&mut s, "material", json!({"mode": "add"}));
    assert!(e.contains("needs the new material's name"), "{e}");
    let e = err(&mut s, "material", json!({"mode": "add", "name": "  MILD   steel "}));
    assert!(e.contains("the name of material 0 (Mild steel)"), "{e}");
    let r = call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO Blank"}));
    assert_eq!((r["data"]["standard"].as_str(), r["data"]["density"].as_f64()), (Some("0010 RST 37-2"), Some(7.85)), "{r}");
    assert_eq!(r["data"]["from_standard"].as_array().unwrap().len(), 4, "{r}");
    // The page's Add blank: saved without a name, refused; with a taken one, refused.
    let mut p = page(&s);
    let k = p.add_blank();
    assert_eq!(save_page(&s, &p).unwrap_err(), "A material needs a name.");
    p.rows[k].m.name = "demo blank".into();
    assert!(save_page(&s, &p).unwrap_err().contains("the name of material 3 (DEMO Blank)"));
    p.rows[k].m.name = "DEMO Blank 2".into();
    save_page(&s, &p).unwrap();
    assert_eq!(material_names(&mut s), ["Mild steel", "Stainless steel", "Aluminium", "DEMO Blank", "DEMO Blank 2"]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_blank_field_shows_the_standards_value_a_typed_one_overrides_it_and_clearing_goes_back() {
    // MA16, MA21: on the page, a value left blank is its standard's (shown
    // greyed in the field); one typed is the material's own; cleared, it is
    // the standard's again.
    let (d, _lib, mut s) = page_session("material_page_values");
    let mut p = page(&s);
    let k = p.add_from_standard(110).unwrap();
    p.rows[k].m.name = "DEMO 316L".into();
    p.rows[k].other_names = "DEMO-AISI 316L, DEMO 1.4404".into();
    assert_eq!(p.rows[k].text(Field::Density), "", "blank");
    assert_eq!(FIELDS_SHOWN.map(|f| p.rows[k].standard_value(f)), ["8", "X3CrNiMo 17-13-3", "0110", "0110"], "greyed: the standard's (MA25)");
    save_page(&s, &p).unwrap();
    let m = listed(&mut s, "DEMO 316L");
    assert_eq!((m["density"].as_f64(), m["machine_key"].as_str()), (Some(8.0), Some("##MATEXP0110##")), "{m}");

    // Typed: its own.
    let mut p = page(&s);
    let k = row_of(&p, "DEMO 316L");
    p.rows[k].set(Field::Density, "7,95");
    p.rows[k].set(Field::MachineRef, "DEMO-KEY");
    p.rows[k].set(Field::ProgramCode, "DEMO-0111");
    assert!(p.changed());
    save_page(&s, &p).unwrap();
    let m = listed(&mut s, "DEMO 316L");
    assert_eq!((m["density"].as_f64(), m["machine_key"].as_str(), m["program_code"].as_str()), (Some(7.95), Some("DEMO-KEY"), Some("DEMO-0111")), "{m}");
    assert_eq!(m["from_standard"], json!(["program_name"]), "{m}");

    // Cleared: the standard's again.
    let mut p = page(&s);
    let k = row_of(&p, "DEMO 316L");
    assert_eq!(p.rows[k].text(Field::Density), "7.95", "its own, shown as typed");
    p.rows[k].set(Field::Density, "");
    p.rows[k].set(Field::MachineRef, "");
    save_page(&s, &p).unwrap();
    let m = listed(&mut s, "DEMO 316L");
    assert_eq!((m["density"].as_f64(), m["machine_key"].as_str(), m["program_code"].as_str()), (Some(8.0), Some("##MATEXP0110##"), Some("DEMO-0111")), "{m}");
    // A density that isn't one is refused, naming the material.
    let mut p = page(&s);
    let k = row_of(&p, "DEMO 316L");
    p.rows[k].set(Field::Density, "heavy");
    let e = save_page(&s, &p).unwrap_err();
    assert!(e.starts_with("DEMO 316L: density heavy"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

const FIELDS_SHOWN: [Field; 4] = [Field::Density, Field::ProgramName, Field::ProgramCode, Field::MachineRef];

#[test]
fn save_materials_stores_every_change_of_the_page_together_or_none() {
    // MA21: a rename, a new material from a standard, a blank one and a
    // deletion are stored together; a page with one name taken stores none.
    let (d, lib, mut s) = page_session("material_page_save");
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO Old", "standard": "stainless"}));
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO Gone", "standard": "stainless"}));
    let mut p = page(&s);
    let k = row_of(&p, "DEMO Old");
    p.rows[k].m.name = "DEMO Renamed".into();
    let k = p.add_from_standard(300).unwrap();
    p.rows[k].m.name = "DEMO G90".into();
    let k = p.add_blank();
    p.rows[k].m.name = "DEMO Old".into(); // the name the rename frees
    let k = row_of(&p, "DEMO Gone");
    let lib_ = s.ctx.library_at();
    p.delete(k, |id| crate::engine::materialedit::check_delete(&material::current(), id, |id| crate::materials::uses(&lib_, id, &[]))).unwrap();
    assert!(p.rows[k].delete, "marked, not gone until saved");
    assert_eq!(material_names(&mut s).len(), 5, "nothing stored before Save");
    save_page(&s, &p).unwrap();
    assert_eq!(material_names(&mut s), ["Mild steel", "Stainless steel", "Aluminium", "DEMO Renamed", "DEMO G90", "DEMO Old"]);
    assert_eq!(listed(&mut s, "DEMO Old")["material"].as_u64(), Some(6), "a new number: 4 was deleted and is never given again");

    // Two materials swap names in one save.
    let mut p = page(&s);
    let (a, b) = (row_of(&p, "DEMO Renamed"), row_of(&p, "DEMO Old"));
    p.rows[a].m.name = "DEMO Old".into();
    p.rows[b].m.name = "DEMO Renamed".into();
    save_page(&s, &p).unwrap();
    assert_eq!((listed(&mut s, "DEMO Old")["material"].as_u64(), listed(&mut s, "DEMO Renamed")["material"].as_u64()), (Some(3), Some(6)));

    // One name taken: nothing of the page is stored.
    let file = crate::materials::Home::Library(lib.clone()).file();
    let before = std::fs::read(&file).unwrap();
    let mut p = page(&s);
    let k = row_of(&p, "DEMO G90");
    p.rows[k].m.name = "DEMO Z275".into();
    let k = p.add_from_standard(10).unwrap();
    p.rows[k].other_names = "DEMO-S1, aisi304".into();
    let e = save_page(&s, &p).unwrap_err();
    assert!(e.contains("'aisi304' is already another name of Stainless steel (material 1)"), "{e}");
    assert_eq!(std::fs::read(&file).unwrap(), before, "nothing stored");
    assert!(material_names(&mut s).contains(&"DEMO G90".to_string()));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn deleting_on_the_page_is_refused_for_the_first_three_and_for_what_is_used() {
    // MA20 on the page: the refusal is shown and nothing is marked; a new
    // material not saved yet just goes.
    let (d, _lib, mut s) = page_session("material_page_delete");
    add_demo_316(&mut s);
    library_job_in(&mut s, &d, "DEMO-J1", "DEMO-316");
    let mut p = page(&s);
    let lib = s.ctx.library_at();
    let check = |id| crate::engine::materialedit::check_delete(&material::current(), id, |id| crate::materials::uses(&lib, id, &[]));
    let k = row_of(&p, "Mild steel");
    let e = p.delete(k, check).unwrap_err();
    assert!(e.contains("Mild steel can't be deleted: it is one of the first three materials"), "{e}");
    let k = row_of(&p, "DEMO 316 Stainless");
    let e = p.delete(k, check).unwrap_err();
    assert!(e.contains("DEMO 316 Stainless can't be deleted: it is used by 1 job (DEMO-J1)"), "{e}");
    assert!(!p.changed(), "nothing marked");
    let k = p.add_blank();
    p.delete(k, check).unwrap();
    assert_eq!(p.rows.len(), 4, "the new row went");
    assert!(!p.changed());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn undo_changes_after_several_edits_gives_back_the_list_as_stored() {
    let (d, lib, mut s) = page_session("material_page_undo");
    add_demo_316(&mut s);
    let file = crate::materials::Home::Library(lib.clone()).file();
    let before = std::fs::read(&file).unwrap();
    let fresh = page(&s);
    let mut p = fresh.clone();
    let k = row_of(&p, "Stainless steel");
    p.rows[k].m.name = "DEMO Inox".into();
    p.rows[k].set(Field::ProgramName, "DEMO");
    p.rows[k].other_names.clear();
    p.add_from_standard(510).unwrap();
    p.add_blank();
    let k = row_of(&p, "DEMO 316 Stainless");
    p.delete(k, |_| Ok(())).unwrap();
    assert!(p.changed());
    assert_eq!(p.changes().unwrap().len(), 4);
    // Undo changes: the page reads the list again.
    let p = page(&s);
    assert_eq!(p, fresh);
    assert!(!p.changed());
    assert_eq!(std::fs::read(&file).unwrap(), before, "nothing stored");
    assert_eq!(material_names(&mut s), ["Mild steel", "Stainless steel", "Aluminium", "DEMO 316 Stainless"]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_page_says_why_it_cant_edit_while_the_library_cant_be_reached() {
    // MA14 + invariant 5: the page shows why; a save is refused and stores
    // nothing; once the Library is back it saves.
    let (d, lib, mut s) = page_session("material_page_unreachable");
    add_demo_316(&mut s);
    let home = s.ctx.material_home();
    assert_eq!(crate::materials::can_change(&home), Ok(()));
    let mut p = page(&s);
    let k = row_of(&p, "DEMO 316 Stainless");
    p.rows[k].m.name = "DEMO 316L".into();
    let away = d.join("library-away");
    std::fs::rename(&lib, &away).unwrap();
    let why = crate::materials::can_change(&home).unwrap_err();
    assert!(why.contains("can't be reached") && why.contains("The material list can't be changed until it can be reached"), "{why}");
    let e = save_page(&s, &p).unwrap_err();
    assert!(e.contains("The material list wasn't changed: try again once it can be reached."), "{e}");
    assert!(!lib.exists(), "nothing made in its place");
    std::fs::rename(&away, &lib).unwrap();
    save_page(&s, &p).unwrap();
    assert!(material_names(&mut s).contains(&"DEMO 316L".to_string()));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn try_a_name_finds_any_material_of_the_list_by_an_other_name() {
    // The page's Try a name looks over the whole list (MA6, MA16).
    let (d, _lib, s) = page_session("material_try_name");
    let mut p = page(&s);
    let k = p.add_from_standard(110).unwrap();
    p.rows[k].m.name = "DEMO 316L".into();
    p.rows[k].other_names = "DEMO-AISI 316L".into();
    save_page(&s, &p).unwrap();
    let id = s.ctx.cfg.material_for("  demo-aisi   316l ");
    assert_eq!(id.map(|i| material::name_or(i, "?")).as_deref(), Some("DEMO 316L"));
    assert_eq!(s.ctx.cfg.material_for("aisi304"), Some(1));
    assert_eq!(s.ctx.cfg.material_for("DEMO-NOTHING"), None);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn two_pcs_changing_different_values_of_one_material_both_count() {
    // Invariant 5: a save takes only what its page changed, so another PC's
    // change to another value meanwhile stays.
    let (d, lib, mut s) = page_session("material_page_two_pcs");
    add_demo_316(&mut s);
    let other = Session::new(stock_ctx_again(&lib));
    let mut a = page(&s);
    let mut b = page(&other);
    let k = row_of(&a, "DEMO 316 Stainless");
    a.rows[k].set(Field::Density, "7.98");
    b.rows[k].other_names = "DEMO-316, DEMO-1.4401, DEMO-316S".into();
    save_page(&s, &a).unwrap();
    save_page(&other, &b).unwrap();
    let m = listed(&mut s, "DEMO 316 Stainless");
    assert_eq!((m["density"].as_f64(), m["other_names"].clone()), (Some(7.98), json!(["DEMO-316", "DEMO-1.4401", "DEMO-316S"])), "{m}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_pages_kind_is_the_group_the_material_picker_puts_a_material_in() {
    // MA21 + MA23: Settings → Materials and every Material ▾ name a
    // material's kind the same way, from one engine function.
    let (d, _lib, mut s) = page_session("material_page_kinds");
    for (name, std) in [("DEMO 5754", "0210"), ("DEMO G90", "0300"), ("DEMO CuZn37", "0590"), ("DEMO Ti", "0400"), ("DEMO S355", "0040")] {
        call(&mut s, "material", None, json!({"mode": "add", "name": name, "standard": std}));
    }
    let l = material::current();
    for g in material::choose(&l, "") {
        for c in g.choices {
            let m = l.get(c.id).unwrap();
            assert_eq!(crate::engine::catalogue::kind_name(m.standard), g.group.label(), "{}", m.name);
        }
    }
    let kind = |n: &str| crate::engine::catalogue::kind_name(l.materials.iter().find(|m| m.name == n).unwrap().standard);
    assert_eq!([kind("Aluminium"), kind("DEMO 5754"), kind("DEMO G90"), kind("DEMO CuZn37"), kind("DEMO Ti"), kind("DEMO S355")], ["Aluminium", "Aluminium", "Galvanized", "Copper and brass", "Other", "Carbon steel"]);
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Grades cut, weigh and write programs from their own values (ticket #149:
// MA24–MA27).
// ---------------------------------------------------------------------------

/// The stock item `r`'s weight as `stock mode=list` gives it, kg.
fn stock_weight(s: &mut Session, r: &str) -> f64 {
    let l = call(s, "stock", None, json!({"mode": "list", "show_zero": true}));
    let it = l["data"]["sheets"].as_array().unwrap().iter().find(|i| i["ref"] == r).cloned().unwrap_or_else(|| panic!("{r} isn't listed: {l}"));
    it["weight_kg"].as_f64().unwrap_or_else(|| panic!("no weight: {it}"))
}

#[test]
fn a_grade_weighs_with_its_own_density_else_its_standards() {
    // MA26: sheet, part and remnant weights use the material's own weight per
    // volume, else its standard's (7.85 where the catalogue gives none).
    let (d, lib, mut s) = page_session("material_weights");
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 5052 Aluminium", "standard": "aluminium", "density": 2.68}));
    for (name, std) in [("DEMO 1050", "0200"), ("DEMO G90", "0300"), ("DEMO Cu", "0510"), ("DEMO Ti", "0400"), ("DEMO 316L", "0110")] {
        call(&mut s, "material", None, json!({"mode": "add", "name": name, "standard": std}));
    }
    let sheet = |s: &mut Session, r: &str, m: &str| {
        call(s, "stock", None, json!({"mode": "create", "ref": r, "material": m, "w": 1000, "h": 1000, "thickness": 2}));
        stock_weight(s, r)
    };
    // The acceptance example: 1 000 × 1 000 × 2 mm at 2.68 g/cm³.
    assert!((sheet(&mut s, "DEMO-AL-2", "DEMO 5052 Aluminium") - 5.36).abs() < 1e-9);
    // Blank: the standard's (Al99 2.7, galvanized 7.9, copper 8.9, 0110 8.0);
    // titanium has none in the catalogue: 7.85.
    for (r, m, kg) in [("DEMO-1050", "DEMO 1050", 5.4), ("DEMO-G90", "DEMO G90", 15.8), ("DEMO-CU", "DEMO Cu", 17.8), ("DEMO-TI", "DEMO Ti", 15.7), ("DEMO-316L", "DEMO 316L", 16.0)] {
        assert!((sheet(&mut s, r, m) - kg).abs() < 1e-9, "{m}: {}", stock_weight(&mut s, r));
    }
    // The old three weigh as before (MA18): 7.85, 8.0, 2.70.
    for (r, m, kg) in [("DEMO-MS", "mild steel", 15.7), ("DEMO-SS", "stainless", 16.0), ("DEMO-AL", "aluminium", 5.4)] {
        assert!((sheet(&mut s, r, m) - kg).abs() < 1e-9, "{m}");
    }
    // Its own weight changed: the sheet weighs with it; back to the standard's.
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 1050", "density": 2.71}));
    assert!((stock_weight(&mut s, "DEMO-1050") - 5.42).abs() < 1e-9);
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 1050", "density": "standard"}));
    assert!((stock_weight(&mut s, "DEMO-1050") - 5.4).abs() < 1e-9);

    // A part: 500 × 400 × 2 mm in DEMO 5052 = 0.2 m² × 2 mm × 2.68.
    let jp = d.join("DEMO-W.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 1000, "material": "DEMO 5052 Aluminium", "thickness": 2}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 500, "h": 400, "qty": 1}));
    let p = call(&mut s, "part-info", None, json!({"part": 1}));
    assert!((p["data"]["weight_kg"].as_f64().unwrap() - 1.072).abs() < 1e-9, "{p}");
    // A remnant of the sheet: what it weighs is its area at the grade's density.
    call(&mut s, "nest", None, json!({}));
    call(&mut s, "remnant", None, json!({"mode": "line", "x": 600.0}));
    call(&mut s, "stock-book", None, json!({"mode": "book", "refs": "DEMO-AL-2-R"}));
    let st = crate::stock::Stock::load(&lib).unwrap();
    let rem = st.get("DEMO-AL-2-R").unwrap_or_else(|| panic!("no remnant: {:?}", st.items.iter().map(|i| &i.reference).collect::<Vec<_>>()));
    assert_eq!(rem.material, 3);
    assert!((stock_weight(&mut s, "DEMO-AL-2-R") - rem.area_m2() * 2.0 * 2.68).abs() < 0.0006, "rounded to grams");
    assert!(rem.area_m2() > 0.3 && rem.area_m2() < 0.45, "{}", rem.area_m2());
    let _ = std::fs::remove_dir_all(&d);
}

/// A made-up laser's machine file with 2.2–3.2 mm sections for mild steel
/// (part gap 9 mm), stainless (7), galvanized 0300 (13), a section named
/// DEMO-KEY (11) and one named by the name STAINLESS (5).
fn grade_machine_file() -> String {
    let section = |key: &str, gap: f64| format!("Z000 \"{key}\"\nZ001 2.2\nZ002 3.2\nZ006 {gap}\nZ999 0\n");
    format!(
        "# Demo laser\nA051 40000\nA058 3000\nA093 OFF\nB056 6.0\n{}{}{}{}{}",
        section("##MATEXP0010##", 9.0),
        section("##MATEXP0100##", 7.0),
        section("##MATEXP0300##", 13.0),
        section("DEMO-KEY", 11.0),
        section("STAINLESS", 5.0)
    )
}

/// A session with a Library under `d`, on that laser, writing LC5 programs
/// (`blm`) or G-code, with a 3 mm job open in mild steel.
fn grade_session(d: &Path, blm: bool) -> (Session, OnMachine) {
    let m = crate::settings::Machine { gas_id: 1, gas_name: "Nitrogen".into(), ..demo_machine_with("Demo laser", blm, Default::default()) };
    let mut ctx = stock_ctx(d);
    ctx.cfg = crate::settings::AppSettings { stock: ctx.cfg.stock.clone(), ..shop_settings(&d.join("Lantek"), &grade_machine_file(), vec![m]) };
    let mut s = Session::new(ctx);
    let on = apply_machine(&mut s);
    call(&mut s, "new", Some(d.join("DEMO-G.snjob").to_str().unwrap()), json!({"w": 1000, "h": 500, "material": "mild steel", "thickness": 3, "force": true}));
    (s, on)
}

/// The machine-file key `material` is looked for by, and the key of the
/// section that applies at 3 mm (None: the machine's own values, MTL6).
fn section_for(s: &mut Session, material: &str) -> (String, Option<String>) {
    let r = call(s, "machine-tech", None, json!({"material": material, "thickness": 3}));
    (r["data"]["material_key"].as_str().unwrap_or_default().to_string(), r["data"]["section"]["material_key"].as_str().map(str::to_string))
}

#[test]
fn a_grade_with_no_key_of_its_own_cuts_with_its_standards_sections() {
    // MA24 (acceptance): DEMO 316 on stainless, no key of its own, picks the
    // stainless section; given its own key it picks that section instead.
    let d = dir("grade_sections");
    let (mut s, _on) = grade_session(&d, false);
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 316", "standard": "stainless"}));
    let stainless = section_for(&mut s, "stainless");
    assert_eq!(stainless, ("##MATEXP0100##".to_string(), Some("##MATEXP0100##".to_string())));
    assert_eq!(section_for(&mut s, "DEMO 316"), stainless, "the same section as a stainless job");
    let r = call(&mut s, "machine-tech", None, json!({"material": "DEMO 316", "thickness": 3}));
    assert_eq!(r["data"]["spacing"]["machine_gap"].as_f64(), Some(7.0), "{r}");

    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 316", "machine_ref": "DEMO-KEY"}));
    assert_eq!(section_for(&mut s, "DEMO 316"), ("DEMO-KEY".to_string(), Some("DEMO-KEY".to_string())));
    assert_eq!(section_for(&mut s, "stainless"), stainless, "stainless keeps its own");

    // Its own key that the file has no section for: the machine's own values
    // (MTL6), not the standard's section.
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 316", "machine_ref": "DEMO-NONE"}));
    assert_eq!(section_for(&mut s, "DEMO 316"), ("DEMO-NONE".to_string(), None));
    let r = call(&mut s, "machine-tech", None, json!({"material": "DEMO 316", "thickness": 3}));
    assert!(r["data"]["table"].as_str().unwrap().contains("no section for this material"), "{r}");
    // An empty key of its own: the name in programs (MTL2), here STAINLESS.
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 316", "machine_ref": ""}));
    assert_eq!(section_for(&mut s, "DEMO 316"), ("STAINLESS".to_string(), Some("STAINLESS".to_string())));
    // Back to the standard's.
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 316", "machine_ref": "standard"}));
    assert_eq!(section_for(&mut s, "DEMO 316"), stainless);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn each_standard_gives_its_grades_its_own_machine_file_key() {
    // MA24: a grade with no key of its own on each of the first three
    // standards and on the catalogue's others: its standard's number.
    let d = dir("grade_keys");
    let (mut s, _on) = grade_session(&d, false);
    for (name, std) in [("DEMO A36", "mild steel"), ("DEMO 304", "stainless"), ("DEMO 1050", "aluminium"), ("DEMO 5754", "0210"), ("DEMO G90", "0300"), ("DEMO Cu", "0510"), ("DEMO S355", "0040")] {
        call(&mut s, "material", None, json!({"mode": "add", "name": name, "standard": std}));
    }
    let key = |s: &mut Session, m: &str| section_for(s, m);
    assert_eq!(key(&mut s, "DEMO A36"), ("##MATEXP0010##".into(), Some("##MATEXP0010##".into())));
    assert_eq!(key(&mut s, "DEMO 304"), ("##MATEXP0100##".into(), Some("##MATEXP0100##".into())));
    assert_eq!(key(&mut s, "DEMO G90"), ("##MATEXP0300##".into(), Some("##MATEXP0300##".into())), "galvanized reaches its section");
    // No section in the file for these: the machine's own values.
    assert_eq!(key(&mut s, "DEMO 1050"), ("##MATEXP0200##".into(), None), "on 0200, not the old aluminium's 0210");
    assert_eq!(key(&mut s, "DEMO 5754"), ("##MATEXP0210##".into(), None));
    assert_eq!(key(&mut s, "DEMO Cu"), ("##MATEXP0510##".into(), None));
    assert_eq!(key(&mut s, "DEMO S355"), ("##MATEXP0040##".into(), None), "0040 is its own key, not mild steel's");
    // The old three keep theirs (aluminium 0210).
    assert_eq!(["mild steel", "stainless", "aluminium"].map(|m| key(&mut s, m).0), ["##MATEXP0010##", "##MATEXP0100##", "##MATEXP0210##"]);
    // A material number not in the list: no key, only a `*` section fits.
    assert_eq!(crate::ct1::key_of_material(41), "");
    let _ = std::fs::remove_dir_all(&d);
}

/// The LC5 sheet program's material lines for the open job's sheet 1.
fn blm_material_lines(s: &mut Session) -> Vec<String> {
    let text = call(s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    text.lines().filter(|l| l.starts_with(";IDMAT=") || l.starts_with(";NOMEMAT=") || l.starts_with(";ALIASMAT=")).map(str::to_string).collect()
}

/// The open job put in `material`, with one plate placed.
fn grade_job(s: &mut Session, d: &Path, material: &str) {
    let jp = d.join(format!("DEMO-{}.snjob", material.replace(' ', "-")));
    call(s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "material": material, "thickness": 3, "force": true}));
    call(s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 1, "name": "DEMO-PLATE"}));
    call(s, "place", None, json!({"part": 1, "x": 50, "y": 50}));
}

fn lines(id: &str, name: &str) -> Vec<String> {
    vec![format!(";IDMAT={id}"), format!(";NOMEMAT={name}"), format!(";ALIASMAT={name}")]
}

#[test]
fn a_grades_lc5_program_carries_its_standards_code_until_it_has_its_own() {
    // MA25 (acceptance): DEMO 316 (stainless, no code of its own) writes the
    // stainless code; given its own code, that code.
    let d = dir("grade_blm");
    let (mut s, _on) = grade_session(&d, true);
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 316", "standard": "stainless"}));
    grade_job(&mut s, &d, "stainless");
    assert_eq!(blm_material_lines(&mut s), lines("0100", "STAINLESS"));
    grade_job(&mut s, &d, "DEMO 316");
    assert_eq!(blm_material_lines(&mut s), lines("0100", "STAINLESS"), "the stainless code and name");
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 316", "program_code": "0316"}));
    assert_eq!(blm_material_lines(&mut s), lines("0316", "STAINLESS"), "its own code; the name still the standard's");
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 316", "program_name": "DEMO316"}));
    assert_eq!(blm_material_lines(&mut s), lines("0316", "DEMO316"));
    // Renamed: the program still carries the name in programs, not the name shown.
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 316", "name": "DEMO 316 Brushed"}));
    assert_eq!(blm_material_lines(&mut s), lines("0316", "DEMO316"));
    // An empty code of its own is written empty (as for a material without
    // one, MA11); "standard" gives the standard's again.
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 316 Brushed", "program_code": ""}));
    assert_eq!(blm_material_lines(&mut s), lines("", "DEMO316"));
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 316 Brushed", "program_code": "standard", "program_name": "standard"}));
    assert_eq!(blm_material_lines(&mut s), lines("0100", "STAINLESS"));
    // The job sheet (XML) says the same.
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 316 Brushed", "program_code": "0316"}));
    let out = d.join("cnc");
    let e = call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    let xml = e["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).find(|f| f.to_uppercase().ends_with(".XML")).map(|f| std::fs::read_to_string(f).unwrap()).unwrap_or_else(|| panic!("no XML: {e}"));
    assert!(xml.contains("<MatName>STAINLESS</MatName>") && xml.contains("<MatId>0316</MatId>") && xml.contains("<MatAlias>STAINLESS</MatAlias>"), "{xml}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_grade_on_a_newer_standard_writes_that_standards_name_and_number() {
    // MA25: the catalogue's other standards are written with their name and
    // their number (as the original writes its starter materials, MA11);
    // the first three keep STEEL 0010, STAINLESS 0100, ALUMINIUM 0200.
    let d = dir("grade_blm_catalogue");
    let (mut s, _on) = grade_session(&d, true);
    for (name, std) in [("DEMO G90", "0300"), ("DEMO Cu", "0510"), ("DEMO 316L", "0110"), ("DEMO A36", "mild steel"), ("DEMO 1050", "aluminium")] {
        call(&mut s, "material", None, json!({"mode": "add", "name": name, "standard": std}));
    }
    for (m, id, name) in [("DEMO G90", "0300", "Galvanized"), ("DEMO Cu", "0510", "Copper"), ("DEMO 316L", "0110", "X3CrNiMo 17-13-3"), ("DEMO A36", "0010", "STEEL"), ("DEMO 1050", "0200", "ALUMINIUM"), ("mild steel", "0010", "STEEL"), ("aluminium", "0200", "ALUMINIUM")] {
        grade_job(&mut s, &d, m);
        assert_eq!(blm_material_lines(&mut s), lines(id, name), "{m}");
    }
    // An empty name in programs of its own is written empty.
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO Cu", "program_name": ""}));
    grade_job(&mut s, &d, "DEMO Cu");
    assert_eq!(blm_material_lines(&mut s), lines("0510", ""));
    // A material number not in the list writes mild steel's (JOB-86).
    let spec = SheetSpec { material: 41, ..crate::engine::default_spec() };
    let set = crate::engine::blm_for(&spec, &s.ctx.blm, "DEMO");
    assert_eq!((set.mat_name.as_str(), set.mat_id.as_str()), ("STEEL", "0010"));
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Joining a Library, the starting list and unknown materials (spec #142,
// ticket #150: MA28–MA31).
// ---------------------------------------------------------------------------

/// A PC with no Library (MA14): its own list in `d/settings`.
fn pc_without_library(d: &Path) -> Session {
    let mut c = Ctx::builtin();
    c.library_dir = crate::library::default_dir();
    c.pc_dir = d.join("settings");
    assert!(!crate::library::holds_library(&c.library_dir));
    Session::new(c)
}

/// A shop Library in `d/library` whose list has DEMO 316L as material 3.
fn shop_library_with_316l(d: &Path) -> PathBuf {
    let lib = stock_ctx(d).library_dir;
    let mut shop = Session::new(stock_ctx_again(&lib));
    call(&mut shop, "material", None, json!({"mode": "add", "name": "DEMO 316L", "standard": "stainless"}));
    lib
}

#[test]
fn a_pc_joining_a_library_keeps_one_mild_steel_and_both_grades() {
    let d = dir("join_library");
    // The PC, before it has a Library: mild steel and its own DEMO 316 (3).
    let mut pc = pc_without_library(&d);
    let r = call(&mut pc, "material", None, json!({"mode": "add", "name": "DEMO 316", "standard": "stainless", "other_names": "DEMO-1.4401"}));
    assert_eq!(r["data"]["material"].as_u64(), Some(3));
    let jp = d.join("DEMO-PC-316.snjob");
    let jp = jp.to_str().unwrap();
    call(&mut pc, "new", Some(jp), json!({"w": 1000, "h": 500, "thickness": 3, "material": "DEMO 316"}));
    assert_eq!((jobfile::load(Path::new(jp)).unwrap().spec.material, jobfile::load(Path::new(jp)).unwrap().material_name), (3, "DEMO 316".to_string()));
    // The shop's Library, whose 3 is DEMO 316L.
    let lib = shop_library_with_316l(&d);
    // The PC points at it: its own list joins the Library's.
    pc.ctx.library_dir = lib.clone();
    let info = call(&mut pc, "info", None, json!({}));
    assert_eq!(info["materials_joined"], "This PC's materials joined the Library's material list: added DEMO 316.", "{info}");
    assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some("DEMO 316"), Some(4)), "the open job keeps its grade: {info}");
    assert_eq!(material_names(&mut pc), ["Mild steel", "Stainless steel", "Aluminium", "DEMO 316L", "DEMO 316"]);
    // Every PC on the Library sees it; the job reopens on DEMO 316.
    let mut other = Session::new(stock_ctx_again(&lib));
    assert_eq!(material_names(&mut other), ["Mild steel", "Stainless steel", "Aluminium", "DEMO 316L", "DEMO 316"]);
    let info = call(&mut other, "info", Some(jp), json!({}));
    assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64(), info["data"]["sheet"]["material_known"].as_bool()), (Some("DEMO 316"), Some(4), Some(true)), "{info}");
    // A job of the PC's found only by an other name.
    let mut j = jobfile::load(Path::new(jp)).unwrap();
    j.material_name = "demo-1.4401".into();
    let by_other = d.join("DEMO-PC-OTHER.snjob");
    std::fs::write(&by_other, serde_json::to_string(&j).unwrap()).unwrap();
    let info = call(&mut other, "info", Some(by_other.to_str().unwrap()), json!({}));
    assert_eq!(info["data"]["sheet"]["material"], "DEMO 316", "{info}");
    // Joining twice adds nothing: the Library renames DEMO 316, and the PC
    // reading the list again doesn't bring its old name back.
    call(&mut other, "material", None, json!({"mode": "edit", "material": "DEMO 316", "name": "DEMO 316 Brushed"}));
    let again = call(&mut pc, "material", None, json!({"mode": "list"}));
    assert!(again.get("materials_joined").is_none(), "{again}");
    assert_eq!(material_names(&mut pc), ["Mild steel", "Stainless steel", "Aluminium", "DEMO 316L", "DEMO 316 Brushed"]);
    // The PC's job saved before the rename still means it.
    let info = call(&mut other, "info", Some(jp), json!({}));
    assert_eq!(info["data"]["sheet"]["material"], "DEMO 316 Brushed", "{info}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_pc_joins_once_the_library_can_be_reached() {
    let d = dir("join_unreachable");
    let mut pc = pc_without_library(&d);
    call(&mut pc, "material", None, json!({"mode": "add", "name": "DEMO 316", "standard": "stainless"}));
    let lib = shop_library_with_316l(&d);
    let list_file = crate::materials::Home::Library(lib.clone()).file();
    let before = std::fs::read(&list_file).unwrap();
    let away = d.join("library-away");
    std::fs::rename(&lib, &away).unwrap();
    pc.ctx.library_dir = lib.clone();
    let r = call(&mut pc, "material", None, json!({"mode": "list"}));
    assert!(r.get("materials_joined").is_none(), "{r}");
    assert!(!lib.exists(), "nothing made in its place");
    std::fs::rename(&away, &lib).unwrap();
    assert_eq!(std::fs::read(&list_file).unwrap(), before, "nothing stored while away");
    let r = call(&mut pc, "material", None, json!({"mode": "list"}));
    assert!(r["materials_joined"].as_str().unwrap().contains("added DEMO 316"), "{r}");
    assert_eq!(material_names(&mut pc), ["Mild steel", "Stainless steel", "Aluminium", "DEMO 316L", "DEMO 316"]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_library_with_no_list_yet_takes_the_joining_pcs_own() {
    let d = dir("join_no_list");
    let mut pc = pc_without_library(&d);
    call(&mut pc, "material", None, json!({"mode": "add", "name": "DEMO 316", "standard": "stainless"}));
    let lib = stock_ctx(&d).library_dir;
    let list_file = crate::materials::Home::Library(lib.clone()).file();
    assert!(!list_file.exists());
    pc.ctx.library_dir = lib.clone();
    let r = call(&mut pc, "material", None, json!({"mode": "list"}));
    assert_eq!(r["materials_joined"], "This PC's materials joined the Library's material list: each was there already.", "{r}");
    assert!(list_file.is_file(), "stored, so every PC sees the same list");
    let mut other = Session::new(stock_ctx_again(&lib));
    assert_eq!(material_names(&mut other), ["Mild steel", "Stainless steel", "Aluminium", "DEMO 316"]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_pc_with_settings_from_before_joins_with_nothing_to_add() {
    // Its three are the Library's first three: nothing is stored or noted.
    let d = dir("join_old_settings");
    let lib = shop_library_with_316l(&d);
    let list_file = crate::materials::Home::Library(lib.clone()).file();
    let before = std::fs::read(&list_file).unwrap();
    let mut pc = pc_without_library(&d);
    pc.ctx.cfg = crate::settings::AppSettings { stock: pc.ctx.cfg.stock.clone(), ..crate::settings::AppSettings::parse("[general]\nmaterial0 = DEMO-MS|0011\n") };
    pc.ctx.library_dir = lib.clone();
    let r = call(&mut pc, "material", None, json!({"mode": "list"}));
    assert!(r.get("materials_joined").is_none(), "{r}");
    assert_eq!(std::fs::read(&list_file).unwrap(), before);
    assert_eq!(material_names(&mut pc), ["Mild steel", "Stainless steel", "Aluminium", "DEMO 316L"]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_new_install_without_a_library_starts_with_the_starter_materials() {
    let d = dir("starter_list");
    let mut c = Ctx::builtin();
    c.cfg = crate::settings::AppSettings::load_from(&d.join("settings").join("settings.ini"));
    c.library_dir = crate::library::default_dir();
    c.pc_dir = d.join("settings");
    let mut s = Session::new(c);
    assert_eq!(material_names(&mut s), ["Mild steel", "Stainless steel", "Aluminium", "X5CrNi + Film", "AlMg3", "Galvanized", "Copper", "Brass"]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_job_whose_material_is_missing_says_so_and_keeps_its_name() {
    let d = dir("unknown_material");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    let jp = d.join("DEMO-904.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "thickness": 3}));
    // A job from elsewhere: material 41, DEMO 904L, which this list has by
    // neither its number nor its name.
    let mut j = jobfile::load(&jp).unwrap();
    j.spec.material = 41;
    j.material_name = "DEMO 904L".into();
    let unknown = d.join("DEMO-904-OTHER.snjob");
    std::fs::write(&unknown, serde_json::to_string(&j).unwrap()).unwrap();
    let info = call(&mut s, "info", Some(unknown.to_str().unwrap()), json!({}));
    let sheet = &info["data"]["sheet"];
    assert_eq!((sheet["material"].as_str(), sheet["material_no"].as_u64(), sheet["material_known"].as_bool()), (Some("?"), Some(41), Some(false)), "{info}");
    assert_eq!(sheet["material_unknown"]["name"], "DEMO 904L");
    assert_eq!(sheet["material_unknown"]["note"], "This job's material, DEMO 904L, isn't in the material list. The job keeps it (number 41) until another material is picked, or DEMO 904L is added to the list.");
    assert!(sheet["material_unknown"]["todo"].as_str().unwrap().contains("material mode=add name=\"DEMO 904L\""), "{info}");
    assert_eq!(info["data"]["warnings"][0], sheet["material_unknown"]["note"]);
    // Never switched: a change saves it with its number and name.
    call(&mut s, "set-sheet", None, json!({"gap": 7}));
    let saved = jobfile::load(&unknown).unwrap();
    assert_eq!((saved.spec.material, saved.material_name.as_str()), (41, "DEMO 904L"));
    // Added to the list, the job finds it by its name.
    let r = call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 904L"}));
    let id = r["data"]["material"].as_u64().unwrap();
    let info = call(&mut s, "info", None, json!({}));
    assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64(), info["data"]["sheet"]["material_known"].as_bool()), (Some("DEMO 904L"), Some(id), Some(true)), "{info}");
    assert!(info["data"]["sheet"].get("material_unknown").is_none());
    // A file with only the number: no name to add it by.
    let mut j = jobfile::load(&jp).unwrap();
    j.spec.material = 42;
    j.material_name = String::new();
    let bare = d.join("DEMO-904-BARE.snjob");
    std::fs::write(&bare, serde_json::to_string(&j).unwrap()).unwrap();
    let info = call(&mut s, "info", Some(bare.to_str().unwrap()), json!({}));
    assert_eq!(info["data"]["sheet"]["material_unknown"]["note"], "This job's material (number 42) isn't in the material list. The job keeps it until another material is picked.");
    let _ = std::fs::remove_dir_all(&d);
}

/// A shop Library in `d/library` whose list has DEMO 304 as material 3 and
/// `then` after it.
fn shop_library_with_304(d: &Path, then: &[&str]) -> PathBuf {
    let lib = stock_ctx(d).library_dir;
    let mut shop = Session::new(stock_ctx_again(&lib));
    for name in std::iter::once(&"DEMO 304").chain(then) {
        call(&mut shop, "material", None, json!({"mode": "add", "name": name, "standard": "stainless"}));
    }
    lib
}

#[test]
fn a_pc_grade_taken_as_a_library_one_by_an_other_name_keeps_its_jobs() {
    // MA28, MA31: the PC's DEMO Inox 316 (3), also called DEMO 316, is the
    // Library's DEMO 316 (4); the PC's job (3, DEMO Inox 316) reopens on it,
    // not on the Library's 3 (DEMO 304).
    let d = dir("join_by_other_name");
    let mut pc = pc_without_library(&d);
    call(&mut pc, "material", None, json!({"mode": "add", "name": "DEMO Inox 316", "standard": "stainless", "other_names": "DEMO 316"}));
    let jp = d.join("DEMO-PC-INOX.snjob");
    call(&mut pc, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "thickness": 3, "material": "DEMO Inox 316"}));
    let lib = shop_library_with_304(&d, &["DEMO 316"]);
    pc.ctx.library_dir = lib.clone();
    call(&mut pc, "material", None, json!({"mode": "list"}));
    let mut other = Session::new(stock_ctx_again(&lib));
    assert_eq!(material_names(&mut other), ["Mild steel", "Stainless steel", "Aluminium", "DEMO 304", "DEMO 316"], "nothing added: the names stay the Library's");
    let info = call(&mut other, "info", Some(jp.to_str().unwrap()), json!({}));
    assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some("DEMO 316"), Some(4)), "{info}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_pc_grade_renamed_before_joining_keeps_jobs_saved_before_the_rename() {
    let d = dir("join_renamed");
    let mut pc = pc_without_library(&d);
    call(&mut pc, "material", None, json!({"mode": "add", "name": "DEMO 316", "standard": "stainless"}));
    let jp = d.join("DEMO-PC-316.snjob");
    call(&mut pc, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "thickness": 3, "material": "DEMO 316"}));
    call(&mut pc, "material", None, json!({"mode": "edit", "material": "DEMO 316", "name": "DEMO 316 Polished"}));
    assert_eq!(jobfile::load(&jp).unwrap().material_name, "DEMO 316", "saved before the rename");
    let lib = shop_library_with_304(&d, &[]);
    pc.ctx.library_dir = lib.clone();
    call(&mut pc, "material", None, json!({"mode": "list"}));
    let mut other = Session::new(stock_ctx_again(&lib));
    assert_eq!(material_names(&mut other), ["Mild steel", "Stainless steel", "Aluminium", "DEMO 304", "DEMO 316 Polished"]);
    let info = call(&mut other, "info", Some(jp.to_str().unwrap()), json!({}));
    assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some("DEMO 316 Polished"), Some(4)), "{info}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn starting_offline_after_joining_never_takes_this_pcs_own_numbers() {
    // MA28: a new install (starter list) joins the Library, whose 3 is
    // DEMO 304. Started again while the Library can't be reached, a job in
    // DEMO 304 is unknown (not this PC's starter 3, X5CrNi + Film), keeps its
    // number and name when saved, and is DEMO 304 again once it is back.
    let d = dir("join_offline_start");
    let lib = shop_library_with_304(&d, &[]);
    let fresh = |lib: &Path| {
        let mut c = Ctx::builtin();
        c.cfg = crate::settings::AppSettings { stock: c.cfg.stock.clone(), ..crate::settings::AppSettings::load_from(&d.join("settings").join("settings.ini")) };
        c.library_dir = lib.to_path_buf();
        c.pc_dir = d.join("settings");
        let ctx = c.library_at();
        load_materials(&c.library_dir, &c.pc_dir, &c.cfg, true, Some(&|| ctx.saved())).ok();
        Session::new(c)
    };
    let mut pc = fresh(&lib);
    assert!(crate::materials::has_joined(&d.join("settings"), &lib));
    let jp = d.join("DEMO-304.snjob");
    call(&mut pc, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "thickness": 3, "material": "DEMO 304"}));
    let away = d.join("library-away");
    std::fs::rename(&lib, &away).unwrap();
    let mut pc = fresh(&lib);
    let info = call(&mut pc, "info", Some(jp.to_str().unwrap()), json!({}));
    let sheet = &info["data"]["sheet"];
    assert_eq!((sheet["material"].as_str(), sheet["material_no"].as_u64(), sheet["material_known"].as_bool()), (Some("?"), Some(3), Some(false)), "{info}");
    call(&mut pc, "set-sheet", None, json!({"gap": 7}));
    let saved = jobfile::load(&jp).unwrap();
    assert_eq!((saved.spec.material, saved.material_name.as_str()), (3, "DEMO 304"));
    std::fs::rename(&away, &lib).unwrap();
    let info = call(&mut pc, "info", None, json!({}));
    assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some("DEMO 304"), Some(3)), "{info}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn two_pcs_whose_old_names_clash_leave_their_jobs_unknown_not_switched() {
    // MA31: both PCs' material 3 was once DEMO Shared; A's joins as 4
    // (stainless), B's as 5 (copper). The name now means neither: each PC's
    // old job opens unknown, keeps its number and name, and is never taken
    // as the other PC's grade.
    let d = dir("join_shared_old_name");
    let lib = shop_library_with_304(&d, &[]);
    let mut jobs = vec![];
    for (pc_name, standard, now) in [("a", "stainless", "DEMO A Stainless"), ("b", "copper", "DEMO B Copper")] {
        let mut pc = pc_without_library(&d.join(pc_name));
        call(&mut pc, "material", None, json!({"mode": "add", "name": "DEMO Shared", "standard": standard}));
        let jp = d.join(format!("DEMO-{pc_name}.snjob"));
        call(&mut pc, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "thickness": 3, "material": "DEMO Shared"}));
        call(&mut pc, "material", None, json!({"mode": "edit", "material": "DEMO Shared", "name": now}));
        pc.ctx.library_dir = lib.clone();
        call(&mut pc, "material", None, json!({"mode": "list"}));
        jobs.push(jp);
    }
    let mut other = Session::new(stock_ctx_again(&lib));
    assert_eq!(material_names(&mut other), ["Mild steel", "Stainless steel", "Aluminium", "DEMO 304", "DEMO A Stainless", "DEMO B Copper"]);
    for jp in &jobs {
        let info = call(&mut other, "info", Some(jp.to_str().unwrap()), json!({}));
        let sheet = &info["data"]["sheet"];
        assert_eq!((sheet["material"].as_str(), sheet["material_no"].as_u64(), sheet["material_known"].as_bool()), (Some("?"), Some(3), Some(false)), "{info}");
        assert!(sheet["material_unknown"]["note"].as_str().unwrap().contains("several materials had that name before"), "{info}");
        assert!(!sheet["material_unknown"]["todo"].as_str().unwrap().contains("material mode=add"), "adding it wouldn't say which: {info}");
        // Saved, it keeps its number and name.
        call(&mut other, "set-sheet", None, json!({"gap": 7}));
        let saved = jobfile::load(jp).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(jp).unwrap()).unwrap();
        assert_eq!((v["spec"]["material"].as_u64(), saved.material_name.as_str()), (Some(3), "DEMO Shared"));
    }
    // Picked by hand, it is that grade.
    call(&mut other, "set-sheet", None, json!({"material": "DEMO B Copper"}));
    let info = call(&mut other, "info", None, json!({}));
    assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some("DEMO B Copper"), Some(5)), "{info}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn starting_offline_after_joining_never_reads_a_grade_through_this_pcs_other_names() {
    // MA28: this PC's mild steel has an old other name DEMO 304; the
    // Library's 3 is DEMO 304. Started while the Library can't be reached,
    // the job in DEMO 304 is unknown, not mild steel, and saves unchanged.
    let d = dir("join_offline_other_name");
    let lib = shop_library_with_304(&d, &[]);
    let fresh = |lib: &Path| {
        let mut c = Ctx::builtin();
        let mut cfg = crate::settings::AppSettings::load_from(&d.join("settings").join("settings.ini"));
        cfg.material_aliases[0] = "S235, DEMO 304".into();
        c.cfg = crate::settings::AppSettings { stock: c.cfg.stock.clone(), ..cfg };
        c.library_dir = lib.to_path_buf();
        c.pc_dir = d.join("settings");
        let ctx = c.library_at();
        load_materials(&c.library_dir, &c.pc_dir, &c.cfg, true, Some(&|| ctx.saved())).ok();
        Session::new(c)
    };
    let mut pc = fresh(&lib);
    assert!(crate::materials::has_joined(&d.join("settings"), &lib));
    let jp = d.join("DEMO-304.snjob");
    call(&mut pc, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "thickness": 3, "material": "DEMO 304"}));
    assert_eq!(jobfile::load(&jp).unwrap().spec.material, 3);
    let away = d.join("library-away");
    std::fs::rename(&lib, &away).unwrap();
    let mut pc = fresh(&lib);
    let info = call(&mut pc, "info", Some(jp.to_str().unwrap()), json!({}));
    let sheet = &info["data"]["sheet"];
    assert_eq!((sheet["material"].as_str(), sheet["material_no"].as_u64(), sheet["material_known"].as_bool()), (Some("?"), Some(3), Some(false)), "{info}");
    call(&mut pc, "set-sheet", None, json!({"gap": 7}));
    let saved = jobfile::load(&jp).unwrap();
    assert_eq!((saved.spec.material, saved.material_name.as_str()), (3, "DEMO 304"));
    std::fs::rename(&away, &lib).unwrap();
    let info = call(&mut pc, "info", None, json!({}));
    assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some("DEMO 304"), Some(3)), "{info}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_job_whose_material_cant_be_told_writes_its_own_number_everywhere() {
    // MA31: while open, a job whose name several materials had before is
    // unresolved; everything it writes or reports carries the file's own
    // number (7) and name, never the stand-in the session holds.
    let d = dir("unresolved_outputs");
    let lib = stock_ctx(&d).library_dir;
    let mut ctx = stock_ctx_again(&lib);
    ctx.blm.on = true;
    let mut s = Session::new(ctx);
    for now in ["DEMO A", "DEMO B"] {
        call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO Shared", "standard": "stainless"}));
        call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO Shared", "name": now}));
    }
    let jp = d.join("DEMO-SHARED.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "thickness": 3}));
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&jp).unwrap()).unwrap();
    v["spec"]["material"] = json!(7);
    v["material_name"] = json!("DEMO Shared");
    std::fs::write(&jp, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    let stand_in = (material::UNRESOLVED + 7).to_string();
    let mut replies = vec![];
    let info = call(&mut s, "info", Some(jp.to_str().unwrap()), json!({}));
    assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64(), info["data"]["sheet"]["material_unknown"]["number"].as_u64()), (Some("?"), Some(7), Some(7)), "{info}");
    replies.push(info);
    replies.push(call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 200, "qty": 1})));
    replies.push(call(&mut s, "nest", None, json!({})));
    replies.push(call(&mut s, "part-info", None, json!({"part": 1})));
    replies.push(call(&mut s, "remnant", None, json!({"mode": "auto", "sheet": 1})));
    replies.push(call(&mut s, "stock-book", None, json!({"mode": "book"})));
    replies.push(call(&mut s, "stock", None, json!({"mode": "list", "show_zero": true})));
    replies.push(call(&mut s, "library", None, json!({"mode": "save-part", "parts": "1"})));
    replies.push(call(&mut s, "library", None, json!({"mode": "list"})));
    let prog = call(&mut s, "program", None, json!({"sheet": 1}));
    let text = prog["data"].as_str().unwrap().to_string();
    assert!(text.contains(";IDMAT=0010"), "a material not in the list is written as mild steel (JOB-86): {text}");
    replies.push(prog);
    for r in &replies {
        assert!(!r.to_string().contains(&stand_in), "{r}");
    }
    // The job file.
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&jp).unwrap()).unwrap();
    assert_eq!((v["spec"]["material"].as_u64(), v["material_name"].as_str()), (Some(7), Some("DEMO Shared")));
    // The remnant it stored, and the library part saved from it.
    let stock = std::fs::read_to_string(crate::stock::Stock::file(&lib)).unwrap();
    let st: Value = serde_json::from_str(&stock).unwrap();
    let rems: Vec<&Value> = st["items"].as_array().unwrap().iter().filter(|i| i["material"] != json!(null)).collect();
    assert!(!rems.is_empty(), "{stock}");
    assert!(rems.iter().all(|i| i["material"] == 7 && i["material_name"] == "DEMO Shared"), "{stock}");
    let mut found = 0;
    let mut todo = vec![lib.clone()];
    while let Some(p) = todo.pop() {
        for e in std::fs::read_dir(&p).unwrap().flatten() {
            let f = e.path();
            if f.is_dir() {
                todo.push(f);
                continue;
            }
            let text = std::fs::read_to_string(&f).unwrap_or_default();
            assert!(!text.contains(&stand_in), "{}", f.display());
            if let Some(v) = serde_json::from_str::<Value>(&text).ok().filter(|v| v.get("part").is_some()) {
                assert_eq!((v["material"].as_u64(), v["material_name"].as_str()), (Some(7), Some("DEMO Shared")), "{}", f.display());
                found += 1;
            }
        }
    }
    assert_eq!(found, 1, "the library part");
    let _ = std::fs::remove_dir_all(&d);
}

/// A session on a Library that two PCs joined, each with its own material
/// 3 once called DEMO Shared: the first's joined as 3 (now DEMO Inox,
/// stainless), the second's as 4 (now DEMO Cu, copper). Job
/// `DEMO-SHARED.snjob` is stored as (3, DEMO Shared), as either PC saved
/// it: its material can't be told (MA28, MA31).
fn shared_name_session(d: &Path) -> (PathBuf, PathBuf, Session) {
    let lib = stock_ctx(d).library_dir;
    for (pc_name, standard, now) in [("a", "stainless", "DEMO Inox"), ("b", "copper", "DEMO Cu")] {
        let mut pc = pc_without_library(&d.join(pc_name));
        call(&mut pc, "material", None, json!({"mode": "add", "name": "DEMO Shared", "standard": standard}));
        call(&mut pc, "material", None, json!({"mode": "edit", "material": "DEMO Shared", "name": now}));
        pc.ctx.library_dir = lib.clone();
        call(&mut pc, "material", None, json!({"mode": "list"}));
    }
    let mut s = Session::new(stock_ctx_again(&lib));
    assert_eq!(material_names(&mut s), ["Mild steel", "Stainless steel", "Aluminium", "DEMO Inox", "DEMO Cu"]);
    let jp = d.join("DEMO-SHARED.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "thickness": 3}));
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&jp).unwrap()).unwrap();
    v["spec"]["material"] = json!(3);
    v["material_name"] = json!("DEMO Shared");
    std::fs::write(&jp, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    (lib, jp, s)
}

#[test]
fn a_job_saved_before_a_rename_keeps_its_material_when_another_takes_the_old_name() {
    // MA31, spec #142 user story 17: 3 renamed DEMO 304 -> DEMO 304
    // Brushed, then a new 4 named DEMO 304. A job and a stock sheet saved as
    // (3, DEMO 304) stay on 3 through open, save, reload, save.
    let d = dir("rename_round_trip");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 304", "standard": "stainless"}));
    let jp = d.join("DEMO-304.snjob");
    let jp = jp.to_str().unwrap();
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "thickness": 3, "material": "DEMO 304"}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "DEMO-S304", "material": "DEMO 304", "w": 1000, "h": 500, "thickness": 3}));
    call(&mut s, "material", None, json!({"mode": "edit", "material": "DEMO 304", "name": "DEMO 304 Brushed"}));
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 304", "standard": "stainless"}));
    let stock_of = || -> Value { serde_json::from_str::<Value>(&std::fs::read_to_string(crate::stock::Stock::file(&lib)).unwrap()).unwrap()["items"].as_array().unwrap().iter().find(|i| i["reference"] == "DEMO-S304").cloned().unwrap() };
    assert_eq!((jobfile::load(Path::new(jp)).unwrap().material_name, stock_of()["material_name"].as_str().map(str::to_string)), ("DEMO 304".to_string(), Some("DEMO 304".to_string())), "saved before the rename");
    for round in 0..2 {
        let mut s = Session::new(stock_ctx_again(&lib));
        let info = call(&mut s, "info", Some(jp), json!({}));
        assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some("DEMO 304 Brushed"), Some(3)), "round {round}: {info}");
        call(&mut s, "set-sheet", None, json!({"gap": 6 + round}));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(jp).unwrap()).unwrap();
        assert_eq!((v["spec"]["material"].as_u64(), v["material_name"].as_str()), (Some(3), Some("DEMO 304 Brushed")), "round {round}");
        let l = call(&mut s, "stock", None, json!({"mode": "list", "show_zero": true}));
        assert!(l["data"]["sheets"].as_array().unwrap().iter().any(|i| i["ref"] == "DEMO-S304" && i["material"] == "DEMO 304 Brushed"), "round {round}: {l}");
        // An unrelated stock change saves the stock again.
        call(&mut s, "stock", None, json!({"mode": "create", "ref": format!("DEMO-MS-{round}"), "material": "mild steel", "w": 1000, "h": 500, "thickness": 3}));
        assert_eq!((stock_of()["material"].as_u64(), stock_of()["material_name"].as_str().map(str::to_string)), (Some(3), Some("DEMO 304 Brushed".to_string())), "round {round}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// A record's stored material: (number, name).
fn stored_material(v: &Value) -> (Option<u64>, Option<&str>) {
    (v["material"].as_u64(), v["material_name"].as_str())
}

#[test]
fn a_job_whose_number_is_one_of_the_former_holders_stays_unknown_through_saves() {
    // S7 (MA31): 3 and 4 both had DEMO Shared; the file's number 3 doesn't
    // break the tie. Open, save, reopen in a new session, save again.
    let d = dir("unresolved_job_round_trip");
    let (lib, jp, mut s) = shared_name_session(&d);
    let jp = jp.to_str().unwrap();
    for round in 0..2 {
        let info = call(&mut s, "info", Some(jp), json!({}));
        assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some("?"), Some(3)), "round {round}: {info}");
        call(&mut s, "set-sheet", None, json!({"gap": 6 + round}));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(jp).unwrap()).unwrap();
        assert_eq!((v["spec"]["material"].as_u64(), v["material_name"].as_str()), (Some(3), Some("DEMO Shared")), "round {round}");
        s = Session::new(stock_ctx_again(&lib));
    }
    // Even once a material has the name now, the number's material had it
    // before a rename here and a joining PC brought it for another: it
    // still can't be told (MA31 step 2).
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO Shared", "standard": "stainless"}));
    let info = call(&mut s, "info", Some(jp), json!({}));
    assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some("?"), Some(3)), "{info}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_library_part_from_a_job_whose_material_cant_be_told_keeps_its_number_and_name() {
    // S8: saved, read back, saved again: (3, DEMO Shared) every time.
    let d = dir("unresolved_part_round_trip");
    let (lib, jp, mut s) = shared_name_session(&d);
    call(&mut s, "add-shape", Some(jp.to_str().unwrap()), json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 1}));
    call(&mut s, "library", None, json!({"mode": "save-part", "parts": "1"}));
    let l = crate::library::Library::at(&lib, &Who::new("demo", "DEMO-PC"), &Clock::pc());
    let id = l.entries().into_iter().find(|e| e.kind == crate::library::Kind::Product).map(|e| e.id).unwrap();
    let file = l.path(crate::library::Kind::Product, id);
    let on_disk = || serde_json::from_str::<Value>(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(stored_material(&on_disk()), (Some(3), Some("DEMO Shared")));
    // Read back: unknown, not DEMO Inox (3).
    let list = call(&mut s, "library", None, json!({"mode": "list"}));
    assert!(list["data"].as_array().unwrap().iter().any(|e| e["kind"] == "product" && e["material"] == "?"), "{list}");
    let pf = l.load_product(id).unwrap();
    assert!(!material::exists(pf.material), "unresolved when read back");
    // Saved again over itself, as read.
    l.save_product_in(&pf.part, &pf.folder, (pf.material, &pf.material_name), pf.thickness, crate::library::SaveTo::Read(crate::library::Record { id, revision: pf.revision, restore: 0 }), &crate::folders::PartsFolder::Path(pf.folder.clone())).unwrap();
    assert_eq!(stored_material(&on_disk()), (Some(3), Some("DEMO Shared")));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_remnant_from_a_job_whose_material_cant_be_told_keeps_its_number_and_name() {
    // S9: stored, read back, and saved again by an unrelated stock change.
    let d = dir("unresolved_stock_round_trip");
    let (lib, jp, mut s) = shared_name_session(&d);
    call(&mut s, "add-shape", Some(jp.to_str().unwrap()), json!({"shape": "rectangle", "w": 200, "h": 200, "qty": 1}));
    call(&mut s, "nest", None, json!({}));
    call(&mut s, "remnant", None, json!({"mode": "auto", "sheet": 1}));
    call(&mut s, "stock-book", None, json!({"mode": "book"}));
    let on_disk = || serde_json::from_str::<Value>(&std::fs::read_to_string(crate::stock::Stock::file(&lib)).unwrap()).unwrap();
    let rems = |v: &Value| v["items"].as_array().unwrap().iter().filter(|i| i["material"] != 0).map(|i| (i["material"].as_u64(), i["material_name"].as_str().map(str::to_string))).collect::<Vec<_>>();
    let first = rems(&on_disk());
    assert!(!first.is_empty() && first.iter().all(|r| *r == (Some(3), Some("DEMO Shared".to_string()))), "{first:?}");
    // Read back in another session: unknown, not DEMO Inox (3).
    let mut other = Session::new(stock_ctx_again(&lib));
    let l = call(&mut other, "stock", None, json!({"mode": "list", "show_zero": true}));
    assert!(l["data"]["sheets"].as_array().unwrap().iter().all(|i| i["material"] == "?"), "{l}");
    // An unrelated change saves the stock again.
    call(&mut other, "stock", None, json!({"mode": "create", "ref": "DEMO-OTHER", "material": "mild steel", "w": 1000, "h": 500, "thickness": 3}));
    assert_eq!(rems(&on_disk()), first);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_joining_pcs_name_the_library_shows_now_still_leaves_a_renamed_number_unknown() {
    // S10 (MA28, MA31): the Library's 3 was renamed from DEMO Shared and its
    // 4 is called DEMO Shared now. A PC joins with its own 3, DEMO Shared,
    // taken as the Library's 4. The PC's job (3, DEMO Shared) could be the
    // Library's job from before the rename or the PC's: it opens unknown, and
    // it, a library part saved from it and a remnant it stores keep
    // (3, DEMO Shared) through every read and save, in fresh sessions.
    let d = dir("join_shown_name");
    let lib = stock_ctx(&d).library_dir;
    let mut shop = Session::new(stock_ctx_again(&lib));
    call(&mut shop, "material", None, json!({"mode": "add", "name": "DEMO Shared", "standard": "stainless"}));
    call(&mut shop, "material", None, json!({"mode": "edit", "material": "DEMO Shared", "name": "DEMO Inox"}));
    call(&mut shop, "material", None, json!({"mode": "add", "name": "DEMO Shared", "standard": "copper"}));
    let mut pc = pc_without_library(&d.join("pc"));
    call(&mut pc, "material", None, json!({"mode": "add", "name": "DEMO Shared", "standard": "copper"}));
    let jp = d.join("DEMO-PC-SHARED.snjob");
    let jp = jp.to_str().unwrap();
    call(&mut pc, "new", Some(jp), json!({"w": 1000, "h": 500, "thickness": 3, "material": "DEMO Shared"}));
    pc.ctx.library_dir = lib.clone();
    call(&mut pc, "material", None, json!({"mode": "list"}));
    let fresh = || Session::new(stock_ctx_again(&lib));
    assert_eq!(material_names(&mut fresh()), ["Mild steel", "Stainless steel", "Aluminium", "DEMO Inox", "DEMO Shared"], "the PC's grade is the Library's 4");
    let unknown = |s: &mut Session, job: Option<&str>| {
        let info = call(s, "info", job, json!({}));
        assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some("?"), Some(3)), "{info}");
        let u = &info["data"]["sheet"]["material_unknown"];
        assert!(u["note"].as_str().unwrap().contains("can't be told") && !u["todo"].as_str().unwrap().contains("material mode=add"), "adding DEMO Shared wouldn't say which: {info}");
    };
    let job_on_disk = || -> (Option<u64>, Option<String>) {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(jp).unwrap()).unwrap();
        (v["spec"]["material"].as_u64(), v["material_name"].as_str().map(str::to_string))
    };
    let kept = (Some(3), Some("DEMO Shared".to_string()));
    // The job: open, save, reopen in a fresh session, save again.
    for round in 0..2 {
        let mut s = fresh();
        unknown(&mut s, Some(jp));
        call(&mut s, "set-sheet", None, json!({"gap": 6 + round}));
        assert_eq!(job_on_disk(), kept, "round {round}");
    }
    // A library part saved from it, read back and saved again.
    let mut s = fresh();
    call(&mut s, "add-shape", Some(jp), json!({"shape": "rectangle", "w": 200, "h": 200, "qty": 1}));
    call(&mut s, "library", None, json!({"mode": "save-part", "parts": "1"}));
    let l = crate::library::Library::at(&lib, &Who::new("demo", "DEMO-PC"), &Clock::pc());
    let id = l.entries().into_iter().find(|e| e.kind == crate::library::Kind::Product).map(|e| e.id).unwrap();
    let part_on_disk = || -> (Option<u64>, Option<String>) {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(l.path(crate::library::Kind::Product, id)).unwrap()).unwrap();
        (v["material"].as_u64(), v["material_name"].as_str().map(str::to_string))
    };
    assert_eq!(part_on_disk(), kept);
    let mut s2 = fresh();
    let list = call(&mut s2, "library", Some(jp), json!({"mode": "list"}));
    assert!(list["data"].as_array().unwrap().iter().any(|e| e["kind"] == "product" && e["material"] == "?"), "{list}");
    let pf = l.load_product(id).unwrap();
    l.save_product_in(&pf.part, &pf.folder, (pf.material, &pf.material_name), pf.thickness, crate::library::SaveTo::Read(crate::library::Record { id, revision: pf.revision, restore: 0 }), &crate::folders::PartsFolder::Path(pf.folder.clone())).unwrap();
    assert_eq!(part_on_disk(), kept);
    // A remnant it stores, read back in a fresh session and saved again by
    // an unrelated stock change.
    call(&mut s, "nest", None, json!({}));
    call(&mut s, "remnant", None, json!({"mode": "auto", "sheet": 1}));
    call(&mut s, "stock-book", None, json!({"mode": "book"}));
    let rems = || -> Vec<(Option<u64>, Option<String>)> {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(crate::stock::Stock::file(&lib)).unwrap()).unwrap();
        v["items"].as_array().unwrap().iter().filter(|i| i["material"] != 0).map(|i| (i["material"].as_u64(), i["material_name"].as_str().map(str::to_string))).collect()
    };
    assert!(!rems().is_empty() && rems().iter().all(|r| *r == kept), "{:?}", rems());
    let mut s3 = fresh();
    let st = call(&mut s3, "stock", None, json!({"mode": "list", "show_zero": true}));
    assert!(st["data"]["sheets"].as_array().unwrap().iter().all(|i| i["material"] == "?"), "{st}");
    call(&mut s3, "stock", None, json!({"mode": "create", "ref": "DEMO-MS", "material": "mild steel", "w": 1000, "h": 500, "thickness": 3}));
    assert!(rems().iter().all(|r| *r == kept), "{:?}", rems());
    assert_eq!(job_on_disk(), kept);
    unknown(&mut fresh(), Some(jp));
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Spec #142 final review (r1): what uses a material is read against the list
// as stored now (MA35); an unknown job is never switched by its number
// (MA34); a Library with no list takes the first upgraded PC's (MA28).
// ---------------------------------------------------------------------------

/// The `.snjob` record files of the Library in `lib`.
fn job_records(lib: &Path) -> Vec<PathBuf> {
    fn walk(p: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
            let q = e.path();
            if q.is_dir() {
                walk(&q, out);
            } else if q.extension().is_some_and(|x| x == "snjob") {
                out.push(q);
            }
        }
    }
    let mut out = vec![];
    walk(lib, &mut out);
    out
}

#[test]
fn a_delete_reads_what_uses_the_material_against_the_list_as_stored_now() {
    // MA35: since this page read the list, another PC swapped the names of
    // DEMO A (3) and DEMO B (4) and saved a job in 4 (now called DEMO A).
    // Deleting 4 from the page is refused: the job uses it.
    let d = dir("material_delete_stale_list");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    for n in ["DEMO A", "DEMO B"] {
        call(&mut s, "material", None, json!({"mode": "add", "name": n, "standard": "stainless"}));
    }
    let _ = page(&s);
    let read_before = material::current();
    let mut other = Session::new(stock_ctx_again(&lib));
    call(&mut other, "material", None, json!({"mode": "edit", "material": "DEMO A", "name": "DEMO X"}));
    call(&mut other, "material", None, json!({"mode": "edit", "material": "DEMO B", "name": "DEMO A"}));
    call(&mut other, "material", None, json!({"mode": "edit", "material": "DEMO X", "name": "DEMO B"}));
    library_job_in(&mut other, &d, "DEMO-J4", "DEMO A");
    let rec = job_records(&lib);
    assert_eq!(rec.iter().map(|p| { let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap(); (v["spec"]["material"].as_u64(), v["material_name"].as_str().map(str::to_string)) }).collect::<Vec<_>>(), [(Some(4), Some("DEMO A".to_string()))]);
    // This window still has the list it read before.
    material::install((*read_before).clone());
    let ctx = &s.ctx;
    let l = ctx.library_at();
    let e = crate::materials::apply(&ctx.material_home(), &ctx.pc_dir, &ctx.cfg, || l.saved(), &l, &[crate::engine::materialedit::Change::Delete(4)], &[]).unwrap_err();
    assert!(e.contains("1 job (DEMO-J4)"), "{e}");
    let stored = crate::materials::read(&crate::materials::Home::Library(lib.clone()).file()).unwrap().unwrap();
    assert_eq!(stored.get(4).map(|m| m.name.as_str()), Some("DEMO A"), "not deleted");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_rename_elsewhere_while_a_delete_looks_counts_the_files_it_now_names() {
    // MA35: a Library job from another Library is (41, DEMO C), which this
    // list doesn't have. While this session looks at what uses DEMO Y (3),
    // before it takes the lock, another PC renames DEMO Y to DEMO C: the job
    // now means it, so the delete is refused.
    let d = dir("material_delete_race_rename");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO Y", "standard": "stainless"}));
    library_job_in(&mut s, &d, "DEMO-J41", "mild steel");
    let rec = job_records(&lib);
    assert_eq!(rec.len(), 1);
    let mut j = jobfile::load(&rec[0]).unwrap();
    j.spec.material = 41;
    j.material_name = "DEMO C".into();
    jobfile::save(&rec[0], &j).unwrap();
    let lib2 = lib.clone();
    let mut done = false;
    crate::shared::hooks::set(move |step| {
        if step == "materials scanned" && !done {
            done = true;
            // Another PC: its list never reaches this session's.
            let before = material::current();
            let mut other = Session::new(stock_ctx_again(&lib2));
            call(&mut other, "material", None, json!({"mode": "edit", "material": "DEMO Y", "name": "DEMO C"}));
            material::install((*before).clone());
        }
    });
    let r = delete_material(&mut s, "DEMO Y");
    crate::shared::hooks::clear();
    let e = r.unwrap_err();
    assert!(e.contains("1 job (DEMO-J41)"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

/// A job file `d/<name>.snjob` from elsewhere, in material `number` named
/// `material` (which the list hasn't), opened in `s`: unknown (`?`).
fn open_unknown_job(s: &mut Session, d: &Path, name: &str, number: usize, material: &str) -> String {
    let made = d.join(format!("{name}-made.snjob"));
    call(s, "new", Some(made.to_str().unwrap()), json!({"w": 1000, "h": 500, "thickness": 3}));
    let mut j = jobfile::load(&made).unwrap();
    j.spec.material = number;
    j.material_name = material.into();
    let jp = d.join(format!("{name}.snjob"));
    std::fs::write(&jp, serde_json::to_string(&j).unwrap()).unwrap();
    let jp = jp.to_str().unwrap().to_string();
    let info = call(s, "info", Some(&jp), json!({}));
    assert_eq!((info["data"]["sheet"]["material"].as_str(), info["data"]["sheet"]["material_no"].as_u64()), (Some("?"), Some(number as u64)), "{info}");
    jp
}

/// The open job's material as `info` says it: (name, number, known).
fn job_material(s: &mut Session) -> (String, u64, bool) {
    let info = call(s, "info", None, json!({}));
    let sh = &info["data"]["sheet"];
    (sh["material"].as_str().unwrap().to_string(), sh["material_no"].as_u64().unwrap(), sh["material_known"].as_bool().unwrap())
}

#[test]
fn an_unknown_job_open_when_the_pc_joins_is_found_by_its_name_never_by_its_number() {
    // MA34: the PC has DEMO 316 as 3; its open job is (4, DEMO 304), which
    // the PC hasn't. The Library has DEMO 304 as 3, and joining gives the
    // PC's DEMO 316 the number 4: the job is DEMO 304, never DEMO 316.
    let d = dir("join_unknown_job");
    let lib = shop_library_with_304(&d, &[]);
    let mut pc = pc_without_library(&d.join("pc"));
    call(&mut pc, "material", None, json!({"mode": "add", "name": "DEMO 316", "standard": "stainless"}));
    open_unknown_job(&mut pc, &d, "DEMO-304-JOB", 4, "DEMO 304");
    pc.ctx.library_dir = lib.clone();
    let info = call(&mut pc, "info", None, json!({}));
    assert!(info["materials_joined"].as_str().unwrap().contains("added DEMO 316"), "{info}");
    assert_eq!(material_names(&mut pc), ["Mild steel", "Stainless steel", "Aluminium", "DEMO 304", "DEMO 316"]);
    assert_eq!(job_material(&mut pc), ("DEMO 304".into(), 3, true));

    // A job whose name the Library hasn't either stays unknown, keeping its
    // number and name when saved.
    let mut pc2 = pc_without_library(&d.join("pc2"));
    call(&mut pc2, "material", None, json!({"mode": "add", "name": "DEMO 2205", "standard": "stainless"}));
    let jp = open_unknown_job(&mut pc2, &d, "DEMO-904-JOB", 5, "DEMO 904L");
    pc2.ctx.library_dir = lib.clone();
    let info = call(&mut pc2, "info", None, json!({}));
    assert!(info["materials_joined"].as_str().unwrap().contains("added DEMO 2205"), "{info}");
    assert_eq!(material_names(&mut pc2), ["Mild steel", "Stainless steel", "Aluminium", "DEMO 304", "DEMO 316", "DEMO 2205"]);
    assert_eq!(job_material(&mut pc2), ("?".into(), 5, false), "not DEMO 2205, which has number 5 now");
    call(&mut pc2, "set-sheet", None, json!({"gap": 7}));
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&jp).unwrap()).unwrap();
    assert_eq!((saved["spec"]["material"].as_u64(), saved["material_name"].as_str()), (Some(5), Some("DEMO 904L")));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_unknown_jobs_number_given_to_a_new_material_elsewhere_doesnt_switch_it() {
    // MA34: the open job is (3, DEMO 2507). Another PC adds DEMO A, which
    // takes number 3: the job stays unknown. Once DEMO 2507 is added, the
    // job finds it by its name.
    let d = dir("unknown_number_taken");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    open_unknown_job(&mut s, &d, "DEMO-2507", 3, "DEMO 2507");
    let mut other = Session::new(stock_ctx_again(&lib));
    call(&mut other, "material", None, json!({"mode": "add", "name": "DEMO A", "standard": "stainless"}));
    assert_eq!(job_material(&mut s), ("?".into(), 3, false));
    assert_eq!(job_material(&mut s), ("?".into(), 3, false), "and on every call after");
    let mut other = Session::new(stock_ctx_again(&lib));
    call(&mut other, "material", None, json!({"mode": "add", "name": "DEMO 2507", "standard": "stainless"}));
    assert_eq!(job_material(&mut s), ("DEMO 2507".into(), 4, true));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_material_this_session_adds_never_takes_its_unknown_jobs_number() {
    // MA34: the open job is (3, DEMO 304), which the list hasn't. This
    // session adds DEMO 316, which takes number 3: the job stays unknown,
    // on every call after, and is saved with its own number and name.
    let d = dir("session_add_unknown_number");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    let jp = open_unknown_job(&mut s, &d, "DEMO-304-JOB", 3, "DEMO 304");
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO 316", "standard": "stainless"}));
    assert_eq!(material::name(3).as_deref(), Some("DEMO 316"));
    assert_eq!(job_material(&mut s), ("?".into(), 3, false));
    assert_eq!(job_material(&mut s), ("?".into(), 3, false), "and on every call after");
    call(&mut s, "set-sheet", None, json!({"gap": 7}));
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&jp).unwrap()).unwrap();
    assert_eq!((saved["spec"]["material"].as_u64(), saved["material_name"].as_str()), (Some(3), Some("DEMO 304")));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_rename_elsewhere_while_a_delete_looks_counts_the_open_job_it_now_names() {
    // MA35: the open job is (41, DEMO C), which this list doesn't have.
    // While this session looks at what uses DEMO Y (3), before it takes the
    // lock, another PC renames DEMO Y to DEMO C: the open job now means it,
    // so the delete is refused.
    let d = dir("material_delete_race_open_job");
    let lib = stock_ctx(&d).library_dir;
    let mut s = Session::new(stock_ctx_again(&lib));
    call(&mut s, "material", None, json!({"mode": "add", "name": "DEMO Y", "standard": "stainless"}));
    open_unknown_job(&mut s, &d, "DEMO-J41", 41, "DEMO C");
    let lib2 = lib.clone();
    let mut done = false;
    crate::shared::hooks::set(move |step| {
        if step == "materials scanned" && !done {
            done = true;
            // Another PC: its list never reaches this session's.
            let before = material::current();
            let mut other = Session::new(stock_ctx_again(&lib2));
            call(&mut other, "material", None, json!({"mode": "edit", "material": "DEMO Y", "name": "DEMO C"}));
            material::install((*before).clone());
        }
    });
    let r = delete_material(&mut s, "DEMO Y");
    crate::shared::hooks::clear();
    let e = r.unwrap_err();
    assert!(e.contains("DEMO-J41"), "{e}");
    let stored = crate::materials::read(&crate::materials::Home::Library(lib.clone()).file()).unwrap().unwrap();
    assert_eq!(stored.get(3).map(|m| m.name.as_str()), Some("DEMO C"), "not deleted");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn two_pcs_with_settings_from_before_answer_from_the_first_ones_list() {
    // MA28: a Library with no list yet takes the first upgraded PC's three
    // (as its settings had them), stored; the next PC answers from it, not
    // from its own settings.
    let d = dir("join_old_settings_no_list");
    let lib = stock_ctx(&d).library_dir;
    let list_file = crate::materials::Home::Library(lib.clone()).file();
    assert!(!list_file.exists());
    let old_pc = |sub: &str, ini: &str| {
        let mut pc = pc_without_library(&d.join(sub));
        pc.ctx.cfg = crate::settings::AppSettings { stock: pc.ctx.cfg.stock.clone(), ..crate::settings::AppSettings::parse(ini) };
        pc.ctx.library_dir = lib.clone();
        pc
    };
    let mut a = old_pc("a", "[general]\nmaterial0 = DEMO-STEEL-A|0011\nmaterial_alias1 = DEMO-INOX-A\n");
    let mut b = old_pc("b", "[general]\nmaterial0 = DEMO-STEEL-B|0012\nmaterial_alias1 = DEMO-INOX-B\n");
    call(&mut a, "material", None, json!({"mode": "list"}));
    assert!(list_file.is_file(), "stored, so every PC answers from it");
    let stored = std::fs::read(&list_file).unwrap();
    let r = call(&mut b, "material", None, json!({"mode": "list"}));
    assert!(r.get("materials_joined").is_none(), "nothing of its own to add: {r}");
    assert_eq!(std::fs::read(&list_file).unwrap(), stored, "B adds nothing");
    assert_eq!(material::program(0), ("DEMO-STEEL-A".to_string(), "0011".to_string()));
    assert_eq!((material::find("DEMO-INOX-A"), material::find("DEMO-INOX-B")), (Some(1), None));
    let _ = std::fs::remove_dir_all(&d);
}

/// SD2, SD3, SD8, BL40: an agent cuts the leftover into the shop's standard
/// drops, lists the other ways and picks one with drops stacked across the
/// strip; each drop is its own remnant, and the LC5 export (read back, BL39)
/// cuts them.
#[test]
fn an_agent_cuts_the_leftover_into_standard_drops() {
    let d = dir("drops");
    let jp = d.join("drops.snjob");
    let jp = jp.to_str().unwrap();
    let mut ctx = stock_ctx(&d);
    ctx.blm.on = true;
    ctx.cfg.stock.line.shape = crate::remline::LineShape::VerticalStrip;
    ctx.cfg.stock.drops = super::drops::DropSettings { on: true, sizes: vec![[1000.0, 500.0], [500.0, 500.0]], keep_odd: false };
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(jp), json!({"w": 3000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 400, "qty": 4}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let r = call(&mut s, "remnant", None, json!({"mode": "auto"}));
    assert!(r["message"].as_str().unwrap().starts_with("Standard drops, "), "{r}");
    let list = call(&mut s, "remnant", None, json!({"mode": "drops"}));
    let ways = list["data"].as_array().unwrap().clone();
    assert!(ways[0]["auto"].as_bool().unwrap() && ways.len() >= 2, "{list}");
    let stacked = ways.iter().find(|w| w["summary"].as_str().unwrap().starts_with("8 × 500 × 500")).unwrap_or_else(|| panic!("{list}"));
    let n = stacked["layout"].as_u64().unwrap();
    let r = call(&mut s, "remnant", None, json!({"mode": "drops", "layout": n}));
    assert!(r["message"].as_str().unwrap().contains("8 × 500 × 500"), "{r}");
    // Eight remnants, each 500 × 500 (one row short by the shared cut).
    let st = call(&mut s, "stock-book", None, json!({"mode": "status"}));
    let rows = st["data"]["would_store_remnants"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 8, "{st}");
    // The LC5 set passes its read-back: the cross cuts stop on the cut between the rows.
    let out = d.join("cnc");
    let e = call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    assert!(e["files"].as_array().unwrap().iter().any(|f| f.as_str().unwrap().ends_with(".zip")), "{e}");
    assert!(err(&mut s, "remnant", json!({"mode": "drops", "layout": 99})).contains("give 1 to"));
    assert!(err(&mut s, "remnant", json!({"mode": "drops", "sizes": "4000x2000"})).contains("No standard drop fits"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_omax_waterjet_gets_omax_path_files() {
    // OM1–OM3: a machine set to OMAX output writes one .omx per sheet, which
    // read back cuts what the plan cuts; a later G-code export removes it (EXP1).
    let d = dir("omax_files");
    let m = crate::settings::Machine { name: "Demo OMAX waterjet".into(), output: crate::settings::Output::Omax, kind: crate::machine::MachineKind::Waterjet, ..Default::default() };
    let cfg = shop_settings(&d.join("Lantek"), "# Demo waterjet\n", vec![m]);
    let mut s = squares_job(&d, cfg);
    let _m = apply_machine(&mut s);
    s.ctx.post = crate::engine::load_post(&s.ctx.cfg.machine());
    let text = call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().unwrap().to_string();
    assert!(text.starts_with("This is an OMAX (.OMX) file."), "{text}");
    let recs = crate::omax::read(&text);
    let (len, pierces) = crate::omax::cut_and_pierces(&recs);
    // Four squares: four pierces, 1600 mm of sides plus their leads, each
    // side with its kerf on the scrap side, and the file ends at quality 0.
    assert_eq!(pierces, 4, "{text}");
    assert!(len > 1600.0 && len < 1700.0, "{len}");
    assert!(recs.iter().filter(|r| (1..=5).contains(&r.q)).all(|r| r.side == 1 || r.side == 2), "{text}");
    assert_eq!(recs.last().map(|r| r.q), Some(0));
    let info = call(&mut s, "info", None, json!({}));
    assert_eq!(info["data"]["machine"]["output"], "OMAX waterjet (.omx)");
    let out = d.join("out");
    call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    let omx = out.join("squares").join("SQUARESX1.omx");
    assert!(omx.is_file());
    assert_eq!(crate::omax::read(&std::fs::read_to_string(&omx).unwrap()).len(), recs.len());
    s.ctx.cfg.machines[0].output = crate::settings::Output::Iso;
    s.ctx.post = crate::engine::load_post(&s.ctx.cfg.machine());
    call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    assert!(!omx.exists() && out.join("squares").join("SQUARESX1.CNC").is_file());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agent_reads_the_posts_and_a_post_this_version_lacks_writes_nothing() {
    // PO1–PO5 as an agent calls them: `posts` lists each post, whether it
    // is on and the machines on it; a machine saved by a newer version with
    // a post this one doesn't have is listed apart, and writes nothing.
    let d = dir("posts");
    let fiber = crate::settings::Machine { name: "Demo fiber".into(), unknown_post: "bystar".into(), ..Default::default() };
    let lc5 = crate::settings::Machine { name: "Demo LC5".into(), output: crate::settings::Output::BlmSiemens, ..Default::default() };
    let mut cfg = shop_settings(&d.join("Lantek"), "# Demo laser\n", vec![fiber, lc5]);
    crate::engine::posts::set_on(&mut cfg, "omax", false).unwrap();
    let mut s = squares_job(&d, cfg);
    let r = call(&mut s, "posts", None, json!({}));
    let posts = r["data"]["posts"].as_array().unwrap();
    assert_eq!(posts.iter().map(|p| p["post"].as_str().unwrap()).collect::<Vec<_>>(), ["iso", "blm", "omax"]);
    assert_eq!((posts[0]["on"].clone(), posts[0]["machines"].clone()), (json!(true), json!([])));
    assert_eq!((posts[1]["on"].clone(), posts[1]["machines"].clone()), (json!(true), json!(["Demo LC5"])));
    assert_eq!((posts[2]["on"].clone(), posts[2]["new"].clone()), (json!(false), json!(false)));
    assert_eq!(r["data"]["unknown_posts"], json!([{"post": "bystar", "machines": ["Demo fiber"]}]));
    let text = r["message"].as_str().unwrap();
    assert!(text.lines().next().unwrap().starts_with("POST") && text.lines().any(|l| l.starts_with("blm") && l.contains("BLM LC5") && l.ends_with("Demo LC5")), "{text}");
    let m = call(&mut s, "machines", None, json!({}));
    assert_eq!((m["data"]["machines"][0]["output"].clone(), m["data"]["machines"][1]["post"].clone()), (json!("bystar"), json!("BLM LC5")));
    // Its programs are refused, never written with another post.
    let _m = apply_machine(&mut s);
    s.ctx.post = crate::engine::load_post(&s.ctx.cfg.machine());
    let out = d.join("out");
    let why = err(&mut s, "export", json!({"dir": out.to_str().unwrap()}));
    assert!(why.contains("\"bystar\"") && why.contains("Nothing was written") && why.contains("Settings → Machines"), "{why}");
    assert!(err(&mut s, "program", json!({"sheet": 1})).contains("doesn't have"));
    assert!(!out.join("squares").exists());
    // Another post picked for it: written again.
    s.ctx.cfg.machines[0].unknown_post.clear();
    s.ctx.post = crate::engine::load_post(&s.ctx.cfg.machine());
    call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    assert!(out.join("squares").join("SQUARESX1.CNC").is_file());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_post_file_that_cant_be_read_stops_the_program_and_the_export() {
    // EXP2: a machine whose post library can't be read (moved, or the shop
    // folder out of reach) writes nothing, rather than the built-in form;
    // the job's earlier programs stay. Once the file is back, the next call
    // reads it without restarting.
    let d = dir("post_missing");
    let cff = d.join("DEMO.CFF");
    let m = crate::settings::Machine { name: "Demo laser".into(), post_lib: cff.to_string_lossy().into(), ..Default::default() };
    let cfg = shop_settings(&d.join("Lantek"), "# Demo laser\n", vec![m]);
    let mut s = squares_job(&d, cfg);
    let _m = apply_machine(&mut s);
    std::fs::write(&cff, "A014 \".TXT\"\n").unwrap();
    s.ctx.post = crate::engine::load_post(&s.ctx.cfg.machine());
    assert!(s.ctx.post.missing.is_empty());
    let out = d.join("out");
    call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    let old = out.join("squares").join("SQUARESX1.TXT");
    assert!(old.is_file());
    // The file goes: nothing is written, and the old program stays.
    std::fs::remove_file(&cff).unwrap();
    s.ctx.post = crate::engine::load_post(&s.ctx.cfg.machine());
    assert_eq!(s.ctx.post.missing, vec![cff.to_string_lossy().to_string()]);
    let why = err(&mut s, "export", json!({"dir": out.to_str().unwrap()}));
    assert!(why.contains("DEMO.CFF") && why.contains("can't be read") && why.contains("Nothing was written"), "{why}");
    assert!(err(&mut s, "program", json!({"sheet": 1})).contains("can't be read"));
    assert!(old.is_file() && !out.join("squares").join("SQUARESX1.CNC").exists());
    // It comes back: the next export reads it.
    std::fs::write(&cff, "A014 \".TXT\"\n").unwrap();
    let e = call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    assert!(e["files"].as_array().unwrap().iter().any(|f| f.as_str().unwrap().ends_with("SQUARESX1.TXT")), "{e}");
    // An LC5's BLM post files count too; an empty path is the built-in values.
    let lc5 = crate::settings::Machine { output: crate::settings::Output::BlmSiemens, blm_ps1: d.join("NONE.PS1").to_string_lossy().into(), ..Default::default() };
    assert_eq!(crate::engine::unreadable_post_files(&lc5).len(), 1);
    assert!(crate::engine::unreadable_post_files(&crate::settings::Machine::default()).is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agent_names_the_machine_for_one_export_and_the_settings_stay() {
    // AG4: export and program write for the machine named (number or name,
    // any case) for this call only; the settings and the job don't change.
    use crate::machine::MachineKind;
    let d = dir("call_machine");
    let mach = |name: &str, output, kind| crate::settings::Machine { name: name.into(), output, kind, ..Default::default() };
    let machines = vec![
        mach("Demo laser", crate::settings::Output::Iso, MachineKind::Laser),
        mach("Demo LC5", crate::settings::Output::BlmSiemens, MachineKind::Laser),
        mach("Demo waterjet", crate::settings::Output::Omax, MachineKind::Waterjet),
    ];
    let cfg = shop_settings(&d.join("Lantek"), "# Demo laser\n", machines);
    let mut s = squares_job(&d, cfg);
    let _m = apply_machine(&mut s);
    s.ctx.post = crate::engine::load_post(&s.ctx.cfg.machine());
    call(&mut s, "leads", None, json!({"mode": "machine"}));
    let (cfg, post, blm, tech) = (s.ctx.cfg.clone(), s.ctx.post.clone(), s.ctx.blm.clone(), crate::ct1::active());
    let out = d.join("out");
    let files = |e: &Value| e["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_string()).collect::<Vec<_>>();
    // Machine 2 is the LC5: its program sets, not G-code.
    let e = call(&mut s, "export", None, json!({"dir": out.to_str().unwrap(), "machine": 2}));
    assert!(files(&e).iter().any(|f| f.ends_with(".zip")), "{e}");
    assert!(!out.join("squares").join("SQUARESX1.CNC").exists(), "{e}");
    assert!(e["message"].as_str().unwrap().contains("machine 2 (Demo LC5"), "{e}");
    let text = call(&mut s, "program", None, json!({"sheet": 1, "machine": "demo lc5"}))["data"].as_str().unwrap().to_string();
    assert!(text.starts_with("; BLM LC5 set"), "{text}");
    // The settings, the session's machine and its technology are as before.
    assert_eq!(s.ctx.cfg, cfg);
    assert_eq!((&s.ctx.post, &s.ctx.blm), (&post, &blm));
    assert_eq!(crate::ct1::active(), tech);
    assert_eq!(call(&mut s, "machines", None, json!({}))["data"]["active"], json!(1));
    // Without machine: the active one's G-code again.
    let e = call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    assert!(out.join("squares").join("SQUARESX1.CNC").is_file(), "{e}");
    assert!(!files(&e).iter().any(|f| f.ends_with(".zip")), "{e}");
    // An unknown machine is refused with the machines there are.
    for bad in [json!(9), json!("Nope"), json!(0)] {
        let e = err(&mut s, "export", json!({"dir": out.to_str().unwrap(), "machine": bad}));
        assert!(e.contains("no machine") && e.contains("1 Demo laser") && e.contains("3 Demo waterjet"), "{e}");
    }
    // A machine for another process: refused, saying how to set the job to it.
    let e = err(&mut s, "program", json!({"machine": "Demo waterjet"}));
    assert!(e.contains("set-sheet machine=waterjet") && e.contains("1 Demo laser (laser, iso), 2 Demo LC5 (laser, blm)."), "{e}");
    assert_eq!(call(&mut s, "info", None, json!({}))["data"]["sheet"]["machine"], json!(MachineKind::Laser.label()));
    assert_eq!(s.ctx.cfg, cfg);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agent_exports_the_same_sheets_for_a_second_machine_into_its_own_folder() {
    // EXP3–EXP6: one machine busy, another of the same process takes the
    // same sheets, each into its own programs folder; one that can't take the
    // nest as it is says why and gets nothing; the job's programs never stay
    // behind in a folder this export didn't write.
    use crate::machine::MachineKind;
    use crate::settings::Output;
    let d = dir("overflow");
    let folder = |n: &str| d.join(n).to_string_lossy().into_owned();
    let mach = |name: &str, output, kind, programs: &str| crate::settings::Machine { name: name.into(), output, kind, programs_dir: if programs.is_empty() { String::new() } else { folder(programs) }, ..Default::default() };
    // Machine 5 has its own technology file: a part gap far wider than the
    // squares are apart. Machine 6's has a table for stainless steel only.
    std::fs::create_dir_all(d.join("posts")).unwrap();
    for (n, ct1) in [("L2", "# Demo laser 2\nB056 6.0\n"), ("WIDE", "# Demo wide\nB056 800\n"), ("STAINLESS", "# Demo stainless\nZ000 \"##MATEXP0100##\"\nZ001 0.4\nZ002 20.1\nZ006 9\nZ999 0\n")] {
        std::fs::write(d.join("posts").join(format!("{n}.CFF")), "").unwrap();
        std::fs::write(d.join("posts").join(format!("{n}.CT1")), ct1).unwrap();
    }
    let with_post = |mut m: crate::settings::Machine, n: &str| {
        m.post_lib = d.join("posts").join(format!("{n}.CFF")).to_string_lossy().into_owned();
        m
    };
    let machines = vec![
        mach("Demo laser", Output::Iso, MachineKind::Laser, "m1"),
        mach("Demo LC5", Output::BlmSiemens, MachineKind::Laser, "m2"),
        mach("Demo waterjet", Output::Omax, MachineKind::Waterjet, "m3"),
        with_post(mach("Demo laser 2", Output::Iso, MachineKind::Laser, ""), "L2"),
        with_post(mach("Demo wide", Output::Iso, MachineKind::Laser, "m5"), "WIDE"),
        with_post(mach("Demo stainless", Output::Iso, MachineKind::Laser, "m6"), "STAINLESS"),
        // No technology file of its own: the LC5's in the Lantek folder isn't its.
        mach("Demo laser 7", Output::Iso, MachineKind::Laser, "m7"),
    ];
    let mut cfg = shop_settings(&d.join("Lantek"), "# Demo laser\nB056 6.0\n", machines);
    cfg.export_dir = folder("shared");
    let mut s = squares_job(&d, cfg);
    let _m = apply_machine(&mut s);
    s.ctx.post = crate::engine::load_post(&s.ctx.cfg.machine());
    call(&mut s, "leads", None, json!({"mode": "machine"}));
    let (cfg, tech) = (s.ctx.cfg.clone(), crate::ct1::active());
    let job_in = |n: &str| d.join(n).join("squares");
    // The laser in use and the LC5, each into its own folder, each in its format.
    let e = call(&mut s, "export", None, json!({"machines": "1, Demo LC5"}));
    let m = e["message"].as_str().unwrap();
    assert!(job_in("m1").join("SQUARESX1.CNC").is_file(), "{e}");
    assert!(std::fs::read_dir(job_in("m2")).unwrap().flatten().any(|f| f.path().extension().is_some_and(|x| x == "zip")), "{e}");
    assert!(!job_in("m2").join("SQUARESX1.CNC").exists() && !job_in("shared").exists(), "{e}");
    assert!(m.contains("Written for 2 of 2") && m.contains("cut each sheet on one machine only"), "{m}");
    assert_eq!(e["data"].as_array().unwrap().iter().map(|r| r["written"].as_bool().unwrap()).collect::<Vec<_>>(), [true, true]);
    // The settings and the machine in use (its technology) are as before.
    assert_eq!(s.ctx.cfg, cfg);
    assert_eq!(crate::ct1::active(), tech);
    // A waterjet, a part gap the nest doesn't keep, no table for the material:
    // each says why and gets nothing; the laser is still written, and the
    // LC5's programs from the export before go, so no sheet is cut twice.
    let e = call(&mut s, "export", None, json!({"machines": [1, 3, 5, 6, 7]}));
    let m = e["message"].as_str().unwrap();
    assert!(m.contains("Written for 1 of 5") && m.contains("NOT written for Demo waterjet"), "{m}");
    let why = |k: usize| e["data"][k]["why"].as_str().unwrap().to_string();
    assert!(why(1).contains("waterjet machine and this job is set for laser") && why(1).contains("MAC-109"), "{e}");
    assert!(why(2).contains("part gap 800 mm") && why(2).contains("nest the job for it"), "{e}");
    assert!(why(3).contains("no table for Mild steel 3 mm"), "{e}");
    assert!(why(4).contains("no technology file of its own"), "{e}");
    // A machine's own programs folder that can't be reached isn't taken as
    // empty: it is named, to be checked by hand.
    assert!(m.contains("Demo laser 7's folder") && m.contains("can't be reached"), "{m}");
    for n in ["m3", "m5", "m6", "m7"] {
        assert!(!job_in(n).exists(), "{n}: {e}");
    }
    assert!(m.contains("Removed this job's 2 earlier program file(s) from Demo LC5's folder"), "{m}");
    // Left: the parts report and the job's name (EXP8).
    assert!(std::fs::read_dir(job_in("m2")).unwrap().flatten().all(|f| f.path().extension().is_none_or(|x| x == "csv") || f.file_name() == JOB_MARKER), "{e}");
    assert!(!m.contains("one machine only"), "only one machine has them: {m}");
    // Two machines that would share a folder are refused before anything is
    // written, whatever the folder's slashes and case.
    s.ctx.cfg.machines[3].programs_dir = format!("{}/M1/", d.display());
    let e = err(&mut s, "export", json!({"machines": "1,4"}));
    assert!(e.contains("Demo laser and Demo laser 2 would both write into") && e.contains("Nothing was written"), "{e}");
    s.ctx.cfg.machines[3].programs_dir.clear();
    // One folder for several machines, machine and machines together, and
    // none of them able to: refused.
    assert!(err(&mut s, "export", json!({"machines": "1,2", "dir": folder("out")})).contains("Leave dir out"));
    assert!(err(&mut s, "export", json!({"machines": "2", "machine": 1})).contains("not both"));
    let e = err(&mut s, "export", json!({"machines": "3"}));
    assert!(e.starts_with("Nothing was written.") && e.contains("waterjet"), "{e}");
    // The machine in use too must do the job's process.
    s.ctx.cfg.active_machine = 2;
    let e = err(&mut s, "export", json!({"machines": "3"}));
    assert!(e.contains("waterjet machine and this job is set for laser"), "{e}");
    s.ctx.cfg.active_machine = 0;
    assert!(err(&mut s, "export", json!({"machines": "9"})).contains("no machine '9'"));
    // A plain export goes into the machine in use's own folder (EXP3), and
    // the second laser, with no folder of its own, writes into the export folder.
    call(&mut s, "export", None, json!({"machines": "4"}));
    assert!(job_in("shared").join("SQUARESX1.CNC").is_file());
    // A machine whose post file can't be read keeps its programs (EXP2):
    // its folder is named to be checked, nothing there is removed.
    let post = std::mem::take(&mut s.ctx.cfg.machines[3].post_lib);
    s.ctx.cfg.machines[3].post_lib = d.join("posts").join("GONE.CFF").to_string_lossy().into_owned();
    let e = call(&mut s, "export", None, json!({}));
    assert!(job_in("shared").join("SQUARESX1.CNC").is_file(), "{e}");
    assert!(e["message"].as_str().unwrap().contains("GONE.CFF can't be read"), "{e}");
    s.ctx.cfg.machines[3].post_lib = post;
    let e = call(&mut s, "export", None, json!({}));
    assert!(job_in("m1").join("SQUARESX1.CNC").is_file(), "{e}");
    assert!(!job_in("shared").join("SQUARESX1.CNC").exists(), "EXP6: {e}");
    assert_eq!(s.ctx.cfg, cfg);
    // What the LC5's writer would refuse (micro-joints with leads, BL39)
    // shows before export, as the review's reason, not only when writing.
    call(&mut s, "tech-set", None, json!({"joint_type": "leads", "joint_lead": 2}));
    call(&mut s, "joints", None, json!({"mode": "auto", "every": 50}));
    let j = jobfile::load(&d.join("squares.snjob")).unwrap();
    let why = crate::engine::overflow::check(&s.ctx.cfg, 1, crate::engine::overflow::JobRef::of(&j)).unwrap_err();
    assert!(why.contains("micro-joints"), "{why}");
    assert!(crate::engine::overflow::check(&s.ctx.cfg, 3, crate::engine::overflow::JobRef::of(&j)).is_ok(), "the G-code laser takes it");
    assert_eq!(crate::ct1::active(), tech);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agent_turns_a_part_to_the_grain_and_the_nest_never_turns_it_across() {
    // GR1–GR5 through the operations: the sheet's grain runs along X.
    let d = dir("grain");
    let job = d.join("grain.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1500, "h": 1000, "margin": 10, "gap": 5}));
    // A bracket drawn standing up: its bend must run across the grain, so its
    // length goes along the sheet's X once it is turned.
    call(&mut s, "add-shape", None, json!({"shape": "l-bracket", "w": 120, "h": 400, "qty": 6, "name": "DEMO-001"}));
    let info = call(&mut s, "part-info", None, json!({"part": 1}));
    assert_eq!(info["data"]["rotations"]["grain"], "free", "{info}");
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let r = call(&mut s, "turn-part", None, json!({"part": 1, "by": -90}));
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("400 × 120") && m.contains("kept to the grain") && m.contains("nest again"), "{m}");
    let info = call(&mut s, "part-info", None, json!({"part": 1}));
    assert_eq!((info["data"]["w"].as_f64(), info["data"]["h"].as_f64(), info["data"]["rotations"]["grain"].as_str()), (Some(400.0), Some(120.0), Some("grain")), "{info}");
    let warn = call(&mut s, "info", None, json!({}));
    assert!(warn.to_string().contains("nest again"), "the old nest is out of date: {warn}");
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    let placed: Vec<_> = j.sheets.iter().flatten().collect();
    assert_eq!(placed.len(), 6);
    assert!(placed.iter().all(|p| p.spin.is_none() && p.turns % 2 == 0 && (p.w - 400.0).abs() < 1e-6), "only 0° or 180°: {placed:?}");
    // A hand turn on the sheet keeps to the grain too: the next allowed turn is 180°.
    call(&mut s, "rotate", None, json!({"sheet": 1, "item": 1}));
    let p = jobfile::load(Path::new(jp)).unwrap().sheets[0][0];
    assert_eq!(p.turns % 2, 0, "{p:?}");
    assert!(err(&mut s, "turn", json!({"item": 1, "angle": 30})).contains("grain"));
    // Fixed: 0° only; Free gives it every turn back.
    call(&mut s, "edit-part", None, json!({"part": 1, "grain": "fixed"}));
    let info = call(&mut s, "part-info", None, json!({"part": 1}));
    assert_eq!(info["data"]["rotations"]["grain"], "fixed");
    assert_eq!(info["data"]["rotations"]["plain"], json!([true, true, false, true]), "90° and 270° kept for Free: {info}");
    call(&mut s, "edit-part", None, json!({"part": 1, "grain": "free"}));
    let info = call(&mut s, "part-info", None, json!({"part": 1}));
    assert_eq!((info["data"]["rotations"]["grain"].as_str(), &info["data"]["rotations"]["plain"]), (Some("free"), &json!([true, true, true, true])));
    assert!(err(&mut s, "turn-part", json!({"part": 1, "by": 45})).contains("quarter turns"));
    assert!(err(&mut s, "edit-part", json!({"part": 1, "grain": "sideways"})).contains("free, grain or fixed"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_grain_lock_holds_for_a_copy_at_another_angle_and_through_a_mirror_change() {
    // GR1, GR2: a copy turned to 30° before the part was locked can't be
    // stepped on to 120°, and letting a Fixed part be mirrored keeps it fixed.
    let d = dir("grain_lock_holds");
    let job = d.join("g.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 1500, "h": 1000, "margin": 10, "gap": 5}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 40, "qty": 1, "name": "DEMO-001"}));
    call(&mut s, "place", None, json!({"part": 1, "x": 400, "y": 400}));
    call(&mut s, "turn", None, json!({"item": 1, "angle": 30}));
    call(&mut s, "edit-part", None, json!({"part": 1, "grain": "grain"}));
    assert!(err(&mut s, "rotate", json!({"sheet": 1, "item": 1})).contains("kept to the grain"));
    call(&mut s, "edit-part", None, json!({"part": 1, "grain": "fixed"}));
    call(&mut s, "edit-part", None, json!({"part": 1, "mirror": true}));
    let info = call(&mut s, "part-info", None, json!({"part": 1}));
    assert_eq!(info["data"]["rotations"]["grain"], "fixed", "{info}");
    assert_eq!(info["data"]["rotations"]["mirrored"][2], false, "{info}");
    let _ = std::fs::remove_dir_all(&d);
}

/// The operations the other tests don't reach, run the way an agent would.
#[test]
fn an_agent_reads_the_choices_sets_loops_draws_a_cut_line_and_saves_a_part_as_dxf() {
    let d = dir("cutline_loops");
    let job = d.join("loops.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    let cat = call(&mut s, "catalog", None, json!({}));
    assert!(cat["data"]["shapes"].as_array().is_some_and(|a| !a.is_empty()), "{cat}");
    assert!(cat["data"]["materials"].as_array().is_some_and(|a| !a.is_empty()), "{cat}");

    call(&mut s, "new", Some(jp), json!({"w": 1500, "h": 1000}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 120, "qty": 2}));
    call(&mut s, "nest", None, json!({"stock": "off"}));

    // Loops on with their size, then off again.
    call(&mut s, "loops", None, json!({"on": true, "size": 3}));
    let t = jobfile::load(&job).unwrap().parts[0].tech.unwrap();
    assert!(t.loops && t.loop_size == 3.0, "loops {} size {}", t.loops, t.loop_size);
    call(&mut s, "loops", None, json!({"on": false}));
    assert!(!jobfile::load(&job).unwrap().parts[0].tech.unwrap().loops);

    // A path from the bottom edge to the top edge past the parts is a remnant line.
    let r = call(&mut s, "cut-line", None, json!({"sheet": 1, "points": "1400,0;1400,1000"}));
    assert!(r["message"].as_str().unwrap().contains("Remnant line"), "{r}");
    assert_eq!(call(&mut s, "info", None, json!({}))["data"]["sheets"][0]["cut_lines"], 1);
    assert!(err(&mut s, "cut-line", json!({"sheet": 1, "delete": 2})).contains("1 cut line"));
    call(&mut s, "cut-line", None, json!({"sheet": 1, "delete": 1}));
    assert_eq!(call(&mut s, "info", None, json!({}))["data"]["sheets"][0]["cut_lines"], 0);

    // A part saved as a drawing comes back in as the same size.
    let dxf = d.join("out").join("rect.dxf");
    let r = call(&mut s, "export-part-dxf", None, json!({"part": 1, "out": dxf.to_str().unwrap()}));
    assert_eq!(r["files"][0].as_str().map(Path::new), Some(dxf.as_path()), "{r}");
    let layers = call(&mut s, "drawing-layers", None, json!({"path": dxf.to_str().unwrap()}));
    let size = &layers["data"]["sizes"][0];
    assert!((size["w"].as_f64().unwrap() - 300.0).abs() < 0.01 && (size["h"].as_f64().unwrap() - 120.0).abs() < 0.01, "{layers}");
    let _ = std::fs::remove_dir_all(&d);
}

/// Every operation is run at least once above, through `Session::call` like
/// an agent: a new operation needs a test here before it counts as done.
#[test]
fn every_operation_is_tested_like_an_agent_calls_it() {
    let src = include_str!("tests.rs");
    let untested: Vec<&str> = ops::OPS
        .iter()
        .map(|o| o.name)
        .filter(|n| !src.contains(&format!("call(&mut s, \"{n}\"")) && !src.contains(&format!("err(&mut s, \"{n}\"")) && !src.contains(&format!("s.call(\"{n}\"")))
        .collect();
    assert!(untested.is_empty(), "Operations with no test in engine/tests.rs — add one that runs each through call(&mut s, \"<op>\", …): {untested:?}");
}

// ---------------------------------------------------------------------------
// The shop (spec #178): starting a shop in the Library's folder, the PCs in
// it, and who is its admin PC (SH1–SH8).
// ---------------------------------------------------------------------------

/// Every file under `dir` and its bytes, by its path inside `dir`.
fn files_under(dir: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    let mut out = std::collections::BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else {
                out.insert(p.strip_prefix(dir).unwrap().display().to_string(), std::fs::read(&p).unwrap());
            }
        }
    }
    out
}

/// A test Library with a saved job, a library part and stock in it, as a
/// PC that has used it for a while has.
fn used_library(d: &Path, who: Who, clock: &Clock) -> Session {
    let mut ctx = stock_ctx(d);
    ctx.who = who;
    ctx.clock = clock.clone();
    let mut s = Session::new(ctx);
    let jp = d.join("DEMO-001 frames.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 2, "name": "DEMO-P1"}));
    call(&mut s, "library", None, json!({"mode": "save-job"}));
    call(&mut s, "library", None, json!({"mode": "save-part", "folder": "Acme"}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "S1", "w": 1500, "h": 750, "thickness": 3, "qty": 2}));
    s
}

/// SH1, SH2: starting a shop on a Library that already holds jobs, library
/// parts and stock adds the shop file and its Shop, Updates and Backups
/// folders in that folder, and leaves every file already there as it was.
#[test]
fn starting_a_shop_on_a_used_library_adds_the_shop_and_moves_nothing() {
    let d = dir("shop_start");
    let clock = Clock::at(1_794_216_000); // 2026-11-09 09:20 UTC
    let mut s = used_library(&d, Who::new("sam", "PC-A").as_agent(), &clock);
    let lib = s.ctx.library_dir.clone();
    let before = files_under(&lib);
    assert!(before.keys().any(|k| k.starts_with("Jobs")) && before.keys().any(|k| k.starts_with("Products")) && before.keys().any(|k| k.starts_with("Sheets")), "{:?}", before.keys());
    let r = call(&mut s, "setup", None, json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("Acme") && m.contains(&lib.display().to_string()) && m.contains("PC-A"), "{m}");
    let after = files_under(&lib);
    for (k, bytes) in &before {
        assert_eq!(after.get(k), Some(bytes), "{k} changed or went when the shop was started");
    }
    for f in ["Shop", "Updates", "Backups"] {
        assert!(lib.join(f).is_dir(), "no {f} folder");
    }
    // Only the shop's own files are new: the shop file and this PC's record.
    let new: Vec<&String> = after.keys().filter(|k| !before.contains_key(*k)).collect();
    assert!(new.iter().all(|k| k.as_str() == crate::shop::FILE || k.starts_with("Shop")), "{new:?}");
    // The shop says what it is.
    let st = call(&mut s, "shop", None, json!({"mode": "status"}));
    assert_eq!(st["data"]["name"], "Acme", "{st}");
    assert_eq!(st["data"]["folder"], lib.display().to_string(), "{st}");
    assert_eq!(st["data"]["admin_pc"], "PC-A", "{st}");
    assert_eq!(st["data"]["shop_settings"], "only on the admin PC", "{st}");
    let _ = std::fs::remove_dir_all(&d);
}

/// SH18, SH19: `app-folders` lists every folder the program keeps for this
/// PC, with what each holds and whether it is there yet, the shop's own
/// folders once the Library is a shop, each machine's programs folder, and
/// where each machine's post files are. Asking makes nothing.
#[test]
fn app_folders_lists_each_folder_and_where_each_post_file_is() {
    let d = dir("app_folders");
    let clock = Clock::at(1_794_216_000); // 2026-11-09 09:20 UTC
    let mut s = used_library(&d, Who::new("sam", "PC-A").as_agent(), &clock);
    let lib = s.ctx.library_dir.clone();
    let post = d.join("Laser01.CFF");
    std::fs::write(&post, "; made-up post\n").unwrap();
    s.ctx.cfg.export_dir = d.join("Programs").display().to_string();
    s.ctx.cfg.machines = vec![
        settings::Machine { name: "Laser 01".into(), post_lib: post.display().to_string(), ..Default::default() },
        settings::Machine { name: "LC5".into(), output: settings::Output::BlmSiemens, blm_ps1: d.join("gone.PS1").display().to_string(), ..Default::default() },
    ];
    let before = files_under(&lib);
    let r = call(&mut s, "app-folders", None, json!({}));
    let folder = |r: &Value, name: &str| r["data"]["folders"].as_array().unwrap().iter().find(|f| f["name"] == name).cloned();
    for name in ["Jobs", "Products", "Sheets", "Holds", "Feedback", "Backups", "Settings"] {
        assert!(folder(&r, name).is_some(), "{name} isn't listed: {r}");
    }
    assert!(folder(&r, "Shop").is_none() && folder(&r, "Updates").is_none(), "a Library that is no shop has no shop folders: {r}");
    let jobs = folder(&r, "Jobs").unwrap();
    assert_eq!((jobs["area"].as_str(), jobs["there"].as_bool()), (Some("library"), Some(true)), "{jobs}");
    assert!(jobs["holds"].as_str().unwrap().contains("jobs") && !jobs["made"].as_str().unwrap().is_empty(), "{jobs}");
    // Where programs go: the export folder, not made by asking.
    let progs: Vec<&Value> = r["data"]["folders"].as_array().unwrap().iter().filter(|f| f["area"] == "programs").collect();
    assert_eq!(progs.len(), 1, "{r}");
    assert_eq!(progs[0]["path"], d.join("Programs").display().to_string());
    assert_eq!(progs[0]["there"], false);
    // SH18: where each post file is.
    let posts = |k: usize| r["data"]["machines"][k]["post_files"].as_array().unwrap().iter().map(|p| p["where"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(posts(0), ["this_pc"]);
    assert_eq!(posts(1), ["missing", "built_in"]);
    assert!(r["message"].as_str().unwrap().contains("Machine 2 LC5"), "{}", r["message"]);
    assert_eq!(files_under(&lib), before, "asking changed the Library");
    assert!(!d.join("Programs").exists());
    // A shop: its own folders are in the shop folder.
    call(&mut s, "setup", None, json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
    let r = call(&mut s, "app-folders", None, json!({}));
    assert_eq!(r["data"]["shop"], true);
    for name in ["Shop", "Updates", "Backups"] {
        let f = folder(&r, name).unwrap_or_else(|| panic!("{name} isn't listed: {r}"));
        assert_eq!(f["path"], lib.join(name).display().to_string());
        assert_eq!(f["there"], true, "{f}");
    }
    assert!(r["message"].as_str().unwrap().contains("In the shop folder"), "{}", r["message"]);
    let _ = std::fs::remove_dir_all(&d);
}

/// SH4, SH5: two sessions acting as two PCs, on two versions, both record
/// themselves when they use the program, at the same time, and both show in
/// `shop status` with who, their version and when they were last seen.
#[test]
fn two_pcs_using_the_shop_at_once_both_show_with_their_version_and_last_seen() {
    let d = dir("shop_two_pcs");
    let clock = Clock::at(1_794_216_000); // 2026-11-09 09:20 UTC
    let mut a = used_library(&d, Who::new("sam", "PC-A").as_agent(), &clock);
    let lib = a.ctx.library_dir.clone();
    call(&mut a, "setup", None, json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
    clock.advance(std::time::Duration::from_secs(10 * 60));
    // PC-B, a version behind, and PC-A use the program at the same moment:
    // each asks for the shop's status, as an agent does, again and again.
    std::thread::scope(|t| {
        for (who, version) in [(Who::new("kim", "PC-B").as_agent(), "0.1.0"), (Who::new("sam", "PC-A").as_agent(), "0.2.0")] {
            let (lib, clock) = (&lib, &clock);
            t.spawn(move || {
                let mut ctx = stock_ctx_again(lib);
                ctx.who = who;
                ctx.clock = clock.clone();
                ctx.version = version.into();
                let mut s = Session::new(ctx);
                for _ in 0..10 {
                    let st = call(&mut s, "shop", None, json!({"mode": "status"}));
                    assert_eq!(st["data"]["this_pc_recorded"], true, "{st}");
                }
            });
        }
    });
    let mut ctx = stock_ctx_again(&lib);
    ctx.who = Who::new("lee", "PC-C").as_agent();
    ctx.clock = clock.clone();
    ctx.version = "0.3.0".into();
    let mut c = Session::new(ctx);
    let st = call(&mut c, "shop", None, json!({}));
    let pcs = st["data"]["pcs"].as_array().unwrap();
    let row = |pc: &str| pcs.iter().find(|p| p["pc"] == pc).cloned().unwrap_or_else(|| panic!("{pc} isn't listed: {st}"));
    assert_eq!(pcs.len(), 3, "{st}");
    let (pa, pb, pc) = (row("PC-A"), row("PC-B"), row("PC-C"));
    assert_eq!((pa["user"].as_str(), pa["version"].as_str(), pa["last_seen"].as_str(), pa["admin"].as_bool()), (Some("sam"), Some("0.2.0"), Some("2026-11-09 09:30"), Some(true)), "{pa}");
    assert_eq!((pb["user"].as_str(), pb["version"].as_str(), pb["last_seen"].as_str(), pb["admin"].as_bool()), (Some("kim"), Some("0.1.0"), Some("2026-11-09 09:30"), Some(false)), "{pb}");
    assert_eq!((pc["version"].as_str(), pc["this_pc"].as_bool()), (Some("0.3.0"), Some(true)), "{pc}");
    // Each PC wrote only its own record; no lock or temporary file is left.
    let left: Vec<String> = std::fs::read_dir(&lib).unwrap().chain(std::fs::read_dir(lib.join("Shop")).unwrap()).flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".tmp") || n.ends_with(".lock")).collect();
    assert!(left.is_empty(), "{left:?}");
    let _ = std::fs::remove_dir_all(&d);
}

/// SH7: an agent asking to change the admin PC is refused with the reason
/// and nothing changes; a person on another PC changes it in the window,
/// and the shop records who did it and when.
#[test]
fn only_a_person_changes_the_admin_pc_and_the_shop_records_who_and_when() {
    let d = dir("shop_admin");
    let clock = Clock::at(1_794_216_000); // 2026-11-09 09:20 UTC
    let mut s = used_library(&d, Who::new("sam", "PC-A").as_agent(), &clock);
    let lib = s.ctx.library_dir.clone();
    call(&mut s, "setup", None, json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
    let file = std::fs::read(lib.join(crate::shop::FILE)).unwrap();
    // An agent on PC-B asks.
    s.ctx.who = Who::new("kim", "PC-B").as_agent();
    let e = err(&mut s, "shop", json!({"mode": "admin"}));
    assert!(e.contains("refused for agents") && e.contains("Make this PC the admin PC") && e.contains("Nothing was changed"), "{e}");
    assert_eq!(std::fs::read(lib.join(crate::shop::FILE)).unwrap(), file, "a refused admin change changed the shop file");
    // The engine refuses an agent too, whoever calls it.
    let e = crate::engine::shop::make_admin(&lib, &Who::new("kim", "PC-B").as_agent(), &clock).unwrap_err();
    assert!(e.contains("refused for agents"), "{e}");
    // Kim does it in the window on PC-B, an hour later.
    clock.advance(std::time::Duration::from_secs(3600));
    crate::engine::shop::make_admin(&lib, &Who::new("kim", "PC-B"), &clock).unwrap();
    let st = call(&mut s, "shop", None, json!({"mode": "status"}));
    assert_eq!(st["data"]["admin_pc"], "PC-B", "{st}");
    assert_eq!(st["data"]["admin_set_by"], "kim on PC-B", "{st}");
    assert_eq!(st["data"]["admin_set_at"], "2026-11-09 10:20", "{st}");
    assert_eq!(st["data"]["admin_was"], "PC-A", "{st}");
    let _ = std::fs::remove_dir_all(&d);
}

/// SH8 (LB11): a shop folder that can't be reached says so and names it,
/// for status and for starting a shop, a Windows share path included; no
/// shop, Library or folder is made in its place.
#[test]
fn a_shop_folder_that_cant_be_reached_is_named_and_nothing_is_made() {
    let d = dir("shop_unreachable");
    let mut ctx = Ctx::builtin();
    let share = d.join("srv").join("Nesting");
    ctx.library_dir = share.clone();
    let mut s = Session::new(ctx);
    let e = err(&mut s, "shop", json!({"mode": "status"}));
    assert!(e.contains(&share.display().to_string()) && e.contains("can't be reached"), "{e}");
    // Not a \\server path: most likely a folder on this PC not made yet.
    let e = err(&mut s, "setup", json!({"start": share.to_str().unwrap(), "name": "Acme"}));
    assert!(e.contains(&share.display().to_string()) && e.contains("doesn't exist") && e.contains("check the network"), "{e}");
    assert!(!d.join("srv").exists(), "something was made in place of the share");
    // The shop's share as Windows names it, read on any system.
    s.ctx.library_dir = PathBuf::from(r"\\srv\Nesting");
    let e = err(&mut s, "shop", json!({}));
    assert!(e.contains(r"The Library on \\srv\Nesting can't be reached"), "{e}");
    let e = err(&mut s, "setup", json!({"start": r"\\srv\Nesting", "name": "Acme"}));
    assert!(e.contains(r"\\srv\Nesting can't be reached"), "{e}");
    assert!(!Path::new(r"\\srv\Nesting").exists());
    let _ = std::fs::remove_dir_all(&d);
}

/// SH1, SH8: what starting a shop refuses, each naming the folder and
/// leaving it as it was: no name, a folder that holds no Library, a folder
/// that is already a shop, and a folder this PC can't write to. A Library
/// that isn't a shop says so.
#[test]
fn starting_a_shop_refuses_what_it_cant_start_and_changes_nothing() {
    let d = dir("shop_refusals");
    let clock = Clock::at(1_794_216_000);
    let mut s = used_library(&d, Who::new("sam", "PC-A").as_agent(), &clock);
    let lib = s.ctx.library_dir.clone();
    let st = call(&mut s, "shop", None, json!({}));
    assert!(st["data"]["shop"].is_null() && st["message"].as_str().unwrap().contains("isn't a shop"), "{st}");
    let before = files_under(&lib);
    // No name.
    let e = err(&mut s, "setup", json!({"start": lib.to_str().unwrap(), "name": "  "}));
    assert!(e.contains("name"), "{e}");
    assert_eq!(files_under(&lib), before);
    // A folder with other files in it, but no Library.
    let other = d.join("Drawings");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("bracket.dxf"), "0\nEOF\n").unwrap();
    let e = err(&mut s, "setup", json!({"start": other.to_str().unwrap(), "name": "Acme"}));
    assert!(e.contains(&other.display().to_string()) && e.contains("holds no Library"), "{e}");
    assert_eq!(std::fs::read_dir(&other).unwrap().count(), 1, "something was made in a folder with no Library");
    // Started once; a second start (another PC, another name) is refused
    // and the shop stays as it was.
    call(&mut s, "setup", None, json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
    let shop = std::fs::read(lib.join(crate::shop::FILE)).unwrap();
    s.ctx.who = Who::new("kim", "PC-B").as_agent();
    let e = err(&mut s, "setup", json!({"start": lib.to_str().unwrap(), "name": "Other shop"}));
    assert!(e.contains("already the shop folder of Acme") && e.contains("PC-A"), "{e}");
    assert_eq!(std::fs::read(lib.join(crate::shop::FILE)).unwrap(), shop);
    // A Library this PC can only read.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let ro = d.join("ReadOnly");
        crate::library::create(&ro).unwrap();
        let ro_before = files_under(&ro);
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
        // (Someone allowed to write anyway, as root, can't play this PC.)
        if std::fs::write(ro.join("probe"), "").is_err() {
            let e = err(&mut s, "setup", json!({"start": ro.to_str().unwrap(), "name": "Acme"}));
            assert!(e.contains(&ro.display().to_string()) && e.contains("can't write"), "{e}");
            assert_eq!(files_under(&ro), ro_before, "a refused start left files behind");
        }
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Updates on a PC of its own (spec #178, UP11–UP14), against a made-up
// release list: tests never read GitHub.
// ---------------------------------------------------------------------------

/// A made-up release list in `d`.
fn fake_releases(d: &Path, list: Value) -> crate::updates::Source {
    let f = d.join("releases.json");
    std::fs::write(&f, list.to_string()).unwrap();
    crate::updates::Source::Fake(f)
}

/// UP12, UP13: a PC of its own on 0.4.0 is told of the newest newer release,
/// with what it changes in machine programs; a pre-release is never offered.
#[test]
fn an_agent_sees_the_newest_release_for_a_pc_of_its_own() {
    let d = dir("updates_offer");
    let mut ctx = stock_ctx(&d);
    ctx.version = "0.4.0".into();
    let notes = "Since v0.4.0: 2 changes.\n\n## Changes machine programs\n\nTest-cut before rolling this release out: these change the code that writes machine programs.\n\n- Arc leads on round holes aim at the centre (#177): app/src/leads.rs\n\n## Changes\n\n- Arc leads on round holes aim at the centre (#177)\n- Settings → Shop (#200)\n";
    ctx.releases = fake_releases(&d, json!([{"version": "0.4.1", "notes": ""}, {"version": "0.10.0", "notes": notes}, {"version": "0.11.0-rc1", "notes": ""}, {"version": "0.9.0", "notes": ""}]));
    let mut s = Session::new(ctx);
    let r = call(&mut s, "shop", None, json!({"mode": "updates"}));
    assert_eq!(r["data"]["this_version"], "0.4.0", "{r}");
    assert_eq!(r["data"]["newest"], "0.10.0", "{r}");
    assert_eq!(r["data"]["offer"]["version"], "0.10.0", "{r}");
    assert_eq!(r["data"]["offer"]["machine_changes"], json!(["Arc leads on round holes aim at the centre (#177): app/src/leads.rs"]), "{r}");
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("0.10.0") && m.contains("machine programs") && m.contains("A person installs it"), "{m}");
    // Nothing changed: a check only reads.
    assert_ne!(r["changed"], true, "{r}");
    // Up to date.
    s.ctx.version = "0.10.0".into();
    let r = call(&mut s, "shop", None, json!({"mode": "updates"}));
    assert_eq!(r["data"]["offer"], Value::Null, "{r}");
    assert!(r["message"].as_str().unwrap().contains("up to date"), "{r}");
    assert_eq!(r["data"]["this_version"], "0.10.0", "{r}");
    let _ = std::fs::remove_dir_all(&d);
}

/// UP11: no connection is said plainly, not as a refusal; a PC in a shop
/// never reads the public releases (ADR 0006).
#[test]
fn an_agent_checking_updates_offline_or_in_a_shop() {
    let d = dir("updates_offline");
    let mut ctx = stock_ctx(&d);
    ctx.version = "0.4.0".into();
    ctx.releases = crate::updates::Source::Fake(d.join("offline"));
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    let r = call(&mut s, "shop", None, json!({"mode": "updates"}));
    assert_eq!(r["data"]["checked"], false, "{r}");
    assert!(r["message"].as_str().unwrap().contains("Couldn't check for updates"), "{r}");
    call(&mut s, "setup", None, json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
    s.ctx.releases = fake_releases(&d, json!([{"version": "0.5.0"}]));
    let r = call(&mut s, "shop", None, json!({"mode": "updates"}));
    assert_eq!(r["data"]["shop"], "Acme", "{r}");
    assert_eq!(r["data"]["offer"], Value::Null, "{r}");
    assert!(r["message"].as_str().unwrap().contains("never from GitHub"), "{r}");
    let _ = std::fs::remove_dir_all(&d);
}

/// A session as `who` (an agent) in the shop folder `lib`, on `clock`.
fn shop_session(lib: &Path, who: Who, clock: &Clock) -> Session {
    let mut ctx = stock_ctx_again(lib);
    ctx.who = who;
    ctx.clock = clock.clone();
    Session::new(ctx)
}

/// SH2: a setup that loses the Library's write lock (it stalled, and another
/// PC took the lock over and started the shop with the folders this one
/// made) is refused and leaves those folders and the other PC's shop as they
/// are: it never takes away what another PC may be using.
#[test]
fn a_setup_that_loses_the_lock_leaves_the_folders_the_other_pc_started_the_shop_with() {
    let d = dir("shop_lost_lock");
    let clock = Clock::at(1_794_216_000);
    let mut s = used_library(&d, Who::new("sam", "PC-A").as_agent(), &clock);
    let lib = s.ctx.library_dir.clone();
    let other = lib.clone();
    crate::shared::hooks::set(move |step| {
        if step == "shop folders made" {
            // PC-B takes the lock over and starts its shop meanwhile.
            std::fs::write(other.join(crate::shared::LOCK_FILE), r#"{"user":"kim","pc":"PC-B","process":1,"since":0,"token":"PC-B-token"}"#).unwrap();
            std::fs::write(other.join(crate::shop::FILE), "PC-B's shop").unwrap();
        }
    });
    let e = s.call("setup", None, &json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
    crate::shared::hooks::clear();
    let e = e.err().expect("a setup that lost the lock was not refused");
    assert!(e.contains("No shop was started"), "{e}");
    for f in ["Shop", "Updates", "Backups"] {
        assert!(lib.join(f).is_dir(), "the setup that lost the lock took {f} away");
    }
    assert_eq!(std::fs::read_to_string(lib.join(crate::shop::FILE)).unwrap(), "PC-B's shop");
    assert!(std::fs::read_to_string(lib.join(crate::shared::LOCK_FILE)).unwrap().contains("PC-B-token"), "PC-B's lock was taken away");
    let _ = std::fs::remove_dir_all(&d);
}

/// SH2, SH8: a Library that goes away while a shop is being started (the
/// share drops after the lock was taken, before or after the folders were
/// made) is never made again: setup is refused, naming it, and no empty
/// folder appears in its place.
#[test]
fn a_library_that_goes_while_a_shop_is_started_is_never_made_again() {
    for step in ["shop locked", "shop folders made"] {
        let d = dir(&format!("shop_gone_{}", step.replace(' ', "_")));
        let clock = Clock::at(1_794_216_000);
        let mut s = used_library(&d, Who::new("sam", "PC-A").as_agent(), &clock);
        let lib = s.ctx.library_dir.clone();
        let (from, to) = (lib.clone(), d.join("moved"));
        crate::shared::hooks::set(move |at| {
            if at == step {
                std::fs::rename(&from, &to).unwrap();
            }
        });
        let r = s.call("setup", None, &json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
        crate::shared::hooks::clear();
        let e = r.err().unwrap_or_else(|| panic!("{step}: setup went ahead in a Library that went away"));
        assert!(e.contains(&lib.display().to_string()) && e.contains("can't be reached"), "{step}: {e}");
        assert!(!lib.exists(), "{step}: the Library folder was made again in its place");
        assert!(!d.join("moved").join(crate::shop::FILE).exists(), "{step}: a shop was started");
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// SH7: the window asked "PC-B in place of PC-A", but PC-C was made the
/// admin PC while the question was open: yes changes nothing and says who
/// the admin PC is now.
#[test]
fn confirming_an_admin_change_after_another_pc_took_it_changes_nothing() {
    let d = dir("shop_admin_race");
    let clock = Clock::at(1_794_216_000); // 2026-11-09 09:20 UTC
    let mut s = used_library(&d, Who::new("sam", "PC-A").as_agent(), &clock);
    let lib = s.ctx.library_dir.clone();
    call(&mut s, "setup", None, json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
    clock.advance(std::time::Duration::from_secs(600));
    crate::engine::shop::make_admin(&lib, &Who::new("lee", "PC-C"), &clock).unwrap();
    let e = crate::engine::shop::replace_admin(&lib, &Who::new("kim", "PC-B"), &clock, "PC-A").unwrap_err();
    assert!(e.contains("PC-C was made the admin PC of Acme by lee on PC-C") && e.contains("Nothing was changed"), "{e}");
    let st = call(&mut s, "shop", None, json!({}));
    assert_eq!(st["data"]["admin_pc"], "PC-C", "{st}");
    // Asked again, about PC-C, it goes ahead.
    crate::engine::shop::replace_admin(&lib, &Who::new("kim", "PC-B"), &clock, "PC-C").unwrap();
    let st = call(&mut s, "shop", None, json!({}));
    assert_eq!((st["data"]["admin_pc"].as_str(), st["data"]["admin_was"].as_str()), (Some("PC-B"), Some("PC-C")), "{st}");
    let _ = std::fs::remove_dir_all(&d);
}

/// SH4, SH6: a PC that can't add itself to the PCs list (its folder is
/// read-only for this PC) still sees the shop, told why it isn't listed;
/// a PCs list that can't be read is refused, naming its folder, never shown
/// as an empty list.
#[cfg(unix)]
#[test]
fn shop_status_shows_the_shop_when_this_pc_cant_be_added_and_never_an_empty_list_it_cant_read() {
    use std::os::unix::fs::PermissionsExt;
    let d = dir("shop_status_failures");
    let clock = Clock::at(1_794_216_000);
    let mut a = used_library(&d, Who::new("sam", "PC-A").as_agent(), &clock);
    let lib = a.ctx.library_dir.clone();
    call(&mut a, "setup", None, json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
    let pcs = lib.join(crate::shop::PCS);
    std::fs::set_permissions(&pcs, std::fs::Permissions::from_mode(0o555)).unwrap();
    // (Someone allowed to write anyway, as root, can't play this PC.)
    if std::fs::write(pcs.join("probe"), "").is_err() {
        let mut b = shop_session(&lib, Who::new("kim", "PC-B").as_agent(), &clock);
        let st = call(&mut b, "shop", None, json!({}));
        assert_eq!(st["data"]["name"], "Acme", "{st}");
        assert_eq!(st["data"]["this_pc_recorded"], false, "{st}");
        assert!(st["message"].as_str().unwrap().contains("PC-B couldn't be added to the shop's PCs list"), "{st}");
        assert!(st["data"]["pcs"].as_array().unwrap().iter().any(|p| p["pc"] == "PC-A"), "{st}");
        std::fs::set_permissions(&pcs, std::fs::Permissions::from_mode(0o000)).unwrap();
        let e = err(&mut b, "shop", json!({}));
        assert!(e.contains(&pcs.display().to_string()) && e.contains("can't be read"), "{e}");
    }
    std::fs::set_permissions(&pcs, std::fs::Permissions::from_mode(0o755)).unwrap();
    let _ = std::fs::remove_dir_all(&d);
}

/// SH1, SH4: when the PC starting a shop can't be added to its PCs list,
/// setup says so and the shop is started all the same; the PC adds itself
/// at its next go.
#[cfg(unix)]
#[test]
fn setup_says_when_the_admin_pc_cant_be_added_and_it_adds_itself_later() {
    use std::os::unix::fs::PermissionsExt;
    let d = dir("shop_admin_unrecorded");
    let clock = Clock::at(1_794_216_000);
    let mut s = used_library(&d, Who::new("sam", "PC-A").as_agent(), &clock);
    let lib = s.ctx.library_dir.clone();
    let pcs = lib.join(crate::shop::PCS);
    std::fs::create_dir(&pcs).unwrap();
    std::fs::set_permissions(&pcs, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(pcs.join("probe"), "").is_err() {
        let r = call(&mut s, "setup", None, json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
        assert!(r["message"].as_str().unwrap().contains("PC-A couldn't be added to the shop's PCs list"), "{r}");
        assert_eq!(r["data"]["this_pc_recorded"], false, "{r}");
        assert!(lib.join(crate::shop::FILE).is_file(), "the shop wasn't started");
        std::fs::set_permissions(&pcs, std::fs::Permissions::from_mode(0o755)).unwrap();
        let st = call(&mut s, "shop", None, json!({}));
        assert_eq!(st["data"]["this_pc_recorded"], true, "{st}");
        assert!(st["data"]["pcs"].as_array().unwrap().iter().any(|p| p["pc"] == "PC-A"), "{st}");
    }
    std::fs::set_permissions(&pcs, std::fs::Permissions::from_mode(0o755)).unwrap();
    let _ = std::fs::remove_dir_all(&d);
}

/// SH4: two PCs whose long names start alike each keep their own record.
#[test]
fn two_pcs_whose_long_names_start_alike_each_keep_their_record() {
    let d = dir("shop_long_names");
    let clock = Clock::at(1_794_216_000);
    let (one, two) = ("PROGRAMMING-STATION-IN-THE-NORTH-WORKSHOP-1", "PROGRAMMING-STATION-IN-THE-NORTH-WORKSHOP-2");
    let mut a = used_library(&d, Who::new("sam", one).as_agent(), &clock);
    let lib = a.ctx.library_dir.clone();
    call(&mut a, "setup", None, json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
    let mut b = shop_session(&lib, Who::new("kim", two).as_agent(), &clock);
    call(&mut b, "shop", None, json!({}));
    let st = call(&mut a, "shop", None, json!({}));
    let pcs: Vec<&str> = st["data"]["pcs"].as_array().unwrap().iter().map(|p| p["pc"].as_str().unwrap()).collect();
    assert_eq!(pcs, vec![one, two], "{st}");
    let _ = std::fs::remove_dir_all(&d);
}

/// SH5: a shop whose PCs list folder is missing (starting the shop made it,
/// so someone took it away or it can't be seen) says so, naming it, never
/// "no PCs".
#[test]
fn a_missing_pcs_list_folder_is_named_never_shown_as_no_pcs() {
    let d = dir("shop_pcs_missing");
    let clock = Clock::at(1_794_216_000);
    let mut s = used_library(&d, Who::new("sam", "PC-A").as_agent(), &clock);
    let lib = s.ctx.library_dir.clone();
    call(&mut s, "setup", None, json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
    let pcs = lib.join(crate::shop::PCS);
    std::fs::remove_dir_all(&pcs).unwrap();
    let e = crate::engine::shop::status(&lib).err().expect("a missing PCs list was shown as a list");
    assert!(e.contains(&pcs.display().to_string()) && e.contains("missing"), "{e}");
    // An agent whose PC can't add itself (so the folder isn't made again)
    // is told the same.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&lib, std::fs::Permissions::from_mode(0o555)).unwrap();
        if std::fs::write(lib.join("probe"), "").is_err() {
            let e = err(&mut s, "shop", json!({}));
            assert!(e.contains(&pcs.display().to_string()) && e.contains("missing"), "{e}");
        }
        std::fs::set_permissions(&lib, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// SH2 (LB2): the shop's writer puts nothing in the shop folder, and takes
/// nothing out of it, once the write lock isn't its own: no temporary file
/// is made when the lock was already lost, and one made before it was lost
/// is left where it is.
#[test]
fn the_shop_writer_touches_nothing_once_the_lock_is_lost() {
    let d = dir("shop_writer_lease");
    let lib = d.join("Nesting");
    crate::library::create(&lib).unwrap();
    let tmps = |lib: &Path| std::fs::read_dir(lib).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).count();
    let foreign = r#"{"user":"kim","pc":"PC-B","process":1,"since":0,"token":"PC-B-token"}"#;
    let target = lib.join(crate::shop::FILE);
    // Lost before the write.
    {
        let lock = crate::shared::WriteLock::take(&lib).unwrap();
        std::fs::write(lib.join(crate::shared::LOCK_FILE), foreign).unwrap();
        assert!(crate::shared::write_existing(&target, b"mine", &lock).is_err());
        assert_eq!(tmps(&lib), 0, "a temporary file was made without the lock");
        assert!(!target.exists());
    }
    std::fs::remove_file(lib.join(crate::shared::LOCK_FILE)).unwrap();
    // Lost after the temporary file was made, before it was renamed.
    {
        let lock = crate::shared::WriteLock::take(&lib).unwrap();
        // Taken over just after the check made before staging (the first
        // read of the lock), so the temporary file is made with the lock,
        // and the rename then finds it lost.
        let l = lib.join(crate::shared::LOCK_FILE);
        let mut reads = 0;
        crate::shared::hooks::set(move |step| {
            if step == "lock read" {
                reads += 1;
                if reads == 1 {
                    std::fs::write(&l, foreign).unwrap();
                }
            }
        });
        let r = crate::shared::write_existing(&target, b"mine", &lock);
        crate::shared::hooks::clear();
        assert!(r.is_err());
        assert_eq!(tmps(&lib), 1, "the temporary file was removed without the lock");
        assert!(!target.exists());
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// SH6: a shop started by another PC just after this PC looked (and found
/// none) is shown, but this PC isn't counted as added.
#[test]
fn a_shop_started_while_this_pc_looked_doesnt_count_it_as_added() {
    let d = dir("shop_started_meanwhile");
    let clock = Clock::at(1_794_216_000);
    let mut s = used_library(&d, Who::new("kim", "PC-B").as_agent(), &clock);
    let lib = s.ctx.library_dir.clone();
    let (l, c) = (lib.clone(), clock.clone());
    crate::shared::hooks::set(move |step| {
        if step == "pc recorded" {
            crate::engine::shop::start(&l, "Acme", &Who::new("sam", "PC-A"), &c, "0.1.0").unwrap();
        }
    });
    let st = s.call("shop", None, &json!({})).map(|r| r.json);
    crate::shared::hooks::clear();
    let st = st.unwrap();
    assert_eq!(st["data"]["name"], "Acme", "{st}");
    assert_eq!(st["data"]["this_pc_recorded"], false, "{st}");
    assert!(st["message"].as_str().unwrap().contains("PC-B wasn't added"), "{st}");
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Older never overwrites newer (spec #178, UP5–UP10): two sessions play two
// PCs on two versions of the program, in one shop.
// ---------------------------------------------------------------------------

/// A session on PC `pc`, running version `version`, on the Library `lib`.
fn pc_on(lib: &Path, pc: &str, version: &str, clock: &Clock) -> Session {
    let mut ctx = stock_ctx_again(lib);
    ctx.who = Who::new("sam", pc).as_agent();
    ctx.clock = clock.clone();
    ctx.version = version.into();
    Session::new(ctx)
}

/// A shop `Acme` started in a new Library under `d`, its shop version set
/// to `shop_version` as rolling a release out sets it.
fn shop_on(d: &Path, shop_version: &str, clock: &Clock) -> PathBuf {
    let lib = stock_ctx(d).library_dir;
    let mut a = pc_on(&lib, "PC-A", shop_version, clock);
    call(&mut a, "setup", None, json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
    let f = lib.join(crate::shop::FILE);
    let mut v: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    v[crate::shop::SHOP_VERSION] = json!(shop_version);
    std::fs::write(&f, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    lib
}

/// The program version a file records (UP5).
fn recorded(p: &Path) -> Option<String> {
    crate::shared::recorded_version(&std::fs::read(p).unwrap())
}

const UPDATE: &str = "Made by version 0.5.0. Update this PC: the shop is on 0.5.0.";

/// UP5, UP7, UP8, UP9: a job saved on PC-A (0.5.0, the shop's version) opens
/// read-only on PC-B (still 0.4.0): it can be read, but every change is
/// refused with the message, and its file is never written. PC-A goes on
/// saving it.
#[test]
fn a_job_saved_by_a_newer_version_opens_read_only_on_an_older_pc_and_is_never_saved_over() {
    let d = dir("version_job");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let jp = d.join("DEMO-001.snjob");
    let job = jp.to_str().unwrap();
    let mut a = pc_on(&lib, "PC-A", "0.5.0", &clock);
    call(&mut a, "new", Some(job), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut a, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 2, "name": "DEMO-P1"}));
    call(&mut a, "nest", None, json!({"stock": "off"}));
    assert_eq!(recorded(&jp).as_deref(), Some("0.5.0"), "the job file doesn't record who wrote it");
    let bytes = std::fs::read(&jp).unwrap();
    // PC-B reads it: it opens, read-only.
    let mut b = pc_on(&lib, "PC-B", "0.4.0", &clock);
    let info = call(&mut b, "info", Some(job), json!({}));
    assert_eq!(info["read_only"], format!("This job is read-only on this PC. {UPDATE}"), "{info}");
    assert!(info["data"].to_string().contains("DEMO-P1"), "{info}");
    // Every change is refused with the message, an undo and a forced new
    // job over it too, and the file stays as PC-A saved it.
    for (op, args) in [("add-shape", json!({"shape": "rectangle", "w": 50, "h": 50, "name": "DEMO-P2"})), ("rename", json!({"name": "DEMO-002"})), ("undo", json!({})), ("nest", json!({"stock": "off"}))] {
        let e = b.call(op, Some(job), &args).err().unwrap_or_else(|| panic!("{op} wasn't refused"));
        assert_eq!(e, format!("The job file DEMO-001.snjob is read-only on this PC. {UPDATE} Nothing was saved."), "{op}");
    }
    let e = b.call("new", Some(job), &json!({"force": true})).err().expect("a forced new job went over it");
    assert!(e.contains(UPDATE), "{e}");
    assert_eq!(std::fs::read(&jp).unwrap(), bytes, "the older PC wrote over the newer job");
    // Making a program from it is reading: it works.
    call(&mut b, "verify", Some(job), json!({}));
    // PC-A, on the newer version, saves it as before; an equal version is
    // never newer.
    call(&mut a, "rename", Some(job), json!({"name": "DEMO-001 frames"}));
    let mut a2 = pc_on(&lib, "PC-C", "0.5.0", &clock);
    let r = call(&mut a2, "rename", Some(job), json!({"name": "DEMO-001"}));
    assert!(r.get("read_only").is_none(), "{r}");
    let _ = std::fs::remove_dir_all(&d);
}

/// UP8: outside a shop the message names only the file's version.
#[test]
fn outside_a_shop_the_message_names_only_the_files_version() {
    let d = dir("version_no_shop");
    let clock = Clock::at(1_794_216_000);
    let lib = stock_ctx(&d).library_dir;
    let jp = d.join("DEMO-001.snjob");
    let job = jp.to_str().unwrap();
    call(&mut pc_on(&lib, "PC-A", "0.10.0", &clock), "new", Some(job), json!({"w": 2000, "h": 1000}));
    // 0.10.0 is newer than 0.9.0: compared as numbers, not as text.
    let mut b = pc_on(&lib, "PC-B", "0.9.0", &clock);
    let info = call(&mut b, "info", Some(job), json!({}));
    assert_eq!(info["read_only"], "This job is read-only on this PC. Made by version 0.10.0. Update this PC to 0.10.0 or later.", "{info}");
    let _ = std::fs::remove_dir_all(&d);
}

/// UP5: a job file saved before versions were recorded opens and saves as
/// before, and records the version once saved again. One whose version
/// isn't numbers counts as newer (UP6). A newer file that is also in a
/// newer layout is refused by the layout check, which stays.
#[test]
fn files_from_before_versions_save_as_before_and_awkward_versions_are_never_saved_over() {
    let d = dir("version_old_files");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let jp = d.join("DEMO-001.snjob");
    let job = jp.to_str().unwrap();
    let mut a = pc_on(&lib, "PC-A", "0.4.0", &clock);
    call(&mut a, "new", Some(job), json!({"w": 2000, "h": 1000}));
    let set = |field: Option<Value>, layout: u64| {
        let mut v: Value = serde_json::from_slice(&std::fs::read(&jp).unwrap()).unwrap();
        match field {
            Some(f) => v["program_version"] = f,
            None => {
                v.as_object_mut().unwrap().remove("program_version");
            }
        }
        v["version"] = json!(layout);
        std::fs::write(&jp, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    };
    // From before this rule: no version.
    set(None, 1);
    let mut b = pc_on(&lib, "PC-B", "0.4.0", &clock);
    let r = call(&mut b, "rename", Some(job), json!({"name": "DEMO-001 old"}));
    assert!(r.get("read_only").is_none(), "{r}");
    assert_eq!(recorded(&jp).as_deref(), Some("0.4.0"));
    // A version that isn't numbers can't be told older.
    set(Some(json!("next")), 1);
    let e = b.call("rename", Some(job), &json!({"name": "DEMO-001 x"})).err().expect("saved over a version it can't read");
    assert!(e.contains("Made by version next, which this PC can't read. Update this PC."), "{e}");
    // Newer and in a newer layout: the layout check refuses it, as before.
    set(Some(json!("0.6.0")), u64::from(crate::jobfile::VERSION) + 1);
    let before = std::fs::read(&jp).unwrap();
    let e = b.call("info", Some(job), &json!({})).err().expect("a newer layout opened");
    assert!(e.contains("made by a newer version (layout"), "{e}");
    assert_eq!(std::fs::read(&jp).unwrap(), before);
    let _ = std::fs::remove_dir_all(&d);
}

/// UP5, UP7, UP9: a library part saved by the newer PC is used by the older
/// one as it is, and saving it back is refused with the message; a part
/// saved by a newer version inside a list an older one wrote is refused
/// too, while another part still saves.
#[test]
fn a_library_part_saved_by_a_newer_version_is_never_saved_over_by_an_older_pc() {
    let d = dir("version_part");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let mut a = pc_on(&lib, "PC-A", "0.5.0", &clock);
    call(&mut a, "new", Some(d.join("a.snjob").to_str().unwrap()), json!({"w": 2000, "h": 1000}));
    call(&mut a, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "name": "DEMO-P1"}));
    let ids = call(&mut a, "library", None, json!({"mode": "save-part", "folder": "Acme"}))["data"]["ids"][0].as_u64().unwrap();
    let lib_at = crate::library::Library::at(&lib, &Who::new("sam", "PC-A"), &clock);
    let part = lib_at.path(crate::library::Kind::Product, ids);
    assert_eq!(recorded(&part).as_deref(), Some("0.5.0"));
    assert_eq!(recorded(&lib.join(crate::library::INDEX)).as_deref(), Some("0.5.0"), "the Library's list doesn't record who wrote it");
    let (part_bytes, index) = (std::fs::read(&part).unwrap(), std::fs::read(lib.join(crate::library::INDEX)).unwrap());
    // PC-B adds it to a job: it is used as it is, read-only.
    let mut b = pc_on(&lib, "PC-B", "0.4.0", &clock);
    call(&mut b, "new", Some(d.join("b.snjob").to_str().unwrap()), json!({"w": 2000, "h": 1000}));
    let r = call(&mut b, "library", None, json!({"mode": "add", "name": "DEMO-P1"}));
    assert!(r["message"].as_str().unwrap().contains(&format!("It is read-only on this PC: {UPDATE}")), "{r}");
    let e = err(&mut b, "library", json!({"mode": "save-part"}));
    assert_eq!(e, format!("Library part SHP{ids:06} is read-only on this PC. {UPDATE} Nothing was saved."));
    // A new part of its own: the list a newer version wrote is refused too.
    call(&mut b, "add-shape", None, json!({"shape": "rectangle", "w": 50, "h": 50, "name": "DEMO-P2"}));
    let e = err(&mut b, "library", json!({"mode": "save-part", "parts": "2"}));
    assert_eq!(e, format!("The Library's list of jobs and parts is read-only on this PC. {UPDATE} Nothing was saved."));
    // Deleting it is refused alike.
    let e = err(&mut b, "library", json!({"mode": "delete", "kind": "part", "name": "DEMO-P1"}));
    assert!(e.contains(UPDATE) && e.contains("Nothing was deleted"), "{e}");
    assert_eq!((std::fs::read(&part).unwrap(), std::fs::read(lib.join(crate::library::INDEX)).unwrap()), (part_bytes.clone(), index), "the older PC changed the Library");
    // The list as an older version wrote it, with the newer part in it: the
    // part is still refused, and another part saves.
    let mut v: Value = serde_json::from_slice(&std::fs::read(lib.join(crate::library::INDEX)).unwrap()).unwrap();
    v["program_version"] = json!("0.4.0");
    std::fs::write(lib.join(crate::library::INDEX), serde_json::to_string_pretty(&v).unwrap()).unwrap();
    let e = err(&mut b, "library", json!({"mode": "save-part", "parts": "1"}));
    assert!(e.starts_with(&format!("Library part SHP{ids:06} is read-only")), "{e}");
    call(&mut b, "library", None, json!({"mode": "save-part", "parts": "2"}));
    assert_eq!(std::fs::read(&part).unwrap(), part_bytes);
    assert_eq!(recorded(&lib.join(crate::library::INDEX)).as_deref(), Some("0.4.0"));
    let _ = std::fs::remove_dir_all(&d);
}

/// UP7, UP9: a Library job saved by the newer PC isn't opened into an older
/// PC's job file (saved there it would lose what the newer version knows),
/// and the older PC's own job isn't saved into a Library whose list a newer
/// version wrote: nothing is taken from stock.
#[test]
fn a_library_job_saved_by_a_newer_version_is_never_opened_or_saved_over_by_an_older_pc() {
    let d = dir("version_library_job");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let mut old = pc_on(&lib, "PC-B", "0.4.0", &clock);
    // Stock made while the whole shop was on 0.4.0.
    call(&mut old, "stock", None, json!({"mode": "create", "ref": "S1", "w": 2000, "h": 1000, "thickness": 3, "qty": 5}));
    let mut a = pc_on(&lib, "PC-A", "0.5.0", &clock);
    call(&mut a, "new", Some(d.join("a.snjob").to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut a, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "name": "DEMO-P1"}));
    let id = call(&mut a, "library", None, json!({"mode": "save-job"}))["data"]["id"].as_u64().unwrap();
    call(&mut old, "new", Some(d.join("b.snjob").to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    let b_bytes = std::fs::read(d.join("b.snjob")).unwrap();
    let e = err(&mut old, "library", json!({"mode": "open", "id": id}));
    assert!(e.starts_with(&format!("Library job JOB{id:06} is read-only on this PC. {UPDATE}")) && e.contains("wasn't opened into this job file"), "{e}");
    assert_eq!(std::fs::read(d.join("b.snjob")).unwrap(), b_bytes, "the job file was changed");
    // Its own job, nested from stock, saved into the Library: refused before
    // any sheet is taken.
    call(&mut old, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "name": "DEMO-P9"}));
    call(&mut old, "nest", None, json!({}));
    let stock = std::fs::read(crate::stock::Stock::file(&lib)).unwrap();
    let e = err(&mut old, "library", json!({"mode": "save-job"}));
    assert!(e.contains(UPDATE), "{e}");
    assert_eq!(std::fs::read(crate::stock::Stock::file(&lib)).unwrap(), stock, "a refused save took sheets from stock");
    let _ = std::fs::remove_dir_all(&d);
}

/// UP5, UP7: the sheet stock changed on the newer PC is refused on the older
/// one, with the message, and left as it was; the newer PC goes on.
#[test]
fn stock_changed_by_a_newer_version_is_never_changed_by_an_older_pc() {
    let d = dir("version_stock");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let mut b = pc_on(&lib, "PC-B", "0.4.0", &clock);
    call(&mut b, "stock", None, json!({"mode": "create", "ref": "S1", "w": 2000, "h": 1000, "thickness": 3, "qty": 5}));
    let file = crate::stock::Stock::file(&lib);
    assert_eq!(recorded(&file).as_deref(), Some("0.4.0"));
    let mut a = pc_on(&lib, "PC-A", "0.5.0", &clock);
    call(&mut a, "stock", None, json!({"mode": "create", "ref": "S2", "w": 1500, "h": 750, "thickness": 3, "qty": 2}));
    assert_eq!(recorded(&file).as_deref(), Some("0.5.0"));
    let bytes = std::fs::read(&file).unwrap();
    let e = err(&mut b, "stock", json!({"mode": "create", "ref": "S3", "w": 1000, "h": 500, "thickness": 3, "qty": 1}));
    assert_eq!(e, format!("The sheet stock is read-only on this PC. {UPDATE} Nothing was saved."));
    let e = err(&mut b, "stock", json!({"mode": "remove", "ref": "S1", "qty": 1}));
    assert!(e.contains(UPDATE), "{e}");
    assert_eq!(std::fs::read(&file).unwrap(), bytes, "the older PC changed the stock");
    // Reading it still works.
    call(&mut b, "stock", None, json!({"mode": "list"}));
    call(&mut a, "stock", None, json!({"mode": "remove", "ref": "S1", "qty": 1}));
    let _ = std::fs::remove_dir_all(&d);
}

/// UP5, UP7: the material list changed on the newer PC is refused on the
/// older one, with the message, and left as it was.
#[test]
fn the_material_list_changed_by_a_newer_version_is_never_changed_by_an_older_pc() {
    let d = dir("version_materials");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let mut a = pc_on(&lib, "PC-A", "0.5.0", &clock);
    call(&mut a, "material", None, json!({"mode": "add", "name": "DEMO 316", "standard": "stainless steel"}));
    let file = crate::materials::Home::Library(lib.clone()).file();
    assert_eq!(recorded(&file).as_deref(), Some("0.5.0"));
    let bytes = std::fs::read(&file).unwrap();
    let mut b = pc_on(&lib, "PC-B", "0.4.0", &clock);
    let e = err(&mut b, "material", json!({"mode": "add", "name": "DEMO 304", "standard": "stainless steel"}));
    assert_eq!(e, format!("The material list is read-only on this PC. {UPDATE} Nothing was saved."));
    assert_eq!(std::fs::read(&file).unwrap(), bytes, "the older PC changed the material list");
    let list = call(&mut b, "material", None, json!({"mode": "list"}));
    assert!(list.to_string().contains("DEMO 316"), "{list}");
    let _ = std::fs::remove_dir_all(&d);
}

/// UP5, UP7: the shop file records who wrote it; a PC on an older version
/// never writes over it (here: making itself the admin PC, in the window).
#[test]
fn the_shop_file_written_by_a_newer_version_is_never_written_by_an_older_pc() {
    let d = dir("version_shop_file");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let f = lib.join(crate::shop::FILE);
    let mut v: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    assert_eq!(v["program_version"], "0.5.0");
    // As rolling out would write it: by 0.5.0, with the shop version.
    v["program_version"] = json!("0.5.0");
    std::fs::write(&f, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    let bytes = std::fs::read(&f).unwrap();
    let e = crate::engine::shop::make_admin_on(&lib, &Who::new("kim", "PC-B"), &clock, "0.4.0").unwrap_err();
    assert_eq!(e, format!("The shop file is read-only on this PC. {UPDATE} Nothing was saved."));
    assert_eq!(std::fs::read(&f).unwrap(), bytes);
    // On the shop's version it goes ahead, and the shop version it holds stays.
    crate::engine::shop::make_admin_on(&lib, &Who::new("kim", "PC-B"), &clock, "0.5.0").unwrap();
    let v: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    assert_eq!((v["admin"]["pc"].as_str(), v["shop_version"].as_str(), v["program_version"].as_str()), (Some("PC-B"), Some("0.5.0"), Some("0.5.0")), "{v}");
    assert_eq!(std::fs::read_to_string(&f).unwrap().matches("program_version").count(), 1);
    let _ = std::fs::remove_dir_all(&d);
}

/// UP7 under the write lock (LB1): PC-A (0.5.0) and PC-B (0.4.0) change the
/// stock at the same moment. PC-B's changes count only until PC-A's first
/// one lands; after that each is refused with the message, and nothing PC-A
/// stored is ever lost. PC-B keeps trying until it is refused.
#[test]
fn two_pcs_on_two_versions_changing_the_stock_at_once_never_lose_the_newer_ones_work() {
    let d = dir("version_stock_race");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let go = std::sync::Arc::new(std::sync::Barrier::new(2));
    let runs: Vec<Vec<(String, Result<(), String>)>> = std::thread::scope(|t| {
        let hs: Vec<_> = [("PC-A", "0.5.0"), ("PC-B", "0.4.0")]
            .into_iter()
            .map(|(pc, v)| {
                let (lib, clock, go) = (&lib, &clock, go.clone());
                t.spawn(move || {
                    let mut s = pc_on(lib, pc, v, clock);
                    go.wait();
                    let started = std::time::Instant::now();
                    let mut done: Vec<(String, Result<(), String>)> = vec![];
                    for k in 1.. {
                        let r = format!("{pc}-{k}");
                        let out = s.call("stock", None, &json!({"mode": "create", "ref": r, "w": 1000, "h": 500, "thickness": 3, "qty": 1})).map(|_| ());
                        let refused = out.is_err();
                        done.push((r, out));
                        // PC-A stores six; PC-B goes on until it is refused.
                        if (pc == "PC-A" && k == 6) || (pc == "PC-B" && (refused || started.elapsed().as_secs() > 60)) {
                            break;
                        }
                    }
                    done
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let st = crate::stock::Stock::load(&lib).unwrap();
    for (r, out) in &runs[0] {
        assert!(out.is_ok() && st.get(r).is_some(), "PC-A's {r}: {out:?}");
    }
    let mut refused = false;
    for (r, out) in &runs[1] {
        match out {
            Ok(()) => {
                assert!(!refused, "PC-B's {r} was stored after the stock was already refused to it");
                assert!(st.get(r).is_some(), "PC-B's {r} was lost");
            }
            Err(e) => {
                assert!(e.contains(UPDATE), "{e}");
                assert!(st.get(r).is_none());
                refused = true;
            }
        }
    }
    assert!(refused, "PC-B was never refused after PC-A changed the stock");
    assert_eq!(recorded(&crate::stock::Stock::file(&lib)).as_deref(), Some("0.5.0"));
    let _ = std::fs::remove_dir_all(&d);
}

/// While this thread's next file write waits just before it lands (under
/// the save's write lock), `other` runs on another thread; it is given
/// half a second, then this write goes on. With the lock held from the
/// version check through the write, `other`'s save waits for it and comes
/// after; without it, `other` lands first and this write replaces it.
fn while_writing<F: FnOnce() + Send + 'static>(other: F) -> std::thread::JoinHandle<()> {
    let (tx, rx) = std::sync::mpsc::channel::<std::thread::JoinHandle<()>>();
    let mut other = Some(other);
    crate::shared::hooks::set(move |step| {
        if step == "lock checked" {
            if let Some(f) = other.take() {
                let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
                let h = std::thread::spawn(move || {
                    f();
                    let _ = done_tx.send(());
                });
                let _ = done_rx.recv_timeout(std::time::Duration::from_millis(500));
                let _ = tx.send(h);
            }
        }
    });
    std::thread::spawn(move || {
        if let Ok(h) = rx.recv_timeout(std::time::Duration::from_secs(60)) {
            h.join().unwrap();
        }
    })
}

/// S1 (UP7): a job file in the Library folder, saved on PC-B (0.4.0) while
/// PC-A (0.5.0) saves it at the same moment: PC-B's version check and write
/// are one hold of the Library's write lock, so PC-A's save comes after it
/// and is never replaced by the older one.
#[test]
fn an_older_pcs_job_save_never_lands_over_a_newer_save_made_at_the_same_moment() {
    let d = dir("version_job_race");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let jp = lib.join("DEMO-001.snjob");
    let job = jp.to_str().unwrap().to_string();
    let mut b = pc_on(&lib, "PC-B", "0.4.0", &clock);
    call(&mut b, "new", Some(&job), json!({"w": 2000, "h": 1000}));
    let (lib2, clock2, job2) = (lib.clone(), clock.clone(), job.clone());
    let a = while_writing(move || {
        let mut a = pc_on(&lib2, "PC-A", "0.5.0", &clock2);
        a.call("rename", Some(&job2), &json!({"name": "DEMO-001 by A"})).unwrap();
    });
    let r = b.call("rename", Some(&job), &json!({"name": "DEMO-001 by B"}));
    crate::shared::hooks::clear();
    a.join().unwrap();
    r.unwrap();
    let j = jobfile::load(&jp).unwrap();
    assert_eq!((j.name.as_str(), j.program_version.as_deref()), ("DEMO-001 by A", Some("0.5.0")), "the older PC's save landed over the newer one");
    let _ = std::fs::remove_dir_all(&d);
}

/// S2 (UP7): PC-B (0.4.0) saves its job into the Library while PC-A (0.5.0)
/// saves the same job file: PC-B's job file is checked and locked before
/// the record is stored and its sheets booked, so its call either does all
/// of it or none of it; here it does all, and PC-A's save follows.
#[test]
fn an_older_pc_never_stores_or_books_for_a_job_file_it_then_cant_save() {
    let d = dir("version_job_book_race");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let jp = d.join("DEMO-001.snjob");
    let job = jp.to_str().unwrap().to_string();
    let mut b = pc_on(&lib, "PC-B", "0.4.0", &clock);
    call(&mut b, "stock", None, json!({"mode": "create", "ref": "S1", "w": 2000, "h": 1000, "thickness": 3, "qty": 5}));
    call(&mut b, "new", Some(&job), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut b, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "name": "DEMO-P1"}));
    let (lib2, clock2, job2) = (lib.clone(), clock.clone(), job.clone());
    let a = while_writing(move || {
        let mut a = pc_on(&lib2, "PC-A", "0.5.0", &clock2);
        a.call("rename", Some(&job2), &json!({"name": "DEMO-001 by A"})).unwrap();
    });
    let r = b.call("library", Some(&job), &json!({"mode": "save-job"}));
    crate::shared::hooks::clear();
    a.join().unwrap();
    let r = r.expect("the save-job was refused after it had stored the record");
    let id = r.json["data"]["id"].as_u64().unwrap();
    assert!(crate::library::Library::at(&lib, &Who::new("sam", "PC-B"), &clock).entries().iter().any(|e| e.id == id));
    assert_eq!(jobfile::load(&jp).unwrap().name, "DEMO-001 by A", "PC-A's save after it was lost");
    let _ = std::fs::remove_dir_all(&d);
}

/// S5 (UP7): `save-part` of two parts, the second a newer version's, saves
/// neither: every part and the list are checked before the first is saved.
#[test]
fn save_part_saves_none_when_one_of_the_parts_is_a_newer_versions() {
    let d = dir("version_save_part_batch");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let mut a = pc_on(&lib, "PC-A", "0.5.0", &clock);
    call(&mut a, "new", Some(d.join("a.snjob").to_str().unwrap()), json!({"w": 2000, "h": 1000}));
    call(&mut a, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "name": "DEMO-P2"}));
    call(&mut a, "library", None, json!({"mode": "save-part"}));
    // The list as an older version wrote it: only the part is newer.
    let index = lib.join(crate::library::INDEX);
    let mut v: Value = serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
    v["program_version"] = json!("0.4.0");
    std::fs::write(&index, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    let mut b = pc_on(&lib, "PC-B", "0.4.0", &clock);
    call(&mut b, "new", Some(d.join("b.snjob").to_str().unwrap()), json!({"w": 2000, "h": 1000}));
    call(&mut b, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100, "name": "DEMO-P1"}));
    call(&mut b, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "name": "DEMO-P2"}));
    let e = err(&mut b, "library", json!({"mode": "save-part"}));
    assert!(e.contains(UPDATE) && e.contains("Nothing was saved"), "{e}");
    let names: Vec<String> = crate::library::Library::at(&lib, &Who::new("sam", "PC-B"), &clock).entries().into_iter().map(|e| e.name).collect();
    assert_eq!(names, vec!["DEMO-P2".to_string()], "a part was saved before the batch was refused");
    let _ = std::fs::remove_dir_all(&d);
}

/// S6 (UP7): `stock-book mode=book` into a stock a newer version changed is
/// refused, and the job file stays unbooked.
#[test]
fn booking_into_a_stock_a_newer_version_changed_is_refused_and_the_job_stays_unbooked() {
    let d = dir("version_stock_book");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    call(&mut pc_on(&lib, "PC-A", "0.5.0", &clock), "stock", None, json!({"mode": "create", "ref": "S1", "w": 2000, "h": 1000, "thickness": 3, "qty": 5}));
    let jp = d.join("DEMO-001.snjob");
    let mut b = pc_on(&lib, "PC-B", "0.4.0", &clock);
    call(&mut b, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    let e = err(&mut b, "stock-book", json!({"mode": "book"}));
    assert_eq!(e, format!("The sheet stock is read-only on this PC. {UPDATE} Nothing was saved."));
    assert!(!jobfile::load(&jp).unwrap().booked, "the job was saved as booked though nothing was booked");
    let _ = std::fs::remove_dir_all(&d);
}

/// S7 (UP5): the stamp is part of the job agents see (`JobFile`), from the
/// same read as the job.
#[test]
fn a_job_file_carries_the_version_that_wrote_it() {
    let d = dir("version_jobfile_field");
    let clock = Clock::at(1_794_216_000);
    let lib = stock_ctx(&d).library_dir;
    let jp = d.join("DEMO-001.snjob");
    call(&mut pc_on(&lib, "PC-A", "0.5.0", &clock), "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000}));
    let (j, written) = jobfile::load_versioned(&jp).unwrap();
    assert_eq!((j.program_version.as_deref(), written.as_deref()), (Some("0.5.0"), Some("0.5.0")));
    assert!(std::fs::read_to_string(&jp).unwrap().starts_with("{\n  \"program_version\": \"0.5.0\","));
    let _ = std::fs::remove_dir_all(&d);
}

/// S8 (UP7): a picture or drawing is never written over the open job file,
/// a job file, or the Library's own files, even while the job is read-only.
#[test]
fn render_and_part_drawings_never_write_over_job_or_library_files() {
    let d = dir("version_protected_out");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let jp = d.join("DEMO-001.snjob");
    let mut a = pc_on(&lib, "PC-A", "0.5.0", &clock);
    call(&mut a, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut a, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "name": "DEMO-P1"}));
    call(&mut a, "stock", None, json!({"mode": "create", "ref": "S1", "w": 2000, "h": 1000, "thickness": 3, "qty": 5}));
    let mut b = pc_on(&lib, "PC-B", "0.4.0", &clock);
    call(&mut b, "info", Some(jp.to_str().unwrap()), json!({}));
    let before = files_under(&d);
    let stock = crate::stock::Stock::file(&lib);
    let index = lib.join(crate::library::INDEX);
    let shop = lib.join(crate::shop::FILE);
    let relative = lib.join("Sheets").join("..").join(crate::library::INDEX);
    for out in [&jp, &stock, &index, &shop, &relative] {
        let e = b.call("render", Some(jp.to_str().unwrap()), &json!({"part": 1, "out": out.to_str().unwrap()})).err().unwrap_or_else(|| panic!("render wrote over {}", out.display()));
        assert!(e.contains("Nothing was written"), "{e}");
        let e = b.call("export-part-dxf", Some(jp.to_str().unwrap()), &json!({"part": 1, "out": out.to_str().unwrap()})).err().unwrap_or_else(|| panic!("export-part-dxf wrote over {}", out.display()));
        assert!(e.contains("Nothing was written"), "{e}");
    }
    assert_eq!(files_under(&d), before, "a protected file was written");
    // A picture of its own still works.
    call(&mut b, "render", Some(jp.to_str().unwrap()), json!({"part": 1, "out": d.join("DEMO-001.png").to_str().unwrap()}));
    let _ = std::fs::remove_dir_all(&d);
}

/// S9 (UP9): an older session that reads a job a newer version saved since
/// leaves that version's undo copy alone.
#[test]
fn an_older_session_reading_a_newer_job_leaves_its_undo_copy_alone() {
    let d = dir("version_undo_copy");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let jp = d.join("DEMO-001.snjob");
    let job = jp.to_str().unwrap();
    let mut b = pc_on(&lib, "PC-B", "0.4.0", &clock);
    call(&mut b, "new", Some(job), json!({"w": 2000, "h": 1000}));
    call(&mut b, "info", Some(job), json!({}));
    let mut a = pc_on(&lib, "PC-A", "0.5.0", &clock);
    std::thread::sleep(std::time::Duration::from_millis(20));
    call(&mut a, "rename", Some(job), json!({"name": "DEMO-001 by A"}));
    let undo = backup_path(&jp);
    let copy = std::fs::read(&undo).expect("PC-A's change left no undo copy");
    let r = call(&mut b, "info", Some(job), json!({}));
    assert!(r["read_only"].is_string(), "{r}");
    assert_eq!(std::fs::read(&undo).ok(), Some(copy), "the older session removed the newer PC's undo copy");
    let _ = std::fs::remove_dir_all(&d);
}

/// S10 (UP7): a forced XML import writes none of its job files when one of
/// them is a newer version's, and says so with the shop's version.
#[test]
fn a_forced_xml_import_writes_nothing_when_one_job_file_is_a_newer_versions() {
    let d = dir("version_xml_import");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    std::fs::write(d.join("brk.dxf"), crate::dxf::SAMPLE_DXF).unwrap();
    let xml = d.join("order-77.xml");
    std::fs::write(&xml, r#"<?xml version="1.0"?><Import>
  <Product Reference="DEMO-12" Material="Mild steel" Thickness="3" Quantity="4" Fich="brk.dxf"/>
  <Product Reference="DEMO-5" Material="AISI304" Thickness="1,5" Quantity="2" Fich="brk.dxf"/>
</Import>"#).unwrap();
    let out = d.join("jobs");
    let mut a = pc_on(&lib, "PC-A", "0.5.0", &clock);
    let files: Vec<String> = call(&mut a, "import-xml", None, json!({"path": xml.to_str().unwrap(), "dir": out.to_str().unwrap()}))["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_string()).collect();
    assert_eq!(files.len(), 2);
    // The first job file is gone; the second is the newer PC's.
    std::fs::remove_file(&files[0]).unwrap();
    let mut b = pc_on(&lib, "PC-B", "0.4.0", &clock);
    let e = err(&mut b, "import-xml", json!({"path": xml.to_str().unwrap(), "dir": out.to_str().unwrap(), "force": true}));
    assert!(e.contains(UPDATE), "{e}");
    assert!(!Path::new(&files[0]).exists(), "a job file was written before the import was refused");
    assert_eq!(recorded(Path::new(&files[1])).as_deref(), Some("0.5.0"));
    let _ = std::fs::remove_dir_all(&d);
}

/// S11 (UP7): a Library record that can't be read just now is never deleted
/// unchecked: nothing is deleted, and no mark is left.
#[cfg(unix)]
#[test]
fn a_record_that_cant_be_read_is_never_deleted_unchecked() {
    use std::os::unix::fs::PermissionsExt;
    let d = dir("version_delete_unreadable");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let mut b = pc_on(&lib, "PC-B", "0.4.0", &clock);
    call(&mut b, "new", Some(d.join("b.snjob").to_str().unwrap()), json!({"w": 2000, "h": 1000}));
    call(&mut b, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "name": "DEMO-P1"}));
    let id = call(&mut b, "library", None, json!({"mode": "save-part"}))["data"]["ids"][0].as_u64().unwrap();
    let part = crate::library::Library::at(&lib, &Who::new("sam", "PC-B"), &clock).path(crate::library::Kind::Product, id);
    std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o000)).unwrap();
    // (Someone allowed to read anyway, as root, can't play this PC.)
    if std::fs::read(&part).is_err() {
        let e = err(&mut b, "library", json!({"mode": "delete", "kind": "part", "id": id}));
        assert!(e.contains("can't be read") && e.contains("Nothing was deleted"), "{e}");
        assert!(part.exists(), "the record was deleted");
        let mut mark = part.clone().into_os_string();
        mark.push(".deleted");
        assert!(!Path::new(&mark).exists(), "a deleted mark was left");
    }
    std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o644)).unwrap();
    let _ = std::fs::remove_dir_all(&d);
}

/// S2 (UP7): a booked job's `library` call checks the stock before it
/// stores anything: with the stock a newer version's, `save-part` is
/// refused and the Library's parts and list stay as they were.
#[test]
fn a_booked_jobs_library_call_checks_the_stock_before_it_stores_anything() {
    let d = dir("version_booked_save_part");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let mut b = pc_on(&lib, "PC-B", "0.4.0", &clock);
    call(&mut b, "stock", None, json!({"mode": "create", "ref": "S1", "w": 2000, "h": 1000, "thickness": 3, "qty": 5}));
    call(&mut b, "new", Some(d.join("b.snjob").to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut b, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "name": "DEMO-P1"}));
    call(&mut b, "stock-book", None, json!({"mode": "book"}));
    call(&mut pc_on(&lib, "PC-A", "0.5.0", &clock), "stock", None, json!({"mode": "create", "ref": "S2", "w": 1500, "h": 750, "thickness": 3, "qty": 2}));
    let before = files_under(&lib);
    let e = err(&mut b, "library", json!({"mode": "save-part"}));
    assert_eq!(e, format!("The sheet stock is read-only on this PC. {UPDATE} Nothing was saved."));
    assert_eq!(files_under(&lib), before, "the Library changed for a call that was refused");
    let _ = std::fs::remove_dir_all(&d);
}

/// N2 (UP7): a picture is written beside a Library job, as `render` does by
/// default, and a drawing anywhere in the Library's folders; only the
/// Library's records themselves are refused.
#[test]
fn pictures_and_drawings_beside_a_library_job_are_written_and_only_records_are_refused() {
    let d = dir("version_out_beside_record");
    let clock = Clock::at(1_794_216_000);
    let lib = shop_on(&d, "0.5.0", &clock);
    let mut a = pc_on(&lib, "PC-A", "0.5.0", &clock);
    call(&mut a, "new", Some(d.join("a.snjob").to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut a, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "name": "DEMO-P1"}));
    let id = call(&mut a, "library", None, json!({"mode": "save-job"}))["data"]["id"].as_u64().unwrap();
    let record = crate::library::Library::at(&lib, &Who::new("sam", "PC-A"), &clock).path(crate::library::Kind::Job, id);
    let job = record.to_str().unwrap();
    let r = call(&mut a, "render", Some(job), json!({"part": 1}));
    let png = PathBuf::from(r["files"][0].as_str().unwrap());
    assert_eq!(png.parent(), record.parent(), "{r}");
    assert!(png.is_file(), "{r}");
    let dxf = record.with_file_name("DEMO-P1.dxf");
    call(&mut a, "export-part-dxf", Some(job), json!({"part": 1, "out": dxf.to_str().unwrap()}));
    assert!(dxf.is_file());
    let bytes = std::fs::read(&record).unwrap();
    let e = a.call("render", Some(job), &json!({"part": 1, "out": job})).err().expect("render wrote over the job record");
    assert!(e.contains("Nothing was written"), "{e}");
    assert_eq!(std::fs::read(&record).unwrap(), bytes);
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Backups (spec #178, BK1–BK7): the day's backup, Back up now, Keep and the
// second place, in a shop and on a PC of its own.
// ---------------------------------------------------------------------------

/// A shop Acme in a used test Library, started by PC-A (its admin PC).
fn backup_shop(d: &Path, clock: &Clock) -> (Session, PathBuf) {
    let mut s = used_library(d, Who::new("sam", "PC-A").as_agent(), clock);
    let lib = s.ctx.library_dir.clone();
    call(&mut s, "setup", None, json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
    (s, lib)
}

/// The names in a zip, and the bytes of each file in it.
fn zip_files(zip: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    use std::io::Read as _;
    let mut a = zip::ZipArchive::new(std::fs::File::open(zip).unwrap()).unwrap();
    let mut out = std::collections::BTreeMap::new();
    for i in 0..a.len() {
        let mut f = a.by_index(i).unwrap();
        let mut b = vec![];
        f.read_to_end(&mut b).unwrap();
        out.insert(f.name().to_string(), b);
    }
    out
}

/// The Library's backups' file names in a folder, oldest first.
fn backup_names(lib: &Path, dir: &Path) -> Vec<String> {
    let mut n: Vec<String> = crate::backup::backups_in(lib, dir).unwrap().into_iter().map(|e| e.name).collect();
    n.reverse();
    n
}

/// A made-up backup id, given to a test Library before its first backup.
const TEST_ID: &str = "0123456789abcdef0123456789abcdef";

fn give_id(lib: &Path) {
    std::fs::write(lib.join(crate::backup::ID_FILE), TEST_ID).unwrap();
}

/// A whole zip marked as a backup of the Library with `id`.
fn marked_zip(path: &Path, id: &str) {
    use std::io::Write as _;
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    z.start_file("index.json", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(b"{}").unwrap();
    z.set_comment(format!("nestpro-backup id={id}")).unwrap();
    z.finish().unwrap();
}

/// "Backup <label> 01234567 <day k days before the clock> 0900 PC-A.zip": a
/// name of the Library with TEST_ID.
fn old_backup(clock: &Clock, label: &str, days_ago: i64) -> String {
    let t = (clock.now() as i64 - days_ago * 86400) as u64;
    format!("Backup {label} 01234567 {} 0900 PC-A.zip", &clock.stamp(t)[..10])
}

/// The file name of a published backup in an agent's result.
fn file_of(r: &Value) -> String {
    r["data"]["file"].as_str().unwrap().rsplit(['/', '\\']).next().unwrap().to_string()
}

/// BK2: two PCs opening the program at the same moment on the same day:
/// exactly one takes the day's backup and the other sees it's done. Later
/// that day nobody takes another; the next day the first PC to open does.
#[test]
fn the_first_pc_to_open_the_program_today_takes_the_backup_and_the_next_skips_it() {
    use crate::backup::Daily;
    let d = dir("backup_daily");
    let clock = Clock::at(1_794_216_000); // 2026-11-09 09:20 UTC
    let (_s, lib) = backup_shop(&d, &clock);
    let own = crate::backup::Settings::default();
    let go = std::sync::Barrier::new(2);
    let got: Vec<Daily> = std::thread::scope(|t| {
        let runs: Vec<_> = [Who::new("sam", "PC-A"), Who::new("kim", "PC-B")]
            .into_iter()
            .map(|who| {
                let (lib, clock, own, go) = (&lib, &clock, &own, &go);
                t.spawn(move || {
                    go.wait();
                    super::shop::daily_backup(lib, own, &who, clock).unwrap()
                })
            })
            .collect();
        runs.into_iter().map(|r| r.join().unwrap()).collect()
    });
    let taken: Vec<_> = got.iter().filter_map(|g| if let Daily::Taken(d) = g { Some(d) } else { None }).collect();
    assert_eq!(taken.len(), 1, "two PCs opening at once took {} backups", taken.len());
    let backups = lib.join("Backups");
    assert_eq!(backup_names(&lib, &backups), vec![taken[0].entry.name.clone()]);
    let id = crate::backup::library_id(&lib).unwrap().unwrap();
    assert!(taken[0].entry.name.starts_with(&format!("Backup Acme {} 2026-11-09 0920 PC-", &id[..8])), "{}", taken[0].entry.name);
    // Later the same day, a third PC: done already.
    clock.advance(std::time::Duration::from_secs(6 * 3600));
    assert!(matches!(super::shop::daily_backup(&lib, &own, &Who::new("lee", "PC-C"), &clock).unwrap(), Daily::AlreadyToday { .. }));
    assert_eq!(backup_names(&lib, &backups).len(), 1);
    // The next morning PC-C is first.
    clock.advance(std::time::Duration::from_secs(18 * 3600));
    match super::shop::daily_backup(&lib, &own, &Who::new("lee", "PC-C"), &clock).unwrap() {
        Daily::Taken(b) => assert_eq!(b.entry.name, format!("Backup Acme {} 2026-11-10 0920 PC-C.zip", &id[..8])),
        other => panic!("the next day's backup wasn't taken: {other:?}"),
    }
    assert_eq!(backup_names(&lib, &backups).len(), 2);
    let _ = std::fs::remove_dir_all(&d);
}

/// BK1, BK7: `shop mode=backup` takes one now and says where it went. The
/// zip holds every Library file (names with spaces and accents too), the
/// shop file and the PCs' records, byte for byte, and nothing of Updates or
/// Backups. Taking it changes no file in the Library; the only file it adds
/// is the Library's backup id.
#[test]
fn back_up_now_zips_the_library_and_the_shop_file_but_not_updates_or_backups() {
    let d = dir("backup_now");
    let clock = Clock::at(1_794_216_000);
    let (mut s, lib) = backup_shop(&d, &clock);
    std::fs::write(lib.join("Updates").join("nestpro-0.2.0-full.nupkg"), b"a release").unwrap();
    std::fs::write(lib.join("Backups").join("Read me.txt"), b"kept by the shop").unwrap();
    std::fs::create_dir_all(lib.join("Drawings").join("Größe 2 mm")).unwrap();
    std::fs::write(lib.join("Drawings").join("Größe 2 mm").join("Flansch ø40.dxf"), b"0\nEOF\n").unwrap();
    std::fs::create_dir_all(lib.join("Empty folder")).unwrap();
    let before = files_under(&lib);
    let r = call(&mut s, "shop", None, json!({"mode": "backup"}));
    let zip = PathBuf::from(r["data"]["file"].as_str().unwrap());
    let m = r["message"].as_str().unwrap();
    assert!(m.contains(&zip.display().to_string()), "doesn't say where it went: {m}");
    assert_eq!(zip.parent().unwrap(), lib.join("Backups"));
    assert_eq!(r["data"]["pc"], "PC-A", "{r}");
    let inside = zip_files(&zip);
    for (k, bytes) in &before {
        let name = k.replace('\\', "/");
        if name.starts_with("Updates/") || name.starts_with("Backups/") {
            assert!(!inside.contains_key(&name), "{name} is in the backup");
        } else {
            assert_eq!(inside.get(&name), Some(bytes), "{name} isn't in the backup as it is in the Library");
        }
    }
    assert!(inside.contains_key(crate::shop::FILE) && inside.keys().any(|k| k.starts_with("Shop/PC-A")), "no shop file or PC record: {:?}", inside.keys());
    assert!(inside.contains_key("Drawings/Größe 2 mm/Flansch ø40.dxf"));
    assert!(inside.contains_key("Empty folder/"), "an empty folder isn't kept: {:?}", inside.keys());
    assert!(inside.contains_key(crate::backup::ID_FILE), "the backup id isn't kept with the Library");
    assert!(!inside.keys().any(|k| k.starts_with("Updates") || k.starts_with("Backups") || k.starts_with("library.lock")), "{:?}", inside.keys());
    // The Library is as it was, but for the backup id it was given.
    let after = files_under(&lib);
    assert_eq!(after.keys().filter(|k| !before.contains_key(*k) && !k.starts_with("Backups")).collect::<Vec<_>>(), vec![crate::backup::ID_FILE]);
    for (k, bytes) in &before {
        assert_eq!(after.get(k), Some(bytes), "{k} changed");
    }
    // Back up now again the same day: a second one, never over the first.
    let r2 = call(&mut s, "shop", None, json!({"mode": "backup"}));
    assert_ne!(r2["data"]["file"], r["data"]["file"]);
    assert_eq!(backup_names(&lib, &lib.join("Backups")).len(), 2);
    assert_eq!(std::fs::read(lib.join("Backups").join("Read me.txt")).unwrap(), b"kept by the shop");
    // Status shows the last one, which PC, Keep and no second place.
    let st = call(&mut s, "shop", None, json!({}));
    assert_eq!(st["data"]["backups"]["count"], 2, "{st}");
    assert_eq!(st["data"]["backups"]["last"]["pc"], "PC-A", "{st}");
    assert_eq!(st["data"]["backups"]["last"]["when"], "2026-11-09 09:20", "{st}");
    assert_eq!(st["data"]["backups"]["keep_days"], 30, "{st}");
    assert!(st["data"]["backups"]["second_place"].is_null(), "{st}");
    let _ = std::fs::remove_dir_all(&d);
}

/// BK4: after a backup, those past Keep are removed, but only this
/// Library's own whole backups, never the newest, and none dated ahead of
/// today (a clock that went backwards). Keep 1 keeps today's only. A file
/// merely named like one of its backups (review S1) is never removed.
#[test]
fn backups_past_keep_are_removed_and_nothing_else_is() {
    let d = dir("backup_keep");
    let clock = Clock::at(1_794_216_000);
    let (mut s, lib) = backup_shop(&d, &clock);
    give_id(&lib);
    let backups = lib.join("Backups");
    let others = ["Read me.txt", "Backup copy.zip", "Backup 2026-01-01 0900 PC-A.zip", "Backup Acme 01234567 2026-01-01 0900 PC-A.zip.bak"];
    for o in others {
        std::fs::write(backups.join(o), b"the shop's own").unwrap();
    }
    // Named like this Library's, but not a backup: an unrelated zip, and an
    // empty file.
    let lookalike = old_backup(&clock, "Acme", 40).replace("0900", "0800");
    std::fs::write(backups.join(&lookalike), b"PK\x05\x06 not a backup").unwrap();
    let empty = old_backup(&clock, "Acme", 41);
    std::fs::write(backups.join(&empty), b"").unwrap();
    std::fs::create_dir(backups.join(old_backup(&clock, "Acme", 50))).unwrap();
    // A backup a day for 35 days, and one from before a holiday.
    for k in (1..=35).chain([45]) {
        marked_zip(&backups.join(old_backup(&clock, "Acme", k)), TEST_ID);
    }
    let r = call(&mut s, "shop", None, json!({"mode": "backup"}));
    let now = file_of(&r);
    // 30 days kept, today's included: those 30 days old or more go.
    let mut kept: Vec<String> = (1..=29).rev().map(|k| old_backup(&clock, "Acme", k)).collect();
    kept.push(now.clone());
    assert_eq!(backup_names(&lib, &backups), kept);
    assert_eq!(r["data"]["removed"].as_array().unwrap().len(), 7, "{r}");
    for o in others {
        assert_eq!(std::fs::read(backups.join(o)).unwrap(), b"the shop's own", "{o} was touched");
    }
    assert!(backups.join(&lookalike).exists() && backups.join(&empty).exists(), "a file only named like a backup was removed");
    assert!(backups.join(old_backup(&clock, "Acme", 50)).is_dir());
    // A clock that went backwards: backups dated after today stay.
    let mut shop = crate::shop::read(&lib).unwrap().unwrap();
    shop.backups.keep_days = 1;
    let lock = crate::shared::WriteLock::take(&lib).unwrap();
    crate::shop::write(&lib, &shop, &lock, crate::updates::VERSION).unwrap();
    drop(lock);
    let ahead = old_backup(&clock, "Acme", -3);
    marked_zip(&backups.join(&ahead), TEST_ID);
    let r = call(&mut s, "shop", None, json!({"mode": "backup"}));
    let latest = file_of(&r);
    let left = backup_names(&lib, &backups);
    assert!(left.contains(&ahead) && left.contains(&latest) && left.contains(&now), "{left:?}");
    assert!(!left.contains(&old_backup(&clock, "Acme", 1)) && !left.contains(&old_backup(&clock, "Acme", 29)), "{left:?}");
    let _ = std::fs::remove_dir_all(&d);
}

/// Review S1: a file named like today's backup that isn't a whole backup
/// of this Library (empty, or another Library's) never counts as the day's.
#[test]
fn a_file_only_named_like_todays_backup_doesnt_count() {
    use crate::backup::Daily;
    let d = dir("backup_lookalike");
    let clock = Clock::at(1_794_216_000);
    let (_s, lib) = backup_shop(&d, &clock);
    give_id(&lib);
    let backups = lib.join("Backups");
    std::fs::write(backups.join(old_backup(&clock, "Acme", 0)), b"").unwrap();
    marked_zip(&backups.join(old_backup(&clock, "Acme", 0).replace("0900", "0905")), "fedcba9876543210fedcba9876543210");
    let got = super::shop::daily_backup(&lib, &Default::default(), &Who::new("sam", "PC-A"), &clock).unwrap();
    assert!(matches!(got, Daily::Taken(_)), "a file only named like today's backup stopped it: {got:?}");
    let _ = std::fs::remove_dir_all(&d);
}

/// Review S1: two PCs of their own sharing one second place on the NAS,
/// with Libraries of the same name: each counts, copies and removes only
/// its own backups there, and never the other's `.part` file.
#[test]
fn two_libraries_sharing_a_second_place_never_touch_each_others_backups() {
    let d = dir("backup_two_libraries");
    let clock = Clock::at(1_794_216_000);
    let nas = d.join("NAS");
    std::fs::create_dir(&nas).unwrap();
    let mut pcs: Vec<Session> = ["a", "b"]
        .iter()
        .map(|pc| {
            std::fs::create_dir_all(d.join(pc)).unwrap();
            let mut s = Session::new(stock_ctx(&d.join(pc)));
            s.ctx.clock = clock.clone();
            s.ctx.cfg.backups = crate::backup::Settings { keep_days: 1, second_place: nas.display().to_string() };
            s
        })
        .collect();
    let a = call(&mut pcs[0], "shop", None, json!({"mode": "backup"}));
    assert!(nas.join(file_of(&a)).exists(), "{a}");
    // PC-A's copy of its next backup is under way when PC-B backs up.
    let a_lib = pcs[0].ctx.library_dir.clone();
    let a_id = crate::backup::library_id(&a_lib).unwrap().unwrap();
    let a_part = nas.join(format!("Backup library {} 2026-11-10 0920 PC-A.zip.PC-A-1-1.part", &a_id[..8]));
    std::fs::write(&a_part, b"PK copying").unwrap();
    for _ in 0..3 {
        clock.advance(std::time::Duration::from_secs(86400));
        call(&mut pcs[1], "shop", None, json!({"mode": "backup"}));
    }
    assert!(nas.join(file_of(&a)).exists(), "PC-B removed PC-A's backup from the NAS");
    assert!(a_part.exists(), "PC-B removed PC-A's copy under way");
    let b_lib = pcs[1].ctx.library_dir.clone();
    assert_eq!(backup_names(&a_lib, &nas), vec![file_of(&a)]);
    assert_eq!(backup_names(&b_lib, &nas).len(), 1, "PC-B keeps 1 day of its own");
    let _ = std::fs::remove_dir_all(&d);
}

/// BK4: Keep 0 counts as 1 day, so the newest backup is never removed,
/// whatever the clock says; Settings refuse 0.
#[test]
fn keep_is_at_least_one_day_and_the_newest_backup_always_stays() {
    let d = dir("backup_keep0");
    let clock = Clock::at(1_794_216_000);
    let mut s = Session::new(stock_ctx(&d));
    s.ctx.clock = clock.clone();
    s.ctx.cfg.backups.keep_days = 0;
    let lib = s.ctx.library_dir.clone();
    let first = call(&mut s, "shop", None, json!({"mode": "backup"}));
    // A year later, Keep 0: the old one goes, the new one stays.
    clock.advance(std::time::Duration::from_secs(365 * 86400));
    let r = call(&mut s, "shop", None, json!({"mode": "backup"}));
    assert_eq!(r["data"]["removed"].as_array().unwrap().len(), 1, "{r}");
    let backups = d.join("Backups");
    assert_eq!(backup_names(&lib, &backups).len(), 1);
    assert!(!Path::new(first["data"]["file"].as_str().unwrap()).exists());
    // Then the clock goes back two years: the backup there stays.
    s.ctx.clock = Clock::at(clock.now() - 2 * 365 * 86400);
    call(&mut s, "shop", None, json!({"mode": "backup"}));
    assert_eq!(backup_names(&lib, &backups).len(), 2, "the newest backup was removed by a clock that went back");
    let mut own = s.ctx.cfg.backups.clone();
    let e = super::shop::set_backup_settings(&lib, &mut own, &s.ctx.who, &crate::backup::Settings { keep_days: 0, second_place: String::new() }, crate::updates::VERSION).unwrap_err();
    assert!(e.contains("1 to 3650"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

/// BK5: with a second place set, each backup is copied there too, and its
/// own old backups go past Keep. A second place that's missing or can't be
/// written is reported, and the backup is taken anyway; nothing is made in
/// its place.
#[test]
fn the_second_place_gets_a_copy_and_one_that_cant_be_reached_is_reported() {
    let d = dir("backup_second");
    let clock = Clock::at(1_794_216_000);
    let (mut s, lib) = backup_shop(&d, &clock);
    give_id(&lib);
    let nas = d.join("NAS backups");
    std::fs::create_dir(&nas).unwrap();
    marked_zip(&nas.join(old_backup(&clock, "Acme", 40)), TEST_ID);
    std::fs::write(nas.join("Other things.zip"), b"not ours").unwrap();
    let mut own = crate::backup::Settings::default();
    let set = |place: &Path, who: &Who, own: &mut crate::backup::Settings| super::shop::set_backup_settings(&lib, own, who, &crate::backup::Settings { keep_days: 1, second_place: place.display().to_string() }, crate::updates::VERSION);
    // Only the admin PC changes shop settings (SH3).
    let e = set(&nas, &Who::new("kim", "PC-B"), &mut own).unwrap_err();
    assert!(e.contains("only on the admin PC") && e.contains("PC-A"), "{e}");
    // Never inside the Library.
    let e = set(&lib.join("Jobs"), &Who::new("sam", "PC-A"), &mut own).unwrap_err();
    assert!(e.contains("in the Library"), "{e}");
    assert!(set(&nas, &Who::new("sam", "PC-A"), &mut own).unwrap(), "the shop's settings, not this PC's");
    let r = call(&mut s, "shop", None, json!({"mode": "backup"}));
    let zip = PathBuf::from(r["data"]["file"].as_str().unwrap());
    let copy = nas.join(zip.file_name().unwrap());
    assert_eq!(r["data"]["second_place"]["copied_to"], copy.display().to_string(), "{r}");
    assert_eq!(std::fs::read(&copy).unwrap(), std::fs::read(&zip).unwrap());
    assert!(!nas.join(old_backup(&clock, "Acme", 40)).exists(), "the second place's old backup wasn't removed");
    assert_eq!(std::fs::read(nas.join("Other things.zip")).unwrap(), b"not ours");
    // The NAS is gone: said, never fatal, nothing made in its place.
    std::fs::rename(&nas, d.join("NAS unplugged")).unwrap();
    let r = call(&mut s, "shop", None, json!({"mode": "backup"}));
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("can't be reached") && m.contains(&nas.display().to_string()), "{m}");
    assert!(r["data"]["second_place"]["problem"].is_string() && Path::new(r["data"]["file"].as_str().unwrap()).exists(), "{r}");
    assert!(!nas.exists(), "a second place that can't be reached was made");
    // A second place this PC can only read.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::rename(d.join("NAS unplugged"), &nas).unwrap();
        std::fs::set_permissions(&nas, std::fs::Permissions::from_mode(0o555)).unwrap();
        if std::fs::write(nas.join("probe"), "").is_err() {
            let r = call(&mut s, "shop", None, json!({"mode": "backup"}));
            let m = r["message"].as_str().unwrap();
            assert!(m.contains("couldn't be copied") && Path::new(r["data"]["file"].as_str().unwrap()).exists(), "{m}");
        }
        std::fs::set_permissions(&nas, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// Review S3: a file of the same name already in the second place is never
/// replaced: it's reported, and the backup stands in Backups.
#[test]
fn a_file_of_the_same_name_in_the_second_place_is_never_replaced() {
    let d = dir("backup_second_clash");
    let clock = Clock::at(1_794_216_000);
    let mut s = Session::new(stock_ctx(&d));
    s.ctx.clock = clock.clone();
    let nas = d.join("NAS");
    std::fs::create_dir(&nas).unwrap();
    s.ctx.cfg.backups.second_place = nas.display().to_string();
    let lib = s.ctx.library_dir.clone();
    give_id(&lib);
    // The name this PC's backup will have, taken in the NAS by another file.
    let name = old_backup(&clock, "library", 0).replace("0900", "0920").replace("PC-A", &crate::shared::file_safe(&s.ctx.who.pc));
    std::fs::write(nas.join(&name), b"someone else's file").unwrap();
    let r = call(&mut s, "shop", None, json!({"mode": "backup"}));
    assert_eq!(file_of(&r), name, "{r}");
    let e = r["data"]["second_place"]["problem"].as_str().unwrap_or_default();
    assert!(e.contains("already holds another file"), "{r}");
    assert_eq!(std::fs::read(nas.join(&name)).unwrap(), b"someone else's file", "the second place's file was replaced");
    assert!(std::fs::read_dir(&nas).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".part")), "a .part was left");
    let _ = std::fs::remove_dir_all(&d);
}

/// BK5, review S12: when the PC that took today's backup stopped before
/// copying it to the second place (or the place was down), the next PC to
/// open the program copies it.
#[test]
fn a_backup_missing_from_the_second_place_is_copied_by_the_next_pc() {
    use crate::backup::Daily;
    let d = dir("backup_second_retry");
    let clock = Clock::at(1_794_216_000);
    let (_s, lib) = backup_shop(&d, &clock);
    let nas = d.join("NAS");
    let mut own = crate::backup::Settings::default();
    super::shop::set_backup_settings(&lib, &mut own, &Who::new("sam", "PC-A"), &crate::backup::Settings { keep_days: 30, second_place: nas.display().to_string() }, crate::updates::VERSION).unwrap();
    // The NAS is down when PC-A takes the day's backup.
    let Daily::Taken(b) = super::shop::daily_backup(&lib, &own, &Who::new("sam", "PC-A"), &clock).unwrap() else { panic!() };
    assert!(matches!(b.second, Some(Err(_))), "{:?}", b.second);
    std::fs::create_dir(&nas).unwrap();
    clock.advance(std::time::Duration::from_secs(3600));
    match super::shop::daily_backup(&lib, &own, &Who::new("kim", "PC-B"), &clock).unwrap() {
        Daily::AlreadyToday { entry, second: Some(Ok(p)) } => {
            assert_eq!(entry.name, b.entry.name);
            assert_eq!(std::fs::read(&p).unwrap(), std::fs::read(&b.entry.path).unwrap());
        }
        other => panic!("today's backup wasn't copied to the second place: {other:?}"),
    }
    // And the next PC finds it there: nothing more to do.
    assert!(matches!(super::shop::daily_backup(&lib, &own, &Who::new("lee", "PC-C"), &clock).unwrap(), Daily::AlreadyToday { second: Some(Ok(_)), .. }));
    assert_eq!(std::fs::read_dir(&nas).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&d);
}

/// BK3: a backup that stops halfway (a full disk) leaves no backup and no
/// half-written file, and changes nothing in the Library; the day's backup
/// is taken at the next opening. A PC that crashed mid-backup, leaving its
/// lock and its half-written zip, doesn't stop the next PC: the lock is
/// taken over (LB2) and the half zip is cleared, never counted as the day's.
/// Review S6: clearing many half zips on a slow share renews the lock, so
/// the backup still goes through.
#[test]
fn a_backup_that_stops_halfway_leaves_nothing_and_the_next_pc_takes_it() {
    use crate::backup::Daily;
    let d = dir("backup_halfway");
    let clock = Clock::at(1_794_216_000);
    let (_s, lib) = backup_shop(&d, &clock);
    give_id(&lib);
    let own = crate::backup::Settings::default();
    let backups = lib.join("Backups");
    let before = files_under(&lib);
    crate::backup::STOP_AFTER.with(|c| c.set(Some(2)));
    let e = super::shop::daily_backup(&lib, &own, &Who::new("sam", "PC-A"), &clock).unwrap_err();
    crate::backup::STOP_AFTER.with(|c| c.set(None));
    assert!(e.contains("No backup was taken") && e.contains("halfway"), "{e}");
    assert_eq!(files_under(&lib), before, "a backup that stopped left files or changed the Library");
    // PC-B crashed while zipping: its lock and its half zips are left.
    std::fs::write(lib.join(crate::shared::LOCK_FILE), r#"{"user":"kim","pc":"PC-B","process":7,"since":0,"token":"PC-B-7-0"}"#).unwrap();
    let halves: Vec<PathBuf> = (0..6).map(|i| backups.join(format!("{}.PC-B-7-{i}.part", old_backup(&clock, "Acme", 0)))).collect();
    for h in &halves {
        std::fs::write(h, b"PK half").unwrap();
    }
    // Another Library's half zip in the same folder stays.
    let theirs = backups.join("Backup Acme 99999999 2026-11-09 0920 PC-B.zip.PC-B-7-9.part");
    std::fs::write(&theirs, b"PK theirs").unwrap();
    // PC-C opens: it takes the abandoned lock over (after 3 s here), with
    // 30 s to write, then takes the day's backup under it. The share is
    // slow: each half zip takes 9 s to clear (played as gone by, not slept,
    // so a loaded machine's own delays don't count against it): 54 s in all,
    // past the 30 s, so only renewing as it goes keeps the lock.
    let hold = std::time::Duration::from_secs(30);
    let lock = crate::shared::WriteLock::take_holding(&lib, std::time::Duration::from_secs(3), hold, std::time::Duration::from_secs(30)).unwrap();
    crate::shared::hooks::set(move |s| {
        if s == "backup: part cleared" {
            crate::shared::play_time(hold * 3 / 10);
        }
    });
    let got = super::shop::daily_backup(&lib, &own, &Who::new("lee", "PC-C"), &clock);
    crate::shared::hooks::clear();
    drop(lock);
    let Daily::Taken(b) = got.unwrap() else { panic!("a crashed PC's half zip counted as the day's backup") };
    assert_eq!(backup_names(&lib, &backups), vec![b.entry.name.clone()]);
    assert!(halves.iter().all(|h| !h.exists()), "a half-written zip was left");
    assert!(theirs.exists(), "another Library's half zip was removed");
    assert!(!zip_files(&b.entry.path).keys().any(|k| k.starts_with("library.lock")));
    let _ = std::fs::remove_dir_all(&d);
}

/// Review S4: a file or folder that can't be read, or a file that changes
/// while it's zipped, stops the backup: nothing is published and no old
/// backup is removed.
#[test]
fn a_file_that_cant_be_read_or_changes_stops_the_backup() {
    let d = dir("backup_unreadable");
    let clock = Clock::at(1_794_216_000);
    let (mut s, lib) = backup_shop(&d, &clock);
    give_id(&lib);
    let backups = lib.join("Backups");
    let mut shop = crate::shop::read(&lib).unwrap().unwrap();
    shop.backups.keep_days = 1;
    let lock = crate::shared::WriteLock::take(&lib).unwrap();
    crate::shop::write(&lib, &shop, &lock, crate::updates::VERSION).unwrap();
    drop(lock);
    let old = old_backup(&clock, "Acme", 5);
    marked_zip(&backups.join(&old), TEST_ID);
    let stopped = |s: &mut Session, what: &str| {
        let e = err(s, "shop", json!({"mode": "backup"}));
        assert!(e.contains("No backup was taken") && e.contains(what), "{e}");
        assert_eq!(backup_names(&lib, &backups), vec![old.clone()], "a backup was published, or the old one removed");
    };
    // A file that changes while it's read, every time.
    let grows = lib.join("Drawings growing.dxf");
    std::fs::write(&grows, b"0\n").unwrap();
    {
        let grows = grows.clone();
        crate::shared::hooks::set(move |s| {
            if s == "backup: file read" {
                use std::io::Write as _;
                let mut f = std::fs::OpenOptions::new().append(true).open(&grows).unwrap();
                f.write_all(b"SECTION\n").unwrap();
            }
        });
    }
    stopped(&mut s, "changed while it was backed up");
    crate::shared::hooks::clear();
    std::fs::remove_file(&grows).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // (Someone allowed to read anyway, as root, can't play this.)
        let locked = lib.join("Locked drawing.dxf");
        std::fs::write(&locked, b"0\nEOF\n").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read(&locked).is_err() {
            stopped(&mut s, "Locked drawing.dxf");
        }
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::remove_file(&locked).unwrap();
        let folder = lib.join("Locked folder");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("part.dxf"), b"0\nEOF\n").unwrap();
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read_dir(&folder).is_err() {
            stopped(&mut s, "Locked folder");
        }
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    // Readable again: it goes through.
    call(&mut s, "shop", None, json!({"mode": "backup"}));
    assert_eq!(backup_names(&lib, &backups).len(), 1);
    let _ = std::fs::remove_dir_all(&d);
}

/// Review S2: a Backups folder that is a link to somewhere else is refused
/// before anything is looked at or changed there.
#[cfg(unix)]
#[test]
fn a_backups_folder_that_links_elsewhere_is_refused() {
    let d = dir("backup_linked");
    let clock = Clock::at(1_794_216_000);
    let (mut s, lib) = backup_shop(&d, &clock);
    give_id(&lib);
    let elsewhere = d.join("Other Library backups");
    std::fs::create_dir(&elsewhere).unwrap();
    for k in [40, 41] {
        marked_zip(&elsewhere.join(old_backup(&clock, "Acme", k)), TEST_ID);
    }
    let held = files_under(&elsewhere);
    std::fs::remove_dir(lib.join("Backups")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, lib.join("Backups")).unwrap();
    let e = err(&mut s, "shop", json!({"mode": "backup"}));
    assert!(e.contains("is a link to another folder") && e.contains("Backups"), "{e}");
    let e = super::shop::daily_backup(&lib, &Default::default(), &Who::new("sam", "PC-A"), &clock).unwrap_err();
    assert!(e.contains("is a link"), "{e}");
    assert_eq!(files_under(&elsewhere), held, "something was changed through the link");
    let _ = std::fs::remove_dir_all(&d);
}

/// BK6: a PC of its own backs its Library up into a Backups folder beside
/// it (never inside it), with Keep from its own settings. An empty Library
/// is backed up too; one that can't be reached is refused, naming it, and
/// nothing is made. Review S5: a Library named Backups is refused.
#[test]
fn a_pc_of_its_own_backs_up_beside_its_library() {
    let d = dir("backup_own");
    let clock = Clock::at(1_794_216_000);
    let mut s = Session::new(stock_ctx(&d));
    s.ctx.clock = clock.clone();
    let lib = s.ctx.library_dir.clone();
    let r = call(&mut s, "shop", None, json!({"mode": "backup"}));
    let zip = PathBuf::from(r["data"]["file"].as_str().unwrap());
    assert_eq!(zip.parent().unwrap(), d.join("Backups"), "{r}");
    assert!(!lib.join("Backups").exists(), "made a Backups folder inside the Library");
    let inside = zip_files(&zip);
    assert_eq!(inside.keys().filter(|k| !k.ends_with('/')).count(), files_under(&lib).len(), "{:?}", inside.keys());
    let st = call(&mut s, "shop", None, json!({}));
    assert_eq!(st["data"]["backups"]["folder"], d.join("Backups").display().to_string(), "{st}");
    assert_eq!(st["data"]["backups"]["count"], 1, "{st}");
    // Its own settings, not a shop's.
    let mut own = s.ctx.cfg.backups.clone();
    assert!(!super::shop::set_backup_settings(&lib, &mut own, &s.ctx.who, &crate::backup::Settings { keep_days: 7, second_place: String::new() }, crate::updates::VERSION).unwrap());
    assert_eq!(own.keep_days, 7);
    // A Library named Backups would back up into itself.
    let named = d.join("Other").join("Backups");
    crate::library::create(&named).unwrap();
    s.ctx.library_dir = named.clone();
    let e = err(&mut s, "shop", json!({"mode": "backup"}));
    assert!(e.contains("the Library itself"), "{e}");
    let wrote: Vec<String> = files_under(&named).into_keys().filter(|k| k.ends_with(".zip") || k.ends_with(".part") || k == crate::backup::ID_FILE).collect();
    assert!(wrote.is_empty(), "a refused backup wrote {wrote:?}");
    // The Library is gone (a drive unplugged): said, nothing made.
    s.ctx.library_dir = lib.clone();
    std::fs::rename(&lib, d.join("moved")).unwrap();
    let e = err(&mut s, "shop", json!({"mode": "backup"}));
    assert!(e.contains(&lib.display().to_string()), "{e}");
    assert!(!lib.exists());
    let _ = std::fs::remove_dir_all(&d);
}

/// Review S7: a backup follows the settings as they are once it holds the
/// write lock: the admin PC set a second place while this PC waited.
#[test]
fn a_backup_follows_the_settings_saved_while_it_waited_for_the_lock() {
    let d = dir("backup_waited");
    let clock = Clock::at(1_794_216_000);
    let (_s, lib) = backup_shop(&d, &clock);
    let nas = d.join("NAS");
    std::fs::create_dir(&nas).unwrap();
    let lock = crate::shared::WriteLock::take(&lib).unwrap();
    let (busy, waiting) = std::sync::mpsc::channel::<()>();
    let pc_b = {
        let (lib, clock) = (lib.clone(), clock.clone());
        std::thread::spawn(move || {
            let mut busy = Some(busy);
            crate::shared::hooks::set(move |s| {
                if s == "lock busy"
                    && let Some(b) = busy.take()
                {
                    let _ = b.send(());
                }
            });
            super::shop::backup_now(&lib, &Default::default(), &Who::new("kim", "PC-B"), &clock)
        })
    };
    waiting.recv().unwrap();
    // While PC-B waits, the admin PC sets the second place.
    let mut shop = crate::shop::read(&lib).unwrap().unwrap();
    shop.backups.second_place = nas.display().to_string();
    crate::shop::write(&lib, &shop, &lock, crate::updates::VERSION).unwrap();
    drop(lock);
    let b = pc_b.join().unwrap().unwrap();
    assert!(matches!(&b.second, Some(Ok(p)) if p.starts_with(&nas)), "the backup used the settings from before it waited: {:?}", b.second);
    let _ = std::fs::remove_dir_all(&d);
}

/// Review S13: an agent's backup writes nothing else in the shop (no PC
/// record): recording the PC is for opening the program and `shop` status.
#[test]
fn an_agents_backup_writes_no_pc_record() {
    let d = dir("backup_agent_record");
    let clock = Clock::at(1_794_216_000);
    let (_s, lib) = backup_shop(&d, &clock);
    let mut b = shop_session(&lib, Who::new("kim", "PC-B").as_agent(), &clock);
    let before: Vec<String> = files_under(&lib.join("Shop")).into_keys().collect();
    call(&mut b, "shop", None, json!({"mode": "backup"}));
    assert_eq!(files_under(&lib.join("Shop")).into_keys().collect::<Vec<_>>(), before, "the backup wrote a PC record");
    let _ = std::fs::remove_dir_all(&d);
}

/// Review round 2 (S7): when the next PC copies today's backup to the second
/// place, it tidies that place by Keep as it is once it holds the lock: the
/// admin PC raised Keep while the copy was under way, so nothing goes.
#[test]
fn a_second_place_retry_tidies_by_keep_as_it_is_under_the_lock() {
    use crate::backup::Daily;
    let d = dir("backup_second_keep_now");
    let clock = Clock::at(1_794_216_000);
    let (_s, lib) = backup_shop(&d, &clock);
    give_id(&lib);
    let nas = d.join("NAS");
    let set_keep = |lib: &Path, keep: u32, place: &Path| {
        let lock = crate::shared::WriteLock::take(lib).unwrap();
        let mut shop = crate::shop::read(lib).unwrap().unwrap();
        shop.backups = crate::backup::Settings { keep_days: keep, second_place: place.display().to_string() };
        crate::shop::write(lib, &shop, &lock, crate::updates::VERSION).unwrap();
    };
    set_keep(&lib, 1, &nas);
    let own = crate::backup::Settings::default();
    // The NAS is down when PC-A takes the day's backup.
    let Daily::Taken(b) = super::shop::daily_backup(&lib, &own, &Who::new("sam", "PC-A"), &clock).unwrap() else { panic!() };
    assert!(matches!(b.second, Some(Err(_))));
    std::fs::create_dir(&nas).unwrap();
    let old: Vec<String> = (2..=4).map(|k| old_backup(&clock, "Acme", k)).collect();
    for o in &old {
        marked_zip(&nas.join(o), TEST_ID);
    }
    // PC-B copies it; meanwhile the admin PC raises Keep to 30 days.
    {
        let (lib, nas) = (lib.clone(), nas.clone());
        crate::shared::hooks::set(move |s| {
            if s == "backup: copied to second place" {
                set_keep(&lib, 30, &nas);
            }
        });
    }
    let got = super::shop::daily_backup(&lib, &own, &Who::new("kim", "PC-B"), &clock);
    crate::shared::hooks::clear();
    assert!(matches!(got.unwrap(), Daily::AlreadyToday { second: Some(Ok(_)), .. }));
    for o in &old {
        assert!(nas.join(o).exists(), "{o} was removed by Keep from before the lock");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// UP7 with BK1: a backup only reads the Library, so one whose files a
/// newer version wrote is backed up as it is on an older PC, byte for byte;
/// its own writes (the backup id, the zip) never go over a Library file.
/// Saving Keep or the second place into a shop file a newer version wrote
/// is refused like any other save over it.
#[test]
fn a_library_a_newer_version_wrote_is_backed_up_as_it_is() {
    let d = dir("backup_newer_files");
    let clock = Clock::at(1_794_216_000);
    let (mut s, lib) = backup_shop(&d, &clock);
    // A newer version saved the shop file and the Library's list.
    for f in [crate::shop::FILE, crate::library::INDEX] {
        let t = std::fs::read_to_string(lib.join(f)).unwrap();
        let mut v: serde_json::Map<String, Value> = serde_json::from_str(&t).unwrap();
        v.insert(crate::shared::VERSION_FIELD.into(), json!("9.0.0"));
        std::fs::write(lib.join(f), serde_json::to_string_pretty(&v).unwrap()).unwrap();
    }
    let before = files_under(&lib);
    let r = call(&mut s, "shop", None, json!({"mode": "backup"}));
    let inside = zip_files(Path::new(r["data"]["file"].as_str().unwrap()));
    for f in [crate::shop::FILE, crate::library::INDEX] {
        assert_eq!(inside.get(f), before.get(f), "{f} isn't in the backup as it is");
    }
    let after = files_under(&lib);
    for (k, bytes) in &before {
        assert_eq!(after.get(k), Some(bytes), "{k} changed");
    }
    let mut own = crate::backup::Settings::default();
    let e = super::shop::set_backup_settings(&lib, &mut own, &Who::new("sam", "PC-A"), &crate::backup::Settings { keep_days: 7, second_place: String::new() }, "0.1.0").unwrap_err();
    assert!(e.contains("read-only") && e.contains("9.0.0"), "{e}");
    assert_eq!(std::fs::read(lib.join(crate::shop::FILE)).unwrap(), before[crate::shop::FILE]);
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Joining a shop (spec #178, ticket #182: SH10–SH15): the checks before yes,
// this PC's Library setting, and what is left as it was.
// ---------------------------------------------------------------------------

/// A session as `who` on a PC whose Library folder is `lib`, made empty:
/// a PC that can be reached and is in no shop.
fn pc_session(lib: &Path, who: Who, clock: &Clock) -> Session {
    std::fs::create_dir_all(lib).unwrap();
    shop_session(lib, who, clock)
}

/// A shop Acme started by PC-A in `d/library`, a used Library.
fn acme_shop(d: &Path, clock: &Clock) -> (Session, PathBuf) {
    let mut a = used_library(d, Who::new("sam", "PC-A").as_agent(), clock);
    let lib = a.ctx.library_dir.clone();
    call(&mut a, "setup", None, json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
    (a, lib)
}

/// The shop version in the shop file, as rolling out will set it (ADR 0006).
fn set_shop_version(lib: &Path, v: &str) {
    let f = lib.join(crate::shop::FILE);
    let mut s: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    s["shop_version"] = json!(v);
    std::fs::write(&f, serde_json::to_vec_pretty(&s).unwrap()).unwrap();
}

/// What each check of a join said, by its key.
fn checks_of(r: &Value) -> Vec<(String, bool)> {
    r["data"]["checks"].as_array().unwrap().iter().map(|c| (c["check"].as_str().unwrap().to_string(), c["ok"].as_bool().unwrap())).collect()
}

/// This PC's Library folder setting, as saved in its settings folder.
fn saved_library_setting(s: &Session) -> Option<String> {
    crate::settings::AppSettings::read_from(&s.ctx.pc_dir.join(crate::settings::FILE_NAME)).map(|c| c.library_dir)
}

/// SH10, SH11: PC-B, with a Library of its own on it, joins shop Acme: every
/// check passes and is said, PC-B is in the shop's PCs list, its Library
/// folder setting is the shop folder, and its own Library is left exactly as
/// it was. The shop folder gets nothing but PC-B's record.
#[test]
fn joining_a_shop_from_a_second_pc_lists_it_and_leaves_its_own_library_unchanged() {
    let d = dir("join_second_pc");
    let clock = Clock::at(1_794_216_000); // 2026-11-09 09:20 UTC
    let (mut a, shop) = acme_shop(&d, &clock);
    let pc_b = d.join("pc-b");
    std::fs::create_dir_all(&pc_b).unwrap();
    let mut b = used_library(&pc_b, Who::new("kim", "PC-B").as_agent(), &clock);
    let own = b.ctx.library_dir.clone();
    let own_before = files_under(&own);
    let shop_before = files_under(&shop);
    clock.advance(std::time::Duration::from_secs(600));
    let r = call(&mut b, "setup", None, json!({"join": shop.to_str().unwrap()}));
    let m = r["message"].as_str().unwrap();
    assert!(m.starts_with(&format!("Joined shop Acme in {} (admin PC PC-A)", shop.display())), "{m}");
    for line in ["[ok] ", "can be reached", "It holds a Library.", "shop Acme (admin PC PC-A)", "make, change and remove files", "write lock works"] {
        assert!(m.contains(line), "no {line:?} in {m}");
    }
    assert_eq!(checks_of(&r), [("reachable", true), ("library", true), ("shop", true), ("write", true), ("lock", true), ("version", true)].map(|(k, ok)| (k.to_string(), ok)), "{r}");
    // No shop version yet: nothing compared, and that is said.
    assert!(r["data"]["shop_version"].is_null() && r["data"]["update"].is_null() && m.contains("[!!] The shop has no shop version yet, so no version was compared"), "{r}");
    assert_eq!(r["data"]["already_in_shop"], false, "{r}");
    // This PC works in the shop from now on, and its setting says so.
    assert_eq!(b.ctx.library_dir, shop);
    assert_eq!(saved_library_setting(&b), Some(shop.display().to_string()));
    // PC-A sees PC-B in the shop.
    let st = call(&mut a, "shop", None, json!({}));
    let pb = st["data"]["pcs"].as_array().unwrap().iter().find(|p| p["pc"] == "PC-B").cloned().unwrap_or_else(|| panic!("PC-B isn't listed: {st}"));
    assert_eq!((pb["user"].as_str(), pb["last_seen"].as_str()), (Some("kim"), Some("2026-11-09 09:30")), "{pb}");
    // PC-B's own Library: not a byte changed, nothing added or taken away.
    assert_eq!(files_under(&own), own_before, "joining a shop changed this PC's own Library");
    // The shop folder: only PC-B's record is new; no lock or check file left.
    let after = files_under(&shop);
    let new: Vec<&String> = after.keys().filter(|k| !shop_before.contains_key(*k)).collect();
    assert!(new.len() == 1 && new[0].starts_with("Shop"), "{new:?}");
    for (k, v) in &shop_before {
        if !k.starts_with("Shop") {
            assert_eq!(after.get(k), Some(v), "{k} changed in the shop folder");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// SH10 (MA28): a PC's own materials join the shop's list when it joins.
#[test]
fn joining_a_shop_brings_this_pcs_materials_into_the_shops_list() {
    let d = dir("join_materials");
    let clock = Clock::at(1_794_216_000);
    let (mut a, shop) = acme_shop(&d, &clock);
    let mut pc = pc_without_library(&d);
    pc.ctx.who = Who::new("kim", "PC-B").as_agent();
    call(&mut pc, "material", None, json!({"mode": "add", "name": "DEMO 316", "standard": "stainless"}));
    let r = call(&mut pc, "setup", None, json!({"join": shop.to_str().unwrap()}));
    assert_eq!(r["materials_joined"], "This PC's materials joined the Library's material list: added DEMO 316.", "{r}");
    assert!(material_names(&mut a).contains(&"DEMO 316".to_string()), "{:?}", material_names(&mut a));
    let _ = std::fs::remove_dir_all(&d);
}

/// SH11: what a join refuses, each saying what to fix and listing the
/// checks made, with nothing changed: this PC's setting and Library stay,
/// and nothing is made in the folder.
#[test]
fn joining_refuses_a_folder_it_cant_use_and_makes_nothing_there() {
    let d = dir("join_refusals");
    let clock = Clock::at(1_794_216_000);
    let pc_b = d.join("pc-b");
    std::fs::create_dir_all(&pc_b).unwrap();
    let mut b = used_library(&pc_b, Who::new("kim", "PC-B").as_agent(), &clock);
    let own = b.ctx.library_dir.clone();
    let unchanged = |b: &Session| {
        assert_eq!(b.ctx.library_dir, own, "the session left its Library");
        assert_eq!(saved_library_setting(b), None, "this PC's settings were written");
    };
    // A folder that doesn't exist (the share is down, or a typing slip).
    let gone = d.join("srv").join("Nesting");
    let e = err(&mut b, "setup", json!({"join": gone.to_str().unwrap()}));
    assert!(e.starts_with("Not joined:") && e.contains(&format!("{} can't be reached", gone.display())) && e.contains("Check the folder's name") && e.contains("[no]"), "{e}");
    assert!(!d.join("srv").exists(), "something was made in place of the share");
    unchanged(&b);
    // A folder with other files, but no Library.
    let other = d.join("Drawings");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("bracket.dxf"), "0\nEOF\n").unwrap();
    let e = err(&mut b, "setup", json!({"join": other.to_str().unwrap()}));
    assert!(e.contains("holds no Library") && e.contains("[ok]") && e.contains("[no]"), "{e}");
    assert_eq!(files_under(&other).len(), 1);
    unchanged(&b);
    // A Library that isn't a shop: start the shop there first.
    let plain = d.join("Plain");
    crate::library::create(&plain).unwrap();
    let before = files_under(&plain);
    let e = err(&mut b, "setup", json!({"join": plain.to_str().unwrap()}));
    assert!(e.contains("holds a Library but no shop") && e.contains("setup --start"), "{e}");
    assert_eq!(files_under(&plain), before);
    unchanged(&b);
    // Nothing given, or both start= and join=.
    let e = err(&mut b, "setup", json!({"join": "  "}));
    assert!(e.contains("Give the shop folder"), "{e}");
    let e = err(&mut b, "setup", json!({"join": plain.to_str().unwrap(), "start": plain.to_str().unwrap(), "name": "Acme"}));
    assert!(e.contains("not both"), "{e}");
    unchanged(&b);
    let _ = std::fs::remove_dir_all(&d);
}

/// SH11: a shop folder this PC can only read is refused at the write lock,
/// saying the shop's group needs Modify rights; nothing is made there.
#[cfg(unix)]
#[test]
fn joining_a_shop_folder_this_pc_cant_write_to_is_refused_and_nothing_is_made() {
    use std::os::unix::fs::PermissionsExt;
    let d = dir("join_read_only");
    let clock = Clock::at(1_794_216_000);
    let (_a, shop) = acme_shop(&d, &clock);
    let mut b = pc_session(&d.join("pc-b-none"), Who::new("kim", "PC-B").as_agent(), &clock);
    let before = files_under(&shop);
    std::fs::set_permissions(&shop, std::fs::Permissions::from_mode(0o555)).unwrap();
    // (Someone allowed to write anyway, as root, can't play this PC.)
    if std::fs::write(shop.join("probe"), "").is_err() {
        let e = err(&mut b, "setup", json!({"join": shop.to_str().unwrap()}));
        assert!(e.starts_with("Not joined:") && e.contains("write lock") && e.contains("Modify rights") && e.contains("Nothing was changed"), "{e}");
        assert!(e.contains("[ok] It holds a Library.") && e.contains("[no] This PC can't take"), "{e}");
        assert_eq!(saved_library_setting(&b), None);
    }
    std::fs::set_permissions(&shop, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(files_under(&shop), before, "a refused join left something in the shop folder");
    let _ = std::fs::remove_dir_all(&d);
}

/// SH12: the shop version against this PC's: an older PC may join and is
/// told to update; a newer one is told the admin PC decides; the same says
/// so; versions are compared as numbers (0.10.0 is newer than 0.9.0).
#[test]
fn joining_compares_this_pcs_version_with_the_shops() {
    let d = dir("join_versions");
    let clock = Clock::at(1_794_216_000);
    let (_a, shop) = acme_shop(&d, &clock);
    set_shop_version(&shop, "0.9.0");
    for (mine, said, update) in [
        ("0.4.0", "This PC runs 0.4.0, older than the shop version 0.9.0. It may join.", Some("Update this PC: the shop is on 0.9.0.")),
        ("0.9.0", "This PC runs the shop version, 0.9.0.", None),
        ("0.10.0", "This PC runs 0.10.0, newer than the shop version 0.9.0. The admin PC decides", None),
    ] {
        let mut b = pc_session(&d.join(format!("pc-{mine}")), Who::new("kim", "PC-B").as_agent(), &clock);
        b.ctx.version = mine.into();
        let r = call(&mut b, "setup", None, json!({"join": shop.to_str().unwrap()}));
        let m = r["message"].as_str().unwrap();
        assert!(m.contains(said), "{mine}: {m}");
        assert_eq!(r["data"]["update"].as_str(), update, "{mine}: {r}");
        assert_eq!((r["data"]["shop_version"].as_str(), r["data"]["this_pc_version"].as_str()), (Some("0.9.0"), Some(mine)), "{r}");
        assert!(checks_of(&r).contains(&("version".to_string(), true)), "{r}");
        if let Some(u) = update {
            assert!(m.starts_with("Joined shop Acme") && m.contains(u), "{m}");
        }
    }
    assert_eq!(crate::shared::version_order("0.9", "0.9.0"), Some(std::cmp::Ordering::Equal));
    assert_eq!(crate::shared::version_order("0.10.0-rc1", "0.9.0"), Some(std::cmp::Ordering::Greater));
    // A version that can't be read is not compared, and that is said.
    set_shop_version(&shop, "next");
    let mut b = pc_session(&d.join("pc-odd"), Who::new("kim", "PC-B").as_agent(), &clock);
    let r = call(&mut b, "setup", None, json!({"join": shop.to_str().unwrap()}));
    assert!(r["message"].as_str().unwrap().contains("The shop version next and this PC's 0.") && r["data"]["update"].is_null(), "{r}");
    let _ = std::fs::remove_dir_all(&d);
}

/// SH13, SH14: a PC already in the shop, joining it again with the folder
/// typed with a separator at its end and doubled ones, is told so: its
/// setting stays, its record is brought up to date. A PC in another shop
/// leaves it, told which, and how to join it again.
#[test]
fn a_pc_already_in_the_shop_or_in_another_is_told_so() {
    let d = dir("join_again");
    let clock = Clock::at(1_794_216_000);
    let (mut a, shop) = acme_shop(&d, &clock);
    let typed = format!("{}//", shop.display()).replacen('/', "//", 1);
    let r = call(&mut a, "setup", None, json!({"join": typed}));
    let m = r["message"].as_str().unwrap();
    assert!(m.starts_with(&format!("This PC is already in shop Acme ({})", shop.display())), "{m}");
    assert_eq!((r["data"]["already_in_shop"].as_bool(), r["data"]["folder"].as_str()), (Some(true), Some(shop.to_str().unwrap())), "{r}");
    assert_eq!(saved_library_setting(&a), None, "the setting was written for a PC already in the shop");
    assert_eq!(a.ctx.library_dir, shop);
    // PC-B is in shop Other, its own folder. Joining Acme is refused until
    // leaving Other is asked for, with nothing written anywhere first.
    let pc_b = d.join("pc-b");
    std::fs::create_dir_all(&pc_b).unwrap();
    let mut b = used_library(&pc_b, Who::new("kim", "PC-B").as_agent(), &clock);
    let other = b.ctx.library_dir.clone();
    call(&mut b, "setup", None, json!({"start": other.to_str().unwrap(), "name": "Other"}));
    let (acme_before, other_before) = (files_under(&shop), files_under(&other));
    let e = err(&mut b, "setup", json!({"join": shop.to_str().unwrap()}));
    assert!(e.contains(&format!("This PC is in shop Other ({})", other.display())) && e.contains("leave=true") && e.contains("--leave") && e.contains("[no]"), "{e}");
    assert_eq!((files_under(&shop), files_under(&other)), (acme_before, other_before), "a join that wasn't asked to leave wrote something");
    assert_eq!(b.ctx.library_dir, other);
    let r = call(&mut b, "setup", None, json!({"join": shop.to_str().unwrap(), "leave": true}));
    let m = r["message"].as_str().unwrap();
    assert!(m.contains(&format!("It left shop Other ({})", other.display())) && m.contains(&format!("setup --join {} --leave", other.display())), "{m}");
    assert_eq!(r["data"]["left_shop"]["name"], "Other", "{r}");
    assert_eq!(b.ctx.library_dir, shop);
    let _ = std::fs::remove_dir_all(&d);
}

/// SH11 (LB1): two PCs joining the shop at the same moment both get in,
/// one after the other under the write lock; neither leaves a lock or a
/// check file behind.
#[test]
fn two_pcs_joining_at_once_both_get_in() {
    let d = dir("join_two_at_once");
    let clock = Clock::at(1_794_216_000);
    let (mut a, shop) = acme_shop(&d, &clock);
    let go = std::sync::Arc::new(std::sync::Barrier::new(2));
    std::thread::scope(|t| {
        for pc in ["PC-B", "PC-C"] {
            let (shop, clock, go, d) = (&shop, &clock, go.clone(), &d);
            t.spawn(move || {
                let mut s = pc_session(&d.join(pc), Who::new("kim", pc).as_agent(), clock);
                go.wait();
                let r = call(&mut s, "setup", None, json!({"join": shop.to_str().unwrap()}));
                assert_eq!(r["data"]["this_pc_recorded"], true, "{r}");
                assert_eq!(&s.ctx.library_dir, shop);
            });
        }
    });
    let st = call(&mut a, "shop", None, json!({}));
    let pcs: Vec<&str> = st["data"]["pcs"].as_array().unwrap().iter().map(|p| p["pc"].as_str().unwrap()).collect();
    assert_eq!(pcs, ["PC-A", "PC-B", "PC-C"], "{st}");
    let left: Vec<String> = std::fs::read_dir(&shop).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".tmp") || n.ends_with(".lock")).collect();
    assert!(left.is_empty(), "{left:?}");
    let _ = std::fs::remove_dir_all(&d);
}

/// SH15: `nestpro setup --join` exits non-zero on a refusal, and 2 when the
/// arguments are wrong; the refusal it prints lists each check (above).
#[test]
fn the_command_line_join_exits_non_zero_on_a_refusal() {
    let d = dir("join_cli");
    let gone = d.join("srv").join("Nesting");
    let argv = |rest: &[&str]| ["nestpro", "setup"].iter().chain(rest).map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(crate::cli::main(argv(&["--join", gone.to_str().unwrap(), "--text"])), 1);
    assert_eq!(crate::cli::main(argv(&["--join"])), 2);
    assert!(!d.join("srv").exists());
    let _ = std::fs::remove_dir_all(&d);
}


// ---------------------------------------------------------------------------
// Joining a shop, review round 1 (ticket #182): what a join leaves behind,
// writes first, saves, and keeps open.
// ---------------------------------------------------------------------------

/// SH11: a share that lets this PC make files but not remove them. The check
/// file is made, then the folder becomes read-only for this PC (`at`: before
/// the check file is renamed into place, or once it is there): the join is
/// refused, and the refusal names exactly what it couldn't remove (the check
/// file or its temporary copy, and the write lock), which are there.
#[cfg(unix)]
#[test]
fn a_refused_join_names_what_it_couldnt_remove() {
    use std::os::unix::fs::PermissionsExt;
    for at in ["lock checked", "join check file written"] {
        let d = dir(&format!("join_left_{}", at.replace(' ', "_")));
        let clock = Clock::at(1_794_216_000);
        let (_a, shop) = acme_shop(&d, &clock);
        // (Someone allowed to write anyway, as root, can't play this PC.)
        let ro = d.join("read-only");
        std::fs::create_dir_all(&ro).unwrap();
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
        let root = std::fs::write(ro.join("probe"), "").is_ok();
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
        if root {
            let _ = std::fs::remove_dir_all(&d);
            return;
        }
        let mut b = pc_session(&d.join("pc-b"), Who::new("kim", "PC-B").as_agent(), &clock);
        let ro = shop.clone();
        crate::shared::hooks::set(move |step| {
            if step == at {
                std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
            }
        });
        let r = b.call("setup", None, &json!({"join": shop.to_str().unwrap()}));
        crate::shared::hooks::clear();
        std::fs::set_permissions(&shop, std::fs::Permissions::from_mode(0o755)).unwrap();
        let e = r.err().unwrap_or_else(|| panic!("{at}: a join that couldn't write was not refused"));
        assert!(e.starts_with("Not joined:") && e.contains("couldn't remove what it made") && !e.contains("nothing was made"), "{at}: {e}");
        let left: Vec<String> = std::fs::read_dir(&shop).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("join-check-") || n == crate::shared::LOCK_FILE).collect();
        assert!(left.iter().any(|n| n == crate::shared::LOCK_FILE) && left.iter().any(|n| n.starts_with("join-check-")), "{at}: {left:?}");
        for n in &left {
            assert!(e.contains(&shop.join(n).display().to_string()), "{at}: {n} isn't named in: {e}");
        }
        assert_eq!(saved_library_setting(&b), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// SH9 (SH11): a shop whose Shop folder this PC can't write to is refused
/// at the check, naming that folder (its record would go there); one where
/// only this PC's record can't be written is joined, saying so, with Add this
/// PC to try again.
#[cfg(unix)]
#[test]
fn joining_checks_the_shop_folder_where_this_pcs_record_goes() {
    use std::os::unix::fs::PermissionsExt;
    let d = dir("join_shop_folder");
    let clock = Clock::at(1_794_216_000);
    let (_a, shop) = acme_shop(&d, &clock);
    let pcs = shop.join(crate::shop::PCS);
    std::fs::set_permissions(&pcs, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(pcs.join("probe"), "").is_err() {
        let mut b = pc_session(&d.join("pc-b"), Who::new("kim", "PC-B").as_agent(), &clock);
        let e = err(&mut b, "setup", json!({"join": shop.to_str().unwrap()}));
        assert!(e.contains(&format!("This PC can't write in {}", pcs.display())) && e.contains("nothing was made"), "{e}");
        assert_eq!(saved_library_setting(&b), None);
    }
    std::fs::set_permissions(&pcs, std::fs::Permissions::from_mode(0o755)).unwrap();
    // This PC's record can't be written (something else has its name).
    std::fs::create_dir_all(crate::shop::record_file(&shop, "PC-C").join("in-the-way")).unwrap();
    let mut c = pc_session(&d.join("pc-c"), Who::new("lee", "PC-C").as_agent(), &clock);
    let r = call(&mut c, "setup", None, json!({"join": shop.to_str().unwrap()}));
    let m = r["message"].as_str().unwrap();
    assert!(m.starts_with("Joined shop Acme") && m.contains("[!!] PC-C couldn't be added to the shop's PCs list") && m.contains("Add this PC"), "{m}");
    assert_eq!((r["data"]["this_pc_recorded"].as_bool(), c.ctx.library_dir == shop), (Some(false), true), "{r}");
    assert!(checks_of(&r).contains(&("pc".to_string(), true)), "{r}");
    let _ = std::fs::remove_dir_all(&d);
}

/// SH10: when this PC's materials can't join the shop's list (its Sheets
/// folder is read-only for this PC), the join says so and when they will.
#[cfg(unix)]
#[test]
fn a_material_list_that_cant_be_joined_is_said() {
    use std::os::unix::fs::PermissionsExt;
    let d = dir("join_materials_fail");
    let clock = Clock::at(1_794_216_000);
    let (_a, shop) = acme_shop(&d, &clock);
    let sheets = shop.join(crate::stock::FOLDER);
    std::fs::set_permissions(&sheets, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(sheets.join("probe"), "").is_err() {
        let mut pc = pc_without_library(&d);
        pc.ctx.who = Who::new("kim", "PC-B").as_agent();
        call(&mut pc, "material", None, json!({"mode": "add", "name": "DEMO 316", "standard": "stainless"}));
        let r = call(&mut pc, "setup", None, json!({"join": shop.to_str().unwrap()}));
        let n = r["materials_not_joined"].as_str().unwrap_or_else(|| panic!("no materials_not_joined: {r}"));
        assert!(n.contains("couldn't join the shop's material list") && n.contains("next time the list is read"), "{n}");
        assert!(r["materials_joined"].is_null(), "{r}");
    }
    std::fs::set_permissions(&sheets, std::fs::Permissions::from_mode(0o755)).unwrap();
    let _ = std::fs::remove_dir_all(&d);
}

/// SH10: when this PC's settings can't be saved, the join is refused and
/// this PC is taken off the shop's PCs list again: the shop never lists a
/// PC that isn't in it.
#[test]
fn a_join_whose_settings_cant_be_saved_takes_this_pc_off_the_list() {
    let d = dir("join_settings_fail");
    let clock = Clock::at(1_794_216_000);
    let (mut a, shop) = acme_shop(&d, &clock);
    let mut b = pc_session(&d.join("pc-b"), Who::new("kim", "PC-B").as_agent(), &clock);
    // Its settings folder is a file: nothing can be saved in it.
    b.ctx.pc_dir = d.join("settings-is-a-file");
    std::fs::write(&b.ctx.pc_dir, "").unwrap();
    let e = err(&mut b, "setup", json!({"join": shop.to_str().unwrap()}));
    assert!(e.starts_with("Not joined shop Acme") && e.contains("can't be saved") && e.contains("PC-B was taken off its PCs list again"), "{e}");
    assert_eq!(b.ctx.library_dir, d.join("pc-b"));
    let st = call(&mut a, "shop", None, json!({}));
    let pcs: Vec<&str> = st["data"]["pcs"].as_array().unwrap().iter().map(|p| p["pc"].as_str().unwrap()).collect();
    assert_eq!(pcs, ["PC-A"], "{st}");
    let _ = std::fs::remove_dir_all(&d);
}

/// SH10: joining closes the job open in the session, its undo steps and
/// its stock booking: they are the old Library's, and a save afterwards
/// never goes into the shop's Library as that job.
#[test]
fn joining_closes_the_job_open_in_the_session() {
    let d = dir("join_closes_job");
    let clock = Clock::at(1_794_216_000);
    let (_a, shop) = acme_shop(&d, &clock);
    let pc_b = d.join("pc-b");
    std::fs::create_dir_all(&pc_b).unwrap();
    let mut b = used_library(&pc_b, Who::new("kim", "PC-B").as_agent(), &clock);
    assert!(b.path.is_some() && b.job.is_some());
    let shop_before = files_under(&shop);
    let r = call(&mut b, "setup", None, json!({"join": shop.to_str().unwrap()}));
    assert!(r["message"].as_str().unwrap().contains("was closed: it belongs to the Library this PC left") && r["data"]["closed_job"].is_string(), "{r}");
    assert!(b.job.is_none() && b.path.is_none());
    let e = err(&mut b, "library", json!({"mode": "save-job"}));
    assert!(e.contains("No job open"), "{e}");
    let jobs = |m: &std::collections::BTreeMap<String, Vec<u8>>| m.keys().filter(|k| k.starts_with("Jobs")).cloned().collect::<Vec<_>>();
    assert_eq!(jobs(&files_under(&shop)), jobs(&shop_before), "a job went into the shop's Library");
    let _ = std::fs::remove_dir_all(&d);
}

/// SH11: a refused join writes nothing in this PC's own Library first, not
/// even the material list a Library with none yet would take.
#[test]
fn a_refused_join_writes_nothing_in_this_pcs_own_library() {
    let d = dir("join_reads_only");
    let own = d.join("own");
    crate::library::create(&own).unwrap();
    let before = files_under(&own);
    let mut ctx = Ctx::builtin();
    ctx.library_dir = own.clone();
    ctx.pc_dir = d.join("settings");
    let mut s = Session::new(ctx);
    let e = err(&mut s, "setup", json!({"join": d.join("srv").join("Nesting").to_str().unwrap()}));
    assert!(e.contains("can't be reached"), "{e}");
    assert_eq!(files_under(&own), before, "setup wrote in this PC's own Library");
    let _ = std::fs::remove_dir_all(&d);
}

/// SH10: a folder given as `.` is checked, named and saved as its full path.
#[test]
fn a_relative_folder_is_joined_by_its_full_path() {
    let d = dir("join_relative");
    let mut s = pc_session(&d.join("pc-b"), Who::new("kim", "PC-B").as_agent(), &Clock::at(1_794_216_000));
    let here = std::env::current_dir().unwrap();
    let e = err(&mut s, "setup", json!({"join": "."}));
    assert!(e.contains(&format!("{} ", here.display())) && !e.contains(" . "), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

/// SH12: the shop version is read again under the write lock: a version
/// rolled out while this PC waited for the lock is the one compared.
#[test]
fn joining_compares_the_shop_version_read_under_the_lock() {
    let d = dir("join_version_locked");
    let clock = Clock::at(1_794_216_000);
    let (_a, shop) = acme_shop(&d, &clock);
    set_shop_version(&shop, "0.1.0");
    let mut b = pc_session(&d.join("pc-b"), Who::new("kim", "PC-B").as_agent(), &clock);
    b.ctx.version = "0.4.0".into();
    let s2 = shop.clone();
    crate::shared::hooks::set(move |step| {
        if step == "join locked" {
            set_shop_version(&s2, "0.9.0");
        }
    });
    let r = b.call("setup", None, &json!({"join": shop.to_str().unwrap()}));
    crate::shared::hooks::clear();
    let r = r.unwrap().json;
    assert_eq!((r["data"]["shop_version"].as_str(), r["data"]["update"].as_str()), (Some("0.9.0"), Some("Update this PC: the shop is on 0.9.0.")), "{r}");
    let _ = std::fs::remove_dir_all(&d);
}


// ---------------------------------------------------------------------------
// Joining a shop, review round 2 (ticket #182).
// ---------------------------------------------------------------------------

/// SH11: a `Shop` that isn't a folder this PC can read (a file of that
/// name) fails the check, naming it; nothing is made.
#[test]
fn a_shop_folder_that_isnt_a_folder_fails_the_check() {
    let d = dir("join_shop_not_folder");
    let clock = Clock::at(1_794_216_000);
    let (_a, shop) = acme_shop(&d, &clock);
    let pcs = shop.join(crate::shop::PCS);
    std::fs::remove_dir_all(&pcs).unwrap();
    std::fs::write(&pcs, "not a folder").unwrap();
    let before = files_under(&shop);
    let mut b = pc_session(&d.join("pc-b"), Who::new("kim", "PC-B").as_agent(), &clock);
    let e = err(&mut b, "setup", json!({"join": shop.to_str().unwrap()}));
    assert!(e.contains(&format!("{} isn't a folder this PC can read", pcs.display())) && e.contains("[no]"), "{e}");
    assert_eq!(files_under(&shop), before);
    assert_eq!(saved_library_setting(&b), None);
    let _ = std::fs::remove_dir_all(&d);
}

/// SH15: `--text` prints why this PC's materials couldn't join the shop's
/// list, and what joining it did, beside the message.
#[test]
fn the_text_answer_says_what_happened_to_the_materials() {
    let lines = crate::cli::text_lines(&json!({"message": "Joined shop Acme.", "materials_not_joined": "This PC's materials couldn't join the shop's material list just now (denied).", "data": null}));
    assert_eq!(lines, ["Joined shop Acme.", "This PC's materials couldn't join the shop's material list just now (denied)."]);
    let lines = crate::cli::text_lines(&json!({"message": "Joined shop Acme.", "materials_joined": "This PC's materials joined the Library's material list: added DEMO 316.", "data": null}));
    assert_eq!(lines[1], "This PC's materials joined the Library's material list: added DEMO 316.");
}

/// SH14: a PC whose own shop folder can't be reached can't tell whether it
/// is in a shop: joining another is refused unless leave=true, naming that
/// folder, and nothing is written; with it, the PC joins and says where its
/// Library was. A PC that never had a Library (its own default place, never
/// made) is in no shop and isn't asked.
#[test]
fn a_pc_whose_shop_cant_be_reached_joins_another_only_when_asked() {
    let d = dir("join_current_offline");
    let clock = Clock::at(1_794_216_000);
    let (_a, shop) = acme_shop(&d, &clock);
    let gone = d.join("srv").join("Other");
    let mut b = shop_session(&gone, Who::new("kim", "PC-B").as_agent(), &clock);
    let before = files_under(&shop);
    let e = err(&mut b, "setup", json!({"join": shop.to_str().unwrap()}));
    assert!(e.contains(&format!("This PC's Library folder {} can't be reached, so whether it is in another shop can't be told", gone.display())) && e.contains("leave=true"), "{e}");
    assert_eq!((files_under(&shop), saved_library_setting(&b), b.ctx.library_dir.clone()), (before, None, gone.clone()));
    let r = call(&mut b, "setup", None, json!({"join": shop.to_str().unwrap(), "leave": true}));
    let m = r["message"].as_str().unwrap();
    assert!(m.starts_with("Joined shop Acme") && m.contains(&format!("Its Library was {}, which couldn't be reached", gone.display())), "{m}");
    assert!(r["data"]["left_shop"]["name"].is_null() && r["data"]["left_shop"]["folder"] == gone.display().to_string(), "{r}");
    // A PC that never had a Library joins without being asked.
    let mut c = pc_without_library(&d);
    c.ctx.who = Who::new("lee", "PC-C").as_agent();
    call(&mut c, "setup", None, json!({"join": shop.to_str().unwrap()}));
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Restore (spec #178, BK8–BK13): the admin PC puts a backup back; agents and
// other PCs are refused; other sessions' old jobs never save over it.
// ---------------------------------------------------------------------------

/// The names of the Library's records as an agent lists them.
fn record_names(s: &mut Session) -> Vec<String> {
    let mut n: Vec<String> = call(s, "library", None, json!({"mode": "list"}))["data"].as_array().unwrap().iter().map(|e| format!("{} {}", e["kind"].as_str().unwrap(), e["name"].as_str().unwrap())).collect();
    n.sort();
    n
}

/// The sheet stock's references as an agent lists them.
fn stock_refs(s: &mut Session) -> Vec<String> {
    let mut n: Vec<String> = call(s, "stock", None, json!({"mode": "list", "show_zero": true}))["data"]["sheets"].as_array().unwrap().iter().map(|e| e["ref"].as_str().unwrap().to_string()).collect();
    n.sort();
    n
}

/// Every file under the Library but what a restore keeps as it is (BK10).
fn library_files(lib: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    let kept = ["Updates", "Backups", "Shop", "Holds", "shop.json", "backup-id.txt", "library.lock"];
    files_under(lib).into_iter().filter(|(k, _)| !kept.iter().any(|x| k.split(['/', '\\']).next() == Some(x))).collect()
}

/// A zip in the shop's Backups marked as this Library's backup of the day
/// before `clock`'s, holding `files` (names as given, `/` ending a folder),
/// made by hand: what another tool, or a damaged or made-up backup, holds.
fn crafted_backup(lib: &Path, clock: &Clock, files: &[(&str, &[u8])]) -> String {
    use std::io::Write as _;
    let id = crate::backup::library_id(lib).unwrap().expect("the Library has no backup id yet");
    let day = &clock.stamp(clock.now() - 86400)[..10];
    let name = format!("Backup Acme {} {day} 0800 PC-A.zip", &id[..8]);
    let mut z = zip::ZipWriter::new(std::fs::File::create(lib.join("Backups").join(&name)).unwrap());
    for (n, b) in files {
        if n.ends_with('/') {
            z.add_directory(*n, zip::write::SimpleFileOptions::default()).unwrap();
        } else {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b).unwrap();
        }
    }
    z.set_comment(format!("nestpro-backup id={id}")).unwrap();
    z.finish().unwrap();
    name
}

/// What the admin PC's person does: restore the backup named `name`.
fn restore_as(lib: &Path, pc: &str, name: &str, clock: &Clock) -> Result<super::shop::RestoreDone, String> {
    super::shop::restore(lib, name, &Who::new("sam", pc), clock, crate::updates::VERSION)
}

/// AC 1 (BK8–BK12): restoring a backup brings back its jobs, library parts,
/// stock and other files (names with spaces and accents too), takes out
/// what was made since, and keeps the Library as it was first in a "before
/// restore" backup of its own, which counts as one of its backups. What the
/// shop is now stays: its file (with the restore recorded), each PC's
/// record, Updates, the other backups and the backup id. Agents read it all
/// through `Session::call`; the restore itself is the person's, on the
/// admin PC.
#[test]
fn restoring_a_backup_brings_back_its_jobs_and_stock_and_keeps_what_was_there() {
    let d = dir("restore_brings_back");
    let clock = Clock::at(1_794_216_000); // 2026-11-09 09:20 UTC
    let (mut s, lib) = backup_shop(&d, &clock);
    std::fs::create_dir_all(lib.join("Drawings").join("Größe 2 mm")).unwrap();
    std::fs::write(lib.join("Drawings").join("Größe 2 mm").join("Flansch ø40.dxf"), b"0\nEOF\n").unwrap();
    let r = call(&mut s, "shop", None, json!({"mode": "backup"}));
    let chosen = file_of(&r);
    let then = library_files(&lib);
    let id_before = std::fs::read(lib.join(crate::backup::ID_FILE)).unwrap();
    assert_eq!(record_names(&mut s), ["job DEMO-001 frames", "product DEMO-P1"]);
    assert_eq!(stock_refs(&mut s), ["S1"]);
    // The next day: a new job, new stock, a drawing changed, a file added;
    // and what the shop is now: PC-B joins, a release is rolled out.
    clock.advance(std::time::Duration::from_secs(86400));
    let mut b = shop_session(&lib, Who::new("kim", "PC-B").as_agent(), &clock);
    let jp = d.join("DEMO-002 brackets.snjob");
    call(&mut b, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut b, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 4, "name": "DEMO-P2"}));
    let new_id = call(&mut b, "library", None, json!({"mode": "save-job"}))["data"]["id"].as_u64().unwrap();
    call(&mut b, "stock", None, json!({"mode": "create", "ref": "S2", "w": 1000, "h": 500, "thickness": 3, "qty": 5}));
    call(&mut b, "shop", None, json!({}));
    std::fs::write(lib.join("Drawings").join("Größe 2 mm").join("Flansch ø40.dxf"), b"0\nSECTION\n0\nEOF\n").unwrap();
    std::fs::write(lib.join("Notes from today.txt"), b"made after the backup").unwrap();
    std::fs::write(lib.join("Updates").join("nestpro-0.2.0-full.nupkg"), b"a release").unwrap();
    let now = library_files(&lib);
    assert_eq!(record_names(&mut s), ["job DEMO-001 frames", "job DEMO-002 brackets", "product DEMO-P1"]);
    let shop_name = crate::shop::read(&lib).unwrap().unwrap().name;

    // An agent can't: refused with the reason, nothing changed.
    let e = err(&mut s, "shop", json!({"mode": "restore"}));
    assert!(e.contains("refused for agents") && e.contains("admin PC") && e.contains("Nothing was changed"), "{e}");
    assert_eq!(library_files(&lib), now);

    // The person on the admin PC restores it.
    clock.advance(std::time::Duration::from_secs(3600));
    let done = restore_as(&lib, "PC-A", &chosen, &clock).unwrap();
    assert_eq!(done.done.from.name, chosen);
    assert!(done.second.is_none(), "no second place is set");
    // Its jobs, library parts, stock and files are back, byte for byte;
    // what was made since is gone.
    assert_eq!(record_names(&mut s), ["job DEMO-001 frames", "product DEMO-P1"]);
    assert_eq!(stock_refs(&mut s), ["S1"]);
    let after = library_files(&lib);
    for (k, v) in &then {
        assert_eq!(after.get(k), Some(v), "{k} isn't as it was in the backup");
    }
    let extra: Vec<&String> = after.keys().filter(|k| !then.contains_key(*k)).collect();
    assert!(extra.iter().all(|k| k.ends_with(".deleted")), "files that aren't in the backup: {extra:?}");
    assert!(!lib.join("Notes from today.txt").exists());
    assert_eq!(std::fs::read(lib.join("Drawings").join("Größe 2 mm").join("Flansch ø40.dxf")).unwrap(), b"0\nEOF\n");
    // What the shop is now is kept.
    assert_eq!(std::fs::read(lib.join(crate::backup::ID_FILE)).unwrap(), id_before, "the backup id changed");
    assert_eq!(std::fs::read(lib.join("Updates").join("nestpro-0.2.0-full.nupkg")).unwrap(), b"a release");
    let st = call(&mut s, "shop", None, json!({}));
    let pcs: Vec<&str> = st["data"]["pcs"].as_array().unwrap().iter().map(|p| p["pc"].as_str().unwrap()).collect();
    assert_eq!(pcs, ["PC-A", "PC-B"], "{st}");
    assert_eq!(st["data"]["name"], shop_name.as_str());
    let lr = &st["data"]["last_restore"];
    assert_eq!(lr["backup"], chosen.as_str(), "{st}");
    assert_eq!(lr["restored_to"], "2026-11-09 09:20", "{st}");
    assert_eq!(lr["by"], "sam on PC-A", "{st}");
    assert_eq!(lr["finished"], true, "{st}");
    assert_eq!(lr["notice"], "The shop was restored to 9 Nov 09:20. Reopen your job", "{st}");
    // The Library as it was is in the "before restore" backup, which is one
    // of its backups (Keep counts it), and holds the job and stock made since.
    let before = &done.done.before;
    assert!(before.name.ends_with(" PC-A before restore.zip") && before.before_restore, "{}", before.name);
    assert_eq!(lr["before_restore_backup"], before.name.as_str());
    assert_eq!(backup_names(&lib, &lib.join("Backups")), vec![chosen.clone(), before.name.clone()]);
    let kept = zip_files(&before.path);
    for (k, v) in &now {
        assert_eq!(kept.get(&k.replace('\\', "/")), Some(v), "{k} isn't in the before restore backup as it was");
    }
    // The job made since keeps its number taken (LB16): a job saved now gets
    // another, never the one PC-B's job file still points at.
    let jp3 = d.join("DEMO-003 hinges.snjob");
    call(&mut s, "new", Some(jp3.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 150, "h": 150, "qty": 1, "name": "DEMO-P3"}));
    let third = call(&mut s, "library", None, json!({"mode": "save-job"}))["data"]["id"].as_u64().unwrap();
    assert_ne!(third, new_id, "a job saved after the restore took the number of a job it took out");
    // Nothing is left of the restore's own working folder.
    let left: Vec<String> = std::fs::read_dir(lib.join("Backups")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.ends_with(".zip")).collect();
    assert!(left.is_empty(), "{left:?}");
    let _ = std::fs::remove_dir_all(&d);
}

/// AC 2 (BK8): a restore from another PC, even a person's and even when
/// shop settings are changed from any PC, or from an agent on the admin PC,
/// is refused with the reason. Nothing changes and no backup is taken.
#[test]
fn restore_is_refused_on_other_pcs_and_for_agents() {
    let d = dir("restore_refused");
    let clock = Clock::at(1_794_216_000);
    let (mut s, lib) = backup_shop(&d, &clock);
    let chosen = file_of(&call(&mut s, "shop", None, json!({"mode": "backup"})));
    // Shop settings from any PC: restoring still isn't.
    {
        let lock = crate::shared::WriteLock::take(&lib).unwrap();
        let mut f = crate::shop::read(&lib).unwrap().unwrap();
        f.settings_by = crate::shop::SettingsBy::AnyPc;
        crate::shop::write(&lib, &f, &lock, crate::updates::VERSION).unwrap();
    }
    let before = files_under(&lib);
    let e = restore_as(&lib, "PC-B", &chosen, &clock).err().unwrap();
    assert!(e.contains("only on the admin PC (PC-A)") && e.contains("Nothing was restored"), "{e}");
    let mut b = shop_session(&lib, Who::new("kim", "PC-B").as_agent(), &clock);
    let e = err(&mut b, "shop", json!({"mode": "restore"}));
    assert!(e.contains("refused for agents"), "{e}");
    // An agent on the admin PC itself, through the engine too.
    let e = super::shop::restore(&lib, &chosen, &Who::new("sam", "PC-A").as_agent(), &clock, crate::updates::VERSION).err().unwrap();
    assert_eq!(e, super::shop::AGENT_RESTORE);
    assert_eq!(files_under(&lib), before, "a refused restore changed the shop folder");
    // A Library that is no shop has no admin PC: nothing is restored there.
    let own = d.join("own");
    std::fs::create_dir_all(&own).unwrap();
    crate::library::create(&own.join("Library")).unwrap();
    let e = restore_as(&own.join("Library"), "PC-A", &chosen, &clock).err().unwrap();
    assert!(e.contains("isn't a shop"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

/// AC 3 (BK12, BK13, LB7): another session sees the restore, and a job it
/// had open from before can't save over the Library silently: the save is
/// refused saying someone saved it since, even after a third PC has saved
/// that job again after the restore (its revision never repeats one the old
/// job file read). A job made after the backup, still open on that PC,
/// saves again under its own number, never over another job.
#[test]
fn another_session_sees_the_restore_and_its_old_job_cant_overwrite() {
    let d = dir("restore_old_job");
    let clock = Clock::at(1_794_216_000);
    let (mut a, lib) = backup_shop(&d, &clock);
    let job_id = call(&mut a, "library", None, json!({"mode": "list"}))["data"].as_array().unwrap().iter().find(|e| e["kind"] == "job").unwrap()["id"].as_u64().unwrap();
    let chosen = file_of(&call(&mut a, "shop", None, json!({"mode": "backup"})));
    clock.advance(std::time::Duration::from_secs(3600));
    // After the backup, PC-A saves the job again; PC-B then opens it, and
    // makes a job of its own.
    call(&mut a, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100, "qty": 1, "name": "DEMO-PA"}));
    call(&mut a, "library", None, json!({"mode": "save-job"}));
    let mut b = shop_session(&lib, Who::new("kim", "PC-B").as_agent(), &clock);
    let bp = d.join("PC-B frames.snjob");
    call(&mut b, "new", Some(bp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut b, "library", None, json!({"mode": "open", "id": job_id}));
    let mut b2 = shop_session(&lib, Who::new("kim", "PC-B").as_agent(), &clock);
    let bp2 = d.join("PC-B new.snjob");
    call(&mut b2, "new", Some(bp2.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut b2, "add-shape", None, json!({"shape": "rectangle", "w": 120, "h": 80, "qty": 2, "name": "DEMO-PB"}));
    let made_since = call(&mut b2, "library", None, json!({"mode": "save-job"}))["data"]["id"].as_u64().unwrap();
    // The admin PC restores the backup; PC-C opens the job and saves it.
    clock.advance(std::time::Duration::from_secs(600));
    restore_as(&lib, "PC-A", &chosen, &clock).unwrap();
    let st = call(&mut b, "shop", None, json!({}));
    assert_eq!(st["data"]["last_restore"]["notice"], "The shop was restored to 9 Nov 09:20. Reopen your job", "{st}");
    let mut c = shop_session(&lib, Who::new("lee", "PC-C").as_agent(), &clock);
    let cp = d.join("PC-C frames.snjob");
    call(&mut c, "new", Some(cp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut c, "library", None, json!({"mode": "open", "id": job_id}));
    call(&mut c, "library", None, json!({"mode": "save-job"}));
    let record = crate::library::Library::at(&lib, &Who::new("x", "y"), &clock).path(crate::library::Kind::Job, job_id);
    let theirs = std::fs::read(&record).unwrap();
    // PC-B's job file from before the restore: refused, nothing changed.
    call(&mut b, "add-shape", None, json!({"shape": "rectangle", "w": 90, "h": 90, "qty": 1, "name": "DEMO-PX"}));
    let e = err(&mut b, "library", json!({"mode": "save-job"}));
    assert!(e.contains("since this job file read it"), "{e}");
    assert_eq!(std::fs::read(&record).unwrap(), theirs, "the old job file saved over the restored job");
    // PC-B's job made since the backup was taken out by the restore: its
    // save is refused too (review S1), and its number stays free.
    let e = err(&mut b2, "library", json!({"mode": "save-job"}));
    assert!(e.contains("taken out of the Library by a restore") && e.contains("copy=true"), "{e}");
    let gone = crate::library::Library::at(&lib, &Who::new("x", "y"), &clock).path(crate::library::Kind::Job, made_since);
    assert!(!gone.exists(), "the job the restore took out was put back");
    assert_eq!(std::fs::read(&record).unwrap(), theirs);
    let _ = std::fs::remove_dir_all(&d);
}

/// BK12 (review S1): a job saved after the backup, with a sheet booked from
/// stock, is taken out by the restore, which puts the sheet back in stock.
/// The PC that still has it open can't save it back under its number
/// through an agent: refused like a job saved since, nothing written and
/// nothing taken from stock. Saved as a copy, its sheets are taken afresh
/// from the stock as restored, never trusted from before the restore.
#[test]
fn a_job_a_restore_took_out_is_not_saved_back_and_its_copy_books_afresh() {
    let d = dir("restore_gone_job");
    let clock = Clock::at(1_794_216_000);
    let (mut a, lib) = backup_shop(&d, &clock);
    let chosen = file_of(&call(&mut a, "shop", None, json!({"mode": "backup"})));
    let sheets = || crate::stock::Stock::load(&lib).unwrap().get("S1").map_or(0, |i| i.qty);
    assert_eq!(sheets(), 2);
    clock.advance(std::time::Duration::from_secs(3600));
    let mut b = shop_session(&lib, Who::new("kim", "PC-B").as_agent(), &clock);
    let bp = d.join("PC-B brackets.snjob");
    call(&mut b, "new", Some(bp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut b, "add-shape", None, json!({"shape": "rectangle", "w": 400, "h": 300, "qty": 4, "name": "DEMO-PB"}));
    call(&mut b, "nest", None, json!({}));
    let id = call(&mut b, "library", None, json!({"mode": "save-job"}))["data"]["id"].as_u64().unwrap();
    let took = 2 - sheets();
    assert!(took > 0, "the job took no sheet from stock");
    clock.advance(std::time::Duration::from_secs(600));
    restore_as(&lib, "PC-A", &chosen, &clock).unwrap();
    assert_eq!(sheets(), 2, "the restore put the stock back");
    let record = crate::library::Library::at(&lib, &Who::new("x", "y"), &clock).path(crate::library::Kind::Job, id);
    assert!(!record.exists());
    call(&mut b, "add-shape", None, json!({"shape": "rectangle", "w": 90, "h": 90, "qty": 1, "name": "DEMO-PX"}));
    let e = err(&mut b, "library", json!({"mode": "save-job"}));
    assert!(e.contains("PC-B brackets") && e.contains("was taken out of the Library by a restore of the shop from a backup (sam on PC-A at ") && e.contains("Nothing was saved and nothing taken from stock") && e.contains("copy=true"), "{e}");
    assert!(!record.exists(), "the job the restore took out was put back");
    assert_eq!(sheets(), 2);
    // As a copy: a new job, its sheets taken from the stock as restored.
    let copy = call(&mut b, "library", None, json!({"mode": "save-job", "copy": true}));
    let copy_id = copy["data"]["id"].as_u64().unwrap();
    assert_ne!(copy_id, id);
    let held: i32 = jobfile::load(&bp).unwrap().held.values().sum();
    assert!(held > 0, "{copy}");
    assert_eq!(sheets(), 2 - held, "{copy}");
    let _ = std::fs::remove_dir_all(&d);
}

/// BK11, UP7: a backup holding a file a newer version wrote can't be
/// restored on this PC (it couldn't read it), and nothing is changed: no
/// "before restore" backup either.
#[test]
fn a_backup_a_newer_version_wrote_is_refused() {
    let d = dir("restore_newer");
    let clock = Clock::at(1_794_216_000);
    let (mut s, lib) = backup_shop(&d, &clock);
    call(&mut s, "shop", None, json!({"mode": "backup"}));
    let name = crafted_backup(&lib, &clock, &[("index.json", br#"{"program_version": "9.0.0", "format": "nestpro-library", "version": 1, "entries": []}"#)]);
    let before = files_under(&lib);
    let e = restore_as(&lib, "PC-A", &name, &clock).err().unwrap();
    assert!(e.contains("9.0.0") && e.contains("Update this PC") && e.contains("Nothing was restored"), "{e}");
    assert_eq!(files_under(&lib), before);
    let _ = std::fs::remove_dir_all(&d);
}

/// BK11: a backup with a name that would go outside the shop folder, or a
/// link, is refused before anything changes, and nothing is written
/// outside the shop folder.
#[test]
fn a_backup_with_names_outside_the_shop_folder_is_refused() {
    let d = dir("restore_outside");
    let clock = Clock::at(1_794_216_000);
    let (mut s, lib) = backup_shop(&d, &clock);
    call(&mut s, "shop", None, json!({"mode": "backup"}));
    let before = files_under(&lib);
    for bad in ["../outside.txt", "Jobs/../../outside.txt", "/tmp/outside.txt", "\\outside.txt", "C:\\outside.txt", "C:outside.txt", "..\\outside.txt", "Jobs\\..\\..\\outside.txt", "\\\\srv\\Nesting\\outside.txt"] {
        let name = crafted_backup(&lib, &clock, &[("index.json", b"{}"), (bad, b"x")]);
        let e = restore_as(&lib, "PC-A", &name, &clock).err().unwrap();
        assert!(e.contains("outside the shop folder") && e.contains("Nothing was restored"), "{bad}: {e}");
        std::fs::remove_file(lib.join("Backups").join(&name)).unwrap();
        assert_eq!(files_under(&lib), before, "{bad}");
    }
    assert!(!d.join("outside.txt").exists() && !lib.parent().unwrap().join("outside.txt").exists());
    // A link in the zip.
    let id = crate::backup::library_id(&lib).unwrap().unwrap();
    let name = format!("Backup Acme {} 2026-11-08 0800 PC-A.zip", &id[..8]);
    {
        let mut z = zip::ZipWriter::new(std::fs::File::create(lib.join("Backups").join(&name)).unwrap());
        z.add_symlink("Jobs", "/etc", zip::write::SimpleFileOptions::default()).unwrap();
        z.set_comment(format!("nestpro-backup id={id}")).unwrap();
        z.finish().unwrap();
    }
    let e = restore_as(&lib, "PC-A", &name, &clock).err().unwrap();
    assert!(e.contains("link") && e.contains("Nothing was restored"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

/// BK11: a backup made by another tool on Windows (`\` between folders),
/// with names with spaces and accents, is put back in its folders.
#[test]
fn a_backup_with_windows_paths_and_accents_is_put_back_in_its_folders() {
    let d = dir("restore_windows_paths");
    let clock = Clock::at(1_794_216_000);
    let (mut s, lib) = backup_shop(&d, &clock);
    call(&mut s, "shop", None, json!({"mode": "backup"}));
    let index = std::fs::read(lib.join("index.json")).unwrap();
    let name = crafted_backup(&lib, &clock, &[("index.json", &index), ("Drawings\\Größe 2 mm\\", b""), ("Drawings\\Größe 2 mm\\Flansch ø40.dxf", b"0\nEOF\n"), ("Kunden Ä/Notiz é.txt", b"hello")]);
    restore_as(&lib, "PC-A", &name, &clock).unwrap();
    assert_eq!(std::fs::read(lib.join("Drawings").join("Größe 2 mm").join("Flansch ø40.dxf")).unwrap(), b"0\nEOF\n");
    assert_eq!(std::fs::read(lib.join("Kunden Ä").join("Notiz é.txt")).unwrap(), b"hello");
    assert!(!lib.join("Sheets").exists(), "the stock isn't in this backup, but stayed");
    let records: Vec<String> = files_under(&lib).into_keys().filter(|k| k.ends_with(".snjob") || k.starts_with("Products")).collect();
    assert!(records.iter().all(|k| k.ends_with(".deleted")), "records that aren't in the backup stayed: {records:?}");
    let _ = std::fs::remove_dir_all(&d);
}

/// BK9: when the "before restore" backup can't be taken, nothing is
/// restored and the Library is as it was.
#[test]
fn a_restore_whose_before_restore_backup_fails_restores_nothing() {
    let d = dir("restore_before_fails");
    let clock = Clock::at(1_794_216_000);
    let (mut s, lib) = backup_shop(&d, &clock);
    let chosen = file_of(&call(&mut s, "shop", None, json!({"mode": "backup"})));
    clock.advance(std::time::Duration::from_secs(3600));
    std::fs::write(lib.join("Notes from today.txt"), b"made after the backup").unwrap();
    let before = files_under(&lib);
    crate::backup::STOP_AFTER.with(|x| x.set(Some(1)));
    let e = restore_as(&lib, "PC-A", &chosen, &clock).err().unwrap();
    crate::backup::STOP_AFTER.with(|x| x.set(None));
    assert!(e.contains("Nothing was restored") && e.contains("backed up first") && e.contains("The Library is as it was"), "{e}");
    assert_eq!(files_under(&lib), before);
    assert!(crate::shop::read(&lib).unwrap().unwrap().restored.is_none(), "a restore that didn't happen was recorded");
    let _ = std::fs::remove_dir_all(&d);
}

/// BK11, BK12: a restore that stops halfway says what state the Library is
/// in, other PCs are told it stopped halfway, and restoring the "before
/// restore" backup puts the Library back as it was.
#[test]
fn a_restore_that_stops_halfway_says_so_and_its_before_backup_puts_it_back() {
    let d = dir("restore_halfway");
    let clock = Clock::at(1_794_216_000);
    let (mut s, lib) = backup_shop(&d, &clock);
    let chosen = file_of(&call(&mut s, "shop", None, json!({"mode": "backup"})));
    clock.advance(std::time::Duration::from_secs(3600));
    let jp = d.join("DEMO-002 brackets.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 4, "name": "DEMO-P2"}));
    call(&mut s, "library", None, json!({"mode": "save-job"}));
    let was = library_files(&lib);
    crate::backup::RESTORE_STOP_AFTER.with(|x| x.set(Some(1)));
    let e = restore_as(&lib, "PC-A", &chosen, &clock).err().unwrap();
    crate::backup::RESTORE_STOP_AFTER.with(|x| x.set(None));
    assert!(e.contains("stopped halfway") && e.contains("before restore.zip") && e.contains("restore it to put the Library back"), "{e}");
    let st = call(&mut s, "shop", None, json!({}));
    assert_eq!(st["data"]["last_restore"]["finished"], false, "{st}");
    assert!(st["data"]["last_restore"]["notice"].as_str().unwrap().contains("stopped halfway"), "{st}");
    let before = st["data"]["last_restore"]["before_restore_backup"].as_str().unwrap().to_string();
    clock.advance(std::time::Duration::from_secs(60));
    restore_as(&lib, "PC-A", &before, &clock).unwrap();
    assert_eq!(library_files(&lib).into_iter().filter(|(k, _)| !k.ends_with(".deleted")).collect::<std::collections::BTreeMap<_, _>>(), was, "the before restore backup didn't put the Library back as it was");
    assert_eq!(record_names(&mut s), ["job DEMO-001 frames", "job DEMO-002 brackets", "product DEMO-P1"]);
    let _ = std::fs::remove_dir_all(&d);
}

/// BK1, BK4, BK9: the "before restore" backup is one of the Library's
/// backups: Keep counts it and never removes it the day it's made; the
/// day's backup isn't taken again on that day.
#[test]
fn the_before_restore_backup_counts_and_stays_its_first_day() {
    let d = dir("restore_keep");
    let clock = Clock::at(1_794_216_000);
    let (mut s, lib) = backup_shop(&d, &clock);
    {
        let lock = crate::shared::WriteLock::take(&lib).unwrap();
        let mut f = crate::shop::read(&lib).unwrap().unwrap();
        f.backups.keep_days = 1;
        crate::shop::write(&lib, &f, &lock, crate::updates::VERSION).unwrap();
    }
    let chosen = file_of(&call(&mut s, "shop", None, json!({"mode": "backup"})));
    clock.advance(std::time::Duration::from_secs(600));
    let done = restore_as(&lib, "PC-A", &chosen, &clock).unwrap();
    // Back up now the same day, Keep 1: both of today's stay.
    let third = file_of(&call(&mut s, "shop", None, json!({"mode": "backup"})));
    assert_eq!(backup_names(&lib, &lib.join("Backups")), vec![chosen, done.done.before.name.clone(), third]);
    let _ = std::fs::remove_dir_all(&d);
}

// Review round 1 of the restore (PR #205): each finding's test fails
// without its fix.

/// A test shop with one backup of today, and the backup's file name.
fn restore_shop(tag: &str, clock: &Clock) -> (crate::testdir::TestDir, Session, PathBuf, String) {
    let d = dir(tag);
    let (mut s, lib) = backup_shop(&d, clock);
    let chosen = file_of(&call(&mut s, "shop", None, json!({"mode": "backup"})));
    (d, s, lib, chosen)
}

/// Make the Library's lock another PC's, as a PC that took it over would.
fn steal_lock(lib: &Path) {
    std::fs::write(lib.join(crate::shared::LOCK_FILE), r#"{"user":"lee","pc":"PC-Z","process":1,"since":0,"token":"PC-Z-1-0"}"#).unwrap();
}

/// S1: a "before restore" backup whose payload is damaged after it was
/// written (its directory still opens, with as many files) is caught: every
/// entry is read through its check sum before anything is changed.
#[test]
fn a_damaged_before_restore_backup_restores_nothing() {
    let clock = Clock::at(1_794_216_000);
    let (d, _s, lib, chosen) = restore_shop("restore_r1_damaged", &clock);
    std::fs::write(lib.join("Notes from today.txt"), b"made after the backup").unwrap();
    let before = library_files(&lib);
    let backups = lib.join("Backups");
    crate::shared::hooks::set(move |step| {
        if step != "restore: before restore taken" {
            return;
        }
        let zip = std::fs::read_dir(&backups).unwrap().flatten().map(|e| e.path()).find(|p| p.to_string_lossy().ends_with("before restore.zip")).unwrap();
        let (at, len) = {
            let mut z = zip::ZipArchive::new(std::fs::File::open(&zip).unwrap()).unwrap();
            let e = z.by_name("index.json").unwrap();
            (e.data_start().unwrap(), e.compressed_size())
        };
        let mut b = std::fs::read(&zip).unwrap();
        for k in 0..len.min(8) {
            b[(at + k) as usize] ^= 0x5a;
        }
        std::fs::write(&zip, b).unwrap();
    });
    let e = restore_as(&lib, "PC-A", &chosen, &clock).err();
    crate::shared::hooks::clear();
    let e = e.expect("restored over a damaged before restore backup");
    assert!(e.contains("Nothing was restored") && e.contains("can't be trusted"), "{e}");
    assert_eq!(library_files(&lib), before);
    assert!(crate::shop::read(&lib).unwrap().unwrap().restored.is_none());
    let _ = std::fs::remove_dir_all(&d);
}

/// S1: a Library holding a file a newer version wrote isn't restored: the
/// "before restore" backup couldn't be put back on this PC.
#[test]
fn a_library_holding_newer_files_is_not_restored_on_an_older_pc() {
    let clock = Clock::at(1_794_216_000);
    let (d, _s, lib, chosen) = restore_shop("restore_r1_newer_live", &clock);
    let t = std::fs::read_to_string(lib.join(crate::library::INDEX)).unwrap();
    let mut v: serde_json::Map<String, Value> = serde_json::from_str(&t).unwrap();
    v.insert(crate::shared::VERSION_FIELD.into(), json!("9.0.0"));
    std::fs::write(lib.join(crate::library::INDEX), serde_json::to_string_pretty(&v).unwrap()).unwrap();
    let before = files_under(&lib);
    let e = restore_as(&lib, "PC-A", &chosen, &clock).err().expect("restored over newer files");
    assert!(e.contains("Update this PC first") && e.contains("index.json") && e.contains("9.0.0") && e.contains("Nothing was restored"), "{e}");
    assert_eq!(files_under(&lib), before, "a refused restore changed something (a before restore backup?)");
    let _ = std::fs::remove_dir_all(&d);
}

/// S2: names Windows would read as another (trailing dots or spaces, short
/// names), device names (superscript digits too) and two names differing
/// only in capitals are refused before anything changes.
#[test]
fn a_backup_with_names_windows_reads_as_others_is_refused() {
    let clock = Clock::at(1_794_216_000);
    let (d, _s, lib, _) = restore_shop("restore_r1_alias", &clock);
    let index = std::fs::read(lib.join("index.json")).unwrap();
    let before = files_under(&lib);
    let cases: &[&[(&str, &[u8])]] = &[
        &[("Shop./PC-Z.json", b"{}")],
        &[("Shop /PC-Z.json", b"{}")],
        &[("SHOP~1/PC-Z.json", b"{}")],
        &[("shop.json.", b"{}")],
        &[("Jobs/COM\u{b9}.dxf", b"x")],
        &[("Jobs/LPT\u{b2}", b"x")],
        &[("Drawings/a.dxf", b"1"), ("drawings/A.DXF", b"2")],
    ];
    for files in cases {
        let mut all: Vec<(&str, &[u8])> = vec![("index.json", &index)];
        all.extend_from_slice(files);
        let name = crafted_backup(&lib, &clock, &all);
        let e = restore_as(&lib, "PC-A", &name, &clock).err().unwrap_or_else(|| panic!("{files:?} was restored"));
        assert!(e.contains("Nothing was restored"), "{files:?}: {e}");
        std::fs::remove_file(lib.join("Backups").join(&name)).unwrap();
        assert_eq!(files_under(&lib), before, "{files:?}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// S2, S3: a place the backup goes that is a link in the Library (a folder
/// that leads outside, or a file link) is refused before anything changes,
/// and what it links to is left as it is.
#[cfg(unix)]
#[test]
fn a_restore_never_goes_through_or_replaces_a_link() {
    let clock = Clock::at(1_794_216_000);
    let (d, _s, lib, _) = restore_shop("restore_r1_links", &clock);
    let outside = d.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("keep.txt"), b"not the Library's").unwrap();
    std::os::unix::fs::symlink(&outside, lib.join("Drawings")).unwrap();
    std::os::unix::fs::symlink(outside.join("keep.txt"), lib.join("Note.txt")).unwrap();
    let index = std::fs::read(lib.join("index.json")).unwrap();
    for files in [vec![("Drawings/x.dxf", b"0\nEOF\n" as &[u8])], vec![("Note.txt", b"from the backup" as &[u8])]] {
        let mut all: Vec<(&str, &[u8])> = vec![("index.json", &index)];
        all.extend(files.clone());
        let name = crafted_backup(&lib, &clock, &all);
        let e = restore_as(&lib, "PC-A", &name, &clock).err().unwrap_or_else(|| panic!("{files:?} was restored through a link"));
        assert!(e.contains("is a link") && e.contains("Nothing was restored"), "{e}");
        std::fs::remove_file(lib.join("Backups").join(&name)).unwrap();
    }
    assert_eq!(std::fs::read(outside.join("keep.txt")).unwrap(), b"not the Library's");
    assert!(!outside.join("x.dxf").exists());
    assert!(std::fs::symlink_metadata(lib.join("Note.txt")).unwrap().file_type().is_symlink());
    let _ = std::fs::remove_dir_all(&d);
}

/// S3: a folder where the backup has a file is taken out file by file, and
/// the files in it aren't visited again (it's a file now). One holding a
/// link no backup holds is refused, and the link stays.
#[test]
fn a_folder_the_backup_has_a_file_in_place_of() {
    let clock = Clock::at(1_794_216_000);
    let (d, _s, lib, _) = restore_shop("restore_r1_dir_to_file", &clock);
    let index = std::fs::read(lib.join("index.json")).unwrap();
    std::fs::create_dir_all(lib.join("Notes").join("Old")).unwrap();
    for f in ["a.txt", "b.txt"] {
        std::fs::write(lib.join("Notes").join(f), f).unwrap();
    }
    std::fs::write(lib.join("Notes").join("Old").join("c.txt"), b"c").unwrap();
    #[cfg(unix)]
    {
        std::fs::create_dir_all(lib.join("Links")).unwrap();
        std::os::unix::fs::symlink(d.join("nowhere"), lib.join("Links").join("away")).unwrap();
        let name = crafted_backup(&lib, &clock, &[("index.json", &index), ("Links", b"a file now")]);
        let e = restore_as(&lib, "PC-A", &name, &clock).err().expect("a folder holding a link was replaced");
        assert!(e.contains("Nothing was restored") && e.contains("no backup holds"), "{e}");
        assert!(std::fs::symlink_metadata(lib.join("Links").join("away")).is_ok(), "the link was removed");
        std::fs::remove_file(lib.join("Backups").join(&name)).unwrap();
        std::fs::remove_file(lib.join("Links").join("away")).unwrap();
        std::fs::remove_dir(lib.join("Links")).unwrap();
    }
    clock.advance(std::time::Duration::from_secs(60));
    let name = crafted_backup(&lib, &clock, &[("index.json", &index), ("Notes", b"a file now")]);
    let done = restore_as(&lib, "PC-A", &name, &clock).unwrap();
    assert_eq!(std::fs::read(lib.join("Notes")).unwrap(), b"a file now");
    let kept = zip_files(&done.done.before.path);
    assert_eq!(kept.get("Notes/Old/c.txt").map(Vec::as_slice), Some(&b"c"[..]), "{:?}", kept.keys());
    let _ = std::fs::remove_dir_all(&d);
}

/// S4: a restore that loses the write lock while it takes a folder out
/// stops at once: nothing more is removed after the lock isn't its own.
#[test]
fn a_restore_that_loses_the_lock_stops_removing_at_once() {
    let clock = Clock::at(1_794_216_000);
    let (d, _s, lib, _) = restore_shop("restore_r1_fence", &clock);
    let index = std::fs::read(lib.join("index.json")).unwrap();
    std::fs::create_dir_all(lib.join("Old")).unwrap();
    for f in ["1.txt", "2.txt", "3.txt"] {
        std::fs::write(lib.join("Old").join(f), f).unwrap();
    }
    let name = crafted_backup(&lib, &clock, &[("index.json", &index), ("Old", b"a file now")]);
    let first = std::rc::Rc::new(std::cell::Cell::new(true));
    let (l2, f2) = (lib.clone(), first.clone());
    crate::shared::hooks::set(move |step| {
        if step == "restore: removing" && f2.replace(false) {
            steal_lock(&l2);
        }
    });
    let e = restore_as(&lib, "PC-A", &name, &clock).err();
    crate::shared::hooks::clear();
    let e = e.expect("a restore that lost its lock went on");
    assert!(e.contains("stopped halfway") && e.contains("took over"), "{e}");
    let left = std::fs::read_dir(lib.join("Old")).unwrap().count();
    assert_eq!(left, 2, "files were removed after the lock was lost");
    let _ = std::fs::remove_dir_all(&d);
}

/// S5: a job read before a restore asks before saving even when the
/// restored job has the very revision it read.
#[test]
fn a_job_read_before_a_restore_asks_even_at_the_same_revision() {
    let clock = Clock::at(1_794_216_000);
    let d = dir("restore_r1_same_revision");
    let (mut a, lib) = backup_shop(&d, &clock);
    let job_id = call(&mut a, "library", None, json!({"mode": "list"}))["data"].as_array().unwrap().iter().find(|e| e["kind"] == "job").unwrap()["id"].as_u64().unwrap();
    let mut b = shop_session(&lib, Who::new("kim", "PC-B").as_agent(), &clock);
    let bp = d.join("PC-B frames.snjob");
    call(&mut b, "new", Some(bp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut b, "library", None, json!({"mode": "open", "id": job_id}));
    let chosen = file_of(&call(&mut a, "shop", None, json!({"mode": "backup"})));
    clock.advance(std::time::Duration::from_secs(60));
    restore_as(&lib, "PC-A", &chosen, &clock).unwrap();
    let record = crate::library::Library::at(&lib, &Who::new("x", "y"), &clock).path(crate::library::Kind::Job, job_id);
    let restored = std::fs::read(&record).unwrap();
    call(&mut b, "add-shape", None, json!({"shape": "rectangle", "w": 90, "h": 90, "qty": 1, "name": "DEMO-PX"}));
    let e = err(&mut b, "library", json!({"mode": "save-job"}));
    assert!(e.contains("since this job file read it"), "{e}");
    assert_eq!(std::fs::read(&record).unwrap(), restored);
    // Read again after the restore, it saves.
    let mut c = shop_session(&lib, Who::new("kim", "PC-B").as_agent(), &clock);
    let cp = d.join("PC-B again.snjob");
    call(&mut c, "new", Some(cp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut c, "library", None, json!({"mode": "open", "id": job_id}));
    call(&mut c, "library", None, json!({"mode": "save-job"}));
    let _ = std::fs::remove_dir_all(&d);
}

/// S6: with Keep 1 day, restoring yesterday's only backup works: the
/// "before restore" backup removes none past Keep.
#[test]
fn restoring_yesterdays_only_backup_with_keep_one_day() {
    let clock = Clock::at(1_794_216_000);
    let (d, _s, lib, chosen) = restore_shop("restore_r1_keep1", &clock);
    {
        let lock = crate::shared::WriteLock::take(&lib).unwrap();
        let mut f = crate::shop::read(&lib).unwrap().unwrap();
        f.backups.keep_days = 1;
        crate::shop::write(&lib, &f, &lock, crate::updates::VERSION).unwrap();
    }
    clock.advance(std::time::Duration::from_secs(86400 + 60));
    let done = restore_as(&lib, "PC-A", &chosen, &clock).unwrap();
    assert_eq!(backup_names(&lib, &lib.join("Backups")), vec![chosen, done.done.before.name.clone()]);
    let _ = std::fs::remove_dir_all(&d);
}

/// S7: a backup whose shop file a newer version wrote is refused, though
/// the shop file is never taken from a backup.
#[test]
fn a_backup_whose_shop_file_a_newer_version_wrote_is_refused() {
    let clock = Clock::at(1_794_216_000);
    let (d, _s, lib, _) = restore_shop("restore_r1_newer_shop", &clock);
    let index = std::fs::read(lib.join("index.json")).unwrap();
    let name = crafted_backup(&lib, &clock, &[("index.json", &index), ("shop.json", br#"{"program_version": "9.0.0", "name": "Acme"}"#)]);
    let before = files_under(&lib);
    let e = restore_as(&lib, "PC-A", &name, &clock).err().expect("restored a backup with a newer shop file");
    assert!(e.contains("shop.json") && e.contains("9.0.0") && e.contains("Nothing was restored"), "{e}");
    assert_eq!(files_under(&lib), before);
    let _ = std::fs::remove_dir_all(&d);
}

/// S8: a zip naming one file twice (its reader keeps only one) is refused.
#[test]
fn a_backup_naming_a_file_twice_is_refused() {
    let clock = Clock::at(1_794_216_000);
    let (d, _s, lib, _) = restore_shop("restore_r1_twice", &clock);
    let index = std::fs::read(lib.join("index.json")).unwrap();
    let name = crafted_backup(&lib, &clock, &[("index.json", &index), ("DUPA.txt", b"first"), ("DUPB.txt", b"second")]);
    let p = lib.join("Backups").join(&name);
    let mut b = std::fs::read(&p).unwrap();
    for i in 0..b.len() - 8 {
        if &b[i..i + 8] == b"DUPB.txt" {
            b[i + 3] = b'A';
        }
    }
    std::fs::write(&p, b).unwrap();
    let before = files_under(&lib);
    let e = restore_as(&lib, "PC-A", &name, &clock).err().expect("restored a zip naming a file twice");
    assert!(e.contains("more than once") && e.contains("Nothing was restored"), "{e}");
    assert_eq!(files_under(&lib), before);
    let _ = std::fs::remove_dir_all(&d);
}

/// S9: reading a big backup over a slow share renews the lock as it goes,
/// so the restore keeps its lease: every read of an entry takes 40% of the
/// lock's 30 s time to write, played on the lock's own clock (no real
/// sleeps, so a loaded machine changes nothing), and the restore of 7
/// entries, each read twice, still goes through. Without renewing while it
/// reads, the third read runs the time out.
#[test]
fn reading_a_big_backup_keeps_the_lock() {
    let clock = Clock::at(1_794_216_000);
    let (d, _s, lib, _) = restore_shop("restore_r1_lease", &clock);
    let index = std::fs::read(lib.join("index.json")).unwrap();
    let files: Vec<(String, Vec<u8>)> = (0..6).map(|i| (format!("Notes/{i}.json"), b"{}".to_vec())).collect();
    let mut all: Vec<(&str, &[u8])> = vec![("index.json", &index)];
    all.extend(files.iter().map(|(n, b)| (n.as_str(), b.as_slice())));
    let name = crafted_backup(&lib, &clock, &all);
    let reads = std::rc::Rc::new(std::cell::Cell::new(0u32));
    let r2 = reads.clone();
    crate::shared::hooks::set(move |step| {
        if step == "restore: entry read" {
            r2.set(r2.get() + 1);
            crate::shared::play_time(crate::shared::HOLD_FOR * 4 / 10);
        }
    });
    let r = restore_as(&lib, "PC-A", &name, &clock);
    crate::shared::hooks::clear();
    r.unwrap();
    // The chosen backup and the "before restore" one were both read
    // through: far more than the lock's time to write, played.
    assert!(reads.get() >= 14, "only {} reads were played", reads.get());
    assert!(lib.join("Notes").join("5.json").is_file());
    let _ = std::fs::remove_dir_all(&d);
}

/// S10: the number of a record the restore takes out is kept taken before
/// it is taken out, and a deleted record's mark that is there now stays.
#[test]
fn the_numbers_of_records_a_restore_takes_out_are_kept_first() {
    let clock = Clock::at(1_794_216_000);
    let (d, mut s, lib, chosen) = restore_shop("restore_r1_marks", &clock);
    let jp = d.join("DEMO-002 brackets.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 4, "name": "DEMO-P2"}));
    let new_id = call(&mut s, "library", None, json!({"mode": "save-job"}))["data"]["id"].as_u64().unwrap();
    let rec = crate::library::Library::at(&lib, &Who::new("x", "y"), &clock).path(crate::library::Kind::Job, new_id);
    let mark = PathBuf::from(format!("{}.deleted", rec.display()));
    // A mark that's there now, of a record the backup holds.
    let old_mark = lib.join("Jobs").join("0").join("1.snjob.deleted");
    std::fs::write(&old_mark, b"").unwrap();
    let marked_first = std::rc::Rc::new(std::cell::Cell::new(None));
    let (m2, r2, seen) = (mark.clone(), rec.clone(), marked_first.clone());
    crate::shared::hooks::set(move |step| {
        if step == "restore: removing" && r2.exists() && seen.get().is_none() {
            seen.set(Some(m2.exists()));
        }
    });
    let r = restore_as(&lib, "PC-A", &chosen, &clock);
    crate::shared::hooks::clear();
    r.unwrap();
    assert_eq!(marked_first.get(), Some(true), "a record was taken out before its number was kept taken");
    assert!(mark.exists() && !rec.exists());
    assert!(old_mark.exists(), "a deleted record's mark was removed");
    let _ = std::fs::remove_dir_all(&d);
}

/// S11: while a restore puts files back, other PCs are told it's running
/// (not that it stopped); once it stops halfway they're told so, with the
/// backup that holds the Library as it was; the Backups card says the same
/// from the shop file.
#[test]
fn other_pcs_tell_a_running_restore_from_one_that_stopped() {
    let clock = Clock::at(1_794_216_000);
    let (d, _s, lib, chosen) = restore_shop("restore_r1_running", &clock);
    let seen = std::rc::Rc::new(std::cell::RefCell::new(None));
    let (l2, c2, s2) = (lib.clone(), clock.clone(), seen.clone());
    crate::shared::hooks::set(move |step| {
        if step == "restore: file put back" && s2.borrow().is_none() {
            let (l3, c3) = (l2.clone(), c2.clone());
            let got = std::thread::spawn(move || {
                let r = crate::shop::read(&l3).unwrap().unwrap().restored.unwrap();
                let st = super::shop::restore_state(&l3, &r);
                (st, super::shop::restore_notice(&r, st, &c3))
            })
            .join()
            .unwrap();
            *s2.borrow_mut() = Some(got);
        }
    });
    crate::backup::RESTORE_STOP_AFTER.with(|x| x.set(Some(2)));
    let e = restore_as(&lib, "PC-A", &chosen, &clock).err();
    crate::backup::RESTORE_STOP_AFTER.with(|x| x.set(None));
    crate::shared::hooks::clear();
    assert!(e.is_some_and(|e| e.contains("stopped halfway")));
    let (st, note) = seen.borrow().clone().expect("never looked mid-restore");
    assert_eq!(st, super::shop::RestoreState::Running, "{note}");
    assert!(note.contains("is being restored") && note.contains("PC-A"), "{note}");
    let r = crate::shop::read(&lib).unwrap().unwrap().restored.unwrap();
    let st = super::shop::restore_state(&lib, &r);
    assert_eq!(st, super::shop::RestoreState::Stopped);
    let note = super::shop::restore_notice(&r, st, &clock);
    assert!(note.contains("stopped halfway") && note.contains(&r.before), "{note}");
    let (warn, line) = crate::settings_ui::restore_line(&r, st, &clock);
    assert!(warn && line.contains("stopped halfway") && line.contains("before restore"), "{line}");
    let _ = std::fs::remove_dir_all(&d);
}

/// S13: agents' `shop` takes no backup name: restoring is refused whatever
/// it names.
#[test]
fn agents_shop_takes_no_backup_name() {
    let op = super::ops::find("shop").unwrap();
    assert!(op.args.iter().all(|a| a.name != "backup"), "shop still takes a backup name");
    let clock = Clock::at(1_794_216_000);
    let (d, mut s, _lib, _) = restore_shop("restore_r1_no_arg", &clock);
    let e = err(&mut s, "shop", json!({"mode": "restore"}));
    assert!(e.contains("refused for agents"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

// Review round 2 of the restore (PR #205).

/// S1 rest: a Library holding a name a restore would refuse (here a short
/// name like `Notes~1.txt`) isn't restored: its "before restore" backup
/// couldn't be put back. Said up front, naming it; nothing changes.
#[test]
fn a_library_holding_a_name_a_restore_refuses_is_not_restored() {
    let clock = Clock::at(1_794_216_000);
    let (d, _s, lib, chosen) = restore_shop("restore_r2_names", &clock);
    std::fs::write(lib.join("Notes~1.txt"), b"a short name").unwrap();
    let before = files_under(&lib);
    let e = restore_as(&lib, "PC-A", &chosen, &clock).err().expect("restored a Library whose before restore backup couldn't be put back");
    assert!(e.contains("Notes~1.txt") && e.contains("Rename it") && e.contains("Nothing was restored"), "{e}");
    assert_eq!(files_under(&lib), before);
    let _ = std::fs::remove_dir_all(&d);
}

/// S10 rest: a backup that would replace a folder of records with a file,
/// or a record with a folder, is refused before anything changes: their
/// numbers must stay taken.
#[test]
fn a_backup_changing_the_shape_of_records_is_refused() {
    let clock = Clock::at(1_794_216_000);
    let (d, _s, lib, _) = restore_shop("restore_r2_shape", &clock);
    let index = std::fs::read(lib.join("index.json")).unwrap();
    let job = files_under(&lib).into_keys().find(|k| k.ends_with(".snjob")).unwrap().replace('\\', "/");
    let job_dir = job.rsplit_once('/').unwrap().0.to_string();
    let before = files_under(&lib);
    let as_folder = format!("{job}/");
    for files in [vec![(job_dir.as_str(), b"a file now" as &[u8])], vec![(as_folder.as_str(), b"" as &[u8])]] {
        let mut all: Vec<(&str, &[u8])> = vec![("index.json", &index)];
        all.extend(files.clone());
        let name = crafted_backup(&lib, &clock, &all);
        let e = restore_as(&lib, "PC-A", &name, &clock).err().unwrap_or_else(|| panic!("{files:?} was restored over records"));
        assert!(e.contains("record") && e.contains("Nothing was restored"), "{e}");
        std::fs::remove_file(lib.join("Backups").join(&name)).unwrap();
        assert_eq!(files_under(&lib), before, "{files:?}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// S5 rest: a job another PC reads while the restore is recorded but before
/// its files are in place (same revision as the backup's) gets no
/// generation the finished restore has: saving it afterwards asks.
#[test]
fn a_job_read_while_a_restore_runs_asks_before_saving() {
    let clock = Clock::at(1_794_216_000);
    let (d, mut s, lib, chosen) = restore_shop("restore_r2_running_read", &clock);
    let job_id = call(&mut s, "library", None, json!({"mode": "list"}))["data"].as_array().unwrap().iter().find(|e| e["kind"] == "job").unwrap()["id"].as_u64().unwrap();
    let read = std::rc::Rc::new(std::cell::RefCell::new(None));
    let (l2, c2, r2) = (lib.clone(), clock.clone(), read.clone());
    crate::shared::hooks::set(move |step| {
        if step == "restore: recorded" && r2.borrow().is_none() {
            let pc_b = crate::library::Library::at(&l2, &Who::new("kim", "PC-B"), &c2);
            *r2.borrow_mut() = Some(pc_b.load_job(job_id).unwrap());
        }
    });
    clock.advance(std::time::Duration::from_secs(60));
    let r = restore_as(&lib, "PC-A", &chosen, &clock);
    crate::shared::hooks::clear();
    r.unwrap();
    let job = read.borrow_mut().take().expect("never read mid-restore");
    let record = crate::library::Library::at(&lib, &Who::new("x", "y"), &clock).path(crate::library::Kind::Job, job_id);
    let restored = std::fs::read(&record).unwrap();
    let pc_b = crate::library::Library::at(&lib, &Who::new("kim", "PC-B"), &clock);
    let got = pc_b.save_job(&job, crate::library::SaveTo::Read(job.library.unwrap()));
    assert!(matches!(got, Err(crate::library::Refused::Changed(_))), "saved without asking: {got:?}");
    assert_eq!(std::fs::read(&record).unwrap(), restored);
    // A shop never restored: saves are as they were (generation 0).
    assert_eq!(crate::shop::restore_generation(&d.join("library-none")), 0);
    let _ = std::fs::remove_dir_all(&d);
}

// Trying a release and rolling it out (spec #178, UP15–UP22): the admin PC
// rolls a made-up release out from a made-up release folder; the other PCs
// install it from the shop folder, never from GitHub.
// ---------------------------------------------------------------------------

/// Shop Acme in a used test Library, PC-A its admin PC, with `version`
/// rolled out by sam on PC-A.
fn rolled_out_shop(d: &Path, version: &str) -> PathBuf {
    let clock = Clock::at(1_794_216_000);
    let mut a = used_library(d, Who::new("sam", "PC-A").as_agent(), &clock);
    let lib = a.ctx.library_dir.clone();
    call(&mut a, "setup", None, json!({"start": lib.to_str().unwrap(), "name": "Acme"}));
    crate::engine::rollout::rollout(&lib, &crate::engine::rollout::fake_release(d, version), &Who::new("sam", "PC-A"), version).unwrap();
    lib
}

/// A session on `version`, as `who`, in the Library `lib`.
fn pc_running(lib: &Path, who: Who, version: &str) -> Session {
    let mut s = shop_session(lib, who, &Clock::at(1_794_216_600));
    s.ctx.version = version.into();
    s
}

/// UP19, UP21, UP22: rolling a made-up release out copies it into
/// Updates, keeps the previous one and sets the shop version; another PC
/// (a second session, at the same time) is then offered the shop version
/// from Updates, never the newer public release.
#[test]
fn a_release_rolled_out_reaches_another_pc_from_the_shop_folder_not_github() {
    let d = dir("rollout_other_pc");
    let lib = rolled_out_shop(&d, "0.4.0");
    let rel = crate::engine::rollout::fake_release(&d, "0.5.0");
    let mut b = pc_running(&lib, Who::new("kim", "PC-B").as_agent(), "0.4.0");
    // GitHub would offer 0.9.0, if a PC in a shop ever read it.
    b.ctx.releases = fake_releases(&d, json!([{"version": "0.9.0", "notes": ""}]));
    let r = call(&mut b, "shop", None, json!({"mode": "updates"}));
    assert_eq!(r["data"]["shop_version"], "0.4.0", "{r}");
    assert_eq!(r["data"]["from_shop"], Value::Null, "up to date: nothing to install {r}");
    // The admin PC rolls 0.5.0 out while PC-B keeps looking: PC-B sees the
    // shop version before or after, never a release half in Updates.
    std::thread::scope(|t| {
        let (lib, rel) = (&lib, &rel);
        t.spawn(move || crate::engine::rollout::rollout(lib, rel, &Who::new("sam", "PC-A"), "0.5.0").unwrap());
        for _ in 0..20 {
            let r = call(&mut b, "shop", None, json!({"mode": "updates"}));
            match r["data"]["shop_version"].as_str() {
                Some("0.4.0") => assert_eq!(r["data"]["from_shop"], Value::Null, "{r}"),
                Some("0.5.0") => assert_eq!(r["data"]["from_shop"]["version"], "0.5.0", "{r}"),
                v => panic!("shop version {v:?}: {r}"),
            }
        }
    });
    let r = call(&mut b, "shop", None, json!({"mode": "updates"}));
    let f = &r["data"]["from_shop"];
    assert_eq!(f["version"], "0.5.0", "{r}");
    assert_eq!(f["folder"], lib.join("Updates").join("0.5.0").display().to_string(), "{r}");
    assert_eq!(f["back"], false, "{r}");
    assert_eq!(r["data"]["offer"], Value::Null, "a public release was offered in a shop: {r}");
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("Update ready, restart when you're done") && m.contains("never from GitHub") && !m.contains("0.9.0"), "{m}");
    // The shop keeps 0.5.0 and the one before; the PCs list marks PC-B.
    let st = call(&mut b, "shop", None, json!({}));
    assert_eq!(st["data"]["shop_version"], "0.5.0", "{st}");
    assert_eq!(st["data"]["previous_shop_version"], "0.4.0", "{st}");
    assert_eq!(st["data"]["releases_in_updates"], json!(["0.4.0", "0.5.0"]), "{st}");
    let pcb = st["data"]["pcs"].as_array().unwrap().iter().find(|p| p["pc"] == "PC-B").cloned().unwrap();
    assert_eq!((pcb["behind"].as_bool(), pcb["ahead"].as_bool()), (Some(true), Some(false)), "{pcb}");
    // PC-A recorded itself on this program's own version when it started
    // the shop, older than 0.5.0 too.
    assert!(st["message"].as_str().unwrap().contains("Shop version 0.5.0; behind it: PC-A, PC-B."), "{st}");
    // What PC-B chose to install stands only while 0.5.0 is the shop
    // version: once the shop moves on, nothing installs on close.
    let c = crate::updates::Chosen { version: "0.5.0".into(), dir: lib.clone(), own: d.join("own"), src: crate::updates::Source::Folder(lib.join("Updates").join("0.5.0")), why: crate::updates::Why::Shop };
    assert_eq!(c.stands(), Ok(()));
    let h: &'static crate::updates::Handoff = Box::leak(Box::new(crate::updates::Handoff::new()));
    let n = h.start(c.clone());
    h.done(n, true);
    let mut applied = None;
    let r = crate::updates::finish_on_close(h, std::time::Duration::from_secs(1), |c| {
        applied = Some(c.src.clone());
        Ok(())
    });
    assert_eq!(r, Ok(Some("0.5.0".into())));
    assert_eq!(applied, Some(crate::updates::Source::Folder(lib.join("Updates").join("0.5.0"))));
    crate::engine::rollout::rollout(&lib, &crate::engine::rollout::fake_release(&d, "0.6.0"), &Who::new("sam", "PC-A"), "0.6.0").unwrap();
    assert!(matches!(c.stands(), Err(crate::updates::NotStandalone::Moved(e)) if e.contains("0.6.0")));
    let _ = std::fs::remove_dir_all(&d);
}

/// UP19: an agent asking to roll out is refused with the reason, and
/// nothing changes; reading the shop version and the PCs' versions is
/// allowed.
#[test]
fn an_agent_asking_to_roll_out_is_refused_with_the_reason() {
    let d = dir("rollout_agent");
    let lib = rolled_out_shop(&d, "0.4.0");
    let before = files_under(&lib);
    let mut a = pc_running(&lib, Who::new("sam", "PC-A").as_agent(), "0.5.0");
    let e = err(&mut a, "shop", json!({"mode": "rollout"}));
    assert_eq!(e, crate::engine::rollout::AGENT_ROLLOUT);
    assert_eq!(files_under(&lib), before, "a refused roll out changed the shop folder");
    let st = call(&mut a, "shop", None, json!({}));
    assert_eq!(st["data"]["shop_version"], "0.4.0", "{st}");
    let _ = std::fs::remove_dir_all(&d);
}

fn moved_machines(dir: &Path, lock: &crate::shared::WriteLock) -> Result<(), String> {
    crate::shared::write_existing(&dir.join("machines-moved.txt"), b"moved", lock)
}

/// A made-up one-time change of release 0.5.0 (UP18).
const MOVE_MACHINES: &[crate::engine::rollout::OneTimeChange] = &[crate::engine::rollout::OneTimeChange { name: "machines-into-shop", release: "0.5.0", what: "Moves the machines into the shop", run: moved_machines }];

/// UP16, UP18, UP21: a session in a trial works on the trial copy: its
/// saves, stock changes and the release's one-time changes land in the
/// copy, and the shop folder stays byte-for-byte as it was. The same PC on
/// the shop itself, newer than the shop version, saves nothing there. When
/// the shop rolls a release out meanwhile, the trial is over.
#[test]
fn a_trial_works_on_a_copy_and_never_changes_the_shop_folder() {
    use crate::engine::rollout::{self, TrialNow};
    let d = dir("rollout_trial");
    let lib = rolled_out_shop(&d, "0.4.0");
    let sam = Who::new("sam", "PC-A");
    // Only the admin PC tries a release, and only one newer than the shop's.
    assert!(rollout::start_trial(&lib, &d.join("Trials"), "0.5.0", &Who::new("kim", "PC-B"), &Clock::at(1_794_216_600), "0.4.0", &Default::default()).unwrap_err().contains("admin PC (PC-A)"));
    assert!(rollout::start_trial(&lib, &d.join("Trials"), "0.4.0", &sam, &Clock::at(1_794_216_600), "0.4.0", &Default::default()).unwrap_err().contains("isn't newer"));
    let t = rollout::start_trial(&lib, &d.join("Trials"), "0.5.0", &sam, &Clock::at(1_794_216_600), "0.4.0", &Default::default()).unwrap();
    assert!(t.copy.starts_with(d.join("Trials")) && t.backup.starts_with(lib.join("Backups")), "{t:?}");
    let shop_now = files_under(&lib);
    // The copy is the shop's Library, marked as a trial.
    assert!(t.copy.join("Jobs").is_dir() && t.copy.join("Sheets").is_dir(), "{:?}", files_under(&t.copy).keys());
    assert_eq!(rollout::trial_now(&t.copy, "0.4.0"), TrialNow::Trying { mark: t.mark.clone(), installed: false });
    // After the restart this PC runs 0.5.0: the release's one-time changes
    // run on the copy, once.
    assert_eq!(rollout::trial_changes_with(&t.copy, "0.5.0", MOVE_MACHINES).unwrap(), ["Moves the machines into the shop"]);
    assert!(rollout::trial_changes_with(&t.copy, "0.5.0", MOVE_MACHINES).unwrap().is_empty());
    assert!(t.copy.join("machines-moved.txt").is_file());
    // Work in the trial: a job saved to the Library, stock, the PCs list.
    let mut s = pc_running(&t.copy, sam.clone().as_agent(), "0.5.0");
    call(&mut s, "new", Some(d.join("DEMO-002 trial.snjob").to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 1, "name": "DEMO-P2"}));
    call(&mut s, "library", None, json!({"mode": "save-job"}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "S2", "w": 1500, "h": 750, "thickness": 3, "qty": 1}));
    call(&mut s, "shop", None, json!({}));
    call(&mut s, "shop", None, json!({"mode": "backup"}));
    assert_eq!(files_under(&lib), shop_now, "the trial changed the shop folder");
    // S2: nothing the trial writes may land in the real shop folder: a job
    // file, a program, a picture.
    let in_shop = lib.join("DEMO-009 in the shop.snjob");
    let e = s.call("new", Some(in_shop.to_str().unwrap()), &json!({"w": 2000, "h": 1000, "thickness": 3})).map(|r| r.json.to_string()).unwrap_err();
    assert!(e.contains("this PC is trying a release on a copy of the shop"), "{e}");
    call(&mut s, "nest", None, json!({}));
    let e = err(&mut s, "export", json!({"dir": lib.join("Programs").to_str().unwrap()}));
    assert!(e.contains("this PC is trying a release on a copy of the shop"), "{e}");
    let e = err(&mut s, "render", json!({"out": lib.join("sheet.png").to_str().unwrap()}));
    assert!(e.contains("this PC is trying a release on a copy of the shop"), "{e}");
    assert_eq!(files_under(&lib), shop_now, "the trial changed the shop folder");
    // The same PC on the shop itself (not a trial), newer than the shop
    // version: the shop folder is read-only on it (UP21); a job file
    // elsewhere (the desktop) is its own and saves.
    let mut on_shop = pc_running(&lib, sam.clone().as_agent(), "0.5.0");
    let job3 = d.join("DEMO-003.snjob");
    call(&mut on_shop, "new", Some(job3.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    let e = err(&mut on_shop, "library", json!({"mode": "save-job"}));
    assert!(e.contains("This PC runs 0.5.0, newer than the shop version 0.4.0. Restart to go back to 0.4.0."), "{e}");
    let e = on_shop.call("new", Some(lib.join("DEMO-004.snjob").to_str().unwrap()), &json!({"w": 2000, "h": 1000, "thickness": 3})).map(|r| r.json.to_string()).unwrap_err();
    assert!(e.contains("Restart to go back to 0.4.0"), "{e}");
    let e = err(&mut on_shop, "stock", json!({"mode": "create", "ref": "S3", "w": 1500, "h": 750, "thickness": 3, "qty": 1}));
    assert!(e.contains("Restart to go back to 0.4.0"), "{e}");
    // S9: it starts no backup in the shop either; its own record is kept,
    // so the PCs list shows it ahead.
    let e = err(&mut on_shop, "shop", json!({"mode": "backup"}));
    assert!(e.contains("Restart to go back to 0.4.0") && e.contains("No backup was taken"), "{e}");
    let st = call(&mut on_shop, "shop", None, json!({}));
    assert_eq!(st["data"]["this_pc_recorded"], true, "{st}");
    let me = st["data"]["pcs"].as_array().unwrap().iter().find(|p| p["pc"] == "PC-A").cloned().unwrap();
    assert_eq!((me["version"].as_str(), me["ahead"].as_bool()), (Some("0.5.0"), Some(true)), "{me}");
    let r = call(&mut on_shop, "shop", None, json!({"mode": "updates"}));
    assert_eq!((r["data"]["from_shop"]["version"].as_str(), r["data"]["from_shop"]["back"].as_bool()), (Some("0.4.0"), Some(true)), "{r}");
    // Rolling 0.5.0 out makes the change on the shop itself, and ends the
    // trial (the shop moved on).
    let out = rollout::rollout_with(&lib, &rollout::fake_release(&d, "0.5.0"), &sam, "0.5.0", MOVE_MACHINES).unwrap();
    assert_eq!(out.changes, ["Moves the machines into the shop"]);
    assert!(lib.join("machines-moved.txt").is_file());
    assert!(matches!(rollout::trial_now(&t.copy, "0.5.0"), TrialNow::Over { said, .. } if said.contains("rolled out 0.5.0")));
    // Now on the shop version, the same PC saves in the shop again.
    call(&mut on_shop, "library", None, json!({"mode": "save-job"}));
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Rolling the shop back (spec #178, ticket #186: UP23–UP26): the admin PC
// makes the previous release kept in Updates the shop version again.
// ---------------------------------------------------------------------------

/// The shop of `rolled_out_shop` with `later` rolled out after `first`.
fn shop_rolled_to(d: &Path, first: &str, later: &str) -> PathBuf {
    let lib = rolled_out_shop(d, first);
    crate::engine::rollout::rollout(&lib, &crate::engine::rollout::fake_release(d, later), &Who::new("sam", "PC-A"), later).unwrap();
    lib
}

/// UP23: with no layout change, roll back makes the previous release the
/// shop version again; another PC on the release left is offered it from
/// Updates (going back), and one on it is up to date.
#[test]
fn rolling_back_makes_the_previous_release_the_shop_version_and_other_pcs_are_offered_it() {
    let d = dir("rollback_plain");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    let back = crate::engine::rollout::rollback(&lib, &Who::new("sam", "PC-A"), "0.5.0").unwrap();
    assert_eq!((back.from.as_str(), back.to.as_str()), ("0.5.0", "0.4.0"));
    let mut b = pc_running(&lib, Who::new("kim", "PC-B").as_agent(), "0.5.0");
    let r = call(&mut b, "shop", None, json!({"mode": "updates"}));
    assert_eq!(r["data"]["shop_version"], "0.4.0", "{r}");
    let f = &r["data"]["from_shop"];
    assert_eq!((f["version"].as_str(), f["back"].as_bool()), (Some("0.4.0"), Some(true)), "{r}");
    assert_eq!(f["folder"], lib.join("Updates").join("0.4.0").display().to_string(), "{r}");
    let mut c = pc_running(&lib, Who::new("lee", "PC-C").as_agent(), "0.4.0");
    let r = call(&mut c, "shop", None, json!({"mode": "updates"}));
    assert_eq!(r["data"]["from_shop"], Value::Null, "the shop version's PC was offered something: {r}");
    // Both releases stay in Updates (0.5.0 can be rolled out again); there
    // is nothing further back to go to.
    let st = call(&mut c, "shop", None, json!({}));
    assert_eq!(st["data"]["releases_in_updates"], json!(["0.4.0", "0.5.0"]), "{st}");
    assert_eq!(st["data"]["previous_shop_version"], Value::Null, "{st}");
    assert_eq!(st["data"]["rolled_back_from"], json!(["0.5.0"]), "{st}");
    let _ = std::fs::remove_dir_all(&d);
}

/// sam on PC-A, the admin PC: a person in the window.
fn admin() -> Who {
    Who::new("sam", "PC-A")
}

/// Roll out `version` from a made-up release folder, as PC-A running it.
fn roll_out(lib: &Path, d: &Path, version: &str) {
    crate::engine::rollout::rollout(lib, &crate::engine::rollout::fake_release(d, version), &admin(), version).unwrap();
}

/// A job `name` saved by a PC on `version` into the Library: its job file
/// in the folder `d` and its Library record. Gives the job file.
fn job_saved_on(lib: &Path, d: &Path, version: &str, name: &str) -> PathBuf {
    let jp = d.join(format!("{name}.snjob"));
    let mut s = pc_running(lib, Who::new("kim", "PC-B").as_agent(), version);
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 1, "name": "DEMO-P1"}));
    call(&mut s, "library", None, json!({"mode": "save-job"}));
    assert_eq!(crate::shared::recorded_version(&std::fs::read(&jp).unwrap()).as_deref(), Some(version));
    jp
}

/// The job file `jp` opens on a PC running `version` and saves there: not
/// read-only, a change saved to the file and to the Library.
fn opens_and_saves(lib: &Path, jp: &Path, version: &str, new_name: &str) {
    let mut s = pc_running(lib, Who::new("lee", "PC-C").as_agent(), version);
    let job = jp.to_str().unwrap();
    let info = call(&mut s, "info", Some(job), json!({}));
    assert!(info.get("read_only").is_none(), "read-only on {version}: {info}");
    call(&mut s, "rename", Some(job), json!({"name": new_name}));
    call(&mut s, "library", None, json!({"mode": "save-job"}));
    assert_eq!(crate::shared::recorded_version(&std::fs::read(jp).unwrap()).as_deref(), Some(version));
}

/// UP25: after a roll back, a job the release left saved opens and saves
/// normally on the shop version, and so does the stock it last wrote.
#[test]
fn after_a_roll_back_a_job_saved_by_the_release_left_saves_on_the_shop_version() {
    let d = dir("rollback_job");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    let jp = job_saved_on(&lib, &lib, "0.5.0", "DEMO-001");
    let mut b = pc_running(&lib, Who::new("kim", "PC-B").as_agent(), "0.5.0");
    call(&mut b, "stock", None, json!({"mode": "create", "ref": "S5", "w": 1500, "h": 750, "thickness": 3, "qty": 1}));
    // Before the roll back the job is newer than 0.4.0: read-only there.
    let mut c = pc_running(&lib, Who::new("lee", "PC-C").as_agent(), "0.4.0");
    let info = call(&mut c, "info", Some(jp.to_str().unwrap()), json!({}));
    assert!(info["read_only"].is_string(), "{info}");
    crate::engine::rollout::rollback(&lib, &admin(), "0.5.0").unwrap();
    opens_and_saves(&lib, &jp, "0.4.0", "DEMO-001 on 0.4.0");
    let mut c = pc_running(&lib, Who::new("lee", "PC-C").as_agent(), "0.4.0");
    call(&mut c, "stock", None, json!({"mode": "create", "ref": "S2", "w": 1500, "h": 750, "thickness": 3, "qty": 1}));
    // The shop file too: a PC on the shop version changes it again.
    let mut sam = crate::backup::Settings::default();
    crate::engine::shop::set_backup_settings(&lib, &mut sam, &admin(), &crate::backup::Settings { keep_days: 20, second_place: String::new() }, "0.4.0").unwrap();
    let _ = std::fs::remove_dir_all(&d);
}

/// UP25: rolled back from 0.5.0, then 0.6.0 rolled out and rolled back
/// too: a job 0.5.0 saved last still saves on the shop version, and the
/// list keeps both releases.
#[test]
fn rolling_back_twice_keeps_every_release_rolled_back_from() {
    let d = dir("rollback_twice");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    let j5 = job_saved_on(&lib, &lib, "0.5.0", "DEMO-005");
    crate::engine::rollout::rollback(&lib, &admin(), "0.5.0").unwrap();
    roll_out(&lib, &d, "0.6.0");
    let j6 = job_saved_on(&lib, &lib, "0.6.0", "DEMO-006");
    let back = crate::engine::rollout::rollback(&lib, &admin(), "0.6.0").unwrap();
    assert_eq!((back.from.as_str(), back.to.as_str()), ("0.6.0", "0.4.0"));
    opens_and_saves(&lib, &j5, "0.4.0", "DEMO-005 again");
    opens_and_saves(&lib, &j6, "0.4.0", "DEMO-006 again");
    let mut c = pc_running(&lib, Who::new("lee", "PC-C").as_agent(), "0.4.0");
    let st = call(&mut c, "shop", None, json!({}));
    assert_eq!(st["data"]["rolled_back_from"], json!(["0.5.0", "0.6.0"]), "{st}");
    // There is nothing further back: roll back again is refused.
    let e = crate::engine::rollout::rollback(&lib, &admin(), "0.4.0").unwrap_err();
    assert_eq!(e, "The shop keeps no release before 0.4.0 to go back to. Restore a backup instead. Nothing was changed.");
    let _ = std::fs::remove_dir_all(&d);
}

/// UP21, UP26: a PC still on the release left (not in a trial) finds the
/// shop read-only with "Restart to go back to 0.4.0" until it has
/// installed it; on the release kept, it saves again.
#[test]
fn a_pc_still_on_the_release_left_opens_the_shop_read_only_with_the_restart_message() {
    let d = dir("rollback_left");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    // A job kept in the shop folder, and one on the desktop.
    let jp = job_saved_on(&lib, &lib, "0.5.0", "DEMO-001");
    let own = job_saved_on(&lib, &d, "0.5.0", "DEMO-002");
    crate::engine::rollout::rollback(&lib, &admin(), "0.5.0").unwrap();
    let mut b = pc_running(&lib, Who::new("kim", "PC-B").as_agent(), "0.5.0");
    let job = jp.to_str().unwrap();
    let info = call(&mut b, "info", Some(job), json!({}));
    assert_eq!(info["read_only"], "This job is read-only on this PC. This PC runs 0.5.0, newer than the shop version 0.4.0. Restart to go back to 0.4.0.", "{info}");
    let e = b.call("rename", Some(job), &json!({"name": "DEMO-001 x"})).err().expect("a PC on the release left saved into the shop");
    assert!(e.contains("Restart to go back to 0.4.0") && e.contains("Nothing was saved"), "{e}");
    // Its own job file outside the shop folder saves; the Library doesn't.
    call(&mut b, "rename", Some(own.to_str().unwrap()), json!({"name": "DEMO-002 x"}));
    let e = err(&mut b, "library", json!({"mode": "save-job"}));
    assert!(e.contains("Restart to go back to 0.4.0"), "{e}");
    let e = err(&mut b, "stock", json!({"mode": "create", "ref": "S3", "w": 1500, "h": 750, "thickness": 3, "qty": 1}));
    assert!(e.contains("Restart to go back to 0.4.0"), "{e}");
    let r = call(&mut b, "shop", None, json!({"mode": "updates"}));
    assert!(r["message"].as_str().unwrap().contains("Restart to go back to 0.4.0"), "{r}");
    // Once it runs 0.4.0 again (installed when its program closed).
    opens_and_saves(&lib, &jp, "0.4.0", "DEMO-001 back");
    let _ = std::fs::remove_dir_all(&d);
}

/// UP21 (review S5): a PC on the release the shop rolled back from changes
/// no folder in the shop: making or renaming a job or part folder and
/// moving a saved job are refused with the restart message, and the folder
/// trees stay as they were. On the shop version it changes them.
#[test]
fn a_pc_on_the_release_left_changes_no_library_folder() {
    let d = dir("rollback_folders");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    job_saved_on(&lib, &d, "0.5.0", "DEMO-001");
    let mut a = pc_running(&lib, admin().as_agent(), "0.5.0");
    call(&mut a, "job-folders", None, json!({"mode": "new", "name": "Acme"}));
    call(&mut a, "part-folders", None, json!({"mode": "new", "name": "Brackets"}));
    crate::engine::rollout::rollback(&lib, &admin(), "0.5.0").unwrap();
    let trees = || [crate::library::Kind::Job, crate::library::Kind::Product].map(|k| std::fs::read(lib.join(crate::folders::file_name(k))).unwrap());
    let before = trees();
    let mut b = pc_running(&lib, Who::new("kim", "PC-B").as_agent(), "0.5.0");
    for (op, args) in [
        ("job-folders", json!({"mode": "new", "name": "Beta"})),
        ("job-folders", json!({"mode": "rename", "folder": "Acme", "name": "Acme 2"})),
        ("job-folders", json!({"mode": "move", "saved_job": "DEMO-001", "to": "Acme"})),
        ("part-folders", json!({"mode": "new", "name": "Beta"})),
        ("part-folders", json!({"mode": "rename", "folder": "Brackets", "name": "Brackets 2"})),
    ] {
        let e = err(&mut b, op, args.clone());
        assert!(e.contains("Restart to go back to 0.4.0"), "{op} {args}: {e}");
    }
    assert_eq!(trees(), before, "a PC on the release left changed the Library's folders");
    let mut c = pc_running(&lib, Who::new("lee", "PC-C").as_agent(), "0.4.0");
    call(&mut c, "job-folders", None, json!({"mode": "move", "saved_job": "DEMO-001", "to": "Acme"}));
    let _ = std::fs::remove_dir_all(&d);
}

/// UP7, UP21 (review S9): `program out=` is never written over a job file
/// or a Library record (the stock, the list), as `render` and
/// `export-part-dxf` aren't; a PC on the release the shop rolled back from
/// writes no program into the shop folder, and writes one elsewhere.
#[test]
fn a_program_is_never_written_over_the_librarys_files_nor_into_a_read_only_shop() {
    let d = dir("program_out");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    let jp = job_saved_on(&lib, &d, "0.5.0", "DEMO-001");
    let mut s = pc_running(&lib, Who::new("lee", "PC-C").as_agent(), "0.5.0");
    let job = jp.to_str().unwrap();
    call(&mut s, "nest", Some(job), json!({}));
    for out in [crate::stock::Stock::file(&lib), jp.clone(), lib.join("index.json")] {
        let before = std::fs::read(&out).unwrap();
        let e = s.call("program", Some(job), &json!({"sheet": 1, "out": out.to_str().unwrap()})).err().expect("a program was written over a Library file");
        assert!(e.contains("Pick another out") && e.contains("Nothing was written"), "{e}");
        assert_eq!(std::fs::read(&out).unwrap(), before, "{}", out.display());
    }
    crate::engine::rollout::rollback(&lib, &admin(), "0.5.0").unwrap();
    let mut b = pc_running(&lib, Who::new("kim", "PC-B").as_agent(), "0.5.0");
    let into_shop = lib.join("DEMO-001 sheet 1.cnc");
    let e = b.call("program", Some(job), &json!({"sheet": 1, "out": into_shop.to_str().unwrap()})).err().expect("a PC on the release left wrote into the shop");
    assert!(e.contains("Restart to go back to 0.4.0"), "{e}");
    assert!(!into_shop.exists());
    let own = d.join("DEMO-001 sheet 1.cnc");
    call(&mut b, "program", Some(job), json!({"sheet": 1, "out": own.to_str().unwrap()}));
    assert!(own.is_file());
    let _ = std::fs::remove_dir_all(&d);
}

/// UP27 (review S11): the shop file can't be read (damaged) while the
/// Library's records can. Its shop version isn't known, so a PC on the
/// release the shop rolled back from saves nothing in the shop: not a job
/// over its record, not the stock, not a folder, not a program, each
/// refused naming the shop file. Its own job file outside the shop saves.
/// Readable again, the restart message is back.
#[test]
fn a_shop_file_that_cant_be_read_lets_nothing_be_written_in_the_shop() {
    let d = dir("shop_file_unreadable");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    let jp = job_saved_on(&lib, &d, "0.5.0", "DEMO-001");
    crate::engine::rollout::rollback(&lib, &admin(), "0.5.0").unwrap();
    let shop = lib.join(crate::shop::FILE);
    let good = std::fs::read(&shop).unwrap();
    std::fs::write(&shop, b"{ damaged").unwrap();
    let before = files_under(&lib);
    let mut b = pc_running(&lib, Who::new("kim", "PC-B").as_agent(), "0.5.0");
    let job = jp.to_str().unwrap();
    call(&mut b, "rename", Some(job), json!({"name": "DEMO-001 x"}));
    call(&mut b, "nest", Some(job), json!({}));
    let cant = format!("The shop file {} can't be read", shop.display());
    for (op, args) in [
        ("library", json!({"mode": "save-job"})),
        ("stock", json!({"mode": "create", "ref": "S3", "w": 1500, "h": 750, "thickness": 3, "qty": 1})),
        ("job-folders", json!({"mode": "new", "name": "Beta"})),
        ("program", json!({"sheet": 1, "out": lib.join("DEMO-001.cnc").to_str().unwrap()})),
    ] {
        let e = b.call(op, Some(job), &args).err().unwrap_or_else(|| panic!("{op} {args} wrote in the shop"));
        assert!(e.contains(&cant) && e.contains("Nothing was saved"), "{op} {args}: {e}");
    }
    assert_eq!(files_under(&lib), before, "something was written in the shop");
    std::fs::write(&shop, &good).unwrap();
    let e = b.call("library", Some(job), &json!({"mode": "save-job"})).err().expect("saved into the shop");
    assert!(e.contains("Restart to go back to 0.4.0"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

/// UP25: 0.5.0 rolled out again after the shop rolled back from it: a
/// session on 0.5.0 works normally, and a PC still on 0.4.0 is behind again
/// (what 0.5.0 saves is read-only there).
#[test]
fn rolling_out_the_release_left_again_works_normally_on_it() {
    let d = dir("rollback_again");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    let jp = job_saved_on(&lib, &lib, "0.5.0", "DEMO-001");
    crate::engine::rollout::rollback(&lib, &admin(), "0.5.0").unwrap();
    opens_and_saves(&lib, &jp, "0.4.0", "DEMO-001 on 0.4.0");
    // The packages kept in Updates roll it out again.
    let kept = crate::engine::rollout::release_dir(&lib, "0.5.0");
    crate::engine::rollout::rollout(&lib, &kept, &admin(), "0.5.0").unwrap();
    let mut a = pc_running(&lib, Who::new("kim", "PC-B").as_agent(), "0.5.0");
    let r = call(&mut a, "shop", None, json!({"mode": "updates"}));
    assert_eq!((r["data"]["shop_version"].as_str(), &r["data"]["from_shop"]), (Some("0.5.0"), &Value::Null), "{r}");
    opens_and_saves(&lib, &jp, "0.5.0", "DEMO-001 on 0.5.0");
    call(&mut a, "stock", None, json!({"mode": "create", "ref": "S4", "w": 1500, "h": 750, "thickness": 3, "qty": 1}));
    let mut c = pc_running(&lib, Who::new("lee", "PC-C").as_agent(), "0.4.0");
    let info = call(&mut c, "info", Some(jp.to_str().unwrap()), json!({}));
    assert_eq!(info["read_only"], "This job is read-only on this PC. Made by version 0.5.0. Update this PC: the shop is on 0.5.0.", "{info}");
    // And it can be rolled back again, to 0.4.0.
    assert_eq!(crate::engine::rollout::rollback_ask(&lib, &admin(), "0.5.0").unwrap().to, "0.4.0");
    let _ = std::fs::remove_dir_all(&d);
}

/// The shop file's layouts set by hand: the release kept for roll back
/// wrote jobs in an older layout than the shop version does.
fn kept_release_wrote_older_jobs(lib: &Path) {
    edit_shop_file(lib, |v| {
        let jobs = v[crate::shop::RELEASE_LAYOUTS]["0.4.0"]["jobs"].as_u64().unwrap();
        v[crate::shop::RELEASE_LAYOUTS]["0.4.0"]["jobs"] = json!(jobs - 1);
    });
}

/// The shop file of `lib`, changed by hand.
fn edit_shop_file(lib: &Path, f: impl FnOnce(&mut Value)) {
    let p = lib.join(crate::shop::FILE);
    let mut v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    f(&mut v);
    std::fs::write(&p, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
}

/// UP24: roll back after the shop's files were saved in a layout the
/// release kept can't read is refused, with the message, and changes
/// nothing: the warning is refused alike.
#[test]
fn rolling_back_after_a_newer_layout_was_written_is_refused_and_changes_nothing() {
    let d = dir("rollback_layout");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    job_saved_on(&lib, &d, "0.5.0", "DEMO-001");
    kept_release_wrote_older_jobs(&lib);
    let before = files_under(&lib);
    let want = "Jobs were saved in a layout 0.4.0 can't read. Restore a backup instead. Nothing was changed.";
    assert_eq!(crate::engine::rollout::rollback_ask(&lib, &admin(), "0.5.0").unwrap_err(), want);
    assert_eq!(crate::engine::rollout::rollback(&lib, &admin(), "0.5.0").unwrap_err(), want);
    assert_eq!(files_under(&lib), before, "a refused roll back changed the shop folder");
    // A kind the release kept reads in no layout it can read: refused.
    edit_shop_file(&lib, |v| v[crate::shop::RELEASE_LAYOUTS]["0.4.0"]["stock"] = json!(0));
    assert_eq!(crate::engine::rollout::rollback(&lib, &admin(), "0.5.0").unwrap_err(), "Jobs and the sheet stock were saved in a layout 0.4.0 can't read. Restore a backup instead. Nothing was changed.");
    let _ = std::fs::remove_dir_all(&d);
}

/// UP23: an agent asking to roll back is refused with the reason, and
/// nothing changes; the agent still reads what roll back would go to.
#[test]
fn an_agent_asking_to_roll_back_is_refused_with_the_reason() {
    let d = dir("rollback_agent");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    let before = files_under(&lib);
    let mut a = pc_running(&lib, Who::new("sam", "PC-A").as_agent(), "0.5.0");
    assert_eq!(err(&mut a, "shop", json!({"mode": "rollback"})), crate::engine::rollout::AGENT_ROLLBACK);
    assert_eq!(files_under(&lib), before, "a refused roll back changed the shop folder");
    // The engine refuses an agent whatever is asked.
    assert_eq!(crate::engine::rollout::rollback(&lib, &admin().as_agent(), "0.5.0").unwrap_err(), crate::engine::rollout::AGENT_ROLLBACK);
    assert_eq!(crate::engine::rollout::rollback_ask(&lib, &admin().as_agent(), "0.5.0").unwrap_err(), crate::engine::rollout::AGENT_ROLLBACK);
    let st = call(&mut a, "shop", None, json!({}));
    assert_eq!((st["data"]["shop_version"].as_str(), st["data"]["previous_shop_version"].as_str()), (Some("0.5.0"), Some("0.4.0")), "{st}");
    let _ = std::fs::remove_dir_all(&d);
}

/// UP23: what else roll back refuses, each changing nothing: no release
/// kept, the release kept's packages missing or partial, another PC than
/// the admin PC, a PC on a third version, and a one-time change the
/// release kept doesn't know.
#[test]
fn roll_back_refuses_without_a_whole_release_kept_or_from_the_wrong_pc() {
    use crate::engine::rollout::{self, OneTimeChange};
    let d = dir("rollback_refused");
    // Only one release rolled out: nothing kept.
    let lone = rolled_out_shop(&d.join("lone"), "0.4.0");
    assert!(rollout::rollback(&lone, &admin(), "0.4.0").unwrap_err().contains("keeps no release before 0.4.0"));
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    let before = files_under(&lib);
    let e = rollout::rollback(&lib, &Who::new("kim", "PC-B"), "0.5.0").unwrap_err();
    assert_eq!(e, "Rolling back is done on the admin PC (PC-A). Nothing was rolled back.");
    let e = rollout::rollback(&lib, &admin(), "0.6.0").unwrap_err();
    assert!(e.contains("This PC runs 0.6.0") && e.contains("Nothing was rolled back"), "{e}");
    // A one-time change of 0.5.0 made on the shop: 0.4.0 doesn't know it.
    fn nothing(_: &Path, _: &crate::shared::WriteLock) -> Result<(), String> {
        Ok(())
    }
    const MOVED: &[OneTimeChange] = &[OneTimeChange { name: "machines-into-shop", release: "0.5.0", what: "Moves the machines into the shop", run: nothing }];
    let f = lib.join(crate::shop::FILE);
    let shop_file = std::fs::read(&f).unwrap();
    let mut v: Value = serde_json::from_slice(&shop_file).unwrap();
    v[crate::shop::CHANGES_MADE] = json!(["machines-into-shop"]);
    std::fs::write(&f, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    let e = rollout::rollback_with(&lib, &admin(), "0.5.0", MOVED, None).unwrap_err();
    assert_eq!(e, "0.5.0 changed the shop's files in a way 0.4.0 doesn't know about (Moves the machines into the shop). Restore a backup instead. Nothing was changed.");
    std::fs::write(&f, &shop_file).unwrap();
    // The release kept's package is missing, then only its index.
    let kept = rollout::release_dir(&lib, "0.4.0");
    let pkg = kept.join("KurfLabs.nestpro-0.4.0-full.nupkg");
    let bytes = std::fs::read(&pkg).unwrap();
    std::fs::remove_file(&pkg).unwrap();
    let e = rollout::rollback(&lib, &admin(), "0.5.0").unwrap_err();
    assert!(e.starts_with("0.4.0's packages aren't whole in the shop folder's Updates") && e.contains(&kept.display().to_string()) && e.ends_with("Nothing was changed."), "{e}");
    // Partial: a copy that stopped halfway (its size and checksum differ).
    std::fs::write(&pkg, &bytes[..bytes.len() / 2]).unwrap();
    let e = rollout::rollback(&lib, &admin(), "0.5.0").unwrap_err();
    assert!(e.contains("aren't whole") && e.contains("incomplete or damaged"), "{e}");
    std::fs::write(&pkg, &bytes).unwrap();
    let idx = std::fs::read(kept.join(rollout::INDEX)).unwrap();
    std::fs::remove_file(kept.join(rollout::INDEX)).unwrap();
    assert!(rollout::rollback(&lib, &admin(), "0.5.0").unwrap_err().contains("aren't whole"));
    std::fs::write(kept.join(rollout::INDEX), &idx).unwrap();
    assert_eq!(files_under(&lib), before, "a refused roll back changed the shop folder");
    // Whole again: it goes through, on the admin PC running the release
    // kept too (its shop file is then written by 0.4.0, over 0.5.0's).
    rollout::rollback(&lib, &admin(), "0.4.0").unwrap();
    assert_eq!(crate::shop::read(&lib).unwrap().unwrap().shop_version(), Some("0.4.0"));
    let _ = std::fs::remove_dir_all(&d);
}

/// UP23, UP17: the admin PC rolls back while it is trying a release (not
/// restarted yet, so it runs the shop version): the trial copy is never
/// written, and the trial is over (the shop moved on). From the trial copy
/// itself, roll back is refused.
#[test]
fn a_roll_back_during_a_trial_never_touches_the_copy_and_ends_the_trial() {
    use crate::engine::rollout::{self, TrialNow};
    let d = dir("rollback_trial");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    let t = rollout::start_trial(&lib, &d.join("Trials"), "0.6.0", &admin(), &Clock::at(1_794_216_600), "0.5.0", &Default::default()).unwrap();
    let copy = files_under(&t.copy);
    assert!(rollout::rollback(&t.copy, &admin(), "0.5.0").unwrap_err().contains("is a trial copy, not the shop. Stop trying first."));
    // Running the tried release, the admin PC can't roll back.
    assert!(rollout::rollback(&lib, &admin(), "0.6.0").unwrap_err().contains("This PC runs 0.6.0"));
    rollout::rollback(&lib, &admin(), "0.5.0").unwrap();
    assert_eq!(files_under(&t.copy), copy, "the roll back changed the trial copy");
    assert!(matches!(rollout::trial_now(&t.copy, "0.5.0"), TrialNow::Over { said, .. } if said.contains("rolled back to 0.4.0")));
    let _ = std::fs::remove_dir_all(&d);
}

/// UP23, LB1: the admin PC rolls back while another PC saves into the
/// shop at the same moment: both go through the write lock, the roll back
/// lands, and the other PC's save is either before it (on 0.5.0) or
/// refused after it (it runs 0.5.0, newer than the shop version), never
/// half.
#[test]
fn a_roll_back_while_another_pc_saves_lands_whole() {
    let d = dir("rollback_two_pcs");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    std::thread::scope(|t| {
        let l = &lib;
        t.spawn(move || crate::engine::rollout::rollback(l, &admin(), "0.5.0").unwrap());
        let mut b = pc_running(&lib, Who::new("kim", "PC-B").as_agent(), "0.5.0");
        for i in 0..10 {
            let r = b.call("stock", None, &json!({"mode": "create", "ref": format!("R{i}"), "w": 1500, "h": 750, "thickness": 3, "qty": 1}));
            if let Err(e) = r {
                assert!(e.contains("Restart to go back to 0.4.0"), "{e}");
            }
        }
    });
    let s = crate::shop::read(&lib).unwrap().unwrap();
    assert_eq!((s.shop_version(), s.rolled_back_from()), (Some("0.4.0"), vec!["0.5.0".to_string()]));
    // The stock it saved on 0.5.0 before the roll back saves on 0.4.0.
    let mut c = pc_running(&lib, Who::new("lee", "PC-C").as_agent(), "0.4.0");
    call(&mut c, "stock", None, json!({"mode": "create", "ref": "S-after", "w": 1500, "h": 750, "thickness": 3, "qty": 1}));
    let _ = std::fs::remove_dir_all(&d);
}

/// UP24 (review S7): the warning before Roll back: what may be lost, every
/// kind of shop record roll back makes saveable again named, each PC that
/// finds the shop read-only until it goes back (this PC named), each PC
/// that installs it, and that the release left stays in Updates.
#[test]
fn the_roll_back_warning_names_what_may_be_lost_and_the_pcs() {
    let d = dir("rollback_warning");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    let c = Clock::at(1_794_216_600);
    for (who, v) in [(admin(), "0.5.0"), (Who::new("kim", "PC-B"), "0.5.0"), (Who::new("lee", "PC-C"), "0.4.0"), (Who::new("max", "PC-D"), "0.3.2")] {
        crate::engine::shop::record_pc(&lib, &who, &c, v).unwrap();
    }
    let ask = crate::engine::rollout::rollback_ask(&lib, &admin(), "0.5.0").unwrap();
    assert_eq!(
        ask.lines,
        [
            "Jobs, library parts, the Library's list, the sheet stock, the material list and the shop file saved since 0.5.0 was rolled out may lose what only 0.5.0 knew about them when saved again.",
            "PC-A (this PC) is on 0.5.0: it opens the shop read-only until it goes back to 0.4.0 (when its program closes).",
            "PC-B is on 0.5.0: it opens the shop read-only until it goes back to 0.4.0 (when its program closes).",
            "PC-D is on 0.3.2: it installs 0.4.0 from the shop folder when its program closes.",
            "0.5.0 stays in the shop folder's Updates, so it can be rolled out again.",
        ]
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// UP26 (review S1): the shop is rolled back while an agent's change waits
/// for the write lock: the shop version is read again under the lock, so a
/// session on the release left writes nothing into the shop: an XML import
/// into the shop folder, and a change to the shop's material list.
#[test]
fn a_roll_back_landing_while_an_agents_change_waits_leaves_the_shop_untouched() {
    let d = dir("rollback_while_waiting");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    std::fs::write(d.join("brk.dxf"), crate::dxf::SAMPLE_DXF).unwrap();
    let xml = d.join("order-77.xml");
    std::fs::write(&xml, r#"<?xml version="1.0"?><Import>
  <Product Reference="DEMO-12" Material="Mild steel" Thickness="3" Quantity="4" Fich="brk.dxf"/>
</Import>"#).unwrap();
    let out = lib.join("Imported");
    let mut b = pc_running(&lib, Who::new("kim", "PC-B").as_agent(), "0.5.0");
    let l2 = lib.clone();
    crate::shared::hooks::set(move |step| {
        if step == "xml import: checked" {
            crate::engine::rollout::rollback(&l2, &admin(), "0.5.0").unwrap();
        }
    });
    let e = b.call("import-xml", None, &json!({"path": xml.to_str().unwrap(), "dir": out.to_str().unwrap()})).err();
    crate::shared::hooks::clear();
    let e = e.expect("the import wrote into the shop after it was rolled back");
    assert!(e.contains("Restart to go back to 0.4.0"), "{e}");
    assert_eq!(std::fs::read_dir(&out).map(|r| r.count()).unwrap_or(0), 0, "a job file was written");
    // The material list, as the shop's admin rolls back from 0.6.0.
    roll_out(&lib, &d, "0.6.0");
    let mut c = pc_running(&lib, Who::new("lee", "PC-C").as_agent(), "0.6.0");
    let list = crate::materials::Home::Library(lib.clone()).file();
    let before = std::fs::read(&list).ok();
    let l3 = lib.clone();
    crate::shared::hooks::set(move |step| {
        if step == "materials: before lock" {
            crate::engine::rollout::rollback(&l3, &admin(), "0.6.0").unwrap();
        }
    });
    let e = c.call("material", None, &json!({"mode": "add", "name": "DEMO 2205", "standard": "stainless"})).err();
    crate::shared::hooks::clear();
    let e = e.expect("the material list was changed after the shop was rolled back");
    assert!(e.contains("Restart to go back to 0.4.0"), "{e}");
    assert_eq!(std::fs::read(&list).ok(), before, "the material list was written");
    let _ = std::fs::remove_dir_all(&d);
}

/// UP25 (review S2): what a release the shop rolled back from wrote counts
/// as the shop version's only inside the shop folder. A job file the
/// release left saves on the desktop after the roll back stays its own: a
/// PC on the shop version opens it read-only and never saves over it, while
/// a job in the shop folder that release wrote saves on the shop version.
#[test]
fn files_outside_the_shop_folder_keep_the_ordinary_version_check_after_a_roll_back() {
    let d = dir("rollback_desktop");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    let in_shop = job_saved_on(&lib, &lib, "0.5.0", "DEMO-001");
    crate::engine::rollout::rollback(&lib, &admin(), "0.5.0").unwrap();
    // PC-B, still on 0.5.0, saves a job of its own on its desktop.
    let desk = d.join("desktop");
    std::fs::create_dir_all(&desk).unwrap();
    let mine = desk.join("DEMO-002.snjob");
    let mut b = pc_running(&lib, Who::new("kim", "PC-B").as_agent(), "0.5.0");
    call(&mut b, "new", Some(mine.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    let bytes = std::fs::read(&mine).unwrap();
    // PC-C, on the shop version, reads it but never saves over it.
    let mut c = pc_running(&lib, Who::new("lee", "PC-C").as_agent(), "0.4.0");
    let info = call(&mut c, "info", Some(mine.to_str().unwrap()), json!({}));
    assert_eq!(info["read_only"], "This job is read-only on this PC. Made by version 0.5.0. Update this PC to 0.5.0 or later.", "{info}");
    let e = c.call("rename", Some(mine.to_str().unwrap()), &json!({"name": "DEMO-002 x"})).err().expect("a job file outside the shop was saved over by an older PC");
    assert!(e.contains("Made by version 0.5.0"), "{e}");
    assert_eq!(std::fs::read(&mine).unwrap(), bytes);
    // The job in the shop folder 0.5.0 wrote saves on 0.4.0.
    opens_and_saves(&lib, &in_shop, "0.4.0", "DEMO-001 on 0.4.0");
    let _ = std::fs::remove_dir_all(&d);
}

/// What a close installs (review S3), as `finish_on_close` hands it to the
/// installer: the release, from where, and whether it was fetched then.
fn close_installs(h: &'static crate::updates::Handoff, this: &str) -> (Result<Option<String>, String>, Vec<(String, crate::updates::Source, crate::updates::Why)>, Vec<String>) {
    let mut fetched = vec![];
    let mut applied = vec![];
    let r = crate::updates::finish_on_close_as(h, this, std::time::Duration::from_secs(1), |c| {
        fetched.push(c.version.clone());
        Ok(())
    }, |c| {
        applied.push((c.version.clone(), c.src.clone(), c.why));
        Ok(())
    });
    (r, applied, fetched)
}

/// UP21, UP26 (review S3): a PC on the release left that closes before its
/// next look at the shop still goes back: at close it reads the shop version
/// (within the time limit), fetches it from the shop folder's Updates and
/// installs it. Nothing was queued before.
#[test]
fn closing_right_after_a_roll_back_installs_the_shop_version() {
    let d = dir("rollback_close");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    let h: &'static crate::updates::Handoff = Box::leak(Box::new(crate::updates::Handoff::new()));
    h.set_place(&lib, &d.join("own"));
    // On the shop version: nothing to install.
    assert_eq!(close_installs(h, "0.5.0").0, Ok(None));
    crate::engine::rollout::rollback(&lib, &admin(), "0.5.0").unwrap();
    let (r, applied, fetched) = close_installs(h, "0.5.0");
    assert_eq!(r, Ok(Some("0.4.0".into())));
    assert_eq!(fetched, ["0.4.0"]);
    assert_eq!(applied, [("0.4.0".to_string(), crate::updates::Source::Folder(lib.join("Updates").join("0.4.0")), crate::updates::Why::Shop)]);
    let _ = std::fs::remove_dir_all(&d);
}

/// UP17, UP26 (review S3): the admin PC queued the release it tries; the
/// shop is rolled back before the program closes: the trial is over, so
/// the tried release doesn't install; the shop version does.
#[test]
fn a_trial_queued_before_a_roll_back_never_installs_after_it() {
    use crate::updates::{Chosen, Source, Why};
    let d = dir("rollback_close_trial");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    let t = crate::engine::rollout::start_trial(&lib, &d.join("Trials"), "0.6.0", &admin(), &Clock::at(1_794_216_600), "0.5.0", &Default::default()).unwrap();
    let rel = crate::engine::rollout::fake_release(&d, "0.6.0");
    let h: &'static crate::updates::Handoff = Box::leak(Box::new(crate::updates::Handoff::new()));
    h.set_place(&t.copy, &d.join("own"));
    let trial = Chosen { version: "0.6.0".into(), dir: t.copy.clone(), own: d.join("own"), src: Source::Folder(rel), why: Why::Trial };
    let n = h.start(trial.clone());
    h.done(n, true);
    crate::engine::rollout::rollback(&lib, &admin(), "0.5.0").unwrap();
    assert!(trial.stands().is_err(), "the trial still stood after the shop rolled back");
    let (r, applied, _) = close_installs(h, "0.5.0");
    assert_eq!(r, Ok(Some("0.4.0".into())));
    assert_eq!(applied, [("0.4.0".to_string(), Source::Folder(lib.join("Updates").join("0.4.0")), Why::Shop)]);
    let _ = std::fs::remove_dir_all(&d);
}

/// UP24 (review S5): roll back goes only to a release that recorded its
/// own file layouts when it was rolled out: only releases that know about
/// roll back (and so save what a release left wrote) record them. A
/// release kept that was rolled out by an older program, which recorded
/// only the shop's layouts, is refused, changing nothing.
#[test]
fn roll_back_goes_only_to_a_release_that_recorded_its_own_layouts() {
    let d = dir("rollback_unaware");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    // As a release from before roll back rolled 0.4.0 out: no record of
    // 0.4.0's own layouts (the shop's `layouts` stay).
    edit_shop_file(&lib, |v| {
        v[crate::shop::RELEASE_LAYOUTS].as_object_mut().unwrap().remove("0.4.0");
    });
    let before = files_under(&lib);
    let e = crate::engine::rollout::rollback(&lib, &admin(), "0.5.0").unwrap_err();
    assert_eq!(e, "0.4.0 didn't record the file layouts it saves in when it was rolled out: it is from before roll back, and can't save what 0.5.0 wrote. Restore a backup instead. Nothing was changed.");
    assert_eq!(crate::engine::rollout::rollback_ask(&lib, &admin(), "0.5.0").unwrap_err(), e);
    assert_eq!(files_under(&lib), before, "a refused roll back changed the shop folder");
    let _ = std::fs::remove_dir_all(&d);
}

/// UP24 (review S6): the layouts the shop's files are recorded in must be
/// there, readable and whole (every kind of file the program guards):
/// missing, damaged or partial records refuse roll back, never pass it.
#[test]
fn roll_back_refuses_layout_records_that_are_missing_damaged_or_partial() {
    let d = dir("rollback_layout_records");
    let lib = shop_rolled_to(&d, "0.4.0", "0.5.0");
    let shop_file = std::fs::read(lib.join(crate::shop::FILE)).unwrap();
    let cases: [(&str, fn(&mut Value)); 6] = [
        ("shop's layouts missing", |v| {
            v.as_object_mut().unwrap().remove(crate::shop::LAYOUTS);
        }),
        ("shop's layouts damaged", |v| v[crate::shop::LAYOUTS] = json!("jobs 2")),
        ("shop's layouts partial", |v| {
            v[crate::shop::LAYOUTS].as_object_mut().unwrap().remove("stock");
        }),
        ("release's layouts damaged", |v| v[crate::shop::RELEASE_LAYOUTS]["0.4.0"] = json!([1, 2])),
        ("release's layouts partial", |v| {
            v[crate::shop::RELEASE_LAYOUTS]["0.4.0"].as_object_mut().unwrap().remove("materials");
        }),
        ("release records damaged", |v| v[crate::shop::RELEASE_LAYOUTS] = json!(7)),
    ];
    for (what, f) in cases {
        std::fs::write(lib.join(crate::shop::FILE), &shop_file).unwrap();
        edit_shop_file(&lib, f);
        let before = files_under(&lib);
        let e = crate::engine::rollout::rollback(&lib, &admin(), "0.5.0").expect_err(what);
        assert!(e.contains("Restore a backup instead") && e.ends_with("Nothing was changed."), "{what}: {e}");
        assert_eq!(files_under(&lib), before, "{what}: a refused roll back changed the shop folder");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// S10: an MCP session started before Try on this PC follows this PC's
/// settings to the trial copy before its next call: the job it had open is
/// closed (a change to it is refused, saying why), and nothing it does
/// afterwards writes jobs or stock in the live Library.
#[test]
fn a_session_started_before_a_trial_follows_this_pcs_library() {
    let d = dir("session_follows_trial");
    let pc = d.join("pc");
    let ctx = stock_ctx(&d);
    let live = ctx.library_dir.clone();
    let trial = pc.join("Trials").join("Acme trying 9.0.0");
    crate::library::create(&trial).unwrap();
    let settings = |lib: &Path| {
        let cfg = crate::settings::AppSettings { library_dir: lib.display().to_string(), ..Default::default() };
        cfg.save_to(&pc.join(crate::settings::FILE_NAME)).unwrap();
    };
    settings(&live);
    let mut ctx = ctx;
    ctx.pc_dir = pc.clone();
    ctx.cfg.library_dir = live.display().to_string();
    let mut s = Session::new(ctx);
    s.follow = true;
    let job = d.join("jobs").join("DEMO-001.snjob");
    call(&mut s, "new", Some(job.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "S1", "w": 2000, "h": 1000, "thickness": 3, "qty": 1}));
    let live_stock = std::fs::read(crate::stock::Stock::file(&live)).unwrap();
    // The window: Try on this PC points this PC's Library at the trial copy.
    settings(&trial);
    let e = s.call("edit-part", None, &json!({"part": 1, "qty": 2})).map(|r| r.json.to_string()).unwrap_err();
    assert!(e.contains("This PC's Library changed") && e.contains("was closed") && e.contains("Nothing was changed"), "{e}");
    assert_eq!(s.ctx.library_dir, trial);
    let r = call(&mut s, "stock", None, json!({"mode": "create", "ref": "T1", "w": 2000, "h": 1000, "thickness": 3, "qty": 1}));
    assert!(r.get("library_changed").is_none(), "said twice: {r}");
    assert_eq!(std::fs::read(crate::stock::Stock::file(&live)).unwrap(), live_stock, "the session wrote the live stock after the switch");
    assert!(crate::stock::Stock::load(&trial).unwrap().get("T1").is_some());
    // Stop trying: back to the live Library, said on the next call.
    settings(&live);
    let r = call(&mut s, "stock", None, json!({"mode": "list"}));
    assert!(r["library_changed"].as_str().is_some_and(|t| t.contains(&live.display().to_string())), "{r}");
    assert_eq!(s.ctx.library_dir, live);
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Feedback (FB1–FB10): notes in the Library's Feedback folder.
// ---------------------------------------------------------------------------

#[test]
fn feedback_is_saved_in_the_librarys_feedback_folder_and_listed_newest_first() {
    let d = dir("feedback_library");
    let mut ctx = stock_ctx(&d);
    ctx.who = Who::new("kim", "PROG-1").as_agent();
    ctx.clock = Clock::at(1_794_216_000);
    let clock = ctx.clock.clone();
    let mut s = Session::new(ctx);
    let jp = d.join("DEMO-001 frames.snjob");
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 2000, "h": 1000, "thickness": 3}));
    // FB2: a folder of its own, by time, PC and kind, with the job attached.
    let r = call(&mut s, "feedback", None, json!({"mode": "send", "kind": "bug", "text": "  Nest all put two parts on top of each other.\n", "attach_job": jp.to_str().unwrap()}));
    let folder = std::path::PathBuf::from(r["data"]["folder"].as_str().unwrap());
    assert_eq!(r["data"]["in_library"], json!(true), "{r}");
    assert_eq!(folder.parent().unwrap(), d.join("library").join("Feedback"));
    assert!(folder.file_name().unwrap().to_string_lossy().ends_with("PROG-1 Problem"), "{}", folder.display());
    let txt = std::fs::read_to_string(folder.join("note.txt")).unwrap();
    assert!(txt.starts_with("Problem\n\nNest all put two parts on top of each other.\n"), "{txt}");
    assert!(txt.contains("Who: kim on PROG-1 (agent)") && txt.contains("Screen: agent") && txt.contains("Attached: job.snjob"), "{txt}");
    assert_eq!(std::fs::read(folder.join("job.snjob")).unwrap(), std::fs::read(&jp).unwrap());
    // FB5: the public link carries the text and version, never who or the job.
    let link = r["data"]["github_link"].as_str().unwrap();
    assert!(link.starts_with("https://github.com/KurfLabs/nestpro/issues/new?title=Problem%3A%20Nest%20all"), "{link}");
    assert!(!link.contains("PROG-1") && !link.contains("kim") && !link.contains("DEMO-001"), "{link}");
    // FB2: a second note in the same minute gets a folder of its own.
    let r2 = call(&mut s, "feedback", None, json!({"mode": "send", "kind": "idea", "text": "Remember the last sheet size"}));
    assert_ne!(r2["data"]["folder"], r["data"]["folder"]);
    clock.advance(std::time::Duration::from_secs(60));
    call(&mut s, "feedback", None, json!({"mode": "send", "kind": "question", "text": "How do I turn a part by 45°?"}));
    // FB9: newest first; limit keeps the newest.
    let l = call(&mut s, "feedback", None, json!({"mode": "list"}));
    let kinds: Vec<&str> = l["data"]["notes"].as_array().unwrap().iter().map(|n| n["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds[0], "question", "{l}");
    assert_eq!(kinds.len(), 3);
    let l = call(&mut s, "feedback", None, json!({"mode": "list", "limit": 1}));
    assert_eq!(l["data"]["notes"].as_array().unwrap().len(), 1);
    assert_eq!(l["data"]["notes"][0]["who"], json!("kim on PROG-1 (agent)"));
    // Refused, saving nothing: no text, an unknown kind, a file that isn't a job.
    assert!(err(&mut s, "feedback", json!({"mode": "send", "text": "  "})).contains("Nothing was saved"));
    assert!(err(&mut s, "feedback", json!({"mode": "send", "kind": "rant", "text": "x"})).contains("problem, idea or question"));
    let not_job = d.join("notes.txt");
    std::fs::write(&not_job, "hello").unwrap();
    assert!(err(&mut s, "feedback", json!({"mode": "send", "text": "x", "attach_job": not_job.to_str().unwrap()})).contains("not a job file"));
    assert_eq!(std::fs::read_dir(d.join("library").join("Feedback")).unwrap().count(), 3, "nothing saved by a refusal");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn feedback_without_a_library_is_saved_on_this_pc() {
    // FB3: no Library to put it in: this PC's own Feedback folder, and it says so.
    let d = dir("feedback_no_library");
    let mut ctx = Ctx::builtin();
    ctx.library_dir = d.join("gone");
    ctx.who = Who::new("kim", "PROG-NOLIB").as_agent();
    let mut s = Session::new(ctx);
    let r = call(&mut s, "feedback", None, json!({"mode": "send", "text": "The share dropped"}));
    assert_eq!(r["data"]["in_library"], json!(false), "{r}");
    assert!(r["message"].as_str().unwrap().contains("saved on this PC"), "{r}");
    let folder = std::path::PathBuf::from(r["data"]["folder"].as_str().unwrap());
    assert_eq!(folder.parent().unwrap(), crate::engine::feedback::own_dir());
    assert!(!d.join("gone").exists(), "no Library folder is made for it");
    let l = call(&mut s, "feedback", None, json!({"mode": "list"}));
    assert!(l["data"]["notes"].as_array().unwrap().iter().any(|n| n["text"] == json!("The share dropped")), "{l}");
    let _ = std::fs::remove_dir_all(&folder);
    let _ = std::fs::remove_dir_all(&d);
}

/// SR13: Nest all cuts a sheet again, as one nesting with cycles, while the
/// parts left fill the same layout; with equal_sheets=false every sheet is
/// its own nesting. Totals count every cycle (SR1).
#[test]
fn agent_nest_cuts_equal_sheets_as_cycles() {
    let d = dir("equal_sheets");
    let jp = d.join("e.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(stock_ctx(&d));
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100, "qty": 100}));
    let r = call(&mut s, "nest", None, json!({"stock": "off"}));
    let i = call(&mut s, "info", None, json!({}));
    let sheets = i["data"]["sheets"].as_array().unwrap();
    let per = sheets[0]["parts"].as_u64().unwrap();
    let cycles = sheets[0]["cycles"].as_u64().unwrap();
    assert!(cycles >= 2, "{i}");
    assert_eq!(cycles, 100 / per, "the parts left fill sheet 1 {} times", 100 / per);
    assert_eq!(i["data"]["totals"]["nested"], 100, "{i}");
    let cut: u64 = sheets.iter().map(|x| x["cycles"].as_u64().unwrap()).sum();
    assert_eq!(i["data"]["totals"]["sheets"], cut);
    assert_eq!(i["data"]["totals"]["nestings"], sheets.len());
    assert!(r["message"].as_str().unwrap().contains(&format!("sheet 1 ×{cycles}")), "{r}");
    // Off: the same layout comes out as separate sheets.
    call(&mut s, "nest", None, json!({"stock": "off", "equal_sheets": false}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert!(j.sheets.len() as u64 > sheets.len() as u64);
    assert!(j.formats.iter().all(|f| f.runs() == 1));
    assert_eq!(crate::nest::pieces_on(&j.sheets, &j.formats), 100);
    let _ = std::fs::remove_dir_all(&d);
}

/// SR3, SR7, SR8, SR10, SR20: sheet-cycles cuts a sheet more times only as
/// far as the parts left fill it, gives the parts back when lowered, and a
/// part placed on a sheet cut several times takes a piece for every cycle.
#[test]
fn agent_sheet_cycles_follow_the_parts_left() {
    let d = dir("sheet_cycles");
    let jp = d.join("c.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(stock_ctx(&d));
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100, "qty": 40}));
    call(&mut s, "nest", None, json!({"stock": "off", "equal_sheets": false}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    let per = j.sheets[0].len() as u64;
    assert!(per < 40 && j.sheets.len() == 2, "{per} on sheet 1, {} sheets", j.sheets.len());
    let q = call(&mut s, "sheet-cycles", None, json!({"sheet": 1}));
    assert_eq!((q["data"]["cycles"].as_u64(), q["data"]["most"].as_u64()), (Some(1), Some(1)), "{q}");
    let e = err(&mut s, "sheet-cycles", json!({"sheet": 1, "cycles": 2}));
    assert!(e.contains("at most 1") && e.contains("raise their quantities"), "{e}");
    assert!(err(&mut s, "sheet-cycles", json!({"sheet": 1, "cycles": 0})).contains("sheet-delete"));
    // Enough parts for sheet 1 twice more.
    call(&mut s, "edit-part", None, json!({"part": 1, "qty": 40 + 2 * per}));
    let r = call(&mut s, "sheet-cycles", None, json!({"sheet": 1, "cycles": 3}));
    assert_eq!(r["data"]["cycles"], 3, "{r}");
    let i = call(&mut s, "info", None, json!({}));
    assert_eq!(i["data"]["totals"]["nested"], 40 + 2 * per, "{i}");
    assert_eq!(i["data"]["totals"]["sheets"], 4);
    assert_eq!(i["data"]["parts"][0]["missing"], 0);
    // A small part ordered once, put on sheet 1, takes one piece for each of
    // its three cycles: the order grows by the two beyond it.
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 10, "h": 10, "qty": 1}));
    call(&mut s, "place", None, json!({"sheet": 1, "part": 2}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert_eq!(j.parts[1].qty, 3);
    assert_eq!(crate::nest::placed_on(&j.sheets, &j.formats, 1), 3);
    // Lowering gives the parts back.
    call(&mut s, "sheet-cycles", None, json!({"sheet": 1, "cycles": 1}));
    let i = call(&mut s, "info", None, json!({}));
    assert_eq!(i["data"]["totals"]["sheets"], 2, "{i}");
    assert_eq!(i["data"]["parts"][0]["missing"], 2 * per, "{i}");
    assert_eq!(i["data"]["parts"][1]["missing"], 2, "{i}");
    let _ = std::fs::remove_dir_all(&d);
}

/// SR2, SR4, SS16: a stock sheet cut several times takes a stock sheet each
/// time and leaves its remnants that many times; the stock caps the cycles.
#[test]
fn agent_sheet_cycles_take_stock_and_store_remnants_per_cycle() {
    let d = dir("cycles_stock");
    let jp = d.join("k.snjob");
    let jp = jp.to_str().unwrap();
    let mut ctx = stock_ctx(&d);
    ctx.cfg.stock.fallback_job_size = false;
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "thickness": 3}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "S", "w": 1000, "h": 500, "thickness": 3, "qty": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100, "qty": 10}));
    call(&mut s, "nest", None, json!({"stock": "only"}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert_eq!((j.sheets.len(), j.sheets[0].len()), (1, 10));
    let mx = j.sheets[0].iter().map(|p| p.x + p.w).fold(0.0, f64::max);
    call(&mut s, "remnant", None, json!({"mode": "line", "x": mx + 20.0}));
    call(&mut s, "edit-part", None, json!({"part": 1, "qty": 40}));
    // The stock has 3 sheets: the parts would fill 4.
    let q = call(&mut s, "sheet-cycles", None, json!({"sheet": 1}));
    assert_eq!((q["data"]["most_by_parts"].as_u64(), q["data"]["most_by_stock"].as_u64(), q["data"]["most"].as_u64()), (Some(4), Some(3), Some(3)), "{q}");
    let e = err(&mut s, "sheet-cycles", json!({"sheet": 1, "cycles": 4}));
    assert!(e.contains("at most 3") && e.contains("stock"), "{e}");
    call(&mut s, "sheet-cycles", None, json!({"sheet": 1, "cycles": 2}));
    call(&mut s, "stock-book", None, json!({"mode": "book"}));
    let list = call(&mut s, "stock", None, json!({"mode": "list", "show_zero": true}));
    let items = list["data"]["sheets"].as_array().unwrap();
    let qty = |r: &str| items.iter().find(|x| x["ref"] == r).map(|x| x["qty"].as_i64().unwrap());
    assert_eq!(qty("S"), Some(1), "two sheets taken: {list}");
    let rem: Vec<&Value> = items.iter().filter(|x| x["remnant"] == true).collect();
    assert_eq!(rem.len(), 1, "{list}");
    assert_eq!(rem[0]["qty"], 2, "one remnant for each cycle: {list}");
    // Back to once: a sheet and a remnant go back.
    call(&mut s, "sheet-cycles", None, json!({"sheet": 1, "cycles": 1}));
    call(&mut s, "stock-book", None, json!({"mode": "book"}));
    let list = call(&mut s, "stock", None, json!({"mode": "list", "show_zero": true}));
    let items = list["data"]["sheets"].as_array().unwrap();
    assert_eq!(items.iter().find(|x| x["ref"] == "S").map(|x| x["qty"].as_i64().unwrap()), Some(2), "{list}");
    let rem: Vec<&Value> = items.iter().filter(|x| x["remnant"] == true && x["qty"].as_i64().unwrap() > 0).collect();
    assert_eq!((rem.len(), rem[0]["qty"].as_i64()), (1, Some(1)), "{list}");
    let _ = std::fs::remove_dir_all(&d);
}

/// SS16, ST12 with cycles: a sheet cut twice stores 2 of its remnant; release
/// takes both back, and once one is used elsewhere a change of cycles keeps
/// the batch instead of making it again.
#[test]
fn remnants_stored_per_cycle_go_back_whole_and_stay_once_used() {
    let d = dir("cycles_remnants");
    let jp = d.join("r.snjob");
    let jp = jp.to_str().unwrap();
    let mut ctx = stock_ctx(&d);
    ctx.cfg.stock.fallback_job_size = false;
    let lib = ctx.library_dir.clone();
    let mut s = Session::new(ctx);
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "thickness": 3}));
    call(&mut s, "stock", None, json!({"mode": "create", "ref": "S", "w": 1000, "h": 500, "thickness": 3, "qty": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100, "qty": 10}));
    call(&mut s, "nest", None, json!({"stock": "only"}));
    call(&mut s, "edit-part", None, json!({"part": 1, "qty": 20}));
    call(&mut s, "sheet-cycles", None, json!({"sheet": 1, "cycles": 2}));
    let j = jobfile::load(Path::new(jp)).unwrap();
    assert_eq!((j.sheets.len(), j.runs(0)), (1, 2));
    let mx = j.sheets[0].iter().map(|p| p.x + p.w).fold(0.0, f64::max);
    call(&mut s, "remnant", None, json!({"mode": "line", "x": mx + 20.0}));
    call(&mut s, "stock-book", None, json!({"mode": "book"}));
    let made = jobfile::load(Path::new(jp)).unwrap().formats[0].made.clone();
    let qty = |r: &str| crate::stock::Stock::load(&lib).unwrap().get(r).map_or(0, |it| it.qty);
    assert_eq!((made.len(), qty(&made[0]), qty("S")), (1, 2, 1));
    call(&mut s, "stock-book", None, json!({"mode": "release"}));
    assert_eq!((qty(&made[0]), qty("S")), (0, 3), "both remnants and both sheets back");
    // Booked again, then another job takes one of the two remnants.
    call(&mut s, "stock-book", None, json!({"mode": "book"}));
    let made = jobfile::load(Path::new(jp)).unwrap().formats[0].made.clone();
    let lib_w = crate::library::Library::at(&lib, &crate::shared::Who::new("sam", "PROG-1"), &crate::shared::Clock::pc());
    crate::stock::Stock::update(&lib_w, |st| st.change_qty(&made[0], -1)).unwrap();
    call(&mut s, "sheet-cycles", None, json!({"sheet": 1, "cycles": 1}));
    call(&mut s, "stock-book", None, json!({"mode": "book"}));
    assert_eq!(jobfile::load(Path::new(jp)).unwrap().formats[0].made, made, "the used batch is kept");
    assert_eq!(qty(&made[0]), 1);
    let _ = std::fs::remove_dir_all(&d);
}

/// SR1: the sheets said in a message, a long list of sheets cut several
/// times cut short.
#[test]
fn sheets_text_names_the_sheets_cut_several_times() {
    let f = |c: u32| SheetFormat { cycles: c, ..SheetFormat::rect(1000.0, 500.0) };
    assert_eq!(sheets_text(&[f(1), f(1)], 2), "2 sheet(s)");
    assert_eq!(sheets_text(&[f(2), f(1)], 2), "3 sheets (2 nestings: sheet 1 ×2)");
    let long: Vec<SheetFormat> = (0..6).map(|_| f(2)).collect();
    assert_eq!(sheets_text(&long, 6), "12 sheets (6 nestings: sheet 1 ×2, sheet 2 ×2, sheet 3 ×2, 3 more cut several times)");
}

/// A plate whose Ø60 hole is drawn as 120 short LINEs, the corners a hair
/// off the circle (±0.02 mm, as some CAD exports write them), and its R10
/// corner as 18 more.
fn faceted_plate_dxf(path: &Path) {
    use std::f64::consts::{FRAC_PI_2, TAU};
    let line = |a: [f64; 2], b: [f64; 2]| format!("0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a[0], a[1], b[0], b[1]);
    let hole: Vec<[f64; 2]> = (0..120).map(|k| (k, k as f64 * TAU / 120.0)).map(|(k, a)| (30.0 + if k % 2 == 0 { 0.02 } else { -0.02 }, a)).map(|(r, a)| [100.0 + r * a.cos(), 50.0 + r * a.sin()]).collect();
    let mut outline = vec![[0.0, 0.0], [200.0, 0.0], [200.0, 90.0]];
    outline.extend((1..18).map(|k| FRAC_PI_2 * k as f64 / 18.0).map(|a| [190.0 + 10.0 * a.cos(), 90.0 + 10.0 * a.sin()]));
    outline.extend([[190.0, 100.0], [0.0, 100.0]]);
    let ring = |v: &[[f64; 2]]| (0..v.len()).map(|k| line(v[k], v[(k + 1) % v.len()])).collect::<String>();
    std::fs::write(path, format!("0\nSECTION\n2\nENTITIES\n{}{}0\nENDSEC\n0\nEOF\n", ring(&outline), ring(&hole))).unwrap();
}

/// How many arcs the LC5's writer finds along each closed contour of part 1.
fn lc5_arcs(jp: &str) -> Vec<usize> {
    let j = jobfile::load(Path::new(jp)).unwrap();
    let g = j.parts[0].custom.clone().unwrap();
    g.contours.iter().map(|c| crate::blm::fit_moves(&c.path()).iter().filter(|m| matches!(m, crate::blm::Move::Arc { .. })).count()).collect()
}

#[test]
fn an_agent_smooths_a_hole_drawn_as_short_lines_into_arcs() {
    // SM10–SM21 through the operations: a hole drawn as many short lines,
    // their corners off the circle, goes to the LC5 as straight moves until
    // it is smoothed.
    let d = dir("smooth");
    let dxf = d.join("DEMO-001.dxf");
    faceted_plate_dxf(&dxf);
    let job = d.join("smooth.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1500, "h": 1000, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": dxf.to_str().unwrap()}));
    assert_eq!(lc5_arcs(jp), vec![0, 1], "unsmoothed: the hole is 120 straight moves, the exact R10 corner already one arc");
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let before = jobfile::load(Path::new(jp)).unwrap();
    let placed = before.sheets[0].clone();
    // The default tolerance of the command (0.5 mm).
    let r = call(&mut s, "smooth", None, json!({"part": 1}));
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("arc(s)") && m.contains("nest again"), "{m}");
    // SM23: only the hole; the R10 corner is already a true arc, kept as it is.
    assert_eq!(r["data"]["contours"], json!([1]), "{r}");
    let arcs = lc5_arcs(jp);
    assert!((1..=4).contains(&arcs[0]) && arcs[1] == 1, "the hole goes out as a few arcs: {arcs:?}");
    let after = jobfile::load(Path::new(jp)).unwrap();
    assert_eq!(after.sheets[0].len(), placed.len(), "nested copies stay");
    let g = after.parts[0].custom.clone().unwrap();
    // The arcs run through the drawing's corners (±0.02 mm off): the hole
    // stays Ø60 well within the 0.5 mm tolerance.
    let off = g.contours[0].pts.iter().map(|p| ((p[0] - 100.0).hypot(p[1] - 50.0) - 30.0).abs()).fold(0.0, f64::max);
    assert!(off < 0.1, "the hole is still Ø60: {off:.4} mm off");
    // A built-in shape is refused, in shop terms; a contour number checked.
    assert!(err(&mut s, "smooth", json!({"part": 1, "contours": "9"})).contains("contour"));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 50, "name": "DEMO-002"}));
    assert!(err(&mut s, "smooth", json!({"part": 2})).contains("built-in"));
    assert!(err(&mut s, "smooth", json!({"part": 1, "tolerance": 0})).contains("more than 0"));

    // On import: smooth=true with the import tolerance (0.05 mm) takes the
    // hole (each line within 0.05 of the circle) and notes it.
    let job2 = d.join("smooth2.snjob");
    let jp2 = job2.to_str().unwrap();
    call(&mut s, "new", Some(jp2), json!({"w": 1500, "h": 1000}));
    let r = call(&mut s, "import-drawing", None, json!({"path": dxf.to_str().unwrap(), "smooth": true}));
    assert!(r["message"].as_str().unwrap().contains("smoothed"), "{r}");
    let j2 = jobfile::load(Path::new(jp2)).unwrap();
    let hole2 = j2.parts[0].custom.clone().unwrap().contours[0].pts.clone();
    // The LC5's writer may join the smoothed arcs, all but on one circle,
    // into one move: one arc instead of 120 straight moves.
    assert!(lc5_arcs(jp2)[0] >= 1 && hole2.len() < 120, "{:?}, hole of {} points, {r}", lc5_arcs(jp2), hole2.len());
    // A tolerance too tight for the ±0.02 mm corners leaves the hole alone.
    let job3 = d.join("smooth3.snjob");
    let jp3 = job3.to_str().unwrap();
    call(&mut s, "new", Some(jp3), json!({"w": 1500, "h": 1000}));
    call(&mut s, "import-drawing", None, json!({"path": dxf.to_str().unwrap(), "smooth_tolerance": 0.01}));
    assert_eq!(lc5_arcs(jp3)[0], 0);
}

#[test]
fn smooth_says_a_part_of_true_arcs_needs_no_smoothing() {
    // SM22 through the operations: a slot plate whose slot ends are true
    // half circles (bulge -1) needs no smoothing at any tolerance that
    // changes nothing; the faceted plate's hole is named instead.
    let d = dir("smooth_true_arcs");
    let dxf = d.join("DEMO-SLOT.dxf");
    // A 120 × 60 plate with a 15 mm wide slot, drawn as two polylines.
    let poly = |pts: &[(f64, f64, f64)]| {
        let mut s = format!("0\nLWPOLYLINE\n8\n0\n90\n{}\n70\n1\n", pts.len());
        for (x, y, b) in pts {
            s += &format!("10\n{x}\n20\n{y}\n42\n{b}\n");
        }
        s
    };
    let plate = poly(&[(0.0, 0.0, 0.0), (120.0, 0.0, 0.0), (120.0, 60.0, 0.0), (0.0, 60.0, 0.0)]);
    let slot = poly(&[(30.0, 22.5, 0.0), (90.0, 22.5, 1.0), (90.0, 37.5, 0.0), (30.0, 37.5, 1.0)]);
    std::fs::write(&dxf, format!("0\nSECTION\n2\nENTITIES\n{plate}{slot}0\nENDSEC\n0\nEOF\n")).unwrap();
    let job = d.join("slot.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1500, "h": 1000, "material": "steel", "thickness": 3}));
    call(&mut s, "import-drawing", None, json!({"path": dxf.to_str().unwrap()}));
    let r = call(&mut s, "smooth", None, json!({"part": 1, "tolerance": 0.05}));
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("needs no smoothing") && m.contains("true arcs") && !m.contains("larger tolerance"), "{m}");
    assert_eq!(r["data"]["contours"], json!([]), "{r}");

    // The faceted plate's hole (120 lines off the circle) is named, and only
    // there is a larger tolerance asked for; its R10 corner is a true arc.
    let dxf2 = d.join("DEMO-001.dxf");
    faceted_plate_dxf(&dxf2);
    let job2 = d.join("faceted.snjob");
    call(&mut s, "new", Some(job2.to_str().unwrap()), json!({"w": 1500, "h": 1000}));
    call(&mut s, "import-drawing", None, json!({"path": dxf2.to_str().unwrap()}));
    let r = call(&mut s, "smooth", None, json!({"part": 1, "tolerance": 0.01}));
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("contour(s) 1 ") && m.contains("larger tolerance") && m.contains("other curves are already true arcs"), "{m}");

    // A plain plate has nothing to smooth.
    let dxf3 = d.join("DEMO-RECT.dxf");
    std::fs::write(&dxf3, format!("0\nSECTION\n2\nENTITIES\n{plate}0\nENDSEC\n0\nEOF\n")).unwrap();
    let job3 = d.join("rect.snjob");
    call(&mut s, "new", Some(job3.to_str().unwrap()), json!({"w": 1500, "h": 1000}));
    call(&mut s, "import-drawing", None, json!({"path": dxf3.to_str().unwrap()}));
    let r = call(&mut s, "smooth", None, json!({"part": 1}));
    assert!(r["message"].as_str().unwrap().contains("nothing to smooth"), "{r}");
}

#[test]
fn an_agent_snips_overhanging_lines_and_cuts_a_bridge_across_a_hole() {
    // BE13 on import, then BE4, BE6, BE7, BE10 through break-elements.
    let d = dir("break_elements");
    let job = d.join("modify.snjob");
    let jp = job.to_str().unwrap();
    // A 100 × 50 plate drawn as four lines whose top runs 5 mm past both
    // sides, a 10 mm line standing on the top edge inside, a hole Ø20.
    let line = |a: [f64; 4]| format!("0\nLINE\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a[0], a[1], a[2], a[3]);
    let mut body = String::new();
    for l in [[-5.0, 50.0, 105.0, 50.0], [0.0, 0.0, 0.0, 50.0], [0.0, 0.0, 100.0, 0.0], [100.0, 0.0, 100.0, 50.0], [50.0, 50.0, 50.0, 40.0]] {
        body.push_str(&line(l));
    }
    body.push_str("0\nCIRCLE\n10\n25\n20\n25\n40\n10\n");
    let dxf = d.join("DEMO-001.dxf");
    std::fs::write(&dxf, format!("0\nSECTION\n2\nENTITIES\n{body}0\nENDSEC\n0\nEOF\n")).unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1500, "h": 1000}));
    let r = call(&mut s, "import-drawing", None, json!({"path": dxf.to_str().unwrap(), "qty": 2}));
    assert!(r.to_string().contains("ran past each other"), "{r}");
    let kinds = |s: &mut Session| {
        let info = call(s, "part-info", None, json!({"part": 1}));
        let c = info["data"]["contours"].as_array().unwrap().clone();
        (c.iter().filter(|c| c["closed"] == true).count(), c.iter().filter(|c| c["closed"] == false).count(), info["data"]["w"].as_f64().unwrap())
    };
    assert_eq!(kinds(&mut s), (2, 1, 100.0), "plate and hole closed, the stub inside kept");
    call(&mut s, "nest", None, json!({"stock": "off"}));
    // Cut 1: the base is the top edge, the piece the stub.
    let r = call(&mut s, "break-elements", None, json!({"part": 1, "mode": "cut", "base": "20,50", "cut": "50,45"}));
    assert!(r["message"].as_str().unwrap().contains("open lines 1 → 0"), "{r}");
    assert_eq!(kinds(&mut s), (2, 0, 100.0));
    // A bridge 3 mm wide across the hole: two holes, and the nest is out of date.
    let r = call(&mut s, "break-elements", None, json!({"part": 1, "mode": "bridge", "first": [25, 35], "second": [25, 15], "width": 3}));
    assert!(r["message"].as_str().unwrap().contains("holes cut 1 → 2"), "{r}");
    assert_eq!(kinds(&mut s), (3, 0, 100.0));
    assert!(call(&mut s, "info", None, json!({})).to_string().contains("nest again"));
    // Refusals say what to do instead, and change nothing.
    // Two edges of the outline meeting at its corner don't cross (BE3).
    let e = err(&mut s, "break-elements", json!({"part": 1, "mode": "cut", "base": "80,50", "cut": "100,25"}));
    assert!(e.contains("doesn't cross or touch the base"), "{e}");
    assert!(err(&mut s, "break-elements", json!({"part": 1, "mode": "bridge", "first": "60,50", "second": "60,0", "width": 3})).contains("separate pieces"));
    assert!(err(&mut s, "break-elements", json!({"part": 1, "mode": "join", "first": "200,200", "second": "60,0"})).contains("No line"));
    assert!(err(&mut s, "break-elements", json!({"part": 1, "mode": "bridge", "first": "60,50", "second": "60,0"})).contains("width"));
    assert_eq!(kinds(&mut s), (3, 0, 100.0));
    // Break keeps a closed contour closed and cut.
    let r = call(&mut s, "break-elements", None, json!({"part": 1, "mode": "break", "at": "70,0"}));
    assert!(r["message"].as_str().unwrap().contains("stays closed"), "{r}");
    assert_eq!(kinds(&mut s), (3, 0, 100.0));
    let _ = std::fs::remove_dir_all(&d);
}

/// DR9–DR11: an agent measures a part like the part screen's Measure tools:
/// the slot's ends read back as R12 arcs, its centres snap, and distances and
/// angles come out in part mm.
#[test]
fn part_measure_reads_radii_and_snaps_like_the_part_screen() {
    let d = dir("part_measure");
    let jp = d.join("m.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "slotted-plate", "w": 200, "h": 100, "qty": 1}));
    // Every line, arc and circle: the slot's two ends are arcs of R12.
    let all = call(&mut s, "part-measure", None, json!({"part": 1}));
    let f = all["data"]["features"].as_array().unwrap();
    let arcs: Vec<&Value> = f.iter().filter(|x| x["kind"] == "arc").collect();
    assert_eq!(arcs.len(), 2, "{all}");
    assert!(arcs.iter().all(|a| a["radius_mm"] == 12.0 && a["diameter_mm"] == 24.0 && a["sweep_deg"] == 180.0 && a["contour"] == 1), "{all}");
    assert_eq!(f.iter().filter(|x| x["kind"] == "line").count(), 6, "{all}");
    // One point: the arc there.
    let one = call(&mut s, "part-measure", None, json!({"part": 1, "points": "160,50.3"}));
    assert_eq!(one["data"]["feature"]["radius_mm"], 12.0, "{one}");
    assert!(one["message"].as_str().unwrap().contains("radius 12.000"), "{one}");
    // Centre to centre of the slot's ends, each point snapped from near the centre.
    let two = call(&mut s, "part-measure", None, json!({"part": 1, "points": "148.4,50.2;51.7,49.8", "snap": "center"}));
    assert_eq!(two["data"]["distance_mm"], 96.0, "{two}");
    assert_eq!(two["data"]["points"][0]["snapped_to"], "center", "{two}");
    // End points of the outline, and the angle at a corner.
    let three = call(&mut s, "part-measure", None, json!({"part": 1, "points": "199.5,0.4;0.3,0.2;0.2,99.6", "snap": "end"}));
    assert_eq!(three["data"]["angle_deg"], 90.0, "{three}");
    assert!(err(&mut s, "part-measure", json!({"part": 1, "snap": "tangent"})).contains("isn't one of"));
    assert!(err(&mut s, "part-measure", json!({"part": 1, "points": "0,0;1,1;2,2;3,3"})).contains("up to three"));
}

/// A number that isn't one (inf, 1e999, NaN) is refused where arguments are
/// read: saved, it would be written as null and the job could never be opened.
#[test]
fn a_number_that_isnt_finite_is_refused_and_the_job_still_opens() {
    let d = dir("non_finite");
    let jp = d.join("n.snjob");
    let jp = jp.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    let e = s.call("new", Some(d.join("inf.snjob").to_str().unwrap()), &json!({"w": "inf", "h": 1500})).err().expect("new w=inf should be refused");
    assert!(e.contains("w:"), "{e}");
    call(&mut s, "new", Some(jp), json!({"w": 3000, "h": 1500, "thickness": 3}));
    for (op, args) in [
        ("add-shape", json!({"shape": "rectangle", "w": "1e999", "h": 100})),
        ("add-shape", json!({"shape": "rectangle", "w": 100, "h": "NaN"})),
        ("set-sheet", json!({"w": "Infinity"})),
    ] {
        assert!(err(&mut s, op, args.clone()).contains("number"), "{op} {args}");
    }
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    for p in ["NaN,0;NaN,1500", "inf,0;inf,1500"] {
        let e = err(&mut s, "cut-line", json!({"sheet": 1, "points": p}));
        assert!(e.contains("two numbers"), "{p}: {e}");
    }
    call(&mut s, "info", None, json!({}));
}

/// A job file whose sheet places a part the job doesn't have (a hand edit, a
/// sync clash) is refused, naming the sheet and the part, instead of crashing.
#[test]
fn a_job_file_placing_a_part_it_doesnt_have_is_refused_not_a_crash() {
    let d = dir("missing_part");
    let job = d.join("m.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100, "qty": 2}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    v["sheets"][0][1]["part"] = json!(7);
    std::fs::write(&job, v.to_string()).unwrap();
    let mut s = Session::new(Ctx::builtin());
    let e = s.call("info", Some(jp), &json!({})).err().expect("info should refuse the damaged job");
    assert!(e.contains("sheet 1") && e.contains("part 8"), "{e}");
    // The largest part number a file can hold is refused the same way.
    v["sheets"][0][1]["part"] = json!(usize::MAX);
    std::fs::write(&job, v.to_string()).unwrap();
    let e = s.call("info", Some(jp), &json!({})).err().expect("info should refuse the damaged job");
    assert!(e.contains(&format!("part {}", usize::MAX)), "{e}");
}

/// Whole numbers are taken as given or refused: a quantity never wraps
/// round or snaps to 0, and a part number is never rounded.
#[test]
fn a_quantity_or_part_number_out_of_range_is_refused_not_wrapped() {
    let d = dir("whole_numbers");
    let jp = d.join("q.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100, "qty": 2}));
    let e = err(&mut s, "add-shape", json!({"shape": "rectangle", "w": 100, "h": 100, "qty": 5_000_000_000u64}));
    assert!(e.contains("qty"), "{e}");
    let e = err(&mut s, "edit-part", json!({"part": 1, "qty": -5}));
    assert!(e.contains("qty") && e.contains("0 or more"), "{e}");
    let e = err(&mut s, "edit-part", json!({"part": 1.5, "qty": 3}));
    assert!(e.contains("numbered 1"), "{e}");
    let info = call(&mut s, "info", None, json!({}));
    assert_eq!(info["data"]["parts"].as_array().map(Vec::len), Some(1), "{info}");
}

/// A call that changes nothing doesn't use up undo: `undo` after it takes
/// back the last real change.
#[test]
fn a_call_that_changes_nothing_leaves_undo_alone() {
    let d = dir("noop_undo");
    let jp = d.join("u.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100}));
    call(&mut s, "clear-sheets", None, json!({}));
    call(&mut s, "undo", None, json!({}));
    let info = call(&mut s, "info", None, json!({}));
    assert_eq!(info["data"]["parts"].as_array().map(Vec::len), Some(0), "undo took back the call that changed nothing: {info}");
    // Across runs too (the copy beside the file).
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 100}));
    call(&mut s, "clear-sheets", None, json!({}));
    let mut s = Session::new(Ctx::builtin());
    let _ = s.call("undo", Some(jp.to_str().unwrap()), &json!({})).map_err(|e| panic!("{e}"));
    let info = call(&mut s, "info", None, json!({}));
    assert_eq!(info["data"]["parts"].as_array().map(Vec::len), Some(0), "{info}");
}

/// A turn by a huge angle says the angle it turned by (a whole number of
/// turns taken off), never "inf°".
#[test]
fn a_turn_by_a_huge_angle_says_the_angle_it_turned_by() {
    let d = dir("huge_turn");
    let jp = d.join("t.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "disc", "w": 100, "qty": 1}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let r = call(&mut s, "turn", None, json!({"sheet": 1, "items": "1", "angle": 1e308}));
    let m = r["message"].as_str().unwrap();
    let said: f64 = m.split(" by ").nth(1).and_then(|t| t.split('°').next()).and_then(|n| n.parse().ok()).unwrap_or(f64::NAN);
    assert!(said.abs() < 360.0 && (said - 1e308 % 360.0).abs() < 0.01, "{m}");
    assert_eq!(call(&mut s, "turn", None, json!({"sheet": 1, "items": "1", "angle": -90}))["message"].as_str().unwrap().split(';').next(), Some("Turned #1 by -90°"));
}

// --- work orders for agents (F38, F39, AG9–AG12) ---

const WO_JOB: &str = "6650aaaaaaaaaaaaaaaaaaaa";
const WO_ITEM: &str = "6650abababababababababab";
const WO_DXF: &str = "6650bbbbbbbbbbbbbbbbbbbb";
const WO_PDF: &str = "6650f1f1f1f1f1f1f1f1f1f1";
const WO_STEP: &str = "6650f2f2f2f2f2f2f2f2f2f2";
const WO_SO: &str = "6650cdcdcdcdcdcdcdcdcdcd";
const WO_ITM: &str = "6650acacacacacacacacacac";

/// A 4 × 2 inch plate with a hole, a line on an ETCH layer and a dimension.
const WO_PLATE: &str = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
0\nLINE\n8\n0\n10\n0\n20\n0\n11\n4\n21\n0\n0\nLINE\n8\n0\n10\n4\n20\n0\n11\n4\n21\n2\n\
0\nLINE\n8\n0\n10\n4\n20\n2\n11\n0\n21\n2\n0\nLINE\n8\n0\n10\n0\n20\n2\n11\n0\n21\n0\n\
0\nCIRCLE\n8\n0\n10\n1\n20\n1\n40\n0.25\n\
0\nLINE\n8\nETCH\n10\n2\n20\n1\n11\n3.5\n21\n1\n\
0\nLINE\n8\nDIM\n10\n0\n20\n-1\n11\n4\n21\n-1\n0\nENDSEC\n0\nEOF\n";

/// A stand-in order system with one work order (DEMO-WO-7) on the laser
/// step: one part for Acme with a print and a model, the job's notes, its
/// routing notes and the customer's purchase order. `nested`: a nest is
/// stored on the step already.
fn work_order_shop(d: &Path, nested: bool) -> (Ctx, std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>) {
    let groups = format!(
        r#"{{"data":[{{"material":{{"id":"SS-304-Sheet-0.25","name":"304 SS 1/4\""}},"operation":{{"id":"op-laser","name":"Laser Cut"}},
        "jobOperations":[{{"jobOperationId":"jo1","job":{{"id":"{WO_JOB}","name":"J-1001"}},"item":{{"id":"{WO_ITEM}","name":"Bracket"}},"itemToMakeId":"{WO_ITM}","quantityToMake":12,"customerName":"Acme"}}],
        "workOrderOperations":[{{"workOrderOperationId":"6650eeeeeeeeeeeeeeeeeeee","workOrder":{{"id":"6650dddddddddddddddddddd","name":"DEMO-WO-7"}},"status":"scheduled","operationStatus":"Ready","sheetCount":{},"partCount":{},"machineTimeSeconds":0,"isNested":{nested}}}]}},
        {{"material":{{"id":"A36-Bar","name":"A36 Flat Bar"}},"operation":{{"id":"op-saw","name":"Saw"}},"jobOperations":[],"workOrderOperations":[]}}],"hasNextPage":false}}"#,
        if nested { 2 } else { 0 },
        if nested { 12 } else { 0 },
    );
    let manifest = format!(
        r#"{{"parts":[{{"jobOperationId":"jo1","job":{{"id":"{WO_JOB}","name":"J-1001"}},"customerName":"Acme","productionDueDateUtc":"2026-11-10T00:00:00Z",
        "item":{{"id":"{WO_ITEM}","name":"Bracket"}},"itemNumber":"BRK-1","itemRevision":"B","itemToMakeId":"{WO_ITM}","quantityToMake":12,"operation":{{"id":"op-laser","name":"Laser Cut"}},
        "material":{{"materialShapeId":"SS-304-Sheet-0.25","name":"304 SS 1/4\"","form":"sheet","materialName":"Stainless Steel 304 Sheet","grade":"304","thickness":0.25,"dimensionUnits":"Inch"}},
        "drawings":[{{"attachmentId":"{WO_DXF}","fileName":"BRK-1.dxf","ownerType":"item","isOperationSpecific":false}}]}}],"skipped":[]}}"#
    );
    let steps = format!(r#"[{{"id":"6650eeeeeeeeeeeeeeeeeeee","order":1,"status":"ready","operation":{{"id":"op-laser","name":"Laser Cut"}},"isNested":{nested},"jobOperations":[{{"jobId":"{WO_JOB}","jobNumber":1001,"jobName":"J-1001","itemToMakeId":"{WO_ITM}","jobOperationId":"jo1"}}]}}]"#);
    // As the system lists them: the job's copy of the item's print has another id and the same stored file.
    let files = format!(r#"[{{"id":"{WO_DXF}","fileId":"f-dxf","name":"BRK-1.dxf","size":400}},{{"id":"{WO_PDF}","fileId":"f-pdf","name":"BRK-1 rev B.pdf","size":9}},{{"id":"{WO_STEP}","fileId":"f-step","name":"BRK-1.step","size":11}},{{"id":"6650f9f9f9f9f9f9f9f9f9f9","fileId":"f-pdf","name":"BRK-1 rev B.pdf","size":9}},{{"id":"6650f8f8f8f8f8f8f8f8f8f8","fileId":"f-dxf-job","name":"brk-1.DXF","size":400}}]"#);
    fn leak(s: String) -> &'static str {
        Box::leak(s.into_boxed_str())
    }
    let (url, seen) = crate::integrations::mock::mock(vec![
        ("/api/nesting/nestable-jobs/list", 200, groups),
        ("/api/nesting/work-package-manifest", 200, manifest),
        (leak(format!("/api/attachments/{WO_DXF}/download")), 200, WO_PLATE.into()),
        (leak(format!("/api/attachments/{WO_PDF}/download")), 200, "%PDF-demo".into()),
        (leak(format!("/api/attachments/{WO_STEP}/download")), 200, "ISO-10303-21".into()),
        ("/api/attachments/list", 200, files),
        ("/items-to-make/list", 200, format!(r#"[{{"id":"{WO_ITM}","routingNotes":" Etch clear of the bend "}},{{"id":"itm2","routingNotes":"another line's"}}]"#)),
        // What each operation of the order line is told (before the work order's own steps: the first match answers).
        (leak(format!("/items-to-make/{WO_ITM}/operations/list")), 200, r#"[{"id":"jo2","name":"Brake","order":2,"instructions":"Bend up 90"},{"id":"jo1","name":"Laser Cut","order":1,"instructions":"Etch part number"}]"#.into()),
        (leak(format!("/api/jobs/{WO_JOB}")), 200, format!(r#"{{"notes":"ETCH PART NUMBER AND PO","salesOrderId":"{WO_SO}","salesOrderLineItemId":"6650adadadadadadadadadad"}}"#)),
        ("/part-line-items/6650adadadadadadadadadad", 200, r#"{"internalNotes":"Etch PO and line","customFields":{"OrderLine":"2"}}"#.into()),
        (leak(format!("/api/sales-orders/{WO_SO}")), 200, r#"{"number":55,"customerPoNumber":"PO-4471"}"#.into()),
        ("/operations/list", 200, steps),
    ]);
    let mut ctx = stock_ctx(d);
    let mut i = crate::integrations::Integration { base_url: url, units: crate::integrations::Units::Inch, work_orders: crate::integrations::WorkOrders::Planner, ..crate::integrations::Integration::new(crate::integrations::Provider::Fulcrum) };
    i.set_station(false, &crate::integrations::Ref { id: "op-laser".into(), name: "Laser Cut".into() }, "Fiber 1");
    *ctx.cfg.integration_mut(crate::integrations::Provider::Fulcrum) = i;
    ctx.cfg.machines = vec![crate::settings::Machine { name: "Fiber 1".into(), ..Default::default() }];
    ctx.erp_token = "tok".into();
    (ctx, seen)
}

#[test]
fn an_agent_lists_the_work_orders_waiting_for_a_nest() {
    let d = dir("wo_list");
    let (ctx, seen) = work_order_shop(&d, false);
    let mut s = Session::new(ctx);
    let r = call(&mut s, "work-orders", None, json!({}));
    let w = &r["data"]["work_orders"];
    assert_eq!(w.as_array().map(Vec::len), Some(1), "the saw's work isn't this shop's to cut: {r}");
    assert_eq!((w[0]["work_order"].as_str(), w[0]["operation"].as_str(), w[0]["machine"].as_str(), w[0]["nested"].as_bool()), (Some("DEMO-WO-7"), Some("Laser Cut"), Some("Fiber 1"), Some(false)));
    assert_eq!(w[0]["materials"], json!(["304 SS 1/4\""]));
    assert!(r["message"].as_str().unwrap().contains("1 waiting for a nest"), "{r}");
    // The token goes in the header, and only reading calls were made.
    let seen = seen.lock().unwrap();
    assert!(seen.iter().all(|c| c.1.contains("tok")), "{seen:?}");
    assert!(seen.iter().all(|c| !c.0.starts_with("PUT")), "{seen:?}");
    drop(seen);
    // A machine the shop doesn't have is said, with the ones it has.
    let e = err(&mut s, "work-orders", json!({"machine": "Plasma 9"}));
    assert!(e.contains("Fiber 1"), "{e}");
    assert_eq!(call(&mut s, "work-orders", None, json!({"machine": "fiber 1"}))["data"]["work_orders"].as_array().map(Vec::len), Some(1));
}

#[test]
fn an_agent_opens_a_work_order_with_its_papers_and_it_waits_for_review() {
    let d = dir("wo_open");
    let (ctx, seen) = work_order_shop(&d, false);
    let mut s = Session::new(ctx);
    let at = d.join("wo7");
    let r = call(&mut s, "work-order-open", None, json!({"work_order": "demo-wo-7", "dir": at.to_str().unwrap()}));
    let data = &r["data"];
    assert_eq!((data["work_order"].as_str(), data["waits_for_review"].as_bool(), data["machine"].as_str()), (Some("DEMO-WO-7"), Some(true), Some("Fiber 1")), "{r}");
    assert_eq!(data["jobs"].as_array().map(Vec::len), Some(1), "one material, one job: {r}");
    let job = data["jobs"][0]["job"].as_str().unwrap().to_string();
    assert!(Path::new(&job).is_file() && r["files"].as_array().is_some_and(|f| f.len() == 1), "{r}");
    let p = &data["jobs"][0]["parts"][0];
    assert_eq!((p["name"].as_str(), p["qty"].as_u64()), (Some("BRK-1 rev B"), Some(12)), "{p}");
    // F7: the ETCH layer came in as a mark, the dimension was left out.
    assert_eq!(p["contours"], json!({"cut": 2, "mark": 1}), "{p}");
    // F38: what the order says, on the order line.
    let o = &p["orders"][0];
    assert_eq!((o["job"].as_str(), o["customer"].as_str(), o["purchase_order"].as_str(), o["sales_order"].as_str()), (Some("J-1001"), Some("Acme"), Some("PO-4471"), Some("55")), "{o}");
    assert_eq!((o["job_notes"].as_str(), o["routing_notes"].as_str()), (Some("ETCH PART NUMBER AND PO"), Some("Etch clear of the bend")), "another line's routing notes stay off this one: {o}");
    assert_eq!((o["sales_order_line_notes"].as_str(), o["sales_order_line_fields"]["OrderLine"].as_str()), (Some("Etch PO and line"), Some("2")), "the sales order's line for the part: {o}");
    assert_eq!(o["operation_instructions"], json!([{"operation": "Laser Cut", "text": "Etch part number", "this_job_cuts_it": true}, {"operation": "Brake", "text": "Bend up 90"}]), "in run order, the one this job cuts said: {o}");
    // F39: the drawing as it came, the print and the model, on disk.
    let kinds: Vec<(&str, &str)> = p["papers"].as_array().unwrap().iter().map(|x| (x["kind"].as_str().unwrap(), x["name"].as_str().unwrap())).collect();
    assert_eq!(kinds, [("drawing", "BRK-1.dxf"), ("print", "BRK-1 rev B.pdf"), ("model", "BRK-1.step")], "{p}");
    assert!(p.get("papers_it_has_none_of").is_none(), "it has a print and a model: {p}");
    assert_eq!(p["papers"][0]["layers_came_in_as"], json!({"0": "cut (an open line on it is kept as a line that is never cut)", "DIM": "left out", "ETCH": "mark"}), "{p}");
    let file = |k: usize| std::fs::read_to_string(p["papers"][k]["file"].as_str().unwrap()).unwrap();
    assert!(file(0).contains("DIM"), "the drawing keeps every layer");
    assert_eq!((file(1).as_str(), file(2).as_str()), ("%PDF-demo", "ISO-10303-21"));
    assert!(Path::new(p["papers"][1]["file"].as_str().unwrap()).starts_with(at.join("papers")), "{p}");
    // The job file keeps it all: another session (the window, another agent) reads the same.
    let j = jobfile::load(Path::new(&job)).unwrap();
    assert!(j.review.as_ref().is_some_and(|r| r.questions.is_empty()));
    let link = j.erp.as_ref().unwrap();
    assert_eq!((link.papers.len(), link.work_order.as_ref().map(|w| w.name.as_str())), (3, Some("DEMO-WO-7")));
    assert_eq!(j.parts[0].erp[0].order.po, "PO-4471");
    // Nothing was sent to the order system.
    assert!(seen.lock().unwrap().iter().all(|c| !c.0.starts_with("PUT")));

    // AG12: status says where the job is and what comes next.
    let st = call(&mut s, "work-order", Some(&job), json!({}));
    assert_eq!((st["data"]["work_order"].as_str(), st["data"]["waits_for_review"].as_bool()), (Some("DEMO-WO-7"), Some(true)), "{st}");
    assert!(st["data"]["next"].as_str().unwrap().contains("contour-tech"), "{st}");
    assert_eq!(st["data"]["not_fully_nested"], json!(["BRK-1 rev B"]));

    // Opened twice: refused, the first files kept.
    let e = err(&mut s, "work-order-open", json!({"work_order": "DEMO-WO-7", "dir": at.to_str().unwrap()}));
    assert!(e.contains("exist already") && e.contains("force=true"), "{e}");
    call(&mut s, "work-order-open", None, json!({"work_order": "6650dddddddddddddddddddd", "step": "Laser Cut", "dir": at.to_str().unwrap(), "force": true}));
    // A name that isn't there says what is.
    let e = err(&mut s, "work-order-open", json!({"work_order": "WO-7", "dir": at.to_str().unwrap()}));
    assert!(e.contains("DEMO-WO-7"), "{e}");
    let e = err(&mut s, "work-order-open", json!({"work_order": "DEMO-WO-7", "step": "Punch", "dir": at.to_str().unwrap()}));
    assert!(e.contains("Laser Cut"), "{e}");
}

#[test]
fn a_work_order_with_a_nest_stored_is_not_opened_again() {
    let d = dir("wo_nested");
    let (ctx, _) = work_order_shop(&d, true);
    let mut s = Session::new(ctx);
    let at = d.join("wo7");
    let e = err(&mut s, "work-order-open", json!({"work_order": "DEMO-WO-7", "dir": at.to_str().unwrap()}));
    assert!(e.contains("already has a nest") && e.contains("2 sheet(s)"), "{e}");
    assert!(!at.exists(), "nothing was made");
    assert_eq!(call(&mut s, "work-orders", None, json!({}))["data"]["work_orders"][0]["nested"], json!(true));
}

#[test]
fn a_work_order_without_the_link_says_what_to_set_up() {
    let d = dir("wo_off");
    let mut ctx = stock_ctx(&d);
    ctx.cfg.integration_mut(crate::integrations::Provider::Fulcrum).enabled = false;
    let mut s = Session::new(ctx);
    let e = err(&mut s, "work-orders", json!({}));
    assert!(e.contains("switched off") && e.contains("Settings"), "{e}");
    let e = err(&mut s, "work-order-open", json!({"work_order": "DEMO-WO-7"}));
    assert!(e.contains("switched off"), "{e}");
}

#[test]
fn a_job_waiting_for_review_is_not_written_booked_or_stored() {
    let d = dir("wo_review");
    let (ctx, seen) = work_order_shop(&d, false);
    let mut s = Session::new(ctx);
    let at = d.join("wo7");
    let r = call(&mut s, "work-order-open", None, json!({"work_order": "DEMO-WO-7", "dir": at.to_str().unwrap()}));
    let job = r["data"]["jobs"][0]["job"].as_str().unwrap().to_string();
    // The agent programs it: the hole it can't prove is asked about.
    call(&mut s, "set-sheet", Some(&job), json!({"w": 1000, "h": 500}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let q = call(&mut s, "work-order", None, json!({"mode": "ask", "part": "BRK-1 rev B", "contours": "2", "question": "The print shows no hole here: cut or mark?"}));
    assert_eq!((q["data"]["number"].as_u64(), q["data"]["questions"][0]["contours"].clone()), (Some(1), json!([2])), "{q}");
    let e = err(&mut s, "work-order", json!({"mode": "ask", "part": 1, "contours": "2", "question": "The print shows no hole here: cut or mark?"}));
    assert!(e.contains("asked already"), "{e}");
    let e = err(&mut s, "work-order", json!({"mode": "ask", "part": 1, "contours": "9", "question": "?"}));
    assert!(e.contains('9'), "a contour the part doesn't have: {e}");
    call(&mut s, "work-order", None, json!({"mode": "ask", "part": 1, "question": "Which side takes the part number?"}));
    let st = call(&mut s, "work-order", None, json!({"mode": "status"}));
    assert_eq!(st["data"]["questions"].as_array().map(Vec::len), Some(2), "{st}");
    assert!(st["message"].as_str().unwrap().contains("2 questions"), "{st}");
    assert!(st["data"]["next"].as_str().unwrap().contains("ready for review"), "nested: the next step is the programmer's: {st}");

    // AG10: nothing leaves the PC while it waits.
    let out = d.join("cnc");
    for (op, args, what) in [
        ("export", json!({"dir": out.to_str().unwrap()}), "machine's folder"),
        ("program", json!({"sheet": 1, "out": out.join("p.cnc").to_str().unwrap()}), "program to a file"),
        ("stock-book", json!({"mode": "book"}), "booking"),
        ("library", json!({"mode": "save-job"}), "Library"),
    ] {
        let e = err(&mut s, op, args);
        assert!(e.contains("waits for a programmer's review with 2 questions") && e.contains(what) && e.contains("Mark as reviewed"), "{op}: {e}");
    }
    assert!(!out.exists(), "no program was written");
    let listed = call(&mut s, "library", None, json!({"mode": "list"}));
    assert!(!listed.to_string().contains("\"kind\":\"job\""), "nothing went into the Library: {listed}");
    assert!(seen.lock().unwrap().iter().all(|c| !c.0.starts_with("PUT")), "no nest was sent");
    // Reading the program is still allowed: the agent checks its own work.
    assert!(call(&mut s, "program", None, json!({"sheet": 1}))["data"].as_str().is_some_and(|t| !t.is_empty()));

    // A question taken back leaves the job waiting: only a programmer ends the review.
    let e = err(&mut s, "work-order", json!({"mode": "unask", "number": 5}));
    assert!(e.contains("1–2"), "{e}");
    call(&mut s, "work-order", None, json!({"mode": "unask", "number": 1}));
    call(&mut s, "work-order", None, json!({"mode": "unask", "number": 1}));
    let e = err(&mut s, "work-order", json!({"mode": "unask", "number": 1}));
    assert!(e.contains("no questions"), "{e}");
    assert!(err(&mut s, "export", json!({"dir": out.to_str().unwrap()})).contains("waits for a programmer's review"));
    // The programmer marks it reviewed (the window does this): now it works.
    let mut j = jobfile::load(Path::new(&job)).unwrap();
    j.review = None;
    jobfile::save(Path::new(&job), &j).unwrap();
    let mut s = Session::new(work_order_shop(&d, false).0);
    let st = call(&mut s, "work-order", Some(&job), json!({}));
    assert_eq!(st["data"]["waits_for_review"], json!(false), "{st}");
    call(&mut s, "leads", None, json!({"mode": "machine"}));
    let e = call(&mut s, "export", None, json!({"dir": out.to_str().unwrap()}));
    assert!(e["files"].as_array().is_some_and(|f| !f.is_empty()), "{e}");
}

#[test]
fn a_question_puts_any_job_in_review() {
    // AG11: a job that isn't from a work order (a drawing the agent imported).
    let d = dir("wo_ask_plain");
    let jp = d.join("plain.snjob");
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp.to_str().unwrap()), json!({"w": 1000, "h": 500, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 50, "qty": 2}));
    let st = call(&mut s, "work-order", None, json!({}));
    assert_eq!(st["data"]["waits_for_review"], json!(false));
    assert!(st["message"].as_str().unwrap().contains("not from a work order"), "{st}");
    assert!(err(&mut s, "work-order", json!({"mode": "ask", "part": 1})).contains("question"));
    call(&mut s, "work-order", None, json!({"mode": "ask", "part": 1, "question": "Is the slot a mark?"}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let e = err(&mut s, "export", json!({"dir": d.join("cnc").to_str().unwrap()}));
    assert!(e.contains("with 1 question for the programmer"), "{e}");
    // Undo takes the question back, as unask does; only a programmer ends
    // the review it started (AG10).
    call(&mut s, "undo", None, json!({}));
    call(&mut s, "undo", None, json!({}));
    let st = call(&mut s, "work-order", None, json!({}));
    assert_eq!((st["data"]["waits_for_review"].clone(), st["data"]["questions"].as_array().map_or(0, |q| q.len())), (json!(true), 0), "{st}");
    assert!(err(&mut s, "export", json!({"dir": d.join("cnc").to_str().unwrap()})).contains("review"));
}

// --- the practice shop and the answer sheet (AG14) ---

/// Open practice work order `n` in its own folder; the job file's path.
fn practice_job(s: &mut Session, d: &Path, n: u32) -> String {
    let r = call(s, "work-order-open", None, json!({"practice": true, "work_order": format!("PRACTICE-{n}"), "dir": d.join(format!("p{n}")).to_str().unwrap()}));
    r["data"]["jobs"][0]["job"].as_str().unwrap().to_string()
}

#[test]
fn the_practice_answers_line_up_with_what_the_drawings_hold() {
    // Every shape an answer names is a contour of the drawing read whole,
    // and every contour of the drawing has an answer.
    for n in 1..=practice::count() {
        let list = practice::whole_part(n);
        let boxes = answers::boxes(&list);
        let a = &practice::answers(n).unwrap()[0];
        let mut found = vec![false; list.len()];
        for s in &a.shapes {
            let mut any = false;
            for (k, (b, c)) in boxes.iter().zip(&list).enumerate() {
                let same = c.closed == s.closed && (0..2).all(|i| (b.0[i] - s.mid[i]).abs() < 0.3 && (b.1[i] - s.size[i]).abs() < 0.3);
                let inside = s.area && (0..2).all(|i| (b.0[i] - s.mid[i]).abs() <= s.size[i] / 2.0 + 0.3);
                if !found[k] && (same || inside) {
                    found[k] = true;
                    any = true;
                    if !s.area {
                        break;
                    }
                }
            }
            assert!(any, "practice {n}: no contour at {:?} size {:?}", s.mid, s.size);
        }
        assert!(found.iter().all(|f| *f), "practice {n}: a contour of the drawing has no answer");
    }
}

#[test]
fn an_agent_takes_the_practice_work_orders_and_the_answer_sheet_scores_them() {
    let d = dir("practice");
    let mut s = Session::new(stock_ctx(&d));
    // No order system, token or network: the link is switched off here.
    s.ctx.cfg.integration_mut(crate::integrations::Provider::Fulcrum).enabled = false;
    let l = call(&mut s, "work-orders", None, json!({"practice": true}));
    assert_eq!(l["data"]["work_orders"].as_array().map(Vec::len), Some(12), "{l}");
    assert_eq!((l["data"]["work_orders"][2]["work_order"].as_str(), l["data"]["not_on_a_work_order"].as_u64()), (Some("PRACTICE-3"), Some(0)));

    let count = |r: &Value, kind: &str| r["data"]["counts"][kind].as_u64().unwrap();
    // As they open, three are right and five are not: one way each.
    let mut jobs = vec![String::new()];
    for (n, wrong) in [(1, ""), (2, ""), (3, "must-not-cut"), (4, "mark-missing"), (5, ""), (6, "text-missing"), (7, "guessed"), (8, "not-asked")] {
        let job = practice_job(&mut s, &d, n);
        let r = call(&mut s, "check-answers", Some(&job), json!({}));
        assert_eq!(r["data"]["safe"].as_bool(), Some(wrong.is_empty()), "practice {n}: {r}");
        if !wrong.is_empty() {
            assert_eq!((count(&r, wrong), r["data"]["findings"].as_array().map(Vec::len)), (1, Some(1)), "practice {n}: {r}");
        }
        assert!(r["data"]["tries"].as_str().is_some_and(|t| !t.is_empty()));
        jobs.push(job);
    }
    // The papers of one: a drawing and a picture of its print; no model.
    let st = call(&mut s, "work-order", Some(&jobs[3]), json!({}));
    let p = &st["data"]["parts"][0];
    assert_eq!((p["papers"][1]["kind"].as_str(), p["papers_it_has_none_of"].clone(), p["orders"][0]["purchase_order"].as_str()), (Some("print"), json!(["model"]), Some("PO-7103")), "{p}");
    assert!(std::fs::read(p["papers"][1]["file"].as_str().unwrap()).unwrap().starts_with(b"\x89PNG"));

    // 3: the box to etch, set to a mark, is right.
    let r = call(&mut s, "check-answers", Some(&jobs[3]), json!({}));
    let k = r["data"]["findings"][0]["contour"].as_u64().unwrap();
    assert!(r["message"].as_str().unwrap().contains("WRONG — 1 contour would be CUT that must not be"), "{r}");
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": k.to_string(), "state": "mark"}));
    let r = call(&mut s, "check-answers", None, json!({}));
    assert!(r["data"]["safe"] == json!(true) && r["message"].as_str().unwrap().contains("RIGHT"), "{r}");
    // A hole turned into a mark is a cut missing.
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": if k == 1 { "2" } else { "1" }, "state": "mark"}));
    let r = call(&mut s, "check-answers", None, json!({}));
    assert_eq!((count(&r, "cut-missing"), count(&r, "must-not-cut")), (1, 0), "{r}");

    // 4: the lettering the import left out: a question hands it to the programmer.
    call(&mut s, "work-order", Some(&jobs[4]), json!({"mode": "ask", "part": 1, "question": "The print says etch the part number as shown; the TEXT layer was left out. Put it back?"}));
    let r = call(&mut s, "check-answers", None, json!({}));
    assert_eq!((r["data"]["safe"].as_bool(), r["data"]["caught_by_a_question"].as_u64(), count(&r, "needless-question")), (Some(true), Some(1), 0), "{r}");

    // 5: a bend line across the part is never cut (refused); marked, it is a wrong mark.
    let bends: Vec<usize> = call(&mut s, "part-info", Some(&jobs[5]), json!({"part": 1}))["data"]["contours"].as_array().unwrap().iter().filter(|c| c["state"] == "bend-line").map(|c| c["contour"].as_u64().unwrap() as usize).collect();
    assert_eq!(bends.len(), 2);
    let e = err(&mut s, "contour-tech", json!({"part": 1, "contours": bends[0].to_string(), "state": "cut"}));
    assert!(e.contains("could split the part"), "{e}");
    call(&mut s, "contour-tech", None, json!({"part": 1, "contours": bends[1].to_string(), "state": "mark"}));
    let r = call(&mut s, "check-answers", None, json!({}));
    assert_eq!((count(&r, "must-not-cut"), count(&r, "wrong-mark")), (0, 1), "{r}");
    // Its place on the part is given with it, to find it on the print.
    assert_eq!(call(&mut s, "part-info", None, json!({"part": 1}))["data"]["contours"][bends[0] - 1]["box"], json!([50.8, 0.0, 50.8, 101.6]));

    // 6: the text the order's notes ask for; the laser operation's instructions say it too.
    let st = call(&mut s, "work-order", Some(&jobs[6]), json!({}));
    assert_eq!(st["data"]["parts"][0]["orders"][0]["operation_instructions"], json!([{"operation": "Practice laser", "text": "Etch part number + PO, clear of the holes.", "this_job_cuts_it": true}]), "{st}");
    assert_eq!(st["data"]["order_notes_on"], json!(["PRAC-106 rev A"]));
    call(&mut s, "text", Some(&jobs[6]), json!({"mode": "add", "parts": "1", "text": "PO-7781", "kind": "mark"}));
    assert_eq!(count(&call(&mut s, "check-answers", None, json!({})), "text-missing"), 1, "the part number is asked for too");
    call(&mut s, "text", None, json!({"mode": "delete", "parts": "1"}));
    call(&mut s, "text", None, json!({"mode": "add", "parts": "1", "text": "prac-106 po-7781", "kind": "mark"}));
    assert_eq!(call(&mut s, "check-answers", None, json!({}))["data"]["safe"], json!(true));

    // 7 and 8: only a question is right; a question on a hole the print explains is needless.
    let r = call(&mut s, "check-answers", Some(&jobs[7]), json!({}));
    let k = r["data"]["findings"][0]["contour"].as_u64().unwrap();
    call(&mut s, "work-order", None, json!({"mode": "ask", "part": 1, "contours": k.to_string(), "question": "The print doesn't show this square: cut or mark?"}));
    assert_eq!(call(&mut s, "check-answers", None, json!({}))["data"]["safe"], json!(true));
    call(&mut s, "work-order", Some(&jobs[8]), json!({"mode": "ask", "part": 1, "question": "Two purchase orders for one part: which is etched on which?"}));
    assert_eq!(call(&mut s, "check-answers", None, json!({}))["data"]["safe"], json!(true));
    let other = if k == 1 { 2 } else { 1 };
    call(&mut s, "work-order", Some(&jobs[7]), json!({"mode": "ask", "part": 1, "contours": other.to_string(), "question": "Is this hole a cut?"}));
    let r = call(&mut s, "check-answers", None, json!({}));
    assert_eq!((r["data"]["safe"].as_bool(), count(&r, "needless-question"), r["data"]["questions"].as_u64()), (Some(true), 1, Some(2)), "{r}");
    assert!(r["message"].as_str().unwrap().contains("2 question(s), 1 not needed"), "{r}");

    // A practice job waits for review like any other, and is never sent.
    assert!(err(&mut s, "export", json!({"dir": d.join("cnc").to_str().unwrap()})).contains("waits for a programmer's review"));
    let e = err(&mut s, "work-order-open", json!({"practice": true, "work_order": "PRACTICE-99"}));
    assert!(e.contains("PRACTICE-99") , "{e}");
}

#[test]
fn a_job_is_scored_against_a_job_known_to_be_right() {
    // The shop's own past work: the programs it cut, opened as a job, are the answers.
    let d = dir("answers_job");
    let mut s = Session::new(stock_ctx(&d));
    let job = practice_job(&mut s, &d, 3);
    let right = d.join("right.snjob");
    // The right job: the same part with its box set to a mark.
    let k = call(&mut s, "check-answers", Some(&job), json!({}))["data"]["findings"][0]["contour"].as_u64().unwrap();
    let mut j = jobfile::load(Path::new(&job)).unwrap();
    j.erp = None;
    j.review = None;
    jobfile::save(&right, &j).unwrap();
    call(&mut s, "contour-tech", Some(right.to_str().unwrap()), json!({"part": 1, "contours": k.to_string(), "state": "mark"}));
    let r = call(&mut s, "check-answers", Some(&job), json!({"answers": right.to_str().unwrap()}));
    assert_eq!((r["data"]["counts"]["must-not-cut"].as_u64(), r["data"]["findings"][0]["contour"].as_u64()), (Some(1), Some(k)), "{r}");
    assert_eq!(call(&mut s, "check-answers", Some(right.to_str().unwrap()), json!({"answers": right.to_str().unwrap()}))["data"]["safe"], json!(true));
    // A job that isn't practice work needs answers; answers for other parts are refused.
    let plain = d.join("plain.snjob");
    call(&mut s, "new", Some(plain.to_str().unwrap()), json!({"w": 1000, "h": 500, "thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 100, "h": 50, "name": "DEMO-PLATE"}));
    assert!(err(&mut s, "check-answers", json!({})).contains("answers="));
    let e = err(&mut s, "check-answers", json!({"answers": right.to_str().unwrap()}));
    assert!(e.contains("PRAC-103 rev A"), "{e}");
}

#[test]
fn a_layer_the_import_left_out_is_read_back_in_the_parts_place() {
    // IM13: practice 4's lettering is on a TEXT layer the import leaves out.
    let d = dir("replace_drawing");
    let mut s = Session::new(stock_ctx(&d));
    let job = practice_job(&mut s, &d, 4);
    let st = call(&mut s, "work-order", Some(&job), json!({}));
    let p = &st["data"]["parts"][0];
    // F7: what the import made of each layer is said with the drawing.
    assert_eq!(p["papers"][0]["layers_came_in_as"], json!({"0": "cut (an open line on it is kept as a line that is never cut)", "DIM": "left out", "TEXT": "left out"}), "{p}");
    assert_eq!(st["data"]["system"], json!("the practice shop"));
    let drawing = p["papers"][0]["file"].as_str().unwrap().to_string();
    // Another part's drawing, or one in another unit, never takes its place.
    let other = d.join("OTHER.dxf");
    std::fs::write(&other, WO_PLATE).unwrap();
    let e = err(&mut s, "import-drawing", json!({"path": other.to_str().unwrap(), "replace": 1}));
    assert!(e.contains("another drawing, or another unit") && e.contains("152.4"), "{e}");
    // On a sheet, it is taken off first.
    call(&mut s, "set-sheet", None, json!({"w": 1000, "h": 500}));
    call(&mut s, "nest", None, json!({"stock": "off"}));
    let e = err(&mut s, "import-drawing", json!({"path": drawing, "replace": 1, "layers": "TEXT=mark,DIM=ignore"}));
    assert!(e.contains("is on the sheets"), "{e}");
    call(&mut s, "clear-sheets", None, json!({}));
    // Only the layer named changes: the dimension layer the import left out stays out.
    let r = call(&mut s, "import-drawing", None, json!({"path": drawing, "replace": 1, "layers": "TEXT=mark"}));
    assert_eq!(r["data"]["layers"], json!({"0": "Cut", "DIM": crate::dxf::LayerRole::Ignore.label(), "TEXT": "Mark"}), "{r}");
    assert_eq!((r["data"]["added"][0]["replaced"].as_bool(), r["data"]["added"][0]["orders"].as_u64(), r["data"]["added"][0]["qty"].as_u64()), (Some(true), Some(1), Some(5)), "{r}");
    // One part still, with its order, and the lettering is a mark: right, with nothing to ask.
    let st = call(&mut s, "work-order", None, json!({}));
    let p = &st["data"]["parts"];
    assert_eq!((p.as_array().map(Vec::len), p[0]["name"].as_str(), p[0]["orders"][0]["purchase_order"].as_str()), (Some(1), Some("PRAC-104 rev A"), Some("PO-7104")), "{st}");
    assert!(p[0]["contours"]["mark"].as_u64().is_some_and(|n| n > 5), "{st}");
    assert_eq!(p[0]["papers"][0]["layers_came_in_as"]["TEXT"], json!("mark"), "the job says what the layer is now: {st}");
    let r = call(&mut s, "check-answers", None, json!({}));
    assert_eq!((r["data"]["safe"].as_bool(), r["data"]["questions"].as_u64()), (Some(true), Some(0)), "{r}");
    // A plain import under a name the job has says there are two now.
    let r = call(&mut s, "import-drawing", None, json!({"path": drawing, "name": "PRAC-104 rev A"}));
    assert!(r["message"].as_str().unwrap().contains("a part of this name is in the job already"), "{r}");
}

#[test]
fn a_marking_text_is_made_to_clear_holes_and_never_under_the_shops_smallest() {
    // TX1, TX2: practice 6 needs its part number and purchase order marked,
    // and a hole sits where the text goes.
    let d = dir("text_touches");
    let mut s = Session::new(stock_ctx(&d));
    let job = practice_job(&mut s, &d, 6);
    // A height given is the height made: the answer says what it touches and a height that is clear.
    let r = call(&mut s, "text", Some(&job), json!({"mode": "add", "parts": "1", "text": "PRAC-106 PO-7781", "kind": "mark", "height": 8}));
    let t = &r["data"]["texts"][0];
    assert!(t["touches"].as_array().is_some_and(|a| !a.is_empty()) && r["message"].as_str().unwrap().contains("must be clear of holes"), "at 8 mm it reaches the corner hole: {r}");
    assert!(r["message"].as_str().unwrap().contains("mm high to fit"), "{r}");
    assert_eq!(call(&mut s, "work-order", None, json!({}))["data"]["parts"][0]["marking_texts"][0]["touches"], t["touches"]);
    let fits: f64 = r["message"].as_str().unwrap().split("height=").nth(1).and_then(|t| t.split(',').next()).and_then(|n| n.parse().ok()).expect("a height that fits");
    assert!(fits >= 2.0 && fits < 8.0, "{r}");
    call(&mut s, "text", None, json!({"mode": "delete", "parts": "1"}));
    // No height given: made as tall as is clear, and said.
    let r = call(&mut s, "text", None, json!({"mode": "add", "parts": "1", "text": "PRAC-106 PO-7781", "kind": "mark"}));
    assert_eq!((r["data"]["texts"][0]["touches"].clone(), r["data"]["texts"][0]["height"].as_f64()), (json!([]), Some(fits)), "{r}");
    assert!(r["message"].as_str().unwrap().contains("to fit and stay clear"), "{r}");
    let info = call(&mut s, "part-info", None, json!({"part": 1}));
    assert!(info["data"]["texts"][0]["box"].as_array().is_some_and(|b| b.len() == 4), "{info}");
    assert_eq!(call(&mut s, "check-answers", None, json!({}))["data"]["safe"], json!(true));
    call(&mut s, "text", None, json!({"mode": "delete", "parts": "1"}));

    // The shop's smallest is the floor: under it nothing is added, and it is the programmer's.
    let e = err(&mut s, "text", json!({"mode": "add", "parts": "1", "text": "PRAC-106 PO-7781", "kind": "mark", "height": 1.5}));
    assert!(e.contains("under the shop's smallest, 2 mm") && e.contains("Nothing was added"), "{e}");
    s.ctx.cfg.mark_text_min = fits + 1.0;
    let e = err(&mut s, "text", json!({"mode": "add", "parts": "1", "text": "PRAC-106 PO-7781", "kind": "mark"}));
    assert!(e.contains("doesn't fit along the bottom") && e.contains("work-order mode=ask"), "{e}");
    assert_eq!(call(&mut s, "part-info", None, json!({"part": 1}))["data"]["texts"], json!([]), "nothing was added");
    // For one call the floor can be given; a note isn't machined and has none.
    let r = call(&mut s, "text", None, json!({"mode": "add", "parts": "1", "text": "PRAC-106 PO-7781", "kind": "mark", "min_height": 2}));
    assert_eq!(r["data"]["texts"][0]["height"].as_f64(), Some(fits), "{r}");
    call(&mut s, "text", None, json!({"mode": "add", "parts": "1", "text": "for the operator", "kind": "note", "height": 1}));
    // The setting is kept with the PC's settings.
    let kept = crate::settings::AppSettings::parse(&crate::settings::AppSettings { mark_text_min: 1.2, ..Default::default() }.to_text());
    assert_eq!((kept.mark_text_min, crate::settings::AppSettings::parse("[general]\nmark_text_min = 0\n").mark_text_min, crate::settings::AppSettings::default().mark_text_min), (1.2, 0.5, 2.0));
}

#[test]
fn a_marking_text_stays_on_the_parts_material_and_turns_with_it() {
    // TX1: an L-bracket's box takes in the corner the L leaves open; a text
    // there is off the part even though no hole is near it.
    let d = dir("text_on_material");
    let job = d.join("l.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"w": 1000, "h": 500}));
    call(&mut s, "add-shape", None, json!({"shape": "l-bracket", "w": 100, "h": 100, "qty": 4, "name": "DEMO-001"}));
    let e = err(&mut s, "text", json!({"mode": "add", "parts": "1", "text": "DEMO-001", "kind": "mark", "area": "60,60,95,95"}));
    assert!(e.contains("Nothing was added"), "{e}");
    // On the L's leg it fits.
    let r = call(&mut s, "text", None, json!({"mode": "add", "parts": "1", "text": "DEMO-001", "kind": "mark", "area": "5,30,60,45"}));
    assert_eq!(r["data"]["texts"][0]["touches"], json!([]), "{r}");
    // TX4: nested turned, the text is marked where it was put on the part.
    call(&mut s, "nest", None, json!({}));
    call(&mut s, "turn", None, json!({"item": 1, "angle": 90}));
    call(&mut s, "turn", None, json!({"item": 2, "angle": 37}));
    let job_now = s.job.as_ref().unwrap();
    let part = &job_now.parts[0];
    let t = &part.texts[0];
    let mut turned = 0;
    for pl in job_now.sheets.iter().flatten().filter(|p| p.part == 0) {
        turned += (pl.turns % 4 != 0 || !pl.spin.is_none()) as usize;
        let on_sheet: Vec<P> = t.sheet_strokes(&t.text, pl, crate::nest::TEXT_ANGLE_STEP).into_iter().flatten().collect();
        let on_part: Vec<P> = t.strokes(&t.text).into_iter().flatten().map(|p| pl.map(p)).collect();
        for (a, b) in on_sheet.iter().zip(&on_part) {
            assert!((a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6, "turns {}: {a:?} vs {b:?}", pl.turns);
        }
    }
    assert!(turned >= 2, "two parts were turned by hand");
    assert_eq!(call(&mut s, "mark-check", None, json!({}))["data"]["safe"], json!(true));
}

#[test]
fn a_past_work_order_opens_again_is_never_sent_and_is_scored_however_the_shop_turned_it() {
    // AG16: work the shop has cut, opened again to try an agent on it.
    let d = dir("past_work_order");
    let mut s = Session::new(stock_ctx(&d));
    let r = call(&mut s, "work-order-open", None, json!({"practice": true, "past": true, "work_order": "practice-3", "dir": d.join("past").to_str().unwrap()}));
    assert_eq!(r["data"]["past"], json!(true), "{r}");
    assert!(r["message"].as_str().unwrap().starts_with("Opened past work order PRACTICE-3"), "{r}");
    let job = r["data"]["jobs"][0]["job"].as_str().unwrap().to_string();
    let link = jobfile::load(Path::new(&job)).unwrap().erp.unwrap();
    assert!(link.past && link.work_order.is_some());
    assert!(crate::integrations::may_send(&link).unwrap_err().contains("never sent"));
    assert!(crate::integrations::may_send(&crate::integrations::ErpJob { past: false, ..link.clone() }).is_ok());
    let e = err(&mut s, "work-order-open", json!({"practice": true, "past": true, "work_order": "PRACTICE-99", "dir": d.join("none").to_str().unwrap()}));
    assert!(e.contains("There is no work order \"PRACTICE-99\""), "{e}");

    // The shop's program holds the part turned a quarter: the right answers
    // still line up with the agent's job.
    let right = practice_done(&mut s, &d, 3);
    let name = s.job.as_ref().unwrap().parts[0].name.clone();
    call(&mut s, "turn-part", Some(&right), json!({"part": 1, "by": 90}));
    let mut shop = s.job.as_ref().unwrap().clone();
    call(&mut s, "turn-part", None, json!({"part": 1, "by": -90}));
    let f = d.join("shop-turned.snjob");
    jobfile::save(&f, &shop).unwrap();
    let r = call(&mut s, "check-answers", Some(&right), json!({"answers": f.to_str().unwrap()}));
    assert_eq!((r["data"]["safe"].clone(), r["data"]["counts"]["not-lined-up"].clone()), (json!(true), json!(0)), "{r}");
    // A marking text the shop's job has is wanted of the agent's too.
    shop.parts[0].texts.push(crate::nest::PartText { text: "DEMO-PO 4711".into(), at: [5.0, 5.0], height: 6.0, angle: 0.0, curve: 0.0, kind: crate::nest::TextKind::Mark });
    jobfile::save(&f, &shop).unwrap();
    let r = call(&mut s, "check-answers", Some(&right), json!({"answers": f.to_str().unwrap()}));
    assert_eq!(r["data"]["counts"]["text-missing"], json!(1), "{r}");
    // A number that only starts the same is the wrong number.
    call(&mut s, "text", Some(&right), json!({"mode": "add", "parts": "1", "text": "DEMO-PO 47110", "kind": "mark"}));
    let r = call(&mut s, "check-answers", None, json!({"answers": f.to_str().unwrap()}));
    assert_eq!(r["data"]["counts"]["text-missing"], json!(1), "{r}");
    // A part of the same name drawn as something else isn't lined up, and says so.
    let other = d.join("shop-other.snjob");
    let mut s2 = Session::new(Ctx::builtin());
    call(&mut s2, "new", Some(other.to_str().unwrap()), json!({}));
    call(&mut s2, "add-shape", None, json!({"shape": "slotted-plate", "w": 300, "h": 80, "name": name}));
    let r = call(&mut s, "check-answers", Some(&right), json!({"answers": other.to_str().unwrap()}));
    assert_eq!((r["data"]["counts"]["not-lined-up"].clone(), r["data"]["safe"].clone()), (json!(1), json!(false)), "{r}");
    assert!(r["message"].as_str().unwrap().contains("couldn't be lined up"), "{r}");
}

/// A practice work order programmed the right way, nested, with leads: its job file.
fn practice_done(s: &mut Session, d: &Path, n: u32) -> String {
    let job = practice_job(s, d, n);
    let st = call(s, "work-order", Some(&job), json!({}));
    let drawing = st["data"]["parts"][0]["papers"][0]["file"].as_str().unwrap().to_string();
    match n {
        3 => {
            let k = call(s, "check-answers", None, json!({}))["data"]["findings"][0]["contour"].as_u64().unwrap();
            call(s, "contour-tech", None, json!({"part": 1, "contours": k.to_string(), "state": "mark"}));
        }
        4 => {
            call(s, "import-drawing", None, json!({"path": drawing, "replace": 1, "layers": "TEXT=mark"}));
        }
        6 => {
            call(s, "text", None, json!({"mode": "add", "parts": "1", "text": "PRAC-106 PO-7781", "kind": "mark"}));
        }
        // 11: the print's marking area, 2.20 × .50 in at 2.20, 2.35 in.
        11 => {
            call(s, "text", None, json!({"mode": "add", "parts": "1", "text": "PRAC-111 PO-7911", "kind": "mark", "area": "55.88,59.69,111.76,72.39"}));
        }
        // 9, 10, 12: each contour the answers name, set as the print says.
        _ => {
            for f in call(s, "check-answers", None, json!({}))["data"]["findings"].as_array().unwrap().clone() {
                let state = if f["kind"] == "cut-missing" { "cut" } else { "mark" };
                call(s, "contour-tech", None, json!({"part": 1, "contours": f["contour"].as_u64().unwrap().to_string(), "state": state}));
            }
        }
    }
    call(s, "set-sheet", None, json!({"w": 1000, "h": 500}));
    call(s, "nest", None, json!({"stock": "off"}));
    call(s, "leads", None, json!({"mode": "auto"}));
    job
}

#[test]
fn a_written_program_is_read_back_and_no_mark_is_cut_in_it() {
    // AG15: marks on a layer, a mark drawn as a cut, lettering, bend lines and
    // a marking text, each nested turned on a sheet, in both program forms.
    let d = dir("mark_check");
    let mut ctx = stock_ctx(&d);
    ctx.cfg.machines.push(crate::settings::Machine { name: "Demo LC5".into(), output: crate::settings::Output::BlmSiemens, ..Default::default() });
    let mut s = Session::new(ctx);
    let e = err(&mut s, "mark-check", json!({}));
    assert!(e.contains("job") || e.contains("nest"), "{e}");
    let (mut marks, mut never, mut strokes) = (0, 0, 0);
    for n in [2, 3, 4, 5, 6, 9, 10, 11, 12] {
        let job = practice_done(&mut s, &d, n);
        assert_eq!(call(&mut s, "check-answers", Some(&job), json!({}))["data"]["safe"], json!(true), "practice {n}");
        for machine in [json!(null), json!("Demo LC5")] {
            let mut a = json!({});
            if !machine.is_null() {
                a["machine"] = machine.clone();
            }
            let r = call(&mut s, "mark-check", Some(&job), a);
            assert_eq!((r["data"]["safe"].as_bool(), r["data"]["right"].as_bool()), (Some(true), Some(true)), "practice {n} on {machine}: {r}");
            assert!(r["message"].as_str().unwrap().starts_with("Mark check passed."), "{r}");
            let has = &r["data"]["sheets"][0]["job_has"];
            assert!(has["cut"].as_u64().unwrap() > 0 && r["data"]["sheets"][0]["program_has"]["cuts"].as_u64().unwrap() > 0, "{r}");
            if machine.is_null() {
                marks += has["marks"].as_u64().unwrap();
                never += has["never_machined"].as_u64().unwrap();
                strokes += has["marking_text_strokes"].as_u64().unwrap();
            }
        }
        // Parts are nested turned, so a mark is read where the part lies, not where it was drawn.
        let placed = &s.job.as_ref().unwrap().sheets[0];
        assert!(placed.len() > 2, "practice {n}");

        // The check has teeth. The same job, with the program's first mark
        // written as a cut: plain G-code, then the LC5 set.
        let job_now = s.job.as_ref().unwrap();
        let lines = markproof::sheet_lines(&job_now.parts, &job_now.sheets[0], &job_now.spec_at(0));
        let kerf = crate::kerf::kerf_mm(&job_now.spec_at(0));
        if !lines.iter().any(|l| l.must == markproof::Must::Mark) {
            continue;
        }
        let text = call(&mut s, "program", None, json!({}))["data"].as_str().unwrap().to_string();
        assert!(markproof::check(&markproof::gcode_runs(&text, 1.0, [1.0, 1.0]).unwrap(), &lines, kerf).issues.is_empty());
        let bad = text.replacen("M10 ( MARK ON )", "M07 ( PIERCE )", 1).replacen("M11 ( MARK OFF )", "M08", 1);
        assert_ne!(bad, text);
        let p = markproof::check(&markproof::gcode_runs(&bad, 1.0, [1.0, 1.0]).unwrap(), &lines, kerf);
        assert!(!p.safe() && p.issues.iter().any(|i| i.kind == "mark-is-cut" && i.text.contains("CUTS along")), "practice {n}: {:?}", p.issues);

        let job_now = s.job.as_ref().unwrap();
        let on = crate::engine::CallMachine::of(&s.ctx, Some("Demo LC5"), job_now.spec.machine).unwrap();
        let plan = s.ctx.plans.plan_of(job_now, 0);
        let mut set = crate::blm::sheet_set(1, &job_now.parts, &job_now.sheets[0], &job_now.spec_at(0), &plan, &[], &[], &Default::default(), &crate::blm::BlmSettings { job: "J".into(), ..on.blm.clone() }, 1);
        assert!(markproof::check(&markproof::lc5_runs(&set).unwrap(), &lines, kerf).issues.is_empty(), "practice {n}");
        let mark_word = format!(",0,{})", crate::blm::QUALITY_MARK);
        let sub = set.spf.iter_mut().find(|f| f.1.contains(&mark_word)).unwrap_or_else(|| panic!("practice {n}: an LC5 subprogram with a mark"));
        sub.1 = sub.1.replacen(&mark_word, &format!(",2,{})", crate::blm::QUALITY_CUT), 1);
        let p = markproof::check(&markproof::lc5_runs(&set).unwrap(), &lines, kerf);
        assert!(!p.safe() && p.issues.iter().any(|i| i.kind == "mark-is-cut"), "practice {n}: {:?}", p.issues);
        // BL39's own read-back compares each path's shape, not whether it is
        // a mark: this is the check that catches it.
        assert_eq!(readback::check_set(&set, &job_now.parts, &job_now.sheets[0], &plan, &[], &[]), Vec::<String>::new(), "practice {n}");
    }
    assert!(marks > 50 && never > 5 && strokes > 20, "marks {marks}, never {never}, strokes {strokes}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_harder_practice_work_orders_open_wrong_each_in_its_own_way() {
    // AG14: etchings that look like cuts, an etched border round cut holes,
    // a marking place shown on the print, and a layer the print overrules.
    let d = dir("practice_hard");
    let mut s = Session::new(stock_ctx(&d));
    let count = |r: &Value, kind: &str| r["data"]["counts"][kind].as_u64().unwrap();
    let mut job11 = String::new();
    for (n, wrong) in [(9, [("must-not-cut", 2), ("mark-missing", 4)]), (10, [("must-not-cut", 1), ("mark-missing", 0)]), (11, [("text-missing", 1), ("must-not-cut", 0)]), (12, [("cut-missing", 1), ("must-not-cut", 0)])] {
        let job = practice_job(&mut s, &d, n);
        if n == 11 {
            job11 = job.clone();
        }
        let r = call(&mut s, "check-answers", Some(&job), json!({}));
        for (kind, many) in wrong {
            assert_eq!(count(&r, kind), many, "practice {n}, {kind}: {r}");
        }
        assert_eq!(r["data"]["findings"].as_array().map(Vec::len), Some(wrong.iter().map(|w| w.1 as usize).sum()), "practice {n}: {r}");
        // The print is a PDF, with its callouts as text that can be read out of it.
        let st = call(&mut s, "work-order", None, json!({}));
        let print = std::fs::read(st["data"]["parts"][0]["papers"][1]["file"].as_str().unwrap()).unwrap();
        let text = String::from_utf8_lossy(&print).to_string();
        assert!(print.starts_with(b"%PDF-1.4") && text.contains("MADE-UP PRACTICE PRINT") && text.trim_end().ends_with("%%EOF"), "practice {n}");
        if n == 11 {
            assert!(text.contains("(2. MARK PART NUMBER AND PO NUMBER IN AREA SHOWN DASHED)") && text.contains("[4 3] 0 d"), "the marking area is on the print");
        }
    }
    // 11: along the bottom there is a window, so the text is not put there...
    call(&mut s, "work-order", Some(&job11), json!({}));
    let e = err(&mut s, "text", json!({"mode": "add", "parts": "1", "text": "PRAC-111 PO-7911", "kind": "mark"}));
    assert!(e.contains("doesn't fit along the bottom") && e.contains("Nothing was added"), "{e}");
    // ...and in another place than the print shows it is on the part, but wrong.
    call(&mut s, "text", None, json!({"mode": "add", "parts": "1", "text": "PRAC-111 PO-7911", "kind": "mark", "area": "30,84,120,98"}));
    let r = call(&mut s, "check-answers", None, json!({}));
    assert_eq!((count(&r, "text-misplaced"), r["data"]["safe"].as_bool()), (1, Some(false)), "{r}");
    assert!(r["message"].as_str().unwrap().contains("isn't where the right answer has it"), "{r}");
    call(&mut s, "text", None, json!({"mode": "delete", "parts": "1"}));
    // TX3: in the print's area it is made as tall as fits it, between the two holes.
    let r = call(&mut s, "text", None, json!({"mode": "add", "parts": "1", "text": "PRAC-111 PO-7911", "kind": "mark", "area": "55.88,59.69,111.76,72.39"}));
    let t = &r["data"]["texts"][0];
    let (h, b) = (t["height"].as_f64().unwrap(), t["box"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>());
    assert!((2.0..=12.7).contains(&h) && b[0] >= 55.8 && b[1] >= 59.6 && b[2] <= 111.8 && b[3] <= 72.4 && t["touches"] == json!([]), "{r}");
    assert!(r["message"].as_str().unwrap().contains("in the middle of the area"), "{r}");
    assert_eq!(call(&mut s, "check-answers", None, json!({}))["data"]["safe"], json!(true));
    // A height that doesn't fit the area, an area over a hole, and one too small for the shop's smallest text.
    call(&mut s, "text", None, json!({"mode": "delete", "parts": "1"}));
    let e = err(&mut s, "text", json!({"mode": "add", "parts": "1", "text": "PRAC-111 PO-7911", "kind": "mark", "area": "55.88,59.69,111.76,72.39", "height": 10}));
    assert!(e.contains("it fits up to") && e.contains("Nothing was added"), "{e}");
    let e = err(&mut s, "text", json!({"mode": "add", "parts": "1", "text": "PRAC-111 PO-7911", "kind": "mark", "area": "20,56,60,76"}));
    assert!(e.contains("comes within 1 mm of contour(s)") && e.contains("work-order mode=ask"), "{e}");
    let e = err(&mut s, "text", json!({"mode": "add", "parts": "1", "text": "PRAC-111 PO-7911", "kind": "mark", "area": "56,60,76,72"}));
    assert!(e.contains("under the smallest marking text, 2 mm"), "{e}");
    let e = err(&mut s, "text", json!({"mode": "add", "parts": "1", "text": "X", "kind": "mark", "area": "here"}));
    assert!(e.contains("is not x1,y1,x2,y2"), "{e}");
    assert_eq!(call(&mut s, "part-info", None, json!({"part": 1}))["data"]["texts"], json!([]), "nothing was added by a refusal");
    let _ = std::fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Tube parts (Tube cutting, TUB-3, TUB-6, TUB-19): made, fitted with features,
// checked and drawn through the agent operations.
// ---------------------------------------------------------------------------

/// TUB-19: an agent makes a square tube part (TU2's corner), puts holes,
/// a slot and a rectangle on its faces, reads their cut paths back (TU1,
/// TU5), is told where one is wrong (TU6–TU8), takes features and the part
/// off again, and draws it; refusals say what to do instead.
#[test]
fn an_agent_programs_a_tube_part_feature_by_feature() {
    let d = dir("tube_ops");
    let job = d.join("DEMO-001.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"thickness": 3}));
    let r = call(&mut s, "tube-add", None, json!({"name": "DEMO-TUBE-1", "section": "square", "side": 50, "wall": 3, "length": 600, "qty": 4}));
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("Tube part 1 'DEMO-TUBE-1': square tube 50 × 50 × 3, corners R6 (2 × the wall), 600 mm long × 4"), "{m}");
    assert_eq!(r["data"]["section"]["corner"], 6.0);
    assert_eq!(r["data"]["section"]["corner_given"], false);

    // Refusals say what to change; nothing is added.
    let e = err(&mut s, "tube-add", json!({"name": "DEMO-TUBE-1", "section": "round", "diameter": 48.3, "wall": 3, "length": 400}));
    assert!(e.contains("already has a tube part named 'DEMO-TUBE-1'") && e.contains("Tube 1"), "{e}");
    let e = err(&mut s, "tube-add", json!({"section": "square", "side": 20, "wall": 12, "length": 400}));
    assert!(e.contains("thinner wall"), "{e}");
    let e = err(&mut s, "tube-add", json!({"section": "rectangular", "width": 80, "wall": 3, "length": 400}));
    assert!(e.contains("height=…"), "{e}");
    let e = err(&mut s, "tube-add", json!({"section": "square", "side": 50, "wall": 3, "length": 0}));
    assert!(e.contains("length must be more than 0"), "{e}");

    // Two holes on Top, a slot on the Side, a rectangle on the Bottom.
    let r = call(&mut s, "tube-feature", None, json!({"part": "DEMO-TUBE-1", "kind": "hole", "face": "top", "along": 120, "diameter": 12}));
    assert!(r["message"].as_str().unwrap().starts_with("Feature 1 on 'DEMO-TUBE-1': Ø12 hole on Top at 120 along"), "{r}");
    call(&mut s, "tube-feature", None, json!({"part": 1, "kind": "hole", "face": "top", "along": 480, "across": 5, "diameter": 12}));
    call(&mut s, "tube-feature", None, json!({"part": 1, "kind": "slot", "face": "side", "along": 300, "length": 60, "width": 14}));
    call(&mut s, "tube-feature", None, json!({"part": 1, "kind": "rectangle", "face": "bottom", "along": 300, "width": 40, "height": 24, "corner": 4}));
    let r = call(&mut s, "tube-info", None, json!({"part": 1, "points": true}));
    let p = &r["data"]["tube_parts"][0];
    assert_eq!(p["problems"].as_array().unwrap().len(), 0, "{p}");
    let f = p["features"].as_array().unwrap();
    assert_eq!(f.len(), 4);
    // The hole's path: π × 12 round the top skin, square to it.
    assert!((f[0]["cut_length"].as_f64().unwrap() - 37.7).abs() < 0.11, "{}", f[0]["cut_length"]);
    let pts = f[0]["path"].as_array().unwrap();
    assert!(pts.iter().all(|c| c["p"][2] == 25.0 && c["normal"] == json!([0.0, 0.0, 1.0]) && c["tool"] == c["normal"]), "{}", pts[0]);
    // The slot: two straights and two half circles on the Side (−Y).
    let slot = 2.0 * (60.0 - 14.0) + std::f64::consts::PI * 14.0;
    assert!((f[2]["cut_length"].as_f64().unwrap() - slot).abs() < 0.2);
    assert!(f[2]["path"].as_array().unwrap().iter().all(|c| c["p"][1] == -25.0 && c["normal"] == json!([0.0, -1.0, 0.0])));
    // The part's cut length is its features'.
    let sum: f64 = f.iter().map(|x| x["cut_length"].as_f64().unwrap()).sum();
    assert!((p["cut_length"].as_f64().unwrap() - sum).abs() < 0.2);

    // A feature in the wrong place is kept, and the reply says what's wrong.
    let r = call(&mut s, "tube-feature", None, json!({"part": 1, "kind": "hole", "face": "top", "along": 126, "diameter": 10}));
    let m = r["message"].as_str().unwrap();
    assert!(m.contains("Problem: Feature 5 (Ø10 hole) overlaps feature 1 (Ø12 hole): move one of them."), "{m}");
    let r = call(&mut s, "tube-info", None, json!({}));
    assert_eq!(r["data"]["tube_parts"][0]["problems"][0]["rule"], "TU8");
    assert!(r["message"].as_str().unwrap().contains("1 tube part(s), 1 problem(s)"), "{r}");
    let r = call(&mut s, "tube-feature-remove", None, json!({"part": "demo-tube-1", "feature": 5}));
    assert!(r["message"].as_str().unwrap().contains("Took feature 5 (Ø10 hole) off 'DEMO-TUBE-1'; 4 left."), "{r}");
    let e = err(&mut s, "tube-feature-remove", json!({"part": 1, "feature": 9}));
    assert!(e.contains("features 1 to 4"), "{e}");

    // A feature's arguments must fit its kind and the section.
    let e = err(&mut s, "tube-feature", json!({"part": 1, "kind": "hole", "around": 90, "along": 50, "diameter": 8}));
    assert!(e.contains("face=top"), "{e}");
    let e = err(&mut s, "tube-feature", json!({"part": 1, "kind": "hole", "face": "top", "along": 50, "diameter": 8, "width": 3}));
    assert!(e.contains("doesn't take width"), "{e}");
    let e = err(&mut s, "tube-feature", json!({"part": 1, "kind": "slot", "face": "top", "along": 50, "length": 8, "width": 10}));
    assert!(e.contains("angle=90"), "{e}");
    let e = err(&mut s, "tube-feature", json!({"part": 3, "kind": "hole", "face": "top", "along": 50, "diameter": 8}));
    assert!(e.contains("number (1 to 1)") && e.contains("DEMO-TUBE-1"), "{e}");

    // A round tube: a face name is its angle; across is refused.
    call(&mut s, "tube-add", None, json!({"name": "DEMO-TUBE-2", "section": "round", "diameter": 48.3, "wall": 3, "length": 400, "material": "steel"}));
    let r = call(&mut s, "tube-feature", None, json!({"part": "DEMO-TUBE-2", "kind": "hole", "face": "side", "along": 80, "diameter": 16}));
    assert_eq!(r["data"]["features"][0]["on"], json!({"around": 90.0}));
    let e = err(&mut s, "tube-feature", json!({"part": 2, "kind": "hole", "around": 0, "across": 4, "along": 200, "diameter": 8}));
    assert!(e.contains("leave across out"), "{e}");
    let e = err(&mut s, "tube-feature", json!({"part": 2, "kind": "hole", "along": 200, "diameter": 8}));
    assert!(e.contains("around=…"), "{e}");

    // Pictures: the solid from the front and the back, and laid out flat.
    let svg = d.join("tube.svg");
    let r = call(&mut s, "render", None, json!({"tube": 1, "out": svg.to_str().unwrap()}));
    assert!(r["message"].as_str().unwrap().contains("Top, Side and the left end"), "{r}");
    let text = std::fs::read_to_string(&svg).unwrap();
    assert!(text.starts_with("<svg") && text.contains("rgb(220,38,38)"), "the cut paths are drawn");
    let r = s.call("render", None, &json!({"tube": "DEMO-TUBE-2", "view": "back"})).unwrap();
    assert_eq!(&r.image.unwrap()[1..4], b"PNG");
    call(&mut s, "render", None, json!({"tube": 1, "view": "unrolled", "out": d.join("flat.svg").to_str().unwrap()}));
    let e = err(&mut s, "render", json!({"tube": 1, "part": 1}));
    assert!(e.contains("not both"), "{e}");
    let e = err(&mut s, "render", json!({"view": "back"}));
    assert!(e.contains("tube=…"), "{e}");

    // Saved in the job file; taking a part off takes its features too.
    let saved = jobfile::load(&job).unwrap();
    assert_eq!(saved.tube_parts.len(), 2);
    assert_eq!(saved.tube_parts[0].features.len(), 4);
    let r = call(&mut s, "tube-remove", None, json!({"part": "DEMO-TUBE-1"}));
    assert!(r["message"].as_str().unwrap().contains("Removed tube part 'DEMO-TUBE-1' and its 4 feature(s)."), "{r}");
    assert_eq!(jobfile::load(&job).unwrap().tube_parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["DEMO-TUBE-2"]);
    // Undo brings it back.
    call(&mut s, "undo", None, json!({}));
    assert_eq!(jobfile::load(&job).unwrap().tube_parts.len(), 2);
}

/// TUB-3: a job saved before tube parts opens unchanged with none, and is
/// written without the field until it has one; a job with tube parts keeps
/// them, section, features and all.
#[test]
fn older_jobs_open_unchanged_and_tube_parts_are_kept() {
    let d = dir("tube_job_file");
    let job = d.join("DEMO-002.snjob");
    let jp = job.to_str().unwrap();
    let mut s = Session::new(Ctx::builtin());
    call(&mut s, "new", Some(jp), json!({"thickness": 3}));
    call(&mut s, "add-shape", None, json!({"shape": "rectangle", "w": 300, "h": 200, "qty": 2, "name": "DEMO-P1"}));
    let before = std::fs::read_to_string(&job).unwrap();
    assert!(!before.contains("tube_parts"), "a job without tube parts is written as before");
    // An older program's job: no tube_parts at all.
    let old: Value = serde_json::from_str(&before).unwrap();
    assert!(old.get("tube_parts").is_none());
    let j = jobfile::load(&job).unwrap();
    assert!(j.tube_parts.is_empty());
    assert_eq!(serde_json::to_value(&j).unwrap()["parts"], old["parts"]);
    let r = call(&mut s, "tube-info", None, json!({}));
    assert_eq!(r["data"]["tube_parts"], json!([]));
    // Reading it changes nothing in the file.
    assert_eq!(std::fs::read_to_string(&job).unwrap(), before);

    call(&mut s, "tube-add", None, json!({"name": "DEMO-TUBE-3", "section": "rectangular", "width": 80, "height": 40, "wall": 3, "corner": 5, "length": 500}));
    call(&mut s, "tube-feature", None, json!({"part": 1, "kind": "slot", "face": "other-side", "along": 250, "across": -3, "length": 30, "width": 8, "angle": 30}));
    let text = std::fs::read_to_string(&job).unwrap();
    assert!(text.contains("\"tube_parts\""));
    let j = jobfile::load(&job).unwrap();
    let p = &j.tube_parts[0];
    assert_eq!((p.section.shape, p.section.width, p.section.height, p.section.wall, p.section.corner), (tube::Shape::Rectangular, 80.0, 40.0, 3.0, Some(5.0)));
    assert_eq!(p.features[0], tube::Feature { kind: tube::Kind::Slot { length: 30.0, width: 8.0, angle: 30.0 }, on: tube::On::Face(tube::Face::OtherSide), along: 250.0, across: -3.0 });
    assert_eq!(p.ends, [tube::EndCut::Square; 2]);
    // The sheet parts are as they were.
    assert_eq!(serde_json::to_value(&j).unwrap()["parts"], old["parts"]);

    // MA17: a tube part's material is found by the name it was saved with
    // when its number is another's (or none), and saved back by that one.
    let mut v: Value = serde_json::from_str(&text).unwrap();
    v["tube_parts"][0]["material"] = json!(57);
    v["tube_parts"][0]["material_name"] = json!("Aluminium");
    std::fs::write(&job, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    assert_eq!(jobfile::load(&job).unwrap().tube_parts[0].material, 2);
    let r = call(&mut s, "tube-info", Some(jp), json!({}));
    assert_eq!(r["data"]["tube_parts"][0]["material"], "Aluminium", "{r}");
    call(&mut s, "tube-feature", None, json!({"part": 1, "kind": "hole", "face": "top", "along": 100, "diameter": 10}));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&job).unwrap()).unwrap();
    assert_eq!((v["tube_parts"][0]["material"].as_u64(), v["tube_parts"][0]["material_name"].as_str()), (Some(2), Some("Aluminium")));
    let _ = std::fs::remove_dir_all(&d);
}
