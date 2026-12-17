//! TU210. Allocate whole bars from compatible lots and return a complete
//! order. Availability is local to this planning attempt.
use super::{Bar, EPS, Inventory, Lot, Need, OpenBars, Settings, TubePart, place, profile, tube};
use crate::engine::material;
use std::collections::{BTreeMap, BTreeSet};

struct Pool<'a> {
    lots: &'a [&'a Lot],
    free: [BTreeMap<(u64, usize), u32>; 2],
}

impl<'a> Pool<'a> {
    fn new(lots: &'a [&'a Lot]) -> Self {
        let mut pool = Self { lots, free: Default::default() };
        for (i, l) in lots.iter().enumerate() {
            pool.free[usize::from(!l.remnant)].insert((l.length.to_bits(), i), l.qty);
        }
        pool
    }

    /// Try drops first or mix by size. Equal lengths prefer a drop.
    fn take(&mut self, need: f64, long: bool, drops: bool) -> Option<(f64, Option<String>)> {
        let from = ((need - EPS).max(0.).to_bits(), 0);
        let key = |k: usize| {
            let mut fits = self.free[k].range(from..);
            if long { fits.next_back() } else { fits.next() }.map(|(&key, _)| key)
        };
        let (kind, key) = match (key(0), key(1)) {
            (None, None) => return None,
            (Some(a), None) => (0, a),
            (None, Some(b)) => (1, b),
            (Some(a), Some(b)) => {
                if drops || if long { a.0 >= b.0 } else { a.0 <= b.0 } {
                    (0, a)
                } else {
                    (1, b)
                }
            }
        };
        let qty = self.free[kind].get_mut(&key)?;
        *qty -= 1;
        if *qty == 0 {
            self.free[kind].remove(&key);
        }
        let lot = self.lots[key.1];
        Some((lot.length, Some(lot.reference.clone())))
    }
}

fn greedy(
    parts: &[TubePart],
    s: &Settings,
    order: &[Need],
    singles: bool,
    lots: &[&Lot],
    long: bool,
    drops: bool,
) -> Option<Vec<Bar>> {
    let mut pool = Pool::new(lots);
    let mut bars = Vec::new();
    let mut bins = OpenBars::default();
    for &need in order {
        let length = need.span + s.trim + s.tail;
        for _ in 0..if singles { 1 } else { parts[need.i].qty } {
            place(parts, s, &mut bars, &mut bins, need, || pool.take(length, long, drops)).ok()?;
        }
    }
    Some(bars)
}

// A short-first choice can strand the last piece, and longest-first can
// do the same. Try other divisions for small groups. Bound work across
// the whole job. Never report an incomplete packing as a valid nest.
struct Search<'a> {
    parts: &'a [TubePart],
    s: &'a Settings,
    lots: &'a [&'a Lot],
    remaining: Vec<u32>,
    bars: Vec<Bar>,
    budget: &'a mut usize,
}

impl Search<'_> {
    fn visit(&mut self, pieces: &[Need]) -> bool {
        let Some((&next, rest)) = pieces.split_first() else {
            return true;
        };
        if *self.budget == 0 {
            return false;
        }
        *self.budget -= 1;
        std::iter::once(next).chain(next.other()).any(|choice| self.try_piece(choice, rest))
    }

    fn try_piece(&mut self, next: Need, rest: &[Need]) -> bool {
        let mut tried = BTreeSet::new();
        for i in 0..self.bars.len() {
            let bar = &self.bars[i];
            let setup = bar.pieces.iter().find_map(|p| self.parts[p.part].weld.map(tube::Weld::key));
            if let (Some(a), Some(b)) = (setup, self.parts[next.i].weld)
                && a != b.key()
            {
                continue;
            }
            let prev = &self.parts[bar.pieces.last().unwrap().part];
            let square = prev.ends[1].is_square();
            let key = super::mitres::key(prev, true, self.s);
            let (needed, shared) = if let Some(v) = super::mitres::pair(prev, &self.parts[next.i], self.s) {
                (next.span + (if v.shared { 0. } else { self.s.gap }) - v.gain, v.shared)
            } else if let Some(v) = next.fit(&self.parts[next.i], square, self.s) {
                v
            } else {
                continue;
            };
            if bar.leftover + EPS < needed || !tried.insert((bar.leftover.to_bits(), square, setup, key)) {
                continue;
            }
            let old = bar.clone();
            if next.append(self.parts, self.s, &mut self.bars[i], shared).is_ok() && self.visit(rest) {
                return true;
            }
            self.bars[i] = old;
        }
        let mut sizes = BTreeSet::new();
        for (i, lot) in self.lots.iter().enumerate() {
            if self.remaining[i] == 0
                || lot.length + EPS < next.span + self.s.trim + self.s.tail
                || !sizes.insert(lot.length.to_bits())
            {
                continue;
            }
            let mut bar = Bar::blank(lot.length, Some(lot.reference.clone()), self.s);
            if next.append(self.parts, self.s, &mut bar, false).is_err() {
                continue;
            }
            self.remaining[i] -= 1;
            self.bars.push(bar);
            if self.visit(rest) {
                return true;
            }
            self.bars.pop();
            self.remaining[i] += 1;
        }
        false
    }
}

fn group(
    parts: &[TubePart],
    s: &Settings,
    order: &[Need],
    mut lots: Vec<&Lot>,
    budget: &mut usize,
) -> Result<Vec<Bar>, String> {
    let first = &parts[order[0].i];
    let detail = || {
        format!(
            "{} ({} · {})",
            first.name,
            first.section.label(),
            material::name_or(first.material, &first.material_name)
        )
    };
    let longest = lots.iter().map(|v| v.length).fold(0., f64::max);
    let needed = order[0].span + s.trim + s.tail;
    if longest + EPS < needed {
        return Err(format!(
            "{} needs at least {} mm of matching bar including reserves. Longest on hand is {} mm. Check material, section and radii or receive more stock.",
            detail(),
            tube::fmt(needed),
            tube::fmt(longest)
        ));
    }
    let full: BTreeSet<_> = lots.iter().filter(|l| !l.remnant).map(|l| l.reference.as_str()).collect();
    let score = |bars: &Vec<Bar>| {
        let mut raw = 0.;
        let mut total = 0.;
        for b in bars {
            if full.contains(b.stock_ref.as_deref().unwrap()) {
                raw += b.length;
            }
            total += b.length;
        }
        let occupied = if s.mitres.enabled() { bars.iter().map(|b| b.length - b.leftover).sum::<f64>() } else { 0. };
        (raw.to_bits(), total.to_bits(), bars.len(), occupied.to_bits())
    };
    let mixed = !full.is_empty() && full.len() != lots.len();
    let sizes = lots.iter().any(|l| l.length != longest);
    // A shorter piece needing its own start can use the front of a
    // bar and still share its other end. Keep descending span on ties.
    let rank = |need: &Need| {
        let ends = &parts[need.i].ends;
        (!ends[1].is_square(), ends[0].can_share_start())
    };
    let mut alternate = Vec::new();
    if (s.common || s.gap <= EPS) && !order.is_sorted_by_key(rank) {
        alternate = order.to_vec();
        alternate.sort_by_key(rank);
    }
    let matched = super::mitres::sequence(parts, order, s);
    let original = if matched.is_empty() && s.mitres != super::Mitres::Fit {
        None
    } else {
        let mut plain_budget = *budget;
        group(parts, &super::mitres::plain(s), order, lots.clone(), &mut plain_budget).ok().and_then(|mut bars| {
            super::mitres::compact(parts, s, &mut bars).ok()?;
            Some(bars)
        })
    };
    let best = [(order, false), (alternate.as_slice(), false), (matched.as_slice(), true)]
        .into_iter()
        .filter(|(sequence, _)| !sequence.is_empty())
        .flat_map(|(sequence, singles)| {
            [(false, true), (true, true), (false, false), (true, false)]
                .into_iter()
                .filter(|&(long, drops)| (!long || sizes) && (drops || mixed))
                .map(move |(long, drops)| (sequence, singles, long, drops))
        })
        .filter_map(|(sequence, singles, long, drops)| greedy(parts, s, sequence, singles, &lots, long, drops))
        .chain(original)
        .min_by_key(score);
    if let Some(bars) = best {
        return Ok(bars);
    }
    let qty = order.iter().map(|n| parts[n.i].qty).sum::<u32>();
    if qty <= 24 && lots.len() <= 24 && *budget > 0 {
        lots.sort_by_key(|l| (!l.remnant, l.length.to_bits()));
        let pieces: Vec<_> = order.iter().flat_map(|&n| std::iter::repeat_n(n, parts[n.i].qty as usize)).collect();
        let mut search =
            Search { parts, s, lots: &lots, remaining: lots.iter().map(|l| l.qty).collect(), bars: vec![], budget };
        if search.visit(&pieces) || (!matched.is_empty() && search.visit(&matched)) {
            return Ok(search.bars);
        }
    }
    let count = lots.iter().map(|l| u64::from(l.qty)).sum::<u64>();
    Err(format!(
        "No complete layout found for {qty} pieces of {} on {count} matching bars. Check quantities and reserves, split the order or receive more stock. Nothing was taken.",
        detail()
    ))
}

pub(super) fn nest(parts: &[TubePart], s: &Settings, stock: &Inventory, order: &[Need]) -> Result<Vec<Bar>, String> {
    let mut groups = BTreeMap::new();
    let mut by_profile = Vec::<(Vec<Need>, Vec<&Lot>)>::new();
    // Preserve the order in which each profile first needs a bar.
    for &need in order {
        let part = &parts[need.i];
        if !material::exists(part.material) {
            return Err(format!("Choose a known material for {} before nesting against stock.", part.name));
        }
        let ix = *groups.entry(profile(part)).or_insert_with(|| {
            by_profile.push(Default::default());
            by_profile.len() - 1
        });
        by_profile[ix].0.push(need);
    }
    for lot in &stock.lots {
        if let Some(&i) = groups.get(&lot.profile()) {
            by_profile[i].1.push(lot);
        }
    }
    let mut budget = 80_000;
    let mut out = Vec::new();
    for (items, lots) in by_profile {
        out.extend(group(parts, s, &items, lots, &mut budget)?);
    }
    Ok(out)
}
