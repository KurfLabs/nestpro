//! TU340. A projected cut can pass through the weld between its
//! openings on the OD and the bore. Enlarge the angular interval at
//! every radius before comparing it with a longitudinal line.
use super::{Feature, On, Range, Section, TAU};

#[derive(Clone, Copy)]
pub(super) struct Projection {
    r: [f64; 2],
    u: [f64; 2],
    a: f64,
}

impl Projection {
    pub(super) fn of(s: &Section, f: &Feature) -> Option<Self> {
        let On::Projected(a) = f.on else { return None };
        if f.kind.marking() {
            return None;
        }
        let radius = s.width * 0.5;
        let u = f.kind.limits().map(|p| p[1] + f.across);
        Some(Self { r: [radius - s.wall, radius], u, a: a.rem_euclid(360.).to_radians() })
    }

    // A displaced edge occupies angle A - asin(u/r) + d/r. Its
    // derivative changes sign only where u/sqrt(1-u²/r²) = d.
    pub(super) fn band(self, clearance: f64) -> Range {
        let [ri, ro] = self.r;
        let bound = |u: f64, d: f64, lower: bool| {
            let angle = |r: f64| self.a - (u / r).clamp(-1., 1.).asin() + d / r;
            let choose = if lower { f64::min } else { f64::max };
            let mut result = choose(angle(ri), angle(ro));
            if d.abs() > u.abs() && d.signum() == u.signum() {
                let r = u.abs() / (1. - (u / d).powi(2)).sqrt();
                if r > ri && r < ro {
                    result = choose(result, angle(r))
                }
            }
            result / TAU
        };
        Range { lo: bound(self.u[1], -clearance, true), hi: bound(self.u[0], clearance, false), scale: 1., period: 1. }
    }

    pub(super) fn gap(self, at: f64, mut upper: f64) -> f64 {
        if self.band(0.).gap(at) == 0. {
            return 0.;
        }
        let mut lower = 0.;
        for _ in 0..48 {
            let mid = (upper + lower) * 0.5;
            if self.band(mid).gap(at) == 0. { upper = mid } else { lower = mid }
        }
        upper
    }
}
