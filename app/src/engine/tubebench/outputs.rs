//! TU39. Compare each generated payload independently. Only the date in
//! program headers and the duration reported by the support writer vary.
//! A missing program, even an empty one, cannot pass as a comparison.

use super::{PartScore, input::Input, program_lines, program_stamp};
use crate::lt8;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub const OUTPUTS: [&str; 5] = ["main", "straight_trim", "support", "scrap", "weld_pre_clean"];
const DEFAULT_DATE: &str = "01/01/2000 00:00:00";

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Checks {
    #[serde(skip)]
    pub(super) design_reference: Option<super::design::Reference>,
    pub machine: u32,
    pub software: String,
    pub section: i64,
    pub cam_format: String,
    pub cam_unit: &'static str,
    pub drawing_unit: &'static str,
    pub cam_sha256: String,
    pub bpf_sha256: String,
    pub package: super::package::Package,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rebuild: Option<super::rebuild::Rebuild>,
    pub cases: BTreeSet<&'static str>,
    pub settings_sha256: String,
    pub contours: usize,
    pub marking: usize,
    pub intermediate_unloads: usize,
    pub height_samples: usize,
    pub standard_joints: usize,
    pub optional_joints: usize,
    pub tilted: bool,
    pub offsets: super::offsets::Offsets,
    pub end_check: super::endcheck::Report,
    pub frames: super::tubecam::FrameCheck,
    pub transfer_estimates: crate::engine::tubelt8::transfers::Audit,
    pub restart_main: lt8::restart::Totals,
    pub restart_trim: lt8::restart::Totals,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restart_error: Option<String>,
    pub motion: lt8::motion::Programs,
    pub setup: lt8::setup::Programs,
    pub saved_setup: lt8::setup::Programs,
    pub stock_profile: super::profile::Check,
    pub stock_geometry: super::tubecam::stock::Check,
    pub wall_check: super::walls::WallCheck,
    pub nesting: super::nesting::Check,
    pub editable_copy: super::recover::Status,
    pub native_study: super::recover::study::Study,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repair: Option<super::recover::repair::Proposal>,
    pub calculated: Option<lt8::Facts>,
    pub outputs: Vec<Check>,
    pub indexes: Vec<super::indexes::IndexCheck>,
    /// TU45. A different question from a repost. Can a fresh drawing
    /// reproduce the same three stock outputs without CAM path data?
    pub native_stock: Vec<Check>,
    pub notices: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Check {
    pub output: &'static str,
    pub block: String,
    pub status: &'static str,
    pub aligned: Option<&'static str>,
    pub their_lines: usize,
    pub our_lines: usize,
    pub shared_lines: usize,
    pub shared_estimated: bool,
    pub first_different_line: Option<usize>,
    pub error: Option<String>,
}

impl Checks {
    /// TU169. The caller must explicitly include repair proposals.
    /// Never substitute for a failed study of an ordinary drawing.
    pub fn study_for_check(&self, with_repairs: bool) -> &super::recover::study::Study {
        if with_repairs
            && !self.editable_copy.available
            && let Some(r) = self.repair.as_ref().filter(|r| r.fit.available)
        {
            return &r.study;
        }
        &self.native_study
    }

    /// TU323. A trim reused as the main file has no separate path.
    pub fn restarts_complete(&self) -> bool {
        self.restart_error.is_none()
            && self.restart_main.complete()
            && self.restart_main.cuts == self.contours
            && self.calculated.as_ref().is_some_and(|f| {
                if f.stock_trim_program {
                    self.restart_trim.cuts == 0
                } else {
                    self.restart_trim.cuts == 1 && self.restart_trim.complete()
                }
            })
    }

    /// TU420. Readback and agreement with the independent file are
    /// separate facts. Requiring both prevents a self-consistent
    /// rewrite from qualifying a changed or missing original.
    pub fn require_moves(&self) -> Result<(), String> {
        if !self.verified() {
            return Err(
                "Check the saved outputs, coordinates and indexes in tube-bpf before requiring the printed moves."
                    .into(),
            );
        }
        self.motion.require()
    }
    pub fn setups_complete(&self) -> bool {
        self.setup.complete() && self.saved_setup.complete() && self.setup == self.saved_setup
    }

    pub fn require_setups(&self) -> Result<(), String> {
        self.setup.require()?;
        self.saved_setup.require()?;
        if !self.verified() || !self.setups_complete() {
            return Err(
                "Check the saved outputs, coordinates and indexes before requiring the printed cut settings.".into()
            );
        }
        Ok(())
    }

    pub fn verified(&self) -> bool {
        self.programs_match()
            && self.frames.matches()
            && self.indexes.len() == 3
            && self.indexes.iter().all(|c| matches!(c.status, "match" | "not_applicable"))
    }
    pub fn programs_match(&self) -> bool {
        self.outputs.len() == OUTPUTS.len()
            && self.outputs.iter().all(|c| matches!(c.status, "match" | "not_applicable"))
    }
    pub fn native_stock_matches(&self) -> bool {
        self.native_stock.len() == 3 && self.native_stock.iter().all(|c| matches!(c.status, "match" | "not_applicable"))
    }
}

/// All outputs of one offline generation. A check explains every absent
/// program. The original BPF and its archive indexes are never replaced.
#[derive(Serialize)]
pub struct Programs {
    pub drawing: Option<super::recover::Drawing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repair_drawing: Option<super::recover::Drawing>,
    pub section: Option<crate::engine::tube::Section>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_check: Option<crate::engine::tube::head::Report>,
    pub trace: Vec<lt8::trace::Cut>,
    pub main_program: String,
    pub straight_trim: Option<String>,
    /// TU255. Empty when option 11 makes the main program the trim.
    pub trim_trace: Vec<lt8::trace::Cut>,
    pub support_table: Option<String>,
    pub scrap_table: String,
    pub weld_pre_clean: Option<String>,
    pub verification: Checks,
}

impl Programs {
    pub fn stock_path(&self) -> &[lt8::trace::Cut] {
        if self.verification.calculated.as_ref().is_some_and(|f| f.stock_trim_program) {
            &self.trace
        } else {
            &self.trim_trace
        }
    }
    pub fn text(&self, i: usize) -> Option<&str> {
        match i {
            0 => Some(&self.main_program),
            1 => self.straight_trim.as_deref(),
            2 => self.support_table.as_deref(),
            3 => Some(&self.scrap_table),
            4 => self.weld_pre_clean.as_deref(),
            _ => None,
        }
    }
}

pub(super) fn valid_date(s: &str) -> bool {
    if s.len() != 19
        || !s.is_ascii()
        || &s[2..3] != "/"
        || &s[5..6] != "/"
        || &s[10..11] != " "
        || &s[13..14] != ":"
        || &s[16..17] != ":"
    {
        return false;
    }
    let value = |v: &str| {
        if v.bytes().all(|b| b.is_ascii_digit()) { v.parse::<usize>().unwrap_or(10000) } else { 10000 }
    };
    let (d, m, y) = (value(&s[..2]), value(&s[3..5]), value(&s[6..10]));
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let end = match m {
        2 => 28 + usize::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    (1..=end).contains(&d)
        && (1..=9999).contains(&y)
        && value(&s[11..13]) < 24
        && value(&s[14..16]) < 60
        && value(&s[17..]) < 60
}

fn date(reference: &Result<Option<String>, String>) -> Option<String> {
    let line = reference.as_ref().ok()?.as_ref()?.lines().nth(1)?;
    let date = program_stamp(line)?;
    (valid_date(&date) && line == format!("pSetStr(INFO_DATE_TIME,\"{date}\")")).then_some(date)
}

/// Parse a single elapsed-seconds comment. Added or removed lines must
/// still be reported at their own position.
/// No other part of the reference is used in generating the table.
pub(super) fn duration(text: &str) -> Option<&str> {
    let mut lines = text.lines().filter(|line| line.starts_with(";Calculation time: "));
    let line = lines.next()?;
    if lines.next().is_some() {
        return None;
    }
    let number = line.strip_prefix(";Calculation time: ")?.strip_suffix('s')?;
    let value: f64 = number.parse().ok()?;
    (value.is_finite() && value >= 0.0 && lt8::num3(value) == number).then_some(number)
}

fn check(
    input: &Input<'_>,
    i: usize,
    reference: Result<Option<String>, String>,
    generated: Result<Option<&str>, String>,
    aligned: Option<&'static str>,
    main: &mut PartScore,
    max_hunks: usize,
) -> Check {
    let mut c =
        Check { output: OUTPUTS[i], block: format!("{}.{}.0.0", input.slot, i + 7), aligned, ..Default::default() };
    if let Ok(Some(ref t)) = reference {
        c.their_lines = t.lines().count();
    }
    if let Ok(Some(t)) = generated {
        c.our_lines = t.lines().count();
    }
    c.status = match (reference, generated) {
        (Err(e), _) => {
            c.error = Some(e);
            "unreadable"
        }
        (_, Err(e)) => {
            c.error = Some(e);
            "not_generated"
        }
        (Ok(None), Ok(None)) => "not_applicable",
        (Ok(None), Ok(Some(_))) => "missing",
        (Ok(Some(_)), Ok(None)) => "unexpected",
        (Ok(Some(raw)), Ok(Some(ours))) => {
            let normalized;
            let theirs = if i == 2
                && let Some(seconds) = duration(&raw)
            {
                c.aligned = Some("calculation_seconds");
                normalized = raw.replacen(&format!(";Calculation time: {seconds}s"), ";Calculation time: 0s", 1);
                &normalized
            } else {
                &raw
            };
            if theirs == ours && !ours.is_empty() {
                c.shared_lines = c.our_lines;
                if i == 0 {
                    main.theirs = c.their_lines;
                    main.ours = c.our_lines;
                    main.same = c.shared_lines;
                    main.hunk_count = Some(0);
                }
                "match"
            } else {
                let a = program_lines(theirs);
                let b = program_lines(ours);
                (c.shared_lines, c.shared_estimated) = super::common_lines(&a, &b);
                let k = a
                    .iter()
                    .zip(&b)
                    .position(|(x, y)| x != y)
                    .or_else(|| (a.len() != b.len()).then_some(a.len().min(b.len())));
                c.first_different_line = k.map(|i| i + 1);
                if i == 0 {
                    main.theirs = a.len();
                    main.ours = b.len();
                    main.same = c.shared_lines;
                    main.same_estimated = c.shared_estimated;
                    main.first_diff = k
                        .map(|k| (k + 1, a.get(k).cloned().unwrap_or_default(), b.get(k).cloned().unwrap_or_default()));
                    if let Some(h) = super::hunks(&a, &b) {
                        main.hunk_count = Some(h.len());
                        main.hunks = h.into_iter().take(max_hunks).collect();
                    }
                }
                if k.is_none() { "line_endings" } else { "different" }
            }
        }
    };
    c
}

pub(super) fn build(
    input: &Input<'_>,
    score: &mut PartScore,
    max_hunks: usize,
    level: lt8::trace::Level,
) -> Result<Programs, String> {
    build_for_study(input,score,max_hunks,level,None)
}

/// TU917. Saved-part checks always use a plain drawing. A new study
/// can also supply the two independent tool requests made by the user.
pub(super) fn build_for_study(
    input: &Input<'_>,
    score: &mut PartScore,
    max_hunks: usize,
    level: lt8::trace::Level,
    tools: Option<&mut super::prepared::StockTools>,
) -> Result<Programs, String> {
    let (cam, m) = (&input.cam, &input.machine);
    let reference = input.reference(7);
    let stamp = date(&reference);
    let [standard_joints, optional_joints] = cam.path_tabs();
    let mut blank = super::super::tubelt8::redraw(cam);
    let mut selected = if let Some(request) = tools {
        let drawing = blank.clone();
        request.equip(blank.as_mut().map_err(|e| e.clone())?,input)?;
        Some((request, drawing))
    } else {
        None
    };
    let section = crate::engine::tubelt8::section(cam).ok();
    let mut verification = Checks {
        design_reference: Some(super::design::Reference::read(cam)),
        wall_check: super::walls::WallCheck::read(cam, section.as_ref()),
        standard_joints,
        optional_joints,
        indexes: Vec::new(),
        native_stock: Vec::with_capacity(3),
        calculated: None,
        machine: input.slot,
        software: cam.machine_version.clone(),
        section: cam.section,
        cam_format: cam.xml_version.clone(),
        cam_unit: if cam.cam_inch { "in" } else { "mm" },
        drawing_unit: if cam.cad_inch { "in" } else { "mm" },
        cam_sha256: input.cam_digest.clone(),
        bpf_sha256: super::input::digest(input.bytes),
        rebuild: None,
        package: super::package::Package { status: "unverified", ..Default::default() },
        cases: super::coverage::classify(input),
        settings_sha256: input.settings_digest.clone(),
        contours: cam.contours.len(),
        marking: cam.contours.iter().filter(|c| c.kind == super::tubecam::geo::MARK).count(),
        intermediate_unloads: 0,
        height_samples: cam.rapids.iter().map(|r| r.sampling.len()).sum(),
        offsets: input.offsets.clone(),
        end_check: input.end_check.clone(),
        frames: cam.frame_check.clone(),
        transfer_estimates: crate::engine::tubelt8::transfers::Audit::saved(cam),
        restart_main: Default::default(),
        restart_trim: Default::default(),
        restart_error: None,
        motion: Default::default(),
        setup: Default::default(),
        saved_setup: Default::default(),
        stock_profile: super::profile::Check::for_input(input, blank.as_ref().ok()),
        stock_geometry: input.stock_geometry.clone(),
        nesting: super::nesting::Check::for_input(input),
        editable_copy: Default::default(),
        native_study: Default::default(),
        repair: None,
        tilted: cam.xz_max.abs().max(cam.xz_min.abs()) > m.num("Parameters", "dTolleranzaAngolareTilt", 0.5),
        notices: input.notices.clone(),
        outputs: Vec::with_capacity(5),
    };
    let w = &verification.wall_check;
    if w.samples > 0 && w.measured == w.samples {
        verification.cases.insert("wall-samples");
        if w.within_band == w.samples {
            verification.cases.insert("wall-match");
        }
    }
    if w.next_wall > 0 {
        verification.cases.insert("opposite-wall");
    }
    // TU122. Reuse the post result. Keep point data temporarily for a
    // complete drawing, then return only the trace detail requested.
    let (status, drawing) = super::recover::inspect(input, &verification.nesting, &verification.stock_profile);
    let candidate = super::recover::repair::eligible(input, &status);
    let within_limit = cam.contours.iter().flat_map(|c| &c.faces).map(|f| f.points.len()).sum::<usize>()
        <= crate::engine::tubeprogram::MAX_POINTS;
    let review = if level == lt8::trace::Level::Off && within_limit { lt8::trace::Level::Summary } else { level };
    let detail = if (drawing.is_some() || candidate) && within_limit { lt8::trace::Level::Points } else { review };
    let lt8::Posted { mut trace, main: main_program, scrap: scrap_table, notices, mut facts } =
        match lt8::inspect(cam, m, stamp.as_deref().unwrap_or(DEFAULT_DATE), detail) {
            Ok(post) => post,
            Err(error) => {
                // TU39. A refused target still contributes to coverage totals.
                // Never drop its reference lines or count them as matching.
                for i in 0..OUTPUTS.len() {
                    let generated = if i == 4 && !lt8::weld_eligible(cam) { Ok(None) } else { Err(error.clone()) };
                    let item = check(input, i, input.reference((i + 7) as u8), generated, None, score, 0);
                    if i == 0 {
                        score.theirs = item.their_lines;
                    }
                    verification.outputs.push(item);
                }
                score.verification = verification;
                return Err(error);
            }
        };
    verification.software = lt8::machine_version(cam);
    verification.notices.extend(notices);
    verification.saved_setup = lt8::setup::Programs::saved_main(
        &trace,
        verification.contours,
        reference.as_ref().ok().and_then(|r| r.as_deref()),
    );
    let main =
        check(input, 0, reference, Ok(Some(&main_program)), stamp.as_ref().map(|_| "date_time"), score, max_hunks);
    if !matches!(main.status, "match" | "different" | "line_endings") {
        score.error =
            Some(main.error.clone().unwrap_or_else(|| "The part file has no LT8 main program to compare.".into()));
    }
    verification.outputs.push(main);
    let mut trim_trace = Vec::new();
    let mut generate = |i: usize| {
        let reference = input.reference((i + 7) as u8);
        let other_date = date(&reference);
        let time = other_date.as_ref().or(stamp.as_ref()).map(String::as_str).unwrap_or(DEFAULT_DATE);
        let generated = match i {
            // TL192. One part already designated as the bar trim
            // occupies two records. Both come from the very same file.
            1 if facts.stock_trim_program => Ok(Some(main_program.clone())),
            1 => lt8::inspect_trim(cam, m, time, review).map(|posted| {
                trim_trace = posted.trace;
                facts.trim_rows = posted.facts.rows;
                Some(posted.main)
            }),
            2 => crate::lt8calc::support_table(cam, m).map(Some),
            4 if lt8::weld_eligible(cam) => lt8::weld_clean(cam, m, time).map(Some),
            _ => Ok(None),
        };
        if i == 1 {
            let original = reference.as_ref().ok().and_then(|r| r.as_deref());
            verification.saved_setup.saved_trim(&trim_trace, !facts.stock_trim_program, original, &main_program);
        }
        let aligned = if facts.stock_trim_program && i == 1 {
            stamp.as_ref().map(|_| "date_time")
        } else {
            other_date.as_ref().map(|_| "date_time")
        };
        let mut compare_stock = |blank: &Result<super::tubecam::TubeCam, String>| {
            let fresh = blank.as_ref().map_err(Clone::clone).and_then(|stock| match i {
                1 if facts.stock_trim_program => {
                    Err("This part is itself a trim program. There is no independent stock trim to check.".into())
                }
                1 => lt8::straight_trim(stock, m, time).map(|p| Some(p.main)),
                2 => crate::lt8calc::support_table(stock, m).map(Some),
                4 if lt8::weld_eligible(stock) => lt8::weld_clean(stock, m, time).map(Some),
                _ => Ok(None),
            });
            check(
                input,
                i,
                reference.clone(),
                fresh.as_ref().map(|s| s.as_deref()).map_err(Clone::clone),
                aligned,
                score,
                0,
            )
        };
        if let Some((chosen, drawing)) = selected.as_mut() {
            chosen.default_tools.push(compare_stock(drawing));
        }
        let result = compare_stock(&blank);
        if let Some((chosen, _)) = selected.as_mut() {
            chosen.selected_tools.push(result.clone());
        }
        verification.native_stock.push(result);
        let status = check(
            input,
            i,
            reference,
            generated.as_ref().map(|t| t.as_deref()).map_err(Clone::clone),
            aligned,
            score,
            0,
        );
        verification.outputs.push(status);
        generated.ok().flatten()
    };
    let straight_trim = generate(1);
    let support_table = generate(2);
    let weld_pre_clean = generate(4);
    verification.outputs.insert(3, check(input, 3, input.reference(10), Ok(Some(&scrap_table)), None, score, 0));
    verification.indexes = super::indexes::compare(input, &facts);
    if !facts.compensation.applied.is_empty() {
        verification.cases.insert("cam-kerf");
    }
    if facts.compensation.controller_left + facts.compensation.controller_right > 0 {
        verification.cases.insert("controller-kerf");
    }
    if !facts.intermediate_unloads.is_empty() {
        verification.intermediate_unloads = facts.intermediate_unloads.len();
        verification.cases.insert("intermediate-unload");
    }
    if facts.rapid_cut.changed_groups > 0 && !facts.rapid_cut.changed_cuts.is_empty() {
        verification.cases.insert("rapid-cut");
    }
    let c = &facts.setting_check;
    if c.complete() {
        verification.cases.insert("checked-settings");
        if c.nozzle.entries > 1 {
            verification.cases.insert("multiple-nozzles");
        }
        if c.extension.entries > 1 {
            verification.cases.insert("multiple-extensions");
        }
        if c.nozzle.basis == "matched" {
            verification.cases.insert("matched-nozzle");
        }
        if c.extension.basis == "matched" {
            verification.cases.insert("matched-extension");
        }
        if c.fallback() {
            verification.cases.insert("nozzle-fallback");
        }
        if c.tolerance_inputs > 0 {
            verification.cases.insert("trim-tolerances");
        }
    }
    verification.calculated = Some(facts);
    if detail == lt8::trace::Level::Off {
        verification.restart_error =
            Some("The path exceeds the restart comparison budget. Split the part for review.".into());
    }
    for (name, path, totals) in
        [("main", &trace, &mut verification.restart_main), ("trim", &trim_trace, &mut verification.restart_trim)]
    {
        for cut in path {
            totals.add(cut.restarts.totals);
            if let Some(e) = &cut.restarts.error {
                verification.restart_error.get_or_insert_with(|| format!("In {name}. {e}"));
            }
        }
    }
    let separate = verification.calculated.as_ref().is_some_and(|f| !f.stock_trim_program);
    verification.motion =
        lt8::motion::Programs::inspect([(trace.as_slice(), verification.contours)], &trim_trace, separate);
    verification.setup =
        lt8::setup::Programs::generated([(trace.as_slice(), verification.contours)], &trim_trace, separate);
    if verification.setups_complete() {
        verification.cases.insert("printed-setup");
        let a = verification.setup.main;
        let b = verification.setup.trim;
        for (n, key) in [
            (a.travel.routes + b.travel.routes, "approach-paths"),
            (a.travel.near_half_turns + b.travel.near_half_turns, "half-turn"),
            (a.travel.sample_targets + b.travel.sample_targets, "sample-approach"),
            (a.travel.forced_side + b.travel.forced_side, "forced-side-lift"),
            (a.travel.forced_half_turn + b.travel.forced_half_turn, "forced-half-turn-lift"),
            (a.travel.added_targets + b.travel.added_targets, "extra-approach-target"),
            (a.rest_requests + b.rest_requests, "printed-rest"),
            (a.rest_history + b.rest_history, "rest-history"),
            (a.pierce + b.pierce, "pierce-override"),
            (a.measurement_modes + b.measurement_modes, "measure-override"),
            (a.user_calls + b.user_calls, "after-cut-program"),
            (a.following + b.following, "following-axes"),
        ] {
            if n > 0 {
                verification.cases.insert(key);
            }
        }
    }
    if verification.motion.complete() {
        verification.cases.insert("printed-moves");
        let a = verification.motion.main;
        let b = verification.motion.trim;
        for (n, key) in [
            (a.guarded + b.guarded, "guarded-move"),
            (a.skipped + b.skipped, "skipped-move"),
            (a.outside_exit + b.outside_exit, "printed-outside-exit"),
            (a.tabs + b.tabs, "tab-cycle"),
        ] {
            if n > 0 {
                verification.cases.insert(key);
            }
        }
    }
    if verification.restarts_complete() {
        let a = verification.restart_main;
        let b = verification.restart_trim;
        for (n, key) in [
            (a.contacts + b.contacts, "restart-decisions"),
            (a.tied + b.tied, "restart-tie"),
            (a.small_projection + b.small_projection, "restart-small-projection"),
            (a.near_limit + b.near_limit, "restart-near-limit"),
            (a.reversed + b.reversed, "restart-reversal"),
            (a.cross_face + b.cross_face, "restart-across-faces"),
        ] {
            if n > 0 {
                verification.cases.insert(key);
            }
        }
    }
    if verification.nesting.status == "match"
        && verification
            .nesting
            .record
            .as_ref()
            .is_some_and(|n| n.start.profile.is_some() || n.separation.profile.is_some())
    {
        verification.cases.insert("shaped-end");
    }
    if verification.stock_profile.status == "match" {
        verification.cases.insert("stock-profile");
    }
    // TU859. Use posted endpoints only after checking the original
    // main program, indices, auxiliary outputs and motion links.
    let (mut repair, repair_drawing) = if candidate {
        let positions = if within_limit && verification.verified() && verification.motion.complete() {
            trace.as_slice()
        } else {
            &[]
        };
        super::recover::repair::propose(input, &verification.nesting, positions)
    } else {
        (None, None)
    };
    if let (Some(proposal), Some(d)) = (&mut repair, &repair_drawing) {
        verification.cases.insert("round-end-repair");
        if proposal.changes.iter().any(|c| c.kind == crate::engine::tube::EndAdjustment::PostedJoin) {
            verification.cases.insert("posted-join");
        }
        if within_limit {
            proposal.study = super::recover::study::Study::check(input, d, &proposal.fit, &trace, &main_program);
            if proposal.study.status == "match" {
                verification.cases.insert("repaired-study");
            }
        } else {
            proposal.study.error = Some("The original path exceeds the comparison budget.".into());
        }
    }
    verification.repair = repair;
    if status.available {
        verification.cases.insert("editable-copy");
    }
    if trace.iter().any(|c| c.head_down) {
        verification.cases.insert("head-down");
    }
    if trace.iter().any(|c| c.requested_head_down && !c.head_down) {
        verification.cases.insert("forced-lift");
    }
    if drawing.as_ref().is_some_and(|d| d.ends.iter().any(|e| e.radial)) {
        verification.cases.insert("radial-mitre");
    }
    if let Some(d) = &drawing {
        use crate::engine::tube::{On, StepKind};
        let saved = if within_limit { trace.as_slice() } else { &[] };
        verification.native_study = super::recover::study::Study::check(input, d, &status, saved, &main_program);
        if !within_limit {
            verification.native_study.preparation.error = Some(format!(
                "The original CAM exceeds {} points. Compare a smaller job.",
                crate::engine::tubeprogram::MAX_POINTS
            ));
        }
        if verification.native_study.status == "match" {
            verification.cases.insert("native-study");
            let fresh = &verification.native_study.fresh;
            for (run, main, all, content) in [
                (&fresh.automatic, "fresh-main", "fresh-outputs", "fresh-content"),
                (&fresh.estimated, "estimated-main", "estimated-outputs", "estimated-content"),
                (&fresh.measured, "measured-main", "measured-outputs", "measured-content"),
            ] {
                if run.matches(true) {
                    verification.cases.insert(content);
                }
                if run.outputs.first().is_some_and(|v| v.status == "match") {
                    verification.cases.insert(main);
                }
                if run.complete() {
                    verification.cases.insert(all);
                }
            }
            let prep = &verification.native_study.preparation.summary;
            if prep.measured_finishes > 0 {
                verification.cases.insert("measured-finishes");
                if prep.matching_finishes == prep.measured_finishes
                    && prep.measured_finishes
                        == prep.flat_openings + prep.projected_openings + prep.contour_openings + prep.wrapped_openings
                {
                    verification.cases.insert("matching-finishes");
                }
            }
            if prep.measured_marks > 0 {
                verification.cases.insert("measured-marks");
                if prep.skipped_mark_heights == 0 && prep.matching_measured_marks == prep.measured_marks {
                    verification.cases.insert("matching-marks");
                }
                if prep.chord_starts > 0 {
                    verification.cases.insert("chord-starts");
                }
            }
            if prep.measured_leads > 0 {
                verification.cases.insert("measured-leads");
            }
            for (key, case) in [
                ("contacts", "prepared-contacts"),
                ("faces", "prepared-faces"),
                ("depths", "prepared-depths"),
                ("span-depths", "span-depths"),
                ("front-angles", "prepared-front-angles"),
                ("span-front-angles", "span-front-angles"),
                ("span-contacts", "span-contacts"),
                ("span-faces", "span-faces"),
                ("ordered", "ordered-paths"),
                ("entry", "prepared-entries"),
                ("rows", "prepared-rows"),
                ("setup", "prepared-setup"),
                ("supplied-setup", "supplied-setup"),
                ("process-setup", "process-setup"),
                ("span-setup", "span-setup"),
                ("blocks", "prepared-blocks"),
                ("lift", "prepared-lifts"),
                ("supplied-lift", "supplied-lifts"),
                ("supplied-blocks", "supplied-blocks"),
                ("process-turn", "process-turns"),
                ("process-blocks", "process-blocks"),
                ("span-blocks", "span-blocks"),
            ] {
                if prep.all(key) {
                    verification.cases.insert(case);
                }
            }
        }
        if d.ends.iter().any(|e| e.profile.is_some()) {
            verification.cases.insert("end-profile");
        }
        if d.section.shape == crate::engine::tube::Shape::Round && d.ends.iter().any(|e| e.stepped()) {
            verification.cases.insert("round-step");
        }
        if d.features.iter().any(|f| f.kind.contour()) {
            verification.cases.insert("contour");
        }
        if d.features.iter().any(|f| crate::engine::tube::contour::crosses_corner(&d.section, f)) {
            verification.cases.insert(if d.section.shape.is_open() { "heel-opening" } else { "corner-opening" });
        }
        if d.features.iter().any(|f| f.kind.scrap_split()) {
            verification.cases.insert("editable-split");
        }
        if d.features.iter().any(|f| matches!(f.on, On::Projected(_))) {
            verification.cases.insert("projected-feature");
        }
        for step in d.ends.iter().flat_map(|e| e.steps.iter().flatten()) {
            verification.cases.insert(match step.kind {
                StepKind::Tongue => "tongue",
                StepKind::Notch => "end-notch",
            });
        }
    }
    match level {
        lt8::trace::Level::Off => {
            trace = Vec::new();
            trim_trace = Vec::new();
        }
        lt8::trace::Level::Summary => {
            for cut in &mut trace {
                cut.restarts.decisions = Vec::new();
                cut.setup.omit_detail();
                for face in &mut cut.faces {
                    face.path = Vec::new();
                }
            }
        }
        lt8::trace::Level::Points => {
            if let Some(stock) = &section {
                lt8::trace::inspect_stock(&mut trace, stock);
                lt8::trace::inspect_stock(&mut trim_trace, stock);
            }
        }
    }
    verification.editable_copy = status;
    verification.package = super::package::Package::compare(input, &verification);
    if verification.package.status == "match" {
        verification.cases.insert("complete-package");
    }
    let mut programs = Programs {
        head_check: None,
        drawing,
        repair_drawing,
        section,
        trace,
        trim_trace,
        main_program,
        straight_trim,
        support_table,
        scrap_table,
        weld_pre_clean,
        verification,
    };
    if programs.verification.package.status == "match" {
        let r = super::rebuild::Rebuild::check(input, &programs);
        if r.status == "match" {
            programs.verification.cases.insert("rebuilt-package");
        }
        programs.verification.rebuild = Some(r);
    }
    Ok(programs)
}

#[derive(Default, Serialize)]
pub struct Summary {
    pub coverage: super::coverage::Coverage,
    pub verified_parts: usize,
    pub matching_program_sets: usize,
    pub consistent_frames: usize,
    pub wall_check: super::walls::WallCheck,
    pub coordinate_records: usize,
    pub reverse_records: usize,
    pub coordinate_discrepancies: usize,
    pub reference_angles: usize,
    pub recorded_fronts: usize,
    pub restart_main: lt8::restart::Totals,
    pub restart_trim: lt8::restart::Totals,
    pub complete_restarts: usize,
    pub complete_setups: usize,
    pub main_setup: lt8::setup::Stats,
    pub trim_setup: lt8::setup::Stats,
    pub saved_main_setup: lt8::setup::Stats,
    pub saved_trim_setup: lt8::setup::Stats,
    pub complete_moves: usize,
    pub main_motion: lt8::motion::Stats,
    pub trim_motion: lt8::motion::Stats,
    pub complete_fronts: usize,
    pub max_abs_front_deg: f64,
    pub angle_peaks: usize,
    pub incomplete_peaks: usize,
    pub signed_limits: usize,
    pub incomplete_limits: usize,
    pub forward_endpoints: usize,
    pub reverse_endpoints: usize,
    pub reverse_sequences: usize,
    pub forward_modes: usize,
    pub reverse_modes: usize,
    pub estimated_forward: crate::engine::tubelt8::transfers::Counts,
    pub estimated_reverse: crate::engine::tubelt8::transfers::Counts,
    pub reverse_requests: usize,
    pub return_samples: usize,
    pub paired_travel_fields: usize,
    pub paired_front_angles: usize,
    pub split_pairs: usize,
    pub travel_matched: usize,
    pub head_flags: usize,
    pub requested_transfers: usize,
    pub stock_geometry: super::tubecam::stock::Totals,
    pub max_limit_error_deg: f64,
    pub max_travel_error_mm: f64,
    pub max_travel_turn_error_deg: f64,
    pub max_travel_direction_error: f64,
    pub max_reference_error_deg: f64,
    pub max_peak_error_deg: f64,
    pub complete_packages: usize,
    pub matching_layouts: usize,
    pub package_blocks: usize,
    pub rebuild: super::rebuild::Totals,
    pub matching_native_stocks: usize,
    pub native_stock_outputs: BTreeMap<&'static str, BTreeMap<&'static str, usize>>,
    pub unscored_inputs: usize,
    pub index_fields_checked: usize,
    pub index_fields_unchecked: usize,
    pub index_fields_unrecognized: usize,
    pub by_index: BTreeMap<&'static str, BTreeMap<&'static str, usize>>,
    pub failed_parts: usize,
    pub settings_files: usize,
    pub sections: BTreeMap<i64, usize>,
    pub software: BTreeMap<String, usize>,
    pub cam_formats: BTreeMap<String, usize>,
    pub cam_units: BTreeMap<&'static str, usize>,
    pub drawing_units: BTreeMap<&'static str, usize>,
    pub tilted_parts: usize,
    pub stock_profiles: BTreeMap<&'static str, usize>,
    pub support_positions_checked: usize,
    pub border_elements_checked: usize,
    pub resting_planes_checked: usize,
    pub mass_centres: BTreeMap<&'static str, usize>,
    pub nesting_lengths_matched: usize,
    pub shaped_ends: usize,
    pub matching_end_profiles: usize,
    pub saved_end_samples: usize,
    pub end_positions_checked: usize,
    pub editable_parts: usize,
    pub repair_parts: usize,
    pub repair_features: usize,
    pub repair_changes: usize,
    pub matching_repair_studies: usize,
    pub repair_distances: super::recover::study::Distances,
    pub repair_preparation: super::recover::preparation::Counts,
    pub native_studies: BTreeMap<&'static str, usize>,
    pub matching_studies: usize,
    pub fresh_outputs: super::fresh::Summary,
    pub repair_outputs: super::fresh::Summary,
    pub distinct_verified_studies: usize,
    pub study_distances: super::recover::study::Distances,
    pub preparation: super::recover::preparation::Counts,
    pub cut_groups: Vec<super::groups::Group>,
    pub repair_cut_groups: Vec<super::groups::Group>,
    pub incomplete_preparations: usize,
    pub editable_features: usize,
    pub matched_paths: usize,
    pub refused_paths: usize,
    pub unassessed_paths: usize,
    pub matching_geometry: BTreeMap<String, usize>,
    pub refused_by_role: BTreeMap<&'static str, usize>,
    pub nesting: BTreeMap<&'static str, usize>,
    pub cam_kerf_cuts: usize,
    pub controller_kerf_cuts: usize,
    pub offset_tables: usize,
    pub offset_rows: usize,
    pub ends: super::endcheck::Totals,
    pub settings_inputs: crate::engine::tubelt8::target::Totals,
    pub offset_roles: usize,
    pub initial_tables: usize,
    pub matching_initial_tables: usize,
    pub matching_initial_rows: usize,
    pub matching_initial_bytes: usize,
    pub offset_inferred_ends: usize,
    pub offset_origins_nonzero: usize,
    pub shifted_points: usize,
    pub shifted_turns_wrapped: usize,
    pub shifted_height_samples: usize,
    pub shifted_parts: usize,
    pub shifted_cuts: usize,
    pub marking_paths: usize,
    pub intermediate_unloads: usize,
    pub height_samples: usize,
    pub standard_joints: usize,
    pub optional_joints: usize,
    pub notices: usize,
    pub matching_outputs: usize,
    pub expected_outputs: usize,
    pub lines: usize,
    pub shared_lines: usize,
    pub shared_estimated: bool,
    pub by_output: BTreeMap<&'static str, BTreeMap<&'static str, usize>>,
}

pub fn summary(scores: &[PartScore]) -> Summary {
    let mut s = Summary {
        coverage: super::coverage::Coverage::of(scores),
        cut_groups: super::groups::collect(scores, false),
        repair_cut_groups: super::groups::collect(scores, true),
        ..Default::default()
    };
    let mut ini = BTreeSet::new();
    let mut studies = BTreeSet::new();
    for part in scores {
        let v = &part.verification;
        if v.verified() {
            s.verified_parts += 1;
        } else {
            s.failed_parts += 1;
        }
        if v.outputs.is_empty() {
            s.unscored_inputs += 1;
            continue;
        }
        s.matching_program_sets += usize::from(v.programs_match());
        s.complete_packages += usize::from(v.package.status == "match");
        s.matching_layouts += usize::from(v.package.layout_matches);
        s.package_blocks += v.package.blocks;
        if let Some(r) = &v.rebuild {
            s.rebuild.add(r);
        }
        s.consistent_frames += usize::from(v.frames.matches());
        s.wall_check.add(&v.wall_check);
        s.coordinate_records += v.frames.points;
        s.reverse_records += v.frames.reverse_points;
        s.coordinate_discrepancies += v.frames.discrepancies;
        s.reference_angles += v.frames.reference_angles;
        s.recorded_fronts += v.frames.front_angles;
        s.restart_main.add(v.restart_main);
        s.restart_trim.add(v.restart_trim);
        s.complete_restarts += usize::from(v.restarts_complete());
        s.complete_setups += usize::from(v.setups_complete());
        s.main_setup.add(v.setup.main);
        s.trim_setup.add(v.setup.trim);
        s.saved_main_setup.add(v.saved_setup.main);
        s.saved_trim_setup.add(v.saved_setup.trim);
        s.complete_moves += usize::from(v.motion.complete());
        s.main_motion.add(v.motion.main);
        s.trim_motion.add(v.motion.trim);
        s.complete_fronts += usize::from(v.frames.matches() && v.frames.front_angles == v.frames.points);
        s.max_abs_front_deg = s.max_abs_front_deg.max(v.frames.max_abs_front_deg);
        s.angle_peaks += v.frames.angle_peaks;
        s.incomplete_peaks += v.frames.incomplete_peaks;
        s.signed_limits += v.frames.signed_limits;
        s.incomplete_limits += v.frames.incomplete_limits;
        s.max_limit_error_deg = s.max_limit_error_deg.max(v.frames.max_limit_error_deg);
        let links = &v.frames.travel;
        s.forward_endpoints += links.forward_endpoints;
        s.reverse_endpoints += links.reverse_endpoints;
        s.reverse_sequences += usize::from(!links.reverse_order.is_empty() && links.error.is_none());
        s.forward_modes += links.forward_modes;
        s.reverse_modes += links.reverse_modes;
        if let Some(a) = &v.transfer_estimates.forward {
            s.estimated_forward.add(&a.counts);
        }
        if let Some(a) = &v.transfer_estimates.reverse {
            s.estimated_reverse.add(&a.counts);
        }
        s.reverse_requests += links.reverse_down_before.len();
        s.return_samples += links.reverse_samples.len();
        s.paired_travel_fields += links.repeated_fields;
        s.paired_front_angles += links.front_angles;
        s.split_pairs += links.split_pairs;
        s.travel_matched +=
            usize::from(v.frames.matches() && links.require_recorded_travel(v.contours, v.height_samples).is_ok());
        s.head_flags += links.head_flags;
        s.requested_transfers += links.requested_transfers;
        s.stock_geometry.add(&v.stock_geometry);
        s.max_travel_error_mm = s.max_travel_error_mm.max(links.max_position_error_mm);
        s.max_travel_turn_error_deg = s.max_travel_turn_error_deg.max(links.max_turn_error_deg);
        s.max_travel_direction_error = s.max_travel_direction_error.max(links.max_direction_error);
        s.max_reference_error_deg = s.max_reference_error_deg.max(v.frames.max_reference_error_deg);
        s.max_peak_error_deg = s.max_peak_error_deg.max(v.frames.max_peak_error_deg);
        s.matching_native_stocks += usize::from(v.native_stock_matches());
        for c in &v.native_stock {
            *s.native_stock_outputs.entry(c.output).or_default().entry(c.status).or_default() += 1;
        }
        for c in &v.indexes {
            *s.by_index.entry(c.name).or_default().entry(c.status).or_default() += 1;
            s.index_fields_checked += c.checked;
            s.index_fields_unchecked += c.unchecked;
            s.index_fields_unrecognized += c.unrecognized;
        }
        ini.insert(&v.settings_sha256);
        *s.sections.entry(v.section).or_default() += 1;
        *s.software.entry(v.software.clone()).or_default() += 1;
        *s.cam_formats.entry(v.cam_format.clone()).or_default() += 1;
        *s.cam_units.entry(v.cam_unit).or_default() += 1;
        *s.drawing_units.entry(v.drawing_unit).or_default() += 1;
        s.nesting_lengths_matched += usize::from(v.nesting.lengths_match);
        let p = &v.stock_profile;
        *s.stock_profiles.entry(p.status).or_default() += 1;
        if p.status == "match" {
            s.support_positions_checked += p.support_positions;
            s.border_elements_checked += p.border_elements;
            s.resting_planes_checked += p.resting_planes;
            *s.mass_centres.entry(p.mass_centre).or_default() += 1;
        }
        if let Some(n) = &v.nesting.record {
            for end in [&n.start, &n.separation] {
                if let Some(profile) = &end.profile {
                    s.shaped_ends += 1;
                    s.saved_end_samples += end.shape_samples;
                    s.end_positions_checked += profile.positions_checked;
                    s.matching_end_profiles += usize::from(profile.error.is_none());
                }
            }
        }
        if let Some(p) = v.repair.as_ref().filter(|p| p.fit.available) {
            s.repair_parts += 1;
            s.repair_outputs.add(&p.study.fresh);
            s.repair_changes += p.changes.len();
            s.repair_features += p.fit.features;
            if p.study.status == "match" {
                s.matching_repair_studies += 1;
                s.repair_distances.add(&p.study.distances);
                s.repair_preparation.add(&p.study.preparation.summary);
            }
        }
        s.editable_parts += usize::from(v.editable_copy.available);
        if v.editable_copy.available {
            s.fresh_outputs.add(&v.native_study.fresh);
        }
        *s.native_studies.entry(v.native_study.status).or_default() += 1;
        if v.native_study.status == "match" {
            s.matching_studies += 1;
            if v.verified() && !v.cam_sha256.is_empty() {
                studies.insert(&v.cam_sha256);
            }
            s.study_distances.add(&v.native_study.distances);
            let prep = &v.native_study.preparation;
            if prep.error.is_some() || prep.summary.cuts != v.contours {
                s.incomplete_preparations += 1;
            } else {
                s.preparation.add(&prep.summary);
            }
        }
        s.editable_features += v.editable_copy.features;
        s.unassessed_paths += v.contours.saturating_sub(v.editable_copy.paths.len());
        for path in &v.editable_copy.paths {
            if let (Some(name), Some(_)) = (&path.geometry, &path.comparison) {
                *s.matching_geometry.entry(name.clone()).or_default() += 1;
                s.matched_paths += 1;
            } else {
                *s.refused_by_role.entry(path.role).or_default() += 1;
                s.refused_paths += 1;
            }
        }
        *s.nesting.entry(v.nesting.status).or_default() += 1;
        if let Some(calc) = &v.calculated {
            s.cam_kerf_cuts += calc.compensation.applied.len();
            s.controller_kerf_cuts += calc.compensation.controller_left + calc.compensation.controller_right;
        }
        s.offset_tables += usize::from(v.offsets.table);
        s.offset_rows += v.offsets.rows;
        s.ends.add(&v.end_check);
        if let Some(f) = &v.calculated {
            s.settings_inputs.add(&f.setting_check);
        }
        s.offset_roles += v.offsets.checked_roles;
        if let Some(t) = &v.offsets.initial {
            s.initial_tables += 1;
            if t.status == "match" {
                s.matching_initial_tables += 1;
                s.matching_initial_rows += t.rows;
                s.matching_initial_bytes += t.generated_bytes;
            }
        }
        s.offset_inferred_ends += v.offsets.inferred_ends;
        s.offset_origins_nonzero += usize::from(v.offsets.group_origin_mm.is_some_and(|x| x != 0.));
        s.shifted_points += v.offsets.moved_points;
        s.shifted_turns_wrapped += v.offsets.wrapped_turns;
        s.shifted_height_samples += v.offsets.shifted_samples;
        s.shifted_parts += usize::from(v.offsets.applied);
        s.shifted_cuts += v.offsets.shifted_cuts;
        s.tilted_parts += usize::from(v.tilted);
        s.marking_paths += v.marking;
        s.height_samples += v.height_samples;
        s.intermediate_unloads += v.intermediate_unloads;
        s.standard_joints += v.standard_joints;
        s.optional_joints += v.optional_joints;
        s.notices += v.notices.len();
        for c in &v.outputs {
            *s.by_output.entry(c.output).or_default().entry(c.status).or_default() += 1;
            s.matching_outputs += usize::from(c.status == "match");
            s.expected_outputs += usize::from(!matches!(c.status, "not_applicable" | "unexpected"));
            s.lines += c.our_lines.max(c.their_lines);
            s.shared_lines += c.shared_lines;
            s.shared_estimated |= c.shared_estimated;
        }
    }
    s.distinct_verified_studies = studies.len();
    s.settings_files = ini.len();
    s
}
