//! TU783–784. Tangent approach to a regular opening, in its drawing plane.
//! Keep the entire circle in waste. Only the chosen entry touches the part.
use super::{Edge, Feature, Kind, P, StraightLead, automatic, clearance};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Lead {
    Straight(StraightLead),
    Arc(ArcLead),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArcLead {
    pub radius_mm: f64,
    pub sweep_deg: f64,
}

impl Feature {
    pub fn straight_lead(&self) -> Option<StraightLead> {
        if let Some(Lead::Straight(line)) = self.lead { Some(line) } else { None }
    }
    pub fn straight_lead_mut(&mut self) -> Option<&mut StraightLead> {
        if let Some(Lead::Straight(line)) = &mut self.lead { Some(line) } else { None }
    }
    pub fn arc_lead(&self) -> Option<ArcLead> {
        if let Some(Lead::Arc(a)) = self.lead { Some(a) } else { None }
    }
    pub fn suggested_arc(&self) -> ArcLead {
        let r = tangent(self).map_or(1., |(_, _, limit)| (0.5 * limit).clamp(0.01, 1.));
        ArcLead { radius_mm: r, sweep_deg: 90. }
    }
}

const EPS: f64 = 1e-8;
fn direction(v: P) -> Result<P, String> {
    let n = v[0].hypot(v[1]);
    if n > EPS && n.is_finite() {
        Ok(v.map(|z| z / n))
    } else {
        Err("Move the arc entry onto a straight edge or a rounded corner.".into())
    }
}

// Contact, outward normal and radius of the largest inscribed tangent
// disk. On a straight side of a box the next limit is an adjacent or
// opposite edge. On a capsule it is the centreline.
fn tangent(f: &Feature) -> Result<(P, P, f64), String> {
    if f.finish.as_ref().is_some_and(|r| r.projection_reading.is_some() || r.wrapped_reading.is_some()) {
        return Err("Clear the measured wall or wrapped guide before adding an arc lead.".into());
    }
    let (q, _) = automatic(f, 1.)?;
    let [x, y] = q;
    let (n, limit) = match f.kind {
        Kind::Hole { diameter } => (direction(q)?, diameter * 0.5),
        Kind::Slot { length, width, angle } => {
            let (s, c) = angle.to_radians().sin_cos();
            let half = (length - width).max(0.) * 0.5;
            let station = (x * c + y * s).clamp(-half, half);
            (direction([x - station * c, y - station * s])?, width * 0.5)
        }
        Kind::Rectangle { width, height, corner } => {
            let (w, h) = (0.5 * width, 0.5 * height);
            let (u, v) = (w - x.abs(), h - y.abs());
            if u.abs() < EPS && v.abs() < EPS {
                return Err(
                    "An arc cannot enter a sharp corner. Set the entry on a side, for example entry_angle=0.".into()
                );
            }
            if u.abs() < EPS && v >= corner - EPS {
                ([x.signum(), 0.], w.min(v))
            } else if v.abs() < EPS && u >= corner - EPS {
                ([0., y.signum()], h.min(u))
            } else {
                (direction([x.signum() * (corner - u), y.signum() * (corner - v)])?, corner)
            }
        }
        _ => return Err("Use an arc lead on a hole, slot or rectangle.".into()),
    };
    Ok((q, n, limit))
}

impl ArcLead {
    pub fn length(self) -> f64 {
        self.radius_mm * self.sweep_deg.to_radians()
    }
    pub(in crate::engine) fn curve(self, f: &Feature) -> Result<(Edge, P), String> {
        let r = self.radius_mm;
        if !r.is_finite() || r < 0.01 || !(1.0..=180.0).contains(&self.sweep_deg) || self.length() < 0.01 {
            return Err(
                "Use an arc lead with a radius and path length of at least 0.01 mm and a sweep of 1° to 180°.".into()
            );
        }
        let (contact, n, limit) = tangent(f)?;
        if r >= limit - EPS {
            return Err(format!(
                "Reduce the arc lead radius below {} mm or move the start away from the corner.",
                super::super::fmt(limit)
            ));
        }
        let centre = std::array::from_fn(|i| contact[i] - n[i] * r);
        let sweep = self.sweep_deg.to_radians();
        let from = n[1].atan2(n[0]) - sweep;
        let arc = Edge::Arc { centre, r, from, sweep };
        let gap = clearance(&f.kind, arc.sample(0.))?;
        if !gap.is_finite() || gap >= -EPS || (clearance(&f.kind, centre)? + r).abs() > EPS {
            return Err("The arc lead must pierce inside the opening and touch its edge only at the cut start.".into());
        }
        Ok((arc, contact))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tube::{Face, On, Tabs};
    fn feature(kind: Kind) -> Feature {
        Feature {
            kind,
            on: On::Face(Face::Bottom),
            along: 120.,
            across: 0.,
            lead: None,
            entry_angle: None,
            finish: None,
            tabs: None,
        }
    }

    #[test]
    fn tangent_arcs_touch_just_once_and_follow_the_cut_direction() {
        for kind in [
            Kind::Hole { diameter: 14. },
            Kind::Slot { length: 30., width: 8., angle: -33. },
            Kind::Slot { length: 31., width: 9., angle: 90. },
            Kind::Rectangle { width: 22., height: 12., corner: 0. },
            Kind::Rectangle { width: 23., height: 15., corner: 2.5 },
        ] {
            let mut f = feature(kind);
            for deg in (0..360).step_by(3) {
                f.entry_angle = Some(deg as f64);
                let (point, n, limit) = tangent(&f).unwrap();
                for sweep in [5., 90., 180.] {
                    let arc = ArcLead { radius_mm: (0.94 * limit).min(3.), sweep_deg: sweep };
                    if arc.length() < 0.01 {
                        continue;
                    }
                    let (edge, to) = arc.curve(&f).unwrap();
                    assert_eq!(to, point);
                    let end = edge.sample(1.);
                    assert!((end[0] - to[0]).hypot(end[1] - to[1]) < 1e-9);
                    let near = edge.sample(1. - 1e-5);
                    let tangent = direction([to[0] - near[0], to[1] - near[1]]).unwrap();
                    assert!((tangent[0] + n[1]).hypot(tangent[1] - n[0]) < 2e-5);
                    for k in 0..96 {
                        assert!(clearance(&f.kind, edge.sample(k as f64 / 96.)).unwrap() < 0.);
                    }
                }
                assert!(ArcLead { radius_mm: limit, sweep_deg: 90. }.curve(&f).is_err());
            }
        }
    }

    #[test]
    fn a_tabbed_sharp_corner_needs_an_explicit_side_and_ambiguous_settings_are_rejected() {
        let mut f = feature(Kind::Rectangle { width: 20., height: 12., corner: 0. });
        f.tabs = Some(Tabs { count: 1, width: 1., position: 50., optional: false, positions: vec![] });
        let a = ArcLead { radius_mm: 2., sweep_deg: 90. };
        f.lead = Some(Lead::Arc(a));
        assert!(f.entry_points(2.).unwrap_err().contains("sharp corner"));
        f.entry_angle = Some(0.);
        let (q, p) = f.entry_points(2.).unwrap();
        assert_eq!(q, [10., 0.]);
        assert_eq!(p, [8., -2.]);
        for bad in [
            serde_json::json!({"radius_mm":1.,"sweep_deg":90.,"angle":0.,"length_mm":3.}),
            serde_json::json!({"radius_mm":1.,"sweep_deg":90.,"midpoint":null}),
        ] {
            assert!(serde_json::from_value::<Lead>(bad).is_err());
        }
        assert_eq!(serde_json::from_value::<Feature>(serde_json::to_value(&f).unwrap()).unwrap(), f);
    }
}
