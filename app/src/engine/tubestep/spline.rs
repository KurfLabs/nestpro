//! TU253. A drilled cylinder may have a polynomial spline at its
//! intersection with a round wall. Prove both radii and a one-way
//! projection over every span before calling the opening circular.
use super::{
    Result,
    geometry::{EPS, Model, Surface, V},
    p21::{Record, Value},
};
const INVALID: &str = "Unsupported STEP spline. Use a clamped polynomial edge at a cylindrical opening.";
const MISMATCH: &str = "The STEP curve does not follow both cylinders in a single direction. Check the round opening.";

pub(super) struct Spline(Vec<Vec<V>>);
fn integer(v: &Value) -> Result<usize> {
    let n = v.number()?;
    if n.fract() != 0. || !(1.0..=11.).contains(&n) {
        return Err(INVALID.into());
    }
    Ok(n as usize)
}

impl Spline {
    pub fn read(m: &Model, record: &Record, sense: bool, budget: &mut usize) -> Result<Self> {
        let args = record.fields(9)?;
        let d = integer(&args[1])?;
        let points = args[2].list()?;
        let mult = args[6].list()?;
        let knots = args[7].list()?;
        if !(2..=10).contains(&d)
            || points.len() > 2048
            || knots.len() != mult.len()
            || !(2..=512).contains(&knots.len())
            || matches!(args[5], Value::Enum("T"))
        {
            return Err(INVALID.into());
        }
        *budget = budget
            .checked_sub((knots.len() - 1) * (d + 1))
            .ok_or("Too many STEP spline spans. Export a simpler part.")?;
        let p = points.iter().map(|p| m.point(p.id()?)).collect::<Result<Vec<_>>>()?;
        let mut u = Vec::new();
        for (i, k) in knots.iter().enumerate() {
            let n = integer(&mult[i])?;
            let t = k.number()?;
            let end = i == 0 || i + 1 == knots.len();
            if (end && n != d + 1) || (!end && n > d) || t.abs() > 1e12 || u.last().is_some_and(|&prev| prev >= t) {
                return Err(INVALID.into());
            }
            u.extend(std::iter::repeat_n(t, n));
        }
        if u.len() != p.len() + d + 1 {
            return Err(INVALID.into());
        }
        // Evaluate the blossom at the two ends of each nonempty knot
        // interval to obtain its Bezier control polygon without sampling.
        let mut spans = Vec::new();
        for k in d..p.len() {
            if u[k] == u[k + 1] {
                continue;
            }
            let mut segment = Vec::with_capacity(d + 1);
            for j in 0..=d {
                let mut v = p[k - d..=k].to_vec();
                for step in 1..=d {
                    let t = if step <= d - j { u[k] } else { u[k + 1] };
                    for i in (step..=d).rev() {
                        let a = u[k - d + i];
                        let b = u[k + i + 1 - step];
                        let f = (t - a) / (b - a);
                        if !(0.0..=1.0).contains(&f) {
                            return Err(INVALID.into());
                        }
                        v[i] = v[i - 1] * (1. - f) + v[i] * f;
                    }
                }
                segment.push(v[d])
            }
            if !sense {
                segment.reverse()
            }
            spans.push(segment)
        }
        if !sense {
            spans.reverse()
        }
        if spans.is_empty() {
            return Err(INVALID.into());
        }
        Ok(Self(spans))
    }
    pub fn ends(&self) -> (V, V) {
        (self.0[0][0], *self.0.last().unwrap().last().unwrap())
    }
    pub fn probe(&self) -> Result<(V, V)> {
        let mid = &self.0[self.0.len() / 2];
        let (a, b) = halves(mid);
        Ok((b[0], (b[1] - a[a.len() - 2]).unit()?))
    }
    pub fn sweep(&self, stock: Surface, cutter: Surface, tool: V, forward: bool) -> Result<f64> {
        if stock.radius.is_none() || cutter.radius.is_none() {
            return Err(MISMATCH.into());
        }
        let mut total = 0.;
        let mut budget = 4096usize;
        let proof = Check { stock, cutter, tool, axis: if forward { tool } else { -tool } };
        for span in &self.0 {
            total += proof.span(span, 0, &mut budget)?;
        }
        if total > std::f64::consts::TAU + 1e-6 {
            return Err(MISMATCH.into());
        }
        Ok(total)
    }
}

fn halves(p: &[V]) -> (Vec<V>, Vec<V>) {
    let mut a = p.to_vec();
    let mut b = a.clone();
    for i in 1..p.len() {
        for j in (i..p.len()).rev() {
            a[j] = (a[j] + a[j - 1]) * 0.5
        }
        b[p.len() - 1 - i] = a[p.len() - 1];
    }
    (a, b)
}
fn choose(n: usize, i: usize) -> f64 {
    (1..=i.min(n - i)).fold(1., |a, j| a * (n + 1 - j) as f64 / j as f64)
}

// The coefficients of the squared radius error are bounded on the
// entire interval by their convex hull in the Bernstein basis.
fn on_radius(q: &[V], r: f64) -> bool {
    let d = q.len() - 1;
    let mut errors = [0.; 21];
    let mut weights = [0.; 11];
    for (i, v) in weights[..=d].iter_mut().enumerate() {
        *v = choose(d, i)
    }
    for (i, a) in q.iter().enumerate() {
        for (j, b) in q.iter().enumerate() {
            errors[i + j] += weights[i] * weights[j] * (a.dot(*b) - r * r);
        }
    }
    errors[..=2 * d].iter().enumerate().all(|(i, v)| v.abs() <= choose(d * 2, i) * EPS * (2. * r - EPS))
}
struct Check {
    stock: Surface,
    cutter: Surface,
    tool: V,
    axis: V,
}
impl Check {
    fn span(&self, p: &[V], depth: usize, budget: &mut usize) -> Result<f64> {
        *budget = budget.checked_sub(1).ok_or(MISMATCH)?;
        let radial = |s: Surface| p.iter().map(|&v| (v - s.origin).perp(s.axis)).collect::<Vec<_>>();
        let q = radial(self.cutter);
        let wall = radial(self.stock);
        let far = *q.last().unwrap();
        // Bound the signed angular derivative by pairing every position
        // coefficient with every first-difference coefficient. Subdivide
        // until the angle change also lies within a single quadrant.
        if wall.iter().all(|v| v.dot(self.tool) > EPS)
            && q.iter().all(|&v| v.dot(q[0]) > 0. && q.windows(2).all(|w| v.cross(w[1] - w[0]).dot(self.axis) > 0.))
            && on_radius(&q, self.cutter.radius.unwrap())
            && on_radius(&wall, self.stock.radius.unwrap())
        {
            return Ok(q[0].cross(far).dot(self.axis).atan2(q[0].dot(far)));
        }
        if depth >= 10 {
            return Err(MISMATCH.into());
        }
        let (a, b) = halves(p);
        Ok(self.span(&a, depth + 1, budget)? + self.span(&b, depth + 1, budget)?)
    }
}

// TU937. Undo a single degree elevation in homogeneous coordinates.
// Both middle poles must give the same weighted quadratic pole. The
// resulting ellipse still has to lie on both of the incident surfaces.
pub(super) fn conic(m: &Model, id: super::p21::Id, sense: bool) -> Result<super::geometry::Curve> {
    let base = m.doc.get(id, "B_SPLINE_CURVE", 5)?;
    let knots = m.doc.get(id, "B_SPLINE_CURVE_WITH_KNOTS", 3)?;
    let weights = m.doc.get(id, "RATIONAL_B_SPLINE_CURVE", 1)?[0].list()?;
    let [a, b, c, d] = base[1].list()? else { return Err(INVALID.into()) };
    let [start, end] = knots[1].list()? else { return Err(INVALID.into()) };
    let [lo, hi] = knots[0].list()? else { return Err(INVALID.into()) };
    let [one, left, right, last] = weights else { return Err(INVALID.into()) };
    if base[0].number()? != 3.
        || base[3].flag()?
        || lo.number()? != 4.
        || hi.number()? != 4.
        || start.number()? >= end.number()?
        || one.number()? != 1.
        || last.number()? != 1.
        || (left.number()? - right.number()?).abs() > 1e-12
    {
        return Err(INVALID.into());
    }
    let w = (3. * left.number()? - 1.) / 2.;
    if !(0.000001..0.999999999).contains(&w) {
        return Err(INVALID.into());
    }
    let p = |v: &Value| m.point(v.id()?);
    let (a, b, c, d) = (p(a)?, p(b)?, p(c)?, p(d)?);
    let pole = (b * (1. + 2. * w) - a) * 0.5;
    if !pole.near((c * (1. + 2. * w) - d) * 0.5) {
        return Err(INVALID.into());
    }
    let mid = (a + d) * 0.5;
    let centre = (mid - pole * w) * (1. / (1. - w * w));
    let half = w.acos();
    let from = if sense { -half } else { half };
    Ok(super::geometry::Curve::Arc {
        c: centre,
        u: (mid - centre) * (1. / w),
        v: (d - a) * (0.5 / half.sin()),
        from,
        sweep: -2. * from,
    })
}
