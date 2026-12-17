//! TL185–186, TU47. Inspect a saved bar nest without following its paths,
//! modifying stock, or claiming process or collision checks.
use super::tubecam::{Node, parse_xml};
use serde::Serialize;

mod counts;
pub use counts::Accounting;
use std::{fs::File, io::Read, path::Path};

#[cfg(test)]
pub(crate) mod tests;

pub const WARNING: &str =
    "Saved layout only. Part programs, physical clearance and machine settings are unverified. No inventory changes.";
pub(in crate::engine) const LIMIT: u64 = 16 * 1024 * 1024;
const TOL: f64 = 0.001;

#[derive(Serialize, Debug)]
pub struct Review {
    pub format: &'static str,
    pub source: String,
    pub version: String,
    pub accounting: Accounting,
    pub job_repeat: u64,
    pub sections: Vec<Section>,
    pub patterns: Vec<Pattern>,
    pub bars: u64,
    pub pieces: u64,
    pub stock_length: f64,
    pub leftover: f64,
    pub warning: &'static str,
}

#[derive(Serialize, Debug)]
pub struct Section {
    pub code: u64,
    pub width: f64,
    pub height: f64,
    pub wall: f64,
    pub second_wall: f64,
    pub radius: f64,
    pub material: String,
    pub parts: Vec<Part>,
    pub stock: Vec<Stock>,
    pub allow_common: bool,
    pub allow_rotation: bool,
    pub allow_reversal: bool,
    /// TL323. Absence is distinct from a saved zero.
    pub align_weld: Option<bool>,
    pub gap: f64,
    pub kerf: f64,
    pub primary_grip: f64,
    pub secondary_grip: f64,
}

#[derive(Serialize, Debug)]
pub struct Part {
    pub name: String,
    pub length: f64,
    pub ordered: u64,
    pub placed: u64,
    pub instances: Vec<Quantity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded_time: Option<i64>,
}

#[derive(Serialize, Debug, Default)]
pub struct Quantity {
    pub ordered: u64,
    pub placed: u64,
}

#[derive(Serialize, Debug)]
pub struct Stock {
    pub length: f64,
    pub available: u64,
    pub used: u64,
}

#[derive(Serialize, Debug)]
pub struct Pattern {
    pub section: usize,
    pub pattern: usize,
    pub stock: usize,
    pub repeat: u64,
    pub length: f64,
    pub trim: f64,
    pub front_margin: f64,
    pub tail: f64,
    pub gap: f64,
    pub gain: f64,
    pub leftover: f64,
    pub pieces: Vec<Piece>,
    pub distinct_parts: usize,
    pub distinct_checked: bool,
    pub counters_checked: usize,
}

#[derive(Serialize, Debug)]
pub struct Piece {
    pub part: usize,
    pub instance: usize,
    pub length: f64,
    /// Drawing distances from the stock front in feed order.
    pub start: f64,
    pub end: f64,
    /// Position from the other end in the saved bar coordinates.
    pub offset: f64,
    pub gap: f64,
    pub gain: f64,
    pub rotation: f64,
    pub reversed: bool,
    pub remaining_placements: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_remaining: Option<i64>,
    pub counter_checked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded_time: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trim_position_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scrap_mode: Option<i64>,
}

fn element<'a>(n: &'a Node, key: &str) -> Result<&'a Node, String> {
    let mut found = n.kids.iter().filter(|c| c.tag == key);
    let x = found.next().ok_or_else(|| format!("{} is missing {key}.", n.tag))?;
    if found.next().is_some() {
        return Err(format!("{} has duplicate {key} values.", n.tag));
    }
    Ok(x)
}

fn list<'a>(node: &'a Node, wrapper: &str, tag: &str) -> Result<&'a [Node], String> {
    let xs = element(node, wrapper)?;
    let count = xs.attr("count").and_then(|s| s.parse::<usize>().ok());
    if xs.kids.is_empty() || count != Some(xs.kids.len()) {
        return Err(format!("Check {wrapper}. The count must match a nonempty list."));
    }
    for (i, x) in xs.kids.iter().enumerate() {
        if x.tag != tag || x.attr("index").and_then(|v| v.parse::<usize>().ok()) != Some(i + 1) {
            return Err(format!("Expected {tag} number {} in {wrapper}.", i + 1));
        }
    }
    Ok(&xs.kids)
}

fn number(node: &Node, k: &str) -> Result<f64, String> {
    element(node, k)?
        .text
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && v.abs() <= 1.0e9)
        .ok_or_else(|| format!("Invalid {k} in {}.", node.tag))
}
fn length(node: &Node, k: &str) -> Result<f64, String> {
    number(node, k).and_then(|v| if v >= 0.0 { Ok(v) } else { Err(format!("{k} cannot be negative.")) })
}
fn positive(node: &Node, k: &str) -> Result<f64, String> {
    length(node, k).and_then(|v| if v > 0.0 { Ok(v) } else { Err(format!("{k} must be positive.")) })
}
fn count(node: &Node, k: &str) -> Result<u64, String> {
    element(node, k)?
        .text
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|v| (1..=1_000_000_000).contains(v))
        .ok_or_else(|| format!("{k} must be a positive count."))
}
fn index(node: &Node, k: &str, n: usize) -> Result<usize, String> {
    let i = count(node, k)? as usize;
    if i > n {
        return Err(format!("{k} {i} has no corresponding row."));
    }
    Ok(i)
}
fn flag(node: &Node, k: &str) -> Result<bool, String> {
    match element(node, k)?.text.trim() {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(format!("Expected 0 or 1 for {k}.")),
    }
}
fn close(k: &str, expected: f64, saved: f64) -> Result<(), String> {
    if (expected - saved).abs() <= TOL {
        Ok(())
    } else {
        Err(format!("{k} is {saved:.6} mm. The layout gives {expected:.6} mm."))
    }
}
fn add(total: &mut u64, n: u64) -> Result<(), String> {
    *total = total.checked_add(n).ok_or("The order quantity is too large.")?;
    Ok(())
}
fn extra(node: &Node) -> Result<(), String> {
    if node.child("Extra").is_some() && number(node, "Extra")? != 0.0 {
        return Err("Orders with extra pieces need a separate quantity check (FEATURES TUB-43).".into());
    }
    Ok(())
}

impl Section {
    fn read(s: &Node) -> Result<Self, String> {
        let mut stock = vec![];
        for bar in list(s, "Tubes", "Tube")? {
            stock.push(Stock { length: positive(bar, "Length")?, available: count(bar, "Count")?, used: 0 });
        }
        let mut parts = vec![];
        for p in list(s, "Parts", "Part")? {
            extra(p)?;
            let name = element(p, "Name")?.text.trim().rsplit(['\\', '/']).next().unwrap_or("").to_owned();
            let mut instances = vec![];
            let mut requested = 0u64;
            for i in list(p, "Instances", "Instance")? {
                extra(i)?;
                let ordered = count(i, "Count")?;
                add(&mut requested, ordered)?;
                instances.push(Quantity { ordered, placed: 0 });
            }
            let ordered = count(p, "Count")?;
            if ordered != requested {
                return Err(format!(
                    "Part {} requests {ordered} pieces but its instances total {requested}.",
                    parts.len() + 1
                ));
            }
            parts.push(Part {
                name,
                ordered,
                length: positive(p, "Length")?,
                placed: 0,
                recorded_time: counts::integer(p, "Time")?,
                instances,
            });
        }
        let options = element(s, "Options")?;
        Ok(Self {
            code: count(s, "SecType")?,
            width: positive(s, "DimX")?,
            height: positive(s, "DimY")?,
            wall: positive(s, "Thick")?,
            second_wall: length(s, "Thick2")?,
            radius: length(s, "Radius")?,
            material: element(s, "Material")?.text.trim().to_owned(),
            parts,
            stock,
            allow_common: flag(options, "AllowCommonCut")?,
            allow_rotation: flag(options, "AllowRotation")?,
            allow_reversal: flag(options, "AllowInversion")?,
            align_weld: options.child("AlignWeld").map(|_| flag(options, "AlignWeld")).transpose()?,
            gap: length(options, "PartGap")?,
            kerf: length(options, "Kerf")?,
            primary_grip: length(options, "GripMargin")?,
            secondary_grip: length(options, "GripMargin_2")?,
        })
    }

    fn pattern(&mut self, node: &Node, section: usize, pattern: usize) -> Result<Pattern, String> {
        let stock = index(node, "TubeIndex", self.stock.len())?;
        let repeat = count(node, "Repeat")?;
        let bar = &mut self.stock[stock - 1];
        let total = positive(node, "TotLength")?;
        close("Stock length", bar.length, total)?;
        add(&mut bar.used, repeat)?;
        if bar.used > bar.available {
            return Err(format!("Stock row {stock} uses {} bars but lists {}.", bar.used, bar.available));
        }
        let trim = length(node, "FirstTrim")?;
        let front_margin = length(node, "PinceMargin")?;
        let tail = length(node, "Margin")?;
        let mut cursor = total - trim - front_margin;
        let mut pieces = Vec::new();
        let mut gap = 0.0;
        let mut gain = 0.0;
        for item in list(node, "NestedParts", "NestedPart")? {
            let i = pieces.len() + 1;
            extra(item)?;
            if flag(item, "Misplaced")? || flag(item, "Prototype")? {
                return Err(format!(
                    "Placement {i} is flagged as misplaced or a prototype. Review this layout before use."
                ));
            }
            let part = index(item, "PartIndex", self.parts.len())?;
            let p = &mut self.parts[part - 1];
            let instance = index(item, "PartInstance", p.instances.len())?;
            add(&mut p.placed, repeat)?;
            add(&mut p.instances[instance - 1].placed, repeat)?;
            let l = positive(item, "Length")?;
            close(&format!("Placement {i} length"), p.length, l)?;
            let g = length(item, "Gap")?;
            let saving = length(item, "Gain")?;
            let rotation = number(item, "Rot")?;
            let reversed = flag(item, "Reverse")?;
            if (rotation != 0.0 && !self.allow_rotation) || (reversed && !self.allow_reversal) {
                return Err(format!("Placement {i} is turned or reversed against the section settings."));
            }
            let offset = length(item, "Offset")?;
            // TL186. A shaped end can overlap the previous part in X.
            // Subtract the saved gain, never infer a shared cut from it.
            let advance = l + g - saving;
            if advance <= 0.0 || (i == 1 && saving > g + TOL) || cursor - advance < tail - TOL {
                return Err(format!("Placement {i} leaves the usable part of the bar."));
            }
            cursor -= advance;
            close(&format!("Placement {i} offset"), cursor, offset)?;
            let end = total - offset;
            let start = end - l;
            if start < trim + front_margin - TOL {
                return Err(format!("Placement {i} runs into the front allowance."));
            }
            pieces.push(Piece {
                part,
                instance,
                length: l,
                start,
                end,
                offset,
                gap: g,
                gain: saving,
                rotation,
                reversed,
                saved_remaining: counts::integer(item, "Left")?,
                remaining_placements: 0,
                counter_checked: false,
                recorded_time: counts::integer(item, "Time")?,
                trim_position_mm: item.child("TrimPos").map(|_| number(item, "TrimPos")).transpose()?,
                scrap_mode: counts::integer(item, "ScrapMode")?,
            });
            gap += g;
            gain += saving;
        }
        close("Gap total", gap, length(node, "TotGap")?)?;
        close("Gain total", gain, length(node, "TotGain")?)?;
        let leftover = length(node, "CurrLength")?;
        close("Free length", cursor - tail, leftover)?;
        let distinct_parts = pieces.iter().map(|p| p.part).collect::<std::collections::BTreeSet<_>>().len();
        let saved = counts::integer(node, "DiffPartNum")?;
        if saved.is_some_and(|n| n != distinct_parts as i64) {
            return Err(format!("Check DiffPartNum. The layout contains {distinct_parts} different parts."));
        }
        if counts::integer(node, "ProtoNum")?.is_some_and(|n| n != 0) {
            return Err("Review the prototype quantity separately. This layout lists no prototype placements.".into());
        }
        Ok(Pattern {
            distinct_parts,
            distinct_checked: saved.is_some(),
            counters_checked: 0,
            section,
            pattern,
            stock,
            repeat,
            length: total,
            trim,
            front_margin,
            tail,
            gap,
            gain,
            leftover,
            pieces,
        })
    }
}

impl Review {
    pub fn read(path: &Path) -> Result<Self, String> {
        if !path.extension().is_some_and(|v| v.eq_ignore_ascii_case("bpx")) {
            return Err("Select a saved .bpx bar nest with a complete result.".into());
        }
        let mut text = String::new();
        File::open(path)
            .and_then(|f| f.take(LIMIT + 1).read_to_string(&mut text))
            .map_err(|e| format!("Cannot read the BPX as UTF-8. {e}"))?;
        if text.len() as u64 > LIMIT {
            return Err("The BPX exceeds 16 MiB. Review a smaller order.".into());
        }
        let source = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        Self::parse(source, &text)
    }

    pub(in crate::engine) fn parse(source: String, text: &str) -> Result<Self, String> {
        let root = parse_xml(text.trim_start_matches('\u{feff}'))?;
        if root.tag != "Nesting" || !flag(&root, "UseResult")? {
            return Err("Choose a BPX bar nest that uses its saved result.".into());
        }
        let version = element(&root, "Version")?.text.split_whitespace().next().unwrap_or("");
        if version != "4.5.13" {
            return Err("This review supports BPX nesting version 4.5.13. Check the file version.".into());
        }
        let job_repeat = count(&root, "JobRepeat")?;
        let mut review = Self {
            format: "nestpro-bar-check-v1",
            source,
            version: version.into(),
            accounting: Accounting::for_order(&root)?,
            job_repeat,
            sections: vec![],
            patterns: vec![],
            bars: 0,
            pieces: 0,
            stock_length: 0.0,
            leftover: 0.0,
            warning: WARNING,
        };
        for (i, node) in list(&root, "Sections", "Section")?.iter().enumerate() {
            let section = i + 1;
            let mut s = Section::read(node).map_err(|e| format!("Section {section}. {e}"))?;
            let result = element(node, "Result")?;
            if number(result, "CompletePerc")? != 100.0 {
                return Err(format!("Section {section} is incomplete. Finish nesting the order first."));
            }
            let first = review.patterns.len();
            for (j, b) in list(result, "NestedTubes", "NestedTube")?.iter().enumerate() {
                let pattern =
                    s.pattern(b, section, j + 1).map_err(|e| format!("Section {section}, layout {}. {e}", j + 1))?;
                let repeat = pattern.repeat.checked_mul(job_repeat).ok_or("Too many bar repeats.")?;
                add(&mut review.bars, repeat)?;
                add(&mut review.pieces, repeat.checked_mul(pattern.pieces.len() as u64).ok_or("Too many pieces.")?)?;
                review.stock_length += pattern.length * repeat as f64;
                review.leftover += pattern.leftover * repeat as f64;
                review.patterns.push(pattern);
            }
            for (j, p) in s.parts.iter().enumerate() {
                if p.placed != p.ordered || p.instances.iter().any(|q| q.ordered != q.placed) {
                    return Err(format!(
                        "Section {section}, part {}. Check the order and instance counts. {} requested and {} placed.",
                        j + 1,
                        p.ordered,
                        p.placed
                    ));
                }
            }
            review.accounting.section(&s, &mut review.patterns[first..])?;
            review.sections.push(s);
        }
        Ok(review)
    }

    pub fn summary(&self) -> String {
        let count = |n: u64, item: &str| format!("{n} {item}{}", if n == 1 { "" } else { "s" });
        format!(
            "{} checked. {}, {} and {:.3} mm free after tail reserves. {} {WARNING}",
            count(self.patterns.len() as u64, "layout"),
            count(self.bars, "bar"),
            count(self.pieces, "piece"),
            self.leftover,
            self.accounting.summary()
        )
    }
}
