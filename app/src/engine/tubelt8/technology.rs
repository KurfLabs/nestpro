//! TU116–119. Choices for an offline native study. A repost always uses
//! its own CAM levels, marking options and paths. The stock trim also has
//! its own speed rule. No value here is a qualified machine setting.
use serde::Serialize;
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, Default, Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MarkGas {
    #[default]
    Auto,
    Standard,
    Nitrogen,
}
impl MarkGas {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "standard" => Ok(Self::Standard),
            "nitrogen" => Ok(Self::Nitrogen),
            _ => Err("Choose mark_gas=auto, standard or nitrogen for the marking row.".into()),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Standard => "Standard",
            Self::Nitrogen => "Nitrogen",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choices {
    /// TU382. Codes on the selected target. Empty means automatic.
    pub nozzle: Option<i64>,
    pub extension: Option<i64>,
    pub controller_kerf: bool,
    pub rapid_cut: crate::lt8::rapid::Mode,
    pub lead_limit_mm: Option<f64>,
    pub short_mm: Option<f64>,
    pub medium_mm: Option<f64>,
    pub mark_gas: MarkGas,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            nozzle: None,
            extension: None,
            controller_kerf: true,
            rapid_cut: Default::default(),
            lead_limit_mm: None,
            short_mm: None,
            medium_mm: None,
            mark_gas: MarkGas::Auto,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Technology {
    pub requested: Choices,
    pub lead_limit_mm: f64,
    pub short_mm: f64,
    pub medium_mm: f64,
    pub marking_row: u8,
}

impl Choices {
    /// TL209–211. Several different limits give the same rows on the
    /// compared openings. Always expose the actual limits used.
    pub fn resolve(self, wall: f64, grade: &str) -> Result<Technology, String> {
        if !wall.is_finite() || wall <= 0. {
            return Err("Choose stock with a positive wall thickness.".into());
        }
        let lead_limit_mm = self.lead_limit_mm.unwrap_or_else(|| (2. * (wall / 2.).ceil()).min(8.));
        if !lead_limit_mm.is_finite() || lead_limit_mm < 0.01 {
            return Err("Use a lead_limit of at least 0.01 mm or leave it automatic.".into());
        }
        let (short_mm, medium_mm) = match (self.short_mm, self.medium_mm) {
            (None, None) => {
                let short = PI * (1.10 * wall).ceil();
                (short, 2. * short)
            }
            (Some(s), Some(m)) if s.is_finite() && s > 0. && m.is_finite() && m > s => (s, m),
            _ => {
                return Err("Give both short and medium in mm with 0 < short < medium, or leave both automatic.".into());
            }
        };
        let nitrogen = match self.mark_gas {
            MarkGas::Auto => grade.eq_ignore_ascii_case("AISI"),
            MarkGas::Standard => false,
            MarkGas::Nitrogen => true,
        };
        Ok(Technology {
            requested: self,
            lead_limit_mm,
            short_mm,
            medium_mm,
            marking_row: if nitrogen { 29 } else { 28 },
        })
    }
}

impl Technology {
    pub(super) fn level(self, length: f64) -> u8 {
        if length < self.short_mm {
            1
        } else if length <= self.medium_mm {
            2
        } else {
            3
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_feature_levels_use_both_distances_and_the_selected_gas() {
        let auto = Choices::default();
        for (wall, lead) in [(1.5, 2.), (2., 2.), (2.1, 4.), (4.5, 6.), (6.25, 8.), (10., 8.)] {
            let c = auto.resolve(wall, "aisi").unwrap();
            assert_eq!(c.lead_limit_mm, lead);
            assert_eq!(c.marking_row, 29);
            assert_eq!(c.level(c.short_mm - 0.0001), 1);
            assert_eq!(c.level(c.short_mm), 2);
            assert_eq!(c.level(c.medium_mm), 2);
            assert_eq!(c.level(c.medium_mm + 0.0001), 3);
        }
        let mut pick = Choices {
            nozzle: None,
            extension: None,
            controller_kerf: false,
            rapid_cut: Default::default(),
            lead_limit_mm: Some(2.5),
            short_mm: Some(16.),
            medium_mm: Some(32.),
            mark_gas: MarkGas::Standard,
        };
        let tech = pick.resolve(3., "AISI").unwrap();
        assert_eq!(tech.marking_row, 28);
        assert_eq!(tech.level(29.), 2);
        assert_eq!(tech.lead_limit_mm, 2.5);
        for bad in [0., -1., f64::NAN, f64::INFINITY] {
            assert!(Choices { lead_limit_mm: Some(bad), ..pick }.resolve(3., "FE").is_err());
            assert!(Choices { short_mm: Some(bad), ..pick }.resolve(3., "FE").is_err());
        }
        pick.medium_mm = Some(16.);
        assert!(pick.resolve(3., "FE").is_err());
        pick.medium_mm = None;
        assert!(pick.resolve(3., "FE").is_err());
    }
}
