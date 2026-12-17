//! TL425–426, TU671–674. The two finishing stations of a narrow
//! rectangular opening can straddle its last corner. Even on a flat
//! wall, the independent straight lengths can decide the lead-out.
use super::paths::{distance, point};
use crate::engine::{
    tube::{ClosingSpans, Feature, Kind, On, V3, entry::Edge, precision::metric, surface::Span},
    tubecam::{CamFace, CamPoint, face},
};
use serde::{Deserialize, Serialize};

const TOL: f64 = 1e-8;
const CLEAR: &str = "These short returns need the original sharp rectangle, entry and finish distances. Use clear_rectangle_reading=true or Clear returns before resizing.";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub width_mm: f64,
    pub height_mm: f64,
    pub entry_uv: [f64; 2],
    /// Along the first run to the corner.
    pub first_mm: f64,
    /// Begin to the final corner, corner to Last, then Last to closure.
    pub to_corner_mm: f64,
    pub from_corner_mm: f64,
    pub closure_mm: f64,
    /// Signed separation at the first and last corner, projected on the
    /// following straight. Each side has its own independent rounding.
    pub first_join_mm: f64,
    pub last_join_mm: f64,
}

fn lengths(f: &Feature, spans: &ClosingSpans, edges: &[Span]) -> Option<[f64; 4]> {
    if !matches!(f.kind, Kind::Rectangle { corner: 0., .. })
        || !matches!(f.on, On::Face(_))
        || f.tabs.is_some()
        || spans.intermediate_mm != [None, None]
    {
        return None;
    }
    let [first, _, _, before, last] = edges else { return None };
    if !edges.iter().all(|edge| matches!(edge.edge, Edge::Line(..))) {
        return None;
    }
    let to_corner = spans.begin_mm - last.length;
    let from_corner = last.length - spans.last_mm;
    let short = [first.length, to_corner, from_corner, spans.last_mm];
    (before.length - to_corner > TOL && short.iter().all(|&v| (0.001..=5.).contains(&v))).then_some(short)
}

#[derive(Clone, Copy, PartialEq)]
struct Axis(usize, f64);
impl Axis {
    fn of(a: V3, b: V3) -> Option<Self> {
        if a.iter().chain(&b).any(|v| !v.is_finite()) {
            return None;
        }
        let k = (0..3).find(|&k| (a[k] - b[k]).abs() > TOL)?;
        if (0..3).any(|i| i != k && (a[i] - b[i]).abs() > TOL) {
            return None;
        }
        Some(Self(k, (b[k] - a[k]).signum()))
    }
    fn reverse(self) -> Self {
        Self(self.0, -self.1)
    }
    fn along(self, a: V3, b: V3) -> f64 {
        (b[self.0] - a[self.0]) * self.1
    }
    fn step(self, mut p: V3, length: f64) -> V3 {
        p[self.0] = metric(metric(p[self.0]) + self.1 * length);
        p
    }
}

fn ends(f: &CamFace) -> Option<(V3, V3)> {
    let a = f.points.first()?.p;
    let b = f.points.last()?.p;
    (f.kind == face::CUT && a.iter().chain(&b).all(|x| x.is_finite())).then_some((a, b))
}

pub(in crate::engine) fn recover(
    f: &Feature,
    spans: &ClosingSpans,
    edges: &[Span],
    cuts: &[&CamFace],
) -> Option<Reading> {
    let expected = lengths(f, spans, edges)?;
    let [first, side, _, _, before, after, last] = cuts else { return None };
    let direction = |f: &CamFace| {
        let (a, b) = ends(f)?;
        Axis::of(a, b)
    };
    let u = direction(first)?;
    let v = direction(side)?;
    if u.0 == v.0 {
        return None;
    }
    let expected_axes = [u, v, u.reverse(), v.reverse(), v.reverse(), u, u];
    for (i, &cut) in cuts.iter().enumerate() {
        let (a, b) = ends(cut)?;
        if !cut.flat
            || cut.start.p.iter().any(|r| !r.is_finite())
            || distance(a, cut.start.p) > TOL
            || distance(b, ends(cuts[(i + 1) % 7])?.0) > TOL
        {
            return None;
        }
        let along = Axis::of(a, b)?;
        if along != expected_axes[i] {
            return None;
        }
        for pair in cut.points.windows(2) {
            let (u, v) = (pair[0].p, pair[1].p);
            if along.along(u, v) <= 0. || (0..3).any(|j| !v[j].is_finite() || j != along.0 && (v[j] - a[j]).abs() > TOL)
            {
                return None;
            }
        }
    }
    let measure = |edge: &CamFace| {
        let [a, b] = edge.points.as_slice() else { return None };
        Some(distance(a.p, b.p))
    };
    let (p, q) = ends(side)?;
    let (a, b) = ends(after)?;
    let Kind::Rectangle { width, height, .. } = f.kind else { return None };
    let v = Reading {
        width_mm: width,
        height_mm: height,
        entry_uv: edges[0].edge.sample(0.),
        first_mm: measure(first)?,
        to_corner_mm: measure(before)?,
        from_corner_mm: measure(after)?,
        closure_mm: measure(last)?,
        first_join_mm: Axis::of(p, q)?.along(ends(first)?.1, p),
        last_join_mm: Axis::of(a, b)?.along(a, ends(before)?.1),
    };
    // TU672. Ignore a measurement already represented by the ordinary
    // dimensions at exchange precision.
    if metric(v.first_join_mm) == 0.
        && metric(v.last_join_mm) == 0.
        && v.lengths().into_iter().zip(expected).all(|(x, y)| metric(x) == metric(y))
    {
        return None;
    }
    v.fits(expected).then_some(v)
}

fn replace(q: &mut CamPoint, p: V3) -> Result<(), String> {
    if distance(q.p, p) > TOL || p.iter().chain(&q.p).any(|v| !v.is_finite()) {
        return Err(CLEAR.into());
    }
    // The surface remains planar. Recompute the turned coordinates.
    *q = CamPoint { front: q.front, laser: q.laser, ..point(p, q.v, q.n, q.wall, q.radius) };
    Ok(())
}

impl Reading {
    fn lengths(self) -> [f64; 4] {
        [self.first_mm, self.to_corner_mm, self.from_corner_mm, self.closure_mm]
    }

    pub fn description(self) -> String {
        format!(
            "First {:.10} mm · To corner {:.10} mm · From corner {:.10} mm · Last {:.10} mm\nCorner differences {:+.10} and {:+.10} mm",
            self.first_mm,
            self.to_corner_mm,
            self.from_corner_mm,
            self.closure_mm,
            self.first_join_mm,
            self.last_join_mm
        )
    }

    fn fits(self, expected: [f64; 4]) -> bool {
        self.first_join_mm.abs() <= TOL
            && self.last_join_mm.abs() <= TOL
            && self.lengths().into_iter().zip(expected).all(|(v, q)| (v - q).abs() <= TOL)
    }

    pub(in crate::engine) fn check(self, f: &Feature, spans: &ClosingSpans) -> Result<(), String> {
        let Kind::Rectangle { width, height, .. } = f.kind else { return Err(CLEAR.into()) };
        let edges = Span::outline(f, None)?;
        if self.width_mm != width
            || self.height_mm != height
            || edges.first().is_none_or(|e| e.edge.sample(0.) != self.entry_uv)
        {
            return Err(CLEAR.into());
        }
        if lengths(f, spans, &edges).is_some_and(|v| self.fits(v)) { Ok(()) } else { Err(CLEAR.into()) }
    }

    pub(super) fn apply(self, faces: &mut [CamFace]) -> Result<(), String> {
        let [_, first, side, _, previous, before, after, last] = faces else { return Err(CLEAR.into()) };
        let axis = |f: &CamFace| {
            let (a, b) = ends(f).ok_or(CLEAR)?;
            Axis::of(a, b).ok_or(CLEAR)
        };
        let first_axis = axis(first)?;
        let side_axis = axis(side)?;
        let back = axis(before)?;
        let across = axis(after)?;
        let closure = axis(last)?;
        if first_axis.0 == side_axis.0 || back != side_axis.reverse() || across != first_axis || closure != first_axis {
            return Err(CLEAR.into());
        }
        if first.points.len() != 2 || before.points.len() != 2 || after.points.len() != 2 || last.points.len() != 2 {
            return Err(CLEAR.into());
        }
        let a = first_axis.step(first.points[0].p, self.first_mm);
        replace(&mut first.points[1], a)?;
        replace(&mut side.points[0], side_axis.step(a, self.first_join_mm))?;
        let b = closure.step(last.points[1].p, -self.closure_mm);
        replace(&mut last.points[0], b)?;
        replace(&mut after.points[1], b)?;
        let c = across.step(b, -self.from_corner_mm);
        replace(&mut after.points[0], c)?;
        let d = across.step(c, self.last_join_mm);
        replace(&mut before.points[1], d)?;
        let e = back.step(d, -self.to_corner_mm);
        replace(&mut before.points[0], e)?;
        replace(previous.points.last_mut().ok_or(CLEAR)?, e)?;
        Ok(())
    }
}
