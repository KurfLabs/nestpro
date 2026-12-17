//! TU872–874. A face pattern has no surrounding sheet outline.
//! Follow each chain in its layer. Reject uncertain junctions on cuts.
use super::{P, Role, Source, distance};
use crate::dxf::JOIN_TOL;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) enum Curve {
    Circle(P, f64),
    Slot(P, P, f64),
}

pub(super) struct Chain {
    pub layer: String,
    pub mark: bool,
    pub objects: Vec<usize>,
    pub path: Vec<P>,
    pub gap: f64,
    pub curve: Option<Curve>,
}

impl Chain {
    fn new(layer: &str, mark: bool) -> Self {
        Self { layer: layer.into(), mark, objects: vec![], path: vec![], gap: 0., curve: None }
    }
    fn add(&mut self, source: &Source, i: usize, backwards: bool) {
        let pts = &source.data.drawing.pieces[i].pts;
        self.objects.push(i);
        let n = usize::from(!self.path.is_empty());
        if n != 0 {
            let first = if backwards { pts[pts.len() - 1] } else { pts[0] };
            self.gap = self.gap.max(distance(first, *self.path.last().unwrap()));
        }
        if backwards {
            self.path.extend(pts.iter().rev().skip(n));
        } else {
            self.path.extend(&pts[n..]);
        }
    }
    fn finish(&mut self, source: &Source, closed: bool) -> Result<(), String> {
        let path = &mut self.path;
        if closed {
            let a = path[0];
            let b = path.last_mut().unwrap();
            // An explicit close in a polyline is a real side of the drawing.
            let gap = distance(a, *b);
            if gap <= 1e-8 || (gap <= JOIN_TOL && !source.data.drawing.pieces[self.objects[0]].closed) {
                self.gap = self.gap.max(gap);
                *b = a;
            } else {
                path.push(a);
            }
        }
        let what = || format!("Layer {}, object {}", self.layer, source.data.drawing.pieces[self.objects[0]].id);
        if !self.mark && !closed {
            return Err(format!(
                "{} has an open cut. Close the ends within {JOIN_TOL} mm, choose Mark or leave the layer out.",
                what()
            ));
        }
        if path.windows(2).any(|v| distance(v[0], v[1]) < 1e-8) {
            return Err(format!("{} contains a zero-length edge. Remove it before importing.", what()));
        }
        if !self.mark && self.gap <= 1e-7 {
            self.curve = recognize(source, &self.objects, &self.path);
        }
        Ok(())
    }
}

// TU875. Only true circles or complementary circular arcs qualify as
// holes. Two semicircles must point outwards and meet both tangent
// lines to qualify as an obround. Otherwise retain the drawn outline.
fn recognize(source: &Source, items: &[usize], chain: &[P]) -> Option<Curve> {
    let info = &source.data.details;
    let pieces = &source.data.drawing.pieces;
    if let [i] = items {
        if let Some((c, r)) = info[*i].circle {
            return Some(Curve::Circle(c, r));
        }
    }
    let mut arcs = vec![];
    let mut lines = vec![];
    for &i in items {
        let path = &pieces[i].pts;
        let a = path[0];
        let b = *path.last()?;
        if let Some((c, r)) = info[i].arc {
            let arc = path
                .windows(2)
                .map(|p| {
                    let u = [p[0][0] - c[0], p[0][1] - c[1]];
                    let v = [p[1][0] - c[0], p[1][1] - c[1]];
                    (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1])
                })
                .sum::<f64>();
            arcs.push((c, r, arc, a, b, path[path.len() / 2]));
        } else if path.len() == 2 {
            lines.push([a, b]);
        } else {
            return None;
        }
    }
    let &(c, r, _, _, _, _) = arcs.first()?;
    if arcs.iter().any(|&(_, s, ..)| (s - r).abs() > 1e-7) {
        return None;
    }
    if lines.is_empty() && arcs.iter().all(|&(d,_,..)|distance(c,d)<1e-7) &&
        (arcs.iter().map(|x|x.2.abs()).sum::<f64>()-std::f64::consts::TAU).abs()<1e-8 &&
        // Coincident arcs traversed twice are not a circle.
        (chain.windows(2).map(|p| {
            let a=[p[0][0]-c[0],p[0][1]-c[1]];
            let b=[p[1][0]-c[0],p[1][1]-c[1]];
            (a[0]*b[1]-a[1]*b[0]).atan2(a[0]*b[0]+a[1]*b[1])
        }).sum::<f64>().abs()-std::f64::consts::TAU).abs()<1e-7
    {
        return Some(Curve::Circle(c, r));
    }
    let [first, last] = arcs.as_slice() else { return None };
    let d = last.0;
    let l = distance(c, d);
    if l < 1e-6 || lines.len() != 2 {
        return None;
    }
    let u = [(d[0] - c[0]) / l, (d[1] - c[1]) / l];
    let project = |a: P, b: P| (b[0] - a[0]) * u[0] + (b[1] - a[1]) * u[1];
    for &(o, _, sweep, a, b, mid) in &arcs {
        if (sweep.abs() - std::f64::consts::PI).abs() > 1e-8
            || project(o, a).abs() > 1e-7
            || project(o, b).abs() > 1e-7
            || (o == first.0 && project(o, mid) >= 0.)
            || (o == last.0 && project(o, mid) <= 0.)
        {
            return None;
        }
    }
    lines
        .iter()
        .all(|&[a, b]| (distance(a, b) - l).abs() < 1e-7 && (project(a, b).abs() - l).abs() < 1e-7)
        .then_some(Curve::Slot(c, d, r))
}

pub(super) fn layer(
    source: &Source,
    name: &str,
    role: Role,
    objects: &[usize],
    out: &mut Vec<Chain>,
) -> Result<(), String> {
    let mark = role == Role::Mark;
    let mut open = vec![];
    let mut ends = vec![];
    for &i in objects {
        let piece = &source.data.drawing.pieces[i];
        let p = &piece.pts;
        let (a, b) = (p[0], *p.last().unwrap());
        if piece.closed || (p.len() > 2 && distance(a, b) <= JOIN_TOL) {
            let mut c = Chain::new(name, mark);
            c.add(source, i, false);
            c.finish(source, true)?;
            out.push(c);
        } else {
            ends.extend([a, b]);
            open.push(i);
        }
    }
    // Each endpoint can have at most one neighbour. A branching
    // mark remains several strokes. A branching cut is ambiguous.
    let mut spatial = BTreeMap::<(i64, i64), Vec<usize>>::new();
    let mut other = vec![None; ends.len()];
    let mut ambiguous = vec![false; ends.len()];
    let mut visits = 0;
    for (i, &a) in ends.iter().enumerate() {
        let [x, y] = a.map(|v| (v / JOIN_TOL).floor() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(group) = spatial.get(&(x + dx, y + dy)) {
                    for &j in group {
                        visits += 1;
                        if visits > 100_000 {
                            return Err(format!(
                                "Too many coincident endpoints on layer {name}. Remove duplicate geometry."
                            ));
                        }
                        if i / 2 == j / 2 || distance(a, ends[j]) > JOIN_TOL {
                            continue;
                        }
                        if other[i].replace(j).is_some() {
                            ambiguous[i] = true;
                        }
                        if other[j].replace(i).is_some() {
                            ambiguous[j] = true;
                        }
                    }
                }
            }
        }
        spatial.entry((x, y)).or_default().push(i);
    }
    if !mark && ambiguous.iter().any(|v| *v) {
        return Err(format!(
            "Layer {name} branches at a cut endpoint. Separate touching loops or remove duplicate segments."
        ));
    }
    for (i, e) in other.iter_mut().enumerate() {
        if ambiguous[i] || e.is_some_and(|j| ambiguous[j]) {
            *e = None
        }
    }
    let mut seen = vec![false; open.len()];
    // Prefer a free end so open strokes are recovered in one pass.
    for start in (0..ends.len()).filter(|&i| other[i].is_none()).chain(0..ends.len()) {
        if seen[start / 2] {
            continue;
        }
        let mut c = Chain::new(name, mark);
        let mut k = start;
        let closed = loop {
            if seen[k / 2] {
                break start == k;
            }
            seen[k / 2] = true;
            c.add(source, open[k / 2], k % 2 == 1);
            match other[k ^ 1] {
                Some(i) => k = i,
                None => break false,
            }
        };
        c.finish(source, closed)?;
        out.push(c)
    }
    Ok(())
}
