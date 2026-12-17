//! TL277–280, TU262–266. Check an ArTube design independently of
//! replaying a saved program. Metadata and the preview describe the
//! design. A CAM drawing and the cut span may have different lengths.
mod archive;
mod batch;
mod compare;
mod mesh;
mod raster;
#[cfg(test)]
pub(crate) mod tests;

use crate::engine::{
    tube::{self, Section},
    tubecam::TubeCam,
    tubelt8,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io::Read, path::Path};

pub use batch::Batch;
pub use compare::{Comparison, Reference};
pub use mesh::Preview;
type Result<T> = std::result::Result<T, String>;
const WINDOW: f64 = super::nesting::WINDOW;
const MAX_FILE: usize = 256 * 1024 * 1024;
const NOTE: &str = "Design preview in part coordinates. Check material, holes and both ends independently. The preview is not an editable drawing or a qualified program.";

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "artubeMetadata")]
    metadata: Metadata,
}
#[derive(Deserialize)]
struct Metadata {
    version: u32,
    document: Document,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Document {
    current_version: String,
    guid_doc: String,
    assembly: Assembly,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Assembly {
    machinable_parts: usize,
    parts: Vec<PartEntry>,
}
#[derive(Deserialize)]
struct PartEntry {
    part: Part,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Part {
    key: u64,
    length: f64,
    workable: bool,
    material: u32,
    extended_material: String,
    section: Stock,
    projects: Vec<ProjectEntry>,
}
#[derive(Deserialize)]
struct ProjectEntry {
    project: Project,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Project {
    guid_cam: String,
    section_type: i64,
    machines: Vec<TargetEntry>,
}
#[derive(Deserialize)]
struct TargetEntry {
    machine: Machine,
}
#[derive(Deserialize)]
struct Machine {
    id: u64,
    family: String,
    version: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stock {
    #[serde(rename = "type")]
    shape: i64,
    width: f64,
    height: f64,
    thickness: f64,
    thickness1: f64,
    edges_radius: f64,
    edges_radius1: f64,
    edges_radius2: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Dimensions {
    pub section_code: i64,
    pub width_mm: f64,
    pub height_mm: f64,
    pub wall_mm: f64,
    pub second_wall_mm: f64,
    pub outside_radius_mm: f64,
    pub toe_radius_mm: f64,
    pub root_radius_mm: f64,
    pub length_mm: f64,
}
impl Dimensions {
    fn from_cam(c: &TubeCam) -> Self {
        Self {
            section_code: c.section,
            width_mm: c.dim_x,
            height_mm: c.dim_y,
            wall_mm: c.wall,
            second_wall_mm: c.second_wall,
            outside_radius_mm: c.corner_r,
            toe_radius_mm: c.corner_r1,
            root_radius_mm: c.corner_r2,
            length_mm: c.length,
        }
    }
}

fn id(s: &str) -> Result<String> {
    let s = s.trim();
    let s = s.strip_prefix('{').and_then(|s| s.strip_suffix('}')).unwrap_or(s);
    if s.len() != 36
        || !s
            .bytes()
            .enumerate()
            .all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
        || s.bytes().all(|b| matches!(b, b'0' | b'-'))
    {
        return Err("The design has no usable document or CAM identity. Check the exported revision.".into());
    }
    Ok(s.to_ascii_lowercase())
}

fn family(s: &str) -> String {
    let name = s.trim().to_ascii_uppercase();
    if name == "LT8POLLICI" { "LT8".into() } else { name }
}
fn version(s: &str) -> String {
    let s = s.trim();
    s.strip_prefix(['v', 'V']).unwrap_or(s).to_ascii_uppercase()
}

#[derive(Serialize)]
pub struct Target {
    #[serde(skip)]
    machine: u64,
    pub family: String,
    pub software: String,
}
#[derive(Serialize)]
pub struct Link {
    pub number: usize,
    #[serde(skip)]
    cam: String,
    pub section_code: i64,
    pub targets: Vec<Target>,
}

#[derive(Serialize)]
pub struct Report {
    pub format: &'static str,
    pub source: String,
    pub source_sha256: String,
    pub metadata_version: u32,
    pub design_version: String,
    #[serde(skip)]
    document: String,
    pub projects: Vec<Link>,
    pub dimensions: Dimensions,
    pub section: Section,
    pub material_hint: Option<&'static str>,
    pub preview: Preview,
    pub tolerance_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparison: Option<Comparison>,
    pub warning: &'static str,
}

impl Report {
    pub fn read(path: &Path) -> Result<Self> {
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("artube")) {
            return Err("Choose an .artube design.".into());
        }
        let source = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let file = std::fs::File::open(path).map_err(|e| format!("Cannot open {source}. {e}"))?;
        if !file.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE as u64) {
            return Err("Choose one design file of at most 256 MB.".into());
        }
        let mut bytes = Vec::new();
        file.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes).map_err(|e| format!("Cannot read {source}. {e}"))?;
        Self::parse(source, &bytes)
    }

    fn parse(source: String, bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_FILE {
            return Err("Choose a design file of at most 256 MB.".into());
        }
        let file = archive::Archive::read(bytes)?;
        let metadata = &file.metadata()?;
        let Envelope { metadata: Metadata { version: metadata_version, document: doc } } = serde_json::from_slice(
            metadata,
        )
        .map_err(|_| "The design metadata is incomplete or ambiguous. Check the version and export one part.")?;
        if metadata_version != 3 || doc.current_version != "24.1" {
            return Err("Choose an ArTube 24.1 design with metadata version 3.".into());
        }
        let document = id(&doc.guid_doc)?;
        let mut parts = doc.assembly.parts;
        if doc.assembly.machinable_parts != 1 || parts.len() != 1 || !parts[0].part.workable {
            return Err("Choose a design containing one machinable part. Separate a larger assembly first.".into());
        }
        let p = parts.remove(0).part;
        let s = p.section;
        let mut stock = TubeCam::default();
        stock.section = s.shape;
        stock.dim_x = s.width * 1000.;
        stock.dim_y = s.height * 1000.;
        stock.wall = s.thickness * 1000.;
        stock.second_wall = s.thickness1 * 1000.;
        stock.corner_r = s.edges_radius * 1000.;
        stock.corner_r1 = s.edges_radius1 * 1000.;
        stock.corner_r2 = s.edges_radius2 * 1000.;
        stock.length = p.length * 1000.;
        let section = tubelt8::section(&stock)?;
        let dimensions = Dimensions::from_cam(&stock);
        if !stock.length.is_finite()
            || stock.length <= 0.
            || stock.length > 1e7
            || (stock.dim_x - section.width).abs() > WINDOW
            || (stock.dim_y - section.height).abs() > WINDOW
            || [stock.corner_r, stock.corner_r1, stock.corner_r2]
                .iter()
                .any(|v| !v.is_finite() || *v < 0. || *v > stock.dim_x.max(stock.dim_y))
            || (!section.shape.is_open() && (stock.corner_r1 != 0. || stock.corner_r2 != 0.))
            || (section.shape == tube::Shape::Round && stock.corner_r != 0.)
        {
            return Err("Check the design length, stock dimensions and radii before comparing.".into());
        }
        let material_hint = match (p.material, p.extended_material.trim()) {
            (1, "") => Some("FE"),
            (2, "") => Some("AISI"),
            (3, "") => Some("AL"),
            _ => None,
        };
        let mut projects = Vec::new();
        let mut ids = BTreeSet::new();
        for entry in p.projects {
            let project = entry.project;
            let cam = id(&project.guid_cam)?;
            if !ids.insert(cam.clone()) {
                return Err("Two projects share a CAM identity. Export the intended revision separately.".into());
            }
            let mut targets = Vec::new();
            let mut machines = BTreeSet::new();
            for entry in project.machines {
                let m = entry.machine;
                if m.id == 0 || !machines.insert(m.id) {
                    return Err("A project has a missing or duplicate machine code.".into());
                }
                let family = family(&m.family);
                let software = version(&m.version);
                if [&family, &software].iter().any(|s| s.is_empty() || s.len() > 64 || s.chars().any(char::is_control))
                {
                    return Err("Check the machine family and software version in the design.".into());
                }
                targets.push(Target { machine: m.id, family, software });
            }
            projects.push(Link { number: projects.len() + 1, cam, section_code: project.section_type, targets });
        }
        let preview = Preview::parse(&file.preview(p.key)?, [stock.length, stock.dim_x, stock.dim_y])?;
        Ok(Self {
            format: "tube-design-v1",
            source,
            source_sha256: super::input::digest(bytes),
            metadata_version,
            design_version: doc.current_version,
            document,
            projects,
            dimensions,
            section,
            material_hint,
            preview,
            tolerance_mm: WINDOW,
            comparison: None,
            warning: NOTE,
        })
    }

    pub fn summary(&self) -> String {
        let link = if self.projects.is_empty() {
            "No CAM project.".to_string()
        } else {
            format!("{} CAM project(s).", self.projects.len())
        };
        let mesh = if self.preview.matches_drawing {
            "Preview dimensions agree."
        } else {
            "Preview dimensions differ. Check the design."
        };
        let check = self.comparison.as_ref().map(|c| format!(" {}", c.summary())).unwrap_or_default();
        format!(
            "{} · {} · {} mm. {mesh} {link}{check} {}",
            self.source,
            self.section.label(),
            tube::fmt(self.dimensions.length_mm),
            self.warning
        )
    }
}
