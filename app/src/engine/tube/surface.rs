//! TU194, TL239, TU325. Follow the contact on the outer skin for
//! projected circular holes and slots, including straight flanks.
use super::{
    Feature, Kind, On,
    entry::{self, Edge},
};

pub(in crate::engine) struct Span {
    pub edge: Edge,
    pub length: f64,
    map: Option<Map>,
}

struct Map {
    tube: f64,
    offset: f64,
    edge: Edge,
    stations: Vec<f64>,
}

impl Map {
    // The head-view transverse coordinate u adds a depth sqrt(R²-u²).
    // The gradient matters even along a straight projected line.
    fn speed(&self, t: f64) -> f64 {
        let z = |u: f64| ((self.tube - u) * (self.tube + u)).sqrt();
        match self.edge {
            Edge::Arc { centre, r, from, sweep } => {
                let (s, c) = (from + t * sweep).sin_cos();
                let u = self.offset + centre[1] + r * s;
                r * sweep * 1_f64.hypot(c * u / z(u))
            }
            Edge::Line(a, b) => {
                let dy = b[1] - a[1];
                let u = self.offset + a[1] + t * dy;
                (b[0] - a[0]).hypot(dy * self.tube / z(u))
            }
        }
    }
    fn integrate(&self, a: f64, b: f64) -> f64 {
        // Eight-point Gauss-Legendre rule on a short part of the circle.
        let mid = 0.5 * (a + b);
        let half = 0.5 * (b - a);
        let sum = |x| self.speed(mid - half * x) + self.speed(mid + half * x);
        half * (0.362683783378362 * sum(0.1834346424956498)
            + 0.3137066458778873 * sum(0.525532409916329)
            + 0.2223810344533745 * sum(0.7966664774136267)
            + 0.1012285362903763 * sum(0.9602898564975363))
    }
    fn length(&self, t: f64) -> f64 {
        let n = self.stations.len() - 1;
        let j = ((t * n as f64) as usize).min(n);
        self.stations[j] + self.integrate(j as f64 / n as f64, t)
    }
    fn fraction(&self, d: f64) -> f64 {
        let n = self.stations.len() - 1;
        let j = self.stations.partition_point(|s| *s < d).saturating_sub(1).min(n - 1);
        let start = j as f64 / n as f64;
        let mut lo = start;
        let mut hi = (j + 1) as f64 / n as f64;
        let local = d - self.stations[j];
        let mut t = start + (hi - start) * local / (self.stations[j + 1] - self.stations[j]);
        for _ in 0..42 {
            let diff = self.integrate(start, t) - local;
            if diff.abs() < 1e-11 {
                return t;
            }
            if diff > 0. {
                hi = t;
            } else {
                lo = t;
            }
            let next = t - diff / self.speed(t);
            t = if lo < next && next < hi { next } else { 0.5 * (lo + hi) };
        }
        t
    }
}

impl Span {
    /// TL433, TU702. An entry just before the positive axial
    /// radius can cross it on a single face. Keep both arc grids.
    pub fn crosses_zero(f: &Feature, edges: &[Self]) -> bool {
        if !matches!((f.on, &f.kind), (On::Face(_), Kind::Hole { .. } | Kind::Slot { .. }))
            || f.tabs.is_some()
            || f.finish.as_ref().is_some_and(|p| p.join_along || p.cap_run_mm != 0. || p.cap_reading.is_some())
        {
            return false;
        }
        let [a, b, ..] = edges else { return false };
        matches!((a.edge, b.edge),
            (Edge::Arc { centre, r, from, sweep }, Edge::Arc { centre: next, r: other, from: 0., .. })
            if centre == next && r == other && (from + sweep - std::f64::consts::TAU).abs() < 1e-10)
    }

    pub fn outline(f: &Feature, outer: Option<f64>) -> Result<Vec<Self>, String> {
        let projected = matches!(f.on, On::Projected(_)) && matches!(f.kind, Kind::Hole { .. } | Kind::Slot { .. });
        let mut out = Vec::new();
        // TU481. A near-axial entry can be on the guide join. Keep
        // its actual contact on the lead and final return. In this case
        // the guide itself has no extra sliver at the start or finish.
        let mut axial;
        let guide = if f.tabs.is_none()
            && let (On::Projected(_), Kind::Hole { diameter }, Some(a), Some(r)) = (f.on, &f.kind, f.entry_angle, outer)
            && (a.to_radians() * 0.5).sin().abs() * diameter <= 1e-6
            && {
                let y = f.across + 0.5 * diameter * a.to_radians().sin();
                let z = |u: f64| ((r - u) * (r + u)).sqrt();
                let across = (a.to_radians() * 0.5).sin() * diameter;
                across.hypot(z(y) - z(f.across)) <= 1e-6
            } {
            axial = f.clone();
            axial.entry_angle = None;
            &axial
        } else {
            f
        };
        for edge in entry::outline(guide)? {
            let Some(tube) = outer.filter(|_| projected) else {
                out.push(Self { edge, length: edge.length(), map: None });
                continue;
            };
            // TL319. Keep the crown when a flank passes through it.
            // A start at the crown already supplies this boundary.
            if let Edge::Line(a, b) = edge {
                let u = a[1] + f.across;
                let v = b[1] + f.across;
                if u.min(v) < -1e-7 && u.max(v) > 1e-7 {
                    let crown = edge.sample(u / (u - v));
                    out.push(Self::projected(Edge::Line(a, crown), tube, f.across)?);
                    out.push(Self::projected(Edge::Line(crown, b), tube, f.across)?);
                    continue;
                }
            }
            out.push(Self::projected(edge, tube, f.across)?);
        }
        Ok(out)
    }

    fn projected(edge: Edge, tube: f64, offset: f64) -> Result<Self, String> {
        let (reach, turn) = match edge {
            Edge::Arc { centre, r, sweep, .. } if r > 0. && sweep > 0. => ((offset + centre[1]).abs() + r, sweep),
            Edge::Line(a, b) => ((offset + a[1]).abs().max((offset + b[1]).abs()), (b[1] - a[1]).abs() / tube),
            _ => return Err("Check the radius and sweep of the projected opening.".into()),
        };
        if !(tube.is_finite() && tube > reach && turn.is_finite()) {
            return Err("Keep the projected opening inside the tube outline.".into());
        }
        if turn == 0. {
            return Ok(Self { edge, length: edge.length(), map: None });
        }
        // Refine the distance map near tangency. The bore check imposes
        // a further limit before a feature can be saved.
        let mut map = Map { tube, offset, edge, stations: vec![0.] };
        let step = ((tube - reach) / tube).sqrt().clamp(0.002, 0.125);
        let n = ((turn / step).ceil() as usize).max(1);
        let mut length = 0.;
        for i in 0..n {
            length += map.integrate(i as f64 / n as f64, (i + 1) as f64 / n as f64);
            map.stations.push(length);
        }
        if !(length.is_finite() && length > 0.) {
            return Err("Check the projected dimensions and Across.".into());
        }
        Ok(Self { edge, length, map: Some(map) })
    }
    /// Distance on the outside at a fraction of the drawing edge.
    pub fn distance(&self, t: f64) -> f64 {
        self.map.as_ref().map_or(t * self.length, |m| m.length(t))
    }
    /// Fraction on the drawing edge at a fraction of the outside length.
    pub fn parameter(&self, t: f64) -> f64 {
        if t <= 0. || t >= 1. {
            return t.clamp(0., 1.);
        }
        self.map.as_ref().map_or(t, |m| m.fraction(t * self.length))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lengths_match_a_fine_independent_spatial_polygon() {
        let mut f = Feature {
            on: On::Projected(38.),
            along: 100.,
            across: 0.,
            kind: Kind::Hole { diameter: 8. },
            finish: None,
            lead: None,
            entry_angle: Some(24.5),
            tabs: None,
        };
        for (tube, r, h) in [(20., 4., 0.), (20., 8., -5.), (120., 69., 50.9), (5., 0.45, 4.3)] {
            f.kind = Kind::Hole { diameter: r * 2. };
            f.across = h;
            let spans = Span::outline(&f, Some(tube)).unwrap();
            let mut length = 0.;
            for edge in spans {
                let point = |t| {
                    let [x, w] = edge.edge.sample(t);
                    [x, w, (tube * tube - (h + w).powi(2)).sqrt()]
                };
                let mut prev = point(0.);
                let mut sum = 0.;
                for i in 1..=32768 {
                    let q = point(i as f64 / 32768.);
                    sum += (q[0] - prev[0]).hypot(q[1] - prev[1]).hypot(q[2] - prev[2]);
                    prev = q;
                }
                assert!((sum - edge.length).abs() < 1e-6, "{sum} {}", edge.length);
                for k in 0..=50 {
                    let t = k as f64 / 50.;
                    assert!((edge.distance(edge.parameter(t)) - t * edge.length).abs() < 1e-9);
                }
                length += edge.length;
            }
            assert!(length > std::f64::consts::TAU * r);
        }
    }
}
