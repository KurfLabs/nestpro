//! TL496–501, TU888–897. Compare requests *before* the post checks
//! them. A line that misses earlier cuts is not proof of clearance.
//! Never use an earlier move type, a saved flag or NC to choose a move.
use super::paths::distance;
use crate::engine::{
    tube::V3,
    tubecam::{CamContour, CamPoint, TubeCam, face, geo},
};
use serde::Serialize;
use std::f64::consts::{PI, TAU};

const EPS: f64 = 1e-7;
const MAX_DISTANCE: f64 = 300.;
const WORK: usize = 4_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rule {
    ClearLine,
    Section,
    Unsupported,
    Wall,
    Departure,
    Long,
    Crossing,
    Limit,
}
impl Rule {
    pub fn description(self) -> &'static str {
        match self {
            Self::ClearLine => "No previous cut across the estimated move",
            Self::Section => "Keep a lift on open or unsupported stock",
            Self::Unsupported => "Keep a lift for this cut or approach",
            Self::Wall => "Different walls or a bend",
            Self::Departure => "Tool departs off the cylinder normal",
            Self::Long => "Move above the estimated distance limit",
            Self::Crossing => "Move meets a cut already made",
            Self::Limit => "Could not check the whole path",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Move {
    pub from: usize,
    pub to: usize,
    pub rule: Rule,
    pub developed_mm: Option<f64>,
    pub crossed_cut: Option<usize>,
    pub request_down: bool,
}
impl Move {
    pub fn reason(&self) -> String {
        if let Some(n) = self.crossed_cut { format!("Move meets cut {n}") } else { self.rule.description().into() }
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub moves: usize,
    pub recorded_down: usize,
    pub estimated_down: usize,
    pub matched: usize,
    pub unexpected_down: usize,
    pub unexpected_lift: usize,
    pub limited: usize,
}
impl Counts {
    pub fn add(&mut self, v: &Self) {
        self.moves += v.moves;
        self.recorded_down += v.recorded_down;
        self.estimated_down += v.estimated_down;
        self.matched += v.matched;
        self.unexpected_down += v.unexpected_down;
        self.unexpected_lift += v.unexpected_lift;
        self.limited += v.limited;
    }
}

#[derive(Default, Debug, Clone, PartialEq, Serialize)]
pub struct Comparison {
    pub counts: Counts,
    pub first_difference: Option<Move>,
}
impl Comparison {
    pub fn compare(moves: &[Move], recorded: impl Fn(usize) -> bool) -> Self {
        let mut result = Self::default();
        let c = &mut result.counts;
        for m in moves {
            let down = recorded(m.to);
            c.moves += 1;
            c.recorded_down += usize::from(down);
            c.estimated_down += usize::from(m.request_down);
            c.limited += usize::from(m.rule == Rule::Limit);
            if down == m.request_down {
                c.matched += 1;
            } else {
                c.unexpected_down += usize::from(m.request_down);
                c.unexpected_lift += usize::from(down);
                result.first_difference.get_or_insert_with(|| m.clone());
            }
        }
        result
    }
}
#[derive(Default, Debug, Clone, PartialEq, Serialize)]
pub struct Audit {
    pub forward: Option<Comparison>,
    pub reverse: Option<Comparison>,
}
impl Audit {
    pub fn saved(cam: &TubeCam) -> Self {
        let n = cam.contours.len();
        let mut audit = Self::default();
        let saved = &cam.frame_check.travel;
        if n == 0 || cam.rapids.len() != n + 1 || saved.error.is_some() {
            return audit;
        }
        if saved.forward_modes == n + 1 {
            audit.forward = Some(Comparison::compare(&forward(cam), |cut| cam.rapids[cut - 1].kind == 10));
        }
        if saved.reverse_modes == n + 1 && saved.reverse_order.len() == n && saved.order_matches == Some(true) {
            let mut down = vec![false; n + 1];
            for &cut in &saved.reverse_down_before {
                if cut == 0 || cut > n || down[cut] || saved.reverse_order.first() == Some(&cut) {
                    return audit;
                }
                down[cut] = true;
            }
            let mut seen = vec![false; n + 1];
            let mut order = Vec::with_capacity(n);
            for &cut in &saved.reverse_order {
                if cut == 0 || cut > n || seen[cut] {
                    return audit;
                }
                seen[cut] = true;
                order.push(cut - 1);
            }
            audit.reverse = Some(Comparison::compare(&walk(cam, &order, WORK), |cut| down[cut]));
        }
        audit
    }
}

fn phase(a: V3, b: V3) -> f64 {
    (a[1] * b[2] - a[2] * b[1]).atan2(a[1] * b[1] + a[2] * b[2])
}

// TU890. Map both ends and any intervening earlier cut onto the same
// wall. Use the minor change of bearing for each segment separately.
struct Line {
    p: V3,
    normal: V3,
    radius: Option<f64>,
    dx: f64,
    dy: f64,
    length: f64,
}
impl Line {
    fn between(cam: &TubeCam, a: &CamPoint, b: &CamPoint) -> Result<Self, Rule> {
        let mut v = Self { p: a.p, normal: a.n, radius: None, dx: b.p[0] - a.p[0], dy: 0., length: 0. };
        for q in [a, b] {
            if !q.p.iter().chain(&q.n).chain(&q.v).all(|x| x.is_finite())
                || q.v[0].abs() > EPS
                || q.n[0].abs() > EPS
                || (q.n[1].hypot(q.n[2]) - 1.).abs() > EPS
                || (q.v[1].hypot(q.v[2]) - 1.).abs() > EPS
            {
                return Err(Rule::Unsupported);
            }
        }
        if cam.section == 1 {
            let r = cam.dim_x * 0.5;
            if !r.is_finite()
                || r <= 0.0
                || [a, b].iter().any(|q| (q.p[1].hypot(q.p[2]) - r).abs() > 0.025 || phase(q.p, q.n).abs() > 1e-6)
            {
                return Err(Rule::Unsupported);
            }
            if phase(a.n, a.v).abs().to_degrees() > 1. || phase(b.n, b.v).abs().to_degrees() > 1. {
                return Err(Rule::Departure);
            }
            v.radius = Some(r);
            v.dy = phase(a.p, b.p) * r;
        } else {
            let n = a.n;
            let flat = n[1].abs().min(n[2].abs()) < EPS;
            if !flat || distance(n, b.n) > EPS || v.height(b.p).abs() > 1e-6 {
                return Err(Rule::Wall);
            }
            v.dy = v.side(b.p);
        }
        v.length = v.dx.hypot(v.dy);
        if !v.length.is_finite() || v.length < EPS {
            return Err(Rule::Unsupported);
        }
        Ok(v)
    }
    fn height(&self, b: V3) -> f64 {
        self.normal[1] * (b[1] - self.p[1]) + self.normal[2] * (b[2] - self.p[2])
    }
    fn side(&self, b: V3) -> f64 {
        self.normal[1] * (b[2] - self.p[2]) - self.normal[2] * (b[1] - self.p[1])
    }
    fn meets(&self, p: V3, q: V3) -> bool {
        let x = p[0] - self.p[0];
        let x2 = q[0] - self.p[0];
        if x.min(x2) > self.dx.max(0.) + EPS || x.max(x2) < self.dx.min(0.) - EPS {
            return false;
        }
        if let Some(r) = self.radius {
            let y = phase(self.p, p) * r;
            let y2 = y + phase(p, q) * r;
            if self.intersects(x, y, x2, y2) {
                return true;
            }
            if y.min(y2) <= -PI * r + EPS {
                return self.intersects(x, y + TAU * r, x2, y2 + TAU * r);
            }
            if y.max(y2) >= PI * r - EPS {
                return self.intersects(x, y - TAU * r, x2, y2 - TAU * r);
            }
            false
        } else {
            let p_on = self.height(p).abs() < 1e-6;
            let q_on = self.height(q).abs() < 1e-6;
            match (p_on, q_on) {
                (true, true) => self.intersects(x, self.side(p), x2, self.side(q)),
                (true, false) => self.intersects(x, self.side(p), x, self.side(p)),
                (false, true) => self.intersects(x2, self.side(q), x2, self.side(q)),
                _ => false,
            }
        }
    }
    // TU891. In coordinates along and across the requested move,
    // include touches and overlaps. Ignore the shared departure point.
    fn intersects(&self, x: f64, y: f64, u: f64, v: f64) -> bool {
        let local =
            |x: f64, y: f64| ((self.dx * x + self.dy * y) / self.length, (self.dx * y - self.dy * x) / self.length);
        let (a, b) = local(x, y);
        let (c, d) = local(u, v);
        if b.min(d) > EPS || b.max(d) < -EPS {
            return false;
        }
        let reaches = |s: f64| s > EPS && s <= self.length + EPS;
        if b.abs() <= EPS && d.abs() <= EPS {
            return a.max(c) > EPS && a.min(c) <= self.length + EPS;
        }
        if b.abs() <= EPS {
            return reaches(a);
        }
        if d.abs() <= EPS {
            return reaches(c);
        }
        reaches(a + (c - a) * b / (b - d))
    }
}

struct Limits {
    lo: f64,
    hi: f64,
    simple: bool,
}
impl Limits {
    fn of(c: &CamContour) -> Self {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        let mut simple = c.joints == [0, 0] && matches!(c.kind, geo::CLOSED | geo::TRIM | geo::MARK | geo::OPEN);
        for f in &c.faces {
            if !f.is_cut() {
                continue;
            }
            simple &= matches!(f.kind, face::CUT | face::SCRAP_SPLIT) && !f.points.is_empty();
            for q in std::iter::once(&f.start).chain(&f.points) {
                lo = lo.min(q.p[0]);
                hi = hi.max(q.p[0]);
                simple &= q.p.into_iter().all(f64::is_finite) && q.v[0].abs() <= EPS;
            }
        }
        Self { lo, hi, simple: simple && lo <= hi }
    }
}

fn decide(cam: &TubeCam, limits: &[Limits], prior: &[usize], next: usize, m: &mut Move, remaining: &mut usize) -> Rule {
    if !matches!(cam.section, 1..=3) {
        return Rule::Section;
    }
    let last = *prior.last().unwrap();
    let a = &cam.contours[last];
    let b = &cam.contours[next];
    if !limits[last].simple
        || !limits[next].simple
        || a.kind == geo::OPEN
        || cam.rapids.get(next).is_none_or(|r| !r.sampling.is_empty())
    {
        return Rule::Unsupported;
    }
    let Some((from, to)) = a.faces.last().zip(b.faces.first()) else { return Rule::Unsupported };
    if from.kind != face::CUT || !(to.kind == face::CUT || to.kind == face::SCRAP_SPLIT || to.is_lead_in()) {
        return Rule::Unsupported;
    }
    let Some(origin) = from.points.last() else {
        return Rule::Unsupported;
    };
    let line = match Line::between(cam, origin, &to.start) {
        Ok(line) => line,
        Err(rule) => return rule,
    };
    m.developed_mm = Some(line.length);
    if line.length > MAX_DISTANCE {
        return Rule::Long;
    }
    let lo = origin.p[0].min(to.start.p[0]) - EPS;
    let hi = origin.p[0].max(to.start.p[0]) + EPS;
    for &k in prior.iter().rev() {
        if *remaining == 0 {
            return Rule::Limit;
        }
        *remaining -= 1;
        let c = &cam.contours[k];
        if !limits[k].simple {
            return Rule::Unsupported;
        }
        if c.kind == geo::MARK || lo > limits[k].hi || hi < limits[k].lo {
            continue;
        }
        for f in c.faces.iter().filter(|f| f.is_cut()) {
            let mut p = f.start.p;
            for q in &f.points {
                if *remaining == 0 {
                    return Rule::Limit;
                }
                *remaining -= 1;
                if line.meets(p, q.p) {
                    m.crossed_cut = Some(k + 1);
                    return Rule::Crossing;
                }
                p = q.p;
            }
        }
    }
    Rule::ClearLine
}

fn walk(cam: &TubeCam, order: &[usize], mut remaining: usize) -> Vec<Move> {
    let limits: Vec<_> = cam.contours.iter().map(Limits::of).collect();
    (1..order.len())
        .map(|i| {
            let mut m = Move {
                from: order[i - 1] + 1,
                to: order[i] + 1,
                rule: Rule::Unsupported,
                developed_mm: None,
                crossed_cut: None,
                request_down: false,
            };
            m.rule = decide(cam, &limits, &order[..i], order[i], &mut m, &mut remaining);
            m.request_down = m.rule == Rule::ClearLine;
            m
        })
        .collect()
}

pub(super) fn forward(cam: &TubeCam) -> Vec<Move> {
    walk(cam, &(0..cam.contours.len()).collect::<Vec<_>>(), WORK)
}

#[cfg(test)]
mod tests {
    use super::super::paths::point;
    use super::*;
    use crate::engine::tubecam::{CamFace, CamRapid};

    fn round(x: f64, degrees: f64) -> CamPoint {
        let (s, c) = degrees.to_radians().sin_cos();
        let n = [0., c, s];
        point([x, 30. * c, 30. * s], n, n, 2., 30.)
    }
    fn flat(x: f64, z: f64) -> CamPoint {
        point([x, 30., z], [0., 1., 0.], [0., 1., 0.], 2., 0.)
    }
    fn cut(kind: u16, start: CamPoint, end: CamPoint) -> CamContour {
        let f = CamFace { kind: face::CUT, start: start.clone(), points: vec![start, end], ..Default::default() };
        CamContour { kind, faces: vec![f], ..Default::default() }
    }
    fn part(section: i64, contours: Vec<CamContour>) -> TubeCam {
        let rapids = vec![CamRapid { kind: 20, ..Default::default() }; contours.len() + 1];
        TubeCam { section, dim_x: 60., dim_y: 60., contours, rapids, ..Default::default() }
    }

    #[test]
    fn a_mark_is_not_a_gap_and_the_start_seam_does_not_hide_an_older_cut() {
        let mut cam = part(
            1,
            vec![
                cut(geo::CLOSED, round(14., 177.), round(14., -177.)),
                cut(geo::MARK, round(20., 160.), round(20., 170.)),
                cut(geo::CLOSED, round(8., -170.), round(10., -170.)),
            ],
        );
        let p = forward(&cam);
        assert_eq!(p[0].rule, Rule::ClearLine);
        assert_eq!(p[1].crossed_cut, Some(1));
        assert_eq!(p[1].rule, Rule::Crossing);
        assert!((p[1].developed_mm.unwrap() - 12_f64.hypot(30. * 20_f64.to_radians())).abs() < 1e-10);
        assert!(walk(&cam, &[2, 1, 0], WORK)[0].request_down);
        cam.contours[0].kind = geo::MARK;
        assert!(forward(&cam)[1].request_down);
        cam.contours[0] = cut(geo::CLOSED, round(14., -4.), round(14., 4.));
        assert!(forward(&cam)[1].request_down);
        let mut move_point = cam.contours[1].faces[0].points[1].clone();
        move_point.v = round(20., 171.01).n;
        cam.contours[1].faces[0].points[1] = move_point;
        assert_eq!(forward(&cam)[1].rule, Rule::Departure);
    }

    #[test]
    fn the_lift_is_retained_for_open_stock_samples_tabs_and_incomplete_checks() {
        let mut cam = part(
            3,
            vec![cut(geo::CLOSED, flat(310., 1.), flat(310., 0.)), cut(geo::CLOSED, flat(10., 0.), flat(10., 1.))],
        );
        assert!(forward(&cam)[0].request_down);
        assert_eq!(walk(&cam, &[0, 1], 0)[0].rule, Rule::Limit);
        cam.contours[1].faces[0].start = flat(9.999, 0.);
        assert_eq!(forward(&cam)[0].rule, Rule::Long);
        cam.contours[1].faces[0].start = round(10., 90.);
        assert_eq!(forward(&cam)[0].rule, Rule::Wall);
        cam.contours[1].faces[0].start = flat(20., 0.);
        cam.rapids[1].sampling.push(flat(20., 0.));
        assert_eq!(forward(&cam)[0].rule, Rule::Unsupported);
        cam.rapids[1].sampling.clear();
        cam.contours[0].joints = [1, 0];
        assert_eq!(forward(&cam)[0].rule, Rule::Unsupported);
        cam.contours[0].joints = [0, 0];
        for shape in [9, 10, 11, 67, 68, 4] {
            cam.section = shape;
            assert_eq!(forward(&cam)[0].rule, Rule::Section);
        }
    }

    #[test]
    fn the_saved_lift_is_a_comparison_target_only() {
        let mut cam =
            part(2, vec![cut(geo::TRIM, flat(70., 3.), flat(70., 0.)), cut(geo::CLOSED, flat(20., 0.), flat(20., 3.))]);
        assert_eq!(Audit::saved(&cam), Audit::default());
        let t = &mut cam.frame_check.travel;
        t.forward_modes = 3;
        t.reverse_modes = 3;
        t.order_matches = Some(true);
        t.reverse_order = vec![2, 1];
        t.reverse_down_before = vec![1];
        let saved = Audit::saved(&cam);
        assert_eq!(saved.reverse.unwrap().counts.matched, 1);
        let a = saved.forward.unwrap();
        assert_eq!(a.counts.unexpected_down, 1);
        assert_eq!(a.first_difference.unwrap().to, 2);
        cam.rapids[1].kind = 10;
        cam.frame_check.travel.reverse_down_before = vec![1, 1];
        assert!(Audit::saved(&cam).reverse.is_none());
        cam.frame_check.travel.reverse_down_before = vec![2];
        assert!(Audit::saved(&cam).reverse.is_none());
        cam.frame_check.travel.reverse_down_before = vec![1];
        cam.frame_check.travel.reverse_order = vec![2, 2];
        let changed = Audit::saved(&cam);
        assert!(changed.reverse.is_none());
        assert_eq!(changed.forward.unwrap().counts.matched, 1);
    }

    #[test]
    fn uncertain_endpoints_and_partial_maps_cannot_request_down() {
        let mut cam = part(
            1,
            vec![cut(geo::CLOSED, round(60., 2.), round(60., 0.)), cut(geo::CLOSED, round(30., 0.), round(30., 1.))],
        );
        assert!(forward(&cam)[0].request_down);
        let m = walk(&cam, &[0, 1], 2);
        assert_eq!(m[0].rule, Rule::Limit);
        assert!(!m[0].request_down);
        let score = Comparison::compare(&m, |_| false);
        assert_eq!((score.counts.matched, score.counts.limited), (1, 1));
        cam.contours[1].faces[0].start.v[1] = f64::NAN;
        assert_eq!(forward(&cam)[0].rule, Rule::Unsupported);
        cam.contours[1].faces[0].start = round(30., 0.);
        cam.contours[0].faces[0].points[1].n[1] = f64::NAN;
        assert_eq!(forward(&cam)[0].rule, Rule::Unsupported);
    }

    #[test]
    fn meet_an_edge_touch_an_end_or_follow_a_cut_but_leave_the_departure_free() {
        let c = part(2, Vec::new());
        let l = Line::between(&c, &flat(0., 0.), &flat(10., 0.)).unwrap();
        for (x, y, u, v, hit) in [
            (5., 1., 5., -1., true),
            (5., 0., 6., 2., true),
            (10., 0., 10., 3., true),
            (10.001, 1., 10.001, -1., false),
            (0., 0., 5., 0., true),
            (0., 0., -2., 0., false),
            (0., 0., 0., 1., false),
            (-2., 0., 12., 0., true),
            (-2., 1., 12., 1., false),
        ] {
            for (a, b) in [(flat(x, y), flat(u, v)), (flat(u, v), flat(x, y))] {
                assert_eq!(l.meets(a.p, b.p), hit);
            }
        }
    }
}
