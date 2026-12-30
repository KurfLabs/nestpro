//! `ready` (AG18): one list that says whether this PC and a job are ready
//! for the job's programs to be written. Each line is ok, a note to pass on
//! to the person, or something to fix, and says who fixes it: the agent (by
//! which operation) or a person (where in the window). `next_step` (AG19) is
//! its short form, which every change to a sheet job answers with.

use super::ops::{Args, Outcome};
use super::*;
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Ok,
    /// Nothing stops the programs, but the person should hear it.
    Note,
    /// Not ready until this is dealt with.
    Fix,
}

impl State {
    fn key(self) -> &'static str {
        match self {
            State::Ok => "ok",
            State::Note => "note",
            State::Fix => "fix",
        }
    }
}

/// Who deals with a line that isn't ok.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Who {
    /// The agent can, with the operation the line names.
    Agent,
    /// Only a person can, in the window or on the network.
    Person,
}

impl Who {
    fn key(self) -> &'static str {
        match self {
            Who::Agent => "agent",
            Who::Person => "person",
        }
    }
}

/// One thing looked at.
#[derive(Clone, Debug)]
pub struct Line {
    /// `pc` (the same for every job) or `job`.
    pub area: &'static str,
    pub check: &'static str,
    pub state: State,
    pub who: Option<Who>,
    /// What was found, in a sentence.
    pub says: String,
    /// What to do about it (empty when ok).
    pub fix: String,
}

impl Line {
    fn ok(area: &'static str, check: &'static str, says: impl Into<String>) -> Line {
        Line { area, check, state: State::Ok, who: None, says: says.into(), fix: String::new() }
    }

    fn note(area: &'static str, check: &'static str, who: Who, says: impl Into<String>, fix: impl Into<String>) -> Line {
        Line { area, check, state: State::Note, who: Some(who), says: says.into(), fix: fix.into() }
    }

    fn fix(area: &'static str, check: &'static str, who: Who, says: impl Into<String>, fix: impl Into<String>) -> Line {
        Line { area, check, state: State::Fix, who: Some(who), says: says.into(), fix: fix.into() }
    }

    fn json(&self) -> Value {
        let mut v = json!({"area": self.area, "check": self.check, "state": self.state.key(), "says": self.says});
        if let Some(w) = self.who {
            v["who"] = json!(w.key());
            v["fix"] = json!(self.fix);
        }
        v
    }
}

/// What the whole list comes to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// Nothing left to fix.
    Ready,
    /// The agent has something to fix.
    Fix,
    /// The agent's part is done; a person has to act.
    Person,
}

impl Verdict {
    pub fn key(self) -> &'static str {
        match self {
            Verdict::Ready => "ready",
            Verdict::Fix => "fix",
            Verdict::Person => "person",
        }
    }

    pub fn of(lines: &[Line]) -> Verdict {
        let left = |w: Who| lines.iter().any(|l| l.state == State::Fix && l.who == Some(w));
        if left(Who::Agent) {
            Verdict::Fix
        } else if left(Who::Person) {
            Verdict::Person
        } else {
            Verdict::Ready
        }
    }
}

/// The part kinds with pieces that aren't on a sheet: name, pieces placed,
/// pieces ordered, and whether the part is larger than the job's sheet.
pub fn short_parts(job: &JobFile) -> Vec<(String, usize, u32, bool)> {
    let fits = |a: f64, b: f64| a <= job.spec.w - 2.0 * job.spec.margin && b <= job.spec.h - 2.0 * job.spec.margin;
    (0..job.parts.len())
        .filter_map(|i| {
            let p = &job.parts[i];
            let n = nest::placed_on(&job.sheets, &job.formats, i);
            let (w, h) = p.bbox();
            (n < p.qty as usize).then(|| (p.name.clone(), n, p.qty, !fits(w, h) && !(p.may_turn_90() && fits(h, w))))
        })
        .collect()
}

/// The ordered pieces that aren't on a sheet, and all ordered.
pub fn pieces_short(job: &JobFile) -> (u64, u64) {
    let need = super::ordered_pieces(&job.parts);
    (need.saturating_sub(nest::pieces_on(&job.sheets, &job.formats) as u64), need)
}

/// AG19: what is left before a sheet job is ready, in a sentence, from what
/// the job holds alone (nothing is planned or written for it). None for a
/// job of tube parts only: `tube-info` has their checks.
pub fn next_step(job: &JobFile) -> Option<String> {
    if let Some(why) = super::repeats::pending(&job.parts, &job.repeats) {
        return Some(format!("{why} Use part-library mode=compare before choosing publish or local."));
    }
    if job.parts.is_empty() && job.sheets.is_empty() {
        return job.tube_parts.is_empty().then(|| "Add parts: import-drawing (a drawing file) or add-shape (a built-in shape).".to_string());
    }
    let (short, need) = pieces_short(job);
    let review = if job.review.is_some() { " The job waits for a programmer's review: work-order mode=status says what they need from you." } else { "" };
    Some(if job.sheets.is_empty() {
        format!("Nothing is on a sheet yet: nest puts the parts on sheets (the stock first), or sheet-add and place put them by hand.{review}")
    } else if short > 0 {
        format!("{short} of {need} ordered piece(s) aren't on a sheet (info lists them): nest nests again every sheet it made, place puts one on a sheet by hand.{review}")
    } else {
        format!("Everything ordered is on a sheet. Set the technology the parts need (leads, joints, text, contour-tech), then ready checks the machining and the written programs before export.{review}")
    })
}

/// What `export` adds to its answer when its programs aren't the whole
/// order (AG20): pieces not on a sheet, and a job changed since its nest.
pub fn export_caution(job: &JobFile) -> String {
    caution(job, "these programs")
}

/// The same after a nest report (NP4).
pub fn report_caution(job: &JobFile) -> String {
    caution(job, "this report")
}

fn caution(job: &JobFile, what: &str) -> String {
    let mut s = String::new();
    let (short, need) = pieces_short(job);
    if short > 0 {
        s.push_str(&format!(" NOT THE WHOLE ORDER: {short} of {need} ordered piece(s) aren't on a sheet, so they aren't in {what} (info lists them)."));
    }
    if job.stale && !job.sheets.is_empty() {
        s.push_str(" The parts or the sheet changed since the last nest: check the sheets are what is meant to be cut (ready lists what is left).");
    }
    s
}

/// The Library, the machine and its files, the programs folder and the
/// order system: the same for every job on this PC. `k` is the machine the
/// programs would be written for.
fn pc_lines(ctx: &Ctx, k: usize, named: bool, job: Option<&JobFile>) -> Vec<Line> {
    let mut out = vec![];
    // The Library: the sheet stock, the saved jobs and parts.
    let dir = &ctx.library_dir;
    match crate::library::usable(dir) {
        Ok(()) => out.push(Line::ok("pc", "library", format!("The Library is in {}.", dir.display()))),
        // A PC that never had one (a trial, the practice shop) works without.
        Err(e) if *dir == crate::library::default_dir() => out.push(Line::note(
            "pc",
            "library",
            Who::Person,
            e,
            "Without a Library there is no sheet stock: nest uses the job's own sheet size, and stock, stock-book and saving to the Library are refused. Say so to the person; they make or pick one in Settings → Folders.",
        )),
        Err(e) => out.push(Line::fix("pc", "library", Who::Person, e, "The sheet stock can't be read, so a nest wouldn't be on the shop's sheets. Stop and tell the person; nothing here fixes it.")),
    }
    let Some(m) = ctx.cfg.machines.get(k) else {
        out.push(Line::fix("pc", "machine", Who::Person, "No machine is set up on this PC.", "A person adds one in Settings → Machines."));
        return out;
    };
    let which = if named { "named for this check" } else { "the machine in use" };
    let mut says = format!("{} ({which}): a {} machine, writes {}.", m.name, m.kind.key(), m.post_name());
    let post = if k == ctx.cfg.active_machine && ctx.post.missing.is_empty() { ctx.post.clone() } else { super::load_post(m) };
    let mismatch = job.filter(|j| j.spec.machine != m.kind);
    if let Some(why) = post.refusal() {
        // EXP2, PO5: the same stop as export, without "Nothing was written".
        out.push(Line::fix("pc", "machine", Who::Person, format!("{says} {}", why.replace(" Nothing was written.", "")), "Stop and tell the person: no program can be written for this machine until it is fixed in Settings → Machines."));
    } else if let Some(j) = mismatch {
        let same = super::machine_list(&ctx.cfg, |x| x.kind == j.spec.machine);
        let other = if same.is_empty() { String::new() } else { format!(", or name a {} machine with machine=: {same}", j.spec.machine.key()) };
        says.push_str(&format!(" The job is set for {}.", j.spec.machine.key()));
        out.push(Line::fix("pc", "machine", Who::Agent, says, format!("set-sheet machine={} sets the job to what this machine does{other}.", m.kind.key())));
    } else {
        out.push(Line::ok("pc", "machine", says));
    }
    // Where its lead-ins, kerf, speeds and spacing come from.
    let tech = crate::ct1::MachineTech::for_machine(m, &ctx.cfg.lantek_dir);
    match &tech.source {
        Some(p) => out.push(Line::ok("pc", "machine_files", format!("{}'s technology comes from {}.", m.name, p.display()))),
        None => out.push(Line::note(
            "pc",
            "machine_files",
            Who::Person,
            format!("{} has no machine technology file: its lead-ins, kerf, speeds and spacing are the program's built-in values.", m.name),
            "Right for a trial or the practice shop. For a machine that cuts, say so to the person: they set its files in Settings → Machines.",
        )),
    }
    // EXP3: where export writes this machine's programs.
    let base = super::overflow::programs_base(&ctx.cfg, k);
    let there = base.is_dir();
    // A folder that isn't there yet is made by export, when the disk or
    // share it is on is there.
    let can_make = base.ancestors().skip(1).any(|p| p.is_dir());
    if there || can_make {
        out.push(Line::ok("pc", "programs_folder", format!("Programs go under {}{}.", base.display(), if there { "" } else { " (made by export)" })));
    } else {
        out.push(Line::fix(
            "pc",
            "programs_folder",
            Who::Person,
            format!("The folder {}'s programs go under, {}, can't be reached.", m.name, base.display()),
            "Stop and tell the person: they check the network or the folder in Settings → Machines. export dir= writes somewhere else only when they ask for it.",
        ));
    }
    // F37: the shop's order system. Only listing and opening work orders need it.
    // The link work-orders uses: the one switched on, else the first provider's.
    let link = ctx.cfg.integrations.iter().find(|i| i.enabled).cloned().unwrap_or_else(|| ctx.cfg.integration(crate::integrations::Provider::Fulcrum));
    match Some(&link).filter(|i| i.enabled) {
        None => out.push(Line::ok("pc", "order_system", "The link to an order system is switched off on this PC (Settings → ERP / MES): jobs are made from drawings.")),
        Some(i) => {
            let env = std::env::var(i.provider.token_env()).ok();
            if crate::integrations::token_from(i, &ctx.erp_token, env.as_deref()).is_some() {
                out.push(Line::ok("pc", "order_system", format!("{} is linked, with a token on this PC: work-orders lists the planner's work.", i.provider.name())));
            } else {
                out.push(Line::note(
                    "pc",
                    "order_system",
                    Who::Person,
                    format!("{} is linked but this PC has no API token for it.", i.provider.name()),
                    "work-orders and work-order-open are refused until a person adds it in Settings → ERP / MES. A job made from drawings, and the practice work orders (practice=true), don't need it.",
                ));
            }
        }
    }
    out
}

/// The job's own lines: its material, parts, sheets, machining, programs
/// read back and review. `on`: the machine its programs would be written
/// for, or None when that machine can't write them (said on the PC's lines).
fn job_lines(ctx: &Ctx, job: &JobFile, on: Option<&super::CallMachine>) -> Vec<Line> {
    let mut out = vec![];
    if let Some(why) = super::repeats::pending(&job.parts, &job.repeats) {
        out.push(Line::fix("job", "library setup", Who::Person, why, "Compare the drawings in Part Library and check the cut settings."));
    }
    if let Some(note) = super::material::unknown_note(job.spec.material, &job.material_name) {
        out.push(Line::fix("job", "material", Who::Agent, note, "set-sheet material=… picks one of the list (material mode=list), or material mode=add adds it."));
    } else {
        let mat = super::material::name_or(job.spec.material, "?");
        // MTL1: which section of the machine's table the values come from.
        let t = crate::ct1::for_spec(&job.spec);
        let what = format!("{mat} {} mm, {}", job.spec.thickness, super::job_gas(&job.spec, &ctx.blm).label());
        if t.source.is_some() && t.applied().is_none() && !t.file.sections.is_empty() {
            out.push(Line::note(
                "job",
                "material",
                Who::Person,
                format!("{what}: the machine's technology table has no section for this material and thickness, so its general values are used."),
                "Say so to the person: a programmer confirms the cutting values before it is cut (machine-tech shows what is used).",
            ));
        } else {
            out.push(Line::ok("job", "material", format!("{what}. {}.", t.table_label())));
        }
    }
    if job.parts.is_empty() && job.sheets.is_empty() {
        if job.tube_parts.is_empty() {
            out.push(Line::fix("job", "parts", Who::Agent, "The job has no parts.", "import-drawing (a drawing file) or add-shape (a built-in shape) adds them."));
        } else {
            out.push(Line::note("job", "parts", Who::Agent, format!("The job holds {} tube part kind(s) and no sheet parts: tube work isn't checked here.", job.tube_parts.len()), "tube-info has the tube parts' checks; tube-program reviews their programs."));
        }
        return out;
    }
    let pieces = super::ordered_pieces(&job.parts);
    let kinds = if job.tube_parts.is_empty() { String::new() } else { format!(" ({} tube part kind(s) aren't checked here: tube-info)", job.tube_parts.len()) };
    out.push(Line::ok("job", "parts", format!("{} part kind(s), {pieces} piece(s) ordered{kinds}.", job.parts.len())));
    if job.sheets.is_empty() {
        out.push(Line::fix("job", "nested", Who::Agent, "Nothing is on a sheet.", "nest puts the parts on sheets (the stock first); sheet-add and place put them by hand."));
        review_line(job, &mut out);
        return out;
    }
    let short = short_parts(job);
    if short.is_empty() {
        out.push(Line::ok("job", "nested", format!("Every ordered piece is on a sheet: {pieces} on {} sheet(s).", job.sheets.len())));
    } else {
        let (n, need) = pieces_short(job);
        let mut list: Vec<String> = short.iter().take(6).map(|(name, on, qty, big)| format!("{name} {on} of {qty}{}", if *big { " (larger than the sheet)" } else { "" })).collect();
        if short.len() > 6 {
            list.push(format!("and {} more", short.len() - 6));
        }
        let big = if short.iter().any(|s| s.3) { " A part larger than the sheet needs a larger sheet: set-sheet, or sheet-add a stock sheet that takes it." } else { "" };
        out.push(Line::fix(
            "job",
            "nested",
            Who::Agent,
            format!("{n} of {need} ordered piece(s) aren't on a sheet: {}.", list.join("; ")),
            format!("nest nests again every sheet it made (sheets added by hand stay); place puts a piece on a sheet by hand.{big} When the order is cut short on purpose, say so to the person instead."),
        ));
    }
    if job.stale {
        out.push(Line::note("job", "changed_since_nest", Who::Agent, "The parts or the sheet changed since the last nest.", "Look at the sheets (info, render) to see they are what is meant to be cut, or nest again."));
    }
    // Verify Machining on every sheet, as `verify` runs it.
    let plans = ctx.plans.plans(job);
    let mut bad = vec![];
    for (k, plan) in plans.iter().enumerate() {
        for i in super::verify_sheet(&job.parts, &job.sheets[k], &job.spec_at(k), plan, job.cuts(k), Some(job.spec.gap)) {
            bad.push(format!("sheet {}: {} ({})", k + 1, crate::v44::verify_message(i.code), i.text));
        }
    }
    if bad.is_empty() {
        out.push(Line::ok("job", "machining", format!("Verify Machining: {} sheet(s) correct.", job.sheets.len())));
    } else {
        let more = if bad.len() > 5 { format!(" … and {} more", bad.len() - 5) } else { String::new() };
        out.push(Line::fix("job", "machining", Who::Agent, format!("Verify Machining found {} problem(s): {}{more}.", bad.len(), bad.iter().take(5).cloned().collect::<Vec<_>>().join("; ")), "verify lists every one by sheet; fix the leads, the cut order or where the parts sit, then check again."));
    }
    if let Some(on) = on {
        programs_line(ctx, job, on, &mut out);
    }
    review_line(job, &mut out);
    out
}

/// AG15: every sheet's program written as the machine writes it and read
/// back for what it cuts and marks.
fn programs_line(ctx: &Ctx, job: &JobFile, on: &super::CallMachine, out: &mut Vec<Line>) {
    let all: Vec<usize> = (0..job.sheets.len()).collect();
    match super::ops::mark_check(job, ctx, &all, on) {
        Ok(mc) if mc.danger => out.push(Line::fix(
            "job",
            "programs",
            Who::Person,
            format!("The written program cuts where the job says it must not: {}.", mc.wrong.join(" · ")),
            "Do not export. Stop and tell the programmer (mark-check gives every finding); the job's contours are right, the program isn't.",
        )),
        Ok(mc) if !mc.wrong.is_empty() => out.push(Line::note(
            "job",
            "programs",
            Who::Person,
            format!("Every sheet's program can be written and nothing that must not be cut is cut, but the program differs from the job: {}.", mc.wrong.join(" · ")),
            "Say so to the programmer (mark-check gives every finding).",
        )),
        Ok(mc) => out.push(Line::ok("job", "programs", format!("Every sheet's program was written and read back: {} contour(s) cut, {} mark(s) made as marks, {} line(s) never machined; no mark is cut.", mc.cut, mc.marks, mc.never))),
        // A stop export has too: a cut line into a part, a pierce off the sheet.
        Err((false, e)) => out.push(Line::fix("job", "programs", Who::Agent, e, "export stops on the same. part-info and verify show where; move the lead-in or the cut line, or the part.")),
        // Written, but this machine's programs aren't read back for marks.
        Err((true, e)) => {
            let marks = job.sheets.iter().enumerate().any(|(s, sh)| super::markproof::sheet_lines(&job.parts, sh, &job.spec_at(s)).iter().any(|l| !matches!(l.must, super::markproof::Must::Cut)));
            if marks {
                out.push(Line::note("job", "programs", Who::Person, e, "The job has marks or lines that must not be cut, and nothing proves them in the program: say so to the programmer, who checks them on the screen."));
            } else {
                out.push(Line::ok("job", "programs", "Every sheet's program can be written. The job has no marks or uncut lines to prove."));
            }
        }
    }
}

/// AG10: a job an agent prepared waits for a programmer.
fn review_line(job: &JobFile, out: &mut Vec<Line>) {
    let Some(r) = &job.review else { return };
    let q = match r.questions.len() {
        0 => "no questions left for them".to_string(),
        1 => "1 question left for them".to_string(),
        n => format!("{n} questions left for them"),
    };
    out.push(Line::fix(
        "job",
        "review",
        Who::Person,
        format!("The job waits for a programmer's review, {q}."),
        "When nothing else is left to fix, tell the programmer it is ready for review: they open the job in the window and press Mark as reviewed. export, stock-book and saving it to the Library are refused until then.",
    ));
}

/// `ready`: the lines for this PC and, when one is open, the job.
pub fn run(ctx: &Ctx, job: Option<&JobFile>, a: &Args) -> Result<Outcome, String> {
    let named = a.str("machine");
    let k = match named.as_deref() {
        Some(w) => super::find_machine(&ctx.cfg, w)?,
        None => ctx.cfg.active_machine,
    };
    let mut lines = pc_lines(ctx, k, named.is_some(), job);
    if let Some(j) = job {
        // The machine's own technology while the job is looked at (AG4);
        // none when the machine can't write the job's programs.
        let can_write = !lines.iter().any(|l| l.check == "machine" && l.state == State::Fix);
        let on = match (can_write, ctx.cfg.machines.get(k)) {
            (true, Some(m)) => Some(super::CallMachine::of(ctx, named.as_deref(), m.kind)?),
            _ => None,
        };
        lines.extend(job_lines(ctx, j, on.as_ref()));
    }
    let verdict = Verdict::of(&lines);
    let count = |s: State, w: Option<Who>| lines.iter().filter(|l| l.state == s && (w.is_none() || l.who == w)).count();
    let (mine, theirs, notes) = (count(State::Fix, Some(Who::Agent)), count(State::Fix, Some(Who::Person)), count(State::Note, None));
    let what = match job {
        Some(j) => format!("job '{}' on this PC", j.name),
        None => "this PC (no job is open: give job= to check one)".to_string(),
    };
    let review_only = theirs > 0 && lines.iter().filter(|l| l.state == State::Fix).all(|l| l.check == "review");
    let head = match verdict {
        Verdict::Ready if job.is_some() => format!("READY: {what}. Nothing is left to fix."),
        Verdict::Ready => format!("READY: {what}."),
        Verdict::Fix => format!("NOT READY: {what}. {mine} thing(s) for you to fix{}.", if theirs > 0 { format!(", {theirs} for a person") } else { String::new() }),
        Verdict::Person if review_only => format!("READY FOR REVIEW: {what}. Your part is done; a programmer reviews it before anything is written."),
        Verdict::Person => format!("NOT READY: {what}. Nothing is left for you to fix, but {theirs} thing(s) need a person."),
    };
    let next = match verdict {
        Verdict::Fix => lines.iter().find(|l| l.state == State::Fix && l.who == Some(Who::Agent)).map(|l| format!("{} {}", l.says, l.fix)).unwrap_or_default(),
        Verdict::Person if review_only => "Tell the programmer the job is ready for review, with your questions and the notes below. Don't export: it is refused until they press Mark as reviewed.".to_string(),
        Verdict::Person => "Stop and tell the person what the lines marked person say. Don't work around them: nothing an agent does makes them right.".to_string(),
        Verdict::Ready => match job {
            Some(j) => {
                let book = if !j.booked && crate::library::usable(&ctx.library_dir).is_ok() { " stock-book mode=book then takes its sheets out of stock, when the job is released." } else { "" };
                format!("export writes the programs (never to the machine itself).{book}")
            }
            None => "Make or open a job (new, import-program, work-order-open), then ready job=… checks it.".to_string(),
        },
    };
    // The lines themselves are in `checks`: the message is the verdict.
    let pass_on = match notes {
        0 => String::new(),
        n => format!(" {n} note(s) to pass on to the person with your result."),
    };
    let msg = format!("{head}{pass_on} Next: {next}");
    let data = json!({
        "verdict": verdict.key(), "ready": verdict == Verdict::Ready, "ready_for_review": review_only,
        "to_fix": mine, "for_a_person": theirs, "notes": notes,
        "checks": lines.iter().map(Line::json).collect::<Vec<_>>(),
        "next": next,
    });
    Ok(Outcome::read(msg, data))
}
