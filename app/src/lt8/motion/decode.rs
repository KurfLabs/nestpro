//! TU416–418. Read the printed numbers, including omissions on modal
//! moves. A valid cycle does not substitute for a missing move.
use super::{
    super::{Pt, Settings, V3, dist, round_to},
    Stats,
};

pub(super) fn command(line: &str) -> (&str, &str) {
    if let Some((guard, body)) = line.split_once("iDo\"")
        && let Some(command) = body.strip_suffix("\"eDo")
    {
        (guard, command)
    } else {
        ("", line)
    }
}

fn is_position(text: &str) -> bool {
    ["X", "Y", "Z", "a3=", "b3=", "c3=", "pLeadIn(", "pLeadOut(", "pGeoExt(", "pCutOut(", "pJntPt(", "pJntLd("]
        .iter()
        .any(|s| text.starts_with(s))
}

pub(super) fn outside(line: &str) -> bool {
    is_position(command(line).1)
}

fn raw(p: &Pt, s: &Settings) -> V3 {
    [if s.tilt { p.v[0] } else { 0. }, p.v[1], p.v[2]]
}
fn direction(p: &Pt, s: &Settings) -> Result<V3, String> {
    let v = raw(p, s);
    let m = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    if !m.is_finite() || m == 0. {
        return Err("The effective tool direction is undefined.".into());
    }
    Ok(v.map(|x| x / m))
}

/// Reject missing fields, exponents and extra signs even when a
/// permissive decimal parser would give them the right value.
fn field(text: &str, x: f64, precision: i32, label: &str) -> Result<(), String> {
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    let places = precision.clamp(0, 15) as usize;
    let valid = unsigned.split_once('.').map_or(true, |(a, b)| !a.is_empty() && !b.is_empty() && b.len() <= places)
        && unsigned.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    if valid && x.is_finite() && text.parse::<f64>().is_ok_and(|v| v == round_to(x, precision)) {
        Ok(())
    } else {
        Err(format!("Check the printed {label} against its prepared point."))
    }
}

pub(super) fn movement(
    text: &str,
    s: &Settings,
    q: &Pt,
    prev: &Pt,
    full: bool,
    stats: &mut Stats,
) -> Result<(), String> {
    let mut fields = text.split_ascii_whitespace();
    let mut n = 0;
    let mut take = |prefix: &str, x: f64, prec: i32| -> Result<(), String> {
        let value = fields
            .next()
            .and_then(|t| t.strip_prefix(prefix))
            .ok_or_else(|| format!("Expected a {prefix} field on this move."))?;
        field(value, x, prec, prefix)?;
        n += 1;
        Ok(())
    };
    for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        if full || round_to(q.p[i], s.nd) != round_to(prev.p[i], s.nd) {
            take(axis, q.p[i], s.nd)?;
        }
    }
    let a = raw(prev, s);
    let b = raw(q, s);
    if full || (0..3).any(|k| round_to(a[k], s.nv) != round_to(b[k], s.nv)) {
        let v = if full { direction(q, s)? } else { b };
        for (axis, x) in ["a3=", "b3=", "c3="].into_iter().zip(v) {
            take(axis, x, s.nv)?
        }
    }
    if fields.next().is_some() {
        return Err("Unexpected extra field on the printed move.".into());
    }
    if n == 0 {
        stats.rounded_away += 1;
        return Err("No move remains at this precision. Check the target decimals and the point spacing.".into());
    }
    stats.fields += n;
    if full {
        stats.full += 1
    } else {
        stats.modal += 1
    }
    Ok(())
}

pub(super) struct Cycle<'a> {
    pub name: &'static str,
    pub point: &'a Pt,
    pub previous: Option<&'a Pt>,
    pub path: f64,
    pub shift: Option<V3>,
    pub row: Option<i64>,
}

impl Cycle<'_> {
    pub fn read(&self, body: &str, s: &Settings, stats: &mut Stats) -> Result<(), String> {
        let args = body
            .strip_prefix(self.name)
            .and_then(|x| x.strip_prefix('('))
            .and_then(|x| x.strip_suffix(')'))
            .ok_or_else(|| format!("Expected {} at this position.", self.name))?;
        let mut values = args.split(',');
        let mut n = 0;
        let mut next = |x: f64, dec: i32, name: &str| -> Result<(), String> {
            let value = values.next().ok_or_else(|| format!("Missing {name} in {}.", self.name))?;
            field(value, x, dec, name)?;
            n += 1;
            Ok(())
        };
        let q = self.point;
        for a in q.p {
            next(a, s.nd, "cycle coordinate")?;
        }
        for a in direction(q, s)? {
            next(a, s.nv, "cycle direction")?;
        }
        if self.name != "pCutOut" {
            let v = self.previous.unwrap_or(q);
            for (x, y) in q.p.into_iter().zip(v.p) {
                next(x - y, s.nd + 1, "position increment")?;
            }
            for (x, y) in raw(q, s).into_iter().zip(raw(v, s)) {
                next(x - y, s.nd + 1, "direction increment")?;
            }
            next(dist(q.p, v.p), 3, "chord length")?;
            next(self.path, s.nd + 1, "path distance")?;
        }
        if let Some(shift) = self.shift {
            for x in shift {
                next(x, 3, "side step")?;
            }
        }
        if let Some(row) = self.row {
            if values.next().and_then(|v| v.parse::<i64>().ok()) != Some(row) {
                return Err("The printed entry row differs from the selected row.".into());
            }
            n += 1;
        }
        if values.next().is_some() {
            return Err(format!("Unexpected extra field in {}.", self.name));
        }
        stats.fields += n;
        stats.cycles += 1;
        match self.name {
            "pLeadIn" => stats.entry += 1,
            "pLeadOut" => stats.lead_out += 1,
            "pGeoExt" => stats.extension += 1,
            "pCutOut" => stats.outside_exit += 1,
            "pJntPt" | "pJntLd" => stats.tabs += 1,
            _ => return Err("Unknown motion cycle.".into()),
        }
        Ok(())
    }
}
