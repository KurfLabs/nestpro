//! Bar nesting (TUB-10). A layout is derived from the ordered tube parts and
//! the available stock lengths. Planning never changes stock or the parts.

use super::tube::{self, Section, TubePart};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod limited;
pub(in crate::engine) mod mitres;
pub use mitres::Mitres;
mod orientation;
mod turns;
pub(super) use orientation::orientation;
pub(in crate::engine) use turns::Drawings;
pub use turns::restriction as reverse_restriction;
#[cfg(test)]
#[path = "bars/tests.rs"]
mod inventory_tests;
mod stock;
pub use stock::{Inventory, Lot, Usage};

/// TU26, TU209. All lengths in mm. Unlimited sizes unless the order
/// carries a snapshot of the relevant stock in the Library.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub length: f64,
    pub lengths: Vec<f64>,
    pub trim: f64,
    pub tail: f64,
    pub gap: f64,
    pub remnant: f64,
    pub common: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reverse: bool,
    #[serde(skip_serializing_if = "Mitres::off")]
    pub mitres: Mitres,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inventory: Option<Inventory>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            length: 6000.0,
            lengths: Vec::new(),
            trim: 10.0,
            tail: 200.0,
            gap: 5.0,
            remnant: 500.0,
            common: false,
            reverse: false,
            mitres: Mitres::Off,
            inventory: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bar {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock_ref: Option<String>,
    pub length: f64,
    pub pieces: Vec<Piece>,
    /// Free length after the last piece, excluding the tail reserve.
    pub leftover: f64,
    pub keep: bool,
    /// Sum of nominal part lengths, excluding trim, gaps and bevel allowances.
    pub used: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    /// Index into the job's tube parts, from zero.
    pub part: usize,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reversed: bool,
    /// Long points on the outside of the tube, measured from the stock front.
    pub start: f64,
    pub end: f64,
    /// This piece's left end is the previous piece's right cut.
    pub shared: bool,
    /// Saved advance before this piece because matching ends occupy the same axial range.
    #[serde(default, skip_serializing_if = "mitres::zero")]
    pub gain: f64,
}

const MAX_PIECES: u32 = 100_000;
const EPS: f64 = 1e-8;

impl Settings {
    fn stock_lengths(&self) -> Result<Vec<f64>, String> {
        for (value, field) in [
            (self.trim, "Front trim"),
            (self.tail, "Tail reserve"),
            (self.gap, "Part gap"),
            (self.remnant, "Minimum remnant"),
        ] {
            if !value.is_finite() || value < 0.0 {
                return Err(format!("{field} must be a finite length of 0 mm or more."));
            }
        }
        if matches!(self.mitres, Mitres::Gap | Mitres::Fit) && self.gap <= EPS {
            return Err("Give a positive part gap for two separate mitres, or turn mitre nesting off.".into());
        }
        if let Some(inventory) = &self.inventory {
            inventory.validate()?;
            return Ok(vec![]);
        }
        let mut lengths = self.lengths.clone();
        lengths.push(self.length);
        for &length in &lengths {
            if !length.is_finite() || length <= 0.0 {
                return Err("Give a positive, finite length for every stock bar.".into());
            }
            if length <= self.trim + self.tail {
                return Err(format!(
                    "No usable length on a {} mm bar. Reduce the front trim or tail reserve, or use longer stock.",
                    tube::fmt(length)
                ));
            }
        }
        lengths.sort_by(f64::total_cmp);
        lengths.dedup();
        Ok(lengths)
    }
}

// TU26. A resolved grade follows its current name across a rename. Unknown
// grades still need the saved name to distinguish matching file numbers. Compare the effective radius even when implicit.
type Profile<'a> = (usize, &'a str, &'static str, [u64; 6]);

fn profile(p: &TubePart) -> Profile<'_> {
    stock_key(p.material, &p.material_name, &p.section)
}

fn stock_key<'a>(material: usize, name: &'a str, s: &Section) -> Profile<'a> {
    let fallback = if super::material::exists(material) { "" } else { name };
    // TU35: the opening, root and toes distinguish otherwise equal stock.
    let sizes = [s.width, s.height, s.wall, s.corner_radius(), s.inner_corner(), s.toe_radius()];
    (material, fallback, s.shape.key(), sizes.map(|v| v.abs().to_bits()))
}

// TU839. The tilt changes the axial reach most where the wall
// is thickest along the turning tool. On a small radius that need
// not be at the diagonal. Bound the distance from pivot to skin
// minus that to the bore over one half of each bend.
fn turn_depth(wall: f64, r: f64, root: f64, pivot: f64) -> f64 {
    let diagonal = wall + (std::f64::consts::SQRT_2 - 1.) * (wall + root - r).max(0.);
    if (r == 0. && root == 0.) || (pivot == r && (r - wall - root).abs() < 1e-10) {
        return diagonal;
    }
    let radii = |i: usize| {
        let slope = i as f64 / 128.;
        let norm = (1. + slope * slope).sqrt();
        let at = |extent: f64, radius: f64| {
            let centre = extent - radius;
            if slope * extent <= centre {
                return extent * norm;
            }
            let cross = centre * (1. - slope) / norm;
            centre * (1. + slope) / norm + ((radius - cross) * (radius + cross)).max(0.).sqrt()
        };
        (at(pivot, r), at(pivot - wall, root))
    };
    // Both radial distances are monotone between an axis and the
    // diagonal. Use opposite interval extrema to avoid missing a peak.
    let mut depth = diagonal.max(wall);
    let mut prev = radii(0);
    for i in 1..=128 {
        let next = radii(i);
        depth = depth.max(next.0.max(prev.0) - next.1.min(prev.1));
        prev = next;
    }
    depth
}

/// TU27. The nominal length reaches each end's long point on the outside
/// (TU19). On a bevel the inside can project past it (TU20). Reserve extra
/// length using the steepest combined inclination, an estimate.
pub fn allowance(part: &TubePart, right: bool) -> f64 {
    let e = &part.ends[usize::from(right)];
    if e.bevel == 0.0 {
        return 0.0;
    }
    let mitre = e.top.to_radians().tan().hypot(e.side.to_radians().tan()).atan();
    // TU836, TU839. Allow for the full turn through the heel.
    let s = &part.section;
    let depth = |pivot| turn_depth(s.wall, s.corner_radius(), s.inner_corner(), pivot);
    let wall = if s.shape.is_open() {
        (0..s.shape.faces().len() - 1).map(|i| depth(s.turn_radius(i))).fold(s.wall, f64::max)
    } else if s.shape.fixed_radius() {
        s.wall
    } else {
        depth(s.corner_radius().max(1.5 * s.wall).min(s.width.min(s.height) * 0.5))
    };
    wall * (mitre + e.bevel.to_radians()).tan()
}

/// Rebuild just the section and ends through the editor's checks. The
/// program writer checks features separately in their requested order.
pub(super) fn check_part(part: &TubePart) -> Result<TubePart, String> {
    let s = &part.section;
    let section = Section::with_radii(s.shape, s.width, Some(s.height), s.wall, s.corner, s.root, s.toe)?;
    if section != *s {
        return Err("Check the height of this section. A round or square tube needs equal outside dimensions.".into());
    }
    let mut checked = TubePart::new(&part.name, part.material, &part.material_name, section, part.length, part.qty)?;
    if let Some(weld) = part.weld {
        weld.validate(s)?;
    }
    checked.set_ends(part.ends.clone())?;
    Ok(checked)
}

// Index the open bars by free length, then opening order. Nonnegative finite
// lengths sort in the same order as their bits. Keep the ones ending square
// separate, as a square starting edge may fit them without a gap.
#[derive(Default)]
struct OpenBars {
    ordinary: [orientation::Open; 2],
    mates: BTreeMap<mitres::Key, orientation::Open>,
}

#[derive(Clone, Copy, Debug)]
struct Need {
    i: usize,
    alternate: Option<usize>,
    span: f64,
    left: f64,
    right: f64,
}

impl Bar {
    fn blank(length: f64, stock_ref: Option<String>, s: &Settings) -> Self {
        Bar { length, stock_ref, pieces: vec![], leftover: length - s.trim - s.tail, keep: false, used: 0. }
    }
}

impl Need {
    /// TU136, TU202. A chosen start or corner run needs its own cut.
    fn fit(self, part: &TubePart, square: bool, s: &Settings) -> Option<(f64, bool)> {
        let shared = s.common && square && part.ends[0].can_share_start();
        if square && part.ends[0].is_square() && !part.ends[0].can_share_start() && s.gap <= EPS {
            return None;
        }
        Some((self.span + if shared { 0. } else { s.gap }, shared))
    }

    fn append(self, parts: &[TubePart], s: &Settings, bar: &mut Bar, shared: bool) -> Result<(), String> {
        let p = &parts[self.i];
        let front = bar
            .pieces
            .last()
            .map_or(s.trim, |prev| prev.end + allowance(&parts[prev.part], true) + if shared { 0. } else { s.gap });
        let gain = bar.pieces.last().and_then(|prev| mitres::pair(&parts[prev.part], p, s)).map_or(0., |v| v.gain);
        let start = front + self.left - gain;
        let end = start + p.length;
        let free = bar.length - s.tail - (end + self.right);
        if end <= start || free < -EPS || !end.is_finite() || !free.is_finite() {
            return Err(format!(
                "Check the stock and part dimensions. Cannot place {} within the usable bar length.",
                p.name
            ));
        }
        bar.pieces.push(Piece { part: self.i, reversed: false, start, end, shared, gain });
        bar.used += p.length;
        bar.leftover = free.max(0.);
        bar.keep = bar.leftover > EPS && bar.leftover + EPS >= s.remnant;
        Ok(())
    }
}

fn place(
    parts: &[TubePart],
    s: &Settings,
    bars: &mut Vec<Bar>,
    bins: &mut OpenBars,
    need: Need,
    fresh: impl FnOnce() -> Option<(f64, Option<String>)>,
) -> Result<(), String> {
    // TU773. Try both presentations against the same open bars.
    // Prefer the greater material saving, then the tighter fit.
    #[derive(Clone, Copy)]
    struct Fit {
        free: f64,
        index: usize,
        square: usize,
        shared: bool,
        old: Option<(u8, u64)>,
        needed: f64,
    }
    impl Fit {
        fn saves(self, b: Self) -> bool {
            if (self.needed - b.needed).abs() > EPS {
                return self.needed < b.needed;
            }
            if self.shared != b.shared {
                return self.shared;
            }
            self.free < b.free - EPS
        }
    }
    let attempt = |need: Need| {
        let p = &parts[need.i];
        let station = p.weld.map(tube::Weld::key);
        let best = bins
            .ordinary
            .iter()
            .enumerate()
            .filter_map(|(square, bin)| {
                let (needed, shared) = need.fit(p, square == 1, s)?;
                let min = (needed - EPS).max(0.0).to_bits();
                let (free, index, old) = bin.best(min, station)?;
                Some(Fit { free: f64::from_bits(free) - needed, index, square, shared, old, needed })
            })
            .min_by(|a, b| a.free.total_cmp(&b.free).then_with(|| a.index.cmp(&b.index)));
        // Search the matching plane as well. A bar with too little room
        // for the nominal length can accept an overlapping pair.
        let matched = mitres::key(p, false, s).and_then(|key| {
            let plane = mitres::plane(p, false);
            mitres::select(&bins.mates, key, s.mitres, |previous, bin| {
                let joint = mitres::joint(&p.section, Some(previous), plane, s)?;
                let needed = need.span + (if joint.shared { 0. } else { s.gap }) - joint.gain;
                let (free, index, old) = bin.best((needed - EPS).max(0.).to_bits(), station)?;
                let fit =
                    Fit { free: f64::from_bits(free) - needed, index, square: 0, shared: joint.shared, old, needed };
                Some((joint.gain, fit))
            })
        });
        matched.or(best)
    };
    let mut best = attempt(need);
    let mut need = need;
    if let Some(other) = need.other()
        && let Some(option) = attempt(other)
        && best.is_none_or(|q| option.saves(q))
    {
        need = other;
        best = Some(option);
    }
    let p = &parts[need.i];
    let station = p.weld.map(tube::Weld::key);
    let (index, shared, setup) = if let Some(Fit { index, square, shared, old, .. }) = best {
        let free = bars[index].leftover.to_bits();
        bins.ordinary[square].remove(free, index, old);
        if let Some(key) = mitres::key(&parts[bars[index].pieces.last().unwrap().part], true, s) {
            mitres::release(&mut bins.mates, key, free, index, old);
        }
        (index, shared, old.or(station))
    } else {
        let (length, reference) = fresh().ok_or_else(|| format!("No available bar for {}.", p.name))?;
        bars.push(Bar::blank(length, reference, s));
        (bars.len() - 1, false, station)
    };
    let bar = &mut bars[index];
    need.append(parts, s, bar, shared)?;
    bins.ordinary[usize::from(p.ends[1].is_square())].insert(bar.leftover.to_bits(), index, setup);
    if let Some(k) = mitres::key(p, true, s) {
        bins.mates.entry(k).or_default().insert(bar.leftover.to_bits(), index, setup);
    }
    Ok(())
}

/// TU26–TU28. Best fit decreasing, then take the shortest offered stock
/// covering each bar. Return the whole order or explain why it won't fit.
pub fn nest(parts: &[TubePart], settings: &Settings) -> Result<Vec<Bar>, String> {
    let lengths = settings.stock_lengths()?;
    let usable = lengths.last().map(|length| length - settings.tail - settings.trim);
    let mut order = Vec::new();
    let mut count = 0;
    for (i, p) in parts.iter().enumerate().filter(|(_, p)| p.qty > 0) {
        if p.qty > MAX_PIECES - count {
            return Err(format!("Split the order into jobs of at most {MAX_PIECES} tube pieces each."));
        }
        count += p.qty;
        check_part(p).map_err(|e| format!("{} — {e}", p.name))?;
        let left = allowance(p, false);
        let right = allowance(p, true);
        let span = left + p.length + right;
        if !span.is_finite() {
            return Err(format!("Check the length and bevel allowances for {}.", p.name));
        }
        if let Some(usable) = usable.filter(|&length| span > length + EPS) {
            return Err(format!(
                "{} needs {} mm including bevel allowances. The longest bar has {} mm usable. Choose longer stock or reduce the trim or tail reserve.",
                p.name,
                tube::fmt(span),
                tube::fmt(usable)
            ));
        }
        order.push(Need { i, span, left, right, alternate: None });
    }
    if order.is_empty() {
        return Err("Add a tube part with a positive quantity before nesting bars.".into());
    }
    // Stable sort keeps job order for equal lengths.
    order.sort_by(|a, b| b.span.total_cmp(&a.span));
    turns::nest(parts, settings, &lengths, order)
}

fn layout(parts: &[TubePart], settings: &Settings, lengths: &[f64], order: &[Need]) -> Result<Vec<Bar>, String> {
    if let Some(stock) = &settings.inventory {
        return limited::nest(parts, settings, stock, order);
    }

    let longest = *lengths.last().ok_or("Choose a stock length before nesting.")?;
    let matched = mitres::sequence(parts, order, settings);
    let plain = order.iter().flat_map(|&n| std::iter::repeat_n(n, parts[n.i].qty as usize));
    let first = unlimited(parts, settings, lengths, longest, plain.clone())?;
    if matched.is_empty() && settings.mitres != Mitres::Fit {
        return Ok(first);
    }
    let second = if matched.is_empty() {
        None
    } else {
        Some(unlimited(parts, settings, lengths, longest, matched.into_iter())?)
    };
    let score = |bars: &[Bar]| {
        let stock = bars.iter().map(|b| b.length).sum::<f64>();
        let used = bars.iter().map(|b| b.length - b.leftover).sum::<f64>();
        (stock.to_bits(), bars.len(), used.to_bits())
    };
    let mut original = unlimited(parts, &mitres::plain(settings), lengths, longest, plain)?;
    mitres::compact(parts, settings, &mut original)?;
    shorten(parts, settings, lengths, longest, &mut original);
    let best = second.filter(|v| score(v) < score(&first)).unwrap_or(first);
    Ok(if score(&original) < score(&best) { original } else { best })
}

fn unlimited(
    parts: &[TubePart],
    settings: &Settings,
    lengths: &[f64],
    longest: f64,
    order: impl Iterator<Item = Need>,
) -> Result<Vec<Bar>, String> {
    let mut bars: Vec<Bar> = Vec::new();
    let mut open = BTreeMap::<Profile, OpenBars>::new();
    for need in order {
        let p = &parts[need.i];
        let bins = open.entry(profile(p)).or_default();
        place(parts, settings, &mut bars, bins, need, || Some((longest, None)))?;
    }
    shorten(parts, settings, lengths, longest, &mut bars);
    Ok(bars)
}

fn shorten(parts: &[TubePart], settings: &Settings, lengths: &[f64], longest: f64, bars: &mut [Bar]) {
    for bar in bars {
        let last = bar.pieces.last().unwrap();
        let required = last.end + allowance(&parts[last.part], true) + settings.tail;
        let shortest = lengths.partition_point(|&l| l + EPS < required);
        bar.length = lengths.get(shortest).copied().unwrap_or(longest);
        bar.leftover = (bar.length - required).max(0.0);
        bar.keep = bar.leftover > EPS && bar.leftover + EPS >= settings.remnant;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tube::{EndCut, Shape};

    fn part(name: &str, length: f64, qty: u32) -> TubePart {
        let s = Section::new(Shape::Square, 50.0, None, 3.0, None).unwrap();
        TubePart::new(name, 0, "Steel", s, length, qty).unwrap()
    }

    #[test]
    fn stock_match_follows_a_renamed_grade_and_keeps_unknown_grades_separate() {
        let base = part("DEMO-A", 100.0, 1);
        let mut parts = vec![base.clone(); 9];
        parts[1].section.corner = Some(6.0); // implicit TU2 radius
        parts[2].section.corner = Some(5.0);
        parts[3].section.wall = 2.5;
        parts[4].material = 1;
        parts[5].material_name = "Steel B".to_string();
        parts[6].section = Section::new(Shape::Round, 50.0, None, 3.0, None).unwrap();
        parts[7].material = super::super::material::UNRESOLVED;
        parts[8].material = parts[7].material;
        parts[8].material_name = "Other".into();
        let bars = nest(&parts, &Settings::default()).unwrap();
        assert_eq!(bars.len(), 7);
        assert_eq!(bars[0].pieces.len(), 3);
        assert_eq!(bars[0].pieces[1].part, 1);
        for bar in bars {
            let stock = &parts[bar.pieces[0].part];
            assert!(bar.pieces.iter().all(|p| profile(stock) == profile(&parts[p.part])));
        }
    }

    #[test]
    fn best_fit_respects_ordered_quantities_and_uses_shorter_stock_when_it_fits() {
        let s = Settings {
            length: 900.0,
            lengths: vec![1200.0, 900.0, 500.0],
            tail: 45.0,
            remnant: 220.0,
            ..Settings::default()
        };
        let parts =
            [part("DEMO-S", 320.0, 2), part("DEMO-L", 800.0, 1), part("DEMO-M", 670.0, 1), part("DEMO-N", 225.0, 1)];
        let bars = nest(&parts, &s).unwrap();
        assert_eq!(nest(&parts, &s).unwrap(), bars);
        assert_eq!(bars.len(), 3);
        assert_eq!(bars.iter().map(|b| b.length).collect::<Vec<_>>(), [1200.0, 1200.0, 500.0]);
        assert_eq!(
            bars[0].pieces,
            [
                Piece { part: 1, start: 10.0, end: 810.0, shared: false, gain: 0., reversed: false },
                Piece { part: 0, start: 815.0, end: 1135.0, shared: false, gain: 0., reversed: false },
            ]
        );
        assert_eq!(bars[0].used, 1120.0);
        assert_eq!(bars[0].leftover, 20.0);
        assert!(!bars[0].keep);
        assert_eq!(bars[2].leftover, 220.0);
        assert!(bars[2].keep);
    }

    #[test]
    fn a_short_piece_fills_the_tightest_open_bar_preserving_the_longer_remnant() {
        let s = Settings { length: 1210.0, remnant: 200.0, ..Settings::default() };
        let parts =
            [part("DEMO-A", 800.0, 1), part("DEMO-B", 700.0, 1), part("DEMO-C", 250.0, 1), part("DEMO-D", 40.0, 1)];
        let bars = nest(&parts, &s).unwrap();
        assert_eq!(bars.len(), 2);
        // 40 plus the gap fits either bar, but fills the second exactly.
        assert_eq!(bars[1].pieces[2].part, 3);
        assert_eq!(bars[1].leftover, 0.0);
        assert!(bars[0].keep);
    }

    #[test]
    fn common_cuts_require_two_square_ends_and_the_option() {
        let mut s = Settings { length: 1210.0, remnant: 0.0, ..Settings::default() };
        let mut parts = [part("DEMO-A", 500.0, 1), part("DEMO-B", 500.0, 1)];
        assert_eq!(nest(&parts, &s).unwrap().len(), 2);
        s.common = true;
        let bars = nest(&parts, &s).unwrap();
        assert_eq!(bars.len(), 1);
        assert!(!bars[0].pieces[0].shared);
        assert!(bars[0].pieces[1].shared);
        assert_eq!(bars[0].pieces[0].end, bars[0].pieces[1].start);
        assert_eq!(bars[0].leftover, 0.0);
        assert!(!bars[0].keep);

        let mitre = EndCut { top: 30.0, ..EndCut::default() };
        parts[0].set_end(true, mitre.clone()).unwrap();
        assert_eq!(nest(&parts, &s).unwrap().len(), 2);
        parts[0].set_end(true, EndCut::default()).unwrap();
        parts[1].set_end(false, mitre).unwrap();
        assert_eq!(nest(&parts, &s).unwrap().len(), 2);
    }

    #[test]
    fn bevels_reserve_space_at_both_ends_and_between_pieces() {
        let mut p = part("DEMO-A", 100.0, 2);
        p.set_ends(std::array::from_fn(|_| EndCut { bevel: 45.0, ..EndCut::default() })).unwrap();
        let s = Settings { length: 427.0, common: true, ..Settings::default() };
        let bars = nest(&[p], &s).unwrap();
        assert_eq!(bars.len(), 1);
        assert_eq!(bars[0].pieces[0].start, 13.0);
        assert_eq!(bars[0].pieces[1].start, 124.0);
        assert!(!bars[0].pieces[1].shared);
        assert_eq!(bars[0].leftover, 0.0);
    }

    #[test]
    fn refuse_the_whole_order_for_impossible_stock_bad_geometry_or_excess_quantity() {
        let s = Settings::default();
        let base = part("DEMO-A", 100.0, 1);
        for bad in [
            Settings { gap: -1.0, ..s.clone() },
            Settings { length: 210.0, ..s.clone() },
            Settings { lengths: vec![f64::NAN], ..s.clone() },
            Settings { trim: f64::INFINITY, ..s.clone() },
        ] {
            assert!(nest(std::slice::from_ref(&base), &bad).is_err());
        }
        assert!(nest(&[base.clone(), part("DEMO-B", 5791.0, 1)], &s).unwrap_err().contains("DEMO-B"));
        assert!(nest(&[part("DEMO-C", 100.0, u32::MAX)], &s).is_err());
        assert!(nest(&[part("DEMO-D", 100.0, 0)], &s).is_err());
        let mut bad = base;
        bad.section.wall = 25.0;
        assert!(nest(&[bad], &s).is_err());
    }
}
