//! TU54. A folder can match perfectly and never exercise a channel.
//! Keep the cases that were read separate from the cases that matched.
use super::{
    PartScore,
    input::Input,
    tubecam::{face, geo},
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const PROFILES: &[(i64, &str)] = &[
    (1, "round"),
    (2, "square"),
    (3, "rectangular"),
    (4, "flat-oval"),
    (5, "semi-flat-oval"),
    (6, "special-closed"),
    (7, "elliptic"),
    (8, "flat-bar"),
    (9, "angle"),
    (10, "channel"),
    (11, "c-channel"),
    (12, "h-beam"),
    (66, "special-open"),
    (67, "angle-mirrored"),
    (68, "c-channel-mirrored"),
];

const CASES: &[&str] = &[
    "equal-angle",
    "unequal-angle",
    "rounded-heel",
    "rounded-toe",
    "closed-cut",
    "trim",
    "open-cut",
    "open-end",
    "both-open-ends",
    "mark",
    "scrap-split",
    "point-lead",
    "straight-lead",
    "arc-lead",
    "outside-lead",
    "outside-exit",
    "tab",
    "optional-tab",
    "height-sample",
    "head-down",
    "forced-lift",
    "prepared-lifts",
    "supplied-lifts",
    "supplied-blocks",
    "measured-leads",
    "measured-finishes",
    "matching-finishes",
    "measured-marks",
    "matching-marks",
    "chord-starts",
    "span-blocks",
    "process-turns",
    "process-blocks",
    "editable-copy",
    "native-study",
    "estimated-main",
    "estimated-outputs",
    "estimated-content",
    "fresh-main",
    "fresh-outputs",
    "measured-main",
    "measured-outputs",
    "fresh-content",
    "measured-content",
    "round-end-repair",
    "posted-join",
    "repaired-study",
    "ordered-paths",
    "prepared-contacts",
    "prepared-faces",
    "span-contacts",
    "span-faces",
    "prepared-entries",
    "prepared-rows",
    "prepared-setup",
    "supplied-setup",
    "process-setup",
    "span-setup",
    "prepared-blocks",
    "round-step",
    "shaped-end",
    "stock-profile",
    "complete-package",
    "rebuilt-package",
    "rebuilt-offsets",
    "radial-mitre",
    "end-profile",
    "checked-settings",
    "multiple-nozzles",
    "multiple-extensions",
    "matched-nozzle",
    "matched-extension",
    "nozzle-fallback",
    "trim-tolerances",
    "part-ends",
    "part-type-1",
    "part-type-2",
    "part-type-3",
    "square-then-shaped",
    "both-shaped",
    "part-type-4",
    "part-type-5",
    "target-end-type",
    "end-angles",
    "end-rows",
    "packed-ends",
    "common-square",
    "common-shaped",
    "common-span",
    "open-end-sector",
    "contour",
    "corner-opening",
    "heel-opening",
    "editable-split",
    "tongue",
    "end-notch",
    "projected-feature",
    "fixed-head-cut",
    "reference-angles",
    "recorded-fronts",
    "printed-setup",
    "approach-paths",
    "half-turn",
    "sample-approach",
    "forced-side-lift",
    "forced-half-turn-lift",
    "extra-approach-target",
    "printed-rest",
    "rest-history",
    "pierce-override",
    "measure-override",
    "after-cut-program",
    "following-axes",
    "printed-moves",
    "guarded-move",
    "skipped-move",
    "printed-outside-exit",
    "tab-cycle",
    "restart-decisions",
    "restart-tie",
    "restart-small-projection",
    "restart-near-limit",
    "restart-reversal",
    "restart-across-faces",
    "prepared-depths",
    "span-depths",
    "prepared-front-angles",
    "span-front-angles",
    "signed-limits",
    "travel-links",
    "reverse-links",
    "complete-travel",
    "reverse-samples",
    "split-order",
    "head-flags",
    "stock-geometry",
    "stock-edges",
    "wall-samples",
    "wall-match",
    "opposite-wall",
    "trim-program",
    "effective-options",
    "intermediate-unload",
    "cam-kerf",
    "controller-kerf",
    "rapid-cut",
    "tilt",
    "shifted",
    "cut-roles",
    "axial-shift",
    "turn-shift",
    "internal-shift",
    "split-shift",
    "sample-shift",
    "sparse-shifts",
    "changed-high-cut",
    "multiple-targets",
    "inch-cam",
    "inch-drawing",
];

fn known() -> impl Iterator<Item = &'static str> {
    PROFILES.iter().map(|p| p.1).chain(CASES.iter().copied())
}

pub(super) fn classify(input: &Input<'_>) -> BTreeSet<&'static str> {
    let cam = &input.cam;
    let mut found = BTreeSet::new();
    if let Some((_, label)) = PROFILES.iter().find(|(id, _)| *id == cam.section) {
        found.insert(*label);
    }
    let ends = &input.end_check;
    if ends.status == "match" {
        found.insert("part-ends");
        found.insert("end-angles");
        // TU848. A matching type alone cannot distinguish these programs.
        match (ends.start.end_type, ends.separation.end_type) {
            (1, 2) => {
                found.insert("square-then-shaped");
            }
            (2, 2) => {
                found.insert("both-shaped");
            }
            _ => {}
        }
        if let Some(&label) = ["part-type-1", "part-type-2", "part-type-3", "part-type-4", "part-type-5"]
            .get((ends.part_type - 1) as usize)
        {
            found.insert(label);
        }
        if ends.packed_match == Some(true) {
            found.insert("packed-ends");
        }
        if ends.origin == "target" {
            found.insert("target-end-type");
        }
        let mut shaped = [&ends.start, &ends.separation]
            .into_iter()
            .filter_map(|e| e.common.as_ref())
            .filter(|c| c.mode == 3)
            .peekable();
        if shaped.peek().is_some() && shaped.all(|c| c.geometry.as_ref().is_some_and(|g| g.consistent)) {
            found.insert("common-span");
        }
        for e in [&ends.start, &ends.separation] {
            if let Some(c) = &e.common {
                found.insert(if c.mode == 1 { "common-square" } else { "common-shaped" });
            }
            if e.positions > 0 && !e.limits_only && e.exact_rows() {
                found.insert("end-rows");
                if e.positions < 360 && matches!(cam.section, 9 | 10 | 11 | 67 | 68) {
                    found.insert("open-end-sector");
                }
            }
        }
    }
    let f = &cam.frame_check;
    if f.matches()
        && f.reference_angles == f.points
        && f.incomplete_peaks == 0
        && f.angle_peaks == 2 * (1 + cam.contours.len() + f.face_starts)
    {
        found.insert("reference-angles");
    }
    if input.stock_geometry.outline.status == "match" {
        found.insert("stock-edges");
    }
    if input.stock_geometry.status == "match" {
        found.insert("stock-geometry");
    }
    if f.matches() {
        if f.front_angles == f.points {
            found.insert("recorded-fronts");
        }
        let n = cam.contours.len();
        if n > 0 && f.travel.head_flags == 2 * n {
            found.insert("head-flags");
        }
        if f.signed_limits == 4 * (1 + n + f.face_starts) && f.incomplete_limits == 0 {
            found.insert("signed-limits");
        }
        if n > 0 && f.travel.forward_endpoints == 2 * n {
            found.insert("travel-links");
        }
        if n > 0 && f.travel.reverse_endpoints == 2 * n && f.travel.reverse_order.len() == n {
            found.insert("reverse-links");
        }
        let samples = cam.rapids.iter().map(|r| r.sampling.len()).sum();
        if f.travel.require_recorded_travel(n, samples).is_ok() {
            found.insert("complete-travel");
            if samples > 0 {
                found.insert("reverse-samples");
            }
            if f.travel.split_pairs > 0 {
                found.insert("split-order");
            }
        }
    }
    if matches!(cam.section, 9 | 67) {
        found.insert(if cam.dim_x == cam.dim_y { "equal-angle" } else { "unequal-angle" });
    }
    if matches!(cam.section, 9..=11 | 67 | 68) {
        if cam.corner_r > 0.0 {
            found.insert("rounded-heel");
        }
        if cam.corner_r1 > 0.0 {
            found.insert("rounded-toe");
        }
    }
    if cam.cam_inch {
        found.insert("inch-cam");
    }
    if crate::lt8::options::on(cam, 11) {
        found.insert("trim-program");
    }
    if input.has(&format!("{}.2.1.2", input.slot)) {
        found.insert("effective-options");
    }
    if cam.cad_inch {
        found.insert("inch-drawing");
    }
    if cam.source_machines > 1 {
        found.insert("multiple-targets");
    }
    // TU351. An active table can cancel out after trim propagation.
    // Count actual changes separately from the recorded option.
    let o = &input.offsets;
    if o.initial.as_ref().is_some_and(|t| t.status == "match") {
        found.insert("rebuilt-offsets");
    }
    if !o.cuts.is_empty() && o.checked_roles == o.cuts.len() {
        found.insert("cut-roles");
    }
    if o.table && (o.from_later > 0 || o.missing_at_end > 0) {
        found.insert("sparse-shifts");
    }
    if o.applied {
        found.insert("shifted");
        if o.cuts.iter().any(|r| r.x_mm != 0.) {
            found.insert("axial-shift");
        }
        if o.cuts.iter().any(|r| r.a_deg != 0.) {
            found.insert("turn-shift");
        }
        if o.cuts.iter().any(|r| r.moved_points > 0 && r.trim_from_cut.is_some()) {
            found.insert("split-shift");
        }
        if o.shifted_samples > 0 {
            found.insert("sample-shift");
        }
        if o.high_cut != o.adjusted_high_cut {
            found.insert("changed-high-cut");
        }
        if o.high_cut == o.adjusted_high_cut
            && o.x_mm == 0.
            && o.a_deg == 0.
            && o.cuts.iter().any(|r| r.moved_points > 0 && r.role == "Feature")
        {
            found.insert("internal-shift");
        }
    }
    if cam.rapids.iter().any(|r| !r.sampling.is_empty()) {
        found.insert("height-sample");
    }
    let tol = input.machine.num("Parameters", "dTolleranzaAngolareTilt", 0.5);
    let (mut low, mut high) = (false, false);
    for c in &cam.contours {
        match c.kind {
            geo::CLOSED => {
                found.insert("closed-cut");
                // TU89. Count the original contact directions even when
                // a different path prevents copying the whole drawing.
                if cam.section == 1 {
                    let mut pts = c.faces.iter().filter(|f| f.kind == face::CUT).flat_map(|f| &f.points);
                    if let Some(first) = pts.next() {
                        let near =
                            |v: [f64; 3]| first.v.iter().zip(v).map(|(a, b)| (a - b).powi(2)).sum::<f64>() <= 1e-10;
                        let mut oblique = !near(first.n);
                        if first.v[0].abs() <= 1e-5
                            && pts.all(|p| {
                                oblique |= !near(p.n);
                                near(p.v)
                            })
                            && oblique
                        {
                            found.insert("fixed-head-cut");
                        }
                    }
                }
            }
            geo::TRIM => {
                found.insert("trim");
            }
            geo::OPEN => {
                found.insert("open-cut");
            }
            geo::OPEN_EDGE => {
                found.insert("open-end");
                low |= c.trim_kind == 1;
                high |= c.trim_kind == 2;
            }
            geo::MARK => {
                found.insert("mark");
            }
            _ => (),
        }
        for f in &c.faces {
            let case = match f.kind {
                face::LEAD_POINT => Some("point-lead"),
                face::LEAD_LINE => Some("straight-lead"),
                face::LEAD_ARC => Some("arc-lead"),
                face::LEAD_OUTSIDE => Some("outside-lead"),
                face::EXIT_OUTSIDE => Some("outside-exit"),
                face::SCRAP_SPLIT => Some("scrap-split"),
                face::JOINT => Some(if f.optional_joint { "optional-tab" } else { "tab" }),
                _ => None,
            };
            if let Some(case) = case {
                found.insert(case);
            }
            // A rotating tube, a turn around a heel and an inclined
            // tool are three different things. Inspect the tool itself.
            if c.kind != geo::MARK
                && f.kind == face::CUT
                && f.points.iter().any(|q| q.v[0].abs().atan2(q.v[1].hypot(q.v[2])).to_degrees() > tol)
            {
                found.insert("tilt");
            }
        }
    }
    if low && high {
        found.insert("both-open-ends");
    }
    found
}

/// TU400. A compact reference row belongs to a particular BPF and
/// selected slot. Never count a file twice for one coverage condition.
#[derive(Serialize)]
pub struct Reference {
    pub file: String,
    pub section: &'static str,
    pub section_code: i64,
    pub machine: u32,
    pub software: String,
    pub settings_sha256: String,
    pub bpf_sha256: String,
    pub cam_sha256: String,
    pub cases: BTreeSet<&'static str>,
    pub verified: bool,
    pub redrawn: bool,
    pub automatic: &'static str,
    pub measured: &'static str,
    pub problem: Option<String>,
    #[serde(skip)]
    pub path: std::path::PathBuf,
}

impl Reference {
    fn from_score(score: &PartScore) -> Self {
        let v = &score.verification;
        let problem = score.error.clone().or_else(|| {
            if v.verified() {
                return None;
            }
            if let Some(e) = &v.frames.error {
                return Some(e.clone());
            }
            if let Some(c) = v.outputs.iter().find(|o| !matches!(o.status, "match" | "not_applicable")) {
                return Some(format!(
                    "{} {}{}",
                    c.output,
                    c.status,
                    c.first_different_line.map_or(String::new(), |n| format!(" at line {n}"))
                ));
            }
            Some("Check the saved output, index and position records in LT8 from BPF.".into())
        });
        let pass = |run: &super::fresh::Run| {
            if v.native_study.status != "match"
                || !v.editable_copy.available
                || run.error.is_some()
                || run.outputs.is_empty()
            {
                "unavailable"
            } else if run.complete() {
                "match"
            } else if run.matches(true) {
                "source_only"
            } else {
                "different"
            }
        };
        Self {
            file: score.name.clone(),
            section: PROFILES.iter().find(|p| p.0 == v.section).map_or("unclassified", |p| p.1),
            section_code: v.section,
            machine: v.machine,
            software: v.software.clone(),
            settings_sha256: v.settings_sha256.clone(),
            bpf_sha256: v.bpf_sha256.clone(),
            cam_sha256: v.cam_sha256.clone(),
            cases: v.cases.clone(),
            verified: problem.is_none() && !v.cam_sha256.is_empty(),
            redrawn: v.native_stock_matches(),
            automatic: pass(&v.native_study.fresh.automatic),
            measured: pass(&v.native_study.fresh.measured),
            problem,
            path: Default::default(),
        }
    }
}

#[derive(Default, Serialize)]
pub struct Count {
    pub seen: usize,
    pub verified: usize,
    pub verified_and_redrawn: usize,
    pub distinct_verified: usize,
}

/// TU401. All columns except the file count start with a verified replay.
/// Repaired drawings are deliberately kept out of both fresh columns.
#[derive(Default, Serialize)]
pub struct Totals {
    pub files: usize,
    pub verified: usize,
    pub distinct_verified: usize,
    pub redrawn: usize,
    pub checked_settings: usize,
    pub rebuilt: usize,
    pub editable: usize,
    pub study: usize,
    pub repairs: usize,
    pub automatic: usize,
    pub automatic_content: usize,
    pub measured: usize,
    pub measured_content: usize,
}
impl Totals {
    fn add(&mut self, f: &Reference, first: bool) {
        self.files += 1;
        if !f.verified {
            return;
        }
        self.verified += 1;
        self.distinct_verified += usize::from(first);
        self.redrawn += usize::from(f.redrawn);
        self.checked_settings += usize::from(f.cases.contains("checked-settings"));
        self.rebuilt += usize::from(f.cases.contains("rebuilt-package"));
        self.editable += usize::from(f.cases.contains("editable-copy"));
        self.study += usize::from(f.cases.contains("native-study"));
        self.repairs += usize::from(f.cases.contains("repaired-study"));
        self.automatic += usize::from(f.automatic == "match");
        self.automatic_content += usize::from(matches!(f.automatic, "match" | "source_only"));
        self.measured += usize::from(f.measured == "match");
        self.measured_content += usize::from(matches!(f.measured, "match" | "source_only"));
    }
}

/// TU402. Group by the settings bytes and selected software. Machine
/// numbers are slots in the individual files, not physical machine IDs.
#[derive(Serialize)]
pub struct Target {
    pub software: String,
    pub settings_sha256: String,
    pub slots: BTreeSet<u32>,
    pub total: Totals,
    pub sections: BTreeMap<&'static str, Totals>,
}

#[derive(Default, Serialize)]
pub struct Coverage {
    pub set_sha256: Option<String>,
    pub distinct_cam_inputs: usize,
    pub distinct_verified_inputs: usize,
    pub distinct_verified_settings: usize,
    pub cases: BTreeMap<&'static str, Count>,
    pub sections: BTreeMap<&'static str, Totals>,
    pub targets: Vec<Target>,
    pub total: Totals,
}

fn sections() -> BTreeMap<&'static str, Totals> {
    PROFILES.iter().map(|p| (p.1, Totals::default())).collect()
}

impl Coverage {
    pub(super) fn of(parts: &[PartScore]) -> Self {
        Self::collect(&parts.iter().map(Reference::from_score).collect::<Vec<_>>())
    }
    fn collect(parts: &[Reference]) -> Self {
        let mut result = Self {
            set_sha256: set_digest(parts),
            cases: known().map(|k| (k, Count::default())).collect(),
            sections: sections(),
            ..Self::default()
        };
        let mut all = BTreeSet::new();
        let mut passed = BTreeSet::new();
        let mut targets = BTreeMap::new();
        let mut settings = BTreeSet::new();
        let mut section_inputs = BTreeSet::new();
        let mut target_inputs = BTreeSet::new();
        let mut target_sections = BTreeSet::new();
        let mut examples = BTreeSet::new();
        for part in parts {
            let cam = &part.cam_sha256;
            result.total.add(part, part.verified && passed.insert(cam));
            result
                .sections
                .entry(part.section)
                .or_default()
                .add(part, part.verified && section_inputs.insert((part.section, cam)));
            let key = (&part.settings_sha256, &part.software);
            if !part.settings_sha256.is_empty() {
                if part.verified {
                    settings.insert(&part.settings_sha256);
                }
                let t = targets.entry(key).or_insert_with(|| Target {
                    software: part.software.clone(),
                    settings_sha256: part.settings_sha256.clone(),
                    slots: BTreeSet::new(),
                    total: Totals::default(),
                    sections: sections(),
                });
                t.slots.insert(part.machine);
                t.total.add(part, part.verified && target_inputs.insert((key, cam)));
                t.sections
                    .entry(part.section)
                    .or_default()
                    .add(part, part.verified && target_sections.insert((key, part.section, cam)));
            }
            if cam.is_empty() {
                continue;
            }
            all.insert(cam);
            for case in &part.cases {
                let c = result.cases.entry(*case).or_default();
                c.seen += 1;
                if part.verified {
                    c.verified += 1;
                    c.verified_and_redrawn += usize::from(part.redrawn);
                    c.distinct_verified += usize::from(examples.insert((*case, cam)));
                }
            }
        }
        result.distinct_cam_inputs = all.len();
        result.distinct_verified_inputs = passed.len();
        result.distinct_verified_settings = settings.len();
        result.targets = targets.into_values().collect();
        result
    }

    pub fn require_settings(&self, minimum: usize) -> Result<(), String> {
        let n = self.distinct_verified_settings;
        if n >= minimum {
            return Ok(());
        }
        Err(format!(
            "Found {n} distinct verified settings files. Add examples from at least {minimum} different settings files or lower minimum_settings."
        ))
    }
}

/// TU70. Retain multiplicity, ignore folder and file names. Use one
/// fixed-width digest and one slot number per selected input.
fn set_digest(parts: &[Reference]) -> Option<String> {
    if parts.is_empty() || parts.iter().any(|p| p.bpf_sha256.len() != 64) {
        return None;
    }
    let mut entries: Vec<_> = parts.iter().map(|s| (&s.bpf_sha256, s.machine)).collect();
    entries.sort_unstable();
    let mut bytes = b"LT8-SET-1\n".to_vec();
    for (hash, slot) in entries {
        bytes.extend_from_slice(hash.as_bytes());
        bytes.extend_from_slice(&slot.to_le_bytes());
    }
    Some(super::input::digest(&bytes))
}

/// TU403. A comma separates groups. A plus joins conditions on
/// one part. A suffix such as :2 requests two distinct matching CAMs.
pub struct Requirements(Vec<(Vec<String>, usize)>);

impl Requirements {
    pub fn parse(request: &str) -> Result<Self, String> {
        let mut groups = Vec::new();
        for group in request.split(',') {
            let (keys, n) = if let Some((keys, n)) = group.split_once(':') {
                (
                    keys,
                    n.trim().parse::<usize>().ok().filter(|v| (1..=super::MAX_FILES).contains(v)).ok_or(
                        "Give a distinct example count from 1 to 5000 after the group, for example angle+open-end:2.",
                    )?,
                )
            } else {
                (group, 1)
            };
            let mut terms = Vec::new();
            for term in keys.split('+') {
                let key = term.trim().to_ascii_lowercase();
                if !known().any(|k| k == key) {
                    return Err(format!(
                        "Unknown or empty LT8 case '{key}'. Choose from {}. Separate cases with commas or join them with + to require one part.",
                        known().collect::<Vec<_>>().join(", ")
                    ));
                }
                terms.push(key);
            }
            groups.push((terms, n));
        }
        Ok(Self(groups))
    }
    pub fn check(&self, parts: &[PartScore], redraw: bool) -> Result<(), String> {
        self.check_rows(&parts.iter().map(Reference::from_score).collect::<Vec<_>>(), redraw)
    }
    fn check_rows(&self, parts: &[Reference], redraw: bool) -> Result<(), String> {
        let mut missing = Vec::new();
        for (group, n) in &self.0 {
            let have = parts
                .iter()
                .filter(|p| p.verified && (!redraw || p.redrawn) && group.iter().all(|k| p.cases.contains(k.as_str())))
                .map(|p| &p.cam_sha256)
                .collect::<BTreeSet<_>>()
                .len();
            if have < *n {
                let key = group.join("+");
                missing.push(if *n == 1 { key } else { format!("{key} ({have} of {n} distinct CAM inputs)") });
            }
        }
        if missing.is_empty() {
            return Ok(());
        }
        Err(format!(
            "No verified LT8 example for {}. Add matching BPF parts or run without require to inspect the coverage cases.",
            missing.join(", ")
        ))
    }
}

/// TU404. Keep only the verdicts from each part while scanning. The
/// detailed report remains available by opening a BPF or using tube-bench.
#[derive(Serialize)]
pub struct Inspection {
    pub coverage: Coverage,
    pub files: Vec<Reference>,
}
impl Inspection {
    pub fn require_setups(&self) -> Result<(), String> {
        if let Some(row) = self.files.iter().find(|r| !r.verified || !r.cases.contains("printed-setup")) {
            return Err(format!(
                "Check the printed cut settings in {}. Open the file with tube-bpf and paths=true for details.",
                row.file
            ));
        }
        Ok(())
    }

    pub fn require_moves(&self) -> Result<(), String> {
        if let Some(row) = self.files.iter().find(|r| !r.verified || !r.cases.contains("printed-moves")) {
            return Err(format!(
                "Check the printed moves in {}. Open the file with tube-bpf and paths=true for details.",
                row.file
            ));
        }
        Ok(())
    }

    pub fn read(
        dir: &std::path::Path,
        machine: Option<u32>,
        mut progress: impl FnMut(usize, usize) -> bool,
    ) -> Result<Self, String> {
        let paths = super::part_files(dir)?;
        if paths.is_empty() {
            return Err("No BPF parts found. Choose a reference folder with saved BPF files.".into());
        }
        let mut files = Vec::with_capacity(paths.len());
        for (i, path) in paths.iter().enumerate() {
            if !progress(i, paths.len()) {
                return Err("LT8 folder check cancelled.".into());
            }
            let name = path.strip_prefix(dir).unwrap_or(path).to_string_lossy().replace('\\', "/");
            let score = super::score_path(path, name, machine, 0);
            let mut row = Reference::from_score(&score);
            row.path = path.clone();
            files.push(row);
        }
        Ok(Self { coverage: Coverage::collect(&files), files })
    }

    pub fn require(
        &self,
        strict: bool,
        redraw: bool,
        cases: Option<&Requirements>,
        min_settings: Option<usize>,
        expect: Option<&str>,
    ) -> Result<(), String> {
        if strict || redraw || cases.is_some() || min_settings.is_some() || expect.is_some() {
            if let Some(row) = self.files.iter().find(|r| !r.verified || (redraw && !r.redrawn)) {
                let why = row.problem.as_deref().unwrap_or("The independent stock comparison failed.");
                return Err(format!(
                    "Check {}. {why} Open the BPF for details or run tube-coverage with just the folder.",
                    row.file
                ));
            }
        }
        if let Some(sha) = expect
            && !self.coverage.set_sha256.as_ref().is_some_and(|digest| digest.eq_ignore_ascii_case(sha))
        {
            return Err("The selected reference set changed. Review the files and machine slots, then compare coverage.set_sha256.".into());
        }
        if let Some(n) = min_settings {
            self.coverage.require_settings(n)?;
        }
        if let Some(check) = cases {
            check.check_rows(&self.files, redraw)?;
        }
        Ok(())
    }
    pub fn summary(&self) -> String {
        let t = &self.coverage.total;
        format!(
            "Saved programs agree on {} of {} files across {} distinct CAM inputs and {} distinct verified settings files. Of {} verified editable drawings, {} match all program content automatically and {} with measured choices, allowing original source records to be omitted. Offline review only.",
            t.verified,
            t.files,
            self.coverage.distinct_cam_inputs,
            self.coverage.distinct_verified_settings,
            t.editable,
            t.automatic_content,
            t.measured_content
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{
        bpf,
        tubebench::{acceptance::package, demo, score_file},
    };

    #[test]
    fn a_type_three_example_only_covers_its_actual_end_pair() {
        let bytes = package(|_| {});
        let mut input = Input::read(&bytes, None).unwrap();
        input.end_check.status = "match";
        input.end_check.part_type = 3;
        input.end_check.separation.end_type = 2;
        for start in [1, 2] {
            input.end_check.start.end_type = start;
            let cases = classify(&input);
            assert!(cases.contains("part-type-3"));
            assert_eq!(cases.contains("square-then-shaped"), start == 1);
            assert_eq!(cases.contains("both-shaped"), start == 2);
        }
        input.end_check.status = "review";
        assert!(!classify(&input).contains("both-shaped"));
    }

    #[test]
    fn matching_limits_do_not_prove_any_degree_rows_or_an_open_sector() {
        let bytes = package(|_| {});
        let mut input = Input::read(&bytes, None).unwrap();
        input.cam.section = 10;
        let ends = &mut input.end_check;
        ends.status = "match";
        ends.part_type = 3;
        for e in [&mut ends.start, &mut ends.separation] {
            e.positions = 110;
            e.limits_only = true;
            e.saved_rows = 0;
            e.equal_rows = 0;
        }
        let cases = classify(&input);
        assert!(cases.contains("part-ends"));
        assert!(!cases.contains("end-rows"));
        assert!(!cases.contains("open-end-sector"));
    }

    #[test]
    fn target_slots_do_not_create_new_settings_or_independent_drawings() {
        let bytes = package(|_| {});
        let a = score_file("One", &bytes, None, 0);
        let mut b = a.clone();
        b.verification.machine += 1;
        let mut c = a.clone();
        c.verification.software = "DEMO-B".into();
        let mut d = a.clone();
        d.verification.settings_sha256 = "a".repeat(64);
        let v = Coverage::of(&[a, b, c, d]);
        assert_eq!(v.total.files, 4);
        assert_eq!(v.total.distinct_verified, 1);
        assert_eq!(v.distinct_verified_settings, 2);
        assert_eq!(v.targets.len(), 3);
        assert_eq!(v.targets.iter().map(|m| m.total.files).sum::<usize>(), 4);
        assert_eq!(v.targets.iter().filter(|m| m.slots.len() == 2).count(), 1);
        assert!(v.targets.iter().all(|m| m.sections["square"].distinct_verified == 1));
        assert!(v.targets.iter().all(|m| m.sections["channel"].files == 0));
    }

    #[test]
    fn do_not_finish_a_cancelled_folder_or_count_a_failed_copy() {
        let d = crate::testdir::TestDir::made("cancel_lt8_coverage");
        let a = package(|_| {});
        std::fs::write(d.join("A.bpf"), &a).unwrap();
        std::fs::write(d.join("B.bpf"), &a).unwrap();
        let mut ticks = Vec::new();
        let report = Inspection::read(&d, None, |i, total| {
            ticks.push((i, total));
            i < 1
        });
        assert!(report.err().unwrap().contains("cancelled"));
        assert_eq!(ticks, vec![(0, 2), (1, 2)]);
        assert_eq!(std::fs::read(d.join("B.bpf")).unwrap(), a);
        let mut good = score_file("One", &a, None, 0);
        let mut bad = good.clone();
        bad.verification.outputs[0].status = "different";
        bad.verification.cam_sha256 = "a".repeat(64);
        bad.verification.settings_sha256 = "b".repeat(64);
        good.verification.cases.insert("height-sample");
        bad.verification.cases.insert("height-sample");
        let parts = &[good, bad];
        let c = Coverage::of(parts);
        assert_eq!(c.cases["height-sample"].seen, 2);
        assert_eq!(c.cases["height-sample"].distinct_verified, 1);
        assert_eq!(c.distinct_verified_settings, 1);
        assert!(Requirements::parse("square+height-sample:2").unwrap().check(parts, false).is_err());
    }

    #[test]
    fn require_same_part_or_separate_parts_and_count_copies() {
        let bytes = package(|_| {});
        let a = score_file("A", &bytes, None, 0);
        let mut b = score_file("B", &bytes, None, 0);
        let mut c = score_file("C", &package(|b| b[4].1.push_str("wrong")), None, 0);
        assert!(!c.verification.verified());
        let copied = Coverage::of(&[a.clone(), b.clone(), c.clone()]);
        assert_eq!(copied.distinct_cam_inputs, 1);
        assert_eq!(copied.cases["square"].seen, 3);
        assert_eq!(copied.cases["square"].verified, 2);
        assert_eq!(copied.cases["channel"].seen, 0);
        // Model the independent conditions without changing the matched programs.
        b.verification.cases.insert("inch-cam");
        b.verification.cases.remove("straight-lead");
        b.verification.native_stock[0].status = "different";
        c.verification.cases.insert("arc-lead");
        let set = &[a, b, c];
        let passes = |s: &str, redraw| Requirements::parse(s).unwrap().check(set, redraw).is_ok();
        assert!(passes("Square + straight-lead, inch-cam", false));
        assert!(!passes("straight-lead+inch-cam", false));
        assert!(!passes("arc-lead", false));
        assert!(!passes("inch-cam", true));
        assert!(!passes("channel", false));
        for invalid in ["", "ANGLE+", "unknown", "square,,trim"] {
            assert!(Requirements::parse(invalid).is_err());
        }
    }

    #[test]
    fn a_rotating_corner_and_an_open_cut_are_not_tool_tilt_or_open_stock() {
        let bytes =
            bpf::test_file(&[("0.1.0.0", demo::cam_xml().as_bytes()), ("1.2.1.1", demo::MACHINE_INI.as_bytes())]);
        let mut input = Input::read(&bytes, None).unwrap();
        let c = &mut input.cam.contours[0];
        c.kind = geo::OPEN;
        c.faces[1].points[0].v = [0., -0.6, 0.8];
        let cases = classify(&input);
        assert!(cases.contains("open-cut"));
        assert!(!cases.contains("channel") && !cases.contains("tilt"));
        input.cam.section = 1;
        let c = &mut input.cam.contours[0];
        c.kind = geo::CLOSED;
        for f in c.faces.iter_mut().filter(|f| f.kind == face::CUT) {
            for p in &mut f.points {
                p.v = [0., 0., 1.];
                p.n = p.v;
            }
        }
        assert!(!classify(&input).contains("fixed-head-cut"));
        input.cam.contours[0].faces[1].points[0].n = [0., -0.6, 0.8];
        assert!(classify(&input).contains("fixed-head-cut"));
        input.cam.contours[0].faces[1].points[0].v = [0., -0.6, 0.8];
        assert!(!classify(&input).contains("fixed-head-cut"));
        input.cam.section = 10;
        let c = &mut input.cam.contours[0];
        c.kind = geo::OPEN_EDGE;
        c.trim_kind = 1;
        c.faces[1].points[0].v = [0.6, 0., 0.8];
        let cases = classify(&input);
        assert!(cases.contains("channel") && cases.contains("tilt") && cases.contains("open-end"));
        assert!(!cases.contains("both-open-ends"));
        let mut other = input.cam.contours[0].clone();
        other.trim_kind = 2;
        input.cam.contours.push(other);
        assert!(classify(&input).contains("both-open-ends"));
        for (code, case) in [(9, "angle"), (11, "c-channel"), (67, "angle-mirrored"), (68, "c-channel-mirrored")] {
            input.cam.section = code;
            let cases = classify(&input);
            assert!(cases.contains(case));
            assert!(!cases.contains("channel"));
        }
    }
}
