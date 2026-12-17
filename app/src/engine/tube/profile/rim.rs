//! TU98, TL205. The developed coordinate increases from Top towards
//! Side. At a sharp corner either flat can supply the surface normal,
//! while both use the same direction towards the pivot.
use super::super::{Face, Section, Shape, V3, add, dot, mul, radial};
use super::{EPS, Point};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

fn cardinal(i: usize) -> Face {
    Face::ALL[i % 4]
}

fn index(f: Face) -> usize {
    match f {
        Face::Top => 0,
        Face::Side => 1,
        Face::Bottom => 2,
        Face::OtherSide => 3,
    }
}

pub(in crate::engine::tube) fn centre(s: &Section, face: Face) -> f64 {
    index(face) as f64 * s.perimeter() / 4.
}

pub(super) fn flat(s: &Section, face: Face) -> f64 {
    s.half_span(face) - s.corner_radius()
}

pub(super) fn corners(s: &Section) -> Vec<f64> {
    if s.shape == Shape::Round {
        return vec![];
    }
    let mut edges = Vec::new();
    let turn = FRAC_PI_2 * s.corner_radius();
    for f in Face::ALL {
        let a = centre(s, f) + flat(s, f);
        edges.push(a);
        if turn > EPS {
            edges.push(a + turn)
        }
    }
    edges
}

pub(in crate::engine) fn station(s: &Section, [y, z]: Point) -> f64 {
    let r = s.corner_radius();
    let (half_w, half_h) = (s.width / 2., s.height / 2.);
    let p = s.perimeter();
    let a = (-y).atan2(z).rem_euclid(TAU);
    if s.shape == Shape::Round {
        return (a * r).rem_euclid(p);
    }
    let dy = y - y.clamp(r - half_w, half_w - r);
    let dz = z - z.clamp(r - half_h, half_h - r);
    if dy.abs() > EPS && dz.abs() > EPS {
        let theta = (-dy).atan2(dz).rem_euclid(TAU);
        let face = cardinal((theta / FRAC_PI_2).floor() as usize);
        return (centre(s, face) + flat(s, face) + r * theta.rem_euclid(FRAC_PI_2)).rem_euclid(p);
    }
    let face = if (y.abs() - half_w).abs() < (z.abs() - half_h).abs() {
        if y < 0. { Face::Side } else { Face::OtherSide }
    } else if z < 0. {
        Face::Bottom
    } else {
        Face::Top
    };
    (centre(s, face) - dot(face.across(), [0., y, z])).rem_euclid(p)
}

#[derive(Clone, Copy)]
pub(in crate::engine) struct Contact {
    pub outside: V3,
    pub inside: V3,
    pub normal: V3,
    pub tool: V3,
}

/// 'toward' is an interior station in the same span as 'u'. It
/// disambiguates identical positions at the end of adjacent flats.
pub(in crate::engine) fn at(s: &Section, u: f64, toward: f64) -> Contact {
    let p = s.perimeter();
    let (u, toward) = (u.clamp(0., p), toward.clamp(0., p));
    let r = s.corner_radius();
    let q = p / 4.;
    let i = ((toward / q).floor() as usize).min(3);
    let f = cardinal(i);
    let next = cardinal(i + 1);
    let u0 = i as f64 * q;
    let bend = u0 + flat(s, f);
    let u1 = u0 + q;
    let limit = u1 - flat(s, next);
    let (outer, normal) = if r > 0. && (s.shape == Shape::Round || (toward > bend && toward < limit)) {
        let v = ((u - bend) / r).clamp(0., FRAC_PI_2);
        let n = add(mul(f.normal(), v.cos()), mul(next.normal(), v.sin()));
        let c = add(mul(f.normal(), s.face_out(f) - r), mul(next.normal(), s.face_out(next) - r));
        (add(c, mul(n, r)), n)
    } else {
        let (face, start) = if toward <= bend { (f, u0) } else { (next, u1) };
        (add(mul(face.normal(), s.face_out(face)), mul(face.across(), start - u)), face.normal())
    };
    let (inside, tool) = radial::contact(s, [outer[1], outer[2]]);
    Contact { outside: outer, inside: [0., inside[0], inside[1]], normal, tool }
}

/// TL226. The order matters even for two equal 45° turns on the same corner.
pub(in crate::engine) fn sharp_fractions() -> impl Iterator<Item = f64> {
    (0..6).map(|i| 0.56 * i as f64 / 6.).chain((0..=4).map(|i| 0.56 + 0.44 * i as f64 / 4.))
}

pub(in crate::engine::tube) fn stations(s: &Section) -> Vec<f64> {
    end_stations(s, None)
}

pub(super) fn end_stations(s: &Section, end: Option<(&super::EndProfile, bool)>) -> Vec<f64> {
    let mut out = vec![0., s.perimeter()];
    let r = s.corner_radius();
    for f in Face::ALL {
        let u = centre(s, f);
        let a = u + flat(s, f);
        out.push(u);
        if r > 0. {
            let chord = if r > super::super::TOL { 2. * (1. - super::super::TOL / r).acos() } else { FRAC_PI_2 };
            let n = ((FRAC_PI_2 / chord).ceil() as usize).clamp(18, 1024);
            for k in 0..=n {
                out.push(a + FRAC_PI_2 * r * k as f64 / n as f64)
            }
        } else {
            let pivot = 1.5 * s.wall;
            for (lo, hi, approaching) in [(a - pivot, a, true), (a, a + pivot, false)] {
                // TU155. Only use the complete pattern on an uninterrupted
                // interval at constant depth. Retain partial turns and
                // every point of an entered profile.
                if let Some((profile, right)) = end
                    && profile
                        .points
                        .windows(2)
                        .any(|p| p[0][0] <= lo + EPS && p[1][0] >= hi - EPS && (p[0][1] - p[1][1]).abs() < EPS)
                {
                    out.extend(sharp_fractions().map(|f| if right { lo + pivot * f } else { hi - pivot * f }));
                } else {
                    for k in 0..=10 {
                        let v = pivot * (1. - (FRAC_PI_4 * k as f64 / 10.).tan());
                        out.push(if approaching { a - v } else { a + v });
                    }
                }
            }
        }
    }
    super::ordered(&mut out);
    out
}
