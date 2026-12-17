//! TU122–125. Compare the two prepared traces by cut number, in addition
//! to the nominal drawing fit. Preserve different start positions even
//! when a closed outline agrees after rotation.
use super::{V3, face};
use crate::lt8::trace::{Cut, Face, Point};
use serde::Serialize;
use std::collections::BTreeMap;

mod contacts;
mod order;
mod process;
mod restart;
mod setup;
#[cfg(test)]
mod tests;

const POSITION_MM: f64 = 0.025;
const TRAVEL_MM: f64 = 0.05;
const TOOL_DEGREES: f64 = 0.1;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Report {
    pub error: Option<String>,
    pub supplied_error: Option<String>,
    pub process_error: Option<String>,
    pub span_error: Option<String>,
    pub summary: Counts,
    pub cuts: Vec<Compared>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Counts {
    pub cuts: usize,
    pub setups: BTreeMap<&'static str, setup::Totals>,
    pub restarts: restart::Totals,
    pub span_restarts: restart::Totals,
    pub original_down_requests: usize,
    pub original_head_down: usize,
    pub native_head_down: usize,
    pub supplied_head_down: usize,
    pub measured_leads: usize,
    pub flat_openings: usize,
    pub projected_openings: usize,
    pub contour_openings: usize,
    pub wrapped_openings: usize,
    pub measured_finishes: usize,
    pub matching_finishes: usize,
    pub measured_marks: usize,
    pub matching_measured_marks: usize,
    pub chord_starts: usize,
    pub mark_offsets: usize,
    pub skipped_mark_heights: usize,
    pub max_process_approach_mm: f64,
    pub max_process_turn_degrees: f64,
    pub matches: BTreeMap<&'static str, usize>,
    pub max_ordered_gap_mm: f64,
    pub max_entry_gap_mm: f64,
    pub max_tool_gap_degrees: f64,
}

impl Counts {
    fn include_setup(&mut self, key: &'static str, check: Option<&setup::Check>) {
        if let Some(check) = check {
            self.setups.entry(key).or_default().include(check);
            *self.matches.entry(key).or_default() += usize::from(check.exact);
        }
    }

    fn include(&mut self, item: &Compared) {
        self.include_setup("setup", item.setup.as_ref());
        self.include_setup("supplied-setup", item.supplied_setup.as_ref());
        self.cuts += 1;
        self.restarts.add(&item.restarts.totals);
        self.original_down_requests += usize::from(item.original_down_request);
        self.original_head_down += usize::from(item.original_head_down);
        self.native_head_down += usize::from(item.native_head_down);
        self.supplied_head_down += usize::from(item.supplied_head_down == Some(true));
        for &key in CHECKS {
            *self.matches.entry(key).or_default() += usize::from(!item.differences.contains(&key));
        }
        self.max_ordered_gap_mm = self.max_ordered_gap_mm.max(item.ordered_gap_mm);
        self.max_entry_gap_mm = self.max_entry_gap_mm.max(item.entry_gap_mm);
        self.max_tool_gap_degrees = self.max_tool_gap_degrees.max(item.tool_gap_degrees);
    }

    pub fn add(&mut self, other: &Counts) {
        self.cuts += other.cuts;
        for (&key, data) in &other.setups {
            self.setups.entry(key).or_default().add(data);
        }
        self.restarts.add(&other.restarts);
        self.span_restarts.add(&other.span_restarts);
        self.original_down_requests += other.original_down_requests;
        self.original_head_down += other.original_head_down;
        self.native_head_down += other.native_head_down;
        self.supplied_head_down += other.supplied_head_down;
        self.measured_leads += other.measured_leads;
        self.flat_openings += other.flat_openings;
        self.projected_openings += other.projected_openings;
        self.contour_openings += other.contour_openings;
        self.wrapped_openings += other.wrapped_openings;
        self.measured_finishes += other.measured_finishes;
        self.measured_marks += other.measured_marks;
        self.matching_measured_marks += other.matching_measured_marks;
        self.chord_starts += other.chord_starts;
        self.mark_offsets += other.mark_offsets;
        self.skipped_mark_heights += other.skipped_mark_heights;
        self.matching_finishes += other.matching_finishes;
        self.max_process_approach_mm = self.max_process_approach_mm.max(other.max_process_approach_mm);
        self.max_process_turn_degrees = self.max_process_turn_degrees.max(other.max_process_turn_degrees);
        for (&k, &n) in &other.matches {
            *self.matches.entry(k).or_default() += n;
        }
        self.max_ordered_gap_mm = self.max_ordered_gap_mm.max(other.max_ordered_gap_mm);
        self.max_entry_gap_mm = self.max_entry_gap_mm.max(other.max_entry_gap_mm);
        self.max_tool_gap_degrees = self.max_tool_gap_degrees.max(other.max_tool_gap_degrees);
    }

    pub fn count(&self, key: &str) -> usize {
        self.matches.get(key).copied().unwrap_or_default()
    }
    pub fn all(&self, key: &str) -> bool {
        self.cuts > 0 && self.count(key) == self.cuts
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Compared {
    pub cut: usize,
    pub differences: Vec<&'static str>,
    pub original_points: usize,
    pub native_points: usize,
    pub ordered_gap_mm: f64,
    pub length_difference_mm: f64,
    pub phase_mm: f64,
    pub tool_gap_degrees: f64,
    pub approach_gap_mm: f64,
    pub entry_gap_mm: f64,
    pub finish_gap_mm: f64,
    pub exit_gap_mm: f64,
    pub original_down_request: bool,
    pub original_head_down: bool,
    pub native_head_down: bool,
    pub supplied_head_down: Option<bool>,
    pub supplied_first_different_line: Option<usize>,
    pub setup: Option<setup::Check>,
    pub supplied_setup: Option<setup::Check>,
    pub contacts: contacts::Check,
    pub supplied_contacts: Option<contacts::Check>,
    pub restarts: restart::Check,
    pub supplied_restarts: Option<restart::Check>,
    pub process: Option<process::Process>,
    pub spans: Option<process::Spans>,
    pub original_kerf_side: u8,
    pub native_kerf_side: u8,
    pub original_rows: Vec<i64>,
    pub native_rows: Vec<i64>,
    pub original_lines: [usize; 2],
    pub native_lines: [usize; 2],
    /// One based within this cut, including its setup.
    pub first_different_line: Option<usize>,
}

fn distance(a: V3, b: V3) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

fn product(f: &Face) -> bool {
    matches!(f.code, face::CUT | face::SCRAP_SPLIT)
}
fn product_points(c: &Cut) -> Vec<&Point> {
    c.faces.iter().filter(|f| product(f)).flat_map(|f| &f.path).collect()
}
fn rows(c: &Cut) -> Vec<i64> {
    let mut list = c.faces.iter().filter(|f| product(f)).map(|f| f.assigned_row).collect::<Vec<_>>();
    list.dedup();
    list
}

type Stage = (u16, i64, bool);
fn stages(c: &Cut) -> Vec<(Stage, V3)> {
    let mut list = Vec::new();
    for f in &c.faces {
        let key = (f.code, f.assigned_row, f.tracking);
        if list.last().is_none_or(|&(k, _)| k != key) {
            list.push((key, f.path[0].position_mm));
        }
    }
    list
}
fn switches(c: &Cut) -> Vec<(u8, V3)> {
    c.faces
        .iter()
        .flat_map(|f| &f.path)
        .filter(|p| p.laser_switch != 0)
        .map(|p| (p.laser_switch, p.position_mm))
        .collect()
}
fn same_order<T: PartialEq>(a: &[(T, V3)], b: &[(T, V3)]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(l, r)| l.0 == r.0)
}
fn same_stations<T: PartialEq>(a: &[(T, V3)], b: &[(T, V3)]) -> bool {
    same_order(a, b) && a.iter().zip(b).all(|(l, r)| distance(l.1, r.1) <= POSITION_MM)
}
fn same_option(a: Option<V3>, b: Option<V3>) -> bool {
    match (a, b) {
        (Some(p), Some(q)) => distance(p, q) <= POSITION_MM,
        (None, None) => true,
        _ => false,
    }
}
fn release(c: &Cut) -> Option<V3> {
    c.release_face.map(|i| c.faces[i - 1].path[0].position_mm)
}

pub(super) fn block<'a>(cut: &Cut, n: usize, lines: &'a [&'a str]) -> Result<&'a [&'a str], String> {
    let [start, end] = cut.program_lines;
    let full = cut.number == n
        && cut.points > 0
        && cut.points == cut.faces.iter().map(|f| f.path.len()).sum::<usize>()
        && cut.faces.iter().all(|f| !f.path.is_empty() && f.point_count == f.path.len())
        && cut.release_face.is_none_or(|i| i > 0 && i <= cut.faces.len());
    if !full || start == 0 || end < start || end > lines.len() {
        return Err(format!("Cut {n} needs a complete trace and its main program lines."));
    }
    Ok(&lines[start - 1..end])
}

fn first_difference(l: &[&str], r: &[&str]) -> Option<usize> {
    l.iter()
        .zip(r)
        .position(|(x, y)| x != y)
        .or_else(|| (l.len() != r.len()).then_some(l.len().min(r.len())))
        .map(|k| k + 1)
}

fn compare(
    n: usize,
    a: &Cut,
    b: &Cut,
    l: &[&str],
    r: &[&str],
    supplied: Option<(&Cut, &[&str])>,
) -> Result<Compared, String> {
    let l = block(a, n, l)?;
    let r = block(b, n, r)?;
    let line = first_difference(l, r);
    let setup = setup::Check::compare(a, l, b, r);
    let mut supplied_setup = None;
    let restarts = restart::Check::compare(a, l, b, r);
    let (supplied_head_down, supplied_first_different_line, supplied_restarts) = if let Some((c, lines)) = supplied {
        let supplied_block = block(c, n, lines)?;
        supplied_setup = setup::Check::compare(a, l, c, supplied_block);
        (Some(c.head_down), first_difference(l, supplied_block), Some(restart::Check::compare(a, l, c, supplied_block)))
    } else {
        (None, None, None)
    };
    let contacts = contacts::Check::compare(a, b);
    let supplied_contacts = supplied.map(|(c, _)| contacts::Check::compare(a, c));
    let u = product_points(a);
    let v = product_points(b);
    let cyclic = matches!(a.operation, "Closed cut" | "End cut") && a.operation == b.operation;
    let travel = order::compare(&u, &v, cyclic).map_err(|e| format!("Cut {n}. {e}"))?;
    let approach = distance(a.from_mm, b.from_mm);
    let entry = distance(u[0].position_mm, v[0].position_mm);
    let finish = distance(u.last().unwrap().position_mm, v.last().unwrap().position_mm);
    let exit = distance(a.to_mm, b.to_mm);
    let (original_rows, native_rows) = (rows(a), rows(b));
    let (x, y) = (stages(a), stages(b));
    let (on_a, on_b) = (switches(a), switches(b));
    let results = [
        ("operation", a.operation == b.operation),
        ("ordered", travel.ordered_mm <= TRAVEL_MM),
        ("tool", travel.tool_degrees <= TOOL_DEGREES),
        ("approach", approach <= POSITION_MM),
        ("entry", entry <= POSITION_MM),
        ("finish", finish <= POSITION_MM),
        ("exit", exit <= POSITION_MM),
        ("kerf", a.kerf_side == b.kerf_side),
        ("rows", original_rows == native_rows),
        ("stages", same_order(&x, &y)),
        ("changes", same_stations(&x, &y)),
        ("switches", same_order(&on_a, &on_b)),
        ("events", same_stations(&on_a, &on_b)),
        ("sample", same_option(a.height_sample_mm, b.height_sample_mm)),
        ("release", same_option(release(a), release(b))),
        ("turn", (a.turn_degrees - b.turn_degrees).abs() <= 0.01),
        ("points", a.points == b.points),
        ("contacts", contacts.matches()),
        ("faces", contacts.same_faces()),
        ("front-angles", contacts.front_angles()),
        ("depths", contacts.depths()),
        ("blocks", line.is_none()),
        ("restarts", restarts.exact()),
        ("restart-sides", restarts.sides()),
        ("lift", a.head_down == b.head_down),
        ("supplied-lift", supplied_head_down == Some(a.head_down)),
        ("supplied-contacts", supplied_contacts.as_ref().is_some_and(contacts::Check::matches)),
        ("supplied-faces", supplied_contacts.as_ref().is_some_and(contacts::Check::same_faces)),
        ("supplied-front-angles", supplied_contacts.as_ref().is_some_and(contacts::Check::front_angles)),
        ("supplied-depths", supplied_contacts.as_ref().is_some_and(contacts::Check::depths)),
        ("supplied-blocks", supplied.is_some() && supplied_first_different_line.is_none()),
        ("supplied-restarts", supplied_restarts.as_ref().is_some_and(restart::Check::exact)),
        ("supplied-restart-sides", supplied_restarts.as_ref().is_some_and(restart::Check::sides)),
    ];
    debug_assert!(results.iter().map(|r| r.0).eq(CHECKS.iter().copied()));
    let mut differences: Vec<_> = results.into_iter().filter_map(|(key, ok)| (!ok).then_some(key)).collect();
    for (key, comparison) in [("setup", &setup), ("supplied-setup", &supplied_setup)] {
        if comparison.as_ref().is_some_and(|s| !s.exact) {
            differences.push(key);
        }
    }
    Ok(Compared {
        cut: n,
        differences,
        original_points: a.points,
        native_points: b.points,
        ordered_gap_mm: travel.ordered_mm,
        length_difference_mm: travel.length_difference_mm,
        phase_mm: travel.phase_mm,
        tool_gap_degrees: travel.tool_degrees,
        approach_gap_mm: approach,
        entry_gap_mm: entry,
        finish_gap_mm: finish,
        exit_gap_mm: exit,
        original_down_request: a.requested_head_down,
        original_head_down: a.head_down,
        native_head_down: b.head_down,
        supplied_head_down,
        supplied_first_different_line,
        setup,
        supplied_setup,
        contacts,
        supplied_contacts,
        restarts,
        supplied_restarts,
        process: None,
        spans: None,
        original_kerf_side: a.kerf_side,
        native_kerf_side: b.kerf_side,
        original_rows,
        native_rows,
        original_lines: a.program_lines,
        native_lines: b.program_lines,
        first_different_line: line,
    })
}

impl Report {
    #[cfg(test)]
    fn compare(original: &[Cut], original_main: &str, native: &[Cut], native_main: &str) -> Self {
        let mut report = Self::with_travel(original, original_main, native, native_main, Ok((native, native_main)));
        report.process(original, original_main, Ok((native, native_main)), 0);
        report.spans(original, original_main, None, &Default::default(), &Default::default());
        report
    }

    /// TU146–147. Score the post with an extra supplied process choice
    /// independently. Keep every byte in both comparisons.
    pub(super) fn with_travel(
        original: &[Cut],
        original_main: &str,
        native: &[Cut],
        native_main: &str,
        supplied: Result<(&[Cut], &str), String>,
    ) -> Self {
        let mut out = Self::default();
        if original.is_empty() || original.len() != native.len() {
            out.error = Some("The two studies need the same nonzero number of prepared cuts.".into());
            return out;
        }
        let l = original_main.split_inclusive('\n').collect::<Vec<_>>();
        let r = native_main.split_inclusive('\n').collect::<Vec<_>>();
        let supplied = match supplied {
            Ok((cuts, text))
                if cuts.len() == original.len()
                    && cuts.iter().zip(original).all(|(c, a)| c.requested_head_down == a.requested_head_down) =>
            {
                Some((cuts, text.split_inclusive('\n').collect::<Vec<_>>()))
            }
            Ok(_) => {
                out.supplied_error =
                    Some("The supplied lift requests could not be matched to all prepared cuts.".into());
                None
            }
            Err(e) => {
                out.supplied_error = Some(e);
                None
            }
        };
        for (i, (a, b)) in original.iter().zip(native).enumerate() {
            let extra = supplied.as_ref().map(|(cuts, lines)| (&cuts[i], lines.as_slice()));
            match compare(i + 1, a, b, &l, &r, extra) {
                Ok(item) => {
                    out.summary.include(&item);
                    out.cuts.push(item);
                }
                // Incomplete results must not count towards a batch total.
                Err(e) => return Self { error: Some(e), ..Self::default() },
            }
        }
        out
    }
}

const CHECKS: &[&str] = &[
    "operation",
    "ordered",
    "tool",
    "approach",
    "entry",
    "finish",
    "exit",
    "kerf",
    "rows",
    "stages",
    "changes",
    "switches",
    "events",
    "sample",
    "release",
    "turn",
    "points",
    "contacts",
    "faces",
    "front-angles",
    "depths",
    "blocks",
    "restarts",
    "restart-sides",
    "lift",
    "supplied-lift",
    "supplied-contacts",
    "supplied-faces",
    "supplied-front-angles",
    "supplied-depths",
    "supplied-blocks",
    "supplied-restarts",
    "supplied-restart-sides",
];
pub(in crate::engine::tubebench) fn keys() -> impl Iterator<Item = &'static str> {
    CHECKS.iter().chain(process::CHECKS).chain(process::SPAN_CHECKS).chain(setup::KEYS).copied()
}

impl Compared {
    fn setup_for(&self, key: &str) -> Option<&setup::Check> {
        match key {
            "setup" => self.setup.as_ref(),
            "supplied-setup" => self.supplied_setup.as_ref(),
            "process-setup" => self.process.as_ref()?.setup.as_ref(),
            "span-setup" => self.spans.as_ref()?.setup.as_ref(),
            _ => None,
        }
    }

    /// TU237. A skipped process study has no differences to list. It
    /// must not receive credit for an untested stage.
    pub(in crate::engine::tubebench) fn passed(&self, key: &'static str) -> bool {
        if setup::KEYS.contains(&key) {
            return self.setup_for(key).is_some_and(|s| s.exact);
        }
        if key.starts_with("supplied-") && self.supplied_contacts.is_none()
            || key.starts_with("process-") && self.process.is_none()
            || key.starts_with("span-") && self.spans.is_none()
        {
            return false;
        }
        !self.differences.contains(&key)
    }
}

pub struct Required(Vec<&'static str>);
impl Required {
    pub fn parse(spec: &str) -> Result<Self, String> {
        let options = keys().collect::<Vec<_>>();
        if spec.trim().eq_ignore_ascii_case("all") {
            return Ok(Self(options));
        }
        let mut keys = Vec::new();
        for key in spec.split(',') {
            let Some(k) = options.iter().copied().find(|s| s.eq_ignore_ascii_case(key.trim())) else {
                return Err(format!("Use preparation=all or a comma-separated selection of {}.", options.join(", ")));
            };
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
        Ok(Self(keys))
    }
    pub fn check(&self, report: &Report) -> Result<(), String> {
        if let Some(e) = &report.error {
            return Err(e.clone());
        }
        if report.summary.cuts == 0 || report.summary.cuts != report.cuts.len() {
            return Err("No complete prepared cut comparison.".into());
        }
        if self.0.iter().any(|k| k.starts_with("supplied-"))
            && let Some(e) = &report.supplied_error
        {
            return Err(e.clone());
        }
        if self.0.iter().any(|k| process::CHECKS.contains(k) || *k == "process-setup") {
            if let Some(e) = &report.process_error {
                return Err(e.clone());
            }
            if report.cuts.iter().any(|c| c.process.is_none()) {
                return Err("Missing the study with measured lead dimensions.".into());
            }
        }
        if self.0.iter().any(|k| process::SPAN_CHECKS.contains(k) || *k == "span-setup") {
            if let Some(e) = &report.span_error {
                return Err(e.clone());
            }
            if report.cuts.iter().any(|c| c.spans.is_none()) {
                return Err("Missing the study with finishing spans.".into());
            }
        }
        for item in &report.cuts {
            if let Some(key) = self.0.iter().find(|k| !item.passed(k)) {
                if setup::KEYS.contains(key) {
                    let note = item.setup_for(key).map_or_else(
                        || "A complete setup for each side is required.".to_string(), setup::Check::note);
                    return Err(format!("Cut {} differs on {key}. {note}", item.cut));
                }
                if key.ends_with("contacts") || key.ends_with("faces") || key.ends_with("front-angles") || key.ends_with("depths") {
                    let comparison = if key.starts_with("span-") {
                        item.spans.as_ref().map(|s| &s.contacts)
                    } else if key.starts_with("process-") {
                        item.process.as_ref().map(|s| &s.contacts)
                    } else if key.starts_with("supplied-") {
                        item.supplied_contacts.as_ref()
                    } else {
                        Some(&item.contacts)
                    };
                    if let Some(c) = comparison {
                        return Err(format!("Cut {} differs on {key}. {}", item.cut, c.note()));
                    }
                }
                if key.contains("restart") {
                    let restarts = if key.starts_with("span-") {
                        item.spans.as_ref().map(|v| &v.restarts)
                    } else if key.starts_with("process-") {
                        item.process.as_ref().map(|v| &v.restarts)
                    } else if key.starts_with("supplied-") {
                        item.supplied_restarts.as_ref()
                    } else {
                        Some(&item.restarts)
                    };
                    if let Some(note) = restarts.and_then(|v| v.note(key.ends_with("-sides"))) {
                        return Err(format!("Cut {} differs on {key}. {note}.", item.cut));
                    }
                }
                return Err(format!(
                    "Cut {} differs on {key}. Review the prepared cuts and their program lines.",
                    item.cut
                ));
            }
        }
        Ok(())
    }
}
