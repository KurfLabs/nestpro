//! TL349–350, TU408–413. Expand one picked feature into ordinary,
//! individually editable cuts. The proposal owns the entire change.
use super::{Face, Feature, Kind, On, Shape, TubePart};
use crate::engine::tubeprogram::{self, MAX_FEATURES};

#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    /// Count includes the original station. Leave at one for measured positions.
    pub stations: usize,
    pub pitch: f64,
    pub positions: String,
    /// On a flat, offsets are in mm Across. On round stock they are
    /// rotations in degrees, including for a projected opening.
    pub rows: usize,
    pub spacing: f64,
    pub advance: f64,
    pub alternate: bool,
    pub alternate_rows: Option<usize>,
    pub snake: bool,
    /// Optional first picks per station. A negative pick runs backwards.
    pub starts: String,
    pub opposite: bool,
}

impl Default for Pattern {
    fn default() -> Self {
        Self {
            stations: 1,
            pitch: 0.,
            positions: String::new(),
            rows: 1,
            spacing: 0.,
            advance: 0.,
            alternate: false,
            alternate_rows: None,
            snake: false,
            starts: String::new(),
            opposite: false,
        }
    }
}

/// All indices are zero-based. A waste split belongs to the following
/// opening. The range starts at the original opening (after its split).
#[derive(Clone, Debug)]
pub struct Proposal {
    pub part: TubePart,
    pub first: usize,
    pub last: usize,
    pub stations: usize,
    pub copies: usize,
    pub with_split: bool,
}

impl Proposal {
    pub fn message(&self) -> String {
        let n = self.last - self.first;
        let s = if self.stations == 1 { "station" } else { "stations" };
        format!("{} {s} · {} placements including the original · {n} added", self.stations, self.copies)
    }

    pub fn placements(&self) -> impl Iterator<Item = (usize, &Feature)> {
        (self.first..=self.last).step_by(1 + usize::from(self.with_split)).map(|k| (k, &self.part.features[k]))
    }
}

fn numbers<T: std::str::FromStr>(text: &str, label: &str) -> Result<Vec<T>, String> {
    if text.trim().is_empty() {
        return Ok(vec![]);
    }
    text.split(',')
        .enumerate()
        .map(|(i, s)| {
            if i >= MAX_FEATURES {
                return Err(too_many());
            }
            s.trim().parse().map_err(|_| format!("Check item {} in {label}. Separate the numbers with commas.", i + 1))
        })
        .collect()
}

fn too_many() -> String {
    format!("Reduce the pattern to keep the part within {MAX_FEATURES} features, including pairs and scrap splits.")
}

fn opposite_face(shape: Shape, face: Face) -> Option<Face> {
    let other = match face {
        Face::Top => Face::Bottom,
        Face::Side => Face::OtherSide,
        Face::Bottom => Face::Top,
        Face::OtherSide => Face::Side,
    };
    shape.faces().contains(&other).then_some(other)
}

/// TU410. Across runs in the opposite direction on the far wall.
/// Mirror the drawn geometry and entry vector. Finishing distances
/// and uniform tab settings still follow each cut's own direction.
fn reflect(shape: Shape, f: &mut Feature) -> Result<(), String> {
    // TU781. A reflection reverses traversal about the mirrored start.
    // A rigid turn of the bar preserves both order and distances.
    if f.tabs.as_ref().is_some_and(super::Tabs::individual) {
        if f.entry_angle.is_none() {
            let ([x,y],_) = f.entry_points(1.)?;
            f.entry_angle = Some(y.atan2(x).to_degrees());
        }
        if let Some(t) = &mut f.tabs {
            t.positions.reverse();
            for value in &mut t.positions { *value = 100. - *value; }
        }
    }
    f.on = match f.on {
        On::Face(face) => On::Face(opposite_face(shape, face).ok_or_else(|| {
            format!(
                "{} has no opposite wall for {}. Pick a channel flange or turn off opposite pairs.",
                shape.name(),
                face.name()
            )
        })?),
        On::Projected(a) => On::Projected((a + 180.).rem_euclid(360.)),
        On::Around(a) => On::Around((a + 180.).rem_euclid(360.)),
    };
    f.across = -f.across;
    // TU639. Mirroring reverses the order of the intermediate stations.
    if let Some(span) = &mut f.finish {
        span.arc_spacing=None;
        if let Some(reading)=&mut span.wrapped_reading {
            let r=std::sync::Arc::make_mut(reading);
            r.entry_across_mm= -r.entry_across_mm;
            r.reverse_grid=r.reverse_grid.map(|d|!d);
        }
    }
    if let Kind::Slot { angle, .. } = &mut f.kind {
        *angle = -*angle;
        // TU578. Reflect the signed entry and retain its radial height.
        if let Some(reading) = f.finish.as_mut().and_then(|v| v.projection_reading.as_mut()) {
            reading.entry_across_mm = -reading.entry_across_mm;
        }
        // TU566. A reflected cap starts at the opposite end of
        // its measured guide. Distances still follow the new cut.
        if let Some(reading) = f.finish.as_mut().and_then(|v| v.cap_reading.as_mut()) {
            reading.reverse_grid = reading.reverse_grid.map(|v| !v);
        }
    }
    let mirror = |a: f64| (-a).rem_euclid(360.);
    f.entry_angle = f.entry_angle.map(mirror);
    if let Some(lead) = f.straight_lead_mut() {
        lead.angle = -lead.angle;
        lead.midpoint = None;
    }
    if let Some(finish) = &mut f.finish
        && let Some([a, b]) = finish.arc_joins_deg
    {
        finish.arc_joins_deg = Some([mirror(b), mirror(a)]);
    }
    Ok(())
}

impl Pattern {
    fn along(&self, first: f64) -> Result<Vec<f64>, String> {
        let mut positions = numbers::<f64>(&self.positions, "positions")?;
        if positions.is_empty() {
            if self.stations == 0 {
                return Err("Include the original in the station count.".into());
            }
            if self.stations > MAX_FEATURES {
                return Err(too_many());
            }
            if self.stations > 1 && self.pitch.abs() < 1e-6 {
                return Err("Give a nonzero pitch along the bar or list exact station positions.".into());
            }
            positions = (0..self.stations).map(|i| first + self.pitch * i as f64).collect();
        } else {
            if self.stations != 1 || self.pitch != 0. {
                return Err("Use either measured positions or a count and pitch. Clear the other choice.".into());
            }
            if !positions[0].is_finite() || (positions[0] - first).abs() > 1e-6 {
                return Err(format!("Begin the positions with the picked feature at {first} mm Along."));
            }
            positions[0] = first;
        }
        for (k, &x) in positions.iter().enumerate() {
            if !x.is_finite() {
                return Err(format!("Give a finite distance along for station {}.", k + 1));
            }
            if positions[..k].iter().any(|v| (x - v).abs() < 1e-6) {
                return Err(format!("Station {} repeats an earlier position. Use rows at the same position.", k + 1));
            }
        }
        Ok(positions)
    }

    pub fn propose(&self, part: &TubePart, k: usize) -> Result<Proposal, String> {
        let source = part.features.get(k).ok_or("Pick a feature on the tube part first.")?;
        if source.kind.scrap_split() {
            return Err(
                "Pick the opening after the scrap split. The split will follow the opening to each position.".into()
            );
        }
        let split = k.checked_sub(1).map(|i| &part.features[i]).filter(|f| f.kind.scrap_split());
        if self.opposite && (source.kind.contour() || source.kind.marking()) {
            return Err(
                "Choose a hole, slot or rectangle for opposite pairs. Repeat contours and marks on the original side."
                    .into(),
            );
        }
        if ![self.pitch, self.spacing, self.advance].into_iter().all(f64::is_finite) {
            return Err("Give finite numbers for pitch, spacing and advance.".into());
        }
        let positions = self.along(source.along)?;
        let stations = positions.len();
        let starts = numbers::<i32>(&self.starts, "first picks")?;
        if starts.len() > stations {
            return Err("List at most one first pick per station.".into());
        }
        if stations == 1 && (self.alternate_rows.is_some() || self.advance != 0. || self.snake || self.alternate) {
            return Err("Use at least two stations to change the next row or reverse its order.".into());
        }
        let even_rows = self.alternate_rows.unwrap_or(self.rows);
        if self.rows == 0 || even_rows == 0 {
            return Err("Use at least one position across each station.".into());
        }
        if self.rows.max(even_rows) > MAX_FEATURES {
            return Err(too_many());
        }
        if self.rows.max(even_rows) > 1 && self.spacing == 0. {
            return Err("Give a nonzero spacing between positions at each station.".into());
        }
        let sides = 1 + usize::from(self.opposite);
        let copies = (stations.div_ceil(2) * self.rows + (stations / 2) * even_rows) * sides;
        if copies < 2 {
            return Err("Add another station, row or opposite pair to repeat the picked feature.".into());
        }
        let extra = (copies - 1) * (1 + usize::from(split.is_some()));
        if part.features.len().saturating_add(extra) > MAX_FEATURES {
            return Err(too_many());
        }
        let shape = part.section.shape;
        let round = shape == Shape::Round;
        // Normalize before multiplying so full revolutions cannot bury a small offset.
        let units = |x: f64| if round { x % 360. } else { x };
        let spacing = units(self.spacing);
        let advance = units(self.advance);
        let mut draft = part.clone();
        let mut added = Vec::with_capacity(extra);
        let mut origin = 0.;
        for (index, x) in positions.into_iter().enumerate() {
            let even = index % 2 == 1;
            let rows = if even { even_rows } else { self.rows };
            let first = starts.get(index).copied().unwrap_or(if even && self.snake { -(rows as i32) } else { 1 });
            let pick = first.unsigned_abs() as usize;
            if !(1..=rows).contains(&pick) {
                return Err(format!(
                    "At station {} choose a first pick from 1 to {rows}. Use a minus sign to go backwards.",
                    index + 1
                ));
            }
            if index == 0 {
                origin = (pick - 1) as f64 * spacing;
            }
            let offset = advance * (if self.alternate { index % 2 } else { index }) as f64;
            let mut shifts = Vec::<f64>::with_capacity(rows);
            for j in 0..rows {
                let row = (pick - 1 + if first < 0 { rows - j } else { j }) % rows;
                let shift = offset + row as f64 * spacing - origin;
                if !shift.is_finite() {
                    return Err("Reduce the row spacing or advance.".into());
                }
                if shifts.iter().any(|v| {
                    let delta = (shift - v).abs();
                    if round { ((delta + 180.).rem_euclid(360.) - 180.).abs() < 1e-7 } else { delta < 1e-7 }
                }) {
                    return Err(format!(
                        "Station {} repeats the same position. Reduce the row count or change the spacing.",
                        index + 1
                    ));
                }
                shifts.push(shift);
                for side in 0..sides {
                    if index == 0 && j == 0 && side == 0 {
                        continue;
                    }
                    for original in split.into_iter().chain(std::iter::once(source)) {
                        let mut f = original.clone();
                        f.along = x + (original.along - source.along);
                        f.on = match original.on {
                            On::Around(a) => On::Around((a + shift).rem_euclid(360.)),
                            On::Projected(a) => On::Projected((a + shift).rem_euclid(360.)),
                            On::Face(face) => {
                                if original.on != source.on && shift != 0. {
                                    return Err(
                                        "Repeat a split on another face along the bar only, or remove the split first."
                                            .into(),
                                    );
                                }
                                f.across += shift;
                                On::Face(face)
                            }
                        };
                        if side == 1 {
                            reflect(shape, &mut f)?;
                        }
                        added.push(f);
                    }
                }
            }
        }
        draft.features.splice(k + 1..k + 1, added);
        tubeprogram::check(&draft)?;
        Ok(Proposal { part: draft, first: k, last: k + extra, stations, copies, with_split: split.is_some() })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tube::{ClosingSpans, Face::*, MarkJoins, Section, Shape::*, StraightLead, Tabs, Weld, place};

    fn drawing(shape: Shape, on: On) -> TubePart {
        let s = Section::new(shape, 100., Some(70.), 3., None).unwrap();
        let mut p = TubePart::new("DEMO", 1, "Steel", s, 400., 2).unwrap();
        p.add_feature(Feature {
            on,
            kind: Kind::Hole { diameter: 8. },
            along: 60.,
            across: if matches!(on, On::Around(_)) { 0. } else { 5. },
            entry_angle: None,
            lead: None,
            finish: None,
            tabs: None,
        })
        .unwrap();
        p
    }

    #[test]
    fn reflecting_a_projected_slot_keeps_the_height_and_changes_the_signed_entry() {
        let mut f = drawing(Round, On::Projected(35.)).features.remove(0);
        f.kind = Kind::Slot { length: 16., width: 12., angle: 90. };
        f.across = 0.;
        f.entry_angle = Some(0.9_f64.atan2(6.).to_degrees());
        let spans = ClosingSpans::example_projection();
        f.finish = Some(spans.clone());
        let section = Section::new(Round, 40., None, 2.5, None).unwrap();
        for sign in [-1., 1.] {
            reflect(Round, &mut f).unwrap();
            let finish = f.finish.as_ref().unwrap();
            finish.check(&f, &section).unwrap();
            let reading = finish.projection_reading.unwrap();
            assert_eq!(reading.entry_across_mm, sign * 0.9);
            assert_eq!(reading.entry_height_mm, spans.projection_reading.unwrap().entry_height_mm);
        }
    }

    #[test]
    fn reflecting_a_measured_cap_reverses_both_grids_and_the_entry() {
        use crate::engine::tube::{ClosingSpans, slot::Slot};
        let mut f = drawing(Channel, On::Face(Side)).features.remove(0);
        f.kind = Kind::Slot { length: 18., width: 8., angle: 90. };
        f.finish = Some(ClosingSpans::example_slot());
        let mut paired = f.clone();
        reflect(Channel, &mut paired).unwrap();
        let measured = |g: &Feature| {
            let spans = g.finish.as_ref().unwrap();
            Slot::read(g, spans.cap_run_mm, spans.cap_reading).unwrap()
        };
        let a = measured(&f);
        let b = measured(&paired);
        for i in 0..=100 {
            let s = a.length() * i as f64 / 100.;
            let [x, y] = a.at(s);
            let [u, v] = b.at(a.cap - s);
            assert!((x - u).hypot(y + v) < 1e-8);
        }
        reflect(Channel, &mut paired).unwrap();
        assert_eq!(paired, f);
    }

    #[test]
    fn parallel_walls_share_actual_centres_and_slot_axes() {
        for (shape, face) in [
            (Channel, Side),
            (Channel, OtherSide),
            (CChannel, Top),
            (CChannelMirrored, Bottom),
            (Rectangular, Side),
            (Square, Bottom),
        ] {
            let mut p = drawing(shape, On::Face(face));
            let seed = &mut p.features[0];
            seed.kind = Kind::Slot { length: 20., width: 8., angle: 32. };
            seed.entry_angle = Some(32.);
            seed.lead = Some(crate::engine::tube::Lead::Straight(StraightLead { midpoint: None, length_mm: 2., angle: 32. }));
            let mut other = seed.clone();
            other.along = 345.;
            p.add_feature(other.clone()).unwrap();
            let result = Pattern {
                stations: 3,
                pitch: 70.,
                rows: 2,
                spacing: -18.,
                opposite: true,
                snake: true,
                ..Default::default()
            }
            .propose(&p, 0)
            .unwrap();
            assert_eq!((result.copies, result.first, result.last), (12, 0, 11));
            assert_eq!(result.part.features[12], other);
            assert_eq!(result.part.features[0], p.features[0]);
            let mut pairs = result.placements().map(|(_, f)| f);
            for across in [5., -13., -13., 5., 5., -13.] {
                let a = pairs.next().unwrap();
                let b = pairs.next().unwrap();
                assert_eq!((a.across, b.across), (across, -across));
                assert!(matches!(b.kind, Kind::Slot { angle: -32., .. }));
                assert_eq!(b.entry_angle, Some(328.));
                assert_eq!(b.straight_lead().unwrap().angle, -32.);
                for t in [-6., 0., 6.] {
                    let (s, c) = 32f64.to_radians().sin_cos();
                    let (x, v) = place(&p.section, a, [t * c, t * s]);
                    let (y, w) = place(&p.section, b, [t * c, -t * s]);
                    for k in 0..3 {
                        assert_eq!(v[k], -w[k]);
                        if v[k] == 0. { assert_eq!(x[k], y[k]) } else { assert_eq!(x[k], -y[k]) }
                    }
                }
            }
        }
    }

    #[test]
    fn open_side_never_becomes_an_opposite_wall() {
        for (shape, face) in [
            (Angle, Side),
            (AngleMirrored, OtherSide),
            (Channel, Bottom),
            (CChannel, Side),
            (CChannelMirrored, OtherSide),
        ] {
            let p = drawing(shape, On::Face(face));
            let error = Pattern { opposite: true, ..Default::default() }.propose(&p, 0).unwrap_err();
            assert!(error.contains("no opposite wall"), "{error}");
            assert_eq!(p.features.len(), 1);
        }
    }

    #[test]
    fn ring_starts_are_signed_and_follow_the_actual_pick() {
        let p = drawing(Round, On::Projected(340.));
        let v = Pattern {
            positions: "60, 92.35, 135, 190".into(),
            rows: 3,
            spacing: -30.,
            advance: 15.,
            alternate: true,
            alternate_rows: Some(4),
            snake: true,
            starts: "2,2,-1".into(),
            ..Default::default()
        }
        .propose(&p, 0)
        .unwrap();
        let got: Vec<_> = v
            .placements()
            .map(|(_, f)| {
                assert_eq!(f.across, 5.);
                let On::Projected(a) = f.on else { panic!() };
                (f.along, a)
            })
            .collect();
        assert_eq!(
            got,
            vec![
                (60., 340.),
                (60., 310.),
                (60., 10.),
                (92.35, 355.),
                (92.35, 325.),
                (92.35, 295.),
                (92.35, 25.),
                (135., 10.),
                (135., 310.),
                (135., 340.),
                (190., 295.),
                (190., 325.),
                (190., 355.),
                (190., 25.)
            ]
        );
        let mut p = drawing(Round, On::Around(350.));
        p.features[0].tabs = Some(Tabs { positions: vec![], count: 2, width: 1., position: 35., optional: true });
        let r = Pattern { stations: 3, pitch: 38., rows: 4, spacing: 90., advance: 30., ..Default::default() }
            .propose(&p, 0)
            .unwrap();
        for (k, f) in r.placements() {
            assert_eq!(f.on, On::Around((350. + (k / 4) as f64 * 30. + (k % 4) as f64 * 90.) % 360.));
            assert_eq!(f.tabs, p.features[0].tabs);
        }
    }

    #[test]
    fn projected_opposites_reflect_offsets_and_arc_joins() {
        let mut p = drawing(Round, On::Projected(320.));
        p.features[0].finish = Some(ClosingSpans { arc_joins_deg: Some([35., 218.]), ..Default::default() });
        let v = Pattern { opposite: true, ..Default::default() }.propose(&p, 0).unwrap();
        let f = &v.part.features[1];
        assert_eq!((f.on, f.across), (On::Projected(140.), -5.));
        assert_eq!(f.finish.as_ref().unwrap().arc_joins_deg, Some([142., 325.]));
        let (x, _) = place(&p.section, &p.features[0], [0., 0.]);
        let normal = crate::engine::tube::normal_at(320.);
        let (y, _) = place(&p.section, f, [0., 0.]);
        assert!(((x[1] - y[1]) * normal[2] - (x[2] - y[2]) * normal[1]).abs() < 1e-9);
    }

    #[test]
    fn repeat_a_split_with_its_opening_and_keep_marks_and_contours_editable() {
        let mut p = drawing(Channel, On::Face(Side));
        p.split_scrap(0, Side, 5., 0.3).unwrap();
        let pattern = Pattern { opposite: true, stations: 2, pitch: 95., ..Default::default() };
        assert!(pattern.propose(&p, 0).is_err());
        let r = pattern.propose(&p, 1).unwrap();
        assert!(r.with_split);
        assert_eq!((r.last, r.copies), (7, 4));
        for (k, f) in r.placements() {
            let split = &r.part.features[k - 1];
            assert!(split.kind.scrap_split());
            assert_eq!((f.on, f.along, f.across), (split.on, split.along, split.across));
        }
        for kind in [
            Kind::Mark { points: vec![[0., 0.], [12., 2.], [12., 6.]], joins: MarkJoins::default(), heights: Default::default() },
            Kind::Contour { points: vec![[0., 0.], [12., 2.], [6., 7.], [0., 0.]] },
        ] {
            let mut p = drawing(Angle, On::Face(Bottom));
            p.features[0].kind = kind.clone();
            let r = Pattern { stations: 3, pitch: 36., ..Default::default() }.propose(&p, 0).unwrap();
            assert_eq!(r.part.features[2].kind, kind);
            assert_eq!(r.part.features[2].along, 132.);
            assert!(pattern.propose(&p, 0).is_err());
        }
    }

    #[test]
    fn a_bad_last_pick_web_weld_or_count_leaves_no_partial_pattern() {
        let mut p = drawing(Round, On::Around(10.));
        let axial = Pattern { stations: 3, pitch: 35., ..Default::default() };
        let before = p.clone();
        for invalid in [
            Pattern::default(),
            Pattern { pitch: -29., ..axial.clone() },
            Pattern { pitch: f64::NAN, ..axial.clone() },
            Pattern { pitch: 1., ..axial.clone() },
            Pattern { stations: usize::MAX, ..axial.clone() },
            Pattern { rows: usize::MAX, ..axial.clone() },
            Pattern { opposite: true, rows: 3, spacing: 90., ..axial.clone() },
            Pattern { rows: 4, spacing: 120., ..axial.clone() },
            Pattern { positions: "60,50".into(), ..axial.clone() },
            Pattern { positions: "61,90".into(), ..Default::default() },
            Pattern { positions: "60,,120".into(), ..Default::default() },
            Pattern { positions: "60,NaN".into(), ..Default::default() },
            Pattern { positions: "60,100,60".into(), ..Default::default() },
            Pattern { starts: "1,-2147483648".into(), ..axial.clone() },
            Pattern { starts: "1,1,1,1".into(), ..axial.clone() },
            Pattern { starts: "0".into(), ..axial.clone() },
            Pattern { advance: f64::INFINITY, ..axial.clone() },
            Pattern { rows: 129, spacing: 1., opposite: true, ..axial.clone() },
        ] {
            assert!(invalid.propose(&p, 0).is_err(), "{invalid:?}");
            assert_eq!(p, before);
        }
        p.min_web = Some(3.);
        assert!(Pattern { pitch: 10., ..axial.clone() }.propose(&p, 0).is_err());
        p.weld = Some(Weld { on: On::Around(70.), across: 0., clearance_mm: 3. });
        assert!(Pattern { advance: 30., ..axial.clone() }.propose(&p, 0).is_err());
        assert!(axial.propose(&p, 0).is_ok());
    }
}
