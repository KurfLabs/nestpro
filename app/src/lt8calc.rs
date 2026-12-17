//! The LT8 post's per-cut setup lines (TUB-13): what the control needs to
//! know about a cut before it starts it — which flat faces it touches, the
//! head's X range, the tilt, where the steady rest may stand, the approach
//! from the last cut, the cut's technology and scrap, and where the tube
//! can be measured (TL83–TL91, TL129–TL150).
//!
//! The post first tidies the CAD's paths the way the control expects them
//! (joins between path pieces, out-of-section lead-ins turned like the cut,
//! the over-travel on closed cuts, end trims recognised), then works out per
//! cut, in cut order: the head-centre X range, the steady-rest position,
//! the measuring positions on tube that is still whole, and the approach
//! from the previous cut. Numbers are printed the post's way (`lt8::num`).

use crate::engine::tubecam::{face, geo, CamContour, CamPoint, TubeCam};
use crate::lt8::{num, num3, round_to, Machine, Target};

mod support;
pub(crate) mod rest;
pub(crate) mod declarations;
pub(crate) mod jump;
mod reduction;
pub use reduction::Reduction;
pub use support::support_table;

/// TL128. Both programs depend on the same rest positions. Keep the
/// unrounded values until we've built both sets of lines.
pub struct Setup {
    pub lines: Vec<Vec<String>>,
    pub(crate) cut_settings: Vec<CutSettings>,
    pub(crate) rest: Vec<rest::Position>,
    pub(crate) declarations: Vec<declarations::Plan>,
    pub scrap: String,
    pub bounds: Bounds,
    pub reduction: Reduction,
    /// TL60, TL146 and TL151. The writer must see the exact same tools,
    /// joins and extensions as the head range and the steady rest.
    pub(crate) paths: Vec<Vec<Face>>,
}

/// TL143, TL221–222. Report the actual side and travel decision from
/// the same calculation that supplies the program lines.
#[derive(Clone, Copy)]
pub(crate) struct CutSettings {
    pub rapid_cut: bool,
    pub kerf_side: u8,
    pub requested_head_down: bool,
    pub head_down: bool,
    pub sample_turn: Option<[f64;3]>,
}

/// TL138. Part-wide tail allowances in the machine index. These are
/// independent of the individual boundaries written in the scrap table.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Bounds {
    pub spindle_shift: f64,
    pub tilt_bound: f64,
    pub scrap_min_geometry: f64,
    pub scrap_min_shift: f64,
}

/// For each cut, in order, its setup lines from `GEO_FACES_BITMASK` to
/// `OPT_MEAS_POS` (machine software 02.01), without line ends.
#[cfg(test)]
pub fn setup_lines(cam: &TubeCam, m: &Machine) -> Result<Vec<Vec<String>>, String> {
    Ok(calculate(cam, m, &mut m.target(cam)?)?.lines)
}

fn prepare(cam: &TubeCam, m: &Machine, target: &mut Target) -> Result<(Settings, Envelope, Section, Part), String> {
    // TL158. Coupled rest motion only becomes an option after 02.03.
    let mut set = Settings::read(m, target);
    if set.rest_dist == 0.0 {
        return Err("the machine settings give no head-to-steady-rest distance (dDist_testa_lunetta)".into());
    }
    let env = Envelope::new(&cam.envelope)?;
    // A tube small enough for the centring template: the steady rest can
    // only go back as far as the template allows (TL138).
    if m.flag("hardware", "bCentrTemplate", false) && 2.0 * env.at(env.highest(0.0, 360.0)) <= m.num("hardware", "rCentrTemplBarMaxDiag", 180.0) + 0.1 {
        set.x1_limit = m.num("hardware", "rCentrTemplMaxPosX1", 550.0);
    }
    let section = Section::of(cam)?;
    let mut part = Part::load(cam, &set, &section)?;
    part.check_travel(cam, &set, m, target)?;
    part.add_over_travel(&set);
    Ok((set, env, section, part))
}

pub(crate) fn calculate(cam: &TubeCam, m: &Machine, target: &mut Target) -> Result<Setup, String> {
    let (set, env, section, part) = prepare(cam, m, target)?;
    let rest = rest::Table::new(&part, &set, &section).checked()?;
    let x1: Vec<_> = rest.iter().map(|p| p.shift_mm).collect();
    let meas = part.measuring_positions(&set, &section, &env);
    let mut out = Vec::with_capacity(part.cuts.len());
    let mut cut_settings = Vec::with_capacity(part.cuts.len());
    let mut declarations = Vec::with_capacity(part.cuts.len());
    for (i, position) in rest.iter().enumerate() {
        let plan = part.declarations(i, &set, &section, &env, position.commanded_mm, meas[i]);
        out.push(plan.lines());
        let kerf_side = plan.kerf_side;
        declarations.push(plan);
        cut_settings.push(CutSettings {
            rapid_cut: target.rapid.adjusted(i),
            kerf_side,
            requested_head_down: cam.rapids.get(i).is_some_and(|r| r.kind == 10),
            head_down: part.travel[i].head_down,
            sample_turn: part.cuts[i].sampling.get(1).map(|p|p.v),
        });
    }
    let scrap = part.scrap(&set, &x1, m.point_dec());
    let reduction = part.reduction(cam,&set,m,target)?;
    let bounds = part.bounds(cam, &set, &x1,reduction.tail_difference);
    let paths = part.cuts.into_iter().map(|cut| cut.faces).collect();
    Ok(Setup { lines: out, cut_settings, rest, declarations, scrap, paths, bounds, reduction })
}

// ---------------------------------------------------------------- numbers

/// Round half to even to a whole number (the post's integer conversion).
fn round_int(v: f64) -> f64 {
    if v.is_finite() {
        v.round_ties_even()
    } else {
        0.0
    }
}

/// The remainder that is never negative for a positive modulus.
fn modp(v: f64, m: f64) -> f64 {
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

fn rad(deg: f64) -> f64 {
    deg * std::f64::consts::PI / 180.0
}

fn deg(rad: f64) -> f64 {
    rad / std::f64::consts::PI * 180.0
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn norm(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// Angle between two vectors in degrees; 90 when either is zero.
fn angle_between(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (ma, mb) = (norm(a), norm(b));
    let mut c = 0.0;
    if ma != 0.0 && mb != 0.0 {
        c = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) / (ma * mb);
    }
    if !c.is_finite() {
        c = 0.0;
    }
    c.clamp(-1.0, 1.0).acos() * 180.0 / std::f64::consts::PI
}

/// The tube turn (A) that brings a direction up: 0 = +Z, 90 = +Y (TL frame).
fn turn_of(v: [f64; 3]) -> f64 {
    let (y, z) = (v[1], v[2]);
    let a = if z > 0.0 {
        if y > 0.0 {
            deg((y / z).atan().abs())
        } else if y == 0.0 {
            0.0
        } else {
            360.0 - deg((y / z).atan().abs())
        }
    } else if z == 0.0 {
        if y > 0.0 {
            90.0
        } else if y < 0.0 {
            270.0
        } else {
            0.0
        }
    } else if z < 0.0 {
        if y > 0.0 {
            180.0 - deg((y / z).atan().abs())
        } else if y == 0.0 {
            180.0
        } else {
            180.0 + deg((y / z).atan().abs())
        }
    } else {
        0.0
    };
    modp(a, 360.0)
}

/// The head's lean (B) along the bar, degrees.
fn lean_of(v: [f64; 3]) -> f64 {
    let n = norm(v);
    let x = if n != 1.0 && n != 0.0 { v[0] / n } else { v[0] };
    let b = deg(x.clamp(-1.0, 1.0).asin());
    if b.is_finite() {
        b
    } else {
        0.0
    }
}

// ---------------------------------------------------------------- settings

/// An option's on/off value as the CAD writes it (`1`, `0`, `True`).
fn option_on(v: Option<&str>) -> bool {
    match v.map(str::trim) {
        Some(t) if t.eq_ignore_ascii_case("true") => true,
        Some(t) => t.parse::<f64>().map(|n| n != 0.0).unwrap_or(false),
        None => false,
    }
}

/// The machine values the setup lines use, with the post's defaults.
struct Settings {
    rest_dist: f64,
    rest_offset: f64,
    jaw_width: f64,
    x1_limit: f64,
    tilt_tol: f64,
    box_margin: f64,
    meas_edge: f64,
    ellipse_dz: f64,
    over_travel: f64,
    weld_reach: f64,
    head_len: f64,
    head_nodes: Vec<(f64, f64)>,
    shoulder_nodes: Vec<(f64, f64)>,
    rest_nodes: Vec<(f64, f64)>,
    /// Contour and part options the machine accepts; `None` = all.
    geo_opts: crate::lt8::Enabled,
    part_opts: crate::lt8::Enabled,
    trc_on: bool,
}

/// TL385. Use one set of dimensions for the rest and the optional
/// review of the head against uncut stock.
pub(crate) fn head_nodes(m: &Machine, nozzle: f64, extension: f64) -> Vec<(f64, f64)> {
    // Head outline: node 0 runs straight down to the nozzle tip, the
    // others mark the head's body; the nozzle and focal extension are
    // the ones the header names (TL168).
    let n_nodes = m.int("hardware", "iNumNodi", 1).max(1);
    let mut head_nodes = vec![(0.0, m.num("hardware", "dLunghezza", 250.0))];
    for i in 1..n_nodes.min(100) {
        head_nodes.push((m.num("hardware", &format!("d_Xnodo({i})"), 79.0), m.num("hardware", &format!("d_Znodo({i})"), 100.0)));
    }
    // Every head node above the tube gets the focal extension (the
    // attach height the settings file names is not used), node 0 also
    // the nozzle; node 0 is the head's whole length (TL129, TL132).
    head_nodes
        .iter()
        .enumerate()
        .map(|(i, &(x, z))| (x, if z > 0.0 { z + extension } else { z } + if i == 0 { nozzle } else { 0.0 }))
        .collect()
}

impl Settings {
    fn read(m: &Machine, target: &Target) -> Settings {
        let hw = m.hardware();
        let mut x1_limit = m.num("hardware", "dFinecorsaSwPositivoX1", 300.0);
        if hw > (0, 0, 0) {
            x1_limit += m.num("hardware", "dOffsetTestaLunetta", 56.0);
        }
        let head_nodes = head_nodes(m, target.nozzle, target.extension);
        let head_len = head_nodes[0].1;
        let list = |count: &str, xk: &str, zk: &str| -> Vec<(f64, f64)> {
            (0..m.int("hardware", count, 0).clamp(0, 100)).map(|i| (m.num("hardware", &format!("{xk}({i})"), -999.0), m.num("hardware", &format!("{zk}({i})"), -999.0))).collect()
        };
        Settings {
            rest_dist: m.num("hardware", "dDist_testa_lunetta", 83.1),
            rest_offset: m.num("hardware", "dOffsetSpostLunetta", 5.0).max(2.0),
            jaw_width: m.num("hardware", "dLarghezza_griffe_lunetta", 10.0),
            x1_limit,
            tilt_tol: m.num("Parameters", "dTolleranzaAngolareTilt", 0.5),
            box_margin: m.num("Parameters", "dMaggiorazioneIngombroGeo", 5.0),
            meas_edge: m.num("Parameters", "dOffsetPtMisuraTwistCent", 3.0),
            ellipse_dz: m.num("Parameters", "dMaxDzPtTorsioneEllisse", 1.0),
            over_travel: m.num("Parameters", "dStretchGeosLength", 2.0),
            weld_reach: m.num("Parameters", "rWeldMinProjectionZ", -1.0),
            head_len,
            head_nodes,
            shoulder_nodes: list("iNumNodiSpalla", "dXNodoSpalla", "dZNodoSpalla"),
            rest_nodes: list("iNumNodiLunetta", "dXNodoLunetta", "dZNodoLunetta"),
            geo_opts: target.geo.clone(),
            part_opts: target.part.clone(),
            trc_on: m.compensation_enabled(),
        }
    }

    fn part_opt_enabled(&self, id: u32) -> bool {
        self.part_opts.has(id)
    }

    fn geo_opt_enabled(&self, id: u32) -> bool {
        self.geo_opts.has(id)
    }
}

// ---------------------------------------------------------------- section

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Round,
    Square,
    Rectangle,
    FlatOval,
    SemiFlatOval,
    SpecialClosed,
    Elliptic,
    FlatBar,
    Angle,
    Channel,
    CSection,
    HBeam,
    Triangle,
    SpecialOpen,
    AngleInv,
    CInv,
    Other,
}

struct Section {
    /// As written in the file, and after degenerate shapes are recognised.
    raw: Kind,
    kind: Kind,
    /// Larger and smaller section dimension, corner radius.
    dmax: f64,
    dmin: f64,
    r: f64,
}

impl Section {
    fn of(cam: &TubeCam) -> Result<Section, String> {
        let raw = match cam.section {
            1 => Kind::Round,
            2 => Kind::Square,
            3 => Kind::Rectangle,
            4 => Kind::FlatOval,
            5 => Kind::SemiFlatOval,
            6 => Kind::SpecialClosed,
            7 => Kind::Elliptic,
            8 => Kind::FlatBar,
            9 => Kind::Angle,
            10 => Kind::Channel,
            11 => Kind::CSection,
            12 => Kind::HBeam,
            20..=22 => Kind::Triangle,
            66 => Kind::SpecialOpen,
            67 => Kind::AngleInv,
            68 => Kind::CInv,
            _ => Kind::Other,
        };
        if matches!(raw, Kind::SpecialClosed | Kind::SpecialOpen | Kind::Triangle | Kind::Other) {
            return Err(format!("section type {} (special or triangular) isn't written by the LT8 post yet (FEATURES TUB-32)", cam.section));
        }
        let (dmax, dmin, r) = (cam.dim_x, cam.dim_y, cam.corner_r);
        if !(dmax.is_finite() && dmin.is_finite() && r.is_finite()) || dmax <= 0.0 || dmin <= 0.0 {
            return Err("the tube's section has no size".into());
        }
        if dmax < dmin {
            return Err(format!("the tube's section sizes are the wrong way round ({} × {}); the first must be the larger (TL154)", num3(dmax), num3(dmin)));
        }
        // Degenerate shapes: a square rectangle, a fully rounded square, …
        let mut kind = raw;
        if dmax == dmin && kind == Kind::Rectangle {
            kind = Kind::Square;
        }
        if r == dmin / 2.0 && kind == Kind::Square {
            kind = Kind::Round;
        }
        if r == dmin / 2.0 && kind == Kind::Rectangle {
            kind = Kind::FlatOval;
        }
        if kind == Kind::SemiFlatOval && r == dmin / 2.0 {
            kind = Kind::FlatOval;
        }
        if dmax == dmin && matches!(kind, Kind::FlatOval | Kind::Elliptic) {
            kind = Kind::Round;
        }
        if raw != kind {
            return Err(format!("The declared {raw:?} section has the dimensions of {kind:?}. Correct the section before posting."));
        }
        Ok(Section { raw, kind, dmax, dmin, r })
    }

    /// Which flat faces (0 top, 90, 180, 270) a surface normal at turn `a`
    /// belongs to (TL84).
    fn faces_of(&self, a: f64) -> [bool; 4] {
        let mut f = [false; 4];
        match self.raw {
            Kind::SemiFlatOval => {
                if a == 0.0 || a == 360.0 {
                    f[0] = true;
                } else if (0.01..=179.99).contains(&a) {
                    f[1] = true;
                } else if a == 180.0 {
                    f[2] = true;
                } else if (180.01..=269.99).contains(&a) {
                    f[2] = true;
                    f[3] = true;
                } else if a == 270.0 {
                    f[3] = true;
                } else if a > 270.0 {
                    f[3] = true;
                    f[0] = true;
                }
            }
            Kind::FlatOval => {
                if a == 0.0 || a == 360.0 {
                    f[0] = true;
                } else if (0.01..=179.99).contains(&a) {
                    f[1] = true;
                } else if a == 180.0 {
                    f[2] = true;
                } else if (180.01..=359.99).contains(&a) {
                    f[3] = true;
                }
            }
            _ => {
                if a == 0.0 || a == 360.0 {
                    f[0] = true;
                } else if (0.01..=89.99).contains(&a) {
                    f[0] = true;
                    f[1] = true;
                } else if a == 90.0 {
                    f[1] = true;
                } else if (90.01..=179.99).contains(&a) {
                    f[1] = true;
                    f[2] = true;
                } else if a == 180.0 {
                    f[2] = true;
                } else if (180.01..=269.99).contains(&a) {
                    f[2] = true;
                    f[3] = true;
                } else if a == 270.0 {
                    f[3] = true;
                } else if a > 270.0 {
                    f[3] = true;
                    f[0] = true;
                }
            }
        }
        f
    }

    /// The steady rest's four jaw lines in (Y, Z): top, +Y side, bottom,
    /// −Y side (TL134).
    fn jaws(&self, w: f64) -> [[(f64, f64); 2]; 4] {
        let (h, v) = (self.dmax / 2.0, self.dmin / 2.0);
        [[(w / 2.0, v), (-w / 2.0, v)], [(h, w / 2.0), (h, -w / 2.0)], [(w / 2.0, -v), (-w / 2.0, -v)], [(-h, w / 2.0), (-h, -w / 2.0)]]
    }
}

// ---------------------------------------------------------------- envelope

/// The section's outline height per whole degree of turn, with the post's
/// tiny per-degree bias for breaking ties (TL124, TL208).
struct Envelope {
    /// Height with the tube turned by `i` degrees.
    z: Vec<f64>,
    /// Next outline peak going up (`[a]`) or down (`[a + 360]`) from `a`.
    next_peak: Vec<i64>,
}

impl Envelope {
    fn new(w: &[f64]) -> Result<Envelope, String> {
        let stored = support::heights(w)?;
        let z: Vec<f64> = (0..360).map(|i| stored[(i + 180) % 360]).collect();
        let next_peak = support::turns(&z, true, 0);
        Ok(Envelope { z, next_peak })
    }

    fn at(&self, a: f64) -> f64 {
        let i = modp(round_int(a), 360.0) as usize;
        self.z[i.min(359)]
    }

    /// The turn of the highest outline point between two turns.
    fn highest(&self, start: f64, end: f64) -> f64 {
        let d = end - start;
        let mut best = if self.at(start) > self.at(end) { start } else { end };
        let mut bz = self.at(best);
        if d == 0.0 {
            return best;
        }
        let dir: f64 = if d < 0.0 { -1.0 } else { 1.0 };
        let mut cur = round_int(start);
        let mut off = 360.0 * dir * (start / 360.0).floor().abs();
        let mut count = 0;
        while cur * dir < end * dir {
            count += 1;
            let a = modp(round_int(cur + dir), 360.0) as usize;
            let idx = if dir < 0.0 { a.min(359) + 360 } else { a.min(359) };
            let mut cand = self.next_peak[idx] as f64 + off;
            if cand * dir < (cur + dir) * dir {
                off += 360.0 * dir;
                cand += 360.0 * dir;
            }
            let z = self.z[(modp(round_int(cand), 360.0) as usize).min(359)];
            if z >= bz && cand * dir <= end * dir {
                best = cand;
                bz = z;
            }
            cur = cand;
            if count > 100_000 {
                break;
            }
        }
        best
    }
}

// ---------------------------------------------------------------- the part

/// A path point as the post sees it: the tool direction gives the turn (A)
/// and lean (B); Y and Z are in the turned section.
#[derive(Clone, Debug, Default)]
pub(crate) struct Pt {
    /// TL229. Input for the review only. Never drives the setup.
    pub(crate) wall: f64,
    pub(crate) front: Option<f64>,
    pub(crate) before_join: Option<Box<crate::lt8::trace::BeforeJoin>>,
    pub(crate) laser: u8,
    pub(crate) join: bool,
    pub(crate) p: [f64; 3],
    pub(crate) v: [f64; 3],
    pub(crate) n: [f64; 3],
    pub(crate) a: f64,
    b: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
    /// Angle between the tool and the surface normal.
    tilt: f64,
}

impl Pt {
    fn from_cam(c: &CamPoint) -> Pt {
        Pt { wall: c.wall, front: c.front, before_join: None, laser: c.laser, join: false, p: c.p, v: c.v, n: c.n, a: turn_of(c.v), b: lean_of(c.v), y: c.y2d, z: c.z2d, tilt: angle_between(c.v, c.n) }
    }

    /// Turn the 3D point into the section seen along `v`.
    fn project(&mut self, v: [f64; 3]) {
        self.a = turn_of(v);
        self.b = lean_of(v);
        let ar = rad(self.a);
        self.y = ar.cos() * self.p[1] - ar.sin() * self.p[2];
        self.z = ar.sin() * self.p[1] + ar.cos() * self.p[2];
    }

    /// The head centre for this point: the head stands `len` above it along
    /// the tool, leaning B along the bar (TL129).
    fn head_centre(&self, len: f64) -> (f64, f64) {
        let br = rad(self.b);
        (self.p[0] + len * br.sin(), self.z + len * br.cos())
    }
}

/// From the 2D section form to the part frame.
fn from_turned(x: f64, y: f64, z: f64, a: f64) -> [f64; 3] {
    let ar = rad(modp(a, 360.0));
    [x, ar.cos() * y + ar.sin() * z, -ar.sin() * y + ar.cos() * z]
}

#[derive(Clone, Debug)]
pub(crate) struct Face {
    pub(crate) source: usize,
    pub(crate) kind: u16,
    len: f64,
    xmin: f64,
    xmax: f64,
    start: Pt,
    pts: Vec<Pt>,
}

impl Face {
    fn end(&self) -> &Pt {
        self.pts.last().unwrap_or(&self.start)
    }
    pub(crate) fn all(&self) -> impl Iterator<Item = &Pt> {
        std::iter::once(&self.start).chain(self.pts.iter())
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Trim {
    None,
    Left,
    Right,
    Middle,
}

#[derive(Clone, Debug)]
struct Cut {
    kind: u16,
    faces: Vec<Face>,
    /// X range as the CAD gives it (widened over the pieces of a trim).
    xmin: f64,
    xmax: f64,
    delta_x: f64,
    /// Y/Z range of the path in the part frame.
    ymin: f64,
    ymax: f64,
    zmin: f64,
    zmax: f64,
    flat: [bool; 4],
    /// Distinct flat-face normal turns the cut touches.
    flat_turns: Vec<f64>,
    sr_max: f64,
    a_span: f64,
    trim: Trim,
    trim_count: i64,
    trim_id: i64,
    first_cut: usize,
    first_cut_no_scrap: usize,
    last_cut: usize,
    half_bevel_face: usize,
    length: f64,
    /// Over-travel the CAD drew itself (TL151).
    drawn_exit: f64,
    /// Capacitive-sensor sampling points before the cut.
    sampling: Vec<Pt>,
    /// Head-centre X range, worked out once (the sampled points included).
    head_x: Option<(f64, f64)>,
    options: Vec<(u32, String)>,
}

impl Cut {
    fn opt(&self, id: u32) -> f64 {
        self.options.iter().find(|(k, _)| *k == id).and_then(|(_, v)| v.trim().parse::<f64>().ok()).unwrap_or(0.0)
    }
    fn has_opt(&self, id: u32) -> bool {
        self.options.iter().any(|(k, _)| *k == id)
    }
    fn opt_on(&self, id: u32) -> bool {
        option_on(self.options.iter().find(|(k, _)| *k == id).map(|(_, v)| v.as_str()))
    }
    fn start(&self) -> &Pt {
        &self.faces[0].start
    }
    fn end(&self) -> &Pt {
        self.faces.last().map(|f| f.end()).unwrap_or(&self.faces[0].start)
    }
    fn marked(&self) -> bool {
        matches!(self.kind, geo::MARK | 10 | 11)
    }
    fn crop(&self, set: &Settings) -> bool {
        set.geo_opt_enabled(23) && self.opt_on(23)
    }
    fn trims_pipe(&self) -> bool {
        (self.trim != Trim::None && self.trim_count == 0) || self.kind == geo::TRIM
    }
    fn zero_trim(&self) -> bool {
        (self.kind == geo::TRIM || self.trim != Trim::None) && self.delta_x.abs() <= 0.05 && self.xmin.abs() <= 0.05
    }

    /// The cut frees a slug or an end (TL134).
    fn detaches(&self) -> bool {
        !matches!(self.kind, geo::OPEN | geo::MARK | 6 | 10 | 11) || self.trims_pipe()
    }
    fn points(&self) -> impl Iterator<Item = &Pt> {
        self.faces.iter().flat_map(|f| f.all())
    }
    /// Lowest and highest head-centre X over the path and the sampling
    /// points, never inside the cut's own X range (TL85).
    fn head_range(&self, len: f64) -> (f64, f64) {
        let (lo, hi) = self.head_x.unwrap_or_else(|| self.head_x_now(len));
        (lo.min(self.xmin), hi.max(self.xmax))
    }
    fn head_x_now(&self, len: f64) -> (f64, f64) {
        let mut lo = 1e6f64;
        let mut hi = -1e6f64;
        for p in self.points().chain(self.sampling.iter()) {
            let x = p.head_centre(len).0;
            lo = lo.min(x);
            hi = hi.max(x);
        }
        (lo, hi)
    }
    /// The cut's box, grown by `by` on every side.
    fn bbox(&self, by: f64) -> Box3 {
        Box3 { x: (self.xmin - by, self.xmax + by), y: (self.ymin - by, self.ymax + by), z: (self.zmin - by, self.zmax + by) }
    }
}

/// A box with the post's 3-decimal containment test.
#[derive(Clone, Copy)]
struct Box3 {
    x: (f64, f64),
    y: (f64, f64),
    z: (f64, f64),
}

fn within(v: f64, r: (f64, f64)) -> bool {
    let v = round_to(v, 3);
    v <= round_to(r.1, 3) && v >= round_to(r.0, 3)
}

impl Box3 {
    fn holds(&self, p: [f64; 3]) -> bool {
        within(p[0], self.x) && within(p[1], self.y) && within(p[2], self.z)
    }
    fn mid_x(&self) -> f64 {
        (self.x.1 + self.x.0) / 2.0
    }
}

struct Part {
    cuts: Vec<Cut>,
    /// Rapid kind before each cut (10 head down), after the post's checks.
    travel: Vec<jump::Decision>,
    /// Where the approach to each cut starts.
    rapid_from: Vec<Pt>,
    x_min_iso: f64,
    x_max_iso: f64,
    head_trim_prog: bool,
    special_part: bool,
    cut_kerf_forced_off: bool,
}

impl Part {
    // TL129, TL155. The tilt allowance affects the travel checks only.
    // Keep it out of the centre range printed for each contour.
    fn check_travel(&self, cam: &TubeCam, set: &Settings, m: &Machine, target: &mut Target) -> Result<(), String> {
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        let offset = if target.tilt {
            m.num("hardware", "dLaserHeadJointOffset", 250.0)
        } else {
            set.head_len - target.nozzle
        };
        let max_tilt = m.num("Parameters", "dAng_B3_max", 45.0);
        for (i, (c, geo)) in self.cuts.iter().zip(&cam.contours).enumerate() {
            let tilted = geo.xz_max.abs().max(geo.xz_min.abs()) > set.tilt_tol;
            for point in c.points().chain(&c.sampling) {
                // TU40. Do not flatten an undeclared tilted point even
                // when the CAM header says the part is two-dimensional.
                // TU226. Rapid cutting has already checked the original
                // directions. Generated lean is independent of the bevel.
                let declared = tilted && cam.xz_min.abs().max(cam.xz_max.abs()) > set.tilt_tol;
                if round_to(point.b.abs(), 1) > max_tilt || (point.b.abs() > set.tilt_tol && (!target.cuts_3d || (!declared && !target.rapid.adjusted(i)))) {
                    return Err(format!("Cut {} has a tool direction outside the declared tilt or machine range. Check the 3D CAM export.",i+1));
                }
                let z = point.head_centre(set.head_len).1 - offset;
                let margin = if tilted { 8.0 * rad(point.b).cos() } else { 0.0 };
                low = low.min(z - margin);
                high = high.max(z + margin);
            }
        }
        let min = m.num("hardware", "dMKSminZ", -80.0);
        let max = m.num("hardware", "dMKSmaxZ", 200.0);
        if low <= min {
            target.notices.push(format!("Minimum head Z {} mm reaches the lower travel limit of {} mm.", num3(low), num3(min)));
        }
        if high >= max {
            target.notices.push(format!("Maximum head Z {} mm reaches the upper travel limit of {} mm.", num3(high), num3(max)));
        }
        Ok(())
    }

    fn load(cam: &TubeCam, set: &Settings, sec: &Section) -> Result<Part, String> {
        if cam.contours.is_empty() {
            return Err("the part has no cuts".into());
        }
        let mut cuts = Vec::with_capacity(cam.contours.len());
        let mut trim_seen = [false; 2];
        let mut trim_groups: Vec<(i64, i64)> = Vec::new();
        let mut trim_index: Vec<(i64, usize)> = Vec::new();
        for (ci, c) in cam.contours.iter().enumerate() {
            let mut cut = load_cut(c, sec).map_err(|e| format!("cut {}: {e}", ci + 1))?;
            cut.sampling = sampling_points(cam.rapids.get(ci).map(|r| r.sampling.as_slice()).unwrap_or(&[]), cut.start());
            // End trims and trims in pieces: the last piece carries the
            // whole trim's extent and faces.
            match cut.trim {
                Trim::Left => trim_seen[0] = true,
                Trim::Right => trim_seen[1] = true,
                _ => {}
            }
            if cut.trim != Trim::None && cut.trim_id > 0 {
                let total = match trim_groups.iter().find(|(id, _)| *id == cut.trim_id) {
                    Some(&(_, n)) => n,
                    None => {
                        trim_groups.push((cut.trim_id, cut.trim_count));
                        cut.trim_count
                    }
                };
                trim_index.push((cut.trim_id, ci));
                if cut.trim_count == 0 {
                    let mut taken = 0;
                    let mut far = cut.xmax;
                    for &(id, other) in trim_index.iter().rev() {
                        if id != cut.trim_id {
                            continue;
                        }
                        if other != ci {
                            let o: &Cut = &cuts[other];
                            cut.xmin = cut.xmin.min(o.xmin);
                            if cut.kind != geo::TRIM {
                                cut.xmax = cut.xmax.max(o.xmax);
                            }
                            far = far.max(o.xmax);
                            cut.ymin = cut.ymin.min(o.ymin);
                            cut.ymax = cut.ymax.max(o.ymax);
                            cut.zmin = cut.zmin.min(o.zmin);
                            cut.zmax = cut.zmax.max(o.zmax);
                            for k in 0..4 {
                                cut.flat[k] |= o.flat[k];
                            }
                            if cut.kind != geo::TRIM {
                                cut.delta_x = far - cut.xmin;
                            }
                        }
                        taken += 1;
                        if taken - 1 == total {
                            break;
                        }
                    }
                }
            }
            cuts.push(cut);
        }
        // An end trim the CAD didn't name: the first one at the part's front
        // is the right (head) trim, the one at X = 0 the left (TL90).
        if !trim_seen[0] || !trim_seen[1] {
            for c in cuts.iter_mut().filter(|c| c.kind == geo::TRIM) {
                if c.trim != Trim::None {
                    continue;
                }
                if !trim_seen[1] && cam.end_right != 3 && (c.xmax - cam.x_max_iso).abs() < 0.1 {
                    trim_seen[1] = true;
                    c.trim = Trim::Right;
                }
                if !trim_seen[0] && cam.end_left != 3 && (c.xmin - cam.x_min_iso).abs() < 0.1 {
                    trim_seen[0] = true;
                    c.trim = Trim::Left;
                }
            }
        }
        // The approach into each cut: from the end of the cut before, to
        // the start of this one; a head-down move between faces turned
        // 180°, or across a sideways jump of more than 5 mm on a flat-sided
        // tube, lifts the head instead (TL146, TL147).
        let n = cuts.len();
        let mut travel = Vec::with_capacity(n);
        for i in 0..n {
            let requested = cam.rapids.get(i).map(|r| r.kind).unwrap_or(20);
            let previous = i.checked_sub(1).map(|k| cuts[k].end());
            travel.push(jump::Decision::determine(requested, sec.kind, previous, cuts[i].start()));
        }
        let opt_on = |id: u32| option_on(cam.option(id));
        let mut part = Part {
            rapid_from: Vec::new(),
            travel,
            x_min_iso: cam.x_min_iso,
            x_max_iso: cam.x_max_iso,
            head_trim_prog: opt_on(11),
            special_part: cam.part_kind == 100 || cam.part_kind == 101,
            cut_kerf_forced_off: opt_on(33) || (opt_on(27) && set.part_opt_enabled(27)),
            cuts,
        };
        // Cuts with sampling points fix their head range before the
        // over-travel is added (the post checks the samples first).
        for c in part.cuts.iter_mut().filter(|c| !c.sampling.is_empty()) {
            c.head_x = Some(c.head_x_now(set.head_len));
        }
        // An out-of-section lead-in starts from a height-sampling stop, and
        // a stop belongs in front of one, within the cut's head range
        // (TL154).
        for (i, c) in part.cuts.iter().enumerate() {
            let outside = c.faces[0].kind == face::LEAD_OUTSIDE;
            let Some(last) = c.sampling.last() else {
                if outside {
                    return Err(format!("cut {} starts with a lead-in outside the section but has no head height sampling point before it (TL154)", i + 1));
                }
                continue;
            };
            let (lo, hi) = c.head_range(set.head_len);
            if let Some(p) = c.sampling.iter().find(|p| p.p[0] > hi + 1.0 || p.p[0] < lo - 1.0) {
                return Err(format!("cut {}: the head height sampling point at X {} is outside the cut's range ({} to {}) (TL154)", i + 1, num(p.p[0], 2), num(lo, 2), num(hi, 2)));
            }
            if !outside {
                return Err(format!("cut {} has a head height sampling point but no lead-in from outside the section after it (TL154)", i + 1));
            }
            if angle_between(last.v, c.start().v) > 91.0 {
                return Err(format!("cut {}: the head height sampling point is turned more than 91° from the cut's start (TL154)", i + 1));
            }
        }
        Ok(part)
    }

    /// Closed cuts re-cut the start of their own path at the end so the
    /// slug falls free; the next approach starts where that over-travel
    /// ends (TL151, TL146).
    fn add_over_travel(&mut self, set: &Settings) {
        let n = self.cuts.len();
        let mut from: Vec<Option<Pt>> = vec![None; n + 1];
        for i in (0..n).rev() {
            let c = &mut self.cuts[i];
            if c.marked() {
                continue;
            }
            let len = set.over_travel.min(c.length * 0.2);
            if stretch_exit(c, len) {
                from[i + 1] = Some(c.end().clone());
            }
        }
        self.rapid_from = (0..n)
            .map(|i| {
                if i == 0 {
                    self.cuts[0].start().clone()
                } else {
                    from[i].clone().unwrap_or_else(|| self.cuts[i - 1].end().clone())
                }
            })
            .collect();
    }

    /// A cut at the head end of the bar that trims it (TL136).
    fn is_front_trim(&self, i: usize) -> bool {
        let c = &self.cuts[i];
        ((c.kind == geo::TRIM && i == 0) || c.trim == Trim::Right) && ((!self.head_trim_prog && !self.special_part) || c.delta_x > 0.1)
    }

    fn bounds(&self, cam: &TubeCam, set: &Settings, x1: &[f64], tail_difference:f64) -> Bounds {
        let mut b = Bounds { spindle_shift: 0.0, tilt_bound: 0.0, scrap_min_geometry: 1e6, scrap_min_shift: 1e6 };
        let mut forced_min = 1e6f64;
        let mut trailing = -1e6f64;
        for ((cut, geo), &distance) in self.cuts.iter().zip(&cam.contours).zip(x1) {
            let tilted = geo.xz_min.abs().max(geo.xz_max.abs()) > set.tilt_tol;
            let low = if tilted {
                cut.points().chain(&cut.sampling).map(|p| {
                    p.head_centre(set.head_len).0 - (8.0 * rad(p.b).sin()).abs()
                }).fold(cut.xmin, f64::min)
            } else {
                cut.head_range(set.head_len).0
            };
            let shifted = low - (distance + set.rest_offset) + set.rest_dist;
            // TL138. Convert through the rest frame even for the
            // geometry-only bound. The order matters at decimal ties.
            let geometry = (low - set.rest_dist) + set.rest_dist;
            b.spindle_shift = b.spindle_shift.max(-shifted);
            b.tilt_bound = b.tilt_bound.max(-geometry);
            if !cut.zero_trim() {
                b.scrap_min_geometry = b.scrap_min_geometry.min(geometry);
                b.scrap_min_shift = b.scrap_min_shift.min(shifted);
            }
            // TL139, TL268. Take a snapshot at a tilt or unload. Do not add the
            // tail difference again at the next one.
            trailing=trailing.max(-geometry).max(-shifted);
            if tilted || cut.crop(set) {
                b.tilt_bound=b.tilt_bound.max(trailing+tail_difference);
                forced_min=forced_min.min(b.scrap_min_geometry.min(b.scrap_min_shift)-tail_difference);
            }
        }
        b.scrap_min_geometry=b.scrap_min_geometry.min(forced_min);
        for n in [&mut b.spindle_shift, &mut b.tilt_bound, &mut b.scrap_min_geometry, &mut b.scrap_min_shift] {
            *n = round_to(*n, 3);
        }
        b
    }

    /// TL128. Protect each new lower X boundary. A square separation at
    /// zero can lower the boundary without reducing the usable shift.
    fn scrap(&self, set: &Settings, x1: &[f64], decimals: i32) -> String {
        let mut table = String::from("AppId;MinX;MaxX;MinShfX;\r\n");
        let mut previous = 20000.0;
        let mut shift = None::<f64>;
        for (i, (cut, distance)) in self.cuts.iter().zip(x1).enumerate() {
            let rest = distance + set.rest_offset;
            let low = cut.head_range(set.head_len).0;
            let bound = round_to(low - (rest - set.rest_dist).max(0.0), decimals);
            if !cut.zero_trim() {
                let candidate = low - rest.max(set.rest_dist) + set.rest_dist;
                shift = Some(shift.unwrap_or(100000.0).min(candidate));
            }
            if bound < previous {
                let last = shift.map(|v| format!("{};", num3(v))).unwrap_or_else(|| "20000".into());
                table.push_str(&format!("{};{};{};{last}\r\n", i + 1, num(bound, decimals), num(previous, decimals)));
                previous = bound;
            }
        }
        table
    }

    /// The steady-rest shift a cut's own slug asks for (TL134, TL135).
    fn slug_shift(&self, i: usize, set: &Settings, sec: &Section) -> f64 {
        let c = &self.cuts[i];
        let calc = {
            let bx = c.bbox(1.0);
            let len = (c.head_range(set.head_len).1 - c.xmin).abs();
            let cross = if set.geo_opt_enabled(45) { round_int(c.opt(45)) as i64 } else { 1 };
            match cross {
                2 => 0.0,
                3 => len.max(1.0),
                _ if !c.detaches() => 0.0,
                _ => match sec.kind {
                    Kind::Round | Kind::SpecialClosed | Kind::Elliptic | Kind::SpecialOpen => len,
                    Kind::Square | Kind::Rectangle | Kind::FlatBar | Kind::Angle | Kind::Channel | Kind::CSection | Kind::HBeam | Kind::AngleInv => {
                        if slug_hits_rest(&bx, set, sec) || c.flat_turns.len() > 1 {
                            len.max(1.0)
                        } else {
                            0.0
                        }
                    }
                    Kind::FlatOval | Kind::SemiFlatOval => {
                        if c.flat[1] || c.flat[3] {
                            len
                        } else if slug_hits_rest(&bx, set, sec) || c.flat_turns.len() > 1 {
                            len.max(1.0)
                        } else {
                            0.0
                        }
                    }
                    _ => 0.0,
                },
            }
        };
        // A shift the CAD chose (options 16/17) wins when it is larger, or
        // when it was asked for and the operator isn't asked (TL135).
        let asked = set.geo_opt_enabled(16) && c.opt_on(16);
        let chosen = if asked && c.opt(17) >= 0.0 { c.opt(17) } else { 0.0 };
        if chosen >= calc || asked {
            chosen
        } else {
            calc
        }
    }

    /// Where the tube can be scanned and measured for each cut, on tube
    /// that is still whole: (precision, precision-nest, scan, scan-nest)
    /// (TL149, TL150).
    fn measuring_positions(&self, set: &Settings, sec: &Section, env: &Envelope) -> Vec<[f64; 4]> {
        let whole = (self.x_min_iso, self.x_max_iso);
        let mut scan = Spans::new(whole);
        let mut scan_nest = Spans::new(whole);
        let mut prec = Spans::new(whole);
        let mut prec_nest = Spans::new(whole);
        let points = precision_points(sec, env, set);
        let covers = |bx: &Box3| points.as_ref().map(|pts| pts.iter().any(|&(y, z)| bx.holds([bx.mid_x(), y, z])));
        for i in 0..self.cuts.len() {
            if !self.is_front_trim(i) {
                continue;
            }
            let bx = self.cuts[i].bbox(set.box_margin);
            scan_nest.remove(bx.x.0, 1e6);
            match covers(&bx) {
                Some(true) => prec_nest.remove(bx.x.0, bx.x.1),
                Some(false) => {}
                None => prec_nest.remove(bx.x.0, 1e6),
            }
        }
        let mut out = Vec::with_capacity(self.cuts.len());
        for c in &self.cuts {
            let bx = c.bbox(set.box_margin);
            let mid = bx.mid_x();
            let pick = |s: &Spans, p: &Spans| -> (f64, f64) {
                if s.holds(mid) {
                    (mid, mid)
                } else {
                    let sp = s.nearest(mid);
                    let pp = if sec.kind == Kind::Round || points.is_none() {
                        sp
                    } else if !p.holds(mid) {
                        p.nearest(mid)
                    } else {
                        mid
                    };
                    (sp, pp)
                }
            };
            let (s, p) = pick(&scan, &prec);
            let (sn, pn) = {
                // The nest variant only falls back to the scan position on
                // round tube.
                if scan_nest.holds(mid) {
                    (mid, mid)
                } else {
                    let sp = scan_nest.nearest(mid);
                    let pp = if sec.kind == Kind::Round {
                        sp
                    } else if !prec_nest.holds(mid) {
                        prec_nest.nearest(mid)
                    } else {
                        mid
                    };
                    (sp, pp)
                }
            };
            out.push([p, pn, s, sn]);
            scan.remove(bx.x.0, bx.x.1);
            scan_nest.remove(bx.x.0, bx.x.1);
            if c.detaches() {
                if c.trim != Trim::None {
                    scan.remove(bx.x.0, 1e6);
                    scan_nest.remove(bx.x.0, 1e6);
                    prec.remove(bx.x.1, 1e6);
                    prec_nest.remove(bx.x.1, 1e6);
                }
                match covers(&bx) {
                    Some(true) => {
                        prec.remove(bx.x.0, bx.x.1);
                        prec_nest.remove(bx.x.0, bx.x.1);
                    }
                    Some(false) => {}
                    None => {
                        prec_nest.remove(bx.x.0, bx.x.1);
                        prec.remove(bx.x.0, bx.x.1);
                    }
                }
            }
        }
        out
    }

}

/// The slug's box takes a whole jaw of the steady rest, or spans a flat
/// side, so the rest can't hold the tube there (TL134).
fn slug_hits_rest(bx: &Box3, set: &Settings, sec: &Section) -> bool {
    let mid = bx.mid_x();
    let jaw = sec.jaws(set.jaw_width).iter().any(|l| l.iter().all(|&(y, z)| bx.holds([mid, y, z])));
    jaw || bx.y.1 - bx.y.0 >= sec.dmax - 2.0 * sec.r || bx.z.1 - bx.z.0 >= sec.dmin - 2.0 * sec.r
}

/// Head and shoulder clearance from the steady rest at one path point
/// (TL131–TL133).
fn head_clearance(p: &Pt, set: &Settings) -> f64 {
    let mut reach = 0.0f64;
    for &(x, z) in &set.head_nodes {
        let r = (x * x + z * z).sqrt();
        let th = if z == 0.0 { x.signum() * 90.0 + p.b } else { deg((x / z).atan()) + p.b };
        let mut v = x;
        if th > 0.0 {
            v = v.max(r * rad(th).sin());
        }
        reach = reach.max(v);
    }
    if !set.shoulder_nodes.is_empty() {
        let (_, cz) = p.head_centre(set.head_len);
        let drop = (8.0 * rad(p.b).cos()).abs();
        for &(sx, sz) in &set.shoulder_nodes {
            for &(rx, rz) in &set.rest_nodes {
                if sz + cz - drop < rz && sx > rx {
                    reach = reach.max(sx);
                }
            }
        }
    }
    (set.rest_dist - set.rest_offset).max(reach)
}

/// How far the molten jet reaches along the bar on open profiles, when the
/// machine names a depth for it (TL131).
fn jet_reach(p: &Pt, set: &Settings, sec: &Section) -> f64 {
    let open = matches!(sec.kind, Kind::FlatBar | Kind::Angle | Kind::Channel | Kind::CSection | Kind::HBeam | Kind::SpecialOpen | Kind::AngleInv | Kind::CInv);
    if set.weld_reach > 0.0 && p.b > 0.0 && open {
        (set.weld_reach + p.z) * rad(p.b).tan()
    } else {
        0.0
    }
}

/// Precision-measuring points of the section in (Y, Z) (TL150); None when
/// the section has none.
fn precision_points(sec: &Section, env: &Envelope, set: &Settings) -> Option<Vec<(f64, f64)>> {
    let pt = |y: f64, z: f64, a: f64| -> (f64, f64) {
        let p = from_turned(0.0, y, z, a);
        (p[1], p[2])
    };
    let (dmax, dmin, r, e) = (sec.dmax, sec.dmin, sec.r, set.meas_edge);
    let v: Vec<(f64, f64)> = match sec.kind {
        Kind::Round => vec![pt(0.0, env.at(0.0), 0.0), pt(0.0, env.at(120.0), 120.0), pt(0.0, env.at(240.0), 240.0)],
        Kind::Square | Kind::Rectangle | Kind::FlatBar | Kind::Angle | Kind::Channel | Kind::CSection | Kind::AngleInv => {
            let y0 = -(dmax / 2.0 - r - e).max(0.5);
            let y1 = -y0;
            let y2 = -(dmin / 2.0 - r - e).max(0.5);
            let y3 = -y2;
            vec![
                pt(y0, env.at(0.0), 0.0),
                pt(y1, env.at(0.0), 0.0),
                pt(y2, env.at(90.0), 90.0),
                pt(y3, env.at(90.0), 90.0),
                pt(-y1, env.at(180.0), 180.0),
                pt(-y0, env.at(180.0), 180.0),
                pt(-y3, env.at(270.0), 270.0),
                pt(-y2, env.at(270.0), 270.0),
            ]
        }
        Kind::FlatOval => {
            let y0 = -((dmax - dmin) / 2.0 - e).max(0.5);
            let y1 = -y0;
            vec![pt(y0, env.at(0.0), 0.0), pt(y1, env.at(0.0), 0.0), pt(0.0, env.at(90.0), 90.0), pt(-y1, env.at(180.0), 180.0), pt(-y0, env.at(180.0), 180.0), pt(0.0, env.at(270.0), 270.0)]
        }
        Kind::SemiFlatOval => {
            let k = (dmax - dmin / 2.0 - r).abs();
            let y0 = -(dmax / 2.0 - r - e).max(dmax / 2.0 - r - k / 2.0 + 0.5);
            let y1 = ((dmax - dmin) / 2.0 - e).max((dmax - dmin) / 2.0 - k / 2.0 + 0.5);
            let y5 = -(dmin / 2.0 - r - e).max(0.5);
            vec![
                pt(y0, env.at(0.0), 0.0),
                pt(y1, env.at(0.0), 0.0),
                pt(0.0, env.at(90.0), 90.0),
                pt(-y1, env.at(180.0), 180.0),
                pt(-y0, env.at(180.0), 180.0),
                pt(y5, env.at(270.0), 270.0),
                pt(-y5, env.at(270.0), 270.0),
            ]
        }
        Kind::Elliptic => {
            let half = dmin / 2.0;
            let ang = (1.0 - set.ellipse_dz / half).clamp(-1.0, 1.0).acos();
            let (y1, z1) = (half * ang.sin(), half - set.ellipse_dz);
            vec![
                pt(0.0, env.at(0.0), 0.0),
                pt(y1, z1, 0.0),
                pt(0.0, env.at(90.0), 90.0),
                pt(-y1, z1, 180.0),
                pt(0.0, env.at(180.0), 180.0),
                pt(y1, z1, 180.0),
                pt(0.0, env.at(270.0), 270.0),
                pt(-y1, z1, 0.0),
            ]
        }
        _ => return None,
    };
    Some(v)
}

/// The head's height-sampling stop before a cut: the CAD's point, and when
/// the head points there more than 1° off the cut's start direction, the
/// same spot again with the head already turned for the cut. The approach
/// ends at the first (TL146).
fn sampling_points(from_cad: &[CamPoint], start: &Pt) -> Vec<Pt> {
    let Some(first) = from_cad.first() else { return Vec::new() };
    let p = Pt::from_cam(first);
    let mut out = vec![p.clone()];
    if angle_between(p.v, start.v) > 1.0 {
        let mut q = p;
        let mut at = start.clone();
        let v = start.v;
        at.project(v);
        q.v = v;
        q.a = at.a;
        q.b = at.b;
        q.y = at.y;
        q.z = at.z;
        q.tilt = start.tilt;
        out.push(q);
    }
    out
}

/// Read one contour the way the post tidies it (TL146): angles from the
/// tool vector, joins between path pieces closed, out-of-section lead-ins
/// and exits turned like the cut they lead into.
fn load_cut(c: &CamContour, sec: &Section) -> Result<Cut, String> {
    if c.faces.is_empty() {
        return Err("no path".into());
    }
    let mut faces: Vec<Face> = Vec::with_capacity(c.faces.len());
    let (mut ymin, mut ymax, mut zmin, mut zmax) = (1e5f64, -1e5f64, 1e5f64, -1e5f64);
    let mut flat = [false; 4];
    let mut flat_turns: Vec<f64> = Vec::new();
    let mut sr_max = 0.0f64;
    let mut first_cut: Option<usize> = None;
    let mut first_no_scrap: Option<usize> = None;
    let mut last_cut: Option<usize> = None;
    let mut half_face = 0usize;
    for (i, cf) in c.faces.iter().enumerate() {
        let start = Pt::from_cam(&cf.start);
        let pts: Vec<Pt> = cf.points.iter().map(Pt::from_cam).collect();
        if pts.is_empty() {
            return Err(format!("path piece {} has no points", i + 1));
        }
        let mut fflat = [false; 4];
        for p in std::iter::once(&start).chain(pts.iter()) {
            let fl = sec.faces_of(turn_of(p.n));
            for k in 0..4 {
                fflat[k] |= fl[k];
            }
            ymin = ymin.min(p.p[1]);
            ymax = ymax.max(p.p[1]);
            zmin = zmin.min(p.p[2]);
            zmax = zmax.max(p.p[2]);
        }
        let lead = (1..10).contains(&cf.kind);
        let exit = (20..30).contains(&cf.kind);
        if first_no_scrap.is_none() && !lead && cf.kind != face::SCRAP_SPLIT {
            first_no_scrap = Some(i);
        }
        if cf.kind == 12 {
            half_face = i;
        }
        let f = Face { source: i, kind: cf.kind, len: cf.len, xmin: cf.xmin, xmax: cf.xmax, start, pts };
        // Close the gap to the piece before: a near miss moves its last
        // point here, a real gap adds this start to it.
        if let Some(prev) = faces.last_mut() {
            let pe = prev.end().clone();
            let d = dist(f.start.p, pe.p);
            let a = angle_between(f.start.v, pe.v);
            if d > 1e-4 || a > 0.001 {
                if d < 0.1 && a < 5.0 {
                    if let Some(last) = prev.pts.last_mut() {
                        // TU318. The corrected path retains its input
                        // contact for review, including its own tangent.
                        let before = crate::lt8::trace::BeforeJoin {
                            position_mm: pe.p, tool: pe.v, normal: pe.n, gap_mm: d, tool_gap_deg: a,
                        };
                        *last = Pt { laser: pe.laser, front: pe.front, wall: pe.wall,
                            before_join: Some(Box::new(before)), ..f.start.clone() };
                    }
                } else if !(lead && prev.kind == face::JOINT) {
                    prev.pts.push(Pt { laser: pe.laser, join: true, ..f.start.clone() });
                }
            }
        }
        // TL188. Retrace the restart lead from the end of the tab.
        if !lead && !exit && faces.last().is_some_and(|p| matches!(p.kind, 5..=7)) {
            let joint = faces.iter().rposition(|p| p.kind == face::JOINT)
                .ok_or("a restart lead has no preceding micro-joint")?;
            let (before, leads) = faces.split_at_mut(joint + 1);
            for lead in leads.iter().rev() {
                for q in lead.pts.iter().rev().chain(std::iter::once(&lead.start)) {
                    before[joint].pts.push(Pt { laser: 2, join: true, ..q.clone() });
                }
            }
        }
        if cf.kind != face::LEAD_OUTSIDE && cf.kind != face::EXIT_OUTSIDE {
            sr_max = if i == 0 { cf.cone_sr_max } else { sr_max.max(cf.cone_sr_max) };
        } else if i == 0 {
            sr_max = 0.0;
        }
        for k in 0..4 {
            flat[k] |= fflat[k];
        }
        if cf.flat {
            let t = round_to(turn_of(f.start.n), 2);
            if !flat_turns.contains(&t) {
                flat_turns.push(t);
            }
        }
        if first_cut.is_none() && !lead {
            first_cut = Some(i);
        }
        if !exit {
            last_cut = Some(last_cut.map_or(i, |l: usize| l.max(i)));
        }
        faces.push(f);
    }
    let n = faces.len();
    if half_face > 0 {
        half_face = if half_face + 1 > n - 1 { 0 } else { half_face + 1 };
    }
    let mut xmin = c.xmin;
    let mut xmax = c.xmax;
    // Out-of-section lead-ins and exits take the tool direction of the cut
    // they join (TL146).
    if faces[0].kind == face::LEAD_OUTSIDE {
        let at = (1..n).find(|&i| faces[i].kind != face::LEAD_OUTSIDE && faces[i - 1].kind == face::LEAD_OUTSIDE).ok_or("the cut is all lead-in")?;
        let r = faces[at].start.clone();
        for f in faces.iter_mut().take_while(|f| f.kind == face::LEAD_OUTSIDE) {
            for p in std::iter::once(&mut f.start).chain(f.pts.iter_mut()) {
                p.v = r.v;
                p.project(r.v);
                p.tilt = r.tilt;
            }
            xmin = xmin.min(f.xmin);
            xmax = xmax.max(f.xmax);
        }
    }
    if faces[n - 1].kind == face::EXIT_OUTSIDE {
        let at = (0..n - 1).rev().find(|&i| faces[i].kind != face::EXIT_OUTSIDE && faces[i + 1].kind == face::EXIT_OUTSIDE).ok_or("the cut is all exit")?;
        let r = faces[at].end().clone();
        for f in faces.iter_mut().rev().take_while(|f| f.kind == face::EXIT_OUTSIDE) {
            for p in std::iter::once(&mut f.start).chain(f.pts.iter_mut()) {
                p.v = r.v;
                p.project(r.v);
                p.tilt = r.tilt;
            }
            xmin = xmin.min(f.xmin);
            xmax = xmax.max(f.xmax);
        }
    }
    // Turn span, following the path through 0/360 (TL86).
    let mut wrap = 0.0f64;
    let mut prev = faces[0].start.a;
    let (mut amin, mut amax) = (prev, prev);
    for p in faces.iter().flat_map(|f| f.all()) {
        if p.a + wrap - prev > 180.0 {
            wrap -= 360.0;
        }
        if p.a + wrap - prev < -180.0 {
            wrap += 360.0;
        }
        prev = p.a + wrap;
        amax = amax.max(prev);
        amin = amin.min(prev);
    }
    let trim = match c.trim_kind {
        1 => Trim::Left,
        2 => Trim::Right,
        3 => Trim::Middle,
        _ => Trim::None,
    };
    let drawn_exit = faces.iter().filter(|f| f.kind == face::EXIT_ALONG).map(|f| f.len).sum();
    Ok(Cut {
        kind: c.kind,
        xmin,
        xmax,
        delta_x: xmax - xmin,
        ymin,
        ymax,
        zmin,
        zmax,
        flat,
        flat_turns,
        sr_max,
        a_span: (amax - amin).abs(),
        trim,
        trim_count: c.trims_missing,
        trim_id: c.trim_id,
        first_cut: first_cut.unwrap_or(usize::MAX),
        first_cut_no_scrap: first_no_scrap.unwrap_or(0),
        last_cut: last_cut.unwrap_or(0),
        half_bevel_face: half_face,
        length: c.len,
        drawn_exit,
        sampling: Vec::new(),
        head_x: None,
        options: c.options.clone(),
        faces,
    })
}

/// Re-cut the start of a closed path for `len` mm as an over-travel; false
/// when the path is open (TL151).
fn stretch_exit(c: &mut Cut, mut len: f64) -> bool {
    if len <= 0.0 || !len.is_finite() || c.faces.is_empty() {
        return false;
    }
    let last = c.faces.len() - 1;
    let from = c.first_cut_no_scrap.max(c.half_bevel_face).min(last);
    if c.faces[last].kind == face::EXIT_ALONG {
        let lc = c.last_cut.min(last);
        if dist(c.faces[c.first_cut_no_scrap.min(last)].start.p, c.faces[lc].end().p) > 0.01 {
            return false;
        }
        let drawn: f64 = c.faces[lc + 1..].iter().map(|f| f.len).sum();
        if !(drawn < len) {
            return false;
        }
        c.faces.truncate(lc + 1);
    } else if dist(c.faces[from].start.p, c.faces[last].end().p) > 0.01 {
        return false;
    }
    // Over the path as it was, not the copies pushed below: the travel is
    // under the path's length, so only a damaged file reaches its end.
    let end = c.faces.len();
    let mut i = from;
    while i < end && c.faces[i].kind != face::JOINT {
        let src = c.faces[i].clone();
        let mut f = src.clone();
        f.kind = face::EXIT_ALONG;
        f.start.laser = 0;
        for p in &mut f.pts {
            p.laser = 0;
        }
        for j in 0..src.pts.len() {
            let prev = if j == 0 { &src.start } else { &src.pts[j - 1] };
            let d = dist(prev.p, src.pts[j].p);
            if d < len {
                len -= d;
                continue;
            }
            let t = 1.0 - len / d;
            f.pts.truncate(j + 1);
            let q = &mut f.pts[j];
            for k in 0..3 {
                q.p[k] -= (src.pts[j].p[k] - prev.p[k]) * t;
                q.v[k] -= (src.pts[j].v[k] - prev.v[k]) * t;
            }
            let v = q.v;
            q.project(v);
            len = 0.0;
            break;
        }
        c.faces.push(f);
        if len == 0.0 {
            break;
        }
        i += 1;
    }
    true
}

// ---------------------------------------------------------------- spans

/// Sorted, separate X spans of tube (the post's interval set; shared end
/// points are kept when a span is removed) (TL149).
#[derive(Clone, Debug)]
struct Spans(Vec<(f64, f64)>);

fn overlaps(a: (f64, f64), b: (f64, f64)) -> bool {
    within(b.0, a) || within(b.1, a) || within(a.0, b) || within(a.1, b)
}

impl Spans {
    fn new(r: (f64, f64)) -> Spans {
        if r.0 <= r.1 {
            Spans(vec![r])
        } else {
            Spans(Vec::new())
        }
    }
    fn inf(&self) -> f64 {
        self.0.first().map(|s| s.0).unwrap_or(-999.0)
    }
    fn sup(&self) -> f64 {
        self.0.last().map(|s| s.1).unwrap_or(-999.0)
    }
    fn holds(&self, x: f64) -> bool {
        self.0.iter().any(|&s| within(x, s))
    }
    fn nearest(&self, x: f64) -> f64 {
        let Some(&last) = self.0.last() else { return -999.0 };
        if self.holds(x) {
            return x;
        }
        let inner = |s: (f64, f64)| if within(x, s) { x } else if x >= s.1 { s.1 } else { s.0 };
        let mut best = inner(last);
        for k in (0..self.0.len() - 1).rev() {
            let c = inner(self.0[k]);
            if round_to(c - x, 1).abs() <= round_to(best - x, 1).abs() {
                best = c;
            } else if (c - x).abs() == (best - x).abs() {
                best = best.min(c);
            }
        }
        best
    }
    fn remove(&mut self, lo: f64, hi: f64) {
        if self.0.is_empty() || lo > hi || hi - lo == 0.0 {
            return;
        }
        if lo > self.sup() || hi < self.inf() {
            return;
        }
        if lo <= self.inf() && hi >= self.sup() {
            self.0.clear();
            return;
        }
        let iv = &self.0;
        let mut out: Vec<(f64, f64)> = Vec::new();
        let mut at = 0;
        for (i, &s) in iv.iter().enumerate() {
            if s.1 < lo {
                out.push(s);
                continue;
            }
            at = i;
            break;
        }
        if hi >= self.sup() && lo <= iv[at].0 {
            self.0 = out;
            return;
        }
        if !overlaps((lo, hi), iv[at]) || lo == iv[at].1 || hi == iv[at].0 {
            return;
        }
        if iv[at].0 < lo {
            out.push((iv[at].0, lo));
            if hi >= iv[at].1 {
                at += 1;
            }
        }
        let mut rest = at;
        for (i, &s) in iv.iter().enumerate().skip(at) {
            if s.1 <= hi {
                rest = i + 1;
                continue;
            }
            if s.0 >= hi {
                rest = i;
                break;
            }
            out.push((hi, s.1));
            rest = i + 1;
            break;
        }
        out.extend_from_slice(&iv[rest.min(iv.len())..]);
        self.0 = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubecam::{CamFace, CamRapid};

    /// A made-up 40 × 40 × 2 square tube, 500 mm long, corner radius 2.
    fn square_tube(cuts: Vec<CamContour>) -> TubeCam {
        let (h, r) = (20.0f64, 2.0f64);
        let envelope = (0..360).map(|k| (h - r) * ((k as f64).to_radians().cos().abs() + (k as f64).to_radians().sin().abs()) + r).collect();
        let n = cuts.len();
        let rapids = (0..=n).map(|i| CamRapid { kind: if i == 0 { 0 } else if i == n { 99 } else { 10 }, ..Default::default() }).collect();
        TubeCam {
            section: 2,
            dim_x: 40.0,
            dim_y: 40.0,
            wall: 2.0,
            corner_r: r,
            envelope,
            name: "DEMO-001".into(),
            length: 500.0,
            x_max_iso: 500.0,
            material: "Fe".into(),
            machine_family: "LT8".into(),
            machine_version: "V02.01.00".into(),
            contours: cuts,
            rapids,
            ..Default::default()
        }
    }

    /// A 10 mm round hole centred at `x` on the flat face whose outward
    /// normal is turned `turn` degrees (0 the top, 90 the +Y side), cut
    /// square to the face.
    fn hole(x: f64, turn: f64) -> CamContour {
        let a = turn.to_radians();
        let out = [0.0, a.sin(), a.cos()];
        let pt = |k: usize| {
            let t = (k as f64 * 10.0).to_radians();
            let (u, w) = (5.0 * t.cos(), 5.0 * t.sin());
            let p = [x + u, a.cos() * w + out[1] * 20.0, -a.sin() * w + out[2] * 20.0];
            CamPoint { p, v: out, n: out, a: turn, y2d: a.cos() * p[1] - a.sin() * p[2], z2d: a.sin() * p[1] + a.cos() * p[2], laser: 1, ..Default::default() }
        };
        let len = std::f64::consts::PI * 10.0;
        let face = CamFace { kind: face::CUT, flat: true, len, xmin: x - 5.0, xmax: x + 5.0, start: pt(0), points: (1..=36).map(pt).collect(), ..Default::default() };
        CamContour { kind: geo::CLOSED, len, xmin: x - 5.0, xmax: x + 5.0, faces: vec![face], ..Default::default() }
    }

    #[test]
    fn side_hole_gives_faces_range_approach_technology_scrap_and_measuring() {
        let cam = square_tube(vec![hole(250.0, 90.0)]);
        let lines = setup_lines(&cam, &Machine::default()).unwrap();
        assert_eq!(
            lines,
            vec![vec![
                "pSetNum(GEO_FACES_BITMASK,'B0010')",
                "pSetNums(GEO_MCS_X_RNG,2,245,255)",
                "pSetNums(OPT_APP_PROP,4,0,-999,255,0)",
                "pSetNums(OPT_TECH,4,0,0,0,0)",
                "pSetNums(GEO_SCRAP,3,1,0,0)",
                "pSetNums(OPT_MEAS_POS,4,250,250,250,250)",
            ]]
        );
    }

    #[test]
    fn turning_to_another_face_lifts_the_head_and_measuring_avoids_the_hole_already_cut() {
        // TL147: the CAD asks for a head-down move, but the tube turns 90°
        // and the head would cross 20 mm sideways. TL149: the scan moves to
        // the nearer edge of the stretch the first hole spoilt (the lower
        // one on a tie); the precision points are still whole.
        let cam = square_tube(vec![hole(250.0, 0.0), hole(250.0, 90.0)]);
        let lines = setup_lines(&cam, &Machine::default()).unwrap();
        let approach = lines[1].iter().find(|l| l.starts_with("pSetNums(OPT_APP_PROP")).unwrap();
        assert!(approach.starts_with("pSetNums(OPT_APP_PROP,4,0,"), "{approach}");
        assert!(lines[1].contains(&"pSetNums(OPT_MEAS_POS,4,250,250,240,240)".to_string()), "{:?}", lines[1]);
        assert_eq!(lines[0][0], "pSetNum(GEO_FACES_BITMASK,'B0001')");
    }

    #[test]
    fn bevelled_cut_writes_its_tilt_after_the_head_range() {
        let mut h = hole(250.0, 90.0);
        h.faces[0].cone_sr_max = 30.0;
        let lines = setup_lines(&square_tube(vec![h]), &Machine::default()).unwrap();
        assert_eq!(lines[0][2], "pSetNums(GEO_ANGLES,2,30,0)");
    }

    fn test_path(pieces:&[(u16,&[(f64,f64)])]) -> Cut {
        let cam = square_tube(vec![]);
        let faces = pieces.iter().map(|&(kind, path)| {
            let points: Vec<_> = path.iter().map(|&(x,y)| CamPoint {
                p: [x,y,20.0], v:[0.0,0.0,1.0], n:[0.0,0.0,1.0], laser:2,
                y2d:y, z2d:20.0, front:Some(y), ..Default::default()
            }).collect();
            CamFace {kind,start:CamPoint {laser:1,..points[0].clone()},points,..Default::default()}
        }).collect();
        load_cut(&CamContour {kind:geo::CLOSED,faces,..Default::default()}, &Section::of(&cam).unwrap()).unwrap()
    }

    /// TL60. Small gaps close onto the next start, keeping the previous
    /// laser action. A separate joining point must never trigger a restart.
    #[test]
    fn faces_are_joined_end_to_start() {
        let cut=test_path(&[
            (face::LEAD_LINE,&[(0.0,0.0),(5.0,0.0)]),
            (face::CUT,&[(5.0,0.0004),(10.0,0.0)]),
            (face::CUT,&[(10.5,0.0),(20.0,0.0)]),
        ]);
        let e=cut.faces[0].end();
        assert_eq!((e.p[1],e.laser),(0.0004,2));
        assert_eq!(e.front, Some(0.));
        assert_eq!(cut.faces[1].start.front, Some(0.0004));
        let before = e.before_join.as_ref().unwrap();
        assert_eq!((before.position_mm, before.gap_mm),([5.,0.,20.],0.0004));
        assert_eq!(cut.faces[0].pts.len(),2);
        assert_eq!(cut.faces[1].pts.len(),3);
        let e=cut.faces[1].end();
        assert!(e.join && e.p[0]==10.5 && e.laser==2);
    }

    /// TL151. A closed cut can run over its own start. A longer indicated
    /// exit stays intact, a shorter one is replaced and open cuts stay open.
    #[test]
    fn closed_cuts_run_on_over_their_start() {
        let mut cut=test_path(&[
            (face::LEAD_LINE,&[(0.0,0.0),(0.0,5.0)]),
            (face::CUT,&[(0.0,5.0),(10.0,5.0),(10.0,15.0),(0.0,15.0),(0.0,5.0)]),
        ]);
        assert!(stretch_exit(&mut cut,2.0));
        let f=cut.faces.last().unwrap();
        assert_eq!((f.kind,f.source),(face::EXIT_ALONG,1));
        assert_eq!(f.end().p,[2.0,5.0,20.0]);
        assert!(f.all().all(|p|p.laser==0));
        cut.faces.last_mut().unwrap().len=2.0;
        assert!(!stretch_exit(&mut cut,1.0));
        assert!(stretch_exit(&mut cut,3.0));
        assert_eq!(cut.end().p[0],3.0);
        let mut open=test_path(&[(face::CUT,&[(0.0,0.0),(10.0,0.0)])]);
        assert!(!stretch_exit(&mut open,2.0));
        assert_eq!(open.faces.len(),1);
    }

    #[test]
    fn other_machine_software_is_refused() {
        let mut cam = square_tube(vec![hole(250.0, 90.0)]);
        cam.machine_version = "V02.03.00".into();
        assert!(setup_lines(&cam, &Machine::default()).unwrap_err().contains("02.01"));
    }
}
