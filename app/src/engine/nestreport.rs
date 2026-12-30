//! NP1–NP4. The nest report: a PDF of a job's nested sheets for the shop
//! floor and the order system, with a picture of each different sheet, its
//! size, material and thickness, how often it is cut, and its parts with
//! their quantities. It reads the job and changes nothing.
use super::{
    JobFile, format_sig, layout_sig, material, nest,
    pdf::{Book, Color, Page, Paper, bold, text},
    render::ReportPicture,
};
use crate::units::LenUnit;
use serde::Serialize;
use std::path::Path;

const INK: Color = [17, 40, 64];
const DIM: Color = [62, 84, 104];
const PALE: Color = [240, 245, 249];
const HAIR: Color = [198, 211, 222];
const BLUE: Color = [25, 78, 137];
const WHITE: Color = [255, 255, 255];
/// The page's margin, points.
const M: f32 = 33.;
/// Room kept free for the page's foot.
const FOOT: f32 = 50.;
/// Where a page's own content starts, under its heading.
const TOP: f32 = 98.;
/// The tallest a sheet's picture gets, so its table starts on the same page.
const PICTURE: f32 = 330.;
/// The table's heading, and a one-line row and each further line of one.
const HEAD: f32 = 24.;
const ROW: f32 = 18.;
const LINE: f32 = 12.;

/// One different sheet of the job (NP1).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Sheet {
    /// The job's sheets it stands for, numbered from 1.
    pub sheets: Vec<usize>,
    /// How many times it is cut, each sheet's cycles counted.
    pub count: usize,
    pub w_mm: f64,
    pub h_mm: f64,
    /// Its stock sheet or remnant, when it is one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub stock_ref: String,
    pub remnant: bool,
    pub parts: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    /// Its number in the picture and the table.
    pub no: usize,
    #[serde(skip)]
    part: usize,
    pub part_number: String,
    /// On one sheet, and on all the sheets cut like it.
    pub per_sheet: usize,
    pub total: usize,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub job: String,
    pub material: String,
    pub thickness_mm: f64,
    /// Sheets cut in all, and pages in the file.
    pub sheets_cut: usize,
    pub pages: usize,
    pub sheets: Vec<Sheet>,
}

impl Report {
    pub fn summary(&self) -> String {
        let n = |k: usize, what: &str| crate::design::count(k, what);
        format!("Nest report of {}: {}, {} in all, {}.", self.job, n(self.sheets.len(), "different sheet"), n(self.sheets_cut, "sheet"), n(self.pages, "page"))
    }
}

/// NP1: sheets with the same parts in the same places on the same kind of
/// sheet, cut off along the same lines, are one entry with a count. A sheet
/// with no parts is left out.
fn sheets_of(job: &JobFile) -> Vec<Sheet> {
    let mut found: Vec<(Vec<super::LayoutKey>, Sheet)> = vec![];
    for (k, placed) in job.sheets.iter().enumerate().filter(|(_, s)| !s.is_empty()) {
        let sig = layout_sig(placed);
        let f = job.format(k);
        let runs = nest::runs_at(&job.formats, k);
        let same = |s: &Sheet| format_sig(&job.format(s.sheets[0] - 1)) == format_sig(&f) && job.cuts(s.sheets[0] - 1) == job.cuts(k);
        if let Some((_, s)) = found.iter_mut().find(|(g, s)| *g == sig && same(s)) {
            s.sheets.push(k + 1);
            s.count += runs;
            continue;
        }
        let mut parts: Vec<Row> = vec![];
        for (i, p) in job.parts.iter().enumerate() {
            let per_sheet = placed.iter().filter(|pl| pl.part == i).count();
            if per_sheet > 0 {
                parts.push(Row { no: parts.len() + 1, part: i, part_number: printable(&p.name), per_sheet, total: 0 });
            }
        }
        found.push((sig, Sheet { sheets: vec![k + 1], count: runs, w_mm: f.w, h_mm: f.h, stock_ref: printable(&f.stock_ref), remnant: f.remnant, parts }));
    }
    let mut out: Vec<Sheet> = found.into_iter().map(|(_, s)| s).collect();
    for s in &mut out {
        for r in &mut s.parts {
            r.total = r.per_sheet * s.count;
        }
    }
    out
}

/// A name on one line: tabs and line breaks print as spaces.
fn printable(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string()
}

/// "Sheet 2", "Sheets 1 to 4 and 7".
fn sheet_names(v: &[usize]) -> String {
    let mut runs: Vec<(usize, usize)> = vec![];
    for &n in v {
        match runs.last_mut() {
            Some(r) if r.1 + 1 == n => r.1 = n,
            _ => runs.push((n, n)),
        }
    }
    let names: Vec<String> = runs.iter().map(|&(a, b)| if a == b { a.to_string() } else { format!("{a} to {b}") }).collect();
    let list = match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    };
    format!("{} {list}", if v.len() == 1 { "Sheet" } else { "Sheets" })
}

/// A sheet's rows on its pages: each page's first row and the one after its
/// last. The last page also has room for the total under them.
fn paginate(heights: &[f32], first: f32, next: f32) -> Vec<(usize, usize)> {
    let mut pages = vec![];
    let (mut start, mut used, mut room) = (0, 0., first);
    for (i, h) in heights.iter().enumerate() {
        let total = if i + 1 == heights.len() { ROW } else { 0. };
        if used + h + total > room && i > start {
            pages.push((start, i));
            (start, used, room) = (i, 0., next);
        }
        used += h;
    }
    pages.push((start, heights.len()));
    pages
}

/// The report and its PDF. `date` is printed at the foot of each page.
fn render(job: &JobFile, unit: LenUnit, paper: Paper, date: &str) -> Result<(Report, Vec<u8>), String> {
    let sheets = sheets_of(job);
    if sheets.is_empty() {
        return Err("There is nothing nested to report. Nest the job's parts first.".into());
    }
    let name = printable(&job.name);
    let mut report = Report { job: name, material: printable(&material::name_or(job.spec.material, "?")), thickness_mm: job.spec.thickness, sheets_cut: sheets.iter().map(|s| s.count).sum(), pages: 0, sheets };
    let [w, h] = paper.size();
    let mut book = Book::new([w, h])?;
    let wide = w - 2. * M;
    let mut layouts = vec![];
    for s in &report.sheets {
        let picture = ReportPicture::new(job, s.sheets[0] - 1, [wide, PICTURE]);
        let names: Vec<Vec<String>> = s.parts.iter().map(|r| book.lines(bold(10., INK), name_width(wide), &r.part_number)).collect::<Result<_, _>>()?;
        let heights: Vec<f32> = names.iter().map(|n| ROW + LINE * (n.len() - 1) as f32).collect();
        let table = PICTURE_TOP + picture.size[1] + 14. + HEAD;
        let pages = paginate(&heights, h - FOOT - table, h - FOOT - TOP - HEAD);
        report.pages += pages.len();
        layouts.push((picture, names, heights, pages));
    }
    let mut number = 0;
    for (i, (s, (picture, names, heights, pages))) in report.sheets.iter().zip(&layouts).enumerate() {
        for (k, &(from, to)) in pages.iter().enumerate() {
            number += 1;
            book.page(|p| {
                heading(p, &report, i)?;
                let top = if k == 0 {
                    facts(p, &report, s, unit)?;
                    let x = M + (wide - picture.size[0]) / 2.;
                    picture.print(p, x, PICTURE_TOP);
                    for (pl, &([u, v], room)) in job.sheets[s.sheets[0] - 1].iter().zip(&picture.parts) {
                        let Some(r) = s.parts.iter().find(|r| r.part == pl.part) else { continue };
                        let size = (room * 1.3).clamp(3.5, 12.);
                        p.tag(x + u, PICTURE_TOP + v + size * 0.35, size, INK, &r.no.to_string())?;
                    }
                    PICTURE_TOP + picture.size[1] + 14.
                } else {
                    TOP
                };
                table(p, s, &names[from..to], &heights[from..to], from, top)?;
                foot(p, date, number, report.pages)
            })?;
        }
    }
    Ok((report, book.finish()))
}

/// NP4: write the report to `out`, a .pdf file, whole or not at all.
pub fn save(out: &Path, job: &JobFile, unit: LenUnit, paper: Option<Paper>) -> Result<Report, String> {
    if !out.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        return Err("Save the nest report as a .pdf file.".into());
    }
    let clock = crate::shared::Clock::pc();
    let (report, bytes) = render(job, unit, paper.unwrap_or(paper_for(unit)), &clock.stamp(clock.now()))?;
    crate::shared::write_file(out, &bytes, None).map_err(|e| format!("Couldn't write {}: {e}. Close it if it is open in another program.", out.display()))?;
    Ok(report)
}

/// The PDF's file name and bytes for the order system (F42).
pub fn file(job: &JobFile, unit: LenUnit) -> Result<(String, Vec<u8>), String> {
    let clock = crate::shared::Clock::pc();
    let (_, bytes) = render(job, unit, paper_for(unit), &clock.stamp(clock.now()))?;
    Ok((format!("{}.pdf", super::safe_name(&job.name)), bytes))
}

/// Where a sheet's picture starts, under its facts.
const PICTURE_TOP: f32 = TOP + 82.;

fn heading(p: &mut Page<'_>, r: &Report, i: usize) -> Result<(), String> {
    let right = p.w - M;
    p.rect(M, 33., 4., 11., BLUE);
    p.label(M + 11., 43., 240., bold(10.5, BLUE), "NEST REPORT")?;
    p.label(right, 43., 240., bold(10.5, INK).right(), &format!("LAYOUT {} OF {}", i + 1, r.sheets.len()))?;
    p.block(M, 76., right - M, [bold(17., INK), bold(11., INK)], &r.job)?;
    p.rect(M, 86., right - M, 1., HAIR);
    Ok(())
}

fn facts(p: &mut Page<'_>, r: &Report, s: &Sheet, unit: LenUnit) -> Result<(), String> {
    let wide = p.w - 2. * M;
    let times = if s.count == 1 { "Once".into() } else { format!("{} times", s.count) };
    let mut x = M;
    for (share, key, value) in [
        (0.27, "SHEET SIZE", unit.size(s.w_mm, s.h_mm, 1)),
        (0.29, "MATERIAL", r.material.clone()),
        (0.27, "THICKNESS", unit.thickness(r.thickness_mm)),
        (0.17, "CUT", times),
    ] {
        let cell = wide * share;
        p.rect(x, TOP, cell - 2., 46., PALE);
        p.label(x + 9., TOP + 16., cell - 18., bold(8.5, DIM), key)?;
        p.block(x + 9., TOP + 38., cell - 18., [bold(12.5, INK), bold(9., INK)], &value)?;
        x += cell;
    }
    let mut which = sheet_names(&s.sheets);
    if !s.stock_ref.is_empty() {
        which += &format!("   ·   {} {}", if s.remnant { "Remnant" } else { "Stock sheet" }, s.stock_ref);
    }
    p.block(M, TOP + 68., wide, [text(10., DIM), text(8.5, DIM)], &which)
}

/// The two quantity columns' right edges, from the table's right edge.
const PER_SHEET: f32 = 88.;
const ALL: f32 = 9.;

fn name_width(wide: f32) -> f32 {
    wide - 44. - PER_SHEET - 80.
}

/// Rows `from`… of a sheet's parts, and the total under its last one.
fn table(p: &mut Page<'_>, s: &Sheet, names: &[Vec<String>], heights: &[f32], from: usize, top: f32) -> Result<(), String> {
    let (wide, right) = (p.w - 2. * M, p.w - M);
    p.rect(M, top, wide, HEAD, INK);
    let head = bold(8.5, WHITE);
    p.label(M + 30., top + 16., 26., head.right(), "NO.")?;
    p.label(M + 44., top + 16., 200., head, "PART NUMBER")?;
    p.label(right - PER_SHEET, top + 16., 76., head.right(), "PER SHEET")?;
    p.label(right - ALL, top + 16., 72., head.right(), "TOTAL")?;
    let mut y = top + HEAD;
    for (i, (lines, h)) in names.iter().zip(heights).enumerate() {
        let r = &s.parts[from + i];
        if (from + i) % 2 == 1 {
            p.rect(M, y, wide, *h, PALE);
        }
        p.label(M + 30., y + 12.5, 26., text(10., DIM).right(), &r.no.to_string())?;
        for (n, line) in lines.iter().enumerate() {
            p.label(M + 44., y + 12.5 + LINE * n as f32, name_width(wide) + 1., bold(10., INK), line)?;
        }
        p.label(right - PER_SHEET, y + 12.5, 70., text(10., INK).right(), &r.per_sheet.to_string())?;
        p.label(right - ALL, y + 12.5, 70., bold(10., INK).right(), &r.total.to_string())?;
        y += h;
        p.rect(M, y - 0.45, wide, 0.45, HAIR);
    }
    if from + names.len() == s.parts.len() {
        let sum = |f: fn(&Row) -> usize| s.parts.iter().map(f).sum::<usize>().to_string();
        p.label(M + 44., y + 12.5, 200., bold(10., DIM), "All parts")?;
        p.label(right - PER_SHEET, y + 12.5, 70., bold(10., DIM).right(), &sum(|r| r.per_sheet))?;
        p.label(right - ALL, y + 12.5, 70., bold(10., DIM).right(), &sum(|r| r.total))?;
    }
    Ok(())
}

fn foot(p: &mut Page<'_>, date: &str, number: usize, pages: usize) -> Result<(), String> {
    let (right, y) = (p.w - M, p.h - 30.);
    p.rect(M, y - 13., right - M, 1., HAIR);
    p.label(M, y, 200., text(9., DIM), date)?;
    p.label(right, y, 200., bold(9., DIM).right(), &format!("Page {number} of {pages}"))
}

/// The paper a report is printed on unless another is named: US Letter in a
/// shop that works in inches, else A4 (NP4).
pub fn paper_for(unit: LenUnit) -> Paper {
    match unit {
        LenUnit::Inch => Paper::Letter,
        LenUnit::Mm => Paper::A4,
    }
}

#[cfg(test)]
mod tests;
