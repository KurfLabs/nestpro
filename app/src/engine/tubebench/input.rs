//! TL17, TL27, TL169, TL173. Keep CAM, settings, option overrides and
//! reference programs paired by target. A slot number in the container
//! and a machine code in the XML are different identifiers.
use super::{
    bpf, latin1, offsets,
    tubecam::{self, Node, TubeCam},
};
use crate::lt8::Machine;
use std::collections::BTreeSet;

pub(super) use bpf::digest;

pub(super) struct Input<'a> {
    pub bytes: &'a [u8],
    blocks: BTreeSet<String>,
    pub slot: u32,
    pub cam: TubeCam,
    pub stock_geometry: tubecam::stock::Check,
    pub original_bounds: [f64; 4],
    pub(super) source_index: super::indexes::Source,
    pub offsets: offsets::Offsets,
    pub initial_offsets: Option<String>,
    pub source_nesting: Option<super::nesting::Check>,
    pub end_check: super::endcheck::Report,
    pub machine: Machine,
    pub cam_digest: String,
    pub settings_digest: String,
    pub notices: Vec<String>,
}

pub fn slots(bytes: &[u8]) -> Result<Vec<u32>, String> {
    let mut targets = BTreeSet::new();
    for entry in bpf::entries(bytes)?.into_iter().filter(|e| e.live) {
        if let Some(slot) = entry.id.strip_suffix(".2.1.1").and_then(|v| v.parse::<u32>().ok()).filter(|v| *v > 0) {
            targets.insert(slot);
        }
    }
    if targets.is_empty() {
        return Err("No machine settings in the part file. Export a BPF with LT8 settings.".into());
    }
    Ok(targets.into_iter().collect())
}

fn slot_number(bytes: &[u8], requested: Option<u32>) -> Result<u32, String> {
    let targets = slots(bytes)?;
    if let Some(n) = requested {
        if targets.contains(&n) {
            return Ok(n);
        }
        return Err(format!("No settings for target {n}. Choose machine from {targets:?}."));
    }
    if targets.len() != 1 {
        return Err(format!("The file has settings for several targets. Choose machine from {targets:?}."));
    }
    Ok(targets[0])
}

fn nonzero(node: &Node, key: &str) -> Result<bool, String> {
    let Some(value) = node.child(key) else { return Ok(false) };
    match value.text.trim().parse::<f64>() {
        Ok(v) if v.is_finite() => Ok(v != 0.0),
        _ => Err(format!("Invalid {key} in the part index. Export the part again.")),
    }
}

fn apply_index(index: &Node, cam: &mut TubeCam) -> Result<(), String> {
    for (name, out) in
        [("Family", &mut cam.machine_family), ("Ver", &mut cam.machine_version), ("Desc", &mut cam.machine_serial)]
    {
        let text = index.text_at(name);
        if !text.is_empty() {
            *out = text;
        }
    }
    cam.machine_family.make_ascii_uppercase();
    if cam.machine_family == "LT8POLLICI" {
        cam.machine_family = "LT8".into();
    }
    for item in &index.kids {
        if let Some(key) = item.tag.strip_prefix("Opt_") {
            let id = key
                .parse::<u32>()
                .ok()
                .filter(|id| id.to_string() == key && matches!(*id, 1..=56|1000..=1100))
                .ok_or("Invalid part option number in the machine index. Check the LT8 version.")?;
            if !item.kids.is_empty() {
                return Err(format!("Option {id} in the machine index needs a single value."));
            }
            let mut value = item.text.trim().to_string();
            if value.is_empty() {
                continue;
            }
            cam.part_option_mm(id, &mut value)?;
            if let Some(entry) = cam.part_options.iter_mut().find(|(k, _)| *k == id) {
                entry.1 = value;
            } else {
                cam.part_options.push((id, value));
            }
        }
    }
    Ok(())
}

impl<'a> Input<'a> {
    pub fn read(bytes: &'a [u8], requested: Option<u32>) -> Result<Self, String> {
        let slot = slot_number(bytes, requested)?;
        let mut blocks = BTreeSet::new();
        let prefix = format!("{slot}.");
        for entry in
            bpf::entries(bytes)?.into_iter().filter(|e| e.live && (e.id.starts_with(&prefix) || e.id.starts_with("0.")))
        {
            if !blocks.insert(entry.id.clone()) {
                return Err(format!(
                    "Two live blocks have the same id {}. Save the part as a new file and try again.",
                    entry.id
                ));
            }
        }
        let xml = |id: &str| -> Result<Node, String> {
            let d = bpf::block(bytes, id)?;
            tubecam::parse_xml(&bpf::xml_text(&d)).map_err(|e| format!("block {id}: {e}"))
        };
        let mut indexes = Vec::new();
        for id in [format!("{slot}.2.0.0"), format!("{slot}.2.1.0")] {
            if blocks.contains(&id) {
                let index = xml(&id)?;
                if index.tag != "index" {
                    return Err(format!("Block {id} is not a machine index."));
                }
                let mut seen = BTreeSet::new();
                if index.kids.iter().any(|n| !seen.insert(&n.tag)) {
                    return Err(format!("Block {id} has duplicate machine settings. Export the part again."));
                }
                indexes.push(index);
            }
        }
        let field = |name| indexes.iter().rev().map(|n| n.text_at(name)).find(|v| !v.is_empty()).unwrap_or_default();
        let id = field("MachCode");
        // TL234. Some saved targets retain only their original machine code.
        let original = field("OriginalMachCode");
        let derived = field("DerivationMachCode");
        if !original.is_empty() && !derived.is_empty() && !original.eq_ignore_ascii_case(&derived) {
            return Err("The original machine and the base machine disagree. Export the selected target again.".into());
        }
        let base = if original.is_empty() { derived } else { original };
        let source = bpf::cam_xml(bytes)?;
        let cam_digest = digest(source.as_bytes());
        let root = tubecam::parse_xml(&source)?;
        drop(source);
        let mut cam = tubecam::from_root(&root, &id, &base)?;
        // Snapshot drawing values before applying any machine overrides or offsets.
        let source_index = super::indexes::Source::read(&root, &cam, &id)?;
        let stock_geometry = tubecam::stock::Check::inspect(&root, &cam);
        let raw_type = cam.part_kind;
        let end_index = format!("{slot}.4.0.0");
        if raw_type == 99 && blocks.contains(&end_index) {
            super::endcheck::resolve(&mut cam, &xml(&end_index)?)?;
        }
        let end_check = super::endcheck::Report::saved(&cam, raw_type, &root, bytes);
        let group_origin = offsets::initial::origin(&root);
        drop(root);
        for index in &indexes {
            apply_index(index, &mut cam)?;
        }
        let original_bounds = [cam.x_min_iso, cam.x_max_iso, cam.x_min_geo, cam.x_max_geo];
        // TU350. A saved nest refers to the source paths. Preserve that
        // comparison before per-cut corrections can move an end.
        let source_nesting = (blocks.contains("0.4.0.0") && blocks.contains(super::nesting::BLOCK))
            .then(|| super::nesting::Check::drawing(bytes, &cam, original_bounds));
        let mut initial_offsets = None;
        let offsets = if blocks.contains("0.4.0.0") {
            let raw = bpf::block(bytes, "0.4.0.0")?;
            let table = tubecam::parse_xml(&bpf::xml_text(&raw))?;
            let mut result = offsets::apply(&mut cam, &table)?;
            initial_offsets = offsets::initial::reconstruct(&raw, &table, &cam, &mut result, group_origin);
            result
        } else {
            for index in &indexes {
                if nonzero(index, "OffsetApplied")? || nonzero(index, "OffsetX")? || nonzero(index, "OffsetA")? {
                    return Err("The target reports shifted cuts without a cut offset table. Export the CAM and offsets together.".into());
                }
            }
            offsets::Offsets::default()
        };
        let settings = bpf::block(bytes, &format!("{slot}.2.1.1"))?;
        let settings_digest = digest(&settings);
        let text = std::str::from_utf8(&settings).map(str::to_owned).unwrap_or_else(|_| latin1(&settings));
        let machine = Machine::for_review(&text)?;
        let mut notices = Vec::new();
        if cam.cam_inch {
            notices.push("Inch CAM was converted to mm. The unit conversion and index units have synthetic tests only. Compare an independent inch part before relying on this result (FEATURES TUB-52).".into());
        }
        if offsets.applied {
            notices.push("The part uses per-cut corrections. Inspect the datum, affected cuts and height samples. Only unshifted parts have paired program checks (FEATURES TUB-32).".into());
        }
        if offsets.ignored_turns > 0 {
            notices.push(format!(
                "The table specifies turns on {} non-round cut(s). Only length corrections apply on this section.",
                offsets.ignored_turns
            ));
        }
        for id in ["0.6.0.0".to_string(), format!("{slot}.6.0.0")] {
            if blocks.contains(&id) && !latin1(&bpf::block(bytes, &id)?).trim().is_empty() {
                notices.push(format!(
                    "The source post left messages in block {id}. Check the original part before trusting its outputs."
                ));
            }
        }
        Ok(Self {
            bytes,
            blocks,
            slot,
            cam,
            stock_geometry,
            original_bounds,
            source_nesting,
            end_check,
            source_index,
            offsets,
            initial_offsets,
            machine,
            cam_digest,
            settings_digest,
            notices,
        })
    }

    pub(super) fn has(&self, key: &str) -> bool {
        self.blocks.contains(key)
    }

    pub fn index(&self, key: &str) -> Result<Option<Node>, String> {
        if !self.blocks.contains(key) {
            return Ok(None);
        }
        let index = tubecam::parse_xml(&bpf::xml_text(&bpf::block(self.bytes, key)?))?;
        let mut seen = BTreeSet::new();
        if index.tag != "index" || index.kids.iter().any(|v| !seen.insert(&v.tag)) {
            return Err(format!("Invalid or repeated entries in index {key}."));
        }
        Ok(Some(index))
    }

    pub fn reference(&self, code: u8) -> Result<Option<String>, String> {
        let key = format!("{}.{code}.0.0", self.slot);
        if !self.blocks.contains(&key) {
            return Ok(None);
        }
        Ok(Some(latin1(&bpf::block(self.bytes, &key)?)))
    }
}

/// TU42. A native design borrows the settings and the controller
/// identity only. Do not decode another part's paths or copy its options.
pub fn profile_data(bytes: &[u8], requested: Option<u32>) -> Result<(u32, String, Vec<u8>), String> {
    let slot = slot_number(bytes, requested)?;
    let keys = [format!("{slot}.2.0.0"), format!("{slot}.2.1.0"), format!("{slot}.2.1.1")];
    let mut seen = BTreeSet::new();
    for entry in bpf::entries(bytes)?.into_iter().filter(|e| e.live && keys.contains(&e.id)) {
        if !seen.insert(entry.id) {
            return Err("Repeated LT8 target data. Choose a different settings file.".into());
        }
    }
    let mut family = String::new();
    let mut software = String::new();
    for key in &keys[..2] {
        if !seen.contains(key) {
            continue;
        }
        let index = tubecam::parse_xml(&bpf::xml_text(&bpf::block(bytes, key)?))?;
        if index.tag != "index" || index.children("Family").count() > 1 || index.children("Ver").count() > 1 {
            return Err(format!("Ambiguous target in index {key}."));
        }
        for (name, out) in [("Family", &mut family), ("Ver", &mut software)] {
            if let Some(value) = index.child(name) {
                *out = value.text.trim().to_string();
            }
        }
    }
    if !matches!(family.to_ascii_uppercase().as_str(), "LT8" | "LT8POLLICI") || software.is_empty() {
        return Err("The BPF has no identifiable LT8 target. Select an indexed LT8 part or a machine INI.".into());
    }
    Ok((slot, software, bpf::block(bytes, &keys[2])?))
}
