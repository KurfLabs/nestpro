//! TL416–417, TU631–639. Measure spacing as a bounded variation in
//! outside distance. A reading redistributes interior samples or keeps
//! a short measured first interval on an existing projected circle.
//! There is no independent point path.
use super::{bore::Circle, guides::Guides};
use crate::engine::{
    bpf::digest,
    tube::{ClosingSpans, Feature, Kind, On, Section, Shape, V3, entry::Edge, surface::Span},
    tubecam::CamFace,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

mod runs;

const LIMIT: f64 = 0.00005;
const GOAL: f64 = 0.000001;
const RESIDUAL: f64 = 0.000002;
const MAX_KNOTS: usize = 32;
const MAX_POINTS: usize = 128;
const EPS: f64 = 1e-8;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Knot {
    at_mm: f64,
    shift_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    basis: String,
    pub length_mm: f64,
    pub intervals: usize,
    pub max_error_mm: f64,
    knots: Vec<Knot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    runs: Option<runs::Runs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_interval_mm: Option<f64>,
}

fn basis(s: &Section, f: &Feature, spans: &ClosingSpans, data: &Reading) -> Option<String> {
    let (Shape::Round, On::Projected(_), Kind::Hole { diameter }) = (s.shape, f.on, &f.kind) else {
        return None;
    };
    // Axial translation and rotation do not change the spacing.
    let parameters = (
        s.width,
        s.wall,
        diameter,
        f.across,
        f.entry_angle,
        spans.join_along,
        spans.arc_joins_deg,
        spans.begin_mm,
        spans.intermediate_mm,
        spans.last_mm,
    );
    let dims = (parameters, data.length_mm, data.intervals, data.max_error_mm, &data.knots);
    // Retain the identity of the earlier linear reading when reopening jobs.
    let bytes = if data.first_interval_mm.is_some() || data.runs.is_some() {
        serde_json::to_vec(&(dims, data.runs, data.first_interval_mm))
    } else {
        serde_json::to_vec(&dims)
    };
    Some(digest(&bytes.ok()?))
}

fn interpolate(a: Knot, b: Knot, u: f64) -> f64 {
    a.shift_mm + (b.shift_mm - a.shift_mm) * ((u - a.at_mm) / (b.at_mm - a.at_mm))
}

// TU632. Add the largest outstanding spacing error first. The same
// rule applies on every angle and size, independent of the post.
fn fit(v: &[Knot]) -> Option<Reading> {
    let intervals = v.len().checked_sub(1)?;
    if !(8..=MAX_POINTS).contains(&intervals)
        || v.iter().any(|k| !k.shift_mm.is_finite() || k.shift_mm.abs() > LIMIT)
        || v.windows(2).any(|w| w[1].at_mm <= w[0].at_mm)
    {
        return None;
    }
    let mut keep = vec![0, intervals];
    let limit = ((intervals - 1) / 2).min(MAX_KNOTS);
    let max_error_mm = loop {
        let mut error = 0.;
        let mut next = 0;
        for pair in keep.windows(2) {
            let (lo, hi) = (pair[0], pair[1]);
            for i in lo + 1..hi {
                let e = (v[i].shift_mm - interpolate(v[lo], v[hi], v[i].at_mm)).abs();
                if e > error {
                    next = i;
                    error = e;
                }
            }
        }
        if error <= GOAL || keep.len() >= limit + 2 {
            break error;
        }
        keep.insert(keep.partition_point(|&i| i < next), next);
    };
    if keep.len() == 2 {
        return None;
    }
    Some(Reading {
        basis: String::new(),
        length_mm: v[intervals].at_mm,
        intervals,
        max_error_mm,
        runs: None,
        first_interval_mm: None,
        knots: keep[1..keep.len() - 1].iter().map(|&i| v[i]).collect(),
    })
}

impl Reading {
    pub fn knot_count(&self) -> usize {
        self.knots.len() + usize::from(self.runs.is_some()) + usize::from(self.first_interval_mm.is_some())
    }
    pub fn pitch_change(&self) -> Option<f64> {
        self.runs.map(|q| q.slope)
    }
    pub fn max_shift_mm(&self) -> f64 {
        self.knots.iter().map(|x| x.shift_mm.abs()).fold(self.runs.map_or(0., |r| r.peak_mm), f64::max)
    }
    fn begin(&self) -> Knot {
        Knot { at_mm: 0., shift_mm: 0. }
    }
    fn end(&self) -> Knot {
        Knot { at_mm: self.length_mm, shift_mm: 0. }
    }
    fn valid(&self) -> bool {
        let mut prev = self.begin();
        if !(8..=MAX_POINTS).contains(&self.intervals)
            || self.knots.is_empty()
            || self.knot_count() > MAX_KNOTS
            || self.knot_count() > (self.intervals - 1) / 2
            || self.runs.is_some_and(|r| !r.valid())
            || self.first_interval_mm.is_some_and(|v| !(1e-7..=1e-5).contains(&v))
            || !self.length_mm.is_finite()
            || !(0.0..=RESIDUAL).contains(&self.max_error_mm)
        {
            return false;
        }
        for k in self.knots.iter().copied().chain([self.end()]) {
            if !k.at_mm.is_finite()
                || !k.shift_mm.is_finite()
                || k.shift_mm.abs() > LIMIT
                || k.at_mm <= prev.at_mm
                || k.at_mm + k.shift_mm <= prev.at_mm + prev.shift_mm
            {
                return false;
            }
            prev = k;
        }
        true
    }
    pub(in crate::engine) fn check(&self, f: &Feature, s: &Section, spans: &ClosingSpans) -> Result<(), String> {
        if !self.valid() || basis(s, f, spans, self).as_deref() != Some(self.basis.as_str()) {
            Err("The measured arc spacing no longer matches this projected hole. Use clear_arc_spacing=true or clear the spacing in Part 3D.".into())
        } else {
            Ok(())
        }
    }
    fn shift(&self, u: f64) -> f64 {
        if let Some(r) = self.runs {
            if u <= 0. || u >= self.length_mm {
                return 0.;
            }
            let i = self.knots.partition_point(|x| x.at_mm <= u);
            let Some(k) = self.knots.get(i.saturating_sub(1)) else { return 0. };
            return k.shift_mm + (u - k.at_mm) * r.slope;
        }
        let i = self.knots.partition_point(|x| x.at_mm < u);
        let a = if i == 0 { self.begin() } else { self.knots[i - 1] };
        let b = self.knots.get(i).copied().unwrap_or_else(|| self.end());
        interpolate(a, b, u)
    }
    pub(super) fn redistribute(
        &self,
        origin: f64,
        span: f64,
        lo: f64,
        hi: f64,
        stops: &mut Vec<f64>,
    ) -> Result<(), String> {
        let mut prev = lo;
        let interior = stops.len().saturating_sub(1);
        for u in &mut stops[..interior] {
            let delta = self.shift(origin + *u * span);
            let value = *u + delta / span;
            if !(delta.abs() <= LIMIT && prev < value && value < hi) {
                return Err("Arc spacing would cross a join. Clear the measured spacing on this hole.".into());
            }
            *u = value;
            prev = value;
        }
        if origin == 0.
            && lo == 0.
            && let Some(first) = self.first_interval_mm
        {
            let at = first / span;
            if !stops.first().is_some_and(|&end| at > 0. && at < end * 0.001) {
                return Err("The measured entry interval no longer fits. Clear the arc spacing on this hole.".into());
            }
            stops.insert(0, at);
        }
        Ok(())
    }
}

// TU737. When the quick fit uses most of its allowance, select
// the smallest possible peak interpolation error for a common
// count of control stations. Protect the first chords of a run
// and its approach to the repeat. There is no program input.
fn precise(v: &[Knot], starts: &[usize], mut base: Reading) -> Reading {
    let n = v.len();
    let limit = ((n - 2) / 2).min(MAX_KNOTS);
    if base.knots.len() <= limit / 2 && base.max_error_mm <= GOAL {
        return base;
    }
    let last = v[n - 1].at_mm;
    let mut must = vec![false; n];
    for (i, k) in v.iter().enumerate().skip(1).take(n - 2) {
        must[i] = k.at_mm.min(last - k.at_mm) <= 2. + EPS || starts.iter().any(|&start| i >= start && i < start + 2);
    }
    if must.iter().filter(|&&m| m).count() > limit {
        return base;
    }
    let mut cost = vec![f64::INFINITY; n * n];
    for lo in 0..n - 1 {
        for hi in lo + 1..n {
            let error = v[lo + 1..hi]
                .iter()
                .map(|q| (q.shift_mm - interpolate(v[lo], v[hi], q.at_mm)).abs())
                .fold(0., f64::max);
            cost[hi * n + lo] = error;
            if must[hi] {
                break;
            }
        }
    }
    let mut rows = vec![0usize; (limit + 2) * n];
    let mut best = vec![f64::INFINITY; n];
    best[0] = 0.;
    for count in 1..=limit + 1 {
        let mut next = vec![f64::INFINITY; n];
        for hi in count..n {
            for lo in count - 1..hi {
                let err = best[lo].max(cost[hi * n + lo]);
                if err < next[hi] {
                    next[hi] = err;
                    rows[count * n + hi] = lo;
                }
            }
        }
        best = next;
        if count > 1 && (best[n - 1] <= GOAL || count == limit + 1 && best[n - 1] <= RESIDUAL) {
            let mut at = n - 1;
            let mut knots = Vec::with_capacity(count - 1);
            for c in (2..=count).rev() {
                at = rows[c * n + at];
                knots.push(v[at]);
            }
            knots.reverse();
            base.knots = knots;
            base.max_error_mm = best[n - 1];
            break;
        }
    }
    base
}

// TU738. The last short run is measured from its end. Find the
// position along the nominal projected circle giving the same
// chord on the skin. The bore, wall and joins stay fixed.
fn from_end(s: &Section, f: &Feature, span: &Span, origin: f64, face: &CamFace, knots: &mut [Knot]) -> Option<()> {
    if face.points.len() != knots.len() + 2 {
        return None;
    }
    let pos = |u| crate::engine::tube::place(s, f, span.edge.sample(span.parameter(u))).0;
    let mut after = crate::engine::tube::place(s, f, f.entry_points(1.).ok()?.0).0;
    for (i, k) in knots.iter_mut().enumerate().rev() {
        let length = super::paths::distance(face.points[i + 1].p, face.points[i + 2].p);
        if !length.is_finite() || length <= 0. {
            return None;
        }
        let mut shift = k.shift_mm;
        for _ in 0..5 {
            let t = (k.at_mm - origin + shift) / span.length;
            if !(0. ..1.).contains(&t) {
                return None;
            }
            let delta = super::paths::distance(pos(t), after) - length;
            shift += delta;
            if delta.abs() < 1e-12 {
                break;
            }
        }
        if !shift.is_finite() || (shift - k.shift_mm).abs() > RESIDUAL || shift.abs() > LIMIT {
            return None;
        }
        after = pos((k.at_mm - origin + shift) / span.length);
        k.shift_mm = shift;
    }
    Some(())
}

/// TU633–636. Match the geometry to the drawing's own grid. Measure
/// variation only inside a face. Every join is checked independently.
pub(in crate::engine) fn recover(
    s: &Section,
    f: &Feature,
    edges: &[Span],
    cuts: &[&CamFace],
    length: f64,
) -> Option<Arc<Reading>> {
    let (On::Projected(angle), Kind::Hole { diameter }) = (f.on, &f.kind) else {
        return None;
    };
    let spans = f.finish.as_ref()?;
    let outer = s.width * 0.5;
    let small = Guides::small(f, Some(outer), edges);
    let mut max_shift = 0.0_f64;
    let grid = Circle::new(f, Some(outer), s.wall, edges).ok()??;
    let perimeter = edges.iter().map(|e| e.length).sum::<f64>();
    let (sn, c) = angle.to_radians().sin_cos();
    let measured = |p: V3| {
        if !p.into_iter().all(f64::is_finite) {
            return None;
        }
        let u = p[1] * c + p[2] * sn - f.across;
        let v = length - p[0] - f.along;
        if (u.hypot(v) - diameter * 0.5).abs() > 1e-6
            || (p[1].hypot(p[2]) - outer).abs() > 1e-6
            || -sn * p[1] + c * p[2] <= 0.
        {
            return None;
        }
        Some([v, u])
    };
    let mut cuts = cuts.iter();
    let mut station = 0.;
    let mut samples = vec![Knot { at_mm: 0., shift_mm: 0. }];
    let mut starts = Vec::new();
    let mut transverse = vec![0.];
    let mut end_bearings = Vec::new();
    let mut entry_interval = None;
    for span in edges {
        let Edge::Arc { from, sweep, .. } = span.edge else {
            return None;
        };
        let end = station + span.length;
        let mut lo = 0.;
        for boundary in spans.stations().map(|d| perimeter - d).chain([end]) {
            if boundary <= station + EPS || boundary > end + EPS {
                continue;
            }
            let hi = ((boundary - station) / span.length).min(1.);
            if hi <= lo + 1e-10 {
                continue;
            }
            let face = cuts.next()?;
            let begin = samples.len();
            starts.push(begin);
            let stops = grid.stops(span, station, lo, hi).ok()?;
            // TL462. A near-axial start can have one additional,
            // very short interval before the normal projection grid.
            let extra = station == 0. && lo == 0. && face.points.len() == stops.len() + 2;
            if extra && let [a, b, ..] = face.points.as_slice() {
                let axis = [0., -sn, c];
                if b.laser != 0
                    || [a, b].iter().any(|q| {
                        let n = [0., q.p[1] / outer, q.p[2] / outer];
                        !(super::paths::distance(q.v, axis) <= 1e-6 && super::paths::distance(q.n, n) <= 1e-6)
                    })
                {
                    return None;
                }
                let ([x, y], [u, v]) = (measured(a.p)?, measured(b.p)?);
                let angle = (x * v - y * u).atan2(x * u + y * v);
                let at = super::paths::distance(a.p, b.p);
                if x <= 0.
                    || y.abs() > diameter * 0.5e-6
                    || angle * sweep <= 0.
                    || !(1e-7..=1e-5).contains(&at)
                    || at >= span.length * stops.first()? * 0.001
                    || (span.distance(angle / sweep) - at).abs() > 1e-8
                {
                    return None;
                }
                entry_interval = Some(at);
            }
            if face.points.len() != stops.len() + 1 + usize::from(extra) || samples.len() + stops.len() > MAX_POINTS + 1
            {
                return None;
            }
            let mut comparison = stops.clone();
            if let Some(g) = &small {
                g.apply(station == 0., lo, hi, &mut comparison);
            }
            let contacts = face.points.iter().enumerate().filter_map(|(i, q)| (!extra || i != 1).then_some(q));
            for ((q, u), plain) in
                contacts.zip(std::iter::once(lo).chain(stops)).zip(std::iter::once(lo).chain(comparison))
            {
                let [x, y] = measured(q.p)?;
                let t = span.parameter(u);
                let [a, b] = span.edge.sample(t);
                let delta = (a * y - b * x).atan2(a * x + b * y) / sweep;
                if u == lo || u == hi {
                    if (a - x).hypot(b - y) > 0.00001 {
                        return None;
                    }
                } else {
                    let actual = t + delta;
                    if !(0.0..1.0).contains(&actual) {
                        return None;
                    }
                    max_shift = max_shift.max((span.distance(actual) - span.length * plain).abs());
                    // TU764. A bearing and a transverse chord can disagree
                    // slightly on a sampled guide. Invert the crosswise
                    // measurement on this quadrant only, away from tangency.
                    let approx = span.distance(actual) - span.length * u;
                    let (sa, ca) = (from + sweep * actual).sin_cos();
                    let across = y / (diameter * 0.5);
                    let mut target = approx;
                    if ca.abs() > 0.1 && across.abs() < 1. {
                        let delta = (across.asin() - sa.asin()) * ca.signum() / sweep;
                        if (0.0..1.0).contains(&(actual + delta)) {
                            let candidate = span.distance(actual + delta) - span.length * u;
                            if (candidate - approx).abs() <= 1e-7 {
                                target = candidate;
                            }
                        }
                    }
                    transverse.push(target);
                    samples.push(Knot {
                        at_mm: station + span.length * u,
                        shift_mm: span.distance(actual) - span.length * u,
                    });
                }
            }
            if (end - perimeter).abs() < EPS && hi >= 1. - EPS && (hi - lo) * span.length <= 2. + EPS {
                end_bearings.extend_from_slice(&samples[begin..]);
                from_end(s, f, span, station, face, &mut samples[begin..])?;
            }
            lo = hi;
        }
        station = end;
    }
    if cuts.next().is_some() || (small.is_some() && max_shift < GOAL && entry_interval.is_none()) {
        return None;
    }
    samples.push(Knot { at_mm: perimeter, shift_mm: 0. });
    let mut data = precise(&samples, &starts, fit(&samples)?);
    data.first_interval_mm = entry_interval;
    data.intervals += usize::from(entry_interval.is_some());
    if data.max_error_mm > RESIDUAL || data.knot_count() > MAX_KNOTS.min((data.intervals - 1) / 2) {
        data = runs::fit(&samples, data, &transverse)?;
    }

    // TU739. Report the error against both the chord targets and
    // the original angular measurements.
    for q in end_bearings {
        data.max_error_mm = data.max_error_mm.max((q.shift_mm - data.shift(q.at_mm)).abs());
    }
    if !data.valid() {
        return None;
    }
    data.basis = basis(s, f, spans, &data)?;
    Some(Arc::new(data))
}
#[cfg(test)]
fn example_faces(s: &Section, f: &Feature) -> Vec<CamFace> {
    measured_faces(s, f, false)
}

#[cfg(test)]
fn measured_faces(s: &Section, f: &Feature, repeated: bool) -> Vec<CamFace> {
    use crate::engine::{
        tube,
        tubecam::{CamPoint, face},
    };
    let outer = s.width * 0.5;
    let edges = Span::outline(f, Some(outer)).unwrap();
    let grid = Circle::new(f, Some(outer), s.wall, &edges).unwrap().unwrap();
    let perimeter = edges.iter().map(|e| e.length).sum::<f64>();
    let mut origin = 0.;
    let mut faces = vec![];
    let On::Projected(a) = f.on else { unreachable!() };
    let (sn, c) = a.to_radians().sin_cos();
    let mut count = 0;
    let mut start = 0.;
    for span in &edges {
        let mut lo = 0.;
        let end = origin + span.length;
        for stop in f.finish.as_ref().unwrap().stations().map(|d| perimeter - d).chain([end]) {
            if stop <= origin + EPS || stop > end + EPS {
                continue;
            }
            let hi = ((stop - origin) / span.length).min(1.);
            if hi <= lo + 1e-10 {
                continue;
            }
            let sampled = grid.stops(span, origin, lo, hi).unwrap();
            let extra = (repeated && lo == 0. && origin == 0.).then_some(4e-6 / span.length);
            let points = std::iter::once(lo)
                .chain(extra)
                .chain(sampled)
                .map(|u| {
                    let d = origin + span.length * u;
                    let shift = if u == lo || u == hi || Some(u) == extra {
                        0.
                    } else if repeated {
                        if count % 3 == 0 {
                            start = d;
                        }
                        count += 1;
                        7e-6 - 22e-6 * (d - start)
                    } else {
                        0.000012 * (2. * std::f64::consts::TAU * d / perimeter).sin()
                    };
                    let t = span.parameter(u + shift / span.length);
                    let (mut p, n) = tube::place(s, f, span.edge.sample(t));
                    p[0] = 400. - p[0];
                    CamPoint { p, n, v: [0., -sn, c], ..Default::default() }
                })
                .collect::<Vec<_>>();
            faces.push(CamFace { kind: face::CUT, start: points[0].clone(), points, ..Default::default() });
            lo = hi;
        }
        origin = end;
    }
    faces
}

#[cfg(test)]
pub(crate) fn example(s: &Section, f: &Feature) -> Arc<Reading> {
    let faces = example_faces(s, f);
    let cuts: Vec<_> = faces.iter().collect();
    let edges = Span::outline(f, Some(s.width * 0.5)).unwrap();
    recover(s, f, &edges, &cuts, 400.).unwrap()
}

#[cfg(test)]
pub(crate) fn run_example(s: &Section, f: &Feature) -> Arc<Reading> {
    let edges = Span::outline(f, Some(s.width * 0.5)).unwrap();
    let faces = measured_faces(s, f, true);
    recover(s, f, &edges, &faces.iter().collect::<Vec<_>>(), 400.).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tube;

    fn profile() -> (Section, Feature) {
        let section = Section::new(Shape::Round, 40., None, 2., None).unwrap();
        let feature = Feature {
            along: 110.,
            across: 1.,
            kind: Kind::Hole { diameter: 12. },
            on: On::Projected(35.),
            entry_angle: Some(15.),
            lead: None,
            tabs: None,
            finish: Some(ClosingSpans::default()),
        };
        (section, feature)
    }

    #[test]
    fn short_runs_can_keep_one_measured_interval_without_moving_the_joins() {
        let (s, mut f) = profile();
        f.entry_angle = None;
        f.kind = Kind::Hole { diameter: 4. };
        f.across = 0.;
        let faces = measured_faces(&s, &f, true);
        let edges = Span::outline(&f, Some(s.width / 2.)).unwrap();
        let measure = |faces: &[CamFace]| recover(&s, &f, &edges, &faces.iter().collect::<Vec<_>>(), 400.);
        let spacing = measure(&faces).unwrap();
        assert!((spacing.pitch_change().unwrap() + 22e-6).abs() < 1e-9);
        assert!(spacing.max_error_mm <= RESIDUAL);
        assert!(spacing.knot_count() <= MAX_KNOTS && spacing.knot_count() * 2 < spacing.intervals);
        assert!((spacing.first_interval_mm.unwrap() - 4e-6).abs() < 1e-10);
        let mut stops = vec![0.1, 0.2, 0.35, 0.5];
        spacing.redistribute(0., edges[0].length, 0., 0.5, &mut stops).unwrap();
        assert_eq!(stops.len(), 5);
        assert!((stops[0] * edges[0].length - 4e-6).abs() < 1e-10);
        assert!(stops.windows(2).all(|v| v[0] < v[1]));
        assert_eq!(stops[4], 0.5);
        let mut more = vec![0.7, 1.];
        spacing.redistribute(0., edges[0].length, 0.5, 1., &mut more).unwrap();
        assert_eq!(more.len(), 2);
        assert_eq!(more[1], 1.);
        assert!(spacing.redistribute(0., 1., 0., 0.001, &mut vec![0.001]).is_err());
        for i in 0..6 {
            let mut edited = faces.clone();
            let first = &mut edited[0].points;
            match i {
                0 => first[1].laser = 1,
                1 => first[1].n[1] += 0.001,
                2 => first[1].v[0] = 0.002,
                3 => first[1] = first[0].clone(),
                4 => first[1] = first[2].clone(),
                _ => first.swap(0, 1),
            }
            assert!(measure(&edited).is_none(), "{i}");
        }
        for i in 0..4 {
            let mut data = (*spacing).clone();
            match i {
                0 => data.first_interval_mm = Some(0.000009),
                1 => data.first_interval_mm = None,
                2 => data.runs.as_mut().unwrap().slope += 1e-10,
                _ => data.runs.as_mut().unwrap().peak_mm = f64::NAN,
            }
            assert!(data.check(&f, &s, f.finish.as_ref().unwrap()).is_err());
        }
    }

    #[test]
    fn bounded_spacing_is_tied_to_the_drawing_not_its_placement() {
        let (s, mut f) = profile();
        let sample = example(&s, &f);
        assert!(sample.max_error_mm <= GOAL);
        assert!((2..=20).contains(&sample.knot_count()));
        assert!((0.000011..=0.0000121).contains(&sample.max_shift_mm()));
        f.finish.as_mut().unwrap().arc_spacing = Some(sample.clone());
        let raw = serde_json::to_vec(&f).unwrap();
        let mut f: Feature = serde_json::from_slice(&raw).unwrap();
        let check = |f: &Feature, s: &Section| f.finish.as_ref().unwrap().check(f, s);
        check(&f, &s).unwrap();
        f.along += 25.;
        f.on = On::Projected(181.);
        check(&f, &s).unwrap();
        for i in 0..8 {
            let mut test = f.clone();
            let mut s = s.clone();
            let b = test.finish.as_mut().unwrap();
            match i {
                0 => test.kind = Kind::Hole { diameter: 12.1 },
                1 => test.across += 0.1,
                2 => test.entry_angle = Some(16.),
                3 => b.last_mm = 1.05,
                4 => s.wall += 0.001,
                5 => b.join_along = true,
                6 => Arc::make_mut(b.arc_spacing.as_mut().unwrap()).knots[0].shift_mm += 1e-10,
                _ => Arc::make_mut(b.arc_spacing.as_mut().unwrap()).knots.reverse(),
            }
            assert!(check(&test, &s).is_err(), "{i}");
        }
        assert_eq!(sample.shift(0.), 0.);
        assert_eq!(sample.shift(sample.length_mm), 0.);
    }

    #[test]
    fn a_variable_pitch_keeps_adjacent_chords_within_the_same_storage_limit() {
        let mut v = (0..=72)
            .map(|i| {
                let x = i as f64;
                let curve = (x * 0.66).sin() * 3e-6 + (x * 0.34).cos() * 2e-6;
                Knot { at_mm: 0.4 * x, shift_mm: if i == 0 || i == 72 { 0. } else { curve } }
            })
            .collect::<Vec<_>>();
        let mut rough = fit(&v).unwrap();
        assert!(rough.knots.len() > MAX_KNOTS / 2);
        let runs = [1, 19, 38, 52, 64];
        let reading = precise(&v, &runs, rough.clone());
        assert!(reading.valid() && reading.knots.len() <= MAX_KNOTS);
        for (i, k) in v.iter().enumerate() {
            let e = (k.shift_mm - reading.shift(k.at_mm)).abs();
            if i <= 5 || i >= 67 || runs.iter().any(|&r| i == r || i == r + 1) {
                assert!(e < 1e-14, "{i}");
            }
            assert!(e <= reading.max_error_mm + 1e-14);
        }
        // An unsupported count must not expand the control budget.
        for k in &mut v {
            k.at_mm *= 0.01;
        }
        rough = fit(&v).unwrap();
        assert_eq!(precise(&v, &runs, rough.clone()), rough);
    }

    #[test]
    fn a_short_return_preserves_measured_chord_distance_from_closure() {
        let (s, f) = profile();
        let faces = example_faces(&s, &f);
        let spans = Span::outline(&f, Some(s.width * 0.5)).unwrap();
        let edge = spans.last().unwrap();
        let origin = spans[..spans.len() - 1].iter().map(|s| s.length).sum::<f64>();
        let face = faces.last().unwrap();
        let n = face.points.len() - 2;
        assert_ne!(n, 0);
        let mut controls = Vec::new();
        let mut stored = face.clone();
        for (j, q) in stored.points[1..=n].iter_mut().enumerate() {
            q.p[2] += 0.00000004;
            let mut lo = 0.;
            let mut hi = 1.;
            // Project back to the drawing bearing using only X
            // and the direction in the head plane.
            let On::Projected(a) = f.on else { unreachable!() };
            let (sn, c) = a.to_radians().sin_cos();
            let v = face.points[j + 1].p;
            let (x, y) = (400. - v[0] - f.along, v[1] * c + v[2] * sn - f.across);
            for _ in 0..50 {
                let t = 0.5 * (lo + hi);
                let [u, w] = edge.edge.sample(t);
                if u * y - w * x > 0. { lo = t } else { hi = t }
            }
            controls.push(Knot { at_mm: origin + edge.distance(0.5 * (lo + hi)), shift_mm: 0. });
        }
        from_end(&s, &f, edge, origin, &stored, &mut controls).unwrap();
        let mut after = tube::place(&s, &f, f.entry_points(1.).unwrap().0).0;
        for (i, k) in controls.iter().enumerate().rev() {
            let u = (k.at_mm + k.shift_mm - origin) / edge.length;
            let q = tube::place(&s, &f, edge.edge.sample(edge.parameter(u))).0;
            let d = crate::engine::tubelt8::paths::distance;
            assert!((d(after, q) - d(stored.points[i + 1].p, stored.points[i + 2].p)).abs() < 1e-9);
            after = q;
        }
        stored.points[1].p[0] += 0.01;
        assert!(from_end(&s, &f, edge, origin, &stored, &mut controls).is_none());
    }

    #[test]
    fn decline_wrong_counts_radii_and_sides_without_losing_the_opening() {
        let (s, f) = profile();
        let faces = example_faces(&s, &f);
        let spans = Span::outline(&f, Some(s.width / 2.)).unwrap();
        let read = |data: &[CamFace]| recover(&s, &f, &spans, &data.iter().collect::<Vec<_>>(), 400.);
        assert!(read(&faces).is_some());
        for i in 0..6 {
            let mut data = faces.clone();
            let value = &mut data[0].points[1];
            match i {
                0 => value.p[1] += 0.0001,
                1 => value.p[0] += 0.0001,
                2 => value.p[2] = f64::NAN,
                3 => {
                    data[0].points.remove(1);
                }
                4 => {
                    data.pop();
                }
                _ => data[0].points.swap(1, 2),
            }
            assert!(read(&data).is_none(), "{i}");
        }
        let mut stops = vec![0.1, 0.2, 0.3];
        let spacing = read(&faces).unwrap();
        spacing.redistribute(0., 10., 0., 0.3, &mut stops).unwrap();
        assert_ne!(stops[0], 0.1);
        assert_eq!(stops[2], 0.3);
        let mut short = vec![0.1, 0.1000000001];
        assert!(spacing.redistribute(0., 10., 0., short[1], &mut short).is_err());
        let sample = Knot { at_mm: 0., shift_mm: 0. };
        assert!(fit(&[sample; MAX_POINTS + 1]).is_none());
        assert!(fit(&[sample; MAX_POINTS + 2]).is_none());
        let mut plain = f;
        plain.finish = None;
        assert!(tube::ClosingSpans::supports(&plain));
    }
}
