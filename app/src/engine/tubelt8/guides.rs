//! TL240, TU197. On a small centred projection the intermediate
//! stations follow the chord parameter of a periodic guide. Interpolate
//! only distance along the curve. Every contact stays on both surfaces.
use super::paths::distance;
use crate::engine::tube::{Feature, Kind, On, entry::Edge, surface::Span};
use std::f64::consts::{PI, TAU};

pub(super) struct Guides {
    chord: Vec<f64>,
    delta: Vec<f64>,
    second: Vec<f64>,
}

impl Guides {
    pub fn small(f: &Feature, tube: Option<f64>, edges: &[Span]) -> Option<Self> {
        let (On::Projected(_), Kind::Hole { diameter }, [a, b]) = (f.on, &f.kind, edges) else { return None };
        let tube = tube?;
        let r = diameter * 0.5;
        let Edge::Arc { from, sweep, .. } = a.edge else { return None };
        // Estimated knot interval and longer step. Limit this estimate
        // to an axial diameter join and a guide sag below 0.001 mm.
        let step = 1.806_f64.to_radians();
        let long = 1.69 * step;
        let ratio2 = (r / tube).powi(2);
        if f.across.abs() > 1e-6
            || from.abs() > 1e-10
            || (sweep - PI).abs() > 1e-10
            || r * (1. - (long * (1. + ratio2) * 0.5).cos()) > 0.001
            || r > tube * 0.15
        {
            return None;
        }
        let xyz = |t: f64| {
            let (s, c) = t.sin_cos();
            let y = f.across - r * s;
            [-r * c, y, ((tube - y) * (tube + y)).sqrt()]
        };
        let mut prev = xyz(0.);
        let mut chord = vec![0.];
        let mut delta = vec![0.];
        let mut t = 0.;
        let mut i = 0;
        // Begin on the diameter opposite closure and go round once.
        while t < TAU {
            let gap = if i > 0 && i % 10 == 0 { long } else { step };
            // TU198. Estimate the four repeating variations around the
            // hole from the ratio of its radius to the cylinder radius.
            let mid = t + gap * 0.5;
            t = (t + gap * (1. + ratio2 * (4. * mid).cos())).min(TAU);
            let q = xyz(t);
            chord.push(chord[i] + distance(q, prev));
            prev = q;
            delta.push(if t < PI { b.distance(t / PI) } else { b.length + a.distance((t - PI) / PI) });
            i += 1;
        }
        let (total, perimeter) = (chord[i], a.length + b.length);
        for (p, d) in chord.iter_mut().zip(&mut delta) {
            *p /= total;
            *d = *d / perimeter - *p;
        }
        // Periodic cubic spline for the difference between fractional
        // arc length and fractional chord length. The diagonal of this
        // system is twice the sum of its two off-diagonal entries.
        let mut second = vec![0.; i + 1];
        for _ in 0..20 {
            for j in 0..i {
                let k = if j == 0 { i - 1 } else { j - 1 };
                let x = chord[k + 1] - chord[k];
                let y = chord[j + 1] - chord[j];
                let left = (delta[k + 1] - delta[k]) / x;
                let right = (delta[j + 1] - delta[j]) / y;
                second[j] = (6. * (right - left) - x * second[k] - y * second[j + 1]) / (2. * (x + y));
            }
            second[i] = second[0];
        }
        Some(Self { chord, delta, second })
    }
    fn bias(&self, t: f64) -> f64 {
        let i = self.chord.partition_point(|s| *s < t).saturating_sub(1).min(self.chord.len() - 2);
        let h = self.chord[i + 1] - self.chord[i];
        let v = (t - self.chord[i]) / h;
        let u = 1. - v;
        u * self.delta[i]
            + v * self.delta[i + 1]
            + h * h / 6. * ((u * u * u - u) * self.second[i] + (v * v * v - v) * self.second[i + 1])
    }
    /// Change interior samples only. The lead, joins and dimensions
    /// of explicit finishing spans always take precedence.
    pub fn apply(&self, first: bool, lo: f64, hi: f64, stops: &mut [f64]) {
        let offset = if first { 0.5 } else { 0. };
        let correction = |t| 2. * self.bias(offset + 0.5 * t);
        redistribute(lo, hi, stops, correction);
    }
}

/// TU571. The nominal endpoints of an eighth can be interrupted by
/// an explicit station. Preserve it when redistributing the interior.
pub(super) fn redistribute(lo: f64, hi: f64, stops: &mut [f64], correction: impl Fn(f64) -> f64) {
    let (a, b) = (if lo > 0. { correction(lo) } else { 0. }, if hi < 1. - 1e-10 { correction(hi) } else { 0. });
    let first_anchor = (((lo * 8. + 1e-10).floor() + 1.) / 8.).min(hi);
    let last_anchor = (((hi * 8. - 1e-10).ceil() - 1.) / 8.).max(lo);
    let n = stops.len();
    for j in 0..n.saturating_sub(1) {
        let t = stops[j];
        // The stations at the ends of a shortened guide interval
        // are physical distances. Map them back to guide fractions.
        let mut phase = t;
        if t < first_anchor {
            phase -= a * (first_anchor - t) / (first_anchor - lo);
        }
        if t > last_anchor {
            phase -= b * (t - last_anchor) / (hi - last_anchor);
        }
        let min = if j == 0 { lo } else { stops[j - 1] };
        let s = phase + correction(phase);
        if s > min && s < stops[j + 1] {
            stops[j] = s;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn projection() -> Feature {
        Feature {
            on: On::Projected(32.),
            kind: Kind::Hole { diameter: 3.6 },
            along: 85.,
            across: 0.,
            lead: None,
            entry_angle: None,
            finish: None,
            tabs: None,
        }
    }
    fn guide(f: &Feature, r: f64) -> Option<Guides> {
        Guides::small(f, Some(r), &Span::outline(f, Some(r)).unwrap())
    }

    #[test]
    fn stations_stay_ordered_and_leave_the_prescribed_join_and_finish_untouched() {
        let g = guide(&projection(), 20.).unwrap();
        // Independently sum 200 straight steps along the cylinder for
        // each chord. Compare the two fractions of a circuit at knot 40.
        let chord = 0.210793326885702;
        assert!((g.chord[40] - chord).abs() < 1e-12);
        assert!((g.bias(chord) + 5.64412547e-7).abs() < 3e-11);
        assert!(g.bias(0.).abs() < 1e-12 && g.bias(1.).abs() < 1e-12);
        for first in [false, true] {
            for (lo, hi) in [(0., 1.), (0., 0.142), (0.142, 0.241), (0.241, 1.), (0.124999, 0.125001)] {
                let mut stations: Vec<f64> = (1..=48).map(|i| lo + (hi - lo) * i as f64 / 48.).collect();
                let before = stations.clone();
                g.apply(first, lo, hi, &mut stations);
                assert_eq!(stations.last(), before.last());
                assert!(stations[0] > lo && stations.windows(2).all(|a| a[0] < a[1]));
                assert!(stations.iter().zip(&before).all(|(a, b)| (a - b).abs() < 5e-6));
                if hi - lo > 0.1 {
                    assert_ne!(stations, before);
                }
            }
        }
    }

    #[test]
    fn the_guide_estimate_is_limited_to_small_centred_axial_projections() {
        let mut f = projection();
        assert!(guide(&f, 11.).is_none());
        f.across = 0.1;
        assert!(guide(&f, 20.).is_none());
        f.across = 0.;
        f.entry_angle = Some(30.);
        assert!(guide(&f, 20.).is_none());
        f.entry_angle = None;
        f.kind = Kind::Hole { diameter: 6.2 };
        assert!(guide(&f, 30.).is_none());
        f.kind = Kind::Slot { length: 8., width: 3.6, angle: 0. };
        assert!(guide(&f, 30.).is_none());
    }
}
