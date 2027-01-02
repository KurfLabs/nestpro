#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agentsui;
mod appicon;
mod backup;
mod arrange_ui;
mod bands;
mod blm;
mod bvc;
mod bystar;
mod lt8;
mod lt8calc;
mod startup;
mod iconfile;
mod cli;
mod controls;
mod design;
#[cfg(feature = "ui-checks")]
mod ui_checks;
#[cfg(any(test, feature = "ui-checks"))]
#[path = "ui_checks/components.rs"]
mod components;
mod cnc;
mod engine;
mod filewatch;
mod gas;
mod feedbackui;
mod grainui;
mod resizeui;
mod smoothui;
mod mcp;
mod ct1;
mod cutpanel;
mod bevelui;
mod cyclesui;
mod orderpick;
mod leadmenu;
mod jointpics;
mod joints;
mod kerf;
mod leads;
mod xmlimport;
mod jobtree;
mod filename;
mod dock;
mod cutoff;
mod dropsui;
mod cuttime;
mod techtable;
mod dbbrowse;
mod dbconn;
mod dbquery;
mod dbui;
mod drawing;
mod erpui;
mod integrations;
mod font;
mod ghost;
mod manual;
mod radial;
mod settings;
mod settings_ui;
mod setupui;
mod sheetlistui;
mod sheetsim;
mod sheetsim3d;
mod textedit;
mod dxf;
mod formats;
mod importui;
mod inuseui;
mod jobfile;
mod materials;
mod matpick;
mod jobs;
mod barsui;
mod tubeoutput;
mod libui;
mod repeatui;
mod library;
mod folders;
mod libtree;
mod refreshui;
mod rolloutui;
mod shared;
mod shop;
mod region;
mod remline;
mod remmark;
mod remnant;
mod stock;
mod stockui;
mod stockpics;
mod machine;
mod nest;
mod omax;
mod post;
mod progimport;
mod qualities;
mod measureui;
mod partview;
mod techui;
#[cfg(test)]
mod testdir;
// Other builds ask for the test run's folder only under `if cfg!(test)`.
#[cfg(not(test))]
mod testdir {
    pub fn run_dir() -> &'static std::path::Path {
        unreachable!()
    }
}
mod theme;
mod widgets;
mod turnbar;
mod tubeui;
mod ui_parts;
mod units;
mod updates;
mod v44;
mod view;

use eframe::egui;
use egui::{Align2, Color32, CornerRadius, FontId, Key, Pos2, Rect, RichText, Sense, Shape as EShape, Stroke, Vec2};
use nest::{NestResult, Part, Placed, Shape, SheetSpec, P};
use std::path::PathBuf;
use theme::th;
use ui_parts::*;
use widgets::grid_row;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Tab {
    #[default]
    Home,
    Sheet,
    Technology,
    View,
    /// Drawing module (a part opened on its own) only:
    Machining,
    Simulation,
    Notes,
    Utilities,
}

#[derive(Clone, Copy, PartialEq, Default)]
pub enum BottomTab {
    PartsList,
    #[default]
    PartsView,
}

/// The screens: the jobs manager (what the original program is), the
/// nesting screen it hands sheets to, one part opened on its own, and a tube
/// part in 3D.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Screen {
    Jobs,
    #[default]
    Nesting,
    /// One part opened on its own to apply technology (the original opens it in
    /// its Drawing module, rule O6).
    Part,
    /// Tube cutting's Part 3D tab: the job's tube parts as solids (TUB-4).
    Part3D,
    Bars,
}

/// APP-37, ADR 0009: the ways of working on the same jobs. Each has its own
/// screen tabs; the jobs, the Library and the work orders are shared.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Workspace {
    #[default]
    Cutting2D,
    Tube,
}

impl Workspace {
    pub const ALL: [Workspace; 2] = [Workspace::Cutting2D, Workspace::Tube];
    /// The screen tabs the workspace has, in order.
    pub fn screens(self) -> &'static [(Screen, &'static str)] {
        match self {
            Workspace::Cutting2D => &[(Screen::Jobs, "Jobs"), (Screen::Nesting, "Sheet nests"), (Screen::Part, "Part")],
            Workspace::Tube => &[(Screen::Jobs, "Jobs"), (Screen::Bars, "Bars"), (Screen::Part3D, "Part 3D")],
        }
    }
    /// The workspace a screen belongs to (Jobs is in both: None).
    pub fn of(screen: Screen) -> Option<Workspace> {
        match screen {
            Screen::Jobs => None,
            Screen::Nesting | Screen::Part => Some(Workspace::Cutting2D),
            Screen::Part3D | Screen::Bars => Some(Workspace::Tube),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
pub enum SheetTab {
    #[default]
    View,
    List,
}

/// Which parts open together with the chosen one (original PIEZADIB.SYS modes,
/// rule O3): the selection only, every part of the job, parts on
/// the same machine, or parts with the same machine, material and thickness.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum OpenScope {
    Selected,
    #[default]
    All,
    SameMachine,
    SameTechnology,
}

impl OpenScope {
    pub const ALL: [OpenScope; 4] = [OpenScope::Selected, OpenScope::All, OpenScope::SameMachine, OpenScope::SameTechnology];
    pub fn label(self) -> &'static str {
        match self {
            OpenScope::Selected => "This part only",
            OpenScope::All => "All parts of the job",
            OpenScope::SameMachine => "Same machine",
            OpenScope::SameTechnology => "Same machine, material & thickness",
        }
    }
}

/// A question waiting for the person's answer.
#[derive(Clone)]
pub enum Pending {
    /// Geometry edit on a part that has its own technology.
    TechPartEdit { idx: usize, draft: Part },
    /// Material or thickness change while parts are nested.
    NestedSpecChange { new_spec: SheetSpec },
    /// The open job's file was changed outside the app while it also changed here.
    JobFileChanged { path: PathBuf },
    /// Export CNC: what will be written, where and for which machine, shown
    /// before writing; with the sheets that have overlapping parts or parts off
    /// the sheet: (sheet index, overlapping pairs, parts off the sheet).
    /// `checks`: Verify machining's findings per sheet (sheet, problems).
    /// `also`: the other machines in Settings it can write the same sheets
    /// for (EXP4); `earlier`: this job's programs other machines' folders
    /// still hold, removed on export (EXP6).
    ExportReview { problems: Vec<(usize, usize, usize)>, checks: Vec<(usize, usize)>, also: Vec<AlsoRow>, earlier: Vec<engine::overflow::Earlier>, send: Option<erpui::SendOffer> },
}

/// EXP4: one other machine in the Export review: where its programs go,
/// whether it can take the nest as it is (else why not), and ticked.
#[derive(Clone)]
pub struct AlsoRow {
    pub machine: usize,
    pub dir: PathBuf,
    pub ready: Result<(), String>,
    pub ticked: bool,
}

/// Answers to "this part has technology" (the original's choices, rule PT2).
#[derive(Clone, Copy, PartialEq)]
pub enum TechChoice {
    /// Keep the original with its technology and put the change on a copy.
    EditCopy,
    /// Change the part itself; its technology is removed.
    EditPart,
}

/// One work order: its products and the sheets they were nested onto.
#[derive(Clone, Default)]
pub struct Job {
    pub week: String,
    pub name: String,
    pub parts: Vec<Part>,
    pub spec: SheetSpec,
    pub result: NestResult,
    pub stale: bool,
    /// Whether the last Nest all nested the part groups in zones (JS13).
    pub zoned: Option<bool>,
    /// The job's record in the library when it has been saved there (or opened from it).
    pub lib_id: Option<u64>,
    /// The revision of that record, and of each library part in the job, as
    /// this window read or last saved them (LB7).
    pub lib_read: libui::LibRead,
    /// Free cut lines / remnant lines and contours cut by hand, per sheet.
    pub cut_lines: Vec<Vec<cutoff::CutLine>>,
    pub manual_cuts: Vec<Vec<cnc::ManualCut>>,
    /// When the job's nestings last changed (the original's CAM last date of the
    /// job, rule ND1), seconds since 1970.
    pub cam_changed: Option<u64>,
    /// The job's file on disk (opened from or saved to), if any.
    pub file: Option<filewatch::JobLink>,
    /// Sheets this job has taken from stock, per stock reference, as of its
    /// last save (stock.rs; reconciled on every save).
    pub held: std::collections::BTreeMap<String, i32>,
    /// The ERP/MES work this job was brought in from and sent back to.
    pub erp: Option<integrations::ErpJob>,
    /// An agent prepared the job and it waits for a programmer's review
    /// (AG10), with the agent's questions; None once marked reviewed.
    pub review: Option<jobfile::Review>,
    /// The job as last saved or opened (`job_sig`); None = never saved. It
    /// has unsaved changes when it no longer matches (jobtree.rs).
    pub saved: Option<u64>,
    /// JX23: a separate file save doesn't update the Library's copy.
    pub library_sig: Option<u64>,
    /// The Library folder a job saved into the Library for the first time
    /// goes into (JX15): the folder of the library job it was opened or
    /// copied from. None: by its folder's name.
    pub lib_folder: Option<u64>,
    /// The material names the job read, by id (MA17): the one it was
    /// opened with, and that of a stock sheet whose material it took. Saved
    /// back with the job's material while the list doesn't have it, so the
    /// job keeps its id and name (invariant 3).
    pub material_names: engine::material::ReadNames,
    /// Why the job is read-only here (UP9): a newer version saved it. Shown
    /// above the job; Save and Save to library are refused, saying so.
    pub read_only: Option<String>,
    /// The job's tube parts (TUB-3), worked on in the Tube cutting
    /// workspace; kept here, the same in every workspace.
    pub tube_parts: Vec<engine::tube::TubePart>,
    pub bar_plan: Option<std::sync::Arc<engine::tubeplan::Plan>>,
}

impl Job {
    /// A job of these products and nested sheets, not saved anywhere yet.
    pub fn new(week: String, name: String, parts: Vec<Part>, spec: SheetSpec, result: NestResult) -> Job {
        Job { week, name, parts, spec, result, ..Default::default() }
    }
}

/// The machine program of the shown sheet as the program panel shows it.
/// What it is made from is taken at the refresh; the text itself is made the
/// first time it is read, and is the same whenever that is.
#[derive(Default)]
pub struct ProgramText {
    from: Option<Box<ProgramFrom>>,
    text: std::cell::OnceCell<String>,
    rows: std::cell::OnceCell<ProgramRows>,
    /// UX8: the Settings preview expires with this sheet's program.
    package: Option<settings_ui::PackagePreview>,
}

/// UX10: index the preview once, without a second copy of a large program.
/// The index has exactly the same lifetime as the text, including on refresh.
#[derive(Default)]
struct ProgramRows {
    lines: Vec<std::ops::Range<usize>>,
    columns: usize,
}

impl ProgramRows {
    fn new(text: &str) -> Self {
        let mut rows = Self::default();
        let mut offset = 0;
        for raw in text.split_inclusive('\n') {
            let line = raw.strip_suffix("\r\n").or_else(|| raw.strip_suffix('\n')).unwrap_or(raw);
            rows.lines.push(offset..offset + line.len());
            rows.columns = rows.columns.max(line.chars().count());
            offset += raw.len();
        }
        rows
    }
}

#[test]
fn program_preview_includes_every_row_without_changing_the_source() {
    let text = format!("Demo\r\n\r\n{}End × 2", "Line\n".repeat(2200));
    let program = ProgramText::said(text.clone());
    let rows = program.rows();
    assert_eq!(rows.lines.len(), 2203);
    assert_eq!(rows.columns, 7);
    let seen = rows.lines.iter().map(|range| &program.get()[range.clone()]);
    assert!(seen.eq(text.lines()));
    assert_eq!(program.get(), text);
    assert!(program.notice().is_none());
    for text in ["<!-- NO PROGRAM: check the sheet -->", "( NO PROGRAM: check the sheet )"] {
        let message = ProgramText::said(text.into());
        assert_eq!(message.notice().unwrap().1, "check the sheet");
        assert_eq!(message.get(), text);
        assert!(ProgramText::said(format!("{text}\nG01")).notice().is_none());
    }
    assert!(ProgramRows::new("").lines.is_empty());
    assert_eq!(ProgramRows::new("a\nb\n").lines.len(), 2);
}

/// What the shown sheet's program is made from.
struct ProgramFrom {
    /// The job's name (a ByStar Fiber program is named after it, BV21).
    job: String,
    sheet_no: usize,
    parts: Vec<Part>,
    placed: Vec<nest::Placed>,
    spec: SheetSpec,
    plan: std::sync::Arc<cnc::SheetPlan>,
    cuts: Vec<cutoff::CutLine>,
    marks: Vec<Vec<nest::P>>,
    post: post::PostConfig,
    bridge: f64,
    runs: usize,
    /// The sheet's format and the stock settings a ByStar Fiber job file's
    /// remnants are worked out with (X008), as the export does.
    format: nest::SheetFormat,
    stock: crate::stock::StockSettings,
    /// The material list the header's material name is read from, as it
    /// was at the refresh (another PC may change the Library's list later).
    list: std::sync::Arc<engine::material::List>,
    /// The date an OMAX file carries, as it was at the refresh.
    date: f64,
}

impl ProgramText {
    /// A text known already (no sheet, or why there is no program).
    fn said(text: String) -> Self {
        let t = ProgramText::default();
        let _ = t.text.set(text);
        t
    }

    /// UX10: the program panel has always represented a refusal as a
    /// single comment. Show the full reason as text while retaining the
    /// original comment for copying. Never interpret a line in a program.
    fn notice(&self) -> Option<(design::Tone, &str)> {
        let text = self.get();
        if text == "( NO SHEET NESTED )" {
            return Some((design::Tone::Info, "Nest a sheet to preview its program."));
        }
        let reason = text.strip_prefix("<!-- NO PROGRAM: ").and_then(|s| s.strip_suffix(" -->"))
            .or_else(|| text.strip_prefix("( NO PROGRAM: ").and_then(|s| s.strip_suffix(" )")))?;
        Some((design::Tone::Warning, reason))
    }

    fn rows(&self) -> &ProgramRows {
        self.rows.get_or_init(|| ProgramRows::new(self.get()))
    }

    /// The text, made now if it wasn't yet.
    pub fn get(&self) -> &str {
        self.text.get_or_init(|| match &self.from {
            // BV59: a ByStar Fiber laser's cut program, read back first as an export does.
            Some(f) if f.post.bystar.is_some() => engine::bystar_sheet_text(&f.job, f.sheet_no, &f.parts, &f.placed, &f.spec, &f.plan, &f.cuts, &f.format, &f.marks, f.runs, &f.post, &f.stock),
            Some(f) => engine::material::reading_shared(f.list.clone(), || engine::program_dated(f.sheet_no, &f.parts, &f.placed, &f.spec, &f.plan, &f.cuts, &f.marks, &f.post, f.bridge, f.runs, f.date)),
            None => String::new(),
        })
    }
}

/// One sheet's Verify machining findings and what they were found on.
struct SheetCheck {
    plan: std::sync::Arc<cnc::SheetPlan>,
    spec: String,
    cuts: String,
    safe: Option<u64>,
    issues: Vec<v44::Issue>,
}

#[derive(Default)]
pub struct App {
    pub job_name: String,
    pub parts: Vec<Part>,
    pub sel_part: Option<usize>,
    /// Rows picked together in the Product List with Ctrl or Shift (PL2);
    /// `picked_products` reads them.
    pub prod_picks: jobs::ProductPicks,
    pub spec: SheetSpec,
    pub result: NestResult,
    /// Every sheet's cutting plan, as of the last `refresh`.
    pub plans: Vec<std::sync::Arc<cnc::SheetPlan>>,
    /// The shown sheet's machine program (the program panel), made when read.
    program: ProgramText,
    /// Plans kept per open job: a sheet is planned again only when something
    /// its plan is made from has changed (see engine::planmemo).
    plan_memos: Vec<engine::planmemo::PlanMemo>,
    /// Verify machining's findings per sheet, kept with the plan they were
    /// found on, so Export's review and its Export button check a sheet once.
    sheet_checks: Vec<SheetCheck>,
    /// A drag on the Part screen changed the parts, and the sheets' plans
    /// (not shown there) wait for the pointer to be let go.
    plans_behind: bool,
    /// The Part screen's plan of the shown part, kept while nothing it is
    /// made from changes.
    part_plans: partview::PartPlans,
    /// The sheet simulation's steps, kept while the shown sheet's plan and
    /// part names stay the same.
    sheet_sim_ops: sheetsim::KeptOps,
    pub stale: bool,
    /// Whether the nesting's last Nest all nested the part groups in zones of
    /// their own (JS13): then the bar says no line used. Kept in the job
    /// file; None when not known (an older job): the Group by attribute tick.
    pub zoned: Option<bool>,
    pub cur_sheet: usize,
    pub sel_placed: Option<usize>,
    /// More selected parts on the sheet besides `sel_placed` (arrange_ui.rs).
    pub sel_more: Vec<usize>,
    pub drag: Option<arrange_ui::DragState>,
    /// A turn of the selection by its handle (turnbar.rs, HM15).
    pub turn_drag: Option<turnbar::TurnDrag>,
    /// The turn bar's angle box while typed in, its own step, and Ctrl+T
    /// asking for the box (HM17).
    pub turn_text: String,
    pub turn_custom: f64,
    pub turn_focus: bool,
    /// A selection window being drawn on the sheet: where the drag started and
    /// where it is now (mm; the direction says what it takes, SW1), and
    /// whether it adds to the selection.
    pub window_sel: Option<(P, P, bool)>,
    /// The movement value window (Ctrl+R) is open.
    pub step_popup: bool,
    panning: bool,
    /// The sheet view (V1–V4), and how it was drawn last frame.
    pub sheet_view: view::ViewState,
    pub sheet_frame: Option<view::Frame>,
    pub tab: Tab,
    /// UX7: a session view preference, independent of Tube's full view.
    pub ribbon_collapsed: bool,
    keyboard_focus: design::KeyboardFocus,
    pub bottom: BottomTab,
    pub collision: bool,
    /// Pairs of parts on the shown sheet that touch or overlap (QR6), worked
    /// out on every change.
    pub overlaps: Vec<(usize, usize)>,
    /// The last export (folder, file names, warning, and what the programs
    /// are for, GS16: "3 programs written: Mild steel 12.7 mm, Oxygen"),
    /// shown on the sheet until closed so the files can be found.
    pub last_export: Option<(PathBuf, Vec<String>, Option<String>, String)>,
    /// EXP4, EXP6: what the last export did for the other machines, a line
    /// each (true = went as asked), shown on its card.
    pub export_also_lines: Vec<(String, bool)>,
    /// A placed part to bring to the middle of the view (Show next problem).
    pub focus_placed: Option<usize>,
    /// Which problem part "Show next" shows next.
    pub problem_cursor: usize,
    /// Copies on the pointer from the quick ring's Copy (QR4).
    pub carry: Option<arrange_ui::Carry>,
    pub show_path: bool,
    pub show_numbers: bool,
    pub show_grid: bool,
    pub show_program: bool,
    pub dock: dock::Dock,
    pub show_times: bool,
    pub status: String,
    pub cursor_mm: Option<P>,
    hover_name: Option<String>,
    shot: Option<PathBuf>,
    frames: u32,
    /// Screenshot-only. The static review set needs fewer warm-up frames
    /// than drag recordings, which still use their usual timing.
    review_shot: bool,
    pub drag_test_on: bool,
    pub drag_test: dock::DragTest,
    color_seq: usize,
    pub undo: Vec<Snapshot>,
    pub redo: Vec<Snapshot>,
    last_edit: f64,
    pub search: String,
    toasts: Vec<(String, f64)>,
    /// The status a card over the sheet says already: no pop-up of it.
    pub on_card: Option<String>,
    notice_job: usize,
    last_status: String,
    anim_pending: bool,
    anim_start: f64,
    pub screen: Screen,
    /// APP-37: 2D cutting or Tube cutting; picks which screen tabs show.
    pub workspace: Workspace,
    /// The Part 3D tab: the tube part picked, the view and the forms.
    pub tube: tubeui::TubeView,
    pub bars_ui: barsui::BarsUi,
    pub tube_review: Option<tubeoutput::Review>,
    bar_error: Option<String>,
    pub sheet_tab: SheetTab,
    pub jobs: Vec<Job>,
    pub cur_job: usize,
    pub job_search: String,
    pub job_stage: engine::folderops::Stage,
    pending_job_move: Option<jobs::FolderMove>,
    /// Reveal the active job once, leaving tab and folder choices alone thereafter.
    pub reveal_job: bool,
    /// Original option: append the labor ticket to the product status line.
    pub show_labor_ticket: bool,
    /// Which list the Jobs status line describes (last one clicked).
    pub jobs_pick_sheet: bool,
    pub pending: Option<Pending>,
    /// Closing the window with unsaved jobs: their names while asking, and
    /// whether the person chose to close anyway (jobtree.rs `quit_guard`).
    pub quit_ask: Option<Vec<String>>,
    pub quit_confirmed: bool,
    /// S2: closing waits for this backup or restore of the Library to end.
    pub quit_wait: Option<updates::Work>,
    /// The Library folder being typed in its box (settings), until the
    /// typing is done.
    pub lib_dir_edit: Option<String>,
    /// A folder picked in Settings that holds no Library, while asking
    /// whether to make a new Library there (LB12).
    pub lib_new_ask: Option<String>,
    /// SH10, SH14: Settings → Shop's Join a shop, while it is open.
    pub firstrun: Option<startup::FirstRun>,
    /// SH17: the set-up, while it is open: it has the whole window.
    pub wizard: Option<setupui::Wizard>,
    /// Original option: warn before changing a part that has technology.
    pub warn_tech: bool,
    /// "Use this answer for the rest" given in the technology question.
    pub tech_answer_all: Option<TechChoice>,
    tech_all_box: bool,
    /// Technology tab: lead type and keypad position for Automatic, and "All parts".
    pub lead_choice: nest::LeadType,
    /// Screenshots only (--lead-menu=<type>): the Type picker shown open on that type.
    pub lead_menu_demo: Option<nest::LeadType>,
    pub lead_pos: u8,
    /// Technology tab: the shred settings Auto shred puts on (HD2, HD4–HD8).
    pub shred_draft: nest::Shred,
    /// The part whose shred settings the fields last loaded (HD14).
    pub shred_seen: Option<(usize, Option<nest::Shred>)>,
    /// Which cuts Auto lead-ins and Delete lead-ins act on (LE12).
    pub lead_scope: nest::LeadScope,
    pub tech_all: bool,
    /// The scope picked by hand on the sheet (Nesting): None until then,
    /// when the technology commands work on all part types.
    pub tech_nest_all: Option<bool>,
    /// Screenshots only (--open-job-menu): show the Open job list as if opened.
    pub demo_open_menu: bool,
    /// Parts View scrolls this part's tile into view once (e.g. after import).
    pub scroll_to_part: Option<usize>,
    /// What the last import or automatic technology command did, shown as a
    /// card on the drawing with the next steps, until closed.
    pub result_card: Option<ResultCard>,
    pub auto_joints: nest::AutoJoints,
    pub show_joint_sizes: bool,
    /// Micro-joints window: the tab shown, 0 = Joint, 1 = How many, 2 = Features.
    pub joint_tab: u8,
    /// Cut Technology → By size window.
    pub show_cut_ranges: bool,
    /// Nest parts grouped by their Group attribute (CT1 A785 sets the start value).
    pub group_nest: bool,
    /// Job Explorer: empty folders, a name being typed, a job waiting for delete confirmation.
    pub job_folders: Vec<String>,
    pub tree_edit: Option<jobtree::TreeEdit>,
    pub confirm_delete_job: Option<usize>,
    /// An empty sheet added with Add nesting, kept while it is the current sheet.
    pub empty_sheet_kept: Option<usize>,
    /// The open Sheet cycles window (SR6).
    pub cycles_dlg: Option<cyclesui::CyclesDlg>,
    /// The open job's last nesting change (see Job::cam_changed).
    pub cam_changed: Option<u64>,
    /// What the open job holds from stock (see Job::held).
    pub held: std::collections::BTreeMap<String, i32>,
    /// The semi-automatic remnant tool's line type.
    pub semi_mode: remline::SemiMode,
    /// A save waiting for the new remnants' references, and the names given.
    pub naming: Option<stockui::RemnantNaming>,
    pub remnant_names: Option<std::collections::BTreeMap<(usize, usize), String>>,
    /// Parts opened together in the Part view (the original's PIEZADIB.SYS list) and which one is shown.
    pub open_set: Vec<usize>,
    pub open_idx: usize,
    pub open_scope: OpenScope,
    /// The Part view (V1–V4), and how it was drawn last frame.
    pub part_view: view::ViewState,
    pub part_frame: Option<view::Frame>,
    /// Earlier Part views for "Previous" (V3), and when the wheel last moved.
    pub part_view_hist: Vec<view::ViewState>,
    pub part_view_last: f64,
    /// Part view: the extent the view is framed on while a lead end is dragged
    /// (part index, extent), so the part doesn't move under the pointer.
    pub part_ext_lock: Option<(usize, [f64; 4])>,
    /// Part view: All the same contours for leads moved by hand (LE8): a
    /// dragged lead goes on every hole of the same shape.
    pub lead_same: bool,
    /// Part view: a lead just moved on one hole alone, offered to the holes
    /// of its shape (part, contour, how many) (LE8).
    pub lead_offer: Option<(usize, usize, usize)>,
    /// Part view: the lead clicked on (part, contour), whose card changes
    /// its shape (LE9).
    pub sel_lead: Option<(usize, usize)>,
    /// Screenshots only (--lead-card-menu): the selected lead's shape menu open.
    pub lead_card_demo: bool,
    /// Where that card sits (part, contour; top left), worked out from its
    /// size the frame before.
    pub lead_card_at: Option<((usize, usize), egui::Pos2)>,
    /// Follow Windows' light/dark setting (the original's default style takes
    /// the system colours).
    pub follow_system: bool,
    /// The Options menu is open.
    pub options_open: bool,
    /// Where the open job was last saved or opened from.
    pub job_path: Option<PathBuf>,
    /// What the window last read from or wrote to that file (to notice when
    /// an agent or script changes it), and when it last looked.
    pub job_link: Option<filewatch::JobLink>,
    pub disk_poll: f64,
    /// The Library window, and the open job's record number in the library.
    pub libui: libui::LibUi,
    pub importui: importui::ImportUi,
    pub stockui: stockui::StockUi,
    pub job_lib_id: Option<u64>,
    /// What the open job read from the Library (LB7).
    pub lib_read: libui::LibRead,
    /// Jobs in use: this window's holds, other PCs' jobs in use, and what
    /// opening one asks (CU5–CU11).
    pub inuse: inuseui::InUseUi,
    /// Who is working at this window, and the clock it goes by: what it
    /// saves to the Library records them (LB5). This PC's user and clock;
    /// tests set their own to play two PCs.
    pub who: shared::Who,
    pub clock: shared::Clock,
    /// Lists and open jobs that update by themselves (JX8, LB14–LB16).
    pub autorefresh: refreshui::AutoRefresh,
    /// The Feedback window and the note after a crash (FB1–FB8).
    pub feedback: feedbackui::FeedbackUi,
    /// The Add sheet size window for the job's own sheet list (JS1).
    pub sheet_list_ui: sheetlistui::SheetListUi,
    /// The Drawing module's view state (axes, colours, simulation, measuring…).
    pub dv: drawing::DrawView,
    /// The cut technology panel on the part's drawing screen (CS6).
    pub cut_panel: cutpanel::CutPanel,
    /// The Bevel panel there (BEV1).
    pub bevel_panel: bevelui::BevelPanel,
    /// Picking a part's cut order on its drawing screen (CO11).
    pub order_pick: orderpick::OrderPick,
    /// Simulation of the current sheet's program (Nesting → Simulation tab).
    pub ssim: Option<sheetsim::SheetSim>,
    /// How the simulation is looked at in 3D (SM5–SM9).
    pub sim3d: sheetsim3d::Sim3d,
    /// Saved settings (connections, machines, materials, folders), what was
    /// last saved, the Settings window, and the machine last applied.
    pub cfg: settings::AppSettings,
    pub cfg_saved: settings::AppSettings,
    pub setui: settings_ui::SettingsUi,
    /// Updates in a shop: the shop version, a trial and roll out (UP15–UP22).
    pub rollout: rolloutui::RolloutUi,
    /// Where a chosen update waits for the program to close: the program's
    /// own (a test gives one of its own).
    pub handoff: &'static updates::Handoff,
    pub applied_machine: Option<settings::Machine>,
    /// The machine's post-processor settings (block numbers, units, extension…).
    pub post: post::PostConfig,
    /// Read-only browser for Expert's database.
    pub dbb: dbbrowse::DbBrowser,
    /// BLM LC5 output (Siemens 840D SPF set + XML + zip, like Lantek's BLM post).
    pub blm: blm::BlmSettings,
    /// The nesting Verify Machining panel.
    pub nverify: v44::NestVerify,
    /// The Drop layouts window (standard drops, SD8).
    pub dropsui: dropsui::DropsUi,
    /// Part view: selected elements (by index), the part they belong to, the
    /// start of a box selection, and details of the selection for the ribbon.
    pub sel_elems: Vec<usize>,
    pub elem_part: Option<usize>,
    pub box_start: Option<egui::Pos2>,
    pub sel_elem_info: Vec<(usize, nest::ElemKind, f64, P)>,
    /// Where the element was clicked (part coordinates).
    pub sel_pick: Option<(usize, P)>,
    /// Texts selected in the Part view (window selection).
    pub sel_texts: Vec<usize>,
    // Text being added to a part (Technology tab, Text group).
    pub text_draft: String,
    pub text_height: f64,
    pub text_kind: nest::TextKind,
    pub placing_text: bool,
    /// Arc radius for new texts (0 = straight; see `PartText::curve`).
    pub text_curve: f64,
    /// Manual machining: contours picked by hand, per sheet, in cutting order.
    pub manual_cuts: Vec<Vec<cnc::ManualCut>>,
    pub manual_mode: Option<manual::Pick>,
    pub manual_reverse: bool,
    /// A sweep across the sheet's parts in progress in Manual cutting (MM8),
    /// with which parts the picks before it finish.
    pub manual_sweep: Option<(engine::sheetpick::PartSweep, Vec<bool>)>,
    /// A box being drawn in Manual cutting from this corner (screen; MM9).
    pub manual_box: Option<Pos2>,
    /// The radial (gesture) menu, when open.
    pub radial: Option<crate::radial::Radial>,
    /// The quick text editor, when open.
    pub text_editor: Option<crate::textedit::TextEditor>,
    /// A part picked in the Parts View, following the pointer until dropped.
    pub ghost: Option<crate::ghost::Ghost>,
    /// Cut lines on each sheet that belong to no part (remnant line, free paths).
    pub cut_lines: Vec<Vec<cutoff::CutLine>>,
    pub cut_tool: Option<cutoff::CutTool>,
    pub cut_draft: Vec<P>,
    pub sel_cut: Option<usize>,
    /// Moving a straight cut line: (index, grab point, its points before).
    pub cut_drag: Option<(usize, P, Vec<P>)>,
    pub round_edge: bool,
    /// The open job's ERP/MES link (see Job::erp).
    pub erp_job: Option<integrations::ErpJob>,
    /// The open job waits for a programmer's review (see Job::review).
    pub review: Option<jobfile::Review>,
    /// The open job's material names as read (`Job::material_names`).
    pub job_material_names: engine::material::ReadNames,
    /// ERP/MES window and background requests (erpui.rs).
    pub erp: erpui::ErpUi,
}

/// Everything an undo step needs to restore.
#[derive(Clone)]
pub struct Snapshot {
    repeats: engine::repeats::Links,
    library_parts: std::collections::BTreeMap<String, library::Record>,
    parts: Vec<Part>,
    // UX10: transient editor selection for undoing a change in product rows.
    selected_product: Option<usize>,
    spec: SheetSpec,
    result: NestResult,
    cur_sheet: usize,
    stale: bool,
    zoned: Option<bool>,
    /// Each sheet's cut lines and hand-picked cut order, so undoing a nest
    /// brings back the lines that went with the old layout.
    cut_lines: Vec<Vec<cutoff::CutLine>>,
    manual_cuts: Vec<Vec<cnc::ManualCut>>,
    /// The job's tube parts (Part 3D's changes undo too).
    tube_parts: Vec<engine::tube::TubePart>,
    bar_plan: Option<std::sync::Arc<engine::tubeplan::Plan>>,
}

fn demo_parts() -> Vec<Part> {
    let p = |name: &str, shape, w, h, qty, color| Part { name: name.into(), shape, w, h, qty, rotate: true, color, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] };
    vec![
        p("810", Shape::Strip, 980.0, 60.0, 4, 0),
        p("1210", Shape::Strip, 1440.0, 60.0, 4, 1),
        p("Square", Shape::Rectangle, 190.0, 190.0, 2, 2),
        p("Square hole", Shape::PlateHole, 190.0, 190.0, 2, 3),
        p("Ring", Shape::Disc, 200.0, 200.0, 8, 4),
        p("Bracket", Shape::LBracket, 150.0, 120.0, 12, 5),
        p("Gusset", Shape::Triangle, 120.0, 120.0, 14, 6),
        p("Clip", Shape::Flange, 110.0, 70.0, 16, 7),
        p("Angle", Shape::LBracket, 60.0, 45.0, 40, 8),
    ]
    .into_iter()
    .map(|mut part| {
        // Two sample parts carry their own technology.
        part.tech = match part.name.as_str() {
            "Square hole" => Some(nest::PartTech { lead_in: 4.0, lead_out: 2.0, micro_joints: 4, joint_width: 0.6, joint_type: nest::JointType::Leads, quality: nest::CutQuality::new(1), corner_start: true, lead_type: nest::LeadType::LineArc, ..Default::default() }),
            "1210" => Some(nest::PartTech { lead_in: 6.0, lead_out: 0.0, micro_joints: 6, joint_width: 0.8, quality: None, ..Default::default() }),
            _ => None,
        };
        // The holed plate carries its reference as a special marking text.
        if part.name == "Square hole" {
            // Curved over the hole, placed relative to it like "Text on element".
            let g = part.geometry();
            let elems = nest::elements_of(&g);
            if let Some(t) = elems.iter().find(|e| e.contour == 0).and_then(|e| partview::text_for_element(&g, e, "#REF", 11.0, nest::TextKind::Special)) {
                part.texts.push(t);
            }
            part.texts.push(nest::PartText { text: "QTY #QTY".into(), at: [52.0, 14.0], height: 9.0, angle: 0.0, curve: 0.0, kind: nest::TextKind::Special });
        }
        part
    })
    .chain(dxf::read(dxf::SAMPLE_DXF).ok().and_then(|d| dxf::build(&d, &dxf::sample_roles()).ok()).map(|(g, _)| Part::from_geo("Plate-R60 (DXF)".into(), g, 3, 9)))
    .collect()
}

/// The sample work orders after the first, grouped by week: (week, name,
/// parts, sheet settings), not nested yet.
fn demo_orders(spec: &SheetSpec) -> Vec<(&'static str, &'static str, Vec<Part>, SheetSpec)> {
    let p = |name: &str, shape, w, h, qty, color| Part { name: name.into(), shape, w, h, qty, rotate: true, color, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] };
    let mut steel5 = spec.clone();
    steel5.thickness = 5.0;
    let mut alu = spec.clone();
    alu.material = 2;
    alu.thickness = 2.0;
    alu.w = 2500.0;
    alu.h = 1250.0;
    vec![
        ("W09_10", "Brackets-0311", vec![p("BR-100", Shape::LBracket, 220.0, 180.0, 24, 5), p("BR-101", Shape::LBracket, 160.0, 120.0, 30, 1), p("Gusset-S", Shape::Triangle, 140.0, 140.0, 40, 6)], steel5),
        ("W11", "Covers-0312", vec![p("Cover-L", Shape::SlottedPlate, 900.0, 300.0, 6, 4), p("Cover-S", Shape::SlottedPlate, 450.0, 200.0, 12, 9), p("Plate-H", Shape::PlateHole, 250.0, 250.0, 10, 3)], alu),
        ("W11", "Frames-A", vec![p("Rail-1400", Shape::Strip, 1400.0, 80.0, 12, 1), p("Rail-900", Shape::Strip, 900.0, 80.0, 16, 0), p("Flange-200", Shape::Flange, 200.0, 200.0, 20, 7)], spec.clone()),
        ("W12", "Discs-Batch", vec![p("Disc-300", Shape::Disc, 300.0, 300.0, 18, 4), p("Disc-180", Shape::Disc, 180.0, 180.0, 30, 2), p("Washer-90", Shape::Disc, 90.0, 90.0, 60, 9)], spec.clone()),
    ]
}

/// The sample orders of `demo_orders` nested, each on its own sheet
/// settings; several at once on several cores, each nest reading the
/// machine technology and material list this thread reads.
fn nest_demo_orders(orders: &[(&'static str, &'static str, Vec<Part>, SheetSpec)]) -> Vec<NestResult> {
    let ks: Vec<usize> = (0..orders.len()).collect();
    engine::per_sheet(&ks, |k| nest::nest(&orders[k].2, &orders[k].3))
}

/// A few sample work orders grouped by week, each already nested: the open
/// job first, then `orders` with their nests `results`.
fn demo_jobs(first: &App, orders: Vec<(&'static str, &'static str, Vec<Part>, SheetSpec)>, results: Vec<NestResult>) -> Vec<Job> {
    let mut jobs = vec![Job::new("W09_10".into(), first.job_name.clone(), first.parts.clone(), first.spec.clone(), first.result.clone())];
    jobs.extend(orders.into_iter().zip(results).map(|((week, name, parts, spec), result)| Job::new(week.into(), name.into(), parts, spec, result)));
    jobs
}

impl App {
    fn new(shot: Option<PathBuf>) -> Self {
        let mut a = App {
            job_name: "Sample job 1-3.0000".into(),
            parts: demo_parts(),
            sel_part: Some(1),
            spec: engine::default_spec(),
            turn_custom: turnbar::CUSTOM_STEP_DEFAULT,
            collision: true,
            shot,
            color_seq: 9,
            last_edit: -10.0,
            warn_tech: true,
            lead_pos: 1,
            shred_draft: nest::Shred::default(),
            shred_seen: None,
            group_nest: crate::ct1::active().group_parts,
            disk_poll: -10.0,
            who: shared::Who::this_pc(),
            cfg: settings::AppSettings::load(),
            nverify: v44::NestVerify { check_safe: true, value: 5.0, ..Default::default() },
            text_draft: "#REF".into(),
            text_height: 8.0,
            round_edge: true,
            ..Default::default()
        };
        // --library-dir=<folder> (screenshots, scripts): the Library this run
        // works on, set before anything reads one, so the configured Library
        // is never read or joined (MA28) in its place.
        if let Some(d) = library_dir_arg() {
            a.cfg.library_dir = d;
        }
        // --shop-demo (screenshot runs only): a temporary Library of its own,
        // never the configured one or --library-dir's (SH5).
        if a.shot.is_some() && settings_ui::shop_demo_arg().is_some() {
            // No temporary folder: stop before any Library is read, so a
            // screenshot can never show the configured (real) shop.
            let Some(d) = settings_ui::shop_demo_dir() else {
                eprintln!("--shop-demo: couldn't make a temporary folder for the demo Library; nothing was read.");
                std::process::exit(2);
            };
            // Set up the isolated demo Library before nesting the sample
            // jobs. Otherwise the first view starts with an offline warning.
            if let Err(why) = library::create(&d) {
                eprintln!("--shop-demo: {why}");
                std::process::exit(2);
            }
            a.cfg.library_dir = d.display().to_string();
        }
        // The material list (MA14): the Library's, or this PC's own.
        a.reload_materials(true);
        // The other sample jobs are nested beside the first, unless they are
        // never shown: examples off (a window of one empty job; screenshots
        // always show them).
        let spec = a.spec.clone();
        let orders = if a.shot.is_some() || a.cfg.examples { demo_orders(&spec) } else { vec![] };
        let list = engine::material::current();
        // A panic there counts as a crash as it would here (FB7, FB8).
        let window = engine::feedback::closes_window();
        #[cfg(test)]
        let tech = crate::ct1::thread_active();
        let results = std::thread::scope(|sc| {
            let others = (!orders.is_empty()).then(|| {
                let orders = &orders;
                sc.spawn(move || {
                    #[cfg(test)]
                    crate::ct1::set_thread_active(tech);
                    engine::feedback::for_window(window, || engine::material::reading_shared(list, || nest_demo_orders(orders)))
                })
            });
            a.run_nesting();
            others.map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
        });
        // They were nested on the first job's sheet settings, which nesting
        // it leaves as they were.
        let (orders, results) = match results {
            Some(r) if format!("{:?}", a.spec) == format!("{spec:?}") => (orders, r),
            Some(_) => {
                let orders = demo_orders(&a.spec);
                let r = nest_demo_orders(&orders);
                (orders, r)
            }
            None => (orders, vec![]),
        };
        a.undo.clear();
        a.jobs = demo_jobs(&a, orders, results);
        // The examples count as saved: nothing to lose when closing them.
        for i in 0..a.jobs.len() {
            a.mark_job_saved(i);
        }
        a
    }

    /// TU25: Jobs is shared. A dedicated screen owns its commands even
    /// before the next frame draws the workspace switcher.
    pub fn in_tube(&self) -> bool {
        Workspace::of(self.screen).unwrap_or(self.workspace) == Workspace::Tube
    }

    pub fn job_work(&self) -> engine::JobWork {
        engine::job_work(&self.parts, self.sheets_cut(), self.tube_parts())
    }

    pub fn switch_workspace(&mut self, w: Workspace) {
        if self.in_tube() == (w == Workspace::Tube) {
            return;
        }
        self.store_job();
        self.workspace = w;
        if self.screen != Screen::Jobs {
            self.screen = if w == Workspace::Tube { Screen::Part3D } else { Screen::Nesting };
        }
        self.tab = Tab::Home;
        self.status.clear();
        if w == Workspace::Tube {
            if !matches!(self.pending, Some(Pending::JobFileChanged { .. })) {
                self.drop_question();
            }
            if matches!(self.libui.question, Some(libui::SaveQuestion::Part { .. })) {
                self.libui.question = None;
            }
        }
    }

    /// Keep the open job's copy in the job list up to date.
    pub fn store_job(&mut self) {
        if let Some(j) = self.jobs.get_mut(self.cur_job) {
            j.name = self.job_name.clone();
            j.parts = self.parts.clone();
            j.spec = self.spec.clone();
            j.result = self.result.clone();
            j.stale = self.stale;
            j.zoned = self.zoned;
            j.lib_id = self.job_lib_id;
            j.lib_read = self.lib_read.clone();
            j.cut_lines = self.cut_lines.clone();
            j.manual_cuts = self.manual_cuts.clone();
            j.cam_changed = self.cam_changed;
            j.held = self.held.clone();
            j.file = self.job_link.clone();
            j.erp = self.erp_job.clone();
            j.review = self.review.clone();
            j.material_names = self.job_material_names.clone();
        }
    }

    /// Open another job: its products, sheet settings and nested sheets.
    pub fn open_job(&mut self, i: usize) {
        self.open_job_then(i, true);
    }

    /// `open_job`; `plan`: false when the caller sets more of the job (its
    /// cut lines, hand cuts) and refreshes straight after, so the sheets are
    /// planned once, there (empty sheets still go here, as with `plan`).
    pub fn open_job_then(&mut self, i: usize, plan: bool) {
        // The Cycles window belongs to the job it was opened on.
        self.cycles_dlg = None;
        if i >= self.jobs.len() || i == self.cur_job {
            return;
        }
        self.store_job();
        self.load_job(i, plan);
        self.status = format!("Opened job {}.", self.job_name);
        // The job in front is in use; the one left keeps its hold only with
        // unsaved changes (CU5).
        self.sync_holds();
    }

    /// Job `i` in the window in place of the last one, which isn't stored
    /// first (`open_job_then` stores it; `plan` as there).
    pub(crate) fn load_job(&mut self, i: usize, plan: bool) {
        let j = self.jobs[i].clone();
        self.cur_job = i;
        self.reveal_job = true;
        // A paused save belongs to the previous job and its remnants.
        self.naming = None;
        // TU24: open single-route work on its own side. Mixed and new
        // jobs stay in the workspace the programmer chose.
        self.tube = Default::default();
        self.reset_bars();
        let sheet = !j.parts.is_empty() || !j.result.sheets.is_empty();
        let tube = !j.tube_parts.is_empty();
        if tube != sheet && tube != self.in_tube() {
            self.workspace = if tube { Workspace::Tube } else { Workspace::Cutting2D };
            self.screen = Screen::Jobs;
            self.tab = Tab::Home;
        }
        self.job_name = j.name;
        self.parts = j.parts;
        self.spec = j.spec;
        self.result = j.result;
        self.stale = j.stale;
        self.zoned = j.zoned;
        self.job_lib_id = j.lib_id;
        self.lib_read = j.lib_read;
        // The job's own cut lines and hand-cut contours (not the previous job's).
        self.cut_lines = j.cut_lines;
        self.manual_cuts = j.manual_cuts;
        self.cam_changed = j.cam_changed;
        self.held = j.held;
        // The job's own file and work order, not the last (closed or
        // deleted) job's, or Save would write this job over that one's file.
        self.job_path = j.file.as_ref().map(|l| l.path.clone());
        self.job_link = j.file;
        self.erp_job = j.erp;
        // What was exported and sent from the last job isn't this one's.
        self.last_export = None;
        self.export_also_lines.clear();
        self.erp.card = false;
        self.review = j.review;
        self.job_material_names = j.material_names;
        self.ghost = None;
        self.sel_cut = None;
        self.cur_sheet = 0;
        self.sel_placed = None;
        self.sel_part = if self.parts.is_empty() { None } else { Some(0) };
        self.prod_picks = Default::default();
        self.undo.clear();
        self.redo.clear();
        // A question waiting about the last job (its part, sheet settings,
        // export) goes with it: answered here, it would change this job.
        self.drop_question();
        // A question about the last job's library part goes with it (LB9):
        // answered here, it would save this job's part of that name.
        if matches!(self.libui.question, Some(crate::libui::SaveQuestion::Part { .. })) {
            self.libui.question = None;
        }
        self.jobs_reindexed();
        if plan {
            self.refresh();
        } else {
            self.prune_sheets();
        }
        self.fit_sheet_view_if_off();
    }

    /// Open a nesting from machine programs (.zip / .XML / .SPF, see
    /// progimport.rs, or a ByStar Fiber .bvc, see bvc.rs) as a new job,
    /// ready to edit in the Nesting module.
    pub fn open_nesting_file(&mut self, path: &std::path::Path) {
        let pj = match engine::imports::program_job(&self.cfg, &self.spec, path, self.color_seq) {
            Ok(pj) => pj,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        self.color_seq += pj.parts.len();
        let name = self.unique_job_name(&pj.name).unwrap_or_else(|| pj.name.clone());
        let spec = pj.spec.clone();
        let n_parts: usize = pj.sheets.iter().map(Vec::len).sum();
        let n_sheets = pj.sheets.len();
        let notes = pj.notes.clone();
        let cuts = pj.cuts.clone();
        self.store_job();
        self.jobs.push(Job::new("Opened programs".into(), name.clone(), pj.parts, spec.clone(), nest::NestResult { sheets: pj.sheets, formats: pj.formats, method: "opened from machine program".into(), tried: 0 }));
        let i = self.jobs.len() - 1;
        self.open_job_then(i, false);
        // Cut-offs come back as remnant lines (edge to edge) or free cuts.
        self.cut_lines = cuts;
        self.screen = Screen::Nesting;
        self.refresh();
        let extra = if notes.is_empty() { String::new() } else { format!(" ({})", notes.join("; ")) };
        let on = if n_sheets == 1 { format!("a {} sheet", self.unit().size(spec.w, spec.h, 0)) } else { format!("{n_sheets} sheets, the first {}", self.unit().size(spec.w, spec.h, 0)) };
        self.status = format!("Opened {name}: {n_parts} parts of {} kinds on {on} — move, rotate, add or remove parts, then export.{extra}", self.parts.len());
    }

    /// Save the open job (Save as… asks where; Save reuses the last place).
    pub fn save_job(&mut self, ask: bool) {
        let safe: String = self.job_name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '.' || c == ' ' { c } else { '_' }).collect();
        let path = match (&self.job_path, ask) {
            (Some(p), false) => p.clone(),
            _ => {
                let dir = if !self.cfg.export_dir.is_empty() { PathBuf::from(&self.cfg.export_dir) } else { library::documents_dir() };
                let _ = std::fs::create_dir_all(&dir);
                match rfd::FileDialog::new().add_filter("Sheet nesting job", &[jobfile::EXT]).set_directory(&dir).set_file_name(format!("{safe}.{}", jobfile::EXT)).save_file() {
                    Some(p) => p,
                    None => return,
                }
            }
        };
        self.save_job_to(&path);
    }

    pub fn save_job_to(&mut self, path: &std::path::Path) {
        // UP9: a job a newer version saved is never saved by this one.
        if let Some(why) = self.read_only() {
            self.status = format!("Not saved: this job is read-only on this PC. {why}");
            return;
        }
        // Someone else (an agent) changed the file since the window last read
        // or wrote it: don't write over their work without asking which to keep.
        if let Some(link) = self.job_link.clone().filter(|l| l.path == path) {
            let m = filewatch::mtime(path);
            if m.is_some() && m != link.mtime && jobfile::load(path).is_ok_and(|d| engine::imports::job_sig(&d) != link.disk_sig) {
                self.pending = Some(Pending::JobFileChanged { path: path.to_path_buf() });
                self.status = "Not saved: the job's file was changed by another program — choose which version to keep first.".into();
                return;
            }
        }
        // UP7: never over a file a newer version saved: asked before any
        // question, and again under the write lock below.
        let versions = self.versions();
        if let Err(e) = jobfile::may_save(path, &versions) {
            self.status = format!("Couldn't save the job: {e}");
            return;
        }
        crate::shared::pause("window save: checked");
        // A Library job's sheets are booked when it's saved to the Library,
        // after its revision check (LB8): saved to a file, it leaves the
        // stock alone, and the file is a copy holding none of its sheets or
        // remnants (as LB9's copy), so it never gives back what the record
        // holds (LB13).
        let library_job = self.job_lib_id.is_some();
        if !library_job && !self.ready_to_save(stockui::SaveTarget::File(path.to_path_buf())) {
            return;
        }
        // UP7: from the version check through the write, under the
        // Library's write lock, and checked before any sheet is booked, so a
        // newer version's save in between is never written over and a
        // refused save books nothing.
        // The shop version is read again under the lock: a roll back that
        // landed while this save waited makes this PC's release the one
        // left, and the shop read-only on it (UP26).
        let mut versions = versions;
        let lock = match jobfile::save_lock(&self.library_dir()).and_then(|l| {
            versions = self.versions();
            jobfile::may_save(path, &versions).map(|_| l)
        }) {
            Ok(l) => l,
            Err(e) => {
                self.status = format!("Couldn't save the job: {e}");
                return;
            }
        };
        let stock_note = if library_job {
            self.result.normalise(&self.spec);
            " — its sheets are booked when it's saved to the Library.".to_string()
        } else {
            self.stock_on_save()
        };
        let (mut formats, mut held) = (self.result.formats.clone(), self.held.clone());
        if library_job {
            engine::stockflow::forget_booking(&mut formats, &mut held);
        }
        let j = jobfile::JobFile {
            // As the file records it once saved (UP5), so the file watcher
            // takes the file as this save's.
            program_version: Some(updates::VERSION.to_string()),
            formats,
            held,
            // The window books the stock on every save (stock_on_save), a
            // Library job's only when saved to the Library.
            booked: !library_job,
            library: None,
            ..self.current_jobfile()
        };
        let saved = jobfile::save_under(path, &j, &versions, lock.as_ref());
        drop(lock);
        match saved {
            Ok(()) => {
                if library_job {
                    // The file is a copy (LB13): the window doesn't follow
                    // it, or an agent's change to it, reloaded, would drop
                    // the job's booking and the next Save to library would
                    // take its sheets again. Nor does the job keep it as its
                    // own file: Save asks where, as for any Library job.
                    self.job_path = None;
                    self.job_link = None;
                    self.store_job();
                } else {
                    self.link_job_file(path, &j);
                }
                self.mark_job_saved(self.cur_job);
                // An agent's one-step undo copy is from before this save: undoing
                // to it would drop what was just saved.
                let _ = std::fs::remove_file(engine::session::backup_path(path));
                self.note_recent_job(path);
                self.status = format!("Saved job {} to {}{stock_note}", self.job_name, path.display());
            }
            Err(e) => self.status = format!("Couldn't save the job: {e}"),
        }
    }

    /// When the program opens: settle which Library this PC works in (UP17:
    /// a trial the shop moved on from ends, back to the shop folder; UP18:
    /// the tried release's one-time changes on the copy), then reopen the
    /// active job from that Library (AJ2), so no job of the old one stays
    /// open (S6).
    pub fn open_at_start(&mut self) {
        self.resolve_trial_at_start();
        if let Some(id) = crate::jobtree::active_job_id(&self.cfg.active_job) {
            self.open_library_job(id);
            if self.job_lib_id != Some(id) {
                self.cfg.active_job.clear();
            } else {
                self.status = format!("Reopened the active job {}.", self.job_name);
            }
        }
    }

    /// JX22: an open file already has a row. Don't read a network share
    /// to compare recent paths while drawing the list.
    pub(crate) fn open_file_index(&self, path: &std::path::Path) -> Option<usize> {
        self.jobs.iter().enumerate().position(|(i, j)| {
            let link = if i == self.cur_job { &self.job_link } else { &j.file };
            link.as_ref().is_some_and(|l| l.path == path || (cfg!(windows) && l.path.as_os_str().eq_ignore_ascii_case(path.as_os_str())))
        })
    }

    /// Reopening a file brings its work to the front, including edits.
    pub fn open_job_file(&mut self, path: &std::path::Path) {
        // N1: no job is opened while a roll out runs.
        if self.rollout.rolling {
            self.status = rolloutui::ROLLING.into();
            return;
        }
        if let Some(i) = self.open_file_index(path) {
            self.switch_to_job(i);
            if self.cur_job == i {
                self.reveal_job = true;
                self.status = format!("{} is already open.", self.job_name);
            }
            return;
        }
        let (j, written) = match jobfile::load_versioned(path) {
            Ok(j) => j,
            Err(e) => {
                self.status = format!("Couldn't open {}: {e}", path.display());
                return;
            }
        };
        let disk = j.clone();
        let name = self.unique_job_name(&j.name).unwrap_or_else(|| j.name.clone());
        self.store_job();
        let tried = 0;
        self.jobs.push(Job { week: if j.week.is_empty() { "Opened jobs".into() } else { j.week }, name, parts: j.parts, spec: j.spec.clone(), result: { let mut r = nest::NestResult { sheets: j.sheets, formats: j.formats, method: j.method, tried }; r.normalise(&j.spec); r }, stale: j.stale, zoned: j.zoned, held: j.held.clone(), lib_read: libui::LibRead { revision: 0, restore: 0, parts: j.library_parts, repeats: j.repeats }, material_names: engine::material::names_read(j.spec.material, &j.material_name), read_only: self.versions().at(path).newer(written.as_deref()).map(|n| n.message()), tube_parts: j.tube_parts.clone(), bar_plan: j.bar_plan.clone(), ..Default::default() });
        let i = self.jobs.len() - 1;
        self.open_job_then(i, false);
        self.cut_lines = j.cut_lines;
        self.manual_cuts = j.manual_cuts;
        self.stale = j.stale;
        self.erp_job = j.erp;
        self.review = j.review;
        self.job_lib_id = None;
        self.refresh();
        self.link_job_file(path, &disk);
        self.store_job();
        self.mark_job_saved(self.cur_job);
        self.note_recent_job(path);
        let work = self.job_work();
        self.status = format!("Opened job {} from {} — {} · {} sheet pcs · {} tube pcs.", self.job_name, path.display(), work.kind, work.sheet_pieces, work.tube_pieces);
        if let Some(why) = self.read_only() {
            self.status = format!("Opened job {} read-only. {why}", self.job_name);
        }
    }

    /// UP7, UP8: the versions this window's files are judged by: this
    /// program's, and the shop's when its Library is a shop.
    pub fn versions(&self) -> shared::Versions {
        shop::versions(&self.library_dir(), updates::VERSION)
    }

    /// UP9: why the job in front is read-only here (a newer version saved
    /// it), or None.
    pub fn read_only(&self) -> Option<String> {
        self.jobs.get(self.cur_job).and_then(|j| j.read_only.clone())
    }

    /// AG10: a programmer has checked the open job an agent prepared. Its
    /// questions go with the review; agents may then write its programs,
    /// book its stock and save it to the Library.
    pub fn mark_reviewed(&mut self) {
        if self.review.take().is_none() {
            return;
        }
        self.store_job();
        // Agents read the job's file, so the mark is saved into it at once.
        match self.job_path.clone() {
            Some(p) => {
                self.save_job_to(&p);
                self.status = if jobfile::load(&p).is_ok_and(|j| j.review.is_none()) {
                    format!("{} marked as reviewed and saved: an agent may now write its programs.", self.job_name)
                } else {
                    format!("{} is marked as reviewed here, but its file wasn't saved, so agents still see it waiting. {}", self.job_name, self.status)
                };
            }
            None => self.status = format!("{} marked as reviewed. Save it to a file for an agent to carry on.", self.job_name),
        }
    }

    /// A question names a part. Only jump when it still identifies one
    /// drawing in this job. A renamed or ambiguous part needs a person.
    fn review_part(&self, name: &str) -> Option<usize> {
        let mut matches = self.parts.iter().enumerate().filter(|(_, p)| p.name == name);
        let (index, _) = matches.next()?;
        (!name.is_empty() && matches.next().is_none()).then_some(index)
    }

    /// AG10, UX11: the review stays visible above the job. All questions
    /// are available without pushing the drawing or sheet off the screen.
    fn review_banner(&mut self, ui: &mut egui::Ui) {
        let Some(review) = &self.review else { return };
        let questions = &review.questions;
        let mut inspect = None;
        let mut reviewed = false;
        let t = th();
        egui::Panel::top("review")
            .frame(egui::Frame::new().fill(t.warn_bg).inner_margin(egui::Margin::symmetric(10, 4)).stroke(Stroke::new(1.0, t.border)))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let compact = ui.available_width() < 760.0;
                    let title = if compact { "Review agent work" } else { "Agent work awaiting review" };
                    ui.label(design::heading(ui, title, 14.0).color(t.warn_fg)).on_hover_text(&self.job_name);
                    if let Some(q) = questions.first() {
                        let trigger = design::count_button(ui, "Questions", questions.len())
                            .on_hover_text("See every question and inspect the affected parts.");
                        let ctx = ui.ctx();
                        let bounds = ctx.content_rect();
                        let height = (bounds.bottom() - trigger.rect.bottom() - 82.0).clamp(112.0, 460.0);
                        let show = ctx.data(|d| d.get_temp::<bool>(egui::Id::unique("review_demo"))).unwrap_or(false);
                        let popup = egui::Popup::menu(&trigger).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                        let popup = if show { popup.open_memory(Some(egui::SetOpenCommand::Bool(true))) } else { popup };
                        design::popup(&trigger, popup, |ui| {
                            ui.set_width((bounds.width() - 60.0).clamp(242.0, 466.0));
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                            ui.add(egui::Label::new(design::heading(ui, &self.job_name, 15.0)).wrap());
                            ui.label(design::secondary("Check the cuts and marks against the drawing."));
                            ui.separator();
                            let list = egui::ScrollArea::vertical().id_salt(("questions", self.cur_job)).max_height(height)
                                .auto_shrink([false, true]).show(ui, |ui| {
                                for (k, question) in questions.iter().enumerate() {
                                    if k > 0 { ui.separator(); }
                                    let part = self.review_part(&question.part);
                                    ui.horizontal_wrapped(|ui| {
                                        let name = if question.part.is_empty() { "Job" } else { &question.part };
                                        ui.label(design::heading(ui, format!("{}  ·  {name}", k + 1), 13.5));
                                        if let Some(i) = part
                                            && ui.link("Inspect part").on_hover_text("Open the 2D drawing. The review stays open.").clicked()
                                        {
                                            inspect = Some(i);
                                            ui.close();
                                        }
                                    });
                                    if !question.contours.is_empty() {
                                        let which = question.contours.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
                                        let label = if question.contours.len() == 1 { "Contour" } else { "Contours" };
                                        ui.add(egui::Label::new(design::secondary(format!("{label} {which}"))).wrap());
                                    }
                                    ui.add(egui::Label::new(&question.text).wrap());
                                }
                            });
                            ui_parts::fade_if_more(ui, &list);
                        });
                        let space = ui.available_width() - 166.0;
                        if space > 104.0 {
                            let text = format!("{}  ·  {}", q.part, q.text).replace(['\n', '\r'], " ");
                            let (short, _) = design::elide(ui, &text, FontId::proportional(13.0), space.min(680.0));
                            ui.label(RichText::new(short).size(13.0).color(t.warn_fg)).on_hover_text(text);
                        }
                    }
                    reviewed = ui.button("Mark as reviewed").on_hover_text(
                        "Confirm you checked the cuts and marks against the drawings. This lets agents write programs, book sheets and save the job to the Library."
                    ).clicked();
                });
            });
        if let Some(i) = inspect {
            self.switch_workspace(Workspace::Cutting2D);
            self.open_part(i);
        } else if reviewed {
            self.mark_reviewed();
        }
    }

    pub fn open_job_dialog(&mut self) {
        // Starts where jobs are saved by default.
        let dir = self.cfg.recent_jobs.first().and_then(|p| PathBuf::from(p).parent().map(|d| d.to_path_buf())).unwrap_or_else(|| self.export_dir());
        if let Some(f) = rfd::FileDialog::new().add_filter("Sheet nesting job", &[jobfile::EXT]).set_directory(&dir).pick_file() {
            self.open_job_file(&f);
        }
    }

    /// A job file just opened or saved goes to the top of the recent list.
    pub fn note_recent_job(&mut self, path: &std::path::Path) {
        let p = path.display().to_string();
        self.cfg.recent_jobs.retain(|r| r != &p);
        self.cfg.recent_jobs.insert(0, p);
        self.cfg.recent_jobs.truncate(8);
        // A screenshot run keeps it in memory only: it never saves the
        // settings (its flags, such as --machine-gas, change them for the
        // picture alone).
        if !self.shot_mode_now() {
            let _ = self.cfg.save();
        }
    }

    /// The Open job menu: recent job files, the library, or any file.
    pub fn open_job_menu(&mut self, ui: &mut egui::Ui) {
        let width = (ui.ctx().content_rect().width() - 48.0).clamp(300.0, 458.0);
        let height = (ui.ctx().content_rect().height() - 195.0).max(225.0);
        ui.set_width(width);
        ui.set_max_height(height);
        if !self.libui.loaded {
            self.lib_refresh();
        }
        // One list of the jobs saved lately, wherever they were saved — job
        // files and the Library's jobs — newest first.
        enum Src {
            File(PathBuf),
            Lib(u64),
        }
        let mut rows: Vec<(u64, String, String, Src, bool)> = vec![];
        // The explorer and the menu share file availability and dates.
        // Never hit a network share for each row on every paint.
        let modified = self.libui.recent.modified(&self.cfg.recent_jobs, Some(ui.ctx()));
        for (path, time) in self.cfg.recent_jobs.iter().zip(modified) {
            let (folder, name) = crate::libui::recent_name(path);
            rows.push((time.unwrap_or(0), name.into(), folder.into(), Src::File(path.into()), time.is_some()));
        }
        for e in self.libui.entries.iter().filter(|e| e.kind == library::Kind::Job) {
            // Its folder as the Library's folder tree shows it (JX10).
            let folder = self.libui.jobs.tree.path(self.libui.jobs.tree.folder_of(e.id));
            let kind = e.work_kind().unwrap_or("Job");
            let mut what = if e.count_a > 0 || e.count_b > 0 {
                format!("{kind} · {} · {}", self.mat_thk(e.material, e.thickness), design::count(e.count_b, "sheet"))
            } else {
                kind.to_string()
            };
            if !folder.is_empty() {
                what.push_str(&format!(" · {folder}"));
            }
            rows.push((e.updated, e.name.clone(), what, Src::Lib(e.id), true));
        }
        rows.sort_by(|a, b| b.0.cmp(&a.0));
        ui.horizontal(|ui| {
            ui.label(design::heading(ui, "Recent jobs", 15.0));
            ui.label(design::secondary("Files and Library · newest first"));
        });
        // The Library's jobs are missing because it can't be reached (LB11).
        if let Some(e) = self.libui.error.clone() {
            let (again, folder) = crate::libui::unreachable_note(ui, &format!("Library jobs aren't listed: {e}"));
            if again {
                self.lib_retry();
            }
            if folder {
                self.open_settings_at(crate::settings_ui::Section::Folders, "Library folder");
                ui.close();
            }
        }
        if rows.is_empty() && self.libui.error.is_none() {
            ui.label(design::secondary("Jobs appear here after you open or save them."));
        }
        let id = egui::Id::unique("open_job_search");
        let mut needle = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_default();
        let show_search = rows.len() > 6 || !needle.is_empty();
        let enter = show_search && design::search(ui, &mut needle, "Find a recent job or folder", width);
        let n = needle.trim().to_lowercase();
        if !n.is_empty() {
            rows.retain(|(_, name, detail, _, _)| name.to_lowercase().contains(&n) || detail.to_lowercase().contains(&n));
            if rows.is_empty() {
                ui.label(design::secondary("No matching jobs. Clear search or browse for a file."));
            }
        }
        // Only open an unambiguous result from the keyboard.
        let unique = enter && rows.len() == 1;
        let mut open_file = None;
        let mut open_lib = None;
        let now = self.clock.now();
        let when = |t: u64| {
            if t == 0 {
                return String::new();
            }
            let days = now.saturating_sub(t) / 86_400;
            match days {
                0 => "today".to_string(),
                1 => "yesterday".to_string(),
                d => format!("{d} days ago"),
            }
        };
        let h = (ui.available_height() - 91.0).clamp(94.0, 382.0);
        egui::ScrollArea::vertical().max_height(h).auto_shrink([false, true]).show(ui, |ui| {
            for (t, name, detail, src, exists) in rows.iter().take(14) {
                let source = match src {
                    Src::File(_) if !exists => "File unavailable",
                    Src::File(_) => "File",
                    Src::Lib(_) => "Library",
                };
                let line = if detail.is_empty() { source.to_owned() } else { format!("{source}   ·   {detail}") };
                let row = ui.add_enabled_ui(*exists, |ui| design::record(ui, name, &line, &when(*t), None, false)).inner;
                let row = row.on_disabled_hover_text("File moved, deleted or unavailable. Browse to open it from another folder.");
                if *exists && (row.clicked() || unique) {
                    match src {
                        Src::File(p) => open_file = Some(p.clone()),
                        Src::Lib(id) => open_lib = Some(*id),
                    }
                }
                if let Src::Lib(id) = src && let Some(note) = self.in_use_note(*id) {
                    crate::inuseui::in_use_chip(ui, &note);
                }
            }
        });
        ui.separator();
        let browse = ui_parts::menu_row(ui, ui_parts::Icon::Folder, "Browse for a job file…", "Ctrl + O");
        let library = ui_parts::menu_row(ui, ui_parts::Icon::Library, "Library…", "All saved jobs and products");
        if browse || library || open_file.is_some() || open_lib.is_some() {
            needle.clear();
            ui.close();
        }
        ui.data_mut(|d| d.insert_temp(id, needle));
        if browse {
            self.open_job_dialog();
        } else if library {
            self.libui.open = true;
            self.libui.tab = 0;
        } else if let Some(p) = open_file {
            self.open_job_file(&p);
        } else if let Some(id) = open_lib {
            self.open_library_job(id);
        }
    }

    /// The next part colour.
    pub fn color_seq_next(&mut self) -> usize {
        self.color_seq += 1;
        self.color_seq - 1
    }

    /// Name rule from the original (MECHANICS.md first table, #9): if the
    /// name is taken, try "Name (1)" … "Name (9)"; give up after 9 tries or when the
    /// name is longer than 250 characters.
    pub fn unique_job_name(&self, base: &str) -> Option<String> {
        let taken = |n: &str| self.jobs.iter().enumerate().any(|(i, j)| if i == self.cur_job { self.job_name == n } else { j.name == n });
        if base.chars().count() > 250 {
            return None;
        }
        if !taken(base) {
            return Some(base.to_string());
        }
        (1..10).map(|k| format!("{base} ({k})")).find(|n| !taken(n))
    }

    pub fn new_job_in_week(&mut self, week: String) {
        let Some(name) = self.unique_job_name("New job") else {
            self.status = "Couldn't create the job: 'New job (1)' to '(9)' are all taken.".into();
            return;
        };
        self.store_job();
        self.jobs.push(Job::new(week, name, vec![], engine::with_prefs(&self.spec, &self.cfg), NestResult::default()));
        self.job_search.clear();
        let i = self.jobs.len() - 1;
        self.open_job(i);
        self.status = format!("“{}” is ready. Add sheet or tube parts.", self.job_name);
    }

    /// Copy the open job, products and sheets included, under the same name rule.
    pub fn copy_job(&mut self) {
        let base = self.job_name.clone();
        let Some(name) = self.unique_job_name(&base) else {
            self.status = format!("Couldn't copy: '{base} (1)' to '(9)' are all taken.");
            return;
        };
        self.store_job();
        let mut j = self.jobs[self.cur_job].clone();
        j.name = name;
        // Not the original's library record or file, or saving the copy would
        // overwrite it; and never saved.
        j.lib_id = None;
        j.library_sig = None;
        j.file = None;
        j.saved = None;
        // Nor its stock: the copy takes its own sheets when it's saved, and the
        // original's remnants stay the original's.
        j.held.clear();
        for f in j.result.formats.iter_mut() {
            f.made.clear();
            f.made_from = 0;
        }
        // Nor its work order: the copy's nest would replace the original's.
        if let Some(e) = j.erp.as_mut() {
            e.work_order = None;
            e.sent = None;
        }
        self.jobs.insert(self.cur_job + 1, j);
        self.job_search.clear();
        self.jobs_reindexed();
        let i = self.cur_job + 1;
        self.open_job(i);
        self.status = format!("Copied job to {}.", self.job_name);
    }

    /// The sheet number Jobs shows for each layout and how often it is cut.
    pub fn sheet_groups(&self) -> Vec<(usize, usize)> {
        engine::sheet_rows(&self.result, &self.spec, Some(self.cur_sheet))
    }

    /// Add part drawings as parts (dropped on the window, picked in the
    /// system's file picker). A drawing with several layer rows, or rows that
    /// start as Leave out (DX3), opens the Import drawings window instead,
    /// picked and with its cut technology panel open, so its layers are set
    /// before it comes in (IM12).
    pub fn import_drawings(&mut self, paths: Vec<PathBuf>) {
        let Some(paths) = self.import_xml_files(paths, |p| p) else { return };
        let mut added = 0;
        let mut notes: Vec<String> = vec![];
        let mut first = true;
        let mut layered: Vec<PathBuf> = vec![];
        for path in paths {
            let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Drawing".into());
            let reads = match formats::read_file(&path, None, &self.cfg) {
                Ok(p) => formats::incoming(&stem, p),
                Err(e) => {
                    notes.push(e);
                    continue;
                }
            };
            if reads.iter().any(|r| r.part.drawing.layers().len() > 1 || !r.part.drawing.hidden.is_empty()) {
                layered.push(path);
                continue;
            }
            added += self.add_drawing(&reads, &Default::default(), &mut notes, &mut first);
        }
        if !layered.is_empty() {
            self.review_drawings(layered);
        }
        self.finish_import(added, notes);
    }

    /// Open the Import drawings window on drawings whose layers need a look
    /// (IM12): picked, the first shown, with the cut technology panel open.
    fn review_drawings(&mut self, files: Vec<PathBuf>) {
        let Some(dir) = files.first().and_then(|f| f.parent()).map(std::path::Path::to_path_buf) else { return };
        let mut dirs = vec![dir];
        dirs.extend(self.cfg.import_dirs.iter().map(PathBuf::from));
        self.importui.show(&dirs);
        self.importui.picked = files.iter().cloned().collect();
        self.importui.focus = files.first().cloned();
        self.importui.panel.open = true;
        let names: Vec<String> = files.iter().filter_map(|f| f.file_name()).map(|n| n.to_string_lossy().to_string()).collect();
        self.status = format!("{} {} layers: set them in Cut technology, then Import.", names.join(", "), if names.len() == 1 { "has several" } else { "have several" });
    }

    /// Import drawings from the Import drawings window (IM11): each with the
    /// drawing as its preview read it and what was set for it there, or read
    /// now with the layer roles it starts with. A drawing set in the preview
    /// whose file changed since comes in as it starts, and the notes say so.
    pub fn import_chosen(&mut self, files: Vec<(PathBuf, importui::Chosen)>) {
        let Some(files) = self.import_xml_files(files, |(p, _)| p) else { return };
        let mut added = 0;
        let mut notes: Vec<String> = vec![];
        let mut first = true;
        for (path, chosen) in files {
            let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Drawing".into());
            let (reads, choices) = match chosen {
                importui::Chosen::Read(d, c) => (d.reads.clone(), c),
                read_now => {
                    if matches!(read_now, importui::Chosen::Changed) {
                        notes.push(format!("{stem}: the file or the import settings changed after its layers and contours were set in the preview, so it came in as it starts; set them again in Cut technology"));
                    }
                    match formats::read_file(&path, None, &self.cfg) {
                        Ok(p) => (formats::incoming(&stem, p), Default::default()),
                        Err(e) => {
                            notes.push(e);
                            continue;
                        }
                    }
                }
            };
            added += self.add_drawing(&reads, &choices, &mut notes, &mut first);
        }
        self.finish_import(added, notes);
    }

    /// Lantek import files (xsd\Importers: <Import><Product …>) go to the XML
    /// importer, in order; the other files come back, or None when there are none.
    fn import_xml_files<T>(&mut self, files: Vec<T>, path: fn(&T) -> &PathBuf) -> Option<Vec<T>> {
        let (xml, rest): (Vec<T>, Vec<T>) = files.into_iter().partition(|f| path(f).extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")));
        for x in &xml {
            self.import_xml(path(x));
        }
        (!rest.is_empty()).then_some(rest)
    }

    /// Make each part of one drawing file with the layers and contours chosen
    /// for it (IM11; `engine::imports::chosen_part`, as `import-drawing`) and
    /// add it to the job; how many were added.
    fn add_drawing(&mut self, reads: &[formats::Incoming], choices: &engine::imports::DrawingChoices, notes: &mut Vec<String>, first: &mut bool) -> usize {
        let roles = choices.roles(reads);
        let mut added = 0;
        for (ix, inc) in reads.iter().enumerate() {
            match engine::imports::chosen_part(&self.cfg, &self.spec, inc, &roles, choices.of(ix), self.color_seq) {
                Ok((part, n)) => {
                    if *first {
                        self.checkpoint();
                        *first = false;
                    }
                    notes.extend(n);
                    self.parts.push(part);
                    self.color_seq += 1;
                    added += 1;
                }
                Err(e) => notes.push(e),
            }
        }
        added
    }

    fn finish_import(&mut self, added: usize, mut notes: Vec<String>) {
        if added > 0 {
            let first = self.parts.len() - added;
            match self.library() {
                Ok(lib) => {
                    let machine = self.cfg.machine();
                    let batch = engine::repeats::Batch {lib:&lib, spec:&self.spec,machine:&machine,job:&self.job_name,write:self.review.is_none() && self.read_only().is_none()};
                    let result = batch.import(&mut self.parts, first,&mut self.lib_read.repeats,&Default::default());
                    notes.push(format!("Part Library · {}",result.unwrap_or_else(|e| e)));
                    self.libui.loaded = false;
                }
                Err(e) => notes.push(format!("Part Library unavailable · {e}")),
            }
            self.follow_product(self.parts.len().checked_sub(1));
            self.stale = true;
            self.refresh();
        }
        if added == 0 && notes.is_empty() {
            return; // the Import drawings window shows the rest (IM12)
        }
        let imported = format!("Imported {}", design::count(added, "drawing"));
        self.status = if notes.is_empty() {
            format!("{imported}. Check quantities, then choose Nest all.")
        } else {
            format!("{imported}. {}", notes.join(" · "))
        };
        // The same, as a card on the drawing with the next steps.
        let first = self.parts.len() - added;
        let new = &self.parts[first..];
        let pcs = crate::engine::ordered_pieces(new);
        let mut names: Vec<String> = new.iter().take(4).map(|p| format!("{} × {}", p.name, p.qty)).collect();
        if added > 4 {
            names.push(format!("and {} more", added - 4));
        }
        let mut lines = vec![format!("{} · {}", names.join(" · "), self.mat_thk(self.spec.material, self.spec.thickness))];
        lines.extend(notes.iter().take(4).cloned());
        if added > 0 {
            self.reveal_part(first);
        }
        self.result_card = Some(ResultCard {
            title: if added == 0 { "Nothing imported".to_string() } else { format!("{imported} · {}", design::count(pcs, "piece")) },
            lines: if added == 0 { notes.clone() } else { lines },
            warn: added == 0 || !notes.is_empty(),
            actions: if added == 0 { vec![] } else { vec![("Nest all".to_string(), CardAct::NestAll), ("Find parts".to_string(), CardAct::ShowPart(first)), ("Sheet settings".to_string(), CardAct::SheetTab)] },
        });
    }

    /// Finish drawings that waited for the layer question.
    /// Save the selected part as DXF (outline and holes on CUT, marking on MARK),
    /// with a one-line text file of the same name beside it — the way the original
    /// hands a part to its bending program (rule DF1).
    pub fn export_part_dxf(&mut self, idx: usize) {
        let Some(p) = self.parts.get(idx) else { return };
        let g = p.geometry();
        let marks = p.custom.as_ref().map_or(vec![], |c| c.marks.clone());
        let text = dxf::write(&g.outline, &g.holes, &marks);
        let safe = |s: &str| s.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect::<String>();
        let dir = library::documents_dir()
            .join(safe(&self.job_name))
            .join("parts");
        let base = safe(&p.name);
        let info = format!("{} / {} / {} mm", p.name, crate::engine::material::name_or(self.spec.material, "?"), self.spec.thickness);
        let res = (|| -> std::io::Result<PathBuf> {
            std::fs::create_dir_all(&dir)?;
            let f = dir.join(format!("{base}.dxf"));
            std::fs::write(&f, text)?;
            std::fs::write(dir.join(format!("{base}.txt")), info + "\n")?;
            Ok(f)
        })();
        self.status = match res {
            Ok(f) => format!("Saved {} as DXF: {}", p.name, f.display()),
            Err(e) => format!("Couldn't save the DXF: {e}"),
        };
    }

    /// Carry out the answer to "this part has technology".
    pub fn apply_tech_choice(&mut self, idx: usize, draft: Part, choice: TechChoice) {
        if idx >= self.parts.len() {
            return;
        }
        self.checkpoint();
        match choice {
            TechChoice::EditCopy => {
                // Original inserts a copy of the part (rule PT2).
                let mut copy = draft;
                copy.tech = None;
                let base = self.parts[idx].name.clone();
                copy.name = engine::copy_name(&self.parts, &base);
                copy.color = self.color_seq;
                self.color_seq += 1;
                // Placed indices keep pointing at the same parts.
                engine::insert_part(&mut self.parts, &mut self.result.sheets, idx + 1, copy);
                self.follow_product(Some(idx + 1));
                self.status = format!("Kept '{}' with its technology; the change went to '{}'.", base, self.parts[idx + 1].name);
            }
            TechChoice::EditPart => {
                let mut p = draft;
                p.tech = None;
                self.status = format!("Changed '{}'; its technology was removed.", p.name);
                self.parts[idx] = p;
                engine::refit_placed(&self.parts, &mut self.result.sheets, idx);
            }
        }
        self.stale = true;
        self.refresh();
    }

    /// Material/thickness change while parts are nested (original asks once:
    /// keep the nestings, remove them and free their sheets, or cancel — rule PT4).
    pub fn apply_spec_change(&mut self, new_spec: SheetSpec, remove_nestings: bool) {
        self.checkpoint();
        self.spec = new_spec;
        if remove_nestings {
            let n = self.result.sheets.len();
            self.result = NestResult::default();
            self.sel_placed = None;
            self.status = format!("Freed {}. Nest again for the new material.", design::count(n, "nested sheet"));
        } else {
            self.stale = true;
            self.status = "Kept the nested sheets; they're marked Modified.".into();
        }
        self.refresh();
    }

    /// The question dialog, when one is waiting.
    fn pending_dialog(&mut self, ctx: &egui::Context) {
        let Some(p) = self.pending.clone() else { return };
        if let Pending::JobFileChanged { path } = &p {
            if self.job_file_dialog(ctx, path) {
                self.pending = None;
            }
            return;
        }
        // EXP4: a machine picked in the Export review, or a machine ticked.
        let review_machine = self.cfg.active_machine;
        let (mut rebuild, mut flip): (bool, Option<(usize, bool)>) = (false, None);
        let mut send_flip = None;
        let title = match &p {
            Pending::TechPartEdit { .. } => "Part with technology",
            Pending::NestedSpecChange { .. } => "Nested parts will change",
            Pending::JobFileChanged { .. } => "Job changed on disk",
            Pending::ExportReview { .. } => "Export CNC programs",
        };
        let mut close = design::escape(ctx, title);
        use design::Tone;
        let width = if matches!(p, Pending::ExportReview { .. }) { 684.0 } else { 534.0 };
        design::prompt(ctx, title, title, width).show(ctx, |ui| {
            design::window_body(ui);
            match p {
                Pending::ExportReview { problems, checks, also, earlier, send } => {
                    // What will be written, for which machine and where.
                    let n = self.result.sheets.len();
                    let dir = self.export_dir().join(engine::safe_name(&self.job_name));
                    let (programs, files) = self.review_programs();
                    let old = std::fs::read_dir(&dir).map_or(0, |rd| rd.flatten().filter(|e| e.path().is_file()).count());
                    let ticked: Vec<usize> = also.iter().filter(|r| r.ticked).map(|r| r.machine).collect();
                    let max_h = (ctx.content_rect().height() - if send.is_some() { 254.0 } else { 202.0 }).max(164.0);
                    let review = egui::ScrollArea::vertical().id_salt("export_details").max_height(max_h)
                        .auto_shrink([false, true]).show(ui, |ui| {
                        // Put findings ahead of destinations, including on short screens.
                        if !problems.is_empty() {
                            let mut issues = vec!["These sheets would cut parts into each other or past the sheet.".to_string()];
                            for &(k, pairs, off) in &problems {
                                let mut w = vec![];
                                if pairs > 0 { w.push(design::count(pairs, "overlap")); }
                                if off > 0 { w.push(format!("{} off the sheet", design::count(off, "part"))); }
                                issues.push(format!("Sheet {} · {}", k + 1, w.join(", ")));
                            }
                            design::message(ui, Tone::Danger, &issues.join("\n"));
                        }
                        if checks.is_empty() && problems.is_empty() && programs > 0 && self.nverify.check_safe && self.plans.len() >= n {
                            let checked = design::count(n, "sheet");
                            design::message(ui, Tone::Good, &format!("Machining checks passed on {checked}."));
                        }
                        if !checks.is_empty() {
                            let total: usize = checks.iter().map(|c| c.1).sum();
                            let which = checks.iter().map(|c| (c.0 + 1).to_string()).collect::<Vec<_>>().join(", ");
                            ui.horizontal_wrapped(|ui| {
                                design::badge(ui, Tone::Warning, &design::count(total, "machining issue"));
                                if ui.button("Review issues").on_hover_text(format!("Show the findings on sheets {which}")).clicked() {
                                    self.nverify.all_sheets = true;
                                    self.verify_nest();
                                    close = true;
                                }
                                let label = if checks.len() == 1 { "Sheet" } else { "Sheets" };
                                ui.add(egui::Label::new(design::secondary(format!("{label} {which}"))).wrap());
                            });
                        }
                        // EXP6: consequences first. Keep paths and individual file names below.
                        let warnings = review_warnings(programs, self.nverify.check_safe, old, &earlier);
                        if !warnings.is_empty() {
                            design::message(ui, Tone::Warning, &warnings);
                        }
                        design::inset(ui, "Output", |ui| {
                            egui::Grid::new("export_review").num_columns(2).max_col_width((ui.available_width() - 108.0).max(178.0)).spacing([14.0, 6.0]).show(ui, |ui| {
                                // SR1, SR21: one program per nesting, the sheets cut counted with their cycles.
                                let qty = self.sheets_summary();
                                grid_row(ui, RichText::new("Sheets").color(th().text_dim), |ui| ui.add(egui::Label::new(RichText::new(format!("{qty}  ·  {}", self.job_name)).strong()).wrap()));
                                // The machine can be changed here, without leaving the review;
                                // its program format comes with it (MK1).
                                if grid_row(ui, RichText::new("Machine").color(th().text_dim), |ui| self.machine_combo(ui, 258.0)) {
                                    self.refresh();
                                }
                                // EXP4: the other machines' rows follow the machine picked.
                                rebuild |= self.cfg.active_machine != review_machine;
                                // Machines changed in Settings would leave the rows behind:
                                // the review closes; Export CNC shows it again.
                                close |= self.setui.open;
                                grid_row(ui, RichText::new("Post").color(th().text_dim), |ui| ui.label(self.cfg.machines.get(self.cfg.active_machine).map_or("—".to_string(), |m| m.post_name())));
                                grid_row(ui, RichText::new("Files").color(th().text_dim), |ui| ui.add(egui::Label::new(files).wrap()));
                                grid_row(ui, RichText::new("Folder").color(th().text_dim), |ui| ui.add(egui::Label::new(RichText::new(dir.display().to_string()).monospace().size(12.0)).wrap()));
                            });
                            ui.label(design::secondary("Programs follow the Cutting path, including lead-ins and manually chosen cut order."));
                        });
                        if !earlier.is_empty() {
                            design::inset(ui, "Earlier programs", |ui| {
                                for (i, e) in earlier.iter().enumerate() {
                                    if i > 0 { ui.separator(); }
                                    let who = e.machines.iter().map(|&k| engine::overflow::machine_name(&self.cfg, k)).collect::<Vec<_>>().join(", ");
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(design::heading(ui, who, 13.0));
                                        ui.add(egui::Label::new(RichText::new(e.dir.display().to_string()).monospace().size(12.0)).wrap());
                                    });
                                    if let Some(why) = &e.unread {
                                        ui.add(egui::Label::new(RichText::new(format!("Cannot check · {why}")).color(th().warn_fg)).wrap());
                                    }
                                    if !e.files.is_empty() {
                                        let label = format!("Will remove {}", design::count(e.files.len(), "earlier program file"));
                                        egui::CollapsingHeader::new(label).id_salt(&e.dir).show(ui, |ui| {
                                            for f in &e.files {
                                                let name = f.file_name().unwrap_or(f.as_os_str()).to_string_lossy();
                                                ui.add(egui::Label::new(RichText::new(name).monospace().size(12.0)).wrap());
                                            }
                                        });
                                    }
                                }
                            });
                        }
                        // EXP4: the same sheets for other machines, each into its own folder.
                        if !also.is_empty() {
                            design::inset(ui, "Additional machines", |ui| {
                                ui.label(design::secondary("Write the same sheets with each machine’s own lead-ins, micro-joints, post and programs folder."));
                                for (i, row) in also.iter().enumerate() {
                                    let Some(m) = self.cfg.machines.get(row.machine) else { continue };
                                    let mut on = row.ticked;
                                    let text = format!("{}  ·  {}", m.name, m.post_name());
                                    let r = ui.add_enabled(row.ready.is_ok(), egui::Checkbox::new(&mut on, text));
                                    if r.changed() {
                                        flip = Some((i, on));
                                    }
                                    ui.horizontal(|ui| {
                                        ui.add_space(24.0);
                                        match &row.ready {
                                            Ok(()) => ui.label(RichText::new(row.dir.display().to_string()).monospace().size(11.5).color(th().text_dim)),
                                            Err(why) => ui.add(egui::Label::new(RichText::new(format!("Unavailable · {why}")).size(12.5).color(th().warn_fg)).wrap()),
                                        };
                                    });
                                }
                            });
                        }
                    });
                    crate::ui_parts::fade_if_more(ui, &review);
                    // F46: the nest goes with the programs, unless unticked.
                    if let Some(s) = &send {
                        let mut on = s.on;
                        let text = design::heading(ui, format!("Also send the nest to {}", s.name), 13.0);
                        // ui-check sheets-machining export_and_send_is_one_step_and_waits_for_every_material
                        if ui.add_enabled(!s.waits, egui::Checkbox::new(&mut on, text)).changed() {
                            send_flip = Some(on);
                        }
                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            ui.add(egui::Label::new(design::secondary(&s.line)).truncate()).on_hover_text(&s.line);
                        });
                    }
                    let sends = send.as_ref().is_some_and(|s| s.on);
                    design::actions(ui, |ui| {
                        if problems.is_empty() {
                            let label = if sends {
                                if !ticked.is_empty() {
                                    format!("Export for {} machines and send", ticked.len() + 1)
                                } else if old > 0 {
                                    "Replace, export and send".into()
                                } else {
                                    "Export and send".into()
                                }
                            } else if !ticked.is_empty() {
                                format!("Export for {} machines", ticked.len() + 1)
                            } else if old > 0 {
                                "Replace and export".into()
                            } else if self.post.bystar.is_some() || programs == 0 {
                                "Export CNC".into()
                            } else {
                                format!("Export {}", design::count(programs, "program"))
                            };
                            close |= design::named_primary(ui, "Export programs", &label, true).clicked() && self.export_from_review(&problems, &checks, &ticked, sends);
                        } else {
                            let first = problems.first().map_or(0, |s| s.0);
                            if design::named_primary(ui, "Show sheet", &format!("Show sheet {}", first + 1), true).on_hover_text("Go to the sheet. The parts in the way are drawn in red.").clicked() {
                                self.screen = Screen::Nesting;
                                self.select_sheet(first);
                                close = true;
                            }
                            close |= design::danger(ui, "Export anyway").clicked() && self.export_from_review(&problems, &checks, &ticked, false);
                        }
                        // EXP3: the machine's own programs folder, when it has one.
                        let own = self.cfg.machines.get(self.cfg.active_machine).is_some_and(|m| !m.programs_dir.trim().is_empty());
                        if ui.button("Change folder…").on_hover_text(if own { "Settings → Machines: this machine's programs folder" } else { "Settings → Folders" }).clicked() {
                            if own {
                                self.open_settings_at(settings_ui::Section::Machines, "Programs folder");
                            } else {
                                self.open_settings_at(settings_ui::Section::Folders, "Export folder");
                            }
                            close = true;
                        }
                        close |= ui.button("Cancel").clicked();
                    });
                }
                Pending::TechPartEdit { idx, draft } => {
                    let (name, items) = self.parts.get(idx).map_or((String::new(), 0), |q| (q.name.clone(), q.tech.map_or(0, |t| t.items())));
                    design::message(ui, Tone::Warning, &format!("“{name}” has {}. Changing the shape or size removes its lead-ins, micro-joints and cut quality.", design::count(items, "technology item")));
                    design::inset(ui, "", |ui| {
                        ui.checkbox(&mut self.tech_all_box, "Use this answer for the rest of this session");
                        ui.label(design::secondary("You can reset this choice in Settings."));
                    });
                    design::actions(ui, |ui| {
                        if design::primary(ui, "Edit a copy", true).on_hover_text("Keep this part and its technology. Make a copy with the change.").clicked() {
                            if self.tech_all_box {
                                self.tech_answer_all = Some(TechChoice::EditCopy);
                            }
                            self.apply_tech_choice(idx, draft.clone(), TechChoice::EditCopy);
                            close = true;
                        }
                        if design::danger(ui, "Edit this part (remove technology)").clicked() {
                            if self.tech_all_box {
                                self.tech_answer_all = Some(TechChoice::EditPart);
                            }
                            self.apply_tech_choice(idx, draft.clone(), TechChoice::EditPart);
                            close = true;
                        }
                        close |= ui.button("Cancel").clicked();
                    });
                }
                Pending::NestedSpecChange { new_spec } => {
                    let before = self.mat_thk(self.spec.material, self.spec.thickness);
                    let after = self.mat_thk(new_spec.material, new_spec.thickness);
                    design::message(ui, Tone::Warning, &format!("Changing from {before} to {after} affects {}.", design::count(self.result.sheets.len(), "nested sheet")));
                    if design::choice(ui, "Keep nested sheets", "Keep the current layouts and mark them as modified.", Tone::Info).clicked() {
                        self.apply_spec_change(new_spec.clone(), false);
                        close = true;
                    }
                    if design::choice(ui, "Remove nestings", "Take the parts off the sheets and free the sheets for nesting again.", Tone::Danger).clicked() {
                        self.apply_spec_change(new_spec.clone(), true);
                        close = true;
                    }
                    design::actions(ui, |ui| { close |= ui.button("Cancel").clicked(); });
                }
                Pending::JobFileChanged { .. } => {}
            }
        });
        if close {
            self.pending = None;
            self.tech_all_box = false;
        } else if rebuild {
            // The machine picked, its technology in use, before the review is built again.
            self.apply_settings(false);
            self.export_checked();
        } else if let (Some(on), Some(Pending::ExportReview { send: Some(s), .. })) = (send_flip, self.pending.as_mut()) {
            s.on = on;
        } else if let (Some((i, on)), Some(Pending::ExportReview { also, .. })) = (flip, self.pending.as_mut()) {
            if let Some(r) = also.get_mut(i) {
                r.ticked = on && r.ready.is_ok();
            }
            // EXP4: two machines can't write into one folder: ticking one
            // unticks another that shares it.
            if let Some(dir) = also.get(i).filter(|r| r.ticked).map(|r| r.dir.clone()) {
                for (j, r) in also.iter_mut().enumerate() {
                    if j != i && engine::overflow::same_folder(&r.dir, &dir) {
                        r.ticked = false;
                    }
                }
            }
            self.review_earlier();
        }
    }

    /// Furthest X and Y any part reaches on a sheet.
    pub fn sheet_extent(&self, i: usize) -> (f64, f64) {
        self.result.sheets.get(i).map_or((0.0, 0.0), |s| {
            (s.iter().map(|p| p.x + p.w).fold(0.0, f64::max), s.iter().map(|p| p.y + p.h).fold(0.0, f64::max))
        })
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            repeats: self.lib_read.repeats.clone(),
            library_parts: self.lib_read.parts.clone(),
            parts: self.parts.clone(),
            selected_product: self.sel_part,
            spec: self.spec.clone(),
            result: self.result.clone(),
            cur_sheet: self.cur_sheet,
            stale: self.stale,
            zoned: self.zoned,
            cut_lines: self.cut_lines.clone(),
            manual_cuts: self.manual_cuts.clone(),
            tube_parts: self.tube_parts().to_vec(),
            bar_plan: self.jobs.get(self.cur_job).and_then(|j| j.bar_plan.clone()),
        }
    }

    /// Remember the current state so the next change can be undone.
    pub fn checkpoint(&mut self) {
        // Any other change ends a copy carried on the pointer (QR4); a
        // pattern goes along with the sheet as the change leaves it (HM21).
        if !self.pattern_on() {
            self.carry = None;
        }
        let s = self.snapshot();
        self.push_undo(s);
    }

    fn push_undo(&mut self, s: Snapshot) {
        self.undo.push(s);
        if self.undo.len() > 60 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn push_undo_coalesced(&mut self, before: Snapshot, now: f64) {
        if now - self.last_edit > 1.0 {
            self.push_undo(before);
        }
        self.last_edit = now;
    }

    fn restore(&mut self, s: Snapshot) {
        let mut result = s.result;
        // Remnants stored since are not rolled back: follow the stock (RN6).
        if result.formats.iter().any(|f| !f.made.is_empty()) {
            if let Ok(stock) = crate::stock::Stock::load(&self.library_dir()) {
                engine::stockflow::follow_stock(&stock, &mut result.formats);
            }
        }
        let rows_changed = self.parts.len() != s.parts.len();
        self.lib_read.repeats = s.repeats;
        // PL5: restore the revision only for a returning design. A part
        // that stayed in the job may have been saved since the checkpoint.
        if rows_changed && (!self.lib_read.parts.is_empty() || !s.library_parts.is_empty()) {
            let present: std::collections::HashSet<_> = self.parts.iter().map(|p| &p.name).collect();
            self.lib_read.parts = s.parts.iter().filter_map(|p| {
                let reads = if present.contains(&p.name) { &self.lib_read.parts } else { &s.library_parts };
                reads.get(&p.name).map(|&r| (p.name.clone(), r))
            }).collect();
        }
        self.parts = s.parts;
        self.spec = s.spec;
        self.result = result;
        self.cur_sheet = s.cur_sheet;
        self.stale = s.stale;
        self.zoned = s.zoned;
        if self.cut_lines != s.cut_lines || self.manual_cuts != s.manual_cuts {
            self.mark_cam_changed();
        }
        self.cut_lines = s.cut_lines;
        self.manual_cuts = s.manual_cuts;
        if let Some(j) = self.jobs.get_mut(self.cur_job) {
            j.tube_parts = s.tube_parts;
            j.bar_plan = s.bar_plan;
        }
        self.reset_bars();
        self.drop_sheet_picks();
        // A part on the pointer may be one the restored job doesn't have.
        self.ghost = None;
        if rows_changed && self.screen == Screen::Part {
            let idx = s.selected_product.or(self.sel_part).map(|i| i.min(self.parts.len().saturating_sub(1)));
            self.follow_product(idx);
        } else if self.sel_part.is_some_and(|i| i >= self.parts.len()) {
            self.sel_part = None;
        }
        // Rows picked in the Product List may be other products now (PL2).
        self.prod_picks = Default::default();
        // A Break elements tool's clicks and marks were on the drawing
        // before; they go, but Cut several keeps its base while it is still
        // on a line (BE1).
        let base = self.dv.modify_picks.first().copied().filter(|_| self.dv.modify == Some(crate::drawing::Modify::CutSeveral));
        self.dv.forget_modify_clicks();
        self.refresh();
        if let (Some(b), Some(i)) = (base, self.shown_part()) {
            if crate::engine::breakelems::element_at(&self.parts[i], b, 1e-6, &[]).is_some() {
                self.dv.modify_picks.push(b);
            }
        }
        self.dv.modify_base_kept = !self.dv.modify_picks.is_empty();
    }

    /// With a Break elements tool in hand, its note says the drawing was
    /// put back (or forward), in place of what the last click did.
    fn modify_note_after(&mut self, what: &str) {
        if self.dv.modify.is_some() {
            self.dv.modify_note = Some(crate::drawing::ModifyNote { text: what.into(), ok: true, spot: None });
        }
    }

    /// Close the question waiting for an answer: it was asked about the job
    /// as it was (a part number, the sheet settings, the review's checks).
    pub fn drop_question(&mut self) {
        self.pending = None;
        self.tech_all_box = false;
    }

    pub fn undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            self.drop_question();
            let cur = self.snapshot();
            self.redo.push(cur);
            self.restore(s);
            self.result_card = None;
            self.status = "Undone.".into();
            self.modify_note_after("Undone: the drawing is back as it was. Ctrl+Y puts the change back.");
        }
    }

    pub fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.drop_question();
            let cur = self.snapshot();
            self.undo.push(cur);
            self.restore(s);
            self.result_card = None;
            self.status = "Redone.".into();
            self.modify_note_after("Redone.");
        }
    }

    /// Slide every part on the current sheet left, then down, as far as it
    /// goes without touching another part — leaving one large remnant.
    pub fn compact(&mut self) {
        let ci = self.cur_sheet;
        if ci >= self.result.sheets.len() {
            return;
        }
        if self.result.format(ci, &self.spec).outline.is_some() {
            self.status = engine::COMPACT_REMNANT.into();
            return;
        }
        self.checkpoint();
        let before = self.sheet_usage(ci).2;
        // Follow the real contours, not the boxes (see MECHANICS.md "True-shape").
        let cs = self.sheet_spec(ci);
        nest::compact_contours(&self.parts, &mut self.result.sheets[ci], &cs);
        self.refresh();
        let after = self.sheet_usage(ci).2;
        let u = self.unit();
        self.status = format!("Compacted — remnant now starts at X {} ({} gained).", u.len(after, 0), u.len((before - after).max(0.0), 0));
    }

    /// Place a copy of the selected parts in the first free spot (left first),
    /// keeping their layout; it uses pieces still to place first (HM10).
    pub fn duplicate_selected(&mut self) {
        let sel = self.selection();
        let ci = self.cur_sheet;
        if sel.is_empty() || ci >= self.result.sheets.len() {
            return;
        }
        let f = self.result.format(ci, &self.spec);
        match engine::arrange::copy_spot(&self.result.sheets[ci], &sel, &self.spec, &f) {
            Some(d) => {
                self.checkpoint();
                let n = self.result.sheets[ci].len();
                let copies = engine::arrange::copies(&self.result.sheets[ci], &sel, d);
                let extras = engine::pattern::put(&mut self.parts, &mut self.result.sheets, &self.result.formats, ci, &copies);
                self.set_selection((n..self.result.sheets[ci].len()).collect());
                self.refresh();
                self.status = self.copied_status(n, extras);
            }
            None => self.status = "No free spot on this sheet for a copy.".into(),
        }
    }

    /// Write every sheet's machine program plus a CSV parts report.
    /// BLM settings with this job's name, material and thickness filled in.
    pub fn blm_now(&self) -> blm::BlmSettings {
        engine::blm_for(&self.spec, &self.blm, &self.job_name)
    }

    /// The program file name shown and written for a sheet.
    pub fn cnc_name(&self, sheet: usize) -> String {
        if self.blm.on {
            format!("{}.zip", blm::nest_name(&self.job_name, sheet))
        } else if self.post.bystar.is_some() {
            // BV21: a ByStar Fiber laser's nest, in its .bvc.
            format!("{}.bvc", bystar::program_name(&self.job_name, sheet))
        } else {
            self.post.file_name(&self.job_name, sheet)
        }
    }

    /// SR21: when the same program runs more than once, include the cycles.
    fn sheets_summary(&self) -> String {
        let n = self.result.sheets.len();
        if self.sheets_cut() == n { design::count(n, "sheet") } else { engine::sheets_text(&self.result.formats, n) }
    }

    /// JS9, BV22, BV59: list only occupied sheets and keep their original
    /// numbers. A combined or repeated nest can share one output file.
    fn review_programs(&self) -> (usize, String) {
        let mut work = (0..self.result.sheets.len()).filter(|&k| engine::has_work(&self.result.sheets, &self.cut_lines, k));
        let Some(first) = work.next() else { return (0, "No sheet has anything to cut.".into()) };
        let mut files = self.cnc_name(first + 1);
        let n = 1 + work.clone().count();
        if let Some(bp) = self.post.bystar.as_deref() {
            files = if bp.on("B017") {
                format!("One .bvc with every nest ({files})")
            } else {
                format!("A .bvc per nest, named after its first sheet (first file · {files})")
            };
        } else {
            for k in work.take(2) {
                files.push_str(&format!(", {}", self.cnc_name(k + 1)));
            }
            if n > 3 {
                files.push_str(&format!(" and {} more", n - 3));
            }
        }
        if self.blm.on { files.push_str("  ·  XML job sheets"); }
        (n, format!("{files}  ·  parts.csv"))
    }

    /// NP4: the open job's nest report, to a PDF the person picks.
    pub(crate) fn save_nest_report(&mut self) {
        let name = format!("{}.pdf", engine::safe_name(&self.job_name));
        #[cfg(not(test))]
        let picked = rfd::FileDialog::new().set_file_name(name).add_filter("Nest report", &["pdf"]).save_file();
        // Tests answer the system's file window: the folder they name.
        #[cfg(test)]
        let picked = NEST_REPORT_DIR.with(|d| d.borrow().as_ref().map(|d| d.join(name)));
        let Some(out) = picked else { return };
        let out = if out.extension().is_none() { out.with_extension("pdf") } else { out };
        let job = self.current_jobfile();
        self.status = match shared::may_write_in(&out, &self.versions(), "Nest report").and_then(|()| engine::nestreport::save(&out, &job, self.cfg.nesting.units, None)) {
            Ok(r) => format!("{} Saved to {}.{}", r.summary(), out.display(), engine::ready::report_caution(&job)),
            Err(e) => e,
        };
    }

    /// Where Export CNC writes, for its tooltip: all sheets, the folder, the format.
    pub fn export_dir(&self) -> PathBuf {
        // EXP3: the machine's own programs folder, else Settings → Folders.
        engine::overflow::programs_base(&self.cfg, self.cfg.active_machine)
    }

    /// The open job as an export writes it (EXP4).
    pub fn job_ref(&self) -> engine::overflow::JobRef<'_> {
        engine::overflow::JobRef { name: &self.job_name, parts: &self.parts, sheets: &self.result.sheets, formats: &self.result.formats, spec: &self.spec, manual: &self.manual_cuts, cuts: &self.cut_lines }
    }

    /// EXP4: the Export review's other machines: each checked with its own
    /// technology (read now, once per review; the machine in use is back
    /// after), ticked again when it was and still can take the nest.
    fn also_rows(&self, ticked: &[usize]) -> Vec<AlsoRow> {
        let here = self.export_dir().join(engine::safe_name(&self.job_name));
        let active = self.cfg.active_machine;
        (0..self.cfg.machines.len())
            .filter(|&k| k != active)
            .map(|k| {
                let dir = engine::overflow::job_dir(&self.cfg, k, &self.job_name);
                let ready = if engine::overflow::same_folder(&dir, &here) {
                    Err(format!("it writes into the same folder as {} ({}), where each export removes the other's programs. Give it its own programs folder in Settings → Machines", engine::overflow::machine_name(&self.cfg, active), here.display()))
                } else {
                    engine::overflow::check(&self.cfg, k, self.job_ref(), &|| (0..self.result.sheets.len()).map(|i| self.remnant_marks(i)).collect())
                };
                AlsoRow { machine: k, dir, ticked: ticked.contains(&k) && ready.is_ok(), ready }
            })
            .collect()
    }

    /// EXP6: the review's list of this job's programs in other machines'
    /// folders that the export, as ticked now, would remove.
    fn review_earlier(&mut self) {
        let Some(Pending::ExportReview { also, .. }) = self.pending.as_ref() else { return };
        let mut written = vec![self.export_dir().join(engine::safe_name(&self.job_name))];
        written.extend(also.iter().filter(|r| r.ticked).map(|r| r.dir.clone()));
        let list = engine::overflow::earlier_elsewhere(&self.cfg, &self.job_name, &self.spec, &written);
        if let Some(Pending::ExportReview { earlier, .. }) = self.pending.as_mut() {
            *earlier = list;
        }
    }

    /// Export CNC from the ribbon: a review first — the sheets, the machine and
    /// output, the folder and file names — and every sheet checked, so a
    /// program that cuts parts into each other is never written unnoticed.
    pub fn export_checked(&mut self) {
        if self.result.sheets.is_empty() {
            self.status = "Nothing to export — nest first.".into();
            return;
        }
        let (bad, checks) = self.export_findings();
        // EXP4: machines ticked before (a machine picked in the review) stay ticked.
        // A machine whose folder still holds this job's programs starts ticked,
        // so exporting again doesn't take them away unasked (EXP6).
        let ticked: Vec<usize> = match &self.pending {
            Some(Pending::ExportReview { also, .. }) => also.iter().filter(|r| r.ticked).map(|r| r.machine).collect(),
            _ => {
                let here = self.export_dir().join(engine::safe_name(&self.job_name));
                engine::overflow::earlier_elsewhere(&self.cfg, &self.job_name, &self.spec, &[here]).into_iter().filter(|e| !e.files.is_empty()).flat_map(|e| e.machines).collect()
            }
        };
        let mut also = self.also_rows(&ticked);
        // Never two ticked on one folder.
        for i in 0..also.len() {
            if also[i].ticked && also[..i].iter().any(|r| r.ticked && engine::overflow::same_folder(&r.dir, &also[i].dir)) {
                also[i].ticked = false;
            }
        }
        // F46: unticked, it stays so while the review is open.
        let was = match &self.pending {
            Some(Pending::ExportReview { send: Some(s), .. }) if !s.waits => Some(s.on),
            _ => None,
        };
        let send = self.erp_export_offer(!bad.is_empty(), was);
        self.pending = Some(Pending::ExportReview { problems: bad, checks, also, earlier: vec![], send });
        self.review_earlier();
    }

    /// What the Export review shows about the sheets as they are now: those
    /// with overlapping parts or parts off the sheet (sheet, pairs, off), and
    /// Verify machining's problems per sheet (sheet, problems).
    fn export_findings(&mut self) -> (Vec<(usize, usize, usize)>, Vec<(usize, usize)>) {
        let mut bad = vec![];
        for (k, sheet) in self.result.sheets.iter().enumerate() {
            let spec = self.sheet_spec(k);
            let pairs = engine::overlapping(&self.parts, sheet, &spec).len();
            let off = sheet.iter().filter(|p| !spec.fits(p)).count();
            if pairs > 0 || off > 0 {
                bad.push((k, pairs, off));
            }
        }
        // Verify machining on every sheet, so the review can say it passed.
        self.refresh();
        let need = self.safe_need();
        let ks: Vec<usize> = (0..self.result.sheets.len().min(self.plans.len())).collect();
        let found = self.sheet_issues(&ks, self.nverify.check_safe.then_some(need));
        let checks = ks.iter().zip(found).filter_map(|(&k, issues)| (!issues.is_empty()).then_some((k, issues.len()))).collect();
        (bad, checks)
    }

    /// Export pressed in the review: the sheets are checked again now (a part
    /// may have been moved since it opened). When they no longer match what
    /// the review shows (`problems`, `checks`), the review is shown again
    /// instead of exporting. `send`: the nest goes to the order system once
    /// the programs are written (F46). True when it exported.
    pub fn export_from_review(&mut self, problems: &[(usize, usize, usize)], checks: &[(usize, usize)], also: &[usize], send: bool) -> bool {
        let (bad, now) = self.export_findings();
        if bad != problems || now != checks {
            self.export_checked();
            self.status = "The sheets changed since the Export review opened: it shows them as they are now. Check it, then export.".into();
            return false;
        }
        let wrote = self.export_with(also);
        if send && wrote {
            self.erp_send();
        } else if send {
            self.status.push_str(&format!(" The nest wasn't sent to {} either.", self.erp_provider().name()));
        }
        true
    }

    pub fn export(&mut self) {
        self.export_with(&[]);
    }

    /// Export CNC for the machine in use and, EXP4, the same sheets for the
    /// other machines `also` (each into its own programs folder, checked with
    /// its own technology first); then, EXP6, this job's programs left in
    /// any other machine's folder go. True when the machine in use's programs
    /// were written.
    pub fn export_with(&mut self, also: &[usize]) -> bool {
        // Nothing nested: engine::export says so (and removes the job's old programs).
        // EXP3: the machine's programs folder, else Settings → Folders, or
        // Documents\Sheet Nesting.
        let base = self.export_dir();
        // UP16: in a trial nothing reaches the shop folder, programs neither.
        let refused = self.versions().trial_of.and_then(|shop| shared::trial_may_write(&base, &shop, "The programs").err());
        let res = match refused {
            Some(e) => Err(e),
            None => {
                // EXP2: post files that couldn't be read are read again first, so a
                // shop folder that is back is picked up; still missing, export refuses.
                if !self.post.missing.is_empty() {
                    self.apply_settings(true);
                }
                // Every sheet's program (or BLM LC5 set) and the CSV parts report.
                let blm = self.blm_now();
                let marks: Vec<Vec<Vec<nest::P>>> = (0..self.result.sheets.len()).map(|k| self.remnant_marks(k)).collect();
                engine::export(&base, &self.job_name, &self.parts, &self.result.sheets, &self.result.formats, &self.plans, &self.spec, &self.cut_lines, &marks, &self.post, Some(&blm), self.cfg.stock.line.edge_offset, &self.cfg.stock)
            }
        };
        let n = self.result.sheets.len();
        let mut wrote = false;
        let status = match res {
            Ok(ex) => {
                // GS16: the message names the material, thickness and gas.
                let names = ex.files.iter().filter_map(|f| f.file_name().map(|n| n.to_string_lossy().to_string())).collect();
                let what = engine::programs_written(&self.result.sheets, &self.cut_lines, &self.result.formats, &self.spec, &self.blm, self.unit());
                self.last_export = Some((ex.dir.clone(), names, ex.warning.clone(), what));
                wrote = true;
                engine::export_note(&ex, &self.result.sheets, &self.cut_lines, &self.result.formats, &self.spec, &self.blm, self.unit())
            }
            Err(e) => {
                // A refused export takes the job's programs with it (BL39).
                self.last_export = None;
                e
            }
        };
        // EXP4: the machines ticked are tried even when this one failed.
        let (mut lines, first) = if n > 0 { self.export_also(base.join(engine::safe_name(&self.job_name)), wrote, also) } else { (vec![], None) };
        self.status = lines.iter().fold(status.clone(), |s, l| format!("{s} {}", l.0));
        self.on_card = (wrote && lines.iter().all(|l| l.1)).then(|| self.status.clone());
        // A machine written while this one's export stopped still gets the
        // card, with this one's reason first.
        if let (false, Some((dir, files, warning))) = (wrote, first) {
            let what = engine::programs_written(&self.result.sheets, &self.cut_lines, &self.result.formats, &self.spec, &self.blm, self.unit());
            self.last_export = Some((dir, files, warning, what));
            lines.insert(0, (format!("Not written for {}: {status}", engine::overflow::machine_name(&self.cfg, self.cfg.active_machine)), false));
        }
        self.export_also_lines = lines;
        wrote
    }

    /// EXP4, EXP6: after the machine in use's export into `here` (`wrote`:
    /// it went), the same sheets for each of `also`, then, when any machine
    /// was written, this job's programs left in the other machines' folders
    /// removed. What happened, a line each (true = as asked).
    /// With the first other machine written: its folder, file names and warning.
    #[allow(clippy::type_complexity)]
    fn export_also(&self, here: PathBuf, wrote: bool, also: &[usize]) -> (Vec<(String, bool)>, Option<(PathBuf, Vec<String>, Option<String>)>) {
        use engine::overflow;
        let mut said: Vec<(String, bool)> = vec![];
        let mut first = None;
        // The machine in use's folder is cleaned here only when its export
        // stopped (a post file it can't read is said, EXP2): export did the rest.
        let mut written = if wrote { vec![here] } else { vec![] };
        let mut names = if wrote { vec![overflow::machine_name(&self.cfg, self.cfg.active_machine)] } else { vec![] };
        let trial = self.versions().trial_of;
        let n = self.result.sheets.len();
        for &k in also {
            let name = overflow::machine_name(&self.cfg, k);
            let base = overflow::programs_base(&self.cfg, k);
            let dir = base.join(engine::safe_name(&self.job_name));
            if written.iter().any(|w| overflow::same_folder(w, &dir)) {
                said.push((format!("Not written for {name}: it writes into the same folder as another machine here ({}).", dir.display()), false));
                continue;
            }
            // UP16: in a trial nothing reaches the shop folder (its folder and its job folder judged).
            if let Some(e) = trial.as_ref().and_then(|shop| shared::trial_may_write(&base, shop, "The programs").and_then(|_| shared::trial_may_write(&dir, shop, "The programs")).err()) {
                said.push((format!("Not written for {name}: {e}"), false));
                continue;
            }
            let marks = || (0..n).map(|i| self.remnant_marks(i)).collect();
            match overflow::write(&self.cfg, k, self.job_ref(), &base, &marks, self.cfg.stock.line.edge_offset) {
                Ok((ex, blm)) => {
                    said.push((format!("{name}: {}", engine::export_note(&ex, &self.result.sheets, &self.cut_lines, &self.result.formats, &self.spec, &blm, self.unit())), true));
                    if first.is_none() {
                        let files = ex.files.iter().filter_map(|f| f.file_name().map(|n| n.to_string_lossy().to_string())).collect();
                        first = Some((ex.dir.clone(), files, ex.warning.clone()));
                    }
                    written.push(ex.dir);
                    names.push(name);
                }
                Err(e) => said.push((format!("Not written for {name}: {e}."), false)),
            }
        }
        let once = overflow::cut_once_note(&names);
        if !once.is_empty() {
            said.push((once.trim().to_string(), false));
        }
        if names.is_empty() {
            return (said, first);
        }
        let earlier: Vec<_> = overflow::earlier_elsewhere(&self.cfg, &self.job_name, &self.spec, &written)
            .into_iter()
            .filter(|e| trial.as_ref().is_none_or(|shop| shared::trial_may_write(&e.dir, shop, "The programs").is_ok()))
            .collect();
        let gone = overflow::remove_earlier(&self.cfg, &earlier);
        if !gone.is_empty() {
            let ok = earlier.iter().all(|e| e.unread.is_none()) && !gone.contains("couldn't");
            said.push((gone.trim().to_string(), ok));
        }
        (said, first)
    }

    pub fn run_nesting(&mut self) {
        if let Some(why) = engine::repeats::pending(&self.parts,&self.lib_read.repeats) {
            self.status = why;
            self.open_repeat_library(true);
            return;
        }
        self.checkpoint();
        self.anim_pending = true;
        // Groups in their own zones; else from the sheet stock when it has
        // sheets for this job, else the job's sheet size; then contour
        // compaction on rectangular sheets.
        // Hand work that a new nesting replaces: said in the status line, so
        // nobody loses it without knowing (Ctrl+Z brings it back).
        // JS4: the job's sheet list as this nesting reads it (its own
        // remnants are those of the nesting it replaces).
        let list_notes = engine::stockflow::list_slots(&self.spec, Some(&self.stock_use())).1;
        // JS8: the sheets added by hand stay (with parts as they are, empty
        // ones filled first); every other sheet is nested again.
        let st = &self.cfg.stock;
        let (r, mut kept) = engine::nest_keeping(&self.parts, &self.spec, self.group_nest, Some(&self.stock_use()), st.equal_sheets, st.best_list_order, &self.result.sheets, &self.result.formats);
        let lost_order = (0..self.result.sheets.len()).filter(|&k| self.manual_cuts.get(k).is_some_and(|m| !m.is_empty()) && !kept.kept.iter().any(|&i| kept.from[i] == Some(k))).count();
        let lost_lines: usize = (0..self.result.sheets.len()).filter(|&k| !kept.kept.iter().any(|&i| kept.from[i] == Some(k))).map(|k| self.cut_lines.get(k).map_or(0, |c| c.len())).sum();
        self.manual_cuts = kept.carry(&self.manual_cuts);
        self.cut_lines = kept.carry(&self.cut_lines);
        self.result = r;
        self.ssim = None;
        if self.cfg.stock.lines_after_nesting {
            for i in (0..self.result.sheets.len()).filter(|i| !kept.kept.contains(i)) {
                self.auto_lines_sheet(i);
            }
        }
        // SR23: identical sheets are cut as the cycles of one (not with part
        // groups in their own zones), their cut lines compared as they are now.
        let grouped = self.group_nest && nest::part_groups(&self.parts).len() > 1;
        self.zoned = Some(grouped);
        if self.cfg.stock.equal_sheets && !grouped {
            kept.fold_sheets(&mut self.result.sheets, &mut self.result.formats, &mut self.cut_lines, &mut self.manual_cuts);
        }
        self.mark_cam_changed();
        self.drop_sheet_picks();
        self.cur_sheet = 0;
        self.stale = false;
        self.refresh();
        self.fit_sheet_view_if_off();
        let need = crate::engine::ordered_pieces(&self.parts);
        let placed = self.total_placed();
        self.status = if placed as u64 == need {
            // JS13: where the sheets came from, each as often as it is cut
            // (groups in zones don't use the list: not said).
            let from = if grouped { String::new() } else { engine::sheetlist::from_text(&engine::sheetlist::usage(&self.spec, &self.result.formats, &self.result.sheets)) };
            format!("Nested {} on {}{from}  ·  {}  ·  Best of {}.", design::count(placed, "part"), self.sheets_summary(), self.spec.nest_level().name, design::count(self.result.tried, "method"))
        } else {
            format!("{} of {} parts nested — some are larger than the sheet.", placed, need)
        };
        self.status += &kept.note();
        // BEV11: the parts are further apart than the job's part gap.
        if let Some(n) = engine::bevel::nest_note(&self.parts, &self.spec) {
            self.status += &format!(" {n}");
        }
        // From the stock, but the Library can't be reached: said so (LB11).
        if !(self.group_nest && nest::part_groups(&self.parts).len() > 1) {
            if let Some(n) = engine::stockflow::stock_unreachable_note(&self.stock_use()) {
                self.status += &n;
            }
            // JS4: a line of the job's sheet list that couldn't be used.
            for n in list_notes {
                self.status += &format!(" {n}");
            }
        } else if !self.spec.sheet_list.is_empty() {
            self.status += " The job's sheet list wasn't used: groups nest in their own zones on the job's sheet size.";
        }
        let mut lost = vec![];
        if lost_order > 0 {
            lost.push(format!("the hand-picked cut order on {}", design::count(lost_order, "sheet")));
        }
        if lost_lines > 0 {
            lost.push(design::count(lost_lines, "cut / remnant line"));
        }
        if !lost.is_empty() {
            self.status += &format!(" Removed {} — Ctrl+Z brings them back.", lost.join(" and "));
        }
    }

    /// Nest only the sheet on screen again (RN1): the parts already on it, on
    /// the same sheet; the other sheets keep their layout. Refused, sheet
    /// unchanged, when they don't all fit back (RN2).
    pub fn renest_sheet(&mut self) {
        let ci = self.cur_sheet;
        if ci >= self.result.sheets.len() {
            return;
        }
        let f = self.result.format(ci, &self.spec);
        match engine::renest_sheet(&self.parts, &self.spec, &self.result.sheets[ci], &f, self.group_nest) {
            Ok(placed) => {
                self.checkpoint();
                self.anim_pending = true;
                let before = self.sheet_usage(ci).2;
                self.result.sheets[ci] = placed;
                self.result.normalise(&self.spec);
                engine::stockflow::remnants_outdated(&mut self.result.formats[ci]);
                if let Some(l) = self.cut_lines.get_mut(ci) {
                    l.clear();
                }
                if let Some(m) = self.manual_cuts.get_mut(ci) {
                    m.clear();
                }
                self.ssim = None;
                self.drop_sheet_picks();
                if self.cfg.stock.lines_after_nesting {
                    self.auto_lines_sheet(ci);
                }
                self.mark_cam_changed();
                self.refresh();
                let (usage, _, after) = self.sheet_usage(ci);
                let u = self.unit();
                self.status = format!(
                    "Sheet {} nested again: its {} parts, usage {:.1} %, remnant from X {} (was {}). Other sheets unchanged.",
                    ci + 1,
                    self.result.sheets[ci].len(),
                    usage,
                    u.len(after, 0),
                    u.num_dp(before, 0)
                );
            }
            Err(e) => self.status = e,
        }
    }

    /// Every piece nested, each sheet as often as it is cut (SR1).
    pub fn total_placed(&self) -> usize {
        nest::pieces_on(&self.result.sheets, &self.result.formats)
    }

    /// How many of a part are nested, each sheet as often as it is cut (SR1).
    pub fn placed_of(&self, part: usize) -> usize {
        nest::placed_on(&self.result.sheets, &self.result.formats, part)
    }

    pub fn refresh(&mut self) {
        self.prune_sheets();
        self.plan_sheets();
        self.show_sheet();
    }

    /// The first step of `refresh`: empty sheets go, except one just added
    /// with Add nesting while it is shown; the shown sheet stays in range.
    fn prune_sheets(&mut self) {
        let keep = self.empty_sheet_kept.filter(|&k| k == self.cur_sheet);
        // Per-sheet cut lines and hand cuts go with their sheet, so later
        // sheets don't pick up their neighbour's lines.
        if engine::drop_empty_sheets(&mut self.result.sheets, &mut self.result.formats, &self.spec, &mut self.cut_lines, &mut self.manual_cuts, keep) {
            self.mark_cam_changed();
        }
        if keep.is_none() {
            self.empty_sheet_kept = None;
        }
        if self.cur_sheet >= self.result.sheets.len() {
            self.cur_sheet = self.result.sheets.len().saturating_sub(1);
        }
    }

    /// Every sheet's cutting plan. A sheet whose parts, size, settings, hand
    /// cuts, parts list, machine technology and material list are all as
    /// they were keeps the plan it had (the same plan, made from the same
    /// things); the others are planned again.
    fn plan_sheets(&mut self) {
        self.plans_behind = false;
        // One store of plans per open job, so going back to a job finds its
        // plans; a store used for another job simply plans afresh.
        let n = self.jobs.len().max(self.cur_job + 1);
        self.plan_memos.truncate(n);
        while self.plan_memos.len() <= self.cur_job {
            self.plan_memos.push(Default::default());
        }
        self.plans = self.plan_memos[self.cur_job].plans_for(&self.parts, &self.result.sheets, &self.result.formats, &self.spec, &self.manual_cuts);
        #[cfg(test)]
        self.assert_plans_fresh();
    }

    /// The shown sheet's overlaps and program text.
    fn show_sheet(&mut self) {
        self.overlaps = self.result.sheets.get(self.cur_sheet).map_or(vec![], |s| engine::overlapping(&self.parts, s, &self.cur_spec()));
        self.program = match (self.result.sheets.get(self.cur_sheet), self.plans.get(self.cur_sheet)) {
            // EXP2: no program while a post file can't be read.
            (Some(_), Some(_)) if self.post.refusal().is_some() => ProgramText::said(format!("( NO PROGRAM: {} )", self.post.refusal().unwrap_or_default().replace(['(', ')'], ""))),
            (Some(s), Some(pl)) => ProgramText {
                from: Some(Box::new(ProgramFrom {
                    job: self.job_name.clone(),
                    sheet_no: self.cur_sheet + 1,
                    parts: self.parts.clone(),
                    placed: s.clone(),
                    spec: self.cur_spec(),
                    plan: pl.clone(),
                    cuts: self.cut_list().to_vec(),
                    marks: self.remnant_marks(self.cur_sheet),
                    post: self.post.clone(),
                    bridge: self.cfg.stock.line.edge_offset,
                    runs: crate::nest::runs_at(&self.result.formats, self.cur_sheet),
                    format: self.result.format(self.cur_sheet, &self.spec),
                    stock: self.cfg.stock.clone(),
                    list: engine::material::current(),
                    date: crate::omax::date_now(),
                })),
                ..ProgramText::default()
            },
            _ => ProgramText::said("( NO SHEET NESTED )".into()),
        };
    }

    /// `refresh` after a change made while dragging (a lead, a joint lead, a
    /// number in Part Properties). On the Part screen, which shows none of
    /// the sheets' plans, overlaps or program, those wait until the pointer
    /// is let go (`catch_up_plans`); elsewhere this is `refresh`.
    pub fn refresh_after_drag(&mut self) {
        if self.screen == Screen::Part {
            self.prune_sheets();
            self.plans_behind = true;
        } else {
            self.refresh();
        }
    }

    /// The `refresh` a drag on the Part screen left waiting, once the pointer
    /// is let go, a key is pressed or another screen is shown.
    fn catch_up_plans(&mut self, ctx: &egui::Context) {
        if !self.plans_behind {
            return;
        }
        let held = ctx.input(|i| i.pointer.any_down() && !i.events.iter().any(|e| matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Copy | egui::Event::Cut)));
        if !(held && self.screen == Screen::Part) {
            self.refresh();
        }
    }

    /// The shown sheet's machine program, as the program panel shows it.
    pub fn program_text(&self) -> &str {
        self.program.get()
    }

    /// Verify machining's findings on each of the sheets `ks` (with the
    /// safe distance `safe` checked, when given), right after a `refresh`
    /// (so the plans are the job's as it is). A sheet checked before
    /// on the same plan, size, settings and cut lines gives what it gave
    /// then; the others are checked now, several at once.
    fn sheet_issues(&mut self, ks: &[usize], safe: Option<f64>) -> Vec<Vec<v44::Issue>> {
        // Tests: called right after a refresh, so the plans are the job's now.
        #[cfg(test)]
        {
            let now = self.plan_memos[self.cur_job].plans_for(&self.parts, &self.result.sheets, &self.result.formats, &self.spec, &self.manual_cuts);
            assert!(now.len() == self.plans.len() && now.iter().zip(&self.plans).all(|(a, b)| std::sync::Arc::ptr_eq(a, b)), "sheet_issues is asked right after a refresh");
        }
        let key = |a: &App, k: usize| (format!("{:?}", a.sheet_spec(k)), format!("{:?}", a.cut_lines.get(k).map_or(&[][..], |v| v.as_slice())), safe.map(f64::to_bits));
        let mut found: Vec<Option<Vec<v44::Issue>>> = vec![];
        let mut todo = vec![];
        for &k in ks {
            let (spec, cuts, safe_bits) = key(self, k);
            let kept = self.sheet_checks.iter().find(|c| self.plans.get(k).is_some_and(|p| std::sync::Arc::ptr_eq(p, &c.plan)) && c.spec == spec && c.cuts == cuts && c.safe == safe_bits);
            if kept.is_none() {
                todo.push(k);
            }
            found.push(kept.map(|c| c.issues.clone()));
        }
        let specs: Vec<SheetSpec> = (0..self.result.sheets.len()).map(|k| self.sheet_spec(k)).collect();
        let (parts, sheets, plans, lines) = (&self.parts, &self.result.sheets, &self.plans, &self.cut_lines);
        let made = engine::per_sheet(&todo, |k| {
            let cuts = lines.get(k).map_or(&[][..], |v| v.as_slice());
            engine::verify_sheet(parts, &sheets[k], &specs[k], &plans[k], cuts, safe)
        });
        // Only the checks of the plans in use are kept.
        let plans = &self.plans;
        self.sheet_checks.retain(|c| plans.iter().any(|p| std::sync::Arc::ptr_eq(p, &c.plan)));
        for (&k, issues) in todo.iter().zip(&made) {
            let (spec, cuts, safe) = key(self, k);
            self.sheet_checks.push(SheetCheck { plan: self.plans[k].clone(), spec, cuts, safe, issues: issues.clone() });
        }
        let mut made = made.into_iter();
        found.into_iter().map(|f| f.unwrap_or_else(|| made.next().expect("a check per sheet checked"))).collect()
    }

    pub fn select_sheet(&mut self, i: usize) {
        if i < self.result.sheets.len() && i != self.cur_sheet {
            // A copy on the pointer belongs to the sheet it was made on; a
            // pattern goes along to the next (HM21).
            if !self.pattern_on() {
                self.carry = None;
            }
            // SM5: played in 3D, the next sheet is shown in 3D, at its start.
            let solid = self.ssim.take().filter(|_| self.sim3d.on);
            self.cur_sheet = i;
            self.sel_placed = None;
            self.refresh();
            self.fit_sheet_view_if_off();
            self.sim3d.fit |= solid.is_some();
            self.ssim = solid.map(|s| sheetsim::SheetSim { t: 0.0, running: false, ..s });
        }
    }

    /// A view zoomed in on a spot off the sheet now shown (another sheet,
    /// job or nesting) is fitted again.
    fn fit_sheet_view_if_off(&mut self) {
        if let view::ViewState::At(v) = self.sheet_view {
            let s = self.cur_spec();
            if !(0.0..=s.w).contains(&v.c[0]) || !(0.0..=s.h).contains(&v.c[1]) {
                self.sheet_view = view::ViewState::Fit;
            }
        }
    }

    /// The whole sheet in view, flat or in 3D.
    pub fn sheet_fit(&mut self) {
        if self.sim3d_shown() {
            self.sim3d.fit = true;
        } else {
            self.sheet_view = view::ViewState::Fit;
        }
    }

    /// Move the sheet view by `d` screen points.
    pub fn sheet_pan(&mut self, d: Vec2) {
        if self.sim3d_shown() {
            return self.sim3d_pan(d);
        }
        if let (Some(f), true) = (self.sheet_frame.as_mut(), d != Vec2::ZERO) {
            f.view.pan(d);
            self.sheet_view = view::ViewState::At(f.view);
        }
    }

    /// Zoom the sheet view by `f` about the screen point `at` (the view's
    /// middle when none), V1; V2 may refuse it.
    pub fn sheet_zoom(&mut self, at: Option<Pos2>, f: f64) {
        if self.sim3d_shown() {
            return self.sim3d_zoom(f);
        }
        if let Some(fr) = self.sheet_frame.as_mut() {
            if let Some(v) = fr.zoomed(at, f) {
                fr.view = v;
                self.sheet_view = view::ViewState::At(v);
            }
        }
    }

    pub fn clear(&mut self) {
        self.checkpoint();
        self.clear_sheets();
        self.status = "Sheets cleared.".into();
    }

    fn clear_sheets(&mut self) {
        self.result = NestResult::default();
        self.cut_lines.clear();
        self.drop_sheet_picks();
        self.refresh();
    }

    /// What was picked or held on the sheets goes: the cut line, the placed
    /// part, and a move or turn under way.
    fn drop_sheet_picks(&mut self) {
        self.sel_cut = None;
        self.sel_placed = None;
        self.drag = None;
        self.turn_drag = None;
    }

    pub fn new_job(&mut self) {
        self.workspace = Workspace::of(self.screen).unwrap_or(self.workspace);
        self.screen = Screen::Jobs;
        self.tab = Tab::Home;
        // A job is never emptied in place: it would keep the old job's file,
        // Library record, stock and work order, and Save would write the new
        // job over the old one. Read-only jobs too (UP9: Undo would bring the
        // newer version's job back as this one's to save). A new job of its
        // own starts instead, with its own undo.
        let week = self.jobs.get(self.cur_job).map_or_else(String::new, |j| j.week.clone());
        self.new_job_in_week(week);
    }

    pub fn add_part(&mut self, shape: Shape) {
        self.checkpoint();
        let part = engine::shape_part(shape, self.parts.len() + 1, self.color_seq);
        self.status = format!("Added “{}” · {}. Edit dimensions and quantity in Part Properties.", part.name, design::count(part.qty, "piece"));
        self.parts.push(part);
        self.color_seq += 1;
        self.follow_product(self.parts.len().checked_sub(1));
        self.stale = true;
    }

    pub fn remove_part(&mut self, idx: usize) {
        self.remove_parts(&[idx]);
    }

    /// Take products out of the job (PL3), each with its copies on the
    /// sheets, as one change that one Ctrl+Z puts back. The status line says
    /// what went, sheets left with no parts too.
    pub fn remove_parts(&mut self, idx: &[usize]) {
        let mut gone: Vec<usize> = idx.iter().copied().filter(|&i| i < self.parts.len()).collect();
        gone.sort_unstable();
        gone.dedup();
        let Some(&first) = gone.first() else { return };
        let before = nest::pieces_on(&self.result.sheets, &self.result.formats);
        let what = match gone[..] {
            [i] => format!("product '{}'", self.parts[i].name),
            _ => format!("{} products", gone.len()),
        };
        self.checkpoint();
        // A question about a part or sheet (its number) would land on another
        // one now, as after an undo.
        self.drop_question();
        let had: Vec<bool> = self.result.sheets.iter().map(|s| !s.is_empty()).collect();
        engine::remove_parts(&mut self.parts, &mut self.result.sheets, &mut self.lib_read.repeats, &mut self.lib_read.parts, &gone);
        let nested = before - nest::pieces_on(&self.result.sheets, &self.result.formats);
        // Placements were renumbered: hand picks would land on other parts
        // (as the agents' remove-part does); the part on the pointer may be gone.
        self.manual_cuts.iter_mut().for_each(Vec::clear);
        self.ghost = None;
        // Points picked on it go, even when the part shown next looks the same (DR11).
        self.dv.meas.pts.clear();
        self.follow_product(self.parts.len().checked_sub(1).map(|last| first.min(last)));
        self.sel_placed = None;
        self.sel_more.clear();
        // The sheets this left empty go; one added by hand to fill stays
        // (JS9), and so does the shown one just added with Add nesting. The
        // sheet shown stays the one it was, unless it went.
        let kept = self.empty_sheet_kept.filter(|&k| k == self.cur_sheet);
        let emptied: Vec<usize> = (0..self.result.sheets.len())
            .filter(|&k| had.get(k).copied().unwrap_or(false) && self.result.sheets[k].is_empty() && !self.result.formats.get(k).is_some_and(|f| f.own) && Some(k) != kept)
            .collect();
        for &k in emptied.iter().rev() {
            engine::remove_sheet_at(&mut self.result.sheets, &mut self.result.formats, &mut self.cut_lines, &mut self.manual_cuts, k);
            if self.cur_sheet > k {
                self.cur_sheet -= 1;
            }
            self.empty_sheet_kept = self.empty_sheet_kept.map(|e| if e > k { e - 1 } else { e });
        }
        if !emptied.is_empty() {
            self.sel_cut = None;
            self.ssim = None;
            self.mark_cam_changed();
        }
        self.refresh();
        self.stale = true;
        let (its, back) = if gone.len() == 1 { ("its", "it") } else { ("their", "them") };
        let pieces = match nested {
            0 => String::new(),
            1 => format!(" and {its} 1 nested piece"),
            n => format!(" and {its} {n} nested pieces"),
        };
        self.status = format!("Deleted {what}{pieces}.{} Ctrl+Z puts {back} back.", engine::sheets_gone_note(&emptied));
    }

    /// The products the Product List has picked (PL2), in list order: the
    /// rows picked with Ctrl or Shift while they are still this job's,
    /// else the one selected product.
    pub fn picked_products(&self) -> Vec<usize> {
        let n = self.parts.len();
        match self.sel_part.filter(|&i| i < n) {
            None => vec![],
            Some(s) if self.prod_picks.is_for(n, s) => self.prod_picks.rows.iter().copied().filter(|&k| k < n).collect(),
            Some(s) => vec![s],
        }
    }

    /// R: one part turns to its next allowed quarter turn, several turn 90°
    /// together — about their centre, moved to the nearest free spot when
    /// they'd land on another part (HM5).
    pub fn rotate_selected(&mut self) {
        self.step_turn_selected(false);
    }

    /// The quick ring's Turn back: one part to its previous allowed turn,
    /// several 90° the other way (QR3).
    pub fn turn_back_selected(&mut self) {
        self.step_turn_selected(true);
    }

    /// Whether Turn (or Turn back) can turn the selection: one part needs
    /// another allowed turn that way, several must all be allowed 90° (QR2).
    pub fn can_step_turn(&self, back: bool) -> bool {
        let sel = self.selection();
        let Some(sheet) = self.result.sheets.get(self.cur_sheet) else { return false };
        match sel[..] {
            [] => false,
            [i] => engine::step_turn(&self.parts[sheet[i].part], sheet[i], back).is_ok(),
            _ => engine::arrange::can_turn(&self.parts, sheet, &sel, if back { 3 } else { 1 }),
        }
    }

    fn step_turn_selected(&mut self, back: bool) {
        let sel = self.selection();
        let s = self.cur_sheet;
        if sel.is_empty() || s >= self.result.sheets.len() {
            return;
        }
        let q = if let [i] = sel[..] {
            let old = self.result.sheets[s][i];
            match engine::step_turn(&self.parts[old.part], old, back) {
                Ok(c) => (c.turns + 4 - old.turns) % 4,
                Err(e) => {
                    self.status = e.into();
                    return;
                }
            }
        } else if back {
            3
        } else {
            1
        };
        self.turn_selected(q);
    }

    pub fn remove_selected(&mut self) {
        let sel = self.selection();
        if sel.is_empty() || self.cur_sheet >= self.result.sheets.len() {
            return;
        }
        self.checkpoint();
        for &i in sel.iter().rev() {
            self.result.sheets[self.cur_sheet].remove(i);
        }
        // The sheet's placements were renumbered: its hand picks would land on
        // other parts (as the agents' operations do, sheet_changed).
        if let Some(m) = self.manual_cuts.get_mut(self.cur_sheet) {
            m.clear();
        }
        self.set_selection(vec![]);
        self.refresh();
        self.status = if sel.len() == 1 { "Part taken off the sheet. Press Nest all to place it again.".into() } else { format!("{} parts taken off the sheet.", sel.len()) };
    }

    /// (usage of whole sheet %, usage up to the remnant cut line %, X of that cut line)
    pub fn sheet_usage(&self, i: usize) -> (f64, f64, f64) {
        let Some(s) = self.result.sheets.get(i) else { return (0.0, 0.0, 0.0) };
        engine::sheet_usage(&self.parts, s, &self.spec, &self.result.format(i, &self.spec))
    }

    /// The job's settings with sheet `i`'s own size.
    pub fn sheet_spec(&self, i: usize) -> SheetSpec {
        self.spec.for_format(&self.result.format(i, &self.spec))
    }

    /// The real area of all sheets in mm² (remnants count by their shape),
    /// each sheet as often as it is cut (SR1).
    pub fn total_sheet_area(&self) -> f64 {
        (0..self.result.sheets.len()).map(|i| self.result.format(i, &self.spec).area_mm2() * self.runs(i) as f64).sum()
    }

    /// How many times sheet `i` is cut (SR1).
    pub fn runs(&self, i: usize) -> usize {
        nest::runs_at(&self.result.formats, i)
    }

    /// The sheets the job is cut on: every sheet as often as it is cut (SR1).
    pub fn sheets_cut(&self) -> usize {
        nest::sheets_cut(&self.result.formats, self.result.sheets.len())
    }

    /// The net area of every part nested, each sheet as often as it is cut.
    pub fn parts_area_cut(&self) -> f64 {
        // Each part's area is worked out once and added for every copy, in
        // the same order as copy by copy.
        let mut net: Vec<Option<f64>> = vec![None; self.parts.len()];
        let mut area = |i: usize| *net[i].get_or_insert_with(|| self.parts[i].net_area());
        self.result.sheets.iter().enumerate().map(|(k, s)| s.iter().map(|p| area(p.part)).sum::<f64>() * self.runs(k) as f64).sum()
    }

    /// The machine time of the whole job: each sheet's as often as it is cut.
    pub fn job_seconds(&self) -> f64 {
        self.plans.iter().enumerate().map(|(k, p)| p.seconds * self.runs(k) as f64).sum()
    }

    /// A sheet's size as shown in lists, with its stock reference if it has one.
    pub fn sheet_label(&self, i: usize, decimals: usize) -> String {
        let f = self.result.format(i, &self.spec);
        let k = self.unit().factor();
        let size = format!("{:.d$}x{:.d$}", f.w / k, f.h / k, d = decimals);
        self.label_sheet_size(i, size)
    }

    fn label_sheet_size(&self, i: usize, size: String) -> String {
        let f = self.result.format(i, &self.spec);
        // SR17: a sheet cut several times says how many.
        let times = if f.runs() > 1 { format!(" (×{})", f.runs()) } else { String::new() };
        match (f.remnant, f.stock_ref.is_empty()) {
            (true, _) => format!("{size} remnant {}{times}", f.stock_ref),
            (false, false) => format!("{size} [{}]{times}", f.stock_ref),
            _ => format!("{size}{times}"),
        }
    }

    /// The unit lengths are shown and typed in (Settings → Nesting → Units;
    /// the app keeps mm inside).
    pub fn unit(&self) -> units::LenUnit {
        self.cfg.nesting.units
    }

    /// The name of the shop machine the job is cut on (Settings → Machines &
    /// output, the one in use; MK1).
    pub fn machine_name(&self) -> String {
        self.cfg.machines.get(self.cfg.active_machine).map_or_else(|| self.spec.machine.label().to_string(), |m| m.name.clone())
    }

    /// "Mild steel 3 mm" / "Mild steel 0.1875 in (3/16")".
    pub fn mat_thk(&self, material: usize, thickness: f64) -> String {
        format!("{} {}", crate::engine::material::nearest_name(material), self.unit().thickness(thickness))
    }

    /// Is a part inside sheet `i`: within its margin and, on a remnant, inside
    /// its real shape?
    pub fn fits_sheet(&self, c: &Placed, i: usize) -> bool {
        engine::part_fits_format(&self.parts, &self.spec, &self.result.format(i, &self.spec), c)
    }

    /// The settings for the sheet on screen.
    pub fn cur_spec(&self) -> SheetSpec {
        self.sheet_spec(self.cur_sheet)
    }

    /// What the "changed since the last nest" banner says: an empty sheet
    /// added by hand first (JS9: Nest all fills it), else the old line.
    fn stale_text(&self) -> String {
        let empty: Vec<usize> = (0..self.result.sheets.len()).filter(|&k| self.result.sheets[k].is_empty() && self.result.format(k, &self.spec).own).collect();
        let nos: Vec<String> = empty.iter().map(|k| (k + 1).to_string()).collect();
        // SR1: a sheet with cycles is that many sheets.
        let runs: usize = empty.iter().map(|&k| nest::runs_at(&self.result.formats, k)).sum();
        match (empty.len(), runs) {
            (0, _) => "Parts or sheet changed since the last nest".into(),
            (1, 1) => format!("Sheet {} you added is empty — Nest all fills it first", nos[0]),
            (1, r) => format!("Sheet {} you added (×{r}) is empty — Nest all fills it first", nos[0]),
            _ => format!("Sheets {} you added are empty — Nest all fills them first", nos.join(", ")),
        }
    }

    fn import_offers_nesting(&self) -> bool {
        self.result_card.as_ref().is_some_and(|card| card.actions.iter().any(|(_, act)| matches!(act, CardAct::NestAll)))
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        // UX10: the import report already offers Nest all. Keep the
        // missing-sheet explanation with it until the report is closed.
        if self.stale && !self.result.sheets.is_empty() && !self.import_offers_nesting() {
            egui::Frame::new()
                .fill(th().warn_bg)
                .stroke(Stroke::new(1.0, with_alpha(th().warn_fg, 90)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let warning = self.stale_text();
                        let room = (ui.available_width() - 132.0).max(60.0);
                        let (short, _) = design::elide(ui, &warning, design::weight(ui, 13.0), room);
                        ui.label(design::heading(ui, short, 13.0).color(th().warn_fg)).on_hover_text(warning);
                        if design::primary(ui, "Nest all again", true).clicked() { self.run_nesting(); }
                    });
                });
            ui.add_space(3.0);
        }
        let now = ui.input(|i| i.time);
        if self.anim_pending {
            self.anim_pending = false;
            // No animation for the automatic screenshot, so it shows the full sheet.
            self.anim_start = if self.shot.is_some() { now - 100.0 } else { now };
        }
        // UX6: keep the simulation panel below the sheet, including when
        // zooming or following the head. Only the drawing takes drag input.
        let canvas = ui.available_rect_before_wrap();
        let mut size = canvas.size();
        if self.sheet_sim_window_visible() {
            size.y = (size.y - sheetsim::playback_band(canvas)).max(1.0);
        }
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        crate::theme::paint_gradient(&ui.painter_at(canvas), canvas, [th().canvas_a, th().canvas_b, th().canvas_b, th().canvas_a]);
        // SM5: the cutting run on a solid plate, in place of the drawing.
        if self.sim3d_shown() {
            self.sheet_sim_3d(ui, canvas, rect, &resp);
            self.canvas_overlays(ui, rect, now);
            return;
        }
        let painter = ui.painter_at(rect);

        // UX10: fit the whole sheet alongside the zoom controls. A panned
        // or enlarged view can still draw to every edge of the canvas.
        let view = controls::sheet_view(rect);
        #[cfg(feature = "ui-checks")]
        crate::ui_checks::canvas(ui.ctx(), view);
        let cspec = self.cur_spec();
        let cformat = self.result.format(self.cur_sheet, &self.spec);
        let fit = view::View::fit([0.0, 0.0, cspec.w, cspec.h], view, Vec2::new(40.0, 24.0), 0.0001);
        // Show next problem: zoom in a little (or out, to show all of it)
        // and put that part in the middle.
        if let Some(i) = self.focus_placed.take() {
            if let Some(p) = self.result.sheets.get(self.cur_sheet).and_then(|sh| sh.get(i)) {
                let now = self.sheet_view.resolve(fit, view);
                let whole = view::View::fit(p.bbox4(), view, Vec2::splat(80.0), 0.0).s;
                let s = (fit.s * 2.5).max(now.s.min(whole));
                self.sheet_view = view::ViewState::At(view::View { c: [p.x + p.w / 2.0, p.y + p.h / 2.0], s });
                self.sel_placed = Some(i);
                self.sel_more.clear();
            }
        }
        let mut v = self.sheet_view.resolve(fit, view);
        if let Some(hp) = resp.hover_pos() {
            let scroll = ui.ctx().input(|i| i.smooth_scroll_delta.y);
            // Zoom about the pointer (V1), down to V2's narrowest view.
            if scroll.abs() > 0.0 && v.zoom_about(view, hp, partview::wheel_factor(scroll), fit.s * view::MIN_ZOOM) {
                self.sheet_view = view::ViewState::At(v);
            }
        }
        self.sheet_frame = Some(view::Frame { rect: view, view: v, fit });
        let map = v.map_clip(view, rect);
        let s = map.ppm() as f32;
        let to_s = |p: P| map.pt(p);
        let to_w = |q: Pos2| -> P { map.world(q) };

        self.cursor_mm = resp.hover_pos().map(to_w);
        let sheet_idx = self.cur_sheet;
        let has_sheet = sheet_idx < self.result.sheets.len();
        // Right-click (or S): the radial tool menu, for the part under the pointer.
        let ghosting = self.ghost.is_some() || self.cut_tool.is_some();
        if let Some(hp) = resp.hover_pos().filter(|_| !ghosting) {
            if self.radial_trigger(ui) {
                // On a part: the part ring for the selection; on empty sheet: the sheet ring (QR1).
                let w = to_w(hp);
                let under = self.result.sheets.get(sheet_idx).and_then(|sh| sh.iter().rposition(|p| nest::placed_contains(&self.parts, p, w)));
                if let Some(i) = under {
                    if !self.is_selected(i) {
                        self.set_selection(vec![i]);
                    }
                }
                self.open_radial(ui.ctx(), hp, if under.is_some() { radial::Ring::OnPart } else { radial::Ring::Sheet });
                if let Some(r) = self.radial.as_mut() {
                    r.at = Some(w);
                }
            }
        }

        if ghosting {
            // Dropping parts: clicks drop the ghost (see ghost.rs); dragging pans.
            if resp.dragged_by(egui::PointerButton::Primary) && self.ghost.is_none_or(|g| !g.dragging) {
                self.sheet_pan(resp.drag_delta());
            }
        } else if has_sheet {
            // Select, drag (snap and slide), Ctrl+drag copies, window, pan (arrange_ui.rs).
            self.sheet_pointer(ui, &resp, &to_w, s);
        } else if resp.dragged() {
            self.sheet_pan(resp.drag_delta());
        }

        // The sheet and everything on it go through `map`, cut to the canvas.
        let boxed = |x0: f64, y0: f64, x1: f64, y1: f64| [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        let sheet_box = boxed(0.0, 0.0, cspec.w, cspec.h);
        match cformat.outline.as_ref().filter(|o| o.outer.len() >= 3) {
            // A remnant: its box dimmed, its real shape as the sheet.
            Some(ol) => {
                map.convex(&painter, &sheet_box, th().sheet.gamma_multiply(0.25), Stroke::NONE);
                for r in region::free_rects(ol) {
                    map.convex(&painter, &boxed(r.x, r.y, r.x + r.w, r.y + r.h), th().sheet, Stroke::NONE);
                }
                let edge = Stroke::new(1.5, th().text_dim);
                for ring in std::iter::once(&ol.outer).chain(ol.holes.iter()) {
                    map.line(&painter, ring, true, edge);
                }
            }
            None => {
                map.convex(&painter, &sheet_box, th().sheet, Stroke::NONE);
            }
        }
        if self.show_grid {
            // Only the grid lines in view are drawn.
            let grid = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 18));
            let step = self.unit().grid_step();
            let win = map.window();
            let first = |lo: f64| ((lo.max(0.0) / step).floor() * step).max(step);
            let mut x = first(win[0]);
            while x < cspec.w.min(win[2]) {
                map.segment(&painter, [x, 0.0], [x, cspec.h], grid);
                x += step;
            }
            let mut y = first(win[1]);
            while y < cspec.h.min(win[3]) {
                map.segment(&painter, [0.0, y], [cspec.w, y], grid);
                y += step;
            }
        }
        map.line(&painter, &sheet_box, true, Stroke::new(1.0, th().sheet_edge));

        self.hover_name = None;
        // UX3: only the checkmarks preview the drag. Keep the glow for
        // committed picks. Release uses the same selection calculation.
        let preview = self.window_sel.map(|(a, b, add)| self.box_selection(&engine::selection::Window::dragged(a, b), add));
        if has_sheet {
            let hover_w = resp.hover_pos().filter(|_| preview.is_none()).map(to_w);
            let sheet = &self.result.sheets[sheet_idx];
            let mt = crate::ct1::for_spec(&self.spec);
            let n = sheet.len().max(1) as f64;
            let stagger = (0.7 / n).min(0.03);
            let mut animating = false;
            // Selection glows are gathered into this slot, under every part, so
            // one part's glow never paints over the parts placed before it.
            let halo_slot = painter.add(EShape::Noop);
            let mut halos: Vec<EShape> = vec![];
            let machined = self.sheet_shows_machined();
            // Each kind of part's drawing, worked out once for all its copies.
            let mut draws: Vec<Option<PartDraw>> = (0..self.parts.len()).map(|_| None).collect();
            // The plan's contours of each placed part, in the plan's order
            // (one part's contours need not follow one another there).
            let joints_of: Vec<Vec<usize>> = if !self.moving_parts() {
                let mut by_part = vec![vec![]; sheet.len()];
                if let Some(plan) = self.plans.get(sheet_idx) {
                    for (ci, c) in plan.contours.iter().enumerate() {
                        if let Some(v) = c.part_no.checked_sub(1).and_then(|k| by_part.get_mut(k)) {
                            v.push(ci);
                        }
                    }
                }
                by_part
            } else {
                vec![]
            };
            // HD1: each placed part's shred lines in the plan.
            let shreds_of: Vec<Vec<usize>> = if !self.moving_parts() {
                let mut by_part = vec![vec![]; sheet.len()];
                if let Some(plan) = self.plans.get(sheet_idx) {
                    for (j, m) in plan.paths.iter().enumerate().filter(|(_, m)| m.shred) {
                        if let Some(v) = m.part_no.checked_sub(1).and_then(|k| by_part.get_mut(k)) {
                            v.push(j);
                        }
                    }
                }
                by_part
            } else {
                vec![]
            };
            // Curves drawn round (DR12) stay within the arc fit's tolerance
            // of their points: the box reaches that much further.
            let reach = f64::from(PART_PAINT_REACH_PX) + if crate::engine::arcview::writes_arcs() { crate::blm::ARC_SPAN_TOL * map.ppm() } else { 0.0 };
            for (i, pl) in sheet.iter().enumerate() {
                let part = &self.parts[pl.part];
                let base = part_color(part.color);
                let selected = self.is_selected(i);
                let hovered = hover_w.is_some_and(|w| nest::placed_contains(&self.parts, pl, w));
                if hovered && self.manual_sweep.is_none() {
                    let u = self.cfg.nesting.units;
                    self.hover_name = Some(format!(
                        "{}  ·  #{}\n{}{}\nX {}   Y {}",
                        part.name,
                        i + 1,
                        u.size(pl.w, pl.h, 0),
                        &if pl.angle() == 0.0 && !pl.mirror { String::new() } else { format!("  ·  turned {}{}", nest::angle_text(pl.angle()), if pl.mirror { ", mirrored" } else { "" }) },
                        u.num_dp(pl.x, 0),
                        u.num_dp(pl.y, 0)
                    ));
                }
                // Parts drop onto the sheet one after another after a nest.
                let t = (((now - self.anim_start) - i as f64 * stagger) / 0.25).clamp(0.0, 1.0) as f32;
                animating |= t < 1.0;
                if t <= 0.0 {
                    continue;
                }
                let ease = 1.0 - (1.0 - t) * (1.0 - t);
                let drop = (1.0 - ease) * 14.0;
                let fill = if hovered && !selected { base.gamma_multiply(1.2) } else { base };
                let fill = if t < 1.0 { fill.gamma_multiply(ease) } else { fill };
                let invalid = self.drag.as_ref().is_some_and(|d| !d.valid && d.sel.contains(&i)) || self.turn_drag.as_ref().is_some_and(|d| !d.valid && d.sel.contains(&i));
                let edge = if invalid {
                    Stroke::new(2.5, Color32::from_rgb(248, 80, 90))
                } else if selected {
                    Stroke::new(2.5, Color32::WHITE)
                } else {
                    Stroke::new(1.0, th().part_edge.gamma_multiply(ease))
                };
                let d = draws[pl.part].get_or_insert_with(|| PartDraw::of(part, &mt, self.spec.thickness));
                // A part wholly outside the view draws nothing: its box on
                // screen, with room for the widest stroke and glow round it.
                let lifted = map.lifted(drop);
                let pmap = lifted.then(|q| pl.map(q));
                let shown = !part.texts.is_empty() || d.bounds.is_none_or(|b| pmap.sees(b, reach));
                if shown {
                    if selected {
                        // Soft glow round the selected part's own profile.
                        halos.extend(selection_halo_geo(&d.geo, pl, &lifted));
                    }
                    paint_part_placed_geo(&painter, part, &d.geo, pl, &lifted, fill, edge, th().sheet);
                    // Every contour in its cut quality's or state's colour (CS7);
                    // cut contours only once the sheet is machined (CS8).
                    let plain = (!machined).then(|| darker(base, 0.42).gamma_multiply(ease));
                    crate::cutpanel::paint_contour_colours_of(&painter, &d.list, &d.looks, &mt, &pmap, 1.2, false, plain);
                    // The bottom face of a beveled part (BEV8).
                    bevelui::paint_bottoms(&painter, &d.bottoms, &pmap, 1.2);
                }
                // Micro-joints as the cut plan places them (automatic ones too, holes
                // included): small uncut bridges on the contours.
                if let (Some(cs), Some(plan)) = (joints_of.get(i), self.plans.get(sheet_idx)) {
                    let (ppm, win) = (map.ppm(), lifted.window());
                    let place = |p: P| pl.map(p);
                    for c in cs.iter().map(|&ci| &plan.contours[ci]).filter(|c| !c.joints.is_empty()) {
                        // On the part's edge they show with the part; on a beam path
                        // cut beside it (KC8), where that path is.
                        let seen = if c.comp.system { view::bbox(&c.points).is_some_and(|b| lifted.sees(b, reach)) } else { shown };
                        if !seen {
                            continue;
                        }
                        // One curve for all the contour's joints: the drawing's (DR12).
                        let src = d.geo.holes.get(c.contour).or((c.contour == d.geo.holes.len()).then_some(&d.geo.outline));
                        let src = src.map(|r| crate::engine::arcview::Source { pts: r, place: &place, mirror: pl.mirror });
                        let drawn = crate::engine::arcview::DrawnContour::new(&c.points, src, ppm);
                        for &(a, b) in &c.joints {
                            // At least 7 points long, so a joint shows zoomed out; the
                            // gap follows the contour round corners and curves.
                            let half = ((b - a) / 2.0).max(3.5 / ppm);
                            let mid = (a + b) / 2.0;
                            lifted.line(&painter, &drawn.stretch(mid - half, mid + half, Some(&win)), false, Stroke::new(3.0, th().sheet));
                            painter.circle_filled(lifted.pt(drawn.point(mid)), 2.2, Color32::from_rgb(250, 204, 21));
                        }
                    }
                }
                // HD1: the lines that cut up a cutout's scrap, with the part.
                if let (Some(js), Some(plan), true) = (shreds_of.get(i), self.plans.get(sheet_idx), shown) {
                    for &j in js {
                        let pts = &plan.paths[j].pts;
                        lifted.line(&painter, &pts[pts.len().saturating_sub(2)..], false, Stroke::new(1.0, crate::partview::SHRED_LINE));
                    }
                }
                if self.show_numbers {
                    let size = (pl.w.min(pl.h) as f32 * s * 0.35).clamp(0.0, 15.0);
                    if size >= 7.0 {
                        let c = if matches!(part.shape, Shape::Triangle | Shape::LBracket) {
                            to_s([pl.x + pl.w * 0.3, pl.y + pl.h * 0.3])
                        } else {
                            to_s([pl.x + pl.w / 2.0, pl.y + pl.h / 2.0])
                        };
                        painter.text(c, Align2::CENTER_CENTER, format!("{}", i + 1), FontId::proportional(size), Color32::BLACK);
                    }
                }
            }
            painter.set(halo_slot, EShape::Vec(halos));
            if animating {
                ui.ctx().request_repaint();
            }
            if self.show_path && !self.moving_parts() {
                if let Some(plan) = self.plans.get(sheet_idx) {
                    let mut pos = [0.0, 0.0];
                    let rapid = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 120, 120, 200));
                    for c in &plan.contours {
                        let li = to_s(c.lead_in);
                        map.dashed(&painter, &[pos, c.lead_in], false, rapid, 4.0, 4.0);
                        if let Some(pu) = &c.punch {
                            // Punched: a cross per hit (one for a standard shape, a row when nibbling).
                            let pc = Color32::from_rgb(255, 140, 60);
                            for &h in &pu.hits {
                                let q = to_s(h);
                                painter.line_segment([q - Vec2::new(3.0, 3.0), q + Vec2::new(3.0, 3.0)], Stroke::new(1.3, pc));
                                painter.line_segment([q - Vec2::new(3.0, -3.0), q + Vec2::new(3.0, -3.0)], Stroke::new(1.3, pc));
                            }
                            pos = *pu.hits.last().unwrap_or(&c.points[0]);
                            continue;
                        }
                        // System compensation: the beam's centre path beside the edge (KC8).
                        if c.comp.system {
                            map.line(&painter, &c.points, true, Stroke::new(1.0, crate::partview::KERF_PATH));
                        }
                        // Lead-in as cut: line, line + arc, arc, or from a hole's centre.
                        map.line(&painter, &c.lead_path, false, Stroke::new(1.6, Color32::WHITE));
                        painter.circle_filled(li, 2.0, Color32::WHITE);
                        // Loops at sharp corners.
                        for (vi, l) in &c.loops {
                            let mut pts = vec![c.points[*vi]];
                            pts.extend_from_slice(l);
                            map.line(&painter, &pts, false, Stroke::new(1.4, Color32::from_rgb(250, 204, 21)));
                        }
                        if let Some(lo) = c.lead_out {
                            map.segment(&painter, c.points[0], lo, Stroke::new(1.4, Color32::from_rgb(129, 140, 248)));
                        }
                        pos = c.points[0];
                    }
                }
            }
        }
        if has_sheet {
            self.arrange_canvas(&painter, &map, preview.as_deref());
            self.carry_canvas(&painter, &map);
            self.turn_canvas(&painter, &map, s);
        }
        // Hover card next to the pointer.
        if let (Some(info), Some(hp), None, false, None, None) = (&self.hover_name, resp.hover_pos(), &self.drag, ghosting, &self.carry, &self.turn_drag) {
            let bounds = controls::sheet_overlay(rect);
            let galley = painter.layout(info.clone(), FontId::proportional(12.5), th().text, (bounds.width() - 22.0).clamp(60.0, 260.0));
            let size = galley.size() + Vec2::new(20.0, 14.0);
            let card = controls::near_pointer(bounds, hp, size);
            let painter = painter.with_clip_rect(bounds);
            painter.rect_filled(card.translate(Vec2::new(0.0, 3.0)), CornerRadius::same(8), Color32::from_black_alpha(90));
            painter.rect_filled(card, CornerRadius::same(8), th().card);
            painter.rect_filled(Rect::from_min_size(card.min + Vec2::new(0.0, 8.0), Vec2::new(3.0, size.y - 16.0)), CornerRadius::same(2), th().accent);
            painter.galley(card.min + Vec2::new(11.0, 7.0), galley, th().text);
        }

        // Manual cutting: badges on picked contours, and picking while the mode is on.
        if has_sheet {
            if self.manual_mode.is_some() {
                self.manual_canvas(ui, &painter, &resp, &map, s);
            }
            self.manual_badges(&painter, &map);
        }
        if has_sheet && self.ssim.is_some() {
            self.sheet_sim_canvas(ui, &painter, canvas, &map);
        }
        if has_sheet {
            self.verify_canvas(&painter, &map);
            self.overlap_canvas(&painter, &map);
        }
        if has_sheet || self.cut_tool.is_some() {
            self.cut_canvas(ui, &painter, &resp, &map, s);
        }
        if self.ghost.is_some() {
            self.ghost_canvas(ui, &painter, rect, &resp, &map, s);
        }
        // Turn the selection: step buttons, a typed angle, the step (HM17).
        if has_sheet {
            self.turn_bar(ui, rect, &map);
        }

        self.canvas_overlays(ui, rect, now);
    }

    fn sheet_reports(&mut self, ui: &mut egui::Ui) {
        // --- what the last import / technology command did, with next steps ---
        if let Some(card) = self.result_card.clone() {
            let mut close = false;
            let mut act = None;
            let compact = ui.ctx().content_rect().height() < 575.0;
            design::surface().inner_margin(if compact { 7 } else { 10 }).show(ui, |ui| {
                ui.set_width(ui.available_width().max(1.0));
                if compact { ui.spacing_mut().item_spacing.y = 3.0; }
                let (mark, col) = if card.warn { ("⚠", th().warn_fg) } else { ("✔", th().ok_fg) };
                close = card_title(ui, design::heading(ui, format!("{mark} {}", card.title), 14.0).color(col));
                for l in &card.lines {
                    ui.label(design::secondary(l));
                }
                if self.stale && self.import_offers_nesting() {
                    let changed = self.stale_text();
                    ui.label(design::heading(ui, "Check quantities and material, then nest again.", 12.5).color(th().warn_fg))
                        .on_hover_text(changed);
                }
                if !card.actions.is_empty() {
                    if !compact { ui.add_space(2.0); }
                    ui.horizontal_wrapped(|ui| {
                        for (k, (label, a)) in card.actions.iter().enumerate() {
                            let b = if k == 0 { design::primary(ui, label, true) } else { ui.button(label) };
                            if b.on_hover_text(a.tip()).clicked() {
                                act = Some(*a);
                            }
                        }
                    });
                }
            });
            if close {
                self.result_card = None;
            }
            if let Some(a) = act {
                self.result_card = None;
                match a {
                    CardAct::TechAll(k) => {
                        self.tech_all = true;
                        if self.screen == Screen::Nesting {
                            self.tech_nest_all = Some(true);
                        }
                        self.run_tech(k);
                    }
                    CardAct::NestAll => self.run_nesting(),
                    CardAct::ShowPart(i) => {
                        self.sel_part = Some(i);
                        self.reveal_part(i);
                        // Keep the card: it still says what came in.
                        self.result_card = Some(card.clone());
                    }
                    CardAct::SheetTab => self.tab = Tab::Sheet,
                    CardAct::Order => self.open_erp(self.erp_provider()),
                }
            }
        }

        // --- the last export: where the files went, until closed ---
        if let Some((dir, files, warning, what)) = self.last_export.clone() {
            let mut close = false;
            design::surface().inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width().max(1.0));
                let is_in = self.erp_nest_is_in();
                let (ok_col, title) = match &warning {
                    Some(_) => (th().warn_fg, "Programs written — with a warning".to_string()),
                    None if is_in => (th().ok_fg, format!("Programs written, nest in {}", self.erp_provider().name())),
                    None => (th().ok_fg, "Programs written".into()),
                };
                let mark = if warning.is_some() { "⚠" } else { "✔" };
                close = card_title(ui, design::heading(ui, format!("{mark} {title}"), 14.0).color(ok_col));
                // What they're for: the material, thickness and gas (GS16).
                ui.label(RichText::new(&what).strong()).on_hover_text("The programs are cut in this material and thickness, with this gas. A gas marked \"the machine's\" is the machine's gas from Settings → Machines: this job has no gas of its own.");
                if let Some(w) = &warning {
                    ui.label(RichText::new(w).size(12.0).color(th().warn_fg));
                }
                // F44: the next step for work from the order system.
                let order = self.erp_nest_sent().is_some();
                if order {
                    self.erp_send_state(ui, is_in && warning.is_none());
                }
                // A line for each file and the folder, however long: the
                // buttons stay in sight under them.
                let most = if order { 3 } else { 4 };
                let shown = if files.len() > most { most - 1 } else { files.len() };
                for f in &files[..shown] {
                    ui.add(egui::Label::new(RichText::new(f.as_str()).monospace().size(12.0)).truncate());
                }
                if files.len() > shown {
                    ui.label(RichText::new(format!("and {} more", files.len() - shown)).size(12.0).color(th().text_dim));
                }
                ui.add(egui::Label::new(RichText::new(dir.display().to_string()).size(11.5).color(th().text_dim)).truncate());
                ui.add_space(4.0);
                if order {
                    self.erp_send_buttons(ui, Some(&dir));
                } else if crate::ui_parts::action_button(ui, "Open folder", crate::ui_parts::Icon::Folder).clicked() {
                    open_folder(&dir);
                }
                // EXP4, EXP6: each other machine, written or not and why.
                for (line, ok) in &self.export_also_lines {
                    ui.label(RichText::new(line).size(12.0).color(if *ok { th().text_dim } else { th().warn_fg }));
                }
            });
            if close {
                self.last_export = None;
                self.erp.card = false;
            }
        } else if self.erp_card_shows() {
            let mut close = false;
            design::surface().inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width().max(1.0));
                close = card_title(ui, design::heading(ui, "Send nest", 14.0));
                self.erp_send_state(ui, false);
                self.erp_send_buttons(ui, None);
            });
            if close {
                self.erp.card = false;
            }
        }
    }

    /// UX10: the material and default size are a preview until there is
    /// a sheet. Importing or selecting an order alone hasn't made a nest.
    fn first_sheet(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let empty = self.parts.is_empty();
        let width = (rect.width() - 12.0).min(372.0);
        if width < 210.0 || rect.height() < 58.0 { return; }
        let detail = rect.height() >= 125.0;
        let title = rect.height() >= 91.0;
        design::canvas_area(ui.ctx(), egui::Id::unique("first_sheet"))
            .pivot(Align2::CENTER_CENTER).fixed_pos(rect.center())
            .show(ui.ctx(), |ui| {
                ui.set_width(width);
                design::surface().inner_margin(10).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if title {
                        let text = if empty { "Start with a sheet part".into() }
                            else { format!("{} to nest", design::count(self.job_work().sheet_pieces, "piece")) };
                        ui.label(design::heading(ui, text, 16.0));
                    }
                    if detail {
                        let line = if empty { "Drop a drawing here or choose a part from the Library.".into() }
                            else { format!("{}  ·  {}", self.mat_thk(self.spec.material, self.spec.thickness), self.unit().size(self.spec.w, self.spec.h, 1)) };
                        ui.add(egui::Label::new(design::secondary(&line)).truncate());
                    }
                    ui.horizontal_wrapped(|ui| {
                        if empty {
                            if design::primary(ui, "Import drawings", true).clicked() { self.import_dialog(); }
                            let add = ui.button("Add sheet part").on_hover_text("Choose a blank shape or a Library product.");
                            ui_parts::add_part_menu(self, &add);
                        } else {
                            if design::primary(ui, "Nest all", true).on_hover_text("Nest the job with the current sheet and stock settings (F5).").clicked() { self.run_nesting(); }
                            if ui.button("Add sheets…").on_hover_text("Choose a size, a sheet in stock or a remnant to use first.").clicked() { self.open_sheet_list_add(); }
                        }
                    });
                });
            });
    }

    /// UX10: a sheet notice belongs to the workspace and job where it
    /// occurred. The status bar always retains the latest full message.
    fn remember_sheet_notice(&mut self, now: f64) {
        if self.screen != Screen::Nesting || self.cur_job != self.notice_job {
            self.toasts.clear();
            self.notice_job = self.cur_job;
        }
        if self.last_status == self.status { return; }
        self.last_status.clone_from(&self.status);
        // A live tool already has a status line. Don't queue its prompts
        // for later, when the placement or cut may have been cancelled.
        if self.sheet_tool_hint().is_some() || self.moving_parts() { return; }
        // F44: the card over the sheet says it. What went wrong pops up too.
        if self.on_card.as_ref() == Some(&self.status) && (self.last_export.is_some() || self.erp_card_shows()) { return; }
        // UX10: Verify already shows the latest result in the inspector.
        // An older count in a fading notice can contradict the new check.
        if self.nverify.open && self.status.starts_with("Verify Machining:") {
            self.toasts.retain(|(message, _)| !message.starts_with("Verify Machining:"));
            return;
        }
        if self.screen == Screen::Nesting && !self.status.is_empty() {
            if self.toasts.len() == 3 { self.toasts.remove(0); }
            self.toasts.push((self.status.clone(), now));
        }
    }

    /// Floating zoom / sheet bar and pop-up notices on the canvas.
    fn canvas_overlays(&mut self, ui: &mut egui::Ui, rect: Rect, now: f64) {
        let painter = ui.painter_at(rect);
        let n = self.result.sheets.len();
        use controls::ViewAction;
        let ratio = if self.sim3d_shown() { Some(self.sim3d_ratio()) } else { self.sheet_frame.map(|f| f.ratio()) };
        let zoom = ratio.map_or_else(String::new, view::zoom_label);
        match controls::view_bar(ui, rect, zoom, Some((self.cur_sheet, n))) {
            Some(ViewAction::In) => self.sheet_zoom(None, 1.25),
            Some(ViewAction::Out) => self.sheet_zoom(None, 1.0 / 1.25),
            Some(ViewAction::Fit) => self.sheet_fit(),
            Some(ViewAction::PrevSheet) => self.select_sheet(self.cur_sheet - 1),
            Some(ViewAction::NextSheet) => self.select_sheet(self.cur_sheet + 1),
            _ => {}
        }

        // Messages and readouts share the space beside the view controls.
        let rect = controls::sheet_overlay(rect);

        // UX10: keep results, warnings and next actions reachable on a
        // short drawing even with the parts tray open or two reports.
        let mut notice_top = rect.center().y;
        let send_card = self.erp_card_shows();
        if n == 0 && self.result_card.is_none() && self.last_export.is_none() && !send_card
            && self.sheet_tool_hint().is_none() && self.radial.is_none() && !self.moving_parts()
        {
            self.first_sheet(ui, rect);
            return;
        }
        if self.result_card.is_some() || self.last_export.is_some() || send_card {
            let inset = if rect.height() < 200.0 { 2.0 } else { 8.0 };
            let limit = (rect.height() * 0.56).max(190.0).min(rect.height() - 2.0 * inset).max(36.0);
            let width = (rect.width() - 2.0 * inset).clamp(146.0, 420.0);
            let results = design::canvas_area(ui.ctx(), egui::Id::unique("sheet_results"))
                .fixed_pos(rect.left_top() + Vec2::splat(inset)).show(ui.ctx(), |ui| {
                    ui.set_width(width);
                    // The area remembers its last height: without this a
                    // long report after a short one stays as low as that.
                    ui.set_max_height(limit);
                    let out = egui::ScrollArea::vertical().id_salt("reports").min_scrolled_height(1.0)
                        .max_height(limit).auto_shrink([false, true]).show(ui, |ui| self.sheet_reports(ui));
                    ui_parts::fade_if_more(ui, &out);
                });
            notice_top = notice_top.max(results.response.rect.bottom() + 8.0);
        }

        // --- pop-up notices (bottom-right), fade out after a few seconds ---
        // Long messages (an export's folder, what a nesting removed) stay longer.
        // --keep-notices (screenshots): they stay until the picture is taken.
        let keep = self.shot.is_some() && std::env::args().any(|a| a == "--keep-notices");
        let life = |m: &str| if keep { f64::INFINITY } else { (4.0 + m.len() as f64 / 40.0).min(9.0) };
        self.toasts.retain(|t| now - t.1 < life(&t.0));
        let mut y = rect.bottom() - 14.0;
        // Repaint only the visible notices while they fade in or out.
        let mut still: Option<f64> = None;
        // A live readout and instructions in the status line already
        // explain the pointer task. Keep that part of the sheet clear.
        if self.sheet_tool_hint().is_some() || self.moving_parts() || self.import_offers_nesting() || design::dialog_active(ui.ctx()) { return; }
        for (msg, t0) in self.toasts.iter().rev() {
            let age = (now - t0) as f32;
            let end = life(msg) as f32;
            let alpha = if age < 0.2 { age / 0.2 } else if age > end - 0.6 { ((end - age) / 0.6).max(0.0) } else { 1.0 };
            let left = if age < 0.2 || age > end - 0.6 { 0.0 } else { f64::from(end - 0.6 - age) };
            // The galley needs a placeholder so the text fades with its backing.
            let galley = painter.layout(msg.clone(), FontId::proportional(13.0), Color32::PLACEHOLDER, (rect.width() - 60.0).clamp(80.0, 420.0));
            let size = galley.size() + Vec2::new(28.0, 14.0);
            // UX10: the full message is also on the status bar. Never cover
            // a short drawing or its playback controls with a tall notice.
            if rect.height() < 195.0 || y - size.y < notice_top || size.y > rect.height() * 0.30 { break; }
            let slide = (1.0 - alpha) * 12.0;
            let card = Rect::from_min_size(Pos2::new(rect.right() - size.x - 14.0 + slide, y - size.y), size);
            // A message half hidden behind a floating inspector is harder
            // to read than its full text on the status line.
            if design::window_over(ui.ctx(), card) { break; }
            still = Some(still.map_or(left, |s| s.min(left)));
            painter.rect_filled(card.translate(Vec2::new(0.0, 3.0)), CornerRadius::same(10), Color32::from_black_alpha((70.0 * alpha) as u8));
            painter.rect_filled(card, CornerRadius::same(10), th().overlay.gamma_multiply(alpha));
            painter.circle_filled(card.left_center() + Vec2::new(11.0, 0.0), 3.5, Color32::from_rgba_unmultiplied(118, 192, 255, (255.0 * alpha) as u8));
            painter.galley(card.min + Vec2::new(20.0, 7.0), galley, Color32::from_rgba_unmultiplied(255, 255, 255, (255.0 * alpha) as u8));
            y -= size.y + 8.0;
        }
        match still {
            Some(s) if s > 0.0 => {
                // Kept notices (--keep-notices) never change.
                if s.is_finite() {
                    ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(s));
                }
            }
            Some(_) => ui.ctx().request_repaint(),
            None => {}
        }
    }
}

fn request_shot(ctx: &egui::Context, path: PathBuf) {
    ctx.request_screenshot(move |img| {
        let [w, h] = img.size;
        let mut bytes = Vec::with_capacity(w * h * 4);
        for c in &img.pixels {
            bytes.extend_from_slice(&[c.r(), c.g(), c.b(), 255]);
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let code = match image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
            Some(im) => match im.save(&path) {
                Ok(_) => 0,
                Err(e) => {
                    eprintln!("screenshot save failed: {e}");
                    1
                }
            },
            None => 1,
        };
        std::process::exit(code);
    });
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if self.review_shot {
            // Ignore the host cursor and focus transfers between concurrent
            // demo windows. Only scripted gestures should reveal a tooltip.
            #[cfg(feature = "ui-checks")]
            ctx.enable_accesskit();
            raw.events.clear();
            raw.focused = true;
            if let Some(viewport) = raw.viewports.get_mut(&egui::ViewportId::ROOT) {
                viewport.focused = Some(true);
            }
            raw.time = Some(self.frames as f64 / 10.0);
        }
        if self.drag_test_on {
            self.drag_test_input(ctx, raw, self.frames + 1);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.desktop_frame(ui);
    }
}

impl App {
    fn desktop_frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        #[cfg(feature = "ui-checks")]
        if self.review_shot && self.frames < 4 && std::env::args().any(|s| s == "--ui-2x") {
            ui_checks::fit_viewport(&ctx, Vec2::new(1920.0, 1200.0), 2.0);
        }
        self.keyboard_focus.begin(&ctx);
        #[cfg(feature = "ui-checks")]
        if self.review_shot && std::env::args().any(|s| s == "--ui-components") {
            self.frames += 1;
            components::show(ui);
            self.keyboard_focus.finish(&ctx);
            self.shot_tick(&ctx);
            return;
        }
        self.catch_up_plans(&ctx);
        self.frame_ui(ui);
        self.tube_review_window(&ctx);
        self.catch_up_plans(&ctx);
        self.keyboard_focus.finish(&ctx);
    }
}

impl App {
    /// A screenshot run (--screenshot): the window is saved as a picture at
    /// frame 120, then the program ends.
    fn capture_frame(&self) -> u32 {
        if self.review_shot && !self.drag_test_on { 36 } else { 120 }
    }

    fn shot_tick(&mut self, ctx: &egui::Context) {
        #[cfg(feature = "ui-checks")]
        if self.shot.is_some() && std::env::args().any(|a| a.starts_with("--ui-check=")) { return; }
        if let Some(path) = &self.shot {
            ctx.request_repaint();
            if self.frames == self.capture_frame() {
                #[cfg(feature = "ui-checks")]
                if self.review_shot { crate::ui_checks::native_state(self, ctx); }
                request_shot(ctx, path.clone());
            }
            if self.frames > 900 {
                eprintln!("screenshot timed out");
                std::process::exit(2);
            }
        }
    }

    fn frame_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // DR12: curves are drawn round where this machine's program cuts them as arcs.
        crate::engine::arcview::set_writes_arcs(self.blm.on || self.post.omax || self.post.bystar.is_some());
        self.frames += 1;
        // PL2: a product selected anywhere else ends the Product List's
        // picks, so they never come back when it is selected again.
        if self.prod_picks.left(self.sel_part) {
            self.prod_picks = Default::default();
        }
        self.quit_guard(&ctx);
        // The active job (ORDENACT.SYS in the original): the open job's library
        // record, so it opens again next time. Not while taking screenshots.
        if self.shot.is_none() {
            let want = self.job_lib_id.map(|i| i.to_string()).unwrap_or_default();
            if self.cfg.active_job != want {
                self.cfg.active_job = want;
            }
        }
        let speed = 40.0 * self.cfg.scroll_speed;
        if (ctx.options(|o| o.input_options.line_scroll_speed) - speed).abs() > 0.01 {
            ctx.options_mut(|o| o.input_options.line_scroll_speed = speed);
        }
        if self.shot.is_none() {
            let z = settings::ui_zoom(self.cfg.ui_size);
            if (ctx.zoom_factor() - z).abs() > 1e-3 {
                ctx.set_zoom_factor(z);
            }
        }
        // An agent or script may change the open job's file (CLI / MCP).
        self.watch_job_file(&ctx);
        // Other PCs' saves to the shared Library (JX8, LB14–LB16).
        self.auto_refresh(&ctx);
        // SH17: the set-up has the whole window until it is closed: nothing
        // of the program shows, and no key reaches it, meanwhile.
        if self.wizard.is_some() {
            // What its screens change is saved as Settings' changes are
            // (SH20), but not while a post file name is half typed (SH18).
            if !self.wizard.as_ref().is_some_and(|w| w.typing) {
                self.settings_window(&ctx);
            }
            self.setup_window(ui);
            self.shot_tick(&ctx);
            return;
        }
        let covered = design::dialog_active(&ctx) || self.pending.is_some() || self.tube_review.is_some();
        if !covered {
            self.inspector_escape(&ctx);
            let command = |key| ctx.input(|i| design::command_press(i, key));
            if !(self.screen == Screen::Part3D && self.tube.full) && command(egui::Key::F1).is_some() {
                self.ribbon_collapsed = !self.ribbon_collapsed;
            }
            if let Some(modifiers) = command(egui::Key::S) {
                self.save_job(modifiers.shift);
            }
            if command(egui::Key::O).is_some() {
                self.open_job_dialog();
            }
            if command(egui::Key::Comma).is_some() {
                self.open_settings(settings_ui::Section::General);
            }
        }
        self.settings_window(&ctx);
        self.new_library_window(&ctx);
        self.first_run_window(&ctx);
        self.shop_admin_window(&ctx);
        self.restore_window(&ctx);
        // UP11: releases for a PC of its own, checked off the window's thread.
        self.update_tick(&ctx);
        // UP21: a PC in a shop installs the shop version from the shop
        // folder; UP16: a trial on the admin PC.
        self.shop_update_tick(&ctx);
        self.rollout_window(&ctx);
        self.rollback_window(&ctx);
        self.whats_new_window(&ctx);
        self.library_window(&ctx);
        self.repeat_tick(&ctx);
        // The read-only database is available from Connections in either workspace.
        self.db_browser(&ctx);
        if !self.in_tube() {
            self.import_window(&ctx);
            self.stock_window(&ctx);
            self.erp_window(&ctx);
            self.nest_verify_window(&ctx);
            self.drops_window(&ctx);
            self.sheet_list_window(&ctx);
        }
        if self.demo_open_menu {
            egui::Area::new(egui::Id::unique("demo_open_menu")).order(egui::Order::Foreground).fixed_pos(Pos2::new(8.0, 138.0)).show(&ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| self.open_job_menu(ui));
            });
        }
        self.naming_window(&ctx);
        self.save_question_window(&ctx);
        self.in_use_window(&ctx);
        self.taken_over_window(&ctx);
        // Holds on the jobs in use here, renewed about every 30 s (CU5, CU6).
        // Not for screenshots, which never write to a Library by themselves.
        if self.shot.is_none() {
            self.hold_frame(&ctx);
        }
        self.restore_note_card(&ctx);
        self.reload_note_card(&ctx);
        self.crash_card(&ctx);
        self.feedback_window(&ctx);
        self.unknown_material_card(&ctx);
        if self.follow_system {
            if let Some(t) = ctx.system_theme() {
                let dark = t == egui::Theme::Dark;
                if dark != theme::is_dark() {
                    theme::apply(&ctx, dark, self.cfg.accents[dark as usize]);
                }
            }
        }
        if self.shot.is_some() && self.frames == self.capture_frame() / 2 {
            self.shot_arrange();
        }
        self.shot_tick(&ctx);

        // Drawings dropped onto the window become products.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| formats::is_drawing(p) || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")))
                .collect()
        });
        if !dropped.is_empty() {
            if self.in_tube() {
                self.status = "Switch to 2D cutting to import sheet drawings. Use New tube part for tube work.".into();
            } else {
                self.import_drawings(dropped);
            }
        }
        // A copy on the pointer ends when its sheet changes, the screen
        // changes or another tool starts (QR4); a pattern follows the sheet
        // shown while it can (HM21).
        self.check_carry();
        let covered = covered || design::dialog_active(&ctx);
        if !covered && self.screen == Screen::Nesting {
            // Alt/Ctrl + arrows, Ctrl+Q/W, M, Ctrl+E… on the selected parts.
            self.sheet_keys(&ctx);
        }
        let typing = covered || ctx.memory(|m| m.focused().is_some());
        if typing || self.screen != Screen::Jobs || self.in_tube() || ctx.input(|i| i.pointer.any_pressed()) {
            self.prod_picks.keys = false;
        }
        if !typing {
            let (undo, redo, dup) = ctx.input_mut(|i| {
                let redo = i.consume_key(egui::Modifiers::COMMAND, Key::Y)
                    || i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z);
                (i.consume_key(egui::Modifiers::COMMAND, Key::Z), redo, i.consume_key(egui::Modifiers::COMMAND, Key::D))
            });
            if undo {
                self.undo();
            }
            if redo {
                self.redo();
            }
            // With a pattern on the pointer the keys for the selected parts
            // wait (the selection is the copy dropped last, not what is held).
            let held = self.pattern_on() || self.in_tube();
            if dup && !held && self.screen == Screen::Nesting {
                self.duplicate_selected();
            }
            let (f5, r, del) = ctx.input(|i| (i.key_pressed(Key::F5) && !self.in_tube(), i.key_pressed(Key::R) && i.modifiers.is_none() && !held, i.key_pressed(Key::Delete) && !held));
            if self.screen == Screen::Bars && ctx.input(|i| i.key_pressed(Key::F5)) && self.read_only().is_none() {
                self.apply_bar_settings();
            }
            if f5 {
                self.run_nesting();
            }
            if self.screen == Screen::Nesting {
                if r { self.rotate_selected(); }
                if del { self.remove_selected(); }
            } else if self.screen == Screen::Jobs && !held {
                self.product_keys(&ctx);
            }
        }
        self.remember_sheet_notice(ctx.input(|i| i.time));

        egui::Panel::top("title")
            .frame(egui::Frame::new().fill(th().title).inner_margin(egui::Margin::symmetric(8, 5)))
            .show_separator_line(false)
            .show(ui, |ui| self.title_row(ui));
        egui::Panel::top("tabs")
            .frame(egui::Frame::new().fill(th().pane_header).inner_margin(egui::Margin::symmetric(6, 0)))
            .show_separator_line(false)
            .show(ui, |ui| self.ribbon_tabs(ui));
        // One fixed height for every tab, so the drawing never jumps when
        // switching tabs. Tube cutting's full view hides it (Panels or Esc
        // brings it back). With no tube part to show it ends, so the New
        // tube part form is back.
        if self.tube.full && self.tube_parts().is_empty() {
            self.tube.full = false;
        }
        let full_view = self.screen == Screen::Part3D && self.tube.full;
        if !full_view && !self.ribbon_collapsed {
            egui::Panel::top("ribbon")
                .exact_size(crate::ui_parts::RIBBON_H)
                .frame(
                    egui::Frame::new()
                        .fill(th().chrome)
                        .inner_margin(egui::Margin::symmetric(4, 4))
                        .stroke(Stroke::new(1.0, th().border)),
                )
                .show(ui, |ui| self.ribbon(ui));
        }
        // UP9: the job in front is read-only (a newer version saved it):
        // said above it, on every screen, with what to do.
        if let Some(why) = self.read_only() {
            egui::Panel::top("read_only")
                .frame(egui::Frame::new().fill(th().warn_bg).inner_margin(egui::Margin::symmetric(10, 5)).stroke(Stroke::new(1.0, th().border)))
                .show_separator_line(false)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(design::heading(ui, "Read-only job", 13.5).color(th().warn_fg))
                            .on_hover_text(format!("{} was saved in a newer version. You can view it and make programs. Update this PC to save changes.", self.job_name));
                        ui.add(egui::Label::new(RichText::new(&why).color(th().warn_fg)).wrap());
                    });
                });
        }
        // AG10: the job in front was prepared by an agent and waits for a
        // programmer: said above it, with the agent's questions.
        self.review_banner(ui);
        // UP13: "Version 0.5.0 is out" while a newer release is offered.
        self.update_banner(ui);
        // UP16, UP21: a trial, or the shop version ready to install.
        self.shop_update_banner(ui);
        egui::Panel::bottom("status")
            .frame(egui::Frame::new().fill(th().chrome).stroke(Stroke::new(1.0, th().border)).inner_margin(egui::Margin::symmetric(8, 3)))
            .show(ui, |ui| {
                match self.screen {
                    Screen::Jobs => self.jobs_status_bar(ui),
                    Screen::Part => self.part_status_bar(ui),
                    Screen::Nesting => self.status_bar(ui),
                    Screen::Part3D => self.tube_status_bar(ui),
                    Screen::Bars => {
                        ui.horizontal(|ui| {
                            design::badge(ui, design::Tone::Info, &design::count(self.job_work().tube_pieces, "tube piece"));
                            design::status_item(ui, &self.job_name, 235.0);
                            ui.separator();
                            design::status_message(ui, &self.status);
                        });
                    }
                }
            });
        if self.screen == Screen::Part {
            self.part_workspace(ui);
            self.radial_ui(&ctx);
            self.text_editor_ui(&ctx);
            self.dock_overlay(&ctx);
            self.pending_dialog(&ctx);
            self.joint_sizes_window(&ctx);
            return;
        }
        if self.screen == Screen::Bars {
            self.bars_workspace(ui);
            self.pending_dialog(&ctx);
            return;
        }
        if self.screen == Screen::Part3D {
            self.part3d_screen(ui);
            self.pending_dialog(&ctx);
            return;
        }
        if self.screen == Screen::Jobs {
            self.jobs_workspace(ui);
            self.dock_overlay(&ctx);
            if !self.in_tube() {
                self.times_window(&ctx);
                self.joint_sizes_window(&ctx);
            }
            self.pending_dialog(&ctx);
            return;
        }
        self.parts_panel(ui);
        if self.show_program {
            egui::Panel::right("program")
                .resizable(true)
                .default_size(320.0)
                .size_range(232.0..=(ui.available_width() - 348.0).max(232.0))
                .frame(egui::Frame::new().fill(th().panel))
                .show(ui, |ui| self.program_panel(ui));
        }
        self.dock_panels(ui);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(th().bg).inner_margin(egui::Margin::same(3)))
            .show(ui, |ui| self.canvas(ui));
        self.radial_ui(&ctx);
        self.dock_overlay(&ctx);
        self.times_window(&ctx);
        self.step_window(&ctx);
        self.cycles_window(&ctx);
        self.pattern_window(&ctx);
        self.pending_dialog(&ctx);
        self.joint_sizes_window(&ctx);
    }
}

/// `--library-dir=<folder>` on the command line: the Library this run works
/// on instead of the one in the settings.
fn library_dir_arg() -> Option<String> {
    std::env::args().find_map(|a| a.strip_prefix("--library-dir=").map(str::to_string))
}

/// Points given on the command line as "x,y;x,y;…" (screenshots), in order;
/// a pair that doesn't read as two numbers is left out.
fn xy_list(s: &str) -> Vec<P> {
    s.split(';').filter_map(|q| q.split_once(',')).filter_map(|(x, y)| Some([x.trim().parse().ok()?, y.trim().parse().ok()?])).collect()
}

impl App {
    /// UX11: closing a non-modal inspector is a fallback after the
    /// pointer operation. The one in front owns a single Escape press.
    fn inspector_escape(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.key_pressed(egui::Key::Escape)) || self.in_tube() || self.radial.is_some() { return; }
        match self.screen {
            Screen::Part if self.dv.modify.is_some() || self.dv.meas.on || self.dv.zoom_window
                || self.placing_text || self.cut_panel.painting() || self.order_pick.on.is_some() || self.bevel_panel.picking => return,
            Screen::Nesting if self.sheet_tool_hint().is_some() || self.moving_parts() => return,
            _ => {}
        }
        for (title, open) in [
            ("Times and costs", &mut self.show_times),
            ("Verify Machining", &mut self.nverify.open),
            ("Drop layouts", &mut self.dropsui.open),
            ("Micro-joints", &mut self.show_joint_sizes),
            ("Quality by size", &mut self.show_cut_ranges),
        ] {
            if *open && design::escape(ctx, title) {
                *open = false;
                break;
            }
        }
    }

    fn times_window(&mut self, ctx: &egui::Context) {
        if self.show_times {
            let mut open = true;
            design::inspector(ctx, "Times and costs", 352.0, 652.0)
                .open(&mut open)
                .show(ctx, |ui| self.results(ui));
            if !open {
                self.show_times = false;
            }
        }
    }
}

/// Show a folder in the computer's file manager (Explorer on Windows).
pub fn open_folder(dir: &std::path::Path) {
    let prog = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let _ = std::process::Command::new(prog).arg(dir).spawn();
}

/// EXP6: a partially readable destination can have both known files and
/// a warning. Never hide the files that will be removed in that case.
fn review_warnings(programs: usize, check_gap: bool, existing: usize, earlier: &[engine::overflow::Earlier]) -> String {
    let mut warnings = vec![];
    if programs == 0 {
        warnings.push("Nothing to export. Export can still remove this job’s earlier programs.".to_string());
    }
    if !check_gap {
        warnings.push("Minimum part spacing was not checked.".into());
    }
    if existing > 0 && programs > 0 {
        warnings.push("Export replaces matching files in the output folder.".into());
    }
    let remove = earlier.iter().map(|e| e.files.len()).sum::<usize>();
    if remove > 0 {
        warnings.push(format!("Export removes {} from other machines to avoid cutting the same sheet twice.", design::count(remove, "earlier program file")));
    }
    let unread = earlier.iter().filter(|e| e.unread.is_some()).count();
    if unread > 0 {
        warnings.push(format!("Check {} below for earlier programs before anyone cuts.", design::count(unread, "unreadable folder")));
    }
    warnings.join("\n")
}

#[cfg(test)]
thread_local! {
    /// Where a test's nest report goes; None: the file window is cancelled.
    pub(crate) static NEST_REPORT_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// What the nest report button does (NP1).
pub const NEST_REPORT_TIP: &str = "Save a PDF with a picture of each nested sheet, its size, material and thickness, how many times it is cut, and its part numbers and quantities";

/// The Export CNC tooltip: the machine format and destination.
pub fn export_tip(app: &App) -> String {
    let n = app.result.sheets.len();
    if n == 0 { return "Nest a sheet first to review and export its CNC program.".to_owned(); }
    let what = if app.blm.on { "BLM LC5 program sets" } else { "CNC programs" };
    let qty = app.sheets_summary();
    let cycles = if app.sheets_cut() == n { "" } else { "\nRepeated sheets run the same program again." };
    format!("Review {qty} before exporting {what} and a parts report.{cycles}\n{}\nChange the destination in Settings → Machines or Folders.", app.export_dir().display())
}

fn main() -> eframe::Result {
    #[cfg(feature = "ui-checks")]
    if std::env::args().nth(1).as_deref() == Some("--ui-compare") {
        return ui_checks::compare();
    }
    // UP2: the installer's hook runs before anything else (Windows only).
    updates::startup_hook();
    std::panic::set_hook(Box::new(|info| eprintln!("panic: {info}")));
    // `nestpro <operation> …` and `nestpro mcp`: the command line and the MCP
    // server for agents and scripts, without opening the window.
    let argv: Vec<String> = std::env::args().collect();
    if cli::is_cli(&argv) {
        std::process::exit(cli::main(argv));
    }
    // Letting the graphics layer pick among every backend at once closes the
    // window silently on some Windows PCs; one explicit backend is reliable.
    #[cfg(windows)]
    if std::env::var_os("WGPU_BACKEND").is_none() {
        // SAFETY: called at start-up before any other thread exists.
        unsafe { std::env::set_var("WGPU_BACKEND", "dx12") };
    }
    let args: Vec<String> = std::env::args().collect();
    let shot = args.iter().position(|a| a == "--screenshot").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    // FB7, FB8: an error that closes the window is remembered in this PC's
    // settings folder, so the next start can offer to send a note about it.
    // Screenshot runs never write it.
    if shot.is_none() {
        let dir = feedbackui::pc_dir();
        std::panic::set_hook(Box::new(move |info| {
            eprintln!("panic: {info}");
            if engine::feedback::closes_window() {
                let (message, place) = engine::feedback::panic_message(info);
                let when = shared::Clock::pc().now();
                engine::feedback::record_crash(&dir, &engine::feedback::Crash { when, version: updates::VERSION.into(), message, place });
            }
        }));
    }
    // SH9: a PC with no settings yet starts at the first-run screen. Looked
    // at before anything could save them; never in a screenshot run, nor
    // with a Library folder given on the command line.
    let first_run = shot.is_none() && library_dir_arg().is_none() && startup::first_run(&settings::AppSettings::file(), &library::default_dir());
    let want_dark = args.iter().any(|a| a == "--dark");
    let want_light = args.iter().any(|a| a == "--light");
    let want_part = args.iter().any(|a| a == "--part");
    // --part-tab=machining|view|simulation|notes|utilities|technology (screenshots).
    let part_tab = args.iter().find_map(|a| a.strip_prefix("--part-tab=").map(|s| s.to_string()));
    let (icon, _icon_file) = iconfile::window_icon();
    // Like the original's start-up (rules SU3, SU4): the first
    // plain word may name a file to open, and the window opens maximized
    // (SW_SHOWMAXIMIZED) — except for screenshots, which need a fixed size.
    // "/hide" isn't followed: a hidden window could never be reached here.
    let first = startup::first_word(&args);
    let start_file = startup::start_file(first, jobfile::EXT);
    let maximized = shot.is_none() && first != Some(startup::HIDE_SWITCH) && startup::show_state(first) == startup::SW_SHOWMAXIMIZED;
    let extra_large_shot = shot.is_some() && args.iter().any(|a| a == "--extra-large");
    let size = if extra_large_shot { [900.0, 600.0] } else if shot.is_some() && args.iter().any(|a| a == "--narrow") {
        [900.0, 680.0]
    } else { [1440.0, 880.0] };
    #[cfg(feature = "ui-checks")]
    let hidpi = shot.is_some() && args.iter().any(|a| a == "--ui-2x");
    #[cfg(feature = "ui-checks")]
    let size = if hidpi { [1920.0, 1200.0] } else { size };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(size)
            .with_clamp_size_to_monitor_size(shot.is_none())
            .with_min_inner_size([900.0, 600.0])
            .with_maximized(maximized)
            .with_title("Hekate — Nesting and Machining")
            // Keep the existing settings location across the display name change.
            .with_app_id("Sheet Nesting")
            .with_icon(std::sync::Arc::new(egui::IconData { rgba: icon.rgba, width: icon.width, height: icon.height })),
        ..Default::default()
    };
    // Use the same start-up, demo fixtures and input paths for native and
    // headless checks. Only the host of the egui context is different.
    let create = {
        let args = args.clone();
        move |ctx: &egui::Context| {
            // The command line's --name=value and --name switches.
            let arg = |name: &str| std::env::args().find_map(|a| a.strip_prefix(name).map(str::to_string));
            let flag = |name: &str| std::env::args().any(|a| a == name);
            // Start in the mode asked for on the command line, otherwise follow
            // the computer's own light/dark setting (light if unknown).
            let dark = if want_dark {
                true
            } else if want_light || shot.is_some() {
                false
            } else {
                ctx.system_theme() == Some(egui::Theme::Dark)
            };
            theme::install_fonts(ctx);
            let load_layout = shot.is_none();
            let mut app = App::new(shot);
            theme::apply(ctx, dark, app.cfg.accents[dark as usize]);
            if extra_large_shot {
                ctx.set_zoom_factor(settings::UI_ZOOM_XLARGE);
            }
            app.ribbon_collapsed = app.shot.is_some() && flag("--hide-ribbon");
            app.review_shot = app.shot.is_some() && flag("--ui-review");
            if app.review_shot {
                app.clock = shared::Clock::at(1_794_216_000);
                app.cam_changed = app.cam_changed.map(|_| app.clock.now());
                ctx.all_styles_mut(|style| style.visuals.text_cursor.blink = false);
            }
            if app.shot.is_some() && let Some(group) = arg("--ribbon-group=") {
                ui_parts::show_group_for_shot(ctx, &group);
            }
            // SH9: until the first-run screen is answered, nothing saves this
            // PC's settings: a person who closes the program first gets the
            // screen again.
            app.cfg.setup_pending = first_run;
            // No mode asked for: keep following Windows, like the original's
            // default style (rule V5).
            app.follow_system = !want_dark && !want_light && load_layout;
            // Without the example jobs: one empty job (not for screenshots).
            if load_layout && !app.cfg.examples {
                let spec = app.spec.clone();
                app.jobs = vec![Job::new(String::new(), "New job".into(), vec![], spec, nest::NestResult::default())];
                app.cur_job = 0;
                app.job_name = "New job".into();
                app.parts.clear();
                app.result = nest::NestResult::default();
                app.sel_part = None;
                app.cur_sheet = 0;
                app.cut_lines.clear();
                app.refresh();
                // Not what nesting the examples said.
                app.status.clear();
            }
            // S6: the Library this PC works in is settled first (a trial
            // the shop moved on from ends here), then the active job is
            // reopened from it (rule AJ2: no record = no active job).
            if load_layout {
                app.screen = Screen::Jobs;
                app.open_at_start();
            }
            // SH17: a new PC starts in the set-up; SH20: one left unfinished
            // goes on where it was.
            if first_run {
                app.wizard = Some(setupui::Wizard::default());
                app.cfg.setup_open = true;
            } else if load_layout && app.cfg.setup_open && library_dir_arg().is_none() {
                app.wizard = Some(app.resume_setup());
            }
            // LIB-2: settings there but unreadable: said, and never saved over.
            if let Some(why) = &app.cfg.unreadable {
                app.status = why.clone();
            }
            // --first-run[=join] (screenshots): the first-run screen (SH9).
            if let Some(what) = std::env::args().find_map(|a| if a == "--first-run" { Some(String::new()) } else { a.strip_prefix("--first-run=").map(str::to_string) }) {
                app.demo_first_run(&what);
            }
            // SH4: this PC records itself in its shop when the program opens,
            // in the background (a share can be slow to answer); a failure is
            // kept and shown on Settings → Shop. Never in a screenshot run,
            // which works on made-up PCs.
            if !app.shot_mode_now() {
                app.add_this_pc(false);
                // BK2: the day's backup, if no PC has taken it yet today.
                app.start_backup(crate::backup::Why::Daily);
            }
            // UP11: a PC of its own checks for releases (a screenshot only
            // with a made-up list, --fake-releases=<file>).
            let fake = std::env::args().find_map(|a| a.strip_prefix("--fake-releases=").map(PathBuf::from)).or_else(|| std::env::var_os("NESTPRO_FAKE_RELEASES").map(PathBuf::from));
            let chosen = fake.is_some() && std::env::args().any(|a| a == "--update-chosen");
            app.start_update_checks(fake);
            // --update-chosen / --whats-new (screenshots, with --fake-releases):
            // Update when I close pressed, or What's new open, once the check
            // has answered.
            app.setui.upd.demo = (chosen, std::env::args().any(|a| a == "--whats-new"));
            // Saved preferences (Settings → General / Appearance).
            app.warn_tech = app.cfg.warn_tech;
            app.dv.show_unbuilt = app.cfg.show_unbuilt;
            if !want_dark && !want_light && load_layout {
                match app.cfg.theme.as_str() {
                    "light" | "dark" => {
                        app.follow_system = false;
                        let dark = app.cfg.theme == "dark";
                        theme::apply(ctx, dark, app.cfg.accents[dark as usize]);
                    }
                    _ => app.follow_system = true,
                }
            }
            app.options_open |= std::env::args().any(|a| a == "--options");
            // FB7: the crash this PC remembers from last time; screenshots
            // never read this PC's own (--crash-note shows a made-up one).
            if app.shot.is_none() {
                app.feedback.crash_card = engine::feedback::last_crash(&feedbackui::pc_dir());
            }
            if std::env::args().any(|a| a == "--crash-note") {
                app.demo_crash_note();
            }
            // --machine-gas=<number>:<name>: the active machine saved with
            // that gas number and name, as settings from before the gas was
            // a pick may hold (screenshots of GS17's flag). Only with
            // --screenshot, which never saves the settings: launched by hand
            // it's ignored, so the real machine's gas is never overwritten.
            let machine_gas = app.shot.as_ref().and_then(|_| std::env::args().find_map(|a| a.strip_prefix("--machine-gas=").and_then(|v| v.split_once(':').map(|(n, s)| (n.parse::<u32>().ok(), s.to_string())))));
            if let Some((n, name)) = machine_gas {
                if let (Some(n), Some(m)) = (n, app.cfg.machines.get_mut(app.cfg.active_machine)) {
                    m.gas_id = n;
                    m.gas_name = name;
                    app.apply_settings(true);
                }
            }
            if let Some(s) = std::env::args().find_map(|a| a.strip_prefix("--settings=").map(str::to_string)) {
                use settings_ui::Section::*;
                let sec = match s.as_str() {
                    "shop" | "shop-admin" => Shop,
                    "appearance" => Appearance,
                    "shortcuts" => Shortcuts,
                    "about" => About,
                    "connections" => Connections,
                    "machines" | "machines-order" | "machines-qualities" | "machines-sizes" | "machines-switches" | "machines-own-switches" => Machines,
                    "posts" => Posts,
                    "materials" => Materials,
                    "erp" | "integrations" => Integrations,
                    "agents" | "agents-test" => Agents,
                    "folders" => Folders,
                    "nesting" => Nesting,
                    _ => General,
                };
                app.open_settings(sec);
                if app.shot.is_some() {
                    app.setui.jump = std::env::args().find_map(|a| a.strip_prefix("--settings-jump=").map(|v| v.replace('_', " ")));
                    app.setui.filter = arg("--settings-find=").unwrap_or_default();
                    app.setui.switch_filter = arg("--post-find=").unwrap_or_default();
                    app.setui.switches_changed = flag("--post-changed");
                    app.setui.materials_filter = arg("--material-find=").unwrap_or_default();
                }
                // Screenshots of a machine's cut order scroll down to it.
                app.setui.show_order = s == "machines-order";
                app.setui.show_qualities = s == "machines-qualities";
                app.setui.show_sizes = s == "machines-sizes";
                app.setui.show_switches = s == "machines-switches" || s == "machines-own-switches";
                app.setui.show_own_switches = s == "machines-own-switches";
                // Screenshots of the Agents page with Test the connection pressed.
                if s == "agents-test" {
                    app.setui.agents.start_check();
                }
                // Screenshots of Settings → Materials with a material picked.
                if let Some(n) = std::env::args().find_map(|a| a.strip_prefix("--settings-material=").map(str::to_string)) {
                    // The page lists the materials in the list's order.
                    app.setui.mat_sel = engine::material::current().materials.iter().position(|m| m.name == n);
                }
            }
            // Load the saved "ExpertLayout" (the original does this at start, D6).
            if load_layout {
                if let Some(d) = dock::Dock::load() {
                    app.dock = d;
                }
            }
            if want_part {
                if let Some(i) = app.parts.iter().position(|p| p.name == "Square hole") {
                    app.open_part(i);
                    // Show a picked element: the first line of the outer contour.
                    let el = nest::elements_of(&app.parts[i].geometry());
                    if let Some(k) = el.iter().position(|e| e.contour == app.parts[i].geometry().holes.len()) {
                        app.elem_part = Some(i);
                        app.sel_elems = vec![k];
                    }
                }
            }
            // --shred=grid|cross (screenshots): Auto shred on the opened part (HD2).
            if let Some(pattern) = arg("--shred=").and_then(|v| nest::ShredPattern::from_key(&v))
                && let Some(i) = app.shown_part()
            {
                let holes = engine::cut_holes(&app.parts[i]);
                engine::TechEdit::AutoShred(nest::Shred { pattern, ..Default::default() }).apply(&mut app.parts[i].tech, holes);
                app.refresh();
            }
            if let Some(t) = &part_tab {
                app.tab = match t.as_str() {
                    "technology" => Tab::Technology,
                    "machining" => Tab::Machining,
                    "view" => Tab::View,
                    "simulation" => {
                        app.dv.sim = Some(0.0);
                        Tab::Simulation
                    }
                    "notes" => Tab::Notes,
                    "utilities" => {
                        app.dv.show_unbuilt = true;
                        Tab::Utilities
                    }
                    "missing" => {
                        app.dv.show_missing = true;
                        Tab::Home
                    }
                    _ => Tab::Home,
                };
            }
            // --plain-colours: the part screen without Classic colours (part filled).
            if std::env::args().any(|a| a == "--plain-colours") {
                app.dv.lantek_colors = false;
            }
            // --smooth-window: the part screen's Smooth window open (SM21).
            if std::env::args().any(|a| a == "--smooth-window") {
                app.dv.smooth = Some(app.cfg.smooth.command);
            }
            // --resize=<mm>: the part's first hole picked and the Resize window
            // open with that change in size (FO9).
            if let Some(by) = args.iter().find_map(|a| a.strip_prefix("--resize=").and_then(|v| v.parse::<f64>().ok())) {
                app.sel_elems = vec![0];
                app.dv.resize = Some(resizeui::ResizeBox { by: by / 2.0, same: true });
            }
            app.apply_settings(true);
            // --part-sim-at=<share>: the part's simulation that far through its program.
            if let Some(f) = args.iter().find_map(|a| a.strip_prefix("--part-sim-at=").and_then(|v| v.parse::<f64>().ok())) {
                let total: f64 = app.part_sim_ops().0.iter().map(|o| o.secs).sum();
                app.dv.sim = Some(total * f.clamp(0.0, 1.0));
                app.dv.sim_follow = true;
            }
            // --part-cleared: the part after Clear machining, its cut contours
            // in the plain colour (CS8).
            if args.iter().any(|a| a == "--part-cleared") {
                app.dv.machining = false;
            }
            // --part-zoom=<z>: the part view zoomed in (with --part-sim-at, on the head).
            if let Some(z) = args.iter().find_map(|a| a.strip_prefix("--part-zoom=").and_then(|v| v.parse::<f64>().ok())) {
                app.part_view = app.part_view.rel(Some(z), None);
            }
            // The database's jobs at start-up (Settings → General).
            if load_layout && app.cfg.auto_db && app.db_ready() {
                app.db_open_now();
            }
            // --export: write the programs at start (checks the BLM set).
            if std::env::args().any(|a| a == "--export") {
                app.export();
            }
            if flag("--verify") {
                app.tab = Tab::Machining;
                app.nverify.all_sheets = true;
                app.verify_nest();
            }
            if let Some(p) = arg("--save-job=").map(PathBuf::from) {
                app.save_job_to(&p);
            }
            if let Some(p) = arg("--open-job=").map(PathBuf::from) {
                app.open_job_file(&p);
                // With --part, the opened job's first part in the Drawing module.
                if want_part {
                    app.open_part(0);
                    // Its tab and simulation point, set above for the demo
                    // part, again for this one (--part-tab=technology|simulation,
                    // --part-sim-at=<share>).
                    match part_tab.as_deref() {
                        Some("technology") => app.tab = Tab::Technology,
                        Some("simulation") => {
                            let total: f64 = app.part_sim_ops().0.iter().map(|o| o.secs).sum();
                            let f = arg("--part-sim-at=").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                            app.dv.sim = Some(total * f.clamp(0.0, 1.0));
                            app.dv.sim_follow = true;
                            app.tab = Tab::Simulation;
                        }
                        _ => {}
                    }
                }
            }
            // Another program hands parts over the way it would to Expert: a Lantek
            // import XML (DXF Import / Parts Import schema).
            if let Some(p) = arg("--import-xml=").map(PathBuf::from) {
                app.import_xml(&p);
                app.screen = Screen::Jobs;
            }
            if let Some(p) = arg("--open-nest=").map(PathBuf::from) {
                app.open_nesting_file(&p);
            }
            // A file named on the command line (double-click), opened once the
            // window is up, as the original does with a ".NXP" (SU3).
            match &start_file {
                Some(startup::StartFile::Nesting(p)) => app.open_nesting_file(p),
                Some(startup::StartFile::Job(p)) => app.open_job_file(p),
                None => {}
            }
            // --library-dir=<folder> was set when the window was made
            // (`library_dir_arg`); --lib-save: screenshots of a filled library.
            if let Some(what) = std::env::args().find_map(|a| a.strip_prefix("--save-question=").map(str::to_string)) {
                app.demo_save_question(&what);
            }
            // --shop-demo[=none|unrecorded] (screenshots): a made-up shop and
            // its PCs in a temporary Library of its own (SH5);
            // --settings=shop-admin: with the admin PC question open (SH7).
            if let Some(what) = settings_ui::shop_demo_arg() {
                app.demo_shop(&what);
                // --rollout-demo=warning|ready|trial|trial-stop|rollback|rollback-refused
                // (with --fake-releases): updates in that shop (UP16, UP20,
                // UP21, UP23, UP24; trial-stop: Stop trying refused while a
                // job from the trial is open, S3).
                if let Some(w) = std::env::args().find_map(|a| a.strip_prefix("--rollout-demo=").map(str::to_string)) {
                    app.demo_rollout(&w);
                }
            }
            // --in-use=note|ask|warning|taken (screenshots, with --library-dir=
            // a new, empty folder): jobs in use on made-up PCs (CU8–CU10).
            if let Some(what) = std::env::args().find_map(|a| a.strip_prefix("--in-use=").map(str::to_string)) {
                app.demo_in_use(&what);
            }
            // --reload-note (screenshots, with --library-dir= a new, empty
            // folder): an open library job another PC saved reloads by
            // itself, with its note (LB15).
            // --reload-note=ask: it has unsaved changes here, so it asks.
            // --workspace=tube (screenshots): Tube cutting with made-up tube
            // parts in the open job (APP-37, TUB-4).
            if std::env::args().any(|a| a == "--workspace=tube") {
                app.demo_tubes();
                if app.shot.is_some() {
                    if flag("--tube-clean") {
                        // Leave out the example with overlapping features for a valid review.
                        if let Some(job) = app.jobs.get_mut(app.cur_job) { job.tube_parts.truncate(2); }
                    }
                    if let Some(kind) = ["hole", "slot", "rectangle"].into_iter().find(|k| arg("--tube-add=").as_deref() == Some(*k)) {
                        app.open_add(kind);
                    }
                    app.tube.adding_part = flag("--tube-new");
                    match arg("--tube-panel=").as_deref() {
                        Some("details") => app.tube.panel = tubeui::TubePanel::Details,
                        Some("unrolled") => app.tube.panel = tubeui::TubePanel::Unrolled,
                        Some("solid") => app.tube.strip = false,
                        _ => {}
                    }
                }
            }
            // --feedback (screenshots): the Feedback window open (FB1).
            if std::env::args().any(|a| a == "--feedback") {
                app.demo_feedback();
            }
            if let Some(a) = std::env::args().find(|a| a == "--reload-note" || a == "--reload-note=ask") {
                app.demo_reload_note(a.ends_with("=ask"));
            }
            // --closing-restore (screenshots): the window closed while a
            // restore runs: it waits, saying so (S2). The made-up restore
            // never ends; the screenshot ends the program.
            if std::env::args().any(|a| a == "--closing-restore") {
                std::mem::forget(app.handoff.begin(updates::Work::Restore));
                app.quit_wait = Some(updates::Work::Restore);
            }
            // --restore-note (screenshots, with --library-dir= a new, empty
            // folder): another PC restored the shop; this one is told (BK13).
            if std::env::args().any(|a| a == "--restore-note") {
                app.demo_restore_note();
            }
            // --unknown-material (screenshots, with --library-dir= a new,
            // empty folder): a job whose material isn't in the list (MA30).
            if std::env::args().any(|a| a == "--unknown-material") {
                app.demo_unknown_material();
            }
            // --erp-demo (screenshots, with --jobs): a made-up Fulcrum work
            // order cut from two materials opened as jobs (F35, JX21).
            // --erp-demo-tree: the same, with the window closed (the Job Explorer).
            if std::env::args().any(|a| a == "--erp-demo" || a == "--erp-demo-tree") {
                app.demo_erp_two_materials();
                app.erp.open = !std::env::args().any(|a| a == "--erp-demo-tree");
            }
            // --refresh-minutes=N (screenshots): the auto-refresh setting (JX8).
            if let Some(m) = std::env::args().find_map(|a| a.strip_prefix("--refresh-minutes=").and_then(|v| v.parse::<i64>().ok())) {
                app.cfg.refresh_minutes = engine::refresh::period(m);
            }
            // --lib-tree-open: every Library folder opened out, and the Job
            // Explorer the whole height (screenshots).
            if std::env::args().any(|a| a == "--lib-tree-open") {
                app.libui.reveal_all = true;
                app.libui.loaded = false;
                app.dock.close(Screen::Jobs, dock::PaneId::JobSummary);
            }
            // --library-pick=<folder> (screenshots): that folder picked in
            // Settings → Folders, asking first when it holds no Library (LB12).
            if let Some(d) = std::env::args().find_map(|a| a.strip_prefix("--library-pick=").map(str::to_string)) {
                app.pick_library_folder(d);
            }
            if std::env::args().any(|a| a == "--lib-save") {
                app.save_job_to_library();
                app.add_products_to_library();
            }
            // --lib-save-job: the open job only, its save message left in the
            // status line (screenshots of what a save says, SV10).
            if std::env::args().any(|a| a == "--lib-save-job") {
                app.save_job_to_library();
            }
            if app.shot.is_some() && flag("--part-library") {
                if flag("--part-compare") && flag("--lib-save") {app.repeat_demo();}
                app.open_repeat_library(flag("--part-compare"));
            }
            if flag("--library") {
                app.screen = Screen::Jobs;
                app.libui.open = true;
                if app.shot.is_some() && let Some(q) = arg("--library-search=") {
                    app.libui.search = q;
                }
                // --library-products: on its products tab.
                if std::env::args().any(|a| a == "--library-products") {
                    app.libui.tab = 1;
                }
            }
            // --import=<folder> [--import-pick=<file name>]: the Import drawings
            // window there, with that file picked and previewed (screenshots).
            if let Some(d) = std::env::args().find_map(|a| a.strip_prefix("--import=").map(PathBuf::from)).filter(|d| !d.is_file()) {
                app.importui.sync = true;
                app.importui.show(std::slice::from_ref(&d));
                if let Some(f) = std::env::args().find_map(|a| a.strip_prefix("--import-pick=").map(|n| d.join(n))) {
                    app.importui.focus = Some(f.clone());
                    app.importui.picked.insert(f);
                }
                // --import-panel (screenshots): the preview's cut technology panel
                // (IM11). --import-layer=<layer>=<cut|mark|ignore> sets a layer row
                // and --import-paint="7=mark; 1=leave-out" paints contours, both
                // through the panel's own functions; --import-row=<state> chooses a row.
                // --import-measure=<distance|angle|radius>:x,y;… (screenshots).
                if let Some(m) = std::env::args().find_map(|a| a.strip_prefix("--import-measure=").map(String::from)) {
                    crate::measureui::pin_for_screenshot(&mut app.importui.meas, &m);
                }
                if std::env::args().any(|a| a == "--import-panel") {
                    app.importui.panel.open = true;
                    let (cfg, spec) = (app.cfg.clone(), app.spec.clone());
                    app.importui.want_preview(&cfg, &spec, &egui::Context::default());
                    let state = |w: &str| dxf::ContourState::ALL.into_iter().find(|s| s.key() == w.trim());
                    let row = |st: dxf::ContourState| match st {
                        dxf::ContourState::Cut => cutpanel::Row::Cut(None),
                        dxf::ContourState::Mark => cutpanel::Row::Mark,
                        dxf::ContourState::NoCut => cutpanel::Row::NoCut,
                        dxf::ContourState::BendLine => cutpanel::Row::BendLine,
                        dxf::ContourState::LeaveOut => cutpanel::Row::LeaveOut,
                    };
                    for a in std::env::args().filter_map(|a| a.strip_prefix("--import-layer=").map(str::to_string)) {
                        if let Some((l, r)) = a.rsplit_once('=') {
                            let role = dxf::LayerRole::ALL.into_iter().find(|x| x.label().eq_ignore_ascii_case(r) || (r == "ignore" && *x == dxf::LayerRole::Ignore));
                            if let Some(role) = role {
                                app.preview_set_layer(l, role);
                            }
                        }
                    }
                    if let Some(p) = std::env::args().find_map(|a| a.strip_prefix("--import-paint=").map(str::to_string)) {
                        for (k, st) in p.split(';').filter_map(|c| c.split_once('=')).filter_map(|(k, w)| Some((k.trim().parse::<usize>().ok()?.checked_sub(1)?, state(w)?))) {
                            app.preview_paint(&[k], row(st), false);
                        }
                    }
                    app.importui.panel.row = std::env::args().find_map(|a| a.strip_prefix("--import-row=").and_then(state)).map(row);
                }
            }
            // --nest-stock: nest again from the library's sheet stock;
            // --stock: show the Sheet stock window (screenshots).
            if std::env::args().any(|a| a == "--nest-stock") {
                app.run_nesting();
                app.anim_pending = false;
            }
            // --units=inch: lengths in inches (screenshots; --select is applied in `ui`).
            if std::env::args().any(|a| a == "--units=inch") {
                app.cfg.nesting.units = units::LenUnit::Inch;
            }
            // --remnant-mark: the automatic mark on remnants on (screenshots).
            if std::env::args().any(|a| a == "--remnant-mark") {
                app.cfg.stock.mark = remmark::MarkSettings { on: true, text: "#300 #301x#302".into(), height: 18.0, ..Default::default() };
            }
            // --remline=<code>: the automatic remnant line in that shape (screenshots).
            if let Some(c) = std::env::args().find_map(|a| a.strip_prefix("--remline=").and_then(|v| v.parse::<u8>().ok())) {
                if let Some(s) = remline::LineShape::ALL.into_iter().find(|s| s.code() == c) {
                    app.tab = Tab::Sheet;
                    app.cur_sheet = app.result.sheets.len().saturating_sub(1);
                    app.cfg.stock.line.shape = s;
                    app.cut_lines.clear();
                    app.auto_remnant_edge();
                }
            }
            // --drops (screenshots): standard drops on with made-up sizes, the
            // leftover cut off and the Drop layouts window open.
            if std::env::args().any(|a| a == "--drops") {
                // SD3: allow enough room on the example sheet to compare
                // several standard drop layouts as well as the no-fit case.
                if app.shot.is_some() && flag("--drops-wide") {
                    app.spec.w = 3657.6;
                    app.spec.h = 1828.8;
                    app.run_nesting();
                    app.anim_pending = false;
                }
                app.tab = Tab::Sheet;
                app.cur_sheet = app.result.sheets.len().saturating_sub(1);
                app.cfg.stock.drops = engine::drops::DropSettings { on: true, sizes: vec![[1828.8, 1219.2], [1219.2, 1219.2], [1219.2, 609.6], [609.6, 609.6]], keep_odd: false };
                if !std::env::args().any(|a| a.starts_with("--remline=")) {
                    app.cfg.stock.line.shape = remline::LineShape::VerticalStrip;
                }
                app.cut_lines.clear();
                app.auto_remnant_edge();
                app.dropsui.open = true;
                // --drops-layout=N: that layout cut, the window closed.
                if let Some(n) = std::env::args().find_map(|a| a.strip_prefix("--drops-layout=").and_then(|v| v.parse::<usize>().ok())) {
                    let sheet = app.result.sheets.get(app.cur_sheet).cloned().unwrap_or_default();
                    let st = app.cfg.stock.clone();
                    if let Some(l) = engine::drops::layouts(&app.parts, &sheet, &app.result.format(app.cur_sheet, &app.spec), &app.cur_spec(), &st.line, &st.drops.sizes, st.min_remnant_m2).ok().and_then(|v| v.into_iter().nth(n.saturating_sub(1))) {
                        app.apply_drop_layout(&l);
                    }
                    app.dropsui.open = false;
                }
            }
            if app.shot.is_some() && flag("--name-remnants") {
                app.cfg.stock.prompt_remnant_ref = true;
                app.cfg.stock.keep_completed = true;
                app.ready_to_save(stockui::SaveTarget::Library { stage: None });
            }
            // Both stock demos use the review clock, including the sheet that
            // can be added on its own to exercise the material filter.
            let review_date = app.review_shot.then(|| jobtree::civil_date(app.clock.now()));
            let demo_sheet = |reference: &str, material, thickness, length, width, qty| {
                let mut item = stock::Item::sheet(reference, material, thickness, length, width, qty);
                if let Some(date) = &review_date {
                    item.created.clone_from(date);
                }
                item
            };
            // --stock-demo (screenshots): two made-up sheets in the stock, the
            // smaller one picked, so the window shows a real choice.
            if std::env::args().any(|a| a == "--stock-demo") {
                let (m, t) = (app.spec.material, app.spec.thickness);
                let _ = stock::Stock::update(&app.library_at(), |s| {
                    s.add_sheet(demo_sheet("DEMO-S1", m, t, 2000.0, 1000.0, 5), true)?;
                    let mut r = demo_sheet("DEMO-R1", m, t, 1200.0, 1000.0, 1);
                    r.kind = stock::Kind::UserRemnant;
                    s.add_sheet(r, true)?;
                    // More made-up stock, so the material shelf and the cards
                    // have something to show: another size, an L-shaped
                    // remnant, another thickness and the other materials.
                    s.add_sheet(demo_sheet("DEMO-S2", m, t, 3048.0, 1219.2, 8), true)?;
                    let mut l = demo_sheet("DEMO-001-R1", m, t, 2032.0, 1067.0, 1);
                    l.kind = stock::Kind::NestRemnant;
                    l.origin = "3".into();
                    l.from_job = "DEMO-001".into();
                    l.outline = Some(stock::Outline { outer: vec![[0.0, 0.0], [2032.0, 0.0], [2032.0, 457.0], [1016.0, 457.0], [1016.0, 1067.0], [0.0, 1067.0]], holes: vec![] });
                    s.add_sheet(l, true)?;
                    s.add_sheet(demo_sheet("DEMO-S3", m, 5.0, 3657.6, 1524.0, 3), true)?;
                    s.add_sheet(demo_sheet("DEMO-SS2", (m + 1) % crate::engine::material::count(), 2.0, 2438.4, 1219.2, 4), true)?;
                    s.add_sheet(demo_sheet("DEMO-AL1", (m + 2) % crate::engine::material::count(), 3.0, 3048.0, 1524.0, 1), true)
                });
                app.stockui.sel = Some("DEMO-R1".into());
                if app.shot.is_some() && flag("--stock-review") {
                    app.stock_reload();
                    if let Some(shown) = app.stockui.stock.get("DEMO-R1").cloned() {
                        app.edit_inventory(shown, engine::stockflow::InventoryEdit::Remove);
                    }
                }
            }
            // --sheet-list (screenshots): the sheets the job has (JS11) — a
            // made-up remnant from --stock-demo, a count of one size and one
            // size as many as needed — then nested; --sheet-list-add: the Add
            // sheets window open too (JS1).
            if std::env::args().any(|a| a == "--sheet-list") {
                app.screen = Screen::Nesting;
                if let Some(it) = stock::Stock::load(&app.library_dir()).ok().and_then(|s| s.get("DEMO-R1").cloned()) {
                    let _ = app.add_job_sheet_line(crate::nest::ListSheet::stock(&it, Some(1)));
                }
                let _ = app.add_job_sheet_line(crate::nest::ListSheet::size(1219.2, 609.6, Some(12)));
                let _ = app.add_job_sheet_line(crate::nest::ListSheet::size(1524.0, 1219.2, None));
                if !app.parts.is_empty() {
                    app.run_nesting();
                }
                // --sheet-list-empty: one more sheet added after nesting, still empty (JS9).
                if std::env::args().any(|a| a == "--sheet-list-empty") {
                    let _ = app.add_job_sheets(crate::nest::ListSheet::size(1524.0, 1219.2, Some(1)));
                }
                if std::env::args().any(|a| a == "--sheet-list-add") {
                    app.open_sheet_list_add();
                    app.sheet_list_ui_pick_demo();
                    if std::env::args().any(|a| a == "--sheet-list-size") {
                        app.sheet_list_ui_size_demo();
                    }
                }
            }
            // --stock-other (screenshots): a made-up sheet of another material,
            // picked, so the window offers to switch the job to it (ST16).
            if std::env::args().any(|a| a == "--stock-other") {
                let (m, t) = ((app.spec.material + 1) % crate::engine::material::count(), app.spec.thickness);
                let _ = stock::Stock::update(&app.library_at(), |s| s.add_sheet(demo_sheet("DEMO-SS1", m, t, 1486.0, 724.0, 1), true));
                app.stockui.sel = Some("DEMO-SS1".into());
                app.stockui.shelf = Some(crate::stockui::Shelf::Thickness(m, t));
            }
            if std::env::args().any(|a| a == "--stock") {
                app.stockui.open = true;
                app.stockui.page = match arg("--stock-page=").as_deref() {
                    Some("drops") => stockui::StockPage::Drops,
                    Some("remnants") => stockui::StockPage::Remnants,
                    Some("line") => stockui::StockPage::Line,
                    _ if flag("--stock-options") => stockui::StockPage::Nesting,
                    _ => stockui::StockPage::Stock,
                };
                if app.shot.is_some() && let Some(filter) = arg("--stock-find=") {
                    app.stockui.find = filter;
                }
                // --stock-cards / --stock-new: the cards view, or the New sheet form open.
                app.stockui.cards = std::env::args().any(|a| a == "--stock-cards");
                if std::env::args().any(|a| a == "--stock-new") {
                    app.stockui.creating = true;
                    app.stockui.new_item.material = app.spec.material;
                    app.stockui.new_item.thickness = app.spec.thickness;
                    app.stockui.new_item.length = 3048.0;
                    app.stockui.new_item.width = 1219.2;
                    app.stockui.new_item.qty = 10;
                }
            }
            // --erp: the ERP window filled with made-up work (screenshots, no network).
            if std::env::args().any(|a| a == "--erp") {
                app.screen = Screen::Jobs;
                app.erp_demo();
                if flag("--erp-waiting") { app.erp.tab = erpui::ErpTab::Waiting; }
                if app.shot.is_some() && let Some(view) = arg("--erp-preview=") { app.preview_connector(&view); }
                // With --settings=erp the page is what is shown.
                app.erp.open = !std::env::args().any(|a| a == "--settings=erp");
            }
            if app.shot.is_some() && let Some(page) = arg("--db-preview=") {
                app.demo_database(&page);
            }
            if flag("--dbbrowse") {
                app.open_db_browser();
            }
            if flag("--post") {
                app.tab = Tab::Machining;
                app.open_settings(settings_ui::Section::Machines);
                app.show_program = true;
            }
            if app.shot.is_some() {
                app.show_program |= flag("--program-panel");
                if flag("--parts-list") { app.bottom = BottomTab::PartsList; }
                if let Some(query) = arg("--find-part=") { app.search = query; }
            }
            app.show_times |= flag("--times");
            // --cycles: the Sheet cycles window on the current sheet (screenshots).
            if flag("--cycles") {
                app.open_cycles(app.cur_sheet);
            }
            if flag("--db") {
                app.screen = Screen::Jobs;
                app.open_settings(settings_ui::Section::Connections);
            }
            if flag("--sim") {
                // Halfway through the first sheet's program, Simulation tab open.
                app.tab = Tab::Simulation;
                let mut s = sheetsim::SheetSim::default();
                if let Some(plan) = app.plans.first() {
                    let names: Vec<String> = app.result.sheets[0].iter().map(|p| app.parts[p.part].name.clone()).collect();
                    let total: f64 = sheetsim::ops(plan, &names).iter().map(|o| o.secs).sum();
                    s.t = total * 0.45;
                }
                app.ssim = Some(s);
            }
            // --machine=laser|plasma|oxyfuel|waterjet|laserpunch|punch (screenshots).
            if let Some(mk) = arg("--machine=").map(|s| s.to_lowercase()) {
                if let Some(k) = machine::MachineKind::ALL.into_iter().find(|k| k.label().to_lowercase().replace(['-', ' '], "").starts_with(mk.as_str())) {
                    app.spec.machine = k;
                    app.dv.std_shapes = true;
                    app.refresh();
                }
            }
            // --bevels (screenshots): a waterjet cutting beveled parts.
            if app.shot.is_some() && flag("--bevels") {
                app.demo_bevels();
            }
            // --sim3d[=iso|top|front|side]: the first sheet's run in 3D;
            // --sim-at=<share>, --sim-run=<speed> (playing),
            // --sim3d-across=<mm round the head>, --sim3d-glass,
            // --sim3d-flat (parts not lifted).
            if flag("--sim3d") || arg("--sim3d=").is_some() {
                let number = |name: &str| arg(name).and_then(|v| v.parse::<f64>().ok());
                app.demo_sim3d(&arg("--sim3d=").unwrap_or_default(), number("--sim-at=").unwrap_or(0.45), number("--sim3d-across="));
                app.sim3d.glass = flag("--sim3d-glass");
                app.sim3d.lift = !flag("--sim3d-flat");
                if let (Some(speed), Some(s)) = (number("--sim-run="), app.ssim.as_mut()) {
                    (s.running, s.speed) = (true, speed);
                }
            }
            if flag("--part-pan") {
                // Zoomed in and moved, as after scrolling and middle-dragging.
                app.part_view = view::ViewState::Rel { zoom: 2.4, pan: [-260.0, 140.0], at: None };
            }
            app.drag_test_on = flag("--drag-test");
            if flag("--edit-text") {
                if let Some(i) = app.shown_part() {
                    if app.parts[i].texts.len() > 1 {
                        app.edit_text_at(egui::Pos2::new(1150.0, 860.0), i, 1);
                    }
                }
            }
            if flag("--manual") && !app.result.sheets.is_empty() {
                // Pick contours is on the Machining tab, with Undo pick and Clear.
                app.tab = Tab::Machining;
                app.manual_mode = Some(manual::Pick::Contours);
                let picks: Vec<nest::P> = app.result.sheets[0].iter().take(3).map(|p| [p.x + p.w * 0.5, p.y]).collect();
                for (k, p) in picks.into_iter().enumerate() {
                    app.manual_reverse = k == 1;
                    app.manual_pick(p, 1.0);
                }
                app.manual_reverse = false;
            }
            // --pick-parts=3,1: click these copies on the demo sheet (MM10).
            if let (Some(ids), Some(sheet)) = (arg("--pick-parts="), app.result.sheets.get(app.cur_sheet)) {
                if let Ok(ids) = engine::arrange::parse_items_in_order(&ids, sheet.len()) {
                    app.tab = Tab::Machining;
                    app.manual_mode = Some(manual::Pick::Parts);
                    for i in ids {
                        app.manual_parts(&[i]);
                    }
                }
            }
            // --manual-sweep="x,y;x,y;…": a sweep across sheet 1's parts along that path, sheet mm (screenshots).
            if let (Some(path), false) = (arg("--manual-sweep="), app.result.sheets.is_empty()) {
                app.tab = Tab::Machining;
                app.manual_mode = Some(manual::Pick::Contours);
                app.manual_sweep_along(&xy_list(&path));
            }
            if flag("--ghost") {
                // A part picked in the Parts View, hovering near a free spot.
                if let Some(i) = app.parts.iter().position(|p| p.name == "Square") {
                    app.start_ghost(i, false);
                    if let (Some(c), Some(g)) = (app.ghost_free_spot(), app.ghost.as_mut()) {
                        g.at = Some([c.x + c.w / 2.0 + 6.0, c.y + c.h / 2.0 + 30.0]);
                    }
                }
            }
            if flag("--ghost-ring") {
                // A ring hovering by the pocket between two nested rings.
                if let Some(i) = app.parts.iter().position(|p| p.shape == Shape::Disc) {
                    // Lift the last ring off the sheet so there's a gap to drop it back into.
                    let lifted = app.result.sheets.first_mut().and_then(|s| s.iter().rposition(|p| p.part == i).map(|k| s.remove(k)));
                    app.refresh();
                    app.start_ghost(i, false);
                    let rings: Vec<(P, f64)> = app.result.sheets.first().map_or(vec![], |s| s.iter().filter_map(|o| nest::placed_circle(&app.parts, o)).collect());
                    let (lc, r) = nest::part_circle(&app.parts[i]).unwrap_or(([0.0, 0.0], 0.0));
                    let (fw, fh) = engine::footprint(&app.parts[i], 0);
                    let mut spot = None;
                    'find: for a in 0..rings.len() {
                        for b in a + 1..rings.len() {
                            for p in nest::pocket_points(rings[a].0, rings[a].1, rings[b].0, rings[b].1, r, app.spec.gap) {
                                let c = Placed { part: i, x: p[0] - lc[0], y: p[1] - lc[1], w: fw, h: fh, turns: 0, mirror: false, spin: Default::default() };
                                if app.ghost_ok(&c) {
                                    spot = Some(p);
                                    break 'find;
                                }
                            }
                        }
                    }
                    let spot = spot.or(lifted.map(|l| [l.x + lc[0], l.y + lc[1]]));
                    if let (Some(p), Some(g)) = (spot, app.ghost.as_mut()) {
                        g.at = Some([p[0] + 9.0, p[1] + 7.0]);
                    }
                }
            }
            if flag("--cutoff") {
                // A stepped remnant line hugging the parts, a free cut path, and
                // the straight-line tool half-drawn.
                app.tab = Tab::Sheet;
                app.exact_remnant_edge();
                let (w, h) = (app.cur_spec().w, app.cur_spec().h);
                let x = app.cut_list().first().map_or(w * 0.8, |l| l.pts.iter().map(|p| p[0]).fold(0.0, f64::max));
                let path = vec![[x + 60.0, h * 0.62], [w - 60.0, h * 0.62], [w - 60.0, h * 0.9]];
                app.add_cut_line(cutoff::CutLine { pts: path, kind: cutoff::CutKind::Free });
                app.sel_cut = Some(0);
                if std::env::args().any(|a| a == "--export") {
                    app.export();
                }
            }
            if args.iter().any(|a| a == "--overlap") {
                // Collision checking off and the second part pushed onto the
                // first: the red outlines and the badge (QR5, QR6).
                app.collision = false;
                if let Some(s) = app.result.sheets.first_mut().filter(|s| s.len() > 1) {
                    s[1].x = s[0].x + s[0].w * 0.5;
                    s[1].y = s[0].y + s[0].h * 0.3;
                }
                app.refresh();
            }
            // --window="x,y;x,y" (screenshots): a selection window on sheet 1
            // being dragged from the first corner to the second, sheet mm, with
            // the parts it would select highlighted (HM7, SW1, UX3).
            if let Some(w) = args.iter().find_map(|a| a.strip_prefix("--window=")) {
                let c = xy_list(w);
                if c.len() == 2 && !app.result.sheets.is_empty() {
                    app.window_sel = Some((c[0], c[1], false));
                }
            }
            if flag("--radial") {
                // The Part view's ring, or on the sheet the part ring with a
                // selection (--select=…) and the sheet ring without.
                let ring = if app.screen == Screen::Part {
                    radial::Ring::Part
                } else if args.iter().any(|a| a.starts_with("--select=")) {
                    radial::Ring::OnPart
                } else {
                    radial::Ring::Sheet
                };
                app.radial = Some(radial::Radial::new(egui::Pos2::new(1060.0, 640.0), ring));
            }
            if flag("--float-panel") {
                // Show a floating, a collapsed and a docked-right pane.
                let ws = app.screen;
                let first = dock::PaneId::for_screen(ws)[1];
                app.dock.apply_drop(ws, first, dock::Drop::Float(Pos2::new(1200.0, 300.0)));
                app.dock.toggle_auto_hide(dock::PaneId::for_screen(ws)[0]);
            }
            if flag("--tech") {
                app.tab = Tab::Technology;
                app.show_path = true;
                app.sheet_view = view::ViewState::Rel { zoom: 3.0, pan: [0.0, 0.0], at: None };
            }
            // --sheet-zoom=z (screenshots): the sheet at z times its fitted
            // size; --sheet-at=x,y centres it on that point of the sheet (mm).
            if let Some(z) = arg("--sheet-zoom=").and_then(|v| v.parse::<f64>().ok()) {
                app.sheet_view = app.sheet_view.rel(Some(z), None);
            }
            if let Some((x, y)) = arg("--sheet-at=").and_then(|v| v.split_once(',').and_then(|(x, y)| Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?)))) {
                app.sheet_view = app.sheet_view.centred([x, y]);
            }
            // --path (screenshots): the sheet's cut path, at the zoom it opens with.
            app.show_path |= std::env::args().any(|a| a == "--path");
            // --about-qualities (screenshots): "About cut qualities" starts open (CQ8).
            if std::env::args().any(|a| a == "--about-qualities") {
                cutpanel::ABOUT_OPEN.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            // --demo-qualities (screenshots): the active machine writes LC5
            // programs and the shop has named qualities 1, 2, 3 and 9 and said
            // what each is for (CQ7), as Settings → Machines keeps them.
            if std::env::args().any(|a| a == "--demo-qualities") {
                let k = app.cfg.active_machine.min(app.cfg.machines.len().saturating_sub(1));
                if let Some(m) = app.cfg.machines.get_mut(k) {
                    m.name = "Demo LC5".into();
                    m.output = settings::Output::BlmSiemens;
                    for (q, name, note) in [
                        (1, "Small holes", "Holes under about 10 mm that must come out round"),
                        (2, "Medium holes", "Slots and holes up to about 30 mm"),
                        (3, "Outsides", "Outlines and big cut-outs, fastest"),
                        (9, "Marking", "Etched part numbers and bend marks"),
                    ] {
                        m.qualities.names[q - 1] = name.into();
                        m.qualities.notes[q - 1] = note.into();
                    }
                    // And picks small holes at 1, medium ones at 2 on Auto (CQ9).
                    let rule = |r_from: f64, r_to: f64, q: usize| crate::qualities::SizeRule { r_from, r_to, quality: nest::CutQuality::new(q).unwrap_or(nest::CutQuality::FALLBACK), ..Default::default() };
                    m.sizes = vec![rule(0.0, 5.0, 1), rule(5.0, 15.0, 2)];
                }
                app.apply_settings(true);
            }
            // --cut-ranges (screenshots): Quality by size on the plate with holes,
            // its rows and each contour's quality (CQ1) by the machine's names
            // and colours (CQ4, CQ5): rows at qualities 1, 2 and 3; on a job
            // opened with --open-job, its first part.
            if std::env::args().any(|a| a == "--cut-ranges") {
                app.tab = Tab::Technology;
                app.sel_part = app.parts.iter().position(|p| p.name == "Square hole").or((!app.parts.is_empty()).then_some(0));
                app.tech_nest_all = Some(false);
                app.show_cut_ranges = true;
                if let Some(t) = app.sel_part.and_then(|i| app.parts[i].tech.as_mut()) {
                    for (k, (from, to)) in [(0.0, 5.0), (5.0, 50.0), (50.0, 150.0)].into_iter().enumerate() {
                        if let Some(q) = crate::nest::CutQuality::new(k + 1) {
                            t.cut_ranges[k] = crate::nest::CutRange { on: true, min_r: from, max_r: to, quality: q };
                        }
                    }
                }
            }
            // --joints=joint|count|features (screenshots): the Micro-joints window on that
            // tab for the plate with holes; --joint-type=gap|square|angled|corner
            // picks the part's joint type, --joint-rules sets demo size rules.
            if let Some(tab) = std::env::args().find_map(|a| a.strip_prefix("--joints=").map(|s| s.to_string())) {
                app.tab = Tab::Technology;
                app.sel_part = app.parts.iter().position(|p| p.name == "Square hole").or((!app.parts.is_empty()).then_some(0));
                app.tech_nest_all = Some(false);
                app.show_joint_sizes = true;
                app.joint_tab = match tab.as_str() { "features" => 2, "count" => 1, _ => 0 };
                app.auto_joints = crate::ct1::for_spec(&app.spec).joint_sizes;
                if std::env::args().any(|a| a == "--joint-rules") {
                    app.auto_joints = nest::AutoJoints { small: [50.0, 50.0], parts: [[0, 2], [-1, -1], [-1, -1]], holes: [[0, 0], [-1, -1], [-1, -1]], ..nest::AutoJoints::default() };
                }
                let jt = match std::env::args().find_map(|a| a.strip_prefix("--joint-type=").map(|s| s.to_string())).as_deref() {
                    Some("square") => nest::JointType::Leads,
                    Some("angled") => nest::JointType::LeadsInclined,
                    Some("corner") => nest::JointType::Corner,
                    _ => nest::JointType::Gap,
                };
                if let Some(i) = app.sel_part {
                    let mut t = app.parts[i].tech.unwrap_or_default();
                    t.joint_type = jt;
                    t.joint_every = 100.0;
                    if tab == "features" {
                        t.joint_features[0] = Some((0, nest::JointRule::Count(2)));
                    }
                    app.parts[i].tech = Some(t);
                }
            }
            // --paint-panel / --paint-contours (screenshots): the cut technology
            // panel on the first imported part with Slow (1) chosen and All the
            // same contours on; --paint-contours also paints, through the same
            // engine function as contour-tech, its bend lines Mark, its first
            // hole Leave out and every hole equal to its second Slow (1) (CS6,
            // CS7). Without --part the sheet shows the result. --paint-card=<row>
            // (cut, slow, mark, no-cut, bend-line, leave-out) shows a row's hover card.
            let paint_panel = std::env::args().any(|a| a == "--paint-panel" || a == "--paint-contours");
            if let Some(i) = (0..app.parts.len()).find(|&i| app.parts[i].shape == Shape::Custom).filter(|_| paint_panel) {
                use crate::cutpanel::Row;
                let slow = Row::Cut(nest::CutQuality::new(1));
                if std::env::args().any(|a| a == "--paint-contours") {
                    let list = engine::contours::list(&app.parts[i]);
                    let bends: Vec<usize> = (0..list.len()).filter(|&k| list[k].state == dxf::ContourState::BendLine).collect();
                    app.paint_contours(i, &bends, Row::Mark, false);
                    app.paint_contours(i, &[0], Row::LeaveOut, false);
                    app.paint_contours(i, &[1], slow, true);
                }
                app.cut_panel.open = true;
                app.cut_panel.same = true;
                app.cut_panel.row = Some(slow);
                app.cut_panel.card = std::env::args().find_map(|a| a.strip_prefix("--paint-card=").map(str::to_string)).and_then(|r| match r.as_str() {
                    "cut" => Some(Row::Cut(None)),
                    "slow" => Some(slow),
                    "mark" => Some(Row::Mark),
                    "no-cut" => Some(Row::NoCut),
                    "bend-line" => Some(Row::BendLine),
                    "leave-out" => Some(Row::LeaveOut),
                    _ => None,
                });
                if app.screen == Screen::Part {
                    app.open_part(i);
                    app.sel_part = Some(i);
                    app.tab = Tab::Technology;
                }
            }
            // --bevel-panel (screenshots): the job on a waterjet whose head
            // tilts, its first imported part with a bevel on its longest edge
            // and a countersink on its first hole and the ones like it, set
            // through the engine (BEV1), in the Part view with the panel open.
            if let Some(i) = (0..app.parts.len()).find(|&i| app.parts[i].shape == Shape::Custom).filter(|_| std::env::args().any(|a| a == "--bevel-panel")) {
                use engine::bevel::{apply, Pick, Wider};
                let k = app.cfg.active_machine;
                app.cfg.machines[k].output = settings::Output::Omax;
                app.cfg.machines[k].kind = machine::MachineKind::Waterjet;
                app.cfg.machines[k].head_tilt = engine::bevel::HEAD_LEAN;
                app.spec.machine = machine::MachineKind::Waterjet;
                app.spec.thickness = 10.0;
                app.apply_settings(true);
                let elems = nest::elements_of(&app.parts[i].geometry());
                let outside = app.parts[i].geometry().holes.len();
                let mut sides: Vec<usize> = (0..elems.len()).filter(|&e| elems[e].contour == outside).collect();
                sides.sort_by(|&a, &b| elems[b].length.total_cmp(&elems[a].length));
                for e in sides {
                    // Its longest edge that ends in corners.
                    let _ = apply(&mut app.parts[i], &Pick::Edges(vec![e]), 30.0, Wider::Top);
                    if engine::bevel::problems(&app.parts[i], &app.spec).is_empty() || std::env::args().any(|a| a == "--bevel-fault") {
                        break;
                    }
                    app.parts[i].bevels.clear();
                }
                let _ = apply(&mut app.parts[i], &Pick::Round { contours: vec![0], same: true }, 22.5, Wider::Top);
                app.refresh();
                app.bevel_panel.open = true;
                app.bevel_panel.picking = true;
                if app.screen == Screen::Part {
                    app.open_part(i);
                    app.sel_part = Some(i);
                    app.tab = Tab::Technology;
                } else {
                    // Only that part, nested with room for its bevels (BEV11).
                    app.parts = vec![app.parts[i].clone()];
                    app.parts[0].qty = 12;
                    app.sel_part = Some(0);
                    app.run_nesting();
                    app.show_path = true;
                }
            }
            // --lead-offer / --lead-same (screenshots): the Clip (a flange plate
            // with four equal corner holes) in the Part view with its first
            // hole's lead-in moved by hand through the engine (LE8): alone,
            // with Apply to them offered, or with All the same contours on, so
            // all four holes take it.
            let (lead_offer, lead_same) = (std::env::args().any(|a| a == "--lead-offer"), std::env::args().any(|a| a == "--lead-same"));
            if let Some(i) = app.parts.iter().position(|p| p.name == "Clip").filter(|_| lead_offer || lead_same) {
                app.open_part(i);
                app.lead_same = lead_same;
                let spec = app.spec.clone();
                if let Ok(m) = engine::set_lead_end(&mut app.parts, i, &spec, 0, engine::LeadEnd::In, Some(3.0), Some(40.0), lead_same) {
                    app.status = m;
                }
                if lead_offer {
                    app.lead_offer = Some((i, 0, engine::same_holes(&app.parts[i], 0).len()));
                }
                app.refresh();
            }
            // --sheet-tab (screenshots): the Sheet tab, e.g. its machine-table line.
            if std::env::args().any(|a| a == "--sheet-tab") {
                app.tab = Tab::Sheet;
            }
            // --material-open=<picker>[:<text>] (screenshots): a Material ▾
            // open (sheet_tab, new_sheet), with <text> typed in its find
            // box; --material-find=<text> types in the stock shelf's.
            if let Some(v) = std::env::args().find_map(|a| a.strip_prefix("--material-open=").map(str::to_string)) {
                let (salt, text) = v.split_once(':').unwrap_or((v.as_str(), ""));
                if app.shot.is_some() && salt == "sheet_tab" {
                    ui_parts::show_group_for_shot(ctx, "Material & machine");
                }
                crate::matpick::open_for_shot(ctx, salt, text);
            }
            if let Some(v) = std::env::args().find_map(|a| a.strip_prefix("--material-find=").map(str::to_string)) {
                crate::matpick::set_find_text(ctx, "shelf", &v);
            }
            if flag("--jobs") {
                app.screen = Screen::Jobs;
                if app.shot.is_some() && let Some(view) = arg("--job-sheets=") {
                    app.jobs_pick_sheet = true;
                    app.sheet_tab = if view == "list" { SheetTab::List } else { SheetTab::View };
                }
            }
            // Review an opened demo job with the same commands as the ribbon.
            if app.shot.is_some() && (arg("--open-job=").is_some() || flag("--workspace=tube")) && let Some(view) = arg("--tube-screen=") {
                app.workspace = Workspace::Tube;
                app.screen = Screen::Jobs;
                app.status.clear();
                let part = arg("--tube-part=").and_then(|s|s.parse::<usize>().ok()).and_then(|n|n.checked_sub(1))
                    .filter(|&k|k<app.tube_parts().len()).unwrap_or(0);
                if !app.tube_parts().is_empty() { app.pick_tube(part); }
                match view.as_str() {
                    "program-status" => {
                        app.demo_program_status(
                            arg("--tube-reviews=").as_deref(), arg("--tube-settings=").as_deref(), arg("--tube-grade="),
                            arg("--sheet-output=").map(std::path::PathBuf::from),
                        );
                    }
                    "part" => {
                        app.screen = Screen::Part3D;
                        if let Some(k) = arg("--tube-feature=").and_then(|s| s.parse::<usize>().ok()).and_then(|n| n.checked_sub(1)) {
                            app.tube.sel_feature = app.tube_parts().get(part).filter(|p| k < p.features.len()).map(|_| k);
                        }
                    }
                    "order" => {
                        app.screen = Screen::Part3D;
                        app.begin_tube_order(part);
                        if let Some(path)=arg("--tube-settings=") {
                            app.tube_order_settings(std::path::Path::new(&path),arg("--tube-grade=").unwrap_or_default());
                        }
                    }
                    "face" => {
                        app.screen = Screen::Part3D;
                        let k = arg("--tube-feature=").and_then(|s| s.parse::<usize>().ok()).and_then(|n| n.checked_sub(1)).unwrap_or(0);
                        if let Some(on) = app.tube_parts().get(part).and_then(|p| p.features.get(k)).map(|f| f.on) {
                            app.tube.sel_feature = Some(k);
                            app.look_at_wall(on);
                            app.tube.cam = on.wall_view();
                        }
                    }
                    "dxf" => {
                        app.screen = Screen::Part3D;
                        if let Some(file) = arg("--tube-dxf=") {
                            app.begin_tube_dxf(part, std::path::PathBuf::from(file));
                        }
                    }
                    "pattern" => {
                        app.screen = Screen::Part3D;
                        let k = arg("--tube-feature=").and_then(|s|s.parse::<usize>().ok()).and_then(|n|n.checked_sub(1)).unwrap_or(0);
                        app.begin_tube_pattern(part, k);
                    }
                    "stock-properties" | "stock-edges" => {
                        app.screen = Screen::Part3D;
                        app.tube_review = app.tube_parts().get(part).map(tubeoutput::Review::stock);
                        if view == "stock-edges" && let Some(tubeoutput::Review::Section(r, _, edge)) = &mut app.tube_review {
                            *edge = arg("--tube-edge=").and_then(|v| v.parse::<usize>().ok()).and_then(|n| n.checked_sub(1))
                                .filter(|&i| i < r.outline.edges().count())
                                .or_else(|| r.outline.edges().position(|e| e.arc.is_some_and(|a| a.sweep_deg < 0.)))
                                .or(Some(0));
                        }
                    }
                    "edit-part" | "copy-part" => {
                        app.screen = Screen::Part3D;
                        app.begin_tube_revision(part, view == "copy-part");
                    }
                    "pending" => app.screen = Screen::Bars,
                    "step" => {
                        if let Some(file) = arg("--tube-step=") {
                            app.tube_review = Some(tubeoutput::Review::open_step(std::path::Path::new(&file)));
                        }
                    }
                    "design" => {
                        if let Some(file) = arg("--tube-design=") {
                            app.tube_review = Some(tubeoutput::Review::open_design(std::path::Path::new(&file)));
                        }
                    }
                    "bar-check" => {
                        if let Some(file) = arg("--tube-bpx=") {
                            app.tube_review = Some(tubeoutput::Review::open_nest(std::path::Path::new(&file)));
                        }
                    }
                    "lt8-coverage" => {
                        if let Some(dir) = arg("--tube-folder=") {
                            app.tube_review = Some(tubeoutput::Review::open_coverage(std::path::Path::new(&dir)));
                        }
                    }
                    "lt8-target" => {
                        if let Some(file) = arg("--tube-settings=") {
                            app.tube_review = Some(tubeoutput::Review::open_target(std::path::Path::new(&file)));
                        }
                    }
                    "lt8-review" | "lt8-fresh" | "lt8-settings" | "lt8-checks" | "lt8-compare" | "lt8-design" | "lt8-stored" | "lt8-ends" | "lt8-offsets" | "lt8-path" | "lt8-trim-path" | "lt8-copy" | "lt8-head" => {
                        if let Some(file) = arg("--tube-bpf=") {
                            let mut review = tubeoutput::Review::open_lt8(std::path::Path::new(&file));
                            if let tubeoutput::Review::Lt8(r, selected, cursor, _) = &mut review {
                                if view == "lt8-design" { *selected = 10; }
                                if view == "lt8-stored" { *selected = 11; }
                                if view == "lt8-ends" { *selected = 13; }
                                if view == "lt8-fresh" { *selected = 15; }
                                if view == "lt8-head" {
                                    *selected = 16;
                                    cursor.head.profile = arg("--tube-head-profile=").unwrap_or_default();
                                    cursor.head.margin = arg("--tube-head-margin=").and_then(|s| s.parse().ok()).unwrap_or(0.);
                                    cursor.head.include_approaches = flag("--tube-head-approach");
                                    cursor.head.show_approaches = cursor.head.include_approaches;
                                    cursor.head.error = cursor.head.request().and_then(|q| r.programs.check_head(&q)).err();
                                }
                                if view == "lt8-settings" && r.programs.verification.calculated.is_some() { *selected = 14; }
                                if view == "lt8-offsets" && r.programs.verification.offsets.table { *selected = 12; }
                                if let Some(design) = arg("--tube-design=") {
                                    let _ = r.check_design(std::path::Path::new(&design));
                                }
                                if view == "lt8-checks" { *selected = 5; }
                                if view == "lt8-compare" { *selected = 8; }
                                if view == "lt8-path" { *selected = 6; }
                                if view == "lt8-trim-path" { *selected = 9; cursor.select_path(true); }
                                cursor.show_setup = std::env::args().any(|s| matches!(s.as_str(), "--tube-setup" | "--tube-approach"));
                                cursor.cut=arg("--tube-cut=").and_then(|s|s.parse::<usize>().ok()).unwrap_or(1).saturating_sub(1);
                                if view == "lt8-copy" { *selected = 7; }
                                cursor.point = arg("--tube-point=").and_then(|s|s.parse::<usize>().ok()).unwrap_or(1).saturating_sub(1);
                                if matches!(*selected,6|9) && let Some(n)=arg("--tube-event=").and_then(|s|s.parse::<usize>().ok()) {
                                    let trim=*selected==9;
                                    cursor.play(if trim{r.programs.stock_path()}else{&r.programs.trace},trim,1,Some(n));
                                }
                            }
                            app.tube_review = Some(review);
                        }
                    }
                    "sizes" | "edit-size" => {
                        if let Some(name) = arg("--tube-size=") {
                            app.demo_saved_size(&name, view == "edit-size");
                        } else {
                            app.open_tube(None);
                        }
                    }
                    "presets" => {
                        let panel = tubeoutput::presets::Manager::new(&app.library_dir(), arg("--tube-preset=").as_deref());
                        app.tube_review = Some(tubeoutput::Review::Presets(panel, engine::tubeplan::Target::Part(part)));
                    }
                    "lt8-study" | "lt8-study-package" | "lt8-study-bar" | "lt8-study-settings" | "lt8-study-ends" | "lt8-study-cam" | "lt8-study-path" | "lt8-study-trim-path" | "lt8-study-head" => {
                        if let Some(why) = engine::tubelt8::STUDY_HOLD {
                            app.tube_review = Some(tubeoutput::Review::Problem(why.into()));
                        } else if let Some(file) = arg("--tube-settings=") {
                            let target = if view == "lt8-study-bar" {
                                let bar = arg("--tube-bar=").and_then(|s|s.parse::<usize>().ok()).unwrap_or(1);
                                engine::tubeplan::Target::Bar(bar.saturating_sub(1))
                            } else { engine::tubeplan::Target::Part(part) };
                            let path = std::path::Path::new(&file);
                            app.tube_review = Some(if let Some(grade) = arg("--tube-grade=") {
                                tubeoutput::Review::study(engine::tubelt8::Profile::read(path, None).and_then(|mut p| {
                                    p.down_before = arg("--tube-down-before=").unwrap_or_default();
                                    p.check_cam = view == "lt8-study-cam";
                                    p.check_package = matches!(view.as_str(), "lt8-study-package" | "lt8-study-bar");
                                    engine::tubelt8::Review::make(&app.job_name, app.tube_parts(), app.bar_plan(), target, &p, &grade)
                                }))
                            } else {tubeoutput::Review::open_study(path, target)});
                            if view == "lt8-study-settings" && let Some(tubeoutput::Review::Study(_,_,selected,_))=&mut app.tube_review {
                                *selected = 14;
                            }
                            if view == "lt8-study-ends" && let Some(tubeoutput::Review::Study(_,_,selected,_))=&mut app.tube_review {
                                *selected = 13;
                            }
                            if view == "lt8-study-head" && let Some(tubeoutput::Review::Study(r, _, selected, cursor)) = &mut app.tube_review {
                                *selected = 16;
                                cursor.head.profile = arg("--tube-head-profile=").unwrap_or_default();
                                cursor.head.margin = arg("--tube-head-margin=").and_then(|s| s.parse().ok()).unwrap_or(0.);
                                cursor.head.include_approaches = flag("--tube-head-approach");
                                cursor.head.show_approaches = cursor.head.include_approaches;
                                cursor.head.error = cursor.head.request().and_then(|q| r.check_head(&q)).err();
                            }
                            if matches!(view.as_str(), "lt8-study-path" | "lt8-study-trim-path")
                                && let Some(tubeoutput::Review::Study(r,_,selected,cursor))=&mut app.tube_review {
                                let trim = view == "lt8-study-trim-path";
                                *selected = if trim { 9 } else { 6 };
                                cursor.select_path(trim);
                                cursor.show_setup = std::env::args().any(|s| matches!(s.as_str(), "--tube-setup" | "--tube-approach"));
                                cursor.cut=arg("--tube-cut=").and_then(|s|s.parse::<usize>().ok()).unwrap_or(1).saturating_sub(1);
                                cursor.point=arg("--tube-point=").and_then(|s|s.parse::<usize>().ok()).unwrap_or(1).saturating_sub(1);
                                if let Some(n)=arg("--tube-event=").and_then(|s|s.parse::<usize>().ok()){
                                    cursor.play(if trim{&r.trim_trace}else{&r.programs[0].trace},trim,1,Some(n));
                                }
                            }
                        }
                    }
                    "part-program" => app.create_tube_program(Some(part), None),
                    "bars" | "bar-program" | "pieces" | "selected-bar" | "bar-stock" | "bar-use" | "bar-print" => {
                        app.screen = Screen::Bars;
                        if arg("--open-job=").is_none() { app.nest_bars(Default::default()); }
                        match view.as_str() {
                            "bar-program" => app.create_tube_program(None, None),
                            "selected-bar" => app.create_tube_program(None, Some(0)),
                            "pieces" => app.preview_bar_positions(),
                            "bar-print" => app.open_bar_print(),
                            "bar-stock" | "bar-use" => app.open_bar_stock(view=="bar-use"),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            // --product-menu=2,4 (screenshots): those Product List rows picked
            // (from 1) and the last one's right-click menu open (PL1, PL2).
            if let Some(v) = std::env::args().find_map(|a| a.strip_prefix("--product-menu=").map(str::to_string)) {
                let rows: Vec<usize> = v.split(',').filter_map(|x| x.trim().parse::<usize>().ok()).filter(|&k| (1..=app.parts.len()).contains(&k)).map(|k| k - 1).collect();
                if let Some(&last) = rows.last() {
                    app.prod_picks = jobs::ProductPicks::for_shot(&rows, app.parts.len());
                    app.sel_part = Some(last);
                }
            }
            // --export-review / --part-check (screenshots): the Export CNC
            // review, or Verify machining's result on the opened part.
            // --machines-demo (screenshots): made-up machines, each with its own
            // programs folder, for the review's Also write for (EXP4).
            if app.shot.is_some() && std::env::args().any(|a| a == "--machines-demo") {
                let m = |name: &str, output, kind, dir: &str| settings::Machine { name: name.into(), output, kind, programs_dir: dir.into(), ..Default::default() };
                use crate::machine::MachineKind::{Laser, Waterjet};
                app.cfg.machines = vec![
                    m("BLM 1", settings::Output::BlmSiemens, Laser, r"\\srv\cnc\BLM 1"),
                    m("BLM 2", settings::Output::BlmSiemens, Laser, r"\\srv\cnc\BLM 2"),
                    m("Fiber laser", settings::Output::Iso, Laser, ""),
                    m("Waterjet", settings::Output::Omax, Waterjet, r"\\srv\cnc\Waterjet"),
                ];
                app.cfg.export_dir = r"\\srv\cnc\Programs".into();
                app.cfg.active_machine = 0;
                app.apply_settings(true);
            }
            // --bystar-demo (screenshots only, never saved): a made-up BLM and
            // a made-up ByStar Fiber laser, the second shown in Settings →
            // Machines with two switches changed (BV61).
            if app.shot.is_some() && std::env::args().any(|a| a == "--bystar-demo") {
                let mut b = settings::Machine { name: "Demo ByStar Fiber laser".into(), output: settings::Output::ByStar, ..Default::default() };
                let _ = b.bystar.set_switch("B015", "1");
                let _ = b.bystar.set_switch("C004", "P");
                // With --settings=machines-own-switches, three of this app's own on (BV67–BV72).
                if std::env::args().any(|a| a == "--settings=machines-own-switches") {
                    for k in ["X002", "X003", "X006"] {
                        let _ = b.bystar.set_switch(k, "1");
                    }
                }
                app.cfg.machines = vec![settings::Machine { name: "Demo BLM laser".into(), output: settings::Output::BlmSiemens, ..Default::default() }, b];
                app.cfg.active_machine = 1;
                app.setui.sel_machine = 1;
                // With --program-panel, a part it can't cut yet (corner loops,
                // BV60), for the panel's "No program".
                if std::env::args().any(|a| a == "--program-panel") {
                    if let Some(t) = app.parts.iter_mut().find_map(|p| p.tech.as_mut()) {
                        t.loops = true;
                    }
                }
                app.apply_settings(true);
            }
            // --post-off=<key> (screenshots): that post turned off (PO2).
            if app.shot.is_some() {
                for id in std::env::args().filter_map(|a| a.strip_prefix("--post-off=").map(str::to_string)) {
                    let _ = crate::engine::posts::set_on(&mut app.cfg, &id, false);
                }
            }
            if std::env::args().any(|a| a == "--export-review") {
                if app.shot.is_some() && flag("--spacing-off") { app.nverify.check_safe = false; }
                app.export_checked();
            }
            // Visual checks use demo data only. No edit, export or save is performed.
            if app.shot.is_some() {
                match arg("--decision=").as_deref() {
                    Some("technology") => {
                        if let Some((idx, part)) = app.parts.iter().enumerate().find(|(_, p)| p.tech.is_some()) {
                            let mut draft = part.clone();
                            draft.w += 10.0;
                            app.pending = Some(Pending::TechPartEdit { idx, draft });
                        }
                    }
                    Some("material") => {
                        let mut new_spec = app.spec.clone();
                        new_spec.thickness += 2.0;
                        app.pending = Some(Pending::NestedSpecChange { new_spec });
                    }
                    Some("movement") => app.step_popup = true,
                    Some("close") => app.quit_ask = Some(vec!["DEMO-001".into(), "DEMO-002".into()]),
                    Some("file") => app.pending = Some(Pending::JobFileChanged { path: "DEMO-001.snjob".into() }),
                    _ => {}
                }
            }
            if std::env::args().any(|a| a == "--part-check") {
                app.verify_machining_now();
            }
            // --import-card (screenshots): the card after importing the last
            // two parts' drawings. --open-job-menu: the Open job list, with a
            // job file and a Library job saved under the (temporary) home.
            // --import=<drawing>: import it as if dropped on the window (the
            // Import drawings window opens on a drawing with several rows, IM12).
            if let Some(p) = std::env::args().find_map(|a| a.strip_prefix("--import=").map(PathBuf::from)).filter(|p| p.is_file()) {
                app.import_drawings(vec![p]);
            }
            if std::env::args().any(|a| a == "--import-card") {
                // Two new drawings (made-up references), not yet nested.
                for (k, name) in ["DEMO-101", "DEMO-102"].into_iter().enumerate() {
                    if let Some(mut p) = app.parts.get(k * 3).cloned() {
                        p.name = name.into();
                        p.qty = [6, 4][k];
                        p.color = app.color_seq_next();
                        app.parts.push(p);
                    }
                }
                app.finish_import(2.min(app.parts.len()), vec![]);
            }
            if std::env::args().any(|a| a == "--open-job-menu") {
                let dir = library::documents_dir();
                let _ = std::fs::create_dir_all(&dir);
                let file = dir.join("DEMO-002 base plates.snjob");
                app.save_job_to(&file);
                #[cfg(feature = "ui-checks")]
                if app.review_shot && app.job_path.as_ref() == Some(&file)
                    && std::env::var("NESTPRO_UI_FIXTURE").as_deref() == Ok("1")
                {
                    // The isolated file was saved yesterday, the Library job today.
                    let yesterday = std::time::UNIX_EPOCH + std::time::Duration::from_secs(app.clock.now() - 86_400);
                    std::fs::File::options().write(true).open(&file).and_then(|f| f.set_modified(yesterday))
                        .expect("date the recent job fixture");
                }
                app.save_job_to_library();
                app.demo_open_menu = true;
            }
            // Screenshots of a part's cut order (CO11–CO13), part mm, on the
            // part opened with --part: --order-pick turns Manual Contours on;
            // --order-click=x,y;x,y, --order-box=x0,y0;x1,y1 and
            // --order-sweep=x,y;x,y;… (sweeps apart with |) pick through the
            // screen's own functions, in that order (--order-sweeping leaves
            // the last sweep held); --order-menu shows the
            // Contours menu open, --order-quality its quality list and
            // --order-card=<manual|automatic|parts|all-marks|all-cut|quality>
            // an item's hover card.
            if let Some(i) = app.shown_part().filter(|_| app.screen == Screen::Part) {
                if part_tab.as_deref() == Some("machining") {
                    app.tab = Tab::Machining;
                }
                let (click, sweep, boxed) = (arg("--order-click="), arg("--order-sweep="), arg("--order-box="));
                if flag("--order-pick") || click.is_some() || sweep.is_some() || boxed.is_some() {
                    app.order_pick_start();
                }
                for q in click.as_deref().map(xy_list).unwrap_or_default() {
                    app.order_click(i, q, 1.0);
                }
                if let Some(q) = boxed.as_deref().map(xy_list).filter(|q| q.len() == 2) {
                    app.order_box(i, &crate::engine::selection::Window::dragged(q[0], q[1]));
                }
                let sweeps: Vec<Vec<[f64; 2]>> = sweep.as_deref().map_or(vec![], |s| s.split('|').map(xy_list).collect());
                for (k, q) in sweeps.iter().enumerate() {
                    let Some((first, rest)) = q.split_first() else { continue };
                    app.order_sweep_start(i, *first, 1.0);
                    for &q in rest {
                        app.order_sweep_to(q, 1.0);
                    }
                    if k + 1 < sweeps.len() || !flag("--order-sweeping") {
                        app.order_sweep_end();
                    }
                }
                app.order_pick.demo_quality = flag("--order-quality");
                app.order_pick.demo_card = arg("--order-card=");
                app.order_pick.demo_menu = flag("--order-menu") || app.order_pick.demo_quality || app.order_pick.demo_card.is_some();
            }
            // Placing leads by hand (screenshots, LE10–LE12), on the part shown
            // (--part-name=<name> opens that one first), through the engine as
            // the clicks do: --lead-scope=<all|holes|outline> picks the ribbon's
            // row, --lead-delete runs Delete lead-ins with it on that part,
            // --lead-slide=<contour>:<x>,<y> drags a lead's foot there,
            // --lead-add=<contour>:<x>,<y> is the ring's Lead here, and
            // --lead-remove=<contour> its card's Remove lead. Each shows the
            // Technology ribbon.
            {
                if let Some(i) = arg("--part-name=").and_then(|n| app.parts.iter().position(|p| p.name == n)) {
                    app.open_part(i);
                    app.sel_part = Some(i);
                    if let Some(z) = arg("--part-zoom=").and_then(|v| v.parse::<f64>().ok()) {
                        app.part_view = app.part_view.rel(Some(z), None);
                    }
                    // --part-at=x,y centres the part's view on that point (part mm).
                    if let Some((x, y)) = arg("--part-at=").and_then(|v| v.split_once(',').and_then(|(x, y)| Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?)))) {
                        app.part_view = app.part_view.centred([x, y]);
                    }
                }
                let at = |v: &str| -> Option<(usize, P)> {
                    let (c, xy) = v.split_once(':')?;
                    let (x, y) = xy.split_once(',')?;
                    Some((c.parse().ok()?, [x.parse().ok()?, y.parse().ok()?]))
                };
                if ["--lead-scope=", "--lead-slide=", "--lead-add=", "--lead-remove="].iter().any(|k| arg(k).is_some()) {
                    app.tab = Tab::Technology;
                }
                // --modify=<break|cut1|cut-several|join|bridge> picks up a Break
                // elements tool on the part shown; --modify-click=x,y;x,y clicks
                // the part there (part mm) as the canvas does (BE1);
                // --modify-width=mm sets the bridge width first.
                if let Some(m) = arg("--modify=") {
                    use crate::drawing::Modify;
                    let tool = match m.as_str() {
                        "break" => Some(Modify::Break),
                        "cut1" => Some(Modify::Cut1),
                        "cut-several" => Some(Modify::CutSeveral),
                        "join" => Some(Modify::Join),
                        "bridge" => Some(Modify::Bridge),
                        _ => None,
                    };
                    app.set_modify(tool);
                    if let Some(w) = arg("--modify-width=").and_then(|v| v.parse::<f64>().ok()) {
                        app.dv.bridge_width = w;
                    }
                    for q in xy_list(&arg("--modify-click=").unwrap_or_default()) {
                        app.modify_click(q, 1.0);
                    }
                    // --modify-hover=x,y: the pointer is taken to be there, for
                    // the preview of the next click (BE15).
                    app.dv.shot_hover = arg("--modify-hover=").and_then(|v| v.split_once(',').and_then(|(x, y)| Some([x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?])));
                }
                // --part-pan-px=<x>,<y>: the Part view moved by that many pixels.
                if let Some((x, y)) = arg("--part-pan-px=").and_then(|v| v.split_once(',').and_then(|(x, y)| Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?)))) {
                    app.part_view = app.part_view.rel(None, Some([x, y]));
                }
                if app.shot.is_some() {
                    if let Some(pos) = arg("--lead-position=").and_then(|v| v.parse::<u8>().ok()).filter(|p| (1..=9).contains(p)) {
                        app.lead_pos = pos;
                    }
                }
                if let Some(sc) = arg("--lead-scope=") {
                    app.lead_scope = match sc.as_str() {
                        "holes" => nest::LeadScope::Holes,
                        "outline" => nest::LeadScope::Outline,
                        _ => nest::LeadScope::All,
                    };
                    app.tab = Tab::Technology;
                }
                if let Some(idx) = app.shown_part() {
                    let spec = app.spec.clone();
                    let u = app.unit();
                    if std::env::args().any(|a| a == "--lead-delete") {
                        app.tech_all = false;
                        app.tech_nest_all = Some(false);
                        let scope = app.lead_scope;
                        app.edit_tech("Lead-ins removed", |t, h| engine::TechEdit::DeleteLeads(scope).apply(t, h));
                    }
                    if let Some((ci, p)) = arg("--lead-slide=").and_then(|v| at(&v)) {
                        app.status = engine::move_lead_start(&mut app.parts, idx, &spec, ci, p, 0.0, false, u).unwrap_or_else(|e| e);
                    }
                    if let Some((ci, p)) = arg("--lead-add=").and_then(|v| at(&v)) {
                        app.status = engine::add_lead_at(&mut app.parts, idx, &spec, ci, p, false, u).unwrap_or_else(|e| e);
                    }
                    if let Some(ci) = arg("--lead-remove=").and_then(|v| v.parse::<usize>().ok()) {
                        app.status = engine::remove_lead(&mut app.parts, idx, &spec, ci, false).unwrap_or_else(|e| e);
                    }
                    app.refresh();
                }
            }
            // --part-measure=<distance|angle|radius>:x,y;x,y (screenshots): a
            // measurement kept on the part's drawing (DR7–DR11), after the part opens.
            if let Some(m) = std::env::args().find_map(|a| a.strip_prefix("--part-measure=").map(String::from)) {
                crate::measureui::pin_for_screenshot(&mut app.dv.meas, &m);
                // --measure-tab=technology|machining: shown from that tab.
                match std::env::args().find_map(|a| a.strip_prefix("--measure-tab=").map(String::from)).as_deref() {
                    Some("technology") => app.tab = Tab::Technology,
                    Some("machining") => app.tab = Tab::Machining,
                    _ => {}
                }
            }
            // --lead-menu=<machine|perpendicular|line|arc|line-arc|corner>
            // (screenshots): the Technology tab with the lead Type picker
            // open, previewing that type.
            if let Some(t) = std::env::args().find_map(|a| a.strip_prefix("--lead-menu=").and_then(leadmenu::named)) {
                app.tab = Tab::Technology;
                app.lead_menu_demo = Some(t);
                if app.shot.is_some() { ui_parts::show_group_for_shot(ctx, "Lead-ins"); }
            }
            // --lead-pick=<contour> (screenshots, with --part): that cut
            // contour's lead clicked on, its card shown (LE9); with
            // --lead-shape=<type> given that shape through the engine first,
            // with --lead-card-menu its shape menu open.
            if let (Some(idx), Some(ci)) = (app.shown_part(), std::env::args().find_map(|a| a.strip_prefix("--lead-pick=").and_then(|v| v.parse::<usize>().ok()))) {
                if let Some(k) = std::env::args().find_map(|a| a.strip_prefix("--lead-shape=").and_then(leadmenu::named)) {
                    let spec = app.spec.clone();
                    match engine::set_lead_type(&mut app.parts, idx, &spec, ci, k, false) {
                        Ok(m) | Err(m) => app.status = m,
                    }
                    app.refresh();
                }
                app.sel_lead = Some((idx, ci));
                app.lead_card_demo = std::env::args().any(|a| a == "--lead-card-menu");
                app.tab = Tab::Technology;
            }
            // --tech-result (screenshots): Auto lead-ins run on one part type,
            // with its result card and "Apply to all".
            if std::env::args().any(|a| a == "--tech-result") {
                app.tab = Tab::Technology;
                app.sel_part = Some(1.min(app.parts.len().saturating_sub(1)));
                app.tech_all = false;
                app.tech_nest_all = Some(false);
                app.run_tech(techui::TechRerun::AutoLeads);
            }
            if app.shot.is_some() {
                if let Some(screen) = arg("--empty=") {
                    app.new_job();
                    app.screen = match screen.as_str() {
                        "sheets" => Screen::Nesting,
                        "part" => Screen::Part3D,
                        "bars" => Screen::Bars,
                        "first" => {
                            app.add_part(Shape::Strip);
                            Screen::Nesting
                        }
                        _ => Screen::Jobs,
                    };
                }
                if flag("--focus-tree") {
                    app.dock.toggle_auto_hide(dock::PaneId::NestProps);
                }
                if flag("--read-only") && let Some(job) = app.jobs.get_mut(app.cur_job) {
                    job.read_only = Some("Saved in version 0.6.0. Update this PC to save changes.".into());
                }
                if flag("--review-questions") || flag("--review-open") {
                    let questions = app.parts.iter().cycle().take(12).enumerate().map(|(i, part)| {
                        let (contours, text) = match i % 3 {
                            0 => (vec![1], "Should this outline be cut or marked?"),
                            1 => (vec![], "Does the material match the drawing?"),
                            _ => (vec![1, 2], "Check the hole sizes and the lead positions before cutting."),
                        };
                        jobfile::Question { part: part.name.clone(), contours, text: text.into() }
                    }).collect();
                    app.review = Some(jobfile::Review { questions });
                    if flag("--review-open") {
                        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("review_demo"), true));
                    }
                }
            }
            // Capture a settled view once any requested job and sheet
            // changes have run. A separate review exercises the notice.
            if app.review_shot && !flag("--keep-notices") {
                app.last_status.clone_from(&app.status);
            }
            #[cfg(feature = "ui-checks")]
            if app.review_shot { ui_checks::labels::prepare(&mut app); }
            app
        }
    };
    #[cfg(feature = "ui-checks")]
    if let Some(check) = args.iter().find_map(|a| a.strip_prefix("--ui-check=")) {
        // The interaction tests edit records. Only the isolated fixture host
        // may run them, never the user's configured Library or Documents.
        assert!(std::env::var("NESTPRO_UI_FIXTURE").as_deref() == Ok("1")
            && args.iter().any(|a| a == "--screenshot") && args.iter().any(|a| a == "--ui-review")
            && args.iter().filter(|s| s.starts_with("--library-dir=")).map(String::as_str)
                .eq(["--library-dir=Library"]), "use tools/ui/desktop.py to run UI checks");
        return ui_checks::run(create, size, check, options);
    }
    let res = eframe::run_native(
        "Hekate",
        options,
        Box::new(move |cc| Ok(Box::new(create(&cc.egui_ctx)))),
    );
    if let Err(e) = &res {
        eprintln!("window error: {e}");
    }
    // UP14: the window has closed, and every job with it: an update chosen
    // with Update when I close installs now.
    updates::install_on_close();
    res
}

/// A card's title row on the drawing, with ✖ Close at its right: true when
/// Close was clicked.
fn card_title(ui: &mut egui::Ui, title: RichText) -> bool {
    ui.horizontal_top(|ui| {
        let width = (ui.available_width() - 32.0).max(42.0);
        ui.allocate_ui_with_layout(Vec2::new(width, 20.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.add(egui::Label::new(title).wrap());
        });
        ui.small_button("✖").on_hover_text("Close").clicked()
    }).inner
}

/// A short "what just happened" card on the drawing, with the next steps.
#[derive(Clone, Debug)]
pub struct ResultCard {
    pub title: String,
    pub lines: Vec<String>,
    /// Something went wrong or needs a look (orange, not green).
    pub warn: bool,
    /// Buttons: the first is the main one.
    pub actions: Vec<(String, CardAct)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CardAct {
    /// Run the technology command again on every part type.
    TechAll(techui::TechRerun),
    NestAll,
    /// Pick this part and bring its tile into view in Parts View.
    ShowPart(usize),
    /// The Sheet tab: material, thickness, sheet.
    SheetTab,
    /// The order window: the work order and everything its import said.
    Order,
}

impl CardAct {
    fn tip(self) -> &'static str {
        match self {
            CardAct::TechAll(_) => "Run the same command on every part type in the job (Ctrl + Z undoes it)",
            CardAct::NestAll => "Nest all the job's parts (F5)",
            CardAct::ShowPart(_) => "Pick the first new part and show its tile in Parts View",
            CardAct::SheetTab => "Open the Sheet tab: material, thickness and sheet size",
            CardAct::Order => "The order window: the work order, its materials and everything the import said",
        }
    }
}

/// How far past a part's points its painting reaches on the sheet, in
/// points: half the selection glow's widest ring and the stroke's soft edge.
const PART_PAINT_REACH_PX: f32 = 16.0;

/// A kind of part's drawing on the sheet, the same for all its copies: its
/// geometry, its contours and how they show, and the box round every point
/// painted from them.
struct PartDraw {
    geo: nest::Geo,
    list: Vec<dxf::Contour>,
    looks: Vec<engine::contours::Look>,
    /// [min x, min y, max x, max y] of every point painted, in the part's
    /// own coordinates; None for a part with no points.
    bounds: Option<[f64; 4]>,
    /// Its beveled contours on the bottom face (BEV8).
    bottoms: Vec<Vec<P>>,
}

impl PartDraw {
    fn of(part: &Part, mt: &ct1::MachineTech, thickness: f64) -> Self {
        let geo = part.geometry();
        let list = engine::contours::list(part);
        let looks = engine::contours::looks(part, mt);
        let mut b: Option<[f64; 4]> = None;
        let mut add = |q: &P| {
            let e = b.get_or_insert([q[0], q[1], q[0], q[1]]);
            *e = [e[0].min(q[0]), e[1].min(q[1]), e[2].max(q[0]), e[3].max(q[1])];
        };
        geo.outline.iter().chain(geo.holes.iter().flatten()).chain(geo.fills.iter().flatten()).for_each(&mut add);
        list.iter().flat_map(|c| c.pts.iter()).for_each(&mut add);
        if let Some(c) = &part.custom {
            c.fills.iter().chain(c.hole_fills.iter()).chain(c.marks.iter()).flatten().for_each(&mut add);
        }
        let bottoms = bevelui::bottom_lines(part, thickness);
        bottoms.iter().flatten().for_each(&mut add);
        PartDraw { geo, list, looks, bounds: b, bottoms }
    }

    /// The box on screen round every point painted, mapped by `map` (the
    /// placement and the view, which keep straight lines straight); None
    /// when the part has no points (tests: the cull uses `Map::sees`).
    #[cfg(test)]
    fn screen_box(&self, map: &view::Map) -> Option<Rect> {
        let [x0, y0, x1, y1] = self.bounds?;
        Some(Rect::from_points(&[map.pt([x0, y0]), map.pt([x1, y0]), map.pt([x1, y1]), map.pt([x0, y1])]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_do_not_follow_a_job_change_or_cross_workspaces() {
        let mut app = App::new(None);
        app.screen = Screen::Nesting;
        for n in 0..9 {
            app.status = format!("Sheet {n}");
            app.remember_sheet_notice(n as f64);
        }
        assert_eq!(app.toasts.len(), 3);
        assert_eq!(app.toasts[0].0, "Sheet 6");
        app.cur_job += 1;
        app.status = "Next job".into();
        app.remember_sheet_notice(10.0);
        assert_eq!(app.toasts, [("Next job".into(), 10.0)]);
        for screen in [Screen::Jobs, Screen::Part, Screen::Part3D, Screen::Bars] {
            app.screen = screen;
            app.status.push('!');
            app.remember_sheet_notice(11.0);
            assert!(app.toasts.is_empty());
        }
        app.screen = Screen::Nesting;
        app.remember_sheet_notice(12.0);
        assert!(app.toasts.is_empty());
        assert_eq!(app.status, "Next job!!!!");
        app.status = "Sheet 2".into();
        app.remember_sheet_notice(13.0);
        app.nverify.open = true;
        app.status = "Verify Machining: sheet 2 is correct.".into();
        app.remember_sheet_notice(14.0);
        app.status = "Verify Machining: Clearance changed. Verify again.".into();
        app.remember_sheet_notice(15.0);
        assert_eq!(app.toasts, [("Sheet 2".into(), 13.0)]);
        app.parts = demo_parts();
        app.start_ghost(0, true);
        app.remember_sheet_notice(16.0);
        app.stop_ghost();
        app.remember_sheet_notice(17.0);
        assert_eq!(app.toasts, [("Sheet 2".into(), 13.0), (app.status.clone(), 17.0)]);
    }

    impl App {
        /// Tests: every kept plan is the plan made afresh from the job as it is.
        pub(super) fn assert_plans_fresh(&self) {
            let fresh = engine::plans(&self.parts, &self.result.sheets, &self.result.formats, &self.spec, &self.manual_cuts);
            assert_eq!(fresh.len(), self.plans.len());
            for (k, (a, b)) in self.plans.iter().zip(&fresh).enumerate() {
                assert_eq!(plan_print(self, k, a), plan_print(self, k, b), "sheet {}'s kept plan is the plan made afresh", k + 1);
            }
        }

        /// Tests: `parts_area_cut` working out each copy's area on its own.
        pub(super) fn parts_area_cut_each_copy(&self) -> f64 {
            self.result.sheets.iter().enumerate().map(|(k, s)| s.iter().map(|p| self.parts[p.part].net_area()).sum::<f64>() * self.runs(k) as f64).sum()
        }
    }

    /// Tests: everything a sheet's plan gives the window, its program and its
    /// checks, written out with every number to the bit, so two plans can be
    /// told the same or not.
    pub(super) fn plan_print(a: &App, k: usize, p: &cnc::SheetPlan) -> String {
        let spec = a.sheet_spec(k);
        let cuts = a.cut_lines.get(k).map_or(&[][..], |v| v.as_slice());
        let text = engine::program(k + 1, &a.parts, &a.result.sheets[k], &spec, p, cuts, &[], &post::PostConfig::default(), 0.0, nest::runs_at(&a.result.formats, k));
        let contours: Vec<String> = p
            .contours
            .iter()
            .map(|c| {
                format!(
                    "{:?} {:?} {:?} {:?} {:?} {:?} {} {} {:?} {:?} {} {} {} {} {} {:?} {} {} {} {}",
                    c.lead_in, c.lead_path, c.lead_out, c.lead_out_path, c.loops, c.points, c.inner, c.part_no, c.joints, c.joint_leads, c.manual, c.feed.to_bits(), c.overlap.to_bits(), c.closing, c.quality, c.time, c.pierces, c.contour, c.lead_rec, c.lead_hand
                )
            })
            .collect();
        format!(
            "{text}\n{}\n{:?}\n{:?}\n{:?}\n{} {} {} {} {} {:?}\n{:?}",
            contours.join("\n"),
            p.kerf_issues,
            p.paths,
            p.path_before,
            p.mark_len.to_bits(),
            p.cut_len.to_bits(),
            p.rapid_len.to_bits(),
            p.pierces,
            p.seconds.to_bits(),
            p.times,
            p.timing
        )
    }

    fn no_clashes(a: &App) {
        for s in &a.result.sheets {
            for (i, p) in s.iter().enumerate() {
                assert!(a.spec.fits(p), "part leaves sheet");
                for q in &s[i + 1..] {
                    assert!(!nest::clash_exact(&a.parts, p, q, a.spec.gap - 1e-6), "parts overlap");
                }
            }
        }
    }

    /// EXP3, EXP4, EXP6: the Export review's Also write for, as a person
    /// ticks it: the same sheets for a second laser in its own folder; a
    /// waterjet greyed out; the next export for one machine only takes the
    /// other's programs away, said in the review first.
    #[test]
    fn the_export_review_writes_the_same_sheets_for_a_ticked_machine_too() {
        let d = crate::testdir::TestDir::new("also_write_for");
        let mut a = App::new(None);
        std::fs::create_dir_all(d.join("Lantek").join("MchFiles")).unwrap();
        std::fs::write(d.join("Lantek").join("MchFiles").join("PstAdi06.CT1"), "# Demo laser\nB056 1.0\n").unwrap();
        let folder = |n: &str| d.join(n).to_string_lossy().into_owned();
        a.cfg.lantek_dir = folder("Lantek");
        a.cfg.export_dir = folder("shared");
        // Each laser on a post of its own with its technology file beside it.
        std::fs::create_dir_all(d.join("posts")).unwrap();
        let m = |name: &str, dir: String| {
            let post = d.join("posts").join(format!("{}.CFF", name.replace(' ', "_")));
            std::fs::write(&post, "").unwrap();
            std::fs::write(post.with_extension("CT1"), "# Demo laser\nB056 1.0\n").unwrap();
            settings::Machine { name: name.into(), programs_dir: dir, post_lib: post.to_string_lossy().into_owned(), ..Default::default() }
        };
        let waterjet = settings::Machine { name: "Demo waterjet".into(), kind: crate::machine::MachineKind::Waterjet, output: settings::Output::Omax, programs_dir: folder("m4"), ..Default::default() };
        a.cfg.machines = vec![m("Demo laser 1", folder("m1")), m("Demo laser 2", folder("m2")), m("Demo laser 3", String::new()), waterjet];
        // The controls' folders are there; one that isn't would be said (EXP6).
        for n in ["m1", "m2", "m4", "shared"] {
            std::fs::create_dir_all(d.join(n)).unwrap();
        }
        a.cfg.active_machine = 0;
        a.job_name = "DEMO-001".into();
        a.parts = vec![Part { name: "A".into(), shape: Shape::Rectangle, w: 300.0, h: 200.0, qty: 2, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        a.run_nesting();
        let programs = |n: &str| std::fs::read_dir(d.join(n).join("DEMO-001")).map_or(0, |rd| rd.flatten().filter(|f| f.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("cnc"))).count());
        a.export_checked();
        let Some(Pending::ExportReview { also, earlier, .. }) = a.pending.clone() else { panic!("no review") };
        assert_eq!(also.iter().map(|r| r.machine).collect::<Vec<_>>(), [1, 2, 3]);
        assert!(also[0].ready.is_ok() && also[1].ready.is_ok(), "{:?}", also.iter().map(|r| r.ready.clone()).collect::<Vec<_>>());
        assert!(also[2].ready.as_ref().unwrap_err().contains("waterjet"));
        assert!(earlier.is_empty());
        a.export_with(&[1]);
        assert!(programs("m1") > 0 && programs("m2") > 0 && programs("shared") == 0, "{}", a.status);
        assert!(a.status.contains("Demo laser 2:") && a.status.contains("one machine only"), "{}", a.status);
        assert!(a.export_also_lines.iter().any(|(l, ok)| *ok && l.starts_with("Demo laser 2:")), "{:?}", a.export_also_lines);
        // Opened again, the second laser starts ticked: its folder has the
        // job's programs. Unticked, the review says they will go.
        a.pending = None;
        a.export_checked();
        let Some(Pending::ExportReview { also, earlier, .. }) = a.pending.clone() else { panic!("no review") };
        assert!(also[0].ticked && !also[1].ticked && earlier.is_empty());
        if let Some(Pending::ExportReview { also, .. }) = a.pending.as_mut() {
            also[0].ticked = false;
        }
        a.review_earlier();
        let Some(Pending::ExportReview { earlier, .. }) = a.pending.clone() else { panic!("no review") };
        assert_eq!(earlier.iter().map(|e| e.machines.clone()).collect::<Vec<_>>(), [vec![1]]);
        a.export();
        assert!(programs("m1") > 0 && programs("m2") == 0, "{}", a.status);
        assert!(a.status.contains("Removed this job's") && a.status.contains("Demo laser 2's folder"), "{}", a.status);
    }

    /// A question left open is never answered for another job, or for the
    /// job as it was before Undo; the Export review checks the sheets again
    /// when Export is pressed.
    #[test]
    fn a_question_left_open_is_not_answered_for_another_job() {
        let d = crate::testdir::TestDir::made("question_job_switch");
        let mut a = App::new(None);
        a.cfg.library_dir = d.join("no-library").display().to_string();
        a.cfg.export_dir = d.join("out").display().to_string();
        a.parts = vec![Part { name: "A".into(), shape: Shape::Rectangle, w: 300.0, h: 200.0, qty: 2, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        a.run_nesting();
        a.export_checked();
        let Some(Pending::ExportReview { problems, checks, .. }) = a.pending.clone() else { panic!("no review: {}", a.status) };
        assert!(problems.is_empty(), "{problems:?}");
        // A part nudged onto the other while the review is open.
        let (x, y) = (a.result.sheets[0][0].x, a.result.sheets[0][0].y);
        (a.result.sheets[0][1].x, a.result.sheets[0][1].y) = (x, y);
        assert!(!a.export_from_review(&problems, &checks, &[], false), "exported what the review no longer shows");
        let Some(Pending::ExportReview { problems, .. }) = a.pending.clone() else { panic!("the review closed") };
        assert_eq!(problems.len(), 1, "the review wasn't checked again");
        // Undo, and a job switch, close the question.
        a.add_part(Shape::Disc);
        a.pending = Some(Pending::TechPartEdit { idx: 0, draft: a.parts[1].clone() });
        a.undo();
        assert!(a.pending.is_none(), "the question outlived Undo");
        a.pending = Some(Pending::NestedSpecChange { new_spec: a.spec.clone() });
        let other = (0..a.jobs.len()).find(|&i| i != a.cur_job).unwrap();
        a.open_job(other);
        assert!(a.pending.is_none(), "the question outlived the job switch");
    }

    #[test]
    fn copy_compact_undo_keep_layout_valid() {
        let mut a = App::new(None);
        assert!(a.undo.is_empty());
        // A half-empty sheet, so the copy surely has room.
        a.parts = vec![
            Part { name: "A".into(), shape: Shape::Rectangle, w: 300.0, h: 200.0, qty: 3, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] },
            Part { name: "B".into(), shape: Shape::Disc, w: 150.0, h: 150.0, qty: 4, rotate: true, color: 1, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] },
        ];
        a.run_nesting();
        a.compact();
        no_clashes(&a);
        let placed = a.total_placed();
        a.cur_sheet = 0;
        a.sel_placed = Some(0);
        a.duplicate_selected();
        no_clashes(&a);
        assert_eq!(a.total_placed(), placed + 1, "the copy found a free spot");
        a.undo();
        assert_eq!(a.total_placed(), placed);
        a.redo();
        assert_eq!(a.total_placed(), placed + 1);
        no_clashes(&a);
    }

    #[test]
    fn compact_undo_and_delete_leave_nothing_pointing_at_the_wrong_part() {
        let mut a = App::new(None);
        a.run_nesting();
        a.cur_sheet = 0;
        // Compact on a remnant would slide parts off its outline: refused.
        let before = a.result.sheets[0].clone();
        let (w, h) = (a.spec.w, a.spec.h);
        a.result.formats[0].outline = Some(crate::stock::Outline { outer: vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]], holes: vec![] });
        a.compact();
        assert!(a.status.contains("rectangular") && a.result.sheets[0] == before, "{}", a.status);
        a.result.formats[0].outline = None;
        // Undo with a just-added part still on the pointer: the pointer lets go.
        a.checkpoint();
        a.parts.push(a.parts[0].clone());
        a.start_ghost(a.parts.len() - 1, false);
        a.undo();
        assert!(a.ghost.is_none());
        // Taking a part off the sheet renumbers the rest: its hand picks go.
        a.manual_cuts = vec![vec![cnc::ManualCut { placed: 1, contour: 0, start: [0.0, 0.0], reverse: false, whole: None }]];
        a.set_selection(vec![0]);
        a.remove_selected();
        assert!(a.manual_cuts.iter().all(|m| m.is_empty()));
    }

    #[test]
    fn a_selection_moves_turns_copies_and_goes_by_hand() {
        // HM1–HM10 as the keys and buttons run them.
        let mut a = App::new(None);
        let r = |name: &str, color| Part { name: name.into(), shape: Shape::Rectangle, w: 200.0, h: 100.0, qty: 3, rotate: true, color, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] };
        a.parts = vec![r("A", 0), r("B", 1)];
        a.run_nesting();
        assert_eq!(a.total_placed(), 6);
        a.cur_sheet = 0;
        a.set_selection(vec![0, 1]);
        assert_eq!(a.selection(), vec![0, 1]);
        let undo0 = a.undo.len();
        // Ctrl + Up: they sit under a third part, so they stay; Ctrl + Right:
        // to the right margin, together.
        let before: Vec<Placed> = a.result.sheets[0].clone();
        a.nudge(engine::arrange::Dir::Up, true, 10.0);
        assert_eq!(a.result.sheets[0], before, "{}", a.status);
        assert!(a.status.contains("they are at the part gap"), "{}", a.status);
        a.nudge(engine::arrange::Dir::Right, true, 10.0);
        let after = &a.result.sheets[0];
        let dx = after[0].x - before[0].x;
        assert!((after[0].x + after[0].w - (a.spec.w - a.spec.margin)).abs() < 1e-6, "{:?}", after[0]);
        assert!(dx > 0.0 && (after[1].x - before[1].x - dx).abs() < 1e-9, "moved together");
        no_clashes(&a);
        // Alt + Left twice in a row: one undo step, 2 × the step.
        let x = a.result.sheets[0][0].x;
        a.nudge(engine::arrange::Dir::Left, false, 20.0);
        a.nudge(engine::arrange::Dir::Left, false, 20.5);
        assert!((x - a.result.sheets[0][0].x - 2.0 * a.cfg.nesting.step).abs() < 1e-6);
        assert_eq!(a.undo.len(), undo0 + 2, "Ctrl+Right, then the Alt+Left run");
        // Turn, copy and remove the pair.
        a.turn_selected(1);
        assert!(a.selection().iter().all(|&i| a.result.sheets[0][i].turns == 1));
        no_clashes(&a);
        a.duplicate_selected();
        assert_eq!(a.total_placed(), 8);
        assert_eq!(a.selection(), vec![6, 7], "the copies are selected");
        no_clashes(&a);
        a.remove_selected();
        assert_eq!(a.total_placed(), 6);
        assert!(a.selection().is_empty());
        a.select_all_on_sheet();
        assert_eq!(a.selection().len(), 6);
    }

    #[test]
    fn alt_arrows_force_and_ctrl_arrows_always_keep_the_gap() {
        // HM2, HM3: the step move doesn't test for parts; the slide always does,
        // even with Collision off.
        let mut a = App::new(None);
        let r = Part { name: "A".into(), shape: Shape::Rectangle, w: 100.0, h: 100.0, qty: 2, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] };
        a.parts = vec![r];
        a.spec.gap = 6.35;
        a.result = NestResult { sheets: vec![vec![Placed { part: 0, x: 100.0, y: 100.0, w: 100.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() }, Placed { part: 0, x: 210.0, y: 100.0, w: 100.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() }]], formats: vec![nest::SheetFormat::rect(2000.0, 1000.0)], method: String::new(), tried: 0 };
        a.cur_sheet = 0;
        a.collision = false;
        a.set_selection(vec![1]);
        a.nudge(engine::arrange::Dir::Left, true, 1.0);
        assert!((a.result.sheets[0][1].x - 206.35).abs() < 1e-6, "Ctrl+Left stops at the gap: {:?}", a.result.sheets[0][1]);
        a.collision = true;
        a.cfg.nesting.step = 5.0;
        a.nudge(engine::arrange::Dir::Left, false, 2.0);
        assert!((a.result.sheets[0][1].x - 201.35).abs() < 1e-6, "Alt+Left moves the whole step");
        assert!(a.status.starts_with('⚠') && a.status.contains("#1"), "{}", a.status);
        a.nudge(engine::arrange::Dir::Right, true, 3.0);
        assert!(a.result.sheets[0][1].x > 1500.0, "Ctrl+Right to the margin");
    }
}

#[cfg(test)]
mod job_tests {
    use super::*;

    /// A version one major release ahead of this program's, and a shop
    /// `Acme` on it in a new Library under `dir`.
    fn newer_shop(dir: &std::path::Path) -> (String, std::path::PathBuf) {
        let major: u64 = updates::VERSION.split('.').next().unwrap().parse().unwrap();
        let newer = format!("{}.0.0", major + 1);
        let _ = std::fs::remove_dir_all(dir);
        let lib = dir.join("library");
        crate::library::create(&lib).unwrap();
        engine::shop::start(&lib, "Acme", &shared::Who::new("sam", "PC-A"), &shared::Clock::at(1_794_216_000), &newer).unwrap();
        let f = lib.join(shop::FILE);
        let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        v[shop::SHOP_VERSION] = serde_json::json!(newer);
        std::fs::write(&f, v.to_string()).unwrap();
        (newer, lib)
    }

    /// UP26 (review S1): the shop is rolled back while this window's save
    /// waits for the write lock: the shop version is read again under the
    /// lock, so the window, now on the release left, writes nothing into the
    /// shop folder and books nothing.
    #[test]
    fn a_roll_back_landing_while_a_save_waits_leaves_the_shop_untouched() {
        let dir = crate::testdir::TestDir::new("save_during_rollback");
        let lib = dir.join("Nesting");
        library::create(&lib).unwrap();
        let sam = shared::Who::new("sam", "PC-A");
        // The shop rolled out an older release, then this program's.
        let older = "0.0.9";
        engine::shop::start(&lib, "Acme", &sam, &shared::Clock::at(1_794_216_000), older).unwrap();
        engine::rollout::rollout(&lib, &engine::rollout::fake_release(&dir, older), &sam, older).unwrap();
        engine::rollout::rollout(&lib, &engine::rollout::fake_release(&dir, updates::VERSION), &sam, updates::VERSION).unwrap();
        let mut a = App::new(None);
        a.cfg.library_dir = lib.display().to_string();
        stock::Stock::update(&a.library_at(), |s| s.add_sheet(stock::Item::sheet("DEMO-S1", a.spec.material, a.spec.thickness, 3000.0, 1500.0, 3), true)).unwrap();
        a.add_part(Shape::Rectangle);
        a.run_nesting();
        let stock_before = std::fs::read(stock::Stock::file(&lib)).unwrap();
        let dest = lib.join("DEMO-001.snjob");
        let (l2, s2) = (lib.clone(), sam.clone());
        shared::hooks::set(move |step| {
            if step == "window save: checked" {
                engine::rollout::rollback(&l2, &s2, updates::VERSION).unwrap();
            }
        });
        a.save_job_to(&dest);
        shared::hooks::clear();
        assert_eq!(shop::read(&lib).unwrap().unwrap().shop_version(), Some(older));
        assert!(a.status.contains(&format!("Restart to go back to {older}")), "{}", a.status);
        assert!(!dest.exists(), "the window saved into the shop after it was rolled back");
        assert_eq!(std::fs::read(stock::Stock::file(&lib)).unwrap(), stock_before, "sheets were booked for a save that was refused");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_over_a_newer_job_file_books_no_sheets() {
        // S2 (UP7): the destination is checked before the stock is booked.
        let dir = crate::testdir::TestDir::new("newer_dest_books_nothing");
        let (newer, lib) = newer_shop(&dir);
        let mut a = App::new(None);
        a.cfg.library_dir = lib.display().to_string();
        stock::Stock::update(&a.library_at(), |s| s.add_sheet(stock::Item::sheet("DEMO-S1", a.spec.material, a.spec.thickness, 3000.0, 1500.0, 3), true)).unwrap();
        a.add_part(Shape::Rectangle);
        a.run_nesting();
        assert!(a.result.formats.iter().any(|f| f.stock_ref == "DEMO-S1"), "not nested from stock");
        let dest = dir.join("DEMO-001.snjob");
        jobfile::save_under(&dest, &jobfile::JobFile::new_job("DEMO-001", engine::default_spec()), &shared::Versions::this(&newer), jobfile::save_lock(&lib).unwrap().as_ref()).unwrap();
        let (stock_before, dest_before) = (std::fs::read(stock::Stock::file(&lib)).unwrap(), std::fs::read(&dest).unwrap());
        a.save_job_to(&dest);
        assert!(a.status.contains("read-only on this PC"), "{}", a.status);
        assert_eq!(std::fs::read(stock::Stock::file(&lib)).unwrap(), stock_before, "sheets were booked for a save that was refused");
        assert_eq!(std::fs::read(&dest).unwrap(), dest_before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_job_from_a_read_only_job_starts_a_job_of_its_own() {
        // S3 (UP9): never emptied in place, so Undo can't bring the newer
        // version's job back as one this PC saves.
        let dir = crate::testdir::TestDir::new("read_only_new_job");
        let (newer, lib) = newer_shop(&dir);
        let src = dir.join("DEMO-001.snjob");
        let mut j = jobfile::JobFile::new_job("DEMO-001", engine::default_spec());
        j.parts.push(engine::shape_part(Shape::Rectangle, 1, 0));
        jobfile::save_under(&src, &j, &shared::Versions::this(&newer), jobfile::save_lock(&lib).unwrap().as_ref()).unwrap();
        let mut a = App::new(None);
        a.cfg.library_dir = lib.display().to_string();
        a.open_job_file(&src);
        let (read_only, jobs) = (a.cur_job, a.jobs.len());
        a.new_job();
        assert_eq!(a.jobs.len(), jobs + 1, "the read-only job was emptied in place");
        assert!(a.parts.is_empty() && a.read_only().is_none());
        a.undo();
        assert!(a.parts.is_empty(), "undo brought the newer job's parts into the new job");
        assert!(a.jobs[read_only].read_only.is_some(), "the newer job isn't read-only any more");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn review_inspection_never_guesses_the_part_or_approves_the_job() {
        let mut a = App::new(Some("demo.png".into()));
        let mut part = a.parts[0].clone();
        let name = part.name.clone();
        assert_eq!(a.review_part(&name), Some(0));
        assert_eq!(a.review_part(""), None);
        assert_eq!(a.review_part("DEMO-MISSING"), None);
        a.parts.push(part.clone());
        assert_eq!(a.review_part(&name), None);
        a.parts.pop();
        part.name = "DEMO-REVIEW".into();
        a.parts.push(part);
        let questions = (0..12).map(|k| jobfile::Question {
            part: name.clone(), contours: vec![1, 3], text: format!("Check number {}", k + 1)
        }).collect();
        a.review = Some(jobfile::Review { questions });
        let ctx = egui::Context::default();
        let frame = |app: &mut App| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(682.0, 462.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.review_banner(ui));
            out.textures_delta.clear();
            ui_parts::shown_text(&out)
        };
        let closed = frame(&mut a);
        assert!(closed.contains("Questions") && closed.contains("12") && closed.contains("Check number 1"), "{closed}");
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("review_demo"), true));
        frame(&mut a);
        let open = frame(&mut a);
        assert!(open.contains("Inspect part") && open.contains("Contours 1, 3") && open.contains("Check number 2"), "{open}");
        a.open_part(a.review_part(&name).unwrap());
        assert_eq!(a.review.as_ref().unwrap().questions.len(), 12);
    }

    #[test]
    fn a_job_an_agent_prepared_waits_until_the_programmer_marks_it_reviewed() {
        // AG10, AG11: the agent leaves a question; the window shows it and
        // only its Mark as reviewed lets the agent write the programs.
        let dir = crate::testdir::TestDir::made("review_bar");
        let file = dir.join("DEMO-001.snjob");
        let jp = file.to_str().unwrap();
        let mut ctx = engine::Ctx::builtin();
        ctx.library_dir = dir.join("no-library");
        let mut s = engine::session::Session::new(ctx);
        use serde_json::json as j;
        s.call("new", Some(jp), &j!({"w": 1000, "h": 500, "thickness": 3})).unwrap();
        s.call("add-shape", None, &j!({"shape": "rectangle", "w": 100, "h": 50, "qty": 2, "name": "DEMO-PLATE"})).unwrap();
        s.call("nest", None, &j!({"stock": "off"})).unwrap();
        s.call("work-order", None, &j!({"mode": "ask", "part": 1, "question": "Is the slot a mark?"})).unwrap();

        let mut a = App::new(None);
        a.cfg.library_dir = dir.join("no-library").display().to_string();
        a.open_job_file(&file);
        assert_eq!(a.review.as_ref().map(|r| r.questions.len()), Some(1), "{}", a.status);
        // The bar draws with the question on it.
        let ectx = egui::Context::default();
        ectx.run_ui(egui::RawInput::default(), |ui| a.review_banner(ui)).textures_delta.clear();

        // A second question from the agent reaches the open window.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        s.call("work-order", None, &j!({"mode": "ask", "part": 1, "question": "Which side takes the part number?"})).unwrap();
        a.disk_poll = -10.0;
        a.watch_job_file(&ectx);
        assert_eq!(a.review.as_ref().map(|r| r.questions.len()), Some(2), "{}", a.status);
        let out = dir.join("cnc");
        assert!(s.call("export", None, &j!({"dir": out.to_str().unwrap()})).is_err_and(|e| e.contains("waits for a programmer's review")));

        a.mark_reviewed();
        assert!(a.review.is_none() && a.status.contains("marked as reviewed and saved"), "{}", a.status);
        assert!(jobfile::load(&file).unwrap().review.is_none(), "the file still waits");
        // Switching jobs and back keeps it reviewed.
        let k = a.cur_job;
        a.new_job();
        a.open_job(k);
        assert!(a.review.is_none());
        s.call("leads", None, &j!({"mode": "machine"})).unwrap();
        s.call("export", None, &j!({"dir": out.to_str().unwrap()})).unwrap();
    }

    #[test]
    fn new_job_leaves_the_open_job_and_its_file_alone() {
        // New job (ribbon and quick access) starts a job of its own: Save
        // must not write the new job over the file of the one that was open.
        let dir = crate::testdir::TestDir::made("new_job_own_file");
        let mut a = App::new(None);
        a.cfg.library_dir = dir.join("no-library").display().to_string();
        a.add_part(Shape::Rectangle);
        let file = dir.join("DEMO-001.snjob");
        a.save_job_to(&file);
        assert_eq!(a.job_path.as_deref(), Some(file.as_path()), "{}", a.status);
        let (old, jobs, parts) = (a.cur_job, a.jobs.len(), a.parts.len());
        a.new_job();
        assert_eq!(a.jobs.len(), jobs + 1, "the open job was emptied in place");
        assert!(a.parts.is_empty() && a.job_path.is_none() && a.job_link.is_none(), "the new job kept the old job's file");
        a.store_job();
        assert_eq!(a.jobs[old].parts.len(), parts, "the old job lost its parts");
        assert!(a.jobs[old].file.as_ref().is_some_and(|l| l.path == file), "the old job lost its file");
    }

    #[test]
    fn the_window_says_when_a_library_part_is_a_newer_versions_and_when_it_cant_add_parts() {
        // S4 (UP9, UP7).
        let dir = crate::testdir::TestDir::new("newer_part_window");
        let (newer, lib) = newer_shop(&dir);
        let at_newer = crate::library::Library::at(&lib, &shared::Who::new("sam", "PC-A"), &shared::Clock::at(1_794_216_000)).on_version(&newer);
        let id = at_newer.save_product(&engine::shape_part(Shape::Rectangle, 1, 0), "Acme", 0, 3.0, crate::library::SaveTo::New).unwrap().id;
        let mut a = App::new(None);
        a.cfg.library_dir = lib.display().to_string();
        a.add_library_product(id);
        let why = format!("Made by version {newer}. Update this PC: the shop is on {newer}.");
        assert!(a.status.contains("read-only on this PC") && a.status.contains(&why), "{}", a.status);
        // Adding the job's parts to a Library whose list the newer version
        // wrote: refused, and said.
        a.add_part(Shape::Rectangle);
        a.parts.last_mut().unwrap().name = "DEMO-NEW".into();
        a.add_products_to_library();
        assert!(a.status.contains("0 product(s) added") && a.status.contains("Not added: ") && a.status.contains(&why), "{}", a.status);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn adding_products_refuses_two_parts_of_one_reference() {
        // LIB-4, PK1: one library part per reference, as for agents.
        let dir = crate::testdir::TestDir::made("add_products_same_name");
        let lib = dir.join("Library");
        crate::library::create(&lib).unwrap();
        let mut a = App::new(None);
        a.cfg.library_dir = lib.display().to_string();
        a.parts.clear();
        for _ in 0..2 {
            a.add_part(Shape::Rectangle);
            a.parts.last_mut().unwrap().name = "DEMO-BRK".into();
        }
        a.add_products_to_library();
        assert!(a.status.contains("Parts 1 and 2 are both 'DEMO-BRK'. Nothing was saved."), "{}", a.status);
        let products = a.library().map(|l| l.entries().into_iter().filter(|e| e.kind == crate::library::Kind::Product).count()).unwrap_or(0);
        assert_eq!(products, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_newer_save_that_changes_only_the_version_makes_the_open_job_read_only() {
        // S7 (UP9): the file watcher takes the version from the same read as
        // the job.
        let dir = crate::testdir::TestDir::new("newer_stamp_watch");
        let (newer, lib) = newer_shop(&dir);
        let path = dir.join("DEMO-001.snjob");
        let mut a = App::new(None);
        a.cfg.library_dir = lib.display().to_string();
        a.save_job_to(&path);
        assert!(a.read_only().is_none(), "{}", a.status);
        // The window takes the file as it is now as its own.
        if let (Some(l), Ok(j)) = (a.job_link.as_mut(), jobfile::load(&path)) {
            l.disk_sig = engine::imports::job_sig(&j);
        }
        // A newer version saves it again, changing nothing but the version.
        std::thread::sleep(std::time::Duration::from_millis(30));
        let text = std::fs::read_to_string(&path).unwrap();
        let stamp = format!("\"program_version\": \"{}\"", updates::VERSION);
        assert!(text.contains(&stamp), "{text}");
        std::fs::write(&path, text.replacen(&stamp, &format!("\"program_version\": \"{newer}\""), 1)).unwrap();
        a.disk_poll = -10.0;
        a.watch_job_file(&egui::Context::default());
        assert!(a.read_only().is_some_and(|w| w.contains(&newer)), "{:?} {}", a.read_only(), a.status);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_job_a_newer_version_saved_opens_read_only_in_the_window_and_is_never_saved() {
        // UP7, UP8, UP9: the window on this PC's own version; the job and the
        // shop's version are one major release ahead.
        let major: u64 = updates::VERSION.split('.').next().unwrap().parse().unwrap();
        let newer = format!("{}.0.0", major + 1);
        let dir = crate::testdir::TestDir::new("read_only_window");
        let lib = dir.join("library");
        crate::library::create(&lib).unwrap();
        engine::shop::start(&lib, "Acme", &shared::Who::new("sam", "PC-A"), &shared::Clock::at(1_794_216_000), &newer).unwrap();
        let f = lib.join(shop::FILE);
        let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        v[shop::SHOP_VERSION] = serde_json::json!(newer);
        std::fs::write(&f, v.to_string()).unwrap();
        let src = dir.join("DEMO-001.snjob");
        jobfile::save_under(&src, &jobfile::JobFile::new_job("DEMO-001", engine::default_spec()), &shared::Versions::this(&newer), jobfile::save_lock(&lib).unwrap().as_ref()).unwrap();
        let bytes = std::fs::read(&src).unwrap();
        let mut a = App::new(None);
        a.cfg.library_dir = lib.display().to_string();
        a.open_job_file(&src);
        let why = format!("Made by version {newer}. Update this PC: the shop is on {newer}.");
        assert_eq!(a.read_only().as_deref(), Some(why.as_str()));
        assert!(a.status.contains("read-only") && a.status.contains(&why), "{}", a.status);
        // Save, Save as and Save to library are refused, saying why.
        a.save_job_to(&src);
        assert!(a.status.starts_with("Not saved: this job is read-only on this PC.") && a.status.contains(&why), "{}", a.status);
        a.save_job_to(&dir.join("DEMO-001 copy.snjob"));
        assert!(!dir.join("DEMO-001 copy.snjob").exists());
        a.save_job_to_library();
        assert!(a.status.contains("read-only") && a.status.contains(&why), "{}", a.status);
        assert!(crate::library::Library::at(&lib, &a.who, &a.clock).entries().is_empty(), "it was saved into the Library");
        assert_eq!(std::fs::read(&src).unwrap(), bytes, "the window wrote over the newer job");
        // Another job, opened after it, isn't read-only.
        a.new_job_in_week("W12".into());
        assert_eq!(a.read_only(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_nesting_by_group_stays_one_when_the_window_saves_the_job() {
        // JS13: the job keeps whether its last Nest all nested by group,
        // through the window's opening, switching and saving, until the
        // window nests it again; undo brings it back.
        let dir = crate::testdir::TestDir::made("zoned_kept");
        let src = dir.join("DEMO-002.snjob");
        let j = jobfile::JobFile { zoned: Some(true), ..jobfile::JobFile::new_job("DEMO-002", engine::default_spec()) };
        jobfile::save(&src, &j).unwrap();
        let mut a = App::new(None);
        a.open_job_file(&src);
        let mine = a.cur_job;
        a.open_job(0);
        a.open_job(mine);
        let out = dir.join("DEMO-002-saved.snjob");
        a.save_job_to(&out);
        assert_eq!(jobfile::load(&out).unwrap().zoned, Some(true));
        a.group_nest = false;
        a.run_nesting();
        assert_eq!(a.current_jobfile().zoned, Some(false));
        a.undo();
        assert_eq!(a.zoned, Some(true));
    }

    #[test]
    fn a_job_whose_material_isnt_in_the_list_keeps_its_name_saved_from_the_window() {
        // Invariant 3, MA17: a job in a material this PC's list doesn't have
        // shows `?`, and the window saves it back with the name it came with,
        // to a file and to the Library, after switching jobs too.
        let dir = crate::testdir::TestDir::made("unknown_material");
        let src = dir.join("DEMO-904.snjob");
        let mut j = jobfile::JobFile::new_job("DEMO-904", engine::default_spec());
        j.spec.material = 41;
        j.material_name = "DEMO 904L".into();
        jobfile::save(&src, &j).unwrap();
        let mut a = App::new(None);
        a.open_job_file(&src);
        assert_eq!((a.spec.material, engine::material::name_or(a.spec.material, "?")), (41, "?".to_string()));
        let mine = a.cur_job;
        a.open_job(0);
        a.open_job(mine);
        let out = dir.join("DEMO-904-saved.snjob");
        a.save_job_to(&out);
        let saved = jobfile::load(&out).unwrap();
        assert_eq!((saved.spec.material, saved.material_name.as_str()), (41, "DEMO 904L"));
        assert_eq!(a.current_jobfile().material_name, "DEMO 904L", "the Library save's job");
        // Taking a stock sheet in another material the list doesn't have:
        // the job takes the sheet's material and its name, never the name
        // it was opened with.
        let lib = dir.join("library");
        crate::library::create(&lib).unwrap();
        a.cfg.library_dir = lib.display().to_string();
        let mut it = stock::Item::sheet("DEMO-2205-S1", 42, 4.0, 2000.0, 1000.0, 1);
        it.material_name = "DEMO 2205".into();
        stock::Stock::update(&a.library_at(), |s| s.add_sheet(it, true)).unwrap();
        a.use_stock_switching("DEMO-2205-S1");
        assert_eq!(a.spec.material, 42, "{}", a.status);
        a.save_job_to(&out);
        let saved = jobfile::load(&out).unwrap();
        assert_eq!((saved.spec.material, saved.material_name.as_str()), (42, "DEMO 2205"));
        // A job in a material the list has is saved with the list's name.
        a.spec.material = 1;
        a.save_job_to(&out);
        assert_eq!(jobfile::load(&out).unwrap().material_name, "Stainless steel");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// SH5: `--shop-demo` never touches a real Library: outside a screenshot
    /// run it does nothing at all, and its Library is always a temporary one
    /// of its own, never the configured one.
    #[test]
    fn the_shop_demo_never_touches_a_real_library() {
        let lib = crate::testdir::TestDir::new("shop_demo_real");
        crate::library::create(&lib).unwrap();
        let mut a = App::new(None);
        a.cfg.library_dir = lib.display().to_string();
        a.demo_shop("");
        assert!(!lib.join(crate::shop::FILE).exists() && !lib.join(crate::shop::PCS).exists(), "the demo made a shop in the configured Library");
        // Its own folder is made fresh for the run: never one already there.
        let demo = settings_ui::shop_demo_dir().unwrap();
        let fresh = demo.parent().unwrap().to_path_buf();
        assert!(fresh.starts_with(std::env::temp_dir()) && demo != *lib);
        assert_eq!(std::fs::read_dir(&fresh).unwrap().count(), 0, "the demo's folder wasn't made fresh");
        a.cfg.library_dir = demo.display().to_string();
        a.demo_shop("");
        assert!(!demo.exists(), "the demo ran outside a screenshot run");
        // Two allocations are two new, empty folders; one already there,
        // with someone's files in it, is never used or emptied.
        let (one, two) = (settings_ui::new_temp_folder("nestpro-test-alloc").unwrap(), settings_ui::new_temp_folder("nestpro-test-alloc").unwrap());
        assert_ne!(one, two);
        std::fs::write(one.join("keep.txt"), "someone's").unwrap();
        let three = settings_ui::new_temp_folder("nestpro-test-alloc").unwrap();
        assert!(three != one && one.join("keep.txt").is_file());
        for d in [&fresh, &one, &two, &three] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// A window as kim on PC-B whose Library is a shop Acme (admin PC-A),
    /// in a new folder named after `tag`.
    fn shop_window(tag: &str) -> (App, crate::testdir::TestDir) {
        use crate::shared::{Clock, Who};
        let d = crate::testdir::TestDir::new(&format!("add_pc_{tag}"));
        let lib = d.join("Nesting");
        crate::library::create(&lib).unwrap();
        crate::engine::shop::start(&lib, "Acme", &Who::new("sam", "PC-A"), &Clock::pc(), "0.1.0").unwrap();
        let mut a = App::new(None);
        a.cfg.library_dir = lib.display().to_string();
        a.who = Who::new("kim", "PC-B");
        (a, d)
    }

    /// Wait for this PC's background add to finish.
    fn wait_added(a: &mut App) {
        let t = std::time::Instant::now();
        while a.poll_add_this_pc() {
            assert!(t.elapsed() < std::time::Duration::from_secs(20), "adding this PC never finished");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// A folder this PC can only read (unix, not as root).
    #[cfg(unix)]
    fn read_only(p: &std::path::Path) -> bool {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o555)).unwrap();
        std::fs::write(p.join("probe"), "").is_err()
    }

    #[cfg(unix)]
    fn writable(p: &std::path::Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// SH4: Add this PC never makes the window wait for the write lock: it
    /// runs in the background and its answer comes in later.
    #[test]
    fn add_this_pc_never_waits_for_the_lock() {
        let (mut a, d) = shop_window("lock");
        let lib = a.library_dir();
        let lock = lib.join(crate::shared::LOCK_FILE);
        std::fs::write(&lock, r#"{"user":"lee","pc":"PC-C","process":1,"since":0,"token":"PC-C-token"}"#).unwrap();
        let t = std::time::Instant::now();
        a.add_this_pc(true);
        assert!(t.elapsed() < std::time::Duration::from_secs(1), "Add this PC waited for the lock");
        assert!(a.poll_add_this_pc(), "it should still be waiting for the lock");
        std::fs::remove_file(&lock).unwrap();
        wait_added(&mut a);
        assert_eq!(a.setui.shop_unrecorded, None);
        assert_eq!(a.setui.shop_note.as_ref().map(|n| n.0), Some(true), "{:?}", a.setui.shop_note);
        assert!(crate::shop::records(&lib).unwrap().iter().any(|p| p.pc == "PC-B"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// SH4: when this PC can't bring its row up to date as the program opens
    /// (though it is listed from before), the failure is kept for the PCs
    /// card until a try works.
    #[cfg(unix)]
    #[test]
    fn a_failed_add_at_start_up_is_kept_until_a_try_works() {
        let (mut a, d) = shop_window("startup");
        let lib = a.library_dir();
        a.add_this_pc(false);
        wait_added(&mut a);
        assert!(crate::shop::records(&lib).unwrap().iter().any(|p| p.pc == "PC-B"));
        let pcs = lib.join(crate::shop::PCS);
        if read_only(&pcs) {
            a.add_this_pc(false);
            wait_added(&mut a);
            assert!(a.setui.shop_unrecorded.as_deref().is_some_and(|e| e.contains("PC-B couldn't be added")), "{:?}", a.setui.shop_unrecorded);
        }
        writable(&pcs);
        a.add_this_pc(true);
        wait_added(&mut a);
        assert_eq!(a.setui.shop_unrecorded, None, "a try that worked clears the failure");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// SH1, SH4: Start the shop in Settings keeps the failure too, when this
    /// PC can't be added to the new shop's PCs list.
    #[cfg(unix)]
    #[test]
    fn start_the_shop_keeps_why_this_pc_isnt_listed() {
        let d = crate::testdir::TestDir::new("start_here");
        let lib = d.join("Nesting");
        crate::library::create(&lib).unwrap();
        let pcs = lib.join(crate::shop::PCS);
        std::fs::create_dir(&pcs).unwrap();
        let mut a = App::new(None);
        a.cfg.library_dir = lib.display().to_string();
        a.who = crate::shared::Who::new("kim", "PC-B");
        if read_only(&pcs) {
            a.start_shop_here("Acme");
            assert!(lib.join(crate::shop::FILE).is_file(), "the shop wasn't started");
            assert!(a.setui.shop_unrecorded.as_deref().is_some_and(|e| e.contains("PC-B couldn't be added")), "{:?}", a.setui.shop_unrecorded);
        }
        writable(&pcs);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// SH4: Add this PC on a Library that is no shop (any more) says no
    /// success: only a record written counts.
    #[test]
    fn adding_this_pc_to_a_library_that_is_no_shop_says_no_success() {
        let (mut a, d) = shop_window("plain");
        let plain = d.join("Plain");
        crate::library::create(&plain).unwrap();
        a.cfg.library_dir = plain.display().to_string();
        a.add_this_pc(true);
        wait_added(&mut a);
        assert_eq!(a.setui.shop_note.as_ref().map(|n| n.0), Some(false), "{:?}", a.setui.shop_note);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn switching_jobs_keeps_each_jobs_products() {
        let mut a = App::new(None);
        assert!(a.jobs.len() >= 3);
        let first = a.parts.len();
        a.parts[0].qty = 7;
        a.open_job(1);
        assert_eq!(a.parts.len(), a.jobs[1].parts.len());
        assert!(!a.result.sheets.is_empty());
        a.open_job(0);
        assert_eq!(a.parts.len(), first);
        assert_eq!(a.parts[0].qty, 7);
        a.new_job_in_week("W12".into());
        assert!(a.parts.is_empty());
        assert_eq!(a.cur_job, a.jobs.len() - 1);
    }

    /// The window on one made-up machine saved with gas `gas` (number,
    /// name), its Library in a folder that isn't there.
    fn app_on_gas(tag: &str, gas: (u32, &str)) -> (App, crate::testdir::TestDir) {
        let d = crate::testdir::TestDir::made(&format!("newjob_gas_{tag}"));
        let mut a = App::new(None);
        a.cfg.library_dir = d.join("no-library").display().to_string();
        a.cfg.machines = vec![settings::Machine { name: "Demo laser".into(), gas_id: gas.0, gas_name: gas.1.into(), ..Default::default() }];
        a.cfg.active_machine = 0;
        (a, d)
    }

    #[test]
    fn every_job_made_on_screen_starts_with_the_machines_gas() {
        use gas::Gas;
        // GS12: New job (both commands), a job per material from an XML
        // import, and a job opened from programs that name no gas (GS18), on
        // a machine saved with oxygen: each is an oxygen job of its own.
        let (mut a, d) = app_on_gas("oxygen", (3, "Oxygen"));
        a.spec.gas = Some(Gas::Air);
        a.new_job_in_week("W12".into());
        assert_eq!(a.spec.gas, Some(Gas::Oxygen), "New job");
        a.spec.gas = Some(Gas::Air);
        a.new_job();
        assert_eq!(a.spec.gas, Some(Gas::Oxygen), "New job (Home)");
        let xml = d.join("DEMO-ORDER.xml");
        std::fs::write(&xml, "<Import>\n<Product Reference=\"DEMO-1\" Material=\"Mild steel\" Thickness=\"3\" Quantity=\"2\"/>\n<Product Reference=\"DEMO-2\" Material=\"AISI304\" Thickness=\"1.5\" Quantity=\"1\"/>\n</Import>\n").unwrap();
        let n = a.jobs.len();
        a.spec.gas = Some(Gas::Air);
        a.import_xml(&xml);
        a.store_job();
        assert_eq!(a.jobs.len(), n + 2, "one job per material: {}", a.status);
        assert_eq!(a.jobs[n..].iter().map(|j| (j.spec.material, j.spec.gas)).collect::<Vec<_>>(), [(0, Some(Gas::Oxygen)), (1, Some(Gas::Oxygen))], "XML import");
        let set = d.join("DEMONOGAS.SPF");
        std::fs::write(&set, ";ADILAS\r\n;STEEL,1000,500,3\r\n;IDGAS=\r\n;NOMEGAS=\r\nINITNEST\r\nORIG(10,10,0)\r\nN1 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_DEMONOGAS701_spf\"\r\nENDNEST\r\n").unwrap();
        std::fs::write(d.join("DEMONOGAS701.SPF"), "NEXT_L(0,0,0,1,3)\r\nPROFILE\r\nG01 X100. Y0.\r\nG01 X100. Y50.\r\nG01 X0. Y50.\r\nLASTLINE(0,0,0,1,0.,50.,0.,0.,0,0)\r\nENDGEO\r\n").unwrap();
        a.spec.gas = Some(Gas::Air);
        a.open_nesting_file(&set);
        assert_eq!(a.spec.gas, Some(Gas::Oxygen), "programs naming no gas: {}", a.status);
        assert!(a.status.contains("the programs name no gas, so the job starts with the machine's gas, Oxygen"), "{}", a.status);
        // A set that names its gas gives the job that gas, whatever the machine's.
        std::fs::write(&set, ";ADILAS\r\n;STEEL,1000,500,3\r\n;IDGAS=5\r\n;NOMEGAS=H2O\r\nINITNEST\r\nORIG(10,10,0)\r\nN1 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_DEMONOGAS701_spf\"\r\nENDNEST\r\n").unwrap();
        a.open_nesting_file(&set);
        assert_eq!(a.spec.gas, Some(Gas::Water), "programs naming 5 H2O: {}", a.status);
        let _ = std::fs::remove_dir_all(&d);

        // A machine saved as 2 named Oxygen (not the list's pair): new jobs
        // have no gas of their own, and are cut with the machine's as saved.
        let (mut a, d) = app_on_gas("off_list", (2, "Oxygen"));
        a.spec.gas = Some(Gas::Air);
        a.new_job_in_week("W12".into());
        assert_eq!(a.spec.gas, None, "New job");
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod rule_tests {
    use super::*;

    #[test]
    fn duplicate_job_names_follow_the_original_rule() {
        let mut a = App::new(None);
        let base = a.job_name.clone();
        a.copy_job();
        assert_eq!(a.job_name, format!("{base} (1)"));
        a.open_job(0);
        a.copy_job();
        assert_eq!(a.job_name, format!("{base} (2)"));
        // Fill (3)..(9); the tenth copy must be refused.
        for _ in 3..=9 {
            a.open_job(0);
            a.copy_job();
        }
        let before = a.jobs.len();
        a.open_job(0);
        a.copy_job();
        assert_eq!(a.jobs.len(), before);
        assert!(a.status.starts_with("Couldn't copy"));
    }

    #[test]
    fn identical_sheets_are_folded() {
        let mut a = App::new(None);
        a.parts = vec![Part { name: "P".into(), shape: Shape::Rectangle, w: 900.0, h: 900.0, qty: 6, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        a.cfg.stock.equal_sheets = false;
        a.run_nesting();
        let groups = a.sheet_groups();
        let total: usize = groups.iter().map(|g| g.1).sum();
        assert_eq!(total, a.result.sheets.len());
        assert!(groups.len() < a.result.sheets.len());
        // UX10: a copy opened on the nesting screen still has a selected
        // row in Jobs. Looking at it does not change the report's numbering.
        let report = engine::sheet_groups(&a.result, &a.spec);
        a.cur_sheet = (0..total).find(|i| !report.iter().any(|row| row.0 == *i)).unwrap();
        let visible = a.sheet_groups();
        let row = visible.iter().position(|g| g.0 == a.cur_sheet).unwrap();
        assert!(visible[row].1 > 1);
        assert_eq!(visible[row].1, report[row].1);
        assert_eq!(report, engine::sheet_groups(&a.result, &a.spec));
        a.cur_sheet = 0;
        // SR13: with Deal with equal sheets on, Nest all cuts them as the
        // cycles of one sheet; the folded count is the same.
        a.cfg.stock.equal_sheets = true;
        a.run_nesting();
        assert!(a.result.sheets.len() < total, "{} nestings", a.result.sheets.len());
        assert_eq!(a.sheets_cut(), total);
        assert_eq!(a.sheet_groups().iter().map(|g| g.1).sum::<usize>(), total);
        assert_eq!(a.total_placed(), 6);
        assert!(a.sheet_label(0, 0).ends_with(&format!("(×{})", a.runs(0))), "{}", a.sheet_label(0, 0));
    }
}

#[cfg(test)]
mod tech_tests {
    use super::*;

    fn tech_part_index(a: &App) -> usize {
        a.parts.iter().position(|p| p.tech.is_some()).expect("a sample part has technology")
    }

    #[test]
    fn micro_joints_reach_the_program_and_cut_length() {
        let a = App::new(None);
        assert!(a.program_text().contains("MICRO-JOINT"));
        let mut b = App::new(None);
        for p in &mut b.parts {
            p.tech = None;
        }
        b.refresh();
        assert!(!b.program_text().contains("MICRO-JOINT"));
    }

    #[test]
    fn editing_a_tech_part_copy_keeps_the_original() {
        let mut a = App::new(None);
        let i = tech_part_index(&a);
        let n = a.parts.len();
        let original = a.parts[i].clone();
        let mut draft = original.clone();
        draft.w += 20.0;
        a.apply_tech_choice(i, draft, TechChoice::EditCopy);
        assert_eq!(a.parts.len(), n + 1);
        assert_eq!(a.parts[i].w, original.w);
        assert!(a.parts[i].tech.is_some());
        assert!(a.parts[i + 1].tech.is_none());
        assert_eq!(a.parts[i + 1].w, original.w + 20.0);
        // Placed parts still point at the same products.
        for s in &a.result.sheets {
            for p in s {
                assert!(p.part < a.parts.len());
            }
        }
    }

    #[test]
    fn editing_a_tech_part_itself_removes_its_technology() {
        let mut a = App::new(None);
        let i = tech_part_index(&a);
        let mut draft = a.parts[i].clone();
        draft.h += 10.0;
        a.apply_tech_choice(i, draft, TechChoice::EditPart);
        assert!(a.parts[i].tech.is_none());
    }

    #[test]
    fn material_change_can_remove_or_keep_nestings() {
        let mut a = App::new(None);
        let mut s = a.spec.clone();
        s.thickness = 5.0;
        a.apply_spec_change(s.clone(), false);
        assert!(!a.result.sheets.is_empty() && a.stale);
        a.apply_spec_change(s, true);
        assert!(a.result.sheets.is_empty());
    }
}

#[cfg(test)]
mod part_tech_tests {
    use super::*;

    fn square_app(tech: nest::PartTech) -> App {
        let mut a = App::new(None);
        a.parts = vec![Part { name: "S".into(), shape: Shape::Rectangle, w: 200.0, h: 100.0, qty: 1, rotate: false, color: 0, tech: Some(tech), custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        a.run_nesting();
        a
    }

    #[test]
    fn automatic_lead_starts_at_the_corner_nearest_the_position() {
        // Position 9 = top right of the contour box; the machine's table puts a
        // corner lead (type 10) on rectangular parts.
        let a = square_app(nest::PartTech { corner_start: true, position: 9, lead_type: nest::LeadType::Machine, ..Default::default() });
        let c = &a.plans[0].contours[0];
        let pl = a.result.sheets[0][0];
        let top_right = [pl.x + pl.w, pl.y + pl.h];
        assert!((c.points[0][0] - top_right[0]).abs() < 1e-6 && (c.points[0][1] - top_right[1]).abs() < 1e-6);
        // Corrected (AL7): the lead extends the first side
        // (the top, cut right to left) backwards past the corner, not the bisector.
        let d = [c.lead_in[0] - c.points[0][0], c.lead_in[1] - c.points[0][1]];
        assert!(d[0] > 0.0 && d[1].abs() < 1e-6, "{d:?}");
        // Other lead types go in the middle of the side nearest the position.
        let a = square_app(nest::PartTech { corner_start: true, position: 9, ..Default::default() });
        let c = &a.plans[0].contours[0];
        assert!((c.points[0][0] - top_right[0]).abs() < 1e-6 && (c.points[0][1] - (pl.y + pl.h / 2.0)).abs() < 1e-6, "{:?}", c.points[0]);
    }

    #[test]
    fn arc_lead_ends_on_the_contour_and_round_holes_lead_from_the_zone_angle() {
        let mut a = App::new(None);
        a.parts = vec![Part { name: "F".into(), shape: Shape::Flange, w: 200.0, h: 200.0, qty: 1, rotate: false, color: 0, tech: Some(nest::PartTech { lead_type: nest::LeadType::Arc, corner_start: true, ..Default::default() }), custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        a.run_nesting();
        let plan = &a.plans[0];
        // Corrected: a round hole's lead starts on the circle at the position's
        // angle (225° for position 1), kept inside the hole and short of its
        // centre (AL4, AL10), not always pierced at the centre.
        let hole = plan.contours.iter().find(|c| c.inner).unwrap();
        let cc = nest::centroid(&hole.points);
        let r = hole.points.iter().map(|p| ((p[0] - cc[0]).powi(2) + (p[1] - cc[1]).powi(2)).sqrt()).fold(0.0, f64::max);
        let s = hole.points[0];
        let ang = (s[1] - cc[1]).atan2(s[0] - cc[0]).to_degrees().rem_euclid(360.0);
        assert!((ang - 225.0).abs() < 1.0, "{ang}");
        assert!(hole.lead_path.len() > 2, "an arc lead");
        assert!(hole.lead_path.iter().all(|p| ((p[0] - cc[0]).powi(2) + (p[1] - cc[1]).powi(2)).sqrt() <= r + 1e-6));
        let outer = plan.contours.iter().find(|c| !c.inner).unwrap();
        let end = *outer.lead_path.last().unwrap();
        assert!((end[0] - outer.points[0][0]).abs() < 1e-9 && (end[1] - outer.points[0][1]).abs() < 1e-9);
    }

    #[test]
    fn loops_go_on_sharp_corners_and_reach_the_program() {
        let a = square_app(nest::PartTech { loops: true, ..Default::default() });
        let outer = &a.plans[0].contours[0];
        assert_eq!(outer.loops.len(), 3); // four 90° corners; the start corner has the lead
        assert!(a.program_text().contains("( LOOP )"));
    }

    #[test]
    fn joints_by_size_class_follow_the_rule() {
        // Corrected (P7, AM2): each size class gives the fewest
        // and most joints (not counts along X and Y); −1 = the general F121/F122.
        let cfg = nest::AutoJoints { small: [50.0, 50.0], large: [300.0, 300.0], parts: [[0, 0], [-1, -1], [4, 6]], holes: [[1, 2], [-1, -1], [-1, -1]], min: 0, max: 99999 };
        assert_eq!(cfg.limits(40.0, 40.0, false), (0, 0));
        assert_eq!(cfg.limits(40.0, 40.0, true), (1, 2));
        assert_eq!(cfg.limits(200.0, 100.0, false), (0, 99999));
        // 160 mm small part: none allowed. 600 mm medium: one per 100 → 6.
        assert_eq!(cfg.count_for(160.0, 100.0, 40.0, 40.0, false), 0);
        assert_eq!(cfg.count_for(600.0, 100.0, 200.0, 100.0, false), 6);
        // 1500 mm large part: 15 → clamped to 6. Small hole 120 mm: 2 → at most 2.
        assert_eq!(cfg.count_for(1500.0, 100.0, 400.0, 350.0, false), 6);
        assert_eq!(cfg.count_for(120.0, 100.0, 40.0, 40.0, true), 2);
        assert_eq!(nest::AutoJoints::default().count_for(400.0, 100.0, 150.0, 50.0, false), 4);
    }
}

#[cfg(test)]
mod part_view_tests {
    use super::*;

    #[test]
    fn opening_a_part_builds_the_set_and_steps_through_it() {
        let mut a = App::new(None);
        let n = a.parts.len();
        a.open_scope = OpenScope::All;
        a.open_part(2);
        assert!(a.screen == Screen::Part);
        assert!(a.tab == Tab::Home, "the Drawing module opens on its Home tab");
        assert_eq!(a.open_set.len(), n);
        assert_eq!(a.shown_part(), Some(2));
        a.open_part_step(1);
        assert_eq!(a.sel_part, Some(3));
        a.open_part_step(-2);
        assert_eq!(a.sel_part, Some(1));
        a.open_scope = OpenScope::Selected;
        a.open_part(4);
        assert_eq!(a.open_set, vec![4]);
    }
}

#[cfg(test)]
mod element_tests {
    use super::*;

    fn rect_app() -> App {
        let mut a = App::new(None);
        a.parts = vec![Part { name: "R".into(), shape: Shape::Rectangle, w: 200.0, h: 100.0, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        a.run_nesting();
        a.open_scope = OpenScope::Selected;
        a.open_part(0);
        a
    }

    fn pick(a: &mut App, which: &[usize]) {
        let el = nest::elements_of(&a.parts[0].geometry());
        a.sel_elem_info = which.iter().map(|&i| (el[i].contour, el[i].kind, el[i].length, el[i].midpoint())).collect();
        a.sel_elems = which.to_vec();
    }

    #[test]
    fn a_rectangle_has_four_lines_and_a_disc_one_circle() {
        let a = rect_app();
        let el = nest::elements_of(&a.parts[0].geometry());
        assert_eq!(el.len(), 4);
        assert!(el.iter().all(|e| e.kind == nest::ElemKind::Line));
        assert!((el[0].length - 200.0).abs() < 1e-9 && (el[1].length - 100.0).abs() < 1e-9);
        assert_eq!(el[0].midpoint(), [100.0, 0.0]);
        let disc = Part { name: "D".into(), shape: Shape::Disc, w: 100.0, h: 100.0, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] };
        let de = nest::elements_of(&disc.geometry());
        assert!(de.iter().any(|e| e.kind == nest::ElemKind::Circle));
    }

    #[test]
    fn capture_picks_the_nearest_and_breaks_ties_by_the_nearer_start() {
        let a = rect_app();
        let el = nest::elements_of(&a.parts[0].geometry());
        assert_eq!(partview::capture(&el, [60.0, 1.0], 2.0), Some(0));
        assert_eq!(partview::capture(&el, [60.0, 50.0], 2.0), None);
        // On the corner (200, 0) both the bottom and right lines are at distance 0:
        // the right line starts there, so it wins.
        assert_eq!(partview::capture(&el, [200.0, 0.0], 2.0), Some(1));
    }

    #[test]
    fn lead_on_element_starts_the_cut_in_the_middle_of_the_line() {
        let mut a = rect_app();
        pick(&mut a, &[0]);
        a.lead_on_element();
        let t = a.parts[0].tech.unwrap();
        assert_eq!(t.starts[0], Some((0, [100.0, 0.0])));
        let pl = a.result.sheets[0][0];
        let c = a.plans[0].contours.iter().find(|c| !c.inner).unwrap();
        assert!((c.points[0][0] - (pl.x + 100.0)).abs() < 1e-6 && (c.points[0][1] - pl.y).abs() < 1e-6, "{:?} vs {:?}", c.points[0], (pl.x, pl.y));
        // Picking again on the same contour replaces the start.
        pick(&mut a, &[1]);
        a.lead_on_element();
        let t = a.parts[0].tech.unwrap();
        assert_eq!(t.starts.iter().flatten().count(), 1);
        assert_eq!(t.starts[0], Some((0, [200.0, 50.0])));
    }

    #[test]
    fn lead_here_on_the_right_click_ring_starts_the_cut_exactly_there() {
        // LE10: not by thirds like On element (LP3), but at the spot itself.
        let mut a = rect_app();
        pick(&mut a, &[0]);
        a.sel_pick = Some((0, [37.0, 1.0]));
        a.lead_here();
        let plan = cnc::plan_part(&a.parts, 0, &a.spec);
        let c = plan.contours.iter().find(|c| !c.inner).unwrap();
        assert_eq!(c.lead_spots[0].frame.0, [37.0, 0.0], "{}", a.status);
        assert!(c.lead_path.len() > 1, "{}", a.status);
    }

    #[test]
    fn the_ribbons_holes_and_outline_choice_limits_auto_and_delete_lead_ins() {
        // LE12, from the ribbon: Delete lead-ins on the outline leaves the holes' leads.
        let mut a = rect_app();
        a.parts[0].shape = Shape::PlateHole;
        a.parts[0].h = 150.0;
        a.sel_part = Some(0);
        a.tech_all = false;
        a.lead_choice = nest::LeadType::Line;
        a.auto_leads();
        a.lead_scope = nest::LeadScope::Outline;
        a.edit_tech("Lead-ins removed", |t, h| crate::engine::TechEdit::DeleteLeads(nest::LeadScope::Outline).apply(t, h));
        let plan = cnc::plan_part(&a.parts, 0, &a.spec);
        assert!(plan.contours.iter().all(|c| (c.lead_path.len() > 1) == c.inner), "{:?}", a.parts[0].tech);
        a.auto_leads();
        let plan = cnc::plan_part(&a.parts, 0, &a.spec);
        assert!(plan.contours.iter().all(|c| c.lead_path.len() > 1));
        assert_eq!(a.parts[0].tech.unwrap().outline_leads.auto, Some((nest::LeadType::Line, 1)));
    }

    #[test]
    fn a_lead_goes_by_the_third_of_the_line_that_was_clicked() {
        // LP3: first third → 2·tol + overlap from the start,
        // last third → length − 2·tol − overlap, middle → (length − overlap) / 2.
        let mut a = rect_app();
        a.parts[0].tech = Some(nest::PartTech { overlap: 0.5, ..Default::default() });
        pick(&mut a, &[0]);
        a.sel_pick = Some((0, [20.0, 3.0]));
        a.lead_on_element();
        let s = a.parts[0].tech.unwrap().starts[0].unwrap().1;
        assert!((s[0] - 0.52).abs() < 1e-9 && s[1].abs() < 1e-9, "{s:?}");
        a.sel_pick = Some((0, [190.0, 0.0]));
        a.lead_on_element();
        let s = a.parts[0].tech.unwrap().starts[0].unwrap().1;
        assert!((s[0] - (200.0 - 0.02 - 0.5)).abs() < 1e-9, "{s:?}");
        a.sel_pick = Some((0, [100.0, 0.0]));
        a.lead_on_element();
        assert!((a.parts[0].tech.unwrap().starts[0].unwrap().1[0] - 99.75).abs() < 1e-9);
        // A click on another element (stale after a box selection) is ignored:
        // the lead goes in the element's middle (E4).
        a.sel_pick = Some((2, [20.0, 3.0]));
        a.lead_on_element();
        assert!((a.parts[0].tech.unwrap().starts[0].unwrap().1[0] - 100.0).abs() < 1e-9);
        // Too short: not longer than 4 × 0.01 + overlap.
        let e = nest::Element { contour: 0, kind: nest::ElemKind::Line, pts: vec![[0.0, 0.0], [0.5, 0.0]], length: 0.5 };
        assert_eq!(e.lead_point(Some([0.1, 0.0]), 0.46, nest::LEAD_LINEAR_TOL), None);
        assert!(e.lead_point(Some([0.1, 0.0]), 0.4, nest::LEAD_LINEAR_TOL).is_some());
    }

    #[test]
    fn short_elements_are_refused_and_joints_go_on_each_selected_element() {
        let mut a = rect_app();
        a.parts[0].tech = Some(nest::PartTech { lead_in: 150.0, ..Default::default() });
        pick(&mut a, &[1]); // 100 mm line, 150 mm lead
        a.lead_on_element();
        assert!(a.parts[0].tech.unwrap().starts.iter().all(|s| s.is_none()));
        pick(&mut a, &[0, 2]);
        a.joint_on_elements();
        assert_eq!(a.parts[0].tech.unwrap().joint_picks.iter().flatten().count(), 2);
        let c = a.plans[0].contours.iter().find(|c| !c.inner).unwrap();
        assert_eq!(c.joints.len(), 2);
    }
}

#[cfg(test)]
mod text_tests {
    use super::*;

    #[test]
    fn marking_texts_reach_the_plan_and_program_but_notes_do_not() {
        let mut a = App::new(None);
        let mk = |kind| nest::PartText { text: "AB1".into(), at: [10.0, 10.0], height: 10.0, angle: 0.0, curve: 0.0, kind };
        a.parts = vec![Part { name: "P".into(), shape: Shape::Rectangle, w: 200.0, h: 100.0, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![mk(nest::TextKind::Note)], group: String::new(), erp: vec![], bevels: vec![] }];
        a.run_nesting();
        assert!(a.plans[0].paths.is_empty(), "notes are not machined");
        a.parts[0].texts = vec![mk(nest::TextKind::Mark)];
        a.refresh();
        assert!(!a.plans[0].paths.is_empty());
        assert!(a.plans[0].mark_len > 0.0);
        assert!(a.program_text().contains("M10"));
        // Text added from the ribbon lands inside the part.
        a.sel_part = Some(0);
        a.add_text_to_targets("#REF", 8.0, nest::TextKind::Special);
        let t = a.parts[0].texts.last().unwrap();
        assert!(t.at[0] >= 0.0 && t.at[0] + font::width(&t.text, t.height) <= 200.0);
    }

    #[test]
    fn dxf_text_on_a_mark_layer_becomes_a_marking_text() {
        let src = "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\nCUT\n90\n4\n70\n1\n10\n0\n20\n0\n10\n100\n20\n0\n10\n100\n20\n50\n10\n0\n20\n50\n0\nTEXT\n8\nMARK\n10\n10\n20\n10\n40\n6\n1\nPN-7\n0\nTEXT\n8\nCUT\n10\n10\n20\n30\n40\n4\n1\nnote\n0\nENDSEC\n0\nEOF\n";
        let d = dxf::read(src).unwrap();
        let mut roles = std::collections::BTreeMap::new();
        roles.insert("CUT".to_string(), dxf::LayerRole::Cut);
        roles.insert("MARK".to_string(), dxf::LayerRole::Mark);
        let (g, _) = dxf::build(&d, &roles).unwrap();
        assert_eq!(g.texts.len(), 2);
        let mark = g.texts.iter().find(|t| t.text == "PN-7").unwrap();
        assert_eq!(mark.kind, nest::TextKind::Mark);
        assert_eq!(mark.height, 6.0);
        assert_eq!(g.texts.iter().find(|t| t.text == "note").unwrap().kind, nest::TextKind::Note);
    }
}

#[cfg(test)]
mod screenshot_settings_tests {
    use super::*;

    /// A screenshot run (`--screenshot`) changes settings in memory only:
    /// `--machine-gas` sets the machine's gas, and opening a job
    /// (`--open-job`) puts it on the recent list, but the settings file stays
    /// as it was (GS17). Without `--screenshot`, opening a job still saves
    /// the recent list.
    #[test]
    fn a_screenshot_run_never_saves_the_settings() {
        // Alone in a process of its own: every test of a run shares one
        // settings file, and another test could write it meanwhile.
        if std::env::var_os("NESTPRO_SHOT_SETTINGS_CHILD").is_none() {
            let name = "screenshot_settings_tests::a_screenshot_run_never_saves_the_settings";
            let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", name, "--test-threads=1"]).env("NESTPRO_SHOT_SETTINGS_CHILD", "1").output().unwrap();
            let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            assert!(out.status.success() && said.contains("1 passed"), "{said}");
            return;
        }
        let file = settings::AppSettings::file();
        settings::AppSettings::default().save_to(&file).unwrap();
        let before = std::fs::read_to_string(&file).unwrap();
        let dir = file.parent().unwrap().join("jobs");
        std::fs::create_dir_all(&dir).unwrap();
        let job = dir.join("DEMO-SHOT.snjob");
        jobfile::save(&job, &jobfile::JobFile::new_job("DEMO-SHOT", engine::default_spec())).unwrap();
        // A screenshot run: --machine-gas=2:Oxygen, then --open-job.
        let mut a = App::new(Some(dir.join("shot.png")));
        let m = &mut a.cfg.machines[a.cfg.active_machine];
        m.gas_id = 2;
        m.gas_name = "Oxygen".into();
        a.apply_settings(true);
        a.open_job_file(&job);
        assert_eq!(a.cfg.recent_jobs.first(), Some(&job.display().to_string()), "the recent list changes in memory");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before, "a screenshot run wrote the settings file");
        // Launched for real, opening a job saves the recent list as before.
        let mut b = App::new(None);
        b.open_job_file(&job);
        let now = settings::AppSettings::read_from(&file).unwrap();
        assert_eq!(now.recent_jobs.first(), Some(&job.display().to_string()));
        assert_eq!((now.machines[0].gas_id, now.machines[0].gas_name.as_str()), (1, "Nitrogen"), "the machine's gas as saved");
    }

    /// A sample job nested on small sheets, so it has several.
    fn several_sheets() -> App {
        let mut a = App::new(None);
        a.spec.w = 700.0;
        a.spec.h = 500.0;
        a.run_nesting();
        assert!(a.result.sheets.len() >= 3, "{}", a.status);
        a
    }

    /// Every sheet's kept plan written out, and the plans made afresh.
    fn kept_and_fresh(a: &App) -> (Vec<String>, Vec<String>) {
        let fresh = engine::plans(&a.parts, &a.result.sheets, &a.result.formats, &a.spec, &a.manual_cuts);
        (a.plans.iter().enumerate().map(|(k, p)| tests::plan_print(a, k, p)).collect(), fresh.iter().enumerate().map(|(k, p)| tests::plan_print(a, k, p)).collect())
    }

    fn same_as_fresh(a: &App, what: &str) {
        let (kept, fresh) = kept_and_fresh(a);
        assert_eq!(kept.len(), a.result.sheets.len(), "{what}");
        for k in 0..kept.len() {
            assert_eq!(kept[k], fresh[k], "{what}: sheet {}", k + 1);
        }
    }

    fn plan_ptrs(a: &App) -> Vec<*const cnc::SheetPlan> {
        a.plans.iter().map(std::sync::Arc::as_ptr).collect()
    }

    /// The shown sheet's program as `refresh` made it before it was made
    /// only when read.
    fn program_now(a: &App) -> String {
        match (a.result.sheets.get(a.cur_sheet), a.plans.get(a.cur_sheet)) {
            (Some(_), Some(_)) if a.post.refusal().is_some() => format!("( NO PROGRAM: {} )", a.post.refusal().unwrap_or_default().replace(['(', ')'], "")),
            (Some(s), Some(pl)) => engine::program(a.cur_sheet + 1, &a.parts, s, &a.cur_spec(), pl, a.cut_list(), &a.remnant_marks(a.cur_sheet), &a.post, a.cfg.stock.line.edge_offset, nest::runs_at(&a.result.formats, a.cur_sheet)),
            _ => "( NO SHEET NESTED )".into(),
        }
    }

    #[test]
    fn the_program_text_names_the_material_as_the_list_was_at_the_refresh() {
        let mut a = several_sheets();
        a.select_sheet(1);
        let at_refresh = program_now(&a);
        let old = engine::material::current();
        // Another PC renames the job's material; the list is installed
        // without a refresh, and only then is the program panel opened.
        let mut renamed = (*old).clone();
        let m = renamed.materials.iter_mut().find(|m| m.id == a.spec.material).expect("the job's material is listed");
        m.name = "Renamed grade".into();
        engine::material::install(renamed);
        let now = program_now(&a);
        let shown = a.program_text().to_string();
        engine::material::install((*old).clone());
        assert_ne!(now, at_refresh, "the header names the material");
        assert_eq!(shown, at_refresh, "the text is the one the refresh would have made");
    }

    #[test]
    fn an_omax_program_text_carries_the_date_of_the_refresh() {
        let mut a = several_sheets();
        a.post.omax = true;
        let t0 = format!("{:.8}", crate::omax::date_now());
        a.refresh();
        let t1 = format!("{:.8}", crate::omax::date_now());
        std::thread::sleep(std::time::Duration::from_millis(50));
        let late = format!("{:.8}", crate::omax::date_now());
        let text = a.program_text().to_string();
        // The file drops the date's trailing zeros; put them back to compare.
        let date = text.lines().filter_map(|l| l.trim().parse::<f64>().ok()).map(|v| format!("{v:.8}")).find(|d| d.len() == t0.len() && (d.as_bytes()[..5] == t0.as_bytes()[..5] || d.as_bytes()[..5] == t1.as_bytes()[..5])).expect("the date line");
        assert!(t0.as_str() <= date.as_str() && date.as_str() <= t1.as_str(), "{t0} <= {date} <= {t1}");
        assert!(date < late, "made at the refresh, not when read");
        let s = &a.result.sheets[a.cur_sheet];
        let again = engine::program_dated(a.cur_sheet + 1, &a.parts, s, &a.cur_spec(), &a.plans[a.cur_sheet], a.cut_list(), &a.remnant_marks(a.cur_sheet), &a.post, a.cfg.stock.line.edge_offset, nest::runs_at(&a.result.formats, a.cur_sheet), date.parse().unwrap());
        assert_eq!(text, again);
    }

    #[test]
    fn a_sheet_switch_plans_nothing_again_and_shows_the_same() {
        let mut a = several_sheets();
        same_as_fresh(&a, "nested");
        let before = plan_ptrs(&a);
        for k in [2, 0, 1, 2] {
            a.select_sheet(k);
            assert_eq!(a.cur_sheet, k);
            assert_eq!(plan_ptrs(&a), before, "sheet {}: no sheet planned again", k + 1);
            same_as_fresh(&a, "switched");
            assert_eq!(a.program_text(), program_now(&a), "the program of sheet {}", k + 1);
            let overlaps = engine::overlapping(&a.parts, &a.result.sheets[k], &a.cur_spec());
            assert_eq!(a.overlaps, overlaps);
        }
    }

    #[test]
    fn every_kind_of_edit_leaves_the_plans_a_fresh_plan_gives() {
        let mut a = several_sheets();
        let n = a.result.sheets.len();
        // Changes to one sheet's parts plan that sheet alone.
        let one_sheet = |a: &mut App, what: &str, edit: &dyn Fn(&mut App)| {
            let before = plan_ptrs(a);
            let k = a.cur_sheet;
            edit(a);
            same_as_fresh(a, what);
            assert_eq!(a.program_text(), program_now(a), "{what}: the program");
            if a.result.sheets.len() == before.len() {
                let after = plan_ptrs(a);
                for j in (0..before.len()).filter(|&j| j != k) {
                    assert_eq!(after[j], before[j], "{what}: sheet {} kept", j + 1);
                }
            }
        };
        a.select_sheet(1);
        a.sel_placed = Some(0);
        one_sheet(&mut a, "nudge", &|a| a.nudge(engine::arrange::Dir::Right, false, 1.0));
        one_sheet(&mut a, "slide to the end", &|a| a.nudge(engine::arrange::Dir::Up, true, 5.0));
        one_sheet(&mut a, "turn", &|a| a.turn_selected_by(180.0));
        one_sheet(&mut a, "mirror", &|a| a.mirror_selected(false));
        one_sheet(&mut a, "remnant lines", &|a| {
            let k = a.cur_sheet;
            a.auto_lines_sheet(k);
            a.refresh();
        });
        one_sheet(&mut a, "hand cut", &|a| {
            let k = a.cur_sheet;
            while a.manual_cuts.len() <= k {
                a.manual_cuts.push(vec![]);
            }
            let pl = a.result.sheets[k][0];
            a.manual_cuts[k].push(cnc::ManualCut { placed: 0, contour: 0, start: [pl.x, pl.y], reverse: true, whole: None });
            a.refresh();
        });
        one_sheet(&mut a, "delete", &|a| {
            a.sel_placed = Some(0);
            a.remove_selected();
        });
        one_sheet(&mut a, "undo", &|a| a.undo());
        one_sheet(&mut a, "redo", &|a| a.redo());
        // Job-wide changes plan every sheet again.
        let before = plan_ptrs(&a);
        let mut t = a.parts[0].tech.unwrap_or_else(cnc::auto_tech);
        t.lead_in += 1.0;
        a.parts[0].tech = Some(t);
        a.refresh();
        same_as_fresh(&a, "a part's technology");
        assert!(plan_ptrs(&a).iter().zip(&before).all(|(x, y)| x != y), "a part's change plans every sheet");
        a.spec.thickness = 4.0;
        a.refresh();
        same_as_fresh(&a, "thickness");
        crate::ct1::set_thread_active(Some(crate::ct1::MachineTech::from_text("B244 7.5\nB245 2.0\nB156 1.5\n")));
        a.refresh();
        same_as_fresh(&a, "machine technology");
        crate::ct1::set_thread_active(None);
        a.refresh();
        same_as_fresh(&a, "machine technology back");
        // Another job and back: its plans are kept with it.
        let before = plan_ptrs(&a);
        a.open_job(1);
        same_as_fresh(&a, "another job");
        a.open_job(0);
        same_as_fresh(&a, "back");
        assert_eq!(plan_ptrs(&a), before, "the job's plans were kept while another was open");
        assert_eq!(a.result.sheets.len(), n.min(a.result.sheets.len()));
    }

    #[test]
    fn a_drag_on_the_part_screen_plans_the_sheets_once_let_go() {
        let mut a = several_sheets();
        a.open_part(0);
        assert!(a.screen == Screen::Part);
        let before = plan_ptrs(&a);
        for step in 1..=5 {
            let mut t = a.parts[0].tech.unwrap_or_else(cnc::auto_tech);
            t.lead_in = step as f64;
            a.parts[0].tech = Some(t);
            a.refresh_after_drag();
            assert!(a.plans_behind);
            assert_eq!(plan_ptrs(&a), before, "nothing planned while dragging");
        }
        // Let go (no button held): the sheets are planned as a refresh on
        // every frame would have left them.
        a.catch_up_plans(&egui::Context::default());
        assert!(!a.plans_behind);
        same_as_fresh(&a, "after the drag");
        let mut b = several_sheets();
        b.open_part(0);
        let mut t = b.parts[0].tech.unwrap_or_else(cnc::auto_tech);
        t.lead_in = 5.0;
        b.parts[0].tech = Some(t);
        b.refresh();
        assert_eq!(kept_and_fresh(&a).0, kept_and_fresh(&b).0, "the same as refreshed on every frame");
        assert_eq!(a.program_text(), b.program_text());
        // Elsewhere a drag refreshes at once.
        a.screen = Screen::Nesting;
        a.parts[0].tech = None;
        a.refresh_after_drag();
        assert!(!a.plans_behind);
        same_as_fresh(&a, "a drag on the sheet screen");
    }

    #[test]
    fn drawing_navigation_updates_the_opening_message_and_keeps_later_feedback() {
        let mut app = App::new(None);
        app.open_scope = OpenScope::All;
        app.open_part(3);
        assert!(app.status.contains("“Square hole”"));
        app.open_part_step(-1);
        assert_eq!(app.shown_part(), Some(2));
        assert!(app.status.contains("“Square”"));
        app.show_open_part(3);
        assert!(app.status.contains("“Square hole”"));
        app.status = "Review the changes before saving.".into();
        app.show_open_part(2);
        assert_eq!(app.status, "Review the changes before saving.");
    }

    #[test]
    fn drawing_import_copy_and_undo_keep_properties_on_the_displayed_product() {
        let mut a = App::new(None);
        a.open_scope = OpenScope::All;
        a.open_part(3);
        a.tab = Tab::Machining;
        let initial = a.parts.len();
        a.sel_elems.push(0);
        a.sel_pick = Some((0, [1.0, 1.0]));
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../examples/drawings/DEMO-BASE-PLATE.dxf");
        a.import_drawings(vec![file]);
        let selected = |a: &App, i| {
            assert_eq!(a.sel_part, Some(i));
            assert_eq!(a.shown_part(), a.sel_part);
            assert_eq!(a.open_set.len(), a.parts.len());
            assert!(a.screen == Screen::Part && a.tab == Tab::Machining);
            assert!(a.sel_elems.is_empty() && a.sel_pick.is_none());
        };
        selected(&a, initial);
        assert!(a.parts[initial].custom.is_some());
        a.order_pick_start();
        assert_eq!(a.order_pick.on, Some(initial));
        a.undo();
        selected(&a, 3);
        assert!(a.order_pick.on.is_none());
        a.redo();
        selected(&a, initial);
        a.show_open_part(3);
        a.apply_tech_choice(3, a.parts[3].clone(), TechChoice::EditCopy);
        selected(&a, 4);
        a.undo();
        selected(&a, 3);
        a.redo();
        selected(&a, 4);
        a.open_scope = OpenScope::Selected;
        a.add_part(Shape::Strip);
        assert_eq!(a.open_set, vec![a.parts.len() - 1]);
        a.remove_part(a.parts.len() - 1);
        assert_eq!(a.shown_part(), a.sel_part);
        assert_eq!(a.open_set, vec![a.parts.len() - 1]);
    }

    #[test]
    fn escape_keeps_the_inspector_when_an_operation_has_the_pointer() {
        let mut a = App::new(None);
        a.screen = Screen::Nesting;
        a.show_times = true;
        let ctx = egui::Context::default();
        let draw = |ctx: &egui::Context| {
            design::inspector(ctx, "Times and costs", 350.0, 320.0).show(ctx, |ui| { ui.label("Example"); });
        };
        for _ in 0..3 {
            ctx.run_pass(egui::RawInput::default(), draw).textures_delta.clear();
        }
        for active in [true, false] {
            a.manual_mode = active.then_some(manual::Pick::Contours);
            let input = egui::RawInput {
                events: vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }],
                ..Default::default()
            };
            ctx.run_pass(input, |ctx| {
                a.inspector_escape(ctx);
                assert_eq!(a.show_times, active);
                assert_eq!(ctx.input(|i| i.key_pressed(egui::Key::Escape)), active);
                assert!(design::window_over(ctx, ctx.content_rect()));
                assert!(!design::window_over(ctx, egui::Rect::NOTHING));
                draw(ctx);
            }).textures_delta.clear();
        }
    }

    #[test]
    fn export_review_skips_unused_sheets_and_shows_each_consequence() {
        let mut a = several_sheets();
        a.result.sheets[0].clear();
        a.cut_lines.clear();
        let (n, files) = a.review_programs();
        assert_eq!(n + 1, a.result.sheets.len());
        assert!(files.starts_with(&a.cnc_name(2)) && files.contains("parts.csv"), "{files}");
        assert!(review_warnings(n, true, 0, &[]).is_empty());
        let prior = engine::overflow::Earlier {
            machines: vec![0], dir: "example".into(), files: vec!["DEMO-1.cnc".into()], unread: Some("offline".into()),
        };
        let msg = review_warnings(n, false, 2, &[prior]);
        for phrase in ["not checked", "replaces matching", "removes 1 earlier program file ", "1 unreadable folder "] {
            assert!(msg.contains(phrase), "{msg}");
        }
        a.result.sheets.iter_mut().for_each(Vec::clear);
        assert_eq!(a.review_programs().0, 0);
        assert!(review_warnings(0, true, 0, &[]).contains("still remove"));
    }

    #[test]
    fn verification_follows_the_checked_clearance_scope_and_layout() {
        let mut a = several_sheets();
        a.nverify.all_sheets = true;
        a.verify_nest();
        assert!(a.verification_change().is_none());
        a.nverify.by_value = true;
        a.nverify.value = a.spec.gap;
        assert!(a.verification_change().is_none());
        a.nverify.value += 10.0;
        assert_eq!(a.verification_change(), Some("Clearance changed."));
        a.verify_nest();
        assert!(a.verification_change().is_none());
        a.nverify.check_safe = false;
        assert!(a.verification_change().is_some());
        a.verify_nest();
        a.nverify.value += 2.0;
        assert!(a.verification_change().is_none());
        a.select_sheet(1);
        assert!(a.verification_change().is_none());
        a.nverify.all_sheets = false;
        assert!(a.verification_change().is_some());
        a.verify_nest();
        assert!(a.verification_change().is_none());
        a.select_sheet(0);
        assert!(a.verification_change().is_some());
        a.select_sheet(1);
        assert!(a.verification_change().is_none());
        a.cur_job += 1;
        assert!(a.verification_change().is_some());
        a.cur_job -= 1;
        a.result.formats[1].w += 10.0;
        assert!(a.verification_change().is_some());
        a.result.formats[1].w -= 10.0;
        a.spec.margin += 1.0;
        assert!(a.verification_change().is_some());
        a.spec.margin -= 1.0;
        assert!(a.verification_change().is_none());
        a.cut_lines.resize(2, vec![]);
        a.cut_lines[1].push(cutoff::CutLine { pts: vec![[0.0, 0.0], [0.0, 9.0]], kind: cutoff::CutKind::Free });
        assert!(a.verification_change().is_some());
        a.cut_lines[1].pop();
        assert!(a.verification_change().is_none());
        a.plans.clear();
        assert!(a.verification_change().is_some());
    }

    #[test]
    fn verify_and_the_export_review_find_what_a_fresh_check_finds() {
        let mut a = several_sheets();
        let fresh = |a: &App| -> Vec<String> {
            let need = a.safe_need();
            (0..a.result.sheets.len())
                .map(|k| {
                    let plan = engine::plan_at(&a.parts, &a.result.sheets, &a.result.formats, &a.spec, &a.manual_cuts, k);
                    let cuts = a.cut_lines.get(k).map_or(&[][..], |v| v.as_slice());
                    format!("{:?}", engine::verify_sheet(&a.parts, &a.result.sheets[k], &a.sheet_spec(k), &plan, cuts, a.nverify.check_safe.then_some(need)))
                })
                .collect()
        };
        let all: Vec<usize> = (0..a.result.sheets.len()).collect();
        let shown = |a: &mut App| -> Vec<String> {
            a.refresh();
            let need = a.safe_need();
            let safe = a.nverify.check_safe.then_some(need);
            a.sheet_issues(&all, safe).iter().map(|i| format!("{i:?}")).collect()
        };
        assert_eq!(shown(&mut a), fresh(&a));
        let kept = a.sheet_checks.len();
        assert_eq!(shown(&mut a), fresh(&a), "asked again");
        assert_eq!(a.sheet_checks.len(), kept, "nothing checked again");
        // A part moved onto another: found on that sheet.
        a.result.sheets[0][1].x = a.result.sheets[0][0].x;
        a.result.sheets[0][1].y = a.result.sheets[0][0].y;
        assert_eq!(shown(&mut a), fresh(&a), "parts moved");
        a.nverify.check_safe = !a.nverify.check_safe;
        assert_eq!(shown(&mut a), fresh(&a), "safe distance");
        a.cur_sheet = 1;
        a.auto_lines_sheet(1);
        assert_eq!(shown(&mut a), fresh(&a), "cut lines");
        // The window's own Verify and Export review say what they said before.
        a.nverify.all_sheets = true;
        a.verify_nest();
        let got: Vec<String> = a.nverify.sheets.iter().map(|(_, i)| format!("{i:?}")).collect();
        assert_eq!(got, fresh(&a));
        let (bad, checks) = a.export_findings();
        let want: Vec<(usize, usize)> = fresh(&a).iter().enumerate().filter(|(_, t)| t.as_str() != "[]").map(|(k, _)| k).map(|k| (k, a.nverify.sheets[k].1.len())).collect();
        assert_eq!(checks, want);
        assert_eq!(a.export_findings(), (bad, checks));
    }

    #[test]
    fn a_job_file_opens_with_its_sheets_planned_as_a_fresh_plan() {
        let d = crate::testdir::TestDir::made("window_open_plans");
        let mut a = several_sheets();
        a.select_sheet(1);
        a.auto_lines_sheet(1);
        let pl = a.result.sheets[1][0];
        while a.manual_cuts.len() <= 1 {
            a.manual_cuts.push(vec![]);
        }
        a.manual_cuts[1].push(cnc::ManualCut { placed: 0, contour: 0, start: [pl.x, pl.y], reverse: false, whole: None });
        a.refresh();
        let path = d.join("DEMO-OPEN.snjob");
        a.save_job_to(&path);
        assert!(path.exists(), "{}", a.status);
        let mut b = App::new(None);
        b.open_job_file(&path);
        same_as_fresh(&b, "opened");
        assert_eq!(b.manual_cuts, a.manual_cuts);
        assert_eq!(b.program_text(), program_now(&b));
    }

    #[test]
    fn the_sample_jobs_nest_as_one_after_another() {
        let a = App::new(None);
        let orders = demo_orders(&a.spec);
        assert_eq!(a.jobs.len(), orders.len() + 1);
        for (j, (_, name, parts, spec)) in a.jobs[1..].iter().zip(&orders) {
            assert_eq!(&j.name, name);
            assert_eq!(format!("{:?}", j.result), format!("{:?}", nest::nest(parts, spec)), "{name}");
        }
    }
}

#[cfg(test)]
mod frame_tests {
    use super::*;

    #[test]
    fn the_area_cut_adds_each_parts_area_as_copy_by_copy() {
        let mut a = App::new(None);
        assert_eq!(a.parts_area_cut().to_bits(), a.parts_area_cut_each_copy().to_bits());
        for (w, h) in [(700.0, 500.0), (1300.0, 900.0), (2500.0, 1250.0)] {
            a.spec.w = w;
            a.spec.h = h;
            a.run_nesting();
            assert_eq!(a.parts_area_cut().to_bits(), a.parts_area_cut_each_copy().to_bits(), "{w} x {h}");
        }
    }

    /// Every point a part's drawing paints, wherever and however it is
    /// placed, lies in its box on screen.
    /// V2: zoomed in as far as it goes, on a corner of a part with the cut
    /// path and grid on, the sheet draws a frame with far less in it than
    /// the whole sheet fitted (nothing drawn is bigger than the screen).
    #[test]
    fn the_sheet_at_the_deepest_zoom_draws_only_what_shows() {
        let mut a = App::new(None);
        if a.result.sheets.first().is_none_or(|s| s.is_empty()) {
            a.run_nesting();
        }
        a.show_path = true;
        a.show_grid = true;
        a.anim_pending = false;
        let ctx = egui::Context::default();
        let fit = view::frame_vertices(&ctx, |ui| a.canvas(ui));
        let f = a.sheet_frame.expect("the sheet was drawn");
        let pl = a.result.sheets[a.cur_sheet][0];
        for c in [[pl.x, pl.y], [pl.x + pl.w / 2.0, pl.y + pl.h / 2.0]] {
            a.sheet_view = view::ViewState::At(view::View { c, s: view::View::max_s(f.rect) });
            let deep = view::frame_vertices(&ctx, |ui| a.canvas(ui));
            assert!(deep > 0 && deep < fit, "{deep} vertices at {c:?} at the deepest zoom, {fit} for the whole sheet");
            // One step further in is refused (V2).
            assert!(a.sheet_frame.expect("drawn").zoomed(None, 1.25).is_none());
        }
    }

    #[test]
    fn a_parts_box_on_screen_holds_everything_it_paints() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let (drawing, _) = dxf::parse(dxf::SAMPLE_DXF).unwrap();
        let drawing = std::sync::Arc::new(drawing);
        let mt = ct1::MachineTech::default();
        for round in 0..400 {
            let custom = round % 9 == 0;
            let shape = if custom { Shape::Custom } else { Shape::ALL[round % 8] };
            let part = Part { name: "DEMO-1".into(), shape, w: 20.0 + (next() % 4000) as f64 / 7.0, h: 20.0 + (next() % 4000) as f64 / 9.0, qty: 1, rotate: true, color: 0, tech: None, custom: custom.then(|| drawing.clone()), rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] };
            let d = PartDraw::of(&part, &mt, 3.0);
            let (w, h) = part.bbox();
            let spin = if next() % 3 == 0 { nest::Spin { deg: (next() % 3600) as f64 / 10.0, dx: (next() % 100) as f64, dy: (next() % 100) as f64 } } else { Default::default() };
            let pl = Placed { part: 0, x: (next() % 3000) as f64 - 500.0, y: (next() % 1500) as f64 - 300.0, w, h, turns: (next() % 4) as u8, mirror: next() % 2 == 0, spin };
            let (s, o) = ((next() % 400) as f32 / 37.0 + 0.05, Pos2::new((next() % 2000) as f32 - 600.0, (next() % 1400) as f32));
            let pmap = view::Map::scaled(o, s, Rect::EVERYTHING).then(|q| pl.map(q));
            let map = |q: P| pmap.pt(q);
            let b = d.screen_box(&pmap).expect("a part has points").expand(0.01);
            let mut all: Vec<P> = d.geo.outline.iter().chain(d.geo.holes.iter().flatten()).chain(d.geo.fills.iter().flatten()).copied().collect();
            all.extend(d.list.iter().flat_map(|c| c.pts.iter().copied()));
            if let Some(c) = &part.custom {
                all.extend(c.fills.iter().chain(c.hole_fills.iter()).chain(c.marks.iter()).flatten().copied());
            }
            assert!(!all.is_empty());
            for q in all {
                assert!(b.contains(map(q)), "round {round}: {q:?} at {:?} outside {b:?}", map(q));
            }
        }
    }
}
