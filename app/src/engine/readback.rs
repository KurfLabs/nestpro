//! Reading an LC5 program set back before it goes out (BL39). The written text
//! is parsed on its own, with nothing shared with the writer, and every cut is
//! compared with the path it was planned to follow, one against the other in
//! both directions. A set that doesn't match is refused: an error in the writer
//! must never reach the machine looking like a finished program.

use crate::blm::BlmSet;
use crate::cnc::{Made, SheetPlan};
use crate::cutoff::{CutKind, CutLine};
use crate::nest::{Part, Placed, P};
use std::collections::HashMap;

/// How far a written cut may run from its planned path (mm): the arc fit's own
/// allowance (BL38) and the rounding of written coordinates.
pub fn tolerance() -> f64 {
    crate::blm::ARC_SPAN_TOL + 0.02
}
/// A move is split no finer than this while looking for where it leaves the
/// other path (mm), so what the check lets through is at most this much past
/// its tolerance.
const MIN_SPAN: f64 = 0.02;
/// How far a circle may flatten when an arc is rebuilt for the comparison (mm).
const ARC_SAMPLE_ERR: f64 = 0.002;
/// An arc's start and end must be this close to the same radius (mm).
const ARC_RADIUS_TOL: f64 = 0.02;
/// How close a written start must be to a planned one to be that part (mm).
const START_TOL: f64 = 0.01;

fn dist(a: P, b: P) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// The point of the segment `a`–`b` nearest `p`.
fn closest(p: P, a: P, b: P) -> P {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = dx * dx + dy * dy;
    let t = if l == 0.0 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l).clamp(0.0, 1.0) };
    [a[0] + t * dx, a[1] + t * dy]
}

fn inside<'a>(line: &'a str, head: &str) -> Option<&'a str> {
    line.strip_prefix(head)?.split(')').next()
}

fn numbers(list: &str, line: &str) -> Result<Vec<f64>, String> {
    list.split(',').map(|v| v.trim().parse::<f64>().map_err(|_| format!("can't read \"{line}\""))).collect()
}

/// The points along a written arc, without its start.
fn arc_path(from: P, to: P, i: f64, j: f64, ccw: bool) -> Result<Vec<P>, String> {
    let c = [from[0] + i, from[1] + j];
    let (r0, r1) = (dist(from, c), dist(to, c));
    if (r0 - r1).abs() > ARC_RADIUS_TOL || r0 <= 0.0 {
        return Err(format!("an arc to X{:.3} Y{:.3} doesn't end on its own circle ({r0:.3} and {r1:.3} mm)", to[0], to[1]));
    }
    let a0 = (from[1] - c[1]).atan2(from[0] - c[0]);
    let mut a1 = (to[1] - c[1]).atan2(to[0] - c[0]);
    let tau = std::f64::consts::TAU;
    if ccw && a1 <= a0 {
        a1 += tau;
    }
    if !ccw && a1 >= a0 {
        a1 -= tau;
    }
    let step = if r0 > ARC_SAMPLE_ERR { 2.0 * (1.0 - ARC_SAMPLE_ERR / r0).acos() } else { tau / 4.0 };
    let n = (((a1 - a0).abs() / step).ceil() as usize).clamp(1, 4000);
    let mut v: Vec<P> = (1..n)
        .map(|k| {
            let t = k as f64 / n as f64;
            let (r, a) = (r0 + (r1 - r0) * t, a0 + (a1 - a0) * t);
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect();
    v.push(to);
    Ok(v)
}

/// One cut: its path from the pierce on, and the compensation word it runs on.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub pts: Vec<P>,
    pub comp: Option<&'static str>,
}

/// The cuts of one written subprogram, in order.
pub fn written_paths(text: &str) -> Result<Vec<Cut>, String> {
    let mut out: Vec<Cut> = vec![];
    let mut cur: Option<P> = None;
    for raw in text.lines() {
        let l = raw.trim();
        if let Some(a) = inside(l, "NEXT_L(") {
            let v = numbers(a, l)?;
            if v.len() < 2 {
                return Err(format!("can't read \"{l}\""));
            }
            cur = Some([v[0], v[1]]);
            out.push(Cut { pts: vec![[v[0], v[1]]], comp: None });
        } else if let Some(a) = inside(l, "LASTLINE(") {
            let v = numbers(a, l)?;
            let (Some(from), Some(cut)) = (cur, out.last_mut()) else { return Err(format!("\"{l}\" before any pierce")) };
            if v.len() != 10 {
                return Err(format!("can't read \"{l}\""));
            }
            if dist(from, [v[4], v[5]]) > START_TOL {
                return Err(format!("\"{l}\" doesn't start where the cut before it ended"));
            }
            let to = [v[6], v[7]];
            if v[3] == 2.0 || v[3] == 3.0 {
                cut.pts.extend(arc_path(from, to, v[8], v[9], v[3] == 3.0)?);
            } else {
                cut.pts.push(to);
            }
            cur = Some(to);
        } else if l.starts_with("G01") || l.starts_with("G02") || l.starts_with("G03") {
            let (Some(from), Some(cut)) = (cur, out.last_mut()) else { return Err(format!("\"{l}\" before any pierce")) };
            let mut to = from;
            let (mut i, mut j) = (0.0, 0.0);
            for w in l.split_whitespace().skip(1) {
                match w {
                    "G41" => cut.comp = Some("G41"),
                    "G42" => cut.comp = Some("G42"),
                    _ => {}
                }
                let Some(field) = w.get(..1) else { continue };
                if matches!(field, "X" | "Y" | "I" | "J") {
                    let v: f64 = w[1..].parse().map_err(|_| format!("can't read \"{l}\""))?;
                    match field {
                        "X" => to[0] = v,
                        "Y" => to[1] = v,
                        "I" => i = v,
                        _ => j = v,
                    }
                }
            }
            if l.starts_with("G01") {
                cut.pts.push(to);
            } else {
                cut.pts.extend(arc_path(from, to, i, j, l.starts_with("G03"))?);
            }
            cur = Some(to);
        }
    }
    Ok(out)
}

/// A path's segments filed by place, so "is anything of it this close?" looks
/// at a few segments, however long the path.
struct Near<'a> {
    pts: &'a [P],
    cell: f64,
    cells: Cells,
}

/// Which segments pass near each cell of the plane.
enum Cells {
    /// One list per cell of a grid over the path's box: cell (x, y) holds
    /// `items[start[c]..start[c + 1]]`, c = (x - x0) * ny + (y - y0).
    Grid { x0: i64, y0: i64, nx: i64, ny: i64, start: Vec<u32>, items: Vec<u32> },
    /// The same lists by cell, for a path too spread out for a grid.
    Map(HashMap<(i64, i64), Vec<u32>>),
}

impl<'a> Near<'a> {
    fn new(pts: &'a [P], tol: f64) -> Near<'a> {
        let cell = Self::cell_size(pts, tol);
        let cells = Self::grid(pts, cell).unwrap_or_else(|| Cells::Map(Self::map(pts, cell)));
        Near { pts, cell, cells }
    }

    fn cell_size(pts: &[P], tol: f64) -> f64 {
        let len: f64 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
        (len / pts.len().max(1) as f64).clamp(1.0, 50.0).max(tol * 2.0)
    }

    /// Every (cell, segment) a segment is filed under: the cells round points
    /// half a cell apart along it. Stops early when `file` says no.
    fn file_all(pts: &[P], cell: f64, mut file: impl FnMut(i64, i64, u32) -> bool) -> bool {
        for (k, w) in pts.windows(2).enumerate() {
            let n = (dist(w[0], w[1]) / (cell / 2.0)).ceil() as usize;
            for s in 0..=n.max(1) {
                let t = s as f64 / n.max(1) as f64;
                let (cx, cy) = (((w[0][0] + (w[1][0] - w[0][0]) * t) / cell).floor() as i64, ((w[0][1] + (w[1][1] - w[0][1]) * t) / cell).floor() as i64);
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        if !file(cx + dx, cy + dy, k as u32) {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    fn map(pts: &[P], cell: f64) -> HashMap<(i64, i64), Vec<u32>> {
        let mut cells: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
        Self::file_all(pts, cell, |x, y, k| {
            let v = cells.entry((x, y)).or_default();
            if v.last() != Some(&k) {
                v.push(k);
            }
            true
        });
        cells
    }

    /// The lists as a grid over the cells the path's points are in, with two
    /// cells of room all round (one for the neighbouring cells a segment is
    /// filed under, one for the rounding of a point worked out along it).
    /// `None` when the path is too spread out for that, or a segment would be
    /// filed outside the grid: the map then holds the lists.
    fn grid(pts: &[P], cell: f64) -> Option<Cells> {
        if pts.iter().any(|p| !p[0].is_finite() || !p[1].is_finite()) {
            return None;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
        for p in pts {
            let (cx, cy) = ((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64);
            (x0, y0, x1, y1) = (x0.min(cx), y0.min(cy), x1.max(cx), y1.max(cy));
        }
        let segs = pts.len().saturating_sub(1) as i64;
        let nx = x1.checked_sub(x0)?.checked_add(5)?;
        let ny = y1.checked_sub(y0)?.checked_add(5)?;
        let (x0, y0) = (x0.checked_sub(2)?, y0.checked_sub(2)?);
        let n_cells = nx.checked_mul(ny).filter(|&c| c <= 64 * segs.max(16) && c <= 1 << 24)? as usize;
        let at = |x: i64, y: i64| {
            let (gx, gy) = (x.checked_sub(x0)?, y.checked_sub(y0)?);
            (gx >= 0 && gy >= 0 && gx < nx && gy < ny).then(|| (gx * ny + gy) as usize)
        };
        // Count each cell's segments, then fill the lists in the same order.
        // A segment's cells come together, so "already filed" is "the cell's
        // last segment".
        let mut start = vec![0u32; n_cells + 1];
        let mut last = vec![u32::MAX; n_cells];
        let counted = Self::file_all(pts, cell, |x, y, k| {
            let Some(c) = at(x, y) else { return false };
            if last[c] != k {
                last[c] = k;
                start[c + 1] += 1;
            }
            true
        });
        if !counted {
            return None;
        }
        for c in 0..n_cells {
            start[c + 1] += start[c];
        }
        let mut items = vec![0u32; start[n_cells] as usize];
        let mut next = start.clone();
        last.fill(u32::MAX);
        Self::file_all(pts, cell, |x, y, k| {
            let Some(c) = at(x, y) else { return false };
            if last[c] != k {
                last[c] = k;
                items[next[c] as usize] = k;
                next[c] += 1;
            }
            true
        });
        Some(Cells::Grid { x0, y0, nx, ny, start, items })
    }

    /// The segments filed under the cell `p` is in.
    fn list(&self, p: P) -> &[u32] {
        let (x, y) = ((p[0] / self.cell).floor() as i64, (p[1] / self.cell).floor() as i64);
        match &self.cells {
            Cells::Map(m) => m.get(&(x, y)).map_or(&[][..], |v| v.as_slice()),
            Cells::Grid { x0, y0, nx, ny, start, items } => {
                let (Some(gx), Some(gy)) = (x.checked_sub(*x0), y.checked_sub(*y0)) else { return &[] };
                if gx < 0 || gy < 0 || gx >= *nx || gy >= *ny {
                    return &[];
                }
                let c = (gx * ny + gy) as usize;
                &items[start[c] as usize..start[c + 1] as usize]
            }
        }
    }

    fn seg(&self, p: P, k: usize) -> f64 {
        dist(p, closest(p, self.pts[k], self.pts[k + 1]))
    }

    fn within(&self, p: P, tol: f64) -> bool {
        self.list(p).iter().any(|&k| self.seg(p, k as usize) <= tol)
    }

    /// Is one segment of the path close to both a and b? Then all of a–b is:
    /// the distance to a segment can't rise and fall back along a straight line.
    fn covers(&self, a: P, b: P, tol: f64) -> bool {
        self.list(a).iter().any(|&k| self.seg(a, k as usize) <= tol && self.seg(b, k as usize) <= tol)
    }

    /// The first point of a–b that isn't within `tol`, and how far it is.
    fn stray(&self, a: P, b: P, tol: f64) -> Option<(P, f64)> {
        if self.covers(a, b, tol) {
            return None;
        }
        if dist(a, b) <= MIN_SPAN {
            return [a, b].into_iter().find(|&p| !self.within(p, tol)).map(|p| (p, self.distance(p)));
        }
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        self.stray(a, mid, tol).or_else(|| self.stray(mid, b, tol))
    }

    /// The true distance, for the message when a point is out.
    fn distance(&self, p: P) -> f64 {
        (0..self.pts.len().saturating_sub(1)).map(|k| self.seg(p, k)).fold(f64::MAX, f64::min)
    }
}

/// The first point of `a` that is further than `tol` from `b`, and how far.
fn first_stray(a: &[P], b: &[P], tol: f64) -> Option<(P, f64)> {
    if b.len() < 2 {
        return a.first().map(|&p| (p, f64::MAX));
    }
    let near = Near::new(b, tol);
    if let [only] = a {
        return (!near.within(*only, tol)).then(|| (*only, near.distance(*only)));
    }
    a.windows(2).find_map(|w| near.stray(w[0], w[1], tol))
}

/// Twice the area a path encloses, the sign saying which way round it runs.
fn turned_area(p: &[P]) -> f64 {
    (0..p.len()).map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1]).sum()
}

/// The point a share `f` of the way along a path.
fn along(p: &[P], f: f64) -> P {
    let total: f64 = p.windows(2).map(|w| dist(w[0], w[1])).sum();
    let mut left = total * f;
    for w in p.windows(2) {
        let d = dist(w[0], w[1]);
        if left <= d && d > 0.0 {
            let t = left / d;
            return [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
        }
        left -= d;
    }
    p[p.len() - 1]
}

/// Do two paths over the same ground visit it in another order? An arc is a
/// little longer than its chords, hence the slack. For paths whose enclosed area
/// can't say: a figure-eight encloses nothing either way round.
fn other_order(w: &[P], e: &[P]) -> bool {
    let len = |p: &[P]| p.windows(2).map(|s| dist(s[0], s[1])).sum::<f64>();
    let slack = 1.0 + 0.02 * len(w).max(len(e));
    (1..10).any(|k| dist(along(w, k as f64 / 10.0), along(e, k as f64 / 10.0)) > slack)
}

/// What's wrong with one written cut against its plan, in words.
fn compare(w: &Cut, e: &Cut, tol: f64) -> Option<String> {
    if let Some((p, d)) = first_stray(&w.pts, &e.pts, tol) {
        return Some(format!("the written cut runs {d:.2} mm from the planned one near X{:.1} Y{:.1}", p[0], p[1]));
    }
    if let Some((p, d)) = first_stray(&e.pts, &w.pts, tol) {
        return Some(format!("the planned cut is {d:.2} mm from anything written near X{:.1} Y{:.1}", p[0], p[1]));
    }
    if w.comp != e.comp {
        return Some(format!("it is written with compensation {} where {} is planned, so the part would come out a kerf off size", w.comp.unwrap_or("off"), e.comp.unwrap_or("off")));
    }
    // The same path the other way round cuts on the wrong side.
    let (aw, ae) = (turned_area(&w.pts), turned_area(&e.pts));
    // An area smaller than the tolerance times the length is just the difference
    // between arcs and their chords, and says nothing about direction.
    let length: f64 = e.pts.windows(2).map(|s| dist(s[0], s[1])).sum();
    let reversed = if aw.abs().min(ae.abs()) > tol * length { aw * ae < 0.0 } else { other_order(&w.pts, &e.pts) };
    let (lw, le) = (w.pts.last(), e.pts.last());
    if reversed || matches!((lw, le), (Some(&a), Some(&b)) if dist(a, b) > tol) {
        return Some("it is written running the other way round from the plan".into());
    }
    None
}

/// Two points of a path that are one (within 0.000001 mm).
fn same(a: &P, b: &P) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

/// A closed contour's own path, back to its first point, each point once in
/// a row: None when that isn't a line.
fn closed_body(c: &crate::cnc::Contour) -> Option<Vec<P>> {
    let mut body = c.points.clone();
    if body.len() > 1 {
        body.push(c.points[0]);
    }
    body.dedup_by(|a, b| same(a, b));
    (body.len() >= 2).then_some(body)
}

/// What a part should cut, absolute on the sheet, in the writer's order: its
/// marks and contours in its cut order (CO9; with no order set by hand, the
/// marks first), each contour from the pierce, closed. A path the writer has to
/// leave out (no length) isn't expected.
fn planned_paths(plan: &SheetPlan, part_no: usize) -> Vec<Cut> {
    let mut out: Vec<Cut> = vec![];
    // Where the last path started when it is a marking stroke another can
    // run on from (BL79, BL89).
    let mut on_mark: Option<P> = None;
    for made in plan.part_order(part_no) {
        let c = match made {
            // CS9: an open line cut through is its own path, pierced at its start.
            Made::Path(j) if plan.paths[j].cut.is_some() => {
                let mut p = plan.paths[j].pts.clone();
                p.dedup_by(|a, b| same(a, b));
                if p.len() >= 2 {
                    out.push(Cut { pts: p, comp: None });
                }
                on_mark = None;
                continue;
            }
            Made::Path(j) => {
                let mut p = plan.paths[j].pts.clone();
                p.dedup_by(|a, b| same(a, b));
                if p.len() >= 2 {
                    let start = p[0];
                    match out.last_mut().filter(|_| on_mark.is_some()) {
                        Some(w) if crate::blm::runs_on(*w.pts.last().unwrap_or(&start), start) => w.pts.extend_from_slice(&p[1..]),
                        // BL89: back to where the stroke before started, then on.
                        Some(w) if on_mark.is_some_and(|b| crate::blm::runs_on(b, start)) => w.pts.extend_from_slice(&p),
                        _ => out.push(Cut { pts: p, comp: None }),
                    }
                    on_mark = Some(start);
                }
                continue;
            }
            Made::Contour(k) if plan.contours[k].punch.is_none() => {
                on_mark = None;
                &plan.contours[k]
            }
            Made::Contour(_) => continue,
        };
        let comp = c.comp.word().map(|(side, _)| side.word());
        // BL76, BL94: one cut per run of the beam, the micro-joints' gaps left
        // uncut, on past its start (its overlap) and out along its lead-out.
        for mut p in crate::cnc::beam_runs(c) {
            p.dedup_by(|a, b| same(a, b));
            if p.len() >= 2 {
                out.push(Cut { pts: p, comp });
            }
        }
    }
    out
}

/// What the LC5 files can't carry yet (MAC-30): a part planned with these would
/// be cut differently from what the screen and the times show.
fn unsupported(parts: &[Part], sheet: &[Placed], plan: &SheetPlan) -> Vec<String> {
    let mut seen: Vec<(String, &str)> = vec![];
    for c in &plan.contours {
        let name = sheet.get(c.part_no.wrapping_sub(1)).and_then(|pl| parts.get(pl.part)).map_or("?", |p| p.name.as_str());
        // Never accept a file which dropped or moved a planned lead-out:
        // worked out from the contour, not from what the writer made of it.
        let per: f64 = (0..c.points.len()).map(|k| dist(c.points[k], c.points[(k + 1) % c.points.len()])).sum();
        let end = crate::cnc::point_at(&c.points, if c.overlap < 0.0 { per + c.overlap } else { c.overlap });
        let missing_exit = c.lead_out_path.len() >= 2 && dist(c.lead_out_path[0], end) >= crate::blm::LEAD_OUT_JOIN;
        let cut_joint = c.joints.iter().any(|j| j.0 < c.overlap);
        for (has, what) in [
            (missing_exit, "a lead-out that doesn't start where its cut ends"),
            (cut_joint, "an overlap that cuts through a micro-joint"),
            (!c.loops.is_empty(), "corner loops"),
            (c.punch.is_some(), "punched holes"),
        ] {
            if has && !seen.iter().any(|s| s.0 == name && s.1 == what) {
                seen.push((name.to_string(), what));
            }
        }
    }
    seen.into_iter().map(|(n, w)| format!("part {n} has {w}, which LC5 programs can't carry yet; take them off the part first")).collect()
}

/// The cut-off lines the writer puts in the set: both kinds, and only with some
/// length (a line from a point to itself has nothing to cut).
fn written_cut_lines(cuts: &[CutLine]) -> Vec<&CutLine> {
    let by = |kind| cuts.iter().filter(move |c| c.kind == kind && c.pts.iter().any(|q| dist(*q, c.pts[0]) > 1e-6));
    by(CutKind::Free).chain(by(CutKind::Remnant)).collect()
}

/// How far a written cut-off strays from its line (MAC-42: its ends run past the
/// sheet edge, so only the line it runs on is compared, not where it stops).
fn cut_line_stray(w: &[P], line: &CutLine, (sw, sh): (f64, f64), tol: f64) -> Option<f64> {
    if let [a, b] = line.pts[..] {
        let l = dist(a, b);
        let off = |p: &P| ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])).abs() / l;
        return w.iter().map(off).find(|d| *d > tol);
    }
    // A stepped cut-off written as a trim (BL86) starts and runs out past
    // the sheet edge along its end pieces, as a straight one does.
    let mut p = line.pts.clone();
    let n = p.len();
    if n >= 2 {
        let reach = adi_reach();
        let out = |q: P, from: P| {
            let l = dist(q, from).max(1e-9);
            [q[0] + (q[0] - from[0]) / l * reach, q[1] + (q[1] - from[1]) / l * reach]
        };
        if crate::blm::trim_side(p[0], sw, sh).is_some() {
            p[0] = out(p[0], p[1]);
        }
        if crate::blm::trim_side(p[n - 1], sw, sh).is_some() {
            p[n - 1] = out(p[n - 1], p[n - 2]);
        }
    }
    first_stray(w, &p, tol).map(|h| h.1)
}

/// How far past a sheet edge a trim's way in or run-out reaches (BL12, BL84).
fn adi_reach() -> f64 {
    let p = crate::blm::adi();
    p.trim_pos.max(p.trim_neg) + crate::blm::CUT_OFF_PAST
}

/// The sheet's size as the set's sheet program `main` states it (`R21`, `R22`).
fn sheet_size(main: &str) -> (f64, f64) {
    let val = |k: &str| main.lines().find_map(|l| l.trim().strip_prefix(k)).and_then(|v| v.trim().parse::<f64>().ok());
    (val("R21=").unwrap_or(f64::MAX), val("R22=").unwrap_or(f64::MAX))
}

/// For a straight cut-off with an end inside the sheet: how the written cut
/// misses that end — running past it or stopping short. None when it stops
/// there (or both ends are on the sheet edge, which it runs past, MAC-42).
fn stop_issue(written: &[Cut], line: &CutLine, (w, h): (f64, f64), tol: f64) -> Option<String> {
    let [a, b] = line.pts[..] else { return None };
    let inside = |p: P| p[0] > crate::blm::TRIM_EDGE_TOL && p[1] > crate::blm::TRIM_EDGE_TOL && p[0] < w && p[1] < h;
    let l = dist(a, b);
    if l < 1e-9 {
        return None;
    }
    for (from, end) in [(a, b), (b, a)] {
        if !inside(end) {
            continue;
        }
        // How far along from `from` past `end` the written points go.
        let u = [(end[0] - from[0]) / l, (end[1] - from[1]) / l];
        let reach = written.iter().flat_map(|c| c.pts.iter()).map(|p| (p[0] - end[0]) * u[0] + (p[1] - end[1]) * u[1]).fold(f64::MIN, f64::max);
        if reach > tol {
            return Some(format!("runs {reach:.2} mm past where it should stop, into the next remnant"));
        }
        if reach < -tol {
            return Some(format!("stops {:.2} mm short of the cut it should meet", -reach));
        }
    }
    None
}

/// Which of the parts that start where a written call starts the call is:
/// the first that `wrong` finds nothing against, else the first of them,
/// with what is wrong with it. Each is asked once at most.
fn pick_part(starts: &[usize], mut wrong: impl FnMut(usize) -> Option<String>) -> Option<(usize, Option<String>)> {
    let mut found = None;
    for &i in starts {
        let w = wrong(i);
        let matches = w.is_none();
        if matches || found.is_none() {
            found = Some((i, w));
        }
        if matches {
            break;
        }
    }
    found
}

/// Everything wrong with a written set, in shop terms. Empty = it cuts what
/// was planned. `marks`: the sheet's marks that belong to no part (BL87).
pub fn check_set(set: &BlmSet, parts: &[Part], sheet: &[Placed], plan: &SheetPlan, cuts: &[CutLine], marks: &[Vec<P>]) -> Vec<String> {
    let mut issues = unsupported(parts, sheet, plan);
    let tol = tolerance();
    let name_of = |i: usize| sheet.get(i).and_then(|pl| parts.get(pl.part)).map_or("?", |p| p.name.as_str());
    let main = set.spf.iter().find(|f| f.0.eq_ignore_ascii_case(&format!("{}.SPF", set.nest)));
    let Some((_, main)) = main else {
        issues.push("the set has no sheet program".into());
        return issues;
    };
    let mut planned: Vec<Option<Vec<Cut>>> = (0..sheet.len()).map(|i| Some(planned_paths(plan, i + 1)).filter(|p| !p.is_empty())).collect();
    let mut lines: Vec<Option<&CutLine>> = written_cut_lines(cuts).into_iter().map(Some).collect();
    let mut sheet_marks: Vec<Option<&Vec<P>>> = marks.iter().filter(|m| m.len() >= 2).map(Some).collect();
    let mut memo: HashMap<String, Vec<Cut>> = HashMap::new();
    let mut orig = ([0.0, 0.0], 0.0f64);
    for raw in main.lines() {
        let l = raw.trim();
        if let Some(a) = inside(l, "ORIG(") {
            match numbers(a, l) {
                Ok(v) if v.len() == 3 => orig = ([v[0], v[1]], v[2]),
                _ => issues.push(format!("can't read \"{l}\"")),
            }
            continue;
        }
        if !l.contains("CALL\"") {
            continue;
        }
        let stem = l.rsplit("_n_").next().unwrap_or("").trim_end_matches('"').trim_end_matches("_spf").to_uppercase();
        if !memo.contains_key(&stem) {
            let Some(file) = set.spf.iter().find(|f| f.0.to_uppercase() == format!("{stem}.SPF")) else {
                issues.push(format!("the sheet program calls {stem}, which isn't in the set"));
                continue;
            };
            match written_paths(&file.1) {
                Ok(p) => {
                    memo.insert(stem.clone(), p);
                }
                Err(e) => {
                    issues.push(format!("{stem}: {e}"));
                    memo.insert(stem.clone(), vec![]);
                    continue;
                }
            }
        }
        let (s, c) = orig.1.to_radians().sin_cos();
        let place = |p: &P| [orig.0[0] + p[0] * c - p[1] * s, orig.0[1] + p[0] * s + p[1] * c];
        let written: Vec<Cut> = memo[&stem].iter().map(|w| Cut { pts: w.pts.iter().map(place).collect(), comp: w.comp }).collect();
        let Some(first) = written.first().and_then(|w| w.pts.first()).copied() else { continue };
        // Which part this call is: one that starts there. Two parts can share
        // a start, so the one it fully matches wins.
        let fails = |want: &[Cut]| -> Option<String> {
            if want.len() != written.len() {
                return Some(format!("it is written with {} cuts, but {} are planned", written.len(), want.len()));
            }
            written.iter().zip(want).enumerate().find_map(|(k, (w, e))| compare(w, e, tol).map(|m| format!("cut {}: {m}", k + 1)))
        };
        // BL92: a call can make several parts, one after another, each
        // with its planned cuts.
        let fits = |want: &[Cut], got: &[Cut]| want.len() <= got.len() && got.iter().zip(want).all(|(w, e)| compare(w, e, tol).is_none());
        let (mut at, mut made) = (0, vec![]);
        while at < written.len() {
            let w0 = written[at].pts.first().copied().unwrap_or(first);
            let next = (0..planned.len()).find(|i| !made.contains(i) && planned[*i].as_ref().is_some_and(|e| dist(e[0].pts[0], w0) <= START_TOL && fits(e, &written[at..])));
            let Some(i) = next else { break };
            at += planned[i].as_ref().map_or(0, |e| e.len());
            made.push(i);
        }
        if made.len() > 1 && at == written.len() {
            for i in made {
                planned[i] = None;
            }
            continue;
        }
        let starts: Vec<usize> = (0..planned.len()).filter(|&i| planned[i].as_ref().is_some_and(|e| dist(e[0].pts[0], first) <= START_TOL)).collect();
        if let Some((i, wrong)) = pick_part(&starts, |i| fails(planned[i].as_deref().unwrap_or(&[]))) {
            if let Some(m) = wrong {
                issues.push(format!("part {} (sheet position {}): {m}", name_of(i), i + 1));
            }
            planned[i] = None;
            continue;
        }
        // Not a part: it must be the sheet's cut-off subprogram (BL86),
        // placed at its first line's start — or at that line's other end, for
        // a cut-off that stops on another and is written from its sheet-edge
        // end (BL40) — or as far before it as a straight cut-off runs past the
        // sheet edge (BL84). Each cut written in it is one planned line.
        let near = START_TOL + crate::blm::CUT_OFF_PAST;
        let size = sheet_size(main);
        let placed = |e: &CutLine| dist(e.pts[0], orig.0) <= near || (e.pts.len() == 2 && dist(e.pts[1], orig.0) <= near);
        // BL87: or at the start of the sheet's first own mark, written first.
        let at_mark = sheet_marks.first().copied().flatten().is_some_and(|m| dist(m[0], orig.0) <= START_TOL);
        if !at_mark && !lines.iter().any(|e| e.is_some_and(placed)) {
            issues.push(format!("the sheet program calls {stem} at X{:.1} Y{:.1}, which is no planned part or cut-off line", orig.0[0], orig.0[1]));
            continue;
        }
        for w in &written {
            let Some(w0) = w.pts.first().copied() else { continue };
            // One of the sheet's own marks (BL87), stroke for stroke.
            let same = |m: &Vec<P>| first_stray(&w.pts, m, tol).is_none() && first_stray(m, &w.pts, tol).is_none();
            if let Some(k) = sheet_marks.iter().position(|m| m.is_some_and(same)) {
                sheet_marks[k] = None;
                continue;
            }
            // The planned line it runs along, else the one it starts nearest.
            let on = lines.iter().position(|e| e.is_some_and(|e| cut_line_stray(&w.pts, e, size, tol).is_none()));
            let nearest = || {
                let gap = |e: &CutLine| e.pts.iter().map(|&q| dist(q, w0)).fold(f64::MAX, f64::min);
                lines.iter().enumerate().filter_map(|(k, e)| e.map(|e| (k, gap(e)))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(k, _)| k)
            };
            let Some(line) = on.or_else(nearest).and_then(|k| lines[k].take()) else {
                issues.push(format!("{stem} cuts a line from X{:.1} Y{:.1} that isn't a planned cut-off line", orig.0[0] + w0[0], orig.0[1] + w0[1]));
                continue;
            };
            let at = line.pts[0];
            if let Some(d) = cut_line_stray(&w.pts, line, size, tol) {
                issues.push(format!("the cut-off line from X{:.1} Y{:.1} is written {d:.2} mm off its planned line", at[0], at[1]));
            }
            // BL40: an end inside the sheet is where it meets another cut-off:
            // the cut must reach it and go no further, or it would cut into the
            // remnant on the other side.
            if let Some(m) = stop_issue(std::slice::from_ref(w), line, size, tol) {
                issues.push(format!("the cut-off line from X{:.1} Y{:.1} {m}", at[0], at[1]));
            }
            // Compensation would move it off the line the numbers show.
            if w.comp.is_some() {
                issues.push(format!("the cut-off line from X{:.1} Y{:.1} is written with compensation on", at[0], at[1]));
            }
        }
    }
    for (i, left) in planned.iter().enumerate() {
        if left.is_some() {
            issues.push(format!("part {} (sheet position {}) isn't in the sheet program", name_of(i), i + 1));
        }
    }
    for line in lines.iter().flatten() {
        issues.push(format!("the cut-off line from X{:.1} Y{:.1} isn't in the sheet program", line.pts[0][0], line.pts[0][1]));
    }
    for m in sheet_marks.iter().flatten() {
        issues.push(format!("the mark on the sheet from X{:.1} Y{:.1} isn't in the sheet program", m[0][0], m[0][1]));
    }
    issues
}

/// The refusal message for the operator.
pub fn refusal(sheet_no: usize, issues: &[String]) -> String {
    let shown: Vec<&str> = issues.iter().take(3).map(String::as_str).collect();
    let more = issues.len().saturating_sub(shown.len());
    let rest = if more > 0 { format!(" (and {more} more)") } else { String::new() };
    format!("The LC5 program for sheet {sheet_no} wouldn't cut what's planned, so nothing was exported: {}{rest}.", shown.join("; "))
}

// ---------------------------------------------------------------------------
// The ByStar Fiber laser's `.bvc` (BV59, BV60).
// ---------------------------------------------------------------------------

/// What one planned cut of a ByStar Fiber program should read back as: its
/// path from the pierce (lead-in, contour, overlap and lead-out), and the
/// commands around it the rules give (BV29–BV33), its joint markers at the
/// middles of its gaps, and every gap of its contour, which only a marked
/// pass may run through (BV63).
struct Want {
    cut: Cut,
    mode: i64,
    side: crate::bvc::Side,
    pierce: Option<String>,
    /// B038 off: a joint marker at each gap's middle, in order.
    markers: Vec<P>,
    /// Each gap's middle and how near a cut may pass it without cutting it.
    gaps: Vec<(P, f64)>,
}

/// Points around a circle of radius `r` about `c` from angle 0, ccw.
fn circle(c: P, r: f64) -> Vec<P> {
    (0..=72).map(|k| {
        let a = std::f64::consts::TAU * k as f64 / 72.0;
        [c[0] + r * a.cos(), c[1] + r * a.sin()]
    }).collect()
}

/// A part's planned cuts on the sheet, in its cut order (CO9), as the
/// ByStar Fiber rules say they are written.
fn bystar_wanted(plan: &SheetPlan, part_no: usize, post: &crate::bystar::Post) -> Vec<Want> {
    use crate::bvc::Side;
    let b036 = post.whole("B036");
    let mut out = vec![];
    for made in plan.part_order(part_no) {
        match made {
            Made::Path(j) => {
                let mut p = plan.paths[j].pts.clone();
                p.dedup_by(|a, b| same(a, b));
                // BV40, BV55: a point mark, a circle or a tiny cut.
                if let [c] = p[..] {
                    let dia = post.num("B013") * post.unit;
                    if post.num("B013") > post.tol {
                        let r = dia / 2.0;
                        let mut pts = vec![c];
                        pts.extend(circle(c, r));
                        let comp = (!post.on("B031")).then_some("Right");
                        out.push(Want { cut: Cut { pts, comp }, mode: if post.on("B033") { 2 } else { 3 }, side: Side::Unknown, pierce: post.pierce(0, true), markers: vec![], gaps: vec![] });
                    } else {
                        let pts = vec![c, [c[0] - 0.05 * post.unit, c[1]]];
                        out.push(Want { cut: Cut { pts, comp: None }, mode: 0, side: Side::Interior, pierce: Some("Fine".into()), markers: vec![], gaps: vec![] });
                    }
                    continue;
                }
                if p.len() < 2 {
                    continue;
                }
                // BV31, BV33, BV65: B036 engraving is uncompensated, Interior
                // and pierced Fine (2: Normal).
                if b036 != 0 {
                    let pierce = Some(if b036 == 2 { "Normal" } else { "Fine" }.to_string());
                    out.push(Want { cut: Cut { pts: p, comp: None }, mode: 2, side: Side::Interior, pierce, markers: vec![], gaps: vec![] });
                    continue;
                }
                let bracket = post.on("B024");
                let pierce = if bracket || post.on("B044") || post.on("X003") { post.pierce(0, true) } else { None };
                let comp = (!post.on("B031")).then_some("Right");
                out.push(Want { cut: Cut { pts: p, comp }, mode: 2, side: Side::Unknown, pierce, markers: vec![], gaps: vec![] });
            }
            Made::Contour(k) if plan.contours[k].punch.is_none() => {
                let c = &plan.contours[k];
                let Some(body) = closed_body(c) else { continue };
                // A lead-in of no length is none.
                let leads_in = |l: &[P]| l.iter().any(|q| !same(q, &l[0]));
                let lead = leads_in(&c.lead_path);
                let marking = post.is_marking(c.quality);
                let left = c.comp.word().is_some_and(|w| w.0 == crate::kerf::Side::Left);
                let new_marking = marking && b036 != 0;
                let comp = if new_marking || (marking && post.on("B031")) { None } else { Some(if left { "Left" } else { "Right" }) };
                let side = if new_marking { Side::Interior } else if marking { Side::Unknown } else if c.inner { Side::Interior } else { Side::Exterior };
                let pierce_of = |starts_with_lead: bool| {
                    if !(starts_with_lead || post.on("B024") || post.on("B044") || post.on("X003") || new_marking) {
                        None
                    } else if new_marking {
                        Some(if b036 == 2 { "Normal" } else { "Fine" }.to_string())
                    } else {
                        post.pierce(c.quality, marking)
                    }
                };
                // BV63: each gap's middle; a cut may come no nearer than a
                // quarter of the gap without cutting it.
                let gaps: Vec<(P, f64)> = c.joints.iter().map(|j| (crate::cnc::point_at(&c.points, (j.0 + j.1) / 2.0), ((j.1 - j.0) / 4.0).min(tolerance()))).collect();
                let mode = post.mode(c.quality);
                let led = crate::cnc::joints_have_leads(c);
                if led || (!c.joints.is_empty() && post.on("B038")) {
                    // B038: a cut-out per beam run, each later one started
                    // like a contour without a lead-in (BV48); so with joint
                    // leads, each started on its own lead-in (BV63).
                    for (n, run) in crate::cnc::beam_runs(c).into_iter().enumerate() {
                        let lead = if n == 0 { lead } else { c.joint_leads.get(n - 1).is_some_and(|l| leads_in(&l.1)) };
                        let mut run = run;
                        run.dedup_by(|a, b| same(a, b));
                        out.push(Want { cut: Cut { pts: run, comp }, mode, side, pierce: pierce_of(lead), markers: vec![], gaps: gaps.clone() });
                    }
                    continue;
                }
                let mut p = if lead { c.lead_path.clone() } else { vec![] };
                p.extend(body);
                p.extend(crate::cnc::overlap_run(&c.points, c.overlap));
                p.extend(c.lead_out_path.iter().skip(1).copied());
                p.dedup_by(|a, b| same(a, b));
                let mut order: Vec<&(f64, f64)> = c.joints.iter().collect();
                order.sort_by(|a, b| a.0.total_cmp(&b.0));
                let markers = order.iter().map(|j| crate::cnc::point_at(&c.points, (j.0 + j.1) / 2.0)).collect();
                out.push(Want { cut: Cut { pts: p, comp }, mode, side, pierce: pierce_of(lead), markers, gaps });
            }
            Made::Contour(_) => {}
        }
    }
    out
}

/// The points of path `p` from `s0` to `s1` mm along it.
fn stretch(p: &[P], s0: f64, s1: f64) -> Vec<P> {
    let at = |s: f64| along(p, { let l: f64 = p.windows(2).map(|w| dist(w[0], w[1])).sum(); if l > 0.0 { (s / l).clamp(0.0, 1.0) } else { 0.0 } });
    let mut out = vec![at(s0)];
    let mut gone = 0.0;
    for w in p.windows(2) {
        gone += dist(w[0], w[1]);
        if gone > s0 + 1e-9 && gone < s1 - 1e-9 {
            out.push(w[1]);
        }
    }
    out.push(at(s1));
    out.dedup_by(|a, b| dist(*a, *b) < 1e-9);
    out
}

/// The first point where written path `w` goes back over planned path `e`
/// or skips part of it (#127 review, rounds 3 and 4). `w` is walked half a
/// millimetre at a time. For each point the walk keeps every place along `e`
/// (as intervals of distance along it) the point may be at: within `tol` of
/// `e`, not before the furthest place every earlier point had to have
/// reached, and at most its step plus twice `tol` past where the point before
/// it could be. A walk with no place left, or one that ends short of the
/// plan's end by more than twice `tol`, is out of order. So a stretch is cut
/// again (back more than twice `tol`), or a part of the plan skipped, and
/// near segments of a tiny feature never strand it: every candidate is kept.
fn out_of_order(w: &[P], e: &[P], tol: f64) -> Option<P> {
    if w.len() < 2 || e.len() < 2 {
        return None;
    }
    let mut cum = vec![0.0];
    for s in e.windows(2) {
        cum.push(cum[cum.len() - 1] + dist(s[0], s[1]));
    }
    let total = cum[cum.len() - 1];
    let near = Near::new(e, tol);
    // The places along `e` within `tol` of `q`, as sorted, merged intervals.
    let places = |q: P| -> Vec<(f64, f64)> {
        let mut v: Vec<(f64, f64)> = vec![];
        for &j in near.list(q) {
            let j = j as usize;
            let (a, b) = (e[j], e[j + 1]);
            let dd = [b[0] - a[0], b[1] - a[1]];
            let l2 = dd[0] * dd[0] + dd[1] * dd[1];
            let f = [a[0] - q[0], a[1] - q[1]];
            let c = f[0] * f[0] + f[1] * f[1] - (tol + 1e-9) * (tol + 1e-9);
            if l2 == 0.0 {
                if c <= 0.0 {
                    v.push((cum[j], cum[j]));
                }
                continue;
            }
            // |a + t·d − q|² ≤ tol²: a quadratic in t.
            let bq = f[0] * dd[0] + f[1] * dd[1];
            let disc = bq * bq - l2 * c;
            if disc < 0.0 {
                continue;
            }
            let r = disc.sqrt();
            let (t0, t1) = (((-bq - r) / l2).max(0.0), ((-bq + r) / l2).min(1.0));
            if t0 <= t1 {
                let l = l2.sqrt();
                v.push((cum[j] + t0 * l, cum[j] + t1 * l));
            }
        }
        merge(v)
    };
    let mut pts = vec![w[0]];
    for s in w.windows(2) {
        let n = (dist(s[0], s[1]) / 0.5).ceil().max(1.0) as usize;
        pts.extend((1..=n).map(|k| {
            let f = k as f64 / n as f64;
            [s[0][0] + (s[1][0] - s[0][0]) * f, s[0][1] + (s[1][1] - s[0][1]) * f]
        }));
    }
    // The written path starts where the plan does.
    let mut set: Vec<(f64, f64)> = places(pts[0]).into_iter().filter_map(|(a, b)| (a <= 2.0 * tol).then_some((a, b.min(2.0 * tol)))).collect();
    if set.is_empty() {
        return Some(pts[0]);
    }
    // Every place a point may be is at least here: the furthest any earlier
    // point had to have reached (no creeping back step by step).
    let mut floor = set[0].0;
    for k in 1..pts.len() {
        let step = dist(pts[k], pts[k - 1]);
        let reach: Vec<(f64, f64)> = merge(set.iter().map(|&(a, b)| (a.max(floor), b + step + 2.0 * tol)).collect());
        let here = places(pts[k]);
        let mut next = vec![];
        for &(a, b) in &here {
            for &(c, d) in &reach {
                let (lo, hi) = (a.max(c), b.min(d));
                if lo <= hi {
                    next.push((lo, hi));
                }
            }
        }
        set = merge(next);
        let Some(&(lo, _)) = set.first() else { return Some(pts[k]) };
        floor = floor.max(lo);
    }
    // And it ends where the plan does.
    if set.last().is_none_or(|x| x.1 < total - 2.0 * tol) {
        return pts.last().copied();
    }
    None
}

/// Intervals sorted and joined where they touch.
fn merge(mut v: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = vec![];
    for (a, b) in v {
        match out.last_mut() {
            Some(l) if a <= l.1 + 1e-9 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// How many times a path passes within `r` of `g`. Two moves that both
/// come near are one pass only when the point they share is near too: a cut
/// that leaves the gap and comes back through it passes it again (S1).
fn passes(path: &[P], g: P, r: f64) -> usize {
    let near = |a: P, b: P| dist(g, closest(g, a, b)) <= r;
    let mut n = 0;
    let mut was = false;
    for w in path.windows(2) {
        let now = near(w[0], w[1]);
        if now && !(was && dist(w[0], g) <= r) {
            n += 1;
        }
        was = now;
    }
    if path.len() == 1 && dist(path[0], g) <= r {
        n = 1;
    }
    n
}

/// A cut as read from the `.bvc`, on the sheet: its whole path from where it
/// starts (the pierce, or the cut-out's start), leads included.
fn bystar_read(c: &crate::bvc::Cut, place: &dyn Fn(P) -> P) -> (Cut, Option<i64>) {
    use crate::bvc::Correction;
    let mut pts: Vec<P> = vec![];
    for path in [c.lead_in.as_ref(), Some(&c.path), c.lead_out.as_ref()].into_iter().flatten() {
        for q in path.points() {
            let q = place(q);
            if pts.last().is_none_or(|l: &P| dist(*l, q) > 1e-6) {
                pts.push(q);
            }
        }
    }
    let comp = match c.correction {
        Correction::Left => Some("Left"),
        Correction::Right => Some("Right"),
        Correction::None => None,
    };
    (Cut { pts, comp }, c.mode)
}

/// One sheet of a ByStar Fiber write, for the read-back.
pub struct BystarSheet<'a> {
    pub sheet_no: usize,
    pub parts: &'a [Part],
    pub sheet: &'a [Placed],
    pub spec: &'a crate::nest::SheetSpec,
    pub plan: &'a SheetPlan,
    /// Its remnant and free cut lines (BV64).
    pub cuts: &'a [CutLine],
    /// The remnants it would store (X008's remnant sheets, BV71).
    pub remnants: &'a [crate::stock::Outline],
    /// How many times it is cut (SR1; 0 and 1 both mean once).
    pub runs: usize,
}

/// The first point of a cut (placed with `place`) the head runs off the
/// sheet with the height sensor on (BV37, BV64): `entry` is the sensor as
/// the subprogram had it before the cut.
fn sensor_off_sheet(c: &crate::bvc::Cut, place: &dyn Fn(P) -> P, entry: bool, w: f64, h: f64, tol: f64) -> Option<P> {
    let off = |q: P| q[0] < -tol || q[1] < -tol || q[0] > w + tol || q[1] > h + tol;
    let mut on = c.sensor.unwrap_or(entry);
    if let Some(l) = &c.lead_in {
        if let Some(q) = l.points().into_iter().map(place).find(|q| on && off(*q)) {
            return Some(q);
        }
    }
    let mut e = 0;
    let mut pts = c.path.points();
    if let Some(l) = &c.lead_out {
        pts.extend(l.points().into_iter().skip(1));
    }
    for q in pts {
        if on && off(place(q)) {
            return Some(place(q));
        }
        while e < c.sensing.len() && dist(c.sensing[e].0, q) < 1e-6 {
            on = c.sensing[e].1;
            e += 1;
        }
    }
    None
}

/// BV64: what's wrong with the written cut-off subprogram (its cuts on the
/// sheet) against the sheet's planned cut lines: every written cut lies on a
/// planned line or runs on straight past its end by at most B003; every line
/// is cut end to end, and past each end on the sheet's edge by B003; its
/// first cut is pierced (unless it starts inside the sheet without B025),
/// every further one pierced no-time where the first was; every cut runs
/// Exterior, compensated Right, in the cut-off mode, and ends with a head lift.
fn cutoff_issues(label: &str, written: &[(Cut, &crate::bvc::Cut)], place: &dyn Fn(P) -> P, lines: &[&CutLine], spec: &crate::nest::SheetSpec, post: &crate::bystar::Post) -> Vec<String> {
    use crate::bvc::{Correction, Piercing, Side};
    let tol = tolerance();
    let mut issues = vec![];
    let b003 = post.whole("B003").max(0) as f64 * post.unit;
    let near_edge = |q: P, by: f64| q[0] <= by || q[1] <= by || q[0] >= spec.w - by || q[1] >= spec.h - by;
    let q = if post.num("B045") > 0.5 { post.num("B045").trunc() as usize } else { 1 };
    let mode = post.mode(q);
    // Each line with its straight run-ons past both ends.
    let ext = |a: P, b: P| {
        let l = dist(a, b);
        [b[0] + (b[0] - a[0]) / l * b003, b[1] + (b[1] - a[1]) / l * b003]
    };
    let mut allowed: Vec<(Vec<P>, Vec<P>)> = vec![];
    for l in lines {
        let mut p = l.pts.clone();
        p.dedup_by(|a, b| dist(*a, *b) < 1e-9);
        let n = p.len();
        let (s, e) = (ext(p[1], p[0]), ext(p[n - 2], p[n - 1]));
        // What must be cut: the line, and past each end on an edge.
        let mut must = p.clone();
        if near_edge(p[0], tol) {
            must.insert(0, s);
        }
        if near_edge(p[n - 1], tol) {
            must.push(e);
        }
        let mut may = p;
        may.insert(0, s);
        may.push(e);
        allowed.push((may, must));
    }
    let mut mine: Vec<Vec<usize>> = vec![vec![]; lines.len()];
    for (k, (w, _)) in written.iter().enumerate() {
        match allowed.iter().position(|(may, _)| first_stray(&w.pts, may, tol).is_none()) {
            Some(i) => mine[i].push(k),
            None => issues.push(format!("{label}: a cut-off cut from X{:.1} Y{:.1} runs off every planned cut-off line", w.pts[0][0], w.pts[0][1])),
        }
    }
    for (i, l) in lines.iter().enumerate() {
        let at = format!("{label}: the cut-off line from X{:.1} Y{:.1}", l.pts[0][0], l.pts[0][1]);
        let cuts: Vec<&(Cut, &crate::bvc::Cut)> = mine[i].iter().map(|&k| &written[k]).collect();
        if cuts.is_empty() {
            issues.push(format!("{at} isn't in the cut program"));
            continue;
        }
        // Cut end to end, and past each end on an edge.
        let must = &allowed[i].1;
        let total: f64 = must.windows(2).map(|w| dist(w[0], w[1])).sum();
        let n = (total / 0.5).ceil().max(1.0) as usize;
        let nears: Vec<Near> = cuts.iter().filter(|c| c.0.pts.len() >= 2).map(|c| Near::new(&c.0.pts, tol)).collect();
        if let Some(gap) = (0..=n).map(|k| along(must, k as f64 / n as f64)).find(|q| !nears.iter().any(|nr| nr.within(*q, tol))) {
            issues.push(format!("{at} isn't cut near X{:.1} Y{:.1}: it would miss the sheet's edge or leave part of the line uncut", gap[0], gap[1]));
        }
        let d = (post.whole("B004") + post.whole("B005")).max(0) as f64 * post.unit;
        let starts_inside = !near_edge(l.pts[0], d + post.tol);
        // S2, BV38, BV49: where every pierce of this line must be, worked out
        // here on its own: its start when it starts inside; else where it
        // first comes B004 + B005 inside the sheet, or a quarter of the way
        // along when that isn't in its first half.
        let mut line = l.pts.clone();
        line.dedup_by(|a, b| dist(*a, *b) < 1e-9);
        let len: f64 = line.windows(2).map(|w| dist(w[0], w[1])).sum();
        let s_p = if starts_inside {
            0.0
        } else {
            let (lo, hi) = ([d, d], [spec.w - d, spec.h - d]);
            let mut gone = 0.0;
            let mut s_in: Option<f64> = None;
            for w in line.windows(2) {
                let (mut t0, mut t1) = (0.0f64, 1.0f64);
                for k in 0..2 {
                    let dk = w[1][k] - w[0][k];
                    if dk.abs() < 1e-12 {
                        if w[0][k] < lo[k] - 1e-9 || w[0][k] > hi[k] + 1e-9 {
                            t0 = 2.0;
                        }
                    } else {
                        let (u, v) = ((lo[k] - w[0][k]) / dk, (hi[k] - w[0][k]) / dk);
                        t0 = t0.max(u.min(v));
                        t1 = t1.min(u.max(v));
                    }
                }
                if t0 <= t1 + 1e-12 {
                    s_in = Some(gone + t0 * dist(w[0], w[1]));
                    break;
                }
                gone += dist(w[0], w[1]);
            }
            match s_in {
                Some(s) if s <= len / 2.0 => s,
                _ => len / 4.0,
            }
        };
        let pierce_at = along(&line, if len > 0.0 { s_p / len } else { 0.0 });
        // The pieces BV38 cuts, in order: back from the pierce to the start
        // and B003 past it (when it starts on an edge and there is anything
        // to cut back), then on from the pierce to the end and B003 past a
        // far end on an edge. Each written piece is compared with its own,
        // so a piece cut twice is one too many (#127 review).
        let nl = line.len();
        let mut pieces: Vec<Vec<P>> = vec![];
        if !starts_inside && (s_p > 1e-9 || b003 > 0.0) {
            let mut back: Vec<P> = stretch(&line, 0.0, s_p).into_iter().rev().collect();
            if b003 > 0.0 {
                back.push(ext(line[1], line[0]));
            }
            pieces.push(back);
        }
        let mut far = stretch(&line, s_p, len);
        if b003 > 0.0 && near_edge(line[nl - 1], post.tol) {
            far.push(ext(line[nl - 2], line[nl - 1]));
        }
        pieces.push(far);
        if cuts.len() != pieces.len() {
            issues.push(format!("{at} is cut in {} piece(s) where BV38 cuts it in {}, so part of it would be cut again", cuts.len(), pieces.len()));
        } else {
            for (k, ((w, _), want)) in cuts.iter().zip(&pieces).enumerate() {
                let (a, b) = (w.pts[0], w.pts[w.pts.len() - 1]);
                let off = first_stray(&w.pts, want, tol).or_else(|| first_stray(want, &w.pts, tol)).map(|x| x.0).or_else(|| out_of_order(&w.pts, want, tol));
                if let Some(q) = off.or((dist(a, want[0]) > tol).then_some(a)).or((dist(b, want[want.len() - 1]) > tol).then_some(b)) {
                    issues.push(format!("{at}: its piece {} isn't the one BV38 plans near X{:.1} Y{:.1}", k + 1, q[0], q[1]));
                }
            }
        }
        let first_pierce = post.pierce(q, false);
        for (k, (_, raw)) in cuts.iter().enumerate() {
            // BV33: no first pierce for a line starting inside without B025,
            // nor when the table's pierce is empty (S5); a re-pierce always.
            let want = if k > 0 { 1 } else if (starts_inside && !post.on("B025")) || first_pierce.is_none() { 0 } else { 1 };
            if raw.pierces.len() != want {
                issues.push(format!("{at} is pierced {} time(s) in its cut {} where {want} is planned", raw.pierces.len(), k + 1));
                continue;
            }
            for (p0, _) in &raw.pierces {
                let p0 = place(*p0);
                if dist(p0, pierce_at) > tol {
                    issues.push(format!("{at} is pierced at X{:.1} Y{:.1} where BV38 pierces it at X{:.1} Y{:.1}", p0[0], p0[1], pierce_at[0], pierce_at[1]));
                }
            }
            if want == 1 {
                let how = raw.pierce.map(|p| p.1);
                let ok = if k == 0 { how.map(|h| format!("{h:?}")) == first_pierce } else { how == Some(Piercing::NoTime) };
                if !ok {
                    issues.push(format!("{at}: its cut {} is pierced {:?} where {} is planned", k + 1, how, if k == 0 { "the cut-off's pierce (BV33)" } else { "a no-time pierce (BV38)" }));
                }
            }
            if raw.mode != Some(mode) || raw.modes.iter().any(|m| *m != Some(mode)) {
                issues.push(format!("{at} is cut in operation mode {:?} where {mode} is planned", raw.mode));
            }
            if raw.correction != Correction::Right || raw.corrections.iter().any(|c| *c != Correction::Right) {
                issues.push(format!("{at} is cut with compensation {:?} where Right is planned (BV31)", raw.correction));
            }
            if raw.side != Side::Exterior {
                issues.push(format!("{at} is written {:?} where Exterior is planned", raw.side));
            }
            if !raw.lift {
                issues.push(format!("{at}: its cut {} isn't followed by a head lift", k + 1));
            }
            if !raw.joints.is_empty() {
                issues.push(format!("{at} has micro-joint(s) the plan doesn't have"));
            }
        }
    }
    issues
}

/// A closed contour as the job file draws it (`shape`, points along it) is
/// the part's ring: the same path in order, starting anywhere on it and
/// running either way (BV71). Each point of each within `tol` of the other
/// path (segments compared, `first_stray`) and the shape walked in order
/// along the ring from where it starts (`out_of_order`).
fn same_ring(shape: &[P], ring: &[P], tol: f64) -> bool {
    if shape.len() < 2 || ring.len() < 2 {
        return shape.len() == ring.len();
    }
    let mut closed = ring.to_vec();
    closed.push(ring[0]);
    if first_stray(shape, &closed, tol).is_some() || first_stray(&closed, shape, tol).is_some() {
        return false;
    }
    // The ring from the point nearest the shape's start, round to it again.
    let from = |c: &[P]| -> Vec<P> {
        let s0 = shape[0];
        let (mut best, mut at, mut q) = (f64::MAX, 0, c[0]);
        for (i, w) in c.windows(2).enumerate() {
            let p = closest(s0, w[0], w[1]);
            if dist(p, s0) < best {
                (best, at, q) = (dist(p, s0), i, p);
            }
        }
        let mut v = vec![q];
        v.extend_from_slice(&c[at + 1..]);
        v.extend_from_slice(&c[1..=at]);
        v.push(q);
        v
    };
    let back: Vec<P> = closed.iter().rev().copied().collect();
    [from(&closed), from(&back)].iter().any(|e| out_of_order(shape, e, tol).is_none())
}

/// BV71: the full job file (X008) read back against the plan: every part
/// the file lists with its size and its outline and holes (each within the
/// read-back tolerance of the part's own, both ways, in order), each nest's
/// sheet margins and remnant sheets (the rectangle around what each remnant
/// line cuts off).
fn full_job_file(file: &str, job: &crate::bvc::JobInfo, in_it: &[usize], nests: &[(String, Vec<usize>)], sheets: &[BystarSheet]) -> Vec<String> {
    let mut issues = vec![];
    let tol = tolerance();
    let Some(parts) = sheets.first().map(|s| s.parts) else { return issues };
    for pi in &job.parts {
        let Some(part) = usize::try_from(pi.id - 1).ok().and_then(|i| parts.get(i)) else {
            issues.push(format!("{file}: its job file lists part id {}, which isn't one of the job's parts", pi.id));
            continue;
        };
        let (w, h) = part.bbox();
        match pi.size {
            Some(s) if (s[0] - w).abs() <= 0.001 && (s[1] - h).abs() <= 0.001 => {}
            s => issues.push(format!("{file}: its job file gives part {} the size {s:?}, but it is {w} × {h} mm", part.name)),
        }
        let g = part.geometry();
        let rings: Vec<&Vec<P>> = std::iter::once(&g.outline).chain(g.holes.iter()).collect();
        if rings.len() != pi.shapes.len() {
            issues.push(format!("{file}: its job file draws part {} with {} contour(s), but it has {}", part.name, pi.shapes.len(), rings.len()));
            continue;
        }
        for (k, (ring, shape)) in rings.iter().zip(&pi.shapes).enumerate() {
            if !same_ring(shape, ring, tol) {
                issues.push(format!("{file}: its job file draws contour {} of part {} away from its shape", k + 1, part.name));
            }
        }
    }
    for &n in in_it {
        let (name, ks) = &nests[n];
        let Some(s) = ks.first().and_then(|&k| sheets.get(k)) else { continue };
        let Some(plan) = job.plans.iter().find(|p| p.name == *name) else { continue };
        let m = job.materials.iter().find(|m| m.id == plan.material_id).and_then(|m| m.margins);
        if m.is_none_or(|m| m.iter().any(|v| (v - s.spec.margin).abs() > 0.001)) {
            issues.push(format!("nest {name}: its job file gives the sheet margins {m:?}, but they are {} mm", s.spec.margin));
        }
        // The remnants the job stores, each a rectangle the file must list
        // (in any order): its box, and as much area as the box.
        let mut left: Vec<[f64; 4]> = plan.remnants.clone();
        let mut same = left.len() == s.remnants.len();
        for o in s.remnants.iter() {
            let b = crate::nest::bbox_of(&o.outer);
            let (lo, hi) = ([b[0], b[1]], [b[2], b[3]]);
            // The listed rectangle is the stored remnant's box, and the
            // remnant fills it: every point of its outline on the box's edges
            // and as much area (BV71, 0.01 mm).
            // Every segment of the outline (the closing one too) along one
            // of the box's edges: both its ends on that edge.
            let n = o.outer.len();
            let along = |p: P, q: P| [(0, lo[0]), (0, hi[0]), (1, lo[1]), (1, hi[1])].iter().any(|&(k, v)| (p[k] - v).abs() <= 0.01 && (q[k] - v).abs() <= 0.01);
            let filled = o.holes.is_empty() && n >= 4 && (0..n).all(|i| along(o.outer[i], o.outer[(i + 1) % n])) && ((hi[0] - lo[0]) * (hi[1] - lo[1]) - o.area_mm2()).abs() <= 0.02 * ((hi[0] - lo[0]) + (hi[1] - lo[1]));
            let fits = |r: &[f64; 4]| filled && (r[0] - lo[0]).abs() <= 0.001 && (r[1] - lo[1]).abs() <= 0.001 && (r[0] + r[2] - hi[0]).abs() <= 0.001 && (r[1] + r[3] - hi[1]).abs() <= 0.001;
            match left.iter().position(fits) {
                Some(i) => {
                    left.remove(i);
                }
                None => same = false,
            }
        }
        let want: Vec<String> = s.remnants.iter().map(|o| format!("{:.0} × {:.0}", o.size().0, o.size().1)).collect();
        if !same {
            issues.push(format!("nest {name}: its job file lists the remnant sheets {:?}, but the job stores {} remnant(s) ({})", plan.remnants, s.remnants.len(), want.join(", ")));
        }
    }
    issues
}

/// BV59, BV60: read every `.bvc` of a write back with the reader (`bvc.rs`,
/// which shares nothing with the writer) and compare it with the plan: each
/// nest's sheet, run count and thickness, and every part's every cut with
/// its planned path both ways, the compensation and operation mode in force
/// while it runs, its cut-out side and pierce; each planned sheet once (every
/// sheet of a folded nest compared); the height sensor through the calls
/// (BV37); no command the plan doesn't have. `files` are the `.bvc` files as they will be written
/// (name, bytes, the nests in it); `nests` are (program name, the sheets it
/// cuts). Empty = they cut the plan.
pub fn check_bvc(files: &[(String, Vec<u8>, Vec<usize>)], nests: &[(String, Vec<usize>)], sheets: &[BystarSheet], thickness: f64, post: &crate::bystar::Post) -> Vec<String> {
    use crate::bvc::Piercing;
    let tol = tolerance();
    let mut issues = vec![];
    // Every planned sheet is cut by exactly one nest (its run count is
    // checked against the sheets that nest stands for, each compared below).
    let mut seen = vec![0usize; sheets.len()];
    for (_, _, in_it) in files {
        for &n in in_it {
            for &k in nests.get(n).map_or(&[][..], |x| x.1.as_slice()) {
                if let Some(c) = seen.get_mut(k) {
                    *c += 1;
                }
            }
        }
    }
    for (k, c) in seen.iter().enumerate() {
        if *c != 1 {
            issues.push(format!("sheet {} is in {c} nest(s) of the files, not one", sheets[k].sheet_no));
        }
    }
    for (file, bytes, in_it) in files {
        let read = match crate::bvc::read(bytes) {
            Ok(r) => r,
            Err(e) => {
                issues.push(format!("{file} doesn't read back: {e}"));
                continue;
            }
        };
        if (read.job.thickness - thickness).abs() > 0.001 {
            issues.push(format!("{file}: its job file says the sheets are {} mm thick, but they are {thickness} mm", read.job.thickness));
        }
        // BV72: X009's preview picture beside each nest's cut program.
        if post.on("X009") {
            let entries = crate::progimport::read_zip(bytes).unwrap_or_default();
            for &n in in_it {
                let want = format!("{}.png", nests[n].0).to_lowercase();
                if !entries.iter().any(|e| e.0.to_lowercase() == want && e.1.starts_with(b"\x89PNG\r\n\x1a\n")) {
                    issues.push(format!("{file}: nest {} has no preview picture", nests[n].0));
                }
            }
        }
        // BV71: X008's full job file: each part's size and shape, each
        // sheet's margins and each nest's remnant sheets as planned.
        if post.on("X008") {
            issues.extend(full_job_file(file, &read.job, in_it, nests, sheets));
        }
        for &n in in_it {
            let (name, ks) = &nests[n];
            let Some(nest) = read.nests.iter().find(|x| x.plan.name == *name) else {
                issues.push(format!("{file}: nest {name} isn't in its job file"));
                continue;
            };
            // SR1: each sheet as often as it is cut.
            let runs: usize = ks.iter().map(|&k| sheets.get(k).map_or(1, |s| s.runs.max(1))).sum();
            if nest.plan.multiplicity != runs as i64 {
                issues.push(format!("nest {name} is run {} time(s), but its {} identical sheet(s) are planned to be cut {runs} time(s)", nest.plan.multiplicity, ks.len()));
            }
            let p = &nest.program;
            // Commands the reader skipped or passed over: none is planned
            // (the main program's clamps aside).
            for (what, m) in [("unknown", &p.unknown), ("not read", &p.unread), ("not planned", &p.passed)] {
                for (c, count) in m {
                    issues.push(format!("nest {name}: {count} {c} command(s) ({what})"));
                }
            }
            // The main program sets up the clamps once (BV23), nothing else.
            for (c, count) in p.main_passed.iter().filter(|(c, n)| !(c.as_str() == "SetClamps Value=Off" && **n == 1)) {
                issues.push(format!("nest {name}: {count} {c} command(s) in the main program (not planned)"));
            }
            if p.stray_pierces > 0 {
                issues.push(format!("nest {name}: {} pierce(s) no cut follows", p.stray_pierces));
            }
            // BV64: a head lift only right after a cut-off cut (each checked
            // with its cut); any other is one the plan doesn't have.
            let kept: usize = p.subs.iter().map(|s| s.cuts.iter().filter(|c| c.lift).count()).sum();
            if p.lifts != kept {
                issues.push(format!("nest {name}: {} head lift(s) (ExecHighPositioning) the plan doesn't have", p.lifts.abs_diff(kept)));
            }
            // BV59: each sheet the nest stands for is compared with it.
            for &k in ks {
                let Some(s) = sheets.get(k) else { continue };
                let label = format!("sheet {}", s.sheet_no);
                if (p.sheet[0] - s.spec.w).abs() > 0.001 || (p.sheet[1] - s.spec.h).abs() > 0.001 {
                    issues.push(format!("{label}: the program's sheet reads {:.3} × {:.3} mm, the plan's is {} × {} mm", p.sheet[0], p.sheet[1], s.spec.w, s.spec.h));
                }
                if (p.thickness - thickness).abs() > 0.001 {
                    issues.push(format!("{label}: the program's thickness reads {:.3} mm, the sheet is {thickness} mm", p.thickness));
                }
                let name_of = |i: usize| s.sheet.get(i).and_then(|pl| s.parts.get(pl.part)).map_or("?", |p| p.name.as_str());
                let mut planned: Vec<Option<Vec<Want>>> = (0..s.sheet.len()).map(|i| Some(bystar_wanted(s.plan, i + 1, post)).filter(|w| !w.is_empty())).collect();
                // BV37: the height sensor as the calls leave it, from off.
                let mut sensor = false;
                let lines = crate::bystar::cut_lines_in_order(s.cuts);
                let mut lines_done = lines.is_empty();
                for call in &p.calls {
                    let sub = &p.subs[call.sub];
                    let (sn, cs) = call.rotation.to_radians().sin_cos();
                    let place = move |q: P| [call.x + q[0] * cs - q[1] * sn, call.y + q[0] * sn + q[1] * cs];
                    let entry = sensor;
                    sensor = sub.sensor_end.unwrap_or(entry);
                    let mode = post.sensor_mode();
                    for c in sub.cuts.iter().filter(|_| mode != 2) {
                        // At each pierce (S9: every one), else where the cut-out starts.
                        let start = (c.lead_in.as_ref().map_or(c.path.start, |l| l.start), c.sensor);
                        let at_each: Vec<(P, Option<bool>)> = if c.pierces.is_empty() { vec![start] } else { c.pierces.clone() };
                        for (q, state) in at_each {
                            let on = state.unwrap_or(entry);
                            let at = place(q);
                            let inside = at[0] > post.tol && at[1] > post.tol && at[0] < s.spec.w - post.tol && at[1] < s.spec.h - post.tol;
                            let exempt = mode == 1 && c.mode == Some(2);
                            // BV38: a cut-off's no-time re-pierce comes after the
                            // sequence's own `SetSensingSensor On`, on the start
                            // edge when B004 + B005 is 0 (S4); the cut-off check
                            // keeps the sensor off past the sheet.
                            let re_pierce = c.lift && c.pierce.is_some_and(|p| p.1 == Piercing::NoTime) && on && !inside;
                            if inside != on && !(exempt && inside) && !re_pierce {
                                issues.push(format!("{label}: the height sensor is {} at the pierce at X{:.1} Y{:.1}, {} the sheet (BV37)", if on { "on" } else { "off" }, at[0], at[1], if inside { "inside" } else { "on the edge of" }));
                            }
                        }
                    }
                    // BV64: never on while the head is off the sheet.
                    let mut on_in = entry;
                    for c in &sub.cuts {
                        if let Some(q) = sensor_off_sheet(c, &place, on_in, s.spec.w, s.spec.h, post.tol) {
                            issues.push(format!("{label}: the height sensor is on off the sheet at X{:.1} Y{:.1}", q[0], q[1]));
                        }
                        on_in = c.sensing.last().map_or(c.sensor.unwrap_or(on_in), |e| e.1);
                    }
                    let written: Vec<(Cut, &crate::bvc::Cut)> = sub.cuts.iter().map(|c| (bystar_read(c, &place).0, c)).collect();
                    let Some(first) = written.first().and_then(|w| w.0.pts.first()).copied() else {
                        issues.push(format!("{label}: subprogram {} cuts nothing", sub.name));
                        continue;
                    };
                    let fails = |want: &[Want]| -> Option<String> {
                        if want.len() != written.len() {
                            return Some(format!("it is written with {} cuts, but {} are planned", written.len(), want.len()));
                        }
                        written.iter().zip(want).enumerate().find_map(|(k, ((w, raw), e))| {
                            let m = compare(w, &e.cut, tol).or_else(|| out_of_order(&w.pts, &e.cut.pts, tol).map(|q| format!("it is written cutting part of its path again or out of order near X{:.1} Y{:.1}", q[0], q[1]))).or_else(|| {
                                if raw.mode != Some(e.mode) {
                                    return Some(format!("it is written in operation mode {} where {} is planned", raw.mode.map_or("none".into(), |m| m.to_string()), e.mode));
                                }
                                // S3: what is in force while the cut-out's moves run.
                                let want = e.cut.comp.unwrap_or("None");
                                if let Some(c) = raw.corrections.iter().find(|c| format!("{c:?}") != want) {
                                    return Some(format!("its cut-out runs with compensation {c:?} where {want} is planned"));
                                }
                                if let Some(m) = raw.modes.iter().find(|m| **m != Some(e.mode)) {
                                    return Some(format!("its cut-out runs in operation mode {} where {} is planned", m.map_or("none".into(), |m| m.to_string()), e.mode));
                                }
                                // BV63: a joint marker at each gap's middle, in order.
                                let marks: Vec<P> = raw.joints.iter().map(|q| place(*q)).collect();
                                if marks.len() != e.markers.len() {
                                    return Some(format!("it has {} micro-joint marker(s) where {} are planned, so a joint gap would be cut through or one made that isn't planned", marks.len(), e.markers.len()));
                                }
                                if let Some((m, _)) = marks.iter().zip(&e.markers).find(|(m, x)| dist(**m, **x) > tol) {
                                    return Some(format!("its micro-joint marker at X{:.1} Y{:.1} isn't at a planned gap's middle", m[0], m[1]));
                                }
                                // Each gap is passed once, at its marker (where the
                                // written path is), or never with B038.
                                let through = if e.markers.is_empty() { 0 } else { 1 };
                                let at = |g: P| marks.iter().copied().find(|m| dist(*m, g) <= tol).unwrap_or(g);
                                if let Some((g, _)) = e.gaps.iter().find(|(g, r)| passes(&w.pts, at(*g), *r) > through) {
                                    return Some(format!("it cuts through the micro-joint gap at X{:.1} Y{:.1}", g[0], g[1]));
                                }
                                if raw.lift {
                                    return Some("it lifts the head where the plan doesn't".into());
                                }
                                if raw.side != e.side {
                                    return Some(format!("its cut-out is written {:?} where {:?} is planned", raw.side, e.side));
                                }
                                let got = raw.pierce.map(|p| format!("{:?}", p.1));
                                if got != e.pierce {
                                    return Some(format!("it is pierced {} where {} is planned", got.as_deref().unwrap_or("not at all"), e.pierce.as_deref().unwrap_or("no pierce")));
                                }
                                // S9: as many pierces as planned, each where planned.
                                let planned_n = usize::from(e.pierce.is_some());
                                if raw.pierces.len() != planned_n {
                                    return Some(format!("it is pierced {} time(s) where {planned_n} is planned", raw.pierces.len()));
                                }
                                if raw.pierces.iter().any(|(at, _)| dist(place(*at), e.cut.pts[0]) > tol) {
                                    return Some("it is pierced away from its planned pierce point".into());
                                }
                                None
                            });
                            m.map(|m| format!("cut {}: {m}", k + 1))
                        })
                    };
                    let starts: Vec<usize> = (0..planned.len()).filter(|&i| planned[i].as_ref().is_some_and(|e| dist(e[0].cut.pts[0], first) <= START_TOL)).collect();
                    let Some(&i) = starts.iter().find(|&&i| fails(planned[i].as_deref().unwrap_or(&[])).is_none()).or(starts.first()) else {
                        // BV64: the sheet's cut-off subprogram, once.
                        if !lines_done {
                            lines_done = true;
                            issues.extend(cutoff_issues(&label, &written, &place, &lines, s.spec, post));
                            continue;
                        }
                        issues.push(format!("{label}: subprogram {} is placed at X{:.1} Y{:.1}, where no part is planned", sub.name, call.x, call.y));
                        continue;
                    };
                    if let Some(m) = fails(planned[i].as_deref().unwrap_or(&[])) {
                        issues.push(format!("{label}, part {} (sheet position {}): {m}", name_of(i), i + 1));
                    }
                    // The job file must name the part this subprogram cuts.
                    let part_id = nest.plan.parts.iter().find(|pp| pp.sub.eq_ignore_ascii_case(&sub.name)).map(|pp| pp.part_id);
                    let named = part_id.and_then(|id| read.job.parts.iter().find(|q| q.id == id)).map(|q| q.name.as_str());
                    if named != Some(name_of(i)) {
                        issues.push(format!("{label}: the job file says subprogram {} cuts part {}, but it cuts {}", sub.name, named.unwrap_or("(none)"), name_of(i)));
                    }
                    planned[i] = None;
                }
                for (i, left) in planned.iter().enumerate() {
                    if left.is_some() {
                        issues.push(format!("{label}, part {} (sheet position {}) isn't in the cut program", name_of(i), i + 1));
                    }
                }
                if !lines_done {
                    issues.push(format!("{label}: its remnant or cut-off lines aren't in the cut program"));
                }
            }
        }
    }
    issues
}

/// The refusal for the operator when a ByStar Fiber `.bvc` doesn't read back
/// as planned (BV59) or a sheet has what the writer can't write yet (BV60).
pub fn bystar_refusal(issues: &[String]) -> String {
    let shown: Vec<&str> = issues.iter().take(3).map(String::as_str).collect();
    let more = issues.len().saturating_sub(shown.len());
    let rest = if more > 0 { format!(" (and {more} more)") } else { String::new() };
    format!("The ByStar Fiber laser's .bvc wouldn't cut what's planned, so nothing was exported: {}{rest}.", shown.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nest::{Part, Placed, Shape, SheetSpec};

    fn spec() -> SheetSpec {
        SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] }
    }

    fn job() -> (Vec<Part>, Vec<Placed>, SheetPlan, BlmSet) {
        let parts = vec![Part { name: "DEMO-001".into(), shape: Shape::Disc, w: 200.0, h: 200.0, qty: 2, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let placed = vec![Placed { part: 0, x: 10.0, y: 10.0, w: 200.0, h: 200.0, turns: 0, mirror: false, spin: Default::default() }, Placed { part: 0, x: 300.0, y: 10.0, w: 200.0, h: 200.0, turns: 0, mirror: false, spin: Default::default() }];
        let plan = crate::cnc::plan(&parts, &placed, &spec());
        let set = crate::blm::sheet_set(1, &parts, &placed, &spec(), &plan, &[], &[], &Default::default(), &crate::blm::BlmSettings::for_spec(&spec(), "LC5", "J"), 1);
        (parts, placed, plan, set)
    }

    fn edit(set: &mut BlmSet, sub: bool, f: impl Fn(&str) -> String) {
        let file = set.spf.iter_mut().find(|x| x.0.contains("70") == sub && !x.0.contains("LIS")).unwrap();
        file.1 = f(&file.1);
    }

    #[test]
    fn x008_a_bevelled_remnant_listed_as_its_rectangle_is_refused() {
        // S6 (BV71): a remnant whose corner is cut off by a short diagonal has
        // every corner on its box's edges and almost its area; listed as its
        // full rectangle, the read-back refuses it. A true rectangle passes.
        let sp = spec();
        let plan = crate::cnc::plan(&[], &[], &sp);
        let rect = crate::stock::Outline { outer: vec![[600.0, 0.0], [1000.0, 0.0], [1000.0, 500.0], [600.0, 500.0]], holes: vec![] };
        let bevel = crate::stock::Outline { outer: vec![[600.0, 0.0], [1000.0, 0.0], [1000.0, 500.0], [601.0, 500.0], [600.0, 499.0]], holes: vec![] };
        let job = crate::bvc::JobInfo {
            materials: vec![crate::bvc::MaterialInfo { id: 1, size: [1000.0, 500.0], margins: Some([5.0; 4]) }],
            plans: vec![crate::bvc::PlanInfo { name: "DEMO".into(), multiplicity: 1, material_id: 1, parts: vec![], remnants: vec![[600.0, 0.0, 400.0, 500.0]] }],
            ..Default::default()
        };
        for (o, ok) in [(rect, true), (bevel, false)] {
            let rem = [o];
            let sheets = [BystarSheet { sheet_no: 1, parts: &[], sheet: &[], spec: &sp, plan: &plan, cuts: &[], remnants: &rem, runs: 1 }];
            let issues = full_job_file("DEMO.bvc", &job, &[0], &[("DEMO".into(), vec![0])], &sheets);
            assert_eq!(issues.is_empty(), ok, "{issues:?}");
        }
    }

    #[test]
    fn a_set_that_cuts_the_plan_passes() {
        let (parts, placed, plan, set) = job();
        assert_eq!(check_set(&set, &parts, &placed, &plan, &[], &[]), Vec::<String>::new());
    }

    #[test]
    fn smooth_joins_reach_the_lc5_file_and_read_back_with_and_without_gaps() {
        let (mut parts, placed, _, _) = job();
        let mut t = crate::cnc::auto_tech();
        t.smooth_leads.set(spec().machine, crate::nest::LeadScope::All, true);
        for gaps in [0, 2] {
            t.micro_joints = gaps;
            t.joint_width = 0.6;
            parts[0].tech = Some(t);
            let plan = crate::cnc::plan(&parts, &placed, &spec());
            // The disc has a bore and an outline. The fixed gaps only
            // affect the outline, while both cuts have a matched pair.
            let c = plan.contours.iter().find(|c| c.part_no == 1 && !c.inner).unwrap();
            assert!(plan.contours.iter().all(|c| c.smooth_join));
            assert_eq!(c.joints.len(), gaps as usize);
            if gaps == 0 {
                let (past, out) = crate::blm::cut_tail(c);
                assert!(!past.is_empty());
                assert_eq!(out, c.lead_out_path);
                let sub = crate::blm::subprogram("DEMO", &plan, 1, [0.0; 2]);
                assert_eq!(sub.matches("NEXT_L(").count(), 2, "{sub}");
                assert_eq!(sub.matches("LASTLINE(").count(), 4, "{sub}");
            } else {
                assert_eq!(crate::cnc::beam_runs(c).last().unwrap().last().copied(), c.lead_out);
            }
            let set = crate::blm::sheet_set(1, &parts, &placed, &spec(), &plan, &[], &[], &Default::default(), &crate::blm::BlmSettings::for_spec(&spec(), "LC5", "J"), 1);
            assert_eq!(check_set(&set, &parts, &placed, &plan, &[], &[]), Vec::<String>::new());
        }
    }

    #[test]
    fn a_bent_edge_a_moved_part_or_a_lost_cut_are_all_found() {
        let (parts, placed, plan, mut bad) = job();
        // BL39: an arc swapped the other way round bulges off the part.
        edit(&mut bad, true, |t| if t.contains("G03") { t.replacen("G03", "G02", 1) } else { t.replacen("G02", "G03", 1) });
        let out = check_set(&bad, &parts, &placed, &plan, &[], &[]);
        assert!(out.iter().any(|m| m.contains("DEMO-001") && m.contains(" mm from ")), "{out:?}");

        // A placement shifted 1 mm is no longer that part.
        let (_, _, _, mut moved) = job();
        edit(&mut moved, false, |t| t.replacen("ORIG(", "ORIG(1", 1));
        let out = check_set(&moved, &parts, &placed, &plan, &[], &[]);
        assert!(!out.is_empty(), "a moved part must not pass");

        // A sheet program that lost a part's call.
        let (_, _, _, mut lost) = job();
        edit(&mut lost, false, |t| t.lines().filter(|l| !l.starts_with("N2 CALL")).collect::<Vec<_>>().join("\r\n"));
        let out = check_set(&lost, &parts, &placed, &plan, &[], &[]);
        assert!(out.iter().any(|m| m.contains("isn't in the sheet program")), "{out:?}");
    }

    #[test]
    fn a_small_shift_inside_the_part_is_found_though_another_cut_runs_nearby() {
        // One cut is compared with its own plan: a copy of the outline 1 mm off
        // doesn't pass because some other path on the sheet is close.
        let square = |x: f64| vec![[x, 0.0], [x + 100.0, 0.0], [x + 100.0, 100.0], [x, 100.0], [x, 0.0]];
        assert!(first_stray(&square(1.0), &square(0.0), tolerance()).is_some());
        assert!(first_stray(&square(0.05), &square(0.0), tolerance()).is_none());
    }

    #[test]
    fn a_missing_or_extra_short_move_is_found() {
        // Corners alone would match: all four lie on both paths.
        let sq = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.0]];
        let open = &sq[..4];
        assert!(first_stray(&sq, open, tolerance()).is_some(), "the closing move is missing");
        let cross = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0]];
        assert!(first_stray(&cross, &sq, tolerance()).is_some(), "a diagonal across the square isn't planned");
    }

    #[test]
    fn a_long_straight_cut_over_many_small_ones_passes_quickly() {
        let fine: Vec<P> = (0..=30000).map(|k| [k as f64 * 0.1, 0.0]).collect();
        assert!(first_stray(&[[0.0, 0.0], [3000.0, 0.0]], &fine, tolerance()).is_none());
        assert!(first_stray(&fine, &[[0.0, 0.0], [3000.0, 0.0]], tolerance()).is_none());
    }

    #[test]
    fn the_wrong_compensation_or_direction_is_found() {
        let sq = vec![[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0], [0.0, 0.0]];
        let e = Cut { pts: sq.clone(), comp: Some("G41") };
        assert_eq!(compare(&e.clone(), &e, tolerance()), None);
        assert!(compare(&Cut { pts: sq.clone(), comp: Some("G42") }, &e, tolerance()).unwrap().contains("compensation"));
        let back: Vec<P> = sq.iter().rev().copied().collect();
        assert!(compare(&Cut { pts: back, comp: Some("G41") }, &e, tolerance()).unwrap().contains("other way round"));
        // A figure-eight encloses nothing, either way round.
        let eight = vec![[0.0, 0.0], [100.0, 100.0], [100.0, 0.0], [0.0, 100.0], [0.0, 0.0], [-100.0, 100.0], [-100.0, 0.0], [0.0, 100.0], [0.0, 0.0]];
        let e8 = Cut { pts: eight.clone(), comp: None };
        assert_eq!(compare(&e8.clone(), &e8, tolerance()), None);
        let back8: Vec<P> = eight.iter().rev().copied().collect();
        assert!(compare(&Cut { pts: back8, comp: None }, &e8, tolerance()).unwrap().contains("other way round"));
    }

    #[test]
    fn a_part_called_in_place_of_a_cut_off_line_is_found() {
        // BL39: the counts balance, but that call isn't the planned line.
        let (parts, placed, plan, _) = job();
        let line = CutLine { pts: vec![[0.0, 300.0], [1000.0, 300.0]], kind: CutKind::Remnant };
        let cuts = vec![line.clone()];
        let set = crate::blm::sheet_set(1, &parts, &placed, &spec(), &plan, &cuts, &[], &Default::default(), &crate::blm::BlmSettings::for_spec(&spec(), "LC5", "J"), 1);
        assert_eq!(check_set(&set, &parts, &placed, &plan, &cuts, &[]), Vec::<String>::new());
        let mut bad = set;
        let main = bad.spf.iter_mut().find(|f| !f.0.contains("70") && !f.0.contains("LIS")).unwrap();
        let part_call = main.1.lines().find(|l| l.contains("CALL")).unwrap().to_string();
        let last_call = main.1.lines().filter(|l| l.contains("CALL")).last().unwrap().to_string();
        main.1 = main.1.replace(&last_call, &part_call);
        let out = check_set(&bad, &parts, &placed, &plan, &cuts, &[]);
        assert!(out.iter().any(|m| m.contains("cut-off")), "{out:?}");
    }

    #[test]
    fn an_s_shaped_mark_with_nearly_equal_lobes_passes() {
        // Arcs and chords enclose a little more or less: no sign of direction.
        let lobe = |r: f64, cx: f64, up: bool| -> Vec<P> {
            (0..=32).map(|k| {
                let a = std::f64::consts::PI * (1.0 - k as f64 / 32.0);
                [cx + r * a.cos(), if up { r * a.sin() } else { -r * a.sin() }]
            }).collect()
        };
        let mut planned = lobe(10.0, 10.0, true);
        planned.extend(lobe(10.002, 30.002, false).into_iter().skip(1));
        let w = Cut { pts: planned.iter().map(|p| [p[0], p[1] + 0.001]).collect(), comp: None };
        assert_eq!(compare(&w, &Cut { pts: planned, comp: None }, tolerance()), None);
    }

    #[test]
    fn a_cut_off_line_written_with_compensation_is_found() {
        let (parts, placed, plan, _) = job();
        let cuts = vec![CutLine { pts: vec![[0.0, 300.0], [1000.0, 300.0]], kind: CutKind::Remnant }];
        let mut set = crate::blm::sheet_set(1, &parts, &placed, &spec(), &plan, &cuts, &[], &Default::default(), &crate::blm::BlmSettings::for_spec(&spec(), "LC5", "J"), 1);
        let file = set.spf.iter_mut().find(|f| f.1.contains("HD_DWN_OFF")).unwrap();
        file.1 = file.1.replace("G01 G40", "G01 G41");
        let out = check_set(&set, &parts, &placed, &plan, &cuts, &[]);
        assert!(out.iter().any(|m| m.contains("compensation on")), "{out:?}");
    }

    #[test]
    fn a_cut_line_with_no_length_is_not_expected() {
        let (parts, placed, plan, _) = job();
        let cuts = vec![CutLine { pts: vec![[900.0, 400.0], [900.0, 400.0]], kind: CutKind::Free }];
        let set = crate::blm::sheet_set(1, &parts, &placed, &spec(), &plan, &cuts, &[], &Default::default(), &crate::blm::BlmSettings::for_spec(&spec(), "LC5", "J"), 1);
        assert_eq!(check_set(&set, &parts, &placed, &plan, &cuts, &[]), Vec::<String>::new());
    }

    #[test]
    fn punched_holes_are_refused() {
        let (parts, placed, mut plan, set) = job();
        plan.contours[0].punch = Some(crate::machine::Punch { tool: None, hits: vec![] });
        let out = check_set(&set, &parts, &placed, &plan, &[], &[]);
        assert!(out.iter().any(|m| m.contains("punched holes")), "{out:?}");
    }

    #[test]
    fn an_overlap_through_a_micro_joint_or_a_lead_out_from_elsewhere_is_refused() {
        let (parts, placed, _, _) = job();
        let refused = |change: &dyn Fn(&mut crate::cnc::Contour)| {
            let mut plan = job().2;
            let c = plan.contours.iter_mut().find(|c| !c.inner).unwrap();
            change(c);
            let set = crate::blm::sheet_set(1, &parts, &placed, &spec(), &plan, &[], &[], &Default::default(), &crate::blm::BlmSettings::for_spec(&spec(), "LC5", "J"), 1);
            check_set(&set, &parts, &placed, &plan, &[], &[]).join("; ")
        };
        // The overlap would cut the joint the first pass left.
        let out = refused(&|c| {
            (c.joints, c.overlap) = (vec![(20.0, 20.5)], 25.0);
            c.lead_out_path.clear();
        });
        assert!(out.contains("overlap that cuts through a micro-joint"), "{out}");
        // A lead-out 5 mm from where the cut ends, with a joint and with a
        // cut that stops short of its start.
        for (joints, overlap) in [(vec![(20.0, 20.5)], 0.0), (vec![], -1.0)] {
            let out = refused(&|c| {
                (c.joints, c.overlap) = (joints.clone(), overlap);
                let s = c.points[0];
                c.lead_out_path = vec![[s[0] - 5.0, s[1]], [s[0] - 9.0, s[1]]];
            });
            assert!(out.contains("lead-out that doesn't start where its cut ends"), "{out}");
        }
    }

    #[test]
    fn a_lead_out_left_out_of_the_file_is_found() {
        // BL39: a joint's lead-out and a contour's own, each written and
        // then missing: only the set that has them passes.
        let (parts, placed, plan, before) = job();
        let write = |plan: &SheetPlan| crate::blm::sheet_set(1, &parts, &placed, &spec(), plan, &[], &[], &Default::default(), &crate::blm::BlmSettings::for_spec(&spec(), "LC5", "J"), 1);
        let mut joint = job().2;
        let c = &mut joint.contours[0];
        let at = |d: f64| crate::cnc::point_at(&c.points, d);
        let (a, b) = (at(50.0), at(50.5));
        // 3 mm square off the cut, to its left.
        let off = |q: P, t: P| [q[0] - t[1] * 3.0, q[1] + t[0] * 3.0];
        let t = [(b[0] - a[0]) / 0.5, (b[1] - a[1]) / 0.5];
        c.joints = vec![(50.0, 50.5)];
        c.joint_leads = vec![(vec![a, off(a, t)], vec![off(b, t), b])];
        let mut short = job().2;
        short.contours[0].joints = vec![(50.0, 50.5)];
        short.contours[0].joint_leads = vec![(vec![a], vec![off(b, t), b])];
        assert_eq!(check_set(&write(&joint), &parts, &placed, &joint, &[], &[]), Vec::<String>::new());
        let out = check_set(&write(&short), &parts, &placed, &joint, &[], &[]);
        assert!(!out.is_empty(), "the joint's lead-out is missing");
        // The contour's own lead-out, dropped from the plan it was written by.
        assert!(plan.contours.iter().any(|c| c.lead_out_path.len() >= 2));
        let mut bare = job().2;
        for c in &mut bare.contours {
            c.lead_out_path.clear();
        }
        let out = check_set(&write(&bare), &parts, &placed, &plan, &[], &[]);
        assert!(!out.is_empty(), "the contours' lead-outs are missing");
        assert_eq!(check_set(&before, &parts, &placed, &plan, &[], &[]), Vec::<String>::new());
    }

    #[test]
    fn micro_joints_with_a_lead_in_are_read_back_piece_by_piece() {
        // BL76: written with their lead-ins, the set passes; written
        // without them (the gaps cut through, no lead-in), it doesn't.
        let (parts, placed, mut plan, before) = job();
        let c = &mut plan.contours[0];
        let per: f64 = (0..c.points.len()).map(|i| dist(c.points[i], c.points[(i + 1) % c.points.len()])).sum();
        c.joints = vec![(per * 0.3, per * 0.3 + 0.4), (per * 0.7, per * 0.7 + 0.4)];
        // Each lead-in comes 3 mm square off the cut, from its left.
        c.joint_leads = c
            .joints
            .iter()
            .map(|j| {
                let (a, b, on) = (crate::cnc::point_at(&c.points, j.0), crate::cnc::point_at(&c.points, j.1), crate::cnc::point_at(&c.points, j.1 + 1.0));
                let (tx, ty) = (on[0] - b[0], on[1] - b[1]);
                (vec![a], vec![[b[0] - ty * 3.0, b[1] + tx * 3.0], b])
            })
            .collect();
        let set = crate::blm::sheet_set(1, &parts, &placed, &spec(), &plan, &[], &[], &Default::default(), &crate::blm::BlmSettings::for_spec(&spec(), "LC5", "J"), 1);
        assert_eq!(check_set(&set, &parts, &placed, &plan, &[], &[]), Vec::<String>::new());
        let sub = &set.spf.iter().find(|f| f.0.ends_with("701.SPF")).unwrap().1;
        // Each gap's length before it, and a lead-in after it.
        let lines: Vec<&str> = sub.lines().collect();
        let led = (1..lines.len() - 2).filter(|&i| lines[i].starts_with("NEXT_L(") && lines[i - 1].split(',').nth(2) == Some("0.4") && lines[i + 1].starts_with("G01 G4") && lines[i + 2] == "PROFILE").count();
        assert_eq!(led, 2, "{sub}");
        let out = check_set(&before, &parts, &placed, &plan, &[], &[]);
        assert!(out.iter().any(|m| m.contains("cuts")), "{out:?}");
    }

    #[test]
    fn plain_micro_joints_are_read_back_piece_by_piece() {
        // BL76: written with them, the set passes; written without them (the
        // gaps cut through), it doesn't.
        let (parts, placed, mut plan, before) = job();
        let per: f64 = { let p = &plan.contours[0].points; (0..p.len()).map(|i| dist(p[i], p[(i + 1) % p.len()])).sum() };
        plan.contours[0].joints = vec![(per * 0.3, per * 0.3 + 0.8), (per * 0.7, per * 0.7 + 0.8)];
        let set = crate::blm::sheet_set(1, &parts, &placed, &spec(), &plan, &[], &[], &Default::default(), &crate::blm::BlmSettings::for_spec(&spec(), "LC5", "J"), 1);
        assert_eq!(check_set(&set, &parts, &placed, &plan, &[], &[]), Vec::<String>::new());
        let out = check_set(&before, &parts, &placed, &plan, &[], &[]);
        assert!(out.iter().any(|m| m.contains("cuts")), "{out:?}");
    }

    #[test]
    fn a_cut_that_leaves_a_gap_and_comes_back_through_it_passes_it_twice() {
        // #127 review round 1 S1: through the marker at (10, 0), on to 20,
        // back to the marker and on again.
        let g = [10.0, 0.0];
        assert_eq!(passes(&[[0.0, 0.0], g, [20.0, 0.0]], g, 0.1), 1);
        assert_eq!(passes(&[[0.0, 0.0], g, [20.0, 0.0], g, [20.0, 0.0]], g, 0.1), 2);
        assert_eq!(passes(&[[0.0, 0.0], [5.0, 0.0]], g, 0.1), 0);
    }

    #[test]
    fn a_stretch_cut_twice_or_out_of_order_is_found() {
        // #127 review round 3: the same ground both ways, another sequence.
        let e = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
        assert_eq!(out_of_order(&e, &e, tolerance()), None);
        assert!(out_of_order(&[[0.0, 0.0], [10.0, 0.0], [4.0, 0.0], [10.0, 0.0], [10.0, 10.0]], &e, tolerance()).is_some(), "back and again");
        assert!(out_of_order(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [10.0, 0.0], [10.0, 10.0]], &e, tolerance()).is_some(), "a side twice");
        // A closed contour's overlap past its start is in the plan, so it is in order.
        let sq = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0], [0.0, 0.0], [1.0, 0.0]];
        assert_eq!(out_of_order(&sq, &sq, tolerance()), None);
    }

    #[test]
    fn a_path_written_as_planned_is_in_order_with_tiny_features() {
        // #127 review round 4 S1: identical paths, each with a feature
        // smaller than the walk's step near earlier segments.
        let tol = tolerance();
        let detour = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 0.1], [10.1, 0.1], [10.1, 0.0], [10.0, 0.0], [10.0, -10.0]];
        assert_eq!(out_of_order(&detour, &detour, tol), None, "a 0.1 mm square detour");
        // A 0.2 mm notch in a straight edge.
        let notch = vec![[0.0, 0.0], [49.9, 0.0], [49.9, 0.2], [50.1, 0.2], [50.1, 0.0], [100.0, 0.0], [100.0, 50.0]];
        assert_eq!(out_of_order(&notch, &notch, tol), None, "a 0.2 mm notch");
        // A closed square whose first element is 0.1 mm long, with its overlap
        // past the start (over that short element and on).
        let sq = vec![[0.0, 0.0], [0.1, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0], [0.0, 0.0], [0.1, 0.0], [1.0, 0.0]];
        assert_eq!(out_of_order(&sq, &sq, tol), None, "a short first element and the overlap");
        // A small arc (R0.5, as points) right after a straight.
        let mut arc = vec![[0.0, 0.0], [20.0, 0.0]];
        arc.extend((1..=16).map(|k| {
            let a = -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * k as f64 / 16.0;
            [20.0 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin()]
        }));
        arc.push([0.0, 1.0]);
        assert_eq!(out_of_order(&arc, &arc, tol), None, "a small arc next to a straight");
        // Each still refused with its longest element cut back and again.
        for e in [&detour, &notch, &sq, &arc] {
            let k = (0..e.len() - 1).max_by(|&a, &b| dist(e[a], e[a + 1]).total_cmp(&dist(e[b], e[b + 1]))).unwrap();
            let mut w = e.clone();
            w.insert(k + 2, e[k]);
            w.insert(k + 3, e[k + 1]);
            assert!(out_of_order(&w, e, tol).is_some(), "the longest element cut again: {e:?}");
        }
    }

    #[test]
    fn unreadable_lines_and_arcs_off_their_circle_are_reported() {
        assert!(written_paths("NEXT_L(0,0,0,2,3)\r\nG01 Xabc Y1\r\n").is_err());
        assert!(written_paths("G01 X1 Y1\r\n").is_err());
        assert!(written_paths("NEXT_L(0,0,0,2,3)\r\nG03 X10 Y0 I1 J0\r\n").is_err());
        assert!(written_paths("NEXT_L(0,0,0,2,3)\r\nLASTLINE(0,0,0,1,5,5,6,6,0,0)\r\n").is_err());
        let p = written_paths("NEXT_L(0,0,0,2,3)\r\nG01 X10\r\nG03 X20 Y0 I5 J0\r\nLASTLINE(0,0,0,1,20,0,30,0,0,0)\r\n").unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].pts.last(), Some(&[30.0, 0.0]));
        // Counter-clockwise from left to right runs under the centre.
        assert!(p[0].pts.iter().any(|q| (q[1] + 5.0).abs() < 0.01), "{:?}", &p[0].pts[..4]);
    }

    /// BL40, MAC-41: an L-shaped cut-off. The leg that stops on the full line
    /// is written from its sheet edge to the meeting point and no further, and
    /// cut before the line it stops on; the read-back passes it, finds a leg
    /// run on into the next remnant, and opening the set keeps the leg's end.
    /// Each runs 0.02 mm past the edges and the cut it meets (BL84).
    #[test]
    fn a_cut_off_that_stops_on_another_is_written_cut_first_and_read_back() {
        let (parts, placed, plan, _) = job();
        let full = CutLine { pts: vec![[600.0, 0.0], [600.0, 500.0]], kind: CutKind::Remnant };
        for leg in [vec![[0.0, 300.0], [600.0, 300.0]], vec![[600.0, 300.0], [0.0, 300.0]]] {
            let cuts = vec![full.clone(), CutLine { pts: leg, kind: CutKind::Remnant }];
            let set = crate::blm::sheet_set(1, &parts, &placed, &spec(), &plan, &cuts, &[], &Default::default(), &crate::blm::BlmSettings::for_spec(&spec(), "LC5", "J"), 1);
            assert!(check_set(&set, &parts, &placed, &plan, &cuts, &[]).is_empty(), "{:?}", check_set(&set, &parts, &placed, &plan, &cuts, &[]));
            let main = &set.spf[0].1;
            // BL86: both lines in one subprogram, called once at the leg's
            // edge end; the leg first, the full line after it.
            assert!(main.contains("ORIG(-0.02,300,0)"), "{main}");
            assert!(!main.contains("ORIG(600,-0.02,0)"), "{main}");
            let leg = set.spf.iter().find(|f| f.1.contains("NEXT_L(10,0,0,0,3,1,20,0,-10,0)")).expect("the leg's trim start").1.clone();
            assert_eq!(leg.matches("NEXT_L(").count(), 2, "{leg}");
            assert!(leg.contains("G01 G40 X10. Y0.\r\nPROFILE\r\nG01 X600.04 Y0.\r\n;\r\nNEXT_L(600.02,-290.02,"), "{leg}");
            assert_eq!(leg.matches("HD_DWN_OFF").count(), 1, "{leg}");
            // Run on 50 mm into the remnant past the full line: found.
            let mut bad = set.clone();
            for f in bad.spf.iter_mut().filter(|f| f.1 == leg) {
                f.1 = f.1.replace("G01 X600.04 Y0.", "G01 X650.04 Y0.");
            }
            let issues = check_set(&bad, &parts, &placed, &plan, &cuts, &[]);
            assert!(issues.iter().any(|i| i.contains("runs 50.02 mm past")), "{issues:?}");
            // Opened again: the leg still stops on the full line.
            let im = crate::progimport::parse_set(&set.spf, Some(&set.xml)).unwrap();
            let mut back: Vec<CutLine> = im.cuts.iter().filter_map(|c| crate::engine::imports::program_cut(c, 1000.0, 500.0)).collect();
            crate::engine::imports::meet_up(&mut back, 1000.0, 500.0);
            assert_eq!(back.len(), 2, "{back:?}");
            let l = back.iter().find(|c| (c.pts[0][1] - 300.0).abs() < 0.01).expect("the leg");
            let xs = [l.pts[0][0], l.pts[1][0]];
            assert!(xs.iter().any(|x| x.abs() < 0.01) && xs.iter().any(|x| (x - 600.0).abs() < 0.01), "{:?}", l.pts);
            assert_eq!(l.kind, CutKind::Remnant);
        }
    }

    /// A made-up path: a few straight moves, with dense arcs, long runs and
    /// points given twice among them.
    fn made_up_path(r: &mut crate::cnc::testrand::Rng) -> Vec<P> {
        let scale = [0.01, 1.0, 20.0, 400.0][r.below(4)];
        let mut p = vec![[r.range(-500.0, 3000.0), r.range(-500.0, 1500.0)]];
        for _ in 0..1 + r.below(12) {
            let q = p[p.len() - 1];
            match r.below(4) {
                0 => {
                    let (c, rad, n) = ([q[0] + scale, q[1]], scale, 4 + r.below(200));
                    p.extend((1..=n).map(|k| {
                        let a = std::f64::consts::PI - k as f64 / n as f64 * 3.0;
                        [c[0] + rad * a.cos(), c[1] + rad * a.sin()]
                    }));
                }
                1 => p.push(q),
                _ => p.push([q[0] + r.range(-scale, scale) * 3.0, q[1] + r.range(-scale, scale) * 3.0]),
            }
        }
        p
    }

    #[test]
    fn the_grid_files_every_segment_where_the_map_files_it() {
        let mut r = crate::cnc::testrand::Rng(0x5EED_0031);
        let (mut grids, mut maps, mut strays) = (0, 0, 0);
        for case in 0..600 {
            let mut path = made_up_path(&mut r);
            // Now and then a path too spread out for a grid.
            if case % 25 == 3 {
                path.push([1e7, -3e6]);
            }
            let tol = [0.02, 0.5, 3.0][r.below(3)];
            let near = Near::new(&path, tol);
            let plain = Near { pts: &path, cell: Near::cell_size(&path, tol), cells: Cells::Map(Near::map(&path, Near::cell_size(&path, tol))) };
            match near.cells {
                Cells::Grid { .. } => grids += 1,
                Cells::Map(_) => maps += 1,
            }
            // The same list in every cell the map has, and round the path.
            let Cells::Map(m) = &plain.cells else { unreachable!() };
            for (&(x, y), list) in m.iter() {
                let p = [(x as f64 + 0.5) * plain.cell, (y as f64 + 0.5) * plain.cell];
                assert_eq!(near.list(p), list.as_slice(), "case {case} cell {x} {y}");
            }
            for _ in 0..200 {
                let k = r.below(path.len());
                let reach = [0.01, 1.0, 60.0, 5000.0][r.below(4)];
                let (a, b) = ([path[k][0] + r.range(-reach, reach), path[k][1] + r.range(-reach, reach)], [path[k][0] + r.range(-reach, reach), path[k][1] + r.range(-reach, reach)]);
                assert_eq!(near.list(a), plain.list(a), "case {case} at {a:?}");
                assert_eq!(near.within(a, tol), plain.within(a, tol));
                let bits = |s: Option<(P, f64)>| s.map(|(p, d)| (p[0].to_bits(), p[1].to_bits(), d.to_bits()));
                let (quick, slow) = (near.stray(a, b, tol), plain.stray(a, b, tol));
                assert_eq!(bits(quick), bits(slow), "case {case} from {a:?} to {b:?}");
                strays += usize::from(quick.is_some());
            }
        }
        assert!(grids > 400 && maps >= 20 && strays > 10_000, "{grids} grids, {maps} maps, {strays} strays");
    }

    #[test]
    fn a_call_is_the_first_part_it_matches_or_else_the_first_that_starts_there() {
        let mut r = crate::cnc::testrand::Rng(0x5EED_0032);
        for _ in 0..2000 {
            let n = r.below(6);
            let wrong: Vec<Option<String>> = (0..n).map(|k| (r.below(3) > 0).then(|| format!("wrong {k}"))).collect();
            let starts: Vec<usize> = (0..n).collect();
            // As it was written before: look for a match, then ask the one
            // found again.
            let plain = starts.iter().find(|&&i| wrong[i].is_none()).or(starts.first()).map(|&i| (i, wrong[i].clone()));
            let mut asked = vec![0; n];
            let quick = pick_part(&starts, |i| {
                asked[i] += 1;
                wrong[i].clone()
            });
            assert_eq!(quick, plain);
            assert!(asked.iter().all(|&a| a <= 1));
        }
    }
}
