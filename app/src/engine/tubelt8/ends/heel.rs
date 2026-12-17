//! TL245–247, TU205–207. Estimate the paired guides of a transverse
//! turn on a sharp outside heel. Parameterise both contacts together.
//! The drawing and the independent wall check stay analytical.
use super::super::spline::Guide;
use super::{CamPoint, V3, distance, lerp, point, tube};

const EPS: f64 = 1e-8;
const MIN_CHORD: f64 = 0.0508;

fn slope(q: &CamPoint) -> f64 {
    (q.n[1] * q.v[2] - q.n[2] * q.v[1]).abs() / (q.n[1] * q.v[1] + q.n[2] * q.v[2])
}

// Each knot holds tool slope, advance of the inside contact along
// the face and depth normal to that face. Both distances are in mm.
impl Guide {
    fn new(pivot: f64, ramp: bool, value: Vec<V3>) -> Option<Self> {
        let n = value.len();
        if n < 3 {
            return None;
        }
        let mut at = vec![0.];
        for ab in value.windows(2) {
            let (a, b) = (ab[0], ab[1]);
            let dx = pivot * (b[0] - a[0]);
            if dx.abs() < EPS {
                return None;
            }
            let u = (b[1] - a[1]) / dx;
            let h = u.hypot((b[2] - a[2]) / dx);
            // TU206. Empirical weighting of exterior and interior
            // chords. Restrict it to the observed regime of root turns.
            if !(0.03..=0.30).contains(&h) || !(0.0..=h).contains(&u) {
                return None;
            }
            let weight = if ramp {
                (1. + 0.913 * h * h).sqrt()
            } else {
                // TU399. Keep the change in normal depth separate
                // from tangential travel. Both reverse with dx.
                let v = (b[2] - a[2]) / dx;
                let outer = 1. + 3.934_918_597_203 * h * h - 1.006_774_922_136 * h * u + 0.890_229_044_905 * u
                    - 0.896_897_788_129 * h;
                let inner = 1.
                    + 0.566_157_327_278 * h
                    + 0.376_346_863_475 * u
                    + 0.108_398_268_961 * v
                    + 0.001_177_072_932 * h * h;
                outer / inner
            };
            at.push(at.last()? + weight * dx.abs());
        }
        Self::fit(at, value)
    }

    fn phases(&self, start: f64, end: f64) -> Vec<f64> {
        let mut out = Vec::new();
        let mut divide = |lo: f64, hi: f64, n: usize| {
            out.extend((1..n).map(|j| lo + (hi - lo) * j as f64 / n as f64));
        };
        let angle = (end - start).abs();
        if (angle - 45.).abs() < EPS {
            // TL246. A full incoming turn bunches samples toward the
            // flat. Keep the outgoing ten equal steps when the fastest
            // interval stays below the estimated angular limit.
            if start > end && self.sample(0.9)[0].atan().to_degrees() <= 5.6 {
                divide(0., 1., 10);
            } else {
                let first = if start < end { 6 } else { 5 };
                divide(0., 0.56, first);
                out.push(0.56);
                out.extend((1..10 - first).map(|j| 0.56 + 0.44 * j as f64 / (10 - first) as f64));
            }
        } else {
            divide(0., 1., (angle / 5. - 1e-10).ceil().max(1.) as usize);
        }
        out
    }
}

fn knots(start: f64, end: f64, ramp: bool, at: impl Fn(f64) -> Option<V3>) -> Option<Vec<V3>> {
    let first = at(start)?;
    let last = at(end)?;
    let mut guide = vec![first];
    let sweep = (end - start).abs();
    if ramp {
        let n = (sweep / 3.).ceil() as usize;
        for j in 1..n {
            guide.push(at(start + (end - start) * j as f64 / n as f64)?);
        }
    } else {
        let chord = |a: V3, b: V3| (a[1] - b[1]).hypot(a[2] - b[2]);
        let slots = (sweep / 2. - 1e-10).ceil() as usize;
        let capacity = (chord(first, last) / MIN_CHORD).floor().max(1.);
        let skip = (slots as f64 / capacity).round().max(1.) as usize;
        let mut used = 0;
        // TU205. Work in travel order on a two-degree grid anchored
        // at the destination. Leave room on the inside for both ends.
        for j in 1..slots {
            if j - used < skip {
                continue;
            }
            let angle = end + (start - end).signum() * 2. * (slots - j) as f64;
            let q = at(angle)?;
            if chord(q, *guide.last()?) >= MIN_CHORD && chord(q, last) >= MIN_CHORD {
                guide.push(q);
                used = j;
            }
        }
    }
    guide.push(last);
    Some(guide)
}

/// Return the estimated turn only when it stays on the drawn edge,
/// travels monotonically and agrees with the independent inside ray.
pub(super) fn turn(s: &tube::Section, original: &[CamPoint], shoulder: bool) -> Option<Vec<Vec<CamPoint>>> {
    let (a, b) = (original.first()?, original.last()?);
    let (ta, tb) = (slope(a), slope(b));
    let pivot = s.wall * 1.5;
    let along = (a.p[1] - b.p[1]).hypot(a.p[2] - b.p[2]);
    let axial = (a.p[0] - b.p[0]).abs();
    let ramp = axial > EPS;
    if !s.sharp_heel_guide()
        || !ta.is_finite()
        || !tb.is_finite()
        || ta.min(tb) < 0.
        || ta.max(tb) > 1. + EPS
        || along < EPS
        || (pivot * (tb - ta).abs() - along).abs() > EPS
        || ramp && (!shoulder || (axial - along).abs() > EPS)
        || original.iter().any(|q| q.v[0].abs() > EPS || distance(q.n, a.n) > EPS)
    {
        return None;
    }
    let signed_span = along.copysign(tb - ta);
    let dir: V3 = [0., (b.p[1] - a.p[1]) / signed_span, (b.p[2] - a.p[2]) / signed_span];
    let at = |t: f64| lerp(a.p, b.p, (t - ta) / (tb - ta));
    let aim = |t: f64| std::array::from_fn(|k| (a.n[k] + dir[k] * t) / t.hypot(1.));
    if original.iter().any(|q| distance(aim(slope(q)), q.v) > EPS || distance(at(slope(q)), q.p) > EPS) {
        return None;
    }
    let inside = s.inside();
    let contact = |t: f64| {
        if t == ta {
            return Some(a.clone());
        }
        if t == tb {
            return Some(b.clone());
        }
        let (p, v) = (at(t), aim(t));
        Some(point(p, v, a.n, inside.travel(p, v)?.through_mm, a.radius))
    };
    let (mut lo, mut hi) = (ta, tb);
    // TU207. At a coped shoulder finish the small transition to
    // the matching bearing on the pivot circle before sampling.
    if shoulder && !ramp && ta.max(tb) > 1. - EPS && ta.min(tb) > EPS {
        let u = ta.min(tb);
        if u >= std::f64::consts::FRAC_1_SQRT_2 {
            return None;
        }
        let split = u / (1. - u * u).sqrt();
        if (split - u) * pivot > 1e-6 {
            if ta < tb {
                lo = split;
            } else {
                hi = split;
            }
        }
    }
    let start = lo.atan().to_degrees();
    let end = hi.atan().to_degrees();
    let guide = Guide::new(
        pivot,
        ramp,
        knots(start, end, ramp, |angle| {
            let t = angle.to_radians().tan();
            let depth = contact(t)?.wall / t.hypot(1.);
            Some([t, (pivot - depth) * t, depth])
        })?,
    )?;
    let mut pieces = Vec::new();
    if ta != lo {
        pieces.push(vec![a.clone(), contact(lo)?]);
    }
    let mut samples = vec![contact(lo)?];
    let mut prev = lo;
    for phase in guide.phases(start, end) {
        let [t, inner, depth] = guide.sample(phase);
        if !t.is_finite() || (t - prev) * (hi - t) <= 0. || depth <= 0. {
            return None;
        }
        let tool = (pivot * t - inner) / depth;
        let (p, v) = (at(t), aim(tool));
        let wall = depth * tool.hypot(1.);
        let exact = inside.travel(p, v)?.through_mm;
        if !wall.is_finite() || (wall - exact).abs() > 0.0002 || (tool.atan() - t.atan()).to_degrees().abs() > 0.03 {
            return None;
        }
        samples.push(point(p, v, a.n, wall, a.radius));
        prev = t;
    }
    samples.push(contact(hi)?);
    pieces.push(samples);
    if hi != tb {
        pieces.push(vec![contact(hi)?, b.clone()]);
    }
    let pairs = pieces.iter().flat_map(|face| face.windows(2));
    for pair in pairs {
        let change = slope(&pair[1]).atan() - slope(&pair[0]).atan();
        if change * (tb - ta) <= 0.
            || change.to_degrees().abs() > 6. + EPS
            || distance(pair[0].p, pair[1].p) > 10. + EPS
        {
            return None;
        }
    }
    Some(pieces)
}
