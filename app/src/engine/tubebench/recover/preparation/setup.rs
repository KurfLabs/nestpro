//! TU469–475. Compare the printed setup of a fresh cut with the
//! posted source path. Only rows observed on at least one side count.
use super::Cut;
use crate::lt8::setup::Row;
use serde::Serialize;
use std::collections::BTreeMap;

pub(super) const KEYS: &[&str] = &["setup", "supplied-setup", "process-setup", "span-setup"];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub command: &'static str,
    pub request: &'static str,
    pub field: Option<&'static str>,
    pub original_line: Option<usize>,
    pub native_line: Option<usize>,
    pub original: Option<String>,
    pub native: Option<String>,
}
impl Change {
    pub fn note(&self) -> String {
        fn val(line: Option<usize>, value: &Option<String>) -> String {
            if let (Some(n), Some(v)) = (line, value) { format!("line {n} · {v}") } else { "no row".into() }
        }
        let name = self.field.map_or_else(|| self.request.to_owned(), |s| format!("{} · {s}", self.request));
        format!("{name} · {} → {}", val(self.original_line, &self.original), val(self.native_line, &self.native))
    }
}

/// TU488. Keep this separate from the literal comparison. A near
/// half turn may take the opposite direction for the same whole mm.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Transfer {
    pub signed_turn_degrees: f64,
    pub distance_mm: f64,
    pub start_gap_mm: f64,
    pub intervals: usize,
    pub to_sample: bool,
    pub added_target: bool,
}
impl From<&crate::lt8calc::jump::Route> for Transfer {
    fn from(p: &crate::lt8calc::jump::Route) -> Self {
        Self {
            signed_turn_degrees: p.turn_degrees,
            distance_mm: p.distance_mm,
            start_gap_mm: p.start_gap_mm,
            intervals: p.intervals,
            to_sample: p.to_sample,
            added_target: p.added_target,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct TransferDifference {
    pub original: Transfer,
    pub native: Transfer,
    pub printed_distance_changed: bool,
    pub opposite_half_turn: bool,
}
impl TransferDifference {
    fn compare(a: &Cut, b: &Cut, changes: &[Change]) -> Option<Self> {
        let x = a.setup.travel.as_ref()?.route.as_ref()?;
        let y = b.setup.travel.as_ref()?.route.as_ref()?;
        let opposite_half_turn =
            x.near_half_turn() && y.near_half_turn() && x.turn_degrees.signum() != y.turn_degrees.signum();
        let printed_distance_changed =
            changes.iter().any(|c| c.command == "OPT_APP_PROP" && c.field == Some("Travel (mm)"));
        if !printed_distance_changed
            && !opposite_half_turn
            && x.intervals == y.intervals
            && x.to_sample == y.to_sample
            && x.added_target == y.added_target
            && (x.start_gap_mm - y.start_gap_mm).abs() <= 0.0001
        {
            return None;
        }
        Some(Self { original: x.into(), native: y.into(), printed_distance_changed, opposite_half_turn })
    }
    pub fn note(&self) -> String {
        let describe = |t: Transfer| {
            let mut label = format!(
                "{:+.9}° · {:.6} mm · {} intervals · {:.6} mm start gap",
                t.signed_turn_degrees, t.distance_mm, t.intervals, t.start_gap_mm
            );
            if t.to_sample {
                label.push_str(" · sample");
            }
            if t.added_target {
                label.push_str(" · extra target");
            }
            label
        };
        let reason = if self.opposite_half_turn {
            "Opposite half turns"
        } else if self.printed_distance_changed {
            "Travel distance changed"
        } else {
            "Different approach construction"
        };
        format!("{reason} · {} → {}", describe(self.original), describe(self.native))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Check {
    pub original_lines: [usize; 2],
    pub native_lines: [usize; 2],
    pub exact: bool,
    pub changes: Vec<Change>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub travel: Option<TransferDifference>,
    #[serde(skip)]
    present: Vec<&'static str>,
}

fn prefix<'a>(cut: &Cut, block: &'a [&'a str]) -> Option<(&'a [&'a str], [usize; 2])> {
    let s = &cut.setup;
    if s.issue.is_some() || !s.totals.complete() || s.rows.len() != s.totals.rows {
        return None;
    }
    let first = cut.program_lines[0];
    let last = s.rows.last()?;
    if last.command != "pGeoInit" || last.line >= cut.program_lines[1] {
        return None;
    }
    let rows = block.get(..=last.line.checked_sub(first)?)?;
    for row in &s.rows {
        let text = *rows.get(row.line.checked_sub(first)?)?;
        if !text.contains(row.command) {
            return None;
        }
    }
    Some((rows, [first, last.line]))
}

fn values(row: &Row) -> String {
    row.fields.iter().map(|f| f.printed.as_str()).collect::<Vec<_>>().join(", ")
}

impl Check {
    pub(super) fn compare(a: &Cut, left: &[&str], b: &Cut, right: &[&str]) -> Option<Self> {
        let (l, original_lines) = prefix(a, left)?;
        let (r, native_lines) = prefix(b, right)?;
        let mut changes = Vec::new();
        let mut present = Vec::new();
        let find = |c: &Cut, key| c.setup.rows.iter().position(|row| row.command == key);
        for row in a.setup.rows.iter().chain(&b.setup.rows) {
            let command = row.command;
            if present.contains(&command) {
                continue;
            }
            present.push(command);
            let x = find(a, command).map(|k| &a.setup.rows[k]);
            let y = find(b, command).map(|k| &b.setup.rows[k]);
            let request = row.label;
            let original_line = x.map(|r| r.line);
            let native_line = y.map(|r| r.line);
            if let (Some(from), Some(to)) = (x, y) {
                if from.fields.len() != to.fields.len() {
                    return None;
                }
                for (u, v) in from.fields.iter().zip(&to.fields) {
                    if u.label != v.label {
                        return None;
                    }
                    if u.printed != v.printed {
                        changes.push(Change {
                            command,
                            request,
                            field: Some(u.label),
                            original_line,
                            native_line,
                            original: Some(u.printed.clone()),
                            native: Some(v.printed.clone()),
                        });
                    }
                }
            } else {
                changes.push(Change {
                    command,
                    request,
                    field: None,
                    original_line,
                    native_line,
                    original: x.map(values),
                    native: y.map(values),
                });
            }
        }
        let travel = TransferDifference::compare(a, b, &changes);
        Some(Self { original_lines, native_lines, exact: l == r && changes.is_empty(), changes, present, travel })
    }
    pub fn note(&self) -> String {
        if self.exact {
            return "All setup lines agree.".into();
        }
        if let Some(change) = self.changes.first() {
            return change.note();
        }
        "Check the order, comments and exact text from the cut heading through the cut start.".into()
    }
}

#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct RowCount {
    pub compared: usize,
    pub same_values: usize,
    pub original_only: usize,
    pub native_only: usize,
    pub changed_fields: BTreeMap<&'static str, usize>,
}
#[derive(Clone, Default, Debug, PartialEq, Serialize)]
pub struct Totals {
    pub cuts: usize,
    pub exact: usize,
    pub travel_differences: usize,
    pub opposite_half_turns: usize,
    pub requests: BTreeMap<&'static str, RowCount>,
}
impl Totals {
    pub(super) fn include(&mut self, c: &Check) {
        self.cuts += 1;
        self.exact += usize::from(c.exact);
        self.travel_differences += usize::from(c.travel.is_some());
        self.opposite_half_turns += usize::from(c.travel.is_some_and(|t| t.opposite_half_turn));
        for &key in &c.present {
            let t = self.requests.entry(key).or_default();
            t.compared += 1;
            let mut same = true;
            for change in c.changes.iter().filter(|x| x.command == key) {
                same = false;
                t.original_only += usize::from(change.native_line.is_none());
                t.native_only += usize::from(change.original_line.is_none());
                if let Some(label) = change.field {
                    *t.changed_fields.entry(label).or_default() += 1;
                }
            }
            t.same_values += usize::from(same);
        }
    }
    pub(super) fn add(&mut self, other: &Self) {
        self.cuts += other.cuts;
        self.exact += other.exact;
        self.travel_differences += other.travel_differences;
        self.opposite_half_turns += other.opposite_half_turns;
        for (&key, data) in &other.requests {
            let t = self.requests.entry(key).or_default();
            t.compared += data.compared;
            t.same_values += data.same_values;
            t.original_only += data.original_only;
            t.native_only += data.native_only;
            for (&label, &n) in &data.changed_fields {
                *t.changed_fields.entry(label).or_default() += n;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Report, Required, block};
    use super::*;
    use crate::{
        engine::{tubebench::demo, tubecam},
        lt8::{self, Machine, trace::Level},
    };

    fn example(mode: Option<&str>) -> lt8::Posted {
        let mut cam = tubecam::from_xml(&demo::cam_xml()).unwrap();
        cam.contours[0].options = mode.map(|s| vec![(36, s.into())]).unwrap_or_default();
        lt8::inspect(&cam, &Machine::from_ini(demo::MACHINE_INI), "DEMO", Level::Points).unwrap()
    }

    #[test]
    fn compare_each_printed_value_and_a_missing_optional_request() {
        let a = example(Some("4"));
        let b = example(Some("2"));
        let blank = example(None);
        let required = Required::parse("setup,supplied-setup,process-setup,span-setup").unwrap();
        let identical = Report::compare(&a.trace, &a.main, &a.trace, &a.main);
        required.check(&identical).unwrap();
        for &key in KEYS {
            assert!(identical.summary.all(key));
            assert_eq!(identical.summary.setups[key].requests["OPT_MEAS_MODE"].compared, 1);
        }
        let different = Report::compare(&a.trace, &a.main, &b.trace, &b.main);
        assert!(required.check(&different).unwrap_err().contains("Precision"));
        let check = different.cuts[0].setup.as_ref().unwrap();
        let change = &check.changes[0];
        assert_eq!((change.original.as_deref(), change.native.as_deref()), (Some("4"), Some("2")));
        assert_eq!(change.original_line, change.native_line);
        assert_eq!(different.summary.setups["setup"].requests["OPT_MEAS_MODE"].changed_fields["Precision"], 1);
        let mut counts = Totals::default();
        for (original, native) in [(&blank, &a), (&a, &blank)] {
            let pair = Report::compare(&original.trace, &original.main, &native.trace, &native.main);
            let note = required.check(&pair).unwrap_err();
            assert!(note.contains("no row") && note.contains("Measurement modes"), "{note}");
            counts.add(&pair.summary.setups["setup"]);
        }
        let m = &counts.requests["OPT_MEAS_MODE"];
        assert_eq!((m.compared, m.same_values, m.original_only, m.native_only), (2, 0, 1, 1));
        assert!(!counts.requests.contains_key("OPT_USER_PROG_NAME"));
    }

    #[test]
    fn an_opposite_half_turn_is_visible_even_if_the_printed_rows_agree() {
        use crate::engine::tubebench::{fixture, input::Input};
        let bytes = fixture::compact(|_| {});
        let input = Input::read(&bytes, None).unwrap();
        let post = || lt8::inspect(&input.cam, &input.machine, "DEMO", Level::Points).unwrap();
        let mut a = post();
        let mut b = post();
        for (p, sign) in [(&mut a, 1.), (&mut b, -1.)] {
            let r = p.trace[1].setup.travel.as_mut().unwrap().route.as_mut().unwrap();
            r.turn_degrees = sign * (180. - 1e-10);
            r.raw_turn_degrees = r.turn_degrees;
        }
        let report = Report::compare(&a.trace, &a.main, &b.trace, &b.main);
        let setup = report.cuts[1].setup.as_ref().unwrap();
        let changed = setup.travel.unwrap();
        assert!(setup.exact && changed.opposite_half_turn && !changed.printed_distance_changed);
        assert!(changed.note().contains("Opposite half turns"));
        let data = &report.summary.setups["setup"];
        assert_eq!(data.opposite_half_turns, 1);
        assert_eq!(data.travel_differences, 1);
        assert_eq!(data.exact, data.cuts);
        let mut sum = Totals::default();
        sum.add(data);
        sum.add(data);
        assert_eq!(sum.opposite_half_turns, 2);
        assert_eq!(sum.travel_differences, 2);
    }

    #[test]
    fn exact_includes_line_endings_and_skips_a_missing_row() {
        let a = example(None);
        let c = &a.trace[0];
        let lines = a.main.split_inclusive('\n').collect::<Vec<_>>();
        let left = block(c, 1, &lines).unwrap();
        let mut right = left.to_vec();
        right[0] = right[0].trim_end();
        let compared = Check::compare(c, left, c, &right).unwrap();
        assert!(!compared.exact);
        assert!(compared.changes.is_empty());
        assert!(Check::compare(c, left, c, &right[..1]).is_none());
        let mut incomplete = example(None).trace.remove(0);
        incomplete.setup.rows.pop();
        assert!(Check::compare(&incomplete, left, c, left).is_none());
    }
}
