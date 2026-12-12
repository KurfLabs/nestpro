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
    pub job: String,
    pub programs: Vec<Program>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_bar: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<bars::Settings>,
}

impl Review {
    pub fn make(job: &str, parts: &[TubePart], plan: Option<&Plan>, target: Target) -> Result<Self, String> {
        if let Target::Part(i) = target {
            let p = parts.get(i).ok_or("Choose a tube part first.")?;
            return Ok(Self { job: job.into(), programs: vec![tubeprogram::part(p)?], first_bar: None, settings: None });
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
            let program = tubeprogram::bar(parts, bar).map_err(|e| format!("Bar {} — {e}", start + i + 1))?;
            total += program.point_count();
            if total > tubeprogram::MAX_POINTS {
                return Err("Too many cut points for one review. Create programs one bar at a time.".into());
            }
            programs.push(program);
        }
        Ok(Self { job: job.into(), programs, first_bar: Some(start + 1), settings: Some(plan.settings.clone()) })
    }

    pub fn summary(&self) -> String {
        let pieces: usize = self.programs.iter().map(|p| p.pieces.len()).sum();
        let cuts: usize = self.programs.iter().map(|p| p.cuts.len()).sum();
        format!("{} offline program(s) · {pieces} piece(s) · {cuts} cuts. Review only.", self.programs.len())
    }
}

#[derive(Serialize)]
pub struct MainProgram {
    pub warning: &'static str,
    pub source: String,
    pub main_program: String,
}

pub fn lt8_review(path: &Path) -> Result<MainProgram, String> {
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bpf")) {
        return Err("Choose a .bpf part with CAM and LT8 settings.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let main_program = super::tubebench::our_program(&bytes, None)?;
    Ok(MainProgram {
        warning: "LT8 main program for review only. Missing auxiliary tables and the machine's part file. Do not load on the machine.",
        source: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        main_program,
    })
}

/// A single new local file, including for a whole order. Never replace another
/// review, a job or an existing machine program.
pub fn save(path: &Path, review: &impl Serialize) -> Result<(), String> {
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
        return Err("Save a tube review as a .json file.".into());
    }
    let data = serde_json::to_vec_pretty(review).map_err(|e| e.to_string())?;
    let mut f = std::fs::File::create_new(path).map_err(|e| format!("Choose a new review filename. {}: {e}", path.display()))?;
    if let Err(e) = f.write_all(&data).and_then(|_| f.sync_all()) {
        drop(f);
        let _ = std::fs::remove_file(path);
        return Err(format!("Could not write {}: {e}", path.display()));
    }
    Ok(())
}
