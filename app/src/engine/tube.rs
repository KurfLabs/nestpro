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
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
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
    pub fn name(self) -> &'static str {
        match self {
            Face::Top => "Top",
            Face::Side => "Side",
            Face::Bottom => "Bottom",
            Face::OtherSide => "Other side",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Face::Top => "top",
            Face::Side => "side",
            Face::Bottom => "bottom",
            Face::OtherSide => "other-side",
        }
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
        match self {
            Face::Top => [0.0, 0.0, 1.0],
            Face::Side => [0.0, -1.0, 0.0],
            Face::Bottom => [0.0, 0.0, -1.0],
            Face::OtherSide => [0.0, 1.0, 0.0],
        }
    }
    /// TU4: "across" on the face: up the face seen from outside with the
    /// bar running left to right.
    pub fn across(self) -> V3 {
        match self {
            Face::Top => [0.0, 1.0, 0.0],
            Face::Side => [0.0, 0.0, 1.0],
            Face::Bottom => [0.0, -1.0, 0.0],
            Face::OtherSide => [0.0, 0.0, -1.0],
        }
    }
    /// TU1: the angle round the tube the face looks out at (0 top, 90 side,
    /// 180 bottom, 270 other side), the same angles a round tube uses.
    pub fn angle(self) -> f64 {
        match self {
            Face::Top => 0.0,
            Face::Side => 90.0,
            Face::Bottom => 180.0,
            Face::OtherSide => 270.0,
        }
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

/// How a part's end is cut (TUB-7). Square only in this slice (TU9).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EndCut {
    #[default]
    Square,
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
        Ok(TubePart { name: name.into(), material, material_name: material_name.into(), section, length, qty, ends: [EndCut::Square; 2], features: vec![] })
    }

    /// Put a feature on the part (TU10): refused when its sizes can't be cut
    /// or it is placed the wrong way for the section. A face on a round tube
    /// is taken as its angle (TU1). Where it lands is for `problems` to say.
    pub fn add_feature(&mut self, mut f: Feature) -> Result<usize, String> {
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
        self.features.push(f);
        Ok(self.features.len() - 1)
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
        return Err(match part.features.len() {
            0 => format!("'{}' has no features.", part.name),
            n => format!("'{}' has features 1 to {n}: give one of them.", part.name),
        });
    }
    Ok(part.features.remove(k))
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
            let half = match face {
                Face::Top | Face::Bottom => s.height / 2.0,
                Face::Side | Face::OtherSide => s.width / 2.0,
            };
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
        // TU7: inside the length, the wall's width from each end.
        let (x0, x1) = (f.along - ru, f.along + ru);
        if x0 < web - 1e-6 {
            let at = if x0 < 0.0 { format!("runs {} mm past the left end", fmt(-x0)) } else { format!("is {} mm from the left end", fmt(x0)) };
            out.push(Problem { feature: k, rule: "TU7", text: format!("{name} {at}: keep at least {} mm (the wall) from an end; move it along.", fmt(web)) });
        }
        if x1 > part.length - web + 1e-6 {
            let at = if x1 > part.length { format!("runs {} mm past the right end", fmt(x1 - part.length)) } else { format!("is {} mm from the right end", fmt(part.length - x1)) };
            out.push(Problem { feature: k, rule: "TU7", text: format!("{name} {at}: keep at least {} mm (the wall) from an end; move it along.", fmt(web)) });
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
    let l = part.length;
    let at = |x: f64, q: [f64; 2]| [x, q[0], q[1]];
    let mut out = vec![];
    let n = outer.len();
    for i in 0..n {
        let j = (i + 1) % n;
        for (rg, skin, flip) in [(&outer, Skin::Outer, 1.0), (&inner, Skin::Inner, -1.0)] {
            let (a, b) = (rg[i], rg[j]);
            let nm = norm([0.0, (a.1[0] + b.1[0]) * flip, (a.1[1] + b.1[1]) * flip]);
            let (p0, p1, p2, p3) = (at(0.0, a.0), at(0.0, b.0), at(l, b.0), at(l, a.0));
            out.push(Tri { p: [p0, p1, p2], n: nm, skin, feature: 0 });
            out.push(Tri { p: [p0, p2, p3], n: nm, skin, feature: 0 });
        }
        // The end faces: the ring between the outer and inner outline.
        for (x, nx) in [(0.0, -1.0), (l, 1.0)] {
            let (o0, o1, i0, i1) = (at(x, outer[i].0), at(x, outer[j].0), at(x, inner[i].0), at(x, inner[j].0));
            out.push(Tri { p: [o0, o1, i1], n: [nx, 0.0, 0.0], skin: Skin::End, feature: 0 });
            out.push(Tri { p: [o0, i1, i0], n: [nx, 0.0, 0.0], skin: Skin::End, feature: 0 });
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
/// raises it (0: level; 90: from straight above).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub yaw: f64,
    pub pitch: f64,
}

impl Default for Camera {
    /// The starting view: the left end, the Top and the Side in sight.
    fn default() -> Camera {
        Camera { yaw: 28.0, pitch: 30.0 }
    }
}

impl Camera {
    /// Right, up and towards the eye.
    fn basis(&self) -> (V3, V3, V3) {
        let (y, p) = (self.yaw.to_radians(), self.pitch.clamp(-89.9, 89.9).to_radians());
        let e = [-y.sin() * p.cos(), -y.cos() * p.cos(), p.sin()];
        let r = [y.cos(), -y.sin(), 0.0];
        (r, cross(e, r), e)
    }
    /// A point on the drawing (x right, y up) and how near the eye it is.
    pub fn project(&self, p: V3) -> [f64; 3] {
        let (r, u, e) = self.basis();
        [dot(p, r), dot(p, u), dot(p, e)]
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
        let mut run: Vec<[f64; 2]> = vec![];
        let path = cut_path(part, k);
        for w in path.windows(2) {
            if cam.sees(norm(add(w[0].normal, w[1].normal))) {
                if run.is_empty() {
                    let q = cam.project(w[0].p);
                    run.push([q[0], q[1]]);
                }
                let q = cam.project(w[1].p);
                run.push([q[0], q[1]]);
            } else if !run.is_empty() {
                pic.paths.push(PathRun { feature: k, pts: std::mem::take(&mut run) });
            }
        }
        if !run.is_empty() {
            pic.paths.push(PathRun { feature: k, pts: run });
        }
    }
    // The face names, on each face that faces the eye (on a round tube, at
    // its four angles), where its features leave the most room.
    let s = &part.section;
    for face in Face::ALL {
        let (a, n) = (face.angle(), face.normal());
        if !cam.sees(n) || dot(n, cam.basis().2) < 0.2 {
            continue;
        }
        let half = match face {
            Face::Top | Face::Bottom => s.height / 2.0,
            Face::Side | Face::OtherSide => s.width / 2.0,
        };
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

// ---------------------------------------------------------------------------
// Faces laid out flat (TUB-5, for later)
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
}

/// The part's faces laid out flat, each with its features: the four faces
/// of square and rectangular tube; a round tube's surface as one band, its
/// y the distance round from the top the way the angle runs.
pub fn unrolled(part: &TubePart) -> Vec<Band> {
    let s = &part.section;
    if s.shape == Shape::Round {
        let feats = part.features.iter().enumerate().map(|(k, f)| (k, flat_outline(s, f))).collect();
        return vec![Band { name: "Round".into(), length: part.length, lo: 0.0, hi: s.perimeter(), features: feats }];
    }
    Face::ALL
        .iter()
        .map(|&face| {
            let half = s.flat_half(face);
            let feats = part.features.iter().enumerate().filter(|(_, f)| f.on == On::Face(face)).map(|(k, f)| (k, flat_outline(s, f))).collect();
            Band { name: face.name().into(), length: part.length, lo: -half, hi: half, features: feats }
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
}
