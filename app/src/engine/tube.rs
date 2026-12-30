//! Tube parts (ADR 0009; FEATURES TUB-2, TUB-3, TUB-4, TUB-6): a part made
//! on a tube, angle or channel section, its length, its two end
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

mod cope;
pub mod order;
pub mod pattern;
pub(crate) mod contour;
pub(crate) mod entry;
pub use entry::{StraightLead,arc::{ArcLead,Lead}};
mod finish;
pub(in crate::engine) mod slot;
pub use finish::{ClosingSpans, FinishBasis, FinishPlan, ProjectionReading};
pub(in crate::engine) mod surface;
mod marks;
mod mark_heights;
pub use mark_heights::MarkHeights;
mod mark_joins;
pub use mark_joins::MarkJoins;
pub(super) use mark_joins::mark_paths;
pub(crate) mod profile;
pub(in crate::engine) mod pivot;
pub use profile::EndProfile;
pub use marks::{Label,parse_mark, MAX_MARK_POINTS};
pub(in crate::engine) mod radial;
mod revision;
mod roll;
mod reverse;
pub use roll::Roll;
pub use revision::{Revision, copy_name, revise_part};
pub(super) use revision::revise_stock;
mod repairs;
mod wall;
mod web;
pub use web::WebCheck;
mod weld;
pub use weld::{Weld, WeldCheck, WeldLine};
pub mod stock;
pub mod head;
pub mod precision;
pub mod readings;
pub use wall::{EndWalls, Wall};
pub(in crate::engine) use wall::Inside;
pub use repairs::{EndAdjustment, EndRepair};
pub(super) mod start;
pub(super) mod projection;
mod steps;
mod corner;
pub use steps::{EndStep, StepKind, MAX_STEPS};
mod open;
pub use cope::Cope;
mod tabs;
pub use tabs::{MAX_TABS, Tabs, TabSpan, feature_path, flat_tabs};

/// A point or a direction in the part's frame.
pub type V3 = [f64; 3];

pub(super) fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(super) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(super) fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub(super) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(super) fn norm(a: V3) -> V3 {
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
#[serde(rename_all = "kebab-case")]
pub enum Shape {
    Round,
    Square,
    Rectangular,
    FlatOval,
    Angle,
    AngleMirrored,
    Channel,
    CChannel,
    CChannelMirrored,
}

impl Shape {
    pub const ALL: [Shape; 9] = [
        Self::Round, Self::Square, Self::Rectangular, Self::FlatOval, Self::Angle, Self::AngleMirrored,
        Self::Channel, Self::CChannel, Self::CChannelMirrored,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Shape::Round => "round",
            Shape::Square => "square",
            Shape::Rectangular => "rectangular",
            Shape::FlatOval => "flat-oval",
            Shape::Angle => "angle",
            Shape::AngleMirrored => "angle-mirrored",
            Shape::Channel => "channel",
            Shape::CChannel => "c-channel",
            Shape::CChannelMirrored => "c-channel-mirrored",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Shape::Round => "Round tube",
            Shape::Square => "Square tube",
            Shape::Rectangular => "Rectangular tube",
            Shape::FlatOval => "Flat oval tube",
            Shape::Angle => "Angle (L)",
            Shape::AngleMirrored => "Mirrored angle",
            Shape::Channel => "Channel (U)",
            Shape::CChannel => "Channel (C)",
            Shape::CChannelMirrored => "Mirrored C",
        }
    }
    pub fn is_open(self) -> bool {
        !matches!(self, Self::Round | Self::Square | Self::Rectangular | Self::FlatOval)
    }
    pub fn fixed_radius(self) -> bool {
        matches!(self, Self::Round | Self::FlatOval)
    }
    /// TL475. Ordinary face dimensions need a flat. The returns of a
    /// flat oval are continuous arcs which an entered contour can cross.
    pub fn faces(self) -> &'static [Face] {
        if self == Self::FlatOval { &[Face::Top, Face::Bottom] } else { self.boundary_faces() }
    }
    /// TL181, TU821. Cardinal stations on closed profiles. On open
    /// stock the first and last faces begin and end at a free edge.
    pub(in crate::engine) fn boundary_faces(self) -> &'static [Face] {
        use Face::*;
        match self {
            Self::Angle => &[Side, Bottom],
            Self::AngleMirrored => &[Bottom, OtherSide],
            Self::Channel => &[Side, Bottom, OtherSide],
            Self::CChannel => &[Top, Side, Bottom],
            Self::CChannelMirrored => &[Bottom, OtherSide, Top],
            _ => &Face::ALL,
        }
    }
    pub fn face_choices(self) -> String {
        self.faces().iter().map(|f| f.key()).collect::<Vec<_>>().join(", ")
    }
    pub fn parse(s: &str) -> Result<Shape, String> {
        match s.trim().to_lowercase().replace(['_', ' '], "-").as_str() {
            "circular" | "pipe" => Ok(Shape::Round),
            "rectangle" | "rect" => Ok(Shape::Rectangular),
            "flatoval" | "obround" => Ok(Shape::FlatOval),
            "l" | "l-angle" => Ok(Shape::Angle),
            "u" | "u-channel" => Ok(Shape::Channel),
            "c" => Ok(Shape::CChannel),
            key => Self::ALL.into_iter().find(|s| s.key() == key).ok_or_else(|| {
                format!("Unknown section '{key}'. Choose {}.", Self::ALL.map(Self::key).join(", "))
            }),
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
    /// Outside bend radius. An omitted value follows TU2 or TU35.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner: Option<f64>,
    /// Open sections can have a rolled inside fillet and rounded free toes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toe: Option<f64>,
    /// TU940. A sheared angle leg has a square edge even when the other toe is rolled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub square_toe: Option<Face>,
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
        Self::with_radii(shape, width, height, wall, corner, None, None)
    }

    pub fn with_radii(shape: Shape, width: f64, height: Option<f64>, wall: f64, corner: Option<f64>, root: Option<f64>, toe: Option<f64>) -> Result<Section, String> {
        let height = match shape {
            Shape::Round | Shape::Square => width,
            _ => height.ok_or_else(|| format!("{} needs its height as well as its width (height=…).", shape.name()))?,
        };
        if !size_ok(width) || !size_ok(height) {
            return Err(format!("The section's outside sizes must be more than 0 mm (gave {} × {}).", fmt(width), fmt(height)));
        }
        if !size_ok(wall) {
            return Err(format!("The wall must be more than 0 mm thick (gave {}).", fmt(wall)));
        }
        let s = Section { shape, width, height, wall, corner, root, toe, square_toe: None };
        if shape.is_open() {
            s.check_open()?;
            return Ok(s);
        }
        if (root.is_some() && shape.fixed_radius()) || toe.is_some() {
            return Err("Root radius needs box, angle or channel stock. Toe radius needs angle or channel.".into());
        }
        let small = width.min(height);
        if wall * 2.0 >= small {
            return Err(format!("A {} mm wall fills a {} mm tube: the wall must be less than half the smallest outside size ({} mm). Give a thinner wall or a bigger section.", fmt(wall), fmt(small), fmt(small / 2.0)));
        }
        if shape == Shape::FlatOval {
            if width <= height {
                return Err("A flat oval needs width greater than height. Use round tube for equal sizes.".into());
            }
            if corner.is_some() {
                return Err("A flat oval has semicircular sides. Leave corner out, the radius is half the height.".into());
            }
            return Ok(s);
        }
        if shape == Shape::Round {
            if corner.is_some() {
                return Err("A round tube has no corner radius: leave corner out.".into());
            }
            return Ok(s);
        }
        if let Some(r) = corner {
            if !r.is_finite() || r < 0.0 {
                return Err(format!("The corner radius must be 0 mm or more (gave {}).", fmt(r)));
            }
        }
        let r = s.corner_radius();
        // TU938. A box can have extra metal at the inside corners.
        if let Some(inner) = root
            && (!inner.is_finite() || inner < 0. || inner + wall < r - 1e-8 || (inner + wall) * 2. >= small)
        {
            return Err("Choose an inside radius that clears the outside bend and leaves a flat in the bore.".into());
        }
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
            Shape::FlatOval => self.height / 2.0,
            shape if shape.is_open() => self.corner.unwrap_or(0.0),
            _ => self.corner.unwrap_or(CORNER_PER_WALL * self.wall),
        }
    }

    /// The inside corner radius (0 when the wall is thicker than the corner).
    pub fn inner_corner(&self) -> f64 {
        self.root.unwrap_or_else(|| (self.corner_radius() - self.wall).max(0.0))
    }

    pub fn with_square_toe(mut self, toe: Option<Face>) -> Result<Self, String> {
        if let Some(face) = toe
            && (!matches!(self.shape, Shape::Angle | Shape::AngleMirrored) || !self.shape.faces().contains(&face))
        {
            return Err("Choose an angle leg for the square toe.".into());
        }
        self.square_toe = toe;
        Ok(self)
    }

    pub fn checked(&self) -> Result<Self, String> {
        Self::with_radii(self.shape, self.width, Some(self.height), self.wall, self.corner, self.root, self.toe)?
            .with_square_toe(self.square_toe)
    }

    pub(in crate::engine) fn toe_at(&self, last: bool) -> f64 {
        let faces = self.shape.faces();
        let index = if last { faces.len() - 1 } else { 0 };
        if self.square_toe == Some(faces[index]) { 0. } else { self.toe_radius() }
    }

    pub fn toe_radius(&self) -> f64 {
        self.toe.unwrap_or(0.0)
    }

    /// "Ø48.3 × 3", "50 × 50 × 3", "80 × 40 × 3 R5" (the radius when given).
    pub fn label(&self) -> String {
        let prefix = match self.shape {
            Shape::FlatOval => "Flat oval ",
            Shape::Angle => "L ",
            Shape::AngleMirrored => "L mirrored ",
            Shape::Channel => "U ",
            Shape::CChannel => "C ",
            Shape::CChannelMirrored => "C mirrored ",
            _ => "",
        };
        format!("{prefix}{}",self.dimensions())
    }

    /// With the shape name already shown, keep the dimensions distinct
    /// even for gauges and radii less than a hundredth apart.
    pub fn dimensions(&self) -> String {
        if self.shape == Shape::Round { return format!("Ø{} × {}", self.width, self.wall); }
        let mut label = format!("{} × {} × {}", self.width, self.height, self.wall);
        for (r, kind) in [(self.corner, "R"), (self.root, "root R"), (self.toe, "toe R")] {
            if let Some(r) = r { label.push_str(&format!(" {kind}{r}")); }
        }
        if let Some(face) = self.square_toe { label.push_str(&format!(" · {} square toe", face.name())); }
        label
    }

    fn half_span(&self, face: Face) -> f64 {
        0.5 * match face {
            Face::Top | Face::Bottom => self.width,
            Face::Side | Face::OtherSide => self.height,
        }
    }

    /// Across limits in the full face's coordinates. A through feature
    /// needs flat material on the inside as well (TU6, TU36).
    pub fn flat_limits(&self, face: Face, through: bool) -> (f64, f64) {
        let half = self.half_span(face);
        let mut bend = self.corner_radius();
        if !self.shape.is_open() {
            // TU6. A through cut also needs clearance on the inside of a box.
            if through && matches!(self.shape, Shape::Square | Shape::Rectangular) {
                bend = bend.max(self.wall + self.inner_corner());
            }
            return (bend - half, half - bend);
        }
        if through {
            bend = bend.max(self.wall + self.inner_corner());
        }
        let toe = if through && self.square_toe != Some(face) { self.toe_radius() } else { 0.0 };
        let faces = self.shape.faces();
        let lo = if faces.last() == Some(&face) { toe } else { bend };
        let hi = if faces.first() == Some(&face) { toe } else { bend };
        (lo - half, half - hi)
    }

    /// TU822. A semicircle occupies half the circumference of a circle
    /// of the minor diameter. A face feature still uses flat_limits.
    fn curved_band(&self, face: Face) -> bool {
        self.shape == Shape::FlatOval && matches!(face, Face::Side | Face::OtherSide)
    }
    fn band_limits(&self, face: Face) -> (f64, f64) {
        if self.curved_band(face) {
            let h = std::f64::consts::FRAC_PI_2 * self.corner_radius();
            (-h, h)
        } else {
            self.flat_limits(face, false)
        }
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
            shape if shape.is_open() => {
                let faces = shape.faces();
                let flats = faces.iter().map(|&f| 2.0 * self.half_span(f)).sum::<f64>();
                flats - (faces.len() - 1) as f64 * (2.0 - std::f64::consts::FRAC_PI_2) * r
            }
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
    pub fn key(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Side => "side",
            Self::Bottom => "bottom",
            Self::OtherSide => "other-side",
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
    /// TU80. Look down a fixed tool at this rotation. Across is a chord offset.
    Projected(f64),
}

impl On {
    /// TU881. Look along the normal of a flat, the reference radius
    /// of a wrap or the common direction of a projected cut.
    pub fn wall_view(self) -> Camera {
        let a = match self {
            On::Face(face) => face.angle(),
            On::Around(a) | On::Projected(a) => a.rem_euclid(360.),
        };
        let (yaw, pitch) = if a <= 180. { (0., 90. - a) } else { (180., a - 270.) };
        Camera { yaw, pitch: pitch.clamp(-89.9, 89.9), roll: 0., slide: 0. }
    }
}

impl On {
    pub fn label(&self) -> String {
        match self {
            On::Face(f) => f.name().to_string(),
            On::Around(a) => format!("{}° round", fmt(*a)),
            On::Projected(a) => format!("{}° round, fixed head",fmt(*a)),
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
    /// A continuous surface stroke relative to its anchor, in drawing mm.
    Mark {
        points: Vec<[f64;2]>,
        #[serde(default, skip_serializing_if = "MarkJoins::is_empty")]
        joins: MarkJoins,
        #[serde(default, skip_serializing_if = "MarkHeights::is_empty")]
        heights: MarkHeights,
    },
    /// TU105. One simple, closed outline, measured in the same
    /// drawing coordinates as a mark. It can cross a box corner or an open-section heel.
    Contour { points: Vec<[f64;2]> },
    /// TU112. A straight cut in the waste of the next opening.
    ScrapSplit { length: f64 },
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
            Kind::Mark { .. } => "mark",
            Kind::Contour { .. } => "contour",
            Kind::ScrapSplit { .. } => "scrap-split",
            Kind::Slot { .. } => "slot",
            Kind::Rectangle { .. } => "rectangle",
        }
    }
    /// "Ø12 hole", "40 × 10 slot at 30°", "30 × 20 rectangle R3".
    pub fn label(&self) -> String {
        match self {
            Kind::Hole { diameter } => format!("Ø{} hole", fmt(*diameter)),
            Kind::Mark{points,joins,..} if !joins.is_empty()=>format!("Mark · {} points · {} spans",points.len(),joins.spans()),
            Kind::Mark{points,..}=>format!("Mark · {} points",points.len()),
            Kind::Contour{points}=>format!("Contour · {} points",points.len()),
            Kind::ScrapSplit{length}=>format!("{} mm scrap split",fmt(*length)),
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
            Kind::Mark{points,joins,..}=>{
                marks::check(points)?;
                return joins.check(points.len());
            }
            Kind::Contour{points}=>return contour::check(points),
            Kind::ScrapSplit{length}=>return contour::split_length(*length),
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
            Kind::Mark{points,..} | Kind::Contour{points}=>return points.clone(),
            Kind::ScrapSplit{length}=>return vec![[-0.5*length,0.],[0.5*length,0.]],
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
            Kind::ScrapSplit{length}=>(0.5*length,0.),
            Kind::Mark{points,..} | Kind::Contour{points}=>points.iter().fold((0_f64,0_f64),|(x,y),v|(x.max(v[0].abs()),y.max(v[1].abs()))),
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
    // TU771. Opposite points on a complete circle must pair exactly so
    // a half-turn keeps the same chords at a tab or an explicit entry.
    let n = if (a1 - a0).abs() == 360. { n.next_multiple_of(2) } else { n };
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
    /// TU139. Bearing from the centre in the opening’s own drawing plane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_angle: Option<f64>,
    /// TU157, TU783. Entry in the opening plane. Omit for automatic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<Lead>,
    /// TU177, TU194. Closing spans on a flat opening or a projected hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<ClosingSpans>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tabs: Option<Tabs>,
    pub kind: Kind,
    pub on: On,
    /// TU4: from the part's left end to the feature's centre, along the bar.
    pub along: f64,
    /// TU4: from the face's centre line to the feature's centre, across the
    /// face, or the fixed head centre line. Zero on wrapped features.
    #[serde(default)]
    pub across: f64,
}

/// TU751. The drawing origin of a feature in the right-end view.
/// This point locates the feature. Its entry and pierce are separate.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct SectionReference {
    pub outside_mm: V3,
    pub tool: V3,
    pub bearing_deg: Option<f64>,
}

impl Feature {
    pub fn section_reference(&self, s: &Section) -> Option<SectionReference> {
        if !self.across.is_finite() || !self.along.is_finite() {
            return None;
        }
        match self.on {
            On::Face(face) => {
                if s.shape == Shape::Round || !s.shape.faces().contains(&face) {
                    return None;
                }
                let (lo, hi) = s.flat_limits(face, false);
                if !(lo..=hi).contains(&self.across) {
                    return None;
                }
            }
            On::Projected(a) | On::Around(a) => {
                if s.shape != Shape::Round
                    || !a.is_finite()
                    || matches!(self.on, On::Projected(_)) && self.across.abs() >= 0.5 * s.width
                {
                    return None;
                }
            }
        }
        let (outside_mm, normal) = place(s, self, [0., 0.]);
        let tool = match self.on {
            On::Projected(a) => normal_at(a),
            _ => normal,
        };
        let bearing_deg =
            (s.shape == Shape::Round).then(|| (-normal[1]).atan2(normal[2]).to_degrees().rem_euclid(360.));
        Some(SectionReference { outside_mm, tool, bearing_deg })
    }
}

impl Feature {
    /// "Ø12 hole on Top at 150 along" (and across when not on the centre line).
    pub fn label(&self) -> String {
        let across = if self.across == 0.0 { String::new() } else { format!(", {} across", fmt(self.across)) };
        let mut label = format!("{} on {} at {} along{across}", self.kind.label(), self.on.label(), fmt(self.along));
        if let Kind::Mark { heights, .. } = &self.kind && !heights.is_empty() {
            label.push_str(&format!(" · {}", heights.label()));
        }
        if let Some(a)=self.entry_angle {label.push_str(&format!(" · entry {}°",fmt(a)));}
        if let Some(a) = self.arc_lead() {
            label.push_str(&format!(" · entry arc R{} · {}°",fmt(a.radius_mm),fmt(a.sweep_deg)));
        }
        if let Some(l) = self.straight_lead() {
            label.push_str(&format!(" · lead {} mm at {}°", fmt(l.length_mm), fmt(l.angle)));
        }
        if let Some(v) = &self.finish {
            if v.rectangle_reading.is_some() { label.push_str(" · measured returns"); }
            if v.arc_spacing.is_some() { label.push_str(" · measured arc spacing"); }
            label.push_str(&format!(" · finish {} / {} mm", fmt(v.begin_mm), fmt(v.last_mm)));
            if v.projection_reading.is_some() { label.push_str(" · measured wall guide"); }
            if v.cap_run_mm > 0. {
                let source = if v.cap_reading.is_some() { "measured caps" } else { "cap run" };
                label.push_str(&format!(" · {source} {:.6} mm", v.cap_run_mm));
            }
        }
        if let Some(t) = &self.tabs {
            let mode = match (t.individual(),t.optional) {
                (true, true) => "individual optional ",
                (true, false) => "individual ",
                (false, true) => "optional ",
                (false, false) => "",
            };
            let suffix = if t.count == 1 { "" } else { "s" };
            label.push_str(&format!(" · {} {mode}tab{suffix} × {} mm", t.count, fmt(t.width)));
        }
        label
    }
}

/// How a part's end is cut (TUB-7): square, a mitre seen from the Top
/// and/or from the Side (TU19), and a bevel for a weld (TU20). All 0 is a
/// square end.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct EndCut {
    /// TU133. Outside distance in mm from Top toward Side, for a closed end.
    #[serde(skip_serializing_if="Option::is_none")]
    pub start_at_mm:Option<f64>,
    /// TU138. Disambiguate a returned profile by its setback at that station.
    #[serde(skip_serializing_if="Option::is_none")]
    pub start_setback_mm:Option<f64>,
    /// TU202. Extra straight span next to each rounded box corner.
    #[serde(skip_serializing_if="Option::is_none")]
    pub corner_run_mm:Option<f64>,
    /// TU19: the end turned seen from the Top, degrees; + makes the Side
    /// the short side at this end.
    pub top: f64,
    /// TU19: the end turned seen from the Side, degrees; + makes the Top
    /// the short side at this end.
    pub side: f64,
    /// TU20: the cut leaning back from the end's plane, degrees, so the
    /// outside is shorter than the inside (a weld's V).
    pub bevel: f64,
    /// TU71. Keep the tool transverse to the bar and fit the limiting
    /// edge of the wall instead of inclining the head with the plane.
    #[serde(skip_serializing_if="std::ops::Not::not")]
    pub radial: bool,
    /// TU63. The first and last free legs in outside strip order.
    #[serde(skip_serializing_if="cope::empty")]
    pub copes: [Option<Cope>;2],
    /// TU940. Quarter round on the angle's square toe, through the leg.
    #[serde(skip_serializing_if="Option::is_none")]
    pub tip_radius: Option<f64>,
    /// TU74. Full-depth shoulders on box tube, in editing order.
    #[serde(skip_serializing_if="steps::empty")]
    pub steps: [Option<EndStep>;MAX_STEPS],
    /// TU98. Developed profile of the wall, with no machine settings.
    #[serde(skip_serializing_if="Option::is_none")]
    pub profile:Option<std::sync::Arc<EndProfile>>,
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
                start_at_mm: Option<f64>,
                #[serde(default)]
                start_setback_mm: Option<f64>,
                #[serde(default)]
                corner_run_mm: Option<f64>,
                #[serde(default)]
                top: f64,
                #[serde(default)]
                side: f64,
                #[serde(default)]
                bevel: f64,
                #[serde(default)]
                radial: bool,
                #[serde(default)]
                copes: [Option<Cope>;2],
                #[serde(default)]
                tip_radius: Option<f64>,
                #[serde(default)]
                steps: [Option<EndStep>;MAX_STEPS],
                #[serde(default)]
                profile:Option<std::sync::Arc<EndProfile>>,
            },
        }
        match Saved::deserialize(d)? {
            Saved::Name(n) if n == "square" => Ok(EndCut::default()),
            Saved::Name(n) => Err(serde::de::Error::custom(format!("'{n}' isn't an end cut this version knows (square, or top, side and bevel in degrees)"))),
            Saved::Cut { start_at_mm, start_setback_mm, corner_run_mm, top, side, bevel, radial, copes, tip_radius, steps, profile } => Ok(EndCut { start_at_mm, start_setback_mm, corner_run_mm, top, side, bevel, radial, copes, tip_radius, steps, profile }),
        }
    }
}

/// TU19: the steepest mitre, degrees, either way; TU20: the steepest bevel
/// (both estimates: what a tilting head reaches).
pub const MITRE_MAX: f64 = 60.0;
pub const BEVEL_MAX: f64 = 45.0;

impl EndCut {
    /// A chosen start requires a separate cut even if it is square.
    pub fn can_share_start(&self) -> bool { self.start_at_mm.is_none() && self.corner_run_mm.is_none() && self.is_square() }

    pub fn is_square(&self) -> bool {
        self.profile.is_none() && !self.coped() && !self.stepped() && self.top == 0.0 && self.side == 0.0 && self.bevel == 0.0
    }

    /// "Square", "Mitre 30° seen from the Side", "Mitre 15° from the Top,
    /// 30° from the Side · bevel 30°".
    pub fn label(&self) -> String {
        if let Some(p)=&self.profile{return format!("End profile · {} points",p.points.len())}
        if self.stepped() {return self.step_label();}
        if let Some(r) = self.tip_radius { return format!("Rounded leg end R{} mm", fmt(r)); }
        if self.coped() {
            return self.copes.iter().flatten().map(|c| {
                let mut s=format!("{} set back {} mm, land {} mm", c.leg.name(),fmt(c.setback),fmt(c.land));
                if c.chamfer>0.0 {s+=&format!(", chamfer {} mm",fmt(c.chamfer));}
                s
            }).collect::<Vec<_>>().join(" · ");
        }
        let mitre = match (self.top != 0.0, self.side != 0.0) {
            (false, false) => "Square".to_string(),
            (true, false) => format!("Mitre {}° seen from the Top", fmt(self.top)),
            (false, true) => format!("Mitre {}° seen from the Side", fmt(self.side)),
            (true, true) => format!("Mitre {}° from the Top, {}° from the Side", fmt(self.top), fmt(self.side)),
        };
        if self.radial { return format!("{mitre} · radial cut"); }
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
    /// TU394. Preserve the source drawing label. Geometry stays in mm.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cad_inch: bool,
    /// TU476. Extra precision at a rounded stock plane does not change the stock size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flat_readings: Option<precision::FlatReadings>,
    /// TU496. Measured positions tied to the left and right end definitions.
    #[serde(default,skip_serializing_if="readings::empty")]
    pub end_readings: readings::Ends,
    /// TU330. Required nominal web between openings in mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_web: Option<f64>,
    /// TU337. Requested orientation on closed stock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weld: Option<Weld>,
    /// TU168. Original import decisions, retained through editing and saving.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub import_repairs: Vec<EndRepair>,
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
        Ok(TubePart { name: name.into(), material, material_name: material_name.into(), section, length, qty, ends: Default::default(), features: vec![], cad_inch: false, flat_readings: None, end_readings:Default::default(), min_web: None, weld: None, import_repairs: vec![] })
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
        let mut ends = self.ends.clone();
        ends[usize::from(right)] = cut;
        self.set_ends(ends)
    }

    /// Both ends at once (left, right), checked as a pair; neither changes
    /// when one is refused.
    pub fn set_ends(&mut self, ends: [EndCut; 2]) -> Result<(), String> {
        for e in &ends {
            e.check()?;
            e.check_copes(&self.section)?;
            e.check_radial(&self.section)?;
            e.check_steps(&self.section)?;
            e.check_corner_run(&self.section)?;
            e.check_profile(&self.section)?;
            if e.start_setback_mm.is_some_and(|d|!d.is_finite() || d<0. || d>self.length || e.profile.is_none() || e.start_at_mm.is_none()) {
                return Err("Give a start setback only on a measured end with start_at set, between 0 and the part length.".into());
            }
        }
        if ends.iter().any(|e|e.profile.is_some()) && ends.iter().any(|e|!e.radial && (e.top!=0.||e.side!=0.||e.bevel!=0.)) {
            return Err("Use a transverse cut at both ends with a measured profile. Clear any bevel or use a radial mitre.".into());
        }
        let mut p = self.clone();
        p.ends = ends.clone();
        for right in [false,true] {
            if ends[usize::from(right)].start_at_mm.is_some() {
                start::apply(&p,right,&mut end_outline(&p,right))?;
            }
        }
        cope::strip::check(&p)?;
        if shortest(&p) <= 1e-6 {
            return Err(format!(
                "At {} mm long the two ends would meet inside the part: make the part longer or the mitres less steep.",
                fmt(self.length)
            ));
        }
        // TU502. Only discard readings on a successful end edit.
        for (i, end) in ends.iter().enumerate() {
            if self.ends[i] != *end {
                self.end_readings[i] = None;
            }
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
            (Shape::Round, On::Around(a) | On::Projected(a)) if !a.is_finite() => return Err("around must be a number of degrees.".into()),
            (Shape::Round, On::Around(a)) => f.on = On::Around(a.rem_euclid(360.0)),
            (Shape::Round, On::Projected(a)) => {
                f.on=On::Projected(a.rem_euclid(360.));
                projection::check(&self.section,&f)?;
            }
            (shape, On::Around(_) | On::Projected(_)) => return Err(format!("{} has faces. Give face={} or choose another of its faces ({}).", shape.name(), shape.faces()[0].key(), shape.face_choices())),
            (Shape::FlatOval, On::Face(Face::Side | Face::OtherSide)) => return Err(
                "A flat oval has top and bottom flats. Use one as the anchor for a contour over a curved side.".into()
            ),
            (shape, On::Face(face)) if !shape.faces().contains(&face) => return Err(format!(
                "{} is open on {}. Choose a face with metal ({}) or change the section orientation.", shape.name(), face.name(), shape.face_choices()
            )),
            _ => {}
        }
        mark_heights::path(&self.section, &f)?;
        if matches!(f.on,On::Around(_)) && f.across != 0.0 {
            return Err("On a round tube the angle round it places a feature: give around=… (0 top, 90 side, 180 bottom, 270 other side) and leave across out.".into());
        }
        if let Some(a)=f.entry_angle {
            if !a.is_finite() || a.abs()>360. {
                return Err("Choose an entry angle between −360° and 360° from positive Along toward Across.".into());
            }
            f.entry_angle=Some(a.rem_euclid(360.));
            entry::approach(&f,1.)?;
        }
        if f.lead.is_some() {
            let (contact,pierce) = f.entry_points(1.)?;
            if let Some(m) = f.straight_lead().and_then(|l|l.midpoint) {m.check(&self.section,&f,pierce,contact)?;}
        }
        if let Some(v) = &f.finish {
            v.check(&f, &self.section)?;
        }
        contour::placement(&self.section,&f)?;
        if let Some(tabs) = &f.tabs {
            tabs.check(&self.section, &f)?;
        }
        Ok(f)
    }

    /// The total cut length of the part's features, mm (the ends not yet).
    pub fn cut_length(&self) -> f64 {
        // + 0.0: a sum of nothing is -0.0.
        self.features.iter().filter(|f|!f.kind.marking()).map(|f| feature_path(&self.section, f).cut_length()).sum::<f64>() + 0.0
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
pub(super) fn place(s: &Section, f: &Feature, uv: [f64; 2]) -> (V3, V3) {
    let x = f.along + uv[0];
    match f.on {
        On::Face(face) => {
            let n = face.normal();
            let half = s.face_out(face);
            let p = add(add([x, 0.0, 0.0], mul(n, half)), mul(face.across(), f.across + uv[1]));
            (p, n)
        }
        On::Projected(a)=>projection::place(s,f,a,uv),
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
pub(super) fn outline_for(s: &Section, f: &Feature) -> Vec<[f64; 2]> {
    if matches!(f.on, On::Projected(_)) {return projection::outline(s,f)}
    let pts = f.placed_outline(TOL);
    if !matches!(f.on, On::Around(_)) {
        return pts;
    }
    // Chords no further than TOL from the surface: a step of at most this.
    let r = s.width / 2.0;
    let step = (8.0 * r * TOL).sqrt().max(0.2);
    let mut out = vec![];
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        // A long axial mark is a single straight line on the tube.
        let l = if f.kind.marking() { (b[1]-a[1]).abs() } else { (b[0] - a[0]).hypot(b[1] - a[1]) };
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
    feature_path(&part.section, f).points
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
fn end_slopes(e: &EndCut, right: bool) -> (f64, f64) {
    let (ky, kz) = (e.top.to_radians().tan(), -e.side.to_radians().tan());
    if right { (ky, kz) } else { (-ky, -kz) }
}

/// Greatest ky·y + kz·z on the stock. On open sections the opposite
/// direction can have a different reach (TL183).
pub(super) fn slope_reach(s: &Section, ky: f64, kz: f64) -> f64 {
    if s.shape.is_open() {
        return s.reach(ky, kz);
    }
    let r = s.corner_radius();
    (s.width / 2.0 - r) * ky.abs() + (s.height / 2.0 - r) * kz.abs() + r * ky.hypot(kz)
}

/// TU19: where an end's plane crosses the bar at (y, z), as x: the left
/// end's long point is at 0, the right end's at the part's length.
pub fn end_x(part: &TubePart, right: bool, y: f64, z: f64) -> f64 {
    if let Some(p)=&part.ends[usize::from(right)].profile{return profile::x(part,right,p,[y,z])}
    if part.ends[usize::from(right)].stepped() {
        return steps::at(part,right,[0.,y,z]);
    }
    if part.ends[usize::from(right)].radial {
        return radial::x(part,right,[y,z]);
    }
    if part.ends[usize::from(right)].coped() {
        let q=[0.,y,z];
        return cope::x(part,right,q,q);
    }
    let (ky, kz) = end_slopes(&part.ends[usize::from(right)], right);
    let c = if right { part.length - slope_reach(&part.section, ky, kz) } else { slope_reach(&part.section, -ky, -kz) };
    c + ky * y + kz * z
}

/// An end's plane's outward normal (−X at the left end, +X at the right
/// on a square end).
pub fn end_normal(part: &TubePart, right: bool) -> V3 {
    let (ky, kz) = end_slopes(&part.ends[usize::from(right)], right);
    let n = norm([1.0, -ky, -kz]);
    if right { n } else { mul(n, -1.0) }
}

/// The part at its shortest along the bar, from one end's plane to the
/// other's round the outer skin.
pub fn shortest(part: &TubePart) -> f64 {
    if part.ends.iter().any(|e|e.profile.is_some()){return profile::shortest(part)}
    if part.ends.iter().any(EndCut::stepped) {
        return steps::shortest(part);
    }
    if part.ends.iter().any(|end|end.radial) {
        return radial::shortest(part);
    }
    if part.ends.iter().any(EndCut::coped) && part.section.shape.is_open() {
        return cope::shortest(part);
    }
    let s = &part.section;
    let (l, r) = (end_slopes(&part.ends[0], false), end_slopes(&part.ends[1], true));
    let (cl, cr) = (slope_reach(s, -l.0, -l.1), part.length - slope_reach(s, r.0, r.1));
    cr - cl - slope_reach(s, l.0 - r.0, l.1 - r.1)
}

/// TU19, TU20: the tool's direction at a point of an end's cut with the
/// skin's outward normal `n`: in the end's plane, square to the cut's edge
/// (a mitre's cut face is the plane), then leant back over the part by the
/// bevel.
pub(super) fn end_tool(part: &TubePart, right: bool, n: V3) -> V3 {
    if part.ends[usize::from(right)].is_square() || part.ends[usize::from(right)].coped() || part.ends[usize::from(right)].radial {
        return n;
    }
    let e = end_normal(part, right);
    let t0 = norm(sub(n, mul(e, dot(n, e))));
    let b = part.ends[usize::from(right)].bevel.to_radians();
    norm(sub(mul(t0, b.cos()), mul(e, b.sin())))
}

/// TU37: an open section runs between free toes. TU14, TU19, TU20:
/// a tube's cut round the outer skin, at the left end or
/// the right: from the middle of Top (0° on a round tube) round the way
/// TU1's angle runs at separation, in reverse at the drawing start, on
/// the end's plane, the tool as `end_tool` (square to the skin on a square
/// end).
pub fn end_path(part: &TubePart, right: bool) -> Vec<CutPoint> {
    let mut path=end_outline(part,right);
    // Invalid saved selections must not become an alternative path.
    // set_ends reports the exact refusal on edit and before a program.
    if start::apply(part,right,&mut path).is_err(){return Vec::new();}
    path
}

fn end_outline(part: &TubePart, right: bool) -> Vec<CutPoint> {
    if let Some(p)=&part.ends[usize::from(right)].profile{return profile::cut(part,right,p)}
    let s = &part.section;
    if s.shape.is_open() {
        return open::end_path(part, right);
    }
    let (hw, hh) = (s.width / 2.0, s.height / 2.0);
    let r = if s.shape == Shape::Round { hw } else { s.corner_radius() };
    // Each corner's centre, in the order the angle runs: at 0° the normal
    // is +Z, at 90° −Y (TU1).
    let (cy, cz) = (hw - r, hh - r);
    let e = &part.ends[usize::from(right)];
    if pivot::applies(s,e) { return pivot::path(part,right); }
    let corners = [[-cy, cz], [-cy, -cz], [cy, -cz], [cy, cz]];
    // Steps no further than TOL from the arc.
    let path_r=if e.radial { r/e.top.abs().max(e.side.abs()).min(MITRE_MAX).to_radians().cos() } else {r};
    let n = if path_r > TOL { ((std::f64::consts::FRAC_PI_2 / (2.0 * (1.0 - TOL / path_r).acos())).ceil() as usize).max(1) } else { 1 };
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
    // TL184. In part coordinates X starts at separation. The two ends
    // turn in opposite directions, with increasing A at high X.
    if e.radial && r==0.0 { out = radial::sharp_path(part,right,&out); }
    if e.stepped() {out=steps::cut(part,right,&out);}
    out=e.divide_corners(s,out);
    if !right { out.reverse(); }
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
    pub marking:bool,
    pub path: Vec<CutPoint>,
    pub tabs: Vec<TabSpan>,
    pub length: f64,
    /// Arrival at the first point. Surface marks start moving immediately.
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

impl Run {
    pub fn pierces(&self) -> usize {
        self.cuts.iter().filter(|c|!c.marking).map(|c| 1 + c.tabs.len()).sum()
    }

    /// TU37. One piece with both end cuts, before any shared cut on a bar.
    pub fn cut_length(&self) -> f64 {
        self.cuts.iter().filter(|c|!c.marking).map(|c|c.length).sum()
    }
    pub fn mark_length(&self)->f64{
        self.cuts.iter().filter(|c|c.marking).map(|c|c.length).sum::<f64>()+0.
    }
}

/// What the head is doing at a moment of the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    Piercing,
    /// TU52. Cross the retained tab with the laser off.
    Tab,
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
            let (doing, f) = c.position_at(t);
            (doing, f, point_along(&c.path, f)?)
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
        let (path, tabs) = match cut {
            Cut::Start => (end_path(part, false), vec![]),
            Cut::Separation => (end_path(part, true), vec![]),
            Cut::Feature(k) => {
                let path = feature_path(s, &part.features[k]);
                (path.points, path.tabs)
            }
        };
        let (Some(&first), Some(&last)) = (path.first(), path.last()) else { continue };
        if let Some(a) = prev {
            t += move_length(s, (a.p, a.tool), (first.p, first.tool)) / RUN_MOVE;
        }
        let marking=matches!(cut,Cut::Feature(k) if part.features[k].kind.marking());
        let pierce = t;
        if !marking {t+=RUN_PIERCE;}
        let start = t;
        let travel = path_length(&path);
        let length = travel - tabs.iter().map(|t| t.to_mm - t.from_mm).sum::<f64>();
        t += travel / RUN_CUT + tabs.len() as f64 * RUN_PIERCE;
        prev = Some(last);
        out.cuts.push(RunCut { cut, marking, path, tabs, length, pierce, start, end: t });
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
    if s.shape == Shape::FlatOval {
        // TU822. On a return the developed distance is angular, even at
        // the point furthest from the axis. At a tangent prefer the flat.
        let face = if p[1].abs() > (s.width - s.height) * 0.5 + 1e-8 || n[1].abs() > 1e-8 {
            if p[1] < 0. { Face::Side } else { Face::OtherSide }
        } else if n[2] < 0. {
            Face::Bottom
        } else {
            Face::Top
        };
        let u = if s.curved_band(face) {
            profile::centre(s, face) - profile::station(s, [p[1], p[2]])
        } else {
            dot(p, face.across())
        };
        let index = Face::ALL.iter().position(|&v| v == face).unwrap();
        let (lo, hi) = s.band_limits(face);
        return (index, [p[0], u.clamp(lo, hi)]);
    }
    let (i, face) = s
        .shape
        .faces()
        .iter()
        .enumerate()
        .max_by(|a, b| dot(n, a.1.normal()).total_cmp(&dot(n, b.1.normal())))
        .unwrap_or((0, &Face::Top));
    let (lo, hi) = s.flat_limits(*face, false);
    (i, [p[0], dot(p, face.across()).max(lo).min(hi)])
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
    let pts = f.placed_outline(TOL);
    match f.on {
        On::Face(_) => pts.iter().map(|q| [f.along + q[0], f.across + q[1]]).collect(),
        On::Projected(a)=>projection::develop(s,f,a,false),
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
    let mut out = placement_problems(part);
    if part.min_web.is_some() {
        web::problems(part, &part.web_check(), &mut out);
    }
    out
}

/// TU336. Part 3D and tube-info show the measured web even with no
/// required minimum. Reuse that measurement for the feature warnings.
pub fn inspect_openings(part: &TubePart) -> (Vec<Problem>, Result<WebCheck, String>) {
    let mut out = placement_problems(part);
    let check = part.web_check();
    web::problems(part, &check, &mut out);
    (out, check)
}

fn placement_problems(part: &TubePart) -> Vec<Problem> {
    let s = &part.section;
    let mut out = vec![];
    let flats: Vec<Vec<[f64; 2]>> = part.features.iter().map(|f| flat_outline(s, f)).collect();
    // All supported projections preserve X, including the inside bore.
    // A pair separated along the bar cannot touch on another face or lap.
    let spans: Vec<_> = flats.iter().map(|path| marks::bounds(path)).collect();
    let bore:Vec<_>=part.features.iter().map(|f|match f.on {
        On::Projected(a) if !f.kind.marking()=>Some(projection::develop(s,f,a,true)),
        _=>None,
    }).collect();
    let web = end_web(s);
    for (k, f) in part.features.iter().enumerate() {
        let name = format!("Feature {} ({})", k + 1, f.kind.label());
        if let Some(tabs) = &f.tabs && let Err(text) = tabs.check(s,f) {
            out.push(Problem { feature: k, rule: "TU51", text: format!("{name}. {text}") });
        }
        let pts = &flats[k];
        let [[x0,y0],[x1,y1]]=f.kind.limits();
        // TU6: on the flat of its face.
        match f.on {
            On::Face(_) if contour::wraps(s,f)=>{
                if s.shape.is_open() && let Err(text)=contour::placement(s,f){
                    out.push(Problem{feature:k,rule:"TU357",text:format!("{name}. {text}")});
                    continue
                }
            },
            On::Face(face) if s.shape.is_open() => {
                let (lo, hi) = s.flat_limits(face, !f.kind.marking());
                if !s.shape.faces().contains(&face) {
                    out.push(Problem { feature: k, rule: "TU36", text: format!(
                        "{name} is on an open side. Choose a face with metal ({}).", s.shape.face_choices()
                    ) });
                } else if f.across + y0 < lo - 1e-6 || f.across + y1 > hi + 1e-6 {
                    out.push(Problem { feature: k, rule: "TU36", text: format!(
                        "{name} runs off the flat of {}. Keep the whole cut between {} and {} mm across, clear of roots and toes.",
                        face.name(), fmt(lo), fmt(hi)
                    ) });
                }
            }
            On::Face(face) => {
                let through = !f.kind.marking();
                let (_, half) = s.flat_limits(face, through);
                let reach = (f.across+y0).abs().max((f.across+y1).abs());
                if reach > half + 1e-6 {
                    let limit = if through && s.corner_radius() < s.wall {
                        "side wall beside"
                    } else {
                        "corner radius of"
                    };
                    out.push(Problem {
                        feature: k,
                        rule: "TU6",
                        text: format!(
                            "{name} reaches {} mm into the {limit} {}: keep it within {} mm of the face's centre line (move it across or make it smaller).",
                            fmt(reach - half),
                            face.name(),
                            fmt(half)
                        ),
                    });
                }
            }
            On::Projected(_) => {
                if let Err(text)=projection::check(s,f){
                    out.push(Problem{feature:k,rule:"TU80",text:format!("{name}. {text}")});
                }
            }
            On::Around(_) => {
                if y1-y0 >= s.perimeter() - 1e-6 {
                    out.push(Problem { feature: k, rule: "TU6", text: format!("{name} goes all the way round the tube: make it smaller across.") });
                }
            }
        }
        // TU7: inside the length, the wall's width from each end; from a
        // mitred end, measured along the bar to its plane (TU19).
        let path = cut_path(part, k);
        // The clearance, and as it is said.
        let gap = |right: bool| {
            let e = &part.ends[usize::from(right)];
            if s.shape.is_open() && contour::wraps(s,f){
                let g=contour::end_gap(part,f,right,web);
                return (g,(g*10.+1e-6).floor()/10.);
            }
            if e.profile.is_some() || contour::wraps(s,f){
                let face=if let On::Face(face)=f.on{Some(face)}else{None};
                let mut g=profile::web_gap(part,right,face,pts,web);
                if let Some(inner)=&bore[k]{g=g.min(profile::web_gap(part,right,None,inner,web))}
                return (g,(g*10.+1e-6).floor()/10.);
            }
            if e.stepped() && s.shape==Shape::Round {
                let mut g=steps::round_gap(part,right,pts);
                if let Some(inner)=&bore[k]{ g=g.min(steps::round_gap(part,right,inner)); }
                return (g,(g*10.+1e-6).floor()/10.);
            }
            if (e.coped() || e.stepped()) && let On::Face(face)=f.on {
                let g=cope::gap(part,right,face,&path,pts);
                return (g,(g * 10.0 + 1e-6).floor() / 10.0);
            }
            if e.top == 0.0 && e.side == 0.0 {
                let g = if right { part.length - (f.along + x1) } else { f.along + x0 };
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
        if f.kind.scrap_split() && let Err(text)=contour::check_split(part,k){
            out.push(Problem{feature:k,rule:"TU112",text:format!("{name}. {text}")});
        }
        // TU8: not over an earlier feature on the same face.
        for j in 0..k {
            let g = &part.features[j];
            if f.kind.scrap_split() || g.kind.scrap_split() {continue}
            if spans[k][1][0] < spans[j][0][0] - 1e-8 || spans[j][1][0] < spans[k][0][0] - 1e-8 {
                continue;
            }
            if contour::wraps(s,f) || contour::wraps(s,g) {
                if contour::clash(s,f,pts,g,&flats[j]) {
                    out.push(Problem{feature:k,rule:"TU108",text:format!("{name} and feature {} meet on the developed surface. Separate their paths.",j+1)});
                }
                continue
            }
            if f.kind.marking() || g.kind.marking(){
                if f.kind.marking() && g.kind.marking(){continue}
                if s.shape!=Shape::Round && f.on!=g.on{continue}
                let (mark,hole)=if f.kind.marking(){(pts,&flats[j])}else{(&flats[j],pts)};
                if marks::touches(s,mark,hole){
                    out.push(Problem{feature:k,rule:"TU85",text:format!("{name} conflicts with feature {}. Move the mark clear of the opening.",j+1)});
                }
                continue;
            }
            if bore[k].is_some() || bore[j].is_some(){
                let inside=|i:usize|bore[i].as_deref().unwrap_or(&flats[i]);
                if projection::clash(s.perimeter(),[pts,&flats[j]],[inside(k),inside(j)]){
                    out.push(Problem {feature:k,rule:"TU8",text:format!("{name} overlaps feature {} on or through the wall. Move one of them.",j+1)});
                }
                continue;
            }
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
    weld::problems(part, &mut out);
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
    /// The back of a through cut, seen through an open section.
    InsideHole,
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
    if s.shape.is_open() {
        return s.strip(inner);
    }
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
    let k = if s.shape == Shape::FlatOval { 18 } else { 8 };
    let mut out = vec![];
    for (c, a0) in [
        ([hw - r, hh - r], 0.0f64),
        ([-(hw - r), hh - r], 90.0),
        ([-(hw - r), -(hh - r)], 180.0),
        ([hw - r, -(hh - r)], 270.0),
    ] {
        for i in 0..=k {
            let a = (a0 + 90.0 * i as f64 / k as f64).to_radians();
            out.push(([c[0] + r * a.cos(), c[1] + r * a.sin()], [a.cos(), a.sin()]));
        }
    }
    if s.shape == Shape::FlatOval {
        // TU823. Adjacent quarters meet without an intervening flat.
        out.dedup_by(|b, a| a.0 == b.0);
        out.pop();
    }
    out
}

impl Section {
    /// TU36, TU55. Corresponding outside and inside stations seen from
    /// the right. A closed tube repeats its first point. Open stock stops
    /// exactly at the two free edges.
    pub fn section_view(&self) -> Vec<[[f64; 2]; 2]> {
        let mut pairs: Vec<_> = ring(self, false).into_iter().zip(ring(self, true))
            .map(|(a, b)| [a.0, b.0]).collect();
        if !self.shape.is_open() && let Some(first) = pairs.first().copied() {
            pairs.push(first);
        }
        pairs
    }
}

/// The solid: outer skin, inner skin and the two end faces, then each
/// feature's cut-out (Hole) lying on the outer skin.
pub fn mesh(part: &TubePart) -> Vec<Tri> {
    stock_mesh(part,false)
}

/// TU65. The stock still in the chuck has the complement of the
/// separation cut at its front. A leg removed from the part remains
/// attached to that stock.
fn regular_stock(part:&TubePart, remainder:bool) -> Vec<Tri> {
    let s = &part.section;
    let (mut outer, mut inner) = (ring(s, false), ring(s, true));
    if part.ends.iter().any(|e|e.radial) {radial::split(s,&mut outer,&mut inner);}
    let stepped = (s.shape.is_open() && part.ends.iter().any(EndCut::coped))
        .then(|| cope::split_strip(part, &mut outer, &mut inner))
        .or_else(|| (!s.shape.is_open() && part.ends.iter().any(EndCut::stepped)).then(|| steps::split(part,&mut outer,&mut inner)));
    // Where each end crosses the outline at point `i` (TU19); on the inner
    // skin, the wall's depth in, on the face the head cuts: through the
    // outer edge, along the edge and the tool (TU20).
    let x_at = |i: usize, right: bool, inside: bool| {
        let end=&part.ends[usize::from(right)];
        if let Some(cuts) = &stepped && (end.coped() || end.stepped()) {
            let at = cuts[i][usize::from(right)];
            return if remainder && !right { -at } else { at };
        }
        let (q, nq) = outer[i];
        let x = end_x(part, right, q[0], q[1]);
        if part.ends[usize::from(right)].radial {
            return if remainder && !right {-x} else {x};
        }
        if !inside {
            return x;
        }
        // No bevel: the cut face is the end's plane.
        if part.ends[usize::from(right)].bevel == 0.0 {
            return end_x(part, right, inner[i].0[0], inner[i].0[1]);
        }
        let (ky, kz) = end_slopes(&part.ends[usize::from(right)], right);
        let along = [ky * -nq[1] + kz * nq[0], -nq[1], nq[0]];
        let m = cross(along, end_tool(part, right, [0.0, nq[0], nq[1]]));
        if m[0].abs() < 1e-12 {
            return x;
        }
        if s.shape.is_open() {
            let inside = inner[i].0;
            return x + (m[1] * (q[0] - inside[0]) + m[2] * (q[1] - inside[1])) / m[0];
        }
        x + s.wall * (m[1] * nq[0] + m[2] * nq[1]) / m[0]
    };
    let at = |x: f64, q: [f64; 2]| [x, q[0], q[1]];
    let mut out = vec![];
    let n = outer.len();
    let ends = [end_normal(part, false), end_normal(part, true)];
    for i in 0..n - usize::from(s.shape.is_open()) {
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
                // At the lengthwise shoulder X cannot disambiguate
                // the normal. Follow the outside strip's winding.
                let end=&part.ends[usize::from(right)];
                let reverse = if end.coped() || end.stepped() { !right } else { dot(c,e)<0.0 };
                let nm = if dot(c, c) < 1e-18 { e } else if reverse { norm(mul(c, -1.0)) } else { norm(c) };
                out.push(Tri { p, n: nm, skin: Skin::End, feature: 0 });
            }
        }
    }
    // TU35: join each free edge to its own inside edge along the bar.
    // Never span the opening with a wall or an end cap.
    if s.shape.is_open() {
        for (i, last) in [(0, false), (n - 1, true)] {
            let edge = |right| (at(x_at(i, right, false), outer[i].0), at(x_at(i, right, true), inner[i].0));
            let (a, b) = edge(false);
            let (c, d) = edge(true);
            for p in [[a, b, c], [b, c, d]] {
                out.push(Tri { p, n: s.tip_normal(last), skin: Skin::Outer, feature: 0 });
            }
        }
    }
    out
}

fn stock_mesh(part:&TubePart, remainder:bool) -> Vec<Tri> {
    let s = &part.section;
    let mut out = if part.ends.iter().any(|e| e.profile.is_some()) {
        profile::mesh(part, remainder)
    } else {
        regular_stock(part, remainder)
    };
    for (k, f) in part.features.iter().enumerate() {
        if f.kind.marking() || f.kind.scrap_split(){continue}
        if f.kind.contour(){
            contour::mesh(s,f,k,&mut out);
            continue
        }
        let pts = outline_for(s, f);
        let (c, _) = place(s, f, [0.0, 0.0]);
        for w in pts.windows(2) {
            let (a, na) = place(s, f, w[0]);
            let (b, nb) = place(s, f, w[1]);
            let n = norm(add(na, nb));
            out.push(Tri { p: [c, a, b], n, skin: Skin::Hole, feature: k });
            if s.shape.is_open() {
                let p = [c, a, b].map(|q| sub(q, mul(n, s.wall)));
                out.push(Tri { p, n: mul(n, -1.0), skin: Skin::InsideHole, feature: k });
            }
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
    /// A view into the exposed legs of open stock.
    pub fn for_section(shape: Shape) -> Camera {
        let (pitch, roll) = match shape {
            Shape::Angle => (34., 90.),
            Shape::AngleMirrored => (34., 0.),
            Shape::Channel => (52., 0.),
            Shape::CChannel => (52., 90.),
            Shape::CChannelMirrored => (52., -90.),
            _ => return Camera::default(),
        };
        Camera { pitch, roll, ..Default::default() }
    }

    /// Right, up and towards the eye, in the part's own frame.
    pub fn basis(&self) -> (V3, V3, V3) {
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
    pub tabs: Vec<PathRun>,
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

/// The part seen from `cam`. Draw the through cuts on the inside before
/// the end, toes and outside walls that can obscure them.
pub fn picture(part: &TubePart, cam: &Camera) -> Picture {
    picture_faces(part,cam,mesh(part))
}

fn picture_faces(part:&TubePart,cam:&Camera,tris:Vec<Tri>)->Picture {
    let mut pic = Picture { min: [f64::MAX; 2], max: [f64::MIN; 2], ..Default::default() };
    for t in &tris {
        for p in t.p {
            let q = cam.project(p);
            pic.min = [pic.min[0].min(q[0]), pic.min[1].min(q[1])];
            pic.max = [pic.max[0].max(q[0]), pic.max[1].max(q[1])];
        }
    }
    for skin in [Skin::Inner, Skin::InsideHole, Skin::End, Skin::Outer, Skin::Hole] {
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
        let path = feature_path(&part.section, &part.features[k]);
        pic.paths.extend(seen_runs(cam, &path.points, true).into_iter().map(|pts| PathRun { feature: k, pts }));
        for t in path.tabs {
            let span = &path.points[t.first_point - 1..t.last_point];
            pic.tabs.extend(seen_runs(cam, span, true).into_iter().map(|pts| PathRun { feature: k, pts }));
        }
    }
    // The face names, on each face that faces the eye (on a round tube, at
    // its four angles), where its features leave the most room.
    let s = &part.section;
    for &face in s.shape.faces() {
        let (a, n) = (face.angle(), face.normal());
        if !cam.sees(n) || dot(n, cam.basis().2) < 0.2 {
            continue;
        }
        let half = s.face_out(face);
        let near = |f: &Feature| match f.on {
            On::Face(g) => g == face,
            On::Around(b) | On::Projected(b) => (b - a + 540.0).rem_euclid(360.0) - 180.0 < 60.0 && (b - a + 540.0).rem_euclid(360.0) - 180.0 > -60.0,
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
pub(super) enum Finish {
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
pub(super) struct Facet {
    pts: Vec<V3>,
    n: V3,
    finish: Finish,
    edged: bool,
}

/// A box standing on `o`, `h` long up `a`, `w1` across along `e1`, `w2`
/// along `e2`.
pub(super) fn head_box(o: V3, (a, e1, e2): (V3, V3, V3), w1: f64, w2: f64, h: f64, finish: Finish) -> Vec<Facet> {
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
pub(super) fn head_ring(o: V3, (a, e1, e2): (V3, V3, V3), r0: f64, r1: f64, h: f64, finish: Finish) -> Vec<Facet> {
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
pub(super) fn head_solids(pt: V3, axis: V3, g: f64) -> Vec<Vec<Facet>> {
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
pub(super) fn shade(cam: &Camera, mut solids: Vec<Vec<Facet>>, night: bool) -> Vec<HeadFace> {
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
    let r = part.ends[1].clone();
    let (ky, kz) = end_slopes(&r, true);
    let reach = slope_reach(&part.section, ky, kz);
    let shift = if r.radial {part.length} else {part.length - reach - slope_reach(&part.section, -ky, -kz)};
    let bar = TubePart {
        name: String::new(),
        material: part.material,
        material_name: String::new(),
        section: part.section.clone(),
        length: k.end + 4.0 * g - shift,
        qty: 1,
        ends: [if r.radial {r} else {EndCut { top: -r.top, side: -r.side, bevel: 0.0, ..r }}, EndCut::default()],
        features: vec![],
        cad_inch: part.cad_inch,
        flat_readings: part.flat_readings,
        end_readings: Default::default(),
        min_web: None,
        weld: None,
        import_repairs: vec![],
    };
    let mut bar = picture_faces(&bar, &Camera { slide: cam.slide - shift, ..*cam },stock_mesh(&bar,true));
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
    /// TU109. Visible area of entered windows, separate from their
    /// cut lines. A line crossing a bend stays open at the flat edge.
    pub patches: Vec<(usize, [[f64;2];4])>,
    /// The left end and the right end across it, [along, across] from `lo`
    /// to `hi` (slanted on a mitred end, TU19); between them is the part.
    pub ends: [Vec<[f64; 2]>; 2],
}

impl Band {
    /// TU97. Seen from outside, advancing around a tube runs down
    /// the drawing. Advancing across a flat runs up it.
    pub fn height_at(&self, section:&Section, station:f64)->f64 {
        if section.shape==Shape::Round{self.hi-station}else{station-self.lo}
    }

    /// TU65. A shoulder adds two end points at the same cross-section
    /// position. Form strips only where there is material on both ends.
    pub fn strips(&self) -> Vec<[[f64;2];4]> {
        if self.ends.iter().any(|path| path.windows(2).any(|w| w[0][1] > w[1][1])) {
            return profile::strips(&self.ends);
        }
        let mut out=Vec::new();
        let mut left=self.ends[0].windows(2).peekable();
        let mut right=self.ends[1].windows(2).peekable();
        let at=|edge:&[[f64;2]],v:f64|{
            let [x,u]=edge[0];
            [x+(edge[1][0]-x)*(v-u)/(edge[1][1]-u),v]
        };
        while let (Some(&l),Some(&r))=(left.peek(),right.peek()) {
            let lo=l[0][1].max(r[0][1]);
            let hi=l[1][1].min(r[1][1]);
            if hi>lo {
                out.push([at(l,lo),at(r,lo),at(r,hi),at(l,hi)]);
            }
            let order=l[1][1].total_cmp(&r[1][1]);
            if !order.is_gt() {left.next();}
            if !order.is_lt() {right.next();}
        }
        out
    }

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
    let contents = |face: Option<Face>| {
        let mut features = Vec::new();
        let mut fills = Vec::new();
        for (k, f) in part.features.iter().enumerate() {
            if f.kind.contour() {
                let (paths, patches) = contour::band(s, f, face);
                features.extend(paths.into_iter().map(|path| (k, path)));
                fills.extend(patches.into_iter().map(|patch| (k, patch)));
            } else if face.is_none_or(|v| f.on == On::Face(v)) {
                features.push((k, flat_outline(s, f)));
            }
        }
        (features, fills)
    };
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
        let (feats, patches) = contents(None);
        let r = s.width / 2.0;
        // Round from the top the way the angle runs (TU1): at 90° the Side, −Y.
        let at = |v: f64| [-r * (v / r).sin(), r * (v / r).cos()];
        let square = part.ends.iter().all(|e| e.top == 0.0 && e.side == 0.0);
        let mut edges = ends(&at, 0., s.perimeter(), if square { 1 } else { 96 });
        for (i, pts) in edges.iter_mut().enumerate() {
            if part.ends[i].stepped() {
                *pts = steps::round_band(part, i == 1);
            }
            if part.ends[i].profile.is_some() {
                *pts = profile::band(part, i == 1, None);
            }
        }
        return vec![Band {
            name: "Round".into(),
            length: part.length,
            lo: 0.0,
            hi: s.perimeter(),
            features: feats,
            patches,
            ends: edges,
        }];
    }
    s.shape
        .boundary_faces()
        .iter()
        .map(|&face| {
            let (lo, hi) = s.band_limits(face);
            let (feats, patches) = contents(Some(face));
            let out = s.face_out(face);
            let (n, a) = (face.normal(), face.across());
            let curved = s.curved_band(face);
            let at = |v: f64| {
                if curved {
                    let station = profile::centre(s, face) - v;
                    let [_, y, z] = profile::at(s, station, station).outside;
                    [y, z]
                } else {
                    [n[1] * out + a[1] * v, n[2] * out + a[2] * v]
                }
            };
            let mut profiles = ends(&at, lo, hi, if curved { 96 } else { 1 });
            for (i, profile) in profiles.iter_mut().enumerate() {
                if part.ends[i].coped() {
                    *profile = cope::band(part, i == 1, face, lo, hi);
                }
                if part.ends[i].radial && !curved {
                    *profile = radial::band(part, i == 1, &at, lo, hi);
                }
                if part.ends[i].stepped() && !curved {
                    *profile = steps::band(part, i == 1, face, lo, hi);
                }
                if part.ends[i].profile.is_some() {
                    *profile = profile::band(part, i == 1, Some(face));
                }
            }
            let name = if curved { format!("{} arc", face.name()) } else { face.name().to_owned() };
            Band { name, length: part.length, lo, hi, features: feats, patches, ends: profiles }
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
        Feature { finish: None, lead: None, entry_angle: None, tabs: None, kind: Kind::Hole { diameter: d }, on, along, across }
    }

    /// TU2, TU3: the default corner is 2 × the wall; sizes that can't be a
    /// tube are refused with what to change.
    #[test]
    fn the_flat_oval_return_is_a_continuous_arc_in_the_drawing_and_development() {
        let s = Section::new(Shape::FlatOval, 80., Some(50.), 3., None).unwrap();
        let mut p = TubePart::new("Demo", 1, "Demo", s.clone(), 310., 1).unwrap();
        let r = 25.;
        for inside in [false, true] {
            let points = ring(&s, inside);
            assert_eq!(points.len(), 74);
            for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
                assert!((a.0[0] - b.0[0]).hypot(a.0[1] - b.0[1]) > 1e-8);
            }
        }
        p.add_feature(Feature {
            on: On::Face(Face::Top),
            along: 140.,
            across: 0.,
            kind: Kind::Contour { points: vec![[-7., -22.], [7., -22.], [7., 22.], [-7., 22.], [-7., -22.]] },
            finish: None,
            lead: None,
            entry_angle: None,
            tabs: None,
        })
        .unwrap();
        let bands = unrolled(&p);
        assert_eq!(bands.len(), 4);
        let mut length = 0.;
        for (i, b) in bands.into_iter().enumerate() {
            length += b.hi - b.lo;
            assert_eq!(b.features.is_empty(), i == 2);
            for (_, points) in b.features {
                assert!(points.iter().all(|q| q[1] >= b.lo - 1e-8 && q[1] <= b.hi + 1e-8));
            }
            for turn in -20..=20 {
                let v = b.hi * turn as f64 / 21.;
                let (y, z, d, e) = if i % 2 == 0 {
                    let sign = if i == 0 { 1. } else { -1. };
                    (v * sign, r * sign, 0., sign)
                } else {
                    let sign = if i == 1 { -1. } else { 1. };
                    let (a, c) = (v / r).sin_cos();
                    (sign * (15. + r * c), -sign * r * a, sign * c, -sign * a)
                };
                let (k, q) = flat_at(&p, [110., y, z], [0., d, e]);
                assert_eq!(k, i);
                assert!((q[1] - v).abs() < 1e-8, "{i} {q:?} {v}");
            }
        }
        assert!((length - s.perimeter()).abs() < 1e-8);
    }

    #[test]
    fn sections_take_a_default_corner_and_refuse_what_cant_be_a_tube() {
        let s = Section::new(Shape::Square, 50.0, None, 3.0, None).unwrap();
        assert_eq!(s.corner_radius(), 6.0);
        assert_eq!(s.flat_limits(Face::Top, true), (-19.0, 19.0));
        assert_eq!(s.label(), "50 × 50 × 3");
        let r = Section::new(Shape::Rectangular, 80.0, Some(40.0), 3.0, Some(5.0)).unwrap();
        assert_eq!(r.flat_limits(Face::Top, true), (-35.0, 35.0));
        assert_eq!(r.flat_limits(Face::Side, true), (-15.0, 15.0));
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
        p.add_feature(Feature { finish: None, lead: None, entry_angle: None, tabs: None, kind: Kind::Rectangle { width: 30.0, height: 40.0, corner: 4.0 }, on: On::Around(90.0), along: 200.0, across: 0.0 }).unwrap();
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

    /// TU6: cut square to the face, a feature also keeps clear of the side
    /// walls, which stand under the flat when the corner is sharper than
    /// the wall; with a bigger corner the radius is the limit, as before.
    #[test]
    fn a_feature_over_the_side_wall_of_a_sharp_box_tube_is_a_problem() {
        let at = |corner: f64, across: f64| {
            let s = Section::new(Shape::Rectangular, 80.0, Some(50.0), 3.0, Some(corner)).unwrap();
            let mut p = TubePart::new("DEMO-TUBE-1", 0, "", s, 600.0, 1).unwrap();
            p.add_feature(hole(On::Face(Face::Side), 100.0, across, 8.0)).unwrap();
            problems(&p).into_iter().map(|x| x.text).collect::<Vec<_>>().join(" ")
        };
        for corner in [0.0, 2.0, 3.0] {
            assert_eq!(at(corner, 18.0), "", "R{corner}");
            assert_eq!(at(corner, -18.0), "", "R{corner}");
            for across in [20.0, -20.0] {
                assert!(!at(corner, across).is_empty(), "R{corner} at {across}");
            }
        }
        assert!(at(0.0, 20.0).contains("reaches 2 mm into the side wall beside Side: keep it within 22 mm"), "{}", at(0.0, 20.0));
        assert_eq!(at(5.0, 16.0), "");
        assert!(at(5.0, 17.0).contains("reaches 1 mm into the corner radius of Side: keep it within 20 mm"), "{}", at(5.0, 17.0));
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
        p.add_feature(Feature { finish: None, lead: None, entry_angle: None, tabs: None, kind: Kind::Slot { length: 30.0, width: 8.0, angle: 0.0 }, on: On::Face(Face::Top), along: 115.0, across: 0.0 }).unwrap();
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
        let e = p.add_feature(Feature { finish: None, lead: None, entry_angle: None, tabs: None, kind: Kind::Slot { length: 8.0, width: 10.0, angle: 0.0 }, on: On::Face(Face::Top), along: 100.0, across: 0.0 }).unwrap_err();
        assert!(e.contains("angle=90"), "{e}");
        assert!(p.add_feature(Feature { finish: None, lead: None, entry_angle: None, tabs: None, kind: Kind::Rectangle { width: 10.0, height: 8.0, corner: 5.0 }, on: On::Face(Face::Top), along: 100.0, across: 0.0 }).is_err());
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

    /// TU14, TL184. Each end closes. The two cuts turn opposite ways.
    #[test]
    fn an_end_cut_goes_round_the_outside_from_the_top() {
        let p = square();
        for (right, x) in [(false, 0.0), (true, 600.0)] {
            let e = end_path(&p, right);
            assert_eq!(e.first().map(|c| c.p), Some([x, 0.0, 25.0]));
            assert_eq!(e.first().map(|c| c.p), e.last().map(|c| c.p));
            assert!(e.iter().all(|c| c.p[0] == x && c.tool == c.normal));
            assert_eq!(e[1].p[1] < 0.0, right);
            assert_eq!(e[1].p[2],25.0);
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
            p.add_feature(Feature { finish: None, lead: None, entry_angle: None, tabs: None, kind: Kind::Hole { diameter: 12.0 }, on: On::Face(face), along, across }).unwrap();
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
