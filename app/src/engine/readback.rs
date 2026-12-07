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
        let (a, b) = (self.pts[k], self.pts[k + 1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx * dx + dy * dy;
        let t = if l == 0.0 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l).clamp(0.0, 1.0) };
        dist(p, [a[0] + t * dx, a[1] + t * dy])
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

/// What a part should cut, absolute on the sheet, in the writer's order: its
/// marks and contours in its cut order (CO9; with no order set by hand, the
/// marks first), each contour from the pierce, closed. A path the writer has to
/// leave out (no length) isn't expected.
fn planned_paths(plan: &SheetPlan, part_no: usize) -> Vec<Cut> {
    let same = |a: &P, b: &P| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6;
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
        if !c.joints.is_empty() {
            // BL76: one cut per piece between the micro-joints, the gaps left
            // uncut.
            for mut p in crate::cnc::joint_pieces(c) {
                p.dedup_by(|a, b| same(a, b));
                if p.len() >= 2 {
                    out.push(Cut { pts: p, comp });
                }
            }
            continue;
        }
        let mut body = c.points.clone();
        if body.len() > 1 {
            body.push(c.points[0]);
        }
        body.dedup_by(|a, b| same(a, b));
        if body.len() < 2 {
            continue;
        }
        let mut p = if c.lead_path.len() >= 2 { c.lead_path.clone() } else { vec![] };
        p.extend(body);
        // BL94: on past its start (its overlap) and out along its lead-out.
        let (past, lead_out) = crate::blm::cut_tail(c);
        p.extend(past);
        p.extend(lead_out.into_iter().skip(1));
        p.dedup_by(|a, b| same(a, b));
        out.push(Cut { pts: p, comp });
    }
    out
}

/// What the LC5 files can't carry yet (MAC-30): a part planned with these would
/// be cut differently from what the screen and the times show. Plain
/// micro-joints are written (BL76); joints with their own leads aren't yet.
fn unsupported(parts: &[Part], sheet: &[Placed], plan: &SheetPlan) -> Vec<String> {
    let mut seen: Vec<(String, &str)> = vec![];
    for c in &plan.contours {
        let name = sheet.get(c.part_no.wrapping_sub(1)).and_then(|pl| parts.get(pl.part)).map_or("?", |p| p.name.as_str());
        for (has, what) in [(!c.joints.is_empty() && (c.closing || c.joint_leads.iter().any(|(o, i)| !o.is_empty() || !i.is_empty())), "micro-joints with leads (set the joint type to a plain gap)"), (!c.loops.is_empty(), "corner loops"), (c.punch.is_some(), "punched holes")] {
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

/// The sheet's size as the set's sheet program states it (`R21`, `R22`).
fn sheet_size(set: &BlmSet) -> (f64, f64) {
    let main = set.spf.iter().find(|f| f.0.eq_ignore_ascii_case(&format!("{}.SPF", set.nest))).map_or("", |f| f.1.as_str());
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
        let size = sheet_size(set);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nest::{Part, Placed, Shape, SheetSpec};

    fn spec() -> SheetSpec {
        SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] }
    }

    fn job() -> (Vec<Part>, Vec<Placed>, SheetPlan, BlmSet) {
        let parts = vec![Part { name: "DEMO-001".into(), shape: Shape::Disc, w: 200.0, h: 200.0, qty: 2, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![] }];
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
    fn a_set_that_cuts_the_plan_passes() {
        let (parts, placed, plan, set) = job();
        assert_eq!(check_set(&set, &parts, &placed, &plan, &[], &[]), Vec::<String>::new());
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
    fn micro_joints_with_leads_are_refused_until_the_files_can_carry_them() {
        // MAC-30: they'd be cut differently from the plan otherwise.
        let (parts, placed, mut plan, set) = job();
        plan.contours[0].joints.push((10.0, 10.5));
        plan.contours[0].joint_leads.push((vec![[0.0, 0.0], [1.0, 1.0]], vec![[2.0, 2.0], [3.0, 3.0]]));
        let out = check_set(&set, &parts, &placed, &plan, &[], &[]);
        assert!(out.iter().any(|m| m.contains("DEMO-001") && m.contains("micro-joints with leads")), "{out:?}");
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
