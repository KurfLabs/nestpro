//! TU63–TU65. A cope shortens a free leg at one end. On the adjoining
//! face, cut along the bar at the land, then return to full length over
//! an optional 45° chamfer. Keep both sides of the step at the same YZ.
use super::{CutPoint, EndCut, Face, Section, TubePart, V3, add, dist, dot, fmt, mul, norm, sub};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cope {
    pub leg: Face,
    pub setback: f64,
    pub land: f64,
    #[serde(default)]
    pub chamfer: f64,
}

pub(super) fn empty(copes: &[Option<Cope>; 2]) -> bool {
    copes == &[None, None]
}

impl Section {
    /// Order matches the outside strip. The middle web is never a free leg.
    pub fn free_legs(&self) -> Option<[Face; 2]> {
        let faces = self.shape.faces();
        self.shape.is_open().then(|| [faces[0], faces[faces.len() - 1]])
    }

    /// TU757. Compare both limits in ratio units. The same sharp
    /// heel must qualify after saving a decimal wall and root radius.
    pub(in crate::engine) fn sharp_heel_guide(&self) -> bool {
        self.shape.is_open()
            && self.corner_radius() == 0.
            && (0.99 - 1e-8..=1.5 + 1e-8).contains(&(self.inner_corner() / self.wall))
    }

    pub fn min_land(&self) -> f64 {
        (self.wall + self.inner_corner()).max(self.corner_radius())
    }
}

impl EndCut {
    pub fn coped(&self) -> bool {
        self.tip_radius.is_some() || !empty(&self.copes)
    }

    /// Change either flange without losing a separate cut on the other.
    pub fn set_cope(
        &mut self,
        s: &Section,
        leg: Face,
        setback: Option<f64>,
        land: Option<f64>,
        chamfer: Option<f64>,
    ) -> Result<(), String> {
        let legs = s.free_legs().ok_or("Choose angle or channel to set back a free leg.")?;
        let slot = legs
            .iter()
            .position(|&f| f == leg)
            .ok_or_else(|| format!("Choose a free leg, {} or {}.", legs[0].key(), legs[1].key()))?;
        if setback == Some(0.) {
            if land.is_some() || chamfer.is_some() {
                return Err("Set setback to zero alone to remove a cope.".into());
            }
            self.copes[slot] = None;
            return Ok(());
        }
        let old = self.copes[slot];
        let setback = setback.or(old.map(|c| c.setback)).ok_or("Give the leg setback in mm.")?;
        self.copes[slot] = Some(Cope {
            leg,
            setback,
            land: land.or(old.map(|c| c.land)).unwrap_or_else(|| s.min_land()),
            chamfer: chamfer.or(old.map(|c| c.chamfer)).unwrap_or(0.),
        });
        Ok(())
    }

    pub(super) fn check_copes(&self, s: &Section) -> Result<(), String> {
        if !self.coped() {
            return Ok(());
        }
        let legs = s.free_legs().ok_or("A leg cope requires angle or channel stock.")?;
        if self.top != 0. || self.side != 0. || self.bevel != 0. {
            return Err("Use a square base for a cope. Clear the mitre and bevel on this end first.".into());
        }
        if let Some(r) = self.tip_radius {
            let leg = s.square_toe.ok_or("Round a square-edged angle leg only.")?;
            let clear = 2. * s.half_span(leg) - s.min_land().max(1.5 * s.wall);
            if !empty(&self.copes) || !r.is_finite() || r <= 0. || r >= clear {
                return Err("Use a positive end radius clear of the root, without another cope.".into());
            }
        }
        let angle = s.shape.faces().len() == 2;
        if angle && self.copes.iter().all(Option::is_some) {
            return Err("Leave one leg of the angle at full length. Remove the other cope first.".into());
        }
        for (i, c) in self.copes.iter().enumerate() {
            let Some(c) = c else { continue };
            if c.leg != legs[i] {
                return Err("The cope does not belong to a free leg of this section.".into());
            }
            if !c.setback.is_finite()
                || c.setback <= 1e-6
                || !c.chamfer.is_finite()
                || c.chamfer < 0.
                || c.chamfer > c.setback
            {
                return Err("Use a positive leg setback and a chamfer from zero to that setback in mm.".into());
            }
            // TL194. The shoulder can begin over the root if the
            // transition reaches the full flat.
            if !c.land.is_finite()
                || c.land < s.wall.max(s.corner_radius()) - 1e-8
                || c.land + c.chamfer < s.min_land() - 1e-8
            {
                return Err(format!(
                    "Use a land of at least {} mm. Land plus chamfer must reach {} mm to clear the root.",
                    fmt(s.wall.max(s.corner_radius())),
                    fmt(s.min_land())
                ));
            }
            let opposite = if angle {
                s.toe_at(i == 0)
            } else {
                self.copes[1 - i].map_or_else(|| s.min_land(), |o| o.land + o.chamfer)
            };
            if c.land + c.chamfer + opposite >= 2. * s.face_out(c.leg) - 1e-6 {
                return Err(
                    "The cope leaves no full-length flat. Reduce the land or chamfer, or use wider stock.".into()
                );
            }
        }
        Ok(())
    }
}

impl Cope {
    pub(super) fn inward(self, s: &Section, q: V3) -> f64 {
        s.face_out(self.leg) - dot(q, self.leg.normal())
    }

    fn removed(self, s: &Section, q: V3, side: V3) -> f64 {
        if self.inward(s, side) <= self.land + 1e-9 {
            self.setback
        } else {
            (self.land + self.chamfer - self.inward(s, q)).clamp(0., self.chamfer)
        }
    }
}

// TU940. Distance back from the free edge on the rounded leg.
fn from_tip(s: &Section, q: V3) -> f64 {
    let (_, tip, direction) = s.tip(s.square_toe == s.shape.faces().last().copied());
    dot(sub(tip, q), direction)
}

// Equal angle divisions keep the chord error small at the tangent.
fn tip_stations(r: f64) -> impl Iterator<Item = f64> {
    let n = (std::f64::consts::FRAC_PI_4 / (1. - (super::TOL / r).min(1.)).acos()).ceil().clamp(12., 1024.) as usize;
    (0..=n).map(move |i| r * (1. - (std::f64::consts::FRAC_PI_2 * i as f64 / n as f64).cos()))
}

pub(super) fn x(part: &TubePart, right: bool, q: V3, side: V3) -> f64 {
    let e = &part.ends[usize::from(right)];
    let depth = if let Some(r) = e.tip_radius {
        let d = from_tip(&part.section, q).clamp(0., r);
        r - (d * (2. * r - d)).sqrt()
    } else {
        e.copes.iter().flatten().map(|c| c.removed(&part.section, q, side)).fold(0.0, f64::max)
    };
    if right { part.length - depth } else { depth }
}

fn lerp(a: V3, b: V3, t: f64) -> V3 {
    if t == 0. {
        a
    } else if t == 1. {
        b
    } else {
        add(a, mul(sub(b, a), t))
    }
}

/// Split one edge at every change of slope. Use the midpoint of each
/// interval to decide which X to use at an abrupt shoulder.
fn intervals(s: &Section, ends: &[EndCut], a: V3, b: V3) -> Vec<[f64; 2]> {
    let mut breaks = vec![0.0, 1.0];
    for r in ends.iter().filter_map(|e| e.tip_radius) {
        let (start, end) = (from_tip(s, a), from_tip(s, b));
        if (end - start).abs() > 1e-9 {
            breaks
                .extend(tip_stations(r).map(|d| (d - start) / (end - start)).filter(|&t| t > 1e-10 && t < 1. - 1e-10));
        }
    }
    for c in ends.iter().flat_map(|e| e.copes.iter().flatten()) {
        let (begin, finish) = (c.inward(s, a), c.inward(s, b));
        if (finish - begin).abs() < 1e-9 {
            continue;
        }
        for d in [c.land, c.land + c.chamfer] {
            let t = (d - begin) / (finish - begin);
            if t > 1e-10 && t < 1. - 1e-10 {
                breaks.push(t);
            }
        }
    }
    breaks.sort_by(f64::total_cmp);
    breaks.dedup_by(|a, b| (*a - *b).abs() < 1e-10);
    breaks.windows(2).map(|v| [v[0], v[1]]).collect()
}

/// TL194. The transverse pivot stays in place on a lengthwise step.
/// Restoring a unit normal component before interpolation gives the
/// direction to the same pivot on either side of a new breakpoint.
pub(super) fn cut(part: &TubePart, right: bool, path: Vec<CutPoint>) -> Vec<CutPoint> {
    let e = &part.ends[usize::from(right)];
    if !e.coped() {
        return path;
    }
    let mut out = Vec::new();
    for pair in path.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        for [u, v] in intervals(&part.section, std::slice::from_ref(e), a.p, b.p) {
            let side = lerp(a.p, b.p, 0.5 * (u + v));
            for t in [u, v] {
                let mut q = if t == 0. {
                    *a
                } else if t == 1. {
                    *b
                } else {
                    let span = |p: &CutPoint| mul(p.tool, 1. / dot(p.tool, p.normal).max(1e-9));
                    CutPoint { p: lerp(a.p, b.p, t), normal: a.normal, tool: norm(lerp(span(a), span(b), t)) }
                };
                q.p[0] = x(part, right, q.p, side);
                if out.last().is_none_or(|p: &CutPoint| {
                    dist(p.p, q.p) > 1e-9 || dist(p.normal, q.normal) > 1e-9 || dist(p.tool, q.tool) > 1e-9
                }) {
                    out.push(q);
                }
            }
        }
    }
    out
}

pub(super) fn band(part: &TubePart, right: bool, face: Face, lo: f64, hi: f64) -> Vec<[f64; 2]> {
    let s = &part.section;
    let at = |u: f64| add(mul(face.normal(), s.face_out(face)), mul(face.across(), u));
    let mut edge = Vec::new();
    for [a, b] in intervals(s, std::slice::from_ref(&part.ends[usize::from(right)]), at(lo), at(hi)) {
        let side = at(lo + (hi - lo) * (a + b) * 0.5);
        for t in [a, b] {
            let u = lo + (hi - lo) * t;
            let q = [x(part, right, at(u), side), u];
            if edge.last() != Some(&q) {
                edge.push(q);
            }
        }
    }
    edge
}

type Station = ([f64; 2], [f64; 2]);
fn yz(q: Station) -> V3 {
    [0., q.0[0], q.0[1]]
}

pub(super) mod strip;
pub(super) use strip::split as split_strip;

/// Each interval on a flat is affine. Test both lips of every step,
/// the ends of each interval, and the extreme on a rounded heel or toe
/// when there is a mitre at the opposite end.
pub(super) fn shortest(part: &TubePart) -> f64 {
    let s = &part.section;
    let (mut outer, mut inner) = (s.strip(false), s.strip(true));
    let ends = split_strip(part, &mut outer, &mut inner);
    let mut best = f64::INFINITY;
    let length = |q: V3, pair: [f64; 2]| {
        let at = |i: usize| if part.ends[i].coped() { pair[i] } else { super::end_x(part, i == 1, q[1], q[2]) };
        at(1) - at(0)
    };
    for (station, pair) in outer.into_iter().zip(ends) {
        best = best.min(length(yz(station), pair));
    }
    let (l, r) = (super::end_slopes(&part.ends[0], false), super::end_slopes(&part.ends[1], true));
    let dir = [0., l.0 - r.0, l.1 - r.1];
    if dot(dir, dir) < 1e-24 {
        return best;
    }
    let toward = norm(dir);
    let mut arc = |a: V3, b: V3, centre: V3, radius: f64| {
        if dot(dir, a) > 0. && dot(dir, b) > 0. && radius > 0. {
            let q = add(centre, mul(toward, radius));
            best = best.min(length(q, [false, true].map(|right| x(part, right, q, q))));
        }
    };
    for pair in s.shape.faces().windows(2) {
        let (a, b) = (pair[0].normal(), pair[1].normal());
        let r = s.corner_radius();
        arc(a, b, sub(s.heel(pair[0], pair[1]), mul(add(a, b), r)), r);
    }
    for last in [false, true] {
        let (a, tip, b) = s.tip(last);
        let radius = s.toe_at(last);
        arc(b, mul(a, -1.), sub(sub(tip, mul(a, s.wall - radius)), mul(b, radius)), radius);
    }
    best
}

pub(super) fn to_line(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (du, dv) = (b[0] - a[0], b[1] - a[1]);
    let (x, y) = (p[0] - a[0], p[1] - a[1]);
    let t = ((x * du + y * dv) / (du * du + dv * dv).max(1e-24)).clamp(0., 1.);
    (x - du * t).hypot(y - dv * t)
}

/// A feature can clear both planes in X and still cut into the new
/// shoulder. Check its signed extent and segment distance on the flat.
pub(super) fn gap(part: &TubePart, right: bool, face: Face, path: &[CutPoint], points: &[[f64; 2]]) -> f64 {
    let mut least = path
        .iter()
        .map(|c| {
            let at = super::end_x(part, right, c.p[1], c.p[2]);
            if right { at - c.p[0] } else { c.p[0] - at }
        })
        .fold(f64::INFINITY, f64::min);
    if least <= 0. {
        return least;
    }
    let (lo, hi) = part.section.flat_limits(face, false);
    let end = if part.ends[usize::from(right)].stepped() {
        super::steps::band(part, right, face, lo, hi)
    } else {
        band(part, right, face, lo, hi)
    };
    for line in points.windows(2) {
        let (a, b) = (line[0], line[1]);
        for edge in end.windows(2) {
            let (c, d) = (edge[0], edge[1]);
            if super::segments_meet(a, b, c, d) {
                return 0.;
            }
            least = least.min(to_line(a, c, d)).min(to_line(b, c, d)).min(to_line(c, a, b)).min(to_line(d, a, b));
        }
    }
    least
}

#[cfg(test)]
mod tests {
    use super::super::{self as tube, Feature, Kind, On, Shape, Skin};
    use super::*;
    fn part(shape: Shape) -> TubePart {
        let s = Section::with_radii(
            shape,
            80.,
            Some(50.),
            3.,
            Some(1.),
            shape.is_open().then_some(3.),
            shape.is_open().then_some(1.),
        )
        .unwrap();
        TubePart::new("DEMO", 0, "Steel", s, 300., 2).unwrap()
    }

    fn step(p: &mut TubePart, right: bool, leg: Face, depth: f64, land: f64, chamfer: f64) -> Result<(), String> {
        let mut e = p.ends[usize::from(right)].clone();
        e.set_cope(&p.section, leg, Some(depth), Some(land), Some(chamfer))?;
        p.set_end(right, e)
    }

    #[test]
    fn angle_has_two_distinct_lips_and_a_chamfer_on_the_adjoining_flat() {
        let mut p = part(Shape::Angle);
        for right in [false, true] {
            step(&mut p, right, Face::Side, 30., 7., 4.).unwrap();
            let path = tube::end_path(&p, right);
            for (x, y) in [(30., -33.), (4., -33.), (0., -29.)] {
                let at = [if right { 300. - x } else { x }, y, -25.];
                assert!(path.iter().any(|q| dist(q.p, at) < 1e-8), "{at:?}");
            }
            assert!(!p.ends[usize::from(right)].is_square());
        }
        assert_eq!(tube::shortest(&p), 240.);
        let bands = tube::unrolled(&p);
        let step = &bands[1].ends[0];
        assert!(step.contains(&[0., 29.]) && step.contains(&[4., 33.]) && step.contains(&[30., 33.]), "{step:?}");
        let mesh = tube::mesh(&p);
        let shoulder =
            mesh.iter().filter(|t| matches!(t.skin, Skin::End) && t.p.iter().all(|q| (q[1] + 33.).abs() < 1e-8));
        let area: f64 = shoulder
            .map(|t| {
                assert!(t.n[1] < -0.99, "The shoulder faces the shortened leg");
                let [a, b, c] = t.p;
                ((a[0] - b[0]) * (c[2] - b[2]) - (a[2] - b[2]) * (c[0] - b[0])).abs() * 0.5
            })
            .sum();
        assert!((area - 2. * 3. * 26.).abs() < 1e-7, "{area}");
        let json = serde_json::to_string(&p).unwrap();
        let q: TubePart = serde_json::from_str(&json).unwrap();
        assert_eq!(p, q);
    }

    #[test]
    fn a_single_cope_leaves_the_same_shape_on_the_bar_and_a_step_in_the_flat() {
        let mut p = part(Shape::Angle);
        step(&mut p, false, Face::Side, 30., 7., 4.).unwrap();
        let band = &tube::unrolled(&p)[1];
        assert_ne!(band.ends[0].len(), band.ends[1].len());
        let area: f64 =
            band.strips().iter().map(|[a, b, c, d]| 0.5 * (b[0] - a[0] + c[0] - d[0]) * (d[1] - a[1])).sum();
        let expected = 300. * (band.hi - band.lo) - (7. - 1.) * 30. - 4. * 4. * 0.5;
        assert!((area - expected).abs() < 1e-7);
        let part = tube::mesh(&p);
        let stock = tube::stock_mesh(&p, true);
        for (a, b) in part.iter().zip(stock.iter()) {
            if a.skin != Skin::End {
                continue;
            }
            for (q, r) in a.p.into_iter().zip(b.p) {
                if q[0] < p.length {
                    assert_eq!(q[0], -r[0]);
                }
                assert_eq!(q[1..], r[1..]);
            }
        }
    }

    #[test]
    fn both_flange_setbacks_are_independent_and_leave_the_web() {
        for shape in [Shape::Channel, Shape::CChannel, Shape::CChannelMirrored] {
            let mut p = part(shape);
            let [a, b] = p.section.free_legs().unwrap();
            step(&mut p, false, a, 25., 8., 0.).unwrap();
            step(&mut p, false, b, 45., 6., 4.).unwrap();
            step(&mut p, true, a, 40., 8., 0.).unwrap();
            assert_eq!(tube::shortest(&p), 235.);
            let pts = tube::end_path(&p, false);
            for (leg, x) in [(a, 25.), (b, 45.)] {
                assert!(pts.iter().any(|q| dot(q.p, leg.normal()) == p.section.face_out(leg) && q.p[0] == x));
            }
            assert!(pts.iter().any(|q| q.p[0] == 0.));
            let before = p.ends.clone();
            assert!(step(&mut p, true, a, 281., 6., 0.).is_err());
            assert!(step(&mut p, false, b, 60., 30., 50.).is_err());
            assert_eq!(p.ends, before);
            let web = p.section.shape.faces()[1];
            assert!(step(&mut p, false, web, 10., 6., 0.).is_err());
            let mut end = p.ends[0].clone();
            end.set_cope(&p.section, b, Some(0.), None, None).unwrap();
            p.set_end(false, end).unwrap();
            assert!(p.ends[0].copes[1].is_none() && p.ends[0].copes[0].is_some());
        }
    }

    #[test]
    fn a_feature_must_keep_clear_of_the_longitudinal_return_too() {
        let mut p = part(Shape::Angle);
        step(&mut p, false, Face::Side, 32., 12., 0.).unwrap();
        let f = Feature {
            along: 15.,
            across: 24.,
            kind: Kind::Hole { diameter: 6. },
            on: On::Face(Face::Bottom),
            lead: None,
            finish: None,
            entry_angle: None,
            tabs: None,
        };
        p.add_feature(f).unwrap();
        assert!(tube::problems(&p).iter().any(|e| e.rule == "TU7"));
        p.features[0].across = 20.;
        assert!(tube::problems(&p).is_empty());
        p.features[0].on = On::Face(Face::Side);
        p.features[0].across = 0.;
        assert!(tube::problems(&p).iter().any(|e| e.rule == "TU7"));
    }

    #[test]
    fn copes_must_fit_the_metal_and_leave_a_long_leg() {
        for shape in [Shape::Angle, Shape::AngleMirrored] {
            let mut p = part(shape);
            let [a, b] = p.section.free_legs().unwrap();
            for (s, l, c) in [(10., 3., 0.), (20., 6., 22.), (10., 6., -1.), (0., 6., 3.), (f64::NAN, 6., 0.)] {
                assert!(step(&mut p, false, a, s, l, c).is_err());
            }
            step(&mut p, false, a, 25., 6., 0.).unwrap();
            assert!(step(&mut p, false, b, 15., 6., 0.).is_err());
            assert!(p.set_end(false, EndCut { top: 15., ..p.ends[0].clone() }).is_err());
            p.set_end(true, EndCut { top: 15., ..Default::default() }).unwrap();
            assert!(tube::shortest(&p) > 240.);
        }
        let mut closed = part(Shape::Rectangular);
        assert!(step(&mut closed, false, Face::Side, 25., 6., 0.).is_err());
    }
}
