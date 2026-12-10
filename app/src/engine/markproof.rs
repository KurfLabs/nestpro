//! The mark check (AG15): a sheet's written program read back, on its own,
//! to prove what the beam cuts and what it only marks. The program's text is
//! all it reads of the program: where the beam is on, and whether a stretch
//! is a cut or a mark, come from its own words, never from the plan that
//! wrote it. That is laid over what the job says of every line of every part
//! on the sheet: a line set to mark, a marking text, a bend line or a line
//! that is never cut must not have a cut running along it, and a mark must
//! be made as a mark.

use crate::blm::BlmSet;
use crate::dxf::ContourState;
use crate::nest::{Part, Placed, SheetSpec, P};
use std::collections::HashMap;

/// One stretch the beam is on, on the sheet (mm).
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub mark: bool,
    pub pts: Vec<P>,
    /// Where the beam runs against the written path: 0 on it, 1 half a
    /// kerf to its left (the control's G41), -1 to its right (G42).
    pub side: i8,
}

/// How far past the beam's edge a line still counts as under the beam (mm):
/// the rounding of written numbers and an arc fit. The beam's edge is half a
/// kerf from where it runs (AG15): a mark 0.2 mm inside a cut edge stands,
/// one drawn on the edge is burnt.
pub const TOL: f64 = 0.1;
/// A written move runs along a line when it is this near parallel to it
/// (the cosine of 30°): a lead-in crossing a mark is not the mark being cut.
const ALONG: f64 = 0.866;
/// A line is sampled this often along its length (mm).
const STEP: f64 = 0.25;

fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The word's number when `w` is the letter `k` and a number ("X12.5").
fn word(w: &str, k: char) -> Option<f64> {
    w.strip_prefix(k)?.parse().ok()
}

/// A line of G-code without its comments.
fn bare(line: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for ch in line.chars() {
        match ch {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

/// The points along an arc from `from` to `to` about `c`, without its start.
fn arc(from: P, to: P, c: P, ccw: bool) -> Vec<P> {
    let r = dist(from, c);
    let a0 = (from[1] - c[1]).atan2(from[0] - c[0]);
    let mut a1 = (to[1] - c[1]).atan2(to[0] - c[0]);
    let tau = std::f64::consts::TAU;
    if ccw && a1 <= a0 {
        a1 += tau;
    }
    if !ccw && a1 >= a0 {
        a1 -= tau;
    }
    let n = (((a1 - a0).abs() * r.max(0.1) / STEP).ceil() as usize).clamp(2, 4000);
    let mut v: Vec<P> = (1..n).map(|k| a0 + (a1 - a0) * k as f64 / n as f64).map(|a| [c[0] + r * a.cos(), c[1] + r * a.sin()]).collect();
    v.push(to);
    v
}

/// Where the beam is on in a plain G-code program (the built-in form: `M07`
/// pierces and cuts until `M08`, `M10` marks until `M11`), in mm on the
/// sheet. `units` and the signs are the machine's output settings.
pub fn gcode_runs(text: &str, units: f64, sign: P) -> Result<Vec<Run>, String> {
    let mut runs: Vec<Run> = vec![];
    let mut pos: P = [0.0, 0.0];
    // None: beam off. Some(mark).
    let mut on: Option<bool> = None;
    let mut comp: i8 = 0;
    let scale = if units > 0.0 { units } else { 1.0 };
    for raw in text.lines() {
        let l = bare(raw);
        let words: Vec<&str> = l.split_whitespace().collect();
        let has = |w: &str| words.iter().any(|x| x.eq_ignore_ascii_case(w));
        let (mut to, mut moved) = (pos, false);
        let (mut i, mut j) = (0.0, 0.0);
        for w in &words {
            if let Some(v) = word(w, 'X') {
                (to[0], moved) = (v * scale * sign[0], true);
            } else if let Some(v) = word(w, 'Y') {
                (to[1], moved) = (v * scale * sign[1], true);
            } else if let Some(v) = word(w, 'I') {
                i = v * scale * sign[0];
            } else if let Some(v) = word(w, 'J') {
                j = v * scale * sign[1];
            }
        }
        let turn = if has("G2") || has("G02") {
            Some(false)
        } else if has("G3") || has("G03") {
            Some(true)
        } else {
            None
        };
        if has("G91") {
            return Err("the program moves in steps (G91), which the mark check can't read".into());
        }
        // The beam comes on where the head stands.
        let starts = if has("M07") || has("M7") {
            Some(false)
        } else if has("M10") {
            Some(true)
        } else {
            None
        };
        // The control's kerf: a mirrored axis swaps its sides.
        let flip = if sign[0] * sign[1] < 0.0 { -1 } else { 1 };
        let now = if has("G41") {
            flip
        } else if has("G42") {
            -flip
        } else if has("G40") {
            0
        } else {
            comp
        };
        if now != comp {
            comp = now;
            if let (Some(mark), Some(run)) = (on, runs.last_mut()) {
                if run.pts.len() < 2 {
                    run.side = comp;
                } else {
                    runs.push(Run { mark, pts: vec![pos], side: comp });
                }
            }
        }
        if let Some(mark) = starts {
            on = Some(mark);
            runs.push(Run { mark, pts: vec![pos], side: comp });
        }
        if moved {
            let rapid = has("G0") || has("G00");
            if let (Some(_), false, Some(run)) = (on, rapid, runs.last_mut()) {
                match turn {
                    // A mirrored axis turns an arc the other way.
                    Some(ccw) => run.pts.extend(arc(pos, to, [pos[0] + i, pos[1] + j], ccw == (sign[0] * sign[1] > 0.0))),
                    None => run.pts.push(to),
                }
            } else if on.is_some() && rapid {
                return Err(format!("the program moves fast with the beam on (\"{}\")", raw.trim()));
            }
            pos = to;
        }
        if has("M08") || has("M8") || has("M11") || has("M30") || has("M02") || has("M2") {
            on = None;
        }
    }
    runs.retain(|r| r.pts.len() >= 2);
    if runs.is_empty() {
        return Err("no cut or mark was found in it (no M07 or M10): this machine's program isn't in a form the mark check reads".into());
    }
    Ok(runs)
}

fn args(line: &str, head: &str) -> Option<Vec<f64>> {
    let a = line.strip_prefix(head)?.split(')').next()?;
    a.split(',').map(|v| v.trim().parse::<f64>().ok()).collect()
}

/// The beam-on stretches of one LC5 subprogram, in its own coordinates. A
/// stretch starts at each `NEXT_L`; its quality word says mark (9) or cut.
fn lc5_sub(text: &str) -> Result<Vec<Run>, String> {
    let mut out: Vec<Run> = vec![];
    let mut pos: Option<P> = None;
    let mut comp: i8 = 0;
    for raw in text.lines() {
        let l = raw.trim();
        let has = |w: &str| l.split_whitespace().any(|x| x.eq_ignore_ascii_case(w));
        let now = if has("G41") {
            1
        } else if has("G42") {
            -1
        } else if has("G40") {
            0
        } else {
            comp
        };
        if now != comp {
            comp = now;
            if let (Some(p), Some(run)) = (pos, out.last_mut()) {
                if run.pts.len() < 2 {
                    run.side = comp;
                } else {
                    let mark = run.mark;
                    out.push(Run { mark, pts: vec![p], side: comp });
                }
            }
        }
        if l.starts_with("NEXT_L(") {
            let v = args(l, "NEXT_L(").filter(|v| v.len() >= 5).ok_or_else(|| format!("can't read \"{l}\""))?;
            pos = Some([v[0], v[1]]);
            out.push(Run { mark: v[4] as usize == crate::blm::QUALITY_MARK, pts: vec![[v[0], v[1]]], side: comp });
        } else if l.starts_with("LASTLINE(") {
            let v = args(l, "LASTLINE(").filter(|v| v.len() == 10).ok_or_else(|| format!("can't read \"{l}\""))?;
            let (Some(_), Some(run)) = (pos, out.last_mut()) else { return Err(format!("\"{l}\" before any pierce")) };
            let (from, to) = ([v[4], v[5]], [v[6], v[7]]);
            if v[3] == 2.0 || v[3] == 3.0 {
                run.pts.extend(arc(from, to, [from[0] + v[8], from[1] + v[9]], v[3] == 3.0));
            } else {
                run.pts.push(to);
            }
            pos = Some(to);
        } else if l.starts_with("G01") || l.starts_with("G02") || l.starts_with("G03") {
            let (Some(from), Some(run)) = (pos, out.last_mut()) else { return Err(format!("\"{l}\" before any pierce")) };
            let mut to = from;
            let (mut i, mut j) = (0.0, 0.0);
            for w in l.split_whitespace().skip(1) {
                if let Some(v) = word(w, 'X') {
                    to[0] = v;
                } else if let Some(v) = word(w, 'Y') {
                    to[1] = v;
                } else if let Some(v) = word(w, 'I') {
                    i = v;
                } else if let Some(v) = word(w, 'J') {
                    j = v;
                }
            }
            if l.starts_with("G01") {
                run.pts.push(to);
            } else {
                run.pts.extend(arc(from, to, [from[0] + i, from[1] + j], l.starts_with("G03")));
            }
            pos = Some(to);
        }
    }
    out.retain(|r| r.pts.len() >= 2);
    Ok(out)
}

/// Where the beam is on in an LC5 set, on the sheet: each subprogram the
/// sheet program calls, placed and turned as the `ORIG` before its call says.
pub fn lc5_runs(set: &BlmSet) -> Result<Vec<Run>, String> {
    let main = set.spf.iter().find(|f| f.0.eq_ignore_ascii_case(&format!("{}.SPF", set.nest))).ok_or("the set has no sheet program")?;
    let mut memo: HashMap<String, Vec<Run>> = HashMap::new();
    let mut orig: (P, f64) = ([0.0, 0.0], 0.0);
    let mut runs = vec![];
    for raw in main.1.lines() {
        let l = raw.trim();
        if l.starts_with("ORIG(") {
            let v = args(l, "ORIG(").filter(|v| v.len() == 3).ok_or_else(|| format!("can't read \"{l}\""))?;
            orig = ([v[0], v[1]], v[2]);
            continue;
        }
        if !l.contains("CALL\"") {
            continue;
        }
        let stem = l.rsplit("_n_").next().unwrap_or("").trim_end_matches('"').trim_end_matches("_spf").to_uppercase();
        if !memo.contains_key(&stem) {
            let file = set.spf.iter().find(|f| f.0.to_uppercase() == format!("{stem}.SPF")).ok_or_else(|| format!("the sheet program calls {stem}, which isn't in the set"))?;
            memo.insert(stem.clone(), lc5_sub(&file.1).map_err(|e| format!("{stem}: {e}"))?);
        }
        let (s, c) = orig.1.to_radians().sin_cos();
        runs.extend(memo[&stem].iter().map(|r| Run { mark: r.mark, pts: r.pts.iter().map(|p| [orig.0[0] + p[0] * c - p[1] * s, orig.0[1] + p[0] * s + p[1] * c]).collect(), side: r.side }));
    }
    if runs.is_empty() {
        return Err("no cut or mark was found in the set".into());
    }
    Ok(runs)
}

/// What the job says a line must be.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Must {
    Cut,
    Mark,
    /// A bend line, a line set to no cut, or a contour left out.
    Never,
}

/// One line of a part on the sheet, as the job has it.
#[derive(Clone, Debug)]
pub struct Line {
    /// The part's place on the sheet, from 1.
    pub position: usize,
    pub part: String,
    /// Its contour number on the part (as `part-info` lists it); none for a
    /// marking text's stroke.
    pub contour: Option<usize>,
    pub what: String,
    pub must: Must,
    pub pts: Vec<P>,
}

/// Every line of every part on a sheet, placed, with what the job says it
/// must be: its contours by their state (CS1) and its marking texts (T1).
pub fn sheet_lines(parts: &[Part], sheet: &[Placed], spec: &SheetSpec) -> Vec<Line> {
    let material = super::material::name_or(spec.material, "");
    let mut out = vec![];
    for (i, pl) in sheet.iter().enumerate() {
        let Some(part) = parts.get(pl.part) else { continue };
        let list = super::contours::list(part);
        for (k, c) in list.iter().enumerate() {
            let (must, what) = match c.state {
                ContourState::Cut => (Must::Cut, "cut"),
                ContourState::Mark => (Must::Mark, "mark"),
                ContourState::NoCut => (Must::Never, "no cut"),
                ContourState::BendLine => (Must::Never, "a bend line"),
                ContourState::LeaveOut => (Must::Never, "left out"),
            };
            let mut pts: Vec<P> = c.pts.iter().map(|p| pl.map(*p)).collect();
            if c.closed && pts.len() > 2 {
                pts.push(pts[0]);
            }
            if pts.len() >= 2 {
                out.push(Line { position: i + 1, part: part.name.clone(), contour: Some(k + 1), what: what.into(), must, pts });
            }
        }
        for t in part.texts.iter().filter(|t| t.kind.machined()) {
            let txt = t.resolved(part, &material, spec.thickness, i + 1);
            for pts in t.sheet_strokes(&txt, pl, crate::nest::TEXT_ANGLE_STEP) {
                if pts.len() >= 2 {
                    out.push(Line { position: i + 1, part: part.name.clone(), contour: None, what: format!("marking text '{txt}'"), must: Must::Mark, pts });
                }
            }
        }
    }
    out
}

/// Written moves filed by place, to ask "does one run along here?".
struct Near {
    segs: Vec<(P, P)>,
    cells: HashMap<(i64, i64), Vec<u32>>,
    /// Half the kerf: how far the beam burns either side of where it runs.
    half: f64,
}

const CELL: f64 = 5.0;

impl Near {
    fn of<'a>(runs: impl Iterator<Item = &'a Run>, half: f64) -> Near {
        let mut n = Near { segs: vec![], cells: HashMap::new(), half };
        for r in runs {
            for w in r.pts.windows(2) {
                let l = dist(w[0], w[1]);
                if l < 1e-9 {
                    continue;
                }
                // Where the beam runs: the written path, or half a kerf to the
                // side the control shifts it.
                let k = r.side as f64 * half / l;
                let sh = [-(w[1][1] - w[0][1]) * k, (w[1][0] - w[0][0]) * k];
                let w = [[w[0][0] + sh[0], w[0][1] + sh[1]], [w[1][0] + sh[0], w[1][1] + sh[1]]];
                let id = n.segs.len() as u32;
                n.segs.push((w[0], w[1]));
                // Filed along its length, so a long cut is in every cell it passes.
                let steps = (dist(w[0], w[1]) / (CELL / 2.0)).ceil() as usize;
                for k in 0..=steps {
                    let t = k as f64 / steps.max(1) as f64;
                    let p = [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
                    let cell = ((p[0] / CELL).floor() as i64, (p[1] / CELL).floor() as i64);
                    let v = n.cells.entry(cell).or_default();
                    if v.last() != Some(&id) {
                        v.push(id);
                    }
                }
            }
        }
        n
    }

    /// A move whose beam reaches within `TOL` of `p` and runs along direction `d`.
    fn along(&self, p: P, d: P) -> bool {
        let (cx, cy) = ((p[0] / CELL).floor() as i64, (p[1] / CELL).floor() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                let Some(ids) = self.cells.get(&(cx + dx, cy + dy)) else { continue };
                for &id in ids {
                    let (a, b) = self.segs[id as usize];
                    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
                    let len = vx.hypot(vy);
                    if ((vx * d[0] + vy * d[1]) / len).abs() < ALONG {
                        continue;
                    }
                    let t = (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / (len * len)).clamp(0.0, 1.0);
                    if dist(p, [a[0] + vx * t, a[1] + vy * t]) <= self.half + TOL {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// How much of a line has a written move running along it: (mm, share).
    fn share(&self, pts: &[P]) -> (f64, f64) {
        // Each sample stands for its own length: a line drawn as many short
        // pieces counts the same as one drawn as a single piece.
        let mut hit = 0.0;
        let mut len = 0.0;
        for w in pts.windows(2) {
            let l = dist(w[0], w[1]);
            if l < 1e-9 {
                continue;
            }
            len += l;
            let d = [(w[1][0] - w[0][0]) / l, (w[1][1] - w[0][1]) / l];
            let n = ((l / STEP).ceil() as usize).max(1);
            for k in 0..n {
                let t = (k as f64 + 0.5) / n as f64;
                if self.along([w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t], d) {
                    hit += l / n as f64;
                }
            }
        }
        (hit, if len == 0.0 { 0.0 } else { hit / len })
    }
}

/// One thing the written program does that the job doesn't say.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    /// `mark-is-cut` and `never-is-cut` (the dangerous ones: the beam cuts
    /// along a line that must not be cut), `mark-missing`, `never-is-marked`
    /// or `cut-missing`.
    pub kind: &'static str,
    pub part: String,
    pub position: usize,
    pub contour: Option<usize>,
    pub text: String,
}

impl Issue {
    /// The beam cuts where it must not.
    pub fn dangerous(&self) -> bool {
        matches!(self.kind, "mark-is-cut" | "never-is-cut")
    }
}

/// What reading a sheet's program back found.
#[derive(Clone, Debug, Default)]
pub struct Proof {
    /// Lines the job has as cut, mark and never machined, and marking-text strokes among the marks.
    pub cut: usize,
    pub marks: usize,
    pub never: usize,
    pub text_strokes: usize,
    /// Stretches the program cuts and marks.
    pub cut_runs: usize,
    pub mark_runs: usize,
    pub issues: Vec<Issue>,
}

impl Proof {
    pub fn safe(&self) -> bool {
        !self.issues.iter().any(Issue::dangerous)
    }
}

/// Lay the written program over the job's lines, the beam `kerf` mm wide. A
/// line that must not be cut fails when a cut's beam runs along more than
/// 2 mm or a tenth of it; a mark must be marked along 95 % of it; a cut
/// contour must be cut along half of it at least (micro-joints and overlaps
/// leave gaps).
pub fn check(runs: &[Run], lines: &[Line], kerf: f64) -> Proof {
    let half = kerf.max(0.0) / 2.0;
    let cuts = Near::of(runs.iter().filter(|r| !r.mark), half);
    let marks = Near::of(runs.iter().filter(|r| r.mark), half);
    let mut p = Proof { cut_runs: runs.iter().filter(|r| !r.mark).count(), mark_runs: runs.iter().filter(|r| r.mark).count(), ..Default::default() };
    for l in lines {
        let named = match l.contour {
            Some(k) => format!("{} (position {} on the sheet), contour {k}", l.part, l.position),
            None => format!("{} (position {} on the sheet), {}", l.part, l.position, l.what),
        };
        let mut found: Vec<Issue> = vec![];
        let mut issue = |kind: &'static str, text: String| found.push(Issue { kind, part: l.part.clone(), position: l.position, contour: l.contour, text });
        let (cut_mm, cut_share) = cuts.share(&l.pts);
        let (_, mark_share) = marks.share(&l.pts);
        let pct = |s: f64| format!("{:.0} %", s * 100.0);
        match l.must {
            Must::Cut => {
                if cut_share < 0.5 {
                    issue("cut-missing", format!("{named}: the job has it as a cut, and the program cuts {} of it", pct(cut_share)));
                }
            }
            Must::Mark | Must::Never => {
                if cut_mm > 2.0 || cut_share > 0.1 {
                    let kind = if l.must == Must::Mark { "mark-is-cut" } else { "never-is-cut" };
                    issue(kind, format!("{named}: the job has it as {}, and the program CUTS along {} of it ({cut_mm:.1} mm)", if l.contour.is_some() { l.what.as_str() } else { "a mark" }, pct(cut_share)));
                }
                if l.must == Must::Mark && mark_share < 0.95 {
                    issue("mark-missing", format!("{named}: the job has it as a mark, and the program marks {} of it", pct(mark_share)));
                }
                if l.must == Must::Never && mark_share > 0.1 {
                    issue("never-is-marked", format!("{named}: the job has it as {}, and the program marks {} of it", l.what, pct(mark_share)));
                }
            }
        }
        p.issues.extend(found);
    }
    p.cut = lines.iter().filter(|l| l.must == Must::Cut).count();
    p.marks = lines.iter().filter(|l| l.must == Must::Mark).count();
    p.never = lines.iter().filter(|l| l.must == Must::Never).count();
    p.text_strokes = lines.iter().filter(|l| l.must == Must::Mark && l.contour.is_none()).count();
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(must: Must, pts: Vec<P>) -> Line {
        Line { position: 1, part: "DEMO-001".into(), contour: Some(1), what: "mark".into(), must, pts }
    }

    #[test]
    fn a_cut_along_a_mark_is_found_and_a_cut_across_it_is_not() {
        let k = 0.3;
        let run = |mark: bool, pts: Vec<P>, side: i8| Run { mark, pts, side };
        let mark = line(Must::Mark, vec![[10.0, 10.0], [60.0, 10.0]]);
        let marked = run(true, vec![[10.0, 10.0], [60.0, 10.0]], 0);
        // A lead-in crossing the mark at a right angle is not the mark being cut.
        let across = run(false, vec![[30.0, 0.0], [30.0, 20.0]], 0);
        assert_eq!(check(&[marked.clone(), across.clone()], std::slice::from_ref(&mark), k).issues, vec![]);
        // The same line with the cutting on.
        let p = check(&[Run { mark: false, ..marked.clone() }], std::slice::from_ref(&mark), k);
        assert_eq!(p.issues.iter().map(|i| i.kind).collect::<Vec<_>>(), ["mark-is-cut", "mark-missing"]);
        assert!(!p.safe() && p.issues[0].text.contains("CUTS along 100 %"), "{:?}", p.issues);
        // Marked and cut both, the cut's beam reaching it: still cut.
        assert!(!check(&[marked.clone(), run(false, vec![[20.0, 10.2], [50.0, 10.2]], 0)], std::slice::from_ref(&mark), k).safe());
        // A mark drawn 0.2 mm inside a cut edge (the part above y = 10.2):
        // the control shifts the beam half a kerf off the part, so the mark
        // stands; written on its line, the mark is burnt.
        let inside = line(Must::Mark, vec![[10.0, 10.4], [60.0, 10.4]]);
        let edge = |side: i8| run(false, vec![[60.0, 10.2], [10.0, 10.2]], side);
        let with_mark = |c: Run| check(&[run(true, inside.pts.clone(), 0), c], std::slice::from_ref(&inside), k);
        // Running right to left, the off-part side (below) is the left: G41.
        assert!(with_mark(edge(1)).safe(), "{:?}", with_mark(edge(1)).issues);
        assert!(!with_mark(edge(-1)).safe(), "the beam shifted onto the part burns it");
        assert!(!with_mark(run(false, vec![[60.0, 10.4], [10.0, 10.4]], 1)).safe(), "a cut written over the mark burns it whatever the side");
        // A bend line marked or cut, and a cut that was never written.
        let bend = line(Must::Never, vec![[0.0, 0.0], [0.0, 100.0]]);
        assert_eq!(check(&[run(true, bend.pts.clone(), 0)], std::slice::from_ref(&bend), k).issues[0].kind, "never-is-marked");
        assert_eq!(check(&[run(false, bend.pts.clone(), 0)], std::slice::from_ref(&bend), k).issues[0].kind, "never-is-cut");
        assert_eq!(check(&[across], &[line(Must::Cut, vec![[0.0, 50.0], [80.0, 50.0]])], k).issues[0].kind, "cut-missing");
        // A mark drawn as 400 short pieces, then one long one: 5 mm of the
        // long one cut is cut, however many pieces the rest has.
        let mut pts: Vec<P> = (0..=400).map(|i| [10.0 + i as f64 * 0.05, 30.0]).collect();
        pts.push([50.0, 30.0]);
        let fine = line(Must::Mark, pts.clone());
        assert!(!check(&[run(true, pts, 0), run(false, vec![[40.0, 30.0], [45.0, 30.0]], 0)], std::slice::from_ref(&fine), k).safe());
    }

    #[test]
    fn plain_g_code_is_read_by_its_own_words() {
        let text = "N10 G90 G21\nN20 G0 X10.00 Y10.00\nN30 M10 ( MARK ON )\nN40 G1 X20.00 Y10.00 F8000\nN50 M11 ( MARK OFF )\nN60 G0 X5.00 Y5.00\nN70 M07 ( PIERCE INNER )\nN80 G1 G41 D1 X6.00 Y5.00 ( LEAD-IN )\nN90 G1 X6.00 Y9.00\nN100 M08\nN110 G0 X0.00 Y0.00\nN120 M30\n";
        let runs = gcode_runs(text, 1.0, [1.0, 1.0]).unwrap();
        assert_eq!(runs, vec![Run { mark: true, pts: vec![[10.0, 10.0], [20.0, 10.0]], side: 0 }, Run { mark: false, pts: vec![[5.0, 5.0], [6.0, 5.0], [6.0, 9.0]], side: 1 }]);
        // The control's side is read from the word; a turned-over axis swaps it.
        assert_eq!(gcode_runs("G0 X1 Y1\nM07\nG1 G42 X2 Y1\nG1 X3 Y1\nG1 G40 X4 Y1\nM08\n", 1.0, [1.0, -1.0]).unwrap().iter().map(|r| r.side).collect::<Vec<_>>(), [1, 0]);
        // Inches out, and an axis turned over.
        let inch = gcode_runs("G0 X1 Y1\nM07\nG1 X2 Y1\nM08\n", 25.4, [1.0, -1.0]).unwrap();
        assert_eq!(inch[0].pts, vec![[25.4, -25.4], [50.8, -25.4]]);
        assert!(gcode_runs("G0 X1 Y1\nG1 X2 Y2\n", 1.0, [1.0, 1.0]).unwrap_err().contains("no M07 or M10"));
        assert!(gcode_runs("M07\nG0 X5 Y5\n", 1.0, [1.0, 1.0]).unwrap_err().contains("fast with the beam on"));
    }
}
