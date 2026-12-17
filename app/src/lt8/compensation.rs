//! TL270–271. The selected source for kerf correction, a request and
//! a report of an applied offset are separate facts. The controller
//! receives the side calculated by the setup after its target checks.
use super::{TubeCam, geo, options};
use crate::engine::tubecam::CamContour;
use crate::lt8calc::CutSettings;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Report {
    pub forced_cam: bool,
    /// One-based cut numbers, in program order.
    pub requested: Vec<usize>,
    pub applied: Vec<usize>,
    pub cam_mode: Vec<usize>,
    pub controller_left: usize,
    pub controller_right: usize,
}

pub(crate) fn supplied(c: &CamContour) -> bool {
    c.cam_kerf_requested || c.cam_kerf_applied || c.option(15) == Some(1.)
}

impl Report {
    pub(super) fn check(cam: &TubeCam, setup: &[CutSettings]) -> Result<Self, String> {
        if cam.contours.len() != setup.len() {
            return Err("Check the number of cuts before comparing kerf compensation.".into());
        }
        let mut result = Self { forced_cam: options::on(cam, 33), ..Self::default() };
        for (i, (c, choice)) in cam.contours.iter().zip(setup).enumerate() {
            let cut = i + 1;
            if c.cam_kerf_requested {
                if !c.cam_kerf_applied {
                    return Err(format!(
                        "Cut {cut} requests CAM kerf correction without confirming an offset. Check the saved path or export an uncompensated drawing."
                    ));
                }
                result.requested.push(cut);
            }
            if c.cam_kerf_applied {
                if matches!(c.kind, geo::MARK | geo::WELD_CLEAN) {
                    return Err(format!(
                        "Cut {cut} reports CAM kerf correction on a mark. Check its type and export the marking path again."
                    ));
                }
                if choice.kerf_side != 0 {
                    return Err(format!(
                        "Cut {cut} reports an offset path and still requests controller kerf. Check the source and selected target to avoid correcting the same cut twice."
                    ));
                }
                result.applied.push(cut);
            }
            if c.option(15) == Some(1.) {
                result.cam_mode.push(cut);
            }
            match choice.kerf_side {
                1 => result.controller_right += 1,
                2 => result.controller_left += 1,
                _ => {}
            }
        }
        Ok(result)
    }
    pub fn warning(&self) -> Option<String> {
        if !self.applied.is_empty() {
            Some(format!(
                "CAM kerf correction reported on {}. The review keeps the saved coordinates. Check the original dimensions. Synthetic tests only.",
                if self.applied.len() == 1 {
                    format!("cut {}", self.applied[0])
                } else {
                    format!("{} cuts", self.applied.len())
                }
            ))
        } else if self.forced_cam || !self.cam_mode.is_empty() {
            Some("CAM kerf mode selected. No cut confirms a path offset. Check the original dimensions.".into())
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{
        tubebench::{self, fixture},
        tubecam,
    };
    use crate::lt8::{Machine, main_with_scrap};

    #[test]
    fn stored_compensation_preserves_the_path_and_is_not_a_nominal_copy() {
        let source = fixture::compensated_angle();
        let p = tubebench::review_paths(&source, None, true).unwrap();
        let q = tubebench::review_paths(&fixture::compact(|_| {}), None, true).unwrap();
        assert!(p.verification.verified());
        assert!(p.verification.cases.contains("cam-kerf"));
        assert!(!p.verification.cases.contains("controller-kerf"));
        assert_eq!(p.main_program, q.main_program);
        let info = &p.verification.calculated.as_ref().unwrap().compensation;
        assert_eq!(info.applied, [2]);
        assert_eq!(info.requested, [2]);
        assert_eq!(info.cam_mode, [2]);
        assert!(!info.forced_cam && info.warning().is_some());
        assert_eq!(info.controller_left + info.controller_right, 0);
        assert_eq!(p.trace[1].kerf_side, 0);
        assert!(p.trace[1].cam_kerf_applied && p.trace[1].cam_kerf_requested);
        assert!(!p.trace[0].cam_kerf_applied);
        assert!(p.drawing.is_none() && p.repair_drawing.is_none());
        assert!(p.verification.editable_copy.reason.unwrap().contains("kerf"));
    }

    #[test]
    fn only_the_actual_controller_side_can_conflict_with_a_supplied_offset() {
        let m = Machine::default();
        let mut cam = tubecam::from_xml(&tubebench::demo::cam_xml()).unwrap();
        let calc = |c: &TubeCam, m: &Machine| main_with_scrap(c, m, "DEMO").map(|p| p.facts.compensation);
        cam.contours[0].options = vec![(10, "1".into()), (15, "2".into())];
        let normal = calc(&cam, &m).unwrap();
        assert_eq!((normal.controller_left, normal.controller_right), (1, 0));
        cam.contours[0].options[0].1 = "2".into();
        let opposite = calc(&cam, &m).unwrap();
        assert_eq!((opposite.controller_left, opposite.controller_right), (0, 1));
        cam.contours[0].cam_kerf_requested = true;
        assert!(calc(&cam, &m).unwrap_err().contains("without confirming"));
        cam.contours[0].cam_kerf_applied = true;
        assert!(calc(&cam, &m).unwrap_err().contains("twice"));
        let disabled = Machine::from_ini("[Parameters]\nbTrcOn=0");
        assert_eq!(calc(&cam, &disabled).unwrap().applied, [1]);
        cam.part_options = vec![(33, "1".into())];
        let forced = calc(&cam, &m).unwrap();
        assert!(forced.forced_cam && forced.applied == [1]);
        cam.part_options.clear();
        cam.contours[0].options[1].1 = "1".into();
        cam.contours[0].cam_kerf_requested = false;
        let reported = calc(&cam, &m).unwrap();
        assert!(reported.requested.is_empty() && reported.applied == [1]);
        cam.contours[0].cam_kerf_applied = false;
        let mode = calc(&cam, &m).unwrap();
        assert!(mode.applied.is_empty() && mode.cam_mode == [1] && mode.warning().is_some());
    }
    #[test]
    fn read_and_validate_both_flags_even_if_the_first_is_true() {
        let raw = tubebench::demo::cam_xml();
        let parse = |fragment: &str| tubecam::from_xml(&raw.replace("<info_geo>", &format!("<info_geo>{fragment}")));
        let cam = parse("<offset_da_cam>0.12</offset_da_cam><richiesto_offset_da_cam>false</richiesto_offset_da_cam>")
            .unwrap();
        assert!(cam.contours[0].cam_kerf_applied && !cam.contours[0].cam_kerf_requested);
        for key in ["offset_da_cam", "richiesto_offset_da_cam"] {
            let one = format!("<{key}>1</{key}>");
            assert!(parse(&one.repeat(2)).is_err());
            assert!(parse(&format!("<{key}>NaN</{key}>")).is_err());
        }
        assert!(
            parse("<offset_da_cam>1</offset_da_cam><richiesto_offset_da_cam>bad</richiesto_offset_da_cam>").is_err()
        );
    }
}
