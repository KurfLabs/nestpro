//! TU42–44. Study a native design with a selected LT8 target. No source
//! part geometry or stored program is an input. The nominal geometry,
//! generated CAM and paired BPF comparison have separate review formats.

use super::{
    bars,
    tube::{self, TubePart},
    tubebench,
    tubeplan::{self, Plan, Target},
    tubeprogram,
};
use crate::{
    formats::mec::latin1,
    lt8::{self, Machine},
    lt8calc,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

mod bore;
pub mod preset;
pub mod layout;
pub(super) mod circular;
mod ends;
mod turn;
pub(in crate::engine) mod shoulders;
pub use shoulders::{Return as ShoulderReturn, returns as shoulder_returns};
pub mod exchange;
mod front;
mod guides;
mod lead;
pub use lead::entry_preview;
mod linear;
mod openings;
pub mod pitch;
pub mod rectangles;
pub mod wrapped;
pub(in crate::engine) mod slot_projection;
mod slot;
pub mod ordering;
mod paths;
pub(crate) use paths::drawing_section;
pub(in crate::engine) mod spline;
mod technology;
pub mod target;
mod travel;
pub mod transfers;
pub use technology::{Choices, MarkGas, Technology};
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(in crate::engine) use tests::{chamfered_angle, measured_halfway_example, round_chord_example};
mod windows;

/// TU757. An optional end reading can come from a denser guide
/// than this drawing needs. Keep only one we can place uniquely.
pub(super) fn check_chamfer_guides(p: &TubePart, right: bool) -> Result<(), String> {
    if let Some(mut survey) = tube::readings::Survey::for_end(p, right)? {
        let g = ends::open(p, right)?;
        for f in &g.faces {
            survey.chamfer_chord(f)?;
        }
        survey.result()?;
    }
    Ok(())
}

// TU936. A round trip can hide two reflections. Keep both conversions
// closed until each direction passes an independent handedness check.
pub const COPY_HOLD: Option<&str> = Some("Editable BPF import is disabled because it can mirror the part. Review the saved program or import the original STEP solid.");
pub const STUDY_HOLD: Option<&str> = Some("New LT8 paths are disabled because they can mirror the part. Use the native tube review or inspect a saved BPF.");

pub fn conversion_hold(operation: &str) -> Option<&'static str> {
    match operation {
        "tube-import-bpf" => COPY_HOLD,
        "tube-lt8" => STUDY_HOLD,
        _ => None,
    }
}

pub const WARNING: &str = "Estimated CAM for offline review only. No reference comparison, process qualification, path offset or chuck collision check. Do not load on a machine.";
const DATE: &str = "01/01/2000 00:00:00";

/// A reference outline when the section has a native drawing.
pub(super) fn section(original: &super::tubecam::TubeCam) -> Result<tube::Section, String> {
    use tube::Shape;
    if original.second_wall != 0. {
        return Err(
            "A second wall thickness needs its own stock profile. Use a single-wall drawing for a native redraw."
                .into(),
        );
    }
    let shape = match original.section {
        1 => Shape::Round,
        2 => Shape::Square,
        3 => Shape::Rectangular,
        4 => Shape::FlatOval,
        9 => Shape::Angle,
        10 => Shape::Channel,
        11 => Shape::CChannel,
        67 => Shape::AngleMirrored,
        68 => Shape::CChannelMirrored,
        other => return Err(format!("Section {other} has no native LT8 drawing yet.")),
    };
    tube::Section::with_radii(
        shape,
        original.dim_x,
        Some(original.dim_y),
        original.wall,
        (!shape.fixed_radius()).then_some(original.corner_r),
        shape.is_open().then_some(original.corner_r2),
        shape.is_open().then_some(original.corner_r1),
    )
}

/// TU45. Reconstruct a blank independently for the three stock outputs.
/// Preserve drawing identification for a full text comparison, but
/// never import paths, envelope samples, machining options or tolerances.
pub(super) fn redraw(original: &super::tubecam::TubeCam) -> Result<super::tubecam::TubeCam, String> {
    let section = section(original)?;
    let mut blank = paths::stock(&section, original.length, &original.machine_version, &original.material)?;
    blank.cad_inch = original.cad_inch;
    blank.path_doc.clone_from(&original.path_doc);
    blank.guid_doc.clone_from(&original.guid_doc);
    blank.guid_cam.clone_from(&original.guid_cam);
    Ok(blank)
}

#[derive(Clone)]
pub struct Profile {
    machine: Machine,
    slot: Option<u32>,
    pub software: String,
    digest: String,
    pub grades: Vec<String>,
    pub choices: Choices,
    pub tools: lt8::ToolTables,
    pub down_before: String,
    /// TU277. Validate optional forward records for each distinct program.
    pub check_cam: bool,
    // TU596. Keep only the selected target's original bytes, never
    // a paired job or its outputs. No settings leave the study.
    settings: std::sync::Arc<[u8]>,
    pub check_package: bool,
}

impl Profile {
    fn grade(&self, grade: &str) -> Result<&str, String> {
        let grade = self.grades.iter()
            .find(|s| s.eq_ignore_ascii_case(grade.trim()))
            .filter(|s| !s.is_empty() && !s.contains(['"', '\r', '\n']))
            .ok_or_else(|| format!("Choose the LT8 material code for this stock from {}.", self.grades.join(", ")))?;
        Ok(grade)
    }

    /// TU804. Pin the selected profile and the requested process independently.
    pub fn review_target(&self, grade: &str) -> Result<super::programstatus::Lt8, String> {
        Ok(super::programstatus::Lt8 {
            settings_sha256: self.digest.clone(),
            software: self.software.clone(),
            machine: self.slot,
            grade: self.grade(grade)?.to_owned(),
            choices_sha256: super::programstatus::digest(&(self.choices, travel::Requests::parse(&self.down_before)?))?,
        })
    }

    pub fn check_travel(&self) -> Result<(), String> {
        travel::Requests::parse(&self.down_before).map(|_| ())
    }

    pub fn read(path: &Path, slot: Option<u32>) -> Result<Self, String> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
        if !matches!(ext.as_str(), "ini" | "bpf") {
            return Err("Choose LT8 machine settings (.ini) or a part containing them (.bpf).".into());
        }
        let bytes = std::fs::read(path).map_err(|e| format!("Cannot open the LT8 settings. {e}"))?;
        let (slot, version, ini) = if ext == "ini" {
            if slot.is_some() {
                return Err("A machine slot applies only to a BPF. Leave machine out for an INI.".into());
            }
            (None, "02.01.00".to_owned(), bytes)
        } else {
            return Self::from_part(&bytes, slot);
        };
        Self::from_settings(slot, version, ini)
    }

    pub(super) fn from_part(bytes: &[u8], slot: Option<u32>) -> Result<Self, String> {
        let (number, version, ini) = tubebench::profile_data(bytes, slot)?;
        Self::from_settings(Some(number), version, ini)
    }

    fn from_settings(slot: Option<u32>, version: String, ini: Vec<u8>) -> Result<Self, String> {
        let digest = Sha256::digest(&ini).iter().map(|b| format!("{b:02x}")).collect();
        let text = std::str::from_utf8(&ini).map(str::to_owned).unwrap_or_else(|_| latin1(&ini));
        let machine = Machine::for_review(&text)?;
        let grades = machine.materials()?;
        if grades.is_empty() {
            return Err("No materials are enabled for this LT8 target.".into());
        }
        Ok(Self {
            tools: machine.study_tools()?,
            machine,
            slot,
            software: version,
            digest,
            grades,
            choices: Choices::default(),
            down_before: String::new(),
            check_cam: false,
            settings: ini.into(),
            check_package: false,
        })
    }
}

#[derive(Serialize)]
pub struct Review {
    #[serde(skip)]
    pub(super) receipt: super::programstatus::Receipt,
    pub format: &'static str,
    pub warning: &'static str,
    pub assumptions: &'static [&'static str],
    pub job: String,
    pub machine: Option<u32>,
    pub software: String,
    pub settings_sha256: String,
    pub technology: Technology,
    pub grade: String,
    pub material: String,
    pub section: tube::Section,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_check: Option<tube::head::Report>,
    pub bar: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_sha256: Option<String>,
    pub stock_length: Option<f64>,
    pub leftover: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stock_ref: Option<String>,
    /// TU343. Drawing requirement only. No search cycle is inferred.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weld_position: Option<String>,
    pub settings: Option<bars::Settings>,
    pub placements: Vec<Placement>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bar_check: Option<layout::Check>,
    pub programs: Vec<Design>,
    pub motion: lt8::motion::Programs,
    pub setup: lt8::setup::Programs,
    pub straight_trim: String,
    /// TU255. All pieces on the same stock share this one program.
    pub trim_trace: Vec<lt8::trace::Cut>,
    pub support_table: String,
    pub weld_pre_clean: Option<String>,
}

#[derive(Serialize)]
pub struct Placement {
    pub part: usize,
    pub reversed: bool,
    pub program: usize,
    pub start: f64,
    pub end: f64,
    pub shared: bool,
    pub gain: f64,
}

#[derive(Serialize)]
pub struct Design {
    pub part: usize,
    pub reversed: bool,
    pub name: String,
    pub length: f64,
    pub programmed_x_mm: [f64; 2],
    /// TU833. Estimated material beyond the start and separation
    /// of the drawing, in the orientation prepared for this bar.
    pub bevel_allowance_mm: [f64; 2],
    pub copies: usize,
    pub shared_start: bool,
    #[serde(skip)]
    planes: [Option<bars::mitres::Plane>; 2],
    pub stock_trim_start: bool,
    pub end_check: tubebench::endcheck::Report,
    pub cuts: Vec<Cut>,
    /// TU893. Interior transfers in prepared order. Empty for a
    /// single cut, absent on a manual or all-lift study.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_transfers: Option<Vec<transfers::Move>>,
    pub trace: Vec<lt8::trace::Cut>,
    pub calculated: lt8::Facts,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cam_check: Option<exchange::Check>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_check: Option<tubebench::prepared::Check>,
    pub notices: Vec<String>,
    pub main_program: String,
    pub scrap_table: String,
}

#[derive(Serialize)]
pub struct Cut {
    pub standard_joints: usize,
    pub optional_joints: usize,
    pub label: String,
    /// Open-edge end requiring a height sample. Marks are separate.
    pub open: bool,
    pub marking: bool,
    pub minimum_x: f64,
    pub maximum_x: f64,
    pub lead: f64,
    pub speed_level: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish_plan: Option<tube::FinishPlan>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub end_readings: Option<tube::readings::Applied>,
    pub height_sample: Option<tube::V3>,
    pub max_tilt: f64,
    pub points: usize,
}

impl Review {
    pub fn summary(&self) -> String {
        let paths: usize = self.programs.iter().map(|p| p.cuts.len() * p.copies).sum();
        let marks: usize = self.programs.iter().map(|p| p.cuts.iter().filter(|c| c.marking).count() * p.copies).sum();
        let count = |n: usize, unit: &str| format!("{n} {unit}{}", if n == 1 { "" } else { "s" });
        let mut result = format!(
            "LT8 {} · {} · {} · {}. {WARNING}",
            self.software,
            count(self.placements.len(), "piece"),
            if marks == 0 {
                count(paths, "cut")
            } else {
                format!("{} · {}", count(paths - marks, "cut"), count(marks, "mark"))
            },
            count(self.programs.len(), "distinct part program")
        );
        if self.programs.iter().any(|p| p.cam_check.is_some()) {
            let n = self.programs.iter().filter(|p| p.cam_check.as_ref().is_some_and(|c| c.status == "match")).count();
            result.push_str(&format!(" {n} of {} programs agree after CAM read-back.", self.programs.len()));
        }
        if self.programs.iter().any(|p| p.package_check.is_some()) {
            let n =
                self.programs.iter().filter(|p| p.package_check.as_ref().is_some_and(|c| c.status == "match")).count();
            result
                .push_str(&format!(" {n} of {} programs agree after offline package read-back.", self.programs.len()));
        }
        if let Some(check) = &self.bar_check {
            result.push(' ');
            result.push_str(&check.message());
        }
        result
    }

    pub fn require_package_check(&self) -> Result<(), String> {
        self.require_cam_check()?;
        for (i, p) in self.programs.iter().enumerate() {
            let report = p.package_check.as_ref().ok_or("Request a package check for every program.")?;
            if let Some(stock) = &report.stock_tools {
                stock.verify(&p.calculated.setting_check)?;
            }
            if report.status != "match" {
                return Err(format!(
                    "Program {} · {}. {} Use package_check=report to inspect the draft.",
                    i + 1,
                    p.name,
                    report.message()
                ));
            }
        }
        if self.bar.is_some() {
            let check = self.bar_check.as_ref().ok_or("Request a package check for the selected bar.")?;
            if check.status != "match" {
                return Err(format!("{} Use package_check=report to inspect this bar.", check.message()));
            }
        }
        Ok(())
    }

    pub fn require_end_check(&self) -> Result<(), String> {
        for (k, p) in self.programs.iter().enumerate() {
            if !p.end_check.complete() {
                let issue = p.end_check.issue.as_deref().unwrap_or("The end record is incomplete.");
                return Err(format!(
                    "Program {} · {}. {issue} Run without end_check to inspect the proposed ends.",
                    k + 1,
                    p.name
                ));
            }
        }
        Ok(())
    }

    pub fn require_cam_check(&self) -> Result<(), String> {
        for (i, p) in self.programs.iter().enumerate() {
            let check = p.cam_check.as_ref().ok_or("Request a CAM check for every program.")?;
            if check.status != "match" {
                return Err(format!(
                    "Program {} · {}. {} Use cam_check=report for details.",
                    i + 1,
                    p.name,
                    check.message()
                ));
            }
        }
        Ok(())
    }

    pub fn text(&self, program: usize, output: usize) -> Option<&str> {
        let p = self.programs.get(program)?;
        match output {
            0 => Some(&p.main_program),
            1 => Some(&self.straight_trim),
            2 => Some(&self.support_table),
            3 => Some(&p.scrap_table),
            4 => self.weld_pre_clean.as_deref(),
            _ => None,
        }
    }

    /// Make one program per distinct part and start treatment on the bar.
    /// Placement positions are stock coordinates. Every part program
    /// keeps its own X=0 separation. No concatenation into a bar file.
    pub fn make(
        job: &str,
        parts: &[TubePart],
        plan: Option<&Plan>,
        target: Target,
        profile: &Profile,
        grade: &str,
    ) -> Result<Self, String> {
        Self::with_paths(job, parts, plan, target, profile, grade, true)
    }

    pub fn with_paths(
        job: &str,
        parts: &[TubePart],
        plan: Option<&Plan>,
        target: Target,
        profile: &Profile,
        grade: &str,
        paths: bool,
    ) -> Result<Self, String> {
        let grade = profile.grade(grade)?;
        let (bar, stock_length, leftover, stock_ref, settings, pieces, drawings) = match target {
            Target::Part(i) => {
                let part = parts.get(i).ok_or("Choose a tube part first.")?;
                (
                    None,
                    None,
                    None,
                    None,
                    None,
                    vec![bars::Piece { part: i, reversed:false, start: 0.0, end: part.length, shared: false, gain: 0. }],
                    bars::Drawings::new(parts,[])?,
                )
            }
            Target::Bar(i) => {
                let plan = plan.ok_or(tubeplan::NO_PLAN)?;
                plan.check(parts)?;
                let bar = plan.bars.get(i).ok_or("Choose a bar listed by tube-bars.")?;
                (
                    Some(i + 1),
                    Some(bar.length),
                    Some(bar.leftover),
                    bar.stock_ref.clone(),
                    Some(plan.settings.clone()),
                    bar.pieces.clone(),
                    tubeprogram::check_spacing(parts,bar)?,
                )
            }
            Target::All => return Err("Choose one design or bar so its LT8 material can be checked.".into()),
        };
        let first = pieces.first().and_then(|p| parts.get(p.part)).ok_or("This bar has no tube parts.")?;
        let technology = profile.choices.resolve(first.section.wall, grade)?;
        let weld_position = bars::orientation(parts, &pieces)?.map(tube::Weld::label);
        let mut requests = travel::Requests::parse(&profile.down_before)?;
        let mut programs = Vec::<Design>::new();
        let mut ids = BTreeMap::new();
        let mut placements = Vec::with_capacity(pieces.len());
        let mut budget = tubeprogram::MAX_POINTS;
        let m = &profile.machine;
        let mut common = None;
        for piece in pieces {
            let part = drawings.get(&piece);
            // TU46. For the first closed piece a separate stock trim
            // can supply the square start. A later gap needs its own cut.
            let stock_trim_start = placements.is_empty()
                && !part.section.shape.is_open()
                && part.ends[0].can_share_start()
                && settings.as_ref().is_none_or(|s| s.trim > 0.0);
            let key = (piece.part, piece.reversed, piece.shared, stock_trim_start);
            let id = if let Some(&id) = ids.get(&key) {
                id
            } else {
                tubeprogram::check(part)?;
                let (mut cam, cuts) = paths::make(part, piece.shared || stock_trim_start, profile, grade, &mut budget)
                    .map_err(|e| format!("{} — {e}", part.name))?;
                let estimated_transfers = requests.apply(programs.len() + 1, &mut cam)?;
                let mut p = lt8::inspect(&cam, m, DATE, lt8::trace::Level::review(paths))
                    .map_err(|e| format!("{} — {e}", part.name))?;
                // TU841. Keep a bad tilted exit visible even in a
                // study without a package or the path display.
                if cuts.iter().any(|c| c.max_tilt > 0.)
                    && let Some(contacts) = tubebench::prepared::ContactLimits::from_cam(&cam)
                    && let Some(issue) = contacts.issue()
                {
                    p.notices.push(issue);
                }
                if let Some(warning) = p.facts.rapid_cut.warning {
                    p.notices.push(format!("{}. {warning}", p.facts.rapid_cut.description()));
                }
                if paths {
                    lt8::trace::inspect_stock(&mut p.trace, &part.section);
                }
                if common.is_none() {
                    let mut trim = lt8::inspect_trim(&cam, m, DATE, lt8::trace::Level::review(paths))?;
                    if paths {
                        lt8::trace::inspect_stock(&mut trim.trace, &part.section);
                    }
                    let support = lt8calc::support_table(&cam, m)?;
                    let weld = lt8::weld_eligible(&cam).then(|| lt8::weld_clean(&cam, m, DATE)).transpose()?;
                    common = Some((trim, support, weld, lt8::machine_version(&cam)));
                }
                let (cam_check, prepared) = if profile.check_cam || profile.check_package {
                    let (trim, support, weld, _) = common.as_ref().ok_or("Missing stock programs.")?;
                    let (check, record) = exchange::Check::prepare(&cam, m, &p, (&trim.main, support, weld.as_deref()));
                    (Some(check), record)
                } else {
                    (None, None)
                };
                let mut facts = p.facts;
                if let Some((trim, ..)) = &common {
                    facts.trim_rows = trim.facts.rows.clone();
                }
                let mut end_check = tubebench::endcheck::Report::estimate(&cam);
                // TU647. The previous plane can supply a physical start.
                // Its record cannot be certified as a supplied square end.
                if piece.shared && piece.gain > 0. {
                    end_check.status = "review";
                    end_check.nesting_checked = false;
                    end_check.issue = Some(
                        "Verify a shared tilted start in the original layout. Its supplied end record is unconfirmed."
                            .into(),
                    );
                }
                let package_check = if profile.check_package {
                    let (trim, support, weld, _) = common.as_ref().ok_or("Missing stock outputs.")?;
                    let outputs = [
                        Some(p.main.as_str()),
                        Some(trim.main.as_str()),
                        Some(support.as_str()),
                        Some(p.scrap.as_str()),
                        weld.as_deref(),
                    ];
                    let input = tubebench::prepared::Inputs {
                        nozzle: profile.choices.nozzle,
                        extension: profile.choices.extension,
                        cam: &cam,
                        settings: &profile.settings,
                        digest: &profile.digest,
                        ends: &end_check,
                        facts: &facts,
                        outputs,
                        cam_check: cam_check.as_ref(),
                    };
                    let mut check = tubebench::prepared::Check::run(input, prepared);
                    if let Some(contacts) = &mut check.contacts {
                        contacts.first_unresolved_path = contacts.locate(&p.trace);
                    }
                    Some(check)
                } else {
                    None
                };
                let id = programs.len();
                programs.push(Design {
                    part: piece.part + 1,
                    reversed:piece.reversed,
                    name: part.name.clone(),
                    length: part.length,
                    programmed_x_mm: [cam.x_min_iso, cam.x_max_iso],
                    bevel_allowance_mm: [false, true].map(|right| bars::allowance(part, right)),
                    copies: 0,
                    shared_start: piece.shared,
                    planes: [false, true].map(|right| bars::mitres::plane(part, right)),
                    stock_trim_start,
                    end_check,
                    package_check,
                    estimated_transfers,
                    cuts,
                    trace: p.trace,
                    calculated: facts,
                    cam_check,
                    notices: p.notices,
                    main_program: p.main,
                    scrap_table: p.scrap,
                });
                ids.insert(key, id);
                id
            };
            programs[id].copies += 1;
            placements.push(Placement {
                part: piece.part + 1,
                reversed:piece.reversed,
                program: id + 1,
                start: piece.start,
                end: piece.end,
                shared: piece.shared,
                gain: piece.gain,
            });
        }
        requests.finish()?;
        let (trim, support_table, weld_pre_clean, software) = common.ok_or("No LT8 program was made.")?;
        let plan_sha256 = bar.map(|_| plan.ok_or(tubeplan::NO_PLAN)?.revision(job, parts)).transpose()?;
        let mut receipt = match (target, plan_sha256.as_deref()) {
            (Target::Part(i), _) => super::programstatus::Receipt::design(job, i, first)?,
            (Target::Bar(i), Some(revision)) => super::programstatus::Receipt::bars(i + 1, 1, revision),
            _ => return Err(tubeplan::NO_PLAN.into()),
        };
        receipt.lt8 = Some(profile.review_target(grade)?);
        let mut study = Self {
            receipt,
            format: "nestpro-lt8-study-v1",
            bar_check: None,
            job: job.into(),
            warning: WARNING,
            assumptions: &[
                "Standard trim settings are 10 mm along a line, 6 degrees per turn and 0.02 mm chord error. Sharp product turns allow an estimated 6.35 degrees.",
                "Part X is measured from separation. Bar placements are measured from the stock front, in mm.",
                "A square start can use the separate stock trim on a closed first piece or the previous separation where the bar layout shares an end.",
                "Open ends enter 6 mm before the toe and leave 4 mm beyond the other toe. Height tracking is off for 5 mm inside both toes.",
                "The sharp heel guide and cope transitions are estimates checked on two angles. Other turns can use the drawing pivot. Check clearance on the actual bar.",
                "The controller kerf request applies only to continuous openings. Check the actual side in the trace. No offset is applied to the drawn geometry.",
                "The technology record gives the estimated feature lead limit, speed break points in mm and marking row. The stock trim, scrap splits and ends have separate rules.",
                "Incoming moves lift by default. The post can override a head-down request. No travel clearance is certified.",
                "Leads, cutting rows, motion between cuts and bevel projection are estimates. Technology and compensation need independent verification.",
                "INI input targets 02.01.00. Dates and elapsed times are placeholders. No stock or controller file is updated.",
            ],
            machine: profile.slot,
            software,
            settings_sha256: profile.digest.clone(),
            grade: grade.to_owned(),
            technology,
            material: super::material::name_or(first.material, &first.material_name),
            section: first.section.clone(),
            head_check: None,
            weld_position,
            bar,
            program_name: bar.map(|number| tubeplan::bar_name(job, number)),
            plan_sha256,
            stock_length,
            leftover,
            stock_ref,
            settings,
            placements,
            setup: lt8::setup::Programs::generated(
                programs.iter().map(|p| (p.trace.as_slice(), p.cuts.len())), &trim.trace, true),
            motion: lt8::motion::Programs::inspect(
                programs.iter().map(|p| (p.trace.as_slice(), p.cuts.len())), &trim.trace, true),
            programs,
            straight_trim: trim.main,
            trim_trace: trim.trace,
            support_table,
            weld_pre_clean,
        };
        if profile.check_package && study.bar.is_some() {
            study.bar_check = Some(layout::Check::run(&study));
        }
        Ok(study)
    }
}
