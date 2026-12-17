//! TU209–213. Stock kept in the Library alongside the material list.
//! Planning reads a snapshot. A receipt, count or record of use is one
//! signed Library change, independent of saving or undoing a job.
use super::{
    bars::{Inventory, Lot, Usage},
    tube::TubePart,
    tubeplan::Plan,
};
use crate::{
    library::{self, Library},
    shared::{self, Saved},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const LAYOUT: u32 = 1;
const FORMAT: &str = "nestpro-bar-stock";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Book {
    format: String,
    version: u32,
    pub stock: Inventory,
    pub history: Vec<Record>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub saved: Saved,
    pub revision: String,
    pub change: Change,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum Change {
    Receive { lot: Lot },
    Count { reference: String, old: u32, qty: u32 },
    Use { job: String, from_revision: String, usage: Usage },
}

impl Record {
    pub fn summary(&self) -> String {
        match &self.change {
            Change::Receive { lot } => format!("Received {} × {}.", lot.qty, lot.reference),
            Change::Count { reference, old, qty } => format!("{reference} changed from {old} to {qty}."),
            Change::Use { job, usage, .. } => format!(
                "{job} used {} bars. Returned {} measured drops.",
                usage.taken.values().map(|v| u64::from(*v)).sum::<u64>(),
                usage.returned.len()
            ),
        }
    }
}

impl Book {
    pub fn file(dir: &Path) -> PathBuf {
        dir.join(crate::stock::FOLDER).join("bars.json")
    }

    pub fn load(dir: &Path) -> Result<Self, String> {
        library::usable(dir)?;
        let path = Self::file(dir);
        let bytes = match fs::read(&path) {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    format: FORMAT.into(),
                    version: LAYOUT,
                    stock: Inventory { revision: "empty".into(), lots: vec![] },
                    history: vec![],
                });
            }
            Err(e) => return Err(format!("Cannot read the Library bar stock at {} ({e}).", path.display())),
        };
        let book: Self = serde_json::from_slice(&bytes)
            .map_err(|e| format!("Cannot read the Library bar stock at {} ({e}).", path.display()))?;
        if book.format != FORMAT || book.version != LAYOUT {
            return Err("This bar stock file uses a different format. Check the Library and program version.".into());
        }
        book.stock.validate()?;
        if book.history.last().is_none_or(|item| item.revision != book.stock.revision) {
            return Err("The bar stock and its history disagree. Check the Library backup before using bars.".into());
        }
        Ok(book)
    }

    fn change(lib: &Library, apply: impl FnOnce(&mut Book) -> Result<Change, String>) -> Result<Self, String> {
        library::usable(&lib.dir)?;
        let lock = lib.lock()?;
        let path = Self::file(&lib.dir);
        shared::may_write_over(&path, &lib.versions(), "The bar stock")?;
        let mut book = Self::load(&lib.dir)?;
        let change = apply(&mut book)?;
        book.stock.validate()?;
        book.stock.revision = crate::bystar::new_guid();
        book.history.push(Record { saved: lib.saved(), revision: book.stock.revision.clone(), change });
        let text = shared::stamped(&book, &lib.version)?;
        shared::write_file(&path, text.as_bytes(), Some(&lock))?;
        Ok(book)
    }

    pub fn receive(lib: &Library, lot: Lot) -> Result<Self, String> {
        Self::change(lib, |book| {
            book.stock.add(lot.clone())?;
            crate::materials::not_deleted(&lib.dir, lot.grade(), "bar stock")?;
            Ok(Change::Receive { lot })
        })
    }

    pub fn count(lib: &Library, revision: &str, reference: &str, qty: u32) -> Result<Self, String> {
        Self::change(lib, |book| {
            if revision != book.stock.revision {
                return Err("The bar counts changed. Refresh with tube-stock and check the quantity again.".into());
            }
            let item = book
                .stock
                .lots
                .iter()
                .find(|l| l.reference == reference.trim())
                .ok_or("Unknown bar reference. Refresh the bar stock.")?;
            let old = item.qty;
            if old == qty {
                return Err(format!("{} already has {qty} bars on hand.", item.reference));
            }
            let reference = item.reference.clone();
            book.stock.count(&reference, qty)?;
            Ok(Change::Count { reference, old, qty })
        })
    }

    pub fn issue(
        lib: &Library,
        job: &str,
        parts: &[TubePart],
        plan: &Plan,
        returns: &[(usize, f64)],
    ) -> Result<Self, String> {
        Self::change(lib, |book| {
            let from_revision = plan
                .settings
                .inventory
                .as_ref()
                .ok_or("Choose Library stock and nest bars before recording use.")?
                .revision
                .clone();
            if let Some(name) = book.history.iter().rev().find_map(|r| match &r.change {
                Change::Use { from_revision: key, job, .. } if key == &from_revision => Some(job),
                _ => None,
            }) {
                return Err(format!(
                    "Bar stock from this count was already used on {name}. Check the stock history before nesting any further order."
                ));
            }
            let (stock, usage) = book.stock.issue(parts, plan, returns, book.history.len() + 1)?;
            book.stock = stock;
            Ok(Change::Use { job: job.to_string(), from_revision, usage })
        })
    }
}
