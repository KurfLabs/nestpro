//! TU237–238. Enforce a condition on every cut of a given shape.
//! A part may contain very different machining on the other faces.
//! Keep recovered drawings and repair proposals in distinct tables.
use super::{PartScore, coverage::PROFILES, outputs::Summary, recover::preparation};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize, Default)]
pub struct Group {
    pub section: &'static str,
    pub role: &'static str,
    pub geometry: String,
    pub cuts: usize,
    pub compared: usize,
    pub matches: BTreeMap<&'static str, usize>,
}

pub(super) fn collect(parts: &[PartScore], repairs: bool) -> Vec<Group> {
    let mut groups = BTreeMap::new();
    for part in parts {
        let v = &part.verification;
        let fit = if repairs {
            let Some(p) = v.repair.as_ref().filter(|p| !v.editable_copy.available && p.fit.available) else { continue };
            &p.fit
        } else if v.editable_copy.available {
            &v.editable_copy
        } else {
            continue;
        };
        let study = v.study_for_check(repairs);
        let prep = &study.preparation;
        let section = PROFILES.iter().find(|p| p.0 == v.section).map_or("unknown", |p| p.1);
        let complete = v.verified()
            && study.status == "match"
            && prep.error.is_none()
            && fit.paths.len() == v.contours
            && prep.summary.cuts == v.contours
            && prep.cuts.len() == v.contours;
        for i in 0..v.contours {
            let path = fit.paths.get(i).filter(|p| p.cut == i + 1 && p.comparison.is_some());
            let role = path.map_or("unknown", |p| p.role);
            let geometry = path.and_then(|p| p.geometry.as_deref()).unwrap_or("unknown");
            let group = groups.entry((section, role, geometry)).or_insert_with(|| Group {
                section,
                role,
                geometry: geometry.into(),
                matches: preparation::keys().map(|k| (k, 0)).collect(),
                ..Default::default()
            });
            group.cuts += 1;
            if !complete || geometry == "unknown" {
                continue;
            }
            if let Some(item) = prep.cuts.get(i).filter(|item| item.cut == i + 1) {
                group.compared += 1;
                for (&key, n) in &mut group.matches {
                    *n += usize::from(item.passed(key));
                }
            }
        }
    }
    groups.into_values().collect()
}

struct Filter {
    section: String,
    role: String,
    geometry: String,
    key: &'static str,
}

impl Filter {
    fn applies(&self, g: &Group) -> bool {
        (self.section == "any" || self.section == g.section)
            && (self.role == "any" || self.role == g.role)
            && (self.geometry == "any" || self.geometry == g.geometry)
    }
}
pub struct CutChecks(Vec<Filter>);

impl CutChecks {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut all = Vec::new();
        for clause in text.split(',') {
            let fields: Vec<_> = clause.split('/').map(|s| s.trim().to_ascii_lowercase()).collect();
            let (section,role,geometry,key)=match fields.as_slice(){
                [s,g,k] => (s.as_str(),"any",g.as_str(),k),
                [s,r,g,k] => (s.as_str(),r.as_str(),g.as_str(),k),
                _=>return Err("Use cut_check=section/geometry/check or section/role/geometry/check. Separate requirements with commas.".into())
            };
            if section != "any" && !PROFILES.iter().any(|p| p.1 == section) {
                return Err(format!(
                    "Unknown section '{section}' for cut_check. Use any or a section name from verification.cut_groups."
                ));
            }
            if !matches!(role, "any" | "start" | "separation" | "feature" | "mark" | "scrap-split" | "open")
                || geometry.is_empty()
                || !geometry.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            {
                return Err("Use the role and shape from verification.cut_groups or any in cut_check.".into());
            }
            let Some(key) = preparation::keys().find(|&s| s == key) else {
                return Err(format!(
                    "Unknown cut_check test '{key}'. Use one of {}.",
                    preparation::keys().collect::<Vec<_>>().join(", ")
                ));
            };
            all.push(Filter { section: section.into(), role: role.into(), geometry: geometry.into(), key });
        }
        Ok(Self(all))
    }
    pub fn check(&self, summary: &Summary, with_repairs: bool) -> Result<(), String> {
        for filter in &self.0 {
            let mut tested = 0;
            let mut passed = 0;
            for group in summary.cut_groups.iter().chain(summary.repair_cut_groups.iter().filter(|_| with_repairs)) {
                if !filter.applies(group) {
                    continue;
                }
                tested += group.cuts;
                passed += group.matches.get(filter.key).copied().unwrap_or_default();
            }
            if tested == 0 || passed != tested {
                let clause = format!("{}/{}/{}/{}", filter.section, filter.role, filter.geometry, filter.key);
                return Err(if tested == 0 {
                    format!(
                        "No eligible cuts for cut_check {clause}. Add a verified example or inspect the section, role and geometry in verification.cut_groups."
                    )
                } else {
                    format!(
                        "Only {passed} of {tested} cuts pass cut_check {clause}. Check the drawing comparison for each matching cut."
                    )
                });
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubebench::{fixture, score_file, summary};

    #[test]
    fn require_every_cut_selected_on_the_same_profile_and_role() {
        let a = score_file("A", &fixture::compact(|_| {}), None, 0);
        let mut b = a.clone();
        let r = summary(&[a.clone()]);
        assert_eq!(r.cut_groups.iter().map(|g| g.cuts).sum::<usize>(), 3);
        let require = |s: &str| CutChecks::parse(s).unwrap();
        require("angle/start/any/release, any/separation/any/release").check(&r, false).unwrap();
        assert!(require("angle/any/blocks").check(&r, false).is_err());
        assert!(require("channel/any/release").check(&r, false).is_err());
        for bad in [
            "",
            "angle",
            "angle/any/turn,",
            "angle//contacts",
            "angle/start/any/anything",
            "missing/any/turn",
            "angle/start/bad/any/turn",
        ] {
            assert!(CutChecks::parse(bad).is_err(), "{bad}");
        }
        // Keep a pass on one part from concealing a failure on another.
        let role = b.verification.editable_copy.paths[0].role;
        b.verification.native_study.preparation.cuts[0].differences.push("release");
        let r = summary(&[a.clone(), b.clone()]);
        assert!(require(&format!("angle/{role}/any/release")).check(&r, false).unwrap_err().contains("1 of 2"));
        require("angle/separation/any/release").check(&r, false).unwrap();
        b.verification.native_study.preparation.cuts[0].differences.retain(|k| *k != "release");
        b.verification.native_study.preparation.cuts[0].spans = None;
        assert!(require("angle/any/span-restarts").check(&summary(&[b.clone()]), false).is_err());
        b.verification.native_study.preparation.error = Some("incomplete".into());
        assert!(require("angle/any/release").check(&summary(&[a, b]), false).is_err());
        let mut r = Summary::default();
        r.repair_cut_groups.push(Group {
            section: "round",
            geometry: "projected-hole".into(),
            cuts: 1,
            compared: 1,
            role: "feature",
            matches: BTreeMap::from([("turn", 1)]),
        });
        let check = require("round/feature/projected-hole/turn");
        assert!(check.check(&r, false).is_err());
        check.check(&r, true).unwrap();
    }
}
