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
use std::collections::HashMap;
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
pub fn display_path(pts: &[P], closed: bool, px_per_mm: f64) -> Vec<P> {
    let stored = || {
        let mut v = pts.to_vec();
        if closed && v.len() > 1 && v[0] != v[v.len() - 1] {
            v.push(v[0]);
        }
        v
    };
    if !writes_arcs() || pts.len() < 4 || !(px_per_mm.is_finite() && crate::blm::ARC_SPAN_TOL * px_per_mm >= SKIP_BELOW_PX) {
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
            out.extend(chord_arc(f.path[q], f.path[q + 1], c, ccw, px_per_mm));
        }
        k = j;
    }
    out.extend_from_slice(&f.path[k + 1..]);
    out
}

/// The points along the arc about `c` from `a` to `b` after `a`, `b` last,
/// within SCREEN_SAG_PX of the curve. The radius goes evenly from a's to b's,
/// so the curve runs through both.
pub fn chord_arc(a: P, b: P, c: P, ccw: bool, px_per_mm: f64) -> Vec<P> {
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
    let r_px = ra.max(rb) * px_per_mm;
    let step = if r_px > SCREEN_SAG_PX { 2.0 * (1.0 - SCREEN_SAG_PX / r_px).acos() } else { sw.abs() };
    let n = ((sw.abs() / step.max(1e-6)).ceil() as usize).clamp(1, 512);
    let mut out = Vec::with_capacity(n);
    for s in 1..n {
        let t = s as f64 / n as f64;
        let (r, ang) = (ra + (rb - ra) * t, t0 + sw * t);
        out.push([c[0] + r * ang.cos(), c[1] + r * ang.sin()]);
    }
    out.push(b);
    out
}

/// Screen pixels to the millimetre of a drawing mapped by `map`.
pub fn px_per_mm(map: &dyn Fn(P) -> egui::Pos2) -> f64 {
    (map([1.0, 0.0]) - map([0.0, 0.0])).length() as f64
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
