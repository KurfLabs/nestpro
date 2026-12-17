//! TU331–333. Measure each opening in two surface developments.
//! Increasing station follows the face order and runs against Across.
use super::super::{
    Feature, Kind, On, Section, Shape, contour,
    entry::{self, Edge},
    projection,
};
use super::distance::{Drawing, Outline};
use std::f64::consts::FRAC_PI_2;

pub(super) struct Surface<'a> {
    s: &'a Section,
    inside: bool,
    quarter: f64,
    pub(super) turn: Option<f64>,
}

impl<'a> Surface<'a> {
    pub(super) fn new(s: &'a Section, inside: bool) -> Self {
        let (wall, r) = if inside { (s.wall, s.inner_corner()) } else { (0., s.corner_radius()) };
        // On open stock this is the distance between adjacent face
        // centres. The first and last faces are never neighbours.
        let quarter = if s.shape == Shape::Round {
            (0.5 * s.width - wall) * FRAC_PI_2
        } else {
            0.5 * (s.width + s.height) - 2. * (wall + r) + r * FRAC_PI_2
        };
        Self { s, inside, quarter, turn: (!s.shape.is_open()).then_some(4. * quarter) }
    }

    // A wrapped box contour is already split at each tangency and
    // pivot. Within each such piece the station changes linearly.
    // On a sharp corner the final 1.5 walls of the adjacent flats
    // turn towards a shared pivot (TU110).
    pub(super) fn box_station(&self, u: f64) -> f64 {
        if !self.inside {
            return u;
        }
        let s = self.s;
        let q = s.perimeter() / 4.;
        let k = (u / q).floor();
        let f = k.rem_euclid(4.) as usize;
        let r = s.corner_radius();
        let p = if r > 0. { r } else { 1.5 * s.wall };
        let faces = s.shape.boundary_faces();
        let start = s.half_span(faces[f]) - p;
        let end = s.half_span(faces[(f + 1) % 4]) - p;
        let d = u - k * q;
        let x = if d <= start {
            d
        } else if d >= q - end {
            self.quarter - (q - d)
        } else {
            start + (d - start) * (self.quarter - end - start) / (q - end - start)
        };
        k * self.quarter + x
    }

    pub(super) fn outline(&self, f: &Feature) -> Result<Outline, String> {
        let s = self.s;
        let mut path = Outline::default();
        let mut drawing = Drawing { along: f.along, across: f.across, station: 0., scale: 1., project: None };
        let [lo, hi] = f.kind.limits();
        match f.on {
            On::Face(_) if contour::wraps(s, f) => {
                for [a, b] in contour::spans(s, f) {
                    let map = |[x, u]: [f64; 2]| {
                        let d = if s.shape.is_open() {
                            if self.inside { contour::inside_station(s, u) } else { u }
                        } else {
                            self.box_station(u)
                        };
                        [x, -d]
                    };
                    path.push(Drawing::ORIGIN, Edge::Line(map(a), map(b)));
                }
                return path.checked();
            }
            On::Face(face) if s.shape != Shape::Round => {
                let Some(i) = s.shape.boundary_faces().iter().position(|&v| v == face) else {
                    return Err("Choose a face with metal.".into());
                };
                let (mut a, mut b) = s.flat_limits(face, true);
                if self.inside && !s.shape.is_open() {
                    let flat = s.half_span(face) - s.wall - s.inner_corner();
                    a = -flat;
                    b = flat;
                }
                if lo[1] + f.across < a - 1e-6 || hi[1] + f.across > b + 1e-6 {
                    return Err("Move the opening onto a flat on both walls before measuring the web.".into());
                }
                drawing.station = i as f64 * self.quarter;
            }
            On::Around(angle) | On::Projected(angle) if s.shape == Shape::Round => {
                let r = self.quarter / FRAC_PI_2;
                drawing.station = angle.rem_euclid(360.).to_radians() * r;
                if matches!(f.on, On::Projected(_)) {
                    projection::check(s, f)?;
                    drawing.project = Some(r);
                } else {
                    if hi[1] - lo[1] >= s.perimeter() - 1e-6 {
                        return Err("Keep the opening within one turn.".into());
                    }
                    drawing.scale = 2. * r / s.width;
                }
            }
            _ => return Err("Place the opening on a face of this section.".into()),
        }
        if let Kind::Contour { points } = &f.kind {
            for e in points.windows(2) {
                path.push(drawing, Edge::Line(e[0], e[1]));
            }
        } else {
            for e in entry::outline(f)? {
                path.push(drawing, e);
            }
        }
        path.checked()
    }
}
