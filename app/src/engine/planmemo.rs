//! Sheet plans kept between the calls of one session (the MCP server runs
//! many calls on the same job): a sheet is planned again only when something
//! its plan is made from has changed since.
//!
//! A sheet's plan is made from the job's parts, the sheet's placed parts, its
//! own settings (size, material, thickness, gas…), its hand cuts, the
//! machine's technology for those settings and the material list — nothing
//! else. A kept plan is given back only when every one of these is exactly
//! the same as when it was made: numbers bit for bit (so 0 and -0 differ),
//! a part's drawing the very same drawing (kept alive here, so it can't be
//! changed in place). Whatever can't be shown to be the same counts as
//! changed, and the sheet is planned again.

use super::*;
use crate::ct1::MachineTech;
use crate::nest::Spin;
use std::sync::{Arc, Mutex};

/// How many sheet plans are kept at least (the oldest used go first); a job
/// with more sheets keeps twice its sheets.
const KEEP: usize = 64;

/// The kept plans. Empty until the first plan is asked for.
#[derive(Default)]
pub struct PlanMemo(Mutex<Memo>);

#[derive(Default)]
struct Memo {
    /// The parts the kept plans were made with: their drawings are held, so
    /// the same drawing is the same allocation.
    parts: Vec<Part>,
    /// Each of those parts without its drawing, written out in full.
    part_text: Vec<String>,
    /// The material list then, written out in full.
    materials: String,
    entries: Vec<Entry>,
}

/// The parts of a job a plan reads.
struct Job<'a> {
    parts: &'a [Part],
    sheets: &'a [Vec<Placed>],
    formats: &'a [SheetFormat],
    spec: &'a SheetSpec,
    manual_cuts: &'a [Vec<ManualCut>],
}

impl<'a> Job<'a> {
    fn of(j: &'a JobFile) -> Self {
        Job { parts: &j.parts, sheets: &j.sheets, formats: &j.formats, spec: &j.spec, manual_cuts: &j.manual_cuts }
    }

    /// The job's settings with sheet `k`'s own size (`JobFile::spec_at`).
    fn spec_at(&self, k: usize) -> SheetSpec {
        self.spec.for_format(&format_at(self.formats, self.spec, k))
    }

    /// Sheet `k`'s plan made afresh (`JobFile::plan_of`).
    fn plan_of(&self, k: usize) -> SheetPlan {
        plan_at(self.parts, self.sheets, self.formats, self.spec, self.manual_cuts, k)
    }
}

/// What a sheet's plan is made from.
struct Key {
    placed: Vec<Placed>,
    manual: Vec<ManualCut>,
    spec: SheetSpec,
    spec_text: String,
    mt: MachineTech,
    mt_text: String,
}

struct Entry {
    key: Key,
    plan: Arc<SheetPlan>,
}

/// A part written out in full except its drawing (compared by identity).
pub(crate) fn part_text(p: &Part) -> String {
    let bare = Part { custom: None, ..p.clone() };
    format!("{bare:?}")
}

/// Both lists of parts the same: same drawings, everything else the same text.
fn same_parts(m: &Memo, parts: &[Part], text: &[String]) -> bool {
    m.parts.len() == parts.len()
        && m.part_text.as_slice() == text
        && m.parts.iter().zip(parts).all(|(a, b)| match (&a.custom, &b.custom) {
            (None, None) => true,
            (Some(x), Some(y)) => Arc::ptr_eq(x, y),
            _ => false,
        })
}

fn bits(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits()
}

/// Same placement, numbers bit for bit (every field named: a new one must be
/// added here).
fn same_placed(a: &Placed, b: &Placed) -> bool {
    let Placed { part, x, y, w, h, turns, mirror, spin: Spin { deg, dx, dy } } = *a;
    part == b.part && bits(x, b.x) && bits(y, b.y) && bits(w, b.w) && bits(h, b.h) && turns == b.turns && mirror == b.mirror && bits(deg, b.spin.deg) && bits(dx, b.spin.dx) && bits(dy, b.spin.dy)
}

/// Same hand cut, numbers bit for bit.
fn same_manual(a: &ManualCut, b: &ManualCut) -> bool {
    let ManualCut { placed, contour, start: [sx, sy], reverse, whole } = *a;
    placed == b.placed && contour == b.contour && bits(sx, b.start[0]) && bits(sy, b.start[1]) && reverse == b.reverse && whole == b.whole
}

/// Same machine technology: equal values, the same text (which tells 0 from
/// -0) and the same machine file (the very same one, or equal with the same
/// text).
pub(crate) fn same_tech(a: &MachineTech, a_text: &str, b: &MachineTech, b_text: &str) -> bool {
    a_text == b_text && a == b && (Arc::ptr_eq(&a.file, &b.file) || format!("{:?}", a.file.sections) == format!("{:?}", b.file.sections))
}

impl PlanMemo {
    /// Every sheet's plan, as `JobFile::plans` makes them.
    pub fn plans(&self, job: &JobFile) -> Vec<Arc<SheetPlan>> {
        self.sheets(&Job::of(job), 0..job.sheets.len())
    }

    /// Sheet `k`'s plan, as `JobFile::plan_of` makes it.
    pub fn plan_of(&self, job: &JobFile, k: usize) -> Arc<SheetPlan> {
        self.sheets(&Job::of(job), k..k + 1).pop().expect("one sheet")
    }

    /// Every sheet's plan, as `engine::plans` makes them from the same
    /// parts, sheets, sheet sizes, job settings and hand cuts.
    pub fn plans_for(&self, parts: &[Part], sheets: &[Vec<Placed>], formats: &[SheetFormat], spec: &SheetSpec, manual_cuts: &[Vec<ManualCut>]) -> Vec<Arc<SheetPlan>> {
        self.sheets(&Job { parts, sheets, formats, spec, manual_cuts }, 0..sheets.len())
    }

    fn sheets(&self, job: &Job, ks: std::ops::Range<usize>) -> Vec<Arc<SheetPlan>> {
        let text: Vec<String> = job.parts.iter().map(part_text).collect();
        let materials = format!("{:?}", material::current());
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !(same_parts(&m, &job.parts, &text) && m.materials == materials) {
            *m = Memo { parts: job.parts.to_vec(), part_text: text, materials, entries: vec![] };
        }
        // The machine's technology per sheet settings, worked out once a call.
        let mut techs: Vec<(String, MachineTech, String)> = vec![];
        // Per sheet asked for: its kept plan, or what to plan it from.
        let mut found: Vec<Result<Arc<SheetPlan>, Key>> = Vec::with_capacity(ks.len());
        let mut todo = vec![];
        for k in ks {
            let spec = job.spec_at(k);
            let spec_text = format!("{spec:?}");
            let ti = match techs.iter().position(|t| t.0 == spec_text) {
                Some(i) => i,
                None => {
                    let mt = crate::ct1::for_spec(&spec);
                    let mt_text = format!("{mt:?}");
                    techs.push((spec_text.clone(), mt, mt_text));
                    techs.len() - 1
                }
            };
            let (_, mt, mt_text) = &techs[ti];
            let placed = &job.sheets[k];
            let manual = job.manual_cuts.get(k).map_or(&[][..], |v| v.as_slice());
            let hit = m.entries.iter().position(|Entry { key: e, .. }| {
                e.placed.len() == placed.len()
                    && e.manual.len() == manual.len()
                    && e.spec_text == spec_text
                    && e.spec == spec
                    && e.placed.iter().zip(placed).all(|(a, b)| same_placed(a, b))
                    && e.manual.iter().zip(manual).all(|(a, b)| same_manual(a, b))
                    && same_tech(&e.mt, &e.mt_text, mt, mt_text)
            });
            match hit {
                Some(i) => {
                    // Most recently used last.
                    let e = m.entries.remove(i);
                    found.push(Ok(e.plan.clone()));
                    m.entries.push(e);
                }
                None => {
                    todo.push(k);
                    found.push(Err(Key { placed: placed.clone(), manual: manual.to_vec(), spec, spec_text, mt: mt.clone(), mt_text: mt_text.clone() }));
                }
            }
        }
        let mut made = per_sheet(&todo, |k| job.plan_of(k)).into_iter();
        let mut out = Vec::with_capacity(found.len());
        for f in found {
            match f {
                Ok(p) => out.push(p),
                Err(key) => {
                    let plan = Arc::new(made.next().expect("a plan per sheet planned"));
                    out.push(plan.clone());
                    m.entries.push(Entry { key, plan });
                    if m.entries.len() > KEEP.max(2 * job.sheets.len()) {
                        m.entries.remove(0);
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::session::Session;
    use serde_json::json;

    /// Everything a plan gives the program, the report and the checks,
    /// written out with numbers bit for bit.
    fn print(job: &JobFile, k: usize, p: &SheetPlan) -> String {
        let spec = job.spec_at(k);
        let post = crate::post::PostConfig::default();
        let text = program(k + 1, &job.parts, &job.sheets[k], &spec, p, job.cuts(k), &[], &post, 0.0, job.runs(k));
        let issues = verify_sheet(&job.parts, &job.sheets[k], &spec, p, job.cuts(k), Some(job.spec.gap));
        format!(
            "{text}\n{:?}\n{:?} {:?} {:?} {:?} {:?} {} {:?}\n{:?}\n{}",
            p.kerf_issues,
            p.cut_len.to_bits(),
            p.rapid_len.to_bits(),
            p.mark_len.to_bits(),
            p.seconds.to_bits(),
            p.times.total().to_bits(),
            p.pierces,
            p.mark_before,
            p.marks,
            issues.iter().map(|i| format!("{} {}", i.code, i.text)).collect::<Vec<_>>().join("\n")
        )
    }

    fn check(memo: &PlanMemo, job: &JobFile, what: &str) -> Vec<Arc<SheetPlan>> {
        let kept = memo.plans(job);
        // Planned one after another on this thread, as before sheets were
        // planned on several threads.
        let fresh: Vec<SheetPlan> = (0..job.sheets.len()).map(|k| plan_at(&job.parts, &job.sheets, &job.formats, &job.spec, &job.manual_cuts, k)).collect();
        let threaded = job.plans();
        assert_eq!(threaded.len(), fresh.len(), "{what}");
        for k in 0..fresh.len() {
            assert_eq!(print(job, k, &threaded[k]), print(job, k, &fresh[k]), "{what}: sheet {} on several threads", k + 1);
        }
        assert_eq!(kept.len(), fresh.len(), "{what}");
        for k in 0..fresh.len() {
            assert_eq!(print(job, k, &kept[k]), print(job, k, &fresh[k]), "{what}: sheet {}", k + 1);
            assert_eq!(print(job, k, &memo.plan_of(job, k)), print(job, k, &fresh[k]), "{what}: sheet {} alone", k + 1);
        }
        kept
    }

    fn same(a: &[Arc<SheetPlan>], b: &[Arc<SheetPlan>]) -> Vec<bool> {
        a.iter().zip(b).map(|(x, y)| Arc::ptr_eq(x, y)).collect()
    }

    #[test]
    fn a_kept_plan_is_the_plan_made_afresh_after_every_kind_of_change() {
        let d = crate::testdir::TestDir::made("planmemo_changes");
        let job = d.join("memo.snjob");
        let jp = job.to_str().unwrap();
        let dxf = d.join("PLATE.dxf");
        std::fs::write(&dxf, crate::dxf::SAMPLE_DXF).unwrap();
        let mut s = Session::new(Ctx::builtin());
        for (op, args) in [
            ("new", json!({"w": 600, "h": 400, "material": "stainless", "thickness": 2})),
            ("add-shape", json!({"shape": "disc", "w": 150, "qty": 5, "name": "DEMO-DISC"})),
            ("add-shape", json!({"shape": "rectangle", "w": 260, "h": 120, "qty": 6, "name": "DEMO-RECT"})),
            ("import-drawing", json!({"path": dxf.to_str().unwrap(), "layers": "MARK=mark", "qty": 3})),
            ("text", json!({"mode": "add", "parts": "2", "text": "#MAT #THK", "kind": "special"})),
            ("nest", json!({})),
        ] {
            s.call(op, Some(jp), &args).unwrap_or_else(|e| panic!("{op}: {e}"));
        }
        let mut j = crate::jobfile::load(&job).unwrap();
        assert!(j.sheets.len() >= 2, "two sheets or more to keep apart");
        let memo = PlanMemo::default();

        let first = check(&memo, &j, "first");
        let again = check(&memo, &j, "nothing changed");
        assert!(same(&first, &again).iter().all(|&b| b), "kept when nothing changed");

        // A placed part moved on sheet 1: only that sheet is planned again.
        j.sheets[0][0].x += 0.5;
        let moved = check(&memo, &j, "moved");
        let kept = same(&again, &moved);
        assert!(!kept[0] && kept[1..].iter().all(|&b| b), "{kept:?}");

        // Back where it was, as another number with the same bits: kept.
        j.sheets[0][0].x -= 0.5;
        check(&memo, &j, "moved back");

        // Only the sign of a zero: planned again.
        let spin = j.sheets[1][0].spin;
        j.sheets[1][0].spin.dx = if spin.dx == 0.0 && spin.dx.is_sign_positive() { -0.0 } else { 0.0 };
        let signed = check(&memo, &j, "zero's sign");
        assert!(!Arc::ptr_eq(&signed[1], &moved[1]), "a zero's sign counts as a change");
        j.sheets[1][0].spin = spin;
        check(&memo, &j, "sign back");

        // A part's technology.
        let mut t = j.parts[1].tech.unwrap_or_else(crate::cnc::auto_tech);
        t.lead_in += 1.0;
        j.parts[1].tech = Some(t);
        let teched = check(&memo, &j, "technology");
        assert!(teched.iter().zip(&signed).all(|(a, b)| !Arc::ptr_eq(a, b)), "a part's change plans every sheet");

        // A part's drawing: the same drawing as a new copy is planned again
        // (it can't be told the same without comparing it), and so is a
        // changed one.
        if let Some(i) = j.parts.iter().position(|p| p.custom.is_some()) {
            let g = (**j.parts[i].custom.as_ref().unwrap()).clone();
            j.parts[i].custom = Some(Arc::new(g.clone()));
            check(&memo, &j, "drawing copied");
            let mut g2 = g;
            for p in g2.outline.iter_mut() {
                p[0] += 1e-9;
            }
            j.parts[i].custom = Some(Arc::new(g2));
            check(&memo, &j, "drawing changed");
        }

        // The sheet's settings: thickness, gap, kerf compensation.
        j.spec.thickness = 3.0;
        check(&memo, &j, "thickness");
        j.spec.gap += 0.25;
        check(&memo, &j, "gap");
        j.spec.kerf.system = Some(true);
        check(&memo, &j, "system compensation");
        j.spec.kerf.system = None;
        check(&memo, &j, "machine compensation");

        // A contour cut by hand on sheet 2.
        let pl = j.sheets[1][0];
        while j.manual_cuts.len() < j.sheets.len() {
            j.manual_cuts.push(vec![]);
        }
        j.manual_cuts[1].push(ManualCut { placed: 0, contour: 0, start: [pl.x, pl.y], reverse: true, whole: None });
        check(&memo, &j, "hand cut");
        j.manual_cuts[1][0].reverse = false;
        check(&memo, &j, "hand cut turned");

        // A sheet removed: the others' plans are kept (they don't depend on
        // the sheet's number).
        let before = memo.plans(&j);
        let gone = j.sheets.remove(0);
        if !j.formats.is_empty() {
            j.formats.remove(0);
        }
        j.manual_cuts.remove(0);
        let after = check(&memo, &j, "sheet removed");
        assert!(Arc::ptr_eq(&after[0], &before[1]), "sheet 2's plan kept as sheet 1");
        j.sheets.insert(0, gone);

        // The machine's technology, changed for this thread (the workers
        // planning sheets for it must use it too).
        let plain: Vec<String> = memo.plans(&j).iter().enumerate().map(|(k, p)| print(&j, k, p)).collect();
        crate::ct1::set_thread_active(Some(crate::ct1::MachineTech::from_text("B244 7.5\nB245 2.0\nB156 1.5\n")));
        let other = check(&memo, &j, "machine technology");
        assert!(other.iter().enumerate().any(|(k, p)| print(&j, k, p) != plain[k]), "the machine's technology changes the plans");
        crate::ct1::set_thread_active(Some(crate::ct1::MachineTech::from_text("B244 7.5\nB245 2.0\nB156 -0.0\n")));
        check(&memo, &j, "machine technology, a zero's sign");
        crate::ct1::set_thread_active(None);
        check(&memo, &j, "machine technology back");

        // The material list: the job's material renamed (special texts say it).
        let mut list = (*material::current()).clone();
        let m = list.materials.iter_mut().find(|m| m.id == j.spec.material).expect("the job's material");
        m.name = format!("{} DEMO", m.name);
        material::install(list);
        let renamed = check(&memo, &j, "material renamed");
        let named: Vec<String> = renamed.iter().enumerate().map(|(k, p)| print(&j, k, p)).collect();
        assert!(named != plain, "the material's name is marked on the parts");
        assert!(renamed.iter().zip(&memo.plans(&j)).all(|(a, b)| Arc::ptr_eq(a, b)), "kept with the new list");
    }

    /// One session answering reads between changes says what a fresh
    /// session says each time.
    #[test]
    fn a_session_answers_as_a_fresh_one_between_changes() {
        let d = crate::testdir::TestDir::made("planmemo_session");
        let job = d.join("calls.snjob");
        let jp = job.to_str().unwrap();
        let mut s = Session::new(Ctx::builtin());
        for (op, args) in [
            ("new", json!({"w": 600, "h": 400, "material": "steel", "thickness": 2})),
            ("add-shape", json!({"shape": "disc", "w": 120, "qty": 5, "name": "DEMO-D"})),
            ("add-shape", json!({"shape": "rectangle", "w": 200, "h": 100, "qty": 6, "name": "DEMO-R"})),
            ("nest", json!({})),
        ] {
            s.call(op, Some(jp), &args).unwrap_or_else(|e| panic!("{op}: {e}"));
        }
        let reads = [
            ("info", json!({})),
            ("verify", json!({})),
            ("verify", json!({"sheet": 2})),
            ("program", json!({"sheet": 1})),
            ("program", json!({"sheet": 2})),
            ("compensation", json!({"sheet": 2})),
        ];
        let writes = [
            ("move", json!({"sheet": 1, "item": 1, "dx": 1, "dy": 0})),
            ("leads", json!({"mode": "machine"})),
            ("compensation", json!({"system": "on"})),
            ("undo", json!({})),
            ("joints", json!({"mode": "auto", "parts": "2"})),
        ];
        let ask = |s: &mut Session, op: &str, a: &serde_json::Value| s.call(op, Some(jp), a).map(|r| r.json.to_string());
        let mut done = 0;
        for (op, a) in writes.iter().map(|w| (w.0, &w.1)).chain([("info", &json!({}))]) {
            for (rop, ra) in &reads {
                let kept = ask(&mut s, rop, ra);
                let fresh = ask(&mut Session::new(Ctx::builtin()), rop, ra);
                assert_eq!(kept, fresh, "{rop} {ra}");
            }
            // A move that would collide is refused; the rest change the job.
            done += usize::from(s.call(op, Some(jp), a).is_ok_and(|r| r.json["changed"] != json!(false)));
        }
        assert!(done >= 4, "{done} changes made");
    }
}
