//! TL279–280, TU263–264. Keep identifiers private. The report shows
//! which checks matched, never a path to the original program.
use super::super::Checks;
use super::{Dimensions, Link, Report, Serialize, TubeCam, WINDOW, family, id, version};

#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    pub(super) document: Option<String>,
    pub(super) cam: Option<String>,
    machine: Option<u64>,
    family: String,
    software: String,
    material: String,
    dimensions: Dimensions,
}

impl Reference {
    pub(in crate::engine::tubebench) fn read(cam: &TubeCam) -> Self {
        Self {
            document: id(&cam.guid_doc).ok(),
            cam: id(&cam.guid_cam).ok(),
            machine: cam.machine_id.trim().parse().ok(),
            family: family(&cam.machine_family),
            software: version(&cam.machine_version),
            material: cam.material.trim().to_ascii_uppercase(),
            dimensions: Dimensions::from_cam(cam),
        }
    }
    pub(super) fn links(&self, r: &Report, link: &Link) -> bool {
        self.document.as_deref() == Some(&r.document) && self.cam.as_deref() == Some(&link.cam)
    }
}

#[derive(Debug, Serialize)]
pub struct Comparison {
    pub status: &'static str,
    pub bpf_sha256: String,
    pub machine_slot: u32,
    pub saved_cam_matches: bool,
    pub document_matches: bool,
    pub project: Option<usize>,
    pub target_matches: bool,
    pub stock_matches: bool,
    pub material_hint_matches: Option<bool>,
    pub preview_matches: bool,
    pub length_matches: bool,
    pub design_length_mm: f64,
    pub drawing_mm: f64,
    pub cut_span_mm: Option<f64>,
    pub design_minus_drawing_mm: f64,
    pub bpf_stock: Dimensions,
    pub differences: Vec<&'static str>,
}
impl Comparison {
    pub fn matches(&self) -> bool {
        self.status == "match"
    }
    pub fn summary(&self) -> String {
        let lead = if self.matches() {
            "Design reference and dimensions agree.".to_string()
        } else {
            format!("Check {}.", self.differences.join(", "))
        };
        let span = self.cut_span_mm.map(|v| format!("{v:.3} mm")).unwrap_or_else(|| "unavailable".to_string());
        format!(
            "{lead} Design {:.3} mm, BPF drawing {:.3} mm, difference {:+.3} mm. Cut span {span}.",
            self.design_length_mm, self.drawing_mm, self.design_minus_drawing_mm
        )
    }
}

impl Report {
    pub fn compare(&self, checks: &Checks) -> super::Result<Comparison> {
        let b = checks
            .design_reference
            .as_ref()
            .ok_or("The BPF has no readable CAM reference. Check the selected part and LT8 target.")?;
        let document_matches = b.document.as_deref() == Some(&self.document);
        let link = self.projects.iter().find(|p| b.links(self, p));
        let project = link.map(|l| l.number);
        let target_matches = link.is_some_and(|l| {
            l.targets.iter().any(|t| Some(t.machine) == b.machine && t.family == b.family && t.software == b.software)
        });
        let a = &self.dimensions;
        let c = &b.dimensions;
        let mut differences = Vec::new();
        if !document_matches {
            differences.push("document identity")
        }
        if project.is_none() {
            differences.push("CAM project")
        }
        if !target_matches {
            differences.push("LT8 target or version")
        }
        let preview_matches = self.preview.matches_drawing;
        if !preview_matches {
            differences.push("preview dimensions")
        }
        let before = differences.len();
        if a.section_code != c.section_code || link.is_some_and(|l| l.section_code != a.section_code) {
            differences.push("section")
        }
        for (key, x, y) in [
            ("width", a.width_mm, c.width_mm),
            ("height", a.height_mm, c.height_mm),
            ("wall", a.wall_mm, c.wall_mm),
            ("second wall", a.second_wall_mm, c.second_wall_mm),
            ("outside radius", a.outside_radius_mm, c.outside_radius_mm),
            ("toe radius", a.toe_radius_mm, c.toe_radius_mm),
            ("root radius", a.root_radius_mm, c.root_radius_mm),
        ] {
            if (x - y).abs() > WINDOW {
                differences.push(key)
            }
        }
        let stock_matches = before == differences.len();
        let material_hint_matches = self.material_hint.map(|m| m == b.material);
        if material_hint_matches == Some(false) {
            differences.push("material hint")
        }
        let design_minus_drawing_mm = a.length_mm - c.length_mm;
        let length_matches = design_minus_drawing_mm.abs() <= WINDOW;
        if !length_matches {
            differences.push("drawing length")
        }
        let cut_span_mm =
            checks.nesting.record.as_ref().filter(|_| checks.nesting.lengths_match).map(|r| r.cut_span_mm);
        let status = if !document_matches || project.is_none() {
            "unlinked"
        } else if !target_matches {
            "wrong-target"
        } else if differences.is_empty() {
            "match"
        } else {
            "different"
        };
        Ok(Comparison {
            status,
            bpf_sha256: checks.bpf_sha256.clone(),
            machine_slot: checks.machine,
            saved_cam_matches: checks.verified(),
            document_matches,
            project,
            target_matches,
            stock_matches,
            material_hint_matches,
            preview_matches,
            length_matches,
            design_length_mm: a.length_mm,
            drawing_mm: c.length_mm,
            cut_span_mm,
            design_minus_drawing_mm,
            bpf_stock: c.clone(),
            differences,
        })
    }
}
