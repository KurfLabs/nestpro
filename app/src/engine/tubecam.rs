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
//! rest with a reason (micro-joints, parametric labels, inch data,
//! compensation done by the CAD), so nothing is silently dropped.

/// One XML element: its name, attributes, text and children.
#[derive(Clone, Debug, Default)]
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
#[derive(Clone, Debug, Default)]
pub struct CamFace {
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
}

/// One cut: a closed hole, an end trim, an open cut or a marking.
// The CAD's whole record is kept, though the LT8 post reads only part of it.
#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct CamContour {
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
    /// The contour's machine options, by number (value as written).
    pub options: Vec<(u32, String)>,
    pub faces: Vec<CamFace>,
}

impl CamContour {
    pub fn option(&self, id: u32) -> Option<f64> {
        self.options.iter().find(|(k, _)| *k == id).and_then(|(_, v)| v.trim().parse().ok())
    }
}

/// A move between two cuts; the first has no start, the last no end.
#[derive(Clone, Debug, Default)]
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
#[derive(Clone, Debug, Default)]
pub struct TubeCam {
    pub xml_version: String,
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
    pub clear_radius: f64,
    /// The section's support-side height per degree of turn (360 values).
    pub envelope: Vec<f64>,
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
    pub machine_id: String,
    pub machine_family: String,
    pub machine_serial: String,
    pub machine_version: String,
    pub part_options: Vec<(u32, String)>,
    pub contours: Vec<CamContour>,
    pub rapids: Vec<CamRapid>,
}

impl TubeCam {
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
    let len2: f64 = q.v.iter().map(|x| x * x).sum();
    q.p.iter().all(|x| x.is_finite()) && len2.is_finite() && len2 > 0.25
}

fn options(n: Option<&Node>, tag: &str) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    if let Some(m) = n {
        for o in m.children(tag) {
            if let Some(id) = o.attr("id").and_then(|v| v.trim().parse::<u32>().ok()) {
                out.push((id, o.text_at("valore")));
            }
        }
    }
    out
}

/// Limits on what a part may hold, so a damaged file can't run away.
const MAX_CONTOURS: usize = 10_000;
const MAX_POINTS: usize = 2_000_000;

/// Read the CAM data (block 0.1.0.0 of a `.bpf`, as XML).
pub fn from_xml(text: &str) -> Result<TubeCam, String> {
    let root = parse_xml(text)?;
    if root.tag != "Progetto" {
        return Err(format!("not tube CAM data (the root is <{}>)", root.tag));
    }
    let mut c = TubeCam { xml_version: root.text_at("versione_output_xml"), ..Default::default() };
    let ver: f64 = c.xml_version.parse().unwrap_or(0.0);
    if ver < 1.8 {
        return Err(format!("CAM data version {} is too old (1.8 or newer is needed)", c.xml_version));
    }
    if !root.text_at("unita_di_misura").eq_ignore_ascii_case("mm") {
        return Err("the CAM data is in inches; only mm data is read (FEATURES TUB-32)".into());
    }
    c.cad_inch = root.text_at("unita_di_misura_cad").eq_ignore_ascii_case("in");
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
    c.clear_radius = tube.num("raggio_svincolo");
    if let Some(env) = tube.child("ingombri") {
        c.envelope = env.children("ingombro").take(3600).map(|e| e.num("w")).collect();
    }
    let part = root.child("info_pezzo").ok_or("no part (info_pezzo)")?;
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
    if part.text_at("microgiunzioni") != "0" && !part.text_at("microgiunzioni").is_empty() {
        return Err("the part has micro-joints, which the LT8 post doesn't write yet (FEATURES TUB-32)".into());
    }
    let m = part.at("macchine/macchina_valida").ok_or("no machine chosen for the part (macchine)")?;
    c.machine_id = m.attr("id").unwrap_or("").to_string();
    c.machine_family = m.text_at("famiglia");
    c.machine_serial = m.text_at("descrizione");
    c.machine_version = m.text_at("versione");
    c.part_options = options(m.child("info_macchina"), "opzione_cam");
    if let Some(marks) = root.child("marcature_param") {
        if marks.attr("n").map(|n| n.trim() != "0").unwrap_or(false) {
            return Err("the part has parametric labels, which the LT8 post doesn't write yet (FEATURES TUB-32)".into());
        }
    }
    let geos = root.child("geometrie").ok_or("no cuts (geometrie)")?;
    let mut npoints = 0usize;
    for g in geos.children("info_geo") {
        if c.contours.len() >= MAX_CONTOURS {
            return Err("too many cuts".into());
        }
        if g.at("microgiunzioni").and_then(|j| j.attr("n")).map(|n| n.trim() != "0").unwrap_or(false) {
            return Err(format!("cut {} has micro-joints, which the LT8 post doesn't write yet (FEATURES TUB-32)", c.contours.len() + 1));
        }
        if g.int("offset_da_cam") != 0 || g.int("richiesto_offset_da_cam") != 0 {
            return Err(format!("cut {} was kerf-compensated by the CAD, which the LT8 post doesn't take yet (FEATURES TUB-32)", c.contours.len() + 1));
        }
        let mut k = CamContour {
            kind: g.int("tipogeo").clamp(0, 999) as u16,
            b3_const: g.int("b3_costante") != 0,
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
            half_bevel: g.int("semicianfrino") != 0,
            options: options(g.at("opzioni_geo/macchina_valida"), "opzione_geo"),
            faces: Vec::new(),
        };
        if let Some(fs) = g.child("facce") {
            for f in fs.children("info_faccia") {
                let start = f.child("pt_inizio").map(point).ok_or_else(|| format!("cut {}: a face without its start point", c.contours.len() + 1))?;
                let points: Vec<CamPoint> = f.child("punti").map(|ps| ps.children("punto").map(point).collect()).unwrap_or_default();
                if points.is_empty() {
                    return Err(format!("cut {}: a face without points", c.contours.len() + 1));
                }
                if !std::iter::once(&start).chain(&points).all(usable) {
                    return Err(format!("cut {}: face {} has a point with no usable position or tool direction", c.contours.len() + 1, k.faces.len() + 1));
                }
                npoints += points.len() + 1;
                if npoints > MAX_POINTS {
                    return Err("too many path points".into());
                }
                k.faces.push(CamFace {
                    kind: f.int("tipo_faccia").clamp(0, 999) as u16,
                    flat: f.int("tipo_faccia_tubo") == 1,
                    r_min: f.num("raggiatura_min_faccia_tubo"),
                    r_max: f.num("raggiatura_max_faccia_tubo"),
                    r_mid: f.num("raggiatura_pt_medio_faccia_tubo"),
                    speed: f.int("velocita").clamp(0, 9) as u8,
                    sensor: f.int("sensore_capacitivo") != 0,
                    b3_const: f.int("b3_costante") != 0,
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
        if k.faces.is_empty() {
            return Err(format!("cut {} has no path", c.contours.len() + 1));
        }
        c.contours.push(k);
    }
    if c.contours.is_empty() {
        return Err("the part has no cuts".into());
    }
    if let Some(rs) = root.child("rapidi") {
        for r in rs.children("info_rapido") {
            let for_machine = |m: &&Node| m.attr("id").map(|id| id.trim().eq_ignore_ascii_case(c.machine_id.trim())).unwrap_or(false);
            let sampling = r.at("funzioni").into_iter().flat_map(|f| f.children("macchina_valida")).filter(for_machine).flat_map(|m| m.children("funzione")).find(|f| f.attr("id").map(|v| v.trim() == "5").unwrap_or(false)).and_then(|f| f.at("parametri/parametro/punto")).map(point).into_iter().collect();
            let rapid = CamRapid { kind: r.int("tipo"), start: r.child("pt_inizio").map(point), end: r.child("pt_fine").map(point), sampling };
            if !rapid.start.iter().chain(&rapid.end).chain(&rapid.sampling).all(usable) {
                return Err(format!("move {} between cuts: a point with no usable position or tool direction", c.rapids.len() + 1));
            }
            c.rapids.push(rapid);
        }
    }
    if c.rapids.len() != c.contours.len() + 1 {
        return Err(format!("{} cuts need {} moves between them; the file has {}", c.contours.len(), c.contours.len() + 1, c.rapids.len()));
    }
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
    fn xml_parser_refuses_broken_input() {
        for bad in ["<a><b></a>", "<a>", "</a>", "<a x=1></a>", "text", "<a></a><b></b>", ""] {
            assert!(parse_xml(bad).is_err(), "{bad}");
        }
        let deep = "<a>".repeat(100) + &"</a>".repeat(100);
        assert!(parse_xml(&deep).is_err());
    }
}
