//! TU652–659. Screen the distance construction and the transitions
//! outside it. These are geometric scenarios, never controller moves.
use super::{Checker, Clearance, Pose};
use crate::lt8::trace::Cut;
use serde::Serialize;

const SCOPE: &str = "Estimated gap at approach stations, the previous exit, height samples and the next entry. Straight tip travel and shortest tool rotation, including a direct sample-to-entry check when a second sample orientation exists. The post uses the stations to calculate distance even when a lift is requested. The controller route, first arrival, moves between programs, restart paths, chucks and fixtures are unknown.";

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Location {
    pub role: &'static str,
    /// Zero-based, as in the approach section of the cut setup.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub station: Option<usize>,
}
impl Location {
    pub fn label(&self) -> String {
        self.station.map_or_else(|| self.role.to_owned(), |i| format!("{} {i}", self.role))
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Limit {
    #[serde(rename = "from_location")]
    pub from: Option<Location>,
    #[serde(rename = "to_location")]
    pub to: Location,
    pub direct_sample_entry: bool,
    #[serde(flatten)]
    pub geometry: Clearance,
}
impl Limit {
    pub fn label(&self) -> String {
        match &self.from {
            None => format!("At {}", self.to.label()),
            Some(k) => format!("{} to {}", k.label(), self.to.label()),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Approach {
    pub program: Option<usize>,
    pub cut: usize,
    pub operation: &'static str,
    pub head_down: bool,
    pub stations: usize,
    pub start_gap_mm: Option<f64>,
    pub height_sample: bool,
    pub turned_sample: bool,
    pub positions: usize,
    pub intervals: usize,
    pub within_positions: usize,
    pub within_intervals: usize,
    pub closest: Limit,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_within: Option<Limit>,
}
impl Approach {
    pub fn label(&self) -> String {
        let program = self.program.map_or_else(|| "Trim".to_owned(), |i| format!("Program {i}"));
        format!("{program} · before cut {} · {}", self.cut, self.operation)
    }
    fn include(&mut self, v: Limit, margin: f64) {
        let near = v.geometry.gap_mm <= margin;
        if v.from.is_some() {
            self.intervals += 1;
            self.within_intervals += usize::from(near);
        } else {
            self.positions += 1;
            self.within_positions += usize::from(near);
        }
        if near && self.first_within.is_none() {
            self.first_within = Some(v.clone());
        }
        if v.geometry.gap_mm < self.closest.geometry.gap_mm {
            self.closest = v;
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Report {
    pub scope: &'static str,
    pub unknown_arrivals: usize,
    pub routes: usize,
    pub head_down_routes: usize,
    pub stations: usize,
    pub shifted_starts: usize,
    pub samples: usize,
    pub turned_samples: usize,
    pub positions: usize,
    pub intervals: usize,
    pub within_margin: usize,
    pub minimum_gap_mm: Option<f64>,
    pub closest_approach: Option<usize>,
    pub items: Vec<Approach>,
}

impl Report {
    pub(super) fn new() -> Self {
        Self { scope: SCOPE, ..Default::default() }
    }
    pub fn summary(&self) -> String {
        if self.items.is_empty() {
            return "No known incoming route or sample to check.".into();
        }
        format!(
            "{} of {} modelled approaches within margin. First arrival unknown for {} program(s).",
            self.within_margin,
            self.items.len(),
            self.unknown_arrivals
        )
    }
    pub(super) fn require(&self) -> Result<(), String> {
        if self.items.is_empty() {
            return Err(
                "No known incoming route or sample to check. Review a program with multiple cuts or a height sample."
                    .into(),
            );
        }
        if self.within_margin > 0 {
            let i = self.closest_approach.ok_or("Check the incoming routes.")?;
            let a = &self.items[i - 1];
            return Err(format!(
                "Approach clearance needs review. {}. {} has a gap bound of {:.6} mm. Inspect the model with head_check=report and head_approach=true.",
                a.label(),
                a.closest.label(),
                a.closest.geometry.gap_mm
            ));
        }
        Ok(())
    }
    pub(super) fn add(
        &mut self,
        checker: &mut Checker<'_>,
        program: Option<usize>,
        cuts: &[Cut],
        margin: f64,
    ) -> Result<(), String> {
        // TU653. Never link a trim, program or bar copy to its neighbour.
        self.unknown_arrivals += 1;
        for (i, c) in cuts.iter().enumerate() {
            if c.number != i + 1 {
                return Err("Check the approach order and prepared cut numbers.".into());
            }
            let prev = i.checked_sub(1).map(|j| &cuts[j]);
            let item = screen(checker, program, prev, c, margin).map_err(|e| {
                let owner = program.map_or_else(|| "Straight trim".to_owned(), |p| format!("Program {p}"));
                format!("{owner}, approach to cut {}. {e}", i + 1)
            })?;
            let Some(a) = item else {
                continue;
            };
            self.routes += usize::from(prev.is_some());
            self.head_down_routes += usize::from(prev.is_some() && a.head_down);
            self.stations += a.stations;
            self.samples += usize::from(a.height_sample);
            self.turned_samples += usize::from(a.turned_sample);
            self.shifted_starts += usize::from(a.start_gap_mm.is_some_and(|v| v > 0.0001));
            self.positions += a.positions;
            self.intervals += a.intervals;
            self.within_margin += usize::from(a.first_within.is_some());
            let gap = a.closest.geometry.gap_mm;
            if self.minimum_gap_mm.is_none_or(|d| gap < d) {
                self.minimum_gap_mm = Some(gap);
                self.closest_approach = Some(self.items.len() + 1);
            }
            self.items.push(a);
        }
        Ok(())
    }
}

#[derive(Clone)]
struct Step {
    place: Location,
    pose: Pose,
}
impl Step {
    fn new(role: &'static str, p: [f64; 3], v: [f64; 3]) -> Result<Self, String> {
        Ok(Self { place: Location { role, station: None }, pose: Pose::new(p, v)? })
    }
    fn interval(&self, checker: &mut Checker<'_>, b: &Step, direct: bool) -> Result<Limit, String> {
        Ok(Limit {
            from: Some(self.place.clone()),
            to: b.place.clone(),
            direct_sample_entry: direct,
            geometry: checker.closest(self.pose, b.pose)?,
        })
    }
    fn at(&self, checker: &mut Checker<'_>) -> Result<Limit, String> {
        Ok(Limit {
            from: None,
            to: self.place.clone(),
            direct_sample_entry: false,
            geometry: checker.closest(self.pose, self.pose)?,
        })
    }
}

fn screen(
    checker: &mut Checker<'_>,
    program: Option<usize>,
    prev: Option<&Cut>,
    c: &Cut,
    margin: f64,
) -> Result<Option<Approach>, String> {
    if c.setup.issue.is_some() || !c.setup.totals.complete() {
        return Err("Verify the setup and the approach calculation first.".into());
    }
    let travel = c.setup.travel.as_deref().ok_or("Missing the travel calculation. Include the prepared paths.")?;
    let route = travel.route.as_ref();
    if prev.is_some() != route.is_some() {
        return Err("Check the previous cut and approach order.".into());
    }
    let entry =
        c.faces.first().and_then(|f| f.path.first()).ok_or("Missing the prepared start. Include paths=true.")?;
    if entry.position_mm != c.from_mm {
        return Err("The first path contact differs from the prepared start.".into());
    }
    let lead = Step::new("Entry", c.from_mm, entry.tool)?;
    let sample = match (c.height_sample_mm, c.height_sample_tool) {
        (Some(p), Some(v)) => Some(Step::new("Height sample", p, v)?),
        (None, None) if c.turned_sample_tool.is_none() => None,
        _ => return Err("Check the sample position and both tool directions.".into()),
    };
    if route.is_none() && sample.is_none() {
        return Ok(None);
    }
    let mut steps = Vec::new();
    if let (Some(r), Some(prior)) = (route, prev) {
        // TU654. Include the anchor even when the reported length
        // begins at station one. Also keep the true destination tool.
        let tail =
            prior.faces.last().and_then(|f| f.path.last()).ok_or("Missing the preceding exit. Include paths=true.")?;
        if prior.to_mm != tail.position_mm
            || r.from_mm != prior.to_mm
            || r.to_sample != sample.is_some()
            || r.to_mm != c.height_sample_mm.unwrap_or(c.from_mm)
            || r.stations.is_empty()
        {
            return Err("The incoming route is incomplete or its ends differ from the cut paths.".into());
        }
        travel.check(
            c.number,
            c.requested_head_down,
            c.head_down,
            r.distance_mm,
            r.from_mm[0].min(r.to_mm[0]),
            false,
        )?;
        steps.push(Step::new("Previous exit", r.from_mm, tail.tool)?);
        for (i, q) in r.stations.iter().enumerate() {
            let mut v = Step::new("Station", q.position_mm, q.tool)?;
            v.place.station = Some(i);
            steps.push(v);
        }
    }
    // TL421–422. Test both the direct sample-to-start link and
    // a pivot at the same XYZ when two orientations participate.
    let mut shortcut = None;
    if let Some(s) = sample {
        steps.push(s);
        if let Some(v) = c.turned_sample_tool {
            let at = steps.len() - 1;
            if v != entry.tool {
                return Err("The turned sample no longer agrees with the cut entry.".into());
            }
            steps.push(Step::new("Turned sample", steps[at].pose.position_mm, v)?);
            shortcut = Some(at);
        }
    }
    steps.push(lead);
    let first = steps[0].at(checker)?;
    let mut a = Approach {
        program,
        cut: c.number,
        operation: c.operation,
        head_down: c.head_down,
        stations: route.map_or(0, |r| r.stations.len()),
        start_gap_mm: route.map(|r| r.start_gap_mm),
        height_sample: c.height_sample_mm.is_some(),
        turned_sample: c.turned_sample_tool.is_some(),
        positions: 0,
        intervals: 0,
        within_positions: 0,
        within_intervals: 0,
        closest: first.clone(),
        first_within: None,
    };
    a.include(first, margin);
    for pair in steps.windows(2) {
        a.include(pair[0].interval(checker, &pair[1], false)?, margin);
        a.include(pair[1].at(checker)?, margin);
    }
    if let Some(i) = shortcut {
        a.include(steps[i].interval(checker, steps.last().unwrap(), true)?, margin);
    }
    Ok(Some(a))
}
