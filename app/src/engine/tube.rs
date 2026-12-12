//! Tube parts (ADR 0009; FEATURES TUB-2, TUB-3, TUB-4, TUB-6): a part made
//! on a section (round, square or rectangular tube), its length, its two end
//! cuts and the features cut on its faces. From them: each feature's cut path
//! on the tube's outer skin, the checks on where a feature can go, the solid
//! as triangles for the 3D view and the agents' picture, and each face laid
//! out flat. Plain functions, no window: the Part 3D tab and the agents'
//! `tube-…` operations both go through them.
//!
//! The part's frame (TU1): X along the bar from the left end (0 … length),
//! Y across, horizontal, Z up; the origin on the tube's axis, the centre of
//! the section's bounding box. All sizes in mm, angles in degrees.

use crate::formats::dwg::geom::cross;
use serde::{Deserialize, Serialize};

/// A point or a direction in the part's frame.
pub type V3 = [f64; 3];

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 1e-12 { mul(a, 1.0 / l) } else { a }
}
fn dist(a: V3, b: V3) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}

// ---------------------------------------------------------------------------
// Sections (TUB-2)
// ---------------------------------------------------------------------------

/// The shape of a section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Round,
    Square,
    Rectangular,
}

impl Shape {
    pub const ALL: [Shape; 3] = [Shape::Round, Shape::Square, Shape::Rectangular];
    pub fn key(self) -> &'static str {
        match self {
            Shape::Round => "round",
            Shape::Square => "square",
            Shape::Rectangular => "rectangular",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Shape::Round => "Round tube",
            Shape::Square => "Square tube",
            Shape::Rectangular => "Rectangular tube",
        }
    }
    pub fn parse(s: &str) -> Result<Shape, String> {
        match s.trim().to_lowercase().as_str() {
            "round" | "circular" | "pipe" => Ok(Shape::Round),
            "square" => Ok(Shape::Square),
            "rectangular" | "rectangle" | "rect" => Ok(Shape::Rectangular),
            o => Err(format!("section: '{o}' isn't one of round, square, rectangular")),
        }
    }
}

/// The cross-section a tube part is made on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub shape: Shape,
    /// The outside size across (Y): a round tube's diameter, a square tube's side.
    pub width: f64,
    /// The outside height (Z): the same as `width` on round and square tube.
    pub height: f64,
    /// The wall thickness.
    pub wall: f64,
    /// The outside corner radius of square and rectangular tube as given;
    /// None takes 2 × the wall (TU2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner: Option<f64>,
}

/// TU2: the outside corner radius of square and rectangular tube when none
/// is given, as a multiple of the wall (an estimate: the common size for
/// cold-formed tube).
pub const CORNER_PER_WALL: f64 = 2.0;

fn size_ok(v: f64) -> bool {
    v.is_finite() && v > 0.0
}

impl Section {
    /// A section of `shape`: `width` × `height` outside (a round or square
    /// tube takes `width` for both), `wall` thick, `corner` its outside
    /// corner radius (None: TU2). TU3: sizes that can't be a tube are
    /// refused, saying what to change.
    pub fn new(shape: Shape, width: f64, height: Option<f64>, wall: f64, corner: Option<f64>) -> Result<Section, String> {
        let height = match shape {
            Shape::Rectangular => height.ok_or("A rectangular tube needs its height as well as its width (height=…).")?,
            _ => width,
        };
        if !size_ok(width) || !size_ok(height) {
            return Err(format!("The section's outside sizes must be more than 0 mm (gave {} × {}).", fmt(width), fmt(height)));
        }
        if !size_ok(wall) {
            return Err(format!("The wall must be more than 0 mm thick (gave {}).", fmt(wall)));
        }
        let small = width.min(height);
        if wall * 2.0 >= small {
            return Err(format!("A {} mm wall fills a {} mm tube: the wall must be less than half the smallest outside size ({} mm). Give a thinner wall or a bigger section.", fmt(wall), fmt(small), fmt(small / 2.0)));
        }
        if shape == Shape::Round {
            if corner.is_some() {
                return Err("A round tube has no corner radius: leave corner out.".into());
            }
            return Ok(Section { shape, width, height, wall, corner: None });
        }
        if let Some(r) = corner {
            if !r.is_finite() || r < 0.0 {
                return Err(format!("The corner radius must be 0 mm or more (gave {}).", fmt(r)));
            }
        }
        let s = Section { shape, width, height, wall, corner };
        let r = s.corner_radius();
        if r * 2.0 >= small {
            let why = if corner.is_none() { " (2 × the wall, TU2: the default when none is given)" } else { "" };
            return Err(format!(
                "A {} mm corner radius{why} leaves no flat on the {} mm side: give a corner radius under {} mm (corner=…).",
                fmt(r),
                fmt(small),
                fmt(small / 2.0)
            ));
        }
        Ok(s)
    }

    /// The outside corner radius: half the diameter on a round tube.
    pub fn corner_radius(&self) -> f64 {
        match self.shape {
            Shape::Round => self.width / 2.0,
            _ => self.corner.unwrap_or(CORNER_PER_WALL * self.wall),
        }
    }

    /// The inside corner radius (0 when the wall is thicker than the corner).
    pub fn inner_corner(&self) -> f64 {
        (self.corner_radius() - self.wall).max(0.0)
    }

    /// "Ø48.3 × 3", "50 × 50 × 3", "80 × 40 × 3 R5" (the radius when given).
    pub fn label(&self) -> String {
        match self.shape {
            Shape::Round => format!("Ø{} × {}", fmt(self.width), fmt(self.wall)),
            _ => {
                let r = self.corner.map_or(String::new(), |r| format!(" R{}", fmt(r)));
                format!("{} × {} × {}{r}", fmt(self.width), fmt(self.height), fmt(self.wall))
            }
        }
    }

    /// Half the width of a face's flat: from its centre line to where the
    /// corner radius starts (TU6).
    pub fn flat_half(&self, face: Face) -> f64 {
        let side = match face {
            Face::Top | Face::Bottom => self.width,
            Face::Side | Face::OtherSide => self.height,
        };
        side / 2.0 - self.corner_radius()
    }

    /// How far out from the axis a face is.
    fn face_out(&self, face: Face) -> f64 {
        match face {
            Face::Top | Face::Bottom => self.height / 2.0,
            Face::Side | Face::OtherSide => self.width / 2.0,
        }
    }

    /// The outside length round the section.
    pub fn perimeter(&self) -> f64 {
        let r = self.corner_radius();
        match self.shape {
            Shape::Round => std::f64::consts::PI * self.width,
            _ => 2.0 * (self.width - 2.0 * r) + 2.0 * (self.height - 2.0 * r) + std::f64::consts::TAU * r,
        }
    }
}

/// A number as the shop writes it: no trailing zeros.
pub fn fmt(v: f64) -> String {
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" { "0".into() } else { s }
}

// ---------------------------------------------------------------------------
// Faces and where a feature goes (TU1, TU4)
// ---------------------------------------------------------------------------

/// TU1: the four faces of square and rectangular tube, in the order they
/// come turning the bar: Top (+Z), Side (−Y, the face towards the person in
/// the starting view), Bottom (−Z), Other side (+Y).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Face {
    Top,
    Side,
    Bottom,
    OtherSide,
}

impl Face {
    pub const ALL: [Face; 4] = [Face::Top, Face::Side, Face::Bottom, Face::OtherSide];
    /// The face's name, normal, across and angle (below).
    fn info(self) -> (&'static str, V3, V3, f64) {
        match self {
            Face::Top => ("Top", [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 0.0),
            Face::Side => ("Side", [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], 90.0),
            Face::Bottom => ("Bottom", [0.0, 0.0, -1.0], [0.0, -1.0, 0.0], 180.0),
            Face::OtherSide => ("Other side", [0.0, 1.0, 0.0], [0.0, 0.0, -1.0], 270.0),
        }
    }
    pub fn name(self) -> &'static str {
        self.info().0
    }
    pub fn parse(s: &str) -> Result<Face, String> {
        match s.trim().to_lowercase().replace(['_', ' '], "-").as_str() {
            "top" => Ok(Face::Top),
            "side" => Ok(Face::Side),
            "bottom" => Ok(Face::Bottom),
            "other-side" | "otherside" | "other" => Ok(Face::OtherSide),
            o => Err(format!("face: '{o}' isn't one of top, side, bottom, other-side")),
        }
    }
    /// TU1: the face's outward normal.
    pub fn normal(self) -> V3 {
        self.info().1
    }
    /// TU4: "across" on the face: up the face seen from outside with the
    /// bar running left to right.
    pub fn across(self) -> V3 {
        self.info().2
    }
    /// TU1: the angle round the tube the face looks out at (0 top, 90 side,
    /// 180 bottom, 270 other side), the same angles a round tube uses.
    pub fn angle(self) -> f64 {
        self.info().3
    }
}

/// The outward normal at `angle` round the tube (TU1: 0 = +Z, 90 = −Y).
fn normal_at(angle_deg: f64) -> V3 {
    let a = angle_deg.to_radians();
    [0.0, -a.sin(), a.cos()]
}

/// Where a feature sits round the tube: on a face of square or rectangular
/// tube, or at an angle round a round one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum On {
    Face(Face),
    /// Degrees round the tube from the top (TU1).
    Around(f64),
}

impl On {
    pub fn label(&self) -> String {
        match self {
            On::Face(f) => f.name().to_string(),
            On::Around(a) => format!("{}° round", fmt(*a)),
        }
    }
}

// ---------------------------------------------------------------------------
// Features (TUB-6)
// ---------------------------------------------------------------------------

/// What a feature cuts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Hole { diameter: f64 },
    /// `length` end to end, `width` across; `angle` on the face, 0 = along
    /// the bar, counter-clockwise seen from outside (TU4).
    Slot { length: f64, width: f64, #[serde(default)] angle: f64 },
    /// `width` along the bar, `height` across, `corner` the radius of its corners.
    Rectangle { width: f64, height: f64, #[serde(default)] corner: f64 },
}

impl Kind {
    pub fn key(&self) -> &'static str {
        match self {
            Kind::Hole { .. } => "hole",
            Kind::Slot { .. } => "slot",
            Kind::Rectangle { .. } => "rectangle",
        }
    }
    /// "Ø12 hole", "40 × 10 slot at 30°", "30 × 20 rectangle R3".
    pub fn label(&self) -> String {
        match self {
            Kind::Hole { diameter } => format!("Ø{} hole", fmt(*diameter)),
            Kind::Slot { length, width, angle } => {
                let a = if *angle == 0.0 { String::new() } else { format!(" at {}°", fmt(*angle)) };
                format!("{} × {} slot{a}", fmt(*length), fmt(*width))
            }
            Kind::Rectangle { width, height, corner } => {
                let r = if *corner > 0.0 { format!(" R{}", fmt(*corner)) } else { String::new() };
                format!("{} × {} rectangle{r}", fmt(*width), fmt(*height))
            }
        }
    }

    /// TU10: sizes that can't be cut are refused, saying what to change.
    pub fn check(&self) -> Result<(), String> {
        match self {
            Kind::Hole { diameter } => {
                if !size_ok(*diameter) {
                    return Err(format!("A hole's diameter must be more than 0 mm (gave {}).", fmt(*diameter)));
                }
            }
            Kind::Slot { length, width, angle } => {
                if !size_ok(*length) || !size_ok(*width) {
                    return Err(format!("A slot's length and width must be more than 0 mm (gave {} × {}).", fmt(*length), fmt(*width)));
                }
                if length < width {
                    return Err(format!("A slot's length is end to end, so at least its width: {} is less than {}. Swap them, or turn the slot with angle=90.", fmt(*length), fmt(*width)));
                }
                if !angle.is_finite() {
                    return Err("The slot's angle must be a number of degrees.".into());
                }
            }
            Kind::Rectangle { width, height, corner } => {
                if !size_ok(*width) || !size_ok(*height) {
                    return Err(format!("A rectangle's width and height must be more than 0 mm (gave {} × {}).", fmt(*width), fmt(*height)));
                }
                if !corner.is_finite() || *corner < 0.0 {
                    return Err(format!("The rectangle's corner radius must be 0 mm or more (gave {}).", fmt(*corner)));
                }
                if *corner * 2.0 > width.min(*height) + 1e-9 {
                    return Err(format!("A {} mm corner radius doesn't fit a {} × {} rectangle: at most half its smaller side ({} mm).", fmt(*corner), fmt(*width), fmt(*height), fmt(width.min(*height) / 2.0)));
                }
            }
        }
        Ok(())
    }

    /// The outline round the feature's centre, in the face's own flat
    /// coordinates (u along the bar, v across), counter-clockwise seen from
    /// outside, first point repeated at the end (TU5). `tol`: how far a
    /// chord may stray from an arc.
    pub fn outline(&self, tol: f64) -> Vec<[f64; 2]> {
        let mut pts = match self {
            Kind::Hole { diameter } => arc([0.0, 0.0], diameter / 2.0, 0.0, 360.0, tol),
            Kind::Slot { length, width, angle } => {
                let (r, a) = (width / 2.0, (length - width) / 2.0);
                let mut p = vec![[-a, -r], [a, -r]];
                p.extend(arc([a, 0.0], r, -90.0, 90.0, tol).into_iter().skip(1));
                p.push([-a, r]);
                p.extend(arc([-a, 0.0], r, 90.0, 270.0, tol).into_iter().skip(1));
                let (s, c) = angle.to_radians().sin_cos();
                p.iter().map(|q| [q[0] * c - q[1] * s, q[0] * s + q[1] * c]).collect()
            }
            Kind::Rectangle { width, height, corner } => {
                let (hw, hh, r) = (width / 2.0, height / 2.0, *corner);
                if r <= 1e-9 {
                    vec![[hw, -hh], [hw, hh], [-hw, hh], [-hw, -hh], [hw, -hh]]
                } else {
                    let mut p = vec![];
                    for (c, a0) in [([hw - r, hh - r], 0.0), ([-hw + r, hh - r], 90.0), ([-hw + r, -hh + r], 180.0), ([hw - r, -hh + r], 270.0)] {
                        p.extend(arc(c, r, a0, a0 + 90.0, tol));
                    }
                    p.push(p[0]);
                    p
                }
            }
        };
        // Closed: the first point again at the end (exactly, where an arc
        // already came back to it).
        if let (Some(&f), Some(&l)) = (pts.first(), pts.last()) {
            if (f[0] - l[0]).hypot(f[1] - l[1]) < 1e-9 {
                *pts.last_mut().unwrap() = f;
            } else {
                pts.push(f);
            }
        }
        pts
    }

    /// How far the feature reaches from its centre: along the bar and across.
    pub fn reach(&self) -> (f64, f64) {
        match self {
            Kind::Hole { diameter } => (diameter / 2.0, diameter / 2.0),
            Kind::Slot { length, width, angle } => {
                let (s, c) = angle.to_radians().sin_cos();
                let a = (length - width) / 2.0;
                (a * c.abs() + width / 2.0, a * s.abs() + width / 2.0)
            }
            Kind::Rectangle { width, height, .. } => (width / 2.0, height / 2.0),
        }
    }
}

/// Points of an arc round `c` from `a0` to `a1` degrees (counter-clockwise),
/// both ends included, no chord further than `tol` from the arc.
fn arc(c: [f64; 2], r: f64, a0: f64, a1: f64, tol: f64) -> Vec<[f64; 2]> {
    let sweep = (a1 - a0).to_radians();
    let step = if r > tol { 2.0 * (1.0 - tol / r).clamp(-1.0, 1.0).acos() } else { sweep };
    let n = ((sweep.abs() / step.max(1e-6)).ceil() as usize).clamp(4, 720);
    (0..=n)
        .map(|i| {
            let a = a0.to_radians() + sweep * i as f64 / n as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

/// How far a drawn chord may stray from an arc of a feature, mm.
pub const TOL: f64 = 0.02;

/// A feature cut on a tube part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Feature {
    pub kind: Kind,
    pub on: On,
    /// TU4: from the part's left end to the feature's centre, along the bar.
    pub along: f64,
    /// TU4: from the face's centre line to the feature's centre, across the
    /// face (0 on a round tube: its angle places it).
    #[serde(default)]
    pub across: f64,
}

impl Feature {
    /// "Ø12 hole on Top at 150 along" (and across when not on the centre line).
    pub fn label(&self) -> String {
        let across = if self.across == 0.0 { String::new() } else { format!(", {} across", fmt(self.across)) };
        format!("{} on {} at {} along{across}", self.kind.label(), self.on.label(), fmt(self.along))
    }
}

/// How a part's end is cut (TUB-7): square, a mitre seen from the Top
/// and/or from the Side (TU19), and a bevel for a weld (TU20). All 0 is a
/// square end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct EndCut {
    /// TU19: the end turned seen from the Top, degrees; + makes the Side
    /// the short side at this end.
    pub top: f64,
    /// TU19: the end turned seen from the Side, degrees; + makes the Top
    /// the short side at this end.
    pub side: f64,
    /// TU20: the cut leaning back from the end's plane, degrees, so the
    /// outside is shorter than the inside (a weld's V).
    pub bevel: f64,
}

/// A job saved before mitres has "square" for each end.
impl<'de> Deserialize<'de> for EndCut {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<EndCut, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Saved {
            Name(String),
            Cut {
                #[serde(default)]
                top: f64,
                #[serde(default)]
                side: f64,
                #[serde(default)]
                bevel: f64,
            },
        }
        match Saved::deserialize(d)? {
            Saved::Name(n) if n == "square" => Ok(EndCut::default()),
            Saved::Name(n) => Err(serde::de::Error::custom(format!("'{n}' isn't an end cut this version knows (square, or top, side and bevel in degrees)"))),
            Saved::Cut { top, side, bevel } => Ok(EndCut { top, side, bevel }),
        }
    }
}

/// TU19: the steepest mitre, degrees, either way; TU20: the steepest bevel
/// (both estimates: what a tilting head reaches).
pub const MITRE_MAX: f64 = 60.0;
pub const BEVEL_MAX: f64 = 45.0;

impl EndCut {
    pub fn is_square(&self) -> bool {
        self.top == 0.0 && self.side == 0.0 && self.bevel == 0.0
    }

    /// "Square", "Mitre 30° seen from the Side", "Mitre 15° from the Top,
    /// 30° from the Side · bevel 30°".
    pub fn label(&self) -> String {
        let mitre = match (self.top != 0.0, self.side != 0.0) {
            (false, false) => "Square".to_string(),
            (true, false) => format!("Mitre {}° seen from the Top", fmt(self.top)),
            (false, true) => format!("Mitre {}° seen from the Side", fmt(self.side)),
            (true, true) => format!("Mitre {}° from the Top, {}° from the Side", fmt(self.top), fmt(self.side)),
        };
        if self.bevel == 0.0 { mitre } else { format!("{mitre} · bevel {}°", fmt(self.bevel)) }
    }

    /// The end as it can be cut, or why not (TU19, TU20).
    fn check(&self) -> Result<(), String> {
        for (v, what) in [(self.top, "top"), (self.side, "side")] {
            if !v.is_finite() || v.abs() > MITRE_MAX + 1e-9 {
                return Err(format!("A mitre's {what}= angle is between −{m}° and {m}° (gave {}): the head can't cut a steeper end.", fmt(v), m = fmt(MITRE_MAX)));
            }
        }
        if !self.bevel.is_finite() || self.bevel < 0.0 || self.bevel > BEVEL_MAX + 1e-9 {
            return Err(format!("A bevel is 0° to {}° (gave {}): 0 is no bevel.", fmt(BEVEL_MAX), fmt(self.bevel)));
        }
        // TU20: the bevel leans the head further over the mitre's slant;
        // together they stay under 90° or the head would be inside the tube.
        let mitre = self.top.to_radians().tan().hypot(self.side.to_radians().tan()).atan().to_degrees();
        if self.bevel > 0.0 && mitre + self.bevel >= 90.0 - 1e-9 {
            return Err(format!(
                "A {}° bevel on this end's {}° mitre would put the head inside the tube: keep the mitre and the bevel under 90° together.",
                fmt(self.bevel),
                fmt((mitre * 10.0).round() / 10.0)
            ));
        }
        Ok(())
    }
}

/// A part made on a section (TUB-3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TubePart {
    pub name: String,
    /// The material's id in the material list, as a sheet job's.
    pub material: usize,
    /// The material's name when the part was made, so a job from another
    /// Library can still say what it is.
    #[serde(default)]
    pub material_name: String,
    pub section: Section,
    /// End to end, along the bar (TU9).
    pub length: f64,
    pub qty: u32,
    /// The left end's cut and the right end's.
    #[serde(default)]
    pub ends: [EndCut; 2],
    #[serde(default)]
    pub features: Vec<Feature>,
}

impl TubePart {
    /// A new part with no features, both ends square. The length must be
    /// more than 0 (TU9).
    pub fn new(name: &str, material: usize, material_name: &str, section: Section, length: f64, qty: u32) -> Result<TubePart, String> {
        if !size_ok(length) {
            return Err(format!("The part's length must be more than 0 mm (gave {}).", fmt(length)));
        }
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the tube part a name.".into());
        }
        Ok(TubePart { name: name.into(), material, material_name: material_name.into(), section, length, qty, ends: [EndCut::default(); 2], features: vec![] })
    }

    /// Put a feature on the part (TU10): refused when its sizes can't be cut
    /// or it is placed the wrong way for the section. A face on a round tube
    /// is taken as its angle (TU1). Where it lands is for `problems` to say.
    pub fn add_feature(&mut self, f: Feature) -> Result<usize, String> {
        let f = self.fit(f)?;
        self.features.push(f);
        Ok(self.features.len() - 1)
    }

    /// TU17: change feature `k` (from 0) to `f`, with the same checks as a
    /// new one (TU10); it keeps its place in the cut order.
    pub fn change_feature(&mut self, k: usize, f: Feature) -> Result<(), String> {
        if k >= self.features.len() {
            return Err(no_feature(self));
        }
        self.features[k] = self.fit(f)?;
        Ok(())
    }

    /// TUB-7: cut the left end (or the right) this way. Refused when the
    /// angles can't be cut (TU19, TU20) or the two ends would meet inside
    /// the part (TU19: the length is to each end's long point).
    pub fn set_end(&mut self, right: bool, cut: EndCut) -> Result<(), String> {
        let mut ends = self.ends;
        ends[usize::from(right)] = cut;
        self.set_ends(ends)
    }

    /// Both ends at once (left, right), checked as a pair; neither changes
    /// when one is refused.
    pub fn set_ends(&mut self, ends: [EndCut; 2]) -> Result<(), String> {
        for e in ends {
            e.check()?;
        }
        let mut p = self.clone();
        p.ends = ends;
        if shortest(&p) <= 1e-6 {
            return Err(format!(
                "At {} mm long the two ends would meet inside the part: make the part longer or the mitres less steep.",
                fmt(self.length)
            ));
        }
        self.ends = ends;
        Ok(())
    }

    /// The feature as the part keeps it, or why it can't be cut (TU10, TU1).
    fn fit(&self, mut f: Feature) -> Result<Feature, String> {
        f.kind.check()?;
        if !f.along.is_finite() || !f.across.is_finite() {
            return Err("along and across must be numbers of mm.".into());
        }
        match (self.section.shape, f.on) {
            (Shape::Round, On::Face(face)) => f.on = On::Around(face.angle()),
            (Shape::Round, On::Around(a)) if !a.is_finite() => return Err("around must be a number of degrees.".into()),
            (Shape::Round, On::Around(a)) => f.on = On::Around(a.rem_euclid(360.0)),
            (_, On::Around(_)) => return Err(format!("A {} has faces: give face=top, side, bottom or other-side instead of an angle round it.", self.section.shape.name().to_lowercase())),
            _ => {}
        }
        if self.section.shape == Shape::Round && f.across != 0.0 {
            return Err("On a round tube the angle round it places a feature: give around=… (0 top, 90 side, 180 bottom, 270 other side) and leave across out.".into());
        }
        Ok(f)
    }

    /// The total cut length of the part's features, mm (the ends not yet).
    pub fn cut_length(&self) -> f64 {
        // + 0.0: a sum of nothing is -0.0.
        (0..self.features.len()).map(|k| path_length(&cut_path(self, k))).sum::<f64>() + 0.0
    }
}

// ---------------------------------------------------------------------------
// The job's tube parts
// ---------------------------------------------------------------------------

/// A name none of the job's tube parts has: "Tube 1", "Tube 2"…
pub fn next_name(parts: &[TubePart]) -> String {
    (1..).map(|n| format!("Tube {n}")).find(|n| !parts.iter().any(|p| p.name.eq_ignore_ascii_case(n))).unwrap_or_default()
}

/// Add a part to the job's tube parts; refused when another has its name
/// (TU11). Its place in the list, from 0.
pub fn add_part(parts: &mut Vec<TubePart>, p: TubePart) -> Result<usize, String> {
    if parts.iter().any(|q| q.name.eq_ignore_ascii_case(&p.name)) {
        return Err(format!("The job already has a tube part named '{}': give another name (name=…), e.g. '{}'.", p.name, next_name(parts)));
    }
    parts.push(p);
    Ok(parts.len() - 1)
}

/// A tube part by its number from 1 (as listed) or its name, any case.
pub fn find_part(parts: &[TubePart], key: &str) -> Result<usize, String> {
    let key = key.trim().trim_matches('"');
    if parts.is_empty() {
        return Err("The job has no tube parts yet: add one with tube-add.".into());
    }
    if let Some(i) = parts.iter().position(|p| p.name.eq_ignore_ascii_case(key)) {
        return Ok(i);
    }
    match key.parse::<usize>() {
        Ok(n) if (1..=parts.len()).contains(&n) => Ok(n - 1),
        _ => Err(format!(
            "There's no tube part '{key}': give its number (1 to {}) or its name ({}).",
            parts.len(),
            parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// Take feature `k` (from 0) off the part.
pub fn remove_feature(part: &mut TubePart, k: usize) -> Result<Feature, String> {
    if k >= part.features.len() {
        return Err(no_feature(part));
    }
    Ok(part.features.remove(k))
}

/// Why a feature number names none of the part's.
pub fn no_feature(part: &TubePart) -> String {
    match part.features.len() {
        0 => format!("'{}' has no features.", part.name),
        n => format!("'{}' has features 1 to {n}: give one of them.", part.name),
    }
}

/// TU13: move feature `k` to place `to` in the cut order (both from 0); the
/// others keep their order and are numbered again.
pub fn move_feature(part: &mut TubePart, k: usize, to: usize) -> Result<(), String> {
    let n = part.features.len();
    if k >= n {
        return Err(no_feature(part));
    }
    if to >= n {
        return Err(format!("'{}' has {n} features: its place in the cut order is 1 to {n}.", part.name));
    }
    let f = part.features.remove(k);
    part.features.insert(to, f);
    Ok(())
}

// ---------------------------------------------------------------------------
// Cut paths (TU5)
// ---------------------------------------------------------------------------

/// One point of a cut path: on the outer skin, the skin's outward normal
/// there, and the tool's direction (from the point towards the head).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutPoint {
    pub p: V3,
    pub normal: V3,
    pub tool: V3,
}

/// A point of a feature's own flat coordinates (u along, v across, from its
/// centre) on the outer skin, with the outward normal there.
fn place(s: &Section, f: &Feature, uv: [f64; 2]) -> (V3, V3) {
    let x = f.along + uv[0];
    match f.on {
        On::Face(face) => {
            let n = face.normal();
            let half = s.face_out(face);
            let p = add(add([x, 0.0, 0.0], mul(n, half)), mul(face.across(), f.across + uv[1]));
            (p, n)
        }
        On::Around(a) => {
            // TU4: across runs the other way to the angle (seen from outside).
            let r = s.width / 2.0;
            let phi = a - (f.across + uv[1]) / r * 180.0 / std::f64::consts::PI;
            let n = normal_at(phi);
            (add([x, 0.0, 0.0], mul(n, r)), n)
        }
    }
}

/// The outline's points, with straight runs split on a round tube so the
/// path follows the curve between its points.
fn outline_for(s: &Section, f: &Feature) -> Vec<[f64; 2]> {
    let pts = f.kind.outline(TOL);
    if !matches!(f.on, On::Around(_)) {
        return pts;
    }
    // Chords no further than TOL from the surface: a step of at most this.
    let r = s.width / 2.0;
    let step = (8.0 * r * TOL).sqrt().max(0.2);
    let mut out = vec![];
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let l = (b[0] - a[0]).hypot(b[1] - a[1]);
        let n = ((l / step).ceil() as usize).max(1);
        for i in 0..n {
            let t = i as f64 / n as f64;
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    if let Some(&l) = pts.last() {
        out.push(l);
    }
    out
}

/// TU5: feature `k`'s cut path on the outer skin, closed (the first point
/// again at the end), counter-clockwise seen from outside. Every point
/// carries the outward normal and the tool's direction, the normal for a
/// cut square to the face.
pub fn cut_path(part: &TubePart, k: usize) -> Vec<CutPoint> {
    let Some(f) = part.features.get(k) else { return vec![] };
    outline_for(&part.section, f)
        .into_iter()
        .map(|uv| {
            let (p, n) = place(&part.section, f, uv);
            CutPoint { p, normal: n, tool: n }
        })
        .collect()
}

/// The length of a path, mm.
pub fn path_length(path: &[CutPoint]) -> f64 {
    path.windows(2).map(|w| dist(w[0].p, w[1].p)).sum()
}

/// The point `frac` (0 … 1) of the way along a path by its length.
pub fn point_along(path: &[CutPoint], frac: f64) -> Option<CutPoint> {
    let first = *path.first()?;
    let mut left = path_length(path) * frac.clamp(0.0, 1.0);
    for w in path.windows(2) {
        let l = dist(w[0].p, w[1].p);
        if left <= l && l > 0.0 {
            let t = left / l;
            let mix = |a: V3, b: V3| add(mul(a, 1.0 - t), mul(b, t));
            return Some(CutPoint { p: mix(w[0].p, w[1].p), normal: norm(mix(w[0].normal, w[1].normal)), tool: norm(mix(w[0].tool, w[1].tool)) });
        }
        left -= l;
    }
    Some(*path.last().unwrap_or(&first))
}

/// The part of a path from its start to `frac` (0 … 1) of the way along it.
pub fn path_until(path: &[CutPoint], frac: f64) -> Vec<CutPoint> {
    let Some(end) = point_along(path, frac) else { return vec![] };
    let mut left = path_length(path) * frac.clamp(0.0, 1.0);
    let mut out = vec![path[0]];
    for w in path.windows(2) {
        let l = dist(w[0].p, w[1].p);
        if left < l {
            break;
        }
        left -= l;
        out.push(w[1]);
    }
    out.push(end);
    out
}

// ---------------------------------------------------------------------------
// End cuts and the cutting run (TU14, TU15, TU16)
// ---------------------------------------------------------------------------

/// TU19: an end's plane as x = c + ky·y + kz·z: its slopes across (Y)
/// and up (Z).
fn end_slopes(e: EndCut, right: bool) -> (f64, f64) {
    let (ky, kz) = (e.top.to_radians().tan(), -e.side.to_radians().tan());
    if right { (ky, kz) } else { (-ky, -kz) }
}

/// How far ky·y + kz·z reaches round the section's outer skin, either way.
fn slope_reach(s: &Section, ky: f64, kz: f64) -> f64 {
    let r = s.corner_radius();
    (s.width / 2.0 - r) * ky.abs() + (s.height / 2.0 - r) * kz.abs() + r * ky.hypot(kz)
}

/// TU19: where an end's plane crosses the bar at (y, z), as x: the left
/// end's long point is at 0, the right end's at the part's length.
pub fn end_x(part: &TubePart, right: bool, y: f64, z: f64) -> f64 {
    let (ky, kz) = end_slopes(part.ends[usize::from(right)], right);
    let reach = slope_reach(&part.section, ky, kz);
    let c = if right { part.length - reach } else { reach };
    c + ky * y + kz * z
}

/// An end's plane's outward normal (−X at the left end, +X at the right
/// on a square end).
pub fn end_normal(part: &TubePart, right: bool) -> V3 {
    let (ky, kz) = end_slopes(part.ends[usize::from(right)], right);
    let n = norm([1.0, -ky, -kz]);
    if right { n } else { mul(n, -1.0) }
}

/// The part at its shortest along the bar, from one end's plane to the
/// other's round the outer skin.
pub fn shortest(part: &TubePart) -> f64 {
    let s = &part.section;
    let (l, r) = (end_slopes(part.ends[0], false), end_slopes(part.ends[1], true));
    let (cl, cr) = (slope_reach(s, l.0, l.1), part.length - slope_reach(s, r.0, r.1));
    cr - cl - slope_reach(s, r.0 - l.0, r.1 - l.1)
}

/// TU19, TU20: the tool's direction at a point of an end's cut with the
/// skin's outward normal `n`: in the end's plane, square to the cut's edge
/// (a mitre's cut face is the plane), then leant back over the part by the
/// bevel.
fn end_tool(part: &TubePart, right: bool, n: V3) -> V3 {
    if part.ends[usize::from(right)].is_square() {
        return n;
    }
    let e = end_normal(part, right);
    let t0 = norm(sub(n, mul(e, dot(n, e))));
    let b = part.ends[usize::from(right)].bevel.to_radians();
    norm(sub(mul(t0, b.cos()), mul(e, b.sin())))
}

/// TU14, TU19, TU20: an end's cut round the outer skin, at the left end or
/// the right: from the middle of Top (0° on a round tube) round the way
/// TU1's angle runs (Top, Side, Bottom, Other side) and back, closed, on
/// the end's plane, the tool as `end_tool` (square to the skin on a square
/// end).
pub fn end_path(part: &TubePart, right: bool) -> Vec<CutPoint> {
    let s = &part.section;
    let (hw, hh) = (s.width / 2.0, s.height / 2.0);
    let r = if s.shape == Shape::Round { hw } else { s.corner_radius() };
    // Each corner's centre, in the order the angle runs: at 0° the normal
    // is +Z, at 90° −Y (TU1).
    let (cy, cz) = (hw - r, hh - r);
    let corners = [[-cy, cz], [-cy, -cz], [cy, -cz], [cy, cz]];
    // Steps no further than TOL from the arc.
    let n = if r > TOL { ((std::f64::consts::FRAC_PI_2 / (2.0 * (1.0 - TOL / r).acos())).ceil() as usize).max(1) } else { 1 };
    let point = |yz: [f64; 2], a: f64| {
        let nm = [0.0, -a.sin(), a.cos()];
        CutPoint { p: [end_x(part, right, yz[0], yz[1]), yz[0], yz[1]], normal: nm, tool: end_tool(part, right, nm) }
    };
    let mut out = vec![point([0.0, hh], 0.0)];
    for (i, c) in corners.iter().enumerate() {
        for j in 0..=n {
            let a = (90.0 * i as f64 + 90.0 * j as f64 / n as f64).to_radians();
            out.push(point([c[0] - r * a.sin(), c[1] + r * a.cos()], a));
        }
    }
    out.push(point([0.0, hh], 0.0));
    out.dedup_by(|b, a| dist(a.p, b.p) < 1e-9 && dist(a.normal, b.normal) < 1e-9);
    out
}

/// TU15: the cutting run's speeds, the same for every part until the
/// technology tables (TUB-12): cutting, mm/s; a move between cuts, mm/s;
/// a pierce, s; and how far the head keeps clear of the tube on a move, mm.
pub const RUN_CUT: f64 = 50.0;
pub const RUN_MOVE: f64 = 400.0;
pub const RUN_PIERCE: f64 = 0.5;
pub const RUN_LIFT: f64 = 8.0;

/// One cut of the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    /// The part's left end (TU14).
    Start,
    /// A feature, from 0.
    Feature(usize),
    /// The part's right end, cut off the bar last (TU14).
    Separation,
}

impl Cut {
    pub fn name(self, part: &TubePart) -> String {
        match self {
            Cut::Start => "Start cut".into(),
            Cut::Separation => "Separation cut".into(),
            Cut::Feature(k) => match part.features.get(k) {
                Some(f) => format!("Feature {} ({})", k + 1, f.kind.label()),
                None => format!("Feature {}", k + 1),
            },
        }
    }
}

/// A cut of the run with its path and its times, s from the run's start.
#[derive(Clone, Debug)]
pub struct RunCut {
    pub cut: Cut,
    pub path: Vec<CutPoint>,
    pub length: f64,
    /// When the head is over its first point and pierces.
    pub pierce: f64,
    /// When the cut starts moving round the path, and when it is done.
    pub start: f64,
    pub end: f64,
}

/// TU13, TU14, TU15: the part's cuts in the order they are made — the
/// start cut, the features in their order, the separation cut — with the
/// moves between them.
#[derive(Clone, Debug, Default)]
pub struct Run {
    pub cuts: Vec<RunCut>,
    pub total: f64,
}

/// What the head is doing at a moment of the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    Piercing,
    Cutting,
    /// Moving to the next cut, lifted, while the tube turns.
    Moving,
    Done,
}

/// The run at a moment.
#[derive(Clone, Copy, Debug)]
pub struct RunAt {
    /// The cut being made, or the one the head is moving to (from 0); the
    /// last once the run is done.
    pub cut: usize,
    pub doing: Doing,
    /// How far along that cut's path, 0 … 1.
    pub along: f64,
    /// Where the head is (on a move: lifted clear) and the way it points,
    /// from the tube out to the head.
    pub head: V3,
    pub axis: V3,
    /// The skin's outward normal at the point cut (on a move: turning from
    /// one cut's to the next's).
    pub normal: V3,
    /// TU16: how far the tube is turned about its axis (degrees, about +X)
    /// so the head is straight above the point it cuts.
    pub roll: f64,
}

impl Run {
    /// How many cuts are done by `t`.
    pub fn done(&self, t: f64) -> usize {
        self.cuts.iter().take_while(|c| c.end <= t).count()
    }
    /// Is feature `k`'s cut done by `t` (its cut-out open)?
    pub fn feature_done(&self, k: usize, t: f64) -> bool {
        self.cuts.iter().any(|c| c.cut == Cut::Feature(k) && c.end <= t)
    }
    /// The run at `t` seconds (clamped to the run); None for a run with no cuts.
    pub fn at(&self, s: &Section, t: f64) -> Option<RunAt> {
        let last = self.cuts.last()?;
        let t = t.clamp(0.0, self.total);
        let i = self.cuts.iter().position(|c| t < c.end).unwrap_or(self.cuts.len() - 1);
        let c = &self.cuts[i];
        let (doing, along, at) = if t >= last.end {
            (Doing::Done, 1.0, *c.path.last()?)
        } else if i > 0 && t < c.pierce {
            // On the move from the cut before.
            let prev = self.cuts[i - 1].path.last()?;
            let k = (t - self.cuts[i - 1].end) / (c.pierce - self.cuts[i - 1].end).max(1e-9);
            let (p, n) = move_at(s, (prev.p, prev.tool), (c.path[0].p, c.path[0].tool), k);
            let (_, normal) = move_at(s, (prev.p, prev.normal), (c.path[0].p, c.path[0].normal), k);
            return Some(RunAt { cut: i, doing: Doing::Moving, along: 0.0, head: p, axis: n, normal, roll: roll_for(n) });
        } else if t < c.start {
            (Doing::Piercing, 0.0, c.path[0])
        } else {
            let f = (t - c.start) / (c.end - c.start).max(1e-9);
            (Doing::Cutting, f, point_along(&c.path, f)?)
        };
        Some(RunAt { cut: i, doing, along, head: at.p, axis: at.tool, normal: at.normal, roll: roll_for(at.tool) })
    }
}

/// TU16: the turn about +X (degrees, −180 … 180) that brings `axis` to
/// straight up.
pub fn roll_for(axis: V3) -> f64 {
    let a = 90.0 - axis[2].atan2(axis[1]).to_degrees();
    (a + 180.0).rem_euclid(360.0) - 180.0
}

/// TU15: where the head is on a move from the end of one cut (a: point and
/// tool) to the start of the next (b), `t` 0 … 1: straight along the bar
/// while the tube turns the shorter way round, lifted clear of the tube,
/// most in the middle of the move.
fn move_at(s: &Section, a: (V3, V3), b: (V3, V3), t: f64) -> (V3, V3) {
    use std::f64::consts::{PI, TAU};
    let ang = |v: V3| v[2].atan2(v[1]);
    let wrap = |d: f64| (d + PI).rem_euclid(TAU) - PI;
    let turn = wrap(ang(b.0) - ang(a.0));
    let th = ang(a.0) + turn * t;
    let (ra, rb) = (a.0[1].hypot(a.0[2]), b.0[1].hypot(b.0[2]));
    // Round a corner, out past the tube's corners first.
    let outer = if s.shape == Shape::Round { s.width / 2.0 } else { (s.width / 2.0).hypot(s.height / 2.0) };
    let lift = RUN_LIFT + if turn.abs() > 1e-6 { (outer - ra.min(rb)).max(0.0) } else { 0.0 };
    let r = ra + (rb - ra) * t + lift * (PI * t).sin();
    let p = [a.0[0] + (b.0[0] - a.0[0]) * t, r * th.cos(), r * th.sin()];
    // The tool turns with the tube (the same way round as the point, so
    // the head stays on the head's side) and tilts from one cut's lean to
    // the next's.
    let rel = |p: (V3, V3)| wrap(ang(p.1) - ang(p.0));
    let phi = th + rel(a) + wrap(rel(b) - rel(a)) * t;
    let (la, lb) = (a.1[1].hypot(a.1[2]), b.1[1].hypot(b.1[2]));
    let l = la + (lb - la) * t;
    (p, norm([a.1[0] + (b.1[0] - a.1[0]) * t, l * phi.cos(), l * phi.sin()]))
}

/// The length of a move (TU15), mm.
fn move_length(s: &Section, a: (V3, V3), b: (V3, V3)) -> f64 {
    let pts: Vec<V3> = (0..=24).map(|i| move_at(s, a, b, i as f64 / 24.0).0).collect();
    pts.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// TU13–TU15: the part's cutting run.
pub fn run(part: &TubePart) -> Run {
    let s = &part.section;
    let order = std::iter::once(Cut::Start).chain((0..part.features.len()).map(Cut::Feature)).chain(std::iter::once(Cut::Separation));
    let mut out = Run::default();
    let mut t = 0.0;
    let mut prev: Option<CutPoint> = None;
    for cut in order {
        let path = match cut {
            Cut::Start => end_path(part, false),
            Cut::Separation => end_path(part, true),
            Cut::Feature(k) => cut_path(part, k),
        };
        let (Some(&first), Some(&last)) = (path.first(), path.last()) else { continue };
        if let Some(a) = prev {
            t += move_length(s, (a.p, a.tool), (first.p, first.tool)) / RUN_MOVE;
        }
        let pierce = t;
        t += RUN_PIERCE;
        let start = t;
        let length = path_length(&path);
        t += length / RUN_CUT;
        prev = Some(last);
        out.cuts.push(RunCut { cut, path, length, pierce, start, end: t });
    }
    out.total = t;
    out
}

/// Where a point on the outer skin (with the skin's outward normal) lies
/// on the faces laid out flat (`unrolled`): the band (from 0) and [along,
/// across it]. A point on a corner goes to the face its normal leans to.
pub fn flat_at(part: &TubePart, p: V3, n: V3) -> (usize, [f64; 2]) {
    let s = &part.section;
    if s.shape == Shape::Round {
        let a = (-n[1]).atan2(n[2]).rem_euclid(std::f64::consts::TAU);
        return (0, [p[0], a * s.width / 2.0]);
    }
    let (i, face) = Face::ALL.iter().enumerate().max_by(|a, b| dot(n, a.1.normal()).total_cmp(&dot(n, b.1.normal()))).unwrap_or((0, &Face::Top));
    let half = s.flat_half(*face);
    (i, [p[0], dot(p, face.across()).clamp(-half, half)])
}

// ---------------------------------------------------------------------------
// Checks (TU6, TU7, TU8)
// ---------------------------------------------------------------------------

/// Something wrong with where a feature is.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    /// The feature, from 0.
    pub feature: usize,
    pub rule: &'static str,
    pub text: String,
}

/// TU7: the least a feature keeps from each end of the part: the wall
/// thickness, and never under this (an estimate).
pub const END_WEB_MIN: f64 = 1.0;

pub fn end_web(s: &Section) -> f64 {
    s.wall.max(END_WEB_MIN)
}

/// A feature's outline laid out flat on its face, in mm: x along the bar,
/// y across the face from its centre line (on a round tube: round the tube,
/// from the top, the way the angle runs).
fn flat_outline(s: &Section, f: &Feature) -> Vec<[f64; 2]> {
    let pts = f.kind.outline(TOL);
    match f.on {
        On::Face(_) => pts.iter().map(|q| [f.along + q[0], f.across + q[1]]).collect(),
        On::Around(a) => {
            let r = s.width / 2.0;
            let s0 = a.to_radians() * r;
            pts.iter().map(|q| [f.along + q[0], s0 - (f.across + q[1])]).collect()
        }
    }
}

/// Every problem with where the part's features are, feature by feature
/// in the order they were added.
pub fn problems(part: &TubePart) -> Vec<Problem> {
    let s = &part.section;
    let mut out = vec![];
    let flats: Vec<Vec<[f64; 2]>> = part.features.iter().map(|f| flat_outline(s, f)).collect();
    let web = end_web(s);
    for (k, f) in part.features.iter().enumerate() {
        let name = format!("Feature {} ({})", k + 1, f.kind.label());
        let pts = &flats[k];
        let (ru, rv) = f.kind.reach();
        // TU6: on the flat of its face.
        match f.on {
            On::Face(face) => {
                let half = s.flat_half(face);
                let reach = f.across.abs() + rv;
                if reach > half + 1e-6 {
                    out.push(Problem {
                        feature: k,
                        rule: "TU6",
                        text: format!(
                            "{name} reaches {} mm into the corner radius of {}: keep it within {} mm of the face's centre line (move it across or make it smaller).",
                            fmt(reach - half),
                            face.name(),
                            fmt(half)
                        ),
                    });
                }
            }
            On::Around(_) => {
                if 2.0 * rv >= s.perimeter() - 1e-6 {
                    out.push(Problem { feature: k, rule: "TU6", text: format!("{name} goes all the way round the tube: make it smaller across.") });
                }
            }
        }
        // TU7: inside the length, the wall's width from each end; from a
        // mitred end, measured along the bar to its plane (TU19).
        let path = cut_path(part, k);
        // The clearance, and as it is said.
        let gap = |right: bool| {
            let e = part.ends[usize::from(right)];
            if e.top == 0.0 && e.side == 0.0 {
                let g = if right { part.length - (f.along + ru) } else { f.along - ru };
                return (g, g);
            }
            let d = |c: &CutPoint| if right { end_x(part, true, c.p[1], c.p[2]) - c.p[0] } else { c.p[0] - end_x(part, false, c.p[1], c.p[2]) };
            let g = path.iter().map(d).fold(f64::MAX, f64::min);
            // Said to 0.1 mm, rounded down: the path's chords stray up to
            // TOL from its arcs, never closer to the end than they are.
            (g, (g * 10.0 + 1e-6).floor() / 10.0)
        };
        for (right, end) in [(false, "left"), (true, "right")] {
            let (g, said) = gap(right);
            if g < web - 1e-6 {
                let at = if said < 0.0 { format!("runs {} mm past the {end} end", fmt(-said)) } else { format!("is {} mm from the {end} end", fmt(said)) };
                out.push(Problem { feature: k, rule: "TU7", text: format!("{name} {at}: keep at least {} mm (the wall) from an end; move it along.", fmt(web)) });
            }
        }
        // TU8: not over an earlier feature on the same face.
        for j in 0..k {
            let g = &part.features[j];
            let other = match (f.on, g.on) {
                (On::Face(a), On::Face(b)) if a == b => flats[j].clone(),
                (On::Around(_), On::Around(_)) => {
                    // The same place one turn on or back counts too.
                    let c = s.perimeter();
                    let mid = |p: &[[f64; 2]]| p.iter().map(|q| q[1]).sum::<f64>() / p.len().max(1) as f64;
                    let shift = ((mid(pts) - mid(&flats[j])) / c).round() * c;
                    flats[j].iter().map(|q| [q[0], q[1] + shift]).collect()
                }
                _ => continue,
            };
            if overlap(pts, &other) {
                out.push(Problem { feature: k, rule: "TU8", text: format!("{name} overlaps feature {} ({}): move one of them.", j + 1, g.kind.label()) });
            }
        }
    }
    out
}

/// Two closed outlines touch or overlap: their edges cross, or one is
/// inside the other.
fn overlap(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    let bb = |p: &[[f64; 2]]| p.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |m, q| [m[0].min(q[0]), m[1].min(q[1]), m[2].max(q[0]), m[3].max(q[1])]);
    let (ba, bbx) = (bb(a), bb(b));
    if ba[2] < bbx[0] || bbx[2] < ba[0] || ba[3] < bbx[1] || bbx[3] < ba[1] {
        return false;
    }
    for e in a.windows(2) {
        for g in b.windows(2) {
            if segments_meet(e[0], e[1], g[0], g[1]) {
                return true;
            }
        }
    }
    a.first().is_some_and(|&p| inside(p, b)) || b.first().is_some_and(|&p| inside(p, a))
}

fn segments_meet(p: [f64; 2], q: [f64; 2], r: [f64; 2], s: [f64; 2]) -> bool {
    let o = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let (d1, d2, d3, d4) = (o(r, s, p), o(r, s, q), o(p, q, r), o(p, q, s));
    if ((d1 > 0.0) != (d2 > 0.0) || d1 == 0.0 || d2 == 0.0) && ((d3 > 0.0) != (d4 > 0.0) || d3 == 0.0 || d4 == 0.0) {
        // Collinear pieces only meet when they share some length.
        if d1 == 0.0 && d2 == 0.0 {
            let on = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| c[0] >= a[0].min(b[0]) && c[0] <= a[0].max(b[0]) && c[1] >= a[1].min(b[1]) && c[1] <= a[1].max(b[1]);
            return on(p, q, r) || on(p, q, s) || on(r, s, p) || on(r, s, q);
        }
        return true;
    }
    false
}

fn inside(p: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let mut c = false;
    for w in poly.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            c = !c;
        }
    }
    c
}

// ---------------------------------------------------------------------------
// The solid as triangles (TUB-4)
// ---------------------------------------------------------------------------

/// Which surface a triangle is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skin {
    Outer,
    Inner,
    End,
    /// A feature's cut-out, drawn over the outer skin.
    Hole,
}

/// A triangle of the solid with its outward normal (on the inner skin: the
/// normal points into the bore, the way that surface faces).
#[derive(Clone, Copy, Debug)]
pub struct Tri {
    pub p: [V3; 3],
    pub n: V3,
    pub skin: Skin,
    /// The feature a Hole triangle belongs to.
    pub feature: usize,
}

/// One point round a section's outline: (y, z) and its outward normal.
fn ring(s: &Section, inner: bool) -> Vec<([f64; 2], [f64; 2])> {
    let t = if inner { s.wall } else { 0.0 };
    let (hw, hh) = (s.width / 2.0 - t, s.height / 2.0 - t);
    if s.shape == Shape::Round {
        let n = 72;
        return (0..n)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / n as f64;
                ([hw * a.cos(), hw * a.sin()], [a.cos(), a.sin()])
            })
            .collect();
    }
    let r = if inner { s.inner_corner() } else { s.corner_radius() };
    let k = 8;
    let mut out = vec![];
    for (c, a0) in [([hw - r, hh - r], 0.0f64), ([-(hw - r), hh - r], 90.0), ([-(hw - r), -(hh - r)], 180.0), ([hw - r, -(hh - r)], 270.0)] {
        for i in 0..=k {
            let a = (a0 + 90.0 * i as f64 / k as f64).to_radians();
            out.push(([c[0] + r * a.cos(), c[1] + r * a.sin()], [a.cos(), a.sin()]));
        }
    }
    out
}

/// The solid: outer skin, inner skin and the two end faces, then each
/// feature's cut-out (Hole) lying on the outer skin.
pub fn mesh(part: &TubePart) -> Vec<Tri> {
    let s = &part.section;
    let (outer, inner) = (ring(s, false), ring(s, true));
    // Where each end crosses the outline at point `i` (TU19); on the inner
    // skin, the wall's depth in, on the face the head cuts: through the
    // outer edge, along the edge and the tool (TU20).
    let x_at = |i: usize, right: bool, inside: bool| {
        let (q, nq) = outer[i];
        let x = end_x(part, right, q[0], q[1]);
        if !inside {
            return x;
        }
        // No bevel: the cut face is the end's plane.
        if part.ends[usize::from(right)].bevel == 0.0 {
            return end_x(part, right, inner[i].0[0], inner[i].0[1]);
        }
        let (ky, kz) = end_slopes(part.ends[usize::from(right)], right);
        let along = [ky * -nq[1] + kz * nq[0], -nq[1], nq[0]];
        let m = cross(along, end_tool(part, right, [0.0, nq[0], nq[1]]));
        if m[0].abs() < 1e-12 {
            return x;
        }
        x + s.wall * (m[1] * nq[0] + m[2] * nq[1]) / m[0]
    };
    let at = |x: f64, q: [f64; 2]| [x, q[0], q[1]];
    let mut out = vec![];
    let n = outer.len();
    let ends = [end_normal(part, false), end_normal(part, true)];
    for i in 0..n {
        let j = (i + 1) % n;
        for (rg, skin, flip, inside) in [(&outer, Skin::Outer, 1.0, false), (&inner, Skin::Inner, -1.0, true)] {
            let (a, b) = (rg[i], rg[j]);
            let nm = norm([0.0, (a.1[0] + b.1[0]) * flip, (a.1[1] + b.1[1]) * flip]);
            let (p0, p1) = (at(x_at(i, false, inside), a.0), at(x_at(j, false, inside), b.0));
            let (p2, p3) = (at(x_at(j, true, inside), b.0), at(x_at(i, true, inside), a.0));
            out.push(Tri { p: [p0, p1, p2], n: nm, skin, feature: 0 });
            out.push(Tri { p: [p0, p2, p3], n: nm, skin, feature: 0 });
        }
        // The end faces: the ring between the outer and inner outline, on
        // the end's plane (leaning by a bevel).
        for right in [false, true] {
            let (o0, o1) = (at(x_at(i, right, false), outer[i].0), at(x_at(j, right, false), outer[j].0));
            let (i0, i1) = (at(x_at(i, right, true), inner[i].0), at(x_at(j, right, true), inner[j].0));
            let e = ends[usize::from(right)];
            for p in [[o0, o1, i1], [o0, i1, i0]] {
                let c = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                let nm = if dot(c, c) < 1e-18 { e } else if dot(c, e) < 0.0 { norm(mul(c, -1.0)) } else { norm(c) };
                out.push(Tri { p, n: nm, skin: Skin::End, feature: 0 });
            }
        }
    }
    for (k, f) in part.features.iter().enumerate() {
        let pts = outline_for(s, f);
        let (c, _) = place(s, f, [0.0, 0.0]);
        for w in pts.windows(2) {
            let (a, na) = place(s, f, w[0]);
            let (b, nb) = place(s, f, w[1]);
            out.push(Tri { p: [c, a, b], n: norm(add(na, nb)), skin: Skin::Hole, feature: k });
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Looking at it: a view direction, and the solid projected for drawing
// ---------------------------------------------------------------------------

/// Where the solid is looked at from. `yaw` turns the eye round the
/// vertical (0: looking at the Side face; more: from further left), `pitch`
/// raises it (0: level; 90: from straight above). `roll` is how far the
/// tube itself is turned about its axis, degrees about +X (TU16): the eye
/// stays, the part turns under it. `slide` is how far the chuck has fed
/// the tube along the machine (TU21): the part's x that stands at the
/// head; 0 with the run off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
    pub slide: f64,
}

impl Default for Camera {
    /// The starting view: the left end, the Top and the Side in sight.
    fn default() -> Camera {
        Camera { yaw: 28.0, pitch: 30.0, roll: 0.0, slide: 0.0 }
    }
}

impl Camera {
    /// Right, up and towards the eye, in the part's own frame.
    fn basis(&self) -> (V3, V3, V3) {
        let (y, p) = (self.yaw.to_radians(), self.pitch.clamp(-89.9, 89.9).to_radians());
        let e = [-y.sin() * p.cos(), -y.cos() * p.cos(), p.sin()];
        let r = [y.cos(), -y.sin(), 0.0];
        // The part turned by roll seen from the eye is the eye turned back
        // by roll seen from the part.
        (self.unturn(r), self.unturn(cross(e, r)), self.unturn(e))
    }
    /// A point on the drawing (x right, y up) and how near the eye it is.
    pub fn project(&self, p: V3) -> [f64; 3] {
        let (r, u, e) = self.basis();
        let p = [p[0] - self.slide, p[1], p[2]];
        [dot(p, r), dot(p, u), dot(p, e)]
    }
    /// A point fixed in the machine (TU21: x along the machine from the
    /// head, y and z as the part's before it turns) in the part's frame,
    /// so it is drawn with the part.
    pub fn from_machine(&self, m: V3) -> V3 {
        let v = self.unturn(m);
        [v[0] + self.slide, v[1], v[2]]
    }
    /// A direction fixed in the machine, in the part's frame.
    fn unturn(&self, v: V3) -> V3 {
        let (c, s) = (self.roll.to_radians().cos(), self.roll.to_radians().sin());
        [v[0], v[1] * c + v[2] * s, -v[1] * s + v[2] * c]
    }
    /// A surface with this normal faces the eye.
    pub fn sees(&self, n: V3) -> bool {
        dot(n, self.basis().2) > 1e-9
    }
    /// How lit a surface with this normal is, 0 … 1: one light above, left
    /// of and in front of the eye.
    pub fn light(&self, n: V3) -> f64 {
        let (r, u, e) = self.basis();
        let l = norm(add(add(mul(r, -0.45), mul(u, 0.75)), mul(e, 0.6)));
        0.45 + 0.55 * dot(n, l).max(0.0)
    }
}

/// A triangle on the drawing.
#[derive(Clone, Debug)]
pub struct Flat {
    pub pts: [[f64; 2]; 3],
    pub light: f64,
    pub skin: Skin,
    pub feature: usize,
}

/// A feature's cut path on the drawing: the runs of it that face the eye.
#[derive(Clone, Debug)]
pub struct PathRun {
    pub feature: usize,
    pub pts: Vec<[f64; 2]>,
}

/// The solid as drawn from a camera: triangles in the order to paint them
/// (each surface back to front, the far inside first, holes last), the cut
/// paths over them, and the face names where their faces can be seen.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub tris: Vec<Flat>,
    pub paths: Vec<PathRun>,
    pub labels: Vec<([f64; 2], String)>,
    /// The drawing's extent (every point of the solid).
    pub min: [f64; 2],
    pub max: [f64; 2],
}

/// The stretches of `path` that face the eye, on the drawing: a step is seen
/// when the sum of its two ends' normals faces it (`unit`: made a unit
/// vector first).
pub fn seen_runs(cam: &Camera, path: &[CutPoint], unit: bool) -> Vec<Vec<[f64; 2]>> {
    let (mut runs, mut run) = (vec![], vec![]);
    for w in path.windows(2) {
        let n = add(w[0].normal, w[1].normal);
        if cam.sees(if unit { norm(n) } else { n }) {
            if run.is_empty() {
                let q = cam.project(w[0].p);
                run.push([q[0], q[1]]);
            }
            let q = cam.project(w[1].p);
            run.push([q[0], q[1]]);
        } else if !run.is_empty() {
            runs.push(std::mem::take(&mut run));
        }
    }
    if !run.is_empty() {
        runs.push(run);
    }
    runs
}

/// The part seen from `cam`. Only what faces the eye is kept: the outside
/// of a tube is convex, so its surfaces that face the eye never hide one
/// another, and the inside shows only through the open ends.
pub fn picture(part: &TubePart, cam: &Camera) -> Picture {
    let tris = mesh(part);
    let mut pic = Picture { min: [f64::MAX; 2], max: [f64::MIN; 2], ..Default::default() };
    for t in &tris {
        for p in t.p {
            let q = cam.project(p);
            pic.min = [pic.min[0].min(q[0]), pic.min[1].min(q[1])];
            pic.max = [pic.max[0].max(q[0]), pic.max[1].max(q[1])];
        }
    }
    for skin in [Skin::Inner, Skin::End, Skin::Outer, Skin::Hole] {
        let mut layer: Vec<(f64, Flat)> = tris
            .iter()
            .filter(|t| t.skin == skin && cam.sees(t.n))
            .map(|t| {
                let q = t.p.map(|p| cam.project(p));
                let depth = (q[0][2] + q[1][2] + q[2][2]) / 3.0;
                (depth, Flat { pts: q.map(|v| [v[0], v[1]]), light: cam.light(t.n), skin, feature: t.feature })
            })
            .collect();
        layer.sort_by(|a, b| a.0.total_cmp(&b.0));
        pic.tris.extend(layer.into_iter().map(|x| x.1));
    }
    for k in 0..part.features.len() {
        pic.paths.extend(seen_runs(cam, &cut_path(part, k), true).into_iter().map(|pts| PathRun { feature: k, pts }));
    }
    // The face names, on each face that faces the eye (on a round tube, at
    // its four angles), where its features leave the most room.
    let s = &part.section;
    for face in Face::ALL {
        let (a, n) = (face.angle(), face.normal());
        if !cam.sees(n) || dot(n, cam.basis().2) < 0.2 {
            continue;
        }
        let half = s.face_out(face);
        let near = |f: &Feature| match f.on {
            On::Face(g) => g == face,
            On::Around(b) => (b - a + 540.0).rem_euclid(360.0) - 180.0 < 60.0 && (b - a + 540.0).rem_euclid(360.0) - 180.0 > -60.0,
        };
        let spans: Vec<(f64, f64)> = part.features.iter().filter(|f| near(f)).map(|f| (f.along - f.kind.reach().0, f.along + f.kind.reach().0)).collect();
        let room = |x: f64| spans.iter().map(|&(lo, hi)| if x < lo { lo - x } else if x > hi { x - hi } else { 0.0 }).fold(f64::MAX, f64::min);
        // The middle, unless a feature is within 60 mm of it and another
        // place has more room.
        let (mut x, mut best) = (part.length / 2.0, room(part.length / 2.0).min(60.0));
        for k in [0.3, 0.7, 0.15, 0.85] {
            let r = room(k * part.length).min(60.0);
            if r > best + 1e-9 {
                (x, best) = (k * part.length, r);
            }
        }
        let q = cam.project(add([x, 0.0, 0.0], mul(n, half)));
        let text = if s.shape == Shape::Round { format!("{}°", fmt(a)) } else { face.name().to_string() };
        pic.labels.push(([q[0], q[1]], text));
    }
    if pic.min[0] > pic.max[0] {
        pic.min = [0.0; 2];
        pic.max = [1.0; 2];
    }
    pic
}

/// The cutting head on a picture (TU16, TU18): its faces in the order to
/// paint them (far first), the nozzle's tip and the point it cuts.
#[derive(Clone, Debug)]
pub struct HeadPic {
    pub faces: Vec<HeadFace>,
    pub tip: [f64; 2],
    pub point: [f64; 2],
}

/// One face of the head on the picture: a convex outline, its colour, and
/// the colour of its edge if one is drawn (a flat face seen well, not the
/// facets of a round part or a face seen edge-on).
#[derive(Clone, Debug)]
pub struct HeadFace {
    pub pts: Vec<[f64; 2]>,
    pub rgb: [u8; 3],
    pub edge: Option<[u8; 3]>,
}

/// What each part of the head is made of (TU18).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Finish {
    Copper,
    Chrome,
    Body,
    Band,
    Trim,
    Cap,
}

/// A finish's colour in shadow and in full light, how strong its shine is
/// and how tight; the light paint (light view, an agent's picture) or the
/// night one (TU18).
fn paint(f: Finish, night: bool) -> ([f64; 3], [f64; 3], f64, f64) {
    match (f, night) {
        (Finish::Copper, _) => ([120.0, 60.0, 28.0], [236.0, 158.0, 98.0], 0.8, 30.0),
        (Finish::Chrome, false) => ([70.0, 74.0, 84.0], [236.0, 239.0, 244.0], 0.9, 40.0),
        (Finish::Chrome, true) => ([46.0, 50.0, 60.0], [196.0, 202.0, 214.0], 0.75, 40.0),
        (Finish::Body, false) => ([120.0, 126.0, 136.0], [226.0, 230.0, 236.0], 0.45, 24.0),
        (Finish::Body, true) => ([30.0, 33.0, 40.0], [104.0, 110.0, 126.0], 0.4, 24.0),
        (Finish::Band, false) => ([40.0, 34.0, 140.0], [118.0, 110.0, 250.0], 0.5, 30.0),
        (Finish::Band, true) => ([70.0, 72.0, 200.0], [165.0, 180.0, 252.0], 0.5, 30.0),
        (Finish::Trim, false) => ([36.0, 38.0, 44.0], [112.0, 117.0, 128.0], 0.3, 30.0),
        (Finish::Trim, true) => ([14.0, 15.0, 19.0], [62.0, 66.0, 76.0], 0.3, 30.0),
        (Finish::Cap, false) => ([18.0, 19.0, 23.0], [74.0, 78.0, 88.0], 0.35, 30.0),
        (Finish::Cap, true) => ([150.0, 156.0, 168.0], [232.0, 236.0, 242.0], 0.4, 20.0),
    }
}

/// A flat face of a solid: corners, outward normal, finish, and whether its
/// edge is drawn (a box's faces) or hidden (the facets of a round part).
struct Facet {
    pts: Vec<V3>,
    n: V3,
    finish: Finish,
    edged: bool,
}

/// A box standing on `o`, `h` long up `a`, `w1` across along `e1`, `w2`
/// along `e2`.
fn head_box(o: V3, (a, e1, e2): (V3, V3, V3), w1: f64, w2: f64, h: f64, finish: Finish) -> Vec<Facet> {
    let p = |s1: f64, s2: f64, z: f64| add(add(add(o, mul(e1, s1 * w1 / 2.0)), mul(e2, s2 * w2 / 2.0)), mul(a, z * h));
    let q = |pts: Vec<V3>, n: V3| Facet { pts, n, finish, edged: true };
    vec![
        q(vec![p(-1.0, -1.0, 0.0), p(1.0, -1.0, 0.0), p(1.0, 1.0, 0.0), p(-1.0, 1.0, 0.0)], mul(a, -1.0)),
        q(vec![p(-1.0, -1.0, 1.0), p(1.0, -1.0, 1.0), p(1.0, 1.0, 1.0), p(-1.0, 1.0, 1.0)], a),
        q(vec![p(-1.0, -1.0, 0.0), p(1.0, -1.0, 0.0), p(1.0, -1.0, 1.0), p(-1.0, -1.0, 1.0)], mul(e2, -1.0)),
        q(vec![p(-1.0, 1.0, 0.0), p(1.0, 1.0, 0.0), p(1.0, 1.0, 1.0), p(-1.0, 1.0, 1.0)], e2),
        q(vec![p(-1.0, -1.0, 0.0), p(-1.0, 1.0, 0.0), p(-1.0, 1.0, 1.0), p(-1.0, -1.0, 1.0)], mul(e1, -1.0)),
        q(vec![p(1.0, -1.0, 0.0), p(1.0, 1.0, 0.0), p(1.0, 1.0, 1.0), p(1.0, -1.0, 1.0)], e1),
    ]
}

/// A round part from radius `r0` at `o` to `r1` at `h` up `a`.
fn head_ring(o: V3, (a, e1, e2): (V3, V3, V3), r0: f64, r1: f64, h: f64, finish: Finish) -> Vec<Facet> {
    const N: usize = 28;
    let at = |i: usize, r: f64, z: f64| {
        let t = std::f64::consts::TAU * i as f64 / N as f64;
        add(add(o, mul(a, z)), add(mul(e1, t.cos() * r), mul(e2, t.sin() * r)))
    };
    let mut out: Vec<Facet> = (0..N)
        .map(|i| {
            let t = std::f64::consts::TAU * (i as f64 + 0.5) / N as f64;
            let out = add(mul(e1, t.cos()), mul(e2, t.sin()));
            Facet { pts: vec![at(i, r0, 0.0), at(i + 1, r0, 0.0), at(i + 1, r1, h), at(i, r1, h)], n: norm(add(mul(out, h), mul(a, r0 - r1))), finish, edged: false }
        })
        .collect();
    out.push(Facet { pts: (0..N).map(|i| at(i, r0, 0.0)).collect(), n: mul(a, -1.0), finish, edged: true });
    out.push(Facet { pts: (0..N).map(|i| at(i, r1, h)).collect(), n: a, finish, edged: true });
    out
}

/// The head's solids (TU18), each a list of faces: nozzle, cone, a band
/// in the accent colour, the body with a window on its front and a bracket
/// on its left, the collimator and its cap. `pt` is the point cut; sizes
/// are mm of a head scaled by `g`.
fn head_solids(pt: V3, axis: V3, g: f64) -> Vec<Vec<Facet>> {
    let a = norm(axis);
    // Square to the tool: along the bar (or, for a tool along the bar,
    // across it), and the third way round.
    let e1 = if a[0].abs() < 0.99 { norm(sub([1.0, 0.0, 0.0], mul(a, a[0]))) } else { norm(sub([0.0, 1.0, 0.0], mul(a, a[1]))) };
    let e2 = cross(a, e1);
    let f = (a, e1, e2);
    let at = |z: f64, s1: f64, s2: f64| add(add(add(pt, mul(a, z * g)), mul(e1, s1 * g)), mul(e2, s2 * g));
    let bx = |z0: f64, z1: f64, w1: f64, w2: f64, fin: Finish, s1: f64, s2: f64| head_box(at(z0, s1, s2), f, w1 * g, w2 * g, (z1 - z0) * g, fin);
    let ring = |z0: f64, z1: f64, r0: f64, r1: f64, fin: Finish| head_ring(at(z0, 0.0, 0.0), f, r0 * g, r1 * g, (z1 - z0) * g, fin);
    vec![
        ring(HEAD_TIP, 14.0, 3.0, 6.5, Finish::Copper),
        ring(14.0, 20.0, 8.0, 8.0, Finish::Chrome),
        ring(20.0, 66.0, 8.5, 17.0, Finish::Chrome),
        ring(66.0, 74.0, 20.0, 20.0, Finish::Body),
        ring(74.0, 96.0, 24.0, 24.0, Finish::Band),
        ring(96.0, 108.0, 26.0, 26.0, Finish::Chrome),
        bx(108.0, 250.0, 72.0, 64.0, Finish::Body, 0.0, 0.0),
        bx(170.0, 200.0, 30.0, 3.0, Finish::Trim, 0.0, -33.5),
        bx(250.0, 280.0, 60.0, 54.0, Finish::Body, 0.0, 0.0),
        ring(280.0, 330.0, 22.0, 22.0, Finish::Body),
        ring(330.0, 350.0, 18.0, 18.0, Finish::Cap),
        bx(140.0, 236.0, 22.0, 46.0, Finish::Body, -47.0, 0.0),
    ]
}

/// The nozzle's tip stands this far off the point cut, and the head's top
/// (head mm).
const HEAD_TIP: f64 = 4.0;
const HEAD_TOP: f64 = 350.0;

/// The head's size on a picture: mm of the part per head mm, so it stands
/// in the same proportion over any section.
fn head_scale(s: &Section) -> f64 {
    0.4 * s.width.max(s.height) / 50.0
}

/// The head standing over `head`, pointing along `axis`, sized to the
/// section and seen from `cam`; painted for the night view or the light
/// one (TU18).
pub fn head_picture(cam: &Camera, s: &Section, head: V3, axis: V3, night: bool) -> HeadPic {
    let g = head_scale(s);
    let q = |v: V3| {
        let q = cam.project(v);
        [q[0], q[1]]
    };
    HeadPic { faces: shade(cam, head_solids(head, axis, g), night), tip: q(add(head, mul(norm(axis), HEAD_TIP * g))), point: q(head) }
}

/// Solids seen from `cam`, far ones first, each face lit and painted in
/// its finish (TU18); faces turned away are left out.
fn shade(cam: &Camera, mut solids: Vec<Vec<Facet>>, night: bool) -> Vec<HeadFace> {
    let (r, u, e) = cam.basis();
    let l = norm(add(add(mul(r, -0.45), mul(u, 0.75)), mul(e, 0.6)));
    let half = norm(add(l, e));
    // Far solids first; each is convex, so its own faces don't overlap.
    let depth = |f: &Vec<Facet>| {
        let pts = f.iter().flat_map(|x| x.pts.iter());
        let n = pts.clone().count().max(1) as f64;
        pts.map(|&p| dot(p, e)).sum::<f64>() / n
    };
    solids.sort_by(|x, y| depth(x).total_cmp(&depth(y)));
    let mut faces = vec![];
    for f in solids.iter().flatten() {
        if dot(f.n, e) <= 1e-9 {
            continue;
        }
        let (dark, lit, shine, tight) = paint(f.finish, night);
        let k = 0.22 + 0.78 * dot(f.n, l).max(0.0);
        let sp = dot(f.n, half).max(0.0).powf(tight) * shine;
        let rgb: [u8; 3] = std::array::from_fn(|i| (dark[i] + (lit[i] - dark[i]) * k + 255.0 * sp).clamp(0.0, 255.0) as u8);
        let edge = (f.edged && dot(f.n, e) > 0.12).then(|| rgb.map(|c| c.saturating_add(26)));
        faces.push(HeadFace {
            pts: f.pts.iter().map(|&p| {
                let q = cam.project(p);
                [q[0], q[1]]
            }).collect(),
            rgb,
            edge,
        });
    }
    faces
}

// ---------------------------------------------------------------------------
// The machine round the tube: the chuck and the front chuck (TU21, TU22)
// ---------------------------------------------------------------------------

/// TU22: the machine as drawn, in head mm (scaled with the head, TU18):
/// the front chuck's middle behind the head, on the chuck's side, and its
/// thickness along the bar; its frame's width; how much of the bar the
/// chuck's jaws hold; how close the chuck comes to the front chuck; the
/// chuck's body along the bar, and its carriage behind it.
const REST_AT: f64 = 110.0;
const REST_LEN: f64 = 40.0;
const REST_FRAME: f64 = 30.0;
const JAW_GRIP: f64 = 50.0;
const CHUCK_CLEAR: f64 = 60.0;
const CHUCK_LEN: f64 = 46.0;
const CARRIAGE_LEN: f64 = 110.0;

impl RunAt {
    /// TU21: how far the chuck has fed the tube: the part's x that stands
    /// at the head (the head stays at one place along the machine).
    pub fn slide(&self) -> f64 {
        self.head[0]
    }
}

/// TU21: the least and the most the chuck feeds the tube over a run (its
/// cut paths' x; the moves between them run straight from one to the
/// next). A run with no cuts: the part's two ends.
pub fn slides(part: &TubePart, run: &Run) -> (f64, f64) {
    let (lo, hi) = run.cuts.iter().flat_map(|c| c.path.iter().map(|p| p.p[0])).fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
    if lo > hi { (0.0, part.length) } else { (lo, hi) }
}

/// The machine's sizes for a part (TU22), mm of the picture.
struct Rig {
    g: f64,
    /// How far the tube's skin is from its axis straight up (Top), across
    /// (Side) and the most anywhere round.
    up: f64,
    across: f64,
    outer: f64,
    /// The front chuck's opening (half), its frame's outside (half, also
    /// the chuck's radius), the floor the machine stands on.
    open: f64,
    frame: f64,
    floor: f64,
    /// The bar's end in the chuck, in the part's frame (TU21).
    end: f64,
}

fn rig(part: &TubePart, run: &Run) -> Rig {
    let s = &part.section;
    let g = head_scale(s);
    let (across, up) = (s.width / 2.0, s.height / 2.0);
    let outer = if s.shape == Shape::Round {
        across
    } else {
        let r = s.corner_radius();
        (across - r).hypot(up - r) + r
    };
    // Clear of the jaws as they turn with the tube.
    let open = outer.max(across.max(up) + 16.0 * g) + 10.0 * g;
    let frame = open + REST_FRAME * g;
    // The bar runs on past the part to the chuck, far enough for the
    // chuck to stay clear of the front chuck at the run's furthest feed.
    let end = slides(part, run).1 + (REST_AT + REST_LEN / 2.0 + CHUCK_CLEAR + JAW_GRIP) * g;
    Rig { g, up, across, outer, open, frame, floor: -frame - 70.0 * g, end }
}

/// The machine on a picture (TU21, TU22): the faces behind the tube and
/// those in front of it, each list far first; the bar from the part's
/// right end to the chuck, and whether it is drawn before the part (it is
/// further from the eye).
#[derive(Clone, Debug)]
pub struct MachinePic {
    pub behind: Vec<HeadFace>,
    pub front: Vec<HeadFace>,
    pub bar: Picture,
    pub bar_first: bool,
}

/// TU21, TU22: the machine round the tube at a moment of the run, seen
/// from `cam` (its roll and slide the run's). The head stays at one place
/// along the machine; the chuck holds the bar's far end, feeds it in and
/// out and turns it; the front chuck stands beside the head on the
/// chuck's side, fixed, its jaws turning with the tube as it slides
/// through them.
pub fn machine_picture(part: &TubePart, run: &Run, cam: &Camera, night: bool) -> MachinePic {
    let k = rig(part, run);
    let g = k.g;
    let x_ = [1.0, 0.0, 0.0];
    // Boxes fixed in the machine, by their x, y and z spans.
    let fixed = |x: (f64, f64), y: (f64, f64), z: (f64, f64), fin: Finish| {
        let o = cam.from_machine([(x.0 + x.1) / 2.0, (y.0 + y.1) / 2.0, z.0]);
        head_box(o, (cam.unturn([0.0, 0.0, 1.0]), cam.unturn(x_), cam.unturn([0.0, 1.0, 0.0])), x.1 - x.0, y.1 - y.0, z.1 - z.0, fin)
    };
    // The four jaws on the tube's skin (Top, Other side, Bottom, Side),
    // turning with it: from x0 to x1 in the part's frame, `w` wide, `h`
    // out from the skin.
    let jaws = |x0: f64, x1: f64, w: f64, h: f64, fin: Finish| -> Vec<Vec<Facet>> {
        [([0.0, 0.0, 1.0], k.up), ([0.0, 1.0, 0.0], k.across), ([0.0, 0.0, -1.0], k.up), ([0.0, -1.0, 0.0], k.across)]
            .into_iter()
            .map(|(d, c)| head_box(add([(x0 + x1) / 2.0, 0.0, 0.0], mul(d, c)), (d, x_, cross(d, x_)), x1 - x0, w, h, fin))
            .collect()
    };
    let mut solids: Vec<Vec<Facet>> = vec![];
    // The front chuck: its frame round the opening, on a stand.
    let rx = ((REST_AT - REST_LEN / 2.0) * g, (REST_AT + REST_LEN / 2.0) * g);
    let (o, f) = (k.open, k.frame);
    solids.push(fixed(rx, (-f, f), (o, f), Finish::Body));
    solids.push(fixed(rx, (-f, f), (-f, -o), Finish::Body));
    solids.push(fixed(rx, (-f, -o), (-o, o), Finish::Body));
    solids.push(fixed(rx, (o, f), (-o, o), Finish::Body));
    solids.push(fixed(rx, (-0.6 * f, 0.6 * f), (k.floor, -f), Finish::Body));
    let at = cam.slide + REST_AT * g;
    solids.extend(jaws(at - 0.45 * REST_LEN * g, at + 0.45 * REST_LEN * g, 16.0 * g, 14.0 * g, Finish::Trim));
    // The chuck at the bar's end: its jaws on the bar, its round body and
    // band turning with it, its carriage behind on the rail.
    solids.extend(jaws(k.end - JAW_GRIP * g, k.end + 4.0 * g, 18.0 * g, 22.0 * g, Finish::Trim));
    let axis = (x_, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    solids.push(head_ring([k.end, 0.0, 0.0], axis, f, f, CHUCK_LEN * g, Finish::Chrome));
    solids.push(head_ring([k.end + CHUCK_LEN * g, 0.0, 0.0], axis, 0.92 * f, 0.92 * f, 10.0 * g, Finish::Band));
    let back = k.end - cam.slide + (CHUCK_LEN + 10.0) * g;
    let side = f + 10.0 * g;
    solids.push(fixed((back, back + CARRIAGE_LEN * g), (-side, side), (-side, side), Finish::Body));
    solids.push(fixed((back + 10.0 * g, back + (CARRIAGE_LEN - 10.0) * g), (-0.6 * f, 0.6 * f), (k.floor, -side), Finish::Trim));
    // The rail the carriage runs on, from the front chuck to the chuck's
    // furthest back.
    let far = k.end - slides(part, run).0 + (CHUCK_LEN + 10.0 + CARRIAGE_LEN) * g;
    solids.push(fixed((rx.1, far), (-0.45 * f, 0.45 * f), (k.floor - 16.0 * g, k.floor), Finish::Trim));
    // In front of the tube or behind it: by the solid's middle against the
    // tube's axis at the same place along it.
    let e = cam.basis().2;
    let (behind, front): (Vec<_>, Vec<_>) = solids.into_iter().partition(|solid| {
        let pts: Vec<V3> = solid.iter().flat_map(|x| x.pts.iter().copied()).collect();
        let c = mul(pts.iter().fold([0.0; 3], |a, &p| add(a, p)), 1.0 / pts.len().max(1) as f64);
        dot(c, e) < dot([c[0].clamp(0.0, k.end), 0.0, 0.0], e)
    });
    // The bar: the tube's section from the part's right end (its plane, as
    // the separation cut leaves it) into the chuck.
    let r = part.ends[1];
    let (ky, kz) = end_slopes(r, true);
    let reach = slope_reach(&part.section, ky, kz);
    let shift = part.length - 2.0 * reach;
    let bar = TubePart {
        name: String::new(),
        material: part.material,
        material_name: String::new(),
        section: part.section.clone(),
        length: k.end + 4.0 * g - shift,
        qty: 1,
        ends: [EndCut { top: -r.top, side: -r.side, bevel: 0.0 }, EndCut::default()],
        features: vec![],
    };
    let mut bar = picture(&bar, &Camera { slide: cam.slide - shift, ..*cam });
    bar.labels.clear();
    // The bar is behind the part when the eye is on the part's side of the
    // separation cut's plane.
    MachinePic { behind: shade(cam, behind, night), front: shade(cam, front, night), bar, bar_first: dot(end_normal(part, true), e) < 0.0 }
}

/// TU21, TU22: what the machine takes on a picture from `cam` over the
/// whole run, the tube fed in and out and the head over it: its corners'
/// least and most (x, y); fixed while the tube turns and slides.
pub fn machine_box(part: &TubePart, run: &Run, cam: &Camera) -> ([f64; 2], [f64; 2]) {
    let k = rig(part, run);
    let g = k.g;
    let (lo, hi) = slides(part, run);
    // The head leans out along the bar on mitres and bevels, and lifts
    // clear past the corners on a move (TU15).
    let lean = run.cuts.iter().flat_map(|c| c.path.iter().map(|p| p.tool[0].abs())).fold(0.0, f64::max);
    let xs = [-hi - (70.0 + HEAD_TOP * lean) * g, k.end - lo + (CHUCK_LEN + 10.0 + CARRIAGE_LEN) * g];
    let side = k.frame + 10.0 * g;
    let zs = [k.floor - 16.0 * g, 2.0 * k.outer + RUN_LIFT + HEAD_TOP * g];
    let fixed = Camera { roll: 0.0, slide: 0.0, ..*cam };
    let (mut a, mut b) = ([f64::MAX; 2], [f64::MIN; 2]);
    for x in xs {
        for y in [-side, side] {
            for z in zs {
                let q = fixed.project([x, y, z]);
                a = [a[0].min(q[0]), a[1].min(q[1])];
                b = [b[0].max(q[0]), b[1].max(q[1])];
            }
        }
    }
    (a, b)
}

// ---------------------------------------------------------------------------
// Faces laid out flat (TUB-5)
// ---------------------------------------------------------------------------

/// One face laid out flat: x along the bar 0 … length, y across it.
#[derive(Clone, Debug)]
pub struct Band {
    pub name: String,
    pub length: f64,
    /// Across the band: from `lo` to `hi` (the flat of a face, or a round
    /// tube's surface from 0 round to the whole way round).
    pub lo: f64,
    pub hi: f64,
    /// Each feature on it: its number (from 0) and its outline.
    pub features: Vec<(usize, Vec<[f64; 2]>)>,
    /// The left end and the right end across it, [along, across] from `lo`
    /// to `hi` (slanted on a mitred end, TU19); between them is the part.
    pub ends: [Vec<[f64; 2]>; 2],
}

impl Band {
    /// The band's outline: the left end from `lo` to `hi`, the right end
    /// back.
    pub fn outline(&self) -> Vec<[f64; 2]> {
        self.ends[0].iter().chain(self.ends[1].iter().rev()).copied().collect()
    }
}

/// The part's faces laid out flat, each with its features: the four faces
/// of square and rectangular tube; a round tube's surface as one band, its
/// y the distance round from the top the way the angle runs.
pub fn unrolled(part: &TubePart) -> Vec<Band> {
    let s = &part.section;
    let ends = |at: &dyn Fn(f64) -> [f64; 2], lo: f64, hi: f64, steps: usize| -> [Vec<[f64; 2]>; 2] {
        [false, true].map(|right| {
            (0..=steps)
                .map(|i| {
                    let v = lo + (hi - lo) * i as f64 / steps as f64;
                    let q = at(v);
                    [end_x(part, right, q[0], q[1]), v]
                })
                .collect()
        })
    };
    if s.shape == Shape::Round {
        let feats = part.features.iter().enumerate().map(|(k, f)| (k, flat_outline(s, f))).collect();
        let r = s.width / 2.0;
        // Round from the top the way the angle runs (TU1): at 90° the Side, −Y.
        let at = |v: f64| [-r * (v / r).sin(), r * (v / r).cos()];
        let square = part.ends.iter().all(|e| e.top == 0.0 && e.side == 0.0);
        return vec![Band { name: "Round".into(), length: part.length, lo: 0.0, hi: s.perimeter(), features: feats, ends: ends(&at, 0.0, s.perimeter(), if square { 1 } else { 96 }) }];
    }
    Face::ALL
        .iter()
        .map(|&face| {
            let half = s.flat_half(face);
            let feats = part.features.iter().enumerate().filter(|(_, f)| f.on == On::Face(face)).map(|(k, f)| (k, flat_outline(s, f))).collect();
            let out = s.face_out(face);
            let (n, a) = (face.normal(), face.across());
            let at = |v: f64| [n[1] * out + a[1] * v, n[2] * out + a[2] * v];
            Band { name: face.name().into(), length: part.length, lo: -half, hi: half, features: feats, ends: ends(&at, -half, half, 1) }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> TubePart {
        TubePart::new("DEMO-TUBE-1", 0, "", Section::new(Shape::Square, 50.0, None, 3.0, None).unwrap(), 600.0, 2).unwrap()
    }
    fn hole(on: On, along: f64, across: f64, d: f64) -> Feature {
        Feature { kind: Kind::Hole { diameter: d }, on, along, across }
    }

    /// TU2, TU3: the default corner is 2 × the wall; sizes that can't be a
    /// tube are refused with what to change.
    #[test]
    fn sections_take_a_default_corner_and_refuse_what_cant_be_a_tube() {
        let s = Section::new(Shape::Square, 50.0, None, 3.0, None).unwrap();
        assert_eq!(s.corner_radius(), 6.0);
        assert_eq!(s.flat_half(Face::Top), 19.0);
        assert_eq!(s.label(), "50 × 50 × 3");
        let r = Section::new(Shape::Rectangular, 80.0, Some(40.0), 3.0, Some(5.0)).unwrap();
        assert_eq!((r.flat_half(Face::Top), r.flat_half(Face::Side)), (35.0, 15.0));
        assert_eq!(Section::new(Shape::Round, 48.3, None, 3.0, None).unwrap().label(), "Ø48.3 × 3");
        assert!(Section::new(Shape::Square, 20.0, None, 10.0, None).unwrap_err().contains("thinner wall"));
        assert!(Section::new(Shape::Square, 20.0, None, 5.0, None).unwrap_err().contains("corner=…"));
        assert!(Section::new(Shape::Rectangular, 80.0, None, 3.0, None).unwrap_err().contains("height"));
        assert!(Section::new(Shape::Round, 40.0, None, 2.0, Some(3.0)).unwrap_err().contains("no corner"));
        assert!(Section::new(Shape::Square, -5.0, None, 1.0, None).is_err());
    }

    /// TU1, TU5: a hole on Top is a circle on the top skin, its normal +Z,
    /// cut square to the face; on the Side, −Y.
    #[test]
    fn a_hole_on_a_face_is_on_the_outer_skin_with_its_normal() {
        let mut p = square();
        p.add_feature(hole(On::Face(Face::Top), 100.0, 5.0, 10.0)).unwrap();
        p.add_feature(hole(On::Face(Face::Side), 300.0, 0.0, 10.0)).unwrap();
        let top = cut_path(&p, 0);
        assert!(top.iter().all(|c| (c.p[2] - 25.0).abs() < 1e-9 && c.normal == [0.0, 0.0, 1.0] && c.tool == c.normal));
        assert!(top.iter().all(|c| ((c.p[0] - 100.0).hypot(c.p[1] - 5.0) - 5.0).abs() < 1e-9));
        assert_eq!(top.first().map(|c| c.p), top.last().map(|c| c.p));
        assert!((path_length(&top) - std::f64::consts::PI * 10.0).abs() < 0.05, "{}", path_length(&top));
        let side = cut_path(&p, 1);
        assert!(side.iter().all(|c| (c.p[1] + 25.0).abs() < 1e-9 && c.normal == [0.0, -1.0, 0.0]));
        // Counter-clockwise seen from outside: from -Y, x right and z up.
        let area: f64 = side.windows(2).map(|w| w[0].p[0] * w[1].p[2] - w[1].p[0] * w[0].p[2]).sum();
        assert!(area > 0.0);
    }

    /// TU4: on a round tube a feature wraps round the surface, every point
    /// at the radius with the normal pointing out from the axis; 90° is the
    /// Side (−Y).
    #[test]
    fn a_feature_on_a_round_tube_wraps_round_it() {
        let mut p = TubePart::new("DEMO-TUBE-2", 0, "", Section::new(Shape::Round, 48.3, None, 3.0, None).unwrap(), 400.0, 1).unwrap();
        p.add_feature(Feature { kind: Kind::Rectangle { width: 30.0, height: 40.0, corner: 4.0 }, on: On::Around(90.0), along: 200.0, across: 0.0 }).unwrap();
        let path = cut_path(&p, 0);
        let r = 48.3 / 2.0;
        for c in &path {
            assert!((c.p[1].hypot(c.p[2]) - r).abs() < 1e-9);
            assert!((c.normal[1] - c.p[1] / r).abs() < 1e-9 && (c.normal[2] - c.p[2] / r).abs() < 1e-9 && c.normal[0] == 0.0);
        }
        let centre = path.iter().fold([0.0; 3], |a, c| add(a, c.p));
        assert!(centre[1] < 0.0 && centre[2].abs() / (path.len() as f64) < 1.0, "{centre:?}");
        // Its length round the outside: 40 high wraps to 40 of arc, so the
        // path's length is the flat outline's, less what chords cut off.
        let flat = 2.0 * (30.0 - 8.0) + 2.0 * (40.0 - 8.0) + std::f64::consts::TAU * 4.0;
        assert!((path_length(&path) - flat).abs() < 0.2, "{} vs {flat}", path_length(&path));
        // A face name on a round tube is its angle; across is refused.
        p.add_feature(hole(On::Face(Face::Bottom), 50.0, 0.0, 8.0)).unwrap();
        assert_eq!(p.features[1].on, On::Around(180.0));
        assert!(p.add_feature(hole(On::Around(0.0), 50.0, 3.0, 8.0)).unwrap_err().contains("around="));
    }

    /// TU6, TU7, TU8: problems name the feature and what to do.
    #[test]
    fn problems_name_the_feature_and_what_to_do() {
        let mut p = square();
        p.add_feature(hole(On::Face(Face::Top), 100.0, 0.0, 12.0)).unwrap();
        assert!(problems(&p).is_empty());
        // Into the corner radius: 19 flat, 12 off centre + 8 radius.
        p.add_feature(hole(On::Face(Face::Top), 200.0, 12.0, 16.0)).unwrap();
        // 2 mm from the left end (the wall is 3).
        p.add_feature(hole(On::Face(Face::Side), 7.0, 0.0, 10.0)).unwrap();
        // Over the first.
        p.add_feature(Feature { kind: Kind::Slot { length: 30.0, width: 8.0, angle: 0.0 }, on: On::Face(Face::Top), along: 115.0, across: 0.0 }).unwrap();
        // Same place, other face: fine.
        p.add_feature(hole(On::Face(Face::Bottom), 100.0, 0.0, 12.0)).unwrap();
        let pr = problems(&p);
        let rules: Vec<(usize, &str)> = pr.iter().map(|x| (x.feature, x.rule)).collect();
        assert_eq!(rules, vec![(1, "TU6"), (2, "TU7"), (3, "TU8")], "{pr:?}");
        assert!(pr[0].text.starts_with("Feature 2 (Ø16 hole) reaches 1 mm into the corner radius of Top"), "{}", pr[0].text);
        assert!(pr[1].text.contains("is 2 mm from the left end") && pr[1].text.contains("keep at least 3 mm"), "{}", pr[1].text);
        assert!(pr[2].text.contains("overlaps feature 1 (Ø12 hole)"), "{}", pr[2].text);
        // Past the right end.
        p.add_feature(hole(On::Face(Face::Side), 598.0, 0.0, 10.0)).unwrap();
        assert!(problems(&p).last().unwrap().text.contains("runs 3 mm past the right end"));
    }

    /// TU8 round the back of a round tube: 350° and 10° are 20° apart.
    #[test]
    fn features_overlap_across_the_top_of_a_round_tube() {
        let mut p = TubePart::new("DEMO-TUBE-2", 0, "", Section::new(Shape::Round, 60.0, None, 3.0, None).unwrap(), 400.0, 1).unwrap();
        p.add_feature(hole(On::Around(350.0), 100.0, 0.0, 12.0)).unwrap();
        p.add_feature(hole(On::Around(10.0), 100.0, 0.0, 12.0)).unwrap();
        assert_eq!(problems(&p).iter().map(|x| x.rule).collect::<Vec<_>>(), vec!["TU8"]);
        p.features[1].on = On::Around(40.0);
        assert!(problems(&p).is_empty());
    }

    /// TU10: sizes that can't be cut, and a face on what has none.
    #[test]
    fn features_that_cant_be_cut_are_refused() {
        let mut p = square();
        let e = p.add_feature(Feature { kind: Kind::Slot { length: 8.0, width: 10.0, angle: 0.0 }, on: On::Face(Face::Top), along: 100.0, across: 0.0 }).unwrap_err();
        assert!(e.contains("angle=90"), "{e}");
        assert!(p.add_feature(Feature { kind: Kind::Rectangle { width: 10.0, height: 8.0, corner: 5.0 }, on: On::Face(Face::Top), along: 100.0, across: 0.0 }).is_err());
        assert!(p.add_feature(hole(On::Around(45.0), 100.0, 0.0, 8.0)).unwrap_err().contains("face=top"));
        assert!(p.add_feature(hole(On::Face(Face::Top), 100.0, 0.0, 0.0)).is_err());
        assert!(p.features.is_empty());
    }

    /// The solid is closed round its outline, and only what faces the eye is
    /// drawn; holes come last, over the skin.
    #[test]
    fn the_picture_keeps_what_faces_the_eye_and_draws_holes_last() {
        let mut p = square();
        p.add_feature(hole(On::Face(Face::Top), 100.0, 0.0, 12.0)).unwrap();
        p.add_feature(hole(On::Face(Face::Bottom), 100.0, 0.0, 12.0)).unwrap();
        let cam = Camera::default();
        let pic = picture(&p, &cam);
        let last_skin = pic.tris.iter().rposition(|t| t.skin != Skin::Hole).unwrap();
        assert!(pic.tris[last_skin + 1..].iter().all(|t| t.skin == Skin::Hole && t.feature == 0));
        assert!(pic.tris.iter().any(|t| t.skin == Skin::End));
        // The top hole's path is seen, the bottom's isn't.
        assert_eq!(pic.paths.iter().map(|r| r.feature).collect::<Vec<_>>(), vec![0]);
        let names: Vec<&str> = pic.labels.iter().map(|l| l.1.as_str()).collect();
        assert_eq!(names, vec!["Top", "Side"]);
        // Every point of the solid is inside the drawing's extent.
        assert!(pic.max[0] - pic.min[0] > 500.0);
    }

    /// The faces laid out flat carry their own features.
    #[test]
    fn faces_laid_out_flat_carry_their_features() {
        let mut p = square();
        p.add_feature(hole(On::Face(Face::Side), 100.0, 0.0, 12.0)).unwrap();
        let b = unrolled(&p);
        assert_eq!(b.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), vec!["Top", "Side", "Bottom", "Other side"]);
        assert_eq!(b[1].features.len(), 1);
        assert_eq!((b[1].lo, b[1].hi), (-19.0, 19.0));
    }

    /// TU14: an end cut goes round the whole outside at its end, from the
    /// middle of Top towards the Side, and closes.
    #[test]
    fn an_end_cut_goes_round_the_outside_from_the_top() {
        let p = square();
        for (right, x) in [(false, 0.0), (true, 600.0)] {
            let e = end_path(&p, right);
            assert_eq!(e.first().map(|c| c.p), Some([x, 0.0, 25.0]));
            assert_eq!(e.first().map(|c| c.p), e.last().map(|c| c.p));
            assert!(e.iter().all(|c| c.p[0] == x && c.tool == c.normal));
            // Towards the Side (−Y) first.
            assert!(e[1].p[1] < 0.0 && e[1].p[2] == 25.0, "{:?}", e[1]);
            let flats_and_corners = 4.0 * 38.0 + std::f64::consts::TAU * 6.0;
            assert!((path_length(&e) - flats_and_corners).abs() < 0.05, "{}", path_length(&e));
        }
        let round = TubePart::new("DEMO-TUBE-2", 0, "", Section::new(Shape::Round, 48.3, None, 3.0, None).unwrap(), 400.0, 1).unwrap();
        let e = end_path(&round, false);
        assert!(e.iter().all(|c| (c.p[1].hypot(c.p[2]) - 24.15).abs() < 1e-9));
        assert!((path_length(&e) - std::f64::consts::PI * 48.3).abs() < 0.05);
    }

    /// TU13, TU17: moving a feature keeps the others' order; changing one
    /// keeps its place and has the checks of a new one.
    #[test]
    fn features_move_in_the_cut_order_and_change_in_place() {
        let mut p = square();
        for along in [100.0, 200.0, 300.0] {
            p.add_feature(hole(On::Face(Face::Top), along, 0.0, 10.0)).unwrap();
        }
        move_feature(&mut p, 2, 0).unwrap();
        assert_eq!(p.features.iter().map(|f| f.along).collect::<Vec<_>>(), vec![300.0, 100.0, 200.0]);
        move_feature(&mut p, 0, 2).unwrap();
        assert_eq!(p.features.iter().map(|f| f.along).collect::<Vec<_>>(), vec![100.0, 200.0, 300.0]);
        assert!(move_feature(&mut p, 0, 3).unwrap_err().contains("1 to 3"));
        p.change_feature(1, hole(On::Face(Face::Side), 250.0, 4.0, 12.0)).unwrap();
        assert_eq!(p.features[1], hole(On::Face(Face::Side), 250.0, 4.0, 12.0));
        assert!(p.change_feature(1, hole(On::Face(Face::Side), 250.0, 0.0, 0.0)).is_err());
        assert!(p.change_feature(1, hole(On::Around(30.0), 250.0, 0.0, 8.0)).unwrap_err().contains("face=top"));
        assert_eq!(p.features[1].along, 250.0);
        assert!(p.change_feature(5, hole(On::Face(Face::Top), 50.0, 0.0, 8.0)).is_err());
    }

    /// TU15, TU16: the run cuts the start cut, the features in order and
    /// the separation cut; a cut-out is open once its cut is done; the head
    /// is lifted clear on a move and the tube turns it straight up.
    #[test]
    fn the_run_cuts_in_order_and_turns_the_tube_under_the_head() {
        let mut p = square();
        p.add_feature(hole(On::Face(Face::Side), 300.0, 0.0, 12.0)).unwrap();
        p.add_feature(hole(On::Face(Face::Top), 100.0, 0.0, 12.0)).unwrap();
        let r = run(&p);
        assert_eq!(r.cuts.iter().map(|c| c.cut).collect::<Vec<_>>(), vec![Cut::Start, Cut::Feature(0), Cut::Feature(1), Cut::Separation]);
        for w in r.cuts.windows(2) {
            assert!(w[1].pierce > w[0].end, "a move between cuts");
        }
        let side = &r.cuts[1];
        assert!((side.start - side.pierce - RUN_PIERCE).abs() < 1e-9);
        assert!((side.end - side.start - side.length / RUN_CUT).abs() < 1e-9);
        // Halfway round the Side hole: the tube turned a quarter so the Side is up.
        let a = r.at(&p.section, (side.start + side.end) / 2.0).unwrap();
        assert_eq!((a.cut, a.doing), (1, Doing::Cutting));
        assert!((a.along - 0.5).abs() < 1e-9);
        assert!((a.roll + 90.0).abs() < 1e-6, "{}", a.roll);
        assert!(!r.feature_done(0, side.end - 1e-6) && r.feature_done(0, side.end) && !r.feature_done(1, side.end));
        // A turned camera sees the Side where an upright one sees the Top.
        let up = Camera::default().project([0.0, 0.0, 1.0]);
        let turned = Camera { roll: a.roll, ..Camera::default() }.project(Face::Side.normal());
        assert!((0..3).all(|i| (up[i] - turned[i]).abs() < 1e-9), "{up:?} {turned:?}");
        // On the move from the Side hole to the Top one: lifted past the corners.
        let mid = r.at(&p.section, (side.end + r.cuts[2].pierce) / 2.0).unwrap();
        assert_eq!((mid.cut, mid.doing), (2, Doing::Moving));
        assert!(mid.head[1].hypot(mid.head[2]) > 25.0_f64.hypot(25.0), "{:?}", mid.head);
        assert_eq!(r.at(&p.section, 0.0).map(|a| a.doing), Some(Doing::Piercing));
        let end = r.at(&p.section, r.total + 5.0).unwrap();
        assert_eq!((end.cut, end.doing), (3, Doing::Done));
        // A point on the Side lies on the Side's band, across as placed.
        let (band, q) = flat_at(&p, [300.0, -25.0, 7.0], Face::Side.normal());
        assert_eq!((band, q), (1, [300.0, 7.0]));
    }

    /// TU21, TU22: the chuck feeds the tube so the point cut stands at the
    /// head: the head is at one place along the machine all through the
    /// run, the machine's frame is the same seen through a turned and fed
    /// camera, and the chuck never comes up to the front chuck.
    #[test]
    fn the_chuck_feeds_the_tube_under_a_head_that_stays() {
        let mut p = TubePart::new("DEMO-TUBE-1", 0, "", Section::new(Shape::Square, 50.0, None, 3.0, None).unwrap(), 600.0, 1).unwrap();
        // Side (ending below the middle) to Other side: the tube turns half
        // round between them, the tool the same way round as the point.
        for (face, along, across) in [(Face::Side, 450.0, -10.0), (Face::OtherSide, 300.0, 0.0), (Face::Top, 100.0, 0.0)] {
            p.add_feature(Feature { kind: Kind::Hole { diameter: 12.0 }, on: On::Face(face), along, across }).unwrap();
        }
        p.set_end(true, EndCut { side: 30.0, ..Default::default() }).unwrap();
        let r = run(&p);
        assert_eq!(slides(&p, &r), (0.0, 600.0));
        let fixed = Camera::default();
        let k = rig(&p, &r);
        for i in 0..=200 {
            let a = r.at(&p.section, r.total * i as f64 / 200.0).unwrap();
            let cam = Camera { roll: a.roll, slide: a.slide(), ..fixed };
            // The head at x 0 along the machine.
            let q = cam.project(a.head);
            let m = fixed.project([0.0, 0.0, 0.0]);
            let along = fixed.project([1.0, 0.0, 0.0]);
            let x = ((q[0] - m[0]) * (along[0] - m[0]) + (q[1] - m[1]) * (along[1] - m[1]) + (q[2] - m[2]) * (along[2] - m[2])) / (along[0] - m[0]).hypot(along[1] - m[1]).hypot(along[2] - m[2]).powi(2);
            assert!(x.abs() < 1e-6, "head at {x} along the machine at {i}");
            // A point fixed in the machine looks the same however the tube is turned and fed.
            let pt = [123.0, -40.0, 17.0];
            let (u, v) = (cam.project(cam.from_machine(pt)), fixed.project(pt));
            assert!((0..3).all(|j| (u[j] - v[j]).abs() < 1e-9), "{u:?} {v:?}");
            assert_eq!(machine_box(&p, &r, &cam), machine_box(&p, &r, &fixed));
            // The chuck's jaws stay clear of the front chuck.
            assert!(k.end - JAW_GRIP * k.g - a.slide() >= (REST_AT + REST_LEN / 2.0 + CHUCK_CLEAR) * k.g - 1e-9);
            // TU15: the head stays above the tube, on moves too.
            let (c, sn) = (a.roll.to_radians().cos(), a.roll.to_radians().sin());
            assert!(a.head[1] * sn + a.head[2] * c > 0.0, "head under the tube at {i}: {:?} roll {}", a.head, a.roll);
        }
        // Fed out to the Side hole at 450, back in to 300 and to 100.
        let fed = |n: usize| r.at(&p.section, r.cuts[n].pierce).unwrap().slide();
        assert!((fed(1) - 450.0).abs() <= 6.0 && (fed(2) - 300.0).abs() <= 6.0 && (fed(3) - 100.0).abs() <= 6.0, "{} {} {}", fed(1), fed(2), fed(3));
        let mp = machine_picture(&p, &r, &Camera { slide: 300.0, ..fixed }, false);
        assert!(!mp.behind.is_empty() && !mp.front.is_empty() && !mp.bar.tris.is_empty());
        // Seen from the left the part is nearer than the bar.
        assert!(mp.bar_first);
    }

    /// TU19, TU20: a mitre's long point is at the part's length and its
    /// short side shorter by the section × the angle's tangent; the tool
    /// lies in the end's plane, leant back over the part by a bevel.
    #[test]
    fn a_mitred_end_keeps_the_length_at_its_long_point_and_tilts_the_tool() {
        let mut p = square();
        let t30 = 30f64.to_radians().tan();
        p.set_end(true, EndCut { side: 30.0, ..Default::default() }).unwrap();
        // Seen from the Side: the Bottom the long side, the Top short.
        assert!((end_x(&p, true, 0.0, -25.0) - 600.0).abs() < 1e-9);
        assert!((end_x(&p, true, 0.0, 25.0) - (600.0 - 50.0 * t30)).abs() < 1e-9);
        assert!((shortest(&p) - (600.0 - 50.0 * t30)).abs() < 1e-9);
        assert_eq!(end_x(&p, false, 7.0, 25.0), 0.0, "the left end is still square");
        let e = end_normal(&p, true);
        let path = end_path(&p, true);
        for c in &path {
            assert!((c.p[0] - end_x(&p, true, c.p[1], c.p[2])).abs() < 1e-9);
            assert!(dot(c.tool, e).abs() < 1e-9, "the tool lies in the end's plane: {c:?}");
        }
        // On the Top the tool leans back over the part by the mitre; on the
        // Side (square to the plane's turn) it stands square to the skin.
        assert!((dot(path[0].tool, path[0].normal).acos().to_degrees() - 30.0).abs() < 1e-6);
        assert!(path[0].tool[0] < 0.0);
        let side = path.iter().find(|c| dist(c.normal, Face::Side.normal()) < 1e-9).unwrap();
        assert!(dist(side.tool, side.normal) < 1e-9);
        // A bevel: 20° out of the plane, leaning back over the part.
        p.set_end(true, EndCut { side: 30.0, bevel: 20.0, ..Default::default() }).unwrap();
        for c in end_path(&p, true) {
            assert!((dot(c.tool, e).asin().to_degrees() + 20.0).abs() < 1e-6, "{c:?}");
        }
        // The solid's cut face follows the tool: on the Top the inside edge
        // is the wall × tan(30° + 20°) further out than the outside.
        let inside = mesh(&p).into_iter().filter(|t| t.skin == Skin::End).flat_map(|t| t.p).filter(|q| q[0] > 300.0 && (q[2] - 22.0).abs() < 1e-9);
        let want = end_x(&p, true, 0.0, 25.0) + 3.0 * 50f64.to_radians().tan();
        assert!(inside.map(|q| (q[0] - want).abs()).fold(0.0, f64::max) < 1e-9);
        // The run cuts it: the separation cut is longer than the square start cut.
        let r = run(&p);
        assert!(r.cuts.last().unwrap().length > r.cuts[0].length);
        // The faces laid out flat: the Top ends short at the right.
        let top = &unrolled(&p)[0];
        assert!(top.ends[1].iter().all(|q| (q[0] - (600.0 - 50.0 * t30)).abs() < 1e-9), "{:?}", top.ends[1]);
        assert!(top.ends[0].iter().all(|q| q[0] == 0.0));
    }

    /// TU19, TU20, TU7: angles past what the head reaches and ends that
    /// would meet are refused, the end left as it was; features are kept
    /// clear of a slanted end.
    #[test]
    fn mitres_are_refused_past_the_heads_reach_and_features_kept_clear_of_them() {
        let mut p = square();
        assert!(p.set_end(false, EndCut { top: 61.0, ..Default::default() }).unwrap_err().contains("between −60° and 60°"));
        assert!(p.set_end(false, EndCut { bevel: -1.0, ..Default::default() }).unwrap_err().contains("0° to 45°"));
        // A bevel leaning the head past the skin on a steep mitre.
        assert!(p.set_end(false, EndCut { side: 60.0, bevel: 45.0, ..Default::default() }).unwrap_err().contains("inside the tube"));
        let sec = Section::new(Shape::Square, 50.0, None, 3.0, None).unwrap();
        let mut short = TubePart::new("S", 0, "", sec, 60.0, 1).unwrap();
        short.set_end(true, EndCut { side: 45.0, ..Default::default() }).unwrap();
        assert!(short.set_end(false, EndCut { side: 45.0, ..Default::default() }).unwrap_err().contains("would meet"));
        assert!(short.ends[0].is_square());
        // 45° at the left end: the Top starts 50 mm in, the Bottom at 0.
        p.set_end(false, EndCut { side: 45.0, ..Default::default() }).unwrap();
        p.add_feature(hole(On::Face(Face::Top), 40.0, 0.0, 12.0)).unwrap();
        p.add_feature(hole(On::Face(Face::Bottom), 10.0, 0.0, 12.0)).unwrap();
        let pr = problems(&p);
        assert_eq!(pr.len(), 1, "{pr:?}");
        assert_eq!((pr[0].feature, pr[0].rule), (0, "TU7"));
        assert!(pr[0].text.contains("runs 16 mm past the left end"), "{}", pr[0].text);
        assert_eq!(serde_json::from_str::<EndCut>(r#"{"side": 30}"#).unwrap(), EndCut { side: 30.0, ..Default::default() });
        assert!(serde_json::from_str::<EndCut>("\"saddle\"").is_err());
    }

    /// TU18: the head is drawn as a solid over the point it cuts, its tip
    /// just off it, painted light or for the night view.
    #[test]
    fn the_head_is_painted_for_the_light_view_or_the_night_one() {
        let p = square();
        let cam = Camera::default();
        let day = head_picture(&cam, &p.section, [300.0, 0.0, 25.0], [0.0, 0.0, 1.0], false);
        let night = head_picture(&cam, &p.section, [300.0, 0.0, 25.0], [0.0, 0.0, 1.0], true);
        assert!(day.faces.len() > 20 && day.faces.len() == night.faces.len());
        let q = cam.project([300.0, 0.0, 25.0]);
        assert_eq!(day.point, [q[0], q[1]]);
        assert!(day.tip[1] > day.point[1], "the tip stands above the point");
        let bright = |h: &HeadPic| h.faces.iter().map(|f| f.rgb.iter().map(|&c| f64::from(c)).sum::<f64>()).sum::<f64>() / h.faces.len() as f64;
        assert!(bright(&day) > bright(&night) + 60.0, "{} {}", bright(&day), bright(&night));
    }
}
