//! Programs for the BLM LC5 (Siemens 840D) the way Lantek's BLM post writes
//! them (the "ADIGE (Laser Siemens 840D)" post, settings in
//! MchFiles\PstAdi06.PS1 / .CF1). Per sheet it writes:
//!
//! * `<NEST>.SPF` — the sheet: header (material, sheet size, R-parameters),
//!   `INITNEST`, then per part `ORIG(x,y,angle)` + `N<k> CALL"…_<SUB>_spf"`,
//!   `ENDNEST`, `RET`;
//! * `<NEST>7nn.SPF` — one subprogram per part: `INITPART(1)`, per contour
//!   `NEXT_L(…)`, lead-in, `PROFILE`, the moves (`CORNER` at sharp corners),
//!   `LASTLINE(…)` for the last move, `ENDGEO`, the pre-cut retry loop,
//!   `ENDPART`, `RET`;
//! * `<NEST>LIS.SPF` — the list of the SPF files;
//! * `<NEST>.XML` — the job sheet for the machine (BLM's Italian tags);
//! * `<NEST>.zip` — the SPF files zipped (the post calls an external zip tool; BL1).
//!
//! Lines end in CR LF. See MECHANICS.md "BLM LC5 programs".

use crate::cnc::{Made, SheetPlan};
use crate::nest::{Part, Placed, SheetSpec, P};
use std::fmt::Write as _;

/// Subprogram numbers start here: `<name>` + (700 + part number)
/// (BL3).
pub const SUB_BASE: usize = 700;
/// The post warns above this many subprograms (PS1 Z027).
pub const MAX_SUBPROGRAMS: usize = 96;
/// CORNER is written where the angle between two moves is at most this
/// (PstAdi06.PS1 Z043 "valore dell'angolo massimo su cui inserire il
/// comando"; BL5).
pub const CORNER_MAX_ANGLE_DEG: f64 = 119.9;
/// NEXT_L codes (BL22): marks are written at quality 9 with pierce 0; a cut
/// contour at its own quality with the table's pierce mode for it, or pierce
/// 2 when the table gives none (the example program's code). Cut-off lines
/// keep pierce 2 at quality 3, also in the XML's <Taglio>/<Foratura> flags (BL23).
pub const QUALITY_CUT: usize = 3;
pub const QUALITY_MARK: usize = 9;
pub const PIERCE_CUT: usize = 2;
pub const PIERCE_MARK: usize = 0;
/// Points must lie this close to a circle to be written as one arc (mm) —
/// the machine tolerance of the LC5's post library (PstAdi06.CF1 A005).
pub const ARC_TOL: f64 = 0.005;
/// Largest radius written as an arc; flatter runs stay straight moves (mm).
pub const ARC_MAX_R: f64 = 5000.0;
/// Largest turn between two moves inside an arc (degrees); sharper is a
/// corner, not a curve (a square's corners also lie on a circle).
pub const ARC_MAX_STEP_DEG: f64 = 30.0;
/// Fewest moves an arc must replace.
pub const ARC_MIN_MOVES: usize = 3;

/// How far a move between two fitted points may sit from the arc that
/// replaces it (BL38): a drawing's curves are split within ARC_CHORD_ERR, so a
/// true arc's pieces reach that, plus the fit's usual point tolerance. Fixed:
/// a post library's looser tolerance must not loosen this limit too.
pub const ARC_SPAN_TOL: f64 = crate::dxf::ARC_CHORD_ERR + ARC_TOL;
/// Sheet-trim overruns (PstAdi06.PS1 Z039 "fuoriuscita in negativo" and
/// Z040 "in positivo", 10 mm each here; Z038 = 1 turns the trim on). Used by
/// the post's trim writer per sheet edge (BL12; see final_cut_sub).
pub const TRIM_NEG: f64 = 10.0;
pub const TRIM_POS: f64 = 10.0;
/// The trim cut stops this far before the far edge, then HD_DWN_OFF
/// (BL13).
pub const TRIM_STOP_BEFORE_END: f64 = 10.0;
/// How close to the sheet's low edges (x or y = 0) a trim end counts as on
/// that edge (mm; the high edges are "at or past the sheet size").
pub const TRIM_EDGE_TOL: f64 = 0.5;
/// How far a straight cut-off runs past each sheet edge it starts or ends
/// on, and an L's leg past the cut it stops at (BL84), mm.
pub const CUT_OFF_PAST: f64 = 0.02;

/// A contour without a lead-in: how far along its first straight move the
/// compensation word's own move runs before `PROFILE` (PS1 Z028; BL24).
pub const NO_LEAD_COMP_RUN: f64 = 4.0;

/// The BLM post's settings this writer uses, read from the post's own files
/// in the install (MchFiles\PstAdi06.PS1 / .CF1); the constants above when
/// the files aren't there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdiParams {
    /// Z039 / Z040.
    pub trim_neg: f64,
    pub trim_pos: f64,
    /// Z043.
    pub corner_deg: f64,
    /// CF1 A005.
    pub arc_tol: f64,
    /// Z028.
    pub no_lead_run: f64,
    /// CF1 A005 again, as the step a subprogram's coordinates are rounded
    /// to (BL82); 0 without the post's files: three decimals only.
    pub grid: f64,
}

impl Default for AdiParams {
    fn default() -> Self {
        AdiParams { trim_neg: TRIM_NEG, trim_pos: TRIM_POS, corner_deg: CORNER_MAX_ANGLE_DEG, arc_tol: ARC_TOL, no_lead_run: NO_LEAD_COMP_RUN, grid: 0.0 }
    }
}

/// The value of a `Kxxx value ; comment` line.
fn setting(text: &str, key: &str) -> Option<f64> {
    text.lines().find(|l| l.split_whitespace().next() == Some(key)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.trim_matches('"').parse().ok())
}

impl AdiParams {
    pub fn parse(ps1: &str, cf1: &str) -> Self {
        let d = AdiParams::default();
        AdiParams {
            trim_neg: setting(ps1, "Z039").unwrap_or(d.trim_neg),
            trim_pos: setting(ps1, "Z040").unwrap_or(d.trim_pos),
            corner_deg: setting(ps1, "Z043").unwrap_or(d.corner_deg),
            arc_tol: setting(cf1, "A005").filter(|v| *v > 0.0).unwrap_or(d.arc_tol),
            no_lead_run: setting(ps1, "Z028").unwrap_or(d.no_lead_run),
            grid: setting(cf1, "A005").filter(|v| *v > 0.0).unwrap_or(d.grid),
        }
    }
}

static ADI: std::sync::RwLock<Option<AdiParams>> = std::sync::RwLock::new(None);

/// The active machine's post settings (set from Settings → Machines); the
/// built-in values until a machine sets them.
pub fn adi() -> AdiParams {
    ADI.read().ok().and_then(|g| *g).unwrap_or_default()
}

pub fn set_adi(p: AdiParams) {
    if let Ok(mut g) = ADI.write() {
        *g = Some(p);
    }
}

impl AdiParams {
    /// Read from a post's .PS1 and .CF1 files (either may be missing).
    pub fn from_files(ps1: &str, cf1: &str) -> Self {
        let rd = |f: &str| if f.is_empty() { String::new() } else { std::fs::read(f).map(|b| b.iter().map(|&c| c as char).collect::<String>()).unwrap_or_default() };
        AdiParams::parse(&rd(ps1), &rd(cf1))
    }
}
/// Name of the cut-off subprogram's part (example: <PartRef>FINAL_CUT).
pub const FINAL_CUT: &str = "FINAL_CUT";
/// Post version written in the header ("Postprocessor version 2.0.0").
pub const POST_VERSION: &str = "2.0.0";
/// Program folder on the control the CALLs point to.
pub const SHEET_DIR: &str = "/_n_wks_dir/_n_sheet_wpd/_n_";

/// What the XML needs that the nesting doesn't know.
#[derive(Clone, Debug, PartialEq)]
pub struct BlmSettings {
    /// Write BLM LC5 programs instead of plain G-code.
    pub on: bool,
    pub machine: String,
    pub job: String,
    pub mat_name: String,
    pub mat_id: String,
    pub gas_id: u32,
    pub gas_name: String,
}

impl BlmSettings {
    /// Settings for a machine before a job is open (on for an LC5 / BLM).
    pub fn for_machine(machine: &str) -> Self {
        let m = machine.to_uppercase();
        let (mat_name, mat_id) = crate::engine::material::default_program(1);
        BlmSettings { on: m.contains("LC5") || m.contains("BLM"), machine: machine.to_string(), job: String::new(), mat_name, mat_id, gas_id: 1, gas_name: "Nitrogen".into() }
    }

    pub fn for_spec(spec: &SheetSpec, machine: &str, job: &str) -> Self {
        // MA25: the material's name and code in programs, its own or its
        // standard's (STEEL 0010 for a number not in the list, JOB-86).
        let (mat_name, mat_id) = crate::engine::material::program(spec.material);
        let blm = machine.to_uppercase().contains("LC5") || machine.to_uppercase().contains("BLM");
        // The job's gas, as the LC5 names it (GS10, GS2); a job without one takes the
        // machine's in `engine::blm_for` (GS11), nitrogen until then, as for
        // a machine with no job open.
        let g = spec.gas.unwrap_or(crate::gas::Gas::Nitrogen);
        BlmSettings { on: blm, machine: machine.to_string(), job: job.to_string(), mat_name, mat_id, gas_id: g.number(), gas_name: g.program_name().into() }
    }
}

/// A number the way the post writes coordinates: up to 3
/// decimals, trailing zeros dropped, a whole number keeps its point ("12.").
pub fn coord(v: f64) -> String {
    let s = plain(v);
    if s.contains('.') {
        s
    } else {
        format!("{s}.")
    }
}

/// A number the way ORIG and the header write it (3 decimals,
/// trailing zeros dropped, no point for whole numbers).
pub fn plain(v: f64) -> String {
    let v = if v.abs() < 0.0005 { 0.0 } else { v };
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}

/// The nesting's name: job letters and digits, "X", sheet number.
pub fn nest_name(job: &str, sheet_no: usize) -> String {
    let j: String = job.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase();
    format!("{}X{}", if j.is_empty() { "JOB".into() } else { j }, sheet_no)
}

/// A subprogram's name (BL3): the nesting name up to the first
/// ".", cut to 5 characters when it is 6–8 long, then 700 + part number.
pub fn sub_name(nest: &str, k: usize) -> String {
    let mut base: String = nest.split('.').next().unwrap_or("").to_string();
    if (6..=8).contains(&base.chars().count()) {
        base = base.chars().take(5).collect();
    }
    format!("{base}{}", SUB_BASE + k)
}

fn turn_deg(a: P, b: P, c: P) -> f64 {
    let u = [b[0] - a[0], b[1] - a[1]];
    let v = [c[0] - b[0], c[1] - b[1]];
    let (lu, lv) = ((u[0] * u[0] + u[1] * u[1]).sqrt(), (v[0] * v[0] + v[1] * v[1]).sqrt());
    if lu < 1e-9 || lv < 1e-9 {
        return 0.0;
    }
    ((u[0] * v[0] + u[1] * v[1]) / (lu * lv)).clamp(-1.0, 1.0).acos().to_degrees()
}

/// The post library only flags a corner whose interior angle is under 90°
/// plus this (A028, BL28).
pub const CORNER_FLAG_DEG: f64 = 90.1;

/// Is a join sharp enough for CORNER (BL28)? `u` is the direction the
/// path arrives in, `v` the one it leaves in; the interior angle (180° for a
/// straight run, 90° square, 0° a reversal) must be under both Z043 and
/// the post library's 90.1°.
fn is_corner_dirs(u: P, v: P) -> bool {
    let interior = 180.0 - turn_deg([0.0, 0.0], u, [u[0] + v[0], u[1] + v[1]]);
    interior < adi().corner_deg.min(CORNER_FLAG_DEG)
}

/// The direction a move leaves `from` in, and arrives at its end in.
fn move_dirs(from: P, m: &Move) -> (P, P) {
    match *m {
        Move::Line(p) => {
            let d = [p[0] - from[0], p[1] - from[1]];
            (d, d)
        }
        Move::Arc { to, center, ccw } => {
            // Square to the radius, turning the arc's way.
            let tan = |q: P| {
                let r = [q[0] - center[0], q[1] - center[1]];
                if ccw { [-r[1], r[0]] } else { [r[1], -r[0]] }
            };
            (tan(from), tan(to))
        }
    }
}

/// One move of a path: a straight move, or an arc to `to` around `center`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Move {
    Line(P),
    Arc { to: P, center: P, ccw: bool },
}

fn cross(a: P, b: P, c: P) -> f64 {
    (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
}

/// How much longer than the pieces between them an arc's first and last
/// pieces may be: a curve is drawn in even pieces, and only where a start or
/// a lead cuts one is it shorter (BL38). A straight before or after a curve
/// is not part of it, even where it happens to lie close to some circle.
const ARC_END_PIECE_RATIO: f64 = 1.5;

/// Does the run pts[i..=j] lie on one circle, turning one way? Returns the
/// circle's centre and the turning direction. `tol` is how close the points
/// must lie to the circle (the post's own tolerance, at most ARC_TOL).
fn arc_fit(pts: &[P], i: usize, j: usize, tol: f64) -> Option<(P, bool)> {
    let piece = |k: usize| (pts[k + 1][0] - pts[k][0]).hypot(pts[k + 1][1] - pts[k][1]);
    let inner = (i + 1..j - 1).map(piece).fold(0.0, f64::max);
    if j >= i + 3 && (piece(i) > inner * ARC_END_PIECE_RATIO || piece(j - 1) > inner * ARC_END_PIECE_RATIO) {
        return None;
    }
    let (c, r) = crate::partview::circle_through(pts[i], pts[(i + j) / 2], pts[j])?;
    if r > ARC_MAX_R {
        return None;
    }
    let ccw = cross(pts[i], pts[i + 1], pts[i + 2]) > 0.0;
    for k in i..=j {
        let d = ((pts[k][0] - c[0]).powi(2) + (pts[k][1] - c[1]).powi(2)).sqrt();
        // A post library may ask for tighter than ARC_TOL, never looser: BL38's
        // limit holds only with the ends this close to the circle.
        if (d - r).abs() > tol {
            return None;
        }
        if k + 2 <= j && (cross(pts[k], pts[k + 1], pts[k + 2]) > 0.0) != ccw {
            return None;
        }
        if k + 2 <= j && turn_deg(pts[k], pts[k + 1], pts[k + 2]) > ARC_MAX_STEP_DEG {
            return None;
        }
        // BL38: the points can all lie on a circle while a long straight between
        // them runs far from it (an edge between two small rounded corners).
        // A straight move is nearest the centre at its middle, furthest at its
        // ends, which the test above has already held to the circle.
        if k < j {
            let mid = [(pts[k][0] + pts[k + 1][0]) / 2.0, (pts[k][1] + pts[k + 1][1]) / 2.0];
            if r - (mid[0] - c[0]).hypot(mid[1] - c[1]) > ARC_SPAN_TOL {
                return None;
            }
        }
    }
    // Less than a full turn.
    let mut sweep = 0.0;
    for k in i..j {
        let a0 = (pts[k][1] - c[1]).atan2(pts[k][0] - c[0]);
        let a1 = (pts[k + 1][1] - c[1]).atan2(pts[k + 1][0] - c[0]);
        let mut d = a1 - a0;
        while d > std::f64::consts::PI {
            d -= std::f64::consts::TAU;
        }
        while d < -std::f64::consts::PI {
            d += std::f64::consts::TAU;
        }
        sweep += d.abs();
    }
    (sweep < std::f64::consts::TAU - 1e-3).then_some((c, ccw))
}

/// The moves from pts[0] through pts[last]: runs of points on one circle
/// become arcs (longest first), the rest straight moves.
pub fn fit_moves(pts: &[P]) -> Vec<Move> {
    fit_moves_at(pts, &[])
}

/// `fit_moves`, with no arc running past one of `ends`: where the program a
/// part was opened from ended one move and began the next (BL83).
fn fit_moves_at(pts: &[P], ends: &[P]) -> Vec<Move> {
    // The post's arc tolerance, read once for the whole path (see arc_fit).
    let tol = adi().arc_tol.min(ARC_TOL);
    // An arc's run of points turns one way all along, never by more than
    // ARC_MAX_STEP_DEG at a point. For the turn at each point k (the moves
    // k -> k+1 -> k+2), `turn_stop[k]` is the first turn from k on that is sharper
    // than that or goes the other way than turn k: a run starting at i can't
    // reach past turn_stop[i] + 1, so the search for its end stops there.
    let turns = pts.len().saturating_sub(2);
    let mut turn_stop = vec![0usize; turns];
    for k in (0..turns).rev() {
        let left = |k: usize| cross(pts[k], pts[k + 1], pts[k + 2]) > 0.0;
        let sharp = turn_deg(pts[k], pts[k + 1], pts[k + 2]) > ARC_MAX_STEP_DEG;
        turn_stop[k] = if sharp {
            k
        } else if k + 1 >= turns {
            turns
        } else if left(k + 1) != left(k) {
            k + 1
        } else {
            turn_stop[k + 1]
        };
    }
    let mut out = vec![];
    let mut i = 0;
    let last = pts.len().saturating_sub(1);
    let is_end: Vec<bool> = if ends.is_empty() { vec![] } else { pts.iter().map(|q| ends.contains(q)).collect() };
    while i < last {
        let stop = (i + 1..last).find(|&k| is_end.get(k).copied().unwrap_or(false)).unwrap_or(last);
        // One arc of the program the part was opened from stays that arc,
        // however flat: its ends were rounded on their own, by more than a
        // flat arc bulges, so the fit below can't see it (BL83).
        if !is_end.is_empty() {
            if let Some((center, ccw)) = program_arc(pts, i, stop) {
                out.push(Move::Arc { to: pts[stop], center, ccw });
                i = stop;
                continue;
            }
        }
        let mut best = None;
        let mut j = i + ARC_MIN_MOVES;
        // The run ends at the next program end (BL83) or where the turns
        // stop it, whichever comes first.
        let end = if i < turns { stop.min(turn_stop[i] + 1) } else { stop };
        while j <= end {
            match arc_fit(pts, i, j, tol) {
                Some(f) => best = Some((j, f)),
                None if best.is_some() => break,
                None => {}
            }
            j += 1;
        }
        match best {
            Some((j, (center, ccw))) => {
                out.push(Move::Arc { to: pts[j], center: arc_centre(pts, i, j, center), ccw });
                i = j;
            }
            None => {
                out.push(Move::Line(pts[i + 1]));
                i += 1;
            }
        }
    }
    out
}

/// The arc over pts[i..=j] when it is one arc of the program the part was
/// opened from (BL83): three or more points between its ends lie on one
/// circle (the reader put them there, round the centre the program gave) and
/// its ends sit within PROGRAM_ARC_SPREAD of it. That circle's centre, and
/// the way the points turn round it.
fn program_arc(pts: &[P], i: usize, j: usize) -> Option<(P, bool)> {
    if j < i + 4 {
        return None;
    }
    let inner = &pts[i + 1..j];
    let m = lsq_centre(inner).or_else(|| crate::partview::circle_through(inner[0], inner[inner.len() / 2], inner[inner.len() - 1]).map(|c| c.0))?;
    let d = |q: P| (q[0] - m[0]).hypot(q[1] - m[1]);
    let r = inner.iter().map(|&q| d(q)).sum::<f64>() / inner.len() as f64;
    if !inner.iter().all(|&q| (d(q) - r).abs() < 1e-5) || (d(pts[i]) - r).abs() > PROGRAM_ARC_SPREAD || (d(pts[j]) - r).abs() > PROGRAM_ARC_SPREAD {
        return None;
    }
    let turn: f64 = pts[i..=j].windows(2).map(|w| cross(m, w[0], w[1])).sum();
    Some((m, turn > 0.0))
}

/// How far each end of an arc may sit off the circle the points between them
/// lie on for that circle's centre to be written (BL83): the original rounds
/// each end and the centre to 0.005 mm on its own, and those two roundings
/// move an end off its circle by 2 × 0.0025·√2 ≈ 0.0071 mm at most.
const ARC_END_SPREAD: f64 = 0.0075;

/// The same for one move of the program the part was opened from (BL83):
/// the original's own arcs end up to 0.0164 mm apart in radius, more than
/// its roundings alone explain, and are kept so, up to 0.02 mm apart (half
/// each side), what the export's own check takes (BL39).
const PROGRAM_ARC_SPREAD: f64 = 0.01;

/// The centre written for the arc over pts[i..=j], `c` being the circle's
/// through its ends and middle. When three or more points between the ends
/// lie on one circle and the ends sit within ARC_END_SPREAD of it, that
/// circle's: an arc read from a program keeps the centre the program gave,
/// though its ends were rounded on their own (BL83).
fn arc_centre(pts: &[P], i: usize, j: usize, c: P) -> P {
    if j < i + 4 {
        return c;
    }
    let inner = &pts[i + 1..j];
    let Some(m) = lsq_centre(inner) else { return c };
    let d = |q: P| (q[0] - m[0]).hypot(q[1] - m[1]);
    let r = inner.iter().map(|&q| d(q)).sum::<f64>() / inner.len() as f64;
    let on = inner.iter().all(|&q| (d(q) - r).abs() < 1e-5);
    if on && (d(pts[i]) - r).abs() <= ARC_END_SPREAD && (d(pts[j]) - r).abs() <= ARC_END_SPREAD {
        m
    } else {
        c
    }
}

fn move_end(m: &Move) -> P {
    match *m {
        Move::Line(p) => p,
        Move::Arc { to, .. } => to,
    }
}

/// What a path in a subprogram is: a marking line (pierce 0, quality 9) or a
/// cut with its NEXT_L pierce code and quality (BL22).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PathKind {
    Mark,
    /// A marking stroke that starts where the one before it ended: it runs
    /// on with no NEXT_L of its own (BL79).
    MarkOn,
    /// A marking stroke that starts where the one before it started: it
    /// runs on with no NEXT_L and no G40; when the head isn't there (the
    /// stroke before isn't closed) it goes back there and writes no PROFILE
    /// either (BL89).
    MarkBack,
    Cut { pierce: usize, quality: usize },
}

impl PathKind {
    /// A cut contour: its own quality and the pierce mode the sheet's
    /// technology table gives it, else pierce 2 (BL22).
    fn of(plan: &SheetPlan, c: &crate::cnc::Contour) -> PathKind {
        PathKind::Cut { pierce: plan.timing.speeds.pierce_mode(c.quality).map_or(PIERCE_CUT, |p| p as usize), quality: c.quality }
    }
    /// An open line cut through at quality `quality` (CS9, BL85): the pierce
    /// mode the sheet's technology table gives that quality, as a contour's.
    fn open(plan: &SheetPlan, quality: usize) -> PathKind {
        PathKind::Cut { pierce: plan.timing.speeds.pierce_mode(quality).map_or(PIERCE_CUT, |p| p as usize), quality }
    }
    /// A cut-off line's codes.
    const CUT_LINE: PathKind = PathKind::Cut { pierce: PIERCE_CUT, quality: QUALITY_CUT };

    /// NEXT_L's pierce and quality codes.
    fn codes(self) -> (usize, usize) {
        match self {
            PathKind::Mark | PathKind::MarkOn | PathKind::MarkBack => (PIERCE_MARK, QUALITY_MARK),
            PathKind::Cut { pierce, quality } => (pierce, quality),
        }
    }
}

/// The first three LASTLINE values (BL27, BL76, BL43): `0,0,0` where a
/// contour ends; `1,<lead-arc radius>,0` where it ends on an end micro-joint of
/// 0 mm (BL68); before a micro-joint gap `0,<lead-arc radius>,<distance>` when
/// the cut goes on within more than 0.09 mm and at most 5 mm, else
/// `1,<lead-arc radius>,0.` (BL76).
#[derive(Clone, Copy, Debug, PartialEq)]
struct LastLine {
    a: u8,
    r: f64,
    gap: f64,
    /// The radius is always written as a number (`0.` for none): the end
    /// micro-joint form (BL43, as in the original's programs).
    r_num: bool,
    /// The distance too (`0.` for none): the forms before a micro-joint gap
    /// (BL76).
    gap_num: bool,
}

impl LastLine {
    const END: LastLine = LastLine { a: 0, r: 0.0, gap: 0.0, r_num: false, gap_num: false };
    /// No LASTLINE at all: a marking stroke whose last move is written as
    /// any other, as the program it was opened from ended it (BL95).
    const PLAIN: LastLine = LastLine { a: u8::MAX, r: 0.0, gap: 0.0, r_num: false, gap_num: false };

    /// A contour's end with no micro-joint gap (BL43): `1,R,0` when it was
    /// given an end micro-joint of 0 mm, else `0,0,0`. A longer end
    /// micro-joint isn't cut as a gap yet (MAC-121) and ends as `0,0,0`.
    fn contour_end(end_micro: Option<f64>, r: f64) -> LastLine {
        match end_micro {
            Some(v) if v == 0.0 => LastLine { a: 1, r, gap: 0.0, r_num: true, gap_num: false },
            _ => LastLine::END,
        }
    }

    /// The last move before a micro-joint gap (BL76). `on` is how far from
    /// its end the next thing cut ends: the joint's lead-in (so the gap's
    /// length), or with a plain gap the first move after it.
    fn before_gap(on: f64, r: f64) -> LastLine {
        if on > 0.09 && on <= 5.0 {
            LastLine { a: 0, r, gap: on, r_num: true, gap_num: true }
        } else {
            LastLine { a: 1, r, gap: 0.0, r_num: true, gap_num: true }
        }
    }

    /// An arc that is the last move before a gap with a lead-in (BL76): the
    /// distance is from its end to the contour's first point, whatever its
    /// size.
    fn arc_before_lead(to_start: f64, r: f64) -> LastLine {
        LastLine { a: 0, r, gap: to_start, r_num: true, gap_num: true }
    }

    fn text(self) -> String {
        let v = |x: f64, num: bool| if x == 0.0 && !num { "0".to_string() } else { coord(x) };
        format!("{},{},{}", self.a, v(self.r, self.r_num), v(self.gap, self.gap_num))
    }
}

/// The radius of a lead-in's arc when the lead is a straight line followed by
/// an arc that carries straight on from it (BL76: what `LASTLINE` passes before
/// a micro-joint gap); 0 for any other lead. It is measured as written: from
/// the arc's rounded centre to its rounded end.
fn lead_arc_radius(lead: &[P]) -> f64 {
    let moves = fit_moves(lead);
    match moves[..] {
        [Move::Line(a), arc @ Move::Arc { center, .. }, ..] => {
            let s = lead[0];
            let (dx, dy) = (a[0] - s[0], a[1] - s[1]);
            let (rx, ry) = (a[0] - center[0], a[1] - center[1]);
            let (l, r) = ((dx * dx + dy * dy).sqrt(), (rx * rx + ry * ry).sqrt());
            // Tangent: the line runs square to the arc's radius where they meet.
            if l > 0.0 && r > 0.0 && ((dx * rx + dy * ry) / (l * r)).abs() < 0.02 {
                match move_on_grid(&arc) {
                    Move::Arc { to, center, .. } => (to[0] - center[0]).hypot(to[1] - center[1]),
                    Move::Line(_) => r,
                }
            } else {
                0.0
            }
        }
        _ => 0.0,
    }
}

/// One path (closed contour or open marking line) in the subprogram's form.
/// `comp` is the contour's compensation word on its first lead-in move
/// (" G41" / " G42", or "" for none: system compensation or off; KC2).
fn write_path(s: &mut String, pts: &[P], closed: bool, lead: &[P], comp: &str, first: bool, kind: PathKind) {
    write_piece(s, pts, closed, lead, comp, first, kind, LastLine::END, &[], &[]);
}

/// `write_path` for one piece of a cut, ending with `last`'s LASTLINE values,
/// its arcs ending at `ends` where it has them (BL83), and `CORNER` at those
/// of them in `corners` and no others (BL28).
#[allow(clippy::too_many_arguments)]
fn write_piece(s: &mut String, pts: &[P], closed: bool, lead: &[P], comp: &str, first: bool, kind: PathKind, last: LastLine, ends: &[P], corners: &[P]) {
    write_cut(s, pts, closed, lead, comp, first, kind, last, ends, corners, (&[], &[]), false);
}

/// How far a lead-out may start from where its cut ends and still be that
/// cut's, mm: an opened program's overlap is measured along its curve's
/// points, which puts its end a few hundredths off the program's own.
pub const LEAD_OUT_JOIN: f64 = 0.05;

/// What a contour cuts after it is back at its start (BL94): the points its
/// overlap runs on through, ending where its lead-out starts, and that
/// lead-out's points. None for a contour that stops short of its start (a
/// negative overlap), which is written as a piece of its own.
pub fn cut_tail(c: &crate::cnc::Contour) -> (Vec<P>, Vec<P>) {
    let mut past = crate::cnc::overlap_run(&c.points, c.overlap);
    let end = past.last().copied().or_else(|| c.points.first().copied());
    let mut out = match (c.lead_out_path.first(), end) {
        (Some(&o), Some(e)) if c.lead_out_path.len() >= 2 && (o[0] - e[0]).hypot(o[1] - e[1]) < LEAD_OUT_JOIN => c.lead_out_path.clone(),
        _ => vec![],
    };
    join_tail(&c.points, &mut past, &mut out);
    (past, out)
}

/// An overlap (`past`) ends where its lead-out (`out`) starts. A round hole
/// is written as true arcs, so an overlap ending between two of its points
/// ends on its circle, and the lead-out moves out there with it.
fn join_tail(points: &[P], past: &mut [P], out: &mut [P]) {
    let (Some(e), Some(&s)) = (past.last_mut(), points.first()) else { return };
    if let Some(&o) = out.first() {
        *e = o;
    }
    let ring: Vec<P> = points.iter().copied().chain([s]).collect();
    let Some((m, _)) = whole_circle(&ring) else { return };
    let (r, far) = ((s[0] - m[0]).hypot(s[1] - m[1]), (e[0] - m[0]).hypot(e[1] - m[1]));
    if (r - far).abs() > OPPOSITE_SNAP && far > 0.0 {
        let by = [(e[0] - m[0]) * (r / far - 1.0), (e[1] - m[1]) * (r / far - 1.0)];
        for q in std::iter::once(e).chain(out.iter_mut()) {
            *q = [q[0] + by[0], q[1] + by[1]];
        }
    }
}

/// `write_piece` for a closed cut that runs on past its start along `tail.0`
/// (its overlap), and for any cut that leaves along `tail.1` (its lead-out), as
/// `cut_tail` gives them (BL94): the contour's last move keeps its LASTLINE,
/// and the lead-out's last move is one of its own after it (`0,0,0`). `restart`
/// is a piece that pierces again where a plain micro-joint gap ends (BL76).
#[allow(clippy::too_many_arguments)]
fn write_cut(s: &mut String, pts: &[P], closed: bool, lead: &[P], comp: &str, first: bool, kind: PathKind, last: LastLine, ends: &[P], corners: &[P], tail: (&[P], &[P]), restart: bool) {
    let mark = matches!(kind, PathKind::Mark | PathKind::MarkOn | PathKind::MarkBack);
    let same = |b: &mut P, a: &mut P| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6;
    let mut ring: Vec<P> = pts.to_vec();
    if closed && pts.len() > 1 {
        ring.push(pts[0]);
    }
    let past = if closed && !mark { tail.0 } else { &[] };
    // A stroke of an opened program that had an empty move (BL78).
    let empty_at: Vec<P> = if mark { pts.windows(2).filter(|w| w[0] == w[1]).map(|w| on_grid(w[0])).collect() } else { vec![] };
    let mut moves: Vec<P> = ring.iter().chain(past).copied().collect();
    // No zero-length moves (a repeated point would be written twice).
    ring.dedup_by(same);
    moves.dedup_by(same);
    if moves.len() < 2 {
        return;
    }
    let has_lead = !mark && lead.len() >= 2;
    let start = on_grid(if has_lead { lead[0] } else { moves[0] });
    let (pierce, quality) = kind.codes();
    if !matches!(kind, PathKind::MarkOn | PathKind::MarkBack) {
        let _ = write!(s, "NEXT_L({},{},{},{},{})\r\n", coord(start[0]), coord(start[1]), if first { 0 } else { 1 }, pierce, quality);
    }
    // The lead-in's moves (a line, or a line and an arc) and the path's, arcs
    // fitted, a whole circle as two halves from its start (as the original
    // writes every round hole).
    let lead_moves: Vec<Move> = if has_lead { fit_moves(lead).iter().map(move_on_grid).collect() } else { vec![] };
    // A whole circle the program cut as more than two arcs keeps them (BL83).
    // Run on past its start, the circle and the overlap are two equal arcs
    // (BL94).
    let split = |q: &P| ends.contains(q);
    let circle = whole_circle_past(&ring, past.last().copied()).filter(|m| ring.len() > 2 && ring[1..ring.len() - 1].iter().filter(|q| split(q)).all(|q| matches!(m[0], Move::Arc { to, .. } if to == *q)));
    let mut path: Vec<Move> = circle.unwrap_or_else(|| fit_moves_at(&moves, ends)).iter().map(move_on_grid).collect();
    // Its lead-out (BL94).
    let out_moves: Vec<Move> = if !mark && tail.1.len() >= 2 { fit_moves(tail.1).iter().map(move_on_grid).collect() } else { vec![] };
    // A straight move the rounding left with no length goes (a path of one
    // move keeps it).
    let (mut prev, one) = (on_grid(moves[0]), path.len() == 1);
    path.retain(|m| {
        let e = move_end(m);
        let keep = !matches!(m, Move::Line(_)) || e != prev || one;
        if keep {
            prev = e;
        }
        keep
    });
    // The last point written: moves and LASTLINE start from it (BL27). A
    // stroke run back on (BL89) starts from where the head is: `lead`'s one
    // point, the stroke before's end.
    let mut from = match (kind, lead.first()) {
        (PathKind::MarkBack, Some(&q)) => on_grid(q),
        _ => start,
    };
    // BL76: after a plain micro-joint gap PROFILE comes first and the
    // compensation word goes on the whole first straight. A piece of one
    // move keeps the form below (its only move is the LASTLINE, which
    // carries no word).
    let word_on_first = restart && !has_lead && !mark && !comp.is_empty() && path.len() > 1 && matches!(path.first(), Some(Move::Line(_)));
    if !has_lead && !mark && !comp.is_empty() && !word_on_first {
        // No lead-in to carry the compensation word (BL24): it goes on a move
        // Z028 along the first straight (halfway when shorter) before PROFILE,
        // or on a zero-length move when the contour starts with an arc.
        let a = on_grid(moves[0]);
        let to = match path.first() {
            Some(&Move::Line(b)) if adi().no_lead_run > 0.1 => run_point(a, b),
            _ => a,
        };
        let _ = write!(s, "G01{comp} X{} Y{}\r\n", coord(to[0]), coord(to[1]));
        from = to;
    }
    // Every move in order, lead-in first; PROFILE goes before the first move
    // that isn't the lead-in's first (its first two when it has three, BL25).
    let mut all: Vec<Move> = lead_moves.iter().chain(path.iter()).chain(out_moves.iter()).copied().collect();
    let mut profile_at = match lead_moves.len() {
        0 => 0,
        1 | 2 => 1,
        _ => 2,
    };
    let mut first_word = if has_lead || word_on_first { comp } else { "" };
    if kind == PathKind::MarkBack && from != start {
        // BL89: a plain move back to where the stroke starts, then its moves;
        // no G40 and no PROFILE.
        all.insert(0, Move::Line(start));
        profile_at = usize::MAX;
    } else if kind == PathKind::MarkBack && all.len() == 1 {
        // BL89: a stroke of one move run back on from where the head
        // already is (the stroke before was closed) has no PROFILE.
        profile_at = usize::MAX;
    } else if mark && (all.len() > 1 || last == LastLine::PLAIN) {
        // BL78: a marking stroke of more than one move switches compensation
        // off (G40) on its first move and starts PROFILE inside its first
        // straight, split as BL24 splits a cut's (the last move never counts:
        // it is the LASTLINE, unless the stroke ends on a plain move, BL95);
        // with no straight before its last move, PROFILE goes before that.
        // A stroke from where the one before started has none (BL89).
        first_word = if kind == PathKind::MarkBack { "" } else { " G40" };
        profile_at = all.len() - 1;
        let counted = if last == LastLine::PLAIN { all.len() } else { all.len() - 1 };
        if let Some(i) = all[..counted].iter().position(|m| matches!(m, Move::Line(_))) {
            let a = if i == 0 { start } else { move_end(&all[i - 1]) };
            let (run, b) = (run_point(a, move_end(&all[i])), move_end(&all[i]));
            // An opened program's own point there: it worked it out before
            // rounding the straight's ends (on the 0.005 step, so up to
            // 0.005 mm off the rounded straight's own split).
            let off = |q: &P| (q[0] - run[0]).abs().max((q[1] - run[1]).abs());
            let run = ends.iter().copied().filter(|q| *q != a && *q != b && off(q) <= 0.006).min_by(|p, q| off(p).total_cmp(&off(q))).unwrap_or(run);
            // A straight exactly Z028 long is written whole before PROFILE;
            // a stroke of an opened program that went on with an empty move
            // there (its straight a hair longer before rounding) keeps it.
            if (run[0] - b[0]).hypot(run[1] - b[1]) > 1e-9 {
                all.insert(i, Move::Line(run));
            } else if empty_at.contains(&b) {
                all.insert(i + 1, Move::Line(b));
            }
            profile_at = i + 1;
        }
    }
    let mut corner_pending = false;
    // The joins of the program the part was opened from, as written, and
    // which of them it marked sharp (BL28).
    let (joins, sharp): (Vec<P>, Vec<P>) = (ends.iter().map(|&q| on_grid(q)).collect(), corners.iter().map(|&q| on_grid(q)).collect());
    if profile_at == 0 {
        s.push_str("PROFILE\r\n");
    }
    // The contour's own last move, before its lead-out.
    let contour_last = all.len() - 1 - out_moves.len();
    for (k, mv) in all.iter().enumerate() {
        let end = move_end(mv);
        if (k == contour_last || k + 1 == all.len()) && !(last == LastLine::PLAIN && k + 1 == all.len()) {
            // The last move is LASTLINE (BL26/BL27): its type (1 line, 2
            // clockwise arc, 3 anticlockwise), start, end, and for an arc the
            // centre from its start. A lead-out after it is one too (BL94).
            let (ty, ij) = match *mv {
                Move::Line(_) => (1, "0,0".to_string()),
                Move::Arc { center, ccw, .. } => (if ccw { 3 } else { 2 }, format!("{},{}", coord(center[0] - from[0]), coord(center[1] - from[1]))),
            };
            let vals = if k > contour_last { LastLine::END } else { last };
            let _ = write!(s, "LASTLINE({},{},{},{},{},{},{})\r\n", vals.text(), ty, coord(from[0]), coord(from[1]), coord(end[0]), coord(end[1]), ij);
            if k + 1 == all.len() {
                break;
            }
            from = end;
            continue;
        }
        let comp_word = if k == 0 { first_word } else { "" };
        match *mv {
            Move::Line(p) => {
                let _ = write!(s, "G01{comp_word} X{} Y{}\r\n", coord(p[0]), coord(p[1]));
            }
            Move::Arc { to, center, ccw } => {
                let _ = write!(s, "{}{comp_word} X{} Y{} I{} J{}\r\n", if ccw { "G03" } else { "G02" }, coord(to[0]), coord(to[1]), coord(center[0] - from[0]), coord(center[1] - from[1]));
            }
        }
        // A stroke ended on a plain move (BL95) stops there.
        if k + 1 == all.len() {
            break;
        }
        // CORNER after a move whose end is a sharp join (BL28), the lead-in's
        // end included; after PROFILE when PROFILE comes next. A join of the
        // program the part was opened from is sharp where that program said:
        // it judged the angle before rounding the points (each end moves up
        // to 0.0025 mm, a short edge's angle a tenth of a degree). Where the
        // path comes back to that point (a marked letter's strokes), the
        // angle there says which of its visits are sharp.
        let (_, arrive) = move_dirs(from, mv);
        let (leave, _) = move_dirs(end, &all[k + 1]);
        // Before an empty move the join is where that move ends.
        let empty_next = matches!(all[k + 1], Move::Line(q) if q == end);
        // (An empty move there is no second visit, BL78, nor a LASTLINE,
        // which never has a CORNER after it.)
        let once = || (0..contour_last).filter(|&i| move_end(&all[i]) == end && (if i == 0 { start } else { move_end(&all[i - 1]) }) != end).count() < 2;
        corner_pending = if empty_next {
            false
        } else if joins.contains(&end) {
            sharp.contains(&end) && (once() || is_corner_dirs(arrive, leave))
        } else {
            is_corner_dirs(arrive, leave)
        };
        // A marking stroke's CORNER comes before its PROFILE (BL78).
        if mark && std::mem::take(&mut corner_pending) {
            s.push_str("CORNER\r\n");
        }
        if k + 1 == profile_at {
            s.push_str("PROFILE\r\n");
        }
        if std::mem::take(&mut corner_pending) {
            s.push_str("CORNER\r\n");
        }
        from = end;
    }
    let _ = corner_pending;
}

/// The least-squares centre of points on a circle.
fn lsq_centre(pts: &[P]) -> Option<P> {
    let n = pts.len() as f64;
    if pts.len() < 3 {
        return None;
    }
    let (mx, my) = (pts.iter().map(|q| q[0]).sum::<f64>() / n, pts.iter().map(|q| q[1]).sum::<f64>() / n);
    let (mut suu, mut svv, mut suv, mut a, mut b) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for q in pts {
        let (u, v) = (q[0] - mx, q[1] - my);
        suu += u * u;
        svv += v * v;
        suv += u * v;
        a += u * (u * u + v * v);
        b += v * (u * u + v * v);
    }
    let det = suu * svv - suv * suv;
    if det.abs() < 1e-12 {
        return None;
    }
    let uc = (a * svv - b * suv) / (2.0 * det);
    let vc = (b * suu - a * suv) / (2.0 * det);
    Some([mx + uc, my + vc])
}

/// A point rounded to the post's machine step (BL82): the original writes
/// every point of a part's subprogram (pierce points, move ends, arc
/// centres) on that grid, apart from the points the post works out itself
/// from them (a compensation switch's split, BL24, BL78).
fn on_grid(q: P) -> P {
    grid_point(q, grid())
}

thread_local! {
    /// Set while a subprogram is written only to be measured (BL77).
    static OFF_GRID: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The machine step points are rounded to: none while measuring.
fn grid() -> f64 {
    if OFF_GRID.with(|g| g.get()) {
        0.0
    } else {
        adi().grid
    }
}

/// `f` with points written as they are, not rounded to the machine step: the
/// origin is measured on the part as drawn, as the original measures it
/// before it rounds anything (BL77, BL82).
fn off_grid<T>(f: impl FnOnce() -> T) -> T {
    let was = OFF_GRID.with(|g| g.replace(true));
    let out = f();
    OFF_GRID.with(|g| g.set(was));
    out
}

/// `q` rounded to step `g` (none when `g` is 0).
fn grid_point(q: P, g: f64) -> P {
    if g <= 0.0 {
        return q;
    }
    let r = |v: f64| {
        let x = (v / g).round() * g;
        // No "-0" and no float noise in the digits written.
        (x * 1e6).round() / 1e6 + 0.0
    };
    [r(q[0]), r(q[1])]
}

fn move_on_grid(m: &Move) -> Move {
    move_on_grid_at(m, grid())
}

fn move_on_grid_at(m: &Move, g: f64) -> Move {
    match *m {
        Move::Line(p) => Move::Line(grid_point(p, g)),
        Move::Arc { to, center, ccw } => Move::Arc { to: grid_point(to, g), center: grid_point(center, g), ccw },
    }
}

/// Does a marking stroke starting at `start` run on from one that ended at
/// `end` (BL79)? Loose enough that the sheet's and a subprogram's own
/// coordinates agree.
pub fn runs_on(end: P, start: P) -> bool {
    (start[0] - end[0]).abs() < 1e-4 && (start[1] - end[1]).abs() < 1e-4
}

/// The point a compensation switch runs to along the straight a→b before
/// PROFILE (BL24, BL78): Z028 in when the straight is at least that long,
/// else halfway.
fn run_point(a: P, b: P) -> P {
    let run = adi().no_lead_run;
    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
    if len < 1e-9 {
        return a;
    }
    // Lengths read back from a program carry float noise: a straight exactly
    // Z028 long takes the whole run.
    let t = if len >= run - 1e-6 { (run / len).min(1.0) } else { 0.5 };
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// How near a whole circle's opposite point a point of the drawing must be
/// to stand for it: the rounding of the start, the centre and that point,
/// each on its own (2.5 machine steps).
const OPPOSITE_SNAP: f64 = 0.0125;

/// The centre of a closed path that is one whole circle, and whether it runs
/// counterclockwise.
fn whole_circle(moves: &[P]) -> Option<(P, bool)> {
    if moves.len() < 8 || moves[0] != moves[moves.len() - 1] {
        return None;
    }
    let n = moves.len();
    let (c, r) = crate::partview::circle_through(moves[0], moves[n / 3], moves[2 * n / 3])?;
    if r > ARC_MAX_R || moves.iter().any(|q| ((q[0] - c[0]).hypot(q[1] - c[1]) - r).abs() > adi().arc_tol.min(ARC_TOL)) {
        return None;
    }
    let ccw = cross(moves[0], moves[1], moves[2]) > 0.0;
    if moves.windows(3).any(|w| (cross(w[0], w[1], w[2]) > 0.0) != ccw || turn_deg(w[0], w[1], w[2]) > ARC_MAX_STEP_DEG) {
        return None;
    }
    // The centre that fits every point best: three points can sit off it
    // by the rounding of the drawing they came from.
    Some((lsq_centre(&moves[..n - 1]).unwrap_or(c), ccw))
}

/// A closed path that is one whole circle, as the two halves the original
/// writes: from the start to the opposite point, and back. Run on past its
/// start to `past` (its overlap's end), the circle and the overlap together
/// as two equal arcs (BL94).
fn whole_circle_past(moves: &[P], past: Option<P>) -> Option<Vec<Move>> {
    let (c, ccw) = whole_circle(moves)?;
    let n = moves.len();
    let s = moves[0];
    let opposite = match past {
        None => [2.0 * c[0] - s[0], 2.0 * c[1] - s[1]],
        Some(e) => {
            let tau = std::f64::consts::TAU;
            let (a0, ae) = ((s[1] - c[1]).atan2(s[0] - c[0]), (e[1] - c[1]).atan2(e[0] - c[0]));
            let extra = if ccw { (ae - a0).rem_euclid(tau) } else { (a0 - ae).rem_euclid(tau) };
            let h = a0 + if ccw { 1.0 } else { -1.0 } * (std::f64::consts::PI + extra / 2.0);
            let r = (s[0] - c[0]).hypot(s[1] - c[1]);
            [c[0] + r * h.cos(), c[1] + r * h.sin()]
        }
    };
    // The drawing's own point there, when it has one: a round hole read from
    // a program keeps the end its first half had, though the program rounded
    // that end, the start and the centre each on its own (BL80, BL83).
    let off = |q: &P| (q[0] - opposite[0]).hypot(q[1] - opposite[1]);
    let opposite = moves[1..n - 1].iter().copied().min_by(|a, b| off(a).total_cmp(&off(b))).filter(|q| off(q) <= OPPOSITE_SNAP).unwrap_or(opposite);
    Some(vec![Move::Arc { to: opposite, center: c, ccw }, Move::Arc { to: past.unwrap_or(s), center: c, ccw }])
}

/// How far an arc must bulge past the lowest move end to move a
/// subprogram's origin (BL77): a corner rounded into a straight edge bulges
/// past it only by the rounding of its centre.
const BULGE_NOISE: f64 = 0.005;

/// A pierce point or move of a written subprogram, in its own coordinates.
enum Written {
    /// A pierce point, or the end of a straight move.
    At(P),
    Arc { from: P, to: P, c: P, ccw: bool },
}

/// Every pierce point and move a subprogram writes, in order.
fn program_moves(text: &str) -> Vec<Written> {
    let mut out = vec![];
    let mut pos = [0.0, 0.0];
    for line in text.lines() {
        let l = line.trim();
        if let Some(args) = l.strip_prefix("NEXT_L(").and_then(|a| a.strip_suffix(')')) {
            let v: Vec<f64> = args.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if v.len() >= 2 {
                pos = [v[0], v[1]];
                out.push(Written::At(pos));
            }
        } else if let Some(args) = l.strip_prefix("LASTLINE(").and_then(|a| a.strip_suffix(')')) {
            let v: Vec<f64> = args.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if v.len() >= 10 {
                let (from, to) = ([v[4], v[5]], [v[6], v[7]]);
                if v[3] as i64 == 2 || v[3] as i64 == 3 {
                    out.push(Written::Arc { from, to, c: [from[0] + v[8], from[1] + v[9]], ccw: v[3] as i64 == 3 });
                } else {
                    out.push(Written::At(to));
                }
                pos = to;
            }
        } else if l.starts_with("G0") {
            let word = |k: char| l.split_whitespace().find_map(|w| w.strip_prefix(k).and_then(|x| x.parse::<f64>().ok()));
            let to = [word('X').unwrap_or(pos[0]), word('Y').unwrap_or(pos[1])];
            if l.starts_with("G02") || l.starts_with("G03") {
                let c = [pos[0] + word('I').unwrap_or(0.0), pos[1] + word('J').unwrap_or(0.0)];
                out.push(Written::Arc { from: pos, to, c, ccw: l.starts_with("G03") });
            } else {
                out.push(Written::At(to));
            }
            pos = to;
        }
    }
    out
}

/// The quarter points (0°, 90°, 180°, 270°) an arc passes: where it bulges
/// furthest along x and y, at its start's radius. `ends`: count one that
/// falls on the arc's start or end too (a written arc's end can sit a few
/// microns off that radius, each point being rounded on its own); without it
/// only the points strictly between them.
fn arc_bulges(from: P, to: P, c: P, ccw: bool, ends: bool) -> Vec<P> {
    let r = (from[0] - c[0]).hypot(from[1] - c[1]);
    let a0 = (from[1] - c[1]).atan2(from[0] - c[0]);
    let a1 = (to[1] - c[1]).atan2(to[0] - c[0]);
    let tau = std::f64::consts::TAU;
    let mut sweep = if ccw { (a1 - a0).rem_euclid(tau) } else { (a0 - a1).rem_euclid(tau) };
    if sweep < 1e-9 {
        sweep = tau;
    }
    (0..4)
        .map(|k| k as f64 * std::f64::consts::FRAC_PI_2)
        .map(|ang| (ang, if ccw { (ang - a0).rem_euclid(tau) } else { (a0 - ang).rem_euclid(tau) }))
        .filter(|&(_, d)| d < sweep && (ends || (d > 1e-9 && d < sweep - 1e-9)))
        .map(|(ang, _)| [c[0] + r * ang.cos(), c[1] + r * ang.sin()])
        .collect()
}

/// The lowest x and lowest y a subprogram's moves reach (pierce points,
/// line and arc ends, and the extreme points of its arcs that bulge more
/// than `BULGE_NOISE` past those), in its own coordinates; None when it has
/// no moves.
pub fn program_low_left(text: &str) -> Option<P> {
    let mut ends = [f64::MAX, f64::MAX];
    let mut bulge = [f64::MAX, f64::MAX];
    let mut seen = false;
    let low2 = |lo: &mut P, q: P| *lo = [lo[0].min(q[0]), lo[1].min(q[1])];
    for m in program_moves(text) {
        seen = true;
        match m {
            Written::At(q) => low2(&mut ends, q),
            Written::Arc { from, to, c, ccw } => {
                low2(&mut ends, to);
                for q in arc_bulges(from, to, c, ccw, true) {
                    low2(&mut bulge, q);
                }
            }
        }
    }
    let low = |e: f64, b: f64| if b < e - BULGE_NOISE { b } else { e };
    seen.then_some([low(ends[0], bulge[0]), low(ends[1], bulge[1])])
}

/// One part's subprogram, in the part's own coordinates (origin at its
/// lowest-left corner, which ORIG places on the sheet).
pub fn subprogram(name: &str, plan: &SheetPlan, part_no: usize, origin: P) -> String {
    subprogram_turned(name, plan, &[part_no], origin, 0.0)
}

/// `subprogram` read in a frame turned `turn` degrees about `origin`: the
/// subprogram an `ORIG(origin, turn)` call cuts this copy with (BL81).
/// `part_nos`: the parts it makes, in order; more than one for parts an
/// opened program made with one call (BL92).
fn subprogram_turned(name: &str, plan: &SheetPlan, part_nos: &[usize], origin: P, turn: f64) -> String {
    // Snapped to 1e-11 mm so copies of a part that only differ by float
    // noise write the same text (and share one subprogram) even where a
    // computed point lands on a rounding boundary. No coarser: a nearly
    // straight arc's centre is fitted from these points, and the fit
    // magnifies their rounding about (radius / half chord)² times: a
    // nanometre moved the centre of a 1,470 mm arc over a 3 mm chord a step
    // of 0.005 mm (BL83).
    let snap = |v: f64| (v * 1e11).round() / 1e11;
    let (sin, cos) = (-turn).to_radians().sin_cos();
    let rel = |q: P| {
        let d = [q[0] - origin[0], q[1] - origin[1]];
        if turn == 0.0 {
            [snap(d[0]), snap(d[1])]
        } else {
            [snap(d[0] * cos - d[1] * sin), snap(d[0] * sin + d[1] * cos)]
        }
    };
    let mut s = format!(";M01\r\nR16={}\r\nCICLA:\r\nINITPART(1)\r\n", r16(plan));
    let _ = write!(s, ";{name}\r\n");
    let mut first = true;
    // Where the last thing written was a marking stroke, its start and end
    // (BL79, BL89).
    let mut last_mark: Option<(P, P)> = None;
    // Its marks and contours in its cut order (CO9): with no order set by
    // hand, the marks first.
    for made in part_nos.iter().flat_map(|&n| plan.part_order(n)) {
        match made {
            Made::Path(j) => {
                let p: Vec<P> = plan.paths[j].pts.iter().map(|&q| rel(q)).collect();
                // Its arcs end where the program it was opened from ended them (BL83).
                let ends: Vec<P> = plan.paths[j].ends.iter().map(|&q| rel(q)).collect();
                let corners: Vec<P> = plan.paths[j].corners.iter().map(|&q| rel(q)).collect();
                if let Some((quality, _)) = plan.paths[j].cut {
                    // BL85: an open line cut through: its NEXT_L at its start,
                    // no lead and no compensation word, PROFILE, its moves.
                    last_mark = None;
                    write_piece(&mut s, &p, false, &[], "", first, PathKind::open(plan, quality), LastLine::END, &ends, &corners);
                } else {
                    let (kind, back) = match (p.first(), last_mark) {
                        (Some(&q), Some((b, e))) if runs_on(b, q) => (PathKind::MarkBack, vec![e]),
                        (Some(&q), Some((_, e))) if runs_on(e, q) => (PathKind::MarkOn, vec![]),
                        _ => (PathKind::Mark, vec![]),
                    };
                    let before = s.len();
                    let last = if plan.paths[j].plain_end { LastLine::PLAIN } else { LastLine::END };
                    write_piece(&mut s, &p, false, &back, "", first, kind, last, &ends, &corners);
                    if s.len() > before {
                        last_mark = p.first().copied().zip(p.last().copied());
                    }
                }
            }
            Made::Contour(k) if plan.contours[k].punch.is_none() => {
                last_mark = None;
                let c = &plan.contours[k];
                let p: Vec<P> = c.points.iter().map(|&q| rel(q)).collect();
                let lead: Vec<P> = c.lead_path.iter().map(|&q| rel(q)).collect();
                // The side from the contour's real direction (KC2): a mirrored part
                // or a clockwise drawing gets the other word. The LC5 post writes no
                // corrector number.
                let comp = c.comp.word().map_or(String::new(), |(side, _)| format!(" {}", side.word()));
                if c.joints.is_empty() && c.overlap >= 0.0 {
                    let last = LastLine::contour_end(c.end_micro, lead_arc_radius(&lead));
                    let ends: Vec<P> = c.ends.iter().map(|&q| rel(q)).collect();
                    let corners: Vec<P> = c.corners.iter().map(|&q| rel(q)).collect();
                    // Its overlap and lead-out (BL94).
                    let (past, out) = cut_tail(c);
                    let (past, out): (Vec<P>, Vec<P>) = (past.iter().map(|&q| rel(q)).collect(), out.iter().map(|&q| rel(q)).collect());
                    write_cut(&mut s, &p, true, &lead, &comp, first, PathKind::of(plan, c), last, &ends, &corners, (&past, &out), false);
                } else {
                    write_joint_pieces(&mut s, c, &rel, &comp, first, PathKind::of(plan, c));
                }
            }
            Made::Contour(_) => continue,
        }
        first = false;
    }
    s.push_str("ENDGEO\r\nIF R16==1\r\n\t  STOPRE\r\n\t  R16=0\r\n   GOTOB CICLA\r\nENDIF\r\nENDPART\r\nRET\r\n");
    s
}

/// A contour with micro-joints (BL76): one piece per run of the beam. Each
/// piece that stops at a gap ends with a LASTLINE that says how far on the
/// cut goes on; the next starts with its own NEXT_L: where the gap ends, with
/// PROFILE and then its compensation word again, or at the start of the
/// joint's own lead-in, which carries the word to where the gap ends. Only
/// the first piece has the contour's lead-in. A joint's lead-out is the last
/// move before its gap, so it is the LASTLINE and the cut before it a plain
/// move. The contour's own overlap and lead-out follow the last piece (BL94). A
/// contour with no joints that stops short of its start is one such piece.
fn write_joint_pieces(s: &mut String, c: &crate::cnc::Contour, rel: &dyn Fn(P) -> P, comp: &str, first: bool, kind: PathKind) {
    let ends: Vec<P> = c.ends.iter().map(|&q| rel(q)).collect();
    let corners: Vec<P> = c.corners.iter().map(|&q| rel(q)).collect();
    // Each piece as its lead-in (the contour's, a joint's, or none) and the
    // cut after it, on through the overlap. The contour's lead-out comes after
    // the last piece's own last move.
    let mut all = crate::cnc::beam_pieces(c);
    if let Some(p) = all.last_mut() {
        join_tail(&c.points, &mut p.past, &mut p.out);
    }
    let out: Vec<P> = all.last().map_or(vec![], |p| p.out.iter().map(|&q| rel(q)).collect());
    let pieces: Vec<(Vec<P>, Vec<P>)> = all
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let lead: Vec<P> = p.lead.iter().map(|&q| rel(q)).collect();
            let cut: Vec<P> = p.cut.iter().chain(&p.past).map(|&q| rel(q)).collect();
            // A joint's lead-in the machine step rounds away is no lead-in.
            if k > 0 && lead.len() >= 2 && on_grid(lead[0]) == on_grid(lead[1]) { (vec![], cut) } else { (lead, cut) }
        })
        .collect();
    let r = pieces.first().map_or(0.0, |p| lead_arc_radius(&p.0));
    let first_point = c.points.first().map(|&q| on_grid(rel(q)));
    let moves_of = |body: &[P]| -> Vec<Move> { fit_moves_at(body, &ends).iter().map(move_on_grid).collect() };
    for (k, (lead, body)) in pieces.iter().enumerate() {
        // Piece k stops at joint k; a last piece past every joint ends the contour.
        let last = match (c.joints.get(k), body.last()) {
            (Some(_), Some(&e)) => {
                let e = on_grid(e);
                let next = pieces.get(k + 1);
                // Where the next thing cut ends: the next piece's lead-in, or
                // its first move; with no piece after it, the contour's start
                // (the joint that closes it, MJ5).
                let on = match next {
                    Some((l, _)) if l.len() >= 2 => Some(on_grid(l[1])),
                    Some((_, b)) => moves_of(b).first().map(move_end),
                    None => first_point,
                };
                let far = |q: Option<P>| q.map_or(0.0, |q| (q[0] - e[0]).hypot(q[1] - e[1]));
                let arc_last = matches!(moves_of(body).last(), Some(Move::Arc { .. }));
                // A joint's lead-out can end further than 5 mm from where the
                // cut goes on: then the distance is to the contour's first
                // point, when that is within 5 mm.
                let led_out = c.joint_leads.get(k).is_some_and(|l| l.0.len() >= 2);
                if arc_last && next.is_some_and(|(l, _)| l.len() >= 2) {
                    LastLine::arc_before_lead(far(first_point), r)
                } else if led_out && far(on) > 5.0 {
                    LastLine::before_gap(far(first_point), r)
                } else {
                    LastLine::before_gap(far(on), r)
                }
            }
            // BL96: the last piece ends as the program it was opened from
            // ended the contour (`1,R,0` for its end micro-joint).
            _ => LastLine::contour_end(c.end_micro, r),
        };
        let restart = k > 0 && lead.is_empty();
        let out: &[P] = if k + 1 == pieces.len() { &out } else { &[] };
        write_cut(s, body, false, lead, comp, first && k == 0, kind, last, &ends, &corners, (&[], out), restart);
    }
}

/// A cut-off written as a trim (BL12; a stepped one too, BL86): its
/// points from its start on a sheet edge to its end, and whether that end is
/// on an edge too (else it stops where it meets another cut, BL40), each end
/// run CUT_OFF_PAST further along its piece (BL84). None for a cut written as
/// a path: no end on an edge, or a first or last piece too short for the
/// trim's start and stop.
fn trim_path(c: &crate::cutoff::CutLine, w: f64, h: f64) -> Option<(Vec<P>, bool)> {
    let mut pts = c.pts.clone();
    pts.dedup_by(|q, p| (q[0] - p[0]).hypot(q[1] - p[1]) < 1e-9);
    let n = pts.len();
    if n < 2 {
        return None;
    }
    let len = |i: usize| (pts[i + 1][0] - pts[i][0]).hypot(pts[i + 1][1] - pts[i][1]);
    let room = adi().trim_pos.max(adi().trim_neg);
    let short = if n == 2 { len(0) <= TRIM_STOP_BEFORE_END + room } else { len(0) <= room || len(n - 2) <= TRIM_STOP_BEFORE_END };
    if short {
        return None;
    }
    let (ea, eb) = (trim_side(pts[0], w, h).is_some(), trim_side(pts[n - 1], w, h).is_some());
    let to_edge = ea && eb;
    if !to_edge {
        if c.kind != crate::cutoff::CutKind::Remnant || ea == eb {
            return None;
        }
        if eb {
            pts.reverse();
        }
    }
    let past = |q: P, p: P| {
        let l = (q[0] - p[0]).hypot(q[1] - p[1]);
        [q[0] + (q[0] - p[0]) / l * CUT_OFF_PAST, q[1] + (q[1] - p[1]) / l * CUT_OFF_PAST]
    };
    pts[0] = past(pts[0], pts[1]);
    pts[n - 1] = past(pts[n - 1], pts[n - 2]);
    Some((pts, to_edge))
}

/// Which sheet edge a trim end is on (BL11): 1 left (x below the
/// tolerance), 2 bottom, 3 right (x at or past the sheet length), 4 top —
/// the later test wins, so 4 > 3 > 2 > 1.
pub fn trim_side(q: P, w: f64, h: f64) -> Option<u8> {
    let mut s = None;
    if q[0] < TRIM_EDGE_TOL {
        s = Some(1);
    }
    if q[1] < TRIM_EDGE_TOL {
        s = Some(2);
    }
    if q[0] >= w - 1e-9 {
        s = Some(3);
    }
    if q[1] >= h - 1e-9 {
        s = Some(4);
    }
    s
}

/// A straight sheet-trim (cut-off) line's subprogram, as the post writes it
/// (BL12–BL13; example 1234X38THXSAMPLE702.SPF). Local coordinates,
/// ORIG at the line's start `a`; `b` is the end. Per the start edge: the
/// approach point is outside by Z039 (left/bottom) or Z040 (right/top), the
/// cut starts inside by Z040 (left/bottom) or Z039 (right/top); NEXT_L gets
/// the start, then (start − approach) and the approach point. The cut runs
/// to TRIM_STOP_BEFORE_END before the end edge, then HD_DWN_OFF, then out
/// past the end by Z040 (right/top) or Z039 (left/bottom). None when an end
/// isn't on a sheet edge.
#[cfg(test)]
pub fn final_cut_sub(a: P, b: P, w: f64, h: f64, p: &AdiParams) -> Option<String> {
    trim_piece(&[a, b], w, h, p, true, a).map(|s| cut_sub(&[s]))
}

/// One trim line's moves, from its `;` + NEXT_L line to its last move, in
/// coordinates relative to `o` (the cut-off subprogram's ORIG, BL86). With
/// `to_edge` false it starts at a sheet edge and stops where it meets another
/// cut-off (BL40), as the post writes an L-shaped cut-off's first leg: the
/// trim's start from the edge, then straight to the meeting point and no
/// further: no HD_DWN_OFF, no run-on. None when an end it needs isn't on a
/// sheet edge. A stepped cut-off runs through its corners between the two
/// (BL86), with a CORNER mark at each.
fn trim_piece(pts: &[P], w: f64, h: f64, p: &AdiParams, to_edge: bool, o: P) -> Option<String> {
    let (a, b) = (*pts.first()?, *pts.last()?);
    let s0 = trim_side(a, w, h)?;
    let s1 = if to_edge { trim_side(b, w, h)? } else { 0 };
    let rel = |q: P| [q[0] - o[0], q[1] - o[1]];
    let (mut start, mut appr) = (rel(a), rel(a));
    match s0 {
        1 => {
            start[0] += p.trim_pos;
            appr[0] -= p.trim_neg;
        }
        2 => {
            start[1] += p.trim_pos;
            appr[1] -= p.trim_neg;
        }
        3 => {
            start[0] -= p.trim_neg;
            appr[0] += p.trim_pos;
        }
        _ => {
            start[1] -= p.trim_neg;
            appr[1] += p.trim_pos;
        }
    }
    let (mut stop, mut exit) = (rel(b), rel(b));
    let k = TRIM_STOP_BEFORE_END;
    match s1 {
        0 => {}
        1 => {
            stop[0] += k;
            exit[0] -= p.trim_neg;
        }
        2 => {
            stop[1] += k;
            exit[1] -= p.trim_neg;
        }
        3 => {
            stop[0] -= k;
            exit[0] += p.trim_pos;
        }
        _ => {
            stop[1] -= k;
            exit[1] += p.trim_pos;
        }
    }
    // The way in, from the line's own start: a later line in the
    // subprogram has it moved by where that start is (BL86).
    let d = [start[0] - appr[0] + rel(a)[0], start[1] - appr[1] + rel(a)[1]];
    let mut s = String::from(";\r\n");
    let _ = write!(s, "NEXT_L({},{},0,0,3,1,{},{},{},{})\r\n", plain(start[0]), plain(start[1]), plain(d[0]), plain(d[1]), plain(appr[0]), plain(appr[1]));
    let _ = write!(s, "G01 G40 X{} Y{}\r\nPROFILE\r\n", coord(start[0]), coord(start[1]));
    let mids: Vec<P> = pts[1..pts.len() - 1].iter().map(|&q| rel(q)).collect();
    for (i, &q) in mids.iter().enumerate() {
        let prev = if i == 0 { start } else { mids[i - 1] };
        let next = mids.get(i + 1).copied().unwrap_or(stop);
        let _ = write!(s, "G01 X{} Y{}\r\n", coord(q[0]), coord(q[1]));
        if is_corner_dirs([q[0] - prev[0], q[1] - prev[1]], [next[0] - q[0], next[1] - q[1]]) {
            s.push_str("CORNER\r\n");
        }
    }
    if to_edge {
        let _ = write!(s, "G01 X{} Y{}\r\nHD_DWN_OFF\r\nG01 X{} Y{}\r\n", coord(stop[0]), coord(stop[1]), coord(exit[0]), coord(exit[1]));
    } else {
        let _ = write!(s, "G01 X{} Y{}\r\n", coord(stop[0]), coord(stop[1]));
    }
    Some(s)
}

/// The sheet's one cut-off subprogram (BL86): every cut line's moves, one
/// after another, between the subprogram's head and its end.
fn cut_sub(pieces: &[String]) -> String {
    let mut s = String::from(";M01\r\nR16=chk_pret\r\nCICLA:\r\nINITPART(1)\r\n");
    for p in pieces {
        s.push_str(p);
    }
    s.push_str("ENDGEO\r\nIF R16==1\r\n\t  STOPRE\r\n\t  R16=0\r\n   GOTOB CICLA\r\nENDIF\r\nENDPART\r\nRET\r\n");
    s
}

/// The pre-cut flag a subprogram starts with (BL19): `1` when the sheet's
/// film is burnt off first, so the control runs the part twice (the first
/// pass burns, the second cuts); else `chk_pret`, the control's own check.
fn r16(plan: &SheetPlan) -> &'static str {
    if plan.timing.speeds.vaporizes() { "1" } else { "chk_pret" }
}

/// Any other cut line (several segments, or not edge to edge): one open
/// cut path, no lead-in, relative to `origin`.
fn cut_path_piece(pts: &[P], origin: P) -> String {
    let p: Vec<P> = pts.iter().map(|q| [q[0] - origin[0], q[1] - origin[1]]).collect();
    let mut s = String::from(";\r\n");
    write_path(&mut s, &p, false, &[], "", true, PathKind::CUT_LINE);
    s
}

/// Everything written for one sheet.
#[derive(Clone)]
pub struct BlmSet {
    pub nest: String,
    /// (file name, contents) of the SPF files, in zip order.
    pub spf: Vec<(String, String)>,
    pub xml: String,
    /// The post's warning when there are more than 96 subprograms.
    pub warning: Option<String>,
}

fn bounds(parts: &[Part], sheet: &[Placed]) -> (P, P) {
    let mut lo = [f64::MAX, f64::MAX];
    let mut hi = [f64::MIN, f64::MIN];
    for pl in sheet {
        for q in crate::nest::placed_shape(parts, pl).0 {
            lo = [lo[0].min(q[0]), lo[1].min(q[1])];
            hi = [hi[0].max(q[0]), hi[1].max(q[1])];
        }
    }
    (lo, hi)
}

/// The free margins in the sheet program's header (BL17): the room left at each
/// side once everything written is on the sheet, lead-ins, marking and cut-off
/// lines included, measured on the part subprograms as written (`calls`: each
/// copy's subprogram, `ORIG` point and turn) with the full bulge of every arc.
/// The farthest written point on each side is taken on the 0.005 mm step, an
/// arc's bulge as it is (BL17).
/// [R23 far X, R24 far Y, R523 near X, R524 near Y]; never below 0, and under
/// 0.1 mm counts as none.
pub fn sheet_margins(calls: &[(&str, P, f64)], cuts: &[crate::cutoff::CutLine], marks: &[&Vec<P>], w: f64, h: f64) -> [f64; 4] {
    // Points written (pierces, move ends, cut-off and mark points), and the
    // bulges of arcs between them, apart: the points' extremes are taken on
    // the machine step, the bulges' as they are (BL17).
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    let (mut blo, mut bhi) = ([f64::MAX; 2], [f64::MIN; 2]);
    let mut take = |p: P| {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    };
    let mut bulge = |p: P| {
        blo = [blo[0].min(p[0]), blo[1].min(p[1])];
        bhi = [bhi[0].max(p[0]), bhi[1].max(p[1])];
    };
    for &(text, o, turn) in calls {
        // Where the call puts its points: the ORIG as written, turned.
        let o = [(o[0] * 1000.0).round() / 1000.0, (o[1] * 1000.0).round() / 1000.0];
        let (s, c) = turn.to_radians().sin_cos();
        let at = |q: P| [o[0] + q[0] * c - q[1] * s, o[1] + q[0] * s + q[1] * c];
        for m in program_moves(text) {
            match m {
                Written::At(q) => take(at(q)),
                Written::Arc { from, to, c, ccw } => {
                    take(at(to));
                    arc_bulges(at(from), at(to), at(c), ccw, false).into_iter().for_each(&mut bulge);
                }
            }
        }
    }
    // The sheet's own marks (BL87).
    for &q in marks.iter().flat_map(|m| m.iter()) {
        take(q);
    }
    // A cut-off as written, past the edges and cuts it meets (BL84).
    for q in cuts.iter().filter(|c| c.pts.len() >= 2).flat_map(|c| trim_path(c, w, h).map_or_else(|| c.pts.clone(), |(p, _)| p)) {
        take(q);
    }
    if lo[0] > hi[0] && blo[0] > bhi[0] {
        return [w, h, 0.0, 0.0];
    }
    let step = |v: f64| if v.abs() < f64::MAX / 2.0 { (v / 0.005).round() * 0.005 } else { v };
    let lo = [step(lo[0]).min(blo[0]), step(lo[1]).min(blo[1])];
    let hi = [step(hi[0]).max(bhi[0]), step(hi[1]).max(bhi[1])];
    let room = |v: f64| if v <= 0.1 { 0.0 } else { v };
    [room(w - hi[0]), room(h - hi[1]), room(lo[0]), room(lo[1])]
}

/// Build the BLM program set for one sheet, cut `runs` times (its cycles).
/// `marks`: the sheet's marks that belong to no part (its own texts, BL87,
/// and its remnant marks), in sheet coordinates.
#[allow(clippy::too_many_arguments)]
/// `layout`: what a sheet opened from a program keeps of how it was laid out
/// (BL91, BL92).
pub fn sheet_set(sheet_no: usize, parts: &[Part], sheet: &[Placed], spec: &SheetSpec, plan: &SheetPlan, cuts: &[crate::cutoff::CutLine], marks: &[Vec<P>], layout: &crate::nest::ProgramLayout, set: &BlmSettings, runs: usize) -> BlmSet {
    let nest = nest_name(&set.job, sheet_no);
    // A part's subprogram starts at the lowest-left point of everything it
    // cuts and marks, lead-ins and the bulge of its arcs included (BL77): its
    // program is written once from the part's box, measured, and its origin
    // moved there.
    // A part opened from a program, at the turn its subprogram was written
    // for, keeps that subprogram's zero while what it cuts starts within
    // 0.01 mm of where it started in that program: the zero was measured on
    // the exact shape, before its points were rounded, and a subprogram that
    // cuts part of a bigger part starts at that part's corner (BL93).
    let origin_of = |i: usize| {
        let pl = &sheet[i];
        let o = bounds(parts, &sheet[i..i + 1]).0;
        let text = off_grid(|| subprogram(&parts[pl.part].name, plan, i + 1, o));
        let low = program_low_left(&text).map_or(o, |d| [o[0] + d[0], o[1] + d[1]]);
        let kept = parts[pl.part].custom.as_ref().and_then(|c| c.program_origin).filter(|_| pl.angle() == 0.0 && !pl.mirror).map(|[zero, at]| (pl.map(zero), pl.map(at)));
        kept.filter(|(_, at)| (at[0] - low[0]).hypot(at[1] - low[1]) <= 0.01).map_or(low, |(zero, _)| zero)
    };
    let mut order: Vec<usize> = (0..sheet.len()).collect();
    // Parts in the order they are finished (the outside is cut last, MM2). A
    // part is one call, so a part sitting in another's hole is still called
    // first when a hole of the other was picked before it (CO2).
    order.sort_by_key(|&i| plan.contours.iter().rposition(|c| c.part_no == i + 1).unwrap_or(usize::MAX));
    // One subprogram per part as machined (BL37), written for the copy called
    // first: a copy whose whole path (start, leads, order) is the same calls
    // it, at its own place, turned by the whole degrees it is turned from that
    // copy (BL81); a copy mirrored the other way, turned by part of a degree,
    // or whose lead was moved clear of a neighbour gets its own.
    // (part, text, copy it was written for, its origin)
    let mut variants: Vec<(usize, String, usize, P)> = vec![];
    // Each copy's call: (subprogram, ORIG point, ORIG turn).
    let mut call_of: Vec<(usize, P, f64)> = vec![(0, [0.0, 0.0], 0.0); sheet.len()];
    // Parts made by another's call (BL92).
    let mut inside = vec![false; sheet.len()];
    for &i in &order {
        if inside[i] {
            continue;
        }
        let pl = &sheet[i];
        let name = &parts[pl.part].name;
        // BL92: parts an opened program made with one subprogram call are
        // one again: written together in their cut order, called where the
        // first of them is, from that call's ORIG point while what they cut
        // starts within 0.01 mm of where it did (BL93).
        if let Some((kept, was, members)) = layout.blocks.iter().find(|b| b.2.contains(&i)) {
            let members: Vec<usize> = order.iter().copied().filter(|j| members.contains(j)).collect();
            let nos: Vec<usize> = members.iter().map(|j| j + 1).collect();
            let mine: Vec<Placed> = members.iter().map(|&j| sheet[j].clone()).collect();
            let o = bounds(parts, &mine).0;
            let text = off_grid(|| subprogram_turned(name, plan, &nos, o, 0.0));
            let low = program_low_left(&text).map_or(o, |d| [o[0] + d[0], o[1] + d[1]]);
            let o = if (was[0] - low[0]).hypot(was[1] - low[1]) <= 0.01 { *kept } else { low };
            let text = subprogram_turned(name, plan, &nos, o, 0.0);
            let k = variants.iter().position(|v| v.1 == text).unwrap_or_else(|| {
                variants.push((pl.part, text, i, o));
                variants.len() - 1
            });
            for &j in &members {
                call_of[j] = (k, o, 0.0);
                inside[j] = j != i;
            }
            continue;
        }
        let o = origin_of(i);
        let text = subprogram(name, plan, i + 1, o);
        if let Some(k) = variants.iter().position(|v| v.0 == pl.part && v.1 == text) {
            call_of[i] = (k, o, 0.0);
            continue;
        }
        let turned = variants.iter().enumerate().find_map(|(k, v)| {
            let r = &sheet[v.2];
            let turn = (pl.angle() - r.angle()).rem_euclid(360.0);
            let whole = turn.round();
            if v.0 != pl.part || r.mirror != pl.mirror || (turn - whole).abs() > 1e-6 || whole == 0.0 || whole == 360.0 {
                return None;
            }
            let at = pl.map(r.unmap(v.3));
            (subprogram_turned(name, plan, &[i + 1], at, whole) == v.1).then_some((k, at, whole))
        });
        call_of[i] = turned.unwrap_or_else(|| {
            variants.push((pl.part, text, i, o));
            (variants.len() - 1, o, 0.0)
        });
    }
    let mut spf = vec![];
    let mut subs = vec![];
    // The parts called: a block of them (BL92) is one call.
    let callers: Vec<usize> = order.iter().copied().filter(|&i| !inside[i]).collect();
    for (k, (part, text, _, _)) in variants.iter().enumerate() {
        let name = sub_name(&nest, k + 1);
        let pname = parts[*part].name.clone();
        // (name, part, parts it makes, part index, times it is called)
        subs.push((name.clone(), pname, call_of.iter().filter(|c| c.0 == k).count(), *part, callers.iter().filter(|&&i| call_of[i].0 == k).count()));
        spf.push((format!("{name}.SPF"), text.clone()));
    }
    let (_, hi) = if sheet.is_empty() { ([0.0, 0.0], [0.0, 0.0]) } else { bounds(parts, sheet) };
    let (mut xmax, mut ymax) = (hi[0].max(0.0), hi[1].max(0.0));
    // Cut lines (remnant last): all in one subprogram, called after the parts
    // at the first line's start (BL86).
    // (name, ORIG, file contents, length in X, length in Y)
    let mut cut_subs: Vec<(String, P, String, f64, f64)> = vec![];
    // Remnant cut-offs that stop on another are cut before it (BL40).
    let mut ordered: Vec<crate::cutoff::CutLine> = cuts.iter().filter(|c| c.kind == crate::cutoff::CutKind::Free).cloned().collect();
    ordered.extend(crate::cutoff::stops_first(cuts).into_iter().map(|i| cuts[i].clone()));
    let (mut pieces, mut orig) = (vec![], None);
    // The sheet's own marks come first, all in one block under the last part
    // called, the first stroke's start the subprogram's origin (BL87).
    let strokes: Vec<&Vec<P>> = marks.iter().filter(|m| m.len() >= 2).collect();
    if let Some(o) = strokes.first().map(|m| m[0]) {
        orig = Some(o);
        let owner = order.last().map_or("", |&i| parts[sheet[i].part].name.as_str());
        let mut s = format!(";{owner}\r\n");
        for (k, m) in strokes.iter().enumerate() {
            let rel: Vec<P> = m.iter().map(|q| [q[0] - o[0], q[1] - o[1]]).collect();
            write_path(&mut s, &rel, false, &[], "", k == 0, PathKind::Mark);
        }
        pieces.push(s);
    }
    let (mut lo, mut hi2) = ([f64::MAX; 2], [f64::MIN; 2]);
    for c in &ordered {
        if c.pts.len() < 2 {
            continue;
        }
        // Edge to edge, or (BL40) from its edge end to where it meets the
        // other cut; each end 0.02 mm past (BL84); the first line's start is
        // the subprogram's origin.
        let trim = trim_path(c, spec.w, spec.h).filter(|(p, to_edge)| trim_side(p[0], spec.w, spec.h).is_some() && (!to_edge || trim_side(p[p.len() - 1], spec.w, spec.h).is_some()));
        let o = *orig.get_or_insert(trim.as_ref().map_or(c.pts[0], |t| t.0[0]));
        let piece = trim.as_ref().and_then(|(p, to_edge)| trim_piece(p, spec.w, spec.h, &adi(), *to_edge, o));
        pieces.push(piece.unwrap_or_else(|| cut_path_piece(&c.pts, o)));
        // Its size and reach as written, past the edges (BL84).
        let written = trim.map_or_else(|| c.pts.clone(), |t| t.0);
        for q in &written {
            lo = [lo[0].min(q[0]), lo[1].min(q[1])];
            hi2 = [hi2[0].max(q[0]), hi2[1].max(q[1])];
            if c.kind == crate::cutoff::CutKind::Remnant {
                xmax = xmax.max(q[0]);
                ymax = ymax.max(q[1]);
            }
        }
    }
    if lo[0] > hi2[0] {
        // Marks and no cut line: the marks' size.
        for q in strokes.iter().flat_map(|m| m.iter()) {
            lo = [lo[0].min(q[0]), lo[1].min(q[1])];
            hi2 = [hi2[0].max(q[0]), hi2[1].max(q[1])];
        }
    }
    if let Some(o) = orig {
        // A cut line burns its film first too (BL19).
        let body = cut_sub(&pieces).replacen("\r\nR16=chk_pret\r\n", &format!("\r\nR16={}\r\n", r16(plan)), 1);
        cut_subs.push((sub_name(&nest, variants.len() + 1), o, body, hi2[0] - lo[0], hi2[1] - lo[1]));
    }
    for (name, _, body, _, _) in &cut_subs {
        spf.push((format!("{name}.SPF"), body.clone()));
    }
    // The sheet program.
    let mut m = String::new();
    let _ = write!(m, ";ADILAS\r\n;{},{},{},{}\r\n", set.mat_name, plain(spec.w), plain(spec.h), plain(spec.thickness));
    let _ = write!(m, ";IDMAT={}\r\n;NOMEMAT={}\r\n;ALIASMAT={}\r\n;IDGAS={}\r\n;NOMEGAS={}\r\n", set.mat_id, set.mat_name, set.mat_name, set.gas_id, set.gas_name);
    let _ = write!(m, ";Postprocessor version {POST_VERSION}\r\n;R220=Z16*1000+2*100+0\r\n");
    let _ = write!(m, "R12={}\r\n", plain(spec.thickness));
    for t in 1..=3 {
        let _ = write!(m, "R20{t}=0.0    ;lunghezza barretta utensile {t}\r\n");
    }
    let calls: Vec<(&str, P, f64)> = callers.iter().map(|&i| (variants[call_of[i].0].1.as_str(), call_of[i].1, call_of[i].2)).collect();
    let [r23, r24, r523, r524] = sheet_margins(&calls, cuts, &strokes, spec.w, spec.h);
    let _ = write!(m, "R21={}\r\nR22={}\r\nR23={}\r\nR24={}\r\nR523={}\r\nR524={}\r\nR500=0\r\nINITNEST\r\n", plain(spec.w), plain(spec.h), plain(r23), plain(r24), plain(r523), plain(r524));
    let mut called: Vec<(P, f64, String)> = callers.iter().map(|&i| (call_of[i].1, call_of[i].2, sub_name(&nest, call_of[i].0 + 1))).collect();
    // The cut-off subprogram last (BL86), or on a sheet opened from a
    // program right after the part that program called it after (BL91).
    let cut_at = layout.cut_after.and_then(|k| order.iter().position(|&i| i == k)).map_or(called.len(), |n| order[..=n].iter().filter(|&&i| !inside[i]).count());
    for (k, (name, o, _, _, _)) in cut_subs.iter().enumerate() {
        called.insert(cut_at + k, (*o, 0.0, name.clone()));
    }
    for (n, (o, turn, name)) in called.iter().enumerate() {
        let _ = write!(m, "ORIG({},{},{})\r\n", plain(o[0]), plain(o[1]), plain(*turn));
        let _ = write!(m, "N{} CALL\"{SHEET_DIR}{name}_spf\"\r\n", n + 1);
    }
    m.push_str("ENDNEST\r\nRET\r\n");
    let mut all = vec![(format!("{nest}.SPF"), m)];
    all.extend(spf);
    let lis: String = all.iter().map(|f| format!("{}\r\n", f.0)).collect();
    all.push((format!("{nest}LIS.SPF"), lis));
    // The job sheet (same tags and order as the post's XML).
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<General>\r\n");
    let tag = |x: &mut String, ind: usize, t: &str, v: &str| {
        let _ = write!(x, "{}<{t}>{v}</{t}>\r\n", "\t".repeat(ind));
    };
    tag(&mut x, 1, "NestingName", &nest);
    tag(&mut x, 1, "JobName", &set.job);
    tag(&mut x, 1, "Machine", &set.machine);
    tag(&mut x, 1, "MatName", &set.mat_name);
    tag(&mut x, 1, "MatId", &set.mat_id);
    tag(&mut x, 1, "MatAlias", &set.mat_name);
    tag(&mut x, 1, "Thickness", &plain(spec.thickness));
    tag(&mut x, 1, "Length", &plain(spec.w));
    tag(&mut x, 1, "Width", &plain(spec.h));
    tag(&mut x, 1, "PartXMax", &plain(xmax));
    tag(&mut x, 1, "PartYMax", &plain(ymax));
    // BL32, SR21: how many times the sheet is cut (its cycles).
    tag(&mut x, 1, "Quantity", &format!("{}", runs.max(1)));
    tag(&mut x, 1, "NestingTime", &format!("{}", plan.seconds.round() as i64));
    tag(&mut x, 1, "GasId", &format!("{}", set.gas_id));
    tag(&mut x, 1, "GasName", &set.gas_name);
    tag(&mut x, 1, "TechnoTable", "");
    for u in 1..=5 {
        tag(&mut x, 1, &format!("UserData{u}"), "");
    }
    x.push_str("\t<Files>\r\n");
    for (name, pname, ..) in &subs {
        x.push_str("\t\t<SubPrg>\r\n");
        tag(&mut x, 3, "CNCSub", name);
        tag(&mut x, 3, "PartRef", pname);
        x.push_str("\t\t</SubPrg>\r\n");
    }
    for (name, ..) in &cut_subs {
        x.push_str("\t\t<SubPrg>\r\n");
        tag(&mut x, 3, "CNCSub", name);
        tag(&mut x, 3, "PartRef", FINAL_CUT);
        x.push_str("\t\t</SubPrg>\r\n");
    }
    x.push_str("\t</Files>\r\n\t<Pezzi>\r\n");
    for (name, pname, qty, pi, runs_of) in &subs {
        let (w, h) = parts[*pi].bbox();
        x.push_str("\t\t<Istanza>\r\n");
        tag(&mut x, 3, "Name", pname);
        tag(&mut x, 3, "Length", &plain(w));
        tag(&mut x, 3, "Width", &plain(h));
        tag(&mut x, 3, "Quantity", &qty.to_string());
        tag(&mut x, 3, "PieceTime", "0");
        tag(&mut x, 3, "WorkOrder", "");
        tag(&mut x, 3, "Order", "");
        for u in 1..=8 {
            tag(&mut x, 3, &format!("UserData{u}"), "");
        }
        x.push_str("\t\t\t<Executions>\r\n\t\t\t\t<Execution>\r\n");
        // How often the subprogram runs: once for a block of parts (BL92).
        tag(&mut x, 5, "Quantity", &runs_of.to_string());
        x.push_str("\t\t\t\t\t<SubProgram>\r\n");
        tag(&mut x, 6, "CNCSub", &format!("{name}.SPF"));
        x.push_str("\t\t\t\t\t</SubProgram>\r\n\t\t\t\t</Execution>\r\n\t\t\t</Executions>\r\n\t\t</Istanza>\r\n");
    }
    // Cut lines: as in the example, no PieceTime / WorkOrder / Order.
    for (name, _, _, lx, ly) in &cut_subs {
        x.push_str("\t\t<Istanza>\r\n");
        tag(&mut x, 3, "Name", FINAL_CUT);
        tag(&mut x, 3, "Length", &plain(*lx));
        tag(&mut x, 3, "Width", &plain(*ly));
        tag(&mut x, 3, "Quantity", "1");
        for u in 1..=8 {
            tag(&mut x, 3, &format!("UserData{u}"), "");
        }
        x.push_str("\t\t\t<Executions>\r\n\t\t\t\t<Execution>\r\n");
        tag(&mut x, 5, "Quantity", "1");
        x.push_str("\t\t\t\t\t<SubProgram>\r\n");
        tag(&mut x, 6, "CNCSub", &format!("{name}.SPF"));
        x.push_str("\t\t\t\t\t</SubProgram>\r\n\t\t\t\t</Execution>\r\n\t\t\t</Executions>\r\n\t\t</Istanza>\r\n");
    }
    x.push_str("\t</Pezzi>\r\n\t<Utensili>\r\n\t\t<Foratura>\r\n");
    // BL23: every pierce code and quality the sheet's NEXT_L lines use.
    let mut used: Vec<PathKind> = plan.contours.iter().filter(|c| c.punch.is_none()).map(|c| PathKind::of(plan, c)).collect();
    for m in &plan.paths {
        used.push(m.cut.map_or(PathKind::Mark, |(q, _)| PathKind::open(plan, q)));
    }
    if !cut_subs.is_empty() && !ordered.is_empty() {
        used.push(PathKind::CUT_LINE);
    }
    if !strokes.is_empty() {
        used.push(PathKind::Mark);
    }
    let used: Vec<(usize, usize)> = used.into_iter().map(PathKind::codes).collect();
    for i in 0..=6 {
        let on = used.iter().any(|u| u.0 == i);
        tag(&mut x, 3, &format!("Id{i}"), if on { "1" } else { "0" });
    }
    x.push_str("\t\t</Foratura>\r\n\t\t<Taglio>\r\n");
    for i in 0..=12 {
        let on = used.iter().any(|u| u.1 == i);
        tag(&mut x, 3, &format!("Id{i}"), if on { "1" } else { "0" });
    }
    x.push_str("\t\t</Taglio>\r\n\t</Utensili>\r\n</General>\r\n");
    let warning = (variants.len() > MAX_SUBPROGRAMS).then(|| format!("{nest}: {} subprograms — more than the {MAX_SUBPROGRAMS} the control allows", variants.len()));
    BlmSet { nest, spf: all, xml: x, warning }
}

fn dos_time() -> (u16, u16) {
    // 2000-01-01 00:00 when the clock can't be read; otherwise UTC now.
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(946_684_800);
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if mo <= 2 { 1 } else { 0 };
    let date = (((y - 1980).max(0) as u16) << 9) | ((mo as u16) << 5) | d as u16;
    let time = (((rem / 3600) as u16) << 11) | ((((rem % 3600) / 60) as u16) << 5) | (((rem % 60) / 2) as u16);
    (time, date)
}

/// A zip of the files, deflated, no folders (what the post's zip tool makes).
pub fn zip<T: AsRef<[u8]>>(files: &[(String, T)]) -> Vec<u8> {
    zip_dated(files, dos_time())
}

/// TU808. A comparison can repeat the file's original ZIP timestamp.
pub(crate) fn zip_dated<T: AsRef<[u8]>>(files: &[(String, T)], (time, date): (u16, u16)) -> Vec<u8> {
    let mut out = vec![];
    let mut central = vec![];
    for (name, text) in files {
        let data = text.as_ref();
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        let crc = crc32fast::hash(data);
        let off = out.len() as u32;
        let hdr = |sig: u32, central: bool| {
            let mut h = vec![];
            h.extend_from_slice(&sig.to_le_bytes());
            if central {
                h.extend_from_slice(&20u16.to_le_bytes()); // made by
            }
            h.extend_from_slice(&20u16.to_le_bytes()); // needed
            h.extend_from_slice(&0u16.to_le_bytes()); // flags
            h.extend_from_slice(&8u16.to_le_bytes()); // deflate
            h.extend_from_slice(&time.to_le_bytes());
            h.extend_from_slice(&date.to_le_bytes());
            h.extend_from_slice(&crc.to_le_bytes());
            h.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(name.len() as u16).to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes()); // extra
            if central {
                h.extend_from_slice(&0u16.to_le_bytes()); // comment
                h.extend_from_slice(&0u16.to_le_bytes()); // disk
                h.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
                h.extend_from_slice(&0u32.to_le_bytes()); // external attrs
                h.extend_from_slice(&off.to_le_bytes());
            }
            h.extend_from_slice(name.as_bytes());
            h
        };
        out.extend(hdr(0x0403_4b50, false));
        out.extend_from_slice(&packed);
        central.extend(hdr(0x0201_4b50, true));
    }
    let cd_off = out.len() as u32;
    let n = files.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Write a sheet's set into `dir`: `<NEST>.XML` and `<NEST>.zip`.
pub fn write_sheet(dir: &std::path::Path, set: &BlmSet) -> std::io::Result<()> {
    std::fs::write(dir.join(format!("{}.XML", set.nest)), &set.xml)?;
    std::fs::write(dir.join(format!("{}.zip", set.nest)), zip(&set.spf))
}

#[cfg(test)]
mod blm_tests {

    /// BL32, SR21: the job sheet says how many times the sheet is cut.
    #[test]
    fn the_job_sheet_says_how_many_times_the_sheet_is_cut() {
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let parts = vec![Part { name: "P".into(), shape: crate::nest::Shape::Rectangle, w: 100.0, h: 50.0, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let sheet = vec![Placed { part: 0, x: 20.0, y: 20.0, w: 100.0, h: 50.0, turns: 0, mirror: false, spin: Default::default() }];
        let plan = crate::cnc::plan_manual(&parts, &sheet, &spec, &[]);
        let set = BlmSettings::for_spec(&spec, "LC5", "J");
        assert!(sheet_set(1, &parts, &sheet, &spec, &plan, &[], &[], &Default::default(), &set, 1).xml.contains("<Quantity>1</Quantity>"));
        assert!(sheet_set(1, &parts, &sheet, &spec, &plan, &[], &[], &Default::default(), &set, 3).xml.contains("<Quantity>3</Quantity>"));
    }
    use super::*;
    use crate::cnc::OpenPath;
    use crate::nest::Shape;

    #[test]
    fn numbers_and_names_follow_the_post() {
        assert_eq!(coord(12.0), "12.");
        assert_eq!(coord(25.84), "25.84");
        assert_eq!(coord(0.0), "0.");
        assert_eq!(plain(10.0), "10");
        assert_eq!(plain(93.2), "93.2");
        assert_eq!(plain(-0.02), "-0.02");
        assert_eq!(sub_name("1234X38THXSAMPLE", 1), "1234X38THXSAMPLE701");
        assert_eq!(sub_name("ABCDEFG", 2), "ABCDE702");
        assert_eq!(nest_name("J-1234 sample", 2), "J1234SAMPLEX2");
    }

    /// How far the arcs and lines of `moves` from `from` stray from the path
    /// through `pts` (the farthest of many samples along each move).
    fn stray(pts: &[P], moves: &[Move]) -> f64 {
        let seg = |p: P, a: P, b: P| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l = dx * dx + dy * dy;
            let t = if l == 0.0 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l).clamp(0.0, 1.0) };
            ((p[0] - a[0] - t * dx).powi(2) + (p[1] - a[1] - t * dy).powi(2)).sqrt()
        };
        let near = |p: P| pts.windows(2).map(|w| seg(p, w[0], w[1])).fold(f64::MAX, f64::min);
        let mut from = pts[0];
        let mut worst = 0.0f64;
        for m in moves {
            for k in 1..=200 {
                let t = k as f64 / 200.0;
                let p = match *m {
                    Move::Line(e) => [from[0] + (e[0] - from[0]) * t, from[1] + (e[1] - from[1]) * t],
                    Move::Arc { to, center, ccw } => {
                        let r = (from[0] - center[0]).hypot(from[1] - center[1]);
                        let a0 = (from[1] - center[1]).atan2(from[0] - center[0]);
                        let mut a1 = (to[1] - center[1]).atan2(to[0] - center[0]);
                        let tau = std::f64::consts::TAU;
                        if ccw && a1 <= a0 {
                            a1 += tau;
                        }
                        if !ccw && a1 >= a0 {
                            a1 -= tau;
                        }
                        let a = a0 + (a1 - a0) * t;
                        [center[0] + r * a.cos(), center[1] + r * a.sin()]
                    }
                };
                worst = worst.max(near(p));
            }
            from = move_end(m);
        }
        worst
    }

    /// A plate's outline with rounded corners, split the way a drawing is.
    fn rounded_plate(w: f64, h: f64, r: f64) -> Vec<P> {
        let mut pts = vec![];
        for (cx, cy, a0) in [(w - r, r, -90.0f64), (w - r, h - r, 0.0), (r, h - r, 90.0), (r, r, 180.0)] {
            let n = crate::dxf::arc_segments(r, std::f64::consts::FRAC_PI_2);
            for k in 0..=n {
                let a = (a0 + 90.0 * k as f64 / n as f64).to_radians();
                pts.push([cx + r * a.cos(), cy + r * a.sin()]);
            }
        }
        pts.push(pts[0]);
        pts
    }

    #[test]
    fn small_holes_reach_the_machine_as_arcs() {
        // DX2 + BL38: a hole of any size has enough pieces for the arc fit.
        for d in [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 10.0] {
            let r = d / 2.0;
            let n = crate::dxf::arc_segments(r, std::f64::consts::TAU);
            assert!(n >= 16, "Ø{d}: {n} pieces");
            let pts: Vec<P> = (0..n).map(|k| {
                let a = k as f64 / n as f64 * std::f64::consts::TAU;
                [r * a.cos(), r * a.sin()]
            }).collect();
            assert!(fit_moves(&pts).iter().any(|m| matches!(m, Move::Arc { .. })), "Ø{d} came out as straight moves");
            assert!(matches!(crate::machine::recognise(&pts), Some(crate::machine::StdShape::Circle { .. })), "Ø{d} isn't seen as round");
        }
    }

    #[test]
    fn a_copy_turned_by_whole_degrees_calls_the_first_copys_subprogram_turned() {
        use crate::nest::Part;
        let spec = SheetSpec { w: 1500.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let parts = vec![Part { name: "DEMO-001".into(), shape: Shape::Rectangle, w: 100.0, h: 50.0, qty: 4, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let at = |angle: f64, mirror: bool, x: f64, y: f64| {
            let mut pl = crate::nest::oriented(&parts[0], 0, angle, mirror);
            (pl.x, pl.y) = (x, y);
            pl
        };
        // BL81: plain, turned 90°, turned 37.5°, mirrored.
        let sheet = vec![at(0.0, false, 50.0, 50.0), at(90.0, false, 300.0, 50.0), at(37.5, false, 600.0, 50.0), at(0.0, true, 50.0, 400.0)];
        let plan = crate::cnc::plan(&parts, &sheet, &spec);
        let set = sheet_set(1, &parts, &sheet, &spec, &plan, &[], &[], &Default::default(), &BlmSettings::for_spec(&spec, "LC5", "J"), 1);
        let main = &set.spf[0].1;
        assert_eq!(set.spf.iter().filter(|f| f.1.contains("INITPART")).count(), 3, "{main}");
        let turns: Vec<&str> = main.lines().filter_map(|l| l.strip_prefix("ORIG(")).map(|a| a.rsplit(',').next().unwrap().trim_end_matches(')')).collect();
        assert_eq!(turns.iter().filter(|t| **t != "0").count(), 1, "{main}");
        assert!(turns.contains(&"90") || turns.contains(&"270"), "{main}");
        // Each call is read back placed and turned as its ORIG says (BL39).
        assert_eq!(crate::engine::readback::check_set(&set, &parts, &sheet, &plan, &[], &[]), Vec::<String>::new());
    }

    #[test]
    fn marking_strokes_switch_compensation_off_and_run_on() {
        use crate::nest::{Part, Placed};
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let parts = vec![Part { name: "DEMO-001".into(), shape: Shape::Disc, w: 200.0, h: 200.0, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let placed = vec![Placed { part: 0, x: 10.0, y: 10.0, w: 200.0, h: 200.0, turns: 0, mirror: false, spin: Default::default() }];
        let mut plan = crate::cnc::plan(&parts, &placed, &spec);
        // BL78: a 10 mm first straight splits 4 mm in; BL79: the second
        // stroke starts where the first ends, and its 1 mm straight splits
        // halfway; a one-move stroke has no split.
        plan.paths.push(OpenPath::mark(1, vec![[50.0, 50.0], [60.0, 50.0], [60.0, 52.0]]));
        plan.paths.push(OpenPath::mark(1, vec![[60.0, 52.0], [61.0, 52.0], [61.0, 60.0]]));
        plan.paths.push(OpenPath::mark(1, vec![[80.0, 50.0], [90.0, 50.0]]));
        let set = sheet_set(1, &parts, &placed, &spec, &plan, &[], &[], &Default::default(), &BlmSettings::for_spec(&spec, "LC5", "J"), 1);
        let sub = &set.spf.iter().find(|f| f.0.contains("701")).unwrap().1;
        assert_eq!(sub.matches(",0,9)").count(), 2, "{sub}");
        assert_eq!(sub.matches("G01 G40").count(), 2, "{sub}");
        assert!(sub.contains("0,0)\r\nG01 G40 X"), "the second stroke runs on with no NEXT_L of its own: {sub}");
        let paths = crate::engine::readback::written_paths(sub).unwrap();
        let p = &paths[0].pts;
        let d = |a: P, b: P| [((b[0] - a[0]) * 1000.0).round() / 1000.0, ((b[1] - a[1]) * 1000.0).round() / 1000.0];
        let steps: Vec<P> = p.windows(2).map(|w| d(w[0], w[1])).collect();
        assert_eq!(steps, vec![[4.0, 0.0], [6.0, 0.0], [0.0, 2.0], [0.5, 0.0], [0.5, 0.0], [0.0, 8.0]]);
        assert_eq!(paths[1].pts.len(), 2);
        assert_eq!(crate::engine::readback::check_set(&set, &parts, &placed, &plan, &[], &[]), Vec::<String>::new());
    }

    #[test]
    fn a_marking_stroke_from_where_the_last_started_runs_back_on() {
        use crate::nest::{Part, Placed};
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let parts = vec![Part { name: "DEMO-001".into(), shape: Shape::Disc, w: 200.0, h: 200.0, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let placed = vec![Placed { part: 0, x: 10.0, y: 10.0, w: 200.0, h: 200.0, turns: 0, mirror: false, spin: Default::default() }];
        let mut plan = crate::cnc::plan(&parts, &placed, &spec);
        // BL89: a letter "0" marked as two strokes from one point. The
        // second goes back to that point with a plain G01 (CORNER: the turn
        // there is sharp) and runs on with no NEXT_L, G40 or PROFILE.
        plan.paths.push(OpenPath::mark(1, vec![[50.0, 55.0], [51.0, 56.0], [54.0, 56.0], [55.0, 55.0], [55.0, 51.0]]));
        plan.paths.push(OpenPath::mark(1, vec![[50.0, 55.0], [50.0, 51.0], [51.0, 50.0], [54.0, 50.0], [55.0, 51.0]]));
        let set = sheet_set(1, &parts, &placed, &spec, &plan, &[], &[], &Default::default(), &BlmSettings::for_spec(&spec, "LC5", "J"), 1);
        let sub = &set.spf.iter().find(|f| f.0.contains("701")).unwrap().1;
        assert_eq!(sub.matches(",0,9)").count(), 1, "{sub}");
        let back: Vec<&str> = sub[sub.find("LASTLINE(").unwrap()..].lines().skip(1).take(6).collect();
        assert!(back[0].starts_with("G01 X") && back[1] == "CORNER", "{sub}");
        assert!(back[2..5].iter().all(|l| l.starts_with("G01 X")) && back[5].starts_with("LASTLINE("), "{sub}");
        // Read back, the run-back move joins the two strokes (BL39).
        assert_eq!(crate::engine::readback::check_set(&set, &parts, &placed, &plan, &[], &[]), Vec::<String>::new());
        // Opened again, the strokes come back as they were.
        let (_, _, marks) = crate::progimport::parse_sub(sub);
        let first: Vec<P> = marks.iter().map(|m| m[0]).collect();
        assert_eq!(marks.len(), 2, "{sub}");
        assert_eq!(first[0], first[1], "{sub}");
        // After a closed stroke the head is there already: no move back, the
        // first straight split by PROFILE (BL78), still no G40.
        plan.paths.truncate(plan.paths.len() - 2);
        plan.paths.push(OpenPath::mark(1, vec![[50.0, 50.0], [60.0, 50.0], [60.0, 60.0], [50.0, 50.0]]));
        plan.paths.push(OpenPath::mark(1, vec![[50.0, 50.0], [50.0, 40.0], [55.0, 40.0]]));
        let set = sheet_set(1, &parts, &placed, &spec, &plan, &[], &[], &Default::default(), &BlmSettings::for_spec(&spec, "LC5", "J"), 1);
        let sub = &set.spf.iter().find(|f| f.0.contains("701")).unwrap().1;
        assert_eq!(sub.matches(",0,9)").count(), 1, "{sub}");
        assert_eq!(sub.matches("G01 G40").count(), 1, "{sub}");
        let on: Vec<&str> = sub[sub.find("LASTLINE(").unwrap()..].lines().skip(1).take(3).collect();
        assert!(on[0].starts_with("G01 X") && on[1] == "PROFILE", "{sub}");
        assert_eq!(crate::engine::readback::check_set(&set, &parts, &placed, &plan, &[], &[]), Vec::<String>::new());
    }

    #[test]
    fn a_cut_off_runs_past_the_sheet_edges_and_the_cut_it_meets() {
        // BL84: from the bottom edge to the top, called 0.02 mm below the
        // sheet, stopping 10 mm before 0.02 mm past the top; an L's short leg
        // runs 0.02 mm past the long cut it meets.
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let plan = crate::cnc::plan(&[], &[], &spec);
        let line = |a: P, b: P| crate::cutoff::CutLine { pts: vec![a, b], kind: crate::cutoff::CutKind::Remnant };
        let set = sheet_set(1, &[], &[], &spec, &plan, &[line([600.0, 0.0], [600.0, 500.0])], &[], &Default::default(), &BlmSettings::for_spec(&spec, "LC5", "J-1"), 1);
        let all: String = set.spf.iter().map(|f| f.1.as_str()).collect();
        assert!(all.contains("ORIG(600,-0.02,0)\r\n"), "{all}");
        assert!(all.contains("PROFILE\r\nG01 X0. Y490.04\r\nHD_DWN_OFF\r\nG01 X0. Y510.04\r\n"), "{all}");
        let set = sheet_set(1, &[], &[], &spec, &plan, &[line([0.0, 300.0], [1000.0, 300.0]), line([300.0, 0.0], [300.0, 300.0])], &[], &Default::default(), &BlmSettings::for_spec(&spec, "LC5", "J-1"), 1);
        let all: String = set.spf.iter().map(|f| f.1.as_str()).collect();
        // BL86: the leg first, then the long cut in the same subprogram,
        // measured from the leg's ORIG.
        assert!(all.contains("ORIG(300,-0.02,0)\r\n") && !all.contains("ORIG(-0.02,300,0)\r\n"), "{all}");
        assert!(all.contains("PROFILE\r\nG01 X0. Y300.04\r\n;\r\nNEXT_L(-290.02,300.02,0,0,3,1,-280.02,300.02,-310.02,300.02)\r\n"), "{all}");
    }

    #[test]
    fn an_open_line_cut_through_is_pierced_at_its_start_with_no_lead_or_compensation() {
        use crate::nest::{Part, Placed};
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let parts = vec![Part { name: "DEMO-001".into(), shape: Shape::Rectangle, w: 200.0, h: 100.0, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let placed = vec![Placed { part: 0, x: 10.0, y: 10.0, w: 200.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() }];
        let mut plan = crate::cnc::plan(&parts, &placed, &spec);
        // BL85: a slit before the outline, then a two-move open line.
        plan.paths.push(OpenPath { part_no: 1, pts: vec![[30.0, 40.0], [42.7, 40.0]], cut: Some((3, 5000.0)), ends: vec![], corners: vec![], plain_end: false, shred: false });
        plan.paths.push(OpenPath { part_no: 1, pts: vec![[42.7, 60.0], [30.0, 60.0], [30.0, 70.0]], cut: Some((3, 5000.0)), ends: vec![], corners: vec![], plain_end: false, shred: false });
        plan.path_before = vec![0, 0];
        let set = sheet_set(1, &parts, &placed, &spec, &plan, &[], &[], &Default::default(), &BlmSettings::for_spec(&spec, "LC5", "J"), 1);
        let sub = &set.spf.iter().find(|f| f.0.contains("701")).unwrap().1;
        let lines: Vec<&str> = sub.lines().collect();
        let at = lines.iter().position(|l| l.starts_with("NEXT_L(")).unwrap();
        // The first thing the part makes: NEXT_L at its start (flag 0), its
        // pierce code and quality 3, then PROFILE and its one move as LASTLINE.
        assert!(lines[at].starts_with("NEXT_L(") && lines[at].ends_with(",0,2,3)"), "{sub}");
        assert_eq!(lines[at + 1], "PROFILE", "{sub}");
        assert!(lines[at + 2].starts_with("LASTLINE(0,0,0,1,"), "{sub}");
        // The second: no compensation word, a G01 after PROFILE, then (after
        // the corner) LASTLINE.
        assert!(lines[at + 3].starts_with("NEXT_L(") && lines[at + 3].ends_with(",1,2,3)"), "{sub}");
        assert_eq!(lines[at + 4], "PROFILE", "{sub}");
        assert!(lines[at + 5].starts_with("G01 X"), "{sub}");
        let last = (at + 6..lines.len()).find(|&i| lines[i].starts_with("LASTLINE(")).unwrap();
        assert!(!lines[at..=last].iter().any(|l| l.contains("G41") || l.contains("G42") || l.contains("G40")), "{sub}");
        // Read back, the program cuts both lines where the plan has them, open.
        assert_eq!(crate::engine::readback::check_set(&set, &parts, &placed, &plan, &[], &[]), Vec::<String>::new());
    }

    #[test]
    fn a_sheet_whose_film_is_burnt_off_first_runs_each_part_and_cut_line_twice() {
        // BL19: the technology's vaporize setting writes R16=1 in every
        // subprogram (parts and cut lines), so the control's IF R16==1 block
        // goes round a second time; without it, R16=chk_pret.
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let parts = vec![Part { name: "P".into(), shape: crate::nest::Shape::Rectangle, w: 100.0, h: 50.0, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let sheet = vec![Placed { part: 0, x: 20.0, y: 20.0, w: 100.0, h: 50.0, turns: 0, mirror: false, spin: Default::default() }];
        let line = crate::cutoff::CutLine { pts: vec![[600.0, 0.0], [600.0, 500.0]], kind: crate::cutoff::CutKind::Remnant };
        let mut plan = crate::cnc::plan_manual(&parts, &sheet, &spec, &[]);
        let set = |plan: &SheetPlan| sheet_set(1, &parts, &sheet, &spec, plan, std::slice::from_ref(&line), &[], &Default::default(), &BlmSettings::for_spec(&spec, "LC5", "J-1"), 1);
        let heads = |s: &BlmSet| s.spf.iter().filter_map(|f| f.1.lines().nth(1).filter(|l| l.starts_with("R16=")).map(str::to_string)).collect::<Vec<_>>();
        assert_eq!(heads(&set(&plan)), ["R16=chk_pret", "R16=chk_pret"]);
        for v in [1, 2] {
            plan.timing.speeds.vaporize = Some(v);
            let s = set(&plan);
            assert_eq!(heads(&s), ["R16=1", "R16=1"]);
            assert!(s.spf.iter().all(|f| !f.1.contains("R16=chk_pret")));
        }
        plan.timing.speeds.vaporize = Some(0);
        assert_eq!(heads(&set(&plan)), ["R16=chk_pret", "R16=chk_pret"]);
    }

    #[test]
    fn a_marking_stroke_whose_first_straight_is_exactly_z028_long_writes_it_whole_before_profile() {
        // BL78: the run is Z028 (4 mm) in; a 4 mm straight (with the float
        // noise of 4.02 − 0.02) is written whole, PROFILE then follows it.
        let mut s = String::new();
        write_path(&mut s, &[[82.58, 0.02], [82.58, 4.02], [82.575, 5.02], [84.975, 7.02], [84.98, 0.02]], false, &[], "", false, PathKind::Mark);
        assert!(s.contains("G01 G40 X82.58 Y4.02\r\nPROFILE\r\nG01 X82.575 Y5.02\r\n"), "{s}");
        let mut s = String::new();
        write_path(&mut s, &[[0.0, 0.0], [0.0, 10.0], [5.0, 10.0]], false, &[], "", false, PathKind::Mark);
        assert!(s.contains("G01 G40 X0. Y4.\r\nPROFILE\r\nG01 X0. Y10.\r\n"), "{s}");
    }

    #[test]
    fn margins_are_the_room_left_around_what_is_written() {
        // BL17: lead-ins and marks count; a line to the edge leaves no room.
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let mut plan = crate::cnc::plan(&[], &[], &spec);
        plan.paths.push(OpenPath::mark(1, vec![[20.0, 30.0], [40.0, 30.0]]));
        let mark = subprogram("M", &plan, 1, [20.0, 30.0]);
        let calls = [(mark.as_str(), [20.0, 30.0], 0.0)];
        assert_eq!(sheet_margins(&calls, &[], &[], 1000.0, 500.0), [960.0, 470.0, 20.0, 30.0]);
        let cut = crate::cutoff::CutLine { pts: vec![[0.0, 100.0], [1000.0, 100.0]], kind: crate::cutoff::CutKind::Remnant };
        assert_eq!(sheet_margins(&calls, &[cut], &[], 1000.0, 500.0), [0.0, 400.0, 0.0, 30.0]);
        assert_eq!(sheet_margins(&[], &[], &[], 1000.0, 500.0), [1000.0, 500.0, 0.0, 0.0]);
        // An arc counts to the top of its bulge, not its ends: a half circle
        // of radius 50 from (100,100) round to (200,100) reaches y = 150, and
        // the call's turn turns it (90° puts it at x = 300 − 150 = 150 left).
        let arc = ";M01\r\nINITPART(1)\r\nNEXT_L(0.,0.,0,2,3)\r\nPROFILE\r\nG02 X100. Y0. I50. J0.\r\nENDGEO\r\n";
        assert_eq!(sheet_margins(&[(arc, [100.0, 100.0], 0.0)], &[], &[], 1000.0, 500.0), [800.0, 350.0, 100.0, 100.0]);
        let m = sheet_margins(&[(arc, [300.0, 100.0], 90.0)], &[], &[], 1000.0, 500.0);
        assert!((m[2] - 250.0).abs() < 1e-9 && (m[0] - 700.0).abs() < 1e-9 && (m[3] - 100.0).abs() < 1e-9 && (m[1] - 300.0).abs() < 1e-9, "{m:?}");
    }

    #[test]
    fn long_edges_between_small_rounded_corners_stay_straight() {
        // BL38: the points of a long edge and its two neighbours lie on a circle,
        // but the edge itself runs far from it.
        for (w, h) in [(300.0, 150.0), (2400.0, 1200.0)] {
            for r in [0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 5.0, 25.0] {
                let pts = rounded_plate(w, h, r);
                let off = stray(&pts, &fit_moves(&pts));
                assert!(off < 0.11, "{w} x {h} R{r}: the program strays {off:.2} mm from the part");
            }
        }
    }

    #[test]
    fn a_point_just_inside_the_circle_counts_against_the_move_limit() {
        // BL38: pieces at the full limit, two points 0.005 mm inside the circle.
        let r = 500.0;
        let step = 2.0 * (1.0f64 - 0.10499 / r).acos();
        let pts: Vec<P> = (0..7).map(|k| {
            let a = k as f64 * step;
            let rr = if k == 1 || k == 2 { r - 0.0049 } else { r };
            [rr * a.cos(), rr * a.sin()]
        }).collect();
        let off = stray(&pts, &fit_moves(&pts));
        assert!(off <= ARC_SPAN_TOL + 1e-6, "strays {off:.4} mm");
    }

    #[test]
    fn straight_sided_shapes_stay_straight() {
        // BL38: half of a 24-sided plate of radius 200 has no curve to fit.
        let pts: Vec<P> = (0..=12).map(|k| {
            let a = k as f64 / 24.0 * std::f64::consts::TAU;
            [200.0 * a.cos(), 200.0 * a.sin()]
        }).collect();
        let m = fit_moves(&pts);
        assert!(m.iter().all(|m| matches!(m, Move::Line(_))), "{m:?}");
    }

    #[test]
    fn curves_split_at_the_drawing_tolerance_still_become_arcs() {
        // BL38: a chord of a true arc may sit the full 0.1 mm import error off it.
        for r in [6.0, 40.0, 100.0, 1000.0, 4000.0] {
            let n = crate::dxf::arc_segments(r, std::f64::consts::PI);
            let pts: Vec<P> = (0..=n).map(|k| {
                let a = k as f64 / n as f64 * std::f64::consts::PI;
                [r * a.cos(), r * a.sin()]
            }).collect();
            let m = fit_moves(&pts);
            assert_eq!(m.len(), 1, "R{r} in {n} pieces: {m:?}");
            assert!(matches!(m[0], Move::Arc { .. }), "R{r}: {m:?}");
        }
    }

    #[test]
    fn circles_become_arcs_and_lines_stay_lines() {
        // A 16-point circle of radius 5 around (10,10), then a straight run.
        let mut pts: Vec<P> = (0..=16).map(|k| {
            let a = k as f64 / 16.0 * std::f64::consts::PI; // half circle
            [10.0 + 5.0 * a.cos(), 10.0 + 5.0 * a.sin()]
        }).collect();
        pts.push([0.0, 0.0]);
        pts.push([-10.0, 0.0]);
        let m = fit_moves(&pts);
        match m[0] {
            Move::Arc { to, center, ccw } => {
                assert!((to[0] - 5.0).abs() < 1e-9 && (center[0] - 10.0).abs() < 1e-6 && ccw);
            }
            _ => panic!("expected an arc, got {:?}", m[0]),
        }
        assert_eq!(m[1..], [Move::Line([0.0, 0.0]), Move::Line([-10.0, 0.0])]);
        // A square has no arcs.
        assert!(fit_moves(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0], [0.0, 0.0]]).iter().all(|m| matches!(m, Move::Line(_))));
    }

    /// The arc fit without the search stopping at the first sharp or reversed
    /// turn: every later point up to the next program end is tried from each
    /// start.
    fn fit_moves_every_end(pts: &[P], ends: &[P]) -> Vec<Move> {
        let mut out = vec![];
        let mut i = 0;
        let last = pts.len().saturating_sub(1);
        let is_end: Vec<bool> = if ends.is_empty() { vec![] } else { pts.iter().map(|q| ends.contains(q)).collect() };
        while i < last {
            let stop = (i + 1..last).find(|&k| is_end.get(k).copied().unwrap_or(false)).unwrap_or(last);
            if !is_end.is_empty() {
                if let Some((center, ccw)) = program_arc(pts, i, stop) {
                    out.push(Move::Arc { to: pts[stop], center, ccw });
                    i = stop;
                    continue;
                }
            }
            let mut best = None;
            let mut j = i + ARC_MIN_MOVES;
            while j <= stop {
                match arc_fit(pts, i, j, adi().arc_tol.min(ARC_TOL)) {
                    Some(f) => best = Some((j, f)),
                    None if best.is_some() => break,
                    None => {}
                }
                j += 1;
            }
            match best {
                Some((j, (center, ccw))) => {
                    out.push(Move::Arc { to: pts[j], center: arc_centre(pts, i, j, center), ccw });
                    i = j;
                }
                None => {
                    out.push(Move::Line(pts[i + 1]));
                    i += 1;
                }
            }
        }
        out
    }

    fn same_moves(a: &[Move], b: &[Move]) -> bool {
        let bits = |p: P| [p[0].to_bits(), p[1].to_bits()];
        a.len() == b.len()
            && a.iter().zip(b).all(|(m, n)| match (*m, *n) {
                (Move::Line(p), Move::Line(q)) => bits(p) == bits(q),
                (Move::Arc { to, center, ccw }, Move::Arc { to: t2, center: c2, ccw: w2 }) => bits(to) == bits(t2) && bits(center) == bits(c2) && ccw == w2,
                _ => false,
            })
    }

    #[test]
    fn stopping_the_arc_search_at_a_sharp_or_reversed_turn_fits_the_same_moves() {
        // BL38: the same moves, bit for bit, on many made-up paths: gear teeth,
        // wavy edges, polylined circles and arcs between straights, corners,
        // repeated points, short paths and random zig-zags.
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let tau = std::f64::consts::TAU;
        let mut paths: Vec<Vec<P>> = vec![vec![], vec![[0.0, 0.0]], vec![[0.0, 0.0], [1.0, 0.0]], vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]];
        for case in 0..240 {
            let n = 3 + (rnd() * 400.0) as usize;
            let mut pts: Vec<P> = vec![];
            match case % 6 {
                // Gear: teeth of a few points each around a circle.
                0 => {
                    let tooth = 2 + (rnd() * 12.0) as usize;
                    let (r, h) = (20.0 + rnd() * 400.0, rnd() * 10.0);
                    for k in 0..n {
                        let a = k as f64 / n as f64 * tau;
                        let ph = (k % tooth) as f64 / tooth as f64;
                        let rr = r + if ph < 0.5 { h } else { 0.0 } + 0.3 * h * (ph * tau).sin();
                        pts.push([rr * a.cos(), rr * a.sin()]);
                    }
                }
                // Wave: a gently bending edge, turning both ways.
                1 => {
                    let (amp, per) = (rnd() * 30.0, 5.0 + rnd() * 200.0);
                    for k in 0..n {
                        let x = k as f64 * (0.2 + rnd() * 2.0);
                        pts.push([x, amp * (x / per * tau).sin()]);
                    }
                }
                // Polylined circle, closed, sometimes with its points nudged.
                2 => {
                    let r = 0.5 + rnd() * 300.0;
                    let noise = if rnd() < 0.5 { 0.0 } else { rnd() * 0.01 };
                    let m = n.max(8);
                    for k in 0..m {
                        let a = k as f64 / m as f64 * tau;
                        pts.push([r * a.cos() + noise * (rnd() - 0.5), r * a.sin() + noise * (rnd() - 0.5)]);
                    }
                    pts.push(pts[0]);
                }
                // Arcs of either hand joined by straight runs and corners.
                3 => {
                    let mut at = [0.0, 0.0];
                    let mut dir: f64 = 0.0;
                    while pts.len() < n {
                        pts.push(at);
                        if rnd() < 0.5 {
                            let (r, sweep) = (1.0 + rnd() * 100.0, (rnd() - 0.5) * 1.8 * tau);
                            let steps = 3 + (rnd() * 40.0) as usize;
                            let c = [at[0] - r * dir.sin() * sweep.signum(), at[1] + r * dir.cos() * sweep.signum()];
                            let a0 = (at[1] - c[1]).atan2(at[0] - c[0]);
                            for s in 1..=steps {
                                let a = a0 + sweep * s as f64 / steps as f64;
                                pts.push([c[0] + r * a.cos(), c[1] + r * a.sin()]);
                            }
                            dir += sweep;
                            at = *pts.last().unwrap();
                            pts.pop();
                        } else {
                            let len = rnd() * 50.0;
                            at = [at[0] + len * dir.cos(), at[1] + len * dir.sin()];
                            dir += (rnd() - 0.5) * tau * 0.6;
                        }
                    }
                }
                // Random zig-zag with repeated points.
                4 => {
                    let mut at = [0.0, 0.0];
                    for _ in 0..n {
                        pts.push(at);
                        if rnd() < 0.1 {
                            pts.push(at);
                        }
                        at = [at[0] + (rnd() - 0.5) * 10.0, at[1] + (rnd() - 0.5) * 10.0];
                    }
                }
                // A spiral turning one way, gently: no arc fits, nothing stops the search.
                _ => {
                    let (step, grow) = (0.01 + rnd() * 0.2, 1.0 + rnd() * 5.0);
                    for k in 0..n {
                        let a = k as f64 * step;
                        let r = 5.0 + a * grow;
                        pts.push([r * a.cos(), r * a.sin()]);
                    }
                }
            }
            paths.push(pts);
        }
        for (k, pts) in paths.iter().enumerate() {
            let (fast, every) = (fit_moves(pts), fit_moves_every_end(pts, &[]));
            assert!(same_moves(&fast, &every), "path {k} ({} points): {} moves vs {}", pts.len(), fast.len(), every.len());
            // BL83: the same with program ends at some of the points.
            let ends: Vec<P> = pts.iter().copied().filter(|_| rnd() < 0.08).collect();
            let (fast, every) = (fit_moves_at(pts, &ends), fit_moves_every_end(pts, &ends));
            assert!(same_moves(&fast, &every), "path {k} with {} ends: {} moves vs {}", ends.len(), fast.len(), every.len());
        }
    }

    #[test]
    fn subprogram_points_round_to_the_machine_step_and_circles_keep_their_centre() {
        // BL82: A005 0.005 → every point on a 0.005 grid; no step → as is.
        assert_eq!(grid_point([19.0528, 180.7024], 0.005), [19.055, 180.7]);
        assert_eq!(grid_point([-0.001, 3.3775], 0.005), [0.0, 3.38]);
        assert!(grid_point([-0.001, 0.0], 0.005)[0].is_sign_positive(), "no -0 written");
        assert_eq!(grid_point([1.2345678, 2.0], 0.0), [1.2345678, 2.0]);
        // A round hole read from a program whose halves were rounded on
        // their own (radius 3.38 one way, 3.375 the other): the circle's
        // centre stays where the program had it, the opposite point too.
        let c = [19.05, 177.325];
        let mut pts = crate::progimport::arc_points([19.05, 173.945], [19.05, 180.7], c, true);
        pts.extend(crate::progimport::arc_points([19.05, 180.7], [19.05, 173.945], c, true));
        pts.insert(0, [19.05, 173.945]);
        let m = whole_circle_past(&pts, None).expect("a whole circle").iter().map(|m| move_on_grid_at(m, 0.005)).collect::<Vec<_>>();
        match m[0] {
            Move::Arc { to, center, ccw } => assert_eq!((to, center, ccw), ([19.05, 180.7], c, true)),
            _ => panic!("{m:?}"),
        }
    }

    #[test]
    fn reads_the_posts_own_settings_and_trims_by_edge() {
        let p = AdiParams::parse("Z039 12.0 ; neg\nZ040 8.0 ; pos\nZ043 100.0 ;\n", "A005 0.01 ;\n");
        assert_eq!(p, AdiParams { trim_neg: 12.0, trim_pos: 8.0, corner_deg: 100.0, arc_tol: 0.01, no_lead_run: NO_LEAD_COMP_RUN, grid: 0.01 });
        assert_eq!(AdiParams::parse("", ""), AdiParams::default());
        assert_eq!(trim_side([0.0, 300.0], 1000.0, 500.0), Some(1));
        assert_eq!(trim_side([300.0, 500.0], 1000.0, 500.0), Some(4));
        assert_eq!(trim_side([300.0, 200.0], 1000.0, 500.0), None);
        // Right edge to left edge with 12 / 8: approach 8 outside on the right,
        // start 12 inside, stop 10 before the left edge, exit 12 past it.
        let s = final_cut_sub([1000.0, 200.0], [0.0, 200.0], 1000.0, 500.0, &p).unwrap();
        assert!(s.contains("NEXT_L(-12,0,0,0,3,1,-20,0,8,0)\r\nG01 G40 X-12. Y0.\r\nPROFILE\r\nG01 X-990. Y0.\r\nHD_DWN_OFF\r\nG01 X-1012. Y0.\r\n"), "{s}");
        assert!(final_cut_sub([300.0, 200.0], [0.0, 200.0], 1000.0, 500.0, &p).is_none());
    }

    #[test]
    fn a_cut_off_line_is_written_like_the_lc5_example() {
        // The example's FINAL_CUT: ORIG(172.4,-0.02), 1219.24 long in +Y.
        // Sheet 1200.15 x 1219.2; the line from the bottom edge to the top.
        let s = final_cut_sub([172.4, -0.02], [172.4, 1219.22], 1200.15, 1219.2, &AdiParams::default()).unwrap();
        assert!(s.contains("INITPART(1)\r\n;\r\nNEXT_L(0,10,0,0,3,1,0,20,0,-10)\r\nG01 G40 X0. Y10.\r\nPROFILE\r\nG01 X0. Y1209.24\r\nHD_DWN_OFF\r\nG01 X0. Y1229.24\r\nENDGEO\r\n"), "{s}");
    }

    #[test]
    fn a_part_in_a_hole_is_called_before_its_frame() {
        // CO2: the frame's empty hole picked first, then its outside. The plan
        // cuts the empty hole, the part in the other hole, then the rest of the
        // frame; the frame's call (all of it) must still follow the part.
        let r = |x0: f64, y0: f64, x1: f64, y1: f64| vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        let g = crate::dxf::CustomGeo { w: 400.0, h: 200.0, outline: r(0.0, 0.0, 400.0, 200.0), holes: vec![r(20.0, 20.0, 180.0, 180.0), r(220.0, 20.0, 380.0, 180.0)], fills: vec![], hole_fills: vec![], marks: vec![], texts: vec![], contours: vec![], hand_order: vec![], program_leads: vec![], program_ends: vec![], program_corners: vec![], program_end_joints: vec![], program_origin: None, program_splits: vec![], program_plain_ends: vec![], program_joints: vec![] };
        let p = |name: &str, shape, w, h, custom| Part { name: name.into(), shape, w, h, qty: 1, rotate: false, color: 0, tech: None, custom, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] };
        let parts = vec![p("FRAME", Shape::Custom, 400.0, 200.0, Some(std::sync::Arc::new(g))), p("TAB", Shape::Rectangle, 50.0, 50.0, None)];
        let sheet = vec![Placed { part: 0, x: 10.0, y: 10.0, w: 400.0, h: 200.0, turns: 0, mirror: false, spin: Default::default() }, Placed { part: 1, x: 285.0, y: 85.0, w: 50.0, h: 50.0, turns: 0, mirror: false, spin: Default::default() }];
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let picks = [crate::cnc::ManualCut { placed: 0, contour: 0, start: [30.0, 100.0], reverse: false, whole: None }, crate::cnc::ManualCut { placed: 0, contour: 2, start: [10.0, 100.0], reverse: false, whole: None }];
        let plan = crate::cnc::plan_manual(&parts, &sheet, &spec, &picks);
        let s = sheet_set(1, &parts, &sheet, &spec, &plan, &[], &[], &Default::default(), &BlmSettings::for_spec(&spec, "LC5", "J-1"), 1);
        let main = &s.spf[0].1;
        // Subprograms are numbered in the order they are first called (BL81).
        assert!(main.find("J1X1701_spf").unwrap() < main.find("J1X1702_spf").unwrap(), "{main}");
        assert!(s.spf[1].0 == "J1X1701.SPF" && s.spf[1].1.contains(";TAB\r\n"), "{:?}", s.spf[1]);
    }

    #[test]
    fn the_lc5_settings_name_the_jobs_gas_and_never_call_oxygen_2() {
        // GS10, GS11: the job's gas from the list; mild steel isn't oxygen by
        // itself any more (the old fallback numbered it 2).
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: Some(crate::gas::Gas::Oxygen), pick: Default::default(), sheet_list: vec![] };
        let s = BlmSettings::for_spec(&spec, "LC5", "J-1");
        assert_eq!((s.gas_id, s.gas_name.as_str()), (3, "Oxygen"));
        let s = BlmSettings::for_spec(&SheetSpec { gas: None, ..spec }, "LC5", "J-1");
        assert_eq!((s.gas_id, s.gas_name.as_str()), (1, "Nitrogen"));
    }

    #[test]
    fn a_piece_before_a_micro_joint_says_how_long_the_gap_is() {
        // BL76: 0.09 < gap <= 5 mm is passed on; outside that, a 1.
        assert_eq!(LastLine::END.text(), "0,0,0");
        assert_eq!(LastLine::before_gap(0.8, 0.0).text(), "0,0.,0.8");
        assert_eq!(LastLine::before_gap(2.0, 1.004).text(), "0,1.004,2.");
        assert_eq!(LastLine::before_gap(0.05, 1.0).text(), "1,1.,0.");
        assert_eq!(LastLine::before_gap(6.0, 0.0).text(), "1,0.,0.");
        // The end micro-joint keeps its own form (BL43).
        assert_eq!(LastLine::contour_end(Some(0.0), 0.0).text(), "1,0.,0");
        // The lead's arc radius only for a straight line and an arc that
        // carries straight on from it.
        let arc: Vec<P> = (0..=8).map(|k| { let a = std::f64::consts::FRAC_PI_2 * k as f64 / 8.0; [5.0 + 2.0 * a.sin(), 2.0 - 2.0 * a.cos()] }).collect();
        let mut lead = vec![[0.0, 0.0]];
        lead.extend(arc.iter().map(|q| [q[0], q[1]]));
        lead[1] = [5.0, 0.0];
        assert!((lead_arc_radius(&lead) - 2.0).abs() < 0.01, "{}", lead_arc_radius(&lead));
        assert_eq!(lead_arc_radius(&[[0.0, 0.0], [5.0, 0.0]]), 0.0);
    }

    /// A 100 × 50 plate cut anticlockwise from its corner at (0, 0) with a
    /// straight lead-in, for the micro-joint tests.
    fn jointed_plate() -> crate::cnc::Contour {
        let parts = vec![Part { name: "DEMO-001".into(), shape: Shape::Rectangle, w: 100.0, h: 50.0, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let sheet = vec![Placed { part: 0, x: 10.0, y: 10.0, w: 100.0, h: 50.0, turns: 0, mirror: false, spin: Default::default() }];
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 10.0, gap: 10.0, material: 1, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let mut c = crate::cnc::plan(&parts, &sheet, &spec).contours.remove(0);
        c.points = vec![[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]];
        c.lead_in = [-3.0, -3.0];
        c.lead_path = vec![[-3.0, -3.0], [0.0, 0.0]];
        (c.lead_out, c.overlap, c.end_micro, c.closing, c.smooth_join) = (None, 0.0, None, false, false);
        c.lead_out_path.clear();
        c.loops.clear();
        c.ends.clear();
        c.corners.clear();
        c
    }

    fn joint_text(c: &crate::cnc::Contour) -> Vec<String> {
        let mut s = String::new();
        write_joint_pieces(&mut s, c, &|q| q, " G42", true, PathKind::Cut { pierce: 2, quality: 3 });
        s.lines().map(str::to_string).collect()
    }

    #[test]
    fn a_micro_joint_with_a_lead_in_pierces_off_the_part_and_cuts_in_to_the_gaps_end() {
        // BL76, as the shop's real programs have it: the gap's length before
        // the gap, then a pierce at the lead-in's start, the lead-in with the
        // compensation word, PROFILE and CORNER.
        let mut c = jointed_plate();
        c.joints = vec![(120.0, 120.4)];
        c.joint_leads = vec![(vec![[100.0, 20.0]], vec![[105.0, 20.4], [100.0, 20.4]])];
        assert_eq!(
            joint_text(&c),
            [
                "NEXT_L(-3.,-3.,0,2,3)", "G01 G42 X0. Y0.", "PROFILE", "G01 X100. Y0.", "CORNER",
                "LASTLINE(0,0.,0.4,1,100.,0.,100.,20.,0,0)",
                "NEXT_L(105.,20.4,1,2,3)", "G01 G42 X100. Y20.4", "PROFILE", "CORNER",
                "G01 X100. Y50.", "CORNER", "G01 X0. Y50.", "CORNER",
                "LASTLINE(0,0,0,1,0.,50.,0.,0.,0,0)",
            ]
        );
        // An inclined lead-in comes from beyond the gap, so it turns back
        // sharply onto the cut: CORNER there too. Its gap is measured between
        // the written points.
        c.joints = vec![(120.0, 120.3)];
        c.joint_leads = vec![(vec![[100.0, 20.0]], vec![[102.0, 22.3], [100.0, 20.3]])];
        let t = joint_text(&c);
        assert_eq!(t[5..10], ["LASTLINE(0,0.,0.3,1,100.,0.,100.,20.,0,0)", "NEXT_L(102.,22.3,1,2,3)", "G01 G42 X100. Y20.3", "PROFILE", "CORNER"], "{t:?}");
    }

    #[test]
    fn a_micro_joints_lead_out_is_the_last_move_before_its_gap() {
        // BL76: the cut runs to where the gap starts as a plain move, and
        // the lead-out is the LASTLINE, its distance from the lead-out's end
        // to where the cut goes on.
        let mut c = jointed_plate();
        c.joints = vec![(120.0, 120.4)];
        c.joint_leads = vec![(vec![[100.0, 20.0], [103.0, 20.0]], vec![[105.0, 20.4], [100.0, 20.4]])];
        assert_eq!(
            joint_text(&c),
            [
                "NEXT_L(-3.,-3.,0,2,3)", "G01 G42 X0. Y0.", "PROFILE", "G01 X100. Y0.", "CORNER", "G01 X100. Y20.", "CORNER",
                "LASTLINE(0,0.,3.027,1,100.,20.,103.,20.,0,0)",
                "NEXT_L(105.,20.4,1,2,3)", "G01 G42 X100. Y20.4", "PROFILE", "CORNER",
                "G01 X100. Y50.", "CORNER", "G01 X0. Y50.", "CORNER",
                "LASTLINE(0,0,0,1,0.,50.,0.,0.,0,0)",
            ]
        );
        // One that ends further than 5 mm from there: the distance is to the
        // contour's first point, and none when that is further still.
        c.joint_leads[0].0[1] = [108.0, 20.0];
        assert!(joint_text(&c).contains(&"LASTLINE(1,0.,0.,1,100.,20.,108.,20.,0,0)".to_string()), "{:?}", joint_text(&c));
        c.joints = vec![(3.0, 3.4)];
        c.joint_leads = vec![(vec![[3.0, 0.0], [3.0, -4.0]], vec![[8.0, -5.0], [8.0, 0.0]])];
        assert!(joint_text(&c).contains(&"LASTLINE(0,0.,5.,1,3.,0.,3.,-4.,0,0)".to_string()), "{:?}", joint_text(&c));
    }

    #[test]
    fn a_contours_own_lead_out_is_a_last_move_after_its_last() {
        // BL94: after a micro-joint's last piece and with none, as one move
        // or as an arc and a straight, whose last is the LASTLINE.
        let mut c = jointed_plate();
        let whole = |c: &crate::cnc::Contour| -> Vec<String> {
            let (past, out) = cut_tail(c);
            let mut s = String::new();
            write_cut(&mut s, &c.points, true, &c.lead_path, " G42", true, PathKind::Cut { pierce: 2, quality: 3 }, LastLine::contour_end(None, 0.0), &[], &[], (&past, &out), false);
            s.lines().map(str::to_string).collect()
        };
        c.lead_out_path = vec![[0.0, 0.0], [0.0, -4.0]];
        let end = ["LASTLINE(0,0,0,1,0.,50.,0.,0.,0,0)", "LASTLINE(0,0,0,1,0.,0.,0.,-4.,0,0)"];
        assert!(whole(&c).ends_with(&end.map(String::from)), "{:?}", whole(&c));
        c.joints = vec![(120.0, 120.4)];
        c.joint_leads = vec![(vec![[100.0, 20.0]], vec![[105.0, 20.4], [100.0, 20.4]])];
        assert!(joint_text(&c).ends_with(&end.map(String::from)), "{:?}", joint_text(&c));
        // A quarter circle of radius 2 off the corner, then 3 mm straight.
        c.lead_out_path = (0..=16).map(|k| { let a = std::f64::consts::FRAC_PI_2 * k as f64 / 16.0; [-2.0 + 2.0 * a.cos(), -2.0 * a.sin()] }).chain([[-5.0, -2.0]]).collect();
        let end = ["LASTLINE(0,0,0,1,0.,50.,0.,0.,0,0)", "G02 X-2. Y-2. I-2. J0.", "LASTLINE(0,0,0,1,-2.,-2.,-5.,-2.,0,0)"];
        assert!(joint_text(&c).ends_with(&end.map(String::from)), "{:?}", joint_text(&c));
        (c.joints, c.joint_leads) = (vec![], vec![]);
        assert!(whole(&c).ends_with(&end.map(String::from)), "{:?}", whole(&c));
    }

    #[test]
    fn a_cut_that_stops_short_of_its_start_is_written_that_far() {
        // BL94: system compensation can end a cut before its start.
        let mut c = jointed_plate();
        c.overlap = -0.5;
        assert_eq!(joint_text(&c).last().unwrap(), "LASTLINE(0,0,0,1,0.,50.,0.,0.5,0,0)");
    }

    #[test]
    fn a_plain_micro_joint_says_how_far_on_the_next_move_ends() {
        // BL76: the distance is to the end of the first move after the gap,
        // not the gap's length; PROFILE comes before that move, which
        // carries the compensation word whole.
        let mut c = jointed_plate();
        c.joints = vec![(120.0, 120.3)];
        let t = joint_text(&c);
        assert_eq!(t[5..9], ["LASTLINE(1,0.,0.,1,100.,0.,100.,20.,0,0)", "NEXT_L(100.,20.3,1,2,3)", "PROFILE", "G01 G42 X100. Y50."], "{t:?}");
        // 3 mm short of the corner the next move ends 2.7 mm on.
        c.joints = vec![(147.0, 147.3)];
        let t = joint_text(&c);
        assert_eq!(t[5..9], ["LASTLINE(0,0.,3.,1,100.,0.,100.,47.,0,0)", "NEXT_L(100.,47.3,1,2,3)", "PROFILE", "G01 G42 X100. Y50."], "{t:?}");
        // Two joints: each piece between them is written the same way.
        c.joints = vec![(120.0, 120.3), (170.0, 170.3)];
        let t = joint_text(&c);
        assert_eq!(t.iter().filter(|l| l.starts_with("NEXT_L(")).count(), 3, "{t:?}");
        assert_eq!(t.iter().filter(|l| l.contains(" G42 ")).count(), 3, "{t:?}");
    }

    #[test]
    fn a_contour_that_starts_at_its_joint_ends_with_the_gap_left_to_its_start() {
        // MJ5 with a lead-in only: the cut starts with the joint's lead-in
        // and stops the gap short of where it began.
        let mut c = jointed_plate();
        c.points = vec![[100.0, 20.4], [100.0, 50.0], [0.0, 50.0], [0.0, 0.0], [100.0, 0.0]];
        c.lead_in = [105.0, 20.4];
        c.lead_path = vec![[105.0, 20.4], [100.0, 20.4]];
        c.closing = true;
        c.joints = vec![(299.6, 300.0)];
        c.joint_leads = vec![(vec![[100.0, 20.0]], vec![[105.0, 20.4], [100.0, 20.4]])];
        let t = joint_text(&c);
        assert_eq!(t[..4], ["NEXT_L(105.,20.4,0,2,3)", "G01 G42 X100. Y20.4", "PROFILE", "CORNER"], "{t:?}");
        assert_eq!(t.last().unwrap(), "LASTLINE(0,0.,0.4,1,100.,0.,100.,20.,0,0)", "{t:?}");
        assert_eq!(t.iter().filter(|l| l.starts_with("NEXT_L(")).count(), 1, "{t:?}");
    }

    #[test]
    fn an_arc_before_a_joint_with_a_lead_in_gives_the_distance_to_the_contours_start() {
        // BL76, as the shop's real programs have it for an arc.
        let mut c = jointed_plate();
        // A quarter round of radius 20 at the plate's second corner.
        let arc: Vec<P> = (0..=16).map(|k| { let a = std::f64::consts::FRAC_PI_2 * k as f64 / 16.0; [80.0 + 20.0 * a.sin(), 20.0 - 20.0 * a.cos()] }).collect();
        c.points = [vec![[0.0, 0.0]], arc, vec![[100.0, 50.0], [0.0, 50.0]]].concat();
        let to_arc_end = 80.0 + 20.0 * std::f64::consts::FRAC_PI_2;
        // Its chords are a hair shorter than the arc.
        let per_to: f64 = c.points.windows(2).take(17).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
        assert!((per_to - to_arc_end).abs() < 0.1);
        c.joints = vec![(per_to, per_to + 0.4)];
        c.joint_leads = vec![(vec![[100.0, 20.0]], vec![[105.0, 20.4], [100.0, 20.4]])];
        let t = joint_text(&c);
        let last = t.iter().find(|l| l.starts_with("LASTLINE(0,0.,")).unwrap_or_else(|| panic!("{t:?}"));
        // From (100, 20) back to the start at (0, 0).
        assert!(last.starts_with("LASTLINE(0,0.,101.98,3,80.,0.,100.,20.,"), "{t:?}");
    }

    #[test]
    fn writes_the_lc5_set_and_a_readable_zip() {
        let parts = vec![Part { name: "BLANK".into(), shape: Shape::Rectangle, w: 100.0, h: 50.0, qty: 2, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let sheet = vec![Placed { part: 0, x: 10.0, y: 10.0, w: 100.0, h: 50.0, turns: 0, mirror: false, spin: Default::default() }, Placed { part: 0, x: 10.0, y: 70.0, w: 100.0, h: 50.0, turns: 0, mirror: false, spin: Default::default() }];
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 10.0, gap: 10.0, material: 1, thickness: 6.35, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let plan = crate::cnc::plan(&parts, &sheet, &spec);
        let set = BlmSettings::for_spec(&spec, "LC5 YLS6000", "J-1");
        let s = sheet_set(1, &parts, &sheet, &spec, &plan, &[], &[], &Default::default(), &set, 1);
        let names: Vec<&str> = s.spf.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, vec!["J1X1.SPF", "J1X1701.SPF", "J1X1LIS.SPF"]);
        let main = &s.spf[0].1;
        assert!(main.starts_with(";ADILAS\r\n;STAINLESS,1000,500,6.35\r\n"));
        // BL77: the subprogram starts at the lowest-left point it writes,
        // here its lead-in's start, 7 mm left of the plate, and its
        // lead-out's end, 5 mm below it.
        assert!(main.contains("INITNEST\r\nORIG(3,5,0)\r\nN1 CALL\"/_n_wks_dir/_n_sheet_wpd/_n_J1X1701_spf\"\r\nORIG(3,65,0)\r\nN2 CALL"), "{main}");
        assert!(main.ends_with("ENDNEST\r\nRET\r\n"));
        let sub = &s.spf[1].1;
        assert!(sub.starts_with(";M01\r\nR16=chk_pret\r\nCICLA:\r\nINITPART(1)\r\n;BLANK\r\nNEXT_L("));
        assert!(sub.contains("PROFILE\r\n") && sub.contains("LASTLINE(0,0,0,1,") && sub.contains("CORNER\r\n"));
        assert!(sub.ends_with("ENDGEO\r\nIF R16==1\r\n\t  STOPRE\r\n\t  R16=0\r\n   GOTOB CICLA\r\nENDIF\r\nENDPART\r\nRET\r\n"));
        // The list names the sheet and part programs, not itself (as in the LC5 example).
        assert_eq!(s.spf[2].1, "J1X1.SPF\r\nJ1X1701.SPF\r\n");
        assert!(s.warning.is_none());
        assert!(s.xml.contains("<NestingName>J1X1</NestingName>") && s.xml.contains("<CNCSub>J1X1701.SPF</CNCSub>") && s.xml.contains("<Quantity>2</Quantity>"));
        assert!(s.xml.contains("\t\t\t<Id3>1</Id3>") && s.xml.contains("\t\t\t<Id2>1</Id2>"));
        // The zip: local header, deflated entries that unpack to the files.
        let z = zip(&s.spf);
        assert_eq!(&z[0..4], &[0x50, 0x4b, 0x03, 0x04]);
        let mut at = 0;
        for (name, text) in &s.spf {
            let n = u16::from_le_bytes([z[at + 26], z[at + 27]]) as usize;
            let size = u32::from_le_bytes([z[at + 18], z[at + 19], z[at + 20], z[at + 21]]) as usize;
            assert_eq!(&z[at + 30..at + 30 + n], name.as_bytes());
            let data = miniz_oxide::inflate::decompress_to_vec(&z[at + 30 + n..at + 30 + n + size]).unwrap();
            assert_eq!(data, text.as_bytes());
            at += 30 + n + size;
        }
    }
}
