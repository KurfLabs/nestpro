//! TL449–453, TU740–748. Lay out the entire developed perimeter before
//! splitting at entry or the return marks. The bar trim never comes here.
use super::{
    ends::face_on,
    linear,
    paths::{distance, point},
    turn::Side,
};
use crate::engine::{
    tube::{self, EndCut, Section, Shape, StepKind, TubePart, V3},
    tubecam::{CamContour, CamFace, CamPoint, face},
};
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};

mod measure;
pub use measure::{Return, returns};
pub(in crate::engine) use measure::{recover, valid};

const STEP: f64 = PI / 90.;
const EPS: f64 = 1e-8;
const BAD: &str = "Check the diameter, steps and entry on this round end.";
const CLEAR: &str = "The measured round shoulders no longer fit. Clear the end readings or copy the drawing again.";

/// TU740. One direction and one optional terminal division per
/// shoulder-to-shoulder turn. No point sequence or process settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::engine) struct Grid {
    reverse: bool,
    divide_end: bool,
}

#[derive(Clone, Copy)]
enum Edge {
    Arc { id: usize, x: f64, a: f64, sweep: f64 },
    Axial { angle: f64, from: f64, to: f64 },
}

// TU741. Distances on one unbroken arc or shoulder, in travel order.
// The first and last run may use opposite ends of the same arc.
#[derive(Clone, Copy)]
struct Run {
    edge: Edge,
    lo: f64,
    hi: f64,
}
impl Run {
    fn len(self) -> f64 {
        self.hi - self.lo
    }
    fn id(self) -> Option<usize> {
        match self.edge {
            Edge::Arc { id, .. } => Some(id),
            _ => None,
        }
    }
}

struct Rim {
    r: f64,
    wall: f64,
    sign: f64,
    runs: Vec<Run>,
    length: f64,
    arcs: usize,
}

impl Rim {
    fn new(s: &Section, length: f64, right: bool, e: &EndCut) -> Option<Self> {
        let r = s.width * 0.5;
        let sign = if right { -1. } else { 1. };
        if s.shape != Shape::Round
            || !e.stepped()
            || !r.is_finite()
            || !(0. ..r).contains(&s.wall)
            || !length.is_finite()
            || e.start_at_mm.is_some_and(|a| !(0. ..=TAU * r + EPS).contains(&a))
        {
            return None;
        }
        let base = e.step_base();
        let x = |d: f64| if right { d } else { length - d };
        let mut corners = Vec::new();
        for f in e.steps.iter().flatten() {
            let a = -sign * f.around(s).to_radians();
            let half = 0.5 * f.width / r;
            let d = if f.kind == StepKind::Tongue { base - f.depth } else { f.depth };
            if !a.is_finite() || !(0. ..PI).contains(&half) || !(0. ..=length).contains(&d) {
                return None;
            }
            corners.extend([((a - half).rem_euclid(TAU), x(d)), ((a + half).rem_euclid(TAU), x(base))]);
        }
        corners.sort_by(|a, b| a.0.total_cmp(&b.0));
        let arcs = corners.len();
        let mut runs = Vec::with_capacity(2 * arcs + 1);
        let start = (-sign * e.start_at_mm.unwrap_or(0.) / r).rem_euclid(TAU);
        let mut entry = None;
        for (id, &(a, x)) in corners.iter().enumerate() {
            let (b, to) = corners[(id + 1) % arcs];
            let sweep = (b - a).rem_euclid(TAU);
            let span = sweep * r;
            let axial = (to - x).abs();
            if span <= EPS || axial <= EPS {
                return None;
            }
            let at = (start - a).rem_euclid(TAU) * r;
            if at < span - EPS || (r * TAU - at).abs() < EPS {
                entry = Some((runs.len(), if at >= span || at < EPS { 0. } else { at }));
            }
            runs.push(Run { edge: Edge::Arc { id, x, a: sign * a, sweep }, lo: 0., hi: span });
            runs.push(Run { edge: Edge::Axial { angle: sign * b, from: x, to }, lo: 0., hi: axial });
        }
        let (j, at) = entry?;
        runs.rotate_left(j);
        if at > 0. {
            runs.push(Run { hi: at, ..runs[0] });
            runs[0].lo = at;
        }
        let length = runs.iter().map(|v| v.len()).sum::<f64>();
        if !(length > 5. + EPS && length.is_finite()) {
            return None;
        }
        Some(Self { r, wall: s.wall, sign, runs, length, arcs })
    }

    // TU742. A five or one millimetre return can fall on an axial
    // shoulder. Work from the same origin for both types of span.
    fn divided(&self, stops: &[f64]) -> Vec<Run> {
        let mut out = Vec::new();
        let mut start = 0.;
        for &run in &self.runs {
            let end = start + run.len();
            let mut v = run;
            for &p in stops {
                if p > start + EPS && p < end - EPS {
                    let at = run.lo + (p - start);
                    out.push(Run { hi: at, ..v });
                    v.lo = at;
                }
            }
            out.push(v);
            start = end;
        }
        out
    }

    fn nominal(&self, x: f64, angle: f64) -> CamPoint {
        let (y, z) = angle.sin_cos();
        let v = [0., y, z];
        let mut q = point([x, self.r * y, self.r * z], v, v, self.wall, self.r);
        q.front = Some(0.);
        q
    }

    fn within_skin(&self, a: &CamPoint, b: &CamPoint) -> bool {
        let (y, z) = (a.p[1], a.p[2]);
        let (dy, dz) = (b.p[1] - y, b.p[2] - z);
        let span = dy.hypot(dz);
        if !span.is_finite() || span > 10. + EPS || span <= 1e-10 || self.sign * (dy * z - dz * y) <= 0. {
            return false;
        }
        let t = (-(dy * y + dz * z) / (span * span)).clamp(0., 1.);
        let nearest = (y + t * dy).hypot(z + t * dz);
        let farthest = y.hypot(z).max(b.p[1].hypot(b.p[2]));
        // The wall scales in the same proportion. An inside chord
        // is always closer to its ideal circle than the outside one.
        nearest >= self.r - tube::TOL && farthest <= self.r + tube::TOL
    }

    fn sample(&self, run: Run, grid: Option<Grid>) -> Option<Vec<CamPoint>> {
        match run.edge {
            Edge::Axial { angle, from, to } => {
                let x = |at: f64| from + (to - from).signum() * at;
                let stops = linear::stops(run.len()).ok()?;
                Some(std::iter::once(0.).chain(stops).map(|t| self.nominal(x(run.lo + run.len() * t), angle)).collect())
            }
            Edge::Arc { x, a, sweep, .. } => {
                let side = if let Some(g) = grid {
                    // TL450. Attach the remainder to the last two-degree
                    // interval when it would otherwise be very short.
                    let n = (sweep / STEP).round() as usize;
                    Some(Side::fit(self.r, a + self.sign * sweep * 0.5, sweep, g.reverse, n)?)
                } else {
                    None
                };
                let at = |u: f64| if self.sign < 0. { 1. - u } else { u };
                let parameter = |mm: f64| match &side {
                    Some(g) => at(g.parameter(self.sign * (mm - 0.5 * sweep * self.r))),
                    None => (mm / (self.r * sweep)).clamp(0., 1.),
                };
                let sample = |u: f64| match &side {
                    Some(g) => g.sample(at(u), x, self.wall, self.sign),
                    None => self.nominal(x, a + self.sign * sweep * u),
                };
                let mut breaks = Vec::new();
                groups(&sample, sweep, 0., 1., &mut breaks);
                if grid.is_some_and(|g| g.divide_end) {
                    let last = breaks.len() - 1;
                    let from = if last == 0 { 0. } else { breaks[last - 1] };
                    breaks.insert(last, 0.5 * (from + 1.));
                }
                let mut start = parameter(run.lo);
                let end = parameter(run.hi);
                if !start.is_finite() || !end.is_finite() || end <= start {
                    return None;
                }
                let chord = 2. * (1. - tube::TOL / self.r).clamp(-1., 1.).acos();
                let step = 5_f64.to_radians().min(10. / self.r).min(chord);
                let mut points = vec![sample(start)];
                // TU743. Preserve a measured interval beside a group
                // boundary. Nominal dimensions share a single station.
                let margin = if grid.is_some() { 1e-10 } else { 1e-7 };
                let eps = margin / (self.r * sweep);
                let begin = start;
                for to in breaks.into_iter().filter(|&q| q > begin + eps && q < end - eps).chain([end]) {
                    let count = (((to - start) * sweep / step - 1e-10).ceil() as usize).max(1);
                    if count > 65536 - points.len() {
                        return None;
                    }
                    points.extend(
                        (1..=count).map(|j| {
                            sample(if j == count { to } else { start + (to - start) * j as f64 / count as f64 })
                        }),
                    );
                    start = to;
                }
                // TU747. A measured direction never relaxes the maximum
                // travel or radial allowance on either skin.
                if grid.is_some() && !points.windows(2).all(|w| self.within_skin(&w[0], &w[1])) {
                    return None;
                }
                Some(points)
            }
        }
    }
}

// TL451. Split the complete guide first, including a turn that
// crosses the chosen entry. Check the tangents at both ends.
fn groups(sample: &impl Fn(f64) -> CamPoint, sweep: f64, lo: f64, hi: f64, breaks: &mut Vec<f64>) {
    let turn = (hi - lo) * sweep;
    let split = turn >= PI || {
        let (a, b) = (sample(lo), sample(hi));
        let phi = (b.p[1].atan2(b.p[2]) - a.p[1].atan2(a.p[2])).cos().clamp(-1., 1.).acos();
        phi.to_degrees() - a.front.unwrap_or(0.) + b.front.unwrap_or(0.) > 22.500001
    };
    if split && turn > 0.1 {
        let mid = 0.5 * (lo + hi);
        groups(sample, sweep, lo, mid, breaks);
        groups(sample, sweep, mid, hi, breaks);
    } else {
        breaks.push(hi);
    }
}

pub(super) fn prepare(p: &TubePart, right: bool, speed: u8) -> Result<Vec<CamFace>, String> {
    let i = usize::from(right);
    let rim = Rim::new(&p.section, p.length, right, &p.ends[i]).ok_or(BAD)?;
    let measured = p.end_readings[i].as_deref().map(|edge| edge.shoulders());
    let runs = if let Some((stations, grids)) = &measured {
        rim.positions(stations, grids).ok_or(CLEAR)?
    } else {
        rim.divided(&[rim.length - 5., rim.length - 1.])
    };
    let mut faces = Vec::new();
    let mut limit = 65536usize;
    for v in runs {
        let grid = v.id().and_then(|i| measured.as_ref().and_then(|(_, g)| g.get(i).copied()));
        let points = rim.sample(v, grid).ok_or(if grid.is_some() { CLEAR } else { BAD })?;
        limit = limit.checked_sub(points.len()).ok_or("Too many points around the stepped end.")?;
        faces.push(face_on(face::CUT, true, Some(rim.r), points, speed));
    }
    Ok(faces)
}

#[cfg(test)]
pub(in crate::engine) mod tests;
