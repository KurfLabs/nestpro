//! TL431, TU689–693. A closing station on a rounded box corner.
//! Only the radial bearing of a measured split is used. Regenerate
//! the two turns from the current dimensions.
use super::{Arc, CamContour, Edge, EndCut, Place, Reading, Section, Shape, V3, basis, dist, face, rounded};
use crate::engine::{tube::profile, tubecam::CamFace};

const WINDOW: f64 = 0.002;
const GRID: f64 = 1e-6;
pub(super) fn supported(s: &Section, end: &EndCut) -> bool {
    matches!(s.shape, Shape::Square | Shape::Rectangular)
        && s.corner_radius() >= 1.5 * s.wall
        && end.stepped()
        && !end.radial
        && end.start_at_mm.is_some()
}

fn station(s: &Section, [_, y, z]: V3) -> f64 {
    profile::station(s, [y, z])
}

fn closing(s: &Section, length: f64, right: bool, e: &EndCut, p: V3) -> Option<f64> {
    let v = rounded(s, p)?;
    let x = if right { e.step_base() } else { length - e.step_base() };
    if !p.iter().all(|v| v.is_finite()) || (p[0] - x).abs() > GRID || v[1].abs().min(v[2].abs()) < GRID {
        return None;
    }
    let delta = e.start_at_mm? - station(s, p);
    let d = (if right { delta } else { -delta }).rem_euclid(s.perimeter());
    let nominal = [5., 1.].into_iter().find(|v| (d - v).abs() <= WINDOW)?;
    let before = if right { e.start_at_mm? - nominal } else { e.start_at_mm? + nominal };
    let u = before.rem_euclid(s.perimeter());
    let ideal = profile::at(s, u, u).normal;
    (ideal[1] * v[1] > 0. && ideal[2] * v[2] > 0. && ideal[1].abs().min(ideal[2].abs()) >= GRID).then_some(nominal)
}

pub(super) fn valid(s: &Section, length: f64, right: bool, e: &EndCut, list: &[Reading]) -> bool {
    if !supported(s, e) || !(1..=2).contains(&list.len()) {
        return false;
    }
    let mut last = f64::INFINITY;
    for r in list {
        let Some(near) = closing(s, length, right, e, r.position_mm) else { return false };
        if near >= last || r.place != Place::End || r.wall.is_some() {
            return false;
        }
        last = near;
    }
    true
}

// Require continuous travel over the final run. Perimeter distance
// cannot substitute for travel after a shoulder or a reversal.
fn continuous(s: &Section, right: bool, entry: V3, split: V3, tail: &[&CamFace]) -> bool {
    let dir = if right { 1. } else { -1. };
    let mut prev = split;
    let mut travel = 0.;
    let lap = s.perimeter();
    for f in tail {
        if !f.sensor || f.points.len() < 2 || dist(prev, f.points[0].p) > GRID {
            return false;
        }
        for q in &f.points {
            if !q.p.iter().all(|x| x.is_finite()) || (q.p[0] - entry[0]).abs() > GRID {
                return false;
            }
            let amount = dir * (station(s, q.p) - station(s, prev));
            let step = (amount + lap / 2.).rem_euclid(lap) - lap / 2.;
            if step < -GRID {
                return false;
            }
            travel += step;
            prev = q.p;
        }
    }
    dist(entry, prev) <= GRID && [5., 1.].iter().any(|&v| (v - travel).abs() <= WINDOW)
}

pub(super) fn recover(
    s: &Section,
    length: f64,
    right: bool,
    end: &EndCut,
    g: &CamContour,
) -> Result<Option<Arc<Edge>>, String> {
    if !supported(s, end) || g.joints != [0, 0] {
        return Ok(None);
    }
    let cuts: Vec<_> = g.faces.iter().filter(|f| f.kind == face::CUT).collect();
    let Some(q) = cuts.first().and_then(|f| f.points.first()) else { return Ok(None) };
    let entry = q.p;
    if !entry.iter().all(|x| x.is_finite()) || end.start_at_mm.is_none_or(|u| (u - station(s, entry)).abs() > GRID) {
        return Ok(None);
    }
    let mut readings = Vec::new();
    for (i, fs) in cuts.windows(2).enumerate() {
        if fs.iter().any(|f| f.flat || !f.sensor || f.points.len() < 2) {
            continue;
        }
        let a = fs[0].points.last().unwrap();
        let b = &fs[1].points[0];
        if closing(s, length, right, end, a.p).is_none() {
            continue;
        }
        let Some(n) = rounded(s, a.p) else { continue };
        if dist(a.p, b.p) > GRID
            || [a, b].iter().any(|q| {
                !q.p.iter().chain(&q.n).chain(&q.v).all(|x| x.is_finite()) || dist(q.n, n) > GRID || dist(q.v, n) > GRID
            })
        {
            return Ok(None);
        }
        // TU690. A stepped return need not measure its length along
        // the perimeter. No shoulder is allowed after this station.
        if !continuous(s, right, entry, a.p, &cuts[i + 1..]) {
            return Ok(None);
        }
        readings.push(Reading { wall: None, place: Place::End, position_mm: a.p });
        if readings.len() > 2 {
            return Ok(None);
        }
    }
    if !valid(s, length, right, end, &readings) {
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
    /// TU691. Keep only the angular position of a nearby station.
    /// No movement of a tangency or change of corner is allowed.
    pub(in crate::engine) fn corner_normal(&self, s: &Section, p: V3, axis: V3) -> Option<V3> {
        if axis[1].abs().min(axis[2].abs()) < GRID {
            return None;
        }
        let mut choices = self.readings.iter().filter(|v| dist(v.position_mm, p) <= WINDOW);
        let q = choices.next()?.position_mm;
        let n = rounded(s, q)?;
        (choices.next().is_none() && n[1] * axis[1] > 0. && n[2] * axis[2] > 0.).then_some(n)
    }
}

/// TU693. Show the measured outside distances back from the selected
/// entry, in travel order. Only the angular station is kept on a turn.
pub fn stations(s: &Section, ends: &[EndCut; 2], values: &super::Ends) -> [Vec<f64>; 2] {
    std::array::from_fn(|i| {
        let e = &ends[i];
        let (Some(edge), Some(entry)) = (&values[i], e.start_at_mm) else { return Vec::new() };
        if !supported(s, e) {
            return Vec::new();
        }
        let dir = if i == 1 { 1. } else { -1. };
        edge.readings.iter().map(|q| (dir * (entry - station(s, q.position_mm))).rem_euclid(s.perimeter())).collect()
    })
}

pub(super) fn same_bearing(s: &Section, a: V3, b: V3) -> bool {
    (a[0] - b[0]).abs() < GRID
        && rounded(s, a).zip(rounded(s, b)).is_some_and(|(u, v)| dist(u, v) * s.corner_radius() < GRID)
}
