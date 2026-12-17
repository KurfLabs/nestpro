//! TU98–104. A developed end profile is an ordered path on the stock.
//! A station measures distance around the outside, a depth goes into
//! the part. Neither is a machine axis.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EndProfile {
    pub points: Vec<[f64; 2]>,
}

mod mesh;
#[cfg(test)]
mod tests;
mod rim;
use super::{CutPoint, EndCut, Face, Section, Shape, TubePart, dist, segments_meet};
pub(super) use mesh::{mesh, strips};
pub(in crate::engine) use rim::{at, sharp_fractions, station};
pub(super) use rim::{centre, stations};
type Point = [f64; 2];
pub const LIMIT: usize = 1024;
const EPS: f64 = 1e-7;

fn ordered(stations: &mut Vec<f64>) {
    stations.sort_by(f64::total_cmp);
    stations.dedup_by(|a, b| (*a - *b).abs() <= 1e-9);
}

fn length(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub(super) fn retraces([a, b, c]: [Point; 3]) -> bool {
    let u = [b[0] - a[0], b[1] - a[1]];
    let v = [c[0] - b[0], c[1] - b[1]];
    u[0] * v[0] + u[1] * v[1] < 0. && (u[0] * v[1] - u[1] * v[0]).abs() <= 1e-10 * length(a, b) * length(b, c)
}

impl EndProfile {
    /// TU98. Enter millimetres measured from Top toward Side. The
    /// seam is explicit, including the final matching depth.
    pub fn parse(s: &Section, path: &str) -> Result<EndCut, String> {
        let mut points = Vec::new();
        for pair in path.split_whitespace() {
            if points.len() >= LIMIT {
                return Err(format!("Limit the end profile to {LIMIT} points."));
            }
            let (a, b) =
                pair.split_once(',').ok_or("Give distances and setbacks in pairs, for example 0,0 25,8 end,0.")?;
            let number = |v: &str| v.parse::<f64>().map_err(|_| "Use numbers in each distance,setback pair.");
            let u = if a.eq_ignore_ascii_case("end") { s.perimeter() } else { number(a)? };
            points.push([u, number(b)?]);
        }
        Self::end(s, points)
    }

    pub fn end(s: &Section, points: Vec<Point>) -> Result<EndCut, String> {
        let p = Self { points };
        p.check(s)?;
        Ok(EndCut { profile: Some(p.into()), ..Default::default() })
    }

    /// TU99. Ordered, single lap with an identifiable long point.
    /// Returns within a face are allowed. An edge may be crossed once.
    fn check(&self, s: &Section) -> Result<(), String> {
        if s.shape.is_open() {
            return Err("Use an end profile on closed tube. For an angle or channel use a leg cope.".into());
        }
        let r = s.corner_radius();
        if s.shape != Shape::Round && (s.width.min(s.height) <= 3. * s.wall || (r > 0. && r < 1.5 * s.wall)) {
            return Err("For this profile use a sharp box or an outside bend of at least 1.5 walls, with room for the tool to turn.".into());
        }
        let pts = &self.points;
        if !(3..=LIMIT).contains(&pts.len()) {
            return Err(format!("Use 3 to {LIMIT} points in the end profile, including both sides of the seam."));
        }
        let turn = s.perimeter();
        let [u0, d0] = pts[0];
        let [u1, d1] = pts[pts.len() - 1];
        if u0.abs() > EPS || (u1 - turn).abs() > EPS || (d1 - d0).abs() > EPS {
            return Err(format!(
                "Start at 0 and finish at end ({} mm) with the same setback as the first point.",
                super::fmt(turn)
            ));
        }
        let mut low = f64::INFINITY;
        let mut high = 0_f64;
        for (i, &[u, d]) in pts.iter().enumerate() {
            if !u.is_finite() || !d.is_finite() || !(0. ..=100000.).contains(&d) || u < -EPS || u > turn + EPS {
                return Err(format!("Point {} needs a position on this turn and a non-negative setback in mm.", i + 1));
            }
            if i != 0 && i + 1 != pts.len() && (u < EPS || turn - u < EPS) {
                return Err(
                    "Keep intermediate points clear of the Top seam. Start and finish at the same depth.".into()
                );
            }
            low = low.min(d);
            high = high.max(d);
        }
        if low > EPS || high <= EPS {
            return Err("Give at least one zero setback at full length and one positive setback. Use Square for a straight end.".into());
        }
        let corners = rim::corners(s);
        let mut events = Vec::new();
        for (i, w) in pts.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            if length(a, b) < EPS || (i > 0 && retraces([pts[i - 1], a, b])) {
                return Err(format!(
                    "Point {} repeats or retraces the previous segment. Remove the duplicate or turn the return.",
                    i + 2
                ));
            }
            if (b[0] - a[0]).abs() > 1e-9 {
                events.extend([(a[0].min(b[0]), 1_i32), (a[0].max(b[0]), -1)]);
            }
            if b[0] < a[0] && corners.iter().any(|&k| b[0] < k + EPS && a[0] > k - EPS) {
                return Err(format!("Point {} turns back over a corner. Keep the entire return on one face.", i + 2));
            }
            for (j, q) in pts.windows(2).take(i.saturating_sub(1)).enumerate() {
                if a[0].max(b[0]) < q[0][0].min(q[1][0]) || a[0].min(b[0]) > q[0][0].max(q[1][0]) {
                    continue;
                }
                if segments_meet(a, b, q[0], q[1]) {
                    return Err(format!(
                        "End segments {} and {} cross or touch. Keep one continuous outline.",
                        j + 1,
                        i + 1
                    ));
                }
            }
        }
        // Limit the number of simultaneous folds, including with a
        // finely divided opposite end. End events precede starts.
        events.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut count = 0;
        for (_, step) in events {
            count += step;
            if count > 17 {
                return Err("Keep the profile to eight returns at any one position around the stock.".into());
            }
        }
        Ok(())
    }

    /// TU104. Split the drawing at all changes of surface and
    /// direction. Both the drawing and the LT8 study follow these spans.
    pub(in crate::engine) fn developed(&self, s: &Section, right: bool) -> Vec<Point> {
        let mut path = self.split(&rim::end_stations(s, Some((self, right))));
        if !right {
            path.reverse()
        }
        path
    }

    pub(super) fn pivot_limits(s: &Section) -> Vec<f64> {
        let pivot = 1.5 * s.wall;
        rim::corners(s).into_iter().flat_map(|u| [u - pivot, u, u + pivot]).collect()
    }

    /// TU214. Real transitions of the tool on square edges. Do not
    /// insert an extra division at every face centre.
    pub(in crate::engine) fn pivot_spans(&self, s: &Section, right: bool) -> Vec<Point> {
        let limits = Self::pivot_limits(s);
        // Treat a rounded station at the limit as the same contact.
        let mut precise = self.clone();
        let turn = s.perimeter();
        for q in &mut precise.points {
            if q[0] > 1e-6 && q[0] < turn - 1e-6 {
                let mut close = limits.iter().filter(|&&u| (q[0] - u).abs() < 1e-6);
                if let (Some(&u), None) = (close.next(), close.next()) {
                    q[0] = u;
                }
            }
        }
        let mut path = precise.split(&limits);
        if !right {
            path.reverse();
        }
        path
    }

    fn maximum_at(&self, u: f64) -> f64 {
        let mut d = 0_f64;
        for pair in self.points.windows(2) {
            let ([a, x], [b, y]) = (pair[0], pair[1]);
            if u < a.min(b) - EPS || u > a.max(b) + EPS {
                continue;
            }
            if (a - b).abs() < EPS {
                d = d.max(x).max(y)
            } else {
                d = d.max(x + (y - x) * ((u - a) / (b - a)).clamp(0., 1.))
            }
        }
        d
    }

    /// TU100. Insert every change of surface and pivot. Interpolate
    /// only inside the current developed segment, in travel order.
    pub(super) fn split(&self, stations: &[f64]) -> Vec<Point> {
        let mut out = Vec::with_capacity(self.points.len() + stations.len());
        for pair in self.points.windows(2) {
            let ([a, x], [b, y]) = (pair[0], pair[1]);
            out.push(pair[0]);
            if (a - b).abs() < EPS {
                continue;
            }
            let i = stations.partition_point(|&u| u <= a.min(b) + 1e-9);
            let j = stations.partition_point(|&u| u < a.max(b) - 1e-9);
            let at = |&u: &f64| [u, x + (y - x) * (u - a) / (b - a)];
            if i < j {
                if a < b {
                    out.extend(stations[i..j].iter().map(at));
                } else {
                    out.extend(stations[i..j].iter().rev().map(at));
                }
            }
        }
        if let Some(q) = self.points.last() {
            out.push(*q)
        }
        out
    }
}

impl EndCut {
    pub(super) fn check_profile(&self, s: &Section) -> Result<(), String> {
        let Some(p) = &self.profile else { return Ok(()) };
        if self.coped() || self.stepped() || self.top != 0. || self.side != 0. || self.bevel != 0. || self.radial {
            return Err(
                "A measured profile defines the whole end. Clear the profile before adding a mitre, bevel or step."
                    .into(),
            );
        }
        p.check(s)
    }
}

fn along(p: &TubePart, right: bool, d: f64) -> f64 {
    if right { p.length - d } else { d }
}

pub(super) fn x(p: &TubePart, right: bool, profile: &EndProfile, q: Point) -> f64 {
    along(p, right, profile.maximum_at(station(&p.section, q)))
}

pub(super) fn cut(p: &TubePart, right: bool, profile: &EndProfile) -> Vec<CutPoint> {
    let s = &p.section;
    let points = profile.developed(s, right);
    let mut out = Vec::new();
    for pair in points.windows(2) {
        let mid = 0.5 * (pair[0][0] + pair[1][0]);
        for &[u, d] in pair {
            let q = at(s, u, mid);
            let point =
                CutPoint { p: [along(p, right, d), q.outside[1], q.outside[2]], tool: q.tool, normal: q.normal };
            if out
                .last()
                .is_none_or(|old: &CutPoint| dist(point.p, old.p) > 1e-9 || dist(point.normal, old.normal) > 1e-9)
            {
                out.push(point);
            }
        }
    }
    out
}

/// TU101. Work with complete paths on the same development. A step
/// on the other end may have two depths at its opening or at the seam.
fn outline(p: &TubePart, right: bool) -> EndProfile {
    let s = &p.section;
    let end = &p.ends[usize::from(right)];
    if let Some(profile) = &end.profile {
        return (**profile).clone();
    }
    let turn = s.perimeter();
    if end.is_square() {
        return EndProfile { points: vec![[0., 0.], [turn, 0.]] };
    }
    let mut path = super::end_outline(p, right);
    if !right {
        path.reverse()
    }
    let mut points = Vec::new();
    let mut prev = 0.;
    for point in path {
        let [x, y, z] = point.p;
        let mut u = station(s, [y, z]);
        if u > turn - EPS && prev < turn / 2. {
            u = 0.
        }
        if u < EPS && prev > turn / 2. {
            u = turn
        }
        let d = along(p, right, x);
        let q = [u, d];
        if points.last().is_none_or(|&p| length(p, q) > EPS) {
            points.push(q)
        }
        prev = u;
    }
    EndProfile { points }
}

pub(super) fn shortest(p: &TubePart) -> f64 {
    let a = outline(p, false);
    let b = outline(p, true);
    // The difference between two linear segments reaches its minimum
    // at one of their endpoints, including either side of a return.
    let span = |a: &EndProfile, b: &EndProfile| {
        a.points.iter().map(|&[u, d]| p.length - d - b.maximum_at(u)).fold(p.length, f64::min)
    };
    span(&a, &b).min(span(&b, &a))
}

pub(super) fn band(p: &TubePart, right: bool, face: Option<Face>) -> Vec<Point> {
    let s = &p.section;
    let profile = outline(p, right);
    let Some(face) = face else { return profile.points.into_iter().map(|[u, d]| [along(p, right, d), u]).collect() };
    let centre = rim::centre(s, face);
    let half = if s.curved_band(face) { s.band_limits(face).1 } else { rim::flat(s, face) };
    let mut out = vec![];
    // The top face straddles the start of the development.
    for c in [centre + s.perimeter(), centre] {
        let (lo, hi) = (c - half, c + half);
        if lo > s.perimeter() + EPS {
            continue;
        }
        let split = profile.split(&[lo, hi]);
        for [u, d] in split {
            if u < lo - EPS || u > hi + EPS {
                continue;
            }
            let q = [along(p, right, d), c - u];
            if out.last().is_none_or(|&old| length(old, q) > EPS) {
                out.push(q)
            }
        }
    }
    out.reverse();
    out
}

/// A hole or stroke on the same wall must stay clear of the entire
/// end path, including shoulders between two feature vertices.
/// Return a lower bound when even the deepest point of the end is
/// far enough away. Otherwise keep the full shoulder and crossing test.
pub(super) fn web_gap(p: &TubePart, right: bool, face: Option<Face>, points: &[Point], web: f64) -> f64 {
    let s = &p.section;
    let own;
    let profile = match p.ends[usize::from(right)].profile.as_deref() {
        Some(v)=>v,
        None=>{own=outline(p,right);&own}
    };
    let nearest = points.iter().map(|q| along(p, right, q[0])).fold(f64::INFINITY, f64::min);
    let deepest = profile.points.iter().map(|q| q[1]).fold(0.0, f64::max);
    if nearest - deepest > web + 1e-6 {
        return nearest - deepest;
    }
    let span = s.perimeter();
    let point = |[x, y]: Point| [face.map_or(y, |f| rim::centre(s, f) - y), along(p, right, x)];
    let mut least = f64::INFINITY;
    for &q in points {
        let [u, d] = point(q);
        least = least.min(d - profile.maximum_at(u.rem_euclid(span)));
    }
    if least <= 0. {
        return least;
    }
    let distance = super::cope::to_line;
    for pair in points.windows(2) {
        let (a, b) = (point(pair[0]), point(pair[1]));
        let near = ((a[0] + b[0]) * 0.5 / span).floor();
        for k in [near - 1., near, near + 1.] {
            let shift = |[u, d]: Point| [u + k * span, d];
            for edge in profile.points.windows(2) {
                let (c, d) = (shift(edge[0]), shift(edge[1]));
                if c[0].min(d[0]) - a[0].max(b[0]) >= least || a[0].min(b[0]) - c[0].max(d[0]) >= least {
                    continue;
                }
                if segments_meet(a, b, c, d) {
                    return 0.;
                }
                least =
                    least.min(distance(a, c, d)).min(distance(b, c, d)).min(distance(c, a, b)).min(distance(d, a, b));
            }
        }
    }
    least
}
