//! TU596–602. Read a newly generated, single-target study back through
//! the saved-part path. Keep the bytes private. A self-check provides no
//! evidence of acceptance by another reader or the machine.
use super::{bpf, endcheck, indexes, input::Input, offsets, profile, tubecam::TubeCam};
use crate::engine::tubelt8::exchange;
use crate::lt8::Facts;
use bpf::repack::{
    bundle::{Bundle, Item},
    draft,
};
use serde::Serialize;
mod limits;
pub use limits::ContactLimits;

type Result<T> = std::result::Result<T, String>;
const OUTPUTS: [&str; 5] = ["Part program", "Straight trim", "Support table", "Scrap table", "Weld preparation"];

#[derive(Debug, Default, Serialize)]
pub struct Check {
    pub status: &'static str,
    pub stage: &'static str,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<String>,
    pub draft_bytes: usize,
    pub draft_sha256: String,
    pub records: Vec<Item>,
    pub settings_match: bool,
    pub drawing_match: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stock_tools: Option<StockTools>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contacts: Option<ContactLimits>,
    pub heights: usize,
    pub borders: usize,
    pub planes: usize,
    pub offset_rows: usize,
    pub nest_match: bool,
    pub index_fields: usize,
    pub checked_fields: usize,
    pub outputs: usize,
    pub matching_outputs: usize,
    pub matching_payloads: usize,
    pub matching_sizes: usize,
    pub rebuilt_layout: bool,
    pub limits: &'static [&'static str],
}
const LIMITS: &[&str] = &[
    "Offline read-back in nestpro only. No controller delivery or independent reader test.",
    "One local target with selected settings. Document and machine history, original identifiers and production times are absent.",
    "Stock centre only. Finished solid mass, volume and centre are unverified.",
    "One straight group with zero shifts. Start sharing belongs to the bar. The part offers no additional common cuts.",
    "Return travel and process settings are estimates. No response to a machine fault has been checked.",
];

/// TU915–918. New package only. Verify the independently requested
/// codes with the reopened target. Also retain the original comparison
/// using the drawing alone, without any requested tools.
#[derive(Debug, Serialize)]
pub struct StockTools {
    pub nozzle: Option<i64>,
    pub extension: Option<i64>,
    pub default_tools: Vec<super::outputs::Check>,
    pub selected_tools: Vec<super::outputs::Check>,
}
impl StockTools {
    fn requested(nozzle: Option<i64>, extension: Option<i64>) -> Option<Self> {
        (nozzle.is_some() || extension.is_some()).then(|| Self {
            nozzle,
            extension,
            default_tools: Vec::new(),
            selected_tools: Vec::new(),
        })
    }
    pub(super) fn equip(&self, blank: &mut TubeCam, input: &Input<'_>) -> Result<()> {
        // Do not copy any options, hints or dimensions from the posted CAM.
        input.machine.study_tools()?.apply(blank, self.nozzle, self.extension)?;
        for (key, want) in &blank.part_options {
            let mut read = input.cam.part_options.iter().filter(|(k, _)| k == key);
            if read.next().map(|(_, value)| value) != Some(want) || read.next().is_some() {
                return Err(
                    "Restored tool choices differ from the request. Check the nozzle and focal extension.".into()
                );
            }
        }
        Ok(())
    }
    pub(in crate::engine) fn verify(&self, applied: &crate::lt8::SettingCheck) -> Result<()> {
        for (name, expected, active) in
            [("nozzle", self.nozzle, &applied.nozzle), ("focal extension", self.extension, &applied.extension)]
        {
            if expected != active.requested
                || expected.is_some() && (expected != active.code || active.basis != "matched")
            {
                return Err(format!("The selected {name} was not applied as requested. Check the target tool table."));
            }
        }
        Ok(())
    }
}

/// TU596. All references belong to this program and this target.
/// The saved part used to choose the target is never passed in here.
pub(in crate::engine) struct Inputs<'a> {
    pub cam: &'a TubeCam,
    pub nozzle: Option<i64>,
    pub extension: Option<i64>,
    pub settings: &'a [u8],
    pub digest: &'a str,
    pub ends: &'a endcheck::Report,
    pub facts: &'a Facts,
    pub outputs: [Option<&'a str>; 5],
    pub cam_check: Option<&'a exchange::Check>,
}

impl Check {
    pub fn message(&self) -> String {
        if let Some(e) = &self.error {
            return format!("Package check at {}. {e}", self.stage);
        }
        if !self.notices.is_empty() {
            return format!("Read-back and rebuild agree. Review required. {}", self.notices.join(" "));
        }
        format!(
            "{} records, {} index fields and {} outputs agree after internal read-back.",
            self.records.len(),
            self.checked_fields,
            self.matching_outputs
        )
    }
    pub(in crate::engine) fn run(input: Inputs<'_>, record: Option<draft::Record>) -> Self {
        let mut report = Self {
            status: "unverified",
            stage: "CAM",
            limits: LIMITS,
            stock_tools: StockTools::requested(input.nozzle, input.extension),
            ..Default::default()
        };
        let result = report.build(&input, record).and_then(|bundle| {
            report.stage = "record assembly";
            report.records = bundle.inventory()?;
            let bytes = bundle.bytes()?;
            drop(bundle);
            report.verify(&bytes, input.digest, input.facts, input.outputs)
        });
        match result {
            Ok(()) => {
                report.status = if report.notices.is_empty() { "match" } else { "review" };
                report.stage = "complete";
            }
            Err(e) => report.error = Some(e),
        }
        report
    }

    fn build(&mut self, input: &Inputs<'_>, record: Option<draft::Record>) -> Result<Bundle> {
        let Inputs { cam, settings, digest, ends, facts, outputs, cam_check, .. } = *input;
        let checked = cam_check.ok_or("Check the new CAM first.")?;
        if checked.status != "match" {
            return Err(checked.message());
        }
        let record = record.ok_or("Recheck the CAM to obtain a drawing.")?;
        if bpf::digest(&record.bytes) != checked.cam_sha256 {
            return Err("The prepared CAM changed after its first read-back.".into());
        }
        let mut bundle = Bundle::default();
        bundle.packed(bpf::CAM_BLOCK, "Cutting and travel", record)?;
        self.stage = "end data";
        if !ends.complete() || !ends.nesting_checked {
            return Err(ends.issue.clone().unwrap_or_else(|| "Check the two end positions.".into()));
        }
        bundle.packed("0.3.0.0", "Part nesting", ends.encode()?)?;
        self.stage = "stock and shifts";
        bundle.text("0.2.100.0", "Stock profile", true, &profile::draft::encode(cam)?)?;
        let shifts = offsets::initial::body(cam, 0.)?;
        bundle.text(
            "0.4.0.0",
            "Initial shifts",
            true,
            &format!("<?xml version=\"1.0\" encoding=\"iso-8859-1\"?>\r\n{shifts}"),
        )?;
        self.stage = "selected settings";
        if bpf::digest(settings) != digest {
            return Err("The selected machine settings changed. Select the target again.".into());
        }
        bundle.settings(settings)?;
        self.stage = "index inputs";
        // Create the indexes from the represented drawing and the first
        // post's calculated facts. No pre-existing indexes or programs.
        {
            let bytes = bundle.bytes()?;
            let input = Input::read(&bytes, None)?;
            for (record, label) in indexes::rebuild::prepare(&input, facts)?.into_iter().zip([
                "Part index",
                "Target index",
                "Effective options",
            ]) {
                self.index_fields += record.generated;
                bundle.text(&record.id, label, false, &record.xml)?;
            }
        }
        self.stage = "post outputs";
        for (i, (item, label)) in outputs.into_iter().zip(OUTPUTS).enumerate() {
            if let Some(text) = item {
                bundle.text(&format!("1.{}.0.0", i + 7), label, true, text)?;
                self.outputs += 1;
            }
        }
        bundle.text("0.6.0.0", "Drawing messages", true, " ")?;
        bundle.text("1.6.0.0", "Post messages", true, " \r\n\r\n")?;
        Ok(bundle)
    }

    fn verify(&mut self, bytes: &[u8], digest: &str, facts: &Facts, outputs: [Option<&str>; 5]) -> Result<()> {
        self.stage = "stored records";
        self.draft_bytes = bytes.len();
        self.draft_sha256 = bpf::digest(bytes);
        Bundle::validate(&self.records, bytes)?;
        let input = Input::read(bytes, None)?;
        self.settings_match = input.settings_digest == digest;
        if !self.settings_match {
            return Err("The restored target settings differ.".into());
        }
        self.stage = "restored geometry";
        self.drawing_match = input.stock_geometry.status == "match" && input.cam.frame_check.matches();
        if !self.drawing_match {
            return Err(input
                .stock_geometry
                .error
                .or(input.cam.frame_check.error)
                .unwrap_or_else(|| "Check the stock outline and contact frames.".into()));
        }
        let contacts = ContactLimits::from_cam(&input.cam).ok_or("Cannot verify the restored wall contacts.")?;
        let issue = contacts.issue();
        self.contacts = Some(contacts);
        if let Some(issue) = issue {
            return Err(issue);
        }
        self.nest_match = input.end_check.status == "match" && input.end_check.packed_match == Some(true);
        if !self.nest_match {
            return Err(input.end_check.issue.unwrap_or_else(|| "Check the restored end data.".into()));
        }
        let initial = input
            .offsets
            .initial
            .as_ref()
            .filter(|t| t.status == "match")
            .ok_or("The initial cut table did not reproduce from the drawing.")?;
        self.offset_rows = initial.rows;
        self.stage = "reposting";
        if let Some(selection) = &self.stock_tools {
            selection.verify(&facts.setting_check)?;
        }
        let p = super::outputs::build_for_study(
            &input,
            &mut super::PartScore::default(),
            0,
            crate::lt8::trace::Level::review(false),
            self.stock_tools.as_mut(),
        )?;
        let v = &p.verification;
        self.heights = v.stock_profile.support_positions;
        self.borders = v.stock_profile.border_elements;
        self.planes = v.stock_profile.resting_planes;
        self.checked_fields = v.indexes.iter().map(|c| c.checked).sum();
        if v.calculated.as_ref() != Some(facts) {
            return Err("The post calculations changed after reading the complete study.".into());
        }
        for (i, text) in outputs.into_iter().enumerate() {
            if text != p.text(i) {
                return Err(format!("{} changed after reading the package.", OUTPUTS[i]));
            }
            self.matching_outputs += usize::from(text.is_some());
        }
        self.stage = "package";
        if let Some(c) = v.indexes.iter().find(|c| c.status != "match" || c.unchecked != 0) {
            return Err(c.reason());
        }
        if self.checked_fields != self.index_fields {
            return Err("The restored index field count changed.".into());
        }
        if v.stock_profile.status != "match" || !v.native_stock_matches() || v.nesting.status != "match" {
            if let Some(e) = &v.stock_profile.error {
                return Err(e.clone());
            }
            return Err(format!(
                "Restored profile {}, stock outputs {}, nesting {}. Check the stock and end positions.",
                v.stock_profile.status,
                v.native_stock_matches(),
                v.nesting.status
            ));
        }
        // TU782. A process notice can't substitute for a missing field,
        // different result or incomplete package. Keep testing the draft
        // when all data checks passed and notices alone require review.
        if !v.verified()
            || (v.package.status != "match" && !v.package.notice_only)
            || v.package.blocks != self.records.len()
        {
            return Err(v
                .package
                .error
                .clone()
                .unwrap_or_else(|| "Check the stock profile, indexes and all expected outputs.".into()));
        }
        self.stage = "second rebuild";
        let extra;
        let rr = if v.package.notice_only {
            self.notices.clone_from(&v.notices);
            extra = super::rebuild::Rebuild::check(&input, &p);
            &extra
        } else {
            v.rebuild.as_ref().ok_or("The restored package was not rebuilt.")?
        };
        let storage = rr.storage.as_ref().ok_or_else(|| rr.message())?;
        self.matching_payloads = storage.payloads_matched;
        self.matching_sizes = storage.original_sizes_matched;
        self.rebuilt_layout = storage.layout_matches && storage.readback_matches;
        if rr.status != "match"
            || self.matching_payloads != self.records.len()
            || self.matching_sizes != self.records.len()
            || !self.rebuilt_layout
            || rr.retained_fields != 0
            || rr.generated_fields != self.index_fields
        {
            return Err(rr.message());
        }
        Ok(())
    }
}
