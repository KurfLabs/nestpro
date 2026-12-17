//! TL413–414. A measured square separation can retain its exact
//! entry and a pair of closing stations. A second pair is accepted
//! only at the original zero seam. No interior samples are stored.
use super::{Arc, CamContour, Edge, EndCut, Place, Reading, Section, Shape, V3, basis, dist, face};
use std::f64::consts::{FRAC_PI_2, TAU};

// TU624. Nominal 5 and 1 mm outside spans, with a small allowance
// for finding a length on the original sampled circle.
const SPAN_TOL: f64 = 0.005;
const GRID: f64 = 1e-6;

fn bearing(p: V3) -> f64 {
    p[1].atan2(p[2])
}

fn close(a: f64, b: f64, r: f64) -> bool {
    (a - b).sin().atan2((a - b).cos()).abs() * r < GRID
}

fn on_ring(p: V3, r: f64) -> bool {
    p.iter().all(|x| x.is_finite()) && p[0].abs() < GRID && (p[1].hypot(p[2]) - r).abs() < GRID
}

pub(super) fn valid(s: &Section, right: bool, e: &EndCut, list: &[Reading]) -> bool {
    if !right || s.shape != Shape::Round || !e.is_square() || !matches!(list.len(), 3 | 5) {
        return false;
    }
    let r = s.corner_radius();
    let start = bearing(list[0].position_mm);
    if !close(start, -e.start_at_mm.unwrap_or(0.) / r, r) {
        return false;
    }
    let mut previous = 0.;
    for (i, m) in list.iter().enumerate() {
        if m.wall.is_some() || m.place != (if i == 0 { Place::Start } else { Place::End }) || !on_ring(m.position_mm, r)
        {
            return false;
        }
        if i > 0 {
            let angle = bearing(m.position_mm);
            let seam = if i + 2 < list.len() { 0. } else { start };
            let before = (angle - seam).rem_euclid(TAU) * r;
            let travel = (start - angle).rem_euclid(TAU) * r;
            let expected = if i % 2 == 1 { 5. } else { 1. };
            if travel < previous + GRID || (before - expected).abs() > SPAN_TOL {
                return false;
            }
            previous = travel;
        }
    }
    true
}

pub(super) fn recover(
    s: &Section,
    length: f64,
    right: bool,
    end: &EndCut,
    g: &CamContour,
) -> Result<Option<Arc<Edge>>, String> {
    if !right || !end.is_square() || g.joints != [0, 0] {
        return Ok(None);
    }
    let faces: Vec<_> = g.faces.iter().filter(|f| f.kind == face::CUT).take(8).collect();
    if !matches!(faces.len(), 5 | 7) {
        return Ok(None);
    }
    let r = s.corner_radius();
    let mut readings = Vec::new();
    let mut previous = None;
    let mut travel = 0.;
    for (i, f) in faces.iter().enumerate() {
        if f.points.len() < 2 || f.flat || !f.sensor {
            return Ok(None);
        }
        for (j, q) in f.points.iter().enumerate() {
            let a = bearing(q.p);
            let axis = [0., a.sin(), a.cos()];
            if !on_ring(q.p, r)
                || !q.n.iter().chain(&q.v).all(|v| v.is_finite())
                || dist(q.n, axis) > GRID
                || dist(q.v, axis) > GRID
            {
                return Ok(None);
            }
            if let Some(p) = previous {
                let step: f64 = p - a;
                let forward = step.sin().atan2(step.cos());
                if (j == 0 && !close(p, a, r)) || forward < -1e-10 || forward > FRAC_PI_2 {
                    return Ok(None);
                }
                travel += forward;
            } else {
                readings.push(Reading { wall: None, place: Place::Start, position_mm: q.p });
            }
            previous = Some(a);
        }
        let position_mm = f.points.last().unwrap().p;
        if i < 2 {
            let first = if readings[0].position_mm[2] < 0. { FRAC_PI_2 } else { -FRAC_PI_2 };
            if !close(bearing(position_mm), if i == 0 { first } else { -first }, r) {
                return Ok(None);
            }
        } else if i + 1 < faces.len() {
            readings.push(Reading { wall: None, place: Place::End, position_mm });
        }
    }
    if (travel - TAU).abs() * r > GRID || !valid(s, right, end, &readings) {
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
    // TU625. Rebuild from directions on the nominal circle. Discard
    // any radial or axial discrepancy in a measured position.
    pub(in crate::engine) fn round_stations(&self) -> impl Iterator<Item = f64> + '_ {
        self.readings.iter().map(|v| bearing(v.position_mm))
    }
}
