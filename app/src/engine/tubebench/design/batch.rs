//! TU265. Join only records among the selected local files. A drawing
//! without a saved CAM project is visible but cannot establish a link.
use super::super::{PartScore, files_with_extension};
use super::{Comparison, Path, Report, Result, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Serialize)]
pub struct Batch {
    pub files: usize,
    pub set_sha256: Option<String>,
    pub unreadable: usize,
    pub preview_differences: usize,
    pub without_project: usize,
    pub projects: usize,
    pub linked: usize,
    pub missing: usize,
    pub ambiguous: usize,
    pub matching_stock: usize,
    pub matching_lengths: usize,
    pub matches: usize,
    pub items: Vec<Row>,
}
#[derive(Serialize)]
pub struct Row {
    pub source: String,
    pub source_sha256: Option<String>,
    pub project: Option<usize>,
    pub part: Option<String>,
    pub status: &'static str,
    pub error: Option<String>,
    pub check: Option<Comparison>,
}

impl Batch {
    pub fn read(folder: &Path, scores: &[PartScore]) -> Result<Self> {
        let files = files_with_extension(folder, "artube")?;
        let mut out = Self { files: files.len(), ..Default::default() };
        let mut lookup = BTreeMap::<_, Vec<_>>::new();
        for score in scores {
            if let Some(r) = &score.verification.design_reference
                && let (Some(document), Some(cam)) = (&r.document, &r.cam)
            {
                lookup.entry((document.clone(), cam.clone())).or_default().push(score);
            }
        }
        let mut uses = BTreeMap::<_, Vec<usize>>::new();
        let mut digests = Vec::new();
        for file in files {
            let report = match Report::read(&file) {
                Ok(r) => r,
                Err(e) => {
                    out.unreadable += 1;
                    out.items.push(Row {
                        source: file.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                        source_sha256: None,
                        project: None,
                        part: None,
                        status: "unreadable",
                        error: Some(e),
                        check: None,
                    });
                    continue;
                }
            };
            digests.push(report.source_sha256.clone());
            out.preview_differences += usize::from(!report.preview.matches_drawing);
            let make_row = || Row {
                source: report.source.clone(),
                source_sha256: Some(report.source_sha256.clone()),
                project: None,
                part: None,
                status: "no-project",
                error: None,
                check: None,
            };
            if report.projects.is_empty() {
                out.without_project += 1;
                out.items.push(make_row());
                continue;
            }
            for link in &report.projects {
                if out.items.len() >= super::super::MAX_FILES {
                    return Err("Too many project links. Select a smaller folder.".into());
                }
                out.projects += 1;
                let key = (report.document.clone(), link.cam.clone());
                let candidates = lookup.get(&key).map(Vec::as_slice).unwrap_or(&[]);
                uses.entry(key).or_default().push(out.items.len());
                let mut row = make_row();
                row.project = Some(link.number);
                row.status = match candidates {
                    [] => "missing",
                    [score] => {
                        let cmp = report.compare(&score.verification)?;
                        let status = cmp.status;
                        row.part = Some(score.name.clone());
                        row.check = Some(cmp);
                        status
                    }
                    _ => "ambiguous",
                };
                out.items.push(row);
            }
        }
        if out.files > 0 && out.unreadable == 0 {
            digests.sort_unstable();
            let mut bytes = b"LT8-DESIGNS-1\n".to_vec();
            for hash in digests {
                bytes.extend_from_slice(hash.as_bytes());
            }
            out.set_sha256 = Some(super::super::input::digest(&bytes));
        }
        // A second design for the same identifiers invalidates both claims.
        for indices in uses.values().filter(|v| v.len() > 1) {
            for &i in indices {
                out.items[i].status = "ambiguous";
                out.items[i].part = None;
                out.items[i].check = None;
            }
        }
        for row in &out.items {
            match row.status {
                "unreadable" | "no-project" => {}
                "missing" | "unlinked" | "wrong-target" => out.missing += 1,
                "ambiguous" => out.ambiguous += 1,
                _ => {
                    let c = row.check.as_ref().ok_or("Incomplete design comparison.")?;
                    out.linked += 1;
                    out.matching_stock += usize::from(c.stock_matches);
                    out.matching_lengths += usize::from(c.length_matches);
                    out.matches += usize::from(c.matches());
                }
            }
        }
        Ok(out)
    }

    pub fn summary(&self) -> String {
        format!(
            "{} design(s), {} without a CAM project. {} of {} projects link to one part and target. {} stock matches, {} drawing lengths agree. {} unreadable, {} missing or wrong targets, {} ambiguous, {} preview differences.",
            self.files,
            self.without_project,
            self.linked,
            self.projects,
            self.matching_stock,
            self.matching_lengths,
            self.unreadable,
            self.missing,
            self.ambiguous,
            self.preview_differences
        )
    }

    pub fn require(&self, mode: &str) -> Result<()> {
        if mode == "report" {
            return Ok(());
        }
        if !matches!(mode, "linked" | "match") {
            return Err("Choose designs=report, linked or match.".into());
        }
        if self.projects == 0
            || self.unreadable != 0
            || self.linked != self.projects
            || (mode == "match" && (self.matches != self.projects || self.preview_differences != 0))
        {
            return Err(format!(
                "{}. {} Use designs=report to locate each difference.",
                if mode == "match" { "Design comparison failed" } else { "Design link check failed" },
                self.summary()
            ));
        }
        Ok(())
    }
}
