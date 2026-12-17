//! TU386–393. Compare the whole result of a new drawing against the
//! selected stored programs. Never use the main CAM replay as the
//! reference here. Only two documented clock fields may move.
use super::{
    input::Input,
    outputs::{self, OUTPUTS},
};
use crate::engine::tubelt8;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Pair {
    pub automatic: Run,
    pub estimated: Run,
    pub transfers: Option<tubelt8::transfers::Comparison>,
    pub estimated_blocks: usize,
    pub estimated_cuts: usize,
    pub measured: Run,
    pub head_down_requests: usize,
    pub leads: usize,
    pub finishes: usize,
    pub mark_heights: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Run {
    pub outputs: Vec<Output>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Output {
    pub output: &'static str,
    pub status: &'static str,
    pub saved_lines: usize,
    pub fresh_lines: usize,
    pub aligned: Option<&'static str>,
    pub first_difference: Option<Difference>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Difference {
    pub line: usize,
    pub fresh_cut: Option<usize>,
    pub area: &'static str,
    pub saved: Option<String>,
    pub fresh: Option<String>,
}

/// TL118, TU397. A new document cannot claim the source file's identity.
/// Only these three exact source records, in their specified location,
/// can be classified separately. All other lines remain significant.
struct SourceFooter {
    family: String,
    source: String,
    after: String,
}
impl SourceFooter {
    fn read(input: &Input<'_>) -> Option<Self> {
        let c = &input.cam;
        let m = &input.machine;
        if c.guid_doc.is_empty()
            || [&c.path_doc, &c.guid_doc, &c.guid_cam].into_iter().any(|s| s.contains(['\r', '\n', '\0']))
        {
            return None;
        }
        let family = format!("\r\npTerm\r\nRet\r\n;PP8{}\r\n", if m.fiber() { " Fiber" } else { "" });
        let source = format!(
            ";INFO[PathDoc] = {}\r\n;INFO[GUID_Doc] = {}\r\n;INFO[GUID_CAM] = {}\r\n",
            c.path_doc, c.guid_doc, c.guid_cam
        );
        let after = m
            .text("Parameters", "PredictVersion")
            .filter(|v| !v.is_empty())
            .map(|v| format!(";INFO[PredictVersion] = {v}\r\n"))
            .unwrap_or_default();
        Some(Self { family, source, after })
    }
    fn only_change(&self, saved: &str, fresh: &str) -> bool {
        let Some(base) = fresh.strip_suffix(&self.after) else { return false };
        base.ends_with(&self.family)
            && saved.strip_suffix(&self.after).and_then(|v| v.strip_suffix(&self.source)) == Some(base)
    }
}

fn excerpt(s: &str) -> String {
    for label in [";INFO[PathDoc]", ";INFO[GUID_Doc]", ";INFO[GUID_CAM]"] {
        if s.starts_with(label) {
            return format!("{label} (source record)");
        }
    }
    let mut iter = s.chars();
    let mut v: String = iter.by_ref().take(180).collect();
    if iter.next().is_some() {
        v.push('…');
    }
    v
}

/// Align the value in its own line, preserving the entire terminator.
/// The same string appearing in an operation must remain significant.
fn align(i: usize, mut saved: String, fresh: &str) -> (String, Option<&'static str>) {
    if i == 2 {
        if let (Some(s), Some("0")) = (outputs::duration(&saved), outputs::duration(fresh)) {
            let old = format!(";Calculation time: {s}s");
            if let Some(start) = saved
                .split_inclusive('\n')
                .scan(0, |pos, line| {
                    let before = *pos;
                    *pos += line.len();
                    Some((before, line))
                })
                .find_map(|(pos, line)| line.starts_with(&old).then_some(pos))
            {
                saved.replace_range(start..start + old.len(), ";Calculation time: 0s");
                return (saved, Some("calculation_seconds"));
            }
        }
    } else if matches!(i, 0 | 1 | 4) {
        let clock = |s: &str| {
            let line = s.lines().nth(1)?;
            let t = super::program_stamp(line)?;
            (outputs::valid_date(&t) && line == format!("pSetStr(INFO_DATE_TIME,\"{t}\")")).then_some(t)
        };
        if let (Some(old), Some(new), Some(first)) = (clock(&saved), clock(fresh), saved.find('\n')) {
            let from = first + 1;
            if let Some(at) = saved[from..].find(&old) {
                saved.replace_range(from + at..from + at + old.len(), &new);
                return (saved, Some("date_time"));
            }
        }
    }
    (saved, None)
}

impl Output {
    pub fn agrees(&self) -> bool {
        matches!(self.status, "match" | "not_applicable")
    }
    #[cfg(test)]
    fn compare(
        i: usize,
        reference: Result<Option<String>, String>,
        candidate: Option<&str>,
        trace: &[crate::lt8::trace::Cut],
    ) -> Self {
        Self::compare_file(i, reference, candidate, trace, None)
    }
    fn compare_file(
        i: usize,
        reference: Result<Option<String>, String>,
        candidate: Option<&str>,
        trace: &[crate::lt8::trace::Cut],
        origin: Option<&SourceFooter>,
    ) -> Self {
        let mut check = Self {
            output: OUTPUTS[i],
            saved_lines: 0,
            fresh_lines: candidate.map_or(0, |v| v.lines().count()),
            aligned: None,
            first_difference: None,
            error: None,
            status: "unreadable",
        };
        let saved = match reference {
            Err(e) => {
                check.error = Some(e);
                return check;
            }
            Ok(None) => {
                check.status = if candidate.is_none() && i == 4 { "not_applicable" } else { "missing" };
                return check;
            }
            Ok(Some(v)) => v,
        };
        check.saved_lines = saved.lines().count();
        let Some(fresh) = candidate else {
            check.status = "unexpected";
            return check;
        };
        let (saved, aligned) = align(i, saved, fresh);
        check.aligned = aligned;
        if !saved.is_empty() && saved == fresh {
            check.status = "match";
            return check;
        }
        check.status = if matches!(i, 0 | 1 | 4) && origin.is_some_and(|o| o.only_change(&saved, fresh)) {
            "source_only"
        } else if !saved.is_empty() && saved.lines().eq(fresh.lines()) {
            "line_endings"
        } else {
            "different"
        };
        let mut a = saved.split_inclusive('\n');
        let mut b = fresh.split_inclusive('\n');
        for line in 1..=check.saved_lines.max(check.fresh_lines) {
            let (x, y) = (a.next(), b.next());
            if x == y {
                continue;
            }
            let cut =
                trace.iter().find(|c| (c.program_lines[0]..=c.program_lines[1]).contains(&line)).map(|c| c.number);
            let area = if check.status == "source_only" {
                "source records"
            } else if check.status == "line_endings" {
                "line endings"
            } else if i != 0 && i != 1 {
                OUTPUTS[i]
            } else if cut.is_some() {
                "cut"
            } else if trace.first().is_some_and(|c| line < c.program_lines[0]) {
                "header"
            } else {
                "program"
            };
            let brief = |line: &str| excerpt(line.trim_end_matches(['\r', '\n']));
            check.first_difference =
                Some(Difference { line, fresh_cut: cut, area, saved: x.map(brief), fresh: y.map(brief) });
            break;
        }
        check
    }
}

impl Run {
    pub fn complete(&self) -> bool {
        self.matches(false)
    }
    pub fn matches(&self, allow_source_only: bool) -> bool {
        self.error.is_none()
            && self.outputs.len() == OUTPUTS.len()
            && self.outputs.iter().enumerate().all(|(i, c)| {
                c.output == OUTPUTS[i]
                    && (c.status == "match"
                        || allow_source_only && c.status == "source_only"
                        || i == 4 && c.status == "not_applicable")
            })
    }
    pub(super) fn compare(input: &Input<'_>, study: &tubelt8::Review) -> Self {
        if study.programs.len() != 1 {
            return Self::refused("Expected one freshly programmed part.");
        }
        let source = SourceFooter::read(input);
        let outputs = (0..OUTPUTS.len())
            .map(|i| {
                let trace = match i {
                    0 => study.programs[0].trace.as_slice(),
                    1 => study.trim_trace.as_slice(),
                    _ => &[],
                };
                Output::compare_file(i, input.reference(7 + i as u8), study.text(0, i), trace, source.as_ref())
            })
            .collect();
        Self { outputs, error: None }
    }
    pub(super) fn refused(reason: &str) -> Self {
        Self { error: Some(reason.into()), ..Self::default() }
    }
    pub fn issue(&self) -> String {
        if let Some(why) = &self.error {
            return why.clone();
        }
        let Some(o) = self.outputs.iter().find(|c| !c.agrees()) else {
            return if self.complete() {
                "All applicable records match.".into()
            } else {
                "No whole-program comparison available.".into()
            };
        };
        let at = o.first_difference.as_ref().map_or_else(String::new, |v| format!(" at line {} ({})", v.line, v.area));
        format!(
            "{} {}{at}. {}",
            o.output,
            o.status,
            o.error.as_deref().unwrap_or("Inspect the fresh outputs in tube-bpf.")
        )
    }
}

#[derive(Default, Serialize)]
pub struct Count {
    pub compared: usize,
    pub matched: usize,
    pub source_only: usize,
    pub not_applicable: usize,
    pub missing: usize,
    pub unexpected: usize,
    pub unreadable: usize,
    pub line_endings: usize,
    pub different: usize,
}
#[derive(Default, Serialize)]
pub struct Totals {
    pub attempts: usize,
    pub compared: usize,
    pub complete: usize,
    pub content_complete: usize,
    pub source_only: usize,
    pub records: usize,
    pub matches: usize,
    pub by_output: BTreeMap<&'static str, Count>,
}
impl Totals {
    fn include(&mut self, run: &Run) {
        self.attempts += 1;
        if run.error.is_some() || run.outputs.len() != OUTPUTS.len() {
            return;
        }
        self.compared += 1;
        self.complete += usize::from(run.complete());
        self.content_complete += usize::from(run.matches(true));
        for o in &run.outputs {
            let count = self.by_output.entry(o.output).or_default();
            match o.status {
                "not_applicable" => {
                    count.not_applicable += 1;
                    continue;
                }
                "missing" => {
                    count.missing += 1;
                    continue;
                }
                "unexpected" => {
                    count.unexpected += 1;
                    continue;
                }
                "unreadable" => {
                    count.unreadable += 1;
                    continue;
                }
                "source_only" => {
                    count.source_only += 1;
                    self.source_only += 1
                }
                "match" => {
                    count.matched += 1;
                    self.matches += 1
                }
                "line_endings" => count.line_endings += 1,
                _ => count.different += 1,
            }
            self.records += 1;
            count.compared += 1;
        }
    }
}

#[derive(Default, Serialize)]
pub struct Summary {
    pub automatic: Totals,
    pub estimated: Totals,
    pub transfers: tubelt8::transfers::Counts,
    pub estimated_blocks: usize,
    pub estimated_cuts: usize,
    pub measured: Totals,
    pub with_transfers: usize,
}
impl Summary {
    pub(super) fn add(&mut self, pair: &Pair) {
        self.automatic.include(&pair.automatic);
        self.estimated.include(&pair.estimated);
        self.estimated_blocks += pair.estimated_blocks;
        self.estimated_cuts += pair.estimated_cuts;
        if let Some(t) = &pair.transfers {
            self.transfers.add(&t.counts);
        }
        self.measured.include(&pair.measured);
        self.with_transfers +=
            usize::from(pair.head_down_requests + pair.leads + pair.finishes + pair.mark_heights > 0);
    }
}

/// TU390. A full set may legitimately lack the weld pass. Asking
/// explicitly for that output requires an actual matching record.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    Automatic,
    Estimated,
    Measured,
}

pub struct Required {
    checks: Vec<(Pass, Option<usize>)>,
    source_only: bool,
}
impl Required {
    pub fn parse(text: &str) -> Result<Self, String> {
        const HELP: &str = "Use fresh_check=automatic, estimated or measured for all applicable outputs. To check individual outputs, give automatic/straight_trim,measured/scrap. Choose main, straight_trim, support, scrap or weld_pre_clean.";
        let mut list = Vec::new();
        for s in text.split(',') {
            let key = s.trim().to_ascii_lowercase();
            let (mode, which) = match key.split_once('/') {
                Some((mode, name)) => (mode, Some(OUTPUTS.iter().position(|v| *v == name).ok_or(HELP)?)),
                None => (key.as_str(), None),
            };
            let pass = match mode {
                "automatic" => Pass::Automatic,
                "estimated" => Pass::Estimated,
                "measured" => Pass::Measured,
                _ => return Err(HELP.into()),
            };
            if !list.contains(&(pass, which)) {
                list.push((pass, which));
            }
        }
        Ok(Self { checks: list, source_only: false })
    }
    pub fn from_args(text: Option<&str>, source_only: bool) -> Result<Option<Self>, String> {
        let Some(text) = text else {
            if source_only {
                return Err("Use allow_source_only with fresh_check. For example, choose fresh_check=measured.".into());
            }
            return Ok(None);
        };
        let mut v = Self::parse(text)?;
        v.source_only = source_only;
        Ok(Some(v))
    }
    pub fn check(&self, v: &super::Checks, repair: bool) -> Result<(), String> {
        if !v.verified() {
            return Err(
                "Check the saved CAM replay, coordinate frames and indexes before requiring fresh outputs.".into()
            );
        }
        let study = v.study_for_check(repair);
        if study.status != "match" {
            return Err("No matching fresh study. Review the drawing and any proposed repair with tube-bpf.".into());
        }
        self.require(&study.fresh)
    }
    fn require(&self, pair: &Pair) -> Result<(), String> {
        for &(pass, which) in &self.checks {
            let (mode, r) = match pass {
                Pass::Automatic => ("automatic", &pair.automatic),
                Pass::Estimated => ("estimated", &pair.estimated),
                Pass::Measured => ("measured", &pair.measured),
            };
            if r.error.is_some() || r.outputs.len() != OUTPUTS.len() {
                return Err(format!("Check the {mode} outputs. {}", r.issue()));
            }
            if let Some(i) = which {
                let c = &r.outputs[i];
                if c.output != OUTPUTS[i] || !(c.status == "match" || self.source_only && c.status == "source_only") {
                    let at = c.first_difference.as_ref().map_or(String::new(), |d| format!(" at line {}", d.line));
                    return Err(format!(
                        "Fresh {mode} {} is {}{at}. Inspect the comparison in tube-bpf without fresh_check.",
                        OUTPUTS[i], c.status
                    ));
                }
            } else if !r.matches(self.source_only) {
                let issue = r
                    .outputs
                    .iter()
                    .find(|c| !c.agrees() && !(self.source_only && c.status == "source_only"))
                    .map(|c| format!("{} {}.", c.output, c.status))
                    .unwrap_or_else(|| r.issue());
                return Err(format!("Check the {mode} outputs. {issue} Inspect tube-bpf without fresh_check."));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(time: &str, body: &str) -> String {
        format!(";DEMO\r\npSetStr(INFO_DATE_TIME,\"{time}\")\r\n{body}\r\n")
    }
    #[test]
    fn compare_clocks_without_copying_text_or_smoothing_line_endings() {
        let date = "03/04/2005 06:07:08";
        let source = sample(date, "CUT 1");
        let ours = sample("02/03/2004 05:06:07", "CUT 1");
        let check = |i, s: &str| Output::compare(i, Ok(Some(s.to_owned())), Some(&ours), &[]);
        for i in [0, 1, 4] {
            let c = check(i, &source);
            assert_eq!((c.status, c.aligned), ("match", Some("date_time")));
            let bad = check(i, &source.replace("CUT 1", "CUT 2"));
            assert_eq!(bad.first_difference.unwrap().line, 3);
            let endings = check(i, &source.replace("\r\n", "\n"));
            assert_eq!(endings.status, "line_endings");
            assert_eq!(check(i, &source.replace(date, "bad")).status, "different");
            assert_eq!(check(i, &source.trim_end()).status, "line_endings");
        }
        assert_eq!(check(3, &source).status, "different");
        let time = |s: &str| Output::compare(2, Ok(Some(s.into())), Some("A\r\n;Calculation time: 0s\r\n"), &[]);
        assert_eq!(time("A\r\n;Calculation time: 3.5s\r\n").status, "match");
        for bad in [
            "B\r\n;Calculation time: 3.5s\r\n",
            "A\r\n;Calculation time: -3.5s\r\n",
            "A\r\n;Calculation time: 3.5s\r\n;Calculation time: 0s\r\n",
        ] {
            assert_eq!(time(bad).status, "different");
        }
        let dup = sample(date, date);
        let other = sample("02/03/2004 05:06:07", "02/03/2004 05:06:07");
        let v = Output::compare(0, Ok(Some(dup)), Some(&other), &[]);
        assert_eq!(v.first_difference.unwrap().line, 3);
    }

    #[test]
    fn a_missing_program_or_a_failed_transfer_can_never_complete_a_new_set() {
        let mut r = Run::default();
        assert!(!r.complete());
        for i in 0..4 {
            let a = Output::compare(i, Ok(None), None, &[]);
            assert_eq!(a.status, "missing");
            r.outputs.push(Output::compare(i, Ok(Some("DEMO\n".into())), Some("DEMO\n"), &[]));
        }
        r.outputs.push(Output::compare(4, Ok(None), None, &[]));
        assert!(r.complete());
        let mut p = Pair { automatic: r.clone(), measured: r, ..Default::default() };
        let ok = |p: &Pair, s: &str| Required::parse(s).unwrap().require(p).is_ok();
        assert!(ok(&p, "automatic,measured"));
        assert!(!ok(&p, "estimated"));
        p.estimated = p.automatic.clone();
        assert!(ok(&p, "estimated,automatic,measured,estimated/support"));
        assert!(!ok(&p, "measured/weld_pre_clean"));
        assert!(Required::parse("default/main").is_err());
        assert!(Required::parse("automatic/").is_err());
        p.measured.outputs[0] = Output::compare(0, Ok(Some("A\n".into())), Some("B\n"), &[]);
        assert!(!ok(&p, "measured"));
        assert!(ok(&p, "automatic,measured/scrap"));
        let mut t = Summary::default();
        t.add(&p);
        assert_eq!((t.measured.records, t.measured.matches, t.measured.complete), (4, 3, 0));
        assert_eq!(t.automatic.complete, 1);
        p.measured = Run::refused("No closing spans.");
        assert!(!ok(&p, "measured/scrap"));
        assert!(ok(&p, "automatic/main"));
        assert_eq!(Output::compare(4, Ok(Some("A".into())), None, &[]).status, "unexpected");
        assert_eq!(Output::compare(0, Err("broken".into()), Some("A"), &[]).status, "unreadable");
    }

    #[test]
    fn fresh_results_use_the_original_stored_text_even_if_the_replay_differs() {
        use super::super::{fixture, score_file};
        let score = |change: bool| {
            let file = fixture::square_ends(
                |items| {
                    if change {
                        let t = &mut items.iter_mut().find(|x| x.0 == "1.9.0.0").unwrap().1;
                        t.insert_str(0, ";DEMO additional line\r\n");
                    }
                },
                false,
            );
            score_file("DEMO", &file, None, 0).verification
        };
        let good = score(false);
        let bad = score(true);
        assert!(good.verified() && !bad.verified());
        let gate = Required::parse("automatic/support,measured/support").unwrap();
        gate.check(&good, false).unwrap();
        assert!(gate.check(&bad, false).is_err());
        for r in
            [&bad.native_study.fresh.automatic, &bad.native_study.fresh.estimated, &bad.native_study.fresh.measured]
        {
            let first = r.outputs[2].first_difference.as_ref().unwrap();
            assert_eq!(first.line, 1);
            assert_eq!(first.saved.as_deref(), Some(";DEMO additional line"));
            assert!(!r.complete());
        }
    }
}

#[cfg(test)]
mod origin_tests {
    use super::*;

    fn footer() -> SourceFooter {
        SourceFooter {
            family: "\r\npTerm\r\nRet\r\n;PP8\r\n".into(),
            source: ";INFO[PathDoc] = DEMO.step\r\n;INFO[GUID_Doc] = DEMO-1\r\n;INFO[GUID_CAM] = DEMO-2\r\n".into(),
            after: ";INFO[PredictVersion] = 1\r\n".into(),
        }
    }
    #[test]
    fn only_the_declared_original_identity_is_separable_from_the_program() {
        let o = footer();
        let saved = format!("MOVE 1{}{}{}", o.family, o.source, o.after);
        let fresh = format!("MOVE 1{}{}", o.family, o.after);
        let compare = |a: &str| Output::compare_file(0, Ok(Some(a.into())), Some(&fresh), &[], Some(&o));
        let c = compare(&saved);
        assert_eq!(c.status, "source_only");
        assert!(!c.agrees());
        let d = c.first_difference.as_ref().unwrap();
        assert_eq!(d.line, 5);
        assert_eq!(d.saved.as_deref(), Some(";INFO[PathDoc] (source record)"));
        let mut candidates = vec![
            saved.replace("MOVE 1", "MOVE 2"),
            saved.replace("DEMO-2", "DEMO-3"),
            saved.replace("DEMO.step", "other.step"),
            saved.replace("DEMO-1", "DEMO-3"),
            saved.replace("] = 1", "] = 2"),
            saved.replace(";PP8", ";PP8 Fiber"),
            saved.replacen("\r\n", "\n", 1),
            saved.replace(";INFO[GUID_Doc]", "MOVE 2\r\n;INFO[GUID_Doc]"),
            format!("{saved};Extra\r\n"),
        ];
        candidates.push(format!("MOVE 1{}{}{}", o.family, o.after, o.source));
        for other in candidates {
            assert_eq!(compare(&other).status, "different")
        }
        assert_eq!(Output::compare_file(3, Ok(Some(saved)), Some(&fresh), &[], Some(&o)).status, "different");

        let mut p = Pair::default();
        p.measured.outputs.push(c);
        for i in 1..5 {
            p.measured.outputs.push(Output::compare(i, Ok(Some("A".into())), Some("A"), &[]));
        }
        assert!(p.measured.matches(true) && !p.measured.complete());
        assert!(Required::from_args(None, true).is_err());
        for choice in ["measured", "measured/main"] {
            let check = |allow| Required::from_args(Some(choice), allow).unwrap().unwrap().require(&p);
            assert!(check(false).is_err());
            assert!(check(true).is_ok());
        }
        let mut s = Summary::default();
        s.add(&p);
        assert_eq!(
            (s.measured.complete, s.measured.content_complete, s.measured.matches, s.measured.source_only),
            (0, 1, 4, 1)
        );
    }
}
