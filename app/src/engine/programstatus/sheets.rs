//! TU807–809. Compare the expected output of the active sheet post in place.
//! Do not call export. It can replace or remove programs.
use super::JobFile;
use crate::{
    blm,
    engine::{self, stockflow},
    nest,
};
use serde::Serialize;
use std::{
    io::Read,
    path::{Path, PathBuf},
};

pub struct SheetSetup<'a> {
    /// The same base directory as export, above the job folder.
    pub base: &'a Path,
    pub library: &'a Path,
    pub post: &'a crate::post::PostConfig,
    pub blm: &'a blm::BlmSettings,
    pub stock: &'a crate::stock::StockSettings,
}

#[derive(Default, Serialize)]
pub struct Sheets {
    pub present: bool,
    pub directory: Option<PathBuf>,
    pub ordered: u64,
    pub placed: u64,
    pub working_sheets: usize,
    pub runs: usize,
    pub matches: bool,
    pub files: Vec<Output>,
    pub issues: Vec<String>,
}
#[derive(Serialize)]
pub struct Output {
    pub name: String,
    pub issue: Option<String>,
}

fn leaf(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', ':', '\0'])
}

fn bytes(dir: &Path, name: &str, max: usize) -> Result<Vec<u8>, String> {
    if !leaf(name) {
        return Err("Invalid program name.".into());
    }
    let path = dir.join(name);
    let meta = path.symlink_metadata().map_err(|e| format!("Cannot read file. {e}"))?;
    if !meta.is_file() {
        return Err("Choose regular files in the job folder.".into());
    }
    if meta.len() > max as u64 {
        return Err("Larger than the current output.".into());
    }
    let mut data = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(max as u64 + 1).read_to_end(&mut data))
        .map_err(|e| format!("Cannot read file. {e}"))?;
    if data.len() > max {
        return Err("Larger than the current output.".into());
    }
    Ok(data)
}

// A BVC has a fresh job identifier in the second member, JobInfo.xml.
// Take only its identifier from the saved file. Bound expansion by the
// size of our own XML and verify every byte of the rebuilt archive below.
fn info(zip: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut at = 0;
    for member in 0..2 {
        let h = zip.get(at..at + 30)?;
        if !h.starts_with(b"PK\x03\x04") {
            return None;
        }
        let size = u32::from_le_bytes(h[18..22].try_into().ok()?) as usize;
        let n = u16::from_le_bytes(h[26..28].try_into().ok()?) as usize;
        let extra = u16::from_le_bytes(h[28..30].try_into().ok()?) as usize;
        let start = at + 30 + n + extra;
        at = start.checked_add(size)?;
        let data = zip.get(start..at)?;
        if member == 1 {
            return miniz_oxide::inflate::decompress_to_vec_with_limit(data, limit).ok();
        }
    }
    None
}

fn identify(expected: &mut [u8], got: &[u8], id: &mut Option<Vec<u8>>) -> Option<()> {
    let tag = b"<JobInfo Guid=\"";
    let pos = expected.windows(tag.len()).position(|s| s == tag)? + tag.len();
    let raw = got.get(pos..pos + 36)?;
    if !raw.iter().enumerate().all(|(i, b)| match i {
        8 | 13 | 18 | 23 => *b == b'-',
        14 => *b == b'4',
        19 => b"89ab".contains(b),
        _ => b.is_ascii_hexdigit(),
    }) || id.as_deref().is_some_and(|v| v != raw)
    {
        return None;
    }
    *id = Some(raw.to_vec());
    expected.get_mut(pos..pos + 36)?.copy_from_slice(raw);
    Some(())
}

fn zip_matches<T: AsRef<[u8]>>(files: &[(String, T)], got: &[u8]) -> bool {
    let Some(stamp) = got.get(10..14) else { return false };
    let stamp = (u16::from_le_bytes([stamp[0], stamp[1]]), u16::from_le_bytes([stamp[2], stamp[3]]));
    blm::zip_dated(files, stamp) == got
}

impl Sheets {
    pub fn summary(&self) -> String {
        if !self.present {
            return "No sheet work.".into();
        }
        let matching = self.files.iter().filter(|f| f.issue.is_none()).count();
        let what = if self.matches {
            "matches"
        } else if self.directory.is_none() {
            "unchecked"
        } else {
            "needs review"
        };
        format!(
            "Sheets · {} of {} pieces nested, {matching} of {} files agree. Export {what}.",
            self.placed,
            self.ordered,
            self.files.len()
        )
    }

    pub(super) fn inspect(j: &JobFile, setup: Option<SheetSetup<'_>>) -> Self {
        if j.parts.is_empty() && j.sheets.is_empty() {
            return Self::default();
        }
        let mut s = Self { present: true, ..Self::default() };
        for (k, _) in j.sheets.iter().enumerate() {
            if engine::has_work(&j.sheets, &j.cut_lines, k) {
                s.working_sheets += 1;
                s.runs += nest::runs_at(&j.formats, k);
            }
        }
        for (i, p) in j.parts.iter().enumerate() {
            let n = nest::placed_on(&j.sheets, &j.formats, i) as u64;
            s.placed += n;
            s.ordered += u64::from(p.qty);
            if n != u64::from(p.qty) {
                s.issues.push(format!("Part {} · {}. {n} nested, {} ordered.", i + 1, p.name, p.qty))
            }
        }
        if j.stale {
            s.issues.push("Sheet nest needs an update.".into())
        }
        if s.working_sheets == 0 {
            s.issues.push("No sheets have work. Nest the sheet parts first.".into());
            return s;
        }
        let Some(setup) = setup else {
            s.issues.push("Choose the base folder used by the sheet export.".into());
            return s;
        };
        if let Err(e) = s.check(j, setup) {
            s.issues.push(e)
        }
        s.matches = s.issues.is_empty() && !s.files.is_empty() && s.files.iter().all(|f| f.issue.is_none());
        s
    }

    fn compare(&mut self, dir: &Path, name: &str, max: usize, matches: impl FnOnce(&[u8]) -> bool) {
        let issue = match bytes(dir, name, max) {
            Err(e) => Some(e),
            Ok(b) if matches(&b) => None,
            Ok(_) => Some("Contents differ from the current export.".into()),
        };
        self.files.push(Output { name: name.into(), issue })
    }

    fn exact(&mut self, dir: &Path, name: &str, expected: &[u8]) {
        self.compare(dir, name, expected.len(), |b| expected == b);
    }

    fn check(&mut self, j: &JobFile, setup: SheetSetup<'_>) -> Result<(), String> {
        let SheetSetup { base, library, post, blm, stock } = setup;
        if let Some(e) = post.refusal() {
            return Err(e);
        }
        let name = engine::safe_name(&j.name);
        if !leaf(&name) {
            return Err("Choose a job name that identifies one export folder.".into());
        }
        let dir = base.join(name);
        self.directory = Some(dir.clone());
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err("Job folder missing or linked. Select the export base folder above this job.".into());
        }
        self.exact(&dir, engine::JOB_MARKER, format!("{}\r\n", j.name).as_bytes());
        if self.files[0].issue.is_some() {
            return Err("Check the name on the sheet export folder.".into());
        }
        let cuts = &j.cut_lines;
        let plans = j.plans();
        let blm = engine::blm_for(&j.spec, blm, &j.name);
        let marks = stockflow::all_remnant_marks(library, &j.stock_sheets(), &j.formats, stock);
        let marks_at = |k: usize| marks.get(k).map_or(&[][..], Vec::as_slice);
        let spec = |k| j.spec.for_format(&engine::format_at(&j.formats, &j.spec, k));
        let bridge = stock.line.edge_offset;
        if let Some(w) = engine::overlap_warning(&j.parts, &j.sheets, spec) {
            self.issues.push(w)
        }
        let sets = if blm.on {
            engine::blm_sets(&j.parts, &j.sheets, &j.formats, &plans, &j.spec, cuts, marks_at, &blm, true)?
        } else {
            vec![]
        };
        for (k, sheet) in j.sheets.iter().enumerate() {
            let f = spec(k);
            let c = cuts.get(k).map_or(&[][..], Vec::as_slice);
            let issues = engine::stop_issues(&j.parts, sheet, &f, &plans[k], c);
            if !issues.is_empty() {
                return Err(engine::stop_refusal(k + 1, &issues));
            }
            if post.omax
                && let Some(e) = engine::omax_refusal(k + 1, sheet, &f, &plans[k], c, marks_at(k), bridge)
            {
                return Err(e);
            }
            if !engine::has_work(&j.sheets, cuts, k) || post.bystar.is_some() {
                continue;
            }
            if let Some(set) = sets.get(k) {
                if let Some(w) = &set.warning {
                    self.issues.push(w.clone())
                }
                self.exact(&dir, &format!("{}.XML", set.nest), set.xml.as_bytes());
                let max = blm::zip(&set.spf).len();
                self.compare(&dir, &format!("{}.zip", set.nest), max, |b| zip_matches(&set.spf, b));
            } else {
                let file = post.file_name(&j.name, k + 1);
                let render = |date| {
                    engine::program_dated(
                        k + 1,
                        &j.parts,
                        sheet,
                        &f,
                        &plans[k],
                        c,
                        marks_at(k),
                        post,
                        bridge,
                        nest::runs_at(&j.formats, k),
                        date,
                    )
                };
                let expected = render(0.);
                if post.omax {
                    self.compare(&dir, &file, expected.len() + 32, |bytes| {
                        let date = std::str::from_utf8(bytes).ok().and_then(|s| s.lines().nth(3)?.parse::<f64>().ok());
                        date.is_some_and(|v| v.is_finite() && v > 0. && render(v).as_bytes() == bytes)
                    })
                } else {
                    self.exact(&dir, &file, expected.as_bytes());
                }
            }
        }
        if let Some(post) = post.bystar.as_deref()
            && let Some(group) = engine::bystar_files(
                &j.name,
                &j.parts,
                &j.sheets,
                &j.formats,
                &plans,
                &j.spec,
                cuts,
                &marks,
                post,
                Some(&blm),
                stock,
            )?
        {
            let mut id = None;
            for (n, mut data) in group.loose {
                if n == "JobInfo.xml" {
                    self.compare(&dir, &n, data.len(), |b| identify(&mut data, b, &mut id).is_some() && data == b);
                } else {
                    self.exact(&dir, &n, &data)
                }
            }
            for (n, data) in group.bvcs {
                let mut files = crate::progimport::read_zip(&data)?;
                self.compare(&dir, &n, data.len() + 65536, |b| {
                    let Some((_, xml)) = files.iter_mut().find(|(n, _)| n == "JobInfo.xml") else { return false };
                    let Some(got) = info(b, xml.len()) else { return false };
                    identify(xml, &got, &mut id).is_some() && zip_matches(&files, b)
                })
            }
        }
        self.exact(&dir, "parts.csv", engine::export_parts_csv(&j.parts, &j.sheets, &j.formats).as_bytes());
        let mut known = engine::overflow::program_names(&j.name, post, &blm.job);
        known.insert("jobinfo.xml".into());
        let key = |name: &str| if cfg!(windows) { name.to_lowercase() } else { name.to_owned() };
        let expected: std::collections::HashSet<_> = self.files.iter().map(|f| key(&f.name)).collect();
        if expected.len() != self.files.len() {
            self.issues.push("Two sheet outputs would use the same filename.".into());
        }
        for entry in std::fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let name = entry.map_err(|e| e.to_string())?.file_name().to_string_lossy().into_owned();
            if known.contains(&name.to_lowercase()) && !expected.contains(&key(&name)) {
                self.files.push(Output {
                    name,
                    issue: Some("Extra file with a program name. Check the earlier export.".into()),
                });
            }
        }
        Ok(())
    }
}
