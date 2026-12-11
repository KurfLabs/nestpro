//! True-shape strip ("band") nesting, modelled on Lantek Expert's own engine
//! (MECHANICS.md "True-shape strip nesting").
//!
//! In shop terms: every part, at every orientation it may take, is cut into thin
//! strips side by side along the sheet's X. Each strip keeps the stretches of Y the
//! part covers, worked out from the outline grown by half the part gap, so two grown
//! outlines that touch are one gap apart. Holes stay open. The sheet is cut into
//! strips too; each sheet strip keeps the stretches of Y that are still free. A part
//! is placed by lining its first strip up with a sheet strip and dropping it down in
//! Y to the lowest height where every stretch it covers sits in free space. When it
//! is placed, its stretches are taken out of the sheet's free lists, so the holes of
//! a placed part stay free and later, smaller parts can drop into them.
//!
//! All strip coordinates are integers of 0.1 mm, like the original (which
//! truncates v·10). The rebuild rounds outward (floor/ceil) instead of
//! truncating, so a profile always covers its grown outline.

use crate::nest::P;

/// Strip units per mm (0.1 mm).
pub const UNITS: f64 = 10.0;
/// Narrowest strip, in units: 0.5 mm (B091 "minimum strip width", built-in
/// value 5). Strips are never cut narrower than this.
pub const MIN_STRIP: i32 = 5;
/// A straight edge running along Y and longer than this (mm) puts a strip
/// boundary where it lies, so straight sides fall on strip edges.
pub const SPLIT_EDGE: f64 = 1.0;
/// Slabs are opened by this much (mm) so an edge lying exactly one grown distance
/// away doesn't count as inside the strip (rebuild's numeric guard).
const EPS: f64 = 1e-4;

/// One strip: X from `x0` to `x1` and its sorted, disjoint Y stretches `[lo, hi]`.
/// In a part's profile the stretches are material; on a sheet they are free space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Strip {
    pub x0: i32,
    pub x1: i32,
    pub iv: Vec<(i32, i32)>,
}

/// A part (or a module of parts) at one orientation, cut into strips (the
/// original's strip structure). Local coordinates: the grown outline's box starts at
/// (0, 0); the part's own footprint starts at (`grow`, `grow`) mm.
#[derive(Clone, Debug)]
pub struct Profile {
    pub strips: Vec<Strip>,
    /// Size of the grown box along X, and the top of the highest stretch, in units.
    pub sx: i32,
    pub sy: i32,
    /// Centre of gravity of the strip profile, local mm (area-weighted mean over
    /// all stretches).
    pub cg: (f64, f64),
    /// How far (mm) the outline was grown: half the part gap plus the rebuild's guard.
    pub grow: f64,
}

impl Profile {
    /// Same strips (orientations that look alike are tried once).
    pub fn same(&self, o: &Profile) -> bool {
        self.sx == o.sx && self.sy == o.sy && self.strips == o.strips
    }
}

/// Merge overlapping or touching stretches (the original keeps a strip's
/// stretches as a union).
fn merge<T: Copy + PartialOrd>(mut v: Vec<(T, T)>) -> Vec<(T, T)> {
    v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<(T, T)> = Vec::with_capacity(v.len());
    for (lo, hi) in v {
        match out.last_mut() {
            Some(l) if lo <= l.1 => {
                if hi > l.1 {
                    l.1 = hi;
                }
            }
            _ => out.push((lo, hi)),
        }
    }
    out
}

/// The Y stretches the material covers anywhere in the slab `a ≤ x ≤ b`: the
/// projection onto Y of (shape ∩ slab). It is the union of the Y extents of the
/// edges clipped to the slab and of the cuts along the slab's two side lines
/// (paired odd/even, the way the original pairs its cut points).
/// Concave notches and holes that cross the whole slab give separate stretches.
fn slab_cover(edges: &[(P, P)], ids: &[u32], a: f64, b: f64) -> Vec<(f64, f64)> {
    let mut iv: Vec<(f64, f64)> = vec![];
    let (mut ca, mut cb): (Vec<f64>, Vec<f64>) = (vec![], vec![]);
    for &i in ids {
        let (p, q) = edges[i as usize];
        let dx = q[0] - p[0];
        for (c, cut) in [(a, &mut ca), (b, &mut cb)] {
            if (p[0] <= c) != (q[0] <= c) {
                cut.push(p[1] + (c - p[0]) / dx * (q[1] - p[1]));
            }
        }
        let (lo, hi) = (p[0].min(q[0]), p[0].max(q[0]));
        if hi < a || lo > b {
            continue;
        }
        if dx.abs() < 1e-12 {
            iv.push((p[1].min(q[1]), p[1].max(q[1])));
            continue;
        }
        let (ta, tb) = ((a - p[0]) / dx, (b - p[0]) / dx);
        let (t0, t1) = (ta.min(tb).max(0.0), ta.max(tb).min(1.0));
        if t0 > t1 {
            continue;
        }
        let (y0, y1) = (p[1] + t0 * (q[1] - p[1]), p[1] + t1 * (q[1] - p[1]));
        iv.push((y0.min(y1), y0.max(y1)));
    }
    for mut cut in [ca, cb] {
        cut.sort_by(f64::total_cmp);
        for w in cut.chunks_exact(2) {
            iv.push((w[0], w[1]));
        }
    }
    merge(iv)
}

/// Build the strip profile of a shape.
///
/// `polys` are the shape's contours in footprint coordinates (box `0..w` × `0..h`),
/// taken even-odd: outlines plus the holes that stay open. The outline is grown by
/// `grow` mm (the original offsets by half the gap). The rebuild grows it as a
/// square around every point (the slab is widened by `grow` and every stretch
/// lengthened by `grow` at both ends) — a little more than a round offset on
/// slanted edges, never less, so the gap always holds (design choice).
/// `band` is the strip width in units (B057).
pub fn profile(polys: &[Vec<P>], w: f64, h: f64, grow: f64, band: i32) -> Profile {
    profile_with(polys, w, h, grow, band, split_at_straight_edges)
}

/// A strip boundary where a straight edge runs along Y, if both pieces stay
/// ≥ 0.5 mm. `bx` holds the boundaries so far, sorted; `sx` is the end of the
/// last strip.
///
/// Which side the material is on is an even-odd count of the edges crossing a
/// line through the edge's middle. Only edges whose Y range holds that middle
/// can cross it, so the edges are first sorted into rows of Y and only the
/// middle's row is counted; and an edge is not looked at when neither of its
/// two possible boundaries has room. Both give the same boundaries as counting
/// every edge (a block of many parts has thousands).
fn split_at_straight_edges(edges: &[(P, P)], bx: &mut Vec<i32>, sx: i32, grow: f64) {
    let (mut ylo, mut yhi) = (f64::INFINITY, f64::NEG_INFINITY);
    for &(p, q) in edges {
        ylo = ylo.min(p[1]).min(q[1]);
        yhi = yhi.max(p[1]).max(q[1]);
    }
    let rows = ((edges.len() as f64).sqrt() as usize).clamp(1, 512);
    // Never falls as y grows, so an edge's rows run from its lowest end's to
    // its highest end's.
    let row_of = |y: f64| -> usize { if rows == 1 || yhi <= ylo { 0 } else { (((y - ylo) / (yhi - ylo) * rows as f64) as usize).min(rows - 1) } };
    let mut by_row: Vec<Vec<u32>> = vec![vec![]; rows];
    for (ei, &(p, q)) in edges.iter().enumerate() {
        let (r0, r1) = (row_of(p[1].min(q[1])), row_of(p[1].max(q[1])));
        for r in by_row.iter_mut().take(r1 + 1).skip(r0) {
            r.push(ei as u32);
        }
    }
    let room = |bx: &[i32], s: i32| -> Option<usize> {
        let i = bx.partition_point(|&x| x < s);
        let prev = if i > 0 { bx[i - 1] } else { i32::MIN / 2 };
        let next = bx.get(i).copied().unwrap_or(sx);
        (s - prev >= MIN_STRIP && next - s >= MIN_STRIP).then_some(i)
    };
    for &(p, q) in edges {
        if (p[0] - q[0]).abs() > 1e-6 || (p[1] - q[1]).abs() <= SPLIT_EDGE {
            continue;
        }
        let e = (p[0] + q[0]) / 2.0;
        let my = (p[1] + q[1]) / 2.0;
        // Material on the left: the grown edge is at e + grow (local e + 2·grow);
        // on the right: at e − grow (local e).
        let (left, right) = (((e + 2.0 * grow) * UNITS).ceil() as i32, (e * UNITS).floor() as i32);
        if room(bx, left).is_none() && room(bx, right).is_none() {
            continue;
        }
        let pt = [e - 1e-3, my];
        let mut c = false;
        for &i in &by_row[row_of(my)] {
            let (a, b) = edges[i as usize];
            if (a[1] > pt[1]) != (b[1] > pt[1]) && pt[0] < (b[0] - a[0]) * (pt[1] - a[1]) / (b[1] - a[1]) + a[0] {
                c = !c;
            }
        }
        let s = if c { left } else { right };
        if let Some(i) = room(bx, s) {
            bx.insert(i, s);
        }
    }
}

fn profile_with(polys: &[Vec<P>], w: f64, h: f64, grow: f64, band: i32, split: impl Fn(&[(P, P)], &mut Vec<i32>, i32, f64)) -> Profile {
    let band = band.max(MIN_STRIP);
    let sx = ((w + 2.0 * grow) * UNITS).ceil().max(1.0) as i32;
    let box_top = ((h + 2.0 * grow) * UNITS).ceil().max(1.0) as i32;
    let edges: Vec<(P, P)> = polys.iter().filter(|p| p.len() >= 2).flat_map(|p| (0..p.len()).map(move |i| (p[i], p[(i + 1) % p.len()]))).filter(|(a, b)| a != b).collect();
    // A regular grid of width B057 from local X = 0; the last strip is cut back
    // to the end (a sliver under 0.5 mm joins the strip before it).
    let mut bx: Vec<i32> = (0..).map(|k| k * band).take_while(|&x| x < sx).collect();
    while bx.len() > 1 && sx - bx[bx.len() - 1] < MIN_STRIP {
        bx.pop();
    }
    split(&edges, &mut bx, sx, grow);
    bx.push(sx);
    let n = bx.len() - 1;
    // Edges by the strips they reach (slab of strip k, footprint coordinates:
    // [bx[k]/10 − 2·grow, bx[k+1]/10]).
    let mut buckets: Vec<Vec<u32>> = vec![vec![]; n];
    for (ei, &(p, q)) in edges.iter().enumerate() {
        let (lo, hi) = (p[0].min(q[0]), p[0].max(q[0]));
        let k0 = bx[1..].partition_point(|&x| (x as f64) / UNITS < lo - 1e-6);
        let k1 = bx[..n].partition_point(|&x| (x as f64) / UNITS - 2.0 * grow <= hi + 1e-6);
        for b in buckets.iter_mut().take(k1).skip(k0) {
            b.push(ei as u32);
        }
    }
    let mut strips: Vec<Strip> = Vec::with_capacity(n);
    for k in 0..n {
        let (a, b) = (bx[k] as f64 / UNITS - 2.0 * grow + EPS, bx[k + 1] as f64 / UNITS - EPS);
        let cover = slab_cover(&edges, &buckets[k], a, b);
        // Local Y = footprint Y + grow; each stretch lengthened by grow at both ends.
        let iv: Vec<(i32, i32)> = cover.iter().map(|&(lo, hi)| (((lo * UNITS).floor() as i32).max(0), (((hi + 2.0 * grow) * UNITS).ceil() as i32).min(box_top))).collect();
        strips.push(Strip { x0: bx[k], x1: bx[k + 1], iv: merge(iv) });
    }
    // Nothing found → the part's box.
    if strips.iter().all(|s| s.iv.is_empty()) {
        for s in &mut strips {
            s.iv = vec![(0, box_top)];
        }
    }
    // Neighbouring strips with the same stretches become one wider strip.
    let mut merged: Vec<Strip> = Vec::with_capacity(strips.len());
    for s in strips {
        match merged.last_mut() {
            Some(l) if l.iv == s.iv => l.x1 = s.x1,
            _ => merged.push(s),
        }
    }
    // Centre of gravity of the stretches.
    let (mut m, mut mx, mut my) = (0.0, 0.0, 0.0);
    for s in &merged {
        let wdt = (s.x1 - s.x0) as f64;
        for &(lo, hi) in &s.iv {
            let a = wdt * (hi - lo) as f64;
            m += a;
            mx += a * (s.x0 + s.x1) as f64 / 2.0;
            my += a * (lo + hi) as f64 / 2.0;
        }
    }
    let cg = if m > 0.0 { (mx / m / UNITS, my / m / UNITS) } else { (sx as f64 / 2.0 / UNITS, box_top as f64 / 2.0 / UNITS) };
    let sy = merged.iter().flat_map(|s| s.iv.iter().map(|v| v.1)).max().unwrap_or(box_top);
    Profile { strips: merged, sx, sy, cg, grow }
}

/// A spot found for a profile: its local origin at (`px`, `py`) units on the sheet,
/// the method's cost there and the cost's second key.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub px: i32,
    pub py: i32,
    /// X of the first strip where the profile fitted (where the next search for
    /// it may start).
    pub first: i32,
    pub cost: f64,
    pub key2: Option<f64>,
}

/// What is known about dropping one profile at one sheet strip. Placing only
/// ever takes free space away, so a drop can only end higher than it did
/// before, and one that found no room never finds any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Known {
    /// No room at any height, for the rest of this sheet.
    Never,
    /// It fits at this Y, and nothing was placed over its X range since.
    At(i32),
    /// No fit below this Y: where it fitted before a part was placed over its
    /// X range, or where a drop was stopped because the spot could not win.
    From(i32),
}

/// How a drop ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dropped {
    /// No room at any height.
    No,
    /// The lowest Y where it fits.
    At(i32),
    /// Stopped on the way up: no fit below this Y, the rest not looked at.
    Above(i32),
}

/// Drops already worked out for one profile on one sheet, by the X of the sheet
/// strip (rebuild's speed-up; the original re-drops).
#[derive(Clone, Debug, Default)]
pub struct Memo {
    seen: usize,
    drops: std::collections::HashMap<i32, Known, std::hash::BuildHasherDefault<StripHasher>>,
    /// The (part strip, sheet strip) pairs of the drop in hand (kept between
    /// drops so the list isn't allocated each time).
    pairs: Vec<(u32, u32)>,
}

/// Hash of a strip's X for `Memo`: one multiplication, folded so both halves
/// of the result are mixed. The map is only ever looked up by X or changed
/// entry by entry, so its order plays no part in any result.
#[derive(Clone, Copy, Debug, Default)]
pub struct StripHasher(u64);

impl std::hash::Hasher for StripHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    fn write_i32(&mut self, v: i32) {
        let h = (v as u32 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = h ^ (h >> 32);
    }
}

/// The Y that puts a part stretch `lo..hi` (local) at the bottom of the first
/// free stretch it fits in at height `y` or above; a result at or below `y`
/// means it fits at `y`. None: no free stretch reaches that high and is long
/// enough. `free` is sorted and disjoint.
#[inline]
fn lowest_fit(free: &[(i32, i32)], lo: i32, hi: i32, y: i32) -> Option<i32> {
    let (len, need) = (hi - lo, y + hi);
    free.iter().find(|f| f.1 >= need && f.1 - f.0 >= len).map(|f| f.0 - lo)
}

/// The sheet's strips with their free stretches.
#[derive(Clone, Debug)]
pub struct Sheet {
    pub strips: Vec<Strip>,
    /// X range of every part placed so far, in order (for `Memo`).
    placed: Vec<(i32, i32)>,
    /// Usable area, units.
    pub x0: i32,
    pub x1: i32,
    pub y0: i32,
    pub y1: i32,
}

impl Sheet {
    /// A sheet whose usable area (mm) is `x0..x1` × `y0..y1`
    /// is cut into a grid of width `band` units; the leftover width (span mod width)
    /// becomes the first strip when it is at least 0.5 mm (B596 static 1), else it
    /// widens the first strip. Every strip starts with one free stretch.
    pub fn new(x0: f64, x1: f64, y0: f64, y1: f64, band: i32) -> Sheet {
        let band = band.max(MIN_STRIP);
        let (x0, x1) = ((x0 * UNITS).ceil() as i32, (x1 * UNITS).floor() as i32);
        let (y0, y1) = ((y0 * UNITS).ceil() as i32, (y1 * UNITS).floor() as i32);
        let mut strips = vec![];
        if x1 - x0 >= MIN_STRIP && y1 > y0 {
            let rem = (x1 - x0) % band;
            let mut x = x0;
            if rem >= MIN_STRIP {
                strips.push(Strip { x0, x1: x0 + rem, iv: vec![(y0, y1)] });
                x += rem;
            } else if x1 - x0 > band {
                strips.push(Strip { x0, x1: x0 + band + rem, iv: vec![(y0, y1)] });
                x += band + rem;
            }
            while x < x1 {
                let e = (x + band).min(x1);
                strips.push(Strip { x0: x, x1: e, iv: vec![(y0, y1)] });
                x = e;
            }
        }
        Sheet { strips, placed: vec![], x0, x1, y0, y1 }
    }

    /// Keep only the free space inside `region` (mm, even-odd: outer outlines and
    /// their holes), for a sheet that isn't a rectangle — a remnant cut to its
    /// real shape (RE26). Each strip keeps the Y stretches where its whole width
    /// lies inside the region; everything else counts as taken, so a part's strips
    /// can never reach outside the shape. Call before placing anything.
    pub fn keep_inside(&mut self, region: &[Vec<P>]) {
        let (fx0, fx1) = (self.x0 as f64 / UNITS - 1.0, self.x1 as f64 / UNITS + 1.0);
        let (fy0, fy1) = (self.y0 as f64 / UNITS - 1.0, self.y1 as f64 / UNITS + 1.0);
        // The material is the frame around the sheet less the region (even-odd).
        let frame = vec![[fx0, fy0], [fx1, fy0], [fx1, fy1], [fx0, fy1]];
        let polys: Vec<&Vec<P>> = std::iter::once(&frame).chain(region.iter()).filter(|p| p.len() >= 3).collect();
        let edges: Vec<(P, P)> = polys.iter().flat_map(|p| (0..p.len()).map(move |i| (p[i], p[(i + 1) % p.len()]))).filter(|(a, b)| a != b).collect();
        let ids: Vec<u32> = (0..edges.len() as u32).collect();
        for s in &mut self.strips {
            let (a, b) = (s.x0 as f64 / UNITS, s.x1 as f64 / UNITS);
            for (lo, hi) in slab_cover(&edges, &ids, a, b) {
                subtract(&mut s.iv, (lo * UNITS).floor() as i32, (hi * UNITS).ceil() as i32);
            }
        }
    }

    /// The drop of `drop_at`, started at `from_y` and stopped early when
    /// `may_rise` says so.
    ///
    /// The answer is the lowest Y at or above the start where every stretch
    /// fits. Each stretch is tested as soon as its two strips are met and raises
    /// Y at once; a stretch that finds no room at all ends the drop there. If Y
    /// rose, the pairs are tested again, round and round, until every one has
    /// passed at the same Y. Y never passes the answer on the way, so the
    /// answer is the same whatever the order of the tests and wherever the
    /// drop starts, as long as nothing fits below the start: the sheet's bottom,
    /// or a height an earlier drop of this profile at this strip reached on
    /// this sheet (`Known`).
    ///
    /// `may_rise(y)` is asked each time Y rises to `y`; false stops the drop
    /// with `Above(y)`. `pairs` is working space.
    fn drop_from(&self, prof: &Profile, si: usize, from_y: i32, pairs: &mut Vec<(u32, u32)>, mut may_rise: impl FnMut(i32) -> bool) -> Dropped {
        let Some(s0) = self.strips.get(si) else { return Dropped::No };
        let px = s0.x0;
        if px + prof.sx > self.x1 || prof.sy > self.y1 - self.y0 {
            return Dropped::No;
        }
        let top = self.y1 - prof.sy;
        let mut y = from_y.max(self.y0);
        if y > top {
            return Dropped::No;
        }
        pairs.clear();
        // The pair that last raised Y (none yet).
        let mut rose_at = usize::MAX;
        let (mut j, mut k) = (0usize, si);
        while j < prof.strips.len() && k < self.strips.len() {
            let (pj, s) = (&prof.strips[j], &self.strips[k]);
            let (a, b) = (px + pj.x0, px + pj.x1);
            if s.x1 <= a {
                k += 1;
                continue;
            }
            if !pj.iv.is_empty() {
                for &(lo, hi) in &pj.iv {
                    let Some(t) = lowest_fit(&s.iv, lo, hi, y) else { return Dropped::No };
                    if t > y {
                        y = t;
                        if y > top {
                            return Dropped::No;
                        }
                        if !may_rise(y) {
                            return Dropped::Above(y);
                        }
                        rose_at = pairs.len();
                    }
                }
                pairs.push((j as u32, k as u32));
            }
            match s.x1.cmp(&b) {
                std::cmp::Ordering::Less => k += 1,
                std::cmp::Ordering::Greater => j += 1,
                std::cmp::Ordering::Equal => {
                    j += 1;
                    k += 1;
                }
            }
        }
        if j < prof.strips.len() {
            return Dropped::No; // runs past the last sheet strip
        }
        if rose_at == usize::MAX {
            return Dropped::At(y);
        }
        // The pairs after the one that last raised Y passed at this Y already.
        let n = pairs.len();
        let mut passed = n - 1 - rose_at;
        let mut i = 0;
        while passed < n {
            let (j, k) = pairs[i];
            let free = &self.strips[k as usize].iv;
            let mut rose = false;
            for &(lo, hi) in &prof.strips[j as usize].iv {
                let Some(t) = lowest_fit(free, lo, hi, y) else { return Dropped::No };
                if t > y {
                    y = t;
                    if y > top {
                        return Dropped::No;
                    }
                    if !may_rise(y) {
                        return Dropped::Above(y);
                    }
                    rose = true;
                }
            }
            passed = if rose { 0 } else { passed + 1 };
            i = if i + 1 == n { 0 } else { i + 1 };
        }
        Dropped::At(y)
    }

    /// Is everything under the profile at strip `si` still untouched sheet
    /// (the original's "strip free" test)?
    fn free_from(&self, si: usize, sx: i32) -> bool {
        let end = self.strips[si].x0 + sx;
        self.strips[si..].iter().take_while(|s| s.x0 < end).all(|s| s.iv.len() == 1 && s.iv[0] == (self.y0, self.y1))
    }

    /// The best spot for a profile:
    /// sheet strips are tried from `from_x` onward. With `full` false the first
    /// strip where the part fits wins at once; with `full` (methods 8–11) every
    /// strip is tried until the rest of the sheet is untouched, and a spot replaces
    /// the best so far only when its cost is lower and either lower by at least
    /// `tie` or its second key is lower too. `cost` must never fall as Y rises or
    /// X grows (true of every rule in `nest::spot_cost`), and whether it gives a
    /// second key must not depend on the spot.
    ///
    /// Rebuild's exact shortcuts (the original scans on and re-drops), all
    /// resting on that rule and on free space only ever shrinking: once the cost
    /// at the bottom of a strip can't replace the best, no later strip can, and
    /// the search ends; a drop is given up as soon as its height can't replace
    /// the best; and what earlier searches learned about a strip is kept (`Known`).
    pub fn search(&self, prof: &Profile, from_x: i32, full: bool, tie: f64, memo: &mut Memo, mut cost: impl FnMut(i32, i32) -> (f64, Option<f64>)) -> Option<Spot> {
        if memo.seen > self.placed.len() {
            memo.drops.clear();
        } else if memo.seen < self.placed.len() {
            // A fit with a new part over its X range is now only a height
            // nothing fits below.
            let new = &self.placed[memo.seen..];
            for (&px, k) in memo.drops.iter_mut() {
                if let Known::At(y) = *k {
                    if new.iter().any(|&(a, b)| px < b && px + prof.sx > a) {
                        *k = Known::From(y);
                    }
                }
            }
        }
        memo.seen = self.placed.len();
        let start = self.strips.partition_point(|s| s.x0 < from_x);
        let mut best: Option<Spot> = None;
        let mut first = None;
        let mut pairs = std::mem::take(&mut memo.pairs);
        for si in start..self.strips.len() {
            let px = self.strips[si].x0;
            if px + prof.sx > self.x1 {
                break;
            }
            // Could a spot at this strip, at height `y` or above, still replace
            // the best? (Always, while there is no best: first fit never has one.)
            let bound = best.as_ref().map(|b| (b.cost, b.key2.is_some()));
            let mut can_win = |y: i32| match bound {
                None => true,
                Some((bc, two_keys)) => {
                    let (c, k2) = cost(px, y);
                    c < bc && (bc - c >= tie || (two_keys && k2.is_some()))
                }
            };
            // Every cost rule only grows as Y rises or X moves on, so once the
            // bottom of this strip can't replace the best, no later strip can.
            if !can_win(self.y0) {
                break;
            }
            let from_y = match memo.drops.get(&px) {
                Some(Known::Never) => continue,
                Some(&Known::At(y)) => Ok(y),
                Some(&Known::From(y)) => Err(y),
                None => Err(self.y0),
            };
            let py = match from_y {
                Ok(y) => y,
                Err(lb) => {
                    // Nothing fits below `lb`: a spot that can't win there is
                    // not dropped at all. (Above the sheet's bottom the strips
                    // under it are not untouched, so the scan goes on.)
                    if lb > self.y0 && !can_win(lb) {
                        continue;
                    }
                    match self.drop_from(prof, si, lb, &mut pairs, &mut can_win) {
                        Dropped::No => {
                            memo.drops.insert(px, Known::Never);
                            continue;
                        }
                        Dropped::Above(y) => {
                            memo.drops.insert(px, Known::From(y));
                            continue;
                        }
                        Dropped::At(y) => {
                            memo.drops.insert(px, Known::At(y));
                            y
                        }
                    }
                }
            };
            let (c, k2) = cost(px, py);
            let first = *first.get_or_insert(px);
            let sp = Spot { px, py, first, cost: c, key2: k2 };
            if !full {
                memo.pairs = pairs;
                return Some(sp);
            }
            let better = match &best {
                None => true,
                Some(b) => c < b.cost && (b.cost - c >= tie || matches!((k2, b.key2), (Some(x), Some(y)) if x < y)),
            };
            if better {
                best = Some(Spot { first, ..sp });
            }
            if self.free_from(si, prof.sx) {
                break;
            }
        }
        memo.pairs = pairs;
        best
    }

    /// Put a profile on the sheet with its origin at (`px`, `py`)
    /// (as the original updates the sheet's strips): the sheet strips are split
    /// where the part's strips start and end, so the next part can go flush
    /// against it, then each part stretch is cut out of the free stretches under it.
    pub fn place(&mut self, prof: &Profile, px: i32, py: i32) {
        self.placed.push((px, px + prof.sx));
        let mut cuts: Vec<i32> = prof.strips.iter().map(|s| px + s.x0).collect();
        cuts.push(px + prof.sx);
        let mut out: Vec<Strip> = Vec::with_capacity(self.strips.len() + cuts.len());
        let mut ci = 0;
        for s in self.strips.drain(..) {
            while ci < cuts.len() && cuts[ci] <= s.x0 {
                ci += 1;
            }
            let mut x = s.x0;
            while ci < cuts.len() && cuts[ci] < s.x1 {
                out.push(Strip { x0: x, x1: cuts[ci], iv: s.iv.clone() });
                x = cuts[ci];
                ci += 1;
            }
            out.push(Strip { x0: x, x1: s.x1, iv: s.iv });
        }
        self.strips = out;
        let mut j = 0;
        for s in self.strips.iter_mut() {
            if s.x0 < px || s.x1 > px + prof.sx {
                continue;
            }
            while j < prof.strips.len() && px + prof.strips[j].x1 <= s.x0 {
                j += 1;
            }
            let Some(pj) = prof.strips.get(j) else { break };
            for &(lo, hi) in &pj.iv {
                subtract(&mut s.iv, lo + py, hi + py);
            }
        }
    }
}

/// Take `[a, b]` out of a sorted free list:
/// a free stretch may split in two. Touching ends stay free.
fn subtract(free: &mut Vec<(i32, i32)>, a: i32, b: i32) {
    if !free.iter().any(|&(f0, f1)| f1 > a && f0 < b) {
        return;
    }
    let mut out = Vec::with_capacity(free.len() + 1);
    for &(f0, f1) in free.iter() {
        if f1 <= a || f0 >= b {
            out.push((f0, f1));
            continue;
        }
        if f0 < a {
            out.push((f0, a));
        }
        if b < f1 {
            out.push((b, f1));
        }
    }
    *free = out;
}

#[cfg(test)]
pub(crate) use reference::{profile_reference, MemoReference};

/// The plain ways of the quicker work above, kept to check it against (tests only).
#[cfg(test)]
pub(crate) mod reference {
    use super::*;

    /// Even-odd point test over a set of edges.
    fn inside(edges: &[(P, P)], p: P) -> bool {
        let mut c = false;
        for &(a, b) in edges {
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
                c = !c;
            }
        }
        c
    }

    /// `profile` with every straight edge tested against all the edges, one by one
    /// (the plain way; kept to check the quicker one against).
    pub(crate) fn profile_reference(polys: &[Vec<P>], w: f64, h: f64, grow: f64, band: i32) -> Profile {
        profile_with(polys, w, h, grow, band, split_at_straight_edges_reference)
    }

    /// A strip boundary where a straight edge runs along Y, if both pieces stay
    /// ≥ 0.5 mm. `bx` holds the boundaries so far, sorted; `sx` is the end of the
    /// last strip.
    fn split_at_straight_edges_reference(edges: &[(P, P)], bx: &mut Vec<i32>, sx: i32, grow: f64) {
        for &(p, q) in edges {
            if (p[0] - q[0]).abs() > 1e-6 || (p[1] - q[1]).abs() <= SPLIT_EDGE {
                continue;
            }
            let e = (p[0] + q[0]) / 2.0;
            let my = (p[1] + q[1]) / 2.0;
            // Material on the left: the grown edge is at e + grow (local e + 2·grow);
            // on the right: at e − grow (local e).
            let s = if inside(edges, [e - 1e-3, my]) { ((e + 2.0 * grow) * UNITS).ceil() as i32 } else { (e * UNITS).floor() as i32 };
            let i = bx.partition_point(|&x| x < s);
            let prev = if i > 0 { bx[i - 1] } else { i32::MIN / 2 };
            let next = bx.get(i).copied().unwrap_or(sx);
            if s - prev >= MIN_STRIP && next - s >= MIN_STRIP {
                bx.insert(i, s);
            }
        }
    }

    /// `Memo` for `Sheet::search_reference`: X → lowest Y (or no fit); a result is
    /// dropped when a part is placed over that X range.
    #[derive(Clone, Debug, Default)]
    pub struct MemoReference {
        seen: usize,
        drops: std::collections::HashMap<i32, Option<i32>>,
    }

    impl Sheet {
        /// Lowest Y (units) where `prof` fits with its first strip lined up with sheet
        /// strip `si`, or None (the original's drop): every
        /// part stretch must lie inside one free stretch of every sheet strip it
        /// overlaps. Y only goes up: each stretch asks for the smallest Y ≥ the current
        /// one where it fits; the largest of those becomes the new Y, until all agree.
        /// Exact to 0.1 mm. (The search drops with `drop_from`.)
        pub fn drop_at(&self, prof: &Profile, si: usize) -> Option<i32> {
            match self.drop_from(prof, si, self.y0, &mut vec![], |_| true) {
                Dropped::At(y) => Some(y),
                _ => None,
            }
        }

        /// `drop_at` the plain way (kept to check the quicker one against): the
        /// list of strip pairs is made first, then every stretch is tested against
        /// the same Y, pass after pass, until a pass leaves Y where it was.
        pub(super) fn drop_at_reference(&self, prof: &Profile, si: usize) -> Option<i32> {
            let px = self.strips.get(si)?.x0;
            if px + prof.sx > self.x1 || prof.sy > self.y1 - self.y0 {
                return None;
            }
            let mut pairs: Vec<(usize, usize)> = Vec::with_capacity(prof.strips.len() + 8);
            let (mut j, mut k) = (0usize, si);
            while j < prof.strips.len() && k < self.strips.len() {
                let (pj, s) = (&prof.strips[j], &self.strips[k]);
                let (a, b) = (px + pj.x0, px + pj.x1);
                if s.x1 <= a {
                    k += 1;
                    continue;
                }
                if !pj.iv.is_empty() {
                    pairs.push((j, k));
                }
                match s.x1.cmp(&b) {
                    std::cmp::Ordering::Less => k += 1,
                    std::cmp::Ordering::Greater => j += 1,
                    std::cmp::Ordering::Equal => {
                        j += 1;
                        k += 1;
                    }
                }
            }
            if j < prof.strips.len() {
                return None; // runs past the last sheet strip
            }
            let mut y = self.y0;
            loop {
                let mut ny = y;
                for &(j, k) in &pairs {
                    let free = &self.strips[k].iv;
                    for &(lo, hi) in &prof.strips[j].iv {
                        let len = hi - lo;
                        let mut i = free.partition_point(|f| f.1 - hi < y);
                        while i < free.len() && free[i].1 - free[i].0 < len {
                            i += 1;
                        }
                        let f = free.get(i)?;
                        ny = ny.max(f.0 - lo);
                    }
                }
                if ny == y {
                    return Some(y);
                }
                y = ny;
                if y + prof.sy > self.y1 {
                    return None;
                }
            }
        }

        /// `search` the plain way (kept to check the quicker one against): every
        /// strip visited is dropped to its exact height, and a drop is worked out
        /// again from the sheet's bottom once a part was placed over it.
        /// The best spot for a profile:
        /// sheet strips are tried from `from_x` onward. With `full` false the first
        /// strip where the part fits wins at once; with `full` (methods 8–11) every
        /// strip is tried until the rest of the sheet is untouched, and a spot replaces
        /// the best so far only when its cost is lower and either lower by at least
        /// `tie` or its second key is lower too. `cost` must never fall as Y rises or
        /// X grows (true of every rule in `nest::spot_cost`).
        pub fn search_reference(&self, prof: &Profile, from_x: i32, full: bool, tie: f64, memo: &mut MemoReference, mut cost: impl FnMut(i32, i32) -> (f64, Option<f64>)) -> Option<Spot> {
            if memo.seen > self.placed.len() {
                memo.drops.clear();
            } else if memo.seen < self.placed.len() {
                let new = &self.placed[memo.seen..];
                memo.drops.retain(|&px, _| !new.iter().any(|&(a, b)| px < b && px + prof.sx > a));
            }
            memo.seen = self.placed.len();
            let start = self.strips.partition_point(|s| s.x0 < from_x);
            let mut best: Option<Spot> = None;
            let mut first = None;
            for si in start..self.strips.len() {
                let px = self.strips[si].x0;
                if px + prof.sx > self.x1 {
                    break;
                }
                // Every cost rule only grows as Y rises or X moves on, so once the
                // cost at the bottom of this strip can't beat the best, no later strip
                // can (rebuild's exact shortcut; the original scans on).
                if let Some(b) = &best {
                    if cost(px, self.y0).0 >= b.cost {
                        break;
                    }
                }
                let dropped = match memo.drops.get(&px) {
                    Some(&r) => r,
                    None => {
                        let r = self.drop_at_reference(prof, si);
                        memo.drops.insert(px, r);
                        r
                    }
                };
                let Some(py) = dropped else { continue };
                let (c, k2) = cost(px, py);
                let first = *first.get_or_insert(px);
                let sp = Spot { px, py, first, cost: c, key2: k2 };
                if !full {
                    return Some(sp);
                }
                let better = match &best {
                    None => true,
                    Some(b) => c < b.cost && (b.cost - c >= tie || matches!((k2, b.key2), (Some(x), Some(y)) if x < y)),
                };
                if better {
                    best = Some(Spot { first, ..sp });
                }
                if self.free_from(si, prof.sx) {
                    break;
                }
            }
            best
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P> {
        vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
    }

    #[test]
    fn a_rectangle_is_one_strip_grown_by_half_the_gap() {
        let p = profile(&[rect(0.0, 0.0, 100.0, 50.0)], 100.0, 50.0, 5.0, 139);
        assert_eq!(p.sx, 1100);
        assert_eq!(p.strips, vec![Strip { x0: 0, x1: 1100, iv: vec![(0, 600)] }]);
        assert!((p.cg.0 - 55.0).abs() < 1e-9 && (p.cg.1 - 30.0).abs() < 1e-9);
    }

    #[test]
    fn a_hole_across_the_strip_stays_free_and_a_notch_is_open() {
        // 100 × 100 plate with a 40 × 40 hole in the middle.
        let mut hole = rect(30.0, 30.0, 70.0, 70.0);
        hole.reverse();
        let p = profile(&[rect(0.0, 0.0, 100.0, 100.0), hole], 100.0, 100.0, 2.0, 50);
        // Strips fully across the hole keep it open, shrunk by the grow at each
        // end: material local [0, 34] and [70, 104] mm (hole 30..70 + 2 mm).
        let s = p.strips.iter().find(|s| s.x0 <= 400 && s.x1 >= 640).expect("a strip across the hole");
        assert_eq!(s.iv, vec![(0, 340), (700, 1040)]);
        assert_eq!((s.x0, s.x1), (340, 700), "the hole's straight sides are strip edges");
        // An L opening up and right: past the upright the strips only hold the foot.
        let l = profile(&[vec![[0.0, 0.0], [100.0, 0.0], [100.0, 40.0], [40.0, 40.0], [40.0, 100.0], [0.0, 100.0]]], 100.0, 100.0, 2.5, 50);
        assert!(l.strips.iter().any(|s| s.x0 == 450), "the upright's straight side is a strip edge: {:?}", l.strips);
        assert_eq!(l.strips.last().unwrap().iv, vec![(0, 450)]);
        assert_eq!(l.strips[0].iv, vec![(0, 1050)]);
    }

    #[test]
    fn placing_splits_the_sheet_strips_and_takes_the_stretches_out() {
        let mut sh = Sheet::new(0.0, 100.0, 0.0, 50.0, 100);
        assert_eq!(sh.strips.len(), 10);
        let p = profile(&[rect(0.0, 0.0, 15.0, 10.0)], 15.0, 10.0, 0.0, 100);
        assert_eq!(sh.drop_at(&p, 0), Some(0));
        sh.place(&p, 0, 0);
        // Split at X 15 so the next part can start flush.
        assert!(sh.strips.iter().any(|s| s.x0 == 150));
        assert_eq!(sh.strips[0].iv, vec![(100, 500)]);
        assert_eq!(sh.drop_at(&p, 0), Some(100));
        let at15 = sh.strips.iter().position(|s| s.x0 == 150).unwrap();
        assert_eq!(sh.drop_at(&p, at15), Some(0));
        let mut v = vec![(0, 100)];
        subtract(&mut v, 20, 30);
        assert_eq!(v, vec![(0, 20), (30, 100)]);
    }

    /// Made-up numbers, the same on every run.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() >> 33) as usize % n.max(1)
        }
        /// A size from `lo` to `hi` mm, mostly on whole or half millimetres.
        fn mm(&mut self, lo: f64, hi: f64) -> f64 {
            let v = lo + (hi - lo) * (self.next() >> 11) as f64 / (1u64 << 53) as f64;
            match self.below(4) {
                0 => v,
                1 => (v * 2.0).round() / 2.0,
                _ => v.round(),
            }
        }
    }

    /// A made-up shape in its box: plates, brackets, gussets, discs, combs and
    /// plates with holes, some as arrays of several.
    fn shape(r: &mut Rng) -> (Vec<Vec<P>>, f64, f64) {
        let (w, h) = (r.mm(8.0, 160.0).max(4.0), r.mm(8.0, 120.0).max(4.0));
        let ring = |cx: f64, cy: f64, rx: f64, ry: f64, n: usize| -> Vec<P> { (0..n).map(|i| (i as f64 / n as f64 * std::f64::consts::TAU).sin_cos()).map(|(s, c)| [cx + rx * c, cy + ry * s]).collect() };
        let mut polys: Vec<Vec<P>> = match r.below(7) {
            0 => vec![rect(0.0, 0.0, w, h)],
            1 => {
                let (t, u) = (w * 0.4, h * 0.35);
                vec![vec![[0.0, 0.0], [w, 0.0], [w, u], [t, u], [t, h], [0.0, h]]]
            }
            2 => vec![vec![[0.0, 0.0], [w, 0.0], [0.0, h]]],
            3 => vec![ring(w / 2.0, h / 2.0, w / 2.0, h / 2.0, 12 + r.below(40))],
            4 => {
                // A comb: teeth pointing up.
                let teeth = 2 + r.below(4);
                let pitch = w / (2 * teeth - 1) as f64;
                let mut o = vec![[0.0, 0.0], [w, 0.0]];
                for k in (0..teeth).rev() {
                    let x = 2.0 * k as f64 * pitch;
                    o.extend([[x + pitch, h], [x, h]]);
                    if k > 0 {
                        o.extend([[x, h * 0.3], [x - pitch, h * 0.3]]);
                    }
                }
                vec![o]
            }
            5 => {
                let mut hole = rect(w * 0.25, h * 0.2, w * 0.7, h * 0.75);
                hole.reverse();
                vec![rect(0.0, 0.0, w, h), hole]
            }
            _ => {
                let mut v = vec![rect(0.0, 0.0, w, h)];
                for k in 0..1 + r.below(3) {
                    let cx = w * (0.2 + 0.3 * k as f64);
                    v.push(ring(cx, h / 2.0, w * 0.08, h * 0.3, 8 + r.below(16)));
                }
                v
            }
        };
        if r.below(3) > 0 {
            return (polys, w, h);
        }
        // An array of the shape, a gap apart, odd rows sometimes shifted.
        let (cols, rows) = (1 + r.below(6), 1 + r.below(5));
        let (gap, shift) = (r.mm(0.0, 12.0), if r.below(2) == 0 { 0.0 } else { w / 2.0 });
        let one = std::mem::take(&mut polys);
        for k in 0..cols * rows {
            let (dx, dy) = ((k % cols) as f64 * (w + gap) + if (k / cols) % 2 == 1 { shift } else { 0.0 }, (k / cols) as f64 * (h + gap));
            polys.extend(one.iter().map(|q| q.iter().map(|v| [v[0] + dx, v[1] + dy]).collect::<Vec<P>>()));
        }
        let bw = cols as f64 * (w + gap) - gap + if rows > 1 { shift } else { 0.0 };
        (polys, bw, rows as f64 * (h + gap) - gap)
    }

    fn same_profile(a: &Profile, b: &Profile) -> bool {
        a.strips == b.strips && a.sx == b.sx && a.sy == b.sy && a.cg.0.to_bits() == b.cg.0.to_bits() && a.cg.1.to_bits() == b.cg.1.to_bits() && a.grow.to_bits() == b.grow.to_bits()
    }

    #[test]
    fn the_quick_strip_boundaries_give_the_same_profile_as_testing_every_edge() {
        let mut r = Rng(0x5eed_0001);
        let mut split = 0;
        for n in 0..700 {
            let (polys, w, h) = shape(&mut r);
            let grow = [0.0, 0.05, 2.55, 4.05, r.mm(0.0, 6.0)][r.below(5)];
            let band = [5, 50, 137, 140, 3 + r.below(300) as i32][r.below(5)];
            // Turned on its side as well, as horizontal nesting does.
            let turned: Vec<Vec<P>> = polys.iter().map(|q| q.iter().map(|v| [v[1], v[0]]).collect()).collect();
            for (ps, pw, ph) in [(&polys, w, h), (&turned, h, w)] {
                let (a, b) = (profile(ps, pw, ph, grow, band), profile_reference(ps, pw, ph, grow, band));
                assert!(same_profile(&a, &b), "shape {n}, grow {grow}, band {band}:\n{a:?}\n{b:?}");
                split += a.strips.iter().filter(|s| s.x0 % band.max(MIN_STRIP) != 0).count();
            }
        }
        assert!(split > 1000, "the shapes have straight sides that become strip edges: {split}");
    }

    /// A made-up sheet (a remnant's shape now and then) with a few parts
    /// already on it, and profiles to try on it.
    fn sheet_and_profiles(r: &mut Rng) -> (Sheet, Vec<Profile>) {
        let band = [50, 50, 140, 20 + r.below(200) as i32][r.below(4)];
        let (l, w) = (r.mm(150.0, 900.0), r.mm(120.0, 600.0));
        let m = r.mm(0.0, 12.0);
        let mut sh = Sheet::new(m, l - m, m, w - m, band);
        match r.below(5) {
            // An L: the top right corner is gone.
            0 => sh.keep_inside(&[vec![[m, m], [l - m, m], [l - m, w * 0.55], [l * 0.6, w * 0.55], [l * 0.6, w - m], [m, w - m]]]),
            // A hole in the middle.
            1 => sh.keep_inside(&[rect(m, m, l - m, w - m), rect(l * 0.4, w * 0.3, l * 0.55, w * 0.6)]),
            _ => {}
        }
        let grow = [0.05, 2.55, 4.05][r.below(3)];
        let profs: Vec<Profile> = (0..3 + r.below(6))
            .map(|_| {
                let (polys, pw, ph) = shape(r);
                profile(&polys, pw, ph, grow, band)
            })
            .collect();
        (sh, profs)
    }

    #[test]
    fn the_quick_drop_gives_the_same_height_as_the_plain_one() {
        let mut r = Rng(0x5eed_0002);
        let (mut fits, mut none, mut stopped) = (0, 0, 0);
        for n in 0..60 {
            let (mut sh, profs) = sheet_and_profiles(&mut r);
            for round in 0..14 {
                for (pi, p) in profs.iter().enumerate() {
                    for si in 0..sh.strips.len() + 1 {
                        let want = sh.drop_at_reference(p, si);
                        assert_eq!(sh.drop_at(p, si), want, "sheet {n}, round {round}, profile {pi}, strip {si}");
                        match want {
                            Some(y) => {
                                fits += 1;
                                // Started anywhere up to the answer, the answer is the same.
                                let from = sh.y0 + r.below((y - sh.y0 + 1) as usize) as i32;
                                assert_eq!(sh.drop_from(p, si, from, &mut vec![], |_| true), Dropped::At(y));
                                assert_eq!(sh.drop_from(p, si, y, &mut vec![], |_| true), Dropped::At(y));
                                // Stopped on the way up: never past the answer.
                                let limit = sh.y0 + r.below((y - sh.y0 + 2) as usize) as i32;
                                match sh.drop_from(p, si, sh.y0, &mut vec![], |v| v < limit) {
                                    Dropped::At(v) => assert_eq!(v, y),
                                    Dropped::Above(v) => {
                                        stopped += 1;
                                        assert!(v >= limit && v <= y, "{v} {limit} {y}");
                                        assert_eq!(sh.drop_from(p, si, v, &mut vec![], |_| true), Dropped::At(y));
                                    }
                                    Dropped::No => panic!("it fits at {y}"),
                                }
                            }
                            None => {
                                none += 1;
                                let limit = sh.y0 + r.below((sh.y1 - sh.y0 + 1) as usize) as i32;
                                assert!(!matches!(sh.drop_from(p, si, sh.y0, &mut vec![], |v| v < limit), Dropped::At(_)));
                            }
                        }
                    }
                }
                // Put one more part on, at the first strip (from a made-up one) where it fits.
                let p = &profs[r.below(profs.len())];
                let from = r.below(sh.strips.len().max(1));
                if let Some((si, y)) = (from..sh.strips.len()).find_map(|si| sh.drop_at_reference(p, si).map(|y| (si, y))) {
                    let px = sh.strips[si].x0;
                    sh.place(p, px, y);
                }
            }
        }
        assert!(fits > 20_000 && none > 5_000 && stopped > 2_000, "{fits} {none} {stopped}");
    }

    /// Cost rules shaped like the nester's (never falling as X or Y grows), the
    /// last two with a second key.
    fn rule(code: usize, x: f64, y: f64, cg: (f64, f64), l: f64, w: f64) -> (f64, Option<f64>) {
        let (cx, cy) = (x + cg.0, y + cg.1);
        match code {
            0 => (cy, None),
            1 => ((cx + cy) / 2.0, None),
            2 => (y + cy / w, None),
            3 => ((y + x) / 2.0 + ((cx + cy) / 2.0) / l, None),
            4 => (cx, Some(cy)),
            _ => (((cy / 20.0).floor() + (cx / 50.0).floor()) / 2.0, Some(cx + cy)),
        }
    }

    #[test]
    fn the_quick_search_finds_the_same_spots_as_the_plain_one_while_a_sheet_fills() {
        let mut r = Rng(0x5eed_0003);
        let (mut spots, mut placed) = (0, 0);
        for n in 0..90 {
            let (mut sh, profs) = sheet_and_profiles(&mut r);
            let (full, code) = (r.below(3) > 0, r.below(6));
            let tie = [0.0, 1.0, 10.0, 28.0][r.below(4)];
            let (l, w) = ((sh.x1 - sh.x0) as f64 / UNITS, (sh.y1 - sh.y0) as f64 / UNITS);
            let (fx0, fy0) = (sh.x0, sh.y0);
            // Per profile: how many are left, where its next search starts, and
            // what each search remembers.
            let mut left: Vec<usize> = profs.iter().map(|_| 1 + r.below(12)).collect();
            let mut from: Vec<i32> = vec![i32::MIN; profs.len()];
            let mut memo: Vec<(Memo, MemoReference)> = profs.iter().map(|_| Default::default()).collect();
            loop {
                let mut best: Option<(usize, Spot)> = None;
                for (pi, p) in profs.iter().enumerate() {
                    // Some rounds leave a profile out, so its next search sees
                    // several new parts at once.
                    if left[pi] == 0 || from[pi] == i32::MAX || r.below(5) == 0 {
                        continue;
                    }
                    let cost = |px: i32, py: i32| rule(code, (px - fx0) as f64 / UNITS, (py - fy0) as f64 / UNITS, p.cg, l, w);
                    let got = sh.search(p, from[pi], full, tie, &mut memo[pi].0, cost);
                    let want = sh.search_reference(p, from[pi], full, tie, &mut memo[pi].1, cost);
                    let bits = |s: &Option<Spot>| s.map(|s| (s.px, s.py, s.first, s.cost.to_bits(), s.key2.map(f64::to_bits)));
                    assert_eq!(bits(&got), bits(&want), "sheet {n}, profile {pi}, full {full}, rule {code}, tie {tie}, {placed} placed");
                    let Some(s) = got else {
                        from[pi] = i32::MAX;
                        continue;
                    };
                    spots += 1;
                    from[pi] = s.first;
                    if best.as_ref().is_none_or(|b| s.cost < b.1.cost) {
                        best = Some((pi, s));
                    }
                }
                match best {
                    Some((pi, s)) => {
                        sh.place(&profs[pi], s.px, s.py);
                        left[pi] -= 1;
                        placed += 1;
                    }
                    None if (0..profs.len()).all(|pi| left[pi] == 0 || from[pi] == i32::MAX) => break,
                    None => {}
                }
            }
        }
        assert!(spots > 3_000 && placed > 800, "{spots} {placed}");
    }
}
