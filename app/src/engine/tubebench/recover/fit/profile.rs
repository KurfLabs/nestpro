//! TU103, TL205. Recover only an uninterrupted lap of the actual
//! section. Keep the original segment order, including local returns.
use super::super::{AXIS, distance as distance3};
use super::{FIT, Point, distance};
use crate::engine::{
    tube::{
        EndCut, Section, Shape,
        profile::{self, EndProfile},
    },
    tubecam::CamPoint,
};

/// Smaller than the raw point tolerance. Coalesce repeated stations at
/// a face break without joining distinct ends of a cut.
const REPEAT: f64 = 0.0005;
const LINE: f64 = 0.00001;
const STRAIGHT: f64 = 1e-8;

// TU215. On a sharp measured end, a shallow bend near the pivot
// matters even when a straight line would look the same on screen.
// Level runs retain the usual simplification.
fn extend(path: &mut Vec<Point>, q: Point, sharp: bool) {
    simplify(path, q, if sharp { STRAIGHT } else { LINE });
}

/// A sloping pivot can contain a very shallow, supported bend.
pub(in crate::engine::tubebench::recover) fn append_window(path: &mut Vec<Point>, q: Point, sharp: bool) {
    simplify(path, q, if sharp { 1e-9 } else { LINE });
}

fn simplify(path: &mut Vec<Point>, q: Point, straight: f64) {
    if path.last().is_some_and(|&p| distance(p, q) < REPEAT) {
        return;
    }
    while path.len() >= 2 {
        let a = path[path.len() - 2];
        let b = path[path.len() - 1];
        let v = super::minus(q, a);
        let u = super::minus(b, a);
        let length = distance(a, q);
        let tolerance = if v[0].abs() < 1e-6 || v[1].abs() < 1e-6 { LINE } else { straight };
        // A reversal on the same line must not be disguised by simplification.
        if length < REPEAT
            || (v[0] * u[1] - v[1] * u[0]).abs() > tolerance * length
            || !(0. ..=length * length).contains(&super::dot(u, v))
        {
            break;
        }
        path.pop();
    }
    path.push(q)
}

#[cfg(test)]
pub(in crate::engine::tubebench::recover) fn lap(points: Vec<Point>, turn: f64) -> Result<Vec<Point>, String> {
    lap_on(points, turn, false)
}

/// Move the join to Top centre. The source may have started in the
/// middle of a flat or on an arc and may have travelled either way.
fn lap_on(mut points: Vec<Point>, turn: f64, sharp: bool) -> Result<Vec<Point>, String> {
    let append = |path: &mut Vec<Point>, point| extend(path, point, sharp);
    let incomplete = "An end profile must close after exactly one turn of the section.";
    if points.len() < 4 {
        return Err(incomplete.into());
    }
    if points.last().unwrap()[0] < points[0][0] {
        points.reverse()
    }
    let [first, depth] = points[0];
    let last = points.last_mut().unwrap();
    if distance([first + turn, depth], *last) > FIT {
        return Err(incomplete.into());
    }
    *last = [first + turn, depth];
    let offset = turn * ((first + LINE) / turn).floor();
    for q in &mut points {
        q[0] -= offset;
        if q[0].abs() <= LINE {
            q[0] = 0.
        }
        if (q[0] - turn).abs() <= LINE {
            q[0] = turn
        }
    }
    let mut result = Vec::new();
    if points[0][0] == 0. {
        for &q in &points {
            append(&mut result, q)
        }
    } else {
        let i = points.windows(2).position(|w| w[0][0] < turn && w[1][0] >= turn).ok_or(incomplete)?;
        let ([a, x], [b, y]) = (points[i], points[i + 1]);
        let d = x + (y - x) * (turn - a) / (b - a);
        result.push([0., d]);
        for &[u, d] in &points[i + 1..points.len() - 1] {
            append(&mut result, [u - turn, d])
        }
        for &q in &points[..=i] {
            append(&mut result, q)
        }
        append(&mut result, [turn, d]);
    }
    if result.len() < 3 {
        return Err(incomplete.into());
    }
    let first = result[0];
    let last = result.last_mut().unwrap();
    if distance([turn, first[1]], *last) > REPEAT {
        return Err(incomplete.into());
    }
    *last = [turn, first[1]];
    Ok(result)
}

pub(in crate::engine::tubebench::recover) fn checked_station(
    s: &Section,
    p: &CamPoint,
    i: usize,
) -> Result<f64, String> {
    let [_, y, z] = p.p;
    let u = profile::station(s, [y, z]);
    let contact = profile::at(s, u, u);
    let error = distance3(contact.outside, [0., y, z]);
    if error > FIT {
        return Err(format!("Contact {} is {error:.4} mm off the outside surface. Keep the original cut.", i + 1));
    }
    if distance3(contact.tool, p.v) > AXIS || (distance3(contact.outside, contact.inside) - p.wall).abs() > FIT {
        return Err(format!(
            "The tool direction or distance through the wall at point {} needs the original cut.",
            i + 1
        ));
    }
    let matching =
        [u, u - 1e-6, u + 1e-6].into_iter().any(|toward| distance3(profile::at(s, u, toward).normal, p.n) <= AXIS);
    if !matching {
        return Err(format!("The surface normal at point {} does not match this stock.", i + 1));
    }
    Ok(u)
}

pub(in crate::engine::tubebench::recover) fn recover(
    s: &Section,
    path: &[&CamPoint],
    x: f64,
) -> Result<EndCut, String> {
    from_stations(s, path, x, s.shape != Shape::Round && s.corner_radius() == 0.)
}

// TU801. A short run where the profile crosses Top can contain a
// real bend. Retain the same fine turns used at a sharp box pivot.
pub(in crate::engine::tubebench::recover) fn chord_lap(
    s: &Section,
    path: &[&CamPoint],
    x: f64,
) -> Result<EndCut, String> {
    from_stations(s, path, x, true)
}

fn from_stations(s: &Section, path: &[&CamPoint], x: f64, fine: bool) -> Result<EndCut, String> {
    let turn = s.perimeter();
    let mut points = Vec::new();
    let mut prev: Option<f64> = None;
    for (i, p) in path.iter().enumerate() {
        let px = p.p[0];
        let u = checked_station(s, p, i)?;
        let d = if x == 0. { px } else { x - px };
        if d < -FIT {
            return Err("An end point falls beyond the full drawing length.".into());
        }
        let station = match prev {
            None => u,
            Some(v) => u + turn * ((v - u) / turn).round(),
        };
        points.push([station, d.max(0.)]);
        prev = Some(station);
    }
    let mut developed = lap_on(points, turn, fine)?;
    // A straight chord could skip a sharp corner even when the first
    // and last points agree. Require contact at each of the four turns.
    if s.shape != Shape::Round && s.corner_radius() == 0. {
        for u in [s.width / 2., s.width / 2. + s.height].into_iter().flat_map(|u| [u, u + turn / 2.]) {
            if !path.iter().any(|p| (profile::station(s, [p.p[1], p.p[2]]) - u).abs() <= FIT) {
                return Err("The end misses a sharp corner. Keep the original cut.".into());
            }
        }
    }
    let minimum = developed.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    if minimum <= FIT {
        for q in &mut developed {
            if q[1] == minimum {
                q[1] = 0.
            }
        }
    }
    EndProfile::end(s, developed)
}
