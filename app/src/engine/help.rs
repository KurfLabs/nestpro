//! `help` (AG21): what an agent reads when it needs more than a tool's short
//! description. The MCP tool list carries each operation's short form
//! (`brief`); the whole text and the step-by-step topics are here, asked for
//! when needed, so they aren't loaded by every agent before it starts.

use super::ops::{self, Args, Kind, Op, Outcome};
use serde_json::Value;

/// The longest short description (characters). Longer help is cut to its
/// first whole sentences, or has its own short form in `BRIEFS`.
pub const BRIEF_MAX: usize = 300;

/// Short forms written by hand, for operations whose help doesn't start
/// with a sentence or two that say what the operation is for.
pub const BRIEFS: &[(&str, &str)] = &[
    ("work-orders", "List the planner's work orders in the shop's order system that this shop cuts, each step with its machine, its materials and whether a nest is stored on it, and the jobs missing from its lists (missing)."),
    ("spread", "Spread placed parts apart evenly (from their middle, or toward one side) or pull them together; every gap between their columns and rows changes by the same distance, stopping at the margin or the part gap."),
    ("info", "Job report: the sheet (size, material, thickness, gas), what nest will nest on (the stock or the job's sheet size, and why), every part (ordered, nested, missing), every sheet (usage, cut length, time, remnant) and warnings. sheet=N also lists the parts placed on that sheet."),
    ("import-program", "Open machine programs as a new editable job: a ByStar Fiber laser job (.bvc) or a BLM LC5 program set (.zip, its .XML, or a Lantek .nxp), with its parts, where they sit, the sheet, material and thickness. Each part keeps its leads and cut order as the programs had them."),
    ("work-order", "The open job's work order and review. mode=status (default): whether it waits for a programmer's review, the questions left, every part with its orders and papers, what isn't nested, and what to do next. mode=ask leaves the programmer a question about a part or contours; mode=unask takes one back."),
    ("mark-check", "The mark check: write each nested sheet's program as the machine's post writes it, read it back, and prove that no mark, bend line or uncut line has a cut along it and that every mark is made as a mark. safe=false means the program cuts something it must not."),
    ("import-drawing", "Import part drawings as parts: DXF, DWG, Lantek MEC, IGES, PDF, ESSI, DSTV (NC1) or GEO. Every layer is cut unless layers= says otherwise (look with drawing-layers first); open lines are kept but never cut. contours= sets contours to mark, no-cut and so on as the part comes in."),
    ("resize", "Make holes, or any closed contour of a part, bigger or smaller: a new diameter=, a change= in size (a hole 0.020 in over is change=0.508) or an offset= on every side, in mm. same=true takes every contour of the same shape too. Refused when it would run into another cut."),
    ("break-elements", "Change a part's own drawing by picking its lines, arcs and circles at points (\"x,y\" in part mm): break splits an element, cut trims what runs past another element, join makes a corner of two, bridge cuts a strip between two. An edit that would open the outline or split the part is refused."),
    ("part-info", "A part's geometry and technology: size, area, cut length, every contour (numbered, with its box on the part, its state: cut, mark, no-cut, bend-line or leave-out, its cut quality and its place in the cut order), every element (numbered, for lead-at and joint-at), texts, and Verify Part results."),
    ("contour-tech", "Set contours of an imported part (numbers from part-info) to cut, mark, no-cut, bend-line or leave-out, and/or give cut contours a cut quality by hand (1-12, or auto). same=true also sets every contour of the same shape. The outline is always cut; a mark has no pierce and no lead-in."),
    ("library", "The Library of saved jobs and parts: list it, open a library job into this job file, add a library part to the job, save parts or the job into it, or delete one. Saving a job books its sheets and remnants against the stock. Saving over someone else's newer save, or a job in use, is refused."),
    ("tube-bench", "Compare saved LT8 parts against their main and companion programs. Check coverage, redraws and settings without changing the originals."),
    ("tube-info", "The job's tube parts: each one's section, length, quantity, material, end cuts and features, the problems with where its features are (with what to do), and its cutting run, cut by cut, with lengths and times."),
    ("nest", "Nest all sheet parts (Do All): on the job's sheet list first, then the stock's sheets and remnants for the job's material and thickness, then the job's own sheet size. Sheets added by hand stay as they are; every other sheet is nested again, and its cut lines and hand-picked cut order go."),
    ("sheet-list", "The sheets the job has to nest on, with how many of each: sizes of its own, stock sheets, remnants or drops. nest fills them first, then goes on as the Do All options say. Modes: list, add, remove, qty, move, clear, from_added (sheets added by hand become counts on the list)."),
    ("leads", "Lead-ins for parts: auto (placed by contour class: round, rectangular or other part or hole), machine (lengths and position from the machine's technology file), or delete. on=holes or on=outline changes those cuts alone."),
    ("machine-tech", "Which material and thickness section of the machine's technology file applies to the job (or to another material, thickness or gas) and the values it gives: lead and joint tables, pierce radius, kerf, part gap and margins, cutting speeds, pierce times, and the 12 cut qualities."),
    ("qualities", "What each of the machine's 12 cut qualities means for the job's sheet: its name, the shop's note on what it is for, its speed and pierce mode, which contour sizes Auto cuts at it, and which one marks. Read it before choosing a quality with contour-tech, tech-set or cut-tech."),
    ("cut-order", "Manual cutting order on a sheet: pick the contour nearest x,y to cut first from there, take whole placed parts in the order given (or along a sweep, or inside a box), undo the last pick, or clear them all (the automatic order)."),
    ("remnant", "Cut off a sheet's remnant: auto (the automatic remnant line, or the shop's standard drops when they are on), drops (list the ways the leftover can be cut into standard drops; layout=N cuts one), exact (stepped around the parts), or a line at x= or y=. New remnant lines replace the old ones."),
    ("program", "A sheet's CNC program as the machine's post writes it (G-code, an LC5 set, a ByStar Fiber cut program or an OMAX path file), returned as text and written to a file with out=. A whole program is long: mark-check and ready read it back for you. machine= writes it for another machine."),
    ("export", "Write every sheet's program and a parts report into the machine's programs folder (never to the machine). Refused while the job waits for a programmer's review. Run ready first: export writes what is on the sheets, even when ordered parts aren't. machine= and machines= write for other machines."),
    ("stock", "The shop's sheet stock, shared with the window: list sheets and remnants (with who changed each last), create a sheet, add or remove quantity, lock or unlock, edit, delete, or read the Do All and Sheet Remnants options (rules). Every change is recorded as this PC's user, marked (agent)."),
    ("material", "The material list, the same on every PC that shares the Library: list every material (number, name, other names, standard, weight, name in programs), add one from a standard of the catalogue or a blank one, edit one, or delete one (refused while something uses it)."),
    ("library-check", "The two-PC Library check, run on two or more PCs at once before sharing one Library folder: saves made-up DEMO-CHECK jobs, parts and stock changes in a test folder in a loop, checks that everything every run saved is present and whole, and reports PASS or FAIL. A real Library is refused."),
    ("job-folders", "The Library's job folders, the same on every PC that shares the Library: list the tree with every job's folder and stage, move jobs between WIP and Saved (stage), make, rename or delete a folder, or move a saved job or a folder into another folder."),
    ("part-folders", "The Library's part folders, the same on every PC that shares the Library: list the tree with every library part's folder, make, rename or delete a folder, or move a library part or a folder into another folder."),
    ("render", "Draw a sheet (parts, numbers, cut path, leads, joints, cut lines) or one part (numbered elements, leads, joints) to PNG or SVG; or a tube part (tube=) as a solid, or with its faces laid out flat (view=unrolled). The MCP answer carries the picture."),
    ("shop", "The shop this PC's Library belongs to: its name, folder and admin PC, every PC in it with its version and when it was last seen, the shop version and updates (mode=updates) and its backups (mode=backup takes one). Changing the admin PC, updates and restoring a backup stay a person's, in the window."),
    ("setup", "Set this PC up for a shop: join=<folder> joins the shop in that folder after checking that it can be reached, holds a Library and a shop file and can be written to; start=<folder> name=<name> starts a shop in a Library folder. Every check is in the answer; a refusal changes nothing."),
    ("app-folders", "Every folder the program keeps for this PC's set-up (in the Library, on this PC, and where each machine's programs go): what each holds, when it is made and whether it is there now; and each machine's post files and where each is. Read-only."),
    ("feedback", "Feedback notes from the people who use the program. mode=send saves a note (kind problem, idea or question, and the text; attach_job= adds a job file) in the Library's Feedback folder and gives a link a person may use to post it publicly; mode=list gives the notes, newest first."),
    ("machines", "The machines in Settings (read-only): what each does (laser, plasma, punch…), its post, post files, gas, programs folder and sheet and hole order, and the active machine's technology values with where each comes from. Machines are changed in Settings → Machines, not by agents."),
    ("machine-switches", "A ByStar Fiber laser's post: every switch with its value, its default, where the value comes from and whether programs follow it yet, the post files, tolerance and program unit. With set, mode, pierce, ps1, cf1 or unit it changes them and saves the settings."),
    ("posts", "The posts this version has (how a machine's programs are written: G-code, BLM LC5, OMAX waterjet, ByStar Fiber laser), read-only: each one's key, name, whether it is on, the machines that use it and the files it needs. Posts are turned on or off in Settings → Posts."),
];

/// The first whole sentences of `text` that fit in `max` characters; None
/// when `text` is short enough as it is, or doesn't start with a sentence
/// that fits. A sentence ends at a full stop outside brackets that a
/// capital, a quote or a code mark follows ("e.g." and "i.e." don't end one).
fn first_sentences(text: &str, max: usize) -> Option<&str> {
    if text.chars().count() <= max {
        return None;
    }
    let (mut depth, mut keep) = (0usize, None);
    let mut it = text.char_indices().enumerate().peekable();
    while let Some((n, (i, c))) = it.next() {
        if n >= max {
            break;
        }
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            '.' if depth == 0 => {
                let rest = &text[i + 1..];
                let mut after = rest.chars();
                let ends = after.next() == Some(' ') && after.next().is_some_and(|x| x.is_uppercase() || x == '`' || x == '"');
                if ends && !text[..i].ends_with("e.g") && !text[..i].ends_with("i.e") {
                    keep = Some(i + 1);
                }
            }
            _ => {}
        }
    }
    keep.map(|k| &text[..k])
}

/// An operation's short description for the tool list: its own in `BRIEFS`,
/// else its help when that is short, else the help's first sentences. None
/// when the help is long and neither gives a short form (a test refuses it).
pub fn brief_of(op: &Op) -> Option<&'static str> {
    if let Some((_, b)) = BRIEFS.iter().find(|(n, _)| *n == op.name) {
        return Some(b);
    }
    if op.help.chars().count() <= BRIEF_MAX {
        return Some(op.help);
    }
    first_sentences(op.help, BRIEF_MAX)
}

/// What the MCP tool list says of an operation (AG21): the short form, and
/// where the rest is when there is more.
pub fn tool_description(op: &Op) -> String {
    match brief_of(op) {
        Some(b) if b == op.help => b.to_string(),
        Some(b) => format!("{b} More: help operation={}.", op.name),
        None => op.help.to_string(),
    }
}

/// A step-by-step topic: its name, what it is about, and the text.
pub struct Topic {
    pub name: &'static str,
    pub about: &'static str,
    pub text: &'static str,
}

pub const TOPICS: &[Topic] = &[
    Topic {
        name: "rules",
        about: "What holds for every call, and what only a person does",
        text: "\
Rules for every call
- Every job operation takes job (the .snjob file's path); after the first call it may be left out. Every change is saved to the job file at once; undo steps back.
- Numbers are from 1: parts, sheets, placed parts (#), contours, elements. Lengths are mm, X along the sheet's length, Y up.
- A refusal changes nothing and says what to do instead. When it names a place in the window (Settings → …, Mark as reviewed) or the network, only a person can fix it: stop and tell them. Don't work around it.
- An answer's next says what is left on a sheet job. ready lists everything left on this PC and in the job, and for each who fixes it: you (with the operation) or a person.
- verify checks the machining of what is on the sheets. It doesn't know what was ordered: a job is done when ready says so, not when verify passes.
- Nothing is ever sent to a machine: export writes program files into a folder. Settings are a person's, in the window (the one exception: machine-switches).
- A job you opened from a work order, or left a question on, waits for a programmer's review: export, stock-book and saving to the Library are refused until they press Mark as reviewed in the window. That is the end of your part, not something to get round.
- Say what you did in shop terms (sheets, parts, remnants, marks), with every note ready gave and every question you left.",
    },
    Topic {
        name: "sheet-job",
        about: "A sheet job from drawings to programs, step by step",
        text: "\
A sheet job, step by step
1. The job: new (job file path, sheet size, material, thickness), or give an existing job's path. An order from another system comes in with import-xml (one job file per material and thickness); machine programs come back into a job with import-program.
2. Parts: import-drawing (DXF, DWG, MEC, IGES, PDF, ESSI, DSTV, GEO; look at drawing-layers first when a drawing has several layers) and add-shape; edit-part sets quantities. part-info lists a part's contours; contour-tech sets what is cut, marked or left alone.
3. Sheets: stock mode=list shows the sheets and remnants on the rack. nest takes them in the stock's order (remnants first) and uses the job's own sheet size when none are stocked; sheet-add and sheet-change pick a sheet by hand. Then look: info (usage, missing parts, which stock sheet each is) and render (a picture). Fix by hand with place, move, rotate, unplace, compact.
4. Technology: leads (machine or auto), joints, loops, cut-tech, tech-set, text; one element with part-info and lead-at or joint-at; one lead that came out wrong with lead-edit.
5. Machining: cut-order (a manual order, when needed), remnant to keep the leftover, verify until every sheet is correct.
6. ready: everything ordered on a sheet, the machining, the written programs read back (no mark cut), and this PC's machine and folders. Fix what it gives you; pass on what it gives a person.
7. export writes all sheet programs; program reads one sheet's. stock-book mode=book takes the job's sheets out of stock and stores its remnants, when the job is released.",
    },
    Topic {
        name: "work-order",
        about: "Programming a planner's work order, and leaving it for review",
        text: "\
A planner's work order
1. work-orders lists the work orders this shop cuts (practice=true: twelve made-up ones with known answers, no order system needed).
2. work-order-open makes one job file per material and fetches every part's drawing, print, model and order notes into the papers folder. Each job waits for a programmer's review from the start.
3. For each part: read its print and its orders' notes, list its contours with part-info and set each with contour-tech. A closed shape inside a part is cut unless you set it otherwise, so prove each one from the print or the model; the layer it was drawn on proves nothing. What you can't prove you leave as it is and record with work-order mode=ask.
4. Marking the order asks for (part number, purchase order): text, clear of holes and bend lines, where the print shows it.
5. nest, technology, verify, as for any sheet job (help topic=sheet-job).
6. mark-check and ready: no mark may be cut in the written program. work-order mode=status says what is left.
7. Stop at READY FOR REVIEW and tell the programmer, with your questions. They open the job in the window and press Mark as reviewed; only then do export and stock-book work.",
    },
    Topic {
        name: "marks",
        about: "Cut, mark (etch), bend line: proving a part is machined as the customer's drawing says",
        text: "\
Cut or mark
- Every contour of a part has a state: cut, mark (etched on the surface), no-cut, bend-line or leave-out. part-info lists them; contour-tech sets them; import-drawing layers= and contours= set them as the part comes in.
- A wrong state is the costly mistake: an etch line cut through scraps the part. Never guess one. The print decides, not the layer or colour a line was drawn on.
- check-part (part, drawing = the customer's DXF, roles = which layers or colours are cut, etch or ignore) lays the customer's drawing over the part and answers failed, unproven or clean, with each finding and what to do next.
- mark-check reads the written program back and proves that nothing marked, bent or left uncut has a cut along it. Run it after verify; ready runs it too.
- A contour you can't prove: leave it as it came in and record a question with work-order mode=ask. The job then waits for a programmer.",
    },
    Topic {
        name: "tube",
        about: "Tube parts: adding, features, bars, offline review",
        text: "\
Tube work
- info says what a job holds: sheet parts and tube parts are counted apart.
- tube-add adds a tube part; tube-feature and tube-end put holes, slots and end cuts on it (tube-feature-change, tube-feature-remove and tube-order change them); tube-info lists every part with its checks and its cutting run; render tube= draws it.
- For one STEP solid, review tube-step first. For tube-import-step use the same orientation and material, with expect set to the reviewed source_sha256.
- tube-stock lists counted bars. Use tube-nest with inventory=true to plan from them. tube-bars shows the layout. Only tube-receive, tube-count and tube-issue change bar stock.
- tube-program reviews a part or nested bars offline. tube-lt8 and tube-import-bpf are disabled because they can mirror a part. tube-bpf compares saved main and companion outputs. tube-bpx checks a saved bar layout. Only sheet jobs can export machine programs.
- ready and the next step in answers are about sheet work; tube-info has the tube parts' checks.",
    },
    Topic {
        name: "set-up",
        about: "What this PC needs before a job can be programmed, and who sets it",
        text: "\
What this PC needs
ready lists these for this PC, and says which are missing.
- A Library: the folder that holds the sheet stock, the saved jobs and parts and the material list (in a shop, the shop's folder on the server). Without one nest uses the job's own sheet size and nothing is booked. A person makes or picks it in Settings → Folders; setup join= joins a shop's.
- A machine: Settings → Machines says what each does (laser, plasma, waterjet…), which post writes its programs, its post and technology files, its gas and where its programs go. machines, posts and app-folders show them; a person changes them. A machine with no files writes programs with the program's built-in values: right for a trial, not for a machine that cuts.
- The machine's technology for the job's material, thickness and gas: machine-tech shows which section of the machine's table applies and what it gives.
- The programs folder: where export writes. It is never the machine itself.
- The order system (Settings → ERP / MES) and its API token: only for work-orders and work-order-open. A job from drawings and the practice work orders don't need it.
What only a person does, in the window: every setting, connecting an agent, making a Library, ending a review (Mark as reviewed), installing an update, restoring a backup.",
    },
];

/// One operation's whole help: what it does and every option.
pub fn op_help(op: &Op) -> String {
    let job = if op.job_optional() {
        " [job.snjob]"
    } else if op.kind == Kind::Global {
        ""
    } else {
        " <job.snjob>"
    };
    let mut s = format!("nestpro {}{job} [options]\n\n{}\n", op.name, op.help);
    if !op.args.is_empty() {
        s.push_str("\nOPTIONS\n");
        for a in op.args {
            let choices = if a.choices.is_empty() { String::new() } else { format!(" [{}]", a.choices.join("|")) };
            s.push_str(&format!("  --{:<14} {}{}{} — {}\n", a.name, a.ty.label(), choices, if a.required { ", required" } else { "" }, a.help));
        }
    }
    s
}

/// Every operation by group, with a line each: the start of its short
/// description, up to the first full stop or `LINE_MAX` characters.
pub fn op_list() -> String {
    const LINE_MAX: usize = 110;
    let mut s = String::from("OPERATIONS\n");
    let mut group = "";
    for o in ops::OPS {
        if o.group != group {
            group = o.group;
            s.push_str(&format!("  {group}\n"));
        }
        let text = brief_of(o).unwrap_or(o.help);
        let first = text.split(". ").next().unwrap_or(text).trim_end_matches('.');
        let line = if first.chars().count() > LINE_MAX { format!("{}…", first.chars().take(LINE_MAX).collect::<String>().trim_end()) } else { first.to_string() };
        s.push_str(&format!("    {:<16} {line}\n", o.name));
    }
    s
}

fn topic_list() -> String {
    let mut s = String::from("TOPICS (help topic=<name>)\n");
    for t in TOPICS {
        s.push_str(&format!("    {:<16} {}\n", t.name, t.about));
    }
    s
}

/// `help`: a topic, one operation's whole help, or the list of both.
pub fn run(a: &Args) -> Result<Outcome, String> {
    let named = |v: Option<String>| v.map(|s| s.trim().to_lowercase().replace('_', "-")).filter(|s| !s.is_empty());
    let (topic, op) = (named(a.str("topic")), named(a.str("operation")));
    if topic.is_some() && op.is_some() {
        return Err("Give a topic or an operation, not both.".into());
    }
    let topics = || TOPICS.iter().map(|t| t.name).collect::<Vec<_>>().join(", ");
    let text = match (topic, op) {
        (Some(t), _) => match TOPICS.iter().find(|x| x.name == t) {
            Some(x) => x.text.to_string(),
            // An operation's name given as a topic is that operation's help.
            None => match ops::find(&t) {
                Some(o) => op_help(o),
                None => return Err(format!("There is no help topic '{t}'. The topics: {}. For an operation: help operation=<name> (help alone lists them).", topics())),
            },
        },
        (None, Some(o)) => match ops::find(&o) {
            Some(o) => op_help(o),
            None => return Err(format!("There is no operation '{o}'. help alone lists every operation; the topics: {}.", topics())),
        },
        (None, None) => format!("{}\n{}\nOne operation's whole help and every option: help operation=<name>.", topic_list(), op_list()),
    };
    Ok(Outcome::read(text, Value::Null))
}
