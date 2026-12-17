//! TU903–905. Named tube settings are independent Library records.
//! A catalogue change takes the Library lock, reopens the latest file,
//! then writes a new revision. It never changes the open job.
use crate::{
    library::{self, Library},
    shared::{self, Saved},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

pub trait Entry: Serialize + DeserializeOwned {
    const FILE: &'static str;
    const LABEL: &'static str;
    fn name(&self) -> &str;
    /// Local validation only. Listing entries must never follow stored file references.
    fn check(&self) -> Result<(), String>;
    /// Additional checks on the entry being saved under the Library lock.
    fn check_save(&self, _dir: &Path) -> Result<(), String> {
        self.check()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Book<T> {
    format: String,
    version: u32,
    pub revision: String,
    pub saved: Option<Saved>,
    pub entries: Vec<T>,
}

pub fn name(value: &str) -> Result<String, String> {
    let v = value.trim();
    if v.is_empty() || v.chars().any(char::is_control) {
        return Err("Give this Library entry a name on one line.".into());
    }
    Ok(v.to_owned())
}
fn key(value: &str) -> String {
    value.trim().to_lowercase()
}

impl<T: Entry> Book<T> {
    pub fn file(dir: &Path) -> PathBuf {
        dir.join(crate::stock::FOLDER).join(T::FILE)
    }

    fn format() -> String {
        format!("nestpro-{}", T::FILE.trim_end_matches(".json"))
    }
    fn checked(&self) -> Result<(), String> {
        if self.format != Self::format() || self.version != 1 {
            return Err(format!("{} uses a different format. Check the Library and program version.", T::LABEL));
        }
        if self.revision.trim().is_empty() || self.revision == "empty" || self.saved.is_none() {
            return Err(format!("{} has no saved revision. Check the Library backup.", T::LABEL));
        }
        let mut seen = BTreeSet::new();
        for entry in &self.entries {
            let n = entry.name();
            if name(n)? != n || !seen.insert(key(n)) {
                return Err(format!("{} has a duplicate or invalid name. Check the Library backup.", T::LABEL));
            }
            entry.check().map_err(|e| format!("{} · {n}. {e}", T::LABEL))?;
        }
        Ok(())
    }
    pub fn load(dir: &Path) -> Result<Self, String> {
        library::usable(dir)?;
        let path = Self::file(dir);
        let bytes = match fs::read(&path) {
            Ok(v) => v,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    format: Self::format(),
                    version: 1,
                    revision: "empty".into(),
                    saved: None,
                    entries: vec![],
                });
            }
            Err(e) => return Err(format!("Cannot open {} at {} ({e}).", T::LABEL, path.display())),
        };
        let book: Self = serde_json::from_slice(&bytes)
            .map_err(|e| format!("Cannot read {} at {} ({e}).", T::LABEL, path.display()))?;
        book.checked()?;
        Ok(book)
    }
    fn index(&self, n: &str) -> Option<usize> {
        let k = key(n);
        self.entries.iter().position(|e| key(e.name()) == k)
    }
    pub fn get(&self, n: &str) -> Result<&T, String> {
        self.index(n)
            .map(|i| &self.entries[i])
            .ok_or_else(|| format!("No entry named {n} in {}. Refresh the list and choose a saved name.", T::LABEL))
    }
    /// TU905. A picker may stay open across another edit. Recheck the
    /// selected entry without treating a change to another name as a conflict.
    pub fn unchanged(dir: &Path, selected: &T) -> Result<(), String>
    where
        T: PartialEq,
    {
        let latest = Self::load(dir)?;
        if latest.get(selected.name())? != selected {
            return Err(format!(
                "{} changed in {}. Select it again to review the new values.",
                selected.name(),
                T::LABEL
            ));
        }
        Ok(())
    }
    pub fn expect(&self, revision: Option<&str>) -> Result<(), String> {
        if revision.is_some_and(|r| r != self.revision) {
            return Err(format!("{} changed. Refresh the list and check the new revision.", T::LABEL));
        }
        Ok(())
    }
    fn update(
        lib: &Library,
        revision: Option<&str>,
        change: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<Self, String> {
        library::usable(&lib.dir)?;
        let lock = lib.lock()?;
        let path = Self::file(&lib.dir);
        shared::may_write_over(&path, &lib.versions(), T::LABEL)?;
        let mut book = Self::load(&lib.dir)?;
        book.expect(revision)?;
        change(&mut book)?;
        book.entries.sort_by_cached_key(|e| key(e.name()));
        book.revision = crate::bystar::new_guid();
        book.saved = Some(lib.saved());
        book.checked()?;
        let bytes = shared::stamped(&book, &lib.version)?;
        shared::write_file(&path, bytes.as_bytes(), Some(&lock))?;
        Ok(book)
    }
    /// None creates only. Supplying a current revision replaces only.
    pub fn save(lib: &Library, entry: T, replace: Option<&str>) -> Result<Self, String> {
        Self::update(lib, replace, |book| {
            entry.check_save(&lib.dir)?;
            let n = entry.name();
            match (book.index(n), replace) {
                (Some(_), None) => {
                    return Err(format!(
                        "{n} already exists. Choose another name or review the current revision before replacing it."
                    ));
                }
                (None, Some(_)) => return Err(format!("{n} no longer exists. Refresh the list or save a new name.")),
                (Some(i), Some(_)) => book.entries[i] = entry,
                (None, None) => book.entries.push(entry),
            }
            Ok(())
        })
    }
    pub fn remove(lib: &Library, n: &str, revision: &str) -> Result<Self, String> {
        Self::update(lib, Some(revision), |book| {
            let i = book.index(n).ok_or_else(|| format!("No entry named {n}. Refresh the list."))?;
            book.entries.remove(i);
            Ok(())
        })
    }
}
