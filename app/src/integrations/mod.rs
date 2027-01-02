//! ERP / MES integrations: the shop's order system talking to the nesting.
//!
//! Lantek sells this as a separate product (Lantek Integra); here it is one
//! layer every connector plugs into. The flow, whatever the system:
//!
//! 1. **Pull** — list the work waiting to be nested ([`Group`]: one material
//!    and the operation it is cut on, with its open job operations).
//! 2. **Import** — fetch the cut list for the chosen job operations
//!    ([`WorkPackage`]) and their drawings, and make a job of them. Each part
//!    remembers the orders it is made for ([`Demand`], `Part::erp`) and the job
//!    remembers where it came from ([`ErpJob`]).
//! 3. **Push** — after nesting, send the nest back ([`NestReport`]: sheets,
//!    parts per sheet, how many go to each job operation, what didn't fit).
//!
//! A new system = a new module implementing [`Connector`] plus a [`Provider`]
//! entry; the settings page, the window and the job links are shared.
//! Lengths here are in mm; a connector converts to whatever its system wants.

pub mod fulcrum;
pub mod http;

use crate::nest::{Part, Placed, SheetSpec};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, TryRecvError};

/// The systems the app can talk to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    Fulcrum,
}

impl Provider {
    pub const ALL: [Provider; 1] = [Provider::Fulcrum];
    pub fn key(self) -> &'static str {
        match self {
            Provider::Fulcrum => "fulcrum",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key().eq_ignore_ascii_case(s.trim()))
    }
    pub fn name(self) -> &'static str {
        match self {
            Provider::Fulcrum => "Fulcrum",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            Provider::Fulcrum => "FulcrumPro ERP/MES — jobs waiting to be nested, their DXF drawings, and work orders with the nest sent back.",
        }
    }
    pub fn default_url(self) -> &'static str {
        match self {
            Provider::Fulcrum => fulcrum::DEFAULT_URL,
        }
    }
    /// Where the API token is made, for the settings page.
    pub fn token_hint(self) -> &'static str {
        match self {
            Provider::Fulcrum => "Make one in Fulcrum: System Data → Advanced → Public API Setup.",
        }
    }
    /// Environment variable that can hold the token instead of the settings
    /// (the only way to keep it between runs off Windows).
    pub fn token_env(self) -> &'static str {
        match self {
            Provider::Fulcrum => "FULCRUM_API_TOKEN",
        }
    }
}

/// Length unit a system uses for numbers it is sent, or a drawing is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Units {
    Inch,
    Millimeter,
}

impl Units {
    pub fn key(self) -> &'static str {
        match self {
            Units::Inch => "inch",
            Units::Millimeter => "mm",
        }
    }
    pub fn from_key(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("mm") { Units::Millimeter } else { Units::Inch }
    }
    /// mm per unit.
    pub fn mm(self) -> f64 {
        match self {
            Units::Inch => 25.4,
            Units::Millimeter => 1.0,
        }
    }
}

/// One connected system's settings (settings.ini `[integration]`).
#[derive(Clone, Debug, PartialEq)]
pub struct Integration {
    pub provider: Provider,
    pub enabled: bool,
    /// API address; empty = the provider's default.
    pub base_url: String,
    /// The API token encrypted for this Windows account (DPAPI), or empty.
    pub token_enc: String,
    /// Units for the sizes, areas and lengths sent back with a nest.
    pub units: Units,
    /// Units of a drawing that doesn't say ($INSUNITS missing or unitless).
    pub drawing_units: Units,
    /// Create work orders already approved (otherwise "needs review").
    pub approve: bool,
    /// Which nesting program the nest is reported as coming from.
    pub software: String,
    /// Who makes the work orders the nests go on.
    pub work_orders: WorkOrders,
    /// The system's operations (routing steps) and which of the app's
    /// machines runs each: the work stations.
    pub stations: Vec<Station>,
    /// The system's machines (equipment) and which of the app's machines
    /// each is; more precise than the operation when a step is scheduled on one.
    pub equipment: Vec<Station>,
    /// The sheet size last sent for each of the system's materials, newest
    /// first (material id, length, width, mm): what the next job of that
    /// material starts with (F47).
    pub sizes_used: Vec<(String, f64, f64)>,
}

/// Who makes work orders (F18, F19).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkOrders {
    /// A planner makes them in the ERP; the app only stores nests on them.
    Planner,
    /// The app makes one the first time a nest is sent.
    App,
}

impl WorkOrders {
    pub fn key(self) -> &'static str {
        match self {
            WorkOrders::Planner => "planner",
            WorkOrders::App => "app",
        }
    }
    pub fn from_key(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("app") { WorkOrders::App } else { WorkOrders::Planner }
    }
}

/// One of the system's operations or machines and the app's machine for it
/// (`machine` = the name of a machine in Settings → Machines; empty = not ours).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Station {
    pub id: String,
    pub name: String,
    pub machine: String,
}

impl Integration {
    pub fn new(provider: Provider) -> Self {
        Integration {
            provider,
            enabled: true,
            base_url: String::new(),
            token_enc: String::new(),
            units: Units::Inch,
            drawing_units: Units::Inch,
            approve: false,
            software: "unknown".into(),
            work_orders: WorkOrders::Planner,
            stations: vec![],
            equipment: vec![],
            sizes_used: vec![],
        }
    }
    /// F47: a nest on sheets of this size was sent for a material.
    pub fn used_size(&mut self, material: &str, w: f64, h: f64) {
        if material.is_empty() || w <= 0.0 || h <= 0.0 {
            return;
        }
        self.sizes_used.retain(|s| s.0 != material);
        self.sizes_used.insert(0, (material.to_string(), w, h));
        self.sizes_used.truncate(200);
    }
    pub fn url(&self) -> String {
        let u = self.base_url.trim().trim_end_matches('/');
        if u.is_empty() { self.provider.default_url().to_string() } else { u.to_string() }
    }
    /// Some operation is mapped to one of the app's machines.
    pub fn is_mapped(&self) -> bool {
        self.stations.iter().any(|s| !s.machine.is_empty())
    }
    /// The app's machine for an operation, when mapped.
    pub fn station_machine(&self, op_id: &str) -> Option<&str> {
        self.stations.iter().find(|s| s.id == op_id && !s.machine.is_empty()).map(|s| s.machine.as_str())
    }
    /// Work on this operation is for this shop's machines (F20): mapped
    /// operations only, or everything while nothing is mapped yet.
    pub fn ours(&self, op_id: &str) -> bool {
        !self.is_mapped() || self.station_machine(op_id).is_some()
    }
    /// The app's machine for a step (F21): the scheduled equipment's, else
    /// the operation's.
    pub fn machine_for(&self, op_id: &str, equipment_id: &str) -> Option<String> {
        let eq = (!equipment_id.is_empty()).then(|| self.equipment.iter().find(|e| e.id == equipment_id && !e.machine.is_empty())).flatten();
        eq.map(|e| e.machine.clone()).or_else(|| self.station_machine(op_id).map(str::to_string))
    }
    /// Map an operation (`equipment = false`) or a machine to the app's machine.
    pub fn set_station(&mut self, equipment: bool, r: &Ref, machine: &str) {
        let list = if equipment { &mut self.equipment } else { &mut self.stations };
        match list.iter_mut().find(|s| s.id == r.id) {
            Some(s) => {
                s.machine = machine.to_string();
                if !r.name.is_empty() {
                    s.name = r.name.clone();
                }
            }
            None => list.push(Station { id: r.id.clone(), name: r.name.clone(), machine: machine.to_string() }),
        }
        list.retain(|s| !s.machine.is_empty());
    }
}

/// Where the API token is taken from (F37).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenFrom {
    /// Typed in Settings with "Use this session".
    Session,
    /// Remembered (encrypted) in this PC's settings.
    Remembered,
    /// The provider's environment variable.
    Env,
}

/// F37: which token is used, first match wins: typed this session, then
/// the one remembered in settings, then the environment variable. A token
/// someone remembered in Settings is their own, newer choice, so a
/// variable left set in the environment never hides it. `env`: the
/// variable's value, when it is set.
pub fn token_from(i: &Integration, session: &str, env: Option<&str>) -> Option<TokenFrom> {
    if !session.trim().is_empty() {
        Some(TokenFrom::Session)
    } else if !i.token_enc.is_empty() {
        Some(TokenFrom::Remembered)
    } else if env.is_some_and(|t| !t.trim().is_empty()) {
        Some(TokenFrom::Env)
    } else {
        None
    }
}

/// The API token, taken as [`token_from`] says (F37). A remembered token
/// that can't be read back (saved by another Windows user or PC) gives way
/// to the environment variable when that is set.
pub fn token(i: &Integration, session: &str) -> Result<String, String> {
    token_with(i, session, std::env::var(i.provider.token_env()).ok().as_deref(), crate::settings::unprotect)
}

fn token_with(i: &Integration, session: &str, env: Option<&str>, unprotect: impl Fn(&str) -> Result<String, String>) -> Result<String, String> {
    let env = env.map(str::trim).filter(|t| !t.is_empty());
    match token_from(i, session, env) {
        Some(TokenFrom::Session) => Ok(session.trim().to_string()),
        Some(TokenFrom::Remembered) => unprotect(&i.token_enc).or_else(|e| env.map(str::to_string).ok_or(e)),
        Some(TokenFrom::Env) => Ok(env.unwrap_or_default().to_string()),
        None => Err(format!("No {} API token yet — add it in Settings → ERP / MES. {}", i.provider.name(), i.provider.token_hint())),
    }
}

/// The token only travels encrypted: https, or plain http to this PC (tests,
/// a local proxy).
pub fn check_url(url: &str) -> Result<(), String> {
    let u = url.trim().to_ascii_lowercase();
    if u.starts_with("https://") {
        return Ok(());
    }
    if let Some(rest) = u.strip_prefix("http://") {
        let host = rest.split(['/', ':']).next().unwrap_or("");
        if host == "localhost" || host == "127.0.0.1" || rest.starts_with("[::1]") {
            return Ok(());
        }
    }
    Err(format!("The API address must start with https:// (got \"{}\") — the token would otherwise be sent unencrypted.", url.trim()))
}

/// The connector for a system, signed in with `token`.
pub fn connector(i: &Integration, token: String) -> Box<dyn Connector> {
    match i.provider {
        Provider::Fulcrum => Box::new(fulcrum::Fulcrum::new(&i.url(), token, i.units, i.approve, &i.software)),
    }
}

// ---------------------------------------------------------------------------
// What is kept on parts and jobs.
// ---------------------------------------------------------------------------

/// One order line a part is made for: a job operation and how many it needs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Demand {
    pub provider: Provider,
    pub job_id: String,
    /// Job number / name, for people.
    pub job_name: String,
    /// The system's id for the operation that cuts the part.
    pub op_id: String,
    #[serde(default)]
    pub item_to_make_id: String,
    #[serde(default)]
    pub item_id: String,
    pub qty: u32,
    #[serde(default)]
    pub customer: String,
    /// Production due date (ISO date), used to fill earliest-due orders first.
    #[serde(default)]
    pub due: String,
    /// The drawing the part was made from.
    #[serde(default)]
    pub drawing_id: String,
    #[serde(default)]
    pub drawing_name: String,
    /// What the order says beyond the cut list (F38).
    #[serde(default, skip_serializing_if = "OrderNotes::is_empty")]
    pub order: OrderNotes,
}

/// What an order says beyond the cut list, for one order line (F38): the
/// customer's purchase order and the notes written on the job and on the
/// part's routing. Requirements a drawing doesn't show (mark the part
/// number, mark the purchase order) are written there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OrderNotes {
    /// The customer's purchase order number.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub po: String,
    /// The sales order's number, for people.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sales_order: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub job_notes: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub routing_notes: String,
    /// What each operation of the line's routing is told to do, in run
    /// order: where a shop writes "etch the part number" for the laser.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instructions: Vec<OpNote>,
    /// The sales order's own line for this part: its notes for the shop.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line_notes: String,
    /// The customer's own number for the part, when the line has one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub customer_part: String,
    /// The shop's own fields on that line, by name (a purchase-order
    /// line number, for one), those with something in them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub line_fields: BTreeMap<String, String>,
}

impl OrderNotes {
    pub fn is_empty(&self) -> bool {
        self.po.is_empty() && self.sales_order.is_empty() && self.job_notes.is_empty() && self.routing_notes.is_empty() && self.instructions.is_empty() && self.line_notes.is_empty() && self.customer_part.is_empty() && self.line_fields.is_empty()
    }
    /// Something a person wrote (not just the order's numbers).
    pub fn says_something(&self) -> bool {
        !self.job_notes.is_empty() || !self.routing_notes.is_empty() || !self.instructions.is_empty() || !self.line_notes.is_empty()
    }
}

/// The instructions written on one operation of an order line's routing (F38).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OpNote {
    /// The operation's name ("Laser", "Brake"…).
    pub operation: String,
    pub text: String,
    /// It is the operation this job cuts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub this_step: bool,
}

/// What kind of file a paper is, by its name (F39).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PaperKind {
    /// The print: the drawing sheet with sizes and notes (PDF or a picture).
    Print,
    /// The 3D model (STEP, IGES…).
    Model,
    /// A flat drawing (DXF, DWG).
    Drawing,
    Other,
}

impl PaperKind {
    pub fn of(file_name: &str) -> PaperKind {
        let ext = file_name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        match ext.as_str() {
            "pdf" | "png" | "jpg" | "jpeg" | "tif" | "tiff" | "bmp" | "gif" => PaperKind::Print,
            "step" | "stp" | "igs" | "iges" | "sldprt" | "x_t" | "x_b" | "sat" | "ipt" | "3dm" => PaperKind::Model,
            "dxf" | "dwg" => PaperKind::Drawing,
            _ => PaperKind::Other,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            PaperKind::Print => "print",
            PaperKind::Model => "model",
            PaperKind::Drawing => "drawing",
            PaperKind::Other => "other",
        }
    }
}

/// A file the order system keeps for a part (F39): its print, its model, a
/// drawing. Fetched beside the job file when the work order is opened for
/// review.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Paper {
    /// The part it belongs to, by its name in the job.
    pub part: String,
    pub kind: PaperKind,
    /// The file's name in the order system.
    pub name: String,
    /// Where it was put, inside the job's papers folder ("" when not fetched).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    /// Why it wasn't fetched, if it wasn't.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// The drawing the part was made from: what each of its layers came in
    /// as (cut, mark, or left out), so nobody has to guess what the import
    /// did (F7).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub layers: std::collections::BTreeMap<String, String>,
}

/// The work order a nest was sent to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkOrderRef {
    pub id: String,
    /// The work-order operation the nest is stored on.
    pub op_id: String,
    #[serde(default)]
    pub name: String,
    /// The system's own number for it (F48); None when it gave none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<i64>,
}

impl WorkOrderRef {
    /// F48: a work order goes by its number, "WO-4312": short, and one of a
    /// kind where names are long and repeat. Without a number, by its name.
    pub fn label(&self) -> String {
        match self.number {
            Some(n) => format!("WO-{n}"),
            None if self.name.trim().is_empty() => self.id.clone(),
            None => self.name.clone(),
        }
    }
    /// What its name says besides the number: "3 mm 304" of "4312 - 3 mm
    /// 304". Empty when the label is the name already.
    pub fn about(&self) -> &str {
        let Some(n) = self.number else { return "" };
        let name = self.name.trim();
        match name.strip_prefix("WO-").unwrap_or(name).strip_prefix(&n.to_string()) {
            Some(rest) if !rest.starts_with(|c: char| c.is_alphanumeric()) => rest.trim_start_matches([' ', '-', ':', '·']),
            _ => name,
        }
    }
    /// Its label and what its name says, for the folder of its jobs: found
    /// by the customer or order in the name too.
    pub fn title(&self) -> String {
        match self.about() {
            "" => self.label(),
            about => format!("{} · {about}", self.label()),
        }
    }
}

/// F50: a J prefix asks for a specific job, even if its number is shared.
pub fn explicit_job_number(text: &str) -> Option<i32> {
    let digits = text.trim().strip_prefix(['j', 'J'])?.trim_start_matches(['-', ' ', '#']);
    digits.parse().ok().filter(|n| *n >= 0)
}

/// The work order a search text means by its number (F48): "WO-4312",
/// "wo 4312" or "4312".
pub fn order_number(text: &str) -> Option<i64> {
    let t = text.trim();
    let digits = match t.get(..2) {
        Some(p) if p.eq_ignore_ascii_case("wo") => t[2..].trim_start_matches(['-', ' ', '#']),
        _ => t,
    };
    digits.parse().ok().filter(|n| *n > 0)
}

/// A job's link to its system: the material + operation group it came from,
/// and once sent, the work order holding its nest.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ErpJob {
    pub provider: Provider,
    #[serde(default)]
    pub material_id: String,
    #[serde(default)]
    pub material_name: String,
    #[serde(default)]
    pub operation_id: String,
    #[serde(default)]
    pub operation_name: String,
    #[serde(default)]
    pub work_order: Option<WorkOrderRef>,
    /// When the nest was last sent (seconds since 1970).
    #[serde(default)]
    pub sent: Option<u64>,
    /// The layout that was sent (`nest_mark`), to tell when the sheets
    /// changed since (F45). Empty for a nest sent before this was kept.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sent_nest: String,
    /// The system's item number for the sheet stock, sent with each sheet
    /// so the system knows what material is used (empty: the stock item of
    /// the sheet's material and size, F40).
    #[serde(default)]
    pub sheet_item: String,
    /// The full-sheet sizes the system has of the job's material, long side
    /// first, mm (F47); empty when it named none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sheet_sizes: Vec<(f64, f64)>,
    /// Every material the work-order step was opened with, as (material
    /// id, name): one job each (F35). A send carries them all (F36).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub step_materials: Vec<(String, String)>,
    /// The files kept for the job's parts: prints, models (F39).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub papers: Vec<Paper>,
    /// The folder the papers were fetched into (each paper's `file` is
    /// inside it); empty when none were fetched.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub papers_dir: String,
    /// AG16: a work order the shop has cut already, opened again only to
    /// try an agent on it. Its nest is never sent: the system's record of
    /// what was cut stays as it is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub past: bool,
}

/// F45: a mark of a job's sheets as they are sent: each sheet's size and
/// cycles, and each part on it with its place.
pub fn nest_mark(parts: &[crate::nest::Part], sheets: &[Vec<crate::nest::Placed>], formats: &[crate::nest::SheetFormat]) -> String {
    use sha2::{Digest, Sha256};
    let r = |x: f64| (x * 100.0).round() as i64;
    let data: Vec<_> = sheets
        .iter()
        .enumerate()
        .map(|(k, s)| {
            let f = formats.get(k).map(|f| (r(f.w), r(f.h), f.runs()));
            let on: Vec<_> = s.iter().map(|p| (parts.get(p.part).map_or("", |q| q.name.as_str()), r(p.x), r(p.y), r(p.w), r(p.h), p.turns, p.mirror, r(p.spin.deg))).collect();
            (f, on)
        })
        .collect();
    Sha256::digest(serde_json::to_vec(&data).expect("sheet data")).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Whether a job's nest may be sent to its system (AG16).
pub fn may_send(link: &ErpJob) -> Result<(), String> {
    if link.past {
        let wo = link.work_order.as_ref().map_or(String::new(), |w| format!(" {}", w.label()));
        return Err(format!("This job is past work order{wo} opened again to try an agent on: it was cut already, so its nest is never sent. Nothing was sent."));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// What connectors return.
// ---------------------------------------------------------------------------

/// A reference to a record: id and display name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ref {
    pub id: String,
    pub name: String,
}

/// Filter for the waiting-work list.
#[derive(Clone, Debug, Default)]
pub struct GroupFilter {
    /// Only groups with job operations still waiting to be nested.
    pub need_nesting: bool,
    /// Only sheet and plate stock (what a laser cuts).
    pub flat_only: bool,
    pub search: String,
}

/// F50: a job in the order system, whether or not it has work to nest.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct JobInfo {
    pub id: String,
    pub number: Option<i32>,
    pub name: String,
    pub status: String,
    pub work_order_ids: Vec<String>,
}

/// Work for one material on one operation: what waits to be nested and the
/// nests already made.
#[derive(Clone, Debug, Default)]
pub struct Group {
    pub material: Ref,
    pub operation: Ref,
    pub earliest_start: String,
    pub open: Vec<OpenOp>,
    pub nests: Vec<NestRef>,
}

/// A job operation waiting to be nested.
#[derive(Clone, Debug, Default)]
pub struct OpenOp {
    pub job: Ref,
    pub op_id: String,
    pub item_to_make_id: String,
    pub item: Ref,
    pub qty: f64,
    pub customer: String,
    pub sales_order: String,
    pub due: String,
    pub start: String,
    pub rework: bool,
    /// The operation needs more than one material (its group is a guess).
    pub multi_material: bool,
}

/// A nest already stored on a work order.
#[derive(Clone, Debug, Default)]
pub struct NestRef {
    pub work_order: Ref,
    /// The system's own number for the work order (F48).
    pub number: Option<i64>,
    pub op_id: String,
    pub status: String,
    pub op_status: String,
    pub sheets: u32,
    pub parts: u32,
    pub machine_s: f64,
    pub nested: bool,
}

impl NestRef {
    /// The work order and its step, as a job made from it keeps them.
    pub fn step(&self) -> WorkOrderRef {
        WorkOrderRef { id: self.work_order.id.clone(), op_id: self.op_id.clone(), name: self.work_order.name.clone(), number: self.number }
    }
    /// The work order or its step is finished or cancelled.
    pub fn finished(&self) -> bool {
        let done = |s: &str| s.eq_ignore_ascii_case("complete") || s.eq_ignore_ascii_case("cancelled");
        done(&self.status) || done(&self.op_status)
    }
}

/// One of the system's operations (routing steps), with where it may run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StationInfo {
    pub op: Ref,
    /// The system marks the operation as nestable (cut from sheets).
    pub nestable: bool,
    pub work_centers: Vec<Ref>,
    pub equipment: Vec<Ref>,
}

/// F43: cutting work the system leaves out of its lists, because no material
/// is tied to the job's cutting step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unlisted {
    pub job: Ref,
    pub item: String,
    pub qty: f64,
    pub operation: Ref,
    /// The job's materials tied to no step; empty when it has none.
    pub materials: Vec<String>,
}

impl Unlisted {
    /// Matches the text the lists are searched by.
    pub fn matches(&self, search: &str) -> bool {
        let t = search.trim().to_lowercase();
        t.is_empty() || [&self.job.name, &self.item, &self.operation.name].into_iter().chain(&self.materials).any(|x| x.to_lowercase().contains(&t))
    }
    /// What is wrong with it, in a line.
    pub fn why(&self) -> String {
        match self.materials.is_empty() {
            true => format!("no material on {}", self.operation.name),
            false => format!("{} isn't tied to {}", self.materials.join(", "), self.operation.name),
        }
    }
}

/// One step (operation) of a work order and the job operations it runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkOrderStep {
    pub id: String,
    pub order: i32,
    pub status: String,
    pub operation: Ref,
    /// The machine it is scheduled on, if any.
    pub equipment: Ref,
    pub start: String,
    pub nested: bool,
    /// (job id, job name, job operation id, item-to-make id).
    pub job_ops: Vec<(String, String, String, String)>,
}

/// The material a part is cut from, as the system describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaterialInfo {
    pub shape_id: String,
    pub name: String,
    pub material_name: String,
    pub grade: String,
    pub thickness_mm: Option<f64>,
    pub thickness_text: String,
    pub form: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawingRef {
    pub id: String,
    pub file_name: String,
    /// Made for this operation rather than the item in general.
    pub op_specific: bool,
}

/// A file kept for an item or a job in the order system (F39).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attachment {
    pub id: String,
    pub name: String,
    pub size: u64,
}

/// What a job (an order line's job) says beyond the cut list (F38).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JobPapers {
    pub notes: String,
    pub po: String,
    pub sales_order: String,
    /// Routing notes per item-to-make: (item-to-make id, notes).
    pub routing: Vec<(String, String)>,
    /// The sales order's line for this job: its notes, the customer's part
    /// number and the shop's own fields.
    pub line_notes: String,
    pub customer_part: String,
    pub line_fields: BTreeMap<String, String>,
}

impl JobPapers {
    /// The notes for one order line of the job.
    pub fn for_line(&self, item_to_make_id: &str) -> OrderNotes {
        let routing = self.routing.iter().find(|(id, _)| id == item_to_make_id).map_or(String::new(), |(_, n)| n.clone());
        OrderNotes { po: self.po.clone(), sales_order: self.sales_order.clone(), job_notes: self.notes.clone(), routing_notes: routing, instructions: vec![], line_notes: self.line_notes.clone(), customer_part: self.customer_part.clone(), line_fields: self.line_fields.clone() }
    }
}

/// One part to cut, for one job operation.
#[derive(Clone, Debug)]
pub struct CutPart {
    pub demand: Demand,
    /// How many, as the system stores it (may be fractional).
    pub qty: f64,
    pub item: Ref,
    pub item_number: String,
    pub revision: String,
    pub material: Option<MaterialInfo>,
    pub drawings: Vec<DrawingRef>,
    pub rework: bool,
    pub multi_material: bool,
    /// Already on a work-order nest.
    pub nested_on: Option<String>,
}

impl CutPart {
    /// The drawing to cut from: a DXF made for this operation, else the
    /// item's first DXF.
    pub fn dxf(&self) -> Option<&DrawingRef> {
        let is_dxf = |d: &&DrawingRef| d.file_name.to_lowercase().ends_with(".dxf");
        self.drawings.iter().filter(is_dxf).find(|d| d.op_specific).or_else(|| self.drawings.iter().find(is_dxf))
    }
    /// The part's name: item number (+ revision), else the item's name.
    pub fn part_name(&self) -> String {
        let base = if !self.item_number.trim().is_empty() { self.item_number.trim().to_string() } else if !self.item.name.trim().is_empty() { self.item.name.trim().to_string() } else { "Part".into() };
        if self.revision.trim().is_empty() { base } else { format!("{base} rev {}", self.revision.trim()) }
    }
}

/// The cut list for a set of job operations.
#[derive(Clone, Debug, Default)]
pub struct WorkPackage {
    pub parts: Vec<CutPart>,
    /// Requested operations that gave no part, with why.
    pub skipped: Vec<String>,
}

/// A nest to send: lengths in mm, areas in mm².
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NestReport {
    pub machine: String,
    pub parts: Vec<NestPart>,
    pub sheets: Vec<NestSheet>,
    pub unplaced: Vec<Unplaced>,
    /// Things left out of the report, for the person.
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NestPart {
    /// Unique within the report; links parts to their sheet placements.
    pub number: String,
    pub qty: u32,
    pub area_mm2: f64,
    pub contour_mm: f64,
    pub item_id: String,
    /// (job id, job operation id, how many) — together `qty`.
    pub per_op: Vec<(String, String, u32)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NestSheet {
    pub w_mm: f64,
    pub h_mm: f64,
    /// Identical sheets cut this many times.
    pub count: u32,
    /// Machine time for one of them.
    pub runtime_s: f64,
    pub name: String,
    /// (part number, how many on one sheet).
    pub parts: Vec<(String, u32)>,
    /// The system's item number for this sheet's stock (empty: the job's).
    pub item: String,
    /// The system's material it is cut from, and whether it is a remnant:
    /// they find its stock item when no number is typed (F40).
    pub material_id: String,
    pub remnant: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unplaced {
    pub file_id: String,
    pub file_name: String,
    pub qty: u32,
    pub reason: String,
}

/// What sending a nest did.
#[derive(Clone, Debug, Default)]
pub struct SendResult {
    pub work_order: Option<WorkOrderRef>,
    /// A work order was made this time.
    pub created: bool,
    /// The system's remarks on the stored nest (it is stored even with them).
    pub issues: Vec<String>,
    /// Why the system can't track or cost the nest it stored (F41).
    pub faults: Vec<String>,
    /// The nest reports put on the work-order step, or why they weren't
    /// (F42); None: not tried.
    pub reports: Option<Result<usize, String>>,
    /// The step that failed after the work order was made, if any.
    pub error: Option<String>,
}

/// What a system can do. Every call blocks; the window runs them on a
/// background thread ([`Task`]).
pub trait Connector: Send {
    /// Check the address and token; describes the token on success.
    fn check(&self) -> Result<String, String>;
    /// Work waiting to be nested.
    fn groups(&self, f: &GroupFilter) -> Result<Vec<Group>, String>;
    /// F50: look up individual jobs before searching the grouped queue.
    fn find_jobs(&self, _text: &str) -> Result<Vec<JobInfo>, String> {
        Ok(vec![])
    }
    /// Cut list for job operations given as (job id, job operation id, item-to-make id).
    fn work_package(&self, ops: &[(String, String, String)]) -> Result<WorkPackage, String>;
    /// A drawing's file.
    fn download(&self, drawing: &DrawingRef) -> Result<Vec<u8>, String>;
    /// Store a nest: makes the work order the first time (from every job
    /// operation in `ops`), then replaces its nest.
    fn send_nest(&self, job_name: &str, link: &ErpJob, ops: &[(String, String)], nest: &NestReport) -> Result<SendResult, String>;
    /// Put the nest reports (file name, PDF) on the work-order step, in the
    /// place of those sent before (F42).
    fn attach_reports(&self, _step: &WorkOrderRef, _files: &[(String, Vec<u8>)]) -> Result<(), String> {
        Err("This order system keeps no files on a work-order step.".into())
    }
    /// The full-sheet sizes the system has of a material, long side first,
    /// mm, largest first (F47). A system without sheet stock gives none.
    fn sheet_sizes(&self, _material_id: &str) -> Result<Vec<(f64, f64)>, String> {
        Ok(vec![])
    }
    /// The system's operations, with the work centers and machines each may run on.
    fn stations(&self) -> Result<Vec<StationInfo>, String>;
    /// Cutting work missing from `groups` because no material is tied to its
    /// step (F43). A system that lists all its work has none.
    fn unlisted(&self) -> Result<Vec<Unlisted>, String> {
        Ok(vec![])
    }
    /// A work order's steps, in run order, with the job operations each runs.
    fn work_order_steps(&self, work_order_id: &str) -> Result<Vec<WorkOrderStep>, String>;
    /// Every file kept for an item and for a job (F39): prints and models as
    /// well as drawings. A system without them gives none.
    fn attachments(&self, _item_id: &str, _job_id: &str) -> Result<Vec<Attachment>, String> {
        Ok(vec![])
    }
    /// A job's notes, its routing notes and its customer's purchase order (F38).
    fn job_papers(&self, _job_id: &str) -> Result<JobPapers, String> {
        Ok(JobPapers::default())
    }
    /// The instructions on each operation of one order line's routing, in
    /// run order, as (operation id, operation name, instructions) — those
    /// with something written (F38).
    fn line_instructions(&self, _job_id: &str, _item_to_make_id: &str) -> Result<Vec<(String, String, String)>, String> {
        Ok(vec![])
    }
    /// A work order by its name or number, whatever its status: finished
    /// ones too (AG16), no step chosen. None when there is no such work order.
    fn work_order_named(&self, _name: &str) -> Result<Option<WorkOrderRef>, String> {
        Err("This order system can't look a work order up by its name.".into())
    }
}

/// What looking for the planner's work order found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attach {
    pub found: Option<WorkOrderRef>,
    /// Work orders holding some of the job operations, when there are several.
    pub several: Vec<String>,
    /// Job operations not on the work order found.
    pub missing: usize,
}

/// Find the work order a planner made for these job operations (F22):
/// among the nestable work-order steps on the job's operation (any, if not
/// known) that aren't finished, the one step holding them. Steps holding
/// some of them on different work orders are listed instead.
pub fn find_work_order(c: &dyn Connector, operation_id: &str, ops: &[(String, String)]) -> Result<Attach, String> {
    let groups = c.groups(&GroupFilter::default())?;
    let mut work_orders: Vec<WorkOrderRef> = vec![];
    for g in groups.iter().filter(|g| operation_id.is_empty() || g.operation.id == operation_id) {
        for n in g.nests.iter().filter(|n| !n.finished()) {
            if !work_orders.iter().any(|w| w.id == n.work_order.id) {
                work_orders.push(n.step());
            }
        }
    }
    // (work order at the step, how many of ours it holds)
    let mut hits: Vec<(WorkOrderRef, usize)> = vec![];
    for wo in &work_orders {
        for s in c.work_order_steps(&wo.id)? {
            if !operation_id.is_empty() && !s.operation.id.is_empty() && s.operation.id != operation_id {
                continue;
            }
            let n = ops.iter().filter(|(j, o)| s.job_ops.iter().any(|x| &x.2 == o && (x.0.is_empty() || &x.0 == j))).count();
            if n > 0 {
                hits.push((WorkOrderRef { op_id: s.id.clone(), ..wo.clone() }, n));
            }
        }
    }
    let mut a = Attach::default();
    match hits.len() {
        0 => {}
        1 => {
            let (wo, n) = hits.remove(0);
            a.missing = ops.len().saturating_sub(n);
            a.found = Some(wo);
        }
        _ => a.several = hits.into_iter().map(|(w, n)| format!("{} ({n})", w.label())).collect(),
    }
    Ok(a)
}

// ---------------------------------------------------------------------------
// Background requests.
// ---------------------------------------------------------------------------

/// A request running on its own thread, so the window keeps drawing.
pub struct Task<T> {
    rx: Receiver<Result<T, String>>,
    /// What it is doing, for the window.
    pub what: String,
}

impl<T: Send + 'static> Task<T> {
    pub fn spawn(what: impl Into<String>, f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Self {
        let rx = crate::shared::in_background(move || std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err("the request stopped unexpectedly".into())));
        Task { rx, what: what.into() }
    }
    /// The result once it has come.
    pub fn poll(&self) -> Option<Result<T, String>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("the request stopped unexpectedly".into())),
        }
    }
    /// The result of the request in `slot` once it has come, emptying the
    /// slot; sets `busy` while a request is in it.
    pub fn done(slot: &mut Option<Self>, busy: &mut bool) -> Option<Result<T, String>> {
        *busy |= slot.is_some();
        let r = slot.as_ref()?.poll();
        if r.is_some() {
            *slot = None;
        }
        r
    }
}

// ---------------------------------------------------------------------------
// Import helpers.
// ---------------------------------------------------------------------------

/// One part to make from a work package: every job operation needing the
/// same item from the same drawing becomes one part with their total.
#[derive(Clone, Debug)]
pub struct ImportPart {
    pub description: String,
    pub name: String,
    pub drawing: DrawingRef,
    pub demands: Vec<Demand>,
    /// The material the system cuts it from, if it says.
    pub material: Option<MaterialInfo>,
}

impl ImportPart {
    pub fn qty(&self) -> u32 {
        self.demands.iter().map(|d| d.qty).sum()
    }
}

/// Fractional quantities round up: a part short is worse than one spare.
pub fn whole_qty(q: f64) -> u32 {
    if q.is_finite() && q > 0.0 { (q - 1e-9).ceil().max(1.0) as u32 } else { 0 }
}

/// Group a work package into parts to make, earliest due first within each
/// part. Parts without a DXF, or already nested, are returned as notes.
/// `on_step` is the work-order step being opened: its own parts are kept.
pub fn plan_import(wp: &WorkPackage, on_step: Option<&str>) -> (Vec<ImportPart>, Vec<String>) {
    let mut out: Vec<ImportPart> = vec![];
    let mut notes = wp.skipped.clone();
    for cp in &wp.parts {
        let label = format!("{} ({})", cp.part_name(), cp.demand.job_name);
        if let Some(wo) = cp.nested_on.as_ref().filter(|w| Some(w.as_str()) != on_step) {
            notes.push(format!("{label}: already nested on work-order operation {wo}"));
            continue;
        }
        let Some(dxf) = cp.dxf() else {
            notes.push(format!("{label}: no DXF drawing attached"));
            continue;
        };
        if cp.multi_material {
            notes.push(format!("{label}: the operation needs more than one material — check it belongs on this sheet"));
        }
        if cp.rework {
            notes.push(format!("{label}: rework"));
        }
        let mut d = cp.demand.clone();
        d.qty = whole_qty(cp.qty);
        d.drawing_id = dxf.id.clone();
        d.drawing_name = dxf.file_name.clone();
        if d.qty == 0 {
            notes.push(format!("{label}: quantity 0"));
            continue;
        }
        let key_item = cp.item.id.clone();
        let shape = |m: &Option<MaterialInfo>| m.as_ref().map(|m| m.shape_id.clone());
        match out.iter_mut().find(|p| p.name == cp.part_name() && p.drawing.id == dxf.id && p.demands.first().is_some_and(|f| f.item_id == key_item) && shape(&p.material) == shape(&cp.material)) {
            Some(p) => p.demands.push(d),
            None => out.push(ImportPart { description: cp.item.name.clone(), name: cp.part_name(), drawing: dxf.clone(), demands: vec![d], material: cp.material.clone() }),
        }
    }
    // Same name, different drawing: keep names unique so parts stay apart.
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    for p in &mut out {
        p.demands.sort_by(|a, b| due_key(&a.due).cmp(&due_key(&b.due)));
        let n = seen.entry(p.name.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            p.name = format!("{} ({})", p.name, n);
        }
    }
    (out, notes)
}

/// Undated orders sort last.
fn due_key(s: &str) -> String {
    if s.is_empty() { "~".into() } else { s.to_string() }
}

/// The app's material (its id) for a system's material: grade, then
/// material name, then shape name, each as any material of the list names
/// it (MA32); then each of their words exactly; then by common words.
pub fn pick_material(_cfg: &crate::settings::AppSettings, m: &MaterialInfo) -> Option<usize> {
    use crate::engine::material;
    let names = [&m.grade, &m.material_name, &m.name];
    for n in names {
        if let Some(i) = material::like(n) {
            return Some(i);
        }
    }
    for n in names {
        for w in n.split(|c: char| !(c.is_alphanumeric() || c == '.')).filter(|w| !w.is_empty()) {
            if let Some(i) = material::find(w) {
                return Some(i);
            }
        }
    }
    let all = names.iter().map(|s| s.to_lowercase()).collect::<Vec<_>>().join(" ");
    if all.contains("stainless") || all.contains("inox") {
        Some(1)
    } else if all.contains("alum") {
        Some(2)
    } else if all.contains("steel") || all.contains("a36") || all.contains("hrpo") || all.contains("crs") || all.contains("hrs") {
        Some(0)
    } else {
        None
    }
}

/// mm per drawing unit for a DXF / DWG `$INSUNITS` value (None: unitless or
/// a unit we don't map).
pub fn insunits_mm(v: i32) -> Option<f64> {
    match v {
        1 => Some(25.4),
        2 => Some(304.8),
        4 => Some(1.0),
        5 => Some(10.0),
        6 => Some(1000.0),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Push: the nest as a report.
// ---------------------------------------------------------------------------

fn sheet_parts(sheet: &[Placed], parts: usize) -> Vec<u32> {
    let mut n = vec![0u32; parts];
    for p in sheet {
        if let Some(c) = n.get_mut(p.part) {
            *c += 1;
        }
    }
    n
}

/// Split `made` parts over the orders, in order, each up to its need; any
/// extra goes to the last order.
pub fn allocate(made: u32, demands: &[Demand]) -> Vec<u32> {
    let mut left = made;
    let mut out: Vec<u32> = demands
        .iter()
        .map(|d| {
            let k = left.min(d.qty);
            left -= k;
            k
        })
        .collect();
    if let Some(last) = out.last_mut() {
        *last += left;
    }
    out
}

/// The nest as the system wants it. `groups` are the identical-sheet groups
/// (first sheet index, how many) and `seconds` each sheet's machine time;
/// each sheet's size is its format's (a stock sheet or remnant), else the
/// job's sheet. Only parts made for this system's orders are reported.
#[allow(clippy::too_many_arguments)]
pub fn nest_report(provider: Provider, job_name: &str, machine: &str, parts: &[Part], sheets: &[Vec<Placed>], formats: &[crate::nest::SheetFormat], groups: &[(usize, usize)], seconds: &[f64], spec: &SheetSpec) -> NestReport {
    let mine = |p: &Part| !p.erp.is_empty() && p.erp.iter().all(|d| d.provider == provider);
    let mut r = NestReport { machine: machine.to_string(), ..Default::default() };
    // Unique part numbers.
    let mut numbers: Vec<String> = vec![];
    for p in parts {
        let n = p.name.trim();
        unique_number(&mut numbers, if n.is_empty() { "Part" } else { n });
    }
    // SR1: a sheet cut several times places its parts each time.
    let placed: Vec<u32> = (0..parts.len()).map(|i| crate::nest::placed_on(sheets, formats, i) as u32).collect();
    let others: Vec<&str> = parts.iter().enumerate().filter(|(i, p)| !mine(p) && placed[*i] > 0).map(|(_, p)| p.name.as_str()).collect();
    if !others.is_empty() {
        r.notes.push(format!("{} part kind(s) not from {} left out of the report: {}", others.len(), provider.name(), others.join(", ")));
    }
    for (i, p) in parts.iter().enumerate() {
        if !mine(p) {
            continue;
        }
        let need: u32 = p.erp.iter().map(|d| d.qty).sum();
        if placed[i] > 0 {
            let split = allocate(placed[i], &p.erp);
            r.parts.push(NestPart {
                number: numbers[i].clone(),
                qty: placed[i],
                area_mm2: p.net_area(),
                contour_mm: p.cut_length(),
                item_id: p.erp.first().map_or(String::new(), |d| d.item_id.clone()),
                per_op: p.erp.iter().zip(split).filter(|(_, k)| *k > 0).map(|(d, k)| (d.job_id.clone(), d.op_id.clone(), k)).collect(),
            });
        }
        if placed[i] < need {
            let d = &p.erp[0];
            r.unplaced.push(Unplaced { file_id: d.drawing_id.clone(), file_name: if d.drawing_name.is_empty() { p.name.clone() } else { d.drawing_name.clone() }, qty: need - placed[i], reason: format!("{} of {need} placed", placed[i]) });
        }
    }
    for (g, &(first, count)) in groups.iter().enumerate() {
        let Some(s) = sheets.get(first) else { continue };
        let n = sheet_parts(s, parts.len());
        let on: Vec<(String, u32)> = n.iter().enumerate().filter(|(i, k)| **k > 0 && mine(&parts[*i])).map(|(i, k)| (numbers[i].clone(), *k)).collect();
        if on.is_empty() {
            r.notes.push(format!("Sheet {} has no {} parts and was left out", first + 1, provider.name()));
            continue;
        }
        let f = crate::engine::format_at(formats, spec, first);
        r.sheets.push(NestSheet { w_mm: f.w, h_mm: f.h, count: count as u32, runtime_s: seconds.get(first).copied().unwrap_or(0.0), name: format!("{job_name}-{}", g + 1), parts: on, remnant: f.remnant, ..Default::default() });
    }
    r
}

/// The first of `base`, "`base` #2", "`base` #3"… that isn't `taken` yet,
/// added to `taken`.
fn unique_number(taken: &mut Vec<String>, base: &str) -> String {
    let mut n = base.to_string();
    let mut k = 1;
    while taken.contains(&n) {
        k += 1;
        n = format!("{base} #{k}");
    }
    taken.push(n.clone());
    n
}

/// Every (job id, job operation id) the job's parts are made for, once each,
/// in part order.
pub fn job_ops(parts: &[Part], provider: Provider) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = vec![];
    for d in parts.iter().flat_map(|p| p.erp.iter()).filter(|d| d.provider == provider) {
        let k = (d.job_id.clone(), d.op_id.clone());
        if !v.contains(&k) {
            v.push(k);
        }
    }
    v
}

// ---------------------------------------------------------------------------
// A work-order step cut from several materials (F35, F36).
// ---------------------------------------------------------------------------

/// A part's material as the step's jobs are keyed (F35): the system's
/// material shape, else `fallback`.
fn material_ref(m: &Option<MaterialInfo>, fallback: &Ref) -> Ref {
    match m {
        Some(m) if !m.shape_id.is_empty() || !m.name.is_empty() => Ref { id: m.shape_id.clone(), name: if m.name.is_empty() { m.material_name.clone() } else { m.name.clone() } },
        _ => fallback.clone(),
    }
}

/// The materials of a work-order step's parts, in the order first met, each
/// with its system description (if given) and the indexes of its parts (F35:
/// one job per material). A part the system gives no material for goes with
/// `fallback`, the material of the row it was opened from.
pub fn split_by_material(parts: &[ImportPart], fallback: &Ref) -> Vec<(Ref, Option<MaterialInfo>, Vec<usize>)> {
    let mut out: Vec<(Ref, Option<MaterialInfo>, Vec<usize>)> = vec![];
    for (i, p) in parts.iter().enumerate() {
        let r = material_ref(&p.material, fallback);
        match out.iter_mut().find(|(k, _, _)| k.id == r.id && (!r.id.is_empty() || k.name == r.name)) {
            Some((_, info, ix)) => {
                if info.is_none() {
                    *info = p.material.clone();
                }
                ix.push(i);
            }
            None => out.push((r, p.material.clone(), vec![i])),
        }
    }
    out
}

/// Every material on a work-order step's cut list, drawing or not (F36):
/// the parts on no other step's nest, by material, as `split_by_material`
/// names them (no material: `fallback`).
pub fn step_materials(wp: &WorkPackage, step: &str, fallback: &Ref) -> Vec<Ref> {
    let mut out: Vec<Ref> = vec![];
    for cp in wp.parts.iter().filter(|p| p.nested_on.as_deref().is_none_or(|w| w == step)) {
        let r = material_ref(&cp.material, fallback);
        if !out.iter().any(|k| k.id == r.id && (!r.id.is_empty() || k.name == r.name)) {
            out.push(r);
        }
    }
    out
}

/// One job's share of a work-order step's nest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Share {
    pub job: String,
    /// The job's sheet stock item number (empty: none named).
    pub sheet_item: String,
    /// The system's material the job is cut from.
    pub material_id: String,
    pub report: NestReport,
}

/// The nest of a work-order step from the nests of its jobs, one per
/// material (F36): the system keeps one nest per step and a send replaces
/// all of it, so every material's sheets go together. Each sheet keeps its
/// own job's stock item; a part number another job already uses gets "#2",
/// "#3"… as within one job; notes name their job.
pub fn combine_reports(shares: &[Share]) -> NestReport {
    let mut r = NestReport { machine: shares.iter().map(|s| s.report.machine.clone()).find(|m| !m.trim().is_empty()).unwrap_or_default(), ..Default::default() };
    let mut numbers: Vec<String> = vec![];
    for s in shares {
        let mut renamed: std::collections::HashMap<String, String> = Default::default();
        for p in &s.report.parts {
            let n = unique_number(&mut numbers, &p.number);
            if n != p.number {
                renamed.insert(p.number.clone(), n.clone());
            }
            r.parts.push(NestPart { number: n, ..p.clone() });
        }
        let num = |n: &String| renamed.get(n).cloned().unwrap_or_else(|| n.clone());
        for sh in &s.report.sheets {
            r.sheets.push(NestSheet { parts: sh.parts.iter().map(|(n, q)| (num(n), *q)).collect(), item: if sh.item.is_empty() { s.sheet_item.clone() } else { sh.item.clone() }, material_id: if sh.material_id.is_empty() { s.material_id.clone() } else { sh.material_id.clone() }, ..sh.clone() });
        }
        r.unplaced.extend(s.report.unplaced.iter().cloned());
        let many = shares.len() > 1;
        r.notes.extend(s.report.notes.iter().map(|n| if many { format!("{}: {n}", s.job) } else { n.clone() }));
    }
    r
}

/// A job open here on a work-order step, as the send sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepJob {
    pub name: String,
    pub material_id: String,
    pub material_name: String,
    /// It has nested sheets.
    pub nested: bool,
}

/// Why a work-order step's nest can't be sent yet (F36): a material the step
/// was opened with has no job open here, or a job on it isn't nested. Its
/// sheets would be lost from the step, as a send replaces the whole nest.
pub fn step_not_ready(provider: Provider, expected: &[(String, String)], jobs: &[StepJob]) -> Option<String> {
    let mut gaps: Vec<String> = vec![];
    for (id, name) in expected {
        if !jobs.iter().any(|j| &j.material_id == id) {
            gaps.push(format!("{name}: its job isn't open here (open it from the Library, or open the work order again to make it; if its drawings couldn't be read, fix them first)"));
        }
    }
    for j in jobs.iter().filter(|j| !j.nested) {
        gaps.push(format!("{}: not nested yet", j.name));
    }
    if gaps.is_empty() {
        return None;
    }
    Some(format!("Nothing sent. {} keeps one nest per work-order step and a send replaces all of it, so every material on the step goes together. Not ready — {}.", provider.name(), gaps.join("; ")))
}

/// Show an ISO date-time as its date.
pub fn day(s: &str) -> &str {
    s.get(..10).unwrap_or(s)
}

/// A stand-in API server for tests.
#[cfg(test)]
pub(crate) mod mock {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// A stand-in Fulcrum on localhost: answers by path, records requests.
    pub fn mock(answers: Vec<(&'static str, u16, String)>) -> (String, Arc<Mutex<Vec<(String, String, String)>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = format!("http://{}", l.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(vec![]));
        let seen2 = seen.clone();
        std::thread::spawn(move || {
            for stream in l.incoming() {
                let Ok(mut st) = stream else { break };
                let mut rd = BufReader::new(st.try_clone().unwrap());
                let mut first = String::new();
                rd.read_line(&mut first).unwrap();
                let mut len = 0usize;
                let mut auth = String::new();
                loop {
                    let mut h = String::new();
                    rd.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    let lower = h.to_ascii_lowercase();
                    if let Some(v) = lower.strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                    if lower.starts_with("authorization:") {
                        auth = h.trim().to_string();
                    }
                }
                let mut body = vec![0u8; len];
                rd.read_exact(&mut body).unwrap();
                let target = first.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
                let path = target.split('?').next().unwrap().to_string();
                seen2.lock().unwrap().push((target.clone(), auth, String::from_utf8_lossy(&body).to_string()));
                let (code, text) = answers.iter().find(|a| path.ends_with(a.0)).map(|a| (a.1, a.2.clone())).unwrap_or((404, String::new()));
                let _ = write!(st, "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len());
            }
        });
        (addr, seen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nest::Shape;

    fn demand(job: &str, op: &str, qty: u32, due: &str) -> Demand {
        Demand { provider: Provider::Fulcrum, job_id: job.into(), job_name: format!("Job {job}"), op_id: op.into(), item_to_make_id: String::new(), item_id: "item1".into(), qty, customer: String::new(), due: due.into(), drawing_id: "att1".into(), drawing_name: "bracket.dxf".into(), order: Default::default() }
    }

    fn part(name: &str, erp: Vec<Demand>) -> Part {
        Part { name: name.into(), shape: Shape::Rectangle, w: 100.0, h: 50.0, qty: 1, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp, bevels: vec![] }
    }

    fn at(part: usize, x: f64) -> Placed {
        Placed { part, x, y: 5.0, w: 100.0, h: 50.0, turns: 0, mirror: false, spin: Default::default() }
    }

    #[test]
    fn a_step_cut_from_several_materials_makes_one_job_each_and_one_nest() {
        // F35: the parts of one work-order step, by the material each is cut from.
        let mi = |id: &str, name: &str| Some(MaterialInfo { shape_id: id.into(), name: name.into(), ..Default::default() });
        let ip = |name: &str, m: Option<MaterialInfo>| ImportPart { description: String::new(), name: name.into(), drawing: DrawingRef { id: name.into(), ..Default::default() }, demands: vec![], material: m };
        let parts = vec![ip("A", mi("AL-11GA", "5052 11GA")), ip("B", mi("AL-125", "5052 1/8")), ip("C", mi("AL-11GA", "5052 11GA")), ip("D", None)];
        let row = Ref { id: "AL-125".into(), name: "5052 1/8".into() };
        let s = split_by_material(&parts, &row);
        assert_eq!(s.iter().map(|(r, _, ix)| (r.id.as_str(), r.name.as_str(), ix.clone())).collect::<Vec<_>>(), vec![("AL-11GA", "5052 11GA", vec![0, 2]), ("AL-125", "5052 1/8", vec![1, 3])], "a part without a material goes with the row's");

        // F36: one nest for the step, each sheet with its own job's stock item;
        // a part number the other job uses too is told apart.
        let share = |job: &str, item: &str, sheet: &str| Share {
            job: job.into(),
            sheet_item: item.into(),
            material_id: format!("mat-{job}"),
            report: NestReport {
                machine: "Fiber 1".into(),
                parts: vec![NestPart { number: "BRK-1".into(), qty: 4, per_op: vec![("j".into(), format!("jo-{job}"), 4)], ..Default::default() }],
                sheets: vec![NestSheet { name: sheet.into(), count: 2, parts: vec![("BRK-1".into(), 2)], ..Default::default() }],
                unplaced: vec![Unplaced { file_name: format!("{job}.dxf"), qty: 1, ..Default::default() }],
                notes: vec!["Sheet 3 has no Fulcrum parts and was left out".into()],
            },
        };
        let r = combine_reports(&[share("WO-7 11GA", "SHT-11", "WO-7 11GA-1"), share("WO-7 1/8", "", "WO-7 1/8-1")]);
        assert_eq!(r.machine, "Fiber 1");
        assert_eq!(r.parts.iter().map(|p| p.number.as_str()).collect::<Vec<_>>(), vec!["BRK-1", "BRK-1 #2"]);
        assert_eq!(r.parts[1].per_op[0].1, "jo-WO-7 1/8", "each part keeps its own orders");
        assert_eq!(r.sheets.iter().map(|s| (s.name.as_str(), s.item.as_str(), s.parts[0].0.as_str())).collect::<Vec<_>>(), vec![("WO-7 11GA-1", "SHT-11", "BRK-1"), ("WO-7 1/8-1", "", "BRK-1 #2")]);
        assert_eq!(r.sheets.iter().map(|s| s.material_id.as_str()).collect::<Vec<_>>(), vec!["mat-WO-7 11GA", "mat-WO-7 1/8"], "F40: each sheet knows its material");
        assert_eq!(r.unplaced.len(), 2);
        assert_eq!(r.notes[1], "WO-7 1/8: Sheet 3 has no Fulcrum parts and was left out");
        // One job alone is reported as it is.
        let one = combine_reports(&[share("J", "", "J-1")]);
        assert_eq!((one.parts[0].number.as_str(), one.notes[0].as_str()), ("BRK-1", "Sheet 3 has no Fulcrum parts and was left out"));

        // Nothing is sent while a material's job is missing or not nested.
        let expected = vec![("AL-11GA".to_string(), "5052 11GA".to_string()), ("AL-125".to_string(), "5052 1/8".to_string())];
        let job = |name: &str, id: &str, nested: bool| StepJob { name: name.into(), material_id: id.into(), material_name: String::new(), nested };
        let why = step_not_ready(Provider::Fulcrum, &expected, &[job("WO-7 11GA", "AL-11GA", true)]).unwrap();
        assert!(why.contains("5052 1/8: its job isn't open here") && why.starts_with("Nothing sent. Fulcrum keeps one nest per work-order step"), "{why}");
        let why = step_not_ready(Provider::Fulcrum, &expected, &[job("WO-7 11GA", "AL-11GA", true), job("WO-7 1/8", "AL-125", false)]).unwrap();
        assert!(why.contains("WO-7 1/8: not nested yet") && !why.contains("isn't open"), "{why}");
        assert_eq!(step_not_ready(Provider::Fulcrum, &expected, &[job("WO-7 11GA", "AL-11GA", true), job("WO-7 1/8", "AL-125", true)]), None);
    }

    #[test]
    fn made_parts_fill_the_earliest_orders_first_and_extras_go_last() {
        let d = [demand("j1", "o1", 3, ""), demand("j2", "o2", 2, "")];
        assert_eq!(allocate(5, &d), vec![3, 2]);
        assert_eq!(allocate(4, &d), vec![3, 1]);
        assert_eq!(allocate(7, &d), vec![3, 4], "extras go to the last order");
        assert_eq!(allocate(0, &d), vec![0, 0]);
    }

    #[test]
    fn fractional_quantities_round_up() {
        assert_eq!((whole_qty(2.0), whole_qty(2.2), whole_qty(0.3), whole_qty(0.0), whole_qty(f64::NAN)), (2, 3, 1, 0, 0));
    }

    #[test]
    fn the_report_counts_sheets_parts_and_orders() {
        let parts = vec![part("BRK-1", vec![demand("j1", "o1", 3, "2026-11-01"), demand("j2", "o2", 3, "2026-11-09")]), part("Shop scrap", vec![]), part("PLT-2", vec![demand("j3", "o3", 4, "")])];
        // Two identical sheets (2× BRK-1 + 1× shop part each) and one with 1× PLT-2.
        let sheets = vec![vec![at(0, 5.0), at(0, 110.0), at(1, 220.0)], vec![at(0, 5.0), at(0, 110.0), at(1, 220.0)], vec![at(2, 5.0)]];
        let groups = [(0, 2), (2, 1)];
        let spec = SheetSpec { w: 3048.0, h: 1524.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let r = nest_report(Provider::Fulcrum, "W45", "Laser", &parts, &sheets, &[], &groups, &[120.0, 120.0, 60.0], &spec);
        assert_eq!(r.parts.len(), 2);
        assert_eq!((r.parts[0].number.as_str(), r.parts[0].qty), ("BRK-1", 4));
        assert_eq!(r.parts[0].per_op, vec![("j1".into(), "o1".into(), 3), ("j2".into(), "o2".into(), 1)]);
        assert!((r.parts[0].area_mm2 - 5000.0).abs() < 1e-6 && (r.parts[0].contour_mm - 300.0).abs() < 1e-6);
        assert_eq!(r.sheets.len(), 2);
        assert_eq!((r.sheets[0].count, r.sheets[0].runtime_s, r.sheets[0].name.as_str()), (2, 120.0, "W45-1"));
        assert_eq!(r.sheets[0].parts, vec![("BRK-1".into(), 2)], "the shop's own part isn't reported");
        // BRK-1 needs 6, 4 placed; PLT-2 needs 4, 1 placed.
        assert_eq!(r.unplaced.iter().map(|u| (u.file_name.as_str(), u.qty)).collect::<Vec<_>>(), vec![("bracket.dxf", 2), ("bracket.dxf", 3)]);
        assert!(r.notes.iter().any(|n| n.contains("Shop scrap")));
        assert_eq!(job_ops(&parts, Provider::Fulcrum), vec![("j1".into(), "o1".into()), ("j2".into(), "o2".into()), ("j3".into(), "o3".into())]);
    }

    #[test]
    fn duplicate_part_names_get_numbered() {
        let parts = vec![part("A", vec![demand("j", "o1", 1, "")]), part("A", vec![demand("j", "o2", 1, "")])];
        let sheets = vec![vec![at(0, 5.0), at(1, 110.0)]];
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let r = nest_report(Provider::Fulcrum, "J", "", &parts, &sheets, &[], &[(0, 1)], &[10.0], &spec);
        assert_eq!(r.parts.iter().map(|p| p.number.as_str()).collect::<Vec<_>>(), vec!["A", "A #2"]);
        assert_eq!(r.sheets[0].parts, vec![("A".into(), 1), ("A #2".into(), 1)]);
    }

    fn cut(job: &str, op: &str, item: &str, number: &str, qty: f64, due: &str, drawings: Vec<DrawingRef>) -> CutPart {
        let mut d = demand(job, op, 0, due);
        d.item_id = item.into();
        CutPart { demand: d, qty, item: Ref { id: item.into(), name: format!("{number} name") }, item_number: number.into(), revision: String::new(), material: None, drawings, rework: false, multi_material: false, nested_on: None }
    }

    fn dr(id: &str, f: &str, op: bool) -> DrawingRef {
        DrawingRef { id: id.into(), file_name: f.into(), op_specific: op }
    }

    #[test]
    fn import_merges_one_item_across_jobs_and_skips_parts_without_a_dxf() {
        let wp = WorkPackage {
            parts: vec![
                cut("j2", "o2", "i1", "BRK-1", 3.0, "2026-11-09", vec![dr("a1", "BRK-1.dxf", false)]),
                cut("j1", "o1", "i1", "BRK-1", 2.5, "2026-11-01", vec![dr("a1", "BRK-1.dxf", false)]),
                cut("j1", "o3", "i2", "PLT-2", 1.0, "", vec![dr("p", "PLT-2.pdf", false), dr("a3", "PLT-2-laser.DXF", true), dr("a2", "PLT-2.dxf", false)]),
                cut("j1", "o4", "i3", "NOPE", 1.0, "", vec![dr("p", "x.pdf", false)]),
            ],
            skipped: vec!["j9/o9: notFound".into()],
        };
        let (parts, notes) = plan_import(&wp, None);
        assert_eq!(parts.len(), 2);
        assert_eq!((parts[0].name.as_str(), parts[0].qty()), ("BRK-1", 6), "3 + 2.5 rounded up");
        assert_eq!(parts[0].demands.iter().map(|d| d.job_id.as_str()).collect::<Vec<_>>(), vec!["j1", "j2"], "earliest due first");
        assert_eq!(parts[1].drawing.id, "a3", "the operation's own DXF wins");
        assert_eq!(notes.len(), 2);
        assert!(notes[1].contains("NOPE") && notes[1].contains("no DXF"));
    }

    #[test]
    fn materials_map_through_grades_aliases_and_words() {
        let cfg = crate::settings::AppSettings::default();
        let m = |grade: &str, name: &str| pick_material(&cfg, &MaterialInfo { grade: grade.into(), material_name: name.into(), ..Default::default() });
        assert_eq!(m("304", "Stainless Steel 304 Sheet 1/4\""), Some(1));
        assert_eq!(m("", "Aluminum 5052 Sheet"), Some(2));
        assert_eq!(m("A36", "Hot Rolled Steel Plate"), Some(0));
        assert_eq!(m("", "Copper"), None);
    }

    #[test]
    fn an_erp_material_finds_any_material_of_the_list() {
        // MA32: grade, material name, shape name, each through the whole list
        // (DEMO 316 here) before their single words and the common words.
        use crate::engine::material::{self, List, Material};
        let cfg = crate::settings::AppSettings::default();
        let mut l = List::seed(&cfg);
        l.add(Material { id: 0, name: "DEMO 316".into(), other_names: vec!["AISI 316".into()], standard: 100, density: None, program_name: Some("DEMO316".into()), program_code: Some("0316".into()), machine_ref: None }).unwrap();
        material::install(l);
        let m = |grade: &str, name: &str| pick_material(&cfg, &MaterialInfo { grade: grade.into(), material_name: name.into(), ..Default::default() });
        assert_eq!(m("aisi 316", "Stainless Steel Sheet"), Some(3), "the grade, by another name");
        assert_eq!(m("", "DEMO 316 Sheet 10GA"), Some(3), "a name the material name holds, before its word 316");
        assert_eq!(m("0316", ""), Some(3), "its code in programs");
        assert_eq!(m("", "Stainless Steel 316 Sheet"), Some(1), "no DEMO name in it: stainless, as before");
        assert_eq!(m("DEMO-COPPER", ""), None);
        assert_eq!(m("1", ""), None, "a plain number is no material number");
    }

    #[test]
    fn mapped_operations_and_machines_pick_the_work_and_the_machine() {
        let r = |id: &str| Ref { id: id.into(), name: format!("{id} name") };
        let mut i = Integration::new(Provider::Fulcrum);
        assert_eq!(i.work_orders, WorkOrders::Planner, "F18: the planner makes work orders by default");
        assert!(i.ours("anything"), "F20: everything shows until something is mapped");
        i.set_station(false, &r("laser"), "Fiber 1");
        i.set_station(false, &r("thin"), "Fiber 2");
        i.set_station(true, &r("eq6"), "Fiber 2");
        assert!(i.ours("laser") && !i.ours("saw"));
        assert_eq!(i.machine_for("laser", ""), Some("Fiber 1".into()));
        assert_eq!(i.machine_for("laser", "eq6"), Some("Fiber 2".into()), "F21: the scheduled machine wins");
        assert_eq!(i.machine_for("laser", "eq-other"), Some("Fiber 1".into()));
        assert_eq!(i.machine_for("saw", "eq6"), Some("Fiber 2".into()));
        assert_eq!(i.machine_for("saw", ""), None);
        // Unmapping removes the row.
        i.set_station(false, &r("thin"), "");
        assert_eq!(i.stations.len(), 1);
    }

    /// A connector answering from memory.
    struct Fake {
        groups: Vec<Group>,
        steps: Vec<(String, Vec<WorkOrderStep>)>,
    }

    impl Connector for Fake {
        fn check(&self) -> Result<String, String> {
            Ok(String::new())
        }
        fn groups(&self, _: &GroupFilter) -> Result<Vec<Group>, String> {
            Ok(self.groups.clone())
        }
        fn work_package(&self, _: &[(String, String, String)]) -> Result<WorkPackage, String> {
            Ok(Default::default())
        }
        fn download(&self, _: &DrawingRef) -> Result<Vec<u8>, String> {
            Ok(vec![])
        }
        fn send_nest(&self, _: &str, _: &ErpJob, _: &[(String, String)], _: &NestReport) -> Result<SendResult, String> {
            Ok(Default::default())
        }
        fn stations(&self) -> Result<Vec<StationInfo>, String> {
            Ok(vec![])
        }
        fn work_order_steps(&self, wo: &str) -> Result<Vec<WorkOrderStep>, String> {
            Ok(self.steps.iter().find(|s| s.0 == wo).map_or(vec![], |s| s.1.clone()))
        }
    }

    #[test]
    fn the_planners_work_order_is_the_one_holding_the_job_operations() {
        let r = |id: &str, n: &str| Ref { id: id.into(), name: n.into() };
        let nest = |wo: &str, step: &str, status: &str| NestRef { work_order: r(wo, &format!("WO {wo}")), op_id: step.into(), status: status.into(), ..Default::default() };
        let step = |id: &str, op: &str, jobs: &[&str]| WorkOrderStep { id: id.into(), operation: r(op, op), job_ops: jobs.iter().map(|j| ("J".to_string(), "J".to_string(), j.to_string(), String::new())).collect(), ..Default::default() };
        let ops = vec![("J".to_string(), "jo1".to_string()), ("J".to_string(), "jo2".to_string())];
        let fake = |groups: Vec<Group>, steps: Vec<(String, Vec<WorkOrderStep>)>| Fake { groups, steps };
        let g = |op: &str, nests: Vec<NestRef>| Group { operation: r(op, op), nests, ..Default::default() };

        // One work order holds both, on the laser step (its saw step doesn't count).
        let f = fake(vec![g("laser", vec![nest("w1", "s1", "approved")])], vec![("w1".into(), vec![step("s0", "saw", &["jo1"]), step("s1", "laser", &["jo1", "jo2"])])]);
        let a = find_work_order(&f, "laser", &ops).unwrap();
        assert_eq!(a.found, Some(WorkOrderRef { id: "w1".into(), op_id: "s1".into(), name: "WO w1".into(), number: None }));
        assert_eq!(a.missing, 0);

        // Only one of the two is on it.
        let f = fake(vec![g("laser", vec![nest("w1", "s1", "scheduled")])], vec![("w1".into(), vec![step("s1", "laser", &["jo2"])])]);
        assert_eq!(find_work_order(&f, "laser", &ops).unwrap().missing, 1);

        // Split over two work orders: listed, none chosen.
        let f = fake(vec![g("laser", vec![nest("w1", "s1", "approved"), nest("w2", "s2", "approved")])], vec![("w1".into(), vec![step("s1", "laser", &["jo1"])]), ("w2".into(), vec![step("s2", "laser", &["jo2"])])]);
        let a = find_work_order(&f, "laser", &ops).unwrap();
        assert!(a.found.is_none() && a.several.len() == 2);

        // Finished work orders and other operations are not looked at.
        let f = fake(vec![g("laser", vec![nest("w1", "s1", "complete")]), g("saw", vec![nest("w3", "s3", "approved")])], vec![("w1".into(), vec![step("s1", "laser", &["jo1"])]), ("w3".into(), vec![step("s3", "saw", &["jo1"])])]);
        assert_eq!(find_work_order(&f, "laser", &ops).unwrap(), Attach::default());
    }

    #[test]
    fn the_token_only_goes_over_https() {
        assert!(check_url("https://api.fulcrumpro.com").is_ok());
        assert!(check_url("http://127.0.0.1:5000").is_ok() && check_url("http://localhost/x").is_ok());
        assert!(check_url("http://api.fulcrumpro.com").is_err());
        assert!(check_url("http://localhost.evil.com").is_err());
        assert!(check_url("ftp://x").is_err());
    }

    #[test]
    fn the_token_comes_from_the_session_first() {
        let i = Integration::new(Provider::Fulcrum);
        assert_eq!(token(&i, "  abc ").unwrap(), "abc");
    }

    /// F37: a token remembered in Settings is used before one left in the
    /// environment, so it still works after the program is opened again.
    #[test]
    fn a_remembered_token_comes_before_the_environment() {
        let read = |enc: &str| if enc == "0a0b" { Ok("remembered".to_string()) } else { Err("can't read it".to_string()) };
        let mut i = Integration::new(Provider::Fulcrum);
        assert_eq!(token_with(&i, "", Some(" from-env "), read).unwrap(), "from-env");
        assert!(token_with(&i, "", Some("  "), read).unwrap_err().starts_with("No Fulcrum API token yet"));
        i.token_enc = "0a0b".into();
        assert_eq!(token_from(&i, "", Some("from-env")), Some(TokenFrom::Remembered));
        assert_eq!(token_with(&i, "", Some("from-env"), read).unwrap(), "remembered");
        assert_eq!(token_with(&i, " typed ", Some("from-env"), read).unwrap(), "typed");
        // One that can't be read back gives way to the environment's.
        i.token_enc = "ffff".into();
        assert_eq!(token_with(&i, "", Some("from-env"), read).unwrap(), "from-env");
        assert_eq!(token_with(&i, "", None, read).unwrap_err(), "can't read it");
    }

    /// F37 on Windows: a token really remembered (DPAPI) is read back and
    /// used before the environment's. Needs a signed-in Windows account
    /// (CI's runner can't encrypt with DPAPI): `cargo test -- --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs a signed-in Windows account for DPAPI"]
    fn a_token_remembered_with_windows_comes_before_the_environment() {
        let mut i = Integration::new(Provider::Fulcrum);
        i.token_enc = crate::settings::protect("DEMO-remembered-token").unwrap();
        assert_eq!(token_with(&i, "", Some("DEMO-env-token"), crate::settings::unprotect).unwrap(), "DEMO-remembered-token");
    }
}
