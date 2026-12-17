//! TU450–457. Apply the LT8 steady-rest limit to a proposed feature
//! order for a single part. Always calculate the final study separately.
use super::{Profile, Review, Target, paths, target, tube, tubeprogram};
use crate::lt8calc::rest::{self, Position};
use serde::Serialize;
use tube::order::{self, Goal, Proposal};

#[derive(Serialize)]
pub struct Check {
    pub software: String,
    pub grade: String,
    pub settings_sha256: String,
    pub machine: Option<u32>,
    pub nozzle: Option<i64>,
    pub extension: Option<i64>,
    pub settings_issue: Option<String>,
    pub stock_trim_start: bool,
    pub limit_mm: f64,
    pub before_peak_mm: f64,
    pub after_peak_mm: f64,
    pub over_before: Vec<usize>,
    pub required_pairs: usize,
    pub before: Vec<Position>,
    pub after: Vec<Position>,
    pub notices: Vec<String>,
}

pub struct Plan {
    pub order: Proposal,
    pub check: Option<Check>,
}

impl Plan {
    pub fn message(&self) -> String {
        let m = self.order.message();
        match &self.check {
            None => format!("{m} · Drawing only. Choose LT8 settings to check the steady rest."),
            Some(c) => format!(
                "{m} · LT8 steady rest {:.2} of {:.2} mm · Single part study only.",
                c.after_peak_mm, c.limit_mm
            ),
        }
    }
}

fn requirements(table: &rest::Table, count: usize, first: usize) -> Result<Vec<(usize, usize)>, String> {
    // TU450. Invalid even with no earlier releases.
    table.check_individual()?;
    let end = first + count;
    let features = first..end;
    let mut pairs = Vec::new();
    for a in 0..=end {
        for b in 0..=end {
            if a == b || !table.requires_before(a, b) {
                continue;
            }
            if features.contains(&a) && features.contains(&b) {
                pairs.push((a - first, b - first));
            } else if b < a {
                return Err(format!(
                    "Cut {} must precede cut {} for the steady rest. The ends are fixed. Check the section, cut-outs or selected target.",
                    a + 1,
                    b + 1
                ));
            }
        }
    }
    Ok(pairs)
}

fn peak(points: &[Position]) -> f64 {
    points.iter().map(|p| p.required_mm).fold(0., f64::max)
}

pub fn propose(
    part: &tube::TubePart,
    goal: Goal,
    fixed: &str,
    setup: Option<(&Profile, &str)>,
) -> Result<Plan, String> {
    let Some((profile, grade)) = setup else {
        return Ok(Plan { order: order::propose(part, goal, fixed)?, check: None });
    };
    tubeprogram::check(part)?;
    let grade = profile.grade(grade)?;
    if !profile.down_before.trim().is_empty() {
        return Err(
            "Clear numbered travel requests before reordering. Review the new cut numbers before requesting travel."
                .into(),
        );
    }
    let omit = !part.section.shape.is_open() && part.ends[0].can_share_start();
    let first = usize::from(!omit);
    let mut budget = tubeprogram::MAX_POINTS;
    let (cam, _) = paths::make(part, omit, profile, grade, &mut budget)?;
    let table = rest::for_order(&cam, &profile.machine)?;
    let before = table.positions();
    if before.len() != first + part.features.len() + 1 {
        return Err("The generated cuts do not match the drawing order. Review start and trim choices.".into());
    }
    let required = requirements(&table, part.features.len(), first)?;
    let order = order::constrained(part, goal, fixed, &required)?;

    // TU454. Rebuild. Do not reuse the original approaches or any
    // nominal rest calculations to qualify the resulting order.
    let mut requested = profile.clone();
    requested.check_cam = true;
    let mut review =
        Review::make("Order", std::slice::from_ref(&order.part), None, Target::Part(0), &requested, grade)?;
    review.require_cam_check()?;
    review.require_end_check()?;
    review.motion.require()?;
    review.setup.require()?;
    let p = review.programs.pop().ok_or("No single-part LT8 program was generated.")?;
    let after: Vec<_> = p.trace.iter().map(|c| c.steady_rest).collect();
    if p.stock_trim_start != omit
        || after.len() != before.len()
        || after.iter().any(|q| !q.required_mm.is_finite() || q.required_mm > q.limit_mm)
    {
        return Err("Steady-rest verification failed on the new sequence. Check the target and cut order.".into());
    }
    let check = Check {
        settings_issue: target::require_applied(Some(&p.calculated)).err(),
        software: review.software,
        grade: review.grade,
        settings_sha256: review.settings_sha256,
        machine: review.machine,
        nozzle: p.calculated.nozzle_code,
        extension: p.calculated.extension_code,
        stock_trim_start: omit,
        limit_mm: after[0].limit_mm,
        before_peak_mm: peak(&before),
        after_peak_mm: peak(&after),
        over_before: before
            .iter()
            .enumerate()
            .filter(|(_, p)| p.required_mm > p.limit_mm)
            .map(|(i, _)| i + 1)
            .collect(),
        required_pairs: required.len(),
        before,
        after,
        notices: p.notices,
    };
    Ok(Plan { order, check: Some(check) })
}
