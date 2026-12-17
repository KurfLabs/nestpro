//! TL152, TL256–259. A small axial lean can keep the head closer to one
//! station while cutting or marking. Travel between cuts is a separate setting.
use super::{Machine, Target, angle_deg, length, round_to, turn_of};
use crate::engine::tubecam::{CamPoint, TubeCam, geo};
use serde::Serialize;
use std::borrow::Cow;

mod groups;
mod motion;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Auto,
    Off,
    Mark,
    Cut,
    Both,
}

impl Mode {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "off" => Ok(Self::Off),
            "mark" => Ok(Self::Mark),
            "cut" => Ok(Self::Cut),
            "both" => Ok(Self::Both),
            _ => Err("Choose rapid_cut=auto, off, mark, cut or both.".into()),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Off => "Off",
            Self::Mark => "Marking",
            Self::Cut => "Cutting",
            Self::Both => "Cutting and marking",
        }
    }
    pub(crate) fn code(self) -> u8 {
        match self {
            Self::Auto => 0,
            Self::Off => 1,
            Self::Mark => 2,
            Self::Cut => 3,
            Self::Both => 4,
        }
    }
    fn read(cam: &TubeCam) -> Result<Self, String> {
        // The selected part options have already been range checked.
        match cam.option(56).unwrap_or("0").trim().parse::<f64>() {
            Ok(0. | 5.) => Ok(Self::Auto),
            Ok(1.) => Ok(Self::Off),
            Ok(2.) => Ok(Self::Mark),
            Ok(3.) => Ok(Self::Cut),
            Ok(4.) => Ok(Self::Both),
            _ => Err("Invalid rapid cutting mode in part option 56.".into()),
        }
    }
    fn effective(cut: bool, mark: bool) -> Self {
        match (cut, mark) {
            (true, true) => Self::Both,
            (true, false) => Self::Cut,
            (false, true) => Self::Mark,
            (false, false) => Self::Off,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Report {
    pub requested: Mode,
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<&'static str>,
    pub selected: Mode,
    pub effective: Mode,
    pub cutting_limit_deg: f64,
    pub marking_limit_deg: f64,
    pub cutting_span_mm: f64,
    pub marking_span_mm: f64,
    pub changed_groups: usize,
    pub transitions: usize,
    pub moved_points: usize,
    /// One-based cut numbers, including adjustments below the mode threshold.
    pub changed_cuts: Vec<usize>,
    pub excluded_cuts: Vec<usize>,
    pub max_lean_deg: f64,
}

impl Report {
    fn new(requested: Mode, available: bool) -> Self {
        Report {
            requested,
            available,
            warning: None,
            selected: Mode::Off,
            effective: Mode::Off,
            cutting_limit_deg: 0.,
            marking_limit_deg: 0.,
            cutting_span_mm: 0.,
            marking_span_mm: 0.,
            changed_groups: 0,
            transitions: 0,
            moved_points: 0,
            changed_cuts: vec![],
            excluded_cuts: vec![],
            max_lean_deg: 0.,
        }
    }
    pub fn description(&self) -> String {
        format!(
            "Rapid cutting · {} requested · {} selected · {} effective · {} cuts adjusted · peak lean {}°",
            self.requested.label(),
            self.selected.label(),
            self.effective.label(),
            self.changed_cuts.len(),
            super::num3(self.max_lean_deg)
        )
    }
    pub(crate) fn adjusted(&self, index: usize) -> bool {
        self.changed_cuts.binary_search(&(index + 1)).is_ok()
    }
}

#[derive(Clone, Copy)]
struct Run {
    first: usize,
    last: usize,
    fixed: bool,
    mark: bool,
    cap: f64,
    span: f64,
}
struct Contact<'a> {
    point: &'a mut CamPoint,
    cut: usize,
    /// A point beyond the explicit start of a face after the first.
    inside: bool,
}

const PARAMETERS: &str = "Parameters";

pub(crate) fn available(m: &Machine, t: &Target) -> bool {
    t.tilt && t.part.has(56) && m.flag(PARAMETERS, "bRc", false)
}

fn param(m: &Machine, key: &str, default: f64) -> Result<f64, String> {
    let Some(text) = m.text(PARAMETERS, key) else {
        return Ok(default);
    };
    text.split(';')
        .next()
        .unwrap_or("")
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.)
        .ok_or_else(|| format!("Check {key} in the LT8 rapid cutting settings. Give a nonnegative number."))
}

fn select(request: Mode, wall: f64, limit: f64, thin: f64) -> Mode {
    match request {
        Mode::Auto if wall <= thin => Mode::Both,
        Mode::Auto => Mode::Mark,
        Mode::Both if wall >= limit => Mode::Mark,
        Mode::Cut if wall >= limit => Mode::Off,
        other => other,
    }
}

/// TU226. Validate the old directions before any generated tilt can
/// replace them. The signed mismatch in turn is measured modulo a lap.
fn check_source(q: &CamPoint, can_lean: bool, tolerance: f64, limit: f64, index: usize) -> Result<(), String> {
    let turn = (turn_of(q.v) - q.a + 180.).rem_euclid(360.) - 180.;
    let lean = motion::lean(q).abs().to_degrees();
    if !(q.p.into_iter().all(f64::is_finite)
        && q.a.is_finite()
        && (length(q.v) - 1.).abs() <= 0.001
        && turn.abs() <= 0.01
        && round_to(lean, 1) <= limit
        && (lean <= tolerance || can_lean))
    {
        return Err(format!(
            "Cut {} has an invalid turn or tool direction before rapid cutting. Check the source CAM and tilt declarations.",
            index + 1
        ));
    }
    Ok(())
}

/// Apply the pass on a copy only when the target and part request it.
/// The original CAM and all sampling records remain available for comparison.
pub(crate) fn prepare<'a>(cam: &'a TubeCam, m: &Machine, target: &mut Target) -> Result<Cow<'a, TubeCam>, String> {
    let request = Mode::read(cam)?;
    let allowed = available(m, target);
    let mut report = Report::new(request, allowed);
    if !matches!(cam.part_kind, 100 | 101) && allowed && request != Mode::Off && !cam.contours.is_empty() {
        report.selected = select(request, cam.wall, param(m, "rRcMaxDepth", 15.)?, param(m, "rRcThreDepth", 6.)?);
    }
    if report.selected == Mode::Off {
        target.rapid = report;
        return Ok(Cow::Borrowed(cam));
    }
    if !target.cuts_3d {
        return Err(
            "Rapid cutting is enabled but this target forbids tilt. Check the target or choose rapid_cut=off.".into()
        );
    }
    let tol = param(m, "rRcTol", 0.1)?;
    let gain = param(m, "rRcMaxGain", 1.)?;
    let max = param(m, "rRcMaxAngle", 10.)?;
    let head = m.num("hardware", "dLunghezza", 250.);
    let reach = head + target.nozzle + target.extension + 1.;
    if !cam.wall.is_finite()
        || cam.wall <= 0.
        || gain <= 0.
        || max >= 90.
        || head <= 0.
        || !reach.is_finite()
        || reach <= 1.
    {
        return Err("Check the LT8 wall, head length, rapid cutting gain and maximum angle. Use positive lengths and gain and an angle below 90°.".into());
    }
    let mark = if report.selected == Mode::Cut { 0. } else { max.to_radians() };
    let cut = if report.selected == Mode::Mark { 0. } else { (tol / cam.wall).atan().min(max.to_radians()) };
    let span = |cap: f64| cap.sin() * reach * 2. / gain;
    report.cutting_limit_deg = cut.to_degrees();
    report.marking_limit_deg = mark.to_degrees();
    report.cutting_span_mm = span(cut);
    report.marking_span_mm = span(mark);
    if !span(cut).is_finite() || !span(mark).is_finite() {
        return Err("Rapid cutting has an invalid span. Check the target gain and reach.".into());
    }
    let tolerance = param(m, "dTolleranzaAngolareTilt", 0.5)?;
    let limit = param(m, "dAng_B3_max", 45.)?;
    let declared = cam.xz_min.abs().max(cam.xz_max.abs()) > tolerance;
    let mut revised = cam.clone();
    let mut points = vec![];
    let mut runs = vec![];
    for (index, c) in revised.contours.iter_mut().enumerate() {
        let bevel = c.xz_min.abs().max(c.xz_max.abs()) > tolerance;
        let marking = matches!(c.kind, geo::MARK | geo::WELD_CLEAN);
        let cap = if marking { mark } else { cut };
        let fixed = bevel || cap == 0.;
        if fixed {
            report.excluded_cuts.push(index + 1);
        }
        let first = points.len();
        for (j, f) in c.faces.iter_mut().enumerate() {
            for (k, q) in std::iter::once(&mut f.start).chain(f.points.iter_mut()).enumerate() {
                check_source(q, declared && bevel, tolerance, limit, index)?;
                points.push(Contact { point: q, cut: index, inside: j > 0 && k > 0 });
            }
        }
        if points.len() == first {
            return Err(format!("Cut {} needs a face before rapid cutting.", index + 1));
        }
        for sample in &cam.rapids[index].sampling {
            check_source(sample, declared && bevel, tolerance, limit, index)?;
        }
        runs.push(Run { first, last: points.len() - 1, mark: marking, cap, span: span(cap), fixed });
    }
    let groups = groups::collect(&points, &runs);
    let changed = motion::apply(&mut points, &runs, &groups, gain, reach)?;
    report.changed_groups = changed.groups;
    report.transitions = changed.bridges;
    report.effective = Mode::effective(changed.cuts, changed.marks);
    for (index, (old, new)) in cam.contours.iter().zip(&revised.contours).enumerate() {
        for (a, b) in old.faces.iter().zip(&new.faces) {
            for (before, after) in
                std::iter::once(&a.start).chain(&a.points).zip(std::iter::once(&b.start).chain(&b.points))
            {
                if before.v == after.v {
                    continue;
                }
                let lean = motion::lean(after).to_degrees().abs();
                if !lean.is_finite() || round_to(lean, 1) > limit || lean > runs[index].cap.to_degrees() + 0.05 {
                    return Err(format!(
                        "Rapid cutting exceeds the head or group limit on cut {}. Check the transition or choose rapid_cut=off.",
                        index + 1
                    ));
                }
                if angle_deg(before.v, after.v) > 0.000001 || (before.v[0] - after.v[0]).abs() > 1e-12 {
                    report.moved_points += 1;
                    report.max_lean_deg = report.max_lean_deg.max(lean);
                    if report.changed_cuts.last() != Some(&(index + 1)) {
                        report.changed_cuts.push(index + 1);
                    }
                }
            }
        }
        if changed.groups != 0 {
            let begin = &new.faces[0].start;
            let end = new
                .faces
                .last()
                .and_then(|f| f.points.last())
                .ok_or_else(|| format!("Cut {} has no final contact.", index + 1))?;
            revised.rapids[index].end = Some(begin.clone());
            revised.rapids[index + 1].start = Some(end.clone());
        }
    }
    // TU227: qualification of the model is separate from travel and process diagnostics.
    if report.moved_points > 0 {
        report.warning = Some("Estimated LT8 motion. Confirm with a paired rapid-cut program before use.");
    }
    target.rapid = report;
    Ok(Cow::Owned(revised))
}

impl Default for Report {
    fn default() -> Self {
        Self::new(Mode::Auto, false)
    }
}

#[cfg(test)]
pub(crate) mod tests;
