//! TL154–TL168 and TU40. Resolve the target once for both the controller
//! text and the head/steady-rest calculations. Review limits are separate
//! from the tests that stop the post.

use super::{Machine, TubeCam, num3, round_to};
mod inputs;
mod tools;
pub(crate) use tools::{Tables as ToolTables, Row as ToolRow};
pub(crate) use inputs::{Applied, Catalogue, Selection};
use std::collections::BTreeSet;

type Revision = (u32, u32, u32);
const PARAMETERS: &str = "Parameters";
const HARDWARE: &str = "hardware";

fn revision(s: &str) -> Option<Revision> {
    let mut fields = s.trim().split('.');
    let mut next = || {
        let field = fields.next()?;
        if field.len() != 2 || !field.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        field.parse::<u32>().ok()
    };
    let rev = (next()?, next()?, next()?);
    fields.next().is_none().then_some(rev)
}

// TU40. Never substitute zero into a malformed version and then write
// the wrong dialect. Some targets append a head designation.
pub(super) fn software(cam: &TubeCam) -> Result<String, String> {
    let value = cam.machine_version.trim().to_ascii_uppercase();
    let ver = match value.strip_suffix("TILT") {
        Some(prefix) => prefix.strip_suffix([' ', '-', '_']).unwrap_or(prefix),
        None => &value,
    };
    let ver = ver.strip_prefix('V').unwrap_or(ver);
    if ver.len() != 8 || !matches!(revision(ver), Some((2, 1, _))) {
        return Err(format!(
            "LT8 software {} is unsupported. Select a target with a valid version for 02.01 only (FEATURES TUB-32).",
            cam.machine_version.trim()
        ));
    }
    Ok(ver.into())
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Enabled(Option<BTreeSet<u32>>);

impl Enabled {
    pub fn has(&self, id: u32) -> bool {
        self.0.as_ref().is_none_or(|ids| ids.contains(&id))
    }
}

pub(crate) struct Target {
    pub part: Enabled,
    pub geo: Enabled,
    pub crops: Vec<usize>,
    pub face: Enabled,
    pub tilt: bool,
    pub cuts_3d: bool,
    pub nozzle: f64,
    pub extension: f64,
    pub head_code: i64,
    pub nozzle_code: Option<i64>,
    pub extension_code: Option<i64>,
    pub legacy_nozzle: Option<i64>,
    pub legacy_extension: Option<i64>,
    pub notices: Vec<String>,
    pub setting_check: Applied,
    pub rapid: super::rapid::Report,
}

pub(super) fn material(cam: &TubeCam) -> &str {
    if cam.material.to_ascii_lowercase().contains("fe") { "Fe" } else { cam.material.trim() }
}

fn diameter(cam: &TubeCam) -> f64 {
    2.0 * cam.envelope.iter().enumerate().map(|(i, &v)| v - i as f64 * 1e-14).fold(0.0, f64::max)
}

fn code(cam: &TubeCam, id: u32) -> Result<Option<i64>, String> {
    let Some(text) = cam.option(id) else { return Ok(None) };
    let value = text
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .ok_or_else(|| format!("Invalid part option {id}. Select a numeric code."))?;
    if value == -999.0 { Ok(None) } else { Ok(Some(value.round_ties_even() as i64)) }
}

impl Machine {
    pub(crate) fn hardware(&self) -> Revision {
        self.required(PARAMETERS, "sHWCam").ok().and_then(revision).unwrap_or_default()
    }

    fn required(&self, section: &str, key: &str) -> Result<&str, String> {
        self.text(section, key)
            .map(|s| s.split(';').next().unwrap_or("").trim())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("Missing [{section}] {key}. Supply the complete LT8 settings for this target."))
    }

    fn number(&self, section: &str, key: &str) -> Result<f64, String> {
        let v = self.required(section, key)?;
        if v.contains(',') {
            return Err(format!(
                "Ambiguous [{section}] {key}. Use a decimal point. A comma can be dropped by the LT8 settings reader."
            ));
        }
        // TU372. Reject input whose value would change during filtering.
        if v.bytes().all(|ch| matches!(ch, b'0'..=b'9' | b'+' | b'-' | b'.'))
            && let Ok(x) = v.parse::<f64>()
            && x.is_finite()
        {
            return Ok(x);
        }
        Err(format!("Invalid [{section}] {key}. Supply one finite number, using a point for decimals."))
    }

    fn count(&self, section: &str, key: &str, default: i64, maximum: i64) -> Result<i64, String> {
        let n = match self.text(section, key) {
            Some(_) => self.number(section, key)?.round_ties_even() as i64,
            None => default,
        };
        if !(0..=maximum).contains(&n) {
            return Err(format!("Invalid or unsupported [{section}] {key} count {n}. Check the target settings."));
        }
        Ok(n)
    }

    fn enabled(&self, section: &str) -> Result<Enabled, String> {
        if self.hardware() <= (1, 0, 0) {
            return Ok(Enabled((section == "CAMPartOptions").then(BTreeSet::new)));
        }
        if self.number(section, "iOptNumber")? == -999.0 {
            return Ok(Enabled(None));
        }
        let n = self.count(section, "iOptNumber", 0, 1000)?;
        let mut ids = BTreeSet::new();
        for i in 0..n {
            let key = format!("Opt({i})");
            let value = self.required(section, &key)?.to_ascii_lowercase();
            let id = value
                .strip_prefix("opt_")
                .unwrap_or(&value)
                .trim()
                .parse::<u32>()
                .map_err(|_| format!("Invalid [{section}] {key}. Supply the option number."))?;
            if !ids.insert(id) {
                return Err(format!("Repeated option {id} in [{section}]. Choose one settings entry per option."));
            }
        }
        Ok(Enabled(Some(ids)))
    }

    /// TU40. Every imported target must identify its head and rest.
    /// A missing or ambiguous value would change more than one output.
    pub(crate) fn for_review(text: &str) -> Result<Self, String> {
        let machine = Self::from_ini(text.trim_start_matches('\u{feff}'));
        let mut seen = BTreeSet::new();
        for (section, key, _) in &machine.keys {
            if !seen.insert((section.to_ascii_lowercase(), key.to_ascii_lowercase())) {
                return Err(format!("Repeated [{section}] {key}. Select one complete LT8 configuration."));
            }
        }
        if machine.text(PARAMETERS, "FamilyName").is_some()
            && !matches!(
                machine.required(PARAMETERS, "FamilyName")?.to_ascii_uppercase().as_str(),
                "LT8" | "LT8POLLICI"
            )
        {
            return Err("These settings belong to a different machine family. Choose an LT8 target.".into());
        }
        machine.optional_inputs()?;
        let mode = machine.required(HARDWARE, "b2D3DValue")?.to_ascii_lowercase();
        if !matches!(mode.as_str(), "true" | "false")
            && !matches!(machine.number(HARDWARE, "b2D3DValue"), Ok(0.0 | 1.0))
        {
            return Err("Invalid LT8 head mode. Check b2D3DValue in the target settings.".into());
        }
        if machine.number(HARDWARE, "dDist_testa_lunetta")? <= 0. {
            return Err(
                "Invalid head-to-rest distance. Supply a positive dDist_testa_lunetta in the LT8 settings.".into()
            );
        }
        machine.check_hardware()?;
        Ok(machine)
    }

    pub(crate) fn materials(&self) -> Result<Vec<String>, String> {
        if self.hardware() <= (1, 1, 0) {
            return Ok(["AL", "FE", "AISI", "CU", "CUZN"].into_iter().map(String::from).collect());
        }
        self.required(PARAMETERS, "iNumMaterials")?;
        let n = self.count(PARAMETERS, "iNumMaterials", 0, 1000)?;
        (0..n).map(|i| self.required(PARAMETERS, &format!("sMaterialCode({i})")).map(str::to_ascii_uppercase)).collect()
    }

    fn check_stock(&self, cam: &TubeCam) -> Result<(), String> {
        let stock = material(cam).to_ascii_uppercase();
        if !self.materials()?.contains(&stock) {
            return Err(format!(
                "Material '{}' isn't listed for this LT8. Choose a supported material code.",
                cam.material
            ));
        }
        let section = if cam.section == 66 { 6 } else { cam.section };
        let count = self.count(PARAMETERS, "iNumSections", 0, 1000)?;
        let mut allowed = count == 0;
        for i in 0..count {
            allowed |= self.number(PARAMETERS, &format!("iSectionCode({i})"))?.round_ties_even() as i64 == section;
        }
        if !allowed {
            return Err(format!(
                "Section {section} isn't enabled in these LT8 settings. Choose another section or target."
            ));
        }
        let diameter = diameter(cam);
        let limit = self.num(PARAMETERS, "dDiagonaleSezioneMassima", 280.0);
        if diameter > limit {
            return Err(format!("Section diameter {} mm exceeds the LT8 limit of {} mm.", num3(diameter), num3(limit)));
        }
        if cam.x_min_iso < -0.001 {
            return Err("the part starts before the bar's end (X below 0)".into());
        }
        Ok(())
    }

    // TL168, TL339. The selection reads codes only through a match.
    // The table check separately reads *all* listed lengths.
    fn select_tool(&self, code: Option<i64>, nozzle: bool, enabled: bool) -> Result<Selection, String> {
        let (count, index, length) = if nozzle { inputs::NOZZLE } else { inputs::EXTENSION };
        let n = self.count(HARDWARE, count, 1, 1000)?;
        let versioned = self.text(PARAMETERS, "sHWCam").is_some();
        let first_code = !nozzle || self.hardware() > (0, 0, 0);
        let mut slot = 0;
        let mut chosen = code;
        let mut basis = if code.is_none() { if enabled { "default" } else { "disabled" } } else { "single" };
        let mut read = 0;
        if n == 0
            && let Some(id) = code
        {
            if nozzle {
                return Err(format!("No nozzles are listed for requested code {id}. Check the target table."));
            }
            return Ok(Selection {
                requested: code,
                code,
                row: None,
                entries: 0,
                length_mm: 0.,
                basis: "unlisted",
                codes_checked: 0,
            });
        }
        if let Some(id) = code.filter(|_| n > 1) {
            if !first_code {
                slot = id;
                basis = "position";
                if slot < 0 || slot >= n {
                    return Err(format!("Nozzle position {id} is outside the installed table."));
                }
            } else {
                let mut found = false;
                for i in 0..n {
                    read += 1;
                    if self.number(HARDWARE, &format!("{index}({i})"))? == id as f64 {
                        found = true;
                        slot = i;
                        basis = "matched";
                        break;
                    }
                }
                if !found {
                    if !nozzle {
                        return Err(format!(
                            "Focal extension {id} is unavailable. Select a code listed in the LT8 settings."
                        ));
                    }
                    basis = "fallback";
                    chosen = None;
                }
            }
        }
        let key = format!("{length}({slot})");
        let len = if self.text(HARDWARE, count).is_some() || self.text(HARDWARE, &key).is_some() {
            self.number(HARDWARE, &key)?
        } else {
            basis = "estimated";
            if nozzle { 18. } else { 0. }
        };
        if len < 0. {
            return Err(format!("Invalid length for {key}. Check the LT8 settings."));
        }
        let active = match chosen {
            Some(id) => Some(id),
            None if n > 0 && first_code && (enabled || basis == "fallback") => {
                let key = format!("{index}(0)");
                if versioned || self.text(HARDWARE, &key).is_some() {
                    read = read.max(1);
                    Some(self.number(HARDWARE, &key)?.round_ties_even() as i64)
                } else {
                    Some(0)
                }
            }
            None if enabled && n > 0 => Some(self.int(HARDWARE, &format!("{index}(0)"), 0)),
            None => None,
        };
        Ok(Selection {
            requested: code,
            code: active,
            row: (n > 0).then_some((slot + 1) as usize),
            entries: n as usize,
            length_mm: len,
            basis,
            codes_checked: read,
        })
    }
    #[cfg(test)]
    pub(super) fn tool(&self, code: Option<i64>, nozzle: bool) -> Result<(i64, f64), String> {
        let row = self.select_tool(code, nozzle, true)?;
        Ok((row.code.unwrap_or_default(), row.length_mm))
    }

    pub(crate) fn target(&self, cam: &TubeCam) -> Result<Target, String> {
        software(cam)?;
        super::options::validate(cam)?;
        if !matches!(cam.machine_family.trim().to_ascii_uppercase().as_str(), "LT8" | "LT8POLLICI") {
            return Err(format!("The part targets '{}'. Select the LT8.", cam.machine_family));
        }
        let mut required = self.check_hardware()?;
        self.check_stock(cam)?;
        let part = self.enabled("CAMPartOptions")?;
        let geo = self.enabled("CAMGeoOptions")?;
        let face = self.enabled("CAMFaceOptions")?;
        let tilt = self.tilts() || cam.machine_version.to_ascii_uppercase().contains("TILT");
        let cuts_3d = tilt && !self.flag(PARAMETERS, "NoTilt", false);
        let tolerance = self.num(PARAMETERS, "dTolleranzaAngolareTilt", 0.5);
        let max_xz = cam.xz_max.abs().max(cam.xz_min.abs());
        let limit = self.num(PARAMETERS, "dAng_B3_max", 45.0);
        if !cuts_3d && max_xz > tolerance {
            return Err(format!("This LT8 target has 3D cutting disabled. The part needs {}° of tilt.", num3(max_xz)));
        }
        if round_to(max_xz, 1) > limit {
            return Err(format!("Part tilt {}° exceeds the LT8 limit of {}°.", num3(max_xz), num3(limit)));
        }
        let mut notices = Vec::new();
        let mut longest = 0.0_f64;
        let unloaders = self.count(HARDWARE, "iNumScarichi", 0, 1000)?;
        for i in 0..unloaders {
            longest = longest.max(self.number(HARDWARE, &format!("dLunghezzaScarico({i})"))?);
        }
        if unloaders > 0 && cam.x_max_iso - cam.x_min_iso > longest {
            notices.push(format!("The part exceeds the longest unload position of {} mm.", num3(longest)));
        }
        let sr = cam
            .contours
            .iter()
            .flat_map(|c| &c.faces)
            .filter(|f| !matches!(f.kind, 4 | 24))
            .map(|f| f.cone_sr_max)
            .fold(0.0, f64::max);
        let limit = self.num(PARAMETERS, "dAng_SR_Max", 45.0);
        if round_to(sr, 2) > limit {
            notices.push(format!("Reprojected angle {}° exceeds {}°.", num3(sr), num3(limit)));
        }
        let crops = super::crop::read(cam, &geo)?;
        for (i, c) in cam.contours.iter().enumerate() {
            if c.option(46).is_some_and(|v| v != 0.0) {
                return Err(format!("Cut {} requests mechanical operations unavailable on LT8 software 02.01.", i + 1));
            }
        }
        let mut nozzle_code = code(cam, 49)?;
        let mut legacy_nozzle = code(cam, 10)?;
        let request = nozzle_code.or(legacy_nozzle.filter(|_| part.has(10)));
        let selection = self.select_tool(request, true, part.has(10) || part.has(49))?;
        let (active_nozzle, nozzle) = (selection.code.unwrap_or_default(), selection.length_mm);
        if selection.basis == "fallback" {
            notices.push(format!("Requested nozzle code {} is not listed. The LT8 falls back to the first row, code {active_nozzle}. Confirm the tool and length.",request.unwrap_or_default()));
        }
        if request.is_none() {
            if part.has(10) {
                legacy_nozzle = Some(active_nozzle);
            }
            if part.has(49) {
                nozzle_code = Some(active_nozzle);
            }
        } else if request != Some(active_nozzle) {
            nozzle_code = Some(active_nozzle);
        }
        let mut head = code(cam, 50)?;
        let mut legacy = code(cam, 31)?;
        let choice = head.or(legacy.filter(|_| part.has(31)));
        let lens = self.select_tool(choice, false, part.has(31) || part.has(50))?;
        let (active, extension) = (lens.code.unwrap_or_default(), lens.length_mm);
        if choice.is_none() {
            if part.has(50) {
                head = Some(active);
            }
            if part.has(31) {
                legacy = Some(active);
            }
        }
        let head_code = head.unwrap_or_else(|| legacy.filter(|&n| n > 2).map_or(0, |n| n - 2));
        let revision = self.revision_text();
        let tolerance_inputs = if matches!(cam.part_kind, 100 | 101) {
            0
        } else {
            [cam.tol_prec, cam.tol_ang, cam.tol_lin].into_iter().filter(|&n| n <= 0.).count()
        };
        // A missing trim input is reported on that output. Preserve the
        // main comparison so a user can diagnose the auxiliary independently.
        let trim_ready = tolerance_inputs == 0 || self.check_trim_inputs(cam).is_ok();
        if revision.is_some() {
            required.hardware += selection.codes_checked + lens.codes_checked;
            if trim_ready {
                required.parameters += tolerance_inputs;
            }
        }
        let status = if revision.is_none() {
            "unversioned"
        } else if !trim_ready {
            "trim incomplete"
        } else if selection.entries == 0 || lens.entries == 0 {
            "empty tool table"
        } else {
            "checked"
        };
        let head_body = if status == "checked" && selection.basis != "fallback" {
            let nodes = crate::lt8calc::head_nodes(self, selection.length_mm, lens.length_mm);
            crate::engine::tube::head::Assembly::body(nodes[0].1, &nodes[1..])
        } else {
            None
        };
        let setting_check = Applied {
            head_body,
            status,
            revision,
            checked: required.count(),
            required,
            supplied: self.keys.len(),
            tolerance_inputs,
            head_configuration: head_code,
            nozzle: selection,
            extension: lens,
            unload_positions: unloaders as usize,
            longest_unload_mm: (unloaders > 0).then_some(longest),
            tilt_head: tilt,
            cutting_3d: cuts_3d,
            max_tilt_deg: self.num(PARAMETERS, "dAng_B3_max", 45.),
            section_diameter_mm: diameter(cam),
            diameter_limit_mm: self.num(PARAMETERS, "dDiagonaleSezioneMassima", 280.),
            head_to_rest_mm: self.num(HARDWARE, "dDist_testa_lunetta", 83.1),
            point_decimals: self.point_dec(),
            vector_decimals: self.vector_dec(),
        };
        Ok(Target {
            setting_check,
            part,
            geo,
            crops,
            face,
            tilt,
            cuts_3d,
            nozzle,
            extension,
            head_code,
            nozzle_code,
            extension_code: head,
            legacy_nozzle,
            legacy_extension: legacy,
            rapid: Default::default(),
            notices,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{tubebench::demo, tubecam};
    use crate::lt8::{Settings, main_program, main_with_scrap};

    fn part() -> TubeCam {
        tubecam::from_xml(&demo::cam_xml()).unwrap()
    }

    #[test]
    fn stop_bad_versions_and_stock_before_writing_a_header() {
        let mut cam = part();
        let m = Machine::default();
        for bad in [
            "02.01",
            "02.01.bad",
            "02.01.-1",
            "02.01.00.01",
            "02.02.00",
            "V02.01.00garbage",
            "02.01.00-",
            "2.1.0",
            "02.01.999",
            "VV02.01.00",
            "02.01.00-_TILT",
        ] {
            cam.machine_version = bad.into();
            assert!(main_program(&cam, &m, "x").is_err(), "{bad}");
        }
        cam.machine_version = "v02.01.00 TILT".into();
        cam.machine_family = "lt8pollici".into();
        cam.material = "Fe-1".into();
        let program = main_program(&cam, &m, "x").unwrap();
        assert!(program.contains("MAT_CODE,\"Fe\"") && program.ends_with(";PP8\r\n"));
        cam.material = "Unknown".into();
        assert!(main_program(&cam, &m, "x").unwrap_err().contains("Material"));
        cam.material = "AISI".into();
        let sections = Machine::from_ini("[Parameters]\niNumSections=2\niSectionCode(0)=10\niSectionCode(1)=9");
        assert!(main_program(&cam, &sections, "x").unwrap_err().contains("Section 2"));
        cam.section = 3;
        assert!(main_program(&cam, &m, "x").unwrap_err().contains("Square"));
        cam.section = 2;
        cam.envelope[45] = 140.1;
        assert!(main_program(&cam, &m, "x").unwrap_err().contains("diameter"));
    }

    #[test]
    fn limits_separate_refusals_from_unload_angle_and_travel_notices() {
        let mut cam = part();
        let no_tilt = Machine::from_ini("[hardware]\nb2D3DValue=1\n[Parameters]\nNoTilt=True");
        cam.xz_min = -0.5;
        assert!(main_program(&cam, &no_tilt, "x").unwrap().contains("(OPT_3D,0)"));
        cam.xz_min = -0.51;
        assert!(main_program(&cam, &no_tilt, "x").unwrap_err().contains("3D"));
        let m = Machine::from_ini(
            "[hardware]\nb2D3DValue=1\niNumScarichi=2\ndLunghezzaScarico(0)=175\ndLunghezzaScarico(1)=250\ndMKSmaxZ=43\n[Parameters]\nPredictVersion=DEMO",
        );
        cam.xz_min = -45.06;
        assert!(main_program(&cam, &m, "x").unwrap_err().contains("tilt"));
        cam.xz_min = -45.04;
        cam.contours[0].faces[1].cone_sr_max = 45.01;
        let p = main_with_scrap(&cam, &m, "x").unwrap();
        assert!(p.main.ends_with(";INFO[PredictVersion] = DEMO\r\n"));
        assert!(p.notices.iter().any(|v| v.contains("250 mm")));
        assert!(p.notices.iter().any(|v| v.contains("angle")));
        assert!(p.notices.iter().any(|v| v.contains("upper travel")));
    }

    #[test]
    fn do_not_ignore_requested_operations_or_missing_settings() {
        let mut cam = part();
        for (id, why) in [(23, "unload"), (46, "mechanical")] {
            cam.contours[0].options = vec![(id, "True".into())];
            assert!(main_program(&cam, &Machine::default(), "x").unwrap_err().contains(why));
        }
        for (ini, key) in [
            ("[Parameters]\niNumSections=1", "iSectionCode(0)"),
            ("[Parameters]\nsHWCam=no", "sHWCam"),
            ("[hardware]\niNumScarichi=1", "dLunghezzaScarico(0)"),
            ("[Parameters]\nsHWCam=01.02.00", "dDiagonaleSezioneMassima"),
        ] {
            assert!(main_program(&cam, &Machine::from_ini(ini), "x").unwrap_err().contains(key));
        }
    }

    #[test]
    fn tool_codes_distinguish_zero_disabled_and_missing() {
        let m = Machine::from_ini(
            "[Parameters]\nsHWCam=01.02.00\niLaserType=45\n[hardware]\niNumUgelli=2\niCodiceUgello(0)=15\niCodiceUgello(1)=0\ndLunghUgello(0)=12\ndLunghUgello(1)=20\niNumProlungheFocale=2\niCodiceProlungaFocale(0)=3\niCodiceProlungaFocale(1)=0\ndLunghezzaProlungaFocale(0)=5\ndLunghezzaProlungaFocale(1)=0",
        );
        assert!(!m.fiber());
        assert_eq!(m.tool(None, true).unwrap(), (15, 12.0));
        assert_eq!(m.tool(Some(0), true).unwrap(), (0, 20.0));
        assert_eq!(m.tool(Some(98), true).unwrap(), (15, 12.0));
        assert_eq!(m.tool(Some(0), false).unwrap(), (0, 0.0));
        assert!(m.tool(Some(98), false).unwrap_err().contains("Focal"));
        let old = Machine::from_ini("[hardware]\niNumUgelli=2\ndLunghUgello(0)=12\ndLunghUgello(1)=19");
        assert_eq!(old.tool(Some(1), true).unwrap().1, 19.0);
        let mut cam = part();
        cam.part_options = vec![(49, "-999".into()), (50, "0".into())];
        assert_eq!(code(&cam, 49).unwrap(), None);
        assert_eq!(code(&cam, 50).unwrap(), Some(0));
    }

    #[test]
    fn options_and_compensation_offsets_follow_the_machine_revision() {
        let m = Machine::from_ini(
            "[Parameters]\nsHWCam=01.01.00\ndTRCoffset=-999\ndTRCdisablingShiftLength=-1.25 ; length\niDecimaliPunti=2.5\n[CAMPartOptions]\niOptNumber=1\nOpt(0)=Opt_48\n[CAMGeoOptions]\niOptNumber=-999\n[CAMFaceOptions]\niOptNumber=0",
        );
        assert_eq!(m.point_dec(), 2);
        assert_eq!(Settings::of(&m).trc_len, 1.25);
        let active = m.enabled("CAMPartOptions").unwrap();
        assert!(active.has(48) && !active.has(49));
        assert!(m.enabled("CAMGeoOptions").unwrap().has(49));
        assert!(!m.enabled("CAMFaceOptions").unwrap().has(9));
        let mut cam = part();
        cam.contours[0].options = vec![(23, "1".into())];
        let disabled = Machine::from_ini("[Parameters]\nsHWCam=01.01.00\n[CAMGeoOptions]\niOptNumber=0");
        let check = super::super::crop::read(&cam, &disabled.enabled("CAMGeoOptions").unwrap()).unwrap_err();
        assert!(check.contains("disables contour option 23"), "{check}");
        assert!(!Machine::default().enabled("CAMPartOptions").unwrap().has(48));
        let m = Machine::from_ini("[Parameters]\ndTRCoffset=8.2\n[hardware]\ndOffsetSpostLunetta=1");
        assert_eq!(Settings::of(&m).trc_len, 1.5);
    }
}
