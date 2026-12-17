//! TU65. Pair the inner and outer lips of a return by intersecting its
//! tool direction with the inside skin. Preserve all original vertices
//! of both strips, even when one bend is sharp and the other rounded.
use super::{Station, lerp, x, yz};
use crate::engine::tube::{TubePart, V3, add, mul, norm, sub};

const EPS: f64 = 1e-8;

/// Fractional index of the first intersection with the inside polyline.
fn hit(inner: &[Station], q: V3, ray: V3) -> Option<f64> {
    let cross = |a: V3, b: V3| a[1] * b[2] - a[2] * b[1];
    inner
        .windows(2)
        .enumerate()
        .filter_map(|(j, edge)| {
            let a = yz(edge[0]);
            let d = sub(yz(edge[1]), a);
            let det = cross(ray, d);
            if det.abs() <= 1e-12 {
                return None;
            }
            let diff = sub(a, q);
            let t = cross(diff, d) / det;
            let u = cross(diff, ray) / det;
            (t >= -EPS && (-EPS..=1. + EPS).contains(&u)).then_some((t, j as f64 + u.clamp(0., 1.)))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|v| v.1)
}

type Pair = [f64; 2];
fn anchors(part: &TubePart, outer: &[Station], inner: &[Station]) -> Option<Vec<Pair>> {
    let s = &part.section;
    let faces = s.shape.faces();
    let last = outer.len() - 1;
    let mut anchors = vec![[0., 0.], [last as f64, last as f64]];
    for (i, &(q, n)) in outer.iter().enumerate() {
        // Fix the toes and the bisector of each heel.
        if q == outer[0].0 || q == outer[last].0 || (n[0].abs() - n[1].abs()).abs() < EPS {
            anchors.push([i as f64, i as f64]);
        }
    }
    for e in &part.ends {
        if let Some(r) = e.tip_radius {
            for d in super::tip_stations(r).skip(1) {
                let index = |strip: &[Station]| {
                    strip.windows(2).enumerate().find_map(|(i, line)| {
                        let [a, b] = [0, 1].map(|k| super::from_tip(s, yz(line[k])));
                        let t = (d - a) / (b - a);
                        (0.0..=1.0).contains(&t).then_some(i as f64 + t)
                    })
                };
                anchors.push([index(outer)?, index(inner)?]);
            }
        }
        for (slot, c) in e.copes.iter().enumerate() {
            let Some(c) = c else { continue };
            let adjacent = faces[if slot == 0 { 1 } else { faces.len() - 2 }].normal();
            let corner = if slot == 0 { 0 } else { faces.len() - 2 };
            let turn = s.turn_radius(corner);
            let leg = c.leg.normal();
            for d in [c.land, c.land + c.chamfer] {
                let (i, t) = outer.windows(2).enumerate().find_map(|(i, line)| {
                    if line[0].1 != [adjacent[1], adjacent[2]] || line[1].1 != line[0].1 {
                        return None;
                    }
                    let (u, v) = (c.inward(s, yz(line[0])), c.inward(s, yz(line[1])));
                    if (v - u).abs() < EPS {
                        return None;
                    }
                    let t = (d - u) / (v - u);
                    (-EPS..=1. + EPS).contains(&t).then_some((i, t.clamp(0., 1.)))
                })?;
                let q = lerp(yz(outer[i]), yz(outer[i + 1]), t);
                let ray = mul(add(adjacent, mul(leg, (1. - d / turn).max(0.))), -1.);
                let back = hit(inner, q, ray)?;
                anchors.push([i as f64 + t, back]);
            }
        }
    }
    anchors.sort_by(|a, b| a[0].total_cmp(&b[0]));
    anchors.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-11 && (a[1] - b[1]).abs() < 1e-11);
    anchors.windows(2).all(|p| p[0][0] < p[1][0] && p[0][1] <= p[1][1] + 1e-11).then_some(anchors)
}

fn sample(stations: &[Station], t: f64) -> Station {
    let n = stations.len() - 1;
    let i = (t.floor() as usize).min(n);
    let f = t - i as f64;
    if i == n || f < 1e-12 {
        return stations[i];
    }
    if f > 1. - 1e-12 {
        return stations[i + 1];
    }
    let (a, b) = (stations[i], stations[i + 1]);
    let pt = lerp(yz(a), yz(b), f);
    let normal = norm(lerp([0., a.1[0], a.1[1]], [0., b.1[0], b.1[1]], f));
    ([pt[1], pt[2]], [normal[1], normal[2]])
}

pub(in crate::engine::tube) fn check(part: &TubePart) -> Result<(), String> {
    if part.ends.iter().any(|e| e.coped())
        && anchors(part, &part.section.strip(false), &part.section.strip(true)).is_none()
    {
        return Err(
            "The cope does not reach the inside face cleanly. Increase the land or check the root radius.".into()
        );
    }
    Ok(())
}

pub(in crate::engine::tube) fn split(part: &TubePart, outer: &mut Vec<Station>, inner: &mut Vec<Station>) -> Vec<Pair> {
    // A malformed job can be viewed before the part is validated.
    let stations = anchors(part, outer, inner).unwrap_or_else(|| (0..outer.len()).map(|i| [i as f64; 2]).collect());
    let mut front = Vec::new();
    let mut back = Vec::new();
    let mut limits = Vec::new();
    for section in stations.windows(2) {
        let (a, b) = (section[0], section[1]);
        let mut marks = vec![0., 1.];
        for i in 0..2 {
            for k in (a[i].floor() as usize + 1)..(b[i].ceil() as usize) {
                marks.push((k as f64 - a[i]) / (b[i] - a[i]));
            }
        }
        marks.sort_by(f64::total_cmp);
        marks.dedup_by(|x, y| (*x - *y).abs() < 1e-11);
        for span in marks.windows(2) {
            let at = |i: usize, t: f64| a[i] + (b[i] - a[i]) * t;
            let side = yz(sample(outer, at(0, (span[0] + span[1]) * 0.5)));
            for &t in span {
                let o = sample(outer, at(0, t));
                let j = sample(inner, at(1, t));
                let pair = [false, true].map(|right| x(part, right, yz(o), side));
                if front.last() != Some(&o) || back.last() != Some(&j) || limits.last() != Some(&pair) {
                    front.push(o);
                    back.push(j);
                    limits.push(pair);
                }
            }
        }
    }
    *outer = front;
    *inner = back;
    limits
}
