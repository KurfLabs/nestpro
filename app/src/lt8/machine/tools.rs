//! TL343–346, TU380–383. An installed length and a selectable code
//! are different. Existing CAM retains the original lookup and fallback
//! behavior. New drawings request only rows identified by this target.
use super::{HARDWARE, Machine, TubeCam, inputs};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Tables {
    pub nozzles: Vec<Row>,
    pub extensions: Vec<Row>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Row {
    pub row: usize,
    pub code: Option<i64>,
    pub length_mm: f64,
    pub selectable: bool,
    pub reason: &'static str,
    pub part_option: Option<u32>,
}

impl Machine {
    pub(crate) fn study_tools(&self) -> Result<Tables, String> {
        let identified = self.revision_text().is_some();
        let enabled = self.enabled("CAMPartOptions")?;
        let table = |spec: (&str, &str, &str), modern: u32, older: u32| -> Result<Vec<Row>, String> {
            let (count, key, length) = spec;
            let n = self.count(HARDWARE, count, 0, 1000)?;
            let mut seen = BTreeSet::new();
            let mut reachable = true;
            let option = [modern, older].into_iter().find(|&id| enabled.has(id));
            let mut entries = Vec::with_capacity(n as usize);
            for i in 0..n {
                let length_mm = self.number(HARDWARE, &format!("{length}({i})"))?;
                let value = self.number(HARDWARE, &format!("{key}({i})")).ok();
                let code = value.filter(|x| x.fract() == 0. && (0.0..=i32::MAX as f64).contains(x)).map(|x| x as i64);
                let reason = if !identified {
                    "unversioned"
                } else if option.is_none() {
                    "selection disabled"
                } else if !reachable {
                    "missing earlier code"
                } else if let Some(c) = code {
                    if !seen.insert(c) { "earlier row has this code" } else { "available" }
                } else {
                    "no usable code"
                };
                // A multi-row lookup must read every code before the hit.
                // Do not require later codes to use an earlier row.
                reachable &= value.is_some();
                let selectable = reason == "available";
                entries.push(Row { row: 1 + i as usize, code, length_mm, selectable, reason, part_option: option });
            }
            Ok(entries)
        };
        Ok(Tables { nozzles: table(inputs::NOZZLE, 49, 10)?, extensions: table(inputs::EXTENSION, 50, 31)? })
    }
}

impl Tables {
    /// TU382. Resolve both requests before writing either of them.
    pub(crate) fn apply(&self, cam: &mut TubeCam, nozzle: Option<i64>, extension: Option<i64>) -> Result<(), String> {
        let mut requested = Vec::new();
        for (name, rows, choice) in
            [("nozzle", &self.nozzles, nozzle), ("focal extension", &self.extensions, extension)]
        {
            let Some(code) = choice else { continue };
            let row = rows.iter().find(|r| r.code == Some(code));
            let Some(option) = row.filter(|r| r.selectable).and_then(|r| r.part_option) else {
                let reason = row.map_or("code not listed", |r| r.reason);
                return Err(format!(
                    "Cannot select {name} {code} ({reason}). Choose an available code from tube-target or leave the tool automatic."
                ));
            };
            requested.push((option, code.to_string()));
        }
        cam.part_options.extend(requested);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{tubebench::demo, tubecam, tubelt8::target::DEMO_INI};
    fn machine(ini: &str) -> Machine {
        Machine::for_review(ini).unwrap()
    }
    fn piece() -> TubeCam {
        let mut cam = tubecam::from_xml(&demo::cam_xml()).unwrap();
        cam.part_options.clear();
        cam
    }
    #[test]
    fn an_explicit_zero_is_different_from_the_first_row_and_legacy_code_is_not_a_head_number() {
        let swap = DEMO_INI
            .replace("iCodiceUgello(0)=0", "iCodiceUgello(0)=3")
            .replace("iCodiceUgello(1)=9", "iCodiceUgello(1)=0")
            .replace("iCodiceProlungaFocale(1)=2", "iCodiceProlungaFocale(1)=4");
        for (text, nozzle_key, extension_key, head) in [
            (swap.clone(), 49, 50, 4),
            (swap.replace("Opt_49", "Opt_10").replace("Opt_50", "Opt_31"), 10, 31, 2),
            (swap.replace("iOptNumber=2", "iOptNumber=-999"), 49, 50, 4),
        ] {
            let m = machine(&text);
            let mut cam = piece();
            let automatic = m.target(&cam).unwrap().setting_check;
            assert_eq!(automatic.nozzle.code, Some(3));
            assert_eq!(automatic.nozzle.requested, None);
            m.study_tools().unwrap().apply(&mut cam, Some(0), Some(4)).unwrap();
            assert_eq!(cam.part_options, [(nozzle_key, "0".into()), (extension_key, "4".into())]);
            let active = m.target(&cam).unwrap();
            assert_eq!(active.head_code, head);
            let v = active.setting_check;
            assert_eq!(v.head_configuration, head);
            assert_eq!((v.nozzle.row, v.nozzle.code, v.nozzle.requested), (Some(2), Some(0), Some(0)));
            assert_eq!((v.nozzle.length_mm, v.extension.length_mm), (17., 35.));
        }
    }

    #[test]
    fn a_new_request_never_guesses_the_code_for_an_unreachable_or_ambiguous_row() {
        let base = DEMO_INI.replace("iCodiceUgello(1)=9", "");
        let t = machine(&base).study_tools().unwrap();
        assert!(t.nozzles[0].selectable);
        assert_eq!(t.nozzles[1].reason, "no usable code");
        assert_eq!(t.nozzles[2].reason, "missing earlier code");
        let dup = machine(&DEMO_INI.replace("iCodiceUgello(1)=9", "iCodiceUgello(1)=0")).study_tools().unwrap();
        assert!(dup.nozzles[0].selectable && !dup.nozzles[1].selectable && dup.nozzles[2].selectable);
        let mut cam = piece();
        assert!(t.apply(&mut cam, Some(30), None).is_err());
        assert!(t.apply(&mut cam, Some(0), Some(3)).is_err());
        assert!(cam.part_options.is_empty());
        let one = machine(&DEMO_INI.replace("iNumUgelli=3", "iNumUgelli=1")).study_tools().unwrap();
        assert!(one.apply(&mut cam, Some(9), None).is_err());
        let disabled = machine(&DEMO_INI.replace("iOptNumber=2", "iOptNumber=0")).study_tools().unwrap();
        assert!(disabled.apply(&mut cam, None, Some(0)).unwrap_err().contains("disabled"));
        assert!(disabled.apply(&mut cam, None, None).is_ok() && cam.part_options.is_empty());
    }
}
