//! Bar nesting (TUB-10). A layout is derived from the ordered tube parts and
//! the available stock lengths. Planning never changes stock or the parts.

use super::tube::{self, Section, TubePart};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// TU26. All lengths in mm. The stock sizes are available in any quantity.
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
}

impl Default for Settings {
    fn default() -> Self {
        Self { length: 6000.0, lengths: Vec::new(), trim: 10.0, tail: 200.0, gap: 5.0, remnant: 500.0, common: false }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bar {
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
    /// Long points on the outside of the tube, measured from the stock front.
    pub start: f64,
    pub end: f64,
    /// This piece's left end is the previous piece's right cut.
    pub shared: bool,
}

const MAX_PIECES: u32 = 100_000;
const EPS: f64 = 1e-8;

impl Settings {
    fn stock_lengths(&self) -> Result<Vec<f64>, String> {
        for (value, field) in [(self.trim, "Front trim"), (self.tail, "Tail reserve"), (self.gap, "Part gap"), (self.remnant, "Minimum remnant")] {
            if !value.is_finite() || value < 0.0 {
                return Err(format!("{field} must be a finite length of 0 mm or more."));
            }
        }
        let mut lengths = self.lengths.clone();
        lengths.push(self.length);
        for &length in &lengths {
            if !length.is_finite() || length <= 0.0 {
                return Err("Give a positive, finite length for every stock bar.".into());
            }
            if length <= self.trim + self.tail {
                return Err(format!("No usable length on a {} mm bar. Reduce the front trim or tail reserve, or use longer stock.", tube::fmt(length)));
            }
        }
        lengths.sort_by(f64::total_cmp);
        lengths.dedup();
        Ok(lengths)
    }
}

// TU26. A resolved grade follows its current name across a rename. Unknown
// grades still need the saved name to distinguish matching file numbers. Compare the effective radius even when implicit.
type Profile<'a> = (usize, &'a str, &'static str, [u64; 4]);

fn profile(p: &TubePart) -> Profile<'_> {
    let s = &p.section;
    let fallback = if super::material::exists(p.material) { "" } else { &p.material_name };
    (p.material, fallback, s.shape.key(), [s.width, s.height, s.wall, s.corner_radius().abs()].map(f64::to_bits))
}

/// TU27. The nominal length reaches each end's long point on the outside
/// (TU19). On a bevel the inside can project past it (TU20). Reserve extra
/// length using the steepest combined inclination, an estimate.
pub fn allowance(part: &TubePart, right: bool) -> f64 {
    let e = part.ends[usize::from(right)];
    if e.bevel == 0.0 {
        return 0.0;
    }
    let mitre = e.top.to_radians().tan().hypot(e.side.to_radians().tan()).atan();
    part.section.wall * (mitre + e.bevel.to_radians()).tan()
}

/// Rebuild just the section and ends through the editor's checks. The
/// program writer checks features separately in their requested order.
pub(super) fn check_part(part: &TubePart) -> Result<TubePart, String> {
    let s = &part.section;
    let section = Section::new(s.shape, s.width, Some(s.height), s.wall, s.corner)?;
    if section != *s {
        return Err("Check the height of this section. A round or square tube needs equal outside dimensions.".into());
    }
    let mut checked = TubePart::new(&part.name, part.material, &part.material_name, section, part.length, part.qty)?;
    checked.set_ends(part.ends)?;
    Ok(checked)
}

// Index the open bars by free length, then opening order. Nonnegative finite
// lengths sort in the same order as their bits. Keep the ones ending square
// separate, as a square starting edge may fit them without a gap.
type OpenBars = [BTreeSet<(u64, usize)>; 2];

/// TU26–TU28. Best fit decreasing, then take the shortest offered stock
/// covering each bar. Return the whole order or explain why it won't fit.
pub fn nest(parts: &[TubePart], settings: &Settings) -> Result<Vec<Bar>, String> {
    let lengths = settings.stock_lengths()?;
    let longest = *lengths.last().unwrap();
    let usable = longest - settings.tail - settings.trim;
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
        if !span.is_finite() || span > usable + EPS {
            return Err(format!(
                "{} needs {} mm including bevel allowances. The longest bar has {} mm usable. Choose longer stock or reduce the trim or tail reserve.",
                p.name, tube::fmt(span), tube::fmt(usable)
            ));
        }
        order.push((i, span, left, right));
    }
    if order.is_empty() {
        return Err("Add a tube part with a positive quantity before nesting bars.".into());
    }
    // Stable sort keeps job order for equal lengths.
    order.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut bars: Vec<Bar> = Vec::new();
    let mut open = BTreeMap::<Profile, OpenBars>::new();
    for (i, span, left, right) in order {
        let p = &parts[i];
        let bins = open.entry(profile(p)).or_default();
        for _ in 0..p.qty {
            let best = bins.iter().enumerate().filter_map(|(square, bin)| {
                let shared = settings.common && square == 1 && p.ends[0].is_square();
                let needed = span + if shared { 0.0 } else { settings.gap };
                let min = (needed - EPS).max(0.0).to_bits();
                let &(free, index) = bin.range((min, 0)..).next()?;
                Some((f64::from_bits(free) - needed, index, square, shared))
            }).min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

            let (index, start, shared) = if let Some((_, index, square, shared)) = best {
                let bar = &bars[index];
                bins[square].remove(&(bar.leftover.to_bits(), index));
                let prev = bar.pieces.last().unwrap();
                let gap = if shared { 0.0 } else { settings.gap };
                (index, prev.end + allowance(&parts[prev.part], true) + gap + left, shared)
            } else {
                bars.push(Bar { length: longest, pieces: vec![], leftover: usable, keep: false, used: 0.0 });
                (bars.len() - 1, settings.trim + left, false)
            };
            let bar = &mut bars[index];
            let end = start + p.length;
            let free = longest - settings.tail - (end + right);
            if end <= start || free < -EPS || !end.is_finite() {
                return Err(format!("Check the stock and part dimensions. Cannot place {} within the usable bar length.", p.name));
            }
            bar.pieces.push(Piece { part: i, start, end, shared });
            bar.used += p.length;
            bar.leftover = free.max(0.0);
            bins[usize::from(p.ends[1].is_square())].insert((bar.leftover.to_bits(), index));
        }
    }
    for bar in &mut bars {
        let last = bar.pieces.last().unwrap();
        let required = last.end + allowance(&parts[last.part], true) + settings.tail;
        let shortest = lengths.partition_point(|&l| l + EPS < required);
        bar.length = lengths.get(shortest).copied().unwrap_or(longest);
        bar.leftover = (bar.length - required).max(0.0);
        bar.keep = bar.leftover > EPS && bar.leftover + EPS >= settings.remnant;
    }
    Ok(bars)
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
        let s = Settings { length: 900.0, lengths: vec![1200.0, 900.0, 500.0], tail: 45.0, remnant: 220.0, ..Settings::default() };
        let parts = [
            part("DEMO-S", 320.0, 2), part("DEMO-L", 800.0, 1), part("DEMO-M", 670.0, 1), part("DEMO-N", 225.0, 1),
        ];
        let bars = nest(&parts, &s).unwrap();
        assert_eq!(nest(&parts, &s).unwrap(), bars);
        assert_eq!(bars.len(), 3);
        assert_eq!(bars.iter().map(|b| b.length).collect::<Vec<_>>(), [1200.0, 1200.0, 500.0]);
        assert_eq!(bars[0].pieces, [
            Piece { part: 1, start: 10.0, end: 810.0, shared: false },
            Piece { part: 0, start: 815.0, end: 1135.0, shared: false },
        ]);
        assert_eq!(bars[0].used, 1120.0);
        assert_eq!(bars[0].leftover, 20.0);
        assert!(!bars[0].keep);
        assert_eq!(bars[2].leftover, 220.0);
        assert!(bars[2].keep);
    }

    #[test]
    fn a_short_piece_fills_the_tightest_open_bar_preserving_the_longer_remnant() {
        let s = Settings { length: 1210.0, remnant: 200.0, ..Settings::default() };
        let parts = [part("DEMO-A", 800.0, 1), part("DEMO-B", 700.0, 1), part("DEMO-C", 250.0, 1), part("DEMO-D", 40.0, 1)];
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
        parts[0].set_end(true, mitre).unwrap();
        assert_eq!(nest(&parts, &s).unwrap().len(), 2);
        parts[0].set_end(true, EndCut::default()).unwrap();
        parts[1].set_end(false, mitre).unwrap();
        assert_eq!(nest(&parts, &s).unwrap().len(), 2);
    }

    #[test]
    fn bevels_reserve_space_at_both_ends_and_between_pieces() {
        let mut p = part("DEMO-A", 100.0, 2);
        p.set_ends([EndCut { bevel: 45.0, ..EndCut::default() }; 2]).unwrap();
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
