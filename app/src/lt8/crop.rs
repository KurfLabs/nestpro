//! TL175, TL267, TU239. In 02.01 the third scrap field belongs to a
//! separation inside the part program. The final cut remains separate.
//! Keep the selected cut numbers with the comparison, including the
//! release decisions that otherwise have no independent index.
use super::{Enabled, TubeCam, geo, options};

pub(super) fn read(cam: &TubeCam, enabled: &Enabled) -> Result<Vec<usize>, String> {
    let mut cuts = Vec::new();
    for (i, c) in cam.contours.iter().enumerate() {
        let cut = i + 1;
        let requested = c.option(23).is_some_and(|v| v != 0.);
        let named = c.options.iter().any(|(id, v)| *id == 43 && !v.trim().is_empty());
        let skip = c.option(44).is_some_and(|v| v != 0.);
        if named || skip {
            return Err(format!(
                "Cut {cut} requests an intermediate name or unloader override. LT8 02.01 has no separate line for these options. Check the source or split the part before review."
            ));
        }
        if !requested {
            continue;
        }
        if !enabled.has(23) {
            return Err(format!(
                "Cut {cut} requests intermediate unloading but the selected target disables contour option 23. Check the target or use separate parts."
            ));
        }
        if matches!(cam.part_kind, 100 | 101) || options::on(cam, 11) {
            return Err(format!(
                "Cut {cut} requests intermediate unloading in an auxiliary program. Choose a part program."
            ));
        }
        if cut == cam.contours.len() {
            return Err(format!(
                "Cut {cut} requests intermediate unloading on the final cut. Use the final separation or check for missing work."
            ));
        }
        if !matches!(c.kind, geo::TRIM | geo::OPEN_EDGE)
            || c.trims_missing != 0
            || c.trim_id != 0
            || c.joints != [0, 0]
            || c.faces.iter().any(|f| f.kind == super::face::JOINT)
        {
            return Err(format!(
                "Cut {cut} requests intermediate unloading. Supply a complete single end cut without tabs or split the pieces before review."
            ));
        }
        cuts.push(cut);
    }
    Ok(cuts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{
        tubebench::{self, fixture::cropped_angle},
        tubecam,
    };
    use crate::lt8::{Machine, main_program};

    #[test]
    fn one_intermediate_release_and_the_final_release_are_independent() {
        let b = cropped_angle(|_| {});
        let p = tubebench::review_paths(&b, None, true).unwrap();
        let check = &p.verification;
        assert!(check.verified(), "{:?} {:?}", check.outputs, check.indexes);
        assert_eq!(check.intermediate_unloads, 1);
        assert_eq!(check.calculated.as_ref().unwrap().intermediate_unloads, [3]);
        assert!(check.cases.contains("intermediate-unload"));
        assert!(p.drawing.is_none() && p.repair_drawing.is_none());
        assert!(check.editable_copy.reason.as_deref().unwrap().contains("intermediate"));
        assert_eq!(p.trace.len(), 4);
        assert_eq!(p.trace.iter().map(|t| t.release_face.is_some()).collect::<Vec<_>>(), [false, false, true, true]);
        let main = &p.main_program;
        assert!(main.contains("pSetNum(PART_INTERNAL_CROP_NUM,1)\r\npInit("));
        assert_eq!(main.matches("pLastSeg(").count(), 2);
        assert_eq!(main.matches("pSetNums(GEO_SCRAP,3,1,0,1)").count(), 1);
        assert!(!main.contains("GEO_PART_CROP") && !main.contains("OPT_INTPART"));
        assert!(!p.straight_trim.unwrap().contains("CROP_NUM"));
        assert_eq!(p.trace[2].x_range_mm, [100., 100.]);
        assert_eq!(p.trace[3].x_range_mm, [0., 0.]);
        for id in ["1.2.0.0", "1.7.0.0"] {
            let changed = cropped_angle(|blocks| {
                let text = &mut blocks.iter_mut().find(|(name, _)| name == id).unwrap().1;
                let old = text.clone();
                *text = text
                    .replace("PART_INTERNAL_CROP_NUM,1", "PART_INTERNAL_CROP_NUM,2")
                    .replace("CroppingCutsNumber>1", "CroppingCutsNumber>2");
                assert_ne!(*text, old, "{id}");
            });
            assert!(!tubebench::score_file("DEMO", &changed, None, 0).verification.verified());
        }
    }
    #[test]
    fn refuse_ambiguous_unloads_without_changing_the_part() {
        let m = Machine::default();
        let mut cam = tubecam::from_xml(&tubebench::demo::cam_xml()).unwrap();
        cam.contours[0].options = vec![(23, "1".into())];
        assert!(main_program(&cam, &m, "x").unwrap_err().contains("final cut"));
        let mut last = cam.contours[0].clone();
        last.options.clear();
        cam.contours.push(last);
        cam.rapids.push(cam.rapids.last().unwrap().clone());
        for kind in [geo::CLOSED, geo::MARK, geo::OPEN] {
            cam.contours[0].kind = kind;
            assert!(m.target(&cam).err().unwrap().contains("single end"));
        }
        cam.contours[0].kind = geo::TRIM;
        assert_eq!(m.target(&cam).unwrap().crops, [1]);
        cam.contours[0].trims_missing = 1;
        assert!(m.target(&cam).is_err());
        cam.contours[0].trims_missing = 0;
        for id in [43, 44] {
            cam.contours[0].options.push((id, "1".into()));
            assert!(m.target(&cam).err().unwrap().contains("unloader override"));
            cam.contours[0].options.pop();
        }
        cam.part_kind = 100;
        assert!(m.target(&cam).err().unwrap().contains("auxiliary"));
    }
}
