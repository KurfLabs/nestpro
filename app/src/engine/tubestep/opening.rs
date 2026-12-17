//! TU251. Check a complete directed contour on each side of the wall.
//! The STEP writer and the drawing may split arcs in different places.
use super::{
    Result, clean,
    geometry::{EPS, V},
};
use crate::engine::tube::{
    Feature, Kind, On,
    entry::{self, Edge},
};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug)]
pub(super) struct Stroke {
    pub a: V,
    pub b: V,
    pub arc: Option<(V, f64, f64)>, // centre, radius, positive angle
}
fn overlap(a: f64, b: f64, x: f64, y: f64) -> f64 {
    (b.min(y) - a.max(x)).max(0.)
}
fn angle(q: V) -> f64 {
    q.1.atan2(q.0)
}
impl Stroke {
    fn length(self) -> f64 {
        match self.arc {
            Some((_, r, s)) => s * r,
            None => (self.b - self.a).length(),
        }
    }
    fn common(self, e: Edge, mid: V) -> f64 {
        let p = |[x, y]: [f64; 2]| V(x, y, 0.) + mid;
        match (self.arc, e) {
            (None, Edge::Line(a, b)) => {
                let d = p(b) - p(a);
                let n = d * (1. / e.length());
                let (a, b) = (self.a - p(a), self.b - p(a));
                if a.perp(n).length() > EPS || b.perp(n).length() > EPS {
                    return 0.;
                }
                overlap(0., e.length(), a.dot(n), b.dot(n))
            }
            (Some((c, r, s)), Edge::Arc { centre, r: radius, from, sweep })
                if (r - radius).abs() <= EPS && c.near(p(centre)) =>
            {
                let start = (angle(self.a - c) - from).rem_euclid(TAU);
                r * (overlap(0., sweep, start, start + s) + overlap(0., sweep, start - TAU, start + s - TAU))
            }
            _ => 0.,
        }
    }
}
fn agrees(f: &Feature, ring: &[Stroke]) -> Result<bool> {
    let mid = V(f.along, f.across, 0.);
    let expected = match &f.kind {
        Kind::Contour { points } => points.windows(2).map(|q| Edge::Line(q[0], q[1])).collect(),
        _ => entry::outline(f)?,
    };
    let mut lengths = vec![0.; expected.len()];
    for stroke in ring {
        let mut sum = 0.;
        for (n, e) in expected.iter().enumerate() {
            let common = stroke.common(*e, mid);
            sum += common;
            lengths[n] += common;
        }
        if (sum - stroke.length()).abs() > EPS {
            return Ok(false);
        }
    }
    Ok(expected.iter().zip(lengths).all(|(e, d)| (e.length() - d).abs() <= EPS))
}

fn regular(outer: &[Stroke]) -> Result<(V, Kind)> {
    let mut centres = Vec::new();
    let mut r = 0.;
    for edge in outer {
        if let Some((c, radius, _)) = edge.arc {
            if r != 0. && (r - radius).abs() > EPS {
                return Err("Several radii on one STEP opening.".into());
            }
            r = radius;
            if !centres.iter().any(|p: &V| p.near(c)) {
                centres.push(c)
            }
        }
    }
    let bounds = |points: &[V]| {
        let mut lo = V(f64::INFINITY, f64::INFINITY, 0.);
        let mut hi = -lo;
        for q in points {
            lo.0 = lo.0.min(q.0);
            lo.1 = lo.1.min(q.1);
            hi.0 = hi.0.max(q.0);
            hi.1 = hi.1.max(q.1)
        }
        ((hi + lo) * 0.5, hi - lo)
    };
    match &centres[..] {
        [c] => Ok((*c, Kind::Hole { diameter: clean(2. * r) })),
        [a, b] => {
            let theta = (angle(*b - *a).to_degrees() + 90.).rem_euclid(180.) - 90.;
            let theta = if (theta.abs() - 90.).abs() < 1e-7 { 90. } else { clean(theta) };
            Ok((
                (*a + *b) * 0.5,
                Kind::Slot { length: clean((*b - *a).length() + 2. * r), width: clean(2. * r), angle: theta },
            ))
        }
        [] | [_, _, _, _] => {
            let (mid, d) = if centres.is_empty() {
                bounds(&outer.iter().map(|p| p.a).collect::<Vec<_>>())
            } else {
                bounds(&centres)
            };
            Ok((mid, Kind::Rectangle { width: clean(d.0 + 2. * r), height: clean(d.1 + 2. * r), corner: clean(r) }))
        }
        _ => Err("Use one round hole, slot, rectangular window or straight-sided contour per STEP opening.".into()),
    }
}

pub(super) fn identify(on: On, outer: &[Stroke], inner: &[Stroke]) -> Result<Feature> {
    let (mid, kind) = regular(outer)?;
    let mut feature = Feature {
        kind,
        on,
        along: clean(mid.0),
        across: clean(mid.1),
        entry_angle: None,
        lead: None,
        finish: None,
        tabs: None,
    };
    let mismatch = "The two sides of a STEP opening do not match one complete through cut.";
    if !agrees(&feature, outer)? {
        if outer.iter().any(|e| e.arc.is_some()) {
            return Err(mismatch.into());
        }
        let mut points: Vec<_> = outer.iter().map(|e| [clean(e.a.0 - mid.0), clean(e.a.1 - mid.1)]).collect();
        points.push(points[0]);
        feature.kind = Kind::Contour { points };
        feature.kind.check()?;
    }
    if !agrees(&feature, inner)? {
        return Err(mismatch.into());
    }
    Ok(feature)
}
