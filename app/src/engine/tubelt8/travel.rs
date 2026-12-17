//! TU144–145. Incoming travel is a choice for one study, indexed by
//! program then by prepared cut. The same part on a shared start can
//! have different cut numbers. Never carry the choice into the drawing.
use super::{super::tubecam::TubeCam, transfers};
use std::collections::{BTreeMap, BTreeSet};

// TU892. Keep the old manual request map in the review signature.
// An estimated study carries a separate, versioned policy.
#[derive(serde::Serialize)]
#[serde(untagged)]
pub(super) enum Requests {
    Manual(BTreeMap<usize, BTreeSet<usize>>),
    Estimate(&'static str),
}
impl Requests {
    pub(super) fn parse(text: &str) -> Result<Self, String> {
        let mut requests = BTreeMap::<usize, BTreeSet<usize>>::new();
        if text.trim().is_empty() {
            return Ok(Self::Manual(requests));
        }
        if text.trim().eq_ignore_ascii_case("estimate") {
            return Ok(Self::Estimate("estimate-v1"));
        }
        let invalid = "For down_before give estimate on its own, cut numbers such as 2,4 or program and cut such as 2:3. Check the numbered LT8 trace.";
        let number = |s: &str| s.trim().parse::<usize>().ok().filter(|n| *n > 0).ok_or(invalid);
        for item in text.split(',') {
            let (program, cut) = item.split_once(':').unwrap_or(("1", item));
            let (program, cut) = (number(program)?, number(cut)?);
            if cut == 1 {
                return Err("The first cut has no previous cut. Choose cut 2 or later for down_before.".into());
            }
            if !requests.entry(program).or_default().insert(cut) {
                return Err(format!("List program {program} cut {cut} only once in down_before."));
            }
        }
        Ok(Self::Manual(requests))
    }

    pub(super) fn apply(&mut self, program: usize, cam: &mut TubeCam) -> Result<Option<Vec<transfers::Move>>, String> {
        let Self::Manual(requests) = self else {
            let moves = transfers::forward(cam);
            for m in &moves {
                cam.rapids[m.to - 1].kind = if m.request_down { 10 } else { 20 };
            }
            return Ok(Some(moves));
        };
        let Some(cuts) = requests.remove(&program) else { return Ok(None) };
        for cut in cuts {
            if cut > cam.contours.len() || cut >= cam.rapids.len() {
                return Err(format!(
                    "Program {program} has {} cuts. Check down_before at cut {cut}, including a shared or trimmed start.",
                    cam.contours.len()
                ));
            }
            cam.rapids[cut - 1].kind = 10;
        }
        Ok(None)
    }
    pub(super) fn finish(self) -> Result<(), String> {
        if let Self::Manual(requests) = self
            && let Some(program) = requests.keys().next()
        {
            return Err(format!(
                "Program {program} is absent. Use a program number from the LT8 study for down_before."
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cut_numbers_are_one_based_unique_per_program_and_exclude_the_first_move() {
        for t in ["1", "1,2", "0", "0:2", "2,1:2", "1:2:3", "3,", "2:0", "2.5", "2,,4", "-2"] {
            assert!(Requests::parse(t).is_err(), "{t}");
        }
        let r = Requests::parse(" 2, 2:2, 1:4 ").unwrap();
        let Requests::Manual(ref keys) = r else { panic!() };
        assert_eq!(keys[&1], BTreeSet::from([2, 4]));
        assert_eq!(keys[&2], BTreeSet::from([2]));
        assert!(r.finish().is_err());
        let blank = Requests::parse(" ").unwrap();
        assert_eq!(serde_json::to_string(&blank).unwrap(), "{}");
        blank.finish().unwrap();
        let estimated = Requests::parse(" EstiMate ").unwrap();
        assert_eq!(serde_json::to_value(&estimated).unwrap(), "estimate-v1");
        estimated.finish().unwrap();
        assert!(Requests::parse("estimate,2").is_err());
    }
}
