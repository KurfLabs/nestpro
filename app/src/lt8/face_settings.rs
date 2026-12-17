//! TL140–142, TL177. A change of technology can occur inside a contour.
//! The general gain belongs to a cut. The concave-radius gain stays modal
//! between cuts and needs an explicit reminder after a change.

use super::{Machine, Target, Writer, num3, round_to};
use crate::engine::tubecam::CamFace;

#[derive(Debug, Clone, Copy)]
pub(super) struct FaceSettings {
    pub row: Option<i64>,
    pub gain: f64,
    pub concave: f64,
}

impl Default for FaceSettings {
    fn default() -> Self {
        Self {
            row: None,
            gain: 1.0,
            concave: 1.0,
        }
    }
}

impl FaceSettings {
    pub(super) fn read(f: &CamFace, m: &Machine, target: &Target) -> Result<Self, String> {
        let value = |id| -> Result<Option<f64>, String> {
            let Some((_, text)) = f.options.iter().find(|(k, _)| *k == id) else {
                return Ok(None);
            };
            let raw = text.trim();
            if raw.eq_ignore_ascii_case("true") {
                return Ok(Some(1.0));
            }
            if raw.eq_ignore_ascii_case("false") {
                return Ok(Some(0.0));
            }
            raw.parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .map(Some)
                .ok_or_else(|| format!("Invalid value for face option {id}."))
        };
        let enabled = &target.face;
        let mut s = Self::default();
        if enabled.has(9) {
            match value(9)?.unwrap_or(1.0) {
                1.0 => (),
                n if (2.0..=6.0).contains(&n) && n.fract() == 0.0 => s.row = Some(n as i64 + 21),
                _ => return Err("Choose the default or one of the five special cutting rows for this face.".into()),
            }
        }
        if enabled.has(3) && enabled.has(4) && value(3)?.is_some_and(|v| v != 0.0) {
            s.gain = value(4)?.ok_or("Forced height-control gain needs face option 4.")?;
        }
        if enabled.has(5) {
            s.concave = value(5)?.filter(|v| *v != -999.0).unwrap_or(1.0);
        }
        for (name, setting, v) in [
            ("height-control", "dClc", s.gain),
            ("concave-radius", "dNegativeRadiusCoefficient", s.concave),
        ] {
            let min = m.num("Parameters", &format!("{setting}MinValue"), 0.0);
            let max = m.num("Parameters", &format!("{setting}MaxValue"), 1.0);
            if !(min..=max).contains(&v) {
                return Err(format!(
                    "The {name} gain {v} is outside {min} to {max}. Check the override on this face."
                ));
            }
        }
        Ok(s)
    }

    pub(super) fn gain_call(self) -> String {
        if self.gain == 1.0 {
            "tClcGain(lkActBarClcGain)".into()
        } else {
            format!("tClcGain({})", num3(self.gain))
        }
    }
}

#[derive(Debug)]
pub(super) struct Gains {
    last: f64,
    changed: bool,
    last_concave: f64,
    concave_changed: bool,
}

impl Default for Gains {
    fn default() -> Self {
        Self {
            last: 1.0,
            changed: false,
            last_concave: 1.0,
            concave_changed: false,
        }
    }
}

impl Gains {
    // TU458. Read the previous state before the next cut resets it.
    pub(super) fn opening_gain(&self, first: FaceSettings) -> Option<f64> {
        (self.concave_changed || round_to(first.concave, 3) != round_to(self.last_concave, 3))
            .then_some(first.concave)
    }
}

impl Writer<'_> {
    pub(super) fn start_gains(&mut self, settings: FaceSettings) {
        self.gains.changed = false;
        self.gains.last = 1.0;
        let remind = self.gains.concave_changed;
        self.gains.concave_changed = false;
        self.concave_gain(settings.concave, remind);
    }

    fn concave_gain(&mut self, value: f64, remind: bool) {
        let change = round_to(self.gains.last_concave, 3) != round_to(value, 3);
        if change || remind {
            self.out(&format!("pSetNum(OPT_CONCAVITY_CLC_GAIN,{})", num3(value)));
            self.gains.last_concave = value;
        }
        self.gains.concave_changed |= change;
    }

    pub(super) fn face_gains(&mut self, settings: FaceSettings, lead: bool) {
        self.concave_gain(settings.concave, false);
        if round_to(self.gains.last, 3) != round_to(settings.gain, 3) {
            self.gains.changed = true;
            self.gains.last = settings.gain;
            if !lead {
                self.out(&settings.gain_call());
            }
        }
    }

    pub(super) fn lead_gain_changed(&self) -> bool {
        self.gains.changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{tubebench::demo, tubecam};
    use crate::lt8::main_program;

    #[test]
    fn forced_rows_override_special_faces_and_regular_angle_bands() {
        let mut cam = tubecam::from_xml(&demo::cam_xml()).unwrap();
        let m = Machine::from_ini(demo::MACHINE_INI);
        for id in 2..=6 {
            cam.contours[0].faces[1].options = vec![(9, id.to_string())];
            let text = main_program(&cam, &m, "x").unwrap();
            assert!(text.contains(&format!("pLdiTerm({})", 21 + id)), "{id}");
        }
        cam.contours[0].options = vec![(24, "True".into()), (25, "12".into())];
        assert!(main_program(&cam, &m, "x").unwrap().contains("pLdiTerm(12)"));
        cam.contours[0].options.pop();
        assert!(main_program(&cam, &m, "x").unwrap_err().contains("row"));
        cam.contours[0].options.clear();
        cam.contours[0].faces[1].options.clear();
        cam.contours[0].faces[1].cone_max = 20.0;
        cam.contours[0].faces[1].cone_sr_max = 20.0;
        cam.part_options.push((48, "2".into()));
        assert!(main_program(&cam, &m, "x").unwrap().contains("pLdiTerm(21)"));
        let m = Machine::from_ini("[Parameters]\nbConsidera_angoli_nei_parametri_di_taglio=True");
        assert!(main_program(&cam, &m, "x").unwrap().contains("pLdiTerm(13)"));
    }

    #[test]
    fn gains_follow_guards_reset_and_repeat_when_the_next_cut_starts() {
        let mut cam = tubecam::from_xml(&demo::cam_xml()).unwrap();
        let m = Machine::from_ini(demo::MACHINE_INI);
        cam.contours[0].faces[0].options = vec![(3, "True".into()), (4, "0.75".into()), (5, "0.6".into())];
        cam.contours[0].faces[1].options = vec![(5, "0.6001".into())];
        cam.contours.push(cam.contours[0].clone());
        cam.contours[1].faces[0].options = vec![(5, "0.6".into())];
        cam.contours[1].faces[1].options = vec![(5, "-999".into())];
        cam.rapids.insert(
            1,
            tubecam::CamRapid {
                kind: 10,
                start: Some(cam.contours[0].faces[1].points.last().unwrap().clone()),
                end: Some(cam.contours[1].faces[0].start.clone()),
                ..Default::default()
            },
        );
        let s = main_program(&cam, &m, "x").unwrap();
        assert_eq!(s.matches("OPT_CONCAVITY_CLC_GAIN,0.6)").count(), 2);
        assert_eq!(s.matches("OPT_CONCAVITY_CLC_GAIN,1)").count(), 1);
        assert_eq!(s.matches("bDoCnd(gIn>0)iDo\"tClcGain(0.75)\"eDo").count(), 1);
        assert_eq!(s.matches("tClcGain(lkActBarClcGain)").count(), 1);
        assert!(s.find("OPT_CONCAVITY_CLC_GAIN").unwrap() < s.find("GEO_FACES_BITMASK").unwrap());
        for (id, bad) in [(4, "1.0001"), (5, "-1"), (4, "NaN"), (9, "8")] {
            cam.contours[0].faces[0].options = vec![(3, "1".into()), (id, bad.into())];
            assert!(main_program(&cam, &m, "x").is_err());
        }
    }
}
