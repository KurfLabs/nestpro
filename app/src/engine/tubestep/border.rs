//! TU249. Account for the full perimeter of the metal at each end,
//! including the two short flats and rounded toes on an open profile.
use super::{
    Result,
    geometry::{Axes, Curve, EPS, Surface, V},
    shell::{Shell, Use},
};
use crate::engine::tube::{Face, Section, Shape};
use std::f64::consts::{FRAC_PI_2, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Skin {
    Flat { face: Face, inside: bool },
    Round { inside: bool },
    Bend,
}
#[derive(Clone, Copy)]
enum Sector {
    Full,
    Half(V),
    Quarter(V, V),
}

impl Sector {
    fn sweep(self) -> f64 {
        match self {
            Self::Full => TAU,
            Self::Half(_) => TAU * 0.5,
            Self::Quarter(_, _) => FRAC_PI_2,
        }
    }

    fn contains(self, q: V) -> bool {
        match self {
            Self::Full => true,
            Self::Half(n) => q.dot(n) >= -EPS,
            Self::Quarter(a, b) => q.dot(a) >= -EPS && q.dot(b) >= -EPS,
        }
    }
}

#[derive(Clone, Copy)]
enum Span {
    Flat { normal: V, lo: V, hi: V },
    Bend { centre: V, r: f64, convex: bool, sector: Sector },
}
impl Span {
    fn length(self) -> f64 {
        match self {
            Self::Flat { lo, hi, .. } => (hi - lo).length(),
            Self::Bend { r, sector, .. } => r * sector.sweep(),
        }
    }
    fn overlap(self, axes: Axes, wall: Surface, e: Use) -> Option<f64> {
        let yz = |t| axes.local(e.at(t)).yz();
        match (self, e.curve) {
            (Self::Flat { normal, lo, hi }, Curve::Line { .. } | Curve::Arc { .. })
                if wall.radius.is_none() && normal.same(axes.dir(wall.axis)) =>
            {
                let l = (hi - lo).length();
                let along = (hi - lo) * (1. / l);
                let on = |q: V| q.dot(along) >= -EPS && q.dot(along) <= l + EPS && q.perp(along).length() <= EPS;
                (on(yz(0.) - lo) && on(yz(1.) - lo)).then(|| (yz(1.) - yz(0.)).length())
            }
            // A cope land runs along the root at a single station.
            (Self::Bend { centre, r, convex, sector }, Curve::Line { .. })
                if wall.convex == convex
                    && (wall.radius? - r).abs() <= EPS
                    && axes.local(wall.origin).yz().near(centre)
                    && yz(0.).near(yz(1.))
                    && sector.contains(yz(0.) - centre) =>
            {
                Some(0.)
            }
            (Self::Bend { centre, r, convex, sector }, Curve::Arc { c, sweep, .. })
                if wall.convex == convex && (wall.radius? - r).abs() <= EPS && axes.local(c).yz().near(centre) =>
            {
                if sweep.abs() * r > sector.sweep() * r + EPS
                    || [0., 0.5, 1.].iter().any(|&t| !sector.contains(yz(t) - centre))
                {
                    return None;
                }
                Some(sweep.abs() * r)
            }
            _ => None,
        }
    }
}

fn spans(s: &Section) -> Vec<(Span, Skin)> {
    let mut out = Vec::new();
    let (w, h, t) = (s.width / 2., s.height / 2., s.wall);
    let faces = s.shape.faces();
    let open = s.shape.is_open();
    let half = |a: V| if a.1 == 0. { h } else { w };
    for inside in [false, true] {
        let d = if inside { t } else { 0. };
        if s.shape == Shape::Round {
            out.push((
                Span::Bend { centre: V(0., 0., 0.), r: w - d, convex: !inside, sector: Sector::Full },
                Skin::Round { inside },
            ));
            continue;
        }
        let r = if inside { s.inner_corner() } else { s.corner_radius() };
        let inset = d + r;
        for (i, &face) in faces.iter().enumerate() {
            let n = V::of(face.normal());
            let a = V::of(face.across());
            let mid = n * (half(n) - d);
            let free = if inside { s.toe_at(i + 1 == faces.len()) } else { 0. };
            let first = open && i == 0;
            let last = open && i + 1 == faces.len();
            let lo = mid - a * (half(a) - if last { free } else { inset });
            let hi = mid + a * (half(a) - if first { free } else { inset });
            out.push((Span::Flat { normal: if inside { -n } else { n }, lo, hi }, Skin::Flat { face, inside }));
            if s.shape == Shape::FlatOval {
                // TU828. One full return per flat on each skin. A
                // CAD system can divide a return into several edges.
                let side = if face == Face::Top { V::Y } else { -V::Y };
                let centre = side * (w - h);
                out.push((Span::Bend { centre, r, convex: !inside, sector: Sector::Half(side) }, Skin::Bend));
            } else if !last && r > 0. {
                let b = V::of(faces[(i + 1) % faces.len()].normal());
                let centre = n * (half(n) - inset) + b * (half(b) - inset);
                out.push((Span::Bend { centre, r, convex: !inside, sector: Sector::Quarter(n, b) }, Skin::Bend));
            }
            if !inside && (first || last) {
                let tip = if first { hi } else { lo };
                let free_normal = if first { a } else { -a };
                let r = s.toe_at(last);
                let foot = tip - n * (t - r);
                if t > r {
                    out.push((Span::Flat { normal: free_normal, lo: foot, hi: tip }, Skin::Bend))
                }
                if r > 0. {
                    out.push((
                        Span::Bend {
                            centre: foot - free_normal * r,
                            r,
                            convex: true,
                            sector: Sector::Quarter(-n, free_normal),
                        },
                        Skin::Bend,
                    ))
                }
            }
        }
    }
    out
}
pub(super) fn check(shell: &Shell, ends: [usize; 2], axes: Axes, s: &Section) -> Result<Vec<Option<Skin>>> {
    check_groups(shell, [&[ends[0]], &[ends[1]]], axes, s)
}

// TU939. Internal joins between end faces do not belong to the rim.
// The two exposed contours must each cover the complete stock section.
pub(super) fn check_groups(shell: &Shell, ends: [&[usize]; 2], axes: Axes, s: &Section) -> Result<Vec<Option<Skin>>> {
    let expected = spans(s);
    let mut walls = vec![None; shell.faces.len()];
    let invalid = "The end contours do not fit all the flats, radii and wall thicknesses of this stock.";
    for group in ends {
        let mut lengths = vec![0.; expected.len()];
        for &i in group {
            let end = &shell.faces[i];
            if end.wires.len() != if s.shape.is_open() { 1 } else { 2 } {
                return Err(invalid.into());
            }
            for e in end.edges().filter(|e| !group.contains(&e.other)) {
                let wall = shell.faces[e.other].surface;
                let Some((k, skin, length)) = expected
                    .iter()
                    .enumerate()
                    .find_map(|(k, (span, skin))| span.overlap(axes, wall, *e).map(|l| (k, *skin, l)))
                else {
                    return Err(invalid.into());
                };
                // TU939. The round runs tangent to the narrow toe flat.
                // At that last generator the cross product vanishes. The
                // square face of the same end fixes the limiting direction.
                let n = end.surface.normal(e.at(0.5))?;
                let other = wall.normal(e.at(0.5))?;
                let turn = if end.surface.radius.is_some() && n.same(other) {
                    shell.faces[group[0]].surface.axis.cross(other)
                } else {
                    n.cross(other)
                }
                .unit()?;
                if !turn.same(e.tangent(0.5)?) || walls[e.other].replace(skin).is_some_and(|a| a != skin) {
                    return Err(invalid.into());
                }
                lengths[k] += length;
            }
        }
        if lengths.iter().zip(&expected).any(|(l, (e, _))| (*l - e.length()).abs() > EPS) {
            return Err(invalid.into());
        }
    }
    Ok(walls)
}
