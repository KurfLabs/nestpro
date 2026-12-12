//! Curves drawn as the machine cuts them (DR12).
//!
//! The app keeps every curve as short straight pieces (arcs split within
//! 0.1 mm, DX2). The posts that write arcs (BLM, OMAX) fit those pieces back
//! into arc moves (BL7, BL38), so a true arc is cut round even though its
//! pieces show as flats when the drawing is zoomed in. Here the same fit picks
//! out the runs the machine cuts as arcs, so the screens can draw them round
//! and leave as flats only what is really cut as flats.
//!
//! Nothing here changes a drawing or a program: it is only how a contour is
//! drawn, and what Smooth says about a part that needs no smoothing (SM22).

use crate::blm::{fit_moves, Move};
use crate::nest::P;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// The finest flat a smooth curve may show on screen, in screen pixels.
pub const SCREEN_SAG_PX: f64 = 0.25;
/// Below this many pixels for the fit's largest gap (BL38's 0.105 mm), the
/// drawing looks the same either way, so the fit is skipped.
pub const SKIP_BELOW_PX: f64 = 0.5;
/// A turn smaller than this (degrees) is a straight edge drawn in two pieces,
/// not a curve.
const STRAIGHT_DEG: f64 = 0.1;
/// Fewest straight pieces in a row, turning one way, that make a curve drawn
/// as flats (SM22).
pub const FACETED_MIN_LINES: usize = 3;
/// A turn the other way up to this (degrees) doesn't end a curve drawn as
/// flats: its points may zigzag a little off the circle.
const FLIP_DEG: f64 = 1.0;
/// Pieces looked at either side of where a closed contour starts, for an arc
/// running across it.
const SEAM_WINDOW: usize = 64;
/// Cached fits kept before the cache starts again.
const CACHE_MAX: usize = 4096;

thread_local! {
    static WRITES_ARCS: Cell<bool> = const { Cell::new(false) };
    static CACHE: RefCell<HashMap<u64, Rc<Fitted>>> = RefCell::new(HashMap::new());
}

/// Whether the chosen machine's program writes arc moves (the BLM and OMAX
/// posts do; the plain G-code post writes straight moves). The window sets
/// this for each frame; off until it does, so nothing is drawn rounder than
/// it is cut.
pub fn set_writes_arcs(on: bool) {
    WRITES_ARCS.with(|w| w.set(on));
}

pub fn writes_arcs() -> bool {
    WRITES_ARCS.with(|w| w.get())
}

/// A contour's points with the runs the machine's arc fit takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Fitted {
    /// The points in drawing order; a closed contour starts at a break the fit
    /// found (so where it is drawn from never splits an arc) and ends where it
    /// starts.
    pub path: Vec<P>,
    /// Arcs as (first point, last point, centre, counter-clockwise).
    pub arcs: Vec<(usize, usize, P, bool)>,
}

impl Fitted {
    /// Curves drawn — and cut — as flats: runs of 3 or more straight pieces
    /// the fit doesn't take, with no corner (a turn over BL7's 30°), bending
    /// one way at 2 or more of their points. Turns under a degree the other
    /// way, as in a curve whose points zigzag a little off its circle, don't
    /// end a run. As (first point, last point).
    pub fn faceted(&self) -> Vec<(usize, usize)> {
        let n = self.path.len();
        let mut in_arc = vec![false; n.saturating_sub(1)];
        for &(i, j, _, _) in &self.arcs {
            for v in &mut in_arc[i..j] {
                *v = true;
            }
        }
        let mut out = vec![];
        let mut k = 0;
        while k + 1 < n {
            if in_arc[k] {
                k += 1;
                continue;
            }
            // Pieces k..e lie outside every fitted arc.
            let mut e = k;
            while e + 1 < n && !in_arc[e] {
                e += 1;
            }
            self.flats_in(k, e, &mut out);
            k = e;
        }
        out
    }

    /// The signed turn (degrees, anticlockwise positive) at point k.
    fn turn(&self, k: usize) -> f64 {
        let (a, b, c) = (self.path[k - 1], self.path[k], self.path[k + 1]);
        let u = [b[0] - a[0], b[1] - a[1]];
        let v = [c[0] - b[0], c[1] - b[1]];
        (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]).to_degrees()
    }

    /// `faceted` over the straight pieces from point a to point b.
    fn flats_in(&self, a: usize, b: usize, out: &mut Vec<(usize, usize)>) {
        let flush = |s: usize, e: usize, bends: usize, out: &mut Vec<(usize, usize)>| {
            if e - s >= FACETED_MIN_LINES && bends >= 2 {
                out.push((s, e));
            }
        };
        // The run so far: its first point, which way it turns, how many bends.
        let (mut s, mut dir, mut bends) = (a, 0.0, 0);
        for k in a + 1..b {
            let t = self.turn(k);
            if t.abs() > crate::blm::ARC_MAX_STEP_DEG {
                flush(s, k, bends, out);
                (s, dir, bends) = (k, 0.0, 0);
            } else if t.abs() <= STRAIGHT_DEG || (dir != 0.0 && t.signum() != dir && t.abs() <= FLIP_DEG) {
                // Straight on, or a little zigzag: the run goes on.
            } else if dir != 0.0 && t.signum() != dir {
                flush(s, k, bends, out);
                (s, dir, bends) = (k - 1, t.signum(), 1);
            } else {
                dir = t.signum();
                bends += 1;
            }
        }
        flush(s, b, bends, out);
    }
}

fn key(pts: &[P], closed: bool) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    closed.hash(&mut h);
    crate::blm::adi().arc_tol.to_bits().hash(&mut h);
    for p in pts {
        p[0].to_bits().hash(&mut h);
        p[1].to_bits().hash(&mut h);
    }
    h.finish()
}

/// The machine's arc fit over a contour (BL7, BL38), cached by its points.
pub fn fitted(pts: &[P], closed: bool) -> Rc<Fitted> {
    let k = key(pts, closed);
    if let Some(f) = CACHE.with(|c| c.borrow().get(&k).cloned()) {
        return f;
    }
    let f = Rc::new(fit(pts, closed));
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= CACHE_MAX {
            c.clear();
        }
        c.insert(k, f.clone());
    });
    f
}

/// Where each move of `moves` (fitted over `path`) ends in `path`.
fn runs(path: &[P], moves: &[Move]) -> Vec<(usize, usize, Option<(P, bool)>)> {
    let mut out = vec![];
    let mut i = 0;
    for m in moves {
        match *m {
            Move::Line(_) => {
                out.push((i, i + 1, None));
                i += 1;
            }
            Move::Arc { to, center, ccw } => {
                // An arc covers at least ARC_MIN_MOVES pieces and ends on a point.
                let j = (i + 1..path.len()).find(|&j| j >= i + crate::blm::ARC_MIN_MOVES && path[j] == to).unwrap_or(path.len() - 1);
                out.push((i, j, Some((center, ccw))));
                i = j;
            }
        }
    }
    out
}

fn fitted_from(path: Vec<P>) -> Fitted {
    let moves = fit_moves(&path);
    let arcs = runs(&path, &moves).into_iter().filter_map(|(i, j, a)| a.map(|(c, ccw)| (i, j, c, ccw))).collect();
    Fitted { path, arcs }
}

fn fit(pts: &[P], closed: bool) -> Fitted {
    let mut ring: Vec<P> = pts.to_vec();
    if closed && ring.len() > 1 && ring[0] == ring[ring.len() - 1] {
        ring.pop();
    }
    if !closed || ring.len() < 4 {
        if closed && !ring.is_empty() {
            ring.push(ring[0]);
        }
        return fitted_from(ring);
    }
    let n = ring.len();
    let from = |k: usize| -> Vec<P> { ring[k..].iter().chain(ring[..k].iter()).copied().chain(std::iter::once(ring[k])).collect() };
    // A corner (a turn over BL7's 30°) is a break no arc runs through: fitted
    // from there, where the contour happens to start never splits a radius.
    let turn = |k: usize| {
        let (a, b, c) = (ring[(k + n - 1) % n], ring[k], ring[(k + 1) % n]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]).to_degrees().abs()
    };
    if let Some(k) = (0..n).find(|&k| turn(k) > crate::blm::ARC_MAX_STEP_DEG) {
        return fitted_from(from(k));
    }
    // A contour wholly on one circle can't be one arc (less than a full
    // turn), so it is fitted as two halves: no flat where it starts.
    let p0 = from(0);
    let m = n / 2;
    let (h1, h2) = (fit_moves(&p0[..=m]), fit_moves(&p0[m..]));
    if let ([Move::Arc { center: c1, ccw: w1, .. }], [Move::Arc { center: c2, ccw: w2, .. }]) = (h1.as_slice(), h2.as_slice()) {
        if w1 == w2 && (c1[0] - c2[0]).hypot(c1[1] - c2[1]) <= crate::blm::ARC_TOL {
            return Fitted { arcs: vec![(0, m, *c1, *w1), (m, n, *c2, *w2)], path: p0 };
        }
    }
    // An arc running across where the contour starts: fitted from its start.
    // (One reaching back past the window is left to the breaks below.)
    let m = (n / 2).min(SEAM_WINDOW);
    let w: Vec<P> = (0..=2 * m).map(|q| ring[(n - m + q) % n]).collect();
    if let Some((i, _, _)) = runs(&w, &fit_moves(&w)).into_iter().find(|&(i, j, a)| a.is_some() && i > 0 && i < m && j > m) {
        return fitted_from(from((n - m + i) % n));
    }
    // No corner: from a break the fit finds, the start of an arc (or the
    // end of one that runs from where the contour starts); with no arc, from
    // the sharpest bend, so a short run of finer pieces lies whole.
    let first = fitted_from(p0);
    let k = match first.arcs.first() {
        Some(&(0, j, _, _)) => j % n,
        Some(&(i, _, _, _)) => i,
        None => (0..n).max_by(|&a, &b| turn(a).total_cmp(&turn(b))).unwrap_or(0),
    };
    if k == 0 { first } else { fitted_from(from(k)) }
}

/// The points to draw a contour through, `px_per_mm` screen pixels to the
/// millimetre (DR12). Runs the machine cuts as arcs come back round to a
/// quarter of a pixel, through every one of the contour's own points; the
/// rest as stored. A closed contour ends where it starts.
#[cfg(test)]
pub fn display_path(pts: &[P], closed: bool, px_per_mm: f64) -> Vec<P> {
    display_path_in(pts, closed, px_per_mm, None)
}

/// `display_path`, round only as fine as that where the contour meets
/// `win` (mm in the contour's own frame): elsewhere arcs come as coarse
/// chords, which stay outside `win`, so the cost follows what shows, not
/// the zoom.
pub fn display_path_in(pts: &[P], closed: bool, px_per_mm: f64, win: Option<&[f64; 4]>) -> Vec<P> {
    let stored = || {
        let mut v = pts.to_vec();
        if closed && v.len() > 1 && v[0] != v[v.len() - 1] {
            v.push(v[0]);
        }
        v
    };
    if !rounds_at(px_per_mm) || pts.len() < 4 {
        return stored();
    }
    let f = fitted(pts, closed);
    if f.arcs.is_empty() {
        return stored();
    }
    let mut out = Vec::with_capacity(f.path.len() * 2);
    out.push(f.path[0]);
    let mut k = 0;
    for &(i, j, c, ccw) in &f.arcs {
        out.extend_from_slice(&f.path[k + 1..=i]);
        for q in i..j {
            out.extend(chord_arc_in(f.path[q], f.path[q + 1], c, ccw, px_per_mm, win));
        }
        k = j;
    }
    out.extend_from_slice(&f.path[k + 1..]);
    out
}

/// Whether contours are drawn round at `px_per_mm` (DR12): the machine's
/// program writes arcs and the fit's largest gap shows.
fn rounds_at(px_per_mm: f64) -> bool {
    writes_arcs() && px_per_mm.is_finite() && crate::blm::ARC_SPAN_TOL * px_per_mm >= SKIP_BELOW_PX
}

/// The drawing's own contour a cut plan's contour was made from: its
/// points in the drawing's frame (as the screen draws them), how a point is
/// placed into the plan's frame, and whether that placing mirrors.
#[derive(Clone, Copy)]
pub struct Source<'s> {
    pub pts: &'s [P],
    pub place: &'s dyn Fn(P) -> P,
    pub mirror: bool,
}

/// A point as a key, 0 and -0 as one.
fn point_key(p: P) -> [u64; 2] {
    [(p[0] + 0.0).to_bits(), (p[1] + 0.0).to_bits()]
}

fn key4(a: P, b: P) -> [u64; 4] {
    let (a, b) = (point_key(a), point_key(b));
    [a[0], a[1], b[0], b[1]]
}

/// A closed contour of the cut plan as the screen draws it, for marking
/// stretches along it (a micro-joint's gap and its dot), built once a
/// contour and frame. Distances are measured on its stored pieces from
/// pts[0], as `cnc::point_at` measures them.
pub struct DrawnContour<'a> {
    pts: &'a [P],
    /// `upto[i]`: the length from pts[0] to point i, one more for the way back.
    upto: Vec<f64>,
    /// For each stored piece (point i to the next), the chord of the drawn
    /// contour it lies on.
    chord: Vec<(P, P)>,
    /// The chords the machine cuts as arcs, each way round, with their arc.
    on_arc: HashMap<[u64; 4], (P, bool)>,
    px_per_mm: f64,
}

impl<'a> DrawnContour<'a> {
    /// `pts` drawn as `src`, the drawing's contour it was made from, is
    /// drawn (DR12): the plan's contour is those points placed, maybe the
    /// other way round, with points of its own on straight pieces (where a
    /// lead or a closing joint starts), so the curve is the drawing's. A
    /// contour that isn't those points (a beam path beside the edge, KC8,
    /// which the screens draw as its stored pieces) stays on its pieces.
    pub fn new(pts: &'a [P], src: Option<Source>, px_per_mm: f64) -> Self {
        let n = pts.len();
        let dist = |a: P, b: P| (b[0] - a[0]).hypot(b[1] - a[1]);
        let mut upto = Vec::with_capacity(n + 1);
        upto.push(0.0);
        for i in 0..n {
            upto.push(upto[i] + dist(pts[i], pts[(i + 1) % n]));
        }
        let mut on_arc = HashMap::new();
        let mut add = |a: P, b: P, c: P, ccw: bool| {
            on_arc.insert(key4(a, b), (c, ccw));
            on_arc.insert(key4(b, a), (c, !ccw));
        };
        // The plan's points that are the drawing's, when every one of the
        // drawing's is there (nothing to match when nothing is drawn round).
        let from = src.filter(|_| rounds_at(px_per_mm)).and_then(|s| {
            let placed: HashSet<[u64; 2]> = s.pts.iter().map(|&p| point_key((s.place)(p))).collect();
            let kept: Vec<usize> = (0..n).filter(|&i| placed.contains(&point_key(pts[i]))).collect();
            let found: HashSet<[u64; 2]> = kept.iter().map(|&i| point_key(pts[i])).collect();
            (kept.len() >= 3 && found.len() == placed.len()).then_some((s, kept))
        });
        let kept: Vec<usize> = match from {
            Some((s, kept)) => {
                if s.pts.len() >= 4 {
                    let f = fitted(s.pts, true);
                    for &(i, j, c, ccw) in &f.arcs {
                        let c = (s.place)(c);
                        for q in i..j {
                            add((s.place)(f.path[q]), (s.place)(f.path[q + 1]), c, ccw != s.mirror);
                        }
                    }
                }
                kept
            }
            None => (0..n).collect(),
        };
        let ring: Vec<P> = kept.iter().map(|&i| pts[i]).collect();
        let m = ring.len();
        // Piece i lies on the chord from the last point kept at or before i
        // to the next one kept.
        let mut chord = Vec::with_capacity(n);
        let mut at = m.saturating_sub(1);
        for i in 0..n {
            if kept.get((at + 1) % m.max(1)) == Some(&i) {
                at = (at + 1) % m;
            }
            chord.push((ring[at], ring[(at + 1) % m]));
        }
        DrawnContour { pts, upto, chord, on_arc, px_per_mm }
    }

    /// The stored piece `d` falls on and the point there, as `point_at`
    /// finds them.
    fn at(&self, d: f64) -> (usize, P) {
        let n = self.pts.len();
        let i = self.upto[1..].partition_point(|&end| !(end >= d)).min(n - 1);
        let (a, b) = (self.pts[i], self.pts[(i + 1) % n]);
        let l = self.upto[i + 1] - self.upto[i];
        let t = if l > 0.0 { ((d - self.upto[i]) / l).clamp(0.0, 1.0) } else { 0.0 };
        (i, [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t])
    }

    /// The stretch from `d0` to `d1` mm along the contour, on the curve as
    /// drawn: round where it is drawn round (DR12), however far in the view
    /// is; only as fine as that where it meets `win` (see `display_path_in`).
    pub fn stretch(&self, d0: f64, d1: f64, win: Option<&[f64; 4]>) -> Vec<P> {
        let n = self.pts.len();
        if n < 2 {
            return self.pts.to_vec();
        }
        let ((i0, q0), (i1, q1)) = (self.at(d0), self.at(d1));
        let i1 = i1.max(i0);
        let next = |k: usize| self.pts[(k + 1) % n];
        // The stretch's pieces, each with the stored piece it lies on.
        let mut parts = vec![];
        if i0 == i1 {
            parts.push((q0, q1, i0));
        } else {
            parts.push((q0, next(i0), i0));
            parts.extend((i0 + 1..i1).map(|k| (self.pts[k], next(k), k)));
            parts.push((self.pts[i1], q1, i1));
        }
        let dist = |a: P, b: P| (b[0] - a[0]).hypot(b[1] - a[1]);
        let mut out = vec![];
        for (a, b, k) in parts {
            let (pa, pb) = self.chord[k];
            match self.on_arc.get(&key4(pa, pb)) {
                Some(&(c, ccw)) => {
                    // The curve drawn between the chord's ends: its radius
                    // goes evenly from one end's to the other's (`chord_arc_in`).
                    // An end on (or a rounding error off) the chord's end is
                    // that end: a sweep a hair the wrong way would be a whole turn.
                    let round = |q: P| -> P {
                        if dist(q, pa) <= 1e-9 {
                            return pa;
                        }
                        if dist(q, pb) <= 1e-9 {
                            return pb;
                        }
                        let ang = |p: P| (p[1] - c[1]).atan2(p[0] - c[0]);
                        let wrap = |t: f64| (t + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
                        let (ta, tq) = (ang(pa), ang(q));
                        let sw = wrap(ang(pb) - ta);
                        let t = if sw != 0.0 { (wrap(tq - ta) / sw).clamp(0.0, 1.0) } else { 0.0 };
                        let r = dist(pa, c) + (dist(pb, c) - dist(pa, c)) * t;
                        [c[0] + r * tq.cos(), c[1] + r * tq.sin()]
                    };
                    let (a, b) = (round(a), round(b));
                    if out.is_empty() {
                        out.push(a);
                    }
                    out.extend(chord_arc_in(a, b, c, ccw, self.px_per_mm, win));
                }
                None => {
                    if out.is_empty() {
                        out.push(a);
                    }
                    out.push(b);
                }
            }
        }
        out
    }

    /// The point `d` mm along the contour, on the curve as drawn.
    pub fn point(&self, d: f64) -> P {
        self.stretch(d, d, None)[0]
    }
}

/// The points along the arc about `c` from `a` to `b` after `a`, `b` last,
/// within SCREEN_SAG_PX of the curve. The radius goes evenly from a's to b's,
/// so the curve runs through both.
#[cfg(test)]
pub fn chord_arc(a: P, b: P, c: P, ccw: bool, px_per_mm: f64) -> Vec<P> {
    chord_arc_in(a, b, c, ccw, px_per_mm, None)
}

/// `chord_arc`, as fine as that only where the arc meets `win` (mm); see
/// `display_path_in`.
pub fn chord_arc_in(a: P, b: P, c: P, ccw: bool, px_per_mm: f64, win: Option<&[f64; 4]>) -> Vec<P> {
    let (ra, rb) = ((a[0] - c[0]).hypot(a[1] - c[1]), (b[0] - c[0]).hypot(b[1] - c[1]));
    let t0 = (a[1] - c[1]).atan2(a[0] - c[0]);
    let mut sw = (b[1] - c[1]).atan2(b[0] - c[0]) - t0;
    if ccw {
        while sw < 0.0 {
            sw += std::f64::consts::TAU;
        }
    } else {
        while sw > 0.0 {
            sw -= std::f64::consts::TAU;
        }
    }
    let mut out = Vec::new();
    crate::view::arc_into(&mut out, c, ra, rb, t0, sw, px_per_mm, win);
    // The curve ends exactly on the contour's own point.
    match out.last_mut() {
        Some(l) => *l = b,
        None => out.push(b),
    }
    out
}

/// What a part's contours are, for Smooth's message (SM22): the contours
/// (numbered from 1) with a curve the arc fit takes, and those with a curve
/// drawn as flats; only contours `picks` (from 0) when given.
pub fn curve_report(contours: &[crate::dxf::Contour], picks: Option<&[usize]>) -> (Vec<usize>, Vec<usize>) {
    let (mut arcs, mut flats) = (vec![], vec![]);
    for (k, c) in contours.iter().enumerate().filter(|(k, _)| picks.is_none_or(|p| p.contains(k))) {
        let f = fitted(&c.pts, c.closed);
        if !f.arcs.is_empty() {
            arcs.push(k + 1);
        }
        if !f.faceted().is_empty() {
            flats.push(k + 1);
        }
    }
    (arcs, flats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dxf::{arc_points, Contour, ContourState};
    use std::f64::consts::{FRAC_PI_2, PI, TAU};

    /// A made-up slot 0.6 in wide (15.24 mm) and 100 mm long, its ends true
    /// half circles split as the import splits arcs (DX2).
    fn slot() -> Vec<P> {
        let r = 7.62;
        let mut pts = vec![[0.0, -r], [100.0, -r]];
        pts.extend(arc_points([100.0, 0.0], r, -FRAC_PI_2, PI).into_iter().skip(1));
        pts.push([0.0, r]);
        pts.extend(arc_points([0.0, 0.0], r, FRAC_PI_2, PI).into_iter().skip(1));
        pts.pop();
        pts
    }

    fn polygon(c: P, r: f64, n: usize) -> Vec<P> {
        (0..n).map(|k| k as f64 * TAU / n as f64).map(|a| [c[0] + r * a.cos(), c[1] + r * a.sin()]).collect()
    }

    fn dist_to_chords(q: P, pts: &[P]) -> f64 {
        pts.windows(2)
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                let d = [b[0] - a[0], b[1] - a[1]];
                let l2 = d[0] * d[0] + d[1] * d[1];
                let t = if l2 > 0.0 { (((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
                (q[0] - a[0] - t * d[0]).hypot(q[1] - a[1] - t * d[1])
            })
            .fold(f64::MAX, f64::min)
    }

    /// DR12: a slot's true half-circle ends are drawn round, through every
    /// stored point, and never further from the stored pieces than BL38 lets
    /// the machine's arc be.
    #[test]
    fn a_slots_true_arc_ends_are_drawn_round() {
        set_writes_arcs(true);
        let pts = slot();
        let f = fitted(&pts, true);
        assert_eq!(f.arcs.len(), 2, "two half-circle ends: {:?}", f.arcs);
        assert!(f.faceted().is_empty());
        let ppm = 60.0;
        let shown = display_path(&pts, true, ppm);
        assert!(shown.len() > pts.len() * 3, "drawn finer than stored: {} vs {}", shown.len(), pts.len());
        for p in &pts {
            assert!(shown.contains(p), "every stored point is kept");
        }
        let off = shown.iter().map(|&q| dist_to_chords(q, &f.path)).fold(0.0, f64::max);
        assert!(off <= crate::blm::ARC_SPAN_TOL + 1e-9, "{off} mm off the stored pieces");
        // The points added lie on the ends' circles.
        for q in shown.iter().filter(|q| !pts.contains(q)) {
            let off = [[100.0, 0.0], [0.0, 0.0]].iter().map(|c| ((q[0] - c[0]).hypot(q[1] - c[1]) - 7.62).abs()).fold(f64::MAX, f64::min);
            assert!(off < 1e-6, "{q:?} is {off} mm off the circle");
        }
        set_writes_arcs(false);
    }

    /// DR12: a micro-joint's gap on a slot's round end lies on the curve as
    /// drawn, not on the stored pieces, so zoomed in it still covers the
    /// contour; on the straight side it is the stored line.
    #[test]
    fn a_joint_on_a_round_end_sits_on_the_curve_drawn() {
        set_writes_arcs(true);
        let pts = slot();
        let ppm = 1e5;
        // 100 mm along the bottom, then into the right-hand end.
        let (d0, d1) = (101.0, 103.5);
        let own = Source { pts: &pts, place: &|p| p, mirror: false };
        let drawn = DrawnContour::new(&pts, Some(own), ppm);
        let gap = drawn.stretch(d0, d1, None);
        assert!(gap.len() > 10, "drawn round: {} points", gap.len());
        for q in &gap {
            let off = ((q[0] - 100.0).hypot(q[1]) - 7.62).abs();
            assert!(off < 1e-9, "{q:?} is {off} mm off the round end");
        }
        // Its ends are where the joint starts and ends, on the curve.
        let ends = [crate::cnc::point_at(&pts, d0), crate::cnc::point_at(&pts, d1)];
        for (q, e) in [gap[0], gap[gap.len() - 1]].iter().zip(ends) {
            assert!((q[0] - e[0]).hypot(q[1] - e[1]) < crate::blm::ARC_SPAN_TOL);
        }
        // One point: the joint's middle, on the curve.
        let mid = drawn.point(102.0);
        assert!(((mid[0] - 100.0).hypot(mid[1]) - 7.62).abs() < 1e-9);
        // On the straight bottom: the stored line itself.
        assert_eq!(drawn.stretch(40.0, 41.0, None), vec![[40.0, -7.62], [41.0, -7.62]]);
        // A beam path beside the edge (KC8) isn't the drawing's points: its
        // gap stays on its own pieces, as the path is drawn.
        let beam: Vec<P> = pts.iter().map(|p| [p[0] * 1.02, p[1] * 1.02]).collect();
        assert!(!fitted(&beam, true).arcs.is_empty(), "its own pieces fit arcs");
        let ring: Vec<P> = beam.iter().chain(beam.first()).copied().collect();
        for q in DrawnContour::new(&beam, Some(own), ppm).stretch(d0, d1 + 5.0, None) {
            assert!(dist_to_chords(q, &ring) < 1e-9, "{q:?} is off the beam path's pieces");
        }
        set_writes_arcs(false);
        // A machine that cuts flats: the stored pieces.
        let flat = DrawnContour::new(&pts, Some(Source { pts: &pts, place: &|p| p, mirror: false }), ppm).stretch(d0, d1, None);
        assert!(flat.iter().skip(1).take(flat.len() - 2).all(|q| pts.contains(q)));
    }

    /// DR12: a gap that starts or ends right on a point of a curve is that
    /// stretch of the curve, never a whole turn round its centre.
    #[test]
    fn a_gap_ending_on_a_curves_point_is_no_whole_turn() {
        set_writes_arcs(true);
        let r = 25.0;
        let mut drawing = vec![[0.0, -r], [200.0, -r]];
        drawing.extend(arc_points([200.0, 0.0], r, -FRAC_PI_2, PI).into_iter().skip(1));
        drawing.push([0.0, r]);
        drawing.extend(arc_points([0.0, 0.0], r, FRAC_PI_2, PI).into_iter().skip(1));
        drawing.pop();
        let place = |p: P| [17.0 - p[0], 3.0 + p[1]];
        let plan: Vec<P> = drawing.iter().map(|&p| place(p)).collect();
        let drawn = DrawnContour::new(&plan, Some(Source { pts: &drawing, place: &place, mirror: true }), 100.0);
        let len = |q: &[P]| q.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum::<f64>();
        for &d in &drawn.upto {
            for (d0, d1) in [(d, d + 1.0), (d - 1.0, d)] {
                let l = len(&drawn.stretch(d0, d1, None));
                assert!(l < 1.01, "{l} mm drawn for a 1 mm gap from {d0}");
            }
        }
        set_writes_arcs(false);
    }

    /// DR12: a joint lies on the edge as drawn wherever the plan's contour
    /// comes from: turned, mirrored and cut the other way round on the
    /// sheet, with a point of its own on a straight piece, and with a
    /// drawing point that sits on the straight line between its neighbours
    /// (a bend of five pieces with one split in two: drawn flat, where the
    /// five alone would be an arc).
    #[test]
    fn a_joint_lies_on_the_edge_drawn_however_its_contour_is_placed() {
        set_writes_arcs(true);
        let ppm = 1e5;
        // A plate with a 2 mm bend at one corner in five pieces, the middle
        // one split at its middle.
        let bend: Vec<P> = (0..=5).map(|k| (k as f64 * 18.0 - 90.0).to_radians()).map(|t| [20.0 + 2.0 * t.cos(), 2.0 + 2.0 * t.sin()]).collect();
        let mid = [(bend[2][0] + bend[3][0]) / 2.0, (bend[2][1] + bend[3][1]) / 2.0];
        let plate: Vec<P> = [&[[0.0, 0.0]], &bend[..3], &[mid], &bend[3..], &[[22.0, 20.0], [0.0, 20.0]]].concat();
        for drawing in [slot(), plate] {
            for mirror in [false, true] {
                let place = move |p: P| {
                    let (s, c) = 0.7f64.sin_cos();
                    let x = if mirror { -p[0] } else { p[0] };
                    [300.0 + x * c - p[1] * s, 50.0 + x * s + p[1] * c]
                };
                let edge: Vec<P> = display_path(&drawing, true, ppm).into_iter().map(place).collect();
                // The plan: placed, the other way round, started halfway
                // along a piece with a point of its own.
                let mut plan: Vec<P> = drawing.iter().map(|&p| place(p)).collect();
                plan.reverse();
                let n = plan.len();
                let k = n / 3;
                let half = [(plan[k][0] + plan[k + 1][0]) / 2.0, (plan[k][1] + plan[k + 1][1]) / 2.0];
                let plan = crate::cnc::start_at_point(plan, half);
                assert_eq!(plan.len(), n + 1);
                let drawn = DrawnContour::new(&plan, Some(Source { pts: &drawing, place: &place, mirror }), ppm);
                let per = crate::nest::perimeter(&plan);
                for d in (0..200).map(|q| q as f64 * per / 200.0) {
                    for q in drawn.stretch(d, d + 0.6, None) {
                        let off = dist_to_chords(q, &edge);
                        assert!(off < 0.5 / ppm, "mirror {mirror}: {q:?} at {d} mm is {off} mm off the edge");
                    }
                }
            }
        }
        set_writes_arcs(false);
    }

    /// DR12: where a contour starts doesn't split an arc into an arc and a
    /// flat: a slot stored from the middle of one end is still two arcs.
    #[test]
    fn a_contour_started_mid_arc_keeps_its_arc_whole() {
        let mut pts = slot();
        let k = pts.len() - 6;
        pts.rotate_left(k);
        let f = fitted(&pts, true);
        assert_eq!(f.arcs.len(), 2, "{:?}", f.arcs);
        // A plate edge bending 30° round R5 in three pieces (each sags
        // 0.02 mm), the contour starting in the middle of the bend: still
        // one arc.
        let bend: Vec<P> = (0..4).map(|k| (-90.0 + 10.0 * k as f64).to_radians()).map(|a| [100.0 + 5.0 * a.cos(), 5.0 + 5.0 * a.sin()]).collect();
        let far = [bend[3][0] + 50.0 * 30f64.to_radians().cos(), bend[3][1] + 50.0 * 30f64.to_radians().sin()];
        let mut plate = vec![[0.0, 0.0]];
        plate.extend(bend.iter().copied());
        plate.extend([far, [0.0, 60.0]]);
        plate.rotate_left(3);
        let f = fitted(&plate, true);
        assert_eq!(f.arcs.len(), 1, "{:?}", f.path);
        assert!(f.faceted().is_empty());
        // No corner anywhere: a closed R10 curve of three fine 6° pieces and
        // nineteen 18° ones (each sagging 0.12 mm, cut as flats), starting
        // inside the fine run: the fine run is still one arc.
        let ring = |fine: f64, n_fine: usize, coarse: f64, n: usize, from: usize| -> Vec<P> {
            let mut a = 0.0f64;
            let mut v: Vec<P> = vec![];
            for k in 0..n {
                v.push([10.0 * a.to_radians().cos(), 10.0 * a.to_radians().sin()]);
                a += if k < n_fine { fine } else { coarse };
            }
            v.rotate_left(from);
            v
        };
        let f = fitted(&ring(6.0, 3, 18.0, 22, 1), true);
        assert_eq!(f.arcs.len(), 1, "{:?}", f.arcs);
        assert!(!f.faceted().is_empty(), "the coarse pieces are flats");
        // Three coarse 20° pieces and sixty fine 5° ones, starting inside the
        // coarse run: the coarse run is still one curve drawn as flats.
        let f = fitted(&ring(20.0, 3, 5.0, 63, 1), true);
        assert!(!f.faceted().is_empty(), "{:?}", f.arcs);
        // An R10 arc of 18 pieces that sag 0.15 mm (cut as flats) closed by
        // an R1 cap of three 28° pieces, joined without a corner; the contour
        // starts inside the cap, whose bends are the sharpest: the cap is
        // still one arc.
        let al = (2.0 * 42f64.to_radians().sin() / 20.0).asin();
        let major: Vec<P> = (0..=18).map(|k| al + (TAU - 2.0 * al) * k as f64 / 18.0).map(|a| [10.0 * a.cos(), 10.0 * a.sin()]).collect();
        let cx = 10.0 * al.cos() - 42f64.to_radians().cos();
        let mut egg = major;
        egg.extend([-14.0f64, 14.0].map(|d| [cx + d.to_radians().cos(), d.to_radians().sin()]));
        let last = egg.len() - 1;
        egg.rotate_left(last);
        let f = fitted(&egg, true);
        assert!(f.arcs.iter().any(|&(i, j, _, _)| j - i == 3), "{:?}", f.arcs);
        // A round hole is two arcs, no flat.
        let f = fitted(&polygon([0.0, 0.0], 3.0, 24), true);
        assert_eq!(f.arcs.len(), 2);
        assert_eq!(f.arcs[0].0, 0);
        assert_eq!(f.arcs[1].1, f.path.len() - 1);
    }

    /// DR12: a curve drawn as flats the machine cuts as flats stays flats,
    /// and SM22 names it; a small one BL38 takes is drawn round.
    #[test]
    fn flats_the_machine_cuts_stay_flats() {
        set_writes_arcs(true);
        // Ø100 drawn as 16 lines: each sags 0.96 mm, over BL38's 0.105 mm.
        let big = polygon([0.0, 0.0], 50.0, 16);
        let f = fitted(&big, true);
        assert!(f.arcs.is_empty());
        assert_eq!(f.faceted().len(), 1, "one curve drawn as flats");
        let mut closed = big.clone();
        closed.push(big[0]);
        assert_eq!(display_path(&big, true, 50.0), closed, "drawn as stored");
        // Ø6 drawn as 16 lines: each sags 0.06 mm, so the machine cuts it round.
        let small = polygon([0.0, 0.0], 3.0, 16);
        assert_eq!(fitted(&small, true).arcs.len(), 2);
        assert!(display_path(&small, true, 50.0).len() > 17);
        // A plain rectangle: no arcs, no curves.
        let rect = vec![[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]];
        let f = fitted(&rect, true);
        assert!(f.arcs.is_empty() && f.faceted().is_empty());
        set_writes_arcs(false);
    }

    /// DR12: a machine whose program writes only straight moves, or a view
    /// too small to show the difference, draws the stored points.
    #[test]
    fn straight_move_machines_draw_the_stored_points() {
        let pts = slot();
        let mut closed = pts.clone();
        closed.push(pts[0]);
        set_writes_arcs(false);
        assert_eq!(display_path(&pts, true, 60.0), closed);
        set_writes_arcs(true);
        assert_eq!(display_path(&pts, true, 1.0), closed, "0.105 mm is a tenth of a pixel here");
        set_writes_arcs(false);
    }

    /// SM22: which contours already are true arcs, which have flats.
    #[test]
    fn the_curve_report_tells_true_arcs_from_flats() {
        let cs = vec![
            Contour::new(slot(), true, ContourState::Cut),
            Contour::new(polygon([200.0, 0.0], 50.0, 16), true, ContourState::Cut),
            Contour::new(vec![[0.0, 0.0], [300.0, 0.0], [300.0, 100.0], [0.0, 100.0]], true, ContourState::Cut),
        ];
        assert_eq!(curve_report(&cs, None), (vec![1], vec![2]));
        assert_eq!(curve_report(&cs, Some(&[1, 2])), (vec![], vec![2]));
    }

    /// The pieces between two points of an arc keep to it.
    #[test]
    fn chord_arc_follows_the_circle() {
        let (a, b) = ([10.0, 0.0], [0.0, 10.0]);
        let pts = chord_arc(a, b, [0.0, 0.0], true, 100.0);
        assert_eq!(*pts.last().unwrap(), b);
        assert!(pts.iter().all(|q| (q[0].hypot(q[1]) - 10.0).abs() < 1e-9));
        let mut prev = a;
        for q in &pts {
            let mid = [(prev[0] + q[0]) / 2.0, (prev[1] + q[1]) / 2.0];
            assert!((10.0 - mid[0].hypot(mid[1])) * 100.0 <= SCREEN_SAG_PX + 1e-9);
            prev = *q;
        }
        // Clockwise goes the short way round too.
        let cw = chord_arc(b, a, [0.0, 0.0], false, 100.0);
        assert!(cw.iter().all(|q| q[0] >= -1e-9 && q[1] >= -1e-9));
    }
}
