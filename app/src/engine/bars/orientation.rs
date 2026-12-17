//! TU342. Keep indexes for all usable bars and for each weld station.
//! Unspecified pieces can share any stock. A bar adopts the station
//! of its first constrained piece, which need not be the first cut.
use super::{BTreeSet, Piece, TubePart, tube::Weld};

type Key = (u8, u64);
type Position = Option<Key>;

#[derive(Default)]
pub(super) struct Open {
    all: BTreeSet<(u64, usize, Position)>,
    by_station: BTreeSet<(Position, u64, usize)>,
}

impl Open {
    pub(super) fn insert(&mut self, free: u64, bar: usize, at: Position) {
        self.all.insert((free, bar, at));
        self.by_station.insert((at, free, bar));
    }
    pub(super) fn remove(&mut self, free: u64, bar: usize, at: Position) {
        self.all.remove(&(free, bar, at));
        self.by_station.remove(&(at, free, bar));
    }
    pub(super) fn best(&self, min: u64, at: Position) -> Option<(u64, usize, Position)> {
        if at.is_none() {
            return self.all.range((min, 0, None)..).next().copied();
        }
        [None, at]
            .into_iter()
            .filter_map(|key| {
                let &(found, free, bar) = self.by_station.range((key, min, 0)..).next()?;
                (found == key).then_some((free, bar, key))
            })
            .min()
    }
}

/// One physical orientation. A piece's own required clearance stays
/// with the drawing and never overrides a different part's clearance.
pub(in crate::engine) fn orientation(parts: &[TubePart], pieces: &[Piece]) -> Result<Option<Weld>, String> {
    let mut assigned: Option<Weld> = None;
    for piece in pieces {
        let p = parts.get(piece.part).ok_or("A bar refers to a missing design. Nest the order again.")?;
        let weld = if piece.reversed { p.reversed_weld()? } else { p.weld };
        if let Some(w) = weld {
            if let Some(old) = assigned {
                if w.key() != old.key() {
                    return Err(format!("{} requires a different weld position. Nest the bars again.", p.name));
                }
            } else {
                w.validate(&p.section)?;
                assigned = Some(w);
            }
        }
    }
    Ok(assigned)
}

impl super::Bar {
    pub fn weld_position(&self, parts: &[TubePart]) -> Result<Option<String>, String> {
        Ok(orientation(parts, &self.pieces)?.map(Weld::label))
    }
}
