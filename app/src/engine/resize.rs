//! Resize: make holes, or any closed contour of a part, bigger or smaller
//! (MECHANICS FO1–FO9, our own design). A round hole gets a new diameter; any
//! other contour is offset by the same distance on every side. The Part
//! screen's Resize window and agents' `resize` both call this.
//!
//! The part's own drawing changes, so leads, kerf, times, posts and the
//! nester all work from the new size.

use super::{breakelems, contours};
use crate::cnc::{sheet_contours, ManualCut};
use crate::dxf::{self, Contour, ContourState, CustomGeo};
use crate::kerf::{offset_path, CornerMode};
use crate::machine::{recognise, StdShape};
use crate::nest::{bbox_of, dist, point_in_poly, seg_dist, segs_cross, Part, Placed, P};
use crate::units::LenUnit;

/// The largest offset on a side, mm.
pub const MAX_OFFSET: f64 = 1000.0;
/// A change smaller than this on a side is no change, mm.
const NO_CHANGE: f64 = 1e-6;
/// Cuts nearer than this touch, mm (the importer's join tolerance).
const TOUCH: f64 = dxf::JOIN_TOL;

/// How the new size is given (FO1). More than 0 is bigger.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    /// Round contours: the new diameter, mm.
    Diameter(f64),
    /// Added to the size across (a hole's diameter, a slot's width), mm.
    Change(f64),
    /// Moved out on every side, mm: half of `Change`.
    Offset(f64),
}

/// A contour's shape and size in words: "Ø12.7 mm", "slot 40 × 10 mm".
pub fn size_label(pts: &[P], unit: LenUnit) -> String {
    let two = |a: f64, b: f64| format!("{} × {} {}", unit.num_dp(a, 3), unit.num_dp(b, 3), unit.suffix());
    match recognise(pts) {
        Some(StdShape::Circle { d, .. }) => format!("Ø{} {}", unit.num_dp(d, 3), unit.suffix()),
        Some(StdShape::Rect { w, h, .. }) => two(w, h),
        Some(StdShape::Obround { l, w, .. }) => format!("slot {}", two(l, w)),
        None => {
            let b = bbox_of(pts);
            two(b[2] - b[0], b[3] - b[1])
        }
    }
}

/// A round contour's diameter, mm.
pub fn diameter(pts: &[P]) -> Option<f64> {
    match recognise(pts) {
        Some(StdShape::Circle { d, .. }) => Some(d),
        _ => None,
    }
}

/// How a refusal names contours: the window says what they are ("the hole"),
/// as the drawing shows no contour numbers; agents get numbers.
#[derive(Clone, Copy)]
struct Say {
    unit: LenUnit,
    view: bool,
}

impl Say {
    fn name(self, list: &[Contour], k: usize) -> String {
        match (self.view, Some(k) == dxf::outline_index(list)) {
            (_, true) => "the outline".into(),
            (true, _) => format!("the {}", noun(&list[k])),
            _ => format!("contour {}", k + 1),
        }
    }
    /// The name and size, to start a sentence.
    fn start(self, list: &[Contour], k: usize) -> String {
        crate::shared::cap(&format!("{} ({})", self.name(list, k), size_label(&list[k].pts, self.unit)))
    }
}

/// What a contour inside the outline is called.
fn noun(c: &Contour) -> &'static str {
    if !c.closed {
        "line"
    } else if c.state == ContourState::Cut {
        "hole"
    } else {
        "contour"
    }
}

/// One contour resized: what it was, what it is, and where its points went.
struct Moved {
    contour: usize,
    old: Vec<P>,
    new: Vec<P>,
    /// A round contour's centre and new radius.
    round: Option<(P, f64)>,
    /// Otherwise, for each old point its place in `new`.
    at: Vec<usize>,
    bigger: bool,
}

impl Moved {
    /// Where a point on the old contour is on the new one (FO5): a corner
    /// goes to its corner, any other point straight across.
    fn follow(&self, p: P) -> P {
        if let Some((c, r)) = self.round {
            let d = dist(p, c);
            return if d < 1e-9 { self.new[0] } else { [c[0] + (p[0] - c[0]) * r / d, c[1] + (p[1] - c[1]) * r / d] };
        }
        if let Some(i) = (0..self.old.len()).find(|&i| dist(self.old[i], p) < 1e-4) {
            return self.new[self.at[i]];
        }
        edges(&self.new, true).map(|(a, b)| nearest(p, a, b)).min_by(|a, b| dist(*a, p).total_cmp(&dist(*b, p))).unwrap_or(p)
    }

    /// Is `p` on the old contour?
    fn held(&self, p: P) -> bool {
        edges(&self.old, true).any(|(a, b)| seg_dist(p, a, b) < 1e-3)
    }
}

fn nearest(p: P, a: P, b: P) -> P {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if l2 > 0.0 { (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
    [a[0] + ab[0] * t, a[1] + ab[1] * t]
}

/// The straight pieces of a path, back to its start when it is closed.
fn edges(pts: &[P], closed: bool) -> impl Iterator<Item = (P, P)> + '_ {
    let n = pts.len();
    (0..if closed { n } else { n.saturating_sub(1) }).map(move |i| (pts[i], pts[(i + 1) % n]))
}

/// Do two contours cross, or come nearer than `TOUCH`?
fn touch(a: &Contour, b: &Contour) -> bool {
    let (ba, bb) = (bbox_of(&a.pts), bbox_of(&b.pts));
    let apart = |p: [f64; 4], q: [f64; 4]| p[0] > q[2] + TOUCH || q[0] > p[2] + TOUCH || p[1] > q[3] + TOUCH || q[1] > p[3] + TOUCH;
    if apart(ba, bb) {
        return false;
    }
    let near: Vec<(P, P)> = edges(&b.pts, b.closed).filter(|s| !apart(bbox_of(&[s.0, s.1]), ba)).collect();
    edges(&a.pts, a.closed).any(|(p, q)| {
        let bx = bbox_of(&[p, q]);
        near.iter().any(|&(r, s)| !apart(bx, bbox_of(&[r, s])) && (segs_cross(p, q, r, s) || seg_dist(p, r, s) < TOUCH || seg_dist(q, r, s) < TOUCH || seg_dist(r, p, q) < TOUCH || seg_dist(s, p, q) < TOUCH))
    })
}

/// Does a closed contour cross itself?
fn crosses_itself(pts: &[P]) -> bool {
    let segs: Vec<(P, P, [f64; 4])> = edges(pts, true).map(|(a, b)| (a, b, bbox_of(&[a, b]))).collect();
    let n = segs.len();
    (0..n).any(|i| {
        let (a, b, x) = segs[i];
        (i + 2..n).any(|j| {
            let (c, d, y) = segs[j];
            !(i == 0 && j == n - 1) && x[0] <= y[2] && y[0] <= x[2] && x[1] <= y[3] && y[1] <= x[3] && segs_cross(a, b, c, d)
        })
    })
}

/// Contour `k` of `pts` moved out by `by` on every side (FO2, FO3).
fn moved(list: &[Contour], k: usize, by: f64, say: Say) -> Result<Moved, String> {
    let (pts, unit) = (&list[k].pts[..], say.unit);
    let small = || format!("{} is too small to come in by {} on every side: nothing would be left of it.", say.start(list, k), unit.len(-by, 3));
    let bigger = by > 0.0;
    let done = |new: Vec<P>, round, at| Moved { contour: k, old: pts.to_vec(), new, round, at, bigger };
    if let Some(StdShape::Circle { c, d }) = recognise(pts) {
        let r = d / 2.0 + by;
        if r < TOUCH {
            return Err(small());
        }
        // FO2: each point goes straight out from the centre, so the hole
        // starts and runs as it did. One that would get flat sides at its new
        // size is drawn round again from the same start.
        let n = dxf::arc_segments(r, std::f64::consts::TAU);
        let a0 = (pts[0][1] - c[1]).atan2(pts[0][0] - c[0]);
        let turn = if dxf::signed_area(pts) < 0.0 { -std::f64::consts::TAU } else { std::f64::consts::TAU };
        let on = |a: f64| [c[0] + r * a.cos(), c[1] + r * a.sin()];
        let new: Vec<P> = if pts.len() >= n { pts.iter().map(|p| on((p[1] - c[1]).atan2(p[0] - c[0]))).collect() } else { (0..n).map(|i| on(a0 + turn * i as f64 / n as f64)).collect() };
        return Ok(done(new, Some((c, r)), vec![]));
    }
    // FO3: sharp corners stay sharp, and a radius grows or shrinks by the offset.
    let right = (dxf::signed_area(pts) > 0.0) == bigger;
    let o = offset_path(pts, true, by.abs(), right, CornerMode::Sharp, &|_| false, 1e-6).filter(|o| !o.narrow).ok_or_else(small)?;
    let mut new = o.pts;
    round_out(pts, &o.at, &mut new, by.abs());
    if crosses_itself(&new) {
        return Err(format!("{} would run into itself {} {} on every side.", say.start(list, k), unit.len(by.abs(), 3), if bigger { "bigger" } else { "smaller" }));
    }
    Ok(done(new, None, o.at))
}

/// Points of an arc, put exactly the offset away from where they were (FO3):
/// inside it straight out from its centre, and where it runs into a straight
/// line square to the line. Offset chords meet a little off both.
fn round_out(old: &[P], at: &[usize], new: &mut [P], by: f64) {
    let n = old.len();
    let sides = |i: usize| {
        let (a, v, b) = (old[(i + n - 1) % n], old[i % n], old[(i + 1) % n]);
        ([v[0] - a[0], v[1] - a[1]], [b[0] - v[0], b[1] - v[1]])
    };
    let turn = |i: usize| {
        let (u, w) = sides(i);
        (u[0] * w[1] - u[1] * w[0]).atan2(u[0] * w[0] + u[1] * w[1])
    };
    for i in 0..n {
        let (v, q, t) = (old[i], new[at[i]], turn(i));
        let d = dist(q, v);
        // Only where the two chords met: a point the offset dropped isn't moved.
        if d < 1e-9 || t.abs().to_degrees() >= crate::nest::ELEMENT_CORNER_DEG || (d * (t / 2.0).cos() - by).abs() > 1e-6 {
            continue;
        }
        // The turn at each neighbour as a share of this one, 0 off the curve.
        let share = |x: f64| if x * t > 0.0 && x.abs().to_degrees() < crate::nest::ELEMENT_CORNER_DEG { x / t } else { 0.0 };
        let (before, after) = (share(turn(i + n - 1)), share(turn(i + 1)));
        // An arc turns half as much where it meets its tangent line.
        let half = |x: f64| (x - 2.0).abs() < 0.1;
        let dir = if before.max(after) > 0.0 && before.max(after) < 1.34 {
            [q[0] - v[0], q[1] - v[1]]
        } else if half(before) != half(after) {
            let (u, w) = sides(i);
            let l = if half(after) { u } else { w };
            let side = l[0] * (q[1] - v[1]) - l[1] * (q[0] - v[0]);
            if side > 0.0 { [-l[1], l[0]] } else { [l[1], -l[0]] }
        } else {
            continue;
        };
        let len = dir[0].hypot(dir[1]);
        new[at[i]] = [v[0] + dir[0] * by / len, v[1] + dir[1] * by / len];
    }
}

struct Plan {
    old: Vec<Contour>,
    list: Vec<Contour>,
    moved: Vec<Moved>,
}

/// Work the new contours out, or why they can't be (FO1–FO4, FO6).
fn plan(part: &Part, picks: &[usize], size: Size, same: bool, say: Say) -> Result<Plan, String> {
    let old = contours::list(part);
    if picks.is_empty() {
        return Err("Name the contours to resize (part-info numbers them).".into());
    }
    let mut chosen = contours::with_same(&old, picks, same)?;
    // FO4: only those machined the same way as one picked.
    chosen.retain(|&j| picks.iter().any(|&k| k == j || (old[k].state == old[j].state && contours::same_shape(&old[k], &old[j]))));
    let value = match size {
        Size::Diameter(v) | Size::Change(v) | Size::Offset(v) => v,
    };
    if !value.is_finite() || value.abs() > 2.0 * MAX_OFFSET {
        return Err(format!("The size change is out of range: at most {} on a side.", say.unit.len(MAX_OFFSET, 0)));
    }
    let mut list = old.clone();
    let mut done = vec![];
    for k in chosen {
        let pts = &old[k].pts;
        if !old[k].closed || pts.len() < 3 {
            return Err(format!("{} is an open line: only a closed contour can be made bigger or smaller.", say.start(&old, k)));
        }
        let by = match size {
            Size::Offset(v) => v,
            Size::Change(v) => v / 2.0,
            Size::Diameter(v) => {
                if v <= 0.0 {
                    return Err("Give a diameter of more than 0.".into());
                }
                let d = diameter(pts).ok_or_else(|| format!("{} isn't round, so it has no diameter: give change= (added to its width and height) or offset= (on every side).", say.start(&old, k)))?;
                (v - d) / 2.0
            }
        };
        if by.abs() < NO_CHANGE {
            continue;
        }
        let m = moved(&old, k, by, say)?;
        list[k].pts = m.new.clone();
        done.push(m);
    }
    check(&old, &list, &done, say)?;
    Ok(Plan { old, list, moved: done })
}

/// FO6: the resized contours stay clear of every other cut, and what was
/// inside or outside them still is.
fn check(old: &[Contour], list: &[Contour], moved: &[Moved], say: Say) -> Result<(), String> {
    let outline = dxf::outline_index(list);
    let cut = |k: usize| list[k].state == ContourState::Cut;
    for m in moved.iter().filter(|m| cut(m.contour)) {
        let k = m.contour;
        for j in (0..list.len()).filter(|&j| j != k && cut(j)) {
            let into = touch(&list[k], &list[j]) && !touch(&old[k], &old[j]);
            let side = |l: &[Contour], a: usize, b: usize| l[a].closed && point_in_poly(&l[a].pts, l[b].pts[0]);
            if into || side(list, k, j) != side(old, k, j) || side(list, j, k) != side(old, j, k) {
                // In the window, a hole beside it is "another hole".
                let other = if say.view && Some(j) != outline { format!("another {}", noun(&list[j])) } else { say.name(list, j) };
                return Err(format!("At {} {} would run into {}.", size_label(&m.new, say.unit), say.name(list, k), other));
            }
        }
    }
    if moved.iter().any(|m| Some(m.contour) == outline) {
        for k in (0..list.len()).filter(|&k| cut(k) && !list[k].closed) {
            if let Some(why) = contours::open_cut_refusal(list, k).filter(|_| contours::open_cut_refusal(old, k).is_none()) {
                return Err(why);
            }
        }
    }
    Ok(())
}

impl Plan {
    /// "2 holes Ø12.7 mm → Ø13.208 mm", each size once.
    fn summary(&self, unit: LenUnit) -> String {
        let outline = dxf::outline_index(&self.old);
        let mut rows: Vec<(&str, String, usize)> = vec![];
        for m in &self.moved {
            let what = format!("{} → {}", size_label(&m.old, unit), size_label(&m.new, unit));
            let kind = if Some(m.contour) == outline { "outline" } else { noun(&self.old[m.contour]) };
            match rows.iter_mut().find(|r| r.0 == kind && r.1 == what) {
                Some(r) => r.2 += 1,
                None => rows.push((kind, what, 1)),
            }
        }
        rows.iter()
            .map(|(kind, what, n)| if *n == 1 { format!("{kind} {what}") } else { format!("{n} {kind}s {what}") })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// What a resize would do, for the Part view to draw before it is made.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preview {
    /// The contours at their new size.
    pub after: Vec<Vec<P>>,
    /// The sizes before and after, in words; empty when nothing changes.
    pub summary: String,
}

/// Work the resize out without changing the part, or say why it can't be made.
pub fn preview(part: &Part, picks: &[usize], size: Size, same: bool, unit: LenUnit) -> Result<Preview, String> {
    let p = plan(part, picks, size, same, Say { unit, view: true })?;
    Ok(Preview { summary: p.summary(unit), after: p.moved.into_iter().map(|m| m.new).collect() })
}

/// How many contours `picks` stand for with All the same contours (FO4).
pub fn same_count(list: &[Contour], picks: &[usize]) -> usize {
    (0..list.len()).filter(|&j| picks.iter().any(|&k| k == j || (Some(j) != dxf::outline_index(list) && list[k].state == list[j].state && contours::same_shape(&list[k], &list[j])))).count()
}

/// What a resize did.
#[derive(Debug)]
pub struct Resized {
    pub message: String,
    /// The contours changed (numbers from 0).
    pub contours: Vec<usize>,
    /// The nest is out of date (FO7).
    pub nested: bool,
}

/// Resize contours `picks` (numbers from 0) of part `i`, with `same` every
/// contour like them too. The part is left as it was when refused.
#[allow(clippy::too_many_arguments)]
pub fn resize(parts: &mut [Part], sheets: &mut [Vec<Placed>], manual: &mut [Vec<ManualCut>], i: usize, picks: &[usize], size: Size, same: bool, unit: LenUnit) -> Result<Resized, String> {
    let before = parts.get(i).ok_or_else(|| format!("There is no part {} (the job has {}).", i + 1, parts.len()))?.clone();
    let p = plan(&before, picks, size, same, Say { unit, view: false })?;
    if p.moved.is_empty() {
        return Ok(Resized { message: format!("Part {} '{}' already has that size: nothing changed.", i + 1, before.name), contours: vec![], nested: false });
    }
    let what = p.summary(unit);
    let outline = dxf::outline_index(&p.old);
    let resized_outline = p.moved.iter().any(|m| Some(m.contour) == outline);
    let order = dxf::cut_order(&p.old);
    let inside = nested_inside(parts, sheets, i, &p, &order);
    // FO5: leads and joints placed on a resized contour go out or in with it.
    if let Some(t) = parts[i].tech.as_mut() {
        let follow = |ci: u8, q: P| order.get(ci as usize).and_then(|k| p.moved.iter().find(|m| m.contour == *k)).map_or(q, |m| m.follow(q));
        t.starts.iter_mut().chain(t.joint_picks.iter_mut()).flatten().for_each(|s| s.1 = follow(s.0, s.1));
        t.lead_edits.iter_mut().flatten().for_each(|e| e.at = follow(e.contour, e.at));
    }
    let map: Vec<Option<usize>> = (0..p.list.len()).map(Some).collect();
    let o = outline.map_or([0.0; 4], |k| bbox_of(&p.list[k].pts));
    breakelems::commit(parts, sheets, manual, i, &p.old, p.list, &map);
    if let Some(g) = parts[i].custom.as_mut() {
        program_follows(std::sync::Arc::make_mut(g), &p.moved, [o[0], o[1]]);
    }
    // BEV1: so does a bevel, whatever its edge's length is now.
    super::bevel::follow(&before, &mut parts[i], true, |ci, q| {
        let q = p.moved.iter().find(|m| order.get(ci) == Some(&m.contour)).map_or(q, |m| m.follow(q));
        Some((ci, [q[0] - o[0], q[1] - o[1]]))
    });
    let copies = sheets.iter().flatten().any(|pl| pl.part == i);
    let mut message = format!("Part {} '{}': {what}.", i + 1, parts[i].name);
    message.push_str(&super::smooth::lost_shared_leads(&before, &parts[i]));
    if copies && resized_outline {
        message.push_str(" Its nested copies stay where they are: check the gaps round them or nest again.");
    } else if inside {
        message.push_str(" A part nested inside it may not fit any more: check it or nest again.");
    }
    Ok(Resized { message, contours: p.moved.iter().map(|m| m.contour).collect(), nested: (copies && resized_outline) || inside })
}

/// FO7: does a hole that got smaller have another part nested in it?
fn nested_inside(parts: &[Part], sheets: &[Vec<Placed>], i: usize, p: &Plan, order: &[usize]) -> bool {
    let smaller: Vec<usize> = p.moved.iter().filter(|m| !m.bigger).filter_map(|m| order.iter().position(|&k| k == m.contour)).filter(|&ci| ci + 1 < order.len()).collect();
    if smaller.is_empty() {
        return false;
    }
    sheets.iter().any(|sheet| {
        sheet.iter().enumerate().filter(|(_, pl)| pl.part == i).any(|(a, pl)| {
            let holes = sheet_contours(&parts[i], pl);
            sheet.iter().enumerate().any(|(b, other)| {
                a != b && parts.get(other.part).is_some_and(|q| {
                    let outside = sheet_contours(q, other).pop().map(|c| c.0).unwrap_or_default();
                    outside.first().is_some_and(|&at| smaller.iter().any(|&ci| holes.get(ci).is_some_and(|h| point_in_poly(&h.0, at))))
                })
            })
        })
    })
}

/// FO8: a part opened from a machine program keeps what the program gave a
/// resized contour: its move ends, corners and joint go out or in with it,
/// and so does its lead while the pierce still lands in the scrap, and its
/// micro-joints (BL96).
fn program_follows(g: &mut CustomGeo, moved: &[Moved], shift: P) {
    let back = |q: P| [q[0] - shift[0], q[1] - shift[1]];
    let follow = |q: P| back(moved.iter().find(|m| m.held(q)).map_or(q, |m| m.follow(q)));
    for v in [&mut g.program_ends, &mut g.program_corners, &mut g.program_end_joints, &mut g.program_splits, &mut g.program_plain_ends] {
        v.iter_mut().for_each(|q| *q = follow(*q));
    }
    let o = dxf::outline_index(&g.contours);
    g.program_leads.retain_mut(|l| {
        let m = moved.iter().find(|m| m.held(l.at));
        let by = |from: P, q: P| {
            let to = m.map_or(from, |m| m.follow(from));
            back([q[0] + to[0] - from[0], q[1] + to[1] - from[1]])
        };
        let at = l.at;
        l.pierce = by(at, l.pierce);
        l.arc = l.arc.map(|(a, c, ccw)| (by(at, a), by(at, c), ccw));
        let leaves = l.out.map_or(at, |o| o.from);
        for out in [l.out.as_mut(), l.out_end.as_mut()].into_iter().flatten() {
            let from = leaves;
            out.to = by(from, out.to);
            out.arc = out.arc.map(|(c, ccw)| (by(from, c), ccw));
            out.from = by(from, out.from);
        }
        l.at = by(at, at);
        m.is_none_or(|m| {
            let scrap = |q: P| point_in_poly(&m.new, [q[0] + shift[0], q[1] + shift[1]]) != (Some(m.contour) == o);
            (dist(l.pierce, l.at) < 1e-6 || scrap(l.pierce)) && l.out_end.or(l.out).is_none_or(|x| scrap(x.to))
        })
    });
    // BL96: and each micro-joint, its re-pierce moving with its gap's end.
    for j in &mut g.program_joints {
        let m = moved.iter().find(|m| m.held(j.from));
        let by = |from: P, q: P| {
            let to = m.map_or(from, |m| m.follow(from));
            back([q[0] + to[0] - from[0], q[1] + to[1] - from[1]])
        };
        *j = crate::dxf::ProgramJoint { from: by(j.from, j.from), to: by(j.to, j.to), pierce: by(j.to, j.pierce), out: j.out.map(|q| by(j.from, q)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nest::{circle, LeadEdit, PartTech};

    const MM: LenUnit = LenUnit::Mm;

    /// A 100 × 60 plate: a Ø12.7 hole at 20, 30, the same at 50, 30, and a
    /// 20 × 10 slot round 80, 30.
    fn plate() -> Part {
        let mut slot: Vec<P> = vec![];
        for (cx, a0) in [(85.0, -90.0f64), (75.0, 90.0)] {
            for k in 0..=12 {
                let a = (a0 + 15.0 * k as f64).to_radians();
                slot.push([cx + 5.0 * a.cos(), 30.0 + 5.0 * a.sin()]);
            }
        }
        part(vec![circle(20.0, 30.0, 6.35, 24), circle(50.0, 30.0, 6.35, 24), slot])
    }

    fn part(holes: Vec<Vec<P>>) -> Part {
        let cut = |pts| Contour::new(pts, true, ContourState::Cut);
        let mut contours: Vec<Contour> = holes.into_iter().map(cut).collect();
        contours.push(cut(vec![[0.0, 0.0], [100.0, 0.0], [100.0, 60.0], [0.0, 60.0]]));
        let mut g = CustomGeo { contours, w: 100.0, h: 60.0, ..Default::default() };
        g.apply_states();
        Part::from_geo("DEMO-001".into(), g, 1, 0)
    }

    fn run(p: &mut Part, picks: &[usize], size: Size, same: bool) -> Result<Resized, String> {
        let mut parts = vec![p.clone()];
        let r = resize(&mut parts, &mut [], &mut [], 0, picks, size, same, MM)?;
        *p = parts.remove(0);
        Ok(r)
    }

    fn pts(p: &Part, k: usize) -> Vec<P> {
        contours::list(p)[k].pts.clone()
    }

    #[test]
    fn a_hole_twenty_thou_bigger_is_round_and_starts_where_it_did() {
        // FO1, FO2: the three ways to say it give the same hole.
        for size in [Size::Diameter(13.208), Size::Change(0.508), Size::Offset(0.254)] {
            let mut p = plate();
            let r = run(&mut p, &[0], size, false).unwrap();
            assert!(r.message.contains("hole Ø12.7 mm → Ø13.208 mm"), "{}", r.message);
            let h = pts(&p, 0);
            assert_eq!(h.len(), 24);
            assert!(h.iter().all(|&q| (dist(q, [20.0, 30.0]) - 6.604).abs() < 1e-9));
            assert!(dist(h[0], [26.604, 30.0]) < 1e-9);
            assert_eq!(pts(&p, 1), pts(&plate(), 1), "the other hole stays");
            assert_eq!(p.geometry().holes[0], h, "the cut follows the drawing");
        }
        let mut p = plate();
        run(&mut p, &[0], Size::Change(-0.508), false).unwrap();
        assert!((diameter(&pts(&p, 0)).unwrap() - 12.192).abs() < 1e-9);
    }

    #[test]
    fn every_hole_the_same_goes_with_it() {
        let mut p = plate();
        let r = run(&mut p, &[0], Size::Change(0.508), true).unwrap();
        assert_eq!(r.contours, vec![0, 1]);
        assert!(r.message.contains("2 holes Ø12.7 mm → Ø13.208 mm"), "{}", r.message);
    }

    #[test]
    fn a_much_bigger_hole_is_drawn_round_again() {
        let mut p = plate();
        run(&mut p, &[1], Size::Diameter(38.0), false).unwrap();
        let h = pts(&p, 1);
        assert!(h.len() >= dxf::arc_segments(19.0, std::f64::consts::TAU) && dist(h[0], [69.0, 30.0]) < 1e-9);
        assert!(dxf::signed_area(&h) > 0.0, "it still runs the same way round");
    }

    #[test]
    fn a_slot_keeps_its_centre_line_and_round_ends() {
        // FO3: 0.25 on every side is 0.5 on the length and the width.
        for by in [0.25, -0.25] {
            let mut p = plate();
            let r = run(&mut p, &[2], Size::Offset(by), false).unwrap();
            let h = pts(&p, 2);
            let Some(StdShape::Obround { c, l, w, .. }) = recognise(&h) else { panic!("{h:?}") };
            assert!(dist(c, [80.0, 30.0]) < 1e-6 && (l - 20.0 - 2.0 * by).abs() < 1e-6 && (w - 10.0 - 2.0 * by).abs() < 1e-6, "{l} × {w}");
            assert!(r.message.contains("slot 20 × 10 mm → slot"), "{}", r.message);
            for q in h.iter().filter(|q| q[0] > 84.9) {
                assert!((dist(*q, [85.0, 30.0]) - 5.0 - by).abs() < 1e-6, "{q:?}");
            }
        }
        assert!(run(&mut plate(), &[2], Size::Diameter(12.0), false).unwrap_err().contains("isn't round"));
    }

    #[test]
    fn a_square_hole_keeps_sharp_corners_whichever_way_it_runs() {
        for rev in [false, true] {
            let mut sq = vec![[40.0, 20.0], [60.0, 20.0], [60.0, 30.0], [40.0, 30.0]];
            if rev {
                sq.reverse();
            }
            let mut p = part(vec![sq]);
            run(&mut p, &[0], Size::Change(1.0), false).unwrap();
            assert_eq!((pts(&p, 0).len(), bbox_of(&pts(&p, 0))), (4, [39.5, 19.5, 60.5, 30.5]));
        }
    }

    #[test]
    fn a_size_that_does_not_fit_leaves_the_part_alone() {
        // FO6.
        let before = plate();
        let mut p = plate();
        let cases = [
            (0, Size::Change(-12.7), "nothing would be left"),
            (2, Size::Offset(-5.0), "nothing would be left"),
            (1, Size::Diameter(50.0), "contour 1"),
            (0, Size::Diameter(39.99), "the outline"),
            (0, Size::Diameter(0.0), "more than 0"),
            (0, Size::Offset(f64::NAN), "out of range"),
            (3, Size::Offset(-15.0), "run into"),
            (9, Size::Offset(1.0), "there is no contour 10"),
        ];
        for (k, size, why) in cases {
            let mut q = if why == "the outline" { part(vec![circle(20.0, 30.0, 6.35, 24)]) } else { p.clone() };
            let e = run(&mut q, &[k], size, false).unwrap_err();
            assert!(e.contains(why), "{size:?}: {e}");
        }
        // The window names them by what they are.
        let says = |k, size| preview(&before, &[k], size, false, LenUnit::Inch).unwrap_err();
        assert_eq!(says(1, Size::Diameter(50.8)), "At Ø2 in the hole would run into another hole.");
        assert!(says(0, Size::Change(-12.7)).starts_with("The hole (Ø0.5 in) is too small to come in by 0.25 in"));
        // Big enough to swallow the hole beside it without crossing it.
        let mut q = part(vec![circle(50.0, 30.0, 10.0, 24), circle(50.0, 45.0, 2.0, 24)]);
        assert!(run(&mut q, &[0], Size::Diameter(50.0), false).unwrap_err().contains("contour 2"));
        assert_eq!(contours::list(&p), contours::list(&before));
        assert!(run(&mut p, &[0], Size::Change(0.0), false).unwrap().contours.is_empty());
    }

    #[test]
    fn the_outline_grows_and_the_drawing_moves_back_to_zero() {
        // FO7: a hole stays where it was on the sheet.
        let mut parts = vec![plate()];
        let mut sheets = vec![vec![crate::nest::oriented(&parts[0], 0, 90.0, false)]];
        (sheets[0][0].x, sheets[0][0].y) = (200.0, 100.0);
        let was = sheets[0][0].map([20.0, 30.0]);
        let r = resize(&mut parts, &mut sheets, &mut [vec![]], 0, &[3], Size::Offset(1.0), false, MM).unwrap();
        assert!(r.nested && r.message.contains("outline 100 × 60 mm → 102 × 62 mm") && r.message.contains("nest again"), "{}", r.message);
        assert_eq!((parts[0].w, parts[0].h), (102.0, 62.0));
        assert!(dist(sheets[0][0].map([21.0, 31.0]), was) < 1e-9);
        // A hole alone leaves the nest as good as it was.
        let r = resize(&mut parts, &mut sheets, &mut [vec![]], 0, &[0], Size::Offset(-1.0), false, MM).unwrap();
        assert!(!r.nested);
    }

    #[test]
    fn a_hole_with_a_part_nested_in_it_says_so_when_it_gets_smaller() {
        let mut parts = vec![part(vec![circle(50.0, 30.0, 25.0, 72)]), Part { shape: crate::nest::Shape::Rectangle, custom: None, w: 30.0, h: 30.0, ..plate() }];
        let mut inner = crate::nest::oriented(&parts[1], 1, 0.0, false);
        (inner.x, inner.y) = (35.0, 15.0);
        let mut sheets = vec![vec![crate::nest::oriented(&parts[0], 0, 0.0, false), inner]];
        let r = resize(&mut parts, &mut sheets, &mut [vec![]], 0, &[0], Size::Change(1.0), false, MM).unwrap();
        assert!(!r.nested);
        let r = resize(&mut parts, &mut sheets, &mut [vec![]], 0, &[0], Size::Change(-5.0), false, MM).unwrap();
        assert!(r.nested && r.message.contains("nested inside it"), "{}", r.message);
    }

    #[test]
    fn leads_and_joints_set_by_hand_stay_on_the_edge() {
        // FO5: the hole's start and joint move out with it, a corner's stays
        // on its corner, and the other hole's stay put.
        let mut p = plate();
        let mut t = PartTech::default();
        t.starts[0] = Some((1, [56.35, 30.0]));
        t.joint_picks[0] = Some((0, [20.0, 36.35]));
        t.joint_picks[1] = Some((3, [100.0, 60.0]));
        t.lead_edits[0] = Some(LeadEdit { contour: 0, at: [13.65, 30.0], rec: 0, lead_in: Some((3.0, 90.0)), lead_out: None, same: false, kind: None, off: false });
        p.tech = Some(t);
        run(&mut p, &[0], Size::Change(0.5), false).unwrap();
        let t = p.tech.unwrap();
        assert!(dist(t.joint_picks[0].unwrap().1, [20.0, 36.6]) < 1e-9);
        assert!(dist(t.lead_edits[0].unwrap().at, [13.4, 30.0]) < 1e-9);
        assert_eq!(t.starts[0].unwrap().1, [56.35, 30.0]);
        run(&mut p, &[3], Size::Offset(2.0), false).unwrap();
        assert!(dist(p.tech.unwrap().joint_picks[1].unwrap().1, [104.0, 64.0]) < 1e-9);
    }

    #[test]
    fn a_cut_order_set_by_hand_stays() {
        // FO5.
        let mut p = plate();
        let order = vec![vec![2], vec![0, 1]];
        std::sync::Arc::make_mut(p.custom.as_mut().unwrap()).hand_order = order.clone();
        run(&mut p, &[0], Size::Change(0.508), true).unwrap();
        assert_eq!(p.custom.unwrap().hand_order, order);
    }

    #[test]
    fn a_program_lead_goes_with_its_hole_until_the_pierce_leaves_the_scrap() {
        // FO8.
        let mut p = plate();
        let g = std::sync::Arc::make_mut(p.custom.as_mut().unwrap());
        g.program_leads = vec![dxf::ProgramLead { at: [26.35, 30.0], pierce: [20.0, 30.0], ..Default::default() }];
        g.program_ends = vec![[26.35, 30.0]];
        g.program_end_joints = vec![[26.35, 30.0]];
        run(&mut p, &[0], Size::Change(1.0), false).unwrap();
        let g = p.custom.clone().unwrap();
        let l = g.program_lead(pts(&p, 0)[0]).expect("the lead is still found at the hole's start");
        assert!(dist(l.pierce, [20.5, 30.0]) < 1e-9);
        assert_eq!(g.program_end_joint(pts(&p, 0)[0]), Some(true));
        run(&mut p, &[0], Size::Diameter(5.0), false).unwrap();
        assert!(p.custom.unwrap().program_leads.is_empty());
    }

    #[test]
    fn a_built_in_shape_becomes_a_drawing_of_its_own() {
        let mut p = Part { shape: crate::nest::Shape::Disc, custom: None, w: 100.0, h: 100.0, ..plate() };
        let k = contours::list(&p).len() - 1;
        run(&mut p, &[k], Size::Diameter(99.0), false).unwrap();
        assert!(p.custom.is_some() && (p.w - 99.0).abs() < 0.01, "{}", p.w);
    }
}
