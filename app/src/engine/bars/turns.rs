//! TU772–775. Compete against the unturned order. Internally each
//! eligible drawing gets one additional index, never another quantity.
use super::{Bar, EPS, Need, Piece, Settings, TubePart, layout};
use std::collections::{BTreeMap, BTreeSet};

impl Need {
    pub(super) fn other(self) -> Option<Self> {
        Some(Self { i: self.alternate?, alternate: Some(self.i), left: self.right, right: self.left, ..self })
    }
}

fn candidate(p: &TubePart) -> Result<TubePart, String> {
    if p.section.reversed() != p.section {
        return Err(
            "Reversing this angle swaps its leg sizes. Reverse the design first and choose the matching stock.".into(),
        );
    }
    p.reversed()
}

/// Report why a particular design has to stay the way it was drawn.
/// A restriction on one part must not prevent use of other designs.
pub fn restriction(p: &TubePart) -> Option<String> {
    candidate(p).err()
}

#[derive(Clone, Copy)]
struct Cost {
    full: f64,
    total: f64,
    bars: usize,
    occupied: f64,
    starts: usize,
    reversed: usize,
}
impl Cost {
    fn of(layout: &[Bar], full: &BTreeSet<&str>) -> Self {
        let mut n = Self { full: 0., total: 0., bars: layout.len(), occupied: 0., starts: 0, reversed: 0 };
        for b in layout {
            n.total += b.length;
            if b.stock_ref.as_deref().is_some_and(|name| full.contains(name)) {
                n.full += b.length;
            }
            n.occupied += b.length - b.leftover;
            for p in &b.pieces {
                n.starts += usize::from(!p.shared);
                n.reversed += usize::from(p.reversed);
            }
        }
        n
    }
    fn improves(self, old: Self) -> bool {
        let cmp = |a: f64, b: f64| if (a - b).abs() <= EPS { std::cmp::Ordering::Equal } else { a.total_cmp(&b) };
        cmp(self.full, old.full)
            .then(cmp(self.total, old.total))
            .then(self.bars.cmp(&old.bars))
            .then(cmp(self.occupied, old.occupied))
            .then(self.starts.cmp(&old.starts))
            .then(self.reversed.cmp(&old.reversed))
            .is_lt()
    }
}

pub(super) fn nest(
    parts: &[TubePart],
    settings: &Settings,
    lengths: &[f64],
    mut order: Vec<Need>,
) -> Result<Vec<Bar>, String> {
    let full: BTreeSet<_> = settings
        .inventory
        .iter()
        .flat_map(|stock| stock.lots.iter())
        .filter(|lot| !lot.remnant)
        .map(|lot| lot.reference.as_str())
        .collect();
    // TU855. Keep the entire equal-slope layout in contention.
    // A better match here can leave the wrong drop for the next part.
    // Try each original order again with the same reversal options.
    let gap =
        (settings.mitres == super::Mitres::Fit).then(|| Settings { mitres: super::Mitres::Gap, ..settings.clone() });
    let exact = |parts: &[TubePart], order: &[Need]| {
        let mut bars = layout(parts, gap.as_ref()?, lengths, order).ok()?;
        super::mitres::compact(parts, settings, &mut bars).ok()?;
        if let Some(&longest) = lengths.last() {
            super::shorten(parts, settings, lengths, longest, &mut bars);
        }
        Some(bars)
    };
    let mut best = layout(parts, settings, lengths, &order);
    let mut second = exact(parts, &order);
    if let Some(bars) = &second
        && best.as_ref().ok().is_none_or(|b| Cost::of(bars, &full).improves(Cost::of(b, &full)))
    {
        second = std::mem::replace(&mut best, Ok(second.take().unwrap())).ok();
    }
    if !settings.reverse {
        return best;
    }
    let mut back = Vec::new();
    let mut ids = Vec::new();
    for n in &mut order {
        if let Ok(part) = candidate(&parts[n.i]) {
            n.alternate = Some(parts.len() + back.len());
            back.push(part);
            ids.push(n.i);
        }
    }
    if back.is_empty() {
        return best;
    }
    let mut lookup = BTreeMap::new();
    for n in &order {
        lookup.insert(n.i, *n);
        if let Some(i) = n.alternate {
            lookup.insert(i, *n);
        }
    }
    let mut expanded = parts.to_vec();
    expanded.append(&mut back);
    let mut cost = best.as_ref().ok().map(|b| Cost::of(b, &full));
    // Retain the existing bar order as a candidate and try both starts.
    // A repeated part with just one mitre may need this end facing in.
    let original = best.as_ref().ok().cloned();
    let mut try_order = |mut option: Vec<Bar>| {
        for bar in &mut option {
            if let Some(improved) = refine(&expanded, settings, &lookup, bar) {
                *bar = improved;
            }
        }
        if let Some(&longest) = lengths.last() {
            super::shorten(&expanded, settings, lengths, longest, &mut option);
        }
        for piece in option.iter_mut().flat_map(|b| &mut b.pieces) {
            if piece.part >= parts.len() {
                piece.part = ids[piece.part - parts.len()];
                piece.reversed = true;
            }
        }
        let next = Cost::of(&option, &full);
        if cost.is_none_or(|c| next.improves(c)) {
            best = Ok(option);
            cost = Some(next);
        }
    };
    for plain in original.into_iter().chain(second) {
        try_order(plain);
    }
    if let Ok(bars) = layout(&expanded, settings, lengths, &order) {
        try_order(bars);
    }
    if let Some(bars) = exact(&expanded, &order) {
        try_order(bars);
    }
    for n in &mut order {
        if let Some(back) = n.other() {
            *n = back;
        }
    }
    if let Ok(bars) = layout(&expanded, settings, lengths, &order) {
        try_order(bars);
    }
    if let Some(bars) = exact(&expanded, &order) {
        try_order(bars);
    }
    best
}

// TU777. For a fixed order and weld, only the last end can affect the
// next joint. Keep the best prefix finishing each way. Prefer fewer
// separate starts and then fewer turned pieces at the same length.
#[derive(Clone, Copy)]
struct Path {
    need: Need,
    advance: f64,
    starts: usize,
    turns: usize,
    previous: usize,
    shared: bool,
}
impl Path {
    fn better(self, old: Self) -> bool {
        if (self.advance - old.advance).abs() > EPS {
            self.advance < old.advance
        } else {
            (self.starts, self.turns) < (old.starts, old.turns)
        }
    }
    fn add(mut self, parts: &[TubePart], s: &Settings, need: Need, previous: usize, reversed: bool) -> Option<Self> {
        let (a, b) = (&parts[self.need.i], &parts[need.i]);
        let (needed, shared) = if let Some(joint) = super::mitres::pair(a, b, s) {
            (need.span + (if joint.shared { 0. } else { s.gap }) - joint.gain, joint.shared)
        } else {
            need.fit(b, a.ends[1].is_square(), s)?
        };
        self.need = need;
        self.advance += needed;
        self.starts += usize::from(!shared);
        self.turns += usize::from(reversed);
        self.previous = previous;
        self.shared = shared;
        Some(self)
    }
}
fn refine(parts: &[TubePart], s: &Settings, lookup: &BTreeMap<usize, Need>, bar: &Bar) -> Option<Bar> {
    let station = bar.pieces.iter().find_map(|q| parts[q.part].weld.map(super::tube::Weld::key));
    let mut path: Vec<[Option<Path>; 2]> = Vec::with_capacity(bar.pieces.len());
    for q in &bar.pieces {
        let forward = lookup[&q.part];
        let mut row = [None; 2];
        for (j, candidate) in [Some(forward), forward.other()].into_iter().enumerate() {
            let Some(need) = candidate else { continue };
            if parts[need.i].weld.is_some_and(|w| Some(w.key()) != station) {
                continue;
            }
            let Some(last) = path.last() else {
                row[j] = Some(Path { need, advance: need.span, starts: 1, turns: j, previous: 0, shared: false });
                continue;
            };
            for (i, prefix) in last.iter().enumerate() {
                if let Some(next) = prefix.and_then(|v| v.add(parts, s, need, i, j == 1))
                    && row[j].is_none_or(|old| next.better(old))
                {
                    row[j] = Some(next);
                }
            }
        }
        path.push(row);
    }
    let [a, b] = *path.last()?;
    let mut state = usize::from(b.is_some_and(|q| a.is_none_or(|old| q.better(old))));
    // Trace back in the same buffer. Rebuild from the actual dimensions
    // to avoid putting a gap, allowance or gain onto the wrong piece.
    for row in path.iter_mut().rev() {
        let keep = row[state]?;
        state = keep.previous;
        row[0] = Some(keep);
    }
    let mut improved = Bar::blank(bar.length, bar.stock_ref.clone(), s);
    for row in path {
        let p = row[0]?;
        p.need.append(parts, s, &mut improved, p.shared).ok()?;
    }
    (improved.leftover + EPS >= bar.leftover).then_some(improved)
}

/// Resolve each referenced drawing once for the bar review, post and
/// printed list. Recheck the chosen orientations before using a saved job.
pub(in crate::engine) struct Drawings<'a> {
    source: &'a [TubePart],
    turned: BTreeMap<usize, TubePart>,
}
impl<'a> Drawings<'a> {
    pub fn new<'b>(source: &'a [TubePart], pieces: impl IntoIterator<Item = &'b Piece>) -> Result<Self, String> {
        let mut turned = BTreeMap::new();
        for q in pieces {
            let p = source.get(q.part).ok_or("A part is missing from the bar. Nest the order again.")?;
            if q.reversed
                && let std::collections::btree_map::Entry::Vacant(e) = turned.entry(q.part)
            {
                e.insert(
                    candidate(p).map_err(|why| format!("Cannot reverse {}. {why} Nest the order again.", p.name))?,
                );
            }
        }
        Ok(Self { source, turned })
    }
    pub fn get(&self, q: &Piece) -> &TubePart {
        if q.reversed { &self.turned[&q.part] } else { &self.source[q.part] }
    }
}

#[cfg(test)]
mod tests;
