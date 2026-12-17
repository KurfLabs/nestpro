//! TL330–338, TU362–370. Relate each end to the actual cut and the
//! three records that refer to it. Build an independent, in-memory
//! nesting record for new work and re-read it before reporting a pass.
use super::{Node, TubeCam, WINDOW, bpf, child, number, profile, tubecam};
use serde::Serialize;
use tubecam::geo;

mod allowance;
mod draft;
mod fit;
pub use fit::Fit;
mod saved;
#[cfg(test)]
mod tests;
pub(in crate::engine) use saved::resolve;

// TL330, TL482. These are the treatments recovered when the
// target supplies only a part type. Type 3 loses the start detail.
const FALLBACK_ENDS: [(i64, i64); 5] = [(3, 1), (2, 1), (2, 2), (1, 1), (3, 2)];
const UNRESOLVED: i64 = 99;

/// TL481, TU846. Classify from the two actual treatments. A shaped
/// separation with its own start uses type 3 for either start cut.
/// A new part still needs a physical separation.
pub(in crate::engine) fn inferred(start: i64, separation: i64) -> i64 {
    match (start, separation) {
        (3, 1) => 1,
        (2, 1) => 2,
        (1 | 2, 2) => 3,
        (1, 1) => 4,
        (3, 2) => 5,
        _ => UNRESOLVED,
    }
}

fn label(n: i64) -> &'static str {
    match n {
        1 => "square",
        2 => "shaped",
        3 => "supplied",
        _ => "unknown",
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Report {
    pub status: &'static str,
    pub origin: &'static str,
    pub recorded_type: i64,
    pub part_type: i64,
    pub expected_type: Option<i64>,
    /// TU847. Keep the two explicit treatments for this pairing.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub type_alone_loses_start: bool,
    pub index_checked: bool,
    pub nesting_checked: bool,
    pub drawing_mm: f64,
    pub geometry_mm: [f64; 2],
    pub cut_limits_mm: [f64; 2],
    pub span_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plane_limits_mm: Option<[f64; 2]>,
    pub header_fields: usize,
    pub packed_bytes: usize,
    pub packed_match: Option<bool>,
    pub start: End,
    pub separation: End,
    pub issue: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct End {
    pub treatment: &'static str,
    pub end_type: i64,
    pub cut: Option<usize>,
    pub limits_mm: [f64; 2],
    pub angle_deg: Option<f64>,
    pub saved_angle_deg: Option<f64>,
    /// TL480. Keep the calculated values for inspection when the
    /// nesting record contains just two limits and no degree table.
    pub limits_only: bool,
    /// Sparse [whole degree, mm] series. Use runs for the occupied
    /// sectors. There are no cutting points across an open gap.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub profile: Vec<(usize, f64)>,
    /// TL479. When tilted, these rows share the exact keys of the X
    /// series, including zeroes. Omit the list on a straight tool path.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub profile_tilt_deg: Vec<(usize, f64)>,
    pub tilted_degrees: usize,
    pub peak_tilt_deg: f64,
    pub max_shift_mm: f64,
    pub max_angle_error_deg: f64,
    // TU849. Compare neighbours at the original precision, before
    // rounding or collapsing repeated positions for the file.
    #[serde(skip)]
    stations: Option<Box<profile::Positions>>,
    pub positions: usize,
    pub runs: Vec<[usize; 2]>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recorded_profile: Vec<(usize, f64)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recorded_tilt_deg: Vec<(usize, f64)>,
    pub saved_rows: usize,
    pub equal_degrees: usize,
    pub equal_rows: usize,
    pub max_error_mm: f64,
    pub common: Option<Common>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Common {
    #[serde(skip)]
    code: String,
    pub mode: i64,
    pub angle_deg: f64,
    pub gain_mm: f64,
    pub normal_offset_mm: f64,
    pub axial_offset_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geometry: Option<allowance::Geometry>,
}

/// TL336. Compare the two independently rounded records separately
/// from physical distances. Retain a distinction at the last digit.
pub(super) fn six(x: f64) -> f64 {
    if x == 0. || !x.is_finite() {
        return x;
    }
    // TL336. Take the first 17 significant digits, then round the
    // seventh digit away from zero at a tie. Rounding the binary value
    // directly can lose a final digit at a half step.
    let text = format!("{:.16e}", x.abs());
    let Some((digits, power)) = text.split_once('e') else { return x };
    let mut d = digits.bytes().filter(|ch| ch.is_ascii_digit()).map(|v| u32::from(v - b'0'));
    let mut mantissa = d.by_ref().take(6).fold(0u32, |k, v| 10 * k + v);
    if d.next().is_some_and(|v| v >= 5) {
        mantissa += 1
    }
    let Ok(power) = power.parse::<i32>() else { return x };
    format!("{mantissa}e{}", power - 5).parse::<f64>().unwrap_or(x).copysign(x)
}
fn turn(a: f64) -> f64 {
    if a == 0. {
        return a;
    }
    let x = a.rem_euclid(360.);
    if x == 360. { 0. } else { x }
}
fn difference(a: f64, b: f64) -> f64 {
    (a - b + 180.).rem_euclid(360.) - 180.
}

impl End {
    fn new(cam: &TubeCam, high: bool) -> Self {
        let kind = if high { cam.end_right } else { cam.end_left };
        let cut = if high { (kind != 3).then_some(1) } else { Some(cam.contours.len()) };
        Self { treatment: label(kind), end_type: kind, cut, ..Default::default() }
    }
    fn derive(&mut self, cam: &TubeCam, high: bool) -> Result<(), String> {
        let at = if high { cam.x_max_iso } else { cam.x_min_iso };
        let Some(i) = self.cut else {
            // TL338. A single separation may also supply the initial
            // signed zero. In other cases a supplied edge starts at 0.
            let negative = cam.contours.len() == 1
                && cam.contours[0]
                    .faces
                    .first()
                    .and_then(|f| f.points.first())
                    .is_some_and(|p| p.v[1] == 0. && p.v[1].is_sign_negative());
            self.angle_deg = Some(if negative { -0. } else { 0. });
            self.limits_mm = [cam.x_max_geo; 2];
            return Ok(());
        };
        let g = i.checked_sub(1).and_then(|k| cam.contours.get(k)).ok_or("Missing end cut.")?;
        if !matches!(g.kind, geo::TRIM | geo::OPEN_EDGE) {
            return Err(format!("Cut {i} is not an end cut. Check the end references."));
        }
        let point = if high {
            g.faces.first().and_then(|f| f.points.first())
        } else {
            g.faces.last().and_then(|f| f.points.last())
        }
        .ok_or("Missing end contact.")?;
        let [_, y, z] = point.v;
        if !y.is_finite() || !z.is_finite() || y.hypot(z) < 1e-8 {
            return Err(format!("Cannot determine the head position at cut {i}."));
        }
        // TL333. This machine angle is opposite the direction in which
        // the end profile is indexed. Use the tool even on a flat.
        self.angle_deg = Some(turn(y.atan2(z).to_degrees()));
        let (lo, hi) = (g.xmin, g.xmax);
        if !lo.is_finite() || !hi.is_finite() || lo > hi || ((if high { hi } else { lo }) - at).abs() > WINDOW {
            return Err(format!("Cut {i} does not reach the programmed limit."));
        }
        if self.treatment == "square" {
            if hi - lo > WINDOW {
                return Err(format!("Cut {i} has different X positions on a square end."));
            }
            if !g.xmin_geo.is_finite()
                || !g.xmax_geo.is_finite()
                || g.xmin_geo > g.xmax_geo
                || g.xmax_geo - g.xmin_geo > WINDOW
            {
                return Err(format!("Check the geometry of square cut {i}."));
            }
            self.limits_mm = [g.xmin_geo, g.xmax_geo];
            return Ok(());
        }
        let projection = profile::project(g, high, cam.wall, true)?;
        self.max_shift_mm = projection.max_shift_mm;
        let projection = projection.positions;
        self.positions = projection.iter().flatten().count();
        if self.positions == 0 {
            return Err("No angular positions on a shaped end.".into());
        }
        let mut last = None;
        let mut in_run = false;
        let (mut a, mut b) = (f64::INFINITY, f64::NEG_INFINITY);
        for (degree, x) in projection.into_iter().enumerate() {
            let Some(profile::Station { x, tilt }) = x else {
                in_run = false;
                continue;
            };
            if !x.is_finite() {
                return Err("Invalid contact on a shaped end.".into());
            }
            a = a.min(x);
            b = b.max(x);
            if !in_run {
                in_run = true;
                self.runs.push([degree, degree])
            }
            if let Some(range) = self.runs.last_mut() {
                range[1] = degree
            }
            let angle = six(tilt * 180. / std::f64::consts::PI);
            self.tilted_degrees += usize::from(angle != 0.);
            self.peak_tilt_deg = self.peak_tilt_deg.max(angle.abs());
            let rounded = (six(x), angle);
            if last != Some(rounded) {
                self.profile.push((degree, rounded.0));
                self.profile_tilt_deg.push((degree, rounded.1));
                last = Some(rounded)
            }
        }
        if self.tilted_degrees == 0 {
            self.profile_tilt_deg.clear();
        }
        self.stations = Some(Box::new(projection));
        self.limits_mm = [a, b];
        self.limits_only = b - a <= 0.1;
        Ok(())
    }
    fn tilt_at_row(&self, degree: usize) -> f64 {
        self.profile_tilt_deg.binary_search_by_key(&degree, |p| p.0).map_or(0., |k| self.profile_tilt_deg[k].1)
    }

    fn record_rows(&self) -> usize {
        if self.limits_only { 0 } else { self.profile.len() }
    }

    pub fn exact_rows(&self) -> bool {
        self.saved_rows == self.record_rows() && self.equal_rows == self.saved_rows
    }
}

impl Report {
    fn new(cam: &TubeCam, recorded_type: i64, origin: &'static str) -> Self {
        let expected = inferred(cam.end_right, cam.end_left);
        Self {
            part_type: cam.part_kind,
            recorded_type,
            origin,
            status: "review",
            expected_type: (expected != UNRESOLVED).then_some(expected),
            type_alone_loses_start: cam.part_kind == 3 && (cam.end_right, cam.end_left) == (1, 2),
            drawing_mm: cam.length,
            geometry_mm: [cam.x_min_geo, cam.x_max_geo],
            cut_limits_mm: [cam.x_min_iso, cam.x_max_iso],
            span_mm: six(six(cam.x_max_geo) - six(cam.x_min_geo)),
            start: End::new(cam, true),
            separation: End::new(cam, false),
            ..Default::default()
        }
    }
    fn derive(&mut self, cam: &TubeCam) -> Result<(), String> {
        if cam.cam_inch {
            return Err("Use metric CAM for the end record check.".into());
        }
        if !self
            .geometry_mm
            .into_iter()
            .chain(self.cut_limits_mm)
            .chain([self.span_mm, self.drawing_mm])
            .all(|v| v.is_finite())
            || self.drawing_mm <= 0.
            || self.geometry_mm[0] > self.geometry_mm[1]
            || self.cut_limits_mm[0] > self.cut_limits_mm[1]
        {
            return Err("Check the length and limits of the two ends.".into());
        }
        if self.start.cut == self.separation.cut {
            return Err("An explicit start and separation need two different cuts.".into());
        }
        self.start.derive(cam, true)?;
        self.separation.derive(cam, false)?;
        if let Some(expected) = self.expected_type {
            if self.part_type != expected {
                return Err(format!(
                    "Type {} disagrees with the two end treatments. Check the end cuts and export the source again. Expected type {expected}.",
                    self.part_type
                ));
            }
        } else {
            return Err(format!(
                "No confirmed type for a {} start and {} separation. Check the drawing orientation and the start in the original system.",
                self.start.treatment, self.separation.treatment
            ));
        }
        Ok(())
    }
    pub fn complete(&self) -> bool {
        matches!(self.status, "estimated" | "match")
    }
    pub fn description(&self) -> String {
        let code = if self.part_type == UNRESOLVED { "unresolved".to_owned() } else { self.part_type.to_string() };
        format!("Type {code} · {} start · {} separation", self.start.treatment, self.separation.treatment)
    }
}

/// TU369. Keep exact row matches separate from coverage of physical
/// positions and from agreement of the two end codes.
#[derive(Debug, Default, Serialize)]
pub struct Totals {
    pub complete: usize,
    pub by_type: std::collections::BTreeMap<i64, usize>,
    pub fallback: usize,
    pub header_fields: usize,
    pub packed_compared: usize,
    pub packed_matched: usize,
    pub packed_bytes: usize,
    pub common_ends: usize,
    pub common_shaped: usize,
    pub common_compared: usize,
    pub common_consistent: usize,
    pub nominal_gain_matches: usize,
    pub nominal_axial_matches: usize,
    pub angles: usize,
    pub shaped_ends: usize,
    pub limits_only_ends: usize,
    pub tilted_ends: usize,
    pub tilted_degrees: usize,
    pub max_angle_error_deg: f64,
    pub max_shift_mm: f64,
    pub occupied_degrees: usize,
    pub recorded_rows: usize,
    pub estimated_rows: usize,
    pub equal_degrees: usize,
    pub equal_rows: usize,
    pub exact_profiles: usize,
    pub max_error_mm: f64,
}
impl Totals {
    pub(in crate::engine::tubebench) fn add(&mut self, c: &Report) {
        self.header_fields += c.header_fields;
        self.packed_compared += usize::from(c.packed_match.is_some());
        self.packed_matched += usize::from(c.packed_match == Some(true));
        self.packed_bytes += c.packed_bytes;
        if c.status != "match" {
            return;
        }
        self.complete += 1;
        *self.by_type.entry(c.part_type).or_default() += 1;
        self.fallback += usize::from(c.origin == "target");
        for end in [&c.start, &c.separation] {
            self.angles += usize::from(end.saved_angle_deg.is_some());
            self.common_ends += usize::from(end.common.is_some());
            if let Some(c) = &end.common {
                self.common_shaped += usize::from(c.mode == 3);
                if let Some(g) = &c.geometry {
                    self.common_compared += 1;
                    self.common_consistent += usize::from(g.consistent);
                    self.nominal_gain_matches += usize::from(g.nominal_gain_error_mm <= 0.00001);
                    self.nominal_axial_matches += usize::from(g.nominal_axial_error_mm <= 0.00001);
                }
            }
            if end.positions > 0 {
                self.shaped_ends += 1;
                self.occupied_degrees += end.positions;
                self.recorded_rows += end.saved_rows;
                self.limits_only_ends += usize::from(end.limits_only);
                self.tilted_ends += usize::from(end.tilted_degrees > 0);
                self.tilted_degrees += end.tilted_degrees;
                self.max_angle_error_deg = self.max_angle_error_deg.max(end.max_angle_error_deg);
                self.max_shift_mm = self.max_shift_mm.max(end.max_shift_mm);
                self.estimated_rows += end.record_rows();
                self.equal_degrees += end.equal_degrees;
                self.equal_rows += end.equal_rows;
                self.exact_profiles += usize::from(!end.limits_only && end.exact_rows());
                self.max_error_mm = self.max_error_mm.max(end.max_error_mm);
            }
        }
    }
}
