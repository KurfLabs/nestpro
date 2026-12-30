//! The headless engine: one job and the rules that change it, without a window.
//!
//! The GUI (`App`), the command line (`cli.rs`) and the MCP server (`mcp.rs`)
//! all go through the functions here, so a rule lives in one place and the
//! agent interfaces keep up with the GUI. `ops.rs` lists every operation an
//! agent can run (the registry the CLI and the MCP tools are built from);
//! `render.rs` draws a sheet or a part to PNG/SVG so an agent can look at it.

pub mod agents;
pub mod arcview;
pub mod arrange;
pub mod bevel;
pub mod bpf;
pub mod breakelems;
pub mod catalogue;
pub mod contours;
pub mod cut3d;
pub mod cutorder;
pub mod drops;
pub mod feedback;
pub mod folderops;
pub mod grain;
pub mod help;
pub mod imports;
pub mod inuse;
pub mod librarycheck;
pub mod leadclearance;
pub mod overflow;
pub mod material;
pub mod materialedit;
pub mod materialops;
pub mod measure;
pub mod ops;
pub mod pattern;
pub mod planmemo;
pub mod posts;
pub mod qualityguide;
pub mod repeats;
pub mod readback;
pub mod ready;
pub mod refresh;
pub mod render;
pub mod resize;
pub mod rollout;
pub mod selection;
pub mod session;
pub mod setup;
pub mod shop;
pub mod shred;
pub mod updates;
pub mod answers;
pub mod markproof;
pub mod partcheck;
pub mod practice;
pub mod workorder;
pub mod workorderops;
pub mod sheetpick;
pub mod smooth;
pub mod spread;
pub mod sheetlist;
pub mod stockflow;
pub mod tube;
pub mod bars;
pub mod barpaper;
pub mod pdf;
pub mod nestreport;
pub mod barstock;
pub mod tubeplan;
pub mod programstatus;
pub mod tubeprogram;
pub mod tubeplay;
pub mod tubebook;
pub mod tubesizes;
pub mod tubecam;
pub mod tubestep;
pub mod tubedxf;
pub mod tubelt8;
pub mod tubebench;
pub mod tubebpx;

use crate::cnc::{self, ManualCut, SheetPlan};
use crate::cutoff::{self, CutKind, CutLine};
use crate::dxf;
use crate::jobfile::{self, JobFile};
use crate::nest::{self, dist, NestResult, Part, PartTech, Placed, SheetFormat, Shape, SheetSpec, P};
use crate::settings::{self, AppSettings};
use crate::stock::Stock;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// TU23: the job's two kinds of work. A default sheet size alone is no work.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct JobWork {
    pub kind: &'static str,
    pub sheet_parts: usize,
    pub sheet_pieces: u64,
    pub sheets: usize,
    pub tube_parts: usize,
    pub tube_pieces: u64,
}

pub fn work_kind(sheet_parts: usize, sheets: usize, tube_parts: usize) -> &'static str {
    match (sheet_parts > 0 || sheets > 0, tube_parts > 0) {
        (true, true) => "Sheet + Tube",
        (true, false) => "Sheet",
        (false, true) => "Tube",
        (false, false) => "Empty",
    }
}

/// UX10: the order total can exceed any individual part's quantity.
/// Count the selected designs directly, without expanding their copies.
pub fn ordered_pieces<'a>(parts: impl IntoIterator<Item = &'a Part>) -> u64 {
    parts.into_iter().map(|part| u64::from(part.qty)).sum()
}

pub fn job_work(parts: &[Part], sheets: usize, tubes: &[tube::TubePart]) -> JobWork {
    JobWork {
        kind: work_kind(parts.len(), sheets, tubes.len()),
        sheet_parts: parts.len(),
        sheet_pieces: ordered_pieces(parts),
        sheets,
        tube_parts: tubes.len(),
        tube_pieces: tubes.iter().map(|p| u64::from(p.qty)).sum(),
    }
}

// ---------------------------------------------------------------------------
// The machine context: settings, the machine's post and technology file.
// ---------------------------------------------------------------------------

/// What the active machine brings: its post-processor, BLM output, CT1 values.
pub struct Ctx {
    pub cfg: AppSettings,
    /// The library folder: the sheet stock lives there (`stock::Stock::file`),
    /// shared with the window.
    pub library_dir: PathBuf,
    pub post: crate::post::PostConfig,
    pub blm: crate::blm::BlmSettings,
    pub tech: crate::ct1::MachineTech,
    /// Who the agent works for (this PC's user, marked as an agent) and the
    /// clock it goes by: what it saves to the Library records them (LB5).
    pub who: crate::shared::Who,
    pub clock: crate::shared::Clock,
    /// What this session has seen of the holds on jobs in use, to judge when
    /// one is gone (CU7). Agents never hold a job (CU12).
    pub watch: inuse::Watch,
    /// This PC's settings folder: the material list lives there when the PC
    /// has no Library (MA14).
    pub pc_dir: PathBuf,
    /// The program version this session runs as: the package version (a
    /// test plays a PC on another version). Recorded in the shop's PCs list
    /// (SH4).
    pub version: String,
    /// Where the public release list comes from (UP11): GitHub on Windows
    /// builds with the installer, a made-up list for tests and screenshots
    /// (`NESTPRO_FAKE_RELEASES`), none on Linux. Tests never read GitHub.
    pub releases: crate::updates::Source,
    /// Sheet plans kept from earlier calls, given back while nothing they
    /// were made from has changed.
    pub plans: planmemo::PlanMemo,
    /// A token for the order system given to this session alone (a test's
    /// stand-in server); empty: the one remembered on this PC, else the
    /// system's environment variable (F37).
    pub erp_token: String,
}

/// The post library of a machine: built-in values when it names none. One it
/// names that can't be read is listed in `missing`, and export and `program`
/// refuse (EXP2) instead of writing the built-in form.
pub fn load_post(m: &settings::Machine) -> crate::post::PostConfig {
    let loaded = if m.post_lib.is_empty() { None } else { crate::post::PostConfig::load(Path::new(&m.post_lib)) };
    let mut p = loaded.unwrap_or_default();
    p.omax = m.output == settings::Output::Omax;
    p.missing = unreadable_post_files(m);
    p.unknown = m.unknown_post.clone();
    p.bystar = bystar_post(m);
    p
}

/// BV61: a ByStar Fiber laser's post, its files read now; None for a
/// machine on another post.
pub fn bystar_post(m: &settings::Machine) -> Option<Box<crate::bystar::Post>> {
    (m.output == settings::Output::ByStar && m.unknown_post.is_empty()).then(|| Box::new(crate::bystar::Post::load(&m.bystar)))
}

/// EXP2: the post files a machine names that can't be read: its post library,
/// and on an LC5 its BLM post files. An empty path means the built-in values.
pub fn unreadable_post_files(m: &settings::Machine) -> Vec<String> {
    let mut files = vec![&m.post_lib];
    if m.output == settings::Output::BlmSiemens {
        files.extend([&m.blm_ps1, &m.blm_cf1]);
    }
    if m.output == settings::Output::ByStar {
        files.extend([&m.bystar.ps1, &m.bystar.cf1]);
    }
    files.into_iter().filter(|f| !f.is_empty() && std::fs::File::open(f.as_str()).is_err()).cloned().collect()
}

/// Make `m` the machine the rules use: its BLM post values and CT1 technology
/// file (cutting zones, lead-ins, joints, grouping). Shared with the GUI's
/// Settings → Apply.
pub fn install_machine(m: &settings::Machine, lantek_dir: &str) -> crate::ct1::MachineTech {
    crate::blm::set_adi(crate::blm::AdiParams::from_files(&m.blm_ps1, &m.blm_cf1));
    let t = crate::ct1::MachineTech::for_machine(m, lantek_dir);
    crate::ct1::set_active(t.clone());
    t
}

/// Read the material list from where it lives and answer from it (MA14):
/// the Library's, or this PC's own when it has no Library. The first time
/// this PC points at a Library, its own list joins the Library's first
/// (MA28; `by` says who for the list's file): what that did is given, so a
/// job open in this PC's numbering takes the Library's. While the list
/// can't be read (the Library is out of reach) the list in use stays;
/// `first` (starting up) uses this PC's own instead (`materials::fallback`).
/// `by` None: read only, never join (a screenshot run writes to no
/// Library). Shared with the window.
pub fn load_materials(library_dir: &Path, pc_dir: &Path, cfg: &AppSettings, first: bool, by: Option<&dyn Fn() -> crate::shared::Saved>) -> Result<Option<crate::materials::JoinedNow>, String> {
    load_materials_on(library_dir, pc_dir, cfg, first, by, crate::updates::VERSION)
}

/// `load_materials` by a program on `version`, which a list it stores
/// records (UP5); it never stores over a list a newer version wrote (UP7).
pub fn load_materials_on(library_dir: &Path, pc_dir: &Path, cfg: &AppSettings, first: bool, by: Option<&dyn Fn() -> crate::shared::Saved>, version: &str) -> Result<Option<crate::materials::JoinedNow>, String> {
    let home = crate::materials::Home::of(library_dir, pc_dir);
    let joined = match by {
        Some(by) => crate::materials::join(&home, pc_dir, cfg, by, version),
        None => Ok(None),
    };
    match crate::materials::load(&home, pc_dir, cfg) {
        Ok(l) => {
            material::install(l);
            joined
        }
        Err(e) => {
            if first {
                material::install(crate::materials::fallback(&home, pc_dir, cfg));
            }
            Err(e)
        }
    }
}

/// The machine's part gap and sheet margin for a sheet's material and
/// thickness (MTL9; the margin is the widest of the machine's four), each None
/// when the machine file has none.
pub fn machine_spacing(spec: &SheetSpec) -> (Option<f64>, Option<f64>) {
    let t = crate::ct1::for_spec(spec);
    (t.part_gap, t.sheet_margin())
}

/// "Use machine values": take the machine's part gap and margin for the
/// sheet's material and thickness into the sheet. Our choice: the sheet's
/// spacing is never changed by itself when the material or thickness
/// changes; this is the one-click action (window and agents). Says what it set.
pub fn use_machine_spacing(spec: &mut SheetSpec, gap: bool, margin: bool) -> Result<String, String> {
    let (g, m) = machine_spacing(spec);
    let mut said = vec![];
    if let (true, Some(g)) = (gap, g) {
        spec.gap = g;
        said.push(format!("part gap {g} mm"));
    }
    if let (true, Some(m)) = (margin, m) {
        spec.margin = m;
        said.push(format!("margin {m} mm"));
    }
    if said.is_empty() {
        return Err(format!(
            "The machine file has no part gap or margins for {} {} mm ({}); the sheet keeps gap {} mm and margin {} mm.",
            material::name_or(spec.material, "?"),
            spec.thickness,
            crate::ct1::for_spec(spec).table_label(),
            spec.gap,
            spec.margin
        ));
    }
    Ok(format!("Machine spacing: {}.", said.join(", ")))
}

/// AG4: which of Settings → Machines an agent names: its number as
/// `machines` lists it (from 1) or its name, any case. An unknown one is
/// refused with the machines there are.
pub fn find_machine(cfg: &AppSettings, which: &str) -> Result<usize, String> {
    let w = which.trim();
    let k = match w.parse::<usize>() {
        Ok(n) => n.checked_sub(1).filter(|&k| k < cfg.machines.len()),
        Err(_) => cfg.machines.iter().position(|m| m.name.trim().eq_ignore_ascii_case(w)),
    };
    k.ok_or_else(|| {
        if cfg.machines.is_empty() {
            format!("There's no machine '{w}': Settings → Machines & output has no machines. Leave machine out to write for the built-in one.")
        } else {
            format!("There's no machine '{w}' in Settings → Machines & output. Name one by its number or name: {}.", machine_list(cfg, |_| true))
        }
    })
}

/// "1 Laser 01 (laser, iso), 2 …" for the machines `keep` keeps.
fn machine_list(cfg: &AppSettings, keep: impl Fn(&settings::Machine) -> bool) -> String {
    cfg.machines.iter().enumerate().filter(|(_, m)| keep(m)).map(|(i, m)| format!("{} {} ({}, {})", i + 1, m.name, m.kind.key(), m.output.key())).collect::<Vec<_>>().join(", ")
}

/// AG4: the machine one agent call writes its programs for — its post,
/// BLM switches and technology file — without changing the settings or
/// the job. The machine in use comes back when this is dropped.
pub struct CallMachine {
    pub post: crate::post::PostConfig,
    pub blm: crate::blm::BlmSettings,
    /// " Written for machine 2 (…), this call only." when one was named.
    pub note: String,
    _tech: Option<(crate::ct1::ForNow, AdiBack)>,
}

/// The BLM post values in use before a call's machine (AG4).
struct AdiBack(crate::blm::AdiParams);

impl Drop for AdiBack {
    fn drop(&mut self) {
        crate::blm::set_adi(self.0);
    }
}

impl CallMachine {
    /// `which` None: the active machine, as it is. Named: that machine (see
    /// `find_machine`), only for a job set for what it does — picking it in
    /// the window also sets the job to it, which a program or an export
    /// never does, so a job set for something else is refused with how to
    /// fix it.
    pub fn of(ctx: &Ctx, which: Option<&str>, job: crate::machine::MachineKind) -> Result<CallMachine, String> {
        let Some(which) = which else {
            // EXP2: an active machine whose post files couldn't be read is
            // loaded afresh for the call, so a shop folder that is back is
            // picked up.
            if ctx.post.missing.is_empty() {
                return Ok(CallMachine { post: ctx.post.clone(), blm: ctx.blm.clone(), note: String::new(), _tech: None });
            }
            return Ok(Self::load_in(&ctx.cfg.lantek_dir, &ctx.cfg.machine(), String::new()));
        };
        let k = find_machine(&ctx.cfg, which)?;
        let m = &ctx.cfg.machines[k];
        if m.kind != job {
            let same = machine_list(&ctx.cfg, |x| x.kind == job);
            let other = if same.is_empty() { String::new() } else { format!(", or name a {} machine: {same}", job.key()) };
            return Err(format!(
                "Machine {} ({}) is a {} machine, but this job is set for {}. Set the job to it first with set-sheet machine={} (what picking it in the window does){other}.",
                k + 1,
                m.name,
                m.kind.key(),
                job.key(),
                m.kind.key()
            ));
        }
        let note = format!(" Written for machine {} ({}, {}), this call only.", k + 1, m.name, m.output.key());
        if k == ctx.cfg.active_machine && ctx.post.missing.is_empty() {
            return Ok(CallMachine { post: ctx.post.clone(), blm: ctx.blm.clone(), note, _tech: None });
        }
        Ok(Self::load_in(&ctx.cfg.lantek_dir, m, note))
    }

    /// EXP4: machine `m` of the settings (Lantek folder `lantek_dir`) in use
    /// until this is dropped: its post, BLM post values and technology file,
    /// read now.
    pub fn load_in(lantek_dir: &str, m: &settings::Machine, note: String) -> CallMachine {
        let back = AdiBack(crate::blm::adi());
        crate::blm::set_adi(crate::blm::AdiParams::from_files(&m.blm_ps1, &m.blm_cf1));
        let tech = crate::ct1::use_for_now(crate::ct1::MachineTech::for_machine(m, lantek_dir));
        CallMachine { post: load_post(m), blm: blm_base(m), note, _tech: Some((tech, back)) }
    }
}

/// BLM output before a machine is applied (the window starting).
impl Default for crate::blm::BlmSettings {
    fn default() -> Self {
        crate::blm::BlmSettings::for_machine("")
    }
}

/// BLM output switches of a machine.
pub fn blm_base(m: &settings::Machine) -> crate::blm::BlmSettings {
    let mut b = crate::blm::BlmSettings::for_machine(&m.name);
    b.on = m.output == settings::Output::BlmSiemens;
    b.gas_id = m.gas_id;
    b.gas_name = m.gas_name.clone();
    b
}

/// BLM settings with the job's name, material, thickness and gas filled in
/// (material name and code in programs from the material list; the gas: GS11).
pub fn blm_for(spec: &SheetSpec, base: &crate::blm::BlmSettings, job_name: &str) -> crate::blm::BlmSettings {
    let b = crate::blm::BlmSettings::for_spec(spec, &base.machine, job_name);
    let (mat_name, mat_id) = material::program(spec.material);
    let gas = job_gas(spec, base);
    crate::blm::BlmSettings { on: base.on, gas_id: gas.number, gas_name: gas.program_name, mat_name, mat_id, ..b }
}

/// The gas a job is cut with, as its programs name it (GS11): its own, else
/// the machine's gas as saved in Settings → Machines (`base`, from
/// `blm_base`), even a number and name that aren't the list's pair.
pub fn job_gas(spec: &SheetSpec, base: &crate::blm::BlmSettings) -> crate::gas::JobGas {
    crate::gas::JobGas::of(spec.gas, base.gas_id, &base.gas_name)
}

/// What picking a job's gas changed, in words (GS14): the gas, the machine
/// file's section and the technology table's record picked again for it,
/// whether the automatic lead tables changed, on how many parts the
/// automatic micro-joints followed, and the job's cut time. The nested
/// sheets stay as they are; `before` and `after` are the job's sheet
/// settings, `old` and `parts` its parts, the sheets those of the job.
pub fn gas_change_note(old: &[Part], parts: &[Part], sheets: &[Vec<Placed>], formats: &[SheetFormat], manual: &[Vec<ManualCut>], before: &SheetSpec, after: &SheetSpec, base: &crate::blm::BlmSettings) -> String {
    let (g0, g1) = (job_gas(before, base), job_gas(after, base));
    if before.gas == after.gas {
        return format!("Gas: already {}.", g1.label());
    }
    let whose = |g: &crate::gas::JobGas| if g.own { g.label() } else { format!("{} (the machine's)", g.label()) };
    let mut said = vec![format!("Gas: {} → {}", whose(&g0), whose(&g1))];
    let (t0, t1) = (crate::ct1::for_spec(before), crate::ct1::for_spec(after));
    let section = |t: &crate::ct1::MachineTech| t.applied().map_or("none (the machine's own values)".to_string(), |s| s.label());
    if t0.section == t1.section {
        said.push(format!("machine table section unchanged: {}", section(&t1)));
    } else {
        said.push(format!("machine table section {} → {}", section(&t0), section(&t1)));
    }
    let record = |spec: &SheetSpec, t: &crate::ct1::MachineTech| {
        let files = &t.speed_files;
        let keys = crate::techtable::Keys::for_spec(spec, files.gas);
        match files.table.as_ref().and_then(|tb| tb.pick(&keys).map(|(i, _)| tb.records[i].label())) {
            Some(l) => l,
            None if files.table.is_some() => "none".to_string(),
            None => "no technology table".to_string(),
        }
    };
    let (r0, r1) = (record(before, &t0), record(after, &t1));
    if r0 == r1 {
        said.push(format!("technology record unchanged: {r1}"));
    } else {
        said.push(format!("technology record {r0} → {r1}"));
    }
    said.push(if t0.leads == t1.leads {
        "automatic lead tables unchanged".to_string()
    } else {
        "automatic leads follow the new section's lead tables (leads moved by hand stay)".to_string()
    });
    // Parts that have micro-joints and whose gap or spacing changed.
    let joints = |t: &Option<PartTech>| t.map(|t| (t.joint_width, t.joint_every));
    let has_joints = |t: &Option<PartTech>| t.is_some_and(|t| t.joint_every > 0.0 || t.micro_joints > 0 || t.joint_features.iter().flatten().any(|r| r.1 != nest::JointRule::Off) || t.joint_picks.iter().any(Option::is_some));
    let followed = old.iter().zip(parts).filter(|(a, b)| (has_joints(&a.tech) || has_joints(&b.tech)) && joints(&a.tech) != joints(&b.tech)).count();
    said.push(match followed {
        0 => "automatic micro-joints unchanged".to_string(),
        n => format!("automatic micro-joints follow the new gas on {n} part{} (a joint gap or spacing set by hand stays)", if n == 1 { "" } else { "s" }),
    });
    if sheets.is_empty() {
        said.push("no nested sheets".to_string());
    } else {
        let time = |parts: &[Part], spec: &SheetSpec| plans(parts, sheets, formats, spec, manual).iter().map(|p| p.seconds).sum::<f64>();
        said.push(format!("{} nested sheet(s) kept; cut time {:.1} s → {:.1} s", sheets.len(), time(old, before), time(parts, after)));
    }
    format!("{}.", said.join("; "))
}

/// A gas picked for a job (GS14, GS15).
#[derive(Clone, Debug, PartialEq)]
pub struct GasPick {
    /// The job's gas changed. Picking the gas it already has changes nothing:
    /// nothing to save, back up or undo.
    pub changed: bool,
    /// What changed, in words (`gas_change_note`).
    pub note: String,
}

/// Pick a job's gas (GS14, GS15): `spec`, the job's sheet settings, takes
/// `gas` as the job's own. The nested sheets, parts and leads moved by hand
/// stay, and the sheets aren't marked changed; the machine file's section
/// and the technology record follow the new gas, and so do the parts'
/// micro-joint gaps and spacings taken from the machine
/// (`joints_follow_machine`). The Sheet tab's gas pick and the agents'
/// `set-sheet gas=` both change the job through this.
pub fn pick_job_gas(spec: &mut SheetSpec, gas: crate::gas::Gas, parts: &mut [Part], sheets: &[Vec<Placed>], formats: &[SheetFormat], manual: &[Vec<ManualCut>], base: &crate::blm::BlmSettings) -> GasPick {
    let before = spec.clone();
    spec.gas = Some(gas);
    let changed = before.gas != spec.gas;
    let old = parts.to_vec();
    if changed {
        let mt = crate::ct1::for_spec(spec);
        for t in parts.iter_mut().filter_map(|p| p.tech.as_mut()) {
            joints_follow_machine(t, &mt);
        }
    }
    GasPick { changed, note: gas_change_note(&old, parts, sheets, formats, manual, &before, spec, base) }
}

/// GS16: what the message after a job's programs are written starts with:
/// how many, and the material, thickness and gas they're for ("3 programs
/// written: Mild steel 12.7 mm, Oxygen"), the thickness in `unit`.
pub fn programs_written(sheets: &[Vec<Placed>], cuts: &[Vec<CutLine>], formats: &[SheetFormat], spec: &SheetSpec, base: &crate::blm::BlmSettings, unit: crate::units::LenUnit) -> String {
    let mat = material::name_or(spec.material, "?");
    // JS9: a sheet with nothing to cut gets no program.
    let with = || (0..sheets.len()).filter(|&k| has_work(sheets, cuts, k));
    let n = with().count();
    // SR22: a program runs once; the sheets cut more than once say how often.
    let many: Vec<String> = with().filter(|&k| nest::runs_at(formats, k) > 1).map(|k| format!("sheet {} ×{}", k + 1, nest::runs_at(formats, k))).collect();
    let many = if many.is_empty() { String::new() } else { format!(" ({})", many.join(", ")) };
    format!("{n} program{}{many} written: {mat} {}, {}", if n == 1 { "" } else { "s" }, unit.thickness(spec.thickness), job_gas(spec, base).shown())
}

/// Sheet `k` has something to cut: parts or a cut line. An empty sheet
/// added by hand has nothing, and gets no program (JS9).
pub fn has_work(sheets: &[Vec<Placed>], cuts: &[Vec<CutLine>], k: usize) -> bool {
    sheets.get(k).is_some_and(|s| !s.is_empty()) || cuts.get(k).is_some_and(|c| !c.is_empty())
}

/// The whole message after an export (GS16): `programs_written`, then what
/// was written where, and the export's warning.
pub fn export_note(ex: &Exported, sheets: &[Vec<Placed>], cuts: &[Vec<CutLine>], formats: &[SheetFormat], spec: &SheetSpec, base: &crate::blm::BlmSettings, unit: crate::units::LenUnit) -> String {
    let bvc = ex.files.iter().any(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("bvc")));
    let what = if base.on {
        "BLM LC5 program sets (.zip + .XML)"
    } else if bvc {
        // BV59: identical sheets share one nest.
        "The ByStar Fiber jobs (.bvc)"
    } else {
        "The programs"
    };
    let warn = ex.warning.as_ref().map_or(String::new(), |w| format!(" But {w}."));
    format!("{}. {what} and a parts report are in {}.{warn}", programs_written(sheets, cuts, formats, spec, base, unit), ex.dir.display())
}

impl Ctx {
    /// The saved settings and their active machine.
    pub fn load() -> Ctx {
        Ctx::from_settings(AppSettings::load())
    }

    pub fn from_settings(cfg: AppSettings) -> Ctx {
        let m = cfg.machine();
        let tech = install_machine(&m, &cfg.lantek_dir);
        let library_dir = if cfg.library_dir.is_empty() { crate::library::default_dir() } else { PathBuf::from(&cfg.library_dir) };
        let pc_dir = AppSettings::file().parent().map(Path::to_path_buf).unwrap_or_default();
        let who = crate::shared::Who::this_pc().as_agent();
        let clock = crate::shared::Clock::pc();
        let _ = load_materials(&library_dir, &pc_dir, &cfg, true, Some(&|| crate::library::Library::at(&library_dir, &who, &clock).saved()));
        Ctx { post: load_post(&m), blm: blm_base(&m), tech, library_dir, cfg, who, clock, watch: Default::default(), pc_dir, version: crate::updates::VERSION.to_string(), releases: crate::updates::source(std::env::var_os("NESTPRO_FAKE_RELEASES").map(PathBuf::from)), plans: Default::default(), erp_token: String::new() }
    }

    /// Where the material list lives for this session (MA14).
    pub fn material_home(&self) -> crate::materials::Home {
        crate::materials::Home::of(&self.library_dir, &self.pc_dir)
    }

    /// Read the material list again (each call: another PC may have changed
    /// it). While the Library can't be reached the list in use stays.
    pub fn reload_materials(&self) -> Option<crate::materials::JoinedNow> {
        self.reload_materials_checked().ok().flatten()
    }

    /// `reload_materials`, with why the list couldn't be read or this PC's
    /// materials couldn't join it (SH10).
    pub fn reload_materials_checked(&self) -> Result<Option<crate::materials::JoinedNow>, String> {
        load_materials_on(&self.library_dir, &self.pc_dir, &self.cfg, false, Some(&|| self.library_at().saved()), &self.version)
    }

    /// Built-in values only (tests).
    #[cfg(test)]
    pub fn builtin() -> Ctx {
        // Built-in machine values only, never the tables of a Lantek install on
        // this PC (LANTEK_DIR or C:\Lantek\Expert): they would be set for every
        // test running at the same time.
        let cfg = AppSettings { lantek_dir: crate::testdir::run_dir().join("no_lantek").to_string_lossy().into_owned(), ..AppSettings::default() };
        let mut c = Ctx::from_settings(cfg);
        // Never the shop's real stock: an empty library of the test's own.
        c.library_dir = crate::testdir::run_dir().join(format!("nolib_{:?}", std::thread::current().id()));
        c.pc_dir = crate::testdir::run_dir().join(format!("pc_{:?}", std::thread::current().id()));
        // Never the network: a test gives a made-up release list (UP11).
        c.releases = crate::updates::Source::Off("tests never read GitHub");
        // The material list of a new install, on this test's thread.
        material::install(material::List::seed(&c.cfg));
        c
    }

    /// The Library folder as this agent works on it (its user and clock),
    /// without setting anything up: stock changes are signed with it (SV9).
    pub fn library_at(&self) -> crate::library::Library {
        crate::library::Library::at(&self.library_dir, &self.who, &self.clock).on_version(&self.version)
    }

    /// UP7, UP8: the versions this session's Library files are judged by:
    /// its own, and the shop's when its Library is a shop.
    pub fn versions(&self) -> crate::shared::Versions {
        crate::shop::versions(&self.library_dir, &self.version)
    }

    /// The sheet stock (empty when there is none yet).
    pub fn stock(&self) -> Result<Stock, String> {
        Stock::load(&self.library_dir)
    }

    /// Nesting from stock for a job (what it holds counts as free again; the
    /// remnants it cut itself are never nested on).
    pub fn stock_use<'a>(&'a self, job: &'a JobFile) -> stockflow::StockUse<'a> {
        stockflow::StockUse { dir: self.library_dir.clone(), st: &self.cfg.stock, held: &job.held, exclude: job.formats.iter().flat_map(|f| f.made.iter().cloned()).collect() }
    }
}

// ---------------------------------------------------------------------------
// Parts.
// ---------------------------------------------------------------------------

/// Size a new built-in shape starts with.
pub fn default_size(shape: Shape) -> (f64, f64) {
    match shape {
        Shape::Rectangle | Shape::PlateHole => (200.0, 150.0),
        Shape::Strip => (600.0, 60.0),
        Shape::LBracket => (200.0, 160.0),
        Shape::Disc => (180.0, 180.0),
        Shape::Flange => (220.0, 220.0),
        Shape::Triangle => (160.0, 160.0),
        Shape::SlottedPlate => (400.0, 100.0),
        Shape::Custom => (100.0, 100.0),
    }
}

/// A built-in shape part with the GUI's defaults (5 off, may turn 90°).
pub fn shape_part(shape: Shape, n: usize, color: usize) -> Part {
    let (w, h) = default_size(shape);
    Part { name: format!("{} {}", shape.label(), n), shape, w, h, qty: 5, rotate: true, color, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }
}

/// Next free colour for a new part.
pub fn next_color(parts: &[Part]) -> usize {
    parts.iter().map(|p| p.color + 1).max().unwrap_or(0)
}

/// PK1: one library part per reference. Two of the parts being saved with
/// one name (numbered from 1) would make two library parts of it, or save
/// over each other: refused, naming the first two (LIB-4).
pub fn same_reference<'a>(parts: impl IntoIterator<Item = (usize, &'a str)>) -> Option<String> {
    let mut seen: Vec<(usize, &str)> = vec![];
    for (n, name) in parts {
        if let Some(&(m, _)) = seen.iter().find(|(_, s)| *s == name) {
            return Some(format!("Parts {m} and {n} are both '{name}'. Nothing was saved."));
        }
        seen.push((n, name));
    }
    None
}

/// IM14: the warning for an outline closed across a gap wider than 0.5 mm: its
/// width and where its middle is on the part.
pub fn outline_gap_note(name: &str, rep: &dxf::ImportReport) -> Option<String> {
    let [a, b] = rep.outline_gap?;
    let (w, x, y) = ((a[0] - b[0]).hypot(a[1] - b[1]), (a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0);
    Some(format!("{name}: the outline was open by {w:.2} mm at {x:.1}, {y:.1} mm from the part's lower left; closed with a straight line, check it against the drawing"))
}

/// What a drawing's import left out or changed, for the user (every format's
/// skipped objects, open pieces, closed gaps, outlines outside the part).
pub fn import_notes(name: &str, rep: &dxf::ImportReport) -> Vec<String> {
    let mut notes = vec![];
    // IM14 first, so it is seen where only the first notes are shown.
    if let Some(n) = outline_gap_note(name, rep) {
        notes.push(n);
    }
    if !rep.skipped.is_empty() {
        notes.push(format!("{name}: ignored {}", rep.skipped.join(", ")));
    }
    // Each count's note: the words before and after the number.
    for (n, pre, post) in [
        (rep.open_pieces, "", " open piece(s) off the part left out"),
        (rep.open_kept, "", " open line(s) kept on the part as Bend line or No cut, never cut; set them in Cut technology"),
        (rep.gaps_closed, "", " gap(s) up to 0.5 mm closed"),
        (rep.outside_loops, "", " outline(s) outside the part left out"),
        (rep.crossings_split, "lines ran past each other at ", " place(s); split there so the outline closes, the ends sticking out left off (Fix lines → Trim overhang cuts back any left inside)"),
        (rep.duplicates, "", " object(s) drawn twice in the same place, cut once"),
    ] {
        if n > 0 {
            notes.push(format!("{name}: {pre}{n}{post}"));
        }
    }
    if !rep.hidden_left_out.is_empty() {
        let rows: Vec<String> = rep.hidden_left_out.iter().map(|(l, n)| format!("{n} on '{l}'")).collect();
        notes.push(format!("{name}: left out what the drawing hides or draws as centre / dashed lines ({}); set the layer to Cut to cut it", rows.join(", ")));
    }
    notes
}

/// "material …, thickness … mm" where part data (from a file name or a file)
/// doesn't match the job; `None` when it does or says nothing.
fn spec_mismatch(spec: &SheetSpec, material: Option<&str>, thickness: Option<f64>) -> Option<String> {
    let mut info = vec![];
    if let Some(m) = material.filter(|m| !m.trim().is_empty()) {
        if material::like(m) != Some(spec.material) {
            info.push(format!("material {}", m.trim()));
        }
    }
    if let Some(t) = thickness.filter(|t| *t > 0.0 && (t - spec.thickness).abs() > 1e-6) {
        info.push(format!("thickness {t} mm"));
    }
    (!info.is_empty()).then(|| format!("{} (the job is {} {} mm)", info.join(", "), material::name_or(spec.material, ""), spec.thickness))
}

/// Build a part from a drawing with the given layer roles and the part data its
/// file carries (DSTV header, MEC record…). `file` is the file's name (without
/// extension): Settings → name format reads part data from it. `name` is the
/// part's own name — the same as `file` for a one-part file, else the numbered
/// or file-given name of one part of it, which is then the reference as it is.
/// The quantity is the file's, then the file name's, then 1; the reference gets
/// the prefix/suffix (at most 40 characters). Returns the part and notes about
/// what was left out or doesn't match the job.
#[allow(clippy::too_many_arguments)]
pub fn part_from_read(cfg: &AppSettings, spec: &SheetSpec, file: &str, name: &str, d: &dxf::Drawing, meta: &crate::formats::Meta, roles: &BTreeMap<String, dxf::LayerRole>, color: usize) -> Result<(Part, Vec<String>), String> {
    let (mut g, rep) = dxf::build(d, roles).map_err(|e| format!("{name}: {e}"))?;
    let mut notes = import_notes(name, &rep);
    // SM10: smoothing on import (Settings → General → Smoothing on import), after the pieces are
    // joined and gaps closed.
    notes.extend(smooth::on_import(&mut g, &cfg.smooth, name));
    // Part data from the file name (v44 "Text definition in the file name") —
    // the real file name, never a part's numbered name ("DEMO-2" isn't quantity 2).
    let fd = crate::filename::parse_format(&cfg.name_format).ok().and_then(|f| crate::filename::read(&f, file));
    let one_part = name == file;
    let (reference, qty) = match fd {
        Some(fd) => {
            if let Some(m) = spec_mismatch(spec, fd.material.as_deref(), fd.thickness) {
                notes.push(format!("{name}: the name says {m}"));
            }
            let reference = if one_part { fd.reference.unwrap_or_else(|| file.to_string()) } else { name.to_string() };
            (reference, meta.qty.or(fd.quantity).unwrap_or(1).max(1))
        }
        None => (name.to_string(), meta.qty.unwrap_or(1).max(1)),
    };
    if let Some(m) = spec_mismatch(spec, meta.material.as_deref(), meta.thickness) {
        notes.push(format!("{name}: the file says {m}"));
    }
    // Prefix + name + suffix, at most 40 characters (FN5).
    let reference = crate::filename::part_reference(&cfg.ref_prefix, &reference, &cfg.ref_suffix);
    Ok((Part::from_geo(reference, g, qty, color), notes))
}

/// PL3, PL5: renumber once even for a whole order. A new design using
/// an old name must neither inherit its setup nor overwrite its Library part.
pub fn remove_parts(
    parts: &mut Vec<Part>, sheets: &mut [Vec<Placed>], links: &mut repeats::Links,
    reads: &mut std::collections::BTreeMap<String, crate::library::Record>, idx: &[usize],
) {
    let mut new_index = vec![Some(0); parts.len()];
    for &i in idx {
        if let Some(slot) = new_index.get_mut(i) { *slot = None; }
    }
    for (next, slot) in new_index.iter_mut().flatten().enumerate() {
        *slot = next;
    }
    let mut keep = new_index.iter();
    parts.retain(|_| keep.next().unwrap().is_some());
    for sheet in sheets {
        sheet.retain_mut(|p| {
            let Some(&Some(i)) = new_index.get(p.part) else { return false };
            p.part = i;
            true
        });
    }
    if !links.is_empty() || !reads.is_empty() {
        let remaining: std::collections::HashSet<_> = parts.iter().map(|p| p.name.as_str()).collect();
        links.retain(|name, _| remaining.contains(name.as_str()));
        reads.retain(|name, _| remaining.contains(name.as_str()));
    }
}

/// What the status line or an agent is told about sheets taken out because
/// a change left them with no parts (sheet numbers from 0), or "".
pub fn sheets_gone_note(gone: &[usize]) -> String {
    let nos: Vec<String> = gone.iter().map(|k| (k + 1).to_string()).collect();
    match nos.len() {
        0 => String::new(),
        1 => format!(" Sheet {} had no parts left and was taken out.", nos[0]),
        _ => format!(" Sheets {} had no parts left and were taken out.", nos.join(", ")),
    }
}

/// Insert a part at `idx`; placements of later parts move up one.
pub fn insert_part(parts: &mut Vec<Part>, sheets: &mut [Vec<Placed>], idx: usize, part: Part) {
    parts.insert(idx, part);
    for s in sheets.iter_mut() {
        for p in s.iter_mut() {
            if p.part >= idx {
                p.part += 1;
            }
        }
    }
}

/// Part `idx`'s size or shape changed: its copies on the sheets take the new
/// footprint where they stand, keeping their turn and mirror, so the overlap
/// and margin checks see the part as it is now (NST-2). Nothing is moved.
pub fn refit_placed(parts: &[Part], sheets: &mut [Vec<Placed>], idx: usize) {
    let Some(p) = parts.get(idx) else { return };
    for pl in sheets.iter_mut().flatten().filter(|pl| pl.part == idx) {
        *pl = Placed { x: pl.x, y: pl.y, ..nest::oriented(p, idx, pl.angle(), pl.mirror) };
    }
}

/// Part `i`'s drawing changed to `p`: its copies on the sheets keep their
/// place, each placed again at `angle` of it and moved so the new drawing's
/// point `new` lands where the old one's `old` was. Whether any was nested.
pub fn keep_in_place(sheets: &mut [Vec<Placed>], p: &Part, i: usize, angle: impl Fn(&Placed) -> f64, old: P, new: P) -> bool {
    let mut nested = false;
    for pl in sheets.iter_mut().flatten().filter(|pl| pl.part == i) {
        nested = true;
        let mut np = nest::oriented(p, i, angle(pl), pl.mirror);
        let (want, got) = (pl.map(old), np.map(new));
        np.x += want[0] - got[0];
        np.y += want[1] - got[1];
        *pl = np;
    }
    nested
}

/// Name for a copy of a part with technology: "Name (1)", "(2)"…
/// (PT2: the change goes on a copy so the original keeps its technology).
pub fn copy_name(parts: &[Part], base: &str) -> String {
    (1..10).map(|k| format!("{base} ({k})")).find(|n| !parts.iter().any(|p| &p.name == n)).unwrap_or_else(|| format!("{base} copy"))
}

/// How many times a sheet can be cut (SR3, SR4, SR6): by the parts still to
/// nest, and by the stock when the sheet is a stock sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CyclesLimit {
    /// How many times it is cut now.
    pub now: usize,
    /// The most the parts allow: now + the cycles the parts left fill (SR3).
    pub by_parts: usize,
    /// The most the stock allows (SR4); None when the sheet isn't from stock.
    pub by_stock: Option<usize>,
}

impl CyclesLimit {
    /// The most it can be cut, at least once.
    pub fn most(&self) -> usize {
        self.by_stock.map_or(self.by_parts, |s| self.by_parts.min(s)).max(1)
    }

    /// Why sheet `k` can't be cut `n` times (SR7, SR10); None when it can.
    /// Fewer than now is always allowed: the parts and sheets go back (SR8).
    pub fn refusal(&self, k: usize, n: usize) -> Option<String> {
        if n == 0 {
            return Some("A sheet is cut at least once — to stop cutting it, delete the sheet.".into());
        }
        if n <= self.now || n <= self.most() {
            return None;
        }
        let most = self.most();
        let why = if self.by_stock.is_some_and(|s| s < self.by_parts) {
            format!("the stock has only {} of its sheet free for it — add sheets to stock, or turn on \"Use sheets with no stock left\"", self.by_stock.unwrap_or(0))
        } else if self.by_parts == self.now {
            "the parts left don't fill it again — raise their quantities first".to_string()
        } else {
            format!("the parts left fill it only {} more time(s) — raise their quantities first", self.by_parts - self.now)
        };
        Some(format!("Sheet {} can be cut at most {most} time(s): {why}.", k + 1))
    }
}

/// How many times sheet `k` can be cut (SR3, SR6): the parts still to nest
/// (every sheet counted as often as it is cut) ÷ how many of each the sheet
/// holds, plus the times it is cut now; `by_stock` from
/// `stockflow::stock_cap`.
pub fn cycles_limit(parts: &[Part], sheets: &[Vec<Placed>], formats: &[SheetFormat], k: usize, by_stock: Option<usize>) -> CyclesLimit {
    let now = nest::runs_at(formats, k);
    let left: Vec<u32> = (0..parts.len()).map(|i| parts[i].qty.saturating_sub(nest::placed_on(sheets, formats, i) as u32)).collect();
    let more = sheets.get(k).map_or(0, |s| nest::more_runs(s, &left));
    CyclesLimit { now, by_parts: now + more, by_stock }
}

/// Cut sheet `k` `n` times (SR8): one layout, so its parts are nested and its
/// stock sheets taken `n` times over (the stock follows on save, SS10).
/// Refused, nothing changed, beyond what `limit` allows (SR10). Returns the
/// message.
pub fn set_cycles(formats: &mut Vec<SheetFormat>, spec: &SheetSpec, n_sheets: usize, k: usize, n: usize, limit: &CyclesLimit) -> Result<String, String> {
    if k >= n_sheets {
        return Err(format!("There is no sheet {} — the job has {n_sheets}.", k + 1));
    }
    if let Some(why) = limit.refusal(k, n) {
        return Err(why);
    }
    formats.resize(formats.len().max(n_sheets), SheetFormat::rect(spec.w, spec.h));
    let was = formats[k].runs();
    formats[k].cycles = n as u32;
    Ok(if n == was {
        format!("Sheet {} is already cut {n} time(s).", k + 1)
    } else if n == 1 {
        format!("Sheet {} is now cut once.", k + 1)
    } else {
        format!("Sheet {} is now cut {n} times.", k + 1)
    })
}

/// The sheets a job is cut on, said in a message: "3 sheet(s)", or with
/// sheets cut several times (SR1) "3 sheets (2 nestings: sheet 1 ×2)".
pub fn sheets_text(formats: &[SheetFormat], n_sheets: usize) -> String {
    let cut = nest::sheets_cut(formats, n_sheets);
    if cut == n_sheets {
        return format!("{n_sheets} sheet(s)");
    }
    let mut many: Vec<String> = (0..n_sheets).filter(|&k| nest::runs_at(formats, k) > 1).map(|k| format!("sheet {} ×{}", k + 1, nest::runs_at(formats, k))).collect();
    // A long list is cut short: three, then how many more.
    if many.len() > 3 {
        let more = many.len() - 3;
        many.truncate(3);
        many.push(format!("{more} more cut several times"));
    }
    format!("{cut} sheets ({n_sheets} nesting{}: {})", if n_sheets == 1 { "" } else { "s" }, many.join(", "))
}

/// "a", "a and b", "a, b and c"; "" for none.
pub fn and_list(v: &[String]) -> String {
    match v.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => v.join(""),
    }
}

/// Numbers from 1 as the shop writes a list ("3,1,2", "2-4"), split at
/// `seps` and checked against 1–`n`: from 0, in the order written and with
/// any repeats, a range the way it runs ("4-2" is 4, 3, 2). `hash`: a
/// number may start with '#'. `bad`, `out` and `none` word the refusals: a
/// word that isn't a number or range, a number that isn't one of 1–`n`, no
/// number at all.
pub fn numbers_in_order(s: &str, seps: &[char], hash: bool, n: usize, bad: impl Fn(&str) -> String, out: impl Fn(usize) -> String, none: &str) -> Result<Vec<usize>, String> {
    let mut v = vec![];
    for tok in s.split(seps).map(str::trim).filter(|t| !t.is_empty()) {
        let tok = if hash { tok.trim_start_matches('#') } else { tok };
        let (a, b) = match tok.split_once('-') {
            Some((a, b)) => (a.trim().parse::<usize>(), b.trim().parse::<usize>()),
            None => (tok.parse::<usize>(), tok.parse::<usize>()),
        };
        let (Ok(a), Ok(b)) = (a, b) else { return Err(bad(tok)) };
        if let Some(k) = [a, b].into_iter().find(|&k| k == 0 || k > n) {
            return Err(out(k));
        }
        if a <= b {
            v.extend((a..=b).map(|k| k - 1));
        } else {
            v.extend((b..=a).rev().map(|k| k - 1));
        }
    }
    if v.is_empty() {
        return Err(none.into());
    }
    Ok(v)
}

// ---------------------------------------------------------------------------
// Nesting and placing.
// ---------------------------------------------------------------------------

/// Nest every part (Do All): with several part groups (and grouping on), each
/// group in its own zone (CT1 A785/A787, zone gap A788); otherwise from the
/// sheet stock when it has sheets for this job (`stock`, see stockflow), else
/// on the job's sheet size — the job's own sheet list first either way (JS3) — then every part settles against its neighbours'
/// real contours (not on remnants: compaction assumes a rectangular sheet).
/// `equal`: Do All's "Deal with equal sheets" (SR13), also when the stock
/// isn't used. With `best`, the counted lines of the job's sheet list are
/// taken in the order that wastes least (JS12); the first `fixed` lines keep
/// their place (the empty sheets added by hand, JS8). With the order the
/// list was taken in (its line numbers from 0) when it isn't the list's own.
#[allow(clippy::too_many_arguments)]
pub fn nest_all(parts: &[Part], spec: &SheetSpec, group_nest: bool, stock: Option<&stockflow::StockUse>, equal: bool, best: bool, fixed: usize) -> (NestResult, Option<Vec<usize>>) {
    // BEV11: room for the bevels and their leads between the parts.
    let spec: &SheetSpec = &bevel::nest_spec(parts, spec);
    let mt = crate::ct1::active();
    if group_nest && nest::part_groups(parts).len() > 1 {
        let mut r = nest::nest_grouped(parts, spec, if mt.group_zones { mt.zone_gap } else { 0.0 });
        r.normalise(spec);
        return (r, None);
    }
    // JS3: the job's own sheet list first; without the stock, then the job's size.
    let (mut r, order) = stock.and_then(|u| stockflow::nest_from_stock(parts, spec, u, fixed, best)).unwrap_or_else(|| stockflow::nest_list_then_size(parts, spec, stock, fixed, equal, best));
    r.normalise(spec);
    let rect: Vec<_> = r.sheets.iter_mut().zip(&r.formats).filter(|(_, f)| f.outline.is_none()).map(|(s, f)| (s, spec.for_format(f))).collect();
    nest::compact_sheets(parts, rect);
    (r, order)
}

/// What Nest all did with the job's sheets (JS8): for each sheet of the new
/// nesting, the sheet it was before when it is one the programmer added.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeptSheets {
    /// Per new sheet: the old sheet it is (one the programmer added), if any.
    pub from: Vec<Option<usize>>,
    /// New sheet numbers (from 0) kept as they were, with their parts.
    pub kept: Vec<usize>,
    /// Empty added sheets Nest all filled.
    pub filled: Vec<usize>,
    /// Empty added sheets still empty: nothing left to nest fits them.
    pub empty: Vec<usize>,
    /// The order the job's sheet list was taken in (its line numbers from
    /// 0), when the search took another than the list's own (JS12).
    pub list_order: Option<Vec<usize>>,
}

impl KeptSheets {
    /// Nothing was kept: every sheet is new.
    fn none(n: usize) -> Self {
        KeptSheets { from: vec![None; n], ..Default::default() }
    }

    /// Per-sheet things (cut lines, hand-picked cut order) for the new
    /// sheets: a kept sheet keeps its own, every other sheet starts empty.
    pub fn carry<T: Clone>(&self, old: &[Vec<T>]) -> Vec<Vec<T>> {
        self.from.iter().enumerate().map(|(i, k)| match k {
            Some(k) if self.kept.contains(&i) => old.get(*k).cloned().unwrap_or_default(),
            _ => vec![],
        }).collect()
    }

    /// SR23, at the end of Nest all (once the new sheets have their cut
    /// lines): identical sheets folded into the cycles of one, and these
    /// numbers with them. The window's Nest all and agents' `nest`, with
    /// Deal with equal sheets on and no part groups in zones.
    pub fn fold_sheets(&mut self, sheets: &mut Vec<Vec<Placed>>, formats: &mut Vec<SheetFormat>, cuts: &mut Vec<Vec<CutLine>>, manual: &mut Vec<Vec<ManualCut>>) {
        let map = fold_equal_sheets(sheets, formats, cuts, manual);
        self.fold(&map);
    }

    /// The same once identical sheets were folded (SR23): `map` gives each
    /// sheet's number after. A folded sheet is the first of its kind; one
    /// both kept and filled counts as kept.
    pub fn fold(&mut self, map: &[usize]) {
        let n = map.iter().max().map_or(0, |m| m + 1);
        let mut from = vec![None; n];
        // The first of each kind wins: walked backwards, it is written last.
        for (k, &j) in map.iter().enumerate().rev() {
            from[j] = self.from.get(k).copied().flatten();
        }
        let remap = |v: &[usize]| {
            let mut out: Vec<usize> = v.iter().filter_map(|&k| map.get(k).copied()).collect();
            out.sort_unstable();
            out.dedup();
            out
        };
        self.from = from;
        self.kept = remap(&self.kept);
        self.filled = remap(&self.filled).into_iter().filter(|k| !self.kept.contains(k)).collect();
        self.empty = remap(&self.empty);
    }

    /// " Sheets 1 and 2 (added by hand) were kept as they were; sheet 3
    /// stays empty: nothing left fits it." — or "".
    pub fn note(&self) -> String {
        // Three numbers at most, then how many more.
        let nos = |v: &[usize]| {
            let mut n: Vec<String> = v.iter().take(3).map(|k| (k + 1).to_string()).collect();
            if v.len() > 3 {
                n.push(format!("{} more", v.len() - 3));
            }
            format!("Sheet{} {}", if v.len() == 1 { "" } else { "s" }, and_list(&n))
        };
        let mut s = String::new();
        if !self.kept.is_empty() {
            // Many: one step nests them all again (JS15).
            let again = if self.kept.len() > 3 { "right-click the job → Make the added sheets a sheet count to nest them all again".to_string() } else { format!("right-click → Take the parts off to nest on {} again", if self.kept.len() == 1 { "it" } else { "them" }) };
            s += &format!(" {} you added kept {} parts as {} — {again}.", nos(&self.kept), if self.kept.len() == 1 { "its" } else { "their" }, if self.kept.len() == 1 { "it was" } else { "they were" });
        }
        if !self.empty.is_empty() {
            s += &format!(" {} you added {} empty: nothing left to nest fits {}.", nos(&self.empty), if self.empty.len() == 1 { "stays" } else { "stay" }, if self.empty.len() == 1 { "it" } else { "them" });
        }
        // JS12: the job's sheet list taken in another order than its own.
        if let Some(o) = self.list_order.as_ref().filter(|o| o.len() > 1) {
            let n: Vec<String> = o.iter().map(|k| (k + 1).to_string()).collect();
            s += &format!(" The job's sheet list was taken in the order {}: it leaves less sheet unused than top to bottom.", n.join(", "));
        }
        s
    }
}

/// The same sheet to fill: the same stock item, or a size of its own within
/// `SIZE_TOL` either way round (a remnant may come back turned for the
/// machine, RE26).
fn same_sheet(a: &SheetFormat, b: &SheetFormat) -> bool {
    if !b.stock_ref.is_empty() || !a.stock_ref.is_empty() {
        return a.stock_ref == b.stock_ref;
    }
    let t = nest::SIZE_TOL;
    (a.w - b.w).abs() < t && (a.h - b.h).abs() < t
}

/// Nest all (JS8). The sheets the programmer added stay: those with parts
/// exactly as they are, the empty ones filled first, in their order. The
/// parts not on them are nested as `nest_all` nests (the job's sheet list,
/// the stock, the job's sheet size), and the sheets Nest all made before are
/// made again. The added sheets come first, in their order, then the new
/// ones. A stock sheet a kept sheet uses isn't offered again. With `equal`
/// (Deal with equal sheets), the empty added sheets of the same sheet are
/// filled as one: a layout cut as often as they allow (SR13); what isn't
/// filled of them stays, empty. A line of the job's sheet list with a number
/// counts the sheets added by hand of its sheet among them (JS14). `best`:
/// the list's counted lines in the order that wastes least (JS12).
#[allow(clippy::too_many_arguments)]
pub fn nest_keeping(parts: &[Part], spec: &SheetSpec, group_nest: bool, stock: Option<&stockflow::StockUse>, equal: bool, best: bool, sheets: &[Vec<Placed>], formats: &[SheetFormat]) -> (NestResult, KeptSheets) {
    let fmt = |k: usize| format_at(formats, spec, k);
    let own: Vec<usize> = (0..sheets.len()).filter(|&k| fmt(k).own).collect();
    // Groups in their own zones nest on the job's sheet size only (STK-28).
    let zoned = group_nest && nest::part_groups(parts).len() > 1;
    if own.is_empty() {
        let (r, list_order) = nest_all(parts, spec, group_nest, stock, equal, best, 0);
        let n = r.sheets.len();
        return (r, KeptSheets { list_order, ..KeptSheets::none(n) });
    }
    let kept: Vec<usize> = own.iter().copied().filter(|&k| !sheets[k].is_empty()).collect();
    // What is left to nest once the kept sheets are counted (SR1: each as
    // often as it is cut). The parts keep their numbers.
    let mut left = parts.to_vec();
    let kept_sheets: Vec<Vec<Placed>> = kept.iter().map(|&k| sheets[k].clone()).collect();
    let kept_formats: Vec<SheetFormat> = kept.iter().map(|&k| fmt(k)).collect();
    for (i, p) in left.iter_mut().enumerate() {
        p.qty = p.qty.saturating_sub(nest::placed_on(&kept_sheets, &kept_formats, i) as u32);
    }
    // The empty added sheets go first, as lines of the job's sheet list (JS3
    // then takes them before the rest of it): with `equal`, those of the
    // same sheet as one line of as many as they are cut; else one line each.
    let mut groups: Vec<Vec<usize>> = vec![];
    for k in own.iter().copied().filter(|&k| sheets[k].is_empty()) {
        match groups.iter_mut().find(|g| equal && same_sheet(&fmt(g[0]), &fmt(k))) {
            Some(g) => g.push(k),
            None => groups.push(vec![k]),
        }
    }
    let runs = |g: &[usize]| g.iter().map(|&k| fmt(k).runs()).sum::<usize>();
    let fixed = groups.len();
    let mut spec2 = spec.clone();
    spec2.sheet_list = groups
        .iter()
        .map(|g| {
            let f = fmt(g[0]);
            nest::ListSheet { w: f.w, h: f.h, stock_ref: f.stock_ref.clone(), remnant: f.remnant, qty: Some(runs(g) as u32), outline: f.outline.clone() }
        })
        .chain(spec.sheet_list.iter().map(|l| {
            // JS14: the sheets added by hand of a counted line's sheet are
            // among its number; they are offered above, the line the rest.
            let on = sheetlist::own_on_line(l, formats, sheets.len()) as u32;
            nest::ListSheet { qty: l.qty.map(|q| q.saturating_sub(on)), ..l.clone() }
        }))
        .collect();
    // A stock sheet a kept sheet is cut from isn't free for the rest.
    let mut held = stock.map(|u| u.held.clone()).unwrap_or_default();
    for f in &kept_formats {
        if !f.stock_ref.is_empty() {
            *held.entry(f.stock_ref.clone()).or_default() -= f.runs() as i32;
        }
    }
    let stock2 = stock.map(|u| stockflow::StockUse { dir: u.dir.clone(), st: u.st, held: &held, exclude: u.exclude.clone() });
    let any_left = left.iter().any(|p| p.qty > 0);
    let (r, order) = if any_left { nest_all(&left, &spec2, group_nest, stock2.as_ref(), equal, best, fixed) } else { (NestResult::default(), None) };
    // The order is of the job's own lines, after the added sheets' lines.
    let list_order = order.map(|o| o.into_iter().filter(|&k| k >= fixed).map(|k| k - fixed).collect());
    let mut new: Vec<Option<(Vec<Placed>, SheetFormat)>> = r.sheets.into_iter().zip(r.formats).map(Some).collect();
    let mut out = NestResult { method: r.method, tried: r.tried, ..Default::default() };
    let mut ks = KeptSheets { list_order, ..Default::default() };
    // Per group: the cuts its filled sheets made that its sheets still cover.
    let mut filled = vec![0usize; groups.len()];
    for &k in &own {
        if !sheets[k].is_empty() {
            ks.kept.push(out.sheets.len());
            out.sheets.push(sheets[k].clone());
            out.formats.push(fmt(k));
            ks.from.push(Some(k));
            continue;
        }
        let Some(g) = groups.iter().position(|g| g.contains(&k)) else { continue };
        if groups[g][0] == k && !zoned {
            // The new sheets of this sheet, in order, as often as the group
            // has it: they are its line's (the first of the job's list).
            let want = runs(&groups[g]);
            for slot in new.iter_mut() {
                if filled[g] >= want {
                    break;
                }
                let Some((_, f)) = slot.as_ref() else { continue };
                if !same_sheet(f, &fmt(k)) || filled[g] + f.runs() > want {
                    continue;
                }
                let (s, f) = slot.take().unwrap_or_default();
                filled[g] += f.runs();
                ks.filled.push(out.sheets.len());
                out.sheets.push(s);
                out.formats.push(SheetFormat { own: true, ..f });
                ks.from.push(Some(k));
            }
        }
        // What the filled sheets cut of this one goes; the rest stays empty.
        let r = fmt(k).runs();
        let cover = filled[g].min(r);
        filled[g] -= cover;
        if cover < r {
            ks.empty.push(out.sheets.len());
            out.sheets.push(vec![]);
            out.formats.push(SheetFormat { cycles: if r - cover > 1 { (r - cover) as u32 } else { 0 }, ..fmt(k) });
            ks.from.push(Some(k));
        }
    }
    for (s, f) in new.into_iter().flatten() {
        out.sheets.push(s);
        out.formats.push(f);
        ks.from.push(None);
    }
    (out, ks)
}

/// Compact on a remnant: it slides parts toward the lower-left corner of the
/// sheet's box, where a shaped remnant may have no material (CP1).
pub const COMPACT_REMNANT: &str = "Compact works on whole rectangular sheets only — on a remnant it could slide parts off its outline. Move them by hand, or Nest sheet.";

/// Re-nest one sheet (RN1): only the parts already on it, onto the same sheet
/// (same format, remnant outline included), by the same automatic level as
/// Nest all, then compacted against the real contours on a rectangular sheet.
/// With grouping on and several groups on the sheet, each group gets its own
/// zone as in Nest all (RN3; no compaction, so the zones stay apart). The
/// other sheets are not touched. `Err` (and nothing changes, RN2) when the
/// nester can't fit them all back on that one sheet.
pub fn renest_sheet(parts: &[Part], spec: &SheetSpec, sheet: &[Placed], f: &SheetFormat, group_nest: bool) -> Result<Vec<Placed>, String> {
    if sheet.is_empty() {
        return Err("That sheet has no parts to nest.".into());
    }
    // BEV11: room for the bevels and their leads between the parts.
    let spec: &SheetSpec = &bevel::nest_spec(parts, spec);
    // The job's parts with each quantity = how many of it are on this sheet,
    // so placements keep the job's part numbers.
    let mut only: Vec<Part> = parts.to_vec();
    for (i, p) in only.iter_mut().enumerate() {
        p.qty = sheet.iter().filter(|c| c.part == i).count() as u32;
    }
    let on_sheet: Vec<Part> = only.iter().filter(|p| p.qty > 0).cloned().collect();
    let zoned = group_nest && nest::part_groups(&on_sheet).len() > 1;
    let mut out = if zoned {
        if f.outline.is_some() {
            return Err("This remnant holds parts of several groups — groups are nested in zones on whole sheets only. Turn Group by attribute off, or move them by hand.".into());
        }
        let mt = crate::ct1::active();
        let r = nest::nest_grouped(&only, &spec.for_format(f), if mt.group_zones { mt.zone_gap } else { 0.0 });
        if r.sheets.len() > 1 {
            return Err("With each group in its own zone the sheet's parts don't all fit back on it — the sheet was left as it was.".into());
        }
        r.sheets.into_iter().next().unwrap_or_default()
    } else {
        nest::nest_plan(&only, spec, &[nest::FormatSlot { format: f.clone(), qty: Some(1), open: false }]).sheets.into_iter().next().unwrap_or_default()
    };
    if out.len() < sheet.len() {
        return Err(format!("Only {} of the sheet's {} parts fit when nested again — the sheet was left as it was.", out.len(), sheet.len()));
    }
    if !zoned && f.outline.is_none() {
        nest::compact_contours(parts, &mut out, &spec.for_format(f));
    }
    Ok(out)
}

/// Is a part inside a sheet of this format: within its margin and, on a
/// remnant, inside its real shape?
pub fn fits_format(spec: &SheetSpec, f: &SheetFormat, c: &Placed) -> bool {
    let spec = spec.for_format(f);
    if !spec.fits(c) {
        return false;
    }
    match f.outline.as_ref().filter(|o| o.outer.len() >= 3) {
        Some(o) => crate::region::box_inside(o, spec.margin, c.x, c.y, c.w, c.h),
        None => true,
    }
}

/// Is a part inside a sheet of this format, judged by its real outline on a
/// remnant: true-shape nesting may tuck a part's box over a remnant's notch
/// while its outline stays inside (RE26).
pub fn part_fits_format(parts: &[Part], spec: &SheetSpec, f: &SheetFormat, c: &Placed) -> bool {
    if fits_format(spec, f, c) {
        return true;
    }
    let spec = spec.for_format(f);
    match f.outline.as_ref().filter(|o| o.outer.len() >= 3) {
        Some(o) if spec.fits(c) => crate::region::poly_inside(o, spec.margin, &nest::placed_shape(parts, c).0),
        _ => false,
    }
}

/// Inside the sheet of format `f` (its margin, a remnant's real shape) and
/// (with collision on) clear of every other part on the sheet by the part
/// gap; `skip` is the part being moved.
#[allow(clippy::too_many_arguments)]
pub fn placement_ok(parts: &[Part], sheet: &[Placed], spec: &SheetSpec, f: &SheetFormat, skip: Option<usize>, cand: &Placed, collision: bool) -> bool {
    placement_ok_with(&mut nest::ShapeMemo::new(parts), sheet, spec, f, skip, cand, collision)
}

/// `placement_ok` with the sheet's outlines kept in `memo` (for testing
/// many places on the same sheet).
#[allow(clippy::too_many_arguments)]
fn placement_ok_with(memo: &mut nest::ShapeMemo, sheet: &[Placed], spec: &SheetSpec, f: &SheetFormat, skip: Option<usize>, cand: &Placed, collision: bool) -> bool {
    if !part_fits_format(memo.parts(), spec, f, cand) {
        return false;
    }
    if !collision {
        return true;
    }
    let gap = spec.gap - 1e-6;
    // Round parts are tested with their real circle (C4).
    let mut mv = memo.moving(*cand);
    sheet.iter().enumerate().all(|(j, o)| Some(j) == skip || !memo.clash(&mut mv, j, o, gap))
}

/// The placed part turned to its next allowed quarter turn, or with `back` to
/// the previous one (QR3: the quick ring's "Turn back").
pub fn step_turn(part: &Part, old: Placed, back: bool) -> Result<Placed, &'static str> {
    if !part.rotate {
        return Err("This part is not allowed to rotate.");
    }
    if !old.spin.is_none() {
        // At a free angle (HM14): a quarter turn about its own middle, while
        // the part may still take other angles (not kept to the grain, GR1).
        if !nest::free_angles_allowed(part, old.mirror) {
            return Err("This part may no longer sit at other angles (it is kept to the grain): turn it to 0° or 180° first.");
        }
        let c = nest::placed_pivot(part, &old);
        return Ok(arrange::turn_about(part, old, c, if back { -90.0 } else { 90.0 }));
    }
    let step = |k: u8| if back { (old.turns + 4 - k) % 4 } else { (old.turns + k) % 4 };
    let Some(k) = (1..4u8).find(|&k| nest::turn_allowed(part, step(k), old.mirror)) else {
        return Err("No other rotation is allowed for this part.");
    };
    let mut c = old;
    c.turns = step(k);
    if k % 2 == 1 {
        std::mem::swap(&mut c.w, &mut c.h);
    }
    Ok(c)
}

/// Footprint of a part turned `turns` × 90°.
pub fn footprint(part: &Part, turns: u8) -> (f64, f64) {
    let (w, h) = part.bbox();
    if turns % 2 == 1 { (h, w) } else { (w, h) }
}

/// First free spot for a part on a sheet, lowest then leftmost (the original's
/// Semi-Automatic "nest one part only").
#[allow(clippy::too_many_arguments)]
pub fn free_spot(parts: &[Part], sheet: &[Placed], spec: &SheetSpec, f: &SheetFormat, part: usize, turns: u8, mirror: bool, collision: bool) -> Option<Placed> {
    let (fw, fh) = footprint(&parts[part], turns);
    let (gap, m) = (spec.gap, spec.margin);
    let mut xs = vec![m];
    let mut ys = vec![m];
    for o in sheet {
        xs.push(o.x + o.w + gap);
        ys.push(o.y + o.h + gap);
    }
    // Lowest, then leftmost: the places are tried in that order and the
    // first that fits is the one. Places with the same X and Y are tried in
    // the order they were listed (only 0 and -0 compare equal yet differ),
    // and a place listed twice is tried once.
    let groups = |mut v: Vec<f64>| -> Vec<Vec<f64>> {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mut out: Vec<Vec<f64>> = vec![];
        for x in v {
            match out.last_mut() {
                Some(g) if g[0] == x => {
                    if !g.iter().any(|q| q.to_bits() == x.to_bits()) {
                        g.push(x);
                    }
                }
                _ => out.push(vec![x]),
            }
        }
        out
    };
    let (xs, ys) = (groups(xs), groups(ys));
    let mut memo = nest::ShapeMemo::new(parts);
    for gy in &ys {
        for gx in &xs {
            for &y in gy {
                for &x in gx {
                    let c = Placed { part, x, y, w: fw, h: fh, turns, mirror, spin: Default::default() };
                    if placement_ok_with(&mut memo, sheet, spec, f, None, &c, collision) {
                        return Some(c);
                    }
                }
            }
        }
    }
    None
}

/// The first free spot found by trying every place and keeping the lowest,
/// then leftmost (as it was before the places were tried in order).
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn free_spot_reference(parts: &[Part], sheet: &[Placed], spec: &SheetSpec, f: &SheetFormat, part: usize, turns: u8, mirror: bool, collision: bool) -> Option<Placed> {
    let (fw, fh) = footprint(&parts[part], turns);
    let (gap, m) = (spec.gap, spec.margin);
    let mut xs = vec![m];
    let mut ys = vec![m];
    for o in sheet {
        xs.push(o.x + o.w + gap);
        ys.push(o.y + o.h + gap);
    }
    let mut best: Option<Placed> = None;
    for &y in &ys {
        for &x in &xs {
            let c = Placed { part, x, y, w: fw, h: fh, turns, mirror, spin: Default::default() };
            if placement_ok(parts, sheet, spec, f, None, &c, collision) && best.is_none_or(|b| (c.y, c.x) < (b.y, b.x)) {
                best = Some(c);
            }
        }
    }
    best
}


/// (usage of the whole sheet %, usage up to the remnant cut %, X of that cut)
/// of a sheet of format `f` in a job with sheet settings `spec`. A remnant
/// counts by its real area, not its box (SS7, SS15).
pub fn sheet_usage(parts: &[Part], sheet: &[Placed], spec: &SheetSpec, f: &SheetFormat) -> (f64, f64, f64) {
    let spec = spec.for_format(f);
    // A fold from 0.0, not sum(): an empty float sum is -0.0, shown as "-0.0 %".
    // Each part's area is worked out once and added for every copy.
    let mut net: Vec<Option<f64>> = vec![None; parts.len()];
    let area = sheet.iter().fold(0.0, |a, p| a + *net[p.part].get_or_insert_with(|| parts[p.part].net_area()));
    let used_x = sheet.iter().map(|p| p.x + p.w).fold(0.0, f64::max);
    let cut_x = (used_x + spec.gap).min(spec.w);
    let sheet_area = f.area_mm2().max(1.0);
    ((area / sheet_area * 100.0).min(100.0), (area / (cut_x * spec.h).max(1.0) * 100.0).min(100.0), cut_x)
}

/// Tests: `sheet_usage` working out each copy's area on its own.
#[cfg(test)]
pub fn sheet_usage_each_copy(parts: &[Part], sheet: &[Placed], spec: &SheetSpec, f: &SheetFormat) -> (f64, f64, f64) {
    let spec = spec.for_format(f);
    let area = sheet.iter().fold(0.0, |a, p| a + parts[p.part].net_area());
    let used_x = sheet.iter().map(|p| p.x + p.w).fold(0.0, f64::max);
    let cut_x = (used_x + spec.gap).min(spec.w);
    let sheet_area = f.area_mm2().max(1.0);
    ((area / sheet_area * 100.0).min(100.0), (area / (cut_x * spec.h).max(1.0) * 100.0).min(100.0), cut_x)
}

#[cfg(test)]
mod usage_tests {
    use super::*;
    use crate::nest::Shape;

    /// Many made-up sheets of every built-in shape and a drawing, at random
    /// sizes and places: the usage is the same to the bit as when each copy's
    /// area is worked out on its own.
    #[test]
    fn usage_adds_each_parts_area_as_copy_by_copy() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let (drawing, _) = crate::dxf::parse(crate::dxf::SAMPLE_DXF).unwrap();
        let drawing = std::sync::Arc::new(drawing);
        let spec = SheetSpec { w: 3000.0, h: 1500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        for round in 0..200 {
            let n = 1 + (next() % 12) as usize;
            let parts: Vec<Part> = (0..n)
                .map(|k| {
                    let custom = next() % 9 == 0;
                    let shape = if custom { Shape::Custom } else { Shape::ALL[(next() % 8) as usize] };
                    let w = 10.0 + (next() % 100_000) as f64 / 97.0;
                    let h = 10.0 + (next() % 100_000) as f64 / 89.0;
                    Part { name: format!("DEMO-{k}"), shape, w, h, qty: 1, rotate: true, color: 0, tech: None, custom: custom.then(|| drawing.clone()), rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }
                })
                .collect();
            let copies = (next() % 400) as usize;
            let sheet: Vec<Placed> = (0..copies)
                .map(|_| {
                    let part = (next() % n as u64) as usize;
                    let (w, h) = parts[part].bbox();
                    Placed { part, x: (next() % 3000) as f64 / 1.3, y: (next() % 1500) as f64 / 1.7, w, h, turns: (next() % 4) as u8, mirror: next() % 2 == 0, spin: Default::default() }
                })
                .collect();
            let f = SheetFormat::rect(spec.w - (round % 7) as f64 * 100.0, spec.h);
            let (a, b, c) = sheet_usage(&parts, &sheet, &spec, &f);
            let (x, y, z) = sheet_usage_each_copy(&parts, &sheet, &spec, &f);
            assert_eq!((a.to_bits(), b.to_bits(), c.to_bits()), (x.to_bits(), y.to_bits(), z.to_bits()), "round {round}");
        }
    }
}

// ---------------------------------------------------------------------------
// Technology.
// ---------------------------------------------------------------------------

/// One change to a part's technology — the Technology tab's buttons.
#[derive(Clone, Debug)]
pub enum TechEdit {
    /// Automatic leads by contour class (leads.rs), with this lead type
    /// (`Machine` = the machine's tables) and keypad position, on the cuts
    /// `scope` names (LE12).
    AutoLeads { lead_type: nest::LeadType, position: u8, scope: nest::LeadScope },
    /// Lead-in, lead-out, overlap and position from the machine's CT1
    /// (E044, E045, B156, E000).
    MachineLeads(crate::ct1::MachineTech),
    /// LE13: match automatic leads for this cutting process only.
    SmoothLeads { machine: crate::machine::MachineKind, scope: nest::LeadScope, enabled: bool },
    /// No leads on the cuts `scope` names (LE12).
    DeleteLeads(nest::LeadScope),
    /// Automatic micro-joints (joints.rs): one per `every` mm of each contour,
    /// holes too — by default the machine's maximum distance for the part's
    /// quality (`dist`, CT1 F150) — within the machine's size-class limits
    /// (`ct1::MachineTech::joint_sizes`, applied when the cut plan is made).
    /// A part without a joint gap takes the machine's (`gap`, F005/B164);
    /// with `gap_wins` (the values come from a material × thickness section)
    /// every part takes it — our choice: the plate's table decides the gap.
    AutoJoints { dist: [[f64; 4]; 12], gap: f64, every: Option<f64>, gap_wins: bool },
    DeleteJoints,
    Loops(bool),
    /// HD2: shred cutouts with these settings, Automatic on; the cutouts set
    /// by hand stay as they are. A part without its own technology keeps
    /// the machine's automatic leads.
    AutoShred(nest::Shred),
    /// HD13: no shred lines: Automatic off, the cutouts set by hand cleared
    /// and the settings back to the defaults.
    DeleteShred,
    /// The part's own technology with the defaults.
    Own,
    /// Back to the sheet's automatic technology.
    Delete,
}

impl TechEdit {
    /// Automatic micro-joints from the machine's values for the job (`ct1::for_spec`):
    /// the joint distance by quality and the joint gap (MTL7).
    pub fn auto_joints(mt: &crate::ct1::MachineTech, every: Option<f64>) -> TechEdit {
        TechEdit::AutoJoints { dist: mt.joint_dist, gap: mt.joint_gap, every, gap_wins: mt.section.is_some() }
    }

    /// Apply the change to a part's technology `t`. `holes` is how many cut
    /// holes the part has: cut contours below it are holes, the one at it
    /// the outline (as `PartTech::starts` counts them).
    pub fn apply(&self, t: &mut Option<PartTech>, holes: usize) {
        match self {
            TechEdit::AutoLeads { lead_type, position, scope: nest::LeadScope::All } => {
                let x = t.get_or_insert_with(PartTech::default);
                // LE13: switching on smooth joins alone must not turn
                // the sheet's placeholder lengths into a disabled exit
                // when Auto is later used on a part with no other settings.
                if !(x.smooth_leads.is_empty() && x.shred.is_default()) && only_process_choices(x) {
                    *x = PartTech { smooth_leads: x.smooth_leads, shred: x.shred, ..PartTech::default() };
                }
                x.corner_start = true;
                x.lead_type = *lead_type;
                x.position = *position;
                if x.lead_in <= 0.0 {
                    x.lead_in = PartTech::default().lead_in;
                }
                x.hole_leads = nest::SideLeads::default();
                x.outline_leads = nest::SideLeads::default();
            }
            TechEdit::AutoLeads { lead_type, position, scope } => {
                // One side alone (LE12): it takes the shape and position as its
                // own; the other side's leads stay as they are cut now. A part
                // without its own technology starts from the machine's (LE4).
                let inner = *scope == nest::LeadScope::Holes;
                let x = t.get_or_insert_with(cnc::auto_tech);
                // The part's lengths are 0 (its leads were deleted): this side
                // takes a length of its own, so the other side stays bare.
                let lead_in = (x.lead_in <= 0.0 && *lead_type != nest::LeadType::Machine).then_some(PartTech::default().lead_in);
                *x.side_mut(inner) = nest::SideLeads { off: false, auto: Some((*lead_type, *position)), lead_in };
            }
            TechEdit::SmoothLeads { machine, scope, enabled } => {
                let mut x = t.unwrap_or_else(cnc::auto_tech);
                let before = x.smooth_leads;
                x.smooth_leads.set(*machine, *scope, *enabled);
                if x.smooth_leads != before {
                    // A plain automatic part returns to following the sheet
                    // when its last process choice is cleared.
                    *t = (x != cnc::auto_tech()).then_some(x);
                }
            }
            TechEdit::MachineLeads(mt) => {
                let x = t.get_or_insert_with(PartTech::default);
                x.lead_in = mt.lead_in;
                x.lead_out = mt.lead_out;
                x.overlap = mt.overlap;
                x.position = mt.zone;
            }
            TechEdit::DeleteLeads(nest::LeadScope::All) => {
                if let Some(x) = t.as_mut() {
                    x.lead_in = 0.0;
                    x.lead_out = 0.0;
                    x.corner_start = false;
                    // Machine-table leads ignore the lengths: back to a plain type.
                    x.lead_type = nest::LeadType::Line;
                    x.starts = [None; 8];
                    x.lead_edits = [None; nest::LEAD_EDITS];
                    x.hole_leads = nest::SideLeads::default();
                    x.outline_leads = nest::SideLeads::default();
                } else {
                    *t = Some(PartTech { lead_in: 0.0, lead_out: 0.0, ..Default::default() });
                }
            }
            TechEdit::DeleteLeads(scope) => {
                // One side alone (LE12): its leads go, those picked, moved or
                // added by hand too; the other side keeps what it has.
                let inner = *scope == nest::LeadScope::Holes;
                let x = t.get_or_insert_with(cnc::auto_tech);
                *x.side_mut(inner) = nest::SideLeads { off: true, ..Default::default() };
                let on_side = |ci: u8| ((ci as usize) < holes) == inner;
                for st in x.starts.iter_mut() {
                    if st.is_some_and(|q| on_side(q.0)) {
                        *st = None;
                    }
                }
                let kept: Vec<nest::LeadEdit> = x.lead_edits.iter().flatten().filter(|e| !on_side(e.contour)).copied().collect();
                x.lead_edits = [None; nest::LEAD_EDITS];
                for (sl, e) in x.lead_edits.iter_mut().zip(kept) {
                    *sl = Some(e);
                }
            }
            TechEdit::AutoJoints { dist, gap, every, gap_wins } => {
                let x = t.get_or_insert_with(PartTech::default);
                // What it takes from the machine is kept as the machine's,
                // so a gas change can bring it up to date (GS14).
                if let Some(e) = every {
                    x.joint_every = e.max(0.0);
                    x.joint_every_machine = None;
                } else if x.joint_every <= 0.0 {
                    x.joint_every = auto_joint_every(x, dist);
                    x.joint_every_machine = Some(x.joint_every);
                }
                x.micro_joints = 0;
                if x.joint_width <= 0.0 || (*gap_wins && *gap > 0.0) {
                    x.joint_width = *gap;
                    x.joint_width_machine = Some(*gap);
                }
            }
            TechEdit::DeleteJoints => {
                if let Some(x) = t.as_mut() {
                    x.micro_joints = 0;
                    // Automatic joints are spaced by distance: that goes too.
                    x.joint_every = 0.0;
                    x.joint_every_machine = None;
                    x.joint_picks = [None; 12];
                    x.joint_features = Default::default();
                    // BL96: and the joints the program it was opened from left.
                    x.program_joints_off = true;
                }
            }
            TechEdit::Loops(on) => {
                if *on {
                    t.get_or_insert_with(PartTech::default).loops = true;
                } else if let Some(x) = t.as_mut() {
                    x.loops = false;
                }
            }
            TechEdit::AutoShred(s) => {
                let x = t.get_or_insert_with(cnc::auto_tech);
                x.shred = nest::Shred { auto: true, picks: x.shred.picks, ..*s };
            }
            TechEdit::DeleteShred => {
                if let Some(x) = t.as_mut() {
                    x.shred = nest::Shred::default();
                    // A part that had no technology of its own before goes back to none.
                    if *x == (PartTech { shred: x.shred, ..cnc::auto_tech() }) {
                        *t = None;
                    }
                }
            }
            TechEdit::Own => _ = t.get_or_insert_with(PartTech::default),
            TechEdit::Delete => *t = None,
        }
    }
}

/// The machine's automatic technology with no setting of the part's own
/// but process choices: smooth joins (LE13) and shred cutouts (HD1). Its
/// zero lengths and joint width are the sheet's placeholders, not settings.
fn only_process_choices(x: &PartTech) -> bool {
    *x == PartTech { smooth_leads: x.smooth_leads, shred: x.shred, ..cnc::auto_tech() }
}

/// The spacing Automatic micro-joints give a part (BN4): the machine's
/// distance `dist` for the part's own quality, else the outline's usual one
/// (CQ1).
fn auto_joint_every(t: &PartTech, dist: &[[f64; 4]; 12]) -> f64 {
    let q = t.quality.unwrap_or(crate::nest::CutQuality::FALLBACK).number();
    dist[q - 1][0]
}

/// GS14: after a gas change, a part's micro-joint gap and spacing that
/// Automatic micro-joints took from the machine take what the machine gives
/// for the new gas, `mt` (the section the gas picks, else the machine's own
/// values, MTL6/MTL7): the gap, and the spacing for the part's quality, as
/// Automatic picks them. A gap or spacing the programmer set, and the
/// places of joints placed on an element, stay.
pub fn joints_follow_machine(t: &mut PartTech, mt: &crate::ct1::MachineTech) {
    if t.joint_every_is_machines() {
        t.joint_every = auto_joint_every(t, &mt.joint_dist);
        t.joint_every_machine = Some(t.joint_every);
    }
    if t.joint_width_is_machines() && mt.joint_gap > 0.0 {
        t.joint_width = mt.joint_gap;
        t.joint_width_machine = Some(mt.joint_gap);
    }
}

/// The box round a part's text as it is marked, in part coordinates.
pub fn text_box(part: &Part, t: &nest::PartText) -> (P, P) {
    let pts: Vec<P> = t.strokes(&t.resolved(part, "", 0.0, 1)).into_iter().flatten().collect();
    pts.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]))
}

/// Whether the segment a–b crosses the box lo–hi (Liang–Barsky).
fn seg_hits_box(a: P, b: P, lo: P, hi: P) -> bool {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    let d = [b[0] - a[0], b[1] - a[1]];
    for i in 0..2 {
        for (p, q) in [(-d[i], a[i] - lo[i]), (d[i], hi[i] - a[i])] {
            if p.abs() < 1e-12 {
                if q < 0.0 {
                    return false;
                }
            } else {
                let r = q / p;
                if p < 0.0 {
                    t0 = t0.max(r);
                } else {
                    t1 = t1.min(r);
                }
                if t0 > t1 {
                    return false;
                }
            }
        }
    }
    true
}

/// The contours a text of the part comes within `clear` mm of (numbered
/// from 0 as `contours::list`): holes, marks and bend lines, by their
/// boxes; the outline when the text, `clear` wider, reaches past it or off
/// the part's material (a notch or the open middle of a ring, TX1).
pub fn text_touches(part: &Part, t: &nest::PartText, clear: f64) -> Vec<usize> {
    let (lo, hi) = text_box(part, t);
    if !lo[0].is_finite() {
        return vec![];
    }
    let list = contours::list(part);
    let boxes: Vec<(P, P)> = list.iter().map(|c| c.pts.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]))).collect();
    let area = |b: &(P, P)| (b.1[0] - b.0[0]) * (b.1[1] - b.0[1]);
    let outline = (0..boxes.len()).filter(|&k| list[k].closed).max_by(|&x, &y| area(&boxes[x]).total_cmp(&area(&boxes[y])));
    (0..list.len())
        .filter(|&k| list[k].state != crate::dxf::ContourState::LeaveOut)
        .filter(|&k| {
            let (a, b) = boxes[k];
            if Some(k) == outline {
                let (el, eh) = ([lo[0] - clear, lo[1] - clear], [hi[0] + clear, hi[1] + clear]);
                let pts = &list[k].pts;
                (0..2).any(|i| lo[i] < a[i] + clear || hi[i] > b[i] - clear)
                    || (0..pts.len()).any(|j| seg_hits_box(pts[j], pts[(j + 1) % pts.len()], el, eh))
                    || !nest::point_in_poly(pts, [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0])
            } else {
                (0..2).all(|i| lo[i] - clear <= b[i] && hi[i] + clear >= a[i])
            }
        })
        .collect()
}

/// TX2: add a marking text along the bottom of a part at the tallest
/// height, in half millimetres from `height` down to `min`, at which it is
/// clear of the part's holes, marks and bend lines by 1 mm. Gives the height
/// used, or the contours in its way at `min` (numbered from 0) with nothing
/// added.
pub fn add_text_clear(part: &mut Part, txt: &str, height: f64, kind: nest::TextKind, min: f64) -> Result<f64, Vec<usize>> {
    let mut h = height;
    loop {
        let mut trial = part.clone();
        add_text(&mut trial, txt, h, kind);
        let made = trial.texts.last().expect("just added");
        // The part itself may have made it smaller than asked.
        let (got, touches) = (made.height, text_touches(&trial, made, 1.0));
        if touches.is_empty() && got >= min - 1e-9 {
            *part = trial;
            return Ok(got);
        }
        if got <= min + 1e-9 || h <= min + 1e-9 {
            return Err(touches);
        }
        // Down to the next half millimetre under what was made, not under the smallest.
        h = (((got.min(h) * 2.0).ceil() - 1.0) / 2.0).max(min);
    }
}

/// Add a text in the middle of a box on the part (`lo`..`hi`, mm from the
/// part's lower-left), level, as tall as fits the box and stays 1 mm clear
/// of the part's holes, marks and bend lines (TX3): at `asked` mm when a
/// height is given, else the tallest half millimetre that does, never under
/// `min`. Gives the height used; when it can't be done, why, with nothing added.
pub fn add_text_in(part: &mut Part, txt: &str, lo: P, hi: P, asked: Option<f64>, kind: nest::TextKind, min: f64) -> Result<f64, String> {
    let (bw, bh) = (hi[0] - lo[0], hi[1] - lo[1]);
    if bw <= 0.0 || bh <= 0.0 {
        return Err("the area has no size".into());
    }
    let per_mm = crate::font::width(txt, 1.0);
    let fills = bh.min(if per_mm > 0.0 { bw / per_mm } else { bh });
    let mut h = match asked {
        Some(a) if a > fills + 1e-9 => return Err(format!("at {a} mm high it is {:.1} × {a} mm, and the area is {:.1} × {:.1} mm: it fits up to {:.1} mm high (leave height out and it is made as tall as fits and is clear)", per_mm * a, bw, bh, fills)),
        Some(a) => a,
        None => (fills * 2.0).floor() / 2.0,
    };
    loop {
        if h < min - 1e-9 {
            return Err(format!("it fits the area ({bw:.1} × {bh:.1} mm) only {:.1} mm high, under the smallest marking text, {min} mm", fills));
        }
        let wid = per_mm * h;
        let mut trial = part.clone();
        trial.texts.push(nest::PartText { text: txt.to_string(), at: [lo[0] + (bw - wid) / 2.0, lo[1] + (bh - h) / 2.0], height: h, angle: 0.0, curve: 0.0, kind });
        let touches = if kind.machined() { text_touches(&trial, trial.texts.last().expect("just added"), 1.0) } else { vec![] };
        if touches.is_empty() {
            *part = trial;
            return Ok(h);
        }
        if asked.is_some() || h <= min + 1e-9 {
            return Err(format!("in that area it comes within 1 mm of contour(s) {}{}", touches.iter().map(|k| (k + 1).to_string()).collect::<Vec<_>>().join(", "), if asked.is_some() { " at that height (leave height out and it is made as tall as is clear)".to_string() } else { format!(" even at the smallest marking text, {min} mm") }));
        }
        h = (((h * 2.0).ceil() - 1.0) / 2.0).max(min);
    }
}

/// Add a text along the bottom of a part, centred and shrunk to fit.
pub fn add_text(part: &mut Part, txt: &str, height: f64, kind: nest::TextKind) {
    let (w, h) = part.bbox();
    let mut ht = height.min(h * 0.25);
    let wid = crate::font::width(txt, ht);
    if wid > w * 0.8 {
        ht *= w * 0.8 / wid;
    }
    let wid = crate::font::width(txt, ht);
    let at = [(w - wid) / 2.0, h * 0.08];
    part.texts.push(nest::PartText { text: txt.to_string(), at, height: ht, angle: 0.0, curve: 0.0, kind });
}

/// Lead-in on element `elem` of the part (numbered as `nest::elements_of`):
/// the contour starts by the third of a line that was picked, otherwise at the
/// element's middle (LP1–LP3), if the element is long enough.
pub fn lead_on_element(part: &mut Part, elem: usize, pick: Option<P>) -> Result<String, String> {
    let elems = nest::elements_of(&part.geometry());
    let e = elems.get(elem).ok_or_else(|| format!("The part has {} element(s); there is no element {}.", elems.len(), elem + 1))?;
    let (ci, kind, len) = (e.contour, e.kind, e.length);
    let min = part.tech.map_or(5.0, |t| t.lead_in).max(1.0);
    if len < min {
        return Err(format!("That {} is {len:.1} mm — too short for a {min:.1} mm lead.", kind.label().to_lowercase()));
    }
    let overlap = part.tech.map_or(0.0, |t| t.overlap);
    let Some(at) = e.lead_point(pick, overlap, nest::LEAD_LINEAR_TOL) else {
        return Err(format!("That {} is too short for the lead and its {overlap} mm overlap.", kind.label().to_lowercase()));
    };
    let where_ = match (kind, pick) {
        (nest::ElemKind::Line, Some(p)) => {
            let (a, b) = (e.pts[0], e.pts[e.pts.len() - 1]);
            let r = (((p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1])) / (e.length * e.length)).clamp(0.0, 1.0);
            if r <= nest::LEAD_PICK_LOW { "near the start of" } else if r < nest::LEAD_PICK_HIGH { "in the middle of" } else { "near the end of" }
        }
        _ => "in the middle of",
    };
    let mut t = part.tech.unwrap_or_default();
    for s in t.starts.iter_mut() {
        if s.is_some_and(|x| x.0 as usize == ci) {
            *s = None;
        }
    }
    if let Some(slot) = t.starts.iter_mut().find(|s| s.is_none()) {
        *slot = Some((ci as u8, at));
    }
    // A new start replaces a lead moved by hand on that contour (LE6); one
    // it shared with the holes of its shape stays on them (LE8).
    let mut list: Vec<nest::LeadEdit> = t.lead_edits.iter().flatten().copied().collect();
    hand_off(part, &mut list, ci);
    put_hand_leads(&mut t, list)?;
    part.tech = Some(t);
    Ok(format!("Lead-in placed {where_} the {} ({len:.1} mm).", kind.label().to_lowercase()))
}

// ---------------------------------------------------------------------------
// Leads moved by hand (LE1–LE7)
// ---------------------------------------------------------------------------

/// Which end of a contour's lead: the lead-in's pierce or the lead-out's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeadEnd {
    In,
    Out,
}

impl LeadEnd {
    pub fn label(self) -> &'static str {
        match self {
            LeadEnd::In => "lead-in",
            LeadEnd::Out => "lead-out",
        }
    }
}

/// A contour's leads as they are cut (LE1): each end as (distance, angle)
/// from where it meets the contour, the angles it may be given, and whether
/// it was placed by hand. `None` = the contour has no such lead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeadEnds {
    pub lead_in: Option<(f64, f64)>,
    pub lead_out: Option<(f64, f64)>,
    pub in_angles: (f64, f64),
    pub out_angles: (f64, f64),
    pub hand: bool,
}

/// A planned contour's lead ends (LE1), measured on the drawn contour as the
/// plan built them, so kerf compensation (KC8) doesn't change the numbers. A
/// punched contour, or one that starts at its first micro-joint's lead-in
/// (MJ5), has none of its own.
pub fn lead_ends(c: &cnc::Contour) -> LeadEnds {
    let own = c.punch.is_none() && !c.closing;
    let [si, so] = c.lead_spots;
    LeadEnds { lead_in: si.end.filter(|_| own), lead_out: so.end.filter(|_| own), in_angles: crate::leads::hand_angles(si.open), out_angles: crate::leads::hand_angles(so.open), hand: c.lead_hand }
}

/// The number part-info, the window and messages give contour `ci` (CS1).
pub fn contour_number(part: &Part, ci: usize) -> usize {
    dxf::cut_order(&contours::list(part)).get(ci).copied().unwrap_or(ci) + 1
}

/// Drag the free end of contour `ci`'s lead-in (its pierce) or lead-out to
/// `pointer`, part mm (LE2): the GUI's drag, frame by frame. With `same`
/// (All the same contours) every hole of its shape takes the lead too (LE8).
/// The message gives lengths in `unit`, the window's (NST-16).
pub fn drag_lead_end(parts: &mut [Part], idx: usize, spec: &SheetSpec, ci: usize, end: LeadEnd, pointer: P, same: bool, unit: crate::units::LenUnit) -> Result<String, String> {
    place_lead_end(parts, idx, spec, ci, end, same, unit, |frame, open, _| Ok(crate::leads::hand_polar(frame, end == LeadEnd::In, open, pointer)))
}

/// Give contour `ci`'s lead-in pierce or lead-out end a length (mm) and/or
/// an angle (degrees from the contour, into the scrap) by hand (LE1, LE2);
/// what isn't given stays as the lead is cut now. With `same`, every hole of
/// its shape takes the lead too (LE8).
pub fn set_lead_end(parts: &mut [Part], idx: usize, spec: &SheetSpec, ci: usize, end: LeadEnd, len: Option<f64>, angle: Option<f64>, same: bool) -> Result<String, String> {
    let no = contour_number(&parts[idx], ci);
    place_lead_end(parts, idx, spec, ci, end, same, crate::units::LenUnit::Mm, |_, open, now| {
        let (lo, hi) = crate::leads::hand_angles(open);
        let what = end.label();
        let len = match (len, now) {
            (Some(l), _) => l,
            (None, Some((l, _))) => l,
            (None, None) => return Err(format!("Contour {no} has no {what} yet: give its length too.")),
        };
        if !len.is_finite() || len < crate::leads::HAND_MIN_LEN {
            return Err(format!("A {what} moved by hand is at least {} mm long; {len} mm is too short. To cut without it, delete the leads (leads mode=delete).", crate::leads::HAND_MIN_LEN));
        }
        let a = match (angle, now) {
            (Some(a), _) => {
                if !(lo - 1e-9..=hi + 1e-9).contains(&a) {
                    return Err(format!("The {what} on contour {no} can lean {lo:.0}° to {hi:.0}° from the contour (the scrap side; 90° = square off it). {a}° would put it into the part."));
                }
                a
            }
            (None, Some((_, a))) => a,
            (None, None) => 90.0,
        };
        Ok(crate::leads::hand_clamp(len, a, open))
    })
}

#[allow(clippy::too_many_arguments)]
fn place_lead_end(parts: &mut [Part], idx: usize, spec: &SheetSpec, ci: usize, end: LeadEnd, same: bool, unit: crate::units::LenUnit, pick: impl FnOnce((P, P, P), f64, Option<(f64, f64)>) -> Result<(f64, f64), String>) -> Result<String, String> {
    let c = own_lead_contour(parts, idx, spec, ci, "drag that joint's lead instead, or delete the joints first")?;
    let part = &parts[idx];
    let no = contour_number(part, ci);
    // Measured on the drawn contour, not the offset path (KC8).
    let spot = c.lead_spots[usize::from(end == LeadEnd::Out)];
    let (len, ang) = pick(spot.frame, spot.open, spot.end)?;
    let mut e = lead_now(part, ci, &c);
    match end {
        LeadEnd::In => e.lead_in = Some((len, ang)),
        LeadEnd::Out => e.lead_out = Some((len, ang)),
    }
    // A lead removed by hand comes back with the end given (LE11).
    e.off = false;
    let took = store_hand_lead(&mut parts[idx], ci, e, same)?;
    // Say what is cut now: a lead that would cross the part is shortened (LE5).
    let plan = cnc::plan_part(parts, idx, spec);
    let cut = plan.contours.iter().find(|c| c.contour == ci).map(lead_ends);
    let got = cut.and_then(|x| if end == LeadEnd::In { x.lead_in } else { x.lead_out });
    let short = got.filter(|g| g.0 < len - 0.05).map_or(String::new(), |g| format!(" — cut {}: the rest would cross the part", unit.len(g.0, 1)));
    let also = if took > 0 { format!(", and on {} too", others(took)) } else { String::new() };
    Ok(format!("Contour {no}'s {} moved by hand: {} at {ang:.0}° from the contour{also}{short}.", end.label(), unit.len(len, 1)))
}

/// Give contour `ci`'s lead its own shape `kind` (LE9): the Part view's
/// lead card and `lead-edit type=`. The lead keeps where it starts and about
/// how far it reaches; ends moved by hand go, so the new shape shows. With
/// `same`, every hole of its shape takes it too (LE8).
pub fn set_lead_type(parts: &mut [Part], idx: usize, spec: &SheetSpec, ci: usize, kind: nest::LeadType, same: bool) -> Result<String, String> {
    let c = own_lead_contour(parts, idx, spec, ci, "delete the joints first to give it a lead of its own")?;
    let part = &parts[idx];
    let no = contour_number(part, ci);
    let mut e = lead_now(part, ci, &c);
    e.kind = Some(kind);
    e.lead_in = None;
    e.lead_out = None;
    e.off = false;
    let took = store_hand_lead(&mut parts[idx], ci, e, same)?;
    let also = if took > 0 { format!(", and on {} too", others(took)) } else { String::new() };
    Ok(format!("Contour {no}'s lead is now {}{also}.", lead_shape_words(kind)))
}

/// Contour `ci` as planned on the part alone, refused (with what to do
/// instead) when it isn't cut, is punched, or starts at a micro-joint (MJ5;
/// `joints` says what to do then).
fn own_lead_contour(parts: &[Part], idx: usize, spec: &SheetSpec, ci: usize, joints: &str) -> Result<cnc::Contour, String> {
    let part = parts.get(idx).ok_or("No such part.")?;
    let no = contour_number(part, ci);
    let plan = cnc::plan_part(parts, idx, spec);
    let Some(c) = plan.contours.into_iter().find(|c| c.contour == ci) else {
        return Err(format!("Contour {no} isn't cut (see part-info for the cut contours), so it has no lead."));
    };
    if c.punch.is_some() {
        return Err(format!("Contour {no} is punched on this machine: it has no leads."));
    }
    if c.closing {
        return Err(format!("Contour {no} starts at its first micro-joint's lead-in: {joints}."));
    }
    Ok(c)
}

/// What `own_lead_contour` says to do about the joints when a lead's start
/// is placed or removed by hand.
const BY_HAND: &str = "delete the joints first to place its lead by hand";

/// Where on cut contour `ci` a pointer at `p` (part mm) puts the start: the
/// nearest point of the drawn contour, or a corner within `snap` mm (LE10).
fn start_on(part: &Part, ci: usize, p: P, snap: f64) -> Option<P> {
    let pts = cut_contour(part, ci).filter(|c| c.len() >= 2)?;
    let corner = pts.iter().copied().filter(|&q| (corner_at_pt(&pts, q) - 180.0).abs() > nest::ELEMENT_CORNER_DEG).min_by(|a, b| dist(*a, p).total_cmp(&dist(*b, p)));
    if let Some(q) = corner.filter(|&q| snap > 0.0 && dist(q, p) <= snap) {
        return Some(q);
    }
    Some(cnc::project_on(&pts, p).1)
}

/// The inside angle of the contour at its point `q` (180 = no corner).
fn corner_at_pt(pts: &[P], q: P) -> f64 {
    let k = pts.iter().position(|&x| x == q).unwrap_or(0);
    cnc::corner_at(pts, k).0
}

/// The lead contour `ci` is cut with now, as one placed by hand (LE1): its
/// own or the one it shares (LE8), else a new one built from the plan's.
fn lead_now(part: &Part, ci: usize, c: &cnc::Contour) -> nest::LeadEdit {
    hand_lead(part, ci).map(|(e, _)| e).unwrap_or_else(|| {
        let own = cut_contour(part, ci).unwrap_or_default();
        nest::LeadEdit { contour: ci as u8, at: cnc::start_at_point(own, c.lead_spots[0].frame.0)[0], rec: c.lead_rec as u8, lead_in: None, lead_out: None, same: false, kind: None, off: false }
    })
}

/// How far along a contour `at` sits from its drawn start, in words for
/// messages: "62.0 mm along it".
fn along(part: &Part, ci: usize, at: P, unit: crate::units::LenUnit) -> String {
    let s = cut_contour(part, ci).map_or(0.0, |pts| cnc::project_on(&pts, at).2);
    format!("{} along it", unit.len(s, 1))
}

/// Ends placed by hand keep their length, but an angle the scrap at the
/// lead's new start doesn't open to (a lead swung round a corner, slid onto
/// a straight edge) is held inside it, as a drag would (LE2, LE10).
fn fit_ends(parts: &mut [Part], idx: usize, spec: &SheetSpec, ci: usize, mut e: nest::LeadEdit, same: bool) -> Result<(), String> {
    if e.lead_in.is_none() && e.lead_out.is_none() {
        return Ok(());
    }
    let plan = cnc::plan_part(parts, idx, spec);
    let Some(c) = plan.contours.iter().find(|c| c.contour == ci) else { return Ok(()) };
    let fit = |x: Option<(f64, f64)>, open: f64| x.map(|(l, a)| crate::leads::hand_clamp(l, a, open));
    let (fi, fo) = (fit(e.lead_in, c.lead_spots[0].open), fit(e.lead_out, c.lead_spots[1].open));
    if (fi, fo) != (e.lead_in, e.lead_out) {
        e.lead_in = fi;
        e.lead_out = fo;
        store_hand_lead(&mut parts[idx], ci, e, same)?;
    }
    Ok(())
}

/// Slide where contour `ci`'s lead meets the contour to the point nearest
/// `pointer`, part mm (LE10): the GUI's drag of the lead's foot, frame by
/// frame, and `lead-edit at=`. The lead keeps its shape, length and angles;
/// `snap` (mm) takes a corner that near. A contour without a lead pierces
/// there. With `same`, every hole of its shape takes it too (LE8).
#[allow(clippy::too_many_arguments)]
pub fn move_lead_start(parts: &mut [Part], idx: usize, spec: &SheetSpec, ci: usize, pointer: P, snap: f64, same: bool, unit: crate::units::LenUnit) -> Result<String, String> {
    let c = own_lead_contour(parts, idx, spec, ci, BY_HAND)?;
    let part = &parts[idx];
    let no = contour_number(part, ci);
    let at = start_on(part, ci, pointer, snap).ok_or_else(|| format!("Contour {no} has no points to start on."))?;
    let mut e = lead_now(part, ci, &c);
    e.at = at;
    let bare = c.lead_path.len() < 2;
    let where_ = along(part, ci, at, unit);
    let took = store_hand_lead(&mut parts[idx], ci, e, same)?;
    fit_ends(parts, idx, spec, ci, e, same)?;
    let also = if took > 0 { format!(", and on {} too", others(took)) } else { String::new() };
    let what = if bare { "pierce" } else { "lead" };
    Ok(format!("Contour {no}'s {what} moved to {where_}{also}."))
}

/// Put a lead on contour `ci` starting exactly at the point nearest `at`,
/// part mm (LE10): the Part view's right-click *Lead here* and `lead-edit
/// mode=add`. A lead it has keeps its shape; a contour without one (its
/// leads deleted, removed, or 0 mm long) gets the part's shape for it, at
/// the machine table's length. With `same`, every hole of its shape too.
pub fn add_lead_at(parts: &mut [Part], idx: usize, spec: &SheetSpec, ci: usize, at: P, same: bool, unit: crate::units::LenUnit) -> Result<String, String> {
    let c = own_lead_contour(parts, idx, spec, ci, BY_HAND)?;
    let part = &parts[idx];
    let no = contour_number(part, ci);
    let at = start_on(part, ci, at, 0.0).ok_or_else(|| format!("Contour {no} has no points to start on."))?;
    let before = part.clone();
    let mut e = lead_now(part, ci, &c);
    let had = !e.off && c.lead_path.len() >= 2;
    e.at = at;
    e.off = false;
    if !had {
        e.kind = Some(e.kind.unwrap_or_else(|| part.tech.map_or(nest::LeadType::Machine, |t| t.for_side(c.inner).lead_type)));
        e.lead_in = None;
        e.lead_out = None;
    }
    let where_ = along(part, ci, at, unit);
    let took = store_hand_lead(&mut parts[idx], ci, e, same)?;
    fit_ends(parts, idx, spec, ci, e, same)?;
    // The machine's table may give this kind of contour no lead: then a plain one.
    let has = |parts: &[Part]| cnc::plan_part(parts, idx, spec).contours.iter().any(|x| x.contour == ci && x.lead_path.len() >= 2);
    if !has(parts) {
        e.kind = Some(nest::LeadType::Line);
        store_hand_lead(&mut parts[idx], ci, e, same)?;
    }
    // Shortened to nothing against its own part (LE5): nothing changes.
    if !has(parts) {
        parts[idx] = before;
        return Err(format!("No lead fits at {where_} on contour {no}: it would cross the part. Try another spot."));
    }
    let also = if took > 0 { format!(", and on {} too", others(took)) } else { String::new() };
    let shape = lead_shape(&parts[idx], ci).0;
    Ok(if had { format!("Contour {no}'s lead moved to {where_}{also}.") } else { format!("Contour {no} has {} at {where_}{also}.", lead_shape_words(shape)) })
}

/// Cut contour `ci` without a lead (LE11): it pierces on the contour where
/// it starts. The Part view's *Remove this lead* (and Delete on a picked
/// lead), and `lead-edit mode=remove`. With `same`, every hole of its shape.
pub fn remove_lead(parts: &mut [Part], idx: usize, spec: &SheetSpec, ci: usize, same: bool) -> Result<String, String> {
    let c = own_lead_contour(parts, idx, spec, ci, BY_HAND)?;
    let part = &parts[idx];
    let no = contour_number(part, ci);
    let mut e = lead_now(part, ci, &c);
    if e.off || c.lead_path.len() < 2 {
        return Err(format!("Contour {no} has no lead to remove: it already pierces on the contour."));
    }
    e.off = true;
    e.lead_in = None;
    e.lead_out = None;
    let took = store_hand_lead(&mut parts[idx], ci, e, same)?;
    let also = if took > 0 { format!(", and from {} too", others(took)) } else { String::new() };
    Ok(format!("Contour {no}'s lead removed{also}: it pierces on the contour. Right-click it → Lead here to put one back."))
}

/// The shape contour `ci`'s lead is cut with, and whether it was picked for
/// that lead alone (LE9) rather than set for the whole part.
pub fn lead_shape(part: &Part, ci: usize) -> (nest::LeadType, bool) {
    match hand_lead(part, ci).and_then(|(e, _)| e.kind) {
        Some(k) => (k, true),
        None => (part.tech.map_or(nest::LeadType::Machine, |t| t.for_side(ci < cut_holes(part)).lead_type), false),
    }
}

/// A lead shape in a sentence: "an arc lead", "the machine table's lead".
pub fn lead_shape_words(k: nest::LeadType) -> String {
    match k {
        nest::LeadType::Machine => "the machine table's lead".into(),
        nest::LeadType::Arc => "an arc lead".into(),
        nest::LeadType::Line => "an inclined lead".into(),
        k => format!("a {} lead", k.label().to_lowercase()),
    }
}

/// "the other hole like it" / "the 3 holes like it": the other holes of the
/// same shape (LE8).
fn others(n: usize) -> String {
    if n == 1 {
        "the other hole like it".into()
    } else {
        format!("the {n} holes like it")
    }
}

/// A part's cut contours (cut holes first, the outline last, as
/// `PartTech::starts` and `lead_edits` count them), part coordinates.
fn cut_contours(part: &Part) -> Vec<Vec<P>> {
    let g = part.geometry();
    let mut v = g.holes;
    v.push(g.outline);
    v
}

/// How many cut holes a part has: its cut contours below this number are
/// holes, the one at it is the outline (as `PartTech::starts` counts them).
pub fn cut_holes(part: &Part) -> usize {
    match (part.shape, &part.custom) {
        (Shape::Custom, Some(c)) => c.holes.len(),
        _ => part.geometry().holes.len(),
    }
}

/// Cut contour `ci` of a part (see `cut_contours`), without making the rest.
fn cut_contour(part: &Part, ci: usize) -> Option<Vec<P>> {
    if let (Shape::Custom, Some(c)) = (part.shape, &part.custom) {
        return c.holes.get(ci).or((ci == c.holes.len()).then_some(&c.outline)).cloned();
    }
    cut_contours(part).into_iter().nth(ci)
}

/// The other cut holes of the same shape as cut contour `ci` (LE8, by CS5:
/// moved, not turned or mirrored; never the outline), in number order.
pub fn same_holes(part: &Part, ci: usize) -> Vec<usize> {
    let list = cut_contours(part);
    let holes = list.len().saturating_sub(1);
    match list.get(ci).filter(|_| ci < holes) {
        Some(own) => (0..holes).filter(|&j| j != ci && contours::same_points(own, &list[j], true)).collect(),
        None => vec![],
    }
}

/// Whether two or more of a part's cut holes are the same shape (LE8): the
/// Part view offers All the same contours for its leads then. Holes are
/// compared only with those of the same point count and about the same width.
pub fn has_same_holes(part: &Part) -> bool {
    let list = cut_contours(part);
    let holes = &list[..list.len().saturating_sub(1)];
    let mut keys: Vec<(usize, f64, usize)> = holes.iter().enumerate().map(|(i, h)| (h.len(), nest::bbox_of(h)[2] - nest::bbox_of(h)[0], i)).collect();
    keys.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    (0..keys.len()).any(|i| {
        let (n, w, a) = keys[i];
        keys[i + 1..].iter().take_while(|k| k.0 == n && k.1 - w <= 2.0 * dxf::JOIN_TOL).any(|k| contours::same_points(&holes[a], &holes[k.2], true))
    })
}

/// Lead `e`, set on contour `from`, moved onto cut contour `ci` (`to`) when
/// that is the same shape (LE8): the same lead at the same place on it.
fn moved_onto(e: &nest::LeadEdit, from: &[P], to: &[P], ci: usize) -> Option<nest::LeadEdit> {
    if !contours::same_points(from, to, true) {
        return None;
    }
    let (a, b) = (nest::bbox_of(from), nest::bbox_of(to));
    Some(nest::LeadEdit { contour: ci as u8, at: [e.at[0] + b[0] - a[0], e.at[1] + b[1] - a[1]], ..*e })
}

/// Whether a start is picked on an element of contour `ci`: that contour
/// doesn't take a lead shared by the holes of its shape (LE8).
fn start_picked(t: &PartTech, ci: usize) -> bool {
    t.starts.iter().flatten().any(|s| s.0 as usize == ci)
}

/// The lead moved by hand that cut contour `ci` is cut with, and the contour
/// it is set on (LE1, LE8): its own, else one set for every hole of its
/// shape on one of them (unless a start is picked on its element). `None`:
/// the plan places its lead.
pub fn hand_lead(part: &Part, ci: usize) -> Option<(nest::LeadEdit, usize)> {
    let t = part.tech.as_ref()?;
    if let Some(e) = t.lead_edit(ci) {
        return Some((e, ci));
    }
    if start_picked(t, ci) {
        return None;
    }
    let mut own: Option<Option<Vec<P>>> = None;
    for g in t.lead_edits.iter().flatten().filter(|e| e.same) {
        let Some(to) = own.get_or_insert_with(|| cut_contour(part, ci)) else { return None };
        let k = g.contour as usize;
        if let Some(e) = cut_contour(part, k).and_then(|from| moved_onto(g, &from, to, ci)) {
            return Some((e, k));
        }
    }
    None
}

/// Every cut contour's lead moved by hand (`hand_lead`), by contour number:
/// what the cut plan builds. Empty when there is none.
pub fn hand_leads(part: &Part) -> Vec<Option<nest::LeadEdit>> {
    let Some(t) = part.tech.as_ref() else { return vec![] };
    let set: Vec<nest::LeadEdit> = t.lead_edits.iter().flatten().copied().collect();
    if !set.iter().any(|e| e.same) {
        let n = set.iter().map(|e| e.contour as usize + 1).max().unwrap_or(0);
        return (0..n).map(|ci| t.lead_edit(ci)).collect();
    }
    let list = cut_contours(part);
    (0..list.len())
        .map(|ci| {
            t.lead_edit(ci).or_else(|| {
                if start_picked(t, ci) {
                    return None;
                }
                set.iter().filter(|e| e.same).find_map(|g| list.get(g.contour as usize).and_then(|from| moved_onto(g, from, &list[ci], ci)))
            })
        })
        .collect()
}

/// Take contour `ci`'s own lead out of `list`. One set for every hole of its
/// shape stays on the others (LE8): it moves to the first of them without a
/// lead or a start picked on an element of its own.
fn hand_off(part: &Part, list: &mut Vec<nest::LeadEdit>, ci: usize) {
    let Some(k) = list.iter().position(|x| x.contour as usize == ci) else { return };
    let free = |j: usize| !list.iter().any(|x| x.contour as usize == j) && !part.tech.as_ref().is_some_and(|t| start_picked(t, j));
    let heir = if list[k].same { same_holes(part, ci).into_iter().find(|&j| free(j)) } else { None };
    let moved = heir.and_then(|j| moved_onto(&list[k], &cut_contour(part, ci)?, &cut_contour(part, j)?, j));
    match moved {
        Some(h) => list[k] = h,
        None => {
            list.remove(k);
        }
    }
}

/// Write `list` back as the part's leads moved by hand (LE1: at most 16).
fn put_hand_leads(t: &mut PartTech, list: Vec<nest::LeadEdit>) -> Result<(), String> {
    if list.len() > nest::LEAD_EDITS {
        return Err(format!("This part already has {} leads moved by hand — put one back first (double-click its end, or lead-edit mode=reset).", nest::LEAD_EDITS));
    }
    t.lead_edits = [None; nest::LEAD_EDITS];
    for (s, x) in t.lead_edits.iter_mut().zip(list) {
        *s = Some(x);
    }
    Ok(())
}

/// Give cut contour `ci` the lead `e` moved by hand (LE1): for it alone, or
/// with `same` for every hole of its shape too (LE8), whose own leads and
/// starts picked on an element then go. Returns how many other holes take it.
fn store_hand_lead(part: &mut Part, ci: usize, mut e: nest::LeadEdit, same: bool) -> Result<usize, String> {
    let family = if same { same_holes(part, ci) } else { vec![] };
    // A part without its own technology takes the machine's automatic one (LE4).
    let mut t = part.tech.unwrap_or_else(cnc::auto_tech);
    let mut list: Vec<nest::LeadEdit> = t.lead_edits.iter().flatten().copied().collect();
    e.contour = ci as u8;
    e.same = !family.is_empty();
    if e.same {
        list.retain(|x| !family.contains(&(x.contour as usize)));
    } else {
        // Its lead alone changes: one it shared stays on the others.
        hand_off(part, &mut list, ci);
    }
    match list.iter().position(|x| x.contour as usize == ci) {
        Some(k) => list[k] = e,
        None => list.push(e),
    }
    put_hand_leads(&mut t, list)?;
    // The lead now starts where it was moved; a start picked on an element gives way (LE6).
    for s in t.starts.iter_mut() {
        if s.is_some_and(|x| x.0 as usize == ci || family.contains(&(x.0 as usize))) {
            *s = None;
        }
    }
    part.tech = Some(t);
    Ok(family.len())
}

/// Put contour `ci`'s lead moved by hand on every hole of its shape too
/// (LE8): the Part view's *Apply to them*, and `lead-edit same=true` without
/// lengths.
pub fn lead_to_same(part: &mut Part, ci: usize) -> Result<String, String> {
    let no = contour_number(part, ci);
    let Some((e, _)) = hand_lead(part, ci) else {
        return Err(format!("Contour {no}'s lead isn't moved by hand: move it first (drag its end, or lead-edit with in_length / in_angle), then share it."));
    };
    if same_holes(part, ci).is_empty() {
        return Err(format!("No other hole of this part is the same shape as contour {no} (moved, not turned or mirrored)."));
    }
    let took = store_hand_lead(part, ci, e, true)?;
    Ok(format!("Contour {no}'s lead is on {} too.", others(took)))
}

/// Put contour `ci`'s lead back to what the plan makes of it (LE6), or with
/// `None` every lead of the part. A lead set for every hole of a shape goes
/// from all of them (LE8); with `same` (All the same contours) so do the
/// leads of every hole like `ci`. Returns how many contours' leads changed.
pub fn reset_lead_edits(part: &mut Part, ci: Option<usize>, same: bool) -> usize {
    let before = hand_leads(part);
    let gone: Vec<usize> = match ci {
        Some(ci) => {
            let mut v = if same { same_holes(part, ci) } else { vec![] };
            v.push(ci);
            v.extend(hand_lead(part, ci).map(|(_, k)| k));
            v
        }
        None => (0..=u8::MAX as usize).collect(),
    };
    let Some(t) = part.tech.as_mut() else { return 0 };
    for e in t.lead_edits.iter_mut() {
        if e.is_some_and(|x| gone.contains(&(x.contour as usize))) {
            *e = None;
        }
    }
    let after = hand_leads(part);
    (0..before.len().max(after.len())).filter(|&k| before.get(k).copied().flatten() != after.get(k).copied().flatten()).count()
}

/// AM7–AM8: edit one part atomically. Picks are drawing numbers from zero,
/// while the saved overrides follow the closed cuts like picked joints.
/// None restores inheritance. Off also removes existing hand picks here.
pub fn feature_joints(part: &Part, picks: &[usize], rule: Option<nest::JointRule>) -> Result<Option<PartTech>, String> {
    use nest::JointRule;
    match rule {
        Some(JointRule::Count(n)) if !(1..=999).contains(&n) => return Err("Choose 1–999 joints per feature or delete them.".into()),
        Some(JointRule::Every(d)) if !(0.1..=5000.0).contains(&d) => return Err("Choose a spacing from 0.1 to 5000 mm.".into()),
        _ => {}
    }
    let list = contours::list(part);
    let cuts = dxf::cut_order(&list);
    let mut t = part.tech;
    for &k in picks {
        let Some(ci) = cuts.iter().position(|&n| n == k) else {
            return Err(format!("Contour {} must be a closed cut. Pick a cut hole or outline in part-info.", k + 1));
        };
        if rule.is_none() && t.is_none() {
            continue;
        }
        // AM7, LE13: automatic leads carry a placeholder zero gap, even
        // when Smooth joins was enabled before the first feature edit.
        let x = t.get_or_insert_with(cnc::auto_tech);
        if rule.is_some() && only_process_choices(x) {
            x.joint_width = PartTech::default().joint_width;
        }
        if let Some(row) = x.joint_features.iter_mut().find(|r| r.is_some_and(|r| r.0 == ci)) {
            *row = None;
        }
        if let Some(r) = rule {
            if r == JointRule::Off {
                for pick in &mut x.joint_picks {
                    if pick.is_some_and(|p| p.0 as usize == ci) {
                        *pick = None;
                    }
                }
            } else if x.joint_width <= 0.0 {
                return Err("Set a positive joint width in Joint settings or tech-set first.".into());
            }
            let slot = x.joint_features.iter_mut().find(|s| s.is_none())
                .ok_or_else(|| format!("At most {} feature settings per part. Reset another feature to the part settings first.", nest::JOINT_FEATURES))?;
            *slot = Some((ci, r));
        }
    }
    Ok(t)
}

/// HD3: shred the listed cutouts (`on` = Some(true)), keep them whole
/// (Some(false)) or put them back to Automatic (None), whatever Automatic
/// would do. `picks` are contour numbers from 0 (part-info's, less one);
/// each must be a cut hole, not the outline. A part without its own
/// technology keeps the machine's automatic leads.
pub fn shred_cutouts(part: &Part, picks: &[usize], on: Option<bool>) -> Result<Option<PartTech>, String> {
    let list = contours::list(part);
    let cuts = dxf::cut_order(&list);
    let holes = cut_holes(part);
    let mut t = part.tech;
    for &k in picks {
        let Some(ci) = cuts.iter().position(|&n| n == k).filter(|&ci| ci < holes) else {
            return Err(format!("Contour {} isn't a cutout. Pick a closed cut inside the outline in part-info (the outline itself can't be shredded).", k + 1));
        };
        if on.is_none() && t.is_none() {
            continue;
        }
        t.get_or_insert_with(cnc::auto_tech).shred.set_pick(ci, on)?;
    }
    Ok(t)
}

/// A micro-joint in the middle of each element listed; returns how many fitted.
pub fn joints_on_elements(part: &mut Part, picks: &[(usize, P)]) -> usize {
    let t = part.tech.get_or_insert_with(PartTech::default);
    if only_process_choices(t) {
        t.joint_width = PartTech::default().joint_width;
    }
    let mut placed = 0;
    for &(ci, mid) in picks {
        if let Some(slot) = t.joint_picks.iter_mut().find(|s| s.is_none()) {
            *slot = Some((ci as u8, mid));
            placed += 1;
        }
    }
    placed
}

// ---------------------------------------------------------------------------
// Machining: cut order, cut lines, plans, verification, programs.
// ---------------------------------------------------------------------------

/// Sheet `k`'s format; the job's sheet size when it has none recorded.
pub fn format_at(formats: &[SheetFormat], spec: &SheetSpec, k: usize) -> SheetFormat {
    formats.get(k).cloned().unwrap_or_else(|| SheetFormat::rect(spec.w, spec.h))
}

/// Identical sheets folded together, in nesting order (original: rows with
/// CopyIndx > 1 are hidden and Quantity counts the copies — MECHANICS.md #4):
/// the same parts in the same places on the same kind of sheet (a remnant or
/// another stock size is a different sheet), each sheet as often as it is
/// cut (SR1). Returns (first sheet index, number of identical sheets).
pub fn sheet_groups(result: &crate::nest::NestResult, spec: &SheetSpec) -> Vec<(usize, usize)> {
    sheet_rows(result, spec, None)
}

/// UX10: Jobs represents a repeated layout by its open copy. Keep the
/// first occurrence's row and quantity so revealing it never reorders
/// the job. Reports with no selection always use the first copy.
pub fn sheet_rows(result: &crate::nest::NestResult, spec: &SheetSpec, selected: Option<usize>) -> Vec<(usize, usize)> {
    let fmt = |i: usize| format_sig(&result.format(i, spec));
    let mut groups: Vec<(usize, usize, Vec<LayoutKey>)> = vec![];
    for (i, s) in result.sheets.iter().enumerate() {
        let g = layout_sig(s);
        let runs = nest::runs_at(&result.formats, i);
        if let Some(e) = groups.iter_mut().find(|e| e.2 == g && fmt(e.0) == fmt(i)) {
            e.1 += runs;
            if selected == Some(i) { e.0 = i; }
        } else {
            groups.push((i, runs, g));
        }
    }
    groups.into_iter().map(|(i, n, _)| (i, n)).collect()
}

/// What kind of sheet it is, as identical sheets are compared: its size to
/// 0.1 mm and its stock reference.
fn format_sig(f: &SheetFormat) -> (i64, i64, String) {
    ((f.w * 10.0).round() as i64, (f.h * 10.0).round() as i64, f.stock_ref.clone())
}

/// One part's place on a sheet, as identical sheets are compared: the part,
/// where it sits to 0.1 mm, its turns, mirror and spin to 0.01°.
type LayoutKey = (usize, i64, i64, u8, bool, i64);

/// A sheet's layout as identical sheets are compared (`sheet_groups`,
/// `fold_equal_sheets`): its parts' places, sorted.
fn layout_sig(s: &[Placed]) -> Vec<LayoutKey> {
    let mut v: Vec<LayoutKey> = s.iter().map(|p| (p.part, (p.x * 10.0).round() as i64, (p.y * 10.0).round() as i64, p.turns, p.mirror, (p.spin.deg * 100.0).round() as i64)).collect();
    v.sort();
    v
}

/// SR23: identical sheets as the cycles of one sheet, after Nest all with
/// Deal with equal sheets on. Two sheets are identical when they hold the
/// same parts in the same places (as `sheet_groups` compares them) on the
/// same sheet (its format equal in all but its cycles: a sheet added by hand
/// folds only with another one added by hand) with the same cut lines and
/// hand-picked cut order (then their parts also in the same order, as the
/// cut order names them by place), neither is empty and neither has had
/// remnants stored. The first keeps its place and is cut as often as all of them were
/// (SR1); the others go. Returns, for each sheet before, its number after.
pub fn fold_equal_sheets(sheets: &mut Vec<Vec<Placed>>, formats: &mut Vec<SheetFormat>, cuts: &mut Vec<Vec<CutLine>>, manual: &mut Vec<Vec<ManualCut>>) -> Vec<usize> {
    let n = sheets.len();
    if formats.len() < n {
        return (0..n).collect();
    }
    let bare = |f: &SheetFormat| SheetFormat { cycles: 0, ..f.clone() };
    let cut_of = |c: &[Vec<CutLine>], k: usize| c.get(k).cloned().unwrap_or_default();
    let man_of = |m: &[Vec<ManualCut>], k: usize| m.get(k).cloned().unwrap_or_default();
    // Each sheet: the sheet it folds into (before), else itself.
    let mut into: Vec<usize> = (0..n).collect();
    let mut firsts: Vec<(usize, Vec<LayoutKey>, SheetFormat)> = vec![];
    for k in 0..n {
        if sheets[k].is_empty() || !formats[k].made.is_empty() {
            continue;
        }
        let (sig, f) = (layout_sig(&sheets[k]), bare(&formats[k]));
        let same_order = |i: usize| man_of(manual, k).is_empty() || sheets[i].iter().zip(&sheets[k]).all(|(a, b)| layout_sig(std::slice::from_ref(a)) == layout_sig(std::slice::from_ref(b)));
        match firsts.iter().find(|(i, s, g)| *s == sig && *g == f && cut_of(cuts, *i) == cut_of(cuts, k) && man_of(manual, *i) == man_of(manual, k) && same_order(*i)) {
            Some(&(i, _, _)) => into[k] = i,
            None => firsts.push((k, sig, f)),
        }
    }
    let mut map = vec![0; n];
    let mut runs = vec![0u32; n];
    for k in 0..n {
        runs[into[k]] += formats[k].runs() as u32;
    }
    let mut at = 0;
    for k in 0..n {
        if into[k] == k {
            map[k] = at;
            at += 1;
        }
    }
    for k in 0..n {
        map[k] = map[into[k]];
    }
    if at == n {
        return map;
    }
    for k in 0..n {
        if into[k] == k && runs[k] > 1 {
            formats[k].cycles = runs[k];
        }
    }
    keep_folded(sheets, &into);
    keep_folded(formats, &into);
    keep_folded(cuts, &into);
    keep_folded(manual, &into);
    map
}

/// `v` without the sheets folded into another (`into[k] != k`).
fn keep_folded<T>(v: &mut Vec<T>, into: &[usize]) {
    let mut k = 0;
    v.retain(|_| {
        let kept = into.get(k).is_none_or(|&i| i == k);
        k += 1;
        kept
    });
}

/// Cutting plan of every sheet (manual picks first, the rest automatically),
/// each with its own sheet size.
pub fn plans(parts: &[Part], sheets: &[Vec<Placed>], formats: &[SheetFormat], spec: &SheetSpec, manual: &[Vec<ManualCut>]) -> Vec<SheetPlan> {
    let ks: Vec<usize> = (0..sheets.len()).collect();
    per_sheet(&ks, |k| plan_at(parts, sheets, formats, spec, manual, k))
}

/// `f` of every sheet in `ks`, in that order. Sheets are planned each on
/// their own, so several are worked on at once on several cores; each
/// worker reads the machine technology and the material list the calling
/// thread reads, and the answers are put back in sheet order. A panic in a
/// worker counts as a crash exactly when it would have on the calling
/// thread (FB7, FB8).
pub fn per_sheet<T: Send>(ks: &[usize], f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let workers = if ks.len() <= 1 { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get()).min(ks.len()) };
    if workers <= 1 {
        return ks.iter().map(|&k| f(k)).collect();
    }
    let list = material::current();
    let window = feedback::closes_window();
    #[cfg(test)]
    let tech = crate::ct1::thread_active();
    let next = AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<T>>> = ks.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let list = list.clone();
                #[cfg(test)]
                let tech = tech.clone();
                let (f, next, slots) = (&f, &next, &slots);
                s.spawn(move || {
                    #[cfg(test)]
                    crate::ct1::set_thread_active(tech);
                    feedback::for_window(window, || {
                        material::reading_shared(list, || loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            let Some(&k) = ks.get(i) else { break };
                            let r = f(k);
                            *slots[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                        })
                    })
                })
            })
            .collect();
        // A worker that failed fails the call with its own message.
        for h in handles {
            if let Err(p) = h.join() {
                std::panic::resume_unwind(p);
            }
        }
    });
    slots.into_iter().map(|m| m.into_inner().unwrap_or_else(|e| e.into_inner()).expect("every sheet done")).collect()
}

/// Cutting plan of sheet `k` alone: the same plan `plans` gives for it, as
/// each sheet is planned with its own parts, size and hand cuts only.
pub fn plan_at(parts: &[Part], sheets: &[Vec<Placed>], formats: &[SheetFormat], spec: &SheetSpec, manual: &[Vec<ManualCut>], k: usize) -> SheetPlan {
    cnc::plan_manual(parts, &sheets[k], &spec.for_format(&format_at(formats, spec, k)), manual.get(k).map_or(&[][..], |v| v.as_slice()))
}

/// The ISO program of one sheet (sheet numbers from 1; `spec` with that
/// sheet's size), cut lines last; `bridge` is the remnant line's edge offset,
/// `runs` how many times the sheet is cut (SR22).
#[allow(clippy::too_many_arguments)]
pub fn program(sheet_no: usize, parts: &[Part], sheet: &[Placed], spec: &SheetSpec, plan: &SheetPlan, cuts: &[CutLine], marks: &[Vec<crate::nest::P>], post: &crate::post::PostConfig, bridge: f64, runs: usize) -> String {
    program_dated(sheet_no, parts, sheet, spec, plan, cuts, marks, post, bridge, runs, crate::omax::date_now())
}

/// `program` with the date an OMAX file carries given (`omax::date_now` form).
#[allow(clippy::too_many_arguments)]
pub fn program_dated(sheet_no: usize, parts: &[Part], sheet: &[Placed], spec: &SheetSpec, plan: &SheetPlan, cuts: &[CutLine], marks: &[Vec<crate::nest::P>], post: &crate::post::PostConfig, bridge: f64, runs: usize, date: f64) -> String {
    // BV59: a ByStar Fiber laser's programs are .bvc jobs, never G-code.
    if post.bystar.is_some() {
        return bystar_sheet_text("JOB", sheet_no, parts, sheet, spec, plan, cuts, &SheetFormat::rect(spec.w, spec.h), marks, runs, post, &Default::default());
    }
    let blocks = program_blocks(cuts, marks, spec, bridge);
    if post.omax {
        return crate::omax::program(sheet_no, sheet.len(), runs, spec, plan, &blocks, date);
    }
    cnc::program_lines(sheet_no, parts, sheet, spec, plan, &blocks, post, runs)
}

/// OM1, OM3: why sheet `sheet_no`'s OMAX file can't be written — what it
/// can't say, or, read back, it doesn't cut what the plan cuts. None when it
/// can. Export and the agents' `program` stop on it.
#[allow(clippy::too_many_arguments)]
pub fn omax_refusal(sheet_no: usize, sheet: &[Placed], spec: &SheetSpec, plan: &SheetPlan, cuts: &[CutLine], marks: &[Vec<crate::nest::P>], bridge: f64) -> Option<String> {
    let mut issues = crate::omax::unsupported(plan);
    if issues.is_empty() {
        let blocks = program_blocks(cuts, marks, spec, bridge);
        issues = crate::omax::check(&crate::omax::program(sheet_no, sheet.len(), 1, spec, plan, &blocks, 0.0), plan, &blocks);
    }
    (!issues.is_empty()).then(|| format!("Sheet {sheet_no}'s OMAX file wasn't written: {}.", issues.join("; ")))
}

/// A sheet's extra program blocks: free cut paths, then the remnant marks
/// (RF9), then the remnant line last so the remnant only comes loose at the end.
pub fn program_blocks(cuts: &[CutLine], marks: &[Vec<crate::nest::P>], spec: &SheetSpec, bridge: f64) -> Vec<(String, Vec<crate::nest::P>)> {
    let mut v = cutoff::gcode_lines(cuts, spec, bridge);
    let at = v.iter().position(|(l, _)| l == "REMNANT LINE").unwrap_or(v.len());
    v.splice(at..at, marks.iter().map(|s| ("REMNANT MARK".to_string(), s.clone())));
    v
}

/// Why a cut line can't go on the sheet (VP4), as a refusal that says what
/// to do instead; None when it can.
pub fn line_refusal(parts: &[Part], sheet: &[Placed], spec: &SheetSpec, pts: &[P]) -> Option<String> {
    Some(match cutoff::line_clash(parts, sheet, spec, pts)? {
        cutoff::LineClash::OffSheet(p) => format!("That line runs off the sheet at {:.1}, {:.1} — the sheet is {:.0} × {:.0} mm: draw it on the sheet.", p[0], p[1], spec.w, spec.h),
        cutoff::LineClash::Part(i) => format!("That line would cut into part #{} — keep it {:.2} mm (half the cut width) from the parts: draw it through the gaps.", i + 1, cutoff::line_clearance(spec)),
    })
}

/// Add a cut line to a sheet's list; a new remnant line replaces the old one
/// (one remnant per sheet). Refused when it leaves the sheet or would cut
/// into a part (VP4).
pub fn add_cut_line(parts: &[Part], sheet: &[Placed], spec: &SheetSpec, list: &mut Vec<CutLine>, line: CutLine) -> Result<(), String> {
    if let Some(why) = line_refusal(parts, sheet, spec, &line.pts) {
        return Err(why);
    }
    if line.kind == CutKind::Remnant {
        list.retain(|l| l.kind != CutKind::Remnant);
    }
    list.push(line);
    Ok(())
}

/// A drawn path: a line from one sheet edge to the opposite one separates a
/// remnant, anything else is a free cut line.
pub fn classify_path(pts: Vec<P>, spec: &SheetSpec) -> CutLine {
    let kind = if cutoff::remnant_region(&pts, spec).is_some() { CutKind::Remnant } else { CutKind::Free };
    CutLine { pts, kind }
}

/// The remnants a sheet's remnant lines cut off (sheet coordinates, largest
/// first): the sheet less the cut strip and the parts (remnant.rs).
/// `kerf` is the cut's width (`kerf::kerf_mm`: the machine's, else 0.3 mm).
pub fn remnant_pieces(parts: &[Part], sheet: &[Placed], f: &SheetFormat, cuts: &[CutLine], kerf: f64) -> Vec<crate::stock::Outline> {
    if !cuts.iter().any(|l| l.kind == CutKind::Remnant) {
        return vec![];
    }
    crate::remnant::sheet_remnants_cached(parts, sheet, f, cuts, kerf)
}

/// (width, height, area) of the largest remnant the sheet's remnant lines cut off.
pub fn remnant_info(parts: &[Part], sheet: &[Placed], f: &SheetFormat, cuts: &[CutLine], kerf: f64) -> Option<(f64, f64, f64)> {
    let r = remnant_pieces(parts, sheet, f, cuts, kerf).into_iter().next()?;
    let (w, h) = r.size();
    Some((w, h, r.area_mm2()))
}

/// Pick the contour nearest `p` (sheet mm) as the next manual cut. Returns the
/// status line; a contour is cut once (MM3).
pub fn manual_pick(parts: &[Part], sheet: &[Placed], list: &mut Vec<ManualCut>, p: P, tol: f64, reverse: bool) -> Result<String, String> {
    let Some((i, ci, q)) = cnc::nearest_contour(parts, sheet, p, tol) else {
        return Err("No contour there — pick on a part's edge or a hole.".into());
    };
    let name = parts[sheet[i].part].name.clone();
    let holes = parts[sheet[i].part].geometry().holes.len();
    let what = if ci == holes { "outside".to_string() } else { format!("hole {}", ci + 1) };
    if list.iter().any(|m| m.whole.is_none() && m.placed == i && m.contour == ci) {
        return Err(format!("The {what} of '{name}' (#{}) is already in the manual cut — undo the pick to change it.", i + 1));
    }
    list.push(ManualCut { placed: i, contour: ci, start: q, reverse, whole: None });
    let note = if ci == holes && holes > 0 { " (its holes first)" } else { "" };
    Ok(format!("Manual cut {}: {what} of '{name}' (#{}){}{note}.", list.len(), i + 1, if reverse { ", reversed" } else { "" }))
}

/// Verify Machining on one sheet: pierces in the scrap, holes first, leads,
/// parts inside the sheet, and (when asked) the safe distance between parts.
pub fn verify_sheet(parts: &[Part], sheet: &[Placed], spec: &SheetSpec, plan: &SheetPlan, cuts: &[CutLine], safe: Option<f64>) -> Vec<crate::v44::Issue> {
    use crate::v44::*;
    let mut issues: Vec<Issue> = crate::drawing::verify_machining(plan)
        .into_iter()
        .map(|t| Issue { code: if t.contains("drop first") { ERR_PARTS_FALL } else if t.contains("kerf") { ERR_KERF } else { OWN_CHECK }, text: t, at: None })
        .collect();
    issues.extend(no_lead_issues(plan));
    issues.extend(out_of_zone_issues(parts, sheet, spec.w, spec.h));
    issues.extend(stop_issues(parts, sheet, spec, plan, cuts));
    if let Some(need) = safe {
        issues.extend(safe_distance_issues(parts, sheet, need));
    }
    issues
}

/// What stops an export of the sheet (JOB-41, MAC-46; VP1, VP2, VP4, VP5): a
/// part whose drawing would be cut wrong (an outline that crosses itself, a
/// hole outside the outline or over another hole), a lead-in that pierces off
/// the sheet, a lead-out or micro-joint lead that runs off it, a corner loop that runs off the sheet or into another part, and
/// a cut line that leaves the sheet or cuts into a part (a part moved onto it
/// after it was drawn).
pub fn stop_issues(parts: &[Part], sheet: &[Placed], spec: &SheetSpec, plan: &SheetPlan, cuts: &[CutLine]) -> Vec<crate::v44::Issue> {
    use crate::v44::*;
    let mut out = vec![];
    let mut seen = std::collections::BTreeSet::new();
    for pl in sheet {
        if !seen.insert(pl.part) {
            continue;
        }
        let Some(p) = parts.get(pl.part) else { continue };
        let probs = crate::drawing::cut_problems(p);
        if !probs.is_empty() {
            out.push(Issue { code: OWN_PART, text: format!("part '{}': {} (Verify Part; fix the drawing and import it again)", p.name, probs.join("; ")), at: None });
        }
        // BEV1: a bevel whose edge an edit took away isn't cut anywhere.
        if let Some(why) = bevel::lost_text(p) {
            out.push(Issue { code: OWN_PART, text: format!("part '{}': {why}", p.name), at: None });
        }
    }
    // BEV9, BEV10: bevels that can't be cut as they lie on the sheet.
    for (no, ci, why) in &plan.bevel_issues {
        let part = sheet.get(no - 1).and_then(|pl| parts.get(pl.part));
        let what = part.map_or_else(String::new, |p| bevel::contour_name(*ci, p.geometry().holes.len()));
        out.push(Issue { code: OWN_PART, text: format!("the bevel on {what} of '{}' (#{no}): {why}", part.map_or("?", |p| p.name.as_str())), at: None });
    }
    for (k, i, q) in crate::drawing::pierces_off_sheet(plan, spec.w, spec.h) {
        let name = sheet.get(i).and_then(|pl| parts.get(pl.part)).map_or("?", |p| p.name.as_str());
        out.push(Issue {
            code: ERR_OUT_OF_ZONE,
            text: format!("contour {k} of '{name}' pierces off the sheet at {:.2}, {:.2} (its lead-in is longer than the room to the edge; raise the sheet margin above the lead length, shorten the lead or move the part in)", q[0], q[1]),
            at: Some((q, q)),
        });
    }
    // VP2: a lead-out or a micro-joint's lead that still leaves the sheet.
    for (k, i, what, q) in crate::drawing::leads_off_sheet(plan, spec.w, spec.h) {
        let name = sheet.get(i).and_then(|pl| parts.get(pl.part)).map_or("?", |p| p.name.as_str());
        out.push(Issue {
            code: ERR_OUT_OF_ZONE,
            text: format!("the {what} of contour {k} of '{name}' runs off the sheet at {:.2}, {:.2} (raise the sheet margin above the lead length, shorten the lead or move the part in)", q[0], q[1]),
            at: Some((q, q)),
        });
    }
    // VP5: a corner loop that still runs off the sheet or into another part.
    for (k, i, q) in cnc::loops_astray(plan, spec.w, spec.h, crate::kerf::kerf_mm(spec) * 0.5) {
        let name = sheet.get(i).and_then(|pl| parts.get(pl.part)).map_or("?", |p| p.name.as_str());
        out.push(Issue { code: ERR_OVERLAPS, text: format!("contour {k} of '{name}' (#{}): the loop at the corner {:.2}, {:.2} runs off the sheet or into another part (make the loops smaller, switch them off for this part or move it)", i + 1, q[0], q[1]), at: Some((q, q)) });
    }
    // VP4: numbered as the sheet lists them (the number cut-line delete= takes).
    for (n, l) in cuts.iter().enumerate() {
        let what = format!("{} {}", if l.kind == CutKind::Remnant { "remnant line" } else { "cut line" }, n + 1);
        match cutoff::line_clash(parts, sheet, spec, &l.pts) {
            Some(cutoff::LineClash::OffSheet(q)) => out.push(Issue { code: ERR_OUT_OF_ZONE, text: format!("{what} runs off the sheet at {:.2}, {:.2} (delete it or draw it again on the sheet)", q[0], q[1]), at: Some((q, q)) }),
            Some(cutoff::LineClash::Part(i)) => {
                let name = sheet.get(i).and_then(|pl| parts.get(pl.part)).map_or("?", |p| p.name.as_str());
                out.push(Issue { code: ERR_OVERLAPS, text: format!("{what} cuts into part #{} '{name}' (a cut line keeps {:.2} mm, half the cut width, from the parts: move the part or the line)", i + 1, cutoff::line_clearance(spec)), at: None });
            }
            None => {}
        }
    }
    out
}

/// The refusal for an export (or program) that `stop_issues` stops.
pub fn stop_refusal(sheet_no: usize, issues: &[crate::v44::Issue]) -> String {
    let list: Vec<&str> = issues.iter().take(5).map(|i| i.text.as_str()).collect();
    let more = if issues.len() > 5 { format!(" (+{} more)", issues.len() - 5) } else { String::new() };
    format!("Export stopped: sheet {sheet_no} would be cut wrong — {}{more}.", list.join("; "))
}

/// Distance under which two parts count as touching (mm).
pub const TOUCH: f64 = 0.01;

/// Pairs of parts on a sheet that touch or overlap by their real contours
/// (QR6). Only possible after moving parts with collision checking off; the
/// CNC program would cut them through each other. A job nested with no part
/// gap is meant to have touching parts, so nothing is reported for it.
pub fn overlapping(parts: &[Part], sheet: &[Placed], spec: &SheetSpec) -> Vec<(usize, usize)> {
    let need = spec.gap.min(TOUCH);
    if need <= 0.0 {
        return vec![];
    }
    // The quick box test takes the stored footprint and the outline's own
    // box together, so a footprint an edit left behind can't hide a clash.
    let mut outlines = std::collections::BTreeMap::new();
    for p in sheet {
        outlines.entry(p.part).or_insert_with(|| parts[p.part].geometry().outline);
    }
    let boxes: Vec<[f64; 4]> = sheet.iter().map(|p| nest::real_box(&outlines[&p.part], p)).collect();
    let near = |a: &[f64; 4], b: &[f64; 4]| a[0] < b[2] + need && b[0] < a[2] + need && a[1] < b[3] + need && b[1] < a[3] + need;
    let mut out = vec![];
    for i in 0..sheet.len() {
        for j in i + 1..sheet.len() {
            if near(&boxes[i], &boxes[j]) && nest::clash_contours(parts, &sheet[i], &sheet[j], need, false) {
                out.push((i, j));
            }
        }
    }
    out
}

/// "sheet 2: #3 Bracket and #5 Plate overlap" when parts on sheet `k` (from 0)
/// touch or overlap (QR6).
pub fn sheet_overlap_note(parts: &[Part], k: usize, sheet: &[Placed], spec: &SheetSpec) -> Option<String> {
    let pairs = overlapping(parts, sheet, spec);
    let &(i, j) = pairs.first()?;
    let more = if pairs.len() > 1 { format!(" (+{} more pair(s))", pairs.len() - 1) } else { String::new() };
    Some(format!("sheet {}: #{} {} and #{} {} overlap{more}", k + 1, i + 1, parts[sheet[i].part].name, j + 1, parts[sheet[j].part].name))
}

/// One warning for every sheet with overlapping parts, or None when all are
/// clear (QR6).
pub fn overlap_warning(parts: &[Part], sheets: &[Vec<Placed>], spec_at: impl Fn(usize) -> SheetSpec) -> Option<String> {
    let lines: Vec<String> = sheets.iter().enumerate().filter_map(|(k, s)| sheet_overlap_note(parts, k, s, &spec_at(k))).collect();
    (!lines.is_empty()).then(|| format!("parts overlap and would be cut through each other — {}", lines.join("; ")))
}

/// What an export wrote.
pub struct Exported {
    pub dir: PathBuf,
    pub files: Vec<PathBuf>,
    pub warning: Option<String>,
}

/// EXP8: the file in a job's program folder that names the job whose
/// programs it holds (its full name, one line).
pub const JOB_MARKER: &str = "JOB-NAME.txt";

/// EXP8: why a job's program folder may not be this job's.
#[derive(Debug, PartialEq)]
pub enum FolderOwner {
    /// Its marker names another job (that job's name).
    Other(String),
    /// Its marker is there but can't be read (why).
    Unreadable(String),
}

/// EXP8: whose programs `dir` holds, when they may not be `job_name`'s. Two
/// names that differ only in spaces or punctuation ("Frame 1", "Frame_1")
/// share a folder and program names. A folder with no marker (written
/// before it), or an empty one, is taken to be this job's; a marker that is
/// there but can't be read (or isn't text) is not.
pub fn folder_owner(dir: &Path, job_name: &str) -> Option<FolderOwner> {
    let other = match std::fs::read(dir.join(JOB_MARKER)) {
        Ok(b) => match String::from_utf8(b) {
            Ok(t) => t,
            Err(_) => return Some(FolderOwner::Unreadable("it isn't plain text".into())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => return Some(FolderOwner::Unreadable(e.to_string())),
    };
    let other = other.trim();
    (!other.is_empty() && other.to_lowercase() != job_name.trim().to_lowercase()).then(|| FolderOwner::Other(other.to_string()))
}

/// File-name-safe job name.
pub fn safe_name(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect()
}

/// Programs an earlier export of this job wrote that this one didn't (`kept`:
/// a sheet that's gone, the other program format, or another extension,
/// EXP7) are removed, so nobody runs a sheet that no longer exists (EXP1).
fn remove_stale_programs(dir: &Path, job_name: &str, post: &crate::post::PostConfig, blm: Option<&crate::blm::BlmSettings>, kept: &[PathBuf]) -> std::io::Result<()> {
    let blm_job = blm.map_or(job_name, |b| b.job.as_str());
    // Names compared as Windows does: a program written over one named in
    // another case is the same file.
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
    let kept: Vec<_> = kept.iter().filter_map(|k| name(k)).collect();
    // One locked file doesn't keep the others: every one is tried.
    let mut first_error = None;
    let (found, unread) = overflow::job_programs(dir, job_name, post, blm_job);
    for f in found {
        if !name(&f).is_some_and(|n| kept.contains(&n)) {
            if let Err(e) = std::fs::remove_file(&f) {
                first_error.get_or_insert(e);
            }
        }
    }
    // A folder that couldn't be read to the end may still hold some.
    first_error.or(unread.map(|u| std::io::Error::other(format!("the folder couldn't be read: {u}")))).map_or(Ok(()), Err)
}

/// BL39: an export that stops takes the job's earlier programs with it, so they
/// can't be run by mistake; says which way that went.
fn remove_programs_note(dir: &Path, job_name: &str, post: &crate::post::PostConfig, blm: Option<&crate::blm::BlmSettings>) -> String {
    match remove_stale_programs(dir, job_name, post, blm, &[]) {
        Ok(()) => " No program of this job is left in that folder.".into(),
        Err(e) => format!(" Some of this job's earlier programs in {} couldn't be removed ({e}): delete them before anyone runs them.", dir.display()),
    }
}

/// BL39: every sheet's LC5 set (sheet k's marks from `marks_at`), each read
/// back against its plan; the first that wouldn't cut the plan is refused.
/// `keep`: give the sets back (export); a check only reads each one back.
#[allow(clippy::too_many_arguments)]
fn blm_sets<'m>(parts: &[Part], sheets: &[Vec<Placed>], formats: &[SheetFormat], plans: &[impl std::borrow::Borrow<SheetPlan>], job_spec: &SheetSpec, cuts: &[Vec<CutLine>], marks_at: impl Fn(usize) -> &'m [Vec<P>], b: &crate::blm::BlmSettings, keep: bool) -> Result<Vec<crate::blm::BlmSet>, String> {
    let mut sets = vec![];
    for (k, (s, pl)) in sheets.iter().zip(plans.iter().map(std::borrow::Borrow::<SheetPlan>::borrow)).enumerate() {
        let spec = &job_spec.for_format(&format_at(formats, job_spec, k));
        let c = cuts.get(k).map_or(&[][..], |v| v.as_slice());
        let m = marks_at(k);
        let layout = formats.get(k).map(|f| f.layout_in(s)).unwrap_or_default();
        let set = crate::blm::sheet_set(k + 1, parts, s, spec, pl, c, m, &layout, b, nest::runs_at(formats, k));
        let issues = readback::check_set(&set, parts, s, pl, c, m);
        if !issues.is_empty() {
            return Err(readback::refusal(k + 1, &issues));
        }
        if keep {
            sets.push(set);
        }
    }
    Ok(sets)
}

fn export_parts_csv(parts: &[Part], sheets: &[Vec<Placed>], formats: &[SheetFormat]) -> String {
    let mut csv = String::from("reference,shape,width_mm,height_mm,quantity,nested\n");
    for (i, p) in parts.iter().enumerate() {
        csv.push_str(&format!("{},{},{:.1},{:.1},{},{}\n", p.name.replace(',', " "), p.shape.label(), p.w, p.h, p.qty, nest::placed_on(sheets, formats, i)));
    }
    csv
}

/// Write every sheet's machine program (G-code, or BLM LC5 sets) and the CSV
/// parts report into `base\<job>`.
#[allow(clippy::too_many_arguments)]
pub fn export(base: &Path, job_name: &str, parts: &[Part], sheets: &[Vec<Placed>], formats: &[SheetFormat], plans: &[impl std::borrow::Borrow<SheetPlan>], job_spec: &SheetSpec, cuts: &[Vec<CutLine>], marks: &[Vec<Vec<crate::nest::P>>], post: &crate::post::PostConfig, blm: Option<&crate::blm::BlmSettings>, bridge: f64, stock: &crate::stock::StockSettings) -> Result<Exported, String> {
    // EXP2: a post file that can't be read stops the export; the job's
    // earlier programs stay, as they were written with it.
    if let Some(why) = post.refusal() {
        return Err(why);
    }
    let dir = base.join(safe_name(job_name));
    // EXP8: another job's programs under the same names are neither
    // overwritten nor removed; nor are those of a folder whose marker can't
    // be read.
    match folder_owner(&dir, job_name) {
        Some(FolderOwner::Other(other)) => {
            return Err(format!(
                "Export stopped: {} holds the programs of job '{other}', which are named the same as this job's ({}). Nothing was written or removed: rename this job, or export it to another folder.",
                dir.display(),
                post.file_name(job_name, 1)
            ))
        }
        Some(FolderOwner::Unreadable(why)) => {
            return Err(format!(
                "Export stopped: {} couldn't be read ({why}), so whose programs are in {} isn't known. Nothing was written or removed: check the folder, and delete {JOB_MARKER} there only if the programs in it are this job's.",
                dir.join(JOB_MARKER).display(),
                dir.display()
            ))
        }
        None => {}
    }
    // JS9: an empty sheet the programmer added has nothing to cut.
    if !(0..sheets.len()).any(|k| has_work(sheets, cuts, k)) {
        // The job's earlier programs would still be there to run.
        let _ = remove_stale_programs(&dir, job_name, post, blm, &[]);
        return Err("Nothing to export — nest first.".into());
    }
    // JOB-41, MAC-46, VP4: a part drawn so it would be cut wrong, a lead-in
    // that pierces off the sheet, or a cut line off the sheet or into a part
    // stops the export before anything is written.
    for (k, (s, pl)) in sheets.iter().zip(plans.iter().map(std::borrow::Borrow::<SheetPlan>::borrow)).enumerate() {
        let spec = &job_spec.for_format(&format_at(formats, job_spec, k));
        let issues = stop_issues(parts, s, spec, pl, cuts.get(k).map_or(&[][..], |v| v.as_slice()));
        if !issues.is_empty() {
            return Err(format!("{}{}", stop_refusal(k + 1, &issues), remove_programs_note(&dir, job_name, post, blm)));
        }
    }
    // BEV3: only an OMAX file can say a tilt.
    if !post.omax && plans.iter().any(|p| std::borrow::Borrow::<SheetPlan>::borrow(p).contours.iter().any(|c| c.tilt.is_some())) {
        return Err(format!("Export stopped: the job has beveled parts, and this machine's programs can't tilt a head. Pick the waterjet that tilts, or take the bevels off.{}", remove_programs_note(&dir, job_name, post, blm)));
    }
    // BL39: every LC5 set is read back before anything is written; a set that
    // wouldn't cut the plan stops the whole export, and the job's earlier
    // programs go too, so they can't be run by mistake.
    let sets = match blm.filter(|b| b.on) {
        Some(b) => blm_sets(parts, sheets, formats, plans, job_spec, cuts, |k| marks.get(k).map_or(&[][..], |v| v.as_slice()), b, true).map_err(|e| format!("{e}{}", remove_programs_note(&dir, job_name, post, blm)))?,
        None => vec![],
    };
    // OM1, OM3: an OMAX file is checked the same way before anything is written.
    if post.omax {
        for (k, (s, pl)) in sheets.iter().zip(plans.iter().map(std::borrow::Borrow::<SheetPlan>::borrow)).enumerate() {
            let spec = &job_spec.for_format(&format_at(formats, job_spec, k));
            let c = cuts.get(k).map_or(&[][..], |v| v.as_slice());
            if let Some(why) = omax_refusal(k + 1, s, spec, pl, c, marks.get(k).map_or(&[][..], |v| v.as_slice()), bridge) {
                return Err(format!("{why}{}", remove_programs_note(&dir, job_name, post, blm)));
            }
        }
    }
    // BV59, BV60: a ByStar Fiber laser's sheets go into its .bvc files, read
    // back before anything is written; a sheet the writer can't write yet,
    // or a file that doesn't read back as planned, stops the export.
    let bystar = match post.bystar.as_deref() {
        Some(bp) => bystar_files(job_name, parts, sheets, formats, plans, job_spec, cuts, marks, bp, blm, stock).map_err(|e| format!("{e}{}", remove_programs_note(&dir, job_name, post, blm)))?,
        None => None,
    };
    let mut files = vec![];
    let mut warning = None;
    let res = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(JOB_MARKER), format!("{job_name}\r\n"))?;
        if let Some(g) = &bystar {
            files.extend(write_bystar(&dir, g)?);
        }
        for (k, (s, pl)) in sheets.iter().zip(plans.iter().map(std::borrow::Borrow::<SheetPlan>::borrow)).enumerate() {
            // JS9: no program for a sheet with nothing to cut; the others keep
            // their numbers. A ByStar Fiber laser's are in its .bvc files.
            if !has_work(sheets, cuts, k) || post.bystar.is_some() {
                continue;
            }
            let spec = &job_spec.for_format(&format_at(formats, job_spec, k));
            let c = cuts.get(k).map_or(&[][..], |v| v.as_slice());
            if let Some(set) = sets.get(k) {
                // The LC5 reads BLM's SPF set (zipped) and its XML job sheet.
                crate::blm::write_sheet(&dir, set)?;
                files.push(dir.join(format!("{}.zip", set.nest)));
                files.push(dir.join(format!("{}.XML", set.nest)));
                if set.warning.is_some() {
                    warning = set.warning.clone();
                }
                continue;
            }
            let f = dir.join(post.file_name(job_name, k + 1));
            std::fs::write(&f, program(k + 1, parts, s, spec, pl, c, marks.get(k).map_or(&[][..], |v| v.as_slice()), post, bridge, nest::runs_at(formats, k)))?;
            files.push(f);
        }
        remove_stale_programs(&dir, job_name, post, blm, &files)?;
        let csv = export_parts_csv(parts, sheets, formats);
        let f = dir.join("parts.csv");
        std::fs::write(&f, csv)?;
        files.push(f);
        Ok(())
    })();
    // A write that fails partway must not leave a mix of new and old files.
    res.map_err(|e| format!("Export failed: {e}.{}", remove_programs_note(&dir, job_name, post, blm)))?;
    // QR6: warn (the programs are still written) when parts overlap.
    if let Some(o) = overlap_warning(parts, sheets, |k| job_spec.for_format(&format_at(formats, job_spec, k))) {
        warning = Some(match warning {
            Some(w) => format!("{o}; and {w}"),
            None => o,
        });
    }
    Ok(Exported { dir, files, warning })
}

/// One ByStar Fiber laser's files for a job (BV59): the `.bvc` files with
/// their bytes as read back, and the loose files beside them (BV21, BV22).
pub struct BystarGroup {
    pub bvcs: Vec<(String, Vec<u8>)>,
    pub loose: Vec<(String, Vec<u8>)>,
    /// Each nest's program name and cut program text.
    pub programs: Vec<(String, String)>,
}

/// BV59, BV60: the `.bvc` files of a job's sheets with something to cut
/// (JS9) on a ByStar Fiber laser (`post`), read back and compared with the
/// plan. None when no sheet has anything to cut; Err = the refusal.
#[allow(clippy::too_many_arguments)]
pub fn bystar_files(job_name: &str, parts: &[Part], sheets: &[Vec<Placed>], formats: &[SheetFormat], plans: &[impl std::borrow::Borrow<SheetPlan>], job_spec: &SheetSpec, cuts: &[Vec<CutLine>], marks: &[Vec<Vec<crate::nest::P>>], post: &crate::bystar::Post, blm: Option<&crate::blm::BlmSettings>, stock: &crate::stock::StockSettings) -> Result<Option<BystarGroup>, String> {
    let ks: Vec<usize> = (0..sheets.len()).filter(|&k| has_work(sheets, cuts, k)).collect();
    if ks.is_empty() {
        return Ok(None);
    }
    let cut = |k: usize| cuts.get(k).map_or(&[][..], |v| v.as_slice());
    let specs: Vec<SheetSpec> = ks.iter().map(|&k| job_spec.for_format(&format_at(formats, job_spec, k))).collect();
    let kept: Vec<Vec<crate::stock::Outline>> = ks.iter().map(|&k| stored_remnants(parts, &sheets[k], &format_at(formats, job_spec, k), cut(k), job_spec, post, stock)).collect();
    let ins: Vec<crate::bystar::SheetIn> = ks
        .iter()
        .zip(&specs)
        .zip(&kept)
        .map(|((&k, spec), r)| crate::bystar::SheetIn { parts, sheet: &sheets[k], spec, plan: plans[k].borrow(), cuts: cut(k), remnants: r, runs: nest::runs_at(formats, k), marks: marks.get(k).map_or(&[][..], |v| v.as_slice()) })
        .collect();
    bystar_group(job_name, job_spec, ks, &ins, post, blm).map(Some)
}

/// BV71: the remnants a sheet would store (as `stock-book status` lists them,
/// RE1, ST12), for a full job file (X008); none when X008 is off.
fn stored_remnants(parts: &[Part], sheet: &[Placed], f: &SheetFormat, cuts: &[CutLine], job_spec: &SheetSpec, post: &crate::bystar::Post, stock: &crate::stock::StockSettings) -> Vec<crate::stock::Outline> {
    if !post.on("X008") {
        return vec![];
    }
    let has_line = cuts.iter().any(|l| l.kind == CutKind::Remnant);
    if !has_line && !stock.keep_completed {
        return vec![];
    }
    crate::remnant::sheet_remnants(parts, sheet, f, cuts, crate::kerf::kerf_mm(job_spec), stock.min_remnant_m2, stock.keep_completed && !has_line)
}

/// BV59, BV60: a ByStar Fiber laser's files for sheets `ks` (`ins`), read
/// back and compared with the plan. Err = the refusal.
fn bystar_group(job_name: &str, job_spec: &SheetSpec, ks: Vec<usize>, ins: &[crate::bystar::SheetIn], post: &crate::bystar::Post, blm: Option<&crate::blm::BlmSettings>) -> Result<BystarGroup, String> {
    let parts = ins.first().map_or(&[][..], |s| s.parts);
    if let Some(e) = &post.file_error {
        return Err(format!("The ByStar Fiber laser's post file can't be read ({e}), so nothing was exported. Pick it again in Settings → Machines, or clear it to use the post's built-in defaults."));
    }
    for (&k, s) in ks.iter().zip(ins) {
        let issues = crate::bystar::unsupported(s, post);
        if !issues.is_empty() {
            return Err(format!("Sheet {} can't be written for the ByStar Fiber laser yet, so nothing was exported: {}.", k + 1, issues.join("; ")));
        }
    }
    let job = crate::bystar::JobText {
        name: job_name.to_string(),
        material: blm.map_or_else(|| material::name_or(job_spec.material, ""), |b| b.mat_name.clone()),
        thickness: job_spec.thickness,
        gas: blm.map_or(String::new(), |b| b.gas_name.clone()),
        guid: crate::bystar::new_guid(),
    };
    let nos: Vec<usize> = ks.iter().map(|k| k + 1).collect();
    let w = crate::bystar::write(&job, ins, &nos, post);
    let bvcs: Vec<(String, Vec<u8>, Vec<usize>)> = w.bvcs.iter().map(|f| (f.file.clone(), crate::blm::zip(&f.entries), f.nests.clone())).collect();
    let nests: Vec<(String, Vec<usize>)> = w.nests.iter().map(|n| (n.name.clone(), n.sheets.clone())).collect();
    let back: Vec<readback::BystarSheet> = ks.iter().zip(ins).map(|(&k, s)| readback::BystarSheet { sheet_no: k + 1, parts, sheet: s.sheet, spec: s.spec, plan: s.plan, cuts: s.cuts, remnants: s.remnants, runs: s.runs }).collect();
    let issues = readback::check_bvc(&bvcs, &nests, &back, job_spec.thickness, post);
    if !issues.is_empty() {
        return Err(readback::bystar_refusal(&issues));
    }
    let programs = w.nests.iter().map(|n| (n.name.clone(), n.ccp.text.clone())).collect();
    Ok(BystarGroup { bvcs: bvcs.into_iter().map(|b| (b.0, b.1)).collect(), loose: w.loose, programs })
}

/// BV59: the cut program of sheet `k` (from 0) on a ByStar Fiber laser
/// (`post`), as the CNC pane and agents' `program` show it: read back
/// first, as an export does. Err = why it wouldn't be written.
#[allow(clippy::too_many_arguments)]
pub fn bystar_program(job_name: &str, k: usize, parts: &[Part], sheet: &[Placed], spec: &SheetSpec, plan: &SheetPlan, cuts: &[CutLine], f: &SheetFormat, marks: &[Vec<crate::nest::P>], runs: usize, post: &crate::bystar::Post, blm: Option<&crate::blm::BlmSettings>, stock: &crate::stock::StockSettings) -> Result<String, String> {
    let kept = stored_remnants(parts, sheet, f, cuts, spec, post, stock);
    let ins = [crate::bystar::SheetIn { parts, sheet, spec, plan, cuts, remnants: &kept, runs, marks }];
    let g = bystar_group(job_name, spec, vec![k], &ins, post, blm)?;
    Ok(g.programs.first().map(|p| p.1.clone()).unwrap_or_default())
}

/// BV59: sheet `sheet_no`'s ByStar Fiber cut program as the program panel
/// shows it, or why it wouldn't be written: checked on the sheet's format
/// `f` with the stock settings, as the export checks it (X008's remnants).
#[allow(clippy::too_many_arguments)]
pub fn bystar_sheet_text(job_name: &str, sheet_no: usize, parts: &[Part], sheet: &[Placed], spec: &SheetSpec, plan: &SheetPlan, cuts: &[CutLine], f: &SheetFormat, marks: &[Vec<crate::nest::P>], runs: usize, post: &crate::post::PostConfig, stock: &crate::stock::StockSettings) -> String {
    let Some(bp) = post.bystar.as_deref() else { return String::new() };
    bystar_program(job_name, sheet_no - 1, parts, sheet, spec, plan, cuts, f, marks, runs, bp, None, stock).unwrap_or_else(|e| format!("<!-- NO PROGRAM: {} -->", e.replace("--", "-")))
}

/// Write one ByStar Fiber laser's files into `dir` (BV21, BV22): the loose
/// files, then the `.bvc` files; the paths written.
fn write_bystar(dir: &Path, g: &BystarGroup) -> std::io::Result<Vec<PathBuf>> {
    let mut out = vec![];
    for (n, text) in &g.loose {
        let f = dir.join(n);
        std::fs::write(&f, text)?;
        out.push(f);
    }
    for (n, bytes) in &g.bvcs {
        let f = dir.join(n);
        std::fs::write(&f, bytes)?;
        out.push(f);
    }
    Ok(out)
}

/// Drop the empty sheets (and their formats, cut lines and hand cuts), except
/// `keep` and the sheets the programmer added (JS9: they stay while empty).
/// Formats are filled in first (the job's sheet size) so they stay in step
/// with the sheets.
pub fn drop_empty_sheets(sheets: &mut Vec<Vec<Placed>>, formats: &mut Vec<SheetFormat>, spec: &SheetSpec, cuts: &mut Vec<Vec<CutLine>>, manual: &mut Vec<Vec<ManualCut>>, keep: Option<usize>) -> bool {
    let own = |k: usize| formats.get(k).is_some_and(|f| f.own);
    let mask: Vec<bool> = sheets.iter().enumerate().map(|(k, s)| !s.is_empty() || Some(k) == keep || own(k)).collect();
    if mask.iter().all(|m| *m) {
        return false;
    }
    fn filt<T>(v: &mut Vec<T>, mask: &[bool]) {
        let mut k = 0;
        v.retain(|_| {
            let ok = mask.get(k).copied().unwrap_or(true);
            k += 1;
            ok
        });
    }
    formats.resize(sheets.len(), SheetFormat::rect(spec.w, spec.h));
    filt(formats, &mask);
    filt(sheets, &mask);
    filt(cuts, &mask);
    filt(manual, &mask);
    true
}

/// Take sheet `k` out with its format, cut lines and hand cuts (its parts
/// are no longer nested).
pub fn remove_sheet_at(sheets: &mut Vec<Vec<Placed>>, formats: &mut Vec<SheetFormat>, cuts: &mut Vec<Vec<CutLine>>, manual: &mut Vec<Vec<ManualCut>>, k: usize) {
    fn rm<T>(v: &mut Vec<T>, k: usize) {
        if k < v.len() {
            v.remove(k);
        }
    }
    rm(sheets, k);
    rm(formats, k);
    rm(cuts, k);
    rm(manual, k);
}

/// Take every part off sheet `k` (JS9), with its cut lines and hand-picked
/// cut order: they are no longer nested, and Nest all nests them again. A
/// sheet added by hand stays, empty, for Nest all to fill first; any other
/// sheet goes. Returns how many parts came off (each as often as the sheet
/// is cut, SR1) and whether the sheet stayed.
pub fn take_parts_off(sheets: &mut Vec<Vec<Placed>>, formats: &mut Vec<SheetFormat>, cuts: &mut Vec<Vec<CutLine>>, manual: &mut Vec<Vec<ManualCut>>, spec: &SheetSpec, k: usize) -> (usize, bool) {
    if k >= sheets.len() {
        return (0, false);
    }
    formats.resize(sheets.len(), SheetFormat::rect(spec.w, spec.h));
    let n = sheets[k].len() * formats[k].runs();
    if formats[k].own {
        sheets[k].clear();
        if let Some(c) = cuts.get_mut(k) {
            c.clear();
        }
        if let Some(m) = manual.get_mut(k) {
            m.clear();
        }
        (n, true)
    } else {
        remove_sheet_at(sheets, formats, cuts, manual, k);
        (n, false)
    }
}

// ---------------------------------------------------------------------------
// The job file as the engine's job.
// ---------------------------------------------------------------------------

impl JobFile {
    pub fn new_job(name: &str, spec: SheetSpec) -> JobFile {
        JobFile { program_version: None, format: jobfile::FORMAT.into(), version: jobfile::VERSION, name: name.into(), week: String::new(), parts: vec![], spec, sheets: vec![], formats: vec![], held: Default::default(), cut_lines: vec![], method: String::new(), manual_cuts: vec![], stale: false, booked: false, erp: None, saved: None, library: None, library_parts: Default::default(), repeats: Default::default(), material_name: String::new(), review: None, tube_parts: vec![], bar_plan: None, zoned: None }
    }

    pub fn plans(&self) -> Vec<SheetPlan> {
        plans(&self.parts, &self.sheets, &self.formats, &self.spec, &self.manual_cuts)
    }

    /// Sheet `k`'s cutting plan alone (`plans()[k]`, without planning the
    /// other sheets).
    pub fn plan_of(&self, k: usize) -> SheetPlan {
        plan_at(&self.parts, &self.sheets, &self.formats, &self.spec, &self.manual_cuts, k)
    }

    /// How many times sheet `k` is cut (SR1).
    pub fn runs(&self, k: usize) -> usize {
        nest::runs_at(&self.formats, k)
    }

    /// Sheet `k`'s format (size, remnant outline, stock reference).
    pub fn format(&self, k: usize) -> SheetFormat {
        format_at(&self.formats, &self.spec, k)
    }

    /// The job's settings with sheet `k`'s own size.
    pub fn spec_at(&self, k: usize) -> SheetSpec {
        self.spec.for_format(&self.format(k))
    }

    /// Is a part inside sheet `k` (its margin, a remnant's real shape)?
    pub fn fits(&self, k: usize, c: &Placed) -> bool {
        part_fits_format(&self.parts, &self.spec, &self.format(k), c)
    }

    /// One format per sheet (older files have none: the job's sheet size).
    pub fn normalise_formats(&mut self) {
        self.formats.resize(self.sheets.len(), SheetFormat::rect(self.spec.w, self.spec.h));
    }

    /// Add an empty sheet of this format; returns its index.
    pub fn push_sheet(&mut self, f: SheetFormat) -> usize {
        self.normalise_formats();
        self.sheets.push(vec![]);
        self.formats.push(f);
        self.sheets.len() - 1
    }

    /// Take sheet `k` out (its parts are no longer nested).
    pub fn remove_sheet(&mut self, k: usize) {
        self.normalise_formats();
        remove_sheet_at(&mut self.sheets, &mut self.formats, &mut self.cut_lines, &mut self.manual_cuts, k);
    }

    /// Take every part off sheet `k` (JS9); see `take_parts_off`.
    pub fn take_parts_off(&mut self, k: usize) -> (usize, bool) {
        let spec = self.spec.clone();
        take_parts_off(&mut self.sheets, &mut self.formats, &mut self.cut_lines, &mut self.manual_cuts, &spec, k)
    }

    /// The job's sheets as the stock's remnant generation sees them.
    pub fn stock_sheets(&self) -> stockflow::JobSheets<'_> {
        stockflow::JobSheets { name: &self.name, parts: &self.parts, spec: &self.spec, sheets: &self.sheets, cut_lines: &self.cut_lines, material_name: material::program_name_or_name(self.spec.material), read_name: self.material_name.clone() }
    }

    /// Bring the stock in step with the job (what the window does on save):
    /// store new remnants (remaking those of sheets whose remnant lines
    /// changed, ST12), take/give back sheets. `force_lines`: store the remnant
    /// lines' remnants even when the save option is off.
    pub fn book_stock(&mut self, ctx: &Ctx, force_lines: bool) -> String {
        self.book_stock_named(ctx, force_lines, None)
    }

    /// `book_stock` with the new remnants' references given for (sheet, piece)
    /// (the window's Prompt for references, UI14).
    pub fn book_stock_named(&mut self, ctx: &Ctx, force_lines: bool, names: Option<&BTreeMap<(usize, usize), String>>) -> String {
        let note = self.stock_on_save(ctx, force_lines, names);
        self.booked = true;
        note
    }

    /// Book the job against the stock as the window's save does
    /// (`stockflow::on_save`): the sheets its nestings use taken, the ones it
    /// no longer holds given back, its remnants stored (when the stock
    /// settings store them on save) under their automatic names, or the
    /// ones in `names`. Leaves `booked` as it is. Returns the notes.
    pub fn stock_on_save(&mut self, ctx: &Ctx, force_lines: bool, names: Option<&BTreeMap<(usize, usize), String>>) -> String {
        self.normalise_formats();
        let (mut formats, mut held) = (std::mem::take(&mut self.formats), std::mem::take(&mut self.held));
        let note = stockflow::on_save(&ctx.library_at(), &self.stock_sheets(), &mut formats, &mut held, &ctx.cfg.stock, force_lines, names);
        (self.formats, self.held) = (formats, held);
        note
    }

    pub fn cuts(&self, k: usize) -> &[CutLine] {
        self.cut_lines.get(k).map_or(&[][..], |v| v.as_slice())
    }

    pub fn cuts_mut(&mut self, k: usize) -> &mut Vec<CutLine> {
        self.cut_lines.resize(self.cut_lines.len().max(k + 1), vec![]);
        &mut self.cut_lines[k]
    }

    pub fn manual_mut(&mut self, k: usize) -> &mut Vec<ManualCut> {
        self.manual_cuts.resize(self.manual_cuts.len().max(k + 1), vec![]);
        &mut self.manual_cuts[k]
    }

    /// Remove the empty sheets (with their cut lines and hand cuts).
    pub fn tidy(&mut self) {
        drop_empty_sheets(&mut self.sheets, &mut self.formats, &self.spec, &mut self.cut_lines, &mut self.manual_cuts, None);
    }

    /// Take out the sheets that had parts (`had_parts`, before the change)
    /// and are empty now; a sheet left empty on purpose (one added to fill
    /// by hand) stays (NST-5), and so does every sheet the programmer added
    /// (JS9). Says which went, or "".
    pub fn drop_emptied(&mut self, had_parts: &[bool]) -> String {
        self.normalise_formats();
        let gone: Vec<usize> = (0..self.sheets.len()).filter(|&k| self.sheets[k].is_empty() && had_parts.get(k).copied().unwrap_or(false) && !self.formats[k].own).collect();
        for &k in gone.iter().rev() {
            self.remove_sheet(k);
        }
        sheets_gone_note(&gone)
    }

    /// Which sheets hold parts now, for `drop_emptied`.
    pub fn sheets_with_parts(&self) -> Vec<bool> {
        self.sheets.iter().map(|s| !s.is_empty()).collect()
    }

    /// A placement changed: the sheet's hand-picked cut order no longer fits it.
    pub fn sheet_changed(&mut self, k: usize) {
        if let Some(m) = self.manual_cuts.get_mut(k) {
            m.clear();
        }
    }

    pub fn clear_nestings(&mut self) {
        self.sheets.clear();
        self.formats.clear();
        self.cut_lines.clear();
        self.manual_cuts.clear();
        self.method.clear();
    }
}

/// A new job's sheet with the part gap and edge margin from Settings →
/// Nesting (HM12) and the active machine's gas (GS12). It keeps the size it
/// was made from, but Nest all starts with any size in stock: a size picked
/// for another job isn't picked for this one (ST18), and starts with no sheet
/// list of its own (JS1). Every way a job is made
/// starts from it: New job, the agents' `new`, the XML import, a job opened
/// from programs, the ERP link (`with_prefs_for`).
pub fn with_prefs(spec: &SheetSpec, cfg: &AppSettings) -> SheetSpec {
    with_prefs_for(spec, cfg, &cfg.machine())
}

/// `with_prefs` for a job made for machine `m`, which becomes the active one
/// once the job is made: the ERP link's work runs on the machine its step is
/// scheduled on (F21), and the job starts with that machine's gas (GS12).
pub fn with_prefs_for(spec: &SheetSpec, cfg: &AppSettings, m: &settings::Machine) -> SheetSpec {
    // JS1: the sheets listed for one job aren't another's. The gas a new job
    // starts with (GS12): that of the machine `m` it's made for (Settings →
    // Machines) when its saved number and name are one of the list's pairs;
    // otherwise none of its own, so the job is cut with the machine's as
    // saved (GS11; our choice, FEATURES MAC-69).
    SheetSpec { gap: cfg.nesting.part_gap, margin: cfg.nesting.edge_margin, gas: m.gas(), pick: crate::nest::SheetPick::Stock, sheet_list: vec![], ..spec.clone() }
}

/// The default sheet of a new job: 2000 × 1000 mm, 3 mm mild steel, level 3.
pub fn default_spec() -> SheetSpec {
    SheetSpec { w: 2000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] }
}

#[cfg(test)]
mod tests;
