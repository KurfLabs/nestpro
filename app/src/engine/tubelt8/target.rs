//! TU375–379. A settings file can be reviewed before loading stock.
//! The installed list and the native drawing capability are separate.
use super::{Profile, tube::Shape};
use crate::lt8::{self, TargetCatalogue};
use serde::Serialize;
use std::path::Path;

pub const NOTE: &str = "Offline target check. A listed section still needs suitable dimensions, material, cutting settings and verified clearances.";

pub(super) fn section_code(shape: Shape) -> i64 {
    match shape {
        Shape::Round => 1,
        Shape::Square => 2,
        Shape::Rectangular => 3,
        Shape::FlatOval => 4,
        Shape::Angle => 9,
        Shape::AngleMirrored => 67,
        Shape::Channel => 10,
        Shape::CChannel => 11,
        Shape::CChannelMirrored => 68,
    }
}

#[derive(Debug, Serialize)]
pub struct Presentation {
    pub name: &'static str,
    pub section: &'static str,
    pub code: i64,
    pub listed: Option<bool>,
    pub native_trim: bool,
    pub eligible: bool,
    pub instruction: &'static str,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub format: &'static str,
    pub machine: Option<u32>,
    pub software: String,
    pub software_assumed: bool,
    pub settings_sha256: String,
    pub catalogue: TargetCatalogue,
    pub tools: lt8::ToolTables,
    pub presentations: Vec<Presentation>,
    pub warning: &'static str,
}
impl Report {
    pub fn read(path: &Path, machine: Option<u32>) -> Result<Self, String> {
        Profile::read(path, machine)?.target_report()
    }
    pub fn summary(&self) -> String {
        let count = self.presentations.iter().filter(|v| v.eligible).count();
        let c = &self.catalogue;
        format!(
            "LT8 {}. {} of {} section orientations eligible for offline checks. {} material codes. {} nozzle and {} extension rows. {}",
            self.software,
            count,
            self.presentations.len(),
            c.materials.len(),
            c.nozzle_lengths_mm.len(),
            c.extension_lengths_mm.len(),
            if c.status == "checked" {
                format!("{} required settings checked before selecting a part.", c.checked)
            } else {
                "Some settings depend on estimates. Check the hardware revision and both tool tables.".into()
            }
        )
    }
    pub fn require(&self) -> Result<(), String> {
        if self.catalogue.status != "checked" {
            return Err(format!(
                "Target {}. Choose a complete versioned LT8 configuration with nozzle and focal-extension lengths. Omit settings_check to inspect the available values.",
                self.catalogue.status
            ));
        }
        Ok(())
    }
}

impl Profile {
    pub fn target_report(&self) -> Result<Report, String> {
        let catalogue = self.machine.catalogue(&self.software)?;
        let presentations = Shape::ALL
            .into_iter()
            .map(|shape| {
                let code = section_code(shape);
                let listed = (!catalogue.sections.is_empty()).then(|| catalogue.sections.contains(&code));
                let native_trim = shape != Shape::CChannelMirrored;
                let eligible = native_trim && listed != Some(false);
                let instruction = if !native_trim {
                    "Turn the channel and its features to U or C."
                } else if !eligible {
                    "Section disabled on the selected target."
                } else if shape == Shape::Round {
                    "Check outside diameter."
                } else if shape == Shape::FlatOval {
                    "Width must exceed height. The two sides are semicircles."
                } else if shape == Shape::Square {
                    "Check the outside corners."
                } else {
                    "Keep width at least equal to height."
                };
                Presentation {
                    name: shape.name(),
                    section: shape.key(),
                    code,
                    listed,
                    native_trim,
                    eligible,
                    instruction,
                }
            })
            .collect();
        Ok(Report {
            format: "nestpro-lt8-target-1",
            machine: self.slot,
            software: self.software.clone(),
            software_assumed: self.slot.is_none(),
            settings_sha256: self.digest.clone(),
            tools: self.tools.clone(),
            catalogue,
            presentations,
            warning: NOTE,
        })
    }
    pub fn expect_settings(&self, expected: Option<&str>) -> Result<(), String> {
        check_digest(&self.digest, expected)
    }
}

pub fn check_digest(actual: &str, expected: Option<&str>) -> Result<(), String> {
    if expected.is_some_and(|v| !v.eq_ignore_ascii_case(actual)) {
        return Err(
            "The LT8 settings changed. Run tube-target again, review the tables and use its settings_sha256.".into()
        );
    }
    Ok(())
}

pub fn require_applied(v: Option<&lt8::Facts>) -> Result<(), String> {
    let c = &v.ok_or("No LT8 target was calculated. Check the selected machine and program first.")?.setting_check;
    if !c.complete() {
        return Err(format!(
            "LT8 settings {}. Check the hardware version, tool tables and trim inputs. Omit settings_check to inspect the review.",
            c.status
        ));
    }
    if c.fallback() {
        return Err("The requested nozzle was unavailable. Confirm the first-row fallback or choose a listed code. Omit settings_check to see the calculation.".into());
    }
    Ok(())
}

#[derive(Default, Serialize)]
pub struct Totals {
    pub checked: usize,
    pub complete: usize,
    pub nozzle_fallbacks: usize,
    pub empty_tables: usize,
    pub unversioned: usize,
    pub required_inputs: usize,
    pub tolerance_inputs: usize,
    pub tool_codes: usize,
    pub tool_lengths: usize,
    pub unload_lengths: usize,
}
impl Totals {
    pub(crate) fn add(&mut self, c: &lt8::SettingCheck) {
        self.checked += 1;
        self.nozzle_fallbacks += usize::from(c.fallback());
        self.empty_tables += usize::from(c.nozzle.entries == 0 || c.extension.entries == 0);
        self.unversioned += usize::from(c.revision.is_none());
        if !c.complete() {
            return;
        }
        self.complete += 1;
        self.required_inputs += c.checked;
        self.tolerance_inputs += c.tolerance_inputs;
        self.tool_codes += c.nozzle.codes_checked + c.extension.codes_checked;
        self.tool_lengths += c.nozzle.entries + c.extension.entries;
        self.unload_lengths += c.unload_positions;
    }
}

/// Fictional settings for offline tests only.
#[cfg(test)]
pub(crate) const DEMO_INI: &str = r#"[Parameters]
FamilyName=LT8
sHWCam=01.02.01
iLaserType=44
iNumMaterials=2
sMaterialCode(0)=FE
sMaterialCode(1)=AL
iNumSections=6
iSectionCode(0)=1
iSectionCode(1)=2
iSectionCode(2)=3
iSectionCode(3)=9
iSectionCode(4)=10
iSectionCode(5)=11
iDecimaliPunti=3
iDecimaliVersori=5
dDiagonaleSezioneMassima=300
dTolleranzaAngolareTilt=0.5
dAng_B3_max=45
dAng_SR_Max=45
dMaggiorazioneIngombroGeo=2
dMaxDzPtTorsioneEllisse=1
dOffsetPtMisuraTwistCent=0
dSoglia_A_OUT_5=1
dSoglia_SETPAR_6=1
dRaggiatura_definizione_faccia_piana=1
dClcMinValue=1
dClcMaxValue=2
dNegativeRadiusCoefficientMinValue=0
dNegativeRadiusCoefficientMaxValue=1
dMaxFaceRadiusValue=100
dScrapRedMinDisengaged=25
dTRCdisablingShiftLength=5
sWeldPreCleanCicleNumRep=DEMO_NUM
sWeldPreCleanCicleIndexRep=DEMO_INDEX
sWeldPreCleanCicleDXRep=DEMO_DX
dTolleranzaCordaCurva=0.02
dTolleranzaAngolare=5
dTolleranzaLineare=10
[hardware]
b2D3DValue=1
tipoTesta=5
dDist_testa_lunetta=120
dFinecorsaSwPositivoX1=900
dOffsetSpostLunetta=5
dOffsetTestaLunetta=0
dLarghezza_griffe_lunetta=12
iNumScarichi=2
dLunghezzaScarico(0)=1000
dLunghezzaScarico(1)=4500
dMKSminZ=-600
dMKSmaxZ=600
iNumNodi=1
dLunghezza=200
iNumNodiSpalla=0
iNumNodiLunetta=0
iNumNodiScrapR=0
iNumNodiLunettaScrapR=0
iNumUgelli=3
iCodiceUgello(0)=0
iCodiceUgello(1)=9
iCodiceUgello(2)=30
dLunghUgello(0)=14
dLunghUgello(1)=17
dLunghUgello(2)=20
iNumProlungheFocale=2
iCodiceProlungaFocale(0)=0
iCodiceProlungaFocale(1)=2
dLunghezzaProlungaFocale(0)=0
dLunghezzaProlungaFocale(1)=35
dPosizioneZattaccoFocale=80
dLaserHeadJointOffset=200
[CAMPartOptions]
iOptNumber=2
Opt(0)=Opt_49
Opt(1)=Opt_50
[CAMGeoOptions]
iOptNumber=-999
[CAMFaceOptions]
iOptNumber=-999
"#;
