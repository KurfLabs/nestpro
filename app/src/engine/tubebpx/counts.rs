//! TL408–411. A template counter decreases per placement. Stock
//! consumption decreases per actual piece, including every repeat.
use super::{Node, Pattern, Section, TOL, element, flag};
use serde::Serialize;

pub(super) fn integer(n: &Node, key: &str) -> Result<Option<i64>, String> {
    if n.child(key).is_none() {
        return Ok(None);
    }
    element(n, key)?.text.trim().parse::<i64>().map(Some).map_err(|_| format!("Invalid {key} in {}.", n.tag))
}

#[derive(Debug, Default, Serialize)]
pub struct Accounting {
    pub ignore_counters: Option<bool>,
    pub layouts: usize,
    pub distinct_checked: usize,
    pub placements: usize,
    pub counters_checked: usize,
    pub time_checks: usize,
    pub turned: usize,
    pub reversed: usize,
    pub with_gain: usize,
    pub axial_overlaps: usize,
    pub gap_at_kerf: usize,
    pub nonzero_trim_positions: usize,
    pub nonzero_scrap_modes: usize,
}

impl Accounting {
    pub(super) fn for_order(root: &Node) -> Result<Self, String> {
        let ignore_counters = root.child("IgnoreCounters").map(|_| flag(root, "IgnoreCounters")).transpose()?;
        Ok(Self { ignore_counters, ..Default::default() })
    }
    pub(super) fn section(&mut self, s: &Section, rows: &mut [Pattern]) -> Result<(), String> {
        // TU604. Do not restart when the stock size or layout changes.
        let mut remaining = vec![0usize; s.parts.len()];
        for r in rows.iter_mut().rev() {
            self.layouts += 1;
            self.distinct_checked += usize::from(r.distinct_checked);
            let mut next = None;
            for (i, p) in r.pieces.iter_mut().enumerate().rev() {
                let part = &s.parts[p.part - 1];
                remaining[p.part - 1] += 1;
                p.remaining_placements = remaining[p.part - 1];
                let at = || format!("Section {}, layout {}, placement {}", r.section, r.pattern, i + 1);
                // Only a single instance is known to use the part-wide
                // count. An omitted policy or ignored counter is not proof.
                if self.ignore_counters == Some(false)
                    && part.instances.len() == 1
                    && let Some(n) = p.saved_remaining
                {
                    if n != p.remaining_placements as i64 {
                        return Err(format!(
                            "{}. Check Left for part {}. Expected {} placements remaining across the layouts, including this one, before applying repeats.",
                            at(),
                            p.part,
                            p.remaining_placements
                        ));
                    }
                    p.counter_checked = true;
                    r.counters_checked += 1;
                    self.counters_checked += 1;
                }
                if let (Some(a), Some(b)) = (p.recorded_time, part.recorded_time)
                    && a >= 0
                    && b >= 0
                    && part.instances.len() == 1
                    && !p.reversed
                {
                    if a != b {
                        return Err(format!(
                            "{}. The recorded time differs from part {}. Verify the part reference.",
                            at(),
                            p.part
                        ));
                    }
                    self.time_checks += 1;
                }
                self.placements += 1;
                self.turned += usize::from(p.rotation != 0.);
                self.reversed += usize::from(p.reversed);
                self.with_gain += usize::from(p.gain > 0.);
                // TU605. Compare adjacent footprints from the two
                // measured positions independently of the saved gain.
                self.axial_overlaps += usize::from(next.is_some_and(|x| p.end > x + TOL));
                next = Some(p.start);
                self.gap_at_kerf += usize::from(s.kerf > 0. && (p.gap - s.kerf).abs() <= TOL);
                self.nonzero_trim_positions += usize::from(p.trim_position_mm.is_some_and(|mm| mm != 0.));
                self.nonzero_scrap_modes += usize::from(p.scrap_mode.is_some_and(|n| n != 0));
            }
        }
        Ok(())
    }
    pub fn require(&self) -> Result<(), String> {
        if self.ignore_counters != Some(false)
            || self.layouts == 0
            || self.distinct_checked != self.layouts
            || self.placements == 0
            || self.counters_checked != self.placements
        {
            return Err(format!(
                "{} Choose a complete single-instance result with active counters and distinct part counts, or omit counters to inspect the available data.",
                self.summary()
            ));
        }
        Ok(())
    }
    pub fn summary(&self) -> String {
        format!(
            "{} of {} placement counters and {} of {} layout counts checked. {} adjacent overlaps along the stock.",
            self.counters_checked, self.placements, self.distinct_checked, self.layouts, self.axial_overlaps
        )
    }
}
