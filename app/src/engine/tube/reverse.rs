//! TU767–770. Turn the material end for end by a rigid half-turn.
//! Reversing X requires reversing one direction in the transverse plane.
use super::{EndCut, Face, Feature, Kind, On, Section, Shape, TubePart, Weld};

impl Section {
    pub fn reversed(&self) -> Self {
        let mut s = self.clone();
        if matches!(s.shape, Shape::Angle | Shape::AngleMirrored) {
            std::mem::swap(&mut s.width, &mut s.height);
            s.square_toe = s.square_toe.map(|face| s.shape.reverse_face(face));
        }
        s
    }
}

impl Shape {
    // The two ends use opposite signs for the axial gradient already.
    // In the YZ plane we act on (top, -side) just like a displacement.
    fn transverse(self, [y, z]: [f64; 2]) -> [f64; 2] {
        match self {
            Self::Angle => [z, y],
            Self::AngleMirrored => [-z, -y],
            Self::CChannel | Self::CChannelMirrored => [y, -z],
            Self::Round | Self::Rectangular | Self::Square | Self::FlatOval | Self::Channel => [-y, z],
        }
    }
    pub fn reverse_face(self, f: Face) -> Face {
        let [_, y, z] = f.normal();
        match self.transverse([y, z]) {
            [y, _] if y > 0. => Face::OtherSide,
            [y, _] if y < 0. => Face::Side,
            [_, z] if z > 0. => Face::Top,
            _ => Face::Bottom,
        }
    }
    fn reverse_position(self, on: On) -> On {
        match on {
            On::Face(f) => On::Face(self.reverse_face(f)),
            On::Around(a) => On::Around((-a).rem_euclid(360.)),
            On::Projected(a) => On::Projected((-a).rem_euclid(360.)),
        }
    }
}

fn end(s: &Section, e: &EndCut) -> EndCut {
    let mut e = e.clone();
    let [y, z] = s.shape.transverse([e.top, -e.side]);
    e.top = y;
    e.side = -z;
    e.copes.reverse();
    for cope in e.copes.iter_mut().flatten() {
        cope.leg = s.shape.reverse_face(cope.leg);
    }
    for step in e.steps.iter_mut().flatten() {
        step.face = s.shape.reverse_face(step.face);
        step.across = -step.across;
    }
    // Only closed stock has an end seam. Preserve the depth of a
    // selected shoulder when several positions share one station.
    if let Some(start) = &mut e.start_at_mm {
        *start = s.perimeter() - *start;
    }
    if let Some(profile) = &mut e.profile {
        let lap = s.perimeter();
        let pts = &mut std::sync::Arc::make_mut(profile).points;
        pts.reverse();
        for q in pts {
            q[0] = lap - q[0];
        }
    }
    e
}

fn half_turn(angle: f64) -> f64 {
    (angle + 180.).rem_euclid(360.)
}

// TU769. The two local axes both change sign. Point order, winding,
// lengths, angular separation and tab distances from the start stay put.
fn feature(p: &TubePart, src: &Feature) -> Result<Feature, String> {
    let mut f = src.clone();
    f.along = p.length - src.along;
    f.across = -src.across;
    f.on = p.section.shape.reverse_position(src.on);
    if let Some(b) = &mut f.finish {
        if b.arc_spacing.is_some()
            || b.cap_reading.is_some()
            || b.projection_reading.is_some()
            || b.rectangle_reading.is_some()
            || b.wrapped_reading.is_some()
        {
            return Err("Clear the measured finish on a copy before reversing this part.".into());
        }
        b.arc_joins_deg = b.arc_joins_deg.map(|pair| pair.map(half_turn));
    }
    if let Some(lead) = f.straight_lead_mut() {
        if lead.midpoint.is_some() {
            return Err("Clear the measured lead midpoint before reversing this part.".into());
        }
        lead.angle = half_turn(lead.angle);
    }
    match &mut f.kind {
        Kind::Mark { points, heights, .. } => {
            if heights.measured.is_some() {
                return Err("Clear the measured mark heights before reversing this part.".into());
            }
            for q in points {
                *q = q.map(|v| -v);
            }
        }
        Kind::Contour { points } => {
            for q in points {
                *q = q.map(|v| -v);
            }
        }
        Kind::ScrapSplit { .. } => {}
        Kind::Hole { .. } | Kind::Rectangle { .. } | Kind::Slot { .. } => {
            // An explicit lead or tab refers to the original contact,
            // even if its polar angle came from the automatic entry.
            f.entry_angle = match src.entry_angle {
                Some(a) => Some(half_turn(a)),
                None if src.lead.is_some() || src.tabs.is_some() => {
                    let ([x, y], _) = src.entry_points(1.)?;
                    Some(half_turn(y.atan2(x).to_degrees()))
                }
                None => None,
            };
        }
    }
    Ok(f)
}

impl TubePart {
    pub(in crate::engine) fn reversed_weld(&self) -> Result<Option<Weld>, String> {
        self.weld
            .map(|w| Weld::new(&self.section, self.section.shape.reverse_position(w.on), -w.across, w.clearance_mm))
            .transpose()
    }
    /// TU770. Rebuild the whole part using the same checks as an edit.
    /// No placement may silently discard a measured process option.
    pub fn reversed(&self) -> Result<Self, String> {
        if !self.import_repairs.is_empty() {
            return Err(
                "Keep a repaired drawing in its original orientation. Use a verified drawing for reversal.".into()
            );
        }
        if self.flat_readings.is_some() || self.end_readings.iter().any(Option::is_some) {
            return Err("Clear the measured planes and end readings on a copy before reversing this part.".into());
        }
        let mut result = TubePart::new(
            &self.name,
            self.material,
            &self.material_name,
            self.section.reversed(),
            self.length,
            self.qty,
        )?;
        result.cad_inch = self.cad_inch;
        result.min_web = self.min_web;
        result.weld = self.reversed_weld()?;
        result.set_ends([end(&self.section, &self.ends[1]), end(&self.section, &self.ends[0])])?;
        for (i, f) in self.features.iter().enumerate() {
            feature(self, f).and_then(|q| result.add_feature(q)).map_err(|e| format!("Feature {}. {e}", i + 1))?;
        }
        if let Some(q) = super::problems(&result).first() {
            return Err(format!("Check the reversed part. {}", q.text));
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests;
