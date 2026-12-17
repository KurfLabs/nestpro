//! TU160–162, TU759. Measure entry length, bearing and any eligible midpoint.
//! Keep them separate from the fitted drawing until explicitly chosen.
use super::{CamContour, FIT, Feature, Kind, On, Section, V3, distance, face};
use crate::engine::tube::{self, StraightLead};
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Leads {
    pub openings: usize,
    pub measured: Vec<Measured>,
    pub error: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Measured {
    pub feature: usize,
    #[serde(flatten)]
    pub line: StraightLead,
}
impl Leads {
    pub fn available(&self) -> bool {
        self.openings > 0 && self.error.is_none() && self.measured.len() == self.openings
    }
    pub(super) fn collect(&mut self, s: &Section, g: &CamContour, f: &Feature, number: usize, length: f64) {
        if !matches!(f.kind, Kind::Hole { .. } | Kind::Slot { .. } | Kind::Rectangle { .. }) {
            return;
        }
        self.openings += 1;
        match measure(s, g, f, length) {
            Ok(line) => self.measured.push(Measured { feature: number, line }),
            Err(reason) => {
                self.error.get_or_insert_with(|| {
                    format!("Feature {number}. {reason} Copy without leads or review the original.")
                });
            }
        }
    }
    pub(super) fn apply(&self, p: &mut tube::TubePart) -> Result<(), String> {
        if let Some(e) = &self.error {
            return Err(e.clone());
        }
        if !self.available() {
            return Err("No complete set of straight opening leads. Copy without leads.".into());
        }
        for choice in &self.measured {
            let i = choice.feature - 1;
            let mut f = p.features.get(i).ok_or("A measured entry has no matching opening.")?.clone();
            f.lead = Some(crate::engine::tube::Lead::Straight(choice.line));
            p.change_feature(i, f)?;
        }
        Ok(())
    }
}

/// Delta from the pierce toward the contact, in the drawing plane.
fn delta(s: &Section, on: On, from: V3, to: V3) -> [f64; 2] {
    let dy = to[1] - from[1];
    let dz = to[2] - from[2];
    let across = match on {
        On::Face(f) => {
            let u = f.across();
            dy * u[1] + dz * u[2]
        }
        On::Projected(a) => {
            let (sn, c) = a.to_radians().sin_cos();
            dy * c + dz * sn
        }
        On::Around(_) => 0.5 * s.width * (to[1] * from[2] - to[2] * from[1]).atan2(to[1] * from[1] + to[2] * from[2]),
    };
    [from[0] - to[0], across]
}

fn measure(s: &Section, g: &CamContour, f: &Feature, length: f64) -> Result<StraightLead, String> {
    let [lead, product, ..] = g.faces.as_slice() else {
        return Err("The opening needs a separate straight lead.".into());
    };
    if lead.kind != face::LEAD_LINE || product.kind != face::CUT || lead.points.is_empty() {
        return Err("Only a single straight lead can be measured.".into());
    }
    let pierce = lead.start.p;
    let contact = product.start.p;
    if distance(contact, lead.points.last().unwrap().p) > FIT {
        return Err("The lead does not meet the opening.".into());
    }
    let [x, y] = delta(s, f.on, pierce, contact);
    let line = StraightLead::from_delta([x, y]);
    if line.length_mm < 0.01 || !line.length_mm.is_finite() {
        return Err("The straight lead is too short.".into());
    }
    let mut prev = 0.;
    for q in &lead.points {
        let [u, v] = delta(s, f.on, pierce, q.p);
        let along = (u * x + v * y) / line.length_mm;
        if !along.is_finite()
            || along + FIT < prev
            || along > line.length_mm + FIT
            || (u * y - v * x).abs() > FIT * line.length_mm
        {
            return Err("The entry turns or reverses in its drawing plane.".into());
        }
        prev = along;
    }
    let mut copy = f.clone();
    copy.lead = Some(crate::engine::tube::Lead::Straight(line));
    let (at, start) = copy.entry_points(1.)?;
    let placed = |uv| {
        let (mut p, _) = tube::place(s, f, uv);
        p[0] = length - p[0];
        p
    };
    if distance(placed(at), contact) > FIT || distance(placed(start), pierce) > FIT {
        return Err("The rebuilt straight lead does not fit the saved pierce and contact.".into());
    }
    let midpoint = tube::entry::midpoint::Midpoint::recover(s, &copy, &lead.points);
    Ok(StraightLead { midpoint, ..line })
}
