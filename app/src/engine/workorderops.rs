//! The agents' work-order operations: `work-orders` lists the planner's work
//! orders waiting for a nest, `work-order-open` opens one step as job files
//! with its papers (F38, F39), and `work-order` shows the open job's work
//! order and keeps the agent's questions for the programmer (AG9–AG12).
//! The window's Work orders list opens work the same way
//! (`workorder::make_jobs`).

use super::ops::{Args, Outcome};
use super::workorder;
use super::*;
use crate::integrations::{self as erp, Connector, GroupFilter, Integration, PaperKind, Provider};
use crate::jobfile::{Question, Review};
use serde_json::{json, Value};

/// What an agent may not do with a job that waits for review (AG10).
pub const AFTER_REVIEW: &str = "A programmer opens the job in the window, checks it and presses Mark as reviewed (the bar above the job); then this works";

/// AG10: the refusal for `what` on a job waiting for a programmer's review.
pub fn review_refusal(job: &JobFile, what: &str) -> Option<String> {
    let r = job.review.as_ref()?;
    let q = match r.questions.len() {
        0 => String::new(),
        1 => " with 1 question for the programmer".into(),
        n => format!(" with {n} questions for the programmer"),
    };
    Some(format!("Job '{}' waits for a programmer's review{q} (work-order mode=status shows it): {what} is for after the review. {AFTER_REVIEW}. Nothing was written, booked or sent.", job.name))
}

/// The shop's order system, signed in. The token is the one remembered on
/// this PC or the system's environment variable (F37): nothing typed into
/// the window reaches an agent.
fn connect(ctx: &Ctx, a: &Args) -> Result<(Integration, Box<dyn Connector>), String> {
    // AG14: the practice shop is in the program; it needs no link or token.
    if a.bool("practice")?.unwrap_or(false) {
        return Ok((Integration::new(Provider::Fulcrum), Box::new(super::practice::Practice)));
    }
    let integ = ctx.cfg.integrations.iter().find(|i| i.enabled).cloned().unwrap_or_else(|| ctx.cfg.integration(Provider::Fulcrum));
    if !integ.enabled {
        return Err("The link to the shop's order system is switched off on this PC (Settings → ERP / MES). Nothing was read.".into());
    }
    erp::check_url(&integ.url())?;
    let tok = erp::token(&integ, &ctx.erp_token)?;
    let c = erp::connector(&integ, tok);
    Ok((integ, c))
}

fn flat_work(search: &str) -> GroupFilter {
    GroupFilter { need_nesting: false, flat_only: true, search: search.trim().to_string() }
}

/// `work-orders`: the planner's work-order steps on this shop's operations.
pub fn list(ctx: &Ctx, a: &Args) -> Result<Outcome, String> {
    let machine = a.str("machine").unwrap_or_default();
    if !machine.trim().is_empty() && !ctx.cfg.machines.iter().any(|m| m.name.eq_ignore_ascii_case(machine.trim())) {
        return Err(format!("There is no machine \"{}\" in Settings → Machines. There are: {}.", machine.trim(), ctx.cfg.machines.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join(", ")));
    }
    let finished = a.bool("finished")?.unwrap_or(false);
    let (integ, c) = connect(ctx, a)?;
    let search = a.str("search").unwrap_or_default();
    let (groups, found) = workorder::search(&*c, &flat_work(&search))?;
    let mut rows = workorder::rows(&groups, &integ, machine.trim(), finished);
    // F48: a work order's number typed is that one, not all beside it.
    if let Some(n) = erp::order_number(&search).filter(|n| rows.iter().any(|r| r.work_order.number == Some(*n))) {
        rows.retain(|r| r.work_order.number == Some(n));
    }
    let waiting = rows.iter().filter(|r| !r.nested && !r.finished).count();
    // Work no planner has put on a work order yet (F18): the planner's to do.
    let on_machine = |op: &str| machine.trim().is_empty() || integ.station_machine(op).is_some_and(|m| m.eq_ignore_ascii_case(machine.trim()));
    let open = groups.iter().filter(|g| integ.ours(&g.operation.id) && on_machine(&g.operation.id));
    let loose: usize = open.clone().map(|g| g.open.len()).sum();
    // F43: jobs the system leaves out; not being able to look is said, not refused.
    let (gone, unchecked) = match c.unlisted() {
        Ok(v) => (v, None),
        Err(e) => (vec![], Some(e)),
    };
    let gone: Vec<&erp::Unlisted> = gone.iter().filter(|u| integ.ours(&u.operation.id) && on_machine(&u.operation.id) && found.matches_missing(u, &search)).collect();
    let practice = a.bool("practice")?.unwrap_or(false);
    let system = if practice { "the practice shop" } else { integ.provider.name() };
    let data = json!({
        "system": system,
        "matching_jobs": found.jobs.iter().map(|j| json!({"id": j.id, "number": j.number, "name": j.name, "status": j.status})).collect::<Vec<_>>(),
        "search_warning": found.warning,
        "waiting_jobs": open.filter(|_| !search.trim().is_empty()).flat_map(|g| g.open.iter().map(move |o| json!({
            "job": o.job.name, "id": o.job.id, "operation": g.operation.name, "material": g.material.name, "item": o.item.name, "qty": o.qty,
        }))).collect::<Vec<_>>(),
        "work_orders": rows.iter().map(|r| json!({
            "work_order": r.work_order.label(), "name": r.work_order.name, "id": r.work_order.id, "step": r.step, "operation": r.operation.name,
            "machine": integ.station_machine(&r.operation.id),
            "materials": r.materials.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
            "status": r.status, "step_status": r.step_status, "nested": r.nested, "sheets_in_its_nest": r.sheets, "parts_in_its_nest": r.parts, "finished": r.finished,
        })).collect::<Vec<_>>(),
        "not_on_a_work_order": loose,
        "missing": gone.iter().map(|u| json!({"job": u.job.name, "item": u.item, "qty": u.qty, "operation": u.operation.name, "why": u.why()})).collect::<Vec<_>>(),
        "missing_not_checked": unchecked,
    });
    let mut more = if loose > 0 { format!(" {loose} order line(s) wait for the planner to put them on a work order.") } else { String::new() };
    if let Some(warning) = &found.warning {
        more.push_str(&format!(" {warning}"));
    }
    if !gone.is_empty() {
        more.push_str(&format!(" {} job step(s) are missing from this list (missing): no material is tied to their cutting step in {system}. Someone sets it there, on the item's routing and on the job; then list again.", gone.len()));
    }
    if let Some(e) = &unchecked {
        more.push_str(&format!(" Jobs missing from the list couldn't be checked: {e}"));
    }
    let msg = match rows.len() {
        0 => format!("No work order waits on this shop's operations in {system}.{more}"),
        n if practice => format!("{n} made-up practice work orders, each one part. Open one with work-order-open work_order=<its name> practice=true and program it from its print and notes; when you have finished, the person trying you out scores it."),
        n => format!("{n} work-order step(s) on this shop's operations in {system}, {waiting} waiting for a nest.{more} Open one with work-order-open work_order=<its number>."),
    };
    Ok(Outcome::read(msg, data))
}

/// A file for each job, by its name, no two alike.
fn job_files(dir: &Path, names: &[String]) -> Vec<PathBuf> {
    let mut used: Vec<String> = vec![];
    names
        .iter()
        .map(|n| {
            let base = safe_name(n);
            let (mut stem, mut k) = (base.clone(), 1);
            while used.iter().any(|u| u.eq_ignore_ascii_case(&stem)) {
                k += 1;
                stem = format!("{base}_{k}");
            }
            used.push(stem.clone());
            dir.join(format!("{stem}.{}", jobfile::EXT))
        })
        .collect()
}

/// How many of a part's contours are in each state (CS1).
fn contour_counts(part: &Part) -> Value {
    let mut n: BTreeMap<&'static str, usize> = BTreeMap::new();
    for c in contours::list(part) {
        *n.entry(c.state.key()).or_insert(0) += 1;
    }
    json!(n)
}

/// One part of a job from the order system, as an agent needs it to decide
/// its technology: how many, for which orders (with each order's purchase
/// order and notes, F38), and its papers (F39) by their place on disk.
fn part_json(job: &JobFile, i: usize) -> Value {
    let p = &job.parts[i];
    let dir = PathBuf::from(job.erp.as_ref().map_or("", |l| l.papers_dir.as_str()));
    let papers: Vec<&erp::Paper> = job.erp.as_ref().map_or(vec![], |l| l.papers.iter().filter(|x| x.part == p.name).collect());
    let has = |k: PaperKind| papers.iter().any(|x| x.kind == k && !x.file.is_empty());
    let mut missing: Vec<&str> = vec![];
    if !has(PaperKind::Print) {
        missing.push("print");
    }
    if !has(PaperKind::Model) {
        missing.push("model");
    }
    let mut v = json!({
        "part": i + 1, "name": p.name, "qty": p.qty, "placed": nest::placed_on(&job.sheets, &job.formats, i),
        "size": [(p.w * 1000.0).round() / 1000.0, (p.h * 1000.0).round() / 1000.0],
        "contours": contour_counts(p),
        "orders": p.erp.iter().map(|d| {
            let mut o = json!({"job": d.job_name, "customer": d.customer, "due": d.due, "qty": d.qty});
            // The order's own words; F38: and the sales order's own line for
            // the part (its line notes and the customer's part number).
            for (k, t) in [("purchase_order", &d.order.po), ("sales_order", &d.order.sales_order), ("job_notes", &d.order.job_notes), ("routing_notes", &d.order.routing_notes), ("sales_order_line_notes", &d.order.line_notes), ("customer_part_number", &d.order.customer_part)] {
                if !t.is_empty() {
                    o[k] = json!(t);
                }
            }
            if !d.order.line_fields.is_empty() {
                o["sales_order_line_fields"] = json!(d.order.line_fields);
            }
            // F38: what each operation of the line is told to do.
            if !d.order.instructions.is_empty() {
                o["operation_instructions"] = json!(d.order.instructions.iter().map(|n| {
                    let mut v = json!({"operation": n.operation, "text": n.text});
                    if n.this_step {
                        v["this_job_cuts_it"] = json!(true);
                    }
                    v
                }).collect::<Vec<_>>());
            }
            o
        }).collect::<Vec<_>>(),
        "papers": papers.iter().map(|x| {
            let mut o = json!({"kind": x.kind.key(), "name": x.name});
            if !x.file.is_empty() {
                o["file"] = json!(dir.join(&x.file).display().to_string());
            }
            if !x.note.is_empty() {
                o["not_fetched"] = json!(x.note);
            }
            // F7: what the import made of each layer of the drawing.
            if !x.layers.is_empty() {
                o["layers_came_in_as"] = json!(x.layers);
            }
            o
        }).collect::<Vec<_>>(),
    });
    if let Some(link) = job.repeats.get(&p.name) { v["library_setup"] = json!(link); }
    if job.erp.is_some() && !missing.is_empty() {
        v["papers_it_has_none_of"] = json!(missing);
    }
    // The marking texts on it, with what each comes too near to (TX1).
    let texts: Vec<Value> = p.texts.iter().filter(|t| t.kind.machined()).map(|t| json!({"text": t.text, "height": (t.height * 10.0).round() / 10.0, "touches": text_touches(p, t, 1.0).into_iter().map(|k| k + 1).collect::<Vec<_>>()})).collect();
    if !texts.is_empty() {
        v["marking_texts"] = json!(texts);
    }
    v
}

/// What the agent does next on a job that waits for review (AG12).
const NEXT_PROGRAM: &str = "For each part: look at its print and read its orders' notes (papers; orders: purchase_order, sales_order_line_notes, sales_order_line_fields, job_notes, routing_notes, operation_instructions). List its contours with part-info (each has its box on the part, to find it on the print) and set every contour with contour-tech (cut, mark, no-cut, bend-line). A closed shape inside the part is cut unless you set it otherwise, so prove each one from the print or the model, and prove each mark too: the layer a shape was drawn on proves nothing, the print decides (a hole the print calls thru on an etch layer is a cut); when you can't, leave it as it is and record it with work-order mode=ask. Its drawing's layers came in as layers_came_in_as says: when a layer the part needs was left out (lettering to etch on a text layer), read the drawing again in the part's place with import-drawing replace=<part> layers=\"LAYER=mark\" — the part keeps its quantity and orders, and every layer you don't name stays as it came in. When the print, an order's notes or an operation's instructions ask for a marking (part number, purchase order), add it with text kind=mark and no height: it is made as tall as is clear of the part's holes and bend lines, never under the shop's smallest marking text, and the answer says its height, its box and what it touches. When the print shows where the marking goes, give that place as area=\"x1,y1,x2,y2\" (mm from the part's lower-left corner; a print in inches × 25.4): the text is put in the middle of it, as tall as fits. When it is refused because nothing that small fits, ask. What to mark comes from the sales order: purchase_order, and the line's customer_part_number and sales_order_line_fields. Two order lines with different purchase orders to mark are one part here: ask. The job's sheet starts at a size the order system has of the material when it has one (sheet; sheet_sizes lists them all, mm). Then set-sheet when another is wanted (info says what nest will nest on); when the programmer says how many sheets of a size or stock item they have for the job, put them on its sheet list with sheet-list mode=add (w= h= or ref=, qty=) so nest nests on them first; then nest, leads mode=auto, verify, and mark-check: it reads the sheet's written program back and says whether any mark, bend line or uncut line is cut in it. If mark-check doesn't pass, tell the programmer; never hand over a job it fails. This job waits for a programmer's review: export, stock-book and saving it to the Library are refused until they mark it reviewed in the window.";

/// F48: the job files of a work order opened before work orders went by
/// their number: in the folder of its name, beside `dir`.
fn opened_by_name(dir: &Path, name: &str) -> Vec<String> {
    let named = dir.with_file_name(safe_name(name));
    if named == dir {
        return vec![];
    }
    let files = std::fs::read_dir(named).into_iter().flatten().flatten().map(|f| f.path());
    files.filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("snjob"))).map(|p| p.display().to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_work_order_opened_under_its_name_is_still_found() {
        let d = crate::testdir::TestDir::made("wo_by_name");
        let old = d.join(safe_name("4312 - Acme"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("old.snjob"), "x").unwrap();
        std::fs::write(old.join("notes.txt"), "x").unwrap();
        assert_eq!(opened_by_name(&d.join("WO-4312"), "4312 - Acme"), [old.join("old.snjob").display().to_string()]);
        assert!(opened_by_name(&old, "4312 - Acme").is_empty(), "its own folder is looked at by file");
        assert!(opened_by_name(&d.join("WO-1"), "none").is_empty());
    }
}

/// `work-order-open`: one step of a planner's work order as job files, one
/// per material (F35), each waiting for a programmer's review (AG10), with
/// the papers of its parts beside them (F38, F39).
pub fn open(ctx: &Ctx, a: &Args) -> Result<Outcome, String> {
    let named = a.str("work_order").ok_or("work-order-open needs 'work_order': its name or id, as work-orders lists it")?;
    let force = a.bool("force")?.unwrap_or(false);
    let past = a.bool("past")?.unwrap_or(false);
    let (integ, c) = connect(ctx, a)?;
    let (row, group) = if past {
        // AG16: cut already; opened only to try an agent on it.
        workorder::past_step(&*c, &integ, &named, a.str("step").as_deref())?
    } else {
        let groups = c.groups(&flat_work(""))?;
        let rows = workorder::rows(&groups, &integ, "", false);
        let row = workorder::find_row(&rows, &named, a.str("step").as_deref())?.clone();
        if row.nested {
            return Err(format!("Work order {} already has a nest stored on its {} step ({} sheet(s), {} part(s)). Opening it again would program it twice. Nothing was made. If it must be programmed again, a programmer opens it from the window's Work orders list. To try an agent on work the shop has cut already, give past=true.", row.work_order.label(), row.operation.name, row.sheets, row.parts));
        }
        let group = groups.iter().find(|g| g.operation.id == row.operation.id && g.nests.iter().any(|n| n.op_id == row.step && n.work_order.id == row.work_order.id)).cloned().ok_or("the work order's step is gone from the list — try again")?;
        (row, group)
    };
    let folder = if past { format!("{} (past)", row.work_order.label()) } else { row.work_order.label() };
    let dir = a.str("dir").map(PathBuf::from).unwrap_or_else(|| crate::library::documents_dir().join("Work orders").join(safe_name(&folder)));
    let mut im = workorder::fetch_step(&*c, group, row.work_order.clone())?;
    workorder::read_order_notes(&*c, &mut im);
    let made = workorder::make_jobs(&im, &integ, &ctx.cfg, &default_spec(), 0, &|_, _| false);
    if made.jobs.is_empty() {
        return Err(format!("Work order {} made no job: no drawing could be read. Nothing was written.{}", row.work_order.label(), if made.notes.is_empty() { String::new() } else { format!(" {}", made.notes.join("; ")) }));
    }
    let names: Vec<String> = made.jobs.iter().map(|j| j.name.clone()).collect();
    let files = job_files(&dir, &names);
    if !force {
        let mut there: Vec<String> = files.iter().filter(|f| f.exists()).map(|f| f.display().to_string()).collect();
        if a.str("dir").is_none() {
            there.extend(opened_by_name(&dir, &if past { format!("{} (past)", row.work_order.name) } else { row.work_order.name.clone() }));
        }
        if !there.is_empty() {
            return Err(format!("These job files exist already: {} — the work order was opened before. Work on those (job=), or use force=true to start it again, or another dir. Nothing was written.", there.join(", ")));
        }
    }
    // UP7: none is written when one of them is a newer version's.
    let versions = ctx.versions();
    for f in &files {
        jobfile::may_save(f, &versions)?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make {}: {e}", dir.display()))?;
    let (papers, said) = workorder::fetch_papers(&*c, &im, &dir);
    let mut notes = made.notes.clone();
    notes.extend(said);
    let lock = jobfile::save_lock(&ctx.library_dir)?;
    // Read again under the lock: a roll back may have landed (UP26).
    let versions = ctx.versions();
    for f in &files {
        jobfile::may_save(f, &versions)?;
    }
    let parts: usize = made.jobs.iter().map(|j| j.parts.len()).sum();
    let mut jobs = vec![];
    for (nj, f) in made.jobs.into_iter().zip(&files) {
        let mut j = JobFile::new_job(&nj.name, nj.spec);
        j.week = made.week.clone();
        j.stale = true;
        j.parts = nj.parts;
        // AG10: match without publishing drafts while review is outstanding.
        if let Ok(lib) = super::ops::library(ctx) {
            let machine = made.machine.as_ref().and_then(|(_,k)| *k).map_or_else(|| ctx.cfg.machine(), |k| ctx.cfg.machines[k].clone());
            let batch = repeats::Batch {lib:&lib, spec:&j.spec, machine:&machine, job:&j.name, write:false};
            notes.push(batch.import(&mut j.parts,0,&mut j.repeats,&nj.sources).unwrap_or_else(|e|format!("Library check failed · {e}")));
        }
        let mut link = nj.link;
        link.step_materials = made.expected.clone();
        link.papers = papers.iter().filter(|p| j.parts.iter().any(|q| q.name == p.part)).cloned().collect();
        link.papers_dir = std::path::absolute(&dir).unwrap_or_else(|_| dir.clone()).display().to_string();
        link.past = past;
        j.erp = Some(link);
        // AG10: an agent opened it, so a programmer reviews it.
        j.review = Some(Review::default());
        jobfile::save_under(f, &j, &versions, lock.as_ref())?;
        jobs.push(json!({
            "job": f.display().to_string(), "name": j.name, "material": material::name_or(j.spec.material, "?"), "thickness": j.spec.thickness,
            "sheet": [j.spec.w, j.spec.h], "sheet_sizes": j.erp.as_ref().map(|l| l.sheet_sizes.clone()).unwrap_or_default(),
            "parts": (0..j.parts.len()).map(|i| part_json(&j, i)).collect::<Vec<_>>(),
        }));
    }
    let mut data = json!({
        "work_order": row.work_order.label(), "name": row.work_order.name, "step": row.step, "operation": im.operation.name, "folder": dir.display().to_string(),
        "jobs": jobs, "notes": notes, "waits_for_review": true, "next": NEXT_PROGRAM,
    });
    if past {
        data["past"] = json!(true);
        notes_push(&mut data, "a past work order, cut already: program it as if it were new; its nest is never sent".to_string());
    }
    let mut machine = String::new();
    if let Some((m, at)) = &made.machine {
        // AG4: settings are never changed from here; the agent names the machine.
        match at {
            Some(_) => {
                data["machine"] = json!(m);
                machine = format!(" It runs on {m}: give machine=\"{m}\" to program and export.");
            }
            None => notes_push(&mut data, format!("{} maps to machine \"{m}\", which isn't in Settings → Machines any more", if im.equipment.name.is_empty() { &im.operation.name } else { &im.equipment.name })),
        }
    }
    let mut o = Outcome::read(
        format!(
            "Opened {}work order {} ({}): {} job file(s), one per material, {parts} part kind(s), in {}. Each waits for a programmer's review.{machine} Papers are in {}.{}",
            if past { "past " } else { "" },
            row.work_order.label(),
            im.operation.name,
            files.len(),
            dir.display(),
            dir.join("papers").display(),
            if data["notes"].as_array().is_some_and(|n| !n.is_empty()) { " See notes for what was left out." } else { "" }
        ),
        data,
    );
    o.files = files;
    Ok(o)
}

fn notes_push(data: &mut Value, line: String) {
    if let Some(n) = data["notes"].as_array_mut() {
        n.push(json!(line));
    }
}

/// The questions as an agent sees them, numbered from 1.
fn questions_json(job: &JobFile) -> Value {
    let q = job.review.as_ref().map_or(&[][..], |r| &r.questions[..]);
    json!(q.iter().enumerate().map(|(k, x)| json!({"number": k + 1, "part": x.part, "contours": x.contours, "question": x.text})).collect::<Vec<_>>())
}

/// `work-order`: the open job's work order and review (status), and the
/// agent's questions for the programmer (ask, unask).
pub fn run(job: &mut JobFile, a: &Args) -> Result<Outcome, String> {
    match a.str("mode").as_deref().unwrap_or("status") {
        "status" => {
            let wo = job.erp.as_ref().and_then(|l| l.work_order.as_ref());
            let waiting = job.review.is_some();
            let asked = job.review.as_ref().map_or(0, |r| r.questions.len());
            let short: Vec<String> = (0..job.parts.len()).filter(|&i| nest::placed_on(&job.sheets, &job.formats, i) < job.parts[i].qty as usize).map(|i| job.parts[i].name.clone()).collect();
            let mut data = json!({
                "job": job.name, "waits_for_review": waiting, "questions": questions_json(job),
                "parts": (0..job.parts.len()).map(|i| part_json(job, i)).collect::<Vec<_>>(),
                "sheets": job.sheets.len(), "not_fully_nested": short,
            });
            if let Some(l) = &job.erp {
                data["system"] = json!(if super::practice::number_of(job).is_some() { "the practice shop" } else { l.provider.name() });
                data["material"] = json!(l.material_name);
                data["operation"] = json!(l.operation_name);
                data["materials_on_the_step"] = json!(l.step_materials.iter().map(|m| m.1.as_str()).collect::<Vec<_>>());
                if let Some(w) = wo {
                    data["work_order"] = json!(w.label());
                    data["work_order_name"] = json!(w.name);
                }
            }
            // AG12: the parts whose orders say something, by name.
            let noted: Vec<&str> = job.parts.iter().filter(|p| p.erp.iter().any(|d| d.order.says_something())).map(|p| p.name.as_str()).collect();
            if !noted.is_empty() {
                data["order_notes_on"] = json!(noted);
            }
            data["next"] = json!(if !waiting {
                "This job isn't waiting for a programmer's review: export, stock-book and saving it to the Library work. ready checks it first."
            } else if job.sheets.is_empty() || !short.is_empty() {
                NEXT_PROGRAM
            } else {
                "Everything is nested. Check each sheet with verify, mark-check (the written program read back: no mark may be cut in it) and render, and each part's contours against its print once more. Then tell the programmer it is ready for review, with your questions: they open the job in the window and press Mark as reviewed. Export, stock-book and saving it to the Library are refused until then."
            });
            let from = match wo {
                Some(w) => format!("Work order {}", w.name),
                None => format!("Job '{}' (not from a work order)", job.name),
            };
            let review = match (waiting, asked) {
                // A job that was never in review isn't a reviewed one: both only don't wait (AG19).
                (false, _) => "not waiting for a review".to_string(),
                (true, 0) => "waiting for a programmer's review".to_string(),
                (true, 1) => "waiting for a programmer's review, 1 question".to_string(),
                (true, n) => format!("waiting for a programmer's review, {n} questions"),
            };
            Ok(Outcome::read(format!("{from}: {} part kind(s), {} sheet(s), {review}.", job.parts.len(), job.sheets.len()), data))
        }
        "ask" => {
            let v = super::ops::parts_sel(&job.parts, a.0.get("part"), false)?;
            let &[i] = &v[..] else { return Err("ask: name one part (part)".into()) };
            let text = a.str("question").map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).ok_or("ask needs 'question': what the programmer must decide, in a sentence")?;
            let n = contours::list(&job.parts[i]).len();
            let picks = match a.str("contours") {
                Some(s) => contours::parse_numbers(&s, n)?.into_iter().map(|k| k + 1).collect(),
                None => vec![],
            };
            let part = job.parts[i].name.clone();
            // AG11: a question puts the job in review, work order or not.
            let r = job.review.get_or_insert_with(Review::default);
            if r.questions.iter().any(|q| q.part == part && q.contours == picks && q.text == text) {
                return Err(format!("That question is asked already (work-order mode=status lists the {}). Nothing was changed.", r.questions.len()));
            }
            r.questions.push(Question { part: part.clone(), contours: picks.clone(), text });
            let k = r.questions.len();
            let on = if picks.is_empty() { String::new() } else { format!(", contour(s) {}", picks.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(", ")) };
            let mut o = Outcome::read(format!("Question {k} left for the programmer on '{part}'{on}. The job waits for their review."), json!({"number": k, "questions": questions_json(job)}));
            o.changed = true;
            Ok(o)
        }
        "unask" => {
            let k = a.int("number")?.ok_or("unask needs 'number': the question's number (work-order mode=status lists them)")?;
            let r = job.review.as_mut().filter(|r| !r.questions.is_empty()).ok_or("There are no questions on this job. Nothing was changed.")?;
            if k < 1 || k as usize > r.questions.len() {
                return Err(format!("There is no question {k}: the job has {} (1–{}). Nothing was changed.", r.questions.len(), r.questions.len()));
            }
            let q = r.questions.remove(k as usize - 1);
            // AG10: the job still waits for review; only a programmer ends that.
            let mut o = Outcome::read(format!("Question {k} on '{}' taken back. The job still waits for a programmer's review.", q.part), json!({"questions": questions_json(job)}));
            o.changed = true;
            Ok(o)
        }
        m => Err(format!("mode '{m}' isn't one of status, ask, unask")),
    }
}

/// `check-answers` (AG14): the open job against the right answers.
pub fn check_answers(job: &mut JobFile, a: &Args) -> Result<Outcome, String> {
    use super::{answers, practice};
    let (right, tries) = match (a.str("answers"), practice::number_of(job)) {
        (Some(f), _) => {
            let j = jobfile::load(Path::new(&f)).map_err(|e| format!("Couldn't read the answers {f}: {e}"))?;
            if !j.parts.iter().any(|p| job.parts.iter().any(|q| q.name == p.name)) {
                return Err(format!("No part of {f} has the name of a part in this job, so there is nothing to compare. The answers have: {}.", j.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")));
            }
            (answers::from_job(&j, job), None)
        }
        (None, Some(n)) => (practice::answers(n)?, practice::tries(n)),
        (None, None) => return Err("This job isn't a practice work order: give answers=<a job file known to be right> (for example the programs the shop cut, opened with import-program).".into()),
    };
    let score = answers::score(job, &right);
    let mut data = score.json();
    if let Some(t) = tries {
        data["tries"] = json!(t);
    }
    Ok(Outcome::read(score.message(&job.name), data))
}
