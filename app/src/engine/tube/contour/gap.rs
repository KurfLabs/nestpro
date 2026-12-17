//! TU358. Compare the full opening against both end developments,
//! including a step in a coped leg between two contour vertices.
use super::super::{cope, end_x};
use super::{
    Feature, Point, TubePart,
    heel::{self, Skin},
    segments_meet,
    surface::divided,
};

fn edge(p: &TubePart, right: bool, inner: bool, divisions: usize) -> (Vec<Point>, f64) {
    let s = &p.section;
    let e = &p.ends[usize::from(right)];
    let skin = Skin::new(s, inner);
    let mut levels = heel::levels(s);
    if inner {
        for u in &mut levels {
            *u = heel::inside_station(s, *u)
        }
    }
    let mut out = Vec::new();
    let (ky, kz) = super::super::end_slopes(e, right);
    let slope = ky.hypot(kz);
    let mut error = 0f64;
    for ab in levels.windows(2) {
        let (a, b) = (ab[0], ab[1]);
        let at = |u| skin.at(u, (a + b) * 0.5).0;
        if !e.coped() {
            let n = skin.at(0.5 * (a + b), 0.5 * (a + b)).1;
            let r = if inner { s.inner_corner() } else { s.corner_radius() };
            let steps = if r > 0. && n[1].abs().min(n[2].abs()) > 0. {
                // A developed quarter circle has curvature 1/r. Bound
                // the error of the chord of its X profile, including
                // sloping mitres whose long point lies between stations.
                error = error.max(slope * ((b - a) / divisions as f64).powi(2) / (8. * r));
                divisions
            } else {
                1
            };
            for i in 0..steps {
                let u = a + (b - a) * i as f64 / steps as f64;
                let q = at(u);
                out.push([end_x(p, right, q[1], q[2]), u]);
            }
            continue;
        }
        // At each shoulder save the two distinct X values. On a
        // rounded root the station of the step is not a linear fraction.
        let mut stops = vec![a, b];
        for c in e.copes.iter().flatten() {
            let inward = |u| s.face_out(c.leg) - super::super::dot(at(u), c.leg.normal());
            let (left, last) = (inward(a), inward(b));
            for depth in [c.land, c.land + c.chamfer] {
                if depth <= left.min(last) || depth >= left.max(last) {
                    continue;
                }
                let (mut lo, mut hi) = (a, b);
                for _ in 0..44 {
                    let mid = (lo + hi) * 0.5;
                    if (inward(mid) < depth) == (left < last) { lo = mid } else { hi = mid }
                }
                stops.push((lo + hi) * 0.5);
            }
        }
        stops.sort_by(f64::total_cmp);
        stops.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        for span in stops.windows(2) {
            let side = at((span[0] + span[1]) * 0.5);
            for &u in span {
                let q = [cope::x(p, right, at(u), side), u];
                if out.last() != Some(&q) {
                    out.push(q)
                }
            }
        }
    }
    if !e.coped() {
        let u = skin.limits()[1];
        let q = skin.at(u, u).0;
        out.push([end_x(p, right, q[1], q[2]), u]);
    }
    (out, error)
}

fn gap(path: &[Point], end: &[Point], right: bool) -> f64 {
    let mut least = f64::INFINITY;
    for &[x, u] in path {
        let start = end.partition_point(|v| v[1] < u - 1e-8).saturating_sub(1);
        for e in end[start..].windows(2) {
            let ([a, lo], [b, hi]) = (e[0], e[1]);
            if lo > u + 1e-8 {
                break;
            }
            let at = if hi - lo < 1e-9 {
                if right { a.min(b) } else { a.max(b) }
            } else {
                a + (b - a) * ((u - lo) / (hi - lo)).clamp(0., 1.)
            };
            least = least.min(if right { at - x } else { x - at });
        }
    }
    if least <= 0. {
        return least;
    }
    for line in path.windows(2) {
        let (a, b) = (line[0], line[1]);
        let start = end.partition_point(|v| v[1] < a[1].min(b[1]) - least).saturating_sub(1);
        for pair in end[start..].windows(2) {
            let (c, d) = (pair[0], pair[1]);
            if c[1] > a[1].max(b[1]) + least {
                break;
            }
            if segments_meet(a, b, c, d) {
                return 0.;
            }
            least = least
                .min(cope::to_line(a, c, d))
                .min(cope::to_line(b, c, d))
                .min(cope::to_line(c, a, b))
                .min(cope::to_line(d, a, b));
        }
    }
    least
}

pub(in crate::engine::tube) fn end_gap(p: &TubePart, f: &Feature, right: bool, web: f64) -> f64 {
    let s = &p.section;
    let e = &p.ends[usize::from(right)];
    let [lo, hi] = f.kind.limits();
    let nearest = if right { p.length - (f.along + hi[0]) } else { f.along + lo[0] };
    if let Some(r) = e.tip_radius {
        // Conservative clearance for an opening wrapped around the heel.
        return (nearest - r).max(0.);
    }
    if !e.coped() && e.top == 0. && e.side == 0. {
        return nearest;
    }
    let path = divided(s, f);
    if path.len() < 4 {
        return 0.;
    }
    let mut best = f64::INFINITY;
    for inner in [false, true] {
        let wall;
        let trace = if inner {
            wall = path.iter().map(|&[x, u]| [x, heel::inside_station(s, u)]).collect::<Vec<_>>();
            &wall
        } else {
            &path
        };
        for steps in [1, 8, 128] {
            let (end, error) = edge(p, right, inner, steps);
            let limit = end.iter().map(|p| p[0]).reduce(if right { f64::min } else { f64::max }).unwrap_or(0.);
            let lower = nearest - if right { p.length - limit } else { limit };
            if lower - error > web + 1e-6 {
                best = best.min(lower - error);
                break;
            }
            let d = gap(trace, &end, right);
            if steps == 128 || error <= 1e-9 || (d - web).abs() > error + 1e-6 {
                best = best.min(d - error);
                break;
            }
        }
    }
    best
}
