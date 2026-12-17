//! TU249–250. Derive stock and both end planes from complete end rims.
//! An opening cannot double as an end simply because it is circular.
use super::{
    Result,
    border::{self, Skin},
    clean,
    geometry::{ANGLE, Axes, EPS, V},
    shell::Shell,
};
use crate::engine::{
    material,
    tube::{self, EndCut, Section, Shape, TubePart},
};
use std::collections::BTreeMap;

#[path = "angle.rs"]
mod angle;

pub(super) struct Fit {
    pub part: TubePart,
    pub axes: Axes,
    pub caps: Vec<usize>,
    pub walls: Vec<Option<Skin>>,
}

fn directions(s: &Shell, sides: &[usize]) -> Option<(V, Option<V>)> {
    let planes = || sides.iter().map(|&id| s.faces[id].surface).filter(|f| f.radius.is_none()).map(|f| f.axis);
    let normal = planes().next();
    let x = if let Some(n) = normal {
        if let Some(other) = planes().find(|b| n.dot(*b).abs() <= ANGLE) {
            n.cross(other).unit().ok()?
        } else {
            // TU827. Both flats on each skin of a flat oval are parallel.
            // A curved wall supplies the extrusion axis in this case.
            let cyl = sides.iter().map(|&i| s.faces[i].surface).find(|f| f.radius.is_some())?;
            cyl.axis.perp(n).unit().ok()?
        }
    } else {
        s.faces[*sides.first()?].surface.axis
    };
    let parallel = sides.iter().all(|&i| {
        let f = s.faces[i].surface;
        if f.radius.is_some() { f.axis.cross(x).length() <= ANGLE } else { f.axis.dot(x).abs() <= ANGLE }
    });
    parallel.then_some((x, normal))
}
fn preferred(v: V) -> bool {
    let [x, y, z] = v.xyz();
    if x.abs().max(y.abs()).max(z.abs()) - x.abs() < ANGLE {
        x > 0.
    } else if y.abs() + ANGLE >= z.abs() {
        y > 0.
    } else {
        z > 0.
    }
}
fn frames(s: &Shell, sides: &[usize]) -> Vec<Axes> {
    let Some((x, normal)) = directions(s, sides) else { return vec![] };
    let x = if preferred(x) { x } else { -x };
    let p = s.faces[sides[0]].surface.origin;
    let mut out = Vec::new();
    if let Some(y) = normal {
        for u in [x, -x] {
            let z = u.cross(y);
            for v in [y, z, -y, -z] {
                out.push(Axes { p, x: u, y: v, z: u.cross(v) });
            }
        }
        out.sort_by(|a, b| b.z.2.total_cmp(&a.z.2).then_with(|| b.y.1.total_cmp(&a.y.1)));
    } else {
        let up = if x.cross(V::Z).length() > ANGLE { V::Z } else { V::Y };
        if let Ok(y) = up.cross(x).unit() {
            out.push(Axes { p, x, y, z: x.cross(y) })
        }
    }
    out
}
fn centre(s: &Shell, cap: usize, axes: &mut Axes) -> (f64, f64) {
    let mut lo = V(0., f64::INFINITY, f64::INFINITY);
    let mut hi = -lo;
    for e in s.faces[cap].edges() {
        let q = axes.local(e.at(0.));
        lo.1 = lo.1.min(q.1);
        lo.2 = lo.2.min(q.2);
        hi.1 = hi.1.max(q.1);
        hi.2 = hi.2.max(q.2);
    }
    axes.p = axes.global((lo + hi) * 0.5);
    (clean(hi.1 - lo.1), clean(hi.2 - lo.2))
}

// TU827. Vertices at the tangencies miss the widest points of the
// returns. Recover both centres from the cylinders independent of splits.
// The full rim check below also requires the matching bore on both ends.
fn flat_oval(s: &Shell, sides: &[usize], axes: &mut Axes) -> Option<Section> {
    let walls = || sides.iter().map(|&i| s.faces[i].surface);
    if !walls().filter(|f| f.radius.is_none()).all(|f| f.axis.cross(axes.z).length() <= ANGLE) {
        return None;
    }
    let mut outer = walls().filter(|f| f.convex && f.radius.is_some());
    let first = outer.next()?;
    let a = axes.local(first.origin).yz();
    let b = outer.map(|f| axes.local(f.origin).yz()).find(|&v| !v.near(a))?;
    if (a.2 - b.2).abs() > EPS {
        return None;
    }
    let r = first.radius?;
    let bore = walls().find(|f| !f.convex && f.radius.is_some())?.radius?;
    let w = clean((b.1 - a.1).abs() + 2. * r);
    axes.p = axes.global((a + b) * 0.5);
    Section::new(Shape::FlatOval, w, Some(clean(2. * r)), clean(r - bore), None).ok()
}

fn section(s: &Shell, sides: &[usize], axes: Axes, w: f64, h: f64, shape: Shape) -> Option<Section> {
    let walls = || sides.iter().map(|&i| s.faces[i].surface);
    if shape == Shape::Round {
        let r = walls().find(|a| a.convex)?.radius?;
        let bore = walls().find(|a| !a.convex)?.radius?;
        return Section::new(shape, clean(2. * r), None, clean(r - bore), None).ok();
    }
    let faces = shape.faces();
    let support = |n: V| if n.1 == 0. { h / 2. } else { w / 2. };
    let mut wall: Option<f64> = None;
    for face in faces {
        let n = V::of(face.normal());
        let mut outside = false;
        let mut width = f64::INFINITY;
        for f in walls().filter(|f| f.radius.is_none()) {
            let d = support(n) - axes.local(f.origin).dot(n);
            let dir = axes.dir(f.axis);
            if dir.same(n) && d.abs() <= EPS {
                outside = true
            }
            if dir.same(-n) && d > EPS {
                width = width.min(d)
            }
        }
        if !outside || !width.is_finite() || wall.is_some_and(|t| (width - t).abs() > EPS) {
            return None;
        }
        wall = Some(width);
    }
    let t = clean(wall?);
    let (mut outer, mut inner, mut toe) = (0., 0., 0.);
    for f in walls().filter(|f| f.radius.is_some()) {
        let r = f.radius?;
        let c = axes.local(f.origin);
        let near = faces
            .iter()
            .filter(|face| {
                let n = V::of(face.normal());
                (c.dot(n) - support(n) + r).abs() <= EPS
            })
            .count();
        if !f.convex {
            inner = clean(r)
        } else if near == 2 {
            outer = clean(r)
        } else {
            toe = clean(r)
        }
    }
    let open = shape.is_open();
    Section::with_radii(
        shape,
        w,
        Some(h),
        t,
        Some(outer),
        (open || (matches!(shape, Shape::Square | Shape::Rectangular) && (inner - (outer - t).max(0.)).abs() > EPS))
            .then_some(inner),
        open.then_some(toe),
    )
    .ok()
}

fn fit(s: &Shell, mut caps: [usize; 2], mut axes: Axes, section: Section) -> Result<Fit> {
    if s.faces[caps[0]].surface.axis.dot(axes.x) > 0. {
        caps.swap(0, 1)
    }
    let walls = border::check(s, caps, axes, &section)?;
    let mut ends = [EndCut::default(), EndCut::default()];
    let mut x = [0.; 2];
    for (k, i) in caps.into_iter().enumerate() {
        let surface = s.faces[i].surface;
        let n = axes.dir(surface.axis);
        let sign = if k == 0 { -1. } else { 1. };
        if n.0 * sign < ANGLE {
            return Err("STEP ends do not face away from the part.".into());
        }
        let (ky, kz) = (-n.1 / n.0, -n.2 / n.0);
        let d = axes.local(surface.origin).dot(n) / n.0;
        x[k] = d + sign * tube::slope_reach(&section, ky * sign, kz * sign);
        ends[k].top = clean((ky * sign).atan().to_degrees());
        ends[k].side = clean((-kz * sign).atan().to_degrees());
    }
    axes.p = axes.p + axes.x * x[0];
    let mut part = TubePart::new("STEP", material::UNRESOLVED, "", section, clean(x[1] - x[0]), 1)?;
    part.set_ends(ends)?;
    for (k, i) in caps.into_iter().enumerate() {
        let n = V::of(tube::end_normal(&part, k == 1));
        if !n.same(axes.dir(s.faces[i].surface.axis))
            || s.faces[i].edges().any(|e| {
                let p = axes.local(e.at(0.));
                (p.0 - tube::end_x(&part, k == 1, p.1, p.2)).abs() > EPS
            })
        {
            return Err("The STEP mitres do not match the drawing at both ends.".into());
        }
    }
    Ok(Fit { part, axes, caps: caps.to_vec(), walls })
}

pub(super) fn stock(s: &Shell, choice: Option<Shape>) -> Result<Fit> {
    let mut by_rim = BTreeMap::<Vec<usize>, Vec<usize>>::new();
    for (i, f) in s.faces.iter().enumerate() {
        if f.surface.radius.is_none() && f.wires.len() <= 2 && f.edges().count() <= 128 {
            by_rim.entry(f.neighbours().into_iter().collect()).or_default().push(i)
        }
    }
    let mut found = None;
    let mut error = None;
    for (sides, group) in by_rim {
        let Ok(caps) = <[usize; 2]>::try_from(group) else { continue };
        let [a, b] = caps;
        if s.faces[a].wires.len() != s.faces[b].wires.len() || sides.len() < 2 {
            continue;
        }
        let mut matches = Vec::new();
        for mut axes in frames(s, &sides) {
            if s.faces[a].surface.axis.dot(axes.x) * s.faces[b].surface.axis.dot(axes.x) >= -ANGLE {
                continue;
            }
            let round = sides.iter().all(|&i| s.faces[i].surface.radius.is_some());
            let closed = s.faces[a].wires.len() == 2;
            let oval = if !round && closed { flat_oval(s, &sides, &mut axes) } else { None };
            let (w, h) = if round || oval.is_some() { (0., 0.) } else { centre(s, a, &mut axes) };
            let auto = if round {
                &[Shape::Round][..]
            } else if oval.is_some() {
                &[Shape::FlatOval][..]
            } else if !closed {
                &[Shape::Angle, Shape::Channel, Shape::CChannel][..]
            } else if (w - h).abs() < EPS {
                &[Shape::Square][..]
            } else {
                &[Shape::Rectangular][..]
            };
            for &shape in choice.as_ref().map_or(auto, std::slice::from_ref) {
                if round != (shape == Shape::Round) || shape.is_open() != (s.faces[a].wires.len() == 1) {
                    continue;
                }
                if shape == Shape::Square && (w - h).abs() > EPS {
                    continue;
                }
                let stock = if shape == Shape::FlatOval { oval.clone() } else { section(s, &sides, axes, w, h, shape) };
                let Some(stock) = stock else { continue };
                match fit(s, caps, axes, stock) {
                    Ok(result) => matches.push(result),
                    Err(e) => error = Some(e),
                }
            }
        }
        // TU249, TU254. Keep the larger dimension across the bed.
        // On a tie the channel opens upward. Each candidate includes
        // its end planes and wall map in the same right-handed frame.
        matches.sort_by_key(|fit| {
            let section = &fit.part.section;
            (section.height > section.width, section.shape == Shape::CChannel, !preferred(fit.axes.x))
        });
        if let Some(candidate) = matches.into_iter().next()
            && found.replace(candidate).is_some()
        {
            return Err("The STEP solid has more than one possible stock axis. Review it as a drawing.".into());
        }
    }
    found.or_else(|| angle::stock(s, choice)).ok_or_else(||error.unwrap_or_else(||"No matching pair of complete ends. Choose a straight, constant-wall tube, angle or channel with plane ends and check the section choice.".into()))
}
