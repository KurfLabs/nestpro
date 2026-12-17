//! TL466–467. Some steep returns on a round outline have a straight
//! chord across two short steps. Confirm it geometrically. The nominal
//! drawing keeps the ends of that chord, not an extra bend halfway.
use super::{
    Arc, CamContour, Edge, EndCut, MAX_READINGS, Place, Reading, Section, Shape, TubePart, V3, basis, dist, face,
};
use crate::engine::{tube::profile, tubecam::CamPoint};

const JOIN: f64 = 0.000005;
const POSITION: f64 = 0.000001;
const HEIGHT: f64 = 0.001;

fn offset(s: &Section, p: V3) -> f64 {
    p[1].hypot(p[2]) - s.corner_radius()
}

fn radial(s: &Section, q: &CamPoint) -> bool {
    let r = q.p[1].hypot(q.p[2]);
    let v = [0., q.p[1] / r, q.p[2] / r];
    q.p.iter().all(|x| x.is_finite())
        && r > 0.
        && dist(q.n, v) < 1e-7
        && dist(q.v, v) < 1e-7
        && (q.wall - s.wall * r / s.corner_radius()).abs() < 1e-7
}

// TU794. Only accept the halfway point of a single long step, with
// both ends on stock. Do not allow this extra depth at an ordinary
// interior reading or a joint between two spans.
fn midpoint(s: &Section, a: V3, b: V3) -> Option<V3> {
    if offset(s, a).abs() > POSITION || offset(s, b).abs() > POSITION || !(10. < dist(a, b) && dist(a, b) <= 20.) {
        return None;
    }
    let p = std::array::from_fn(|k| (a[k] + b[k]) * 0.5);
    let turn = (a[1] * b[2] - a[2] * b[1]).atan2(a[1] * b[1] + a[2] * b[2]);
    ((-0.010..-0.005).contains(&offset(s, p)) && turn.abs() <= 6_f64.to_radians()).then_some(p)
}

/// TU795. The ordinary ordering and continuity checks run first.
/// Require all returns to belong to a single uninterrupted lap.
pub(in crate::engine) fn vertices<'a>(s: &Section, g: &'a CamContour) -> Option<Vec<&'a CamPoint>> {
    checked_vertices(s, g, true)
}

// TU862. A checked posted path may consist only of short spans.
pub(in crate::engine) fn survey<'a>(s: &Section, g: &'a CamContour) -> Option<Vec<&'a CamPoint>> {
    checked_vertices(s, g, false)
}

fn checked_vertices<'a>(s: &Section, g: &'a CamContour, need_chord: bool) -> Option<Vec<&'a CamPoint>> {
    if s.shape != Shape::Round || g.joints != [0, 0] || g.half_bevel || g.trims_missing != 0 {
        return None;
    }
    let mut out = Vec::<&CamPoint>::new();
    let mut remaining = MAX_READINGS;
    let mut found = false;
    for f in g.faces.iter().filter(|f| f.kind == face::CUT) {
        remaining = remaining.checked_sub(f.points.len())?;
        if f.points.len() < 2
            || f.flat
            || !f.sensor
            || f.start.p != f.points[0].p
            || f.start.n != f.points[0].n
            || f.start.v != f.points[0].v
            || f.start.wall != f.points[0].wall
            || out.last().is_some_and(|q| dist(q.p, f.points[0].p) > JOIN)
            || f.points.iter().any(|q| !radial(s, q))
        {
            return None;
        }
        if let [a, m, b] = f.points.as_slice()
            && let Some(mid) = midpoint(s, a.p, b.p)
            && dist(mid, m.p) < 1e-7
        {
            found = true;
            out.extend([a, b]);
        } else {
            if f.points.iter().any(|q| offset(s, q.p).abs() > HEIGHT) {
                return None;
            }
            out.extend(&f.points);
        }
    }
    ((found || !need_chord) && dist(out.first()?.p, out.last()?.p) < JOIN).then_some(out)
}

type Drawn = [f64; 2];
fn from_wall(s: &Section, length: f64, right: bool, p: V3) -> Drawn {
    [profile::station(s, [p[1], p[2]]), if right { p[0] } else { length - p[0] }]
}
fn delta(lap: f64, a: Drawn, b: Drawn) -> Drawn {
    [(b[0] - a[0] + lap * 0.5).rem_euclid(lap) - lap * 0.5, b[1] - a[1]]
}

fn at_line(lap: f64, a: Drawn, b: Drawn, p: Drawn) -> Option<f64> {
    let [u, v] = delta(lap, a, b);
    let [x, y] = delta(lap, a, p);
    let t = (u * x + v * y) / (u * u + v * v);
    (t > 0. && t < 1. && (u * t - x).hypot(v * t - y) <= JOIN).then_some(t)
}

// TU796. A point may lie on a straight that the drawing simplified.
// Locate it in one segment only. Never jump to another return at the
// same clock position or across the station where the lap begins.
fn locate(lap: f64, path: &[Drawn], p: Drawn) -> Option<f64> {
    let mut hit = None;
    for (k, &q) in path.iter().enumerate() {
        let [x, y] = delta(lap, q, p);
        if x.hypot(y) <= JOIN && hit.replace(k as f64).is_some() {
            return None;
        }
    }
    if hit.is_some() {
        return hit;
    }
    for k in 0..path.len() {
        if let Some(t) = at_line(lap, path[k], path[(k + 1) % path.len()], p)
            && hit.replace(k as f64 + t).is_some()
        {
            return None;
        }
    }
    hit
}

fn ordered(s: &Section, length: f64, right: bool, end: &EndCut, start: V3) -> Option<Vec<Drawn>> {
    let lap = s.perimeter();
    let mut path = end.profile.as_ref()?.points.clone();
    if !(4..=profile::LIMIT).contains(&path.len()) {
        return None;
    }
    path.pop();
    let p = from_wall(s, length, right, start);
    let mut entry = locate(lap, &path, p)?;
    let expected = end.start_at_mm.unwrap_or(0.);
    if delta(lap, p, [expected, 0.])[0].abs() > JOIN
        || end.start_setback_mm.is_some_and(|depth| (depth - p[1]).abs() > JOIN)
    {
        return None;
    }
    // TU863. A saved start can split an otherwise straight run.
    if entry.fract() != 0. {
        entry = entry.ceil();
        path.insert(entry as usize, p);
    }
    // The extra intersection with Top centre belongs to the drawing.
    // Remove only a point on the same developed straight.
    if entry != 0. && at_line(lap, *path.last()?, path[1], path[0]).is_some() {
        path.remove(0);
        entry -= 1.;
    }
    path.rotate_left(entry as usize);
    if !right {
        path[1..].reverse();
    }
    Some(path)
}

// TU797. Bracket the drawing vertices with the measured span ends.
// Keep every vertex on the cylinder. A reading can refine its height
// or divide a straight. Every reading must be used in order.
pub(super) fn rebuild(s: &Section, length: f64, right: bool, end: &EndCut, list: &[Reading]) -> Option<Vec<Vec<V3>>> {
    if s.shape != Shape::Round
        || !(2..=MAX_READINGS).contains(&list.len())
        || list.iter().any(|q| {
            let p = q.position_mm;
            q.wall.is_some()
                || p.iter().any(|x| !x.is_finite())
                || p[0] < -JOIN
                || p[0] > length + JOIN
                || offset(s, p).abs() > HEIGHT
        })
    {
        return None;
    }
    let lap = s.perimeter();
    let path = ordered(s, length, right, end, list[0].position_mm)?;
    let mut out = Vec::new();
    let mut next = 0;
    let mut previous = list[0].position_mm;
    let mut begin = 0.;
    while next < list.len() {
        let first = list[next];
        if first.place != Place::Start || dist(previous, first.position_mm) > JOIN {
            return None;
        }
        let mut points = vec![first.position_mm];
        next += 1;
        let measured = next;
        while list.get(next)?.place == Place::Interior {
            next += 1;
        }
        let last = list.get(next)?;
        if last.place != Place::End {
            return None;
        }
        let finish = last.position_mm;
        let mut stop = locate(lap, &path, from_wall(s, length, right, finish))?;
        if stop == 0. && next + 1 == list.len() {
            stop = path.len() as f64;
        }
        if stop <= begin {
            return None;
        }
        // TU864. A measured split may land on a straight portion that
        // was simplified in the drawing. Merge it with the vertices
        // in station order. Never skip an intervening drawing corner.
        let mut vertex = begin.floor() as usize + 1;
        let nominal = |k: usize| {
            let [u, d] = path[k];
            let v = profile::at(s, u, u).outside;
            [if right { d } else { length - d }, v[1], v[2]]
        };
        let mut last = begin;
        for reading in &list[measured..next] {
            let q = reading.position_mm;
            let at = locate(lap, &path, from_wall(s, length, right, q))?;
            if at <= last || at >= stop {
                return None;
            }
            while (vertex as f64) < at {
                points.push(nominal(vertex));
                vertex += 1;
            }
            if at.fract() == 0. {
                let mut p = nominal(vertex);
                let scale = 1. + offset(s, q) / s.corner_radius();
                p[1] *= scale;
                p[2] *= scale;
                if dist(q, p) > POSITION {
                    return None;
                }
                points.push(p);
                vertex += 1;
            } else {
                points.push(q);
            }
            last = at;
        }
        while (vertex as f64) < stop {
            points.push(nominal(vertex));
            vertex += 1;
        }
        if points.len() == 1
            && let Some(mid) = midpoint(s, first.position_mm, finish)
        {
            points.push(mid);
        }
        points.push(finish);
        if points.windows(2).any(|w| {
            let (a, b) = (w[0], w[1]);
            let len = dist(a, b);
            let turn = (a[1] * b[2] - a[2] * b[1]).atan2(a[1] * b[1] + a[2] * b[2]);
            !(1e-8..=10. + POSITION).contains(&len) || turn.abs() > 6_f64.to_radians()
        }) {
            return None;
        }
        previous = finish;
        begin = stop;
        next += 1;
        out.push(points);
    }
    (begin == path.len() as f64).then_some(out)
}

// TU798. Read only boundary measurements and sparse radial offsets.
// Validate the independent reconstruction against every contact.
pub(super) fn recover(
    s: &Section,
    length: f64,
    right: bool,
    end: &EndCut,
    g: &CamContour,
) -> Result<Option<Arc<Edge>>, String> {
    if vertices(s, g).is_none() {
        return Ok(None);
    }
    measure(s, length, right, end, g)
}

pub(in crate::engine) fn measure(
    s: &Section,
    length: f64,
    right: bool,
    end: &EndCut,
    g: &CamContour,
) -> Result<Option<Arc<Edge>>, String> {
    let mut readings = Vec::new();
    let lap = s.perimeter();
    let Some(path) =
        g.faces.iter().find(|f| f.kind == face::CUT).and_then(|f| ordered(s, length, right, end, f.start.p))
    else {
        return Ok(None);
    };
    let cuts = || g.faces.iter().filter(|f| f.kind == face::CUT);
    for face in cuts() {
        for (k, q) in face.points.iter().enumerate() {
            let place = super::place(k, face.points.len());
            let e = offset(s, q.p).abs();
            if place != Place::Interior
                || (POSITION..=HEIGHT).contains(&e)
                || (e <= HEIGHT
                    && locate(lap, &path, from_wall(s, length, right, q.p)).is_some_and(|u| u.fract() != 0.))
            {
                readings.push(Reading { wall: None, place, position_mm: q.p });
            }
        }
    }
    let Some(spans) = rebuild(s, length, right, end, &readings) else { return Ok(None) };
    if spans.len() != cuts().count()
        || spans.iter().zip(cuts()).any(|(span, f)| {
            span.len() != f.points.len() || span.iter().zip(&f.points).any(|(&p, q)| dist(p, q.p) > POSITION)
        })
    {
        return Ok(None);
    }
    Ok(Some(Arc::new(Edge {
        basis: basis(s, length, right, end, &readings)?,
        readings,
        grids: Vec::new(),
        gauges: Vec::new(),
    })))
}

impl Edge {
    pub(in crate::engine) fn chord_spans(&self, p: &TubePart, right: bool) -> Result<Vec<Vec<V3>>, String> {
        rebuild(&p.section, p.length, right, &p.ends[usize::from(right)], &self.readings)
            .ok_or_else(|| "Check the measured spans on the round end or clear its end readings.".into())
    }
}

/// TU800. Report the independently derived chords in path order.
/// Number the spans of the actual end, excluding approach and exit.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Chord {
    pub span: usize,
    pub length_mm: f64,
    pub midpoint_below_mm: f64,
}
impl Chord {
    pub fn description(&self) -> String {
        format!(
            "Span {} · {:.4} mm chord · midpoint {:.6} mm below surface",
            self.span, self.length_mm, self.midpoint_below_mm
        )
    }
}
pub fn summaries(s: &Section, length: f64, ends: &[EndCut; 2], data: &super::Ends) -> [Vec<Chord>; 2] {
    std::array::from_fn(|k| {
        let mut result = Vec::new();
        if s.shape == Shape::Round
            && ends[k].profile.is_some()
            && let Some(edge) = data[k].as_ref()
            && let Some(spans) = rebuild(s, length, k == 1, &ends[k], &edge.readings)
        {
            for (i, q) in spans.iter().enumerate() {
                if let [a, m, b] = q.as_slice()
                    && offset(s, *m) < -HEIGHT
                {
                    result.push(Chord { span: i + 1, length_mm: dist(*a, *b), midpoint_below_mm: -offset(s, *m) });
                }
            }
        }
        result
    })
}

#[cfg(test)]
pub(in crate::engine) fn demo(right: bool) -> (TubePart, CamContour) {
    use crate::engine::tubecam::{CamFace, geo};
    use std::f64::consts::TAU;
    let s = Section::new(Shape::Round, 36., None, 2., None).unwrap();
    let r = s.corner_radius();
    let span = 3.2_f64.to_radians();
    let mut nominal = vec![[0., 0.]];
    let mut shell = Vec::new();
    let q = |p: V3| {
        let radius = p[1].hypot(p[2]);
        let axis = [0., p[1] / radius, p[2] / radius];
        CamPoint { p, v: axis, n: axis, wall: s.wall * radius / r, ..Default::default() }
    };
    let first = q([if right { 0. } else { 300. }, 0., r]);
    for k in 0..=72 {
        let t = k as f64 / 72.;
        let d = 6. * (1. + (t * std::f64::consts::PI).cos());
        let arc = span + t * (TAU - span);
        let u = if right { arc } else { TAU - arc };
        if k != 72 {
            nominal.push([u * r, d]);
        }
        let h = if k == 11 { r - 0.0002 } else { r };
        shell.push(q([if right { d } else { 300. - d }, -h * u.sin(), h * u.cos()]));
    }
    let middle = q(std::array::from_fn(|j| 0.5 * (first.p[j] + shell[0].p[j])));
    let face = |points: Vec<CamPoint>| CamFace {
        kind: face::CUT,
        sensor: true,
        start: points[0].clone(),
        points,
        ..Default::default()
    };
    let mut faces = vec![face(vec![first, middle, shell[0].clone()])];
    for k in (0..72).step_by(18) {
        faces.push(face(shell[k..=k + 18].to_vec()));
    }
    nominal.push([s.perimeter(), 0.]);
    nominal.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let end = profile::EndProfile::end(&s, nominal).unwrap();
    let mut p = TubePart::new("DEMO", 1, "Steel", s, 300., 1).unwrap();
    p.set_end(right, end).unwrap();
    (p, CamContour { kind: geo::TRIM, faces, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measured_vertices_rebuild_the_correct_midpoint_and_preserve_a_separate_height() {
        for right in [false, true] {
            let (mut p, g) = demo(right);
            let j = usize::from(right);
            let list = vertices(&p.section, &g).unwrap();
            assert_eq!(list.len(), 78);
            let edge = recover(&p.section, p.length, right, &p.ends[j], &g).unwrap().unwrap();
            assert_eq!(edge.readings.len(), 11);
            assert_eq!(edge.readings.iter().filter(|x| x.place == Place::Interior).count(), 1);
            let spans = edge.chord_spans(&p, right).unwrap();
            assert_eq!(spans.len(), g.faces.len());
            for (a, b) in spans.iter().zip(&g.faces) {
                assert_eq!(a.len(), b.points.len());
                assert!(a.iter().zip(&b.points).all(|(&x, y)| dist(x, y.p) < 1e-8));
            }
            p.end_readings[j] = Some(edge);
            assert!(p.check_end_readings().is_ok());
            let mut edited = p.clone();
            edited.length += 0.01;
            assert!(edited.check_end_readings().is_err());
            edited = p.clone();
            let edge = Arc::make_mut(edited.end_readings[j].as_mut().unwrap());
            edge.readings[2].position_mm[0] += 0.02;
            edge.basis = basis(&edited.section, edited.length, right, &edited.ends[j], &edge.readings).unwrap();
            assert!(edited.check_end_readings().is_err());
            edited = p.clone();
            let edge = Arc::make_mut(edited.end_readings[j].as_mut().unwrap());
            let high = edge.readings.iter_mut().find(|r| r.place == Place::Interior).unwrap();
            high.position_mm[1] *= 1.01;
            assert!(edge.chord_spans(&p, right).is_err());
            assert_eq!(p.clear_end_readings(&[right]), 11);
            assert!(p.check_end_readings().is_ok());
        }
    }

    #[test]
    fn a_point_inside_the_skin_requires_every_chord_condition() {
        let (p, source) = demo(false);
        for k in 0..13 {
            let mut g = source.clone();
            let face = &mut g.faces[0];
            match k {
                0 => face.points[1].p[0] += 0.0001,
                1 => face.points[1].p[1] += 0.001,
                2 => face.points[1].n[1] += 0.001,
                3 => face.points[1].v[0] += 0.000001,
                4 => face.points[1].wall = p.section.wall,
                5 => face.sensor = false,
                6 => face.flat = true,
                7 => face.start.n[1] += 0.01,
                8 => g.joints = [1, 0],
                9 => g.half_bevel = true,
                10 => g.trims_missing = 1,
                11 => g.faces[1].points[2].p[2] += 0.01,
                _ => {
                    g.faces.pop();
                }
            }
            assert!(vertices(&p.section, &g).is_none(), "{k}");
        }
        let mut g = source;
        g.faces[2].points[1].p[0] += 0.02;
        assert!(recover(&p.section, p.length, false, &p.ends[0], &g).unwrap().is_none());
    }
}
