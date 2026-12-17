//! TL286–287. Reconstruct the three single-target indexes in their
//! observed order. Only the explicit source and run properties can
//! come from a stored index. All other values use the regular checks.
use super::{Expected, Facts, Fields, Input, effective, part, provenance, target};
use std::collections::BTreeMap;

const PART: &str = "CAM CAM_ver CtrlMode PathDoc GUID_Doc GUID_CAM Unit UnitCAD SecType SecID DimX DimY Thick Thick2 \
    Radius Radius2 Radius3 SecArea Material MaxTilt PartType XMin XMax XGeoMin XGeoMax DrawLen Volume MassCenterX \
    MassCenterY MassCenterZ Trim1 Trim2 CommonCut Inversion MachineNum GeoNum BendNum IntTrimNum MoveNum FaceNum \
    PointNum PierceNum MJointNum CutLen TagNum SourceFile CreationTime ang_xz_max ang_xz_min ang_yz_max ang_yz_min \
    toll_lin toll_ang toll_prec MJointOptNum UpgradedVersion OriginalMachineNum MachCode_1 Family_1 Desc_1 Ver_1 GUID";
const TARGET: &str = "MachCode Family Desc Ver Opt_48 Opt_39 Opt_33 Opt_18 Opt_11 OriginalMachCode OffsetApplied OffsetX \
    OffsetA CroppingCutsNumber SpindleShift TiltBound ScrpAntMinGeoX ScrpAntMinShfX AccuracyGeoNum parameters \
    LabelsNumber rectParameters dStretchGeosLength dTrcOffset bTrcOn P.P.MachineHostName P.P.UserName P.P.FileName \
    P.P.Version P.P.Arguments P.P.Comments P.P.ConfigFile P.P.MsgSetup P.P.Rebuilt P.P.ElaborationTime P.P.Parent.0.FileName \
    P.P.Parent.0.Version P.P.Parent.1.FileName P.P.Parent.1.Version P.P.bDisabilita_popup P.P.silentPV P.P.dMsgTimerTime \
    P.P.bDisableWaitingPicture P.P.bDisableOpenFileDialog";

fn number(key: &str, n: f64) -> String {
    let places = match key {
        "ang_xz_max" | "ang_xz_min" | "ang_yz_max" | "ang_yz_min" => 3,
        "Volume" => 6,
        _ => 10,
    };
    let text = format!("{n:.places$}");
    let value = text.trim_end_matches('0').trim_end_matches('.');
    if value == "-0" { "0".into() } else { value.into() }
}

pub(in crate::engine::tubebench) struct Index {
    pub id: String,
    pub xml: String,
    pub generated: usize,
    pub retained: usize,
}

type Result<T> = std::result::Result<T, String>;

fn record(input: &Input<'_>, name: &str, id: String, fields: Fields, order: Option<&str>) -> Result<Index> {
    let stored = input.index(&id)?.ok_or_else(|| format!("Missing index {id}."))?;
    render(Some(&stored), name, id, fields, order)
}

// TU595. A new study has no stored history or source index.
// Keep the same field order and number format on both routes.
fn render(stored: Option<&super::Node>, name: &str, id: String, fields: Fields, order: Option<&str>) -> Result<Index> {
    let mut output = Index {
        id,
        generated: fields.0.len(),
        retained: 0,
        xml: "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<index version=\"1.0\">\n".into(),
    };
    let order: Vec<&str> = match order {
        Some(keys) => keys.split_ascii_whitespace().collect(),
        None => fields.0.iter().map(|(key, _)| key.as_str()).collect(),
    };
    let mut values = BTreeMap::new();
    for (key, value) in &fields.0 {
        let value = match value {
            Expected::Text(x) => x.to_owned(),
            Expected::Number(x, _) if x.is_finite() => number(key, *x),
            _ => return Err(format!("Check the value of {key} in {name}.")),
        };
        if values.insert(key.as_str(), value).is_some() {
            return Err(format!("Repeated field {key} in {name}."));
        }
    }
    for n in stored.into_iter().flat_map(|root| &root.kids) {
        if provenance(name, n) {
            output.retained += 1;
            values.insert(n.tag.as_str(), n.text.trim().to_owned());
        }
    }
    for k in order {
        let Some(v) = values.remove(k) else { continue };
        if v.contains(['<', '>', '&']) || v.chars().any(char::is_control) {
            return Err(format!("Unsupported text in {name} field {k}. Check the original export."));
        }
        output.xml.push_str(&format!(" <{k}> {v} </{k}>\n"));
    }
    if !values.is_empty() || stored.is_some_and(|n| output.generated + output.retained != n.kids.len()) {
        return Err(format!("Check the layout and field count of {name} for this release."));
    }
    output.xml.push_str("</index>\n");
    Ok(output)
}

pub(in crate::engine::tubebench) fn prepare(input: &Input<'_>, f: &Facts) -> Result<[Index; 3]> {
    Ok([
        render(None, "part_index", "0.2.0.0".into(), part(input), Some(PART))?,
        render(None, "machine_index", "1.2.0.0".into(), target(input, f), Some(TARGET))?,
        render(None, "effective_options", "1.2.1.2".into(), super::option_fields(f), None)?,
    ])
}

pub(in crate::engine::tubebench) fn build(input: &Input<'_>, f: &Facts) -> Result<[Index; 3]> {
    let slot = input.slot;
    Ok([
        record(input, "part_index", "0.2.0.0".into(), part(input), Some(PART))?,
        record(input, "machine_index", format!("{slot}.2.0.0"), target(input, f), Some(TARGET))?,
        record(input, "effective_options", format!("{slot}.2.1.2"), effective(input, f), None)?,
    ])
}
