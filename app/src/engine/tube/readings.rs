//! TL380–384, TU496–512. Surveyed positions belong to the drawing.
//! They carry no feeds, commands, directions, setup values or restart
//! decisions. The new cut determines which readings apply.
use super::{EndCut, Face, Section, Shape, TubePart, V3, dist, dot, radial, sub};
use crate::engine::tubecam::{CamContour, face};
use crate::engine::tubelt8::shoulders::{self, Grid};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;

mod chamfer;
pub(crate) mod chords;
mod corner;
pub(crate) mod gauge;
mod round;
pub use corner::stations as corner_stations;

const RANGE: f64 = 0.001;
const MAX_READINGS: usize = 4096;
const WORK: usize = 4_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Place {
    Start,
    Interior,
    End,
}
fn place(index: usize, count: usize) -> Place {
    if index == 0 {
        Place::Start
    } else if index + 1 == count {
        Place::End
    } else {
        Place::Interior
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Reading {
    // None identifies a curved surface between flats or a round tube.
    wall: Option<Face>,
    place: Place,
    position_mm: V3,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    basis: String,
    readings: Vec<Reading>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    grids: Vec<Grid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    gauges: Vec<gauge::Gauge>,
}

pub type Ends = [Option<Arc<Edge>>; 2];
pub fn empty(values: &Ends) -> bool {
    values.iter().all(Option::is_none)
}
pub fn counts(values: &Ends) -> [usize; 2] {
    values.each_ref().map(|e| e.as_ref().map_or(0, |r| r.readings.len()))
}
pub fn serialize_counts<S: serde::Serializer>(values: &Ends, serializer: S) -> Result<S::Ok, S::Error> {
    counts(values).serialize(serializer)
}

fn wall(n: V3) -> Option<Face> {
    Face::ALL.into_iter().find(|f| dist(n, f.normal()) < 1e-6)
}
fn supported(s: &Section, e: &EndCut) -> bool {
    matches!(s.shape, Shape::Square | Shape::Rectangular)
        && (e.radial || (s.corner_radius() == 0. && e.profile.is_some()))
}
// TU508–509. Work from the nominal corner centre. A recorded
// contact can be just off the true arc but still radial to it.
fn rounded(s: &Section, p: V3) -> Option<V3> {
    let r = s.corner_radius();
    if r <= 0. {
        return None;
    }
    let dy = (p[1].abs() - (s.width * 0.5 - r)).max(0.);
    let dz = (p[2].abs() - (s.height * 0.5 - r)).max(0.);
    let radius = dy.hypot(dz);
    if radius == 0. || (radius - r).abs() > RANGE {
        return None;
    }
    Some([0., dy.copysign(p[1]) / radius, dz.copysign(p[2]) / radius])
}

impl Reading {
    fn on_stock(&self, s: &Section, length: f64) -> bool {
        let [x, y, z] = self.position_mm;
        (-1e-6..=length + 1e-6).contains(&x)
            && y.abs() <= s.width * 0.5 + RANGE
            && z.abs() <= s.height * 0.5 + RANGE
            && if s.corner_radius() > 0. {
                rounded(s, self.position_mm).is_some_and(|v| wall(v) == self.wall)
            } else {
                self.wall.is_some_and(|w| (dot(self.position_mm, w.normal()) - s.face_out(w)).abs() <= RANGE)
            }
    }
}

fn basis(s: &Section, length: f64, right: bool, end: &EndCut, readings: &[Reading]) -> Result<String, String> {
    let bytes =
        serde_json::to_vec(&(s, length, right, end, readings)).map_err(|_| "Check the imported end dimensions.")?;
    Ok(Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect())
}

/// TU677. Two measurements belonging to separate straights on one
/// plane. They may or may not represent exactly the same point.
#[derive(Clone, Copy)]
pub(in crate::engine) struct Break {
    pub normal: V3,
    pub end: V3,
    pub start: V3,
}

impl Edge {
    // TU746. Only the observed entry and two or four closing positions.
    // The grids contain two choices on each shoulder-to-shoulder arc.
    pub(in crate::engine) fn shoulders(&self) -> (Vec<V3>, &[Grid]) {
        (self.readings.iter().map(|r| r.position_mm).collect(), &self.grids)
    }

    fn fingerprint(&self, s: &Section, length: f64, right: bool, end: &EndCut) -> Result<String, String> {
        let plain = basis(s, length, right, end, &self.readings)?;
        if !self.gauges.is_empty() {
            let bytes = serde_json::to_vec(&(plain, &self.gauges)).map_err(|_| "Check the measured end gauges.")?;
            return Ok(Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect());
        }
        if self.grids.is_empty() {
            return Ok(plain);
        }
        let bytes = serde_json::to_vec(&(plain, &self.grids)).map_err(|_| "Check the round shoulder readings.")?;
        Ok(Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect())
    }

    /// TL438, TU710. A repeated entry can hide a short interval
    /// at the beginning of a curved run. Require independent, unique
    /// readings on this wall for all three roles.
    pub(in crate::engine) fn first_fraction(&self, a: V3, b: V3, n: V3) -> Option<f64> {
        let w = wall(n)?;
        let read = |place| {
            let mut near =
                self.readings.iter().filter(|r| r.place == place && r.wall == Some(w) && dist(a, r.position_mm) < 1e-7);
            let p = near.next()?.position_mm;
            near.next().is_none().then_some(p)
        };
        let start = read(Place::Start)?;
        let end = read(Place::End)?;
        let tip = read(Place::Interior)?;
        let long = dist(a, b);
        let short = dist(start, tip);
        let forward = dot(sub(b, a), sub(tip, start));
        if !long.is_finite()
            || long < 0.001
            || dist(a, start) > 1e-9
            || dist(start, end) > 1e-9
            || short < 1e-9
            || forward < 0.99 * long * short
        {
            return None;
        }
        Some(forward / (long * long))
    }

    /// TU678. Only pair unique neighbours in both directions. No
    /// interior reading can stand in for a second end of a run.
    pub(in crate::engine) fn breaks(&self) -> Result<Vec<Break>, String> {
        let rows = &self.readings;
        if rows.len() > MAX_READINGS {
            return Err("Too many end measurements. Clear the readings or simplify the end.".into());
        }
        let mut work = WORK;
        let mut neighbour = |r: &Reading, need: Place| -> Result<Option<usize>, String> {
            let a = rows.partition_point(|t| t.position_mm[0] < r.position_mm[0] - RANGE);
            let b = rows.partition_point(|t| t.position_mm[0] <= r.position_mm[0] + RANGE);
            work = work
                .checked_sub(b - a)
                .ok_or("Too many overlapping end positions. Clear the readings or simplify the end.")?;
            let mut near = (a..b).filter(|&i| {
                let q = &rows[i];
                q.place == need && q.wall == r.wall && dist(r.position_mm, q.position_mm) < RANGE
            });
            Ok(near.next().filter(|_| near.next().is_none()))
        };
        let mut out = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            if r.place == Place::End
                && let Some(w) = r.wall
                && let Some(k) = neighbour(r, Place::Start)?
                && neighbour(&rows[k], Place::End)? == Some(i)
            {
                out.push(Break { normal: w.normal(), end: r.position_mm, start: rows[k].position_mm });
            }
        }
        Ok(out)
    }

    /// TU496. Only positions on the fitted product edge are drawing
    /// measurements. Two faces can have distinct readings at one join.
    pub(in crate::engine) fn recover(
        s: &Section,
        length: f64,
        right: bool,
        end: &EndCut,
        g: &CamContour,
    ) -> Result<Option<Arc<Self>>, String> {
        if s.shape.is_open() {
            return chamfer::recover(s, length, right, end, g);
        }
        if s.shape == Shape::Round && end.stepped() {
            let Some((stops, grids)) = shoulders::recover(s, length, right, end, g) else { return Ok(None) };
            let readings = stops
                .into_iter()
                .enumerate()
                .map(|(i, p)| Reading {
                    wall: None,
                    place: if i == 0 { Place::Start } else { Place::End },
                    position_mm: p,
                })
                .collect();
            let mut edge = Self { basis: String::new(), readings, grids, gauges: Vec::new() };
            edge.basis = edge.fingerprint(s, length, right, end)?;
            return Ok(Some(Arc::new(edge)));
        }
        if s.shape == Shape::Round && end.profile.is_some() {
            return chords::recover(s, length, right, end, g);
        }
        if s.shape == Shape::Round {
            return round::recover(s, length, right, end, g);
        }
        if corner::supported(s, end) {
            return corner::recover(s, length, right, end, g);
        }
        if !supported(s, end) {
            return Ok(None);
        }
        let mut readings = Vec::new();
        for f in g.faces.iter().filter(|f| f.kind == face::CUT) {
            for (i, q) in f.points.iter().enumerate() {
                let wall = if s.corner_radius() > 0. {
                    let Some(axis) = rounded(s, q.p) else { continue };
                    if !q.n.iter().all(|x| x.is_finite()) || dist(axis, q.n) > 1e-6 {
                        continue;
                    }
                    wall(axis)
                } else {
                    let Some(w) = wall(q.n) else { continue };
                    Some(w)
                };
                let reading = Reading { wall, place: place(i, f.points.len()), position_mm: q.p };
                if reading.on_stock(s, length) {
                    if readings.len() == MAX_READINGS {
                        return Err(format!(
                            "This end has more than {MAX_READINGS} measured positions. Keep its original program or simplify the profile."
                        ));
                    }
                    readings.push(reading);
                }
            }
        }
        if readings.is_empty() {
            return Ok(None);
        }
        // Stable by X so only a narrow range needs examination.
        readings.sort_by(|a, b| a.position_mm[0].total_cmp(&b.position_mm[0]));
        let basis = basis(s, length, right, end, &readings)?;
        Ok(Some(Arc::new(Self { basis, readings, grids: Vec::new(), gauges: Vec::new() })))
    }

    fn check(&self, p: &TubePart, right: bool) -> Result<(), String> {
        let end = &p.ends[usize::from(right)];
        let list = &self.readings;
        let valid = if p.section.shape.is_open() {
            self.grids.is_empty() && chamfer::valid(&p.section, p.length, right, end, list)
        } else if !self.grids.is_empty() {
            let (stations, grids) = self.shoulders();
            list.iter()
                .enumerate()
                .all(|(i, r)| r.wall.is_none() && r.place == if i == 0 { Place::Start } else { Place::End })
                && shoulders::valid(&p.section, p.length, right, end, &stations, grids)
        } else if p.section.shape == Shape::Round && end.profile.is_some() {
            chords::rebuild(&p.section, p.length, right, end, list).is_some()
        } else if p.section.shape == Shape::Round {
            round::valid(&p.section, right, end, list)
        } else if corner::supported(&p.section, end) {
            corner::valid(&p.section, p.length, right, end, list)
        } else {
            supported(&p.section, end)
                && (1..=MAX_READINGS).contains(&list.len())
                && list.iter().all(|r| r.on_stock(&p.section, p.length))
                && list.windows(2).all(|w| w[0].position_mm[0] <= w[1].position_mm[0])
        };
        if !valid || !self.gauges_valid(&p.section, end) || self.basis != self.fingerprint(&p.section, p.length, right, end)? {
            let side = if right { "right" } else { "left" };
            return Err(format!(
                "Imported readings no longer match the {side} end. Clear its readings or import the original part again."
            ));
        }
        Ok(())
    }
}

impl TubePart {
    pub fn end_reading_counts(&self) -> [usize; 2] {
        counts(&self.end_readings)
    }
    pub fn clear_end_readings(&mut self, sides: &[bool]) -> usize {
        let mut n = 0;
        for &side in sides {
            if let Some(data) = self.end_readings[usize::from(side)].take() {
                n += data.readings.len();
            }
        }
        n
    }
    pub(in crate::engine) fn check_end_readings(&self) -> Result<(), String> {
        for (i, data) in self.end_readings.iter().enumerate() {
            if let Some(edge) = data {
                edge.check(self, i == 1)?;
            }
        }
        Ok(())
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Applied {
    pub readings: usize,
    pub candidates: usize,
    pub matched: usize,
    pub changed: usize,
    pub largest_shift_mm: f64,
    pub chamfer_guides: usize,
}

pub(in crate::engine) struct Survey<'a> {
    section: &'a Section,
    edge: &'a Edge,
    used: Vec<bool>,
    stations_only: bool,
    chord_spans: bool,
    remaining: usize,
    pub stats: Applied,
}

impl<'a> Survey<'a> {
    pub(in crate::engine) fn for_end(p: &'a TubePart, right: bool) -> Result<Option<Self>, String> {
        let Some(data) = p.end_readings[usize::from(right)].as_deref() else { return Ok(None) };
        data.check(p, right)?;
        let readings = data.readings.len();
        Ok(Some(Self {
            section: &p.section,
            edge: data,
            chord_spans: p.section.shape == Shape::Round && p.ends[usize::from(right)].profile.is_some(),
            used: vec![false; readings],
            stations_only: p.section.shape == Shape::Round
                || corner::supported(&p.section, &p.ends[usize::from(right)]),
            remaining: WORK,
            stats: Applied { readings, ..Default::default() },
        }))
    }

    /// TU692. A measured split between bends must be present on
    /// the regenerated end. Do not claim an unrecognised position.
    pub(in crate::engine) fn result(self) -> Result<Applied, String> {
        if self.section.shape.is_open() && self.stats.matched != self.stats.readings {
            return Err(
                "Cannot match the measured chamfer on this cut. Clear the end readings or check the cope.".into()
            );
        }
        if self.stations_only
            && (self.section.shape != Shape::Round || !self.edge.grids.is_empty() || self.chord_spans)
            && self.stats.matched != self.stats.readings
        {
            return Err(
                "Cannot place a measured closing station on this end. Clear the end readings or check the drawing."
                    .into(),
            );
        }
        Ok(self.stats)
    }

    /// TU498–500. Match the same side and the same end of a face.
    /// Never use a start reading for the last point of the preceding face.
    pub(in crate::engine) fn contact(
        &mut self,
        index: usize,
        count: usize,
        p: V3,
        n: V3,
        tool: V3,
    ) -> Result<Option<(V3, V3, f64)>, String> {
        self.stats.candidates += 1;
        if self.stations_only {
            // The turn was already divided at the selected stations.
            // Count each occurrence once, without moving the new contact.
            for (i, r) in self.edge.readings.iter().enumerate() {
                let at = if self.section.shape == Shape::Round {
                    dist(r.position_mm, p) < 1e-6
                } else {
                    corner::same_bearing(self.section, r.position_mm, p)
                };
                if !self.used[i] && r.place == place(index, count) && at {
                    self.used[i] = true;
                    self.stats.matched += 1;
                    break;
                }
            }
            return Ok(None);
        }
        let wall = wall(n);
        if wall.is_none() && self.section.corner_radius() == 0. {
            return Ok(None);
        }
        let position = place(index, count);
        let readings = &self.edge.readings;
        let start = readings.partition_point(|r| r.position_mm[0] < p[0] - RANGE);
        let stop = readings.partition_point(|r| r.position_mm[0] <= p[0] + RANGE);
        self.remaining = self
            .remaining
            .checked_sub(stop - start)
            .ok_or("Too many overlapping readings on this end. Clear the readings or simplify the end.")?;
        let mut nearest = None;
        let mut best = RANGE;
        for (j, r) in readings[start..stop].iter().enumerate() {
            if r.wall != wall || r.place != position {
                continue;
            }
            let d = dist(p, r.position_mm);
            if d < best {
                best = d;
                nearest = Some(start + j);
            }
        }
        let Some(id) = nearest else { return Ok(None) };
        if self.used[id] {
            return Ok(None);
        }
        let m = readings[id].position_mm;
        let (inside, axis) = radial::contact(self.section, [m[1], m[2]]);
        if !tool.iter().all(|v| v.is_finite())
            || dist(axis, tool) >= 0.001
            || (self.section.corner_radius() > 0. && (!n.iter().all(|v| v.is_finite()) || dist(n, axis) >= 0.001))
        {
            return Ok(None);
        }
        let depth = (m[1] - inside[0]).hypot(m[2] - inside[1]);
        self.used[id] = true;
        self.stats.matched += 1;
        self.stats.changed += usize::from(p != m);
        self.stats.largest_shift_mm = self.stats.largest_shift_mm.max(best);
        Ok(Some((m, axis, depth)))
    }
}
// TU507. A measurement only refines a location. Check each move
// against its own length and direction before accepting the face.
pub(in crate::engine) fn check_span(previous: (V3, V3), next: (V3, V3)) -> Result<(), String> {
    let drawn = sub(next.0, previous.0);
    let measured = sub(next.1, previous.1);
    if drawn == measured {
        return Ok(());
    }
    if (drawn == [0.; 3] && dist(previous.1, next.1) > 1e-8) || (drawn != [0.; 3] && dot(drawn, measured) <= 0.) {
        return Err(
            "Imported readings would add, collapse or reverse an end move. Clear the readings or review this end."
                .into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubecam::{CamFace, CamPoint};
    const TOP: V3 = [0., 0., 1.];
    const JOIN: V3 = [25., 10., 15.];

    fn part() -> TubePart {
        let section = Section::new(Shape::Rectangular, 60., Some(30.), 2., Some(0.)).unwrap();
        let mut p = TubePart::new("Demo", 0, "Steel", section, 400., 1).unwrap();
        let end = EndCut { radial: true, top: 30., ..Default::default() };
        p.set_ends([end.clone(), end]).unwrap();
        p
    }
    fn face(points: &[V3]) -> CamFace {
        CamFace {
            kind: face::CUT,
            points: points.iter().map(|&p| CamPoint { p, n: TOP, ..Default::default() }).collect(),
            ..Default::default()
        }
    }
    fn measured() -> TubePart {
        let mut p = part();
        let g = CamContour {
            faces: vec![
                face(&[[20., 0., 15.], [25.0000000004, 10., 15.]]),
                face(&[[25.0000000002, 10., 15.], [27., 15., 15.], [30., 20., 15.]]),
                CamFace { kind: face::SCRAP_SPLIT, ..face(&[JOIN, JOIN]) },
                face(&[[20., 0., 10.], [20., 34., 15.], [-0.001, 0., 15.]]),
            ],
            ..Default::default()
        };
        for (i, slot) in p.end_readings.iter_mut().enumerate() {
            *slot = Edge::recover(&p.section, p.length, i == 1, &p.ends[i], &g).unwrap();
        }
        p
    }
    #[test]
    fn a_short_entry_interval_needs_all_three_roles_and_a_forward_chord() {
        let p = part();
        let base = [20., 0., 15.];
        let next = [22., 0., 15.];
        let build = |list: &[V3]| {
            let g = CamContour { faces: vec![face(list)], ..Default::default() };
            Edge::recover(&p.section, p.length, true, &p.ends[1], &g).unwrap().unwrap()
        };
        let one = [20.000000003, 0., 15.];
        let two = [20.000000007, 0., 15.];
        let good = build(&[base, one, next, base]);
        let t = good.first_fraction(base, next, TOP).unwrap();
        assert!((t - 1.5e-9).abs() < 1e-14);
        assert!(good.first_fraction(base, [18., 0., 15.], TOP).is_none());
        assert!(good.first_fraction(base, [22., 1., 15.], TOP).is_none());
        assert!(good.first_fraction(base, next, [0., 1., 0.]).is_none());
        for bad in [
            build(&[base, one, two, next, base]),
            build(&[base, next, base]),
            build(&[base, one, next]),
            build(&[base, base, next, base]),
        ] {
            assert!(bad.first_fraction(base, next, TOP).is_none());
        }
    }

    #[test]
    fn a_measured_break_requires_a_unique_start_and_end_on_the_same_plane() {
        let part = measured();
        let mut edge = part.end_readings[0].as_deref().unwrap().clone();
        let paired = edge.breaks().unwrap();
        assert_eq!(paired.len(), 1);
        assert_eq!(paired[0].normal, TOP);
        assert_eq!(paired[0].start[0], 25.0000000002);
        assert_eq!(paired[0].end[0], 25.0000000004);
        for role in [Place::Start, Place::End] {
            let i = edge.readings.iter().position(|r| r.place == role && dist(r.position_mm, JOIN) < 1e-6).unwrap();
            let mut same = edge.clone();
            same.readings.insert(i, same.readings[i]);
            assert!(same.breaks().unwrap().is_empty());
            let mut far = edge.clone();
            far.readings[i].position_mm[1] += 0.0011;
            assert!(far.breaks().unwrap().is_empty());
            let mut wrong_wall = edge.clone();
            wrong_wall.readings[i].wall = Some(Face::Bottom);
            assert!(wrong_wall.breaks().unwrap().is_empty());
            let mut interior = edge.clone();
            interior.readings[i].place = Place::Interior;
            assert!(interior.breaks().unwrap().is_empty());
        }
        edge.readings = vec![edge.readings[0]; MAX_READINGS + 1];
        assert!(edge.breaks().is_err());
    }

    #[test]
    fn a_rounded_mitre_rebuilds_the_axis_from_the_corner_centre() {
        let mut p = part();
        p.section = Section::new(Shape::Rectangular, 60., Some(30.), 2., Some(4.)).unwrap();
        let u = 0.5_f64.sqrt();
        let axis = [0., u, u];
        let a = [40., 26. + 4. * u, 11. + 4. * u];
        let b = [40.0001, 26. + 4.0002 * u, 11. + 4.0002 * u];
        let mut f = face(&[b, b, [40., 30., 15.], [40., 26., 11.]]);
        f.points[0].n = axis;
        f.points[2].n = axis;
        let g = CamContour { faces: vec![f], ..Default::default() };
        p.end_readings[0] = Edge::recover(&p.section, p.length, false, &p.ends[0], &g).unwrap();
        assert_eq!(p.end_reading_counts(), [1, 0]);
        let restored: TubePart = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        let mut survey = Survey::for_end(&restored, false).unwrap().unwrap();
        assert!(survey.contact(0, 4, a, TOP, axis).unwrap().is_none());
        assert!(survey.contact(0, 4, a, axis, TOP).unwrap().is_none());
        let (position, tool, depth) = survey.contact(0, 4, a, axis, axis).unwrap().unwrap();
        assert_eq!(position, b);
        assert!(dist(tool, axis) < 1e-12);
        assert!((depth - p.section.wall).abs() < 1e-12);
        let other = EndCut { profile: None, ..Default::default() };
        assert!(Edge::recover(&p.section, p.length, false, &other, &g).unwrap().is_none());
        p.section = Section::new(Shape::Rectangular, 60., Some(30.), 2., Some(5.)).unwrap();
        assert!(Survey::for_end(&p, false).is_err());
    }

    #[test]
    fn readings_match_the_same_wall_and_role_once_in_a_small_neighbourhood() {
        let p = measured();
        assert_eq!(p.end_reading_counts(), [5, 5]);
        let mut survey = Survey::for_end(&p, false).unwrap().unwrap();
        for (i, a, n, tool) in [
            (0, JOIN, [0., 1., 0.], TOP),
            (0, JOIN, TOP, [0., 0.01, 1.]),
            (1, JOIN, TOP, TOP),
            (0, [25.0011, 10., 15.], TOP, TOP),
        ] {
            assert!(survey.contact(i, 3, a, n, tool).unwrap().is_none());
        }
        for (i, x) in [(2, 25.0000000004), (0, 25.0000000002)] {
            let (q, v, w) = survey.contact(i, 3, JOIN, TOP, TOP).unwrap().unwrap();
            assert_eq!((q, v, w), ([x, 10., 15.], TOP, 2.));
            assert!(survey.contact(i, 3, JOIN, TOP, TOP).unwrap().is_none());
        }
        assert_eq!(survey.stats.matched, 2);
        assert_eq!(survey.stats.changed, 2);
        assert!(survey.stats.largest_shift_mm < 0.0000000005);
        survey.remaining = 0;
        assert!(survey.contact(1, 3, [27., 15., 15.], TOP, TOP).is_err());
    }
    #[test]
    fn a_changed_part_or_saved_position_requires_review() {
        let p = measured();
        let round_trip: TubePart = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        round_trip.check_end_readings().unwrap();
        for i in 0..6 {
            let mut edited = round_trip.clone();
            match i {
                0 => edited.length += 0.0001,
                1 => edited.ends[0].top += 0.001,
                2 => edited.end_readings.swap(0, 1),
                3 => Arc::make_mut(edited.end_readings[0].as_mut().unwrap()).readings[0].position_mm[0] += 1e-10,
                4 => edited.section = Section::new(Shape::Rectangular, 60., Some(30.), 2., Some(3.)).unwrap(),
                _ => edited.section.width += 0.01,
            }
            assert!(edited.check_end_readings().is_err());
            assert!(Survey::for_end(&edited, false).is_err());
        }
    }
    #[test]
    fn refuse_oversize_input_and_preserve_the_drawing_on_an_invalid_edit() {
        let mut p = measured();
        let g = CamContour { faces: vec![face(&vec![JOIN; MAX_READINGS + 1])], ..Default::default() };
        assert!(Edge::recover(&p.section, p.length, false, &p.ends[0], &g).is_err());
        assert!(Edge::recover(&p.section, p.length, false, &EndCut::default(), &g).unwrap().is_none());
        assert!(p.set_end(false, EndCut { top: 100., ..Default::default() }).is_err());
        p.set_end(true, p.ends[1].clone()).unwrap();
        assert_eq!(p.end_reading_counts(), [5, 5]);
        p.set_end(true, EndCut::default()).unwrap();
        assert_eq!(p.end_reading_counts(), [5, 0]);
        p.check_end_readings().unwrap();
        assert_eq!(p.clear_end_readings(&[true, false, false]), 5);
    }
    #[test]
    fn no_reversal_collapse_or_added_move_on_a_short_segment() {
        let a = [25.0001, 10., 15.];
        let b = [25.0002, 10., 15.];
        check_span((JOIN, a), (a, b)).unwrap();
        check_span((JOIN, b), (JOIN, b)).unwrap();
        assert!(check_span((JOIN, JOIN), (JOIN, a)).is_err());
        assert!(check_span((JOIN, a), (b, a)).is_err());
        assert!(check_span((JOIN, b), (b, a)).is_err());
    }
}
