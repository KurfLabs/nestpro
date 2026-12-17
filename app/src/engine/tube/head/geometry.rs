//! TU517–524. Separation of a convex projection from the uncut
//! section. Use the actual flats and circular bends, including
//! negative sweeps and the bore. All coordinates are in stock YZ.
use super::super::stock::{Arc, Edge, Outline};
pub(super) type Yz = [f64; 2];
const EPS: f64 = 1e-9;

fn add(a: Yz, b: Yz) -> Yz {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: Yz, b: Yz) -> Yz {
    [a[0] - b[0], a[1] - b[1]]
}
fn mul(a: Yz, t: f64) -> Yz {
    [a[0] * t, a[1] * t]
}
fn dot(a: Yz, b: Yz) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: Yz, b: Yz) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn len2(a: Yz) -> f64 {
    dot(a, a)
}
fn project(q: Yz, a: Yz, b: Yz) -> Yz {
    let v = sub(b, a);
    let nn = len2(v);
    if nn == 0. {
        return a;
    }
    add(a, mul(v, (dot(sub(q, a), v) / nn).clamp(0., 1.)))
}

/// TU517. Enclose the union of the projected rings at the ends
/// of a taper. The same hull also encloses all in-between chords.
pub(super) fn hull(input: &mut Vec<Yz>, out: &mut Vec<Yz>) {
    input.sort_unstable_by(|a, b| a[0].partial_cmp(&b[0]).unwrap().then(a[1].partial_cmp(&b[1]).unwrap()));
    input.dedup();
    out.clear();
    if input.len() < 3 {
        out.extend_from_slice(input);
        return;
    }
    let side = |out: &mut Vec<Yz>, start: usize, p: Yz| {
        while out.len() >= start + 2 {
            let a = out[out.len() - 2];
            let b = out[out.len() - 1];
            if cross(sub(b, a), sub(p, a)) > 0. {
                break;
            }
            out.pop();
        }
        out.push(p);
    };
    for &p in input.iter() {
        side(out, 0, p);
    }
    let n = out.len() - 1;
    for &p in input.iter().rev().skip(1) {
        side(out, n, p);
    }
    out.pop();
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Pair {
    distance2: f64,
    pub stock: Yz,
    pub head: Yz,
    pub edge: Option<usize>,
}
impl Pair {
    pub fn gap(self) -> f64 {
        self.distance2.sqrt()
    }
    fn touch(p: Yz, edge: Option<usize>) -> Self {
        Self { distance2: 0., stock: p, head: p, edge }
    }
    fn take(&mut self, stock: Yz, head: Yz, id: usize) {
        let distance2 = len2(sub(stock, head));
        if distance2 < self.distance2 {
            *self = Self { distance2, stock, head, edge: Some(id) }
        }
    }
    fn flat(&mut self, id: usize, a: Yz, b: Yz, u: Yz, v: Yz) {
        let r = sub(b, a);
        let s = sub(v, u);
        let k = cross(r, s);
        if k != 0. {
            let d = sub(u, a);
            let p = cross(d, s) / k;
            let q = cross(d, r) / k;
            if (0.0..=1.0).contains(&p) && (0.0..=1.0).contains(&q) {
                *self = Self::touch(add(a, mul(r, p)), Some(id));
                return;
            }
        }
        self.take(a, project(a, u, v), id);
        self.take(b, project(b, u, v), id);
        self.take(project(u, a, b), u, id);
        self.take(project(v, a, b), v, id);
    }

    /// TU519. The minimum at an arc is either at an endpoint, an
    /// intersection or a normal shared with the straight segment.
    fn curve(&mut self, id: usize, e: &Edge, arc: Arc, u: Yz, v: Yz) {
        let c = arc.centre_yz_mm;
        let r = arc.radius_mm;
        let a = e.from_yz_mm;
        let b = e.to_yz_mm;
        let full = arc.sweep_deg.abs() > 180.;
        let on = |d: Yz| full || (dot(d, sub(a, c)) >= -EPS * r && dot(d, sub(b, c)) >= -EPS * r);
        self.take(a, project(a, u, v), id);
        if !full {
            self.take(b, project(b, u, v), id);
        }
        let ab = sub(v, u);
        let size = len2(ab).sqrt();
        if size > 0. {
            let unit = mul(ab, 1. / size);
            let foot = dot(sub(c, u), unit);
            let middle = add(u, mul(unit, foot));
            let off = sub(middle, c);
            let span2 = r * r - len2(off);
            if span2 >= -EPS * r {
                let h = span2.max(0.).sqrt();
                for t in [foot - h, foot + h] {
                    if t >= -EPS && t <= size + EPS {
                        let p = add(u, mul(unit, t));
                        if on(sub(p, c)) {
                            *self = Self::touch(p, Some(id));
                            return;
                        }
                    }
                }
            }
        }
        for p in [u, v, project(c, u, v)] {
            let d = sub(p, c);
            let mag = len2(d).sqrt();
            if mag > 0. && on(d) {
                self.take(add(c, mul(d, r / mag)), p, id)
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Bounds {
    lo: Yz,
    hi: Yz,
}
impl Bounds {
    fn from(a: Yz, b: Yz) -> Self {
        Self { lo: [a[0].min(b[0]), a[1].min(b[1])], hi: [a[0].max(b[0]), a[1].max(b[1])] }
    }
    fn distance2(self, other: Self) -> f64 {
        let gap = |k: usize| (self.lo[k] - other.hi[k]).max(other.lo[k] - self.hi[k]).max(0.);
        let a = gap(0);
        let b = gap(1);
        a * a + b * b
    }
}

pub(super) struct Stock {
    edges: Vec<(Edge, Bounds)>,
}
impl Stock {
    pub fn new(outline: &Outline) -> Self {
        Self {
            edges: outline
                .edges()
                .map(|e| {
                    let b = if let Some(arc) = e.arc
                        && arc.sweep_deg.abs() > 180.
                    {
                        let r = [arc.radius_mm; 2];
                        Bounds::from(sub(arc.centre_yz_mm, r), add(arc.centre_yz_mm, r))
                    } else {
                        Bounds::from(e.from_yz_mm, e.to_yz_mm)
                    };
                    (*e, b)
                })
                .collect(),
        }
    }
    /// TU520. Crossing parity counts through the open channel and
    /// the hollow bore correctly. Each quarter is monotone in Z.
    fn metal(&self, p: Yz) -> bool {
        let mut inside = false;
        for (e, _) in &self.edges {
            let a = e.from_yz_mm;
            let b = e.to_yz_mm;
            if let Some(arc) = e.arc
                && arc.sweep_deg.abs() > 180.
            {
                inside ^= len2(sub(p, arc.centre_yz_mm)) <= arc.radius_mm * arc.radius_mm;
                continue;
            }
            if (p[1] >= a[1]) == (p[1] >= b[1]) {
                continue;
            }
            let y = if let Some(arc) = e.arc {
                let [y, z] = arc.centre_yz_mm;
                let dz = p[1] - z;
                let dy = (arc.radius_mm * arc.radius_mm - dz * dz).max(0.).sqrt();
                y + dy.copysign((a[0] - y) + (b[0] - y))
            } else {
                a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
            };
            inside ^= p[0] < y;
        }
        inside
    }

    pub fn closest(&self, h: &[Yz]) -> Pair {
        let mut best = Pair { distance2: f64::INFINITY, head: [0.; 2], stock: [0.; 2], edge: None };
        if self.metal(h[0]) {
            return Pair::touch(h[0], None);
        }
        // TU521. The connected strip can also lie wholly inside
        // the head projection without a single edge crossing.
        if h.len() >= 3 {
            let q = self.edges[0].0.from_yz_mm;
            if h.iter().enumerate().all(|(i, &a)| cross(sub(h[(i + 1) % h.len()], a), sub(q, a)) >= 0.) {
                return Pair::touch(q, Some(1));
            }
        }
        for i in 0..(if h.len() == 2 { 1 } else { h.len() }) {
            let u = h[i];
            let v = h[(i + 1) % h.len()];
            let bounds = Bounds::from(u, v);
            for (j, (edge, bb)) in self.edges.iter().enumerate() {
                if bounds.distance2(*bb) >= best.distance2 {
                    continue;
                }
                if let Some(arc) = edge.arc {
                    best.curve(j + 1, edge, arc, u, v)
                } else {
                    best.flat(j + 1, edge.from_yz_mm, edge.to_yz_mm, u, v);
                }
                if best.distance2 <= EPS * EPS {
                    return best;
                }
            }
        }
        best
    }
}
