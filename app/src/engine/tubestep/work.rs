//! TU251. Every face left after recognizing the stock belongs to a
//! connected cut. A blind pocket cannot acquire a matching exit on a
//! different feature elsewhere on the part.
use super::{
    Result,
    border::Skin,
    geometry::{ANGLE, Axes, Curve, EPS, Surface, V},
    opening::{self, Stroke},
    p21::Id,
    recognize::Fit,
    shell::{Shell, Use},
};
use crate::engine::tube::{self, Feature, On};
use std::collections::{BTreeMap, BTreeSet};

const THROUGH: &str = "Choose a complete STEP through cut with the same opening on the outside and inside. Blind cuts, countersinks and pockets need separate work.";
const DIRECTION: &str =
    "STEP opening requires different head directions. Choose a straight through cut normal to the face.";
const BREAK: &str = "A STEP cut breaks into an end, corner, root or toe. Review the opening as a drawing.";

#[derive(Clone, Copy)]
struct View {
    axes: Axes,
    tool: V,
    across: V,
    on: On,
}
impl View {
    fn round(fit: &Fit, s: &Shell, group: &[usize], probe: V) -> Result<Self> {
        let dirs = || group.iter().map(|&i| s.faces[i].surface);
        let direction = if let Some(wall) = dirs().find(|w| w.radius.is_some()) {
            fit.axes.dir(wall.axis).yz()
        } else {
            dirs().map(|w| fit.axes.dir(w.axis).cross(V::X)).find(|n| n.length() > ANGLE).ok_or(DIRECTION)?
        };
        let mut tool = direction.unit()?;
        if fit.axes.local(probe).dot(tool) < 0. {
            tool = -tool
        }
        let angle = super::clean((-tool.1).atan2(tool.2).to_degrees()).rem_euclid(360.);
        Ok(Self { axes: fit.axes, tool, across: tool.cross(V::X), on: On::Projected(angle) })
    }
    fn from_skin(fit: &Fit, skin: Skin) -> Result<Self> {
        match skin {
            Skin::Flat { face, .. } => Ok(Self {
                axes: fit.axes,
                tool: V::of(face.normal()),
                across: V::of(face.across()),
                on: On::Face(face),
            }),
            Skin::Round { .. } => Err("A STEP opening on round tube needs a verified projected boundary.".into()),
            Skin::Bend => Err(BREAK.into()),
        }
    }
    fn project(self, p: V) -> V {
        let q = self.axes.local(p);
        V(q.0, q.dot(self.across), 0.)
    }
    fn cuts(self, surface: Surface) -> bool {
        let d = self.axes.dir(surface.axis);
        match surface.radius {
            Some(_) => !surface.convex && d.cross(self.tool).length() <= ANGLE,
            None => d.dot(self.tool).abs() <= ANGLE,
        }
    }
    fn stroke(self, s: &Shell, wall: Surface, e: Use) -> Result<Stroke> {
        let a = self.project(e.at(0.));
        let b = self.project(e.at(1.));
        let stock = s.faces[e.other].surface;
        if stock.radius.is_some() && [0., 0.5, 1.].into_iter().any(|t| self.axes.local(e.at(t)).dot(self.tool) <= EPS) {
            return Err(DIRECTION.into());
        }
        let arc = match (wall.radius, e.curve) {
            (Some(r), Curve::Crossing { id, .. }) => {
                let tool = self.axes.y * self.tool.1 + self.axes.z * self.tool.2;
                let sweep = s.splines[&id].sweep(stock, wall, tool, e.forward)?;
                Some((self.project(wall.origin), r, sweep))
            }
            // On the near half of the tube a plane parallel to the tool
            // projects this conic to a straight side of the opening.
            (None, Curve::Arc { sweep, .. })
                if stock.radius.is_some() && sweep.abs() <= std::f64::consts::PI && (a - b).length() > EPS =>
            {
                None
            }
            (None, Curve::Line { .. }) if (a - b).length() > EPS => None,
            (Some(r), Curve::Arc { sweep, .. }) => {
                let c = self.project(wall.origin);
                if ((a - c).length() - r).abs() > EPS || ((b - c).length() - r).abs() > EPS {
                    return Err(DIRECTION.into());
                }
                Some((c, r, sweep.abs()))
            }
            _ => return Err(DIRECTION.into()),
        };
        Ok(Stroke { a, b, arc })
    }
}

fn ordered(mut map: BTreeMap<Id, (Id, Stroke)>) -> Result<Vec<Stroke>> {
    let mut out = Vec::with_capacity(map.len());
    let first = *map.keys().next().ok_or(THROUGH)?;
    let mut id = first;
    loop {
        let (end, stroke) = map.remove(&id).ok_or(THROUGH)?;
        out.push(stroke);
        id = end;
        if id == first {
            break;
        }
    }
    if !map.is_empty() {
        return Err(THROUGH.into());
    }
    Ok(out)
}

fn identify(fit: &Fit, s: &Shell, component: &[usize]) -> Result<Feature> {
    let mut view = None;
    let mut at = [BTreeMap::new(), BTreeMap::new()];
    let mut sides = Vec::new();
    for &id in component {
        let f = &s.faces[id];
        let mut touched = [false; 2];
        for &edge in f.edges() {
            let Some(skin) = fit.walls[edge.other] else {
                if fit.caps.contains(&edge.other) {
                    return Err(BREAK.into());
                }
                sides.push(edge);
                continue;
            };
            let inside = match skin {
                Skin::Flat { inside, .. } | Skin::Round { inside } => inside,
                Skin::Bend => return Err(BREAK.into()),
            };
            let v = if matches!(skin, Skin::Round { .. }) {
                if let Some(v) = view { v } else { View::round(fit, s, component, edge.at(0.5))? }
            } else {
                View::from_skin(fit, skin)?
            };
            if view.replace(v).is_some_and(|old: View| old.on != v.on) || !v.cuts(f.surface) {
                return Err(DIRECTION.into());
            }
            let mut e = edge;
            let stock = s.faces[e.other].surface;
            let mid = e.at(0.5);
            let n = f.surface.normal(mid)?;
            let expected = n.cross(stock.normal(mid)?).unit()?;
            if !expected.same(e.tangent(0.5)?) && !matches!(e.curve, Curve::Crossing { .. }) {
                return Err(THROUGH.into());
            }
            if inside {
                e.forward = !e.forward;
                e.ids.reverse()
            }
            let i = usize::from(inside);
            touched[i] = true;
            let stroke = v.stroke(s, f.surface, e)?;
            if at[i].insert(e.ids[0], (e.ids[1], stroke)).is_some() {
                return Err(THROUGH.into());
            }
        }
        if touched.contains(&false) {
            return Err(THROUGH.into());
        }
    }
    let v = view.ok_or(THROUGH)?;
    for e in sides {
        if !matches!(e.curve, Curve::Line { .. })
            || !v.project(e.at(0.)).near(v.project(e.at(1.)))
            || !(at[0].contains_key(&e.ids[0]) && at[1].contains_key(&e.ids[1])
                || at[0].contains_key(&e.ids[1]) && at[1].contains_key(&e.ids[0]))
        {
            return Err(THROUGH.into());
        }
    }
    let [outer, inner] = at;
    opening::identify(v.on, &ordered(outer)?, &ordered(inner)?)
}

pub(super) fn apply(s: &Shell, fit: &mut Fit) -> Result<()> {
    let mut unseen = BTreeSet::new();
    for (i, face) in s.faces.iter().enumerate() {
        if fit.caps.contains(&i) {
            continue;
        }
        if fit.walls[i].is_none() {
            unseen.insert(i);
            continue;
        }
        for edge in face.edges().filter(|e| fit.walls[e.other].is_some()) {
            if !matches!(edge.curve, Curve::Line { .. })
                || !fit.axes.local(edge.at(0.)).yz().near(fit.axes.local(edge.at(1.)).yz())
            {
                return Err(BREAK.into());
            }
        }
    }
    let mut features = Vec::new();
    while let Some(seed) = unseen.pop_first() {
        let mut group = vec![seed];
        let mut i = 0;
        while i < group.len() {
            for e in s.faces[group[i]].edges() {
                if unseen.remove(&e.other) {
                    group.push(e.other)
                }
            }
            i += 1;
        }
        if group.len() > 256 || features.len() >= 512 {
            return Err("Choose a simpler STEP part with at most 512 openings and 256 faces per opening.".into());
        }
        let feature =
            identify(fit, s, &group).map_err(|e| format!("STEP opening by face #{}. {e}", s.faces[seed].id))?;
        features.push(feature)
    }
    features.sort_by(|a, b| a.along.total_cmp(&b.along));
    for f in features {
        fit.part.add_feature(f)?;
    }
    if let Some(problem) = tube::problems(&fit.part).first() {
        return Err(format!("Check STEP opening {}. {}", problem.feature + 1, problem.text));
    }
    Ok(())
}
