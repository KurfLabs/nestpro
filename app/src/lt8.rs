//! Programs for the BLM LT8 tube laser (TUB-13), written the way the
//! maker's own tube post writes them for machine software 02.01, so the
//! program for a part can be checked line by line against the maker's
//! (`engine/tubebench.rs`).
//!
//! Input: the part's cut paths as the tube CAD hands them over
//! (`engine/tubecam.rs`) and the machine's own settings file (`Machine`).
//! Output: one main program, a list of cycle calls with part coordinates
//! and a tool vector per point (TL66); the control turns the tube and
//! moves the head. Lines end CR LF.
//!
//! See MECHANICS.md "BLM LT8 tube programs" for the rules (TL…).

pub(crate) const POST_VERSION: &str = "PPLaserTube.5.2.0.0";
pub(crate) mod compensation;
mod crop;
mod face_settings;
mod joints;
mod machine;
pub(crate) use machine::{ToolTables,ToolRow};
pub(crate) use machine::{Applied as SettingCheck,Catalogue as TargetCatalogue,Selection as ToolSelection};
pub(crate) mod options;
pub mod motion;
pub mod setup;
pub mod restart;
pub mod trace;
pub(crate) mod rapid;
mod trim;
pub(crate) use machine::{Enabled, Target};
pub(crate) use trim::{end_shape, inspect_trim};
pub use trim::{straight_trim, weld_clean, weld_eligible};

/// The machine's settings, read from its settings file (an ini with
/// `[Parameters]` and `[hardware]` sections). Every value the post uses has
/// the post's own default for when the key is missing.
#[derive(Clone, Debug, Default)]
pub struct Machine {
    /// (section, key, value), sections and keys as written.
    pub keys: Vec<(String, String, String)>,
}

impl Machine {
    pub fn from_ini(text: &str) -> Machine {
        let mut keys = Vec::new();
        let mut section = String::new();
        for line in text.lines() {
            // TL164: `;;` starts a comment.
            let l = line.split(";;").next().unwrap_or("").trim();
            if l.is_empty() || l.starts_with(';') {
                continue;
            }
            if let Some(s) = l.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                section = s.trim().to_string();
            } else if let Some(eq) = l.find('=') {
                keys.push((section.clone(), l[..eq].trim().to_string(), l[eq + 1..].trim().to_string()));
            }
        }
        Machine { keys }
    }
    /// A key's text (section and key matched without regard to case).
    pub fn text(&self, section: &str, key: &str) -> Option<&str> {
        self.keys.iter().find(|(s, k, _)| s.eq_ignore_ascii_case(section) && k.eq_ignore_ascii_case(key)).map(|(_, _, v)| v.as_str())
    }
    /// A number; the default when the key is missing or not a number
    /// (TL164, TL341. Stop at a single semicolon. Keep only signs,
    /// digits and the decimal point before reading the numeric prefix.)
    pub fn num(&self, section: &str, key: &str, default: f64) -> f64 {
        self.text(section, key).and_then(ini_number).unwrap_or(default)
    }
    pub fn int(&self, section: &str, key: &str, default: i64) -> i64 {
        self.num(section, key, default as f64).round_ties_even() as i64
    }
    /// On or off (TL164): on when the text says `true` or its number is
    /// above 0.
    pub fn flag(&self, section: &str, key: &str, default: bool) -> bool {
        match self.text(section, key) {
            Some(v) => v.replace(' ', "").to_ascii_lowercase().contains("true") || ini_number(v).is_some_and(|n| n > 0.0),
            None => default,
        }
    }
    /// TL342. Unlike a normal switch, this override reads a numeric
    /// string. A missing selection defaults on for software 02.01.
    pub(crate) fn compensation_enabled(&self) -> bool {
        let Some(v) = self.text("Parameters", "bTrcOn").filter(|v| !v.trim().is_empty()) else { return true };
        numeric_prefix(&v.trim().replace(',', ".")).unwrap_or(0.) != 0.
    }
    /// The machine's laser is a fibre laser (TL166).
    pub fn fiber(&self) -> bool {
        self.hardware() > (1, 2, 0) && (40..=59).contains(&self.int("Parameters", "iLaserType", 0))
    }
    /// Coordinate decimals (TL70).
    pub fn point_dec(&self) -> i32 {
        self.int("Parameters", "iDecimaliPunti", 4).clamp(0, 15) as i32
    }
    /// Tool-vector decimals (TL70).
    pub fn vector_dec(&self) -> i32 {
        self.int("Parameters", "iDecimaliVersori", 6).clamp(0, 15) as i32
    }
    /// The head tilts (writes the tool vector's X part) (TL113).
    pub fn tilts(&self) -> bool {
        self.flag("hardware", "b2D3DValue", false)
    }
}

/// A number from the settings file (TL164).
fn ini_number(v: &str) -> Option<f64> {
    let t: String = v.split(';').next().unwrap_or("").chars().filter(|c| "+-.0123456789".contains(*c)).collect();
    numeric_prefix(&t)
}

fn numeric_prefix(s: &str) -> Option<f64> {
    let mut dot = false;
    let end = s
        .bytes()
        .enumerate()
        .find_map(|(i, c)| match c {
            b'+' | b'-' if i == 0 => None,
            b'0'..=b'9' => None,
            b'.' if !dot => {
                dot = true;
                None
            }
            _ => Some(i),
        })
        .unwrap_or(s.len());
    s.get(..end)?.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Round half to even at `dec` decimals, the post's rounding (TL69).
pub fn round_to(v: f64, dec: i32) -> f64 {
    if !v.is_finite() || v.abs() >= 1e16 {
        return v;
    }
    let p = 10f64.powi(dec.clamp(0, 15));
    (v * p).round_ties_even() / p
}

/// A number as the post prints it (TL69): rounded half to even at `dec`
/// decimals, trailing zeros and a trailing point dropped, `.` as the
/// decimal point, and no minus sign on a zero.
pub fn num(v: f64, dec: i32) -> String {
    let dec = dec.clamp(0, 15);
    let r = round_to(v, dec);
    if r == 0.0 || !r.is_finite() {
        return "0".into();
    }
    let mut s = format!("{:.*}", dec as usize, r);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".into();
    }
    s
}

/// `num` at 3 decimals, the post's default.
pub fn num3(v: f64) -> String {
    num(v, 3)
}


// ---------------------------------------------------------------------------
// The main program.
// ---------------------------------------------------------------------------

use crate::engine::tubecam::{face, geo, CamPoint, TubeCam};

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V3) -> V3 {
    let l = length(a);
    if l == 0.0 {
        a
    } else {
        [a[0] / l, a[1] / l, a[2] / l]
    }
}
fn dist(a: V3, b: V3) -> f64 {
    length(sub(a, b))
}
/// The angle between two directions (degrees); 90 when either is zero.
fn angle_deg(a: V3, b: V3) -> f64 {
    let (la, lb) = (length(a), length(b));
    let mut c = if la != 0.0 && lb != 0.0 { dot(a, b) / (la * lb) } else { 0.0 };
    c = c.clamp(-1.0, 1.0);
    c.acos() * 180.0 / std::f64::consts::PI
}
/// `v` mod `m`, always in [0, m).
fn modulo(v: f64, m: f64) -> f64 {
    if m == 0.0 {
        return v;
    }
    let r = v % m;
    if r * m < 0.0 {
        m + r
    } else {
        r
    }
}
/// The tube's turn that brings a tool direction up (degrees, 0 = +Z,
/// 90 = +Y) (TL frame).
fn turn_of(v: V3) -> f64 {
    let (y, z) = (v[1], v[2]);
    let t = (y / z).atan().abs().to_degrees();
    let a = if z > 0.0 {
        if y > 0.0 {
            t
        } else if y == 0.0 {
            0.0
        } else {
            360.0 - t
        }
    } else if z == 0.0 {
        if y > 0.0 {
            90.0
        } else if y == 0.0 {
            0.0
        } else {
            270.0
        }
    } else if y > 0.0 {
        180.0 - t
    } else if y == 0.0 {
        180.0
    } else {
        180.0 + t
    };
    modulo(a, 360.0)
}

/// One path point with what the writer works out for it.
#[derive(Clone, Debug, Default)]
struct Pt {
    /// TL229. Preserve the CAM value only for inspecting a saved path.
    saved_wall: Option<f64>,
    /// TL471. A fresh CAM gauge has no saved source.
    prepared_wall: Option<f64>,
    split_gauge_unset: bool,
    /// TU312. CAM record only, before head adjustments.
    cam_front: Option<f64>,
    before_join: Option<Box<trace::BeforeJoin>>,
    p: V3,
    v: V3,
    n: V3,
    /// Turn (degrees) and the point in the turned section.
    a: f64,
    y2d: f64,
    z2d: f64,
    laser: u8,
    /// Path left to the cut's end (lead-ins and cuts, not the over-travel).
    to_end: f64,
    /// Path left to the very last point (over-travel included).
    to_last: f64,
    /// Path left to the end of this lead-in (−1 outside lead-ins).
    lead_end: f64,
    /// TL188. Remaining tab length and distance back along a restart lead.
    joint_end: Option<f64>,
    joint_back: Option<f64>,
    /// Path done since the cut's end, on the over-travel.
    after_end: f64,
    /// Kerf-switch side-step directions: [0] towards the next move, [1]
    /// back towards the move that came in (TL145).
    trc: [Option<V3>; 2],
    restart: bool,
    /// Added to join a face to the next (TL60): never a restart point.
    join: bool,
}

impl Pt {
    /// A point as the CAD gives it; its turn is worked out from its tool
    /// vector (TL56).
    fn from_cam(c: &CamPoint) -> Pt {
        Pt { p: c.p, v: c.v, n: c.n, a: turn_of(c.v), y2d: c.y2d, z2d: c.z2d, laser: c.laser, ..Default::default() }
    }
    /// The point lifted off the tube to the clearance radius, on its own turn.
    fn lifted(&self, clear: f64, y2d: f64) -> Pt {
        let mut q = self.clone();
        q.z2d = clear;
        q.y2d = y2d;
        let a = q.a.to_radians();
        q.p = [self.p[0], a.cos() * q.y2d + a.sin() * q.z2d, -a.sin() * q.y2d + a.cos() * q.z2d];
        q
    }
}

#[derive(Clone, Debug, Default)]
struct Face {
    tab: joints::Tab,
    controls: face_settings::FaceSettings,
    kind: u16,
    flat: bool,
    r_mid: f64,
    speed: u8,
    cone_max: f64,
    cone_sr_max: f64,
    len: f64,
    sensor: bool,
    row: i64,
    row_selection: trace::RowSelection,
    /// `pts[0]` is the face's start; `pts[1..]` its points (the first of
    /// which repeats the start).
    pts: Vec<Pt>,
}

impl Face {
    fn lead_in(&self) -> bool {
        (1..10).contains(&self.kind)
    }
    fn exit(&self) -> bool {
        (20..30).contains(&self.kind)
    }
    fn end(&self) -> &Pt {
        self.pts.last().expect("a face has points")
    }
}

#[derive(Clone, Debug, Default)]
struct Geo {
    marked: bool,
    faces: Vec<Face>,
    first_cut: usize,
    last_cut: usize,
    len: f64,
    xmin: f64,
    xmax: f64,
    /// The face from which the sensor's Z− is switched off (TL111).
    clc_off_face: usize,
    /// TL108, TL267. The final cut and each intermediate separation.
    release_face: Option<usize>,
}

impl Geo {
    fn start(&self) -> &Pt {
        &self.faces[0].pts[0]
    }
    fn end(&self) -> &Pt {
        self.faces.last().expect("a cut has faces").end()
    }
}

/// The settings the writer uses, with the post's defaults (TL70, TL144,
/// TL151, TL104).
struct Settings {
    nd: i32,
    nv: i32,
    tilt: bool,
    trc_len: f64,
    lead_out: f64,
    clc_off_len: f64,
    flat_radius: f64,
    face_angles: bool,
}

impl Settings {
    fn of(m: &Machine) -> Settings {
        let rest_offset = m.num("hardware", "dOffsetSpostLunetta", 5.0).max(2.0);
        let value = m.num("Parameters", "dTRCoffset", -999.0);
        let mut trc = if value == -999.0 { m.num("Parameters", "dTRCdisablingShiftLength", 0.5) } else { value }.abs();
        if trc > rest_offset - 0.5 {
            trc = (rest_offset - 0.5).max(0.0);
        }
        if trc == 0.0 {
            trc = 0.5;
        }
        Settings {
            nd: m.point_dec(),
            nv: m.vector_dec(),
            tilt: m.tilts(),
            trc_len: trc,
            lead_out: m.num("Parameters", "dLeadOutThreas", 5.0),
            clc_off_len: m.num("Parameters", "dSoglia_A_OUT_5", 5.0),
            face_angles: m.flag("Parameters", "bConsidera_angoli_nei_parametri_di_taglio", false),
            flat_radius: m.num("Parameters", "dRaggiatura_definizione_faccia_piana", 30.0),
        }
    }
}

/// The support height at a turn. TL124 applies a tiny bias by degree.
/// Floating-point ties can remain after the adjustment (TL208).
fn envelope_at(env: &[f64], a: f64) -> f64 {
    if env.is_empty() {
        return 0.0;
    }
    let n = env.len() as f64;
    let step = 360.0 / n;
    let k = modulo((a / step).round_ties_even(), n) as usize % env.len();
    env[k] - k as f64 * 1e-14
}

/// The cut-parameter row of each face (TL140–TL142).
fn set_rows(cam: &TubeCam, g: &mut Geo, k: usize, s: &Settings) -> Result<(), String> {
    let c = &cam.contours[k];
    if g.marked {
        let n2 = c.option(3).map(|v| v.round() as i64 == 2).unwrap_or(false);
        for f in g.faces.iter_mut() {
            f.row = if n2 { 29 } else { 28 };
            f.row_selection = trace::RowSelection::Marking;
        }
        return Ok(());
    }
    let forced = if c.option(24).is_some_and(|v| v != 0.0) {
        let row = c.option(25).filter(|r| r.fract() == 0.0 && (1.0..=30.0).contains(r))
            .ok_or_else(|| format!("Cut {} needs a valid cutting row in contour option 25.", k + 1))?;
        Some(row as i64)
    } else {
        None
    };
    let round_like = cam.section == 1 || cam.section == 7;
    for f in g.faces.iter_mut() {
        if let Some(row) = forced.or(f.controls.row) {
            f.row = row;
            f.row_selection = if forced.is_some() {
                trace::RowSelection::ContourOverride
            } else {
                trace::RowSelection::FaceOverride
            };
            continue;
        }
        let ang = if s.face_angles { f.cone_max } else { c.cone_sr_max };
        let band = if ang < 1.0 {
            19
        } else if ang <= 15.5 {
            15
        } else if ang <= 30.5 {
            11
        } else {
            7
        };
        let mut flat = round_like || (f.r_mid.abs() >= s.flat_radius && f.r_mid.abs() < 1000.0) || f.flat;
        if round_to(f.cone_max, 1) > round_to(f.cone_sr_max, 1) && f.flat {
            flat = false;
        }
        f.row = if flat { band + f.speed as i64 - 1 } else { band + 3 };
        f.row_selection = trace::RowSelection::Automatic {
            by_face: s.face_angles,
            angle_degrees: ang,
            band,
            corner: !flat,
            speed_level: f.speed,
        };
    }
    Ok(())
}

/// Path lengths along each cut, measured back from its end (TL103, TL104),
/// and where the sensor's Z− goes off and the release turn is written.
fn set_paths(g: &mut Geo, env: &[f64], releases: bool, s: &Settings) {
    let n = g.faces.len();
    g.clc_off_face = g.last_cut;
    let mut acc = 0.0;
    let mut counting = true;
    for i in (0..n).rev() {
        if counting && g.faces[i].kind <= face::EXIT_POINT {
            acc += g.faces[i].len;
            if acc > s.clc_off_len + 0.2 {
                counting = false;
            } else {
                g.clc_off_face = i;
            }
        }
    }
    let end_turn = g.end().a;
    let (mut to_end, mut to_last) = (0.0, 0.0);
    let mut lead = -1.0;
    let mut release: Option<usize> = None;
    for i in (0..n).rev() {
        if g.faces[i].lead_in() && (i == n - 1 || !g.faces[i + 1].lead_in()) {
            lead = 0.0;
        }
        let m = g.faces[i].pts.len();
        for j in (0..m).rev() {
            let d = if j + 1 < m { dist(g.faces[i].pts[j].p, g.faces[i].pts[j + 1].p) } else { 0.0 };
            if !g.faces[i].exit() {
                to_end += d;
            }
            to_last += d;
            let lead_in = g.faces[i].lead_in();
            lead = if lead_in { lead + d } else { -1.0 };
            let pa = g.faces[i].pts[j].a;
            let q = &mut g.faces[i].pts[j];
            q.to_end = to_end;
            q.to_last = to_last;
            q.lead_end = lead;
            if releases && release.is_none() && envelope_at(env, pa) - envelope_at(env, end_turn) > 6.0 {
                release = Some(i);
            }
        }
    }
    let mut exit_start: Option<f64> = None;
    for i in 0..n {
        if i > 0 && g.faces[i].kind == face::EXIT_ALONG && g.faces[i - 1].kind != face::EXIT_ALONG {
            exit_start = Some(g.faces[i].pts[0].to_last);
        }
        if let Some(e) = exit_start {
            for q in g.faces[i].pts.iter_mut() {
                q.after_end = e - q.to_last;
            }
        }
    }
    if releases {
        let mut r = match release {
            None => 0,
            Some(r) if r < g.last_cut => r + 1,
            Some(r) => r,
        };
        if r < g.first_cut {
            r = g.first_cut;
        }
        g.release_face = Some(r);
    }
}

/// The side-step direction at a point (TL145): square to the path in the
/// surface, on the side nearer `towards`, and never off the part's left end.
fn trc_step(g: &Geo, len: f64, back: bool, fi: usize, pi: usize, towards: V3, part_min_x: f64) -> restart::Step {
    let here = g.faces[fi].pts[pi].p;
    let mut other = None;
    if back {
        'b: for i in (0..=fi).rev() {
            let hi = if i == fi { pi as isize - 1 } else { g.faces[i].pts.len() as isize - 1 };
            let mut j = hi;
            while j >= 0 {
                let q = g.faces[i].pts[j as usize].p;
                if dist(here, q) > 0.1 {
                    other = Some((i, j as usize, q));
                    break 'b;
                }
                j -= 1;
            }
        }
    } else {
        'f: for i in fi..g.faces.len() {
            let lo = if i == fi { pi + 1 } else { 0 };
            for j in lo..g.faces[i].pts.len() {
                let q = g.faces[i].pts[j].p;
                if dist(here, q) > 0.1 {
                    other = Some((i, j, q));
                    break 'f;
                }
            }
        }
    }
    let mut t = match other {
        Some((_, _, q)) => unit(sub(here, q)),
        None => [0.0, 1.0, 0.0],
    };
    if length(t) == 0.0 {
        t = [0.0, 1.0, 0.0];
    }
    let to = unit(sub(towards, here));
    let mut sides = [unit(cross(t, g.faces[fi].pts[pi].n)), [0.0; 3]];
    let fallback = length(sides[0]) == 0.0;
    if fallback {
        sides[0][0] = 1.0;
    }
    sides[1] = [-sides[0][0], -sides[0][1], -sides[0][2]];
    // TL317. Keep both acos calls and the strict comparisons. A
    // rounded tie, a zero approach and a limit reversal are distinct.
    let (k, pick) = if length(to) != 0.0 {
        let a0 = dot(sides[0], to).acos();
        let a1 = dot(sides[1], to).acos();
        if a1 < a0 {
            (1, restart::Pick::Second)
        } else if a0 < a1 {
            (0, restart::Pick::First)
        } else if a0 == a1 {
            (0, restart::Pick::Tie)
        } else {
            (0, restart::Pick::UndefinedAngle)
        }
    } else {
        (1, restart::Pick::AtAnchor)
    };
    let x = sides[k][0] * len + here[0];
    let reversed = x < part_min_x;
    restart::Step {
        next: other.map(|(i, j, _)| [i + 1, j + 1]),
        fallback_axis: fallback,
        pick,
        projection_mm: dot(sides[0], sub(towards, here)),
        margin_mm: x - part_min_x,
        reversed,
        direction: sides[if reversed { 1 - k } else { k }],
    }
}

fn points_equal(a: &Pt, b: &Pt) -> bool {
    dist(a.p, b.p) < 0.005 && angle_deg(a.v, b.v).abs() < 0.1
}

/// The part's whole program text for machine software 02.01 (TL66–TL118),
/// lines ending CR LF. `stamp` is the date and time written in its header
/// (`dd/MM/yyyy HH:mm:ss`).
#[cfg(test)]
pub fn main_program(cam: &TubeCam, m: &Machine, stamp: &str) -> Result<String, String> {
    main_with_scrap(cam, m, stamp).map(|p| p.main)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Facts {
    pub setting_check:SettingCheck,
    pub rapid_cut: rapid::Report,
    /// TL267. One-based cuts that release an intermediate piece.
    pub intermediate_unloads: Vec<usize>,
    pub compensation: compensation::Report,
    pub stock_trim_program: bool,
    #[serde(skip)]
    pub(crate) option_values: std::collections::BTreeMap<u32,options::Value>,
    pub bounds: crate::lt8calc::Bounds,
    pub scrap_reduction: crate::lt8calc::Reduction,
    pub rows: Vec<i64>,
    pub trim_rows: Vec<i64>,
    pub stretch: f64,
    pub trc_offset: f64,
    pub trc_on: bool,
    pub nozzle_code: Option<i64>,
    pub extension_code: Option<i64>,
}

pub struct Posted {
    pub trace: Vec<trace::Cut>,
    pub facts: Facts,
    pub main: String,
    pub scrap: String,
    pub notices: Vec<String>,
}

#[cfg(test)]
pub fn main_with_scrap(cam: &TubeCam, m: &Machine, stamp: &str) -> Result<Posted, String> {
    write_program(cam, m, stamp, None, trace::Level::Off)
}

pub fn inspect(cam: &TubeCam, m: &Machine, stamp: &str, level: trace::Level) -> Result<Posted, String> {
    write_program(cam, m, stamp, None, level)
}

fn write_program(cam: &TubeCam, m: &Machine, stamp: &str, weld: Option<&trim::Weld>, level: trace::Level) -> Result<Posted, String> {
    if cam.rapids.len() != cam.contours.len() + 1 {
        return Err("Each LT8 cut needs an approach and the part needs a final move away.".into());
    }
    let mut target = m.target(cam)?;
    let prepared = rapid::prepare(cam,m,&mut target)?;
    let cam = prepared.as_ref();
    let mut s = Settings::of(m);
    s.tilt = target.tilt;
    s.face_angles |= target.part.has(48) && cam.option(48).is_some_and(|v| v.trim().parse::<f64>() == Ok(2.0));
    if cam.contours.iter().flat_map(|c| &c.faces).any(|f| f.kind == face::LEAD_ARC) {
        target.notices.push("Arc entry has no paired LT8 example. Confirm the pierce, approach, clearance on both walls and transition to the cut.".into());
    }
    if cam.contours.iter().flat_map(|c| &c.faces).any(|f| f.kind == face::JOINT) {
        target.notices.push("Micro-joints use the calculated steady-rest shift. Confirm the tab and restart paths against the source. No paired tab example is available.".into());
    }
    let mut setup = crate::lt8calc::calculate(cam, m, &mut target)?;
    let compensation = compensation::Report::check(cam,&setup.cut_settings)?;
    let setups = setup.lines;
    if setups.len() != cam.contours.len() {
        return Err("the setup lines don't match the cuts".into());
    }
    let clear = clearance_radius(cam);
    // TL179: the height-sampling point before each cut (on the move into it).
    let sampling: Vec<Option<Pt>> = (0..cam.contours.len()).map(|k| cam.rapids.get(k).and_then(|r| r.sampling.first()).map(Pt::from_cam)).collect();
    // Cuts with their faces and points.
    let mut geos: Vec<Geo> = Vec::new();
    for (k, (c, path)) in cam.contours.iter().zip(setup.paths).enumerate() {
        let mut g = Geo { marked: c.kind == geo::MARK || weld.is_some(), len: c.len, xmin: c.xmin, xmax: c.xmax, ..Default::default() };
        for piece in path {
            let i = piece.source;
            let f = &c.faces[i];
            let controls = face_settings::FaceSettings::read(f, m, &target)
                .map_err(|e| format!("Cut {}, face {}. {e}", k + 1, i + 1))?;
            let pts = piece.all().map(|q| Pt {
                p: q.p, v: q.v, n: q.n, a: q.a, y2d: q.y, z2d: q.z,
                cam_front: if q.join { None } else { q.front },
                before_join: if q.join { None } else { q.before_join.clone() },
                saved_wall: (cam.source_points > 0 && !q.join && q.wall > 0. && q.wall.is_finite()).then_some(q.wall),
                prepared_wall: (cam.source_points == 0 && !q.join && q.wall > 0. && q.wall.is_finite()).then_some(q.wall),
                split_gauge_unset: f.kind == face::SCRAP_SPLIT && !q.join && q.wall == -1.,
                laser: q.laser, join: q.join, ..Default::default()
            }).collect();
            g.faces.push(Face { tab: joints::Tab { optional: f.optional_joint, at_end: false }, controls, kind: piece.kind, flat: f.flat, r_mid: f.r_mid, speed: f.speed, cone_max: f.cone_max, cone_sr_max: f.cone_sr_max, len: trim::switch_length(cam, f), sensor: f.sensor, row: 0, row_selection: Default::default(), pts });
        }
        g.first_cut = g.faces.iter().position(|f| !f.lead_in()).unwrap_or(0);
        g.last_cut = g.faces.iter().rposition(|f| !f.exit()).unwrap_or(0);
        if cam.part_kind == 100 {
            g.first_cut = 0;
            g.last_cut = g.faces.len() - 1;
        }
        geos.push(g);
    }
    let n = geos.len();
    for k in 0..n {
        set_rows(cam, &mut geos[k], k, &s)?;
        let releases = k + 1 == n || target.crops.binary_search(&(k+1)).is_ok();
        set_paths(&mut geos[k], &cam.envelope, releases, &s);
        joints::prepare(&mut geos[k])?;
    }
    let mut w = Writer {
        s: Some(&s),
        motion_sources: (level != trace::Level::Off).then(Vec::new),
        restart_sources: (level != trace::Level::Off).then(Vec::new),
        ..Default::default()
    };
    w.header(cam, m, &target, stamp, n, weld);
    let mut trace = Vec::new();
    for k in 0..n {
        // TL60, TL145, TL179. Side steps lean toward a sampling stop,
        // otherwise toward the adjacent cut after joining and over-travel.
        let from = match &sampling[k] {
            Some(p) => p.clone(),
            None if k == 0 => geos[k].start().lifted(clear, 0.5),
            None => geos[k - 1].end().clone(),
        };
        let to = match sampling.get(k + 1).cloned().flatten() {
            Some(p) => p,
            None if k + 1 == n => geos[k].end().lifted(clear, 0.5),
            None => geos[k + 1].start().clone(),
        };
        set_trc(&mut geos[k], s.trc_len, &from, &to, cam.x_min_iso);
        if let Some(pass) = weld {
            w.cleaning_pass(pass, &geos[k], &setups[k])?;
        } else {
            let first = w.lines.len() + 1;
            let start_gain = w.gains.opening_gain(geos[k].faces[0].controls);
            w.contour(&mut geos[k], k, &setups[k], &cam.envelope, sampling[k].as_ref())?;
            if level != trace::Level::Off {
                let mut cut = trace::capture(level, &cam.contours[k], &geos[k], sampling[k].as_ref(), k + 1, [first, w.lines.len()], setup.cut_settings[k]);
                cut.steady_rest = setup.rest[k];
                cut.setup = setup::Review::prepare(&mut setup.declarations[k], start_gain, geos[k].marked, s.nd);
                cut.restarts = restart::review(&w, &geos[k], &cut, level, from.p, cam.x_min_iso);
                motion::review(&w, &geos[k], sampling[k].as_ref(), &mut cut);
                trace.push(cut);
            }
        }
    }
    w.out("pTerm");
    w.out("Ret");
    w.out(if m.fiber() { ";PP8 Fiber" } else { ";PP8" });
    if !cam.guid_doc.is_empty() {
        w.out(&format!(";INFO[PathDoc] = {}", cam.path_doc));
        w.out(&format!(";INFO[GUID_Doc] = {}", cam.guid_doc));
        w.out(&format!(";INFO[GUID_CAM] = {}", cam.guid_cam));
    }
    if let Some(predict) = m.text("Parameters", "PredictVersion").filter(|v| !v.is_empty()) {
        w.out(&format!(";INFO[PredictVersion] = {predict}"));
    }
    let mut text = w.lines.join("\r\n");
    text.push_str("\r\n");
    let facts = Facts {
        setting_check:target.setting_check.clone(),
        rapid_cut: target.rapid.clone(),
        intermediate_unloads: target.crops.clone(),
        compensation,
        stock_trim_program: options::on(cam,11),
        option_values: options::effective(cam,m,&target,setup.reduction.effective),
        bounds: setup.bounds, scrap_reduction:setup.reduction, rows: w.rows.into_iter().collect(), trim_rows: vec![],
        stretch: m.num("Parameters", "dStretchGeosLength", 2.0), trc_offset: s.trc_len,
        trc_on: m.compensation_enabled(),
        nozzle_code: target.nozzle_code, extension_code: target.extension_code,
    };
    setup::finish(&text, &mut trace, level);
    Ok(Posted { trace, main: text, scrap: setup.scrap, notices: target.notices, facts })
}

/// How far from the tube's centre the head is lifted between cuts (TL146).
pub fn clearance_radius(cam: &TubeCam) -> f64 {
    let big = (cam.dim_x / 2.0).max(cam.dim_y / 2.0);
    let small = (cam.dim_x / 2.0).min(cam.dim_y / 2.0);
    let r = cam.corner_r;
    let base = match cam.section {
        1 => big + 5.0,
        2 | 3 | 5 | 6 | 8 => ((small - r).powi(2) + (big - r).powi(2)).sqrt() + 10.0,
        4 | 7 => big + 10.0,
        _ => (small.powi(2) + big.powi(2)).sqrt() + 10.0,
    };
    base + r
}

/// The side-step directions of every point of a cut (TL145): forward,
/// towards where the head came from, up to the cut's first real point;
/// backward, towards where it goes next, from there on.
fn set_trc(g: &mut Geo, len: f64, from: &Pt, to: &Pt, part_min_x: f64) {
    if len <= 0.0 {
        return;
    }
    let fc = g.first_cut;
    let mut first_real: isize = -1;
    let mut found = false;
    for i in 0..g.faces.len() {
        for j in 0..g.faces[i].pts.len() {
            let d = trc_step(g, len, false, i, j, from.p, part_min_x).direction;
            g.faces[i].pts[j].trc = [Some(d), Some(d)];
            if i == fc && !found {
                first_real = j as isize;
                if !points_equal(&g.faces[i].pts[0], &g.faces[i].pts[j]) {
                    found = true;
                }
            }
        }
    }
    for i in (fc..g.faces.len()).rev() {
        let lo = if i != fc { 0 } else { first_real.max(0) as usize };
        for j in lo..g.faces[i].pts.len() {
            let d = trc_step(g, len, true, i, j, to.p, part_min_x).direction;
            g.faces[i].pts[j].trc[0] = Some(d);
        }
    }
}

#[derive(Default)]
struct Writer<'a> {
    s: Option<&'a Settings>,
    lines: Vec<String>,
    /// The last point written.
    last: Pt,
    // TL316. Source of the last *written* contact, before a request on
    // a later face or a different point can change the current row.
    last_source: [usize; 2],
    motion_sources: Option<Vec<motion::Source>>,
    restart_sources: Option<Vec<restart::Source>>,
    /// Path left at the last restart mark, and the next mark's number.
    mark_path: f64,
    mark_no: i64,
    /// [0] a point was written, [1] in a joint, [2] in the lead-out window,
    /// [3] the lead-in is closed, [4] in the over-travel.
    flags: [bool; 5],
    row: i64,
    in_lead: bool,
    in_joint: bool,
    clc_off: bool,
    sensor_off: bool,
    start_to_end: f64,
    gains: face_settings::Gains,
    rows: std::collections::BTreeSet<i64>,
}

/// Clean a printed text the way the post does (TL67) and split it into
/// lines.
fn clean_lines(text: &str) -> Vec<String> {
    let mut t = text.to_string();
    while t.contains(" \r\n") {
        t = t.replace(" \r\n", "\r\n");
    }
    while t.ends_with(' ') {
        t.pop();
    }
    while t.contains("'_'") {
        t = t.replace("'_'", " ");
    }
    t.split("\r\n").map(|l| l.to_string()).collect()
}

impl<'a> Writer<'a> {
    fn select_row(&mut self, row: i64) {
        self.row = row;
        self.rows.insert(row);
    }
    fn st(&self) -> &Settings {
        self.s.expect("settings")
    }
    fn out(&mut self, text: &str) {
        let l = clean_lines(text);
        self.lines.extend(l);
    }
    fn n(&self, v: f64) -> String {
        num(v, 3)
    }
    /// `x,y,z,vx,vy,vz` with the tool vector made unit (TL99).
    fn wks(&self, q: &Pt) -> String {
        let s = self.st();
        let m = if s.tilt { length(q.v) } else { (q.v[1] * q.v[1] + q.v[2] * q.v[2]).sqrt() };
        let vx = if s.tilt { num(q.v[0] / m, s.nv) } else { num(0.0, s.nv) };
        format!("{},{},{},{},{},{}", num(q.p[0], s.nd), num(q.p[1], s.nd), num(q.p[2], s.nd), vx, num(q.v[1] / m, s.nv), num(q.v[2] / m, s.nv))
    }
    /// A full point line (TL114).
    fn full_point(&self, q: &Pt) -> String {
        let s = self.st();
        let m = if s.tilt { length(q.v) } else { (q.v[1] * q.v[1] + q.v[2] * q.v[2]).sqrt() };
        if m == 0.0 {
            let z = num(0.0, s.nv);
            return format!("X{} Y{} Z{} a3=0.{z} b3=0.{z} c3=0.{z}", num(q.p[0], s.nd), num(q.p[1], s.nd), num(q.p[2], s.nd));
        }
        let vx = if s.tilt { num(q.v[0] / m, s.nv) } else { num(0.0, s.nv) };
        format!("X{} Y{} Z{} a3={} b3={} c3={}", num(q.p[0], s.nd), num(q.p[1], s.nd), num(q.p[2], s.nd), vx, num(q.v[1] / m, s.nv), num(q.v[2] / m, s.nv))
    }
    /// A modal point line: only what changed (TL113).
    fn modal_point(&self, q: &Pt, prev: &Pt) -> String {
        let s = self.st();
        let r = |v: f64| round_to(v, s.nd);
        let rv = |v: f64| round_to(v, s.nv);
        let mut parts: Vec<String> = Vec::new();
        for (k, axis) in ["X", "Y", "Z"].iter().enumerate() {
            if r(q.p[k]) != r(prev.p[k]) {
                parts.push(format!("{axis}{}", num(r(q.p[k]), s.nd)));
            }
        }
        let (ax0, ax1) = if s.tilt { (rv(q.v[0]), rv(prev.v[0])) } else { (0.0, 0.0) };
        if ax0 != ax1 || rv(q.v[1]) != rv(prev.v[1]) || rv(q.v[2]) != rv(prev.v[2]) {
            parts.push(format!("a3={}", num(ax0, s.nv)));
            parts.push(format!("b3={}", num(rv(q.v[1]), s.nv)));
            parts.push(format!("c3={}", num(rv(q.v[2]), s.nv)));
        }
        parts.join(" ")
    }
    /// A cycle call with a point, its change from the previous point and a
    /// path value (TL99).
    fn cycle(&self, pre: &str, q: &Pt, prev: Option<&Pt>, path: f64, trc: Option<V3>, post: &str) -> String {
        let s = self.st();
        let d = s.nd + 1;
        let mut t = format!("{pre}{}", self.wks(q));
        match prev {
            None => t.push_str(&format!(",0,0,0,0,0,0,0,{}", num(path, d))),
            Some(p) => {
                let dvx = if s.tilt { num(q.v[0] - p.v[0], d) } else { "0".into() };
                t.push_str(&format!(
                    ",{},{},{},{},{},{},{},{}",
                    num(q.p[0] - p.p[0], d),
                    num(q.p[1] - p.p[1], d),
                    num(q.p[2] - p.p[2], d),
                    dvx,
                    num(q.v[1] - p.v[1], d),
                    num(q.v[2] - p.v[2], d),
                    self.n(dist(q.p, p.p)),
                    num(path, d)
                ));
            }
        }
        if let Some(v) = trc {
            t.push_str(&format!(",{},{},{}", num(v[0], 3), num(v[1], 3), num(v[2], 3)));
        }
        t.push_str(post);
        t
    }

    /// The header (TL73–TL81) in its order.
    fn header(&mut self, cam: &TubeCam, m: &Machine, target: &Target, stamp: &str, ncuts: usize, weld: Option<&trim::Weld>) {
        let s = self.st();
        let nd = s.nd;
        let comment = cam.option(14).unwrap_or("").to_string();
        let hmi_newer = version_cmp(m.text("Parameters", "sHMIPP").unwrap_or("00.00.00"), "02.02.00") == std::cmp::Ordering::Greater;
        let tol = if hmi_newer { m.num("Parameters", "dTolleranzaAngolareTilt", 0.5) } else { 0.1 };
        let three_d = target.cuts_3d && cam.xz_max.abs().max(cam.xz_min.abs()) >= tol;
        let material = machine::material(cam);
        let section = if cam.section == 66 { 6 } else { cam.section };
        let (conf, insert, nozzle) = (target.head_code, target.extension, target.nozzle);
        let mut h = Vec::new();
        h.push(format!(";-->'_'{comment}"));
        h.push(format!("pSetStr(INFO_DATE_TIME,\"{stamp}\")"));
        h.push(format!("pSetStr(INFO_PP_VER,\"{POST_VERSION}\")"));
        h.push(format!("pSetStr(INFO_ISO_PP_COMP_VER,\"{}\")", machine_version(cam)));
        h.push(format!("pSetStr(INFO_UNIT,\"{}\")", if cam.cad_inch { "mm_in" } else { "mm" }));
        let minimum = match weld {
            Some(pass) => format!("{}*({}-1)", pass.step, pass.repeats),
            None => num(round_to(cam.x_max_iso, 6), nd),
        };
        h.push(format!("pSetNum(PART_MIN_LEN,{minimum})"));
        h.push(format!("pSetNum(OPT_3D,{})", if three_d { 1 } else { 0 }));
        h.push(format!("pSetStr(MAT_CODE,\"{material}\")"));
        h.push(format!("pSetNum(MAT_SECTION,{section})"));
        h.push(format!("pSetNum(MAT_DIM_HOR,{})", num(cam.dim_x.max(cam.dim_y), nd)));
        h.push(format!("pSetNum(MAT_DIM_VER,{})", num(cam.dim_x.min(cam.dim_y), nd)));
        h.push(format!("pSetNum(MAT_RADIUS,{})", num3(cam.corner_r)));
        h.push(format!("pSetNum(MAT_THICK,{})", num3(cam.wall)));
        h.push(format!("pSetNum(MACH_HEAD_TYPE,{})", num(m.num("hardware", "tipoTesta", 0.0), 15)));
        h.push(format!("pSetNum(MACH_HEAD_CONF,{conf})"));
        h.push(format!("pSetNum(MACH_NOZZLE_LEN,{})", num3(nozzle)));
        h.push(format!("pSetNum(MACH_HEAD_INSERT_LEN,{})", num3(insert)));
        if !target.crops.is_empty() {
            h.push(format!("pSetNum(PART_INTERNAL_CROP_NUM,{})", target.crops.len()));
        }
        h.push(format!("pInit({ncuts})"));
        let text = h.join("\r\n");
        self.out(&text);
    }

    /// `;pRst(…)`: a point the control can restart from (TL103).
    fn restart_mark(&mut self, g: &Geo, face_i: usize, pos: Pos) {
        if !(self.mark_no >= 0 && !self.last.restart) {
            return;
        }
        // TL356. Compare unrounded path remaining, including at the lead end.
        if !(self.mark_path - self.last.to_end > 2.0 || pos != Pos::Mid) {
            return;
        }
        let mut tail = String::new();
        if self.mark_no != 0 && pos != Pos::End {
            if let Some(records) = &mut self.restart_sources {
                records.push(restart::Source { line: self.lines.len() + 1, at: self.last_source, row_face: face_i });
            }
            let t = self.last.trc[1].unwrap_or([0.0; 3]);
            tail = format!(",{},{},{},{},{}", self.wks(&self.last), num(t[0], 3), num(t[1], 3), num(t[2], 3), g.faces[face_i].row);
        }
        self.mark_path = self.last.to_end;
        let done = self.start_to_end - self.mark_path;
        let k = if pos == Pos::End {
            let k = -self.mark_no;
            self.mark_no = -(self.mark_no + 1);
            k
        } else {
            let k = self.mark_no;
            self.mark_no += 1;
            k
        };
        let line = format!(";pRst({k},{}{tail})", self.n(done));
        self.out(&line);
        self.last.restart = true;
    }

    fn contour(&mut self, g: &mut Geo, k: usize, setup: &[String], env: &[f64], sampling: Option<&Pt>) -> Result<(), String> {
        // Start of the cut (TL82).
        self.flags = [false; 5];
        self.in_joint = false;
        self.mark_no = 0;
        self.last_source = [0, 0];
        if let Some(sources) = &mut self.motion_sources { sources.clear(); }
        if let Some(records) = &mut self.restart_sources {
            records.clear();
        }
        self.last = g.start().clone();
        self.last.restart = false;
        self.start_to_end = g.start().to_end;
        self.out(&format!(";---------------- Inizio geometria n\u{b0} {} -----------------", k + 1));
        self.mark_path = self.last.to_end;
        self.restart_mark(g, 0, Pos::Start);
        self.start_gains(g.faces[0].controls);
        for l in setup {
            self.out(l);
        }
        // pGeoInit (TL95, TL97).
        self.clc_off = g.marked;
        self.sensor_off = !g.faces[0].sensor;
        self.in_lead = false;
        self.last = g.start().clone();
        self.mark_path = g.start().to_end;
        if g.marked {
            self.out(";Marcatura");
        }
        let nd = self.st().nd;
        let line = format!("pGeoInit({},{},{})", k + 1, self.n(round_to(g.xmin, nd)), self.n(round_to(g.xmax, nd)));
        self.out(&line);
        // The body (TL98–TL108).
        let ends_outside = g.faces.last().map(|f| f.kind) == Some(face::EXIT_OUTSIDE);
        let mut lead_out_closed = ends_outside || g.marked;
        self.out("bDoLbl\"pLdiInit\"eDo");
        // TL98, TL179: the cut's start, measured from the sampling point
        // when there is one.
        if sampling.is_some() || !g.faces[0].lead_in() {
            self.select_row(g.faces[0].row);
            let st = g.start().clone();
            let line = self.cycle("pLeadIn(", &st, sampling, 0.0, st.trc[0], &format!(",{})", self.row));
            self.position(&line, motion::Event::Start, [0, 0]);
            self.flags[3] = true;
        }
        let nf = g.faces.len();
        for i in 0..nf {
            self.face(g, i, k + 1, env)?;
            self.between_faces(g, i, &mut lead_out_closed);
        }
        self.after_contour(g);
        if g.faces[nf - 1].kind == face::JOINT {
            self.out(";pJntTerm");
        }
        self.out("pGeoTerm");
        Ok(())
    }

    fn between_faces(&mut self, g: &Geo, i: usize, lead_out_closed: &mut bool) {
        let nf = g.faces.len();
        if !self.flags[3] {
            if i + 1 < nf {
                if !g.faces[i + 1].lead_in() {
                    self.flags[3] = true;
                    self.select_row(g.faces[i + 1].row);
                }
            } else {
                self.flags[3] = true;
            }
            if self.flags[3] {
                let guard = if self.flags[0] {
                    let le = self.last.lead_end;
                    if self.n(le) != "0" && le > 0.0 {
                        format!("bDoCnd(gIn<={})iDo\"", self.n(le))
                    } else {
                        "bDoCnd(gIn<=0)iDo\"".to_string()
                    }
                } else {
                    String::new()
                };
                let last = self.last.clone();
                let mut t = guard.clone() + &self.cycle("pLeadIn(", &last, None, 0.0, last.trc[0], &format!(",{})", self.row));
                if !guard.is_empty() {
                    t.push_str("\"eDo");
                }
                self.position(&t, motion::Event::EntryEnd, self.last_source);
            }
        }
        if *lead_out_closed {
            return;
        }
        if i + 1 < nf {
            if !g.faces[i].exit() && g.faces[i + 1].kind == face::EXIT_ALONG {
                *lead_out_closed = true;
            }
        } else {
            *lead_out_closed = true;
        }
        if *lead_out_closed {
            self.out("bDoLbl\"pLdoTerm\"eDo");
        }
    }

    fn after_contour(&mut self, g: &Geo) {
        let nf = g.faces.len();
        if g.faces[nf - 1].kind != face::EXIT_OUTSIDE {
            let last = self.last.clone();
            let t = self.cycle("pGeoExt(", &last, None, last.after_end, last.trc[0], ")");
            if !self.flags[4] {
                self.restart_mark(g, nf - 1, Pos::End);
                self.out("bDoLbl\"pExtInit\"eDo");
                self.position(&t, motion::Event::Finish, self.last_source);
            } else {
                let line = format!("bDoCnd(gExt>{})iDo\"{t}\"eDo", self.n(last.after_end));
                self.position(&line, motion::Event::Finish, self.last_source);
            }
            self.out("bDoLbl\"pExtTerm\"eDo");
        } else {
            self.restart_mark(g, nf - 1, Pos::End);
            let e = g.end().clone();
            let t = e.trc[0].unwrap_or([0.0; 3]);
            let line = format!("pCutOut({},{},{},{})", self.wks(&e), self.n(t[0]), self.n(t[1]), self.n(t[2]));
            self.position(&line, motion::Event::Outside, [nf - 1, g.faces[nf - 1].pts.len() - 1]);
        }
    }

    fn face(&mut self, g: &Geo, i: usize, cut: usize, env: &[f64]) -> Result<(), String> {
        let f = &g.faces[i];
        if f.kind == face::EXIT_OUTSIDE {
            return Ok(());
        }
        self.joint_start(f);
        self.face_gains(f.controls, i < g.first_cut);
        if (f.lead_in() || f.pts[0].laser == 1) && !self.in_lead {
            self.joint_finish(g, i);
            self.in_lead = true;
        }
        if self.in_lead && !f.lead_in() {
            self.lead_term(g, i);
            self.in_lead = false;
            self.flags[1] = false;
        }
        if g.release_face == Some(i) {
            let mut a = f.pts[0].a;
            for fj in &g.faces[i..] {
                if fj.kind > face::EXIT_POINT {
                    continue;
                }
                for q in fj.pts.iter().skip(1) {
                    if envelope_at(env, a) < envelope_at(env, q.a) {
                        a = q.a;
                    }
                }
            }
            let line = format!("pLastSeg({})", self.n(a));
            self.out(&line);
        }
        if f.pts[0].laser == 1 && !f.lead_in() {
            self.in_lead = false;
        }
        if !self.clc_off && i >= g.clc_off_face {
            self.out("pSetNum(OPT_CLC_MINUS,0)");
            self.clc_off = true;
        }
        if !f.sensor && !self.sensor_off {
            self.out("pSetNum(OPT_CLC_MINUS,0)");
            self.sensor_off = true;
            self.clc_off = true;
        }
        if f.sensor && self.sensor_off {
            self.out("pSetNum(OPT_CLC_MINUS,1)");
            self.sensor_off = false;
            self.clc_off = false;
        }
        let ends_off = f.end().laser == 2;
        for j in 2..f.pts.len() {
            let mut q = f.pts[j].clone();
            if points_equal(&q, &self.last) {
                continue;
            }
            if q.join && f.kind == face::JOINT && g.faces.get(i + 1).is_some_and(Face::lead_in) {
                q.joint_back = Some(self.last.joint_back.unwrap_or(0.0) + (self.last.to_last - q.to_last));
            }
            if ends_off && !self.clc_off && self.last.to_end < 0.001 {
                self.out("pSetNum(OPT_CLC_MINUS,0)");
                self.clc_off = true;
            }
            let (text, lead_path) = self.point_text(g, i, &q);
            if f.row != self.row {
                if lead_path >= 0.0 {
                    let prefix = if f.joint_lead() { f.tab.lead() } else { "bDoCnd" };
                    let var = if f.joint_lead() { "jLd" } else { "gIn" };
                    let line = format!("{prefix}({var}>{})iDo\"tTool({})\"eDo", self.n(lead_path.max(0.0)), f.row);
                    self.out(&line);
                } else {
                    let line = format!("tTool({})", f.row);
                    self.out(&line);
                }
                self.select_row(f.row);
            }
            if angle_deg(self.last.v, q.v).abs() > 91.0 {
                return Err(format!("cut {cut}, face {}: the tool turns more than 91° between two points", i + 1));
            }
            self.position(&text, motion::Event::Move, [i, j]);
            self.last_source = [i, j];
            self.last = q;
            self.flags[0] = true;
        }
        Ok(())
    }

    /// Leaving the lead-in (TL101).
    fn lead_term(&mut self, g: &Geo, i: usize) {
        let row = g.faces[i].row;
        self.select_row(row);
        self.out(&format!("bDoFix\"pLdiTerm({row})\"eDo"));
        let last = self.last.clone();
        let line = format!("pPointer({},{},{},{})", self.n(self.start_to_end - last.to_end), self.n(last.p[0]), self.n(last.p[1]), self.n(last.p[2]));
        self.out(&line);
        if i > 0 && g.faces[i - 1].kind == face::LEAD_OUTSIDE {
            self.mark_path = self.last.to_end;
        } else {
            self.restart_mark(g, i, Pos::Mid);
        }
    }

    /// The text for one point, with its guarded cycle lines, and the
    /// lead-in path when the point is in the contour's lead-in (TL100,
    /// TL104, TL105).
    fn point_text(&mut self, g: &Geo, i: usize, q: &Pt) -> (String, f64) {
        let f = &g.faces[i];
        let full = self.full_point(q);
        let modal = self.modal_point(q, &self.last);
        let mut text4 = if self.flags[0] { modal.clone() } else { full };
        let mut lead_path = -1.0;
        let mut lead_out = -1.0;
        let mut after = -1.0;
        let mut begin_lead = false;
        let mut flag = false;
        let mut pos = Pos::Mid;
        if !g.marked && g.faces.last().map(|f| f.kind) != Some(face::EXIT_OUTSIDE) && q.to_end <= self.st().lead_out.min(g.len * 0.2) && !f.exit() {
            lead_out = q.to_end;
        }
        if f.kind == face::EXIT_ALONG {
            after = q.after_end;
        }
        if i < g.first_cut && f.kind != face::LEAD_OUTSIDE {
            lead_path = q.lead_end;
            begin_lead = true;
        }
        if f.joint_lead() {
            lead_path = q.lead_end;
        }
        let joint = q.joint_end.filter(|&d| f.kind == face::JOINT || (!f.lead_in() && d <= 5.0));
        let mut pre = String::new();
        let mut mid = String::new();
        let mut guard = String::new();
        let text;
        if joint.is_some() || q.joint_back.is_some() || lead_path >= 0.0 || after >= 0.0 || lead_out >= 0.0 {
            let seg = self.last.to_last - q.to_last;
            let last = self.last.clone();
            if after >= 0.0 {
                if !self.flags[4] {
                    self.flags[4] = true;
                    flag = true;
                    pos = Pos::End;
                    pre = "bDoLbl\"pExtInit\"eDo\r\n".to_string() + "bDoCnd(gExt<=0)iDo\"" + &self.cycle("pGeoExt(", &last, None, 0.0, last.trc[0], ")\"eDo\r\n");
                }
                if self.n(after - seg) != self.n(after) {
                    mid = format!("bDoCnd((gExt>{})And(gExt<={}))iDo\"{}\"eDo\r\n", self.n(after - seg), self.n(after), self.cycle("pGeoExt(", q, Some(&last), after, q.trc[0], ")"));
                }
                guard = format!("bDoCnd(gExt>={})iDo", self.n(after));
            } else if let Some(at) = q.joint_back {
                text4 = self.joint_back(f, q, seg, at);
            } else if lead_path >= 0.0 && !begin_lead {
                self.flags[1] = false;
                text4 = self.full_point(q);
                let op = if self.n(seg) == "0" { ">=" } else { ">" };
                guard = format!("{}(jLd{op}{})iDo", f.tab.lead(), self.n(lead_path));
            } else if lead_path >= 0.0 && begin_lead {
                text4 = modal;
                if self.n(lead_path + seg) != self.n(lead_path) || !self.flags[0] {
                    let g0 = if self.flags[0] {
                        format!("bDoCnd((gIn>{})And(gIn<={}))iDo", self.n(lead_path), self.n(lead_path + seg))
                    } else {
                        format!("bDoCnd(gIn>{})iDo", self.n(lead_path))
                    };
                    self.select_row(f.row);
                    mid = format!("{g0}\"{}\"eDo\r\n", self.cycle("pLeadIn(", q, Some(&last), lead_path, last.trc[0], &format!(",{})", self.row)));
                    if self.lead_gain_changed() {
                        mid.push_str(&format!("{g0}\"{}\"eDo\r\n", f.controls.gain_call()));
                    }
                }
                guard = format!("bDoCnd(gIn>{})iDo", self.n(lead_path));
            } else if lead_out >= 0.0 && (joint.is_none() || f.tab.at_end) && self.n(lead_out + seg) != self.n(lead_out) {
                let mut head = String::new();
                if !self.flags[2] {
                    flag = true;
                    head = "bDoLbl\"pLdoInit\"eDo\r\n".to_string();
                }
                head.push_str("bDoCnd(");
                if self.flags[2] {
                    head.push_str(&format!("(gOut>{})And(gOut<={})", self.n(lead_out), self.n(lead_out + seg)));
                } else {
                    head.push_str(&format!("gOut>{}", self.n(lead_out)));
                }
                pre = format!("{head})iDo\"{}\"eDo\r\n", self.cycle("pLeadOut(", q, Some(&last), lead_out, None, ")"));
                self.flags[2] = true;
            }
            if let Some(left) = joint.filter(|_| after < 0.0 && lead_path < 0.0 && q.joint_back.is_none()) {
                mid = self.joint_cycle(f, q, left, seg, &mut flag);
            }
            let mut t = pre + &mid;
            if guard.is_empty() {
                t.push_str(&text4);
            } else {
                t.push_str(&format!("{guard}\"{text4}\"eDo"));
            }
            text = t;
        } else {
            text = text4;
        }
        if self.mark_path - q.to_end > 5.0 && q.to_end > 0.5 && !self.flags[2] && !self.flags[1] && !f.lead_in() && f.kind != face::JOINT && !q.join {
            flag = true;
        }
        if flag {
            self.restart_mark(g, i, pos);
        }
        (text, lead_path)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pos {
    Start,
    Mid,
    End,
}

/// The machine software version the part was made for (TL157): upper
/// case, every `V` taken out, `01.00.00` when shorter than 7 characters.
pub fn machine_version(cam: &TubeCam) -> String {
    machine::software(cam).unwrap_or_else(|_| cam.machine_version.trim().to_string())
}

/// Compare dotted version numbers (`02.01.00`, a leading `V` ignored).
pub fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |s: &str| -> Vec<i64> { s.trim().trim_start_matches(['V', 'v']).split('.').map(|p| p.trim().parse().unwrap_or(0)).collect() };
    parts(a).cmp(&parts(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_round_half_to_even_and_drop_trailing_zeros() {
        assert_eq!(num3(12.5), "12.5");
        assert_eq!(num3(3.0), "3");
        assert_eq!(num3(0.0025), "0.002");
        assert_eq!(num3(-0.0004), "0");
        assert_eq!(num3(-0.0), "0");
        assert_eq!(num(0.999996, 5), "1");
        assert_eq!(num(-1.25, 1), "-1.2");
        assert_eq!(num(723.136, 3), "723.136");
        assert_eq!(num(1e-9, 3), "0");
    }

    fn demo() -> (TubeCam, Machine) {
        let cam = crate::engine::tubecam::from_xml(&crate::engine::tubebench::demo::cam_xml()).unwrap();
        (cam, Machine::from_ini(crate::engine::tubebench::demo::MACHINE_INI))
    }

    fn pt(x: f64, y: f64, laser: u8) -> Pt {
        Pt { p: [x, y, 25.0], v: [0.0, 0.0, 1.0], n: [0.0, 0.0, 1.0], y2d: y, z2d: 25.0, laser, ..Default::default() }
    }

    fn line_face(kind: u16, pts: &[(f64, f64)]) -> Face {
        let mut f = Face { kind, flat: true, speed: 3, sensor: true, ..Default::default() };
        f.pts.push(pt(pts[0].0, pts[0].1, 1));
        f.pts.extend(pts.iter().map(|&(x, y)| pt(x, y, 0)));
        f
    }

    /// TL356. The request at lead end is still an interior mark.
    #[test]
    fn a_lead_end_restart_uses_unrounded_distance_and_a_strict_limit() {
        for (length, expected) in [(1.99999, false), (2., false), (2.00001, true)] {
            let (mut cam, machine) = demo();
            let lead = &mut cam.contours[0].faces[0];
            lead.len = length;
            for p in [&mut lead.start, &mut lead.points[0]] {
                p.p[1] = length - 5.;
                p.y2d = p.p[1];
            }
            let text = main_program(&cam, &machine, "01/01/2026 00:00:00").unwrap();
            // The displayed pointer is identical in all three programs.
            let (_, after) = text.split_once("pPointer(2,150,-5,25)\r\n").unwrap();
            assert_eq!(after.starts_with(";pRst(1,2,"), expected, "lead {length}");
        }
    }

    /// TL66–TL118 on a made-up hole: the header in its order, the cut's
    /// start, lead-in, cut, lead-out window and over-travel, and the end.
    #[test]
    fn a_hole_is_written_lead_in_cut_lead_out_and_over_travel() {
        let (cam, m) = demo();
        let text = main_program(&cam, &m, "10/12/2026 08:00:00").unwrap();
        assert!(text.ends_with("pTerm\r\nRet\r\n;PP8\r\n"), "{text}");
        assert!(!text.replace("\r\n", "").contains('\n'), "every line ends CR LF");
        let lines: Vec<&str> = text.split("\r\n").collect();
        let at = |l: &str| lines.iter().position(|x| *x == l).unwrap_or_else(|| panic!("no line {l} in\n{text}"));
        // TL73, TL74: the header in order, an empty comment keeping its space.
        let head = [";--> ", "pSetStr(INFO_DATE_TIME,\"10/12/2026 08:00:00\")", "pSetStr(INFO_PP_VER,\"PPLaserTube.5.2.0.0\")", "pSetStr(INFO_ISO_PP_COMP_VER,\"02.01.00\")", "pSetStr(INFO_UNIT,\"mm\")", "pSetNum(PART_MIN_LEN,300)", "pSetNum(OPT_3D,0)", "pSetStr(MAT_CODE,\"Fe\")", "pSetNum(MAT_SECTION,2)", "pSetNum(MAT_DIM_HOR,50)", "pSetNum(MAT_DIM_VER,50)", "pSetNum(MAT_RADIUS,3)", "pSetNum(MAT_THICK,2)", "pSetNum(MACH_HEAD_TYPE,5)", "pSetNum(MACH_HEAD_CONF,0)", "pSetNum(MACH_NOZZLE_LEN,20)", "pSetNum(MACH_HEAD_INSERT_LEN,0)", "pInit(1)"];
        assert_eq!(&lines[..head.len()], &head[..]);
        // TL82, TL95: the cut's start and its X range.
        let start = at(";---------------- Inizio geometria n\u{b0} 1 -----------------");
        assert_eq!(lines[start + 1], ";pRst(0,0)");
        let init = at("pGeoInit(1,145,155)");
        assert_eq!(lines[init + 1], "bDoLbl\"pLdiInit\"eDo");
        // TL100, TL101: the lead-in's points twice, then its end with the
        // flat face's row (band 19 + speed 3 − 1) and the path done.
        assert!(lines[init + 2].starts_with("bDoCnd(gIn>0)iDo\"pLeadIn(150,-5,25,0,0,1,0,-5,0,0,0,0,5,0,"), "{}", lines[init + 2]);
        let term = at("bDoFix\"pLdiTerm(21)\"eDo");
        assert_eq!(lines[term + 1], "pPointer(5,150,-5,25)");
        // TL104: the last 5 mm of the cut are the lead-out window.
        let ldo = at("bDoLbl\"pLdoInit\"eDo");
        assert!(lines[ldo + 1].starts_with("bDoCnd(gOut>0)iDo\"pLeadOut(") || lines[ldo + 1].starts_with("bDoCnd(gOut>"), "{}", lines[ldo + 1]);
        let ldo_end = at("bDoLbl\"pLdoTerm\"eDo");
        // TL105, TL151: 2 mm of over-travel along the start of the cut.
        let ext = at("bDoLbl\"pExtInit\"eDo");
        let ext_end = at("bDoLbl\"pExtTerm\"eDo");
        assert!(term < ldo && ldo < ldo_end && ldo_end < ext && ext < ext_end && ext_end < at("pGeoTerm"));
        assert!(lines[ext + 1].starts_with("bDoCnd(gExt<=0)iDo\"pGeoExt(150,-5,25,"), "{}", lines[ext + 1]);
        assert!(lines[ext..ext_end].iter().any(|l| l.contains("X152")), "the over-travel ends 2 mm along: {:?}", &lines[ext..ext_end]);
    }

    /// TL157, TL154: only programs for machine software 02.01 and parts
    /// that start at or after the bar's end.
    #[test]
    fn other_software_and_parts_before_the_bar_end_are_refused() {
        let (mut cam, m) = demo();
        cam.machine_version = "V02.03.00".into();
        let e = main_program(&cam, &m, "x").unwrap_err();
        assert!(e.contains("02.03.00") && e.contains("02.01 only"), "{e}");
        cam.machine_version = "v02.01.00".into();
        cam.x_min_iso = -1.0;
        assert!(main_program(&cam, &m, "x").unwrap_err().contains("X below 0"));
    }

    /// TL140–TL142: the cut-parameter row from the bevel band, the face's
    /// speed and whether it is flat; markings 28, or 29 with nitrogen.
    #[test]
    fn rows_follow_the_bevel_band_speed_and_flat_or_corner() {
        let s = Settings::of(&Machine::default());
        let mut cam = TubeCam { section: 2, ..Default::default() };
        cam.contours.push(crate::engine::tubecam::CamContour { cone_sr_max: 20.0, ..Default::default() });
        let mut g = Geo::default();
        let mut flat = line_face(face::CUT, &[(0.0, 0.0), (1.0, 0.0)]);
        flat.r_mid = 1000.0;
        flat.speed = 2;
        let mut corner = flat.clone();
        corner.flat = false;
        corner.r_mid = 4.0;
        let mut coned = flat.clone();
        coned.cone_max = 3.0;
        coned.r_mid = 0.0;
        g.faces = vec![flat, corner, coned];
        set_rows(&cam, &mut g, 0, &s).unwrap();
        assert_eq!(g.faces.iter().map(|f| f.row).collect::<Vec<_>>(), vec![12, 14, 14]);
        assert_eq!(g.faces[0].row_selection, trace::RowSelection::Automatic {
            by_face: false, angle_degrees: 20.0, band: 11, corner: false, speed_level: 2,
        });
        assert!(matches!(g.faces[2].row_selection, trace::RowSelection::Automatic { corner: true, .. }));
        cam.section = 1;
        set_rows(&cam, &mut g, 0, &s).unwrap();
        assert_eq!(g.faces[1].row, 12, "a round tube's faces are all flat");
        g.marked = true;
        set_rows(&cam, &mut g, 0, &s).unwrap();
        assert_eq!(g.faces[0].row, 28);
        cam.contours[0].options.push((3, "2".into()));
        set_rows(&cam, &mut g, 0, &s).unwrap();
        assert_eq!(g.faces[0].row, 29);
        assert_eq!(g.faces[0].row_selection, trace::RowSelection::Marking);
        g.marked = false;
        g.faces[0].controls.row = Some(25);
        set_rows(&cam, &mut g, 0, &s).unwrap();
        assert_eq!(g.faces[0].row_selection, trace::RowSelection::FaceOverride);
        cam.contours[0].options.extend([(24, "1".into()), (25, "25".into())]);
        set_rows(&cam, &mut g, 0, &s).unwrap();
        assert_eq!(g.faces[0].row, 25);
        assert_eq!(g.faces[0].row_selection, trace::RowSelection::ContourOverride);
    }

    /// TL124, TL146: the envelope's height at a turn, the lowest degree
    /// winning a tie; the head's lift radius per section.
    #[test]
    fn envelope_ties_and_lift_radius() {
        let mut env = vec![10.0; 360];
        env[90] = 12.0;
        assert_eq!(envelope_at(&env, 89.6), 12.0 - 90.0 * 1e-14);
        assert!(envelope_at(&env, 0.0) > envelope_at(&env, 1.0));
        let round = TubeCam { section: 1, dim_x: 60.0, dim_y: 60.0, ..Default::default() };
        assert_eq!(clearance_radius(&round), 35.0);
        let rect = TubeCam { section: 3, dim_x: 80.0, dim_y: 40.0, corner_r: 4.0, ..Default::default() };
        assert!((clearance_radius(&rect) - ((16.0f64.powi(2) + 36.0f64.powi(2)).sqrt() + 14.0)).abs() < 1e-9);
    }

    /// TL164, TL166, TL168: settings-file numbers and switches, the fibre
    /// source, and tool lengths found by their code.
    #[test]
    fn settings_file_values_follow_the_post() {
        let m = Machine::from_ini("[Parameters]\r\nsHWCam=01.02.01\r\niLaserType=45 ; fibre\r\ndA=1,5;;x\r\nbOn=True\r\nbOff=-1\r\n[hardware]\r\niNumUgelli=2\r\niCodiceUgello(0)=10\r\ndLunghUgello(0)=18\r\niCodiceUgello(1)=12\r\ndLunghUgello(1)=22\r\n");
        assert!(m.fiber());
        assert_eq!(m.num("Parameters", "dA", 0.0), 15.0);
        assert!(m.flag("Parameters", "bOn", false));
        assert!(!m.flag("Parameters", "bOff", true));
        assert_eq!(m.tool(Some(12), true).unwrap().1, 22.0);
        assert_eq!(m.tool(Some(99), true).unwrap().1, 18.0);
        assert!(!Machine::default().fiber());
    }

    #[test]
    fn machine_settings_read_with_defaults() {
        let m = Machine::from_ini("[Parameters]\r\niDecimaliPunti=3\r\n[hardware]\r\nb2D3DValue=1\r\ndDist_testa_lunetta=80.5\r\n");
        assert_eq!(m.point_dec(), 3);
        assert_eq!(m.vector_dec(), 6);
        assert!(m.tilts());
        assert_eq!(m.num("Hardware", "dDist_testa_lunetta", 1.0), 80.5);
        assert_eq!(m.num("hardware", "missing", 7.0), 7.0);
    }
}
