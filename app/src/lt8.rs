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
    /// (TL164: cut at the first `;`, `,` read as `.`, only signs, digits and
    /// the point kept).
    pub fn num(&self, section: &str, key: &str, default: f64) -> f64 {
        self.text(section, key).and_then(ini_number).unwrap_or(default)
    }
    pub fn int(&self, section: &str, key: &str, default: i64) -> i64 {
        self.num(section, key, default as f64).round() as i64
    }
    /// On or off (TL164): on when the text says `true` or its number is
    /// above 0.
    pub fn flag(&self, section: &str, key: &str, default: bool) -> bool {
        match self.text(section, key) {
            Some(v) if v.to_ascii_lowercase().contains("true") => true,
            Some(v) => ini_number(v).map(|n| n > 0.0).unwrap_or(default),
            None => default,
        }
    }
    /// The machine's laser is a fibre laser (TL166).
    pub fn fiber(&self) -> bool {
        (40..=59).contains(&self.int("Parameters", "iLaserType", 0))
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
    let t: String = v.split(';').next().unwrap_or("").replace(',', ".").chars().filter(|c| "+-.0123456789".contains(*c)).collect();
    t.parse::<f64>().ok()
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
    kind: u16,
    flat: bool,
    r_mid: f64,
    speed: u8,
    cone_max: f64,
    cone_sr_max: f64,
    len: f64,
    sensor: bool,
    row: i64,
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
    /// The face where the release turn is written (TL108), last cut only.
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
    stretch: f64,
    lead_out: f64,
    clc_off_len: f64,
    flat_radius: f64,
}

impl Settings {
    fn of(m: &Machine) -> Settings {
        let rest_offset = m.num("hardware", "dOffsetSpostLunetta", 5.0).max(2.0);
        let mut trc = m.text("Parameters", "dTRCoffset").and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or_else(|| m.num("Parameters", "dTRCdisablingShiftLength", 0.5).abs()).abs();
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
            stretch: m.num("Parameters", "dStretchGeosLength", 2.0),
            lead_out: m.num("Parameters", "dLeadOutThreas", 5.0),
            clc_off_len: m.num("Parameters", "dSoglia_A_OUT_5", 1.0),
            flat_radius: m.num("Parameters", "dRaggiatura_definizione_faccia_piana", 30.0),
        }
    }
}

/// The support envelope's height at a turn (TL124: values made strictly
/// different by a tiny step per degree, so the lowest degree wins a tie).
fn envelope_at(env: &[f64], a: f64) -> f64 {
    if env.is_empty() {
        return 0.0;
    }
    let n = env.len() as f64;
    let step = 360.0 / n;
    let k = modulo((a / step).round(), n) as usize % env.len();
    env[k] - k as f64 * 1e-14
}

/// Each face starts where the one before ends (TL60): an end within 0.1 mm
/// and 5° of the next face's start is moved onto it (keeping its laser
/// switch); one further off gets the start added as a point of its own.
fn join_faces(g: &mut Geo) {
    for i in 1..g.faces.len() {
        let start = g.faces[i].pts[0].clone();
        let end = g.faces[i - 1].end().clone();
        let (d, ang) = (dist(start.p, end.p), angle_deg(start.v, end.v));
        if d <= 1e-4 && ang <= 0.001 {
            continue;
        }
        let mut q = start;
        q.laser = end.laser;
        if d < 0.1 && ang < 5.0 {
            *g.faces[i - 1].pts.last_mut().expect("a face has points") = q;
        } else if !(g.faces[i].lead_in() && g.faces[i - 1].kind == face::JOINT) {
            q.join = true;
            g.faces[i - 1].pts.push(q);
        }
    }
}

/// Copy the start of a closed cut's own path after its end, `len` long,
/// as the over-travel (TL151). False when the cut isn't closed.
fn stretch_exit(g: &mut Geo, mut len: f64) -> bool {
    if len <= 0.0 {
        return false;
    }
    let first = g.faces.iter().position(|f| !f.lead_in() && f.kind != face::SCRAP_SPLIT).unwrap_or(0);
    if g.faces.last().map(|f| f.kind) == Some(face::EXIT_ALONG) {
        return false;
    }
    if dist(g.faces[first].pts[0].p, g.end().p) > 0.01 {
        return false;
    }
    // Over the path as it was, not the copies pushed below: the travel is
    // under the path's length, so only a damaged file reaches its end.
    let end = g.faces.len();
    let mut i = first;
    while i < end && g.faces[i].kind != face::JOINT {
        let src = g.faces[i].clone();
        let mut f = src.clone();
        f.kind = face::EXIT_ALONG;
        f.pts[0].laser = 0;
        let mut done = false;
        for j in 1..f.pts.len() {
            f.pts[j].laser = 0;
            let d = dist(src.pts[j - 1].p, src.pts[j].p);
            if d < len {
                len -= d;
                continue;
            }
            let t = 1.0 - len / d;
            let (a, b) = (&src.pts[j - 1], &src.pts[j]);
            let q = &mut f.pts[j];
            for k in 0..3 {
                q.p[k] -= (b.p[k] - a.p[k]) * t;
                q.v[k] -= (b.v[k] - a.v[k]) * t;
            }
            q.a = turn_of(q.v);
            let ar = q.a.to_radians();
            q.y2d = ar.cos() * q.p[1] - ar.sin() * q.p[2];
            q.z2d = ar.sin() * q.p[1] + ar.cos() * q.p[2];
            f.pts.truncate(j + 1);
            len = 0.0;
            done = true;
            break;
        }
        g.faces.push(f);
        if done || len == 0.0 {
            break;
        }
        i += 1;
    }
    true
}

/// The cut-parameter row of each face (TL140–TL142).
fn set_rows(cam: &TubeCam, g: &mut Geo, k: usize, s: &Settings) {
    let c = &cam.contours[k];
    if g.marked {
        let n2 = c.option(3).map(|v| v.round() as i64 == 2).unwrap_or(false);
        for f in g.faces.iter_mut() {
            f.row = if n2 { 29 } else { 28 };
        }
        return;
    }
    let face_by_face = cam.option(48).and_then(|v| v.trim().parse::<f64>().ok()).map(|v| v.round() as i64 == 2).unwrap_or(false);
    let forced = c.option(24).map(|v| v != 0.0).unwrap_or(false);
    let round_like = cam.section == 1 || cam.section == 7;
    for f in g.faces.iter_mut() {
        if forced {
            f.row = c.option(25).unwrap_or(0.0).round() as i64;
            continue;
        }
        let ang = if face_by_face { f.cone_max } else { c.cone_sr_max };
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
    }
}

/// Path lengths along each cut, measured back from its end (TL103, TL104),
/// and where the sensor's Z− goes off and the release turn is written.
fn set_paths(g: &mut Geo, env: &[f64], last: bool, s: &Settings) {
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
            if last && release.is_none() && envelope_at(env, pa) - envelope_at(env, end_turn) > 6.0 {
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
    if last {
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
fn trc_dir(g: &Geo, len: f64, back: bool, fi: usize, pi: usize, towards: V3, part_min_x: f64) -> V3 {
    let here = g.faces[fi].pts[pi].p;
    let mut other: Option<V3> = None;
    if back {
        'b: for i in (0..=fi).rev() {
            let hi = if i == fi { pi as isize - 1 } else { g.faces[i].pts.len() as isize - 1 };
            let mut j = hi;
            while j >= 0 {
                let q = g.faces[i].pts[j as usize].p;
                if dist(here, q) > 0.1 {
                    other = Some(q);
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
                    other = Some(q);
                    break 'f;
                }
            }
        }
    }
    let mut t = match other {
        Some(q) => unit(sub(here, q)),
        None => [0.0, 1.0, 0.0],
    };
    if length(t) == 0.0 {
        t = [0.0, 1.0, 0.0];
    }
    let to = unit(sub(towards, here));
    let mut sides = [unit(cross(t, g.faces[fi].pts[pi].n)), [0.0; 3]];
    if length(sides[0]) == 0.0 {
        sides[0][0] = 1.0;
    }
    sides[1] = [-sides[0][0], -sides[0][1], -sides[0][2]];
    let mut k = 0;
    if length(to) != 0.0 {
        let a0 = dot(sides[0], to).acos();
        let a1 = dot(sides[1], to).acos();
        if a1 < a0 {
            k = 1;
        }
    } else {
        k = 1;
    }
    if sides[k][0] * len + here[0] < part_min_x {
        k = (k + 1) % 2;
    }
    sides[k]
}

fn points_equal(a: &Pt, b: &Pt) -> bool {
    dist(a.p, b.p) < 0.005 && angle_deg(a.v, b.v).abs() < 0.1
}

/// The part's whole program text for machine software 02.01 (TL66–TL118),
/// lines ending CR LF. `stamp` is the date and time written in its header
/// (`dd/MM/yyyy HH:mm:ss`).
pub fn main_program(cam: &TubeCam, m: &Machine, stamp: &str) -> Result<String, String> {
    let mut s = Settings::of(m);
    // TL167: a version naming a tilt head tilts too.
    s.tilt = s.tilt || cam.machine_version.to_ascii_uppercase().contains("TILT");
    let setups = crate::lt8calc::setup_lines(cam, m)?;
    if setups.len() != cam.contours.len() {
        return Err("the setup lines don't match the cuts".into());
    }
    if cam.machine_family.trim() != "LT8" {
        return Err(format!("the part was made for a {} machine, not an LT8", cam.machine_family));
    }
    let ver = machine_version(cam);
    if version_cmp(&ver, "02.01.00").is_lt() || version_cmp(&ver, "02.02.00").is_ge() {
        return Err(format!("the part is set for LT8 software {ver}; this post writes programs for 02.01 only (FEATURES TUB-32)"));
    }
    if cam.x_min_iso < -0.001 {
        return Err("the part starts before the bar's end (X below 0)".into());
    }
    let clear = clearance_radius(cam);
    // TL179: the height-sampling point before each cut (on the move into it).
    let sampling: Vec<Option<Pt>> = (0..cam.contours.len()).map(|k| cam.rapids.get(k).and_then(|r| r.sampling.first()).map(Pt::from_cam)).collect();
    // Cuts with their faces and points.
    let mut geos: Vec<Geo> = Vec::new();
    for c in &cam.contours {
        let mut g = Geo { marked: c.kind == geo::MARK, len: c.len, xmin: c.xmin, xmax: c.xmax, ..Default::default() };
        for f in &c.faces {
            let mut pts = vec![Pt::from_cam(&f.start)];
            pts.extend(f.points.iter().map(Pt::from_cam));
            g.faces.push(Face { kind: f.kind, flat: f.flat, r_mid: f.r_mid, speed: f.speed, cone_max: f.cone_max, cone_sr_max: f.cone_sr_max, len: f.len, sensor: f.sensor, row: 0, pts });
        }
        join_faces(&mut g);
        g.first_cut = g.faces.iter().position(|f| !f.lead_in()).unwrap_or(0);
        g.last_cut = g.faces.iter().rposition(|f| !f.exit()).unwrap_or(0);
        geos.push(g);
    }
    let mut rap_start: Vec<Option<Pt>> = cam.rapids.iter().map(|r| r.start.as_ref().map(Pt::from_cam)).collect();
    let mut rap_end: Vec<Option<Pt>> = cam.rapids.iter().map(|r| r.end.as_ref().map(Pt::from_cam)).collect();
    for (k, g) in geos.iter_mut().enumerate() {
        if !g.marked {
            let d = s.stretch.min(g.len * 0.2);
            if stretch_exit(g, d) {
                rap_start[k + 1] = Some(g.end().clone());
            }
        }
    }
    let n = geos.len();
    for k in 0..n {
        set_rows(cam, &mut geos[k], k, &s);
        set_paths(&mut geos[k], &cam.envelope, k + 1 == n, &s);
    }
    let mut w = Writer { s: Some(&s), lines: Vec::new(), ..Default::default() };
    w.header(cam, m, stamp, n);
    for k in 0..n {
        if k == 0 {
            rap_start[0] = Some(geos[0].start().lifted(clear, 0.5));
        }
        if k + 1 == n {
            rap_end[k + 1] = Some(geos[k].end().lifted(clear, 0.5));
        }
        // TL145, TL179: the side steps lean towards the sampling point when
        // the cut (or the next) has one, else towards the move.
        let from = match &sampling[k] {
            Some(p) => p.clone(),
            None => rap_start[k].clone().ok_or_else(|| format!("cut {}: the move into it has no start", k + 1))?,
        };
        let to = match sampling.get(k + 1).cloned().flatten() {
            Some(p) => p,
            None => rap_end[k + 1].clone().ok_or_else(|| format!("cut {}: the move out of it has no end", k + 1))?,
        };
        set_trc(&mut geos[k], s.trc_len, &from, &to, cam.x_min_iso);
        w.contour(&mut geos[k], k, n, &setups[k], &cam.envelope, sampling[k].as_ref())?;
    }
    w.out("pTerm");
    w.out("Ret");
    w.out(&format!(";PP{}{}", cam.machine_family.trim().to_ascii_uppercase().replace("LT", ""), if m.fiber() { " Fiber" } else { "" }));
    if !cam.guid_doc.is_empty() {
        w.out(&format!(";INFO[PathDoc] = {}", cam.path_doc));
        w.out(&format!(";INFO[GUID_Doc] = {}", cam.guid_doc));
        w.out(&format!(";INFO[GUID_CAM] = {}", cam.guid_cam));
    }
    let mut text = w.lines.join("\r\n");
    text.push_str("\r\n");
    Ok(text)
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
            let d = trc_dir(g, len, false, i, j, from.p, part_min_x);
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
            let d = trc_dir(g, len, true, i, j, to.p, part_min_x);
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
    /// Path left at the last restart mark, and the next mark's number.
    mark_path: f64,
    mark_no: i64,
    /// [0] a point was written, [1] in a joint, [2] in the lead-out window,
    /// [3] the lead-in is closed, [4] in the over-travel.
    flags: [bool; 5],
    row: i64,
    in_lead: bool,
    clc_off: bool,
    sensor_off: bool,
    start_to_end: f64,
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
    fn header(&mut self, cam: &TubeCam, m: &Machine, stamp: &str, ncuts: usize) {
        let s = self.st();
        let nd = s.nd;
        let comment = cam.option(14).unwrap_or("").to_string();
        let hmi_newer = version_cmp(m.text("Parameters", "sHMIPP").unwrap_or("00.00.00"), "02.02.00") == std::cmp::Ordering::Greater;
        let tol = if hmi_newer { m.num("Parameters", "dTolleranzaAngolareTilt", 0.5) } else { 0.1 };
        let three_d = cam.xz_max.abs().max(cam.xz_min.abs()) >= tol;
        let material = if cam.material.to_ascii_lowercase().contains("fe") { "Fe".to_string() } else { cam.material.clone() };
        let section = if cam.section == 66 { 6 } else { cam.section };
        let (conf, insert) = focal_extension(cam, m);
        let nozzle = nozzle_length(cam, m);
        let mut h = Vec::new();
        h.push(format!(";-->'_'{comment}"));
        h.push(format!("pSetStr(INFO_DATE_TIME,\"{stamp}\")"));
        h.push("pSetStr(INFO_PP_VER,\"PPLaserTube.5.2.0.0\")".to_string());
        h.push(format!("pSetStr(INFO_ISO_PP_COMP_VER,\"{}\")", machine_version(cam)));
        h.push(format!("pSetStr(INFO_UNIT,\"{}\")", if cam.cad_inch { "mm_in" } else { "mm" }));
        h.push(format!("pSetNum(PART_MIN_LEN,{})", num(round_to(cam.x_max_iso, 6), nd)));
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
        h.push(format!("pInit({ncuts})"));
        let text = h.join("\r\n");
        self.out(&text);
    }

    /// `;pRst(…)`: a point the control can restart from (TL103).
    fn restart_mark(&mut self, g: &Geo, face_i: usize, pos: Pos) {
        if !(self.mark_no >= 0 && !self.last.restart) {
            return;
        }
        if !(self.mark_path - self.last.to_end > 2.0 || pos != Pos::Mid) {
            return;
        }
        let mut tail = String::new();
        if self.mark_no != 0 && pos != Pos::End {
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

    fn contour(&mut self, g: &mut Geo, k: usize, n: usize, setup: &[String], env: &[f64], sampling: Option<&Pt>) -> Result<(), String> {
        // Start of the cut (TL82).
        self.flags = [false; 5];
        self.mark_no = 0;
        self.last = g.start().clone();
        self.last.restart = false;
        self.start_to_end = g.start().to_end;
        self.out(&format!(";---------------- Inizio geometria n\u{b0} {} -----------------", k + 1));
        self.mark_path = self.last.to_end;
        self.restart_mark(g, 0, Pos::Start);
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
            self.row = g.faces[0].row;
            let st = g.start().clone();
            let line = self.cycle("pLeadIn(", &st, sampling, 0.0, st.trc[0], &format!(",{})", self.row));
            self.out(&line);
            self.flags[3] = true;
        }
        let nf = g.faces.len();
        for i in 0..nf {
            self.face(g, i, k + 1 == n, env)?;
            self.between_faces(g, i, &mut lead_out_closed);
        }
        self.after_contour(g);
        self.out("pGeoTerm");
        Ok(())
    }

    fn between_faces(&mut self, g: &Geo, i: usize, lead_out_closed: &mut bool) {
        let nf = g.faces.len();
        if !self.flags[3] {
            if i + 1 < nf {
                if !g.faces[i + 1].lead_in() {
                    self.flags[3] = true;
                    self.row = g.faces[i + 1].row;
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
                self.out(&t);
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
                self.out(&t);
            } else {
                let line = format!("bDoCnd(gExt>{})iDo\"{t}\"eDo", self.n(last.after_end));
                self.out(&line);
            }
            self.out("bDoLbl\"pExtTerm\"eDo");
        } else {
            self.restart_mark(g, nf - 1, Pos::End);
            let e = g.end().clone();
            let t = e.trc[0].unwrap_or([0.0; 3]);
            let line = format!("pCutOut({},{},{},{})", self.wks(&e), self.n(t[0]), self.n(t[1]), self.n(t[2]));
            self.out(&line);
        }
    }

    fn face(&mut self, g: &Geo, i: usize, last_cut_of_part: bool, env: &[f64]) -> Result<(), String> {
        let f = &g.faces[i];
        if f.kind == face::EXIT_OUTSIDE {
            return Ok(());
        }
        if (f.lead_in() || f.pts[0].laser == 1) && !self.in_lead {
            self.in_lead = true;
        }
        if self.in_lead && !f.lead_in() {
            self.lead_term(g, i);
            self.in_lead = false;
            self.flags[1] = false;
        }
        if last_cut_of_part && g.release_face == Some(i) {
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
            let q = f.pts[j].clone();
            if points_equal(&q, &self.last) {
                continue;
            }
            if ends_off && !self.clc_off && self.last.to_end < 0.001 {
                self.out("pSetNum(OPT_CLC_MINUS,0)");
                self.clc_off = true;
            }
            let (text, lead_path) = self.point_text(g, i, &q);
            if f.row != self.row {
                if lead_path >= 0.0 {
                    let line = format!("bDoCnd(gIn>{})iDo\"tTool({})\"eDo", self.n(lead_path.max(0.0)), f.row);
                    self.out(&line);
                } else {
                    let line = format!("tTool({})", f.row);
                    self.out(&line);
                }
                self.row = f.row;
            }
            if angle_deg(self.last.v, q.v).abs() > 91.0 {
                return Err(format!("cut {}: the tool turns more than 91° between two points", i + 1));
            }
            self.out(&text);
            self.last = q;
            self.flags[0] = true;
        }
        Ok(())
    }

    /// Leaving the lead-in (TL101).
    fn lead_term(&mut self, g: &Geo, i: usize) {
        let row = g.faces[i].row;
        self.row = row;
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
        let mut pre = String::new();
        let mut mid = String::new();
        let mut guard = String::new();
        let text;
        if lead_path >= 0.0 || after >= 0.0 || lead_out >= 0.0 {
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
            } else if lead_path >= 0.0 && begin_lead {
                text4 = modal;
                if self.n(lead_path + seg) != self.n(lead_path) || !self.flags[0] {
                    let g0 = if self.flags[0] {
                        format!("bDoCnd((gIn>{})And(gIn<={}))iDo", self.n(lead_path), self.n(lead_path + seg))
                    } else {
                        format!("bDoCnd(gIn>{})iDo", self.n(lead_path))
                    };
                    self.row = f.row;
                    mid = format!("{g0}\"{}\"eDo\r\n", self.cycle("pLeadIn(", q, Some(&last), lead_path, last.trc[0], &format!(",{})", self.row)));
                }
                guard = format!("bDoCnd(gIn>{})iDo", self.n(lead_path));
            } else if lead_out >= 0.0 && self.n(lead_out + seg) != self.n(lead_out) {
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
    let v = cam.machine_version.trim().to_ascii_uppercase().replace('V', "");
    if v.len() < 7 {
        "01.00.00".into()
    } else {
        v
    }
}

/// Compare dotted version numbers (`02.01.00`, a leading `V` ignored).
pub fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |s: &str| -> Vec<i64> { s.trim().trim_start_matches(['V', 'v']).split('.').map(|p| p.trim().parse().unwrap_or(0)).collect() };
    parts(a).cmp(&parts(b))
}

/// The length of the machine's tool part with this code, from its numbered
/// keys (`<code key>(i)` → `<length key>(i)`) when the machine lists more
/// than one; else, or when none has the code, entry 0's (TL168). The header
/// and each cut's setup lines both take their lengths from here.
fn tool_length(m: &Machine, code: Option<f64>, count_key: &str, code_key: &str, len_key: &str, def: f64) -> f64 {
    let n = m.int("hardware", count_key, 1);
    if let (Some(code), true) = (code, n > 1) {
        for i in 0..n.min(100) {
            if m.num("hardware", &format!("{code_key}({i})"), code) == code {
                return m.num("hardware", &format!("{len_key}({i})"), def);
            }
        }
    }
    m.num("hardware", &format!("{len_key}(0)"), def)
}

/// The nozzle's length (TL168): part option 49's nozzle code, else 10.
pub fn nozzle_length(cam: &TubeCam, m: &Machine) -> f64 {
    let code = cam.option(49).and_then(|v| v.trim().parse::<f64>().ok()).filter(|c| *c >= 0.0).unwrap_or(10.0);
    tool_length(m, Some(code), "iNumUgelli", "iCodiceUgello", "dLunghUgello", 18.0)
}

/// The focal extension's code and length (TL80, TL168): part option 50
/// when set, else the machine's first extension (estimated).
pub fn focal_extension(cam: &TubeCam, m: &Machine) -> (i64, f64) {
    let code = cam.option(50).and_then(|v| v.trim().parse::<f64>().ok()).map(|v| v.round() as i64).filter(|c| *c > 0).unwrap_or_else(|| m.int("hardware", "iCodiceProlungaFocale(0)", 0)).max(0);
    // The length is the extension the header names, so the two agree.
    (code, tool_length(m, Some(code as f64), "iNumProlungheFocale", "iCodiceProlungaFocale", "dLunghezzaProlungaFocale", 0.0))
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

    /// TL60: an end within 0.1 mm of the next face's start is moved onto it
    /// and keeps its own laser switch; one further off gets a joining point.
    #[test]
    fn faces_are_joined_end_to_start() {
        let mut g = Geo::default();
        g.faces.push(line_face(face::LEAD_LINE, &[(0.0, 0.0), (5.0, 0.0)]));
        g.faces.push(line_face(face::CUT, &[(5.0, 0.0004), (10.0, 0.0)]));
        g.faces.push(line_face(face::CUT, &[(10.5, 0.0), (20.0, 0.0)]));
        g.faces[0].pts[2].laser = 2;
        join_faces(&mut g);
        let e = g.faces[0].end();
        assert_eq!((e.p[1], e.laser), (0.0004, 2));
        assert_eq!(g.faces[0].pts.len(), 3);
        assert_eq!(g.faces[1].pts.len(), 4);
        assert!(g.faces[1].end().join && g.faces[1].end().p[0] == 10.5);
    }

    /// TL151: a closed cut runs on over its own start for the length asked,
    /// the laser switch left alone; an open one doesn't.
    #[test]
    fn closed_cuts_run_on_over_their_start() {
        let mut g = Geo::default();
        g.faces.push(line_face(face::LEAD_LINE, &[(0.0, 0.0), (0.0, 5.0)]));
        g.faces.push(line_face(face::CUT, &[(0.0, 5.0), (10.0, 5.0), (10.0, 15.0), (0.0, 15.0), (0.0, 5.0)]));
        assert!(stretch_exit(&mut g, 2.0));
        let f = g.faces.last().unwrap();
        assert_eq!(f.kind, face::EXIT_ALONG);
        assert_eq!(f.end().p, [2.0, 5.0, 25.0]);
        assert!(f.pts.iter().all(|q| q.laser == 0));
        let mut open = Geo::default();
        open.faces.push(line_face(face::CUT, &[(0.0, 0.0), (10.0, 0.0)]));
        assert!(!stretch_exit(&mut open, 2.0));
        assert_eq!(open.faces.len(), 1);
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
        set_rows(&cam, &mut g, 0, &s);
        assert_eq!(g.faces.iter().map(|f| f.row).collect::<Vec<_>>(), vec![12, 14, 14]);
        cam.section = 1;
        set_rows(&cam, &mut g, 0, &s);
        assert_eq!(g.faces[1].row, 12, "a round tube's faces are all flat");
        g.marked = true;
        set_rows(&cam, &mut g, 0, &s);
        assert_eq!(g.faces[0].row, 28);
        cam.contours[0].options.push((3, "2".into()));
        set_rows(&cam, &mut g, 0, &s);
        assert_eq!(g.faces[0].row, 29);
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
        let m = Machine::from_ini("[Parameters]\r\niLaserType=45 ; fibre\r\ndA=1,5;;x\r\nbOn=True\r\nbOff=-1\r\n[hardware]\r\niNumUgelli=2\r\niCodiceUgello(0)=10\r\ndLunghUgello(0)=18\r\niCodiceUgello(1)=12\r\ndLunghUgello(1)=22\r\n");
        assert!(m.fiber());
        assert_eq!(m.num("Parameters", "dA", 0.0), 1.5);
        assert!(m.flag("Parameters", "bOn", false));
        assert!(!m.flag("Parameters", "bOff", true));
        assert_eq!(tool_length(&m, Some(12.0), "iNumUgelli", "iCodiceUgello", "dLunghUgello", 0.0), 22.0);
        assert_eq!(tool_length(&m, Some(99.0), "iNumUgelli", "iCodiceUgello", "dLunghUgello", 0.0), 18.0);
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
