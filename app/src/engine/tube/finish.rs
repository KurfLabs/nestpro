//! TU177–179. Two positions along the true outline, measured backwards
//! from closure. A span boundary is independent of the selected speed.
use super::{Feature, Kind, On, Section, surface::Span};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClosingSpans {
    pub begin_mm: f64,
    pub last_mm: f64,
    #[serde(default)]
    pub join_along: bool,
    /// TU546. Distance of each flat slot join from tangency into the straight.
    #[serde(default, skip_serializing_if = "no_run")]
    pub cap_run_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap_reading: Option<super::slot::Reading>,
    /// TU569. Height of a measured transverse slot at its entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection_reading: Option<ProjectionReading>,
    /// TU631. A measured variation in the spacing on a projected circle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc_spacing: Option<std::sync::Arc<super::super::tubelt8::pitch::Reading>>,
    /// TU671. Four independent short lengths where a finish crosses a corner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rectangle_reading: Option<crate::engine::tubelt8::rectangles::Reading>,
    /// TU728. Retain the entry and knot directions on a wrapped rectangle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrapped_reading: Option<std::sync::Arc<crate::engine::tubelt8::wrapped::Reading>>,
    /// TU295. The two joins of the drawing arcs, independent of entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc_joins_deg: Option<[f64; 2]>,
    /// TU296. Optional stations between the beginning and final span.
    #[serde(default, skip_serializing_if = "empty_stops")]
    pub intermediate_mm: [Option<f64>; 2],
}

/// The original slot dimensions accompany the height. Changing stock,
/// width, length or the location of entry needs a fresh reading.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectionReading {
    pub outside_mm: f64,
    pub width_mm: f64,
    pub length_mm: f64,
    pub entry_across_mm: f64,
    pub entry_height_mm: f64,
}

fn no_run(run: &f64) -> bool {
    *run == 0.
}

fn empty_stops(v: &[Option<f64>; 2]) -> bool {
    *v == [None, None]
}

impl Default for ClosingSpans {
    fn default() -> Self {
        Self {
            begin_mm: 5.,
            last_mm: 1.,
            join_along: false,
            cap_run_mm: 0.,
            cap_reading: None,
            projection_reading: None,
            arc_spacing: None,
            rectangle_reading: None,
            wrapped_reading: None,
            arc_joins_deg: None,
            intermediate_mm: [None, None],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FinishBasis {
    Specified,
    EstimatedQuarter,
    EstimatedWindow,
    Nominal,
}

/// TU436. Requested distances and their origin for a study.
/// The nominal distances can fall outside a very small opening.
#[derive(Clone, Debug, Serialize)]
pub struct FinishPlan {
    pub basis: FinishBasis,
    #[serde(flatten)]
    pub spans: ClosingSpans,
}

impl ClosingSpans {
    #[cfg(test)]
    pub(crate) fn example_projection() -> Self {
        // TU574. Natural spline of the 0°, 2°, 4° and tangent
        // stations on a 40 mm circle, evaluated at 0.9 mm across.
        Self {
            projection_reading: Some(ProjectionReading {
                outside_mm: 40.,
                width_mm: 12.,
                length_mm: 16.,
                entry_across_mm: 0.9,
                entry_height_mm: 19.9802247756592,
            }),
            ..Default::default()
        }
    }
    #[cfg(test)]
    pub(crate) fn example_slot() -> Self {
        Self {
            cap_run_mm: 0.012,
            cap_reading: Some(super::slot::Reading {
                width_mm: 8.,
                length_mm: 18.,
                run_mm: 0.012,
                centre_from_join_mm: 0.0115,
                reverse_grid: [true, false],
            }),
            ..Default::default()
        }
    }
    // TU727. If a whole entered outline is shorter than the normal
    // finishing allowance, use thirds and report the estimate.
    fn short_window(f: &Feature) -> Option<Self> {
        let Kind::Contour { points } = &f.kind else { return None };
        let length = points.windows(2).map(|p| (p[0][0] - p[1][0]).hypot(p[0][1] - p[1][1])).sum::<f64>();
        (length < 5.001).then(|| Self { begin_mm: length * (2. / 3.), last_mm: length / 3., ..Self::default() })
    }

    pub fn plan(f: &Feature) -> FinishPlan {
        if let Some(spans) = f.finish.clone() {
            FinishPlan { basis: FinishBasis::Specified, spans }
        } else if let Some(spans) = Self::short_window(f) {
            FinishPlan { basis: FinishBasis::EstimatedWindow, spans }
        } else if let Some(spans) = Self::estimated_flat(f) {
            FinishPlan { basis: FinishBasis::EstimatedQuarter, spans }
        } else {
            FinishPlan { basis: FinishBasis::Nominal, spans: Self::selected(f) }
        }
    }

    /// TU195. If a projected circle has less than the first closing
    /// distance in its last drawing quarter, use an axial diameter join.
    pub fn selected(f: &Feature) -> Self {
        f.finish.clone().unwrap_or_else(|| {
            let mut spans = Self::short_window(f).unwrap_or_default();
            if let (On::Projected(_), Kind::Hole { diameter }) = (f.on, &f.kind) {
                spans.join_along = diameter * std::f64::consts::PI / 4. <= spans.begin_mm;
            }
            spans
        })
    }

    /// TU433–435, TU898–900. An axial slot ends on the same quarter
    /// circle as a hole. Moving the cap centre leaves both distances
    /// unchanged. A shifted entry or a rotated straight changes the arc.
    pub fn estimated_flat(f: &Feature) -> Option<Self> {
        if f.finish.is_some() || f.tabs.is_some() || !matches!(f.on, On::Face(_)) {
            return None;
        }
        let diameter = match f.kind {
            Kind::Hole { diameter } => diameter,
            Kind::Slot { length, width, angle } if length.is_finite() && length > width => {
                // TU900. Restrict both the bearing and its displacement at
                // the tip. A small angle alone can hide a long straight.
                let axis = ((angle + 90.).rem_euclid(180.) - 90.).abs();
                let entry = (f.entry_angle.unwrap_or(0.) + 180.).rem_euclid(360.) - 180.;
                if !axis.is_finite() || axis > 1e-7 || (axis + entry.abs()).to_radians() * length / 2. > 1e-7 {
                    return None;
                }
                width
            }
            _ => return None,
        };
        let entry = f.entry_angle.unwrap_or(0.).rem_euclid(360.);
        if !entry.is_finite() || entry.min(360. - entry) > 1e-7 {
            return None;
        }
        let r = diameter / 2.;
        let ideal = Self::default();
        let quarter = r * std::f64::consts::FRAC_PI_2;
        let fraction = ideal.begin_mm / quarter;
        let (arc, t, wide) = if (0.31..=0.76).contains(&fraction) {
            (quarter, fraction, false)
        } else if r <= 20. && fraction > 0. && fraction <= 0.25 {
            // TU899. Use the last half of a broad quarter only while
            // the first boundary is in its closing half. Leave the
            // uncertain transition between the two size bands nominal.
            (quarter / 2., 2. * fraction, true)
        } else {
            return None;
        };
        // The first deviation reverses either side of the midpoint
        // and tends to zero quadratically. Both fits are dimensionless.
        let u = (0.5 - t).abs();
        let curve = 0.0163255731 + u * (-0.0994309508 + u * (0.2214410583 - 0.1734991744 * u));
        let scale = if wide { (curve + 0.01332462215 * t.powi(3)) / 16. } else { curve };
        let delta = u * u * scale;
        let begin_mm = ideal.begin_mm + arc * delta.copysign(0.5 - t);
        // The final division lies on the remaining arc. Its small
        // relative displacement varies with the fourth power of the turn.
        let x = (begin_mm / r).powi(2);
        let offset = ideal.last_mm / begin_mm - ideal.last_mm / ideal.begin_mm;
        let correction = x * x * (0.01346871695 - 0.00026156439 * x)
            / (1. + x * (1.605571147 + 0.022866428 * x) + offset * (3.68711239 + 9.88006866 * x));
        let last_mm = ideal.last_mm * (1. + correction);
        // TU435. Keep one nanometre in the two estimated lengths.
        // Finer digits are below the uncertainty of the fit.
        let nanometres = |v: f64| (v * 1_000_000.).round() / 1_000_000.;
        Some(Self { begin_mm: nanometres(begin_mm), last_mm: nanometres(last_mm), ..ideal })
    }

    pub fn supports(f: &Feature) -> bool {
        f.tabs.is_none()
            && match f.on {
                On::Face(_) => matches!(
                    f.kind,
                    Kind::Hole { .. } | Kind::Slot { .. } | Kind::Rectangle { .. } | Kind::Contour { .. }
                ),
                On::Projected(_) => matches!(f.kind, Kind::Hole { .. } | Kind::Slot { .. }),
                On::Around(_) => f.kind.contour() || matches!(f.kind, Kind::Rectangle { corner: 0., .. }),
            }
    }

    pub fn accepts_stops(&self, on: On, kind: &Kind) -> bool {
        // TL434, TU703. Grouped slot caps use a separate finish.
        match (on, kind) {
            (On::Projected(_) | On::Face(_), Kind::Hole { .. }) => true,
            (On::Face(_), Kind::Slot { .. }) => self.cap_run_mm == 0. && self.cap_reading.is_none(),
            _ => false,
        }
    }

    /// Keep the first stop when possible. New stations divide the
    /// remaining interval evenly and an invalid interval fails check().
    pub fn set_intermediate_count(&mut self, n: usize) {
        let [first, second] = self.intermediate_mm;
        self.intermediate_mm = match n {
            0 => [None, None],
            1 => [Some(first.unwrap_or((self.begin_mm + self.last_mm) * 0.5)), None],
            _ => {
                let f =
                    first.filter(|v| *v - self.last_mm >= 0.002).unwrap_or((self.begin_mm * 2. + self.last_mm) / 3.);
                [Some(f), Some(second.unwrap_or((f + self.last_mm) * 0.5))]
            }
        };
    }

    pub fn stations(&self) -> impl Iterator<Item = f64> {
        std::iter::once(self.begin_mm).chain(self.intermediate_mm.into_iter().flatten()).chain([self.last_mm])
    }

    pub(in crate::engine) fn check(&self, f: &Feature, s: &Section) -> Result<(), String> {
        if !Self::supports(f) {
            return Err("Set finishing spans on an entered contour, a wrapped sharp rectangle, a flat opening or a projected hole or slot without tabs. Clear them with auto_finish=true before changing to another cut.".into());
        }
        if let Some(r) = &self.wrapped_reading {
            r.check(f, s)?;
        }
        if let Some(r) = self.rectangle_reading {
            r.check(f, self)?;
        }
        if let Some(reading) = &self.arc_spacing {
            reading.check(f, s, self)?;
        }
        if let Some(reading) = self.projection_reading {
            crate::engine::tubelt8::slot_projection::check(reading, f, s)?;
        }
        if self.cap_run_mm != 0. && self.cap_reading.is_none() {
            super::slot::Slot::read(f, self.cap_run_mm, self.cap_reading)?;
        }
        if self.join_along && !matches!(f.kind, Kind::Hole { .. }) {
            return Err("Use a diameter join only on a circular hole. Set join_along=false.".into());
        }
        if self.arc_joins_deg.is_some() || !empty_stops(&self.intermediate_mm) {
            if !empty_stops(&self.intermediate_mm) && !self.accepts_stops(f.on, &f.kind) {
                return Err("Use extra stops on a projected hole, flat hole or flat slot with separate caps. Clear them with finish_stops=none.".into());
            }
            if self.arc_joins_deg.is_some() && !matches!((f.on, &f.kind), (On::Projected(_), Kind::Hole { .. })) {
                return Err(
                    "Use custom arc joins on a projected round hole. Use join_along=false to clear them.".into()
                );
            }
            if let Some(angles) = self.arc_joins_deg {
                if self.join_along {
                    return Err(
                        "Choose two arc joins or a join along the bar. Set join_along=false for custom angles.".into(),
                    );
                }
                if angles.into_iter().any(|a| !(0.0..360.).contains(&a)) {
                    return Err("Give both arc joins in degrees from zero up to, but below, 360.".into());
                }
                let delta = (angles[0] - angles[1]).abs();
                if delta.min(360. - delta) < 0.001 {
                    return Err("Separate the two arc joins by at least 0.001 degree.".into());
                }
            }
            if matches!(self.intermediate_mm, [None, Some(_)])
                || self
                    .stations()
                    .zip(self.stations().skip(1))
                    .any(|(a, b)| !a.is_finite() || !b.is_finite() || a - b < 0.001 - 1e-10)
            {
                return Err(
                    "List finishing positions in descending order from Begin to Last, separated by at least 0.001 mm."
                        .into(),
                );
            }
        }
        let length = if let Kind::Contour { points } = &f.kind {
            points.windows(2).map(|p| (p[0][0] - p[1][0]).hypot(p[0][1] - p[1][1])).sum::<f64>()
        } else if self.cap_reading.is_some() {
            super::slot::Slot::read(f, self.cap_run_mm, self.cap_reading)?.length()
        } else {
            Span::outline(f, Some(s.width * 0.5))?.iter().map(|e| e.length).sum::<f64>()
        };
        if !self.begin_mm.is_finite()
            || !self.last_mm.is_finite()
            || self.last_mm < 0.001
            || self.begin_mm - self.last_mm < 0.001 - 1e-10
            || self.begin_mm > length - 0.001 + 1e-10
        {
            return Err(format!(
                "Keep at least 0.001 mm between the start, both finishing positions and closure. Give finish_last below finish_begin and both below the outline length ({length:.4} mm)."
            ));
        }
        Ok(())
    }

    /// Positions in the same plane as the opening and its entry.
    #[cfg(test)]
    pub fn positions(&self, f: &Feature, s: &Section) -> Result<[[f64; 2]; 2], String> {
        let points = self.contact_points(f, s)?;
        Ok([points[0], points[points.len() - 1]])
    }

    /// TU567. The four joins are common to the nominal and measured caps.
    pub fn cap_joins(&self, f: &Feature) -> Option<[[f64; 2]; 4]> {
        if self.cap_run_mm <= 0. {
            return None;
        }
        let slot = super::slot::Slot::new(f, self.cap_run_mm).ok()?;
        let half = slot.length() * 0.5;
        Some([0., slot.cap, half, half + slot.cap].map(|s| slot.at(s)))
    }

    pub fn joins(&self, f: &Feature) -> Option<[[f64; 2]; 2]> {
        let Kind::Hole { diameter } = f.kind else { return None };
        self.arc_joins_deg.map(|v| {
            v.map(|angle| {
                let (s, c) = angle.to_radians().sin_cos();
                [0.5 * diameter * c, 0.5 * diameter * s]
            })
        })
    }

    pub fn contact_points(&self, f: &Feature, s: &Section) -> Result<Vec<[f64; 2]>, String> {
        self.check(f, s)?;
        if let Kind::Contour { points } = &f.kind {
            return self
                .stations()
                .map(|d| {
                    super::contour::before_end(points, d)
                        .map(|(_, q)| q)
                        .ok_or_else(|| "Move this finishing position nearer to closure.".into())
                })
                .collect();
        }
        if self.cap_reading.is_some() {
            let slot = super::slot::Slot::read(f, self.cap_run_mm, self.cap_reading)?;
            let edge = super::entry::outline(f)?.first().ok_or("Check the slot entry.")?.sample(0.);
            let start = slot.station(edge);
            return Ok(self.stations().map(|d| slot.at(start - d)).collect());
        }
        let edges = Span::outline(f, Some(s.width * 0.5))?;
        let mut positions = vec![[0.; 2]; self.stations().count()];
        for (p, mut remaining) in positions.iter_mut().zip(self.stations()) {
            for e in edges.iter().rev() {
                if remaining <= e.length {
                    *p = e.edge.sample(e.parameter(1. - remaining / e.length));
                    break;
                }
                remaining -= e.length;
            }
        }
        Ok(positions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tube::{Face, Shape, Tabs};

    fn hole(diameter: f64) -> Feature {
        Feature {
            kind: Kind::Hole { diameter },
            on: On::Face(Face::Bottom),
            along: 120.,
            across: 0.,
            entry_angle: None,
            lead: None,
            tabs: None,
            finish: None,
        }
    }

    #[test]
    fn the_estimate_only_splits_the_existing_quarter_arc() {
        for (d, begin, last) in [(9., 4.998881, 1.006636), (12., 4.999882, 1.003014), (20., 5.002349, 1.000598)] {
            let mut f = hole(d);
            for shape in [Shape::Rectangular, Shape::Angle, Shape::AngleMirrored, Shape::Channel, Shape::CChannel] {
                let stock = Section::new(shape, 90., Some(60.), 3., None).unwrap();
                for face in shape.faces() {
                    f.on = On::Face(*face);
                    let plan = ClosingSpans::plan(&f);
                    assert_eq!(plan.basis, FinishBasis::EstimatedQuarter);
                    assert_eq!((plan.spans.begin_mm, plan.spans.last_mm), (begin, last));
                    for (point, distance) in plan.spans.positions(&f, &stock).unwrap().into_iter().zip([begin, last]) {
                        let r = d / 2.;
                        let (s, c) = (distance / r).sin_cos();
                        assert!((point[0] - r * c).hypot(point[1] + r * s) < 1e-9);
                    }
                }
            }
        }
        for step in 0..=10000 {
            let fraction = 0.30 + 0.47 * step as f64 / 10000.;
            let f = hole(20. / (std::f64::consts::PI * fraction));
            let plan = ClosingSpans::plan(&f);
            if (0.31..=0.76).contains(&fraction) {
                assert_eq!(plan.basis, FinishBasis::EstimatedQuarter);
                assert!((4.9988..=5.0025).contains(&plan.spans.begin_mm));
                assert!((1.0005..=1.0081).contains(&plan.spans.last_mm));
                assert!(plan.spans.begin_mm < 5. / fraction);
                assert_eq!(plan.spans.begin_mm >= 5., fraction <= 0.50 || plan.spans.begin_mm == 5.);
            } else {
                assert_eq!(plan.basis, FinishBasis::Nominal);
                assert_eq!(plan.spans, ClosingSpans::default());
            }
        }
    }

    #[test]
    fn axial_slot_and_hole_finish_at_the_same_distance_from_the_cap_tip() {
        let mut f = hole(12.);
        for diameter in [9., 12., 20., 27., 36., 40.] {
            let h = hole(diameter);
            let hp = ClosingSpans::estimated_flat(&h).unwrap();
            for angle in [-180., 0., 180., 360.] {
                for shape in [Shape::Angle, Shape::AngleMirrored, Shape::Channel, Shape::CChannel, Shape::Rectangular] {
                    let s = Section::new(shape, 120., Some(90.), 3., None).unwrap();
                    for face in shape.faces() {
                        f.on = On::Face(*face);
                        f.kind = Kind::Slot { length: diameter + 34., width: diameter, angle };
                        let plan = ClosingSpans::plan(&f);
                        assert_eq!(plan.basis, FinishBasis::EstimatedQuarter);
                        assert_eq!(plan.spans, hp);
                        let v = hp.positions(&f, &s).unwrap();
                        for (point, distance) in v.into_iter().zip([hp.begin_mm, hp.last_mm]) {
                            let r = diameter / 2.;
                            let (sn, c) = (distance / r).sin_cos();
                            assert!((point[0] - 17. - r * c).hypot(point[1] + r * sn) < 1e-9);
                        }
                    }
                }
            }
        }
        for (length, angle, entry, eligible) in [
            (50., 0.00000003, 0., true),
            (50., 180.00000003, 0., true),
            (50., 0., 0.002, false),
            (50., 179.999, 0., false),
            (50., 90., 0., false),
            (50., 45., 45., false),
            (50., f64::NAN, 0., false),
            (2000., 0.00000003, 0., false),
            (50., 0., f64::NAN, false),
            (12., 0., 0., false),
        ] {
            f.kind = Kind::Slot { length, width: 12., angle };
            f.entry_angle = Some(entry);
            assert_eq!(ClosingSpans::estimated_flat(&f).is_some(), eligible);
        }
    }

    #[test]
    fn the_broader_band_is_bounded_and_leaves_the_transition_nominal() {
        for (diameter, begin, last) in [(28., 5.000019, 1.000181), (36., 5.000124, 1.000071), (40., 5.000161, 1.000048)]
        {
            let spans = ClosingSpans::estimated_flat(&hole(diameter)).unwrap();
            assert_eq!((spans.begin_mm, spans.last_mm), (begin, last));
        }
        for i in 0..=15000 {
            let d = 21. + i as f64 * 0.0015;
            let plan = ClosingSpans::plan(&hole(d));
            if (80. / std::f64::consts::PI..=40.).contains(&d) {
                assert_eq!(plan.basis, FinishBasis::EstimatedQuarter);
                assert!((5.0..=5.00017).contains(&plan.spans.begin_mm));
                assert!((1.00004..=1.00026).contains(&plan.spans.last_mm));
            } else {
                assert_eq!(plan.basis, FinishBasis::Nominal);
                assert_eq!(plan.spans, ClosingSpans::default());
            }
        }
    }

    #[test]
    fn preserve_joins_other_profiles_and_manual_stations() {
        let mut f = hole(12.);
        for entry in [None, Some(0.), Some(360.)] {
            f.entry_angle = entry;
            assert!(ClosingSpans::estimated_flat(&f).is_some());
        }
        for entry in [0.02, 90., 180., 270., 359.8, f64::NAN] {
            f.entry_angle = Some(entry);
            assert!(ClosingSpans::estimated_flat(&f).is_none());
        }
        f.entry_angle = None;
        let spans = ClosingSpans { join_along: true, ..Default::default() };
        f.finish = Some(spans.clone());
        assert_eq!(ClosingSpans::plan(&f).basis, FinishBasis::Specified);
        assert_eq!(ClosingSpans::plan(&f).spans, spans);
        f.finish = None;
        f.tabs = Some(Tabs { positions: vec![], count: 1, width: 1., position: 50., optional: false });
        assert!(ClosingSpans::estimated_flat(&f).is_none());
        f.tabs = None;
        for pos in [On::Around(0.), On::Projected(0.)] {
            f.on = pos;
            assert!(ClosingSpans::estimated_flat(&f).is_none());
        }
        f.on = On::Face(Face::Side);
        f.kind = Kind::Slot { length: 20., width: 12., angle: 90. };
        assert!(ClosingSpans::estimated_flat(&f).is_none());
        for diameter in [0., 1., 8., 21., 100., f64::NAN, f64::INFINITY] {
            assert!(ClosingSpans::estimated_flat(&hole(diameter)).is_none());
        }
    }
}
