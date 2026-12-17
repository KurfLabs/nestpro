//! TU163. A separate post run may be given the straight lead dimensions
//! in addition to the requested lifts. Keep this comparison independent
//! of the scores on the unassisted study and the study with lifts alone.
use super::{Cut, POSITION_MM, Report, Serialize, block, distance, first_difference, restart};

pub(super) const CHECKS: &[&str] = &[
    "process-approach",
    "process-turn",
    "process-lift",
    "process-blocks",
    "process-contacts",
    "process-faces",
    "process-front-angles",
    "process-depths",
    "process-restarts",
    "process-restart-sides",
];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Process {
    pub setup: Option<super::setup::Check>,
    pub contacts: super::contacts::Check,
    pub restarts: restart::Check,
    pub points: usize,
    pub approach_gap_mm: f64,
    pub turn_gap_degrees: f64,
    pub head_down: bool,
    pub first_different_line: Option<usize>,
}

fn compare(original: &[Cut], main: &str, source: Result<(&[Cut], &str), String>) -> Result<Vec<Process>, String> {
    let (cuts, text) = source?;
    if cuts.len() != original.len()
        || cuts.iter().zip(original).any(|(c, a)| c.requested_head_down != a.requested_head_down)
    {
        return Err("The measured leads and lift choices need the complete original sequence.".into());
    }
    let l = main.split_inclusive('\n').collect::<Vec<_>>();
    let r = text.split_inclusive('\n').collect::<Vec<_>>();
    original
        .iter()
        .zip(cuts)
        .enumerate()
        .map(|(i, (a, b))| {
            let left = block(a, i + 1, &l)?;
            let right = block(b, i + 1, &r)?;
            Ok(Process {
                setup: super::setup::Check::compare(a, left, b, right),
                contacts: super::contacts::Check::compare(a, b),
                restarts: restart::Check::compare(a, left, b, right),
                points: b.points,
                approach_gap_mm: distance(a.from_mm, b.from_mm),
                turn_gap_degrees: (a.turn_degrees - b.turn_degrees).abs(),
                head_down: b.head_down,
                first_different_line: first_difference(left, right),
            })
        })
        .collect()
}

impl Report {
    pub(in crate::engine::tubebench::recover) fn process(
        &mut self,
        original: &[Cut],
        main: &str,
        source: Result<(&[Cut], &str), String>,
        leads: usize,
    ) {
        if self.error.is_some() {
            return;
        }
        let items = match compare(original, main, source) {
            Ok(v) => v,
            Err(e) => {
                self.process_error = Some(e);
                return;
            }
        };
        self.summary.measured_leads = leads;
        for (cut, data) in self.cuts.iter_mut().zip(items) {
            let tests = [
                data.approach_gap_mm <= POSITION_MM,
                data.turn_gap_degrees <= 0.01,
                data.head_down == cut.original_head_down,
                data.first_different_line.is_none(),
                data.contacts.matches(),
                data.contacts.same_faces(),
                data.contacts.front_angles(),
                data.contacts.depths(),
                data.restarts.exact(),
                data.restarts.sides(),
            ];
            for (&key, pass) in CHECKS.iter().zip(tests) {
                *self.summary.matches.entry(key).or_default() += usize::from(pass);
                if !pass {
                    cut.differences.push(key);
                }
            }
            self.summary.max_process_approach_mm = self.summary.max_process_approach_mm.max(data.approach_gap_mm);
            self.summary.max_process_turn_degrees = self.summary.max_process_turn_degrees.max(data.turn_gap_degrees);
            self.summary.include_setup("process-setup", data.setup.as_ref());
            if data.setup.as_ref().is_some_and(|s| !s.exact) {
                cut.differences.push("process-setup");
            }
            cut.process = Some(data);
        }
    }
}

pub(super) const SPAN_CHECKS: &[&str] = &[
    "span-points",
    "span-blocks",
    "span-contacts",
    "span-faces",
    "span-front-angles",
    "span-depths",
    "span-restarts",
    "span-restart-sides",
];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Spans {
    pub setup: Option<super::setup::Check>,
    pub contacts: super::contacts::Check,
    pub restarts: restart::Check,
    pub measured: bool,
    pub mark_heights: bool,
    pub points: usize,
    pub first_different_line: Option<usize>,
}

impl Report {
    /// TU183–185. Include the whole study. If there are no measurements
    /// to apply, the earlier comparison already has these inputs.
    pub(in crate::engine::tubebench::recover) fn spans(
        &mut self,
        original: &[Cut],
        main: &str,
        source: Option<Result<(&[Cut], &str), String>>,
        finishes: &super::super::finishes::Finishes,
        marks: &super::super::mark_heights::Marks,
    ) {
        self.summary.contour_openings = finishes.contour_openings;
        self.summary.wrapped_openings = finishes.wrapped_openings;
        self.summary.flat_openings =
            finishes.openings - finishes.projected_openings - finishes.contour_openings - finishes.wrapped_openings;
        self.summary.projected_openings = finishes.projected_openings;
        if self.error.is_some() {
            return;
        }
        if let Some(e) = &self.process_error {
            self.span_error = Some(e.clone());
            return;
        }
        let measured = finishes.measured.iter().map(|m| m.cut).collect::<std::collections::BTreeSet<_>>();
        if measured.len() != finishes.measured.len() || measured.iter().any(|&n| n == 0 || n > self.cuts.len()) {
            self.span_error = Some("A measured opening has no unique cut in the study.".into());
            return;
        }
        let heights = marks.measured.iter().map(|m| m.cut).collect::<std::collections::BTreeSet<_>>();
        if heights.len() != marks.measured.len()
            || heights.iter().any(|&n| n == 0 || n > self.cuts.len() || measured.contains(&n))
        {
            self.span_error = Some("A measured mark has no unique cut in the study.".into());
            return;
        }
        let data = match source {
            Some(s) => match compare(original, main, s) {
                Ok(p) => Some(p),
                Err(e) => {
                    self.span_error = Some(e);
                    return;
                }
            },
            None if measured.is_empty() && heights.is_empty() && self.cuts.iter().all(|c| c.process.is_some()) => None,
            None => {
                self.span_error = Some("Missing a study with the measured finishing spans.".into());
                return;
            }
        };
        self.summary.measured_finishes = measured.len();
        self.summary.measured_marks = heights.len();
        self.summary.skipped_mark_heights = marks.skipped.len();
        for m in &marks.measured {
            self.summary.chord_starts += usize::from(m.heights.chord_start);
            self.summary.mark_offsets += m.heights.measured.as_ref().map_or(0, |m| m.offsets.len());
        }
        for (i, cut) in self.cuts.iter_mut().enumerate() {
            let item = match &data {
                Some(v) => &v[i],
                None => cut.process.as_ref().unwrap(),
            };
            let exact = item.first_different_line.is_none();
            self.summary.span_restarts.add(&item.restarts.totals);
            self.summary.include_setup("span-setup", item.setup.as_ref());
            if item.setup.as_ref().is_some_and(|s| !s.exact) {
                cut.differences.push("span-setup");
            }
            let spans = Spans {
                setup: item.setup.clone(),
                contacts: item.contacts.clone(),
                restarts: item.restarts.clone(),
                measured: measured.contains(&cut.cut),
                mark_heights: heights.contains(&cut.cut),
                points: item.points,
                first_different_line: item.first_different_line,
            };
            self.summary.matching_finishes += usize::from(spans.measured && exact);
            self.summary.matching_measured_marks += usize::from(spans.mark_heights && exact);
            for (&key, pass) in SPAN_CHECKS.iter().zip([
                spans.points == cut.original_points,
                exact,
                spans.contacts.matches(),
                spans.contacts.same_faces(),
                spans.contacts.front_angles(),
                spans.contacts.depths(),
                spans.restarts.exact(),
                spans.restarts.sides(),
            ]) {
                *self.summary.matches.entry(key).or_default() += usize::from(pass);
                if !pass {
                    cut.differences.push(key);
                }
            }
            cut.spans = Some(spans);
        }
    }
}
