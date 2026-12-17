//! TU785–786. A tangent arc in the drawing, its outside contacts, and a
//! bounded subdivision on the cylinder. Projected arcs keep the axis fixed
//! from pierce to entry so the bore sees the same opening-plane path.
use super::{Entry, axis};
use crate::engine::tube::{self, ArcLead, CutPoint, Feature, On, Section, TOL};

fn steps(stock: &Section, f: &Feature, a: ArcLead) -> Result<usize, String> {
    let r = a.radius_mm;
    let outer = stock.width * 0.5;
    // Bounds with the angle in radians as the parameter. A linear
    // chord has at most max(|p''|) * step^2 / 8 error.
    let (speed, accel, normal_rate) = match f.on {
        On::Face(_) => (r, r, 0.),
        On::Around(_) => (r, r + r * r / outer, r / outer),
        On::Projected(_) => {
            let u = f.across.abs() + f.kind.reach().1;
            if u >= outer - stock.wall - 1e-7 {
                return Err("Move the projected opening clear of the bore limit.".into());
            }
            let h = (outer * outer - u * u).sqrt();
            // Height is sqrt(outer^2 - across^2). Bound its first
            // and second derivatives over the entire opening.
            (r * outer / h, r * outer / h + r * r * outer * outer / h.powi(3), r / h)
        }
    };
    let theta = a.sweep_deg.to_radians();
    let n = (theta * (accel / (8. * TOL)).sqrt())
        .max(theta * speed / 10.)
        .max(a.sweep_deg / 6.)
        .max(a.sweep_deg * normal_rate / 1.5)
        .ceil()
        .max(2.);
    if !n.is_finite() || n > 4096. {
        return Err("Reduce the arc radius or sweep, or move the opening closer to the centreline.".into());
    }
    Ok(n as usize)
}

pub(super) fn prepare(stock: &Section, f: &Feature, a: ArcLead, limit: Option<f64>) -> Result<Entry, String> {
    let (curve, contact) = a.curve(f)?;
    if limit.is_some_and(|len| a.length() > len + 1e-8) {
        return Err(
            "The arc length exceeds the study lead limit. Reduce the sweep or radius, or clear the study limit.".into(),
        );
    }
    let fixed = axis(f);
    let n = steps(stock, f, a)?;
    let mut surface = Vec::with_capacity(n + 1);
    let mut drawing = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let uv = if i == n { contact } else { curve.sample(i as f64 / n as f64) };
        let (p, normal) = tube::place(stock, f, uv);
        drawing.push(uv);
        surface.push(CutPoint { p, normal, tool: fixed.unwrap_or(normal) });
    }
    Ok(Entry { pierce: drawing[0], contact, drawing, surface, curve: Some(curve) })
}
