//! TU102. A profile can double back. Through a return there can be
//! several disconnected strips of metal at the very same station.
use super::super::{Skin, Tri, add, cross, dot, mul, norm, sub};
use super::{Point, TubePart, along, at, ordered, outline, rim};

/// Split at every vertex of both paths. Between consecutive stations
/// the order of the crossings never changes. Pair them from the left.
pub(in crate::engine::tube) fn strips(ends: &[Vec<Point>; 2]) -> Vec<[Point; 4]> {
    let mut levels = Vec::new();
    let mut edges = Vec::new();
    for path in ends {
        levels.extend(path.iter().map(|q| q[1]));
        for w in path.windows(2) {
            let (a, b) = (w[0], w[1]);
            if (b[1] - a[1]).abs() > 1e-9 {
                edges.push(if a[1] < b[1] { [a, b] } else { [b, a] })
            }
        }
    }
    ordered(&mut levels);
    edges.sort_by(|a, b| a[0][1].total_cmp(&b[0][1]));
    let mut edges = edges.into_iter().peekable();
    let mut active: Vec<[Point; 2]> = vec![];
    let mut crossings = Vec::new();
    let mut out = Vec::with_capacity(levels.len());
    for span in levels.windows(2) {
        let (lo, hi) = (span[0], span[1]);
        let mid = 0.5 * (lo + hi);
        active.retain(|e| e[1][1] > mid);
        while let Some(e) = edges.next_if(|e| e[0][1] < mid) {
            if e[1][1] > mid {
                active.push(e)
            }
        }
        crossings.clear();
        for &[a, b] in &active {
            let x = |v: f64| a[0] + (b[0] - a[0]) * ((v - a[1]) / (b[1] - a[1])).clamp(0., 1.);
            crossings.push([x(lo), x(hi)]);
        }
        crossings.sort_by(|a, b| (a[0] + a[1]).total_cmp(&(b[0] + b[1])));
        for pair in crossings.chunks_exact(2) {
            let (l, r) = (pair[0], pair[1]);
            out.push([[l[0], lo], [r[0], lo], [r[1], hi], [l[1], hi]]);
        }
    }
    out
}

pub(in crate::engine::tube) fn mesh(p: &TubePart, remainder: bool) -> Vec<Tri> {
    let s = &p.section;
    let profiles = [false, true].map(|right| outline(p, right));
    let mut stations = rim::stations(s);
    for (i, e) in p.ends.iter().enumerate() {
        if let Some(profile) = &e.profile {
            stations.extend(rim::end_stations(s, Some((profile, i == 1))));
        }
    }
    stations.extend(profiles.iter().flat_map(|path| path.points.iter().map(|q| q[0])));
    ordered(&mut stations);
    let ends = [0, 1].map(|i| {
        profiles[i]
            .split(&stations)
            .into_iter()
            .map(|[u, d]| {
                let x = if remainder && i == 0 { -d } else { along(p, i == 1, d) };
                [x, u]
            })
            .collect()
    });
    let mut out = Vec::new();
    let surface = |[x, u]: Point, mid| {
        let q = at(s, u, mid);
        ([x, q.outside[1], q.outside[2]], [x, q.inside[1], q.inside[2]], q.normal)
    };
    for quad in strips(&ends) {
        let mid = 0.5 * (quad[0][1] + quad[2][1]);
        let corners = quad.map(|v| surface(v, mid));
        let normal = norm(add(corners[0].2, corners[2].2));
        for (skin, n, points) in
            [(Skin::Outer, normal, corners.map(|q| q.0)), (Skin::Inner, mul(normal, -1.), corners.map(|q| q.1))]
        {
            for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
                let p = [points[a], points[b], points[c]];
                let area = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                if dot(area, area) > 1e-18 {
                    out.push(Tri { p, n, skin, feature: 0 });
                }
            }
        }
    }
    // Follow each original path to cap its wall, including segments
    // parallel to the axis and the underside of a return.
    for (i, path) in ends.iter().enumerate() {
        for edge in path.windows(2) {
            let mid = 0.5 * (edge[0][1] + edge[1][1]);
            let (a, d, _) = surface(edge[0], mid);
            let (b, c, _) = surface(edge[1], mid);
            for p in [[a, b, c], [a, c, d]] {
                let v = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                if dot(v, v) > 1e-18 {
                    let n = norm(if i == 0 { mul(v, -1.) } else { v });
                    out.push(Tri { p, n, skin: Skin::End, feature: 0 });
                }
            }
        }
    }
    out
}
