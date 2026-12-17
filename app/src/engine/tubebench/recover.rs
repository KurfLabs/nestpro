//! TU57–TU58. Recover the *entire* nominal part or give the first reason
//! to keep it in the original review. Never copy the source program into a job.
mod fit;
mod corners;
mod leads;
mod finishes;
mod mark_heights;
pub(super) mod repair;
mod measure;
pub(crate) mod preparation;
mod windows;
pub(super) mod study;
#[cfg(test)]
mod tests;

use super::{input::Input, nesting};
use crate::engine::{
    material,
    tube::{self, EndCut, Face, Feature, Kind, MarkJoins, On, Section, Shape, TubePart, V3},
    tubecam::{CamContour, CamPoint, face, geo},
    tubelt8, tubeprogram,
};
use fit::FIT;
use serde::Serialize;

const AXIS: f64 = 1e-5;
pub const NOTICE: &str = "Diagnostic drawing only. This may be mirrored. Do not use it to make a part. Straight leads, finishing spans and measured mark heights are optional. Tabs, machine settings, support data and programs stay with the original part.";

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Status {
    pub available: bool,
    pub paths: Vec<PathFit>,
    pub features: usize,
    pub comparison: Option<measure::Measure>,
    pub reason: Option<String>,
}

/// TU89. An individual path can agree even on a rejected design.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PathFit {
    pub cut: usize,
    pub role: &'static str,
    pub geometry: Option<String>,
    pub comparison: Option<measure::Measure>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Drawing {
    /// TL348. Drawing units do not change the scale of the recovered CAM.
    pub cad_inch: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flat_readings: Option<tube::precision::FlatReadings>,
    #[serde(rename="end_reading_counts",serialize_with="tube::readings::serialize_counts")]
    pub end_readings: tube::readings::Ends,
    pub end_corner_stations_mm: [Vec<f64>;2],
    pub round_end_returns: [Vec<crate::engine::tubelt8::ShoulderReturn>;2],
    pub round_end_gauges: [Vec<tube::readings::gauge::Gauge>;2],
    pub round_end_chords: [Vec<tube::readings::chords::Chord>;2],
    pub section: Section,
    pub length_mm: f64,
    pub ends: [EndCut; 2],
    pub features: Vec<Feature>,
    pub straight_leads: leads::Leads,
    pub finishes: finishes::Finishes,
    pub mark_heights: mark_heights::Marks,
    pub source_grade: String,
    pub notice: &'static str,
}

impl Drawing {
    /// Validate both the nominal preview and the named, graded job part.
    pub fn part(&self, name: &str, material: usize, grade: &str, qty: u32) -> Result<TubePart, String> {
        self.copy(name, material, grade, qty, false, false)
    }

    pub fn copy(&self, name:&str, material:usize, grade:&str, qty:u32, include_leads:bool, include_finishes:bool)->Result<TubePart,String>{
        if qty == 0 {
            return Err("Choose at least one copy of the tube part.".into());
        }
        let mut part = TubePart::new(name, material, grade, self.section.clone(), self.length_mm, qty)?;
        part.cad_inch = self.cad_inch;
        part.flat_readings = self.flat_readings;
        part.set_ends(self.ends.clone())?;
        part.end_readings = self.end_readings.clone();
        for f in &self.features {
            part.add_feature(f.clone())?;
        }
        if include_leads {
            self.straight_leads.apply(&mut part)?;
        }
        if include_finishes {
            self.finishes.apply(&mut part)?;
        }
        tubeprogram::check(&part)?;
        Ok(part)
    }
}

fn distance(a: V3, b: V3) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

fn product(g: &CamContour) -> Result<Vec<&CamPoint>, String> {
    product_with_gap(g, FIT)
}

fn product_with_gap(g: &CamContour, max_gap: f64) -> Result<Vec<&CamPoint>, String> {
    if g.half_bevel || g.trims_missing != 0 || g.joints != [0, 0] {
        return Err("Bevels, incomplete trims or joints need the original CAM.".into());
    }
    let mut points: Vec<&CamPoint> = Vec::new();
    let mut exit = false;
    for f in &g.faces {
        match f.kind {
            face::LEAD_POINT | face::LEAD_LINE | face::LEAD_ARC | face::LEAD_OUTSIDE if points.is_empty() => continue,
            face::EXIT_POINT | face::EXIT_OUTSIDE | face::EXIT_ALONG if !points.is_empty() => {
                exit = true;
                continue;
            }
            face::CUT if !exit => {}
            _ => return Err("An extra move, tab or interrupted path needs the original CAM.".into()),
        }
        if let Some(q) = points.last() {
            let gap = distance(q.p, f.start.p);
            if gap > max_gap {
                return Err(format!("The product faces do not meet. Their gap is {gap:.4} mm."));
            }
        }
        points.extend(&f.points);
    }
    if points.len() < 2 || points.iter().any(|p| p.v[0].abs() > AXIS || p.n[0].abs() > AXIS) {
        return Err("A short or tilted cut cannot be copied as a normal cut.".into());
    }
    if points[..points.len() - 1].iter().any(|p| p.laser == 2) {
        return Err("The cut switches off before the end. Review the original path.".into());
    }
    Ok(points)
}

fn end(s: &Section, g: &CamContour, x: f64, shaped: bool) -> Result<EndCut, String> {
    let kind = if s.shape.is_open() { geo::OPEN_EDGE } else { geo::TRIM };
    if g.kind != kind {
        return Err("The end cut does not follow this stock type.".into());
    }
    let path = product(g)?;
    if !shaped && path.iter().any(|q| (q.p[0] - x).abs() > FIT) {
        return Err("The end is not square at the drawing limit.".into());
    }
    let yz: Vec<_> = path.iter().map(|q| [q.p[1], q.p[2]]).collect();
    if fit::end(s, &yz) {
        if !shaped {
            return Ok(EndCut::default());
        }
        if s.shape.is_open() {
            return fit::copes(s, &path, x);
        }
        if let Some(e) = fit::radial(s, &path, x).or_else(|| fit::steps(s, &path, x)) {
            return Ok(e);
        }
    } else if !shaped || s.shape.is_open() {
        return Err("The cut does not follow the complete outside of the section once.".into());
    }
    fit::measured(s, &path, x)
}

// TU795. An interpolated chord is eligible only if the measured
// span boundaries regenerate every contact on the fitted lap.
fn round_chord(s: &Section, g: &CamContour, length: f64, right: bool) -> Option<EndCut> {
    if s.shape != Shape::Round || g.kind != geo::TRIM {
        return None;
    }
    product(g).ok()?;
    let vertices = tube::readings::chords::vertices(s, g)?;
    let mut e = fit::chord_lap(s, &vertices, if right { 0. } else { length }).ok()?;
    let [_, y, z] = vertices.first()?.p;
    let u = tube::profile::station(s, [y, z]);
    if u.min(s.perimeter() - u) > 1e-6 {
        e.start_at_mm = Some(u);
    }
    tube::readings::Edge::recover(s, length, right, &e, g).ok()??;
    Some(e)
}

/// TU259. Share only the end and start of consecutive marking spans.
/// An interior segment is real even if the line is very short.
fn mark_joins(g: &CamContour, points: &mut Vec<[f64; 2]>) -> Result<MarkJoins, String> {
    let mut joins = MarkJoins::default();
    let mut previous: Option<&CamPoint> = None;
    let mut read = 0;
    let mut written = 0;
    for face in g.faces.iter().filter(|f| f.kind == face::CUT) {
        let n = face.points.len();
        if n < 2 || distance(face.start.p, face.points[0].p) > 1e-7 {
            return Err("A mark span has no complete start. Check the original stroke.".into());
        }
        let end = read + n;
        if let Some(last) = previous {
            let first = &face.points[0];
            let (a, b) = (points[written - 1], points[read]);
            if (a[0] - b[0]).hypot(a[1] - b[1]) > 1e-7
                || distance(last.p, first.p) > 1e-7
                || distance(last.n, first.n) > AXIS
                || distance(last.v, first.v) > AXIS
                || face.start.laser != 0
                || first.laser != 0
                || last.laser != 0
            {
                return Err("Two mark spans need a gap or a restart. Keep the original stroke.".into());
            }
            joins.set(written, true);
            read += 1;
        }
        if face.points[1..].iter().any(|p| p.laser == 1) {
            return Err("A marking stroke restarts between its ends. Keep the original stroke.".into());
        }
        previous = face.points.last();
        points.copy_within(read..end, written);
        written += end - read;
        read = end;
    }
    points.truncate(written);
    Ok(joins)
}

fn feature(s: &Section, g: &CamContour, length: f64) -> Result<Feature, String> {
    let marking = g.kind == geo::MARK;
    if !marking && g.kind != geo::CLOSED {
        return Err(
            "Only closed features and continuous marks can be copied. Keep other open cuts in the source.".into()
        );
    }
    let path = product(g)?;
    let mut points = Vec::with_capacity(path.len());
    let on = if s.shape == Shape::Round {
        let r = s.width / 2.0;
        let mut angle = 0.0;
        let tool = path[0].v;
        let fixed = path.iter().all(|q| distance(tool, q.v) <= AXIS) && path.iter().any(|q| distance(tool, q.n) > AXIS);
        for (i, q) in path.iter().enumerate() {
            let [x, y, z] = q.p;
            let radius = y.hypot(z);
            let n = [0.0, y / radius, z / radius];
            if radius <= 0. || (radius - r).abs() > FIT || distance(n, q.n) > AXIS {
                return Err("The contact or normal is off the cylinder.".into());
            }
            if fixed {
                let u = tool[2] * y - tool[1] * z;
                if !marking && u.abs() >= r - s.wall
                    || y * tool[1] + z * tool[2] <= 0.
                    || (!marking && (crate::engine::tube::projection::wall(s, q.p, tool) - q.wall).abs() > FIT)
                {
                    return Err("The fixed head does not cut through the near wall as recorded.".into());
                }
                points.push([length - x, u]);
                continue;
            }
            if distance(n, q.v) > AXIS || (!marking && (q.wall - s.wall).abs() > FIT) {
                return Err("The cut needs a radial or a single fixed direction.".into());
            }
            let a = y.atan2(z);
            if i == 0 {
                angle = a;
            } else {
                angle += (a - angle).sin().atan2((a - angle).cos());
            }
            points.push([length - x, r * angle]);
        }
        if fixed { On::Projected((-tool[1]).atan2(tool[2]).to_degrees().rem_euclid(360.)) } else { On::Around(0.0) }
    } else {
        let f = s
            .shape
            .faces()
            .iter()
            .copied()
            .find(|f| distance(path[0].n, f.normal()) <= AXIS)
            .ok_or("The cut is not on a flat face of this section.")?;
        let n = f.normal();
        let half = if n[1] == 0.0 { s.height / 2.0 } else { s.width / 2.0 };
        let across = f.across();
        for q in path {
            let [x, y, z] = q.p;
            if distance(n, q.n) > AXIS || distance(n, q.v) > AXIS || (y * n[1] + z * n[2] - half).abs() > FIT {
                return Err("A cut changes face or direction. Review it as an original path.".into());
            }
            points.push([length - x, y * across[1] + z * across[2]]);
        }
        On::Face(f)
    };
    let first = points[0];
    let ([along, across], kind) = if marking {
        let joins = mark_joins(g, &mut points)?;
        let mid = |k: usize| {
            let (a, b) = points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q[k]), b.max(q[k])));
            (a + b) * 0.5
        };
        let centre = [mid(0), mid(1)];
        for q in &mut points {
            q[0] -= centre[0];
            q[1] -= centre[1];
        }
        if points.len() >= 3 {
            let a = points[0];
            let b = points.last_mut().unwrap();
            if (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-7 {
                *b = a;
            }
        }
        (centre, Kind::Mark { points, joins, heights: Default::default() })
    } else {
        let (centre, mut kind) = fit::feature(&points)
            .ok_or("No complete circle, rectangle or slot fits this path. Review the original shape.")?;
        if matches!(on, On::Face(_)) && let Some(refined) = fit::cap_direction(&points, centre, &kind) {
            kind = refined;
        }
        (centre, kind)
    };
    let local = [first[0] - along, first[1] - across];
    let (on, across) = match on {
        On::Around(_) => (On::Around((-2.0 * across / s.width).to_degrees().rem_euclid(360.0)), 0.0),
        other => (other, across),
    };
    let mut f = Feature { along, across, kind, on, finish: None, lead: None, entry_angle: None, tabs: None };
    if !marking {
        // TU143. Recover just the bearing of the first product point.
        // Regenerate the actual entry on the fitted shape and its own lead.
        let (auto, _) = crate::engine::tube::entry::approach(&f, 1.)?;
        // TU298. On projected circles a short offset from the guide
        // grid can place a breakpoint on either side of the entry.
        // TU480. Keep the actual bearing down to the drawing edge tolerance.
        // A very small departure can still decide the sign of a half turn.
        let entry_tol = if matches!((on, &f.kind), (On::Projected(_), Kind::Hole { .. })) { 1e-8 } else { FIT };
        if (local[0] - auto[0]).hypot(local[1] - auto[1]) > entry_tol {
            f.entry_angle = Some(local[1].atan2(local[0]).to_degrees().rem_euclid(360.));
        }
    }
    Ok(f)
}

fn recover(
    input: &Input<'_>,
    check: &nesting::Check,
    paths: &mut Vec<PathFit>,
    mut repairs: Option<&mut repair::Draft<'_>>,
) -> Result<(Drawing, measure::Measure), String> {
    if check.status != "match" {
        return Err(check.error.clone().unwrap_or_else(|| "Choose a BPF with matching part nesting and CAM.".into()));
    }
    let n = check.record.as_ref().ok_or("Missing nesting record.")?;
    let c = &input.cam;
    if c.contours.iter().any(|g| g.option(23).is_some_and(|v| v != 0.)) {
        return Err("The program unloads intermediate pieces. Keep the original sequence or separate the pieces before copying a drawing.".into());
    }
    if c.contours.iter().any(crate::lt8::compensation::supplied) {
        return Err("A CAM kerf setting can change the saved outline. Export the nominal drawing before making an editable copy.".into());
    }
    if crate::lt8::options::on(c, 11) || crate::lt8::options::on(c, 33) {
        return Err("A stock trim program or a CAM-compensated part is not a nominal drawing.".into());
    }
    if c.x_min_iso.abs() > FIT
        || c.length <= 0.0
        || c.length > 100_000.0
        || c.contours.len() > 514
        || c.dim_x.max(c.dim_y) > 10_000.0
        || c.second_wall != 0.0
        || c.cam_inch
        || input.offsets.applied
    {
        return Err("Choose an unshifted, single-wall metric part within the drawing limits.".into());
    }
    // TU303. A measured stock outline can contradict a nominal
    // section even when the display border and program match.
    if let Some(e) = &input.stock_geometry.outline.error {
        return Err(format!("Resolve the stock outline before copying this part. {e}"));
    }
    let section = tubelt8::section(c)?;
    if (section.height - c.dim_y).abs() > FIT && !(section.shape == Shape::Round && c.dim_y == 0.0) {
        return Err("The outside section sizes do not agree.".into());
    }
    if n.start.cut == n.separation.cut || n.separation.cut.is_none() {
        return Err("The start and separation need distinct cut references.".into());
    }
    let mut features = Vec::new();
    let mut straight_leads = leads::Leads::default();
    let mut finishes = finishes::Finishes::default();
    let mut mark_heights = mark_heights::Marks::default();
    let mut ends: [EndCut; 2] = Default::default();
    let mut end_readings: tube::readings::Ends = Default::default();
    let mut work = measure::MAX_PAIRS;
    let mut totals = measure::Measure::default();
    let blank = TubePart::new("Preview", material::UNRESOLVED, "", section.clone(), c.length, 1)?;
    for (i, g) in c.contours.iter().enumerate() {
        let cut = Some(i + 1);
        let separation = cut == n.separation.cut;
        let start = cut == n.start.cut;
        let role = if separation {
            "separation"
        } else if start {
            "start"
        } else if g.kind == geo::MARK {
            "mark"
        } else if windows::is_split(g) {
            "scrap-split"
        } else if g.kind == geo::CLOSED {
            "feature"
        } else {
            "open"
        };
        let mut candidate = || -> Result<(String, Vec<crate::engine::tube::CutPoint>), String> {
            let mut p = blank.clone();
            if start || separation {
                let x = if start { c.length } else { 0. };
                let shaped = if start { c.end_right == 2 } else { c.end_left == 2 };
                let matched = end(&section, g, x, shaped).or_else(|original| {
                    if shaped { round_chord(&section, g, c.length, separation).ok_or(original) } else { Err(original) }
                });
                let mut readings = None;
                let mut e = if let Some((e, edge)) = repairs
                    .as_deref_mut()
                    .filter(|_| shaped)
                    .and_then(|r| r.posted(&section, g, c.length, separation, i + 1))
                {
                    readings = Some(edge);
                    e
                } else {
                    match (matched, repairs.as_deref_mut()) {
                        (Err(_), Some(r)) if shaped => repair::end(&section, g, x, i + 1, &mut r.changes)?,
                        (normal, _) => normal?,
                    }
                };
                // TU137. Dimension the start at the first product contact.
                // Leads, exit paths and tool settings are not drawing data.
                if readings.is_none() && !section.shape.is_open() {
                    e.corner_run_mm = corners::run(&section, &e, g);
                    let [entry_x, y, z] = g
                        .faces
                        .iter()
                        .find(|f| f.kind == face::CUT)
                        .and_then(|f| f.points.first())
                        .ok_or("Missing the first contact on the end.")?
                        .p;
                    let u = crate::engine::tube::profile::station(&section, [y, z]);
                    if u.min(section.perimeter() - u) > 1e-6 {
                        e.start_at_mm = Some(u);
                        if e.profile.is_some() && p.set_end(separation, e.clone()).is_err() {
                            // TU138. A returned edge can cross this station
                            // more than once. Require the measured depth too.
                            e.start_setback_mm = Some((entry_x - x).abs());
                        }
                    } else if !separation && e.is_square() {
                        e.start_at_mm = Some(0.);
                    }
                }
                p.set_end(separation, e.clone())?;
                let side = usize::from(separation);
                p.end_readings[side] = if readings.is_some() {
                    readings
                } else {
                    tube::readings::Edge::recover(&section, c.length, separation, &e, g)?
                };
                if section.shape.is_open()
                    && p.end_readings[side].is_some()
                    && tubelt8::check_chamfer_guides(&p, separation).is_err()
                {
                    p.end_readings[side] = None;
                }
                end_readings[side] = p.end_readings[side].take();
                ends[usize::from(separation)] = e.clone();
                let name = if e.coped() {
                    "cope"
                } else if e.radial {
                    "radial-mitre"
                } else if e.profile.is_some() {
                    "end-profile"
                } else if e.stepped() {
                    match e.steps[0].unwrap().kind {
                        crate::engine::tube::StepKind::Tongue => "tongue",
                        crate::engine::tube::StepKind::Notch => "end-notch",
                    }
                } else {
                    "square-end"
                };
                Ok((name.into(), crate::engine::tube::end_path(&p, separation)))
            } else {
                let f = if windows::is_split(g) {
                    windows::split(&section, g, c.length)?
                } else {
                    feature(&section, g, c.length).or_else(|e| {
                        if g.kind == geo::CLOSED && windows::candidate(&section, g) {
                            windows::opening(&section, g, c.length)
                        } else {
                            Err(e)
                        }
                    })?
                };
                let mode = match f.on {
                    On::Face(_)
                        if section.shape.is_open() && crate::engine::tube::contour::crosses_corner(&section, &f) =>
                    {
                        "heel"
                    }
                    On::Face(_) if crate::engine::tube::contour::crosses_corner(&section, &f) => "corner",
                    On::Face(_) => "flat",
                    On::Around(_) => "wrapped",
                    On::Projected(_) => "projected",
                };
                let name = format!("{mode}-{}", f.kind.key());
                p.add_feature(f)?;
                let path = crate::engine::tube::cut_path(&p, 0);
                straight_leads.collect(&section, g, &p.features[0], features.len() + 1, c.length);
                finishes.collect(&section, g, &p.features[0], features.len() + 1, i + 1, c.length);
                mark_heights.collect(&section, g, &p.features[0], features.len() + 1, i + 1, c.length);
                features.push(p.features.remove(0));
                Ok((name, path))
            }
        };
        let mut report = PathFit { cut: i + 1, role, geometry: None, comparison: None, reason: None };
        match candidate().and_then(|(name, points)| {
            report.geometry = Some(name);
            measure::Measure::compare(c.length, g, &points, &mut work)
        }) {
            Ok(m) => {
                totals.add(&m);
                report.comparison = Some(m);
            }
            Err(reason) => report.reason = Some(reason),
        }
        paths.push(report);
    }
    if let Some((cut, reason)) = paths.iter().find_map(|p| p.reason.as_ref().map(|reason| (p.cut, reason))) {
        return Err(format!("Cut {cut}. {reason}"));
    }
    let flat_readings = tube::precision::FlatReadings::recover(&section, &c.envelope, &c.contours);
    let end_corner_stations_mm = tube::readings::corner_stations(&section, &ends, &end_readings);
    let round_end_returns = crate::engine::tubelt8::shoulder_returns(&section, c.length, &ends, &end_readings);
    let round_end_chords = tube::readings::chords::summaries(&section, c.length, &ends, &end_readings);
    let d = Drawing {
        cad_inch: c.cad_inch,
        flat_readings,
        round_end_gauges: tube::readings::gauge::summaries(&end_readings),
        end_readings,
        end_corner_stations_mm,
        round_end_returns,
        round_end_chords,
        section,
        length_mm: c.length,
        ends,
        features,
        straight_leads,
        finishes,
        mark_heights,
        source_grade: c.material.clone(),
        notice: NOTICE,
    };
    d.part("Preview", material::UNRESOLVED, "", 1)?;
    Ok((d, totals))
}

pub(super) fn inspect(
    input: &Input<'_>,
    check: &nesting::Check,
    profile: &super::profile::Check,
) -> (Status, Option<Drawing>) {
    if let Some(e) = &input.cam.frame_check.error {
        let reason = Some(format!("Check the saved path before copying this part. {e}"));
        return (Status { reason, ..Default::default() }, None);
    }
    if let Some(e) = &profile.error {
        let reason = Some(format!("Resolve the stock profile before copying this part. {e}"));
        return (Status { reason, ..Default::default() }, None);
    }
    let mut paths = vec![];
    match recover(input, check, &mut paths, None) {
        Ok((d, comparison)) => (
            Status { paths, available: true, features: d.features.len(), comparison: Some(comparison), reason: None },
            Some(d),
        ),
        Err(reason) => (Status { paths, reason: Some(reason), ..Default::default() }, None),
    }
}
