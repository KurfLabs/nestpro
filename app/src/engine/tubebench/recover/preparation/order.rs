//! TU121. Compare travel at equal fractions of the two paths. Test
//! every knot on both paths. Between two consecutive knots the position
//! difference is linear, so its length cannot exceed both endpoint
//! lengths. Interpolated tool angles are estimates at these stations.
use super::{V3, distance};
use crate::lt8::trace::Point;

#[derive(Debug, Default)]
pub(super) struct Travel {
    pub ordered_mm: f64,
    pub tool_degrees: f64,
    pub length_difference_mm: f64,
    pub phase_mm: f64,
}

struct Segment<'a> {
    a: &'a Point,
    b: &'a Point,
    start: f64,
    end: f64,
}

fn sub(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: V3, b: V3) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
fn lerp(a: V3, b: V3, t: f64) -> V3 {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

impl Segment<'_> {
    fn at(&self, s: f64) -> (V3, V3) {
        let t = ((s - self.start) / (self.end - self.start)).clamp(0., 1.);
        (lerp(self.a.position_mm, self.b.position_mm, t), lerp(self.a.tool, self.b.tool, t))
    }
    fn nearest(&self, p: V3) -> (f64, f64) {
        let ab = sub(self.b.position_mm, self.a.position_mm);
        let t = (dot(sub(p, self.a.position_mm), ab) / dot(ab, ab)).clamp(0., 1.);
        (distance(p, lerp(self.a.position_mm, self.b.position_mm, t)), self.start + t * (self.end - self.start))
    }
}

struct Path<'a> {
    edges: Vec<Segment<'a>>,
    length: f64,
    closed: bool,
}

impl<'a> Path<'a> {
    fn new(points: &[&'a Point]) -> Result<Self, String> {
        let mut length = 0.;
        let mut edges = Vec::with_capacity(points.len().saturating_sub(1));
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let d = distance(a.position_mm, b.position_mm);
            if d > 1e-10 {
                edges.push(Segment { a, b, start: length, end: length + d });
                length += d;
            }
        }
        if !length.is_finite() || length <= 1e-9 {
            return Err("Need positive travel on both prepared paths.".into());
        }
        let closed = distance(points[0].position_mm, points.last().unwrap().position_mm) <= 1e-6;
        Ok(Self { edges, length, closed })
    }
    fn nearest(&self, p: V3) -> f64 {
        let s = self.edges.iter().map(|e| e.nearest(p)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
        if self.length - s <= 1e-9 { 0. } else { s }
    }
    // Match both incoming and outgoing tools at a repeated position.
    fn at(&self, s: f64, wrap: bool, leaving: bool) -> (V3, V3) {
        let mut s = if wrap { s.rem_euclid(self.length) } else { s.clamp(0., self.length) };
        const EPS: f64 = 1e-9;
        if wrap {
            if leaving && self.length - s <= EPS {
                s = 0.;
            }
            if !leaving && s <= EPS {
                s = self.length;
            }
        }
        let idx = self.edges.partition_point(|e| if leaving { e.end <= s + EPS } else { e.end < s - EPS });
        self.edges[idx.min(self.edges.len() - 1)].at(s)
    }
    fn compare_knots(&self, other: &Path<'_>, offset: f64, wrap: bool, result: &mut Travel) -> Result<(), String> {
        for e in &self.edges {
            for (q, s, leaving) in [(e.a, e.start, true), (e.b, e.end, false)] {
                let station = offset + s * other.length / self.length;
                let (pos, tool) = other.at(station, wrap, leaving);
                let d = distance(pos, q.position_mm);
                let den = (dot(tool, tool) * dot(q.tool, q.tool)).sqrt();
                if !d.is_finite() || !den.is_finite() || den < 1e-8 {
                    return Err("Check the tool directions on both prepared paths.".into());
                }
                let angle = (dot(q.tool, tool) / den).clamp(-1., 1.).acos().to_degrees();
                result.ordered_mm = result.ordered_mm.max(d);
                result.tool_degrees = result.tool_degrees.max(angle);
            }
        }
        Ok(())
    }
}

pub(super) fn compare(original: &[&Point], native: &[&Point], cyclic: bool) -> Result<Travel, String> {
    let a = Path::new(original)?;
    let b = Path::new(native)?;
    let wrap = cyclic && a.closed && b.closed;
    let phase_mm = if wrap { b.nearest(original[0].position_mm) } else { 0. };
    let mut result = Travel { length_difference_mm: (a.length - b.length).abs(), phase_mm, ..Default::default() };
    a.compare_knots(&b, phase_mm, wrap, &mut result)?;
    b.compare_knots(&a, -phase_mm * a.length / b.length, wrap, &mut result)?;
    Ok(result)
}
