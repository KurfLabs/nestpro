//! TU802–TU810. Compare files chosen by the programmer with this job.
//! Read-only. Nothing here searches for a machine or changes an export.
use super::{tube::TubePart, tubeplan::Plan};
use crate::jobfile::JobFile;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
};

mod sheets;
pub use sheets::{SheetSetup, Sheets};

const VERSION: &str = concat!("program-review-1/", env!("CARGO_PKG_VERSION"));
pub const WARNING: &str =
    "Offline records only. Check the cuts, settings and clearances separately. No proof of release or cutting.";
const MAX_FILES: usize = 1024;
const MAX_BYTES: u64 = 512 * 1024 * 1024;
const MAX_TOTAL: u64 = 2 * 1024 * 1024 * 1024;
const CHECK: &[u8] = b",\n  \"review_sha256\": \"";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Lt8 {
    pub settings_sha256: String,
    pub software: String,
    pub machine: Option<u32>,
    pub grade: String,
    pub choices_sha256: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "scope")]
enum Scope {
    Design { part: usize, drawing_sha256: String },
    Bars { first_bar: usize, count: usize, plan_sha256: String },
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Receipt {
    version: String,
    #[serde(flatten)]
    scope: Scope,
    pub lt8: Option<Lt8>,
    pub diagnostics: Option<Diagnostics>,
}

fn drawing(job: &str, n: usize, part: &TubePart) -> Result<String, String> {
    use super::material;
    let mut saved = part.clone();
    saved.material_name = material::stored_name(part.material, &part.material_name);
    saved.material = material::file_id(part.material);
    digest(&("tube-drawing-v1", job, n, saved))
}

fn sha(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn digest(value: &impl Serialize) -> Result<String, String> {
    let data = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    Ok(sha(&data))
}

impl Receipt {
    pub fn label(&self) -> String {
        let what = match &self.scope {
            Scope::Design { part, .. } => format!("Design {part}"),
            Scope::Bars { first_bar, count, .. } if *count == 1 => format!("Bar {first_bar}"),
            Scope::Bars { first_bar, count, .. } => {
                format!("Bars {first_bar}–{}", first_bar.saturating_add(count.saturating_sub(1)))
            }
        };
        match &self.lt8 {
            None => format!("{what} · Paths"),
            Some(t) => format!("{what} · LT8 {} · {}", t.software, t.grade),
        }
    }
    pub(super) fn design(job: &str, index: usize, part: &TubePart) -> Result<Self, String> {
        let part_no = index + 1;
        Ok(Self::new(Scope::Design { part: part_no, drawing_sha256: drawing(job, part_no, part)? }))
    }

    pub(super) fn bars(first_bar: usize, count: usize, plan_sha256: &str) -> Self {
        Self::new(Scope::Bars { first_bar, count, plan_sha256: plan_sha256.into() })
    }

    fn new(scope: Scope) -> Self {
        Self { version: VERSION.into(), scope, lt8: None, diagnostics: None }
    }

    // TU803. The checksum covers the entire saved review, including any
    // optional playback. It detects accidental edits. It is not a signature.
    pub(super) fn encode(&self, review: &impl Serialize) -> Result<Vec<u8>, String> {
        #[derive(Serialize)]
        struct Document<'a, T> {
            program_receipt: &'a Receipt,
            #[serde(flatten)]
            review: &'a T,
        }
        let mut bytes =
            serde_json::to_vec_pretty(&Document { program_receipt: self, review }).map_err(|e| e.to_string())?;
        if !bytes.ends_with(b"\n}") {
            return Err("A review must be a JSON object.".into());
        }
        bytes.truncate(bytes.len() - 2);
        let hash = sha(&bytes);
        bytes.extend_from_slice(CHECK);
        bytes.extend_from_slice(hash.as_bytes());
        bytes.extend_from_slice(b"\"\n}");
        Ok(bytes)
    }
}

#[derive(Deserialize)]
struct Document {
    job: String,
    program_receipt: Receipt,
}

fn read(path: &Path, remaining: &mut u64) -> Result<Document, String> {
    let old =
        "Choose a saved .json from Create program or LT8 study with a review checksum. Save an older review again.";
    if !path.extension().is_some_and(|s| s.eq_ignore_ascii_case("json")) {
        return Err(old.into());
    }
    let meta = std::fs::metadata(path).map_err(|e| format!("Cannot read the review. {e}"))?;
    if !meta.is_file() {
        return Err("Select a review file.".into());
    }
    let limit = MAX_BYTES.min(*remaining);
    let too_big = "Choose fewer or smaller files. Check up to 512 MiB per review and 2 GiB at once.";
    if meta.len() > limit {
        return Err(too_big.into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("Cannot read the review. {e}"))?;
    if bytes.len() as u64 > limit {
        return Err(too_big.into());
    }
    *remaining -= bytes.len() as u64;
    let p = bytes.len().checked_sub(CHECK.len() + 64 + 3).ok_or(old)?;
    let expected = bytes[p..].strip_prefix(CHECK).and_then(|s| s.strip_suffix(b"\"\n}")).ok_or(old)?;
    let hash = sha(&bytes[..p]);
    if hash.as_bytes() != expected {
        return Err("The saved review changed. Save a new copy from the job.".into());
    }
    // Skip path arrays and auxiliary program text without materialising them.
    let doc: Document = serde_json::from_slice(&bytes).map_err(|e| format!("Cannot read this program record. {e}"))?;
    if doc.program_receipt.version != VERSION {
        return Err("Review from a different version. Save a new copy.".into());
    }
    Ok(doc)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Diagnostics {
    pub notices: usize,
    pub cam: bool,
    pub package: bool,
    pub head: bool,
    pub issues: Vec<String>,
}

impl super::tubelt8::Review {
    pub fn saved_receipt(&self) -> Receipt {
        let mut record = self.receipt.clone();
        let mut d = Diagnostics {
            notices: self.programs.iter().map(|p| p.notices.len()).sum(),
            cam: self.programs.iter().any(|p| p.cam_check.is_some()),
            package: self.programs.iter().any(|p| p.package_check.is_some()),
            head: self.head_check.is_some(),
            ..Default::default()
        };
        let mut check = |r: Result<(), String>| {
            if let Err(e) = r {
                d.issues.push(e);
            }
        };
        check(self.require_end_check());
        check(self.setup.require());
        check(self.motion.require());
        check(self.programs.iter().try_for_each(|p| super::tubelt8::target::require_applied(Some(&p.calculated))));
        if d.package {
            check(self.require_package_check())
        } else if d.cam {
            check(self.require_cam_check())
        }
        if let Some(h) = &self.head_check {
            check(h.require())
        }
        record.diagnostics = Some(d);
        record
    }
}

#[derive(Serialize)]
pub struct FileCheck {
    pub file: PathBuf,
    pub status: &'static str,
    pub message: String,
    pub credited_bars: usize,
    pub credited_designs: usize,
    pub record: Option<Receipt>,
}

#[derive(Default, Serialize)]
pub struct Count {
    pub designs: std::collections::BTreeSet<usize>,
    pub bars: std::collections::BTreeSet<usize>,
    pub missing_bars: Vec<usize>,
    pub pieces: u64,
}

#[derive(Serialize)]
pub struct Line {
    pub part: usize,
    pub name: String,
    pub ordered: u32,
    pub path_design: bool,
    pub lt8_design: bool,
    pub path_pieces: u64,
    pub lt8_pieces: u64,
}

#[derive(Serialize)]
pub struct Report {
    pub job: String,
    pub warning: &'static str,
    pub sheets: Sheets,
    pub ordered: u64,
    pub parts: Vec<Line>,
    pub bars: usize,
    pub plan_issue: Option<String>,
    pub target: Option<Lt8>,
    pub paths: Count,
    pub lt8: Count,
    pub package_bars: std::collections::BTreeSet<usize>,
    pub files: Vec<FileCheck>,
}

impl Report {
    pub fn summary(&self) -> String {
        let mut v = Vec::new();
        if self.sheets.present {
            v.push(self.sheets.summary())
        }
        if !self.parts.is_empty() {
            v.push(format!(
                "Tube · {} of {} pieces in bar path reviews and {} in matching LT8 studies.",
                self.paths.pieces, self.ordered, self.lt8.pieces,
            ));
            if !self.paths.designs.is_empty() || !self.lt8.designs.is_empty() {
                v.push(format!(
                    "Individual drawings · {} with paths and {} with LT8 studies.",
                    self.paths.designs.len(),
                    self.lt8.designs.len(),
                ));
            }
            if let Some(issue) = &self.plan_issue {
                v.push(issue.clone());
            }
        }
        let n = self.files.iter().filter(|f| f.status != "current").count();
        if n > 0 {
            v.push(format!("Review files needing attention · {n}."))
        }
        let alerts = self
            .files
            .iter()
            .filter(|f| {
                f.record
                    .as_ref()
                    .and_then(|r| r.diagnostics.as_ref())
                    .is_some_and(|d| d.notices != 0 || !d.issues.is_empty())
            })
            .count();
        if alerts > 0 {
            v.push(format!("LT8 files with notices or failed checks · {alerts}."))
        }
        if v.is_empty() {
            v.push("No sheet or tube parts in this job.".into())
        }
        v.push(WARNING.into());
        v.join(" ")
    }

    pub fn require(&self, mode: &str) -> Result<(), String> {
        let sheet = matches!(mode, "sheets" | "mixed");
        let paths = mode == "paths";
        let lt8 = matches!(mode, "lt8" | "packages" | "mixed");
        if !sheet && !paths && !lt8 {
            return Err("Choose require=sheets, paths, lt8, packages or mixed.".into());
        }
        if sheet && !self.sheets.matches {
            return Err(format!("Check the sheet export and all ordered quantities. {}", self.sheets.summary()));
        }
        if !lt8 && !paths {
            return Ok(());
        }
        if self.parts.is_empty() {
            return Err("No tube order. Choose a job with tube parts and nested bars.".into());
        }
        if let Some(e) = &self.plan_issue {
            return Err(e.clone());
        }
        if lt8 && self.target.is_none() {
            return Err("Choose settings and grade to check LT8 studies.".into());
        }
        if let Some(f) = self.files.iter().find(|f| f.status != "current") {
            return Err(format!("Review {}. {}", f.file.display(), f.message));
        }
        let c = if paths { &self.paths } else { &self.lt8 };
        if self.bars == 0
            || c.bars.len() != self.bars
            || c.pieces != self.ordered
            || self.parts.iter().any(|p| u64::from(p.ordered) != if paths { p.path_pieces } else { p.lt8_pieces })
        {
            return Err(format!(
                "Choose a current {} review for each bar. {} of {} bars, {} of {} pieces. Single designs do not cover bar quantities.",
                if paths { "path" } else { "LT8" },
                c.bars.len(),
                self.bars,
                c.pieces,
                self.ordered
            ));
        }
        if lt8 {
            for file in &self.files {
                let Some(d) = file.record.as_ref().and_then(|r| r.diagnostics.as_ref()) else { continue };
                if let Some(issue) = d.issues.first() {
                    return Err(format!("Check {}. {issue}", file.file.display()));
                }
                if d.notices != 0 {
                    return Err(format!("Check {}. LT8 notices remaining · {}.", file.file.display(), d.notices));
                }
            }
            if mode == "packages" && self.package_bars.len() != self.bars {
                return Err(format!(
                    "Save an LT8 study with package_check=require for each bar. {} of {} bar packages checked.",
                    self.package_bars.len(),
                    self.bars
                ));
            }
        }
        Ok(())
    }

    // TU805. Only current, distinct physical bars credit pieces. A part
    // file documents the drawing even when its order has many copies.
    fn credit(&mut self, job: &JobFile, plan: Option<(&Plan, &str)>, doc: &Document) -> Result<(usize, usize), String> {
        let r = &doc.program_receipt;
        if doc.job != self.job {
            return Err("Another job. Choose a review saved under this job name.".into());
        }
        let is_study = r.lt8.is_some();
        if is_study != r.diagnostics.is_some() {
            return Err("Incomplete LT8 record. Save a new study.".into());
        }
        let count = if is_study { &mut self.lt8 } else { &mut self.paths };
        let check_target = || -> Result<(), String> {
            if let Some(t) = &r.lt8
                && let Some(selected) = &self.target
            {
                if t.settings_sha256 != selected.settings_sha256
                    || t.machine != selected.machine
                    || t.software != selected.software
                {
                    return Err("Different LT8 settings or target. Check the settings file and machine slot.".into());
                }
                if t.grade != selected.grade {
                    return Err(format!("Study uses grade {}. Check the selected grade.", t.grade));
                }
                if t.choices_sha256 != selected.choices_sha256 {
                    return Err(
                        "Different LT8 process choices. Match the study options, including travel requests.".into()
                    );
                }
            }
            Ok(())
        };
        let mut added = (0, 0);
        match &r.scope {
            Scope::Design { part, drawing_sha256 } => {
                let cur = part
                    .checked_sub(1)
                    .and_then(|i| job.tube_parts.get(i))
                    .ok_or("The tube part is missing. Recheck the order.")?;
                if &drawing(&self.job, *part, cur)? != drawing_sha256 {
                    return Err("Drawing, material or order changed. Save a new design review.".into());
                }
                check_target()?;
                if !is_study || self.target.is_some() {
                    added.1 = usize::from(count.designs.insert(*part));
                }
            }
            Scope::Bars { first_bar, count: n, plan_sha256 } => {
                let (p, rev) = plan.ok_or("No current layout. Nest bars again and save new reviews.")?;
                if plan_sha256 != rev {
                    return Err("Order or bar layout changed. Save new bar reviews.".into());
                }
                let last = first_bar
                    .checked_add(*n)
                    .and_then(|i| i.checked_sub(1))
                    .filter(|&i| *n > 0 && *first_bar > 0 && i <= p.bars.len() && (!is_study || *n == 1))
                    .ok_or("Bar numbers do not fit this layout. Save new reviews.")?;
                check_target()?;
                if !is_study || self.target.is_some() {
                    for number in *first_bar..=last {
                        if r.diagnostics
                            .as_ref()
                            .is_some_and(|d| d.package && d.cam && d.notices == 0 && d.issues.is_empty())
                        {
                            self.package_bars.insert(number);
                        }
                        if !count.bars.insert(number) {
                            continue;
                        }
                        added.0 += 1;
                        for piece in &p.bars[number - 1].pieces {
                            let row = &mut self.parts[piece.part];
                            if is_study {
                                row.lt8_pieces += 1
                            } else {
                                row.path_pieces += 1
                            }
                            count.pieces += 1;
                        }
                    }
                }
            }
        }
        Ok(added)
    }
}

pub fn inspect(
    job: &JobFile,
    files: &[PathBuf],
    target: Option<Lt8>,
    sheet: Option<SheetSetup<'_>>,
) -> Result<Report, String> {
    if files.len() > MAX_FILES {
        return Err(format!("Check at most {MAX_FILES} review files at once."));
    }
    let mut plan_issue = None;
    let plan = match job.bar_plan.as_deref() {
        Some(plan) => match plan.check(&job.tube_parts).and_then(|_| plan.revision(&job.name, &job.tube_parts)) {
            Ok(rev) => Some((plan, rev)),
            Err(e) => {
                plan_issue = Some(e);
                None
            }
        },
        None => {
            if !job.tube_parts.is_empty() {
                plan_issue = Some(super::tubeplan::NO_PLAN.into());
            }
            None
        }
    };
    let mut report = Report {
        job: job.name.clone(),
        warning: WARNING,
        sheets: Sheets::inspect(job, sheet),
        ordered: job.tube_parts.iter().map(|p| u64::from(p.qty)).sum(),
        parts: job
            .tube_parts
            .iter()
            .enumerate()
            .map(|(i, p)| Line {
                part: i + 1,
                name: p.name.clone(),
                ordered: p.qty,
                path_design: false,
                lt8_design: false,
                path_pieces: 0,
                lt8_pieces: 0,
            })
            .collect(),
        bars: plan.as_ref().map_or(0, |(p, _)| p.bars.len()),
        plan_issue,
        target,
        paths: Count::default(),
        lt8: Count::default(),
        package_bars: Default::default(),
        files: vec![],
    };
    let mut remaining = MAX_TOTAL;
    for path in files {
        let mut row = FileCheck {
            file: path.clone(),
            status: "unreadable",
            message: String::new(),
            credited_bars: 0,
            credited_designs: 0,
            record: None,
        };
        match read(path, &mut remaining) {
            Err(e) => row.message = e,
            Ok(doc) => {
                match report.credit(job, plan.as_ref().map(|(p, r)| (*p, r.as_str())), &doc) {
                    Err(e) => {
                        row.status = "stale";
                        row.message = e;
                    }
                    Ok(_) if doc.program_receipt.lt8.is_some() && report.target.is_none() => {
                        row.status = "unverified";
                        row.message =
                            "Drawing or layout matches. Choose settings and grade to check the LT8 target.".into();
                    }
                    Ok((bars, designs)) => {
                        row.status = "current";
                        row.credited_bars = bars;
                        row.credited_designs = designs;
                        row.message = if bars + designs == 0 {
                            "Already counted.".into()
                        } else if designs > 0 {
                            "Design matches. No bar quantity credited.".into()
                        } else {
                            if bars == 1 { "One bar counted.".into() } else { format!("{bars} bars counted.") }
                        };
                    }
                }
                row.record = Some(doc.program_receipt);
            }
        }
        report.files.push(row);
    }
    for c in [&mut report.paths, &mut report.lt8] {
        c.missing_bars = (1..=report.bars).filter(|n| !c.bars.contains(n)).collect();
    }
    for line in &mut report.parts {
        line.path_design = report.paths.designs.contains(&line.part);
        line.lt8_design = report.lt8.designs.contains(&line.part);
    }
    Ok(report)
}
