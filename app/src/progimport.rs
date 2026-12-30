//! Open a nesting from the machine programs written for the BLM LC5 (the
//! PstAdi06 / Siemens 840D set: `<NEST>.zip` with the sheet .SPF, one .SPF
//! per part and the list, plus `<NEST>.XML`) — Lantek's or this app's — and
//! turn it back into an editable nesting: each part subprogram becomes a part
//! (its cut contours, arcs included, and marking lines), each `ORIG` + `CALL`
//! a placed part, the header gives sheet, material and thickness, the XML
//! gives the part names, and a cut-off (FINAL_CUT) becomes a remnant line.

use crate::dxf::{Contour, ContourState, CustomGeo, ProgramJoint, ProgramLead};
use crate::nest::P;

/// Arcs are rebuilt with a point at least every this many degrees.
pub const ARC_STEP_DEG: f64 = 5.0;
/// Path ends closer than this (mm) close the contour.
pub const CLOSE_TOL: f64 = 0.05;
/// BL96: the longest micro-joint gap (mm) read back as one: a cut that stops
/// before a gap and goes on further away than this isn't one contour.
pub const JOINT_GAP_MAX: f64 = 10.0;
/// BL96: how far (degrees) a gap's straight may turn from the way the cut
/// was going where it stopped.
const JOINT_TURN_MAX: f64 = 10.0;
/// BL96: how far (mm) a gap's end may be off the circle of the arc the cut
/// stopped on for the gap to be read as part of that arc.
const JOINT_ARC_TOL: f64 = 0.01;

/// A nesting read from machine programs.
#[derive(Debug, Default)]
pub struct Imported {
    pub name: String,
    pub job: String,
    pub sheet_w: f64,
    pub sheet_h: f64,
    pub thickness: f64,
    /// Material name in the header (e.g. "STAINLESS").
    pub material: String,
    /// The gas the sheet program's header names, as written: its `;IDGAS=`
    /// number and `;NOMEGAS=` name (GS2), both empty for no gas. None when
    /// the header has no gas lines.
    pub gas: Option<(String, String)>,
    /// The gas the XML job sheet names, as written: `GasId` and `GasName`.
    /// None without an XML or without those tags.
    pub xml_gas: Option<(String, String)>,
    /// (part name, subprogram, geometry)
    pub parts: Vec<(String, String, CustomGeo)>,
    /// (part index, x, y, turn): where the part's own origin (its drawing's
    /// lower-left corner) lands on the sheet, and the call's turn in degrees.
    pub placed: Vec<(usize, f64, f64, f64)>,
    /// Open cut paths in sheet coordinates (cut-offs, free cut lines).
    pub cuts: Vec<Vec<P>>,
    /// Marks on the sheet that belong to no part (a text marked on it), in
    /// sheet coordinates, as the program wrote them (BL87).
    pub marks: Vec<Vec<P>>,
    /// The call (index in `placed`) the cut-off subprogram came right after,
    /// when it didn't come last (BL91).
    pub cut_after: Option<usize>,
    /// The calls of a subprogram that made several parts (BL92): its ORIG
    /// point, where what it cut starts (as BL77 measures it), and the parts
    /// it placed (indices in `placed`), in order.
    pub blocks: Vec<(P, P, Vec<usize>)>,
    pub notes: Vec<String>,
}

/// Read the files in a zip (stored or deflated), via the central directory.
pub fn read_zip(b: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let u16_at = |o: usize| b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as usize);
    let u32_at = |o: usize| b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize);
    let eocd = (0..b.len().saturating_sub(21)).rev().find(|&o| u32_at(o) == Some(0x0605_4b50)).ok_or("not a zip file")?;
    let n = u16_at(eocd + 10).ok_or("bad zip")?;
    let mut at = u32_at(eocd + 16).ok_or("bad zip")?;
    let mut out = vec![];
    for _ in 0..n {
        if u32_at(at) != Some(0x0201_4b50) {
            return Err("bad zip directory".into());
        }
        let method = u16_at(at + 10).ok_or("bad zip")?;
        let csize = u32_at(at + 20).ok_or("bad zip")?;
        let (nl, xl, cl) = (u16_at(at + 28).ok_or("bad zip")?, u16_at(at + 30).ok_or("bad zip")?, u16_at(at + 32).ok_or("bad zip")?);
        let local = u32_at(at + 42).ok_or("bad zip")?;
        let name = String::from_utf8_lossy(b.get(at + 46..at + 46 + nl).ok_or("bad zip")?).to_string();
        at += 46 + nl + xl + cl;
        let (lnl, lxl) = (u16_at(local + 26).ok_or("bad zip")?, u16_at(local + 28).ok_or("bad zip")?);
        let start = local + 30 + lnl + lxl;
        let data = b.get(start..start + csize).ok_or("bad zip entry")?;
        let bytes = match method {
            0 => data.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec(data).map_err(|_| format!("can't unpack {name}"))?,
            m => return Err(format!("{name}: packing method {m} isn't supported")),
        };
        out.push((name, bytes));
    }
    Ok(out)
}

fn nums(args: &str) -> Vec<f64> {
    args.split(',').map(|s| s.trim().parse::<f64>().unwrap_or(0.0)).collect()
}

fn inside(s: &str, open: &str) -> Option<String> {
    let a = s.find(open)? + open.len();
    let b = s[a..].find(')')? + a;
    Some(s[a..b].to_string())
}

/// The X/Y/I/J words of a move line.
fn words(l: &str) -> (Option<f64>, Option<f64>, f64, f64) {
    let (mut x, mut y, mut i, mut j) = (None, None, 0.0, 0.0);
    for w in l.split_whitespace() {
        let (k, v) = w.split_at(1);
        let v = v.trim_end_matches('.').parse::<f64>().ok().or_else(|| v.parse::<f64>().ok());
        match (k, v) {
            ("X", Some(v)) => x = Some(v),
            ("Y", Some(v)) => y = Some(v),
            ("I", Some(v)) => i = v,
            ("J", Some(v)) => j = v,
            _ => {}
        }
    }
    (x, y, i, j)
}

/// Points along an arc from `a` to `b` around `c` (not including `a`).
pub fn arc_points(a: P, b: P, c: P, ccw: bool) -> Vec<P> {
    let r = ((a[0] - c[0]).powi(2) + (a[1] - c[1]).powi(2)).sqrt();
    let a0 = (a[1] - c[1]).atan2(a[0] - c[0]);
    let mut a1 = (b[1] - c[1]).atan2(b[0] - c[0]);
    let tau = std::f64::consts::TAU;
    if ccw {
        while a1 <= a0 + 1e-9 {
            a1 += tau;
        }
    } else {
        while a1 >= a0 - 1e-9 {
            a1 -= tau;
        }
    }
    let sweep = a1 - a0;
    // Big radii need finer steps than the angle alone, to stay within the
    // drawing tolerance the LC5 output's arc fit allows (BL38).
    // At least one more piece than the LC5 output needs to write it back as
    // an arc (a 9° bend of a 3 mm radius stays an arc, not two straights), so
    // three points lie between its ends.
    let n = ((sweep.abs().to_degrees() / ARC_STEP_DEG).ceil() as usize).max(crate::dxf::arc_segments(r, sweep.abs())).max(crate::blm::ARC_MIN_MOVES + 1);
    // The program rounds the ends and the centre each on their own (BL82),
    // so the end can sit a few microns off the start's radius: the points
    // between them sit halfway, on one circle round the centre the program
    // gave, which the post reads back from them (BL83); a whole circle's two
    // halves stay alike.
    let rb = ((b[0] - c[0]).powi(2) + (b[1] - c[1]).powi(2)).sqrt();
    let rm = (r + rb) / 2.0;
    let mut v: Vec<P> = (1..n).map(|k| {
        let t = a0 + sweep * k as f64 / n as f64;
        [c[0] + rm * t.cos(), c[1] + rm * t.sin()]
    }).collect();
    v.push(b);
    v
}

/// One part subprogram: closed cut contours, open cut paths, marking paths.
#[cfg(test)]
pub fn parse_sub(text: &str) -> (Vec<Vec<P>>, Vec<Vec<P>>, Vec<Vec<P>>) {
    let s = read_sub(text).expect("a subprogram the importer reads");
    (s.loops, s.open, s.marks)
}

/// What one part subprogram cuts and marks (`read_sub`).
#[derive(Debug, Default)]
struct Sub {
    loops: Vec<Vec<P>>,
    open: Vec<Vec<P>>,
    marks: Vec<Vec<P>>,
    leads: Vec<ProgramLead>,
    ends: Vec<P>,
    seq: Vec<Piece>,
    corners: Vec<P>,
    end_joints: Vec<P>,
    splits: Vec<P>,
    plain: Vec<P>,
    joints: Vec<ProgramJoint>,
}

/// A move line (G01 / G02 / G03).
fn is_move(l: &str) -> bool {
    l.starts_with("G01") || l.starts_with("G02") || l.starts_with("G03") || l.starts_with("G1 ") || l.starts_with("G2 ") || l.starts_with("G3 ")
}

fn dist(a: P, b: P) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// BL96: where the cut that the NEXT_L at line `k` (at `at`) begins goes on
/// along its contour, where its PROFILE is: at the NEXT_L itself, or at the
/// end of one straight lead-in (the joint's own).
fn restart_at(lines: &[&str], k: usize, at: P) -> Result<P, String> {
    let mut cur = at;
    let mut moves = 0;
    for &l in &lines[k + 1..] {
        if l == "PROFILE" {
            return Ok(cur);
        }
        if l.starts_with("NEXT_L(") || l.starts_with("LASTLINE(") || l == "ENDGEO" {
            break;
        }
        if is_move(l) {
            let g = l.split_whitespace().next().unwrap_or("");
            if g.ends_with('2') || g.ends_with('3') {
                return Err("the cut after it starts with a lead-in arc".into());
            }
            moves += 1;
            if moves > 1 {
                return Err("the cut after it starts with a lead-in of more than one move".into());
            }
            let (x, y, _, _) = words(l);
            cur = [x.unwrap_or(cur[0]), y.unwrap_or(cur[1])];
        }
    }
    Err("the cut after it doesn't go on along a contour".into())
}

/// BL96: the gap a cut left from `g0`, where its last move `last` ended, to
/// `to`, read as part of that contour: along the arc it stopped on when `to`
/// lies on that circle a quarter turn or less on, else a straight that keeps
/// within JOINT_TURN_MAX of the way it was going. The points that fill it
/// (ending at `to`) and the arc's centre and turn; None when `to` isn't on
/// the cut's way.
fn gap_fill(last: &Cut1, to: P) -> Option<(Vec<P>, Option<(P, bool)>)> {
    let (a, g0, arc, _) = *last;
    let len = dist(g0, to);
    if len < 1e-9 {
        return Some((vec![], None));
    }
    if len > JOINT_GAP_MAX {
        return None;
    }
    let way = match arc {
        Some((c, ccw)) => {
            if (dist(c, to) - dist(c, g0)).abs() <= JOINT_ARC_TOL && sweep(g0, to, c, ccw) <= std::f64::consts::FRAC_PI_2 {
                return Some((arc_points(g0, to, c, ccw), Some((c, ccw))));
            }
            let r = [g0[0] - c[0], g0[1] - c[1]];
            if ccw { [-r[1], r[0]] } else { [r[1], -r[0]] }
        }
        None => [g0[0] - a[0], g0[1] - a[1]],
    };
    let wl = way[0].hypot(way[1]);
    if wl < 1e-9 {
        return None;
    }
    let d = [to[0] - g0[0], to[1] - g0[1]];
    let cos = (way[0] * d[0] + way[1] * d[1]) / (wl * len);
    (cos >= JOINT_TURN_MAX.to_radians().cos()).then(|| (vec![to], None))
}

/// BL96: the move before a cut's last one, when that last one can be a joint's
/// lead-out: a straight that turns off the way the cut was going.
fn before_lead_out(moves: &[Cut1]) -> Option<&Cut1> {
    let [.., before, last] = moves else { return None };
    (last.2.is_none() && gap_fill(before, last.1).is_none()).then_some(before)
}

/// BL96: a cut that stopped before a micro-joint gap and doesn't go on along
/// its contour: it comes back to where the contour started (`starts`, nearest
/// first that the gap fills on its way), as when the joint sits where the
/// contour starts. The point, the points that fill the gap and its arc.
fn close_fill(last: &Cut1, starts: &[P]) -> Option<(P, Vec<P>, Option<(P, bool)>)> {
    let g0 = last.1;
    let mut by: Vec<P> = starts.to_vec();
    by.sort_by(|a, b| dist(g0, *a).total_cmp(&dist(g0, *b)));
    by.into_iter().find_map(|s| gap_fill(last, s).map(|(f, arc)| (s, f, arc)))
}

/// Where a gap is, for a message.
fn at_text(q: P) -> String {
    format!("X{} Y{}", (q[0] * 1e3).round() / 1e3, (q[1] * 1e3).round() / 1e3)
}

/// What a part subprogram makes, in the order it makes it (CO30): its n-th
/// closed contour, open path or marking line.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Piece {
    Loop(usize),
    Open(usize),
    Mark(usize),
}

/// The part name a subprogram gives in the comment after `INITPART(1)`
/// (`;600101`), if it gives one.
fn sub_title(text: &str) -> Option<String> {
    let mut lines = text.lines().map(str::trim).skip_while(|l| !l.starts_with("INITPART"));
    lines.next()?;
    lines.next().and_then(|l| l.strip_prefix(';')).map(str::trim).filter(|n| !n.is_empty()).map(str::to_string)
}

/// `parse_sub`, with the lead-in each closed contour was cut with (AL18),
/// where the program shows it plainly: a straight from the pierce, maybe
/// with an arc into the contour, or none; and where its moves end (BL83); and what it made, in order;
/// and the move ends it marked `CORNER` (BL28); and where the contours start
/// that it gave the automatic end micro-joint (BL90). A cut that ran on past
/// its start closes there, its lead-in keeping that overlap and the one move
/// it left on after (AL19). A contour cut in pieces with micro-joint gaps
/// between them is one contour again, each gap kept as a joint (BL96); a
/// gap it can't read that way is refused, with where it is.
fn read_sub(text: &str) -> Result<Sub, String> {
    let (mut loops, mut open, mut marks) = (vec![], vec![], vec![]);
    // BL96: the micro-joints read, and whether the cut just stopped before
    // one (its LASTLINE's third value written with a decimal point, BL76).
    let mut joints: Vec<ProgramJoint> = vec![];
    let mut gap = false;
    // Where marking strokes ended on a plain move, no LASTLINE (BL95).
    let mut plain: Vec<P> = vec![];
    let mut end_joints = vec![];
    // Where marking strokes switched compensation off inside a straight (BL78).
    let mut splits: Vec<P> = vec![];
    let mut leads: Vec<ProgramLead> = vec![];
    let mut seq = vec![];
    let mut ends = vec![];
    let mut corners = vec![];
    // The first move after PROFILE, when it is an arc (start, centre, end,
    // anticlockwise): the original's laser lead ends on one there (AL18).
    let mut first_arc: Option<Option<(P, P, P, bool)>> = None;
    let mut cur: P = [0.0, 0.0];
    let mut path: Vec<P> = vec![];
    let mut profile = false;
    let mut mark = false;
    let mut started = false;
    // Where the head pierced (NEXT_L): a contour without a lead-in starts
    // there, its first piece (carrying G41/G42) before PROFILE (BL24).
    let mut pierce: P = [0.0, 0.0];
    // Where a marking stroke's PROFILE split its first straight (BL78).
    let mut split: Option<usize> = None;
    // Whether the last move was an arc.
    let mut last_arc = false;
    // Right after a marking stroke's LASTLINE, and then whether a move with
    // no G40 came first (BL89).
    let mut back = false;
    let mut returned = false;
    // A cut contour's moves after PROFILE as written (from, to, its arc's
    // centre and turn, where `from` is in `path`), to find an overlap (AL19).
    let mut cut_moves: Vec<Cut1> = vec![];
    // Right after a cut contour's LASTLINE: its lead-in, which a LASTLINE
    // next takes as its lead-out (AL19).
    let mut after: Option<usize> = None;
    let finish = |path: &mut Vec<P>, split: &mut Option<usize>, mark: bool, pierce: P, first_arc: Option<(P, P, P, bool)>, loops: &mut Vec<Vec<P>>, open: &mut Vec<Vec<P>>, marks: &mut Vec<Vec<P>>, leads: &mut Vec<crate::dxf::ProgramLead>, seq: &mut Vec<Piece>, splits: &mut Vec<P>| {
        if path.len() >= 2 {
            let l = *path.last().unwrap();
            let near = |q: &P| ((q[0] - l[0]).powi(2) + (q[1] - l[1]).powi(2)).sqrt() < CLOSE_TOL;
            // The contour closes where the path comes back to: its start, or
            // — after Lantek's lead-in arc (a move right after PROFILE) — the
            // end of that arc, or — without a lead-in — the pierce point.
            // A path no longer than a few times its gap is a sliver cut open
            // (a 1° arc, say), not a contour that comes back on itself.
            let long: f64 = path.windows(2).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt()).sum();
            let gap = |q: &P| ((q[0] - l[0]).powi(2) + (q[1] - l[1]).powi(2)).sqrt();
            let closes = |q: &P| near(q) && long > 10.0 * gap(q);
            // The point it comes back to most nearly: on a small hole a
            // lead-in arc's last pieces can be within the closing distance
            // too, a step short of where the contour starts (BL88).
            let mut start = (0..path.len().saturating_sub(3)).filter(|&i| closes(&path[i])).min_by(|&a, &b| gap(&path[a]).total_cmp(&gap(&path[b])));
            let mut bare = false;
            if start.is_none() && !mark && path.len() >= 3 && closes(&pierce) {
                path.insert(0, pierce);
                start = Some(0);
                bare = true;
            }
            let mut p = std::mem::take(path);
            if mark {
                // BL78's split point sits on the stroke's first straight:
                // drop it so the line reads back as drawn.
                if let Some(k) = split.take().filter(|&k| k > 0 && k + 1 < p.len()) {
                    let (a, q, b) = (p[k - 1], p[k], p[k + 1]);
                    let (ab, aq) = ([b[0] - a[0], b[1] - a[1]], [q[0] - a[0], q[1] - a[1]]);
                    let len2 = ab[0] * ab[0] + ab[1] * ab[1];
                    let t = (aq[0] * ab[0] + aq[1] * ab[1]) / len2.max(1e-12);
                    // Off the line by no more than the program's rounding
                    // of the three points to 0.005 mm can move it (a
                    // 0.05 mm straight split halfway, BL78).
                    let off = (ab[0] * aq[1] - ab[1] * aq[0]).abs() / len2.sqrt().max(1e-12);
                    if off <= 0.0075 && t > 0.0 && t < 1.0 {
                        splits.push(p.remove(k));
                    }
                }
                seq.push(Piece::Mark(marks.len()));
                marks.push(p);
            } else if let Some(i) = start {
                p.pop();
                let lp = p.split_off(i);
                // AL18: its lead-in, when plain to see: a straight from the
                // pierce to where the contour starts, or to an arc (the first
                // move after PROFILE) that ends there, or no lead at all.
                let lead = match (bare, i, first_arc) {
                    (true, _, _) => Some(crate::dxf::ProgramLead { at: lp[0], pierce: lp[0], ..Default::default() }),
                    (false, 0, _) => Some(crate::dxf::ProgramLead { at: lp[0], pierce, ..Default::default() }),
                    (false, _, Some((from, c, end, ccw))) if lp[0] == end => Some(crate::dxf::ProgramLead { at: lp[0], pierce, arc: Some((from, c, ccw)), ..Default::default() }),
                    _ => None,
                };
                leads.extend(lead);
                seq.push(Piece::Loop(loops.len()));
                loops.push(lp);
            } else {
                seq.push(Piece::Open(open.len()));
                open.push(p);
            }
        }
        path.clear();
    };
    // BL96: a contour that stopped before a gap and goes on no further closes
    // back where it started, the gap its last joint; else it is refused.
    let close_gap = |path: &mut Vec<P>, cut_moves: &[Cut1], pierce: P, first_arc: Option<(P, P, P, bool)>, joints: &mut Vec<ProgramJoint>| -> Result<(), String> {
        let last = cut_moves.last().ok_or("a micro-joint gap with no cut before it")?;
        let (mut g0, mut out) = (last.1, None);
        let mut starts = vec![pierce];
        starts.extend(path.first().copied());
        starts.extend(first_arc.map(|a| a.2));
        let mut found = close_fill(last, &starts);
        // The last move was the joint's lead-out: the gap starts where it
        // left. (Its end can point at the contour's pierce, further off.)
        if let Some((before, f)) = before_lead_out(cut_moves).and_then(|b| close_fill(b, &starts).map(|f| (b, f))) {
            if found.as_ref().is_none_or(|x| dist(before.1, f.0) < dist(last.1, x.0)) {
                (g0, out) = (before.1, Some(last.1));
                path.pop();
                found = Some(f);
            }
        }
        let Some((s, fill, _)) = found else {
            let d = starts.iter().map(|&q| dist(g0, q)).fold(f64::INFINITY, f64::min);
            return Err(format!("the cut stops at {} before a micro-joint gap, and nothing goes on cutting that contour ({:.1} mm from where it started)", at_text(g0), d));
        };
        path.extend(fill);
        joints.push(ProgramJoint { from: g0, to: s, pierce, out });
        Ok(())
    };
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    for (k, &l) in lines.iter().enumerate() {
        let lead_out_of = after.take();
        if mark && path.len() >= 2 && (l.starts_with("NEXT_L(") || l == "ENDGEO") {
            plain.extend(path.last().copied());
        }
        // AL19: a lead-out of two moves: a plain one after the cut contour's
        // LASTLINE (maybe with a CORNER), then a LASTLINE of its own.
        if let Some(n) = lead_out_of.filter(|&n| leads[n].out.is_none() && lines[k + 1..].iter().find(|l| **l != "CORNER").is_some_and(|l| l.starts_with("LASTLINE("))) {
            if is_move(l) {
                let (x, y, i, j) = words(l);
                let to = [x.unwrap_or(cur[0]), y.unwrap_or(cur[1])];
                let g = l.split_whitespace().next().unwrap_or("");
                let arc = (g.ends_with('2') || g.ends_with('3')).then(|| ([cur[0] + i, cur[1] + j], g.ends_with('3')));
                leads[n].out = Some(crate::dxf::ProgramLeadOut { from: cur, to, arc });
                cur = to;
                after = Some(n);
                continue;
            }
        }
        if l == "CORNER" && lead_out_of.is_some() {
            after = lead_out_of;
            continue;
        }
        if gap && (l == "PROFILE" || is_move(l) || l.starts_with("LASTLINE(")) {
            let g0 = path.last().copied().unwrap_or(cur);
            return Err(format!("the cut stops at {} before a micro-joint gap and goes on without a new pierce (NEXT_L)", at_text(g0)));
        }
        if let Some(a) = inside(l, "NEXT_L(").filter(|_| std::mem::take(&mut gap)) {
            // BL96: after a micro-joint gap. The cut this begins goes on
            // along the same contour where the gap ends: the contour carries
            // on, the gap a joint, pierced again here. Else the contour
            // closes back where it started across the gap.
            let v = nums(&a);
            let at = [v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0)];
            let next_mark = v.get(4).copied() == Some(9.0) && v.len() < 6;
            let last = *cut_moves.last().ok_or("a micro-joint gap with no cut before it")?;
            let (mut g0, mut out) = (last.1, None);
            let on = if next_mark || v.len() >= 10 { Err("the next thing made isn't a cut".to_string()) } else { restart_at(&lines, k, at) };
            let mut starts = vec![pierce];
            starts.extend(path.first().copied());
            starts.extend(first_arc.flatten().map(|a| a.2));
            let back = starts.iter().map(|&q| dist(g0, q)).fold(f64::INFINITY, f64::min);
            let mut goes_on = on.as_ref().ok().filter(|&&to| dist(g0, to) <= back).and_then(|&to| gap_fill(&last, to).map(|f| (to, f)));
            // The last move was the joint's lead-out: the gap starts where it
            // left the contour.
            if let (None, Ok(to), Some(&before)) = (&goes_on, &on, before_lead_out(&cut_moves)) {
                let nearer = starts.iter().all(|&q| dist(before.1, *to) <= dist(before.1, q));
                goes_on = gap_fill(&before, *to).filter(|_| nearer).map(|f| (*to, f));
                if goes_on.is_some() {
                    (g0, out) = (before.1, Some(last.1));
                    path.pop();
                    cut_moves.pop();
                }
            }
            if let Some((to, (fill, arc))) = goes_on {
                let from_at = path.len() - 1;
                path.extend(fill);
                if dist(g0, to) >= 1e-9 {
                    cut_moves.push((g0, to, arc, from_at));
                    joints.push(ProgramJoint { from: g0, to, pierce: at, out });
                }
                ends.push(to);
                cur = at;
                profile = false;
                split = None;
                last_arc = false;
                continue;
            }
            if let Err(e) = close_gap(&mut path, &cut_moves, pierce, first_arc.flatten(), &mut joints) {
                let why = match on {
                    Ok(to) => format!("the next cut goes on {:.1} mm away, not along the contour", dist(g0, to)),
                    Err(e) => e,
                };
                return Err(format!("{e}; {why}"));
            }
        }
        if let Some(a) = inside(l, "NEXT_L(") {
            finish(&mut path, &mut split, mark, pierce, first_arc.flatten(), &mut loops, &mut open, &mut marks, &mut leads, &mut seq, &mut splits);
            cut_moves.clear();
            first_arc = None;
            last_arc = false;
            back = false;
            returned = false;
            let v = nums(&a);
            cur = [v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0)];
            pierce = cur;
            // NEXT_L(x, y, next, pierce, quality …): quality 9 = marking.
            mark = v.get(4).copied() == Some(9.0) && v.len() < 6;
            profile = false;
            started = true;
            // A cut-off's NEXT_L (BL12) ends with where the head comes in
            // from, outside the sheet: the cut runs from the sheet edge.
            if v.len() >= 10 {
                path.push([v[8], v[9]]);
            }
        } else if l == "CORNER" {
            // The join where the head is now is a sharp corner (BL28).
            if started {
                corners.push(cur);
            }
        } else if l == "PROFILE" {
            profile = true;
            returned = false;
            if path.last() != Some(&cur) {
                path.push(cur);
            }
            // Only inside a straight: the move into it a straight too.
            split = (mark && path.len() >= 2 && !last_arc).then(|| path.len() - 1);
        } else if is_move(l) {
            if !started {
                continue;
            }
            let (x, y, i, j) = words(l);
            let to = [x.unwrap_or(cur[0]), y.unwrap_or(cur[1])];
            if !profile && !mark {
                cur = to; // lead-in: the contour starts where it ends
                continue;
            }
            // BL89: a move with no G40 straight after a marking stroke's
            // LASTLINE. Followed by PROFILE it is the next stroke's first
            // piece, as with G40 (BL79); with no PROFILE before the stroke's
            // LASTLINE it took the head back to where the stroke before
            // started, and the stroke starts there, without it.
            if std::mem::take(&mut back) {
                returned = path.is_empty() && !l.contains("G40");
            }
            // A marking stroke has no lead-in: its moves before PROFILE (the
            // G40 switch, BL78) are part of it, from where it starts.
            if path.is_empty() {
                path.push(cur);
            }
            let g = l.split_whitespace().next().unwrap_or("");
            let arc = g == "G02" || g == "G2" || g == "G03" || g == "G3";
            if profile {
                first_arc.get_or_insert(arc.then(|| (cur, [cur[0] + i, cur[1] + j], to, g.ends_with('3'))));
            }
            // ... and the move out of it.
            if arc && split == Some(path.len() - 1) {
                split = None;
            }
            last_arc = arc;
            if profile && !mark {
                cut_moves.push((cur, to, arc.then(|| ([cur[0] + i, cur[1] + j], g.ends_with('3'))), path.len() - 1));
            }
            if arc {
                path.extend(arc_points(cur, to, [cur[0] + i, cur[1] + j], g.ends_with('3')));
            } else {
                path.push(to);
            }
            ends.push(to);
            cur = to;
        } else if let Some(a) = inside(l, "LASTLINE(") {
            let v = nums(&a);
            let arc_of = |v: &[f64]| matches!(v.get(3), Some(&t) if (t == 2.0 || t == 3.0) && v.len() >= 10).then(|| ([v[4] + v[8], v[5] + v[9]], v[3] == 3.0));
            // AL19: a LASTLINE straight after a cut contour's is the move it
            // left the contour on, its lead-out, or the last of its two.
            if let Some(k) = lead_out_of.filter(|_| path.is_empty() && v.len() >= 8) {
                let last = Some(crate::dxf::ProgramLeadOut { from: [v[4], v[5]], to: [v[6], v[7]], arc: arc_of(&v) });
                if leads[k].out.is_some() {
                    leads[k].out_end = last;
                } else {
                    leads[k].out = last;
                }
                cur = [v[6], v[7]];
                continue;
            }
            if v.len() >= 8 {
                let (from, to) = ([v[4], v[5]], [v[6], v[7]]);
                if path.is_empty() {
                    path.push(from);
                }
                if profile && !mark {
                    cut_moves.push((from, to, arc_of(&v), path.len() - 1));
                }
                // The 4th value is the move: 2 / 3 an arc (as G02 / G03) with
                // the centre at from + (9th, 10th) — the original's posts end
                // round holes on one; 1 a straight line.
                match v.get(3) {
                    Some(&t) if (t == 2.0 || t == 3.0) && v.len() >= 10 => path.extend(arc_points(from, to, [from[0] + v[8], from[1] + v[9]], t == 3.0)),
                    _ => path.push(to),
                }
                ends.extend([from, to]);
                cur = to;
            }
            if std::mem::take(&mut returned) && path.len() > 2 {
                path.remove(0);
            }
            // BL96: the cut stops before a micro-joint gap (BL76) and goes
            // on with the next NEXT_L.
            if !mark && profile && !cut_moves.is_empty() && a.split(',').nth(2).is_some_and(|t| t.contains('.')) {
                gap = true;
                profile = false;
                continue;
            }
            // AL19: a cut that ran on past where it started closes there; the
            // rest was its overlap.
            let over = if mark { None } else { ran_past(&cut_moves, pierce) };
            if let Some((s, m, _)) = over {
                let (a, _, arc, at) = cut_moves[m];
                path.truncate(at + 1);
                match arc {
                    Some((c, ccw)) => path.extend(arc_points(a, s, c, ccw)),
                    None => path.push(s),
                }
            }
            // Or it stopped short of it, as system compensation can end a cut
            // (KC13): it closes there, its overlap that much below 0. Only a
            // cut with a lead-out ends short, so without one it is a slit
            // whose ends come close.
            let mut short = None;
            let mut next = lines[k + 1..].iter().filter(|l| **l != "CORNER");
            let led_out = match next.next() {
                Some(l) if is_move(l) => next.next().is_some_and(|l| l.starts_with("LASTLINE(")),
                l => l.is_some_and(|l| l.starts_with("LASTLINE(")),
            };
            if let (false, true, None, Some(last)) = (mark, led_out, &over, cut_moves.last()) {
                // The pierce only when it is on the contour (BL24), in line
                // with the cut's first or last move: else it is a lead-in's.
                let on = |m: &Cut1| match m.2 {
                    Some((c, _)) => (dist(c, pierce) - dist(c, m.1)).abs() <= JOINT_ARC_TOL,
                    None => ((m.1[0] - m.0[0]) * (pierce[1] - m.0[1]) - (m.1[1] - m.0[1]) * (pierce[0] - m.0[0])).abs() <= JOINT_ARC_TOL * dist(m.0, m.1),
                };
                let bare = (on(&cut_moves[0]) || on(last)).then_some(pierce);
                let starts: Vec<P> = [bare, path.first().copied(), first_arc.flatten().map(|a| a.2)].into_iter().flatten().collect();
                let near = starts.iter().copied().min_by(|a, b| dist(last.1, *a).total_cmp(&dist(last.1, *b))).unwrap_or(pierce);
                let gap = dist(last.1, near);
                if gap >= CLOSE_TOL && gap <= SHORT_MAX {
                    // On its way, or (its start on a corner) round the corner.
                    let (s, fill, _) = close_fill(last, &starts).filter(|f| dist(last.1, f.0) <= SHORT_MAX).unwrap_or((near, vec![near], None));
                    let mut from = last.1;
                    let left: f64 = fill.iter().map(|&q| dist(std::mem::replace(&mut from, q), q)).sum();
                    short = Some((s, left));
                    path.extend(fill);
                }
            }
            let (n, nl) = (loops.len(), leads.len());
            finish(&mut path, &mut split, mark, pierce, first_arc.flatten(), &mut loops, &mut open, &mut marks, &mut leads, &mut seq, &mut splits);
            cut_moves.clear();
            // BL90: LASTLINE's first value 1, the automatic end micro-joint.
            if v.first() == Some(&1.0) && loops.len() > n {
                end_joints.push(loops[n][0]);
            }
            if !mark && leads.len() > nl {
                if let Some(o) = over.filter(|o| leads[nl].at == o.0) {
                    leads[nl].overlap = o.2;
                }
                if let Some(s) = short.filter(|s| leads[nl].at == s.0) {
                    leads[nl].overlap = -s.1;
                }
                after = Some(nl);
            }
            first_arc = None;
            profile = false;
            back = mark;
        } else if l == "ENDGEO" {
            if std::mem::take(&mut gap) {
                close_gap(&mut path, &cut_moves, pierce, first_arc.flatten(), &mut joints)?;
            }
            finish(&mut path, &mut split, mark, pierce, first_arc.flatten(), &mut loops, &mut open, &mut marks, &mut leads, &mut seq, &mut splits);
            cut_moves.clear();
            first_arc = None;
            profile = false;
            back = false;
            returned = false;
        }
    }
    if mark && path.len() >= 2 {
        plain.extend(path.last().copied());
    }
    if gap {
        close_gap(&mut path, &cut_moves, pierce, first_arc.flatten(), &mut joints)?;
    }
    finish(&mut path, &mut split, mark, pierce, first_arc.flatten(), &mut loops, &mut open, &mut marks, &mut leads, &mut seq, &mut splits);
    Ok(Sub { loops, open, marks, leads, ends, seq, corners, end_joints, splits, plain, joints })
}

/// One move of a cut as written: from, to, its arc's centre and turn, and
/// where `from` sits in the contour's points.
type Cut1 = (P, P, Option<(P, bool)>, usize);

/// The furthest a cut may stop short of its start and still be that closed
/// contour, mm: twice the largest beam radius a laser is given, and some (KC13).
const SHORT_MAX: f64 = 2.0;

/// How near a move must pass a contour's start to run on through it (the
/// program rounds each point to 0.005 mm on its own).
const PASS_TOL: f64 = 0.004;

/// AL19: where a cut contour's moves pass the point it started at again with
/// more still to cut (an overlap): that point, the move it lies on, and how
/// far the moves run on past it. It started where its moves after PROFILE
/// start, or where the first of them ends when that is an arc (the lead-in's);
/// or at its `pierce`, with no lead-in: its moves after PROFILE then start a
/// little way along it (BL24).
fn ran_past(moves: &[Cut1], pierce: P) -> Option<(P, usize, f64)> {
    let len = |m: &Cut1| match m.2 {
        Some((c, ccw)) => sweep(m.0, m.1, c, ccw) * (m.0[0] - c[0]).hypot(m.0[1] - c[1]),
        None => (m.1[0] - m.0[0]).hypot(m.1[1] - m.0[1]),
    };
    let total: f64 = moves.iter().map(len).sum();
    let first = moves.first()?;
    let starts = [Some((pierce, 1)), Some((first.0, 0)), first.2.map(|_| (first.1, 1))];
    for (s, skip) in starts.into_iter().flatten() {
        for (m, mv) in moves.iter().enumerate().skip(skip) {
            let (a, b) = (mv.0, mv.1);
            // How far along this move it passes the start, 0..1.
            let t = match mv.2 {
                None => {
                    let d = [b[0] - a[0], b[1] - a[1]];
                    let l2 = d[0] * d[0] + d[1] * d[1];
                    if l2 < 1e-12 {
                        continue;
                    }
                    let q = [s[0] - a[0], s[1] - a[1]];
                    let t = (q[0] * d[0] + q[1] * d[1]) / l2;
                    if (q[0] * d[1] - q[1] * d[0]).abs() / l2.sqrt() > PASS_TOL || t <= 1e-9 || t > 1.0 + 1e-9 {
                        continue;
                    }
                    t
                }
                Some((c, ccw)) => {
                    let r = (a[0] - c[0]).hypot(a[1] - c[1]);
                    if ((s[0] - c[0]).hypot(s[1] - c[1]) - r).abs() > PASS_TOL {
                        continue;
                    }
                    let (whole, part) = (sweep(a, b, c, ccw), sweep(a, s, c, ccw));
                    if part * r <= PASS_TOL || part > whole + 1e-9 {
                        continue;
                    }
                    part / whole
                }
            };
            let rest = (1.0 - t) * len(mv) + moves[m + 1..].iter().map(len).sum::<f64>();
            // Back at the start with nothing more to cut: it closed there.
            if rest <= 0.01 || rest >= total / 2.0 {
                break;
            }
            return Some((s, m, rest));
        }
    }
    None
}

/// The angle an arc from `a` to `b` round `c` turns through, 0 to a full turn
/// (a whole one when they meet).
fn sweep(a: P, b: P, c: P, ccw: bool) -> f64 {
    let tau = std::f64::consts::TAU;
    let (a0, a1) = ((a[1] - c[1]).atan2(a[0] - c[0]), (b[1] - c[1]).atan2(b[0] - c[0]));
    let s = if ccw { (a1 - a0).rem_euclid(tau) } else { (a0 - a1).rem_euclid(tau) };
    if s < 1e-9 {
        tau
    } else {
        s
    }
}

/// Is `q` within the program's rounding of a straight of `path`?
fn near_path(q: P, path: &[P]) -> bool {
    path.windows(2).any(|w| crate::nest::seg_dist(q, w[0], w[1]) <= 0.0075)
}

fn rotate(p: P, deg: f64) -> P {
    let (s, c) = deg.to_radians().sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
}

/// A part from its contours, open lines cut through it and marking lines,
/// in the order `seq` the program made them; returns the geometry and the
/// shift that moves it to start at (0, 0).
/// A subprogram's contours split into the parts they make (BL92): every
/// closed contour that lies inside no bigger one is a part's outline, and
/// takes the contours, open lines and marks inside it (a mark outside every
/// outline goes with the nearest). With one such outline, the whole
/// subprogram is one part, as before. Each part's closed contours, open
/// lines, marks and their order, in the order the program cut the parts.
#[allow(clippy::type_complexity)]
fn split_parts(loops: &[Vec<P>], open: &[Vec<P>], marks: &[Vec<P>], seq: &[Piece]) -> Vec<(Vec<Vec<P>>, Vec<Vec<P>>, Vec<Vec<P>>, Vec<Piece>)> {
    let area: Vec<f64> = loops.iter().map(|l| crate::kerf::signed_area2(l).abs()).collect();
    let inside = |q: P, k: usize| crate::nest::point_in_poly(&loops[k], q);
    let top: Vec<usize> = (0..loops.len()).filter(|&i| !loops[i].is_empty() && !(0..loops.len()).any(|j| j != i && area[j] > area[i] && inside(loops[i][0], j))).collect();
    if top.len() < 2 {
        return vec![(loops.to_vec(), open.to_vec(), marks.to_vec(), seq.to_vec())];
    }
    let boxes: Vec<[f64; 4]> = top.iter().map(|&t| crate::nest::bbox_of(&loops[t])).collect();
    let gap = |q: P, b: &[f64; 4]| (b[0] - q[0]).max(q[0] - b[2]).max(0.0).hypot((b[1] - q[1]).max(q[1] - b[3]).max(0.0));
    let owner = |q: P| top.iter().position(|&t| inside(q, t)).unwrap_or_else(|| (0..top.len()).min_by(|&a, &b| gap(q, &boxes[a]).total_cmp(&gap(q, &boxes[b]))).unwrap_or(0));
    let of_loop: Vec<usize> = (0..loops.len()).map(|i| top.iter().position(|&t| t == i).unwrap_or_else(|| loops[i].first().map_or(0, |&q| owner(q)))).collect();
    let of_open: Vec<usize> = open.iter().map(|p| p.first().map_or(0, |&q| owner(q))).collect();
    let of_mark: Vec<usize> = marks.iter().map(|p| p.first().map_or(0, |&q| owner(q))).collect();
    let mut out: Vec<(Vec<Vec<P>>, Vec<Vec<P>>, Vec<Vec<P>>, Vec<Piece>)> = vec![Default::default(); top.len()];
    let (mut at_loop, mut at_open, mut at_mark) = (vec![0; loops.len()], vec![0; open.len()], vec![0; marks.len()]);
    for (i, l) in loops.iter().enumerate() {
        at_loop[i] = out[of_loop[i]].0.len();
        out[of_loop[i]].0.push(l.clone());
    }
    for (i, p) in open.iter().enumerate() {
        at_open[i] = out[of_open[i]].1.len();
        out[of_open[i]].1.push(p.clone());
    }
    for (i, p) in marks.iter().enumerate() {
        at_mark[i] = out[of_mark[i]].2.len();
        out[of_mark[i]].2.push(p.clone());
    }
    // Each part's order, and the parts in the order the program began them.
    let mut first = vec![usize::MAX; top.len()];
    for (n, p) in seq.iter().enumerate() {
        let (g, piece) = match *p {
            Piece::Loop(i) => (of_loop[i], Piece::Loop(at_loop[i])),
            Piece::Open(i) => (of_open[i], Piece::Open(at_open[i])),
            Piece::Mark(i) => (of_mark[i], Piece::Mark(at_mark[i])),
        };
        first[g] = first[g].min(n);
        out[g].3.push(piece);
    }
    let mut order: Vec<usize> = (0..top.len()).collect();
    order.sort_by_key(|&g| first[g]);
    order.into_iter().map(|g| std::mem::take(&mut out[g])).collect()
}

/// Whether two parts read from one subprogram are the same part, copies in
/// a block, alike to the thousandth once each sits at its own corner (BL92).
fn same_part(a: &CustomGeo, b: &CustomGeo) -> bool {
    fn round(v: serde_json::Value) -> serde_json::Value {
        match v {
            serde_json::Value::Number(n) => n.as_f64().map_or(serde_json::Value::Number(n), |f| serde_json::json!((f * 1e3).round() / 1e3)),
            serde_json::Value::Array(a) => serde_json::Value::Array(a.into_iter().map(round).collect()),
            serde_json::Value::Object(o) => serde_json::Value::Object(o.into_iter().map(|(k, v)| (k, round(v))).collect()),
            v => v,
        }
    }
    match (serde_json::to_value(a), serde_json::to_value(b)) {
        (Ok(x), Ok(y)) => round(x) == round(y),
        _ => false,
    }
}

fn part_geo(loops: &[Vec<P>], open: &[Vec<P>], marks: &[Vec<P>], seq: &[Piece]) -> Option<(CustomGeo, P)> {
    let oi = (0..loops.len()).max_by(|&a, &b| crate::kerf::signed_area2(&loops[a]).abs().total_cmp(&crate::kerf::signed_area2(&loops[b]).abs()))?;
    let o = &loops[oi];
    let [x0, y0, x1, y1] = crate::nest::bbox_of(o);
    let lo = [x0, y0];
    let sh = |l: &Vec<P>| l.iter().map(|q| [q[0] - lo[0], q[1] - lo[1]]).collect::<Vec<P>>();
    let outline = sh(o);
    let holes: Vec<Vec<P>> = loops.iter().enumerate().filter(|(k, _)| *k != oi).map(|(_, l)| sh(l)).collect();
    let fills = crate::dxf::triangulate(&outline);
    let hole_fills = holes.iter().flat_map(|h| crate::dxf::triangulate(h)).collect();
    let marks = marks.iter().map(sh).collect();
    let mut g = CustomGeo { outline, holes, fills, hole_fills, marks, texts: vec![], w: x1 - x0, h: y1 - y0, contours: vec![], hand_order: vec![], program_leads: vec![], program_ends: vec![], program_corners: vec![], program_end_joints: vec![], program_origin: None, program_splits: vec![], program_plain_ends: vec![], program_joints: vec![] };
    // Contour numbers as the part lists them: holes first, then marks and the
    // outline (CS1); open lines cut through after all of those.
    let mark_no = g.mark_numbers();
    let base = g.contour_list().len();
    let hole_no = |i: usize| (i != oi).then(|| if i < oi { i } else { i - 1 });
    if !open.is_empty() {
        // CS9: an open line the program cut through the part (a slit)
        // stays a line the part cuts.
        let mut list = g.contour_list();
        list.extend(open.iter().map(|p| Contour::new(sh(p), false, ContourState::Cut)));
        g.contours = list;
        g.apply_states();
    }
    // CO30: the part keeps the order the program cut it in, as its order set
    // by hand: its marks, open lines and holes as the program has them (the
    // outline is always last), so every copy cuts it the same way.
    let order: Vec<usize> = seq
        .iter()
        .filter_map(|p| match *p {
            Piece::Loop(i) => hole_no(i),
            Piece::Open(i) => Some(base + i),
            Piece::Mark(i) => mark_no.get(i).copied(),
        })
        .collect();
    if order.len() > 1 {
        g.hand_order = vec![order];
    }
    Some((g, lo))
}

/// Part names from the job sheet: CNCSub → PartRef.
pub fn xml_names(xml: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut rest = xml;
    while let Some(a) = rest.find("<SubPrg>") {
        let Some(b) = rest[a..].find("</SubPrg>") else { break };
        let blk = &rest[a..a + b];
        let tag = |t: &str| blk.find(&format!("<{t}>")).and_then(|s| blk[s + t.len() + 2..].find(&format!("</{t}>")).map(|e| blk[s + t.len() + 2..s + t.len() + 2 + e].trim().to_string()));
        if let (Some(sub), Some(r)) = (tag("CNCSub"), tag("PartRef")) {
            out.push((sub.to_uppercase(), r));
        }
        rest = &rest[a + b..];
    }
    out
}

fn xml_tag(xml: &str, t: &str) -> Option<String> {
    let s = xml.find(&format!("<{t}>"))? + t.len() + 2;
    let e = xml[s..].find(&format!("</{t}>"))? + s;
    Some(xml[s..e].trim().to_string())
}

/// Turn a program set (file name, text) and its optional XML into a nesting.
pub fn parse_set(files: &[(String, String)], xml: Option<&str>) -> Result<Imported, String> {
    let main = files.iter().find(|f| f.1.contains("INITNEST")).ok_or("no sheet program (INITNEST) in these files")?;
    let mut im = Imported { name: main.0.trim_end_matches(".SPF").trim_end_matches(".spf").to_string(), ..Default::default() };
    for l in main.1.lines().take(12) {
        let l = l.trim();
        if let Some(h) = l.strip_prefix(';') {
            let f: Vec<&str> = h.split(',').collect();
            if f.len() == 4 && f[1].trim().parse::<f64>().is_ok() {
                im.material = f[0].trim().to_string();
                im.sheet_w = f[1].trim().parse().unwrap_or(0.0);
                im.sheet_h = f[2].trim().parse().unwrap_or(0.0);
                im.thickness = f[3].trim().parse().unwrap_or(0.0);
            }
        }
    }
    // The gas lines of the header (GS2), before the nesting starts.
    for l in main.1.lines().map(str::trim).take_while(|l| !l.starts_with("INITNEST")) {
        if let Some(v) = l.strip_prefix(";IDGAS=") {
            im.gas.get_or_insert_with(Default::default).0 = v.trim().to_string();
        }
        if let Some(v) = l.strip_prefix(";NOMEGAS=") {
            im.gas.get_or_insert_with(Default::default).1 = v.trim().to_string();
        }
    }
    let names = xml.map(xml_names).unwrap_or_default();
    if let Some(x) = xml {
        let (id, name) = (xml_tag(x, "GasId"), xml_tag(x, "GasName"));
        if id.is_some() || name.is_some() {
            im.xml_gas = Some((id.unwrap_or_default(), name.unwrap_or_default()));
        }
        im.job = xml_tag(x, "JobName").unwrap_or_default();
        if let Some(n) = xml_tag(x, "NestingName") {
            im.name = n;
        }
    }
    let find = |sub: &str| files.iter().find(|f| f.0.to_uppercase().trim_end_matches(".SPF") == sub);
    // Subprogram → the parts it makes (part index, and the part's shift). A
    // subprogram called turned is the same parts, placed turned (BL81).
    let mut known: Vec<(String, Vec<(usize, P)>)> = vec![];
    let mut orig: (P, f64) = ([0.0, 0.0], 0.0);
    for l in main.1.lines() {
        let l = l.trim();
        if let Some(a) = inside(l, "ORIG(") {
            let v = nums(&a);
            orig = ([v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0)], v.get(2).copied().unwrap_or(0.0));
        } else if let Some(t) = l.strip_prefix("TRANS") {
            // With PS1 Z005 = 0 the post writes TRANS X.. Y.. then AROT Z..
            // instead of ORIG(x, y, angle) (NX6).
            let (x, y, _, _) = words(t);
            orig = ([x.unwrap_or(0.0), y.unwrap_or(0.0)], 0.0);
        } else if let Some(t) = l.strip_prefix("AROT") {
            if let Some(z) = t.split_whitespace().find_map(|w| w.strip_prefix('Z')).and_then(|v| v.trim_end_matches('.').parse::<f64>().ok()) {
                orig.1 = z;
            }
        } else if l.contains("CALL") {
            let Some(q) = l.find('"') else { continue };
            let call = l[q + 1..].trim_end_matches('"').to_string();
            let sub = call.rsplit("/_n_").next().unwrap_or("").trim_end_matches("_spf").trim_end_matches("_SPF").to_uppercase();
            let Some(f) = find(&sub) else {
                im.notes.push(format!("{sub}: subprogram not in the files"));
                continue;
            };
            let Sub { loops, open, marks, leads, ends, seq, corners, end_joints, splits, plain, joints } = read_sub(&f.1).map_err(|e| format!("{sub}: {e}. The set can't be opened as an editable nesting with that contour; cut it from the program as it is, or nest the part again from its drawing"))?;
            if loops.is_empty() {
                // A cut-off / free cut: an open path on the sheet; marks in
                // it are the sheet's own (BL87).
                let on_sheet = |p: &Vec<P>| -> Vec<P> { p.iter().map(|q| { let r = rotate(*q, orig.1); [r[0] + orig.0[0], r[1] + orig.0[1]] }).collect() };
                im.cuts.extend(open.iter().map(on_sheet));
                im.marks.extend(marks.iter().map(on_sheet));
                // BL91: and which part it was called after.
                if im.cut_after.is_none() {
                    im.cut_after = im.placed.len().checked_sub(1);
                }
                continue;
            }
            let made = match known.iter().find(|k| k.0 == sub) {
                Some(k) => k.1.clone(),
                None => {
                    // The XML's name for it; else the name the
                    // subprogram itself gives on its first line after
                    // INITPART (an XML can miss it: one for a nesting
                    // whose name has a dot calls every subprogram "1").
                    let name = names.iter().find(|n| n.0 == sub).map(|n| n.1.clone()).or_else(|| sub_title(&f.1)).unwrap_or_else(|| sub.clone());
                    // BL92: a subprogram can make several parts (a block of
                    // copies written as one): each is its own part, or the
                    // same part again where it is a copy.
                    let groups = split_parts(&loops, &open, &marks, &seq);
                    let one = groups.len() == 1;
                    let mut made: Vec<(usize, P)> = vec![];
                    for (gl, go, gm, gs) in &groups {
                        let Some((mut g, sh)) = part_geo(gl, go, gm, gs) else { continue };
                        // What the program said about this part's own moves.
                        let key = |q: &P| ((q[0] * 1e4).round() as i64, (q[1] * 1e4).round() as i64);
                        let on: std::collections::HashSet<(i64, i64)> = gl.iter().chain(go).chain(gm).flatten().map(key).collect();
                        let mine = |q: &P| one || on.contains(&key(q));
                        // AL18: each cut keeps the lead-in the program gave it.
                        let mv = |q: P| [q[0] - sh[0], q[1] - sh[1]];
                        let mv_out = |o: crate::dxf::ProgramLeadOut| crate::dxf::ProgramLeadOut { from: mv(o.from), to: mv(o.to), arc: o.arc.map(|(c, ccw)| (mv(c), ccw)) };
                        g.program_leads = leads
                            .iter()
                            .filter(|l| mine(&l.at))
                            .map(|l| crate::dxf::ProgramLead { at: mv(l.at), pierce: mv(l.pierce), arc: l.arc.map(|(a, c, ccw)| (mv(a), mv(c), ccw)), overlap: l.overlap, out: l.out.map(mv_out), out_end: l.out_end.map(mv_out) })
                            .collect();
                        // BL83: and where its moves end, so its arcs come back as it had them.
                        g.program_ends = ends.iter().filter(|q| mine(q)).map(|&q| mv(q)).collect();
                        g.program_ends.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
                        g.program_ends.dedup();
                        // BL28: and which of those ends it marked as sharp corners.
                        g.program_corners = corners.iter().filter(|q| mine(q)).map(|&q| mv(q)).collect();
                        g.program_corners.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
                        g.program_corners.dedup();
                        // BL78: and where it switched compensation off inside its
                        // marking strokes, as written.
                        g.program_splits = splits.iter().filter(|q| one || gm.iter().any(|m| near_path(**q, m))).map(|&q| mv(q)).collect();
                        g.program_plain_ends = plain.iter().filter(|q| one || gm.iter().any(|m| m.last() == Some(*q))).map(|&q| mv(q)).collect();
                        // BL90: and which contours it gave the end micro-joint.
                        g.program_end_joints = end_joints.iter().filter(|q| mine(q)).map(|&q| mv(q)).collect();
                        // BL96: and the micro-joints it left in them.
                        g.program_joints = joints.iter().filter(|j| mine(&j.from)).map(|j| j.map(mv)).collect();
                        // BL93: and where its subprogram's zero is, and where what
                        // it cut starts, when it makes only this part.
                        g.program_origin = one.then(|| {
                            let low = crate::blm::program_low_left(&f.1).unwrap_or([0.0, 0.0]);
                            [[-sh[0], -sh[1]], [low[0] - sh[0], low[1] - sh[1]]]
                        });
                        match made.iter().find(|m| same_part(&im.parts[m.0].2, &g)) {
                            Some(&(pi, _)) => made.push((pi, sh)),
                            None => {
                                im.parts.push((name.clone(), sub.clone(), g));
                                made.push((im.parts.len() - 1, sh));
                            }
                        }
                    }
                    if made.is_empty() {
                        continue;
                    }
                    known.push((sub.clone(), made.clone()));
                    made
                }
            };
            if made.len() > 1 {
                let low = rotate(crate::blm::program_low_left(&f.1).unwrap_or([0.0, 0.0]), orig.1);
                im.blocks.push((orig.0, [orig.0[0] + low[0], orig.0[1] + low[1]], (im.placed.len()..im.placed.len() + made.len()).collect()));
            }
            for (pi, shift) in made {
                let at = rotate(shift, orig.1);
                im.placed.push((pi, orig.0[0] + at[0], orig.0[1] + at[1], orig.1));
            }
        }
    }
    if im.placed.is_empty() {
        // The subprograms the sheet program calls, when none of them came
        // with it (a set copied without them).
        let missing: Vec<&str> = im.notes.iter().filter_map(|n| n.strip_suffix(": subprogram not in the files")).collect();
        if !missing.is_empty() {
            return Err(format!("none of the subprograms the sheet program calls are with it ({}): copy the whole set, every .SPF file, and open it again", missing.join(", ")));
        }
        return Err("no parts found in the sheet program".into());
    }
    // Called after the last part: last, as every sheet's cut-offs (BL86).
    if im.cut_after == Some(im.placed.len() - 1) {
        im.cut_after = None;
    }
    Ok(im)
}

/// The nesting names in a Lantek nesting export (.nxp). Expert's nesting
/// export (NX2–NX4) writes a text index — `G001 "<export>"`, `G002 <n>`, then per nesting a block
/// `N001 "<name>"` … `N025`, its parts `N100`–`N199`, remnants `N200`–`N299`,
/// `N300`, ending `N999` — and copies it as EXPORTNEST.NXP; the nestings'
/// own files are moved next to it.
pub fn nxp_nestings(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| l.trim_start().starts_with("N001"))
        .filter_map(|l| {
            let a = l.find('"')? + 1;
            let b = l[a..].find('"')? + a;
            Some(l[a..b].to_string())
        })
        .collect()
}

/// Lantek's own geometry / machining files start with `0 FILEMECLT <major>.<minor>`
/// (MF1; a file without that line counts
/// as version 7). Returns the version when the file has that line.
pub fn lantek_file_version(first_line: &str) -> Option<(u32, u32)> {
    let mut w = first_line.split_whitespace();
    if w.next()? != "0" || w.next()? != "FILEMECLT" {
        return None;
    }
    let mut v = w.next()?.split('.');
    let major = v.next()?.parse().ok()?;
    let minor = v.next().and_then(|m| m.parse().ok()).unwrap_or(0);
    Some((major, minor))
}

/// Versions above 7 are encrypted (MF2) with Lantek's own keys — this app
/// doesn't read those.
pub const LANTEK_PLAIN_MAX_MAJOR: u32 = 7;

pub fn lantek_encrypted(major: u32) -> bool {
    major > LANTEK_PLAIN_MAX_MAJOR
}

/// The message for a Lantek .mec / .chp file.
fn lantek_file_message(path: &std::path::Path, ver: Option<(u32, u32)>) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    // MF1, MF2: the parts of a Lantek .mec come in through Import drawings (MF4–MF15).
    let parts = "import its parts with Import drawings (Lantek .mec files, encrypted too)";
    match ver {
        Some((ma, mi)) if lantek_encrypted(ma) => format!(
            "{name} is a Lantek drawing/machining file (version {ma}.{mi}), which Lantek encrypts. It doesn't open as a nesting here: {parts}, or open the nesting's LC5 programs."
        ),
        Some((ma, mi)) => format!("{name} is an older Lantek file (version {ma}.{mi}). It doesn't open as a nesting here: {parts}, or open the nesting's LC5 programs."),
        None => format!("{name} is one of Lantek's own nesting files. It doesn't open as a nesting here: {parts}, or open the nesting's LC5 programs."),
    }
}

/// Read a nesting from a picked file: a .zip (with the .XML next to it), an
/// .XML (with its .zip), or a sheet .SPF (with the other .SPF files beside it).
pub fn open(path: &std::path::Path) -> Result<Imported, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let stem = path.with_extension("");
    let latin = |b: &[u8]| b.iter().map(|&c| c as char).collect::<String>();
    let sibling = |e: &[&str]| e.iter().map(|x| stem.with_extension(x)).find(|p| p.exists());
    // The Lantek version on the file's first line, from its first 200 bytes.
    let lantek_ver = || lantek_file_version(std::fs::read(path).ok().map(|b| latin(&b[..b.len().min(200)])).unwrap_or_default().lines().next().unwrap_or(""));
    if ext == "mec" || ext == "chp" || ext == "ret" {
        return Err(lantek_file_message(path, lantek_ver()));
    }
    if ext == "nxp" {
        // Open the first nesting of the export whose LC5 programs are beside it.
        let text = std::fs::read(path).map(|b| latin(&b)).map_err(|e| e.to_string())?;
        let names = nxp_nestings(&text);
        let dir = path.parent().ok_or("no folder")?;
        for n in &names {
            for e in ["zip", "ZIP", "XML", "xml", "SPF", "spf"] {
                let f = dir.join(format!("{n}.{e}"));
                if f.exists() {
                    let mut im = open(&f)?;
                    if names.len() > 1 {
                        im.notes.push(format!("the export lists {} nestings: {}", names.len(), names.join(", ")));
                    }
                    return Ok(im);
                }
            }
        }
        return Err(if names.is_empty() {
            "no nestings (N001 lines) in this .nxp".into()
        } else {
            format!("this export lists {} — open their LC5 programs (.zip / .XML), which aren't next to it", names.join(", "))
        });
    }
    let (files, xml): (Vec<(String, String)>, Option<String>) = match ext.as_str() {
        "zip" | "xml" => {
            let zip = if ext == "zip" { Some(path.to_path_buf()) } else { sibling(&["zip", "ZIP"]) };
            let zip = zip.ok_or("no .zip with the programs next to this .XML")?;
            let b = std::fs::read(&zip).map_err(|e| e.to_string())?;
            let files = read_zip(&b)?.into_iter().map(|(n, d)| (n, latin(&d))).collect();
            let xml = if ext == "xml" { std::fs::read(path).ok() } else { sibling(&["XML", "xml"]).and_then(|p| std::fs::read(p).ok()) };
            (files, xml.map(|b| String::from_utf8_lossy(&b).to_string()))
        }
        "spf" => {
            let dir = path.parent().ok_or("no folder")?;
            let files = std::fs::read_dir(dir)
                .map_err(|e| e.to_string())?
                .filter_map(|e| e.ok())
                .filter(|e| e.path().extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("spf")))
                .filter_map(|e| std::fs::read(e.path()).ok().map(|b| (e.file_name().to_string_lossy().to_string(), latin(&b))))
                .collect::<Vec<(String, String)>>();
            // The sheet program picked comes first, so it's the one opened
            // when the folder holds several sheets' programs.
            let picked = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let mut files = files;
            files.sort_by_key(|f| f.0 != picked);
            (files, sibling(&["XML", "xml"]).and_then(|p| std::fs::read(p).ok()).map(|b| String::from_utf8_lossy(&b).to_string()))
        }
        _ => {
            // A Lantek file under another name still says what it is.
            if let Some(v) = lantek_ver() {
                return Err(lantek_file_message(path, Some(v)));
            }
            return Err("pick a .zip, .XML or .SPF machine program, or a Lantek .nxp export".into());
        }
    };
    parse_set(&files, xml.as_deref())
}

#[cfg(test)]
mod progimport_tests {
    use super::*;

    #[test]
    fn big_arcs_are_rebuilt_within_the_drawing_tolerance() {
        // BL38: 5 degree steps would sit 0.95 mm off an R1000 arc.
        let v = arc_points([1000.0, 0.0], [0.0, 1000.0], [0.0, 0.0], true);
        for w in v.windows(2) {
            let half = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt() / 2.0;
            assert!(1000.0 - (1000.0f64.powi(2) - half * half).sqrt() <= crate::dxf::ARC_CHORD_ERR + 1e-9);
        }
    }

    #[test]
    fn reads_back_a_program_set_this_app_writes() {
        use crate::nest::{Part, Placed, Shape, SheetSpec};
        let parts = vec![Part { name: "BLANK".into(), shape: Shape::PlateHole, w: 100.0, h: 60.0, qty: 2, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let sheet = vec![Placed { part: 0, x: 10.0, y: 10.0, w: 100.0, h: 60.0, turns: 0, mirror: false, spin: Default::default() }, Placed { part: 0, x: 10.0, y: 80.0, w: 100.0, h: 60.0, turns: 0, mirror: false, spin: Default::default() }];
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 10.0, gap: 10.0, material: 1, thickness: 6.35, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let plan = crate::cnc::plan(&parts, &sheet, &spec);
        let cut = crate::cutoff::CutLine { pts: vec![[200.0, 0.0], [200.0, 500.0]], kind: crate::cutoff::CutKind::Remnant };
        let set = crate::blm::sheet_set(1, &parts, &sheet, &spec, &plan, &[cut], &[], &Default::default(), &crate::blm::BlmSettings::for_spec(&spec, "LC5", "J-1"), 1);
        // Through the zip, like the real files.
        let files: Vec<(String, String)> = read_zip(&crate::blm::zip(&set.spf)).unwrap().into_iter().map(|(n, d)| (n, String::from_utf8(d).unwrap())).collect();
        let im = parse_set(&files, Some(&set.xml)).unwrap();
        assert_eq!((im.sheet_w, im.sheet_h, im.thickness, im.material.as_str()), (1000.0, 500.0, 6.35, "STAINLESS"));
        assert_eq!(im.parts.len(), 1);
        assert_eq!(im.parts[0].0, "BLANK");
        let g = &im.parts[0].2;
        assert!((g.w - 100.0).abs() < 0.01 && (g.h - 60.0).abs() < 0.01, "{} x {}", g.w, g.h);
        assert_eq!(g.holes.len(), 1, "the plate's hole");
        assert_eq!(im.placed.len(), 2);
        assert!((im.placed[0].1 - 10.0).abs() < 0.01 && (im.placed[1].2 - 80.0).abs() < 0.01);
        assert_eq!(im.cuts.len(), 1);
        assert!(im.cuts[0].iter().all(|q| (q[0] - 200.0).abs() < 0.01));
    }

    #[test]
    fn reads_nxp_indexes_and_trans_arot_placements() {
        let nxp = "G001 \"EXPORT\" ;\nG002 1 ;\nN001 \"1234X38THXSAMPLE\" ;\nN002 \"J-1234-01\" ;\nN100 \"BLANK\" ;\nN199  ;\nN999  ;\nN001 \"SECOND\" ;\n";
        assert_eq!(nxp_nestings(nxp), vec!["1234X38THXSAMPLE", "SECOND"]);
        let main = ";ADILAS\n;STEEL,1000,500,3\nINITNEST\nTRANS X20 Y30\nAROT Z90\nCALL\"/_n_wks_dir/_n_sheet_wpd/_n_A701_spf\"\nENDNEST\n";
        let sub = "INITPART(1)\nNEXT_L(0,0,0,0,3)\nPROFILE\nG01 X10. Y0.\nG01 X10. Y5.\nG01 X0. Y5.\nLASTLINE(0,0,0,1,0.,5.,0.,0.,0,0)\nENDGEO\n";
        let im = parse_set(&[("A.SPF".into(), main.into()), ("A701.SPF".into(), sub.into())], None).unwrap();
        // A 10 x 5 part as written, called turned 90° from TRANS (BL81).
        let g = &im.parts[0].2;
        assert!((g.w - 10.0).abs() < 1e-6 && (g.h - 5.0).abs() < 1e-6, "{} x {}", g.w, g.h);
        assert_eq!(im.placed[0], (0, 20.0, 30.0, 90.0));
    }

    #[test]
    fn recognises_lantek_files_and_their_encryption() {
        assert_eq!(lantek_file_version("0 FILEMECLT 8.1"), Some((8, 1)));
        assert_eq!(lantek_file_version("0 FILEMECLT 8.00\r"), Some((8, 0)));
        assert_eq!(lantek_file_version("0 FILEMECLT 7.00"), Some((7, 0)));
        assert_eq!(lantek_file_version(";ADILAS"), None);
        assert!(lantek_encrypted(8) && !lantek_encrypted(7));
        // Lantek's own sample, when the install is on this PC.
        let f = std::path::Path::new(r"C:\Lantek\Expert\Samples\MEC\MECPART0.MEC");
        if f.exists() {
            let e = open(f).unwrap_err();
            assert!(e.contains("version 8.1") && e.contains("encrypts"), "{e}");
        }
    }

    #[test]
    fn arcs_come_back_round() {
        // Half circle radius 5 from (10,0) to (0,0) counter-clockwise around (5,0).
        let pts = arc_points([10.0, 0.0], [0.0, 0.0], [5.0, 0.0], true);
        assert!(pts.iter().all(|q| ((q[0] - 5.0).powi(2) + q[1].powi(2)).sqrt() - 5.0 < 1e-9));
        assert!(pts.iter().all(|q| q[1] >= -1e-9));
        assert_eq!(*pts.last().unwrap(), [0.0, 0.0]);
    }

    #[test]
    fn a_short_arc_read_from_a_program_is_written_back_as_an_arc() {
        // 9° of a 3 mm radius (0.46 long) between two straights.
        let t = "INITPART(1)\r\nNEXT_L(0,0,0,1,3)\r\nPROFILE\r\nG01 X45.725 Y0.\r\nG03 X46.185 Y0.02 I0.12 J3.\r\nG01 X46.185 Y20.\r\nLASTLINE(0,0,0,1,46.185,20.,0.,0.,0,0)\r\nENDGEO\r\n";
        let (loops, _, _) = parse_sub(t);
        let mut pts = loops[0].clone();
        pts.push(pts[0]);
        let moves = crate::blm::fit_moves(&pts);
        let near_centre = |c: P| (c[0] - 45.845).abs() < 0.05 && (c[1] - 3.0).abs() < 0.05;
        assert!(moves.iter().any(|m| matches!(*m, crate::blm::Move::Arc { center, .. } if near_centre(center))), "{moves:?}");
    }

    #[test]
    fn a_sliver_cut_near_its_pierce_stays_open() {
        // A 1° arc 0.03 long ends 0.03 from where it pierced: a cut left open,
        // not a contour, so no hole for the part's checks to trip on.
        let t = "INITPART(1)\r\nNEXT_L(181.565,122.745,1,2,3)\r\nPROFILE\r\nLASTLINE(0,0,0,3,181.565,122.745,181.535,122.755,-0.65,-1.675)\r\nENDGEO\r\n";
        let (loops, open, _) = parse_sub(t);
        assert_eq!((loops.len(), open.len()), (0, 1));
    }

    #[test]
    fn a_contour_ending_on_an_arc_or_without_a_lead_in_comes_back_whole() {
        // A slot whose round end is the LASTLINE (type 2, centre from + (0,-50)).
        let slot = "NEXT_L(100,0,0,2,3)\nPROFILE\nG01 X0 Y0\nG01 X0 Y100\nG01 X100 Y100\nLASTLINE(0,0,0,2,100,100,100,0,0,-50)\nENDGEO\n";
        let (loops, open, _) = parse_sub(slot);
        assert!(open.is_empty() && loops.len() == 1, "{loops:?} {open:?}");
        let w = loops[0].iter().map(|q| q[0]).fold(f64::MIN, f64::max);
        assert!((w - 150.0).abs() < 0.5, "round end reaches x = 150, got {w}");
        // No lead-in (BL24): G41 on a short move before PROFILE, back to the pierce point.
        let bare = "NEXT_L(0,0,0,2,3)\nG01 G41 X4 Y0\nPROFILE\nG01 X100 Y0\nG01 X100 Y50\nG01 X0 Y50\nLASTLINE(0,0,0,1,0,50,0,0,0,0)\nNEXT_L(40,20,1,2,3)\nG01 G42 X44 Y20\nPROFILE\nG01 X50 Y20\nG01 X50 Y30\nG01 X40 Y30\nLASTLINE(0,0,0,1,40,30,40,20,0,0)\nENDGEO\n";
        let (loops, open, _) = parse_sub(bare);
        assert!(open.is_empty() && loops.len() == 2, "{loops:?} {open:?}");
        let (g, _) = part_geo(&loops, &[], &[], &[]).unwrap();
        assert_eq!((g.w.round(), g.h.round(), g.holes.len()), (100.0, 50.0, 1));
    }

    #[test]
    fn a_slit_cut_through_a_part_stays_a_line_it_cuts_in_the_programs_order() {
        // CS9, CO30: the program cuts a slit (pierced at its start, one
        // move, BL85), then a hole, then the outline. The part keeps the slit
        // as an open line it cuts, and that order as its own.
        let sub = ("A701.SPF".to_string(), "INITPART(1)\nNEXT_L(20,10,0,1,3)\nPROFILE\nLASTLINE(0,0,0,1,20,10,60,10,0,0)\nNEXT_L(70,25,1,2,3)\nG01 G41 X72 Y25\nPROFILE\nG01 X80 Y25\nG01 X80 Y35\nG01 X72 Y35\nLASTLINE(0,0,0,1,72,35,72,25,0,0)\nNEXT_L(0,0,1,2,3)\nG01 G41 X4 Y0\nPROFILE\nG01 X100 Y0\nG01 X100 Y50\nG01 X0 Y50\nLASTLINE(0,0,0,1,0,50,0,0,0,0)\nENDGEO\n".to_string());
        let set = vec![("A.SPF".to_string(), ";ADILAS\r\n;STEEL,1000,500,3\r\nINITNEST\r\nORIG(10,10,0)\r\nN1 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_A701_spf\"\r\nENDNEST\r\n".to_string()), sub];
        let im = parse_set(&set, None).unwrap();
        let g = &im.parts[0].2;
        let list = g.contour_list();
        let open = crate::dxf::open_cuts(&list);
        assert_eq!(open.len(), 1, "{list:?}");
        assert_eq!(list[open[0]].pts, vec![[20.0, 10.0], [60.0, 10.0]]);
        assert_eq!(g.holes.len(), 1);
        assert_eq!(g.hand_order, vec![vec![open[0], 0]]);
        assert!(im.cuts.is_empty(), "the slit is the part's, not a free cut on the sheet");
    }

    #[test]
    fn a_marking_stroke_keeps_its_moves_before_profile() {
        // BL78: a mark switches compensation off on its first 4 mm, before
        // PROFILE; that piece is part of the line, not a lead-in. A second
        // stroke may run on from where the first ended, with no NEXT_L.
        let sub = "NEXT_L(0,0,0,0,9)\nG01 G40 X4. Y0.\nPROFILE\nG01 X10. Y0.\nLASTLINE(0,0,0,1,10.,0.,10.,5.,0,0)\nG01 G40 X10. Y7.5\nPROFILE\nLASTLINE(0,0,0,1,10.,7.5,10.,10.,0,0)\nENDGEO\n";
        let (_, _, marks) = parse_sub(sub);
        assert_eq!(marks, vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 5.0]], vec![[10.0, 5.0], [10.0, 10.0]]]);
    }

    #[test]
    fn a_stroke_run_on_from_where_the_last_started_starts_there() {
        // BL89: a G01 with no G40 straight after a marking stroke's LASTLINE
        // goes back to where that stroke started; the next stroke (no G40,
        // no PROFILE) starts there and doesn't take that move in.
        let sub = "NEXT_L(0,5,0,0,9)\nG01 G40 X0.5 Y5.5\nPROFILE\nG01 X1. Y6.\nG01 X4. Y6.\nLASTLINE(0,0,0,1,4.,6.,5.,5.,0,0)\nG01 X0. Y5.\nCORNER\nG01 X0. Y1.\nG01 X4. Y0.\nLASTLINE(0,0,0,1,4.,0.,5.,1.,0,0)\nENDGEO\n";
        let (_, _, marks) = parse_sub(sub);
        assert_eq!(marks, vec![vec![[0.0, 5.0], [1.0, 6.0], [4.0, 6.0], [5.0, 5.0]], vec![[0.0, 5.0], [0.0, 1.0], [4.0, 0.0], [5.0, 1.0]]]);
        // After a closed stroke the head is already there: the move with no
        // G40 is the next stroke's own first piece, split by PROFILE.
        let sub = "NEXT_L(0,0,0,0,9)\nG01 G40 X2. Y0.\nPROFILE\nG01 X4. Y0.\nG01 X4. Y4.\nLASTLINE(0,0,0,1,4.,4.,0.,0.,0,0)\nG01 X0. Y-2.\nPROFILE\nG01 X0. Y-4.\nLASTLINE(0,0,0,1,0.,-4.,3.,-4.,0,0)\nENDGEO\n";
        let (_, _, marks) = parse_sub(sub);
        assert_eq!(marks, vec![vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 0.0]], vec![[0.0, 0.0], [0.0, -4.0], [3.0, -4.0]]]);
    }

    #[test]
    fn reads_the_gas_the_sheet_program_and_its_xml_name() {
        // GS2: the header's ;IDGAS= / ;NOMEGAS= and the XML's GasId / GasName,
        // as written (empty for no gas); None without them.
        let sub = ("A701.SPF".to_string(), "NEXT_L(0,0,0,1,3)\nPROFILE\nG01 X10. Y0.\nG01 X10. Y5.\nG01 X0. Y5.\nLASTLINE(0,0,0,1,0.,5.,0.,0.,0,0)\nENDGEO\n".to_string());
        let set = |gas: &str| vec![("A.SPF".to_string(), format!(";ADILAS\r\n;STEEL,1000,500,12.7\r\n;IDMAT=0010\r\n;NOMEMAT=STEEL\r\n{gas};Postprocessor version 2.0.0\r\nINITNEST\r\nORIG(10,10,0)\r\nN1 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_A701_spf\"\r\nENDNEST\r\n")), sub.clone()];
        let xml = "<General>\r\n\t<GasId>5</GasId>\r\n\t<GasName>H2O</GasName>\r\n</General>\r\n";
        let pair = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        let im = parse_set(&set(";IDGAS=3\r\n;NOMEGAS=Oxygen\r\n"), Some(xml)).unwrap();
        assert_eq!((im.gas, im.xml_gas, im.thickness), (pair("3", "Oxygen"), pair("5", "H2O"), 12.7));
        let im = parse_set(&set(";IDGAS=\r\n;NOMEGAS=\r\n"), None).unwrap();
        assert_eq!((im.gas, im.xml_gas), (pair("", ""), None));
        let im = parse_set(&set(""), Some("<General></General>")).unwrap();
        assert_eq!((im.gas, im.xml_gas), (None, None));
    }

    #[test]
    fn a_subprogram_of_several_parts_opens_as_those_parts() {
        // BL92: one subprogram cutting two copies of a 50 x 50 square with a
        // 10 x 10 hole and a mark, then a 20 x 20 square: the copies are one
        // part placed twice, each where the program cut it, and the other
        // square its own part; each copy keeps its own hole and mark.
        let copy = |x: f64| format!(
            "NEXT_L({a},30,1,0,9)\nPROFILE\nLASTLINE(0,0,0,1,{a},30,{b},30,0,0)\nNEXT_L({c},20,1,2,3)\nPROFILE\nG01 X{d} Y20\nG01 X{d} Y30\nG01 X{c} Y30\nLASTLINE(0,0,0,1,{c},30,{c},20,0,0)\nNEXT_L({x},0,1,2,3)\nPROFILE\nG01 X{e} Y0\nG01 X{e} Y50\nG01 X{x} Y50\nLASTLINE(0,0,0,1,{x},50,{x},0,0,0)\n",
            a = x + 5.0, b = x + 15.0, c = x + 20.0, d = x + 30.0, e = x + 50.0
        );
        let sub = format!("INITPART(1)\n{}{}NEXT_L(200,0,1,2,3)\nPROFILE\nG01 X220 Y0\nG01 X220 Y20\nG01 X200 Y20\nLASTLINE(0,0,0,1,200,20,200,0,0,0)\nENDGEO\n", copy(0.0), copy(80.0));
        let set = vec![("A.SPF".to_string(), ";ADILAS\r\n;STEEL,1000,500,3\r\nINITNEST\r\nORIG(10,10,0)\r\nN1 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_A701_spf\"\r\nENDNEST\r\n".to_string()), ("A701.SPF".to_string(), sub)];
        let im = parse_set(&set, None).unwrap();
        assert_eq!(im.parts.len(), 2);
        assert_eq!(im.placed.iter().map(|p| (p.0, p.1, p.2)).collect::<Vec<_>>(), vec![(0, 10.0, 10.0), (0, 90.0, 10.0), (1, 210.0, 10.0)]);
        let g = &im.parts[0].2;
        assert_eq!((g.w, g.h, g.holes.len(), g.marks.len()), (50.0, 50.0, 1, 1));
        assert_eq!(im.parts[1].2.holes.len(), 0);
        // A set copied without its subprograms says so.
        let lone = vec![set[0].clone()];
        let e = parse_set(&lone, None).unwrap_err();
        assert!(e.contains("none of the subprograms") && e.contains("A701"), "{e}");
    }

    #[test]
    fn an_spf_picked_from_a_folder_opens_that_sheet() {
        let d = crate::testdir::TestDir::made("spf_pick");
        for (n, w) in [("A", 1000), ("B", 2000)] {
            std::fs::write(d.join(format!("{n}.SPF")), format!(";ADILAS\n;STEEL,{w},500,3\nINITNEST\nORIG(10,10,0)\nN1 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_{n}701_spf\"\nENDNEST\n")).unwrap();
            std::fs::write(d.join(format!("{n}701.SPF")), "NEXT_L(0,0,0,2,3)\nPROFILE\nG01 X50 Y0\nG01 X50 Y50\nG01 X0 Y50\nLASTLINE(0,0,0,1,0,50,0,0,0,0)\nENDGEO\n").unwrap();
        }
        for (n, w) in [("A", 1000.0), ("B", 2000.0)] {
            let im = open(&d.join(format!("{n}.SPF"))).unwrap();
            assert_eq!(im.sheet_w, w, "{n}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A made-up 200 × 100 plate's outline as the LC5 cuts it with a plain
    /// micro-joint gap on the bottom edge (0.5 mm, pierced again on its end)
    /// and one with a lead-in on the right edge (0.6 mm, pierced 6 mm out in
    /// the scrap), and a round hole with none.
    const JOINTED_PLATE: &str = "INITPART(1)\r\nNEXT_L(52.5,50.,0,2,1)\r\nG01 G41 X55. Y50.\r\nPROFILE\r\nG03 X45. Y50. I-5. J0.\r\nLASTLINE(0,0,0,3,45.,50.,55.,50.,5.,0.)\r\nNEXT_L(100.,107.,1,1,3)\r\nG01 G42 X100. Y100.\r\nPROFILE\r\nG01 X0. Y100.\r\nG01 X0. Y0.\r\nLASTLINE(1,0.,0.,1,0.,0.,120.,0.,0,0)\r\nNEXT_L(120.5,0.,1,1,3)\r\nPROFILE\r\nG01 G42 X200. Y0.\r\nLASTLINE(0,0.,0.6,1,200.,0.,200.,40.,0,0)\r\nNEXT_L(206.,40.6,1,1,3)\r\nG01 G42 X200. Y40.6\r\nPROFILE\r\nG01 X200. Y100.\r\nLASTLINE(0,0,0,1,200.,100.,100.,100.,0,0)\r\nENDGEO\r\n";

    #[test]
    fn a_contour_cut_in_pieces_round_micro_joints_is_read_as_one() {
        // BL96: the pieces between the gaps are one outline again, each gap
        // a joint: where the cut stopped, where it went on, where it pierced.
        let s = read_sub(JOINTED_PLATE).unwrap();
        assert_eq!((s.loops.len(), s.open.len()), (2, 0), "{s:?}");
        let outline = &s.loops[1];
        assert_eq!(outline[0], [100.0, 100.0], "it starts where its own lead-in put it");
        assert!((crate::kerf::signed_area2(outline).abs() / 2.0 - 20000.0).abs() < 1e-6, "the whole plate");
        let j = |from: P, to: P, pierce: P| ProgramJoint { from, to, pierce, out: None };
        assert_eq!(s.joints, vec![j([120.0, 0.0], [120.5, 0.0], [120.5, 0.0]), j([200.0, 40.0], [200.0, 40.6], [206.0, 40.6])]);
        assert!(!s.joints[0].has_lead() && s.joints[1].has_lead());
        // The lead-in is the outline's own, as the program cut it.
        assert_eq!(s.leads[1].pierce, [100.0, 107.0]);
        // No end micro-joint: the plain gap's LASTLINE(1,…) isn't one.
        assert!(s.end_joints.is_empty(), "{:?}", s.end_joints);
    }

    #[test]
    fn an_overlap_with_no_lead_in_is_read_from_the_pierce() {
        // AL19: pierced on the contour, the word goes on a 4 mm move (BL24)
        // and the cut runs on 0.5 mm past the pierce.
        let t = "INITPART(1)\r\nNEXT_L(0.,0.,0,1,3)\r\nG01 G42 X4. Y0.\r\nPROFILE\r\nG01 X100. Y0.\r\nCORNER\r\nG01 X100. Y50.\r\nCORNER\r\nG01 X0. Y50.\r\nCORNER\r\nG01 X0. Y0.\r\nCORNER\r\nLASTLINE(0,0,0,1,0.,0.,0.5,0.,0,0)\r\nENDGEO\r\n";
        let s = read_sub(t).unwrap();
        assert_eq!((s.loops.len(), s.open.len(), s.leads.len()), (1, 0, 1), "{s:?}");
        assert_eq!((s.loops[0][0], s.leads[0].at, s.leads[0].pierce), ([0.0, 0.0], [0.0, 0.0], [0.0, 0.0]));
        assert!((s.leads[0].overlap - 0.5).abs() < 1e-9, "{:?}", s.leads[0]);
    }

    #[test]
    fn a_cut_that_stops_short_of_its_start_is_read_closed_with_its_lead_out() {
        // AL19: system compensation ends the cut 1 mm short (KC13), and the
        // lead-out leaves from there.
        let t = "INITPART(1)\r\nNEXT_L(50.,-3.,0,1,3)\r\nG01 X50. Y0.\r\nPROFILE\r\nCORNER\r\nG01 X100. Y0.\r\nG01 X100. Y50.\r\nG01 X0. Y50.\r\nG01 X0. Y0.\r\nLASTLINE(0,0,0,1,0.,0.,49.,0.,0,0)\r\nCORNER\r\nLASTLINE(0,0,0,1,49.,0.,49.,-2.,0,0)\r\nENDGEO\r\n";
        let s = read_sub(t).unwrap();
        assert_eq!((s.loops.len(), s.open.len(), s.leads.len()), (1, 0, 1), "{s:?}");
        assert!((crate::kerf::signed_area2(&s.loops[0]).abs() / 2.0 - 5000.0).abs() < 1e-6);
        assert!((s.leads[0].overlap + 1.0).abs() < 1e-9, "{:?}", s.leads[0]);
        assert_eq!(s.leads[0].out.map(|o| (o.from, o.to)), Some(([49.0, 0.0], [49.0, -2.0])));
    }

    #[test]
    fn a_tiny_hole_that_stops_short_closes_and_a_slit_with_near_ends_stays_open() {
        // AL19: a 2 x 2 hole stopped 1 mm short, its lead-out leaving there:
        // 7 mm of cut is a closed hole all the same.
        let t = "INITPART(1)\r\nNEXT_L(1.,1.,0,1,3)\r\nG01 X1. Y0.\r\nPROFILE\r\nCORNER\r\nG01 X2. Y0.\r\nG01 X2. Y2.\r\nG01 X0. Y2.\r\nLASTLINE(0,0,0,1,0.,2.,0.,0.,0,0)\r\nLASTLINE(0,0,0,1,0.,0.,0.5,0.5,0,0)\r\nENDGEO\r\n";
        let s = read_sub(t).unwrap();
        assert_eq!((s.loops.len(), s.open.len(), s.leads.len()), (1, 0, 1), "{s:?}");
        assert!((crate::kerf::signed_area2(&s.loops[0]).abs() / 2.0 - 4.0).abs() < 1e-6, "{s:?}");
        assert!((s.leads[0].overlap + 1.0).abs() < 1e-9, "{:?}", s.leads[0]);
        // A slit round three sides and most of the fourth, its ends 1 mm
        // apart, with no lead-out: it isn't a hole.
        let t = "INITPART(1)\r\nNEXT_L(50.,0.,0,1,3)\r\nPROFILE\r\nG01 X100. Y0.\r\nG01 X100. Y50.\r\nG01 X0. Y50.\r\nG01 X0. Y0.\r\nLASTLINE(0,0,0,1,0.,0.,49.,0.,0,0)\r\nENDGEO\r\n";
        let s = read_sub(t).unwrap();
        assert_eq!((s.loops.len(), s.open.len()), (0, 1), "{s:?}");
    }

    #[test]
    fn a_round_hole_that_stops_short_ends_again_where_its_lead_out_leaves() {
        // AL19: a hole of radius 1 cut three quarters round: what is left is
        // measured along the circle, or the lead-out no longer meets the cut.
        let t = "INITPART(1)\r\nNEXT_L(0.,0.,0,1,3)\r\nG01 X1. Y0.\r\nPROFILE\r\nG03 X-1. Y0. I-1. J0.\r\nLASTLINE(0,0,0,3,-1.,0.,0.,-1.,1.,0.)\r\nLASTLINE(0,0,0,1,0.,-1.,0.,-0.5,0,0)\r\nENDGEO\r\n";
        let s = read_sub(t).unwrap();
        assert_eq!((s.loops.len(), s.open.len(), s.leads.len()), (1, 0, 1), "{s:?}");
        let lp = &s.loops[0];
        let per: f64 = (0..lp.len()).map(|k| dist(lp[k], lp[(k + 1) % lp.len()])).sum();
        let end = crate::cnc::point_at(lp, per + s.leads[0].overlap);
        assert!(dist(end, [0.0, -1.0]) < 0.01, "ends at {end:?}, {} short", -s.leads[0].overlap);
    }

    #[test]
    fn a_cut_that_stops_short_closes_where_it_started_not_at_a_near_pierce() {
        // AL19: a shallow lead-in pierced between the cut's end and its start
        // isn't part of the hole.
        let t = "INITPART(1)\r\nNEXT_L(0.55,0.075,0,1,3)\r\nG01 X1. Y0.\r\nPROFILE\r\nG01 X2. Y0.\r\nG01 X2. Y2.\r\nG01 X-1. Y2.\r\nG01 X-1. Y0.\r\nLASTLINE(0,0,0,1,-1.,0.,0.,0.,0,0)\r\nLASTLINE(0,0,0,1,0.,0.,0.5,0.5,0,0)\r\nENDGEO\r\n";
        let s = read_sub(t).unwrap();
        assert_eq!((s.loops.len(), s.leads.len()), (1, 1), "{s:?}");
        assert_eq!((s.loops[0][0], s.leads[0].pierce), ([1.0, 0.0], [0.55, 0.075]));
        assert!((s.leads[0].overlap + 1.0).abs() < 1e-9, "{:?}", s.leads[0]);
        // Pierced on the contour (BL24), it does close at the pierce.
        let t = t.replace("0.55,0.075", "0.55,0.");
        let s = read_sub(&t).unwrap();
        assert_eq!(s.loops[0][0], [0.55, 0.0], "{s:?}");
    }

    #[test]
    fn a_closing_joints_lead_out_isnt_taken_for_the_way_to_the_pierce() {
        // BL96, MJ5: 2 mm out before a 0.5 mm gap, then the contour's own
        // pierce 5 mm out: the lead-out points nearly at it.
        let t = "INITPART(1)\r\nNEXT_L(50.5,-5.,0,1,3)\r\nG01 G42 X50.5 Y0.\r\nPROFILE\r\nCORNER\r\nG01 X100. Y0.\r\nG01 X100. Y50.\r\nG01 X0. Y50.\r\nG01 X0. Y0.\r\nG01 X50. Y0.\r\nCORNER\r\nLASTLINE(0,0.,2.062,1,50.,0.,50.,-2.,0,0)\r\nENDGEO\r\n";
        let s = read_sub(t).unwrap();
        assert_eq!(s.joints, vec![ProgramJoint { from: [50.0, 0.0], to: [50.5, 0.0], pierce: [50.5, -5.0], out: Some([50.0, -2.0]) }]);
        assert!((crate::kerf::signed_area2(&s.loops[0]).abs() / 2.0 - 5000.0).abs() < 1e-6, "{s:?}");
    }

    #[test]
    fn a_micro_joint_on_an_arc_is_read_along_the_arc() {
        // BL96: a disc cut as two half circles, stopped 1 mm short on the
        // second one: the gap goes on round the circle.
        let r = 50.0f64;
        let th = std::f64::consts::PI + 1.0 / r; // 1 mm short of the left point
        let (gx, gy) = (100.0 + r * th.cos(), 50.0 + r * th.sin());
        let disc = format!("INITPART(1)\r\nNEXT_L(100.,107.,0,1,3)\r\nG01 G42 X100. Y100.\r\nPROFILE\r\nG02 X100. Y0. I0. J-50.\r\nLASTLINE(0,0.,1.,2,100.,0.,{gx:.3},{gy:.3},0.,50.)\r\nNEXT_L(50.,50.,1,1,3)\r\nG01 G42 X50. Y50.\r\nPROFILE\r\nLASTLINE(0,0,0,2,50.,50.,100.,100.,50.,0.)\r\nENDGEO\r\n");
        let s = read_sub(&disc).unwrap();
        assert_eq!((s.loops.len(), s.open.len(), s.joints.len()), (1, 0, 1), "{s:?}");
        // Every point of the rebuilt circle is on it, the gap's too.
        for q in &s.loops[0] {
            assert!(((q[0] - 100.0).hypot(q[1] - 50.0) - r).abs() < 0.01, "{q:?} off the circle");
        }
        assert_eq!(s.joints[0].to, [50.0, 50.0]);
    }

    #[test]
    fn a_contour_whose_last_piece_stops_before_its_start_closes_on_a_joint() {
        // BL96: the joint where the contour starts (as this app writes it,
        // MJ5): the contour begins at the gap's end with its lead-in and its
        // last piece stops 0.6 mm before it.
        let t = "INITPART(1)\r\nNEXT_L(206.,40.6,0,1,3)\r\nG01 G42 X200. Y40.6\r\nPROFILE\r\nG01 X200. Y100.\r\nG01 X0. Y100.\r\nG01 X0. Y0.\r\nG01 X200. Y0.\r\nLASTLINE(0,0.,0.6,1,200.,0.,200.,40.,0,0)\r\nENDGEO\r\n";
        let s = read_sub(t).unwrap();
        assert_eq!((s.loops.len(), s.open.len()), (1, 0), "{s:?}");
        assert_eq!(s.loops[0][0], [200.0, 40.6]);
        assert_eq!(s.joints, vec![ProgramJoint { from: [200.0, 40.0], to: [200.0, 40.6], pierce: [206.0, 40.6], out: None }]);
    }

    #[test]
    fn a_micro_joint_that_cant_be_read_back_is_refused_saying_where() {
        // BL96: a cut that stops before a gap and goes on 676 mm away, or
        // round a corner, isn't a joint in one contour: the set is refused
        // rather than opened with the part in loose pieces.
        let far = "INITPART(1)\r\nNEXT_L(-5.,0.,0,1,3)\r\nG01 G42 X0. Y0.\r\nPROFILE\r\nG01 X0. Y700.\r\nLASTLINE(1,0.,0.,1,0.,700.,400.,700.,0,0)\r\nNEXT_L(400.,24.,1,1,3)\r\nPROFILE\r\nG01 G42 X400. Y0.\r\nLASTLINE(0,0,0,1,400.,0.,0.,0.,0,0)\r\nENDGEO\r\n";
        let e = read_sub(far).unwrap_err();
        assert!(e.contains("X400 Y700") && e.contains("micro-joint") && e.contains("676.0 mm away"), "{e}");
        let corner = JOINTED_PLATE.replace("NEXT_L(206.,40.6,1,1,3)\r\nG01 G42 X200. Y40.6", "NEXT_L(205.6,46.,1,1,3)\r\nG01 G42 X199.6 Y40.4");
        let e = read_sub(&corner).unwrap_err();
        assert!(e.contains("X200 Y40") && e.contains("not along the contour"), "{e}");
        // Through the whole set: the subprogram is named.
        let sheet = "INITNEST\r\nORIG(10,10,0)\r\nN1 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_DEMOFAR701_spf\"\r\nENDNEST\r\n";
        let e = parse_set(&[("DEMOFAR.SPF".into(), sheet.into()), ("DEMOFAR701.SPF".into(), far.into())], None).unwrap_err();
        assert!(e.starts_with("DEMOFAR701: the cut stops at X400 Y700") && e.contains("can't be opened"), "{e}");
    }
}
