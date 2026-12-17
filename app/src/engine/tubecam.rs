//! A tube part's cut paths as the maker's tube CAD hands them to its post
//! (TUB-14): the section, the part's extents, each cut ("contour") as faces
//! of path points with the tool's direction and the surface normal at each,
//! and the moves between cuts. Read from the CAM data inside a `.bpf` file
//! (see `bpf.rs`), which is plain XML once unpacked. The LT8 post (`lt8.rs`)
//! writes its program from this.
//!
//! The data's frame (TL59, TL56): X along the bar, 0 at the end where the
//! part separates from the bar; Y across, Z up, the origin on the section's
//! centre; a point's turn is its tool vector's angle from +Z towards +Y. All
//! lengths in mm, angles in degrees.
//!
//! The reader is strict about what the shop's parts use and refuses the
//! rest with a reason (parametric labels, ambiguous units,
//! compensation done by the CAD), so nothing is silently dropped.

mod frames;
pub use frames::FrameCheck;
mod joints;
pub mod stock;
mod units;
mod validate;

/// One XML element: its name, attributes, text and children.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub text: String,
    pub kids: Vec<Node>,
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let end = tail.find(';').filter(|&e| e <= 10);
        let ent = end.map(|e| &tail[1..e]);
        let rep = match ent {
            Some("amp") => Some('&'),
            Some("lt") => Some('<'),
            Some("gt") => Some('>'),
            Some("quot") => Some('"'),
            Some("apos") => Some('\''),
            Some(e) if e.starts_with("#x") => u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32),
            Some(e) if e.starts_with('#') => e[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match (rep, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &tail[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Parse an XML document into its root element. Comments, the declaration,
/// processing instructions and DOCTYPE are skipped; CDATA is text.
/// Deeply nested or malformed input is an error, never a panic.
pub fn parse_xml(text: &str) -> Result<Node, String> {
    const MAX_DEPTH: usize = 64;
    let b = text.as_bytes();
    let mut i = 0usize;
    let mut stack: Vec<Node> = Vec::new();
    let mut root: Option<Node> = None;
    while i < b.len() {
        if b[i] == b'<' {
            let rest = &text[i..];
            if rest.starts_with("<!--") {
                let e = rest.find("-->").ok_or("unclosed comment")?;
                i += e + 3;
            } else if rest.starts_with("<![CDATA[") {
                let e = rest.find("]]>").ok_or("unclosed CDATA")?;
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&rest[9..e]);
                }
                i += e + 3;
            } else if rest.starts_with("<?") {
                let e = rest.find("?>").ok_or("unclosed declaration")?;
                i += e + 2;
            } else if rest.starts_with("<!") {
                let e = rest.find('>').ok_or("unclosed DOCTYPE")?;
                i += e + 1;
            } else if rest.starts_with("</") {
                let e = rest.find('>').ok_or("unclosed end tag")?;
                let name = rest[2..e].trim();
                let node = stack.pop().ok_or_else(|| format!("</{name}> without its start"))?;
                if node.tag != name {
                    return Err(format!("</{name}> closes <{}>", node.tag));
                }
                match stack.last_mut() {
                    Some(parent) => parent.kids.push(node),
                    None => {
                        if root.is_some() {
                            return Err("more than one root element".into());
                        }
                        root = Some(node);
                    }
                }
                i += e + 1;
            } else {
                // Start tag: name, attributes, optional self-close.
                let mut j = i + 1;
                let mut quote: Option<u8> = None;
                while j < b.len() {
                    match (quote, b[j]) {
                        (None, b'"') | (None, b'\'') => quote = Some(b[j]),
                        (Some(q), c) if c == q => quote = None,
                        (None, b'>') => break,
                        _ => {}
                    }
                    j += 1;
                }
                if j >= b.len() {
                    return Err("unclosed start tag".into());
                }
                let inner = &text[i + 1..j];
                let (inner, closed) = match inner.strip_suffix('/') {
                    Some(s) => (s, true),
                    None => (inner, false),
                };
                let name_end = inner.find(|c: char| c.is_whitespace()).unwrap_or(inner.len());
                let mut node = Node { tag: inner[..name_end].to_string(), ..Default::default() };
                if node.tag.is_empty() {
                    return Err("element without a name".into());
                }
                let mut a = inner[name_end..].trim_start();
                while !a.is_empty() {
                    let eq = a.find('=').ok_or_else(|| format!("attribute without a value in <{}>", node.tag))?;
                    let key = a[..eq].trim().to_string();
                    let v = a[eq + 1..].trim_start();
                    let q = v.chars().next().filter(|c| *c == '"' || *c == '\'').ok_or_else(|| format!("unquoted attribute in <{}>", node.tag))?;
                    let end = v[1..].find(q).ok_or_else(|| format!("unclosed attribute in <{}>", node.tag))?;
                    if key.is_empty() || node.attr(&key).is_some() {
                        return Err(format!("empty or repeated attribute in <{}>", node.tag));
                    }
                    node.attrs.push((key, unescape(&v[1..1 + end])));
                    a = v[1 + end + 1..].trim_start();
                }
                if stack.len() >= MAX_DEPTH {
                    return Err("elements nested too deep".into());
                }
                if closed {
                    match stack.last_mut() {
                        Some(parent) => parent.kids.push(node),
                        None => {
                            if root.is_some() {
                                return Err("more than one root element".into());
                            }
                            root = Some(node);
                        }
                    }
                } else {
                    stack.push(node);
                }
                i = j + 1;
            }
        } else {
            let e = text[i..].find('<').map(|e| i + e).unwrap_or(b.len());
            let t = &text[i..e];
            if let Some(top) = stack.last_mut() {
                if !t.trim().is_empty() {
                    top.text.push_str(&unescape(t));
                }
            } else if !t.trim().is_empty() {
                return Err("text outside the root element".into());
            }
            i = e;
        }
    }
    if let Some(open) = stack.last() {
        return Err(format!("<{}> is never closed", open.tag));
    }
    root.ok_or_else(|| "no root element".to_string())
}

impl Node {
    pub fn child(&self, tag: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.tag == tag)
    }
    pub fn children<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.kids.iter().filter(move |k| k.tag == tag)
    }
    /// A path of child names, `a/b/c`.
    pub fn at(&self, path: &str) -> Option<&Node> {
        path.split('/').try_fold(self, |n, t| n.child(t))
    }
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    pub fn text_at(&self, path: &str) -> String {
        self.at(path).map(|n| n.text.trim().to_string()).unwrap_or_default()
    }
    /// A number at `path`; 0 when the element is missing, empty or not a
    /// finite number.
    pub fn num(&self, path: &str) -> f64 {
        self.at(path).and_then(|n| n.text.trim().parse::<f64>().ok()).filter(|v| v.is_finite()).unwrap_or(0.0)
    }
    pub fn int(&self, path: &str) -> i64 {
        let t = self.text_at(path);
        t.parse::<i64>().ok().or_else(|| t.parse::<f64>().ok().map(|v| v.round() as i64)).unwrap_or(0)
    }
    /// An `x`/`y`/`z` attribute triple at `path`; zeros when missing.
    pub fn xyz(&self, path: &str) -> [f64; 3] {
        self.xyz_or(path, 0.0)
    }
    /// The same, with `missing` for each part not there or not a number.
    pub fn xyz_or(&self, path: &str, missing: f64) -> [f64; 3] {
        match self.at(path) {
            Some(n) => ["x", "y", "z"].map(|k| n.attr(k).and_then(|v| v.trim().parse().ok()).unwrap_or(missing)),
            None => [missing; 3],
        }
    }
}

/// One path point.
// The CAD's whole record is kept, though the LT8 post reads only part of it.
#[allow(dead_code)]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CamPoint {
    /// On the tube's outer skin, part frame (mm).
    pub p: [f64; 3],
    /// The tool's direction (towards the head), as the CAD wrote it.
    pub v: [f64; 3],
    /// The surface's outward normal.
    pub n: [f64; 3],
    /// Angle between tool and normal (degrees).
    pub tilt: f64,
    pub tilt_sr: f64,
    pub ang_xz: f64,
    pub ang_yz: f64,
    /// TL311. Signed cutting-front angle at the source contact.
    /// Independent of the cone and of the head setting used to post.
    pub front: Option<f64>,
    /// Local surface radius (mm; large on a flat).
    pub radius: f64,
    /// The tube's turn that brings this point under the head (degrees), and
    /// the point in that turned section (mm).
    pub a: f64,
    pub y2d: f64,
    pub z2d: f64,
    /// 0 nothing, 1 laser on, 2 laser off.
    pub laser: u8,
    pub wall: f64,
}

/// Face kinds (`tipo_faccia`): lead-ins 1–9, cuts 10–19, exits 20–29.
// The CAD's whole record is kept, though the LT8 post reads only part of it.
#[allow(dead_code)]
pub mod face {
    pub const LEAD_POINT: u16 = 1;
    pub const LEAD_LINE: u16 = 2;
    pub const LEAD_ARC: u16 = 3;
    pub const LEAD_OUTSIDE: u16 = 4;
    pub const CUT: u16 = 10;
    pub const JOINT: u16 = 11;
    pub const SCRAP_SPLIT: u16 = 13;
    pub const EXIT_POINT: u16 = 21;
    pub const EXIT_OUTSIDE: u16 = 24;
    pub const EXIT_ALONG: u16 = 28;
}

/// One stretch of path with one kind and speed level.
// The CAD's whole record is kept, though the LT8 post reads only part of it.
#[allow(dead_code)]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CamFace {
    pub optional_joint: bool,
    /// The selected target's face overrides, kept apart from contour options.
    pub options: Vec<(u32, String)>,
    pub kind: u16,
    /// On a flat face (`true`) or a corner radius.
    pub flat: bool,
    pub r_min: f64,
    pub r_max: f64,
    pub r_mid: f64,
    /// Speed level 1–4 the CAD chose.
    pub speed: u8,
    pub sensor: bool,
    pub b3_const: bool,
    pub cone_max: f64,
    pub cone_sr_max: f64,
    pub xz_max: f64,
    pub xz_min: f64,
    pub yz_max: f64,
    pub yz_min: f64,
    pub turn_to_next: f64,
    pub len: f64,
    pub xmin: f64,
    pub xmax: f64,
    pub start: CamPoint,
    pub points: Vec<CamPoint>,
}

// The CAD's whole record is kept, though the LT8 post reads only part of it.
#[allow(dead_code)]
impl CamFace {
    pub fn is_lead_in(&self) -> bool {
        (1..10).contains(&self.kind)
    }
    pub fn is_cut(&self) -> bool {
        (10..20).contains(&self.kind)
    }
    pub fn is_exit(&self) -> bool {
        (20..30).contains(&self.kind)
    }
}

/// Contour kinds (`tipogeo`).
// The CAD's whole record is kept, though the LT8 post reads only part of it.
#[allow(dead_code)]
pub mod geo {
    pub const CLOSED: u16 = 1;
    pub const TRIM: u16 = 2;
    pub const OPEN: u16 = 3;
    pub const OPEN_EDGE: u16 = 4;
    pub const MARK: u16 = 5;
    pub const WELD_CLEAN: u16 = 10;
}

/// One cut: a closed hole, an end trim, an open cut or a marking.
// The CAD's whole record is kept, though the LT8 post reads only part of it.
#[allow(dead_code)]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CamContour {
    /// TL270. Source declarations, independent of the target's side.
    pub cam_kerf_requested: bool,
    pub cam_kerf_applied: bool,
    /// Explicit standard and optional micro-joint records, counted once per tab.
    pub joints: [usize; 2],
    pub kind: u16,
    pub b3_const: bool,
    pub velo: u8,
    pub segment: i64,
    pub trim_kind: i64,
    pub trim_id: i64,
    pub trims_missing: i64,
    pub barycentre: [f64; 3],
    pub bary_out: [f64; 3],
    pub bary_out_se: [f64; 3],
    pub norm_bary_out_se: [f64; 3],
    pub len: f64,
    pub xmin: f64,
    pub xmax: f64,
    pub xmin_geo: f64,
    pub xmax_geo: f64,
    pub cone_max: f64,
    pub cone_sr_max: f64,
    pub xz_max: f64,
    pub xz_min: f64,
    pub yz_max: f64,
    pub yz_min: f64,
    pub half_bevel: bool,
    /// The contour's machine options, by number (linear entries in mm).
    pub options: Vec<(u32, String)>,
    pub faces: Vec<CamFace>,
}

impl CamContour {
    pub fn option(&self, id: u32) -> Option<f64> {
        self.options.iter().find(|(k, _)| *k == id).and_then(|(_, v)| match v.trim() {
            s if s.eq_ignore_ascii_case("true") => Some(1.0),
            s if s.eq_ignore_ascii_case("false") => Some(0.0),
            s => s.parse::<f64>().ok().filter(|n| n.is_finite()),
        })
    }
}

/// A move between two cuts; the first has no start, the last no end.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CamRapid {
    /// 0 first, 10 head stays down, 20 head lifts, 99 last.
    pub kind: i64,
    pub start: Option<CamPoint>,
    pub end: Option<CamPoint>,
    /// Where the head samples its height on the way in, before the next
    /// cut (the capacitive sampling function for the part's machine).
    pub sampling: Vec<CamPoint>,
}

/// The whole part as the CAD hands it over.
// The CAD's whole record is kept, though the LT8 post reads only part of it.
#[allow(dead_code)]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TubeCam {
    pub xml_version: String,
    /// Original CAM length unit. All path geometry below uses mm.
    pub cam_inch: bool,
    pub cad_inch: bool,
    pub path_doc: String,
    pub guid_doc: String,
    pub guid_cam: String,
    pub material: String,
    /// Section type: 1 round, 2 square, 3 rectangle, 9 angle (L), …
    pub section: i64,
    pub dim_x: f64,
    pub dim_y: f64,
    pub wall: f64,
    pub corner_r: f64,
    pub corner_r1: f64,
    pub corner_r2: f64,
    pub second_wall: f64,
    pub clear_radius: f64,
    /// The section's support-side height per degree of turn (360 values).
    pub envelope: Vec<f64>,
    /// TL197. The stock and the finished part have separate centres of
    /// mass. Keep the original fields for the independent profile check,
    /// so an absent coordinate cannot silently become zero.
    pub(crate) stock_centre: Option<Node>,
    pub(crate) part_centre: Option<Node>,
    pub(crate) resting_planes: Option<Node>,
    pub name: String,
    pub length: f64,
    pub x_min_iso: f64,
    pub x_max_iso: f64,
    pub x_min_geo: f64,
    pub x_max_geo: f64,
    pub part_kind: i64,
    pub end_right: i64,
    pub end_left: i64,
    pub cone_max: f64,
    pub cone_sr_max: f64,
    pub xz_max: f64,
    pub xz_min: f64,
    pub yz_max: f64,
    pub yz_min: f64,
    pub tol_lin: f64,
    pub tol_ang: f64,
    pub tol_prec: f64,
    /// Counts in the source document before selecting a target or
    /// synthesising a missing sample. Include the separate face starts.
    pub source_points: usize,
    pub frame_check: FrameCheck,
    pub source_machines: usize,
    pub machine_id: String,
    pub machine_family: String,
    pub machine_serial: String,
    pub machine_version: String,
    pub part_options: Vec<(u32, String)>,
    pub contours: Vec<CamContour>,
    pub rapids: Vec<CamRapid>,
}

impl TubeCam {
    /// TL243. Recalculate only after building or moving the contours.
    /// An end supplied by the bar can leave a zero-width programmed span.
    pub(super) fn update_bounds(&mut self) {
        let Some(first) = self.contours.first() else { return };
        self.x_min_iso = first.xmin;
        self.x_max_iso = first.xmax;
        self.x_min_geo = first.xmin_geo;
        self.x_max_geo = first.xmax_geo;
        for c in &self.contours[1..] {
            self.x_min_iso = self.x_min_iso.min(c.xmin);
            self.x_max_iso = self.x_max_iso.max(c.xmax);
            self.x_min_geo = self.x_min_geo.min(c.xmin_geo);
            self.x_max_geo = self.x_max_geo.max(c.xmax_geo);
        }
    }

    pub fn option(&self, id: u32) -> Option<&str> {
        self.part_options.iter().find(|(k, _)| *k == id).map(|(_, v)| v.as_str())
    }
}

fn point(n: &Node) -> CamPoint {
    CamPoint {
        // NaN when missing, so `usable` refuses the point.
        p: n.xyz_or("pt_3d", f64::NAN),
        v: n.xyz_or("versore", f64::NAN),
        n: n.xyz("normale"),
        tilt: n.num("ang_vers_norm"),
        tilt_sr: n.num("ang_vers_norm_SR"),
        ang_xz: n.num("ang_xz"),
        ang_yz: n.num("ang_yz"),
        front: n.child("ang_fronte").and_then(|q| q.text.trim().parse().ok()),
        radius: n.num("raggiatura"),
        a: n.num("pt_2d/a"),
        y2d: n.num("pt_2d/y_disass"),
        z2d: n.num("pt_2d/z"),
        laser: n.int("accensione").clamp(0, 2) as u8,
        wall: n.num("spessore"),
    }
}

/// Whether a point can drive the head: a finite position and a tool
/// direction (the CAD writes unit vectors).
fn usable(q: &CamPoint) -> bool {
    let unit = |v: [f64;3]| (v.iter().map(|x|x*x).sum::<f64>() - 1.0).abs() <= 0.002;
    q.p.iter().all(|x| x.is_finite()) && unit(q.v) && unit(q.n)
}

fn options(n: Option<&Node>, tag: &str) -> Result<Vec<(u32, String)>,String> {
    let mut out = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    if let Some(m) = n {
        for o in m.children(tag) {
            let id = o.attr("id").and_then(|v| v.trim().parse::<u32>().ok()).ok_or_else(||format!("A CAM option <{tag}> has no valid number."))?;
            if !ids.insert(id) { return Err(format!("Repeated CAM option {id} in <{tag}>.")); }
            let value = o.child("valore").ok_or_else(|| format!("Missing value for <{tag}> option {id}."))?;
            if o.children("valore").count()!=1 || !value.kids.is_empty() {
                return Err(format!("Expected one value for <{tag}> option {id}."));
            }
            out.push((id, value.text.trim().into()));
        }
    }
    Ok(out)
}

/// TL179. Only a requested height sample may be reconstructed. Prefer
/// where tracking comes on after entering the material. The end of the
/// first ordinary cutting face is the fallback, with the head upright.
pub(super) fn sample_on_cut(cut: &CamContour) -> Option<CamPoint> {
    for i in 2..cut.faces.len() {
        if cut.faces[i - 1].sensor || !cut.faces[i].sensor {
            continue;
        }
        let mut p = cut.faces[i].start.clone();
        let dot = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).map(|(u,v)| u*v).sum::<f64>();
        let cos = dot(p.v, p.n) / (dot(p.v,p.v) * dot(p.n,p.n)).sqrt();
        if cos < 0.1_f64.to_radians().cos() {
            p.v = p.n;
            // TU278. Derive the angles at the sample orientation. The
            // section reference is computed by the caller with its stock.
            p.ang_xz = p.v[0].atan2(p.v[1].hypot(p.v[2])).to_degrees();
            p.ang_yz = 0.;
            p.tilt = 0.;
            p.tilt_sr = p.ang_xz.abs();
            let a = p.v[1].atan2(p.v[2]);
            p.a = a.to_degrees().rem_euclid(360.0);
            p.y2d = a.cos()*p.p[1] - a.sin()*p.p[2];
            p.z2d = a.sin()*p.p[1] + a.cos()*p.p[2];
        }
        return Some(p);
    }
    let q = cut.faces.iter().find(|f| f.kind == face::CUT)?.points.last()?;
    let (sin, cos) = q.a.to_radians().sin_cos();
    let v = [0.0, sin, cos];
    Some(CamPoint {
        p: [q.p[0], cos*q.y2d + sin*q.z2d, -sin*q.y2d + cos*q.z2d],
        v, n: v, a: q.a, y2d: q.y2d, z2d: q.z2d, ..Default::default()
    })
}

/// Limits on what a part may hold, so a damaged file can't run away.
const MAX_CONTOURS: usize = 10_000;
const MAX_POINTS: usize = 2_000_000;

/// Read the CAM data (block 0.1.0.0 of a `.bpf`, as XML).
#[cfg(test)]
pub fn from_xml(text: &str) -> Result<TubeCam, String> {
    from_root(&parse_xml(text)?, "", "")
}

/// TU190. Share one decoded tree with the independent package checks.
/// An unindexed exchange file is unambiguous only with a single machine.
pub(super) fn from_root(root: &Node, id: &str, base: &str) -> Result<TubeCam,String> {
    if root.tag != "Progetto" {
        return Err(format!("not tube CAM data (the root is <{}>)", root.tag));
    }
    let (mut c, ver) = units::header(root)?;
    validate::check(root)?;
    fn points(node: &Node) -> usize {
        if node.tag == "punto" { 1 } else { node.kids.iter().map(points).sum() }
    }
    c.source_points = points(root);
    c.source_machines = root.at("info_pezzo/macchine").map_or(0, |m| m.children("macchina_valida").count());
    c.path_doc = root.text_at("path_doc");
    c.guid_doc = root.text_at("guid_doc");
    c.guid_cam = root.text_at("guid_cam");
    let tube = root.child("info_tubo").ok_or("no tube (info_tubo)")?;
    c.material = tube.text_at("materiale");
    c.section = tube.int("sezione/tipo");
    c.dim_x = tube.num("sezione/dim_x");
    c.dim_y = tube.num("sezione/dim_y");
    c.wall = tube.num("sezione/spessore");
    c.corner_r = tube.num("sezione/raggiatura");
    c.corner_r1 = tube.num("sezione/raggiatura1");
    c.corner_r2 = tube.num("sezione/raggiatura2");
    c.second_wall = tube.num("sezione/spessore1");
    c.clear_radius = tube.num("raggio_svincolo");
    if let Some(env) = tube.child("ingombri") {
        if env.kids.len() != 360 || env.kids.iter().any(|v|v.child("w").is_none()) {
            return Err("The section needs 360 support heights at one-degree intervals.".into());
        }
        c.envelope = env.children("ingombro").map(|e|e.num("w")).collect();
    }
    let part = root.child("info_pezzo").ok_or("no part (info_pezzo)")?;
    if let Some(section) = tube.child("sezione") {
        c.stock_centre = section.child("baricentro").cloned();
        c.resting_planes = section.child("piani_equilibrio").cloned();
    }
    c.part_centre = part.child("baricentro").cloned();
    c.name = part.text_at("nome");
    c.length = part.num("lunghezza");
    c.x_min_iso = part.num("x_min_iso");
    c.x_max_iso = part.num("x_max_iso");
    c.x_min_geo = part.num("x_min_geo");
    c.x_max_geo = part.num("x_max_geo");
    c.part_kind = part.int("tipo_pezzo");
    c.end_right = part.int("tipo_intestatura_dx");
    c.end_left = part.int("tipo_intestatura_sx");
    c.cone_max = part.num("angoli/ang_conico_max");
    c.cone_sr_max = part.num("angoli/ang_conico_SR_max");
    c.xz_max = part.num("angoli/ang_xz_max");
    c.xz_min = part.num("angoli/ang_xz_min");
    c.yz_max = part.num("angoli/ang_yz_max");
    c.yz_min = part.num("angoli/ang_yz_min");
    c.tol_lin = part.num("tolleranze/toll_lin");
    c.tol_ang = part.num("tolleranze/toll_ang");
    c.tol_prec = part.num("tolleranze/toll_prec");
    let machines = part.child("macchine");
    let m = if id.is_empty() && base.is_empty() {
        if machines.is_some_and(|group|group.kids.len() > 1) {
            return Err("More than one CAM target. Choose the LT8 machine index in the part file.".into());
        }
        part.at("macchine/macchina_valida")
    } else {
        validate::machine(machines,id,base)?
    }.ok_or("The selected machine is missing from the CAM. Choose a matching target.")?;
    c.machine_id = m.attr("id").unwrap_or("").trim().to_string();
    if c.machine_id.is_empty() { return Err("The CAM machine has no id.".into()); }
    c.machine_family = m.text_at("famiglia").to_ascii_uppercase();
    if c.machine_family == "LT8POLLICI" { c.machine_family = "LT8".into(); }
    c.machine_serial = m.text_at("descrizione");
    c.machine_version = m.text_at("versione");
    let mut part_options = options(m.child("info_macchina"), "opzione_cam")?;
    for (id, value) in &mut part_options {
        c.part_option_mm(*id, value)?;
    }
    c.part_options = part_options;
    let target = if id.is_empty() { c.machine_id.as_str() } else { id };
    let alternate = if base.is_empty() { c.machine_id.as_str() } else { base };
    c.frame_check = FrameCheck::inspect(root, &c, [target, alternate]);
    let geos = root.child("geometrie").ok_or("no cuts (geometrie)")?;
    let mut npoints = 0usize;
    for g in geos.children("info_geo") {
        if c.contours.len() >= MAX_CONTOURS {
            return Err("too many cuts".into());
        }
        let cut = c.contours.len()+1;
        for key in ["offset_da_cam","richiesto_offset_da_cam"] {
            if g.children(key).nth(1).is_some(){
                return Err(format!("Cut {cut} repeats a CAM kerf field. Export one setting per cut."));
            }
        }
        let kind = match g.text_at("tipogeo").parse::<u16>() {
            Ok(v @ 1..=5) => v,
            Ok(11) => return Err(format!("cut {cut} is a parametric label. Supply ordinary marking paths (FEATURES TUB-32).")),
            _ => return Err(format!("cut {cut} has unsupported contour type {}. Check the CAM export (FEATURES TUB-32).",g.text_at("tipogeo"))),
        };
        let mut k = CamContour {
            cam_kerf_requested: validate::boolean(g,"richiesto_offset_da_cam")?,
            cam_kerf_applied: validate::boolean(g,"offset_da_cam")?,
            joints: [0, 0],
            kind,
            b3_const: validate::boolean(g,"b3_costante")?,
            velo: g.int("velo").clamp(0, 9) as u8,
            segment: g.int("id_tratto"),
            trim_kind: g.int("rifilo/tipo_rifilo"),
            trim_id: g.int("rifilo/id_rifilo"),
            trims_missing: g.int("rifilo/n_geo_mancanti"),
            barycentre: g.xyz("pt_baricentro"),
            bary_out: g.xyz("pt_baricentroEst"),
            bary_out_se: g.xyz("pt_baricentroEst_SE"),
            norm_bary_out_se: g.xyz("norm_baricentroEst_SE"),
            len: g.num("dimensioni/l"),
            xmin: g.num("dimensioni/xmin"),
            xmax: g.num("dimensioni/xmax"),
            xmin_geo: g.num("dimensioni/xmingeo"),
            xmax_geo: g.num("dimensioni/xmaxgeo"),
            cone_max: g.num("angoli/ang_conico_max"),
            cone_sr_max: g.num("angoli/ang_conico_SR_max"),
            xz_max: g.num("angoli/ang_xz_max"),
            xz_min: g.num("angoli/ang_xz_min"),
            yz_max: g.num("angoli/ang_yz_max"),
            yz_min: g.num("angoli/ang_yz_min"),
            half_bevel: validate::boolean(g, "semicianfrino")?,
            options: options(validate::machine(g.child("opzioni_geo"),target,alternate)?, "opzione_geo")?,
            faces: Vec::new(),
        };
        if let Some(fs) = g.child("facce") {
            for f in fs.children("info_faccia") {
                let face_no = k.faces.len()+1;
                let kind = match f.text_at("tipo_faccia").parse::<u16>() {
                    Ok(v @ (1..=8|10..=13|21..=24|28)) => v,
                    _ => return Err(format!("cut {cut}, face {face_no} has unsupported face type {} (FEATURES TUB-32).", f.text_at("tipo_faccia"))),
                };
                let start = f.child("pt_inizio").map(point).ok_or_else(|| format!("cut {}: a face without its start point", c.contours.len() + 1))?;
                let points: Vec<CamPoint> = f.child("punti").map(|ps| ps.children("punto").map(point).collect()).unwrap_or_default();
                if points.is_empty() {
                    return Err(format!("cut {}: a face without points", c.contours.len() + 1));
                }
                if !std::iter::once(&start).chain(&points).all(usable) {
                    return Err(format!("cut {}: face {} has a point without a valid position, tool direction or normal", c.contours.len() + 1, k.faces.len() + 1));
                }
                if start.p != points[0].p || start.v != points[0].v || start.n != points[0].n {
                    return Err(format!("cut {cut}, face {face_no}: the first point and the declared start disagree. Export the path again."));
                }
                c.source_points += 1;
                npoints += points.len() + 1;
                if npoints > MAX_POINTS {
                    return Err("too many path points".into());
                }
                k.faces.push(CamFace {
                    optional_joint: false,
                    options: options(validate::machine(f.child("opzioni_faccia"),target,alternate)?, "opzione_faccia")?,
                    kind,
                    flat: f.int("tipo_faccia_tubo") == 1,
                    r_min: f.num("raggiatura_min_faccia_tubo"),
                    r_max: f.num("raggiatura_max_faccia_tubo"),
                    r_mid: f.num("raggiatura_pt_medio_faccia_tubo"),
                    speed: f.text_at("velocita").parse::<u8>().ok().filter(|v|(1..=4).contains(v))
                        .ok_or_else(||format!("cut {cut}, face {face_no}: the speed level must be 1 to 4."))?,
                    sensor: validate::boolean(f,"sensore_capacitivo")?,
                    b3_const: validate::boolean(f,"b3_costante")?,
                    cone_max: f.num("angoli/ang_conico_max"),
                    cone_sr_max: f.num("angoli/ang_conico_SR_max"),
                    xz_max: f.num("angoli/ang_xz_max"),
                    xz_min: f.num("angoli/ang_xz_min"),
                    yz_max: f.num("angoli/ang_yz_max"),
                    yz_min: f.num("angoli/ang_yz_min"),
                    turn_to_next: f.num("angoli/ang3d_faccia_succ"),
                    len: f.num("dimensioni/l"),
                    xmin: f.num("dimensioni/xmin"),
                    xmax: f.num("dimensioni/xmax"),
                    start,
                    points,
                });
            }
        }
        if !k.faces.iter().any(CamFace::is_cut) {
            return Err(format!("cut {} has no path", c.contours.len() + 1));
        }
        joints::read(g, &mut k).map_err(|e|format!("cut {cut}: {e}"))?;
        c.contours.push(k);
    }
    if c.contours.is_empty() {
        return Err("the part has no cuts".into());
    }
    if let Some(count)=part.child("microgiunzioni") {
        let value=count.text.trim().parse::<usize>().map_err(|_|"Invalid part micro-joint count.")?;
        if value>0 && !c.contours.iter().any(|k|k.faces.iter().any(|f|f.kind==face::JOINT)) {
            return Err("The part declares micro-joints but has no joint paths. Export complete CAM.".into());
        }
    }
    if let Some(rs) = root.child("rapidi") {
        for r in rs.children("info_rapido") {
            let mut sampling = Vec::new();
            if let Some(group) = validate::machine(r.child("funzioni"),target,alternate)? {
                for function in group.children("funzione") {
                    let id = function.attr("id").unwrap_or("").trim();
                    let movement = c.rapids.len()+1;
                    if id != "5" || movement > c.contours.len() {
                        return Err(format!("move {movement}: unsupported machine function {id}. Check the source CAM (FEATURES TUB-32)."));
                    }
                    if sampling.is_empty() {
                        let p = match function.at("parametri/parametro/punto") {
                            Some(p) => point(p),
                            None => sample_on_cut(&c.contours[movement - 1])
                                .ok_or_else(||format!("Cut {movement} has no usable height-sampling location. Export the sample in CAM."))?,
                        };
                        sampling.push(p);
                    }
                }
            }
            let rapid = CamRapid { kind: r.int("tipo"), start: r.child("pt_inizio").map(point), end: r.child("pt_fine").map(point), sampling };
            let pos = c.rapids.len();
            if !matches!((pos,rapid.kind),(0,0)) && !(pos == c.contours.len() && rapid.kind == 99)
                && !(pos > 0 && pos < c.contours.len() && matches!(rapid.kind,10|20)) {
                return Err(format!("move {} has an invalid rapid type {} for its position.",pos+1,rapid.kind));
            }
            if !rapid.start.iter().chain(&rapid.end).chain(&rapid.sampling).all(usable) {
                return Err(format!("move {} between cuts: a point without a valid position, tool direction or normal", c.rapids.len() + 1));
            }
            c.rapids.push(rapid);
        }
    }
    if c.rapids.len() != c.contours.len() + 1 {
        return Err(format!("{} cuts need {} moves between them; the file has {}", c.contours.len(), c.contours.len() + 1, c.rapids.len()));
    }
    units::normalize(&mut c, ver)?;
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_parser_reads_elements_attributes_and_text() {
        let n = parse_xml("<?xml version=\"1.0\"?>\r\n<a k=\"1 &amp; 2\"><b>x &lt; y</b><c/><d><![CDATA[raw <t>]]></d></a>").unwrap();
        assert_eq!(n.tag, "a");
        assert_eq!(n.attr("k"), Some("1 & 2"));
        assert_eq!(n.text_at("b"), "x < y");
        assert!(n.child("c").is_some());
        assert_eq!(n.text_at("d"), "raw <t>");
    }

    #[test]
    fn sampling_uses_a_requested_stop_and_prefers_where_tracking_starts() {
        let xml = crate::engine::tubebench::demo::cam_xml();
        let mut cam = from_xml(&xml).unwrap();
        assert!(cam.rapids[0].sampling.is_empty());
        let xml = xml.replace("<tipo>0</tipo>", r#"<tipo>0</tipo><funzioni><macchina_valida id="1"><funzione id="5"/></macchina_valida></funzioni>"#);
        let requested = from_xml(&xml).unwrap();
        let sample = &requested.rapids[0].sampling[0];
        assert_eq!(sample.p, cam.contours[0].faces[1].points.last().unwrap().p);
        assert_eq!(sample.v, [0.0,0.0,1.0]);
        let cut = &mut cam.contours[0];
        cut.faces[1].sensor = false;
        let mut next = cut.faces[1].clone();
        next.sensor = true;
        next.start.p = [175.0,-25.0,4.0];
        next.start.n = [0.0,-1.0,0.0];
        cut.faces.push(next);
        let stop = sample_on_cut(cut).unwrap();
        assert_eq!((stop.p[0],stop.a,stop.v), (175.0,270.0,[0.0,-1.0,0.0]));
        assert!((stop.y2d-4.0).abs()<1e-9 && (stop.z2d-25.0).abs()<1e-9);
        cut.faces.truncate(1);
        assert!(sample_on_cut(cut).is_none());
    }

    #[test]
    fn xml_parser_refuses_broken_input() {
        for bad in ["<a><b></a>", "<a>", "</a>", "<a x=1></a>", "text", "<a></a><b></b>", ""] {
            assert!(parse_xml(bad).is_err(), "{bad}");
        }
        let deep = "<a>".repeat(100) + &"</a>".repeat(100);
        assert!(parse_xml(&deep).is_err());
    }
}
