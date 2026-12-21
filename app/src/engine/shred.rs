//! Shred cutouts (HD1–HD12): lines cut through the scrap inside a part's
//! cutouts before each cutout is cut, so the scrap falls out in pieces no
//! bigger than the piece size instead of one slug that can tip up into the
//! head's path. Every closed cut contour inside the outline is a cutout:
//! round holes, slots, letters and signage alike, and the lines follow the
//! cutout's own shape, not its box.

use crate::nest::{Part, Shape, Shred, ShredPattern, P};

/// HD7: a piece of shred line shorter than this isn't cut, mm.
pub const MIN_LINE: f64 = 2.0;
/// HD5: the most lines one way across one cutout.
const MAX_LINES: usize = 4000;
/// Rounding allowed on the clearance (HD6), mm.
const EPS: f64 = 1e-6;

/// One shredded cutout's lines, in part mm, in the order they are cut.
#[derive(Clone, Debug, PartialEq)]
pub struct CutoutLines {
    /// The cutout's cut contour (holes first, as `PartTech::joint_features`
    /// counts them).
    pub contour: usize,
    /// Each line from its pierce: the lead (HD8), then the line itself.
    pub lines: Vec<Vec<P>>,
}

/// A part's cut holes, by cut contour.
fn holes_of(part: &Part) -> std::borrow::Cow<'_, [Vec<P>]> {
    match (part.shape, &part.custom) {
        (Shape::Custom, Some(c)) => std::borrow::Cow::Borrowed(&c.holes[..]),
        _ => std::borrow::Cow::Owned(part.geometry().holes),
    }
}

fn bbox(pts: &[P]) -> [f64; 4] {
    pts.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}

/// Which of a part's cut holes are shredded (HD2, HD3), by cut contour.
pub fn shredded(part: &Part) -> Vec<bool> {
    shredded_in(part.tech.map(|t| t.shred), &holes_of(part))
}

fn shredded_in(s: Option<Shred>, holes: &[Vec<P>]) -> Vec<bool> {
    let Some(s) = s.filter(Shred::any) else { return vec![false; holes.len()] };
    holes
        .iter()
        .enumerate()
        .map(|(ci, h)| {
            let b = bbox(h);
            s.wants(ci, b[2] - b[0], b[3] - b[1])
        })
        .collect()
}

/// The cut holes directly inside hole `i`: inside it and not inside another
/// hole inside it (HD6). A letter's middle (the inside of an O cut out of a
/// sign) is one.
fn islands(holes: &[Vec<P>], boxes: &[[f64; 4]], i: usize) -> Vec<usize> {
    let within = |j: usize, k: usize| {
        let (a, b) = (boxes[j], boxes[k]);
        j != k && a[0] >= b[0] && a[1] >= b[1] && a[2] <= b[2] && a[3] <= b[3] && holes[j].first().is_some_and(|&q| crate::nest::point_in_poly(&holes[k], q))
    };
    let inside: Vec<usize> = (0..holes.len()).filter(|&j| within(j, i)).collect();
    inside.iter().copied().filter(|&j| !inside.iter().any(|&k| within(j, k))).collect()
}

/// A part's shred lines (HD4–HD9), per shredded cutout, in part mm, kept
/// one kerf `kerf` clear of every edge.
pub fn part_lines(part: &Part, kerf: f64) -> Vec<CutoutLines> {
    let Some(s) = part.tech.map(|t| t.shred).filter(Shred::any) else { return vec![] };
    let holes = holes_of(part);
    let boxes: Vec<[f64; 4]> = holes.iter().map(|h| bbox(h)).collect();
    shredded_in(Some(s), &holes)
        .into_iter()
        .enumerate()
        .filter(|&(_, on)| on)
        .filter_map(|(ci, _)| {
            let rings: Vec<&[P]> = islands(&holes, &boxes, ci).into_iter().map(|j| &holes[j][..]).collect();
            let lines = cutout_lines(&holes[ci], &rings, &s, kerf);
            (!lines.is_empty()).then_some(CutoutLines { contour: ci, lines })
        })
        .collect()
}

/// How many lines cut a span into pieces no longer than `piece`, evenly (HD5).
fn lines_in(span: f64, piece: f64) -> usize {
    if !(piece > 0.0) || span <= piece {
        return 0;
    }
    ((span / piece).ceil() as usize).saturating_sub(1).min(MAX_LINES)
}

/// The shred lines of the cutout `ring` with the cut contours directly
/// inside it (`islands`), in the order they are cut (HD4–HD9). Each runs
/// across the scrap between the cutout's edges and its islands, at least
/// `kerf` from every edge and ending exactly that far from one, so the
/// cutout's own cut, a kerf wide on the scrap side, meets it (HD6).
pub fn cutout_lines(ring: &[P], islands: &[&[P]], s: &Shred, kerf: f64) -> Vec<Vec<P>> {
    if ring.len() < 3 {
        return vec![];
    }
    let d = kerf.max(0.0);
    let rings: Vec<&[P]> = std::iter::once(ring).chain(islands.iter().copied()).collect();
    let b = bbox(ring);
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    // HD4: lines at x = const (true) are spaced along x and run along y.
    // Cross cuts run across the longer way, so the strips are short.
    let sets: Vec<bool> = match s.pattern {
        ShredPattern::Cross => vec![w >= h],
        ShredPattern::Grid => vec![true, false],
    };
    let mut out = vec![];
    for across_x in sets {
        let (lo, hi) = if across_x { (b[0], b[2]) } else { (b[1], b[3]) };
        let n = lines_in(hi - lo, s.piece);
        // HD9: back and forth, each line starting at the end the last one
        // finished at.
        let mut back = false;
        for k in 1..=n {
            let c = lo + (hi - lo) * k as f64 / (n + 1) as f64;
            let at = |t: f64| if across_x { [c, t] } else { [t, c] };
            let mut segs: Vec<(P, P)> = clip(&rings, across_x, c, d).into_iter().filter(|(a, e)| e - a >= MIN_LINE).map(|(a, e)| (at(a), at(e))).collect();
            if segs.is_empty() {
                continue;
            }
            if back {
                segs.reverse();
                for g in &mut segs {
                    std::mem::swap(&mut g.0, &mut g.1);
                }
            }
            back = !back;
            for (a, e) in segs {
                if let Some(line) = with_lead(a, e, s.lead, &rings, &out, d) {
                    out.push(line);
                }
            }
        }
    }
    out
}

/// The stretches of the line across = `c` (x = c when `across_x`, else
/// y = c), as distances along it, that are inside the scrap (inside the
/// cutout, outside its islands) and at least `d` from every edge.
fn clip(rings: &[&[P]], across_x: bool, c: f64, d: f64) -> Vec<(f64, f64)> {
    let ut = |p: P| if across_x { (p[0], p[1]) } else { (p[1], p[0]) };
    let mut cross = vec![];
    let mut near = vec![];
    for r in rings {
        let n = r.len();
        for i in 0..n {
            let (a, b) = (ut(r[i]), ut(r[(i + 1) % n]));
            // Half-open, so a line through a corner counts it once.
            if (a.0 <= c) != (b.0 <= c) {
                cross.push(a.1 + (c - a.0) / (b.0 - a.0) * (b.1 - a.1));
            }
            if let Some(iv) = capsule(a, b, c, d) {
                near.push(iv);
            }
        }
    }
    cross.sort_by(f64::total_cmp);
    // Even-odd: inside the cutout and outside its islands.
    let inside: Vec<(f64, f64)> = cross.chunks_exact(2).map(|w| (w[0], w[1])).collect();
    near.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut merged: Vec<(f64, f64)> = vec![];
    for iv in near {
        match merged.last_mut() {
            Some(m) if iv.0 <= m.1 => m.1 = m.1.max(iv.1),
            _ => merged.push(iv),
        }
    }
    let mut out = vec![];
    for (mut s, e) in inside {
        for &(a, b) in &merged {
            if b <= s || a >= e {
                continue;
            }
            if a > s {
                out.push((s, a));
            }
            s = s.max(b);
            if s >= e {
                break;
            }
        }
        if s < e {
            out.push((s, e));
        }
    }
    out
}

/// Where along the line u = `c` (points (c, t)) is closer than `d` to the
/// edge `a`–`b` (both as (u, t))? One stretch, since that region is convex.
fn capsule(a: (f64, f64), b: (f64, f64), c: f64, d: f64) -> Option<(f64, f64)> {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for e in [a, b] {
        let du = c - e.0;
        if du.abs() < d {
            let r = (d * d - du * du).sqrt();
            lo = lo.min(e.1 - r);
            hi = hi.max(e.1 + r);
        }
    }
    let (vu, vt) = (b.0 - a.0, b.1 - a.1);
    let l = (vu * vu + vt * vt).sqrt();
    if l > 1e-12 {
        let (eu, et) = (vu / l, vt / l);
        let (nu, nt) = (-et, eu);
        // Along the edge from a, within [0, l]; across it, within d.
        let along = linear(c - a.0, eu, et, -a.1, 0.0, l);
        let across = linear(c - a.0, nu, nt, -a.1, -d, d);
        if let (Some(x), Some(y)) = (along, across) {
            let (s, e) = (x.0.max(y.0), x.1.min(y.1));
            if s < e {
                lo = lo.min(s);
                hi = hi.max(e);
            }
        }
    }
    (lo < hi).then_some((lo, hi))
}

/// The t where `du·cu + (t + t0)·ct` lies in [lo, hi].
fn linear(du: f64, cu: f64, ct: f64, t0: f64, lo: f64, hi: f64) -> Option<(f64, f64)> {
    let p = du * cu + t0 * ct;
    if ct.abs() < 1e-12 {
        return (p >= lo && p <= hi).then_some((f64::NEG_INFINITY, f64::INFINITY));
    }
    let (x, y) = ((lo - p) / ct, (hi - p) / ct);
    Some((x.min(y), x.max(y)))
}

fn dist(a: P, b: P) -> f64 {
    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
}

fn point_seg(p: P, a: P, b: P) -> f64 {
    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = vx * vx + vy * vy;
    let t = if l2 > 0.0 { (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    dist(p, [a[0] + vx * t, a[1] + vy * t])
}

fn cross_z(o: P, a: P, b: P) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn seg_seg(a: P, b: P, c: P, e: P) -> f64 {
    let (d1, d2, d3, d4) = (cross_z(c, e, a), cross_z(c, e, b), cross_z(a, b, c), cross_z(a, b, e));
    if d1 * d2 < 0.0 && d3 * d4 < 0.0 {
        return 0.0;
    }
    point_seg(a, c, e).min(point_seg(b, c, e)).min(point_seg(c, a, b)).min(point_seg(e, a, b))
}

/// How close the segment `a`–`b` comes to any edge of `rings`.
fn clearance(a: P, b: P, rings: &[&[P]]) -> f64 {
    rings
        .iter()
        .flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()])))
        .map(|(c, e)| seg_seg(a, b, c, e))
        .fold(f64::INFINITY, f64::min)
}

/// The line `a` → `e` with its lead (HD8): pierced `lead` from its start at
/// 45° to it, on the side that leaves the pierce farther from the edges,
/// the lead as clear of them, and of the lines already `cut`, as the line.
/// When neither side fits, half the lead is tried, then the line is pierced
/// at its start. A start an earlier cut runs by is never pierced (its gap
/// has nothing to pierce): the line is cut from its other end, or, when
/// that is no better, not at all.
fn with_lead(a: P, e: P, lead: f64, rings: &[&[P]], cut: &[Vec<P>], d: f64) -> Option<Vec<P>> {
    let clear = |p: P, q: P| cut.iter().flat_map(|l| l.windows(2)).all(|w| seg_seg(p, q, w[0], w[1]) >= d - EPS);
    let k = std::f64::consts::FRAC_1_SQRT_2;
    for (a, e) in [(a, e), (e, a)] {
        let len = dist(a, e);
        let u = [(e[0] - a[0]) / len, (e[1] - a[1]) / len];
        let n = [-u[1], u[0]];
        for l in [lead, lead / 2.0] {
            if !(l > 0.05) {
                break;
            }
            let best = [1.0, -1.0]
                .into_iter()
                .map(|side| [a[0] + l * k * (u[0] + side * n[0]), a[1] + l * k * (u[1] + side * n[1])])
                .filter(|&q| clearance(q, a, rings) >= d - EPS && clear(q, a))
                .map(|q| (q, clearance(q, q, rings)))
                .max_by(|x, y| x.1.total_cmp(&y.1));
            if let Some((q, _)) = best {
                return Some(vec![q, a, e]);
            }
        }
        if clear(a, a) {
            return Some(vec![a, e]);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x0: f64, y0: f64, s: f64) -> Vec<P> {
        vec![[x0, y0], [x0 + s, y0], [x0 + s, y0 + s], [x0, y0 + s]]
    }

    fn rect(x0: f64, y0: f64, w: f64, h: f64) -> Vec<P> {
        vec![[x0, y0], [x0 + w, y0], [x0 + w, y0 + h], [x0, y0 + h]]
    }

    fn set(pattern: ShredPattern, piece: f64, lead: f64) -> Shred {
        Shred { auto: true, pattern, piece, larger_than: piece, lead, ..Shred::default() }
    }

    /// Every point of every line (its lead too) at least `d` from every edge.
    fn assert_clear(lines: &[Vec<P>], rings: &[&[P]], d: f64) {
        for l in lines {
            for w in l.windows(2) {
                let c = clearance(w[0], w[1], rings);
                assert!(c >= d - 1e-6, "{w:?} comes {c} from an edge");
            }
        }
    }

    #[test]
    fn a_grid_cuts_a_square_hole_into_pieces_no_bigger_than_the_piece() {
        // HD4, HD5, HD6: 100 mm square, 25 mm pieces: three lines each way,
        // evenly, ending one kerf from the edge.
        let hole = square(0.0, 0.0, 100.0);
        let lines = cutout_lines(&hole, &[], &set(ShredPattern::Grid, 25.0, 0.0), 0.3);
        assert_eq!(lines.len(), 6);
        let xs: Vec<f64> = lines[..3].iter().map(|l| l[0][0]).collect();
        assert_eq!(xs, vec![25.0, 50.0, 75.0]);
        for l in &lines {
            assert_eq!(l.len(), 2, "no lead asked");
            assert!((dist(l[0], l[1]) - 99.4).abs() < 1e-9, "{l:?}");
        }
        assert_clear(&lines, &[&hole], 0.3);
    }

    #[test]
    fn cross_cuts_run_across_the_longer_way() {
        // HD4: a 200 × 50 slot is cut into 25 mm strips across its length.
        let slot = rect(0.0, 0.0, 200.0, 50.0);
        let lines = cutout_lines(&slot, &[], &set(ShredPattern::Cross, 25.0, 0.0), 0.3);
        assert_eq!(lines.len(), 7);
        assert!(lines.iter().all(|l| (l[0][0] - l[1][0]).abs() < 1e-12), "all across x: {lines:?}");
        // HD9: back and forth.
        assert!(lines[0][0][1] < lines[0][1][1] && lines[1][0][1] > lines[1][1][1]);
    }

    #[test]
    fn a_line_across_a_letter_is_cut_in_pieces_inside_its_strokes() {
        // HD6: a U-shaped cutout (a letter): a line across both arms is two
        // cuts, none across the part between the arms.
        let u = vec![[0.0, 0.0], [60.0, 0.0], [60.0, 80.0], [45.0, 80.0], [45.0, 15.0], [15.0, 15.0], [15.0, 80.0], [0.0, 80.0]];
        let lines = cutout_lines(&u, &[], &set(ShredPattern::Grid, 20.0, 0.0), 0.3);
        let high: Vec<&Vec<P>> = lines.iter().filter(|l| l[0][1] == l[1][1] && l[0][1] > 15.0).collect();
        assert!(!high.is_empty());
        for l in &high {
            let (a, b) = (l[0][0].min(l[1][0]), l[0][0].max(l[1][0]));
            assert!(b <= 15.0 - 0.3 + 1e-9 || a >= 45.0 + 0.3 - 1e-9, "a line crosses the part between the arms: {l:?}");
        }
        assert_clear(&lines, &[&u], 0.3);
    }

    #[test]
    fn an_island_in_a_cutout_is_left_alone() {
        // HD6: the middle of an O: lines stop a kerf short of it.
        let o = square(0.0, 0.0, 100.0);
        let middle = square(35.0, 35.0, 30.0);
        let lines = cutout_lines(&o, &[&middle], &set(ShredPattern::Grid, 25.0, 0.0), 0.5);
        let through: Vec<&Vec<P>> = lines.iter().filter(|l| l[0][0] == 50.0 && l[1][0] == 50.0).collect();
        assert_eq!(through.len(), 2, "the middle line is split by the island: {lines:?}");
        assert_clear(&lines, &[&o, &middle], 0.5);
        for l in &lines {
            for q in l {
                assert!(!crate::nest::point_in_poly(&middle, *q), "{q:?} is on the island");
            }
        }
    }

    #[test]
    fn each_line_is_pierced_in_the_scrap_with_a_lead() {
        // HD8: the pierce sits 3 mm from the line's start at 45°, clear of
        // the edges like the line itself.
        let hole = square(0.0, 0.0, 100.0);
        let lines = cutout_lines(&hole, &[], &set(ShredPattern::Grid, 25.0, 3.0), 0.3);
        assert_eq!(lines.len(), 6);
        for l in &lines {
            assert_eq!(l.len(), 3, "{l:?}");
            assert!((dist(l[0], l[1]) - 3.0).abs() < 1e-9);
            assert!(clearance(l[0], l[0], &[&hole]) > 2.0, "the pierce is well in from the edge: {l:?}");
        }
        assert_clear(&lines, &[&hole], 0.3);
        // A stroke too narrow for the lead either way is pierced at its end.
        let narrow = rect(0.0, 0.0, 200.0, 1.7);
        let lines = cutout_lines(&narrow, &[], &set(ShredPattern::Cross, 10.0, 3.0), 0.3);
        assert!(lines.is_empty(), "lines across 1.7 mm are shorter than the shortest cut: {lines:?}");
        let thin = rect(0.0, 0.0, 200.0, 4.0);
        let lines = cutout_lines(&thin, &[], &set(ShredPattern::Cross, 10.0, 3.0), 0.3);
        assert!(!lines.is_empty());
        assert_clear(&lines, &[&thin], 0.3);
    }

    #[test]
    fn no_pierce_lands_in_an_earlier_cut() {
        // HD8: a notched cutout puts a cross line's start just short of an
        // earlier line (2 mm, then 0.1 mm, too close for any lead there);
        // its pierce keeps a kerf from every line cut before it.
        for (w, notch) in [(98.0, 22.0), (122.0, 24.0)] {
            let notched = vec![[notch, 0.0], [w, 0.0], [w, 100.0], [0.0, 100.0], [0.0, 50.0], [notch, 50.0]];
            let lines = cutout_lines(&notched, &[], &set(ShredPattern::Grid, 25.4, 3.0), 0.3);
            assert!(lines.len() >= 6);
            for (k, l) in lines.iter().enumerate() {
                for earlier in &lines[..k] {
                    for s in earlier.windows(2) {
                        assert!(point_seg(l[0], s[0], s[1]) >= 0.3 - 1e-6, "{l:?} is pierced in {earlier:?}");
                    }
                }
            }
            assert_clear(&lines, &[&notched], 0.3);
        }
    }

    #[test]
    fn a_round_hole_and_a_tilted_one_stay_clear() {
        // HD6 on curves and slanted edges.
        let round: Vec<P> = (0..72).map(|i| {
            let a = i as f64 * std::f64::consts::TAU / 72.0;
            [50.0 + 40.0 * a.cos(), 50.0 + 40.0 * a.sin()]
        }).collect();
        let lines = cutout_lines(&round, &[], &set(ShredPattern::Grid, 20.0, 3.0), 0.4);
        assert!(lines.len() >= 6);
        assert_clear(&lines, &[&round], 0.4);
        let tilted = vec![[0.0, 0.0], [80.0, 30.0], [60.0, 90.0], [-10.0, 50.0]];
        let lines = cutout_lines(&tilted, &[], &set(ShredPattern::Cross, 15.0, 3.0), 0.4);
        assert!(!lines.is_empty());
        assert_clear(&lines, &[&tilted], 0.4);
    }

    #[test]
    fn small_cutouts_and_picks() {
        // HD2, HD3: Automatic takes cutouts longer than the size either way;
        // one set by hand goes its own way.
        let holes = vec![square(0.0, 0.0, 20.0), rect(30.0, 0.0, 10.0, 60.0), square(50.0, 0.0, 60.0)];
        let mut s = set(ShredPattern::Grid, 25.4, 0.0);
        assert_eq!(shredded_in(Some(s), &holes), vec![false, true, true]);
        s.set_pick(2, Some(false)).unwrap();
        s.set_pick(0, Some(true)).unwrap();
        assert_eq!(shredded_in(Some(s), &holes), vec![true, true, false]);
        s.set_pick(2, None).unwrap();
        assert_eq!(shredded_in(Some(s), &holes), vec![true, true, true]);
        s.auto = false;
        assert_eq!(shredded_in(Some(s), &holes), vec![true, false, false]);
        assert_eq!(shredded_in(None, &holes), vec![false; 3]);
        // A cutout bigger than the size but no bigger than a piece has no line.
        assert!(cutout_lines(&square(0.0, 0.0, 20.0), &[], &set(ShredPattern::Grid, 25.4, 0.0), 0.3).is_empty());
    }

    #[test]
    fn islands_are_the_holes_directly_inside() {
        let holes = vec![square(0.0, 0.0, 100.0), square(20.0, 20.0, 60.0), square(40.0, 40.0, 10.0), square(200.0, 0.0, 10.0)];
        let boxes: Vec<[f64; 4]> = holes.iter().map(|h| bbox(h)).collect();
        assert_eq!(islands(&holes, &boxes, 0), vec![1]);
        assert_eq!(islands(&holes, &boxes, 1), vec![2]);
        assert!(islands(&holes, &boxes, 3).is_empty());
    }
}
