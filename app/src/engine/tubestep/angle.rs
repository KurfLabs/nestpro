//! TU939. At a coped or rounded angle end, follow the connected cap
//! faces from the long point. Verify the cut surfaces as well as both
//! projected stock outlines before handing the openings to the reader.
use super::{ANGLE, Axes, EPS, EndCut, Fit, Shape, Shell, TubePart, V, border, clean, material, section};
use crate::engine::tubestep::geometry::Curve;

pub(super) fn stock(s: &Shell, choice: Option<Shape>) -> Option<Fit> {
    let shape = choice.unwrap_or(Shape::Angle);
    if !matches!(shape, Shape::Angle | Shape::AngleMirrored) {
        return None;
    }
    // Look for a long straight join between two perpendicular flats.
    let mut edges: Vec<_> = s
        .faces
        .iter()
        .filter(|f| f.surface.radius.is_none())
        .flat_map(|f| {
            f.edges().filter_map(move |e| {
                let other = s.faces[e.other].surface;
                (f.id < s.faces[e.other].id
                    && matches!(e.curve, Curve::Line { .. })
                    && other.radius.is_none()
                    && f.surface.axis.dot(other.axis).abs() < ANGLE)
                    .then_some((e, f.surface.axis, other.axis))
            })
        })
        .collect();
    edges.sort_by(|a, b| {
        let length = |e: &super::super::shell::Use| (e.at(0.) - e.at(1.)).length();
        length(b.0).total_cmp(&length(a.0))
    });
    let mut found = Vec::new();
    for (edge, a, b) in edges.into_iter().take(8) {
        for (first, second) in [(a, b), (b, a)] {
            let (y, z) = if shape == Shape::Angle { (-first, -second) } else { (second, -first) };
            let x = y.cross(z).unit().ok()?;
            let axes = Axes { p: edge.at(0.), x, y, z: x.cross(y) };
            if let Some(fit) = candidate(s, axes, shape) {
                found.push(fit)
            }
        }
        if !found.is_empty() {
            break;
        }
    }
    found
        .into_iter()
        .min_by_key(|fit| (fit.part.section.width < fit.part.section.height, !super::preferred(fit.axes.x)))
}

fn candidate(s: &Shell, mut axes: Axes, shape: Shape) -> Option<Fit> {
    let mut low = V(0., 0., 0.);
    let mut high = low;
    let mut ranges = Vec::new();
    for face in &s.faces {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for e in face.edges() {
            let q = axes.local(e.at(0.));
            lo = lo.min(q.0);
            hi = hi.max(q.0);
            low = V(low.0.min(q.0), low.1.min(q.1), low.2.min(q.2));
            high = V(high.0.max(q.0), high.1.max(q.1), high.2.max(q.2));
        }
        ranges.push((lo, hi));
    }
    let size = high - low;
    if size.0 <= size.1.max(size.2) {
        return None;
    }
    if low.2.abs() > EPS || (if shape == Shape::Angle { low.1 } else { high.1 }).abs() > EPS {
        return None;
    }
    axes.p = axes.global(low + size.yz() * 0.5);
    // Require each skin to run continuously for over half the length.
    // Short lands and the sides of an opening cannot supply a stock wall.
    let sides: Vec<_> = ranges
        .iter()
        .enumerate()
        .filter_map(|(i, &(lo, hi))| {
            let f = s.faces[i].surface;
            let parallel = if f.radius.is_some() {
                f.axis.cross(axes.x).length() < ANGLE
            } else {
                f.axis.dot(axes.x).abs() < ANGLE
            };
            (parallel && hi - lo > size.0 / 2.).then_some(i)
        })
        .collect();
    if !(6..=16).contains(&sides.len()) {
        return None;
    }
    let stock = section(s, &sides, axes, clean(size.1), clean(size.2), shape)?;
    let group = |right: bool| {
        let normal = if right { axes.x } else { -axes.x };
        let mut ids = vec![s.faces.iter().position(|f| {
            f.surface.radius.is_none()
                && f.surface.axis.same(normal)
                && (axes.local(f.surface.origin).0 - if right { size.0 } else { 0. }).abs() <= EPS
        })?];
        let mut index = 0;
        while index < ids.len() {
            for e in s.faces[ids[index]].edges() {
                if !sides.contains(&e.other) && !ids.contains(&e.other) {
                    if ids.len() >= 16 {
                        return None;
                    }
                    ids.push(e.other)
                }
            }
            index += 1;
        }
        Some(ids)
    };
    let (left, right) = (group(false)?, group(true)?);
    if left.iter().any(|i| right.contains(i)) || (left.len() == 1 && right.len() == 1) {
        return None;
    }
    let groups = [left.as_slice(), right.as_slice()];
    let caps = groups.concat();
    let rounded = caps.iter().any(|&i| s.faces[i].surface.radius.is_some());
    for toe in [None, Some(shape.faces()[0]), Some(shape.faces()[1])] {
        if rounded != toe.is_some() {
            continue;
        }
        let stock = stock.clone().with_square_toe(toe).ok()?;
        let Ok(walls) = border::check_groups(s, groups, axes, &stock) else { continue };
        if sides.iter().any(|&i| walls[i].is_none()) {
            continue;
        }
        let mut part = TubePart::new("STEP", material::UNRESOLVED, "", stock, clean(size.0), 1).ok()?;
        let (Some(a), Some(b)) = (end(s, &left, axes, &part, false), end(s, &right, axes, &part, true)) else {
            continue;
        };
        let ends = [a, b];
        part.set_ends(ends).ok()?;
        return Some(Fit { part, axes, caps, walls });
    }
    None
}

fn end(s: &Shell, ids: &[usize], axes: Axes, p: &TubePart, right: bool) -> Option<EndCut> {
    let stock = &p.section;
    let outward = if right { V::X } else { -V::X };
    let depth = |q: V| if right { p.length - q.0 } else { q.0 };
    let surface = |id: usize| s.faces[id].surface;
    let mut end = EndCut::default();
    if ids.len() == 1 {
        return Some(end);
    }
    if let Some(leg) = stock.square_toe {
        let normal = V::of(leg.normal());
        let toward = V::of(leg.across()) * if stock.shape.faces()[0] == leg { 1. } else { -1. };
        let half = if toward.1 == 0. { stock.height } else { stock.width } / 2.;
        let r = clean(surface(ids[1]).radius?);
        let mut sweeps = [0.; 2];
        let mut toe_length = 0.;
        for &id in &ids[1..] {
            let f = surface(id);
            let c = axes.local(f.origin);
            if !f.convex
                || (f.radius? - r).abs() > EPS
                || axes.dir(f.axis).cross(normal).length() > ANGLE
                || (depth(c) - r).abs() > EPS
                || (c.dot(toward) - half + r).abs() > EPS
            {
                return None;
            }
            for e in s.faces[id].edges() {
                if ids.contains(&e.other) {
                    if !matches!(e.curve, Curve::Line { .. }) {
                        return None;
                    }
                    continue;
                }
                let wall = surface(e.other);
                let n = axes.dir(wall.axis);
                if matches!(e.curve, Curve::Line { .. }) && wall.radius.is_none() && n.same(toward) {
                    toe_length += (e.at(1.) - e.at(0.)).length();
                    continue;
                }
                let Curve::Arc { sweep, .. } = e.curve else { return None };
                if wall.radius.is_some() || n.cross(normal).length() > ANGLE {
                    return None;
                }
                for t in [0., 0.5, 1.] {
                    let q = axes.local(e.at(t));
                    if depth(q) > r + EPS || q.dot(toward) < half - r - EPS {
                        return None;
                    }
                }
                sweeps[usize::from(n.dot(normal) < 0.)] += sweep.abs();
            }
        }
        if (toe_length - stock.wall).abs() > EPS
            || sweeps.iter().any(|a| (a - std::f64::consts::FRAC_PI_2).abs() * r > EPS)
        {
            return None;
        }
        end.tip_radius = Some(r);
    } else {
        // One square setback, a land along the bar and an optional
        // equal-rise bevel back to the full-length flat.
        let mut setback = None;
        let mut shoulder = None;
        let mut slope = None;
        for &id in &ids[1..] {
            let f = surface(id);
            if f.radius.is_some() {
                return None;
            }
            let n = axes.dir(f.axis);
            let q = axes.local(f.origin);
            if n.same(outward) {
                if setback.replace(clean(depth(q))).is_some() {
                    return None;
                }
            } else if n.0.abs() < ANGLE {
                let leg = stock.shape.faces().iter().copied().find(|leg| n.same(V::of(leg.normal())))?;
                let half = if n.1 == 0. { stock.height } else { stock.width } / 2.;
                if shoulder.replace((leg, clean(half - q.dot(n)))).is_some() {
                    return None;
                }
            } else if slope.replace((n, q)).is_some() {
                return None;
            }
        }
        let (leg, land) = shoulder?;
        let n = V::of(leg.normal());
        let half = if n.1 == 0. { stock.height } else { stock.width } / 2.;
        let inward = |q: V| half - q.dot(n);
        let chamfer = if let Some((axis, q)) = slope {
            if !axis.same((outward + n).unit().ok()?) {
                return None;
            }
            clean(inward(q) + depth(q) - land)
        } else {
            0.
        };
        let setback = setback?;
        for &id in ids {
            for e in s.faces[id].edges() {
                for t in [0., 0.5, 1.] {
                    let q = axes.local(e.at(t));
                    let d = inward(q) - land;
                    let x = depth(q);
                    if d < -EPS && (x - setback).abs() > EPS
                        || d > EPS && (x - (chamfer - d).max(0.)).abs() > EPS
                        || d.abs() <= EPS && (x < chamfer - EPS || x > setback + EPS)
                    {
                        return None;
                    }
                }
            }
        }
        end.set_cope(stock, leg, Some(setback), Some(land), Some(chamfer)).ok()?;
    }
    Some(end)
}
