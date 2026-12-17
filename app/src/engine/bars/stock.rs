//! TU209, TU211–213. Counted bar stock. The same snapshot drives the
//! on-screen nest, saved plan check and explicit issue of material.
use super::{Bar, EPS, Profile, Section, Settings, TubePart, profile, stock_key};
use crate::engine::{material, tube, tubeplan::Plan};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lot {
    pub reference: String,
    pub section: Section,
    /// File id and name at receipt, also used in a saved plan.
    pub material: usize,
    pub material_name: String,
    pub length: f64,
    pub qty: u32,
    pub remnant: bool,
}

impl Lot {
    pub fn receive(part: &TubePart, reference: &str, length: f64, qty: u32, remnant: bool) -> Result<Self, String> {
        Self::for_section(&part.section, part.material, reference, length, qty, remnant)
    }

    /// TU928. Receipt from a saved size and receipt from a drawing
    /// use the same bar specification and count checks.
    pub(in crate::engine) fn for_section(
        section: &Section,
        grade: usize,
        reference: &str,
        length: f64,
        qty: u32,
        remnant: bool,
    ) -> Result<Self, String> {
        if !material::exists(grade) {
            return Err("Choose a part with a known material before receiving bars.".into());
        }
        let lot = Self {
            reference: reference.trim().into(),
            section: section.clone(),
            material: material::file_id(grade),
            material_name: material::stored_name(grade, ""),
            length,
            qty,
            remnant,
        };
        lot.validate()?;
        Ok(lot)
    }
    pub fn grade(&self) -> usize {
        material::read_material(self.material, &self.material_name)
    }
    pub(super) fn profile(&self) -> Profile<'_> {
        stock_key(self.grade(), &self.material_name, &self.section)
    }
    fn validate(&self) -> Result<(), String> {
        let r = &self.reference;
        if r.trim() != r || r.is_empty() || r.chars().any(char::is_control) || r.chars().count() > 64 {
            return Err("Use a bar reference of 1 to 64 printable characters.".into());
        }
        if !self.length.is_finite() || self.length <= 0. || self.qty == 0 {
            return Err(format!("Give a positive bar length and quantity for {r}."));
        }
        if self.material_name.trim().is_empty() || self.material >= material::UNRESOLVED {
            return Err(format!("Check the material for {r}."));
        }
        let s = &self.section;
        let section = Section::with_radii(s.shape, s.width, Some(s.height), s.wall, s.corner, s.root, s.toe)?;
        if section != *s {
            return Err(format!("Check the section dimensions on {r}."));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inventory {
    /// Changes on every Library stock update, including a stocktake.
    pub revision: String,
    pub lots: Vec<Lot>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Return {
    pub bar: usize,
    pub source: String,
    pub stock_ref: String,
    pub length: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub taken: BTreeMap<String, u32>,
    pub returned: Vec<Return>,
}

impl Inventory {
    pub fn validate(&self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        if self.revision.trim().is_empty() {
            return Err("Missing the bar stock revision. Reload the Library stock.".into());
        }
        for item in &self.lots {
            item.validate()?;
            if !seen.insert(item.reference.to_lowercase()) {
                return Err(format!(
                    "Repeated bar reference {}. Use a separate reference for each size or lot.",
                    item.reference
                ));
            }
        }
        Ok(())
    }
    pub fn add(&mut self, lot: Lot) -> Result<(), String> {
        lot.validate()?;
        if self.lots.iter().any(|l| l.reference.to_lowercase() == lot.reference.to_lowercase()) {
            return Err(format!(
                "Bar reference {} already exists. Update its count or give this lot a new reference.",
                lot.reference
            ));
        }
        self.lots.push(lot);
        Ok(())
    }
    pub fn count(&mut self, reference: &str, qty: u32) -> Result<(), String> {
        let i = self
            .lots
            .iter()
            .position(|l| l.reference == reference.trim())
            .ok_or_else(|| format!("Unknown bar reference {reference}. Refresh the bar stock."))?;
        if qty == 0 {
            self.lots.remove(i);
        } else {
            self.lots[i].qty = qty;
        }
        Ok(())
    }
    /// An order never carries the stock or usage log for other profiles.
    pub fn for_order(&self, parts: &[TubePart]) -> Self {
        let keys: BTreeSet<_> =
            parts.iter().filter(|p| p.qty > 0 && material::exists(p.material)).map(profile).collect();
        let mut lots: Vec<_> = self.lots.iter().filter(|l| keys.contains(&l.profile())).cloned().collect();
        lots.sort_by(|a, b| a.reference.cmp(&b.reference));
        Self { revision: self.revision.clone(), lots }
    }

    pub fn check_plan(&self, parts: &[TubePart], plan: &Plan) -> Result<(), String> {
        let planned =
            plan.settings.inventory.as_ref().ok_or("Nest with Library bar stock before recording any bars used.")?;
        if self.revision != planned.revision || self.for_order(parts) != *planned {
            return Err("Bar stock changed since nesting. Check past use, refresh stock and nest again before recording a new cut.".into());
        }
        plan.check(parts)
    }

    /// TU212. Return only measured drops, using one-based bar numbers.
    /// Never edit the source inventory if even the last return is invalid.
    pub fn issue(
        &self,
        parts: &[TubePart],
        plan: &Plan,
        measured: &[(usize, f64)],
        receipt: usize,
    ) -> Result<(Self, Usage), String> {
        self.check_plan(parts, plan)?;
        let mut next = self.clone();
        let mut usage = Usage { taken: BTreeMap::new(), returned: vec![] };
        let refs: BTreeMap<_, _> = self.lots.iter().enumerate().map(|(i, l)| (l.reference.as_str(), i)).collect();
        let mut taken = Vec::with_capacity(plan.bars.len());
        for b in &plan.bars {
            let r = b.stock_ref.as_deref().ok_or("A bar has no stock reference. Nest the order again.")?;
            let i = *refs.get(r).ok_or("A stock reference is missing. Nest the order again.")?;
            let row = &mut next.lots[i];
            row.qty = row
                .qty
                .checked_sub(1)
                .ok_or_else(|| format!("Not enough bars of {r}. Refresh stock and nest again."))?;
            *usage.taken.entry(r.to_string()).or_default() += 1;
            taken.push(i);
        }
        let mut names: BTreeSet<_> = self.lots.iter().map(|l| l.reference.to_lowercase()).collect();
        let mut seen = BTreeSet::new();
        for &(number, length) in measured {
            let i = number
                .checked_sub(1)
                .filter(|&i| i < plan.bars.len())
                .ok_or("Use a bar number from this layout, starting at 1.")?;
            if !seen.insert(number) {
                return Err(format!("Give just one measured return for bar {number}."));
            }
            let b = &plan.bars[i];
            let limit = b.return_limit(&plan.settings);
            if !length.is_finite() || length <= 0. || length > limit + EPS {
                return Err(format!(
                    "The measured return on bar {number} must be positive and no longer than {} mm including the tail.",
                    tube::fmt(limit)
                ));
            }
            let parent = &self.lots[taken[i]];
            let base = format!("Drop-{receipt}-{number}");
            let mut reference = base.clone();
            let mut suffix = 0;
            while !names.insert(reference.to_lowercase()) {
                suffix += 1;
                reference = format!("{base}-{suffix}");
            }
            next.lots.push(Lot { reference: reference.clone(), remnant: true, length, qty: 1, ..parent.clone() });
            usage.returned.push(Return { bar: number, source: parent.reference.clone(), stock_ref: reference, length });
        }
        next.lots.retain(|l| l.qty > 0);
        Ok((next, usage))
    }
}

impl Bar {
    /// TU212. A measured drop may include part of the tail reserve.
    pub fn return_limit(&self, settings: &Settings) -> f64 {
        (self.leftover + settings.tail).min(self.length)
    }
}
