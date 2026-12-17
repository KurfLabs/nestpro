//! TL339–344, TU372–376. Resolve the target independently of a
//! particular cutting plan. Table lengths, tool lookup and a part's
//! optional trim inputs have different presence rules.
use super::{HARDWARE, Machine, PARAMETERS, TubeCam, revision};
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Required {
    pub parameters: usize,
    pub hardware: usize,
    pub part_options: usize,
    pub cut_options: usize,
    pub face_options: usize,
}
impl Required {
    pub fn count(&self) -> usize {
        self.parameters + self.hardware + self.part_options + self.cut_options + self.face_options
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Selection {
    pub requested: Option<i64>,
    pub code: Option<i64>,
    pub row: Option<usize>,
    pub entries: usize,
    pub length_mm: f64,
    pub basis: &'static str,
    pub codes_checked: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Applied {
    pub status: &'static str,
    pub revision: Option<String>,
    pub required: Required,
    pub checked: usize,
    pub supplied: usize,
    pub tolerance_inputs: usize,
    pub head_configuration: i64,
    /// TU513. Available only with two or more usable body heights.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_body: Option<crate::engine::tube::head::Assembly>,
    pub nozzle: Selection,
    pub extension: Selection,
    pub unload_positions: usize,
    pub longest_unload_mm: Option<f64>,
    pub tilt_head: bool,
    pub cutting_3d: bool,
    pub max_tilt_deg: f64,
    pub section_diameter_mm: f64,
    pub diameter_limit_mm: f64,
    pub head_to_rest_mm: f64,
    pub point_decimals: i32,
    pub vector_decimals: i32,
}

impl Applied {
    pub fn complete(&self) -> bool {
        self.status == "checked"
    }
    pub fn fallback(&self) -> bool {
        self.nozzle.basis == "fallback"
    }
}

/// TU375. The stock tables are useful before choosing a job, grade
/// or tool. A missing section list applies no additional section filter.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Catalogue {
    pub status: &'static str,
    pub revision: Option<String>,
    pub required: Required,
    pub checked: usize,
    pub supplied: usize,
    pub tilt_head: bool,
    pub cutting_3d: bool,
    pub fibre: bool,
    pub max_tilt_deg: f64,
    pub diameter_limit_mm: f64,
    pub head_to_rest_mm: f64,
    pub point_decimals: i32,
    pub vector_decimals: i32,
    pub materials: Vec<String>,
    pub sections: Vec<i64>,
    pub nozzle_lengths_mm: Vec<f64>,
    pub extension_lengths_mm: Vec<f64>,
    pub unload_lengths_mm: Vec<f64>,
    /// None means no list restriction. An empty set disables the group.
    pub part_options: Option<std::collections::BTreeSet<u32>>,
    pub cut_options: Option<std::collections::BTreeSet<u32>>,
    pub face_options: Option<std::collections::BTreeSet<u32>>,
}

pub(super) const NOZZLE: (&str, &str, &str) = ("iNumUgelli", "iCodiceUgello", "dLunghUgello");
pub(super) const EXTENSION: (&str, &str, &str) =
    ("iNumProlungheFocale", "iCodiceProlungaFocale", "dLunghezzaProlungaFocale");

impl Machine {
    pub(super) fn revision_text(&self) -> Option<String> {
        self.required(PARAMETERS, "sHWCam").ok().map(str::to_string)
    }

    // TU372. The original decoder removes letters and commas before
    // conversion. Do not silently turn a decimal comma into a new size.
    pub(super) fn optional_inputs(&self) -> Result<(), String> {
        for (section, keys) in [
            (
                PARAMETERS,
                &[
                    "iDecimaliPunti",
                    "iDecimaliVersori",
                    "dTRCoffset",
                    "rWeldMinProjectionZ",
                    "dStretchGeosLength",
                    "dLeadOutThreas",
                ][..],
            ),
            (HARDWARE, &["tipoTesta", "dSostMinValue", "dCTemplateRadius", "dVTemplateAngle", "dVTemplateAngle1"][..]),
        ] {
            for &key in keys {
                if self.text(section, key).is_some() {
                    self.number(section, key)?;
                }
            }
        }
        for (section, key) in [
            (HARDWARE, "b2D3DValue"),
            (HARDWARE, "bCentrTemplate"),
            (HARDWARE, "bMechWkUnit"),
            (HARDWARE, "bRivNutsUnit"),
            (PARAMETERS, "DisableScrapRedOnGeo3D"),
            (PARAMETERS, "NoTilt"),
            (PARAMETERS, "bRc"),
            (PARAMETERS, "bConsidera_angoli_nei_parametri_di_taglio"),
        ] {
            if self.text(section, key).is_none() {
                continue;
            }
            let expected = match self.required(section, key)?.to_ascii_lowercase().as_str() {
                "true" => true,
                "false" => false,
                _ => self.number(section, key)? > 0.,
            };
            if self.flag(section, key, false) != expected {
                return Err(format!(
                    "Ambiguous [{section}] {key}. Use a separate comment line and a single switch value."
                ));
            }
        }
        if self.text(PARAMETERS, "bTrcOn").is_some() && !matches!(self.number(PARAMETERS, "bTrcOn")?, 0. | 1.) {
            return Err("Use a numeric 0 or 1 for [Parameters] bTrcOn to confirm the compensation switch.".into());
        }
        Ok(())
    }

    fn lengths(&self, count: &str, base: &str) -> Result<Vec<f64>, String> {
        let n = self.count(HARDWARE, count, 0, 1000)?;
        (0..n)
            .map(|k| {
                let key = format!("{base}({k})");
                let x = self.number(HARDWARE, &key)?;
                if x < 0. {
                    return Err(format!("Negative length in [{HARDWARE}] {key}. Check the complete target table."));
                }
                Ok(x)
            })
            .collect()
    }

    pub(crate) fn catalogue(&self, software: &str) -> Result<Catalogue, String> {
        super::software(&TubeCam { machine_version: software.into(), ..Default::default() })?;
        let required = self.check_hardware()?;
        let revision = self.revision_text();
        let tilt_head = self.tilts() || software.to_ascii_uppercase().contains("TILT");
        let sections = (0..self.count(PARAMETERS, "iNumSections", 0, 1000)?)
            .map(|i| self.number(PARAMETERS, &format!("iSectionCode({i})")).map(|v| v.round_ties_even() as i64))
            .collect::<Result<Vec<_>, String>>()?;
        let materials = self.materials()?;
        if materials.is_empty() {
            return Err("No materials are enabled for this LT8 target.".into());
        }
        let nozzle_lengths_mm = self.lengths(NOZZLE.0, NOZZLE.2)?;
        let extension_lengths_mm = self.lengths(EXTENSION.0, EXTENSION.2)?;
        let status = if revision.is_none() {
            "unversioned"
        } else if nozzle_lengths_mm.is_empty() || extension_lengths_mm.is_empty() {
            "empty tool table"
        } else {
            "checked"
        };
        let mut cut_options = self.enabled("CAMGeoOptions")?.0;
        // TL344. This software disables mechanical work after reading
        // the enabled contour list. Show the resulting listed choices.
        if let Some(options) = cut_options.as_mut() {
            options.remove(&46);
        }
        Ok(Catalogue {
            status,
            revision,
            supplied: self.keys.len(),
            checked: required.count(),
            required,
            tilt_head,
            cutting_3d: tilt_head && !self.flag(PARAMETERS, "NoTilt", false),
            fibre: self.fiber(),
            max_tilt_deg: self.num(PARAMETERS, "dAng_B3_max", 45.),
            diameter_limit_mm: self.num(PARAMETERS, "dDiagonaleSezioneMassima", 280.),
            head_to_rest_mm: self.number(HARDWARE, "dDist_testa_lunetta")?,
            point_decimals: self.point_dec(),
            vector_decimals: self.vector_dec(),
            materials,
            sections,
            nozzle_lengths_mm,
            extension_lengths_mm,
            unload_lengths_mm: self.lengths("iNumScarichi", "dLunghezzaScarico")?,
            part_options: self.enabled("CAMPartOptions")?.0,
            cut_options,
            face_options: self.enabled("CAMFaceOptions")?.0,
        })
    }

    /// TL340. The main path does not demand a trim setting unless
    /// the auxiliary cycle needs it and the drawing cannot supply it.
    pub(in crate::lt8) fn check_trim_inputs(&self, cam: &TubeCam) -> Result<usize, String> {
        let mut checked = 0;
        for (n, key) in [
            (cam.tol_prec, "dTolleranzaCordaCurva"),
            (cam.tol_ang, "dTolleranzaAngolare"),
            (cam.tol_lin, "dTolleranzaLineare"),
        ] {
            if n <= 0. && (self.text(PARAMETERS, "sHWCam").is_some() || self.text(PARAMETERS, key).is_some()) {
                self.number(PARAMETERS, key)?;
                checked += 1;
            }
        }
        Ok(checked)
    }

    // TL163. Versioned settings must supply the checked entries on the
    // active path. Unversioned review examples use the old defaults.
    pub(super) fn check_hardware(&self) -> Result<Required, String> {
        let mut required = Required::default();
        if self.text(PARAMETERS, "sHWCam").is_none() {
            // Older unversioned examples have no claim to a complete
            // installation. Explicit tables still need every length.
            for (count, _, name) in [NOZZLE, EXTENSION] {
                if self.text(HARDWARE, count).is_some() {
                    self.lengths(count, name)?;
                }
            }
            return Ok(required);
        }
        let check = |group: &mut usize, section: &str, key: &str| -> Result<f64, String> {
            let v = self.number(section, key)?;
            *group += 1;
            Ok(v)
        };
        let rev =
            revision(self.required(PARAMETERS, "sHWCam")?).ok_or("Invalid LT8 hardware data version (sHWCam).")?;
        for key in [
            "dDiagonaleSezioneMassima",
            "dTolleranzaAngolareTilt",
            "dAng_B3_max",
            "dAng_SR_Max",
            "dMaggiorazioneIngombroGeo",
            "dMaxDzPtTorsioneEllisse",
            "dOffsetPtMisuraTwistCent",
            "dSoglia_A_OUT_5",
            "dSoglia_SETPAR_6",
            "dRaggiatura_definizione_faccia_piana",
            "dClcMinValue",
            "dClcMaxValue",
            "dNegativeRadiusCoefficientMinValue",
            "dNegativeRadiusCoefficientMaxValue",
            "dMaxFaceRadiusValue",
        ] {
            check(&mut required.parameters, PARAMETERS, key)?;
        }
        for key in [
            "dDist_testa_lunetta",
            "dFinecorsaSwPositivoX1",
            "dOffsetSpostLunetta",
            "dLarghezza_griffe_lunetta",
            "iNumScarichi",
            "dMKSminZ",
            "dMKSmaxZ",
            "iNumNodi",
            "dLunghezza",
            "iNumNodiSpalla",
            "iNumNodiLunetta",
            "iNumUgelli",
            "iNumProlungheFocale",
            "dPosizioneZattaccoFocale",
            "dLaserHeadJointOffset",
        ] {
            check(&mut required.hardware, HARDWARE, key)?;
        }
        self.required(HARDWARE, "b2D3DValue")?;
        required.hardware += 1;
        if !self.flag(PARAMETERS, "DisableScrapRedOnGeo3D", true) {
            for name in ["rScrapMinWithoutScrapRed", "rScrapMinWithScrapRed"] {
                if check(&mut required.hardware, HARDWARE, name)? < 0.0 {
                    return Err(format!("Negative tail allowance in {name}."));
                }
            }
        }
        if rev > (0, 0, 0) {
            check(&mut required.hardware, HARDWARE, "dOffsetTestaLunetta")?;
        }
        if rev > (1, 0, 0) {
            check(&mut required.parameters, PARAMETERS, "dScrapRedMinDisengaged")?;
        }
        if rev > (1, 2, 0) {
            check(&mut required.parameters, PARAMETERS, "iLaserType")?;
        }
        if self.flag(HARDWARE, "bCentrTemplate", false) {
            check(&mut required.hardware, HARDWARE, "rCentrTemplBarMaxDiag")?;
            check(&mut required.hardware, HARDWARE, "rCentrTemplMaxPosX1")?;
        }
        if self.num(PARAMETERS, "dTRCoffset", -999.0) == -999.0 {
            check(&mut required.parameters, PARAMETERS, "dTRCdisablingShiftLength")?;
        }
        for key in ["sWeldPreCleanCicleNumRep", "sWeldPreCleanCicleIndexRep", "sWeldPreCleanCicleDXRep"] {
            self.required(PARAMETERS, key)?;
            required.parameters += 1;
        }
        for (count, start, x, z) in [
            ("iNumNodi", 1, "d_Xnodo", "d_Znodo"),
            ("iNumNodiSpalla", 0, "dXNodoSpalla", "dZNodoSpalla"),
            ("iNumNodiLunetta", 0, "dXNodoLunetta", "dZNodoLunetta"),
            ("iNumNodiScrapR", 0, "dYNodoScrapR", "dZNodoScrapR"),
            ("iNumNodiLunettaScrapR", 0, "dYNodoLunettaScrapR", "dZNodoLunettaScrapR"),
        ] {
            if count.ends_with("ScrapR") && rev <= (1, 1, 0) {
                continue;
            }
            // The three geometry table counts were checked above.
            if count.ends_with("ScrapR") {
                check(&mut required.hardware, HARDWARE, count)?;
            }
            for i in start..self.count(HARDWARE, count, 0, 100)? {
                check(&mut required.hardware, HARDWARE, &format!("{x}({i})"))?;
                check(&mut required.hardware, HARDWARE, &format!("{z}({i})"))?;
            }
        }
        if self.flag(HARDWARE, "bMechWkUnit", false) {
            for name in ["rMwuDisMinPosX1", "rMwuMaxPosX1"] {
                check(&mut required.hardware, HARDWARE, name)?;
            }
        }
        for (quantity, _, length) in [NOZZLE, EXTENSION] {
            required.hardware += self.lengths(quantity, length)?.len();
        }
        required.hardware += self.lengths("iNumScarichi", "dLunghezzaScarico")?.len();
        if rev > (1, 0, 0) {
            for (name, group) in [
                ("CAMPartOptions", &mut required.part_options),
                ("CAMGeoOptions", &mut required.cut_options),
                ("CAMFaceOptions", &mut required.face_options),
            ] {
                *group = 1 + self.enabled(name)?.0.map_or(0, |v| v.len());
            }
        }
        if rev > (1, 1, 0) {
            required.parameters += 1 + self.materials()?.len();
        }
        for i in 0..self.count(PARAMETERS, "iNumSections", 0, 1000)? {
            check(&mut required.parameters, PARAMETERS, &format!("iSectionCode({i})"))?;
        }
        Ok(required)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{tubebench::demo, tubecam, tubelt8::target::DEMO_INI};
    fn piece() -> TubeCam {
        let mut cam = tubecam::from_xml(&demo::cam_xml()).unwrap();
        cam.part_options.clear();
        cam
    }
    fn applied(ini: &str, cam: &TubeCam) -> Result<Applied, String> {
        Machine::for_review(ini)?.target(cam).map(|v| v.setting_check)
    }

    #[test]
    fn every_required_setting_is_checked_including_unused_lengths() {
        let mut cam = piece();
        cam.tol_prec = 0.;
        cam.tol_ang = 0.;
        cam.tol_lin = 0.;
        let source = applied(DEMO_INI, &cam).unwrap();
        assert!(source.complete());
        assert_eq!(source.tolerance_inputs, 3);
        assert_eq!(source.longest_unload_mm, Some(4500.));
        assert_eq!((source.nozzle.codes_checked, source.extension.codes_checked), (1, 1));
        let mut missing = 0;
        for (i, entry) in DEMO_INI.lines().enumerate() {
            let Some((key, _)) = entry.split_once('=') else { continue };
            if [
                "sHWCam",
                "FamilyName",
                "iNumSections",
                "iDecimaliPunti",
                "iDecimaliVersori",
                "tipoTesta",
                "iCodiceUgello(1)",
                "iCodiceUgello(2)",
                "iCodiceProlungaFocale(1)",
            ]
            .contains(&key)
            {
                continue;
            }
            for blank in [false, true] {
                let changed = DEMO_INI
                    .lines()
                    .enumerate()
                    .map(|(index, v)| {
                        if index != i {
                            v.into()
                        } else if blank {
                            format!("{key}=")
                        } else {
                            String::new()
                        }
                    })
                    .collect::<Vec<String>>()
                    .join("\n");
                let stop = match applied(&changed, &cam) {
                    Err(_) => true,
                    Ok(v) => {
                        v.status == "trim incomplete"
                            && key.starts_with("dTolleranza")
                            && Machine::for_review(&changed).unwrap().check_trim_inputs(&cam).is_err()
                    }
                };
                assert!(stop, "{entry}, blank={blank}");
            }
            missing += 1;
        }
        assert_eq!(missing, source.checked);
    }

    #[test]
    fn lookup_stops_at_a_match_but_lengths_are_always_read() {
        let mut cam = piece();
        cam.part_options = vec![(49, "9".into()), (50, "2".into())];
        let short = DEMO_INI.replace("iCodiceUgello(2)=30", "");
        let v = applied(&short, &cam).unwrap();
        assert_eq!(
            (v.nozzle.row, v.nozzle.code, v.nozzle.length_mm, v.nozzle.basis),
            (Some(2), Some(9), 17., "matched")
        );
        assert_eq!((v.extension.row, v.extension.length_mm, v.extension.codes_checked), (Some(2), 35., 2));
        assert_eq!(v.nozzle.codes_checked, 2);
        cam.part_options[0].1 = "100".into();
        assert!(applied(&short, &cam).unwrap_err().contains("iCodiceUgello(2)"));
        let v = applied(DEMO_INI, &cam).unwrap();
        assert!(v.fallback());
        assert_eq!(
            (v.nozzle.row, v.nozzle.code, v.nozzle.length_mm, v.nozzle.codes_checked),
            (Some(1), Some(0), 14., 3)
        );
        cam.part_options[1].1 = "3".into();
        assert!(applied(DEMO_INI, &cam).unwrap_err().contains("extension"));
        let one =
            DEMO_INI.replace("iNumUgelli=3", "iNumUgelli=1").replace("iNumProlungheFocale=2", "iNumProlungheFocale=1");
        let v = applied(&one, &cam).unwrap();
        assert_eq!(
            (v.nozzle.row, v.nozzle.codes_checked, v.extension.codes_checked, v.nozzle.basis),
            (Some(1), 0, 0, "single")
        );
        let off = DEMO_INI
            .replace("iOptNumber=2", "iOptNumber=0")
            .replace("iCodiceUgello(0)=0", "")
            .replace("iCodiceProlungaFocale(0)=0", "");
        let v = applied(&off, &piece()).unwrap();
        assert_eq!(
            (v.nozzle.code, v.nozzle.basis, v.extension.code, v.extension.basis),
            (None, "disabled", None, "disabled")
        );
    }

    #[test]
    fn independent_switches_activate_exactly_their_own_inputs() {
        let mut cam = piece();
        let plain = DEMO_INI.replace("dTolleranzaLineare=10", "");
        cam.tol_lin = 0.;
        assert_eq!(applied(&plain, &cam).unwrap().status, "trim incomplete");
        cam.tol_lin = 1.;
        let a = applied(&plain, &cam).unwrap();
        assert!(a.complete());
        let extra = plain.replace("[hardware]", "[hardware]\nbMechWkUnit=true\nrMwuDisMinPosX1=1\nrMwuMaxPosX1=100");
        assert_eq!(applied(&extra, &cam).unwrap().checked, a.checked + 2);
        assert!(applied(&extra.replace("rMwuMaxPosX1=100", ""), &cam).unwrap_err().contains("rMwuMaxPosX1"));
        let trc = plain.replace("dTRCdisablingShiftLength=5", "dTRCoffset=0.25");
        assert_eq!(applied(&trc, &cam).unwrap().checked, a.checked - 1);
        for text in ["1,2", "1.2.3", "1 e 3", "1e3", "nan", "-1"] {
            let ini = plain.replace("dLunghUgello(2)=20", &format!("dLunghUgello(2)={text}"));
            assert!(applied(&ini, &cam).unwrap_err().contains("dLunghUgello(2)"));
        }
        let flags = plain.replace("[Parameters]", "[Parameters]\nbTrcOn=true");
        assert!(applied(&flags, &cam).unwrap_err().contains("bTrcOn"));
        assert!(!Machine::for_review(&flags.replace("bTrcOn=true", "bTrcOn=0")).unwrap().compensation_enabled());
    }
}
