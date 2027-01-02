//! ERP / MES on screen: the settings page (Settings → ERP / MES: token, who
//! makes work orders, which operations run on which machine), the window
//! (the planner's work orders and the work still waiting for one), opening
//! work as a job, and sending the nest back. The talking is in integrations/.

use crate::design::ChoiceList;
use crate::engine::workorder::{self, fetch, fetch_step, Imported, JobSearch};
use crate::integrations::{self as erp, Connector, ErpJob, Group, GroupFilter, ImportPart, Integration, Provider, SendResult, StationInfo, Task, Units, Unlisted, WorkOrderRef, WorkOrders};
use crate::settings_ui::{card, row};
use crate::design::{self, Tone};
use crate::theme::th;
use crate::ui_parts::*;
use crate::widgets::{grid_head, pick_list};
use crate::{App, Job};
use eframe::egui;
use egui::RichText;
use std::collections::BTreeSet;

/// Where a send's answer goes back to.
struct SendFor {
    job: usize,
    name: String,
    /// The other jobs of the same work-order step sent with it (F36).
    also: Vec<(usize, String)>,
    /// Each job's sheets as they were sent (F45): this job's, then `also`'s.
    marks: Vec<String>,
}

/// The Export review's tick as the control check names it (engine::ops);
/// the system's name follows it.
#[cfg(test)]
pub const SEND_TICK: &str = "main.rs/Also send the nest to";

/// F46: whether an export also sends the nest to its order system.
#[derive(Clone, Debug, PartialEq)]
pub struct SendOffer {
    pub on: bool,
    /// The system's name.
    pub name: &'static str,
    /// What the send does, or what it waits for.
    pub line: String,
    /// It can't be sent yet.
    pub waits: bool,
}

/// F44: where the open job's nest stands with its order system.
#[derive(Clone, Debug, PartialEq)]
pub enum NestSent {
    /// Never sent.
    No,
    Sending,
    /// The system has these sheets.
    Yes,
    /// The sheets changed since they were sent (F45).
    Changed,
}

/// The window's two lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ErpTab {
    /// Work orders (planner's) on this shop's operations.
    #[default]
    WorkOrders,
    /// Job operations not on a work order yet.
    Waiting,
}

/// UX9: the Jobs switch and the source of a token say nothing about
/// whether the current address and credentials passed a connection test.
#[derive(Default)]
enum ConnectionState {
    #[default]
    Untested,
    Testing,
    Passed(String),
    Failed(String),
    TokenNote(String),
    TokenError(String),
}

impl ConnectionState {
    fn finish(&mut self, result: Result<String, String>) {
        // A change while a test was in flight invalidates its answer.
        if matches!(self, Self::Testing) {
            *self = match result {
                Ok(msg) => Self::Passed(msg),
                Err(msg) => Self::Failed(msg),
            };
        }
    }
}

pub struct ErpUi {
    pub open: bool,
    pub provider: Provider,
    pub tab: ErpTab,
    /// Only work for this machine of the app's (empty = all of ours).
    pub machine_filter: String,
    /// Also list finished and cancelled work orders.
    pub show_finished: bool,
    /// Settings → ERP / MES: the system's operations, as last loaded.
    pub station_info: Vec<StationInfo>,
    pub stations_task: Option<Task<Vec<StationInfo>>>,
    pub stations_msg: String,
    /// A token typed for this session only (never saved as text).
    pub session_token: String,
    /// The settings page's token box.
    pub token_input: String,
    pub check: Option<Task<String>>,
    connection: ConnectionState,
    pub filter: GroupFilter,
    pub groups: Vec<Group>,
    pub loaded: bool,
    pub load: Option<Task<(Vec<Group>, JobSearch)>>,
    search_result: JobSearch,
    requested_search: String,
    /// F43: cutting work the system leaves out of the lists, as last read.
    pub unlisted: Result<Vec<Unlisted>, String>,
    pub unlisted_task: Option<Task<Vec<Unlisted>>>,
    pub sel_group: usize,
    /// Job operations ticked in the selected group: (job id, job operation id).
    pub picked: BTreeSet<(String, String)>,
    pub import: Option<Task<Imported>>,
    send: Option<(Task<SendResult>, SendFor)>,
    /// What the last send of a job said: the job, the message, good or not.
    said: Option<(String, String, bool)>,
    /// Send nest was pressed beside the sheets: its card shows there.
    pub card: bool,
    /// F49: the window shows its top at the next frame.
    to_top: bool,
    pub msg: String,
    pub msg_ok: bool,
    /// A successful import or send may still need a drawing check.
    attention: bool,
    /// Details of the last import or send.
    pub notes: Vec<String>,
}

impl Default for ErpUi {
    fn default() -> Self {
        ErpUi {
            open: false,
            provider: Provider::Fulcrum,
            tab: ErpTab::WorkOrders,
            machine_filter: String::new(),
            show_finished: false,
            station_info: vec![],
            stations_task: None,
            stations_msg: String::new(),
            session_token: String::new(),
            token_input: String::new(),
            check: None,
            connection: ConnectionState::Untested,
            // Everything on sheet and plate: each tab picks what it lists.
            filter: GroupFilter { need_nesting: false, flat_only: true, search: String::new() },
            groups: vec![],
            loaded: false,
            load: None,
            search_result: JobSearch::default(),
            requested_search: String::new(),
            unlisted: Ok(vec![]),
            unlisted_task: None,
            sel_group: 0,
            picked: BTreeSet::new(),
            import: None,
            send: None,
            said: None,
            card: false,
            to_top: false,
            msg: String::new(),
            msg_ok: true,
            attention: false,
            notes: vec![],
        }
    }
}

impl App {
    fn integ(&self) -> Integration {
        self.cfg.integration(self.erp.provider)
    }

    /// The connector, signed in (token read on the calling thread: call it
    /// inside a task, DPAPI may take a moment).
    fn connector_for(integ: &Integration, session: &str) -> Result<Box<dyn Connector>, String> {
        erp::check_url(&integ.url())?;
        let tok = erp::token(integ, session)?;
        Ok(erp::connector(integ, tok))
    }

    pub fn open_erp(&mut self, p: Provider) {
        if self.erp.provider != p || !self.erp.loaded {
            self.erp.tab = if self.cfg.integration(p).work_orders == WorkOrders::Planner { ErpTab::WorkOrders } else { ErpTab::Waiting };
        }
        self.erp.provider = p;
        self.erp.open = true;
        if !self.erp.loaded && self.erp.load.is_none() {
            self.erp_refresh();
        }
    }

    pub fn erp_refresh(&mut self) {
        let (integ, session, f) = (self.integ(), self.erp.session_token.clone(), self.erp.filter.clone());
        let name = integ.provider.name();
        // F43: looked for beside the lists, which don't wait for it.
        let (i2, s2) = (integ.clone(), session.clone());
        if self.erp.unlisted_task.is_none() {
            self.erp.unlisted_task = Some(Task::spawn("unlisted", move || Self::connector_for(&i2, &s2)?.unlisted()));
        }
        self.erp.requested_search = f.search.trim().to_string();
        self.erp.load = Some(Task::spawn(format!("Asking {name} for work to nest…"), move || {
            let c = Self::connector_for(&integ, &session)?;
            workorder::search(&*c, &f)
        }));
    }

    /// Settings → ERP / MES: load the system's operations to map.
    fn erp_load_stations(&mut self) {
        let (integ, session) = (self.integ(), self.erp.session_token.clone());
        self.erp.stations_msg = "Loading…".into();
        self.erp.stations_task = Some(Task::spawn("stations", move || Self::connector_for(&integ, &session)?.stations()));
    }

    /// The message over the work-order list, good (`ok`) or a warning.
    fn erp_say(&mut self, msg: String, ok: bool) {
        self.erp.msg = msg;
        self.erp.msg_ok = ok;
        self.erp.attention = false;
    }

    /// The job already open for a work-order step's material, if any (F35:
    /// one job per material; an empty `material_id` takes any of them).
    pub fn erp_job_for_step(&self, step_id: &str, material_id: &str) -> Option<usize> {
        let on = |e: &Option<ErpJob>| e.as_ref().is_some_and(|l| l.work_order.as_ref().is_some_and(|w| w.op_id == step_id) && (material_id.is_empty() || l.material_id == material_id));
        if on(&self.erp_job) {
            return Some(self.cur_job);
        }
        self.jobs.iter().enumerate().position(|(i, j)| i != self.cur_job && on(&j.erp))
    }

    /// The open jobs on a work-order step, one per material (F35), in job
    /// order. Reads the job list: store the open job first.
    pub fn erp_step_jobs(&self, step_id: &str) -> Vec<usize> {
        if step_id.is_empty() {
            return vec![];
        }
        (0..self.jobs.len()).filter(|&i| self.jobs[i].erp.as_ref().and_then(|l| l.work_order.as_ref()).is_some_and(|w| w.op_id == step_id)).collect()
    }

    /// Open a planner's work-order step's material as a job (or switch to it
    /// when it is open already). The first time, every material on the step
    /// becomes a job of its own (F35).
    pub fn erp_open_step(&mut self, group: usize, nest: usize) {
        let Some(g) = self.erp.groups.get(group).cloned() else { return };
        let Some(n) = g.nests.get(nest).cloned() else { return };
        if let Some(i) = self.erp_job_for_step(&n.op_id, &g.material.id) {
            self.open_job(i);
            self.erp_say(format!("Switched to the open job for work order {}.", n.step().label()), true);
            self.erp.notes.clear();
            self.erp_sheet_setup();
            return;
        }
        let (integ, session) = (self.integ(), self.erp.session_token.clone());
        let what = format!("Fetching work order {}: its parts and drawings…", n.step().label());
        self.erp.import = Some(Task::spawn(what, move || {
            let c = Self::connector_for(&integ, &session)?;
            let mut im = fetch_step(&*c, g, n.step())?;
            crate::engine::workorder::read_order_notes(&*c, &mut im);
            Ok(im)
        }));
    }

    fn erp_test(&mut self) {
        let (integ, session) = (self.integ(), self.erp.session_token.clone());
        self.erp.connection = ConnectionState::Testing;
        self.erp.check = Some(Task::spawn("test", move || Self::connector_for(&integ, &session)?.check()));
    }

    fn erp_import(&mut self) {
        let Some(g) = self.erp.groups.get(self.erp.sel_group).cloned() else { return };
        let ops: Vec<(String, String, String)> = g.open.iter().filter(|o| self.erp.picked.contains(&(o.job.id.clone(), o.op_id.clone()))).map(|o| (o.job.id.clone(), o.op_id.clone(), o.item_to_make_id.clone())).collect();
        if ops.is_empty() {
            return;
        }
        let (integ, session) = (self.integ(), self.erp.session_token.clone());
        let n = ops.len();
        self.erp.import = Some(Task::spawn(format!("Fetching the cut list and drawings for {}…", design::count(n, "job operation")), move || {
            let c = Self::connector_for(&integ, &session)?;
            let mut im = fetch(&*c, g, ops)?;
            crate::engine::workorder::read_order_notes(&*c, &mut im);
            Ok(im)
        }));
    }

    /// Make a job from an import and open it. A work-order step's parts make
    /// one job per material, in the work order's own folder under the
    /// system's (F35); a material whose job is open already isn't made again.
    /// True when it made one.
    fn erp_make_job(&mut self, im: Imported) -> bool {
        let integ = self.integ();
        self.store_job();
        let first_new = self.jobs.len();
        let step = im.work_order.as_ref().map(|w| w.op_id.clone());
        let made = {
            let this = &*self;
            crate::engine::workorder::make_jobs(&im, &integ, &self.cfg, &self.spec, self.color_seq, &|step, material| this.erp_job_for_step(step, material).is_some())
        };
        let (week, expected, mut notes, mapped, check) = (made.week, made.expected, made.notes, made.machine, made.check);
        // The jobs already open on the step keep their place; the new ones
        // follow the jobs there are.
        let open_at: Vec<Option<usize>> = made.have.iter().map(|(m, k)| if k.is_some() { None } else { step.as_ref().and_then(|s| self.erp_job_for_step(s, &m.id)) }).collect();
        let mut summaries = vec![];
        let machine = mapped.as_ref().and_then(|(_,k)| *k).map_or_else(|| self.cfg.machine(), |k| self.cfg.machines[k].clone());
        let library = self.library();
        for mut j in made.jobs {
            let mut lib_read = crate::libui::LibRead::default();
            if let Ok(lib) = &library {
                let batch = crate::engine::repeats::Batch {lib, spec:&j.spec, machine:&machine, job:&j.name, write:true};
                let summary = batch.import(&mut j.parts,0,&mut lib_read.repeats,&j.sources).unwrap_or_else(|e|format!("Library check failed · {e}"));
                summaries.push(summary);
            }
            self.color_seq += j.parts.len();
            let name = self.unique_job_name(&j.name).unwrap_or(j.name);
            self.jobs.push(Job { lib_read, stale: true, erp: Some(j.link), ..Job::new(week.clone(), name, j.parts, j.spec, Default::default()) });
        }
        // (material, job index) of every material the step has a job for.
        let have: Vec<(erp::Ref, usize)> = made.have.into_iter().zip(open_at).filter_map(|((m, k), at)| Some((m, k.map(|k| first_new + k).or(at)?))).collect();
        // F36: each job of the step knows every material on it, a material
        // whose drawings couldn't be read too, so a send waits for them all.
        // Every open job on the step, made before or now.
        if let Some(w) = &im.work_order {
            for i in self.erp_step_jobs(&w.op_id) {
                if let Some(l) = self.jobs[i].erp.as_mut() {
                    l.step_materials = expected.clone();
                }
                if i == self.cur_job {
                    self.erp_job = self.jobs[i].erp.clone();
                }
            }
        }
        if self.jobs.len() == first_new {
            let without: Vec<&str> = expected.iter().filter(|e| !have.iter().any(|(m, _)| m.id == e.0 && (!e.0.is_empty() || m.name == e.1))).map(|e| e.1.as_str()).collect();
            self.erp_say(match (have.first(), without.is_empty()) {
                (Some(_), true) => "Nothing new to make: every material of this work order is open already.".into(),
                (Some(_), false) => format!("No job made for {}: see the details. Send nest waits for it.", without.join(", ")),
                (None, _) => "Nothing imported: no drawing could be read.".into(),
            }, false);
            self.erp.notes = notes;
            return false;
        }
        let mut machine_note = String::new();
        if let Some((m, machine)) = mapped {
            match machine {
                Some(k) => {
                    // Applied (post, technology) with the next frame's settings pass.
                    self.cfg.active_machine = k;
                    machine_note = format!(" Machine: {m}.");
                }
                None => notes.push(format!("{} maps to machine \"{m}\", which isn't in Settings → Machines any more", if im.equipment.name.is_empty() { &im.operation.name } else { &im.equipment.name })),
            }
        }
        let made: Vec<usize> = (first_new..self.jobs.len()).collect();
        // The job of the row it was opened from, else the first one made.
        let open = have.iter().find(|(m, _)| m.id == im.material.id && m.name == im.material.name).or_else(|| have.iter().find(|(m, _)| m.id == im.material.id)).map_or(first_new, |(_, i)| *i);
        self.open_job(open);
        self.job_path = None;
        self.erp.picked.clear();
        let from = im.work_order.as_ref().map_or(String::new(), |w| format!(" from work order {}", w.label()));
        if expected.len() > 1 {
            // UX9: the queue keeps the outcome and next step at the top.
            // Long folder and job references remain available together.
            self.erp.msg = format!("Work order {} is cut from {} materials. Created {}.{machine_note} Nest each job before sending them together.",
                im.work_order.as_ref().map_or(String::new(), |w| w.label()), expected.len(), design::count(made.len(), "job"));
            notes.push(format!("Folder · {week}"));
            for i in made {
                let name = if i == self.cur_job { &self.job_name } else { &self.jobs[i].name };
                notes.push(format!("Job · {name}"));
            }
        } else {
            let qty = crate::engine::ordered_pieces(&self.parts);
            self.erp.msg = format!("Imported {}{from} · {} · {}.{machine_note} {}",
                design::count(self.parts.len(), "part type"), design::count(qty, "piece"), self.mat_thk(self.spec.material, self.spec.thickness),
                self.order_sheet().map_or("Set the sheet size and nest the job.".to_string(), |n| format!("Sheet {}, a size {n} has: nest the job.", self.unit().size(self.spec.w, self.spec.h, 0))));
        }
        // IM14: a drawing whose outline was closed across a gap is named here,
        // not only in the details.
        if !check.is_empty() {
            self.erp.msg.push_str(&format!(" Check {} against the drawing: its outline was open and was closed with a straight line (where: see the details).", check.join(", ")));
        }
        let review = self.jobs[first_new..].iter().any(|j| j.lib_read.repeats.values().any(|l|l.review));
        if let Err(e) = library { notes.push(format!("Part Library unavailable · {e}")); }
        if !summaries.is_empty() {
            self.erp.msg.push_str(&format!(" Part Library · {}", summaries.join(" · ")));
            self.libui.loaded = false;
        }
        if review { self.erp.msg.push_str(" · Check flagged parts in Part Library before nesting."); }
        self.erp.msg_ok = true;
        self.erp.attention = review || !check.is_empty() || have.len() < expected.len();
        self.erp.notes = notes;
        self.status = self.erp.msg.clone();
        true
    }

    /// F47: the order system's name when the job's sheet size is one it has
    /// of the material.
    pub fn order_sheet(&self) -> Option<&'static str> {
        let l = self.erp_job.as_ref()?;
        l.sheet_sizes.iter().any(|s| self.spec.is_size(s.0, s.1) || self.spec.is_size(s.1, s.0)).then(|| l.provider.name())
    }

    /// F47: work just opened shows its sheets, ready to nest. What needs a
    /// look first, or the step's other materials, is said there.
    fn erp_to_sheets(&mut self) {
        let warn = self.erp.attention;
        let materials = self.erp_job.as_ref().map_or(0, |l| l.step_materials.len());
        self.erp_sheet_setup();
        let mut actions = vec![("Nest all".to_string(), crate::CardAct::NestAll), ("Order details".to_string(), crate::CardAct::Order)];
        if warn {
            actions.reverse();
        }
        self.result_card = (warn || materials > 1).then(|| crate::ResultCard {
            title: if materials > 1 { format!("Work order opened: {materials} materials") } else { "Work order opened".into() },
            lines: vec![self.erp.msg.clone()],
            warn,
            actions,
        });
    }

    /// Screenshots (--erp-demo): a made-up planner's work order whose laser
    /// step cuts two materials, opened as it would be from its 5052 row: the
    /// jobs it makes, in its folder, and the window saying so (F35, JX21).
    pub fn demo_erp_two_materials(&mut self) {
        let plate = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n6\n20\n0\n10\n6\n20\n4\n10\n0\n20\n4\n0\nCIRCLE\n8\n0\n10\n3\n20\n2\n40\n1\n0\nENDSEC\n0\nEOF\n";
        let mat = |id: &str, name: &str, grade: &str, inch: f64| erp::MaterialInfo { shape_id: id.into(), name: name.into(), material_name: name.into(), grade: grade.into(), thickness_mm: Some(inch * 25.4), ..Default::default() };
        let part = |job: &str, item: &str, qty: u32, m: erp::MaterialInfo| {
            let d = erp::Demand { provider: Provider::Fulcrum, job_id: format!("id-{job}"), job_name: job.into(), op_id: format!("op-{item}"), item_to_make_id: String::new(), item_id: item.into(), qty, customer: "Acme".into(), due: String::new(), drawing_id: item.into(), drawing_name: format!("{item}.dxf"), order: Default::default() };
            (ImportPart { description: String::new(), name: item.into(), drawing: erp::DrawingRef { id: item.into(), file_name: format!("{item}.dxf"), op_specific: false }, demands: vec![d], material: Some(m) }, Ok(plate.to_string()))
        };
        let al = mat("AL-5052-125", "Aluminum 5052-H32 Sheet 1/8\"", "5052", 0.125);
        let al11 = mat("AL-5052-11GA", "Aluminum 5052-H32 Sheet 11GA (0.09\")", "5052", 0.09);
        let im = Imported {
            material: erp::Ref { id: al.shape_id.clone(), name: al.name.clone() },
            operation: erp::Ref { id: "op-laser".into(), name: "Laser Cutting".into() },
            work_order: Some(WorkOrderRef { id: "wo-demo".into(), op_id: "step-demo".into(), name: "DEMO-7/8 Acme, LLC".into(), number: None }),
            equipment: Default::default(),
            info: Some(al.clone()),
            parts: vec![part("DEMO-1", "BRK-1", 12, al11.clone()), part("DEMO-1", "PNL-2", 4, al.clone()), part("DEMO-2", "GUS-3", 20, al11)],
            sheet_sizes: Default::default(),
            notes: vec![],
            step_materials: vec![],
        };
        self.erp_make_job(im);
        self.erp.open = true;
        self.erp.loaded = true;
    }

    /// The open job has parts for an ERP order and sheets to report.
    pub fn erp_can_send(&self) -> bool {
        !self.result.sheets.is_empty() && self.parts.iter().any(|p| !p.erp.is_empty())
    }

    /// The nest of open job `i` as the system wants it (the open job: store
    /// it first).
    fn erp_report_of(&self, provider: Provider, i: usize) -> erp::NestReport {
        let j = &self.jobs[i];
        let seconds: Vec<f64> = if i == self.cur_job { self.plans.iter().map(|p| p.seconds).collect() } else { crate::engine::plans(&j.parts, &j.result.sheets, &j.result.formats, &j.spec, &j.manual_cuts).iter().map(|p| p.seconds).collect() };
        let groups = crate::engine::sheet_groups(&j.result, &j.spec);
        erp::nest_report(provider, &j.name, &self.cfg.machine().name, &j.parts, &j.result.sheets, &j.result.formats, &groups, &seconds, &j.spec)
    }

    pub fn erp_send(&mut self) {
        if !self.erp_can_send() {
            return;
        }
        // AG14: a practice work order belongs to no order system.
        if self.erp_job.as_ref().and_then(|l| l.work_order.as_ref()).is_some_and(|w| w.id.starts_with(crate::engine::practice::ID)) {
            self.status = "This is a practice work order: it is never sent anywhere.".into();
            return;
        }
        // AG16: a past work order opened to try an agent on is never sent.
        if let Some(Err(why)) = self.erp_job.as_ref().map(erp::may_send) {
            self.status = why;
            return;
        }
        self.erp.said = None;
        self.store_job();
        let provider = self.parts.iter().find_map(|p| p.erp.first()).map_or(self.erp.provider, |d| d.provider);
        let mut link = self.erp_job.clone().unwrap_or(ErpJob { provider, material_id: String::new(), material_name: String::new(), operation_id: String::new(), operation_name: String::new(), work_order: None, sent: None, sent_nest: String::new(), sheet_item: String::new(), sheet_sizes: vec![], step_materials: vec![], papers: vec![], papers_dir: String::new(), past: false });
        // F36: a work-order step cut from several materials has one job per
        // material here; the system keeps one nest per step and a send
        // replaces all of it, so every material's sheets go together.
        let step = link.work_order.as_ref().map_or(String::new(), |w| w.op_id.clone());
        let siblings = self.erp_step_jobs(&step);
        // AG16: a past copy of the same step open beside it isn't sent with it.
        if let Some(&i) = siblings.iter().find(|&&i| self.jobs[i].erp.as_ref().is_some_and(|l| l.past)) {
            self.status = format!("{} is this work-order step opened again as a past work order, and a send takes every open job of the step: close it, then send. Nothing was sent.", self.jobs[i].name);
            return;
        }
        let mut expected: Vec<(String, String)> = vec![];
        for &i in &siblings {
            for m in self.jobs[i].erp.as_ref().map_or(&[][..], |l| &l.step_materials[..]) {
                if !expected.iter().any(|e| e.0 == m.0 && e.1 == m.1) {
                    expected.push(m.clone());
                }
            }
        }
        let together = siblings.len() > 1 || expected.len() > 1;
        let jobs: Vec<usize> = if together { siblings.clone() } else { vec![self.cur_job] };
        let shares: Vec<erp::Share> = jobs.iter().map(|&i| erp::Share { job: self.jobs[i].name.clone(), sheet_item: self.jobs[i].erp.as_ref().map_or(String::new(), |l| l.sheet_item.clone()), material_id: self.jobs[i].erp.as_ref().map_or(String::new(), |l| l.material_id.clone()), report: self.erp_report_of(provider, i) }).collect();
        if together {
            // Nested = it reports a sheet with parts for the step.
            let seen: Vec<erp::StepJob> = jobs
                .iter()
                .zip(&shares)
                .map(|(&i, sh)| {
                    let l = self.jobs[i].erp.as_ref();
                    erp::StepJob { name: sh.job.clone(), material_id: l.map_or(String::new(), |l| l.material_id.clone()), material_name: l.map_or(String::new(), |l| l.material_name.clone()), nested: !sh.report.sheets.is_empty() }
                })
                .collect();
            if let Some(why) = erp::step_not_ready(provider, &expected, &seen) {
                self.erp_say(why, false);
                self.erp.notes.clear();
                self.status = self.erp.msg.clone();
                self.erp.said = Some((self.job_name.clone(), self.erp.msg.clone(), false));
                return;
            }
        }
        let report = erp::combine_reports(&shares);
        if together {
            // Each sheet carries its own job's stock item: none taken from this one.
            link.sheet_item.clear();
        }
        let mut ops: Vec<(String, String)> = vec![];
        for &i in &jobs {
            for o in erp::job_ops(&self.jobs[i].parts, provider) {
                if !ops.contains(&o) {
                    ops.push(o);
                }
            }
        }
        let integ = self.cfg.integration(provider);
        let session = self.erp.session_token.clone();
        let name = self.job_name.clone();
        self.erp.notes = report.notes.clone();
        for &i in jobs.iter().rev() {
            if self.jobs[i].stale {
                let whose = if together { format!("{}: the", self.jobs[i].name) } else { "The".into() };
                self.erp.notes.insert(0, format!("{whose} parts changed since the last nesting — the sheets as they are now were sent."));
            }
        }
        if together {
            self.erp.notes.insert(0, format!("Sent together, one nest for the work-order step: {}.", shares.iter().map(|s| s.job.as_str()).collect::<Vec<_>>().join(", ")));
        }
        let what = format!("Sending {} to {}…", design::count(report.sheets.iter().map(|s| u64::from(s.count)).sum::<u64>(), "sheet"), provider.name());
        let planner = integ.work_orders == WorkOrders::Planner;
        // F42: a nest report for each job sent.
        let reported: Vec<crate::jobfile::JobFile> = jobs.iter().map(|&i| self.job_file_at(i)).collect();
        let unit = self.cfg.nesting.units;
        let task = Task::spawn(what, move || {
            let c = Self::connector_for(&integ, &session)?;
            let mut link = link;
            let mut found = vec![];
            // F22: with planner-made work orders the app never makes one; it
            // finds the planner's work order holding these job operations.
            if planner && link.work_order.is_none() {
                let a = erp::find_work_order(c.as_ref(), &link.operation_id, &ops)?;
                match a.found {
                    Some(w) => {
                        found.push(format!("Found the planner's work order {} for this job.", w.label()));
                        if a.missing > 0 {
                            found.push(format!("{} of the job's {} job operation(s) aren't on it; their parts are still in the nest.", a.missing, ops.len()));
                        }
                        link.work_order = Some(w);
                    }
                    None if a.several.is_empty() => return Err(format!("No work order holds this job's work yet. The planner makes it in {}; send again once it exists.", integ.provider.name())),
                    None => return Err(format!("This job's work is on several work orders ({}). Open each from the Work orders list and nest it on its own.", a.several.join(", "))),
                }
            }
            let mut r = c.send_nest(&name, &link, &ops, &report)?;
            r.issues.splice(0..0, found);
            if let (None, Some(w)) = (&r.error, &r.work_order) {
                let files: Result<Vec<_>, String> = reported.iter().map(|j| crate::engine::nestreport::file(j, unit)).collect();
                r.reports = Some(files.and_then(|f: Vec<(String, Vec<u8>)>| c.attach_reports(w, &f).map(|()| f.len())));
            }
            Ok(r)
        });
        let also: Vec<(usize, String)> = jobs.iter().filter(|&&i| i != self.cur_job).map(|&i| (i, self.jobs[i].name.clone())).collect();
        let marks = std::iter::once(self.cur_job).chain(also.iter().map(|a| a.0)).map(|i| erp::nest_mark(&self.jobs[i].parts, &self.jobs[i].result.sheets, &self.jobs[i].result.formats)).collect();
        self.erp.send = Some((task, SendFor { job: self.cur_job, name: self.job_name.clone(), also, marks }));
    }

    fn erp_sent(&mut self, to: SendFor, r: Result<SendResult, String>) {
        match r {
            Ok(r) => {
                let link = if to.job == self.cur_job && to.name == self.job_name { self.erp_job.as_mut() } else { self.jobs.get_mut(to.job).filter(|j| j.name == to.name).and_then(|j| j.erp.as_mut()) };
                let provider = self.erp.provider;
                if let Some(l) = link {
                    if r.work_order.is_some() {
                        l.work_order = r.work_order.clone();
                    }
                    if r.error.is_none() {
                        l.sent = Some(crate::shared::now_secs());
                        l.sent_nest = to.marks.first().cloned().unwrap_or_default();
                    }
                } else if to.job == self.cur_job && to.name == self.job_name {
                    self.erp_job = Some(ErpJob { provider, material_id: String::new(), material_name: String::new(), operation_id: String::new(), operation_name: String::new(), work_order: r.work_order.clone(), sent: r.error.is_none().then(crate::shared::now_secs), sent_nest: to.marks.first().cloned().unwrap_or_default(), sheet_item: String::new(), sheet_sizes: vec![], step_materials: vec![], papers: vec![], papers_dir: String::new(), past: false });
                }
                // The step's other materials went in the same nest (F36).
                if r.error.is_none() {
                    for ((i, name), mark) in to.also.iter().zip(to.marks.iter().skip(1)) {
                        let l = if *i == self.cur_job && *name == self.job_name { self.erp_job.as_mut() } else { self.jobs.get_mut(*i).filter(|j| &j.name == name).and_then(|j| j.erp.as_mut()) };
                        if let Some(l) = l {
                            l.sent = Some(crate::shared::now_secs());
                            l.sent_nest = mark.clone();
                        }
                    }
                }
                self.store_job();
                // F47: the next job of the material starts with this size.
                if r.error.is_none() {
                    for i in std::iter::once(to.job).chain(to.also.iter().map(|a| a.0)) {
                        let Some(j) = self.jobs.get(i) else { continue };
                        let size = j.result.sheets.iter().zip(&j.result.formats).find(|(s, f)| !s.is_empty() && !f.remnant).map(|(_, f)| (f.w, f.h));
                        if let (Some(l), Some((w, h))) = (&j.erp, size) {
                            self.cfg.integration_mut(l.provider).used_size(&l.material_id, w, h);
                        }
                    }
                }
                let wo = r.work_order.as_ref().map_or(String::new(), |w| w.label());
                let report = match &r.reports {
                    Some(Ok(1)) => ", with its nest report",
                    Some(Ok(n)) if *n > 1 => ", with its nest reports",
                    _ => "",
                };
                match &r.error {
                    None => {
                        let whose = if to.also.is_empty() { if to.name.starts_with(&wo) { "the nest".into() } else { format!("{}'s nest", to.name) } } else { format!("one nest for {} materials", to.also.len() + 1) };
                        let mut msg = format!("{} {whose} on work order {wo}{report}", if r.created { "Made a work order and stored" } else { "Stored" });
                        // F41: stored, but of no use to the system as it is.
                        if !r.faults.is_empty() {
                            msg.push_str(&format!(", but {} can't track or cost it: {}", provider.name(), r.faults[0].trim_end_matches('.')));
                            if r.faults.len() > 1 {
                                msg.push_str(&format!(" (and {} more)", r.faults.len() - 1));
                            }
                        }
                        // F42: the nest is there without its PDF.
                        if let Some(Err(e)) = &r.reports {
                            msg.push_str(&format!("{} its nest report isn't attached: {}", if r.faults.is_empty() { ", but" } else { ". Also," }, e.trim_end_matches('.')));
                        }
                        if !r.issues.is_empty() {
                            msg.push_str(&format!(" · {}", design::count(r.issues.len(), "remark")));
                        } else {
                            msg.push('.');
                        }
                        self.erp_say(msg, r.faults.is_empty() && !matches!(r.reports, Some(Err(_))));
                    }
                    Some(e) => self.erp_say(e.clone(), false),
                }
                self.erp.attention = !r.issues.is_empty();
                self.erp.notes.extend(r.faults);
                self.erp.notes.extend(r.issues);
                self.status = self.erp.msg.clone();
                // Said on the card beside the sheets of the job it is about.
                self.on_card = (self.erp.msg_ok && to.job == self.cur_job).then(|| self.status.clone());
                // The group list changes once work is nested.
                self.erp.loaded = false;
            }
            Err(e) => {
                self.erp_say(e, false);
                self.status = self.erp.msg.clone();
            }
        }
        self.erp.said = Some((to.name, self.erp.msg.clone(), self.erp.msg_ok));
    }

    /// F44: where the open job's nest stands with its order system. None
    /// when it has nothing to send there: no order parts nested, the link
    /// switched off, or a job that is never sent (AG14, AG16).
    pub fn erp_nest_sent(&self) -> Option<NestSent> {
        if !self.erp_can_send() {
            return None;
        }
        let link = self.erp_job.as_ref();
        if link.is_some_and(|l| l.past || l.work_order.as_ref().is_some_and(|w| w.id.starts_with(crate::engine::practice::ID))) {
            return None;
        }
        if !self.cfg.integration(self.erp_provider()).enabled {
            return None;
        }
        if self.erp.send.as_ref().is_some_and(|(_, to)| to.name == self.job_name || to.also.iter().any(|a| a.1 == self.job_name)) {
            return Some(NestSent::Sending);
        }
        Some(match link.filter(|l| l.sent.is_some()) {
            None => NestSent::No,
            Some(l) if l.sent_nest.is_empty() || l.sent_nest == erp::nest_mark(&self.parts, &self.result.sheets, &self.result.formats) => NestSent::Yes,
            Some(_) => NestSent::Changed,
        })
    }

    /// The order system the open job's parts are for.
    pub fn erp_provider(&self) -> Provider {
        self.parts.iter().find_map(|p| p.erp.first()).map_or(self.erp.provider, |d| d.provider)
    }

    /// F46: the Export review's line for the order system; None on a job
    /// with nothing to send. `problems`: the sheets can't be cut as they are.
    /// `was`: the tick as it stood when the review is built again.
    pub fn erp_export_offer(&self, problems: bool, was: Option<bool>) -> Option<SendOffer> {
        let state = self.erp_nest_sent()?;
        let name = self.erp_provider().name();
        let link = self.erp_job.as_ref();
        // F36: the step's materials go together, or none does.
        let nested = |i: usize| if i == self.cur_job { &self.result } else { &self.jobs[i].result }.sheets.iter().any(|s| !s.is_empty());
        let of = |i: usize| if i == self.cur_job { link } else { self.jobs[i].erp.as_ref() };
        let open = self.erp_material_jobs();
        let materials = link.filter(|l| l.work_order.is_some()).map_or(&[][..], |l| &l.step_materials[..]);
        let missing: Vec<&str> = materials.iter().filter(|m| !open.iter().any(|&i| nested(i) && of(i).is_some_and(|l| l.material_id == m.0))).map(|m| m.1.as_str()).collect();
        let waits = if problems {
            Some("Waits until the sheets have no overlaps.".to_string())
        } else if self.erp.send.is_some() {
            Some("Another nest is being sent.".to_string())
        } else if materials.len() > 1 && !missing.is_empty() {
            Some(format!("Waits for {}: {name} keeps one nest for the whole step, so its materials go together.", missing.join(", ")))
        } else {
            None
        };
        let line = waits.clone().unwrap_or_else(|| {
            let order = link.and_then(|l| l.work_order.as_ref()).map(|w| w.label());
            match order {
                _ if state == NestSent::Yes => format!("{name} has these sheets. Tick to send them again."),
                Some(w) if materials.len() > 1 => format!("{} materials together. Replaces any nest on {w}.", materials.len()),
                Some(w) => format!("Replaces any nest on {w}."),
                None if self.cfg.integration(self.erp_provider()).work_orders == WorkOrders::Planner => "On the planner's work order for these parts.".into(),
                None => "Makes the work order.".into(),
            }
        });
        Some(SendOffer { on: waits.is_none() && was.unwrap_or(state != NestSent::Yes), name, line, waits: waits.is_some() })
    }

    /// F44: the Send nest card shows beside the sheets on its own.
    pub fn erp_card_shows(&self) -> bool {
        self.erp.card && self.erp_nest_sent().is_some()
    }

    /// F44: the open job's last send went wrong: what it said.
    fn erp_send_fault(&self) -> Option<&String> {
        self.erp.said.as_ref().filter(|s| s.0 == self.job_name && !s.2).map(|s| &s.1)
    }

    /// F44: the order system has these sheets and nothing is wrong with them.
    pub fn erp_nest_is_in(&self) -> bool {
        self.erp_nest_sent() == Some(NestSent::Yes) && self.erp_send_fault().is_none()
    }

    /// F44: where the send stands, beside the sheets: under Programs written,
    /// and in a card of its own after Send nest in the ribbon. `told`: the
    /// card's title says the system has the nest.
    pub fn erp_send_state(&self, ui: &mut egui::Ui, told: bool) {
        let Some(state) = self.erp_nest_sent() else { return };
        let name = self.erp_provider().name();
        let t = th();
        let order = self.erp_job.as_ref().and_then(|l| l.work_order.as_ref());
        if !told {
            let (text, col) = match &state {
                NestSent::Sending => (format!("Sending to {name}…"), t.text_dim),
                NestSent::Yes => (format!("✔ {name} has this nest"), t.ok_fg),
                NestSent::Changed => (format!("⚠ The sheets changed since they were sent to {name}"), t.warn_fg),
                NestSent::No => (format!("This nest isn't in {name} yet"), t.text),
            };
            ui.horizontal(|ui| {
                if state == NestSent::Sending {
                    ui.add(egui::Spinner::new());
                }
                ui.add(egui::Label::new(design::heading(ui, text, 13.0).color(col)).wrap());
            });
        }
        if let Some(w) = order {
            ui.add(egui::Label::new(design::secondary(format!("Work order {}", w.title()))).truncate());
        }
        if state != NestSent::Sending && let Some(why) = self.erp_send_fault() {
            ui.add(egui::Label::new(design::secondary(why).color(t.warn_fg)).wrap());
        }
    }

    /// F44, F49: what to do next: send the nest, or once the system has it
    /// go on to the next work order. `folder`: the programs just written.
    pub fn erp_send_buttons(&mut self, ui: &mut egui::Ui, folder: Option<&std::path::Path>) {
        let Some(state) = self.erp_nest_sent() else { return };
        let name = self.erp_provider().name();
        let link = self.erp_job.as_ref().filter(|l| l.work_order.is_some());
        let materials = link.map_or(0, |l| l.step_materials.len());
        let bad = self.erp_send_fault().is_some();
        let planner = self.cfg.integration(self.erp_provider()).work_orders == WorkOrders::Planner;
        let tip = match (link.is_some(), planner) {
            (true, _) => "Stores the sheets, the quantities of each order and the nest report on the work order, in place of any sent before.",
            (false, true) => "Finds the planner's work order for these parts and stores the sheets, quantities and nest report on it.",
            (false, false) => "Makes the work order and stores the sheets, quantities and nest report on it.",
        };
        let is_in = self.erp_nest_is_in();
        let label = match state {
            _ if bad || state != NestSent::No => "Send again".to_string(),
            _ if materials > 1 => format!("Send {materials} materials to {name}"),
            _ => format!("Send to {name}"),
        };
        ui.horizontal_wrapped(|ui| {
            let free = self.erp.send.is_none();
            // ui-check sheets-machining after_export_the_nest_is_sent_from_the_card_and_a_later_change_is_said
            let send = |ui: &mut egui::Ui| ui.add_enabled_ui(free, |ui| design::named_action(ui, "Send nest", &label, !is_in)).inner.on_hover_text(tip).on_disabled_hover_text("Another job is being sent.").clicked();
            let mut sent = state != NestSent::Sending && !is_in && send(ui);
            // ui-check sheets-machining after_export_the_nest_is_sent_from_the_card_and_a_later_change_is_said
            if is_in && design::primary(ui, "Next work order", true).on_hover_text(format!("The work orders in {name}, those to nest first.")).clicked() {
                self.erp_next();
            }
            if let Some(dir) = folder && action_button(ui, "Open folder", Icon::Folder).clicked() {
                crate::open_folder(dir);
            }
            sent |= is_in && send(ui);
            if sent {
                self.erp_send();
            }
            if state != NestSent::Sending && bad && ui.button("Details…").on_hover_text("The order window: this job's work order, its stock item and everything the send said.").clicked() {
                self.open_erp(self.erp_provider());
            }
        });
    }

    /// F49: on to the next work order: the list, read again, from its top.
    fn erp_next(&mut self) {
        self.open_erp(self.erp_provider());
        self.erp.tab = if self.integ().work_orders == WorkOrders::Planner { ErpTab::WorkOrders } else { ErpTab::Waiting };
        self.erp.to_top = true;
        if self.erp.load.is_none() {
            self.erp_refresh();
        }
    }

    /// Collect finished background requests (every frame).
    fn erp_poll(&mut self, ctx: &egui::Context) {
        let mut busy = false;
        if let Some(r) = Task::done(&mut self.erp.check, &mut busy) {
            self.erp.connection.finish(r);
        }
        if let Some(r) = Task::done(&mut self.erp.stations_task, &mut busy) {
            match r {
                Ok(v) => {
                    self.erp.stations_msg = format!("✔ {} · {} marked nestable", design::count(v.len(), "operation"), v.iter().filter(|s| s.nestable).count());
                    self.erp.station_info = v;
                }
                Err(e) => self.erp.stations_msg = format!("✖ {e}"),
            }
        }
        if let Some(r) = Task::done(&mut self.erp.load, &mut busy) {
            match r {
                Ok((g, result)) => {
                    self.erp.groups = g;
                    self.erp.search_result = result;
                    self.erp.loaded = true;
                    if !self.erp.requested_search.is_empty() {
                        let integ = self.integ();
                        let orders = !self.erp_wo_rows(&integ).is_empty();
                        let waiting = !self.erp_waiting_groups(&integ).is_empty();
                        if orders && erp::order_number(&self.erp.requested_search).is_some() {
                            self.erp.tab = ErpTab::WorkOrders;
                        } else if orders != waiting {
                            self.erp.tab = if waiting { ErpTab::Waiting } else { ErpTab::WorkOrders };
                        }
                    }
                    self.erp.sel_group = self.erp.sel_group.min(self.erp.groups.len().saturating_sub(1));
                    let keep: BTreeSet<(String, String)> = self.erp.groups.iter().flat_map(|g| g.open.iter().map(|o| (o.job.id.clone(), o.op_id.clone()))).collect();
                    self.erp.picked.retain(|k| keep.contains(k));
                }
                Err(e) => {
                    self.erp.groups.clear();
                    self.erp.search_result = JobSearch::default();
                    self.erp.picked.clear();
                    self.erp_say(e, false);
                    self.erp.notes.clear();
                    self.erp.loaded = true;
                }
            }
        }
        if let Some(r) = Task::done(&mut self.erp.unlisted_task, &mut busy) {
            self.erp.unlisted = r;
        }
        if let Some(r) = Task::done(&mut self.erp.import, &mut busy) {
            match r {
                Ok(im) => {
                    if self.erp_make_job(im) {
                        self.erp_to_sheets();
                    }
                }
                Err(e) => {
                    self.erp_say(e, false);
                    self.erp.notes.clear();
                }
            }
        }
        if let Some((t, _)) = &self.erp.send {
            busy = true;
            if let Some(r) = t.poll() {
                let (_, to) = self.erp.send.take().expect("checked");
                self.erp_sent(to, r);
            }
        }
        if busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }

    // ---------------------------------------------------------------------
    // Ribbon, window, settings page.
    // ---------------------------------------------------------------------

    /// Jobs ribbon group: one button per system in use, and Send nest.
    pub fn ribbon_erp(&mut self, ui: &mut egui::Ui) {
        let on: Vec<Provider> = self.cfg.integrations.iter().filter(|i| i.enabled).map(|i| i.provider).collect();
        if on.is_empty() {
            return;
        }
        ribbon_group(ui, "ERP / MES", |ui| {
            for p in on {
                if ribbon_button(ui, Icon::WorkOrders, &format!("{}\njobs", p.name()), self.erp.open && self.erp.provider == p, true, format!("Work waiting to be nested in {} — import it as a job", p.name())).clicked() {
                    if self.erp.open && self.erp.provider == p {
                        self.erp.open = false;
                    } else {
                        self.open_erp(p);
                    }
                }
            }
            let tip = if self.erp_can_send() { "Store the open job's nest on its work order (made the first time)" } else { "Import a job from the ERP and nest it first" };
            if ribbon_button(ui, Icon::Export, "Send\nnest", false, self.erp_can_send() && self.erp.send.is_none(), tip).clicked() {
                self.erp_send();
                self.erp.open = true;
            }
        });
    }

    /// F44: the tip of Send nest beside Export CNC; None on a job with
    /// nothing for an order system, where the button isn't shown.
    pub fn send_nest_tip(&self) -> Option<String> {
        let name = self.erp_provider().name();
        Some(match self.erp_nest_sent()? {
            NestSent::No => format!("Store these sheets, their quantities and the nest report on the work order in {name}"),
            NestSent::Sending => format!("Sending to {name}…"),
            NestSent::Yes => format!("{name} has this nest. Shows its work order, and can send it again."),
            NestSent::Changed => format!("The sheets changed since they were sent to {name}: send them again"),
        })
    }

    /// F44: Send nest beside Export CNC. Sheets the order system has already
    /// aren't sent twice by the same press: the card offers that.
    pub fn send_nest_here(&mut self) {
        if matches!(self.erp_nest_sent(), Some(NestSent::No | NestSent::Changed)) && self.erp.send.is_none() {
            self.erp_send();
        }
        self.erp.card = true;
    }

    pub fn erp_window(&mut self, ctx: &egui::Context) {
        self.erp_poll(ctx);
        if !self.erp.open {
            return;
        }
        let mut open = !crate::design::escape(ctx, "erp_window");
        let name = self.erp.provider.name();
        design::window(ctx, "erp_window", format!("{name} · Work to nest"), [1100.0, 730.0], [652.0, 370.0])
            .open(&mut open)
            .vscroll(true)
            .show(ctx, |ui| {
                design::window_body(ui);
                self.erp_window_body(ui);
            });
        if !open {
            self.erp.open = false;
        }
    }

    /// Work on this operation is listed: one of ours (F20), and the
    /// machine chosen at the top of the window, if any.
    fn erp_shows(&self, integ: &Integration, op_id: &str) -> bool {
        integ.ours(op_id) && (self.erp.machine_filter.is_empty() || integ.station_machine(op_id) == Some(self.erp.machine_filter.as_str()))
    }

    /// Work-order steps listed, those to nest first (F49): (group, nest)
    /// indexes. A work order's number typed in the search is that one.
    fn erp_wo_rows(&self, integ: &Integration) -> Vec<(usize, usize)> {
        let mut v = vec![];
        for (gi, g) in self.erp.groups.iter().enumerate() {
            if !self.erp_shows(integ, &g.operation.id) {
                continue;
            }
            for (ni, n) in g.nests.iter().enumerate() {
                if self.erp.show_finished || !n.finished() {
                    v.push((gi, ni));
                }
            }
        }
        let nest = |&(gi, ni): &(usize, usize)| &self.erp.groups[gi].nests[ni];
        if let Some(n) = erp::order_number(&self.erp.filter.search).filter(|n| v.iter().any(|r| nest(r).number == Some(*n))) {
            v.retain(|r| nest(r).number == Some(n));
        }
        v.sort_by_key(|r| (nest(r).finished(), nest(r).nested));
        v
    }

    /// Groups with work waiting for a work order.
    fn erp_waiting_groups(&self, integ: &Integration) -> Vec<usize> {
        (0..self.erp.groups.len()).filter(|&k| !self.erp.groups[k].open.is_empty() && self.erp_shows(integ, &self.erp.groups[k].operation.id)).collect()
    }

    fn erp_window_body(&mut self, ui: &mut egui::Ui) {
        let t = th();
        let name = self.erp.provider.name();
        let integ = self.integ();
        let rows = self.erp_wo_rows(&integ);
        let waiting = self.erp_waiting_groups(&integ);
        let n_wait: usize = waiting.iter().map(|&k| self.erp.groups[k].open.len()).sum();
        // F20: changing the selected machine filters the loaded list.
        // Only a server filter, Enter or Refresh requests new work.
        let mut refresh = false;
        design::form_spacing(ui);
        if std::mem::take(&mut self.erp.to_top) {
            // Above the first row, so the window's margin shows too.
            ui.scroll_to_rect(egui::Rect::from_min_size(ui.cursor().min - egui::vec2(0.0, 40.0), egui::Vec2::ZERO), Some(egui::Align::TOP));
        }
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.erp.tab, ErpTab::WorkOrders, design::heading(ui, format!("Work orders  {}", rows.len()), 14.0));
            ui.selectable_value(&mut self.erp.tab, ErpTab::Waiting, design::heading(ui, format!("Waiting for a work order  {n_wait}"), 14.0));
            ui.separator();
            refresh |= ui.add_enabled_ui(self.erp.load.is_none(), |ui| action_button(ui, "Refresh", Icon::Refresh).clicked()).inner;
            if ui.button("Settings…").on_hover_text("Connector, work stations, reporting and units").clicked() {
                self.open_settings(crate::settings_ui::Section::Integrations);
            }
        });
        design::surface().inner_margin(9).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let w = (ui.available_width() * 0.36).clamp(218.0, 340.0);
                refresh |= design::search(ui, &mut self.erp.filter.search, "Job, customer, item or work order", w);
                refresh |= self.erp.filter.search.trim().is_empty() && !self.erp.requested_search.is_empty();
                let mut machines: Vec<&str> = integ.stations.iter().chain(&integ.equipment).map(|s| s.machine.as_str()).collect();
                machines.sort_unstable();
                machines.dedup();
                if !machines.is_empty() || !self.erp.machine_filter.is_empty() {
                    let shown = if self.erp.machine_filter.is_empty() { "All my machines" } else { &self.erp.machine_filter };
                    egui::ComboBox::from_id_salt("erp_machine").width(166.0).truncate().selected_text(shown.to_string()).show_choices(ui, |ui| {
                        ui.selectable_value(&mut self.erp.machine_filter, String::new(), "All my machines");
                        for m in machines { ui.selectable_value(&mut self.erp.machine_filter, m.into(), m); }
                    }).response.accessible_name("Filter by machine");
                }
                refresh |= ui.checkbox(&mut self.erp.filter.flat_only, "Sheet & plate").changed();
                if self.erp.tab == ErpTab::WorkOrders {
                    ui.checkbox(&mut self.erp.show_finished, "Finished too");
                }
            });
        });
        let tasks: Vec<&String> = [self.erp.load.as_ref().map(|t| &t.what), self.erp.import.as_ref().map(|t| &t.what), self.erp.send.as_ref().map(|t| &t.0.what)].into_iter().flatten().collect();
        if !tasks.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for task in tasks {
                    ui.add(egui::Spinner::new());
                    ui.label(RichText::new(task).color(t.text_dim));
                }
            });
        }
        if refresh {
            self.erp_refresh();
        }
        if self.erp.filter.search.trim() != self.erp.requested_search {
            ui.label(design::secondary("Press Enter to search. Use J-1001 for a job or WO-1001 for a work order."));
        }
        if self.erp.load.is_some() {
            return;
        }
        if let Some(warning) = &self.erp.search_result.warning {
            design::message(ui, Tone::Warning, warning);
        }
        for job in &self.erp.search_result.jobs {
            let number = job.number.map(|n| n.to_string()).unwrap_or_default();
            let name = if number.is_empty() || number == job.name { job.name.clone() } else { format!("{number} · {}", job.name) };
            ui.label(design::heading(ui, format!("Job {name}  ·  {}", status_label(&job.status)), 14.0));
        }
        if !self.erp.search_result.jobs.is_empty() && rows.is_empty() && waiting.is_empty() {
            design::message(ui, Tone::Info, "No cutting steps for this job match the current filters. Check the machine, Sheet & plate and Finished too.");
        }
        if !integ.is_mapped() {
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Map work stations…").clicked() {
                    self.open_settings_at(crate::settings_ui::Section::Integrations, "Work stations");
                }
                ui.label(design::secondary(format!("Showing all {name} operations. Map machines to narrow the queue.")));
            });
        }
        if !self.erp.msg.is_empty() {
            ui.add_space(4.0);
            let tone = if !self.erp.msg_ok || self.erp.attention { Tone::Warning } else { Tone::Good };
            let (bg, fg) = tone.colors();
            egui::Frame::new().fill(bg).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(design::heading(ui, &self.erp.msg, 13.0).color(fg)).wrap());
                if !self.erp.notes.is_empty() {
                    egui::CollapsingHeader::new(design::secondary(design::count(self.erp.notes.len(), "detail")).color(fg))
                        .id_salt(("erp_notes", &self.erp.msg)).show(ui, |ui| {
                        for n in &self.erp.notes {
                            ui.add(egui::Label::new(design::secondary(format!("• {n}")).color(fg)).wrap());
                        }
                    });
                }
            });
        }
        self.erp_unlisted(ui, &integ);
        ui.add_space(6.0);
        self.erp_job_card(ui);
        ui.add_space(6.0);
        if self.erp.groups.is_empty() && !self.erp.loaded {
            design::message(ui, Tone::Info, "Check the connector in Settings, then refresh to load work.");
            return;
        }
        if !self.erp.search_result.jobs.is_empty() && rows.is_empty() && waiting.is_empty() {
            return;
        }
        match self.erp.tab {
            ErpTab::WorkOrders => self.erp_work_orders(ui, &integ, &rows),
            ErpTab::Waiting => self.erp_waiting(ui, &integ, &waiting),
        }
    }

    /// F43: the unlisted work on this shop's operations that the search takes.
    fn erp_unlisted_rows(&self, integ: &Integration) -> Vec<&Unlisted> {
        self.erp.unlisted.iter().flatten().filter(|u| self.erp_shows(integ, &u.operation.id) && self.erp.search_result.matches_missing(u, &self.erp.filter.search)).collect()
    }

    /// F43: jobs to cut that the system leaves out of both lists, and what
    /// to put right there.
    fn erp_unlisted(&self, ui: &mut egui::Ui, integ: &Integration) {
        let name = integ.provider.name();
        if let Err(e) = &self.erp.unlisted {
            ui.add_space(4.0);
            ui.add(egui::Label::new(design::secondary(format!("Couldn't check {name} for jobs missing from these lists: {e}"))).wrap());
            return;
        }
        let rows = self.erp_unlisted_rows(integ);
        if rows.is_empty() {
            return;
        }
        ui.add_space(4.0);
        let (bg, fg) = Tone::Warning.colors();
        egui::Frame::new().fill(bg).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let title = format!("{} missing from these lists: no material on the cutting step in {name}", design::count(rows.len(), "job step"));
            egui::CollapsingHeader::new(design::heading(ui, title, 13.0).color(fg)).id_salt("erp_unlisted").show(ui, |ui| {
                ui.add(egui::Label::new(design::secondary(format!("In {name}, open the item's routing and set its material to be used at the cutting step. A job already made needs the same on the job. Then refresh.")).color(fg)).wrap());
                egui::ScrollArea::vertical().id_salt("erp_unlisted_rows").max_height(150.0).show(ui, |ui| {
                    for u in rows {
                        ui.add(egui::Label::new(design::secondary(format!("{}  ·  {} × {}  ·  {}", u.job.name, u.qty, u.item, u.why())).color(fg)).wrap());
                    }
                });
            });
        });
    }

    /// The planner's work orders on this shop's operations.
    fn erp_work_orders(&mut self, ui: &mut egui::Ui, integ: &Integration, rows: &[(usize, usize)]) {
        if rows.is_empty() {
            let who = if integ.work_orders == WorkOrders::Planner { format!(" The planner makes them in {}.", integ.provider.name()) } else { String::new() };
            design::message(ui, Tone::Info, &format!("No work orders match these filters.{who} Check the waiting list or change the filters."));
            return;
        }
        let mut open: Option<(usize, usize)> = None;
        // Keep the order, material, state and action together. Long names
        // wrap within their column without moving the action off screen.
        let can_open = self.erp.import.is_none();
        for &(gi, ni) in rows {
            let g = &self.erp.groups[gi];
            let n = &g.nests[ni];
            let order = n.step();
            let is_open = self.erp_job_for_step(&n.op_id, &g.material.id).is_some();
            let (label, tip) = if is_open {
                ("Switch to it", "Show the open job for this work order")
            } else if n.nested {
                ("Nest again", "Sending a new nest replaces the existing nest on this work order")
            } else {
                ("Open as job", "Fetch the parts and drawings into a new job")
            };
            design::surface().inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let w = ui.available_width() - 24.0;
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(w * 0.21);
                        ui.add(egui::Label::new(design::heading(ui, order.label(), 15.0)).wrap());
                        let tone = match n.status.as_str() {
                            "needsReview" => Tone::Warning,
                            "cancelled" => Tone::Danger,
                            "complete" | "approved" => Tone::Good,
                            _ => Tone::Info,
                        };
                        design::badge(ui, tone, status_label(&n.status));
                    });
                    ui.vertical(|ui| {
                        ui.set_width(w * 0.36);
                        ui.add(egui::Label::new(design::heading(ui, &g.material.name, 14.0)).wrap());
                        // F48: what the work order's name says besides its number.
                        let place = format!("{}  ·  {}", g.operation.name, integ.station_machine(&g.operation.id).unwrap_or("No machine mapped"));
                        let about = if order.about().is_empty() { &place } else { order.about() };
                        ui.add(egui::Label::new(design::secondary(about)).truncate()).on_hover_text(format!("{}\n{place}", order.name));
                    });
                    ui.vertical(|ui| {
                        ui.set_width((w * 0.43 - 126.0).max(95.0));
                        let on = integ.station_machine(&g.operation.id).filter(|_| !order.about().is_empty()).map_or(String::new(), |m| format!("  ·  {m}"));
                        if n.nested {
                            ui.label(format!("{}  ·  {}", design::count(n.sheets, "sheet"), design::count(n.parts, "part")));
                            ui.label(design::secondary(format!("{}  ·  {}:{:02}{on}", n.op_status, (n.machine_s / 60.0) as u64, (n.machine_s % 60.0) as u64)));
                        } else {
                            ui.label(design::heading(ui, "To nest", 13.5));
                            ui.label(design::secondary(format!("{}{on}", n.op_status)));
                        }
                    });
                    if design::named_button_sized(ui, "Open work order", label, can_open, egui::vec2(118.0, design::ACTION))
                        .on_hover_text(tip).on_disabled_hover_text("An import is in progress.").clicked() {
                        open = Some((gi, ni));
                    }
                });
            });
        }
        if let Some((gi, ni)) = open {
            self.erp_open_step(gi, ni);
        }
    }

    /// Job operations not on a work order yet, by material and operation.
    fn erp_waiting(&mut self, ui: &mut egui::Ui, integ: &Integration, waiting: &[usize]) {
        if waiting.is_empty() {
            design::message(ui, Tone::Info, "No operations are waiting for a work order. Check the filters or refresh the queue.");
            return;
        }
        if !waiting.contains(&self.erp.sel_group) {
            self.erp.sel_group = waiting[0];
            self.erp.picked.clear();
        }
        if integ.work_orders == WorkOrders::Planner {
            ui.label(design::secondary(format!("Import work to plan a nest now. Use Send nest once the planner creates the work order in {}.", integ.provider.name())));
        }
        let h = (ui.clip_rect().bottom() - ui.cursor().top() - 12.0).max(230.0);
        let rail = (ui.available_width() * 0.3).clamp(190.0, 294.0);
        ui.horizontal_top(|ui| {
            // Groups: one material on one operation.
            ui.vertical(|ui| {
                ui.set_width(rail);
                ui.label(design::caption(ui, format!("Material and operation  ·  {}", waiting.len())));
                egui::ScrollArea::vertical().id_salt("erp_groups").max_height(h - 20.0).show(ui, |ui| {
                    for &k in waiting {
                        let g = &self.erp.groups[k];
                        let sel = k == self.erp.sel_group;
                        let sub = format!("{} · {} waiting{}", g.operation.name, g.open.len(), if g.earliest_start.is_empty() { String::new() } else { format!(" · from {}", erp::day(&g.earliest_start)) });
                        if design::record(ui, &g.material.name, &sub, "", None, sel).clicked() && !sel {
                            self.erp.sel_group = k;
                            self.erp.picked.clear();
                        }
                    }
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                // Leave room for both column edges after scaling to pixels.
                ui.set_width((ui.available_width() - 2.0).max(1.0));
                self.erp_group_detail(ui, h);
            });
        });
    }

    fn erp_group_detail(&mut self, ui: &mut egui::Ui, h: f32) {
        let Some(g) = self.erp.groups.get(self.erp.sel_group) else { return };
        let top = ui.cursor().top();
        ui.horizontal_wrapped(|ui| {
            ui.label(design::heading(ui, &g.material.name, 15.0));
            ui.label(design::secondary(&g.operation.name));
        });
        let keys: Vec<_> = g.open.iter().map(|o| (o.job.id.clone(), o.op_id.clone())).collect();
        let picked = &mut self.erp.picked;
        let mut import = false;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Select all").on_hover_text("Select every operation in this material group").clicked() {
                picked.extend(keys.iter().cloned());
            }
            if ui.button("Clear").on_hover_text("Clear the selection in this group").clicked() { picked.clear(); }
            let n = keys.iter().filter(|k| picked.contains(*k)).count();
            let can = n > 0 && self.erp.import.is_none();
            let label = if n == 0 { "Import into a new job".into() } else { format!("Import {n} into a new job") };
            import = design::named_primary(ui, "Import into a new job", &label, can)
                .on_hover_text("Fetch the cut list and DXF drawings. Each part keeps its order details.")
                .on_disabled_hover_text(if n == 0 { "Select at least one job operation." } else { "An import is in progress." })
                .clicked();
        });
        // UX9: keep customer, item, quantity and both dates together. A
        // full record is one selection, even on a compact shop display.
        let height = (h - (ui.cursor().top() - top)).max(100.0);
        let list = egui::ScrollArea::vertical().id_salt(("erp_ops", self.erp.sel_group)).max_height(height)
            .auto_shrink([false, true]).show(ui, |ui| {
                for (o, key) in g.open.iter().zip(keys) {
                    let on = picked.contains(&key);
                    if ui.push_id(&key, |ui| waiting_pick(ui, o, on)).inner.clicked() {
                        if on { picked.remove(&key); } else { picked.insert(key); }
                    }
                }
            });
        fade_if_more(ui, &list);
        if import { self.erp_import(); }
    }

    /// UX9: this is a navigator for open jobs. It cannot import, nest
    /// or change which jobs make up the step in the send report (F36).
    fn erp_material_jobs(&self) -> Vec<usize> {
        let Some(active) = &self.erp_job else { return Vec::new() };
        let Some(step) = &active.work_order else { return Vec::new() };
        if active.past || step.id.is_empty() || step.op_id.is_empty() { return Vec::new(); }
        self.jobs.iter().enumerate().filter_map(|(i, job)| {
            let link = if i == self.cur_job { active } else { job.erp.as_ref()? };
            let other = link.work_order.as_ref()?;
            (!link.past && link.provider == active.provider && other.id == step.id && other.op_id == step.op_id).then_some(i)
        }).collect()
    }

    fn erp_sheet_setup(&mut self) {
        self.switch_workspace(crate::Workspace::Cutting2D);
        self.screen = crate::Screen::Nesting;
        self.tab = crate::Tab::Sheet;
        self.erp.open = false;
    }

    /// The open job's link: where it came from, its work order, Send nest.
    fn erp_job_card(&mut self, ui: &mut egui::Ui) {
        let from_erp = self.parts.iter().filter(|p| !p.erp.is_empty()).count();
        let planner = self.integ().work_orders == WorkOrders::Planner;
        let order = self.erp_job.as_ref().and_then(|l| l.work_order.clone());
        let related = self.erp_material_jobs();
        let materials = self.erp_job.as_ref().filter(|l| l.work_order.is_some()).map_or(0, |l| l.step_materials.len());
        let busy = self.erp.send.is_some();
        let can_send = self.erp_can_send();
        let mut show_job = None;
        let mut setup = false;
        let mut send = false;
        let mut forget = false;
        let material = self.erp_job.as_ref().map_or(String::new(), |l| l.material_name.clone());
        // A work order's one job goes by its number: its material says more.
        let short = order.as_ref().and_then(|w| self.job_name.strip_prefix(&w.label())).map(str::trim)
            .map(|s| if s.is_empty() { &material } else { s }).filter(|s| !s.is_empty()).unwrap_or(&self.job_name).to_string();
        design::surface().inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(design::heading(ui, format!("Open job  ·  {short}"), 14.0)).on_hover_text(&self.job_name);
                if from_erp == 0 {
                    let next = match self.erp.tab {
                        ErpTab::WorkOrders => "Open a work order below to start a linked job.",
                        ErpTab::Waiting => "Select operations below and import them to start a linked job.",
                    };
                    ui.label(design::secondary(format!("No ERP parts. {next}")));
                } else if let Some(w) = &order {
                    design::badge(ui, Tone::Info, &format!("Work order {}", w.label())).on_hover_text(&w.name);
                } else {
                    design::badge(ui, Tone::Neutral, if planner { "Waiting for planner" } else { "No work order yet" });
                }
            });
            if from_erp == 0 { return; }
            ui.horizontal_wrapped(|ui| {
                let placed = self.total_placed();
                let mut line = format!("{}  ·  {}  ·  {placed} placed", design::count(from_erp, "ERP part type"), design::count(self.sheets_cut(), "sheet"));
                if let Some(l) = &self.erp_job {
                    for detail in [&l.material_name, &l.operation_name] {
                        if !detail.is_empty() && !self.job_name.contains(detail) && *detail != short { line.push_str(&format!("  ·  {detail}")); }
                    }
                }
                ui.label(design::secondary(line));
                if !can_send {
                    design::badge(ui, Tone::Warning, "Needs nesting");
                } else if self.stale {
                    design::badge(ui, Tone::Warning, "Check nests").on_hover_text("Parts changed since nesting. Sending uses the sheets as they are now.");
                }
            });
            ui.horizontal_wrapped(|ui| {
                if related.len() > 1 {
                    design::menu(ui, "Material jobs", |ui| {
                        ui.set_width((ui.ctx().content_rect().width() - 80.0).clamp(260.0, 396.0));
                        design::menu_header(ui, "Open materials on this step");
                        egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height() * 0.42).min(400.0)).show(ui, |ui| {
                            for &i in &related {
                                let job = &self.jobs[i];
                                let (link, name, result, stale) = if i == self.cur_job {
                                    (&self.erp_job, &self.job_name, &self.result, self.stale)
                                } else {
                                    (&job.erp, &job.name, &job.result, job.stale)
                                };
                                let material = link.as_ref().map_or("", |l| l.material_name.as_str());
                                let count = crate::nest::sheets_cut(&result.formats, result.sheets.len());
                                let state = if count == 0 { "Needs nesting".into() } else if stale { "Check nests".into() } else { design::count(count, "sheet") };
                                if design::record(ui, material, name, &state, None, i == self.cur_job).clicked() {
                                    show_job = Some(i);
                                    ui.close();
                                }
                            }
                        });
                    }).response.on_hover_text("Switch to another open job on this work-order step.");
                }
                setup = ui.button("Open sheet nests").on_hover_text("Set the sheet size and review nesting for this job.").clicked();
                if self.erp_job.is_some() {
                    ui.label("Sheet stock item");
                    let mut item = self.erp_job.as_ref().map_or(String::new(), |l| l.sheet_item.clone());
                    if ui.add(egui::TextEdit::singleline(&mut item).id_salt(("stock_item", self.cur_job)).desired_width(160.0).hint_text("Found by size"))
                        .on_hover_text("Leave empty to use the ERP stock item of this material and sheet size. Type an item number to use another.").changed()
                        && let Some(link) = self.erp_job.as_mut()
                    {
                        link.sheet_item = item;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                // F36: a step cut from several materials is sent whole.
                let label = if materials > 1 { format!("Send {materials} materials together") }
                    else if order.is_some() { "Send to work order".into() }
                    else if planner { "Find work order and send".into() }
                    else { "Create work order and send".into() };
                // F49: sent and unchanged, sending isn't the next thing to do.
                send = if self.erp_nest_is_in() { design::named_button_sized(ui, "Send nest", "Send again", !busy, egui::vec2(0.0, design::ACTION)) }
                    else { design::named_primary(ui, "Send nest", &label, can_send && !busy) }
                    .on_hover_text("Send the sheets, parts and quantities for each job operation to the work order.")
                    .on_disabled_hover_text(if busy { "Sending the nest…" } else { "Nest the imported job first." }).clicked();
                let forget_tip = if planner { "The next send looks for the planner's work order again. Use this if it was replaced in the ERP." }
                    else { "The next send creates a new work order. Use this if it was deleted in the ERP." };
                if order.is_some() {
                    forget = ui.add_enabled(materials <= 1 && !busy, egui::Button::new("Forget work order").small())
                        .on_hover_text(forget_tip).on_disabled_hover_text(if busy { "Wait for the current send to finish." }
                        else { "These materials must be sent together. If the planner replaced this order, open the new work order from the list." }).clicked();
                }
                if let Some(s) = self.erp_job.as_ref().and_then(|l| l.sent) {
                    let ago = crate::shared::now_secs().saturating_sub(s);
                    let time = if ago < 60 { "just now".into() } else if ago < 3600 { format!("{} min ago", ago / 60) }
                        else if ago < 86400 { format!("{} h ago", ago / 3600) } else { format!("{} ago", design::count(ago / 86400, "day")) };
                    ui.label(design::secondary(format!("Last sent {time}")));
                    if self.erp_nest_sent() == Some(NestSent::Changed) {
                        design::badge(ui, Tone::Warning, "Changed since").on_hover_text("The sheets are not the ones that were sent. Send again to replace them.");
                    }
                }
            });
        });
        if let Some(i) = show_job { self.open_job(i); }
        if setup { self.erp_sheet_setup(); }
        if send { self.erp_send(); }
        if forget {
            if let Some(l) = self.erp_job.as_mut() {
                l.work_order = None;
                l.sent = None;
            }
            self.store_job();
        }
    }

    /// Settings → ERP / MES.
    pub fn settings_integrations(&mut self, ui: &mut egui::Ui) {
        // Provider selection only takes a row when there is a choice.
        if Provider::ALL.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                for provider in Provider::ALL {
                    if ui.selectable_value(&mut self.erp.provider, provider, provider.name()).changed() {
                        self.erp.connection = ConnectionState::Untested;
                        self.erp.token_input.clear();
                    }
                }
            });
        }
        let p = self.erp.provider;
        let env = p.token_env();
        let env_val = std::env::var(env).ok();
        let env_set = env_val.as_deref().is_some_and(|v| !v.trim().is_empty());
        let mut test = false;
        card(ui, &format!("{} connector", p.name()), p.about(), |ui| {
            let i = self.cfg.integration_mut(p);
            row(ui, "Availability", |ui| {
                ui.checkbox(&mut i.enabled, "Show in the Jobs ribbon");
            });
            row(ui, "API address", |ui| {
                let url = egui::TextEdit::singleline(&mut i.base_url).desired_width(380.0).hint_text(p.default_url());
                if ui.add(url).accessible_name("API address").changed() { self.erp.connection = ConnectionState::Untested; }
            });
            row(ui, "API token", |ui| {
                let hint = if i.token_enc.is_empty() { "Paste a token" } else { "Paste a replacement token" };
                ui.add(egui::TextEdit::singleline(&mut self.erp.token_input).password(true).desired_width(240.0).hint_text(hint)).accessible_name("API token");
                let has = !self.erp.token_input.trim().is_empty();
                if cfg!(windows) {
                    if ui.add_enabled(has, egui::Button::new("Remember")).on_hover_text("Saved encrypted for your Windows account on this PC").clicked() {
                        match crate::settings::protect(self.erp.token_input.trim()) {
                            Ok(enc) => {
                                i.token_enc = enc;
                                // F37: the remembered token is the one used from now on.
                                self.erp.session_token.clear();
                                self.erp.token_input.clear();
                                self.erp.connection = ConnectionState::TokenNote("Token encrypted for this Windows account.".into());
                            }
                            Err(e) => self.erp.connection = ConnectionState::TokenError(e),
                        }
                    }
                }
                if ui.add_enabled(has, egui::Button::new("Use this session")).on_hover_text("Kept in memory until the app closes").clicked() {
                    self.erp.session_token = self.erp.token_input.trim().to_string();
                    self.erp.token_input.clear();
                    self.erp.connection = ConnectionState::TokenNote("This token stays in memory until the app closes.".into());
                }
            });
            let used = erp::token_from(i, &self.erp.session_token, env_val.as_deref());
            row(ui, "Token source", |ui| {
                // F37: show every source and the order in which they take precedence.
                let source = |ui: &mut egui::Ui, from: erp::TokenFrom, name: &str| {
                    if used == Some(from) {
                        design::badge(ui, Tone::Info, &format!("{name} · in use"));
                    } else {
                        design::badge(ui, Tone::Neutral, name).on_hover_text("Session tokens take precedence, then remembered tokens, then the environment.");
                    }
                };
                if used.is_none() { design::badge(ui, Tone::Warning, "Token required"); }
                if !self.erp.session_token.is_empty() { source(ui, erp::TokenFrom::Session, "This session"); }
                if !i.token_enc.is_empty() { source(ui, erp::TokenFrom::Remembered, "Remembered"); }
                if env_set { source(ui, erp::TokenFrom::Env, env); }
                if (!i.token_enc.is_empty() || !self.erp.session_token.is_empty())
                    && ui.small_button("Forget").on_hover_text("Remove the session and saved tokens. An environment token can still be used.").clicked()
                {
                    i.token_enc.clear();
                    self.erp.session_token.clear();
                    self.erp.connection = ConnectionState::Untested;
                }
            });
            ui.label(design::secondary(format!("{} You can also set {env} in the environment.{}", p.token_hint(),
                if cfg!(windows) { "" } else { " Only Windows can remember tokens." })));
        });
        ui.add_space(6.0);
        card(ui, "Connection test", "", |ui| {
            let used = erp::token_from(&self.integ(), &self.erp.session_token, env_val.as_deref());
            let draft = !self.erp.token_input.trim().is_empty();
            let ready = used.is_some() && !draft && self.erp.check.is_none();
            design::actions(ui, |ui| {
                test |= design::primary(ui, "Test connection", ready)
                    .on_disabled_hover_text(if draft { "Choose how to use the pasted token first." } else if used.is_none() { "Supply a token first." } else { "A test is running." }).clicked();
                if draft {
                    ui.label(design::secondary("Choose how to use the pasted token before testing."));
                } else {
                    match &self.erp.connection {
                        ConnectionState::Testing => { ui.spinner(); ui.label("Testing connection…"); }
                        ConnectionState::Passed(_) => { design::badge(ui, Tone::Good, "Test passed"); }
                        ConnectionState::Failed(_) => { design::badge(ui, Tone::Danger, "Test failed"); }
                        _ => { ui.label(design::secondary("Connection untested")); }
                    }
                }
            });
            if !draft || matches!(self.erp.connection, ConnectionState::TokenError(_)) {
                match &self.erp.connection {
                    ConnectionState::Passed(msg) | ConnectionState::TokenNote(msg) => { ui.label(design::secondary(msg)); }
                    ConnectionState::Failed(msg) | ConnectionState::TokenError(msg) => design::message(ui, Tone::Danger, msg),
                    _ => {}
                }
            }
        });
        ui.add_space(6.0);
        card(ui, "Work orders", "Choose who creates the work order that receives the nest.", |ui| {
            let i = self.cfg.integration_mut(p);
            row(ui, "Made by", |ui| {
                ui.radio_value(&mut i.work_orders, WorkOrders::Planner, format!("The planner, in {}", p.name()));
                ui.radio_value(&mut i.work_orders, WorkOrders::App, "This app, when a nest is sent");
            });
            if i.work_orders == WorkOrders::Planner {
                ui.label(design::secondary("Send nest updates the planner’s work order. For work imported early, it finds the order once the planner creates it."));
            } else {
                row(ui, "New work orders", |ui| {
                    ui.radio_value(&mut i.approve, false, "Need review");
                    ui.radio_value(&mut i.approve, true, "Approved");
                });
            }
        });
        ui.add_space(10.0);
        self.settings_stations(ui, p);
        ui.add_space(10.0);
        card(ui, "Nest reporting", "Each report includes sheets, parts, quantities by job operation and anything left unplaced.", |ui| {
            let i = self.cfg.integration_mut(p);
            row(ui, "Sizes in", |ui| {
                ui.radio_value(&mut i.units, Units::Inch, "inches");
                ui.radio_value(&mut i.units, Units::Millimeter, "millimetres");
            });
            if p == Provider::Fulcrum {
                row(ui, "Report the nest as", |ui| {
                    pick_list(ui, "erp_software", None, i.software.clone(), &mut i.software, erp::fulcrum::SOFTWARE.iter().map(|s| s.to_string()), |s| s.clone());
                    ui.label(RichText::new("the nesting program Fulcrum shows").size(11.0).color(th().text_dim));
                });
            }
        });
        ui.add_space(10.0);
        card(ui, "Drawing import", "Use this unit when a DXF omits $INSUNITS. Marking layers (MARK, ETCH…) are marked and drafting layers (DIM, TEXT, TITLE…) left out.", |ui| {
            let i = self.cfg.integration_mut(p);
            row(ui, "Unitless drawings", |ui| {
                ui.radio_value(&mut i.drawing_units, Units::Inch, "inches");
                ui.radio_value(&mut i.drawing_units, Units::Millimeter, "millimetres");
            });
        });
        if test {
            self.erp_test();
        }
    }

    /// Settings → ERP / MES → Work stations: the system's operations (and the
    /// machines they may run on) mapped to the app's machines.
    fn settings_stations(&mut self, ui: &mut egui::Ui, p: Provider) {
        let t = th();
        let machines: Vec<String> = self.cfg.machines.iter().map(|m| m.name.clone()).collect();
        let mut load = false;
        // What to list: the loaded operations (nestable ones, or all when none
        // is marked), plus mapped ones not in that list.
        let integ = self.cfg.integration(p);
        let any_nestable = self.erp.station_info.iter().any(|s| s.nestable);
        let mut ops: Vec<StationInfo> = self.erp.station_info.iter().filter(|s| s.nestable || !any_nestable).cloned().collect();
        for st in &integ.stations {
            if !ops.iter().any(|o| o.op.id == st.id) {
                ops.push(StationInfo { op: erp::Ref { id: st.id.clone(), name: st.name.clone() }, ..Default::default() });
            }
        }
        let mut changes: Vec<(bool, erp::Ref, String)> = vec![];
        card(ui, "Work stations", "Map an operation to a machine. The queue then shows mapped operations only. Equipment can override the machine for a scheduled step.", |ui| {
            ui.horizontal_wrapped(|ui| {
                load |= design::named_button_sized(ui, "Load operations", &format!("Load operations from {}", p.name()), self.erp.stations_task.is_none(), egui::Vec2::ZERO).clicked();
                if self.erp.stations_task.is_some() { ui.spinner(); }
                design::badge(ui, Tone::Info, &format!("{} mapped", integ.stations.len()));
            });
            if let Some(err) = self.erp.stations_msg.strip_prefix('✖') {
                design::message(ui, Tone::Danger, err.trim());
            } else if !self.erp.stations_msg.is_empty() {
                ui.label(design::secondary(&self.erp.stations_msg));
            }
            if !integ.is_mapped() {
                design::message(ui, Tone::Info, "All operations are visible until the first mapping is set.");
            }
            if ops.is_empty() { return; }
            ui.add_space(4.0);
            // The grid must also fit when opened from a compact work queue.
            // Give the labels two columns and keep the picker arrow in view.
            let picker = (ui.available_width() - 262.0).clamp(108.0, 180.0);
            let pick = |ui: &mut egui::Ui, salt: String, cur: &str, none: &str, name: String| -> Option<String> {
                let mut v = cur.to_string();
                let shown = if v.is_empty() { none.to_string() } else { v.clone() };
                egui::ComboBox::from_id_salt(salt).width(picker).truncate().selected_text(&shown).show_choices(ui, |ui| {
                    ui.selectable_value(&mut v, String::new(), none);
                    for m in &machines {
                        ui.selectable_value(&mut v, m.clone(), m);
                    }
                }).response.accessible_name(name).on_hover_text(shown);
                (v != cur).then_some(v)
            };
            let column = ((ui.available_width() - picker - 30.0) / 2.0).clamp(92.0, 300.0);
            egui::Grid::new("erp_stations").striped(true).max_col_width(column).spacing([12.0, 7.0]).show(ui, |ui| {
                let font = design::weight(ui, 12.0);
                grid_head(ui, [format!("{} operation", p.name()), "Equipment".into(), "Nest on".into()], |c| RichText::new(c).font(font.clone()).color(t.text_dim));
                for o in &ops {
                    ui.label(design::heading(ui, &o.op.name, 13.5));
                    let wh: Vec<&str> = o.equipment.iter().chain(o.work_centers.iter()).map(|r| r.name.as_str()).collect();
                    ui.label(RichText::new(if wh.is_empty() { "—".to_string() } else { wh.join(", ") }).size(11.5).color(t.text_dim));
                    if let Some(m) = pick(ui, format!("st_{}", o.op.id), integ.station_machine(&o.op.id).unwrap_or(""), "— not ours —", format!("Machine for {}", o.op.name)) {
                        changes.push((false, o.op.clone(), m));
                    }
                    ui.end_row();
                    // Its machines, when a step is scheduled on one of them.
                    if integ.station_machine(&o.op.id).is_some() {
                        for e in &o.equipment {
                            ui.label(RichText::new(format!("    ↳ {}", e.name)).size(12.0));
                            ui.label(design::secondary("Scheduled equipment"));
                            let cur = integ.equipment.iter().find(|x| x.id == e.id).map_or("", |x| x.machine.as_str());
                            if let Some(m) = pick(ui, format!("eq_{}_{}", o.op.id, e.id), cur, "same as the operation", format!("Machine for {} on {}", o.op.name, e.name)) {
                                changes.push((true, e.clone(), m));
                            }
                            ui.end_row();
                        }
                    }
                }
            });
        });
        let i = self.cfg.integration_mut(p);
        for (eq, r, m) in changes {
            i.set_station(eq, &r, &m);
        }
        if load {
            self.erp_load_stations();
        }
    }

    /// Synthetic connector states for screenshots. No service call,
    /// stored password, credential read or real work order is involved.
    pub(crate) fn preview_connector(&mut self, view: &str) {
        match view {
            "app" => self.cfg.integration_mut(self.erp.provider).work_orders = WorkOrders::App,
            "draft" => self.erp.token_input = "sample".into(),
            "passed" | "failed" => {
                self.erp.session_token = "sample".into();
                self.erp.connection = if view == "passed" {
                    ConnectionState::Passed("The connection to the demo account is working.".into())
                } else {
                    ConnectionState::Failed("Could not reach the service. Check the API address and try again.".into())
                };
            }
            "waiting" => {
                self.erp.tab = ErpTab::Waiting;
                if let Some(op) = self.erp.groups.first().and_then(|g| g.open.first()) {
                    self.erp.picked.insert((op.job.id.clone(), op.op_id.clone()));
                }
            }
            "job" => {
                self.erp.filter.search = "J-1050".into();
                self.erp.requested_search = self.erp.filter.search.clone();
                self.erp.search_result.jobs.push(erp::JobInfo { id: "J-1050".into(), number: Some(1050), name: "Cover plates".into(), status: "scheduled".into(), ..Default::default() });
                self.erp.groups.truncate(1);
                self.erp.groups[0].nests.truncate(1);
                self.erp.groups[0].open.clear();
            }
            "none" => {
                self.erp.groups.clear();
                self.erp.filter.search = "DEMO-000".into();
                self.erp.requested_search = self.erp.filter.search.clone();
            }
            _ => {}
        }
    }

    /// Screenshots: fill the window with made-up work (no network): two laser
    /// operations mapped to the first machines, a saw that isn't ours.
    pub fn erp_demo(&mut self) {
        use erp::{NestRef, OpenOp, Ref};
        let r = |id: &str, n: &str| Ref { id: id.into(), name: n.into() };
        let op = |job: &str, item: &str, qty: f64, cust: &str, so: &str, due: &str| OpenOp { job: r(job, job), op_id: format!("{job}-{item}"), item_to_make_id: String::new(), item: r(item, item), qty, customer: cust.into(), sales_order: so.into(), due: due.into(), start: "2026-11-05T07:00:00Z".into(), rework: false, multi_material: false };
        let wo = |n: &str, status: &str, step: &str, sheets: u32, parts: u32, s: f64| NestRef { work_order: r(&format!("wo-{n}"), n), number: erp::order_number(n.split(" - ").next().unwrap_or("")), op_id: format!("step-{n}"), status: status.into(), op_status: step.into(), sheets, parts, machine_s: s, nested: sheets > 0 };
        let laser = r("op-laser", "Laser Cut");
        let thin = r("op-thin", "Fiber Laser Thin");
        self.erp.groups = vec![
            Group {
                material: r("SS-304-Sheet-0.25", "304 Stainless Sheet 1/4\""),
                operation: laser.clone(),
                earliest_start: "2026-11-05T07:00:00Z".into(),
                open: vec![op("J-1050", "CVR-9 Cover", 8.0, "Globex", "SO-1031", "2026-11-19")],
                nests: vec![wo("318 - 1/4 304L Acme", "scheduled", "Ready", 0, 0, 0.0), wo("311 - Globex covers and brackets", "inProgress", "Running", 3, 46, 2710.0)],
            },
            Group { material: r("A36-Plate-0.375", "A36 Plate 3/8\""), operation: laser.clone(), earliest_start: "2026-11-06T07:00:00Z".into(), open: vec![], nests: vec![wo("320 - 3/8 A36", "approved", "Pending", 0, 0, 0.0)] },
            Group { material: r("AL-5052-Sheet-0.125", "5052 Aluminum 1/8\""), operation: thin.clone(), earliest_start: String::new(), open: vec![op("J-1052", "PNL-7 Panel", 30.0, "Globex", "SO-1031", "2026-11-21")], nests: vec![wo("WO-322", "needsReview", "Pending", 0, 0, 0.0)] },
            Group { material: r("A36-Bar-2x0.25", "A36 Flat Bar 2 x 1/4\""), operation: r("op-saw", "Saw"), earliest_start: String::new(), open: vec![op("J-1047", "BASE-4 Base plate", 12.0, "Initech", "SO-1019", "2026-11-14")], nests: vec![wo("WO-319", "approved", "Pending", 0, 0, 0.0)] },
        ];
        let names: Vec<String> = self.cfg.machines.iter().map(|m| m.name.clone()).collect();
        let first = names.first().cloned().unwrap_or_else(|| "Laser".into());
        let second = names.get(1).cloned().unwrap_or_else(|| first.clone());
        let i = self.cfg.integration_mut(Provider::Fulcrum);
        i.set_station(false, &laser, &first);
        i.set_station(false, &thin, &second);
        self.erp.station_info = vec![
            StationInfo { op: laser, nestable: true, work_centers: vec![r("wc1", "Laser cell")], equipment: vec![r("eq1", "Fiber 6 kW"), r("eq2", "Fiber 3 kW")] },
            StationInfo { op: thin, nestable: true, work_centers: vec![r("wc1", "Laser cell")], equipment: vec![r("eq2", "Fiber 3 kW")] },
        ];
        self.erp.stations_msg = "✔ 6 operations · 2 marked nestable".into();
        self.erp.loaded = true;
        self.erp.open = true;
        self.erp.tab = ErpTab::WorkOrders;
    }
}

/// A work order's status in shop words.
fn status_label(s: &str) -> &str {
    match s {
        "needsReview" => "needs review",
        "approved" => "approved",
        "scheduled" => "scheduled",
        "inProgress" => "in progress",
        "complete" => "complete",
        "cancelled" => "cancelled",
        x => x,
    }
}

fn waiting_pick(ui: &mut egui::Ui, op: &erp::OpenOp, selected: bool) -> egui::Response {
    let qty = if op.qty.fract() == 0.0 { op.qty.to_string() } else { format!("{:.2}", op.qty) };
    let title = format!("{}  ·  {}  ·  Qty {qty}", op.job.name, op.item.name);
    let mut details = vec![];
    if !op.customer.is_empty() { details.push(op.customer.clone()); }
    if !op.sales_order.is_empty() { details.push(format!("Sales order {}", op.sales_order)); }
    if !op.due.is_empty() { details.push(format!("Due {}", erp::day(&op.due))); }
    if !op.start.is_empty() { details.push(format!("Start {}", erp::day(&op.start))); }
    let mut warnings = vec![];
    if op.rework { warnings.push("Rework"); }
    if op.multi_material { warnings.push("Several materials"); }
    design::check_record(ui, &title, &details.join("  ·  "), &warnings.join("  ·  "), selected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::workorder::{guess_role, part_from};
    use crate::dxf::LayerRole;

    #[test]
    fn material_navigation_stays_on_the_open_step_and_leaves_the_nests_alone() {
        let mut a = App::new(Some("demo.png".into()));
        a.demo_erp_two_materials();
        let ids = a.erp_material_jobs();
        assert_eq!(ids.len(), 2);
        let current = a.cur_job;
        let next = *ids.iter().find(|&&id| id != current).unwrap();
        assert!(a.erp.notes.iter().any(|n| n.contains(&a.jobs[next].name)));
        a.erp_job.as_mut().unwrap().sheet_item = "DEMO-PLATE".into();
        a.open_job(next);
        assert_eq!(a.jobs[current].erp.as_ref().unwrap().sheet_item, "DEMO-PLATE");
        assert_eq!(a.erp_material_jobs(), ids);
        a.jobs[current].erp.as_mut().unwrap().past = true;
        assert_eq!(a.erp_material_jobs(), [next]);
        a.jobs[current].erp.as_mut().unwrap().past = false;
        let step = a.erp_job.as_mut().unwrap().work_order.as_mut().unwrap();
        step.id = "DEMO-OTHER".into();
        assert_eq!(a.erp_material_jobs(), [next]);
        a.erp_job.as_mut().unwrap().work_order.as_mut().unwrap().op_id.clear();
        assert!(a.erp_material_jobs().is_empty());
        a.switch_workspace(crate::Workspace::Tube);
        a.erp_sheet_setup();
        assert!(!a.erp.open && !a.in_tube() && a.screen == crate::Screen::Nesting && a.tab == crate::Tab::Sheet);
        assert!(a.erp.send.is_none() && a.erp.import.is_none() && a.erp.load.is_none());
        assert_eq!(a.sheets_cut(), 0);
    }

    #[test]
    fn waiting_pick_keeps_order_data_and_warnings_inside_the_keyboard_target() {
        let ctx = egui::Context::default();
        let op = erp::OpenOp {
            job: erp::Ref { name: "DEMO-001".into(), ..Default::default() },
            item: erp::Ref { name: "A long item reference to wrap".into(), ..Default::default() },
            qty: 1.25, rework: true, multi_material: true, sales_order: "SO-001".into(),
            due: "2026-12-28".into(), start: "2026-12-16".into(), ..Default::default()
        };
        let mut active = false;
        for key in [false, true] {
            let mut raw = egui::RawInput::default();
            if key {
                raw.events.push(egui::Event::Key { key: egui::Key::Space, physical_key: None,
                    pressed: true, repeat: false, modifiers: egui::Modifiers::NONE });
            }
            let mut out = ctx.run_ui(raw, |ui| {
                ui.set_width(312.0);
                let row = waiting_pick(ui, &op, active);
                assert!(row.rect.width() <= 312.0 && row.rect.height() > 60.0);
                if !key { row.request_focus(); }
                if row.clicked() { active = !active; }
            });
            out.textures_delta.clear();
            let text = crate::ui_parts::shown_text(&out);
            for want in ["DEMO-001", "Qty 1.25", "SO-001", "2026-12-28", "2026-12-16", "Rework", "Several materials"] {
                assert!(text.contains(want), "{want} missing in {text}");
            }
        }
        assert!(active);
    }

    #[test]
    fn old_test_results_cannot_validate_new_connector_settings() {
        let mut state = ConnectionState::Testing;
        state.finish(Ok("Checked".into()));
        assert!(matches!(state, ConnectionState::Passed(_)));
        state = ConnectionState::Untested;
        state.finish(Ok("Old address".into()));
        assert!(matches!(state, ConnectionState::Untested));
        state = ConnectionState::TokenNote("New session".into());
        state.finish(Err("Old token".into()));
        assert!(matches!(state, ConnectionState::TokenNote(_)));
    }

    #[test]
    fn both_work_lists_fit_a_small_screen_without_contacting_the_server() {
        let mut app = App::new(Some("demo.png".into()));
        app.erp_demo();
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 680.0));
        for (tab, expected) in [(ErpTab::WorkOrders, "Open as job"), (ErpTab::Waiting, "Select all")] {
            app.erp.tab = tab;
            let mut text = String::new();
            for _ in 0..5 {
                let mut out = ctx.run_pass(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |c| app.erp_window(c));
                out.textures_delta.clear();
                text = crate::ui_parts::shown_text(&out);
            }
            let area = ctx.memory(|m| m.area_rect(egui::Id::unique("erp_window")).unwrap());
            assert!(screen.expand(1.0).contains_rect(area), "{tab:?} {area:?}");
            assert!(text.contains(expected) && text.contains("Settings…"), "{text}");
            assert!(app.erp.load.is_none() && app.erp.import.is_none() && app.erp.send.is_none());
        }
    }

    #[test]
    fn layer_names_pick_their_role() {
        assert_eq!(guess_role("0"), LayerRole::Cut);
        assert_eq!(guess_role("Outline"), LayerRole::Cut);
        assert_eq!(guess_role("ETCH"), LayerRole::Mark);
        // IMP-4: a bend layer is cut-role, so its open lines are Bend lines,
        // never machined (CS2), as from Import drawings.
        assert_eq!(guess_role("Bend Lines"), LayerRole::Cut);
        assert_eq!(guess_role("DIMENSIONS"), LayerRole::Ignore);
        assert_eq!(guess_role("Title Block"), LayerRole::Ignore);
    }

    /// A 100 × 50 mm plate on layer 0, with `more` entities after it.
    fn plate_mm(more: &str) -> String {
        format!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
0\nLINE\n8\n0\n10\n0\n20\n0\n11\n100\n21\n0\n0\nLINE\n8\n0\n10\n100\n20\n0\n11\n100\n21\n50\n\
0\nLINE\n8\n0\n10\n100\n20\n50\n11\n0\n21\n50\n0\nLINE\n8\n0\n10\n0\n20\n50\n11\n0\n21\n0\n{more}0\nENDSEC\n0\nEOF\n"
        )
    }

    fn demo_part() -> ImportPart {
        let d = erp::Demand { provider: Provider::Fulcrum, job_id: "j1".into(), job_name: "j1".into(), op_id: "o".into(), item_to_make_id: String::new(), item_id: "i".into(), qty: 1, customer: String::new(), due: String::new(), drawing_id: "a".into(), drawing_name: "p.dxf".into(), order: Default::default() };
        ImportPart { description: String::new(), name: "DEMO-001".into(), drawing: erp::DrawingRef { id: "a".into(), file_name: "p.dxf".into(), op_specific: false }, demands: vec![d], material: None }
    }

    #[test]
    fn repeat_fulcrum_work_keeps_the_new_order_and_checks_the_item_drawing_and_process() {
        use crate::engine::repeats::{self, Batch, Links};
        let dir = crate::libui::libui_tests::new_library("fulcrum_repeat");
        let app = crate::libui::libui_tests::window(&dir, "sam", "DEMO", &crate::shared::Clock::at(42));
        let lib = app.library().unwrap();
        let machine = app.cfg.machine();
        let batch = Batch {lib:&lib, machine:&machine, spec:&app.spec, job:"DEMO-1", write:true};
        let mut links=Links::new();
        let mut ip=demo_part();
        ip.name="DEMO-001 rev B".into();
        let make=|ip:&ImportPart|part_from(ip,PLATE_IN,Units::Millimeter,&Default::default(),0).unwrap().0;
        let mut original=make(&ip);
        batch.import(std::slice::from_mut(&mut original),0,&mut links,&Default::default()).unwrap();
        original.tech=Some(crate::nest::PartTech{lead_in:7.0,..Default::default()});
        repeats::save(&lib,&mut links,&original,&app.spec,&machine,"DEMO-1",true).unwrap();
        let saved=lib.load_product(links[&ip.name].record.unwrap().id).unwrap();
        assert!(saved.setups.iter().all(|s|s.part.erp.is_empty()));
        let mut stale=links.clone();
        repeats::save(&lib,&mut links,&original,&app.spec,&machine,"DEMO-1",true).unwrap();
        assert!(repeats::save(&lib,&mut stale,&original,&app.spec,&machine,"DEMO-1",true).is_err());
        ip.demands[0].qty=54;
        ip.demands[0].job_id="j2".into();
        ip.demands[0].drawing_name="DEMO-RENAMED.dxf".into();
        let check=|part:&mut crate::nest::Part, machine:&crate::settings::Machine| {
            let mut links=Links::new();
            Batch {lib:&lib, machine, spec:&app.spec, job:"DEMO-2",write:false}
                .import(std::slice::from_mut(part),0,&mut links,&Default::default()).unwrap();
            links.remove(&part.name).unwrap()
        };
        let mut repeat=make(&ip);
        assert!(!check(&mut repeat,&machine).review);
        assert_eq!(repeat.tech.unwrap().lead_in,7.0);
        assert_eq!(repeat.qty,54);
        assert_eq!(repeat.erp,ip.demands);
        let mut other=machine.clone();
        other.name.push_str(" B");
        assert!(check(&mut make(&ip),&other).review);
        let mut revised=make(&ip);
        revised.name="DEMO-001 rev C".into();
        assert!(check(&mut revised,&machine).review);
        assert!(revised.tech.is_none());
        let mut changed=make(&ip);
        changed.erp[0].order.job_notes="Mark order number".into();
        assert!(check(&mut changed,&machine).review);
        assert!(changed.tech.is_none());
        let mut another=make(&ip);
        another.erp[0].item_id="different".into();
        assert!(check(&mut another,&machine).review);
    }

    #[test]
    fn an_erp_drawing_says_what_its_import_left_out() {
        // IMP-3: the same import notes as every other import route (DW5).
        let dxf = plate_mm("0\nINSERT\n8\n0\n2\nDEMO-BOLTS\n10\n10\n20\n10\n");
        let (_, notes, _) = part_from(&demo_part(), &dxf, Units::Millimeter, &Default::default(), 0).unwrap();
        assert!(notes.iter().any(|n| n.starts_with("DEMO-001: ignored") && n.contains("block")), "{notes:?}");
    }

    #[test]
    fn an_erp_drawings_bend_layer_gives_bend_lines() {
        // IMP-4: lines on a BEND layer stay Bend lines, never marked.
        let dxf = plate_mm("0\nLINE\n8\nBEND\n10\n50\n20\n0\n11\n50\n21\n50\n");
        let (p, notes, _) = part_from(&demo_part(), &dxf, Units::Millimeter, &Default::default(), 0).unwrap();
        assert!(notes.iter().any(|n| n.contains("Bend line")), "{notes:?}");
        let g = p.custom.as_ref().unwrap();
        assert!(g.contours.iter().all(|c| c.state != crate::dxf::ContourState::Mark), "the bend line is marked");
        assert!(g.contours.iter().any(|c| c.state == crate::dxf::ContourState::BendLine), "no bend line");
    }

    /// A 4 × 2 inch plate with its unit in the header, and a dimension line.
    const PLATE_IN: &str = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
0\nLINE\n8\n0\n10\n0\n20\n0\n11\n4\n21\n0\n0\nLINE\n8\n0\n10\n4\n20\n0\n11\n4\n21\n2\n\
0\nLINE\n8\n0\n10\n4\n20\n2\n11\n0\n21\n2\n0\nLINE\n8\n0\n10\n0\n20\n2\n11\n0\n21\n0\n\
0\nLINE\n8\nDIM\n10\n0\n20\n-1\n11\n4\n21\n-1\n0\nENDSEC\n0\nEOF\n";

    fn wait(a: &mut App, ctx: &egui::Context, done: impl Fn(&App) -> bool) {
        for _ in 0..400 {
            a.erp_poll(ctx);
            if done(a) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        panic!("the request never finished");
    }

    /// A laser operation with job operation jo1 waiting and the planner's
    /// work order WO-318 holding it (ids are Fulcrum-sized, 24 characters).
    const WO_ID: &str = "6650dddddddddddddddddddd";
    const STEP_ID: &str = "6650eeeeeeeeeeeeeeeeeeee";
    fn groups_with_wo(with_wo: bool) -> String {
        let nests = if with_wo { format!(r#"[{{"workOrderOperationId":"{STEP_ID}","workOrder":{{"id":"{WO_ID}","name":"WO-318"}},"status":"scheduled","operationStatus":"Ready","sheetCount":0,"partCount":0,"machineTimeSeconds":0,"isNested":false}}]"#) } else { "[]".into() };
        format!(
            r#"{{"data":[{{"material":{{"id":"SS-304-Sheet-0.25","name":"304 SS 1/4\""}},"operation":{{"id":"op-laser","name":"Laser Cut"}},
            "jobOperations":[{{"jobOperationId":"jo1","job":{{"id":"6650aaaaaaaaaaaaaaaaaaaa","name":"J-1001"}},"item":{{"id":"it1","name":"Bracket"}},"quantityToMake":12}}],
            "workOrderOperations":{nests}}},
            {{"material":{{"id":"A36-Bar","name":"A36 Flat Bar"}},"operation":{{"id":"op-saw","name":"Saw"}},"jobOperations":[],"workOrderOperations":[]}}],"hasNextPage":false}}"#
        )
    }
    fn steps() -> String {
        format!(r#"[{{"id":"{STEP_ID}","order":1,"status":"ready","operation":{{"id":"op-laser","name":"Laser Cut"}},"scheduledEquipment":{{"id":"eq-6k","name":"Fiber 6 kW"}},"isNested":false,"jobOperations":[{{"jobId":"6650aaaaaaaaaaaaaaaaaaaa","jobNumber":1001,"jobName":"J-1001","itemToMakeId":"itm1","jobOperationId":"jo1"}}]}}]"#)
    }

    /// A shop whose planner makes work orders, with the laser operation
    /// mapped to "Fiber 1" and the 6 kW machine to "Fiber 2".
    fn planner_app(url: String) -> App {
        let mut a = App::new(None);
        let mut i = Integration { base_url: url, units: Units::Inch, work_orders: WorkOrders::Planner, ..Integration::new(Provider::Fulcrum) };
        i.set_station(false, &erp::Ref { id: "op-laser".into(), name: "Laser Cut".into() }, "Fiber 1");
        i.set_station(true, &erp::Ref { id: "eq-6k".into(), name: "Fiber 6 kW".into() }, "Fiber 2");
        *a.cfg.integration_mut(Provider::Fulcrum) = i;
        a.cfg.machines = vec![crate::settings::Machine { name: "Fiber 1".into(), ..Default::default() }, crate::settings::Machine { name: "Fiber 2".into(), ..Default::default() }];
        a.cfg.active_machine = 0;
        a.erp.session_token = "tok".into();
        a
    }

    /// `planner_app` with the waiting work loaded.
    fn loaded(url: String) -> (App, egui::Context) {
        let mut a = planner_app(url);
        let ctx = egui::Context::default();
        a.erp_refresh();
        wait(&mut a, &ctx, |a| a.erp.load.is_none());
        (a, ctx)
    }

    /// Pick job operation jo1 from the waiting work and import it.
    fn import_jo1(a: &mut App, ctx: &egui::Context) {
        a.erp.picked.insert(("6650aaaaaaaaaaaaaaaaaaaa".into(), "jo1".into()));
        a.erp_import();
        wait(a, ctx, |a| a.erp.import.is_none());
    }

    /// One stock item of the size a new job nests on (F40).
    fn stock(id: &str, number: &str) -> String {
        format!(r#"[{{"id":"{id}","number":"{number}","materialDetails":{{"materialWidth":1000,"materialLength":2000,"unit":"millimeter"}}}}]"#)
    }

    fn mock_planner(with_wo: bool) -> (String, std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>) {
        use crate::integrations::fulcrum::tests::MANIFEST;
        crate::integrations::mock::mock(vec![
            ("/api/nesting/nestable-jobs/list", 200, groups_with_wo(with_wo)),
            ("/api/nesting/work-package-manifest", 200, MANIFEST.into()),
            ("/api/attachments/6650bbbbbbbbbbbbbbbbbbbb/download", 200, PLATE_IN.into()),
            ("/operations/list", 200, steps()),
            ("/api/items/list/v2", 200, stock("item-ss", "304 SS")),
            ("/api/attachments/list", 200, "[]".into()),
            ("/api/attachments", 200, r#"{"id":"6650f4f4f4f4f4f4f4f4f4f4"}"#.into()),
            ("/nesting-setup", 200, r#"{"validationIssues":[]}"#.into()),
            ("/api/work-orders", 500, String::new()),
        ])
    }

    #[test]
    fn job_search_enter_during_initial_load_shows_the_assigned_step() {
        use egui::{Event, Key, Modifiers};
        let (url, _) = crate::integrations::mock::mock(vec![
            ("/api/jobs/list", 200, format!(r#"[{{"id":"6650aaaaaaaaaaaaaaaaaaaa","name":"1001-2","number":1001,"status":"scheduled","workOrderIds":["{WO_ID}"]}}]"#)),
            ("/api/nesting/nestable-jobs/list", 200, groups_with_wo(true)),
            ("/api/work-orders/list", 200, format!(r#"[{{"id":"{WO_ID}","number":318}}]"#)),
            ("/api/operations/list", 200, "[]".into()),
            ("/operations/list", 200, steps()),
        ]);
        let mut a = planner_app(url);
        a.open_erp(Provider::Fulcrum);
        a.erp.tab = ErpTab::Waiting;
        let ctx = egui::Context::default();
        let press = |key, modifiers| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        // Keep the first request pending until Enter has submitted the search.
        let frame = |a: &mut App, events| {
            let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| a.erp_window_body(ui));
            out.textures_delta.clear();
            crate::ui_parts::shown_text(&out)
        };
        frame(&mut a, vec![Event::ModifiersChanged(Modifiers::COMMAND), press(Key::F, Modifiers::COMMAND)]);
        frame(&mut a, vec![Event::ModifiersChanged(Modifiers::NONE), Event::Text("J-1001".into())]);
        assert!(a.erp.load.is_some());
        frame(&mut a, vec![press(Key::Enter, Modifiers::NONE)]);
        assert_eq!(a.erp.requested_search, "J-1001");
        wait(&mut a, &ctx, |a| a.erp.load.is_none());
        assert_eq!(a.erp.tab, ErpTab::WorkOrders);
        assert!(a.erp_waiting_groups(&a.integ()).is_empty());
        let text = frame(&mut a, vec![]);
        assert!(text.contains("Job 1001 · 1001-2") && text.contains("WO-318"), "{text}");
    }

    #[test]
    fn job_search_shows_just_the_waiting_job_and_returns_to_orders() {
        let list = groups_with_wo(true).replace(r#""jobOperations":[{"#, r#""jobOperations":[{"jobOperationId":"other","job":{"id":"other","name":"J-10010"}},{"#);
        let (url, seen) = crate::integrations::mock::mock(vec![
            ("/api/jobs/list", 200, r#"[{"id":"6650aaaaaaaaaaaaaaaaaaaa","name":"1001-2","number":1001,"status":"scheduled","workOrderIds":[]}]"#.into()),
            ("/api/nesting/nestable-jobs/list", 200, list),
            ("/api/work-orders/list", 200, format!(r#"[{{"id":"{WO_ID}","number":318}}]"#)),
            ("/api/operations/list", 200, "[]".into()),
        ]);
        let (mut a, ctx) = loaded(url);
        let integ = a.integ();
        a.erp.picked.insert(("other".into(), "other".into()));
        for term in ["1001", " j1001 ", "1001-2"] {
            a.erp.filter.search = term.into();
            a.erp_refresh();
            wait(&mut a, &ctx, |a| a.erp.load.is_none());
            assert_eq!(a.erp.tab, ErpTab::Waiting);
            assert!(a.erp_wo_rows(&integ).is_empty());
            assert_eq!(a.erp_waiting_groups(&integ), vec![0]);
            assert_eq!(a.erp.groups[0].open.len(), 1);
            assert_eq!(a.erp.groups[0].open[0].op_id, "jo1");
            assert!(a.erp.picked.is_empty());
        }
        assert!(seen.lock().unwrap().iter().any(|s| s.2.contains(r#""jobNames":["1001-2"]"#)));
        let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| a.erp_window_body(ui));
        frame.textures_delta.clear();
        let text = crate::ui_parts::shown_text(&frame);
        assert!(text.contains("Job 1001 · 1001-2") && text.contains("scheduled") && !text.contains("J-10010"), "{text}");
        a.erp.filter.search = "WO-318".into();
        a.erp_refresh();
        wait(&mut a, &ctx, |a| a.erp.load.is_none());
        assert!(a.erp.search_result.jobs.is_empty());
        assert_eq!(a.erp_wo_rows(&integ), vec![(0, 0)]);
        assert_eq!(a.erp.tab, ErpTab::WorkOrders);
        a.erp.filter.search.clear();
        ctx.run_ui(egui::RawInput::default(), |ui| a.erp_window_body(ui)).textures_delta.clear();
        assert!(a.erp.load.is_some());
        wait(&mut a, &ctx, |a| a.erp.load.is_none());
        assert_eq!(a.erp.groups[0].open.len(), 2);
        assert!(a.erp.requested_search.is_empty());
    }

    /// F48, F49: a work order goes by its number in the list, the job, its
    /// folder and its programs; its name stays beside it, and is searched.
    #[test]
    fn a_work_order_goes_by_its_number_and_those_to_nest_come_first() {
        let numbers = format!(r#"[{{"id":"{WO_ID}","number":4312,"name":"13675/13671 Acme 1/4 304L"}},{{"id":"6650dddddddddddddddddd22","number":4310,"name":"4310 - 1/4 304L"}}]"#);
        let list = groups_with_wo(true).replace(r#""name":"WO-318""#, r#""name":"13675/13671 Acme 1/4 304L""#).replace(r#""workOrderOperations":[{"#,
            r#""workOrderOperations":[{"workOrderOperationId":"s2","workOrder":{"id":"6650dddddddddddddddddd22","name":"4310 - 1/4 304L"},"status":"needsReview","operationStatus":"Ready","sheetCount":2,"partCount":9,"machineTimeSeconds":60,"isNested":true},{"#);
        let (url, seen) = crate::integrations::mock::mock(vec![
            ("/api/nesting/nestable-jobs/list", 200, list),
            ("/api/work-orders/list", 200, numbers),
            ("/api/nesting/work-package-manifest", 200, crate::integrations::fulcrum::tests::MANIFEST.into()),
            ("/api/attachments/6650bbbbbbbbbbbbbbbbbbbb/download", 200, PLATE_IN.into()),
            ("/operations/list", 200, steps()),
            ("/api/items/list/v2", 200, stock("item-ss", "304 SS")),
        ]);
        let (mut a, ctx) = loaded(url);
        let integ = a.integ();
        assert_eq!(a.erp_wo_rows(&integ), vec![(0, 1), (0, 0)], "the one to nest is above the one nested already");
        assert_eq!(seen.lock().unwrap().iter().filter(|s| s.0.contains("/api/work-orders/list")).count(), 1, "the numbers are asked for once");
        let name = |k: usize| a.erp.groups[0].nests[k].step();
        assert_eq!((name(1).label(), name(1).about().to_string()), ("WO-4312".into(), "13675/13671 Acme 1/4 304L".into()));
        assert_eq!((name(0).label(), name(0).about().to_string()), ("WO-4310".into(), "1/4 304L".into()), "the number isn't said twice");
        // Its number typed in the search is that one; the system is asked for the digits.
        a.erp.filter.search = "wo-4310".into();
        assert_eq!(a.erp_wo_rows(&integ), vec![(0, 0)]);
        a.erp_refresh();
        wait(&mut a, &ctx, |a| a.erp.load.is_none());
        assert!(seen.lock().unwrap().iter().any(|s| s.2.contains(r#""search":"4310""#)));
        a.erp.filter.search.clear();
        a.erp_open_step(0, 1);
        wait(&mut a, &ctx, |a| a.erp.import.is_none());
        a.store_job();
        let j = &a.jobs[a.cur_job];
        assert_eq!((j.name.as_str(), j.week.as_str()), ("WO-4312", "Fulcrum › WO-4312 · 13675/13671 Acme 1/4 304L"), "{:?}", a.erp.notes);
        assert_eq!(a.post.file_name(&a.job_name, 1), "WO4312X1.CNC");
    }

    /// F43: the window names the jobs the system leaves out of its lists,
    /// those the search takes, and says when it couldn't look.
    #[test]
    fn jobs_missing_from_the_lists_are_named_with_what_to_fix() {
        let shown = |a: &mut App, ctx: &egui::Context| {
            let mut last = None;
            for _ in 0..3 {
                let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 900.0))), ..Default::default() }, |ui| a.erp_window(ui.ctx()));
                out.textures_delta.clear();
                last = Some(out);
            }
            last.unwrap()
        };
        let has = |out: &egui::FullOutput, t: &str| crate::ui_parts::text_center(out, t).is_some();
        let mut answers = crate::integrations::fulcrum::tests::unlisted_answers();
        answers.push(("/api/nesting/nestable-jobs/list", 200, groups_with_wo(true)));
        let (url, _) = crate::integrations::mock::mock(answers);
        let (mut a, ctx) = loaded(url);
        a.erp.open = true;
        wait(&mut a, &ctx, |a| a.erp.unlisted_task.is_none());
        let title = |n: &str| format!("{n} missing from these lists: no material on the cutting step in Fulcrum");
        assert!(has(&shown(&mut a, &ctx), &title("2 job steps")));
        a.erp.filter.search = "a36".into();
        assert!(has(&shown(&mut a, &ctx), &title("1 job step")));
        a.erp.filter.search = "PLT-1".into();
        assert!(!has(&shown(&mut a, &ctx), &title("1 job step")), "a job the lists show isn't missing");
        // Not allowed to read jobs: said, and the lists still show.
        let (url, _) = crate::integrations::mock::mock(vec![("/api/nesting/nestable-jobs/list", 200, groups_with_wo(true))]);
        let (mut a, ctx) = loaded(url);
        a.erp.open = true;
        wait(&mut a, &ctx, |a| a.erp.unlisted_task.is_none());
        assert!(a.erp.unlisted.is_err() && a.erp.msg_ok && a.erp.groups.len() == 2, "{:?} {}", a.erp.unlisted, a.erp.msg);
        assert!(has(&shown(&mut a, &ctx), "WO-318"));
    }

    /// IM14: a pulled drawing whose outline is open in one place by
    /// 0.05 in (1.27 mm) comes in whole, and the import's message names the
    /// part to check; the details say where the gap is.
    #[test]
    fn a_pulled_drawing_open_in_one_place_comes_in_whole_and_is_named() {
        use crate::integrations::fulcrum::tests::MANIFEST;
        let open = PLATE_IN.replace("10\n4\n20\n2\n11\n0\n21\n2\n", "10\n3.95\n20\n2\n11\n0\n21\n2\n");
        assert_ne!(open, PLATE_IN);
        let (url, _) = crate::integrations::mock::mock(vec![
            ("/api/nesting/nestable-jobs/list", 200, groups_with_wo(false)),
            ("/api/nesting/work-package-manifest", 200, MANIFEST.into()),
            ("/api/attachments/6650bbbbbbbbbbbbbbbbbbbb/download", 200, open),
        ]);
        let (mut a, ctx) = loaded(url);
        import_jo1(&mut a, &ctx);
        assert!(a.erp.msg_ok, "{} {:?}", a.erp.msg, a.erp.notes);
        let p = &a.parts[0];
        assert!((p.w - 101.6).abs() < 1e-6 && (p.h - 50.8).abs() < 1e-6, "{} × {}", p.w, p.h);
        assert!(a.erp.msg.contains(&format!("Check {} against the drawing", p.name)), "{}", a.erp.msg);
        assert!(a.erp.notes.iter().any(|n| n.contains("the outline was open by 1.27 mm at 101.0, 50.8 mm")), "{:?}", a.erp.notes);
    }

    #[test]
    fn the_planners_work_order_opens_as_a_job_and_takes_its_nest() {
        let (url, seen) = mock_planner(true);
        let (mut a, ctx) = loaded(url);
        let integ = a.integ();
        // F20: only the mapped laser operation's work is listed (not the saw).
        assert_eq!(a.erp_wo_rows(&integ), vec![(0, 0)]);
        assert_eq!(a.erp_waiting_groups(&integ), vec![0]);
        a.erp_open_step(0, 0);
        wait(&mut a, &ctx, |a| a.erp.import.is_none());
        assert!(a.erp.msg_ok, "{} {:?}", a.erp.msg, a.erp.notes);
        assert_eq!(a.job_name, "WO-318 304 SS 1/4\"");
        let wo = a.erp_job.as_ref().unwrap().work_order.clone().unwrap();
        assert_eq!((wo.id.as_str(), wo.op_id.as_str(), wo.name.as_str()), (WO_ID, STEP_ID, "WO-318"));
        assert_eq!(a.cfg.machine().name, "Fiber 2", "F21: scheduled on the 6 kW machine");
        assert_eq!((a.parts.len(), a.parts[0].qty), (1, 12));
        // F47: it opens on its sheets, at the size the system has of the material.
        assert!(!a.erp.open && a.screen == crate::Screen::Nesting && a.result_card.is_none());
        assert_eq!((a.spec.w, a.spec.h, a.spec.pick), (2000.0, 1000.0, crate::nest::SheetPick::Stock));
        assert_eq!((a.order_sheet(), a.erp_job.as_ref().unwrap().sheet_sizes.as_slice()), (Some("Fulcrum"), &[(2000.0, 1000.0)][..]));
        // Opening it again switches to the job instead of making another.
        let n = a.jobs.len();
        a.erp.open = true;
        a.erp_open_step(0, 0);
        assert!(a.erp.import.is_none() && a.jobs.len() == n && !a.erp.open);

        a.run_nesting();
        a.erp_send();
        wait(&mut a, &ctx, |a| a.erp.send.is_none());
        assert!(a.erp.msg_ok, "{} {:?}", a.erp.msg, a.erp.notes);
        let seen = seen.lock().unwrap();
        assert!(!seen.iter().any(|s| s.0 == "POST /api/work-orders"), "the app never makes a work order");
        // F40, F42: the sheets carry their stock item, found by size, and the nest report goes on the step.
        assert!(seen.iter().any(|s| s.0.starts_with("PUT ") && s.2.contains(r#""itemId":"item-ss""#)));
        assert!(a.erp.msg.contains("with its nest report"), "{}", a.erp.msg);
        let up: Vec<_> = seen.iter().filter(|s| s.0 == "POST /api/attachments").collect();
        assert!(up.len() == 1 && up[0].2.contains("%PDF") && up[0].2.contains(STEP_ID) && up[0].2.contains("workOrderOperation"));
        assert!(seen.iter().any(|s| s.0 == format!("PUT /api/work-orders/{WO_ID}/operations/{STEP_ID}/nesting-setup")));
    }

    /// The 5052 panel's drawing: readable, not found, or none attached.
    #[derive(Clone, Copy, PartialEq)]
    enum Drawing {
        Fine,
        Missing,
        None,
    }

    /// The planner's work order WO-318 whose one laser step cuts two
    /// materials: bracket BRK-1 from 304 1/4" (J-1001) and panel PNL-2 from
    /// 5052 1/8" (J-1002). The waiting-work list shows the step under each.
    fn mock_two_materials(al_drawing: Drawing) -> (String, std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>) {
        let wo = format!(r#"[{{"workOrderOperationId":"{STEP_ID}","workOrder":{{"id":"{WO_ID}","name":"WO-318"}},"status":"scheduled","operationStatus":"Pending","isNested":false}}]"#);
        let groups = format!(
            r#"{{"data":[{{"material":{{"id":"SS-304-Sheet-0.25","name":"304 SS 1/4\""}},"operation":{{"id":"op-laser","name":"Laser Cut"}},"jobOperations":[],"workOrderOperations":{wo}}},
            {{"material":{{"id":"AL-5052-Sheet-0.125","name":"5052 AL 1/8\""}},"operation":{{"id":"op-laser","name":"Laser Cut"}},"jobOperations":[],"workOrderOperations":{wo}}}],"hasNextPage":false}}"#
        );
        let steps = format!(
            r#"[{{"id":"{STEP_ID}","order":1,"status":"ready","operation":{{"id":"op-laser","name":"Laser Cut"}},"isNested":false,"jobOperations":[
            {{"jobId":"6650aaaaaaaaaaaaaaaaaaaa","jobName":"J-1001","itemToMakeId":"itm1","jobOperationId":"jo1"}},{{"jobId":"6650aaaaaaaaaaaaaaaaaaab","jobName":"J-1002","itemToMakeId":"itm2","jobOperationId":"jo2"}}]}}]"#
        );
        let manifest = r#"{"parts":[
            {"jobOperationId":"jo1","job":{"id":"6650aaaaaaaaaaaaaaaaaaaa","name":"J-1001"},"item":{"id":"it1","name":"Bracket"},"itemNumber":"BRK-1","itemToMakeId":"itm1","quantityToMake":6,
             "material":{"materialShapeId":"SS-304-Sheet-0.25","name":"304 SS 1/4\"","materialName":"Stainless Steel 304 Sheet","grade":"304","thickness":0.25,"dimensionUnits":"Inch"},
             "drawings":[{"attachmentId":"6650bbbbbbbbbbbbbbbbbbbb","fileName":"BRK-1.dxf","ownerType":"item"}]},
            {"jobOperationId":"jo2","job":{"id":"6650aaaaaaaaaaaaaaaaaaab","name":"J-1002"},"item":{"id":"it2","name":"Panel"},"itemNumber":"PNL-2","itemToMakeId":"itm2","quantityToMake":4,
             "material":{"materialShapeId":"AL-5052-Sheet-0.125","name":"5052 AL 1/8\"","materialName":"Aluminum 5052-H32 Sheet","grade":"5052","thickness":0.125,"dimensionUnits":"Inch"},
             "drawings":[{"attachmentId":"6650bbbbbbbbbbbbbbbbbbbc","fileName":"PNL-2.dxf","ownerType":"item"}]}],"skipped":[]}"#;
        let manifest = if al_drawing == Drawing::None { manifest.replace(r#"[{"attachmentId":"6650bbbbbbbbbbbbbbbbbbbc","fileName":"PNL-2.dxf","ownerType":"item"}]"#, "[]") } else { manifest.to_string() };
        crate::integrations::mock::mock(vec![
            ("/api/nesting/nestable-jobs/list", 200, groups),
            ("/api/nesting/work-package-manifest", 200, manifest),
            ("/api/attachments/6650bbbbbbbbbbbbbbbbbbbb/download", 200, PLATE_IN.into()),
            ("/api/attachments/6650bbbbbbbbbbbbbbbbbbbc/download", if al_drawing == Drawing::Fine { 200 } else { 404 }, if al_drawing == Drawing::Fine { PLATE_IN.into() } else { String::new() }),
            ("/operations/list", 200, steps),
            ("/api/items/list/v2", 200, r#"[{"id":"item-ss","number":"SHT-SS"},{"id":"item-al","number":"SHT-AL"}]"#.into()),
            ("/api/attachments/list", 200, "[]".into()),
            ("/api/attachments", 200, r#"{"id":"6650f4f4f4f4f4f4f4f4f4f4"}"#.into()),
            ("/nesting-setup", 200, r#"{"validationIssues":[]}"#.into()),
            ("/api/work-orders", 500, String::new()),
        ])
    }

    #[test]
    fn a_work_order_cut_from_two_materials_makes_a_job_each_and_sends_one_nest() {
        let (url, seen) = mock_two_materials(Drawing::Fine);
        let (mut a, ctx) = loaded(url);
        let integ = a.integ();
        assert_eq!(a.erp_wo_rows(&integ).len(), 2, "the step is listed under each material");
        let before = a.jobs.len();
        // Opened from its 5052 row: both materials become jobs (F35), in the
        // work order's folder inside Fulcrum's (JX21), and the 5052 job opens.
        a.erp_open_step(1, 0);
        wait(&mut a, &ctx, |a| a.erp.import.is_none());
        assert!(a.erp.msg_ok && a.erp.msg.contains("cut from 2 materials"), "{} {:?}", a.erp.msg, a.erp.notes);
        assert_eq!(a.jobs.len(), before + 2);
        a.store_job();
        let made: Vec<&Job> = a.jobs[before..].iter().collect();
        assert_eq!(made.iter().map(|j| (j.name.as_str(), j.week.as_str(), j.parts.len())).collect::<Vec<_>>(), vec![("WO-318 304 SS 1/4\"", "Fulcrum › WO-318", 1), ("WO-318 5052 AL 1/8\"", "Fulcrum › WO-318", 1)]);
        assert_eq!((made[0].spec.material, made[0].spec.thickness, made[0].parts[0].name.as_str()), (1, 6.35, "BRK-1"), "304 stainless, 1/4 inch");
        assert_eq!((made[1].spec.material, made[1].spec.thickness, made[1].parts[0].name.as_str()), (2, 3.175, "PNL-2"), "aluminium, 1/8 inch");
        assert!(made.iter().all(|j| j.erp.as_ref().unwrap().step_materials.len() == 2));
        assert_eq!(a.job_name, "WO-318 5052 AL 1/8\"", "the row it was opened from");
        // Its 304 row switches to the 304 job instead of fetching again.
        a.erp_open_step(0, 0);
        assert!(a.erp.import.is_none() && a.jobs.len() == before + 2);
        assert_eq!(a.job_name, "WO-318 304 SS 1/4\"");

        // F36: nothing is sent while the 5052 job isn't nested.
        a.erp_job.as_mut().unwrap().sheet_item = "SHT-SS".into();
        a.run_nesting();
        a.erp_send();
        assert!(a.erp.send.is_none() && !a.erp.msg_ok && a.erp.msg.contains("WO-318 5052 AL 1/8\": not nested yet"), "{}", a.erp.msg);
        assert!(!seen.lock().unwrap().iter().any(|s| s.0.starts_with("PUT ")));
        let al = before + 1;
        // An empty sheet added to the 5052 job isn't a nest of it.
        a.add_nesting_to_job(al);
        a.open_job(before);
        a.erp_send();
        assert!(a.erp.send.is_none() && a.erp.msg.contains("WO-318 5052 AL 1/8\": not nested yet"), "{}", a.erp.msg);
        a.open_job(al);
        a.erp_job.as_mut().unwrap().sheet_item = "SHT-AL".into();
        a.run_nesting();
        a.erp_send();
        wait(&mut a, &ctx, |a| a.erp.send.is_none());
        assert!(a.erp.msg_ok && a.erp.msg.contains("one nest for 2 materials"), "{} {:?}", a.erp.msg, a.erp.notes);
        a.store_job();
        assert!(a.jobs[before..].iter().all(|j| j.erp.as_ref().unwrap().sent.is_some()), "both jobs are marked sent");
        let seen = seen.lock().unwrap();
        let puts: Vec<_> = seen.iter().filter(|s| s.0.starts_with("PUT ")).collect();
        assert_eq!(puts.len(), 1, "one nest for the step");
        assert_eq!(puts[0].0, format!("PUT /api/work-orders/{WO_ID}/operations/{STEP_ID}/nesting-setup"));
        let b: serde_json::Value = serde_json::from_str(&puts[0].2).unwrap();
        let mut parts: Vec<(String, u64)> = b["parts"].as_array().unwrap().iter().map(|p| (p["partNumber"].as_str().unwrap().to_string(), p["quantity"].as_u64().unwrap())).collect();
        parts.sort();
        assert_eq!(parts, vec![("BRK-1".to_string(), 6), ("PNL-2".to_string(), 4)]);
        let items: BTreeSet<&str> = b["plates"].as_array().unwrap().iter().map(|p| p["itemId"].as_str().unwrap_or("")).collect();
        assert_eq!(items, BTreeSet::from(["item-al", "item-ss"]), "each material's sheets carry their own stock item");
        assert_eq!(seen.iter().filter(|s| s.0 == "POST /api/attachments").count(), 2, "F42: a nest report for each material");
    }

    #[test]
    fn a_stored_nest_with_something_wrong_is_never_reported_as_plain_stored() {
        // F41: no stock item of the sheet's size; F42: the PDF is refused.
        let (url, _) = crate::integrations::mock::mock(vec![
            ("/api/nesting/nestable-jobs/list", 200, groups_with_wo(true)),
            ("/api/nesting/work-package-manifest", 200, crate::integrations::fulcrum::tests::MANIFEST.into()),
            ("/api/attachments/6650bbbbbbbbbbbbbbbbbbbb/download", 200, PLATE_IN.into()),
            ("/operations/list", 200, steps()),
            ("/api/items/list/v2", 200, "[]".into()),
            ("/api/attachments/list", 200, "[]".into()),
            ("/api/attachments", 403, String::new()),
            ("/nesting-setup", 200, r#"{"validationIssues":[{"type":"plate","severity":"error","index":0,"message":"No material item"}]}"#.into()),
        ]);
        let (mut a, ctx) = loaded(url);
        a.erp_open_step(0, 0);
        wait(&mut a, &ctx, |a| a.erp.import.is_none());
        a.run_nesting();
        a.erp_send();
        wait(&mut a, &ctx, |a| a.erp.send.is_none());
        let m = &a.erp.msg;
        assert!(!a.erp.msg_ok && m.contains("but Fulcrum can't track or cost it: Sheet 1") && m.contains("(and 1 more)") && m.contains("its nest report isn't attached"), "{m}");
        assert!(a.erp.notes.iter().any(|n| n == "Sheet 1 (error): No material item"), "{:?}", a.erp.notes);
        assert_eq!(&a.status, m, "the status line says the same");
        assert!(a.erp_job.as_ref().unwrap().sent.is_some(), "the nest itself was stored");
    }

    #[test]
    fn a_material_whose_drawing_cant_be_read_holds_the_send_back() {
        // F36: the 5052 panel's drawing can't be fetched, so it gets no job;
        // the 304 job alone would wipe 5052's sheets off the step: refused.
        // The same when it has no drawing attached at all.
        for d in [Drawing::Missing, Drawing::None] {
            let (url, seen) = mock_two_materials(d);
            let (mut a, ctx) = loaded(url);
            let before = a.jobs.len();
            a.erp_open_step(0, 0);
            wait(&mut a, &ctx, |a| a.erp.import.is_none());
            assert_eq!(a.jobs.len(), before + 1);
            let why = if d == Drawing::Missing { "no drawing could be read" } else { "no DXF drawing attached" };
            assert!(a.erp.notes.iter().any(|n| n.contains(why)), "{:?}", a.erp.notes);
            a.run_nesting();
            a.erp_send();
            assert!(a.erp.send.is_none() && a.erp.msg.contains("5052 AL 1/8\": its job isn't open here"), "{}", a.erp.msg);
            // A 304 job made before jobs knew their step's materials learns
            // them when the 5052 row is opened, though no job is made for it.
            a.erp_job.as_mut().unwrap().step_materials.clear();
            a.erp_open_step(1, 0);
            wait(&mut a, &ctx, |a| a.erp.import.is_none());
            assert_eq!(a.jobs.len(), before + 1);
            assert!(a.erp.msg.contains("No job made for 5052 AL 1/8\""), "{}", a.erp.msg);
            a.erp_send();
            assert!(a.erp.send.is_none() && a.erp.msg.contains("5052 AL 1/8\": its job isn't open here"), "{}", a.erp.msg);
            assert!(!seen.lock().unwrap().iter().any(|s| s.0.starts_with("PUT ")));
        }
    }

    #[test]
    fn work_imported_early_goes_to_the_planners_work_order_once_it_exists() {
        // F22: imported from Waiting (no work order), sent once the planner made one.
        let (url, seen) = mock_planner(true);
        let (mut a, ctx) = loaded(url);
        a.erp.sel_group = 0;
        import_jo1(&mut a, &ctx);
        assert!(a.erp_job.as_ref().unwrap().work_order.is_none());
        assert_eq!(a.cfg.machine().name, "Fiber 1", "the operation's machine");
        a.run_nesting();
        a.erp_send();
        wait(&mut a, &ctx, |a| a.erp.send.is_none());
        assert!(a.erp.msg_ok, "{} {:?}", a.erp.msg, a.erp.notes);
        assert_eq!(a.erp_job.as_ref().unwrap().work_order.as_ref().unwrap().op_id, STEP_ID);
        assert!(a.erp.notes.iter().any(|n| n.contains("WO-318")), "{:?}", a.erp.notes);
        let seen = seen.lock().unwrap();
        assert!(!seen.iter().any(|s| s.0 == "POST /api/work-orders"));
        assert!(seen.iter().any(|s| s.0.starts_with("PUT ")));
    }

    #[test]
    fn a_job_from_the_erp_starts_with_the_gas_of_the_machine_its_work_runs_on() {
        use crate::gas::Gas;
        // GS12, F21: the work order's step is scheduled on the 6 kW machine
        // (Fiber 2, saved with oxygen) while Fiber 1 (nitrogen) is in use.
        // The job is made for Fiber 2, so it starts with oxygen.
        let ctx = egui::Context::default();
        let (url, _seen) = mock_planner(true);
        let mut a = planner_app(url);
        a.cfg.machines[0].pick_gas(Gas::Nitrogen);
        a.cfg.machines[1].pick_gas(Gas::Oxygen);
        a.erp_refresh();
        wait(&mut a, &ctx, |a| a.erp.load.is_none());
        a.erp_open_step(0, 0);
        wait(&mut a, &ctx, |a| a.erp.import.is_none());
        assert!(a.erp.msg_ok, "{} {:?}", a.erp.msg, a.erp.notes);
        assert_eq!(a.cfg.machine().name, "Fiber 2");
        assert_eq!(a.spec.gas, Some(Gas::Oxygen), "Fiber 2's gas");
        // Work taken from Waiting runs on its operation's machine, Fiber 1
        // (saved with air here), while Fiber 2 is in use: an air job.
        let (url, _seen) = mock_planner(true);
        let mut a = planner_app(url);
        a.cfg.machines[0].pick_gas(Gas::Air);
        a.cfg.machines[1].pick_gas(Gas::Oxygen);
        a.cfg.active_machine = 1;
        a.erp_refresh();
        wait(&mut a, &ctx, |a| a.erp.load.is_none());
        a.erp.sel_group = 0;
        import_jo1(&mut a, &ctx);
        assert!(a.erp.msg_ok, "{} {:?}", a.erp.msg, a.erp.notes);
        assert_eq!(a.cfg.machine().name, "Fiber 1");
        assert_eq!(a.spec.gas, Some(Gas::Air), "Fiber 1's gas");
    }

    #[test]
    fn without_the_planners_work_order_nothing_is_sent() {
        let (url, seen) = mock_planner(false);
        let (mut a, ctx) = loaded(url);
        import_jo1(&mut a, &ctx);
        a.run_nesting();
        a.erp_send();
        wait(&mut a, &ctx, |a| a.erp.send.is_none());
        assert!(!a.erp.msg_ok && a.erp.msg.contains("planner makes it"), "{}", a.erp.msg);
        assert!(a.erp_job.as_ref().unwrap().work_order.is_none());
        let seen = seen.lock().unwrap();
        assert!(!seen.iter().any(|s| s.0 == "POST /api/work-orders" || s.0.starts_with("PUT ")));
    }

    #[test]
    fn import_nest_and_send_through_the_app() {
        use crate::integrations::fulcrum::tests::{GROUPS, MANIFEST};
        let (url, seen) = crate::integrations::mock::mock(vec![
            ("/api/nesting/nestable-jobs/list", 200, GROUPS.into()),
            ("/api/nesting/work-package-manifest", 200, MANIFEST.into()),
            ("/api/attachments/6650bbbbbbbbbbbbbbbbbbbb/download", 200, PLATE_IN.into()),
            ("/api/work-orders", 200, r#"{"id":"6650cccccccccccccccccccc"}"#.into()),
            ("/operations/list", 200, r#"[{"id":"woop9","order":1,"jobOperations":[{"jobId":"6650aaaaaaaaaaaaaaaaaaaa","jobOperationId":"jo1"}]}]"#.into()),
            ("/api/items/list/v2", 200, stock("item-ss", "304 SS")),
            ("/api/attachments/list", 200, "[]".into()),
            ("/api/attachments", 200, r#"{"id":"6650f4f4f4f4f4f4f4f4f4f4"}"#.into()),
            ("/nesting-setup", 200, r#"{"validationIssues":[]}"#.into()),
        ]);
        let mut a = App::new(None);
        let ctx = egui::Context::default();
        // This shop setting: the app makes the work order on the first send.
        *a.cfg.integration_mut(Provider::Fulcrum) = Integration { base_url: url, units: Units::Inch, work_orders: WorkOrders::App, ..Integration::new(Provider::Fulcrum) };
        a.erp.session_token = "tok".into();
        let jobs_before = a.jobs.len();

        a.erp_refresh();
        wait(&mut a, &ctx, |a| a.erp.load.is_none());
        assert_eq!(a.erp.groups.len(), 1, "{}", a.erp.msg);
        import_jo1(&mut a, &ctx);
        assert!(a.erp.msg_ok, "{} {:?}", a.erp.msg, a.erp.notes);
        assert_eq!(a.jobs.len(), jobs_before + 1);
        assert_eq!(a.job_name, "304 SS 1/4\" Laser");
        assert_eq!((a.parts.len(), a.parts[0].name.as_str(), a.parts[0].qty), (1, "BRK-1 rev B", 12));
        assert!((a.parts[0].w - 101.6).abs() < 1e-6, "inches became mm");
        assert_eq!((a.spec.material, a.spec.thickness), (1, 6.35), "304 stainless, 1/4 inch");
        assert_eq!(a.erp_job.as_ref().unwrap().material_id, "SS-304-Sheet-0.25");
        assert!(!a.erp_can_send(), "nothing nested yet");

        a.run_nesting();
        assert_eq!(a.placed_of(0), 12);
        a.erp_send();
        wait(&mut a, &ctx, |a| a.erp.send.is_none());
        assert!(a.erp.msg_ok, "{} {:?}", a.erp.msg, a.erp.notes);
        let l = a.erp_job.clone().unwrap();
        assert_eq!(l.work_order.unwrap().op_id, "woop9");
        assert!(l.sent.is_some());
        // The job list keeps the link (it is saved with the job).
        a.store_job();
        assert!(a.jobs[a.cur_job].erp.as_ref().unwrap().work_order.is_some());

        let seen = seen.lock().unwrap();
        let put = seen.iter().find(|s| s.0.starts_with("PUT ")).unwrap();
        let b: serde_json::Value = serde_json::from_str(&put.2).unwrap();
        assert_eq!(b["parts"][0]["quantity"], 12);
        assert_eq!(b["parts"][0]["jobOperationQuantities"][0]["jobOperationId"], "jo1");
        assert_eq!(b["parts"][0]["itemId"], "it1");
        assert!((b["parts"][0]["surfaceArea"].as_f64().unwrap() - 8.0).abs() < 1e-3, "4 × 2 in²");
        let sheets: u64 = b["plates"].as_array().unwrap().iter().map(|p| p["count"].as_u64().unwrap()).sum();
        assert_eq!(sheets as usize, a.result.sheets.len());
        assert!((b["plates"][0]["dimensionX"].as_f64().unwrap() - a.spec.w / 25.4).abs() < 1e-3);
    }

    /// JOB-12: waiting work of one sales order against a live Fulcrum, through
    /// the window's own steps: list, import, nest on 60 × 120 in, send. Run by
    /// hand on orders made for testing. Without NESTPRO_LIVE_SEND it only
    /// reads. `FULCRUM_API_TOKEN`, `NESTPRO_LIVE_ORDER` (the jobs are named
    /// `<order>-1`, …; no other job is touched), `NESTPRO_LIVE_MODE`
    /// (`waiting` makes the work orders, `planner` needs one, `orders` opens
    /// the planner's), `NESTPRO_LIVE_ONLY` (part of a material's name),
    /// `NESTPRO_LIVE_TIMES` (sends), `NESTPRO_LIVE_DIR` (nest reports).
    #[test]
    #[ignore]
    fn live_order() {
        let var = |k: &str| std::env::var(k).unwrap_or_default();
        let (token, order) = (var("FULCRUM_API_TOKEN"), var("NESTPRO_LIVE_ORDER"));
        if token.trim().is_empty() || order.trim().is_empty() {
            return;
        }
        let (mode, only, send) = (var("NESTPRO_LIVE_MODE"), var("NESTPRO_LIVE_ONLY"), var("NESTPRO_LIVE_SEND") == "yes");
        let ours = format!("{}-", order.trim());
        let ctx = egui::Context::default();
        let done = |a: &mut App, idle: &dyn Fn(&App) -> bool| {
            let t = std::time::Instant::now();
            while !idle(a) {
                a.erp_poll(&ctx);
                assert!(t.elapsed().as_secs() < 600, "no answer in 10 minutes");
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        };
        let start = || {
            let mut a = App::new(None);
            let work_orders = if mode == "waiting" { WorkOrders::App } else { WorkOrders::Planner };
            *a.cfg.integration_mut(Provider::Fulcrum) = Integration { units: Units::Inch, work_orders, ..Integration::new(Provider::Fulcrum) };
            a.cfg.nesting.units = crate::units::LenUnit::Inch;
            a.erp.session_token = token.trim().into();
            // Work orders are found by their name, which carries the order's number.
            a.erp.filter.search = order.trim().into();
            a.erp_refresh();
            done(&mut a, &|a| a.erp.load.is_none());
            assert!(a.erp.msg_ok, "{}", a.erp.msg);
            a
        };
        let list = start();
        let mine = |o: &erp::OpenOp| o.job.name.starts_with(&ours);
        for g in &list.erp.groups {
            println!("LIST {} | {} | open {:?} | work orders {:?}", g.material.name, g.operation.name, g.open.iter().map(|o| (&o.job.name, o.qty)).collect::<Vec<_>>(), g.nests.iter().map(|n| (&n.work_order.name, &n.status, n.nested, n.sheets, n.parts)).collect::<Vec<_>>());
        }
        let rows: Vec<usize> = (0..list.erp.groups.len()).filter(|&k| list.erp.groups[k].material.name.contains(&only)).collect();
        let mut opened: BTreeSet<String> = BTreeSet::new();
        for k in rows {
            let g = &list.erp.groups[k];
            let nest = g.nests.iter().position(|n| n.work_order.name.contains(order.trim()) && !n.finished());
            if mode == "orders" && nest.is_none_or(|n| !opened.insert(g.nests[n].op_id.clone())) || mode != "orders" && !g.open.iter().any(mine) {
                continue;
            }
            let mut a = start();
            let first = a.jobs.len();
            if mode == "orders" {
                a.erp_open_step(k, nest.unwrap());
            } else {
                a.erp.sel_group = k;
                a.erp.picked = a.erp.groups[k].open.iter().filter(|o| mine(o)).map(|o| (o.job.id.clone(), o.op_id.clone())).collect();
                a.erp_import();
            }
            done(&mut a, &|a| a.erp.import.is_none());
            println!("IMPORT ok={} {} {:?}", a.erp.msg_ok, a.erp.msg, a.erp.notes);
            assert!(a.jobs.len() > first, "nothing imported");
            for i in first..a.jobs.len() {
                a.open_job(i);
                assert!(a.parts.iter().flat_map(|p| &p.erp).all(|d| d.job_name.starts_with(&ours)), "a job of another order: nothing is sent");
                if mode != "orders" {
                    a.job_name = format!("SO {} TEST DO NOT CUT {}", order.trim(), a.job_name);
                }
                (a.spec.w, a.spec.h) = (120.0 * 25.4, 60.0 * 25.4);
                a.run_nesting();
                a.store_job();
                println!("NEST {} | material {} | {} sheets | {}", a.job_name, a.erp_job.as_ref().map_or("", |l| &l.material_id), a.sheets_cut(), a.status);
                for (n, p) in a.parts.iter().enumerate() {
                    println!("  PART {} {:.3} x {:.3} in, ordered {}, placed {}, for {:?}", p.name, p.w / 25.4, p.h / 25.4, p.qty, a.placed_of(n), p.erp.iter().map(|d| (&d.job_name, d.qty)).collect::<Vec<_>>());
                }
                if !var("NESTPRO_LIVE_DIR").is_empty() {
                    let (name, pdf) = crate::engine::nestreport::file(&a.current_jobfile(), a.cfg.nesting.units).unwrap();
                    std::fs::write(std::path::Path::new(&var("NESTPRO_LIVE_DIR")).join(name), pdf).unwrap();
                }
            }
            for _ in 0..if send { var("NESTPRO_LIVE_TIMES").parse().unwrap_or(1) } else { 0 } {
                a.erp_send();
                done(&mut a, &|a| a.erp.send.is_none());
                println!("SEND ok={} {}\n  notes {:?}\n  work order {:?}", a.erp.msg_ok, a.erp.msg, a.erp.notes, a.erp_job.as_ref().and_then(|l| l.work_order.as_ref()));
            }
        }
    }

    #[test]
    fn an_inch_drawing_becomes_a_part_in_mm_with_its_orders() {
        // A 4 × 2 inch plate, units stated in the header.
        let dxf = PLATE_IN;
        let d = |job: &str, qty: u32| erp::Demand { provider: Provider::Fulcrum, job_id: job.into(), job_name: job.into(), op_id: "o".into(), item_to_make_id: String::new(), item_id: "i".into(), qty, customer: String::new(), due: String::new(), drawing_id: "a".into(), drawing_name: "p.dxf".into(), order: Default::default() };
        let ip = ImportPart { description: String::new(), name: "PLT-1".into(), drawing: erp::DrawingRef { id: "a".into(), file_name: "p.dxf".into(), op_specific: false }, demands: vec![d("j1", 3), d("j2", 4)], material: None };
        let (p, notes, _) = part_from(&ip, dxf, Units::Millimeter, &Default::default(), 0).unwrap();
        assert!((p.w - 101.6).abs() < 1e-6 && (p.h - 50.8).abs() < 1e-6, "{} × {}", p.w, p.h);
        assert_eq!((p.qty, p.erp.len(), p.name.as_str()), (7, 2, "PLT-1"));
        assert!(notes.iter().any(|n| n.contains("DIM")), "{notes:?}");
        // Without a unit in the file, the setting decides.
        let bare = dxf.replace("9\n$INSUNITS\n70\n1\n", "");
        let (q, _, _) = part_from(&ip, &bare, Units::Inch, &Default::default(), 0).unwrap();
        assert!((q.w - 101.6).abs() < 1e-6);
        let (q, _, _) = part_from(&ip, &bare, Units::Millimeter, &Default::default(), 0).unwrap();
        assert!((q.w - 4.0).abs() < 1e-6);
        // A 1 inch hole in a file without a unit stays round at the inch setting.
        let holed = bare.replace("0\nENDSEC\n0\nEOF", "0\nCIRCLE\n8\n0\n10\n2\n20\n1\n40\n0.5\n0\nENDSEC\n0\nEOF");
        let (q, _, _) = part_from(&ip, &holed, Units::Inch, &Default::default(), 0).unwrap();
        let h = &q.custom.as_ref().unwrap().holes[0];
        assert!(h.len() > 20, "a 1 inch hole in {} pieces", h.len());
    }
}
