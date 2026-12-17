//! TL455–456, TU754–757. Locate a chord into a coped shoulder.
//! The guide affects only the local cutting front. All new positions
//! stay on the nominal chamfer, including its two end points.
use super::{
    Arc, CamContour, Edge, EndCut, Place, RANGE, Reading, Section, Survey, V3, basis, check_span, dist, dot, face, wall,
};
use crate::engine::{
    tube::{Cope, Face},
    tubecam::{CamFace, CamPoint},
};

const JOIN: f64 = 1e-6;

fn eligible(s: &Section, c: Cope) -> Option<Face> {
    let pivot = 1.5 * s.wall;
    if !s.sharp_heel_guide()
        || c.setback <= c.chamfer + JOIN
        || c.land + RANGE >= pivot
        || c.land + c.chamfer < pivot - JOIN
    {
        return None;
    }
    let faces = s.shape.faces();
    let legs = s.free_legs()?;
    if c.leg == legs[0] {
        Some(faces[1])
    } else if c.leg == legs[1] {
        Some(faces[faces.len() - 2])
    } else {
        None
    }
}

fn on_ramp(s: &Section, length: f64, right: bool, c: Cope, p: V3) -> bool {
    let depth = if right { p[0] } else { length - p[0] };
    let at = c.inward(s, p);
    at >= c.land - JOIN && at <= 1.5 * s.wall + JOIN && (depth - (c.chamfer + c.land - at)).abs() < RANGE
}

fn follows(s: &Section, c: Cope, n: Face, q: &CamPoint) -> bool {
    if wall(q.n) != Some(n) || q.v[0].abs() > JOIN || (dot(q.p, n.normal()) - s.face_out(n)).abs() > JOIN {
        return false;
    }
    let ratio = 1. - c.inward(s, q.p) / (1.5 * s.wall);
    let expected = std::array::from_fn(|k| (n.normal()[k] + ratio * c.leg.normal()[k]) / ratio.hypot(1.));
    dist(expected, q.v) < 0.03_f64.to_radians()
        && s.inside().travel(q.p, q.v).is_some_and(|a| (a.through_mm - q.wall).abs() < 0.00021)
}

// TU754. The axial run can precede or follow the changing bearing.
// Require both runs to reach the same land and the same chamfer.
fn station(
    s: &Section,
    length: f64,
    right: bool,
    c: Cope,
    f: &CamFace,
    axial: &CamFace,
    first: bool,
) -> Option<Reading> {
    let n = eligible(s, c)?;
    let count = f.points.len();
    if !(3..=32).contains(&count)
        || axial.points.len() < 2
        || [f, axial].iter().any(|r| r.kind != face::CUT || !r.sensor)
    {
        return None;
    }
    let (start, end) = if first { (0, count - 1) } else { (count - 1, 0) };
    let shoulder = f.points[start].p;
    let last = axial.points.len() - 1;
    let (join, far) = if first { (last, 0) } else { (0, last) };
    if (c.inward(s, shoulder) - c.land).abs() > JOIN
        || (c.inward(s, f.points[end].p) - 1.5 * s.wall).abs() > JOIN
        || dist(axial.points[join].p, shoulder) > JOIN
        || (axial.points[far].p[0] - if right { c.setback } else { length - c.setback }).abs() > JOIN
        || axial.points.iter().any(|q| {
            (q.p[1] - shoulder[1]).hypot(q.p[2] - shoulder[2]) > JOIN
                || wall(q.n) != Some(n)
                || dist(q.v, f.points[start].v) > JOIN
        })
        || f.points.iter().any(|q| !on_ramp(s, length, right, c, q.p) || !follows(s, c, n, q))
        || f.points.windows(2).any(|ab| {
            let step = c.inward(s, ab[1].p) - c.inward(s, ab[0].p);
            let dx = ab[1].p[0] - ab[0].p[0];
            step.abs() <= RANGE || (step > 0.) != first || (dx > 0.) == (first == right)
        })
    {
        return None;
    }
    let q = &f.points[if first { 1 } else { count - 2 }];
    Some(Reading { wall: Some(n), place: Place::Interior, position_mm: q.p })
}

pub(super) fn valid(s: &Section, length: f64, right: bool, e: &EndCut, list: &[Reading]) -> bool {
    let mut seen = [false; 2];
    (1..=2).contains(&list.len())
        && list.iter().all(|r| {
            if r.place != Place::Interior || !r.on_stock(s, length) {
                return false;
            }
            let mut found = None;
            for (i, &cope) in e.copes.iter().enumerate() {
                let Some(c) = cope else { continue };
                if eligible(s, c).is_some_and(|f| Some(f) == r.wall) && on_ramp(s, length, right, c, r.position_mm) {
                    let a = c.inward(s, r.position_mm);
                    if seen[i] || found.is_some() || a <= c.land + RANGE || a >= 1.5 * s.wall - RANGE {
                        return false;
                    }
                    found = Some(i);
                }
            }
            let Some(i) = found else { return false };
            seen[i] = true;
            true
        })
}

pub(super) fn recover(
    s: &Section,
    length: f64,
    right: bool,
    e: &EndCut,
    g: &CamContour,
) -> Result<Option<Arc<Edge>>, String> {
    if !e.coped() {
        return Ok(None);
    }
    let mut readings = Vec::new();
    for &c in e.copes.iter().flatten() {
        let mut found = None;
        for pair in g.faces.windows(2) {
            for first in [false, true] {
                let i = usize::from(first);
                if let Some(r) = station(s, length, right, c, &pair[i], &pair[1 - i], first)
                    && found.replace(r).is_some()
                {
                    return Ok(None);
                }
            }
        }
        if let Some(r) = found {
            readings.push(r);
        }
    }
    if !valid(s, length, right, e, &readings) {
        return Ok(None);
    }
    Ok(Some(Arc::new(Edge {
        basis: basis(s, length, right, e, &readings)?,
        readings,
        grids: Vec::new(),
        gauges: Vec::new(),
    })))
}

impl Survey<'_> {
    pub(in crate::engine) fn chamfer_only(&self) -> bool {
        self.section.shape.is_open()
    }

    // TU755. Use the regenerated bearing and cut direction. Only the
    // point adjacent to a chamfer end may guide its secant.
    pub(in crate::engine) fn chamfer_chord(&mut self, f: &CamFace) -> Result<Option<(usize, V3)>, String> {
        let n = f.points.len();
        self.stats.candidates += n;
        if !f.sensor || f.kind != face::CUT || !(3..=32).contains(&n) {
            return Ok(None);
        }
        let mut guide = None;
        for (i, r) in self.edge.readings.iter().enumerate() {
            for k in 1..n - 1 {
                if k != 1 && k != n - 2 {
                    continue;
                }
                let q = &f.points[k];
                if r.wall != wall(q.n) || dist(q.p, r.position_mm) >= RANGE {
                    continue;
                }
                let a = f.points[k - 1].p;
                let b = f.points[k + 1].p;
                if (a[0] - b[0]).abs() < RANGE || (a[1] - b[1]).hypot(a[2] - b[2]) < RANGE {
                    continue;
                }
                if self.used[i] || guide.is_some() {
                    return Err("Ambiguous chamfer measurement. Clear the end readings and check the cope.".into());
                }
                check_span((a, a), (q.p, r.position_mm))?;
                check_span((q.p, r.position_mm), (b, b))?;
                self.used[i] = true;
                self.stats.matched += 1;
                self.stats.chamfer_guides += 1;
                guide = Some((k, r.position_mm));
            }
        }
        Ok(guide)
    }
}
