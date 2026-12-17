//! TU906–909. A preset links to a selected target, not to an old
//! program. Always reread the file and compare the selected settings.
use super::{Choices, Profile};
use crate::engine::{
    tubebook::{self, Entry},
    tubecam::TubeCam,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub type Book = tubebook::Book<Preset>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub name: String,
    pub settings: PathBuf,
    pub machine: Option<u32>,
    pub software: String,
    pub settings_sha256: String,
    pub grade: String,
    pub choices: Choices,
}

impl Entry for Preset {
    const FILE: &'static str = "tube-presets.json";
    const LABEL: &'static str = "LT8 presets";
    fn name(&self) -> &str {
        &self.name
    }
    fn check(&self) -> Result<(), String> {
        if !self.settings.is_absolute() || self.settings.to_str().is_none() {
            return Err("Choose an absolute LT8 settings filename.".into());
        }
        let ext = self.settings.extension().and_then(|s| s.to_str()).unwrap_or("");
        if !(ext.eq_ignore_ascii_case("ini") && self.machine.is_none()
            || ext.eq_ignore_ascii_case("bpf") && self.machine.is_some_and(|n| n > 0))
        {
            return Err("Check the INI or the selected machine in the BPF.".into());
        }
        if self.software.trim().is_empty()
            || self.grade.trim().is_empty()
            || self.settings_sha256.len() != 64
            || !self.settings_sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("Check the LT8 version, material and settings fingerprint.".into());
        }
        // Resolve validates the pair of explicit limits. Automatic
        // distances are resolved again using the current part wall.
        self.choices.resolve(1., &self.grade)?;
        Ok(())
    }
}
impl Preset {
    pub fn from_review(name: &str, path: &Path, p: &Profile, grade: &str) -> Result<Self, String> {
        let preset = Self {
            name: tubebook::name(name)?,
            settings: std::path::absolute(path).map_err(|e| format!("Cannot resolve the settings filename. {e}"))?,
            machine: p.slot,
            software: p.software.clone(),
            settings_sha256: p.digest.clone(),
            grade: p.grade(grade)?.to_owned(),
            choices: p.choices,
        };
        // Fail a save too if the file changed while the form was open.
        preset.open()?;
        Ok(preset)
    }
    pub fn open(&self) -> Result<Profile, String> {
        self.check()?;
        let mut p = Profile::read(&self.settings, self.machine)
            .map_err(|e| format!("Cannot use preset {}. {e} Check the saved file and machine.", self.name))?;
        if p.slot != self.machine || p.software != self.software || p.digest != self.settings_sha256 {
            return Err(format!(
                "The LT8 settings changed for {}. Review the current target before replacing the preset.",
                self.name
            ));
        }
        p.grade(&self.grade)?;
        p.choices = self.choices;
        p.validate_choices()?;
        Ok(p)
    }
}
impl Profile {
    /// TU909. Test explicit tool codes against exactly the same lookup
    /// as a study, before accepting an entry in the Library.
    pub fn validate_choices(&self) -> Result<(), String> {
        self.choices.resolve(1., "")?;
        self.tools.apply(&mut TubeCam::default(), self.choices.nozzle, self.choices.extension)
    }
}
