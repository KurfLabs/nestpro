//! Work from the shop's order system, for the window and for agents alike:
//! the planner's work orders waiting for a nest, a step fetched with its
//! drawings, the jobs it makes (one per material, F35), and the papers kept
//! for its parts: prints, models, the order's notes and the customer's
//! purchase order (F38, F39). The talking is in integrations/.

use super::*;
use crate::integrations::{self as erp, Connector, ErpJob, Group, ImportPart, Integration, Paper, PaperKind, Units, WorkOrderRef};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct JobSearch {
    pub jobs: Vec<erp::JobInfo>,
    pub warning: Option<String>,
}

impl JobSearch {
    fn includes(&self, id: &str) -> bool {
        self.jobs.iter().any(|j| j.id == id)
    }

    pub fn matches_missing(&self, row: &erp::Unlisted, text: &str) -> bool {
        if self.jobs.is_empty() {
            erp::explicit_job_number(text).is_none() && row.matches(text)
        } else {
            self.includes(&row.job.id)
        }
    }
}

/// F50: the text filter on a material group can't tell which jobs run on
/// each step. Resolve a job first, then pick its lines and whole steps by ID.
pub fn search(c: &dyn Connector, f: &erp::GroupFilter) -> Result<(Vec<Group>, JobSearch), String> {
    let text = f.search.trim();
    let mut result = JobSearch::default();
    let number = erp::order_number(text);
    if text.is_empty() || (number.is_some() && text.get(..2).is_some_and(|s| s.eq_ignore_ascii_case("wo"))) {
        return Ok((c.groups(f)?, result));
    }
    let explicit = erp::explicit_job_number(text);
    match c.find_jobs(text) {
        Ok(jobs) => result.jobs = jobs,
        Err(e) if explicit.is_some() => return Err(format!("Couldn't check job {text}. {e}")),
        Err(e) => result.warning = Some(format!("Couldn't look up individual jobs. Showing the queue search only. {e}")),
    }
    if result.jobs.is_empty() {
        // A queue text search for J-1001 could return J-10010 and its entire group.
        if let Some(n) = explicit {
            result.warning = Some(format!("No job found with number {n}. Check the number or search by the full job name."));
            return Ok((vec![], result));
        }
        return Ok((c.groups(f)?, result));
    }

    // An assigned job needn't appear in the work order's name. Read the
    // queue without that text filter, keeping the material and nesting filters.
    let mut groups = c.groups(&erp::GroupFilter { search: String::new(), ..f.clone() })?;
    if let Some(n) = number && groups.iter().flat_map(|g| &g.nests).any(|w| w.number == Some(n)) {
        // F48: a bare number shared with a work order still selects that order.
        result.jobs.clear();
        result.warning = Some(format!("Job {n} and WO-{n} share a number. Search J-{n} for the job."));
        for g in &mut groups {
            g.open.clear();
            g.nests.retain(|w| w.number == Some(n));
        }
    } else {
        let visible: BTreeSet<_> = groups.iter().flat_map(|g| g.nests.iter().map(|w| &w.work_order.id)).collect();
        let waiting: BTreeSet<_> = groups.iter().flat_map(|g| g.open.iter().map(|o| &o.job.id)).collect();
        let mut orders = BTreeMap::<_, Vec<_>>::new();
        for job in &result.jobs {
            for id in &job.work_order_ids {
                // A filtered-out order can still own a line in the waiting list.
                if visible.contains(id) || waiting.contains(&job.id) {
                    orders.entry(id.as_str()).or_default().push(job.id.as_str());
                }
            }
        }
        let mut steps = BTreeMap::<_, BTreeSet<String>>::new();
        let mut assigned = BTreeSet::new();
        let mut unchecked = BTreeSet::new();
        for (id, linked) in orders {
            match c.work_order_steps(id) {
                Ok(rows) => {
                    for row in rows {
                        for (job, _, op, _) in row.job_ops {
                            if result.includes(&job) {
                                steps.entry(id).or_default().insert(row.id.clone());
                                assigned.insert((job, op));
                            }
                        }
                    }
                }
                Err(e) => {
                    unchecked.extend(linked);
                    result.warning = Some(format!("Couldn't check every work-order step. Waiting lines for affected jobs are hidden until you refresh. {e}"));
                }
            }
        }
        for g in &mut groups {
            // A job waiting for a nest may already have a planner's step.
            g.open.retain(|o| result.includes(&o.job.id) && !unchecked.contains(o.job.id.as_str())
                && !assigned.contains(&(o.job.id.clone(), o.op_id.clone())));
            g.nests.retain(|w| steps.get(w.work_order.id.as_str()).is_some_and(|ids| ids.contains(&w.op_id)));
        }
    }
    groups.retain(|g| !g.open.is_empty() || !g.nests.is_empty());
    Ok((groups, result))
}

/// A work package with its drawings, ready to become a job.
pub struct Imported {
    pub material: erp::Ref,
    pub operation: erp::Ref,
    /// The work-order step it was opened from (planner's work orders).
    pub work_order: Option<WorkOrderRef>,
    /// The machine that step is scheduled on, if any.
    pub equipment: erp::Ref,
    pub info: Option<erp::MaterialInfo>,
    /// Every material on the work-order step's cut list, drawing or not (F36).
    pub step_materials: Vec<erp::Ref>,
    /// Each part to make and its drawing's text (or why it couldn't be read).
    pub parts: Vec<(ImportPart, Result<String, String>)>,
    /// The full-sheet sizes the system has of each material, by its id (F47).
    pub sheet_sizes: BTreeMap<String, Vec<(f64, f64)>>,
    pub notes: Vec<String>,
}

/// A layer's role in an ERP drawing, from its name: marking layers are
/// marked, drafting layers (dimensions, notes, title block) left out,
/// everything else cut. A bend layer is cut-role, so its open lines are
/// Bend lines, never machined (CS2), as from Import drawings (IMP-4).
/// (Estimate: common CAD layer names.)
pub fn guess_role(layer: &str) -> crate::dxf::LayerRole {
    use crate::dxf::LayerRole::*;
    let l = layer.to_ascii_uppercase();
    let has = |ws: &[&str]| ws.iter().any(|w| l.contains(w));
    if has(&["MARK", "ETCH", "SCRIBE", "ENGRAV"]) {
        Mark
    } else if has(&["DIM", "TEXT", "NOTE", "TITLE", "BORDER", "FRAME", "CENTER", "CENTRE", "HIDDEN", "DEFPOINTS", "ANNO", "HATCH", "VIEWPORT"]) {
        Ignore
    } else {
        Cut
    }
}

/// Each part of a plan with its drawing's text, a drawing fetched once.
fn with_drawings(c: &dyn Connector, plan: Vec<ImportPart>) -> Vec<(ImportPart, Result<String, String>)> {
    let mut cache: std::collections::HashMap<String, Result<String, String>> = Default::default();
    let mut parts = vec![];
    for p in plan {
        let text = cache.entry(p.drawing.id.clone()).or_insert_with(|| c.download(&p.drawing).map(|b| String::from_utf8_lossy(&b).into_owned())).clone();
        parts.push((p, text));
    }
    parts
}

/// F47: the sheet sizes the system has of each material the parts are cut
/// from (`first`: the material group they were listed under). One that
/// can't be read is a note; the import goes on without it.
fn read_sheet_sizes(c: &dyn Connector, first: &erp::Ref, parts: &[(ImportPart, Result<String, String>)], notes: &mut Vec<String>) -> BTreeMap<String, Vec<(f64, f64)>> {
    let mut out = BTreeMap::new();
    let ids = std::iter::once((first.id.as_str(), first.name.as_str())).chain(parts.iter().filter_map(|(p, _)| p.material.as_ref()).map(|m| (m.shape_id.as_str(), m.name.as_str())));
    for (id, name) in ids {
        if id.is_empty() || out.contains_key(id) {
            continue;
        }
        let v = c.sheet_sizes(id).unwrap_or_else(|e| {
            notes.push(format!("{name}: its sheet sizes couldn't be read ({e})"));
            vec![]
        });
        out.insert(id.to_string(), v);
    }
    out
}

/// F47 (estimate): with no size used before, the largest up to a common
/// 10 × 5 ft cutting table.
const USUAL_TABLE: (f64, f64) = (3048.0, 1524.0);

/// F47: the sheet size a job starts with, of those the system has of its
/// material: the one last sent for this material, else for any material,
/// else the largest up to 10 × 5 ft, else the smallest. Only a size every
/// part fits on; None when there is none.
pub fn starting_size(sizes: &[(f64, f64)], used: &[(String, f64, f64)], material: &str, parts: &[Part], margin: f64) -> Option<(f64, f64)> {
    let same = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() <= 1.0 && (a.1 - b.1).abs() <= 1.0;
    let long = |w: f64, h: f64| (w.max(h), w.min(h));
    let fits: Vec<(f64, f64)> = sizes
        .iter()
        .copied()
        .filter(|s| parts.iter().all(|p| {
            let (l, w) = long(p.w, p.h);
            l + 2.0 * margin <= s.0 + 1e-6 && w + 2.0 * margin <= s.1 + 1e-6
        }))
        .collect();
    let before = used.iter().filter(|u| u.0 == material).chain(used.iter()).find(|u| fits.iter().any(|s| same(*s, long(u.1, u.2))));
    if let Some(u) = before {
        return Some((u.1, u.2));
    }
    let area = |s: &(f64, f64)| s.0 * s.1;
    let table = fits.iter().filter(|s| s.0 <= USUAL_TABLE.0 + 1.0 && s.1 <= USUAL_TABLE.1 + 1.0).max_by(|a, b| area(a).total_cmp(&area(b)));
    table.or_else(|| fits.iter().min_by(|a, b| area(a).total_cmp(&area(b)))).copied()
}

/// Fetch the cut list and every drawing (runs on the background thread).
pub fn fetch(c: &dyn Connector, group: Group, ops: Vec<(String, String, String)>) -> Result<Imported, String> {
    let wp = c.work_package(&ops)?;
    let info = wp.parts.iter().find_map(|p| p.material.clone());
    let (plan, mut notes) = erp::plan_import(&wp, None);
    let parts = with_drawings(c, plan);
    let sheet_sizes = read_sheet_sizes(c, &group.material, &parts, &mut notes);
    Ok(Imported { sheet_sizes, material: group.material, operation: group.operation, work_order: None, equipment: Default::default(), info, parts, notes, step_materials: vec![] })
}

/// Fetch a work-order step's cut list and drawings (F23): the job
/// operations the step runs, as the planner grouped them.
pub fn fetch_step(c: &dyn Connector, group: Group, wo: WorkOrderRef) -> Result<Imported, String> {
    let steps = c.work_order_steps(&wo.id)?;
    let step = steps.into_iter().find(|s| s.id == wo.op_id).ok_or_else(|| format!("Work order {} no longer has that step — refresh the list.", wo.label()))?;
    if step.job_ops.is_empty() {
        return Err(format!("Work order {} runs no job operations on {} — nothing to nest.", wo.label(), group.operation.name));
    }
    let ops: Vec<(String, String, String)> = step.job_ops.iter().map(|(j, _, o, itm)| (j.clone(), o.clone(), itm.clone())).collect();
    let wp = c.work_package(&ops)?;
    let info = wp.parts.iter().find_map(|p| p.material.clone());
    let (plan, mut notes) = erp::plan_import(&wp, Some(&step.id));
    let step_materials = erp::step_materials(&wp, &step.id, &group.material);
    let parts = with_drawings(c, plan);
    let sheet_sizes = read_sheet_sizes(c, &group.material, &parts, &mut notes);
    let operation = if step.operation.id.is_empty() { group.operation } else { step.operation.clone() };
    Ok(Imported { sheet_sizes, material: group.material, operation, work_order: Some(wo), equipment: step.equipment, info, parts, notes, step_materials })
}

/// What each layer of an order system's drawing comes in as (F7), and
/// what the drawing hides stays out whatever its name (DX3).
pub fn layer_roles(d: &crate::dxf::Drawing) -> BTreeMap<String, crate::dxf::LayerRole> {
    d.layers().keys().map(|l| (l.clone(), if d.hidden.contains_key(l) { crate::dxf::LayerRole::Ignore } else { guess_role(l) })).collect()
}

/// Layer roles in words, as a job's drawing paper keeps them (F39).
pub fn layer_words(roles: &BTreeMap<String, crate::dxf::LayerRole>) -> BTreeMap<String, String> {
    use crate::dxf::LayerRole::*;
    roles
        .iter()
        .map(|(l, r)| {
            let w = match r {
                Cut => "cut (an open line on it is kept as a line that is never cut)",
                Mark => "mark",
                Ignore => "left out",
            };
            (l.clone(), w.to_string())
        })
        .collect()
}

/// The role a drawing paper's words stand for (the other way of `layer_words`).
pub fn role_of_words(words: &str) -> Option<crate::dxf::LayerRole> {
    use crate::dxf::LayerRole::*;
    [("cut", Cut), ("mark", Mark), ("left out", Ignore)].into_iter().find(|(w, _)| words.starts_with(w)).map(|(_, r)| r)
}

/// Turn a drawing's text into a part for `ip`, in mm; `true` when its
/// outline was closed across a gap wider than 0.5 mm (IM14).
pub fn part_from(ip: &ImportPart, text: &str, drawing_units: Units, smooth: &smooth::SmoothSettings, color: usize) -> Result<(Part, Vec<String>, bool), String> {
    // In mm: the file's own unit, else the integration's drawing unit.
    let d = crate::dxf::read_in(text, drawing_units.mm())?;
    // DX3: what the drawing hides or draws as drafting lines stays out whatever its name.
    let roles = layer_roles(&d);
    let (mut g, rep) = crate::dxf::build(&d, &roles)?;
    let mut notes = vec![];
    let ignored: Vec<&String> = roles.iter().filter(|(_, r)| **r == crate::dxf::LayerRole::Ignore).map(|(l, _)| l).collect();
    if !ignored.is_empty() {
        notes.push(format!("{}: layer(s) {} left out", ip.name, ignored.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")));
    }
    // IMP-3: the same notes as every other import route (DW5).
    notes.extend(import_notes(&ip.name, &rep));
    notes.extend(smooth::on_import(&mut g, smooth, &ip.name));
    let part = Part { erp: ip.demands.clone(), ..Part::from_geo(crate::filename::part_reference("", &ip.name, ""), g, ip.qty(), color) };
    Ok((part, notes, rep.outline_gap.is_some()))
}

/// One job to make from an import: one material's parts (F35).
pub struct NewJob {
    pub sources: BTreeMap<String, repeats::Source>,
    /// Its name, before it is made unique among the jobs there are.
    pub name: String,
    pub parts: Vec<Part>,
    pub spec: SheetSpec,
    pub link: ErpJob,
}

/// The jobs an import makes, and what to say about it.
pub struct Made {
    /// The Open jobs folder they go in (JX21).
    pub week: String,
    pub jobs: Vec<NewJob>,
    /// The step's materials that have a job, in the import's order: a new
    /// one (its place in `jobs`) or one that was open already (None).
    pub have: Vec<(erp::Ref, Option<usize>)>,
    /// Every material on the step, (id, name), a material whose drawings
    /// couldn't be read too (F36).
    pub expected: Vec<(String, String)>,
    pub notes: Vec<String>,
    /// Parts whose drawing's outline was closed across a gap wider than
    /// 0.5 mm (IM14), to check against their drawing; `notes` says where.
    pub check: Vec<String>,
    /// The machine the work runs on (F21), when its operation or equipment
    /// is mapped: its name, and its place in Settings → Machines while it
    /// is still there.
    pub machine: Option<(String, Option<usize>)>,
}

/// The jobs an import makes: a work-order step's parts make one job per
/// material, in the work order's own folder under the system's (F35); a
/// material whose job is open already (`is_open`: step, material id) isn't
/// made again. `base`: the sheet a new job starts from; `first_color`: the
/// colour number of its first part.
pub fn make_jobs(im: &Imported, integ: &Integration, cfg: &AppSettings, base: &SheetSpec, first_color: usize, is_open: &dyn Fn(&str, &str) -> bool) -> Made {
    let provider = integ.provider;
    // The machine the work runs on (F21): the scheduled equipment's, else
    // the operation's. The job is made for it, so it starts with its gas (GS12).
    let mapped = integ.machine_for(&im.operation.id, &im.equipment.id);
    let machine = mapped.as_ref().and_then(|m| cfg.machines.iter().position(|x| &x.name == m));
    let on = machine.map_or_else(|| cfg.machine(), |k| cfg.machines[k].clone());
    let mut notes = im.notes.clone();
    let mut check: Vec<String> = vec![];
    let ips: Vec<ImportPart> = im.parts.iter().map(|(p, _)| p.clone()).collect();
    let materials = match &im.work_order {
        Some(_) => erp::split_by_material(&ips, &im.material),
        None => vec![(im.material.clone(), im.info.clone(), (0..ips.len()).collect())],
    };
    let week = match &im.work_order {
        Some(w) => crate::jobtree::subfolder(provider.name(), &w.title()),
        None => provider.name().to_string(),
    };
    let mut jobs: Vec<NewJob> = vec![];
    let mut have: Vec<(erp::Ref, Option<usize>)> = vec![];
    let mut expected: Vec<(String, String)> = im.step_materials.iter().map(|m| (m.id.clone(), m.name.clone())).collect();
    // F48: a work order's one job goes by its number alone, in the lists and
    // in its programs' names. Several materials each add theirs.
    let alone = materials.len() == 1 && expected.len() <= 1;
    let mut color = first_color;
    for (mat, info, ix) in materials {
        if !expected.iter().any(|e| e.0 == mat.id && (!mat.id.is_empty() || e.1 == mat.name)) {
            expected.push((mat.id.clone(), mat.name.clone()));
        }
        if let Some(w) = &im.work_order {
            if is_open(&w.op_id, &mat.id) {
                have.push((mat, None));
                continue;
            }
        }
        let mut spec = with_prefs_for(base, cfg, &on);
        if let Some(m) = &info {
            match erp::pick_material(cfg, m) {
                Some(k) => spec.material = k,
                None => notes.push(format!("Material \"{}\" isn't one of the app's — kept {}; add it as an alias in Settings → Materials", if m.material_name.is_empty() { &m.name } else { &m.material_name }, material::name_or(spec.material, "?"))),
            }
            if let Some(t) = m.thickness_mm {
                spec.thickness = (t * 1000.0).round() / 1000.0;
            }
        }
        let mut parts = vec![];
        let mut sources = BTreeMap::new();
        for &k in &ix {
            let (ip, text) = &im.parts[k];
            let made = text.clone().and_then(|t| part_from(ip, &t, integ.drawing_units, &cfg.smooth, color + parts.len()));
            match made {
                Ok((p, n, gap)) => {
                    notes.extend(n);
                    if gap {
                        check.push(p.name.clone());
                    }
                    let mut src = repeats::Source::new(&p, &im.work_order.as_ref().map_or(week.clone(), |w| w.label()));
                    // RP2: keep the full order reference even if the display name was shortened.
                    src.reference = ip.name.clone();
                    src.description = ip.description.clone();
                    src.uncertain |= gap || machine.is_none() || im.notes.iter().any(|n| n.contains("couldn't be read"))
                        || info.as_ref().is_none_or(|m| erp::pick_material(cfg,m).is_none() || m.thickness_mm.is_none());
                    sources.insert(p.name.clone(),src);
                    parts.push(p);
                }
                Err(e) => notes.push(format!("{} ({}): {e}", ip.name, ip.drawing.file_name)),
            }
        }
        if parts.is_empty() {
            if !mat.name.is_empty() {
                notes.push(format!("{}: no drawing could be read, so no job was made for it. Send nest waits for it: fix its drawings, then open the work order again", mat.name));
            }
            continue;
        }
        // F47: a size the system has of the material. The shop's own stock
        // still goes first (ST18); this is the size after it.
        let sheet_sizes = im.sheet_sizes.get(&mat.id).cloned().unwrap_or_default();
        match starting_size(&sheet_sizes, &integ.sizes_used, &mat.id, &parts, spec.margin) {
            Some((w, h)) => (spec.w, spec.h) = (w, h),
            None if sheet_sizes.is_empty() => {}
            None => notes.push(format!("{}: a part is larger than every sheet size {} has of it: set the sheet size", mat.name, provider.name())),
        }
        color += parts.len();
        let name = match (&im.work_order, mat.name.is_empty()) {
            (Some(w), false) if !(alone && w.number.is_some()) => format!("{} {}", w.label(), mat.name),
            (Some(w), _) => w.label(),
            (None, false) => format!("{} {}", mat.name, im.operation.name),
            (None, true) => format!("{} job", provider.name()),
        };
        let link = ErpJob { provider, material_id: mat.id.clone(), material_name: mat.name.clone(), operation_id: im.operation.id.clone(), operation_name: im.operation.name.clone(), work_order: im.work_order.clone(), sheet_sizes, ..Default::default() };
        have.push((mat.clone(), Some(jobs.len())));
        jobs.push(NewJob { sources, name: name.trim().to_string(), parts, spec, link });
    }
    Made { week, jobs, have, expected, notes, check, machine: mapped.map(|m| (m, machine)) }
}

/// A file name safe in any folder: letters, digits, `-`, `_` and `.` kept.
fn file_name(s: &str) -> String {
    let n: String = s.trim().chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' }).collect();
    let n = n.trim_matches('.').to_string();
    if n.is_empty() { "file".into() } else { n }
}

/// The largest paper fetched; a bigger one is listed with a note.
const PAPER_LIMIT: u64 = 50 * 1024 * 1024;

/// A note said once.
fn say(said: &mut Vec<String>, line: String) {
    if !said.contains(&line) {
        said.push(line);
    }
}

/// F38: read what the order says for each order line of an import onto the
/// line: the customer's purchase order, the job's notes and the routing
/// notes. A job whose notes can't be read is named in the import's notes;
/// nothing here stops the import.
pub fn read_order_notes(c: &dyn Connector, im: &mut Imported) {
    let mut jobs: std::collections::HashMap<String, Result<erp::JobPapers, String>> = Default::default();
    let mut lines: std::collections::HashMap<(String, String), Result<Vec<(String, String, String)>, String>> = Default::default();
    let mut said: Vec<String> = vec![];
    for (ip, _) in im.parts.iter_mut() {
        for d in ip.demands.iter_mut() {
            match jobs.entry(d.job_id.clone()).or_insert_with(|| c.job_papers(&d.job_id)) {
                Ok(j) => d.order = j.for_line(&d.item_to_make_id),
                Err(e) => say(&mut said, format!("{}: its notes and purchase order couldn't be read ({e})", d.job_name)),
            }
            match lines.entry((d.job_id.clone(), d.item_to_make_id.clone())).or_insert_with(|| c.line_instructions(&d.job_id, &d.item_to_make_id)) {
                Ok(l) => d.order.instructions = l.iter().map(|(id, name, text)| erp::OpNote { operation: name.clone(), text: text.clone(), this_step: *id == d.op_id }).collect(),
                Err(e) => say(&mut said, format!("{}: its operations' instructions couldn't be read ({e})", d.job_name)),
            }
        }
    }
    im.notes.extend(said);
}

/// F39: fetch the files kept for each part of an import into
/// `dir/papers/<part>/`: the drawing it is made from, as it came, its print
/// and its model. A file that couldn't be fetched is listed with why, and a
/// list that couldn't be read is said in the notes given back; nothing here
/// stops the import.
pub fn fetch_papers(c: &dyn Connector, im: &Imported, dir: &Path) -> (Vec<Paper>, Vec<String>) {
    let mut lists: std::collections::HashMap<(String, String), Result<Vec<erp::Attachment>, String>> = Default::default();
    let mut said: Vec<String> = vec![];
    let mut papers: Vec<Paper> = vec![];
    for (ip, text) in &im.parts {
        let part = crate::filename::part_reference("", &ip.name, "");
        let folder = Path::new("papers").join(file_name(&part));
        // Two files of one name stay two files.
        let used: std::cell::RefCell<Vec<String>> = Default::default();
        let put = |name: &str, bytes: &[u8]| -> Result<String, String> {
            let mut safe = file_name(name);
            let mut k = 1;
            while used.borrow().iter().any(|u| u.eq_ignore_ascii_case(&safe)) {
                k += 1;
                safe = format!("{k}_{}", file_name(name));
            }
            used.borrow_mut().push(safe.clone());
            let rel = folder.join(safe);
            let at = dir.join(&rel);
            std::fs::create_dir_all(dir.join(&folder)).map_err(|e| format!("couldn't make {}: {e}", dir.join(&folder).display()))?;
            std::fs::write(&at, bytes).map_err(|e| format!("couldn't write {}: {e}", at.display()))?;
            Ok(rel.to_string_lossy().replace('\\', "/"))
        };
        let paper = |kind: PaperKind, name: &str, got: Result<String, String>| match got {
            Ok(file) => Paper { part: part.clone(), kind, name: name.to_string(), file, note: String::new(), layers: Default::default() },
            Err(note) => Paper { part: part.clone(), kind, name: name.to_string(), file: String::new(), note, layers: Default::default() },
        };
        // The drawing the part is made from, as it came: every layer and
        // text in it, whatever the import left out (F7).
        let mut seen: Vec<String> = vec![ip.drawing.id.clone()];
        let mut drawing = paper(PaperKind::Drawing, &ip.drawing.file_name, text.clone().and_then(|t| put(&ip.drawing.file_name, t.as_bytes())));
        if let Some(d) = text.as_ref().ok().and_then(|t| crate::dxf::read_in(t, 1.0).ok()) {
            drawing.layers = layer_words(&layer_roles(&d));
        }
        papers.push(drawing);
        for d in &ip.demands {
            let list = match lists.entry((d.item_id.clone(), d.job_id.clone())).or_insert_with(|| c.attachments(&d.item_id, &d.job_id)) {
                Ok(l) => l.clone(),
                Err(e) => {
                    say(&mut said, format!("{part}: its prints and models couldn't be listed ({e})"));
                    continue;
                }
            };
            for a in list {
                // The drawing the part is made from is there already, under
                // whichever id the list gives it.
                if seen.contains(&a.id) || a.name.eq_ignore_ascii_case(&ip.drawing.file_name) {
                    continue;
                }
                seen.push(a.id.clone());
                let got = if a.size > PAPER_LIMIT {
                    Err(format!("{} MB: too big to fetch", a.size / (1024 * 1024)))
                } else {
                    c.download(&erp::DrawingRef { id: a.id.clone(), file_name: a.name.clone(), op_specific: false }).and_then(|b| put(&a.name, &b))
                };
                papers.push(paper(PaperKind::of(&a.name), &a.name, got));
            }
        }
    }
    (papers, said)
}

/// One step of a planner's work order that this shop cuts (F18, F20).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub work_order: WorkOrderRef,
    /// The step's id in the order system.
    pub step: String,
    pub operation: erp::Ref,
    /// The materials its parts are cut from.
    pub materials: Vec<erp::Ref>,
    pub status: String,
    pub step_status: String,
    /// A nest is stored on it already.
    pub nested: bool,
    pub sheets: u32,
    pub parts: u32,
    pub finished: bool,
}

/// The planner's work-order steps on this shop's operations (F20), one row
/// per step with every material it is listed under (F35): those to nest
/// first (F49), else in the order the system lists them. `machine`: only work for this machine of the app's;
/// `finished`: also the finished and cancelled ones.
pub fn rows(groups: &[Group], integ: &Integration, machine: &str, finished: bool) -> Vec<Row> {
    let mut out: Vec<Row> = vec![];
    for g in groups {
        let op = &g.operation.id;
        if !(integ.ours(op) && (machine.is_empty() || integ.station_machine(op).is_some_and(|m| m.eq_ignore_ascii_case(machine)))) {
            continue;
        }
        for n in g.nests.iter().filter(|n| finished || !n.finished()) {
            match out.iter_mut().find(|r| r.step == n.op_id && r.work_order.id == n.work_order.id) {
                Some(r) => {
                    if !r.materials.contains(&g.material) {
                        r.materials.push(g.material.clone());
                    }
                }
                None => out.push(Row { work_order: n.step(), step: n.op_id.clone(), operation: g.operation.clone(), materials: vec![g.material.clone()], status: n.status.clone(), step_status: n.op_status.clone(), nested: n.nested, sheets: n.sheets, parts: n.parts, finished: n.finished() }),
            }
        }
    }
    out.sort_by_key(|r| (r.finished, r.nested));
    out
}

/// The step a work order is opened at: the work order by its number, name
/// or id (any case), and, when it has several steps here, the one whose
/// operation or id `step` names. Says what there is when it can't tell.
pub fn find_row<'a>(rows: &'a [Row], work_order: &str, step: Option<&str>) -> Result<&'a Row, String> {
    let w = work_order.trim();
    let same = |a: &str| a.trim().eq_ignore_ascii_case(w);
    let mut of: Vec<&Row> = rows.iter().filter(|r| same(&r.work_order.label()) || same(&r.work_order.name) || same(&r.work_order.id)).collect();
    if of.is_empty() && let Some(n) = erp::order_number(w) {
        of = rows.iter().filter(|r| r.work_order.number == Some(n)).collect();
    }
    if of.is_empty() {
        let near: Vec<String> = rows.iter().map(|r| r.work_order.title()).filter(|n| !w.is_empty() && n.to_lowercase().contains(&w.to_lowercase())).collect();
        return Err(match (rows.is_empty(), near.is_empty()) {
            (true, _) => format!("There is no work order \"{w}\": no work order waits on this shop's operations (work-orders lists them; finished=true shows the finished ones too)."),
            (false, false) => format!("There is no work order \"{w}\". Close to it: {}.", near.join(", ")),
            (false, true) => format!("There is no work order \"{w}\" waiting on this shop's operations. work-orders lists the {} there are.", rows.len()),
        });
    }
    let named = |r: &&&Row| step.is_none_or(|s| r.operation.name.trim().eq_ignore_ascii_case(s.trim()) || r.step.eq_ignore_ascii_case(s.trim()));
    let hits: Vec<&&Row> = of.iter().filter(named).collect();
    match hits.len() {
        1 => Ok(hits[0]),
        0 => Err(format!("Work order {} has no step \"{}\" here. Its steps: {}.", of[0].work_order.label(), step.unwrap_or(""), of.iter().map(|r| r.operation.name.as_str()).collect::<Vec<_>>().join(", "))),
        _ => Err(format!("Work order {} has {} steps here: {}. Say which with step=.", of[0].work_order.label(), hits.len(), hits.iter().map(|r| format!("{} ({})", r.operation.name, r.step)).collect::<Vec<_>>().join(", "))),
    }
}

/// AG16: a work order the shop has cut already, found by its name or number
/// whatever its status, and its step on this shop's operations (or `step`,
/// by operation name or id), as the planner's list would give it.
pub fn past_step(c: &dyn erp::Connector, integ: &erp::Integration, name: &str, step: Option<&str>) -> Result<(Row, erp::Group), String> {
    let wo = c.work_order_named(name)?.ok_or_else(|| format!("There is no work order \"{}\" in {}.", name.trim(), integ.provider.name()))?;
    let steps = c.work_order_steps(&wo.id)?;
    let rows: Vec<Row> = steps
        .iter()
        .filter(|s| !s.job_ops.is_empty() && (step.is_some() || integ.ours(&s.operation.id)))
        .map(|s| Row { work_order: WorkOrderRef { op_id: s.id.clone(), ..wo.clone() }, step: s.id.clone(), operation: s.operation.clone(), materials: vec![], status: s.status.clone(), step_status: s.status.clone(), nested: s.nested, sheets: 0, parts: 0, finished: true })
        .collect();
    if rows.is_empty() {
        return Err(format!("Work order {} runs nothing on this shop's operations. Its steps: {}.", wo.label(), steps.iter().map(|s| s.operation.name.as_str()).collect::<Vec<_>>().join(", ")));
    }
    let row = find_row(&rows, &wo.id, step)?.clone();
    let group = erp::Group { operation: row.operation.clone(), ..Default::default() };
    Ok((row, group))
}
