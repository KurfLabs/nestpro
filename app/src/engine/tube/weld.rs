//! TU337–342. Position a longitudinal weld on closed stock. The
//! drawing can reserve metal around the seam independently of any
//! machine search, cleaning or alignment cycle.
use super::{Face, Feature, On, Problem, Section, Shape, TubePart, fmt, web};
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;
mod line;
mod projected;
mod suggest;
pub use line::WeldLine;
use projected::Projection;

#[cfg(test)]
mod tests;

const EPS: f64 = 1e-6;
const SCOPE: &str =
    "Drawing requirement only. Verify the stock, weld position and machine setup separately. End cuts cross the seam.";

/// Positive Across has the same meaning as on a hole.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Weld {
    pub on: On,
    pub across: f64,
    #[serde(default)]
    pub clearance_mm: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct WeldGap {
    pub feature: usize,
    pub outside_mm: f64,
    pub inside_mm: Option<f64>,
    pub minimum_mm: f64,
}
impl WeldGap {
    pub fn gap(self) -> f64 {
        self.minimum_mm
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WeldCheck {
    pub position: Weld,
    pub closest: Option<WeldGap>,
    pub crossing: Vec<usize>,
    pub conflicts: Vec<WeldGap>,
    pub note: &'static str,
}

fn flat(s: &Section, face: Face) -> f64 {
    s.half_span(face) - s.corner_radius().max(s.wall + s.inner_corner())
}

impl Weld {
    pub fn new(s: &Section, on: On, across: f64, clearance_mm: f64) -> Result<Self, String> {
        if !clearance_mm.is_finite() || clearance_mm < 0. {
            return Err(
                "Give a nonnegative distance in mm from the weld centre line. Zero records the position only.".into()
            );
        }
        if s.shape.is_open() {
            return Err(
                "Use a longitudinal weld on closed tube only. Clear the weld position for angle or channel.".into()
            );
        }
        let on = match on {
            On::Around(a) if s.shape == Shape::Round => {
                if !a.is_finite() || a.abs() > 360. || across != 0. {
                    return Err("Give a weld angle from -360 to 360 degrees and omit Across on round tube.".into());
                }
                On::Around(a.rem_euclid(360.) + 0.)
            }
            On::Face(face) if s.shape != Shape::Round => {
                if !s.shape.faces().contains(&face) {
                    return Err("On flat oval tube choose the top or bottom flat for a weld.".into());
                }
                let limit = flat(s, face);
                if !across.is_finite() || across.abs() > limit + 1e-9 {
                    return Err(format!(
                        "Keep the weld on the {} flat, within {} mm of its centre line.",
                        face.name(),
                        fmt(limit)
                    ));
                }
                on
            }
            _ => return Err("Choose Around on round tube or an outside face on a box.".into()),
        };
        Ok(Self { on, across: across + 0., clearance_mm })
    }

    pub fn label(self) -> String {
        let number = |v: f64| format!("{v:.6}").trim_end_matches('0').trim_end_matches('.').to_string();
        match self.on {
            On::Face(f) => format!("{} · {} mm across", f.name(), number(self.across)),
            On::Around(a) => format!("{}° round", number(a)),
            _ => self.on.label(),
        }
    }
    // TU342. Clearance affects the drawing. Only the station determines
    // whether two pieces require the same orientation on a bar.
    pub(in crate::engine) fn key(self) -> (u8, u64) {
        match self.on {
            On::Face(face) => (1 + face as u8, (self.across + 0.).to_bits()),
            On::Around(a) | On::Projected(a) => (0, (a + 0.).to_bits()),
        }
    }

    pub(in crate::engine) fn validate(self, s: &Section) -> Result<(), String> {
        if Self::new(s, self.on, self.across, self.clearance_mm)? != self {
            return Err("Reset the saved weld angle on this tube to a station from 0 to 360 degrees.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Occupied {
    number: usize,
    outside: [f64; 2],
    inside: Option<[f64; 2]>,
    projected: Option<Projection>,
}
impl Occupied {
    fn of(s: &Section, number: usize, f: &Feature) -> Result<Self, String> {
        let outside = web::station_range(s, f, false)?;
        let inside = (!f.kind.marking()).then(|| web::station_range(s, f, true)).transpose()?;
        Ok(Self { number, outside, inside, projected: Projection::of(s, f) })
    }
}

// Round coordinates are fractions of a turn and box coordinates are
// mm across the chosen face. Map both skins into the same coordinates.
#[derive(Clone, Copy)]
struct Range {
    lo: f64,
    hi: f64,
    scale: f64,
    period: f64,
}

impl Range {
    fn new(turn: f64, on: On, [a, b]: [f64; 2]) -> Self {
        if let On::Face(face) = on {
            let centre = face.angle() / 360. * turn;
            Self { lo: centre - b, hi: centre - a, scale: 1., period: turn }
        } else {
            Self { lo: a / turn, hi: b / turn, scale: turn, period: 1. }
        }
    }
    fn near(self, t: f64) -> Self {
        let by = ((t - 0.5 * (self.lo + self.hi)) / self.period).round() * self.period;
        Self { lo: self.lo + by, hi: self.hi + by, ..self }
    }
    fn gap(self, t: f64) -> f64 {
        let r = self.near(t);
        (r.lo - t).max(t - r.hi).max(0.) * self.scale
    }
}

struct Stations {
    turns: [f64; 2],
    occupied: Vec<Occupied>,
}

impl Stations {
    fn for_part(p: &TubePart) -> Result<Self, String> {
        let s = &p.section;
        if s.shape.is_open() {
            return Err("Weld position is available for round and box tube.".into());
        }
        let turns = [false, true].map(|inside| web::skin_turn(s, inside));
        if turns.iter().any(|t| !t.is_finite() || *t <= 0.) {
            return Err("Check the two tube diameters or the box wall and bends.".into());
        }
        let occupied = p
            .features
            .iter()
            .enumerate()
            .map(|(i, f)| Occupied::of(s, i + 1, f).map_err(|e| format!("Feature {}. {e}", i + 1)))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { turns, occupied })
    }

    fn report(&self, w: Weld) -> WeldCheck {
        let t = match w.on {
            On::Around(a) | On::Projected(a) => a / 360.,
            On::Face(_) => w.across,
        };
        let mut out =
            WeldCheck { position: w, closest: None, crossing: Vec::new(), conflicts: Vec::new(), note: SCOPE };
        for f in &self.occupied {
            let outside_mm = Range::new(self.turns[0], w.on, f.outside).gap(t);
            let inside_mm = f.inside.map(|v| Range::new(self.turns[1], w.on, v).gap(t));
            let edge = inside_mm.map_or(outside_mm, |v| v.min(outside_mm));
            let minimum_mm = f.projected.map_or(edge, |q| q.gap(t, edge));
            let g = WeldGap { feature: f.number, outside_mm, inside_mm, minimum_mm };
            if g.gap() < EPS {
                out.crossing.push(f.number)
            }
            if g.gap() < w.clearance_mm - EPS {
                out.conflicts.push(g)
            }
            if out.closest.is_none_or(|v| v.gap() > g.gap()) {
                out.closest = Some(g)
            }
        }
        out
    }
}

impl TubePart {
    pub fn weld_check(&self) -> Result<Option<WeldCheck>, String> {
        let Some(w) = self.weld else { return Ok(None) };
        w.validate(&self.section)?;
        Ok(Some(Stations::for_part(self)?.report(w)))
    }
}

pub(super) fn problems(p: &TubePart, out: &mut Vec<Problem>) {
    match p.weld_check() {
        Ok(Some(r)) => {
            for g in r.conflicts {
                out.push(Problem{feature:g.feature-1,rule:"TU339",text:format!("Feature {} leaves {:.4} mm to the weld. Keep {} mm clear, move the feature or choose another weld position.",g.feature,g.gap(),r.position.clearance_mm)});
            }
        }
        Ok(None) => {}
        Err(text) => out.push(Problem { feature: 0, rule: "TU337", text }),
    }
}
