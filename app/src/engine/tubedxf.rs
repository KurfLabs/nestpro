//! TU869–880. Read a group of openings and marking strokes in one
//! drawing plane. A face pattern has no sheet outline or waste islands.
use super::{
    tube::{self, Feature, Kind, On, Shape, TubePart},
    tubeprogram,
};
use crate::{dxf, formats::dxfread};
use dxf::LayerRole as Role;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io::Read, path::Path};
mod chain;
mod place;
#[cfg(test)]
pub(crate) mod tests;

type P = [f64; 2];
type Roles = BTreeMap<String, Role>;
const MAX_BYTES: u64 = 8 * 1024 * 1024;
fn distance(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub struct Source {
    data: dxfread::FaceDrawing,
    pub sha256: String,
    pub defaults: Roles,
}
#[derive(Serialize)]
pub struct Layer {
    pub name: String,
    pub role: &'static str,
    pub paths: usize,
    pub text: usize,
    pub omitted: usize,
    pub warnings: Vec<String>,
}
#[derive(Serialize)]
pub struct Inventory {
    pub source_sha256: String,
    pub mm_per_unit: f64,
    pub declared_units: bool,
    pub paper_space_omitted: usize,
    pub layers: Vec<Layer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Placement {
    pub on: On,
    pub along: f64,
    pub across: f64,
    pub angle: f64,
    pub drawing_zero: bool,
    pub mirror: bool,
}

#[derive(Serialize)]
pub struct Item {
    pub number: usize,
    pub layer: String,
    pub objects: Vec<String>,
    pub joined_gap_mm: f64,
    /// Centre after mirror and rotation, before wrapping or projection.
    pub center_from_reference_mm: P,
    pub kind: &'static str,
    pub feature: Feature,
    pub crosses_corner: bool,
}

#[derive(Serialize)]
pub struct Report {
    #[serde(flatten)]
    pub source: Inventory,
    pub review_sha256: String,
    pub placement: Placement,
    pub reference_mm: P,
    pub source_bounds_mm: [P; 2],
    pub elevation_mm: f64,
    pub openings: usize,
    pub marks: usize,
    pub largest_join_mm: f64,
    pub features: Vec<Item>,
}

pub struct Proposal {
    pub part: TubePart,
    pub report: Report,
}

impl Report {
    pub fn counts(&self) -> String {
        let ns = |n| if n == 1 { "" } else { "s" };
        format!("{} opening{} · {} mark{}", self.openings, ns(self.openings), self.marks, ns(self.marks))
    }
    pub fn message(&self) -> String {
        let (first, last) = (self.features[0].number, self.features.last().unwrap().number);
        format!(
            "{} · features {first}–{last} · {} · largest join {:.6} mm",
            self.placement.on.label(),
            self.counts(),
            self.largest_join_mm
        )
    }
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(|e| format!("Open the DXF drawing again. {e}"))?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err("Pick a DXF file.".into());
    }
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|e| format!("Could not read the DXF. {e}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Export a DXF face pattern up to 8 MiB.".into());
    }
    Ok(bytes)
}

impl Source {
    pub fn open(path: &Path, unit_mm: f64) -> Result<Self, String> {
        Self::read(&read_bytes(path)?, unit_mm)
    }
    pub fn unchanged(&self, path: &Path) -> Result<(), String> {
        if digest(&read_bytes(path)?) != self.sha256 {
            return Err("The DXF changed. Reopen it and check the placement again.".into());
        }
        Ok(())
    }
    pub fn read(bytes: &[u8], unit_mm: f64) -> Result<Self, String> {
        if bytes.len() as u64 > MAX_BYTES {
            return Err("Export a DXF face pattern up to 8 MiB.".into());
        }
        let text = std::str::from_utf8(bytes).map_err(|_| "Export an ASCII or UTF-8 DXF face drawing.")?;
        if !matches!(unit_mm, 1. | 25.4) {
            return Err("For an unlabelled DXF, choose mm or inch.".into());
        }
        let data = dxfread::face_drawing(text, unit_mm)?;
        let d = &data.drawing;
        let mut defaults = Roles::new();
        for p in &d.pieces {
            let mut r = d.default_role(&p.layer);
            if r != Role::Ignore {
                r = match p.layer.to_ascii_lowercase().as_str() {
                    "mark" | "marks" | "etch" | "scribe" | "engrave" | "marking" => Role::Mark,
                    _ if dxf::bend_layer(&p.layer) => Role::Ignore,
                    _ => Role::Cut,
                };
            }
            defaults.insert(p.layer.clone(), r);
        }
        for t in &d.texts {
            defaults.entry(t.0.clone()).or_insert(Role::Ignore);
        }
        for omitted in &d.dropped {
            let role = if d.hidden.contains_key(&omitted.layer) { Role::Ignore } else { Role::Cut };
            defaults.entry(omitted.layer.clone()).or_insert(role);
        }
        if defaults.len() > 128 {
            return Err("Export at most 128 layers for one face pattern.".into());
        }
        Ok(Self { data, sha256: digest(bytes), defaults })
    }
    pub fn inventory(&self, roles: &Roles) -> Inventory {
        let d = &self.data.drawing;
        let layers = roles
            .iter()
            .map(|(name, role)| {
                let mut warnings = Vec::new();
                if let Some(h) = d.hidden.get(name) {
                    warnings.push(h.clone())
                }
                let mut omitted = 0;
                for x in d.dropped.iter().filter(|x| &x.layer == name) {
                    warnings.push(format!("{} × {}", x.count, x.what));
                    omitted += x.count
                }
                let role = match role {
                    Role::Cut => "cut",
                    Role::Mark => "mark",
                    Role::Ignore => "ignore",
                };
                Layer {
                    name: name.clone(),
                    role,
                    paths: d.pieces.iter().filter(|p| &p.layer == name).count(),
                    text: d.texts.iter().filter(|t| &t.0 == name).count(),
                    omitted,
                    warnings,
                }
            })
            .collect();
        Inventory {
            source_sha256: self.sha256.clone(),
            mm_per_unit: self.data.mm_per_unit,
            declared_units: self.data.declared_units,
            paper_space_omitted: self.data.paper,
            layers,
        }
    }
    pub fn units(&self) -> (f64, bool) {
        (self.data.mm_per_unit, self.data.declared_units)
    }
    fn collect(&self, roles: &Roles, source: &Inventory) -> Result<(Vec<chain::Chain>, f64), String> {
        if !self.defaults.keys().eq(roles.keys()) {
            return Err("Check the role of every DXF layer.".into());
        }
        let mut work = Vec::new();
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for row in &source.layers {
            let role = roles[&row.name];
            if role == Role::Ignore {
                continue;
            }
            if row.omitted > 0 || row.text > 0 {
                return Err(format!(
                    "Layer {} contains {} text objects and {} unread paths or annotations. Export complete geometry or leave the layer out.",
                    row.name, row.text, row.omitted
                ));
            }
            let mut objects = vec![];
            for (i, p) in self.data.drawing.pieces.iter().enumerate().filter(|(_, p)| p.layer == row.name) {
                let m = &self.data.details[i];
                if !m.low_z.is_finite() || !m.high_z.is_finite() || p.pts.iter().flatten().any(|x| x.abs() > 1e7) {
                    return Err(format!(
                        "Check the coordinates in layer {} or move the drawing closer to zero.",
                        row.name
                    ));
                }
                low = low.min(m.low_z);
                high = high.max(m.high_z);
                if high - low > 1e-6 {
                    return Err(format!(
                        "Layer {} places the work on more than one Z level. Export a single XY plane.",
                        row.name
                    ));
                }
                objects.push(i);
            }
            chain::layer(self, &row.name, role, &objects, &mut work)?;
        }
        if work.is_empty() {
            return Err("Choose at least one layer of openings or marks.".into());
        }
        // TU878. Keep drawing order within the marking and cutting passes.
        work.sort_by_key(|s| (!s.mark, *s.objects.iter().min().unwrap()));
        Ok((work, low))
    }
}
