//! TL300–301, TU292–294. A fixed tool cuts two different curves.
//! Space contacts by outside length, using the larger turn of the
//! tangents at the outer wall and at the bore to count the steps.
use super::paths::distance;
use crate::engine::{
    tube::{Feature, Kind, On, TOL, entry::Edge, surface::Span},
    tubecam::CamPoint,
    tubeprogram::MAX_POINTS,
};

const EPS: f64 = 1e-8;

pub(super) struct Circle {
    radius: f64,
    across: f64,
    walls: [f64; 2],
    anchors: Vec<f64>,
    split_after_clip: bool,
}

impl Circle {
    pub fn new(f: &Feature, outer: Option<f64>, wall: f64, spans: &[Span]) -> Result<Option<Self>, String> {
        let (On::Projected(_), Kind::Hole { diameter }) = (f.on, &f.kind) else { return Ok(None) };
        let outer = outer.ok_or("Project a circle on round tube.")?;
        let radius = diameter * 0.5;
        if !(outer - wall > f.across.abs() + radius && wall > 0. && radius > 0.) {
            return Err("Keep the projected hole strictly inside the bore.".into());
        }
        let mut result = Self {
            radius,
            across: f.across,
            walls: [outer, outer - wall],
            anchors: Vec::new(),
            split_after_clip: false,
        };
        let length = spans.iter().map(|s| s.length).sum::<f64>();
        let angle = |at: f64| {
            let mut s = at.rem_euclid(length);
            for span in spans {
                if s <= span.length + EPS {
                    return bearing(span, s / span.length);
                }
                s -= span.length;
            }
            bearing(&spans[0], 0.)
        };
        // Rejoin the arc split at the entry before locating the grid.
        // The two halves can have different lengths on an offset hole.
        let split = match spans {
            [a, b] => [(0., a.length), (a.length, b.length)],
            [a, b, c] => [(-c.length, c.length + a.length), (a.length, b.length)],
            _ => return Err("Use two circular arcs on a projected hole.".into()),
        };
        for (origin, perimeter) in split {
            let step = perimeter / 8.;
            for k in 0..8 {
                let a = origin + step * k as f64;
                let b = a + step;
                result.anchors.push(a.rem_euclid(length));
                // TU293. Estimate when to halve an interval before
                // clipping to the requested start and closing distances.
                if result.turn(angle(a)?, angle(b)?) > 23. {
                    result.anchors.push((a + 0.5 * step).rem_euclid(length));
                }
            }
        }
        result.anchors.sort_by(f64::total_cmp);
        Ok(Some(result))
    }
    /// TL320, TU326. Anchor both partial arcs of an entry on the same
    /// cap grid. A slot has two separate centres in the head view.
    pub fn slot_cap(
        f: &Feature,
        outer: Option<f64>,
        wall: f64,
        spans: &[Span],
        index: usize,
    ) -> Result<Option<Self>, String> {
        let span = &spans[index];
        let (On::Projected(_), Kind::Slot { .. }, Edge::Arc { centre, r, .. }) = (f.on, &f.kind, span.edge) else {
            return Ok(None);
        };
        let outer = outer.ok_or("Project a slot on round tube.")?;
        let across = f.across + centre[1];
        if !(outer - wall > across.abs() + r && wall > 0. && r > 0.) {
            return Err("Keep the projected slot strictly inside the bore.".into());
        }
        let mut before = 0.;
        let mut length = span.length;
        let last = spans.len() - 1;
        if (index == 0 || index == last)
            && last > 0
            && let Edge::Arc { centre: other, .. } = spans[last - index].edge
            && centre == other
        {
            length += spans[last - index].length;
            if index == 0 {
                before = spans[last].length;
            }
        }
        let anchors =
            (1..8).map(|i| length * i as f64 / 8. - before).filter(|d| *d > EPS && *d < span.length - EPS).collect();
        Ok(Some(Self { radius: r, across, walls: [outer, outer - wall], anchors, split_after_clip: true }))
    }
    fn turn(&self, a: f64, b: f64) -> f64 {
        let tangent = |angle: f64, r: f64| {
            let (s, c) = angle.sin_cos();
            let u = self.across + self.radius * s;
            let dz = -u * c / ((r - u) * (r + u)).sqrt();
            let scale = 1. / dz.hypot(1.);
            [-s * scale, c * scale, dz * scale]
        };
        self.walls
            .into_iter()
            .map(|r| {
                let (p, q) = (tangent(a, r), tangent(b, r));
                p.into_iter().zip(q).map(|(x, y)| x * y).sum::<f64>().clamp(-1., 1.).acos().to_degrees()
            })
            .fold(0., f64::max)
    }
    pub fn stops(&self, span: &Span, station: f64, lo: f64, hi: f64) -> Result<Vec<f64>, String> {
        let mut prev = lo;
        let mut angle = bearing(span, lo)?;
        let first = station + span.length * lo;
        let last = station + span.length * hi;
        let mut out = vec![];
        for end in self
            .anchors
            .iter()
            .copied()
            .filter(|x| *x > first + EPS && *x < last - EPS)
            .map(|x| (x - station) / span.length)
            .chain([hi])
        {
            // TU326. A closing boundary can shorten the last slot
            // interval enough that it no longer needs a midpoint.
            let half = self.split_after_clip && self.turn(angle, bearing(span, end)?) > 23.;
            for stop in half.then_some((prev + end) * 0.5).into_iter().chain([end]) {
                let next = bearing(span, stop)?;
                let n = ((self.turn(angle, next) / 6. - 1e-10).ceil() as usize).max(1);
                if n > MAX_POINTS - out.len() {
                    return Err("Reduce the size of the projected opening.".into());
                }
                out.extend((1..=n).map(|i| prev + (stop - prev) * i as f64 / n as f64));
                angle = next;
                prev = stop;
            }
        }
        Ok(out)
    }
}

fn bearing(span: &Span, at: f64) -> Result<f64, String> {
    let Edge::Arc { from, sweep, .. } = span.edge else { return Err("Expected a circular projected edge.".into()) };
    Ok(from + sweep * span.parameter(at))
}

/// TU294. Check the entire interval at both walls, including
/// projected slot caps. The largest chord error can be off centre.
#[derive(Clone, Copy)]
pub(super) struct Bound {
    edge: Edge,
    bore: f64,
    across: f64,
    allowance: f64,
}

impl Bound {
    pub fn new(f: &Feature, outer: Option<f64>, wall: f64, edge: Edge) -> Option<Self> {
        if !matches!(f.on, On::Projected(_)) {
            return None;
        }
        let measured = f.finish.as_ref().is_some_and(|v| v.projection_reading.is_some());
        let allowance = if measured { super::slot_projection::LIMIT } else { 0. };
        Some(Self { edge, bore: outer? - wall, across: f.across, allowance })
    }

    /// TU327. On a straight slot flank, allow for the turning bore
    /// even when the visible face turns less. Retain long-run spacing.
    pub fn flank(&self, span: &Span, lo: f64, hi: f64) -> Result<Vec<f64>, String> {
        let Edge::Line(a, b) = self.edge else { return Err("Expected a straight flank.".into()) };
        let theta = |u: f64| ((u + self.across) / self.bore).asin().to_degrees();
        let turn = (theta(a[1]) - theta(b[1])).abs();
        if !turn.is_finite() {
            return Err("Keep the projected flank inside the bore.".into());
        }
        let pitch = (turn / 6. - 1e-10).ceil().max(1.);
        let n = ((hi - lo) * pitch - 1e-10).ceil() as usize;
        let mut stops = super::linear::stops(span.length * (hi - lo))?;
        if stops.len() < n {
            stops = (1..=n).map(|i| i as f64 / n as f64).collect();
        }
        Ok(stops.into_iter().map(|s| lo + (hi - lo) * s).collect())
    }

    pub fn refine(&self, lo: f64, hi: f64, first: &CamPoint, last: &CamPoint) -> bool {
        let exit = |p: &CamPoint| std::array::from_fn(|i| p.p[i] - p.wall * p.v[i]);
        if distance(exit(first), exit(last)) > 10. + EPS {
            return true;
        }
        // Parameterise the edge on this interval by t in [0,1].
        // Bound |u|, |u'| and |u''| for its transverse coordinate.
        // The last term is also the norm of the planar acceleration.
        let (u, du, ddu, length) = match self.edge {
            Edge::Line(a, b) => {
                let d = (b[1] - a[1]) * (hi - lo);
                let start = self.across + a[1] + lo * (b[1] - a[1]);
                (start.abs().max((start + d).abs()), d.abs(), 0., d.hypot((b[0] - a[0]) * (hi - lo)))
            }
            Edge::Arc { centre, r, from, sweep } => {
                let (s, c) = (from + 0.5 * (lo + hi) * sweep).sin_cos();
                let turn = (hi - lo) * sweep;
                let max_cos = (c.abs() + 0.5 * turn).min(1.);
                let offset = self.across + centre[1];
                let u = ((offset + r * s).abs() + 0.5 * r * turn * max_cos).min(offset.abs() + r);
                (u, r * turn * max_cos, r * turn * turn, r * turn)
            }
        };
        if u >= self.bore {
            return true;
        }
        // z = sqrt(R²−u²). Both contributions to this bound on |z''|
        // decrease with R, so the bore also bounds the outside.
        let z = ((self.bore - u) * (self.bore + u)).sqrt();
        let depth = (self.bore * du / z).powi(2) / z + u * ddu / z;
        let bend = ddu.hypot(depth);
        // Linear interpolation on [0,1] misses by at most max |p''|/8.
        // Also halve spans with room for a full two-step tangent turn.
        // TU570. Reserve the possible displacement at both ends of a corrected chord.
        bend > 8. * (TOL - self.allowance) || bend > length * 12_f64.to_radians()
    }
}
