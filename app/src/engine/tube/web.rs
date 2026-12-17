//! The nominal metal left between openings (TU330–336).
//! Check the two skins separately. A kerf, a lead, the scrap split
//! and cuts on the ends of the part do not define an opening here.
use super::{Feature, Problem, TubePart};
use develop::Surface;
use distance::Outline;
use serde::Serialize;

mod develop;
mod distance;
#[cfg(test)]
mod tests;

const EPS: f64 = 1e-6;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct WebPair {
    /// Feature numbers, starting at one and including skipped marks.
    pub first: usize,
    pub second: usize,
    pub outside_mm: f64,
    pub inside_mm: f64,
}

impl WebPair {
    pub fn gap(self) -> f64 {
        self.outside_mm.min(self.inside_mm)
    }
    pub fn surface(self) -> &'static str {
        if (self.outside_mm - self.inside_mm).abs() < EPS {
            "both surfaces"
        } else if self.inside_mm < self.outside_mm {
            "inside"
        } else {
            "outside"
        }
    }
    pub fn description(self) -> String {
        format!("Features {} and {} leave {:.4} mm of web ({}).", self.first, self.second, self.gap(), self.surface())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WebCheck {
    pub minimum_mm: Option<f64>,
    pub openings: usize,
    pub pairs: usize,
    pub closest: Option<WebPair>,
    pub below_minimum: usize,
    /// Show the tightest pair involving each affected feature once.
    pub conflicts: Vec<WebPair>,
    pub note: &'static str,
}

struct Opening {
    number: usize,
    left: f64,
    right: f64,
    outer: Outline,
    inner: Outline,
}

impl Opening {
    fn new(k: usize, feature: &Feature, outer: &Surface<'_>, inner: &Surface<'_>) -> Result<Self, String> {
        let [min, max] = feature.kind.limits();
        Ok(Self {
            number: k + 1,
            left: feature.along + min[0],
            right: feature.along + max[0],
            outer: outer.outline(feature)?,
            inner: inner.outline(feature)?,
        })
    }
}

fn update(pair: &mut Option<WebPair>, candidate: WebPair) {
    if pair.is_none_or(|p| {
        candidate.gap() < p.gap()
            || (candidate.gap() == p.gap() && (candidate.first, candidate.second) < (p.first, p.second))
    }) {
        *pair = Some(candidate);
    }
}

impl TubePart {
    /// TU330. Zero clears a previous requirement, including on a copy.
    pub fn set_min_web(&mut self, value: f64) -> Result<(), String> {
        if !value.is_finite() || value < 0. {
            return Err("Enter a minimum web in mm, or use zero to clear it.".into());
        }
        self.min_web = (value > 0.).then_some(value);
        Ok(())
    }

    pub fn web_check(&self) -> Result<WebCheck, String> {
        let minimum = self.min_web.unwrap_or(0.);
        if !minimum.is_finite() || minimum < 0. {
            return Err("Enter a minimum web in mm, or use zero to clear it.".into());
        }
        let outer = Surface::new(&self.section, false);
        let inner = Surface::new(&self.section, true);
        let mut openings = Vec::new();
        for (i, f) in self.features.iter().enumerate() {
            if f.kind.marking() || f.kind.scrap_split() {
                continue;
            }
            let one = Opening::new(i, f, &outer, &inner).map_err(|e| format!("Feature {}. {e}", i + 1))?;
            openings.push(one);
        }
        openings.sort_by(|a, b| a.left.total_cmp(&b.left).then(a.number.cmp(&b.number)));
        let mut closest = None;
        let mut neighbours = vec![None; self.features.len()];
        let mut below_minimum = 0;
        let mut budget = 20_000_000;
        for (i, a) in openings.iter().enumerate() {
            for b in &openings[i + 1..] {
                // All developments preserve X. Nothing further along
                // can be a closer pair or violate the required web.
                if closest.is_some_and(|pair: WebPair| b.left - a.right > pair.gap().max(minimum) + EPS) {
                    break;
                }
                let candidate = WebPair {
                    first: a.number.min(b.number),
                    second: a.number.max(b.number),
                    outside_mm: a.outer.gap(&b.outer, outer.turn, &mut budget)?,
                    inside_mm: a.inner.gap(&b.inner, inner.turn, &mut budget)?,
                };
                update(&mut closest, candidate);
                if candidate.gap() < minimum - EPS {
                    below_minimum += 1;
                    update(&mut neighbours[a.number - 1], candidate);
                    update(&mut neighbours[b.number - 1], candidate);
                }
            }
        }
        let mut conflicts = neighbours.into_iter().flatten().collect::<Vec<_>>();
        conflicts.sort_by_key(|p| (p.first, p.second));
        conflicts.dedup();
        let n = openings.len();
        Ok(WebCheck {
            minimum_mm: self.min_web,
            openings: n,
            pairs: n * n.saturating_sub(1) / 2,
            closest,
            below_minimum,
            conflicts,
            note: "Estimated between openings on both developed surfaces. Excludes kerf, leads, end cuts, marks and scrap splits.",
        })
    }
}

pub(super) fn problems(part: &TubePart, check: &Result<WebCheck, String>, out: &mut Vec<Problem>) {
    let Some(required) = part.min_web else { return };
    match check {
        Err(text) => out.push(Problem { feature: 0, rule: "TU330", text: text.clone() }),
        Ok(report) => {
            for pair in &report.conflicts {
                out.push(Problem {
                    feature: pair.second - 1,
                    rule: "TU330",
                    text: format!(
                        "{} Keep at least {required} mm between openings. Move or resize one of them.",
                        pair.description()
                    ),
                })
            }
        }
    }
}

/// TU338. The projection of a connected edge onto the station axis
/// is a single interval, including for a stroke or a split in waste.
/// Keep both limits on the same turn, even when they straddle zero.
pub(super) fn skin_turn(s: &super::Section, inside: bool) -> f64 {
    Surface::new(s, inside).turn.unwrap_or(0.)
}

pub(super) fn station_range(s: &super::Section, f: &Feature, inside: bool) -> Result<[f64; 2], String> {
    use super::{On, Shape, contour, profile, projection};
    let [a, b] = f.kind.limits();
    let (lo, hi) = (f.across + a[1], f.across + b[1]);
    let surface = Surface::new(s, inside);
    if !lo.is_finite() || !hi.is_finite() || lo > hi {
        return Err("Check the feature limits before choosing a weld.".into());
    }
    let turn = surface.turn.ok_or("Choose closed tube for a weld position.")?;
    Ok(match f.on {
        On::Face(face) if contour::wraps(s, f) => {
            let anchor = profile::centre(s, face);
            [surface.box_station(anchor - hi), surface.box_station(anchor - lo)]
        }
        On::Face(face) if s.shape != Shape::Round => {
            let mid = face.angle() / 360. * turn;
            [mid - hi, mid - lo]
        }
        On::Around(angle) | On::Projected(angle) if s.shape == Shape::Round => {
            let r = turn / std::f64::consts::TAU;
            let projected = matches!(f.on, On::Projected(_));
            if projected {
                projection::check(s, f)?
            }
            let station = |u: f64| {
                r * (angle.rem_euclid(360.).to_radians()
                    - if projected { (u / r).clamp(-1., 1.).asin() } else { u * 2. / s.width })
            };
            [station(hi), station(lo)]
        }
        _ => return Err("Place the feature on the correct tube section.".into()),
    })
}
