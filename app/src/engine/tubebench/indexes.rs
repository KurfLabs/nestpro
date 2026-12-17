//! TU41. Compare the part index, the target's calculated fields and
//! all recorded effective part options separately from the five text payloads.
//! Report only field names, never original paths or document identifiers.

use super::{
    input::Input,
    tubecam::{Node, TubeCam},
};
use crate::lt8::Facts;
pub(super) mod rebuild;
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct IndexCheck {
    pub name: &'static str,
    pub block: String,
    pub status: &'static str,
    pub checked: usize,
    pub unchecked: usize,
    pub unrecognized: usize,
    pub missing: Vec<String>,
    pub different: Vec<String>,
    pub error: Option<String>,
}

impl IndexCheck {
    pub fn reason(&self) -> String {
        let fields = self.missing.iter().chain(&self.different).cloned().collect::<Vec<_>>().join(", ");
        let detail = [fields.as_str(), self.error.as_deref().unwrap_or_default()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(". ");
        format!("{} {} {}", self.name, self.status, detail).trim().into()
    }
}

// TU192. The values in these scalar records identify the source file
// or describe the run. The compact-package check makes no claim about
// those values. An unknown tag, even with the same prefix, needs review.
fn provenance(index: &str, item: &Node) -> bool {
    if !item.kids.is_empty() || !item.attrs.is_empty() {
        return false;
    }
    let key = item.tag.as_str();
    match index {
        "part_index" => matches!(key, "SourceFile" | "CreationTime" | "UpgradedVersion" | "GUID"),
        "machine_index" => matches!(
            key,
            "P.P.MachineHostName"
                | "P.P.UserName"
                | "P.P.FileName"
                | "P.P.Version"
                | "P.P.Arguments"
                | "P.P.Comments"
                | "P.P.ConfigFile"
                | "P.P.MsgSetup"
                | "P.P.Rebuilt"
                | "P.P.ElaborationTime"
                | "P.P.Parent.0.FileName"
                | "P.P.Parent.0.Version"
                | "P.P.Parent.1.FileName"
                | "P.P.Parent.1.Version"
                | "P.P.bDisabilita_popup"
                | "P.P.silentPV"
                | "P.P.dMsgTimerTime"
                | "P.P.bDisableWaitingPicture"
                | "P.P.bDisableOpenFileDialog"
        ),
        _ => false,
    }
}

#[derive(Clone)]
enum Expected {
    Text(String),
    Number(f64, f64),
}
use Expected::*;

#[derive(Clone)]
struct Fields(Vec<(String, Expected)>);

impl Fields {
    fn text(&mut self, key: &str, value: &str) {
        self.0.push((key.to_string(), Text(value.trim().to_owned())));
    }
    fn number(&mut self, key: &str, value: f64, tolerance: f64) {
        self.0.push((key.to_string(), Number(value, tolerance)));
    }
    fn count(&mut self, key: &str, value: usize) {
        self.number(key, value as f64, 0.0);
    }

    fn compare(self, input: &Input<'_>, block: String, name: &'static str) -> IndexCheck {
        let mut check = IndexCheck { name, block, ..Default::default() };
        if self.0.is_empty() {
            check.status = "not_applicable";
            return check;
        }
        let index = match input.index(&check.block) {
            Ok(Some(index)) => index,
            Ok(None) => {
                check.status = "missing";
                return check;
            }
            Err(e) => {
                check.status = "unreadable";
                check.error = Some(e);
                return check;
            }
        };
        let keys: std::collections::BTreeSet<_> = self.0.iter().map(|(k, _)| k.as_str()).collect();
        for item in &index.kids {
            if !keys.contains(item.tag.as_str()) {
                check.unchecked += 1;
                if !provenance(name, item) {
                    check.unrecognized += 1;
                }
            }
        }
        // TU60. Every effective option belongs to the rebuilt set.
        if name == "effective_options" && check.unchecked > 0 {
            check.error = Some(format!(
                "{} unexpected effective option field(s). Check the version and selected machine.",
                check.unchecked
            ));
        }
        for (key, expected) in self.0 {
            let Some(n) = index.child(&key) else {
                check.missing.push(key);
                continue;
            };
            let actual = n.text.trim();
            let matches = n.kids.is_empty()
                && n.attrs.is_empty()
                && match expected {
                    Text(v) => actual == v,
                    Number(v, tol) => actual.parse::<f64>().is_ok_and(|a| a.is_finite() && (a - v).abs() <= tol),
                };
            check.checked += 1;
            if !matches {
                check.different.push(key);
            }
        }
        check.status = if !check.missing.is_empty() {
            "incomplete"
        } else if !check.different.is_empty() {
            "different"
        } else if check.error.is_some() {
            "unexpected"
        } else {
            "match"
        };
        check
    }
}

/// TU190. Only the expected fields are held here. In particular, no
/// document path or machine description goes into the report.
pub(super) struct Source {
    part: Fields,
    target: Fields,
}

impl Source {
    pub(super) fn read(root: &Node, cam: &TubeCam, target_code: &str) -> Result<Self, String> {
        let mut part = Fields(Vec::new());
        let mut target = Fields(Vec::new());
        fn numeric(raw: &str, tag: &str) -> Result<f64, String> {
            raw.trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or_else(|| format!("Invalid CAM value for {tag}. Export the part again."))
        }
        fn elements(n: &Node) -> usize {
            1 + n.kids.iter().map(elements).sum::<usize>()
        }
        // TL235. Keep values in the original drawing exchange units.
        for (key, path) in [("CAM", "sw"), ("CAM_ver", "versione_sw"), ("PathDoc", "path_doc")] {
            if let Some(node) = root.at(path) {
                part.text(key, &node.text);
            }
        }
        for (key, path, tol) in [
            ("CtrlMode", "control_mode", 0.0),
            ("SecID", "info_tubo/sezione/id_sez", 0.0),
            ("SecArea", "info_tubo/sezione/superficie", 0.00001),
            ("Volume", "info_pezzo/volume", 0.00001),
            ("CommonCut", "info_pezzo/irc_dx/irc_flag", 0.0),
        ] {
            if let Some(n) = root.at(path) {
                part.number(key, numeric(&n.text, key)?, tol);
            }
        }
        if let Some(centre) = root.at("info_pezzo/baricentro") {
            for (key, axis) in [("MassCenterX", "x"), ("MassCenterY", "y"), ("MassCenterZ", "z")] {
                part.number(key, numeric(centre.attr(axis).unwrap_or(""), key)?, 0.00001);
            }
        }
        if let Some(segments) = root.at("info_pezzo/tratti_tubo") {
            let count = segments.children("tratto_tubo").count();
            if segments.attr("n").is_some_and(|n| n.trim().parse::<usize>() != Ok(count))
                || count != segments.kids.len()
            {
                return Err("The number of tube segments disagrees with the CAM drawing. Export the part again.".into());
            }
            part.count("BendNum", count);
        }
        // TL236. Count intermediate trims once, at the first occurrence
        // of a positive trim identifier, even when several cuts share it.
        let mut trims = std::collections::BTreeSet::new();
        part.count(
            "IntTrimNum",
            cam.contours
                .iter()
                .filter(|c| c.trim_kind != 0 && c.trim_id > 0 && trims.insert(c.trim_id) && c.trim_kind == 3)
                .count(),
        );
        part.count("TagNum", elements(root));
        part.count("PierceNum", cam.contours.len());
        // TU191. This comparison covers ordinary part programs. Reversal
        // of a placement during nesting is a separate property.
        part.count("Inversion", 0);
        part.count("OriginalMachineNum", cam.source_machines);
        let machines = root.at("info_pezzo/macchine").ok_or("Missing CAM machine list.")?;
        for (i, m) in machines.children("macchina_valida").enumerate() {
            let code = m.attr("id").unwrap_or("").trim();
            let selected = code.eq_ignore_ascii_case(&cam.machine_id);
            // TL237. A separate target may deliberately override the
            // family, version, description and options of its base.
            let direct = selected && (target_code.is_empty() || target_code.eq_ignore_ascii_case(code));
            if selected {
                target.text("OriginalMachCode", code);
            }
            for (key, path) in [("MachCode", ""), ("Family", "famiglia"), ("Desc", "descrizione"), ("Ver", "versione")]
            {
                let value = if path.is_empty() {
                    code.to_string()
                } else {
                    let Some(child) = m.child(path) else { continue };
                    child.text.trim().to_string()
                };
                part.text(&format!("{key}_{}", i + 1), &value);
                if direct {
                    let actual = if key == "Ver" { value.strip_prefix(['V', 'v']).unwrap_or(&value) } else { &value };
                    target.text(key, actual);
                }
            }
            if direct {
                for (id, raw) in &cam.part_options {
                    if matches!(id, 11 | 18 | 33 | 39 | 48) {
                        let key = format!("Opt_{id}");
                        if let Some(n) = raw.trim().parse::<f64>().ok().filter(|n| n.is_finite()) {
                            target.number(&key, n, 0.0);
                        } else {
                            target.text(&key, raw);
                        }
                    }
                }
            }
        }
        Ok(Self { part, target })
    }
}

fn part(input: &Input<'_>) -> Fields {
    let cam = &input.cam;
    let [lo, hi, lo_geo, hi_geo] = input.original_bounds;
    let mut fields = input.source_index.part.clone();
    fields.text("Unit", if cam.cam_inch { "in" } else { "mm" });
    fields.text("UnitCAD", if cam.cad_inch { "in" } else { "mm" });
    fields.text("Material", &cam.material);
    for (k, s) in [("GUID_CAM", &cam.guid_cam), ("GUID_Doc", &cam.guid_doc)] {
        if !s.is_empty() {
            fields.text(k, s);
        }
    }
    for (k, n) in
        [("SecType", cam.section), ("PartType", cam.part_kind), ("Trim1", cam.end_right), ("Trim2", cam.end_left)]
    {
        fields.number(k, n as f64, 0.0);
    }
    for (k, n) in [
        ("DimX", cam.dim_x),
        ("DimY", cam.dim_y),
        ("Thick", cam.wall),
        ("Thick2", cam.second_wall),
        ("Radius", cam.corner_r),
        ("Radius2", cam.corner_r1),
        ("Radius3", cam.corner_r2),
        ("XMin", lo),
        ("XMax", hi),
        ("XGeoMin", lo_geo),
        ("XGeoMax", hi_geo),
        ("DrawLen", cam.length),
        ("CutLen", cam.contours.iter().map(|c| c.len).sum()),
    ] {
        fields.number(k, n / cam.source_scale(), 0.00001);
    }
    // TL47, TU53. The post writes tolerances after the unit conversion.
    for (k, n) in
        [("MaxTilt", cam.cone_max), ("toll_lin", cam.tol_lin), ("toll_ang", cam.tol_ang), ("toll_prec", cam.tol_prec)]
    {
        fields.number(k, n, 0.00001);
    }
    // The index and exchange angles have different decimal precision.
    for (k, n) in
        [("ang_xz_max", cam.xz_max), ("ang_xz_min", cam.xz_min), ("ang_yz_max", cam.yz_max), ("ang_yz_min", cam.yz_min)]
    {
        fields.number(k, n, 0.00050001);
    }
    fields.count("MachineNum", cam.source_machines);
    fields.count("GeoNum", cam.contours.len());
    fields.count("MoveNum", cam.rapids.len());
    fields.count("FaceNum", cam.contours.iter().map(|c| c.faces.len()).sum());
    fields.count("PointNum", cam.source_points);
    let [standard, optional] = cam.joint_counts();
    fields.count("MJointNum", standard);
    fields.count("MJointOptNum", optional);
    fields
}

fn target(input: &Input<'_>, f: &Facts) -> Fields {
    let mut fields = input.source_index.target.clone();
    fields.count("OffsetApplied", usize::from(input.offsets.applied));
    fields.number("OffsetX", input.offsets.x_mm, 1e-9);
    fields.number("OffsetA", input.offsets.a_deg, 1e-9);
    let list = |rows: &[i64]| rows.iter().map(i64::to_string).collect::<Vec<_>>().join(";");
    fields.text("parameters", &list(&f.rows));
    if !f.stock_trim_program {
        fields.text("rectParameters", &list(&f.trim_rows));
    }
    fields.count("CroppingCutsNumber", f.intermediate_unloads.len());
    for key in ["LabelsNumber", "AccuracyGeoNum"] {
        fields.count(key, 0);
    }
    let b = &f.bounds;
    for (key, value) in [
        ("SpindleShift", b.spindle_shift),
        ("TiltBound", b.tilt_bound),
        ("ScrpAntMinGeoX", b.scrap_min_geometry),
        ("ScrpAntMinShfX", b.scrap_min_shift),
        ("dStretchGeosLength", f.stretch),
        ("dTrcOffset", f.trc_offset),
    ] {
        fields.number(key, value, 1e-9);
    }
    fields.count("bTrcOn", usize::from(f.trc_on));
    fields
}

fn effective(input: &Input<'_>, f: &Facts) -> Fields {
    if !input.has(&format!("{}.2.1.2", input.slot))
        && input.cam.part_options.is_empty()
        && input.machine.hardware() == (0, 0, 0)
    {
        return Fields(Vec::new());
    }
    option_fields(f)
}

fn option_fields(f: &Facts) -> Fields {
    use crate::lt8::options::Value;
    let mut fields = Fields(Vec::new());
    for (&id, value) in &f.option_values {
        let key = format!("Opt_{id}");
        match value {
            // TL191. Standard auxiliary programs reset face mode.
            Value::Number(_) if id == 48 && !f.trim_rows.is_empty() => fields.number(&key, 1.0, 0.0),
            Value::Number(n) => fields.number(&key, *n, 0.00000000051),
            Value::Text(text) => fields.text(&key, text),
        }
    }
    fields
}

pub(super) fn compare(input: &Input<'_>, facts: &Facts) -> Vec<IndexCheck> {
    vec![
        part(input).compare(input, "0.2.0.0".into(), "part_index"),
        target(input, facts).compare(input, format!("{}.2.0.0", input.slot), "machine_index"),
        effective(input, facts).compare(input, format!("{}.2.1.2", input.slot), "effective_options"),
    ]
}

#[cfg(test)]
pub(super) fn mock_indexes(input: &Input<'_>, facts: &Facts) -> [String; 3] {
    fn xml(fields: Fields) -> String {
        let mut s = String::from("<index>");
        for (k, v) in fields.0 {
            let t = match v {
                Text(s) => s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"),
                Number(n, _) => n.to_string(),
            };
            s.push_str(&format!("<{k}>{t}</{k}>"));
        }
        s + "</index>"
    }
    [xml(part(input)), xml(target(input, facts)), xml(effective(input, facts))]
}

#[test]
fn count_intermediate_trims_by_group_and_check_advertised_segments() {
    use super::{demo, tubecam};
    let xml = demo::two_holes()
        .replace("<info_geo>", "<info_geo><rifilo><tipo_rifilo>3</tipo_rifilo><id_rifilo>9</id_rifilo></rifilo>");
    for (cam, expected) in [
        (xml.clone(), 1.),
        (xml.replacen("<id_rifilo>9", "<id_rifilo>7", 1), 2.),
        (xml.replacen("<tipo_rifilo>3", "<tipo_rifilo>2", 1), 0.),
        (xml.replace("<id_rifilo>9", "<id_rifilo>0"), 0.),
    ] {
        let root = tubecam::parse_xml(&cam).unwrap();
        let c = tubecam::from_root(&root, "", "").unwrap();
        let fields = Source::read(&root, &c, "").unwrap().part;
        assert!(fields.0.iter().any(|(k, v)| k == "IntTrimNum" && matches!(v,Number(n,_) if *n==expected)));
    }
    for bad in [
        r#"<tratti_tubo n="2"><tratto_tubo/></tratti_tubo>"#,
        r#"<baricentro x="1" y="NaN" z="3"/>"#,
        "<volume>bad</volume>",
    ] {
        let root = tubecam::parse_xml(&xml.replace("<info_pezzo>", &format!("<info_pezzo>{bad}"))).unwrap();
        let c = tubecam::from_root(&root, "", "").unwrap();
        assert!(Source::read(&root, &c, "").is_err(), "{bad}");
    }
}
