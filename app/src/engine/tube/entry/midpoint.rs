//! TL457–459, TU758–761. A single intermediate station on a
//! straight pierce-to-hole entry. Measure displacements along and
//! around the tube relative to halfway on its developed surface.
use super::{Feature, Kind, P, StraightLead};
use crate::engine::{
    tube::{On, Section, Shape, V3},
    tubecam::CamPoint,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const LIMIT: f64 = 0.00005;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Midpoint {
    pub axial_mm: f64,
    pub across_mm: f64,
    basis: [u8; 16],
}

fn basis(s: &Section, f: &Feature, line: StraightLead, m: Midpoint) -> Option<[u8; 16]> {
    let (Shape::Round, On::Projected(_), Kind::Hole { diameter }) = (s.shape, &f.on, &f.kind) else { return None };
    let dims =
        (s.width, s.wall, diameter, f.across, f.entry_angle, line.length_mm, line.angle, m.axial_mm, m.across_mm);
    let bytes = serde_json::to_vec(&dims).ok()?;
    Sha256::digest(bytes)[..16].try_into().ok()
}

// TU758. Work in the cylinder's developed coordinates. The midpoint
// of the chord in the drawing plane generally has a different bearing.
pub(in crate::engine) fn halfway(radius: f64, offset: f64, from: P, to: P, m: Option<Midpoint>) -> P {
    let arc = |u: f64| ((u + offset) / radius).clamp(-1., 1.).asin();
    let mid = 0.5 * (arc(from[1]) + arc(to[1])) + m.map_or(0., |v| v.across_mm) / radius;
    [0.5 * (from[0] + to[0]) + m.map_or(0., |v| v.axial_mm), radius * mid.sin() - offset]
}

impl Midpoint {
    pub fn description(self) -> String {
        format!(
            "Change from halfway on the outside surface · Along {:+.9} mm · Across {:+.9} mm",
            self.axial_mm, self.across_mm
        )
    }

    fn fits(self, s: &Section, f: &Feature, line: StraightLead, pierce: P, contact: P) -> bool {
        let Kind::Hole { diameter } = f.kind else { return false };
        if self.axial_mm.hypot(self.across_mm) > LIMIT || basis(s, f, line, self) != Some(self.basis) {
            return false;
        }
        let r = s.width * 0.5;
        let turn = ((pierce[1] + f.across) / r).asin().abs();
        if !(turn > 1e-7
            && turn <= 3_f64.to_radians()
            && line.length_mm <= 10.
            && (contact[1] - pierce[1]).abs() <= (8. * r * super::super::TOL).sqrt())
        {
            return false;
        }
        let [a, b] = halfway(r, f.across, pierce, contact, Some(self));
        let (dx, dy) = (contact[0] - pierce[0], contact[1] - pierce[1]);
        let along = (a - pierce[0]) * dx + (b - pierce[1]) * dy;
        a.hypot(b) < diameter * 0.5 - 1e-8
            && along > 0.
            && along < line.length_mm.powi(2)
            && (b - 0.5 * (pierce[1] + contact[1])).abs() <= super::super::TOL
    }

    pub(in crate::engine) fn check(self, s: &Section, f: &Feature, pierce: P, contact: P) -> Result<(), String> {
        if f.straight_lead().is_some_and(|line| self.fits(s, f, line, pierce, contact)) {
            Ok(())
        } else {
            Err("The measured lead midpoint no longer fits this projected hole. Clear the lead reading or enter a new lead.".into())
        }
    }

    pub(in crate::engine) fn recover(s: &Section, f: &Feature, points: &[CamPoint]) -> Option<Self> {
        let [a, b, c] = points else { return None };
        let line = f.straight_lead()?;
        let (contact, pierce) = f.entry_points(1.).ok()?;
        let r = s.width * 0.5;
        if points.iter().any(|q| {
            !q.p.iter().all(|v| v.is_finite())
                || !q.v.iter().all(|v| v.is_finite())
                || (super::super::dot(q.v, q.v) - 1.).abs() > 1e-6
                || q.v[0].abs() > 1e-6
                || (q.p[1].hypot(q.p[2]) - r).abs() > 1e-6
        }) {
            return None;
        }
        let sweep = |p: V3, q: V3| (q[1] * p[2] - q[2] * p[1]).atan2(q[1] * p[1] + q[2] * p[2]);
        let On::Projected(direction) = f.on else { return None };
        let normal = [0., a.p[1] / r, a.p[2] / r];
        if super::super::dist(a.v, normal) > 1e-6
            || super::super::dist(c.v, super::super::normal_at(direction)) > 1e-6
            || (sweep(b.p, b.v) - 0.5 * sweep(c.p, c.v)).abs() > 1e-6
        {
            return None;
        }
        let axial_mm = 0.5 * (a.p[0] + c.p[0]) - b.p[0];
        let across_mm = r * (sweep(a.p, b.p) - 0.5 * sweep(a.p, c.p));
        if axial_mm.hypot(across_mm) < 1e-10 {
            return None;
        }
        let mut m = Self { axial_mm, across_mm, basis: [0; 16] };
        m.basis = basis(s, f, line, m)?;
        m.fits(s, f, line, pierce, contact).then_some(m)
    }
}
