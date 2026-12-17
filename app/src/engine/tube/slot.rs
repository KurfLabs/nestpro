//! TL389–390, TU546–550. A flat slot can group a little of each
//! straight side with the adjoining cap. Distances are on the same
//! nominal outline as the drawing. The entry is independent of the
//! four points where the cut changes from one group to the next.
use super::{Feature, Kind, On};
use std::f64::consts::{FRAC_PI_2, PI};
type P = [f64; 2];
const EPS: f64 = 1e-8;

pub struct Slot {
    dir: P,
    half: f64,
    pub radius: f64,
    pub run: f64,
    pub cap: f64,
    half_length: f64,
    fit: Option<Cap>,
}

impl Slot {
    pub fn new(f: &Feature, run: f64) -> Result<Self, String> {
        let (On::Face(_), Kind::Slot { length, width, angle }, None) = (f.on, &f.kind, &f.tabs) else {
            return Err(
                "Use cap_run on a continuous slot on a flat face. Set cap_run=0 to restore the ordinary joins.".into()
            );
        };
        let half = (length - width) * 0.5;
        let radius = width * 0.5;
        if !(radius > 0.
            && radius.is_finite()
            && half.is_finite()
            && angle.is_finite()
            && run.is_finite()
            && run >= 0.
            && (run == 0. || half - run >= 0.0005 - 1e-10))
        {
            return Err("Use a nonnegative cap run. Leave at least 0.001 mm of straight between the two runs on each side, or set cap_run=0.".into());
        }
        let (s, c) = angle.to_radians().sin_cos();
        let cap = PI * radius + 2. * run;
        Ok(Self { fit: None, dir: [c, s], half, radius, run, cap, half_length: cap + 2. * (half - run) })
    }
    pub fn length(&self) -> f64 {
        2. * self.half_length
    }

    pub fn local(&self, [x, y]: P) -> P {
        let [c, s] = self.dir;
        [c * x + s * y, -s * x + c * y]
    }

    // Counterclockwise around the slot. Start on the approach to
    // the positive cap. The other half is its image under a half turn.
    pub fn station(&self, p: P) -> f64 {
        let [x, y] = self.local(p);
        let s = if let Some(cap) = &self.fit
            && x.abs() > self.half - self.run
        {
            let i = usize::from(x < 0.);
            let t = cap.parameter([x.abs(), y * x.signum()], i);
            self.to_distance(i as f64 * self.half_length + t * self.cap)
        } else if x.abs() > self.half {
            let sign = x.signum();
            let phi = (sign * y).atan2(x.abs() - self.half) + FRAC_PI_2;
            (if x < 0. { self.half_length } else { 0. }) + self.run + self.radius * phi
        } else if y > 0. {
            self.cap + (self.half - self.run - x)
        } else {
            x - (self.half - self.run)
        };
        let s = s.rem_euclid(self.length());
        for join in [0., self.cap, self.half_length, self.half_length + self.cap, self.length()] {
            if (s - join).abs() < EPS {
                return if join == self.length() { 0. } else { join };
            }
        }
        s
    }
    pub fn at(&self, s: f64) -> P {
        let s = s.rem_euclid(self.length());
        let (t, sign) = if s < self.half_length { (s, 1.) } else { (s - self.half_length, -1.) };
        let (x, y) = if let Some(cap) = &self.fit
            && t < self.cap
        {
            let i = usize::from(sign < 0.);
            let [x, y] = cap.at((self.to_parameter(s) - self.half_length * i as f64) / self.cap, i);
            (x, y)
        } else if t < self.run {
            (self.half - self.run + t, -self.radius)
        } else if t > self.cap - self.run {
            (self.half + (self.cap - self.run - t), self.radius)
        } else {
            let (b, a) = ((t - self.run) / self.radius - FRAC_PI_2).sin_cos();
            (self.half + self.radius * a, self.radius * b)
        };
        let [c, s] = self.dir;
        [sign * (c * x - s * y), sign * (s * x + c * y)]
    }
    /// Start, end and (on caps) the original start of the full
    /// group, all measured forward from the chosen entry point.
    pub fn sections(&self, entry: f64) -> Vec<(f64, f64, Option<f64>)> {
        let mut out = Vec::with_capacity(5);
        for k in 0..4 {
            let a = k as f64 * self.half_length - entry;
            let b = a + self.cap;
            for (lo, hi, origin) in [(a, b, Some(a)), (b, a + self.half_length, None)] {
                let lo = lo.max(0.);
                let hi = hi.min(self.length());
                if hi - lo > EPS {
                    out.push((lo, hi, origin));
                }
            }
        }
        out
    }
}

// TL392–393, TU557–560. The two joins and the tip fix an ellipse
// apart from one dimension. Record the centre distance from the
// join and which side of each cap carries the last guide interval.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Reading {
    pub width_mm: f64,
    pub length_mm: f64,
    pub run_mm: f64,
    pub centre_from_join_mm: f64,
    pub reverse_grid: [bool; 2],
}

use crate::engine::tubelt8::spline::Guide;
struct Cap {
    centre: f64,
    guide: Guide,
    reverse: [bool; 2],
    total: f64,
    knots: Vec<(f64, f64)>,
    chord: f64,
}

impl Cap {
    fn new(slot: &Slot, reading: Reading) -> Option<Self> {
        let shift = reading.centre_from_join_mm;
        let rise = slot.run + slot.radius;
        let along = rise - shift;
        let beta = (shift / along).asin();
        let across = slot.radius / beta.cos();
        let centre = slot.half - slot.run + shift;
        // A nearly circular end with the joins just inside the
        // tangent positions. Other profiles need a separate model.
        if !(slot.run > 0.
            && slot.run <= 0.01 * slot.radius
            && slot.radius >= 0.01
            && shift > 0.
            && shift <= 0.01 * slot.radius
            && across.is_finite()
            && (along - across).abs() <= 0.002 * slot.radius)
        {
            return None;
        }
        let limit = FRAC_PI_2 + beta;
        let step = 2_f64.to_radians();
        let n = (2. * limit / step).round() as usize;
        let mut at = vec![0.];
        let mut points = Vec::<[f64; 3]>::with_capacity(n + 1);
        for i in 0..=n {
            let a = if i == n { limit } else { i as f64 * step - limit };
            let q = [centre + along * a.cos(), across * a.sin(), 0.];
            if let Some(p) = points.last() {
                at.push(at.last()? + (q[0] - p[0]).hypot(q[1] - p[1]));
            }
            points.push(q);
        }
        let chord = *at.last()?;
        let guide = Guide::fit(at.clone(), points)?;
        let mut cap = Self { centre, guide, reverse: reading.reverse_grid, chord, knots: vec![(0., 0.)], total: 0. };
        for pair in at.windows(2) {
            let (a, b) = (pair[0] / chord, pair[1] / chord);
            if !cap.bounded(a, b, slot.half, slot.radius, 0) {
                return None;
            }
            cap.total += cap.length_between(a, b);
            cap.knots.push((b, cap.total));
        }
        (cap.total > 0. && cap.total.is_finite()).then_some(cap)
    }
    fn point(&self, t: f64) -> P {
        let p = self.guide.sample(t);
        [p[0], p[1]]
    }
    // TU561. A cubic is contained in the hull of its four
    // Bezier control points. Bound the distance to the nominal
    // centre line above by convexity and below by a supporting
    // plane. Bisect until both bounds are tight enough.
    fn bounded(&self, a: f64, b: f64, half: f64, r: f64, depth: usize) -> bool {
        let c = (a + b) * 0.5;
        let [x, y] = self.point(c);
        let dx = x - x.clamp(-half, half);
        let d = dx.hypot(y);
        if !(d > 0. && (d - r).abs() <= 0.001) {
            return false;
        }
        let controls = |t: f64, sign: f64| {
            let p = self.point(t);
            let v = self.guide.tangent(t);
            let h = sign * (b - a) * self.chord / 3.;
            [p, [p[0] + h * v[0], p[1] + h * v[1]]]
        };
        if controls(a, 1.).into_iter().chain(controls(b, -1.)).all(|[u, v]| {
            (u - u.clamp(-half, half)).hypot(v) <= r + 0.001 && u * dx + v * y - half * dx.abs() >= (r - 0.001) * d
        }) {
            return true;
        }
        depth < 10 && self.bounded(a, c, half, r, depth + 1) && self.bounded(c, b, half, r, depth + 1)
    }
    // TU562. Integrate inside a single interval of the cubic.
    // The grid divides its chord parameter. Closing distances
    // remain millimetres of travel rather than chord fractions.
    fn length_between(&self, a: f64, b: f64) -> f64 {
        let h = (b - a) * 0.5;
        let m = (a + b) * 0.5;
        let speed = |t: f64| {
            let [x, y, _] = self.guide.tangent(t);
            x.hypot(y)
        };
        self.chord
            * h
            * [(0.3399810435848563, 0.6521451548625461), (0.8611363115940526, 0.3478548451374538)]
                .into_iter()
                .map(|(q, w)| w * (speed(m - h * q) + speed(m + h * q)))
                .sum::<f64>()
    }
    fn distance(&self, t: f64) -> f64 {
        let i = self.knots.partition_point(|&(a, _)| a < t).saturating_sub(1);
        let (a, d) = self.knots[i];
        d + self.length_between(a, t)
    }
    fn fraction(&self, s: f64) -> f64 {
        let i = self.knots.partition_point(|&(_, d)| d < s).saturating_sub(1).min(self.knots.len() - 2);
        let (a, d) = self.knots[i];
        let (b, e) = self.knots[i + 1];
        let mut t = a + (b - a) * (s - d) / (e - d);
        for _ in 0..2 {
            let [x, y, _] = self.guide.tangent(t);
            t -= (self.length_between(a, t) + d - s) / (self.chord * x.hypot(y));
        }
        t.clamp(a, b)
    }
    fn at(&self, t: f64, side: usize) -> P {
        if self.reverse[side] {
            let [x, y] = self.point(1. - t);
            [x, -y]
        } else {
            self.point(t)
        }
    }
    fn parameter(&self, [x, y]: P, side: usize) -> f64 {
        let (mut a, mut b) = (0., 1.);
        for _ in 0..40 {
            let mid = (a + b) * 0.5;
            let [u, v] = self.at(mid, side);
            if (u - self.centre) * y - v * (x - self.centre) > 0. { a = mid } else { b = mid }
        }
        (a + b) * 0.5
    }
}

impl Slot {
    pub fn read(f: &Feature, run: f64, reading: Option<Reading>) -> Result<Self, String> {
        let mut slot = Self::new(f, run)?;
        if let Some(reading) = reading {
            let Kind::Slot { width, length, .. } = f.kind else { unreachable!() };
            if width != reading.width_mm || length != reading.length_mm || reading.run_mm != run {
                return Err("The measured caps no longer fit. Restore the original slot size and run or clear the cap readings.".into());
            }
            let q = super::entry::outline(f)?.first().ok_or("Check the slot entry.")?.sample(0.);
            if slot.local(q)[0].abs() > slot.half - run + EPS {
                return Err("Keep the entry between the joins on a straight side or clear the cap readings.".into());
            }
            let cap=Cap::new(&slot,reading).ok_or("Check the measured slot profile. Its caps must stay within 0.001 mm of the outline. Clear the readings to use the nominal shape.")?;
            slot.cap = cap.total;
            slot.half_length = slot.cap + 2. * (slot.half - run);
            slot.fit = Some(cap);
        }
        Ok(slot)
    }

    // TU563. The section list, all public distances and the entry
    // are on the true length scale. Within a cap, its guide uses
    // normalized cumulative chord as the independent variable.
    pub fn to_parameter(&self, s: f64) -> f64 {
        self.convert(s, true)
    }
    pub fn to_distance(&self, s: f64) -> f64 {
        self.convert(s, false)
    }
    fn convert(&self, s: f64, to_parameter: bool) -> f64 {
        let Some(cap) = &self.fit else { return s };
        let section = (s / self.half_length).floor();
        let half = section.rem_euclid(2.) as usize;
        let start = section * self.half_length;
        let local = s - start;
        if local <= 0. || local >= self.cap {
            return s;
        }
        let flip = cap.reverse[half];
        let here = if flip { self.cap - local } else { local };
        let q = if to_parameter { self.cap * cap.fraction(here) } else { cap.distance(here / self.cap) };
        start + if flip { self.cap - q } else { q }
    }

    // TU564–565. Fit the same ellipse in all four quadrants. A
    // guide with the final interval at either end must explain every
    // witness on that cap. Reject ambiguous or incomplete evidence.
    pub fn measure(&self, size: f64, points: impl Iterator<Item = P> + Clone) -> Option<Reading> {
        if self.run <= 0. || self.run > self.radius * 0.01 {
            return None;
        }
        let join = self.half - self.run;
        let rise = self.radius + self.run;
        let mut sides: [Vec<(f64, f64)>; 4] = Default::default();
        for p in points.clone() {
            let [x, y] = self.local(p);
            let u = (x.abs() - join) / rise;
            if (0.2..=0.8).contains(&u) {
                let k = ((y / self.radius).powi(2) - (1. - u)) / (u * (1. - u));
                let i = 2 * usize::from(x < 0.) + usize::from(y < 0.);
                sides[i].push((u, rise * (1. - 1. / k) * 0.5));
            }
        }
        let mut d = [0.; 4];
        for (row, value) in sides.iter_mut().zip(&mut d) {
            row.sort_by(|a, b| a.0.total_cmp(&b.0));
            row.dedup_by(|a, b| (a.0 - b.0).abs() < EPS);
            if row.len() < 3 {
                return None;
            }
            row.sort_by(|a, b| a.1.total_cmp(&b.1));
            *value = 0.5 * (row[row.len() / 2].1 + row[(row.len() - 1) / 2].1);
        }
        let centre_from_join_mm = d.iter().sum::<f64>() / 4.;
        if d.iter().any(|x| (*x - centre_from_join_mm).abs() > 1e-6) {
            return None;
        }
        let mut reading = Reading {
            width_mm: self.radius * 2.,
            length_mm: size,
            run_mm: self.run,
            centre_from_join_mm,
            reverse_grid: [false; 2],
        };
        let mut cap = Cap::new(self, reading)?;
        let mut error = [[0_f64; 2]; 2];
        for p in points {
            let [x, y] = self.local(p);
            if !x.is_finite() || !y.is_finite() {
                return None;
            }
            if x.abs() <= join + EPS {
                if (y.abs() - self.radius).abs() > 1e-6 {
                    return None;
                }
                continue;
            }
            let i = usize::from(x < 0.);
            let q = [x.abs(), y * x.signum()];
            for flip in 0..2 {
                if error[i][flip] > 0.000002 {
                    continue;
                }
                cap.reverse[i] = flip == 1;
                let a = cap.at(cap.parameter(q, i), i);
                let diff = (a[0] - q[0]).hypot(a[1] - q[1]);
                error[i][flip] = error[i][flip].max(diff);
            }
        }
        for (i, [forward, reverse]) in error.into_iter().enumerate() {
            if forward.min(reverse) > 0.000002 || forward.max(reverse) <= 0.000002 {
                return None;
            }
            reading.reverse_grid[i] = reverse < forward;
        }
        Some(reading)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tube::{ClosingSpans, Face};
    fn example(angle: f64) -> Feature {
        Feature {
            kind: Kind::Slot { length: 18., width: 8., angle },
            on: On::Face(Face::Top),
            along: 60.,
            across: 0.,
            entry_angle: Some((angle - 90.).rem_euclid(360.)),
            tabs: None,
            lead: None,
            finish: Some(ClosingSpans::example_slot()),
        }
    }
    fn close(a: P, b: P) {
        assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-8, "{a:?} {b:?}")
    }
    #[test]
    fn the_cap_guide_uses_the_ellipse_parameter_in_both_orders() {
        let f = example(0.);
        let b = f.finish.as_ref().unwrap();
        let q = Slot::read(&f, b.cap_run_mm, b.cap_reading).unwrap();
        // Independent natural-cubic interpolation of the demo ellipse.
        for (t, pt) in [
            (0.09, [6.106482657616, -3.843828526123]),
            (0.33, [8.440851776014, -2.039630464828]),
            (0.79, [7.446069870078, 3.164786678538]),
            (0.97, [5.365197182376, 3.983252517221]),
        ] {
            close(q.at(q.to_distance(q.cap * (1. - t))), [pt[0], -pt[1]]);
            close(q.at(q.to_distance(q.half_length + q.cap * t)), [-pt[0], -pt[1]]);
        }
    }
    #[test]
    fn the_four_joins_and_stations_survive_reentry_and_rotation() {
        for angle in [0., 27., 90., 148., 229., -9., 360.] {
            let f = example(angle);
            let b = f.finish.as_ref().unwrap();
            for reading in [None, b.cap_reading] {
                let q = Slot::read(&f, b.cap_run_mm, reading).unwrap();
                let p = q.length();
                let joins = b.cap_joins(&f).unwrap();
                for (k, (start, _, _)) in q.sections(0.).iter().copied().enumerate() {
                    close(q.at(start), joins[k]);
                }
                for i in 0..301 {
                    let s = i as f64 * p / 301.;
                    let point = q.at(s);
                    let at = q.station(point);
                    assert!((s - at).abs() < 1e-8, "{angle} {s} {at}");
                    for v in [s - p, s, s + p] {
                        let t = q.to_parameter(v);
                        let z = q.to_distance(t);
                        assert!((z - v).abs() < 1e-8, "{s} {z} {v}");
                        close(q.at(v), point);
                    }
                    let [x, y] = q.local(point);
                    let delta = (x.abs() - 5.).max(0.).hypot(y) - 4.;
                    assert!(delta.abs() <= if reading.is_some() { 0.001 } else { 1e-10 });
                    let sec = q.sections(s);
                    assert!((sec.iter().map(|(a, b, _)| b - a).sum::<f64>() - p).abs() < 1e-8);
                    assert!((4..=5).contains(&sec.len()));
                }
            }
        }
    }
    #[test]
    fn a_reading_needs_both_caps_and_agreement_at_the_other_contacts() {
        let mut f = example(90.);
        let b = f.finish.as_ref().unwrap();
        let q = Slot::read(&f, b.cap_run_mm, b.cap_reading).unwrap();
        let blank = Slot::new(&f, b.cap_run_mm).unwrap();
        let mut samples = vec![];
        for n in 0..2 {
            for k in 0..=32 {
                samples.push(q.at(q.to_distance(q.half_length * n as f64 + q.cap * k as f64 / 32.)));
            }
        }
        let read = blank.measure(18., samples.iter().copied()).unwrap();
        assert!((read.centre_from_join_mm - 0.0115).abs() < 0.000001);
        assert_eq!(read.reverse_grid, [true, false]);
        assert!(blank.measure(18., samples[..33].iter().copied()).is_none());
        assert!(blank.measure(18., std::iter::repeat_n(samples[3], 40)).is_none());
        samples[4][0] += 0.0001;
        assert!(blank.measure(18., samples.iter().copied()).is_none());
        for value in [f64::NAN, 0., 0.006, 0.07] {
            let bad = Reading { centre_from_join_mm: value, ..read };
            assert!(Slot::read(&f, b.cap_run_mm, Some(bad)).is_err());
        }
        f.entry_angle = Some(90.);
        assert!(Slot::read(&f, b.cap_run_mm, Some(read)).is_err());
        f.entry_angle = None;
        f.kind = Kind::Slot { width: 8., length: 19., angle: 90. };
        assert!(Slot::read(&f, b.cap_run_mm, Some(read)).is_err());
    }
}
