//! FulcrumPro (ERP/MES) connector, Public API v1
//! (https://api.fulcrumpro.com/swagger/v1/swagger.json; Fulcrum rules F… in MECHANICS.md).
//!
//! Fulcrum has endpoints made for nesting programs:
//! - `POST /api/nesting/nestable-jobs/list`: work waiting to be nested, per
//!   material shape + operation;
//! - `POST /api/nesting/work-package-manifest`: the cut list for chosen job
//!   operations, with the DXF attachment ids;
//! - `POST /api/work-orders`: a work order from those job operations;
//! - `PUT /api/work-orders/{wo}/operations/{op}/nesting-setup`: the nest
//!   (sheets, parts per sheet, quantity per job operation, unplaced parts);
//! - `POST /api/attachments`: the nest report, on the work-order operation.

use super::http::Client;
use super::*;
use serde::{Deserialize, Serialize};

pub const DEFAULT_URL: &str = "https://api.fulcrumpro.com";
/// Largest page the API accepts.
const PAGE: usize = 500;
/// The manifest takes 1–500 job operations per request.
const MANIFEST_MAX: usize = 500;
/// A work order takes at most 500 job operations.
const WORK_ORDER_MAX: usize = 500;

/// The description on a nest report this app put on a work-order step: the
/// next send replaces the files carrying it and no others (F42).
const REPORT_MARK: &str = "Nest report from nestpro";
/// Jobs asked for in one request, and rows of theirs per page (F43).
const JOBS_MAX: usize = 200;
const ROWS: usize = 1000;
/// How far a stock item's side may be from the sheet's, mm (F40).
const SIDE_TOL: f64 = 1.0;

/// Values Fulcrum accepts for `nestingSoftware` (WorkOrderNestingSetupNestingSoftwareEnum).
pub const SOFTWARE: [&str; 11] = ["unknown", "proNest", "nestingCenter", "radan", "lantek", "drAbe", "boost", "sigmaNest", "cadman", "fulcrum", "metamation"];

pub struct Fulcrum {
    http: Client,
    units: Units,
    approve: bool,
    software: String,
}

impl Fulcrum {
    pub fn new(base: &str, token: String, units: Units, approve: bool, software: &str) -> Self {
        let software = SOFTWARE.iter().find(|s| s.eq_ignore_ascii_case(software)).unwrap_or(&"unknown").to_string();
        Fulcrum { http: Client::new(base, token, "Fulcrum"), units, approve, software }
    }

    /// Find a catalog item's id by its number (exact, any case), its latest
    /// revision first. Asking for the latest only would miss stock sheets:
    /// Fulcrum leaves many of them unmarked (F40).
    pub fn item_id_by_number(&self, number: &str) -> Result<Option<String>, String> {
        let body = serde_json::json!({ "numbers": [{ "query": number.trim(), "mode": "equal", "casingOption": "caseInsensitive" }] });
        let v: Vec<ItemListDto> = self.http.post_json("/api/items/list/v2", &[("Skip", "0".into()), ("Take", "50".into())], &body)?;
        let mut same: Vec<ItemListDto> = v.into_iter().filter(|i| i.number.trim().eq_ignore_ascii_case(number.trim())).collect();
        same.sort_by_key(|i| !i.is_latest());
        Ok(same.into_iter().next().map(|i| i.id))
    }

    fn jobs(&self, filter: &serde_json::Value) -> Result<Vec<JobInfo>, String> {
        let mut jobs = vec![];
        for page in 0..50 {
            let q = [("Skip", (page * PAGE).to_string()), ("Take", PAGE.to_string())];
            let v: Vec<JobInfo> = self.http.post_json("/api/jobs/list", &q, filter)?;
            let n = v.len();
            jobs.extend(v);
            if n < PAGE {
                break;
            }
        }
        Ok(jobs)
    }

    /// Every row a request lists for these jobs.
    fn rows_of_jobs<T: serde::de::DeserializeOwned + Default>(&self, path: &str, jobs: &[&str]) -> Result<Vec<T>, String> {
        let mut out = vec![];
        for page in 0..50 {
            let q = [("skip", (page * ROWS).to_string()), ("take", ROWS.to_string())];
            let p: Paged<T> = self.http.post_json(path, &q, &serde_json::json!({ "jobIds": jobs }))?;
            let n = p.data.len();
            out.extend(p.data);
            if !p.has_next_page || n == 0 {
                break;
            }
        }
        Ok(out)
    }

    /// The stock items cut from a material, archived ones left out (F40).
    fn stock_of(&self, material_id: &str) -> Result<Vec<ItemListDto>, String> {
        let body = serde_json::json!({ "materialIds": [material_id], "isArchived": false });
        self.http.post_json("/api/items/list/v2", &[("Skip", "0".into()), ("Take", PAGE.to_string())], &body)
    }

    /// F48: the numbers of these work orders, by id: the nesting list names
    /// them without. Any that can't be read keeps going by its name.
    fn order_numbers(&self, ids: &[String]) -> std::collections::HashMap<String, i64> {
        let mut out = std::collections::HashMap::new();
        for some in ids.chunks(PAGE) {
            let q = [("Skip", "0".to_string()), ("Take", PAGE.to_string())];
            let r: Result<PagedOrBare<WorkOrderDto>, String> = self.http.post_json("/api/work-orders/list", &q, &serde_json::json!({ "workOrderIds": some }));
            out.extend(r.into_iter().flat_map(PagedOrBare::rows).filter_map(|w| Some((w.id, w.number?))));
        }
        out
    }

    /// Each sheet's stock item id: the number typed for it, else the stock
    /// item of its material and size (F40). A sheet without one is a fault.
    fn sheet_items(&self, nest: &NestReport, typed: &str, res: &mut SendResult) -> Vec<Option<String>> {
        let mut numbers: std::collections::HashMap<String, Option<String>> = Default::default();
        let mut stock: std::collections::HashMap<String, Result<Vec<ItemListDto>, String>> = Default::default();
        let mut out = vec![];
        for (k, s) in nest.sheets.iter().enumerate() {
            let n = if s.item.trim().is_empty() { typed.trim() } else { s.item.trim() };
            let mut id = None;
            if !n.is_empty() {
                id = numbers
                    .entry(n.to_string())
                    .or_insert_with(|| {
                        let r = self.item_id_by_number(n);
                        match &r {
                            Ok(Some(_)) => {}
                            Ok(None) => res.issues.push(format!("No Fulcrum item is numbered \"{n}\", so the stock was looked up by material and size.")),
                            Err(e) => res.issues.push(format!("Couldn't look up the sheet item \"{n}\": {e}")),
                        }
                        r.ok().flatten()
                    })
                    .clone();
            }
            if id.is_none() {
                let r2 = |x: f64| (x * 100.0).round() / 100.0;
                let size = format!("{} × {} {}", r2(s.w_mm / self.units.mm()), r2(s.h_mm / self.units.mm()), if self.units == Units::Inch { "in" } else { "mm" });
                let found = if s.material_id.is_empty() {
                    Err("the job's material isn't linked to a Fulcrum material".to_string())
                } else {
                    match stock.entry(s.material_id.clone()).or_insert_with(|| self.stock_of(&s.material_id)) {
                        Ok(items) => stock_item(items, s),
                        Err(e) => Err(format!("couldn't look up the stock: {e}")),
                    }
                };
                match found {
                    Ok(i) => id = Some(i),
                    Err(why) => res.faults.push(format!("Sheet {} ({size}) has no stock item: {why}. Type the item number under Sheet stock item and send again.", k + 1)),
                }
            }
            out.push(id);
        }
        out
    }
}

/// F47: the sizes of a material's full sheets, long side first, mm, each
/// once, largest first.
fn full_sheet_sizes(items: &[ItemListDto]) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = vec![];
    for m in items.iter().filter_map(|i| i.material_details.as_ref()).filter(|m| !m.is_remnant) {
        let side = |x: Option<f64>| Some((thickness_mm(x, m.unit.as_deref())? * 1000.0).round() / 1000.0);
        let (Some(a), Some(b)) = (side(m.material_length), side(m.material_width)) else { continue };
        let (w, h) = (a.max(b), a.min(b));
        if !out.iter().any(|s| (s.0 - w).abs() <= SIDE_TOL && (s.1 - h).abs() <= SIDE_TOL) {
            out.push((w, h));
        }
    }
    out.sort_by(|a, b| (b.0 * b.1).total_cmp(&(a.0 * a.1)));
    out
}

/// F40: the one stock item of a sheet's size, stored either way round. An
/// item of the same kind (sheet or remnant) goes first.
fn stock_item(items: &[ItemListDto], s: &NestSheet) -> Result<String, String> {
    let near = |a: f64, b: f64| (a - b).abs() <= SIDE_TOL;
    let fits: Vec<(&ItemListDto, bool)> = items
        .iter()
        .filter_map(|i| {
            let m = i.material_details.as_ref()?;
            let side = |x: Option<f64>| thickness_mm(x, m.unit.as_deref());
            let (w, l) = (side(m.material_width)?, side(m.material_length)?);
            ((near(w, s.w_mm) && near(l, s.h_mm)) || (near(w, s.h_mm) && near(l, s.w_mm))).then_some((i, m.is_remnant))
        })
        .collect();
    let same: Vec<&ItemListDto> = fits.iter().filter(|f| f.1 == s.remnant).map(|f| f.0).collect();
    let mut pick = if same.is_empty() { fits.iter().map(|f| f.0).collect() } else { same };
    // An item kept in several revisions: its latest.
    if pick.len() > 1 && pick.iter().filter(|i| i.is_latest()).count() == 1 && pick.iter().all(|i| i.number == pick[0].number) {
        pick.retain(|i| i.is_latest());
    }
    match &pick[..] {
        [] => Err("Fulcrum has none of this material and size".into()),
        [one] => Ok(one.id.clone()),
        many => Err(format!("Fulcrum has several of this material and size ({})", many.iter().map(|i| i.number.as_str()).collect::<Vec<_>>().join(", "))),
    }
}

// ---- Fulcrum's JSON (only the fields used; everything optional) ----

/// Puts the derive and serde lines that open a block on each struct in it.
macro_rules! dto {
    (#[$d:meta] #[$s:meta] $($(#[$m:meta])* pub struct $n:ident $(<$t:ident>)? { $($body:tt)* })*) => {$(
        $(#[$m])*
        #[$d]
        #[$s]
        pub struct $n $(<$t>)? { $($body)* }
    )*};
}

dto! {
    #[derive(Deserialize, Default, Debug)]
    #[serde(rename_all = "camelCase", default)]

    #[derive(Clone)]
    pub struct RefDto {
        pub id: Option<String>,
        pub name: Option<String>,
    }

    pub struct Paged<T> {
        pub data: Vec<T>,
        pub has_next_page: bool,
        pub total_count: i64,
    }

    pub struct ValidateDto {
        pub name: String,
        pub domain: String,
        pub expiration_utc: String,
    }

    pub struct GroupDto {
        #[serde(deserialize_with = "ref_or_null")]
        pub material: RefDto,
        #[serde(deserialize_with = "ref_or_null")]
        pub operation: RefDto,
        pub earliest_scheduled_start_utc: Option<String>,
        pub job_operations: Vec<GroupJobOpDto>,
        pub work_order_operations: Vec<GroupWoOpDto>,
    }

    pub struct GroupJobOpDto {
        pub job_operation_id: String,
        #[serde(deserialize_with = "ref_or_null")]
        pub job: RefDto,
        #[serde(deserialize_with = "ref_or_null")]
        pub item: RefDto,
        pub item_to_make_id: Option<String>,
        pub quantity_to_make: f64,
        pub customer_name: Option<String>,
        #[serde(deserialize_with = "ref_or_null")]
        pub sales_order: RefDto,
        pub production_due_date_utc: Option<String>,
        pub scheduled_start_utc: Option<String>,
        pub is_rework: bool,
        pub has_multiple_materials: bool,
    }

    pub struct GroupWoOpDto {
        pub work_order_operation_id: String,
        #[serde(deserialize_with = "ref_or_null")]
        pub work_order: RefDto,
        pub status: Option<String>,
        pub operation_status: Option<String>,
        pub sheet_count: u32,
        pub part_count: u32,
        pub machine_time_seconds: f64,
        pub is_nested: bool,
    }

    pub struct ManifestDto {
        pub parts: Vec<ManifestPartDto>,
        pub skipped: Vec<SkippedDto>,
    }

    pub struct ManifestPartDto {
        pub job_operation_id: String,
        #[serde(deserialize_with = "ref_or_null")]
        pub job: RefDto,
        pub customer_name: Option<String>,
        pub production_due_date_utc: Option<String>,
        #[serde(deserialize_with = "ref_or_null")]
        pub item: RefDto,
        pub item_number: Option<String>,
        pub item_revision: Option<String>,
        pub item_to_make_id: String,
        pub quantity_to_make: f64,
        pub work_order_operation_id: Option<String>,
        pub is_rework: bool,
        pub has_multiple_materials: bool,
        pub material: Option<MaterialDto>,
        pub drawings: Vec<DrawingDto>,
    }

    pub struct MaterialDto {
        pub material_shape_id: String,
        pub name: String,
        pub form: Option<String>,
        pub material_name: Option<String>,
        pub grade: Option<String>,
        pub thickness: Option<f64>,
        pub thickness_description: Option<String>,
        pub dimension_units: Option<String>,
    }

    pub struct DrawingDto {
        pub attachment_id: String,
        pub file_name: String,
        pub owner_type: Option<String>,
        pub is_operation_specific: bool,
    }

    pub struct SkippedDto {
        pub job_id: String,
        pub job_operation_id: String,
        pub reason: String,
    }

    pub struct CreatedDto {
        pub id: String,
    }

    pub struct WorkOrderDto {
        pub id: String,
        pub number: Option<i64>,
        pub name: Option<String>,
    }

    pub struct WoOpDto {
        pub id: String,
        pub order: i32,
        pub status: Option<String>,
        #[serde(deserialize_with = "ref_or_null")]
        pub operation: RefDto,
        #[serde(deserialize_with = "ref_or_null")]
        pub scheduled_equipment: RefDto,
        pub scheduled_start_utc: Option<String>,
        pub is_nested: bool,
        pub job_operations: Vec<WoOpJobOpDto>,
    }

    pub struct WoOpJobOpDto {
        pub job_id: String,
        pub job_number: Option<i64>,
        pub job_name: Option<String>,
        pub item_to_make_id: Option<String>,
        pub job_operation_id: String,
    }

    pub struct OperationDto {
        pub id: String,
        pub name: String,
        pub is_nestable: bool,
        pub work_centers: Vec<RefDto>,
        pub equipment: Vec<RefDto>,
    }

    /// One step of a job, of several jobs' steps.
    pub struct JobStepDto {
        pub job_id: String,
        pub item_to_make: Option<JobStepItemDto>,
        pub operation: JobStepOpDto,
    }

    pub struct JobStepItemDto {
        pub quantity_to_make: Option<f64>,
        pub item_reference: Option<JobStepItemRefDto>,
    }

    pub struct JobStepItemRefDto {
        pub number: Option<String>,
        pub name: Option<String>,
    }

    pub struct JobStepOpDto {
        pub status: String,
        pub system_operation_id: Option<String>,
        pub name: Option<String>,
        pub is_outside_processing: bool,
        pub routing_step_id: Option<String>,
    }

    pub struct JobMaterialDto {
        pub job_id: String,
        pub input_material: InputMaterialDto,
    }

    pub struct InputMaterialDto {
        pub material_name: Option<String>,
        pub routing_step_id: Option<String>,
    }

    pub struct SaveResultDto {
        pub validation_issues: Vec<IssueDto>,
    }

    pub struct IssueDto {
        #[serde(rename = "type")]
        pub kind: String,
        pub severity: String,
        pub index: i32,
        pub message: String,
    }

    pub struct ItemListDto {
        pub id: String,
        pub number: String,
        pub material_details: Option<StockDto>,
        pub revision: Option<RevisionDto>,
    }

    pub struct RevisionDto {
        pub is_latest_revision: bool,
    }

    /// The sheet a stock item is (F40).
    pub struct StockDto {
        pub material_width: Option<f64>,
        pub material_length: Option<f64>,
        pub unit: Option<String>,
        pub is_remnant: bool,
    }

    /// A file kept for an item or a job (F39).
    pub struct AttachmentDto {
        pub id: String,
        /// The stored file: an item's file listed again under its job has
        /// another id and this same one.
        pub file_id: Option<String>,
        pub name: Option<String>,
        pub description: Option<String>,
        pub size: Option<u64>,
    }

    /// One operation of an order line's routing, with its instructions (F38).
    pub struct LineOpDto {
        pub id: String,
        pub name: Option<String>,
        pub order: Option<f64>,
        pub instructions: Option<String>,
    }

    /// A job's own notes and its sales order (F38).
    pub struct JobDto {
        pub notes: Option<String>,
        pub sales_order_id: Option<String>,
        pub sales_order_line_item_id: Option<String>,
    }

    /// The sales order's line for a part (F38): its notes for the shop, the
    /// customer's own part number and the shop's own fields.
    pub struct PartLineDto {
        pub internal_notes: Option<String>,
        pub customer_part_number: Option<String>,
        pub custom_fields: Option<serde_json::Value>,
    }

    /// One item the job makes, with its routing notes (F38).
    pub struct ItemToMakeDto {
        pub id: String,
        pub routing_notes: Option<String>,
    }

    pub struct SalesOrderDto {
        pub number: Option<serde_json::Value>,
        pub customer_po_number: Option<String>,
    }
}

/// A reference Fulcrum may send as `null` (a job with no sales order, a step
/// with no scheduled equipment): read as an empty one instead of refusing the
/// whole answer (F34).
fn ref_or_null<'de, D: serde::Deserializer<'de>>(d: D) -> Result<RefDto, D::Error> {
    Ok(Option::<RefDto>::deserialize(d)?.unwrap_or_default())
}

impl ItemListDto {
    fn is_latest(&self) -> bool {
        self.revision.as_ref().is_some_and(|r| r.is_latest_revision)
    }
}

impl RefDto {
    fn to_ref(&self) -> Ref {
        Ref { id: self.id.clone().unwrap_or_default(), name: self.name.clone().unwrap_or_default() }
    }
}

/// A list answer, paged or a bare array.
#[derive(Deserialize, Debug)]
#[serde(untagged)]
pub enum PagedOrBare<T: Default> {
    Paged(Paged<T>),
    Bare(Vec<T>),
}

impl<T: Default> PagedOrBare<T> {
    fn rows(self) -> Vec<T> {
        match self {
            PagedOrBare::Paged(p) => p.data,
            PagedOrBare::Bare(v) => v,
        }
    }
}

pub fn step_from(o: WoOpDto) -> WorkOrderStep {
    WorkOrderStep {
        id: o.id,
        order: o.order,
        status: s(&o.status),
        operation: o.operation.to_ref(),
        equipment: o.scheduled_equipment.to_ref(),
        start: s(&o.scheduled_start_utc),
        nested: o.is_nested,
        job_ops: o
            .job_operations
            .into_iter()
            .map(|j| {
                let name = j.job_name.filter(|n| !n.trim().is_empty()).or(j.job_number.map(|n| n.to_string())).unwrap_or_default();
                (j.job_id, name, j.job_operation_id, j.item_to_make_id.unwrap_or_default())
            })
            .collect(),
    }
}

/// The shop's own fields that hold something, as text by name.
fn fields_from(v: Option<serde_json::Value>) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    if let Some(serde_json::Value::Object(m)) = v {
        for (k, x) in m {
            let t = match x {
                serde_json::Value::String(t) => t.trim().to_string(),
                serde_json::Value::Number(n) => n.to_string(),
                serde_json::Value::Bool(b) => b.to_string(),
                _ => String::new(),
            };
            if !t.is_empty() {
                out.insert(k, t);
            }
        }
    }
    out
}

/// Fulcrum's ids are 24 letters and digits; anything else never goes into a path.
fn is_id(id: &str) -> bool {
    id.len() == 24 && id.chars().all(|c| c.is_ascii_alphanumeric())
}

// ---- What is sent ----

dto! {
    #[derive(Serialize, Debug, PartialEq)]
    #[serde(rename_all = "camelCase")]

    pub struct NestingSetupSave {
        pub nesting_software: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub machine_name: Option<String>,
        pub parts: Vec<SavePart>,
        pub plates: Vec<SavePlate>,
        pub unplaced_parts: Vec<SaveUnplaced>,
    }

    pub struct SavePart {
        pub part_number: String,
        pub quantity: u32,
        pub surface_area: f64,
        pub contours_length: f64,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub item_id: Option<String>,
        pub job_operation_quantities: Vec<SaveOpQty>,
    }

    pub struct SaveOpQty {
        pub job_operation_id: String,
        pub quantity: u32,
    }

    pub struct SavePlate {
        pub dimension_x: f64,
        pub dimension_y: f64,
        pub runtime_seconds: f64,
        pub count: u32,
        pub page_number: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub item_id: Option<String>,
        pub sheet_name: String,
        pub parts: Vec<SavePlatePart>,
    }

    pub struct SavePlatePart {
        pub part_number: String,
        pub quantity: u32,
    }

    pub struct SaveUnplaced {
        #[serde(skip_serializing_if = "String::is_empty")]
        pub file_id: String,
        pub file_name: String,
        pub quantity: u32,
        pub reason: String,
    }
}

/// Round to 4 decimals (Fulcrum shows what it is sent).
fn r4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

/// The nest in Fulcrum's form, in `units`; `items` holds the id of the stock
/// item each sheet is cut from, when known.
pub fn setup_body(nest: &NestReport, units: Units, software: &str, items: &[Option<String>]) -> NestingSetupSave {
    let u = units.mm();
    NestingSetupSave {
        nesting_software: software.to_string(),
        machine_name: Some(nest.machine.clone()).filter(|m| !m.trim().is_empty()),
        parts: nest
            .parts
            .iter()
            .map(|p| SavePart {
                part_number: p.number.clone(),
                quantity: p.qty,
                surface_area: r4(p.area_mm2 / (u * u)),
                contours_length: r4(p.contour_mm / u),
                item_id: Some(p.item_id.clone()).filter(|s| !s.is_empty()),
                job_operation_quantities: p.per_op.iter().map(|(_, op, k)| SaveOpQty { job_operation_id: op.clone(), quantity: *k }).collect(),
            })
            .collect(),
        plates: nest
            .sheets
            .iter()
            .enumerate()
            .map(|(k, s)| SavePlate {
                dimension_x: r4(s.w_mm / u),
                dimension_y: r4(s.h_mm / u),
                runtime_seconds: s.runtime_s.round(),
                count: s.count.max(1),
                page_number: k as u32 + 1,
                item_id: items.get(k).cloned().flatten(),
                sheet_name: s.name.clone(),
                parts: s.parts.iter().map(|(n, q)| SavePlatePart { part_number: n.clone(), quantity: *q }).collect(),
            })
            .collect(),
        unplaced_parts: nest.unplaced.iter().map(|x| SaveUnplaced { file_id: x.file_id.clone(), file_name: x.file_name.clone(), quantity: x.qty, reason: x.reason.clone() }).collect(),
    }
}

fn s(o: &Option<String>) -> String {
    o.clone().unwrap_or_default()
}

pub fn group_from(g: GroupDto) -> Group {
    Group {
        material: g.material.to_ref(),
        operation: g.operation.to_ref(),
        earliest_start: s(&g.earliest_scheduled_start_utc),
        open: g
            .job_operations
            .into_iter()
            .map(|o| OpenOp {
                job: o.job.to_ref(),
                op_id: o.job_operation_id,
                item_to_make_id: s(&o.item_to_make_id),
                item: o.item.to_ref(),
                qty: o.quantity_to_make,
                customer: s(&o.customer_name),
                sales_order: s(&o.sales_order.name),
                due: s(&o.production_due_date_utc),
                start: s(&o.scheduled_start_utc),
                rework: o.is_rework,
                multi_material: o.has_multiple_materials,
            })
            .collect(),
        nests: g
            .work_order_operations
            .into_iter()
            .map(|w| NestRef { work_order: w.work_order.to_ref(), number: None, op_id: w.work_order_operation_id, status: s(&w.status), op_status: s(&w.operation_status), sheets: w.sheet_count, parts: w.part_count, machine_s: w.machine_time_seconds, nested: w.is_nested })
            .collect(),
    }
}

/// Thickness in mm from Fulcrum's value and unit name.
pub fn thickness_mm(t: Option<f64>, unit: Option<&str>) -> Option<f64> {
    let t = t.filter(|t| t.is_finite() && *t > 0.0)?;
    let f = match unit.unwrap_or("Inch").to_ascii_lowercase().as_str() {
        "millimeter" | "millimetre" | "mm" => 1.0,
        "centimeter" | "centimetre" | "cm" => 10.0,
        "meter" | "metre" | "m" => 1000.0,
        "foot" | "ft" => 304.8,
        "yard" | "yd" => 914.4,
        _ => 25.4,
    };
    Some(t * f)
}

pub fn package_from(m: ManifestDto) -> WorkPackage {
    let parts = m
        .parts
        .into_iter()
        .map(|p| {
            let job = p.job.to_ref();
            CutPart {
                demand: Demand {
                    provider: Provider::Fulcrum,
                    job_id: job.id.clone(),
                    job_name: job.name.clone(),
                    op_id: p.job_operation_id,
                    item_to_make_id: p.item_to_make_id,
                    item_id: s(&p.item.id),
                    qty: 0,
                    customer: s(&p.customer_name),
                    due: s(&p.production_due_date_utc),
                    drawing_id: String::new(),
                    drawing_name: String::new(),
                    order: Default::default(),
                },
                qty: p.quantity_to_make,
                item: p.item.to_ref(),
                item_number: s(&p.item_number),
                revision: s(&p.item_revision),
                material: p.material.map(|m| MaterialInfo {
                    shape_id: m.material_shape_id,
                    name: m.name,
                    material_name: s(&m.material_name),
                    grade: s(&m.grade),
                    thickness_mm: thickness_mm(m.thickness, m.dimension_units.as_deref()),
                    thickness_text: s(&m.thickness_description),
                    form: s(&m.form),
                }),
                drawings: p.drawings.into_iter().map(|d| DrawingRef { id: d.attachment_id, file_name: d.file_name, op_specific: d.is_operation_specific }).collect(),
                rework: p.is_rework,
                multi_material: p.has_multiple_materials,
                nested_on: p.work_order_operation_id.filter(|x| !x.is_empty()),
            }
        })
        .collect();
    let skipped = m
        .skipped
        .into_iter()
        .map(|k| {
            let why = match k.reason.as_str() {
                "notFound" => "not found",
                "ambiguousJobOperation" => "the job has this operation on more than one item",
                "noSystemOperation" => "the operation isn't linked to a shop operation",
                r => r,
            };
            format!("Job {} operation {}: {why}", k.job_id, k.job_operation_id)
        })
        .collect();
    WorkPackage { parts, skipped }
}

fn issue_text(i: &IssueDto) -> String {
    let what = if i.kind == "plate" { format!("Sheet {}", i.index + 1) } else { format!("Part {}", i.index + 1) };
    let sev = if is_fault(i) { "error" } else { "warning" };
    format!("{what} ({sev}): {}", i.message)
}

/// F41: an error means the stored nest can't be tracked or costed.
fn is_fault(i: &IssueDto) -> bool {
    i.severity.eq_ignore_ascii_case("error")
}

impl Connector for Fulcrum {
    fn check(&self) -> Result<String, String> {
        let v: ValidateDto = self.http.get_json("/api/auth/validate")?;
        let until = if v.expiration_utc.starts_with("9999") { "no expiry".to_string() } else { format!("valid until {}", day(&v.expiration_utc)) };
        Ok(format!("Signed in to {} with token \"{}\" ({until}).", v.domain, v.name))
    }

    fn find_jobs(&self, text: &str) -> Result<Vec<JobInfo>, String> {
        let text = text.trim();
        let explicit = explicit_job_number(text);
        if let Some(n) = explicit.or_else(|| text.parse().ok().filter(|n| *n >= 0)) {
            let mut jobs = self.jobs(&serde_json::json!({ "numbers": [n] }))?;
            jobs.retain(|j| j.number == Some(n));
            if explicit.is_some() || !jobs.is_empty() {
                return Ok(jobs);
            }
        }
        // A custom name can itself be numeric or have a suffix like "1001-2".
        let mut jobs = self.jobs(&serde_json::json!({ "jobNames": [text] }))?;
        jobs.retain(|j| j.name.trim().eq_ignore_ascii_case(text));
        Ok(jobs)
    }

    fn groups(&self, f: &GroupFilter) -> Result<Vec<Group>, String> {
        let mut body = serde_json::json!({});
        if f.need_nesting {
            body["needNesting"] = true.into();
        }
        if f.flat_only {
            body["materialForms"] = serde_json::json!(["sheet", "plate"]);
        }
        // F48: "WO-4312" is number 4312 to Fulcrum.
        let search = order_number(&f.search).map_or(f.search.trim().to_string(), |n| n.to_string());
        if !search.is_empty() {
            body["search"] = search.into();
        }
        let mut out: Vec<Group> = vec![];
        for page in 0..50 {
            let q = [("Skip", (page * PAGE).to_string()), ("Take", PAGE.to_string())];
            let p: Paged<GroupDto> = self.http.post_json("/api/nesting/nestable-jobs/list", &q, &body)?;
            let n = p.data.len();
            out.extend(p.data.into_iter().map(group_from));
            if !p.has_next_page || n == 0 {
                break;
            }
        }
        let mut ids: Vec<String> = out.iter().flat_map(|g| g.nests.iter().map(|n| n.work_order.id.clone())).filter(|i| is_id(i)).collect();
        ids.sort();
        ids.dedup();
        let numbers = self.order_numbers(&ids);
        for n in out.iter_mut().flat_map(|g| &mut g.nests) {
            n.number = numbers.get(&n.work_order.id).copied();
        }
        Ok(out)
    }

    fn work_package(&self, ops: &[(String, String, String)]) -> Result<WorkPackage, String> {
        let mut all = WorkPackage::default();
        for chunk in ops.chunks(MANIFEST_MAX) {
            let list: Vec<serde_json::Value> = chunk
                .iter()
                .map(|(job, op, itm)| {
                    let mut v = serde_json::json!({ "jobId": job, "jobOperationId": op });
                    if !itm.is_empty() {
                        v["itemToMakeId"] = itm.clone().into();
                    }
                    v
                })
                .collect();
            let m: ManifestDto = self.http.post_json("/api/nesting/work-package-manifest", &[], &serde_json::json!({ "jobOperations": list }))?;
            let wp = package_from(m);
            all.parts.extend(wp.parts);
            all.skipped.extend(wp.skipped);
        }
        Ok(all)
    }

    fn download(&self, d: &DrawingRef) -> Result<Vec<u8>, String> {
        if d.id.len() != 24 || !d.id.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(format!("{}: not a Fulcrum attachment id ({})", d.file_name, d.id));
        }
        self.http.get_bytes(&format!("/api/attachments/{}/download", d.id))
    }

    fn send_nest(&self, job_name: &str, link: &ErpJob, ops: &[(String, String)], nest: &NestReport) -> Result<SendResult, String> {
        if nest.parts.is_empty() {
            return Err("Nothing to send: no Fulcrum parts are placed on a sheet.".into());
        }
        let mut res = SendResult::default();
        let wo = match &link.work_order {
            Some(w) => w.clone(),
            None => {
                if ops.len() > WORK_ORDER_MAX {
                    return Err(format!("Fulcrum takes at most {WORK_ORDER_MAX} job operations per work order; this job has {}.", ops.len()));
                }
                let run: f64 = nest.sheets.iter().map(|s| s.runtime_s * s.count as f64).sum();
                let sheets: u32 = nest.sheets.iter().map(|s| s.count).sum();
                let body = serde_json::json!({
                    "name": job_name,
                    "status": if self.approve { "approved" } else { "needsReview" },
                    "operations": [{
                        "additionalInstructions": format!("Nested in Sheet Nesting: {sheets} sheet(s)."),
                        "estimatedRunTimeSeconds": run.round(),
                        "jobOperations": ops.iter().map(|(j, o)| serde_json::json!({ "jobId": j, "jobOperationId": o })).collect::<Vec<_>>(),
                    }],
                });
                let c: CreatedDto = self.http.post_json("/api/work-orders", &[], &body)?;
                res.created = true;
                let made = |op_id: String| WorkOrderRef { number: self.order_numbers(std::slice::from_ref(&c.id)).get(&c.id).copied(), id: c.id.clone(), op_id, name: job_name.into() };
                let list: Vec<WoOpDto> = match self.http.post_json(&format!("/api/work-orders/{}/operations/list", c.id), &[], &serde_json::json!({})) {
                    Ok(l) => l,
                    Err(e) => {
                        res.work_order = Some(made(String::new()));
                        res.error = Some(format!("Work order made, but its operation couldn't be read: {e}"));
                        return Ok(res);
                    }
                };
                let first = ops.first().cloned().unwrap_or_default();
                let op = list.iter().find(|o| o.job_operations.iter().any(|j| j.job_operation_id == first.1 && (j.job_id.is_empty() || j.job_id == first.0))).or_else(|| list.iter().min_by_key(|o| o.order));
                let Some(op) = op else {
                    res.work_order = Some(made(String::new()));
                    res.error = Some("Work order made, but it has no operation to store the nest on.".into());
                    return Ok(res);
                };
                made(op.id.clone())
            }
        };
        res.work_order = Some(wo.clone());
        if wo.op_id.is_empty() {
            res.error = Some("The work order's operation isn't known — forget the work order and send again.".into());
            return Ok(res);
        }
        let items = self.sheet_items(nest, &link.sheet_item, &mut res);
        let body = setup_body(nest, self.units, &self.software, &items);
        match self.http.put_json::<_, SaveResultDto>(&format!("/api/work-orders/{}/operations/{}/nesting-setup", wo.id, wo.op_id), &body) {
            Ok(r) => {
                for i in &r.validation_issues {
                    if is_fault(i) { res.faults.push(issue_text(i)) } else { res.issues.push(issue_text(i)) }
                }
            }
            Err(e) => {
                res.error = Some(format!("Couldn't store the nest: {e}"));
                res.issues.append(&mut res.faults);
            }
        }
        Ok(res)
    }

    fn attach_reports(&self, step: &WorkOrderRef, files: &[(String, Vec<u8>)]) -> Result<(), String> {
        let owner = serde_json::json!({ "owner": { "type": "workOrderOperation", "id": step.op_id } });
        let before: Vec<AttachmentDto> = self.http.post_json("/api/attachments/list", &[("Skip", "0".into()), ("Take", PAGE.to_string())], &owner)?;
        // The new ones first: a failed upload leaves the earlier ones there.
        for (name, pdf) in files {
            let form = [("Detail.Owner.Type", "workOrderOperation"), ("Detail.Owner.Id", step.op_id.as_str()), ("Detail.Description", REPORT_MARK), ("Detail.IsNoteAttachment", "false")];
            let _: CreatedDto = self.http.post_file("/api/attachments", &form, name, "application/pdf", pdf)?;
        }
        for old in before.iter().filter(|a| a.description.as_deref() == Some(REPORT_MARK) && is_id(&a.id)) {
            self.http.delete(&format!("/api/attachments/{}", old.id)).map_err(|e| format!("the new one is there, but the earlier one couldn't be removed: {e}"))?;
        }
        Ok(())
    }

    fn stations(&self) -> Result<Vec<StationInfo>, String> {
        let mut out = vec![];
        // A bare list: page until a page comes back short.
        for page in 0..20 {
            let q = [("Skip", (page * PAGE).to_string()), ("Take", PAGE.to_string())];
            let v: Vec<OperationDto> = self.http.post_json("/api/operations/list", &q, &serde_json::json!({}))?;
            let n = v.len();
            out.extend(v.into_iter().map(|o| StationInfo { op: Ref { id: o.id, name: o.name }, nestable: o.is_nestable, work_centers: o.work_centers.iter().map(RefDto::to_ref).collect(), equipment: o.equipment.iter().map(RefDto::to_ref).collect() }));
            if n < PAGE {
                break;
            }
        }
        out.sort_by(|a, b| b.nestable.cmp(&a.nestable).then(a.op.name.to_lowercase().cmp(&b.op.name.to_lowercase())));
        Ok(out)
    }

    /// F43: the steps of open jobs on nestable operations with no material
    /// tied to them, which `nestable-jobs/list` doesn't show.
    fn unlisted(&self) -> Result<Vec<Unlisted>, String> {
        let nestable: std::collections::HashSet<String> = self.stations()?.into_iter().filter(|s| s.nestable).map(|s| s.op.id).collect();
        if nestable.is_empty() {
            return Ok(vec![]);
        }
        let open = serde_json::json!({ "statuses": ["approved", "scheduled", "inProgress"], "hasIncompleteOperations": true });
        let jobs = self.jobs(&open)?;
        let mut out = vec![];
        for some in jobs.chunks(JOBS_MAX) {
            let ids: Vec<&str> = some.iter().map(|j| j.id.as_str()).collect();
            let materials: Vec<JobMaterialDto> = self.rows_of_jobs("/api/jobs/routing/input-materials/list", &ids)?;
            let steps: Vec<JobStepDto> = self.rows_of_jobs("/api/jobs/operations/list", &ids)?;
            for s in steps {
                let o = &s.operation;
                let op = o.system_operation_id.clone().unwrap_or_default();
                // A step added on the job alone has no routing step to tie a material to.
                let Some(step) = o.routing_step_id.as_deref().filter(|x| !x.is_empty()) else { continue };
                if !nestable.contains(&op) || o.is_outside_processing || matches!(o.status.as_str(), "complete" | "cancelled") {
                    continue;
                }
                let mine = || materials.iter().filter(|m| m.job_id == s.job_id).map(|m| &m.input_material);
                if mine().any(|m| m.routing_step_id.as_deref() == Some(step)) {
                    continue;
                }
                let mut loose: Vec<String> = mine().filter(|m| m.routing_step_id.as_deref().unwrap_or("").is_empty()).filter_map(|m| m.material_name.clone()).collect();
                loose.sort();
                loose.dedup();
                let item = s.item_to_make.as_ref();
                let name = item.and_then(|i| i.item_reference.as_ref()).and_then(|r| r.number.clone().filter(|n| !n.is_empty()).or_else(|| r.name.clone())).unwrap_or_default();
                let job = some.iter().find(|j| j.id == s.job_id).map_or(String::new(), |j| j.name.clone());
                out.push(Unlisted { job: Ref { id: s.job_id.clone(), name: job }, item: name, qty: item.and_then(|i| i.quantity_to_make).unwrap_or(0.0), operation: Ref { id: op, name: o.name.clone().unwrap_or_default() }, materials: loose });
            }
        }
        out.sort_by(|a, b| a.job.name.cmp(&b.job.name).then(a.item.cmp(&b.item)));
        Ok(out)
    }

    fn sheet_sizes(&self, material_id: &str) -> Result<Vec<(f64, f64)>, String> {
        if material_id.is_empty() {
            return Ok(vec![]);
        }
        Ok(full_sheet_sizes(&self.stock_of(material_id)?))
    }

    fn work_order_steps(&self, work_order_id: &str) -> Result<Vec<WorkOrderStep>, String> {
        if work_order_id.len() != 24 || !work_order_id.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(format!("not a Fulcrum work order id ({work_order_id})"));
        }
        let v: Vec<WoOpDto> = self.http.post_json(&format!("/api/work-orders/{work_order_id}/operations/list"), &[], &serde_json::json!({}))?;
        let mut steps: Vec<WorkOrderStep> = v.into_iter().map(step_from).collect();
        steps.sort_by_key(|s| s.order);
        Ok(steps)
    }

    fn attachments(&self, item_id: &str, job_id: &str) -> Result<Vec<Attachment>, String> {
        let mut out: Vec<Attachment> = vec![];
        let mut files: Vec<String> = vec![];
        // One owner per request: the list's filters are joined with "and".
        for (kind, id) in [("item", item_id), ("job", job_id)] {
            if !is_id(id) {
                continue;
            }
            let body = serde_json::json!({ "owner": { "type": kind, "id": id } });
            let v: Vec<AttachmentDto> = self.http.post_json("/api/attachments/list", &[("Skip", "0".into()), ("Take", PAGE.to_string())], &body)?;
            for a in v {
                // F39: the job lists the item's files again under new ids;
                // the stored file tells them apart.
                let file = a.file_id.clone().filter(|f| !f.is_empty()).unwrap_or_else(|| a.id.clone());
                if !files.contains(&file) && !out.iter().any(|o| o.id == a.id) {
                    files.push(file);
                    out.push(Attachment { id: a.id, name: s(&a.name), size: a.size.unwrap_or(0) });
                }
            }
        }
        Ok(out)
    }

    fn work_order_named(&self, name: &str) -> Result<Option<WorkOrderRef>, String> {
        // AG16: by number when the name is one ("WO-4312" or "4312"), else by name.
        let n = name.trim();
        let digits = n.trim_start_matches(|c: char| !c.is_ascii_digit());
        let body = match digits.parse::<i32>() {
            Ok(k) if !digits.is_empty() && n.len() - digits.len() <= 3 => serde_json::json!({ "numbers": [k] }),
            _ => serde_json::json!({ "names": [n] }),
        };
        let v: PagedOrBare<WorkOrderDto> = self.http.post_json("/api/work-orders/list", &[("Skip", "0".into()), ("Take", "50".into())], &body)?;
        Ok(v.rows().into_iter().next().map(|w| WorkOrderRef { id: w.id, op_id: String::new(), name: w.name.filter(|x| !x.trim().is_empty()).unwrap_or_else(|| w.number.map_or(String::new(), |k| k.to_string())), number: w.number }))
    }

    fn line_instructions(&self, job_id: &str, item_to_make_id: &str) -> Result<Vec<(String, String, String)>, String> {
        if !is_id(job_id) || !is_id(item_to_make_id) {
            return Ok(vec![]);
        }
        let mut ops: Vec<LineOpDto> = self.http.post_json(&format!("/api/jobs/{job_id}/items-to-make/{item_to_make_id}/operations/list"), &[], &serde_json::json!({}))?;
        ops.sort_by(|a, b| a.order.unwrap_or(0.0).total_cmp(&b.order.unwrap_or(0.0)));
        Ok(ops.into_iter().filter_map(|o| Some((o.id, s(&o.name), o.instructions?.trim().to_string()))).filter(|o| !o.2.is_empty()).collect())
    }

    fn job_papers(&self, job_id: &str) -> Result<JobPapers, String> {
        if !is_id(job_id) {
            return Err(format!("not a Fulcrum job id ({job_id})"));
        }
        let job: JobDto = self.http.get_json(&format!("/api/jobs/{job_id}"))?;
        let mut out = JobPapers { notes: s(&job.notes).trim().to_string(), ..Default::default() };
        let items: Vec<ItemToMakeDto> = self.http.post_json(&format!("/api/jobs/{job_id}/items-to-make/list"), &[], &serde_json::json!({}))?;
        out.routing = items.into_iter().filter_map(|i| Some((i.id, i.routing_notes?.trim().to_string()))).filter(|(_, n)| !n.is_empty()).collect();
        // F34: a job with no sales order has no purchase order to read.
        if let Some(so) = job.sales_order_id.filter(|i| is_id(i)) {
            let o: SalesOrderDto = self.http.get_json(&format!("/api/sales-orders/{so}"))?;
            out.po = s(&o.customer_po_number).trim().to_string();
            out.sales_order = match o.number {
                Some(serde_json::Value::String(n)) => n,
                Some(serde_json::Value::Number(n)) => n.to_string(),
                _ => String::new(),
            };
            // The order's own line for this part. One that can't be read
            // (a line that isn't a part's) leaves the rest standing, and its
            // notes say so: what it asks to mark is unknown, not empty.
            if let Some(li) = job.sales_order_line_item_id.filter(|i| is_id(i)) {
                match self.http.get_json::<PartLineDto>(&format!("/api/sales-orders/{so}/part-line-items/{li}")) {
                    Ok(l) => {
                        out.line_notes = s(&l.internal_notes).trim().to_string();
                        out.customer_part = s(&l.customer_part_number).trim().to_string();
                        out.line_fields = fields_from(l.custom_fields);
                    }
                    Err(e) => out.line_notes = format!("(Not read: the sales order's line for this part couldn't be read ({e}); its notes, customer part number and fields are unknown. Look at it in Fulcrum before marking.)"),
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::integrations::mock::mock;

    pub(crate) const GROUPS: &str = r#"{"data":[{"material":{"id":"SS-304-Sheet-0.25","name":"304 SS 1/4\""},"operation":{"id":"op-laser","name":"Laser"},
      "earliestScheduledStartUtc":"2026-11-05T00:00:00Z",
      "jobOperations":[{"jobOperationId":"jo1","job":{"id":"6650aaaaaaaaaaaaaaaaaaaa","name":"J-1001"},"item":{"id":"it1","name":"Bracket"},"itemToMakeId":"itm1","quantityToMake":12,"customerName":"Acme","salesOrder":{"id":"so","name":"SO-55"},"productionDueDateUtc":"2026-11-10T00:00:00Z","scheduledStartUtc":null,"isRework":false,"hasMultipleMaterials":false,"futureField":1}],
      "workOrderOperations":[{"workOrderOperationId":"woop1","workOrder":{"id":"wo1","name":"WO-7"},"status":"approved","operationStatus":"Pending","priority":"low","sheetCount":3,"partCount":40,"machineTimeSeconds":900.5,"isNested":true}]}],
      "page":1,"pageSize":500,"totalCount":1,"totalPages":1,"hasPreviousPage":false,"hasNextPage":false}"#;

    pub(crate) const MANIFEST: &str = r#"{"parts":[{"jobOperationId":"jo1","job":{"id":"6650aaaaaaaaaaaaaaaaaaaa","name":"J-1001"},"customerName":"Acme","productionDueDateUtc":"2026-11-10T00:00:00Z",
      "item":{"id":"it1","name":"Bracket"},"itemNumber":"BRK-1","itemRevision":"B","itemToMakeId":"itm1","quantityToMake":12,"operation":{"id":"op-laser","name":"Laser"},
      "workOrderOperationId":null,"isRework":false,"hasMultipleMaterials":false,
      "material":{"materialShapeId":"SS-304-Sheet-0.25","name":"304 SS 1/4\"","form":"sheet","materialName":"Stainless Steel 304 Sheet","grade":"304","thickness":0.25,"thicknessDescription":"1/4\"","dimensionUnits":"Inch"},
      "drawings":[{"attachmentId":"6650bbbbbbbbbbbbbbbbbbbb","fileName":"BRK-1.dxf","ownerType":"item","isOperationSpecific":false}]}],
      "skipped":[{"jobId":"j9","jobOperationId":"jo9","reason":"noSystemOperation"}]}"#;

    #[test]
    fn nestable_groups_and_the_cut_list_are_read() {
        let p: Paged<GroupDto> = serde_json::from_str(GROUPS).unwrap();
        let g = group_from(p.data.into_iter().next().unwrap());
        assert_eq!((g.material.id.as_str(), g.operation.name.as_str()), ("SS-304-Sheet-0.25", "Laser"));
        assert_eq!((g.open[0].job.name.as_str(), g.open[0].qty, g.open[0].customer.as_str(), g.open[0].sales_order.as_str()), ("J-1001", 12.0, "Acme", "SO-55"));
        assert_eq!((g.nests[0].work_order.name.as_str(), g.nests[0].sheets, g.nests[0].nested), ("WO-7", 3, true));

        let wp = package_from(serde_json::from_str(MANIFEST).unwrap());
        let c = &wp.parts[0];
        assert_eq!(c.part_name(), "BRK-1 rev B");
        assert_eq!((c.demand.job_id.as_str(), c.demand.op_id.as_str(), c.demand.item_id.as_str()), ("6650aaaaaaaaaaaaaaaaaaaa", "jo1", "it1"));
        let m = c.material.as_ref().unwrap();
        assert!((m.thickness_mm.unwrap() - 6.35).abs() < 1e-9, "1/4 inch");
        assert_eq!(c.dxf().unwrap().id, "6650bbbbbbbbbbbbbbbbbbbb");
        assert!(wp.skipped[0].contains("isn't linked to a shop operation"));
        assert_eq!(thickness_mm(Some(3.0), Some("Millimeter")), Some(3.0));
        assert_eq!(thickness_mm(Some(0.0), Some("Inch")), None);
    }

    pub(crate) fn report() -> NestReport {
        NestReport {
            machine: "Laser 1".into(),
            parts: vec![NestPart { number: "BRK-1".into(), qty: 10, area_mm2: 645.16, contour_mm: 254.0, item_id: "it1".into(), per_op: vec![("j".into(), "jo1".into(), 10)] }],
            sheets: vec![NestSheet { w_mm: 3048.0, h_mm: 1524.0, count: 2, runtime_s: 300.4, name: "J-1".into(), parts: vec![("BRK-1".into(), 5)], ..Default::default() }],
            unplaced: vec![Unplaced { file_id: "a".into(), file_name: "BRK-1.dxf".into(), qty: 2, reason: "10 of 12 placed".into() }],
            notes: vec![],
        }
    }

    #[test]
    fn the_nest_is_sent_in_inches_or_mm() {
        let b = setup_body(&report(), Units::Inch, "unknown", &[Some("sheetitem".into())]);
        assert_eq!((b.parts[0].surface_area, b.parts[0].contours_length), (1.0, 10.0));
        assert_eq!((b.plates[0].dimension_x, b.plates[0].dimension_y, b.plates[0].count, b.plates[0].runtime_seconds, b.plates[0].page_number), (120.0, 60.0, 2, 300.0, 1));
        assert_eq!(b.plates[0].item_id.as_deref(), Some("sheetitem"));
        let v = serde_json::to_value(&b).unwrap();
        assert_eq!(v["parts"][0]["jobOperationQuantities"][0]["jobOperationId"], "jo1");
        assert_eq!(v["unplacedParts"][0]["quantity"], 2);
        assert_eq!(v["nestingSoftware"], "unknown");
        let mm = setup_body(&report(), Units::Millimeter, "lantek", &[]);
        assert_eq!((mm.plates[0].dimension_x, mm.parts[0].surface_area), (3048.0, 645.16));
        assert!(serde_json::to_value(&mm).unwrap()["plates"][0].get("itemId").is_none());
    }

    #[test]
    fn a_past_work_order_is_found_by_its_number_or_name() {
        // AG16: whatever its status, by number when the name is one.
        let (url, seen) = mock(vec![("/api/work-orders/list", 200, r#"{"data":[{"id":"6650a1a1a1a1a1a1a1a1a1a1","number":4312,"name":"4312 - 2.5MM 304L","status":"complete"}],"hasNextPage":false,"totalCount":1}"#.into())]);
        let f = Fulcrum::new(&url, "tok123".into(), Units::Inch, false, "lantek");
        let w = f.work_order_named("WO-4312").unwrap().unwrap();
        assert_eq!((w.id.as_str(), w.name.as_str()), ("6650a1a1a1a1a1a1a1a1a1a1", "4312 - 2.5MM 304L"));
        assert_eq!((w.label().as_str(), w.about()), ("WO-4312", "2.5MM 304L"));
        assert!(seen.lock().unwrap()[0].2.contains(r#""numbers":[4312]"#));
        let (url, seen) = mock(vec![("/api/work-orders/list", 200, r#"[]"#.into())]);
        let f = Fulcrum::new(&url, "tok123".into(), Units::Inch, false, "lantek");
        assert_eq!(f.work_order_named("Rush job").unwrap(), None);
        assert!(seen.lock().unwrap()[0].2.contains(r#""names":["Rush job"]"#));
    }

    #[test]
    fn a_jobs_notes_purchase_order_and_files_are_read() {
        // F38, F39: the calls as the system's public API describes them.
        let (job, item, so) = ("6650aaaaaaaaaaaaaaaaaaaa", "6650abababababababababab", "6650cdcdcdcdcdcdcdcdcdcd");
        let (url, seen) = mock(vec![
            ("/api/jobs/6650aaaaaaaaaaaaaaaaaaaa", 200, format!(r#"{{"notes":" ETCH PART NUMBER AND PO ","salesOrderId":"{so}","salesOrderLineItemId":"6650ababababababababab12"}}"#)),
            ("/part-line-items/6650ababababababababab12", 200, r#"{"internalNotes":" Etch PO and line on each part ","customerPartNumber":"CUST-77","customFields":{"OrderLine":3,"Certified":true,"Empty":"","Skipped":null,"List":[1]}}"#.into()),
            ("/items-to-make/list", 200, r#"[{"id":"itm1","routingNotes":"Etch clear of the bend"},{"id":"itm2","routingNotes":"  "},{"id":"itm3"}]"#.into()),
            ("/api/sales-orders/6650cdcdcdcdcdcdcdcdcdcd", 200, r#"{"number":55,"customerPoNumber":"PO-4471"}"#.into()),
            ("/api/attachments/list", 200, r#"[{"id":"6650f1f1f1f1f1f1f1f1f1f1","fileId":"f-1","name":"BRK-1.pdf","size":9},{"id":"6650f2f2f2f2f2f2f2f2f2f2","name":null},{"id":"6650f3f3f3f3f3f3f3f3f3f3","fileId":"f-1","name":"BRK-1.pdf","size":9}]"#.into()),
            ("/items-to-make/6650eeeeeeeeeeeeeeeeeeee/operations/list", 200, r#"[{"id":"op2","name":"Brake","order":2,"instructions":"Bend up"},{"id":"op1","name":"Laser","order":1,"instructions":" Etch part number "},{"id":"op3","name":"Ship","order":3,"instructions":""},{"id":"op4","name":"Pack","order":4}]"#.into()),
        ]);
        let f = Fulcrum::new(&url, "tok123".into(), Units::Inch, false, "lantek");
        let p = f.job_papers(job).unwrap();
        assert_eq!((p.notes.as_str(), p.po.as_str(), p.sales_order.as_str()), ("ETCH PART NUMBER AND PO", "PO-4471", "55"));
        assert_eq!(p.routing, vec![("itm1".to_string(), "Etch clear of the bend".to_string())], "a line with no notes has none");
        // The sales order's line for the part: its notes, the customer's number, the shop's own fields that hold something.
        assert_eq!((p.line_notes.as_str(), p.customer_part.as_str()), ("Etch PO and line on each part", "CUST-77"));
        assert_eq!(p.line_fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>(), [("Certified", "true"), ("OrderLine", "3")]);
        let line = p.for_line("itm1");
        assert_eq!(line.line_fields.get("OrderLine").map(String::as_str), Some("3"));
        assert_eq!((line.po.as_str(), line.job_notes.as_str(), line.routing_notes.as_str()), ("PO-4471", "ETCH PART NUMBER AND PO", "Etch clear of the bend"));
        assert!(p.for_line("itm3").routing_notes.is_empty() && p.for_line("itm3").po == "PO-4471");
        // An id that isn't the system's never goes into an address.
        assert!(f.job_papers("../x").is_err());

        // The item's files and the job's, each asked for by its owner, a file listed twice kept once.
        let a = f.attachments(item, job).unwrap();
        assert_eq!(a.iter().map(|x| (x.name.as_str(), x.size)).collect::<Vec<_>>(), [("BRK-1.pdf", 9), ("", 0)], "the same stored file under another id is the same file");
        let seen = seen.lock().unwrap();
        let lists: Vec<&(String, String, String)> = seen.iter().filter(|c| c.0.contains("/api/attachments/list")).collect();
        assert_eq!(lists.len(), 2);
        assert!(lists[0].2.contains(r#""type":"item""#) && lists[0].2.contains(item) && lists[1].2.contains(r#""type":"job""#) && lists[1].2.contains(job), "{lists:?}");
        assert!(seen.iter().all(|c| c.0.starts_with("GET") || c.0.starts_with("POST")) && seen.iter().all(|c| c.1.contains("tok123")));
        // An item that isn't a stock item's id asks for the job's files alone.
        drop(seen);
        assert_eq!(f.attachments("it1", job).unwrap().len(), 2);
        // F38: what each operation of the line is told, in run order; none said, none listed.
        assert_eq!(f.line_instructions(job, "6650eeeeeeeeeeeeeeeeeeee").unwrap(), vec![("op1".to_string(), "Laser".to_string(), "Etch part number".to_string()), ("op2".to_string(), "Brake".to_string(), "Bend up".to_string())]);
        assert!(f.line_instructions(job, "itm1").unwrap().is_empty(), "an id that isn't the system's asks nothing");
    }

    #[test]
    fn a_round_trip_against_a_stand_in_server() {
        let (url, seen_all) = mock(vec![
            ("/api/auth/validate", 200, r#"{"revocationId":"r","name":"Nesting PC","domain":"example","expirationUtc":"9999-12-31T23:59:59Z"}"#.into()),
            ("/api/nesting/nestable-jobs/list", 200, GROUPS.into()),
            ("/api/nesting/work-package-manifest", 200, MANIFEST.into()),
            ("/api/attachments/6650bbbbbbbbbbbbbbbbbbbb/download", 200, "0\nEOF\n".into()),
            ("/api/work-orders", 200, r#"{"id":"6650cccccccccccccccccccc"}"#.into()),
            ("/operations/list", 200, r#"[{"id":"woop9","order":1,"status":"pending","isNested":false,"jobOperations":[{"jobId":"6650aaaaaaaaaaaaaaaaaaaa","jobNumber":1001,"jobOperationId":"jo1"}]}]"#.into()),
            ("/api/items/list/v2", 200, r#"[{"id":"sheet-item-id","number":"SHT-304-14"}]"#.into()),
            ("/nesting-setup", 200, r#"{"nestingSetup":{"workOrderId":"x","workOrderOperationId":"woop9","isNested":true,"machineTimeSeconds":1,"parts":[],"plates":[],"unplacedParts":[]},"validationIssues":[{"type":"plate","severity":"warning","index":0,"message":"Runtime looks short"}]}"#.into()),
        ]);
        let f = Fulcrum::new(&url, "tok123".into(), Units::Inch, false, "lantek");
        assert_eq!(f.check().unwrap(), "Signed in to example with token \"Nesting PC\" (no expiry).");
        let g = f.groups(&GroupFilter { need_nesting: true, flat_only: true, search: "J-1001".into() }).unwrap();
        assert_eq!(g.len(), 1);
        let wp = f.work_package(&[("6650aaaaaaaaaaaaaaaaaaaa".into(), "jo1".into(), "itm1".into())]).unwrap();
        assert_eq!(wp.parts.len(), 1);
        assert_eq!(f.download(wp.parts[0].dxf().unwrap()).unwrap(), b"0\nEOF\n");
        let link = ErpJob { provider: Provider::Fulcrum, material_id: String::new(), material_name: String::new(), operation_id: String::new(), operation_name: String::new(), work_order: None, sent: None, sent_nest: String::new(), sheet_sizes: vec![], sheet_item: "SHT-304-14".into(), step_materials: vec![], papers: vec![], papers_dir: String::new(), past: false };
        let r = f.send_nest("W45 304 1/4", &link, &[("6650aaaaaaaaaaaaaaaaaaaa".into(), "jo1".into())], &report()).unwrap();
        assert!(r.created && r.error.is_none(), "{:?}", r.error);
        assert_eq!(r.work_order.as_ref().unwrap().op_id, "woop9");
        assert_eq!(r.issues, vec!["Sheet 1 (warning): Runtime looks short".to_string()]);

        let seen = seen_all.lock().unwrap();
        assert!(seen.iter().all(|s| s.1 == "authorization: Bearer tok123" || s.1 == "Authorization: Bearer tok123"), "{:?}", seen.iter().map(|s| &s.1).collect::<Vec<_>>());
        let list = seen.iter().find(|s| s.0.contains("nestable-jobs")).unwrap();
        assert!(list.0.starts_with("POST ") && list.0.contains("Take=500"));
        let lb: serde_json::Value = serde_json::from_str(&list.2).unwrap();
        assert_eq!((lb["needNesting"].as_bool(), lb["materialForms"][0].as_str(), lb["search"].as_str()), (Some(true), Some("sheet"), Some("J-1001")));
        let wo = seen.iter().find(|s| s.0 == "POST /api/work-orders").unwrap();
        let wb: serde_json::Value = serde_json::from_str(&wo.2).unwrap();
        assert_eq!((wb["status"].as_str(), wb["operations"][0]["jobOperations"][0]["jobOperationId"].as_str()), (Some("needsReview"), Some("jo1")));
        let put = seen.iter().find(|s| s.0.starts_with("PUT ")).unwrap();
        assert_eq!(put.0, "PUT /api/work-orders/6650cccccccccccccccccccc/operations/woop9/nesting-setup");
        let pb: serde_json::Value = serde_json::from_str(&put.2).unwrap();
        assert_eq!((pb["nestingSoftware"].as_str(), pb["plates"][0]["itemId"].as_str(), pb["plates"][0]["dimensionX"].as_f64()), (Some("lantek"), Some("sheet-item-id"), Some(120.0)));

        // Sending again reuses the work order: only the nest is replaced.
        let n = seen.len();
        drop(seen);
        let mut link2 = link.clone();
        link2.work_order = r.work_order.clone();
        link2.sheet_item.clear();
        let r2 = f.send_nest("W45", &link2, &[], &report()).unwrap();
        assert!(!r2.created && r2.error.is_none());
        let seen = seen_all.lock().unwrap();
        let again: Vec<&str> = seen[n..].iter().map(|s| s.0.as_str()).collect();
        assert_eq!(again, vec!["PUT /api/work-orders/6650cccccccccccccccccccc/operations/woop9/nesting-setup"]);
    }

    const STEP: &str = "6650eeeeeeeeeeeeeeeeeeee";
    /// Two jobs on the laser: J-1001's material is tied to its cutting step,
    /// J-1002's to none; J-1003 has no material; the brake, a step already
    /// cut and a step sent out are never listed (F43).
    pub(crate) fn unlisted_answers() -> Vec<(&'static str, u16, String)> {
        let op = |job: &str, item: &str, qty: u32, op: &str, name: &str, step: &str, status: &str, out: bool| {
            format!(r#"{{"jobId":"{job}","itemToMake":{{"quantityToMake":{qty},"itemReference":{{"number":"{item}","name":"{item}","revision":null}},"costBreakdown":null}},"operation":{{"id":"x","status":"{status}","systemOperationId":"{op}","name":"{name}","routingStepId":{step},"isOutsideProcessing":{out},"workOrderId":null}}}}"#)
        };
        let rows = [
            op("j1", "PLT-1", 4, "op-laser", "Laser Cut", "\"s1\"", "ready", false),
            op("j2", "PLT-2", 25, "op-laser", "Laser Cut", "\"s2\"", "pending", false),
            op("j2", "PLT-2", 25, "op-brake", "Brake", "\"s2b\"", "pending", false),
            op("j3", "PLT-3", 1, "op-laser", "Laser Cut", "\"s3\"", "pending", false),
            op("j3", "PLT-4", 1, "op-laser", "Laser Cut", "\"s4\"", "complete", false),
            op("j3", "PLT-5", 1, "op-laser", "Laser Cut", "\"s5\"", "pending", true),
            op("j3", "PLT-6", 1, "op-laser", "Laser Cut", "null", "pending", false),
        ];
        let mat = |job: &str, name: &str, step: &str| format!(r#"{{"jobId":"{job}","routingId":"r","inputMaterial":{{"materialName":"{name}","routingStepId":{step}}}}}"#);
        let page = |rows: &[String]| format!(r#"{{"data":[{}],"hasNextPage":false,"totalCount":{}}}"#, rows.join(","), rows.len());
        vec![
            ("/api/jobs/operations/list", 200, page(&rows)),
            ("/api/jobs/routing/input-materials/list", 200, page(&[mat("j1", "304 SS 1/4", "\"s1\""), mat("j2", "A36 Plate 1/4", "null"), mat("j2", "A36 Plate 1/4", "null")])),
            ("/api/jobs/list", 200, r#"[{"id":"j1","name":"J-1001"},{"id":"j2","name":"J-1002"},{"id":"j3","name":"J-1003"}]"#.into()),
            ("/api/operations/list", 200, r#"[{"id":"op-laser","name":"Laser Cut","isNestable":true},{"id":"op-brake","name":"Brake","isNestable":false}]"#.into()),
        ]
    }

    /// F43: work whose material is tied to no cutting step is found and says why.
    #[test]
    fn work_without_a_material_on_its_cutting_step_is_found() {
        let (url, seen) = mock(unlisted_answers());
        let f = Fulcrum::new(&url, "tok".into(), Units::Inch, false, "unknown");
        let v = f.unlisted().unwrap();
        let got: Vec<_> = v.iter().map(|u| (u.job.name.as_str(), u.item.as_str(), u.qty, u.why())).collect();
        assert_eq!(got, [("J-1002", "PLT-2", 25.0, "A36 Plate 1/4 isn't tied to Laser Cut".into()), ("J-1003", "PLT-3", 1.0, "no material on Laser Cut".into())]);
        assert!(v[0].matches("a36") && v[0].matches(" j-1002 ") && v[0].matches("") && !v[0].matches("304"));
        // Reading only: the open jobs, then their steps and materials.
        let seen = seen.lock().unwrap();
        assert!(seen.iter().all(|s| s.0.contains("/list")), "{seen:?}");
        assert!(seen.iter().any(|s| s.0.contains("/api/jobs/list") && s.2.contains("hasIncompleteOperations")), "{seen:?}");
    }

    fn planned() -> ErpJob {
        serde_json::from_value(serde_json::json!({ "provider": "fulcrum", "work_order": { "id": "6650dddddddddddddddddddd", "op_id": STEP, "name": "WO-7" } })).unwrap()
    }

    /// F47: which sheet size a job starts with, of those the system has.
    #[test]
    fn a_job_starts_on_a_sheet_size_the_system_has() {
        use crate::engine::workorder::starting_size;
        let item = |w: f64, l: f64, rem: bool| ItemListDto { material_details: Some(StockDto { material_width: Some(w), material_length: Some(l), unit: Some("inch".into()), is_remnant: rem }), ..Default::default() };
        let sizes = full_sheet_sizes(&[item(48.0, 96.0, false), item(60.0, 120.0, false), item(120.0, 60.0, false), item(96.0, 240.0, false), item(30.0, 30.0, true), ItemListDto::default()]);
        let (big, table, small) = ((6096.0, 2438.4), (3048.0, 1524.0), (2438.4, 1219.2));
        assert_eq!(sizes, [big, table, small], "each size once, no remnant");
        let part = |w: f64, h: f64| vec![crate::nest::Part { w, h, ..crate::nest::Part::from_geo("P".into(), Default::default(), 1, 0) }];
        let used = |m: &str, s: (f64, f64)| (m.to_string(), s.0, s.1);
        let small_part = part(100.0, 50.0);
        assert_eq!(starting_size(&sizes, &[], "A36", &small_part, 5.0), Some(table), "nothing used yet: up to 10 × 5 ft");
        assert_eq!(starting_size(&sizes, &[used("304", small)], "A36", &small_part, 5.0), Some(small), "last used for any material");
        assert_eq!(starting_size(&sizes, &[used("304", small), used("A36", big)], "A36", &small_part, 5.0), Some(big), "last used for this one first");
        assert_eq!(starting_size(&sizes, &[used("A36", (2000.0, 1000.0))], "A36", &small_part, 5.0), Some(table), "a size it no longer has isn't used");
        assert_eq!(starting_size(&sizes, &[used("A36", small)], "A36", &part(1300.0, 2500.0), 5.0), Some(table), "a part too long for the last one");
        assert_eq!(starting_size(&sizes, &[], "A36", &part(3200.0, 100.0), 5.0), Some(big));
        assert_eq!(starting_size(&sizes, &[], "A36", &part(7000.0, 100.0), 5.0), None);
        assert_eq!(starting_size(&[], &[], "A36", &small_part, 5.0), None);
    }

    #[test]
    fn a_sheets_stock_item_is_found_by_its_material_and_size() {
        // F40: 120 × 60 in, stored the other way round; the remnant of that size isn't taken for a full sheet.
        let item = |id: &str, w: f64, l: f64, unit: &str, rem: bool| ItemListDto { id: id.into(), number: format!("N-{id}"), material_details: Some(StockDto { material_width: Some(w), material_length: Some(l), unit: Some(unit.into()), is_remnant: rem }), revision: None };
        let items = [item("rem", 60.0, 120.0, "inch", true), item("full", 60.0, 120.0, "inch", false), item("mm", 1000.0, 2000.0, "millimeter", false), item("bit", 60.0, 30.0, "inch", true), ItemListDto { id: "part".into(), ..Default::default() }];
        let sheet = |w: f64, h: f64, remnant: bool| NestSheet { w_mm: w, h_mm: h, remnant, ..Default::default() };
        assert_eq!(stock_item(&items, &sheet(3048.0, 1524.0, false)).as_deref(), Ok("full"));
        assert_eq!(stock_item(&items, &sheet(3048.0, 1524.0, true)).as_deref(), Ok("rem"));
        assert_eq!(stock_item(&items, &sheet(2000.0, 1000.0, false)).as_deref(), Ok("mm"));
        assert_eq!(stock_item(&items, &sheet(762.0, 1524.0, false)).as_deref(), Ok("bit"), "the only one of the size");
        assert!(stock_item(&items, &sheet(3048.0, 1500.0, false)).unwrap_err().contains("none of this material and size"));
        let two = [item("a", 60.0, 120.0, "inch", false), item("b", 120.0, 60.0, "inch", false)];
        assert!(stock_item(&two, &sheet(3048.0, 1524.0, false)).unwrap_err().contains("N-a, N-b"), "never guessed between two");
        let mut revs = two;
        revs.iter_mut().for_each(|i| i.number = "SHT".into());
        revs[1].revision = Some(RevisionDto { is_latest_revision: true });
        assert_eq!(stock_item(&revs, &sheet(3048.0, 1524.0, false)).as_deref(), Ok("b"), "one item in two revisions: its latest");
    }

    #[test]
    fn a_nest_the_system_cant_track_is_a_fault_and_not_a_remark() {
        // F40, F41: found by material and size, sent with the sheet.
        let stock = r#"[{"id":"stock-60x120","number":"A36 60x120","materialDetails":{"materialWidth":60,"materialLength":120,"unit":"inch","isRemnant":false}}]"#;
        let (url, seen) = mock(vec![("/api/items/list/v2", 200, stock.into()), ("/nesting-setup", 200, r#"{"validationIssues":[]}"#.into())]);
        let f = Fulcrum::new(&url, "t".into(), Units::Inch, false, "unknown");
        let mut nest = report();
        nest.sheets[0].material_id = "ST-A36-Sheet-0.1196".into();
        let r = f.send_nest("J", &planned(), &[], &nest).unwrap();
        assert!(r.error.is_none() && r.faults.is_empty() && r.issues.is_empty(), "{r:?}");
        {
            let seen = seen.lock().unwrap();
            assert!(seen[0].2.contains(r#""materialIds":["ST-A36-Sheet-0.1196"]"#), "{}", seen[0].2);
            assert!(!seen[0].2.contains("latestRevision"), "a live system leaves stock sheets out of its latest revisions");
            let b: serde_json::Value = serde_json::from_str(&seen[1].2).unwrap();
            assert_eq!(b["plates"][0]["itemId"], "stock-60x120");
        }
        // A number that is no item's falls back to the material and size.
        let mut typo = planned();
        typo.sheet_item = "A36 60x12O".into();
        let r = f.send_nest("J", &typo, &[], &nest).unwrap();
        assert!(r.faults.is_empty() && r.issues[0].contains("A36 60x12O"), "{r:?}");
        // A size it doesn't stock: stored, with what is wrong and Fulcrum's own error.
        let (url, _) = mock(vec![("/api/items/list/v2", 200, stock.into()), ("/nesting-setup", 200, r#"{"validationIssues":[{"type":"plate","severity":"error","index":0,"message":"No material item"},{"type":"part","severity":"warning","index":0,"message":"No time"}]}"#.into())]);
        let f = Fulcrum::new(&url, "t".into(), Units::Inch, false, "unknown");
        nest.sheets[0].w_mm = 2540.0;
        let r = f.send_nest("J", &planned(), &[], &nest).unwrap();
        assert!(r.error.is_none());
        assert_eq!(r.faults, vec!["Sheet 1 (100 × 60 in) has no stock item: Fulcrum has none of this material and size. Type the item number under Sheet stock item and send again.".to_string(), "Sheet 1 (error): No material item".to_string()]);
        assert_eq!(r.issues, vec!["Part 1 (warning): No time".to_string()]);
    }

    #[test]
    fn the_nest_report_takes_the_place_of_the_one_sent_before() {
        // F42: only the files this app put there are replaced, after the new one is up.
        let list = format!(r#"[{{"id":"6650f1f1f1f1f1f1f1f1f1f1","name":"old.pdf","description":"{REPORT_MARK}"}},{{"id":"6650f2f2f2f2f2f2f2f2f2f2","name":"theirs.pdf","description":"Set-up sheet"}},{{"id":"6650f3f3f3f3f3f3f3f3f3f3","name":"photo.jpg"}}]"#);
        let step = planned().work_order.unwrap();
        let files = [("WO-7 A36.pdf".to_string(), b"%PDF-one".to_vec()), ("WO-7 5052.pdf".to_string(), b"%PDF-two".to_vec())];
        let (url, seen) = mock(vec![("/api/attachments/list", 200, list.clone()), ("/api/attachments", 200, r#"{"id":"6650f4f4f4f4f4f4f4f4f4f4"}"#.into()), ("/api/attachments/6650f1f1f1f1f1f1f1f1f1f1", 200, String::new())]);
        Fulcrum::new(&url, "t".into(), Units::Inch, false, "unknown").attach_reports(&step, &files).unwrap();
        let seen = seen.lock().unwrap();
        assert_eq!(seen.iter().map(|s| s.0.split('?').next().unwrap()).collect::<Vec<_>>(), ["POST /api/attachments/list", "POST /api/attachments", "POST /api/attachments", "DELETE /api/attachments/6650f1f1f1f1f1f1f1f1f1f1"]);
        assert!(seen[0].2.contains(r#""type":"workOrderOperation""#) && seen[0].2.contains(STEP));
        assert!(seen[1].2.contains("filename=\"WO-7 A36.pdf\"") && seen[1].2.contains("%PDF-one") && seen[1].2.contains(STEP) && seen[1].2.contains(REPORT_MARK), "{}", seen[1].2);
        // Refused: the earlier one stays.
        let (url, seen) = mock(vec![("/api/attachments/list", 200, list), ("/api/attachments", 403, String::new())]);
        let e = Fulcrum::new(&url, "t".into(), Units::Inch, false, "unknown").attach_reports(&step, &files).unwrap_err();
        assert!(e.contains("isn't allowed"), "{e}");
        assert!(!seen.lock().unwrap().iter().any(|s| s.0.starts_with("DELETE")));
    }

    #[test]
    fn operations_and_work_order_steps_are_read() {
        let (url, seen) = mock(vec![
            ("/api/operations/list", 200, r#"[{"id":"op2","name":"Saw","isNestable":false,"workCenters":[],"equipment":[]},
              {"id":"op1","name":"Laser Cut","isNestable":true,"workCenters":[{"id":"wc","name":"Laser cell"}],"equipment":[{"id":"eq1","name":"Fiber 6 kW"}],"modifiedUtc":"2026-01-01T00:00:00Z"}]"#.into()),
            ("/operations/list", 200, r#"[{"id":"s2","order":2,"status":"pending","operation":{"id":"op9","name":"Brake"},"isNested":false,"jobOperations":[]},
              {"id":"s1","order":1,"status":"ready","operation":{"id":"op1","name":"Laser Cut"},"scheduledEquipment":{"id":"eq1","name":"Fiber 6 kW"},"scheduledStartUtc":"2026-11-05T07:00:00Z","isNested":true,
               "jobOperations":[{"jobId":"j","jobNumber":1001,"jobName":null,"itemToMakeId":"itm","jobOperationId":"jo1"}]}]"#.into()),
        ]);
        let f = Fulcrum::new(&url, "t".into(), Units::Inch, false, "unknown");
        let st = f.stations().unwrap();
        assert_eq!(st.iter().map(|s| (s.op.name.as_str(), s.nestable)).collect::<Vec<_>>(), vec![("Laser Cut", true), ("Saw", false)], "nestable first");
        assert_eq!((st[0].equipment[0].name.as_str(), st[0].work_centers[0].name.as_str()), ("Fiber 6 kW", "Laser cell"));
        let steps = f.work_order_steps("6650dddddddddddddddddddd").unwrap();
        assert_eq!(steps.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["s1", "s2"], "run order");
        assert_eq!((steps[0].equipment.id.as_str(), steps[0].nested), ("eq1", true));
        assert_eq!(steps[0].job_ops, vec![("j".into(), "1001".into(), "jo1".into(), "itm".into())], "the job number when it has no name");
        assert!(f.work_order_steps("../x").is_err(), "only Fulcrum ids go into the address");
        let seen = seen.lock().unwrap();
        assert!(seen[0].0.starts_with("POST /api/operations/list?") && seen[0].0.contains("Take=500"));
    }

    #[test]
    fn a_refused_token_says_so() {
        let (url, _) = mock(vec![("/api/auth/validate", 401, String::new())]);
        let f = Fulcrum::new(&url, "bad".into(), Units::Inch, false, "unknown");
        let e = f.check().unwrap_err();
        assert!(e.contains("refused the API token"), "{e}");
    }

    #[test]
    fn a_null_reference_reads_as_empty() {
        // Live answers carry `"salesOrder": null` on jobs without a sales order.
        let g: GroupJobOpDto = serde_json::from_str(r#"{"job":{"id":"j","name":"J-1"},"item":null,"salesOrder":null,"customerName":null}"#).unwrap();
        assert_eq!((g.job.to_ref().name.as_str(), g.sales_order.to_ref().name.as_str(), g.item.to_ref().id.as_str()), ("J-1", "", ""));
    }

    /// JOB-12: the connector against a live Fulcrum, reading only (sign-in,
    /// operations, waiting work, one work package and one drawing; never a
    /// nest or a work order). Skipped unless run by hand with a token:
    /// `FULCRUM_API_TOKEN=… cargo test live_read_only -- --ignored --nocapture`.
    /// Prints counts and shapes only, so its output holds no shop data.
    #[test]
    #[ignore]
    fn live_read_only() {
        let Ok(token) = std::env::var("FULCRUM_API_TOKEN") else { return };
        let base = std::env::var("FULCRUM_API_URL").unwrap_or_else(|_| DEFAULT_URL.into());
        let f = Fulcrum::new(&base, token.trim().into(), Units::Inch, false, "unknown");
        let who = f.check().expect("sign-in");
        println!("check: ok ({} chars of message)", who.len());

        let st = f.stations().expect("operations");
        println!("operations: {} ({} nestable)", st.len(), st.iter().filter(|s| s.nestable).count());

        let groups = f.groups(&GroupFilter { need_nesting: false, flat_only: true, search: String::new() }).expect("waiting work");
        let open: usize = groups.iter().map(|g| g.open.len()).sum();
        let nests: usize = groups.iter().map(|g| g.nests.len()).sum();
        println!("groups: {} (open job operations {open}, nests {nests})", groups.len());

        let Some(g) = groups.iter().find(|g| !g.open.is_empty()) else {
            println!("no open job operation to fetch a work package for");
            return;
        };
        let ops: Vec<(String, String, String)> = g.open.iter().take(3).map(|o| (o.job.id.clone(), o.op_id.clone(), o.item_to_make_id.clone())).collect();
        let wp = f.work_package(&ops).expect("work package");
        let with_mat = wp.parts.iter().filter(|p| p.material.as_ref().is_some_and(|m| m.thickness_mm.is_some())).count();
        let with_dxf = wp.parts.iter().filter(|p| p.dxf().is_some()).count();
        println!("work package: {} part(s), {with_mat} with a thickness, {with_dxf} with a DXF, {} skipped", wp.parts.len(), wp.skipped.len());

        if let Some(d) = wp.parts.iter().find_map(|p| p.dxf()) {
            let bytes = f.download(d).expect("drawing");
            let dxf_like = String::from_utf8_lossy(&bytes[..bytes.len().min(400)]).contains("SECTION");
            println!("drawing: {} bytes, looks like DXF: {dxf_like}", bytes.len());
        }
    }
}
