//! TU69. A completed compact exchange contains much more than a main
//! program. Keep comparison of partial files available for diagnostics.
use super::{Checks, bpf, input::Input};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Package {
    pub status: &'static str,
    pub blocks: usize,
    pub layout_matches: bool,
    /// TU782. A draft can still compare its rebuilt bytes. The
    /// process notice continues to block the strict package check.
    #[serde(skip)]
    pub(super) notice_only: bool,
    pub error: Option<String>,
}

fn layout(input: &Input<'_>) -> Result<usize, String> {
    let list = bpf::compact(input.bytes)?;
    let mut expected = BTreeMap::new();
    // TL26. Complete references for this release use three encodings.
    for (id, kind) in [("0.1.0.0", 1), ("0.2.0.0", 0), ("0.2.100.0", 3), ("0.3.0.0", 1), ("0.4.0.0", 3), ("0.6.0.0", 3)]
    {
        expected.insert(id.to_string(), kind);
    }
    let slot = input.slot;
    for (id, kind) in [("2.0.0", 0), ("2.1.1", 3), ("2.1.2", 0), ("6.0.0", 3)] {
        expected.insert(format!("{slot}.{id}"), kind);
    }
    let end = if crate::lt8::weld_eligible(&input.cam) { 11 } else { 10 };
    for i in 7..=end {
        expected.insert(format!("{slot}.{i}.0.0"), 3);
    }
    for e in &list {
        let Some(kind) = expected.remove(&e.id) else {
            return Err(format!("Unexpected block {}. Choose a single-target file.", e.id));
        };
        if e.kind != kind || e.level != if kind == 0 { 0 } else { 9 } {
            return Err(format!("Different storage for block {}. Check this release separately.", e.id));
        }
    }
    if let Some(key) = expected.keys().next() {
        return Err(format!("Missing part block {key}."));
    }
    Ok(list.len())
}

impl Package {
    pub(super) fn compare(input: &Input<'_>, checks: &Checks) -> Self {
        let blocks = match layout(input) {
            Ok(n) => n,
            Err(error) => return Self { status: "unverified", error: Some(error), ..Default::default() },
        };
        let reason = if !checks.programs_match() {
            Some("Check all expected program and table outputs.".into())
        } else if checks.indexes.len() != 3 || checks.indexes.iter().any(|i| i.status != "match") {
            Some("Check the part, machine and effective options indexes.".into())
        } else if let Some(extra) = checks.indexes.iter().find(|i| i.unrecognized > 0) {
            Some(format!(
                "{} unrecognized field(s) in index {}. Check the target and export version.",
                extra.unrecognized, extra.block
            ))
        } else if !checks.frames.matches() || checks.frames.complete_angles != checks.frames.points {
            Some(
                checks
                    .frames
                    .error
                    .clone()
                    .unwrap_or_else(|| "Export complete angles for every saved position.".into()),
            )
        } else if !checks.native_stock_matches() {
            Some("The independent stock programs could not be confirmed.".into())
        } else if checks.stock_profile.status != "match" {
            Some(checks.stock_profile.error.clone().unwrap_or_else(|| "Missing stock profile.".into()))
        } else if checks.nesting.status != "match" {
            Some(checks.nesting.error.clone().unwrap_or_else(|| "Missing nesting record.".into()))
        } else {
            None
        };
        let notice_only = reason.is_none() && !checks.notices.is_empty();
        let error = reason.or_else(|| checks.notices.first().cloned());
        Self {
            status: if error.is_some() { "review" } else { "match" },
            blocks,
            layout_matches: true,
            notice_only,
            error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{fixture::compact, score_file, summary};

    #[test]
    fn the_whole_directory_and_every_block_must_be_accounted_for() {
        let good = compact(|_| {});
        let check = |bytes: &[u8]| score_file("DEMO", bytes, None, 0).verification;
        let original = check(&good);
        assert_eq!(original.package.status, "match", "{original:?}");
        assert_eq!(original.package.blocks, 14);
        assert!(original.cases.contains("complete-package"));
        for pos in [34, 40, 42, 43, 54 + 12, 54 + 16 * 20, good.len() - 4, good.len() - 1] {
            let mut data = good.clone();
            data[pos] ^= if pos == 54 + 12 { 2 } else { 1 };
            let changed = check(&data);
            assert!(changed.verified(), "{pos}");
            assert!(!changed.package.layout_matches, "{pos}");
        }
        let mut data = good.clone();
        data.push(0);
        assert!(!check(&data).package.layout_matches);
        for id in ["0.6.0.0", "1.6.0.0", "0.2.100.0", "0.4.0.0", "0.3.0.0"] {
            let missing = compact(|v| v.retain(|(k, _)| k != id));
            let result = check(&missing);
            assert!(result.verified());
            assert!(!result.package.layout_matches, "{id}");
        }
        let warning = compact(|v| v.iter_mut().find(|(k, _)| k == "1.6.0.0").unwrap().1 = "Check setup".into());
        let v = check(&warning);
        assert!(v.package.layout_matches && v.verified());
        assert!(v.package.error.unwrap().contains("messages"));
        let extra = compact(|v| v.push(("1.12.0.0".into(), "extra".into())));
        assert!(!check(&extra).package.layout_matches);
    }

    #[test]
    fn distinguish_unchecked_run_metadata_from_unrecognized_package_fields() {
        for (block, extra, unknown) in [
            ("0.2.0.0", "<CreationTime>DEMO</CreationTime>", false),
            ("1.2.0.0", "<P.P.UserName>DEMO</P.P.UserName>", false),
            ("0.2.0.0", "<CreationTime><Unknown/></CreationTime>", true),
            ("0.2.0.0", "<ExtraDepth>4</ExtraDepth>", true),
            ("1.2.0.0", "<P.P.NewSetting>2</P.P.NewSetting>", true),
        ] {
            let bytes = compact(|items| {
                let index = &mut items.iter_mut().find(|(k, _)| k == block).unwrap().1;
                *index = index.replace("</index>", &format!("{extra}</index>"));
            });
            let score = score_file("DEMO", &bytes, None, 0);
            let v = &score.verification;
            assert!(v.verified(), "{extra}");
            assert_eq!(v.package.status, if unknown { "review" } else { "match" }, "{extra}");
            if unknown {
                assert!(v.package.error.as_ref().unwrap().contains("unrecognized"));
            }
            let s = summary(&[score]);
            assert_eq!(s.index_fields_unchecked, 1);
            assert_eq!(s.index_fields_unrecognized, usize::from(unknown));
        }
    }

    #[test]
    fn a_suite_is_bound_to_contents_and_target_slots_but_not_filenames() {
        let a = score_file("A", &compact(|_| {}), None, 0);
        let b = score_file("B", &compact(|v| v.reverse()), None, 0);
        let mut renamed = a.clone();
        renamed.name = "C".into();
        let digest = |p: &[_]| summary(p).coverage.set_sha256.unwrap();
        let baseline = digest(&[a.clone(), b.clone()]);
        assert_eq!(baseline, digest(&[b.clone(), renamed.clone()]));
        assert_ne!(baseline, digest(&[a.clone(), a.clone()]));
        assert_ne!(baseline, digest(&[a.clone()]));
        assert_ne!(baseline, digest(&[a, b.clone(), renamed.clone()]));
        renamed.verification.machine = 2;
        assert_ne!(baseline, digest(&[renamed, b]));
    }
}

#[cfg(test)]
#[test]
fn axis_checks_are_independent_of_program_text_and_cover_copying() {
    use super::{fixture::compact, review, score_file, summary};
    let wrong = compact(|blocks| {
        let xml = &mut blocks.iter_mut().find(|b| b.0 == "0.1.0.0").unwrap().1;
        // A cone field is redundant here. No output uses this value.
        *xml = xml.replace("<ang_vers_norm>0", "<ang_vers_norm>9");
    });
    let r = review(&wrong, None).unwrap();
    let v = &r.verification;
    assert!(v.programs_match(), "{:?}", v.outputs);
    assert!(!v.verified());
    assert!(v.frames.error.as_ref().unwrap().contains("angles"));
    assert!(r.drawing.is_none());
    assert_eq!(v.package.status, "review");
    let s = summary(&[score_file("DEMO", &wrong, None, 0)]);
    assert_eq!(s.matching_program_sets, 1);
    assert_eq!(s.verified_parts, 0);
    assert_eq!(s.coordinate_discrepancies, s.coordinate_records);
    let incomplete = compact(|blocks| {
        let xml = &mut blocks.iter_mut().find(|b| b.0 == "0.1.0.0").unwrap().1;
        // Keep the element total unchanged to isolate the missing angle from TL236.
        *xml = xml.replace("<ang_yz>0</ang_yz>", "<unused/>");
    });
    let r = review(&incomplete, None).unwrap();
    assert!(r.verification.frames.matches());
    assert_eq!(r.verification.package.status, "review");
    assert!(r.verification.package.error.unwrap().contains("complete angles"));
}
