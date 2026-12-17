//! TL303–305, TU300. The boundary of the metal at the right end.
//! On an open section the strip returns along the inside of the
//! legs and closes across the free edges, even at a rounded toe.
use super::{Section, Shape, V3, add, mul, sub};
use serde::Serialize;

type Yz = [f64; 2];

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Arc {
    pub centre_yz_mm: Yz,
    pub radius_mm: f64,
    pub sweep_deg: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Edge {
    pub from_yz_mm: Yz,
    pub to_yz_mm: Yz,
    pub length_mm: f64,
    pub arc: Option<Arc>,
}

impl Edge {
    fn line(from: Yz, to: Yz) -> Self {
        Self { from_yz_mm: from, to_yz_mm: to, length_mm: (from[0] - to[0]).hypot(from[1] - to[1]), arc: None }
    }

    fn bend(c: V3, a: V3, b: V3, r: f64) -> Self {
        let p = |v: V3| [c[1] + v[1] * r, c[2] + v[2] * r];
        let sweep = if a == b {
            360.0_f64
        } else if a == mul(b, -1.) {
            180.
        } else if a[1] * b[2] > a[2] * b[1] {
            90.
        } else {
            -90.
        };
        Self {
            from_yz_mm: p(a),
            to_yz_mm: p(b),
            length_mm: sweep.to_radians().abs() * r,
            arc: Some(Arc { centre_yz_mm: [c[1], c[2]], radius_mm: r, sweep_deg: sweep }),
        }
    }

    pub fn at(&self, t: f64) -> Yz {
        let [y, z] = self.from_yz_mm;
        if t <= 0. {
            return self.from_yz_mm;
        }
        if t >= 1. {
            return self.to_yz_mm;
        }
        if let Some(a) = self.arc {
            let [u, v] = a.centre_yz_mm;
            let (s, c) = (a.sweep_deg.to_radians() * t).sin_cos();
            [u + (y - u) * c - (z - v) * s, v + (y - u) * s + (z - v) * c]
        } else {
            [y + (self.to_yz_mm[0] - y) * t, z + (self.to_yz_mm[1] - z) * t]
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Outline {
    pub outside: Vec<Edge>,
    pub inside: Vec<Edge>,
    pub perimeter_mm: f64,
}

impl Outline {
    pub fn edges(&self) -> impl Iterator<Item = &Edge> {
        self.outside.iter().chain(&self.inside)
    }
}

impl Section {
    pub fn stock_outline(&self) -> Outline {
        let open = self.shape.is_open();
        let outside = self.stock_loop(false);
        let inside = if open { Vec::new() } else { self.stock_loop(true) };
        let perimeter_mm = outside.iter().chain(&inside).map(|e| e.length_mm).sum();
        Outline { outside, inside, perimeter_mm }
    }

    fn stock_loop(&self, bore: bool) -> Vec<Edge> {
        if self.shape == Shape::Round {
            let r = if bore { self.inner_corner() } else { self.corner_radius() };
            let ray = [0., 1., 0.];
            return vec![Edge::bend([0.; 3], ray, ray, r)];
        }
        if self.shape == Shape::FlatOval {
            // TU824. Both loops have two full semicircles on the same
            // centres. There is no short flat at the side station.
            let r = if bore { self.inner_corner() } else { self.corner_radius() };
            let a = 0.5 * (self.width - self.height);
            let n = [0., 0., 1.];
            return vec![
                Edge::line([a, r], [-a, r]),
                Edge::bend([0., -a, 0.], n, mul(n, -1.), r),
                Edge::line([-a, -r], [a, -r]),
                Edge::bend([0., a, 0.], mul(n, -1.), n, r),
            ];
        }
        let faces = self.shape.boundary_faces();
        let turn = |i: usize, inside: bool, back: bool| {
            let (a, b) = (faces[i], faces[(i + 1) % faces.len()]);
            let (u, v) = (a.normal(), b.normal());
            let (r, depth) = if inside { (self.inner_corner(), self.wall) } else { (self.corner_radius(), 0.) };
            let c = sub(self.heel(a, b), mul(add(u, v), depth + r));
            if back { Edge::bend(c, v, u, r) } else { Edge::bend(c, u, v, r) }
        };
        // Zero-radius bends retain their vertex until the flats have
        // been joined. A full toe can leave no separate end flat.
        let mut bends = Vec::new();
        if self.shape.is_open() {
            let tip = |last| {
                let (a, p, b) = self.tip(last);
                let r = self.toe_radius();
                let c = sub(sub(p, mul(a, self.wall - r)), mul(b, r));
                let inward = mul(a, -1.);
                let toe = if last { Edge::bend(c, b, inward, r) } else { Edge::bend(c, inward, b, r) };
                let q = [p[1], p[2]];
                (Edge::line(q, q), toe)
            };
            let (left, first) = tip(false);
            let (right, last) = tip(true);
            let turns = 0..faces.len() - 1;
            bends.push(left);
            bends.extend(turns.clone().map(|i| turn(i, false, false)));
            bends.extend([right, last]);
            bends.extend(turns.rev().map(|i| turn(i, true, true)));
            bends.push(first);
        } else {
            bends.extend((0..faces.len()).map(|i| turn(i, bore, false)));
        }
        let mut edges = Vec::new();
        let mut start = bends.last().unwrap().to_yz_mm;
        let roundoff = 4. * f64::EPSILON * self.width.max(self.height);
        for b in bends {
            let flat = Edge::line(start, b.from_yz_mm);
            if flat.length_mm > roundoff {
                edges.push(flat);
            }
            if b.length_mm > 0. {
                edges.push(b);
            }
            start = b.to_yz_mm;
        }
        edges
    }
}
