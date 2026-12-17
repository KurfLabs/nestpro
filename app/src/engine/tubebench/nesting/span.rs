//! TU831. When a cut misses the long point, require the complete
//! outside path on a single plane. Reconstruct the two true limits
//! without changing any cut point or the reported cutting span.
use super::{
    TubeCam, WINDOW,
    tubecam::{CamContour, face, geo},
};
use crate::engine::{
    tube::{self, Section, V3, contour::heel, profile},
    tubelt8,
};

const FIT: f64 = 0.00001;

fn traverse(s: &Section, pts: &[V3]) -> Option<()> {
    let lap = s.perimeter();
    let open = s.shape.is_open();
    let edge = |u: f64| {
        if open {
            heel::end_position(s, u)
        } else {
            let t = u.rem_euclid(lap);
            profile::at(s, t, t).outside
        }
    };
    let dist = |p: V3, q: V3| (p[1] - q[1]).hypot(p[2] - q[2]);
    let mut previous: Option<(V3, f64)> = None;
    let (mut signed, mut walked) = (0f64, 0f64);
    for &p in pts {
        let u = if open { heel::end_station(s, p) } else { profile::station(s, [p[1], p[2]]) };
        if !u.is_finite() || dist(edge(u), p) > FIT {
            return None;
        }
        if let Some((q, v)) = previous {
            let mut d = u - v;
            if !open {
                d = (d + lap / 2.).rem_euclid(lap) - lap / 2.;
            }
            // Do not silently bridge an unsampled return or a missing corner.
            for fraction in [0.25, 0.5, 0.75] {
                let mid = std::array::from_fn(|k| q[k] + fraction * (p[k] - q[k]));
                if dist(mid, edge(v + d * fraction)) > 2. * tube::TOL + FIT {
                    return None;
                }
            }
            walked += d.abs();
            signed += d;
        }
        previous = Some((p, u));
    }
    ((signed.abs() - lap).abs() <= FIT && (walked - lap).abs() <= FIT).then_some(())
}

fn long_point(s: &Section, c: &CamContour, high: bool, sampled: f64) -> Option<f64> {
    if c.kind != if s.shape.is_open() { geo::OPEN_EDGE } else { geo::TRIM } {
        return None;
    }
    let points: Vec<_> = c.faces.iter().filter(|f| f.kind == face::CUT).flat_map(|f| &f.points).map(|q| q.p).collect();
    if !points.iter().flatten().all(|x| x.is_finite()) {
        return None;
    }
    traverse(s, &points)?;
    // Two well-separated directions determine a plane. Every contact
    // must then lie on it, including the straight runs and rounded turns.
    let anchor = *points.first()?;
    let relative = |p: &V3| [p[0] - anchor[0], p[1] - anchor[1], p[2] - anchor[2]];
    let [dx, dy, dz] = points.iter().map(relative).max_by(|p, q| p[1].hypot(p[2]).total_cmp(&q[1].hypot(q[2])))?;
    let area = |p: &V3| dy * p[2] - dz * p[1];
    let [x, y, z] = points.iter().map(relative).max_by(|p, q| area(p).abs().total_cmp(&area(q).abs()))?;
    let den = dy * z - dz * y;
    if den.abs() < FIT {
        return None;
    }
    let ky = (dx * z - dz * x) / den;
    let kz = (dy * x - dx * y) / den;
    if !ky.is_finite()
        || !kz.is_finite()
        || ky.hypot(kz) > tube::MITRE_MAX.to_radians().tan() + FIT
        || points.iter().map(relative).any(|[x, y, z]| (x - ky * y - kz * z).abs() > FIT)
    {
        return None;
    }
    let dir = if high { 1. } else { -1. };
    let base = anchor[0] - ky * anchor[1] - kz * anchor[2];
    let limit = base + dir * tube::slope_reach(s, dir * ky, dir * kz);
    let outside = points.iter().map(|p| dir * p[0]).fold(f64::NEG_INFINITY, f64::max);
    if (outside - dir * sampled).abs() > FIT || dir * limit + FIT < outside {
        return None;
    }
    Some(limit)
}

pub(super) fn limits(cam: &TubeCam, [lo, hi]: [f64; 2]) -> Result<[f64; 2], String> {
    let section = tubelt8::section(cam)?;
    let get = |high: bool| {
        let (kind, cut, x) =
            if high { (cam.end_right, cam.contours.first(), hi) } else { (cam.end_left, cam.contours.last(), lo) };
        match kind {
            1 => Some(x),
            2 => long_point(&section, cut?, high, x),
            _ => None,
        }
    };
    let (Some(a), Some(b)) = (get(false), get(true)) else {
        return Err("Cannot reconcile the drawing length and the programmed span. Check both end planes and the complete cut path.".into());
    };
    if !a.is_finite() || !b.is_finite() || (cam.length - (b - a)).abs() > WINDOW {
        return Err(
            "The drawing length disagrees with the long points on the two end planes. Check the drawing and its stock."
                .into(),
        );
    }
    Ok([a, b])
}
