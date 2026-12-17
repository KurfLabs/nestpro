//! TU615–622. Reopen a draft bar through the BPX reader. Link its
//! program rows by content and compare the result against the job.
use super::{Design, Review};
use crate::engine::{
    bars::{Mitres, mitres},
    bpf,
    tubebench::endcheck,
    tubebpx,
};
use serde::Serialize;

mod draft;
#[cfg(test)]
mod tests;
type Result<T> = std::result::Result<T, String>;
const MM: f64 = 0.001;
const LIMITS: &[&str] = &[
    "Offline layout in memory. Local program references are verified only against the current study.",
    "One bar in feed order. Only checked mitre pairs may overlap. Turned pieces use separate programs. No extra rotation, reversal, front margin or kerf allowance.",
    "Front trim and tail use the job reserves. No choice of machine grip or stock orientation is inferred.",
    "Bevel reservations use the estimated reach through the section. Their placement in a production layout is unconfirmed.",
    "End pairs compare sampled profiles only. Only the placed gain is used. Suggested rotations are estimates.",
    "Checks sampled cutting contacts on both walls. Approach, transfers, jaws, removal and process clearance remain unverified.",
    "Confirm weld position, handling, stock origin and controller acceptance separately.",
];

#[derive(Debug, Default, Serialize)]
pub struct Check {
    pub status: &'static str,
    pub stage: &'static str,
    pub error: Option<String>,
    pub layout_bytes: usize,
    pub layout_sha256: String,
    pub linked_programs: usize,
    pub counters: usize,
    pub shared_starts: usize,
    pub trim_starts: usize,
    pub gap_mm: f64,
    pub gain_mm: f64,
    pub leftover_mm: f64,
    pub bevel_allowance_mm: f64,
    pub max_position_error_mm: f64,
    pub contacts: usize,
    pub rows: Vec<Row>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub end_pairs: Vec<EndPair>,
    pub limits: &'static [&'static str],
}

/// TU852. Separate the saving applied to the bar from the estimates
/// obtained by comparing two prepared end records.
#[derive(Debug, Serialize)]
pub struct EndPair {
    pub first_placement: usize,
    pub programs: [usize; 2],
    pub occurrences: usize,
    pub placed_gain_mm: f64,
    pub estimate: Option<endcheck::Fit>,
}

#[derive(Debug, Serialize)]
pub struct Row {
    pub placement: usize,
    pub part: usize,
    pub reversed: bool,
    pub program: usize,
    pub start_source: &'static str,
    pub front_mm: [f64; 2],
    pub reserved_mm: [f64; 2],
    pub bevel_allowance_mm: [f64; 2],
    pub tail_offset_mm: f64,
    pub gap_mm: f64,
    pub gain_mm: f64,
    pub outside_mm: [f64; 2],
    pub inside_mm: [f64; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tilted_wall_mm: Option<[f64; 2]>,
    pub position_error_mm: f64,
    pub start_cut: Option<usize>,
    pub separation_cut: usize,
}

fn link(i: usize, p: &Design) -> Result<String> {
    let c = p.package_check.as_ref().ok_or("Check every part package before checking its layout.")?;
    if c.status != "match" || c.draft_sha256.len() != 64 || !c.draft_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("Program {i}. {}", c.message()));
    }
    Ok(format!("P{i}-{}.bpf", c.draft_sha256))
}
fn distance(a: f64, b: f64) -> Result<f64> {
    let v = (a - b).abs();
    if !v.is_finite() {
        return Err("A bar coordinate is missing or invalid.".into());
    }
    Ok(v)
}
fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= MM
}

impl Design {
    fn reserved_length(&self) -> f64 {
        self.length + self.bevel_allowance_mm[0] + self.bevel_allowance_mm[1]
    }
}

impl Check {
    pub fn message(&self) -> String {
        if let Some(e) = &self.error {
            return format!("Bar check at {}. {e}", self.stage);
        }
        format!(
            "Bar read-back agrees on {} placement{}, {} program link{} and {} shared start{}.",
            self.rows.len(),
            if self.rows.len() == 1 { "" } else { "s" },
            self.linked_programs,
            if self.linked_programs == 1 { "" } else { "s" },
            self.shared_starts,
            if self.shared_starts == 1 { "" } else { "s" }
        )
    }
    pub(super) fn run(s: &Review) -> Self {
        let mut report = Self { stage: "part packages", status: "unverified", limits: LIMITS, ..Default::default() };
        let result = draft::build(s).and_then(|xml| report.restore(s, &xml));
        match result {
            Ok(()) => {
                report.status = "match";
                report.stage = "complete";
                report.compare_ends(s);
            }
            Err(e) => report.error = Some(e),
        }
        report
    }
    fn compare_ends(&mut self, s: &Review) {
        let mut index = std::collections::BTreeMap::new();
        for pair in self.rows.windows(2) {
            let programs = [pair[0].program, pair[1].program];
            let [a, b] = programs.map(|n| &s.programs[n - 1].end_check);
            if a.separation.end_type != 2 || b.start.end_type != 2 {
                continue;
            }
            let i: usize = *index.entry(programs).or_insert_with(|| {
                let i = self.end_pairs.len();
                self.end_pairs.push(EndPair {
                    first_placement: pair[0].placement,
                    programs,
                    occurrences: 0,
                    placed_gain_mm: pair[1].gain_mm,
                    estimate: b.fit_after(a, &s.section, s.weld_position.is_some()),
                });
                i
            });
            self.end_pairs[i].occurrences += 1;
        }
    }
    fn restore(&mut self, s: &Review, xml: &str) -> Result<()> {
        self.stage = "layout records";
        self.layout_sha256 = bpf::digest(xml.as_bytes());
        self.layout_bytes = xml.len();
        let back = tubebpx::Review::parse("Internal bar".into(), xml)?;
        back.accounting.require()?;
        self.counters = back.accounting.counters_checked;
        let (stock, pattern) = match (back.sections.as_slice(), back.patterns.as_slice()) {
            ([stock], [pattern]) if back.bars == 1 && back.pieces == s.placements.len() as u64 => (stock, pattern),
            _ => return Err("The restored layout needs exactly one bar and every original placement.".into()),
        };
        self.stage = "stock";
        let config = s.settings.as_ref().ok_or("No bar settings.")?;
        let length = s.stock_length.ok_or("Missing bar length.")?;
        let section = &s.section;
        let code = super::drawing_section(section)? as u64;
        let rad = if code == 1 { 0. } else { section.corner_radius() };
        if stock.code != code
            || !same(stock.width, section.width)
            || !same(stock.height, section.height)
            || !same(stock.wall, section.wall)
            || stock.second_wall != 0.
            || !same(stock.radius, rad)
            || stock.material != s.grade
            || stock.allow_rotation
            || stock.allow_reversal
            || stock.allow_common != (config.common || config.mitres == Mitres::Share)
            || stock.align_weld.is_some()
            || !same(stock.gap, config.gap)
            || stock.kerf != 0.
            || !same(stock.primary_grip, config.tail)
            || !same(stock.secondary_grip, config.tail)
            || stock.stock.len() != 1
            || stock.stock[0].available != 1
            || !same(pattern.length, length)
            || !same(pattern.trim, config.trim)
            || !same(pattern.tail, config.tail)
            || pattern.front_margin != 0.
            || !same(pattern.gain, s.placements.iter().map(|q| q.gain).sum())
            || !same(pattern.leftover, s.leftover.ok_or("No free length.")?)
        {
            return Err("The restored stock, grade, allowances or free length differs from the selected bar.".into());
        }
        self.leftover_mm = pattern.leftover;
        self.gap_mm = pattern.gap;
        self.gain_mm = pattern.gain;
        self.stage = "part links";
        if stock.parts.len() != s.programs.len() {
            return Err("The list of part programs changed.".into());
        }
        for (i, (file, p)) in stock.parts.iter().zip(&s.programs).enumerate() {
            if file.name != link(i + 1, p)?
                || !same(file.length, p.reserved_length())
                || p.bevel_allowance_mm.iter().any(|v| !v.is_finite() || *v < 0.)
                || file.ordered != p.copies as u64
                || file.placed != file.ordered
                || file.instances.len() != 1
                || !p.end_check.complete()
                || !same(p.end_check.drawing_mm, p.length)
            {
                return Err(format!("Check the package reference, end record and quantity for program {}.", i + 1));
            }
            self.linked_programs += 1;
        }
        self.stage = "placements";
        let mut prev_end = config.trim;
        let mut square_end = false;
        let mut preceding = None;
        for (i, (q, row)) in s.placements.iter().zip(&pattern.pieces).enumerate() {
            let k = i + 1;
            // TU776. The prepared drawing already includes the physical
            // turn. A second reversal in the bar record is an error.
            if row.part != q.program || row.instance != 1 || row.rotation != 0. || row.reversed {
                return Err(format!("Placement {k} changed its program or orientation."));
            }
            let p = &s.programs[row.part - 1];
            if p.part != q.part
                || p.shared_start != q.shared
                || p.reversed != q.reversed
                || (q.reversed && !config.reverse)
            {
                return Err(format!("Placement {k} has a different design or start treatment."));
            }
            let ends = &p.end_check;
            let cut = ends
                .separation
                .cut
                .filter(|cut| *cut == p.cuts.len() && *cut > 0)
                .ok_or_else(|| format!("Placement {k} is missing its final separation."))?;
            // TU648. Inspect the signed ends of the two designs again.
            // A recorded gain alone can never supply a start.
            let joint = mitres::joint(section, preceding, p.planes[0], config).unwrap_or_default();
            if q.gain != joint.gain
                || (row.gain - joint.gain).abs() > 0.00000051
                || q.gain > 0. && q.shared != joint.shared
            {
                return Err(format!("Check the matched end positions and saving at placement {k}."));
            }
            let expected_gap = if i == 0 || q.shared { 0. } else { config.gap };
            // TU834. Check the job's nominal coordinates against the
            // material allocated in the bar, then use the drawing
            // separation as the origin for the two restored surfaces.
            let [front, back] = p.bevel_allowance_mm;
            let start = row.start + front;
            let end = row.end - back;
            let error = distance(q.start, start)?
                .max(distance(q.end, end)?)
                .max(distance(length - q.end - back, row.offset)?)
                .max(distance(q.start - front - prev_end + joint.gain, expected_gap)?)
                .max(distance(row.gap, expected_gap)?)
                .max(distance(q.end - q.start, p.length)?);
            self.max_position_error_mm = self.max_position_error_mm.max(error);
            if error > MM || row.start < config.trim - MM || row.end > length - config.tail + MM {
                return Err(format!("Placement {k} differs by {error:.6} mm or enters a stock reserve."));
            }
            let supplied = ends.start.end_type == 3 && ends.start.cut.is_none();
            let start_source = if q.shared {
                let compatible = if joint.gain > 0. { joint.shared } else { config.common && square_end };
                if i == 0 || !compatible || p.stock_trim_start || !supplied || row.gap != 0. {
                    return Err(format!("Placement {k} needs a compatible preceding separation at the same station."));
                }
                self.shared_starts += 1;
                "previous separation"
            } else if p.stock_trim_start {
                if i != 0 || !supplied || config.trim <= 0. || section.shape.is_open() || row.gap != 0. {
                    return Err(format!(
                        "Only the first closed piece can begin at an available stock trim. Check placement {k}."
                    ));
                }
                self.trim_starts += 1;
                "stock trim"
            } else {
                if supplied
                    || ends.start.cut != Some(1)
                    || (i > 0 && square_end && ends.start.end_type == 1 && row.gap == 0.)
                {
                    return Err(format!("Check the missing or repeated start cut at placement {k}."));
                }
                "own cut"
            };
            let c = p
                .package_check
                .as_ref()
                .and_then(|v| v.contacts.as_ref())
                .ok_or("Missing contact limits from the restored package.")?;
            // TU620. Local X starts at the separation. The two bar
            // stations are measured in the opposite direction.
            let along = |[lo, hi]: [f64; 2]| [end - hi, end - lo];
            let outside = along(c.outside_x_mm);
            let inside = along(c.inside_x_mm);
            let tilted_wall = c.tilted_wall_x_mm.map(along);
            if c.unresolved_tilted_contacts > 0 {
                return Err(format!(
                    "Check the tilted wall at placement {k}. A contact could not be traced to the inside."
                ));
            }
            for [lo, hi] in [outside, inside].into_iter().chain(tilted_wall) {
                if !lo.is_finite() || !hi.is_finite() || lo > hi || lo < row.start - MM || hi > row.end + MM {
                    return Err(format!("Restored surface contacts extend beyond placement {k}. Check both walls."));
                }
            }
            self.contacts += c.outer_contacts + c.inner_contacts;
            self.bevel_allowance_mm += front + back;
            self.rows.push(Row {
                placement: k,
                part: q.part,
                reversed: q.reversed,
                program: q.program,
                start_source,
                front_mm: [start, end],
                reserved_mm: [row.start, row.end],
                bevel_allowance_mm: [front, back],
                tilted_wall_mm: tilted_wall,
                tail_offset_mm: row.offset + back,
                gap_mm: row.gap,
                gain_mm: row.gain,
                outside_mm: outside,
                inside_mm: inside,
                position_error_mm: error,
                start_cut: ends.start.cut,
                separation_cut: cut,
            });
            preceding = p.planes[1];
            prev_end = q.end + back;
            square_end = ends.separation.end_type == 1;
        }
        Ok(())
    }
}
