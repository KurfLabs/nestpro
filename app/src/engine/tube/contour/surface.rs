//! TU106, TU109–TU111. Split in travelled order at every change
//! of surface. Draw the visible part of each edge without closing a
//! clipped path across a corner.
use super::super::{Skin, Tri, norm};
use super::*;

pub(in crate::engine) struct Station {
    pub cut: CutPoint,
    pub wall: f64,
    pub radius: Option<f64>,
}

fn follows(s: &Section, f: &Feature) -> bool {
    s.shape == Shape::Round || wraps(s, f)
}

fn levels(s: &Section, f: &Feature) -> Vec<f64> {
    if !follows(s, f) {
        return vec![];
    }
    if s.shape.is_open() {
        return heel::levels(s);
    }
    let one = profile::stations(s);
    let turn = s.perimeter();
    let mut all = Vec::new();
    for k in [-1., 0., 1.] {
        all.extend(one.iter().map(|v| v + k * turn))
    }
    all.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    all
}

/// Keep both endpoints at a shared normal change. The same sharp
/// corner has one point in space with two distinct face normals.
pub(in crate::engine) fn sampler<'a>(s: &'a Section, f: &'a Feature) -> impl Fn(Point, f64) -> Station + 'a {
    let wrapped = follows(s, f);
    move |[x, u], toward| {
        if s.shape.is_open() && wrapped {
            return heel::sample(s, [x, u], toward);
        }
        if wrapped {
            let turn = s.perimeter();
            let shift = (toward / turn).floor() * turn;
            let q = profile::at(s, u - shift, toward - shift);
            let mid = profile::at(s, toward - shift, toward - shift);
            let curve = s.shape == Shape::Round
                || dist(mid.normal, mid.tool) > 1e-8
                || mid.normal[1].abs().min(mid.normal[2].abs()) > 1e-8;
            Station {
                cut: CutPoint { p: [x, q.outside[1], q.outside[2]], normal: q.normal, tool: q.tool },
                wall: dist(q.outside, q.inside),
                radius: curve.then(|| s.corner_radius()),
            }
        } else {
            let face = if let On::Face(face) = f.on { face } else { Face::Top };
            let centre = if s.shape.is_open() { heel::centre(s, face) } else { profile::centre(s, face) };
            let normal = face.normal();
            let p = add(add([x, 0., 0.], mul(normal, s.face_out(face))), mul(face.across(), centre - u));
            Station { cut: CutPoint { p, normal, tool: normal }, wall: s.wall, radius: None }
        }
    }
}

pub(in crate::engine) fn divided(s: &Section, f: &Feature) -> Vec<Point> {
    let outline = drawing(s, f);
    if !follows(s, f) {
        return outline;
    }
    let points = outline.iter().map(|&[x, u]| [u, x]).collect::<Vec<_>>();
    if points.len() > MAX_POINTS || !s.perimeter().is_finite() || s.perimeter() <= EPS || placement(s, f).is_err() {
        return vec![];
    }
    let path = profile::EndProfile { points };
    path.split(&levels(s, f)).into_iter().map(|[u, x]| [x, u]).collect()
}

pub(in crate::engine) fn spans(s: &Section, f: &Feature) -> Vec<[Point; 2]> {
    divided(s, f).windows(2).map(|w| [w[0], w[1]]).collect()
}

/// Choose a short lead in waste at the supplied start. Bisect the
/// inward edge normals, then test the entire segment, even at a re-entrant corner.
pub(in crate::engine) fn entry(s: &Section, f: &Feature, limit: f64) -> Result<Vec<[Point; 2]>, String> {
    let pts = drawing(s, f);
    let refuse = "No clear entry inside the window. Start the contour further from the nearest corner.";
    if pts.len() < 4 {
        return Err(refuse.into());
    }
    let signed = pts.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>().signum();
    let start = pts[0];
    let inward = |a: Point, b: Point| {
        let span = length(a, b);
        [signed * (a[1] - b[1]) / span, signed * (b[0] - a[0]) / span]
    };
    let a = inward(pts[pts.len() - 2], start);
    let b = inward(start, pts[1]);
    let direction = [a[0] + b[0], a[1] + b[1]];
    let scale = direction[0].hypot(direction[1]);
    if scale < EPS {
        return Err(refuse.into());
    }
    let (lo, hi) = pts.iter().fold((start[0], start[0]), |(a, b), p| (a.min(p[0]), b.max(p[0])));
    let mut len = limit.min(0.5 * (hi - lo));
    while len >= 0.01 {
        let from = [start[0] + direction[0] * len / scale, start[1] + direction[1] * len / scale];
        if inside(from, &pts) && !pts[1..pts.len() - 1].windows(2).any(|w| segments_meet(start, from, w[0], w[1])) {
            let line = profile::EndProfile { points: vec![[from[1], from[0]], [start[1], start[0]]] };
            return Ok(line
                .split(&levels(s, f))
                .windows(2)
                .map(|w| [[w[0][1], w[0][0]], [w[1][1], w[1][0]]])
                .collect());
        }
        len *= 0.5;
    }
    Err(refuse.into())
}

pub(in crate::engine::tube) fn mesh(s: &Section, f: &Feature, k: usize, out: &mut Vec<Tri>) {
    let edges = [divided(s, f), Vec::new()];
    let at = sampler(s, f);
    let bent = s.shape.is_open() && wraps(s, f);
    for quad in profile::strips(&edges) {
        let mid = (quad[0][1] + quad[2][1]) / 2.;
        let stations = quad.map(|p| at(p, mid));
        let q = stations.each_ref().map(|s| s.cut);
        let n = norm(add(q[0].normal, q[2].normal));
        let inner_n = if bent { heel::root_normal(s, mid) } else { n };
        for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
            let p = [q[a].p, q[b].p, q[c].p];
            out.push(Tri { p, n, skin: Skin::Hole, feature: k });
            if s.shape.is_open() {
                out.push(Tri {
                    p: [a, b, c].map(|i| add(q[i].p, mul(q[i].tool, -stations[i].wall))),
                    n: mul(inner_n, -1.),
                    skin: Skin::InsideHole,
                    feature: k,
                })
            }
        }
    }
}

type BandGeometry = (Vec<Vec<Point>>, Vec<[Point; 4]>);

/// TU109. Keep outlines and fills separate. A clipped outline has
/// no cut along the boundary between a flat and a bend.
pub(in crate::engine::tube) fn band(s: &Section, f: &Feature, face: Option<Face>) -> BandGeometry {
    let path = drawing(s, f);
    let metal = profile::strips(&[path.clone(), vec![]]);
    let Some(face) = face else { return (vec![path], metal) };
    if !wraps(s, f) && f.on != On::Face(face) {
        return Default::default();
    }
    let origin = if s.shape.is_open() { heel::centre(s, face) } else { profile::centre(s, face) };
    let (low, high) = s.band_limits(face);
    let mut paths = Vec::new();
    let mut fills = Vec::new();
    let shifts: &[f64] = if !s.shape.is_open() && wraps(s, f) { &[-1., 0., 1.] } else { &[0.] };
    for &turn in shifts {
        let centre = origin + turn * s.perimeter();
        let (lo, hi) = (centre - high, centre - low);
        let on = |a: Point, b: Point, t: f64| [a[0] + t * (b[0] - a[0]), centre - (a[1] + t * (b[1] - a[1]))];
        let mut chain = Vec::new();
        for w in path.windows(2) {
            let (a, b) = (w[0], w[1]);
            if a[1].max(b[1]) < lo - EPS || a[1].min(b[1]) > hi + EPS {
                if !chain.is_empty() {
                    paths.push(std::mem::take(&mut chain));
                }
                continue;
            }
            let du = b[1] - a[1];
            let (start, finish) = if du.abs() < 1e-12 {
                (0., 1.)
            } else {
                let (l, h) = ((lo - a[1]) / du, (hi - a[1]) / du);
                (l.min(h).max(0.), l.max(h).min(1.))
            };
            if finish <= start {
                continue;
            }
            let (a, b) = (on(a, b, start), on(a, b, finish));
            if chain.last().is_some_and(|&p| length(p, a) > EPS) {
                paths.push(std::mem::take(&mut chain))
            }
            if chain.is_empty() {
                chain.push(a)
            }
            chain.push(b);
        }
        if !chain.is_empty() {
            paths.push(chain)
        }
        for &[a, b, c, d] in &metal {
            let l = lo.max(a[1]);
            let h = hi.min(d[1]);
            if h <= l {
                continue;
            }
            let i = (l - a[1]) / (d[1] - a[1]);
            let j = (h - a[1]) / (d[1] - a[1]);
            fills.push([on(a, d, i), on(b, c, i), on(b, c, j), on(a, d, j)]);
        }
    }
    (paths, fills)
}
