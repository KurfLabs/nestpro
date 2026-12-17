//! TU525–536. Review the prepared main programs and the straight
//! trim. Each placement of one program has the same uncut section.
use super::{Assembly, Checker, Clearance, LIMIT, Pose, Section, approach};
use crate::{
    engine::{tubebench, tubelt8},
    lt8,
};
use serde::Serialize;

const SCOPE: &str = "Offline lower bound against the full uncut section at prepared contacts and between them within each cut. Straight tip travel and shortest tool rotation. Excludes cut-to-cut transfers, samples outside the cutting path, restarts, clamps, chuck, carriage and controller interpolation.";
const TARGET: &str = "Estimated body of revolution between listed body heights only. The nozzle and other unlisted regions are excluded.";
const CUSTOM: &str = "Only the entered heights and radii, including the working gap. Confirm that they bound the installed assembly at every height.";

#[derive(Clone, Debug)]
pub struct Request {
    pub margin_mm: f64,
    profile: Option<Assembly>,
    require: bool,
    pub approaches: bool,
}
impl Request {
    pub fn parse(mode: &str, margin_mm: f64, profile: Option<&str>) -> Result<Self, String> {
        if !(0.0..=LIMIT).contains(&margin_mm) {
            return Err("Give a nonnegative head margin up to 10000 mm.".into());
        }
        let require = match mode {
            "report" => false,
            "require" => true,
            _ => return Err("Choose head_check=report or head_check=require.".into()),
        };
        Ok(Self { margin_mm, profile: profile.map(Assembly::measured).transpose()?, require, approaches: false })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Limit {
    pub face: usize,
    pub point: usize,
    pub point_in_cut: usize,
    pub role: &'static str,
    pub from_previous: bool,
    #[serde(flatten)]
    pub geometry: Clearance,
}

#[derive(Clone, Debug, Serialize)]
pub struct Cut {
    /// None is the independent trim. Programs start at one.
    pub program: Option<usize>,
    pub cut: usize,
    pub operation: &'static str,
    pub positions: usize,
    pub intervals: usize,
    pub within_positions: usize,
    pub within_intervals: usize,
    pub closest: Limit,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_within: Option<Limit>,
}
impl Cut {
    pub fn label(&self) -> String {
        let program = self.program.map_or_else(|| "Trim".to_owned(), |p| format!("Program {p}"));
        format!("{program} · cut {} · {}", self.cut, self.operation)
    }
    fn accumulate(&mut self, v: Limit, margin: f64) {
        if v.from_previous {
            self.intervals += 1
        } else {
            self.positions += 1
        }
        if v.geometry.gap_mm <= margin {
            if v.from_previous {
                self.within_intervals += 1
            } else {
                self.within_positions += 1
            }
            if self.first_within.is_none() {
                self.first_within = Some(v.clone());
            }
        }
        if v.geometry.gap_mm < self.closest.geometry.gap_mm {
            self.closest = v;
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub scope: &'static str,
    pub profile_scope: &'static str,
    pub assembly: Assembly,
    pub margin_mm: f64,
    pub positions: usize,
    pub intervals: usize,
    pub within_positions: usize,
    pub within_intervals: usize,
    pub cuts_within_margin: usize,
    pub minimum_gap_mm: f64,
    pub closest_cut_index: usize,
    pub cuts: Vec<Cut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approaches: Option<approach::Report>,
}
impl Report {
    pub fn summary(&self) -> String {
        let shape = if self.assembly.from_target { "Estimated head body only" } else { "Entered head profile" };
        let extra = self.approaches.as_ref().map_or_else(String::new, |a| format!(" {}", a.summary()));
        format!(
            "{shape}. {} of {} cuts at or within {:.4} mm. Smallest gap bound {:.6} mm. Offline geometry only.{extra}",
            self.cuts_within_margin,
            self.cuts.len(),
            self.margin_mm,
            self.minimum_gap_mm
        )
    }
    pub(in crate::engine) fn require(&self) -> Result<(), String> {
        if self.cuts_within_margin == 0 {
            if let Some(a) = &self.approaches {
                a.require()?;
            }
            return Ok(());
        }
        let c = &self.cuts[self.closest_cut_index - 1];
        let at = &c.closest;
        let which = if at.from_previous { "on the move to" } else { "at" };
        Err(format!(
            "Head clearance needs review. {} {which} face {}, point {} has a gap bound of {:.6} mm, at or below {:.6} mm. Use head_check=report to inspect the outline and verify the installed head.",
            c.label(),
            at.face,
            at.point,
            self.minimum_gap_mm,
            self.margin_mm
        ))
    }
}

struct Program<'a> {
    id: Option<usize>,
    source: &'a [lt8::trace::Cut],
}
fn path(checker: &mut Checker<'_>, program: Option<usize>, c: &lt8::trace::Cut, margin: f64) -> Result<Cut, String> {
    let mut out: Option<Cut> = None;
    let mut previous: Option<(Pose, Clearance)> = None;
    let mut count = 0;
    for (i, f) in c.faces.iter().enumerate() {
        if f.path.len() != f.point_count || f.path.is_empty() {
            return Err(format!(
                "Missing path at cut {}, face {}. Include paths=true and review the source.",
                c.number,
                i + 1
            ));
        }
        for (j, p) in f.path.iter().enumerate() {
            count += 1;
            let at = Pose::new(p.position_mm, p.tool)?;
            let make = |geometry, from_previous| Limit {
                geometry,
                from_previous,
                face: i + 1,
                point: j + 1,
                point_in_cut: count,
                role: f.role,
            };
            let mut stationary = None;
            if let (Some((before, prev)), Some(row)) = (&previous, out.as_mut()) {
                let step = if before.same_projection(at) {
                    let mut here = prev.clone();
                    here.from = at;
                    here.to = at;
                    stationary = Some(here.clone());
                    here.from = *before;
                    here
                } else {
                    checker.closest(*before, at)?
                };
                row.accumulate(make(step, true), margin);
            }
            let here = match stationary {
                Some(found) => found,
                None => checker.closest(at, at)?,
            };
            let limit = make(here.clone(), false);
            let row = out.get_or_insert_with(|| Cut {
                program,
                cut: c.number,
                operation: c.operation,
                positions: 0,
                intervals: 0,
                within_positions: 0,
                within_intervals: 0,
                closest: limit.clone(),
                first_within: None,
            });
            row.accumulate(limit, margin);
            previous = Some((at, here));
        }
    }
    if count != c.points {
        return Err(format!("Incomplete point list for cut {}. Check the prepared path.", c.number));
    }
    out.ok_or_else(|| format!("Cut {} needs a prepared path for the head review.", c.number))
}

fn run(
    section: &Section,
    req: &Request,
    target: &lt8::SettingCheck,
    programs: Vec<Program<'_>>,
) -> Result<Report, String> {
    let head = if let Some(p) = &req.profile {
        p.clone()
    } else {
        target.head_body.clone().ok_or("The selected target has no usable head body outline. Enter measured height:radius pairs in head_profile, including the working gap.")?
    };
    let mut checker = Checker::new(section, &head)?;
    let mut cuts = Vec::new();
    let mut approaches = req.approaches.then(approach::Report::new);
    for program in programs {
        if program.source.is_empty() {
            return Err("No prepared cuts for the head review. Include the main and straight trim paths.".into());
        }
        if let Some(a) = &mut approaches {
            a.add(&mut checker, program.id, program.source, req.margin_mm)?;
        }
        for c in program.source {
            cuts.push(path(&mut checker, program.id, c, req.margin_mm).map_err(|e| {
                let where_ = program.id.map_or("Straight trim".to_owned(), |i| format!("Program {i}"));
                format!("{where_}, cut {}. {e}", c.number)
            })?);
        }
    }
    let (idx, nearest) = cuts
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| a.closest.geometry.gap_mm.total_cmp(&b.closest.geometry.gap_mm))
        .ok_or("No cuts in the head review.")?;
    let report = Report {
        scope: SCOPE,
        profile_scope: if head.from_target { TARGET } else { CUSTOM },
        assembly: head,
        margin_mm: req.margin_mm,
        positions: cuts.iter().map(|v| v.positions).sum(),
        intervals: cuts.iter().map(|v| v.intervals).sum(),
        within_positions: cuts.iter().map(|v| v.within_positions).sum(),
        within_intervals: cuts.iter().map(|v| v.within_intervals).sum(),
        cuts_within_margin: cuts.iter().filter(|v| v.first_within.is_some()).count(),
        minimum_gap_mm: nearest.closest.geometry.gap_mm,
        closest_cut_index: idx + 1,
        cuts,
        approaches,
    };
    if req.require {
        report.require()?
    }
    Ok(report)
}

impl tubelt8::Review {
    pub fn check_head(&mut self, request: &Request) -> Result<(), String> {
        self.head_check = None;
        let target = &self.programs.first().ok_or("Choose a part or a bar.")?.calculated.setting_check;
        let mut inputs = Vec::new();
        for (i, p) in self.programs.iter().enumerate() {
            let other = &p.calculated.setting_check;
            if other.nozzle != target.nozzle
                || other.extension != target.extension
                || other.head_body != target.head_body
            {
                return Err("Different tool assemblies on this bar. Review each part separately.".into());
            }
            inputs.push(Program { id: Some(i + 1), source: &p.trace });
        }
        inputs.push(Program { id: None, source: &self.trim_trace });
        self.head_check = Some(run(&self.section, request, target, inputs)?);
        Ok(())
    }
}

impl tubebench::Programs {
    pub fn check_head(&mut self, request: &Request) -> Result<(), String> {
        self.head_check = None;
        let s = self.section.as_ref().ok_or("No supported stock outline for this saved part.")?;
        let facts = self.verification.calculated.as_ref().ok_or("No calculated LT8 setup for this part.")?;
        let mut inputs = vec![Program { id: Some(1), source: &self.trace }];
        if !facts.stock_trim_program {
            inputs.push(Program { id: None, source: &self.trim_trace });
        }
        self.head_check = Some(run(s, request, &facts.setting_check, inputs)?);
        Ok(())
    }
}
