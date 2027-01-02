//! Every operation an agent (or a script) can run on a job — the registry the
//! command line and the MCP tools are built from. Numbers an agent sees are
//! 1-based like on screen: part 1, sheet 1, item #1 on a sheet, element 1.
//!
//! Keeping up with the GUI: `GUI_MAP` names, for every ribbon command
//! (its label written out or built at run time), every combo box that
//! changes the job, and every button, menu entry, pick or tick box with a
//! written label, the
//! operation that does the same here (or why it has none). The tests
//! `every_ribbon_command_is_mapped` and `every_panel_control_is_mapped` fail
//! when one is added without an entry, so a new GUI feature can't silently
//! skip the agents; `every_operation_is_tested_like_an_agent_calls_it` (in
//! tests.rs) fails when an operation has no test.

use super::selection::{Take, Window};
use super::tube::{self, V3};
use super::*;
use crate::nest::{CutQuality, JointType, LeadType, ListSheet, TextKind};
use serde_json::{json, Map, Value};

/// Refuse with `why` (returned as the error) when `cond` holds.
macro_rules! refuse_if {
    ($cond:expr, $why:expr) => {
        if $cond {
            return Err($why.into());
        }
    };
}
pub(crate) use refuse_if;

/// What kind of value an argument takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ty {
    Str,
    Num,
    Int,
    Bool,
    /// Parts: "all", a number (1-based), a name, or a list of them.
    Parts,
    /// Points "x,y;x,y;…" in mm (or a JSON list of [x, y]).
    Points,
    /// A file or folder.
    Path,
}

impl Ty {
    pub fn label(self) -> &'static str {
        match self {
            Ty::Str => "text",
            Ty::Num => "number",
            Ty::Int => "integer",
            Ty::Bool => "true/false",
            Ty::Parts => "parts",
            Ty::Points => "points",
            Ty::Path => "path",
        }
    }
}

pub struct Arg {
    pub name: &'static str,
    pub ty: Ty,
    pub required: bool,
    pub help: &'static str,
    /// Allowed values (empty = any).
    pub choices: &'static [&'static str],
}

const fn a(name: &'static str, ty: Ty, help: &'static str) -> Arg {
    Arg { name, ty, required: false, help, choices: &[] }
}
const fn r(name: &'static str, ty: Ty, help: &'static str) -> Arg {
    Arg { name, ty, required: true, help, choices: &[] }
}
const fn c(name: &'static str, choices: &'static [&'static str], help: &'static str) -> Arg {
    Arg { name, ty: Ty::Str, required: false, help, choices }
}

/// How an operation uses the job.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Reads the job, changes nothing.
    Read,
    /// Changes the job (saved afterwards).
    Write,
    /// Makes a new job file.
    Create,
    /// Doesn't need a job.
    Global,
}

pub struct Op {
    pub name: &'static str,
    pub group: &'static str,
    pub kind: Kind,
    pub help: &'static str,
    pub args: &'static [Arg],
}

impl Op {
    /// Changes a file: the job, the sheet stock (`stock`), the material list
    /// (`material`), the Library's job or part folders (`job-folders`,
    /// `part-folders`), a test Library folder (`library-check`), the
    /// shop's files (`shop` records this PC in it, `setup` starts one), a
    /// feedback note (`feedback`), new job files (`work-order-open`,
    /// `import-xml`), or files for the machine or another program (`export`,
    /// `program` with `out`, `export-part-dxf`). AG13: an agent's client
    /// that lets read-only tools run unasked never writes a program so.
    pub fn writes(&self) -> bool {
        matches!(self.kind, Kind::Write | Kind::Create) || matches!(self.name, "stock" | "material" | "library-check" | "job-folders" | "part-folders" | "shop" | "setup" | "feedback" | "work-order-open" | "import-xml" | "export" | "program" | "export-part-dxf" | "machine-switches")
    }

    /// Works on the job that is open or named, and without one (`ready`
    /// then looks at this PC alone).
    pub fn job_optional(&self) -> bool {
        self.name == "ready"
    }

    /// MCP tool name (underscores).
    pub fn tool_name(&self) -> String {
        self.name.replace('-', "_")
    }

    /// JSON schema of the arguments (MCP `inputSchema`).
    pub fn schema(&self) -> Value {
        let mut props = Map::new();
        let mut req = vec![];
        for x in self.args {
            let mut p = Map::new();
            let ty = match x.ty {
                Ty::Num => json!("number"),
                Ty::Int => json!("integer"),
                Ty::Bool => json!("boolean"),
                Ty::Parts => json!(["string", "integer", "array"]),
                Ty::Points => json!(["string", "array"]),
                Ty::Str | Ty::Path => json!("string"),
            };
            p.insert("type".into(), ty);
            p.insert("description".into(), json!(x.help));
            if !x.choices.is_empty() {
                p.insert("enum".into(), json!(x.choices));
            }
            props.insert(x.name.into(), Value::Object(p));
            if x.required {
                req.push(x.name);
            }
        }
        json!({ "type": "object", "properties": props, "required": req })
    }
}

const PARTS: Arg = a("parts", Ty::Parts, "Which parts: \"all\" (default), a part number from 1, a name, or a list (\"1,3\" or [1,\"Plate\"])");
const PART: Arg = r("part", Ty::Parts, "The part: its number (from 1) or its name");
const SHEET: Arg = a("sheet", Ty::Int, "Sheet number, from 1 (default 1)");
/// AG4: the machine one call writes for; settings are never changed.
const MACHINE: Arg = a("machine", Ty::Str, "Which machine in Settings to write for, this call only: its number as `machines` lists it (from 1) or its name, any case (default the active machine). It must do what the job is set for (set-sheet machine=…)");
const ITEM: Arg = r("item", Ty::Int, "The placed part's number on the sheet (#1, #2… as in info/render)");
const ITEM_ONE: Arg = a("item", Ty::Int, "One placed part's number on the sheet (#1, #2… as in info/render); or use items");
const ITEMS: Arg = a("items", Ty::Str, "Several placed parts that go together, e.g. \"1,3,5\" or \"2-4\" (or use item)");
const SHAPES: &[&str] = &["rectangle", "plate-hole", "strip", "l-bracket", "disc", "flange", "gusset", "slotted-plate"];
const MACHINES: &[&str] = &["laser", "plasma", "oxyfuel", "waterjet", "laserpunch", "punch"];
const LEADS: &[&str] = &["machine", "perpendicular", "line", "arc", "line-arc", "corner"];
const JOINTS: &[&str] = &["gap", "leads", "leads-inclined", "corner"];
const QUALITIES: &[&str] = &["auto", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"];
const CUT_QUALITIES: &[&str] = &["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"];
const TEXTS: &[&str] = &["mark", "special", "note"];
const CONTOUR_STATES: &[&str] = &["cut", "mark", "no-cut", "bend-line", "leave-out"];
const GRAIN_LOCKS: &[&str] = &["free", "grain", "fixed"];
const LT8_PRESET: Arg = a("preset", Ty::Str, "Saved name from tube-presets instead of settings and machine. Study options and grade can override saved choices for one run.");
const LT8_PRESET_REV: Arg = a("preset_revision", Ty::Str, "With preset, require this revision from tube-presets.");
const LT8_NOZZLE: Arg = a("nozzle", Ty::Int, "Nozzle code from tube-target tools.nozzles, including zero. Omit for automatic. Applies to the study and its trim.");
const LT8_EXTENSION: Arg = a("extension", Ty::Int, "Focal extension code from tube-target tools.extensions. Omit for automatic. Use the code, not the length or head number.");
const LT8_SETTINGS_CHECK: Arg = a("settings_check", Ty::Bool, "Require complete versioned LT8 settings for each part including tool lengths and needed trim values. Reject a substitute nozzle.");
const LT8_EXPECT_SETTINGS: Arg = a("expect_settings", Ty::Str, "Require the settings_sha256 fingerprint reviewed with tube-target.");
const LT8_HEAD_CHECK: Arg = c("head_check", &["report","require"], "Estimate head clearance to the uncut section along each prepared cut, including trim. Require stops at or within the margin. Includes paths. Excludes transfers and chucks.");
const LT8_HEAD_MARGIN: Arg = a("head_margin", Ty::Num, "Required gap in mm, default 0. Supplying a margin or a profile requests a head report.");
const LT8_HEAD_APPROACH: Arg = a("head_approach", Ty::Bool, "Also screen estimated approach stations and height samples. The first arrival and the actual controller path remain unknown. Default false.");
const LT8_HEAD_PROFILE: Arg = a("head_profile", Ty::Str, "Measured height:radius pairs in mm, nearest first, comma separated. Include stand-off in heights. Omit to estimate only the listed target body, excluding the nozzle.");
const LT8_CONTROLLER_KERF: Arg = a("controller_kerf", Ty::Bool, "Request controller compensation toward the waste for untabbed openings (default true). No drawing offset. Check kerf_side in the trace for the posted code.");
const LT8_LEAD_LIMIT: Arg = a("lead_limit", Ty::Num, "Limit the lead length in the drawing plane to at least 0.01 mm. Checks arc length along the curve. Omit for a wall-based estimate on automatic leads.");
const LT8_SHORT: Arg = a("short", Ty::Num, "Below this opening perimeter in mm select speed level 1. Give medium as well or omit both for estimates. Also applies to mark lengths.");
const LT8_MEDIUM: Arg = a("medium", Ty::Num, "Through this perimeter in mm select level 2, above it level 3. Must exceed short. Ends, scrap splits and stock trims have separate rules.");
const LT8_RAPID_CUT: Arg = c("rapid_cut", &["auto","off","mark","cut","both"], "Small head angle changes within runs. Requires an enabled LT8 target. Default auto follows the target and wall thickness");
const LT8_MARK_GAS: Arg = a("mark_gas", Ty::Str, "Marking row. auto estimates nitrogen for AISI, otherwise standard. Or choose standard (28) or nitrogen (29).");
const TUBE: Arg = r("part", Ty::Str, "The tube part: its number (from 1, as tube-info lists them) or its name");
const SIZE_NAME: Arg = r("size", Ty::Str, "Saved size name");
const SIZE_REVISION: Arg = a("size_revision", Ty::Str, "With size, require this revision from tube-sizes");
const SIZE_REPLACE: Arg = a("replace", Ty::Str, "For replacement only, current revision from tube-sizes");
const SIZE_GRADES: Arg = a("also_materials", Ty::Str, "Additional allowed material names or numbers separated by semicolons");
const SIZE_BAR: Arg = a("bar_length", Ty::Num, "Usual full bar length in mm, for receipts only");
const SAVED_SIZE: Arg = a("size", Ty::Str, "Use a named size from tube-sizes instead of section dimensions. Its first material is the default. Give material to choose another listed grade.");
const TUBE_SECTIONS: &[&str] = &["round", "square", "rectangular", "flat-oval", "angle", "angle-mirrored", "channel", "c-channel", "c-channel-mirrored"];
const TUBE_FEATURES: &[&str] = &["hole", "slot", "rectangle", "mark", "contour"];
const TUBE_FACES: &[&str] = &["top", "side", "bottom", "other-side"];

const TUBE_DXF_ARGS: &[Arg] = &[
    TUBE, r("file", Ty::Path, "ASCII DXF drawing with the features for one face in model space"),
    a("layers", Ty::Str, "Layer roles separated by commas, e.g. HOLES=cut,ETCH=mark,BORDER=ignore. List defaults with tube-dxf."),
    c("units", &["mm", "inch"], "Fallback for a drawing without declared units (default mm)"),
    c("face", TUBE_FACES, "Flat to work on, or cardinal position on round stock"),
    a("around", Ty::Num, "Position in degrees on round stock, in place of face"),
    a("projected", Ty::Bool, "Project onto a round tube in one direction (default wraps the pattern)"),
    a("along", Ty::Num, "Position of the pattern reference from the start in mm"),
    a("across", Ty::Num, "Reference offset from the face centre in mm (default 0, must be 0 for wrap)"),
    c("origin", &["center","drawing"], "Use the centre of the selected paths (default) or drawing zero"),
    a("angle", Ty::Num, "Rotate the whole pattern from Along toward Across, −360 to 360 degrees"),
    a("mirror", Ty::Bool, "Reflect the pattern across its length axis before rotation"),
    a("expect", Ty::Str, "Refuse if the source_sha256 from tube-dxf differs"),
    a("expect_review", Ty::Str, "Refuse if the review_sha256 for the drawing, part, layer choices and placement differs"),
];

pub static OPS: &[Op] = &[
    // --- job ---
    Op { name: "new", group: "Job", kind: Kind::Create, help: "Make a new, empty job file with its sheet (size, material, thickness, gas).", args: &[
        a("name", Ty::Str, "Job name (default: the file name)"), a("week", Ty::Str, "Folder/week the job belongs to"),
        a("w", Ty::Num, "Sheet length X, mm (default 2000)"), a("h", Ty::Num, "Sheet width Y, mm (default 1000)"),
        a("material", Ty::Str, "Material name or number (see catalog), default mild steel"), a("thickness", Ty::Num, "Thickness, mm (default 3)"),
        a("gas", Ty::Str, "Gas the job is cut with: its name or number (1 Nitrogen, 2 Air, 3 Oxygen, 4 Argon, 5 Water); default the machine's (Settings → Machines)"),
        a("margin", Ty::Num, "Sheet margin, mm (default 5)"), a("gap", Ty::Num, "Gap between parts, mm (default 5)"),
        a("level", Ty::Int, "Automatic nesting level 1-5 (default 3)"), c("machine", MACHINES, "Machine type (default laser)"),
        a("force", Ty::Bool, "Overwrite an existing file"),
    ] },
    Op { name: "info", group: "Job", kind: Kind::Read, help: "Job report: work (Sheet, Tube, Sheet + Tube or Empty with separate design and piece counts; tube-info gives tube details). Sheet work: sheet, what nest will nest on (nest_on: the stock first, with its sheets and remnants for the job, or the job's sheet size, and why; stock_thicknesses: every thickness of the job's material in stock, in mm, with its sheets and remnants; near_stock: when none is in stock at the job's thickness, a stocked one within 2 %, e.g. 11 ga for 3 mm), parts (ordered / nested / missing, technology), sheets (usage, cut length, pierces, time, remnant). With sheet=N, also every placed part on that sheet.", args: &[a("sheet", Ty::Int, "Also list the parts placed on this sheet")] },
    Op { name: "rename", group: "Job", kind: Kind::Write, help: "Rename the job or move it to another week/folder.", args: &[a("name", Ty::Str, "New job name"), a("week", Ty::Str, "New week/folder")] },
    Op { name: "undo", group: "Job", kind: Kind::Write, help: "Undo the last change (the MCP session keeps every step; the command line keeps one, in <job>.snjob~).", args: &[] },
    // --- parts ---
    Op { name: "add-shape", group: "Parts", kind: Kind::Write, help: "Add a built-in shape as a part.", args: &[
        Arg { name: "shape", ty: Ty::Str, required: true, help: "Shape", choices: SHAPES },
        a("w", Ty::Num, "Length X, mm"), a("h", Ty::Num, "Width Y, mm"), a("qty", Ty::Int, "Quantity ordered (default 5)"), a("name", Ty::Str, "Reference"),
        a("rotate", Ty::Bool, "May turn 90° when nesting (default true)"), a("group", Ty::Str, "Group (customer, order…): grouped parts nest in their own zone"),
    ] },
    Op { name: "import-xml", group: "Job", kind: Kind::Global, help: "Import a Lantek import XML (DXF Import / Parts Import): one new job file per material and thickness, each product's drawing (Fich) or its library product, with its quantity and rotations.", args: &[
        r("path", Ty::Path, "The XML file"), a("dir", Ty::Path, "Folder for the new job files (default: next to the XML)"), a("force", Ty::Bool, "Overwrite job files that exist"),
    ] },
    Op { name: "import-program", group: "Job", kind: Kind::Create, help: "Open machine programs as a new editable job. A ByStar Fiber laser job (.bvc): its parts with each contour's cut quality (from its operation mode; engraving as Mark), cut starts and micro-joints, the ordered quantities, material and thickness, and every nest as a sheet cut as often as the nest is run, with its parts at their positions and rotations and its cut-offs as remnant lines; its gas is a new job's (the machine's); inch files open in mm. Or a BLM LC5 machine program set (<NEST>.zip, its .XML, or a Lantek .nxp): its parts, where they sit, the sheet, material and thickness, the gas its programs name (else the machine's, as for a new job), and the cut-off as a remnant line. Each part keeps its leads where the programs put them: its technology has corner_start off, and tech-set corner_start=true puts the automatic leads back. It also keeps the order the programs cut its contours in, as its cut order set by hand (part-info shows it), so every copy cuts the same way, each cut's lead-in as the program had it while the part's leads come from the tables, and where the program's arcs met, so a hole cut as three arcs is written back as three. A contour the program cut in pieces round micro-joints comes back whole with those joints (part-info shows them; joints mode=delete removes them), each written again with its gap and its pierce as the program had them; a gap that can't be read as part of its contour refuses the whole set, naming the subprogram and where the cut stopped.", args: &[
        r("path", Ty::Path, "The program set (.zip / .XML / .nxp) or ByStar Fiber job (.bvc)"), a("force", Ty::Bool, "Overwrite the job file if it exists"),
    ] },
    Op { name: "work-orders", group: "Work orders", kind: Kind::Global, help: "List the planner's work orders in the shop's order system (Settings → ERP / MES) that this shop cuts: each step, its operation and machine, the materials its parts are cut from and whether a nest is stored on it already. missing lists jobs to cut that the system leaves out of its lists because no material is tied to their cutting step, and what to put right there. Needs the system's API token remembered on this PC (or its environment variable).", args: &[
        a("practice", Ty::Bool, "List the practice shop's made-up work orders instead (built in: no order system, token or network needed), to try an agent on work whose right answers are known; check-answers scores each job"), a("search", Ty::Str, "Job number (J-1001 or 1001), full job name, work order (WO-1001), customer or item. Search results include matching_jobs and waiting_jobs."), a("machine", Ty::Str, "Only work for this machine of the app's: its name in Settings → Machines"), a("finished", Ty::Bool, "Also the finished and cancelled ones (default false)"),
    ] },
    Op { name: "work-order-open", group: "Work orders", kind: Kind::Global, help: "Open one step of a planner's work order for programming: one new job file per material its parts are cut from, each waiting for a programmer's review (export, stock-book and saving to the Library are refused until a programmer marks it reviewed in the window). For every part it fetches the drawing it is made from, its print and its model into <dir>/papers/<part>/ and reads each order line's purchase order, job notes and routing notes; the answer lists them per part, with what is missing. Layers the import left out by their name (text, notes, dimensions) are said in notes: check the drawing file with drawing-layers before trusting a part. Then work on each job file (job=); work-order mode=status says what is left.", args: &[
        r("work_order", Ty::Str, "The work order: its number (WO-4312 or 4312), name or id, as work-orders lists it"), a("practice", Ty::Bool, "Open one of the practice shop's made-up work orders (work-orders practice=true lists them)"), a("step", Ty::Str, "Which step, when the work order has several here: the operation's name or the step's id"),
        a("past", Ty::Bool, "A work order the shop has cut already (any status, by its number or name), opened again to try an agent on it: its nest is never sent, and its jobs can be scored with check-answers answers=<the job the shop cut>"),
        a("dir", Ty::Path, "Folder for the job files and papers (default: Documents\\Sheet Nesting\\Work orders\\<work order>, with \" (past)\" for a past one)"), a("force", Ty::Bool, "Overwrite job files that exist"),
    ] },
    Op { name: "work-order", group: "Work orders", kind: Kind::Write, help: "The open job's work order and its review. mode=status (default): the work order, whether the job waits for a programmer's review, the questions left for them, every part with its orders (purchase order, job and routing notes), its papers (print, model, drawing) by file, how many are nested, and what to do next. mode=ask leaves a question for the programmer on a part (and its contours) when you can't prove what a contour is: it puts the job in review, work order or not. mode=unask takes one back. Only a programmer ends a review, in the window.", args: &[
        c("mode", &["status", "ask", "unask"], "What to do (default status)"), a("part", Ty::Parts, "ask: the part, its number (from 1) or its name"),
        a("contours", Ty::Str, "ask: the contours the question is about, as part-info numbers them (\"3\", \"1,4\", \"2-5\"); none: the whole part"), a("question", Ty::Str, "ask: what the programmer must decide, in a sentence"), a("number", Ty::Int, "unask: the question's number, as status lists it"),
    ] },
    Op { name: "check-answers", group: "Work orders", kind: Kind::Read, help: "The answer sheet: compare the open job, contour by contour, with the right answers and say what would be cut, marked or left out wrongly. For the person trying an agent out, after it has finished: a job from the practice shop is checked against its own answers; any other job against answers=<a job file known to be right> (for example the programs the shop cut, opened with import-program). The count that must be zero is must-not-cut: a mark, a bend line or a drafting line that would be cut through. A wrong contour the agent left a question on counts as caught, not wrong; a question the papers answer counts as needless.", args: &[
        a("answers", Ty::Path, "A job file known to be right, with parts of the same names (not needed for a practice work order)"),
    ] },
    Op { name: "mark-check", group: "Machining", kind: Kind::Read, help: "The mark check: write each nested sheet's program as the machine's post writes it, read that text back by its own words (where the beam cuts, where it only marks), and lay it over what the job says of every line of every part: a contour set to mark, a marking text, a bend line or a line set to no cut must have no cut running along it, and every mark must be made as a mark. It reads the program, not the job's settings, so it also catches a mark the program writer would cut. Run it after verify, before telling the programmer a job is ready: safe=false means the program cuts something it must not", args: &[
        a("sheet", Ty::Str, "A sheet number from 1, or all (default)"), a("machine", Ty::Str, "Which machine in Settings to write for, this call only: its number or name (default the active machine)"),
    ] },
    Op { name: "drawing-layers", group: "Parts", kind: Kind::Global, help: "List a part drawing's layers (DXF/DWG layers, IGES levels, DSTV blocks, ESSI cut/mark…) and how many objects each holds, before importing it. Objects the drawing hides (frozen or off layers, invisible) or draws in a centre / hidden / dashed line type get their own row, such as `0 [CENTER]`, that starts as left out. Each part's size, holes and contours (numbered as part-info numbers them, with the state each starts in) are given as the part comes in with `layers`, so import-drawing's `contours` can be chosen before importing. Also answers to dxf-layers.", args: &[
        r("path", Ty::Path, "The drawing file"), c("format", FORMATS, "Read the file as this format (default: by its extension and content)"),
        c("dialect", &["ESSI", "BURNY", "ESAB", "MESSER", "VULCAN"], "ESSI programs: the cutting control's dialect (default: by extension)"),
        c("pdf_layers", &["colour", "pdf", "one"], "PDF drawings: layers by line colour (default), by the PDF's own layers, or all on one layer"),
        a("layers", Ty::Str, "Layer roles for the sizes and contours: \"LAYER=cut|mark|ignore,…\", as import-drawing takes them"),
    ] },
    Op { name: "import-drawing", group: "Parts", kind: Kind::Write, help: "Import part drawings as parts: DXF, DWG, Lantek MEC, IGES, PDF, ESSI, DSTV (NC1) or GEO, picked by extension and content. Every layer is cut unless `layers` says otherwise (a format's marking layers start as mark; rows like `0 [CENTER]` or `HOLES [frozen]` — what the drawing hides or draws as centre / dashed lines — start as left out, `layers=0 [CENTER]=cut` cuts them). An object drawn twice in the same place is cut once. Open lines on the part are kept but never cut: a straight one from edge to edge, a dashed one or one on a BEND layer as a bend line, any other as no-cut (contour-tech changes them; see part-info). `contours` then sets contours as contour-tech does, before the part is made (one drawing of one part; numbers as drawing-layers gives them with the same `layers`), the same as painting them in the import window's preview. Quantity comes from `qty`, else the file's own part data, else the file name (Settings → name format); a file holding several parts gives several parts. Also answers to import-dxf.", args: &[
        r("path", Ty::Path, "Drawing file, or several separated by ';'"), c("format", FORMATS, "Read every file as this format (default: by extension and content)"),
        c("dialect", &["ESSI", "BURNY", "ESAB", "MESSER", "VULCAN"], "ESSI programs: the cutting control's dialect (default: by extension — .MPG ESAB, .LOS MESSER, .DAT VULCAN, else ESSI)"),
        a("scale", Ty::Num, "PDF drawings: the drawing's scale, real size = drawing size × scale (4 for a 1:4 drawing; default 1)"),
        c("pages", &["together", "separate"], "PDF drawings: all pages side by side in one drawing (default), or one part per page"),
        c("pdf_layers", &["colour", "pdf", "one"], "PDF drawings: layers by line colour (default), by the PDF's own layers, or all on one layer"),
        a("layers", Ty::Str, "Layer roles: \"LAYER=cut|mark|ignore,…\" (others: cut, or mark for a format's marking layers)"),
        a("contours", Ty::Str, "Contour choices, in order, as contour-tech makes them: \"CONTOURS=WHAT; …\" with WHAT a state (cut, mark, no-cut, bend-line, leave-out), quality 1-12 or auto, and/or same, e.g. \"7=mark; 1=leave-out; 2=quality 1 same\""),
        a("qty", Ty::Int, "Quantity for every imported part (default: the file's, else from the file name, else 1)"), a("name", Ty::Str, "Reference (one part only)"), a("group", Ty::Str, "Group for the imported parts"),
        a("replace", Ty::Parts, "Read the drawing again in this part's place (one drawing of one part), e.g. with a layer the first import left out set to mark: the part keeps its reference, quantity, group, turns and its orders; its contours, texts and technology become the drawing's. Refused while the part is on a sheet, or when the drawing isn't the part's size"),
        a("smooth", Ty::Bool, "Smooth the drawings (radii and round holes drawn as many short lines become true arcs, as the smooth operation does) — default: Settings → General → Smoothing on import (off unless turned on there)"),
        a("smooth_tolerance", Ty::Num, "Smoothing: the largest gap allowed between a line and its arc, mm (default: Settings → General → Smoothing on import, 0.05); giving it turns smoothing on"),
    ] },
    Op { name: "edit-part", group: "Parts", kind: Kind::Write, help: "Change a part's reference, quantity, size (built-in shapes), rotations, grain lock or group. Changing the size of a part with technology needs tech=copy (keep it, change a copy) or tech=drop (remove its technology).", args: &[
        PART, a("name", Ty::Str, "New reference"), a("qty", Ty::Int, "Quantity ordered"), a("w", Ty::Num, "Length X, mm (built-in shapes)"), a("h", Ty::Num, "Width Y, mm (built-in shapes)"),
        a("rotate", Ty::Bool, "May turn 90°"), a("mirror", Ty::Bool, "May be mirrored"), a("group", Ty::Str, "Group"), c("tech", &["copy", "drop"], "Size change on a part with technology"),
        c("grain", GRAIN_LOCKS, "Grain lock: free (its rotations decide), grain (the sheet's grain runs along the part's X as drawn: nested at 0° and 180° only, never across the grain) or fixed (0° only)"),
    ] },
    Op { name: "turn-part", group: "Parts", kind: Kind::Write, help: "Turn a part's own drawing by a quarter turn, with its contours, texts, picked lead-ins and micro-joints, so it is drawn the way the sheet's grain (along the sheet's length, X) must run through it. A part with no grain lock is kept to the grain from then on (grain, see edit-part). Copies already nested stay where they are on the sheet; nest again so they follow the grain. To turn a nested copy on the sheet instead, use rotate or turn.", args: &[
        PART, r("by", Ty::Int, "Degrees counter-clockwise: 90 (left), 180, or -90 (right)"),
    ] },
    Op { name: "smooth", group: "Parts", kind: Kind::Write, help: "Smooth an imported part's drawing (the part screen's Smooth): a radius or round hole drawn as many short straight lines becomes true arcs, so the machine cuts a smooth curve instead of facets. From each point the longest run of lines that lies on one circle becomes one arc, under a half circle, ending on the drawing's own points; every line, its middle included, must stay within `tolerance` of the arc, so straight edges and sharp corners stay as they are. Contours keep their numbers, technology and places on the sheets (an arc can bulge out by up to the tolerance: check the gaps of nested copies, or nest again). Built-in shapes are refused (their arcs are exact).", args: &[
        PART, a("contours", Ty::Str, "Contour numbers from part-info, e.g. \"5\", \"1,3\" or \"2-4\" (default: every contour)"),
        a("tolerance", Ty::Num, "The largest gap allowed between a line and its arc, mm (default: the part screen's Smooth window, 0.5)"),
        a("max_radius", Ty::Num, "Lines that would need a larger radius stay lines, mm (default 50000)"),
        a("min_lines", Ty::Int, "An arc replaces at least this many lines, and never fewer than 2 (default 0)"),
    ] },
    Op { name: "resize", group: "Parts", kind: Kind::Write, help: "Make holes, or any closed contour of a part, bigger or smaller (the Part screen's Resize), e.g. a hole 0.020 in over: change=0.508. Give one of diameter (a round contour's new diameter), change (added to the size across: a hole's diameter, a slot's length and width) or offset (moved out on every side, half of change); less than 0 is smaller. Sizes are from the drawing as it is now, so repeating a change adds to it; kerf compensation is separate (compensation). A slot keeps round ends, sharp corners stay sharp, a radius grows or shrinks by the offset. Leads, joints and a cut order set by hand stay; an automatic order is worked out again. Refused when nothing would be left or it would run into another cut. The part's drawing in the job changes, not the drawing file. Nested copies keep their place.", args: &[
        PART, r("contours", Ty::Str, "Contour numbers from part-info, e.g. \"5\", \"1,3\" or \"2-4\" (the outline too: its part grows or shrinks)"),
        a("diameter", Ty::Num, "New diameter in mm (round contours)"),
        a("change", Ty::Num, "Added to the size across in mm, e.g. 0.508 for 0.020 in bigger, -0.508 for smaller"),
        a("offset", Ty::Num, "Moved out on every side in mm (less than 0: in)"),
        a("same", Ty::Bool, "Also every contour equal to one of them (default false)"),
    ] },
    Op { name: "break-elements", group: "Parts", kind: Kind::Write, help: "Modify a part's own drawing (the Part screen's Fix lines group) by picking its lines, arcs and circles at points (\"x,y\" in part mm; part-info gives the contours): break splits the element at `at` (an open line becomes two lines; a closed contour stays closed, with an element end there); cut takes away the piece of each element picked in `cut` that runs past (or between) where it crosses or touches the base element picked at `base` — one pick is the Part screen's Trim overhang, several are Trim several, and it is how a line hanging over another is snipped; join takes away the piece round each of the two picks `first` and `second` up to where the two elements cross, leaving a corner; bridge cuts a bridge `width` mm wide square off the element at `first` to the element at `second` (across a hole it leaves a strip of material and two holes; from a hole to the outline it opens the hole to the outside). Loose ends the edit leaves that meet are joined again, and a chain that closes becomes a closed contour (a hole is cut). An edit that would open the outline or split the part in two is refused. A built-in shape becomes a drawing of its own. Leads and joints on contours the edit didn't touch stay; nested copies keep their place.", args: &[
        PART, Arg { name: "mode", ty: Ty::Str, required: true, help: "What to do", choices: &["break", "cut", "join", "bridge"] },
        a("at", Ty::Points, "break: the break point \"x,y\""), a("base", Ty::Points, "cut: a point on the base element \"x,y\""),
        a("cut", Ty::Points, "cut: a point on each piece to take away, \"x,y\" or several \"x,y;x,y\""),
        a("first", Ty::Points, "join: on the piece of the first element to take away; bridge: where the bridge starts, on the first element"),
        a("second", Ty::Points, "join: on the piece of the second element to take away; bridge: on the element the bridge runs to"),
        a("width", Ty::Num, "bridge: the bridge's width, mm"), a("tol", Ty::Num, "How near a pick must be to its element, mm (default 1)"),
    ] },
    Op { name: "remove-part", group: "Parts", kind: Kind::Write, help: "Take parts out of the job, each with its placed copies; the parts after them move up a number. Give a list to remove several together. The job drops their repeat setup links and saved part revisions when the last matching design goes, leaving the Library history intact (PL3, PL5). A sheet left with no parts is taken out (one added with sheet-add stays, JS9), and the reply says which.", args: &[
        r("part", Ty::Parts, "The part or parts: a number (from 1), a name, or a list (\"1,3\" or [1,\"Plate\"]); \"all\" empties the job"),
    ] },
    Op { name: "part-info", group: "Parts", kind: Kind::Read, help: "A part's geometry and technology: size, area, cut length, every contour (numbered: holes first, the outline, then open lines; open or closed; its box on the part, [x0, y0, x1, y1] in mm from the part's lower-left; its state: cut, mark, no-cut, bend-line or leave-out, set with contour-tech; cut contours with their cut quality by the machine's name, e.g. Slow (1), or Quality n when the machine names none, and where it comes from: by hand (contour-tech quality=), part size range, part, machine size band or default; each cut or marked contour's place in the cut order, cut_order from 1, and cut_order_by_hand when set with part-cut-order), the whole cut order (contours in the order cut, and those set by hand), every element (numbered, for lead-at / joint-at), texts, and Verify Part / Verify Machining results.", args: &[PART] },
    Op { name: "part-measure", group: "Parts", kind: Kind::Read, help: "Measure a part's drawing as the part screen's Measure tools do, in part mm (the frame part-info and the part screen use). No points: every line (length, angle), arc (radius, diameter, centre, sweep, length) and circle (diameter, radius, centre) of every contour, numbered as in part-info; arcs are read back from the drawing's flattened points. One point: the line, arc or circle there. Two points: distance, dX, dY and angle from the first to the second. Three: the angle at the second. Each point first snaps as `snap` says, within `reach`.", args: &[
        PART,
        a("points", Ty::Points, "None to three points \"x,y;x,y;x,y\" in part mm"),
        c("snap", &["picked", "end", "mid", "center", "quadrant", "near", "mixed"], "What each point snaps to (default picked: the point as given): end and mid of lines and arcs, center of arcs and circles (also from a point on one), quadrant points at 0/90/180/270°, near = nearest point on the drawing, mixed = the nearest end, mid, center or quadrant"),
        a("reach", Ty::Num, "How far, in mm, a point may be from what it snaps to (default 1)"),
    ] },
    Op { name: "bevel", group: "Technology", kind: Kind::Write, help: "Cut edges or holes of a part at an angle with a waterjet's tilting head (switched on per machine in Settings → Machines; OMAX files only). The drawing is the top face: wider=top makes the bottom smaller than drawn on an outside and gives a hole a countersink, wider=bottom the other way. Give elements for single edges, or contours for all round (a round hole is one contour); same=true takes every hole of the same shape too. angle=0 takes the bevel off, lost=true takes off bevels whose edge an edit removed. The answer lists what can't be cut as asked (a corner the head can't lean to, an inside corner too tight, a hole that closes, no room to pierce), and those stop `program` and `export`; part-info shows each bevel and the size at the bottom. Beveled contours have their own direction, start and leads, no micro-joints, corner loops or shred lines, and the next nest leaves room for them. A single bevel per edge: no land (Y or K preparation).", args: &[
        PART, a("elements", Ty::Str, "Single edges: element numbers from part-info, e.g. \"2\" or \"1,3\""),
        a("contours", Ty::Str, "All round: contour numbers from part-info, e.g. \"1\" or \"1-4\""),
        a("angle", Ty::Num, "Degrees from upright, up to 59 (0 takes the bevel off)"),
        c("wider", &["top", "bottom"], "The face the part, or the hole, is wider on (default top)"),
        a("same", Ty::Bool, "With contours: every hole of the same shape too (default false)"),
        a("lost", Ty::Bool, "true takes off the bevels that are no longer on an edge of the drawing"),
    ] },
    Op { name: "contour-tech", group: "Technology", kind: Kind::Write, help: "Set contours of an imported part (numbers from part-info: holes first, the outline, then open lines) to cut, mark (marked on the surface, open or closed), no-cut (kept on the part and shown, never machined), bend-line (a no-cut line in its own colour) or leave-out (not on the part), and/or give cut contours a cut quality by hand (1-12, which wins over the part's size ranges and quality and the machine's size bands; auto gives the choice back to them). same=true also sets every contour equal to one of them (same shape, moved; with only a quality, the equal contours that are cut). The outline is always cut; an open line can be cut only where it lies on the part and meets its outline at one end at most (it is cut through from one end to the other, with no lead and no kerf compensation); a mark always uses the machine's marking quality, with no pierce and no lead-in. On a machine that etches at one fixed quality (an LC5: quality 9; `qualities` shows it as marking) that quality can't be given to a cut contour: set state=mark to etch it.", args: &[
        PART, r("contours", Ty::Str, "Contour numbers from part-info, e.g. \"5\", \"1,3\" or \"2-4\""),
        c("state", CONTOUR_STATES, "What the contours become (state, quality or both)"),
        c("quality", QUALITIES, "Cut quality set by hand on cut contours: the machine's quality 1-12, or auto = the part's size ranges and quality and the machine's size bands decide (state, quality or both)"),
        a("same", Ty::Bool, "Also every contour equal to one of them (default false)"),
    ] },
    Op { name: "part-cut-order", group: "Machining", kind: Kind::Write, help: "Set the order an imported part's contours are cut and marked in, by hand (part-info shows each contour's place, and which were set by hand). Each command adds to the end of the order: add (contours by number, in the order given), all-marks, all-cut, or all-quality (every cut contour at one cut quality); undo takes back the last command, clear empties the order. A contour already in the order is skipped, and a bulk command adds only contours not yet ordered, in the automatic order among themselves. Whatever isn't ordered by hand follows in the automatic order (marks, holes, outline). The outline is always cut last: naming a contour after it in one command is refused, and contours added later go in before it. Marks can go anywhere before the outline. A contour that is No cut, Bend line or Leave out has no place in the order; setting an ordered contour to another state with contour-tech takes it out of the order. Built-in shapes follow the automatic order.", args: &[
        PART, Arg { name: "mode", ty: Ty::Str, required: true, help: "add, all-marks, all-cut, all-quality, undo or clear", choices: &["add", "all-marks", "all-cut", "all-quality", "undo", "clear"] },
        a("contours", Ty::Str, "add: contour numbers from part-info in cut order, e.g. \"3,1,2\" or \"4-2\" (4, 3, 2)"),
        c("quality", CUT_QUALITIES, "all-quality: the machine's cut quality 1-12, as part-info shows each contour's"),
    ] },
    Op { name: "check-part", group: "Parts", kind: Kind::Read, help: "The part check: lay a part as the job has it (each contour cut, marked or never machined, as part-info lists them) over the customer's own drawing of it (DXF) and say whether every line the drawing says to cut is cut, every line it says to etch is etched, and nothing else is machined. The drawing is read as drawn, each object with its layer and colour; `roles` says which are cut, etched or ignored (nothing is guessed: a drawing whose lines all look the same needs roles). The part may lie turned by any angle or turned over (mirrored: the etch and burr are then on the other face, `turned-over`). verdict failed lists each finding (etch-is-cut, cut-is-etched, etch-missing, cut-missing, extra-cut, extra-etch, turned-over) with its length, where it is on the drawing, the drawing's object ids and the part's contour; unproven says why and what to give; clean proves the part's contours, not the written program (mark-check does that after nesting). Use it on a part opened from the shop's programs (import-program) or before nesting a part an agent prepared.", args: &[
        PART, r("drawing", Ty::Path, "The customer's drawing of the part: a DXF (the flat pattern of a bent part)"),
        a("roles", Ty::Str, "What each of the drawing's lines is, by layer, colour number or true colour: \"aci:142=cut,aci:7=etch\", \"rgb:FF8000=cut\", \"layer:BEND=ignore\" (a bare name is a layer; a row like `0 [CENTER]` the drawing hides or draws dashed is named whole). Roles: cut, etch, ignore. The answer's `roles` lists every layer and colour with its lines and role"),
        a("tol", Ty::Num, "How far apart two lines may be and still be the same line, mm (default 0.3; 0.01 to 2)"),
        c("units", &["mm", "inch"], "The drawing's unit when the file doesn't say ($INSUNITS); default mm"),
    ] },
    Op { name: "export-part-dxf", group: "Parts", kind: Kind::Read, help: "Save a part as DXF (outline and holes on CUT, marking on MARK).", args: &[PART, r("out", Ty::Path, "DXF file to write")] },
    Op { name: "part-library", group: "Parts", kind: Kind::Write, help: "Look up repeat parts, compare a job drawing with a saved version, publish a reviewed setup or keep edits on this job. Add several quantities in one call.", args: &[
        c("mode", &["list","compare","add","draft","publish","local","transfer"], "Default list. Compare or transfer uses the suggested setup unless id and setup are given. Transfer replaces picked technology and needs review."),
        a("find", Ty::Str, "Part, revision, previous job, customer, material, machine or state"),
        a("history", Ty::Bool, "Include superseded versions"),
        a("previous", Ty::Bool, "List saved jobs and their reusable [part,setup,quantity] triples, newest first"),
        a("part", Ty::Parts, "One job part for compare, draft, publish, local or transfer"),
        a("id", Ty::Int, "Library part number"), a("setup", Ty::Int, "Setup number from list"),
        a("items", Ty::Str, "Add quantities as part:setup:quantity, separated by commas, e.g. 1:2:8,3:1:5"),
    ] },
    Op { name: "library", group: "Parts", kind: Kind::Write, help: "The product/job library: list it (each record with who last saved it and when: saved_by, e.g. \"sam on PROG-2 (agent)\", and saved_at in this PC's local time), open a library job into this job file, add a library product to the job, save parts / the job into it (recorded as saved by this PC's user, marked (agent)), or delete a job or part from it. A job opened from the library, or saved into it, saves over its own record; saving it books its sheets and remnants against the stock as the window's save does, and the reply says what was booked. A save over a job or library part someone else saved since this job file read it is refused, saying who and when, and takes nothing from stock (LB7, LB8, LB10). A job someone has in use can't be saved over or deleted (CU12, LB17).", args: &[
        Arg { name: "mode", ty: Ty::Str, required: true, help: "What to do. open: this job file becomes the library job (its own changes are dropped; it holds what the record holds, and leaves the stock alone until it's saved). save-job: over the job's own record, or a new record, booking the stock as the window's save does (its sheets taken, the ones it no longer uses given back, remnants stored under their automatic names; LB10); a job file booked with stock-book hands its booking to the record, nothing taken twice, and no longer follows the stock by itself; job names are unique across the Library, whatever their capitals; list marks old jobs that share a name (same_name_as). delete: a library job or part (kind=, with id or name); the stock is left as it is, as in the window (LB17)", choices: &["list", "open", "add", "save-part", "save-job", "delete"] },
        a("find", Ty::Str, "list: text to look for"), a("id", Ty::Int, "add: the product's record number; open: the job's; delete: the record's"), a("name", Ty::Str, "add: the product's name; open: the job's; delete: the record's"),
        c("kind", &["job", "part"], "delete: a library job or a library part"),
        a("qty", Ty::Int, "add: quantity"), a("parts", Ty::Parts, "save-part: which parts"), a("folder", Ty::Str, "save-part: the part folder a new library part goes into, its path (\"Acme/2026-11\", made if missing; default: the one named like the job's week); a part already in the Library stays where it is"),
        a("copy", Ty::Bool, "save-job: save as a new job under the first free name (\"DEMO-7 (1)\") instead of over its record; the copy holds no stock of the original (default false)"),
    ] },
    // --- tube parts (Tube cutting, TUB-19) ---
    Op { name: "tube-sizes", group: "Tube", kind: Kind::Global, help: "List named tube, angle and channel sizes in the Library. Includes current material choices in order, the weld requirement if set, optional full bar length and a revision.", args: &[
        a("size", Ty::Str, "Limit the list to this name"),
    ] },
    Op { name: "tube-size-save", group: "Tube", kind: Kind::Global, help: "Save an uncut stock size with its material choices. Use the complete specification to replace a saved size. Jobs and stock counts keep their copies.", args: &[
        SIZE_NAME, SIZE_REPLACE,
        Arg { name: "section", ty: Ty::Str, required: true, help: "Section shape and orientation", choices: TUBE_SECTIONS },
        a("diameter", Ty::Num, "Outside round diameter in mm"), a("side", Ty::Num, "Outside square side in mm"),
        a("width", Ty::Num, "Outside size across Y in mm"), a("height", Ty::Num, "Outside size along Z in mm"),
        r("wall", Ty::Num, "Wall thickness in mm"), a("corner", Ty::Num, "Outside bend radius in mm"),
        a("root", Ty::Num, "Inside radius on box, angle or channel in mm"), a("toe", Ty::Num, "Free edge radius on angle or channel in mm"),
        r("material", Ty::Str, "Default material name or number"), SIZE_GRADES, SIZE_BAR,
        c("weld", &["round", "top", "side", "bottom", "other-side"], "Weld on a closed section. Omit to leave the station unspecified"),
        a("weld_around", Ty::Num, "Weld angle on round tube in degrees from top toward side"),
        a("weld_across", Ty::Num, "Weld offset on the flat in mm"), a("weld_clearance", Ty::Num, "Keep openings this far from the weld centre line in mm"),
    ] },
    Op { name: "tube-size-from-part", group: "Tube", kind: Kind::Write, help: "Save the section, material and weld requirement from a drawing as a Library size. Excludes cuts and order details. The Library change is separate from job undo.", args: &[
        TUBE, SIZE_NAME, SIZE_REPLACE, SIZE_GRADES, SIZE_BAR,
    ] },
    Op { name: "tube-size-remove", group: "Tube", kind: Kind::Global, help: "Remove one named size without changing parts or counted stock.", args: &[
        SIZE_NAME, r("revision", Ty::Str, "Current revision from tube-sizes"),
    ] },
    Op { name: "tube-add", group: "Tube", kind: Kind::Write, help: "Add tube, L angle or U/C channel with square ends. X runs along the bar from the left end. The section is centred on the outside box, Y across and Z up. Looking at the right end, angle has its upright on the left, channel opens up and c-channel opens right. Mirrored sections swap left and right. The reply lists the faces available for holes and their usable across limits. Set mitres and bevels with tube-end.", args: &[
        a("name", Ty::Str, "The part's name (default Tube 1, Tube 2…); no two tube parts of a job share one"),
        SAVED_SIZE, SIZE_REVISION,
        Arg { name: "section", ty: Ty::Str, required: false, help: "Section shape. Required unless using a saved size.", choices: TUBE_SECTIONS },
        a("diameter", Ty::Num, "round: the outside diameter, mm"), a("side", Ty::Num, "square: the outside side, mm"),
        a("width", Ty::Num, "Outside width along Y in mm for rectangular tube, flat oval (width greater than height), angle or channel. Also accepted for round and square tube"), a("height", Ty::Num, "Outside height along Z in mm for rectangular tube, flat oval (width greater than height), angle or channel"),
        a("wall", Ty::Num, "The wall thickness, mm. Required unless using a saved size."), a("corner", Ty::Num, "Outside bend radius in mm. Omit for round or flat oval. Defaults to twice the wall for square and rectangular tube, zero for angle and channel"),
        a("root", Ty::Num, "Box, angle or channel inside radius in mm. Defaults to the outside bend less the wall, at least zero"),
        a("toe", Ty::Num, "Angle and channel radius on the inside of each free edge in mm, from zero (default) to the wall thickness"),
        r("length", Ty::Num, "The part's length end to end, mm"), a("material", Ty::Str, "Material name or number (see catalog); default the job's"), a("qty", Ty::Int, "How many (default 1)"),
    ] },
    Op { name: "tube-change", group: "Tube", kind: Kind::Write, help: "Change a tube part or make a copy. Keep omitted sizes, grade, quantity, cuts and order. Changing between open, box and round stock resets omitted radii. Refuse a size that loses a feature or end. Check the layout again with tube-bars.", args: &[
        TUBE, SAVED_SIZE, SIZE_REVISION, a("name", Ty::Str, "New reference, unique within this job. A copy defaults to a numbered name"),
        a("copy", Ty::Bool, "Add a separate design and leave the original in the order"),
        a("reverse", Ty::Bool, "Turn the part end for end with its cuts before any roll or resize. Interchanges angle leg sizes. Omit measured readings first. Use copy=true to keep the original."),
        a("roll", Ty::Bool, "Turn an angle or channel with all its cuts. Give another section from its orientations. Swaps width and height on quarter turns before applying size edits"),
        a("from_right", Ty::Bool, "Keep all feature distances from the right end when changing length. Default from the left"),
        a("default_radii", Ty::Bool, "Reset omitted radii to the section defaults. Otherwise keep previous settings in the same family"),
        Arg { name: "section", ty: Ty::Str, required: false, help: "New section. Keep named faces unless roll=true", choices: TUBE_SECTIONS },
        a("diameter", Ty::Num, "round: the outside diameter, mm"), a("side", Ty::Num, "square: the outside side, mm"),
        a("width", Ty::Num, "Outside width along Y in mm for rectangular tube, flat oval (width greater than height), angle or channel. Also accepted for round and square tube"), a("height", Ty::Num, "Outside height along Z in mm for rectangular tube, flat oval (width greater than height), angle or channel"),
        a("wall", Ty::Num, "The wall thickness, mm"), a("corner", Ty::Num, "Outside bend radius in mm. Omit for round or flat oval. Defaults to twice the wall for square and rectangular tube, zero for angle and channel"),
        a("root", Ty::Num, "Box, angle or channel inside radius in mm. Defaults to the outside bend less the wall, at least zero"),
        a("toe", Ty::Num, "Angle and channel radius on the inside of each free edge in mm, from zero (default) to the wall thickness"),
        a("length", Ty::Num, "The part's length end to end, mm"), a("material", Ty::Str, "Material name or number (see catalog); omit to keep the recorded grade"), a("qty", Ty::Int, "Pieces to make. Zero keeps only the design"),
    ] },
    Op { name: "tube-remove", group: "Tube", kind: Kind::Write, help: "Take a tube part out of the job, with its features.", args: &[TUBE] },
    Op { name: "tube-dxf", group: "Tube", kind: Kind::Read, help: "List layers, omitted objects and units for one face drawing. Add along and face or around to preview placement on the part with feature numbers, joins and review_sha256. Leaves the job unchanged.", args: TUBE_DXF_ARGS },
    Op { name: "tube-import-dxf", group: "Tube", kind: Kind::Write, help: "Append all checked DXF marks and openings on one wall as editable features. Give along and face or around. For the reviewed placement supply expect_review from tube-dxf. A failed placement adds nothing.", args: TUBE_DXF_ARGS },
    Op { name: "tube-label", group: "Tube", kind: Kind::Write, help: "Mark a centred label on a face or round tube. Each uninterrupted stroke becomes an editable mark. A failed placement adds nothing.", args: &[
        TUBE, r("text", Ty::Str, "Part label, up to 64 characters. Letters, numbers, spaces and -+=.,:/#_()*"),
        r("height", Ty::Num, "Capital height in mm, at least the configured marking minimum"),
        a("angle", Ty::Num, "Text rotation on the face in degrees. Zero runs along the bar"),
        c("face", TUBE_FACES, "Outside face to mark"), a("around",Ty::Num,"Centre angle on round tube in degrees"),
        a("projected",Ty::Bool,"Keep the head direction fixed on round tube"),
        r("along",Ty::Num,"Centre position along the tube in mm"),a("across",Ty::Num,"Centre offset in mm on a face or fixed projection"),
    ] },
    Op { name: "tube-feature", group: "Tube", kind: Kind::Write, help: "Put a feature on a tube part (TUB-6): a round hole, slot, rectangle with corner radii, continuous surface mark or closed contour. An entered contour may cross a box corner, a flat oval return or the heels on angle or channel. Use section.heel_pitch_mm and faces[].window_across_mm in tube-info. Keep clear of both free toes. On round tube choose a wrapped outline or a fixed head. Placed by outside face (square or rectangular tube, flat oval, angle or channel) or by the angle round the tube (round tube; a face name is taken as its angle, TU1), the distance along the bar from the left end to its centre, and on a face the offset across from the face's centre line (TU4: seen from outside with the bar running left to right, + is up the face). Sizes that can't be cut are refused (TU10); where it lands is checked (TU6 on the flat, TU7 clear of the ends, TU8 not over another feature) and any problem is in the reply and in tube-info.", args: &[
        TUBE, Arg { name: "kind", ty: Ty::Str, required: true, help: "What it cuts", choices: TUBE_FEATURES },
        c("face", TUBE_FACES, "Outside face. See section.faces in tube-info for available faces and across limits"), a("around", Ty::Num, "round tube: degrees round the tube from the top (0 top, 90 side, 180 bottom, 270 other side)"),
        a("mark_chord", Ty::Bool, "Closed wrapped marks only. Place the start midway along the chord between point 2 and the last distinct point. Join both points and centre point 1 between them. The chord drop must be 0.000001 to 0.0025 mm."),
        a("mark_half_gauge", Ty::Bool, "Closed wrapped marks only. Store half the CAM point gauge. This does not set engraving depth, power or stock thickness."),
        a("joins", Ty::Str, "Mark only. Interior point numbers where two spans meet, in order, for example 2,5. No extra pierce. Use none to clear. Replacing the path clears omitted joins"),
        a("path", Ty::Str, "For a mark or contour give along,across pairs in mm from the anchor. Repeat the first point to close a contour, for example 0,0 10,0 10,5 0,0."),
        a("projected", Ty::Bool, "For round tube, hold one head direction and measure on a plane facing it. False wraps the outline around the tube."),
        r("along", Ty::Num, "From the part's left end to the feature's centre, mm"), a("across", Ty::Num, "Offset from the face centre or fixed head centre line in mm (default 0)"),
        a("diameter", Ty::Num, "hole: its diameter, mm"), a("length", Ty::Num, "slot: end to end, mm"), a("width", Ty::Num, "slot: across it, mm; rectangle: along the bar, mm"),
        a("height", Ty::Num, "rectangle: across the face, mm"), a("corner", Ty::Num, "rectangle: the radius of its corners, mm (default 0)"),
        a("angle", Ty::Num, "slot: its angle on the face, degrees; 0 along the bar, counter-clockwise seen from outside (default 0)"),
        a("entry_angle", Ty::Num, "Start a hole, slot or rectangle on a ray from its centre. Degrees from positive Along toward Across, independent of slot angle. Omit for the usual start"),
        a("lead_length", Ty::Num, "Straight entry length in the opening plane, in mm. At least 0.01. The pierce must lie strictly inside the opening"),
        a("lead_angle", Ty::Num, "Bearing from pierce to entry in degrees from Along toward Across. Defaults to the usual direction on a new lead"),
        a("lead_radius", Ty::Num, "Tangent arc radius in mm. Its whole circle must fit inside the opening. Use a side or a rounded corner. Replaces a straight lead"),
        a("lead_sweep", Ty::Num, "Arc sweep in degrees from 1 to 180. Defaults to 90 on a new arc. Projected arcs keep the head direction fixed"),
        a("finish_begin", Ty::Num, "First closing boundary on a continuous flat opening, entered contour, wrapped sharp rectangle or projected hole or slot. Measure back from closure on the outside surface in mm. Defaults to 5."),
        a("finish_last", Ty::Num, "Last closing boundary in mm before closure. Defaults to 1. Keep below finish_begin."),
        a("cap_run", Ty::Num, "Flat slot only. Include this much straight from each tangency with the adjoining cap, in mm. Zero for tangent joins. A change clears any fitted cap reading."),
        a("join_along", Ty::Bool, "Join the two semicircles of a flat or projected hole along the bar. Defaults to across, except on small projected holes. Replaces arc_joins."),
        a("arc_joins", Ty::Str, "Projected hole only. Two arc bearings from Along toward Across in degrees, e.g. 45,225. Each in [0,360). Replaces join_along."),
        a("finish_stops", Ty::Str, "Flat hole, flat slot with separate caps or projected hole. One or two intermediate distances back from closure in mm, e.g. 4,3 between finish_begin and finish_last. Use none to clear."),
        a("tabs", Ty::Int, "Number of micro-joints, from 1 to 32. Optional with tab_positions. Use 0 alone to remove"),
        a("tab_width", Ty::Num, "Width of each uncut tab on the developed path in mm. Required when adding tabs"),
        a("tab_at", Ty::Num, "Restore equal spacing. Centre of the first tab as a percentage of one spacing from the start. Default 50"),
        a("tab_positions", Ty::Str, "Individual tab centres as percentages of the entire developed outline from the start, e.g. 15,41,76. Use increasing order and omit tab_at."),
        a("optional_tabs", Ty::Bool, "Use optional LT8 joints. Preview keeps both standard and optional tabs in place"),
    ] },
    Op { name: "tube-split", group: "Tube", kind: Kind::Write, help: "Cut the waste of a window into two pieces. Insert the split on a flat immediately before a closed opening. For a window across a corner or heel you can choose another face. Keep both ends in the waste on both walls. The opening and later features move up one number. Edit or remove the split like a feature.", args: &[
        TUBE, r("feature", Ty::Int, "The existing opening, from 1. Use a hole, window or slot without tabs."),
        c("face", TUBE_FACES, "The face to split. Defaults to the opening's anchor face."),
        a("across", Ty::Num, "Line position in mm on that face. Defaults to the anchor on its own face, otherwise the face centre."),
        a("gap", Ty::Num, "Gap in mm inside each edge of the opening. Estimated default 0.1."),
    ] },
    Op { name: "tube-feature-remove", group: "Tube", kind: Kind::Write, help: "Take a feature off a tube part (the others keep their order, renumbered).", args: &[TUBE, r("feature", Ty::Int, "The feature's number on the part, from 1 (as tube-info lists them)")] },
    Op { name: "tube-feature-change", group: "Tube", kind: Kind::Write, help: "Change a feature on a tube part (TU17): where it is (face or around, along, across) and its sizes (a hole's diameter; a slot's length, width and angle; a rectangle's width, height and corner radius); each value given replaces the one it had, the rest stay. Its kind can't change: take it off with tube-feature-remove and put the new one on with tube-feature. The same checks as a new feature: sizes that can't be cut are refused (TU10), where it lands is checked (TU6–TU8) and any problem is in the reply and in tube-info. It keeps its number and its place in the cut order.", args: &[
        TUBE, r("feature", Ty::Int, "The feature's number on the part, from 1 (as tube-info lists them)"),
        a("clear_mark_heights", Ty::Bool, "Return a mark to the nominal cylinder and full CAM gauge. Replacing path also clears both. Keep the same path to preserve the measurements on a move."),
        c("face", TUBE_FACES, "Outside face. See section.faces in tube-info for available faces and across limits"), a("around", Ty::Num, "round tube: degrees round the tube from the top (0 top, 90 side, 180 bottom, 270 other side)"),
        a("mark_chord", Ty::Bool, "Closed wrapped marks only. Place the start midway along the chord between point 2 and the last distinct point. Join both points and centre point 1 between them. The chord drop must be 0.000001 to 0.0025 mm."),
        a("mark_half_gauge", Ty::Bool, "Closed wrapped marks only. Store half the CAM point gauge. This does not set engraving depth, power or stock thickness."),
        a("joins", Ty::Str, "Mark only. Interior point numbers where two spans meet, in order, for example 2,5. No extra pierce. Use none to clear. Replacing the path clears omitted joins"),
        a("path", Ty::Str, "For a mark or contour give along,across pairs in mm from the anchor. Repeat the first point to close a contour, for example 0,0 10,0 10,5 0,0."),
        a("projected", Ty::Bool, "For round tube, hold one head direction and measure on a plane facing it. False wraps the outline around the tube."),
        a("along", Ty::Num, "From the part's left end to the feature's centre, mm"), a("across", Ty::Num, "Offset from the face centre or fixed head centre line in mm"),
        a("diameter", Ty::Num, "hole: its diameter, mm"), a("length", Ty::Num, "slot: end to end, mm"), a("width", Ty::Num, "slot: across it, mm; rectangle: along the bar, mm"),
        a("height", Ty::Num, "rectangle: across the face, mm"), a("corner", Ty::Num, "rectangle: the radius of its corners, mm"),
        a("angle", Ty::Num, "slot: its angle on the face, degrees; 0 along the bar, counter-clockwise seen from outside"),
        a("clear_cap_reading", Ty::Bool, "Keep the closing distances and cap run on a measured flat slot but return to nominal caps."),
        a("clear_wrapped_reading", Ty::Bool, "Return the two arcs of a wrapped sharp rectangle to their nominal entry and direction. Keep the lead and closing distances."),
        a("clear_rectangle_reading", Ty::Bool, "Return a narrow rectangular window to the nominal straight lengths. Keep its entry, lead and finish distances."),
        a("clear_lead_midpoint", Ty::Bool, "Drop just the measured halfway position on a projected straight lead and keep its length, direction and entry."),
        a("clear_arc_spacing", Ty::Bool, "Return a projected hole to calculated spacing. Keep the entry, arc joins and finish distances."),
        a("clear_projection_reading", Ty::Bool, "Keep the closing distances on a projected slot and return to the nominal cylinder and slot ends."),
        a("auto_finish", Ty::Bool, "Clear the closing boundaries, joins, cap measurements and measured arc spacing together."),
        a("auto_lead", Ty::Bool, "Clear a straight or arc lead and restore automatic entry"),
        a("auto_entry", Ty::Bool, "Set true to clear the entry angle and return to the usual start"),
        a("entry_angle", Ty::Num, "Start a hole, slot or rectangle on a ray from its centre. Degrees from positive Along toward Across, independent of slot angle. Omit for the usual start"),
        a("lead_length", Ty::Num, "Straight entry length in the opening plane, in mm. At least 0.01. The pierce must lie strictly inside the opening"),
        a("lead_angle", Ty::Num, "Bearing from pierce to entry in degrees from Along toward Across. Defaults to the usual direction on a new lead"),
        a("lead_radius", Ty::Num, "Tangent arc radius in mm. Its whole circle must fit inside the opening. Use a side or a rounded corner. Replaces a straight lead"),
        a("lead_sweep", Ty::Num, "Arc sweep in degrees from 1 to 180. Defaults to 90 on a new arc. Projected arcs keep the head direction fixed"),
        a("finish_begin", Ty::Num, "First closing boundary on a continuous flat opening, entered contour, wrapped sharp rectangle or projected hole or slot. Measure back from closure on the outside surface in mm. Defaults to 5."),
        a("finish_last", Ty::Num, "Last closing boundary in mm before closure. Defaults to 1. Keep below finish_begin."),
        a("cap_run", Ty::Num, "Flat slot only. Include this much straight from each tangency with the adjoining cap, in mm. Zero for tangent joins. A change clears any fitted cap reading."),
        a("join_along", Ty::Bool, "Join the two semicircles of a flat or projected hole along the bar. Defaults to across, except on small projected holes. Replaces arc_joins."),
        a("arc_joins", Ty::Str, "Projected hole only. Two arc bearings from Along toward Across in degrees, e.g. 45,225. Each in [0,360). Replaces join_along."),
        a("finish_stops", Ty::Str, "Flat hole, flat slot with separate caps or projected hole. One or two intermediate distances back from closure in mm, e.g. 4,3 between finish_begin and finish_last. Use none to clear."),
        a("tabs", Ty::Int, "Number of micro-joints, from 1 to 32. Optional with tab_positions. Use 0 alone to remove"),
        a("tab_width", Ty::Num, "Width of each uncut tab on the developed path in mm. Required when adding tabs"),
        a("tab_at", Ty::Num, "Restore equal spacing. Centre of the first tab as a percentage of one spacing from the start. Default 50"),
        a("tab_positions", Ty::Str, "Individual tab centres as percentages of the entire developed outline from the start, e.g. 15,41,76. Use increasing order and omit tab_at."),
        a("optional_tabs", Ty::Bool, "Use optional LT8 joints. Preview keeps both standard and optional tabs in place"),
    ] },
    Op { name: "tube-pattern", group: "Tube", kind: Kind::Write, help: "Repeat a feature on an angle, channel or tube. The original remains the first cut. Copies enter the cut order immediately after it and stay individually editable. A preceding scrap split follows its opening. Check the complete part before adding any copies (TU408–413).", args: &[
        TUBE, r("feature", Ty::Int, "The feature to repeat, numbered from 1. Choose the opening when it has a scrap split."),
        a("stations", Ty::Int, "Number of stations along the bar including the picked one. Default 1."),
        a("pitch", Ty::Num, "Signed distance along between stations in mm. A negative value goes toward the left end."),
        a("positions", Ty::Str, "Exact Along locations in mm instead of stations and pitch. Include the picked location first, e.g. 60,100,147.5."),
        a("rows", Ty::Int, "Positions at each station including the first. Default 1."),
        a("spacing", Ty::Num, "Signed row spacing in mm Across on a face or degrees around round tube. Use 360 divided by rows for a full ring."),
        a("advance", Ty::Num, "Shift the first row at each new station in the same units as spacing. Default 0."),
        a("alternate", Ty::Bool, "Apply advance only to even-numbered stations, returning to the original offset at 3, 5 and so on."),
        a("alternate_rows", Ty::Int, "Number of positions on even stations only. Defaults to rows."),
        a("snake", Ty::Bool, "Cut the rows in reverse order on even stations."),
        a("starts", Ty::Str, "First row to cut at each station, numbered from 1. A negative pick reverses travel. Example 2,-3 starts at row 2 then at row 3 backwards. The picked feature anchors the first pick. Later stations follow snake when the list ends."),
        a("opposite", Ty::Bool, "Cut a second aligned hole, slot or rectangle on the opposite wall at every position. Requires two parallel faces or round tube."),
        a("preview", Ty::Bool, "Return the proposed part and cutting order without changing the job."),
    ] },
    Op { name: "tube-order", group: "Tube", kind: Kind::Write, help: "Reorder features on one tube part. Move one feature with feature and to, or choose auto for a complete proposal. The start and separation stay in place. Automatic order preserves marks and keeps each scrap split with its opening. Check the new travel before use. Feature numbers follow the new order.", args: &[
        TUBE, a("feature", Ty::Int, "Manual move only. Current feature number from 1"), a("to", Ty::Int, "Manual move only. New position from 1"),
        Arg { name: "auto", ty: Ty::Str, required: false, choices: &["travel","rotation"], help: "Minimize nominal lifted travel in mm or stock turn in degrees. The other quantity breaks ties. Larger runs use a bounded search." },
        a("fixed", Ty::Str, "With auto, hold feature numbers in place. Example 2,5-7. Cuts cannot cross them. Either member holds a split pair."),
        LT8_PRESET, LT8_PRESET_REV,
        a("settings", Ty::Path, "With auto, check steady-rest travel using LT8 .ini or .bpf settings. Requires grade. Rebuild and check the resulting single-part CAM, ends and moves. Omit for drawing only."),
        a("machine", Ty::Int, "Machine slot for a multi-target BPF"),
        a("grade", Ty::Str, "Material code from the selected LT8 settings."),
        LT8_NOZZLE, LT8_EXTENSION, LT8_SETTINGS_CHECK, LT8_EXPECT_SETTINGS,
        LT8_CONTROLLER_KERF, LT8_LEAD_LIMIT, LT8_SHORT, LT8_MEDIUM, LT8_RAPID_CUT, LT8_MARK_GAS,
        a("preview", Ty::Bool, "Review the proposed sequence without writing the job. Automatic proposals include before and after travel, new positions and the original feature numbers."),
    ] },
    Op { name: "tube-end", group: "Tube", kind: Kind::Write, help: "Cut a square, mitred, bevelled, coped or measured end (TUB-7). On closed tube, profile= replaces the end with an ordered path on the surface. On angle or channel, set back a free leg with cope= and setback= on a square base. Use both for two channel flanges. Repeat for a different setback on each flange. A mitre is the end's plane turned seen from the Top (top=, degrees: + makes the Side the short side at that end) and/or seen from the Side (side=: + makes the Top the short side), each within ±60° (TU19); the part's length stays end to end at each end's long point, and the reply gives it at its shortest. A bevel (bevel=, 0–45°) leans the cut back from the end's plane for a weld, the outside shorter than the inside (TU20). The head cuts a mitre with its tool in the end's plane and tilts further by the bevel; tube-info's run and the 3D view show it. Each value given replaces the one the end had, the rest stay; square=true clears the entire end. end=both gives both ends the same angles (+ side at both ends: the Top shorter than the Bottom, like a frame's side). Refused when the two ends would meet inside the part, or when a bevel and its mitre together reach 90° (the head would be inside the tube). Features are checked against the slanted ends (TU7) and any problem is in the reply.", args: &[
        TUBE, Arg { name: "end", ty: Ty::Str, required: true, help: "Which end: left (the start cut), right (the separation cut) or both", choices: &["left", "right", "both"] },
        a("top", Ty::Num, "The mitre seen from the Top, degrees (−60 … 60; 0 square)"), a("side", Ty::Num, "The mitre seen from the Side, degrees (−60 … 60; 0 square)"),
        a("bevel", Ty::Num, "The bevel for a weld, degrees (0 … 45; 0 none)"), a("square", Ty::Bool, "Clear all shaping on the chosen end"),
        a("clear_readings", Ty::Bool, "Discard measured positions and round shoulder guides on the selected end. Keep the end shape and ordinary dimensions."),
        a("start_at", Ty::Num, "Start this closed end at a distance in mm around the outside from Top toward Side. A chosen left start needs its own cut."),
        a("start_setback", Ty::Num, "On a measured end only, setback into the part in mm at start_at to identify an edge on a return. A new start_at clears the previous setback."),
        a("auto_start", Ty::Bool, "Clear the chosen end start. A square left end with no corner run can use stock trim or a shared cut."),
        a("corner_run", Ty::Num, "Divide each flat this many mm from both rounded corners of a square or stepped box end. Zero clears the divisions. A left corner run needs a separate start cut."),
        a("profile", Ty::Str, "Distance around the outside from Top toward Side and setback into the part, in mm. Example 0,0 15,6 25,0 end,0. Start at 0 and close at end with the starting setback. Include a zero setback and at least one positive setback."),
        a("radial", Ty::Bool, "Keep the head transverse on closed tube. Use Top or Side alone, with no bevel. False selects a tilted mitre."),
        a("cope", Ty::Str, "Free leg to set back. Choose side, bottom, other-side, top or both channel flanges as applicable."),
        a("setback", Ty::Num, "Shorten the selected leg by this many mm. Zero clears its cope."),
        a("land", Ty::Num, "Distance in mm from the outside of the leg to the return cut. Defaults to the end of the root."),
        a("chamfer", Ty::Num, "Size in mm of the 45 degree transition on the full-length side. Defaults to zero."),
        a("tip_radius", Ty::Num, "End radius in mm on the square toe of an imported angle. Zero clears the rounding."),
    ] },
    Op { name: "tube-end-step", group: "Tube", kind: Kind::Write, help: "Add, edit or remove a permanent projecting tongue or recessed notch on the flat of a box tube or around a round tube. End to end length includes the tongues. Use one type and up to four steps per end. Use tube-end square=true to clear an end.", args: &[
        TUBE, Arg { name: "end", ty: Ty::Str, required: true, help: "Left, right or both ends", choices: &["left", "right", "both"] },
        a("step", Ty::Int, "Number of an existing step on the end, from 1. Omit to add a new step."),
        c("kind", &["tongue", "notch"], "Permanent projection or recess. Required for a new step."),
        c("face", TUBE_FACES, "Box tube face. Give kind alone to use a centred default step on the next unused face."),
        a("across", Ty::Num, "Centre of the step in mm from the face centreline, as for a hole (default 0)."),
        a("around", Ty::Num, "On round tube, centre in degrees around the tube. Zero is top. Use instead of face and across."),
        a("width", Ty::Num, "Width in mm across a flat or along the outside arc. Give depth and either face or around, or use kind alone for an initial size."),
        a("depth", Ty::Num, "Extension from the shoulder or depth from the end in mm. Required with face for a new step."),
        a("remove", Ty::Bool, "Remove the given step and close up the numbers."),
    ] },
    Op { name: "tube-stock", group: "Tube", kind: Kind::Global, help: "List full bars and measured drops currently on hand in this Library. Read the revision before a stocktake.", args: &[
        a("history", Ty::Bool, "Include each receipt, stocktake and use with measured returns"),
    ] },
    Op { name: "tube-receive", group: "Tube", kind: Kind::Write, help: "Receive a new lot of bars or measured drops in the Library. Take the section and material from a part or a named size. For drops give the measured length. A job undo does not undo stock changes.", args: &[
        SAVED_SIZE, SIZE_REVISION, a("material", Ty::Str, "With size, choose one of its materials"),
        a("part", Ty::Str, "Part number or name for the exact section and material. Omit with size."), r("ref", Ty::Str, "New stock reference, up to 64 characters"),
        a("length", Ty::Num, "Raw length of each bar in mm. Only full bars can take the length from a saved size."), r("qty", Ty::Int, "Number of bars on hand"), a("remnant", Ty::Bool, "These are measured drops, to try before full bars"),
    ] },
    Op { name: "tube-count", group: "Tube", kind: Kind::Global, help: "Record the current count of one existing bar lot in the Library. A count of zero removes the lot. Read tube-stock first.", args: &[
        r("ref", Ty::Str, "Stock reference from tube-stock"), r("revision", Ty::Str, "Current stock revision from tube-stock"), r("qty", Ty::Int, "Actual count on hand, zero to remove"),
    ] },
    Op { name: "tube-issue", group: "Tube", kind: Kind::Write, help: "Record all bars used on a saved inventory layout. This deducts the stock now, independently of job undo. Omit returns to credit no drops. Only use for bars actually consumed.", args: &[
        a("returns", Ty::Str, "Measured raw drops as bar number and length in mm, e.g. 1:850,3:1160. Each gets its own stock reference."),
    ] },
    Op { name: "tube-nest", group: "Tube", kind: Kind::Write, help: "Place all ordered tube pieces on bars, grouped by section and material. Saves the layout in the job. Omitted settings keep their saved values. Use inventory=true for counted Library bars or inventory=false for unlimited stock lengths. Nesting does not consume stock.", args: &[
        a("inventory", Ty::Bool, "Load current Library stock and use only compatible bars and measured drops. Omit length and lengths in this mode."),
        a("length", Ty::Num, "Stock length in mm (6000)"), a("lengths", Ty::Str, "Additional lengths in mm, comma-separated. Empty clears them."),
        a("trim", Ty::Num, "Front trim in mm (10)"), a("tail", Ty::Num, "Reserved tail in mm (200)"), a("gap", Ty::Num, "Gap between pieces in mm (5)"),
        a("reverse", Ty::Bool, "Allow turning eligible pieces end for end on matching stock. Off initially. Keep the original layout on ties. Check reversed and reverse_exclusions with tube-bars."),
        a("mitres", Ty::Str, "off (default), gap for matching slopes, fit for matching or unequal planar slopes with two cuts, share for one coincident planar cut. Give gap and fit a positive part gap. Radial pairs must match and stay separate. Offline only."),
        a("common", Ty::Bool, "Share adjacent square ends (false)"), a("remnant", Ty::Num, "Minimum leftover worth keeping in mm (500)"),
    ] },
    Op { name: "tube-bars", group: "Tube", kind: Kind::Read, help: "List the saved bars with each part, start and end, shared cuts and reusable leftovers. Use tube-nest to refresh a stale layout.", args: &[] },
    Op { name: "tube-print", group: "Tube", kind: Kind::Read, help: "Write an operator bar plan to a new PDF. Includes stock, part order, shared starts, nominal operations, free drop and reserved tail. Checks the saved layout and records its revision. Does not print directly or issue stock.", args: &[
        r("out", Ty::Path, "New .pdf file"), a("bar", Ty::Str, "One numbered bar from tube-bars or all (default)"),
        a("paper", Ty::Str, "a4 (default) or letter"),
    ] },
    Op { name: "program-status", group: "Tube", kind: Kind::Read, help: "Check saved sheet programs and offline tube reviews against this job. Count each matching bar once. A design alone credits no bar pieces. Select the same options as tube-lt8 to verify its target. Nothing is written or released.", args: &[
        a("reviews", Ty::Str, "Saved tube-program and tube-lt8 .json files, separated by semicolons or given as a JSON list. Choose up to 1024 files."),
        a("dir", Ty::Path, "Sheet export base above the job folder. Compares the active sheet post. Omit to leave sheets unchecked."),
        LT8_PRESET, LT8_PRESET_REV,
        a("settings", Ty::Path, "Select the LT8 .ini or .bpf and supply grade to check LT8 studies"),
        a("machine", Ty::Int, "LT8 machine slot for a multi-target BPF"),
        a("grade", Ty::Str, "LT8 material code to compare"),
        LT8_EXPECT_SETTINGS, LT8_NOZZLE, LT8_EXTENSION, LT8_CONTROLLER_KERF,
        LT8_LEAD_LIMIT, LT8_SHORT, LT8_MEDIUM, LT8_RAPID_CUT, LT8_MARK_GAS,
        a("down_before", Ty::Str, "Same head-down requests as in tube-lt8, including estimate. Default none."),
        c("require", &["sheets", "paths", "lt8", "packages", "mixed"], "Fail unless the sheet export matches, every bar has a path review, every bar has a matching LT8 study without outstanding notices or failed checks, all such studies cover package read-back, or both sheets and LT8 studies match. Offline status only."),
    ] },
    Op { name: "tube-program", group: "Tube", kind: Kind::Read, help: "Create an offline review of the ordered 3D cuts for one design or nested bars. Choose part or bar, never both. No machine output. With out, save the full paths and return a summary.", args: &[
        a("part", Ty::Str, "One copy of this design, by name or number"), a("bar", Ty::Str, "A bar number from tube-bars, or all"), a("out", Ty::Path, "New .json review file"),
    ] },
    Op { name: "tube-lt8", group: "Tube", kind: Kind::Read, help: "Disabled because new paths can mirror the part. Use tube-program for a native review or tube-bpf for saved output. Select part or bar, never both. A BPF supplies only the target identity and settings. An INI targets 02.01.00. Each distinct part and shared start gets its own program. No reference comparison or loadable machine file.", args: &[
        a("paths", Ty::Bool, "Include main and straight trim path points, restart decisions, tool axes, normals, turns, switch requests and estimated uncut stock distances through the first wall and to a possible next wall, both from contact. Saved wall samples are separate. Default false keeps the face summaries and program line numbers."),
        LT8_HEAD_CHECK, LT8_HEAD_MARGIN, LT8_HEAD_PROFILE, LT8_HEAD_APPROACH,
        a("playback", Ty::Str, "Include point details and the prepared events for main, trim, or a program number starting at 1. For several start treatments select the program number. Conditions remain unresolved."),
        a("part", Ty::Str, "One copy of this design, by name or number"), a("bar", Ty::Int, "One bar from tube-bars, starting at 1"),
        LT8_PRESET, LT8_PRESET_REV,
        a("settings", Ty::Path, "LT8 .ini settings or indexed .bpf file. Omit with preset."), a("machine", Ty::Int, "Machine slot for a multi-target BPF"),
        a("grade", Ty::Str, "Material code in the LT8 settings for this stock. Required unless a preset supplies it."),
        LT8_NOZZLE,
        LT8_EXTENSION,
        LT8_SETTINGS_CHECK,
        LT8_EXPECT_SETTINGS,
        a("setup_check", Ty::Bool, "Check each printed pre-cut command against the calculated values in every main program and the stock trim. Add paths=true for the fields, lift tests and approach stations."),
        a("move_check", Ty::Bool, "Read back the coordinates, tool directions, conditional moves and cycles on every main program and shared trim. Use paths=true for point links."),
        a("end_check", Ty::Bool, "Require the estimated part type, cut numbers, wall limits, signed tilt rows when present and packed end record to agree with the new cuts."),
        c("package_check", &["report","require"], "Rebuild and inspect a single-target part package in memory for each start treatment. Includes cam_check. For a bar also check the restored layout, counters, program links and both contact surfaces. Compare placed savings with sampled shaped ends in bar_check.end_pairs. Estimates never rotate a part. Report results and limits or require every read-back to agree. No machine file is written."),
        c("cam_check", &["report","require"], "Pack and read back the new forward CAM for every distinct part and start treatment. Compare points, travel, settings and all applicable post outputs. Choose report for the individual results or require to fail on any difference. No machine package is written."),
        a("down_before", Ty::Str, "Lift by default. Give 2,4 in program 1 or 2:3 for program 2 cut 3. Or use estimate on its own to study earlier cuts, walls, turns and distance for every program. Check each trace for overrides. No clearance check."),
        LT8_CONTROLLER_KERF,
        LT8_LEAD_LIMIT,
        LT8_SHORT,
        LT8_MEDIUM,
        LT8_RAPID_CUT,
        LT8_MARK_GAS,
        a("out", Ty::Path, "New .json study file"),
    ] },
    Op { name: "tube-coverage", group: "Tube", kind: Kind::Global, help: "Review LT8 evidence by stock section, settings, software, operation and file. Count verified CAM inputs separately from repeated copies. Compare automatic and measured content separately from saved replay. No job or machine output.", args: &[
        r("folder", Ty::Path, "Reference folder with .bpf files, including subfolders"),
        a("machine", Ty::Int, "Selected BPF machine slot. Omit for single-target files."),
        a("strict", Ty::Bool, "Require complete verified replay of every saved part, including outputs, coordinates and indexes"),
        a("redraw", Ty::Bool, "Also require independent stock comparisons throughout the folder"),
        a("setup_check", Ty::Bool, "Require verified original outputs and complete main and trim setup checks for each part in the folder."),
        a("move_check", Ty::Bool, "Require verified saved outputs and complete printed movement checks for every file. Use tube-bench for detailed counts."),
        a("require", Ty::Str, "Require verified cases. Join on the same part with + and separate groups with commas. For example angle+both-open-ends:2,channel requires two distinct angle CAM inputs and a channel."),
        a("minimum_settings", Ty::Int, "Require this many distinct verified settings files, from 1 to 5000"),
        a("expect", Ty::Str, "Require the coverage.set_sha256 from a prior folder check. Includes copies and slot choices."),
        a("out", Ty::Path, "New .json file for the offline review"),
    ] },
    Op { name: "tube-presets", group: "Tube", kind: Kind::Global, help: "List saved LT8 presets and their current Library revision without opening any linked settings file. Inspect a selected file with tube-target preset=NAME.", args: &[] },
    Op { name: "tube-preset-save", group: "Tube", kind: Kind::Global, help: "Save a named LT8 settings link, grade and process choices to the Library. Reopen and verify the chosen target. No part geometry, travel requests or machine programs are stored.", args: &[
        r("preset", Ty::Str, "Name for the LT8 setup"),
        r("settings", Ty::Path, "LT8 settings file (.ini) or part (.bpf) containing the target"),
        a("machine", Ty::Int, "Machine slot when the source contains more than one"),
        r("grade", Ty::Str, "Material code from tube-target"),
        a("replace", Ty::Str, "For replacement only, the current revision returned by tube-presets. Without it only a new name can be saved."),
        a("settings_check", Ty::Bool, "Require the target revision and both installed tool tables before saving."),
        LT8_EXPECT_SETTINGS, LT8_NOZZLE, LT8_EXTENSION, LT8_CONTROLLER_KERF, LT8_LEAD_LIMIT, LT8_SHORT, LT8_MEDIUM, LT8_RAPID_CUT, LT8_MARK_GAS,
    ] },
    Op { name: "tube-preset-remove", group: "Tube", kind: Kind::Global, help: "Remove one named LT8 preset from the Library. Keeps the source and all jobs and reviews.", args: &[
        r("preset", Ty::Str, "Saved name to remove"),
        r("revision", Ty::Str, "Current Library revision from tube-presets"),
    ] },
    Op { name: "tube-target", group: "Tube", kind: Kind::Global, help: "Inspect LT8 settings before choosing stock. Show permitted orientations, grades, tool lengths, unloaders and enabled options. Lists do not verify the part or its clearances.", args: &[
        LT8_PRESET, LT8_PRESET_REV, LT8_EXPECT_SETTINGS,
        a("settings", Ty::Path, "LT8 .ini or .bpf carrying the target settings. Omit with preset."),
        a("machine", Ty::Int, "Machine slot in the BPF. Omit for an INI or a single target."),
        a("settings_check", Ty::Bool, "Require a hardware revision and complete nonempty length tables before part selection."),
        a("out", Ty::Path, "New .json review file"),
    ] },
    Op { name: "tube-bpx", group: "Tube", kind: Kind::Global, help: "Check a completed BPX bar nest. Reconcile order quantities, stock, repeated layouts, gaps, saved gains, offsets and free lengths. Preserve rotations and reversals. No part paths are followed and no job or stock is changed.", args: &[
        r("file", Ty::Path, "Saved .bpx bar nest"),
        a("counters", Ty::Bool, "Require the saved distinct part count for every layout and every remaining placement counter before applying repeats. Use a completed single-instance order with active counters."),
        a("out", Ty::Path, "New .json review file"),
    ] },
    Op { name: "tube-design", group: "Tube", kind: Kind::Global, help: "Inspect one ArTube 24.1 design. Check stock and length against the saved preview. List CAM projects and targets without following any stored paths. For a comparison use tube-bpf with design.", args: &[
        r("file", Ty::Path, "Single-part .artube design"),
        a("out", Ty::Path, "New .json report or .png preview"),
        a("view", Ty::Str, "With .png output only. front (default), back or end"),
    ] },
    Op { name: "tube-step", group: "Tube", kind: Kind::Global, help: "Review a single STEP solid before adding it to a tube job. Returns the actual unit scale, stock section, bar axes in the model, both ends, every recognised through cut and source_sha256. Refuses unsupported work. Check the dimensions and face orientation.", args: &[
        r("file", Ty::Path, "One .step or .stp solid with its units"),
        Arg { name: "section", ty: Ty::Str, required: false, help: "Choose a compatible section orientation from the review. Omit for automatic round, square, rectangular, flat oval, angle or U channel", choices: TUBE_SECTIONS },
        a("out", Ty::Path, "New .json file for the review"),
    ] },
    Op { name: "tube-import-step", group: "Tube", kind: Kind::Write, help: "Add one editable part from STEP with its ends and through cuts. Review with tube-step first. Use the same section and pass expect to require the reviewed source file. Choose job material separately.", args: &[
        r("file", Ty::Path, "One .step or .stp part"),
        r("material", Ty::Str, "Material from the job catalogue"),
        Arg { name: "section", ty: Ty::Str, required: false, help: "The orientation reviewed with tube-step. Omit for automatic selection", choices: TUBE_SECTIONS },
        a("name", Ty::Str, "New unique part name. Omit for the next available tube name"),
        a("qty", Ty::Int, "Number of pieces, at least one (default 1)"),
        a("expect", Ty::Str, "Require the source_sha256 returned by tube-step"),
    ] },
    Op { name: "tube-import-bpf", group: "Tube", kind: Kind::Write, help: "Disabled because the copy can mirror the part. Review with tube-bpf or use tube-import-step with the original solid. Check eligibility with tube-bpf first. Uses the full drawing length and checked square ends, leg copes, holes, slots and rectangles. Refuses partial copies. Assign the job material explicitly. Carry over straight lead dimensions only on request. No machine settings or programs are copied.", args: &[
        a("design", Ty::Path, "Compare an .artube design with the selected BPF project, LT8 target, stock and drawing length. Differences block copying."),
        a("expect", Ty::Str, "Require this BPF file fingerprint from verification.bpf_sha256"),
        a("expect_design", Ty::Str, "Require this source_sha256 from tube-design. Also supply design."),
        LT8_SETTINGS_CHECK,
        LT8_EXPECT_SETTINGS,
        a("fresh_check", Ty::Str, "Check complete output from a recovered drawing against the stored records. Use automatic, estimated (automatic with estimated lift requests) or measured, or name outputs like automatic/straight_trim,measured/main. Also requires a matching saved replay and geometry."),
        a("allow_source_only", Ty::Bool, "With fresh_check accept only the exact original path and two design identifiers as a separate difference. Default false."),
        a("setup_check", Ty::Bool, "Require complete saved and generated setup rows, outputs, frames and indexes before copying the drawing."),
        a("move_check", Ty::Bool, "Require verified saved outputs, frames, indexes and motion checks on the source before copying."),
        a("end_check", Ty::Bool, "Require the full part-end and nesting check before copying this design. Review the source in tube-bpf first."),
        r("file", Ty::Path, "Source .bpf part with CAM, LT8 settings and part nesting"),
        a("machine", Ty::Int, "Machine slot, required for a file with several targets"),
        r("material", Ty::Str, "Material in the job catalogue for this drawing"),
        a("repair", Ty::Bool, "Accept the separate round-end repair in tube-bpf, including every change. A posted join replaces the earlier endpoint with a verified move. Check its cut, prepared_point and program_line against the drawing. Omit for strict copying."),
        a("end_readings", Ty::Bool, "Keep measured positions on round separations, stepped round ends, verified round chords, sharp box profiles and radial mitres. This also keeps any checked local CAM gauges listed under round_end_gauges on a repaired round end. Use an eligible angle or channel chamfer reading for its local front direction only. Include previous run breaks and closing stations on eligible stepped box corners. Default true. Choose false to use only the fitted end."),
        a("mark_heights", Ty::Bool, "Copy checked chord starts, radial offsets and verified half CAM gauges on closed wrapped marks. Default false. Review mark_heights in tube-bpf first."),
        a("finishes", Ty::Bool, "Copy measured closing distances on flat openings, entered windows ending on a straight flat, supported wrapped rectangles, projected holes and projected slots. Include short rectangular returns, arc joins and compatible measured spacing on circular holes. See drawing.finishes in tube-bpf. Listed skipped openings keep defaults. Fails if none can be measured."),
        a("leads", Ty::Bool, "Measure straight lead lengths and bearings for all holes, slots and rectangles. Include a measured midpoint on eligible projected holes. Refuse partial transfer. Omit for automatic leads."),
        a("name", Ty::Str, "New part name. Omit for the next available tube name"),
        a("qty", Ty::Int, "Pieces to add to the order, at least one (default 1)"),
    ] },
    Op { name: "tube-bpf", group: "Tube", kind: Kind::Global, help: "Regenerate the LT8 main program, straight trim, support and scrap tables and eligible weld pre-clean from a BPF's CAM and settings. Includes reference checks, individual cut shifts, part nesting and recognition checks. Editable import is disabled. Offline review only. No loadable file.", args: &[
        a("paths", Ty::Bool, "Include main and straight trim path points, restart decisions, tool axes, normals, turns, switch requests and estimated uncut stock distances through the first wall and to a possible next wall, both from contact. Saved wall samples are separate. Default false keeps the face summaries and program line numbers."),
        LT8_HEAD_CHECK, LT8_HEAD_MARGIN, LT8_HEAD_PROFILE, LT8_HEAD_APPROACH,
        a("playback", Ty::Str, "Include point details and the ordered review events for main or trim. Add move_check=true to require agreement with saved output."),
        a("design", Ty::Path, "Compare an .artube design with the selected BPF project, LT8 target, stock and drawing length. Differences block copying."),
        a("expect", Ty::Str, "Require this BPF file fingerprint from verification.bpf_sha256"),
        a("expect_design", Ty::Str, "Require this source_sha256 from tube-design. Also supply design."),
        LT8_SETTINGS_CHECK,
        LT8_EXPECT_SETTINGS,
        a("fresh_check", Ty::Str, "Check complete output from a recovered drawing against the stored records. Use automatic, estimated (automatic with estimated lift requests) or measured, or name outputs like automatic/straight_trim,measured/main. Also requires a matching saved replay and geometry."),
        a("allow_source_only", Ty::Bool, "With fresh_check accept only the exact original path and two design identifiers as a separate difference. Default false."),
        a("setup_check", Ty::Bool, "Require verified outputs, frames and indexes, and read back all main and trim setup fields from the generated and saved programs. Use paths=true for the fields, lift tests and approach stations."),
        a("move_check", Ty::Bool, "Require verified saved outputs, frames, indexes and complete movement checks for the main and trim. Use paths=true to see each point’s printed lines."),
        a("end_check", Ty::Bool, "Require the original end index, cuts, common-cut settings, signed tilt and X rows when present, and available packed nesting data to agree before shifts."),
        r("file", Ty::Path, "Source .bpf part"), a("machine", Ty::Int, "Machine slot, required if the BPF has several targets"), a("out", Ty::Path, "New .json review file"),
    ] },
    Op { name: "tube-bench", group: "Tube", kind: Kind::Global, help: "Compare regenerated LT8 programs with the reference outputs in each BPF under a folder. exact counts main programs matching line for line. verification checks every expected payload including line endings, the absence of inapplicable outputs, and selected part, machine and effective option fields. Header dates and the support calculation time are aligned. Inspect section, software and settings counts for coverage. No files are written.", args: &[
        r("folder", Ty::Path, "Folder of BLM part files (.bpf), searched with its sub-folders"),
        a("part", Ty::Str, "Only this part: its file name without .bpf"),
        a("designs", Ty::Str, "Include .artube designs in the same folder tree. report lists results. linked requires a unique BPF and target for each CAM project. match also requires agreement on stock, drawing length, preview size and available material hints. Unposted designs are counted separately. Omit part."),
        a("expect_designs", Ty::Str, "Require a previous designs.set_sha256 alongside designs. Covers all design files, including ones without a CAM project."),
        a("machine", Ty::Int, "Machine slot, required for a file with several targets"),
        a("diffs", Ty::Int, "How many places each main program lists where it differs (default 3, 0–200)"),
        a("strict", Ty::Bool, "Return an error for any unreadable file, missing, unexpected, unsupported or different output or checked index field (default false)"),
        a("nesting", Ty::Bool, "Require strict checks plus agreement of each part's length, end references and complete shaped end profiles (default false)."),
        a("profile", Ty::Bool, "Require strict checks plus a stock drawing matching CAM, all 360 native heights, borders, centre of mass and resting planes (default false)."),
        LT8_SETTINGS_CHECK,
        LT8_EXPECT_SETTINGS,
        a("fresh_check", Ty::Str, "Check complete output from a recovered drawing against the stored records. Use automatic, estimated (automatic with estimated lift requests) or measured, or name outputs like automatic/straight_trim,measured/main. Also requires a matching saved replay and geometry."),
        a("allow_source_only", Ty::Bool, "With fresh_check accept only the exact original path and two design identifiers as a separate difference. Default false."),
        a("setup_check", Ty::Bool, "Require strict saved comparisons and check the count, order and fields of every main and stock trim setup."),
        a("move_check", Ty::Bool, "Require strict saved checks and agreement on all main and trim movements, cycle fields and conditions."),
        a("end_check", Ty::Bool, "Require strict saved checks plus agreement of the part type, both ends and original nesting data including packed bytes when present."),
        a("restart_check", Ty::Bool, "Require strict saved checks and trace every main and separate trim restart to its source, side and row. Use preparation=restart-sides to compare new drawings."),
        a("front_check", Ty::Bool, "Require strict saved checks and a recorded cutting-front angle on every point. Use preparation=front-angles or cut_check to compare with independently generated estimates."),
        a("travel_check", Ty::Bool, "Require strict checks plus both travel lists with complete copied endpoints, switch, wall, radius, tool and cutting-front angles, requests and the selected target’s height samples. Confirm the observed reverse order with splits before openings."),
        a("transfer_check", Ty::Str, "Require matching lift requests for all between-cut moves. Choose forward, reverse or drawn, or a comma-separated list. Forward and reverse use the saved geometry. Drawn uses estimated travel on new drawings in the selected study scope. No clearance check."),
        a("stock_check", Ty::Bool, "Require strict checks plus the material outline, area, balance centre, support and transverse distances, both recorded radii, resting planes and both head-down flags on every cut. Use metric CAM with full stock records."),
        a("rebuild", Ty::Bool, "Require a fresh in-memory rebuild and read-back of every package, including stored bytes, original lengths and layout. Implies package. Reuses source CAM, stock, settings, record order, provenance and validated clocks. Excludes owner and padding. Writes no machine files."),
        a("package", Ty::Bool, "Require every compact single-target part, every expected block, stock redraw, profile, nesting and strict comparisons, with no unrecognized index fields or notices (default false)."),
        c("study", &["eligible","all","with-repairs"], "Compare fresh LT8 paths with saved product paths. Use eligible for strict copies, all to require a strict copy for every file, or with-repairs to require every file while allowing separate round-end proposals. The scores stay separate. Also requires strict checks."),
        a("cut_check", Ty::Str, "Require one test on every eligible cut of a shape. Give section/geometry/check or section/role/geometry/check, separated by commas. Use any for a section, role or geometry. Example angle/flat-hole/span-contacts,any/separation/radial-mitre/faces. Use setup, supplied-setup, process-setup or span-setup to check the preparation before the first move. Needs at least one match per request. See verification.cut_groups. Repair proposals only count with study=with-repairs."),
        a("preparation", Ty::Str, "Require specific prepared cut comparisons on every eligible study. Use all or comma-separated operation, ordered, tool, approach, entry, finish, exit, kerf, rows, stages, changes, switches, events, sample, release, turn, points, blocks, lift, supplied-lift, supplied-blocks, process-approach, process-turn, process-lift, process-blocks, span-points, span-blocks. Use contacts for every indexed product position, tool and normal, faces for the exact division of these contacts into faces, front-angles for complete signed angles within 0.0001 degrees on those contacts and faces, depths for the saved and prepared CAM gauges within 0.0002 mm including paired explicit blank scrap splits, restarts for complete mark text or restart-sides for unchanged side steps at paired contacts. Use setup for all lines from the cut heading through cut start, including measurement and lift requests. All seven take optional supplied-, process- or span- prefixes. Supplied checks use saved lift requests. Process checks also use measured straight leads. Span checks add available finishing dimensions and include every cut. Applies to the chosen study scope (default eligible)."),
        a("minimum_studies", Ty::Int, "Minimum number of matching strict drawing studies. Counts different original CAM inputs once each and always excludes repairs. Defaults to study=eligible."),
        a("expect", Ty::Str, "Require strict checks and the set_sha256 from a previous report. Detect missing, changed or additional files, including duplicates. Ignores names."),
        a("minimum_settings", Ty::Int, "Require strict checking and at least this many distinct settings fingerprints, 1 to 5000"),
        a("require", Ty::Str, "Require verified examples and strict checking. Commas allow separate parts. End a group with :2 for two distinct matching CAM inputs. Use + for one part, e.g. angle+both-open-ends,channel+closed-cut+opposite-wall,c-channel. Use cut-roles for every saved correction role, axial-shift or turn-shift for a moved cut, internal-shift for an opening shifted between unchanged ends, intermediate-unload for a piece released before the final cut, cam-kerf for a reported CAM offset or controller-kerf for active controller correction. Use wall-samples for a through distance at every cut point or wall-match to also agree with every saved depth within 0.0002 mm. See verification.coverage.cases for all names."),
        a("redraw", Ty::Bool, "Require the strict checks and independently rebuild stock from dimensions using native drawing defaults. Fail on a different trim, support or weld pre-clean program (default false)."),
    ] },
    Op { name: "tube-clearance", group: "Tube", kind: Kind::Write, help: "Set opening spacing and the longitudinal weld position. On closed tube the saved weld orientation also governs bar sharing. This does not command a weld search. Keep the part editable and report short webs. A problem stops the offline program and LT8 study. See tube-info for the closest pair on the two surfaces.", args: &[
        TUBE, a("min_web", Ty::Num, "Minimum nominal metal between openings, in mm. Zero clears the requirement. Excludes marks, scrap splits, end cuts, leads and kerf"),
        c("weld", &["off", "auto", "round", "top", "side", "bottom", "other-side"], "Clear, find the clearest station, set an angle or choose a box face. Existing choices stay until changed."),
        a("weld_around", Ty::Num, "Round weld angle in degrees from Top toward Side"),
        a("weld_across", Ty::Num, "Distance from the face centre line in mm, signed like Across on a hole"),
        a("weld_clearance", Ty::Num, "Required mm from the weld centre line. Zero records a position without blocking cuts"),
    ] },
    Op { name: "tube-section", group: "Tube", kind: Kind::Read, help: "Review uncut stock. Ordered outline edges, perimeter, area, balance, stock mass, outer and sampled radii, resting contacts and both reaches per degree. At the right end, 0° faces down. A 90° resting line faces right and support sample 90 faces left. Weight uses the selected material's density and excludes all cutting. Save a separate JSON review with out.", args: &[
        TUBE, a("out", Ty::Path, "New .json review file"),
    ] },
    Op { name: "tube-info", group: "Tube", kind: Kind::Read, help: "Review the closest openings, inside and outside web, minimum web and conflicts. The job's tube parts: each one's section (with the corner radius in use and whether it was given), length, quantity, material, uncut blank properties and estimated weight, its end cuts (top, side and bevel angles, TU19, TU20) and its length at the shortest, its features (where each is, its cut path's length along the outer skin), the part's cut length, and the problems with where its features are (each naming the feature, the rule and what to do), and its cutting run (TU13–TU15): the cuts in the order they are made (start cut, the features, separation cut), each with its length, its times in seconds from the run's start (pierce, from, to) and where the chuck holds the tube while it is cut (fed: the part's x at the head, least and most; TU21: the head stays at one place along the machine and the chuck feeds the tube in and out under it), the run's total and the whole run's fed and the speeds it is timed at (one cut speed, move speed and pierce time for every part until the technology tables, TUB-12). The faces list gives usable across limits for each flat. With points=true, end and feature paths include positions, outward normals and tool directions. On flat openings finish_preview gives the closing boundaries relative to the opening centre. Automatic finishes include estimates on flat holes and axial slots in supported size ranges. Entered contours use the original path coordinates. Contours shorter than 5.001 mm use estimated thirds. With points=true, section_reference locates the drawing origin on the outside and shows the tool direction, with bearing_deg on a cylinder. Openings include entry_preview in the part frame from pierce to contact, using the default study or a lead on the feature. These samples are separate from nominal run timing. At cutting points stock.through_mm and next_wall_mm are distances from the contact through intact stock along the tool line. Open sections end at the opposite toe (closed=false).", args: &[
        a("part", Ty::Str, "One tube part: its number (from 1) or its name (default all)"), a("points", Ty::Bool, "Include end and feature paths point by point (default false)"),
        a("suggest_weld", Ty::Bool, "Show the clearest weld position on each closed part without changing its drawing"),
        a("end_walls", Ty::Bool, "Require verified exits through the section at tilted drawing points within each end allowance. Omit to inspect all findings."),
    ] },
    // --- sheet and nesting ---
    Op { name: "set-sheet", group: "Nesting", kind: Kind::Write, help: "Change the sheet: size, margin, gap, material, thickness, gas, nesting level, machine. A size given (w or h) is picked for the job, as typing it in the window does: nest then nests only on that size, the stock's sheets of it first, then more of it (ST18; pick=stock goes back to any size in stock). A new material or thickness with nested sheets needs nestings=keep or nestings=remove. A new gas keeps the nested sheets and picks the machine file's section and the technology record again (leads, the micro-joint gaps and spacings Automatic took from the machine, speeds and times follow it; values set by hand stay); the reply says what changed.", args: &[
        a("w", Ty::Num, "Length X, mm"), a("h", Ty::Num, "Width Y, mm"), a("margin", Ty::Num, "Margin, mm"), a("gap", Ty::Num, "Gap between parts, mm"),
        a("material", Ty::Str, "Material name or number"), a("thickness", Ty::Num, "Thickness, mm"), a("gas", Ty::Str, "Gas the job is cut with: its name or number (1 Nitrogen, 2 Air, 3 Oxygen, 4 Argon, 5 Water)"), a("level", Ty::Int, "Nesting level 1-5"), c("machine", MACHINES, "Machine type"),
        c("nestings", &["keep", "remove"], "What happens to nested sheets on a material/thickness change"),
        a("machine_spacing", Ty::Bool, "true = take the part gap and margin from the machine file for the (new) material and thickness (see machine-tech); gap/margin given here still win"),
        c("pick", &["size", "stock"], "What nest nests on: size = only this sheet size, the stock's sheets of it first (the default when w or h is given); stock = any size in stock, in the stock's order, then this size"),
    ] },
    Op { name: "nest", group: "Nesting", kind: Kind::Write, help: "Nest sheet parts only (Do All). For tube parts, use tube-info to review their features. Use tube-nest for bars. The sheets added by hand (sheet-add) stay: those with parts exactly as they are, the empty ones filled first, in their order; every other sheet is nested again (its cut lines and hand-picked cut order go). When the sheet stock has sheets or remnants for the job's material and thickness, they are taken in the stock's order (remnants first, then by size or priority; locked ones never), one sheet at a time, each filled by the best method; stock sheets below the minimum efficiency are dropped; with the window's options on, the best sheet combination and the best sheet format are searched within the maximum time (Sheet stock → Options; see stock mode=rules). The job's sheet list (sheet-list) comes first: a line with a number is all the job has of that sheet, the sheets added by hand of it included, and its counted lines are taken in the order that wastes least (list_order). With equal_sheets on, identical sheets (also those added by hand) come out as one sheet cut several times. The data says what the nesting took from each line of the sheet list (sheet_list: used, left), after it (stock_used, size_used, added_used), and the order it took the list in when not top to bottom (list_order, line numbers).", args: &[
        a("group", Ty::Bool, "Nest each part group in its own zone (default: the machine's CT1 setting)"), a("level", Ty::Int, "Nesting level 1-5 for this run (kept)"),
        c("stock", &["auto", "only", "off"], "auto (default): the window's Do All options (use the stock, then the job's own sheet when it runs out if that option is on); only: stock sheets only; off: every sheet the job's size"),
        a("equal_sheets", Ty::Bool, "Deal with equal sheets (default: the shop's Do All option, on unless turned off): a sheet whose layout the parts left fill again is cut several times (one nesting, its cycles) instead of nested again"),
        c("list_order", &["best", "listed"], "best: the counted lines of the job's sheet list in the order that places the most parts on the least sheet; listed: top to bottom (default: the shop's Do All option, best unless turned off)"),
    ] },
    Op { name: "sheet-add", group: "Nesting", kind: Kind::Write, help: "Add empty sheets to place parts on (the window's Add sheets with \"Empty in the job, to place parts by hand\" ticked, or Add nesting; without the tick the window puts the sheets on the job's sheet list: sheet-list mode=add): a stock sheet or remnant by reference, a size of its own, or the job's sheet. They stay while empty, and nest fills them first and keeps them as they are once they have parts (sheet-empty takes the parts off). as_needed=true adds one and puts the sheet on the job's sheet list so nest goes on with more of it. A whole stock sheet also becomes the job's sheet, as with Add nesting: nest then nests on its size (ST18), unless pick=false (the Add sheets window).", args: &[
        a("ref", Ty::Str, "Stock reference (see stock mode=list)"), a("w", Ty::Num, "Or: length X, mm"), a("h", Ty::Num, "Width Y, mm"),
        a("qty", Ty::Int, "How many empty sheets (default 1, at most 999)"), a("as_needed", Ty::Bool, "One empty sheet, then as many more as nest needs (on the job's sheet list)"),
        a("pick", Ty::Bool, "false: a whole stock sheet doesn't become the job's sheet (default true)"),
    ] },
    Op { name: "sheet-empty", group: "Nesting", kind: Kind::Write, help: "Take every part off a sheet (they're no longer nested; nest nests them again). A sheet added by hand stays, empty, for nest to fill; any other sheet goes.", args: &[r("sheet", Ty::Int, "Sheet number, from 1")] },
    Op { name: "sheet-change", group: "Nesting", kind: Kind::Write, help: "Change which sheet a nested sheet is (Sheets → Change data): another stock sheet or remnant, a size, or back to the job's sheet. Refused when a placed part would end up outside it. A whole stock sheet also becomes the job's sheet, as in the window: nest then nests on its size (ST18).", args: &[
        SHEET, a("ref", Ty::Str, "Stock reference"), a("w", Ty::Num, "Or: length X, mm"), a("h", Ty::Num, "Width Y, mm"), a("job_sheet", Ty::Bool, "true = back to the job's own sheet"),
    ] },
    Op { name: "sheet-delete", group: "Nesting", kind: Kind::Write, help: "Delete a nested sheet; its parts are no longer nested.", args: &[r("sheet", Ty::Int, "Sheet number, from 1")] },
    Op { name: "sheet-list", group: "Nesting", kind: Kind::Write, help: "The sheets the job has to nest on, with how many of each (the window's Add sheets, from + Sheet on the Nesting Explorer's \"Nest all will use\" bar or right-click the job): sizes of its own and stock sheets, remnants or drops. nest fills them first, its counted lines in the order that wastes least (a line with as many as needed keeps its place), then goes on as the Do All options say (the stock, then the job's sheet size); a line with as many as needed takes everything that fits on it. Adding the same sheet again adds to its line; a stock line may ask for at most what the stock has plus what the job holds (unless sheets with too little stock may be used). A line's number is all the job has of that sheet: the sheets added by hand of it (sheet-add) are among it. from_added turns the sheets added by hand into counts on the list (they leave the job, their parts wait for nest). Groups nested in zones don't use the list. Each line says how many sheets the job's current nesting took from it (used) and, with a number, how many are left (left); stock_used, size_used and added_used are the sheets after the list; all null when the job has no current nesting.", args: &[
        Arg { name: "mode", ty: Ty::Str, required: false, help: "list (default), add, remove, qty, move, clear or from_added (the sheets added by hand become counts on the list)", choices: &["list", "add", "remove", "qty", "move", "clear", "from_added"] },
        a("ref", Ty::Str, "add: a stock sheet, remnant or drop by reference (see stock mode=list)"), a("w", Ty::Num, "add: or a size of its own, length X, mm"), a("h", Ty::Num, "add: width Y, mm"),
        a("qty", Ty::Int, "add / qty: how many sheets (default 1 for add); leave out with as_needed=true"), a("as_needed", Ty::Bool, "add / qty: as many as needed instead of a number"),
        a("line", Ty::Int, "remove / qty / move: the line, from 1"), a("to", Ty::Int, "move: the place to move it to, from 1"),
    ] },
    Op { name: "sheet-cycles", group: "Nesting", kind: Kind::Write, help: "How many times a nested sheet is cut (its cycles, Sheets → Cycles): one layout run as several identical sheets. Its parts count as nested and its stock sheet as taken that many times over (the stock follows on save or stock-book), and edits to the sheet change every cycle. Raising it is refused beyond what the parts left fill (raise their quantities first) or, for a stock sheet, what the stock has free; lowering gives the parts back. Without cycles it says how many it is cut now and the most it can be.", args: &[
        r("sheet", Ty::Int, "Sheet number, from 1"), a("cycles", Ty::Int, "How many times to cut it, from 1"),
    ] },
    Op { name: "clear-sheets", group: "Nesting", kind: Kind::Write, help: "Take every part off the sheets.", args: &[] },
    Op { name: "compact", group: "Nesting", kind: Kind::Write, help: "Slide every part on a sheet left, then down, along the real contours, to leave one big remnant.", args: &[SHEET] },
    Op { name: "renest-sheet", group: "Nesting", kind: Kind::Write, help: "Nest one sheet again: only the parts already on it, on the same sheet (or remnant), by the job's automatic level; the other sheets stay as they are. Its cut lines and hand-picked cut order go (the automatic remnant line comes back if \"generate remnants after nesting\" is on). Refused, with the sheet unchanged, if they don't all fit back on it. Use nest to re-nest the whole job.", args: &[
        SHEET, a("group", Ty::Bool, "Nest each part group on the sheet in its own zone (default: the machine's CT1 setting, as nest)"),
    ] },
    Op { name: "place", group: "Nesting", kind: Kind::Write, help: "Place one copy of a part on a sheet: at x,y (lower-left of its box), or without x,y at the first free spot (lowest, then leftmost). Beyond the ordered quantity the order grows by one.", args: &[
        PART, a("sheet", Ty::Str, "Sheet number from 1, or \"new\" (default: sheet 1, a new one if there is none)"), a("x", Ty::Num, "X of the box's lower-left corner, mm"), a("y", Ty::Num, "Y, mm"),
        a("angle", Ty::Int, "0, 90, 180 or 270"), a("mirror", Ty::Bool, "Mirrored"),
    ] },
    Op { name: "move", group: "Nesting", kind: Kind::Write, help: "Move a placed part (item) or several together (items) to x,y (the lower-left of their box) or by dx,dy (refused when it would collide or leave the sheet).", args: &[SHEET, ITEM_ONE, ITEMS, a("x", Ty::Num, "New X"), a("y", Ty::Num, "New Y"), a("dx", Ty::Num, "Move by X"), a("dy", Ty::Num, "Move by Y")] },
    Op { name: "slide", group: "Nesting", kind: Kind::Write, help: "Slide placed parts left, right, up or down together: by a distance (stops early at the next part or the margin, never overlapping), or without `by` all the way until they meet the next part at the part gap (along the real contours) or the sheet margin — the original's Ctrl+arrow / Alt+arrow moves.", args: &[
        SHEET, ITEM_ONE, ITEMS,
        Arg { name: "dir", ty: Ty::Str, required: true, help: "Direction", choices: &["left", "right", "up", "down"] },
        a("by", Ty::Num, "Distance in mm (omit = to the end)"),
    ] },
    Op { name: "spread", group: "Nesting", kind: Kind::Write, help: "Spread placed parts apart, or pull them together: every gap between neighbouring columns (and rows) of the parts changes by the same distance. how=out explodes them evenly from their middle (wide = sideways only, tall = up and down only); left/right/up/down spreads them toward that side, the column or row on the other side staying put. Stops where a part would meet the sheet margin or another part at the part gap — the Spread buttons and Shift + arrow keys on the sheet.", args: &[
        SHEET, ITEM_ONE, ITEMS,
        Arg { name: "how", ty: Ty::Str, required: false, help: "out (default: explode evenly), wide, tall, left, right, up or down", choices: &["out", "wide", "tall", "left", "right", "up", "down"] },
        a("by", Ty::Num, "How much each gap grows (or shrinks with together), mm (omit = as far as there is room)"),
        a("together", Ty::Bool, "Pull the parts together instead (each gap shrinks, down to the part gap)"),
    ] },
    Op { name: "rotate", group: "Nesting", kind: Kind::Write, help: "Turn a placed part to its next allowed quarter turn (counter-clockwise), or with back=true to its previous one (clockwise), where there is room.", args: &[
        SHEET, ITEM, a("back", Ty::Bool, "Turn to the previous allowed turn (clockwise) instead of the next"),
    ] },
    Op { name: "turn", group: "Nesting", kind: Kind::Write, help: "Turn placed parts together about the centre of their box, by any angle (angle) or so the first of them sits at an angle (to) — the turn bar on the sheet; when the turned group would overlap a part or leave the sheet it moves to the nearest free spot. Angles other than 0/90/180/270° need parts that may turn 90°.", args: &[
        SHEET, ITEM_ONE, ITEMS,
        Arg { name: "angle", ty: Ty::Num, required: false, help: "Turn by this many degrees: positive counter-clockwise, negative clockwise (default 90; any angle, e.g. 15 or -32.5)", choices: &[] },
        a("to", Ty::Num, "Instead of angle: turn so the first of the parts sits at this angle (degrees, counter-clockwise from as drawn); the others turn with it"),
    ] },
    Op { name: "mirror", group: "Nesting", kind: Kind::Write, help: "Mirror placed parts together about the centre of their box: axis x = left↔right (default), y = top↔bottom; moved to the nearest free spot when needed.", args: &[
        SHEET, ITEM_ONE, ITEMS,
        Arg { name: "axis", ty: Ty::Str, required: false, help: "x = left↔right (default), y = top↔bottom", choices: &["x", "y"] },
    ] },
    Op { name: "copy", group: "Nesting", kind: Kind::Write, help: "Copy a placed part (item), or several keeping their layout (items), into the first free spot on its sheet. Copies use pieces still to place first; only a piece beyond the order makes it grow by one.", args: &[SHEET, ITEM_ONE, ITEMS] },
    Op { name: "repeat", group: "Nesting", kind: Kind::Write, help: "Repeat a pattern (Ctrl+C on the sheet): copies of placed parts (items), keeping their layout, into the first free spots on their sheet. Copies use the pieces still to place, so the order doesn't grow. Without times it makes as many whole copies as the pieces left allow. A copy that needs more pieces than are left is refused unless extras says what to do: true places it whole and the order grows by the pieces beyond it; false places only the pieces left.", args: &[
        SHEET, ITEM_ONE, ITEMS,
        a("times", Ty::Int, "How many copies (default: as many whole copies as the pieces left allow, plus one with the rest when extras is given)"),
        a("extras", Ty::Bool, "For a copy short of pieces: true = add extras to the order, false = place only the pieces left (default: refuse, saying how many are short)"),
    ] },
    Op { name: "unplace", group: "Nesting", kind: Kind::Write, help: "Take one placed part off its sheet.", args: &[SHEET, ITEM] },
    // --- technology ---
    Op { name: "leads", group: "Technology", kind: Kind::Write, help: "Lead-ins: auto (placed by contour class — round, rectangular or other part or hole: round ones at the keypad position's angle, rectangles at its corner or nearest side, other shapes at the nearest valid corner, else the middle of the nearest long-enough line), machine (lengths and position from the machine's CT1), smooth (set enabled=true or false for this process), or delete. on=holes or on=outline does auto, smooth or delete on those cuts alone: the other side keeps the leads it has (part-info's tech shows hole_leads / outline_leads).", args: &[
        Arg { name: "mode", ty: Ty::Str, required: true, help: "auto, machine, smooth or delete", choices: &["auto", "machine", "smooth", "delete"] }, PARTS,
        a("enabled", Ty::Bool, "smooth only: true pairs tangent arcs on automatic leads for the current sheet process, false restores the base shapes. Keeps separate lengths, missing exits and hand edits."),
        c("type", LEADS, "auto: lead type (default machine = the machine's lead tables per contour class and quality; line = inclined)"), a("position", Ty::Int, "auto: keypad position 1-9 (1 bottom-left, 5 nearest origin (drawing for a loose part, sheet for the first copy cut), 9 top-right; default 1)"),
        Arg { name: "on", ty: Ty::Str, required: false, help: "auto / smooth / delete: which cuts — all (default), holes (inside contours) or outline (the outside contour)", choices: &["all", "holes", "outline"] },
    ] },
    Op { name: "lead-at", group: "Technology", kind: Kind::Write, help: "Start a contour on one element of a part (see part-info for element numbers): by the third of a line nearest `at`, else at its middle.", args: &[PART, r("element", Ty::Int, "Element number from part-info"), a("at", Ty::Points, "Pick point \"x,y\" in part mm (optional)")] },
    Op { name: "lead-edit", group: "Technology", kind: Kind::Write, help: "Change one contour's lead by hand, as the Part view does. type= gives it its own shape (clicking the lead and picking one); it keeps where it starts and about how far it reaches. The lengths and angles move its ends, as dragging them does: the lead-in's pierce and/or the lead-out's end, each as a length (mm, straight from where it meets the contour) and an angle from the contour into the scrap (lead-in: measured from the contour behind its start; lead-out: from the contour ahead; 90 = square off it). The contour keeps its start and lead type, and an arc lead keeps its arc into the contour; what you leave out stays as it is cut now (part-info lists each contour's lead_in / lead_out and the angles it can take). at=\"x,y\" (part mm) slides where the lead meets the contour to the nearest point of it, as dragging the lead's foot does; the lead keeps its shape and angles. mode=add puts a lead starting exactly at at= (a contour without one gets the part's shape at the machine table's length); mode=remove cuts the contour without a lead, piercing on it. Every piece of the part type gets it. same=true (All the same contours) puts the lead on every hole of the same shape too (moved, not turned or mirrored; part-info's lead_same_as shows which share it), at the same place on each; without lengths or angles it shares the lead the contour has now. Sharing replaces their own moved leads and starts picked on an element; a hole given its own lead or start afterwards keeps that. mode=reset puts the contour's lead back (one it shares goes from all of them; with same=true the leads of every hole like it go too; without contour: every lead of the part).", args: &[
        PART, a("contour", Ty::Int, "Contour number from part-info"),
        a("in_length", Ty::Num, "Lead-in: mm from the start to the pierce"), a("in_angle", Ty::Num, "Lead-in: degrees from the contour behind the start, into the scrap"),
        a("out_length", Ty::Num, "Lead-out: mm from where it leaves the contour to its end"), a("out_angle", Ty::Num, "Lead-out: degrees from the contour ahead, into the scrap"),
        a("same", Ty::Bool, "Every hole of the same shape too (default false)"),
        Arg { name: "type", ty: Ty::Str, required: false, help: "Give this one lead its own shape, keeping where it starts and about how far it reaches (ends moved by hand go): machine = the machine table's lead for the contour; perpendicular, line, arc, line-arc, corner", choices: LEADS },
        a("at", Ty::Points, "Where on the contour its lead starts, \"x,y\" in part mm: set moves the lead's start there, add puts a lead there"),
        Arg { name: "mode", ty: Ty::Str, required: false, help: "set (default), add (a lead at at=), remove (no lead) or reset", choices: &["set", "add", "remove", "reset"] },
    ] },
    Op { name: "joints", group: "Technology", kind: Kind::Write, help: "Space micro-joints around eligible cuts, holes too. With contours, override one part's settings on those features. Check part-info for fitted counts, including hand picks. Whole-part auto keeps overrides and whole-part delete clears everything.", args: &[
        Arg { name: "mode", ty: Ty::Str, required: true, help: "auto, delete (including hand picks), or reset (use part settings on these contours)", choices: &["auto", "delete", "reset"] }, PARTS,
        a("contours", Ty::Str, "Closed cuts from part-info, e.g. 1,3 or 2-4. Give one part with parts=. Up to 32 overrides per part"),
        a("count", Ty::Int, "auto with contours: target 1–999 joints per feature instead of spacing"),
        a("every", Ty::Num, "auto: one per this many mm, rounded up and limited by size. With contours give every (0.1–5000 mm) or count. Otherwise defaults to part or machine spacing"),
    ] },
    Op { name: "machine-tech", group: "Technology", kind: Kind::Read, help: "Which material × thickness section of the machine's technology file applies to the job (or to another material/thickness/gas), picked by the job's material, thickness and gas, and the values it gives: lead and joint tables, joint gap, pierce radius, kerf, part gap and margins (compare with the sheet's; take them with set-sheet machine_spacing=true), the cutting speeds, pierce times and time settings that time the job (from the machine's technology table and time file), and the machine's 12 cut qualities by name and colour (offered = listed in the window's pickers).", args: &[
        a("material", Ty::Str, "Look at this material instead of the job's (name or number)"), a("thickness", Ty::Num, "Look at this thickness instead of the job's, mm"),
        a("gas", Ty::Str, "Look at this gas instead of the job's (name or number: 1 Nitrogen, 2 Air, 3 Oxygen, 4 Argon, 5 Water)"),
    ] },
    Op { name: "qualities", group: "Technology", kind: Kind::Read, help: "What each of the machine's 12 cut qualities means for the job's sheet (or another material/thickness/gas): its name (the shop's from Settings → Machines, else the machine file's), the shop's note on what it is for, the speed and pierce mode the machine's technology table gives it, which contour sizes Auto (the machine's size bands) cuts at it, whether it is the fallback quality or the one LC5 programs mark with, and what Auto does for this sheet. Read it before choosing a quality with contour-tech, set-tech or cut ranges.", args: &[
        a("material", Ty::Str, "Look at this material instead of the job's (name or number)"), a("thickness", Ty::Num, "Look at this thickness instead of the job's, mm"),
        a("gas", Ty::Str, "Look at this gas instead of the job's (name or number: 1 Nitrogen, 2 Air, 3 Oxygen, 4 Argon, 5 Water)"),
    ] },
    Op { name: "compensation", group: "Machining", kind: Kind::Write, help: "Kerf compensation: how the beam is kept half a kerf on the scrap side of each cut — control (the program writes G41/G42 and the corrector number, the CNC offsets) and/or system (the program carries the already-offset path). Shows the machine's settings, the job's choice and, per contour of a sheet, its side, corrector and radius, plus the contours system compensation can't cut (holes no bigger than the kerf, slots narrower than it). control/system set the job's choice (on, off, or machine = the machine file's).", args: &[
        c("control", &["on", "off", "machine"], "Control compensation (G41/G42 + corrector) for this job"),
        c("system", &["on", "off", "machine"], "System compensation (offset path) for this job"),
        SHEET,
    ] },
    Op { name: "joint-at", group: "Technology", kind: Kind::Write, help: "A micro-joint in the middle of each listed element of a part (see part-info).", args: &[PART, r("elements", Ty::Str, "Element numbers, e.g. \"2,5\"")] },
    Op { name: "loops", group: "Technology", kind: Kind::Write, help: "Loops at sharp outer corners on or off.", args: &[r("on", Ty::Bool, "true = add loops, false = remove"), PARTS, a("size", Ty::Num, "Loop size, mm")] },
    Op { name: "shred", group: "Technology", kind: Kind::Write, help: "Shred cutouts: cut lines through the scrap inside a part's cutouts (holes, slots, letters, any closed cut inside the outline) just before each cutout, so the scrap falls out in pieces instead of one slug that can tip up into the head. Lines follow the cutout's own shape, stay one kerf clear of every edge and end one kerf from it, so the cutout's cut frees the pieces. Each is pierced in the scrap with a short lead. A shredded cutout takes no nested parts; one that already holds a part on a sheet is left whole there (verify says so). auto: shred every cutout bigger than larger (keeps cutouts set by hand). delete: no shred lines at all. on/off/reset with contours: shred these cutouts, keep them whole, or back to auto. The answer lists each part's shredded cutouts (part-info contour numbers) and line counts; part-info shows shred, shred_by_hand and shred_lines per cutout.", args: &[
        Arg { name: "mode", ty: Ty::Str, required: true, help: "auto, delete, or with contours on, off or reset", choices: &["auto", "delete", "on", "off", "reset"] }, PARTS,
        a("contours", Ty::Str, "on/off/reset: cutouts from part-info, e.g. 1,3 or 2-4. Give one part with parts=. Up to 32 set by hand per part"),
        c("pattern", &["grid", "cross"], "grid = lines both ways (small square pieces, the default); cross = lines across the cutout's longer way (strips)"),
        a("piece", Ty::Num, "Largest piece: lines no further apart than this, mm (5–1000, default 25.4 = 1 in)"),
        a("larger", Ty::Num, "auto: shred cutouts whose box is longer than this either way, mm (default 25.4 = 1 in; 0 = every cutout bigger than a piece)"),
        a("lead", Ty::Num, "Lead from each line's pierce to the line, mm (0–25, default 3; 0 = pierce at the line's end, one kerf from the part's edge)"),
    ] },
    Op { name: "cut-tech", group: "Technology", kind: Kind::Write, help: "Own technology with the defaults (own), back to the sheet's automatic technology (delete), or cut quality by contour size (ranges).", args: &[
        Arg { name: "mode", ty: Ty::Str, required: true, help: "own, delete or ranges", choices: &["own", "delete", "ranges"] }, PARTS,
        a("ranges", Ty::Str, "ranges: up to 3 \"from-to:quality\" by equivalent radius in mm, quality 1-12, e.g. \"0-5:1,5-20:2\" (empty = off). Upper limits are excluded. The first matching row wins. Check warnings for gaps below the first start, empty ranges and overlaps."),
    ] },
    Op { name: "tech-set", group: "Technology", kind: Kind::Write, help: "Set technology values on parts directly (the technology settings windows).", args: &[
        PARTS, a("lead_in", Ty::Num, "Lead-in length, mm"), a("lead_out", Ty::Num, "Lead-out length, mm"), c("lead_type", LEADS, "Lead shape"), a("position", Ty::Int, "Keypad position 1-9 (5 nearest origin (drawing for a loose part, sheet for the first copy cut))"),
        a("corner_start", Ty::Bool, "Start at the nearest valid corner"), a("overlap", Ty::Num, "Cut past the start before the lead-out, mm"),
        a("micro_joints", Ty::Int, "Joints per outside contour"), a("joint_width", Ty::Num, "Joint gap, mm"), c("joint_type", JOINTS, "Joint type"),
        a("joint_lead", Ty::Num, "Joint lead length, mm"), a("joint_angle", Ty::Num, "Joint lead angle, degrees"), a("joint_every", Ty::Num, "Automatic joints: one per this many mm of each contour, holes too (0 = use micro_joints)"),
        a("joint_lead_out", Ty::Num, "Joint lead-out distance, mm (default: the same as joint_lead). 0 = none"),
        a("loops", Ty::Bool, "Loops at sharp corners"), a("loop_size", Ty::Num, "Loop size, mm"), c("quality", QUALITIES, "Cut quality: the machine's quality 1-12 for every contour the part's size ranges don't set, or auto = the machine's size bands decide"),
    ] },
    Op { name: "text", group: "Technology", kind: Kind::Write, help: "Add a text along the bottom of parts, centred and made smaller when it doesn't fit, or delete all their texts. Kinds: mark = engraved as typed; special = engraved too, with #REF #QTY #MAT #THK #NUM filled in from the part; note = not machined. The answer gives the height it was made, its box on the part and the contours it comes within 1 mm of, with a height that is clear when it touches one. A marking text is never made smaller than the shop's smallest (smaller letters burn shut): when it can't be clear at that height it is refused, and it is a question for the programmer.", args: &[
        Arg { name: "mode", ty: Ty::Str, required: true, help: "add or delete", choices: &["add", "delete"] }, PARTS,
        a("text", Ty::Str, "add: the text"), a("area", Ty::Str, "add: where the print shows the text, as a box on the part: \"x1,y1,x2,y2\" in mm from the part's lower-left corner (as part-info gives its boxes; a print in inches × 25.4). The text is put level in the middle of the box, as tall as fits it and is clear of holes, marks and bend lines, never under the shop's smallest. Left out, the text goes along the bottom of the part"), a("height", Ty::Num, "add: capital height, mm. Left out, a marking text is made as tall as is clear of the part's holes, marks and bend lines, from 8 mm down to the shop's smallest; given, it is made that high and the answer says what it touches"), a("min_height", Ty::Num, "add: the smallest marking text for this call, mm (default: Settings → General → Marking text, 2 mm until the shop sets it)"), c("kind", TEXTS, "add: text kind (default special)"),
    ] },
    // --- machining ---
    Op { name: "cut-order", group: "Machining", kind: Kind::Write, help: "Manual cutting order: pick the contour nearest x,y (cut first, from there); take whole parts (parts: one copy at x,y, placed parts in the order given, the parts a sweep along points passes in the order it passes them, or the parts wholly inside a box (with touching, every part it touches) in the automatic order; each cut whole in its own cut order, after the picks before it; parts the picks already finish are skipped; the rest of the sheet follows automatically); undo the last pick or the last parts command; or clear them (all automatic).", args: &[
        Arg { name: "mode", ty: Ty::Str, required: true, help: "pick, parts, undo or clear", choices: &["pick", "parts", "undo", "clear"] }, SHEET,
        a("x", Ty::Num, "pick or parts: X on the sheet, mm"), a("y", Ty::Num, "pick or parts: Y, mm"), a("reverse", Ty::Bool, "pick: cut it the other way"), a("tol", Ty::Num, "Edge tolerance in mm (default 5 for contours and sweeps, 0 for a whole part at x,y)"),
        a("items", Ty::Str, "parts: placed parts in the order to cut them, e.g. \"3,1,2\" (#n as in info/render; 4-2 is 4, 3, 2)"),
        a("points", Ty::Points, "parts: a sweep \"x,y;x,y;…\" in sheet mm: start on a part or empty sheet, then take parts in the order passed. Use tol=0 for only the parts crossed"),
        a("box", Ty::Points, "parts: two opposite corners \"x,y;x,y\" in sheet mm: the parts wholly inside, in the sheet's automatic order"),
        a("touching", Ty::Bool, "parts with box: take every part the box touches, not only those wholly inside (as a box dragged to the left on the sheet)"),
    ] },
    Op { name: "remnant", group: "Machining", kind: Kind::Write, help: "Cut off the remnant: auto (the automatic remnant line in the shape set in the Sheet Remnants options; with standard drops on there, the leftover is cut into the shop's standard drop sizes, biggest first, and what no drop takes goes with the skeleton), drops (list the ways the leftover can be cut into standard drops, each with its drops and how much of the leftover they use; layout=N cuts it that way), exact (stepped around the parts), or a line at x= or y=. New remnant lines replace the sheet's old ones.", args: &[
        Arg { name: "mode", ty: Ty::Str, required: true, help: "auto, drops, exact or line", choices: &["auto", "drops", "exact", "line"] }, SHEET,
        a("round", Ty::Bool, "exact: round the corners (default true)"), a("x", Ty::Num, "line: vertical line at X"), a("y", Ty::Num, "line: horizontal line at Y"),
        a("layout", Ty::Int, "drops: cut the leftover the Nth way listed (1 is what auto does with standard drops on); without it, only list them"),
        a("sizes", Ty::Str, "drops: sizes to use instead of the shop's standard drops, mm, either way round: \"1524x1219,610x610\""),
    ] },
    Op { name: "cut-line", group: "Machining", kind: Kind::Write, help: "Draw a cut path through the gaps (edge to opposite edge = remnant line); or delete one.", args: &[
        SHEET, a("points", Ty::Points, "Path \"x,y;x,y;…\" in sheet mm"), a("delete", Ty::Int, "Delete cut line number N instead"),
    ] },
    Op { name: "ready", group: "Machining", kind: Kind::Read, help: "Is this PC, and the job, ready for its programs to be written? One list (AG18). For this PC: the Library, the machine the programs are written for and its files, the folder its programs go to, the order system. For the job (the open one, or job=; none: this PC alone): its material and the machine's table for it, every ordered piece on a sheet, Verify Machining on every sheet, every sheet's program written and read back (the mark check: no mark, bend line or uncut line cut), and the programmer's review. Each line is ok, a note to pass on to the person, or to fix, and says who fixes it: you, with the operation to use, or a person, with where in the window. verdict: ready (nothing left to fix), fix (yours to fix) or person (your part is done and a person has to act; ready_for_review when only the programmer's review is left). Run it before export, which writes what is on the sheets even when ordered parts aren't on one: verify alone doesn't know what was ordered. It changes nothing.", args: &[MACHINE] },
    Op { name: "verify", group: "Machining", kind: Kind::Read, help: "Verify Machining: pierces in the scrap, holes before outsides, missing leads, parts outside the sheet, parts closer than the safe distance.", args: &[
        a("sheet", Ty::Str, "Sheet number or \"all\" (default all)"), a("safe", Ty::Num, "Safe distance, mm (default: the part gap; 0 = don't check)"),
    ] },
    Op { name: "program", group: "Machining", kind: Kind::Read, help: "The CNC program of a sheet (the active machine's post: G-code, an LC5 set, a ByStar Fiber laser's .ccp cut program as it goes into its .bvc (export writes the .bvc), or an OMAX .omx path file), returned and optionally written to a file. machine= writes it for another of the machines in Settings for this call only (AG4).", args: &[SHEET, a("out", Ty::Path, "Also write it here"), MACHINE] },
    Op { name: "export", group: "Machining", kind: Kind::Read, help: "Write sheet programs only. Tube CNC export is not available. Write every sheet's program (G-code, BLM LC5 sets, ByStar Fiber .bvc jobs — identical sheets share one nest, run as often as they are cut — or OMAX .omx path files) and a CSV parts report into <folder>\\<job>, the folder being the machine's own programs folder (Settings → Machines), else the export folder (EXP3). Never sends anything to the machine. machine= writes them for another of the machines in Settings for this call only (AG4). machines= writes the same sheets for several machines of the job's process at once (when one is busy, another cuts them), each into its own programs folder: the machine in use as always, every other one checked first with its own technology (its technology file and table for the material, Verify machining with its lead-ins, micro-joints, part gap and margin); one that can't take the nest as it is gets nothing and says why, the others are still written (EXP4, EXP5). Without dir=, this job's programs left by an earlier export in another machine's folder are removed, so a sheet is never cut on two machines (EXP6).", args: &[a("dir", Ty::Path, "Folder (default: the machine's programs folder, else Settings → export folder, else Documents\\Sheet Nesting); with machines=, one machine only"), MACHINE, a("machines", Ty::Str, "Several machines to write for, each into its own programs folder: numbers or names as `machines` lists them, e.g. 1,2 (or a JSON list); not with machine=")] },
    Op { name: "nest-report", group: "Machining", kind: Kind::Read, help: "Write the nest report: a PDF with a page for each different sheet of the job (NP1). It shows the sheet with its parts numbered, its size, the material and thickness, how many times it is cut, and each part number with its quantity per sheet and in all. The same figures come back as data. For the shop floor, or to attach to the work order in the order system. An existing file is replaced. Changes nothing in the job and sends nothing.", args: &[
        r("out", Ty::Path, "The .pdf file to write"), c("paper", &["a4", "letter"], "Default: letter when Settings are in inches, else a4"),
    ] },
    // --- stock ---
    Op { name: "stock", group: "Stock", kind: Kind::Global, help: "The sheet stock (the Library folder's Sheets\\stock.json, shared with the window's Sheet stock): list sheets and remnants (each with who changed it last and when: changed_by, changed_at in this PC's local time), create a sheet, add or remove quantity (0 deletes), lock or unlock, edit, delete, or read the Do All / Sheet Remnants options (rules; set in the window). Every change is recorded as this PC's user, marked (agent).", args: &[
        Arg { name: "mode", ty: Ty::Str, required: true, help: "What to do", choices: &["list", "create", "add", "remove", "block", "unblock", "edit", "delete", "rules"] },
        a("ref", Ty::Str, "Sheet reference (create: optional, else the next number; block/unblock: optional, else every listed sheet)"),
        a("material", Ty::Str, "list/create/block: material name or number"), a("thickness", Ty::Num, "list/create/block: thickness, mm"),
        a("w", Ty::Num, "create/edit: length X, mm"), a("h", Ty::Num, "create/edit: width Y, mm"), a("qty", Ty::Int, "create/add/remove: how many (default 1)"),
        a("priority", Ty::Int, "create/edit: 1 is used first when ordering by priority"), a("blocked", Ty::Bool, "create/edit: locked — never used by Do All"),
        a("user1", Ty::Str, "create/edit: user data 1"), a("user2", Ty::Str, "create/edit: user data 2"), a("user3", Ty::Str, "create/edit: user data 3"),
        a("min_w", Ty::Num, "list: shortest length"), a("max_w", Ty::Num, "list: longest length"), a("min_h", Ty::Num, "list: narrowest width"), a("max_h", Ty::Num, "list: widest width"),
        a("show_zero", Ty::Bool, "list: also items at quantity 0"), a("remnants", Ty::Str, "list: \"only\", \"none\" or \"all\" (default)"),
    ] },
    Op { name: "stock-book", group: "Stock", kind: Kind::Write, help: "Book the job against the stock, as the window does when it saves a job: take the sheets its nestings use out of stock and store the remnants its remnant lines leave (named <sheet>-<n>, or by refs=; below the minimum area they are scrap). A sheet whose remnant lines changed since gets its remnants made again, unless one of them has been used. Once booked, every later change keeps the stock in step. When a sheet the job is nested on has gone (another PC or job took it), nothing is booked and the reply says who took it and when: nest again to use what's in stock now. release gives the sheets back and takes its unused remnants out again. A job file that is a library job (opened from the Library, or saved into it) isn't booked or released here: its sheets are booked when it's saved into the Library (library mode=save-job, or the window's Save to library), and a booked job file saved into the Library hands its booking to the record (LB10).", args: &[
        Arg { name: "mode", ty: Ty::Str, required: true, help: "book, release or status", choices: &["book", "release", "status"] },
        a("refs", Ty::Str, "book: references for the new remnants, comma-separated, in the order status lists them (default: numbered <sheet>-<n>)"),
    ] },
    // --- the shared Library ---
    Op { name: "material", group: "Library", kind: Kind::Global, help: "The material list, the same on every PC that shares the Library (kept in its Sheets folder, beside the stock; on a PC with no Library, in its settings folder): list every material (its number, name, other names, standard, kind, weight per volume, name and code in programs, machine-file key, and which of those are its standard's), add one from a standard of the material catalogue (its 34 standards are in list: standards; the material is named as the standard unless a name is given, and its weight per volume, machine-file key and name and code in programs are the standard's until it has its own) or a blank one (a name only, on standard 0010), each taking the next number, never one given before; edit one, or delete one. Settings → Materials does the same, all of a page's changes saved together. Renaming (edit name=…) changes nothing else: jobs, parts and stock point at the material's number, show the new name and are left as they are until next saved. Delete is refused for 0 mild steel, 1 stainless steel and 2 aluminium (rename them instead), and while a saved job, library part, stock sheet or remnant in the Library, or the job open in this session, uses the material; the refusal counts each and names the first few. A deleted material's number is never given again. Each name and other name means one material: one already used, whatever its capitals or spaces, is refused, naming the material that has it. Jobs, stock and library parts name a material by its name, another name or its number (0 mild steel, 1 stainless steel, 2 aluminium as always). Changes are made under the Library's write lock and refused while it can't be reached. Before the first change, the list is this PC's three materials from Settings → Materials.", args: &[
        Arg { name: "mode", ty: Ty::Str, required: true, help: "What to do", choices: &["list", "add", "edit", "delete"] },
        a("material", Ty::Str, "edit, delete: the material to change or delete: its name, another name or its number"),
        a("name", Ty::Str, "add: the new material's name (e.g. \"DEMO 316 Stainless\"; needed without a standard, else the standard's name); edit: its new name"),
        a("standard", Ty::Str, "add, edit: the standard of the catalogue it is based on: its number (e.g. 0110) or name (see list: standards; \"mild steel\", \"stainless\" and \"aluminium\" as always); it gives the kind, the weight per volume and every value the material has none of its own for. add without it: a blank material"),
        a("other_names", Ty::Str, "add/edit: other names it goes by, comma-separated (grades, norms, shop names); edit: replaces them all"),
        a("density", Ty::Num, "add/edit: its own weight per volume, g/cm³ (\"standard\" or empty: its standard's)"),
        a("program_name", Ty::Str, "add/edit: its own name in machine programs (\"standard\": its standard's)"),
        a("program_code", Ty::Str, "add/edit: its own code in machine programs (\"standard\": its standard's)"),
        a("machine_ref", Ty::Str, "add/edit: its own key in the machine file's material and thickness sections, a catalogue number or the name the file uses; empty = its name in programs; \"standard\": its standard's"),
        a("find", Ty::Str, "list: text typed as into the window's Material ▾: groups (the materials by kind) then holds only those whose name or one of whose other names holds every word typed, in any order, ignoring case and accents; materials stays the whole list"),
    ] },
    Op { name: "library-check", group: "Library", kind: Kind::Global, help: "The two-PC Library check (run it on two or more programming PCs at once before sharing one Library folder): saves made-up DEMO-CHECK jobs and library parts, saves over them again and changes the sheet stock in a loop in a test folder, tagged with this PC's name, then checks that everything this run and every other run saved there is present and whole, and reports PASS or FAIL in plain words. Only an empty folder (made if missing) or one it made itself; a real Library is refused. `nestpro library-check <folder> --minutes 10 --text`.", args: &[
        r("folder", Ty::Path, "The test folder: empty or missing, or one the check made before (e.g. a folder next to the Library on the share). Never the Library itself"),
        a("minutes", Ty::Num, "How long to keep saving, minutes (default 1)"), a("rounds", Ty::Int, "Stop after this many rounds instead (each round: 2 job saves, 2 library part saves, 1 stock change)"),
        a("pc", Ty::Str, "Name to tag this run with (default: this PC's name)"),
    ] },
    Op { name: "job-folders", group: "Library", kind: Kind::Global, help: "The Library's job folders, the same on every PC that shares the Library (the Job Explorer's Library section): list the tree (each folder's path and #number, what it holds, and every job's folder and programming stage), move a job or all jobs in a folder and its subfolders between WIP and Saved without changing folders or booking sheets (stage), make a folder (new), change a folder's name (rename), delete an empty folder (delete), or move a saved job or a folder into another folder or to the top (move). Folder names are unique within their folder, without case (error 9); a folder never goes into itself or one of its own folders; a folder that still holds jobs or folders isn't deleted.", args: &[
        Arg { name: "mode", ty: Ty::Str, required: true, help: "What to do", choices: &["list", "new", "rename", "delete", "move", "stage"] },
        a("folder", Ty::Str, "The folder: its path from the top, names separated by / (\"Acme/2026-11\", without case), or #<number> from list. new: the folder to make it in (default: the top); rename, delete: the folder; move: the folder to move. stage: all jobs in this folder and its subfolders"),
        a("name", Ty::Str, "new: the new folder's name (default \"New folder\", then \"New folder (1)\"…); rename: its new name"),
        a("saved_job", Ty::Str, "move or stage: the saved job to move: its reference (JOB000012) or record number from list, or its name when no other saved job has it"),
        c("stage", &["wip", "saved"], "stage: wip for programming, saved to file it. Shared by all PCs. Save any edits with library mode=save-job first."),
        a("to", Ty::Str, "move: where to: a folder's path or #<number>, or \"/\" for the top of the Library"),
    ] },
    Op { name: "part-folders", group: "Library", kind: Kind::Global, help: "The Library's part folders, apart from its job folders and the same on every PC that shares the Library (the Library window's Products tab): list the tree (each folder's path and #number, what it holds, and every library part's folder), make a folder (new), change a folder's name (rename), delete an empty folder (delete), or move a library part or a folder into another folder or to the top (move). A part saved into the Library for the first time goes into the part folder named like its job's folder (`library save-part`). Folder names are unique within their folder, without case (error 9); a folder never goes into itself or one of its own folders; a folder that still holds parts or folders isn't deleted.", args: &[
        Arg { name: "mode", ty: Ty::Str, required: true, help: "What to do", choices: &["list", "new", "rename", "delete", "move"] },
        a("folder", Ty::Str, "The folder: its path from the top, names separated by / (\"Acme/2026-11\", without case), or #<number> from list. new: the folder to make it in (default: the top); rename, delete: the folder; move: the folder to move"),
        a("name", Ty::Str, "new: the new folder's name (default \"New folder\", then \"New folder (1)\"…); rename: its new name"),
        a("library_part", Ty::Str, "move: the library part to move: its reference (SHP000012) or record number from list, or its name when no other library part has it"),
        a("to", Ty::Str, "move: where to: a folder's path or #<number>, or \"/\" for the top of the Library"),
    ] },
    // --- looking at it ---
    Op { name: "render", group: "View", kind: Kind::Read, help: "Draw a sheet (parts, numbers, cut path, leads, joints, cut lines) or one part (numbered elements, leads, joints) to PNG or SVG; or a tube part (tube=) as a solid with its cut-outs and cut paths and its faces named, or its faces laid out flat with the features numbered (view=unrolled); with run=, partway through its cutting run. view=3d draws a sheet's cutting run as a solid (SM5): the plate at its real thickness with the cuts made so far open through it, the head over the point it cuts (leaning on a bevel), and the parts nothing holds lifted out; run= picks the moment, and the reply gives the step, the head's X / Y and lean, and how many contours are cut and parts free.", args: &[
        a("sheet", Ty::Int, "Sheet number (default 1)"), a("part", Ty::Parts, "Draw this part instead of a sheet"), a("out", Ty::Path, "File to write (.png or .svg; default next to the job)"),
        a("size", Ty::Int, "Image width in pixels (default 1400)"), a("path", Ty::Bool, "Show the cut path, leads and order (default true)"),
        a("tube", Ty::Str, "Draw this tube part instead: its number (from 1, as tube-info lists them) or its name"),
        a("feature", Ty::Int, "With tube=, look at this feature's wall and highlight the selected path in blue. Number from tube-info. Omit view= and run=."),
        c("view", &["front", "back", "end", "unrolled", "3d"], "Tube view from the front (default), back or right end (Y right, Z up), or unrolled to show just the available faces. Without tube=, 3d: the sheet's cutting run as a solid"),
        a("turn", Ty::Num, "view=3d: degrees to turn round the sheet (default 24; 0: from the front with X to the right, 90: from the left, -90: from the right)"),
        a("above", Ty::Num, "view=3d: degrees above the plate to look from, 8 to 90 (default 38; 90: straight down)"),
        a("across", Ty::Num, "view=3d: zoom in on the head, this many mm across the picture (omit for the whole sheet)"),
        a("lift", Ty::Bool, "view=3d: lift out the parts nothing holds any more, so their cut edges show (default true)"),
        a("see_through", Ty::Bool, "view=3d: the plate see-through, to see the edges and the jet inside it (default false)"),
        a("run", Ty::Num, "view=3d: seconds into the sheet's cutting run (default its end). tube: draw its cutting run this many seconds in (tube-info gives each cut's times): the cuts made open and in grey, the one being made traced as far as the head, the head over the point it cuts, the tube turned under it and fed by the chuck through the front chuck beside the head (TU15, TU16, TU21, TU22); with view front or unrolled"),
    ] },
    // --- reference ---
    // --- the shop (spec #178) ---
    Op { name: "shop", group: "Library", kind: Kind::Global, help: "The shop this PC's Library belongs to (Settings → Shop): status gives its name, its folder (the Library's folder), its admin PC and who made it the admin PC and when, whether shop settings are changed only on the admin PC or from any PC, and every PC in it with who used it last, its version and when it was last seen (this PC's local time). Calling it records this PC in the shop's PCs list, as opening the program does; when it can't, the shop is still given, with this_pc_recorded false and why. A PCs list that can't be read is refused, naming its folder. A Library that isn't a shop says so; one that can't be reached is refused, naming its folder. Changing the admin PC (mode=admin) is refused for agents with the reason: a person does it in the window. mode=updates: this PC's version and, for a PC not in a shop, the newest public release and the one the window offers (newer plain releases only), with its \"Changes machine programs\" entries; a PC in a shop never checks GitHub: it gives the shop version and what this PC installs from the shop folder's Updates when its program closes (from_shop: the version, and back=true when this PC is newer than the shop version and goes back to it; a PC newer than the shop version finds the shop read-only until then); no connection says \"Couldn't check for updates\". Installing an update stays a person's choice in the window. Status also gives the shop version, the one before it (kept for roll back), the releases kept in the shop folder's Updates, and for each PC whether it is behind or ahead of the shop version. mode=rollout (making a release the shop version) and mode=rollback (making the release kept for roll back the shop version again) are refused for agents with the reason: a person does them on the admin PC, in Settings → Shop → Updates. Status gives rolled_back_from: the releases the shop has rolled back from, whose files count as the shop version's. Status also gives the backups: their folder, the last one (when, which PC), how many, Keep and the second place. mode=backup takes a backup now (Back up now): one zip of the Library (in a shop the shop folder, with the shop file and the PCs' records, without Updates and Backups) in the shop folder's Backups, or for a PC of its own in a Backups folder beside its Library; it says where it went, the copy in the second place (or why there's none: never fatal) and the old backups removed past Keep. A file or folder of the Library that can't be read, or changes while it's zipped, stops it and nothing is published; a Backups folder that links elsewhere is refused. mode=backup records nothing else (no PC record). Status gives the last restore of a backup (last_restore: the backup, the day it was taken, who restored it and when, whether it finished or is running now, the \"before restore\" backup of the Library as it was, and the notice other PCs show): a job file read from the Library before it can't be saved over a restored job (save-job is refused, saying it was saved since). Restoring a backup (mode=restore) is refused for agents with the reason: a person does it on the admin PC, in the window.", args: &[
        c("mode", &["status", "backup", "admin", "restore", "updates", "rollout", "rollback"], "status (default): the shop, its PCs, its backups and its last restore; backup: take a backup now and say where it went; admin: make this PC the admin PC (refused for agents: a person does it in Settings → Shop); restore: put a backup back (refused for agents: a person does it on the admin PC); updates: this PC's version and the newest release, or in a shop the shop version and what this PC installs from the shop folder; rollout: refused for agents (a person rolls a release out on the admin PC); rollback: refused for agents (a person rolls the shop back on the admin PC)"),
    ] },
    Op { name: "setup", group: "Library", kind: Kind::Global, help: "Set this PC up for a shop. join=<folder> joins the shop in that folder (`nestpro setup --join \\\\srv\\Nesting`): the folder is tidied (spaces, quotes, doubled or end separators) and, on Windows, a mapped drive letter becomes the \\\\server\\share path behind it, so every PC names the same Library; then it checks, in order, that the folder can be reached, holds a Library and a shop file, that this PC can take the Library's write lock there and, under it, make, change and remove a file there, and compares this PC's version with the shop version (an older PC may join and is told to update). Each check is in the message and in data.checks. A refusal says what to fix and lists the checks made; nothing is changed or made in the folder. A PC already in another shop is refused unless leave=true, naming that shop; nothing is written before it. Joined, this PC is in the shop's PCs list (when it can't be added, the shop is joined all the same and this_pc_not_recorded says why: Add this PC on Settings → Shop tries again) and its Library folder setting is the shop folder, the active job cleared (when the setting can't be saved, the join is refused and this PC taken off the PCs list again); this session works there from now on, and the job open in it is closed (closed_job): it belongs to the old Library. Its own Library is left as it was, and its materials join the shop's list (materials_joined; materials_not_joined says why when they can't, and they join at the next read). A relative folder (.) is saved as its full path. start=<folder> name=<name> starts a shop in that Library folder (the Library's folder becomes the shop folder in place: the shop file and its Shop, Updates and Backups folders are added, and no job, library part or stock file is changed or moved), with this PC as its admin PC and shop settings changed only on the admin PC. A folder that can't be reached, holds no Library, can't be written by this PC or is already a shop is refused, naming it, and nothing is made. `nestpro setup --start \\\\srv\\Nesting --name Acme`.", args: &[
        a("join", Ty::Path, "Join the shop in this folder (e.g. \\\\srv\\Nesting)"),
        a("leave", Ty::Bool, "join: this PC is in another shop and leaves it (refused without it, naming that shop)"),
        a("start", Ty::Path, "Start a shop in this Library folder (e.g. \\\\srv\\Nesting)"),
        a("name", Ty::Str, "start: the shop's name (e.g. Acme)"),
    ] },
    Op { name: "app-folders", group: "Library", kind: Kind::Global, help: "Every folder the program keeps for this PC's set-up, as the last screen of the set-up lists them (SH19): in the Library (the shop folder in a shop: Jobs, Products, Sheets, Holds, Feedback, and Shop, Updates and Backups in a shop, or Backups beside a Library of this PC's own), on this PC (its settings folder, Releases and Trials on the admin PC, Documents\\Sheet Nesting and its Feedback folder) and where each machine's programs go; for each what it holds, when it is made and whether it is there now. Also each machine's post files and where each is (SH18): on the server (a \\\\server\\share path every PC can read), on a mapped drive, on this PC only, can't be opened, or none (built-in values). Read-only: it only looks at the paths. As with every call, the first in a Library joins this PC's materials to its list first (MA28), which can make the Library's Sheets folder and this PC's settings folder.", args: &[] },
    Op { name: "help", group: "Help", kind: Kind::Global, help: "How to use the operations (AG21). Alone: the topics and every operation with a line each. topic=: a step-by-step topic (rules, sheet-job, work-order, marks, tube, set-up). operation=: one operation's whole help and every option; the MCP tool list gives a long operation's short form only.", args: &[
        a("topic", Ty::Str, "A topic's name (help alone lists them)"), a("operation", Ty::Str, "An operation's name, e.g. nest or contour-tech"),
    ] },
    Op { name: "feedback", group: "Help", kind: Kind::Global, help: "Feedback from the people who use the program (the Feedback button on every screen). mode=send saves a note (kind problem, idea or question, and the text) in the Library's Feedback folder, in a folder of its own named by its time, PC and kind, holding note.txt to read and note.json; it records who, when, the version and system, the active machine and \"agent\" as the screen. attach_job= adds a job file to it (job.snjob). It never needs the Library's write lock. A Library that can't be reached or holds no Library saves it in this PC's Documents\\Sheet Nesting\\Feedback instead, and says so. An empty text is refused. Every send also gives github_link: a link that opens a new public issue on GitHub with only the kind, the text and the version (never the PC, user, machine, job or attachments; text over 4000 characters cut and marked). Agents never open it; give it to a person, who decides whether to post. mode=list gives the notes in the Library's Feedback folder (or this PC's when the Library can't be used), newest first: folder, kind, when, who, version, screen, machine, job name, text, a crash's details and the files attached; limit= keeps the newest that many.", args: &[
        Arg { name: "mode", ty: Ty::Str, required: true, help: "What to do", choices: &["send", "list"] },
        a("kind", Ty::Str, "send: problem, idea or question (default problem)"),
        a("text", Ty::Str, "send: what happened, or what you'd like, in the person's words"),
        a("attach_job", Ty::Path, "send: a job file (.snjob) to save with the note"),
        a("limit", Ty::Int, "list: only the newest this many notes"),
    ] },
    Op { name: "catalog", group: "Reference", kind: Kind::Global, help: "Choices the other operations take: shapes, materials, thicknesses, nesting levels, machine types, lead/joint types, qualities, text kinds and fields, layer roles.", args: &[] },
    Op { name: "machines", group: "Reference", kind: Kind::Global, help: "The machines in Settings (read-only here): what each does (laser, plasma, punch…), output, post library, its gas as saved (the gas a new job starts with; gas_note when its number and name aren't one of the list's pairs, written as saved until a gas is picked in Settings → Machines), the sheet and hole order changed for it in Settings → Machines (order_changes), and the active machine's technology (CT1) values, with how it orders the parts on a sheet (sheet_order: start corner, columns or rows, zig-zag, zones) and a part's holes nobody ordered by hand (hole_order: none, by proximity or by direction with its start corner, rows or columns and tolerance, and cut small holes first with its size limits); for each, where the value comes from (Settings → Machines, the machine file or the default) and what the machine file alone gives.", args: &[] },
    Op { name: "machine-switches", group: "Reference", kind: Kind::Global, help: "A ByStar Fiber laser's post (BV61): every switch of the original's ByStar Fiber post with its value, its default, where the value comes from (set in Settings, the post file, or the default) and whether programs follow it yet (written / not yet / no effect), the post files, the machine tolerance and program unit, and the technology table's ByStar Fiber columns (each quality's operation mode and pierce, used with B015 / B014). With set, mode, pierce, ps1, cf1 or unit it changes them and saves the settings: set=\"B015=1, C004=P\" (a value equal to the file's or the default takes the change out; key=file gives the file's value back), mode=\"3=4, 7=6\" (quality=operation mode), pierce=\"0=Normal, 3=\" (0 = marking; empty = no pierce; Normal, Fine, Drilled or NoTime), ps1 / cf1 = the post files (empty = built-in defaults).", args: &[
        r("machine", Ty::Str, "The machine's number or name in Settings → Machines (a ByStar Fiber laser)"), a("set", Ty::Str, "Switches to change: \"B015=1, C004=P\""), a("mode", Ty::Str, "Operation modes to change: \"quality=mode, …\""),
        a("pierce", Ty::Str, "Pierce modes to change: \"quality=Normal|Fine|Drilled|NoTime|(empty), …\" (0 = marking)"), a("ps1", Ty::Str, "The post's parameter file (.ps1); empty = none"), a("cf1", Ty::Str, "The post library (.CF1); empty = none"),
        a("unit", Ty::Str, "Program unit: mm, inch, or file (the post library's, else mm); B001 follows it"),
    ] },
    Op { name: "posts", group: "Reference", kind: Kind::Global, help: "The posts this version of the program has (a post is how a machine's programs are written: G-code, BLM LC5, OMAX waterjet, ByStar Fiber laser), read-only: each one's key (a machine's `output` in `machines`), name, whether it is on (only a post that is on can be picked for a machine; a post a machine uses is always on), the machines that use it, what it writes and the files it needs, and new when it first shipped in this version. Machines saved with a post this version doesn't have are listed under unknown_posts: their programs are refused. Posts are turned on or off in Settings → Posts (PO1–PO5).", args: &[] },
];

pub fn find(name: &str) -> Option<&'static Op> {
    let n = name.replace('_', "-");
    // The DXF-only names from before the other drawing formats.
    let n = match n.as_str() {
        "import-dxf" => "import-drawing".to_string(),
        "dxf-layers" => "drawing-layers".to_string(),
        _ => n,
    };
    OPS.iter().find(|o| o.name == n)
}

// ---------------------------------------------------------------------------
// Reading arguments.
// ---------------------------------------------------------------------------

pub struct Args<'a>(pub &'a Value);

/// A number typed as text. Never inf or NaN ("inf", "1e999"): a job or stock
/// file holding one can't be opened again.
pub fn finite(t: &str) -> Option<f64> {
    t.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

impl Args<'_> {
    fn get(&self, k: &str) -> Option<&Value> {
        self.0.get(k).filter(|v| !v.is_null())
    }
    pub fn num(&self, k: &str) -> Result<Option<f64>, String> {
        match self.get(k) {
            None => Ok(None),
            Some(Value::Number(n)) => n.as_f64().filter(|v| v.is_finite()).map(Some).ok_or_else(|| format!("{k}: {n} is not a number")),
            Some(Value::String(s)) => finite(s).map(Some).ok_or_else(|| format!("{k}: '{s}' is not a number")),
            Some(v) => Err(format!("{k}: {v} is not a number")),
        }
    }
    pub fn int(&self, k: &str) -> Result<Option<i64>, String> {
        match self.num(k)? {
            None => Ok(None),
            // Never past what an i64 holds exactly, so nothing snaps or wraps.
            Some(f) if f.fract() == 0.0 && f.abs() <= 9.0e15 => Ok(Some(f as i64)),
            Some(f) if f.fract() == 0.0 => Err(format!("{k}: {f} is too large")),
            Some(f) => Err(format!("{k}: {f} is not a whole number")),
        }
    }
    /// A quantity: 0 or more, refused (never wrapped or snapped) outside that.
    pub fn qty(&self, k: &str) -> Result<Option<u32>, String> {
        match self.int(k)? {
            Some(n) if n < 0 => Err(format!("{k}: {n} — give how many, 0 or more")),
            Some(n) => u32::try_from(n).map(Some).map_err(|_| format!("{k}: {n} is more than the most a part can have ({})", u32::MAX)),
            None => Ok(None),
        }
    }
    pub fn bool(&self, k: &str) -> Result<Option<bool>, String> {
        match self.get(k) {
            None => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(Value::String(s)) => match s.to_lowercase().as_str() {
                "true" | "yes" | "on" | "1" => Ok(Some(true)),
                "false" | "no" | "off" | "0" => Ok(Some(false)),
                _ => Err(format!("{k}: '{s}' is not true/false")),
            },
            Some(Value::Number(n)) => Ok(Some(n.as_f64() != Some(0.0))),
            Some(v) => Err(format!("{k}: {v} is not true/false")),
        }
    }
    pub fn str(&self, k: &str) -> Option<String> {
        match self.get(k)? {
            Value::String(s) => Some(s.clone()),
            v => Some(v.to_string()),
        }
    }
    fn need_str(&self, k: &str) -> Result<String, String> {
        self.str(k).ok_or_else(|| format!("'{k}' is needed"))
    }
    fn need_int(&self, k: &str) -> Result<i64, String> {
        self.int(k)?.ok_or_else(|| format!("'{k}' is needed"))
    }
    pub fn points(&self, k: &str) -> Result<Option<Vec<P>>, String> {
        let Some(v) = self.get(k) else { return Ok(None) };
        if let Value::Array(list) = v {
            // [x, y] or [[x, y], …]
            if list.len() == 2 && list.iter().all(|x| x.is_number()) {
                return Ok(Some(vec![[list[0].as_f64().unwrap_or(0.0), list[1].as_f64().unwrap_or(0.0)]]));
            }
            return list
                .iter()
                .map(|p| match p.as_array().map(|q| (q.first().and_then(Value::as_f64), q.get(1).and_then(Value::as_f64))) {
                    Some((Some(x), Some(y))) => Ok([x, y]),
                    _ => Err(format!("{k}: {p} is not a point [x, y]")),
                })
                .collect::<Result<Vec<P>, String>>()
                .map(Some);
        }
        let s = self.str(k).unwrap_or_default();
        s.split(';')
            .filter(|t| !t.trim().is_empty())
            .map(|t| {
                let n: Vec<f64> = t.split(',').map(finite).collect::<Option<_>>().ok_or_else(|| format!("{k}: '{t}' is not \"x,y\" (two numbers)"))?;
                if n.len() == 2 { Ok([n[0], n[1]]) } else { Err(format!("{k}: '{t}' is not \"x,y\"")) }
            })
            .collect::<Result<Vec<P>, String>>()
            .map(Some)
    }
    fn point(&self, k: &str) -> Result<Option<P>, String> {
        Ok(self.points(k)?.and_then(|v| v.first().copied()))
    }
}

/// A whole number that, when given, must be in `range` (`why` refuses it).
fn int_in(a: &Args, k: &str, range: std::ops::RangeInclusive<i64>, why: &str) -> Result<Option<i64>, String> {
    let v = a.int(k)?;
    refuse_if!(v.is_some_and(|v| !range.contains(&v)), why);
    Ok(v)
}

/// Look up a choice by its key (case and '-'/'_'/' ' don't matter).
fn pick<T: Copy>(k: &str, what: &str, list: &[(&str, T)]) -> Result<T, String> {
    let norm = |s: &str| s.to_lowercase().replace(['_', ' '], "-");
    let n = norm(k);
    list.iter().find(|(s, _)| norm(s) == n).map(|x| x.1).ok_or_else(|| format!("{what} '{k}' is not one of: {}", list.iter().map(|x| x.0).collect::<Vec<_>>().join(", ")))
}

/// An argument's value into `slot` when the call gives it; else `slot` stays.
fn set<T>(slot: &mut T, v: Option<T>) {
    if let Some(v) = v {
        *slot = v;
    }
}

fn lead_from(s: &str) -> Result<LeadType, String> {
    pick(s, "lead type", &LeadType::ALL.map(|t| (t.key(), t)))
}
/// One of the machine's cut qualities, 1–12.
fn numbered_quality(s: &str) -> Option<CutQuality> {
    s.trim().parse::<usize>().ok().and_then(CutQuality::new)
}
fn old_name(s: &str) -> bool {
    matches!(s.trim().to_lowercase().as_str(), "rough" | "normal" | "fine")
}
/// A part's quality: auto (None, the machine's size bands decide) or 1–12 (CQ1, CQ2).
fn quality_from(s: &str) -> Result<Option<CutQuality>, String> {
    if s.trim().eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    let old = if old_name(s) { "; the old rough / normal / fine are 3 / auto / 1" } else { "" };
    numbered_quality(s).map(Some).ok_or_else(|| format!("quality '{s}': give one of the machine's cut qualities, 1 to 12 (machine-tech lists their names), or auto to let its size bands decide{old}"))
}
/// A size-range row's quality: 1–12 (CQ2).
fn range_quality_from(s: &str) -> Result<CutQuality, String> {
    let old = if old_name(s) { "; the old rough / normal / fine are 3 / 2 / 1" } else { "" };
    numbered_quality(s).ok_or_else(|| format!("ranges: quality '{}': a row takes one of the machine's cut qualities, 1 to 12 (machine-tech lists their names){old}", s.trim()))
}

/// Layer roles as an agent writes them ("LAYER=cut|mark|ignore,…") over
/// `roles`, the drawing's layers with the roles they start with.
fn set_layer_roles(roles: &mut BTreeMap<String, dxf::LayerRole>, spec: &str) -> Result<(), String> {
    for kv in spec.split(',').filter(|s| !s.trim().is_empty()) {
        let (l, role) = kv.split_once('=').ok_or_else(|| format!("layers: '{kv}' is not LAYER=role"))?;
        let l = l.trim();
        let k = roles.keys().find(|x| x.eq_ignore_ascii_case(l)).cloned().ok_or_else(|| format!("layers: no layer '{l}' in the drawing(s) ({})", roles.keys().cloned().collect::<Vec<_>>().join(", ")))?;
        roles.insert(k, pick(role.trim(), "layer role", &[("cut", dxf::LayerRole::Cut), ("mark", dxf::LayerRole::Mark), ("ignore", dxf::LayerRole::Ignore)])?);
    }
    Ok(())
}

/// Contour choices as an agent writes them (IM12), for a part of `n`
/// contours: "7=mark; 1=leave-out; 2=quality 1 same", each the contours
/// (as contour-tech takes them) and what they become.
fn contour_choices_from(s: &str, n: usize) -> Result<Vec<imports::ContourChoice>, String> {
    let how = "give a state (cut, mark, no-cut, bend-line, leave-out), quality 1-12 or auto, and/or same, e.g. contours=\"7=mark; 1=leave-out; 2=quality 1 same\"";
    let mut out = vec![];
    for entry in s.split([';', '\n']).map(str::trim).filter(|e| !e.is_empty()) {
        let (nums, what) = entry.split_once('=').ok_or_else(|| format!("contours: '{entry}' is not CONTOURS=WHAT: {how}."))?;
        let picks = contours::parse_numbers(nums, n)?;
        let (mut state, mut quality, mut same) = (None, None, false);
        let words: Vec<String> = what.replace('=', " ").split_whitespace().map(str::to_lowercase).collect();
        let mut w = words.iter();
        while let Some(word) = w.next() {
            match word.as_str() {
                "same" => same = true,
                "quality" => {
                    let q = w.next().ok_or_else(|| format!("contours: '{entry}': quality needs 1-12 or auto."))?;
                    quality = Some(contour_quality_from(q)?);
                }
                word => state = Some(contour_state_from(word).map_err(|_| format!("contours: '{word}' in '{entry}': {how}."))?),
            }
        }
        refuse_if!(state.is_none() && quality.is_none(), format!("contours: '{entry}' says nothing to do: {how}."));
        out.push(imports::ContourChoice { contours: picks, paint: contours::Paint { state, quality }, same });
    }
    Ok(out)
}

/// A contour's quality set by hand: 1–12, or auto (None) to give it back to
/// the part's size ranges and quality and the machine's size bands (CQ6).
fn contour_quality_from(s: &str) -> Result<Option<CutQuality>, String> {
    if s.trim().eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    numbered_quality(s).map(Some).ok_or_else(|| {
        format!("quality '{}': the machine has cut qualities 1 to 12 (part-info shows the one each contour gets). Give one of them, or auto to let the part's size ranges and quality and the machine's size bands decide.", s.trim())
    })
}

fn contour_state_from(s: &str) -> Result<dxf::ContourState, String> {
    use dxf::ContourState::*;
    let words: Vec<(&str, dxf::ContourState)> = dxf::ContourState::ALL.iter().map(|st| (st.key(), *st)).chain([("nocut", NoCut), ("bend", BendLine), ("ignore", LeaveOut)]).collect();
    pick(s, "contour state", &words)
}

/// Material by number (0 to 2 as always, or as `material mode=list` shows),
/// name or other name (any capitals and spaces), or the start of one name
/// that only one material's name starts with.
pub fn material_from(s: &str, _cfg: &AppSettings) -> Result<usize, String> {
    use super::material;
    let listed = || material::ids().into_iter().map(|i| format!("{i} {}", material::name_or(i, "?"))).collect::<Vec<_>>().join(", ");
    if let Ok(n) = s.trim().parse::<usize>() {
        if material::exists(n) || material::find(s).is_none() {
            return if material::exists(n) { Ok(n) } else { Err(format!("There's no material {n} in the list: {}.", listed())) };
        }
    }
    if let Some(i) = material::find(s) {
        return Ok(i);
    }
    let l = material::norm(s);
    let starts: Vec<usize> = material::ids().into_iter().filter(|&i| !l.is_empty() && material::name(i).is_some_and(|m| material::norm(&m).starts_with(&l))).collect();
    match starts.as_slice() {
        [i] => Ok(*i),
        [] => Err(format!("Material '{}' isn't in the list: {}. Add it with material mode=add, or give it as another name of one (material mode=edit).", s.trim(), listed())),
        many => Err(format!("Material '{}' could be {}: give the whole name.", s.trim(), many.iter().map(|&i| material::name_or(i, "?")).collect::<Vec<_>>().join(" or "))),
    }
}

fn key(s: &str) -> String {
    s.to_lowercase()
}

/// Parts chosen by a selector (numbers from 1, names, "all").
pub fn parts_sel(parts: &[Part], v: Option<&Value>, default_all: bool) -> Result<Vec<usize>, String> {
    let all: Vec<usize> = (0..parts.len()).collect();
    let Some(v) = v.filter(|v| !v.is_null()) else {
        return if default_all { Ok(all) } else { Err("say which part ('part')".into()) };
    };
    let one = |t: &Value| -> Result<Vec<usize>, String> {
        match t {
            Value::Number(n) => {
                let Some(k) = n.as_u64().map(|k| k as usize) else {
                    return Err(format!("there is no part {n}: parts are numbered 1 to {}", parts.len()));
                };
                if k >= 1 && k <= parts.len() { Ok(vec![k - 1]) } else { Err(format!("there is no part {k} (the job has {})", parts.len())) }
            }
            Value::String(s) => {
                let s = s.trim();
                if s.eq_ignore_ascii_case("all") {
                    return Ok(all.clone());
                }
                if let Ok(k) = s.trim_start_matches('#').parse::<usize>() {
                    return if k >= 1 && k <= parts.len() { Ok(vec![k - 1]) } else { Err(format!("there is no part {k} (the job has {})", parts.len())) };
                }
                if let Some(i) = parts.iter().position(|p| p.name == s).or_else(|| parts.iter().position(|p| key(&p.name) == key(s))) {
                    return Ok(vec![i]);
                }
                Err(format!("no part is called '{s}'"))
            }
            v => Err(format!("{v} doesn't name a part")),
        }
    };
    let mut out = vec![];
    match v {
        Value::Array(list) => {
            for t in list {
                out.extend(one(t)?);
            }
        }
        // A name with a comma in it, as `one` finds names (trimmed, any case),
        // is that part, not a list.
        Value::String(s) if s.contains(',') && !s.eq_ignore_ascii_case("all") && parts.iter().all(|p| key(&p.name) != key(s.trim())) => {
            for t in s.split(',') {
                out.extend(one(&Value::String(t.to_string()))?);
            }
        }
        v => out = one(v)?,
    }
    out.sort_unstable();
    out.dedup();
    refuse_if!(out.is_empty(), "no parts chosen");
    Ok(out)
}

fn one_part(job: &JobFile, args: &Args) -> Result<usize, String> {
    let v = parts_sel(&job.parts, args.get("part"), false)?;
    refuse_if!(v.len() != 1, "name one part");
    Ok(v[0])
}

/// A sheet's program as a machine's post writes it.
enum Written {
    Lc5(crate::blm::BlmSet),
    /// G-code.
    Text(String),
    Omax(String),
    /// A ByStar Fiber laser's cut program (BV59).
    Bvc(String),
}

/// Sheet `s`'s program (from 0) for the call's machine, with the stops an
/// export has: what `program` returns and `mark-check` reads back.
fn written_program(job: &JobFile, ctx: &Ctx, s: usize, on: &super::CallMachine) -> Result<Written, String> {
    let plan = ctx.plans.plan_of(job, s);
    // JOB-41, MAC-46, VP4: the same stop as export.
    let stops = stop_issues(&job.parts, &job.sheets[s], &job.spec_at(s), &plan, job.cuts(s));
    refuse_if!(!stops.is_empty(), stop_refusal(s + 1, &stops));
    let marks = stockflow::remnant_marks(&crate::stock::Stock::load_cached(&ctx.library_dir), &job.stock_sheets(), &job.formats, s, &ctx.cfg.stock);
    if on.blm.on {
        let layout = job.formats.get(s).map(|f| f.layout_in(&job.sheets[s])).unwrap_or_default();
        let set = crate::blm::sheet_set(s + 1, &job.parts, &job.sheets[s], &job.spec_at(s), &plan, job.cuts(s), &marks, &layout, &blm_for(&job.spec, &on.blm, &job.name), job.runs(s));
        // BL39: the same refusal as export.
        let issues = readback::check_set(&set, &job.parts, &job.sheets[s], &plan, job.cuts(s), &marks);
        refuse_if!(!issues.is_empty(), readback::refusal(s + 1, &issues));
        Ok(Written::Lc5(set))
    } else if let Some(bp) = on.post.bystar.as_deref() {
        // BV59, BV60: the same refusals as export, read back first.
        let blm = blm_for(&job.spec, &on.blm, &job.name);
        let text = bystar_program(&job.name, s, &job.parts, &job.sheets[s], &job.spec_at(s), &plan, job.cuts(s), &job.format(s), &marks, job.runs(s), bp, Some(&blm), &ctx.cfg.stock)?;
        Ok(Written::Bvc(text))
    } else {
        // OM1, OM3: the same refusal as export.
        if on.post.omax {
            omax_refusal(s + 1, &job.sheets[s], &job.spec_at(s), &plan, job.cuts(s), &marks, ctx.cfg.stock.line.edge_offset).map_or(Ok(()), Err)?;
        }
        let text = program(s + 1, &job.parts, &job.sheets[s], &job.spec_at(s), &plan, job.cuts(s), &marks, &on.post, ctx.cfg.stock.line.edge_offset, job.runs(s));
        Ok(if on.post.omax { Written::Omax(text) } else { Written::Text(text) })
    }
}

fn sheet_idx(job: &JobFile, args: &Args) -> Result<usize, String> {
    refuse_if!(job.sheets.is_empty(), "No sheets are nested yet — run nest first.");
    let k = args.int("sheet")?.unwrap_or(1);
    refuse_if!(k < 1 || k as usize > job.sheets.len(), format!("there is no sheet {k} (the job has {})", job.sheets.len()));
    Ok(k as usize - 1)
}

/// The sheets `sheet=` names (from 1), or every sheet for "all" or none.
fn sheets_arg(job: &JobFile, a: &Args) -> Result<Vec<usize>, String> {
    refuse_if!(job.sheets.is_empty(), "No sheets are nested yet — run nest first.");
    Ok(match a.str("sheet").as_deref().map(str::trim) {
        None | Some("all") => (0..job.sheets.len()).collect(),
        Some(_) => vec![sheet_idx(job, a)?],
    })
}

/// "#2" or "#1, #3 and #5": placed parts by their numbers on the sheet.
fn names(sel: &[usize]) -> String {
    let v: Vec<String> = sel.iter().map(|i| format!("#{}", i + 1)).collect();
    if v.is_empty() { "nothing".into() } else { and_list(&v) }
}

/// The placed parts named by `items` ("1,3,5", "2-4") or `item`.
fn items_idx(job: &JobFile, s: usize, args: &Args) -> Result<Vec<usize>, String> {
    match args.str("items") {
        Some(list) => arrange::parse_items(&list, job.sheets[s].len()),
        None if args.str("item").is_some() => Ok(vec![item_idx(job, s, args)?]),
        None => Err("Name the placed parts: item=N or items=\"1,3,5\".".into()),
    }
}

fn item_idx(job: &JobFile, s: usize, args: &Args) -> Result<usize, String> {
    let k = args.need_int("item")?;
    let n = job.sheets[s].len();
    refuse_if!(k < 1 || k as usize > n, format!("sheet {} has {n} placed part(s); there is no #{k}", s + 1));
    Ok(k as usize - 1)
}

// ---------------------------------------------------------------------------
// Reports.
// ---------------------------------------------------------------------------

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0 + 0.0
}

/// One line, arc or circle as `part-measure` reports it (DR11).
fn feature_json(f: &measure::Feature) -> Value {
    let p = |q: P| json!([r3(q[0]), r3(q[1])]);
    let mut v = json!({"contour": f.contour + 1, "kind": f.kind(), "length_mm": r3(f.length())});
    if let Some((a, b)) = f.ends() {
        v["from"] = p(a);
        v["to"] = p(b);
    }
    if let Some(ang) = measure::line_angle(f) {
        v["angle_deg"] = json!(r3(ang));
    }
    if let Some((c, r)) = f.circle() {
        v["center"] = p(c);
        v["radius_mm"] = json!(r3(r));
        v["diameter_mm"] = json!(r3(2.0 * r));
    }
    if let (Some(sw), "arc") = (f.sweep_deg(), f.kind()) {
        v["sweep_deg"] = json!(r3(sw));
    }
    v
}

/// The part screen's Measure tools for an agent (DR7–DR11).
fn part_measure(part: &nest::Part, pts: &[P], snap: measure::Snap, reach: f64) -> (Value, String) {
    let feats = measure::features(&contours::list(part));
    let snapped: Vec<(P, measure::Snap)> = pts.iter().map(|&q| measure::snap(&feats, q, reach, snap)).collect();
    let mut data = json!({"points": snapped.iter().map(|(q, k)| json!({"at": [r3(q[0]), r3(q[1])], "snapped_to": k.key()})).collect::<Vec<_>>()});
    let q: Vec<P> = snapped.iter().map(|x| x.0).collect();
    let msg = match q.len() {
        0 => {
            data["features"] = json!(feats.iter().map(feature_json).collect::<Vec<_>>());
            let n = |k: &str| feats.iter().filter(|f| f.kind() == k).count();
            format!("{} line(s), {} arc(s), {} circle(s).", n("line"), n("arc"), n("circle"))
        }
        // The line, arc or circle at the point given, as the Radius tool reads
        // it (DR11), not at where the point snapped to.
        1 => match measure::feature_at(&feats, pts[0], reach.max(1e-6)) {
            Some(k) => {
                let f = &feats[k];
                data["feature"] = feature_json(f);
                match f.circle() {
                    Some((_, r)) => format!("contour {}: {} radius {:.3} mm (diameter {:.3}).", f.contour + 1, f.kind(), r, 2.0 * r),
                    None => format!("contour {}: line {:.3} mm long.", f.contour + 1, f.length()),
                }
            }
            None => {
                data["feature"] = Value::Null;
                format!("no line, arc or circle within {reach} mm of {:.3}, {:.3}; give a larger reach, or no points to list them all.", pts[0][0], pts[0][1])
            }
        },
        2 => {
            let (d, dx, dy, ang) = measure::distance(q[0], q[1]);
            data["distance_mm"] = json!(r3(d));
            data["dx_mm"] = json!(r3(dx));
            data["dy_mm"] = json!(r3(dy));
            data["angle_deg"] = json!(r3(ang));
            format!("distance {d:.3} mm, dX {dx:.3}, dY {dy:.3}, angle {ang:.3}°.")
        }
        _ => {
            let a = measure::angle3(q[0], q[1], q[2]);
            data["angle_deg"] = json!(r3(a));
            format!("angle at the second point {a:.3}°.")
        }
    };
    (data, msg)
}

/// One side's leads (LE12): as the part's settings say, none, or its own
/// automatic shape and position.
fn side_json(s: &nest::SideLeads) -> Value {
    match (s.off, s.auto) {
        (true, _) => json!("none"),
        (false, Some((k, pos))) => json!({"type": k.key(), "position": pos}),
        (false, None) => json!("as the part"),
    }
}

pub fn tech_json(t: &Option<PartTech>) -> Value {
    let processes = |t: &PartTech, inner| crate::machine::MachineKind::ALL.into_iter().filter(|&m| t.smooth_leads.enabled(m, inner)).map(|m| m.key()).collect::<Vec<_>>();
    match t {
        None => json!("automatic (the sheet's default lead-in, no micro-joints)"),
        Some(t) => json!({
            "lead_in": t.lead_in, "lead_out": t.lead_out, "lead_type": t.lead_type.key(), "position": t.position,
            "corner_start": t.corner_start, "overlap": t.overlap, "micro_joints": t.micro_joints, "joint_width": t.joint_width,
            "joint_type": format!("{:?}", t.joint_type).to_lowercase(), "joint_every": t.joint_every, "joint_lead": t.joint_lead, "joint_lead_out": t.joint_lead_out.unwrap_or(t.joint_lead), "joint_angle": t.joint_angle,
            "loops": t.loops, "loop_size": t.loop_size, "quality": t.quality.map_or(json!("auto"), |q| json!(q.number())),
            "leads_on_elements": t.starts.iter().flatten().count(), "leads_moved_by_hand": t.lead_edits.iter().flatten().count(), "joints_on_elements": t.joint_picks.iter().flatten().count(),
            "smooth_leads": {"holes": processes(t, true), "outline": processes(t, false)},
            "hole_leads": side_json(&t.hole_leads), "outline_leads": side_json(&t.outline_leads),
            "cut_ranges": t.cut_ranges.iter().filter(|c| c.on).map(|c| format!("{}-{}:{}", c.min_r, c.max_r, c.quality.number())).collect::<Vec<_>>(),
        }),
    }
}

/// The job's sheet settings; its gas (GS11) as the job's own, or the
/// machine's as saved (`base`) for a job without one.
fn spec_json(spec: &SheetSpec, base: &crate::blm::BlmSettings) -> Value {
    let gas = job_gas(spec, base);
    let mut v = json!({
        "w": spec.w, "h": spec.h, "margin": spec.margin, "gap": spec.gap,
        "material": super::material::name_or(spec.material, "?"), "material_no": super::material::file_id(spec.material), "thickness": spec.thickness,
        "level": spec.nest_level().name, "machine": spec.machine.label(),
        "pick": spec.pick,
    });
    put_gas(&mut v, &gas);
    if gas.listed().is_none() {
        v["gas_note"] = json!(format!("The machine's gas as saved in Settings → Machines, written as saved: {} named \"{}\", which isn't a pair the LC5 list writes ({}). Pick a gas with set-sheet gas=.", gas.number, gas.program_name, crate::gas::program_words()));
    }
    v
}

/// A job's gas in its line of `info` or the library list: its name, number
/// and whose it is (the job's own, or the machine's for a job saved before
/// jobs carried a gas, GS11).
fn put_gas(v: &mut Value, g: &crate::gas::JobGas) {
    v["gas"] = json!(g.name);
    v["gas_no"] = json!(g.number);
    v["gas_from"] = json!(if g.own { "job" } else { "machine" });
}

/// What `nest` will nest on, before nesting (the window's "Nest on" line):
/// from the stock (with what it holds for the job) or the job's sheet size, and why.
fn nest_on_json(job: &JobFile, ctx: &Ctx) -> Value {
    let grouped = crate::ct1::active().group_parts && nest::part_groups(&job.parts).len() > 1;
    let on = stockflow::nest_on(&job.spec, &ctx.stock_use(job), grouped);
    let sizes: Vec<Value> = on.sizes.iter().map(|s| json!({"w": r1(s.length), "h": r1(s.width), "qty": s.qty})).collect();
    // STK-21: every thickness of this material in stock, as the thickness ▾ list shows them.
    let thicknesses: Vec<Value> = stockflow::stock_thicknesses(&job.spec, &ctx.stock_use(job))
        .iter()
        .map(|t| json!({"thickness": (t.thickness * 1000.0).round() / 1000.0, "sheets": t.sheets, "remnants": t.remnants}))
        .collect();
    // ST19: none in stock at this thickness, but close to one that is.
    let near = stockflow::near_stock(&job.spec, &ctx.stock_use(job))
        .map(|t| json!({"thickness": (t.thickness * 1000.0).round() / 1000.0, "sheets": t.sheets, "remnants": t.remnants, "hint": format!("set-sheet thickness={} to nest on it", (t.thickness * 1000.0).round() / 1000.0)}));
    json!({
        "mode": on.key(), "from_stock": on.from_stock(), "picked": on.picked, "listed": on.listed, "sheets": on.sheets, "remnants": on.remnants, "stock_sizes": sizes, "stock_thicknesses": thicknesses, "near_stock": near,
        // MA23: what the Material ▾ shows beside each material in stock at this thickness.
        "materials_in_stock": stockflow::in_stock_by_material(&job.spec, &ctx.stock_use(job), grouped).into_iter().map(|(m, n)| json!({"material": m, "name": super::material::name_or(m, "?"), "qty": n})).collect::<Vec<_>>(),
        "line": on.line(&format!("{:.0} × {:.0} mm", job.spec.w, job.spec.h)), "why": on.explain(),
    })
}

fn placed_json(job: &JobFile, s: usize) -> Value {
    json!(job.sheets[s].iter().enumerate().map(|(i, p)| json!({
        "item": i + 1, "part": p.part + 1, "name": job.parts[p.part].name, "x": r1(p.x), "y": r1(p.y), "w": r1(p.w), "h": r1(p.h), "angle": (p.angle() * 100.0).round() / 100.0, "mirror": p.mirror,
    })).collect::<Vec<_>>())
}

pub fn info(job: &JobFile, ctx: &Ctx, detail_sheet: Option<usize>) -> Value {
    let plans = ctx.plans.plans(job);
    let parts: Vec<Value> = job
        .parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let n = nest::placed_on(&job.sheets, &job.formats, i);
            json!({
                "part": i + 1, "name": p.name, "shape": p.shape.label(), "w": r1(p.bbox().0), "h": r1(p.bbox().1), "qty": p.qty, "nested": n,
                "missing": (p.qty as usize).saturating_sub(n), "rotate": p.rotate, "mirror": p.rots.mirrored.iter().any(|m| *m), "group": p.group,
                "texts": p.texts.len(), "technology": tech_json(&p.tech),
            })
        })
        .collect();
    let mut tot = (0.0, 0.0, 0usize, 0.0);
    let sheets: Vec<Value> = job
        .sheets
        .iter()
        .enumerate()
        .map(|(k, s)| {
            let f = job.format(k);
            let (u, ur, cx) = sheet_usage(&job.parts, s, &job.spec, &f);
            let pl = &plans[k];
            // SR1: a sheet cut several times counts each time in the totals;
            // its own figures are for one sheet (SR18).
            let runs = f.runs();
            tot.0 += pl.cut_len * runs as f64;
            tot.1 += pl.rapid_len * runs as f64;
            tot.2 += pl.pierces * runs;
            tot.3 += pl.seconds * runs as f64;
            let mut v = json!({
                "sheet": k + 1, "cycles": runs, "parts": s.len(), "usage_pct": r1(u), "usage_to_remnant_pct": r1(ur), "used_up_to_x": r1(cx),
                "cut_len_mm": r1(pl.cut_len), "mark_len_mm": r1(pl.mark_len), "rapid_len_mm": r1(pl.rapid_len), "pierces": pl.pierces, "time_s": r1(pl.seconds),
                "times_s": times_json(&pl.times),
                "manual_cuts": job.manual_cuts.get(k).map_or(0, |v| v.len()), "cut_lines": job.cuts(k).len(),
                "remnant": remnant_info(&job.parts, s, &f, job.cuts(k), crate::kerf::kerf_mm(&job.spec_at(k))).map(|(w, h, a)| json!({"w": r1(w), "h": r1(h), "area_m2": (a / 1e4).round() / 100.0})),
                "size": [r1(f.w), r1(f.h)], "stock_ref": (!f.stock_ref.is_empty()).then(|| f.stock_ref.clone()), "is_remnant": f.remnant, "area_m2": (f.area_mm2() / 1e4).round() / 100.0,
                "remnants_stored": f.made, "own": f.own,
                // BV59: a ByStar Fiber sheet's .bvc is its nest's, known only once written (export lists it).
                "program": if ctx.post.bystar.is_some() { Value::Null } else if ctx.blm.on { json!(format!("{}.zip", crate::blm::nest_name(&job.name, k + 1))) } else { json!(ctx.post.file_name(&job.name, k + 1)) },
            });
            if detail_sheet == Some(k) {
                v["placed"] = placed_json(job, k);
            }
            v
        })
        .collect();
    let need = super::ordered_pieces(&job.parts);
    let placed: usize = nest::pieces_on(&job.sheets, &job.formats);
    let mut warnings = vec![];
    if job.stale {
        warnings.push("Parts or the sheet changed since the last nest — nest again (or check the sheets).".to_string());
    }
    if !job.sheets.is_empty() {
        for (name, n, qty, big) in super::ready::short_parts(job) {
            warnings.push(format!("{name}: {n} of {qty} nested{}", if big { " — larger than the sheet" } else { "" }));
        }
    }
    let mut sheet = spec_json(&job.spec, &ctx.blm);
    // MA30: a material the list doesn't have is shown as unknown, with the
    // name the job came with and what to do.
    sheet["material_known"] = json!(super::material::exists(job.spec.material));
    if let Some(note) = super::material::unknown_note(job.spec.material, &job.material_name) {
        let read = job.material_name.trim();
        let todo = if read.is_empty() || super::material::cant_tell(job.spec.material, read) {
            "Pick another material with set-sheet material=… (see material mode=list).".to_string()
        } else {
            format!("Add it with material mode=add name=\"{read}\" (based on mild steel until its standard is set; the job then finds it by its name), or pick another with set-sheet material=… (see material mode=list).")
        };
        sheet["material_unknown"] = json!({"number": super::material::file_id(job.spec.material), "name": read, "note": note, "todo": todo});
        warnings.insert(0, note);
    }
    json!({
        "work": super::job_work(&job.parts, nest::sheets_cut(&job.formats, job.sheets.len()), &job.tube_parts),
        "job": job.name, "week": job.week, "changed_since_nest": job.stale, "sheet": sheet,
        "machine": { "name": ctx.cfg.machine().name, "output": if ctx.blm.on { "BLM LC5 (Siemens 840D set)" } else if ctx.post.omax { "OMAX waterjet (.omx)" } else if let Some(bp) = ctx.post.bystar.as_deref() { if bp.on("B017") { "ByStar Fiber laser (one .bvc for every nest, B017)" } else { "ByStar Fiber laser (a .bvc per nest, BV59)" } } else { "ISO G-code" } },
        "parts": parts, "sheets": sheets,
        "totals": { "ordered": need, "nested": placed, "sheets": nest::sheets_cut(&job.formats, job.sheets.len()), "nestings": job.sheets.len(), "cut_len_mm": r1(tot.0), "rapid_len_mm": r1(tot.1), "pierces": tot.2, "time_s": r1(tot.3), "method": job.method },
        "warnings": warnings,
        "nest_on": nest_on_json(job, ctx),
        // JS1: the job's own sheets, nested on first.
        "sheet_list": super::sheetlist::to_json(&job.spec, list_usage(job, default_zoned(job)).as_ref()),
        "stock": {
            "booked": job.booked,
            "held": job.held,
            "remnants_stored": job.formats.iter().flat_map(|f| f.made.iter().cloned()).collect::<Vec<_>>(),
        },
    })
}

/// CQ10: why `paint` isn't taken on the job's machine, when it gives cut
/// contours the quality that machine etches at.
fn marking_refusal(ctx: &Ctx, spec: &SheetSpec, paint: contours::Paint) -> Option<String> {
    let marking = contours::marking_quality(&ctx.cfg.machine())?;
    contours::marking_refusal(paint, Some(marking), &crate::ct1::for_spec(spec).qualities.label(marking))
}

/// Verify Part for agents: the drawing's problems (VP1) and contours cut
/// through at the quality the job's machine etches at (CQ10).
fn verify_part_lines(ctx: &Ctx, spec: &SheetSpec, p: &Part) -> Vec<String> {
    let mut v = crate::drawing::verify_part(p);
    v.extend(contours::cut_at_marking(p, &crate::ct1::for_spec(spec), contours::marking_quality(&ctx.cfg.machine())));
    v.extend(super::bevel::problems(p, spec).into_iter().map(|x| x.1));
    v
}

/// `bevel` (BEV1): the window's Bevel panel for agents.
fn bevel_op(job: &mut JobFile, a: &Args) -> Result<Outcome, String> {
    use super::bevel::{self, Pick, Wider};
    let i = one_part(job, a)?;
    let mut msg = vec![];
    if a.bool("lost")?.unwrap_or(false) {
        let n = bevel::drop_lost(&mut job.parts[i]);
        msg.push(if n == 0 { format!("Every bevel of '{}' is on an edge of its drawing.", job.parts[i].name) } else { format!("{} taken off '{}'.", crate::design::count(n, "lost bevel"), job.parts[i].name) });
    }
    let p = &job.parts[i];
    let pick = match (a.str("elements"), a.str("contours")) {
        (Some(_), Some(_)) => return Err("Give elements (single edges) or contours (all round), not both.".into()),
        (Some(s), None) => {
            refuse_if!(a.bool("same")?.unwrap_or(false), "same=true goes with contours: every hole of the same shape, all round.");
            let n = nest::elements_of(&p.geometry()).len();
            let mut v = super::numbers_in_order(&s, &[',', ' ', ';', '[', ']'], false, n, |t| format!("elements: '{t}' isn't an element number (e.g. 2 or 1,3; see part-info)."), |k| format!("'{}' has {n} elements: there is no element {k} (see part-info).", p.name), "Name the edges, e.g. elements=2 (numbers from part-info).")?;
            v.sort_unstable();
            v.dedup();
            Some(Pick::Edges(v))
        }
        (None, Some(s)) => {
            let list = contours::list(p);
            let order = dxf::cut_order(&list);
            // part-info's contour numbers → the part's cut contours (CS1).
            let picked = contours::parse_numbers(&s, list.len())?.into_iter().map(|k| order.iter().position(|&x| x == k).ok_or_else(|| format!("Contour {} isn't a closed contour the part cuts, so it can't be beveled (see part-info).", k + 1))).collect::<Result<_, _>>()?;
            Some(Pick::Round { contours: picked, same: a.bool("same")?.unwrap_or(false) })
        }
        (None, None) => None,
    };
    match (pick, a.num("angle")?) {
        (Some(pick), Some(angle)) => {
            let wider = if a.str("wider").as_deref() == Some("bottom") { Wider::Bottom } else { Wider::Top };
            msg.push(bevel::apply(&mut job.parts[i], &pick, angle, wider)?);
        }
        (Some(_), None) => return Err("Give angle: degrees from upright (0 takes the bevel off).".into()),
        (None, Some(_)) => return Err("Give elements (single edges) or contours (all round) to bevel; part-info numbers them.".into()),
        (None, None) if msg.is_empty() => return Err("Give elements or contours, and angle; or lost=true.".into()),
        (None, None) => {}
    }
    // The nest was made without room for a new bevel (BEV11).
    job.stale |= !job.sheets.is_empty() && bevel::nest_note(&job.parts, &job.spec).is_some();
    let p = &job.parts[i];
    let issues: Vec<String> = bevel::problems(p, &job.spec).into_iter().map(|x| x.1).collect();
    if let Some(first) = issues.first() {
        msg.push(format!("It can't be cut yet: {first}{}.", if issues.len() > 1 { format!(" (+{} more)", issues.len() - 1) } else { String::new() }));
    }
    msg.extend(bevel::left_out(p));
    let bevels = bevels_json(p, job.spec.thickness);
    Ok(Outcome::msg(msg.join(" ")).with_data(json!({"bevels": bevels, "issues": issues})))
}

/// A part's beveled contours (BEV1, BEV8), by part-info's contour numbers:
/// their edges' angles and their size on both faces.
fn bevels_json(p: &Part, thickness: f64) -> Value {
    use super::bevel;
    let elems = nest::elements_of(&p.geometry());
    let on = bevel::by_element(p);
    let g = p.geometry();
    let size = |pts: &[nest::P]| {
        let b = nest::bbox_of(pts);
        json!([r1(b[2] - b[0]), r1(b[3] - b[1])])
    };
    let list: Vec<Value> = bevel::bottoms(p, thickness)
        .into_iter()
        .enumerate()
        .filter_map(|(ci, b)| {
            let edges: Vec<Value> = elems.iter().enumerate().filter(|(_, e)| e.contour == ci).filter_map(|(k, _)| on[k].map(|(angle, wider)| json!({"element": k + 1, "angle": angle, "wider": wider.label()}))).collect();
            let mut v = json!({"contour": super::contour_number(p, ci), "edges": edges, "top_mm": size(g.holes.get(ci).unwrap_or(&g.outline))});
            match b? {
                Ok(pts) => v["bottom_mm"] = size(&pts),
                Err(why) => v["issue"] = json!(why),
            }
            Some(v)
        })
        .collect();
    json!(list)
}

fn part_info(job: &JobFile, ctx: &Ctx, i: usize) -> Value {
    let p = &job.parts[i];
    let g = p.geometry();
    let elems = nest::elements_of(&g);
    let (w, h) = p.bbox();
    let plan = cnc::plan_part(&job.parts, i, &job.spec);
    // Every contour with its state (CS1); elements name the contour they're on
    // by the same numbers.
    let list = contours::list(p);
    let numbers = dxf::cut_order(&list);
    let (tech, mt) = (p.tech.unwrap_or_default(), crate::ct1::for_spec(&job.spec));
    // CO3: each contour's place in the cut order, and whether it was set by
    // hand; the holes not set by hand in the machine's hole order where the
    // part is drawn (CO14).
    let order = cutorder::order(p);
    let shredded = shred::shredded(p);
    let contours: Vec<Value> = list
        .iter()
        .enumerate()
        .map(|(k, c)| {
            let shape = if c.closed { crate::machine::recognise(&c.pts).map(|s| s.label()) } else { None };
            // Where it is on the part (from the part's lower-left), to tell it
            // apart from the others against a print.
            let (lo, hi) = c.pts.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]));
            let mut v = json!({"contour": k + 1, "kind": contours::kind(&list, k), "closed": c.closed, "state": c.state.key(), "length_mm": r1(c.length()), "standard_shape": shape});
            if lo[0].is_finite() {
                v["box"] = json!([r1(lo[0]), r1(lo[1]), r1(hi[0]), r1(hi[1])]);
            }
            if let Some(place) = order.iter().position(|o| o.0 == k) {
                v["cut_order"] = json!(place + 1);
                v["cut_order_by_hand"] = json!(order[place].1);
            }
            // CQ1, CQ6: the cut quality each cut contour gets on this job's
            // machine, and why ("by hand" when set on the contour).
            if c.closed && c.state == dxf::ContourState::Cut {
                let (q, from) = cnc::contour_quality(&tech, &mt, &c.pts, c.quality);
                v["quality"] = json!(q.number());
                v["quality_name"] = json!(mt.qualities.label(q));
                // Auto by size from the shop's own table (CQ9), not the machine file's.
                let shop = from == cnc::QualityFrom::SizeBand && mt.size_bands().1 == crate::ct1::SizesFrom::Settings;
                v["quality_from"] = json!(if shop { "shop size table" } else { from.label() });
            } else if c.state == dxf::ContourState::Cut {
                // CS9: an open line cut through takes the outline's
                // quality unless one is set on it by hand.
                let outline = dxf::outline_index(&list).map_or(&[][..], |o| &list[o].pts[..]);
                let q = cnc::open_cut_quality(&tech, &mt, outline, c.quality);
                v["quality"] = json!(q.number());
                v["quality_name"] = json!(mt.qualities.label(q));
                v["quality_from"] = json!(if c.quality.is_some() { cnc::QualityFrom::Hand.label() } else { "the outline's" });
            }
            // Its leads as cut (LE1): what lead-edit changes.
            if let Some(pc) = numbers.iter().position(|&x| x == k).and_then(|ci| plan.contours.iter().find(|pc| pc.contour == ci)) {
                v["joint_rule"] = tech.joint_rule(pc.contour).map_or(json!("part"), |r| json!(r));
                v["planned_joints"] = json!(pc.joints.len());
                // HD1–HD3: a cutout's shred lines, once the part has shred settings.
                if pc.inner && !tech.shred.is_default() {
                    let mine = |j: usize| plan.path_before.get(j).and_then(|&b| plan.contours.get(b)).is_some_and(|c| std::ptr::eq(c, pc));
                    v["shred"] = json!(shredded.get(pc.contour).copied().unwrap_or(false));
                    v["shred_by_hand"] = json!(tech.shred.pick(pc.contour).is_some());
                    v["shred_lines"] = json!(plan.paths.iter().enumerate().filter(|&(j, m)| m.shred && mine(j)).count());
                }
                let e = lead_ends(pc);
                let end = |x: Option<(f64, f64)>, ang: (f64, f64)| x.map_or(Value::Null, |(l, a)| json!({"length_mm": r1(l), "angle_deg": r1(a) + 0.0, "angles_deg": [r1(ang.0), r1(ang.1)]}));
                v["lead_in"] = end(e.lead_in, e.in_angles);
                v["lead_out"] = end(e.lead_out, e.out_angles);
                v["lead_by_hand"] = json!(e.hand);
                // LE10, LE11: where it starts (part mm), and a lead removed by hand.
                let st = pc.lead_spots[0].frame.0;
                v["lead_start"] = json!([r1(st[0]) + 0.0, r1(st[1]) + 0.0]);
                if hand_lead(p, pc.contour).is_some_and(|(h, _)| h.off) {
                    v["lead_removed"] = json!(true);
                }
                // LE9: the lead's shape, and whether it was picked for this lead alone.
                let (k, own) = lead_shape(p, pc.contour);
                v["lead_type"] = json!(k.key());
                v["lead_type_own"] = json!(own);
                v["smooth_join"] = json!(pc.smooth_join);
                // LE8: a lead shared by the holes of its shape, by the contour it is set on.
                if let Some((_, from)) = hand_lead(p, pc.contour).filter(|(h, _)| h.same) {
                    v["lead_same_as"] = json!(contour_number(p, from));
                }
            }
            v
        })
        .collect();
    json!({
        "part": i + 1, "name": p.name, "shape": p.shape.label(), "w": r1(w), "h": r1(h), "qty": p.qty, "group": p.group,
        "area_mm2": r1(p.net_area()), "cut_len_mm": r1(p.cut_length()),
        // MA26: at the job's material and thickness.
        "weight_kg": (crate::cnc::weight_kg(job.spec.material, p.net_area(), job.spec.thickness) * 1000.0).round() / 1000.0,
        "rotations": { "turn_90": p.rotate, "plain": p.rots.plain, "mirrored": p.rots.mirrored, "grain": super::grain::lock_of(p).key() },
        "contours": contours,
        "cut_order": {
            "contours": order.iter().map(|o| o.0 + 1).collect::<Vec<_>>(),
            "by_hand": order.iter().filter(|o| o.1).map(|o| o.0 + 1).collect::<Vec<_>>(),
            "holes": hole_order_json(&mt.hole_order),
            "note": "The holes not set by hand follow the machine's hole order (machines shows it), here as the part is drawn with the head starting at its lower left corner; on a sheet each copy's holes are ordered again where it sits (turned, mirrored) from where the head is (program shows the order the machine gets).",
        },
        "elements": elems.iter().enumerate().map(|(k, e)| json!({
            "element": k + 1, "contour": numbers.get(e.contour).map_or(e.contour, |n| *n) + 1, "kind": e.kind.label().to_lowercase(), "length_mm": r1(e.length), "mid": [r1(e.midpoint()[0]), r1(e.midpoint()[1])],
        })).collect::<Vec<_>>(),
        // BEV1, BEV8: the beveled contours, and their size on both faces.
        "bevels": bevels_json(p, job.spec.thickness),
        "texts": p.texts.iter().map(|t| {
            let (lo, hi) = text_box(p, t);
            json!({"text": t.text, "kind": format!("{:?}", t.kind).to_lowercase(), "height": r1(t.height), "at": [r1(t.at[0]), r1(t.at[1])], "box": [r1(lo[0]), r1(lo[1]), r1(hi[0]), r1(hi[1])], "touches": text_touches(p, t, 1.0).into_iter().map(|k| k + 1).collect::<Vec<_>>()})
        }).collect::<Vec<_>>(),
        "technology": tech_json(&p.tech),
        "verify_part": verify_part_lines(ctx, &job.spec, p),
        "verify_machining": crate::drawing::verify_machining(&plan),
        "machining": { "cut_len_mm": r1(plan.cut_len), "pierces": plan.pierces, "time_s": r1(plan.seconds), "times_s": times_json(&plan.times), "speeds": plan.timing.speeds.label() },
    })
}

/// A sheet's time by kind (CTM15), seconds.
fn times_json(t: &cnc::TimeSplit) -> Value {
    json!({"cut": r1(t.cut), "mark": r1(t.mark), "rapid": r1(t.rapid), "pierce": r1(t.pierce), "head": r1(t.head)})
}

fn catalog() -> Value {
    json!({
        "shapes": SHAPES,
        "materials": super::material::ids().into_iter().map(|i| json!({"material": i, "name": super::material::name_or(i, "?")})).collect::<Vec<_>>(),
        "thicknesses_mm": cnc::THICKNESSES,
        "levels": nest::LEVELS.iter().enumerate().map(|(i, l)| json!({"level": i + 1, "name": l.name, "methods": l.methods})).collect::<Vec<_>>(),
        "machines": crate::machine::MachineKind::ALL.iter().map(|m| json!({"key": format!("{m:?}").to_lowercase(), "name": m.label(), "does": m.describe()})).collect::<Vec<_>>(),
        "lead_types": LEADS, "joint_types": JOINTS, "qualities": QUALITIES, "text_kinds": TEXTS,
        "text_fields": nest::TEXT_PARAMS.iter().map(|(k, v)| json!({"field": k, "is": v})).collect::<Vec<_>>(),
        "layer_roles": ["cut", "mark", "ignore"],
        "contour_states": CONTOUR_STATES,
        "keypad_positions": "1 bottom-left, 2 bottom, 3 bottom-right, 4 left, 5 nearest origin (drawing for a loose part, sheet for the first copy cut), 6 right, 7 top-left, 8 top, 9 top-right",
        "numbering": "parts, sheets, placed items (#) and elements are numbered from 1; materials from 0",
    })
}

/// The job's sheet with the material, thickness or gas a call asks about
/// instead (machine-tech, qualities); the job keeps its own.
fn looked_at(job: &JobFile, ctx: &Ctx, a: &Args) -> Result<SheetSpec, String> {
    let mut spec = job.spec.clone();
    if let Some(v) = a.str("material") {
        spec.material = material_from(&v, &ctx.cfg)?;
    }
    if let Some(v) = a.num("thickness")? {
        refuse_if!(v <= 0.0, "thickness must be more than 0 mm");
        spec.thickness = v;
    }
    if let Some(v) = a.str("gas") {
        spec.gas = Some(crate::gas::Gas::parse(&v)?);
    }
    Ok(spec)
}

/// The machine's values for a sheet's material, thickness and gas (MTL1–MTL9,
/// GS13): which section applies and what it gives, beside the job's own spacing.
fn machine_tech_report(spec: &SheetSpec, job: &SheetSpec, base: &crate::blm::BlmSettings) -> (String, Value) {
    let t = crate::ct1::for_spec(spec);
    let gas = job_gas(spec, base);
    let q1 = t.leads.quality(1);
    let opt = |v: Option<f64>| v.map_or(Value::Null, |x| json!(r1(x * 1000.0) / 1000.0));
    let section = t.applied().map(|s| {
        json!({
            "number": s.no, "material_key": s.material, "material": crate::ct1::material_label(&s.material),
            "thickness_from": s.t_min, "thickness_to": s.t_max, "gas": s.gas, "default": s.default, "hole_size_bands": s.hole_bands.len(),
        })
    });
    let mat = super::material::name_or(spec.material, "?");
    let mut msg = format!("{mat} {} mm, {}: {}.", spec.thickness, gas.label(), t.table_label());
    match (t.part_gap, t.sheet_margin()) {
        (None, None) => msg.push_str(" The machine file gives no part gap or margins."),
        (g, m) => msg.push_str(&format!(
            " Machine part gap {}, margin {} (the job: gap {} mm, margin {} mm; set-sheet machine_spacing=true takes the machine's).",
            g.map_or("—".to_string(), |g| format!("{g} mm")),
            m.map_or("—".to_string(), |m| format!("{m} mm")),
            job.gap,
            job.margin
        )),
    }
    let data = json!({
        "material": mat, "material_key": t.picked_for.as_ref().map(|p| p.0.clone()), "thickness": spec.thickness, "gas": {"number": gas.number, "name": gas.name, "program_name": gas.program_name, "label": gas.label(), "from": if gas.own { "job" } else { "machine" }},
        "table": t.table_label(), "section": section, "sections_in_file": t.file.sections.len(),
        "default_rule": t.default_rule,
        "source": t.source.as_ref().map_or("built-in values".to_string(), |p| p.display().to_string()),
        "leads": {
            "lead_in": t.lead_in, "lead_out": t.lead_out, "lead_angle": t.lead_angle, "hole_lead_in": t.hole_lead_in, "hole_lead_out": t.hole_lead_out,
            "overlap": t.overlap, "position": t.zone, "min_lead": q1.min_lead,
            "by_class": crate::leads::CLASS_NAMES.iter().zip(q1.recs.iter()).map(|(n, r)| json!({"class": n, "type": r.kind, "in": r.d_in, "out": r.d_out})).collect::<Vec<_>>(),
        },
        "joints": { "gap": t.joint_gap, "lead": t.joint_lead, "lead_out": t.joint_lead_out, "angle": t.joint_angle, "every": t.joint_every, "fewest": t.joint_min, "most": t.joint_max },
        "pierce_radius": opt(t.pierce_radius),
        "cutter_radius": opt(t.cutter_radius), "kerf": opt(t.cutter_radius.map(|r| 2.0 * r)), "cut_speed": opt(t.cut_speed),
        "speeds": speeds_json(spec, &t),
        "qualities": qualities_json(&t.qualities),
        "compensation": crate::kerf::status_line(spec),
        "spacing": {
            "machine_gap": opt(t.part_gap), "machine_margins": t.margins.map(|m| json!({"bottom": m[0], "top": m[1], "left": m[2], "right": m[3]})),
            "machine_margin": opt(t.sheet_margin()), "remnant_margin": opt(t.remnant_margin), "y_gap": opt(t.y_gap),
            "job_gap": job.gap, "job_margin": job.margin,
        },
    });
    (msg, data)
}

/// The machine's 12 cut qualities as screens show them: number, name, where
/// the name comes from, the shop's note and whether the pickers offer it
/// (CQ4, CQ7), colour (CQ5). `qualities` says what each means for a sheet.
fn qualities_json(q: &crate::qualities::CutQualities) -> Value {
    json!(nest::CutQuality::all()
        .map(|c| json!({"quality": c.number(), "name": q.label(c), "name_from": q.name_from(c).key(), "note": q.note(c), "colour": q.colour_hex(c), "offered": q.offered(c)}))
        .collect::<Vec<_>>())
}

/// Where a sheet's speeds and times come from (TT1–TT10, CTM8–CTM16): the
/// machine's table record, speeds by quality, pierce times, the time file.
fn speeds_json(spec: &crate::nest::SheetSpec, t: &crate::ct1::MachineTech) -> Value {
    let tm = cnc::Timing::for_spec(spec, t);
    let sp = &tm.speeds;
    let f = &t.speed_files;
    let name = |p: &Option<std::path::PathBuf>| p.as_ref().map(|p| p.display().to_string());
    json!({
        "source": sp.label(), "time_settings": tm.settings.label(),
        "table_file": f.table.as_ref().and_then(|t| name(&t.source)), "time_file": name(&f.time.source), "gas": crate::techtable::Keys::for_spec(spec, f.gas).gas,
        "cut_mm_min_by_quality": (1..=12).map(|q| r1(sp.cut_for(q))).collect::<Vec<_>>(),
        "pierce_s_by_quality": (1..=12).map(|q| (sp.pierce_for(q) * 1000.0).round() / 1000.0).collect::<Vec<_>>(),
        "pierce_mode_by_quality": (1..=12).map(|q| sp.pierce_mode(q)).collect::<Vec<_>>(),
        "mark_mm_min": r1(sp.mark), "rapid_mm_min": r1(sp.rapid),
    })
}

/// The job's kerf compensation (KC1–KC6, KC18): the machine's settings, the
/// job's choice, and per contour of one sheet what it gets.
fn compensation_report(job: &JobFile, ctx: &Ctx, a: &Args) -> Result<(String, Value), String> {
    let mt = crate::ct1::for_spec(&job.spec);
    let s = &mt.comp;
    let line = crate::kerf::status_line(&job.spec);
    let choice = |v: Option<bool>| v.map_or(json!("machine"), |b| json!(if b { "on" } else { "off" }));
    let mut data = json!({
        "status": line,
        "kerf": 2.0 * crate::kerf::cutter_radius(&mt),
        "cutter_radius_from": if mt.cutter_radius.is_some() { mt.table_label() } else { format!("no cutter radius in the machine file: {} mm kerf assumed", cutoff::KERF_MM) },
        "job": { "control": choice(job.spec.kerf.control), "system": choice(job.spec.kerf.system) },
        "machine": {
            "control": s.control, "system": s.system, "hole_corrector": s.hole_corrector, "outside_corrector": s.outside_corrector,
            "by_quality": s.by_quality, "quality_mode": s.modes[0], "corners": s.corners().label(), "lead_mode": s.lead_mode, "joint_mode": s.joint_mode,
            "common_cut": s.common_cut,
        },
        "notes": [
            "Side = the scrap side from each contour's cutting direction: outside counter-clockwise right (G42), clockwise left (G41); a hole the other way round. Mirrored parts and reversed contours flip it.",
            "Control words: written on the first lead-in move when the needed side or corrector changes, G40 when a contour, marking or cut line needs none and at the end.",
            "The app has no common cut: the machine's common-cut setting is read only.",
        ],
    });
    let mut msg = format!("{line}.");
    if !job.sheets.is_empty() {
        let k = sheet_idx(job, a)?;
        // The not_cut list is every sheet's.
        let plans = ctx.plans.plans(job);
        let p = &plans[k];
        data["sheet"] = json!(k + 1);
        data["contours"] = json!(p.contours.iter().enumerate().filter(|(_, c)| c.punch.is_none()).map(|(n, c)| json!({
            "cut": n + 1, "part": c.part_no, "hole": c.inner, "side": c.comp.side.label(),
            "word": c.comp.word().map(|(sd, d)| format!("{} D{d}", sd.word())),
            "offset_path": c.comp.system, "radius": (c.comp.radius * 1e4).round() / 1e4,
        })).collect::<Vec<_>>());
        let lost: Vec<Value> = plans.iter().enumerate().flat_map(|(si, p)| p.kerf_issues.iter().map(move |(part, inner, what)| json!({"sheet": si + 1, "part": part, "hole": inner, "what": what}))).collect();
        if !lost.is_empty() {
            msg.push_str(&format!(" {} contour(s) can't be cut fully with system compensation (see not_cut).", lost.len()));
        }
        data["not_cut"] = json!(lost);
    }
    Ok((msg, data))
}

/// The machine's hole order settings (CO20, CO14, CO15), in shop words.
fn hole_order_json(h: &crate::ct1::HoleOrder) -> Value {
    let corner = ["nearest the head", "lower left", "lower right", "upper right", "upper left"].get(h.corner as usize).copied().unwrap_or("nearest the head");
    let how = match h.mode {
        crate::ct1::HoleMode::None => "the part's own contour order, as drawn",
        crate::ct1::HoleMode::Proximity => "the nearest hole next, from where the head is",
        crate::ct1::HoleMode::Direction => "in rows or columns from the start corner, every other one back",
        crate::ct1::HoleMode::MinimumHeat => "the part's own contour order (the sheet's minimum-heat order isn't built yet, FEATURES MAC-53)",
    };
    json!({
        "mode": h.mode.label(), "mode_code": h.mode.code(), "cuts": how,
        "start_corner": corner, "start_corner_code": h.corner, "direction": if h.columns { "columns" } else { "rows" },
        "orthogonality_tolerance_mm": h.ortho_tol,
        "small_holes_first": h.small_first, "big_hole_min_length_mm": h.big_length, "big_hole_min_width_mm": h.big_width, "big_hole_offset_mm": h.big_offset,
    })
}

/// Where an order setting in use comes from (CO16, CO17): a change made in
/// Settings → Machines, the machine file (it sets one of `codes`), or the
/// default. `changed` reads `MachineTech::order_changes`, which holds only
/// the changes used (`OrderChanges::valid`), so a saved value the setting
/// can't take is reported as the file's, as it is cut.
fn order_from(t: &crate::ct1::MachineTech, changed: bool, codes: &[&str]) -> &'static str {
    if changed {
        "Settings → Machines"
    } else if codes.iter().any(|c| t.file.globals.contains_key(*c)) {
        "machine file"
    } else {
        "default"
    }
}

/// The sheet's order in shop words (CO31, CZ1–CZ6).
fn sheet_order_words(o: &crate::ct1::SheetOrder) -> String {
    if o.as_placed {
        return "the parts in the order they are on the sheet (as nested, opened or placed), each part sitting in another part's hole before that hole".to_string();
    }
    let zones = if o.zones_x <= 1 && o.zones_y <= 1 { "one zone over the whole sheet".to_string() } else { format!("{} × {} zones", o.zones_x.max(1), o.zones_y.max(1)) };
    let (each, back) = if o.zigzag { ("the first", ", every other one back") } else { ("each", "") };
    let way = match (o.horizontal, o.start_left, o.start_bottom) {
        (true, l, b) => format!("rows from the {}, {each} from the {}{back}", if b { "bottom up" } else { "top down" }, if l { "left" } else { "right" }),
        (false, l, b) => format!("columns from the {}, {each} from the {}{back}", if l { "left" } else { "right" }, if b { "bottom up" } else { "top down" }),
    };
    format!("{zones}, {way}; in each zone the nearest part next")
}

/// The sheet's order in use, where each value comes from, and what the
/// machine file alone gives (CO16).
fn sheet_order_json(t: &crate::ct1::MachineTech) -> Value {
    let (o, f, c) = (&t.sheet_order, t.file_order().sheet, &t.order_changes);
    let values = |o: &crate::ct1::SheetOrder| json!({"parts": if o.as_placed { "as placed" } else { "zone by zone" }, "start_corner": o.corner_label(), "direction": if o.horizontal { "rows" } else { "columns" }, "zigzag": o.zigzag, "zones": [o.zones_x, o.zones_y]});
    let mut v = values(o);
    v["cuts"] = json!(sheet_order_words(o));
    v["from"] = json!({
        "parts": order_from(t, c.as_placed.is_some(), &["B444"]),
        "start_corner": order_from(t, c.start_left.is_some() || c.start_bottom.is_some(), &["B110"]),
        "direction": order_from(t, c.rows.is_some(), &["B114"]),
        "zigzag": order_from(t, c.zigzag.is_some(), &["B115"]),
        "zones": order_from(t, c.zones_x.is_some() || c.zones_y.is_some(), &["B122", "B123"]),
    });
    v["machine_file"] = values(&f);
    if !o.as_placed && t.file_says_top() {
        v["note"] = json!("The machine file's start bottom is off, but the sheet is cut from the bottom row up, as programs from the machine are (MECHANICS CZ6, CO28). A top corner can be set in Settings → Machines.");
    }
    v
}

/// The hole order in use, where each value comes from, and what the
/// machine file alone gives (CO17).
fn hole_order_report(t: &crate::ct1::MachineTech) -> Value {
    let c = &t.order_changes;
    let mut v = hole_order_json(&t.hole_order);
    v["from"] = json!({
        "mode": order_from(t, c.hole_mode.is_some(), &["B565"]),
        "start_corner": order_from(t, c.hole_start_corner.is_some(), &["B566"]),
        "direction": order_from(t, c.hole_columns.is_some(), &["B567"]),
        "orthogonality_tolerance_mm": order_from(t, c.orthogonality_tolerance.is_some(), &["B568"]),
        "small_holes_first": order_from(t, c.small_holes_first.is_some(), &["B587"]),
        "big_hole_min_length_mm": order_from(t, c.big_hole_min_length.is_some(), &["B588"]),
        "big_hole_min_width_mm": order_from(t, c.big_hole_min_width.is_some(), &["B589"]),
        "big_hole_offset_mm": order_from(t, c.big_hole_offset.is_some(), &["B590"]),
    });
    let mut file = hole_order_json(&t.file_order().holes);
    if let Some(m) = file.as_object_mut() {
        m.remove("cuts");
    }
    v["machine_file"] = file;
    v
}

/// BV61: read, and with set / mode / pierce / ps1 / cf1 change, a ByStar
/// Fiber laser's post in `cfg`. The bool says whether anything changed.
pub fn machine_switches_on(cfg: &mut AppSettings, a: &Args) -> Result<(Outcome, bool), String> {
    use crate::bystar::{Post, Status, PIERCES, SWITCHES};
    let name = a.need_str("machine")?;
    let i = super::find_machine(cfg, &name)?;
    if cfg.machines[i].output != crate::settings::Output::ByStar {
        let list: Vec<String> = cfg.machines.iter().filter(|m| m.output == crate::settings::Output::ByStar).map(|m| m.name.clone()).collect();
        return Err(format!(
            "{} writes {} programs, not ByStar Fiber laser ones, so it has no ByStar Fiber post. {}",
            cfg.machines[i].name,
            cfg.machines[i].output.key(),
            if list.is_empty() { "No machine in Settings → Machines is a ByStar Fiber laser.".to_string() } else { format!("The ByStar Fiber lasers: {}.", list.join(", ")) }
        ));
    }
    let before = cfg.machines[i].bystar.clone();
    let mname = cfg.machines[i].name.clone();
    // Every change is made on a copy, which replaces the machine's post only
    // when all of them were taken.
    let mut post_copy = before.clone();
    let m = &mut post_copy;
    let pairs = |text: &str| -> Result<Vec<(String, String)>, String> {
        text.split(',').filter(|p| !p.trim().is_empty()).map(|p| p.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).ok_or_else(|| format!("\"{}\" isn't key=value", p.trim()))).collect()
    };
    if let Some(v) = a.str("ps1") {
        m.ps1 = v.trim().to_string();
    }
    if let Some(v) = a.str("cf1") {
        m.cf1 = v.trim().to_string();
    }
    // BV70: the program unit picked for the machine (B001 follows it).
    if let Some(v) = a.str("unit") {
        match v.trim().to_lowercase().as_str() {
            "mm" => m.set_unit(Some(false)),
            "inch" | "in" => m.set_unit(Some(true)),
            "file" | "" => m.set_unit(None),
            o => return Err(format!("unit \"{o}\": mm, inch, or file (the post library's, else mm)")),
        }
    }
    if let Some(t) = a.str("set") {
        for (k, v) in pairs(&t)? {
            if v.eq_ignore_ascii_case("file") {
                let key = crate::bystar::switch(&k).ok_or_else(|| format!("{k} isn't one of the post's switches (B000–B050, C001–C013, R000–R007, and this app's X001–X009)"))?.key;
                m.set.remove(key);
            } else {
                m.set_switch(&k, &v)?;
            }
        }
    }
    let quality = |k: &str, from: u8| -> Result<u8, String> { k.parse::<u8>().ok().filter(|q| (from..=12).contains(q)).ok_or_else(|| format!("quality \"{k}\": {from}–12")) };
    if let Some(t) = a.str("mode") {
        for (k, v) in pairs(&t)? {
            let q = quality(&k, 1)?;
            let mode: i64 = v.parse().map_err(|_| format!("mode for quality {q}: \"{v}\" isn't a whole number"))?;
            if mode == crate::bystar::seed_mode(q as usize) { m.modes.remove(&q) } else { m.modes.insert(q, mode) };
        }
    }
    if let Some(t) = a.str("pierce") {
        for (k, v) in pairs(&t)? {
            let q = quality(&k, 0)?;
            let p = PIERCES.iter().find(|p| p.eq_ignore_ascii_case(&v)).map(|p| p.to_string());
            let p = match (p, v.is_empty()) {
                (Some(p), _) => p,
                (None, true) => String::new(),
                (None, false) => return Err(format!("pierce for quality {q}: \"{v}\" isn't one of {} (or empty for no pierce)", PIERCES.join(", "))),
            };
            if p == crate::bystar::seed_pierce(q as usize) { m.pierces.remove(&q) } else { m.pierces.insert(q, p) };
        }
    }
    let changed = *m != before;
    cfg.machines[i].bystar = post_copy.clone();
    let m = &post_copy;
    let post = Post::load(m);
    let list: Vec<Value> = SWITCHES
        .iter()
        .map(|d| {
            json!({
                "switch": d.key, "what": d.what, "value": post.raw(d.key), "default": d.default,
                "from": post.from.get(d.key).copied().unwrap_or("default"),
                "programs": match d.status { Status::Built => "written", Status::Later => "not yet", Status::NoEffect => "no effect" },
                "rule": d.rule,
                "group": crate::bystar::shown_as(d.key).map(|g| g.0), "label": crate::bystar::shown_as(d.key).map(|g| g.1),
                "cam_form": crate::bystar::cam_form(d.key),
            })
        })
        .collect();
    let table: Vec<Value> = (0..=12usize).map(|q| json!({"quality": if q == 0 { json!("marking") } else { json!(q) }, "mode": if q == 0 { 2 } else { post.modes[q] }, "pierce": post.pierces[q]})).collect();
    let data = json!({
        "machine": mname, "ps1": m.ps1, "cf1": m.cf1, "tolerance": post.tol, "unit_mm": post.unit,
        "unit": if (post.unit - 25.4).abs() < 1e-9 { "inch" } else if (post.unit - 1.0).abs() < 1e-9 { "mm" } else { "other" }, "unit_from": post.unit_from,
        "file_error": post.file_error, "switches": list, "technology": table,
    });
    let msg = if changed {
        format!("{}: post changed ({} switch(es) set here); saved in the settings.", mname, m.set.len())
    } else {
        format!("{}: ByStar Fiber post, {} switch(es) set here.", mname, m.set.len())
    };
    Ok((Outcome::read(msg, data), changed))
}

fn machines(ctx: &Ctx) -> Value {
    let t = &ctx.tech;
    json!({
        "active": ctx.cfg.active_machine + 1,
        "machines": ctx.cfg.machines.iter().enumerate().map(|(i, m)| {
            let mut v = json!({
                "machine": i + 1, "name": m.name, "does": m.kind.key(), "output": m.post_key(), "post": m.post_name(), "post_lib": m.post_lib, "blm_ps1": m.blm_ps1, "blm_cf1": m.blm_cf1, "gas": m.gas_name, "gas_no": m.gas_id, "programs_folder": super::overflow::programs_base(&ctx.cfg, i),
                "order_changes": m.order.valid(),
            });
            // GS17: a saved gas that isn't one of the list's pairs, as Settings shows it.
            if let Some(n) = m.gas_mismatch() {
                v["gas_note"] = json!(n);
            }
            // BEV3: how far this waterjet's head tilts for bevels (0: not at all).
            if m.output == crate::settings::Output::Omax {
                v["head_tilt"] = json!(m.tilts());
            }
            v
        }).collect::<Vec<_>>(),
        "technology": {
            "source": t.source.as_ref().map_or("built-in values".to_string(), |p| p.display().to_string()),
            "lead_in": t.lead_in, "lead_out": t.lead_out, "overlap": t.overlap, "position": t.zone, "hole_lead_in": t.hole_lead_in,
            "joint_gap": t.joint_gap, "joint_every": t.joint_every, "group_parts": t.group_parts, "zones": [t.sheet_order.zones_x, t.sheet_order.zones_y],
            "sheet_order": sheet_order_json(t),
            "hole_order": hole_order_report(t),
            "material_sections": t.file.sections.len(),
            "qualities": qualities_json(&t.qualities),
            "note": "These are the machine's own values; a job's material and thickness may pick a section of the file instead (machine-tech).",
        },
        "post": { "extension": ctx.post.file_name("JOB", 1) },
        "note": "Settings are changed in the app (Settings window), not by agents, except a ByStar Fiber laser's post switches (machine-switches). The sheet and hole order are changed per machine in Settings → Machines, and a change wins over the machine file (order_changes; each value's `from` says where it comes from). A job is put on a machine's process with set-sheet machine=<does> (MK1).",
    })
}

// ---------------------------------------------------------------------------
// Running an operation.
// ---------------------------------------------------------------------------

/// What an operation gave back.
pub struct Outcome {
    /// One line in shop terms.
    pub message: String,
    /// Details (reports, lists).
    pub data: Value,
    /// The job changed.
    pub changed: bool,
    /// Files written.
    pub files: Vec<PathBuf>,
}

impl Outcome {
    pub(crate) fn msg(m: impl Into<String>) -> Outcome {
        Outcome { message: m.into(), data: Value::Null, changed: true, files: vec![] }
    }
    pub(crate) fn read(m: impl Into<String>, data: Value) -> Outcome {
        Outcome { message: m.into(), data, changed: false, files: vec![] }
    }
    fn with_data(self, data: Value) -> Outcome {
        Outcome { data, ..self }
    }
    pub(crate) fn with_files(self, files: Vec<PathBuf>) -> Outcome {
        Outcome { files, ..self }
    }
    pub fn to_json(&self) -> Value {
        let mut v = json!({ "ok": true, "message": self.message });
        if !self.data.is_null() {
            v["data"] = self.data.clone();
        }
        if !self.files.is_empty() {
            v["files"] = json!(self.files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>());
        }
        v
    }
}

/// Reject arguments the operation doesn't take (catches typos).
pub fn check_args(op: &Op, args: &Value) -> Result<(), String> {
    if let Value::Object(m) = args {
        for k in m.keys() {
            refuse_if!(!op.args.iter().any(|x| x.name == k), format!("{} doesn't take '{k}' (it takes: {})", op.name, op.args.iter().map(|x| x.name).collect::<Vec<_>>().join(", ")));
        }
    }
    for x in op.args.iter().filter(|x| x.required) {
        refuse_if!(args.get(x.name).is_none_or(Value::is_null), format!("{} needs '{}' ({})", op.name, x.name, x.help));
    }
    Ok(())
}

/// AG15: what reading the written programs back found.
pub(crate) struct MarkCheck {
    /// Each sheet's result, as `mark-check` gives it.
    pub sheets: Vec<Value>,
    /// Every difference between the programs and the job, by sheet.
    pub wrong: Vec<String>,
    /// A program cuts where the job says it must not.
    pub danger: bool,
    pub cut: usize,
    pub marks: usize,
    pub never: usize,
    pub strokes: usize,
}

/// AG15: the sheets `ks` written as the call's machine writes them and read
/// back by the programs' own words. Refused with false when a program
/// can't be written (the stops an export has), with true when it was
/// written but this machine's programs aren't read back for marks.
pub(crate) fn mark_check(job: &JobFile, ctx: &Ctx, ks: &[usize], on: &super::CallMachine) -> Result<MarkCheck, (bool, String)> {
    let (mut sheets, mut wrong, mut danger) = (vec![], vec![], false);
    let (mut cut, mut marks, mut never, mut strokes) = (0, 0, 0, 0);
    for &s in ks {
        // AG15: the program as it would be written, read by its own words.
        let runs = match written_program(job, ctx, s, on).map_err(|e| (false, e))? {
            Written::Lc5(set) => super::markproof::lc5_runs(&set),
            Written::Text(t) => super::markproof::gcode_runs(&t, on.post.units, [on.post.sign_x, on.post.sign_y]),
            Written::Omax(_) => Err("an OMAX path file isn't read back for marks yet".into()),
            Written::Bvc(_) => Err("a ByStar Fiber cut program isn't read back for marks yet".into()),
        }
        .map_err(|e| (true, format!("Sheet {}'s program couldn't be read back for the mark check: {e}. Nothing is proven about its marks: a programmer checks them on the screen.", s + 1)))?;
        let lines = super::markproof::sheet_lines(&job.parts, &job.sheets[s], &job.spec_at(s));
        let proof = super::markproof::check(&runs, &lines, crate::kerf::kerf_mm(&job.spec_at(s)));
        cut += proof.cut;
        marks += proof.marks;
        never += proof.never;
        strokes += proof.text_strokes;
        danger |= !proof.safe();
        wrong.extend(proof.issues.iter().map(|i| format!("sheet {}: {}", s + 1, i.text)));
        sheets.push(json!({
            "sheet": s + 1, "parts": job.sheets[s].len(), "safe": proof.safe(), "right": proof.issues.is_empty(),
            "job_has": {"cut": proof.cut, "marks": proof.marks, "marking_text_strokes": proof.text_strokes, "never_machined": proof.never},
            "program_has": {"cuts": proof.cut_runs, "marks": proof.mark_runs},
            "issues": proof.issues.iter().map(|i| json!({"kind": i.kind, "part": i.part, "position": i.position, "contour": i.contour, "text": i.text})).collect::<Vec<_>>(),
        }));
    }
    Ok(MarkCheck { sheets, wrong, danger, cut, marks, never, strokes })
}

/// A new job from `new`'s arguments.
/// A new job for an operation that makes one (`new`, `import-program`), and the
/// line to say about it.
pub fn create(ctx: &Ctx, op: &Op, default_name: &str, args: &Value) -> Result<(JobFile, String), String> {
    let a = Args(args);
    if op.name == "import-program" {
        let path = PathBuf::from(a.need_str("path")?);
        let pj = imports::program_job(&ctx.cfg, &default_spec(), &path, 0)?;
        let lines: usize = pj.cuts.iter().map(Vec::len).sum();
        let on = match pj.sheets.len() {
            1 => format!("on a {:.0} × {:.0} mm sheet", pj.spec.w, pj.spec.h),
            n => format!("on {n} sheets, the first {:.0} × {:.0} mm", pj.spec.w, pj.spec.h),
        };
        // SR1: a nest run several times is one sheet cut that often.
        let runs: Vec<String> = pj.formats.iter().enumerate().filter(|(_, f)| f.runs() > 1).map(|(k, f)| format!("sheet {} ×{}", k + 1, f.runs())).collect();
        let runs = if runs.is_empty() { String::new() } else { format!(" ({})", runs.join(", ")) };
        let m = format!(
            "Opened {}: {} placed part(s) of {} kind(s) {on}{runs}, {} {} mm, {}{}.{}",
            pj.name,
            pj.sheets.iter().map(Vec::len).sum::<usize>(),
            pj.parts.len(),
            super::material::name_or(pj.spec.material, "?"),
            pj.spec.thickness,
            job_gas(&pj.spec, &ctx.blm).label(),
            if lines == 0 { String::new() } else { format!(", {lines} cut line(s)") },
            if pj.notes.is_empty() { String::new() } else { format!(" ({})", pj.notes.join("; ")) }
        );
        return Ok((pj.into_jobfile(), m));
    }
    let mut spec = with_prefs(&default_spec(), &ctx.cfg);
    set_spec_fields(&mut spec, &a, ctx)?;
    if let Some(v) = a.str("gas") {
        spec.gas = Some(crate::gas::Gas::parse(&v)?);
    }
    let mut job = JobFile::new_job(&a.str("name").unwrap_or_else(|| default_name.to_string()), spec);
    job.week = a.str("week").unwrap_or_default();
    let m = format!("New job '{}' — sheet {} × {} mm, {} {} mm, {}. Add parts next.", job.name, job.spec.w, job.spec.h, super::material::name_or(job.spec.material, "?"), job.spec.thickness, job_gas(&job.spec, &ctx.blm).label());
    Ok((job, m))
}

/// `import-xml`: one job file per material and thickness.
fn import_xml(ctx: &Ctx, a: &Args) -> Result<Outcome, String> {
    let path = PathBuf::from(a.need_str("path")?);
    let lib = library(ctx);
    let mut im = imports::xml_import(&ctx.cfg, lib.as_ref().ok(), &path, 0)?;
    // Products without a drawing come from the Library: say why it wasn't
    // looked in (LB11).
    if let Err(e) = &lib {
        im.notes.insert(0, format!("Library parts weren't looked up: {e}"));
    }
    let dir = a.str("dir").map(PathBuf::from).unwrap_or_else(|| path.parent().map(Path::to_path_buf).unwrap_or_default());
    let force = a.bool("force")?.unwrap_or(false);
    let files: Vec<PathBuf> = im.jobs.iter().map(|j| dir.join(format!("{}.{}", safe_name(&j.name), jobfile::EXT))).collect();
    if !force {
        let there: Vec<String> = files.iter().filter(|f| f.exists()).map(|f| f.display().to_string()).collect();
        refuse_if!(!there.is_empty(), format!("These job files exist already: {} — use force=true to overwrite, or another dir.", there.join(", ")));
    }
    // UP7: none is written when one of them is a newer version's.
    let versions = ctx.versions();
    for f in &files {
        jobfile::may_save(f, &versions)?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make {}: {e}", dir.display()))?;
    crate::shared::pause("xml import: checked");
    let lock = jobfile::save_lock(&ctx.library_dir)?;
    // Read again under the lock: a roll back may have landed (UP26).
    let versions = ctx.versions();
    for f in &files {
        jobfile::may_save(f, &versions)?;
    }
    let mut notes = im.notes.clone();
    let mut jobs = vec![];
    for (xj, f) in im.jobs.into_iter().zip(&files) {
        let mut spec = with_prefs(&default_spec(), &ctx.cfg);
        match xj.material {
            Some(m) => spec.material = m,
            None if !xj.material_text.is_empty() => notes.push(format!("{}: material '{}' isn't one of the app's — set to {}", xj.name, xj.material_text, super::material::name_or(spec.material, "?"))),
            None => {}
        }
        if xj.thickness > 0.0 {
            spec.thickness = xj.thickness;
        }
        let mut j = JobFile::new_job(&xj.name, spec);
        j.week = "XML import".into();
        j.stale = !xj.parts.is_empty();
        jobs.push(json!({"job": f.display().to_string(), "name": xj.name, "material": super::material::name_or(j.spec.material, "?"), "thickness": j.spec.thickness, "parts": xj.parts.iter().map(|p| json!({"name": p.name, "qty": p.qty})).collect::<Vec<_>>()}));
        j.parts = xj.parts;
        jobfile::save_under(f, &j, &versions, lock.as_ref())?;
    }
    Ok(Outcome::read(
        format!("XML import {}: {} of {} product(s) into {} job file(s). Set the sheet of each, then nest.{}", path.display(), im.added, im.products, files.len(), if notes.is_empty() { String::new() } else { format!(" — {}", notes.join("; ")) }),
        json!({ "jobs": jobs, "notes": notes }),
    )
    .with_files(files))
}

/// A whole stock sheet put on a sheet by hand becomes the job's sheet, as in
/// the window (ST18); the note says so ("" when nothing changed).
fn picks_job_sheet(job: &mut JobFile, f: &SheetFormat) -> String {
    let was = (job.spec.w, job.spec.h, job.spec.pick);
    if !job.spec.pick_format(f) || (job.spec.w, job.spec.h, job.spec.pick) == was {
        return String::new();
    }
    format!(" The job's sheet is now {:.0} × {:.0} mm: nest nests only on that size (set-sheet pick=stock for any size in stock).", f.w, f.h)
}

fn set_spec_fields(spec: &mut SheetSpec, a: &Args, ctx: &Ctx) -> Result<(), String> {
    let pos = |k: &str, v: f64, min: f64| if v >= min { Ok(v) } else { Err(format!("{k} must be at least {min}")) };
    if let Some(v) = a.num("w")? {
        spec.w = pos("w", v, 1.0)?;
    }
    if let Some(v) = a.num("h")? {
        spec.h = pos("h", v, 1.0)?;
    }
    if let Some(v) = a.num("margin")? {
        spec.margin = pos("margin", v, 0.0)?;
    }
    if let Some(v) = a.num("gap")? {
        spec.gap = pos("gap", v, 0.0)?;
    }
    if let Some(v) = a.str("material") {
        spec.material = material_from(&v, &ctx.cfg)?;
    }
    if let Some(v) = a.num("thickness")? {
        spec.thickness = pos("thickness", v, 0.01)?;
    }
    set(&mut spec.level, int_in(a, "level", 1..=5, "level is 1 to 5")?.map(|v| v as u8));
    if let Some(v) = a.str("machine") {
        use crate::machine::MachineKind::*;
        spec.machine = pick(&v, "machine", &[("laser", Laser), ("plasma", Plasma), ("oxyfuel", Oxyfuel), ("waterjet", Waterjet), ("laserpunch", LaserPunch), ("punch", Punch)])?;
    }
    Ok(())
}

/// Run an operation that needs no job. `open`: the job open in the session,
/// if any (deleting a material it uses is refused, JOB-88).
pub fn run_global(ctx: &Ctx, op: &Op, args: &Value, open: Option<&JobFile>) -> Result<Outcome, String> {
    let a = Args(args);
    match op.name {
        "catalog" => Ok(Outcome::read("Choices for the operations.", catalog())),
        "tube-sizes" => sizes_info(&tubesizes::Book::load(&ctx.library_dir)?, &a),
        "tube-size-save" => save_size(ctx, &a, None),
        "tube-size-remove" => {
            let name = a.need_str("size")?;
            let book = tubesizes::Book::remove(&ctx.library_at(), &name, &a.need_str("revision")?)?;
            Ok(Outcome::read(format!("Removed tube size {name}. Jobs and counted bars are unchanged."),
                json!({"revision":book.revision, "saved":book.saved, "sizes":book.entries})))
        }
        "tube-stock" => {
            let book = barstock::Book::load(&ctx.library_dir)?;
            let n = book.stock.lots.len();
            let total: u64 = book.stock.lots.iter().map(|l| u64::from(l.qty)).sum();
            let mut data = json!({"revision":book.stock.revision, "lots":book.stock.lots, "on_hand":total, "changes":book.history.len()});
            if a.bool("history")?.unwrap_or(false) { data["history"] = json!(book.history); }
            Ok(Outcome::read(format!("{total} bars on hand in {n} lots."),data))
        }
        "tube-count" => stock_change(barstock::Book::count(&ctx.library_at(), &a.need_str("revision")?,
            &a.need_str("ref")?, a.qty("qty")?.ok_or("Give the count on hand.")?)?),
        "tube-coverage" => {
            use super::tubebench;
            let dir = a.need_str("folder")?;
            let slot = lt8_slot(&a)?;
            let strict = a.bool("strict")?.unwrap_or(false);
            let redraw = a.bool("redraw")?.unwrap_or(false);
            let require = a.str("require").as_deref().map(tubebench::Requirements::parse).transpose()?;
            let min_settings = minimum_settings(&a)?;
            let expect = a.str("expect");
            if expect.as_ref().is_some_and(|s| s.len()!=64 || !s.bytes().all(|b|b.is_ascii_hexdigit())) {
                return Err("Give all 64 hexadecimal digits from coverage.set_sha256.".into());
            }
            let report = tubebench::Inspection::read(Path::new(&dir), slot, |_,_| true)?;
            let moves = a.bool("move_check")?.unwrap_or(false);
            let setups = a.bool("setup_check")?.unwrap_or(false);
            report.require(strict || moves || setups, redraw, require.as_ref(), min_settings, expect.as_deref())?;
            if setups { report.require_setups()?; }
            if moves { report.require_moves()?; }
            tube_review_out(ctx, &a, &report, report.summary())
        }
        "help" => super::help::run(&a),
        // AG18: with no job open, this PC alone.
        "ready" => super::ready::run(ctx, None, &a),
        "tube-bench" => tube_bench(&a),
        "tube-presets" => {
            let book = tubelt8::preset::Book::load(&ctx.library_dir)?;
            Ok(Outcome::read(
                format!("{} saved LT8 presets. Use tube-target to review one.", book.entries.len()),
                json!({"revision":book.revision, "saved":book.saved, "presets":book.entries}),
            ))
        }
        "tube-preset-save" => {
            use tubelt8::preset::{Book, Preset};
            let settings = a.need_str("settings")?;
            let path = Path::new(&settings);
            let mut profile = tubelt8::Profile::read(path, lt8_slot(&a)?)?;
            profile.expect_settings(a.str("expect_settings").as_deref())?;
            let report = profile.target_report()?;
            if a.bool("settings_check")?.unwrap_or(false) {
                report.require()?;
            }
            profile.choices = lt8_choices(&a, profile.choices)?;
            let preset = Preset::from_review(&a.need_str("preset")?, path, &profile, &a.need_str("grade")?)?;
            let book = Book::save(&ctx.library_at(), preset.clone(), a.str("replace").as_deref())?;
            Ok(Outcome::read(
                format!("Saved LT8 preset {}. {}", preset.name, report.summary()),
                json!({"revision":book.revision, "saved":book.saved, "preset":preset, "target":report}),
            ))
        }
        "tube-preset-remove" => {
            let name = a.need_str("preset")?;
            let book = tubelt8::preset::Book::remove(&ctx.library_at(), &name, &a.need_str("revision")?)?;
            Ok(Outcome::read(
                format!("Removed the LT8 preset {name}. The source file is unchanged."),
                json!({"revision":book.revision, "saved":book.saved, "presets":book.entries}),
            ))
        }
        "tube-target" => {
            let review = if a.get("preset").is_some() || a.get("preset_revision").is_some() {
                lt8_profile(ctx, &a)?.0.target_report()?
            } else {
                tubelt8::target::Report::read(Path::new(&a.need_str("settings")?), lt8_slot(&a)?)?
            };
            super::tubelt8::target::check_digest(&review.settings_sha256, a.str("expect_settings").as_deref())?;
            if a.bool("settings_check")?.unwrap_or(false) {
                review.require()?;
            }
            tube_review_out(ctx, &a, &review, review.summary())
        }
        "tube-bpx" => {
            let review = super::tubebpx::Review::read(Path::new(&a.need_str("file")?))?;
            if a.bool("counters")?.unwrap_or(false) {
                review.accounting.require()?;
            }
            tube_review_out(ctx, &a, &review, review.summary())
        }
        "tube-step" => {
            let review = step_review(&a)?;
            tube_review_out(ctx, &a, &review, review.summary())
        }
        "tube-design" => tube_design(ctx, &a),
        "tube-bpf" => {
            let choice=a.str("playback");
            let head = head_request(&a)?;
            let mut review = checked_bpf(&a, a.bool("paths")?.unwrap_or(false) || choice.is_some() || head.is_some())?;
            let mut message = review.summary();
            if let Some(request) = head {
                review.programs.check_head(&request)?;
                if let Some(report) = &review.programs.head_check {
                    message.push(' ');
                    message.push_str(&report.summary());
                }
            }
            let run=choice.as_deref().map(|t|super::tubeplay::Run::saved(&review.programs,t)).transpose()?;
            tube_path_out(ctx, &a, &review, message, run, None)
        }
        "stock" => stock_op(ctx, &a),
        "material" => super::materialops::run(ctx, &a, open),
        "machines" => Ok(Outcome::read(format!("Active machine: {}.", ctx.cfg.machine().name), machines(ctx))),
        "posts" => {
            let (text, data) = super::posts::report(&ctx.cfg, &ctx.version);
            Ok(Outcome::read(text, data))
        }
        "import-xml" => import_xml(ctx, &a),
        "work-orders" => super::workorderops::list(ctx, &a),
        "work-order-open" => super::workorderops::open(ctx, &a),
        "job-folders" => super::folderops::run(ctx, &a, crate::library::Kind::Job),
        "part-folders" => super::folderops::run(ctx, &a, crate::library::Kind::Product),
        "shop" => super::shop::run(ctx, &a),
        "feedback" => super::feedback::run(ctx, &a),
        "app-folders" => {
            let r = super::setup::Roots::of(&ctx.library_dir, &ctx.pc_dir);
            Ok(Outcome::read(super::setup::lines(&ctx.cfg, &r), super::setup::report(&ctx.cfg, &r)))
        }
        "library-check" => {
            let rounds = match a.int("rounds")? {
                Some(n) if n < 1 => return Err(format!("rounds {n}: at least 1")),
                n => n.map(|n| n as u64),
            };
            let minutes = a.num("minutes")?.unwrap_or(1.0);
            refuse_if!(!(minutes > 0.0), format!("minutes {minutes}: above 0"));
            let opt = super::librarycheck::Options { minutes, rounds, pc: a.str("pc").unwrap_or_default() };
            let rep = super::librarycheck::run(Path::new(&a.need_str("folder")?), &ctx.library_dir, &opt)?;
            // The report is the plain text (`--text` prints just it); FAIL is a refusal (exit code 1).
            if rep.passed { Ok(Outcome::read(rep.text, Value::Null)) } else { Err(rep.text) }
        }
        "drawing-layers" => {
            let path = a.need_str("path")?;
            let parts = read_drawing(ctx, Path::new(&path), &a)?;
            let mut layers: BTreeMap<String, usize> = BTreeMap::new();
            for p in &parts {
                for (l, n) in p.drawing.layers() {
                    *layers.entry(l).or_insert(0) += n;
                }
            }
            let mut roles = crate::formats::default_roles(&parts);
            // DX3: rows that start as "Leave out", with why.
            let hidden: BTreeMap<String, String> = parts.iter().flat_map(|p| p.drawing.hidden.clone()).collect();
            let start = roles.clone();
            if let Some(spec) = a.str("layers") {
                set_layer_roles(&mut roles, &spec)?;
            }
            // What each part comes in as with those roles, as the import window's
            // preview shows it (IM10): its size, holes and contours (IM12), or
            // why it can't be made.
            let sizes: Vec<Value> = parts
                .iter()
                .map(|p| match crate::dxf::build(&p.drawing, &roles) {
                    Ok((g, rep)) => {
                        let list = g.contour_list();
                        let rows: Vec<Value> = list
                            .iter()
                            .enumerate()
                            .map(|(k, c)| {
                                let (lo, hi) = c.pts.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]));
                                json!({"contour": k + 1, "kind": contours::kind(&list, k), "state": c.state.key(), "length_mm": r1(c.length()), "box": [r1(lo[0]), r1(lo[1]), r1(hi[0]), r1(hi[1])]})
                            })
                            .collect();
                        json!({"w": r1(g.w), "h": r1(g.h), "holes": g.holes.len(), "contours": rows, "notes": crate::engine::import_notes(&path, &rep)})
                    }
                    Err(e) => json!({"error": e}),
                })
                .collect();
            let first = sizes.first().and_then(|v| Some((v["w"].as_f64()?, v["h"].as_f64()?))).map_or(String::new(), |(w, h)| format!(", {w} × {h} mm"));
            let data = json!({
                "layers": layers,
                "default_roles": start.iter().map(|(k, v)| (k.clone(), v.label())).collect::<BTreeMap<_, _>>(),
                "roles": roles.iter().map(|(k, v)| (k.clone(), v.label())).collect::<BTreeMap<_, _>>(),
                "left_out_by_default": hidden,
                "parts": parts.len(),
                "sizes": sizes,
            });
            Ok(Outcome::read(format!("{} layer(s) in {path}{}{first}.", layers.len(), if parts.len() > 1 { format!(" ({} parts)", parts.len()) } else { String::new() }), data))
        }
        n => Err(format!("{n} needs a job")),
    }
}

/// The `format` choices: every drawing format's key.
const FORMATS: &[&str] = &["dxf", "dwg", "mec", "iges", "pdf", "essi", "dstv", "geo"];

fn read_drawing(ctx: &Ctx, path: &Path, a: &Args) -> Result<Vec<crate::formats::ReadPart>, String> {
    let fmt = match a.str("format") {
        Some(f) => Some(crate::formats::Format::from_key(&f).ok_or_else(|| format!("format: '{f}' is not one of {}", FORMATS.join(", ")))?),
        None => None,
    };
    use crate::formats::pdf::{Layers, Pages};
    let opts = crate::formats::ReadOpts {
        essi_dialect: a.str("dialect"),
        pdf_scale: a.num("scale")?,
        pdf_pages: a.str("pages").map(|p| if p == "separate" { Pages::Separate } else { Pages::SideBySide }),
        pdf_layers: a.str("pdf_layers").map(|l| match l.as_str() {
            "pdf" => Layers::PdfLayers,
            "one" => Layers::None,
            _ => Layers::Colour,
        }),
        ..Default::default()
    };
    crate::formats::read_file_with(path, fmt, &ctx.cfg, opts)
}

/// UP7: a picture, drawing or program is never written over a job file or
/// one of the Library's own records: a job file (`.snjob`, or any file
/// holding a job, stamped or not), a library part record, the list, the
/// folder trees, the stock, the material list (the Library's or this PC's),
/// the shop file or a PC's record, nor over any file a version of this
/// program records it wrote. An export of its own (PNG, DXF, CNC) is never
/// refused by where it is: beside a Library job is fine. `out` is judged
/// where it really is (a relative path, `..` or a link to a record counts).
/// UP16: nothing written while this session's Library is a trial copy may
/// land in the real shop folder: programs, pictures and drawings neither.
/// UP27: nor while the shop file that says whether this is a trial can't
/// be read, in the Library folder or any shop folder.
pub(super) fn trial_guard(ctx: &Ctx, out: &Path, what: &str) -> Result<(), String> {
    let versions = ctx.versions();
    crate::shared::shop_file_read(out, &versions, what)?;
    match versions.trial_of {
        Some(shop) => crate::shared::trial_may_write(out, &shop, what),
        None => Ok(()),
    }
}

pub(super) fn refuse_protected(ctx: &Ctx, out: &Path) -> Result<(), String> {
    trial_guard(ctx, out, &out.display().to_string())?;
    let refused = || Err(format!("{} is a job file or one of the Library's own files: pictures, drawings and programs are never written over those. Pick another out. Nothing was written.", out.display()));
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let at = real(out).or_else(|| Some(real(out.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new(".")))?.join(out.file_name()?))).unwrap_or_else(|| out.to_path_buf());
    if at.extension().is_some_and(|e| e.eq_ignore_ascii_case(jobfile::EXT)) {
        return refused();
    }
    // What the file there is: one of this program's (stamped, or in one of
    // its formats, as a job file saved before stamps is).
    #[derive(serde::Deserialize)]
    struct Format {
        #[serde(default)]
        format: Option<String>,
    }
    if let Ok(b) = std::fs::read(&at) {
        let ours = serde_json::from_slice::<Format>(&b).ok().and_then(|k| k.format).is_some_and(|f| f.starts_with("nestpro-"));
        if ours || crate::shared::recorded_version(&b).is_some() {
            return refused();
        }
    }
    // The Library's records by where they are: its JSON files at the top
    // (the list, the shop file, the folder trees) and in Products, Shop and
    // Sheets (library parts, PCs' records, stock, material list).
    if let Some(lib) = real(&ctx.library_dir) {
        if let Ok(rel) = at.strip_prefix(&lib) {
            let json = rel.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"));
            let first = rel.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
            if json && (rel.components().count() == 1 || ["Products", crate::shop::PCS, crate::stock::FOLDER].contains(&first.as_str())) {
                return refused();
            }
        }
    }
    if real(&ctx.pc_dir).is_some_and(|d| at == d.join(crate::materials::FILE)) {
        return refused();
    }
    Ok(())
}

/// The Library, as the agent's user (LB5).
pub(super) fn library(ctx: &Ctx) -> Result<crate::library::Library, String> {
    reach_library(ctx, "Nothing was read from or saved to the Library, and the job is as it was")?;
    Ok(crate::library::Library::open(&ctx.library_dir, &ctx.who, &ctx.clock)?.watching(&ctx.watch).on_version(&ctx.version))
}

/// The Library folder can be used, or the refusal naming it, what was left
/// as it was (`kept`) and what to do instead (LB11, LB12, LB13). Nothing is
/// made either way.
pub(super) fn reach_library(ctx: &Ctx, kept: &str) -> Result<(), String> {
    crate::library::usable(&ctx.library_dir).map_err(|e| format!("{e} {kept}: try again once it can be reached."))
}

fn who(job: &JobFile, t: &[usize]) -> String {
    if t.len() == 1 { format!("'{}'", job.parts[t[0]].name) } else { format!("{} parts", t.len()) }
}

/// `leads on=`: which cuts auto / delete act on (LE12).
fn lead_scope(a: &Args) -> Result<nest::LeadScope, String> {
    match a.str("on").as_deref().unwrap_or("all") {
        "all" => Ok(nest::LeadScope::All),
        "holes" => Ok(nest::LeadScope::Holes),
        "outline" => Ok(nest::LeadScope::Outline),
        o => Err(format!("on='{o}'? Use all, holes or outline.")),
    }
}

fn scope_words(s: nest::LeadScope) -> &'static str {
    match s {
        nest::LeadScope::All => "",
        nest::LeadScope::Holes => " on the holes",
        nest::LeadScope::Outline => " on the outline",
    }
}

fn joints_op(job: &mut JobFile, a: &Args) -> Result<Outcome, String> {
    use nest::JointRule;
    let mode = a.need_str("mode")?;
    let every = a.num("every")?;
    let count = a.qty("count")?;
    refuse_if!(mode != "auto" && (count.is_some() || every.is_some()), "Use mode=auto to set count or every.");
    if let Some(numbers) = a.str("contours") {
        let parts = parts_sel(&job.parts, a.get("parts"), true)?;
        refuse_if!(parts.len() != 1, "Choose one part with parts= for these contours.");
        let i = parts[0];
        let part = &job.parts[i];
        let picks = contours::parse_numbers(&numbers, contours::list(part).len())?;
        let rule = match (mode.as_str(), count, every) {
            ("auto", Some(n), None) => Some(JointRule::Count(n)),
            ("auto", None, Some(d)) => Some(JointRule::Every(d)),
            ("auto", _, _) => return Err("Set either count or every for the selected contours.".into()),
            ("delete", _, _) => Some(JointRule::Off),
            ("reset", _, _) => None,
            _ => return Err("Use mode=auto, delete or reset.".into()),
        };
        job.parts[i].tech = feature_joints(part, &picks, rule)?;
        return Ok(Outcome::msg(format!("Updated micro-joints on {} contour(s) of '{}'. Check part-info for planned_joints.", picks.len(), job.parts[i].name)));
    }
    refuse_if!(count.is_some() || mode == "reset", "Specify contours from part-info for count or reset.");
    match mode.as_str() {
        "auto" => {
            refuse_if!(every.is_some_and(|e| e <= 0.0), "every must be more than 0 mm (use mode=delete to remove joints)");
            let mt = crate::ct1::for_spec(&job.spec);
            let mut o = edit_tech(job, a, TechEdit::auto_joints(&mt, every), "Automatic micro-joints")?;
            o.message.push_str(" Spacing follows the machine's size limits. Feature settings stay in effect.");
            Ok(o)
        }
        "delete" => edit_tech(job, a, TechEdit::DeleteJoints, "Micro-joints removed"),
        m => Err(format!("joints mode '{m}'?")),
    }
}

/// shred (HD1–HD12): Automatic, delete, or cutouts set by hand, with the
/// settings given; the answer says what each part now shreds.
fn shred_op(job: &mut JobFile, a: &Args) -> Result<Outcome, String> {
    let mode = a.need_str("mode")?;
    let pattern = match a.str("pattern") {
        Some(k) => Some(nest::ShredPattern::from_key(&k).ok_or_else(|| format!("pattern '{k}'? Use grid or cross."))?),
        None => None,
    };
    let piece = a.num("piece")?;
    refuse_if!(piece.is_some_and(|v| !(nest::SHRED_PIECE_MIN..=nest::SHRED_PIECE_MAX).contains(&v)), format!("piece is {}–{} mm: the largest piece the scrap is cut into.", nest::SHRED_PIECE_MIN, nest::SHRED_PIECE_MAX));
    let larger = a.num("larger")?;
    refuse_if!(larger.is_some_and(|v| !(0.0..=100_000.0).contains(&v)), "larger is 0 mm or more: the size a cutout must pass to be shredded.");
    let lead = a.num("lead")?;
    refuse_if!(lead.is_some_and(|v| !(0.0..=nest::SHRED_LEAD_MAX).contains(&v)), format!("lead is 0–{} mm (0 = pierce at the line's end).", nest::SHRED_LEAD_MAX));
    refuse_if!(mode == "delete" && (pattern.is_some() || piece.is_some() || larger.is_some() || lead.is_some()), "mode=delete takes no settings: it removes every shred line. Use mode=auto to change them.");
    refuse_if!(larger.is_some() && mode != "auto", "larger is the size Automatic shreds from: give it with mode=auto.");
    let settings = |base: nest::Shred| nest::Shred {
        pattern: pattern.unwrap_or(base.pattern),
        piece: piece.unwrap_or(base.piece),
        larger_than: larger.unwrap_or(base.larger_than),
        lead: lead.unwrap_or(base.lead),
        ..base
    };
    let targets = parts_sel(&job.parts, a.get("parts"), true)?;
    let what = match (mode.as_str(), a.str("contours")) {
        ("auto", None) => {
            for &i in &targets {
                let base = job.parts[i].tech.map(|t| t.shred).unwrap_or_default();
                let holes = cut_holes(&job.parts[i]);
                TechEdit::AutoShred(settings(base)).apply(&mut job.parts[i].tech, holes);
            }
            "Shred cutouts on"
        }
        ("delete", None) => {
            for &i in &targets {
                let holes = cut_holes(&job.parts[i]);
                TechEdit::DeleteShred.apply(&mut job.parts[i].tech, holes);
            }
            "Shred lines removed"
        }
        ("on" | "off" | "reset", Some(numbers)) => {
            refuse_if!(targets.len() != 1, "Choose one part with parts= for these cutouts.");
            let i = targets[0];
            let picks = contours::parse_numbers(&numbers, contours::list(&job.parts[i]).len())?;
            let on = match mode.as_str() {
                "on" => Some(true),
                "off" => Some(false),
                _ => None,
            };
            let mut t = shred_cutouts(&job.parts[i], &picks, on)?;
            if let Some(x) = t.as_mut().filter(|_| pattern.is_some() || piece.is_some() || lead.is_some()) {
                x.shred = settings(x.shred);
            }
            // Its last pick put back: no technology of its own again (HD13).
            if t == Some(crate::cnc::auto_tech()) {
                t = None;
            }
            job.parts[i].tech = t;
            match on {
                Some(true) => "Cutouts shredded",
                Some(false) => "Cutouts kept whole",
                None => "Cutouts back to Automatic",
            }
        }
        ("on" | "off" | "reset", None) => return Err("Give the cutouts with contours= (part-info's numbers) for on, off or reset.".into()),
        (_, Some(_)) => return Err("contours goes with mode=on, off or reset; auto and delete work on whole parts.".into()),
        (m, None) => return Err(format!("shred mode '{m}'? Use auto, delete, on, off or reset.")),
    };
    // What each part now shreds, by part-info's numbers.
    let kerf = crate::kerf::kerf_mm(&job.spec);
    let rows: Vec<Value> = targets
        .iter()
        .map(|&i| {
            let p = &job.parts[i];
            let cuts = dxf::cut_order(&contours::list(p));
            let s = p.tech.map(|t| t.shred).unwrap_or_default();
            // A hole the job's machine punches has no scrap to shred.
            let holes = p.geometry().holes;
            let lines: Vec<_> = shred::part_lines(p, kerf).into_iter().filter(|c| holes.get(c.contour).is_none_or(|h| crate::machine::punch_for(job.spec.machine, h, true).is_none())).collect();
            let cutouts: Vec<Value> = lines.iter().map(|c| json!({"contour": cuts.get(c.contour).map_or(0, |n| n + 1), "lines": c.lines.len()})).collect();
            json!({"part": p.name, "auto": s.auto, "pattern": s.pattern.key(), "piece_mm": r1(s.piece), "larger_mm": r1(s.larger_than), "lead_mm": r1(s.lead), "cutouts": cutouts, "lines": lines.iter().map(|c| c.lines.len()).sum::<usize>()})
        })
        .collect();
    let total: usize = rows.iter().map(|r| r["lines"].as_u64().unwrap_or(0) as usize).sum();
    let cutouts: usize = rows.iter().map(|r| r["cutouts"].as_array().map_or(0, Vec::len)).sum();
    let mut o = Outcome::msg(format!("{what} for {}: {} shredded with {}.", who(job, &targets), crate::design::count(cutouts, "cutout"), crate::design::count(total, "line")));
    o.data = json!({ "parts": rows });
    Ok(o)
}

fn edit_tech(job: &mut JobFile, args: &Args, e: TechEdit, what: &str) -> Result<Outcome, String> {
    let t = parts_sel(&job.parts, args.get("parts"), true)?;
    for &i in &t {
        let holes = cut_holes(&job.parts[i]);
        e.apply(&mut job.parts[i].tech, holes);
    }
    Ok(Outcome::msg(format!("{what} for {}.", who(job, &t))))
}

// ---------------------------------------------------------------------------
// Sheets from the stock, and the stock operation.
// ---------------------------------------------------------------------------

/// The sheet `ref=` (from stock, matching the job, one still free for it) or
/// `w=`/`h=` names; neither = the job's sheet. `replacing`: the sheet being
/// changed (the stock sheet it is now counts as free).
fn sheet_source(job: &JobFile, ctx: &Ctx, a: &Args, replacing: Option<usize>) -> Result<SheetFormat, String> {
    if let Some(r) = a.str("ref") {
        let st = ctx.stock()?;
        let it = st.get(&r).ok_or_else(|| format!("No sheet '{r}' in stock — see stock mode=list."))?;
        refuse_if!(it.material != job.spec.material || (it.thickness - job.spec.thickness).abs() > crate::stock::TOL, format!("'{r}' is {} {} mm; the job is {} {} mm.", super::material::name_or(it.material, "?"), it.thickness, super::material::name_or(job.spec.material, "?"), job.spec.thickness));
        if !ctx.cfg.stock.allow_no_stock && stockflow::free_beyond(it, &job.held, &job.formats, job.sheets.len(), replacing) <= 0 {
            let used = job.formats.iter().take(job.sheets.len()).filter(|f| f.stock_ref == r).count();
            return Err(format!("'{r}' has no more in stock ({} on the rack, the job already uses {used}).", it.qty));
        }
        // SR4: a sheet cut several times needs a stock sheet for every cycle.
        if let Some(k) = replacing.filter(|_| !ctx.cfg.stock.allow_no_stock) {
            let (runs, free) = (job.runs(k), stockflow::free_beyond(it, &job.held, &job.formats, job.sheets.len(), Some(k)));
            refuse_if!(free < runs as i32, format!("Sheet {} is cut {runs} times, but only {free} of '{r}' are free for it — lower its cycles first (sheet-cycles), or add sheets to stock.", k + 1));
        }
        return Ok(SheetFormat::from_stock(it));
    }
    match (a.num("w")?, a.num("h")?) {
        (Some(w), Some(h)) if w > 0.0 && h > 0.0 => Ok(SheetFormat::rect(w, h)),
        (None, None) => Ok(SheetFormat::rect(job.spec.w, job.spec.h)),
        _ => Err("give both w and h (mm, above 0), or ref".into()),
    }
}

/// sheet-list (JS1–JS6): the job's own sheets to nest on.
fn sheet_list_op(job: &mut JobFile, ctx: &Ctx, a: &Args) -> Result<Outcome, String> {
    use super::sheetlist;
    let from1 = |k: &str, missing: &str| -> Result<usize, String> {
        let n = a.int(k)?.ok_or(missing)?;
        refuse_if!(n < 1, format!("{k} is from 1"));
        usize::try_from(n - 1).map_err(|_| format!("{k} is from 1"))
    };
    let line = || from1("line", "give line= (from 1; see sheet-list mode=list)");
    let qty = |default| sheet_qty(a, default, "qty is 1 or more (or as_needed=true)");
    let mode = a.str("mode").unwrap_or_else(|| "list".into());
    let msg = match mode.as_str() {
        "list" => {
            let m = if job.spec.sheet_list.is_empty() {
                "The job's sheet list is empty: nest uses the stock and the job's sheet size as the Do All options say. Add sheets with sheet-list mode=add.".to_string()
            } else {
                let u = list_usage(job, default_zoned(job));
                let lines: Vec<String> = job
                    .spec
                    .sheet_list
                    .iter()
                    .enumerate()
                    .map(|(k, l)| {
                        let n = u.as_ref().map(|u| u.lines.get(k).copied().unwrap_or(0));
                        let used = match (l.qty, n) {
                            (Some(q), Some(n)) => format!(" — the nesting uses {n} of {q}"),
                            (None, Some(n)) => format!(" — the nesting uses {n}"),
                            _ => String::new(),
                        };
                        format!("{}. {}{used}", k + 1, sheetlist::describe(l))
                    })
                    .collect();
                format!("The job's sheet list, nested on first (counted lines in the order that wastes least):\n{}", lines.join("\n"))
            };
            return Ok(Outcome::read(m, list_data(job)));
        }
        "add" => {
            let q = qty(Some(1))?;
            // JS11: a stock line asks for at most what is free of it.
            let (l, free) = match (a.str("ref"), a.num("w")?, a.num("h")?) {
                (Some(r), None, None) => {
                    let st = ctx.stock()?;
                    let it = st.get(&r).ok_or_else(|| format!("No sheet '{r}' in stock — see stock mode=list, or give w= and h= for a size of its own."))?;
                    sheetlist::check_stock_item(&job.spec, it)?;
                    let free = (!ctx.cfg.stock.allow_no_stock).then(|| it.qty + job.held.get(&it.reference).copied().unwrap_or(0));
                    (ListSheet::stock(it, q), free)
                }
                (None, Some(w), Some(h)) => (ListSheet::size(w, h, q), None),
                (Some(_), _, _) => return Err("give ref= or w= and h=, not both".into()),
                _ => return Err("give ref= (a stock sheet, remnant or drop) or both w= and h= (mm)".into()),
            };
            sheetlist::add_counted(&mut job.spec, l, free)?
        }
        "from_added" => {
            // JS15: the sheets added by hand become counts on the list.
            job.normalise_formats();
            let m = sheetlist::count_added(&mut job.spec, &mut job.sheets, &mut job.formats, &mut job.cut_lines, &mut job.manual_cuts)?;
            job.stale = !job.parts.is_empty();
            return Ok(Outcome::msg(format!("{m} Nest again to use it.")).with_data(list_data(job)));
        }
        "remove" => {
            let l = sheetlist::remove(&mut job.spec, line()?)?;
            format!("Took {} off the job's sheet list.", sheetlist::describe(&l))
        }
        "qty" => {
            let i = line()?;
            let q = qty(None).and_then(|q| if q.is_none() && !a.bool("as_needed")?.unwrap_or(false) { Err("give qty= or as_needed=true".into()) } else { Ok(q) })?;
            // JS11: a stock line asks for at most what is free of it.
            let free = if sheetlist::more_asked(&job.spec, i, q) {
                sheetlist::free_of(&job.spec, &ctx.stock()?, &job.held, &job.spec.sheet_list[i].stock_ref, ctx.cfg.stock.allow_no_stock)?
            } else {
                None
            };
            sheetlist::set_qty_counted(&mut job.spec, i, q, free)?;
            format!("Line {} is now {}.", i + 1, sheetlist::describe(&job.spec.sheet_list[i]))
        }
        "move" => {
            let i = line()?;
            let to = from1("to", "give to= (from 1)")?;
            sheetlist::move_to(&mut job.spec, i, to)?;
            format!("Moved line {} to {}: nest takes the list in this order.", i + 1, to.min(job.spec.sheet_list.len() - 1) + 1)
        }
        "clear" => {
            let n = job.spec.sheet_list.len();
            job.spec.sheet_list.clear();
            format!("Cleared the job's sheet list ({n} line(s)); nest uses the stock and the job's sheet size again.")
        }
        m => return Err(format!("mode is list, add, remove, qty, move, clear or from_added (not '{m}')")),
    };
    job.stale |= !job.sheets.is_empty();
    Ok(Outcome::msg(format!("{msg} Nest again to use it.")).with_data(list_data(job)))
}

/// The job's sheet list for agents, with what its nesting took from each
/// line and after it (JS13).
fn list_data(job: &JobFile) -> Value {
    list_data_as(job, default_zoned(job))
}

/// `list_data` for a nesting whose part groups nest in zones (`zoned`) or not.
fn list_data_as(job: &JobFile, zoned: bool) -> Value {
    let u = list_usage(job, zoned);
    let mut d = json!({ "sheet_list": super::sheetlist::to_json(&job.spec, u.as_ref()) });
    if let (Some(o), Value::Object(r)) = (d.as_object_mut(), super::sheetlist::rest_json(u.as_ref())) {
        o.extend(r);
    }
    d
}

/// What the job's nesting takes from its sheet list (JS13): None when it has
/// none, it is out of date (the list or the parts changed since), or its
/// part groups nest in zones of their own (`zoned`: the list isn't used then).
fn list_usage(job: &JobFile, zoned: bool) -> Option<super::sheetlist::Usage> {
    let nested = job.sheets.iter().any(|s| !s.is_empty());
    (nested && !job.stale && !zoned).then(|| super::sheetlist::usage(&job.spec, &job.formats, &job.sheets))
}

/// Were the job's part groups nested in zones of their own: as its last
/// `nest` recorded, else as nest does by default (the machine's setting)?
fn default_zoned(job: &JobFile) -> bool {
    job.zoned.unwrap_or_else(|| crate::ct1::active().group_parts && nest::part_groups(&job.parts).len() > 1)
}

/// How many of a sheet: qty= (1 or more; `below_one` refuses less), none
/// (as many as needed) for as_needed=true, or `default` when neither is given.
fn sheet_qty(a: &Args, default: Option<u32>, below_one: &str) -> Result<Option<u32>, String> {
    match (a.bool("as_needed")?.unwrap_or(false), a.int("qty")?) {
        (true, Some(_)) => Err("give qty= or as_needed=true, not both".into()),
        (true, None) => Ok(None),
        (false, Some(n)) if n >= 1 => Ok(Some(n.min(super::sheetlist::MAX_QTY as i64) as u32)),
        (false, Some(_)) => Err(below_one.into()),
        (false, None) => Ok(default),
    }
}

/// Sizes typed as "1524x1219, 610x610" (mm).
fn parse_sizes(t: &str) -> Result<Vec<[f64; 2]>, String> {
    t.split([',', ';'])
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| {
            let v: Vec<f64> = x.split(['x', 'X', '×', '*']).map(finite).collect::<Option<_>>().ok_or_else(|| format!("size '{x}': give length x width in mm, e.g. 1524x1219"))?;
            match v[..] {
                [a, b] if a > 0.0 && b > 0.0 => Ok([a, b]),
                _ => Err(format!("size '{x}': give length x width in mm, both above 0, e.g. 1524x1219")),
            }
        })
        .collect()
}

/// remnant mode=drops (SD3, SD8): the ways the standard drops can cut the
/// sheet's leftover; layout=N cuts it that way.
fn drops_op(parts: &[Part], sheet: &[Placed], sp: &SheetSpec, ctx: &Ctx, a: &Args, job: &mut JobFile, s: usize) -> Result<Outcome, String> {
    use super::drops::Outcome as Why;
    let st = &ctx.cfg.stock;
    let sizes = match a.str("sizes") {
        Some(t) => parse_sizes(&t)?,
        None => st.drops.sizes.clone(),
    };
    refuse_if!(sizes.is_empty(), "No standard drop sizes: give sizes=\"1524x1219,610x610\" (mm), or add them in the window's Sheet Remnants options.");
    let v = super::drops::layouts(parts, sheet, &job.format(s), sp, &st.line, &sizes, st.min_remnant_m2).map_err(|w| match w {
        Why::NotStrip => format!("Standard drops work with the strip and L shapes of the remnant line, and the Sheet Remnants options have {} (set in the window).", st.line.shape.label()),
        Why::NoRoom => format!("No remnant: less than the minimum width ({:.0} mm) is left past the parts.", st.line.min_width),
        Why::NoneFits(l, w) => format!("No standard drop fits the {l:.0} × {w:.0} mm left past the parts — it goes with the skeleton."),
    })?;
    let mm = crate::units::LenUnit::Mm;
    let data: Vec<Value> = v
        .iter()
        .enumerate()
        .map(|(i, l)| {
            json!({
                "layout": i + 1, "auto": l.auto, "summary": l.summary(mm),
                "drops": l.counts().iter().map(|(z, n)| json!({"w": r1(z[0]), "h": r1(z[1]), "count": n})).collect::<Vec<_>>(),
                "drop_area_m2": (l.drop_mm2() / 1e3).round() / 1e3, "leftover_used_pct": r1(l.used() * 100.0), "cuts": l.lines.len(),
            })
        })
        .collect();
    match a.int("layout")? {
        None => Ok(Outcome::read(format!("{} way(s) to cut the leftover on sheet {} into standard drops; layout=N cuts it that way (1 is what auto does).", v.len(), s + 1), json!(data))),
        Some(n) => {
            let l = usize::try_from(n).ok().and_then(|n| n.checked_sub(1)).and_then(|i| v.get(i)).ok_or_else(|| format!("layout {n}: give 1 to {}", v.len()))?;
            set_remnant_lines(parts, sheet, sp, job.cuts_mut(s), l.lines.clone())?;
            Ok(Outcome::msg(format!("Standard drops on sheet {}: {} — {:.0}% of the leftover, cut last.", s + 1, l.summary(mm), l.used() * 100.0)).with_data(data[n as usize - 1].clone()))
        }
    }
}

/// Put these remnant lines on a sheet in place of its old ones (refused when
/// one leaves the sheet or cuts into a part, VP4).
fn set_remnant_lines(parts: &[Part], sheet: &[Placed], spec: &SheetSpec, list: &mut Vec<CutLine>, lines: Vec<CutLine>) -> Result<(), String> {
    for l in &lines {
        match cutoff::line_clash(parts, sheet, spec, &l.pts) {
            Some(cutoff::LineClash::Part(i)) => return Err(format!("That remnant line would cut into part #{} — try another shape or a larger offset.", i + 1)),
            Some(cutoff::LineClash::OffSheet(_)) => return Err("That remnant line runs off the sheet — try another shape.".into()),
            None => {}
        }
    }
    list.retain(|l| l.kind != CutKind::Remnant);
    list.extend(lines);
    Ok(())
}

/// The automatic remnant line for a sheet that has none yet (None when it
/// has one, there's no remnant, or the line would cut a part).
pub fn auto_remnant_lines(parts: &[Part], sheet: &[Placed], f: &SheetFormat, spec: &SheetSpec, st: &crate::stock::StockSettings) -> Option<Vec<CutLine>> {
    let (lines, _) = super::drops::auto_cut(parts, sheet, f, spec, st, crate::units::LenUnit::Mm).ok()?;
    lines.iter().all(|l| cutoff::line_clash(parts, sheet, spec, &l.pts).is_none()).then_some(lines)
}

fn stock_json(s: &crate::stock::Item, clock: &crate::shared::Clock) -> Value {
    json!({
        "ref": s.reference, "kind": s.kind.label(), "material": super::material::name_or(s.material, "?"), "thickness": s.thickness, "w": r1(s.length), "h": r1(s.width), "qty": s.qty,
        "priority": s.priority, "blocked": s.locked, "remnant": s.kind.is_remnant(), "area_m2": (s.area_m2() * 1000.0).round() / 1000.0,
        // MA26: one piece's weight at its material's weight per volume.
        "weight_kg": (s.weight_kg() * 1000.0).round() / 1000.0,
        "origin": s.origin, "job": s.from_job, "irregular": s.outline.is_some(), "user": s.user_data, "created": s.created,
        // Who changed it last, and when (SV9); null for a stock from before.
        "changed_by": s.changed.as_ref().map(|c| c.by.label()), "changed_at": s.changed.as_ref().map(|c| clock.stamp(c.at)),
    })
}

fn rules_json(st: &crate::stock::StockSettings) -> Value {
    json!({
        "nest_on": st.mode().key(), "use_stock": st.use_stock, "order": st.order.label(), "remnants_first": st.remnants_first,
        "job_sheet_when_out": st.fallback_job_size, "allow_no_stock": st.allow_no_stock,
        "min_efficiency": st.min_efficiency, "efficiency_by": st.eff_mode.label(), "with_references": st.with_references,
        "remnants_on_save": st.remnants_on_save, "keep_completed_sheets": st.keep_completed, "min_remnant_m2": st.min_remnant_m2,
        "remnant_line": st.line.shape.label(), "lines_after_nesting": st.lines_after_nesting,
        // SD1: the shop's standard drop sizes (mm), set in the window.
        "standard_drops": {"on": st.drops.on, "sizes": st.drops.sizes.iter().map(|z| json!([r1(z[0]), r1(z[1])])).collect::<Vec<_>>(), "keep_odd_when_none_fits": st.drops.keep_odd},
        "best_sheet_format": st.best_format, "best_sheet_combination": st.best_combination, "combination_min_efficiency": st.combination_min,
        "max_search_seconds": st.max_seconds, "prompt_remnant_refs": st.prompt_remnant_ref, "equal_sheets": st.equal_sheets, "best_list_order": st.best_list_order,
        "criteria": { "min_w": st.criteria.min_length, "max_w": st.criteria.max_length, "min_h": st.criteria.min_width, "max_h": st.criteria.max_width },
    })
}

fn stock_op(ctx: &Ctx, a: &Args) -> Result<Outcome, String> {
    let file = Stock::file(&ctx.library_dir);
    let mat = match a.str("material") {
        Some(m) => Some(material_from(&m, &ctx.cfg)?),
        None => None,
    };
    // Picked, not yet stored: the stock change checks again under the lock (MA20).
    crate::shared::pause("stock material picked");
    let thk = a.num("thickness")?;
    let user = || [a.str("user1").unwrap_or_default(), a.str("user2").unwrap_or_default(), a.str("user3").unwrap_or_default()];
    let qty = || -> Result<i32, String> {
        match a.int("qty")? {
            None => Ok(1),
            Some(q) if q >= 1 => Ok(q.min(crate::stock::MAX_QTY as i64) as i32),
            Some(q) => Err(format!("qty {q}: at least 1")),
        }
    };
    let need_ref = || a.str("ref").ok_or_else(|| "give the sheet's ref".to_string());
    let matches = |it: &crate::stock::Item| mat.is_none_or(|m| it.material == m) && thk.is_none_or(|t| (it.thickness - t).abs() <= crate::stock::TOL);
    let describe = |it: &crate::stock::Item| format!("{} {} ({:.0} × {:.0} mm)", it.kind.label().to_lowercase(), it.reference, it.length, it.width);
    let mode = a.need_str("mode")?;
    // The stock is the Library's: none to read or change while it can't be
    // reached (LB11). The options are this PC's settings.
    if mode != "rules" {
        reach_library(ctx, "The sheet stock was not read or changed")?;
    }
    match mode.as_str() {
        "list" => {
            let st = ctx.stock()?;
            let mut crit = crate::stock::Criteria {
                min_length: a.num("min_w")?.unwrap_or(0.0),
                max_length: a.num("max_w")?.unwrap_or(0.0),
                min_width: a.num("min_h")?.unwrap_or(0.0),
                max_width: a.num("max_h")?.unwrap_or(0.0),
                show_zero_qty: a.bool("show_zero")?.unwrap_or(false),
                include_locked: true,
                quoting: true,
                ..Default::default()
            };
            match a.str("remnants").as_deref() {
                Some("none") => {
                    crit.nest_remnants = false;
                    crit.user_remnants = false;
                }
                Some("only") => crit.sheets = false,
                Some("all") | None => {}
                Some(x) => return Err(format!("remnants '{x}': only, none or all")),
            }
            let list: Vec<Value> = st.items.iter().filter(|it| matches(it) && crit.admits(it)).map(|it| stock_json(it, &ctx.clock)).collect();
            let n: i64 = st.items.iter().map(|s| s.qty.max(0) as i64).sum();
            return Ok(Outcome::read(format!("{} stock item(s) listed ({} sheet(s) and remnant(s) in stock in all). Stock file: {}", list.len(), n, file.display()), json!({ "sheets": list, "rules": rules_json(&ctx.cfg.stock) })));
        }
        "rules" => {
            return Ok(Outcome::read(
                "The Do All and Sheet Remnants options nesting and saving follow. They are the window's settings (Sheet stock → Options) and aren't changed from here.",
                rules_json(&ctx.cfg.stock),
            ))
        }
        _ => {}
    }
    // Every change re-reads the stock, changes it and saves it under the
    // Library's write lock, as the window does (LB1, STK-9).
    let m = Stock::update(&ctx.library_at(), |st| match mode.as_str() {
        "create" => {
            let (Some(w), Some(h)) = (a.num("w")?, a.num("h")?) else { return Err("create needs w and h (mm)".into()) };
            refuse_if!(w <= 0.0 || h <= 0.0, "w and h must be above 0");
            let m = mat.unwrap_or(0);
            let t = thk.ok_or("create needs the thickness")?;
            let mut it = crate::stock::Item::sheet(&a.str("ref").unwrap_or_default(), m, t, w, h, qty()?);
            if let Some(p) = a.int("priority")? {
                it.priority = p.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
            }
            it.locked = a.bool("blocked")?.unwrap_or(false);
            it.user_data = user();
            let r = st.add_sheet(it, ctx.cfg.stock.with_references)?;
            let it = st.get(&r).ok_or("the new sheet went missing")?;
            let msg = format!("Stock: {} {} {} mm — {} on the rack.", describe(it), super::material::name_or(m, "?"), t, it.qty);
            Ok(msg)
        }
        "add" | "remove" => {
            let r = need_ref()?;
            let q = qty()?;
            st.change_qty(&r, if a.need_str("mode")? == "add" { q } else { -q })?;
            let msg = match st.get(&r) {
                None => format!("'{r}' is used up and removed from stock."),
                Some(it) => format!("'{r}': {} in stock.", it.qty),
            };
            Ok(msg)
        }
        "block" | "unblock" => {
            let on = a.need_str("mode")? == "block";
            let n = match a.str("ref") {
                Some(r) => {
                    st.get(&r).ok_or_else(|| format!("No sheet '{r}' in stock."))?;
                    st.set_locked(&r, on);
                    1
                }
                None => {
                    let mut n = 0;
                    for it in st.items.iter_mut().filter(|it| matches(it)) {
                        it.locked = on;
                        n += 1;
                    }
                    n
                }
            };
            Ok(format!("{} {n} stock item(s) — {}", if on { "Locked" } else { "Unlocked" }, if on { "Do All won't use them." } else { "Do All may use them." }))
        }
        "edit" => {
            let r = need_ref()?;
            let it = st.items.iter_mut().find(|i| i.reference == r).ok_or_else(|| format!("No sheet '{r}' in stock."))?;
            for (key, slot) in [("w", &mut it.length), ("h", &mut it.width)] {
                if let Some(v) = a.num(key)? {
                    refuse_if!(it.outline.is_some(), "An irregular remnant's size comes from its outline.");
                    *slot = v.max(1.0);
                }
            }
            if let Some(p) = a.int("priority")? {
                it.priority = p.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
            }
            set(&mut it.locked, a.bool("blocked")?);
            for (k, key) in ["user1", "user2", "user3"].iter().enumerate() {
                if let Some(v) = a.str(key) {
                    it.user_data[k] = v;
                }
            }
            let msg = format!("Stock: {} updated.", describe(it));
            Ok(msg)
        }
        "delete" => {
            let r = need_ref()?;
            let it = st.get(&r).cloned().ok_or_else(|| format!("No sheet '{r}' in stock."))?;
            st.delete(&r);
            Ok(format!("{} removed from stock ({} on the rack).", describe(&it), it.qty))
        }
        m => Err(format!("stock mode '{m}'?")),
    })?;
    Ok(Outcome::read(m, Value::Null).with_files(vec![file]))
}


fn head_request(a: &Args) -> Result<Option<tube::head::Request>, String> {
    let mode = a.str("head_check");
    let margin = a.num("head_margin")?;
    let profile = a.str("head_profile");
    let approaches = a.bool("head_approach")?.unwrap_or(false);
    if mode.is_none() && margin.is_none() && profile.is_none() && !approaches {
        return Ok(None);
    }
    let mut request = tube::head::Request::parse(mode.as_deref().unwrap_or("report"), margin.unwrap_or(0.), profile.as_deref())?;
    request.approaches = approaches;
    Ok(Some(request))
}

// TU910. Defaults come only from the explicitly selected preset. Options
// on a study override the corresponding field without editing the Library.
fn lt8_choices(a: &Args, base: tubelt8::Choices) -> Result<tubelt8::Choices, String> {
    let (short_mm, medium_mm) = match (a.num("short")?, a.num("medium")?) {
        (None, None) => (base.short_mm, base.medium_mm),
        pair => pair,
    };
    Ok(tubelt8::Choices {
        nozzle: int_in(a, "nozzle", 0..=i32::MAX as i64, "Choose a nonnegative nozzle code from tube-target.")?
            .or(base.nozzle),
        extension: int_in(
            a,
            "extension",
            0..=i32::MAX as i64,
            "Choose a nonnegative extension code from tube-target.",
        )?
        .or(base.extension),
        controller_kerf: a.bool("controller_kerf")?.unwrap_or(base.controller_kerf),
        lead_limit_mm: a.num("lead_limit")?.or(base.lead_limit_mm),
        short_mm,
        medium_mm,
        rapid_cut: a
            .str("rapid_cut")
            .as_deref()
            .map(crate::lt8::rapid::Mode::parse)
            .transpose()?
            .unwrap_or(base.rapid_cut),
        mark_gas: a.str("mark_gas").as_deref().map(tubelt8::MarkGas::parse).transpose()?.unwrap_or(base.mark_gas),
    })
}

fn lt8_profile(ctx: &Ctx, a: &Args) -> Result<(tubelt8::Profile, String), String> {
    let (mut profile, grade) = if let Some(name) = a.str("preset") {
        if a.get("settings").is_some() || a.get("machine").is_some() {
            return Err("A preset selects a settings file and machine. Give preset on its own or choose settings and machine directly.".into());
        }
        let book = tubelt8::preset::Book::load(&ctx.library_dir)?;
        book.expect(a.str("preset_revision").as_deref())?;
        let saved = book.get(&name)?;
        (saved.open()?, a.str("grade").unwrap_or_else(|| saved.grade.clone()))
    } else {
        if a.get("preset_revision").is_some() {
            return Err("Give a saved preset name with preset_revision.".into());
        }
        (tubelt8::Profile::read(Path::new(&a.need_str("settings")?), lt8_slot(a)?)?, a.need_str("grade")?)
    };
    profile.expect_settings(a.str("expect_settings").as_deref())?;
    profile.choices = lt8_choices(a, profile.choices)?;
    Ok((profile, grade))
}

fn lt8_slot(a: &Args) -> Result<Option<u32>,String> {
    Ok(int_in(a,"machine",1..=u32::MAX as i64,"Give the machine slot number starting at 1.")?.map(|n|n as u32))
}

/// `tube-bench`: our LT8 programs against the maker's (TUB-13, TUB-14).
fn tube_design(ctx: &Ctx, a: &Args) -> Result<Outcome, String> {
    let report = super::tubebench::design::Report::read(Path::new(&a.need_str("file")?))?;
    let out = a.str("out").map(PathBuf::from);
    if let Some(path) = out.as_ref().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"))) {
        let view = a.str("view").unwrap_or_else(|| "front".into());
        let cam = report.camera(&view)?;
        refuse_protected(ctx, path)?;
        crate::shared::may_write_in(path, &ctx.versions(), "Tube design preview")?;
        let size = if view == "end" { [800, 800] } else { [1440, 760] };
        let bytes = report.preview.raster(cam, size)?;
        let image = image::RgbaImage::from_raw(size[0] as u32, size[1] as u32, bytes).ok_or("Invalid preview size.")?;
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
        tubeplan::save_new(path, png.get_ref())?;
        return Ok(Outcome::read(
            report.summary(),
            json!({"view":view,"source_sha256":report.source_sha256,"pixels":size}),
        )
        .with_files(vec![path.clone()]));
    }
    if a.get("view").is_some() {
        return Err("Give a new .png output file for a design view.".into());
    }
    tube_review_out(ctx, a, &report, report.summary())
}

fn checked_bpf(a: &Args, paths: bool) -> Result<tubeplan::Lt8Review, String> {
    let mut review = tubeplan::lt8_review(Path::new(&a.need_str("file")?), lt8_slot(a)?, paths)?;
    let v = &review.programs.verification;
    if a.bool("setup_check")?.unwrap_or(false) {
        v.require_setups()?;
    }
    if a.bool("move_check")?.unwrap_or(false) {
        v.require_moves()?;
    }
    if let Some(required) = fresh_check(a)? {
        required.check(v, a.bool("repair")?.unwrap_or(false))?;
    }
    tubelt8::target::check_digest(&v.settings_sha256, a.str("expect_settings").as_deref())?;
    if a.bool("settings_check")?.unwrap_or(false) {
        tubelt8::target::require_applied(v.calculated.as_ref())?;
    }
    if a.bool("end_check")?.unwrap_or(false) {
        let ends=&review.programs.verification.end_check;
        if !ends.complete() {
            let reason=ends.issue.as_deref().unwrap_or("The end record is incomplete.");
            return Err(format!("Check the original ends. {reason} Run tube-bpf without end_check to inspect the records."));
        }
    }
    if a.str("expect").is_some_and(|s| !review.programs.verification.bpf_sha256.eq_ignore_ascii_case(&s)) {
        return Err("The BPF fingerprint differs. Run tube-bpf again and check verification.bpf_sha256.".into());
    }
    if let Some(path) = a.str("design") {
        review.check_design(Path::new(&path))?;
    }
    if let Some(expected) = a.str("expect_design") {
        let d = review.design.as_ref().ok_or("Supply design with expect_design.")?;
        if !d.source_sha256.eq_ignore_ascii_case(&expected) {
            return Err("The design fingerprint differs. Run tube-design again and check source_sha256.".into());
        }
    }
    Ok(review)
}

fn fresh_check(a: &Args) -> Result<Option<super::tubebench::fresh::Required>, String> {
    super::tubebench::fresh::Required::from_args(
        a.str("fresh_check").as_deref(), a.bool("allow_source_only")?.unwrap_or(false))
}

fn minimum_settings(a: &Args) -> Result<Option<usize>, String> {
    Ok(int_in(a, "minimum_settings", 1..=5000, "Choose a minimum of 1 to 5000 distinct settings files.")?.map(|v|v as usize))
}

fn tube_bench(a: &Args) -> Result<Outcome, String> {
    let min_settings = minimum_settings(a)?;
    use super::tubebench;
    let dir = a.need_str("folder")?;
    let n = match a.int("diffs")? {
        Some(n) if !(0..=200).contains(&n) => return Err(format!("diffs {n}: give 0 to 200 places")),
        Some(n) => n as usize,
        None => 3,
    };
    let redraw = a.bool("redraw")?.unwrap_or(false);
    let require = a.str("require").as_deref().map(tubebench::Requirements::parse).transpose()?;
    let nesting = a.bool("nesting")?.unwrap_or(false);
    let profile = a.bool("profile")?.unwrap_or(false);
    let stock_check = a.bool("stock_check")?.unwrap_or(false);
    let travel_check = a.bool("travel_check")?.unwrap_or(false);
    let mut transfers = [false; 3];
    if let Some(s) = a.str("transfer_check") {
        for key in s.split(',') {
            let i = match key.trim().to_ascii_lowercase().as_str() {
                "forward" => 0,
                "reverse" => 1,
                "drawn" => 2,
                _ => return Err("Use transfer_check=forward, reverse or drawn, or a comma-separated list.".into()),
            };
            transfers[i] = true;
        }
    }
    let front_check = a.bool("front_check")?.unwrap_or(false);
    let fresh = fresh_check(a)?;
    let settings_check = a.bool("settings_check")?.unwrap_or(false);
    let expected_settings = a.str("expect_settings");
    let end_check = a.bool("end_check")?.unwrap_or(false);
    let restart_check = a.bool("restart_check")?.unwrap_or(false);
    let setup_check = a.bool("setup_check")?.unwrap_or(false);
    let move_check = a.bool("move_check")?.unwrap_or(false);
    let rebuild = a.bool("rebuild")?.unwrap_or(false);
    let package = a.bool("package")?.unwrap_or(false) || rebuild;
    let minimum=int_in(a,"minimum_studies",1..=5000,"Give a minimum from 1 to 5000 different drawings.")?.map(|n|n as usize);
    let cut_check=a.str("cut_check").as_deref().map(tubebench::CutChecks::parse).transpose()?;
    let preparation=a.str("preparation").as_deref().map(tubebench::RequiredPreparation::parse).transpose()?;
    let scope = a.str("study");
    let with_repairs = scope.as_deref() == Some("with-repairs");
    let studies=match scope.as_deref(){
        None if !transfers[2] && fresh.is_none() && minimum.is_none() && preparation.is_none() && cut_check.is_none()=>None,
        None|Some("eligible")=>Some(false),
        Some("all"|"with-repairs")=>Some(true),
        _=>return Err("Use study=eligible, study=all or study=with-repairs.".into()),
    };
    let expect = a.str("expect");
    if expect.as_ref().is_some_and(|s|s.len()!=64 || !s.bytes().all(|b|b.is_ascii_hexdigit())) {
        return Err("Use the 64 hexadecimal digits of verification.coverage.set_sha256 from a previous check.".into());
    }
    let strict = a.bool("strict")?.unwrap_or(false) || redraw || nesting || profile || stock_check || travel_check || transfers.contains(&true) || front_check || settings_check || expected_settings.is_some() || end_check || restart_check || move_check || setup_check || package || studies.is_some() || expect.is_some() || require.is_some() || min_settings.is_some();
    let mode = a.str("designs");
    let designs_hash = a.str("expect_designs");
    if mode.is_none() && designs_hash.is_some() {
        return Err("Choose designs=report, linked or match with expect_designs.".into());
    }
    if mode.is_some() && a.str("part").is_some() {
        return Err("Omit part to compare all designs with the complete BPF folder.".into());
    }
    let scores = tubebench::score_folder(Path::new(&dir), a.str("part").as_deref(), lt8_slot(a)?, n)?;
    let suite = tubebench::summary(&scores);
    let exact = scores.iter().filter(|s| s.exact()).count();
    let failed = scores.iter().filter(|s| s.error.is_some()).count();
    let (same, total) = scores.iter().fold((0usize, 0usize), |(x, y), s| (x + s.same, y + s.theirs.max(s.ours)));
    let share = if total == 0 { 0.0 } else { 100.0 * same as f64 / total as f64 };
    let rows: Vec<Value> = scores
        .iter()
        .map(|s| {
            let places: Vec<Value> = s.hunks.iter().map(|h| json!({"line": h.line, "our_line": h.our_line, "theirs": h.theirs, "ours": h.ours, "more_lines": h.more})).collect();
            json!({
                "part": s.name,
                "exact": s.exact(),
                "verified": s.verification.verified(),
                "native_stock_matches": s.verification.native_stock_matches(),
                "verification": s.verification,
                "their_lines": s.theirs,
                "our_lines": s.ours,
                "shared_lines": s.same,
                "shared_estimated": s.same_estimated,
                "percent": (s.percent() * 100.0).round() / 100.0,
                "places": s.hunk_count,
                "differences": places,
                "first_difference": s.first_diff.as_ref().map(|(k, t, o)| json!({"line": k, "theirs": t, "ours": o})),
                "error": s.error,
            })
        })
        .collect();
    let mut m = format!("{exact} of {} part(s) match the maker's LT8 program line for line; {same} of {total} lines ({:.2}%) match.", scores.len(), share);
    if failed > 0 {
        m.push_str(&format!(" {failed} part(s) couldn't be programmed or read (see error)."));
    }
    let rough = scores.iter().filter(|s| s.same_estimated).count();
    if rough > 0 {
        m.push_str(&format!(" {rough} part(s) differ in too many lines to compare exactly: their shared lines are a lower bound (shared_estimated)."));
    }
    m.push_str(&format!(" Outputs, index fields and path coordinates agree for {} of {} part(s). {} matching payloads across {} distinct settings file(s).",
        suite.verified_parts,scores.len(),suite.matching_outputs,suite.settings_files));
    m.push_str(&format!(" {} index fields checked and {} unchecked, including {} unrecognized.",
        suite.index_fields_checked,suite.index_fields_unchecked,suite.index_fields_unrecognized));
    m.push_str(&format!(" {} saved positions checked, including {} on reverse travel. {} coordinate discrepancies.",
        suite.coordinate_records,suite.reverse_records,suite.coordinate_discrepancies));
    m.push_str(&format!(" {} section reference angles and {} angle maxima checked, {} incomplete maxima.",
        suite.reference_angles,suite.angle_peaks,suite.incomplete_peaks));
    m.push_str(&format!(" Native stock matches the trim, supports and applicable weld program for {} of {} part(s).", suite.matching_native_stocks,scores.len()));
    m.push_str(&format!(" {} distinct CAM input(s).",suite.coverage.distinct_cam_inputs));
    m.push_str(&format!(" {} complete package(s) match. {} compact layout(s) with {} blocks.",suite.complete_packages,suite.matching_layouts,suite.package_blocks));
    if suite.rebuild.compared > 0 {
        let r = &suite.rebuild;
        m.push_str(&format!(
            " {} of {} rebuilt packages agree. {} of {} stored records and {} original sizes match. {} read back.",
            r.matched, r.compared, r.matching_payloads, r.records, r.matching_sizes, r.read_back
        ));
    }
    m.push_str(&format!(" Stock profiles agree on {} part(s) across {} heights, {} border elements and {} resting planes.",
        suite.stock_profiles.get("match").copied().unwrap_or(0),suite.support_positions_checked,suite.border_elements_checked,suite.resting_planes_checked));
    if settings_check {
        let c = &suite.settings_inputs;
        m.push_str(&format!(" Complete settings for {} of {} calculations. {} required inputs including {} tool codes, {} tool lengths, {} unload lengths and {} trim tolerances. {} substitute nozzles.",
            c.complete, c.checked, c.required_inputs, c.tool_codes, c.tool_lengths, c.unload_lengths, c.tolerance_inputs, c.nozzle_fallbacks));
    }
    if end_check {
        let e=&suite.ends;
        m.push_str(&format!(" {} part records agree on both ends, {} common ends and {} of {} sparse rows. {} of {} packed records agree.",
            e.complete, e.common_ends, e.equal_rows, e.recorded_rows, e.packed_matched, e.packed_compared));
        m.push_str(&format!(" {} ends have tilt across {} positions. {} shaped ends store only limits.",
            e.tilted_ends, e.tilted_degrees, e.limits_only_ends));
    }
    if setup_check {
        let a = suite.main_setup;
        let b = suite.trim_setup;
        m.push_str(&format!(" Printed cut settings verified for {} part(s). {} main and {} trim cuts, {} rows and {} fields per comparison.",
            suite.complete_setups, a.verified, b.verified, a.rows + b.rows, a.fields + b.fields));
    }
    if move_check {
        let main = suite.main_motion;
        let trim = suite.trim_motion;
        m.push_str(&format!(" Printed movements verified for {} part(s). {} main and {} trim moves, {} cycles and {} numeric fields.",
            suite.complete_moves, main.moves, trim.moves, main.cycles + trim.cycles, main.fields + trim.fields));
    }
    if restart_check {
        let a = suite.restart_main;
        let b = suite.restart_trim;
        m.push_str(&format!(" Restart decisions agree on {} part(s). Traced {} of {} main and {} of {} separate trim contacts.",
            suite.complete_restarts, a.verified, a.contacts, b.verified, b.contacts));
    }
    if front_check || suite.recorded_fronts > 0 {
        m.push_str(&format!(" {} recorded cutting-front angles in total. {} part(s) have complete records.",suite.recorded_fronts,suite.complete_fronts));
    }
    if travel_check || suite.reverse_sequences > 0 {
        m.push_str(&format!(" Complete travel agrees on {} part(s). Checked {} forward and {} reverse moves, {} paired height samples and {} split pairs.",suite.travel_matched,suite.forward_modes,suite.reverse_modes,suite.return_samples,suite.split_pairs));
    }
    if suite.estimated_forward.moves + suite.estimated_reverse.moves > 0 {
        let (f, r) = (&suite.estimated_forward, &suite.estimated_reverse);
        m.push_str(&format!(" Estimated lift requests agree on {}/{} forward and {}/{} reverse moves. {} forward and {} reverse estimates would stay down where the saved move lifts.",
            f.matched, f.moves, r.matched, r.moves, f.unexpected_down, r.unexpected_down));
    }
    if stock_check || suite.stock_geometry.matched > 0 {
        let g = &suite.stock_geometry;
        m.push_str(&format!(" Redrawn stock geometry agrees on {} of {} part(s). Checked {} outside edges, {} inside edges, {} transverse reaches, {} resting planes and {} head position flags.",
            g.matched, g.checked, g.outside_edges, g.inside_edges, g.across_positions, g.planes, suite.head_flags));
    }
    m.push_str(&format!(" Nested lengths agree on {} part(s), including inner end limits on {}.",suite.nesting_lengths_matched, suite.nesting.get("match").copied().unwrap_or(0)));
    if suite.shaped_ends > 0 {
        m.push_str(&format!(" {} of {} shaped ends match across {} angular positions.",suite.matching_end_profiles,suite.shaped_ends,suite.end_positions_checked));
    }
    m.push_str(&format!(" {} individual product paths fit, {} refused, {} unassessed.",suite.matched_paths,suite.refused_paths,suite.unassessed_paths));
    m.push_str(&format!(" Editable copies available for {} part(s) with {} feature(s).",suite.editable_parts,suite.editable_features));
    if suite.repair_parts > 0 {
        m.push_str(&format!(" Separate round-end repair proposals for {} part(s), {} changes. Fresh geometry matches {} proposal(s) across {} paths. Check any missing spans independently.",
            suite.repair_parts, suite.repair_changes, suite.matching_repair_studies, suite.repair_distances.paths));
    }
    m.push_str(&format!(" {} cuts use controller kerf. {} report CAM compensation.",suite.controller_kerf_cuts,suite.cam_kerf_cuts));
    if suite.intermediate_unloads>0 {
        m.push_str(&format!(" {} intermediate unloads. Check the order and clearances on the target. Active unloads have synthetic coverage only.",suite.intermediate_unloads));
    }
    let distinct=suite.distinct_verified_studies;
    let f = &suite.fresh_outputs;
    if f.automatic.attempts > 0 {
        m.push_str(&format!(" Whole fresh sets for {} editable parts. {} automatic and {} measured match after clock alignment. {} automatic and {} measured match when the three original source records are also set aside.",
            f.automatic.attempts, f.automatic.complete, f.measured.complete,
            f.automatic.content_complete, f.measured.content_complete));
        m.push_str(&format!(" With estimated lift requests on new drawings, {} sets match with source records set aside and {}/{} cut blocks match. Lift requests agree on {}/{} moves.",
            f.estimated.content_complete, f.estimated_blocks, f.estimated_cuts, f.transfers.matched, f.transfers.moves));
    }
    let distances=&suite.study_distances;
    m.push_str(&format!(" Fresh LT8 product paths match {} of {} complete drawings across {} paths ({} distinct verified inputs).",
        suite.matching_studies,suite.editable_parts,distances.paths,distinct));
    if distances.paths>0 {
        m.push_str(&format!(" Maximum point gaps {:.5} mm to the study and {:.5} mm in reverse.",distances.source_to_prepared_mm,distances.prepared_to_source_mm));
    }
    let prep=&suite.preparation;
    if prep.cuts>0 {
        m.push_str(&format!(" Of {} freshly prepared cuts, {} match in order of travel, {} at entry, {} by row sequence and {} in complete cut text.",
            prep.cuts,prep.count("ordered"),prep.count("entry"),prep.count("rows"),prep.count("blocks")));
        m.push_str(&format!(" With saved lift requests {} complete blocks match. Including {} measured straight leads, {} turns and {} complete blocks match.",
            prep.count("supplied-blocks"), prep.measured_leads, prep.count("process-turn"), prep.count("process-blocks")));
        m.push_str(&format!(" Product contacts match by index on {} cuts by default, {} with the available inputs. Face divisions agree on {} and {} cuts respectively.",
            prep.count("contacts"),prep.count("span-contacts"),prep.count("faces"),prep.count("span-faces")));
        m.push_str(&format!(" Drawing restarts match on {} cuts. {}.",prep.count("restarts"),prep.restarts.summary()));
        if prep.span_restarts.original_marks>0 || prep.span_restarts.invalid_cuts>0 {
            m.push_str(&format!(" Including {} measured finishes and {} marks with height readings, {} complete blocks match. Restarts match on {} cuts. {}.",
                prep.measured_finishes,prep.measured_marks,prep.count("span-blocks"),prep.count("span-restarts"),prep.span_restarts.summary()));
        }
    }
    if suite.incomplete_preparations>0 {
        m.push_str(&format!(" Prepared trace comparison incomplete for {} part(s).",suite.incomplete_preparations));
    }
    if strict && let Some(bad) = scores.iter().find(|p| !p.verification.verified() || (redraw && !p.verification.native_stock_matches())) {
        let reason = bad.error.clone().or_else(||bad.verification.frames.error.clone()).or_else(||bad.verification.outputs.iter()
            .find(|o|!matches!(o.status,"match"|"not_applicable"))
            .map(|o|format!("{} {}{}{}",o.output,o.status,
                o.first_different_line.map_or(String::new(), |n|format!(" on line {n}")),
                o.error.as_ref().map_or(String::new(),|e|format!(" ({e})")))))
            .or_else(||bad.verification.indexes.iter().find(|i|!matches!(i.status,"match"|"not_applicable")).map(|i|i.reason()))
            .or_else(||bad.verification.native_stock.iter().find(|o|!matches!(o.status,"match"|"not_applicable"))
                .map(|o|format!("Native stock {} {}. {}",o.output,o.status,o.error.as_deref().unwrap_or("Check the dimensions and drawing tolerances"))))
            .unwrap_or_default();
        return Err(format!("{m} First failure in {}. {reason}. Run tube-bench with just the folder for the full report.",bad.name));
    }
    if settings_check || expected_settings.is_some() {
        for score in &scores {
            let v = &score.verification;
            let explain = |e: String| format!("{m} Check the target of {}. {e}", score.name);
            tubelt8::target::check_digest(&v.settings_sha256, expected_settings.as_deref()).map_err(&explain)?;
            if settings_check {
                tubelt8::target::require_applied(v.calculated.as_ref()).map_err(explain)?;
            }
        }
    }
    if end_check && let Some(bad)=scores.iter().find(|p| !p.verification.end_check.complete()) {
        let reason=bad.verification.end_check.issue.as_deref().unwrap_or("The end record is incomplete.");
        return Err(format!("{m} Check the ends of {}. {reason} Run tube-bpf without end_check to inspect the original ends.",bad.name));
    }
    if setup_check {
        for p in &scores {
            p.verification.require_setups().map_err(|e| format!("{m} Check {}. {e}", p.name))?;
        }
    }
    if move_check {
        for p in &scores {
            p.verification.require_moves().map_err(|e| format!("{m} Check {}. {e}", p.name))?;
        }
    }
    if restart_check && let Some(bad) = scores.iter().find(|p| !p.verification.restarts_complete()) {
        let v = &bad.verification;
        let reason = v.restart_error.as_deref().unwrap_or("A main or trim cut is missing a complete restart trace.");
        return Err(format!("{m} Check the restarts in {}. {reason} Run tube-bpf with paths=true to see each choice.",bad.name));
    }
    if front_check && let Some(bad) = scores.iter().find(|p| p.verification.frames.front_angles != p.verification.frames.points) {
        let f = &bad.verification.frames;
        return Err(format!("{m} {} has {} cutting-front angles for {} records. Supply a complete recording, or omit front_check.",bad.name, f.front_angles, f.points));
    }
    if transfers.contains(&true) {
        let mut checked = [0usize; 3];
        for score in &scores {
            let v = &score.verification;
            let estimate = &v.transfer_estimates;
            let fresh = &v.study_for_check(with_repairs).fresh;
            for (i, (key, comparison)) in
                [("forward", &estimate.forward), ("reverse", &estimate.reverse), ("drawn", &fresh.transfers)]
                    .into_iter()
                    .enumerate()
            {
                if !transfers[i] || (i == 2 && !with_repairs && !v.editable_copy.available) {
                    continue;
                }
                let check = comparison.as_ref().ok_or_else(|| {
                    format!(
                        "Missing {key} transfer comparison for {}. Check the complete travel list or editable drawing.",
                        score.name
                    )
                })?;
                if let Some(first) = &check.first_difference {
                    let action = if first.request_down { "stay down" } else { "lift" };
                    return Err(format!(
                        "{m} For {} the {key} estimate would {action} from cut {} to cut {}. {}. Inspect the saved travel before choosing lift requests.",
                        score.name,
                        first.from,
                        first.to,
                        first.reason()
                    ));
                }
                checked[i] += check.counts.moves;
                if check.counts.limited > 0 || check.counts.moves != check.counts.matched {
                    return Err(format!(
                        "No complete {key} transfer comparison for {}. Check the cut count and review limits.",
                        score.name
                    ));
                }
            }
        }
        for (i, key) in ["forward", "reverse", "drawn"].into_iter().enumerate() {
            if transfers[i] && checked[i] == 0 {
                return Err(format!("No {key} transfer to compare. Include a part with at least two cuts."));
            }
        }
    }
    if travel_check {
        for bad in &scores {
            let v = &bad.verification;
            if let Err(reason) = v.frames.travel.require_recorded_travel(v.contours,v.height_samples) {
                return Err(format!("{m} Check both travel lists for {}. {reason} Run without travel_check for details.",bad.name));
            }
        }
    }
    if stock_check {
        for bad in &scores {
            let v = &bad.verification;
            if v.stock_geometry.status != "match" {
                let reason = v.stock_geometry.error.as_deref().unwrap_or("Missing stock geometry.");
                return Err(format!("{m} Check the uncut stock for {}. {reason} Run without stock_check for details.",bad.name));
            }
            if v.frames.travel.head_flags != 2 * v.contours || v.contours == 0 {
                return Err(format!("{m} Check both incoming and outgoing head flags for each cut of {}.",bad.name));
            }
        }
    }
    if profile && let Some(bad) = scores.iter().find(|p| p.verification.stock_profile.status!="match") {
        let reason = bad.verification.stock_profile.error.as_deref().unwrap_or("Missing stock profile.");
        return Err(format!("{m} Check the stock profile for {}. {reason} Run with just the folder for the full report.",bad.name));
    }
    if nesting && let Some(bad) = scores.iter().find(|p| p.verification.nesting.status!="match") {
        let reason = bad.verification.nesting.error.as_deref().unwrap_or("Missing nesting record.");
        return Err(format!("{m} Check the nesting record for {}. {reason} Run without nesting to see the separate comparisons.",bad.name));
    }
    if package && let Some(bad) = scores.iter().find(|p|p.verification.package.status!="match") {
        let reason=bad.verification.package.error.as_deref().unwrap_or("Missing package comparison.");
        return Err(format!("{m} Check the part package for {}. {reason} Run with just the folder for the full report.",bad.name));
    }
    if rebuild && let Some(bad) = scores.iter().find(|p| p.verification.rebuild.as_ref().is_none_or(|r| r.status != "match")) {
        let reason = bad.verification.rebuild.as_ref().and_then(|r| r.error.as_deref()).unwrap_or("Missing storage check.");
        return Err(format!("{m} Check stored records for {}. {reason} Run with just the folder for the block comparisons.", bad.name));
    }
    if let Some(all)=studies{
        if let Some(bad)=scores.iter().find(|s| (all || s.verification.editable_copy.available) && s.verification.study_for_check(with_repairs).status!="match"){
            let v=&bad.verification;
            let study=v.study_for_check(with_repairs);
            let reason=study.error.as_deref().or(v.editable_copy.reason.as_deref()).unwrap_or("No complete drawing.");
            let cut=study.cut.map_or(String::new(),|n|format!(" cut {n}"));
            return Err(format!("{m} Check the fresh study for {}{cut}. {reason} Use the folder alone for the path report.",bad.name));
        }
        if distinct < minimum.unwrap_or(usize::from(!with_repairs || suite.matching_repair_studies == 0)) {
            return Err(format!("{m} Need at least {} distinct verified inputs with a fresh study. Include complete editable parts.",minimum.unwrap_or(1)));
        }
    }
    if let Some(required) = fresh {
        for score in scores.iter().filter(|s| with_repairs || s.verification.editable_copy.available) {
            if let Err(e) = required.check(&score.verification, with_repairs) {
                return Err(format!("{m} Check the fresh output for {}. {e}", score.name));
            }
        }
    }
    if let Some(required)=cut_check {
        required.check(&suite,with_repairs)?;
        m.push_str(" All requested cut groups pass.");
    }
    if let Some(required)=preparation {
        for score in scores.iter().filter(|s|with_repairs || s.verification.editable_copy.available) {
            if let Err(reason)=required.check(&score.verification.study_for_check(with_repairs).preparation) {
                return Err(format!("{m} Check preparation for {}. {reason} Run with just the folder for the full comparison.",score.name));
            }
        }
    }
    if let Some(expected)=expect {
        if !suite.coverage.set_sha256.as_ref().is_some_and(|v|v.eq_ignore_ascii_case(&expected)) {
            return Err(format!("{m} The selected reference set changed. Check for missing, extra or modified files and the selected machine. Run with just the folder to compare file hashes."));
        }
        m.push_str(" Reference set unchanged.");
    }
    if let Some(n) = min_settings {
        suite.coverage.require_settings(n)?;
    }
    if let Some(required) = require {
        required.check(&scores, redraw)?;
        m.push_str(" All requested cases are covered.");
    }
    let mut data=json!({"parts": rows, "exact": exact, "count": scores.len(), "shared_lines": same, "lines": total, "percent": (share * 100.0).round() / 100.0, "verification": suite});
    if let Some(mode)=mode {
        let batch=tubebench::design::Batch::read(Path::new(&dir), &scores)?;
        batch.require(&mode)?;
        if let Some(digest)=designs_hash
            && !batch.set_sha256.as_ref().is_some_and(|v|v.eq_ignore_ascii_case(&digest)) {
            return Err("The design set changed or is incomplete. Check missing, added or modified designs with designs=report.".into());
        }
        m.push(' ');
        m.push_str(&batch.summary());
        data["designs"]=serde_json::to_value(batch).map_err(|e|e.to_string())?;
    }
    Ok(Outcome::read(m, data))
}

fn repeat_op(job: &mut JobFile, ctx: &Ctx, a: &Args) -> Result<Outcome, String> {
    let mode = a.str("mode").unwrap_or_else(|| "list".into());
    let machine = ctx.cfg.machine();
    let process = repeats::Process::new(&job.spec, &machine);
    if mode == "local" {
        let i = one_part(job, a)?;
        job.repeats.get_mut(&job.parts[i].name).ok_or("No Library setup to review.")?.keep();
        return Ok(Outcome::msg("Changes kept on this job only."));
    }
    let lib = library(ctx)?;
    if mode == "publish" || mode == "draft" {
        super::workorderops::review_refusal(job, "saving a part to the Library").map_or(Ok(()), Err)?;
        let i = one_part(job, a)?;
        let p = &job.parts[i];
        refuse_if!(job.parts.iter().filter(|q| q.name == p.name).count() > 1, "Give duplicate parts distinct references before publishing.");
        if let (Some(id),Some(setup))=(a.int("id")?,a.int("setup")?) {
            let rows=repeats::catalogue(&lib)?;
            let row=rows.iter().find(|r|r.key()==(id as u64,setup as u64)).ok_or("Compare the current setup first.")?;
            repeats::adopt(&mut job.repeats,row,p,&process,&job.name)?;
        }
        let (id, setup) = repeats::save(&lib, &mut job.repeats, p, &job.spec, &machine, &job.name, mode == "publish")?;
        return Ok(Outcome::msg(format!("{} · setup {setup} saved ({mode}).", p.name)).with_data(json!({"id":id,"setup":setup})));
    }
    let rows = repeats::catalogue(&lib)?;
    if mode == "list" {
        let q = a.str("find").unwrap_or_default();
        let all = a.bool("history")?.unwrap_or(false);
        let entries=rows.iter().filter(|r|(all||r.latest) && r.setup.matches(&q)).map(|r|{
            let s=&r.setup;
            json!({"id":r.record.id,"setup":s.number,"name":s.part.name,"source":s.source,"state":s.state,"current":r.latest,"process":s.process,"saved":s.saved,"compatible":s.process==process,"favorite":ctx.cfg.favorite_parts.contains(&s.part.name)})
        }).collect::<Vec<_>>();
        let previous = if a.bool("previous")?.unwrap_or(false) { repeats::previous(&lib, &rows)? } else { vec![] };
        return Ok(Outcome::read(
            format!("{} Library setups.", entries.len()),
            json!({"setups":entries,"job_setups":job.repeats,"previous":previous}),
        ));
    }
    if mode == "add" {
        let mut items = BTreeMap::new();
        for item in a.need_str("items")?.split(',') {
            let v = item.trim().split(':').map(str::parse::<u64>).collect::<Result<Vec<_>, _>>().map_err(|_| "Use id:setup:quantity from list.")?;
            let &[id, no, qty] = v.as_slice() else { return Err("Use id:setup:quantity from list.".into()) };
            refuse_if!(!(1..=99999).contains(&qty) || items.insert((id, no), qty as u32).is_some(), "List each setup once with 1–99999 pieces.");
        }
        let n = repeats::pick(&rows, &items, &process, &mut job.parts, &mut job.repeats)?;
        job.stale = true;
        return Ok(Outcome::msg(format!("Added {n} parts. Review their setups before nesting.")));
    }
    let i = one_part(job, a)?;
    let p = &mut job.parts[i];
    let key = match (a.int("id")?, a.int("setup")?) {
        (Some(id), Some(no)) if id > 0 && no >= 0 => (id as u64, no as u64),
        (None, None) => job.repeats.get(&p.name).and_then(|l| l.compare.or(l.base)).ok_or("Choose id and setup from list.")?,
        _ => return Err("Give both id and setup from list.".into()),
    };
    let row = rows.iter().find(|r| r.key() == key).ok_or("Setup not found. Refresh with mode=list history=true.")?;
    match mode.as_str() {
        "compare" => {
            let diff = repeats::compare(&row.setup.part, p);
            Ok(Outcome::read(
                format!("{} added, {} removed, {} unchanged.", diff.added.len(), diff.removed.len(), diff.unchanged.len()),
                json!({"added":diff.added.iter().map(|i|i+1).collect::<Vec<_>>(),"removed":diff.removed.iter().map(|i|i+1).collect::<Vec<_>>(),"unchanged":diff.unchanged.iter().map(|(a,b)|[a+1,b+1]).collect::<Vec<_>>(),"text_changed":diff.text_changed,"technology_changed":diff.technology_changed}),
            ))
        }
        "transfer" => {
            repeats::apply(row, p, &process, &mut job.repeats)?;
            job.stale = true;
            Ok(Outcome::msg("Transferred matching technology. Check the result, then use publish or local."))
        }
        _ => Err("Use list, add, compare, transfer, draft, publish or local.".into()),
    }
}

/// Run an operation on a job. The caller saves the job when `changed`.
pub fn run(job: &mut JobFile, ctx: &Ctx, op: &Op, args: &Value) -> Result<Outcome, String> {
    let a = Args(args);
    match op.name {
        "part-library" => repeat_op(job,ctx,&a),
        "info" => {
            let d = match a.int("sheet")? {
                Some(_) => Some(sheet_idx(job, &a)?),
                None => None,
            };
            let v = info(job, ctx, d);
            let work = &v["work"];
            let mut m = format!("{} · {}.", job.name, work["kind"].as_str().unwrap_or_default());
            if !job.parts.is_empty() || !job.sheets.is_empty() {
                m.push_str(&format!(" Sheet: {} part type(s), {} of {} nested on {} sheet(s).", job.parts.len(), v["totals"]["nested"], work["sheet_pieces"], work["sheets"]));
            }
            if !job.tube_parts.is_empty() {
                m.push_str(&format!(" Tube: {} part type(s), {} pieces. See tube-info for checks.", job.tube_parts.len(), work["tube_pieces"]));
            }
            Ok(Outcome::read(m, v))
        }
        "rename" => {
            set(&mut job.name, a.str("name"));
            set(&mut job.week, a.str("week"));
            Ok(Outcome::msg(format!("Job is now '{}' in '{}'.", job.name, job.week)))
        }
        "add-shape" => {
            let shape = pick(&a.need_str("shape")?, "shape", &[("rectangle", Shape::Rectangle), ("plate-hole", Shape::PlateHole), ("strip", Shape::Strip), ("l-bracket", Shape::LBracket), ("disc", Shape::Disc), ("flange", Shape::Flange), ("gusset", Shape::Triangle), ("triangle", Shape::Triangle), ("slotted-plate", Shape::SlottedPlate)])?;
            let mut p = shape_part(shape, job.parts.len() + 1, next_color(&job.parts));
            let (w, h) = (a.num("w")?, a.num("h")?);
            // A disc is as wide as it is high: one size sets both.
            let (w, h) = if shape == Shape::Disc { (w.or(h), h.or(w)) } else { (w, h) };
            if let Some(v) = w {
                p.w = v.max(1.0);
            }
            if let Some(v) = h {
                p.h = v.max(1.0);
            }
            set(&mut p.qty, a.qty("qty")?);
            set(&mut p.name, a.str("name"));
            set(&mut p.rotate, a.bool("rotate")?);
            set(&mut p.group, a.str("group"));
            let m = format!("Added part {}: {} {} × {} mm, {} off.", job.parts.len() + 1, p.name, p.bbox().0, p.bbox().1, p.qty);
            job.parts.push(p);
            job.stale = true;
            Ok(Outcome::msg(m))
        }
        "import-drawing" => {
            let paths: Vec<PathBuf> = a.need_str("path")?.split(';').filter(|s| !s.trim().is_empty()).map(|s| PathBuf::from(s.trim())).collect();
            let mut drawings = vec![];
            for p in &paths {
                let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Drawing".into());
                let parts = read_drawing(ctx, p, &a)?;
                drawings.extend(crate::formats::incoming(&stem, parts));
            }
            let mut roles = crate::formats::default_roles(drawings.iter().map(|d| &d.part));
            // IM13: a part read again keeps what each of its layers came in
            // as (F39), but for the layers named here. A left-out layer never
            // comes back as cut by itself.
            if let Some(sel) = a.get("replace") {
                if let &[i] = &parts_sel(&job.parts, Some(sel), false)?[..] {
                    let name = &job.parts[i].name;
                    if let Some(paper) = job.erp.as_ref().and_then(|l| l.papers.iter().find(|x| &x.part == name && x.kind == crate::integrations::PaperKind::Drawing)) {
                        for (l, words) in &paper.layers {
                            if let (Some(k), Some(r)) = (roles.keys().find(|x| x.eq_ignore_ascii_case(l)).cloned(), super::workorder::role_of_words(words)) {
                                roles.insert(k, r);
                            }
                        }
                    }
                }
            }
            if let Some(spec) = a.str("layers") {
                set_layer_roles(&mut roles, &spec)?;
            }
            let wanted = a.str("contours").filter(|c| !c.trim().is_empty());
            if wanted.is_some() && drawings.len() != 1 {
                return Err(format!(
                    "contours: contour numbers belong to one part, and this import makes {} parts. Import one drawing of one part with contours=, and the others without; or set their contours afterwards with contour-tech.",
                    drawings.len()
                ));
            }
            // SM10: smoothing as Settings → General → Smoothing on import has it, unless asked here.
            let mut cfg = ctx.cfg.clone();
            set(&mut cfg.smooth.on_import, a.bool("smooth")?);
            if let Some(t) = a.num("smooth_tolerance")? {
                cfg.smooth.on_import = a.bool("smooth")?.unwrap_or(true);
                cfg.smooth.import.tol = t;
            }
            if cfg.smooth.on_import {
                cfg.smooth.import.check()?;
            }
            // IM13: the drawing read again in a part's place.
            let replace = match a.get("replace") {
                Some(sel) => {
                    let v = parts_sel(&job.parts, Some(sel), false)?;
                    let &[i] = &v[..] else { return Err("replace: name one part".into()) };
                    refuse_if!(drawings.len() != 1, format!("replace: one drawing of one part takes a part's place, and this import makes {} parts. Nothing was changed.", drawings.len()));
                    let on = nest::placed_on(&job.sheets, &job.formats, i);
                    refuse_if!(on > 0, format!("replace: '{}' is on the sheets {on} time(s). Take it off first (clear-sheets, or remove it from its sheets), then read its drawing again and nest. Nothing was changed.", job.parts[i].name));
                    Some(i)
                }
                None => None,
            };
            let mut notes = vec![];
            let mut added = vec![];
            for inc in &drawings {
                // IM12: the contours chosen, numbered on the part these roles make.
                let choices = match &wanted {
                    Some(c) => {
                        let (bare, _) = part_from_read(&cfg, &job.spec, &inc.file, &inc.name, &inc.part.drawing, &inc.part.meta, &roles, 0)?;
                        let choices = contour_choices_from(c, contours::list(&bare).len())?;
                        if let Some(e) = choices.iter().find_map(|c| marking_refusal(ctx, &job.spec, c.paint)) {
                            return Err(format!("contours: {e}"));
                        }
                        choices
                    }
                    None => vec![],
                };
                let (mut p, n) = imports::chosen_part(&cfg, &job.spec, inc, &roles, &choices, next_color(&job.parts))?;
                notes.extend(n);
                set(&mut p.qty, a.qty("qty")?);
                if let (Some(n), 1) = (a.str("name"), drawings.len()) {
                    p.name = n;
                }
                set(&mut p.group, a.str("group"));
                if let Some(i) = replace {
                    let old = &job.parts[i];
                    // The same part: a drawing of another size is another
                    // part, or one read in another unit.
                    refuse_if!((p.w - old.w).abs() > 0.5 || (p.h - old.h).abs() > 0.5, format!("replace: the drawing reads as {} × {} mm and '{}' is {} × {} mm — another drawing, or another unit. Nothing was changed.", r1(p.w), r1(p.h), old.name, r1(old.w), r1(old.h)));
                    if a.str("name").is_none() {
                        p.name = old.name.clone();
                    }
                    if a.qty("qty")?.is_none() {
                        p.qty = old.qty;
                    }
                    if a.str("group").is_none() {
                        p.group = old.group.clone();
                    }
                    p.color = old.color;
                    p.rotate = old.rotate;
                    p.rots = old.rots;
                    p.erp = old.erp.clone();
                    if old.tech.is_some() {
                        notes.push(format!("{}: its technology (leads, joints) was the old drawing's and is gone — set it again", p.name));
                    }
                    added.push(json!({"part": i + 1, "name": p.name, "w": r1(p.w), "h": r1(p.h), "qty": p.qty, "holes": p.custom.as_ref().map_or(0, |c| c.holes.len()), "replaced": true, "orders": p.erp.len()}));
                    // The job's record of what each layer came in as follows (F39).
                    if let Some(paper) = job.erp.as_mut().and_then(|l| l.papers.iter_mut().find(|x| x.part == p.name && x.kind == crate::integrations::PaperKind::Drawing)) {
                        paper.layers = super::workorder::layer_words(&roles);
                    }
                    job.parts[i] = p;
                    continue;
                }
                // A second part of a name already in the job is said: papers
                // and questions go by the part's name.
                if job.parts.iter().any(|q| q.name == p.name) {
                    notes.push(format!("{}: a part of this name is in the job already, so there are now two (replace=<part> reads a drawing again in a part's place)", p.name));
                }
                added.push(json!({"part": job.parts.len() + 1, "name": p.name, "w": r1(p.w), "h": r1(p.h), "qty": p.qty, "holes": p.custom.as_ref().map_or(0, |c| c.holes.len())}));
                job.parts.push(p);
            }
            job.stale = true;
            if replace.is_none() && !added.is_empty() && let Ok(lib) = library(ctx) {
                let machine=ctx.cfg.machine();
                let batch=repeats::Batch {lib:&lib,spec:&job.spec,machine:&machine,job:&job.name,write:job.review.is_none()};
                let first=job.parts.len()-added.len();
                notes.push(batch.import(&mut job.parts,first,&mut job.repeats,&Default::default()).unwrap_or_else(|e|format!("Library check failed · {e}")));
            }
            let what = if replace.is_some() { "Read the drawing again in the part's place: its contours are the drawing's now, its quantity and orders are kept.".to_string() } else { format!("Imported {} drawing(s).", added.len()) };
            Ok(Outcome::msg(format!("{what}{}", if notes.is_empty() { String::new() } else { format!(" {}", notes.join(" · ")) })).with_data(json!({ "added": added, "notes": notes, "layers": roles.iter().map(|(k, v)| (k.clone(), v.label())).collect::<BTreeMap<_, _>>() })))
        }
        "edit-part" => {
            let i = one_part(job, &a)?;
            let mut d = job.parts[i].clone();
            set(&mut d.name, a.str("name"));
            set(&mut d.qty, a.qty("qty")?);
            set(&mut d.rotate, a.bool("rotate")?);
            // GR2: a mirror change keeps the grain lock (Fixed stays 0° only).
            let lock = super::grain::lock_of(&d);
            if let Some(v) = a.bool("mirror")? {
                d.rots.mirrored = [v; 4];
                if lock != super::grain::Lock::Free {
                    super::grain::set_lock(&mut d, lock);
                }
            }
            if let Some(v) = a.str("grain") {
                let lock = super::grain::Lock::from_key(&v).ok_or_else(|| format!("grain={v}? Say free, grain or fixed."))?;
                super::grain::set_lock(&mut d, lock);
            }
            set(&mut d.group, a.str("group"));
            let (nw, nh) = (a.num("w")?, a.num("h")?);
            let resized = nw.is_some_and(|w| (w - d.w).abs() > 1e-9) || nh.is_some_and(|h| (h - d.h).abs() > 1e-9);
            refuse_if!(resized && d.shape == Shape::Custom, "An imported drawing keeps its size — import it again to change it.");
            // Only the sizes given change (at least 0.5 mm, as in the window);
            // a disc's diameter is both.
            let (nw, nh) = if d.shape == Shape::Disc { (nw.or(nh), nh.or(nw)) } else { (nw, nh) };
            if let Some(w) = nw {
                d.w = w.max(0.5);
            }
            if let Some(h) = nh {
                d.h = h.max(0.5);
            }
            if resized && d.tech.is_some() {
                // The original asks: edit a copy (keeps this part's technology) or
                // edit the part and remove its technology (PT2).
                match a.str("tech").as_deref() {
                    Some("copy") => {
                        let base = job.parts[i].name.clone();
                        d.tech = None;
                        d.name = copy_name(&job.parts, &base);
                        d.color = next_color(&job.parts);
                        let n = d.name.clone();
                        insert_part(&mut job.parts, &mut job.sheets, i + 1, d);
                        job.stale = true;
                        return Ok(Outcome::msg(format!("Kept '{base}' with its technology; the change went to '{n}' (part {}).", i + 2)));
                    }
                    Some("drop") => d.tech = None,
                    _ => return Err(format!("'{}' has its own technology; changing its size can't keep it. Say tech=copy (change a copy) or tech=drop (remove its technology).", job.parts[i].name)),
                }
            }
            let geometry_changed = resized || d.rotate != job.parts[i].rotate || d.rots != job.parts[i].rots;
            job.parts[i] = d;
            if resized {
                // NST-2: its nested copies take the new size where they stand.
                refit_placed(&job.parts, &mut job.sheets, i);
            }
            job.stale |= geometry_changed || a.int("qty")?.is_some() || a.str("group").is_some();
            Ok(Outcome::msg(format!("Part {} '{}' changed.", i + 1, job.parts[i].name)))
        }
        "turn-part" => {
            let i = one_part(job, &a)?;
            let by = a.int("by")?.ok_or("Say by=90 (left), by=180 or by=-90 (right).")?;
            let done = super::grain::turn_part(&mut job.parts, &mut job.sheets, i, by as i32)?;
            job.stale |= done.nested;
            Ok(Outcome::msg(done.message))
        }
        "smooth" => {
            let i = one_part(job, &a)?;
            let d = ctx.cfg.smooth.command;
            let o = super::smooth::Smooth {
                tol: a.num("tolerance")?.unwrap_or(d.tol),
                max_r: a.num("max_radius")?.unwrap_or(d.max_r),
                min_lines: a.int("min_lines")?.map_or(d.min_lines, |n| n.clamp(0, super::smooth::MAX_MIN_LINES as i64) as usize),
            };
            let picks = a.str("contours").filter(|c| !c.trim().is_empty()).map(|c| contours::parse_numbers(&c, contours::list(&job.parts[i]).len())).transpose()?;
            // The same engine function as the part screen's Smooth (SM21).
            let done = super::smooth::smooth_part(&mut job.parts, &mut job.sheets, i, picks.as_deref(), &o)?;
            job.stale |= done.nested;
            let changed = !done.done.contours.is_empty();
            Ok(Outcome { changed, ..Outcome::msg(done.message).with_data(json!({"contours": done.done.contours.iter().map(|k| k + 1).collect::<Vec<_>>(), "arcs": done.done.count.arcs, "lines": done.done.count.lines})) })
        }
        "resize" => {
            use super::resize::Size;
            let i = one_part(job, &a)?;
            let picks = contours::parse_numbers(&a.need_str("contours")?, contours::list(&job.parts[i]).len())?;
            let size = match (a.num("diameter")?, a.num("change")?, a.num("offset")?) {
                (Some(d), None, None) => Size::Diameter(d),
                (None, Some(c), None) => Size::Change(c),
                (None, None, Some(o)) => Size::Offset(o),
                _ => return Err("Give one of diameter=, change= (added to the size across) or offset= (on every side), in mm.".into()),
            };
            let done = super::resize::resize(&mut job.parts, &mut job.sheets, &mut job.manual_cuts, i, &picks, size, a.bool("same")?.unwrap_or(false), crate::units::LenUnit::Mm)?;
            job.stale |= done.nested;
            let changed = !done.contours.is_empty();
            Ok(Outcome { changed, ..Outcome::msg(done.message).with_data(json!({"contours": done.contours.iter().map(|k| k + 1).collect::<Vec<_>>()})) })
        }
        "break-elements" => {
            use super::breakelems as be;
            let i = one_part(job, &a)?;
            let tol = a.num("tol")?.unwrap_or(be::PICK_TOL);
            let need = |k: &str, what: &str| a.point(k).and_then(|p| p.ok_or_else(|| format!("Give {k}=\"x,y\" (part mm): {what}.")));
            let edit = match a.need_str("mode")?.as_str() {
                "break" => be::Edit::Break(need("at", "the point to break the element at")?),
                "cut" => {
                    let pieces = a.points("cut")?.filter(|v| !v.is_empty()).ok_or("Give cut=\"x,y\" (or several, \"x,y;x,y\"): a point on each piece to take away.")?;
                    be::Edit::Cut { base: need("base", "a point on the base element the pieces are cut back to")?, pieces }
                }
                "join" => be::Edit::Join(need("first", "on the piece of the first element to take away")?, need("second", "on the piece of the second element to take away")?),
                "bridge" => {
                    let width = a.num("width")?.ok_or("Give width= the bridge's width in mm.")?;
                    be::Edit::Bridge { first: need("first", "where the bridge starts, on the first element")?, second: need("second", "on the element the bridge runs to")?, width }
                }
                m => return Err(format!("break-elements mode '{m}': give break, cut, join or bridge.")),
            };
            let done = be::apply(&mut job.parts, &mut job.sheets, &mut job.manual_cuts, i, &edit, tol, false)?;
            job.stale |= done.nested;
            Ok(Outcome::msg(done.message))
        }
        "remove-part" => {
            // PL3: one part or several, all in one change.
            let t = parts_sel(&job.parts, a.get("part"), false)?;
            let names: Vec<String> = t.iter().map(|&i| format!("'{}'", job.parts[i].name)).collect();
            let what = match t[..] {
                [_] => format!("{} and its placed copies", names[0]),
                _ => format!("{} parts ({}) and their placed copies", t.len(), names.join(", ")),
            };
            let had = job.sheets_with_parts();
            remove_parts(&mut job.parts, &mut job.sheets, &mut job.repeats, &mut job.library_parts, &t);
            job.manual_cuts.iter_mut().for_each(Vec::clear);
            let gone = job.drop_emptied(&had);
            job.stale = true;
            Ok(Outcome::msg(format!("Removed {what}.{gone}")))
        }
        "part-info" => {
            let i = one_part(job, &a)?;
            Ok(Outcome::read(format!("Part {} '{}'.", i + 1, job.parts[i].name), part_info(job, ctx, i)))
        }
        "part-measure" => {
            let i = one_part(job, &a)?;
            let snap = match a.str("snap") {
                Some(s) => measure::Snap::from_key(&s).ok_or_else(|| format!("snap: '{s}' isn't one of picked, end, mid, center, quadrant, near, mixed"))?,
                None => measure::Snap::Picked,
            };
            let reach = a.num("reach")?.unwrap_or(1.0);
            refuse_if!(!(reach >= 0.0), "reach: give a distance of 0 mm or more");
            let pts = a.points("points")?.unwrap_or_default();
            refuse_if!(pts.len() > 3, format!("points: give up to three points, not {} (two for a distance, three for an angle)", pts.len()));
            let (data, msg) = part_measure(&job.parts[i], &pts, snap, reach);
            Ok(Outcome::read(format!("Part {} '{}': {msg}", i + 1, job.parts[i].name), data))
        }
        "bevel" => bevel_op(job, &a),
        "contour-tech" => {
            let i = one_part(job, &a)?;
            let state = a.str("state").map(|s| contour_state_from(&s)).transpose()?;
            let quality = a.str("quality").as_deref().map(contour_quality_from).transpose()?;
            let picks = contours::parse_numbers(&a.need_str("contours")?, contours::list(&job.parts[i]).len())?;
            let same = a.bool("same")?.unwrap_or(false);
            // The same engine function as the window's cut technology panel (CS6).
            let paint = contours::Paint { state, quality };
            marking_refusal(ctx, &job.spec, paint).map_or(Ok(()), Err)?;
            let done = contours::paint(&mut job.parts, &job.sheets, &mut job.manual_cuts, i, &picks, paint, same)?;
            job.stale |= done.nest_changed;
            let mut data = json!({"contours": done.contours.iter().map(|k| k + 1).collect::<Vec<_>>()});
            if let Some(st) = state {
                data["state"] = json!(st.key());
            }
            if let Some(q) = quality {
                data["quality"] = q.map_or(json!("auto"), |q| json!(q.number()));
                data["skipped"] = json!(done.skipped.iter().map(|(k, _)| k + 1).collect::<Vec<_>>());
            }
            Ok(Outcome::msg(done.message).with_data(data))
        }
        "part-cut-order" => {
            let i = one_part(job, &a)?;
            let part = &mut job.parts[i];
            cutorder::check(part)?;
            let cmd = match a.need_str("mode")?.as_str() {
                "add" => cutorder::Command::Contours(contours::parse_in_order(&a.need_str("contours")?, contours::list(part).len())?),
                "all-marks" => cutorder::Command::AllMarks,
                "all-cut" => cutorder::Command::AllCut,
                "undo" => cutorder::Command::Undo,
                "clear" => cutorder::Command::Clear,
                "all-quality" => {
                    let q = a.need_str("quality")?;
                    cutorder::Command::Quality(numbered_quality(&q).ok_or_else(|| format!("quality '{}': give one of the machine's cut qualities, 1 to 12 (part-info shows each contour's).", q.trim()))?)
                }
                m => return Err(format!("part-cut-order mode '{m}': give add, all-marks, all-cut, all-quality, undo or clear.")),
            };
            // One engine function for agents and the part screen's Contours menu (CO3).
            let done = cutorder::apply(part, &crate::ct1::for_spec(&job.spec), &cmd)?;
            let one = |v: &[usize]| v.iter().map(|k| k + 1).collect::<Vec<_>>();
            Ok(Outcome {
                message: format!("Part {} '{}': {}", i + 1, part.name, done.message),
                data: json!({"added": one(&done.added), "skipped": one(&done.skipped)}),
                changed: done.changed,
                files: vec![],
            })
        }
        "check-part" => {
            // AG17: the part against the customer's drawing, read as drawn.
            let i = one_part(job, &a)?;
            let path = PathBuf::from(a.need_str("drawing")?);
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            refuse_if!(ext != "dxf", format!("check-part reads a DXF drawing; {} isn't one. A model (STEP) isn't read yet (FEATURES AGT-40): save the flat pattern as DXF.", path.display()));
            let roles = super::partcheck::Roles::parse(&a.str("roles").unwrap_or_default())?;
            let tol = a.num("tol")?.unwrap_or(0.3);
            refuse_if!(!(0.01..=2.0).contains(&tol), format!("tol={tol} mm is outside 0.01 to 2 mm."));
            let unit = if a.str("units").as_deref() == Some("inch") { 25.4 } else { 1.0 };
            let text = std::fs::read(&path).map(|b| String::from_utf8_lossy(&b).to_string()).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
            let d = crate::dxf::read_in(&text, unit).map_err(|e| format!("{}: {e}", path.display()))?;
            let ck = super::partcheck::check(&d, &job.parts[i], &roles, tol);
            let file = path.file_name().map_or(String::new(), |f| f.to_string_lossy().to_string());
            Ok(Outcome::read(ck.message(&job.parts[i].name, &file), ck.json()))
        }
        "export-part-dxf" => {
            let i = one_part(job, &a)?;
            let p = &job.parts[i];
            let g = p.geometry();
            let marks = p.custom.as_ref().map_or(vec![], |c| c.marks.clone());
            let out = PathBuf::from(a.need_str("out")?);
            refuse_protected(ctx, &out)?;
            if let Some(d) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            std::fs::write(&out, dxf::write(&g.outline, &g.holes, &marks)).map_err(|e| format!("Couldn't save the DXF: {e}"))?;
            Ok(Outcome::read(format!("Saved '{}' as DXF.", p.name), Value::Null).with_files(vec![out]))
        }
        "library" => {
            use crate::library::{Entry, Refused, SaveTo};
            let lib = library(ctx)?;
            match a.need_str("mode")?.as_str() {
                "list" => {
                    let find = a.str("find").unwrap_or_default().to_lowercase();
                    // A job's folder is its place in the Library's job folders
                    // (JX10), a part's in its part folders (JX20).
                    let (jobs, parts) = (crate::folders::load(&lib, crate::library::Kind::Job)?, crate::folders::load(&lib, crate::library::Kind::Product)?);
                    let folder = |e: &crate::library::Entry| {
                        let tree = if e.kind == crate::library::Kind::Job { &jobs } else { &parts };
                        tree.path(tree.folder_of(e.id))
                    };
                    let mut list: Vec<Value> = lib
                        .entries()
                        .into_iter()
                        .filter(|e| find.is_empty() || e.name.to_lowercase().contains(&find) || folder(e).to_lowercase().contains(&find))
                        // Who last saved it and when, in this PC's local time (LB6);
                        // no one for a record saved before saves recorded it.
                        .map(|e| {
                            let mut v = json!({"id": e.id, "kind": format!("{:?}", e.kind).to_lowercase(), "name": e.name, "folder": folder(&e), "material": super::material::name_or(e.material, "?"), "thickness": e.thickness, "w": r1(e.w), "h": r1(e.h), "preprogrammed": e.tech, "saved_by": e.saved_by.as_ref().map(|w| w.label()), "saved_at": (e.updated > 0).then(|| ctx.clock.stamp(e.updated))});
                            // A job's gas (GS16): its own, else the machine's
                            // as saved. A library part carries none.
                            if e.kind == crate::library::Kind::Job {
                                v["stage"] = json!(super::folderops::Stage::of(&jobs, e.id).label().to_lowercase());
                                put_gas(&mut v, &crate::gas::JobGas::of(e.gas, ctx.blm.gas_id, &ctx.blm.gas_name));
                            }
                            v
                        })
                        .collect();
                    // Jobs that share their name with another job (JX17:
                    // Libraries saved before names were unique): the others'
                    // numbers, so one can be renamed.
                    let all = lib.entries();
                    let twins = crate::library::shared_job_names(&all);
                    // Jobs someone has in use (CU10): who, and since when.
                    let in_use = crate::engine::inuse::look(&lib).unwrap_or_default();
                    for v in list.iter_mut().filter(|v| v["kind"] == "job") {
                        if let Some(others) = v["id"].as_u64().and_then(|id| twins.get(&id)) {
                            v["same_name_as"] = json!(others.iter().map(|e| e.id).collect::<Vec<_>>());
                        }
                        if let Some(u) = v["id"].as_u64().and_then(|id| in_use.get(&id)) {
                            v["in_use"] = json!(u.by_since(&ctx.clock));
                            v["in_use_since"] = json!(u.hold.as_ref().map(|h| ctx.clock.stamp(h.since)));
                        }
                    }
                    Ok(Outcome::read(format!("{} library record(s).", list.len()), json!(list)))
                }
                "open" => {
                    // The file's own stock booking would be left taken with no
                    // job: refused while it holds any.
                    let (sheets, remnants) = (job.held.values().sum::<i32>(), job.formats.iter().map(|f| f.made.len()).sum::<usize>());
                    refuse_if!(job.booked && (sheets > 0 || remnants > 0), format!("This job file holds stock it booked ({sheets} sheet(s), {remnants} remnant(s)); opening a library job into it would leave them taken with no job. Open it into a new job file (new, then library mode=open), or give them back first (stock-book mode=release)."));
                    let id = match (a.int("id")?, a.str("name")) {
                        (Some(id), _) => id as u64,
                        (None, Some(n)) => {
                            let jobs: Vec<Entry> = lib.entries().into_iter().filter(|e| e.kind == crate::library::Kind::Job).collect();
                            match jobs.iter().find(|e| e.name == n).or_else(|| jobs.iter().find(|e| e.name.eq_ignore_ascii_case(&n))) {
                                Some(e) => e.id,
                                None => return Err(format!("no library job is called '{n}' — see library mode=list")),
                            }
                        }
                        _ => return Err("library open needs the job's 'id' or 'name' (library mode=list)".into()),
                    };
                    // The job as saved now, linked to its record and revision
                    // (LB10). Its stock booking stays the record's: this file
                    // leaves the stock alone (stock-book refuses it).
                    let (mut j, newer) = lib.load_job_read(id)?;
                    // UP9: opened into this job file it would be saved by this
                    // older version, dropping what only the newer one knows.
                    if let Some(n) = newer {
                        return Err(format!("{} It wasn't opened into this job file: saved here, it would lose what only the newer version knows about it.", n.refusal(&format!("Library job {}", crate::library::auto_ref(crate::library::Kind::Job, id)))));
                    }
                    j.booked = false;
                    let saved = j.saved.as_ref().map(|s| format!(", saved by {} at {}", s.by.label(), ctx.clock.stamp(s.at))).unwrap_or_default();
                    // Reading a job in use is allowed; saving over it isn't (CU12).
                    let busy = match crate::engine::inuse::in_use(&lib, id) {
                        Ok(Some(u)) => format!(" {} Saving over it is refused until it's free (library mode=list says in_use); save-job copy=true saves this job file as a new job.", u.said(&ctx.clock)),
                        _ => String::new(),
                    };
                    let m = format!("Opened library job '{}' ({}){saved}. library mode=save-job saves over it.{busy}", j.name, crate::library::auto_ref(crate::library::Kind::Job, id));
                    *job = j;
                    Ok(Outcome::msg(m))
                }
                "add" => {
                    let id = match (a.int("id")?, a.str("name")) {
                        (Some(id), _) => id as u64,
                        (None, Some(n)) => lib.find_product(&n).ok_or_else(|| format!("no library product is called '{n}'"))?,
                        _ => return Err("library add needs 'id' or 'name'".into()),
                    };
                    // BK12: the generation first: a restore landing between
                    // the two reads makes saving it back ask.
                    let generation = lib.restore_generation();
                    let pf = lib.load_product(id)?;
                    // UP9: a part a newer version saved is used as it is;
                    // saving it back is refused (UP7).
                    let newer = lib.product_newer(id).map_or_else(String::new, |n| format!(" It is read-only on this PC: {} save-part can't save it back.", n.message()));
                    // Saved back, it goes over that part as read here (LB7). A
                    // part of that name already in the job keeps what it read.
                    if !job.parts.iter().any(|q| q.name == pf.part.name) {
                        job.library_parts.insert(pf.part.name.clone(), crate::library::Record { id, revision: pf.revision, restore: generation });
                    }
                    let process=repeats::Process::new(&job.spec,&ctx.cfg.machine());
                    let rec=crate::library::Record{id,revision:pf.revision,restore:generation};
                    let mut p=repeats::quick(&pf,rec,&process,&mut job.repeats);
                    p.color = next_color(&job.parts);
                    set(&mut p.qty, a.qty("qty")?);
                    let mut note = String::new();
                    if pf.material != job.spec.material || (pf.thickness - job.spec.thickness).abs() > 1e-6 {
                        note = format!(" (stored for {} {} mm; the job is {} {} mm)", super::material::name_or(pf.material, "?"), pf.thickness, super::material::name_or(job.spec.material, "?"), job.spec.thickness);
                    }
                    let m = format!("Added {} from the library as part {}{note}.{newer}", p.name, job.parts.len() + 1);
                    job.parts.push(p);
                    job.stale = true;
                    Ok(Outcome::msg(m))
                }
                "save-part" => {
                    let t = parts_sel(&job.parts, a.get("parts"), true)?;
                    // A new part goes into the part folder `folder` names, else
                    // the one named like the job's folder (its place in the
                    // Library now, else its week), made if missing; saving
                    // over a part never moves it (JX19).
                    let into = match a.str("folder") {
                        Some(f) => crate::folders::PartsFolder::Path(f),
                        None => crate::folders::PartsFolder::LikeJob { record: job.library.map(|r| r.id), folder: None, week: job.week.clone() },
                    };
                    let folder = a.str("folder").unwrap_or_else(|| job.week.clone());
                    // Two parts of one reference would save over each other.
                    if let Some(two) = super::same_reference(t.iter().map(|&i| (i + 1, job.parts[i].name.as_str()))) {
                        return Err(format!("{two} Give one a new reference (edit-part name=…) or take it out (remove-part), then save-part again."));
                    }
                    // Over each library part as this job read it, or a new
                    // one (LB7); every part is checked before any is saved.
                    let to: Vec<SaveTo> = t
                        .iter()
                        .map(|&i| {
                            let name = &job.parts[i].name;
                            lib.find_product(name).map_or(SaveTo::New, |id| job.repeats.get(name).and_then(|l|l.record).or_else(||job.library_parts.get(name).copied()).filter(|r| r.id == id).map_or(SaveTo::Unread(id), SaveTo::Read))
                        })
                        .collect();
                    // To work on theirs, this job's parts of that reference go
                    // first: one still in the job keeps what it read (LB7).
                    let parts = &job.parts;
                    let refused = |c: crate::library::Changed, read: bool, i: usize| {
                        let name = &parts[i].name;
                        let out: Vec<String> = (0..parts.len()).rev().filter(|&k| parts[k].name == *name).map(|k| format!("remove-part part={}", k + 1)).collect();
                        format!(
                            "Library part '{}' ({}) was saved by {}{}. Nothing was saved. To work on theirs, take this job's '{name}' out ({}) and add theirs (library mode=add id={}); to keep yours, give the part a new reference (edit-part name=…) and save-part again.",
                            c.name,
                            crate::library::auto_ref(crate::library::Kind::Product, c.id),
                            c.saved_by_stamp(&ctx.clock),
                            if read { " since this job added it" } else { ", and this job's part of that name didn't come from it" },
                            out.join(", then "),
                            c.id
                        )
                    };
                    // UP7: every part, and the list, checked under one hold of
                    // the write lock before the first is saved: none is saved
                    // when one is a newer version's.
                    let mut lock = lib.lock()?;
                    for &to in &to {
                        lib.may_store(crate::library::Kind::Product, to.id())?;
                    }
                    for (&i, &to) in t.iter().zip(&to) {
                        if let Err(c) = lib.check(crate::library::Kind::Product, to) {
                            return Err(refused(c, matches!(to, SaveTo::Read(_)), i));
                        }
                    }
                    let mut ids = vec![];
                    // LIB-3: a part that fails after others were saved stops
                    // the rest; the job keeps the records of those saved.
                    let mut failed = None;
                    for (k, (&i, &to)) in t.iter().zip(&to).enumerate() {
                        // A long run on a slow share keeps its lock (LB2).
                        let saved = lock.renew_if_due().map_err(Refused::Failed).and_then(|_| lib.save_product_in(&job.parts[i], &folder, (job.spec.material, &job.material_name), job.spec.thickness, to, &into));
                        let why = match saved {
                            Ok(rec) => {
                                job.repeats.remove(&job.parts[i].name);
                                job.library_parts.insert(job.parts[i].name.clone(), rec);
                                ids.push(rec.id);
                                continue;
                            }
                            Err(Refused::Changed(c)) => refused(c, matches!(to, SaveTo::Read(_)), i),
                            Err(r) => r.words(&ctx.clock),
                        };
                        refuse_if!(k == 0, why);
                        failed = Some((k, why));
                        break;
                    }
                    // Where each is now in the part folders. The parts are
                    // saved by now: a part tree that can't be read only
                    // leaves the place out, and the job keeps what it saved.
                    let (places, at) = match crate::folders::load(&lib, crate::library::Kind::Product) {
                        Ok(tree) => {
                            let places: Vec<String> = ids.iter().map(|&id| tree.path(tree.folder_of(id))).collect();
                            let mut shown: Vec<String> = places.iter().map(|p| if p.is_empty() { "the top of the part folders".to_string() } else { format!("part folder '{p}'") }).collect();
                            shown.dedup();
                            (json!(places), format!(", in {}", shown.join(", ")))
                        }
                        Err(e) => (Value::Null, format!(" (its part folder can't be shown: {e})")),
                    };
                    let Some((k, why)) = failed else {
                        return Ok(Outcome { message: format!("Saved {} into the library{at}.", who(job, &t)), data: json!({ "ids": ids, "folders": places }), changed: true, files: vec![] });
                    };
                    let (done, left) = t.split_at(k);
                    let names = |s: &[usize]| s.iter().map(|&i| format!("'{}'", job.parts[i].name)).collect::<Vec<_>>().join(", ");
                    let nums = left.iter().map(|&i| (i + 1).to_string()).collect::<Vec<_>>().join(",");
                    let why = why.trim_end_matches('.').replace(". Nothing was saved", "").replace(" Nothing was saved — save again", "").replace("Nothing was saved. ", "");
                    let message = format!("Saved {} into the library{at}. Not saved: {} ({why}). Save those again with library mode=save-part parts={nums}.", names(done), names(left));
                    let not_saved: Vec<String> = left.iter().map(|&i| job.parts[i].name.clone()).collect();
                    Ok(Outcome { message, data: json!({ "ids": ids, "folders": places, "not_saved": not_saved }), changed: true, files: vec![] })
                }
                "save-job" => {
                    // AG10: saving into the Library books the stock (LB10).
                    super::workorderops::review_refusal(job, "saving it into the Library (which books its sheets)").map_or(Ok(()), Err)?;
                    // Over the job's own record as this file read it (LB10),
                    // or, as a copy, a new job under a free name that holds
                    // none of the original's stock (LB9).
                    let copy = a.bool("copy")?.unwrap_or(false);
                    let mut folder = None;
                    if let Some(from) = job.library.filter(|_| copy) {
                        // Filed in the folder of the job it was copied from
                        // (LB9, JX15); that job gone, by its folder name.
                        if lib.entries().iter().any(|e| e.kind == crate::library::Kind::Job && e.id == from.id) {
                            folder = crate::folders::load(&lib, crate::library::Kind::Job).ok().map(|t| t.folder_of(from.id));
                        }
                        job.name = lib.free_name(crate::library::Kind::Job, &job.name, |_| false);
                        job.library = None;
                        stockflow::forget_booking(&mut job.formats, &mut job.held);
                        job.booked = false;
                        if let Some(e) = job.erp.as_mut() {
                            e.work_order = None;
                            e.sent = None;
                        }
                    }
                    let to = job.library.filter(|_| !copy).map_or(SaveTo::New, SaveTo::Read);
                    // A name another job in the Library holds is refused (JX16);
                    // checked again under the write lock as it's saved.
                    lib.check_job_name(&job.name, to.id()).map_err(|e| format!("{e} (rename name=…), then save-job again. Nothing was saved"))?;
                    // Booked as the window's save books it (LB8, LB10): under
                    // the write lock, after the revision and name checks, so a
                    // save refused for either takes nothing from stock. What
                    // the job file holds (as read from its record, or booked
                    // with stock-book before its first save) is only brought
                    // in step, never taken again. New remnants get their
                    // automatic names.
                    let (name, materials) = (job.name.clone(), job.materials());
                    let mut note: Option<String> = None;
                    let r = lib.save_job_with(to, &name, folder, &materials, || {
                        note = Some(job.stock_on_save(ctx, false, None));
                        Ok(job.clone())
                    });
                    let was_booked = std::mem::replace(&mut job.booked, false);
                    // What was booked, said as stock-book says it.
                    let stock = note.as_deref().map_or_else(String::new, |note| match (note.is_empty(), stockflow::sheets_used(&job.formats, job.sheets.len()) == job.held) {
                        (true, _) => " Stock: it already matches the job.".to_string(),
                        (false, true) => format!(" Stock booked: {note}."),
                        (false, false) => format!(" Stock not booked: {note}."),
                    });
                    match r {
                        Ok(rec) => {
                            job.library = Some(rec);
                            let mut m = if to == SaveTo::New { format!("Saved job '{}' into the library as record {}.", job.name, rec.id) } else { format!("Saved job '{}' over its library record {}.", job.name, rec.id) };
                            m.push_str(&stock);
                            // A job file booked with stock-book hands its booking
                            // to the record (LB10): what it held was brought in
                            // step above, not taken again, and from now on its
                            // changes are booked when it's saved into the Library
                            // again (a later save refused because someone saved
                            // the job since books nothing).
                            if was_booked {
                                m.push_str(" The record now holds the stock this job file booked; this job file no longer changes the stock by itself: library mode=save-job books its changes.");
                            }
                            Ok(Outcome { message: m, data: json!({ "id": rec.id }), changed: true, files: vec![] })
                        }
                        // Stopped after the booking (the record couldn't be
                        // written): the job file keeps what was booked, so
                        // saving again books only what changed since (LB13).
                        Err(Refused::Failed(e)) if note.is_some() => Ok(Outcome::msg(format!("Not saved into the library: {e}.{stock} This job file keeps that booking: library mode=save-job again saves it and books only what changed since.")).with_data(json!({ "saved": false }))),
                        // BK12: a restore took the record out since this file
                        // read it: never put back by an agent. A copy books
                        // its sheets afresh from the stock as restored.
                        Err(Refused::Changed(c)) if c.gone => Err(format!(
                            "Library job '{}' ({}) was taken out of the Library by a restore of the shop from a backup ({}) since this job file read it. Nothing was saved and nothing taken from stock. Only a person in the window puts it back under its own number. To keep this job file's work now, save it as a new job with library mode=save-job copy=true (its sheets are taken from the stock as restored).",
                            job.name,
                            crate::library::auto_ref(crate::library::Kind::Job, c.id),
                            c.saved_by_stamp(&ctx.clock)
                        )),
                        Err(Refused::Changed(c)) => Err(format!(
                            "Library job '{}' ({}) was saved by {} since this job file read it. Nothing was saved and nothing taken from stock. To work on theirs, read it again with library mode=open id={} (this file's changes are dropped); to keep yours, save it as a new job with library mode=save-job copy=true.",
                            c.name,
                            crate::library::auto_ref(crate::library::Kind::Job, c.id),
                            c.saved_by_stamp(&ctx.clock),
                            c.id
                        )),
                        // Someone has the job in use: agents never change it
                        // then, and never hold it themselves (CU12).
                        Err(Refused::InUse(u)) => Err(crate::engine::inuse::agent_refusal(&u, &ctx.clock, "Nothing was saved. To keep this job file's changes now, save it as a new job with library mode=save-job copy=true; library mode=list says which jobs are in use (in_use).")),
                        Err(Refused::Failed(e)) => Err(e),
                    }
                }
                "delete" => {
                    // As the window's 🗑 and "Delete from the library" (LB17):
                    // the record goes, its place in its folder tree with it;
                    // a job someone has in use is refused, naming who and
                    // since when (CU11, CU12). Like the window, the stock is
                    // left as it is: a deleted job's sheets stay taken and
                    // its remnants stay in stock.
                    use crate::library::Kind as L;
                    let k = match a.str("kind").as_deref() {
                        Some("job") => L::Job,
                        Some("part") => L::Product,
                        _ => return Err("library delete needs kind=job or kind=part, and the record's 'id' or 'name' (library mode=list)".into()),
                    };
                    let what = if k == L::Job { "job" } else { "part" };
                    let list: Vec<Entry> = lib.entries().into_iter().filter(|e| e.kind == k).collect();
                    let e = match (a.int("id")?, a.str("name")) {
                        (Some(id), _) => list.iter().find(|e| e.id == id as u64).ok_or_else(|| format!("no library {what} is record {id} — see library mode=list. Nothing was deleted."))?,
                        (None, Some(n)) => {
                            let same: Vec<&Entry> = list.iter().filter(|e| e.name == n).collect();
                            let same = if same.is_empty() { list.iter().filter(|e| e.name.eq_ignore_ascii_case(&n)).collect() } else { same };
                            match same[..] {
                                [e] => e,
                                [] => return Err(format!("no library {what} is called '{n}' — see library mode=list. Nothing was deleted.")),
                                _ => return Err(format!("{} library {what}s are called '{n}' (records {}): give the record's id. Nothing was deleted.", same.len(), same.iter().map(|e| e.id.to_string()).collect::<Vec<_>>().join(", "))),
                            }
                        }
                        _ => return Err(format!("library delete needs the {what}'s 'id' or 'name' (library mode=list)")),
                    };
                    let (id, name) = (e.id, e.name.clone());
                    let held = if k == L::Job { lib.load_job(id).map(|j| j.held).unwrap_or_default() } else { Default::default() };
                    lib.delete(k, id)?;
                    // A job file that was this library job is one no longer
                    // (the desktop closes its open copy). The file keeps
                    // what it holds, so saving it again books only what
                    // changed.
                    let mut m = format!("Deleted library {what} '{name}' ({}).", crate::library::auto_ref(k, id));
                    let mut unlinked = false;
                    if k == L::Job {
                        let n: i32 = held.values().sum();
                        let sheets = held.iter().filter(|(_, n)| **n > 0).map(|(r, n)| format!("{r} ×{n}")).collect::<Vec<_>>().join(", ");
                        m.push_str(&if n > 0 { format!(" The stock is as it was: the {n} sheet(s) it took ({sheets}) stay taken, and its remnants stay in stock (stock mode=add gives sheets back).") } else { " The stock is as it was.".to_string() });
                        if job.library.is_some_and(|r| r.id == id) {
                            job.library = None;
                            unlinked = true;
                            m.push_str(" This job file was that job: library mode=save-job saves it as a new job.");
                        }
                    }
                    // Only a job file that was the deleted job changes.
                    Ok(Outcome { message: m, data: Value::Null, changed: unlinked, files: vec![] })
                }
                m => Err(format!("library mode '{m}'?")),
            }
        }
        "set-sheet" => {
            let gas = a.str("gas").map(|v| crate::gas::Gas::parse(&v)).transpose()?;
            let mut spec = job.spec.clone();
            set_spec_fields(&mut spec, &a, ctx)?;
            let mat_change = spec.material != job.spec.material || (spec.thickness - job.spec.thickness).abs() > 1e-9;
            let nested = !job.sheets.is_empty();
            // GS14, GS15: a new gas keeps the nested sheets, unmarked; the
            // section and the technology record are picked again. The Sheet
            // tab's pick does the same. Sheets this call removes (a new
            // material or thickness with nestings=remove, below) aren't kept,
            // so the gas's note is about none.
            let removing = nested && mat_change && a.str("nestings").as_deref() == Some("remove");
            let gas_note = gas.map(|g| {
                let (sheets, formats, manual) = if removing { (&[][..], &[][..], &[][..]) } else { (&job.sheets[..], &job.formats[..], &job.manual_cuts[..]) };
                pick_job_gas(&mut spec, g, &mut job.parts, sheets, formats, manual, &ctx.blm).note
            });
            // A size given is picked for the job, as typed in the window (ST18).
            if a.num("w")?.is_some() || a.num("h")?.is_some() {
                spec.pick = nest::SheetPick::Size;
            }
            match a.str("pick").as_deref() {
                Some("size") => spec.pick = nest::SheetPick::Size,
                Some("stock") => spec.pick = nest::SheetPick::Stock,
                _ => {}
            }
            // "Use machine values" (MTL9): only the fields not given here.
            let spacing = if a.bool("machine_spacing")? == Some(true) {
                Some(use_machine_spacing(&mut spec, a.num("gap")?.is_none(), a.num("margin")?.is_none())?)
            } else {
                None
            };
            let mut m = format!("Sheet: {} × {} mm, {} {} mm, {}, {}, gap {} mm, margin {} mm.", spec.w, spec.h, super::material::name_or(spec.material, "?"), spec.thickness, job_gas(&spec, &ctx.blm).label(), spec.nest_level().name, spec.gap, spec.margin);
            if let Some(s) = spacing {
                m = format!("{m} {s}");
            }
            if nested && mat_change {
                // The original asks once: keep the nestings, or remove them and free the sheets (PT4).
                match a.str("nestings").as_deref() {
                    Some("remove") => {
                        m.push_str(&format!(" Removed {} nested sheet(s); nest again.", job.sheets.len()));
                        job.clear_nestings();
                    }
                    Some("keep") => m.push_str(" Kept the nested sheets; they're marked changed."),
                    _ => return Err(format!("{} sheet(s) are nested in the old material/thickness. Say nestings=keep or nestings=remove.", job.sheets.len())),
                }
            }
            // What the new gas changed.
            if let Some(n) = gas_note {
                m.push(' ');
                m.push_str(&n);
            }
            if spec.pick == nest::SheetPick::Size {
                m.push_str(" Nest nests only on this size (the stock's sheets of it first).");
            }
            let changed = spec.w != job.spec.w || spec.h != job.spec.h || spec.margin != job.spec.margin || spec.gap != job.spec.gap || mat_change || spec.machine != job.spec.machine || spec.pick != job.spec.pick;
            // The sheet as it was (the same gas, thickness, size pick … again):
            // nothing to save, back up or undo.
            let unchanged = spec == job.spec;
            job.spec = spec;
            job.stale |= changed && !job.sheets.is_empty();
            Ok(if unchanged { Outcome::read(m, Value::Null) } else { Outcome::msg(m) })
        }
        "nest" => {
            if let Some(why) = repeats::pending(&job.parts,&job.repeats) {return Err(format!("{why} Use part-library mode=compare then publish or local."))}
            refuse_if!(job.parts.is_empty() && !job.tube_parts.is_empty(), "Nest works on sheet parts only. Use tube-info to check the tube parts. Use tube-nest for bars.");
            set(&mut job.spec.level, int_in(&a, "level", 1..=5, "level is 1 to 5")?.map(|l| l as u8));
            refuse_if!(job.parts.is_empty(), "The job has no parts — add some first.");
            let group = a.bool("group")?.unwrap_or_else(|| crate::ct1::active().group_parts);
            // The stock as the window's Do All options say (stock=only: no
            // fallback to the job's sheet; off: no stock at all).
            let mode = a.str("stock").unwrap_or_else(|| "auto".into());
            let mut st = ctx.cfg.stock.clone();
            set(&mut st.equal_sheets, a.bool("equal_sheets")?);
            match a.str("list_order").as_deref() {
                None => {}
                Some("best") => st.best_list_order = true,
                Some("listed") => st.best_list_order = false,
                Some(o) => return Err(format!("list_order is best or listed (not '{o}')")),
            }
            if mode == "only" {
                st.use_stock = true;
                st.fallback_job_size = false;
            }
            let stock = (mode != "off").then(|| stockflow::StockUse { st: &st, ..ctx.stock_use(job) });
            // JS8: the sheets added by hand stay; the rest is nested again.
            let (r, mut kept) = nest_keeping(&job.parts, &job.spec, group, stock.as_ref(), st.equal_sheets, st.best_list_order, &job.sheets, &job.formats);
            let grouped = group && nest::part_groups(&job.parts).len() > 1;
            let mut unreachable = stock.as_ref().filter(|_| !grouped).and_then(stockflow::stock_unreachable_note).unwrap_or_default();
            // JS4: a line of the job's sheet list that couldn't be used is said.
            if !grouped {
                for n in stockflow::list_slots(&job.spec, stock.as_ref()).1 {
                    unreachable += &format!(" {n}");
                }
            } else if !job.spec.sheet_list.is_empty() {
                unreachable += " The job's sheet list wasn't used: groups nest in their own zones on the job's sheet size.";
            }
            drop(stock);
            // A kept sheet keeps its cut lines and hand-picked cut order.
            let old_cuts = std::mem::take(&mut job.cut_lines);
            let old_manual = std::mem::take(&mut job.manual_cuts);
            job.cut_lines = kept.carry(&old_cuts);
            job.manual_cuts = kept.carry(&old_manual);
            job.sheets = r.sheets;
            job.formats = r.formats;
            job.method = r.method;
            job.stale = false;
            job.zoned = Some(grouped);
            job.tidy();
            if ctx.cfg.stock.lines_after_nesting {
                // "Generate remnants after nesting": the automatic remnant line on every sheet nested now.
                for k in (0..job.sheets.len()).filter(|k| !kept.kept.contains(k)) {
                    if let Some(lines) = auto_remnant_lines(&job.parts, &job.sheets[k], &job.format(k), &job.spec_at(k), &ctx.cfg.stock) {
                        job.cuts_mut(k).extend(lines);
                    }
                }
            }
            // SR23: identical sheets are cut as the cycles of one, their cut
            // lines compared as they are now (not with groups in zones).
            if st.equal_sheets && !grouped {
                kept.fold_sheets(&mut job.sheets, &mut job.formats, &mut job.cut_lines, &mut job.manual_cuts);
            }
            let need = super::ordered_pieces(&job.parts);
            let placed: usize = nest::pieces_on(&job.sheets, &job.formats);
            // JS13: where the sheets came from, each as often as it is cut
            // (SR1); groups in zones don't use the list.
            let used = super::sheetlist::usage(&job.spec, &job.formats, &job.sheets);
            let (from_stock, on_job_sheet) = (used.stock, used.other);
            let on = sheets_text(&job.formats, job.sheets.len());
            let from = if grouped { String::new() } else { super::sheetlist::from_text(&used) };
            let m = if placed as u64 == need {
                format!("Nesting done: {placed} parts on {on}{from} — level {}, best of {} methods.", job.spec.nest_level().name, r.tried)
            } else if from_stock > 0 && on_job_sheet == 0 {
                format!("{placed} of {need} parts nested on {on}{from} — the stock ran out or the rest don't fit its sheets; add sheets to stock, or nest with stock=auto and \"nest on the job's sheet size when stock runs out\" on.")
            } else {
                format!("{placed} of {need} parts nested on {on}{from} — some are larger than the sheet.")
            };
            let usage: Vec<Value> = job.sheets.iter().enumerate().map(|(k, s)| { let f = job.format(k); json!({"sheet": k + 1, "cycles": f.runs(), "parts": s.len(), "usage_pct": r1(sheet_usage(&job.parts, s, &job.spec, &f).0), "stock_ref": (!f.stock_ref.is_empty()).then(|| f.stock_ref.clone()), "own": f.own}) }).collect();
            let mut data = json!({ "sheets": usage, "method": job.method, "kept": kept.kept.iter().map(|k| k + 1).collect::<Vec<_>>(), "filled": kept.filled.iter().map(|k| k + 1).collect::<Vec<_>>(), "left_empty": kept.empty.iter().map(|k| k + 1).collect::<Vec<_>>(), "list_order": kept.list_order.as_ref().map(|o| o.iter().map(|k| k + 1).collect::<Vec<_>>()) });
            // JS13: what the nesting took from each line of the job's sheet list.
            if let (Some(o), Value::Object(l)) = (data.as_object_mut(), list_data_as(job, grouped)) {
                o.extend(l);
            }
            // BEV11: the parts are further apart than the job's part gap.
            let room = super::bevel::nest_note(&job.parts, &job.spec).map_or_else(String::new, |n| format!(" {n}"));
            Ok(Outcome::msg(m + &kept.note() + &room + &unreachable).with_data(data))
        }
        "sheet-list" => sheet_list_op(job, ctx, &a),
        "clear-sheets" => {
            job.clear_nestings();
            Ok(Outcome::msg("Sheets cleared."))
        }
        "sheet-add" => {
            let f = sheet_source(job, ctx, &a, None)?;
            let qty = sheet_qty(&a, Some(1), "qty is 1 or more")?;
            // JS7: a stock sheet nesting may use (not locked), and how many
            // of it are free for the job.
            let free = if f.stock_ref.is_empty() {
                None
            } else {
                let st = ctx.stock()?;
                let it = st.get(&f.stock_ref).ok_or_else(|| format!("No sheet '{}' in stock — see stock mode=list.", f.stock_ref))?;
                super::sheetlist::check_stock_item(&job.spec, it)?;
                (!ctx.cfg.stock.allow_no_stock).then(|| stockflow::free_beyond(it, &job.held, &job.formats, job.sheets.len(), None))
            };
            let line = ListSheet { w: f.w, h: f.h, stock_ref: f.stock_ref.clone(), remnant: f.remnant, qty, outline: f.outline.clone() };
            let picked = if a.bool("pick")?.unwrap_or(true) { picks_job_sheet(job, &f) } else { String::new() };
            let (m, k) = super::sheetlist::add_sheets(&mut job.spec, &mut job.sheets, &mut job.formats, line, free)?;
            job.stale |= !job.sheets.iter().take(k).all(|s| s.is_empty());
            Ok(Outcome::msg(format!("{m} Place parts with place sheet={}.{picked}", k + 1)))
        }
        "sheet-empty" => {
            let s = sheet_idx(job, &a)?;
            Ok(Outcome::msg(match job.take_parts_off(s) {
                (n, true) => format!("Took the {n} part(s) off sheet {}; it stays, empty, and nest fills it first.", s + 1),
                (n, false) => format!("Took the {n} part(s) off sheet {} and took the sheet out (nest made it; nest nests them again).", s + 1),
            }))
        }
        "sheet-change" => {
            let s = sheet_idx(job, &a)?;
            let f = if a.bool("job_sheet")?.unwrap_or(false) { SheetFormat::rect(job.spec.w, job.spec.h) } else { sheet_source(job, ctx, &a, Some(s))? };
            if let Some(i) = job.sheets[s].iter().position(|p| !part_fits_format(&job.parts, &job.spec, &f, p)) {
                return Err(format!("#{} '{}' would be outside that sheet.", i + 1, job.parts[job.sheets[s][i].part].name));
            }
            let what = match (f.stock_ref.is_empty(), f.remnant) {
                (true, _) => format!("a {:.0} × {:.0} mm sheet", f.w, f.h),
                (false, true) => format!("remnant {} ({:.0} × {:.0} mm)", f.stock_ref, f.w, f.h),
                (false, false) => format!("stock sheet {} ({:.0} × {:.0} mm)", f.stock_ref, f.w, f.h),
            };
            let had_cut = job.cuts(s).iter().any(|l| l.kind == CutKind::Remnant);
            if had_cut {
                job.cuts_mut(s).retain(|l| l.kind != CutKind::Remnant);
            }
            let picked = picks_job_sheet(job, &f);
            job.normalise_formats();
            // SR1: another sheet under the same layout is still cut as often.
            let (cycles, own) = (job.formats[s].cycles, job.formats[s].own);
            job.formats[s] = SheetFormat { cycles, own, ..f };
            job.sheet_changed(s);
            Ok(Outcome::msg(format!("Sheet {} is now {what}{}.{picked}", s + 1, if had_cut { " — its remnant line was removed, add a new one" } else { "" })))
        }
        "sheet-cycles" => {
            let s = sheet_idx(job, &a)?;
            let u = ctx.stock_use(job);
            let cap = stockflow::stock_cap(&u.dir, u.st, &job.held, &job.formats, job.sheets.len(), s);
            let limit = cycles_limit(&job.parts, &job.sheets, &job.formats, s, cap);
            let data = |job: &JobFile| json!({"sheet": s + 1, "cycles": job.runs(s), "most": limit.most(), "most_by_parts": limit.by_parts, "most_by_stock": limit.by_stock, "sheets": nest::sheets_cut(&job.formats, job.sheets.len())});
            let Some(n) = a.int("cycles")? else {
                return Ok(Outcome::msg(format!("Sheet {} is cut {} time(s); it can be cut at most {}.", s + 1, job.runs(s), limit.most())).with_data(data(job)));
            };
            refuse_if!(n < 1, "cycles is 1 or more — to stop cutting a sheet, use sheet-delete.");
            let n_sheets = job.sheets.len();
            let m = set_cycles(&mut job.formats, &job.spec, n_sheets, s, n as usize, &limit)?;
            Ok(Outcome::msg(m).with_data(data(job)))
        }
        "sheet-delete" => {
            let s = sheet_idx(job, &a)?;
            let n = job.sheets[s].len() * job.runs(s);
            job.remove_sheet(s);
            Ok(Outcome::msg(format!("Sheet {} deleted — {n} part(s) are no longer nested.", s + 1)))
        }
        "stock-book" => {
            reach_library(ctx, "Nothing was booked or given back, and the job is as it was")?;
            let file = Stock::file(&ctx.library_dir);
            let mode = a.need_str("mode")?;
            // AG10: no stock is taken for a job before its review.
            if mode == "book" {
                super::workorderops::review_refusal(job, "booking its sheets").map_or(Ok(()), Err)?;
            }
            // A job file that is a library job (opened from the Library or
            // saved into it) has its sheets booked when it's saved into the
            // Library, under the write lock after the save check (LB8, LB10).
            // Booked here as well, a save refused because someone saved it
            // since would leave them taken twice.
            if let (Some(rec), "book" | "release") = (job.library, mode.as_str()) {
                return Err(format!(
                    "Job file '{}' is library job {} (opened from the Library or saved into it): its sheets are booked when it's saved into the Library, so stock-book mode={mode} is refused here. Nothing was changed in the stock. To take its sheets from stock, save it with library mode=save-job (or in the window); stock-book mode=status shows what that would take.",
                    job.name,
                    crate::library::auto_ref(crate::library::Kind::Job, rec.id)
                ));
            }
            match mode.as_str() {
                "status" => {
                    let st = ctx.stock()?;
                    job.normalise_formats();
                    let used = stockflow::sheets_used(&job.formats, job.sheets.len());
                    let missing: Vec<&String> = used.keys().filter(|r| st.get(r).is_none()).collect();
                    let rows = stockflow::remnant_rows(&ctx.library_dir, &job.stock_sheets(), &job.formats, &ctx.cfg.stock, true);
                    let (_, kept_used) = stockflow::pending_remnants(&st, &job.stock_sheets(), &job.formats, &ctx.cfg.stock, true);
                    let v = json!({
                        "booked": job.booked,
                        "held": job.held,
                        "would_take": used,
                        "remnants_stored": job.formats.iter().flat_map(|f| f.made.iter()).map(|r| match st.get(r) { Some(it) => json!({"ref": r, "w": r1(it.length), "h": r1(it.width), "area_m2": (it.area_m2() * 100.0).round() / 100.0, "qty": it.qty}), None => json!({"ref": r, "in_stock": false}) }).collect::<Vec<_>>(),
                        "would_store_remnants": rows.iter().map(|r| json!({"sheet": r.sheet + 1, "piece": r.piece + 1, "ref": r.reference, "w": r1(r.w), "h": r1(r.h), "area_m2": (r.area_m2 * 100.0).round() / 100.0})).collect::<Vec<_>>(),
                        "changed_but_kept_in_use": kept_used.iter().map(|k| k + 1).collect::<Vec<_>>(),
                        "sheets_not_in_stock": missing,
                    });
                    Ok(Outcome::read(if job.booked { "The job is booked against the stock." } else { "The job is not booked against the stock yet (stock-book mode=book)." }, v))
                }
                "book" => {
                    // Own references for the new remnants, in the order `status` lists them.
                    let names: Option<BTreeMap<(usize, usize), String>> = match a.str("refs") {
                        None => None,
                        Some(list) => {
                            let rows = stockflow::remnant_rows(&ctx.library_dir, &job.stock_sheets(), &job.formats, &ctx.cfg.stock, true);
                            let refs: Vec<String> = list.split(',').map(|r| r.trim().to_string()).collect();
                            refuse_if!(refs.len() != rows.len(), format!("refs: {} given, but booking stores {} new remnant(s) — see stock-book mode=status", refs.len(), rows.len()));
                            let st = ctx.stock()?;
                            for (k, r) in refs.iter().enumerate() {
                                refuse_if!(r.is_empty() || r.chars().count() > crate::stock::MAX_REF, format!("refs: '{r}' must be 1 to {} characters", crate::stock::MAX_REF));
                                refuse_if!(st.get(r).is_some() || refs[..k].contains(r), format!("refs: '{r}' is already taken"));
                                refuse_if!(st.reserved(r), format!("refs: '{r}' was a remnant that has since been replaced — it is kept for undo; pick another reference"));
                            }
                            Some(rows.iter().zip(refs).map(|(row, r)| ((row.sheet, row.piece), r)).collect())
                        }
                    };
                    // UP7: not into a stock a newer version changed: refused
                    // before the job is marked booked or saved.
                    {
                        let _lock = ctx.library_at().lock()?;
                        crate::shared::may_write_over(&file, &ctx.versions(), "The sheet stock")?;
                    }
                    let note = job.book_stock_named(ctx, true, names.as_ref());
                    // Its sheets couldn't be taken (another PC took one, SV10):
                    // said so, not "Booked".
                    let booked = stockflow::sheets_used(&job.formats, job.sheets.len()) == job.held;
                    Ok(Outcome::msg(match (note.is_empty(), booked) {
                        (true, _) => "Booked: the stock already matches the job.".to_string(),
                        (false, true) => format!("Booked: {note}."),
                        (false, false) => format!("Not booked: {note}."),
                    })
                    .with_files(vec![file]))
                }
                "release" => {
                    job.normalise_formats();
                    let (back, removed, kept) = stockflow::release(&ctx.library_at(), &mut job.formats, &mut job.held)?;
                    job.booked = false;
                    let mut m = format!("Released: {back} sheet(s) given back to stock, {removed} remnant(s) taken out again.");
                    if !kept.is_empty() {
                        m.push_str(&format!(" Left in stock (already used elsewhere): {}.", kept.join(", ")));
                    }
                    m.push_str(" The job is no longer booked.");
                    Ok(Outcome::msg(m).with_files(vec![file]))
                }
                m => Err(format!("stock-book mode '{m}'?")),
            }
        }
        "compact" => {
            let s = sheet_idx(job, &a)?;
            let (f, sp) = (job.format(s), job.spec_at(s));
            refuse_if!(f.outline.is_some(), COMPACT_REMNANT);
            let before = sheet_usage(&job.parts, &job.sheets[s], &job.spec, &f).2;
            nest::compact_contours(&job.parts, &mut job.sheets[s], &sp);
            job.sheet_changed(s);
            let after = sheet_usage(&job.parts, &job.sheets[s], &job.spec, &f).2;
            Ok(Outcome::msg(format!("Compacted sheet {} — remnant now starts at X {after:.0} mm ({:.0} mm gained).", s + 1, (before - after).max(0.0))))
        }
        "renest-sheet" => {
            let s = sheet_idx(job, &a)?;
            let f = job.format(s);
            let group = a.bool("group")?.unwrap_or_else(|| crate::ct1::active().group_parts);
            let placed = renest_sheet(&job.parts, &job.spec, &job.sheets[s], &f, group)?;
            let before = sheet_usage(&job.parts, &job.sheets[s], &job.spec, &f).2;
            job.sheets[s] = placed;
            job.normalise_formats();
            stockflow::remnants_outdated(&mut job.formats[s]);
            job.cuts_mut(s).clear();
            job.sheet_changed(s);
            if ctx.cfg.stock.lines_after_nesting {
                if let Some(lines) = auto_remnant_lines(&job.parts, &job.sheets[s], &job.format(s), &job.spec_at(s), &ctx.cfg.stock) {
                    job.cuts_mut(s).extend(lines);
                }
            }
            let after = sheet_usage(&job.parts, &job.sheets[s], &job.spec, &f);
            Ok(Outcome::msg(format!("Sheet {} nested again: its {} parts, usage {:.1} %, remnant from X {:.0} mm (was {before:.0} mm). The other sheets are unchanged.", s + 1, job.sheets[s].len(), after.0, after.2)).with_data(json!({ "sheet": s + 1, "parts": job.sheets[s].len(), "usage_pct": r1(after.0), "remnant_from_x": r1(after.2) })))
        }
        "place" => {
            let pi = one_part(job, &a)?;
            let turns = match a.int("angle")?.unwrap_or(0).rem_euclid(360) {
                0 => 0u8,
                90 => 1,
                180 => 2,
                270 => 3,
                x => return Err(format!("angle {x}: use 0, 90, 180 or 270")),
            };
            let mirror = a.bool("mirror")?.unwrap_or(false);
            refuse_if!(!nest::turn_allowed(&job.parts[pi], turns, mirror), format!("'{}' may not be placed at {}°{} (its rotation settings).", job.parts[pi].name, turns as u16 * 90, if mirror { " mirrored" } else { "" }));
            let s = match a.str("sheet").as_deref().map(str::trim) {
                Some("new") => job.push_sheet(SheetFormat::rect(job.spec.w, job.spec.h)),
                None if job.sheets.is_empty() => job.push_sheet(SheetFormat::rect(job.spec.w, job.spec.h)),
                None => 0,
                Some(t) => {
                    let k: usize = t.parse().map_err(|_| format!("sheet '{t}': a number or \"new\""))?;
                    refuse_if!(k < 1 || k > job.sheets.len(), format!("there is no sheet {k} (the job has {}; use sheet=new)", job.sheets.len()));
                    k - 1
                }
            };
            let c = match (a.num("x")?, a.num("y")?) {
                (Some(x), Some(y)) => {
                    let (w, h) = footprint(&job.parts[pi], turns);
                    let c = Placed { part: pi, x, y, w, h, turns, mirror, spin: Default::default() };
                    if !placement_ok(&job.parts, &job.sheets[s], &job.spec, &job.format(s), None, &c, true) {
                        job.tidy();
                        return Err(format!("There is no room for '{}' at X {x} Y {y} on sheet {} (it would overlap a part or leave the margin).", job.parts[pi].name, s + 1));
                    }
                    c
                }
                (None, None) => match free_spot(&job.parts, &job.sheets[s], &job.spec, &job.format(s), pi, turns, mirror, true) {
                    Some(c) => c,
                    None => {
                        job.tidy();
                        return Err(format!("No free spot for '{}' on sheet {}.", job.parts[pi].name, s + 1));
                    }
                },
                _ => return Err("give both x and y, or neither".into()),
            };
            // SR20: a sheet cut several times takes a piece for every cycle;
            // the order grows only by those beyond it.
            let need = nest::placed_on(&job.sheets, &job.formats, pi) as u32 + job.runs(s) as u32;
            let extra = need > job.parts[pi].qty;
            if extra {
                job.parts[pi].qty = need;
            }
            job.sheets[s].push(c);
            job.sheet_changed(s);
            let n = job.sheets[s].len();
            Ok(Outcome::msg(format!(
                "Placed '{}' as #{n} on sheet {} at X {:.1} Y {:.1}{}.",
                job.parts[pi].name,
                s + 1,
                c.x,
                c.y,
                if extra { format!(" (quantity now {})", job.parts[pi].qty) } else { String::new() }
            )))
        }
        "move" => {
            let s = sheet_idx(job, &a)?;
            let sel = items_idx(job, s, &a)?;
            let b = arrange::group_box(&job.sheets[s], &sel);
            let d = [
                a.num("x")?.map_or(0.0, |x| x - b[0]) + a.num("dx")?.unwrap_or(0.0),
                a.num("y")?.map_or(0.0, |y| y - b[1]) + a.num("dy")?.unwrap_or(0.0),
            ];
            refuse_if!(!arrange::group_ok(&job.parts, &job.sheets[s], &sel, d, &job.spec.for_format(&job.format(s)), &job.format(s), true), format!("{} can't go to X {:.1} Y {:.1}: it would overlap a part or leave the margin.", names(&sel), b[0] + d[0], b[1] + d[1]));
            for &i in &sel {
                job.sheets[s][i].x += d[0];
                job.sheets[s][i].y += d[1];
            }
            job.sheet_changed(s);
            let c = job.sheets[s][sel[0]];
            Ok(Outcome::msg(if sel.len() == 1 {
                format!("Moved #{} '{}' to X {:.1} Y {:.1}.", sel[0] + 1, job.parts[c.part].name, c.x, c.y)
            } else {
                format!("Moved {} to X {:.1} Y {:.1} (lower-left of their box).", names(&sel), b[0] + d[0], b[1] + d[1])
            }))
        }
        "slide" => {
            let s = sheet_idx(job, &a)?;
            let sel = items_idx(job, s, &a)?;
            let dir = arrange::Dir::parse(&a.need_str("dir")?).ok_or("dir: left, right, up or down")?;
            let by = a.num("by")?;
            refuse_if!(by.is_some_and(|b| b <= 0.0), "by: give a distance above 0 (or leave it out to slide to the end).");
            let f = job.format(s);
            let t = arrange::slide(&job.parts, &mut job.sheets[s], &sel, dir, &job.spec, &f, by.unwrap_or(f64::INFINITY), true);
            refuse_if!(t <= arrange::EPS, format!("{} can't move {}: it already sits at the part gap from the next part or at the margin.", names(&sel), dir.name()));
            job.sheet_changed(s);
            let short = by.is_some_and(|b| t + 1e-6 < b);
            Ok(Outcome::msg(format!(
                "Slid {} {} {t:.2} mm{}.",
                names(&sel),
                dir.name(),
                if by.is_none() || short { " — it now meets the next part at the gap, or the margin" } else { "" }
            )))
        }
        "spread" => {
            let s = sheet_idx(job, &a)?;
            let sel = items_idx(job, s, &a)?;
            let how = match a.str("how") {
                None => spread::Spread::Out,
                Some(h) => spread::Spread::parse(&h).ok_or("how: out, wide, tall, left, right, up or down")?,
            };
            let by = a.num("by")?;
            refuse_if!(by.is_some_and(|b| b.is_nan() || b <= 0.0), "by: give a distance above 0 (or leave it out to go as far as there is room).");
            let together = a.bool("together")?.unwrap_or(false);
            let f = job.format(s);
            let r = spread::spread(&job.parts, &job.sheets[s], &sel, how, by.unwrap_or(f64::INFINITY), together, &job.spec, &f, true)?;
            for &(i, p) in &r.places {
                job.sheets[s][i] = p;
            }
            job.sheet_changed(s);
            let way = if together { "together".to_string() } else { how.name().to_string() };
            let gaps = r.gaps(|v| format!("{v:.2} mm"));
            Ok(Outcome::msg(match r.stopped {
                Some(why) => format!("{} {} {way}: {gaps} — as far as it goes, {why}.", if together { "Pulled" } else { "Spread" }, names(&sel)),
                None => format!("{} {} {way}: {gaps}.", if together { "Pulled" } else { "Spread" }, names(&sel)),
            }))
        }
        "rotate" => {
            let s = sheet_idx(job, &a)?;
            let i = item_idx(job, s, &a)?;
            let old = job.sheets[s][i];
            // QR3: back = the previous allowed turn, as the quick ring's Turn back.
            let c = step_turn(&job.parts[old.part], old, a.bool("back")?.unwrap_or(false))?;
            refuse_if!(!placement_ok(&job.parts, &job.sheets[s], &job.spec, &job.format(s), Some(i), &c, true), "No room to rotate the part here.");
            job.sheets[s][i] = c;
            job.sheet_changed(s);
            Ok(Outcome::msg(format!("Turned #{} to {}.", i + 1, nest::angle_text(c.angle()))))
        }
        "turn" | "mirror" => {
            let s = sheet_idx(job, &a)?;
            let sel = items_idx(job, s, &a)?;
            let f = job.format(s);
            let (new, what) = if op.name == "turn" {
                // HM14: by any angle, or to an angle for the first part.
                let deg = match (a.num("angle")?, a.num("to")?) {
                    (Some(_), Some(_)) => return Err("Give angle (turn by) or to (turn to an angle), not both.".into()),
                    (None, Some(t)) => t - job.sheets[s][sel[0]].angle(),
                    (by, None) => by.unwrap_or(90.0),
                };
                refuse_if!(!deg.is_finite(), "angle: give a number of degrees.");
                // Whole turns taken off, so the turn and the message agree.
                let deg = deg % 360.0;
                (arrange::turn_by(&job.parts, &job.sheets[s], &sel, deg, &job.spec, &f, true)?, format!("Turned {} by {}", names(&sel), nest::angle_text(deg)))
            } else {
                let vertical = match a.str("axis").as_deref().map(str::trim) {
                    None | Some("x") | Some("X") => true,
                    Some("y") | Some("Y") => false,
                    Some(v) => return Err(format!("axis: '{v}' — x (left↔right) or y (top↔bottom).")),
                };
                (arrange::mirror(&job.parts, &job.sheets[s], &sel, vertical, &job.spec, &f, true)?, format!("Mirrored {}", names(&sel)))
            };
            for (k, &i) in sel.iter().enumerate() {
                job.sheets[s][i] = new[k];
            }
            job.sheet_changed(s);
            let b = arrange::group_box(&job.sheets[s], &sel);
            Ok(Outcome::msg(format!("{what}; their box now starts at X {:.1} Y {:.1}.", b[0], b[1])))
        }
        "copy" => {
            let s = sheet_idx(job, &a)?;
            let sel = items_idx(job, s, &a)?;
            let f = job.format(s);
            let d = arrange::copy_spot(&job.sheets[s], &sel, &job.spec, &f).ok_or("No free spot on this sheet for a copy.")?;
            let first = job.sheets[s].len() + 1;
            let copies = arrange::copies(&job.sheets[s], &sel, d);
            let extras = pattern::put(&mut job.parts, &mut job.sheets, &job.formats, s, &copies);
            job.sheet_changed(s);
            let c = job.sheets[s][first - 1];
            let grew = if extras > 0 { format!("; {extras} beyond the order, which grew to match") } else { "; from the pieces still to place".to_string() };
            Ok(Outcome::msg(if sel.len() == 1 {
                format!("Copied {} to X {:.0} Y {:.0} as #{first} (quantity {}{grew}).", job.parts[c.part].name, c.x, c.y, job.parts[c.part].qty)
            } else {
                format!("Copied {} as #{first}–#{}{grew}.", names(&sel), job.sheets[s].len())
            }))
        }
        "repeat" => {
            let s = sheet_idx(job, &a)?;
            let sel = items_idx(job, s, &a)?;
            let over = a.bool("extras")?.map(|b| if b { pattern::Over::Extras } else { pattern::Over::OnlyLeft });
            let times = match a.int("times")? {
                Some(t) if t < 1 => return Err(format!("times: {t} — at least 1 copy.")),
                t => t.map(|t| t as u32),
            };
            let pat: Vec<Placed> = sel.iter().map(|&i| job.sheets[s][i]).collect();
            let u = pattern::uses(&job.parts, &job.sheets, &job.formats, s, &pat);
            let whole = pattern::copies_left(&u);
            // How many copies: as asked, or what the pieces left make — whole
            // copies, or with an answer for a short one, until none is left (HM19, HM20).
            let all = u.iter().map(|x| x.left.div_ceil(x.per)).max().unwrap_or(0);
            let want = times.unwrap_or(if over.is_some() { all } else { whole });
            if over.is_none() && whole == 0 {
                let q = pattern::question(&job.parts, &u).replacen("This copy", &format!("A copy of {}", names(&sel)), 1);
                return Err(format!("{q} Say extras=true to add the missing pieces to the order, or extras=false to place only the pieces left."));
            }
            if over.is_none() && want > whole {
                return Err(format!(
                    "Copy {} of {} would be short: the pieces left make {whole} whole cop{}. Say times={whole}, extras=true to add the missing pieces to the order, or extras=false to place only the pieces left.",
                    whole + 1,
                    names(&sel),
                    if whole == 1 { "y" } else { "ies" }
                ));
            }
            refuse_if!(want == 0, format!("Nothing of {} is left to place. To add copies beyond the order say times=N with extras=true.", names(&sel)));
            let f = job.format(s);
            let first = job.sheets[s].len() + 1;
            let (mut done, mut placed, mut extras, mut full) = (0u32, 0usize, 0u32, false);
            while done < want {
                let u = pattern::uses(&job.parts, &job.sheets, &job.formats, s, &pat);
                let pick = pattern::pick(&u, &pat, 0, over).unwrap_or_default();
                if pick.is_empty() {
                    break;
                }
                let sub: Vec<usize> = pick.iter().map(|&k| sel[k]).collect();
                let Some(d) = arrange::copy_spot(&job.sheets[s], &sub, &job.spec, &f) else {
                    full = true;
                    break;
                };
                let pieces = arrange::copies(&job.sheets[s], &sub, d);
                placed += pieces.len();
                extras += pattern::put(&mut job.parts, &mut job.sheets, &job.formats, s, &pieces);
                done += 1;
            }
            if done == 0 && !full {
                // SR20: each placement takes a piece for every cycle of the sheet.
                return Err(format!("Sheet {} is cut {} times, so each piece placed on it takes {} — the pieces left of {} don't make one. Say extras=true to add the missing pieces to the order, or place them on another sheet.", s + 1, job.runs(s), job.runs(s), names(&sel)));
            }
            refuse_if!(done == 0, format!("No free spot on sheet {} for a copy of {}.", s + 1, names(&sel)));
            job.sheet_changed(s);
            let u = pattern::uses(&job.parts, &job.sheets, &job.formats, s, &pat);
            let left: Vec<String> = u.iter().map(|x| format!("{} {}", x.left, job.parts[x.part].name)).collect();
            let mut msg = format!("Placed {done} cop{} of {} as #{first}–#{} ({placed} piece{}", if done == 1 { "y" } else { "ies" }, names(&sel), job.sheets[s].len(), if placed == 1 { "" } else { "s" });
            if extras > 0 {
                msg += &format!(", {extras} beyond the order — it grew");
            }
            msg += &format!("); still to place: {}.", left.join(", "));
            if full {
                msg += &format!(" Sheet {} has no room for more.", s + 1);
            }
            Ok(Outcome::msg(msg))
        }
        "unplace" => {
            let s = sheet_idx(job, &a)?;
            let i = item_idx(job, s, &a)?;
            let had = job.sheets_with_parts();
            let p = job.sheets[s].remove(i);
            job.sheet_changed(s);
            let gone = job.drop_emptied(&had);
            Ok(Outcome::msg(format!("Took #{} '{}' off sheet {}.{gone}", i + 1, job.parts[p.part].name, s + 1)))
        }
        "leads" => match a.need_str("mode")?.as_str() {
            m if m != "smooth" && a.get("enabled").is_some() => Err("Use leads mode=smooth enabled=true or false to change smooth joins.".into()),
            "smooth" => {
                let machine = job.spec.machine;
                refuse_if!(machine == crate::machine::MachineKind::Punch, "Punching has no leads. Choose a cutting process with set-sheet first.");
                let enabled = a.bool("enabled")?.ok_or("Use enabled=true for smooth joins or enabled=false to restore the original shapes.")?;
                let scope = lead_scope(&a)?;
                let state = if enabled { "enabled" } else { "disabled" };
                edit_tech(job, &a, TechEdit::SmoothLeads { machine, scope, enabled }, &format!("{} smooth joins {state}{}", machine.process(), scope_words(scope)))
            }
            "auto" => {
                let lead_type = lead_from(&a.str("type").unwrap_or_else(|| "machine".into()))?;
                let position = int_in(&a, "position", 1..=9, "position is 1 to 9 (keypad)")?.unwrap_or(1);
                let scope = lead_scope(&a)?;
                edit_tech(job, &a, TechEdit::AutoLeads { lead_type, position: position as u8, scope }, &format!("Automatic lead-ins{}", scope_words(scope)))
            }
            "machine" => edit_tech(job, &a, TechEdit::MachineLeads(crate::ct1::for_spec(&job.spec)), "Machine lead-ins"),
            "delete" => {
                let scope = lead_scope(&a)?;
                edit_tech(job, &a, TechEdit::DeleteLeads(scope), &format!("Lead-ins removed{}", scope_words(scope)))
            }
            m => Err(format!("leads mode '{m}'?")),
        },
        "lead-at" => {
            let i = one_part(job, &a)?;
            let e = a.need_int("element")?;
            refuse_if!(e < 1, "elements are numbered from 1");
            let pick = a.point("at")?;
            Ok(Outcome::msg(lead_on_element(&mut job.parts[i], e as usize - 1, pick)?))
        }
        "lead-edit" => {
            let i = one_part(job, &a)?;
            // part-info's contour numbers → the part's cut contours (CS1).
            let order = dxf::cut_order(&contours::list(&job.parts[i]));
            let ci = match a.int("contour")? {
                None => None,
                Some(k) => Some(order.iter().position(|&x| x as i64 == k - 1).ok_or_else(|| format!("Contour {k} isn't one the part cuts (contours {} are; see part-info).", order.iter().map(|x| (x + 1).to_string()).collect::<Vec<_>>().join(", ")))?),
            };
            let name = job.parts[i].name.clone();
            let same = a.bool("same")?.unwrap_or(false);
            match a.str("mode").as_deref().unwrap_or("set") {
                "reset" => {
                    let n = reset_lead_edits(&mut job.parts[i], ci, same);
                    Ok(Outcome::msg(match (ci, n) {
                        (_, 0) => format!("No lead of '{name}' was moved by hand{}.", ci.map_or(String::new(), |c| format!(" on contour {}", order[c] + 1))),
                        (Some(c), 1) => format!("Contour {}'s lead of '{name}' is back to its automatic place.", order[c] + 1),
                        (Some(c), n) => format!("Contour {}'s lead of '{name}' and {} more it shared are back to their automatic place.", order[c] + 1, n - 1),
                        (None, n) => format!("{n} lead(s) of '{name}' back to their automatic place."),
                    }))
                }
                "add" => {
                    let ci = ci.ok_or("Name the contour (see part-info).")?;
                    let at = a.point("at")?.ok_or("Give at=\"x,y\" (part mm): where on the contour the lead starts.")?;
                    Ok(Outcome::msg(add_lead_at(&mut job.parts, i, &job.spec, ci, at, same, crate::units::LenUnit::Mm)?))
                }
                "remove" => {
                    let ci = ci.ok_or("Name the contour (see part-info).")?;
                    Ok(Outcome::msg(remove_lead(&mut job.parts, i, &job.spec, ci, same)?))
                }
                "set" => {
                    let ci = ci.ok_or("Name the contour (see part-info).")?;
                    let (il, ia, ol, oa) = (a.num("in_length")?, a.num("in_angle")?, a.num("out_length")?, a.num("out_angle")?);
                    let mut msg = vec![];
                    // LE10: the start first, so a shape or ends given with it act there.
                    if let Some(at) = a.point("at")? {
                        msg.push(move_lead_start(&mut job.parts, i, &job.spec, ci, at, 0.0, same, crate::units::LenUnit::Mm)?);
                        if a.str("type").is_none() && il.is_none() && ia.is_none() && ol.is_none() && oa.is_none() {
                            return Ok(Outcome::msg(msg.join(" ")));
                        }
                    }
                    // LE9: the shape first, so lengths given with it act on the new shape.
                    if let Some(k) = a.str("type") {
                        msg.push(set_lead_type(&mut job.parts, i, &job.spec, ci, lead_from(&k)?, same)?);
                    }
                    if il.is_none() && ia.is_none() && ol.is_none() && oa.is_none() {
                        if !msg.is_empty() {
                            return Ok(Outcome::msg(msg.join(" ")));
                        }
                        if same {
                            return Ok(Outcome::msg(lead_to_same(&mut job.parts[i], ci)?));
                        }
                        return Err("Give type for the lead's shape, at for where it starts, in_length / in_angle for the lead-in, out_length / out_angle for the lead-out, same=true to put the lead it has on every hole of its shape (or mode=add, remove or reset).".into());
                    }
                    if il.is_some() || ia.is_some() {
                        msg.push(set_lead_end(&mut job.parts, i, &job.spec, ci, LeadEnd::In, il, ia, same)?);
                    }
                    if ol.is_some() || oa.is_some() {
                        msg.push(set_lead_end(&mut job.parts, i, &job.spec, ci, LeadEnd::Out, ol, oa, same)?);
                    }
                    Ok(Outcome::msg(msg.join(" ")))
                }
                m => Err(format!("lead-edit mode '{m}'? Use set, add, remove or reset.")),
            }
        }
        "joints" => joints_op(job, &a),
        "shred" => shred_op(job, &a),
        "machine-tech" => {
            let spec = looked_at(job, ctx, &a)?;
            let (msg, data) = machine_tech_report(&spec, &job.spec, &ctx.blm);
            Ok(Outcome::read(msg, data))
        }
        "qualities" => {
            let spec = looked_at(job, ctx, &a)?;
            let mt = crate::ct1::for_spec(&spec);
            let g = super::qualityguide::guide(&spec, &mt, &ctx.cfg.machine());
            let u = crate::units::LenUnit::Mm;
            let known: Vec<String> = g.rows.iter().filter(|r| r.known()).map(|r| format!("{}: {}", r.label, r.summary(u))).collect();
            let msg = format!("Cut qualities on {}. {} Known: {}.", g.context(u), g.auto_sentence(u, &mt.qualities), known.join("; "));
            Ok(Outcome::read(msg, g.to_json(u, &mt.qualities)))
        }
        "compensation" => {
            let pick = |k: &str| -> Result<Option<Option<bool>>, String> {
                Ok(match a.str(k).as_deref().map(str::trim) {
                    None => None,
                    Some("on") | Some("true") => Some(Some(true)),
                    Some("off") | Some("false") => Some(Some(false)),
                    Some("machine") => Some(None),
                    Some(v) => return Err(format!("{k}: '{v}'? Use on, off or machine.")),
                })
            };
            let (control, system) = (pick("control")?, pick("system")?);
            let changed = control.is_some() || system.is_some();
            set(&mut job.spec.kerf.control, control);
            set(&mut job.spec.kerf.system, system);
            let (msg, data) = compensation_report(job, ctx, &a)?;
            Ok(if changed { Outcome { message: format!("Compensation set. {msg}"), data, changed: true, files: vec![] } } else { Outcome::read(msg, data) })
        }
        "joint-at" => {
            let i = one_part(job, &a)?;
            let elems = nest::elements_of(&job.parts[i].geometry());
            let mut picks = vec![];
            for t in a.need_str("elements")?.split(',').filter(|s| !s.trim().is_empty()) {
                let k: usize = t.trim().parse().map_err(|_| format!("elements: '{t}' is not a number"))?;
                let e = elems.get(k.wrapping_sub(1)).ok_or_else(|| format!("the part has {} element(s); there is no {k}", elems.len()))?;
                picks.push((e.contour, e.midpoint()));
            }
            let n = joints_on_elements(&mut job.parts[i], &picks);
            Ok(Outcome::msg(format!("{n} micro-joint(s) placed on '{}'.", job.parts[i].name)))
        }
        "loops" => {
            let on = a.bool("on")?.unwrap_or(true);
            let size = a.num("size")?;
            let mut o = edit_tech(job, &a, TechEdit::Loops(on), if on { "Loops added at sharp corners" } else { "Loops removed" })?;
            if let Some(sz) = size {
                for i in parts_sel(&job.parts, a.get("parts"), true)? {
                    if let Some(t) = job.parts[i].tech.as_mut() {
                        t.loop_size = sz.max(0.1);
                    }
                }
                o.message.push_str(&format!(" Loop size {sz} mm."));
            }
            Ok(o)
        }
        "cut-tech" => match a.need_str("mode")?.as_str() {
            "own" => edit_tech(job, &a, TechEdit::Own, "Own cut technology"),
            "delete" => edit_tech(job, &a, TechEdit::Delete, "Technology removed (automatic again)"),
            "ranges" => {
                let mut ranges: [nest::CutRange; 3] = Default::default();
                let spec = a.str("ranges").unwrap_or_default();
                for (k, t) in spec.split(',').filter(|s| !s.trim().is_empty()).enumerate() {
                    refuse_if!(k >= 3, "ranges: at most 3");
                    let (span, q) = t.split_once(':').ok_or_else(|| format!("ranges: '{t}' is not from-to:quality"))?;
                    let (lo, hi) = span.split_once('-').ok_or_else(|| format!("ranges: '{span}' is not from-to"))?;
                    let num = |s: &str| finite(s).ok_or_else(|| format!("ranges: '{s}' is not a number"));
                    ranges[k] = nest::CutRange { on: true, min_r: num(lo)?, max_r: num(hi)?, quality: range_quality_from(q)? };
                }
                let t = parts_sel(&job.parts, a.get("parts"), true)?;
                for &i in &t {
                    let mut x = job.parts[i].tech.unwrap_or_default();
                    x.cut_ranges = ranges;
                    job.parts[i].tech = Some(x);
                }
                let warnings = qualityguide::range_warnings(&ranges, crate::units::LenUnit::Mm);
                let mut out = Outcome::msg(format!("Cut quality by size set for {}.", who(job, &t)));
                if !warnings.is_empty() {
                    out.message.push(' ');
                    out.message.push_str(&warnings.join(" "));
                    out.data = json!({ "warnings": warnings });
                }
                Ok(out)
            }
            m => Err(format!("cut-tech mode '{m}'?")),
        },
        "tech-set" => {
            let t = parts_sel(&job.parts, a.get("parts"), true)?;
            let lead_type = a.str("lead_type").map(|s| lead_from(&s)).transpose()?;
            let joint_type = a.str("joint_type").map(|s| pick(&s, "joint type", &[("gap", JointType::Gap), ("leads", JointType::Leads), ("leads-inclined", JointType::LeadsInclined), ("corner", JointType::Corner)])).transpose()?;
            let quality = a.str("quality").map(|s| quality_from(&s)).transpose()?;
            let position = int_in(&a, "position", 1..=9, "position is 1 to 9 (keypad)")?;
            let nn = |k: &str| -> Result<Option<f64>, String> {
                match a.num(k)? {
                    Some(v) if v < 0.0 => Err(format!("{k} can't be negative")),
                    v => Ok(v),
                }
            };
            let (li, lo, ov, jw, jl, ja, je, ls) = (nn("lead_in")?, nn("lead_out")?, nn("overlap")?, nn("joint_width")?, nn("joint_lead")?, a.num("joint_angle")?, nn("joint_every")?, nn("loop_size")?);
            let jlo = nn("joint_lead_out")?;
            let (mj, cs, lp) = (a.int("micro_joints")?, a.bool("corner_start")?, a.bool("loops")?);
            refuse_if!(mj.is_some_and(|m| m < 0), "micro_joints can't be negative");
            for &i in &t {
                let mut x = job.parts[i].tech.unwrap_or_default();
                set(&mut x.lead_in, li);
                set(&mut x.lead_out, lo);
                set(&mut x.lead_type, lead_type);
                set(&mut x.position, position.map(|p| p as u8));
                set(&mut x.corner_start, cs);
                set(&mut x.overlap, ov);
                set(&mut x.micro_joints, mj.map(|m| m as u32));
                set(&mut x.joint_width, jw);
                set(&mut x.joint_type, joint_type);
                set(&mut x.joint_lead, jl);
                set(&mut x.joint_angle, ja);
                set(&mut x.joint_every, je);
                // A gap or spacing given here is the programmer's: a gas
                // change leaves it (GS14).
                set(&mut x.joint_width_machine, jw.map(|_| None));
                set(&mut x.joint_every_machine, je.map(|_| None));
                set(&mut x.joint_lead_out, jlo.map(Some));
                set(&mut x.loops, lp);
                set(&mut x.loop_size, ls);
                set(&mut x.quality, quality);
                job.parts[i].tech = Some(x);
            }
            Ok(Outcome::msg(format!("Technology set for {}.", who(job, &t))))
        }
        "text" => {
            let t = parts_sel(&job.parts, a.get("parts"), true)?;
            match a.need_str("mode")?.as_str() {
                "add" => {
                    let txt = a.need_str("text")?;
                    refuse_if!(txt.trim().is_empty(), "the text is empty");
                    let asked = a.num("height")?;
                    let h = asked.unwrap_or(8.0).max(0.5);
                    let kind = pick(&a.str("kind").unwrap_or_else(|| "special".into()), "text kind", &[("mark", TextKind::Mark), ("special", TextKind::Special), ("note", TextKind::Note)])?;
                    // TX2: the shop's smallest marking text, or this call's.
                    let min = match a.num("min_height")? {
                        Some(m) if m >= 0.5 => m,
                        Some(m) => return Err(format!("min_height: {m} mm is under 0.5 mm")),
                        None => ctx.cfg.mark_text_min,
                    };
                    refuse_if!(kind.machined() && asked.is_some_and(|x| x < min - 1e-9), format!("A marking text {h} mm high is under the shop's smallest, {min} mm (Settings → General → Marking text): smaller letters burn shut. Nothing was added. Leave height out and it is made as tall as is clear, or ask the programmer (work-order mode=ask)."));
                    // TX3: where the print shows it, as a box on the part.
                    let area = match a.str("area") {
                        Some(spec) => {
                            let v: Vec<f64> = spec.split([',', ' ', ';']).filter(|x| !x.trim().is_empty()).map(|x| x.trim().parse::<f64>().map_err(|_| format!("area: '{spec}' is not x1,y1,x2,y2 in mm from the part's lower-left corner (as part-info gives its boxes)"))).collect::<Result<_, _>>()?;
                            let &[x1, y1, x2, y2] = &v[..] else { return Err(format!("area: '{spec}' is not x1,y1,x2,y2 in mm from the part's lower-left corner (as part-info gives its boxes)")) };
                            Some(([x1.min(x2), y1.min(y2)], [x1.max(x2), y1.max(y2)]))
                        }
                        None => None,
                    };
                    let mut placed = vec![];
                    let mut said = vec![];
                    // Every part takes it, or none does.
                    let mut parts = job.parts.clone();
                    for &i in &t {
                        if let Some((lo, hi)) = area {
                            let name = parts[i].name.clone();
                            let got = add_text_in(&mut parts[i], &txt, lo, hi, asked, kind, if kind.machined() { min } else { 0.5 }).map_err(|why| format!("'{txt}' on '{name}': {why} (Settings → General → Marking text). Nothing was added. Give a bigger area if the print allows one, shorten the text, or leave a question for the programmer (work-order mode=ask)."))?;
                            let part = &parts[i];
                            let (lo, hi) = text_box(part, part.texts.last().expect("just added"));
                            said.push(format!("on '{name}' it is {got:.1} mm high, in the middle of the area, clear of every contour"));
                            placed.push(json!({"part": i + 1, "name": name, "height": r1(got), "box": [r1(lo[0]), r1(lo[1]), r1(hi[0]), r1(hi[1])], "touches": []}));
                            continue;
                        }
                        // With no height given, a marking text is made as tall
                        // as is clear of the part's holes and lines.
                        if kind.machined() && asked.is_none() {
                            let name = parts[i].name.clone();
                            match add_text_clear(&mut parts[i], &txt, h, kind, min) {
                                Ok(got) if (got - h).abs() > 0.05 => said.push(format!("on '{name}' it was made {got:.1} mm high to fit and stay clear")),
                                Ok(_) => {}
                                Err(touches) => {
                                    return Err(format!(
                                        "'{txt}' doesn't fit along the bottom of '{name}' at the shop's smallest marking text, {min} mm (Settings → General → Marking text): it would {}. Nothing was added. Leave a question for the programmer (work-order mode=ask): they place it by hand.",
                                        if touches.is_empty() { "have to be smaller than that".to_string() } else { format!("come within 1 mm of contour(s) {}", touches.iter().map(|k| (k + 1).to_string()).collect::<Vec<_>>().join(", ")) }
                                    ));
                                }
                            }
                        } else {
                            add_text(&mut parts[i], &txt, h, kind);
                        }
                        let part = &parts[i];
                        let made = part.texts.last().expect("just added");
                        let (lo, hi) = text_box(part, made);
                        // TX1: a text that fits its part but lands on a hole or a
                        // bend line is said at once, with what it touches.
                        let touches: Vec<usize> = if kind.machined() { text_touches(part, made, 1.0).into_iter().map(|k| k + 1).collect() } else { vec![] };
                        refuse_if!(kind.machined() && made.height < min - 1e-9, format!("'{txt}' fits '{}' only {:.1} mm high, under the shop's smallest marking text, {min} mm (Settings → General → Marking text). Nothing was added. Shorten the text, or leave a question for the programmer (work-order mode=ask).", part.name, made.height));
                        if asked.is_some() && (made.height - h).abs() > 0.05 {
                            said.push(format!("on '{}' it was made {:.1} mm high to fit", part.name, made.height));
                        }
                        if !touches.is_empty() {
                            // The tallest height, in half millimetres, that is clear.
                            let fits = {
                                let mut trial = part.clone();
                                trial.texts.pop();
                                add_text_clear(&mut trial, &txt, made.height, kind, min).ok()
                            };
                            let how = match fits {
                                Some(f) => format!("delete it and add it with height={f}, which is clear (or with no height: it is then made as tall as is clear)"),
                                None => format!("no height down to the shop's smallest, {min} mm, is clear along the bottom of this part: delete it and leave a question for the programmer (work-order mode=ask)"),
                            };
                            said.push(format!("on '{}' it comes within 1 mm of contour(s) {} — a marking text must be clear of holes, marks and bend lines: {how}", part.name, touches.iter().map(|k| k.to_string()).collect::<Vec<_>>().join(", ")));
                        }
                        placed.push(json!({"part": i + 1, "name": part.name, "height": r1(made.height), "box": [r1(lo[0]), r1(lo[1]), r1(hi[0]), r1(hi[1])], "touches": touches}));
                    }
                    job.parts = parts;
                    Ok(Outcome::msg(format!("Text '{txt}' added to {} as {}.{}", who(job, &t), kind.label().to_lowercase(), if said.is_empty() { String::new() } else { format!(" Note: {}.", said.join("; ")) })).with_data(json!({"texts": placed})))
                }
                "delete" => {
                    for &i in &t {
                        job.parts[i].texts.clear();
                    }
                    Ok(Outcome::msg(format!("Texts removed from {}.", who(job, &t))))
                }
                m => Err(format!("text mode '{m}'?")),
            }
        }
        "cut-order" => {
            let s = sheet_idx(job, &a)?;
            match a.need_str("mode")?.as_str() {
                "pick" => {
                    let (Some(x), Some(y)) = (a.num("x")?, a.num("y")?) else { return Err("pick needs x and y".into()) };
                    let tol = a.num("tol")?.unwrap_or(5.0);
                    let rev = a.bool("reverse")?.unwrap_or(false);
                    let (parts, sheet) = (job.parts.clone(), job.sheets[s].clone());
                    Ok(Outcome::msg(manual_pick(&parts, &sheet, job.manual_mut(s), [x, y], tol, rev)?))
                }
                "parts" => {
                    let (parts, sheet) = (job.parts.clone(), job.sheets[s].clone());
                    let done = sheetpick::picked(&parts, &sheet, job.manual_mut(s));
                    let got = match (a.str("items"), a.points("points")?, a.points("box")?, a.num("x")?, a.num("y")?) {
                        (None, None, None, Some(x), Some(y)) => {
                            let tol = a.num("tol")?.unwrap_or(0.0);
                            if tol < 0.0 { return Err("Give a tolerance of zero or more in mm.".into()); }
                            let i = sheetpick::part_at(&parts, &sheet, [x, y], tol).ok_or(sheetpick::MISS)?;
                            sheetpick::listed(&done, &[i])
                        }
                        (Some(list), None, None, None, None) => sheetpick::listed(&done, &arrange::parse_items_in_order(&list, sheet.len())?),
                        (None, Some(path), None, None, None) if !path.is_empty() => sheetpick::sweep(&parts, &sheet, &done, &path, a.num("tol")?.unwrap_or(5.0)),
                        (None, None, Some(b), None, None) if b.len() == 2 => {
                            // SW1: a box takes what lies wholly inside it unless told to take what it touches.
                            let take = if a.bool("touching")?.unwrap_or(false) { Take::Touching } else { Take::Inside };
                            sheetpick::boxed(&parts, &sheet, &job.spec_at(s), &done, &Window::new(b[0], b[1], take))
                        }
                        _ => return Err("parts takes whole parts by one of: x and y (one copy on the sheet), items=\"3,1,2\" (placed parts in the order to cut them), points=\"x,y;x,y;…\" (a sweep: the parts it passes, in that order) or box=\"x,y;x,y\" (two corners: the parts wholly inside, or with touching=true every part it touches).".into()),
                    };
                    // One engine function for agents and the sheet's sweep and box (MM8, MM9).
                    let message = sheetpick::take(&parts, &sheet, job.manual_mut(s), &got)?;
                    let one = |v: &[usize]| v.iter().map(|k| k + 1).collect::<Vec<_>>();
                    Ok(Outcome { message, data: json!({"added": one(&got.add), "skipped": one(&got.skipped)}), changed: true, files: vec![] })
                }
                "undo" => sheetpick::undo(job.manual_mut(s)).map(Outcome::msg).ok_or_else(|| "No manual picks on this sheet.".to_string()),
                "clear" => {
                    job.manual_mut(s).clear();
                    Ok(Outcome::msg("Manual cuts cleared — the whole sheet is cut automatically."))
                }
                m => Err(format!("cut-order mode '{m}': give pick, parts, undo or clear.")),
            }
        }
        "remnant" => {
            let s = sheet_idx(job, &a)?;
            let sp = job.spec_at(s);
            let (parts, sheet) = (job.parts.clone(), job.sheets[s].clone());
            match a.need_str("mode")?.as_str() {
                "auto" => {
                    // SD2, SD6, SD7: standard drops when they're on.
                    let (lines, what) = super::drops::auto_cut(&parts, &sheet, &job.format(s), &sp, &ctx.cfg.stock, crate::units::LenUnit::Mm)?;
                    set_remnant_lines(&parts, &sheet, &sp, job.cuts_mut(s), lines)?;
                    if what.starts_with("Standard drops") {
                        return Ok(Outcome::msg(format!("{what} on sheet {}, cut last (mode=drops lists other ways to cut it).", s + 1)));
                    }
                }
                "drops" => return drops_op(&parts, &sheet, &sp, ctx, &a, job, s),
                mode => {
                    let line = match mode {
                        "exact" => cutoff::exact_edge(&sheet, &sp, a.bool("round")?.unwrap_or(true)).ok_or("No remnant worth keeping between the parts and the sheet edge.")?,
                        "line" => match (a.num("x")?, a.num("y")?) {
                            (Some(x), None) => classify_path(vec![[x, 0.0], [x, sp.h]], &sp),
                            (None, Some(y)) => classify_path(vec![[0.0, y], [sp.w, y]], &sp),
                            _ => return Err("line needs x= (vertical) or y= (horizontal)".into()),
                        },
                        m => return Err(format!("remnant mode '{m}'?")),
                    };
                    add_cut_line(&parts, &sheet, &sp, job.cuts_mut(s), line)?;
                }
            }
            let m = match remnant_info(&job.parts, &job.sheets[s], &job.format(s), job.cuts(s), crate::kerf::kerf_mm(&job.spec_at(s))) {
                Some((w, h, ar)) => format!("Remnant line added on sheet {} — remnant about {w:.0} × {h:.0} mm ({:.2} m²), cut last.", s + 1, ar / 1e6),
                None => "Cut line added — it is cut after the parts.".into(),
            };
            Ok(Outcome::msg(m))
        }
        "cut-line" => {
            let s = sheet_idx(job, &a)?;
            if let Some(k) = a.int("delete")? {
                let list = job.cuts_mut(s);
                refuse_if!(k < 1 || k as usize > list.len(), format!("sheet {} has {} cut line(s)", s + 1, list.len()));
                list.remove(k as usize - 1);
                return Ok(Outcome::msg("Cut line deleted."));
            }
            let pts = a.points("points")?.ok_or("give the path's points (or delete=N)")?;
            refuse_if!(pts.len() < 2, "a cut path needs at least 2 points");
            let sp = job.spec_at(s);
            let line = classify_path(pts, &sp);
            let kind = line.kind;
            let (parts, sheet) = (job.parts.clone(), job.sheets[s].clone());
            add_cut_line(&parts, &sheet, &sp, job.cuts_mut(s), line)?;
            Ok(Outcome::msg(if kind == CutKind::Remnant { "Remnant line added (edge to edge) — cut last." } else { "Cut line added — it is cut after the parts." }))
        }
        "verify" => {
            let ks = sheets_arg(job, &a)?;
            // Only the sheets asked about are planned.
            let plans: Vec<_> = if ks.len() == job.sheets.len() { ctx.plans.plans(job) } else { ks.iter().map(|&k| ctx.plans.plan_of(job, k)).collect() };
            let safe = match a.num("safe")? {
                Some(v) if v <= 0.0 => None,
                Some(v) => Some(v),
                None => Some(job.spec.gap),
            };
            let mut bad = 0;
            let res: Vec<Value> = ks
                .iter()
                .zip(&plans)
                .map(|(&k, plan)| {
                    let issues = verify_sheet(&job.parts, &job.sheets[k], &job.spec_at(k), plan, job.cuts(k), safe);
                    if !issues.is_empty() {
                        bad += 1;
                    }
                    json!({"sheet": k + 1, "correct": issues.is_empty(), "issues": issues.iter().map(|i| json!({"problem": crate::v44::verify_message(i.code), "detail": i.text})).collect::<Vec<_>>()})
                })
                .collect();
            Ok(Outcome::read(format!("Verify Machining: {} sheet(s) correct, {bad} incorrect.", ks.len() - bad), json!(res)))
        }
        "work-order" => super::workorderops::run(job, &a),
        "check-answers" => super::workorderops::check_answers(job, &a),
        "ready" => super::ready::run(ctx, Some(job), &a),
        "program" => {
            let s = sheet_idx(job, &a)?;
            // AG4: the machine named for this call (before the plans: its technology file).
            let on = super::CallMachine::of(ctx, a.str("machine").as_deref(), job.spec.machine)?;
            // EXP2: the same refusal as export.
            on.post.refusal().map_or(Ok(()), Err)?;
            // BV21: a ByStar Fiber sheet's cut program as it goes into its .bvc.
            let mut what = String::new();
            let text = match written_program(job, ctx, s, &on)? {
                Written::Bvc(t) => {
                    what = format!(", the cut program {}.ccp", crate::bystar::program_name(&job.name, s + 1));
                    t
                }
                Written::Lc5(set) => {
                    let mut t = format!("; BLM LC5 set {} — {} subprogram file(s)\n", set.nest, set.spf.len());
                    for (n, body) in &set.spf {
                        t.push_str(&format!("; ==== {n}\n{body}\n"));
                    }
                    t
                }
                Written::Text(t) | Written::Omax(t) => t,
            };
            // QR6: say so when parts on the sheet overlap.
            let warn = sheet_overlap_note(&job.parts, s, &job.sheets[s], &job.spec_at(s)).map_or(String::new(), |w| format!(" Warning: {w} and would be cut through each other."));
            let mut o = Outcome::read(format!("Program for sheet {}{what} ({} lines).{}{warn}", s + 1, text.lines().count(), on.note), json!(text));
            if let Some(out) = a.str("out") {
                // AG10: read here, yes; written to a folder, after the review.
                super::workorderops::review_refusal(job, "writing a program to a file").map_or(Ok(()), Err)?;
                let out = PathBuf::from(out);
                // UP7: never over a job file or a Library record, nor
                // anything this program wrote, as `render` and
                // `export-part-dxf`; in the shop folder, the trial (UP16),
                // read-only (UP21) and shop file (UP27) rules too. Checked
                // before the file is opened, so nothing is cut short.
                refuse_protected(ctx, &out)?;
                crate::shared::may_write_in(&out, &ctx.versions(), "The program")?;
                std::fs::write(&out, &text).map_err(|e| format!("Couldn't write {}: {e}", out.display()))?;
                o.files.push(out);
            }
            Ok(o)
        }
        "mark-check" => {
            let ks = sheets_arg(job, &a)?;
            let on = super::CallMachine::of(ctx, a.str("machine").as_deref(), job.spec.machine)?;
            on.post.refusal().map_or(Ok(()), Err)?;
            let MarkCheck { sheets, wrong, danger, cut, marks, never, strokes } = mark_check(job, ctx, &ks, &on).map_err(|(_, e)| e)?;
            let which = if ks.len() == 1 { format!("sheet {}", ks[0] + 1) } else { format!("{} sheets", ks.len()) };
            let read = format!("The program of {which} was read back as it would be written{}: the job has {cut} contour(s) to cut, {marks} mark(s) ({strokes} of them strokes of marking text) and {never} line(s) never machined.", on.note);
            let msg = if wrong.is_empty() {
                format!("Mark check passed. {read} No mark, bend line or uncut line has a cut along it, and every mark is made as a mark.")
            } else if danger {
                format!("MARK CHECK FAILED — the program cuts where the job says it must not. {read} {} Do not run it: tell the programmer.", wrong.join(" · "))
            } else {
                format!("Mark check: nothing that must not be cut is cut, but the program differs from the job. {read} {}", wrong.join(" · "))
            };
            Ok(Outcome::read(msg, json!({"safe": !danger, "right": wrong.is_empty(), "sheets": sheets})))
        }
        "export" => {
            // AG10: no programs reach a machine's folder before the review.
            super::workorderops::review_refusal(job, "writing the programs to the machine's folder").map_or(Ok(()), Err)?;
            refuse_if!(job.parts.is_empty() && job.sheets.is_empty() && !job.tube_parts.is_empty(), "Export writes sheet programs only. Use tube-info or tube-program for offline tube review.");
            // EXP4: several machines at once, each into its own folder.
            if a.get("machines").is_some() {
                return export_machines(ctx, job, &a);
            }
            // AG4: the machine named for this call; EXP3: into its own
            // programs folder (else the export folder) unless dir= is given.
            let named = a.str("machine");
            let k = match named.as_deref() {
                Some(w) => super::find_machine(&ctx.cfg, w)?,
                None => ctx.cfg.active_machine,
            };
            let base = a.str("dir").map(PathBuf::from).unwrap_or_else(|| super::overflow::programs_base(&ctx.cfg, k));
            trial_guard(ctx, &base, "The programs")?;
            // EXP6: with nothing nested, export removes this job's programs
            // (EXP1); the other machines' folders lose theirs too.
            if job.sheets.is_empty() && a.str("dir").is_none() {
                let gone = remove_earlier_from(ctx, job, &[]);
                return export_one(ctx, job, named.as_deref(), &base).map(|_| Outcome::msg("")).map_err(|e| format!("{e}{gone}"));
            }
            let (ex, blm, note) = export_one(ctx, job, named.as_deref(), &base)?;
            // GS16: the material, thickness and gas they're for.
            let mut msg = format!("{}{note}", export_note(&ex, &job.sheets, &job.cut_lines, &job.formats, &job.spec, &blm, crate::units::LenUnit::Mm));
            // EXP6: this job's programs left in other machines' folders go.
            if a.str("dir").is_none() {
                msg += &remove_earlier_from(ctx, job, &[ex.dir.clone()]);
            }
            // AG20: programs that aren't the whole order say so.
            msg += &super::ready::export_caution(job);
            Ok(Outcome::read(msg, Value::Null).with_files(ex.files))
        }
        "tube-size-from-part" => {
            let part = &job.tube_parts[tube::find_part(&job.tube_parts, &a.need_str("part")?)?];
            save_size(ctx, &a, Some(part))
        }
        "tube-receive" => {
            let reference = a.need_str("ref")?;
            let qty = a.qty("qty")?.ok_or("Give the number of bars.")?;
            let remnant = a.bool("remnant")?.unwrap_or(false);
            let length = a.num("length")?;
            let lot = if let Some(choice) = requested_size(ctx, &a)? {
                if a.get("part").is_some() {
                    return Err("Choose one source for this receipt, either part or size.".into());
                }
                choice.receipt(&reference, length, qty, remnant)?
            } else {
                if a.get("material").is_some() {
                    return Err("A part supplies its own material. To select a different grade, use a saved size.".into());
                }
                let part = &job.tube_parts[tube::find_part(&job.tube_parts, &a.need_str("part")?)?];
                bars::Lot::receive(part, &reference, length.ok_or("Give each bar length in mm.")?, qty, remnant)?
            };
            stock_change(barstock::Book::receive(&ctx.library_at(), lot)?)
        }
        "tube-issue" => {
            let plan = job.bar_plan.as_deref().ok_or(tubeplan::NO_PLAN)?;
            let mut measured = Vec::new();
            if let Some(v) = a.str("returns") {
                let why = "Enter measured drops by bar number and length in mm, e.g. 1:850,3:1160. Omit returns for none.";
                for pair in v.split(',') {
                    let (i, length) = pair.split_once(':').ok_or(why)?;
                    measured.push((i.trim().parse::<usize>().map_err(|_| why)?, finite(length).ok_or(why)?));
                }
            }
            stock_change(barstock::Book::issue(&ctx.library_at(), &job.name, &job.tube_parts, plan, &measured)?)
        }
        "tube-nest" => {
            let mut s = job.bar_plan.as_ref().map(|p| p.settings.clone()).unwrap_or_default();
            if a.bool("inventory")?.unwrap_or(s.inventory.is_some()) {
                refuse_if!(a.get("length").is_some() || a.get("lengths").is_some(), "Use the lengths on hand, or set inventory=false to offer unlimited bar lengths.");
                s.inventory = Some(barstock::Book::load(&ctx.library_dir)?.stock.for_order(&job.tube_parts));
            } else {
                s.inventory = None;
            }
            for (key, value) in [("length", &mut s.length), ("trim", &mut s.trim), ("tail", &mut s.tail), ("gap", &mut s.gap), ("remnant", &mut s.remnant)] {
                if let Some(v) = a.num(key)? { *value = v; }
            }
            if let Some(v) = a.bool("common")? { s.common = v; }
            if let Some(v)=a.bool("reverse")?{s.reverse=v;}
            if let Some(v) = a.str("mitres") {
                s.mitres = match v.trim().to_ascii_lowercase().as_str() {
                    "off" => bars::Mitres::Off,
                    "gap" => bars::Mitres::Gap,
                    "fit" => bars::Mitres::Fit,
                    "share" => bars::Mitres::Share,
                    _ => return Err("Choose mitres=off, gap, fit or share. Use fit for unequal planar ends.".into()),
                };
            }
            if let Some(lengths) = a.str("lengths") {
                s.lengths = if lengths.trim().is_empty() { vec![] } else {
                    lengths.split(',').map(|v| v.trim().parse::<f64>().map_err(|_| "Give additional bar lengths as 3000,4500 in mm.")).collect::<Result<_,_>>()?
                };
            }
            let plan = tubeplan::Plan::new(&job.tube_parts, s)?;
            let mut out = bars_report(&job.name, &job.tube_parts, &plan)?;
            out.changed = job.bar_plan.as_ref() != Some(&plan);
            job.bar_plan = Some(plan);
            Ok(out)
        }
        "tube-bars" => {
            let plan = job.bar_plan.as_deref().ok_or(tubeplan::NO_PLAN)?;
            plan.check(&job.tube_parts)?;
            bars_report(&job.name, &job.tube_parts, plan)
        }
        "tube-lt8" => {
            use super::tubelt8;
            let target = match (a.str("part"), int_in(&a, "bar", 1..=i32::MAX as i64, "Choose a bar number from tube-bars.")?) {
                (Some(p), None) => tubeplan::Target::Part(tube::find_part(&job.tube_parts, &p)?),
                (None, Some(b)) => tubeplan::Target::Bar(b as usize - 1),
                _ => return Err("Choose exactly one of part=1 or bar=1 for an LT8 study.".into()),
            };
            let (mut profile, grade) = lt8_profile(ctx, &a)?;
            profile.down_before = a.str("down_before").unwrap_or_default();
            let package = a.str("package_check");
            profile.check_package = match package.as_deref() {
                None => false,
                Some("report" | "require") => true,
                _ => return Err("Choose package_check=report or package_check=require.".into()),
            };
            let check = a.str("cam_check");
            profile.check_cam = match check.as_deref() {
                None => false,
                Some("report" | "require") => true,
                _ => return Err("Choose cam_check=report or cam_check=require.".into()),
            };
            let choice=a.str("playback");
            let head = head_request(&a)?;
            let mut study = tubelt8::Review::with_paths(
                &job.name, &job.tube_parts, job.bar_plan.as_deref(), target, &profile, &grade,
                a.bool("paths")?.unwrap_or(false) || choice.is_some() || head.is_some(),
            )?;
            if a.bool("settings_check")?.unwrap_or(false) {
                for p in &study.programs {
                    tubelt8::target::require_applied(Some(&p.calculated))?;
                }
            }
            if a.bool("end_check")?.unwrap_or(false) {
                study.require_end_check()?;
            }
            if a.bool("setup_check")?.unwrap_or(false) {
                study.setup.require()?;
            }
            if a.bool("move_check")?.unwrap_or(false) {
                study.motion.require()?;
            }
            if check.as_deref() == Some("require") {
                study.require_cam_check()?;
            }
            if package.as_deref() == Some("require") {
                study.require_package_check()?;
            }
            let mut message = study.summary();
            if let Some(request) = head {
                study.check_head(&request)?;
                if let Some(report) = &study.head_check {
                    message.push(' ');
                    message.push_str(&report.summary());
                }
            }
            let run=choice.as_deref().map(|t|super::tubeplay::Run::study(&study,t)).transpose()?;
            let receipt = a.get("out").is_some().then(|| study.saved_receipt());
            tube_path_out(ctx, &a, &study, message, run, receipt.as_ref())
        }
        "tube-print" => {
            let out = PathBuf::from(a.need_str("out")?);
            let selection = match a.str("bar").as_deref() {
                None | Some("all") => None,
                Some(value) => Some(value.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).ok_or("Choose bar=1 or bar=all.")?),
            };
            let paper = barpaper::Paper::parse(a.str("paper").as_deref().unwrap_or("a4"))?;
            if out.exists() {
                return Err(format!("{} already exists. Choose a new PDF filename.", out.display()));
            }
            refuse_protected(ctx, &out)?;
            crate::shared::may_write_in(&out, &ctx.versions(), "Bar plan")?;
            let report = barpaper::save(&out, &job.name, &job.tube_parts, job.bar_plan.as_deref(), selection, paper)?;
            Ok(Outcome::read(report.summary(), json!(report)).with_files(vec![out]))
        }
        "nest-report" => {
            let out = PathBuf::from(a.need_str("out")?);
            let paper = a.str("paper").map(|p| super::pdf::Paper::parse(&p)).transpose()?;
            refuse_protected(ctx, &out)?;
            crate::shared::may_write_in(&out, &ctx.versions(), "Nest report")?;
            let report = super::nestreport::save(&out, job, ctx.cfg.nesting.units, paper)?;
            // AG20: a nest that isn't the whole order says so.
            let msg = format!("{} Saved to {}.{}", report.summary(), out.display(), super::ready::report_caution(job));
            Ok(Outcome::read(msg, json!(report)).with_files(vec![out]))
        }
        "program-status" => check_program_status(ctx, job, &a),
        "tube-program" => {
            use tubeplan::Target;
            let target = match (a.str("part"), a.str("bar")) {
                (Some(p), None) => Target::Part(tube::find_part(&job.tube_parts, &p)?),
                (None, Some(b)) if b == "all" => Target::All,
                (None, Some(b)) => Target::Bar(b.parse::<usize>().ok().and_then(|i| i.checked_sub(1)).ok_or("Choose bar=1 or bar=all.")?),
                _ => return Err("Choose exactly one of part=1, bar=1 or bar=all.".into()),
            };
            let review = tubeplan::Review::make(&job.name, &job.tube_parts, job.bar_plan.as_deref(), target)?;
            review_out(ctx, &a, &review, review.summary(), Some(&review.receipt))
        }
        "tube-import-step" => {
            let grade = material_from(&a.need_str("material")?, &ctx.cfg)?;
            let name = a.str("name").unwrap_or_else(|| tube::next_name(&job.tube_parts));
            let qty = a.qty("qty")?.unwrap_or(1);
            let review = step_review(&a)?;
            let part = review.editable_part(&name, grade, qty, a.str("expect").as_deref())?;
            let i = tube::add_part(&mut job.tube_parts, part)?;
            let part = &job.tube_parts[i];
            let mut data = tube_json(part, i, false);
            data["source_sha256"] = json!(review.source_sha256);
            data["frame"] = json!(review.frame);
            data["mm_per_source_unit"] = json!(review.mm_per_source_unit);
            let message = format!("Added {qty} × {}. {}", part.name, review.summary());
            Ok(Outcome { message, data, changed: true, files: vec![] })
        }
        "tube-import-bpf" => {
            let grade = material_from(&a.need_str("material")?, &ctx.cfg)?;
            let name = a.str("name").unwrap_or_else(|| tube::next_name(&job.tube_parts));
            let qty = a.qty("qty")?.unwrap_or(1);
            let review = checked_bpf(&a, false)?;
            let finishes = a.bool("finishes")?.unwrap_or(false);
            let keep = a.bool("end_readings")?.unwrap_or(true);
            let repair = a.bool("repair")?.unwrap_or(false);
            let source = if repair { &review.programs.repair_drawing } else { &review.programs.drawing };
            if !keep && a.str("fresh_check").is_some() && source.as_ref().is_some_and(|d| !tube::readings::empty(&d.end_readings)) {
                return Err("The fresh comparison uses the measured end positions. Keep end_readings=true for this check or omit fresh_check to copy just the fitted ends.".into());
            }
            let options = tubeplan::CopySettings {
                leads: a.bool("leads")?.unwrap_or(false),
                finishes,
                repair,
                mark_heights: a.bool("mark_heights")?.unwrap_or(false),
                end_readings: keep,
            };
            let p = review.editable_part(&name, grade, qty, options)?;
            let i = tube::add_part(&mut job.tube_parts, p)?;
            let part = &job.tube_parts[i];
            let repair = if part.import_repairs.is_empty() { String::new() } else {
                format!(" Accepted {} change(s) to the round ends. Review import_repairs.",part.import_repairs.len())
            };
            let finish = if finishes {
                let count = part.features.iter().filter(|f| f.finish.is_some()).count();
                format!(" Copied finishing spans for {count} opening(s). Others keep automatic settings.")
            } else { String::new() };
            let strokes = part.features.iter().filter(|f|matches!(&f.kind, tube::Kind::Mark{heights,..} if !heights.is_empty())).count();
            let marks = if strokes == 0 { String::new() } else { format!(" Kept measured heights on {strokes} mark(s).") };
            let n = part.end_reading_counts().iter().sum::<usize>();
            let edges = if n == 0 { String::new() } else { format!(" Kept {n} measured end positions.") };
            let message = format!("Added {} × {} with {} feature(s).{repair}{finish}{marks}{edges} Estimated drawing only. Check material and dimensions before nesting. Machine settings and programs stay in the source.",part.qty,part.name,part.features.len());
            Ok(Outcome { message, data: tube_json(part, i, false), changed: true, files: vec![] })
        }
        "tube-add" => {
            let (i, msg) = tube_add(job, ctx, &a)?;
            Ok(Outcome { message: msg, data: tube_json(&job.tube_parts[i], i, false), changed: true, files: vec![] })
        }
        "tube-change" => tube_change(job, ctx, &a),
        "tube-clearance" => tube_clearance(job, &a),
        "tube-remove" => {
            let i = tube::find_part(&job.tube_parts, &a.need_str("part")?)?;
            let p = job.tube_parts.remove(i);
            Ok(Outcome::msg(format!("Removed tube part '{}' and its {} feature(s).", p.name, p.features.len())))
        }
        "tube-dxf" | "tube-import-dxf" => tube_dxf(job, &a, op.name == "tube-import-dxf"),
        "tube-label" => {
            let i=tube::find_part(&job.tube_parts,&a.need_str("part")?)?;
            let p=&mut job.tube_parts[i];
            let on=on_arg(&a)?.ok_or("Give a face for the label, or Around in degrees on a round tube.")?;
            let height=a.num("height")?.ok_or("Give the capital height in mm.")?;
            let minimum=crate::settings::mark_text_min_from(ctx.cfg.mark_text_min);
            if height<minimum {
                return Err(format!("Increase label height to at least {} mm in line with marking settings.",tube::fmt(minimum)));
            }
            let range=p.add_label(&tube::Label{
                text:a.need_str("text")?,
                height,angle:a.num("angle")?.unwrap_or(0.),
                on:feature_direction(on,a.bool("projected")?.unwrap_or(false)),
                along:a.num("along")?.ok_or("Give the label centre along the tube.")?,
                across:a.num("across")?.unwrap_or(0.),
            })?;
            let mut data=tube_json(p,i,false);
            data["strokes"]=json!({"first":range.start+1,"last":range.end,"count":range.len()});
            Ok(Outcome{message:format!("Added {} surface strokes on '{}', features {} to {}.",range.len(),p.name,range.start+1,range.end),data,changed:true,files:vec![]})
        }
        "tube-feature" => {
            let i = tube::find_part(&job.tube_parts, &a.need_str("part")?)?;
            let f = tube_feature_from(&job.tube_parts[i], &a)?;
            let k = job.tube_parts[i].add_feature(f)?;
            Ok(feature_said(&job.tube_parts[i], i, k, ":"))
        }
        "tube-split" => {
            let i = tube::find_part(&job.tube_parts, &a.need_str("part")?)?;
            let p = &mut job.tube_parts[i];
            let k = tube_feature_no(&a)?;
            let opening = p.features.get(k).ok_or("Choose an opening listed in tube-info.")?;
            let tube::On::Face(anchor) = opening.on else { return Err("Choose a flat face to split its waste.".into()) };
            let face = a.str("face").map(|v| tube::Face::parse(&v)).transpose()?.unwrap_or(anchor);
            let across = a.num("across")?.unwrap_or(if face == anchor {opening.across} else {0.});
            let gap = a.num("gap")?.unwrap_or(tube::contour::DEFAULT_GAP);
            p.split_scrap(k,face,across,gap)?;
            Ok(feature_said(p,i,k," is now"))
        }
        "tube-feature-remove" => {
            let i = tube::find_part(&job.tube_parts, &a.need_str("part")?)?;
            let k = tube_feature_no(&a)?;
            let f = tube::remove_feature(&mut job.tube_parts[i], k)?;
            Ok(Outcome::msg(format!("Took feature {} ({}) off '{}'; {} left.", k + 1, f.kind.label(), job.tube_parts[i].name, job.tube_parts[i].features.len())))
        }
        "tube-feature-change" => {
            let i = tube::find_part(&job.tube_parts, &a.need_str("part")?)?;
            let k = tube_feature_no(&a)?;
            let old = job.tube_parts[i].features.get(k).cloned().ok_or_else(|| tube::no_feature(&job.tube_parts[i]))?;
            let f = tube_feature_changed(&old, &a)?;
            job.tube_parts[i].change_feature(k, f)?;
            Ok(feature_said(&job.tube_parts[i], i, k, " is now"))
        }
        "tube-pattern" => {
            let i = tube::find_part(&job.tube_parts, &a.need_str("part")?)?;
            let k = tube_feature_no(&a)?;
            let count = |key: &str| -> Result<Option<usize>, String> {
                a.int(key)?.map(|v| usize::try_from(v).ok().filter(|n| *n > 0)
                    .ok_or_else(|| format!("Give {key} as a positive whole number, including the first position."))).transpose()
            };
            let preview = a.bool("preview")?.unwrap_or(false);
            let proposed = tube::pattern::Pattern {
                stations: count("stations")?.unwrap_or(1),
                pitch: a.num("pitch")?.unwrap_or(0.),
                positions: a.str("positions").unwrap_or_default(),
                rows: count("rows")?.unwrap_or(1),
                spacing: a.num("spacing")?.unwrap_or(0.),
                advance: a.num("advance")?.unwrap_or(0.),
                alternate: a.bool("alternate")?.unwrap_or(false),
                alternate_rows: count("alternate_rows")?,
                snake: a.bool("snake")?.unwrap_or(false),
                starts: a.str("starts").unwrap_or_default(),
                opposite: a.bool("opposite")?.unwrap_or(false),
            }.propose(&job.tube_parts[i], k)?;
            let mut data = tube_json(&proposed.part, i, false);
            data["pattern"] = json!({
                "preview":preview,"stations":proposed.stations,"placements":proposed.copies,
                "added":proposed.last-proposed.first,"with_split":proposed.with_split,
                "features":proposed.placements().map(|(n,_)|n+1).collect::<Vec<_>>(),
                "spacing_unit":if proposed.part.section.shape==tube::Shape::Round {"degrees"}else{"mm"},
            });
            let mut message = proposed.message();
            if preview {
                message = format!("Preview only · {message} · job unchanged");
            } else {
                job.tube_parts[i] = proposed.part;
            }
            Ok(Outcome { message, data, changed: !preview, files: vec![] })
        }
        "tube-order" => {
            let i = tube::find_part(&job.tube_parts, &a.need_str("part")?)?;
            let preview = a.bool("preview")?.unwrap_or(false);
            let using_lt8 = a.get("settings").is_some() || a.get("preset").is_some() || a.get("preset_revision").is_some();
            if (!using_lt8 || a.get("auto").is_none()) && (using_lt8 ||
                ["machine", "grade", "nozzle", "extension", "settings_check", "expect_settings", "controller_kerf", "lead_limit", "short", "medium", "rapid_cut", "mark_gas"].iter().any(|key| a.get(key).is_some())) {
                return Err("Give LT8 options only with auto=travel or auto=rotation, settings and grade. Omit all target options to compare drawing moves only.".into());
            }
            if let Some(mode) = a.str("auto") {
                use tube::order::Goal;
                if a.get("feature").is_some() || a.get("to").is_some() {
                    return Err("Use auto by itself, or give feature and to for a manual move. Use fixed to hold features during automatic ordering.".into());
                }
                let goal = match mode.trim().to_lowercase().as_str() {
                    "travel" => Goal::Travel,
                    "rotation" => Goal::Rotation,
                    _ => return Err("Choose auto=travel or auto=rotation.".into()),
                };
                let setup = using_lt8.then(|| -> Result<_,String> {
                    lt8_profile(ctx, &a)
                }).transpose()?;
                let plan = super::tubelt8::ordering::propose(&job.tube_parts[i], goal, &a.str("fixed").unwrap_or_default(),
                    setup.as_ref().map(|(profile,grade)| (profile,grade.as_str())))?;
                if a.bool("settings_check")?.unwrap_or(false)
                    && let Some(issue) = plan.check.as_ref().and_then(|c|c.settings_issue.as_deref()) {
                    return Err(issue.to_owned());
                }
                let mut message = plan.message();
                let proposal = plan.order;
                let changed = !preview && proposal.changed > 0;
                let mut data = tube_json(&proposal.part, i, false);
                data["order"] = json!(proposal);
                data["order"]["preview"] = json!(preview);
                data["order"]["target"] = json!(plan.check);
                if preview {
                    message = format!("Preview only · {message} · job unchanged");
                } else if changed {
                    job.tube_parts[i] = proposal.part;
                }
                Ok(Outcome { message, data, changed, files: vec![] })
            } else {
                if a.get("fixed").is_some() {
                    return Err("Give fixed with auto=travel or auto=rotation.".into());
                }
                let k = tube_feature_no(&a)?;
                let to = usize::try_from(a.need_int("to")?).ok().and_then(|n| n.checked_sub(1)).ok_or("Places in the cut order are numbered from 1.")?;
                let mut p = job.tube_parts[i].clone();
                tube::move_feature(&mut p, k, to)?;
                let order: Vec<String> = p.features.iter().enumerate().map(|(n, f)| format!("{} {}", n + 1, f.kind.label())).collect();
                let message = if preview {
                    format!("Preview only · job unchanged · '{}' · start cut, {}, separation cut.", p.name, order.join(", "))
                } else {
                    format!("'{}' is cut in this order now: start cut, {}, separation cut.", p.name, order.join(", "))
                };
                let data = tube_json(&p, i, false);
                let changed = !preview && k != to;
                if changed { job.tube_parts[i] = p; }
                Ok(Outcome { message, data, changed, files: vec![] })
            }
        }
        "tube-end" | "tube-end-step" => {
            let i = tube::find_part(&job.tube_parts, &a.need_str("part")?)?;
            let which = a.need_str("end")?;
            let sides: &[bool] = match which.as_str() {
                "left" => &[false],
                "right" => &[true],
                "both" => &[false, true],
                o => return Err(format!("end= is left (the start cut), right (the separation cut) or both; '{o}' isn't one of them.")),
            };
            if op.name=="tube-end-step" {
                let p=&mut job.tube_parts[i];
                tube_end_step(p,&a,sides)?;
                let mut msg=format!("'{}' · Left end {} · Right end {}",p.name,p.ends[0].label_on(&p.section),p.ends[1].label_on(&p.section));
                for error in tube::problems(p).into_iter().filter(|v|v.rule=="TU7"){
                    msg.push_str(&format!(" {}",error.text));
                }
                return Ok(Outcome{message:msg,data:tube_json(p,i,false),changed:true,files:vec![]});
            }
            let square = a.bool("square")?.unwrap_or(false);
            let (top, side, bevel) = (a.num("top")?, a.num("side")?, a.num("bevel")?);
            let radial=a.bool("radial")?;
            let start_at=a.num("start_at")?;
            let start_setback=a.num("start_setback")?;
            let corner_run=a.num("corner_run")?;
            let auto=a.bool("auto_start")?.unwrap_or(false);
            refuse_if!(auto && (start_at.is_some() || start_setback.is_some()),"Set start_at in mm or clear it with auto_start=true.");
            let selected = a.str("cope");
            let profile = a.str("profile");
            let (setback,land,chamfer) = (a.num("setback")?, a.num("land")?, a.num("chamfer")?);
            let dims = setback.is_some() || land.is_some() || chamfer.is_some();
            let tip = a.num("tip_radius")?;
            let angles = top.is_some() || side.is_some() || bevel.is_some() || radial.is_some() || tip.is_some();
            if a.bool("clear_readings")?.unwrap_or(false) {
                refuse_if!(angles || square || dims || selected.is_some() || profile.is_some() || auto || start_at.is_some()
                    || start_setback.is_some() || corner_run.is_some(),
                    "Use clear_readings=true alone. Changing an end already drops its readings.");
                let part = &mut job.tube_parts[i];
                let n = part.clear_end_readings(sides);
                refuse_if!(n == 0, "No readings on the selected end. Check end_reading_counts in tube-info.");
                let message = format!("Cleared {n} measured end positions. The end shape is unchanged.");
                return Ok(Outcome { message, data:tube_json(part,i,false), changed:true, files:vec![] });
            }
            refuse_if!(profile.is_some() && (angles || dims || selected.is_some() || square), "Give profile= alone to replace the end. Use square=true alone to clear it.");
            refuse_if!(square && (angles || dims || selected.is_some()), "Give square=true alone to clear the end, or give angles or a cope without it.");
            refuse_if!(!square && !angles && selected.is_none() && !dims && profile.is_none() && start_at.is_none() && start_setback.is_none() && corner_run.is_none() && !auto, "Say how to cut the end. Give angles, a leg cope and setback, a measured profile, a start distance, a corner run or square=true.");
            refuse_if!(dims && selected.is_none(), "Choose the free leg with cope= and give its setback in mm.");
            refuse_if!(!dims && selected.is_some(), "Give a setback, land or chamfer in mm for the selected cope.");
            let p = &mut job.tube_parts[i];
            let profile = profile.map(|path| tube::profile::EndProfile::parse(&p.section, &path)).transpose()?;
            let mut ends = p.ends.clone();
            for &right in sides {
                let e = &mut ends[usize::from(right)];
                if let Some(profile) = &profile {
                    *e = tube::EndCut { start_at_mm: e.start_at_mm, start_setback_mm: e.start_setback_mm, ..profile.clone() };
                }
                if square {
                    *e = tube::EndCut::default();
                }
                if auto || start_at.is_some() || start_setback.is_some() {
                    e.start_setback_mm=start_setback;
                }
                e.start_at_mm = if auto { None } else { start_at.or(e.start_at_mm) };
                if let Some(d)=corner_run {e.corner_run_mm=(d!=0.).then_some(d);}
                e.top = top.unwrap_or(e.top);
                e.side = side.unwrap_or(e.side);
                e.bevel = bevel.unwrap_or(e.bevel);
                e.radial = radial.unwrap_or(e.radial);
                if let Some(r) = tip { e.tip_radius = (r != 0.).then_some(r); }
                match selected.as_deref() {
                    Some("both") => {
                        let legs = p.section.free_legs().filter(|_| p.section.shape.faces().len()==3)
                            .ok_or("Choose a U or C channel for two flange copes. On an angle, choose one free leg.")?;
                        for leg in legs { e.set_cope(&p.section,leg,setback,land,chamfer)?; }
                    }
                    Some(leg) => e.set_cope(&p.section,tube::Face::parse(leg)?,setback,land,chamfer)?,
                    None => {}
                }
            }
            p.set_ends(ends)?;
            let p = &job.tube_parts[i];
            let said: Vec<String> = sides.iter().map(|&r| format!("the {} end is {}", if r { "right" } else { "left" }, p.ends[usize::from(r)].label_on(&p.section).to_lowercase())).collect();
            let mut m = format!("'{}': {}; {} mm long at the long points, {} mm at its shortest.", p.name, said.join(", "), tube::fmt(p.length), tube::fmt(r1(tube::shortest(p))));
            let probs: Vec<String> = tube::problems(p).into_iter().filter(|x| x.rule == "TU7").map(|x| x.text).collect();
            if !probs.is_empty() {
                m += &format!(" Problem: {}", probs.join(" "));
            }
            Ok(Outcome { message: m, data: tube_json(p, i, false), changed: true, files: vec![] })
        }
        "tube-section" => {
            let i = tube::find_part(&job.tube_parts, &a.need_str("part")?)?;
            let review = tube::stock::Review::new(&job.tube_parts[i]);
            tube_review_out(ctx, &a, &review, review.summary())
        }
        "tube-info" => {
            let points = a.bool("points")?.unwrap_or(false);
            let only = match a.str("part") {
                Some(k) => Some(tube::find_part(&job.tube_parts, &k)?),
                None => None,
            };
            let suggest = a.bool("suggest_weld")?.unwrap_or(false);
            let require_walls = a.bool("end_walls")?.unwrap_or(false);
            let list: Vec<Value> = job.tube_parts.iter().enumerate().filter(|(i, _)| only.is_none_or(|o| o == *i)).map(|(i, p)| {
                let mut data = tube_json(p, i, points);
                if suggest {
                    match p.suggest_weld(0.) {
                        Ok(report) => data["suggested_weld"] = json!(report),
                        Err(reason) => data["weld_suggestion_error"] = json!(reason),
                    }
                }
                data
            }).collect();
            let mut wall_problems = 0;
            for part in &list {
                for end in part["ends"].as_array().into_iter().flatten() {
                    if let Some(issue) = end["tilted_wall"]["issue"].as_str() {
                        if require_walls {
                            return Err(format!("Part {}. {issue} Run tube-info with points=true and omit end_walls for details.", part["number"]));
                        }
                        wall_problems += 1;
                    }
                }
            }
            let problems: usize = list.iter().map(|v| v["problems"].as_array().map_or(0, Vec::len)).sum::<usize>() + wall_problems;
            let m = match only {
                Some(i) => {
                    let p = &job.tube_parts[i];
                    format!("Tube part {} '{}': {} {}, {} mm long × {}, {} feature(s), {} problem(s).", i + 1, p.name, p.section.shape.name().to_lowercase(), p.section.dimensions(), tube::fmt(p.length), p.qty, p.features.len(), problems)
                }
                None => format!("{} tube part(s), {} problem(s).", job.tube_parts.len(), problems),
            };
            Ok(Outcome::read(m, json!({ "tube_parts": list, "end_wall_issues": wall_problems })))
        }
        n => Err(format!("{n} is not built into the engine")),
    }
}

fn check_program_status(ctx: &Ctx, job: &JobFile, a: &Args) -> Result<Outcome, String> {
    use super::programstatus;
    let files = match a.get("reviews") {
        None => vec![],
        Some(Value::Array(list)) => list
            .iter()
            .map(|v| v.as_str().map(PathBuf::from).ok_or("Choose review filenames in a list."))
            .collect::<Result<Vec<_>, _>>()?,
        Some(Value::String(s)) => s.split(';').map(|v| PathBuf::from(v.trim())).collect(),
        _ => return Err("Choose review files. Separate the filenames with semicolons.".into()),
    };
    if files.iter().any(|p| p.as_os_str().is_empty()) {
        return Err("An empty review filename was given. Choose the saved JSON files.".into());
    }
    let target = if a.get("settings").is_some() || a.get("preset").is_some() || a.get("preset_revision").is_some() {
        let (mut profile, grade) = lt8_profile(ctx, a)?;
        profile.down_before = a.str("down_before").unwrap_or_default();
        profile.check_travel()?;
        Some(profile.review_target(&grade)?)
    } else {
        if [
            "machine",
            "grade",
            "expect_settings",
            "nozzle",
            "extension",
            "controller_kerf",
            "lead_limit",
            "short",
            "medium",
            "rapid_cut",
            "mark_gas",
            "down_before",
        ]
        .iter()
        .any(|k| a.get(k).is_some())
        {
            return Err("Choose settings and grade to check the LT8 target and process choices.".into());
        }
        None
    };
    let dir = a.str("dir").map(PathBuf::from);
    if dir.as_ref().is_some_and(|d| d.as_os_str().is_empty()) {
        return Err("Choose the base directory used by export.".into());
    }
    let setup = dir.as_deref().map(|base| programstatus::SheetSetup {
        base,
        library: &ctx.library_dir,
        post: &ctx.post,
        blm: &ctx.blm,
        stock: &ctx.cfg.stock,
    });
    let report = programstatus::inspect(job, &files, target, setup)?;
    if let Some(require) = a.str("require") {
        report.require(&require)?
    }
    Ok(Outcome::read(report.summary(), json!(report)))
}

// TU429. The same ordered events are available in the saved JSON.
fn tube_path_out(
    ctx: &Ctx,
    a: &Args,
    review: &impl serde::Serialize,
    mut message: String,
    run: Option<super::tubeplay::Run>,
    receipt: Option<&super::programstatus::Receipt>,
) -> Result<Outcome, String> {
    let Some(playback) = run else { return review_out(ctx, a, review, message, receipt) };
    #[derive(serde::Serialize)]
    struct Played<'a, T> {
        #[serde(flatten)]
        review: &'a T,
        playback: super::tubeplay::Run,
    }
    message.push(' ');
    message.push_str(&playback.summary());
    review_out(ctx, a, &Played { review, playback }, message, receipt)
}

fn tube_review_out(ctx: &Ctx, a: &Args, review: &impl serde::Serialize, message: String) -> Result<Outcome, String> {
    review_out(ctx, a, review, message, None)
}

fn review_out(ctx: &Ctx, a: &Args, review: &impl serde::Serialize, message: String, receipt: Option<&super::programstatus::Receipt>) -> Result<Outcome, String> {
    if let Some(out) = a.str("out").map(PathBuf::from) {
        // A previous review may itself have a Nestpro format stamp.
        // Report the actual conflict before the general Library check.
        if out.exists() {
            return Err(format!("{} already exists. Choose a new review filename.", out.display()));
        }
        refuse_protected(ctx, &out)?;
        crate::shared::may_write_in(&out, &ctx.versions(), "Tube review")?;
        tubeplan::save_with(&out, review, receipt)?;
        Ok(Outcome::read(message, Value::Null).with_files(vec![out]))
    } else {
        Ok(Outcome::read(message, serde_json::to_value(review).map_err(|e| e.to_string())?))
    }
}

// Stock writes have their own signed history. Keep the job and its undo stack intact.
fn stock_change(book: barstock::Book) -> Result<Outcome,String> {
    let record = book.history.last().ok_or("Missing the stock change. Refresh with tube-stock.")?;
    Ok(Outcome::read(record.summary(), json!({"revision":book.stock.revision, "record":record, "number":book.history.len()})))
}

fn bars_report(job: &str, parts: &[tube::TubePart], plan: &tubeplan::Plan) -> Result<Outcome, String> {
    let revision = plan.revision(job, parts)?;
    let bars: Vec<_> = plan.bars.iter().enumerate().map(|(i, b)| -> Result<Value, String> {
        let pieces: Vec<_> = b.pieces.iter().map(|p| json!({
            "part": p.part + 1, "name": parts[p.part].name, "start": p.start, "end": p.end, "shared": p.shared, "gain": p.gain, "reversed":p.reversed
        })).collect();
        let first = &parts[b.pieces[0].part];
        Ok(json!({"bar": i+1, "program_name":tubeplan::bar_name(job, i+1), "stock_ref":b.stock_ref, "length": b.length, "used": b.used, "gain": b.gain(), "occupied": b.occupied(), "leftover": b.leftover, "keep": b.keep, "pieces": pieces,
            "weld_position": b.weld_position(parts)?,
            "section": first.section, "material": material::name_or(first.material, &first.material_name)}))
    }).collect::<Result<_, _>>()?;
    let pieces = plan.bars.iter().map(|b| b.pieces.len()).sum::<usize>();
    let keep = plan.bars.iter().filter(|b| b.keep).count();
    let note = if plan.settings.inventory.is_some() {
        " Planned from a stock snapshot. Check tube-stock for current counts."
    } else {
        ""
    };
    let gain = plan.bars.iter().map(bars::Bar::gain).sum::<f64>();
    let reversed = plan.bars.iter().flat_map(|b| &b.pieces).filter(|p| p.reversed).count();
    let mut excluded = Vec::new();
    if plan.settings.reverse {
        for (i, part) in parts.iter().enumerate().filter(|(_, p)| p.qty > 0) {
            if let Some(why) = bars::reverse_restriction(part) {
                excluded.push(json!({"part":i+1,"name":part.name,"reason":why}));
            }
        }
    }
    let mut saved =
        if gain > 0. { format!(" {} mm saved at nested mitres.", tube::fmt(gain)) } else { String::new() };
    if reversed > 0 {
        saved.push_str(&format!(" {reversed} turned end for end."));
    }
    if !excluded.is_empty() {
        saved.push_str(&format!(" {} design(s) fixed. See reverse_exclusions.", excluded.len()));
    }
    Ok(Outcome::read(
        format!("{pieces} tube pieces on {} bar(s). {keep} remnant(s) worth keeping.{saved}{note}", bars.len()),
        json!({"plan_sha256": revision, "settings": plan.settings, "bars": bars, "gain": gain, "reversed":reversed, "reverse_exclusions":excluded}),
    ))
}

fn step_review(a: &Args) -> Result<super::tubestep::Review, String> {
    let shape = a.str("section").map(|s| tube::Shape::parse(&s)).transpose()?;
    super::tubestep::Source::read(Path::new(&a.need_str("file")?))?.review(shape)
}

fn tube_clearance(job: &mut JobFile, a: &Args) -> Result<Outcome, String> {
    let i = tube::find_part(&job.tube_parts, &a.need_str("part")?)?;
    let part = &mut job.tube_parts[i];
    let mut draft = part.clone();
    let mut messages = Vec::new();
    if let Some(limit) = a.num("min_web")? {
        draft.set_min_web(limit)?;
        messages.push(match draft.min_web {
            Some(v) => format!("Minimum web on '{}' is {v} mm.", part.name),
            None => format!("Cleared the minimum web on '{}'.", part.name),
        });
    }
    let mode = a.str("weld").map(|s| s.trim().to_ascii_lowercase());
    let angle = a.num("weld_around")?;
    let across = a.num("weld_across")?;
    let distance = a.num("weld_clearance")?;
    if mode.is_some() || angle.is_some() || across.is_some() || distance.is_some() {
        let gap = distance.or(part.weld.map(|w|w.clearance_mm)).unwrap_or(0.);
        draft.weld = match mode.as_deref() {
            Some("off") => {
                if angle.is_some() || across.is_some() || distance.is_some() {
                    return Err("To clear the weld, give weld=off without a location or clearance.".into());
                }
                None
            }
            Some("auto") => {
                if angle.is_some() || across.is_some() {
                    return Err("Leave weld_around and weld_across out to find the clearest position.".into());
                }
                Some(part.suggest_weld(gap)?.position)
            }
            requested => {
                let on = match requested {
                    Some("round") => tube::On::Around(angle.ok_or("Give weld_around in degrees with weld=round.")?),
                    Some(face) => tube::On::Face(tube::Face::parse(face)?),
                    None => part.weld.map(|w|w.on).ok_or("Choose weld=auto, round or a box face first.")?,
                };
                let (on,offset) = match on {
                    tube::On::Around(a) if across.is_none() => (tube::On::Around(angle.unwrap_or(a)),0.),
                    tube::On::Face(_) if angle.is_none() => {
                        let old = part.weld.filter(|w|w.on==on).map(|w|w.across);
                        (on,across.or(old).unwrap_or(0.))
                    }
                    _ => return Err("Use weld_around only on round tube and weld_across only on a box face.".into()),
                };
                Some(tube::Weld::new(&part.section,on,offset,gap)?)
            }
        };
        messages.push(match draft.weld {
            Some(w) => format!("Weld on '{}' at {}. Verify the stock orientation at setup.", part.name,w.label()),
            None => format!("Cleared the weld position on '{}'.", part.name),
        });
    }
    if messages.is_empty() {
        return Err("Give min_web in mm or choose a weld position. Use tube-info to measure without editing.".into());
    }
    let data = tube_json(&draft,i,false);
    if let Some(v) = data["web_error"].as_str() {
        messages.push(v.into());
    } else if let Some(count) = data["web"]["below_minimum"].as_u64() && count > 0 {
        messages.push(format!("Review {count} short web(s) before programming."));
    }
    if let Some(v) = data["weld_error"].as_str() {
        messages.push(v.into());
    } else if let Some(hits) = data["weld_check"]["conflicts"].as_array() && !hits.is_empty() {
        messages.push(format!("Review {} feature(s) near the weld.", hits.len()));
    }
    let changed = draft != *part;
    *part = draft;
    Ok(Outcome { message: messages.join(" "), data, changed, files: vec![] })
}

// TU931–933. All size selections pass through the same catalogue check.
fn requested_size(ctx: &Ctx, a: &Args) -> Result<Option<tubesizes::Choice>, String> {
    let Some(name) = a.str("size") else {
        if a.get("size_revision").is_some() {
            return Err("Give size with size_revision.".into());
        }
        return Ok(None);
    };
    if let Some(k) =
        ["section", "diameter", "side", "width", "height", "wall", "corner", "root", "toe", "default_radii"]
            .into_iter()
            .find(|k| a.get(k).is_some())
    {
        return Err(format!("Size {name} already sets {k}. Choose size alone or enter the section explicitly."));
    }
    let grade = a.str("material").map(|v| material_from(&v, &ctx.cfg)).transpose()?;
    tubesizes::Size::lookup(&ctx.library_dir, &name, a.str("size_revision").as_deref(), grade).map(Some)
}

fn sizes_info(book: &tubesizes::Book, a: &Args) -> Result<Outcome, String> {
    let rows =
        if let Some(name) = a.str("size") { vec![book.get(&name)?] } else { book.entries.iter().collect::<Vec<_>>() };
    let mut data = Vec::new();
    for row in rows {
        let mut value = json!(row);
        value["label"] = json!(row.section.label());
        match row.available() {
            Err(e) => value["error"] = json!(e),
            Ok(ids) => {
                value["available"] =
                    json!(ids.into_iter().map(|id| json!({"id":id,"name":material::name(id)})).collect::<Vec<_>>())
            }
        }
        data.push(value);
    }
    Ok(Outcome::read(
        format!("{} saved tube sizes. The first material is the default for a new part.", data.len()),
        json!({"revision":book.revision,"saved":book.saved,"sizes":data}),
    ))
}

fn save_size(ctx: &Ctx, a: &Args, part: Option<&tube::TubePart>) -> Result<Outcome, String> {
    let (section, grade, weld) = if let Some(p) = part {
        (p.section.clone(), p.material, p.weld)
    } else {
        let section = tube_section(a, None)?;
        let around = a.num("weld_around")?;
        let across = a.num("weld_across")?;
        let distance = a.num("weld_clearance")?;
        let weld = match a.str("weld").as_deref() {
            None if around.is_none() && across.is_none() && distance.is_none() => None,
            None => return Err("Give a weld face or weld=round with the weld position.".into()),
            Some("round") if across.is_none() => Some(tube::Weld::new(
                &section,
                tube::On::Around(around.ok_or("Give weld_around in degrees for round tube.")?),
                0.,
                distance.unwrap_or(0.),
            )?),
            Some(face) if face != "round" && around.is_none() => Some(tube::Weld::new(
                &section,
                tube::On::Face(tube::Face::parse(face)?),
                across.unwrap_or(0.),
                distance.unwrap_or(0.),
            )?),
            _ => return Err("Use weld_across on a flat or weld_around on round tube.".into()),
        };
        (section, material_from(&a.need_str("material")?, &ctx.cfg)?, weld)
    };
    let mut materials = vec![grade];
    if let Some(more) = a.str("also_materials") {
        for value in more.split(';') {
            if value.trim().is_empty() {
                return Err("Give another material after each separator or omit also_materials.".into());
            }
            materials.push(material_from(value.trim(), &ctx.cfg)?);
        }
    }
    let size = tubesizes::Size::new(&a.need_str("size")?, section, &materials, weld, a.num("bar_length")?)?;
    let book = tubesizes::Book::save(&ctx.library_at(), size.clone(), a.str("replace").as_deref())?;
    Ok(Outcome::read(
        format!("Saved {} · {}. Use size with tube-add, tube-change or tube-receive.", size.name, size.section.label()),
        json!({"revision":book.revision,"saved":book.saved,"size":size}),
    ))
}

fn tube_section(a: &Args, base: Option<&tube::Section>) -> Result<tube::Section, String> {
    let shape = match a.str("section") {
        Some(text) => tube::Shape::parse(&text)?,
        None => base.ok_or("Give the section shape.")?.shape,
    };
    let (d, side, w, h) = (a.num("diameter")?, a.num("side")?, a.num("width")?, a.num("height")?);
    let w = w.or_else(|| base.map(|s| s.width));
    let width = match shape {
        tube::Shape::Round => d.or(w).ok_or("A round tube needs its outside diameter (diameter=…).")?,
        tube::Shape::Square => side.or(w).ok_or("A square tube needs its outside side (side=…).")?,
        _ => w.ok_or_else(|| format!("{} needs outside width and height (width=… height=…).", shape.name()))?,
    };
    // A size that disagrees with the one used is refused, not dropped.
    let given = [("diameter", d), ("side", side), ("width", a.num("width")?), ("height", h)];
    match shape {
        _ if !matches!(shape, tube::Shape::Round | tube::Shape::Square) && (d.is_some() || side.is_some()) => {
            return Err(format!("{} takes width= and height=. Leave diameter and side out.", shape.name()));
        }
        tube::Shape::Round | tube::Shape::Square => {
            // The argument the size was taken from.
            let used = match (shape, d.is_some(), side.is_some()) {
                (tube::Shape::Round, true, _) | (tube::Shape::Square, _, true) => {
                    if shape == tube::Shape::Round {
                        "diameter"
                    } else {
                        "side"
                    }
                }
                _ => "width",
            };
            if let Some((k, v)) =
                given.iter().filter_map(|(k, v)| v.map(|v| (*k, v))).find(|(_, v)| (v - width).abs() > 1e-9)
            {
                return Err(format!(
                    "A {} has one size: {used}={width} and {k}={v} differ. Give {used}= alone, or section=rectangular for two sizes.",
                    shape.name().to_lowercase()
                ));
            }
        }
        _ => {}
    }
    let h = h.or_else(|| base.map(|s| s.height));
    let wall = a.num("wall")?.or_else(|| base.map(|s| s.wall)).ok_or("'wall' is needed")?;
    let reset = a.bool("default_radii")?.unwrap_or(false);
    let radii = base.filter(|s| !reset && shape.shares_radii_with(s.shape));
    tube::Section::with_radii(
        shape,
        width,
        h,
        wall,
        a.num("corner")?.or_else(|| radii.and_then(|s| s.corner)),
        a.num("root")?.or_else(|| radii.and_then(|s| s.root)),
        a.num("toe")?.or_else(|| radii.and_then(|s| s.toe)),
    )?.with_square_toe(base.and_then(|s| s.square_toe))
}

fn tube_change(job: &mut JobFile, ctx: &Ctx, a: &Args) -> Result<Outcome, String> {
    let parts = &mut job.tube_parts;
    let i = tube::find_part(parts, &a.need_str("part")?)?;
    let old = &parts[i];
    let copy = a.bool("copy")?.unwrap_or(false);
    let size = requested_size(ctx, a)?;
    let turn = if a.bool("roll")?.unwrap_or(false) {
        let shape = match &size {
            Some(v) => v.size.section.shape,
            None => tube::Shape::parse(&a.need_str("section")?)?,
        };
        Some(tube::Roll::new(old.section.shape, shape)?)
    } else {
        None
    };
    let reverse = a.bool("reverse")?.unwrap_or(false);
    let base = if reverse { old.section.reversed() } else { old.section.clone() };
    let turned = if let Some(r) = turn { r.section(&base)? } else { base };
    let draft = tube::Revision {
        name: a.str("name").unwrap_or_else(|| if copy { tube::copy_name(parts, &old.name) } else { old.name.clone() }),
        material: match a.str("material") {
            Some(m) => {
                let id = material_from(&m, &ctx.cfg)?;
                Some((id, material::stored_name(id, "")))
            }
            None => None,
        },
        section: match &size {
            Some(v) => v.size.section.clone(),
            None => tube_section(a, Some(&turned))?,
        },
        reverse,
        roll: turn.is_some(),
        length: a.num("length")?.unwrap_or(old.length),
        qty: a.qty("qty")?.unwrap_or(old.qty),
        copy,
        from_right: a.bool("from_right")?.unwrap_or(false),
    };
    let before = old.clone();
    let j = match size {
        Some(choice) => choice.revise(parts, i, draft)?,
        None => tube::revise_part(parts, i, draft)?,
    };
    let p = &parts[j];
    let changed = copy || before != *p;
    let verb = if copy {
        "Copied"
    } else if changed {
        "Changed"
    } else {
        "Kept"
    };
    let reason = job.bar_plan.as_ref().and_then(|plan| plan.check(parts).err());
    let mut message = format!(
        "{verb} tube part {} '{}'. {} mm × {}. Kept {} feature(s) in order.",
        j + 1,
        p.name,
        tube::fmt(p.length),
        p.qty,
        p.features.len()
    );
    if let Some(note) = &reason {
        message.push_str(&format!(" Nest bars again. {note}"));
    }
    let mut data = tube_json(p, j, false);
    if turn.is_some() {
        message.push_str(&format!(
            " Turned {} with its cuts to {}.",
            before.section.shape.name(),
            p.section.shape.name()
        ));
    }
    if reverse {
        message.push_str(" Turned end for end.");
        data["reversed"] = json!(true);
    }
    if (turn.is_some() || reverse) && before.section.shape != tube::Shape::Round {
        let shape = before.section.shape;
        let faces = shape
            .faces()
            .iter()
            .copied()
            .map(|from| {
                let f = if reverse { shape.reverse_face(from) } else { from };
                let to = turn.and_then(|r| r.faces().find(|(q, _)| *q == f)).map_or(f, |(_, t)| t);
                (from.key(), to.key())
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        data["turned_faces"] = json!(faces);
    }
    data["layout_needs_nesting"] = json!(reason.is_some());
    data["layout_issue"] = json!(reason);
    Ok(Outcome { message, data, changed, files: vec![] })
}

/// `tube-add`: the part made from the arguments and added to the job (its
/// place, from 0, and what to say).
fn tube_add(job: &mut JobFile, ctx: &Ctx, a: &Args) -> Result<(usize, String), String> {
    let name = a.str("name").unwrap_or_else(|| tube::next_name(&job.tube_parts));
    let qty = a.qty("qty")?.unwrap_or(1);
    let length = a.num("length")?.ok_or("'length' is needed")?;
    let part = if let Some(choice) = requested_size(ctx, a)? {
        choice.part(&name, length, qty)?
    } else {
        let section = tube_section(a, None)?;
        let material = match a.str("material") {
            Some(m) => material_from(&m, &ctx.cfg)?,
            None => job.spec.material,
        };
        tube::TubePart::new(&name, material, &super::material::stored_name(material, ""), section, length, qty)?
    };
    let i = tube::add_part(&mut job.tube_parts, part)?;
    let p = &job.tube_parts[i];
    let corner = match (p.section.shape, p.section.corner) {
        (tube::Shape::Round, _) => String::new(),
        (shape, _) if shape.is_open() => String::new(),
        (_, Some(_)) => String::new(),
        (_, None) => format!(", corners R{} (2 × the wall)", tube::fmt(p.section.corner_radius())),
    };
    Ok((
        i,
        format!(
            "Tube part {} '{}': {} {}{corner}, {} mm long × {}, {}. Put features on it with tube-feature.",
            i + 1,
            p.name,
            p.section.shape.name().to_lowercase(),
            p.section.dimensions(),
            tube::fmt(p.length),
            p.qty,
            super::material::name_or(p.material, "?")
        ),
    ))
}

/// `tube-feature`'s feature from its arguments, placed the way the part's
/// section takes (the face or the angle round it).
fn tube_end_step(p: &mut tube::TubePart, a: &Args, sides: &[bool]) -> Result<(), String> {
    use tube::{EndStep, MAX_STEPS, StepKind};
    let index =
        int_in(a, "step", 1..=MAX_STEPS as i64, "Choose a step from 1 to 4 in tube-info.")?.map(|v| v as usize - 1);
    let remove = a.bool("remove")?.unwrap_or(false);
    let face = a.str("face").map(|v| tube::Face::parse(&v)).transpose()?;
    let kind = match a.str("kind").as_deref() {
        None => None,
        Some("tongue") => Some(StepKind::Tongue),
        Some("notch") => Some(StepKind::Notch),
        _ => return Err("Choose kind=tongue or kind=notch.".into()),
    };
    let (across, width, depth) = (a.num("across")?, a.num("width")?, a.num("depth")?);
    let round = p.section.shape == tube::Shape::Round;
    let around = a.num("around")?;
    if round && (face.is_some() || across.is_some()) {
        return Err("For a round step use around in degrees. Leave face and across out.".into());
    }
    if !round && around.is_some() {
        return Err("Use face and across for a step on a box tube. Around is for round tube.".into());
    }
    let edits =
        around.is_some() || face.is_some() || kind.is_some() || across.is_some() || width.is_some() || depth.is_some();
    if remove && (index.is_none() || edits) {
        return Err("To remove a step give its step number and remove=true without edits.".into());
    }
    if !remove && !edits {
        return Err("Give kind, face, width and depth to add a step, or choose an existing step to change.".into());
    }
    let mut ends = p.ends.clone();
    for &right in sides {
        let e = &mut ends[usize::from(right)];
        let k = index.unwrap_or(e.step_count());
        if index.is_some() && k >= e.step_count() {
            return Err(format!(
                "No step {} at the {} end. Omit step to add a new one.",
                k + 1,
                if right { "right" } else { "left" }
            ));
        }
        let old = e.steps.get(k).copied().flatten();
        let value = if remove {
            None
        } else if index.is_none()
            && around.is_none()
            && face.is_none()
            && across.is_none()
            && width.is_none()
            && depth.is_none()
        {
            let kind = kind.ok_or("Choose tongue or notch.")?;
            Some(e.next_step(&p.section,p.length,kind).ok_or("No room for this step at a default position. Start on a square end of a closed tube. Give a position, width and depth.")?)
        } else {
            let mut value = EndStep {
                face: if round {
                    if old.is_none() && around.is_none() {
                        return Err("Use around in degrees for the centre of the round step.".into());
                    }
                    old.map_or(tube::Face::Top, |s| s.face)
                } else {
                    face.or(old.map(|s| s.face)).ok_or("Choose a face for the step.")?
                },
                kind: kind.or(old.map(|s| s.kind)).ok_or("Choose kind=tongue or kind=notch.")?,
                across: across.or(old.map(|s| s.across)).unwrap_or(0.),
                width: width.or(old.map(|s| s.width)).ok_or("Give the step width across the wall in mm.")?,
                depth: depth.or(old.map(|s| s.depth)).ok_or("Give the step depth along the part in mm.")?,
            };
            if let Some(a) = around {
                value.set_around(&p.section, a);
            }
            Some(value)
        };
        e.set_step(&p.section, k, value)?;
    }
    p.set_ends(ends)
}

fn tube_tabs(a: &Args, old: Option<tube::Tabs>) -> Result<Option<tube::Tabs>, String> {
    let count = a.int("tabs")?;
    let width = a.num("tab_width")?;
    let position = a.num("tab_at")?;
    let optional = a.bool("optional_tabs")?;
    let list = a.str("tab_positions");
    if count.is_none() && width.is_none() && position.is_none() && optional.is_none() && list.is_none() {
        return Ok(old);
    }
    if count == Some(0) {
        refuse_if!(
            width.is_some() || position.is_some() || optional.is_some() || list.is_some(),
            "To remove the tabs, give tabs=0 without tab settings."
        );
        return Ok(None);
    }
    refuse_if!(
        list.is_some() && position.is_some(),
        "Use tab_positions for individual tabs or tab_at for equal spacing."
    );
    let previous = old.as_ref();
    let positions = list.as_deref().map(tube::Tabs::centres).transpose()?;
    let n = count
        .or_else(|| positions.as_ref().map(|v| v.len() as i64))
        .or_else(|| previous.map(|v| i64::from(v.count)))
        .ok_or("Give tabs=… or individual tab_positions=…")?;
    let count = u8::try_from(n).map_err(|_| format!("Give tabs from 0 to {}.", tube::MAX_TABS))?;
    let width = width.or_else(|| previous.map(|v| v.width)).ok_or("Give tab_width in mm when adding tabs.")?;
    let optional = optional.or_else(|| previous.map(|v| v.optional)).unwrap_or(false);
    let first = position.or_else(|| previous.map(|v| v.position)).unwrap_or(50.0);
    let positions = if position.is_some() {
        vec![]
    } else {
        positions.unwrap_or_else(|| old.map(|t| t.positions).unwrap_or_default())
    };
    refuse_if!(
        !positions.is_empty() && usize::from(count) != positions.len(),
        "Supply one tab_positions percentage per tab, omit tabs to use the entire list or restore equal spacing with tab_at=50."
    );
    Ok(Some(tube::Tabs { count, width, position: first, optional, positions }))
}

// TU869–880. The inventory, preview and placement use the same reader.
// Check optional review fingerprints before changing the part or its bar plan.
fn tube_dxf(job: &mut JobFile, a: &Args, apply: bool) -> Result<Outcome, String> {
    use super::tubedxf::{Placement, Source};
    let i = tube::find_part(&job.tube_parts, &a.need_str("part")?)?;
    let file = a.need_str("file")?;
    let path = Path::new(&file);
    let unit = match a.str("units").as_deref() {
        Some("inch") => 25.4,
        Some("mm") | None => 1.,
        _ => return Err("Choose mm or inch for the drawing fallback.".into()),
    };
    let src = Source::open(path, unit)?;
    if a.str("expect").is_some_and(|v| !v.eq_ignore_ascii_case(&src.sha256)) {
        return Err("The DXF changed. Check the current drawing with tube-dxf.".into());
    }
    let mut roles = src.defaults.clone();
    if let Some(spec) = a.str("layers") {
        let mut seen = std::collections::BTreeSet::new();
        for pair in spec.split(',') {
            let name = pair.split_once('=').ok_or("Give DXF layer choices as LAYER=cut,ETCH=mark.")?.0.trim();
            if !seen.insert(name.to_ascii_lowercase())
                || roles.keys().filter(|k| k.eq_ignore_ascii_case(name)).count() > 1
            {
                return Err(format!("Use one unambiguous choice for DXF layer '{name}'."));
            }
        }
        set_layer_roles(&mut roles, &spec)?;
    }
    if !apply
        && ["along", "across", "face", "around", "projected", "angle", "mirror", "origin", "expect_review"]
            .iter()
            .all(|k| a.get(k).is_none())
    {
        let view = src.inventory(&roles);
        let message = format!(
            "{} DXF layers · {} mm per drawing unit · {} paper space objects omitted. Supply along and face or around to preview.",
            view.layers.len(),
            view.mm_per_unit,
            view.paper_space_omitted
        );
        return Ok(Outcome { message, data: json!(view), changed: false, files: vec![] });
    }
    let on = on_arg(a)?.ok_or("Give a face for the pattern, or around in degrees on a round tube.")?;
    let placement = Placement {
        on: feature_direction(on, a.bool("projected")?.unwrap_or(false)),
        along: a.num("along")?.ok_or("Give along in mm to position the DXF pattern reference.")?,
        across: a.num("across")?.unwrap_or(0.),
        angle: a.num("angle")?.unwrap_or(0.),
        drawing_zero: match a.str("origin").as_deref() {
            Some("drawing") => true,
            Some("center") | None => false,
            _ => return Err("Choose center or drawing for the DXF origin.".into()),
        },
        mirror: a.bool("mirror")?.unwrap_or(false),
    };
    let proposal = src.propose(&job.tube_parts[i], &roles, placement)?;
    if a.str("expect_review").is_some_and(|v| !v.eq_ignore_ascii_case(&proposal.report.review_sha256)) {
        return Err("The part, drawing or placement changed. Check the current placement with tube-dxf.".into());
    }
    let message = proposal.report.message();
    if apply {
        src.unchanged(path)?;
        job.tube_parts[i] = proposal.part;
    }
    Ok(Outcome { data: json!(proposal.report), message, changed: apply, files: vec![] })
}

fn tube_feature_from(part: &tube::TubePart, a: &Args) -> Result<tube::Feature, String> {
    let kind = a.need_str("kind")?;
    let need = |k: &str, what: &str| -> Result<f64, String> { a.num(k)?.ok_or_else(|| format!("A {what} needs {k}=… (mm).")) };
    let k = match kind.to_lowercase().as_str() {
        "hole" => tube::Kind::Hole { diameter: need("diameter", "hole")? },
        "slot" => tube::Kind::Slot { length: need("length", "slot")?, width: need("width", "slot")?, angle: a.num("angle")?.unwrap_or(0.0) },
        "rectangle" => tube::Kind::Rectangle { width: need("width", "rectangle")?, height: need("height", "rectangle")?, corner: a.num("corner")?.unwrap_or(0.0) },
        "mark" => tube::Kind::Mark {
            points: tube::parse_mark(&a.need_str("path")?)?,
            joins: a.str("joins").as_deref().map(tube::MarkJoins::parse).transpose()?.unwrap_or_default(),
            heights: tube::MarkHeights { chord_start: a.bool("mark_chord")?.unwrap_or(false), half_gauge: a.bool("mark_half_gauge")?.unwrap_or(false), ..Default::default() },
        },
        "contour"=>tube::Kind::Contour{points:tube::contour::parse(&a.need_str("path")?)?},
        o => return Err(format!("Choose hole, slot, rectangle, mark or contour in place of '{o}'.")),
    };
    wrong_args(&k, a)?;
    let on = match on_arg(a)? {
        Some(on) => on,
        None if part.section.shape == tube::Shape::Round => return Err("Say where round the tube: around=… degrees (0 top, 90 side, 180 bottom, 270 other side).".into()),
        None => return Err(format!("Say which face. Choose face={} or another of {}.", part.section.shape.faces()[0].key(), part.section.shape.face_choices())),
    };
    let on=feature_direction(on,a.bool("projected")?.unwrap_or(false));
    let mut f = tube::Feature { finish: None, lead: None, entry_angle: a.num("entry_angle")?, tabs: tube_tabs(a, None)?, kind: k, on, along: a.num("along")?.ok_or("'along' is needed")?, across: a.num("across")?.unwrap_or(0.0) };
    tube_lead(&mut f, a)?;
    tube_finish(&mut f, a)?;
    Ok(f)
}

fn tube_finish(f: &mut tube::Feature, a: &Args) -> Result<bool, String> {
    let begin = a.num("finish_begin")?;
    let last = a.num("finish_last")?;
    let along = a.bool("join_along")?;
    let joins = a.str("arc_joins");
    let stops = a.str("finish_stops");
    let cap_run = a.num("cap_run")?;
    let clear = a.bool("clear_cap_reading")?.unwrap_or(false);
    let clear_returns = a.bool("clear_rectangle_reading")?.unwrap_or(false);
    let clear_wrap = a.bool("clear_wrapped_reading")?.unwrap_or(false);
    let clear_pitch = a.bool("clear_arc_spacing")?.unwrap_or(false);
    let clear_projection = a.bool("clear_projection_reading")?.unwrap_or(false);
    let provided = begin.is_some() || last.is_some() || along.is_some() || joins.is_some() || stops.is_some() || cap_run.is_some() || clear || clear_projection || clear_pitch || clear_returns || clear_wrap;
    if a.bool("auto_finish")?.unwrap_or(false) {
        refuse_if!(provided, "Give closing distances and the arc join or auto_finish=true.");
        f.finish = None;
        return Ok(true);
    }
    if !provided { return Ok(false); }
    let mut spans = tube::ClosingSpans::selected(f);
    if clear {
        refuse_if!(spans.cap_reading.is_none(), "This slot has no fitted cap reading. Set cap_run=0 for tangent joins or auto_finish=true to clear all finishing choices.");
        spans.cap_reading = None;
    }
    if clear_wrap {
        refuse_if!(spans.wrapped_reading.take().is_none(),"No measured wrapped sides on this opening. Use auto_finish=true to clear the finish choices.");
    }
    if clear_returns {
        refuse_if!(spans.rectangle_reading.take().is_none(), "No measured returns on this opening. Use auto_finish=true to clear the whole finish.");
    }
    if clear_pitch {
        refuse_if!(spans.arc_spacing.take().is_none(), "No measured arc spacing on this hole. Check finish_preview or use auto_finish=true to clear all finish choices.");
    }
    if clear_projection {
        refuse_if!(spans.projection_reading.take().is_none(), "This opening has no measured projection. Use auto_finish=true to clear all finishing choices.");
    }
    if let Some(run) = cap_run {
        tube::slot::Slot::new(f, run)?;
        if run != spans.cap_run_mm { spans.cap_reading = None; }
        spans.cap_run_mm = run;
    }
    if let Some(n) = begin { spans.begin_mm = n; }
    if let Some(n) = last { spans.last_mm = n; }
    if let Some(v) = along {
        refuse_if!(joins.is_some(), "Choose join_along or arc_joins.");
        spans.join_along = v;
        spans.arc_joins_deg = None;
    }
    if let Some(text) = joins {
        let mut angles = text.split(',').map(finite);
        let (Some(Some(a)), Some(Some(b)), None) = (angles.next(), angles.next(), angles.next()) else {
            return Err("Give two arc_joins in degrees, for example 45,225. Use join_along=false to join across the hole.".into());
        };
        spans.join_along = false;
        spans.arc_joins_deg = Some([a, b]);
    }
    if let Some(text) = stops {
        spans.intermediate_mm = [None; 2];
        if !text.trim().eq_ignore_ascii_case("none") {
            for (i, value) in text.split(',').enumerate() {
                let Some(dest) = spans.intermediate_mm.get_mut(i) else {
                    return Err("Give one or two finish_stops, or none.".into());
                };
                *dest = Some(finite(value).ok_or("Give one or two finish_stops in mm, for example 4,3.")?);
            }
        }
    }
    f.finish = Some(spans);
    Ok(true)
}

fn tube_lead(f: &mut tube::Feature, a: &Args) -> Result<bool, String> {
    let length = a.num("lead_length")?;
    let angle = a.num("lead_angle")?;
    let radius = a.num("lead_radius")?;
    let sweep = a.num("lead_sweep")?;
    let arc = radius.is_some() || sweep.is_some();
    let line = length.is_some() || angle.is_some();
    refuse_if!(line && arc, "Choose an arc (lead_radius, lead_sweep) or a straight entry (lead_length, lead_angle).");
    if a.bool("clear_lead_midpoint")?.unwrap_or(false) {
        refuse_if!(
            line || arc || a.bool("auto_lead")?.unwrap_or(false),
            "Clear the midpoint by itself, or give the new lead dimensions."
        );
        refuse_if!(
            f.straight_lead_mut().and_then(|l| l.midpoint.take()).is_none(),
            "This lead has no measured midpoint. Check tube-info for a lead reading."
        );
        return Ok(true);
    }
    if a.bool("auto_lead")?.unwrap_or(false) {
        refuse_if!(line || arc, "Give lead dimensions or auto_lead=true.");
        f.lead = None;
        return Ok(true);
    }
    if arc {
        let old = f.arc_lead();
        let radius_mm =
            radius.or_else(|| old.map(|v| v.radius_mm)).ok_or("Give lead_radius in mm to add an arc lead.")?;
        let sweep_deg = sweep.or_else(|| old.map(|v| v.sweep_deg)).unwrap_or(90.);
        f.lead = Some(tube::Lead::Arc(tube::ArcLead { radius_mm, sweep_deg }));
        return Ok(true);
    }
    if !line {
        return Ok(false);
    }
    let length_mm = length
        .or_else(|| f.straight_lead().map(|l| l.length_mm))
        .ok_or("Give lead_length in mm when adding a straight lead.")?;
    let angle = match angle.or_else(|| f.straight_lead().map(|l| l.angle)) {
        Some(value) => value,
        None => f.automatic_lead(length_mm)?.angle,
    };
    f.lead = Some(tube::Lead::Straight(tube::StraightLead { length_mm, angle, midpoint: None }));
    Ok(true)
}

/// Arguments that belong to another kind of feature are refused, not dropped.
fn wrong_args(k: &tube::Kind, a: &Args) -> Result<(), String> {
    if !k.marking() && (a.get("mark_chord").is_some() || a.get("mark_half_gauge").is_some() || a.get("clear_mark_heights").is_some()) {
        return Err("Use mark_chord, mark_half_gauge or clear_mark_heights only on a wrapped mark.".into());
    }
    if !k.marking() && a.get("joins").is_some() {
        return Err("Use joins only on a continuous mark.".into());
    }
    if !k.marking() && !k.contour() && a.get("path").is_some(){return Err("Use path only on a surface mark or contour.".into())}
    let wrong: &[&str] = match k {
        tube::Kind::ScrapSplit{..}=>&["diameter","width","height","corner","angle"],
        tube::Kind::Mark{..} | tube::Kind::Contour{..}=>&["diameter","length","width","height","corner","angle"],
        tube::Kind::Hole { .. } => &["length", "width", "height", "corner", "angle"],
        tube::Kind::Slot { .. } => &["diameter", "height", "corner"],
        tube::Kind::Rectangle { .. } => &["diameter", "length", "angle"],
    };
    if let Some(w) = wrong.iter().find(|w| a.get(w).is_some()) {
        return Err(format!("A {} doesn't take {w}: a hole takes diameter; a slot length, width and angle; a rectangle width, height and corner.", k.key()));
    }
    Ok(())
}

fn feature_direction(on: tube::On, projected: bool) -> tube::On {
    use tube::On;
    match on {
        On::Face(f) if projected => On::Projected(f.angle()),
        On::Around(a) if projected => On::Projected(a),
        On::Projected(a) if !projected => On::Around(a),
        other => other,
    }
}

/// Where a feature goes, if the call says: a face (face=) or an angle
/// round the tube (around=), never both.
fn on_arg(a: &Args) -> Result<Option<tube::On>, String> {
    Ok(match (a.str("face"), a.num("around")?) {
        (Some(_), Some(_)) => return Err("Give face (square and rectangular tube) or around (round tube), not both.".into()),
        (Some(f), None) => Some(tube::On::Face(tube::Face::parse(&f)?)),
        (None, Some(deg)) => Some(tube::On::Around(deg)),
        (None, None) => None,
    })
}

/// What `tube-feature` and `tube-feature-change` say of feature `k` (from 0)
/// of tube part `p` (number `i` from 0): "Feature n on 'name'", `is`, then
/// the feature, its length of cut and its problems.
fn feature_said(p: &tube::TubePart, i: usize, k: usize, is: &str) -> Outcome {
    let len = tube::feature_path(&p.section, &p.features[k]).cut_length();
    let mine: Vec<String> = tube::problems(p).into_iter().filter(|x| x.feature == k).map(|x| x.text).collect();
    let process=if p.features[k].kind.marking(){"marking"}else{"cut"};
    let mut m = format!("Feature {} on '{}'{is} {} ({} mm of {process}).", k + 1, p.name, p.features[k].label(), tube::fmt(r1(len)));
    if !mine.is_empty() {
        m += &format!(" Problem: {}", mine.join(" "));
    }
    Outcome { message: m, data: tube_json(p, i, false), changed: true, files: vec![] }
}

/// A feature's number given as `feature=` (from 1), as its place from 0.
fn tube_feature_no(a: &Args) -> Result<usize, String> {
    usize::try_from(a.need_int("feature")?).ok().and_then(|n| n.checked_sub(1)).ok_or_else(|| "Features are numbered from 1.".to_string())
}

/// `tube-feature-change` (TU17): the feature with each value given put in.
fn tube_feature_changed(old: &tube::Feature, a: &Args) -> Result<tube::Feature, String> {
    // Its kind isn't an argument: a new kind is a new feature.
    let mut f = old.clone();
    let set = |v: &mut f64, k: &str| -> Result<bool, String> {
        Ok(match a.num(k)? {
            Some(x) => {
                *v = x;
                true
            }
            None => false,
        })
    };
    let mut any = false;
    match &mut f.kind {
        tube::Kind::ScrapSplit{length}=>any |= set(length,"length")?,
        tube::Kind::Contour{points}=>{
            if let Some(s)=a.str("path"){*points=tube::contour::parse(&s)?;any=true;}
        }
        tube::Kind::Mark { points, joins, heights } => {
            if a.bool("clear_mark_heights")?.unwrap_or(false) {
                refuse_if!(heights.is_empty(), "This mark already follows the nominal surface.");
                refuse_if!(a.bool("mark_chord")?.unwrap_or(false) || a.bool("mark_half_gauge")?.unwrap_or(false),
                    "Clear mark readings separately from enabling mark_chord or mark_half_gauge.");
                *heights = Default::default();
                any = true;
            }
            if let Some(s) = a.str("path") {
                *heights = Default::default();
                *points = tube::parse_mark(&s)?;
                *joins = tube::MarkJoins::default();
                any = true;
            }
            if let Some(s) = a.str("joins") {
                *joins = tube::MarkJoins::parse(&s)?;
                any = true;
            }
            if let Some(on) = a.bool("mark_chord")? {
                heights.set_chord(on);
                any = true;
            }
            if let Some(on) = a.bool("mark_half_gauge")? {
                heights.half_gauge = on;
                any = true;
            }
        }
        tube::Kind::Hole { diameter } => any |= set(diameter, "diameter")?,
        tube::Kind::Slot { length, width, angle } => {
            any |= set(length, "length")?;
            any |= set(width, "width")?;
            any |= set(angle, "angle")?;
        }
        tube::Kind::Rectangle { width, height, corner } => {
            any |= set(width, "width")?;
            any |= set(height, "height")?;
            any |= set(corner, "corner")?;
        }
    }
    wrong_args(&f.kind, a)?;
    let selected=on_arg(a)?;
    let fixed=a.bool("projected")?;
    if selected.is_some() || fixed.is_some(){
        let projected=fixed.unwrap_or(matches!(old.on,tube::On::Projected(_)));
        f.on=feature_direction(selected.unwrap_or(old.on),projected);
        any=true;
    }
    any |= set(&mut f.along, "along")?;
    any |= set(&mut f.across, "across")?;
    if a.bool("auto_entry")?.unwrap_or(false) {
        refuse_if!(a.get("entry_angle").is_some(), "Choose entry_angle or auto_entry=true for an opening.");
        f.entry_angle = None;
        any = true;
    } else if let Some(angle) = a.num("entry_angle")? {
        f.entry_angle = Some(angle);
        any = true;
    }
    f.tabs = tube_tabs(a, f.tabs.take())?;
    any |= tube_lead(&mut f, a)?;
    any |= tube_finish(&mut f, a)?;
    any |= ["tabs", "tab_width", "tab_at", "tab_positions", "optional_tabs"].iter().any(|key| a.get(key).is_some());
    refuse_if!(!any, "Say what to change: face or around, along, across, or its sizes (a hole's diameter; a slot's length, width, angle; a rectangle's width, height, corner).");
    Ok(f)
}

/// A tube part's cutting run as `tube-info` gives it (TU13–TU15).
fn tube_run_json(p: &tube::TubePart) -> Value {
    let run = tube::run(p);
    let cuts: Vec<Value> = run
        .cuts
        .iter()
        .map(|c| {
            let feature = match c.cut {
                tube::Cut::Feature(k) => json!(k + 1),
                _ => Value::Null,
            };
            // TU21: where the chuck holds the tube while it is cut: the
            // part's x at the head, least and most.
            let (lo, hi) = c.path.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q.p[0]), hi.max(q.p[0])));
            let closed=match c.cut{
                tube::Cut::Feature(k)=>p.features[k].kind.closed(),
                _=>!p.section.shape.is_open(),
            };
            json!({ "cut": c.cut.name(p), "feature": feature,"marking":c.marking, "tabs": c.tabs, "closed": closed, "length": r1(c.length), "pierce": (!c.marking).then_some(c.pierce), "arrival": c.pierce, "from": c.start, "to": c.end, "fed": [r1(lo), r1(hi)] })
        })
        .collect();
    let (lo, hi) = tube::slides(p, &run);
    json!({ "cuts": cuts, "pierces": run.pierces(), "cut_length": r1(run.cut_length()), "mark_length":r1(run.mark_length()), "total": run.total, "fed": [r1(lo), r1(hi)], "speeds": { "cut_mm_s": tube::RUN_CUT, "move_mm_s": tube::RUN_MOVE, "pierce_s": tube::RUN_PIERCE } })
}

/// A tube part as `tube-info` gives it (number `i` from 0).
fn tube_json(p: &tube::TubePart, i: usize, points: bool) -> Value {
    let s = &p.section;
    let mut section = json!({ "shape": s.shape.key(), "label": s.label(), "width": s.width, "height": s.height,
        "wall": s.wall, "corner": r3(s.corner_radius()), "corner_given": s.corner.is_some(), "perimeter": s.perimeter() });
    if s.shape != tube::Shape::Round {
        section["faces"] = json!(s.shape.faces().iter().map(|&face| {
            let (lo, hi) = s.flat_limits(face, true);
            let mut row = json!({"face": face.key(), "min_across": lo, "max_across": hi});
            if let Some(bounds) = s.window_across(face) {
                row["window_across_mm"] = json!(bounds);
            }
            row
        }).collect::<Vec<_>>());
    }
    if s.shape.is_open() {
        section["square_toe"] = json!(s.square_toe);
        section["orientations"] = json!(s.shape.presentations());
        section["heel_pitch_mm"] = json!(s.heel_pitch());
        section["root"] = json!(s.inner_corner());
        section["toe"] = json!(s.toe_radius());
        section["root_given"] = json!(s.root.is_some());
        section["toe_given"] = json!(s.toe.is_some());
    }
    if let Some(r) = s.root { section["root"] = json!(r); }
    let inside = points.then(|| s.inside());
    let path_json = |path: &[tube::CutPoint], through: bool, end: bool| {
        let r = |x: V3| x.map(r3);
        json!(path.iter().map(|c| {
            let mut item = json!({ "p": r(c.p), "normal": r(c.normal), "tool": r(c.tool) });
            if through && let Some(section) = inside.as_ref() {
                let stock = if end && c.tool[0].abs() > 1e-9 {
                    s.end_wall(section, c.p, c.tool)
                } else {
                    section.travel(c.p, c.tool).map(|w| (w, false))
                };
                if let Some((wall, toe)) = stock {
                    item["stock"] = json!(wall);
                    if toe {
                        item["toe_exit"] = json!(true);
                    }
                }
            }
            item
        }).collect::<Vec<_>>())
    };
    let ends: Vec<Value> = [false, true]
        .iter()
        .map(|&right| {
            let e = &p.ends[usize::from(right)];
            let mut end = json!({ "end": if right { "right" } else { "left" }, "top": e.top, "side": e.side,
                "bevel": e.bevel, "radial": e.radial, "label": e.label_on(s), "closed": !s.shape.is_open(), "tip_radius": e.tip_radius, "copes": e.copes.iter().flatten().collect::<Vec<_>>(),
                "profile": e.profile, "start_at_mm": e.start_at_mm, "start_setback_mm":e.start_setback_mm, "corner_run_mm":e.corner_run_mm,
                "steps": e.steps.iter().flatten().map(|v| {
                    if s.shape==tube::Shape::Round {
                        json!({"kind":v.kind,"around":v.around(s),"width":v.width,"depth":v.depth})
                    }else{json!(v)}
                }).collect::<Vec<_>>() });
            if let Some(report) = tube::EndWalls::inspect(p, right) {
                end["tilted_wall"] = json!(report);
            }
            if points {
                end["path"] = path_json(&tube::end_path(p, right), true, true);
            }
            end
        })
        .collect();
    let (problems, web) = tube::inspect_openings(p);
    let weld = p.weld_check();
    let feats: Vec<Value> = p
        .features
        .iter()
        .enumerate()
        .map(|(k, f)| {
            let path = tube::feature_path(&p.section, f);
            let mut v = serde_json::to_value(f).unwrap_or(Value::Null);
            v["number"] = json!(k + 1);
            v["label"] = json!(f.label());
            v["cut_length"] = json!(if f.kind.marking(){0.}else{r1(path.cut_length())});
            v["mark_length"] = json!(if f.kind.marking(){r1(path.cut_length())}else{0.});
            v["tab_spans"] = json!(path.tabs);
            if f.kind.contour() && s.shape.is_open() {
                v["crosses_heel"] = json!(tube::contour::crosses_corner(s,f));
            }
            v["problems"] = json!(problems.iter().filter(|x| x.feature == k).map(|x| x.rule).collect::<Vec<_>>());
            if points {
                v["path"] = path_json(&path.points, !f.kind.marking(), false);
                v["section_reference"] = json!(f.section_reference(s));
                if !f.kind.marking() && !f.kind.scrap_split() {
                    let tube::FinishPlan { basis, spans } = tube::ClosingSpans::plan(f);
                    if let Ok(stops) = spans.contact_points(f,s) {
                        v["finish_preview"] = json!({
                            "begin_uv": stops.first(), "last_uv": stops.last(), "automatic": f.finish.is_none(), "basis": basis,
                            "join_along": spans.join_along, "arc_joins_uv": spans.joins(f),
                            "cap_joins_uv": spans.cap_joins(f), "measured_caps": spans.cap_reading.is_some(),
                            "rectangle_reading": spans.rectangle_reading,
                            "wrapped_reading": spans.wrapped_reading,
                            "projection_reading": spans.projection_reading,
                            "arc_spacing": spans.arc_spacing.as_ref().map(|r| json!({
                                "stations": r.knot_count(), "max_shift_mm": r.max_shift_mm(), "max_error_mm": r.max_error_mm,
                                "pitch_change": r.pitch_change(), "first_interval_mm": r.first_interval_mm,
                            })),
                            "stations_mm": spans.stations().collect::<Vec<_>>(), "stations_uv": stops,
                        });
                    }
                    v["entry_preview"] = match super::tubelt8::entry_preview(s, f) {
                        Ok(e) => {
                            let mut preview=json!({"pierce_uv":e.pierce,"contact_uv":e.contact,"path":path_json(&e.surface,true,false)});
                            if let Some(a)=f.arc_lead() {
                                preview["arc_uv"]=json!(e.drawing);
                                preview["arc_length_mm"]=json!(a.length());
                                preview["fixed_axis"]=json!(matches!(f.on,tube::On::Projected(_)));
                            }
                            preview
                        },
                        Err(error) => json!({"error": error}),
                    };
                }
            }
            v
        })
        .collect();
    json!({
        "number": i + 1, "name": p.name, "material": super::material::name_or(p.material, if p.material_name.is_empty() { "?" } else { &p.material_name }),
        "section": section,
        "lt8_orientation_problem": super::tubelt8::drawing_section(s).err(),
        "blank": p.blank(),
        "length": p.length, "qty": p.qty, "shortest": r1(tube::shortest(p)), "end_web": tube::end_web(s),
        "min_web": p.min_web, "web": web.as_ref().ok(), "web_error": web.as_ref().err(),
        "weld":p.weld, "weld_check":weld.as_ref().ok().and_then(Option::as_ref), "weld_error":weld.as_ref().err(),
        "weld_lines": points.then(|| p.weld_lines()),
        "ends": ends, "import_repairs": p.import_repairs,
        "drawing_unit": if p.cad_inch { "in" } else { "mm" },
        "flat_readings": p.flat_readings, "end_reading_counts": p.end_reading_counts(),
        "end_corner_stations_mm": tube::readings::corner_stations(&p.section,&p.ends,&p.end_readings),
        "round_end_returns": tubelt8::shoulder_returns(&p.section,p.length,&p.ends,&p.end_readings),
        "round_end_chords": tube::readings::chords::summaries(&p.section,p.length,&p.ends,&p.end_readings),
        "round_end_gauges": tube::readings::gauge::summaries(&p.end_readings),
        "features": feats, "cut_length": r1(p.cut_length()), "mark_length": r1(p.mark_length()), "run": tube_run_json(p),
        "problems": problems.iter().map(|x| json!({ "feature": x.feature + 1, "rule": x.rule, "text": x.text })).collect::<Vec<_>>(),
    })
}

/// Export for one machine as `export` always has: the machine in use, or the
/// one named for this call (AG4), with the job's plans under its technology.
/// The written files, that machine's LC5 switches and the AG4 note.
fn export_one(ctx: &Ctx, job: &JobFile, named: Option<&str>, base: &Path) -> Result<(Exported, crate::blm::BlmSettings, String), String> {
    // AG4: the machine named for this call (before the plans: its technology file).
    let on = super::CallMachine::of(ctx, named, job.spec.machine)?;
    let plans = job.plans();
    let blm = blm_for(&job.spec, &on.blm, &job.name);
    let marks = stockflow::all_remnant_marks(&ctx.library_dir, &job.stock_sheets(), &job.formats, &ctx.cfg.stock);
    let ex = export(base, &job.name, &job.parts, &job.sheets, &job.formats, &plans, &job.spec, &job.cut_lines, &marks, &on.post, Some(&blm), ctx.cfg.stock.line.edge_offset, &ctx.cfg.stock)?;
    Ok((ex, on.blm.clone(), on.note.clone()))
}

/// EXP6 for agents: this job's programs in the folders of the machines in
/// Settings that this export didn't write are removed (a folder this
/// session may not write in, a trial's shop folder, is left alone).
fn remove_earlier_from(ctx: &Ctx, job: &JobFile, written: &[PathBuf]) -> String {
    let list: Vec<_> = super::overflow::earlier_elsewhere(&ctx.cfg, &job.name, &job.spec, written).into_iter().filter(|e| trial_guard(ctx, &e.dir, "The programs").is_ok()).collect();
    super::overflow::remove_earlier(&ctx.cfg, &list)
}

/// EXP4: `machines=` as numbers or names: a JSON list, or one text, a
/// machine's whole name or several split at commas or semicolons. Each once,
/// in the order given.
fn machines_arg(ctx: &Ctx, a: &Args) -> Result<Vec<usize>, String> {
    let words: Vec<String> = match a.get("machines") {
        Some(Value::Array(list)) => list.iter().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).collect(),
        Some(Value::String(s)) if super::find_machine(&ctx.cfg, s).is_ok() => vec![s.clone()],
        Some(Value::String(s)) => s.split([',', ';']).map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect(),
        Some(v) => vec![v.to_string()],
        None => vec![],
    };
    let mut ks = vec![];
    for w in &words {
        let k = super::find_machine(&ctx.cfg, w)?;
        if !ks.contains(&k) {
            ks.push(k);
        }
    }
    refuse_if!(ks.is_empty(), "machines: name one or more machines by their number or name (the machines operation lists them), e.g. machines=1,2.");
    Ok(ks)
}

/// EXP4: `export machines=…`: the same sheets for each machine named, each
/// into its own programs folder (EXP3). The machine in use writes as
/// `export` always does; every other one is checked with its own
/// technology first and, when it can't take the nest as it is, gets nothing
/// and says why, while the others go ahead. Refused as a whole only when two
/// would share a folder, or when none could be written.
fn export_machines(ctx: &Ctx, job: &JobFile, a: &Args) -> Result<Outcome, String> {
    use super::overflow;
    refuse_if!(a.get("machine").is_some(), "Give machine (one machine, this call only) or machines (several, each into its own programs folder), not both. Nothing was written.");
    let ks = machines_arg(ctx, a)?;
    let dir = a.str("dir").map(PathBuf::from);
    // EXP6: with nothing nested, no machine keeps this job's programs.
    if job.sheets.is_empty() && dir.is_none() {
        let gone = remove_earlier_from(ctx, job, &[]);
        return Err(format!("Nothing to export — nest first.{gone}"));
    }
    refuse_if!(dir.is_some() && ks.len() > 1, "dir= would put every machine's programs into one folder, where each export removes the others' (EXP1). Leave dir out: each machine writes into its own programs folder (Settings → Machines). Nothing was written.");
    let base_of = |k: usize| dir.clone().unwrap_or_else(|| overflow::programs_base(&ctx.cfg, k));
    let dirs: Vec<PathBuf> = ks.iter().map(|&k| base_of(k).join(safe_name(&job.name))).collect();
    for i in 0..ks.len() {
        for j in 0..i {
            if overflow::same_folder(&dirs[i], &dirs[j]) {
                return Err(format!(
                    "{} and {} would both write into {}, and each export removes the other's programs there (EXP1). Give one of them its own programs folder in Settings → Machines, or leave one out. Nothing was written.",
                    overflow::machine_name(&ctx.cfg, ks[j]),
                    overflow::machine_name(&ctx.cfg, ks[i]),
                    dirs[i].display()
                ));
            }
        }
    }
    let marks = || stockflow::all_remnant_marks(&ctx.library_dir, &job.stock_sheets(), &job.formats, &ctx.cfg.stock);
    let (mut rows, mut files, mut said, mut not, mut names, mut written) = (vec![], vec![], vec![], vec![], vec![], vec![]);
    for (&k, d) in ks.iter().zip(&dirs) {
        let name = overflow::machine_name(&ctx.cfg, k);
        let base = base_of(k);
        let kind = ctx.cfg.machines.get(k).map(|m| m.kind);
        // UP16: the job folder judged, so a link in it can't lead a trial into the shop.
        let res = trial_guard(ctx, &base, "The programs").and_then(|_| trial_guard(ctx, d, "The programs")).and_then(|_| {
            // EXP4: the job's process on every machine, the one in use too.
            if kind.is_some_and(|kind| kind != job.spec.machine) {
                let kind = kind.unwrap_or_default();
                Err(format!("it is a {} machine and this job is set for {}: the same nest can't go to another kind of machine yet (FEATURES MAC-109)", kind.process().to_lowercase(), job.spec.machine.process().to_lowercase()))
            } else if k == ctx.cfg.active_machine {
                export_one(ctx, job, None, &base).map(|(ex, blm, _)| (ex, blm))
            } else {
                overflow::write(&ctx.cfg, k, overflow::JobRef::of(job), &base, &marks, ctx.cfg.stock.line.edge_offset)
            }
        });
        match res {
            Ok((ex, blm)) => {
                said.push(format!("{name}: {}", export_note(&ex, &job.sheets, &job.cut_lines, &job.formats, &job.spec, &blm, crate::units::LenUnit::Mm)));
                rows.push(json!({"machine": k + 1, "name": name, "written": true, "folder": ex.dir, "files": ex.files, "warning": ex.warning}));
                files.extend(ex.files);
                written.push(ex.dir);
                names.push(name);
            }
            Err(e) => {
                not.push(format!("{name}: {e}"));
                rows.push(json!({"machine": k + 1, "name": name, "written": false, "folder": d, "why": e}));
            }
        }
    }
    refuse_if!(names.is_empty(), format!("Nothing was written. {}", not.join(" ")));
    let mut msg = format!("Written for {} of {} machine(s). {}", names.len(), ks.len(), said.join(" "));
    if !not.is_empty() {
        msg += &format!(" NOT written for {}.", not.join("; "));
    }
    msg += &overflow::cut_once_note(&names);
    if dir.is_none() {
        msg += &remove_earlier_from(ctx, job, &written);
    }
    msg += &super::ready::export_caution(job);
    Ok(Outcome::read(msg, json!(rows)).with_files(files))
}

/// Every ribbon command of the GUI, as "Ribbon group/Button label" (a
/// command in a button's menu as "Ribbon group/Item label"), and every
/// other button, menu entry, pick or tick box as "file.rs/Label", and what
/// does the same for an agent: an operation name, or `view:` (only changes
/// what the screen shows), `gui:` (a window or picker an agent doesn't need,
/// with what to use instead), or `todo: [ID]` (not yet reachable by an agent;
/// ID = its row in FEATURES.md). Also a ribbon label built at run time, as
/// "Group/{expression}", and each combo box that changes the job
/// (`parity::JOB_COMBOS`) as "Combo/<name>".
pub const GUI_MAP: &[(&str, &str)] = &[
    ("Programming/Create part\nprogram", "tube-program"),
    ("Programming/Open\nbars", "tube-bars"),
    ("Tube parts/Import\nSTEP", "tube-step"),
    ("Bar layout/Import\nSTEP", "tube-step"),
    ("Programming/Import\nSTEP", "tube-step"),
    ("step.rs/Orientation", "tube-step"),
    ("step.rs/Part name", "tube-import-step"),
    ("step.rs/Quantity", "tube-import-step"),
    ("step.rs/Material", "tube-import-step"),
    ("step.rs/Turn to opening", "view: turn the preview to an opening in tube-step drawing.features"),
    ("step.rs/Add STEP part", "tube-import-step"),
    ("Programming/LT8 from\nBPF", "tube-bpf"),
    ("Programming/Check\ndesign", "tube-design"),
    ("drawing.rs/Choose design…", "tube-bpf"),
    ("drawing.rs/Remove comparison", "tube-bpf"),
    ("tubeoutput.rs/Compare design", "tube-bpf"),
    ("tubeoutput.rs/Stored records", "tube-bpf"),
    ("tubeoutput.rs/Cut shifts", "tube-bpf"),
    ("Programming/LT8\ntarget", "tube-target"),
    ("Programming/LT8\ncoverage", "tube-coverage"),
    ("tubeoutput.rs/Study settings", "tube-lt8"),
    ("tubeoutput.rs/Saved settings", "tube-bpf"),
    ("tubeoutput.rs/Fresh outputs", "tube-bpf"),
    ("matrix.rs/Stock sections", "tube-coverage"),
    ("matrix.rs/Targets", "tube-coverage"),
    ("matrix.rs/Cases", "tube-coverage"),
    ("matrix.rs/Files", "tube-coverage"),
    ("matrix.rs/Target breakdown", "view: tube-coverage includes the stock sections for each target"),
    ("matrix.rs/Show all targets", "view: tube-coverage includes overall section totals"),
    ("matrix.rs/Missing examples only", "view: filter tube-coverage cases with no verified example"),
    ("matrix.rs/Find a case, section or file", "view: filter cases and files returned by tube-coverage"),
    ("matrix.rs/Open checked BPF", "tube-bpf"),
    ("tubeoutput.rs/Study ends", "tube-lt8"),
    ("tubeoutput.rs/Saved ends", "tube-bpf"),
    ("ends.rs/View end cut", "view: inspect the start or separation in tube-bpf or tube-lt8 with paths=true"),
    ("offsets.rs/View corrected cut", "view: select the corrected cut in tube-bpf paths=true"),
    ("tubeoutput.rs/Check CAM read-back", "tube-lt8"),
    ("tubeoutput.rs/Check package", "tube-lt8"),
    ("tubeoutput.rs/Package read-back", "tube-lt8"),
    ("prepared.rs/Show missing exit", "view: inspect first_unresolved_path in tube-lt8 with package_check=report and paths=true"),
    ("tubeoutput.rs/Bar read-back", "tube-lt8"),
    ("barcheck.rs/Show part package", "view: tube-lt8 package_check returns the linked program for each bar placement"),
    ("tubeoutput.rs/CAM read-back", "tube-lt8"),
    ("exchange.rs/Show reverse travel", "view: frames.travel in tube-bpf and tube-lt8 with cam_check=report"),
    ("Programming/Check bar\nnest", "tube-bpx"),
    ("tubeoutput.rs/Previous layout", "tube-bpx"),
    ("tubeoutput.rs/Next layout", "tube-bpx"),
    ("Bar layout/Nest\nbars", "tube-nest"),
    ("Bar layout/New tube\npart", "tube-add"),
    ("Tube programs/Selected\nbar", "tube-program"),
    ("Tube programs/All\nbars", "tube-program"),
    ("Tube programs/Bar plan\nPDF", "tube-print"),
    ("print.rs/Selected bar", "tube-print"),
    ("print.rs/All bars", "tube-print"),
    ("print.rs/A4", "tube-print"),
    ("print.rs/US Letter", "tube-print"),
    ("print.rs/Save PDF…", "tube-print"),
    ("barsui.rs/Nest bars", "tube-nest"),
    ("barsui.rs/Use Library stock", "tube-nest"),
    ("barsui.rs/Bar stock", "tube-stock"),
    ("barsui.rs/Review bars used", "tube-bars"),
    ("inventory.rs/On hand", "tube-stock"),
    ("inventory.rs/Refresh stock", "tube-stock"),
    ("inventory.rs/Receive bars", "tube-receive"),
    ("inventory.rs/Record use", "tube-issue"),
    ("inventory.rs/History", "tube-stock"),
    ("inventory.rs/Update count", "tube-count"),
    ("inventory.rs/Find a tube part", "tube-receive"),
    ("inventory.rs/Measured drops", "tube-receive"),
    ("inventory.rs/Add to stock", "tube-receive"),
    ("inventory.rs/Return", "tube-issue"),
    ("inventory.rs/All listed bars have been used", "tube-issue"),
    ("inventory.rs/Record bars used", "tube-issue"),
    ("barsui.rs/Use saved settings", "tube-bars"),
    ("barsui.rs/Add stock length", "tube-nest"),
    ("barsui.rs/Remove", "tube-nest"),
    ("barsui.rs/Share square ends", "tube-nest"),
    ("barsui.rs/Keep full lengths", "tube-nest"),
    ("barsui.rs/Nest matching mitres", "tube-nest"),
    ("barsui.rs/Fit unequal mitres", "tube-nest"),
    ("barsui.rs/Allow end-for-end reversal", "tube-nest"),
    ("barsui.rs/Share planar mitres", "tube-nest"),
    ("barsui.rs/New tube part", "tube-add"),
    ("barsui.rs/Part 3D", "tube-info"),
    ("barsui.rs/Create part program", "tube-program"),
    ("barsui.rs/Create bar program", "tube-program"),
    ("tubeoutput.rs/LT8 presets…", "tube-presets"),
    ("settings_ui.rs/LT8 presets…", "tube-presets"),
    ("settings_ui.rs/Back to machines", "view: close the LT8 presets list"),
    ("presets.rs/LT8 presets", "tube-presets"),
    ("presets.rs/Use LT8 preset", "view: select preset for tube-order or program-status"),
    ("presets.rs/New preset", "view: clear the preset form for tube-preset-save"),
    ("presets.rs/Refresh presets", "tube-presets"),
    ("revision.rs/Turn cuts with size", "tube-change"),
    ("inventory.rs/Use job part", "tube-receive"),
    ("sizes.rs/Saved sizes", "tube-sizes"),
    ("sizes.rs/Use size", "view: choose a size for tube-add, tube-change or tube-receive"),
    ("sizes.rs/Size material", "view: select an allowed material for the size"),
    ("sizes.rs/Size name", "tube-size-save"),
    ("sizes.rs/Full bar", "tube-size-save"),
    ("sizes.rs/Remove grade", "tube-size-save"),
    ("sizes.rs/Add grade", "tube-size-save"),
    ("sizes.rs/Omit weld from size", "tube-size-save"),
    ("sizes.rs/Save size…", "tube-size-from-part"),
    ("sizes.rs/Edit saved size…", "tube-sizes"),
    ("sizes.rs/Enter dimensions", "view: enter dimensions directly instead of using a saved size"),
    ("sizes.rs/Replace size", "tube-size-save"),
    ("sizes.rs/Save new size", "tube-size-save"),
    ("sizes.rs/Cancel size edit", "view: discard the size edit"),
    ("sizes.rs/Remove size…", "tube-size-remove"),
    ("sizes.rs/Confirm size removal", "tube-size-remove"),
    ("sizes.rs/Keep size", "view: cancel the removal"),
    ("sizes.rs/Part name", "tube-add"),
    ("sizes.rs/Cut length", "tube-add"),
    ("sizes.rs/Quantity", "tube-add"),
    ("presets.rs/Open LT8 preset", "tube-target"),
    ("presets.rs/Choose LT8 settings…", "tube-target"),
    ("presets.rs/Review current file", "tube-target"),
    ("presets.rs/Preset machine", "tube-target"),
    ("presets.rs/Preset name", "tube-preset-save"),
    ("presets.rs/Preset material", "tube-preset-save"),
    ("presets.rs/Replace preset", "tube-preset-save"),
    ("presets.rs/Save new preset", "tube-preset-save"),
    ("presets.rs/Remove preset…", "tube-preset-remove"),
    ("presets.rs/Confirm removal", "tube-preset-remove"),
    ("presets.rs/Keep preset", "view: cancel removal"),
    ("presets.rs/Preview wall", "view: preview automatic distances for a part wall"),
    ("presets.rs/Study on LT8", "tube-lt8"),
    ("tubeoutput.rs/Study on LT8…", "tube-lt8"),
    ("tubeoutput.rs/Previous program", "tube-lt8"),
    ("tubeoutput.rs/Next program", "tube-lt8"),
    ("tubeoutput.rs/LT8 material", "tube-lt8"),
    ("tubeoutput.rs/Set lead limit", "tube-lt8"),
    ("tubeoutput.rs/Head down before", "tube-lt8"),
    ("tubeoutput.rs/Estimate lifts", "tube-lt8"),
    ("tubeoutput.rs/Lead limit", "tube-lt8"),
    ("tubeoutput.rs/Set speed limits", "tube-lt8"),
    ("tubeoutput.rs/Short limit", "tube-lt8"),
    ("tubeoutput.rs/Medium limit", "tube-lt8"),
    ("target.rs/Nozzle", "tube-lt8"),
    ("target.rs/Extension", "tube-lt8"),
    ("tubeoutput.rs/Marking gas", "tube-lt8"),
    ("tubeoutput.rs/Rapid cutting", "tube-lt8"),
    ("tubeoutput.rs/LT8 study view", "tube-lt8"),
    ("tubeoutput.rs/LT8 checks", "tube-bpf"),
    ("tubeoutput.rs/Copy to job", "tube-import-bpf"),
    ("tubeoutput.rs/Copy name", "tube-import-bpf"),
    ("tubeoutput.rs/Copy straight lead dimensions", "tube-import-bpf"),
    ("tubeoutput.rs/Keep measured end positions", "tube-import-bpf"),
    ("tubeoutput.rs/Copy mark heights", "tube-import-bpf"),
    ("tubeui.rs/Clear readings", "tube-end"),
    ("tubeoutput.rs/Copy measured finishing spans", "tube-import-bpf"),
    ("tubeoutput.rs/Review repair", "tube-bpf"),
    ("tubeoutput.rs/Use repaired ends", "tube-import-bpf"),
    ("tubeoutput.rs/Show posted join", "view: tube-bpf with paths=true shows the prepared point and main line for each posted-join repair"),
    ("tubeui.rs/Imported end changes", "tube-info"),
    ("tubeoutput.rs/Copy quantity", "tube-import-bpf"),
    ("tubeoutput.rs/Job material", "tube-import-bpf"),
    ("tubeoutput.rs/Add editable copy", "tube-import-bpf"),
    ("tubeoutput.rs/Head clearance", "view: tube-bpf or tube-lt8 with head_check=report"),
    ("head.rs/Head profile", "view: head_profile in tube-bpf and tube-lt8"),
    ("head.rs/Head margin", "view: head_margin in tube-bpf and tube-lt8"),
    ("head.rs/Check head", "view: head_check=report in tube-bpf and tube-lt8"),
    ("head.rs/Include approaches", "view: head_approach=true in tube-bpf and tube-lt8"),
    ("head.rs/Approaches", "view: head_check.approaches in tube-bpf and tube-lt8"),
    ("head.rs/Cuts", "view: head_check.cuts in tube-bpf and tube-lt8"),
    ("head.rs/Head approach", "view: head_check.approaches.items"),
    ("head.rs/Closest approach", "view: head_check.approaches.closest_approach"),
    ("head.rs/Next approach warning", "view: approach with first_within"),
    ("head.rs/First approach warning", "view: first_within on the selected approach"),
    ("head.rs/Show approach setup", "view: setup.travel for the destination cut"),
    ("head.rs/Head cut", "view: a cut in head_check.cuts"),
    ("head.rs/Closest gap", "view: head_check.closest_cut_index"),
    ("head.rs/Next warning", "view: next cut with first_within in head_check.cuts"),
    ("head.rs/First warning", "view: first_within or closest in head_check.cuts"),
    ("head.rs/Open on path", "view: point_in_cut in the indicated main or straight trim path"),
    ("tubeoutput.rs/Trim path", "view: tube-bpf and tube-lt8 include trim_trace with paths=true"),
    ("tubeoutput.rs/Show in trim", "view: jump to the straight_trim program_lines range"),
    ("tubeoutput.rs/Cut trace", "view: tube-bpf and tube-lt8 include cut traces with paths=true"),
    ("tubeoutput.rs/Request controller kerf for untabbed openings","tube-lt8"),
    ("tubeoutput.rs/Drawing comparison","view: compare the editable_copy paths and native_study in tube-bpf"),
    ("tubeoutput.rs/Inspect cut","view: select the cut and original_point in tube-bpf paths=true"),
    ("tubeoutput.rs/Previous cut", "view: select a cut in the LT8 trace"),
    ("tubeoutput.rs/Next cut", "view: select a cut in the LT8 trace"),
    ("tubeoutput.rs/Show in main", "view: jump to the trace's program_lines range"),
    ("tubeoutput.rs/Cut setup", "view: tube-bpf and tube-lt8 with paths=true include setup rows and values"),
    ("setup.rs/Approach travel", "view: setup.travel from tube-bpf or tube-lt8 with paths=true shows lift tests and stations"),
    ("setup.rs/Setup line", "view: setup.rows.line in tube-bpf and tube-lt8 locates the field in the program"),
    ("tubeoutput.rs/Play path", "view: tube-bpf and tube-lt8 with playback=main, trim or a program number"),
    ("playback.rs/Pause", "view: hold the selected playback event"),
    ("playback.rs/Play", "view: advance through playback.events"),
    ("playback.rs/Rewind", "view: select the first playback event"),
    ("playback.rs/Previous event", "view: inspect the preceding entry in playback.events"),
    ("playback.rs/Next event", "view: inspect the following entry in playback.events"),
    ("playback.rs/Previous cut", "view: select the first event of the preceding cut"),
    ("playback.rs/Next cut", "view: select the first event of the following cut"),
    ("playback.rs/Event", "view: select a one-based event in playback.events"),
    ("playback.rs/5/s", "view: five events per second of review"),
    ("playback.rs/20/s", "view: twenty events per second of review"),
    ("playback.rs/80/s", "view: eighty events per second of review"),
    ("playback.rs/Turn stock", "view: rotate the section to the tool direction"),
    ("playback.rs/Focus cut", "view: fit only the selected cut in the projection"),
    ("playback.rs/Open line", "view: inspect the corresponding program_lines in the same study"),
    ("playback.rs/Point details", "view: return to the prepared point on the selected face"),
    ("tubeoutput.rs/Previous move", "view: preceding point with output.spans in the prepared trace"),
    ("tubeoutput.rs/Next move", "view: following point with output.spans in the prepared trace"),
    ("tubeoutput.rs/Move lines", "view: inspect the selected output.spans program_lines with paths=true"),
    ("tubeoutput.rs/Boundary lines", "view: inspect another printed cycle on the same prepared point"),
    ("tubeoutput.rs/Previous point", "view: inspect the preceding prepared point"),
    ("tubeoutput.rs/Next point", "view: inspect the next prepared point"),
    ("tubeoutput.rs/Previous restart", "view: preceding restart in trace[].restarts.decisions with paths=true"),
    ("tubeoutput.rs/Next restart", "view: following restart in trace[].restarts.decisions with paths=true"),
    ("tubeoutput.rs/Restart line", "view: inspect the source program at trace[].restarts.decisions[].line"),
    ("tubeoutput.rs/LT8 machine", "tube-bpf"),
    ("tubeoutput.rs/LT8 output", "tube-bpf"),
    ("tubeoutput.rs/Previous bar", "tube-program"),
    ("tubeoutput.rs/Next bar", "tube-program"),
    ("tubeoutput.rs/Save review…", "tube-program"),
    // --- Jobs screen ---
    ("Tube parts/New tube\npart", "tube-add"),
    ("Tube parts/Open in\nPart 3D", "tube-info"),
    ("jobs.rs/Sheet parts", "info"),
    ("jobs.rs/Tube parts", "tube-info"),
    ("jobs.rs/New tube part", "tube-add"),
    ("jobs.rs/Add sheet part", "add-shape"),
    ("jobs.rs/Switch to 2D cutting", "view: use the sheet operations on the same job"),
    ("jobs.rs/Open in Part 3D", "tube-info"),
    ("jobs.rs/Part 3D", "tube-info"),
    ("Nest/Nest\nsheets", "nest"),
    ("Output/Export\nsheets", "export"),
    ("Jobs/Program\nstatus", "program-status"),
    ("status.rs/Tube reviews…", "program-status"),
    ("status.rs/Sheet export…", "program-status"),
    ("status.rs/LT8 settings…", "program-status"),
    ("status.rs/Status machine", "program-status"),
    ("status.rs/Status grade", "program-status"),
    ("status.rs/Process choices", "program-status"),
    ("status.rs/Check programs", "program-status"),
    ("status.rs/Check again", "program-status"),
    ("status.rs/Change selection", "view: return to the selected files"),
    ("status.rs/Clear selection", "view: clear the selected files"),
    ("Jobs/New\njob", "new"),
    ("Jobs/Copy\njob", "gui: copy the .snjob file, then rename"),
    ("Jobs/Save\njob", "gui: every change is saved to the job file"),
    ("Jobs/Open\njob", "gui: name the job file in each call"),
    ("Status line/Show labor\nticket", "view: include the selected product’s labor ticket in the status bar"),
    ("Import/Import\ndrawings", "import-drawing"),
    ("Nest/Nest\nall", "nest"),
    ("Nesting/Open CNC\nprogram", "import-program"),
    ("Output/Times and\ncosts", "info"),
    ("Output/Export\nCNC", "export"),
    ("Output/Nest report\nPDF", "nest-report"),
    ("Output/Send\nnest", "todo: [AGT-7] send the nesting back to the order system"),
    ("CNC/Send\nnest", "todo: [AGT-7] send the nesting back to the order system"),
    ("Products/Add\nproduct", "add-shape"),
    ("Products/Parts from\nlibrary", "part-library"),
    ("Products/Delete\nproduct", "remove-part"),
    ("Library/Library", "library"),
    ("Library/Save to\nlibrary", "library"),
    ("Database/Connections", "gui: settings are changed in the app"),
    ("Database/Browse\ndatabase", "todo: [AGT-4] read-only Lantek SQL database browser (Windows)"),
    ("ERP / MES/Send\nnest", "todo: [AGT-7] send the nesting back to the ERP/MES (Fulcrum); the window does it (erpui.rs)"),
    ("main.rs/Mark as reviewed", "gui: ending the review of a job an agent prepared is a programmer's choice in the window (AG10); an agent asks for it (work-order mode=status says how)"),
    // --- Nesting screen: Home ---
    ("main.rs/Open folder", "gui: open the output directory in the file manager"),
    ("dbbrowse.rs/Connection…", "gui: edit the local database connection"),
    ("repeatui.rs/Recent jobs", "part-library"),
    ("repeatui.rs/Frequently used", "part-library"),
    ("repeatui.rs/All parts", "part-library"),
    ("repeatui.rs/Repeat quantities", "part-library"),
    ("repeatui.rs/Find parts", "part-library"),
    ("repeatui.rs/This job", "part-library"),
    ("repeatui.rs/Refresh", "part-library"),
    ("repeatui.rs/Matching setup", "part-library"),
    ("repeatui.rs/Favorites", "view: local search and selection preferences"),
    ("repeatui.rs/Include history", "part-library"),
    ("repeatui.rs/Clear quantities", "view: local search and selection preferences"),
    ("repeatui.rs/Add to job", "part-library"),
    ("repeatui.rs/Needs review", "part-library"),
    ("repeatui.rs/Use for repeats", "part-library"),
    ("repeatui.rs/This job only", "part-library"),
    ("repeatui.rs/Transfer matching technology", "part-library"),
    ("repeatui.rs/Part, revision, job, customer or machine", "part-library"),
    ("repeatui.rs/Find a job part", "part-library"),
    ("repeatui.rs/Quantity", "part-library"),
    ("repeatui.rs/Compare setup", "part-library"),
    ("repeatui.rs/Favorite on this PC", "view: local search and selection preferences"),
    ("ui_parts.rs/Part Library", "part-library"),
    ("ui_parts.rs/Review setup", "part-library"),
    ("ui_parts.rs/Review count", "part-library"),
    ("ui_parts.rs/Save part to library", "library"),
    ("ui_parts.rs/Delete part", "remove-part"),
    ("stockui.rs/List", "view: stock in a table"),
    ("stockui.rs/Tiles", "view: compare sheet and remnant shapes"),
    ("sheetlistui.rs/Move up", "sheet-list"),
    ("sheetlistui.rs/Move down", "sheet-list"),
    ("importui.rs/Up one folder", "view: go to the parent folder"),
    ("ui_parts.rs/List", "view: parts in a table"),
    ("ui_parts.rs/Tiles", "view: part thumbnails"),
    ("jobs.rs/List", "view: sheets in a table"),
    ("jobs.rs/Tiles", "view: sheet thumbnails"),
    ("jobs.rs/Open layout", "view: open the selected sheet on the nesting screen"),
    ("arrange_ui.rs/Slide left", "slide"),
    ("arrange_ui.rs/Slide down", "slide"),
    ("arrange_ui.rs/Slide up", "slide"),
    ("arrange_ui.rs/Slide right", "slide"),
    ("arrange_ui.rs/Explode", "spread"),
    ("arrange_ui.rs/Pull in", "spread"),
    ("arrange_ui.rs/Spread left", "spread"),
    ("arrange_ui.rs/Spread down", "spread"),
    ("arrange_ui.rs/Spread up", "spread"),
    ("arrange_ui.rs/Spread right", "spread"),
    ("Job/New job", "new"),
    ("erpui.rs/Refresh", "view: reload work orders from the configured integration"),
    ("importui.rs/Refresh drawings", "view: read the folder again"),
    ("importui.rs/Previous part", "view: show the previous part in the import preview"),
    ("importui.rs/Next part", "view: show the next part in the import preview"),
    ("Job/Open job", "gui: name the job file in each call"),
    ("Job/Save job", "gui: every change is saved to the job file"),
    ("Sheets/Previous\nsheet", "view: sheets are named by number"),
    ("Sheets/Next\nsheet", "view: sheets are named by number"),
    ("Sheets/Sheet\ncycles", "sheet-cycles"),
    ("Sheets/Sheet\nstock", "stock"),
    ("Nest/Sheet\nstock", "stock"),
    ("Nest/Re-nest\nsheet", "renest-sheet"),
    ("Insert/Add\npart", "add-shape"),
    ("Insert/Open\npart", "part-info"),
    ("Insert/Import\ndrawings", "import-drawing"),
    ("Edit/Undo", "undo"),
    ("Edit/Redo", "gui: undo again from the session history instead"),
    ("Modify/Collision", "gui: agents always place with collision checking on"),
    ("Modify/Snap", "gui: snapping only steers a mouse drag; agents give exact places (move, or slide to meet the next part)"),
    ("Modify/Copy part", "copy"),
    ("Modify/Copy pattern", "repeat"),
    ("Modify/Rotate 90°", "rotate"),
    ("Modify/Mirror", "mirror"),
    ("Modify/Remove part", "unplace"),
    ("Modify/Clear sheets", "clear-sheets"),
    ("Remnants/Compact\nto left", "compact"),
    ("Remnants/Cut off\nleftover", "remnant"),
    ("Show/Cutting\npath", "render"),
    ("Show/Part\nnumbers", "render"),
    ("Show/Sheet\ngrid", "view: show or hide the grid over the sheet"),
    ("Panes/CNC\nprogram", "program"),
    ("Panes/Times and\ncosts", "info"),
    ("Panes/Side\npanels", "view: show or hide docked and floating panels"),
    ("Zoom/Fit\nsheet", "view: fit the full sheet in the workspace"),
    // --- Nesting screen: Technology ---
    ("Lead-ins/Auto\nlead-ins", "leads"),
    ("Lead-ins/Delete\nlead-ins", "leads"),
    ("Lead-ins/Standard\nleads", "leads"),
    ("Lead-ins/Place\nlead-in", "lead-at"),
    // LE12: which cuts Auto and Delete lead-ins act on.
    ("techui.rs/All", "leads"),
    ("techui.rs/Holes", "leads"),
    ("techui.rs/Outline", "leads"),
    ("techui.rs/Smooth joins", "leads"),
    ("cutpanel.rs/All the same contours", "contour-tech"),
    ("bevelui.rs/Pick edges", "view: clicks on the part bevel its edges; `bevel` names them by number"),
    ("bevelui.rs/Clear bevels", "bevel"),
    ("bevelui.rs/Set the tilting head…", "view: opens Settings on this machine"),
    ("bevelui.rs/Remove lost bevels", "bevel"),
    ("bevelui.rs/Top", "bevel"),
    ("bevelui.rs/Bottom", "bevel"),
    ("bevelui.rs/One edge", "bevel"),
    ("bevelui.rs/All round", "bevel"),
    ("bevelui.rs/Matching holes too", "bevel"),
    ("settings_ui.rs/Cuts bevels", "todo: [TEC-37] machine settings are changed in the app only; `machines` reports how far the head tilts (BEV3)"),
    ("ui_parts.rs/may turn 90°", "edit-part"),
    // LE11: one lead removed on its card.
    ("partview.rs/Remove lead", "lead-edit"),
    ("Micro-joints/Auto\njoints", "joints"),
    ("Micro-joints/Delete\njoints", "joints"),
    ("Micro-joints/Place\nmicro-joint", "joint-at"),
    ("Micro-joints/Joint\nsettings", "tech-set"),
    ("Shred cutouts/Auto\nshred", "shred"),
    ("Shred cutouts/Delete\nshred", "shred"),
    ("Shred cutouts/Shred\npicked", "shred"),
    ("Loops/Auto\nloops", "loops"),
    ("Loops/Delete\nloops", "loops"),
    ("Cut technology/Own\ntechnology", "cut-tech"),
    ("Cut technology/Remove own\ntechnology", "cut-tech"),
    ("Cut technology/Quality\nby size", "cut-tech"),
    ("Cut technology/Paint\ncontours", "contour-tech"),
    ("Cut technology/Bevel", "bevel"),
    ("Text/Delete\ntexts", "text"),
    // --- Nesting screen: Machining, CNC, Simulation ---
    ("Manual cutting/Pick\nparts", "cut-order"),
    ("Manual cutting/Add\nselected", "cut-order"),
    ("Manual cutting/Pick\ncontours", "cut-order"),
    ("Manual cutting/Reverse\ndirection", "cut-order"),
    ("Manual cutting/Undo\npick", "cut-order"),
    ("Manual cutting/Clear", "cut-order"),
    ("Remnants & cut lines/Cut off\nleftover", "remnant"),
    ("Remnants & cut lines/Drop\nlayouts", "remnant"),
    ("Remnants & cut lines/Exact\nedge", "remnant"),
    ("Remnants & cut lines/Straight\nline", "remnant"),
    ("Remnants & cut lines/Semi-\nautomatic", "todo: [AGT-6] click a free area to make it a remnant (remline::semi_auto_lines) — needs a pick point; use remnant mode=line or cut-line meanwhile"),
    ("Remnants & cut lines/Rotate\nremnant", "todo: [AGT-6] turn or mirror an empty remnant sheet (RE26); sheet-change to another stock remnant meanwhile"),
    ("Remnants & cut lines/Draw\npath", "cut-line"),
    ("Remnants & cut lines/Delete\nline", "cut-line"),
    ("Machining/Machine\nall", "program"),
    ("CNC/CNC\nprogram", "program"),
    ("CNC/Machine\n& output", "machines"),
    ("CNC/Export\nCNC", "export"),
    ("CNC/Nest report\nPDF", "nest-report"),
    ("Simulate/Beginning", "render"),
    ("Simulate/Previous", "render"),
    ("Simulate/Next", "render"),
    ("Simulate/End", "render"),
    ("Simulate/Stop", "view: render shows the cut order, info the times"),
    ("Display/Simulation\nwindow", "view: show or hide playback controls below the sheet"),
    ("Display/Follow\nhead", "view: keep the cutting head visible during playback"),
    ("3D/3D\nview", "render"),
    ("3D/Lift cut\nparts", "render"),
    ("3D/See-through\nplate", "render"),
    ("sheetsim3d.rs/Iso", "render"),
    ("sheetsim3d.rs/Top", "render"),
    ("sheetsim3d.rs/Front", "render"),
    ("sheetsim3d.rs/Side", "render"),
    // --- Part drawing (Drawing module) ---
    ("Parts/Back to\nnesting", "view: switches screens"),
    ("Parts/Previous\npart", "view: parts are named by number"),
    ("Parts/Next\npart", "view: parts are named by number"),
    ("Grain/Turn\nleft", "turn-part"),
    ("Fix lines/Split at point", "break-elements"),
    ("Fix lines/Trim overhang", "break-elements"),
    ("Fix lines/Trim several", "break-elements"),
    ("Fix lines/Make corner", "break-elements"),
    ("Fix lines/Add bridge", "break-elements"),
    ("Grain/Turn\nright", "turn-part"),
    ("Grain/Lock", "edit-part"),
    ("Draw/Points", "part-measure"),
    ("Draw/Shapes", "todo: [DRW-1] drafting (greyed out in the app too)"),
    ("Draw/Delete\ngeometry", "todo: [DRW-1] drafting (greyed out in the app too)"),
    ("Edit geometry/Smooth", "smooth"),
    ("Edit geometry/Resize", "resize"),
    ("resizeui.rs/Resize", "resize"),
    ("smoothui.rs/Smooth the part", "smooth"),
    ("settings_ui.rs/Smooth every drawing when it is imported", "import-drawing"),
    ("Edit geometry/Modify", "todo: [DRW-1] drafting (greyed out in the app too)"),
    ("Edit geometry/Transform", "todo: [DRW-1] drafting (greyed out in the app too)"),
    ("Edit geometry/Figures", "todo: [DRW-1] drafting (greyed out in the app too)"),
    ("Check/Check\ngeometry", "part-info"),
    ("Measure/Orthogonal", "view: constrain free measuring points to the horizontal or vertical axis"),
    ("Measure/Points", "part-measure"),
    ("measureui.rs/Orthogonal", "view: squares free measuring clicks; part-measure takes exact points"),
    ("Macros/Macros", "todo: [NST-7] macros (greyed out in the app too)"),
    ("Help/Coming\nsoon", "view: list of unbuilt commands"),
    ("Machining/Machine\npart", "part-cut-order"),
    ("Machining/Clear\nmachining", "view: the part's machining is only shown or hidden"),
    ("Machining/Clear cut\norder", "view: the hand-picked order is cleared and the path hidden"),
    ("Standard shapes/Recognise\nshapes", "part-info"),
    ("Contours/Contours", "part-cut-order"),
    ("Contours/Cycles", "todo: [MAC-11] punch/milling cycles (greyed out in the app too)"),
    ("Settings/Options", "todo: [MAC-1] the Feed rates dialog and postprocessor words (greyed out in the app too); the speeds themselves come from the machine's files: machine-tech shows them"),
    ("Compensation/Kerf", "compensation"),
    ("Settings/Extraction", "todo: [MAC-6] component extraction (greyed out in the app too)"),
    ("Check/Current\nstatus", "part-info"),
    ("Check/Verify\nmachining", "verify"),
    ("Display/Parts", "view: move between drawings opened together"),
    ("Zoom/Zoom\nall", "view: fit the part and its cuts in the drawing area"),
    ("More/Steps", "view: inspect the list of planned step commands"),
    ("Dimension notes/Auto\ndimensions", "todo: [DRW-2] dimension notes on the part drawing"),
    ("Dimension notes/Delete", "todo: [DRW-2] dimension notes on the part drawing"),
    ("Texts/Texts", "text"),
    ("Texts/Modify", "todo: [DRW-3] move/edit one text (add/delete work through text)"),
    ("View/Texts and\ndimensions", "view: show or hide text and dimensions in the drawing"),
    ("Utilities/Bevels", "todo: [TEC-53] double and triple bevels (greyed out in the app too)"),
    ("Utilities/Contours", "todo: [DRW-4] contour utilities (greyed out in the app too)"),
    ("Utilities/Compare", "todo: [DRW-4] compare parts (greyed out in the app too)"),
    ("Utilities/Lifting", "todo: [DRW-4] lifting (greyed out in the app too)"),
    ("Contours/Manual Contours", "part-cut-order"),
    ("Contours/Automatic Contours", "part-info"),
    ("Contours/Parts", "part-info"),
    ("Contours/All Marks", "part-cut-order"),
    ("Contours/All Cut", "part-cut-order"),
    ("Contours/All Contours of one Quality", "part-cut-order"),
    // --- Settings → Materials (MA21): the page saves what the material
    // operation changes one at a time ---
    ("Settings → Materials/Add from standard", "material"),
    ("Settings → Materials/Add blank", "material"),
    ("Settings → Materials/Delete", "material"),
    ("Settings → Materials/Keep", "material"),
    ("settings_ui.rs/Save materials", "material"),
    ("Settings → Materials/Undo changes", "material"),
    ("Settings → Materials/Reset to defaults", "material"),
    ("Settings → Materials/Try again", "material"),
    ("Settings → Materials/Use standard", "material"),
    // --- Settings → Shop (SH5–SH7) ---
    ("Settings → Shop/Try again", "shop"),
    ("Settings → Shop/Start a shop here…", "setup"),
    ("Settings → Shop/Start the shop", "setup"),
    ("Settings → Shop/Add this PC", "shop"),
    ("Settings → Shop/Back up now", "shop"),
    ("Settings → Shop/Restore…", "gui: a person restores a backup, on the admin PC, after it asks once more (BK8); shop mode=restore refuses agents with the reason"),
    ("Settings → Shop/Save backup settings", "todo: [APP-16] agents see Keep and the second place in shop status but can't change them yet"),
    ("Settings → Shop/Join a shop…", "setup"),
    // --- Settings → Shop's Join a shop (SH10, SH14) ---
    ("startup.rs/Browse…", "view: picks the folder for the box; agents give it (setup join= or start=)"),
    ("startup.rs/Join the shop", "setup"),
    ("startup.rs/Leave that shop and join", "setup"),
    ("startup.rs/Join this shop instead", "setup"),
    ("startup.rs/Start working", "view: closes the Join a shop window"),
    // --- the set-up (SH17–SH21): an agent's set-up is `setup`, then `app-folders` ---
    ("setupui.rs/Get started", "view: the set-up's next screen"),
    ("setupui.rs/Continue", "view: the set-up's next screen"),
    ("setupui.rs/Back", "view: the set-up's screen before"),
    ("setupui.rs/Skip the rest", "view: closes the set-up; each of its screens is a page of Settings"),
    ("setupui.rs/Start a shop", "setup"),
    ("setupui.rs/Join a shop", "setup"),
    ("setupui.rs/Just this PC", "gui: this PC keeps its own Library, in the default place; agents work in the Library this PC's settings name"),
    ("setupui.rs/Start the shop", "setup"),
    ("setupui.rs/Make a Library there and start the shop", "gui: a new Library is made only after a person says yes (LB12); setup start= needs a Library there"),
    ("setupui.rs/Join the shop", "setup"),
    ("setupui.rs/Leave that shop and join", "setup"),
    ("setupui.rs/Join this shop instead", "setup"),
    ("setupui.rs/Use this PC only", "gui: this PC keeps its own Library, in the default place; agents work in the Library this PC's settings name"),
    ("setupui.rs/Browse…", "view: picks the folder or post file for the box"),
    ("setupui.rs/Bring machines over from Lantek Expert…", "todo: [APP-6a] machines are set up in the window only; agents read them with `machines` and `app-folders`"),
    ("setupui.rs/+ Add a machine", "todo: [APP-6a] machines are set up in the window only; agents read them with `machines` and `app-folders`"),
    ("setupui.rs/Remove this machine", "todo: [APP-6a] machines are set up in the window only; agents read them with `machines` and `app-folders`"),
    ("setupui.rs/Save and continue", "todo: [APP-16] agents see Keep and the second place in shop status but can't change them yet"),
    ("setupui.rs/Start working", "view: closes the set-up and opens the program; `app-folders` gives the same review"),
    ("Settings → Shop/Make this PC the admin PC", "gui: a person changes the admin PC, after a warning (SH7); shop mode=admin refuses agents with the reason"),
    // --- Settings → Agents (AG5–AG8): connecting an agent is a person's
    // choice on this PC; an agent that is connected already has every operation.
    ("agentsui.rs/Claude Desktop", "view: jump to setup instructions on the Agents page"),
    ("agentsui.rs/Claude Code", "view: jump to setup instructions on the Agents page"),
    ("agentsui.rs/Codex", "view: jump to setup instructions on the Agents page"),
    ("agentsui.rs/Cursor", "view: jump to setup instructions on the Agents page"),
    ("agentsui.rs/VS Code", "view: jump to setup instructions on the Agents page"),
    ("agentsui.rs/Windsurf", "view: jump to setup instructions on the Agents page"),
    ("agentsui.rs/Add it by hand", "view: show the settings block for manual setup"),
    ("agentsui.rs/Copy", "view: copies a command or settings block to paste into an agent"),
    ("Settings → Agents/Test the connection", "gui: starts `nestpro mcp` as an agent would; an agent connected to it is the same test"),
    ("Settings → Agents/Add to Claude Desktop", "gui: changes Claude Desktop's settings on this PC, a person's choice (AG6)"),
    ("Settings → Agents/Remove from Claude Desktop", "gui: changes Claude Desktop's settings on this PC, a person's choice (AG6)"),
    ("agentsui.rs/Look again", "view: reads Claude Desktop's settings again"),
    // --- updates on a PC of its own (UP11–UP14) ---
    ("Settings → Shop/Check now", "shop"),
    ("Settings → Shop/What's new", "shop"),
    ("Settings → Shop/Update when I close", "gui: installing an update is a person's choice, in the window (UP14); shop mode=updates says what is offered"),
    ("settings_ui.rs/What's new", "shop"),
    ("settings_ui.rs/Later", "view: puts the update banner away for this version (UP13)"),
    ("Settings → Shop/Check GitHub", "gui: on the admin PC a person asks GitHub for a release to try (UP15); no PC in a shop reads GitHub by itself, and shop mode=updates gives the shop version and what this PC installs"),
    ("Settings → Shop/Try on this PC", "gui: trying a release points this PC's Library at a copy of the shop and installs the release when the program closes, a person's choice on the admin PC (UP16); shop mode=updates says what this PC runs and installs"),
    ("Settings → Shop/Roll out to the shop…", "gui: rolling out is a person's, on the admin PC, after the warning (UP19, UP20); shop mode=rollout refuses agents with the reason"),
    ("Settings → Shop/{&format!(\"Roll back to {p}…\")}", "gui: rolling back is a person's, on the admin PC, after the warning (UP23, UP24); shop mode=rollback refuses agents with the reason"),
    ("Settings → Shop/Stop trying", "gui: ends this PC's trial and points its Library back at the shop, a person's choice (UP17); shop mode=updates says whether this PC is trying a release"),
    ("jobtree.rs/Keep the program open", "gui: cancels closing the window while a backup or restore runs (S2); agents have no window to close"),
    ("rolloutui.rs/Stop trying", "gui: ends this PC's trial and points its Library back at the shop, a person's choice (UP17); shop mode=updates says whether this PC is trying a release"),
    // --- labels built at run time ("{expression}") ---
    ("ERP / MES/{&format!(\"{}\\njobs\", p.name())}", "todo: [AGT-7] bring ERP work in as a job"),
    ("Text/Text on\nedge", "text"),
    ("Text/Place\ntext", "text"),
    ("Text/Add\ntext", "text"),
    // --- right-click menus and panel buttons ("file.rs/Label"; one entry covers each control with that label in the file) ---
    // APP-37: the workspace switcher; agents reach sheet parts and tube parts through their own operations.
    ("ui_parts.rs/2D cutting", "view: agents work on sheet parts with the sheet operations in any session"),
    ("ui_parts.rs/Tube cutting", "view: agents work on tube parts with tube-add, tube-feature, tube-info in any session"),
    // Tube cutting's Part 3D tab (TUB-4, TUB-6, TUB-19).
    ("tubeui.rs/Edit part", "tube-change"),
    ("spacing.rs/Minimum web", "tube-clearance"),
    ("weld.rs/Weld position", "tube-clearance"),
    ("weld.rs/Weld angle", "tube-clearance"),
    ("weld.rs/Weld across", "tube-clearance"),
    ("weld.rs/Keep clear", "tube-clearance"),
    ("weld.rs/Find position", "tube-clearance"),
    ("spacing.rs/First opening", "view: select web.closest.first in tube-info"),
    ("spacing.rs/Second opening", "view: select web.closest.second in tube-info"),
    ("tubeui.rs/Copy part", "tube-change"),
    ("revision.rs/Turn with cuts", "tube-change"),
    ("revision.rs/Keep faces", "tube-change"),
    ("revision.rs/Reverse ends", "tube-change"),
    ("revision.rs/Measure from the right end", "tube-change"),
    ("revision.rs/Create copy", "tube-change"),
    ("revision.rs/Apply changes", "tube-change"),
    ("tubeui.rs/Remove tube part", "tube-remove"),
    ("tubeui.rs/Add tube part", "tube-add"),
    ("tubeui.rs/Section", "tube-add"),
    ("tubeui.rs/Name", "tube-add"),
    ("tubeui.rs/Diameter", "tube-add"),
    ("tubeui.rs/Side", "tube-add"),
    ("tubeui.rs/Width", "tube-add"),
    ("tubeui.rs/Height", "tube-add"),
    ("tubeui.rs/Wall", "tube-add"),
    ("tubeui.rs/Corner radius", "tube-add"),
    ("tubeui.rs/Side radius", "tube-info"),
    ("tubeui.rs/Length", "tube-add"),
    ("tubeui.rs/Quantity", "tube-add"),
    ("tubeui.rs/Root radius", "tube-add"),
    ("tubeui.rs/Toe radius", "tube-add"),
    ("tubeui.rs/Face", "tube-feature"),
    ("tubeui.rs/Kind", "tube-feature"),
    ("tubeui.rs/Angle", "tube-feature"),
    ("tubeui.rs/Around", "tube-feature"),
    ("tubeui.rs/Fixed head", "tube-feature"),
    ("tubeui.rs/Along", "tube-feature"),
    ("tubeui.rs/Across", "tube-feature"),
    ("tubeui.rs/Leg end radius", "tube-end"),
    ("tubeui.rs/Setback", "tube-end"),
    ("tubeui.rs/End start positions", "view: expand start_at_mm in tube-info"),
    ("tubeui.rs/Set left start", "tube-end"),
    ("tubeui.rs/Set right start", "tube-end"),
    ("tubeui.rs/Start distance", "tube-end"),
    ("tubeui.rs/Choose by setback", "tube-end"),
    ("tubeui.rs/Start setback", "tube-end"),
    ("tubeui.rs/Corner runs", "view: inspect each corner_run_mm in tube-info"),
    ("tubeui.rs/Left corner run", "tube-end"),
    ("tubeui.rs/Right corner run", "tube-end"),
    ("tubeui.rs/Corner distance", "tube-end"),
    ("tubeui.rs/Left radial", "tube-end"),
    ("tubeui.rs/Right radial", "tube-end"),
    ("tubeui.rs/End profiles", "view: expand developed end coordinates in tube-info"),
    ("tubeui.rs/Apply profile", "tube-end"),
    ("tubeui.rs/Square end", "tube-end"),
    ("tubeui.rs/Tongues and notches", "view: expand the editable step list in tube-info"),
    ("tubeui.rs/Add tongue", "tube-end-step"),
    ("tubeui.rs/Add notch", "tube-end-step"),
    ("tubeui.rs/Step face", "tube-end-step"),
    ("tubeui.rs/Step type", "tube-end-step"),
    ("tubeui.rs/Step width", "tube-end-step"),
    ("tubeui.rs/Step depth", "tube-end-step"),
    ("tubeui.rs/Step across", "tube-end-step"),
    ("tubeui.rs/Step around", "tube-end-step"),
    ("tubeui.rs/Remove step", "tube-end-step"),
    ("tubeui.rs/Land", "tube-end"),
    ("tubeui.rs/Chamfer", "tube-end"),
    ("tubeui.rs/Add feature", "tube-feature"),
    ("tubeui.rs/Set entry", "tube-feature-change"),
    ("tubeui.rs/Entry angle", "tube-feature-change"),
    ("tubeui.rs/Lead type", "tube-feature-change"),
    ("tubeui.rs/Lead radius", "tube-feature-change"),
    ("tubeui.rs/Lead sweep", "tube-feature-change"),
    ("tubeui.rs/Lead length", "tube-feature-change"),
    ("tubeui.rs/Lead angle", "tube-feature-change"),
    ("tubeui.rs/Lead midpoint", "tube-feature-change"),
    ("tubeui.rs/Clear lead reading", "tube-feature-change"),
    ("tubeui.rs/Set finish", "tube-feature-change"),
    ("tubeui.rs/Begin finish", "tube-feature-change"),
    ("tubeui.rs/Last span", "tube-feature-change"),
    ("tubeui.rs/Cap run", "tube-feature-change"),
    ("tubeui.rs/Nominal caps", "tube-feature-change"),
    ("tubeui.rs/Arc spacing", "tube-feature-change"),
    ("tubeui.rs/Nominal wall", "tube-feature-change"),
    ("tubeui.rs/Short returns", "tube-feature-change"),
    ("tubeui.rs/Clear returns", "tube-feature-change"),
    ("tubeui.rs/Clear wrap", "tube-feature-change"),
    ("tubeui.rs/Wrapped sides", "tube-feature-change"),
    ("tubeui.rs/Clear spacing", "tube-feature-change"),
    ("tubeui.rs/Clear guide", "tube-feature-change"),
    ("tubeui.rs/Clear reading", "tube-feature-change"),
    ("tubeui.rs/Join along bar", "tube-feature-change"),
    ("tubeui.rs/Arc angles", "tube-feature-change"),
    ("tubeui.rs/First join", "tube-feature-change"),
    ("tubeui.rs/Second join", "tube-feature-change"),
    ("tubeui.rs/Extra stops", "tube-feature-change"),
    ("tubeui.rs/First stop", "tube-feature-change"),
    ("tubeui.rs/Second stop", "tube-feature-change"),
    ("tubeui.rs/Tabs", "tube-feature-change"),
    ("tubeui.rs/Tab width", "tube-feature-change"),
    ("tubeui.rs/First tab", "tube-feature-change"),
    ("tubeui.rs/Individual tabs", "tube-feature-change"),
    ("tubeui.rs/Tab centre", "tube-feature-change"),
    ("tubeui.rs/Optional tabs", "tube-feature-change"),
    ("tubeui.rs/Remove", "tube-feature-remove"),
    ("tubeui.rs/Fit", "view: fit the tube in the 3D view"),
    // The tube workbench (TUB-5, TUB-9, TUB-16, TUB-27).
    ("Feature/Face DXF", "tube-dxf"),
    ("tubeui.rs/View face", "render"),
    ("tubeui.rs/Face DXF…", "tube-dxf"),
    ("tubeface.rs/Fallback units", "tube-dxf"),
    ("tubeface.rs/Face", "tube-dxf"),
    ("tubeface.rs/Around", "tube-dxf"),
    ("tubeface.rs/Fixed head", "tube-dxf"),
    ("tubeface.rs/Along", "tube-dxf"),
    ("tubeface.rs/Across", "tube-dxf"),
    ("tubeface.rs/Rotate", "tube-dxf"),
    ("tubeface.rs/Reference", "tube-dxf"),
    ("tubeface.rs/Mirror across length", "tube-dxf"),
    ("tubeface.rs/Cut", "tube-dxf"),
    ("tubeface.rs/Mark", "tube-dxf"),
    ("tubeface.rs/Leave out", "tube-dxf"),
    ("tubeface.rs/Read again", "tube-dxf"),
    ("tubeface.rs/Add to part", "tube-import-dxf"),
    ("Feature/Mark", "tube-label"),
    ("tubeui.rs/Mark text","tube-label"),
    ("tubeui.rs/Text height","tube-label"),
    ("tubeui.rs/Text angle","tube-label"),
    ("tubeui.rs/Add label","tube-label"),
    ("tubeui.rs/Point number","view: select a vertex from a mark or contour in tube-info"),
    ("tubeui.rs/Contour points","view: expand the vertex list from tube-info"),
    ("tubeui.rs/Use points","tube-feature-change"),
    ("tubeui.rs/Split length","tube-feature-change"),
    ("tubeui.rs/Split scrap","view: show the tube-split controls for this opening"),
    ("tubeui.rs/Split across","tube-split"),
    ("tubeui.rs/Split face","tube-split"),
    ("tubeui.rs/End gap","tube-split"),
    ("tubeui.rs/Add scrap split","tube-split"),
    ("tubeui.rs/Point along","tube-feature-change"),
    ("tubeui.rs/Point across","tube-feature-change"),
    ("tubeui.rs/Join spans here","tube-feature-change"),
    ("tubeui.rs/Chord start","tube-feature-change"),
    ("tubeui.rs/Half CAM gauge","tube-feature-change"),
    ("tubeui.rs/Clear heights","tube-feature-change"),
    ("tubeui.rs/Close stroke","tube-feature-change"),
    ("tubeui.rs/Add point","tube-feature-change"),
    ("tubeui.rs/Drop point","tube-feature-change"),
    ("Feature/Pattern", "tube-pattern"),
    ("pattern.rs/Exact positions", "tube-pattern"),
    ("pattern.rs/Along (mm)", "tube-pattern"),
    ("pattern.rs/Stations", "tube-pattern"),
    ("pattern.rs/Pitch along", "tube-pattern"),
    ("pattern.rs/Rows", "tube-pattern"),
    ("pattern.rs/Spacing", "tube-pattern"),
    ("pattern.rs/Full ring", "tube-pattern"),
    ("pattern.rs/Advance", "tube-pattern"),
    ("pattern.rs/Shift even stations only", "tube-pattern"),
    ("pattern.rs/Reverse even stations", "tube-pattern"),
    ("pattern.rs/Change even row count", "tube-pattern"),
    ("pattern.rs/Even rows", "tube-pattern"),
    ("pattern.rs/First picks", "tube-pattern"),
    ("pattern.rs/Pair on opposite wall", "tube-pattern"),
    ("pattern.rs/Apply pattern", "tube-pattern"),
    ("pattern.rs/Show pick", "view: highlight a placement on the pattern preview"),
    ("Feature/Hole", "tube-feature"),
    ("Feature/Slot", "tube-feature"),
    ("Feature/Rectangle", "tube-feature"),
    ("Feature/Remove feature", "tube-feature-remove"),
    ("Cut order/Auto order", "tube-order"),
    ("order.rs/Shorter travel", "tube-order"),
    ("order.rs/Less rotation", "tube-order"),
    ("order.rs/Hold features", "tube-order"),
    ("order.rs/Drawing only", "tube-order"),
    ("order.rs/LT8 settings…", "tube-order"),
    ("order.rs/Order material", "tube-order"),
    ("order.rs/Order machine", "tube-order"),
    ("order.rs/Tools and process choices", "view: tube-order accepts the same process and tool choices as tube-lt8"),
    ("order.rs/Apply order", "tube-order"),
    ("Cut order/Cut earlier", "tube-order"),
    ("Cut order/Cut later", "tube-order"),
    ("tubeui.rs/Cut earlier", "tube-order"),
    ("tubeui.rs/Cut later", "tube-order"),
    ("Tube view/Stock\nproperties", "tube-section"),
    ("tubeui.rs/Stock properties", "tube-section"),
    ("stock.rs/Balance and weight", "view: tube-section includes the balance centre and gross weight"),
    ("stock.rs/Outline edges", "view: tube-section includes the material outline"),
    ("stock.rs/Section edge", "view: tube-section lists every edge, length and arc"),
    ("stock.rs/Resting line", "view: tube-section lists every resting line and both contact points"),
    ("Tube view/Full view", "view: expand the model and hide the side panels"),
    ("Tube view/Unrolled", "view: agents draw the faces laid out flat with render tube=… view=unrolled"),
    ("tubeui.rs/Hide", "view: agents draw the faces laid out flat with render tube=… view=unrolled"),
    ("tubeui.rs/Panels", "view: leave the full view and restore the side panels"),
    ("tubeui.rs/Iso", "view: show the tube in isometric view"),
    ("tubeui.rs/Front", "view: agents draw the part from the front with render tube=…"),
    ("tubeui.rs/Top", "view: look down on the tube from above"),
    ("tubeui.rs/End", "view: inspect the cross-section with render tube=… view=end"),
    ("tubeui.rs/1×", "view: agents draw a moment of the cutting run with render tube=… run=<seconds>; tube-info gives each cut's times"),
    ("tubeui.rs/4×", "view: agents draw a moment of the cutting run with render tube=… run=<seconds>; tube-info gives each cut's times"),
    ("tubeui.rs/10×", "view: agents draw a moment of the cutting run with render tube=… run=<seconds>; tube-info gives each cut's times"),
    ("ui_parts.rs/Nest this sheet again", "renest-sheet"),
    // JS1–JS10: adding sheets, the sheet tree and the "Nest all will use" bar.
    // JS11: Add sheets puts the sheets the job has on its sheet list; ticked, empty sheets to fill by hand.
    ("ui_parts.rs/Add sheets…", "sheet-list"),
    ("ui_parts.rs/Remove this sheet", "sheet-delete"),
    ("ui_parts.rs/Take the parts off", "sheet-empty"),
    ("sheetlistui.rs/+ Sheet", "sheet-list"),
    ("sheetlistui.rs/Remove from the list", "sheet-list"),
    ("sheetlistui.rs/Type a size instead", "view: switches the Add sheets window to its size half"),
    ("sheetlistui.rs/Done", "gui: closes the Add sheets window"),
    ("sheetlistui.rs/Swap length and width", "gui: swaps the typed length and width before adding (sheet-list mode=add w= h=)"),
    ("sheetlistui.rs/As many as needed", "sheet-list"),
    ("sheetlistui.rs/Add empty sheets for manual placement", "sheet-add"),
    ("ui_parts.rs/Cycles…", "sheet-cycles"),
    ("stockui.rs/Repeat identical layouts as sheet cycles", "nest"),
    // JS12: the order the job's sheet list is taken in (nest list_order=best|listed).
    ("stockui.rs/Use the job's sheets in the order that wastes least", "nest"),
    // JS15: the sheets added by hand become counts on the job's sheet list.
    ("ui_parts.rs/Make the added sheets a sheet count", "sheet-list"),
    // Settings → Machines → Pick quality by size (CQ9): agents read the rows (`qualities`).
    ("settings_ui.rs/Turn on", "todo: [MAC-127] posts are turned on or off in the app only; `posts` lists them"),
    ("settings_ui.rs/Turn off", "todo: [MAC-127] posts are turned on or off in the app only; `posts` lists them"),
    // BV61: a ByStar Fiber laser's switches: key=file (unit=file) gives the post file's value back.
    ("settings_ui.rs/Use the files' values for every switch", "machine-switches"),
    ("settings_ui.rs/Reset unit", "machine-switches"),
    ("settings_ui.rs/Reset to post value", "machine-switches"),
    ("settings_ui.rs/mm", "machine-switches"),
    ("settings_ui.rs/inch", "machine-switches"),
    ("settings_ui.rs/Add a machine", "todo: [MAC-127] machines are added in the app only; `posts` and `machines` list them"),
    ("settings_ui.rs/+ Add row", "todo: [TEC-37] machine settings are changed in the app only"),
    ("settings_ui.rs/By zone", "todo: [TEC-37] order a machine’s sheet by zones"),
    ("settings_ui.rs/Sheet list", "todo: [TEC-37] machine settings are changed in the app only; `machines` reports the sheet order in use (CO31)"),
    ("settings_ui.rs/Move row up", "todo: [TEC-37] machine settings are changed in the app only"),
    ("dock.rs/Reset panel layout", "view: restore the default panel positions on this PC"),
    // JX22–JX23: library mode=save-job for any edits, then job-folders mode=stage.
    ("jobs.rs/Open", "library"),
    ("jobs.rs/WIP", "view: job-folders mode=list shows the stage of each Library job"),
    ("jobs.rs/Saved", "view: job-folders mode=list shows the stage of each Library job"),
    ("jobs.rs/To WIP", "job-folders"),
    ("jobs.rs/Save in WIP", "job-folders"),
    ("jobs.rs/To Saved", "job-folders"),
    ("jobs.rs/Move to WIP", "job-folders"),
    ("jobs.rs/Move to Saved", "job-folders"),
    ("jobs.rs/Move jobs to Saved…", "library"),
    ("jobs.rs/Move jobs", "gui: confirm saving local jobs or changing the stage of a Library folder"),
    ("libtree.rs/Move jobs to Saved…", "job-folders"),
    ("libtree.rs/Move jobs to WIP…", "job-folders"),
    ("jobs.rs/Cut", "job-folders"),
    ("jobs.rs/Discard changes…", "gui: closes a job without writing local edits to the Library"),
    ("jobs.rs/Discard changes", "gui: confirms closing a job without saving"),
    ("jobs.rs/+ New", "new"),
    ("jobs.rs/Add nesting (new sheet)", "sheet-add"),
    ("jobs.rs/Save to library", "library"),
    ("jobs.rs/Copy", "gui: copy the .snjob file, then rename"),
    // A job's name, or (a week folder's) the week its jobs are in.
    ("jobs.rs/Change name", "rename"),
    ("jobs.rs/Delete…", "gui: remove a local job from WIP"),
    ("jobs.rs/…", "view: job actions menu"),
    ("jobs.rs/Delete from Library…", "library"),
    ("jobs.rs/Remove from WIP…", "gui: close the open file without deleting it"),
    ("jobs.rs/Remove from WIP", "gui: confirm closing the open file"),
    ("jobs.rs/Remove selected", "remove-part"),
    ("jobs.rs/Remove tube part", "tube-remove"),
    ("jobs.rs/Delete", "gui: an empty week folder of the window's open jobs"),
    ("jobs.rs/New job", "new"),
    ("jobs.rs/New folder", "gui: a job's week is set with rename week="),
    ("jobs.rs/Open part", "part-info"),
    ("jobs.rs/Delete product", "remove-part"),
    ("jobs.rs/Delete products", "remove-part"),
    // The Library's job and part trees (part-folders does the same for parts).
    ("libtree.rs/Cut", "job-folders"),
    ("libtree.rs/Delete", "job-folders"),
    ("libtree.rs/Change name", "job-folders"),
    ("libtree.rs/New folder", "job-folders"),
    ("libtree.rs/Refresh", "view: every call reads the Library again"),
    ("libui.rs/Add to job", "library"),
    ("libui.rs/Cut", "part-folders"),
    ("libui.rs/Delete from the library", "library"),
    ("libui.rs/Delete…", "library"),
    // Feedback (FB1–FB10)
    ("ui_parts.rs/Feedback", "feedback"),
    ("settings_ui.rs/Find settings", "view: filter the Settings navigation by page or task"),
    ("settings_ui.rs/Find a key, gesture or action", "view: filter keyboard and mouse shortcuts"),
    ("settings_ui.rs/On this page", "view: navigate to a section of the current settings page"),
    ("settings_ui.rs/Back to top", "view: return to the start of the page"),
    ("settings_ui.rs/Dismiss", "view: clear the settings message"),
    ("ui_parts.rs/All settings…", "view: open Settings"),
    ("ui_parts.rs/Browse database", "view: inspect tables in the database browser"),
    ("main.rs/Browse for a job file…", "gui: choose a job file with the system file picker"),
    ("main.rs/Library…", "library"),
    ("erpui.rs/Test connection", "gui: a person tests the credentials entered on this PC"),
    ("erpui.rs/Job, customer, item or work order", "work-orders"),
    ("erpui.rs/Settings…", "view: open the ERP / MES connector page"),
    ("erpui.rs/Map work stations…", "view: open the operation and equipment mappings"),
    ("erpui.rs/Select all", "view: select waiting work in this group"),
    ("erpui.rs/Clear", "view: clear the selection of waiting work"),
    ("erpui.rs/Forget work order", "todo: [AGT-7] detach the work order before sending a new nest"),
    ("erpui.rs/Forget", "gui: clear the local session and remembered token"),
    ("erpui.rs/Sheet & plate", "view: limit the waiting work shown in the connector"),
    ("erpui.rs/Finished too", "work-orders"),
    ("erpui.rs/Show in the Jobs ribbon", "gui: show the connector in this PC’s ribbon"),
    ("settings_ui.rs/Browse…", "gui: browse for a file or folder on this PC"),
    ("settings_ui.rs/Ask again", "gui: clear this session’s remembered answer about technology changes"),
    ("settings_ui.rs/Use example", "gui: set the local drawing name pattern to the example"),
    ("settings_ui.rs/Drawing commands coming soon…", "view: inspect commands planned for the drawing screen"),
    ("settings_ui.rs/Light", "view: use the light theme on this PC"),
    ("settings_ui.rs/Dark", "view: use the dark theme on this PC"),
    ("settings_ui.rs/Follow system", "view: follow this PC’s light or dark appearance"),
    ("settings_ui.rs/Orange", "view: choose Orange for the active desktop theme on this PC"),
    ("settings_ui.rs/Copper", "view: choose Copper for the active desktop theme on this PC"),
    ("settings_ui.rs/Gold", "view: choose Gold for the active desktop theme on this PC"),
    ("settings_ui.rs/Leaf", "view: choose Leaf for the active desktop theme on this PC"),
    ("settings_ui.rs/Teal", "view: choose Teal for the active desktop theme on this PC"),
    ("settings_ui.rs/Blue", "view: choose Blue for the active desktop theme on this PC"),
    ("settings_ui.rs/Violet", "view: choose Violet for the active desktop theme on this PC"),
    ("settings_ui.rs/Rose", "view: choose Rose for the active desktop theme on this PC"),
    ("settings_ui.rs/Silver", "view: choose Silver for the active desktop theme on this PC"),
    ("settings_ui.rs/Accent hex", "view: edit the active desktop accent on this PC"),
    ("Settings → Appearance/Apply color", "view: apply a custom accent on this PC"),
    ("Settings → Appearance/Reset color", "view: restore this theme’s default accent"),
    ("ui_parts.rs/Dark mode", "view: switch between light and dark on this PC"),
    ("settings_ui.rs/Copy list", "view: copy keyboard shortcuts to the clipboard"),
    ("settings_ui.rs/+ New connection", "gui: configure a local database connection"),
    ("settings_ui.rs/Import from Lantek…", "todo: [APP-6a] import this PC’s machine and database configuration"),
    ("settings_ui.rs/Open database…", "view: open the database browser"),
    ("settings_ui.rs/+ New machine", "todo: [MAC-127] create a machine on the selected post"),
    ("settings_ui.rs/Import…", "gui: select an installation folder for this PC"),
    ("settings_ui.rs/Connections…", "view: open the database settings"),
    ("settings_ui.rs/Forget", "gui: forget a password on this PC"),
    ("settings_ui.rs/Try again", "gui: retry the Library check on this PC"),
    ("settings_ui.rs/Make a new Library here…", "gui: confirm the location for a new Library"),
    ("settings_ui.rs/Ask before changing a part that has technology", "gui: local interaction and start-up preferences for this PC"),
    ("settings_ui.rs/Warn when opening a job someone else has in use", "gui: local interaction and start-up preferences for this PC"),
    ("settings_ui.rs/Allow opening it anyway", "gui: local interaction and start-up preferences for this PC"),
    ("settings_ui.rs/Start with the example jobs (takes effect next start)", "gui: local interaction and start-up preferences for this PC"),
    ("settings_ui.rs/Load them at start-up when the connection can sign in by itself (Windows account or remembered password)", "gui: local interaction and start-up preferences for this PC"),
    ("settings_ui.rs/Show them greyed out in the ribbons", "gui: local interaction and start-up preferences for this PC"),
    ("settings_ui.rs/Snap dragged parts to one part gap from a neighbour or to the margin (hold Alt while dragging to place freely)", "gui: local interaction and start-up preferences for this PC"),
    ("settings_ui.rs/Show the part gap as a dashed outline around parts being dragged", "gui: local interaction and start-up preferences for this PC"),
    ("settings_ui.rs/Ctrl + 1/5/0/3/4/9 turn clockwise (off: counter-clockwise)", "gui: local interaction and start-up preferences for this PC"),
    ("settings_ui.rs/Show the turn bar under selected parts (turn by the step, type an angle, choose the step)", "gui: local interaction and start-up preferences for this PC"),
    ("settings_ui.rs/keep leading zeros (N00010)", "todo: [MAC-127] edit the machine’s post preferences"),
    ("settings_ui.rs/flip X", "todo: [MAC-127] edit the machine’s post preferences"),
    ("settings_ui.rs/flip Y", "todo: [MAC-127] edit the machine’s post preferences"),
    ("settings_ui.rs/full circle as one G2/G3", "todo: [MAC-127] edit the machine’s post preferences"),
    ("settings_ui.rs/Reverse every other pass", "todo: [TEC-37] edit the machine’s cut order"),
    ("settings_ui.rs/Before a nearby big hole", "todo: [TEC-37] edit the machine’s cut order"),
    ("settings_ui.rs/Update the lists and open jobs by themselves", "gui: local interaction and start-up preferences for this PC"),
    ("jobs.rs/Find job or folder…", "view: filter the job explorer and clear the search"),
    ("jobs.rs/+ Add product", "add-shape"),
    ("jobs.rs/Nest all", "nest"),
    ("ui_parts.rs/Export DXF", "export-part-dxf"),
    ("ui_parts.rs/Open part", "part-info"),
    ("ui_parts.rs/may be flipped", "edit-part"),
    ("ui_parts.rs/part's own", "cut-tech"),
    ("ui_parts.rs/Search parts…", "view: filter part tiles or rows and select a reference with Enter"),
    ("ui_parts.rs/New part", "add-shape"),
    ("ui_parts.rs/Copy", "program"),
    ("cyclesui.rs/Apply cycles", "sheet-cycles"),
    ("v44.rs/Verify", "verify"),
    ("v44.rs/Check safe distance", "verify"),
    ("v44.rs/Verify machining in all sheets", "verify"),
    ("v44.rs/Verify machining in current sheet", "verify"),
    ("dropsui.rs/Drop sizes…", "view: open the standard drop sizes in stock options"),
    ("dropsui.rs/Cut off leftover uses standard drops", "gui: use standard drops by default on this PC"),
    ("partview.rs/Find drawing by reference", "view: select an open drawing by its part reference"),
    ("tubeui.rs/Find tube by reference", "view: select a tube part and reveal its cut sequence"),
    ("barsui.rs/Find piece by reference", "view: select one position on a nested bar"),
    ("drawing.rs/Close list", "view: close the list of planned drawing commands"),
    ("drawing.rs/Show unavailable drawing commands on the ribbon", "view: show planned drawing tools in a disabled state"),
    ("techui.rs/Grid", "shred"),
    ("techui.rs/Cross", "shred"),
    ("techui.rs/This part", "view: limit the next technology commands to the selected part type"),
    ("techui.rs/All parts", "view: apply the next technology commands to every part type"),
    ("techui.rs/Joint", "tech-set"),
    ("techui.rs/Features", "joints"),
    ("techui.rs/Part", "joints"),
    ("techui.rs/Count", "joints"),
    ("techui.rs/Every", "joints"),
    ("techui.rs/Off", "joints"),
    ("techui.rs/How many", "view: review spacing and the machine's size rules for joints (TEC-9)"),
    ("techui.rs/Machine values", "todo: [TEC-9] edit the active machine’s micro-joint size rules"),
    ("techui.rs/No size rules", "todo: [TEC-9] edit the active machine’s micro-joint size rules"),
    ("techui.rs/None", "todo: [TEC-9] edit the active machine’s micro-joint size rules"),
    ("techui.rs/Any", "todo: [TEC-9] edit the active machine’s micro-joint size rules"),
    ("techui.rs/As Every contour", "todo: [TEC-9] edit the active machine’s micro-joint size rules"),
    ("stockui.rs/Stock", "view: show stock in the sheet stock window"),
    ("stockui.rs/Nesting options", "view: show nesting options in the sheet stock window"),
    ("stockui.rs/Sheet remnants", "view: show sheet remnants in the sheet stock window"),
    ("stockui.rs/Cutting line", "view: show cutting line in the sheet stock window"),
    ("stockui.rs/Standard drops", "view: show standard drops in the sheet stock window"),
    ("stockui.rs/+ New sheet", "stock"),
    ("stockui.rs/Create sheet…", "stock"),
    ("stockui.rs/Find reference", "stock"),
    ("stockui.rs/Inventory", "view: scroll to the selected sheet's inventory controls"),
    ("stockui.rs/Back to list", "view: return to the sheet reference filter"),
    ("stockui.rs/Show everything", "stock"),
    ("stockui.rs/Delete sheet…", "stock"),
    ("stockui.rs/Remove from stock", "stock"),
    ("stockui.rs/Add to stock", "stock"),
    ("stockui.rs/Locked", "stock"),
    ("stockui.rs/Keep parts over the edge", "todo: [AGT-53] agents refuse an overhanging placement"),
    ("stockui.rs/Remove", "gui: remove a size from local standard drop preferences"),
    ("stockui.rs/Nest on sheets from stock", "nest"),
    ("cutoff.rs/Semi-automatic method", "view: open methods for the semi-automatic remnant command"),
    ("cutoff.rs/Rotate or mirror", "view: open angles and mirrors for an empty remnant"),
    ("cutoff.rs/Remnant options…", "view: open remnant cutting line settings"),
    ("cutoff.rs/Round corners", "gui: choose rounding for remnant lines on this PC"),
    ("stockui.rs/+ Add a size", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Remnants before sheets", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Use remnants from nesting", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Use manually added remnants", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Use sheets with no stock left", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/When stock runs out, use the job's sheet size", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Look for the best sheet format", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Search for the best sheet combination", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Work with sheet references", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Generate remnants when you save", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Generate remnants with the completed sheets", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Prompt for references when generating remnants", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Preview a sheet reference pattern", "view: sample pattern only, new sheets still use an entered reference or a counter (STK-5)"),
    ("stockui.rs/Automatic remnant references", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Automatic mark", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Create the remnant line automatically after nesting", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Allow turning over the remnant", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Cutter radius", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Round the remnant line", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Cut the leftover into standard drops", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/When no standard drop fits, keep the leftover as one remnant", "gui: local stock and remnant preferences for this PC"),
    ("stockui.rs/Sheets", "stock"),
    ("stockui.rs/Remnants from nesting", "stock"),
    ("stockui.rs/Remnants by user", "stock"),
    ("stockui.rs/Empty (qty 0)", "stock"),
    ("stockui.rs/Save with remnants", "stock-book"),
    ("stockui.rs/Save without remnants", "todo: [AGT-18] book sheets without storing remnants for one save"),
    ("sheetlistui.rs/From stock", "sheet-list"),
    ("sheetlistui.rs/Enter a size", "sheet-list"),
    ("libui.rs/Library folder…", "view: open Folders settings"),
    ("libui.rs/Try again", "view: check Library availability again"),
    ("libui.rs/Folder…", "view: open Folders settings"),
    ("libui.rs/Rescan", "library"),
    ("libui.rs/Save open job", "library"),
    ("libui.rs/Add open job's products", "library"),
    ("libui.rs/Open", "library"),
    ("libui.rs/Open a job file…", "gui: open a file in the system file picker"),
    ("libui.rs/Jobs", "library"),
    ("libui.rs/Products", "library"),
    ("libui.rs/Name, reference or folder", "library"),
    ("libui.rs/Expand folders", "view: open all product folders"),
    ("filewatch.rs/Keep mine", "gui: decide how to reconcile an unsaved job with a changed file"),
    ("filewatch.rs/Reload from the file", "gui: decide whether to discard unsaved changes and reload from disk"),
    ("jobtree.rs/Close without saving", "gui: confirm discarding unsaved work in open jobs"),
    ("jobtree.rs/Go back and save", "gui: return to the affected jobs before closing"),
    ("inuseui.rs/Save mine as a copy", "library"),
    ("main.rs/Review issues", "verify"),
    ("main.rs/Export anyway", "export"),
    ("main.rs/Also send the nest to", "todo: [AGT-7] send the nesting back to the order system with its programs"),
    ("main.rs/Change folder…", "app-folders"),
    ("main.rs/Edit a copy", "edit-part"),
    ("main.rs/Edit this part (remove technology)", "edit-part"),
    ("main.rs/Use this answer for the rest of this session", "gui: remember the programmer’s answer to technology changes for this session"),
    ("main.rs/Keep nested sheets", "set-sheet"),
    ("main.rs/Remove nestings", "set-sheet"),
    ("importui.rs/Drawing options…", "gui: choose file naming rules for imports on this PC"),
    ("importui.rs/All settings…", "view: open Settings"),
    ("importui.rs/Show preview", "view: toggle reading a preview while browsing files"),
    ("importui.rs/Cut technology", "import-drawing"),
    ("importui.rs/Search this folder", "view: narrow the file list"),
    ("importui.rs/System dialog…", "gui: choose files with the system file picker"),
    ("dbbrowse.rs/Jobs", "view: show the job tree from a local read-only database connection"),
    ("dbbrowse.rs/All tables", "view: browse database tables read-only"),
    ("dbbrowse.rs/Find a job or folder", "view: filter jobs or folders in the database"),
    ("dbbrowse.rs/Find a table", "view: filter table names and descriptions"),
    ("jobs.rs/Connect", "gui: sign in to a database using the credentials configured on this PC"),
    ("drawing.rs/Add or change machines…", "view: open Settings to manage machines on this PC"),
    ("drawing.rs/CN compensation", "compensation"),
    ("drawing.rs/System compensation", "compensation"),
    ("partview.rs/Back to automatic", "lead-edit"),
    ("partview.rs/Edit matching holes", "lead-edit"),
    ("textedit.rs/Delete text", "todo: [AGT-16] delete one text on a part"),
    ("ui_parts.rs/Stock…", "stock"),
    ("ui_parts.rs/Any size in stock", "set-sheet"),
    ("ui_parts.rs/Group by attribute", "nest"),
    ("settings_ui.rs/Review restore…", "view: review a backup before deciding whether to restore the Library"),
    ("settings_ui.rs/Restore the Library", "gui: restoring a backup requires an explicit decision on the admin PC"),
    ("settings_ui.rs/Update when I close", "gui: the person at this PC schedules installation after closing the program"),
    ("libtree.rs/Paste", "job-folders"),
    ("jobs.rs/Delete job", "gui: remove a local open job after confirmation"),
    ("matpick.rs/Find a standard by name or code", "view: search material standards by code, name or group"),
    ("matpick.rs/Find a material…", "view: filter materials by name or alternate name"),
    ("main.rs/Find a recent job or folder", "view: search recent job files and Library records"),
    ("dock.rs/Floating", "view: keep this panel in its own window"),
    ("dock.rs/Docking", "view: dock this panel beside the work area"),
    ("dock.rs/Auto Hide", "view: fold the panel away when it loses focus"),
    ("tubeui.rs/+ New", "tube-add"),
    ("tubeui.rs/Parts", "view: show tube parts and the cut order on a compact display"),
    ("tubeui.rs/Details", "view: inspect a tube part and edit its cuts"),
    ("tubeui.rs/Unrolled", "view: show the flat tube faces on a compact display"),
    ("jobs.rs/Sheet nests", "view: show sheet layouts on a compact display"),
    ("jobs.rs/Preview", "view: preview the selected tube part on a compact display"),
    ("barsui.rs/Layouts", "view: show bar layouts on a compact display"),
    ("barsui.rs/Pieces", "view: inspect piece positions on the selected bar"),
    ("ui_parts.rs/Parts", "view: expand or collapse the parts tray"),
    ("settings_ui.rs/Post codes", "view: open the code list with the current filters"),
    ("settings_ui.rs/Filter codes", "view: return to the post switch filters"),
    ("settings_ui.rs/Program unit source", "view: show the program unit that determines B001"),
    ("settings_ui.rs/Technology table", "view: show technology columns for all cut qualities"),
    ("settings_ui.rs/View active machine", "view: inspect the current machine’s output without changing machines"),
    ("settings_ui.rs/Compression notices", "view: read the compression library notices"),
    ("settings_ui.rs/Preview file", "view: inspect one program file in the active machine’s package"),
    ("settings_ui.rs/Find a file by name or extension", "view: filter the active program’s file list"),
    ("settings_ui.rs/Find table switch", "view: show the operation mode or pierce switch without changing it"),
    ("settings_ui.rs/Find a switch or code", "view: find post settings by name, group or code"),
    ("settings_ui.rs/Changed here", "view: limit post settings to local overrides"),
    ("settings_ui.rs/Material, alias or standard", "view: search the draft material list, including alternate names and standards"),
    ("ui_parts.rs/Show ribbon", "view: restore the current workspace ribbon"),
    ("ui_parts.rs/Collapse ribbon", "view: give the job or drawing more room"),
    ("ui_parts.rs/Previous parts", "view: show the preceding page of part tiles"),
    ("ui_parts.rs/More parts", "view: show the next page of part tiles"),
    ("ui_parts.rs/Earlier commands", "view: scroll to earlier ribbon groups"),
    ("ui_parts.rs/More commands", "view: scroll to later ribbon groups"),
    ("ui_parts.rs/Part name or folder", "view: filter products in the Add product menu"),
    ("ui_parts.rs/All materials and sizes", "view: include Library products of a different material or thickness"),
    ("settings_ui.rs/Remove connection", "gui: confirm removing the selected local database profile"),
    ("settings_ui.rs/Remove connection…", "gui: review removal of the selected database profile on this PC"),
    ("settings_ui.rs/Remove machine", "todo: [APP-6a] confirm removing a machine from this PC"),
    ("settings_ui.rs/Remove machine…", "todo: [APP-6a] review removing a machine from this PC"),
    ("settings_ui.rs/Use this machine", "todo: [MAC-127] change this PC’s active machine for the open job"),
    ("settings_ui.rs/Use this connection", "gui: choose this PC’s active database connection"),
    ("main.rs/Nest all again", "nest"),
    ("ui_parts.rs/Browse library parts", "part-library"),
    ("ui_parts.rs/Show", "view: zoom to the next overlapping part or part outside the sheet"),
    ("erpui.rs/Details…", "view: open the order window on this job's work order and what the last send said"),
    ("erpui.rs/Material jobs", "view: switch among the open jobs for materials on the same work-order step"),
    ("erpui.rs/Open sheet nests", "view: show sheet setup for the linked job without running nesting"),
    ("erpui.rs/Remember", "gui: encrypt a connector token for this Windows account"),
    ("erpui.rs/Use this session", "gui: supply the current connection token in memory"),
    ("erpui.rs/All my machines", "view: reset the local filter on the work-order queue"),
    ("dock.rs/Hide", "view: hide a workspace panel"),
    ("drawing.rs/All Drill Cycles", "todo: [MAC-11] drilling cycles are unavailable"),
    ("drawing.rs/Modify compensation", "todo: [MAC-13] override compensation per contour"),
    ("drawing.rs/Use the machine's settings", "compensation"),
    ("partview.rs/Share lead", "lead-edit"),
    ("settings_ui.rs/Remember", "gui: encrypt the database password for this Windows account"),
    ("settings_ui.rs/Test server", "gui: test the selected database server on this PC"),
    ("settings_ui.rs/Any material", "todo: [TEC-37] edit machine quality rules by size"),
    ("settings_ui.rs/Use for the open job too", "set-sheet"),
    ("settings_ui.rs/Reset cut order", "todo: [TEC-37] reset this machine’s local cut order"),
    ("stockui.rs/Reduce stock", "stock"),
    ("sheetlistui.rs/−", "sheet-list"),
    ("sheetlistui.rs/+", "sheet-list"),
    ("main.rs/Questions", "work-order"),
    ("main.rs/Inspect part", "view: open the drawing for a uniquely named part without completing its review"),
    ("erpui.rs/This app, when a nest is sent", "gui: configure this connector’s work order ownership"),
    ("erpui.rs/Need review", "gui: configure new work orders for planner review"),
    ("erpui.rs/Approved", "gui: configure approval of new work orders"),
    ("erpui.rs/inches", "gui: set the connector’s units for drawings or reports"),
    ("erpui.rs/millimetres", "gui: set the connector’s units for drawings or reports"),
    ("settings_ui.rs/My Windows account", "gui: use Windows authentication for this PC’s database connection"),
    ("settings_ui.rs/SQL Server login", "gui: use a SQL login for this PC’s database connection"),
    ("settings_ui.rs/Columns", "todo: [TEC-37] set cut order by columns on this machine"),
    ("settings_ui.rs/Rows", "todo: [TEC-37] set cut order by rows on this machine"),
    ("settings_ui.rs/More posts", "view: open Settings to edit enabled posts"),
    ("ui_parts.rs/Sheet size, machine and spacing — Sheet tab", "view: open the sheet settings tab"),
    ("v44.rs/Current sheet", "verify"),
    ("v44.rs/All sheets", "verify"),
    ("v44.rs/Rule", "verify"),
    ("v44.rs/Jump to sheet", "view: focus a checked sheet and its findings"),
    ("jobs.rs/Import drawings", "import-drawing"),
    ("main.rs/Add sheet part", "add-shape"),
    ("main.rs/Import drawings", "import-drawing"),
    ("main.rs/Nest all", "nest"),
    ("main.rs/Add sheets…", "sheet-list"),
    ("partview.rs/Finish", "view: finish picking the cut order, keeping the contours already picked"),
    ("importui.rs/Change units…", "view: open display and import units in Settings"),
    ("settings_ui.rs/Reset", "gui: use the default folder or the built-in values for this local path"),
    ("settings_ui.rs/Move row down", "todo: [TEC-37] change which matching size rule takes precedence"),
    ("settings_ui.rs/Remove row", "todo: [TEC-37] remove a machine quality rule"),
    ("main.rs/Export programs", "export"),
    ("main.rs/Show sheet", "view: go from export review to a sheet needing attention"),
    ("stockui.rs/Switch job and use", "todo: [AGT-53] change job material and use the stock item together"),
    ("stockui.rs/Use on sheet", "sheet-change"),
    ("stockui.rs/Re-nest sheet", "todo: [AGT-53] try the same parts on a different stock item before changing sheets"),
    ("sheetlistui.rs/Add sheet", "sheet-list"),
    ("libui.rs/Add material", "material"),
    ("libui.rs/Save to empty Library", "library"),
    ("libui.rs/Reload theirs", "library"),
    ("libui.rs/Save mine as a copy", "library"),
    ("libui.rs/Save it again", "gui: confirm putting a record back after a Library restore"),
    ("libui.rs/Overwrite", "gui: review the newer version before replacing it. Agent saves stop on a conflict"),
    ("libui.rs/Keep mine", "gui: continue editing after a Library refresh"),
    ("libui.rs/Keep theirs", "gui: dismiss the conflict and leave the stored part unchanged"),
    ("libui.rs/Keep in job only", "gui: leave the restored Library unchanged"),
    ("libui.rs/Save mine under a new name", "gui: choose a free reference for a conflicting part. Agents can rename it before saving"),
    ("measureui.rs/Points", "view: choose how to snap a measuring point"),
    ("arrange_ui.rs/Place remaining", "repeat"),
    ("arrange_ui.rs/Add extras", "repeat"),
    ("erpui.rs/Import into a new job", "todo: [AGT-7] import selected open job operations from the waiting list"),
    ("erpui.rs/Send nest", "todo: [AGT-7] send one or several materials back to the order system"),
    ("importui.rs/Import drawings", "import-drawing"),
    ("dbbrowse.rs/Open or reload database", "gui: open the selected local database connection for reading"),
    ("textedit.rs/Apply text", "todo: [AGT-16] place a specific marking text at the picked location or along an element"),
    ("erpui.rs/Open work order", "work-order-open"),
    ("erpui.rs/Next work order", "work-orders"),
    ("erpui.rs/Open folder", "gui: open the programs' folder in the file manager"),
    ("erpui.rs/Load operations", "gui: load operations into the connector setup on this PC"),
    ("techui.rs/Apply example", "cut-tech"),
    ("ui_parts.rs/Options", "view: navigate to settings or the database browser"),
    ("feedbackui.rs/Save note", "feedback"),
    ("feedbackui.rs/Post on GitHub…", "feedback"),
    ("feedbackui.rs/Attach the open job", "feedback"),
    ("feedbackui.rs/Attach a picture of the window", "gui: an agent has no window to picture; feedback attach_job= sends a job"),
    ("feedbackui.rs/Show folder", "view: opens the saved note's folder; feedback gives its folder"),
    ("feedbackui.rs/Write a note…", "feedback"),
    // --- combo boxes that change the job (parity::JOB_COMBOS) ---
    ("Combo/Machine", "export"),
    ("Combo/Material", "set-sheet"),
    ("Combo/Gas", "set-sheet"),
    ("Combo/Nesting level", "set-sheet"),
    ("Combo/Part shape", "todo: [AGT-13] change a made-up part's shape"),
    ("Combo/Part grain", "edit-part"),
    ("Combo/Part cut quality", "tech-set"),
    ("Combo/Lead position", "leads"),
    ("Combo/Part text kind", "text"),
];

#[cfg(test)]
mod parity {
    use super::*;

    /// Ribbon commands found in the GUI sources, as "Group/Label".
    pub fn ribbon_commands() -> Vec<(String, String)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut out = vec![];
        // RP4: quantities, history and the tray badge have dynamic labels.
        for label in crate::repeatui::CONTROL_KEYS {
            out.push((label.to_string(),label.split('/').next().unwrap().into()));
        }
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "rs")).collect();
        files.sort();
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            let file = f.file_name().unwrap().to_string_lossy().to_string();
            let mut group = String::new();
            for line in text.lines() {
                // A group with a note after its name (ribbon_group_noted) is a group too.
                if let Some(g) = quoted_after(line, "ribbon_group(ui, ").or_else(|| quoted_after(line, "ribbon_group_noted(ui, ")) {
                    group = g;
                }
                // A Settings page's buttons: page_button(ui, "<page>", "<label>", …),
                // a label built at run time as "{expression}".
                if let Some(rest) = line.split_once("page_button(ui, \"").map(|x| x.1) {
                    if let Some((page, rest)) = rest.split_once('"') {
                        if let Some(label) = rest.strip_prefix(", ").and_then(|l| arg_label(l, 0)) {
                            out.push((format!("Settings → {page}/{label}"), file.clone()));
                        }
                    }
                }
                for call in ["ribbon_button(ui, Icon::", "ribbon_button_ex(ui, Icon::", "dropdown(ui, Icon::", "ribbon_small(ui, Icon::", "menu_item(ui, Icon::"] {
                    if let Some(rest) = line.split_once(call).map(|x| x.1) {
                        // The label after the icon: a literal, or what builds it
                        // at run time as "{expression}".
                        if let Some(at) = rest.find(", ") {
                            if let Some(label) = arg_label(rest, at + 2) {
                                out.push((format!("{group}/{label}"), file.clone()));
                            }
                        }
                    }
                }
            }
            // Combos that change the job: each one in JOB_COMBOS, found by its marker.
            for (f, marker, name) in JOB_COMBOS {
                if *f == file && text.contains(marker) {
                    out.push((format!("Combo/{name}"), file.clone()));
                }
            }
        }
        out.sort();
        out.dedup_by(|a, b| a.0 == b.0);
        out
    }

    /// The combo boxes that change the job (its machine, material, a part's
    /// grain…): (file, text that finds the combo in it, name). A new combo
    /// that changes the job goes here; GUI_MAP then needs "Combo/<name>".
    const JOB_COMBOS: &[(&str, &str, &str)] = &[
        ("drawing.rs", "from_id_salt((\"machine\"", "Machine"),
        ("matpick.rs", "from_id_salt((\"material_combo\"", "Material"),
        ("ui_parts.rs", "fn gas_combo(", "Gas"),
        ("ui_parts.rs", "from_id_salt(\"nest_level\")", "Nesting level"),
        ("ui_parts.rs", "pick_list(ui, \"shape_combo\"", "Part shape"),
        ("ui_parts.rs", "from_id_salt(\"part_grain\")", "Part grain"),
        ("ui_parts.rs", "from_id_salt(\"quality\")", "Part cut quality"),
        ("techui.rs", "self.position_pad(ui)", "Lead position"),
        ("techui.rs", "pick_list(ui, \"text_kind\"", "Part text kind"),
    ];

    /// The label argument starting at byte `at` of `s`: a string literal as
    /// shown, anything else (built at run time) as "{expression}".
    fn arg_label(s: &str, at: usize) -> Option<String> {
        let rest = s.get(at..)?;
        if let Some(lit) = rest.strip_prefix('"') {
            return Some(lit.split_once('"')?.0.replace("\\n", "\n"));
        }
        // Up to the argument's end: the next comma or the call's ')' outside brackets and strings.
        let end = arg_end(rest);
        let expr = rest[..end].trim();
        (!expr.is_empty()).then(|| format!("{{{expr}}}"))
    }

    /// Where the argument at the start of `s` ends.
    fn arg_end(s: &str) -> usize {
        let b = s.as_bytes();
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b',' | b')' => return i,
                b'(' | b'{' | b'[' => i = matching(s, i),
                b'"' => i = string_end(s, i),
                _ => {}
            }
            i += 1;
        }
        b.len()
    }

    /// The index of the closing bracket that matches the one at `open`
    /// (strings and char literals skipped); the end of `s` if none.
    fn matching(s: &str, open: usize) -> usize {
        let b = s.as_bytes();
        let mut depth = 0usize;
        let mut i = open;
        while i < b.len() {
            match b[i] {
                b'(' | b'{' | b'[' => depth += 1,
                b')' | b'}' | b']' => {
                    depth -= 1;
                    if depth == 0 {
                        return i;
                    }
                }
                b'"' => i = string_end(s, i),
                // A char literal ('"', '\'', '{'); a lifetime has no closing quote.
                b'\'' if b.get(i + 1) == Some(&b'\\') => i += s[i + 2..].find('\'').map_or(0, |k| k + 2),
                b'\'' if b.get(i + 2) == Some(&b'\'') => i += 2,
                _ => {}
            }
            i += 1;
        }
        b.len()
    }

    /// The index of the '"' that closes the string opening at `open`.
    fn string_end(s: &str, open: usize) -> usize {
        let b = s.as_bytes();
        let mut i = open + 1;
        while i < b.len() {
            match b[i] {
                b'\\' => i += 1,
                b'"' => return i,
                _ => {}
            }
            i += 1;
        }
        b.len()
    }

    /// Buttons, menu entries, picks and tick boxes outside the ribbon whose
    /// label is written out, as "file.rs/Label" (labels built at run time
    /// can't be found this way). The OK/Cancel kind of a dialog is left out.
    pub fn panel_controls() -> Vec<(String, String)> {
        // The set-up's own buttons and cards (setupui.rs) count too.
        const CALLS: &[(&str, bool)] = &[
            ("CollapsingHeader::new(", false),
            ("event_picker(ui, ", false), ("choose_tool(ui, ", false), ("lt8_choice(ui, ", false), ("lt8_size(ui, ", false), ("copy_field(ui, ", false), ("cope_size(ui, ", false),
            ("stock_field(ui, ", false), ("feature_field(ui, ", false),
            ("theme_choice(ui, ", false), ("theme_switch(ui, ", false),
            ("SaveChoice::new(", false), ("design::named_action(ui, ", false), ("design::named_primary(ui, ", false),
            ("design::named_button(ui, ", false), ("design::named_button_sized(ui, ", false),
            ("workspace_button(ui, ", false), ("title_button(ui, ", false), ("design::primary(ui, ", false),
            ("design::count_button(ui, ", false), ("design::danger(ui, ", false), ("design::choice(ui, ", false), ("preset(ui, ", false),
            ("design::menu(ui, ", false), ("design::action_link(ui, ", false), ("design::tab(ui, ", false), ("design::search(ui, ", true),
            ("design::reference_menu(ui, ", false), ("design::filtered_picker(ui, ", false), ("design::search_field(ui, ", true), ("design::search_input(ui, ", true), ("menu_row(ui, ", true), ("action_button(ui, ", false),
            ("view_button(ui, ", false), ("slide_button(ui, ", false), ("spread_button(ui, ", false), ("even_button(ui, ", false), ("mark_button(ui, ", false),
            (".button(", false), ("Button::new(", false), (".small_button(", false), (".menu_button(", false),
            (".selectable_value(", true), (".radio_value(", true), (".link(", false),
            (".selectable_label(", true), (".checkbox(", true), ("Checkbox::new(", true), ("wiz_primary(ui, ", false),
            ("wiz_secondary(ui, ", false), ("wiz_link(ui, ", false), ("way_card(ui, ", false),
            ("start_option(ui, ", false), ("job_tab(ui, ", false), ("job_route(ui, ", false), ("job_button(", false),
            ("scope_choice(ui, ", false), ("joint_tab(ui, ", false),
            ("widgets::picker_row(ui, ", false), ("pane_pick(ui, ", false), ("design::copy_button(ui, ", false),
            ("ribbon_switch(ui, ", false), ("page_step(ui, ", false), ("ribbon_options(ui, ", false),
        ];
        const DIALOG: &[&str] = &["OK", "Cancel", "Close", "Yes", "No", "✖", "×"];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut out: Vec<(String, String)> = vec![];
        // These labels come from the same tables that draw the controls.
        for (label, _) in crate::theme::ACCENTS {
            out.push((format!("settings_ui.rs/{label}"), "settings_ui.rs".into()));
        }
        out.push((format!("settings_ui.rs/{}", crate::settings_ui::ACCENT_FIELD), "settings_ui.rs".into()));
        for label in crate::agentsui::link_labels() {
            out.push((format!("agentsui.rs/{label}"), "agentsui.rs".into()));
        }
        // F46: the Export review's tick names the order system.
        out.push((crate::erpui::SEND_TICK.into(), "main.rs".into()));
        // RP4: quantities, history and the tray badge have dynamic labels.
        for label in crate::repeatui::CONTROL_KEYS {
            out.push((label.to_string(),label.split('/').next().unwrap().into()));
        }
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "rs")).collect();
        for sub in ["barsui", "tubeoutput", "tubeui"] {
            files.extend(std::fs::read_dir(dir.join(sub)).unwrap().flatten().map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "rs")));
        }
        files.sort();
        for f in files {
            let file = f.file_name().unwrap().to_string_lossy().to_string();
            if ["cli.rs", "mcp.rs"].contains(&file.as_str()) {
                continue;
            }
            let text = std::fs::read_to_string(&f).unwrap();
            for (call, skip_first) in CALLS {
                for (at, _) in text.match_indices(call) {
                    let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
                    if text[line_start..at].trim_start().starts_with("//") {
                        continue;
                    }
                    let mut rest = &text[at + call.len()..];
                    if *skip_first {
                        let Some(r) = after_first_arg(rest) else { continue };
                        rest = r;
                        if matches!(*call, ".selectable_value(" | ".radio_value(") {
                            let Some(label) = after_first_arg(rest) else { continue };
                            rest = label;
                        }
                    }
                    let rest = rest.trim_start();
                    let rest = rest.strip_prefix("RichText::new(").map_or(rest, str::trim_start);
                    let Some(label) = string_literal(rest) else { continue };
                    if label.trim().is_empty() || DIALOG.contains(&label.as_str()) {
                        continue;
                    }
                    let key = format!("{file}/{label}");
                    if !out.iter().any(|(k, _)| *k == key) {
                        out.push((key, file.clone()));
                    }
                }
            }
        }
        out
    }

    /// What follows the first argument of a call ("a, b)" → " b)").
    fn after_first_arg(s: &str) -> Option<&str> {
        let (mut depth, mut quoted, mut esc) = (0i32, false, false);
        for (i, ch) in s.char_indices() {
            match (quoted, ch) {
                (true, _) if esc => esc = false,
                (true, '\\') => esc = true,
                (true, '"') => quoted = false,
                (true, _) => {}
                (false, '"') => quoted = true,
                (false, '(' | '[' | '{') => depth += 1,
                (false, ')' | ']' | '}') if depth == 0 => return None,
                (false, ')' | ']' | '}') => depth -= 1,
                (false, ',') if depth == 0 => return Some(&s[i + 1..]),
                _ => {}
            }
        }
        None
    }

    /// The text of a string literal at the start of `s`, `\n` as a new line.
    fn string_literal(s: &str) -> Option<String> {
        let body = s.strip_prefix('"')?;
        let mut esc = false;
        for (i, ch) in body.char_indices() {
            match ch {
                _ if esc => esc = false,
                '\\' => esc = true,
                '"' => return Some(body[..i].replace("\\n", "\n").replace("\\\"", "\"")),
                _ => {}
            }
        }
        None
    }

    /// The panel controls that were there before they were checked, not yet
    /// given a GUI_MAP line (AGT-8). The list only gets shorter.
    fn unreviewed() -> Vec<String> {
        include_str!("gui_unreviewed.txt").lines().map(str::trim_end).filter(|l| !l.is_empty() && !l.starts_with('#')).map(|l| l.replace("\\n", "\n")).collect()
    }

    fn quoted_after(line: &str, pat: &str) -> Option<String> {
        let rest = line.split_once(pat)?.1;
        let rest = rest.strip_prefix('"')?;
        Some(rest.split_once('"')?.0.to_string())
    }

    /// Every `todo:` names its row in FEATURES.md, so what agents can't do yet
    /// stays on the feature list; and the list's IDs are unique.
    #[test]
    fn todo_entries_name_a_feature() {
        let list = include_str!("../../../FEATURES.md");
        let ids: Vec<&str> = list.lines().filter_map(|l| l.strip_prefix("| ")).filter_map(|l| l.split(" |").next()).filter(|id| id.len() > 4 && id.as_bytes()[3] == b'-' && id[..3].chars().all(|c| c.is_ascii_uppercase())).collect();
        let mut seen = std::collections::HashSet::new();
        for id in &ids {
            assert!(seen.insert(*id), "FEATURES.md lists {id} twice");
        }
        for (k, v) in GUI_MAP.iter().filter(|(_, v)| v.starts_with("todo:")) {
            let id = v.trim_start_matches("todo:").trim().strip_prefix('[').and_then(|r| r.split(']').next());
            let Some(id) = id else { panic!("GUI_MAP {k:?}: write it as \"todo: [ID] …\" with its FEATURES.md row") };
            assert!(ids.contains(&id), "GUI_MAP {k:?} names {id}, which isn't a row in FEATURES.md");
        }
    }

    #[test]
    fn every_ribbon_command_is_mapped() {
        let found = ribbon_commands();
        let missing: Vec<String> = found.iter().filter(|(k, _)| !GUI_MAP.iter().any(|(m, _)| m == k)).map(|(k, f)| format!("  (\"{}\", \"…\"),   // {f}", k.replace('\n', "\\n"))).collect();
        assert!(
            missing.is_empty(),
            "Commands with no agent operation (ribbon buttons; labels built at run time as \"{{expression}}\"; job-changing combos as \"Combo/<name>\") — add them to engine::ops::GUI_MAP (an op name, or view:/gui:/todo: with a reason):\n{}",
            missing.join("\n")
        );
        let panel = panel_controls();
        let gone: Vec<&str> = GUI_MAP.iter().filter(|(m, _)| !found.iter().chain(&panel).any(|(k, _)| k == m)).map(|x| x.0).collect();
        assert!(gone.is_empty(), "GUI_MAP names commands that no longer exist (renamed? update its key; a combo moved? update JOB_COMBOS): {gone:?}");
        for (k, v) in GUI_MAP {
            let explained = ["view:", "gui:", "todo:"].iter()
                .any(|p| v.strip_prefix(p).is_some_and(|reason| !reason.trim().is_empty()));
            let ok = explained || find(v).is_some();
            assert!(ok, "GUI_MAP {k:?} → {v:?} is not an operation (or view:/gui:/todo:)");
        }
    }

    /// A button, menu entry, pick or tick box added outside the ribbon needs a
    /// GUI_MAP line too, keyed "file.rs/Label": the operation that does the
    /// same for an agent, or view:/gui:/todo: with a reason.
    #[test]
    fn every_panel_control_is_mapped() {
        let found = panel_controls();
        let old = unreviewed();
        let missing: Vec<String> = found
            .iter()
            .filter(|(k, _)| !GUI_MAP.iter().any(|(m, _)| m == k) && !old.contains(k))
            .map(|(k, _)| format!("  (\"{}\", \"…\"),", k.replace('\n', "\\n")))
            .collect();
        assert!(
            missing.is_empty(),
            "New buttons, menu entries or tick boxes with no agent operation. Add or extend an operation in OPS (the command line and MCP are built from it), then map each in engine::ops::GUI_MAP (an op name, or view:/gui:/todo: [ID] with a reason). Don't add them to gui_unreviewed.txt:\n{}",
            missing.join("\n")
        );
        let stale: Vec<&String> = old.iter().filter(|k| !found.iter().any(|(f, _)| f == *k) || GUI_MAP.iter().any(|(m, _)| m == k)).collect();
        assert!(stale.is_empty(), "Remove these from engine/gui_unreviewed.txt (gone, renamed or mapped now; a renamed one needs its GUI_MAP line): {stale:?}");
    }
}
