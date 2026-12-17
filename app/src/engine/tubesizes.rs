//! TU920–929. A catalogue row describes stock before it is cut.
//! Copies in a job and receipts retain their own dimensions and grade.
use super::{
    bars::Lot,
    material,
    tube::{self, Section, TubePart, Weld},
    tubebook::{self, Entry},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};

pub type Book = tubebook::Book<Size>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grade {
    pub id: usize,
    pub name: String,
}

impl Grade {
    fn capture(id: usize) -> Result<Self, String> {
        let name = material::name(id).ok_or("Choose a material from the current list before saving a tube size.")?;
        Ok(Self { id, name })
    }
    /// TU922. Respect earlier names and catalogue joins. A reused number
    /// by itself is insufficient for a user-defined material.
    pub fn resolve(&self) -> Result<usize, String> {
        let id = material::find_again(self.id, &self.name);
        if !material::exists(id) {
            return Err(format!(
                "Material {} is missing or ambiguous. Check Materials and review the saved size.",
                self.name
            ));
        }
        Ok(id)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub name: String,
    pub section: Section,
    pub materials: Vec<Grade>,
    pub weld: Option<Weld>,
    pub bar_mm: Option<f64>,
}

impl Entry for Size {
    const FILE: &'static str = "tube-sizes.json";
    const LABEL: &'static str = "Tube sizes";
    fn name(&self) -> &str {
        &self.name
    }
    fn check_save(&self, dir: &Path) -> Result<(), String> {
        self.check()?;
        // TU930. Check the shared list under the same write lock as the size.
        let home = crate::materials::Home::Library(dir.into());
        if let Some(list) = crate::materials::read(&home.file())? {
            for grade in &self.materials {
                if list.get(grade.id).is_none_or(|m| m.name != grade.name) {
                    return Err(format!(
                        "The material list changed. Refresh Materials and choose {} again.",
                        grade.name
                    ));
                }
            }
        }
        Ok(())
    }
    fn check(&self) -> Result<(), String> {
        let s = &self.section;
        if *s != Section::with_radii(s.shape, s.width, Some(s.height), s.wall, s.corner, s.root, s.toe)? {
            return Err("Check the outside dimensions for the selected section.".into());
        }
        if let Some(w) = self.weld {
            w.validate(s)?;
        }
        if self.bar_mm.is_some_and(|l| !l.is_finite() || l <= 0.) {
            return Err("Give a positive full bar length in mm or leave it blank.".into());
        }
        if self.materials.is_empty() {
            return Err("Give at least one material for this size.".into());
        }
        let mut ids = BTreeSet::new();
        for g in &self.materials {
            if g.id >= material::UNRESOLVED || g.name.trim().is_empty() {
                return Err("Check the material of this size.".into());
            }
            if !ids.insert(g.id) {
                return Err(format!("Material {} occurs twice. Choose each grade once.", g.name));
            }
        }
        Ok(())
    }
}

impl Size {
    pub fn new(
        name: &str,
        section: Section,
        materials: &[usize],
        weld: Option<Weld>,
        bar_mm: Option<f64>,
    ) -> Result<Self, String> {
        let size = Self {
            name: tubebook::name(name)?,
            section,
            materials: materials.iter().copied().map(Grade::capture).collect::<Result<_, _>>()?,
            weld,
            bar_mm,
        };
        size.check()?;
        size.available()?;
        Ok(size)
    }
    pub fn available(&self) -> Result<Vec<usize>, String> {
        let mut ids = BTreeSet::new();
        self.materials
            .iter()
            .map(|g| {
                let id = g.resolve()?;
                if !ids.insert(id) {
                    return Err(format!(
                        "Two grades for {} now mean {}. Review the materials on this size.",
                        self.name, g.name
                    ));
                }
                Ok(id)
            })
            .collect()
    }
    pub fn choose(&self, material: Option<usize>) -> Result<Choice, String> {
        self.check()?;
        let ids = self.available()?;
        let id = material.unwrap_or(ids[0]);
        if !ids.contains(&id) {
            let grades = ids.iter().map(|&i| material::name_or(i, "?")).collect::<Vec<_>>().join(", ");
            return Err(format!(
                "Choose one of the materials for {} ({grades}). To add a grade, review the size first.",
                self.name
            ));
        }
        Ok(Choice { size: self.clone(), material: id })
    }
    pub fn lookup(dir: &Path, name: &str, revision: Option<&str>, material: Option<usize>) -> Result<Choice, String> {
        let book = Book::load(dir)?;
        book.expect(revision)?;
        book.get(name)?.choose(material)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub size: Size,
    pub material: usize,
}

impl Choice {
    pub fn verify(&self, dir: &Path) -> Result<(), String> {
        Book::unchanged(dir, &self.size)?;
        self.size.choose(Some(self.material))?;
        Ok(())
    }
    pub fn part(&self, name: &str, length: f64, qty: u32) -> Result<TubePart, String> {
        let mut part = TubePart::new(
            name,
            self.material,
            &material::stored_name(self.material, ""),
            self.size.section.clone(),
            length,
            qty,
        )?;
        part.weld = self.size.weld;
        Ok(part)
    }
    pub fn revise(&self, parts: &mut Vec<TubePart>, index: usize, mut draft: tube::Revision) -> Result<usize, String> {
        draft.section = self.size.section.clone();
        draft.material = Some((self.material, material::stored_name(self.material, "")));
        tube::revise_stock(parts, index, draft, self.size.weld)
    }
    pub fn receipt(&self, reference: &str, length: Option<f64>, qty: u32, remnant: bool) -> Result<Lot, String> {
        let length = if remnant {
            length.ok_or("Measure this drop and give its length in mm.")?
        } else {
            length.or(self.size.bar_mm).ok_or("Give the length of each full bar or store it with the size.")?
        };
        Lot::for_section(&self.size.section, self.material, reference, length, qty, remnant)
    }
}
