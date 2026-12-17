//! TL446, TL450. Round openings and product shoulders take an
//! independent two-degree guide on each complete curved edge.
use super::{
    front,
    paths::{distance, point},
    spline::Guide,
};
use crate::engine::{tube, tubecam::CamPoint};

pub(super) struct Side {
    pub(super) guide: Guide,
    pub(super) centre: f64,
    pub(super) r: f64,
    pub(super) sweep: f64,
}
impl Side {
    /// Fit the short interval at the chosen end of an ascending turn.
    pub(super) fn fit(r: f64, centre: f64, sweep: f64, reverse: bool, n: usize) -> Option<Self> {
        let step = std::f64::consts::PI / 90.;
        if !(2..=180).contains(&n)
            || !sweep.is_finite()
            || sweep <= (n - 1) as f64 * step
            || !centre.is_finite()
            || !r.is_finite()
            || r <= 0.
        {
            return None;
        }
        let mut loc = Vec::with_capacity(n + 1);
        let mut xyz = Vec::with_capacity(n + 1);
        let mut total = 0.;
        for i in 0..=n {
            let u = if i == 0 {
                0.
            } else if i == n {
                sweep
            } else if reverse {
                sweep - step * (n - i) as f64
            } else {
                i as f64 * step
            };
            let (y, z) = (centre - sweep * 0.5 + u).sin_cos();
            let p = [0., y * r, z * r];
            if let Some(&q) = xyz.last() {
                total += distance(q, p);
            }
            xyz.push(p);
            loc.push(total);
        }
        Some(Self { guide: Guide::fit(loc, xyz)?, centre, r, sweep })
    }
    // TU730. Inverse in the local frame avoids a bearing seam at
    // zero. Iteration is bounded and the two endpoints are exact.
    pub(super) fn parameter(&self, across: f64) -> f64 {
        let mut t = (0.5 + across / (self.r * self.sweep)).clamp(0., 1.);
        if t <= 1e-12 || t >= 1. - 1e-12 {
            return t.round();
        }
        let (sn, c) = (self.centre + across / self.r).sin_cos();
        for _ in 0..5 {
            let [_, y, z] = self.guide.sample(t);
            t = (t + (sn * z - c * y).atan2(sn * y + c * z) / self.sweep).clamp(0., 1.);
        }
        t
    }
    pub(super) fn sample(&self, t: f64, x: f64, wall: f64, sign: f64) -> CamPoint {
        let mut p = self.guide.sample(t);
        p[0] = x;
        let h = p[1].hypot(p[2]);
        let v = [0., p[1] / h, p[2] / h];
        let mut q = point(p, v, v, wall * h / self.r, self.r);
        q.front = front::signed(v, self.guide.tangent(t).map(|d| sign * d)).map(tube::precision::metric);
        q
    }
}
