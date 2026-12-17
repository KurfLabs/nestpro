//! TL423–424, TU661–664. The start of a wrapped mark can be the
//! midpoint of a straight chord. A few other vertices of a measured
//! curve may stand slightly above or below the nominal cylinder.
//! Neither the stock nor the radial direction changes.

use super::{CutPoint, Feature, Kind, MarkJoins, On, Section, Shape, TOL, V3, place};
use serde::{Deserialize, Serialize};

const LIMIT: f64 = 0.0025;
const STEP: f64 = 0.000001;
const FIT: f64 = 1e-7;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MarkHeights {
    #[serde(default)]
    pub chord_start: bool,
    /// TL470. Only the CAM point record changes. Stock stays full thickness.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub half_gauge: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured: Option<Box<Readings>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Readings {
    pub diameter_mm: f64,
    drawing_crc32: u32,
    pub offsets: Vec<Height>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Height {
    pub point: usize,
    pub offset_mm: f64,
}

/// Detect stale readings after editing a job outside the point editor.
/// An axial move or rotation of the entire stroke keeps local dimensions.
fn stamp(points: &[[f64; 2]]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for &v in points.iter().flatten() {
        h.update(&(v + 0.).to_le_bytes());
    }
    h.finalize()
}

impl MarkHeights {
    pub fn is_empty(&self) -> bool {
        !self.half_gauge && !self.chord_start && self.measured.is_none()
    }

    pub fn set_chord(&mut self, on: bool) {
        self.chord_start = on;
        if !on && self.measured.as_ref().is_some_and(|m| m.offsets.is_empty()) {
            self.measured = None;
        }
    }

    pub fn label(&self) -> String {
        let mut text = if let Some(m) = &self.measured {
            let peak = m.offsets.iter().map(|x| x.offset_mm.abs()).fold(0., f64::max);
            match m.offsets.len() {
                0 => String::new(),
                n => format!("{n} radial offset{} · max {peak:.6} mm", if n == 1 { "" } else { "s" }),
            }
        } else {
            String::new()
        };
        if self.chord_start {
            if !text.is_empty() {
                text.push_str(" · ");
            }
            text.push_str("Chord start");
        }
        if self.half_gauge {
            if !text.is_empty() {
                text.push_str(" · ");
            }
            text.push_str("Half CAM gauge");
        }
        text
    }

    /// TU665. Recover the junction once, and never write a second
    /// height for the closing copy of the first point.
    pub(in crate::engine) fn recover(s: &Section, f: &Feature, measured: &[V3]) -> Result<Self, String> {
        let Kind::Mark { points, joins, .. } = &f.kind else { return Err("Select a marking stroke.".into()) };
        if !matches!(f.on, On::Around(_))
            || s.shape != Shape::Round
            || points.len() != measured.len()
            || !f.kind.closed()
            || measured.len() < 3
            || measured.iter().flatten().any(|x| !x.is_finite())
        {
            return Err("Only a complete closed mark wrapped around round tube can supply heights.".into());
        }
        let radius = s.width / 2.;
        let last = measured.len() - 1;
        let delta = |q: V3| q[1].hypot(q[2]) - radius;
        if distance(measured[0], measured[last]) > FIT {
            return Err("The closing mark points need different heights. Keep the original path.".into());
        }
        let chord_start = last >= 3
            && joins.contains(2)
            && joins.contains(last)
            && delta(measured[0]) <= -STEP
            && delta(measured[1]).abs() < STEP
            && delta(measured[last - 1]).abs() < STEP
            && distance(midpoint(measured[1], measured[last - 1]), measured[0]) <= FIT;
        let mut offsets = Vec::new();
        for (k, &p) in measured[..last].iter().enumerate() {
            let e = delta(p);
            if e.abs() > LIMIT {
                return Err("A mark height exceeds 0.0025 mm. Review the original stroke.".into());
            }
            if e.abs() >= STEP && !(chord_start && k == 0) {
                offsets.push(Height { point: k + 1, offset_mm: (e / STEP).round() * STEP });
            }
        }
        if offsets.is_empty() && !chord_start {
            return Ok(Self::default());
        }
        let result = Self {
            chord_start,
            half_gauge: false,
            measured: Some(Box::new(Readings { diameter_mm: s.width, drawing_crc32: stamp(points), offsets })),
        };
        let rebuilt = result.path(s, f, points, joins)?;
        if rebuilt.iter().zip(measured).any(|(q, &p)| distance(q.p, p) > STEP + FIT) {
            return Err("The recovered mark heights miss the original stroke. Keep the original path.".into());
        }
        Ok(result)
    }

    fn path(&self, s: &Section, f: &Feature, points: &[[f64; 2]], joins: &MarkJoins) -> Result<Vec<CutPoint>, String> {
        const CLEAR: &str = "Clear mark heights before changing the stroke, projection or diameter.";
        let r = s.width / 2.;
        if s.shape != Shape::Round
            || !matches!(f.on, On::Around(_))
            || !f.kind.closed()
            || f.tabs.is_some()
            || !r.is_finite()
            || r <= LIMIT
            || !f.along.is_finite()
            || !f.across.is_finite()
        {
            return Err(format!("Heights need a closed, wrapped mark on a round tube. {CLEAR}"));
        }
        let step = (8. * r * TOL).sqrt().max(0.2);
        if points.windows(2).any(|p| (p[0][1] - p[1][1]).abs() > step) {
            return Err(format!("A measured span needs extra contacts. {CLEAR}"));
        }
        let last = points.len() - 1;
        let mut path: Vec<_> = points
            .iter()
            .map(|&uv| {
                let (p, n) = place(s, f, uv);
                CutPoint { p, normal: n, tool: n }
            })
            .collect();
        if let Some(m) = &self.measured {
            if m.diameter_mm != s.width
                || m.drawing_crc32 != stamp(points)
                || m.offsets.is_empty() && !self.chord_start
                || m.offsets.len() > last
            {
                return Err(CLEAR.into());
            }
            let mut previous = 0;
            for h in &m.offsets {
                if h.point <= previous
                    || h.point > last
                    || !h.offset_mm.is_finite()
                    || !(STEP..=LIMIT).contains(&h.offset_mm.abs())
                    || (self.chord_start && [1, 2, last].contains(&h.point))
                {
                    return Err(format!("Give one bounded radial offset per distinct point in order. {CLEAR}"));
                }
                let q = &mut path[h.point - 1];
                for i in 1..=2 {
                    q.p[i] = q.normal[i] * (r + h.offset_mm);
                }
                previous = h.point;
            }
        }
        if self.chord_start {
            if last < 3
                || !joins.contains(2)
                || !joins.contains(last)
                || (0..2).any(|k| ((points[1][k] + points[last - 1][k]) / 2. - points[0][k]).abs() > FIT)
            {
                return Err("Place point 1 midway between its neighbours. Close the wrapped mark and join spans at point 2 and the last distinct point.".into());
            }
            let centre = midpoint(path[1].p, path[last - 1].p);
            let drop = r - centre[1].hypot(centre[2]);
            if !(STEP..=LIMIT).contains(&drop) {
                return Err("The mark start must lie 0.000001 to 0.0025 mm below the cylinder. Check the chord length or switch off Chord start.".into());
            }
            path[0].p = centre;
        }
        path[last].p = path[0].p;
        // The closest point of each contact segment to the tube axis
        // can lie between vertices. Keep the ordinary chord tolerance.
        for pair in path.windows(2) {
            let [_, y, z] = pair[0].p;
            let dy = pair[1].p[1] - y;
            let dz = pair[1].p[2] - z;
            let den = dy * dy + dz * dz;
            let t = if den == 0. { 0. } else { (-(y * dy + z * dz) / den).clamp(0., 1.) };
            if !((y + t * dy).hypot(z + t * dz) >= r - TOL) {
                return Err(format!("A mark segment strays more than {TOL} mm inside the cylinder. {CLEAR}"));
            }
        }
        Ok(path)
    }
}

fn midpoint(a: V3, b: V3) -> V3 {
    std::array::from_fn(|k| (a[k] + b[k]) * 0.5)
}
fn distance(a: V3, b: V3) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

pub(super) fn path(s: &Section, f: &Feature) -> Result<Option<Vec<CutPoint>>, String> {
    let Kind::Mark { points, joins, heights } = &f.kind else { return Ok(None) };
    if heights.half_gauge && (s.shape != Shape::Round || !matches!(f.on, On::Around(_)) || !f.kind.closed()) {
        return Err("Use Half CAM gauge only on a closed mark wrapped around round tube.".into());
    }
    // TU813. Changing just the CAM field must preserve subdivision.
    if !heights.chord_start && heights.measured.is_none() {
        return Ok(None);
    }
    f.kind.check()?;
    heights.path(s, f, points, joins).map(Some)
}

#[cfg(test)]
mod tests;
