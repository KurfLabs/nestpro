//! TU640–651. One key per signed cutting plane on this section.
//! A smaller advance is independent of using one pass instead of two.
use super::{Bar, EPS, Need, Profile, Settings, TubePart, orientation::Open, profile, tube};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mitres {
    #[default]
    Off,
    Gap,
    Fit,
    Share,
}

impl Mitres {
    pub fn enabled(self) -> bool {
        self != Self::Off
    }
    pub(super) fn off(&self) -> bool {
        *self == Self::Off
    }
}

pub(super) fn zero(x: &f64) -> bool {
    *x == 0.
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Key {
    // TU854. Order by direction for the neighbourhood search. Keep
    // the exact two angles for equality and for computing distances.
    direction: u16,
    top: u64,
    side: u64,
    radial: bool,
}

impl Key {
    fn slope(self) -> (f64, f64) {
        (f64::from_bits(self.top).to_radians().tan(), -f64::from_bits(self.side).to_radians().tan())
    }
}

#[derive(Clone, Copy, Debug)]
pub(in crate::engine) struct Plane {
    key: Key,
    custom_entry: bool,
}

pub(in crate::engine) fn plane(p: &TubePart, right: bool) -> Option<Plane> {
    let i = usize::from(right);
    let e = &p.ends[i];
    if e.bevel != 0.
        || e.coped()
        || e.stepped()
        || e.profile.is_some()
        || e.is_square()
        || p.end_readings[i].is_some()
        || p.flat_readings.is_some()
    {
        return None;
    }
    // Use the actual signed angles. Never round a near match to a shared cut.
    let code = |v: f64| {
        if v == 0. {
            0
        } else if right {
            v.to_bits()
        } else {
            (-v).to_bits()
        }
    };
    let mut key = Key { direction: 0, top: code(e.top), side: code(e.side), radial: e.radial };
    let (y, z) = key.slope();
    key.direction = (z.atan2(y).to_degrees().rem_euclid(360.) * 100.) as u16;
    Some(Plane { key, custom_entry: e.start_at_mm.is_some() || e.corner_run_mm.is_some() })
}

pub(super) fn key(p: &TubePart, right: bool, settings: &Settings) -> Option<Key> {
    if !settings.mitres.enabled() {
        return None;
    }
    plane(p, right).map(|x| x.key)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::engine) struct Joint {
    pub gain: f64,
    pub shared: bool,
}

pub(in crate::engine) fn joint(
    s: &tube::Section,
    previous: Option<Plane>,
    next: Option<Plane>,
    m: &Settings,
) -> Option<Joint> {
    let (Some(first), Some(second)) = (previous, next) else {
        return None;
    };
    if !m.mitres.enabled() {
        return None;
    }
    let (ky, kz) = first.key.slope();
    let radial = first.key.radial;
    if first.key != second.key {
        if m.mitres != Mitres::Fit || radial || second.key.radial || m.gap <= EPS {
            return None;
        }
        // TU853. Take the tightest separation anywhere in the actual
        // section, including tangencies between sampled positions.
        // The two end planes have slopes A and B in the same frame.
        let (y, z) = second.key.slope();
        let gain = tube::slope_reach(s, ky, kz) + tube::slope_reach(s, -y, -z) - tube::slope_reach(s, ky - y, kz - z);
        return (gain.is_finite() && gain > EPS).then_some(Joint { gain, shared: false });
    }
    let shared = m.mitres == Mitres::Share && !radial && !second.custom_entry;
    if !shared && m.gap <= EPS {
        return None;
    }
    let gain = if radial {
        // TU644. The controlling skin changes on the way around.
        // The minimum sum of setbacks is reached at zero projection.
        (s.width - 2. * s.wall) * ky.abs() + (s.height - 2. * s.wall) * kz.abs()
    } else {
        // TU643. The two opposite support distances can differ on
        // angle or channel. Their sum gives the complete plane range.
        tube::slope_reach(s, ky, kz) + tube::slope_reach(s, -ky, -kz)
    };
    (gain.is_finite() && gain > EPS).then_some(Joint { gain, shared })
}

pub(in crate::engine) fn pair(a: &TubePart, b: &TubePart, m: &Settings) -> Option<Joint> {
    if !m.mitres.enabled() {
        return None;
    }
    joint(&a.section, plane(a, true), plane(b, false), m)
}

impl Bar {
    pub fn gain(&self) -> f64 {
        self.pieces.iter().map(|q| q.gain).sum()
    }
    pub fn occupied(&self) -> f64 {
        self.used - self.gain()
    }
}

// TU854. A coincident slope has the maximum possible gain. If
// unavailable, compare the other directions on this stock. On large
// orders walk both ways across the angular seam, up to 64 alternatives.
pub(super) fn select<T>(
    bins: &BTreeMap<Key, Open>,
    target: Key,
    mode: Mitres,
    mut assess: impl FnMut(Plane, &Open) -> Option<(f64, T)>,
) -> Option<T> {
    let mut visit = |key, bin: &Open| assess(Plane { key, custom_entry: false }, bin);
    if let Some((_, x)) = bins.get(&target).and_then(|bin| visit(target, bin)) {
        return Some(x);
    }
    if mode != Mitres::Fit || target.radial {
        return None;
    }
    let mut best = None;
    let mut gain = 0.;
    let check = |(&key, bin): (&Key, &Open)| {
        if key != target
            && !key.radial
            && let Some((value, candidate)) = visit(key, bin)
            && value > gain + EPS
        {
            best = Some(candidate);
            gain = value;
        }
    };
    if bins.len() <= 64 {
        bins.iter().for_each(check);
    } else {
        use std::ops::Bound::{Excluded, Unbounded};
        let before = bins.range(..target).rev().chain(bins.range(target..).rev());
        let after = bins.range((Excluded(target), Unbounded)).chain(bins.range(..=target));
        before.take(32).chain(after.take(32)).for_each(check);
    }
    best
}

pub(super) fn release(bins: &mut BTreeMap<Key, Open>, key: Key, free: u64, i: usize, weld: Option<(u8, u64)>) {
    if let Some(bin) = bins.get_mut(&key) {
        bin.remove(free, i, weld);
        if bin.best(0, None).is_none() {
            bins.remove(&key);
        }
    }
}

// TU645. Keep the original best-fit order as one candidate. Also try
// following a separation with a complementary start before taking the
// next large piece. Use the existing weld index so one whole bar has
// one orientation. The placement routine rechecks every joint.
pub(super) fn sequence(parts: &[TubePart], order: &[Need], settings: &Settings) -> Vec<Need> {
    if !settings.mitres.enabled() {
        return vec![];
    }
    let mut left: BTreeMap<Profile<'_>, BTreeMap<Key, Open>> = BTreeMap::new();
    let mut pending = BTreeSet::new();
    let mut counts = vec![];
    for (i, need) in order.iter().enumerate() {
        let p = &parts[need.i];
        if let Some(k) = key(p, false, settings) {
            left.entry(profile(p)).or_default().entry(k).or_default().insert(i as u64, i, p.weld.map(tube::Weld::key));
        }
        let starter = plane(p, true).is_some() && plane(p, false).is_none();
        pending.insert((!starter, i));
        counts.push(p.qty);
    }
    if left.is_empty() {
        return vec![];
    }
    let mut out = Vec::new();
    let mut found = false;
    let mut next: Option<usize> = None;
    let mut station = None;
    while let Some(&(_, rank)) = pending.first() {
        let i = next.take().unwrap_or_else(|| {
            station = None;
            rank
        });
        let need = order[i];
        let p = &parts[need.i];
        let on = p.weld.map(tube::Weld::key);
        station = station.or(on);
        out.push(need);
        counts[i] -= 1;
        if counts[i] == 0 {
            let starter = plane(p, true).is_some() && plane(p, false).is_none();
            pending.remove(&(!starter, i));
            if let Some(k) = key(p, false, settings) {
                release(left.get_mut(&profile(p)).unwrap(), k, i as u64, i, on);
            }
        }
        if let Some(k) = key(p, true, settings)
            && let Some(bins) = left.get(&profile(p))
            && let Some(j) = select(bins, k, settings.mitres, |_, bin| {
                let (_, j, _) = bin.best(0, station)?;
                let joint = pair(p, &parts[order[j].i], settings)?;
                Some((joint.gain, j))
            })
        {
            found = true;
            next = Some(j);
        }
    }
    if found { out } else { Vec::new() }
}

// TU649. A tempting local match can strand a long piece later on.
// Keep the ordinary layout in contention. It may compact in place, but
// it must never need another bar. Reuse the existing lots by reference.
pub(super) fn plain(s: &Settings) -> Settings {
    Settings {
        length: s.length,
        trim: s.trim,
        tail: s.tail,
        gap: s.gap,
        remnant: s.remnant,
        common: s.common,
        ..Default::default()
    }
}
pub(super) fn compact(parts: &[TubePart], s: &Settings, bars: &mut [Bar]) -> Result<(), String> {
    for b in bars {
        let mut new = Bar::blank(b.length, b.stock_ref.clone(), s);
        for q in &b.pieces {
            let p = &parts[q.part];
            let left = super::allowance(p, false);
            let right = super::allowance(p, true);
            let need = Need { i: q.part, alternate: None, left, right, span: p.length + left + right };
            let shared =
                q.shared || new.pieces.last().and_then(|prev| pair(&parts[prev.part], p, s)).is_some_and(|v| v.shared);
            need.append(parts, s, &mut new, shared)?;
        }
        *b = new;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
