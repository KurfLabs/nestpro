//! TU32–TU34. The stored nest and review documents used by every interface.
use super::{bars, tube::TubePart, tubeprogram::{self, Program}};
use serde::{Deserialize, Serialize};
use std::{io::Write, path::Path, sync::Arc};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Plan {
    pub settings: bars::Settings,
    pub bars: Vec<bars::Bar>,
}

impl Plan {
    pub fn new(parts: &[TubePart], settings: bars::Settings) -> Result<Arc<Self>, String> {
        let bars = bars::nest(parts, &settings)?;
        Ok(Arc::new(Self { settings, bars }))
    }

    /// Reproduce the whole order before trusting a stored part index or offset.
    pub fn check(&self, parts: &[TubePart]) -> Result<(), String> {
        if bars::nest(parts, &self.settings)? != self.bars {
            return Err("The layout no longer fits this order. Nest bars again (tube-nest).".into());
        }
        Ok(())
    }
}

/// TU228. A planning reference, independent of the machine program filename.
pub fn bar_name(job: &str, number: usize) -> String {
    format!("{job}-B{number:03}")
}

impl Plan {
    /// TU228. Repeat across saved layouts and reviews, even after a material
    /// is reloaded. Include features that move no pieces. This identifies
    /// planning inputs only, never a process, target or generated NC file.
    pub fn revision(&self, job: &str, parts: &[TubePart]) -> Result<String, String> {
        use super::material;
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(serde_json::to_vec(&("bar-plan-v1", job, self)).map_err(|e| e.to_string())?);
        for part in parts {
            let mut saved = part.clone();
            saved.material_name = material::stored_name(part.material, &part.material_name);
            saved.material = material::file_id(part.material);
            hash.update(serde_json::to_vec(&saved).map_err(|e| e.to_string())?);
        }
        Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
    }
}

pub const NO_PLAN: &str = "No bar layout yet. Choose Nest bars (tube-nest) first.";

/// Either one design, one numbered bar, or every bar in the order.
#[derive(Clone, Copy)]
pub enum Target {
    Part(usize),
    Bar(usize),
    All,
}

#[derive(Serialize)]
pub struct Review {
    #[serde(skip)]
    pub receipt: super::programstatus::Receipt,
    pub job: String,
    pub programs: Vec<Program>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_sha256: Option<String>,
    #[serde(skip)]
    pub part: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_bar: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<bars::Settings>,
}

impl Review {
    pub fn make(job: &str, parts: &[TubePart], plan: Option<&Plan>, target: Target) -> Result<Self, String> {
        if let Target::Part(i) = target {
            let p = parts.get(i).ok_or("Choose a tube part first.")?;
            return Ok(Self {
                receipt: super::programstatus::Receipt::design(job, i, p)?,
                part: Some(i), job: job.into(), plan_sha256: None,
                programs: vec![tubeprogram::part(p)?], first_bar: None, settings: None,
            });
        }
        let plan = plan.ok_or(NO_PLAN)?;
        plan.check(parts)?;
        let (start, bars) = match target {
            Target::Bar(i) => (i, std::slice::from_ref(plan.bars.get(i).ok_or("Choose a bar listed by tube-bars.")?)),
            _ => (0, plan.bars.as_slice()),
        };
        let mut programs = Vec::new();
        let mut total = 0;
        for (i, bar) in bars.iter().enumerate() {
            let mut program = tubeprogram::bar(parts, bar).map_err(|e| format!("Bar {} — {e}", start + i + 1))?;
            program.program_name = Some(bar_name(job, start + i + 1));
            total += program.point_count();
            if total > tubeprogram::MAX_POINTS {
                return Err("Too many cut points for one review. Create programs one bar at a time.".into());
            }
            programs.push(program);
        }
        let revision = plan.revision(job, parts)?;
        Ok(Self {
            receipt: super::programstatus::Receipt::bars(start + 1, bars.len(), &revision),
            part: None, job: job.into(), plan_sha256: Some(revision), programs,
            first_bar: Some(start + 1), settings: Some(plan.settings.clone()),
        })
    }

    pub fn summary(&self) -> String {
        let pieces: usize = self.programs.iter().map(|p| p.pieces.len()).sum();
        let cuts: usize = self.programs.iter().map(|p| p.cuts.len()).sum();
        format!("{} offline program(s) · {pieces} piece(s) · {cuts} cuts. Review only.", self.programs.len())
    }
}

#[derive(Serialize)]
pub struct Lt8Review {
    pub warning: &'static str,
    pub source: String,
    #[serde(flatten)]
    pub programs: super::tubebench::Programs,
    #[serde(skip_serializing_if="Option::is_none")]
    pub design: Option<super::tubebench::design::Report>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub design_error: Option<String>,
}

/// TU666. Each optional transfer has its own switch. Only a reviewed
/// proposal may carry repair records into a new drawing.
#[derive(Clone, Copy)]
pub struct CopySettings {
    pub leads: bool,
    pub finishes: bool,
    pub mark_heights: bool,
    pub repair: bool,
    pub end_readings: bool,
}

impl Lt8Review {
    /// TU263–264. Replacing a comparison also replaces any previous pass.
    /// A failed read must not silently leave an earlier design in force.
    pub fn check_design(&mut self, path: &Path) -> Result<(), String> {
        self.clear_design();
        let checked = super::tubebench::design::Report::read(path).and_then(|mut report| {
            report.comparison = Some(report.compare(&self.programs.verification)?);
            Ok(report)
        });
        match checked {
            Ok(report) => {
                self.design = Some(report);
                Ok(())
            }
            Err(e) => {
                self.design_error = Some(e.clone());
                Err(e)
            }
        }
    }

    pub fn clear_design(&mut self) {
        self.design = None;
        self.design_error = None;
    }

    pub fn require_design_match(&self) -> Result<(), String> {
        if let Some(error) = &self.design_error {
            return Err(format!("Check the design before copying. {error}"));
        }
        if let Some(design) = &self.design {
            let c = design.comparison.as_ref().ok_or("Compare this design before copying.")?;
            if !c.matches() {
                return Err(format!(
                    "Copy blocked. {} Check the design and BPF revisions. No dimensions were adjusted.",
                    c.summary()
                ));
            }
        }
        Ok(())
    }

    /// TU57. Never reuse a machine grade as the material in a job.
    pub fn editable_part(
        &self,
        name: &str,
        grade: usize,
        qty: u32,
        options: CopySettings,
    ) -> Result<TubePart, String> {
        let CopySettings { leads, finishes, mark_heights, repair, end_readings } = options;
        self.require_design_match()?;
        let v = &self.programs.verification;
        let (drawing, edits) = if repair {
            let proposal = v.repair.as_ref().filter(|p| p.fit.available && !p.changes.is_empty()).ok_or(
                "No complete round-end repair is available. Check tube-bpf and omit repair for a regular copy.",
            )?;
            let d = self.programs.repair_drawing.as_ref().ok_or("Check the proposed round ends in tube-bpf.")?;
            (d, proposal.changes.as_slice())
        } else {
            let d = self.programs.drawing.as_ref().ok_or_else(|| {
                let reason = v.editable_copy.reason.as_deref().unwrap_or("Check the source CAM.");
                let next = if self.programs.repair_drawing.is_some() {
                    "Review the proposed round-end changes in tube-bpf. Only use repair=true to accept all changes."
                } else {
                    "Use tube-bpf for the original review."
                };
                format!("Cannot make a complete editable copy. {reason} {next}")
            })?;
            (d, &[][..])
        };
        if !super::material::exists(grade) {
            return Err("Choose the material for the new job part.".into());
        }
        let mut part = drawing.copy(name, grade, &super::material::stored_name(grade, ""), qty, leads, finishes)?;
        if mark_heights {
            drawing.mark_heights.apply(&mut part)?;
        }
        if !end_readings {
            part.clear_end_readings(&[false, true]);
        }
        part.import_repairs = edits.to_vec();
        Ok(part)
    }

    pub fn summary(&self) -> String {
        let verified = &self.programs.verification;
        let matches = verified.outputs.iter().filter(|o| o.status == "match").count();
        let expected = verified.outputs.iter().filter(|o| o.status != "not_applicable").count();
        let index = if verified.indexes.iter().all(|i| matches!(i.status, "match" | "not_applicable")) {
            "Checked index fields match."
        } else {
            "Check the index differences."
        };
        let frames = &verified.frames;
        let positions = frames.error.clone().unwrap_or_else(|| format!("{} saved positions agree.", frames.points));
        let profile = &verified.stock_profile;
        let stock = match profile.error.as_deref() {
            Some(e) => format!("Check stock. {e}"),
            None if profile.status == "match" => "Stock profile matches.".into(),
            None => "No separate stock profile.".into(),
        };
        let nesting = &verified.nesting;
        let detail = nesting.error.as_deref().map_or(String::new(), |e| format!(" {e}"));
        let correction = verified
            .calculated
            .as_ref()
            .and_then(|f| f.compensation.warning())
            .map_or(String::new(), |s| format!(" {s}"));
        let design = self
            .design
            .as_ref()
            .and_then(|r| r.comparison.as_ref())
            .filter(|c| c.matches())
            .map(|c| format!(" {}", c.summary()))
            .unwrap_or_default();
        let copy = if let Err(reason) = self.require_design_match() {
            reason
        } else if verified.intermediate_unloads > 0 {
            format!(
                "{} intermediate unload(s). Check release turns and clearances. Original paths only. Synthetic tests only.",
                verified.intermediate_unloads
            )
        } else if let Some(reason) = super::tubelt8::COPY_HOLD {
            reason.into()
        } else if verified.editable_copy.available {
            format!("An estimated editable copy with {} feature(s) is available.", verified.editable_copy.features)
        } else if let Some(p) = verified.repair.as_ref().filter(|r| r.fit.available) {
            format!(
                "Strict copy refused. Review {} proposed change(s) to the round ends before making a separate copy.",
                p.changes.len()
            )
        } else {
            "Original paths only.".to_string()
        };
        let stored = verified.rebuild.as_ref().map(|r| {
            let detail = r.error.as_deref().map(|s| format!(" {s}")).unwrap_or_default();
            format!(" {}{detail}", r.message())
        }).unwrap_or_default();
        format!(
            "{} · LT8 {} · {matches} of {expected} outputs match the source. {index} {positions} {stock} Part nesting {}.{detail}{design} {copy}{correction}{stored} {}",
            self.source, verified.software, nesting.status, self.warning
        )
    }
}

pub fn lt8_review(path: &Path, machine: Option<u32>, paths: bool) -> Result<Lt8Review, String> {
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bpf")) {
        return Err("Choose a .bpf part with CAM and LT8 settings.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let programs = super::tubebench::review_paths(&bytes, machine, paths)?;
    Ok(Lt8Review {
        warning: "LT8 review only. The recovered drawing can be mirrored. Use the original CAM for path review. No loadable part file. Dates use source headers when present. The support timer is zero in this review.",
        source: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        programs,
        design: None,
        design_error: None,
    })
}

/// A single new local file, including for a whole order. Never replace another
/// review, a job or an existing machine program.
pub fn save(path: &Path, review: &impl Serialize) -> Result<(), String> {
    save_with(path, review, None)
}

pub fn save_with(path: &Path, review: &impl Serialize, receipt: Option<&super::programstatus::Receipt>) -> Result<(), String> {
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
        return Err("Save a tube review as a .json file.".into());
    }
    let data = match receipt {
        Some(r) => r.encode(review)?,
        None => serde_json::to_vec_pretty(review).map_err(|e| e.to_string())?,
    };
    save_new(path, &data)
}

pub(super) fn save_new(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut f = std::fs::File::create_new(path).map_err(|e| format!("Choose a new review filename. {}: {e}", path.display()))?;
    if let Err(e) = f.write_all(data).and_then(|_| f.sync_all()) {
        drop(f);
        let _ = std::fs::remove_file(path);
        return Err(format!("Could not write {}: {e}", path.display()));
    }
    Ok(())
}
