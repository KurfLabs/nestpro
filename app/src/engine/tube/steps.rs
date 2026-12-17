//! TU74–77. Tongues are permanent projections of the finished part.
//! A notch removes material from the same kind of straight shoulder.
use super::{CutPoint, EndCut, Face, Section, Shape, TubePart, V3, add, dist, dot, end_x, fmt, mul, sub};
use serde::{Deserialize, Serialize};

mod cylinder;
pub(super) use cylinder::{band as round_band, gap as round_gap};
pub const MAX_STEPS: usize = 4;
const EPS: f64 = 1e-7;
type Station = ([f64; 2], [f64; 2]);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepKind {
    Tongue,
    Notch,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EndStep {
    pub kind: StepKind,
    pub face: Face,
    pub across: f64,
    pub width: f64,
    pub depth: f64,
}
pub(super) fn empty(steps: &[Option<EndStep>; MAX_STEPS]) -> bool {
    steps.iter().all(Option::is_none)
}

impl StepKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Tongue => "Tongue",
            Self::Notch => "Notch",
        }
    }
}

impl EndStep {
    fn edges(self) -> [f64; 2] {
        [self.across - 0.5 * self.width, self.across + 0.5 * self.width]
    }
    fn on_flat(self, s: &Section, q: V3) -> bool {
        (dot(self.face.normal(), q) - s.face_out(self.face)).abs() < EPS
    }
    fn to_centre(self, q: V3) -> f64 {
        dot(q, self.face.across()) - self.across
    }
    fn point(self, s: &Section, t: f64) -> V3 {
        if s.shape == Shape::Round {
            return self.arc_point(s, t);
        }
        add(mul(self.face.normal(), s.face_out(self.face)), mul(self.face.across(), t))
    }
}

impl EndCut {
    pub fn stepped(&self) -> bool {
        self.steps[0].is_some()
    }
    pub fn step_count(&self) -> usize {
        self.steps.iter().flatten().count()
    }
    /// TU74. Offer a centred, editable first size on an unused flat.
    pub fn next_step(&self, s: &Section, length: f64, kind: StepKind) -> Option<EndStep> {
        if self.step_count() >= MAX_STEPS
            || (!self.stepped() && !self.is_square())
            || self.radial
            || self.steps[0].is_some_and(|v| v.kind != kind)
        {
            return None;
        }
        s.shape.faces().iter().copied().find_map(|face| {
            if self.steps.iter().flatten().any(|v| v.face == face) {
                return None;
            }
            let width = if s.shape == Shape::Round {
                (s.perimeter() / 8.).min(20.)
            } else {
                (s.half_span(face) - s.corner_radius().max(1.5 * s.wall)).min(20.)
            };
            let depth = self.steps[0].map_or(s.wall.min(length * 0.25), |k| k.depth);
            let step = EndStep { kind, face, across: 0., width, depth };
            let mut trial = self.clone();
            trial.set_step(s, self.step_count(), Some(step)).ok().map(|_| step)
        })
    }
    pub fn set_step(&mut self, s: &Section, index: usize, value: Option<EndStep>) -> Result<(), String> {
        let count = self.step_count();
        if index >= MAX_STEPS || index > count || (value.is_none() && index == count) {
            return Err(format!("Choose an existing end step or the next number, up to {MAX_STEPS} per end."));
        }
        let mut new = self.clone();
        match value {
            Some(f) => new.steps[index] = Some(f),
            None => {
                new.steps[index..].rotate_left(1);
                new.steps[MAX_STEPS - 1] = None;
            }
        }
        new.check_steps(s)?;
        *self = new;
        Ok(())
    }

    pub fn label_on(&self, s: &Section) -> String {
        let mut label=self.shape_label(s);
        if let Some(mm)=self.corner_run_mm { label.push_str(&format!(" · corner run {} mm",fmt(mm))); }
        match (self.start_at_mm,self.start_setback_mm) {
            (Some(u),Some(d))=>format!("{label} · start {} mm · setback {} mm",fmt(u),fmt(d)),
            (Some(u),None)=>format!("{label} · start {} mm",fmt(u)),
            _=>label,
        }
    }

    fn shape_label(&self, s: &Section) -> String {
        if !self.stepped() || s.shape != Shape::Round {
            return self.label();
        }
        self.steps
            .iter()
            .flatten()
            .map(|v| format!("{} at {}° · {} × {} mm", v.kind.name(), fmt(v.around(s)), fmt(v.width), fmt(v.depth)))
            .collect::<Vec<_>>()
            .join(", ")
    }
    pub(super) fn step_label(&self) -> String {
        self.steps
            .iter()
            .flatten()
            .map(|v| format!("{} on {} · {} × {} mm", v.kind.name(), v.face.name(), fmt(v.width), fmt(v.depth)))
            .collect::<Vec<_>>()
            .join(", ")
    }
    pub(super) fn check_steps(&self, s: &Section) -> Result<(), String> {
        if empty(&self.steps) {
            return Ok(());
        }
        if s.shape.is_open() {
            return Err(
                "Use a tongue or notch on closed tube. For an angle or channel set back a free leg instead.".into()
            );
        }
        if self.radial || self.coped() || self.top != 0. || self.side != 0. || self.bevel != 0. {
            return Err("Clear the end to square before adding tongues or notches. Remove the steps before changing to a mitre or bevel.".into());
        }
        let mut earlier = Vec::<EndStep>::new();
        for (i, k) in self.steps.iter().enumerate() {
            let Some(f) = k else { continue };
            if i != earlier.len() {
                return Err("End step numbers must be consecutive from one.".into());
            }
            if !f.across.is_finite() || !f.width.is_finite() || f.width <= EPS || !f.depth.is_finite() || f.depth <= EPS
            {
                return Err("Use finite distances with positive width and depth for each end step.".into());
            }
            if s.shape == Shape::Round {
                f.arc_check(s, &earlier)?;
                earlier.push(*f);
                continue;
            }
            let limit = s.half_span(f.face) - s.corner_radius().max(1.5 * s.wall);
            if f.across.abs() + f.width * 0.5 >= limit - EPS {
                return Err(format!(
                    "Keep both edges of the {} on {} inside the straight cut, less than {} mm from centre. Reduce width or move across.",
                    f.kind.name().to_lowercase(),
                    f.face.name(),
                    fmt(limit.max(0.))
                ));
            }
            for prev in &earlier {
                if f.kind != prev.kind {
                    return Err("Choose either tongues or notches on one end. Use square to clear that end.".into());
                }
                if f.face == prev.face && (f.across - prev.across).abs() <= (f.width + prev.width) * 0.5 + EPS {
                    return Err(format!("Two end steps on {} touch or overlap. Move them apart.", f.face.name()));
                }
            }
            earlier.push(*f);
        }
        Ok(())
    }
    pub(crate) fn step_base(&self) -> f64 {
        self.steps.iter().flatten().filter(|f| f.kind == StepKind::Tongue).map(|f| f.depth).fold(0., f64::max)
    }
    fn depth(&self, s: &Section, q: V3, edge: bool) -> f64 {
        let base = self.step_base();
        for &k in self.steps.iter().flatten() {
            if s.shape != Shape::Round && !k.on_flat(s, q) {
                continue;
            }
            // A return has two limits at one position. The deeper one
            // governs a clearance or a check for crossing ends.
            let distance = if s.shape == Shape::Round { k.to_arc(s, q) } else { k.to_centre(q) }.abs() - k.width / 2.;
            if distance < -EPS || ((distance <= EPS && edge && k.kind == StepKind::Notch) || (!edge && distance < 0.)) {
                return if k.kind == StepKind::Notch { k.depth } else { base - k.depth };
            }
        }
        base
    }
    /// TU75. Split only the flat containing each shoulder. Return the
    /// fractional endpoints and the setback on the intervening span.
    pub(crate) fn step_spans(&self, s: &Section, a: V3, b: V3) -> Vec<(f64, f64, f64)> {
        let mut marks = vec![0., 1.];
        breaks(self, s, a, b, &mut marks);
        spans(&mut marks)
            .map(|[u, v]| {
                let d = self.depth(s, sample(s, a, b, 0.5 * (u + v)), false);
                (u, v, d)
            })
            .collect()
    }
}

fn sample(s: &Section, a: V3, b: V3, t: f64) -> V3 {
    if s.shape == Shape::Round { cylinder::at(s, a, b, t) } else { lerp(a, b, t) }
}

fn breaks(e: &EndCut, s: &Section, a: V3, b: V3, marks: &mut Vec<f64>) {
    if s.shape == Shape::Round {
        return cylinder::breaks(e, s, a, b, marks);
    }
    for &k in e.steps.iter().flatten() {
        if !(k.on_flat(s, a) && k.on_flat(s, b)) {
            continue;
        }
        let slope = dot(sub(b, a), k.face.across());
        if slope.abs() < 1e-10 {
            continue;
        }
        for t in k.edges() {
            let f = (t - dot(a, k.face.across())) / slope;
            if f > 1e-10 && f < 1. - 1e-10 {
                marks.push(f);
            }
        }
    }
}

fn spans(marks: &mut Vec<f64>) -> impl Iterator<Item = [f64; 2]> + '_ {
    marks.sort_by(f64::total_cmp);
    marks.dedup_by(|a, b| (*a - *b).abs() < 1e-10);
    marks.windows(2).map(|v| [v[0], v[1]])
}
fn lerp(a: V3, b: V3, t: f64) -> V3 {
    add(a, mul(sub(b, a), t))
}
fn along(p: &TubePart, right: bool, d: f64) -> f64 {
    if right { p.length - d } else { d }
}
pub(super) fn at(p: &TubePart, right: bool, q: V3) -> f64 {
    along(p, right, p.ends[usize::from(right)].depth(&p.section, q, true))
}

pub(super) fn cut(p: &TubePart, right: bool, path: &[CutPoint]) -> Vec<CutPoint> {
    let e = &p.ends[usize::from(right)];
    let mut out = Vec::new();
    for pair in path.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        for (u, v, d) in e.step_spans(&p.section, a.p, b.p) {
            for t in [u, v] {
                let mut q = if t == 1. { b } else { a };
                q.p = sample(&p.section, a.p, b.p, t);
                if p.section.shape == Shape::Round {
                    q.normal = EndCut::arc_normal(a.p, b.p, t);
                    q.tool = q.normal;
                }
                q.p[0] = along(p, right, d);
                if out.last().is_none_or(|old: &CutPoint| dist(old.p, q.p) > 1e-9 || dist(old.normal, q.normal) > 1e-9)
                {
                    out.push(q);
                }
            }
        }
    }
    if let (Some(first), Some(last)) = (out.first(), out.last())
        && dist(first.p, last.p) > 1e-9
    {
        out.push(*first);
    }
    out
}

/// On every flat the setback is constant or linear between shoulders.
/// At the bends no step is permitted and at most one end can slope.
pub(super) fn shortest(p: &TubePart) -> f64 {
    let s = &p.section;
    let mut length = p.length;
    for e in &p.ends {
        let (a, b) = super::end_slopes(e, true);
        length -= if e.stepped() {
            e.step_base()
        } else if e.radial {
            (s.width - s.wall) * a.abs() + (s.height - s.wall) * b.abs()
        } else {
            2. * super::slope_reach(s, a, b)
        };
    }
    for step in p.ends.iter().flat_map(|e| e.steps.iter().flatten()) {
        for t in step.edges() {
            let [_, y, z] = step.point(s, t);
            length = length.min(end_x(p, true, y, z) - end_x(p, false, y, z));
        }
    }
    length
}

pub(super) fn band(p: &TubePart, right: bool, face: Face, lo: f64, hi: f64) -> Vec<[f64; 2]> {
    let e = &p.ends[usize::from(right)];
    let q = |v| add(mul(face.normal(), p.section.face_out(face)), mul(face.across(), v));
    let mut points = Vec::new();
    for (u, v, d) in e.step_spans(&p.section, q(lo), q(hi)) {
        for t in [u, v] {
            let pt = [along(p, right, d), lo + t * (hi - lo)];
            if points.last() != Some(&pt) {
                points.push(pt);
            }
        }
    }
    points
}

fn yz(station: Station) -> V3 {
    [0., station.0[0], station.0[1]]
}

/// Every axial shoulder needs two stations with identical Y and Z
/// on both skins. Use a midpoint to choose which part of the flat
/// the two limits belong to. No face bridges the missing material.
pub(super) fn split(p: &TubePart, outer: &mut Vec<Station>, inner: &mut Vec<Station>) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    let mut back = Vec::new();
    let mut limits = Vec::new();
    let s = &p.section;
    for i in 0..outer.len() {
        let j = (i + 1) % outer.len();
        let (a, b) = (yz(outer[i]), yz(outer[j]));
        let mut marks = vec![0., 1.];
        for e in &p.ends {
            breaks(e, s, a, b, &mut marks);
        }
        for [u, v] in spans(&mut marks) {
            let mid = sample(s, a, b, (u + v) / 2.);
            let pair = [false, true].map(|right| along(p, right, p.ends[usize::from(right)].depth(s, mid, false)));
            for t in [u, v] {
                let (o, inside) = if t == 0. {
                    (outer[i], inner[i])
                } else if t == 1. {
                    (outer[j], inner[j])
                } else if s.shape == Shape::Round {
                    cylinder::split_pair(s, a, b, t)
                } else {
                    let q = lerp(a, b, t);
                    let n = outer[i].1;
                    (([q[1], q[2]], n), ([q[1] - s.wall * n[0], q[2] - s.wall * n[1]], n))
                };
                if out.last() != Some(&o) || back.last() != Some(&inside) || limits.last() != Some(&pair) {
                    out.push(o);
                    back.push(inside);
                    limits.push(pair);
                }
            }
        }
    }
    if out.len() > 1 && out.first() == out.last() && back.first() == back.last() && limits.first() == limits.last() {
        out.pop();
        back.pop();
        limits.pop();
    }
    *outer = out;
    *inner = back;
    limits
}

#[cfg(test)]
mod tests {
    use super::super::{self as tube, Feature, Kind, On, Skin};
    use super::*;

    fn sample() -> TubePart {
        let s = Section::new(Shape::Rectangular, 80., Some(50.), 3., Some(6.)).unwrap();
        TubePart::new("DEMO", 1, "Steel", s, 300., 1).unwrap()
    }
    fn step(kind: StepKind, across: f64, depth: f64) -> EndStep {
        EndStep { kind, face: Face::Top, across, width: 20., depth }
    }

    #[test]
    fn unequal_tongues_have_the_same_root_on_both_skins_and_square_shoulders() {
        let mut p = sample();
        let mut end = EndCut::default();
        for (i, x) in [step(StepKind::Tongue, -15., 10.), step(StepKind::Tongue, 15., 25.)].into_iter().enumerate() {
            end.set_step(&p.section, i, Some(x)).unwrap();
        }
        p.set_ends(std::array::from_fn(|_| end.clone())).unwrap();
        assert_eq!(tube::shortest(&p), 250.);
        for (y, d) in [(-32., 25.), (-15., 15.), (0., 25.), (15., 0.), (25., 25.)] {
            assert_eq!(end_x(&p, false, y, 25.), d);
            assert_eq!(end_x(&p, true, y, 25.), p.length - d);
        }
        let vertices = tube::mesh(&p);
        for right in [false, true] {
            let path = tube::end_path(&p, right);
            assert_eq!(path.first(), path.last());
            let returns = path.windows(2).filter(|v| (v[0].p[0] - v[1].p[0]).abs() > 1e-8).collect::<Vec<_>>();
            assert_eq!(returns.len(), 4);
            for v in returns {
                assert_eq!(v[0].p[1..], v[1].p[1..]);
                assert_eq!(v[0].tool, v[1].tool);
                for pt in v {
                    for z in [22., 25.] {
                        let target = [pt.p[0], pt.p[1], z];
                        assert!(
                            vertices
                                .iter()
                                .any(|tri| tri.skin == Skin::End && tri.p.iter().any(|&q| dist(q, target) < 1e-7)),
                            "{target:?}"
                        );
                    }
                }
            }
        }
        let top = &tube::unrolled(&p)[0];
        assert_eq!(top.ends[0].len(), 10);
        assert!(top.ends[0].iter().zip(&top.ends[1]).all(|(l, r)| l[0] + r[0] == p.length && l[1] == r[1]));
    }

    #[test]
    fn a_hole_beside_an_axial_shoulder_needs_the_full_web() {
        for right in [false, true] {
            let mut p = sample();
            let mut end = EndCut::default();
            end.set_step(&p.section, 0, Some(step(StepKind::Notch, 0., 24.))).unwrap();
            p.set_end(right, end).unwrap();
            p.add_feature(Feature {
                kind: Kind::Hole { diameter: 4. },
                along: along(&p, right, 12.),
                on: On::Face(Face::Top),
                across: 13.,
                lead: None,
                finish: None,
                entry_angle: None,
                tabs: None,
            })
            .unwrap();
            assert!(tube::problems(&p).iter().any(|x| x.rule == "TU7"));
            p.features[0].across = 15.;
            assert!(tube::problems(&p).is_empty());
        }
    }

    #[test]
    fn paired_end_clearance_checks_the_same_position_along_the_wall() {
        let mut p = sample();
        let mut a = EndCut::default();
        a.set_step(&p.section, 0, Some(step(StepKind::Notch, -14., 160.))).unwrap();
        let mut b = EndCut::default();
        b.set_step(&p.section, 0, Some(step(StepKind::Notch, 14., 170.))).unwrap();
        p.set_ends([a, b.clone()]).unwrap();
        assert_eq!(tube::shortest(&p), 130.);
        b.set_step(&p.section, 0, Some(step(StepKind::Notch, 5., 170.))).unwrap();
        assert!(p.set_end(true, b).is_err());
        assert_eq!(tube::shortest(&p), 130.);
    }

    #[test]
    fn steps_must_stay_on_a_free_flat_and_number_consecutively() {
        let p = sample();
        let mut end = EndCut::default();
        let good = step(StepKind::Notch, 0., 20.);
        for wrong in
            [EndStep { across: 24., ..good }, EndStep { width: 0., ..good }, EndStep { depth: f64::NAN, ..good }]
        {
            assert!(end.set_step(&p.section, 0, Some(wrong)).is_err());
        }
        assert!(end.set_step(&p.section, 1, Some(good)).is_err());
        end.steps[2] = Some(good);
        assert!(end.check_steps(&p.section).is_err());
        end = EndCut::default();
        let angle = Section::new(Shape::Angle, 80., Some(50.), 3., None).unwrap();
        assert!(end.set_step(&angle, 0, Some(good)).is_err());
        for n in 0..MAX_STEPS {
            let k = end.next_step(&p.section, p.length, StepKind::Notch).unwrap();
            end.set_step(&p.section, n, Some(k)).unwrap();
        }
        assert!(end.next_step(&p.section, p.length, StepKind::Notch).is_none());
        assert!(end.set_step(&p.section, 4, Some(good)).is_err());
        end.set_step(&p.section, 1, None).unwrap();
        assert_eq!(end.step_count(), 3);
        assert!(end.steps[3].is_none());
    }
}
