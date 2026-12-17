//! TU228–230. One checked layout for the operator, the GUI and agents.
//! The PDF is a planning record. It cannot issue stock or transmit a program.
use super::{
    bars::Bar,
    tube::TubePart,
    tubeplan::{self, Plan},
    tubeprogram,
};
use serde::Serialize;
use std::{collections::BTreeMap, io::Write, path::Path};

mod layout;
mod pdf;
#[cfg(test)]
mod tests;

const WARNING: &str = "Offline plan only. Check stock and the approved program before cutting.";
const MAX_PAGES: usize = 512;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Paper {
    #[default]
    A4,
    Letter,
}

impl Paper {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.to_ascii_lowercase().as_str() {
            "a4" => Ok(Self::A4),
            "letter" => Ok(Self::Letter),
            _ => Err("Choose paper=a4 or paper=letter.".into()),
        }
    }
    fn size(self) -> [f32; 2] {
        match self {
            Self::A4 => [210. * 72. / 25.4, 297. * 72. / 25.4],
            Self::Letter => [612., 792.],
        }
    }
}

/// TU230. Every physical bar starts on a new page.
pub fn page_count(bars: &[Bar], paper: Paper) -> usize {
    bars.iter().map(|b| b.pieces.len().div_ceil(layout::rows(paper))).sum()
}

#[derive(Serialize)]
pub struct Report {
    pub paper: Paper,
    pub plan_sha256: String,
    pub pages: usize,
    pub pieces: usize,
    pub bars: Vec<Sheet>,
    pub warning: &'static str,
}

impl Report {
    pub fn summary(&self) -> String {
        format!(
            "Saved {} pieces on {} bar(s) in {} page(s). Plan {}. {WARNING}",
            self.pieces,
            self.bars.len(),
            self.pages,
            &self.plan_sha256[..12]
        )
    }
}

#[derive(Serialize)]
pub struct Sheet {
    pub bar: usize,
    pub program_name: String,
    pub first_page: usize,
    pub pages: usize,
    pub stock_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weld_position: Option<String>,
    pub length: f64,
    pub pieces: usize,
    pub shared: usize,
    pub reversed: usize,
    pub gain: f64,
    pub occupied: f64,
    pub cuts: usize,
    pub marks: usize,
    pub leftover: f64,
    pub keep: bool,
}

struct Design {
    cuts: usize,
    marks: usize,
    points: usize,
    start_points: usize,
    profile: String,
    material: String,
}

impl Design {
    /// Validate a design with the same run as the nominal program. Only
    /// its counts and stock description are needed for repeat pieces.
    fn checked(p: &TubePart) -> Result<Self, String> {
        let program = tubeprogram::part(p).map_err(|e| format!("{} — {e}", p.name))?;
        let marks = program.cuts.iter().filter(|c| c.kind == "mark").count();
        let start = program.cuts.iter().find(|c| c.kind == "start").ok_or("The part has no starting cut.")?;
        Ok(Self {
            cuts: program.cuts.len() - marks,
            marks,
            points: program.point_count(),
            start_points: start.points.len(),
            profile: program.section.dimensions(),
            material: program.material,
        })
    }
}

impl Sheet {
    fn checked(
        report: &Report,
        job: &str,
        parts: &[TubePart],
        designs: &mut BTreeMap<(usize, bool), Design>,
        bar: usize,
        b: &Bar,
    ) -> Result<Self, String> {
        let drawings = tubeprogram::check_spacing(parts, b)?;
        let mut sheet = Self {
            bar,
            program_name: tubeplan::bar_name(job, bar),
            first_page: report.pages + 1,
            pages: page_count(std::slice::from_ref(b), report.paper),
            pieces: b.pieces.len(),
            shared: 0,
            reversed: b.pieces.iter().filter(|p| p.reversed).count(),
            gain: b.gain(),
            occupied: b.occupied(),
            cuts: 0,
            marks: 0,
            stock_ref: b.stock_ref.clone(),
            weld_position: b.weld_position(parts)?,
            length: b.length,
            leftover: b.leftover,
            keep: b.keep,
        };
        if sheet.pieces == 0 || report.pages + sheet.pages > MAX_PAGES {
            return Err(format!(
                "A bar plan must have pieces and at most {MAX_PAGES} pages. Choose a single bar or divide the order."
            ));
        }
        let mut remaining = tubeprogram::MAX_POINTS;
        for piece in &b.pieces {
            if let std::collections::btree_map::Entry::Vacant(e) = designs.entry((piece.part, piece.reversed)) {
                e.insert(Design::checked(drawings.get(piece))?);
            }
            let d = &designs[&(piece.part, piece.reversed)];
            let points = d.points - if piece.shared { d.start_points } else { 0 };
            remaining = remaining
                .checked_sub(points)
                .ok_or_else(|| format!("Bar {bar} is too large to review. Program fewer pieces on this bar."))?;
            sheet.cuts += d.cuts - usize::from(piece.shared);
            sheet.shared += usize::from(piece.shared);
            sheet.marks += d.marks;
        }
        Ok(sheet)
    }
}

struct Drawing<'a> {
    report: &'a Report,
    plan: &'a Plan,
    parts: &'a [TubePart],
    designs: &'a BTreeMap<(usize, bool), Design>,
}

fn render(
    job: &str,
    parts: &[TubePart],
    plan: &Plan,
    selection: Option<usize>,
    paper: Paper,
) -> Result<(Report, Vec<u8>), String> {
    plan.check(parts)?;
    let mut report =
        Report { paper, plan_sha256: plan.revision(job, parts)?, pages: 0, pieces: 0, bars: vec![], warning: WARNING };
    let mut designs = BTreeMap::new();
    for (i, b) in plan.bars.iter().enumerate() {
        if selection.is_some_and(|n| n != i) {
            continue;
        }
        let sheet = Sheet::checked(&report, job, parts, &mut designs, i + 1, b)?;
        report.pieces += sheet.pieces;
        report.pages += sheet.pages;
        report.bars.push(sheet);
    }
    if report.bars.is_empty() {
        return Err("Choose bar=all or a bar listed by tube-bars.".into());
    }
    let drawing = Drawing { report: &report, plan, parts, designs: &designs };
    let mut book = pdf::Book::new(paper.size())?;
    for sheet in &report.bars {
        for page in 0..sheet.pages {
            book.page(|canvas| drawing.page(sheet, page, canvas)).map_err(|e| format!("Bar {} — {e}", sheet.bar))?;
        }
    }
    Ok((report, book.finish()))
}

/// TU230. Zero-based physical bar, or the whole order. Finish the entire
/// document before creating its destination, even on a shared drive.
pub fn save(
    path: &Path,
    job: &str,
    parts: &[TubePart],
    plan: Option<&Plan>,
    selection: Option<usize>,
    paper: Paper,
) -> Result<Report, String> {
    if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pdf")) {
        return Err("Save a bar plan to a new .pdf file.".into());
    }
    let (report, bytes) = render(job, parts, plan.ok_or(tubeplan::NO_PLAN)?, selection, paper)?;
    let mut file = std::fs::File::create_new(path)
        .map_err(|e| format!("Choose a new bar plan filename. {} — {e}", path.display()))?;
    if let Err(e) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(format!("Could not write {} — {e}", path.display()));
    }
    Ok(report)
}
