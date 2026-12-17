//! TL303–306, TU302. The saved CAM edges can be out of order and
//! individual lines and arcs can run either way. Compare their physical
//! geometry, independent of the graphical border and support records.
use super::{DEG, MM, Node, field, one, read, value};
use crate::engine::tube::stock::{Arc, Edge, Outline};
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Edges {
    pub status: &'static str,
    pub error: Option<String>,
    pub outside: usize,
    pub inside: usize,
    pub lines: usize,
    pub arcs: usize,
    pub circles: usize,
    pub max_error_mm: f64,
}

fn integer(n: &Node, key: &str) -> Option<usize> {
    if n.attrs.len() != 1 {
        return None;
    }
    n.attr(key)?.trim().parse().ok()
}

fn xyz(n: &Node, key: &str) -> Result<[f64; 3], String> {
    let p = field(n, key)?;
    if p.attrs.len() != 3 || !p.kids.is_empty() || !p.text.trim().is_empty() {
        return Err(format!("Check the {key} coordinates."));
    }
    let x = |k: &str| value(p.attr(k).unwrap_or(""));
    Ok([x("x")?, x("y")?, x("z")?])
}

fn distance([a, b]: [f64; 2], [c, d]: [f64; 2]) -> f64 {
    (a - c).hypot(b - d)
}

impl Edges {
    pub(super) fn inspect(section: &Node, drawing: &Outline) -> Self {
        let mut r = Self { status: "missing", ..Default::default() };
        match r.compare(section, drawing) {
            Ok(()) => {}
            Err(e) => {
                r.status = "different";
                r.error = Some(format!("Stock outline. {e}"));
            }
        }
        r
    }

    fn compare(&mut self, section: &Node, drawing: &Outline) -> Result<(), String> {
        let Some(p) = one(section, "profili")? else { return Ok(()) };
        if p.kids.len() != 2 || !p.text.trim().is_empty() {
            return Err("Expected the outside and inside stock edge lists.".into());
        }
        for (name, key, want) in
            [("outside", "profilo_esterno", &drawing.outside), ("inside", "profilo_interno", &drawing.inside)]
        {
            let profile = field(p, key)?;
            let list = field(profile, "topologie")?;
            if profile.kids.len() != 1
                || !profile.text.trim().is_empty()
                || !list.text.trim().is_empty()
                || integer(list, "n") != Some(want.len())
                || list.kids.len() != want.len()
            {
                return Err(format!(
                    "Expected {} {name} edges. Check the count and the section dimensions.",
                    want.len()
                ));
            }
            self.compare_list(name, list, want)?;
        }
        self.outside = drawing.outside.len();
        self.inside = drawing.inside.len();
        self.status = "match";
        Ok(())
    }

    fn compare_list(&mut self, name: &str, list: &Node, want: &[Edge]) -> Result<(), String> {
        let mut errors = Vec::new();
        let mut owner = vec![None; want.len()];
        for (i, n) in list.kids.iter().enumerate() {
            let num = i + 1;
            if n.tag != "top" || integer(n, "id") != Some(num) || !n.text.trim().is_empty() {
                return Err(format!("Check the numbering at {name} edge {num}."));
            }
            let e = self.edge(n).map_err(|why| format!("Check {name} edge {num}. {why}"))?;
            errors.push(want.iter().map(|s| gap(&e, s)).collect::<Vec<_>>());
            if !assign(i, &errors, &mut owner, &mut vec![false; want.len()]) {
                let kind = match e.arc {
                    None => "line",
                    Some(a) if a.sweep_deg == 360. => "circle",
                    _ => "arc",
                };
                return Err(format!(
                    "The {kind} at {name} edge {num} is repeated or differs from the section dimensions."
                ));
            }
        }
        for (j, source) in owner.into_iter().enumerate() {
            let i = source.ok_or_else(|| format!("Missing {name} edge {}.", j + 1))?;
            self.max_error_mm = self.max_error_mm.max(errors[i][j]);
        }
        Ok(())
    }

    fn planar(&mut self, n: &Node, key: &str, scale: f64) -> Result<[f64; 2], String> {
        let [x, y, z] = xyz(n, key)?;
        let e = x.abs() * scale;
        if e > MM || !(y * scale).is_finite() || !(z * scale).is_finite() {
            return Err(format!("Check the section plane at {key}."));
        }
        self.max_error_mm = self.max_error_mm.max(e);
        Ok([y * scale, z * scale])
    }
    fn edge(&mut self, n: &Node) -> Result<Edge, String> {
        let kind = read(field(n, "tipot")?)?;
        if kind == 1. && n.kids.len() == 3 {
            let from_yz_mm = self.planar(n, "p_ini", 1.)?;
            let to_yz_mm = self.planar(n, "p_fin", 1.)?;
            let length_mm = distance(from_yz_mm, to_yz_mm);
            if length_mm == 0. {
                return Err("A stock flat needs two different ends.".into());
            }
            self.lines += 1;
            return Ok(Edge { from_yz_mm, to_yz_mm, length_mm, arc: None });
        }
        let circle = kind == 2. && n.kids.len() == 4;
        if !circle && !(kind == 4. && n.kids.len() == 6) {
            return Err(format!("Unexpected or incomplete stock edge of type {kind}."));
        }
        let [x, y, z] = xyz(n, "normale")?;
        if (x.abs() - 1.).abs() > 1e-8 || y.abs() > 1e-8 || z.abs() > 1e-8 {
            return Err("The arc normal must be along the stock.".into());
        }
        let centre_yz_mm = self.planar(n, "centro", 1.)?;
        let [u, v] = centre_yz_mm;
        let r = read(field(n, "raggio")?)?;
        if r <= 0. {
            return Err("A stock curve must have a positive radius.".into());
        }
        let (from_yz_mm, to_yz_mm, sweep_deg) = if circle {
            self.circles += 1;
            ([u + r, v], [u + r, v], 360.)
        } else {
            let a = read(field(n, "angolo")?)?;
            if (a - 90.).abs() > DEG && (a - 180.).abs() > DEG {
                return Err("Check the stock arc angle. Expected a quarter or half turn.".into());
            }
            let [dy, dz] = self.planar(n, "asse_rif", 1000.)?;
            let len = dy.hypot(dz);
            let err = (len - r).abs();
            if len == 0. || err > MM {
                return Err("The arc reference vector disagrees with its radius.".into());
            }
            self.max_error_mm = self.max_error_mm.max(err);
            let (dy, dz) = (dy / len * r, dz / len * r);
            let angle = x.signum() * a;
            let (s, c) = angle.to_radians().sin_cos();
            self.arcs += 1;
            ([u + dy, v + dz], [u + c * dy - s * dz, v + s * dy + c * dz], angle)
        };
        Ok(Edge {
            from_yz_mm,
            to_yz_mm,
            length_mm: r * sweep_deg.to_radians().abs(),
            arc: Some(Arc { centre_yz_mm, radius_mm: r, sweep_deg }),
        })
    }
}

// Compare both ends including the direction of curvature. A full
// circle has no distinguished first point.
fn gap(a: &Edge, b: &Edge) -> f64 {
    let err = match (a.arc, b.arc) {
        (Some(p), Some(q)) => {
            let e = distance(p.centre_yz_mm, q.centre_yz_mm).max((p.radius_mm - q.radius_mm).abs());
            if p.sweep_deg == 360. && q.sweep_deg == 360. {
                return e;
            }
            if (p.sweep_deg.abs() - q.sweep_deg.abs()).abs() > DEG {
                return f64::INFINITY;
            }
            e.max(distance(a.at(0.5), b.at(0.5)))
        }
        (None, None) => 0.,
        _ => return f64::INFINITY,
    };
    let forward = distance(a.from_yz_mm, b.from_yz_mm).max(distance(a.to_yz_mm, b.to_yz_mm));
    let reverse = distance(a.from_yz_mm, b.to_yz_mm).max(distance(a.to_yz_mm, b.from_yz_mm));
    err.max(forward.min(reverse))
}

// Each list is bounded by the number of analytic edges in a known
// section. A second candidate can displace a previous near match.
fn assign(i: usize, errors: &[Vec<f64>], owner: &mut [Option<usize>], seen: &mut [bool]) -> bool {
    for (j, &e) in errors[i].iter().enumerate() {
        if e > MM || !e.is_finite() || seen[j] {
            continue;
        }
        seen[j] = true;
        if owner[j].is_none_or(|k| assign(k, errors, owner, seen)) {
            owner[j] = Some(i);
            return true;
        }
    }
    false
}
