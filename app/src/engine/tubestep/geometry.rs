use super::{
    Result,
    p21::{Document, Id, Value},
};
use std::{
    f64::consts::TAU,
    ops::{Add, Mul, Neg, Sub},
};

// TU248. Recognition is a dimension check. It is intentionally tighter
// than a machining allowance or the chord tolerance of the display.
pub(super) const EPS: f64 = 0.0001;
pub(super) const ANGLE: f64 = 1e-7;

#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct V(pub f64, pub f64, pub f64);
impl Add for V {
    type Output = Self;
    fn add(self, b: Self) -> Self {
        Self(self.0 + b.0, self.1 + b.1, self.2 + b.2)
    }
}
impl Sub for V {
    type Output = Self;
    fn sub(self, b: Self) -> Self {
        self + b * (-1.)
    }
}
impl Neg for V {
    type Output = Self;
    fn neg(self) -> Self {
        self * (-1.)
    }
}
impl Mul<f64> for V {
    type Output = Self;
    fn mul(self, s: f64) -> Self {
        Self(self.0 * s, self.1 * s, self.2 * s)
    }
}
impl V {
    pub const X: Self = Self(1., 0., 0.);
    pub const Y: Self = Self(0., 1., 0.);
    pub const Z: Self = Self(0., 0., 1.);
    pub fn xyz(self) -> [f64; 3] {
        [self.0, self.1, self.2]
    }
    pub fn of([x, y, z]: [f64; 3]) -> Self {
        Self(x, y, z)
    }
    pub fn dot(self, b: Self) -> f64 {
        self.0 * b.0 + self.1 * b.1 + self.2 * b.2
    }
    pub fn cross(self, b: Self) -> Self {
        Self(self.1 * b.2 - self.2 * b.1, self.2 * b.0 - self.0 * b.2, self.0 * b.1 - self.1 * b.0)
    }
    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }
    pub fn unit(self) -> Result<Self> {
        let f = self.length();
        if f < 1e-12 || !f.is_finite() {
            return Err("Degenerate STEP direction.".into());
        }
        Ok(self * (1. / f))
    }
    pub fn perp(self, n: Self) -> Self {
        self - n * self.dot(n)
    }
    pub fn near(self, b: Self) -> bool {
        (self - b).length() <= EPS
    }
    pub fn same(self, n: Self) -> bool {
        (self - n).length() <= ANGLE
    }
    pub fn yz(self) -> Self {
        Self(0., self.1, self.2)
    }
}

#[derive(Debug, Copy, Clone)]
pub(super) struct Axes {
    pub p: V,
    pub x: V,
    pub y: V,
    pub z: V,
}
impl Axes {
    pub fn local(self, q: V) -> V {
        self.dir(q - self.p)
    }
    pub fn dir(self, v: V) -> V {
        V(v.dot(self.x), v.dot(self.y), v.dot(self.z))
    }
    pub fn global(self, q: V) -> V {
        self.p + self.x * q.0 + self.y * q.1 + self.z * q.2
    }
}

#[derive(Debug, Copy, Clone)]
pub(super) struct Surface {
    pub origin: V,
    /// Outward for planes, axis for cylinders.
    pub axis: V,
    pub radius: Option<f64>,
    pub convex: bool,
}
impl Surface {
    pub fn normal(self, p: V) -> Result<V> {
        match self.radius {
            None => Ok(self.axis),
            Some(_) => {
                let v = (p - self.origin).perp(self.axis).unit()?;
                Ok(if self.convex { v } else { -v })
            }
        }
    }
    pub fn distance(self, p: V) -> f64 {
        let q = p - self.origin;
        match self.radius {
            None => q.dot(self.axis).abs(),
            Some(r) => (q.perp(self.axis).length() - r).abs(),
        }
    }
}
#[derive(Debug, Copy, Clone)]
pub(super) enum Curve {
    Line { a: V, b: V },
    Crossing { a: V, b: V, probe: V, direction: V, id: Id },
    Arc { c: V, u: V, v: V, from: f64, sweep: f64 },
}
impl Curve {
    pub fn at(self, t: f64) -> V {
        match self {
            Self::Crossing { a, b, probe, .. } => {
                if t == 0. {
                    a
                } else if t == 1. {
                    b
                } else {
                    probe
                }
            }
            Self::Line { a, b } => a + (b - a) * t,
            Self::Arc { c, u, v, from, sweep } => {
                let (s, k) = (from + sweep * t).sin_cos();
                c + u * k + v * s
            }
        }
    }
    pub fn tangent(self, t: f64) -> Result<V> {
        match self {
            Self::Crossing { direction, .. } => Ok(direction),
            Self::Line { a, b } => (b - a).unit(),
            Self::Arc { u, v, from, sweep, .. } => {
                let (s, k) = (from + sweep * t).sin_cos();
                ((v * k - u * s) * sweep).unit()
            }
        }
    }
    pub fn fits(self, s: Surface) -> bool {
        match self {
            // TU253. The full span proof needs the opening direction and
            // both surfaces. Only allow it between two cylinder faces.
            Self::Crossing { a, b, probe, .. } => {
                s.radius.is_some() && [a, b, probe].into_iter().all(|q| s.distance(q) <= EPS)
            }
            Self::Line { a, b } => {
                s.distance(a) <= EPS
                    && s.distance(b) <= EPS
                    && (s.radius.is_none() || (b - a).perp(s.axis).length() <= EPS)
            }
            Self::Arc { c, u, v, .. } => {
                // A conic on a cylinder must project onto its complete circle.
                if let Some(r) = s.radius {
                    let x = u.perp(s.axis);
                    let y = v.perp(s.axis);
                    (c - s.origin).perp(s.axis).length() <= EPS
                        && (x.length() - r).abs() <= EPS
                        && (y.length() - r).abs() <= EPS
                        && x.dot(y).abs() <= r * EPS
                } else {
                    s.distance(c) <= EPS && u.dot(s.axis).abs() <= EPS && v.dot(s.axis).abs() <= EPS
                }
            }
        }
    }
}
pub(super) struct Model<'d, 'a> {
    pub doc: &'d Document<'a>,
    pub scale: f64,
}
impl Model<'_, '_> {
    fn triplet(&self, id: Id, kind: &str) -> Result<V> {
        let [x, y, z] = self.doc.simple(id, kind, 2)?[1].list()? else {
            return Err(format!("Expected three coordinates in STEP #{id}."));
        };
        Ok(V(x.number()?, y.number()?, z.number()?))
    }
    pub fn point(&self, id: Id) -> Result<V> {
        let p = self.triplet(id, "CARTESIAN_POINT")? * self.scale;
        if p.length() > 1e9 {
            return Err("Place the STEP part closer to its origin.".into());
        }
        Ok(p)
    }
    fn size(&self, v: &Value) -> Result<f64> {
        let d = v.number()? * self.scale;
        if !(EPS..=1e8).contains(&d) {
            return Err("STEP radius outside the supported size range.".into());
        }
        Ok(d)
    }
    fn direction(&self, v: &Value) -> Result<V> {
        self.triplet(v.id()?, "DIRECTION")?.unit()
    }
    fn axes(&self, id: Id) -> Result<Axes> {
        let f = self.doc.simple(id, "AXIS2_PLACEMENT_3D", 4)?;
        let p = self.point(f[1].id()?)?;
        let z = if matches!(f[2], Value::Absent) { V::Z } else { self.direction(&f[2])? };
        let reference = if matches!(f[3], Value::Absent) {
            if z.cross(V::X).length() <= ANGLE { V::Y } else { V::X }
        } else {
            self.direction(&f[3])?
        };
        let x = reference.perp(z).unit()?;
        Ok(Axes { p, x, y: z.cross(x), z })
    }
    pub fn surface(&self, id: Id, sense: bool) -> Result<Surface> {
        let r = self.doc.one(id)?;
        let radius = match r.kind {
            "PLANE" => {
                r.fields(2)?;
                None
            }
            "CYLINDRICAL_SURFACE" => Some(self.size(&r.fields(3)?[2])?),
            _ => {
                return Err(format!(
                    "STEP {} at #{id} needs another surface type. Export a straight section with plane and cylinder faces.",
                    r.kind
                ));
            }
        };
        let a = self.axes(r.args[1].id()?)?;
        let axis = if radius.is_none() && !sense { -a.z } else { a.z };
        Ok(Surface { origin: a.p, axis, radius, convex: sense })
    }
    fn vertex(&self, id: Id) -> Result<V> {
        self.point(self.doc.simple(id, "VERTEX_POINT", 2)?[1].id()?)
    }
    pub fn edge(
        &self,
        id: Id,
        splines: &mut std::collections::BTreeMap<Id, super::spline::Spline>,
        budget: &mut usize,
    ) -> Result<([Id; 2], Curve)> {
        let f = self.doc.simple(id, "EDGE_CURVE", 5)?;
        let ids = [f[1].id()?, f[2].id()?];
        let (a, b) = (self.vertex(ids[0])?, self.vertex(ids[1])?);
        let sense = f[4].flag()?;
        let geometry = f[3].id()?;
        if self.doc.component(geometry, "RATIONAL_B_SPLINE_CURVE")?.is_some() {
            let arc = super::spline::conic(self, geometry, sense)?;
            if !arc.at(0.).near(a) || !arc.at(1.).near(b) {
                return Err(format!("STEP conic #{geometry} disagrees with its vertices."));
            }
            return Ok((ids, arc));
        }
        let mut r = self.doc.one(geometry)?;
        if matches!(r.kind, "SURFACE_CURVE" | "SEAM_CURVE") {
            r = self.doc.one(r.fields(4)?[1].id()?)?;
        }
        let invalid = || format!("STEP edge #{id} disagrees with its vertices.");
        let curve = match r.kind {
            "B_SPLINE_CURVE_WITH_KNOTS" => {
                if let std::collections::btree_map::Entry::Vacant(entry) = splines.entry(id) {
                    entry.insert(super::spline::Spline::read(self, r, sense, budget)?);
                }
                let spline = &splines[&id];
                let (first, last) = spline.ends();
                if !first.near(a) || !last.near(b) {
                    return Err(invalid());
                }
                let (probe, direction) = spline.probe()?;
                Curve::Crossing { a, b, probe, direction, id }
            }
            "LINE" => {
                let g = r.fields(3)?;
                let p = self.point(g[1].id()?)?;
                let v = self.doc.simple(g[2].id()?, "VECTOR", 3)?;
                let dir = self.direction(&v[1])? * if sense { 1. } else { -1. };
                if v[2].number()? <= 0.
                    || (b - a).dot(dir) < EPS
                    || (a - p).perp(dir).length() > EPS
                    || (b - p).perp(dir).length() > EPS
                {
                    return Err(invalid());
                }
                Curve::Line { a, b }
            }
            "CIRCLE" | "ELLIPSE" => {
                let g = r.fields(if r.kind == "CIRCLE" { 3 } else { 4 })?;
                let axes = self.axes(g[1].id()?)?;
                let (c, x, y) = (axes.p, axes.x, axes.y);
                let ra = self.size(&g[2])?;
                let rb = if g.len() == 3 { ra } else { self.size(&g[3])? };
                let parameter = |point: V| ((point - c).dot(y) / rb).atan2((point - c).dot(x) / ra);
                let from = parameter(a);
                let delta = parameter(b) - from;
                let sign = if sense { 1. } else { -1. };
                let sweep = sign * if ids[0] == ids[1] { TAU } else { (sign * delta).rem_euclid(TAU) };
                if sweep.abs() * ra.max(rb) < EPS || (ids[0] != ids[1] && a.near(b)) {
                    return Err(invalid());
                }
                let arc = Curve::Arc { c, u: x * ra, v: y * rb, from, sweep };
                if !arc.at(0.).near(a) || !arc.at(1.).near(b) {
                    return Err(invalid());
                }
                arc
            }
            _ => {
                return Err(format!(
                    "STEP edge #{id} uses {}. Export straight or circular boundaries and true ellipses.",
                    r.kind
                ));
            }
        };
        Ok((ids, curve))
    }
}
