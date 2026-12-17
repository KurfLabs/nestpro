//! TU94–96. A study must go through the same native post as a part
//! drawn by hand. Compare its prepared product points, never its leads,
//! with the corresponding original contour. Keep this separate from
//! both the drawing fit and the saved program text.
use super::{Drawing, Input, Status, face, material, measure, preparation};
use crate::engine::{tubebench::fresh, tubelt8, tubeplan};
use crate::lt8::trace;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Study {
    pub status: &'static str,
    pub cut: Option<usize>,
    pub error: Option<String>,
    pub distances: Distances,
    pub notices: Vec<String>,
    pub preparation: preparation::Report,
    pub fresh: fresh::Pair,
}

impl Default for Study {
    fn default() -> Self {
        Self {
            status: "unavailable",
            cut: None,
            error: None,
            distances: Default::default(),
            notices: Vec::new(),
            preparation: Default::default(),
            fresh: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Distances {
    pub paths: usize,
    pub source_points: usize,
    pub prepared_points: usize,
    pub source_to_prepared_mm: f64,
    pub prepared_to_source_mm: f64,
}

impl Distances {
    pub fn add(&mut self, other: &Self) {
        self.paths += other.paths;
        self.source_points += other.source_points;
        self.prepared_points += other.prepared_points;
        self.source_to_prepared_mm = self.source_to_prepared_mm.max(other.source_to_prepared_mm);
        self.prepared_to_source_mm = self.prepared_to_source_mm.max(other.prepared_to_source_mm);
    }
}

// TU894–895. Change only the travel requests. Compare the resulting
// program to the saved files independently of the motion choices.
fn estimate(
    fresh: &mut fresh::Pair,
    input: &Input<'_>,
    original: &[trace::Cut],
    main: &str,
    study: Result<tubelt8::Review, String>,
) -> Result<(), String> {
    let review = study?;
    let [p] = review.programs.as_slice() else {
        return Err("Expected a single new program.".into());
    };
    let plan = p.estimated_transfers.as_ref().ok_or("No estimated transfers.")?;
    if p.trace.len() != original.len() || plan.len() + 1 != original.len() {
        return Err("The new program has a different number of cuts. Check the high-X start.".into());
    }
    let a = main.lines().collect::<Vec<_>>();
    let b = p.main_program.lines().collect::<Vec<_>>();
    let mut matched = 0;
    for (i, (saved, new)) in original.iter().zip(&p.trace).enumerate() {
        if preparation::block(saved, i + 1, &a)? == preparation::block(new, i + 1, &b)? {
            matched += 1;
        }
    }
    fresh.transfers = Some(tubelt8::transfers::Comparison::compare(plan, |n| original[n - 1].requested_head_down));
    fresh.estimated_blocks = matched;
    fresh.estimated_cuts = original.len();
    fresh.estimated = fresh::Run::compare(input, &review);
    Ok(())
}

impl Study {
    pub(in crate::engine::tubebench) fn check(
        input: &Input<'_>,
        drawing: &Drawing,
        fit: &Status,
        original: &[trace::Cut],
        main: &str,
    ) -> Self {
        let mut result = Self { status: "refused", ..Default::default() };
        let study = |requests: String, leads: bool, finishes: bool| {
            let mut profile = tubelt8::Profile::from_part(input.bytes, Some(input.slot))?;
            profile.down_before = requests;
            let mut p = drawing.copy(
                "Preview",
                material::UNRESOLVED,
                "",
                1,
                leads,
                finishes && !drawing.finishes.measured.is_empty(),
            )?;
            if finishes && !drawing.mark_heights.measured.is_empty() {
                drawing.mark_heights.apply(&mut p)?;
            }
            tubelt8::Review::make("Preview", &[p], None, tubeplan::Target::Part(0), &profile, &drawing.source_grade)
        };
        let review = match study(String::new(), false, false) {
            Err(e) => {
                result.error = Some(e);
                return result;
            }
            Ok(review) => review,
        };
        let [program] = review.programs.as_slice() else {
            result.error = Some("Expected exactly one new part program.".into());
            return result;
        };
        result.notices.clone_from(&program.notices);
        // TU386. Read saved output records independently of the path replay.
        result.fresh.automatic = fresh::Run::compare(input, &review);
        if let Err(e) = estimate(&mut result.fresh, input, original, main, study("estimate".into(), false, false)) {
            result.fresh.estimated = fresh::Run::refused(&e);
        }
        // TU146. Carry just the incoming move request. Let the post
        // decide the resulting lift with the new path and tool directions.
        let requests =
            original.iter().filter(|c| c.requested_head_down).map(|c| c.number.to_string()).collect::<Vec<_>>();
        let second = if requests.is_empty() || original.len() != program.trace.len() {
            None
        } else {
            Some(study(requests.join(","), false, false))
        };
        let supplied = match &second {
            Some(Ok(v)) => {
                v.programs.first().ok_or_else(|| "Missing the study with supplied lift choices.".to_string())
            }
            Some(Err(e)) => Err(e.clone()),
            None => Ok(program),
        };
        result.preparation = preparation::Report::with_travel(
            original,
            main,
            &program.trace,
            &program.main_program,
            supplied.clone().map(|c| (c.trace.as_slice(), c.main_program.as_str())),
        );
        let leads = drawing.straight_leads.openings;
        let finishes = drawing.finishes.measured.len();
        result.fresh.head_down_requests = requests.len();
        result.fresh.leads = leads;
        result.fresh.finishes = finishes;
        result.fresh.mark_heights = drawing.mark_heights.measured.len();
        let has_readings = finishes > 0 || result.fresh.mark_heights > 0;
        if leads == 0 && !has_readings {
            result.fresh.measured = match &second {
                Some(Ok(r)) => fresh::Run::compare(input, r),
                Some(Err(e)) => fresh::Run::refused(e),
                None => result.fresh.automatic.clone(),
            };
        }
        if result.preparation.error.is_none() {
            if leads == 0 {
                result.preparation.process(
                    original,
                    main,
                    supplied.map(|c| (c.trace.as_slice(), c.main_program.as_str())),
                    0,
                );
            } else {
                drop(second);
                let process = study(requests.join(","), true, false);
                if !has_readings && let Ok(r) = &process {
                    result.fresh.measured = fresh::Run::compare(input, r);
                }
                result.preparation.process(
                    original,
                    main,
                    process.as_ref().map_err(Clone::clone).and_then(|v| {
                        v.programs
                            .first()
                            .map(|c| (c.trace.as_slice(), c.main_program.as_str()))
                            .ok_or_else(|| "Missing the study with measured leads.".to_string())
                    }),
                    leads,
                );
            }
        }
        let spans = (has_readings && result.preparation.error.is_none() && result.preparation.process_error.is_none())
            .then(|| study(requests.join(","), leads > 0, true));
        result.preparation.spans(
            original,
            main,
            spans.as_ref().map(|v| {
                v.as_ref().map_err(Clone::clone).and_then(|review| {
                    review
                        .programs
                        .first()
                        .map(|c| (c.trace.as_slice(), c.main_program.as_str()))
                        .ok_or_else(|| "Missing the study with finishing spans.".to_string())
                })
            }),
            &drawing.finishes,
            &drawing.mark_heights,
        );
        if let Some(Ok(r)) = &spans {
            result.fresh.measured = fresh::Run::compare(input, r);
        }
        // TU387. A failed transfer cannot fall back to a less specific
        // pass and be counted as a successful measured comparison.
        let prep = &result.preparation;
        if let Some(e) = prep
            .error
            .as_ref()
            .or(prep.supplied_error.as_ref())
            .or(prep.process_error.as_ref())
            .or(prep.span_error.as_ref())
        {
            result.fresh.measured = fresh::Run::refused(e);
        }
        match result.compare(input, fit, program) {
            Ok(()) => result.status = "match",
            Err(e) => {
                result.status = "different";
                result.error = Some(e);
            }
        }
        result
    }

    fn compare(&mut self, input: &Input<'_>, fit: &Status, program: &tubelt8::Design) -> Result<(), String> {
        let source = &input.cam;
        let count = source.contours.len();
        if count == 0 || fit.paths.len() != count || program.trace.len() != count || program.cuts.len() != count {
            return Err(format!(
                "Found {count} original paths and {} prepared paths. Check whether the stock trim supplies the start.",
                program.trace.len()
            ));
        }
        let mut budget = measure::MAX_PAIRS;
        for (i, original) in source.contours.iter().enumerate() {
            let number = i + 1;
            self.cut = Some(number);
            let item = &fit.paths[i];
            let cut = &program.cuts[i];
            let trace = &program.trace[i];
            let role = if !program.stock_trim_start && i == 0 {
                "start"
            } else if number == count {
                "separation"
            } else if cut.open && trace.faces.iter().all(|f| f.code == face::SCRAP_SPLIT) {
                "scrap-split"
            } else if cut.marking {
                "mark"
            } else {
                "feature"
            };
            if item.role != role
                || item.cut != number
                || trace.number != number
                || (trace.operation == "Mark") != cut.marking
            {
                return Err(format!(
                    "The saved {} is a prepared {role} or the order changed. Check the cut sequence.",
                    item.role
                ));
            }
            if trace.program_lines[0] == 0 || trace.program_lines[0] > trace.program_lines[1] {
                return Err("The trace does not identify a main program range.".into());
            }
            let mut prepared = Vec::new();
            let code = if role == "scrap-split" { face::SCRAP_SPLIT } else { face::CUT };
            for f in trace.faces.iter().filter(|f| f.code == code) {
                if f.path.len() != f.point_count || f.path.len() < 2 {
                    return Err("Missing a complete prepared cutting face.".into());
                }
                for q in &f.path {
                    let [x, y, z] = q.position_mm;
                    prepared.push([source.length - x, y, z]);
                }
            }
            let m = measure::Measure::positions(source.length, original, &prepared, &mut budget)?;
            self.distances.add(&Distances {
                paths: m.contours,
                source_points: m.original_points,
                prepared_points: m.drawing_points,
                source_to_prepared_mm: m.original_to_drawing_mm,
                prepared_to_source_mm: m.drawing_to_original_mm,
            });
        }
        self.cut = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubebench::{fixture, review, score_file, summary};

    #[test]
    fn saved_outputs_and_newly_prepared_product_paths_are_independent_checks() {
        let b = fixture::compact(|_| {});
        let input = Input::read(&b, None).unwrap();
        let programs = review(&b, None).unwrap();
        let v = &programs.verification;
        let fit = &v.editable_copy;
        assert!(v.verified() && fit.available);
        assert_eq!(v.native_study.status, "match", "{:?}", v.native_study);
        assert_eq!(v.native_study.distances.paths, 3);
        assert!(v.cases.contains("native-study"));
        let a = score_file("DEMO", &b, None, 0);
        let s = summary(&[a.clone(), a]);
        assert_eq!(s.matching_studies, 2);
        assert_eq!(s.distinct_verified_studies, 1);
        assert_eq!(s.study_distances.paths, 6);
        let d = programs.drawing.unwrap();
        let profile = tubelt8::Profile::from_part(&b, Some(1)).unwrap();
        let part = d.part("DEMO", 1, "Steel", 1).unwrap();
        let make = || {
            tubelt8::Review::make(
                "DEMO",
                std::slice::from_ref(&part),
                None,
                tubeplan::Target::Part(0),
                &profile,
                &d.source_grade,
            )
            .unwrap()
            .programs
            .remove(0)
        };
        let mismatch = |program: &tubelt8::Design| {
            let mut test = Study::default();
            assert!(test.compare(&input, fit, program).is_err());
            assert_eq!(test.cut, Some(2));
        };
        let mut p = make();
        p.trace[1].faces.iter_mut().find(|f| f.code == face::CUT).unwrap().path[0].position_mm[1] += 0.2;
        mismatch(&p);
        let mut p = make();
        p.trace[1].faces.iter_mut().find(|f| f.code == face::CUT).unwrap().path.pop();
        mismatch(&p);
        let mut p = make();
        p.trace[1].operation = "Mark";
        mismatch(&p);
        let mut p = make();
        p.cuts[1].marking = true;
        mismatch(&p);
        let mut p = make();
        p.trace[1].number += 1;
        mismatch(&p);
        let mut p = make();
        p.trace.pop();
        assert!(Study::default().compare(&input, fit, &p).is_err());
        let mut d = d;
        d.source_grade = "DEMO-MISSING".into();
        let refused = Study::check(&input, &d, fit, &[], "");
        assert_eq!(refused.status, "refused");
        assert_eq!(refused.distances.paths, 0);
        assert!(v.verified());
    }
}
