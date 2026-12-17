//! TL460–461. Fit repeated short runs of equal pitch to the measured
//! distance error. No move or angle from the source is retained.
use super::{EPS, GOAL, Knot, LIMIT, MAX_KNOTS, RESIDUAL, Reading};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub(super) struct Runs {
    pub slope: f64,
    pub peak_mm: f64,
}

impl Runs {
    pub fn valid(self) -> bool {
        self.slope.is_finite() && self.slope.abs() <= 0.001 && (0.0..=LIMIT).contains(&self.peak_mm)
    }
}

// TU762. Consecutive samples share the same change per mm. Intersect
// their permitted offset intervals. Begin a new run only if the next
// sample would make the common interval empty.
fn group(
    x: &[Knot],
    slope: f64,
    limit: usize,
    tolerance: f64,
    knots: &mut Vec<Knot>,
    transverse: Option<&[f64]>,
) -> bool {
    let total = x[x.len() - 1].at_mm;
    let samples = &x[1..x.len() - 1];
    knots.clear();
    let mut n = 0;
    while n < samples.len() {
        if knots.len() == limit {
            return false;
        }
        let first = samples[n].at_mm;
        let (mut lo, mut hi) = (-LIMIT, LIMIT);
        let start = n;
        while let Some(p) = samples.get(n) {
            let delta = slope * (p.at_mm - first);
            let eps = if p.at_mm.min(total - p.at_mm) <= 0.2 * total + EPS { tolerance * 0.05 } else { tolerance };
            let low = lo.max((p.shift_mm - eps).max(-LIMIT) - delta);
            let high = hi.min((p.shift_mm + eps).min(LIMIT) - delta);
            if low > high {
                break;
            }
            lo = low;
            hi = high;
            n += 1;
        }
        if start == n {
            return false;
        }
        // TU764. Near entry and closure, preserve the first measured
        // distance across the head plane within this same minimax band.
        let target = transverse
            .filter(|_| first.min(total - first) <= 0.2 * total + EPS)
            .map_or(0.5 * (lo + hi), |v| v[start + 1]);
        knots.push(Knot { at_mm: first, shift_mm: target.clamp(lo, hi) });
    }
    true
}

// TU763. Charge the common slope against the same storage budget
// as a knot. Choose it from measured differences on this feature.
pub(super) fn fit(x: &[Knot], mut out: Reading, transverse: &[f64]) -> Option<Reading> {
    let limit = MAX_KNOTS.min((out.intervals - 1) / 2).checked_sub(1 + usize::from(out.first_interval_mm.is_some()))?;
    let mut knots = Vec::with_capacity(limit);
    let mut best = RESIDUAL;
    let mut slope = None;
    for pair in x[1..x.len() - 1].windows(2) {
        let a = (pair[1].shift_mm - pair[0].shift_mm) / (pair[1].at_mm - pair[0].at_mm);
        if !a.is_finite() || a.abs() > 0.001 || !group(x, a, limit, best, &mut knots, None) {
            continue;
        }
        let (mut lo, mut hi) = (0., best);
        for _ in 0..12 {
            let mid = (lo + hi) / 2.;
            if group(x, a, limit, mid, &mut knots, None) { hi = mid } else { lo = mid }
        }
        if slope.is_none() || hi < best {
            best = hi;
            slope = Some(a);
            if best < GOAL * 0.01 {
                break;
            }
        }
    }
    let slope = slope?;
    if !group(x, slope, limit, best, &mut out.knots, Some(transverse)) {
        return None;
    }
    let mut runs = Runs { slope, peak_mm: 0. };
    out.runs = Some(runs);
    out.max_error_mm = 0.;
    let mut previous = 0.;
    for p in &x[1..x.len() - 1] {
        let d = out.shift(p.at_mm);
        if p.at_mm + d <= previous || p.at_mm + d >= out.length_mm || d.abs() > LIMIT {
            return None;
        }
        previous = p.at_mm + d;
        runs.peak_mm = runs.peak_mm.max(d.abs());
        out.max_error_mm = out.max_error_mm.max((d - p.shift_mm).abs());
    }
    out.runs = Some(runs);
    out.valid().then_some(out)
}
