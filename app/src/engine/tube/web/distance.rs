//! TU334. Shortest edge distance on one skin. Keep circular edges
//! and their projection until we know which pieces need refinement.
use super::super::{entry::Edge, segments_meet};
use std::f64::consts::FRAC_PI_2;

type Point = [f64; 2];
const ERROR: f64 = 0.00000025;

#[derive(Clone, Copy)]
pub(super) struct Drawing {
    pub(super) along: f64,
    pub(super) across: f64,
    pub(super) station: f64,
    pub(super) scale: f64,
    pub(super) project: Option<f64>,
}

impl Drawing {
    pub(super) const ORIGIN: Self = Self { along: 0., across: 0., station: 0., scale: 1., project: None };
    fn map(self, [x, y]: Point) -> Point {
        let u = self.across + y;
        let d = if let Some(r) = self.project { r * (u / r).clamp(-1., 1.).asin() } else { self.scale * u };
        [self.along + x, self.station - d]
    }
}

#[derive(Clone, Copy)]
struct Span {
    drawing: Drawing,
    edge: Edge,
    start: f64,
    end: f64,
    a: Point,
    b: Point,
    error: f64,
}

impl Span {
    fn new(drawing: Drawing, edge: Edge, start: f64, end: f64) -> Self {
        let (p, q) = (edge.sample(start), edge.sample(end));
        let (a, b) = (drawing.map(p), drawing.map(q));
        // The linear interpolation error is at most max |p''| / 8
        // when parameterised over [0,1]. Each coordinate is monotone
        // on a quadrant. For a projection first map the unprojected
        // chord (bound the derivative), then bound its own curvature.
        let mut error = match edge {
            Edge::Line(..) => 0.,
            Edge::Arc { r, sweep, .. } => r * ((end - start) * sweep).powi(2) / 8.,
        };
        if let Some(r) = drawing.project {
            let u = (drawing.across + p[1]).abs().max((drawing.across + q[1]).abs());
            let h = ((r - u) * (r + u)).sqrt();
            if h > 0. {
                error = error * r / h + (q[1] - p[1]).powi(2) * r * u / (8. * h.powi(3));
            } else {
                error = f64::INFINITY
            }
            error = error.min(dist(a, b));
        }
        Self { drawing, edge, start, end, a, b, error }
    }

    fn point(&self, t: f64) -> Point {
        self.drawing.map(self.edge.sample(self.start + (self.end - self.start) * t))
    }
    fn split(&self) -> [Self; 2] {
        let mid = 0.5 * (self.start + self.end);
        [Self::new(self.drawing, self.edge, self.start, mid), Self::new(self.drawing, self.edge, mid, self.end)]
    }
    // Half-open crossing test also works for a contour that doubles
    // back. A monotone curved segment has at most one such crossing.
    fn crosses(&self, [x, y]: Point) -> bool {
        if (self.a[1] > y) == (self.b[1] > y) || x >= self.a[0].max(self.b[0]) {
            return false;
        }
        if x < self.a[0].min(self.b[0]) {
            return true;
        }
        if self.error == 0. {
            return x < self.a[0] + (self.b[0] - self.a[0]) * (y - self.a[1]) / (self.b[1] - self.a[1]);
        }
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..48 {
            let t = 0.5 * (lo + hi);
            if (self.point(t)[1] > y) == (self.a[1] > y) { lo = t } else { hi = t }
        }
        x < self.point(0.5 * (lo + hi))[0]
    }
    fn shifted(self, by: f64) -> Self {
        let mut ret = self;
        ret.drawing.station += by;
        ret.a[1] += by;
        ret.b[1] += by;
        ret
    }
}

#[derive(Default)]
pub(super) struct Outline(Vec<Span>);
impl Outline {
    pub(super) fn push(&mut self, d: Drawing, e: Edge) {
        let mut t = 0.;
        if let Edge::Arc { from, sweep, .. } = e {
            let mut next = ((from / FRAC_PI_2).floor() + 1.) * FRAC_PI_2;
            while next < from + sweep {
                let u = (next - from) / sweep;
                if u > t {
                    self.0.push(Span::new(d, e, t, u));
                    t = u
                }
                next += FRAC_PI_2;
            }
        }
        self.0.push(Span::new(d, e, t, 1.));
    }
    pub(super) fn checked(mut self) -> Result<Self, String> {
        if self.0.is_empty()
            || self.0.iter().any(|v| !v.error.is_finite() || v.a.into_iter().chain(v.b).any(|x| !x.is_finite()))
        {
            return Err("Check the opening dimensions before measuring the web.".into());
        }
        // Evaluate each join once. Consecutive circular edges can
        // disagree in the last bit at a tangency. Counting that as
        // a break could turn an even number of crossings into one.
        let mut join = self.0.last().unwrap().b;
        for span in &mut self.0 {
            span.a = join;
            join = span.b;
        }
        Ok(self)
    }
    fn bounds(&self, i: usize) -> [f64; 2] {
        self.0.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], p| {
            [lo.min(p.a[i]).min(p.b[i]), hi.max(p.a[i]).max(p.b[i])]
        })
    }
    fn contains(&self, p: Point) -> bool {
        let [left, right] = self.bounds(0);
        p[0] >= left && p[0] <= right && self.0.iter().filter(|s| s.crosses(p)).count() % 2 == 1
    }
    pub(super) fn gap(&self, other: &Self, turn: Option<f64>, budget: &mut usize) -> Result<f64, String> {
        let [a, b] = self.bounds(1);
        let [c, d] = other.bounds(1);
        let mut best = f64::INFINITY;
        // Try both adjacent copies as well. With openings each less
        // than a turn wide there is no closer pair on another copy.
        let lap = turn.unwrap_or(0.);
        let shift = if lap > 0. { ((a + b - c - d) / (2. * lap)).round() * lap } else { 0. };
        for by in [shift, shift - lap, shift + lap].into_iter().take(if turn.is_some() { 3 } else { 1 }) {
            if (a - d - by).max(c + by - b) >= best {
                continue;
            }
            let [x, y] = other.0[0].a;
            let [u, v] = self.0[0].a;
            if self.contains([x, y + by]) || other.contains([u, v - by]) {
                return Ok(0.);
            }
            for &s in &self.0 {
                for &t in &other.0 {
                    closest(s, t.shifted(by), &mut best, budget, 0)?;
                    if best <= ERROR {
                        return Ok(0.);
                    }
                }
            }
        }
        Ok(best)
    }
}

fn dist(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn foot(p: Point, a: Point, b: Point) -> f64 {
    let (x, y) = (b[0] - a[0], b[1] - a[1]);
    let t =
        if x == 0. && y == 0. { 0. } else { (((p[0] - a[0]) * x + (p[1] - a[1]) * y) / (x * x + y * y)).clamp(0., 1.) };
    dist(p, [a[0] + x * t, a[1] + y * t])
}
fn chord(a: Point, b: Point, c: Point, d: Point) -> f64 {
    if segments_meet(a, b, c, d) { 0. } else { foot(a, c, d).min(foot(b, c, d)).min(foot(c, a, b)).min(foot(d, a, b)) }
}
fn closest(s: Span, t: Span, best: &mut f64, budget: &mut usize, depth: usize) -> Result<(), String> {
    if depth > 96 || *budget == 0 {
        return Err(
            "The web check could not resolve every edge. Simplify the drawing or check the openings separately.".into(),
        );
    }
    *budget -= 1;
    for k in 0..2 {
        let gap = (s.a[k].min(s.b[k]) - t.a[k].max(t.b[k])).max(t.a[k].min(t.b[k]) - s.a[k].max(s.b[k]));
        if gap >= *best - ERROR {
            return Ok(());
        }
    }
    let d = chord(s.a, s.b, t.a, t.b);
    let error = s.error + t.error;
    *best = best.min(d + error);
    if d - error >= *best - ERROR {
        return Ok(());
    }
    let (split, other) = if s.error >= t.error { (s, t) } else { (t, s) };
    let mut halves = split.split();
    if dist(halves[1].b, other.a) < dist(halves[0].a, other.a) {
        halves.swap(0, 1)
    }
    for half in halves {
        closest(half, other, best, budget, depth + 1)?
    }
    Ok(())
}
