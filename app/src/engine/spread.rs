//! Spreading a selection of placed parts apart, or pulling it together
//! (HM22–HM25). The selection's columns and rows move so that every gap
//! between neighbouring columns (rows) grows by the same amount: from the
//! middle of the group (explode, or only sideways, or only up and down), or
//! toward one side with the column (row) on the other side staying put.
//!
//! The GUI's Shift + arrow keys and Spread buttons and the agents' `spread`
//! all call `spread`.

use super::arrange::{Dir, BACKOFF_STEPS, EPS};
use super::part_fits_format;
use crate::nest::{self, Part, Placed, SheetFormat, SheetSpec};

/// HM23: parts whose centres are closer than this along an axis (mm) are in
/// the same column (row) and move together.
pub const SAME_LINE: f64 = 1.0;

/// Which way a selection spreads (HM22).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spread {
    /// From the middle, sideways and up and down: explode evenly.
    Out,
    /// From the middle, sideways only.
    Wide,
    /// From the middle, up and down only.
    Tall,
    /// Toward one side: the column or row on the other side stays put.
    Toward(Dir),
}

/// How one axis of the selection grows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Grow {
    No,
    Middle,
    /// The lowest column (row) stays; the others go toward +.
    Plus,
    /// The highest stays; the others go toward −.
    Minus,
}

impl Spread {
    /// Every way, by its agent name.
    pub const ALL: [(Spread, &'static str); 7] = [
        (Spread::Out, "out"),
        (Spread::Wide, "wide"),
        (Spread::Tall, "tall"),
        (Spread::Toward(Dir::Left), "left"),
        (Spread::Toward(Dir::Right), "right"),
        (Spread::Toward(Dir::Down), "down"),
        (Spread::Toward(Dir::Up), "up"),
    ];

    pub fn parse(s: &str) -> Option<Spread> {
        let s = s.trim().to_ascii_lowercase();
        match s.as_str() {
            "out" | "explode" | "even" | "evenly" | "all" => Some(Spread::Out),
            "wide" | "sideways" | "x" => Some(Spread::Wide),
            "tall" | "y" => Some(Spread::Tall),
            _ => Dir::parse(&s).map(Spread::Toward),
        }
    }

    /// For messages: "apart", "sideways", "to the left", …
    pub fn name(self) -> &'static str {
        match self {
            Spread::Out => "apart",
            Spread::Wide => "sideways",
            Spread::Tall => "up and down",
            Spread::Toward(Dir::Left) => "to the left",
            Spread::Toward(Dir::Right) => "to the right",
            Spread::Toward(Dir::Down) => "downwards",
            Spread::Toward(Dir::Up) => "upwards",
        }
    }

    fn grow(self) -> [Grow; 2] {
        match self {
            Spread::Out => [Grow::Middle, Grow::Middle],
            Spread::Wide => [Grow::Middle, Grow::No],
            Spread::Tall => [Grow::No, Grow::Middle],
            Spread::Toward(Dir::Left) => [Grow::Minus, Grow::No],
            Spread::Toward(Dir::Right) => [Grow::Plus, Grow::No],
            Spread::Toward(Dir::Down) => [Grow::No, Grow::Minus],
            Spread::Toward(Dir::Up) => [Grow::No, Grow::Plus],
        }
    }
}

/// The result of a spread: the selected parts' new places (sheet index and
/// place, by sheet index), how much the gaps between columns (`grew[0]`) and
/// between rows (`grew[1]`) grew (negative: shrank) and, when it went less
/// far than asked, what stopped it.
#[derive(Clone, Debug)]
pub struct Spreading {
    pub places: Vec<(usize, Placed)>,
    pub grew: [f64; 2],
    pub stopped: Option<String>,
}

impl Spreading {
    /// "every gap 10 mm wider", "the gaps between columns 4 mm smaller", …
    /// with lengths written by `len`.
    pub fn gaps(&self, len: impl Fn(f64) -> String) -> String {
        let say = |v: f64| format!("{} {}", len(v.abs()), if v < 0.0 { "smaller" } else { "wider" });
        match self.grew.map(|g| g.abs() > EPS) {
            [true, true] if (self.grew[0] - self.grew[1]).abs() < 1e-6 => format!("every gap {}", say(self.grew[0])),
            [true, true] => format!("the gaps between columns {}, between rows {}", say(self.grew[0]), say(self.grew[1])),
            [true, false] => format!("the gaps between columns {}", say(self.grew[0])),
            _ => format!("the gaps between rows {}", say(self.grew[1])),
        }
    }
}

/// What stops a spread at some amount.
enum Block {
    /// The part (sheet index) would go past the margin.
    Sheet(usize),
    /// The first part would come closer than the part gap to the second.
    Part(usize, usize),
}

impl Block {
    fn say(&self) -> String {
        match *self {
            Block::Sheet(i) => format!("#{} meets the sheet margin", i + 1),
            Block::Part(i, j) => format!("#{} meets #{} at the part gap", i + 1, j + 1),
        }
    }
}

/// Each selected part's column and row number along the axes that grow,
/// turned into how many gap steps it moves along X and Y (HM23), and the
/// smallest distance between neighbouring columns' (rows') centres, which
/// caps a pull together so no column passes another.
fn factors(sheet: &[Placed], sel: &[usize], grow: [Grow; 2]) -> (Vec<[f64; 2]>, usize, f64) {
    let mut fac = vec![[0.0; 2]; sel.len()];
    let (mut lines, mut closest) = (0, f64::INFINITY);
    for (a, g) in grow.into_iter().enumerate() {
        if g == Grow::No {
            continue;
        }
        let centre = |k: usize| {
            let p = &sheet[sel[k]];
            if a == 0 { p.x + p.w / 2.0 } else { p.y + p.h / 2.0 }
        };
        let mut order: Vec<usize> = (0..sel.len()).collect();
        order.sort_by(|&i, &j| centre(i).total_cmp(&centre(j)));
        let mut rank = vec![0usize; sel.len()];
        let mut n = 0;
        let mut prev = f64::NEG_INFINITY;
        for &k in &order {
            let c = centre(k);
            if n == 0 || c - prev > SAME_LINE {
                if n > 0 {
                    closest = closest.min(c - prev);
                }
                n += 1;
            }
            rank[k] = n - 1;
            prev = c;
        }
        lines = lines.max(n);
        let last = (n - 1) as f64;
        for k in 0..sel.len() {
            let r = rank[k] as f64;
            fac[k][a] = match g {
                Grow::Plus => r,
                Grow::Minus => r - last,
                _ => r - last / 2.0,
            };
        }
    }
    (fac, lines, closest)
}

/// The tests for one spread: the sheet, which parts move and by how many
/// steps, and what was already wrong before it moved (which doesn't stop it).
struct Trial<'a> {
    memo: nest::ShapeMemo<'a>,
    sheet: &'a [Placed],
    sel: &'a [usize],
    fac: Vec<[f64; 2]>,
    /// For each part on the sheet, its place in `sel`.
    moving: Vec<Option<usize>>,
    spec: &'a SheetSpec,
    f: &'a SheetFormat,
    collision: bool,
    /// Selected parts already off the sheet, and the parts each selected one
    /// already sits closer than the gap to (HM24).
    off: Vec<bool>,
    close: Vec<Vec<usize>>,
}

impl<'a> Trial<'a> {
    fn sheet_at(&self, t: f64) -> Vec<Placed> {
        let mut s = self.sheet.to_vec();
        for (k, &i) in self.sel.iter().enumerate() {
            s[i].x += self.fac[k][0] * t;
            s[i].y += self.fac[k][1] * t;
        }
        s
    }

    /// Every way the selection, spread by `t`, breaks the rules (all of them
    /// when `all`, else the first).
    fn blocks(&mut self, t: f64, all: bool) -> Vec<Block> {
        let s = self.sheet_at(t);
        let gap = self.spec.gap - 1e-6;
        let mut out = vec![];
        for (k, &i) in self.sel.iter().enumerate() {
            if !self.off.get(k).copied().unwrap_or(false) && !part_fits_format(self.memo.parts(), self.spec, self.f, &s[i]) {
                out.push(Block::Sheet(i));
                if !all {
                    return out;
                }
            }
            let mut mv = self.memo.moving(s[i]);
            for (j, o) in s.iter().enumerate() {
                if j == i || self.close.get(k).is_some_and(|c| c.contains(&j)) {
                    continue;
                }
                match self.moving[j] {
                    // Parts in the same column and row keep their places
                    // between them; each other pair is tested once.
                    Some(kj) if kj <= k || self.fac[kj] == self.fac[k] => continue,
                    None if !self.collision => continue,
                    _ => {}
                }
                if self.memo.clash(&mut mv, j, o, gap) {
                    out.push(Block::Part(i, j));
                    if !all {
                        return out;
                    }
                }
            }
        }
        out
    }
}

/// Spread the selection `how` (HM22), every gap between neighbouring
/// columns (rows) growing by `by` mm, or shrinking by it when `together`
/// (HM25); `f64::INFINITY` = as far as there is room. The selection stops
/// where a part would go past the sheet margin or, with collision on, come
/// closer than the part gap to a part that stays (the selected parts never
/// come closer than the gap to each other); it goes as far as it can up to
/// that point (HM24). Exploding spreads the columns, then the rows, each as
/// far as it can, so one way that has no room doesn't hold the other back;
/// from the middle, a side that meets the margin stays there and the rest
/// goes on spreading the other way. Refused when nothing can move.
#[allow(clippy::too_many_arguments)]
pub fn spread(parts: &[Part], sheet: &[Placed], sel: &[usize], how: Spread, by: f64, together: bool, spec: &SheetSpec, f: &SheetFormat, collision: bool) -> Result<Spreading, String> {
    let sel = super::arrange::clean(sheet, sel);
    if sel.is_empty() {
        return Err("Select the parts to spread first.".into());
    }
    if by.is_nan() || by <= 0.0 {
        return Err("Give a distance above 0 for each gap to grow by.".into());
    }
    let mut cur = sheet.to_vec();
    let mut grew = [0.0; 2];
    let (mut why, mut errs) = (vec![], vec![]);
    for (a, g) in how.grow().into_iter().enumerate().filter(|(_, g)| *g != Grow::No) {
        match along(parts, &cur, &sel, how, a, g, by, together, spec, f, collision) {
            Ok((s, t, w)) => {
                cur = s;
                grew[a] = t;
                why.extend(w);
            }
            Err(e) => errs.push(e),
        }
    }
    if grew.iter().all(|g| g.abs() <= EPS) {
        let e = errs.iter().find(|e| !e.starts_with("Nothing to spread")).or(errs.first());
        return Err(e.cloned().unwrap_or_else(|| "Nothing to spread.".into()));
    }
    Ok(Spreading { places: sel.iter().map(|&i| (i, cur[i])).collect(), grew, stopped: why.into_iter().reduce(|a, b| format!("{a}; {b}")) })
}

/// `spread` along one axis (0 = X, 1 = Y), growing as `g` says: the sheet
/// after it, how far the gaps went (signed) and, when short of `by`, why.
/// From the middle, a side that meets the margin stays and the others go on.
#[allow(clippy::too_many_arguments)]
fn along(parts: &[Part], sheet: &[Placed], sel: &[usize], how: Spread, a: usize, g: Grow, by: f64, together: bool, spec: &SheetSpec, f: &SheetFormat, collision: bool) -> Result<(Vec<Placed>, f64, Option<String>), String> {
    let (mut g, mut left, mut cur, mut total, mut why) = (g, by, sheet.to_vec(), 0.0, None);
    for _ in 0..2 {
        let r = run(parts, &cur, sel, how, a, g, left, together, spec, f, collision)?;
        total += r.grew;
        left -= r.grew.abs();
        cur = r.sheet;
        why = r.why;
        match r.margin {
            Some(next) if g == Grow::Middle && !together && left > EPS => g = next,
            _ => break,
        }
    }
    if total.abs() <= EPS {
        let way = if together { "together" } else { how.name() };
        return Err(format!("No room to move them {way}: {}.", why.unwrap_or_else(|| "they are already as close as they can be".into())));
    }
    let short = total.abs() + 1e-6 < by;
    Ok((cur, total, if short { Some(why.unwrap_or_else(|| "the columns are as close as they can be without passing each other".into())) } else { None }))
}

/// One run of a spread along axis `a`: the sheet after it, how far the gaps
/// went (signed), what stopped it and, when that was the sheet margin, how
/// the axis grows next so the side at the margin stays.
struct Run {
    sheet: Vec<Placed>,
    grew: f64,
    why: Option<String>,
    margin: Option<Grow>,
}

#[allow(clippy::too_many_arguments)]
fn run(parts: &[Part], sheet: &[Placed], sel: &[usize], how: Spread, a: usize, g: Grow, by: f64, together: bool, spec: &SheetSpec, f: &SheetFormat, collision: bool) -> Result<Run, String> {
    let mut grow = [Grow::No; 2];
    grow[a] = g;
    let (fac, lines, closest) = factors(sheet, sel, grow);
    if lines < 2 {
        if how == Spread::Out {
            return Err(format!("Nothing to spread {}: select two or more parts.", how.name()));
        }
        let what = if a == 1 { "rows (one above another)" } else { "columns (side by side)" };
        return Err(format!("Nothing to spread {}: the selected parts are all in one line. Select parts in two or more {what}.", how.name()));
    }
    let maxf = fac.iter().flat_map(|v| v.iter()).fold(0.0f64, |m, v| m.max(v.abs()));
    let mut limit = by;
    if together {
        // HM25: no column passes the next.
        limit = limit.min(closest - SAME_LINE);
    } else if limit.is_infinite() {
        // Past this the far part is off the sheet anyway.
        limit = f.w.max(f.h) / maxf;
    }
    let sign = if together { -1.0 } else { 1.0 };
    let mut moving = vec![None; sheet.len()];
    for (k, &i) in sel.iter().enumerate() {
        moving[i] = Some(k);
    }
    let mut trial = Trial { memo: nest::ShapeMemo::new(parts), sheet, sel, fac, moving, spec, f, collision, off: vec![], close: vec![] };
    // HM24: what is already wrong before the spread doesn't hold it back.
    trial.off = sel.iter().map(|&i| !part_fits_format(parts, spec, f, &sheet[i])).collect();
    trial.close = vec![vec![]; sel.len()];
    for b in trial.blocks(0.0, true) {
        if let Block::Part(i, j) = b {
            if let Some(k) = trial.moving[i] {
                trial.close[k].push(j);
            }
            if let Some(k) = trial.moving[j] {
                trial.close[k].push(i);
            }
        }
    }
    // March in steps short enough that no part can jump over another (two
    // parts close in by at most the part gap, or 1 mm, a step), then back off
    // to the last amount that fits.
    let dt = spec.gap.max(1.0) / (2.0 * maxf);
    let mut ok = 0.0f64;
    let mut bad = None;
    while ok < limit - 1e-9 {
        let t = (ok + dt).min(limit);
        if trial.blocks(sign * t, false).is_empty() {
            ok = t;
        } else {
            bad = Some(t);
            break;
        }
    }
    if let Some(mut hi) = bad {
        for _ in 0..BACKOFF_STEPS {
            let mid = (ok + hi) / 2.0;
            if trial.blocks(sign * mid, false).is_empty() {
                ok = mid;
            } else {
                hi = mid;
            }
        }
        bad = Some(hi);
    }
    let block = bad.and_then(|t| trial.blocks(sign * t, false).into_iter().next());
    // The side that met the margin stays: the lowest column for the low side.
    let margin = match block {
        Some(Block::Sheet(i)) => trial.moving[i].map(|k| if trial.fac[k][a] * sign < 0.0 { Grow::Plus } else { Grow::Minus }),
        _ => None,
    };
    let ok = if ok <= EPS { 0.0 } else { ok };
    Ok(Run { sheet: trial.sheet_at(sign * ok), grew: sign * ok, why: block.as_ref().map(Block::say), margin })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nest::Shape;

    const GAP: f64 = 6.35;

    fn spec() -> SheetSpec {
        SheetSpec { w: 1000.0, h: 500.0, margin: 10.0, gap: GAP, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] }
    }
    fn fmt() -> SheetFormat {
        SheetFormat::rect(1000.0, 500.0)
    }
    fn parts() -> Vec<Part> {
        vec![Part { name: "P".into(), shape: Shape::Rectangle, w: 50.0, h: 20.0, qty: 9, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }]
    }
    fn at(x: f64, y: f64) -> Placed {
        Placed { part: 0, x, y, w: 50.0, h: 20.0, turns: 0, mirror: false, spin: Default::default() }
    }
    /// A 3 × 2 grid of 50 × 20 parts at the gap, from (100, 100).
    fn grid() -> Vec<Placed> {
        let mut v = vec![];
        for r in 0..2 {
            for c in 0..3 {
                v.push(at(100.0 + c as f64 * (50.0 + GAP), 100.0 + r as f64 * (20.0 + GAP)));
            }
        }
        v
    }
    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.01
    }
    fn apply(sheet: &mut [Placed], r: &Spreading) {
        for &(i, p) in &r.places {
            sheet[i] = p;
        }
    }


    #[test]
    fn exploding_grows_every_gap_by_the_step_about_the_middle() {
        let ps = parts();
        let mut sheet = grid();
        let all: Vec<usize> = (0..6).collect();
        let r = spread(&ps, &sheet, &all, Spread::Out, 10.0, false, &spec(), &fmt(), true).unwrap();
        assert!(close(r.grew[0], 10.0) && close(r.grew[1], 10.0) && r.stopped.is_none());
        apply(&mut sheet, &r);
        // The middle column stays; the outer ones go out 10 mm; the rows 5 mm each.
        assert!(close(sheet[1].x, 100.0 + 50.0 + GAP) && close(sheet[0].x, 90.0) && close(sheet[2].x, 100.0 + 2.0 * (50.0 + GAP) + 10.0), "{sheet:?}");
        assert!(close(sheet[0].y, 95.0) && close(sheet[3].y, 100.0 + 20.0 + GAP + 5.0));
        // Every gap between neighbours is now the part gap + 10.
        assert!(close(sheet[1].x - (sheet[0].x + 50.0), GAP + 10.0) && close(sheet[3].y - (sheet[0].y + 20.0), GAP + 10.0));
    }

    #[test]
    fn spreading_toward_a_side_keeps_the_far_column_put() {
        let ps = parts();
        let sheet = grid();
        let all: Vec<usize> = (0..6).collect();
        let r = spread(&ps, &sheet, &all, Spread::Toward(Dir::Right), 10.0, false, &spec(), &fmt(), true).unwrap();
        assert!(close(r.places[0].1.x, 100.0) && close(r.places[1].1.x, 100.0 + 50.0 + GAP + 10.0) && close(r.places[2].1.x, 100.0 + 2.0 * (50.0 + GAP) + 20.0));
        assert!(r.places.iter().zip(&sheet).all(|(a, b)| close(a.1.y, b.y)), "sideways only");
        let r = spread(&ps, &sheet, &all, Spread::Toward(Dir::Up), 4.0, false, &spec(), &fmt(), true).unwrap();
        assert!(close(r.places[0].1.y, 100.0) && close(r.places[3].1.y, 100.0 + 20.0 + GAP + 4.0));
        let r = spread(&ps, &sheet, &all, Spread::Toward(Dir::Left), 10.0, false, &spec(), &fmt(), true).unwrap();
        assert!(close(r.places[2].1.x, sheet[2].x) && close(r.places[0].1.x, 80.0));
    }

    #[test]
    fn a_spread_stops_at_the_margin_or_the_next_part() {
        let ps = parts();
        let mut sheet = grid();
        // A part that stays, 40 mm right of the grid.
        let right = 100.0 + 3.0 * 50.0 + 2.0 * GAP + 40.0;
        sheet.push(at(right, 100.0));
        let sel: Vec<usize> = (0..6).collect();
        // To the right by 30 a gap: the far column would go 60 — it stops one gap short of the part.
        let r = spread(&ps, &sheet, &sel, Spread::Toward(Dir::Right), 30.0, false, &spec(), &fmt(), true).unwrap();
        assert!(close(r.places[2].1.x + 50.0, right - GAP), "{:?}", r.places[2].1);
        assert!(r.stopped.as_deref().is_some_and(|w| w.contains("#7")), "{:?}", r.stopped);
        // With collision off only the margin stops it: as far as there is room.
        let r = spread(&ps, &sheet, &sel, Spread::Toward(Dir::Right), f64::INFINITY, false, &spec(), &fmt(), false).unwrap();
        assert!(close(r.places[2].1.x + 50.0, 990.0), "{:?}", r.places[2].1);
        assert!(r.stopped.unwrap().contains("margin"));
        // Up against the left margin, a spread to the left can't move.
        let mut edge = grid();
        for p in &mut edge {
            p.x -= 90.0;
        }
        let e = spread(&ps, &edge, &sel, Spread::Toward(Dir::Left), 5.0, false, &spec(), &fmt(), true).unwrap_err();
        assert!(e.contains("margin"), "{e}");
    }

    #[test]
    fn a_group_against_the_margin_explodes_away_from_it() {
        let ps = parts();
        let mut sheet = grid();
        for p in &mut sheet {
            p.x -= 90.0;
        }
        let all: Vec<usize> = (0..6).collect();
        let r = spread(&ps, &sheet, &all, Spread::Out, 10.0, false, &spec(), &fmt(), true).unwrap();
        // The left column stays at the margin and the others go right; the rows spread from their middle.
        assert!(close(r.places[0].1.x, 10.0) && close(r.places[1].1.x, 10.0 + 50.0 + GAP + 10.0) && close(r.places[2].1.x, 10.0 + 2.0 * (50.0 + GAP) + 20.0), "{:?}", r.places);
        assert!(close(r.places[0].1.y, 95.0) && r.stopped.is_none());
        // As far as there is room: the middle first, then away from the margin, until the far column meets the other one.
        let r = spread(&ps, &sheet, &all, Spread::Wide, f64::INFINITY, false, &spec(), &fmt(), true).unwrap();
        assert!(close(r.places[0].1.x, 10.0) && close(r.places[2].1.x + 50.0, 990.0), "{:?}", r.places);
    }

    #[test]
    fn pulling_together_stops_at_the_part_gap() {
        let ps = parts();
        let sheet = grid();
        let all: Vec<usize> = (0..6).collect();
        let out = spread(&ps, &sheet, &all, Spread::Out, 25.0, false, &spec(), &fmt(), true).unwrap();
        let mut spread_out = sheet.clone();
        apply(&mut spread_out, &out);
        let back = spread(&ps, &spread_out, &all, Spread::Out, f64::INFINITY, true, &spec(), &fmt(), true).unwrap();
        assert!(back.grew[0] < -24.9 && back.places.iter().zip(&sheet).all(|(a, b)| (a.1.x - b.x).abs() < 0.05 && (a.1.y - b.y).abs() < 0.05), "{:?}", back.places);
        // Already at the gap: nothing to pull.
        assert!(spread(&ps, &sheet, &all, Spread::Out, 5.0, true, &spec(), &fmt(), true).unwrap_err().contains("part gap"));
    }

    #[test]
    fn one_column_has_nothing_to_spread_sideways() {
        let ps = parts();
        let sheet = vec![at(100.0, 100.0), at(100.0, 200.0)];
        let e = spread(&ps, &sheet, &[0, 1], Spread::Wide, 10.0, false, &spec(), &fmt(), true).unwrap_err();
        assert!(e.contains("columns"), "{e}");
        let r = spread(&ps, &sheet, &[0, 1], Spread::Out, 10.0, false, &spec(), &fmt(), true).unwrap();
        assert!(close(r.places[0].1.x, 100.0) && close(r.places[1].1.y - r.places[0].1.y, 110.0), "{:?}", r.places);
    }

    #[test]
    fn parts_already_too_close_do_not_hold_a_spread_back() {
        let ps = parts();
        // #2 sits 2 mm from #1 (under the gap); #3 stays put far away.
        let sheet = vec![at(100.0, 100.0), at(152.0, 100.0), at(600.0, 300.0)];
        let r = spread(&ps, &sheet, &[0, 1], Spread::Wide, 10.0, false, &spec(), &fmt(), true).unwrap();
        assert!(close(r.places[1].1.x - r.places[0].1.x, 62.0));
    }

    #[test]
    fn a_large_grid_spreads_to_the_end_quickly() {
        let ps = parts();
        let mut sheet = vec![];
        for r in 0..8 {
            for c in 0..8 {
                sheet.push(at(300.0 + c as f64 * (50.0 + GAP), 100.0 + r as f64 * (20.0 + GAP)));
            }
        }
        let all: Vec<usize> = (0..sheet.len()).collect();
        let t0 = std::time::Instant::now();
        let r = spread(&ps, &sheet, &all, Spread::Out, f64::INFINITY, false, &spec(), &fmt(), true).unwrap();
        assert!(r.stopped.unwrap().contains("margin"));
        assert!(t0.elapsed().as_secs_f64() < 2.0, "{:?}", t0.elapsed());
    }
}
