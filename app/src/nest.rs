//! Part shapes and the automatic nesting engine (true-shape strip nesting like
//! Lantek's, see `bands.rs`; quarter turns and mirror, part gap and
//! sheet margin).

pub type P = [f64; 2];

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Shape {
    Rectangle,
    LBracket,
    Disc,
    Flange,
    Triangle,
    SlottedPlate,
    Strip,
    PlateHole,
    /// Shape read from a drawing file (see `Part::custom`).
    Custom,
}

impl Shape {
    pub const ALL: [Shape; 8] = [
        Shape::Rectangle,
        Shape::PlateHole,
        Shape::Strip,
        Shape::LBracket,
        Shape::Disc,
        Shape::Flange,
        Shape::Triangle,
        Shape::SlottedPlate,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Shape::Rectangle => "Rectangle",
            Shape::LBracket => "L-bracket",
            Shape::Disc => "Disc",
            Shape::Flange => "Flange plate",
            Shape::Triangle => "Gusset",
            Shape::SlottedPlate => "Slotted plate",
            Shape::Strip => "Drilled strip",
            Shape::PlateHole => "Plate with hole",
            Shape::Custom => "Imported drawing",
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Part {
    pub name: String,
    pub shape: Shape,
    pub w: f64,
    pub h: f64,
    pub qty: u32,
    pub rotate: bool,
    pub color: usize,
    /// The part's own machining technology. `None` = the sheet's automatic
    /// technology (default lead-in, no micro-joints).
    pub tech: Option<PartTech>,
    /// Outline and holes read from a drawing (only for `Shape::Custom`).
    pub custom: Option<std::sync::Arc<crate::dxf::CustomGeo>>,
    /// Which of the original's eight rotations the nester may use.
    pub rots: Rotations,
    /// Texts on the part (marked, filled-in "special" texts, or plain notes).
    pub texts: Vec<PartText>,
    /// Grouping attribute (customer, order, delivery date…): parts of one group
    /// are nested together in their own zone of the sheet (v44 3.1.1).
    #[serde(default)]
    pub group: String,
    /// The ERP/MES orders this part is made for (job operations and how many
    /// each needs), when it was brought in from one (integrations::Demand).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub erp: Vec<crate::integrations::Demand>,
    /// Edges and holes cut at an angle by a tilting head (BEV1).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bevels: Vec<crate::engine::bevel::Bevel>,
}

impl Part {
    /// May the nester or a hand turn put the part at 90° or 270°? Only when
    /// it may turn 90° and isn't kept to the grain (GR1).
    pub fn may_turn_90(&self) -> bool {
        self.rotate && !self.rots.grain
    }

    /// A part read from a drawing: its outline, holes and texts, free to
    /// turn, cut with the sheet's technology.
    pub fn from_geo(name: String, g: crate::dxf::CustomGeo, qty: u32, color: usize) -> Part {
        Part { name, shape: Shape::Custom, w: g.w, h: g.h, qty, rotate: true, color, tech: None, texts: g.texts.clone(), group: String::new(), erp: vec![], bevels: vec![], custom: Some(std::sync::Arc::new(g)), rots: Default::default() }
    }
}

/// Allowed rotations: 0/90/180/270°, plain and mirrored — the eight flags the
/// original keeps per part (rule R1).
/// 90°/270° also need `Part::rotate`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Rotations {
    pub plain: [bool; 4],
    pub mirrored: [bool; 4],
    /// GR1: the part is drawn the way the sheet's grain must run through it
    /// (along its X), so it is never turned 90° or 270°, nor to any angle
    /// other than a half turn, whatever `plain`, `mirrored` and "may turn 90°"
    /// say. `engine::grain` sets it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub grain: bool,
}

impl Default for Rotations {
    fn default() -> Self {
        Rotations { plain: [true; 4], mirrored: [false; 4], grain: false }
    }
}

/// What a text on a part is. The original's text types (rule T1): type 1 is a
/// marking text, types 2–4 are special marking texts (filled in from the part's
/// data), anything else is a drawing note that isn't machined.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum TextKind {
    Note,
    Mark,
    #[default]
    Special,
}

impl TextKind {
    pub const ALL: [TextKind; 3] = [TextKind::Mark, TextKind::Special, TextKind::Note];
    /// The label and the original's text type code.
    fn info(self) -> (&'static str, u8) {
        match self {
            TextKind::Note => ("Note (not machined)", 0),
            TextKind::Mark => ("Marking text", 1),
            TextKind::Special => ("Special text (#REF, #QTY…)", 2),
        }
    }
    pub fn label(self) -> &'static str {
        self.info().0
    }
    /// The original's text type code.
    pub fn code(self) -> u8 {
        self.info().1
    }
    /// Marked by the machine (rule T1: type 1, or a special type 2–4).
    pub fn machined(self) -> bool {
        let c = self.code();
        c == 1 || (2..=4).contains(&c)
    }
}

/// The angle step the original snaps marking texts on the sheet to (T9;
/// a step ≥ 359.9° = always 0°). The setting's default isn't in the program.
/// The rebuild turns a text with its part (no step, TX4): a text fitted clear
/// of the part's holes stays clear on a part nested turned, as engraving that
/// is part of the drawing does.
pub const TEXT_ANGLE_STEP: f64 = 0.0;
/// A text is turned only when it is off by more than this (rule T10).
pub const TEXT_ANGLE_TOL: f64 = 0.1;

/// The original's text angle snap (rule T9): no step → as is;
/// a step of 359.9° or more → 0°; otherwise the nearest multiple of the step.
pub fn snap_text_angle(angle: f64, step: f64) -> f64 {
    if step <= 0.0 {
        angle
    } else if step >= 359.9 {
        0.0
    } else {
        norm_angle((angle / step).round() * step)
    }
}

/// Parameters a special text can use, written `#NAME`.
pub const TEXT_PARAMS: [(&str, &str); 5] = [("#REF", "part reference"), ("#QTY", "quantity"), ("#MAT", "material"), ("#THK", "thickness"), ("#NUM", "part number on the sheet")];

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PartText {
    pub text: String,
    /// Straight text: lower-left corner of the first character. Curved text:
    /// centre of the arc. Part coordinates.
    pub at: P,
    /// Capital height in mm.
    pub height: f64,
    /// Straight text: rotation in degrees (counter-clockwise). Curved text: the
    /// direction from the centre to the middle of the text.
    pub angle: f64,
    /// 0 = straight. Otherwise the baseline follows an arc of this radius (mm):
    /// positive = letters stand outward, reading clockwise (top of a circle);
    /// negative = letters stand inward, reading anticlockwise (bottom of a circle).
    pub curve: f64,
    pub kind: TextKind,
}

impl PartText {
    /// The text as it is marked: special texts fill in their `#` parameters.
    pub fn resolved(&self, part: &Part, material: &str, thickness: f64, number: usize) -> String {
        if self.kind != TextKind::Special {
            return self.text.clone();
        }
        self.text
            .replace("#REF", &part.name)
            .replace("#QTY", &part.qty.to_string())
            .replace("#MAT", material)
            .replace("#THK", &format!("{thickness}"))
            .replace("#NUM", &number.to_string())
    }
    /// Marking strokes on the sheet for a placed part, the way the original keeps
    /// texts readable (rules T8, T10): the text
    /// moves with the part but is never mirrored, and a straight text's angle is
    /// snapped to a multiple of `step` (rule T9; a step of 359.9° or more
    /// means always level) and turned about its middle when it is off by more
    /// than 0.1°. Curved texts keep following their arc.
    pub fn sheet_strokes(&self, text: &str, pl: &Placed, step: f64) -> Vec<Vec<P>> {
        let w = crate::font::width(text, self.height);
        let (s, c) = self.angle.to_radians().sin_cos();
        if self.curve.abs() > 1e-9 {
            let c2 = pl.map(self.at);
            let dir = pl.map([self.at[0] + c * 10.0, self.at[1] + s * 10.0]);
            let mid = (dir[1] - c2[1]).atan2(dir[0] - c2[0]).to_degrees();
            return crate::font::strokes_on_arc(text, c2, self.curve, mid, self.height);
        }
        let local = |x: f64, y: f64| [self.at[0] + x * c - y * s, self.at[1] + x * s + y * c];
        let m = pl.map(local(w / 2.0, self.height / 2.0));
        let a0 = pl.map(local(0.0, 0.0));
        let a1 = pl.map(local(w, 0.0));
        let actual = norm_angle((a1[1] - a0[1]).atan2(a1[0] - a0[0]).to_degrees());
        let snapped = snap_text_angle(actual, step);
        let a = if (snapped - actual).abs() > TEXT_ANGLE_TOL { snapped } else { actual };
        let (s2, c2) = a.to_radians().sin_cos();
        let at = [m[0] - (w / 2.0) * c2 + (self.height / 2.0) * s2, m[1] - (w / 2.0) * s2 - (self.height / 2.0) * c2];
        crate::font::strokes(text, at, self.height, a)
    }

    /// Marking strokes in part coordinates.
    pub fn strokes(&self, text: &str) -> Vec<Vec<P>> {
        if self.curve.abs() > 1e-9 {
            crate::font::strokes_on_arc(text, self.at, self.curve, self.angle, self.height)
        } else {
            crate::font::strokes(text, self.at, self.height, self.angle)
        }
    }
}

/// One of the machine's 12 numbered cut qualities: the sets of cutting
/// settings its technology table holds per quality (TT3). Saved as its number.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CutQuality(u8);

impl CutQuality {
    /// How many qualities a machine has.
    pub const COUNT: usize = 12;
    /// The quality of a cut contour that nothing else sets (CQ1, estimate:
    /// real LC5 programs cut outlines at 3, Fast on the usual laser table).
    pub const FALLBACK: CutQuality = CutQuality(3);

    /// Quality `n`, when the machine has one (1–12).
    pub fn new(n: usize) -> Option<CutQuality> {
        (1..=Self::COUNT).contains(&n).then_some(CutQuality(n as u8))
    }
    pub fn number(self) -> usize {
        self.0 as usize
    }
    /// Every quality, 1 to 12.
    pub fn all() -> impl Iterator<Item = CutQuality> {
        (1..=Self::COUNT as u8).map(CutQuality)
    }
    /// "Quality 3": the quality when the machine gives it no name (screens show
    /// the machine's names through `qualities::CutQualities::label`, CQ4).
    pub fn label(self) -> String {
        format!("Quality {}", self.0)
    }
    /// Cutting speed multiplier when the machine gives no speed at all (CQ3, estimate).
    pub fn speed_factor(self) -> f64 {
        match self.0 {
            1 => 0.7,
            2 => 0.85,
            _ => 1.0,
        }
    }
}

/// A saved cut quality: a number, or one of the app's old three names (CQ2).
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum SavedQuality {
    Number(u64),
    Name(String),
}

impl SavedQuality {
    /// A size-range row's quality: Fine 1, Normal 2, Rough 3 (CQ2, estimate).
    fn quality(self) -> Result<CutQuality, String> {
        match self {
            SavedQuality::Number(n) => CutQuality::new(n as usize).ok_or_else(|| format!("cut quality {n} is not 1 to 12")),
            SavedQuality::Name(n) => match n.as_str() {
                "Fine" => Ok(CutQuality(1)),
                "Normal" => Ok(CutQuality(2)),
                "Rough" => Ok(CutQuality(3)),
                _ => Err(format!("unknown cut quality '{n}'")),
            },
        }
    }
}

impl serde::Serialize for CutQuality {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u8(self.0)
    }
}

impl<'de> serde::Deserialize<'de> for CutQuality {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        <SavedQuality as serde::Deserialize>::deserialize(d)?.quality().map_err(serde::de::Error::custom)
    }
}

/// A part's own quality as saved: none (the size bands decide), a number, or
/// an old name, where Normal is none (it let the size bands decide), Fine 1
/// and Rough 3 (CQ2, estimate).
fn part_quality<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<CutQuality>, D::Error> {
    match <Option<SavedQuality> as serde::Deserialize>::deserialize(d)? {
        None => Ok(None),
        Some(SavedQuality::Name(n)) if n == "Normal" => Ok(None),
        Some(q) => q.quality().map(Some).map_err(serde::de::Error::custom),
    }
}

/// AM7: a closed cut can override the part's automatic spacing or count.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JointRule {
    Off,
    Count(u32),
    Every(f64),
}

pub const JOINT_FEATURES: usize = 32;
type JointFeatures = [Option<(usize, JointRule)>; JOINT_FEATURES];

fn no_joint_features(rows: &JointFeatures) -> bool {
    rows.iter().all(Option::is_none)
}

/// HD4: how a cutout's scrap is cut up before the cutout itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShredPattern {
    /// Parallel lines across the cutout's longer way: the scrap falls as strips.
    Cross,
    /// Lines both ways: the scrap falls as small squares.
    #[default]
    Grid,
}

impl ShredPattern {
    pub const ALL: [ShredPattern; 2] = [ShredPattern::Cross, ShredPattern::Grid];

    pub fn label(self) -> &'static str {
        match self {
            ShredPattern::Cross => "Cross",
            ShredPattern::Grid => "Grid",
        }
    }

    /// The name agents give it.
    pub fn key(self) -> &'static str {
        match self {
            ShredPattern::Cross => "cross",
            ShredPattern::Grid => "grid",
        }
    }

    pub fn from_key(s: &str) -> Option<ShredPattern> {
        ShredPattern::ALL.into_iter().find(|p| p.key() == s)
    }
}

/// HD3: how many cutouts of one part can be set by hand.
pub const SHRED_PICKS: usize = 32;
/// HD5: the piece size Automatic starts at, and the smallest cutout it
/// shreds (1 in), mm.
pub const SHRED_PIECE: f64 = 25.4;
/// HD8: the lead from a shred line's pierce to the line, mm.
pub const SHRED_LEAD: f64 = 3.0;
/// HD5: the piece size's limits, mm.
pub const SHRED_PIECE_MIN: f64 = 5.0;
pub const SHRED_PIECE_MAX: f64 = 1000.0;
/// HD8: the lead's limit, mm.
pub const SHRED_LEAD_MAX: f64 = 25.0;

type ShredPicks = [Option<(usize, bool)>; SHRED_PICKS];

fn no_shred_picks(rows: &ShredPicks) -> bool {
    rows.iter().all(Option::is_none)
}

/// Shred cutouts (HD1–HD12): lines cut through the scrap inside a part's
/// cutouts before each cutout is cut, so the scrap falls out in pieces
/// instead of one slug that can tip up into the head's path.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Shred {
    /// Shred every cutout bigger than `larger_than` (HD2).
    pub auto: bool,
    pub pattern: ShredPattern,
    /// The largest piece: lines no further apart than this, mm (HD5).
    pub piece: f64,
    /// Automatic shreds a cutout whose box is longer than this either way, mm (HD2).
    pub larger_than: f64,
    /// From the pierce to the line, mm; 0 = pierce at the line's end (HD8).
    pub lead: f64,
    /// Cutouts set by hand: (cut contour, shredded or not), whatever
    /// Automatic would do (HD3). Indexed like `PartTech::joint_features`.
    #[serde(skip_serializing_if = "no_shred_picks")]
    pub picks: ShredPicks,
}

impl Default for Shred {
    fn default() -> Self {
        Shred { auto: false, pattern: ShredPattern::default(), piece: SHRED_PIECE, larger_than: SHRED_PIECE, lead: SHRED_LEAD, picks: [None; SHRED_PICKS] }
    }
}

impl Shred {
    pub fn is_default(&self) -> bool {
        *self == Shred::default()
    }

    /// Does the part shred anything: Automatic on, or a cutout picked on?
    pub fn any(&self) -> bool {
        self.auto || self.picks.iter().flatten().any(|p| p.1)
    }

    /// Cutout `ci` set by hand: shredded or not; None = as Automatic says.
    pub fn pick(&self, ci: usize) -> Option<bool> {
        self.picks.iter().flatten().find(|p| p.0 == ci).map(|p| p.1)
    }

    /// Is cutout `ci`, its box `w` × `h`, shredded (HD2, HD3)?
    pub fn wants(&self, ci: usize, w: f64, h: f64) -> bool {
        self.pick(ci).unwrap_or(self.auto && w.max(h) > self.larger_than)
    }

    /// Set cutout `ci` by hand (`Some`) or back to Automatic (`None`) (HD3).
    pub fn set_pick(&mut self, ci: usize, on: Option<bool>) -> Result<(), String> {
        if let Some(row) = self.picks.iter_mut().find(|r| r.is_some_and(|r| r.0 == ci)) {
            *row = None;
        }
        if let Some(on) = on {
            let slot = self.picks.iter_mut().find(|s| s.is_none())
                .ok_or_else(|| format!("At most {SHRED_PICKS} cutouts per part can be set by hand. Set the size so Automatic takes them, or put another cutout back to Automatic first."))?;
            *slot = Some((ci, on));
        }
        Ok(())
    }

    /// HD3: follow cut contours through drawing edits, dropping removed cuts.
    pub fn move_picks(&mut self, moved: &[Option<usize>]) {
        for row in &mut self.picks {
            *row = row.and_then(|(ci, on)| Some((moved.get(ci).copied().flatten()?, on)));
        }
    }
}

/// Technology applied to one part: lead-in/lead-out, micro-joints (small
/// uncut bridges that hold the part in the sheet) and cut quality.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct PartTech {
    pub lead_in: f64,
    pub lead_out: f64,
    pub micro_joints: u32,
    pub joint_width: f64,
    /// The part's own cut quality for every cut contour its size ranges don't
    /// set; None = the machine's size bands decide (CQ1).
    #[serde(default, deserialize_with = "part_quality")]
    pub quality: Option<CutQuality>,
    /// Shape of the lead-in (the original's lead-in/lead-out types).
    pub lead_type: LeadType,
    /// Start each contour at the valid corner nearest the chosen position
    /// (rule P2), with the lead on the corner's bisector.
    pub corner_start: bool,
    /// Where on the contour box the lead goes, 1–9 like a keypad (1 = bottom left,
    /// 5 = nearest the drawing origin, 9 = top right).
    pub position: u8,
    /// Small loops at sharp outer corners so the corner stays crisp.
    pub loops: bool,
    pub loop_size: f64,
    /// Lead-ins placed by picking an element: (contour index, point in part
    /// coordinates). Contours are numbered holes first, outer contour last.
    pub starts: [Option<(u8, P)>; 8],
    /// Micro-joints placed by picking an element.
    pub joint_picks: [Option<(u8, P)>; 12],
    /// AM7: indexed like joint_picks, independently of machining order.
    #[serde(default, skip_serializing_if = "no_joint_features")]
    pub joint_features: JointFeatures,
    /// Micro-joint type (the original's numbering, rule J1).
    pub joint_type: JointType,
    /// Length of each joint lead (lead-out before the gap, lead-in after it), mm.
    pub joint_lead: f64,
    /// Angle of the joint leads from the contour, degrees.
    pub joint_angle: f64,
    /// Cut quality by contour size (the original's automatic cut technology
    /// list, rule CT1): the first range holding a contour's equivalent
    /// radius sets that contour's quality.
    #[serde(default)]
    pub cut_ranges: [CutRange; 3],
    /// Cut past the contour's start by this much before the lead-out
    /// ("Solapamiento de las entradas y salidas", CT1 B156), mm.
    #[serde(default)]
    pub overlap: f64,
    /// Automatic micro-joints: one per this many mm of each contour, holes too
    /// (CT1 F150 "maximum distance between micro-joints"; rule AM1: F120 is not
    /// read); 0 = use `micro_joints` as the count on the outside.
    #[serde(default)]
    pub joint_every: f64,
    /// Joint lead-out distance (CT1 F002); `None` = the same as the lead-in
    /// (files saved before it existed).
    #[serde(default)]
    pub joint_lead_out: Option<f64>,
    /// Leads whose free end was moved by hand, one per contour (LE1–LE7).
    #[serde(default)]
    pub lead_edits: [Option<LeadEdit>; LEAD_EDITS],
    /// The joint gap Automatic micro-joints took from the machine (BN4):
    /// while `joint_width` is still this, a gas change gives the part the
    /// machine's gap for the new gas (GS14). None = the part's own: set by
    /// the programmer, or given before nestpro kept this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint_width_machine: Option<f64>,
    /// The same for the spacing, `joint_every`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint_every_machine: Option<f64>,
    /// The holes' leads, when Auto or Delete lead-ins was used on the holes
    /// alone (LE12).
    #[serde(default, skip_serializing_if = "SideLeads::is_plain")]
    pub hole_leads: SideLeads,
    /// The outline's leads, when Auto or Delete lead-ins was used on the
    /// outline alone (LE12).
    #[serde(default, skip_serializing_if = "SideLeads::is_plain")]
    pub outline_leads: SideLeads,
    /// LE13: process choices for the outline and holes, independent of the base shapes.
    #[serde(default, skip_serializing_if = "SmoothLeads::is_empty")]
    pub smooth_leads: SmoothLeads,
    /// HD1: lines cut through its cutouts' scrap so it falls in pieces.
    #[serde(default, skip_serializing_if = "Shred::is_default")]
    pub shred: Shred,
    /// The micro-joints of the program the part was opened from were
    /// deleted (BL96): its contours are cut without them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub program_joints_off: bool,
}

/// LE13: fixed file bits so adding or reordering machine kinds can't move a setting.
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct SmoothLeads([u8; 2]);

impl SmoothLeads {
    fn bit(machine: crate::machine::MachineKind) -> u8 {
        use crate::machine::MachineKind::*;
        match machine {
            Laser => 1,
            Plasma => 2,
            Oxyfuel => 4,
            Waterjet => 8,
            LaserPunch => 16,
            Punch => 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0 == [0; 2]
    }

    pub fn enabled(self, machine: crate::machine::MachineKind, inner: bool) -> bool {
        self.0[inner as usize] & Self::bit(machine) != 0
    }

    pub fn set(&mut self, machine: crate::machine::MachineKind, scope: LeadScope, enabled: bool) {
        let bit = Self::bit(machine);
        for inner in [false, true] {
            if scope.takes(inner) {
                let flags = &mut self.0[inner as usize];
                *flags = if enabled { *flags | bit } else { *flags & !bit };
            }
        }
    }
}

/// How many contours of one part can have a lead moved by hand.
pub const LEAD_EDITS: usize = 16;

/// A lead moved by hand (LE1–LE3): the contour keeps its start and lead
/// record, and the lead-in's pierce and/or the lead-out's end sit where they
/// were dropped. Both are kept as a length from the contour and an angle
/// measured from the contour, so they follow the part when it is turned or
/// mirrored on a sheet.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct LeadEdit {
    /// Contour index, as `starts` counts them (cut holes first, outline last).
    pub contour: u8,
    /// Where the contour starts (the lead's foot), part coordinates.
    pub at: P,
    /// The lead record (0–7, by contour class) the lead was built from.
    pub rec: u8,
    /// Lead-in: (straight distance from the start to the pierce, mm; angle in
    /// degrees from the contour behind the start, turning into the scrap).
    pub lead_in: Option<(f64, f64)>,
    /// Lead-out: (straight distance from where the lead-out leaves the
    /// contour to its end, mm; angle from the contour ahead, into the scrap).
    pub lead_out: Option<(f64, f64)>,
    /// Set for every hole of the same shape (LE8): each one without its own
    /// lead moved by hand is cut with this lead, at the same place on it.
    #[serde(default)]
    pub same: bool,
    /// This lead's own shape, picked on the lead in the Part view (LE9);
    /// `None` = the shape the part's technology gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<LeadType>,
    /// This contour is cut with no lead: it pierces on the contour where it
    /// starts (*Remove this lead* in the Part view, LE11).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

/// Which of a part's cuts Auto lead-ins and Delete lead-ins act on (LE12).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LeadScope {
    /// Every cut: holes and the outline.
    #[default]
    All,
    /// The holes (inside contours) only.
    Holes,
    /// The outline (outside contour) only.
    Outline,
}

impl LeadScope {
    pub const ALL: [LeadScope; 3] = [LeadScope::All, LeadScope::Holes, LeadScope::Outline];
    pub fn label(self) -> &'static str {
        match self {
            LeadScope::All => "All",
            LeadScope::Holes => "Holes",
            LeadScope::Outline => "Outline",
        }
    }
    /// Whether a cut contour (`inner` = a hole) is one this scope acts on.
    pub fn takes(self, inner: bool) -> bool {
        match self {
            LeadScope::All => true,
            LeadScope::Holes => inner,
            LeadScope::Outline => !inner,
        }
    }
}

/// The leads of one side of a part, holes or outline, when Auto lead-ins or
/// Delete lead-ins was used on that side alone (LE12). The default follows
/// the part's own lead settings.
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct SideLeads {
    /// No leads on these cuts: each pierces on its contour.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// Automatic leads on these cuts with their own shape and keypad
    /// position, whatever the part's lead type and position say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto: Option<(LeadType, u8)>,
    /// Their own lead-in length, mm: Auto on this side alone when the
    /// part's is 0 (its leads were deleted), so the other side stays bare.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_in: Option<f64>,
}

impl SideLeads {
    pub fn is_plain(&self) -> bool {
        *self == SideLeads::default()
    }
}

/// One row of the automatic cut technology list (rule CT1): the technology
/// index and the lower and upper limit of the radius.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct CutRange {
    pub on: bool,
    /// From this equivalent radius (included), mm.
    pub min_r: f64,
    /// Up to this equivalent radius (not included), mm.
    pub max_r: f64,
    pub quality: CutQuality,
}

impl Default for CutRange {
    /// Off: the original's list is empty until the material table fills it.
    fn default() -> Self {
        CutRange { on: false, min_r: 0.0, max_r: SMALL_HOLE_RADIUS_EXAMPLE, quality: CutQuality(1) }
    }
}

/// The original's cut technology by size (rule CT1) multiplies the
/// contour area (m²) by this twice, takes |…| / π and its square root: the
/// radius of the circle with the same area, in mm.
pub const TECAUTO_SCALE: f64 = 1000.0;
/// Example upper limit for the "small holes" row (estimated, not in the code).
pub const SMALL_HOLE_RADIUS_EXAMPLE: f64 = 5.0;

/// Equivalent radius (mm) of a contour of `area_mm2`, as the original computes it.
pub fn equivalent_radius(area_mm2: f64) -> f64 {
    let area_m2 = area_mm2 / (TECAUTO_SCALE * TECAUTO_SCALE);
    ((area_m2 * TECAUTO_SCALE * TECAUTO_SCALE).abs() / std::f64::consts::PI).sqrt()
}

/// The quality for a contour (rule CT1): no row when the
/// first row starts above the radius; otherwise the rows with
/// `min − off ≤ r < max − off` match (the offset is the second argument ÷ 1000;
/// 0 here) and the lowest-numbered match wins (the matches are sorted).
pub fn quality_for_radius(ranges: &[CutRange], r: f64, off: f64) -> Option<CutQuality> {
    let on: Vec<&CutRange> = ranges.iter().filter(|c| c.on).collect();
    if on.first().is_none_or(|c| c.min_r > r) {
        return None;
    }
    on.into_iter().find(|c| c.min_r - off <= r && c.max_r - off > r).map(|c| c.quality)
}

/// A micro-joint may not sit this near a lead point or another joint
/// (rule MJ2): it is refused when
/// the distance between the points is ≤ its gap width + the other's size.
pub fn joint_too_near(p: P, width: f64, others: &[(P, f64)]) -> bool {
    others.iter().any(|&(q, size)| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt() <= width + size + JOINT_NEAR_TOL)
}

/// Tolerance of that comparison (a less-or-equal with tolerance; the caller's
/// value isn't known, estimated).
pub const JOINT_NEAR_TOL: f64 = 1e-6;

/// Lead shape. `Machine` takes the type, distances, angles and radii from the
/// machine's technology tables by contour class and quality (see `leads.rs`);
/// the others are one of the original's lead types with the part's own lead-in
/// and lead-out distances. The first three keep their saved names (old .snjob
/// files load unchanged).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum LeadType {
    /// Inclined lead-in and lead-out at 45° (type 5).
    Line,
    /// Straight then a quarter arc (laser lead, type 13 with angle 0).
    LineArc,
    /// Tangent arc in, inclined out (type 8).
    Arc,
    /// From the machine's tables, per contour class (automatic leads).
    #[default]
    Machine,
    /// Perpendicular in and out (type 1).
    Perpendicular,
    /// On a corner, extending its first side (type 10).
    Corner,
}

impl LeadType {
    pub const ALL: [LeadType; 6] = [LeadType::Machine, LeadType::Perpendicular, LeadType::Line, LeadType::Arc, LeadType::LineArc, LeadType::Corner];
    /// The label, the original's lead type number and the key agents name it by.
    fn info(self) -> (&'static str, u8, &'static str) {
        match self {
            LeadType::Line => ("Inclined", 5, "line"),
            LeadType::LineArc => ("Line + arc", 13, "line-arc"),
            LeadType::Arc => ("Arc", 8, "arc"),
            LeadType::Machine => ("Machine tables", 0, "machine"),
            LeadType::Perpendicular => ("Perpendicular", 1, "perpendicular"),
            LeadType::Corner => ("Corner", 10, "corner"),
        }
    }
    pub fn label(self) -> &'static str {
        self.info().0
    }
    /// The original's lead type number (0 for `Machine`: it varies by contour class).
    pub fn code(self) -> u8 {
        self.info().1
    }
    /// The key agents and the screenshots flag name it by.
    pub fn key(self) -> &'static str {
        self.info().2
    }
}

impl Default for PartTech {
    fn default() -> Self {
        PartTech {
            lead_in: 5.0,
            lead_out: 2.0,
            micro_joints: 0,
            joint_width: 0.5,
            quality: None,
            lead_type: LeadType::Line,
            corner_start: false,
            position: 1,
            loops: false,
            loop_size: 2.0,
            starts: [None; 8],
            joint_picks: [None; 12],
            joint_features: Default::default(),
            joint_type: JointType::Gap,
            joint_lead: JOINT_LEAD_DEFAULT,
            joint_angle: JOINT_ANGLE_DEFAULT,
            cut_ranges: Default::default(),
            overlap: 0.0,
            joint_every: 0.0,
            joint_lead_out: None,
            lead_edits: [None; LEAD_EDITS],
            joint_width_machine: None,
            joint_every_machine: None,
            hole_leads: SideLeads::default(),
            outline_leads: SideLeads::default(),
            smooth_leads: SmoothLeads::default(),
            shred: Shred::default(),
            program_joints_off: false,
        }
    }
}

impl PartTech {
    /// The leads of the holes (`inner`) or of the outline (LE12).
    pub fn side(&self, inner: bool) -> SideLeads {
        if inner { self.hole_leads } else { self.outline_leads }
    }

    pub fn side_mut(&mut self, inner: bool) -> &mut SideLeads {
        if inner { &mut self.hole_leads } else { &mut self.outline_leads }
    }

    /// The technology one side's cuts are planned with (LE12): Auto lead-ins
    /// used on that side alone gives it its own shape and position, placed
    /// automatically.
    pub fn for_side(&self, inner: bool) -> PartTech {
        let mut t = *self;
        let side = self.side(inner);
        if let Some((k, pos)) = side.auto {
            t.lead_type = k;
            t.position = pos;
            t.corner_start = true;
        }
        if let Some(l) = side.lead_in {
            t.lead_in = l;
        }
        t
    }

    /// Contour `ci`'s lead moved by hand, if any.
    pub fn lead_edit(&self, ci: usize) -> Option<LeadEdit> {
        self.lead_edits.iter().flatten().find(|e| e.contour as usize == ci).copied()
    }

    /// Put contour `ci`'s lead back to what the plan makes of it (LE6).
    /// Returns whether there was one.
    pub fn clear_lead_edit(&mut self, ci: usize) -> bool {
        let mut found = false;
        for e in self.lead_edits.iter_mut() {
            if e.is_some_and(|x| x.contour as usize == ci) {
                *e = None;
                found = true;
            }
        }
        found
    }

    /// Every point picked on the part (lead starts, joints, leads moved by
    /// hand) moved by `f`.
    pub fn map_points(&mut self, f: impl Fn(P) -> P) {
        self.starts.iter_mut().flatten().for_each(|s| s.1 = f(s.1));
        self.joint_picks.iter_mut().flatten().for_each(|s| s.1 = f(s.1));
        self.lead_edits.iter_mut().flatten().for_each(|e| e.at = f(e.at));
    }
}

/// Joint leads, from the original's defaults (rules A2, J1): lead-in distance
/// D 10.0 off the contour at 45° (the first two values are the distances, the
/// later two the radii); the gap 0.5, or 99999.999 = "use B164".
pub const JOINT_LEAD_DEFAULT: f64 = 10.0;
pub const JOINT_ANGLE_DEFAULT: f64 = 45.0;
/// Joint leads reach out into the scrap at most this share of the part gap, so
/// they never cut into the neighbouring part (rebuild's own safety rule, used
/// only when the machine has no joint overlap test, CT1 F133 ≤ 0).
pub const JOINT_LEAD_REACH: f64 = 0.8;

/// Micro-joint types. The original numbers them (rule J2): 1, 2, 7, 8
/// are joints in a corner; 3–6 are joints with a lead-out and a lead-in;
/// 9–11 are a plain uncut gap without leads.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum JointType {
    /// Beam off across the gap and straight on (types 9–11).
    Gap,
    /// Lead out into the scrap, gap, lead back in, both leads perpendicular
    /// (type 3: the angle is not used).
    Leads,
    /// On a corner, straddling it, with inclined leads (type 1).
    Corner,
    /// Like `Leads` with both leads inclined at the joint angle (type 4).
    LeadsInclined,
}

impl JointType {
    pub const ALL: [JointType; 4] = [JointType::Gap, JointType::Leads, JointType::LeadsInclined, JointType::Corner];
    /// The label and the original's type number.
    fn info(self) -> (&'static str, i32) {
        match self {
            JointType::Gap => ("Plain gap", 9),
            JointType::Leads => ("Leads, perpendicular", 3),
            JointType::LeadsInclined => ("Leads, inclined", 4),
            JointType::Corner => ("At corners, with leads", 1),
        }
    }
    pub fn label(self) -> &'static str {
        self.info().0
    }
    /// The original's type number this matches.
    pub fn code(self) -> i32 {
        self.info().1
    }
    /// Our type for one of the original's numbers (CT1 F000): 1/2/7/8 corner,
    /// 3 perpendicular leads, 4–6 inclined leads, 9–11 plain gap.
    pub fn from_code(code: i32) -> Option<JointType> {
        match code {
            1 | 2 | 7 | 8 => Some(JointType::Corner),
            3 => Some(JointType::Leads),
            4..=6 => Some(JointType::LeadsInclined),
            9..=11 => Some(JointType::Gap),
            _ => None,
        }
    }
    /// The original's category (rule J2): 1 for types
    /// 1–2, 2 for 7–8, 4 for 3–6 and 9–11, 0 otherwise.
    pub fn category(code: i32) -> i32 {
        match code {
            1 | 2 => 1,
            7 | 8 => 2,
            3..=6 | 9..=11 => 4,
            _ => 0,
        }
    }
    /// Types 1, 2, 7 and 8 are joints in a corner (rule J2).
    pub fn in_corner(code: i32) -> bool {
        matches!(code, 1 | 2 | 7 | 8)
    }
    pub fn has_leads(self) -> bool {
        self != JointType::Gap
    }
}

/// What kind of drawing element a run of the contour is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ElemKind {
    Line,
    Arc,
    Circle,
}

impl ElemKind {
    pub fn label(self) -> &'static str {
        match self {
            ElemKind::Line => "Line",
            ElemKind::Arc => "Arc",
            ElemKind::Circle => "Circle",
        }
    }
}

/// One selectable element of a part: a straight line, an arc (a run of short
/// segments without corners) or a whole circle.
#[derive(Clone, Debug)]
pub struct Element {
    pub contour: usize,
    pub kind: ElemKind,
    pub pts: Vec<P>,
    pub length: f64,
}

impl Element {
    /// Point halfway along the element — where the original puts a lead-in
    /// picked on an element (rule E4: length × 0.5).
    pub fn midpoint(&self) -> P {
        let half = self.length / 2.0;
        let mut acc = 0.0;
        for w in self.pts.windows(2) {
            let l = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
            if acc + l >= half && l > 0.0 {
                let t = (half - acc) / l;
                return [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
            }
            acc += l;
        }
        self.pts[0]
    }
}

/// Where a lead goes on a picked straight element (rule LP3): the pick's share of the element along it (distance from the
/// element's start to the projected pick ÷ length) at or below this puts the
/// lead near the start …
pub const LEAD_PICK_LOW: f64 = 0.33333;
/// … at or above this near the end, otherwise in the middle (rule LP3).
pub const LEAD_PICK_HIGH: f64 = 0.66666;
/// The element must be longer than this many tolerances plus the lead's
/// overlap (rule LP2).
pub const LEAD_ELEMENT_FACTOR: f64 = 4.0;
/// The linear tolerance passed in (the machine's: CF1 A005).
pub const LEAD_LINEAR_TOL: f64 = 0.01;

impl Element {
    /// The point where a lead picked at `pick` goes (rules LP2, LP3).
    /// Straight lines: refused unless `length > 4·tol + |overlap|`; then at
    /// `2·tol + overlap` from the start (first third), `length − 2·tol − overlap`
    /// (last third) or `(length − overlap) / 2` (middle). Arcs and circles, or
    /// no pick: the middle (rule E4), with the same length check.
    pub fn lead_point(&self, pick: Option<P>, overlap: f64, tol: f64) -> Option<P> {
        let w = overlap.abs();
        let l = self.length;
        if l <= tol * LEAD_ELEMENT_FACTOR + w {
            return None;
        }
        let (Some(p), ElemKind::Line) = (pick, self.kind) else { return Some(self.midpoint()) };
        let (a, b) = (self.pts[0], self.pts[self.pts.len() - 1]);
        let d = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
        let along = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]).clamp(0.0, l);
        let r = along / l;
        let s = if r <= LEAD_PICK_LOW {
            tol + tol + w
        } else if r < LEAD_PICK_HIGH {
            (l - w) * 0.5
        } else {
            l - (tol + tol) - w
        };
        Some([a[0] + d[0] * s, a[1] + d[1] * s])
    }
}

/// Turn more than this (degrees) at a vertex ends an element.
pub const ELEMENT_CORNER_DEG: f64 = 20.0;

/// Whether the points `t` lie (within `dxf::JOIN_TOL`) on the circle through
/// the three points `c`; never for three points in a line.
fn same_circle(c: [P; 3], t: [P; 2]) -> bool {
    let [a, v, b] = c;
    let dd = 2.0 * (a[0] * (v[1] - b[1]) + v[0] * (b[1] - a[1]) + b[0] * (a[1] - v[1]));
    if dd.abs() < 1e-12 {
        return false;
    }
    let s = |p: P| p[0] * p[0] + p[1] * p[1];
    let o = [
        (s(a) * (v[1] - b[1]) + s(v) * (b[1] - a[1]) + s(b) * (a[1] - v[1])) / dd,
        (s(a) * (b[0] - v[0]) + s(v) * (a[0] - b[0]) + s(b) * (v[0] - a[0])) / dd,
    ];
    let r = ((a[0] - o[0]).powi(2) + (a[1] - o[1]).powi(2)).sqrt();
    t.iter().all(|p| (((p[0] - o[0]).powi(2) + (p[1] - o[1]).powi(2)).sqrt() - r).abs() <= crate::dxf::JOIN_TOL)
}

/// Split every contour of a part into elements (lines, arcs, circles): an
/// element ends where the contour turns more than `ELEMENT_CORNER_DEG`, and
/// where a straight meets an arc running on from it (a piece more than
/// `leads::ELEMENT_LENGTH_RATIO` times longer or shorter than the one
/// before), the same breaks leads and joints use (`leads::is_break`). A
/// rectangle with round corners is four lines and four arcs, not one circle.
/// Pieces of different lengths on one circle (a hole drawn as arcs of
/// different sizes) stay one element.
pub fn elements_of(geo: &Geo) -> Vec<Element> {
    let mut out = vec![];
    let contours: Vec<&Vec<P>> = geo.holes.iter().chain(std::iter::once(&geo.outline)).collect();
    for (ci, pts) in contours.iter().enumerate() {
        let n = pts.len();
        if n < 2 {
            continue;
        }
        let d = |a: P, b: P| ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let corner = |i: usize| {
            let (a, v, b) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            let u = [v[0] - a[0], v[1] - a[1]];
            let w = [b[0] - v[0], b[1] - v[1]];
            let lu = (u[0] * u[0] + u[1] * u[1]).sqrt().max(1e-12);
            let lw = (w[0] * w[0] + w[1] * w[1]).sqrt().max(1e-12);
            let dot = ((u[0] * w[0] + u[1] * w[1]) / (lu * lw)).clamp(-1.0, 1.0);
            if dot.acos().to_degrees() > ELEMENT_CORNER_DEG {
                return true;
            }
            let ratio = crate::leads::ELEMENT_LENGTH_RATIO;
            // The circle comes from the three points on the short pieces' side
            // and must hold the two on the long side: a straight beside a
            // round corner never fits it, however the drawing is laid out.
            let (p, q) = (pts[(i + n - 2) % n], pts[(i + 2) % n]);
            let one_circle = if lw < lu { same_circle([v, b, q], [a, p]) } else { same_circle([p, a, v], [b, q]) };
            (lu > lw * ratio || lw > lu * ratio) && !one_circle
        };
        let corners: Vec<usize> = (0..n).filter(|&i| corner(i)).collect();
        if corners.is_empty() {
            let mut p: Vec<P> = pts.to_vec();
            p.push(pts[0]);
            let length = p.windows(2).map(|w| d(w[0], w[1])).sum();
            out.push(Element { contour: ci, kind: ElemKind::Circle, pts: p, length });
            continue;
        }
        for (k, &c0) in corners.iter().enumerate() {
            let c1 = corners[(k + 1) % corners.len()];
            let mut p = vec![pts[c0]];
            let mut i = c0;
            loop {
                i = (i + 1) % n;
                p.push(pts[i]);
                if i == c1 {
                    break;
                }
            }
            let length = p.windows(2).map(|w| d(w[0], w[1])).sum();
            let kind = if p.len() == 2 { ElemKind::Line } else { ElemKind::Arc };
            out.push(Element { contour: ci, kind, pts: p, length });
        }
    }
    out
}

/// Automatic micro-joints by contour size (rules P7, AM2): a contour is
/// *small* when its box is within `small` in both directions, *large* when it
/// reaches `large` in both, otherwise *medium*. Each class has a (fewest, most)
/// joint count, for parts (outer contours) and for holes; a value below 0 takes
/// `min` / `max` (CT1 F121 / F122). The pairs are (min, max), not counts
/// along X and Y.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct AutoJoints {
    /// F136 / F137 and F138 / F139.
    pub small: [f64; 2],
    pub large: [f64; 2],
    /// [small, medium, large] × (min, max): parts F142/F143, F121/F122, F148/F149;
    pub parts: [[i32; 2]; 3],
    /// holes F140/F141, F144/F145, F146/F147.
    pub holes: [[i32; 2]; 3],
    /// F121 / F122: the fallback fewest and most.
    pub min: u32,
    pub max: u32,
}

impl Default for AutoJoints {
    /// The original's defaults (rule P7): small limit 0×0, large
    /// limit 99999.999 — every contour is medium — and 0 / 99999 joints.
    fn default() -> Self {
        AutoJoints { small: [0.0, 0.0], large: [99999.999, 99999.999], parts: [[-1, -1]; 3], holes: [[-1, -1]; 3], min: 0, max: 99999 }
    }
}

impl AutoJoints {
    /// (fewest, most) joints for a contour box of `w` × `h`.
    pub fn limits(&self, w: f64, h: f64, hole: bool) -> (u32, u32) {
        let small = w <= self.small[0] && h <= self.small[1];
        let large = w >= self.large[0] && h >= self.large[1];
        let k = if small { 0 } else if large { 2 } else { 1 };
        let pair = if hole { self.holes[k] } else { self.parts[k] };
        let lo = if pair[0] < 0 { self.min } else { pair[0] as u32 };
        let hi = if pair[1] < 0 { self.max } else { pair[1] as u32 };
        (lo, hi)
    }
    /// Joints on a contour of length `per` and box `w` × `h`, one per `every` mm
    /// within the size class's limits (see `joints::count`).
    pub fn count_for(&self, per: f64, every: f64, w: f64, h: f64, hole: bool) -> u32 {
        let (lo, hi) = self.limits(w, h, hole);
        crate::joints::count(per, every, lo, hi, crate::leads::LIN_TOL).0
    }
}

impl PartTech {
    pub fn joint_rule(&self, ci: usize) -> Option<JointRule> {
        self.joint_features.iter().flatten().find(|r| r.0 == ci).map(|r| r.1)
    }

    /// AM8, HD3: follow cut contours through drawing edits, dropping removed
    /// cuts: the joint settings by feature and the cutouts shredded by hand.
    pub fn move_joint_features(&mut self, moved: &[Option<usize>]) {
        for row in &mut self.joint_features {
            *row = row.and_then(|(ci, rule)| Some((moved.get(ci).copied().flatten()?, rule)));
        }
        self.shred.move_picks(moved);
    }

    /// How many technology items the part carries (shown in the warning, like the
    /// count the original passes to its warning dialog).
    pub fn items(&self) -> u32 {
        1 + u32::from(self.lead_out > 0.0)
            + self.micro_joints
            + u32::from(self.quality.is_some())
            + self.starts.iter().flatten().count() as u32
            + self.joint_features.iter().flatten().count() as u32
            + self.joint_picks.iter().flatten().count() as u32
            + self.lead_edits.iter().flatten().count() as u32
            + u32::from(self.shred.auto)
            + self.shred.picks.iter().flatten().count() as u32
    }

    /// Is the joint gap still the one Automatic micro-joints took from the
    /// machine (GS14)?
    pub fn joint_width_is_machines(&self) -> bool {
        self.joint_width_machine.is_some_and(|w| (w - self.joint_width).abs() < 1e-9)
    }

    /// Is the joint spacing still the one Automatic micro-joints took from
    /// the machine (GS14)?
    pub fn joint_every_is_machines(&self) -> bool {
        self.joint_every_machine.is_some_and(|e| (e - self.joint_every).abs() < 1e-9)
    }
}

/// Geometry of a part in local coordinates (0..w, 0..h), y up.
pub struct Geo {
    pub outline: Vec<P>,
    /// Convex pieces that together fill the outline (for drawing).
    pub fills: Vec<Vec<P>>,
    /// Inner contours (all convex).
    pub holes: Vec<Vec<P>>,
}

pub fn circle(cx: f64, cy: f64, r: f64, n: usize) -> Vec<P> {
    // At least fine enough for the drawing tolerance on a big circle (BL38).
    let n = n.max(crate::dxf::arc_segments(r, std::f64::consts::TAU));
    (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// A plain w × h plate with these holes.
fn plate(w: f64, h: f64, holes: Vec<Vec<P>>) -> Geo {
    Geo { outline: rect(0.0, 0.0, w, h), fills: vec![rect(0.0, 0.0, w, h)], holes }
}

fn slot(cx: f64, cy: f64, len: f64, r: f64) -> Vec<P> {
    let half = (len / 2.0 - r).max(0.0);
    let mut pts = Vec::new();
    let n = crate::dxf::arc_segments(r, std::f64::consts::PI).max(12);
    for i in 0..=n {
        let a = -std::f64::consts::FRAC_PI_2 + i as f64 / n as f64 * std::f64::consts::PI;
        pts.push([cx + half + r * a.cos(), cy + r * a.sin()]);
    }
    for i in 0..=n {
        let a = std::f64::consts::FRAC_PI_2 + i as f64 / n as f64 * std::f64::consts::PI;
        pts.push([cx - half + r * a.cos(), cy + r * a.sin()]);
    }
    pts
}

impl Part {
    pub fn geometry(&self) -> Geo {
        let (w, h) = (self.w, self.h);
        let m = w.min(h);
        match self.shape {
            Shape::Rectangle => plate(w, h, vec![]),
            Shape::LBracket => {
                let t = 0.4 * m;
                let r = (t * 0.18).max(2.0);
                Geo {
                    outline: vec![[0.0, 0.0], [w, 0.0], [w, t], [t, t], [t, h], [0.0, h]],
                    fills: vec![rect(0.0, 0.0, w, t), rect(0.0, t, t, h)],
                    holes: vec![
                        circle(w - t * 0.6, t / 2.0, r, 24),
                        circle(t / 2.0, h - t * 0.6, r, 24),
                    ],
                }
            }
            Shape::Disc => {
                let o = circle(m / 2.0, m / 2.0, m / 2.0, 64);
                Geo {
                    fills: vec![o.clone()],
                    outline: o,
                    holes: vec![circle(m / 2.0, m / 2.0, m * 0.15, 32)],
                }
            }
            Shape::Flange => {
                let inset = m * 0.12;
                let r = m * 0.05;
                plate(w, h, vec![
                    circle(inset, inset, r, 24),
                    circle(w - inset, inset, r, 24),
                    circle(w - inset, h - inset, r, 24),
                    circle(inset, h - inset, r, 24),
                    circle(w / 2.0, h / 2.0, m * 0.25, 48),
                ])
            }
            Shape::Triangle => {
                let o = vec![[0.0, 0.0], [w, 0.0], [0.0, h]];
                Geo { fills: vec![o.clone()], outline: o, holes: vec![] }
            }
            Shape::Strip => {
                // Holes along the long side, about every 110 mm.
                let long = w.max(h);
                let n = ((long / 110.0).floor() as usize).max(1);
                let step = long / n as f64;
                let r = (m * 0.08).clamp(1.5, 8.0);
                let holes = (0..n)
                    .map(|i| {
                        let t = step * (i as f64 + 0.5);
                        if w >= h { circle(t, h / 2.0, r, 16) } else { circle(w / 2.0, t, r, 16) }
                    })
                    .collect();
                plate(w, h, holes)
            }
            Shape::Custom => match &self.custom {
                Some(c) => Geo { outline: c.outline.clone(), fills: c.fills.clone(), holes: c.holes.clone() },
                None => plate(w, h, vec![]),
            },
            Shape::PlateHole => plate(w, h, vec![circle(w / 2.0, h / 2.0, m * 0.2, 40)]),
            Shape::SlottedPlate => plate(w, h, vec![slot(w / 2.0, h / 2.0, w * 0.6, (h * 0.12).max(2.0))]),
        }
    }

    /// Bounding box size of the part (the disc is always square).
    pub fn bbox(&self) -> (f64, f64) {
        if self.shape == Shape::Disc {
            let m = self.w.min(self.h);
            (m, m)
        } else {
            (self.w, self.h)
        }
    }

    pub fn net_area(&self) -> f64 {
        let g = self.geometry();
        area(&g.outline) - g.holes.iter().map(|h| area(h)).sum::<f64>()
    }

    pub fn cut_length(&self) -> f64 {
        let g = self.geometry();
        perimeter(&g.outline) + g.holes.iter().map(|h| perimeter(h)).sum::<f64>()
    }

    pub fn pierces(&self) -> usize {
        1 + self.geometry().holes.len()
    }

    /// The quality set by hand on each contour the part cuts, in the order of
    /// `geometry()` (holes, then the outline); empty or `None` where nothing
    /// is set by hand (CQ6). A built-in shape has none.
    pub fn cut_qualities(&self) -> Vec<Option<CutQuality>> {
        match (self.shape, &self.custom) {
            (Shape::Custom, Some(c)) => c.cut_qualities(),
            _ => vec![],
        }
    }
}

/// Area of a closed polygon (shoelace), mm².
pub fn area(p: &[P]) -> f64 {
    let n = p.len();
    ((0..n).map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1]).sum::<f64>() / 2.0).abs()
}

pub fn perimeter(poly: &[P]) -> f64 {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
        })
        .sum()
}

pub fn centroid(poly: &[P]) -> P {
    let n = poly.len().max(1) as f64;
    let (sx, sy) = poly.iter().fold((0.0, 0.0), |a, p| (a.0 + p[0], a.1 + p[1]));
    [sx / n, sy / n]
}

/// A part placed on a sheet. `w`/`h` are the placed footprint. The part is
/// first mirrored (if `mirror`), then turned `turns` × 90° counter-clockwise —
/// the original allows 0/90/180/270°, plain or mirrored (rule R1) — and, when
/// turned by hand to another angle, `spin` more (HM14).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Placed {
    pub part: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub turns: u8,
    pub mirror: bool,
    /// The rest of a turn to an angle that isn't a quarter turn (HM14). None
    /// for every part the nester places.
    #[serde(default, skip_serializing_if = "Spin::is_none")]
    pub spin: Spin,
}

/// The part of a turn beyond the quarter turns, for a part turned by hand to
/// any angle (HM14): `deg` in (0°, 90°). Such a part is mirrored, turned by
/// its whole angle about its own origin, then moved by `dx`, `dy` so the box
/// of its turned outline starts at the placement's x, y.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Spin {
    pub deg: f64,
    pub dx: f64,
    pub dy: f64,
}

impl Spin {
    pub const NONE: Spin = Spin { deg: 0.0, dx: 0.0, dy: 0.0 };
    /// A plain quarter turn.
    pub fn is_none(&self) -> bool {
        self.deg == 0.0
    }
}

/// Angles this close to a quarter turn are that quarter turn (degrees).
pub const ANGLE_EPS: f64 = 1e-6;

/// An angle (degrees, any sign) as quarter turns and the rest in [0°, 90°).
pub fn split_angle(angle: f64) -> (u8, f64) {
    let a = if angle.is_finite() { angle.rem_euclid(360.0) } else { 0.0 };
    let mut q = (a / 90.0).floor() as i64;
    let mut rest = a - q as f64 * 90.0;
    if rest < ANGLE_EPS {
        rest = 0.0;
    } else if 90.0 - rest < ANGLE_EPS {
        rest = 0.0;
        q += 1;
    }
    (q.rem_euclid(4) as u8, rest)
}

/// An angle as a plain number to 0.01°: "90", "32.5".
pub fn angle_num(angle: f64) -> String {
    let r = (angle * 100.0).round() / 100.0;
    format!("{}", if r == 0.0 { 0.0 } else { r })
}

/// An angle for people: "90°", "32.5°".
pub fn angle_text(angle: f64) -> String {
    format!("{}°", angle_num(angle))
}

/// May the part sit at `angle`°, plain or mirrored? Quarter turns follow its
/// eight rotations (R1); any other angle needs "may turn 90°" (HM14).
pub fn angle_allowed(p: &Part, angle: f64, mirror: bool) -> bool {
    match split_angle(angle) {
        (k, rest) if rest == 0.0 => turn_allowed(p, k, mirror),
        _ => free_angles_allowed(p, mirror),
    }
}

/// May the part (plain or mirrored) take angles other than quarter turns?
/// Only when it may turn 90° and isn't kept to the grain (HM14, GR1).
pub fn free_angles_allowed(p: &Part, mirror: bool) -> bool {
    p.may_turn_90() && (!mirror || p.bevels.is_empty() && p.rots.mirrored.iter().any(|&m| m))
}

/// Part `part` (= `p`) at `angle`° counter-clockwise, after the mirror, with
/// its footprint's corner at 0, 0: a quarter turn takes the part's box, as the
/// nester places it; any other angle the box of the turned outline (HM14).
pub fn oriented(p: &Part, part: usize, angle: f64, mirror: bool) -> Placed {
    let (turns, deg) = split_angle(angle);
    let (w, h) = p.bbox();
    if deg == 0.0 {
        let (w, h) = if turns % 2 == 1 { (h, w) } else { (w, h) };
        return Placed { part, x: 0.0, y: 0.0, w, h, turns, mirror, spin: Spin::NONE };
    }
    let probe = Placed { part, x: 0.0, y: 0.0, w, h, turns, mirror, spin: Spin { deg, dx: 0.0, dy: 0.0 } };
    let b = bbox_of(&p.geometry().outline.iter().map(|&q| probe.map(q)).collect::<Vec<P>>());
    Placed { w: b[2] - b[0], h: b[3] - b[1], spin: Spin { deg, dx: -b[0], dy: -b[1] }, ..probe }
}

/// Where the middle of the part's own box lands on the sheet: the point a
/// part turns about (HM5, HM14).
pub fn placed_pivot(p: &Part, pl: &Placed) -> P {
    let (w, h) = p.bbox();
    pl.map([w / 2.0, h / 2.0])
}

impl Placed {
    /// Turned a quarter (90° or 270°): the footprint is the part's box swapped.
    pub fn rotated(&self) -> bool {
        self.turns % 2 == 1
    }
    /// The turn in degrees, counter-clockwise, in [0°, 360°).
    pub fn angle(&self) -> f64 {
        (self.turns % 4) as f64 * 90.0 + self.spin.deg
    }
    /// Where a sheet point is on the part as drawn: `map` undone.
    pub fn unmap(&self, q: P) -> P {
        let o = self.map([0.0, 0.0]);
        let (x, y) = (self.map([1.0, 0.0]), self.map([0.0, 1.0]));
        let (a, b, d) = ([x[0] - o[0], x[1] - o[1]], [y[0] - o[0], y[1] - o[1]], [q[0] - o[0], q[1] - o[1]]);
        let det = a[0] * b[1] - a[1] * b[0];
        [(d[0] * b[1] - d[1] * b[0]) / det, (a[0] * d[1] - a[1] * d[0]) / det]
    }
    /// Map a point in the part's local coordinates onto the sheet.
    pub fn map(&self, p: P) -> P {
        if !self.spin.is_none() {
            let (s, c) = self.angle().to_radians().sin_cos();
            let lx = if self.mirror { -p[0] } else { p[0] };
            return [self.x + self.spin.dx + lx * c - p[1] * s, self.y + self.spin.dy + lx * s + p[1] * c];
        }
        let (bw, bh) = if self.rotated() { (self.h, self.w) } else { (self.w, self.h) };
        let lx = if self.mirror { bw - p[0] } else { p[0] };
        let ly = p[1];
        let (rx, ry) = match self.turns % 4 {
            0 => (lx, ly),
            1 => (bh - ly, lx),
            2 => (bw - lx, bh - ly),
            _ => (ly, bw - lx),
        };
        [self.x + rx, self.y + ry]
    }
    pub fn contains(&self, p: P) -> bool {
        p[0] >= self.x && p[0] <= self.x + self.w && p[1] >= self.y && p[1] <= self.y + self.h
    }
    /// The footprint as (x0, y0, x1, y1).
    pub fn bbox4(&self) -> [f64; 4] {
        [self.x, self.y, self.x + self.w, self.y + self.h]
    }
    /// True when the two boxes are closer than `gap`.
    pub fn clashes(&self, o: &Placed, gap: f64) -> bool {
        self.x < o.x + o.w + gap && o.x < self.x + self.w + gap && self.y < o.y + o.h + gap && o.y < self.y + self.h + gap
    }
}

// ---------------------------------------------------------------------------
// Round parts. The original recognises a part whose outside is one full circle
// (rule C1: the outer contour is a single element, a circle or an arc of 360°)
// and tests round shapes with true circle geometry, not their boxes (rule C4:
// circle–circle, segment–circle and arc–circle tests).
// ---------------------------------------------------------------------------

/// An imported outline counts as a circle when every point lies within this
/// share of the mean radius (our outlines are polygons, not single arcs).
pub const CIRCLE_TOL: f64 = 0.005;
/// …and it has at least this many points.
pub const CIRCLE_MIN_POINTS: usize = 16;

/// Centre (part coordinates) and radius when the part's outside is a full circle.
pub fn part_circle(p: &Part) -> Option<(P, f64)> {
    match p.shape {
        Shape::Disc => {
            let m = p.w.min(p.h);
            Some(([m / 2.0, m / 2.0], m / 2.0))
        }
        Shape::Custom => {
            // Read the imported outline where it is stored (a part without
            // geometry has a 4-point box, never a circle).
            let o: &[P] = match &p.custom {
                Some(c) => &c.outline,
                None => return None,
            };
            if o.len() < CIRCLE_MIN_POINTS {
                return None;
            }
            let c = centroid(o);
            let ds: Vec<f64> = o.iter().map(|q| ((q[0] - c[0]).powi(2) + (q[1] - c[1]).powi(2)).sqrt()).collect();
            let r = ds.iter().sum::<f64>() / ds.len() as f64;
            (r > 0.0 && ds.iter().all(|d| (d - r).abs() <= r * CIRCLE_TOL)).then_some((c, r))
        }
        _ => None,
    }
}

/// The circle of a placed round part, on the sheet.
pub fn placed_circle(parts: &[Part], pl: &Placed) -> Option<(P, f64)> {
    let (c, r) = part_circle(parts.get(pl.part)?)?;
    Some((pl.map(c), r))
}

pub(crate) fn dist(a: P, b: P) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Is the sheet point `w` on the part itself (inside its outline, not in a hole)?
/// Parts tucked into each other's notches have overlapping boxes, so picking
/// follows the contour.
pub fn placed_contains(parts: &[Part], pl: &Placed, w: P) -> bool {
    if !pl.contains(w) {
        return false;
    }
    let (o, holes) = placed_shape(parts, pl);
    point_in_poly(&o, w) && !holes.iter().any(|h| point_in_poly(h, w))
}

/// A placed part's outline and holes, on the sheet.
pub fn placed_shape(parts: &[Part], pl: &Placed) -> (Vec<P>, Vec<Vec<P>>) {
    let p = &parts[pl.part];
    // An imported part's outline and holes are read where they are stored.
    if let (Shape::Custom, Some(c)) = (p.shape, &p.custom) {
        return (c.outline.iter().map(|&q| pl.map(q)).collect(), c.holes.iter().map(|h| h.iter().map(|&q| pl.map(q)).collect()).collect());
    }
    let g = p.geometry();
    (g.outline.iter().map(|&q| pl.map(q)).collect(), g.holes.iter().map(|h| h.iter().map(|&q| pl.map(q)).collect()).collect())
}

/// A placed part's outline and the holes another part may sit in, on the
/// sheet: a shredded cutout isn't one (HD10), since its shred lines would
/// cut through the part. Collisions are tested with it.
pub fn placed_solid_shape(parts: &[Part], pl: &Placed) -> PlacedShape {
    let (o, mut holes) = placed_shape(parts, pl);
    let p = &parts[pl.part];
    if p.tech.is_some_and(|t| t.shred.any()) {
        let shredded = crate::engine::shred::shredded(p);
        let mut k = 0;
        holes.retain(|_| {
            k += 1;
            !shredded.get(k - 1).copied().unwrap_or(false)
        });
    }
    (o, holes)
}

/// A placed part's outline alone, on the sheet (`placed_shape(..).0`).
fn placed_outline(parts: &[Part], pl: &Placed) -> Vec<P> {
    let p = &parts[pl.part];
    if let (Shape::Custom, Some(c)) = (p.shape, &p.custom) {
        return c.outline.iter().map(|&q| pl.map(q)).collect();
    }
    p.geometry().outline.iter().map(|&q| pl.map(q)).collect()
}

/// A placed part's outline and holes on the sheet.
pub type PlacedShape = (Vec<P>, Vec<Vec<P>>);

/// The same place, to the last bit (a part at -0.0 is not the part at 0.0:
/// its outline adds up differently).
fn same_place(a: &Placed, b: &Placed) -> bool {
    a.part == b.part
        && a.turns == b.turns
        && a.mirror == b.mirror
        && [a.x, a.y, a.w, a.h, a.spin.deg, a.spin.dx, a.spin.dy].map(f64::to_bits) == [b.x, b.y, b.w, b.h, b.spin.deg, b.spin.dx, b.spin.dy].map(f64::to_bits)
}

/// The round test and the sheet outlines of the parts on a sheet, worked out
/// once for one whole operation (a slide, a compaction, a search for a free
/// spot) instead of again for every clash test. A sheet outline is kept with
/// the place it was worked out for and is worked out again when the part has
/// moved since, so the answers are always those of `placed_circle` and
/// `placed_shape`.
pub struct ShapeMemo<'a> {
    parts: &'a [Part],
    circles: Vec<Option<Option<(P, f64)>>>,
    shapes: Vec<Option<Kept>>,
}

/// A sheet outline kept for a part at `at`, with its rings' edges filed for
/// moves along X (`filed[1]`) and along Y (`filed[0]`) once asked for.
struct Kept {
    at: Placed,
    shape: PlacedShape,
    filed: [Option<Vec<AcrossIx>>; 2],
}

impl<'a> ShapeMemo<'a> {
    pub fn new(parts: &'a [Part]) -> Self {
        ShapeMemo { parts, circles: vec![None; parts.len()], shapes: vec![] }
    }

    pub fn parts(&self) -> &'a [Part] {
        self.parts
    }

    /// `placed_circle(parts, pl)`.
    pub fn circle(&mut self, pl: &Placed) -> Option<(P, f64)> {
        let part = self.parts.get(pl.part)?;
        let (c, r) = (*self.circles[pl.part].get_or_insert_with(|| part_circle(part)))?;
        Some((pl.map(c), r))
    }

    /// `placed_solid_shape(parts, pl)` of the part at index `k` on the sheet.
    pub fn shape(&mut self, k: usize, pl: &Placed) -> &PlacedShape {
        &self.kept(k, pl).shape
    }

    fn kept(&mut self, k: usize, pl: &Placed) -> &mut Kept {
        if self.shapes.len() <= k {
            self.shapes.resize_with(k + 1, || None);
        }
        if !self.shapes[k].as_ref().is_some_and(|e| same_place(&e.at, pl)) {
            self.shapes[k] = Some(Kept { at: *pl, shape: placed_solid_shape(self.parts, pl), filed: [None, None] });
        }
        self.shapes[k].as_mut().expect("just filled")
    }

    /// `shape(k, pl)` with each ring's edges filed for a move along `u` (an
    /// axis): the outline's first, then each hole's, as `AcrossIx::for_move`
    /// files them. None when `u` is not an axis.
    pub fn filed(&mut self, k: usize, pl: &Placed, u: P) -> Option<(&PlacedShape, &[AcrossIx])> {
        let ax = across(u)?;
        let e = self.kept(k, pl);
        if e.filed[ax].is_none() {
            e.filed[ax] = Some(std::iter::once(&e.shape.0).chain(e.shape.1.iter()).map(|r| AcrossIx::new(r, ax)).collect());
        }
        Some((&e.shape, e.filed[ax].as_deref().expect("just filled")))
    }

    /// A part being tried at a new place, for `clash`.
    pub fn moving(&mut self, pl: Placed) -> Moving {
        Moving { pl, circle: self.circle(&pl), shape: None }
    }

    /// `clash_exact(parts, &mv.pl, o, gap)` where `o` is the part at index `k`
    /// on the sheet.
    pub fn clash(&mut self, mv: &mut Moving, k: usize, o: &Placed, gap: f64) -> bool {
        if !mv.pl.clashes(o, gap) {
            return false;
        }
        let cb = self.circle(o);
        if let Some(r) = circles_clash(mv.circle, cb, gap) {
            return r;
        }
        let parts = self.parts;
        let sa = mv.shape.get_or_insert_with(|| placed_solid_shape(parts, &mv.pl));
        shapes_clash(sa, self.shape(k, o), gap)
    }
}

/// A part being tried at one place: its circle and (once needed) its sheet
/// outline, worked out once for all the parts it is tested against.
pub struct Moving {
    pub pl: Placed,
    circle: Option<(P, f64)>,
    shape: Option<PlacedShape>,
}

pub(crate) fn seg_point_dist(p: P, a: P, b: P) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-18 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) };
    dist(p, [a[0] + t * dx, a[1] + t * dy])
}

pub(crate) fn seg_seg_dist(a: P, b: P, c: P, d: P) -> f64 {
    if segs_cross(a, b, c, d) {
        return 0.0;
    }
    seg_point_dist(a, c, d).min(seg_point_dist(b, c, d)).min(seg_point_dist(c, a, b)).min(seg_point_dist(d, a, b))
}

pub(crate) fn bbox_of<'a>(poly: impl IntoIterator<Item = &'a P>) -> [f64; 4] {
    poly.into_iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}

/// The placement's stored footprint grown to take in its part's outline as
/// it is now (`outline` in the part's own coordinates), for quick box tests:
/// a footprint stored before the part was made bigger can't hide it.
pub fn real_box(outline: &[P], pl: &Placed) -> [f64; 4] {
    outline.iter().fold(pl.bbox4(), |b, &q| {
        let q = pl.map(q);
        [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])]
    })
}

/// Are two closed contours closer than `gap` anywhere? Element by element, each
/// pair first tested by its box (like the original does before its exact
/// segment/arc/circle tests, rule T-S2).
pub fn contours_within(a: &[P], b: &[P], gap: f64) -> bool {
    if a.len().saturating_mul(b.len()) <= 1024 {
        return contours_within_all(a, b, gap);
    }
    EdgeIndex::new(b, gap).near(a)
}

/// A closed ring's edges filed by their height range grown by `gap`, in cells
/// of equal height, so a contour or a point is checked against the edges at
/// its own height instead of the whole ring. Edge k runs from point k to
/// point k + 1.
pub(crate) struct EdgeIndex<'a> {
    ring: &'a [P],
    gap: f64,
    bb: [f64; 4],
    cells: Cells,
    /// Each edge's first cell.
    first: Vec<usize>,
}

impl<'a> EdgeIndex<'a> {
    pub(crate) fn new(ring: &'a [P], gap: f64) -> Self {
        let nb = ring.len();
        let grown: Vec<[f64; 2]> = (0..nb)
            .map(|j| {
                let (r, s) = (ring[j], ring[(j + 1) % nb]);
                let (lo, hi) = (r[1].min(s[1]) - gap, r[1].max(s[1]) + gap);
                [lo.min(hi), lo.max(hi)]
            })
            .collect();
        let cells = Cells::new(&grown, nb / 2);
        let first = grown.iter().map(|g| cells.cell(g[0])).collect();
        EdgeIndex { ring, gap, bb: bbox_of(ring), cells, first }
    }

    /// Is the point inside the ring? The same even-odd count as
    /// point_in_poly: only an edge spanning the point's height can be
    /// crossed, and those are all filed in the cell of that height.
    pub(crate) fn holds(&self, p: P) -> bool {
        let n = self.ring.len();
        let mut inside = false;
        for &k in self.cells.at(self.cells.cell(p[1])) {
            let k = k as usize;
            let (a, b) = (self.ring[(k + 1) % n], self.ring[k]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
                inside = !inside;
            }
        }
        inside
    }

    /// `contours_within(a, ring, gap)`: the same pair tests on the same
    /// numbers, but each edge of `a` looks only at the ring's edges whose
    /// grown height range meets its own: every other pair is one the box
    /// test below skips anyway.
    pub(crate) fn near(&self, a: &[P]) -> bool {
        let (b, bb, gap, cells, first) = (self.ring, self.bb, self.gap, &self.cells, &self.first);
        let nb = b.len();
        for i in 0..a.len() {
            let (p, q) = (a[i], a[(i + 1) % a.len()]);
            if p[0].max(q[0]) < bb[0] - gap || p[0].min(q[0]) > bb[2] + gap || p[1].max(q[1]) < bb[1] - gap || p[1].min(q[1]) > bb[3] + gap {
                continue;
            }
            let (c0, c1) = (cells.cell(p[1].min(q[1])), cells.cell(p[1].max(q[1])));
            for c in c0..=c1 {
                for &j in cells.at(c) {
                    let j = j as usize;
                    // Each pair once: in the first cell both ranges share.
                    if first[j].max(c0) != c {
                        continue;
                    }
                    let (r, s) = (b[j], b[(j + 1) % nb]);
                    if p[0].max(q[0]) < r[0].min(s[0]) - gap || p[0].min(q[0]) > r[0].max(s[0]) + gap || p[1].max(q[1]) < r[1].min(s[1]) - gap || p[1].min(q[1]) > r[1].max(s[1]) + gap {
                        continue;
                    }
                    if seg_seg_dist(p, q, r, s) < gap {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// Items filed by a range of one coordinate into cells of equal size, for
/// looking up the items whose range holds a value. A value's cell never
/// goes down as the value goes up, so an item whose range holds a value
/// is filed in that value's cell.
pub(crate) struct Cells {
    lo: f64,
    scale: f64,
    n: usize,
    start: Vec<u32>,
    items: Vec<u32>,
}

impl Cells {
    /// `ranges` as [low, high] with low <= high; about `n` cells.
    pub(crate) fn new(ranges: &[[f64; 2]], n: usize) -> Cells {
        let lo = ranges.iter().fold(f64::INFINITY, |m, r| m.min(r[0]));
        let hi = ranges.iter().fold(f64::NEG_INFINITY, |m, r| m.max(r[1]));
        let mut n = n.clamp(1, 1 << 14);
        let mut scale = n as f64 / (hi - lo);
        if !(scale.is_finite() && scale > 0.0) {
            n = 1;
            scale = 0.0;
        }
        let mut c = Cells { lo, scale, n, start: vec![0; n + 1], items: vec![] };
        // Long items lie in many cells: fewer, bigger cells when the filing
        // would grow far beyond the number of items.
        let mut total: usize = ranges.iter().map(|r| c.cell(r[1]) - c.cell(r[0]) + 1).sum();
        while c.n > 1 && total > 16 * ranges.len() + c.n {
            c.n = (c.n / 4).max(1);
            c.scale = if c.n == 1 { 0.0 } else { c.n as f64 / (hi - lo) };
            total = ranges.iter().map(|r| c.cell(r[1]) - c.cell(r[0]) + 1).sum();
        }
        let n = c.n;
        c.start = vec![0; n + 1];
        for r in ranges {
            for k in c.cell(r[0])..=c.cell(r[1]) {
                c.start[k + 1] += 1;
            }
        }
        for k in 0..n {
            c.start[k + 1] += c.start[k];
        }
        let mut fill = c.start.clone();
        c.items = vec![0; c.start[n] as usize];
        for (i, r) in ranges.iter().enumerate() {
            for k in c.cell(r[0])..=c.cell(r[1]) {
                c.items[fill[k] as usize] = i as u32;
                fill[k] += 1;
            }
        }
        c
    }

    pub(crate) fn cell(&self, v: f64) -> usize {
        let k = ((v - self.lo) * self.scale).floor();
        if !(k > 0.0) {
            0
        } else if k >= self.n as f64 {
            self.n - 1
        } else {
            k as usize
        }
    }

    /// The items filed in cell `k`, in the order given.
    pub(crate) fn at(&self, k: usize) -> &[u32] {
        &self.items[self.start[k] as usize..self.start[k + 1] as usize]
    }
}

/// `contours_within` testing every pair of edges (the plain search; small
/// contours use it as it is).
fn contours_within_all(a: &[P], b: &[P], gap: f64) -> bool {
    let bb = bbox_of(b);
    for i in 0..a.len() {
        let (p, q) = (a[i], a[(i + 1) % a.len()]);
        if p[0].max(q[0]) < bb[0] - gap || p[0].min(q[0]) > bb[2] + gap || p[1].max(q[1]) < bb[1] - gap || p[1].min(q[1]) > bb[3] + gap {
            continue;
        }
        for j in 0..b.len() {
            let (r, s) = (b[j], b[(j + 1) % b.len()]);
            if p[0].max(q[0]) < r[0].min(s[0]) - gap || p[0].min(q[0]) > r[0].max(s[0]) + gap || p[1].max(q[1]) < r[1].min(s[1]) - gap || p[1].min(q[1]) > r[1].max(s[1]) + gap {
                continue;
            }
            if seg_seg_dist(p, q, r, s) < gap {
                return true;
            }
        }
    }
    false
}

/// `inner` lies inside `outer`'s outline: allowed only when it sits wholly in
/// one of `outer`'s holes with the gap all round (parts nested in holes).
pub fn inside_clash(inner: &[P], outer: &(Vec<P>, Vec<Vec<P>>), gap: f64) -> bool {
    let Some(&p0) = inner.first() else { return false };
    if !point_in_poly(&outer.0, p0) {
        return false;
    }
    match outer.1.iter().find(|h| point_in_poly(h, p0)) {
        Some(h) => !inner.iter().all(|&q| point_in_poly(h, q)) || contours_within(inner, h, gap),
        None => true,
    }
}

/// True when two placed parts are closer than `gap`, by their real contours
/// (the original tests every element of one contour against the other,
/// rule T-S1). The boxes are only a quick first
/// check; round parts use their exact circle; a part may sit in another's hole.
pub fn clash_exact(parts: &[Part], a: &Placed, b: &Placed, gap: f64) -> bool {
    a.clashes(b, gap) && clash_contours(parts, a, b, gap, true)
}

/// `clash_exact` without the quick test of the stored boxes. `solid`: a
/// shredded cutout takes no part (HD10); without it the parts are taken as
/// cut, where a part in a shredded cutout is clear of it (HD11).
pub fn clash_contours(parts: &[Part], a: &Placed, b: &Placed, gap: f64, solid: bool) -> bool {
    if let Some(r) = circles_clash(placed_circle(parts, a), placed_circle(parts, b), gap) {
        return r;
    }
    let shape = if solid { placed_solid_shape } else { placed_shape };
    let (sa, sb) = (shape(parts, a), shape(parts, b));
    shapes_clash(&sa, &sb, gap)
}

/// Two round parts (their circles on the sheet): closer than `gap` or not;
/// None when one isn't round or one circle lies wholly inside the other.
fn circles_clash(a: Option<(P, f64)>, b: Option<(P, f64)>, gap: f64) -> Option<bool> {
    if let (Some((ca, ra)), Some((cb, rb))) = (a, b) {
        let d = dist(ca, cb);
        // One circle wholly inside the other may sit in its hole: the contours decide.
        if d + ra.min(rb) > ra.max(rb) {
            return Some(d < ra + rb + gap);
        }
    }
    None
}

/// Two placed parts' contours closer than `gap`, one inside the other
/// counting unless it sits in a hole with the gap all round.
fn shapes_clash(sa: &PlacedShape, sb: &PlacedShape, gap: f64) -> bool {
    contours_within(&sa.0, &sb.0, gap) || inside_clash(&sa.0, sb, gap) || inside_clash(&sb.0, sa, gap)
}

/// How far contour `a` can travel along unit direction `u` before it touches
/// contour `b` (rays from each one's corners to the other's edges); None if never.
pub fn contact_along(a: &[P], b: &[P], u: P) -> Option<f64> {
    // Along an axis (every slide, drag and compaction moves along one) a ray
    // from a corner can only meet an edge whose extent across the move holds
    // that corner: the edges are looked up by it instead of all tried.
    match across(u) {
        Some(k) if a.len().saturating_mul(b.len()) > 64 => contact_along_axis(a, b, u, k),
        _ => contact_along_all(a, b, u),
    }
}

/// For a move along an axis (`u` exactly ±X or ±Y), the coordinate across
/// the move: 1 (Y) for ±X, 0 (X) for ±Y.
fn across(u: P) -> Option<usize> {
    if u[1] == 0.0 && u[0].abs() == 1.0 {
        Some(1)
    } else if u[0] == 0.0 && u[1].abs() == 1.0 {
        Some(0)
    } else {
        None
    }
}

/// Where a ray from `p` along `u` meets the edge `c`–`d` (distance along the
/// ray), if it does.
fn contact_ray(p: P, u: P, c: P, d: P) -> Option<f64> {
    let e = [d[0] - c[0], d[1] - c[1]];
    let den = u[0] * e[1] - u[1] * e[0];
    if den.abs() < 1e-12 {
        return None;
    }
    let w = [c[0] - p[0], c[1] - p[1]];
    let t = (w[0] * e[1] - w[1] * e[0]) / den;
    let s = (w[0] * u[1] - w[1] * u[0]) / den;
    (t >= -1e-9 && (-1e-9..=1.0 + 1e-9).contains(&s)).then_some(t.max(0.0))
}

/// A ring's edges filed by their extent across an axis move (coordinate `k`),
/// each extent grown by far more than the ray test's own slack on where along
/// the edge it may land, so an edge not filed under a corner's coordinate is
/// one the ray test would miss.
pub struct AcrossIx {
    k: usize,
    span: Vec<[f64; 2]>,
    lo: f64,
    hi: f64,
    cells: Cells,
}

impl AcrossIx {
    /// The ring's edges filed for a move along `u`; None unless `u` is an axis.
    pub fn for_move(r: &[P], u: P) -> Option<AcrossIx> {
        across(u).map(|k| AcrossIx::new(r, k))
    }

    fn new(r: &[P], k: usize) -> AcrossIx {
        let n = r.len();
        let span: Vec<[f64; 2]> = (0..n)
            .map(|j| {
                let (c, d) = (r[j][k], r[(j + 1) % n][k]);
                let (lo, hi) = (c.min(d), c.max(d));
                let pad = 1e-6 * (1.0 + (hi - lo) + lo.abs().max(hi.abs()));
                [lo - pad, hi + pad]
            })
            .collect();
        let lo = span.iter().fold(f64::INFINITY, |m, s| m.min(s[0]));
        let hi = span.iter().fold(f64::NEG_INFINITY, |m, s| m.max(s[1]));
        let cells = Cells::new(&span, n / 2);
        AcrossIx { k, span, lo, hi, cells }
    }

    /// The edges whose grown extent holds the point's coordinate, in ring order.
    fn edges_at(&self, p: P) -> impl Iterator<Item = usize> + '_ {
        let v = p[self.k];
        let cell: &[u32] = if v < self.lo || v > self.hi { &[] } else { self.cells.at(self.cells.cell(v)) };
        cell.iter().map(|&j| j as usize).filter(move |&j| self.span[j][0] <= v && v <= self.span[j][1])
    }
}

/// `contact_along` for a move along an axis (`u` = ±X with `k` = 1, ±Y with
/// `k` = 0). The rays left out are ones that miss, so the same hits come in
/// the same order and the answer is the same to the last bit.
fn contact_along_axis(a: &[P], b: &[P], u: P, k: usize) -> Option<f64> {
    contact_along_filed(a, &AcrossIx::new(a, k), b, &AcrossIx::new(b, k), u)
}

/// `contact_along` with both rings' edges already filed for this move (`ia`
/// for `a`, `ib` for `b`, both made by `AcrossIx::for_move` with this `u`).
pub fn contact_along_filed(a: &[P], ia: &AcrossIx, b: &[P], ib: &AcrossIx, u: P) -> Option<f64> {
    debug_assert!(across(u) == Some(ia.k) && ia.k == ib.k && ia.span.len() == a.len() && ib.span.len() == b.len());
    if ia.hi < ib.lo || ib.hi < ia.lo {
        return None;
    }
    nearest_contact(a, b, u, |p| ib.edges_at(p), |p| ia.edges_at(p))
}

/// `contact_along` trying every corner against every edge (the plain search;
/// small contours and slanted moves use it as it is).
pub(crate) fn contact_along_all(a: &[P], b: &[P], u: P) -> Option<f64> {
    nearest_contact(a, b, u, |_| 0..b.len(), |_| 0..a.len())
}

/// The nearest contact moving `a` along `u` towards `b`: each corner of `a`
/// against the edges of `b` that `eb` gives for it, then each corner of `b`
/// moving back against the edges of `a` that `ea` gives. The first of the
/// smallest wins.
fn nearest_contact<I: Iterator<Item = usize>, J: Iterator<Item = usize>>(a: &[P], b: &[P], u: P, eb: impl Fn(P) -> I, ea: impl Fn(P) -> J) -> Option<f64> {
    let back = [-u[0], -u[1]];
    let ahead = a.iter().flat_map(|&p| eb(p).map(move |j| contact_ray(p, u, b[j], b[(j + 1) % b.len()])));
    let behind = b.iter().flat_map(|&p| ea(p).map(move |j| contact_ray(p, back, a[j], a[(j + 1) % a.len()])));
    ahead.chain(behind).flatten().fold(None, |best: Option<f64>, t| if best.is_none_or(|b| t < b) { Some(t) } else { best })
}

/// `free_slide_with` for one slide on its own.
#[cfg(test)]
pub fn free_slide(parts: &[Part], sheet: &[Placed], i: usize, cand: Placed, u: P, spec: &SheetSpec, limit: f64) -> f64 {
    free_slide_with(&mut ShapeMemo::new(parts), sheet, i, cand, u, spec, limit)
}

/// How far placed part `i` can slide along `u` (an axis direction) and still keep
/// the gap from every other part and the sheet margin, following the real
/// contours. Capped at `limit`. The other parts' outlines and round tests are
/// kept in `memo` (for several slides on the same sheet).
pub fn free_slide_with(memo: &mut ShapeMemo, sheet: &[Placed], i: usize, cand: Placed, u: P, spec: &SheetSpec, limit: f64) -> f64 {
    let parts = memo.parts();
    let gap = spec.gap;
    // The sheet margin (the box is the contour's extent).
    let mut t = limit.min(match (u[0] as i32, u[1] as i32) {
        (-1, _) => cand.x - spec.margin,
        (1, _) => spec.w - spec.margin - (cand.x + cand.w),
        (_, -1) => cand.y - spec.margin,
        _ => spec.h - spec.margin - (cand.y + cand.h),
    });
    if t <= 0.0 {
        return 0.0;
    }
    let me = placed_outline(parts, &cand);
    let me_filed = AcrossIx::for_move(&me, u);
    let horizontal = u[1] == 0.0;
    for (j, o) in sheet.iter().enumerate() {
        if j == i {
            continue;
        }
        // Only parts in the band swept by the move can be hit.
        let in_band = if horizontal { o.y < cand.y + cand.h + gap && cand.y < o.y + o.h + gap } else { o.x < cand.x + cand.w + gap && cand.x < o.x + o.w + gap };
        let ahead = match (u[0] as i32, u[1] as i32) {
            (-1, _) => o.x < cand.x + 1e-9,
            (1, _) => o.x + o.w > cand.x + cand.w - 1e-9,
            (_, -1) => o.y < cand.y + 1e-9,
            _ => o.y + o.h > cand.y + cand.h - 1e-9,
        };
        if !in_band || !ahead {
            continue;
        }
        let c = match &me_filed {
            Some(ia) => {
                let (s, ib) = memo.filed(j, o, u).expect("an axis move");
                contact_along_filed(&me, ia, &s.0, &ib[0], u)
            }
            None => contact_along(&me, &memo.shape(j, o).0, u),
        };
        if let Some(c) = c {
            t = t.min((c - gap).max(0.0));
        }
    }
    // Slanted edges need a little more room than the gap along the move: back
    // off until the real clearance holds.
    let mut ok = |t: f64| {
        let mut c = memo.moving(Placed { x: cand.x + u[0] * t, y: cand.y + u[1] * t, ..cand });
        sheet.iter().enumerate().all(|(j, o)| j == i || !memo.clash(&mut c, j, o, gap - 1e-6))
    };
    if t <= 0.0 || ok(t) {
        return t.max(0.0);
    }
    let (mut lo, mut hi) = (0.0, t);
    for _ in 0..CONTACT_STEPS {
        let mid = (lo + hi) / 2.0;
        if ok(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Bisection steps when backing off a slanted contact.
pub const CONTACT_STEPS: usize = 14;
/// Passes of the left-then-down contour compaction.
pub const COMPACT_PASSES: usize = 3;

/// Slide every part left, then down, until its contour meets another part's
/// contour (or the margin) at the part gap — parts tuck into each other's
/// notches instead of stopping at their boxes. Returns how far parts moved.
pub fn compact_contours(parts: &[Part], sheet: &mut [Placed], spec: &SheetSpec) -> f64 {
    // The parts that haven't moved keep their sheet outlines between slides.
    let mut memo = ShapeMemo::new(parts);
    let mut moved = 0.0;
    for _ in 0..COMPACT_PASSES {
        let mut pass = 0.0;
        for u in [[-1.0, 0.0], [0.0, -1.0]] {
            let mut order: Vec<usize> = (0..sheet.len()).collect();
            order.sort_by(|&a, &b| if u[0] != 0.0 { sheet[a].x.total_cmp(&sheet[b].x) } else { sheet[a].y.total_cmp(&sheet[b].y) });
            for &i in &order {
                let c = sheet[i];
                let t = free_slide_with(&mut memo, sheet, i, c, u, spec, f64::MAX);
                if t > 0.01 {
                    sheet[i].x += u[0] * t;
                    sheet[i].y += u[1] * t;
                    pass += t;
                }
            }
        }
        moved += pass;
        if pass < 0.5 {
            break;
        }
    }
    moved
}

/// The slide and compaction as they were before the sheet outlines were
/// kept for a whole operation: the quicker ones must give the same answers.
#[cfg(test)]
fn free_slide_reference(parts: &[Part], sheet: &[Placed], i: usize, cand: Placed, u: P, spec: &SheetSpec, limit: f64) -> f64 {
    let gap = spec.gap;
    // The sheet margin (the box is the contour's extent).
    let mut t = limit.min(match (u[0] as i32, u[1] as i32) {
        (-1, _) => cand.x - spec.margin,
        (1, _) => spec.w - spec.margin - (cand.x + cand.w),
        (_, -1) => cand.y - spec.margin,
        _ => spec.h - spec.margin - (cand.y + cand.h),
    });
    if t <= 0.0 {
        return 0.0;
    }
    let me = placed_shape_reference(parts, &cand).0;
    let horizontal = u[1] == 0.0;
    for (j, o) in sheet.iter().enumerate() {
        if j == i {
            continue;
        }
        // Only parts in the band swept by the move can be hit.
        let in_band = if horizontal { o.y < cand.y + cand.h + gap && cand.y < o.y + o.h + gap } else { o.x < cand.x + cand.w + gap && cand.x < o.x + o.w + gap };
        let ahead = match (u[0] as i32, u[1] as i32) {
            (-1, _) => o.x < cand.x + 1e-9,
            (1, _) => o.x + o.w > cand.x + cand.w - 1e-9,
            (_, -1) => o.y < cand.y + 1e-9,
            _ => o.y + o.h > cand.y + cand.h - 1e-9,
        };
        if !in_band || !ahead {
            continue;
        }
        if let Some(c) = contact_along_all(&me, &placed_shape_reference(parts, o).0, u) {
            t = t.min((c - gap).max(0.0));
        }
    }
    // Slanted edges need a little more room than the gap along the move: back
    // off until the real clearance holds.
    let ok = |t: f64| {
        let c = Placed { x: cand.x + u[0] * t, y: cand.y + u[1] * t, ..cand };
        sheet.iter().enumerate().all(|(j, o)| j == i || !clash_exact_reference(parts, &c, o, gap - 1e-6))
    };
    if t <= 0.0 || ok(t) {
        return t.max(0.0);
    }
    let (mut lo, mut hi) = (0.0, t);
    for _ in 0..CONTACT_STEPS {
        let mid = (lo + hi) / 2.0;
        if ok(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

#[cfg(test)]
fn compact_contours_reference(parts: &[Part], sheet: &mut [Placed], spec: &SheetSpec) -> f64 {
    let mut moved = 0.0;
    for _ in 0..COMPACT_PASSES {
        let mut pass = 0.0;
        for u in [[-1.0, 0.0], [0.0, -1.0]] {
            let mut order: Vec<usize> = (0..sheet.len()).collect();
            order.sort_by(|&a, &b| if u[0] != 0.0 { sheet[a].x.total_cmp(&sheet[b].x) } else { sheet[a].y.total_cmp(&sheet[b].y) });
            for &i in &order {
                let c = sheet[i];
                let t = free_slide_reference(parts, sheet, i, c, u, spec, f64::MAX);
                if t > 0.01 {
                    sheet[i].x += u[0] * t;
                    sheet[i].y += u[1] * t;
                    pass += t;
                }
            }
        }
        moved += pass;
        if pass < 0.5 {
            break;
        }
    }
    moved
}

#[cfg(test)]
fn part_circle_reference(p: &Part) -> Option<(P, f64)> {
    match p.shape {
        Shape::Disc => {
            let m = p.w.min(p.h);
            Some(([m / 2.0, m / 2.0], m / 2.0))
        }
        Shape::Custom => {
            let o = p.geometry().outline;
            if o.len() < CIRCLE_MIN_POINTS {
                return None;
            }
            let c = centroid(&o);
            let ds: Vec<f64> = o.iter().map(|q| ((q[0] - c[0]).powi(2) + (q[1] - c[1]).powi(2)).sqrt()).collect();
            let r = ds.iter().sum::<f64>() / ds.len() as f64;
            (r > 0.0 && ds.iter().all(|d| (d - r).abs() <= r * CIRCLE_TOL)).then_some((c, r))
        }
        _ => None,
    }
}

#[cfg(test)]
fn placed_shape_reference(parts: &[Part], pl: &Placed) -> (Vec<P>, Vec<Vec<P>>) {
    let g = parts[pl.part].geometry();
    (g.outline.iter().map(|&q| pl.map(q)).collect(), g.holes.iter().map(|h| h.iter().map(|&q| pl.map(q)).collect()).collect())
}

#[cfg(test)]
pub(crate) fn clash_exact_reference(parts: &[Part], a: &Placed, b: &Placed, gap: f64) -> bool {
    if !a.clashes(b, gap) {
        return false;
    }
    let circle = |pl: &Placed| -> Option<(P, f64)> {
        let (c, r) = part_circle_reference(parts.get(pl.part)?)?;
        Some((pl.map(c), r))
    };
    if let (Some((ca, ra)), Some((cb, rb))) = (circle(a), circle(b)) {
        let d = dist(ca, cb);
        if d + ra.min(rb) > ra.max(rb) {
            return d < ra + rb + gap;
        }
    }
    let (sa, sb) = (placed_shape_reference(parts, a), placed_shape_reference(parts, b));
    let inside = |inner: &[P], outer: &(Vec<P>, Vec<Vec<P>>)| -> bool {
        let Some(&p0) = inner.first() else { return false };
        if !point_in_poly(&outer.0, p0) {
            return false;
        }
        match outer.1.iter().find(|h| point_in_poly(h, p0)) {
            Some(h) => !inner.iter().all(|&q| point_in_poly(h, q)) || contours_within_all(inner, h, gap),
            None => true,
        }
    };
    contours_within_all(&sa.0, &sb.0, gap) || inside(&sa.0, &sb) || inside(&sb.0, &sa)
}

/// Where a circle of radius `r` touches two circles (centre, radius) at `gap`:
/// the two crossing points of the circles of radius r1+r+gap and r2+r+gap.
pub fn pocket_points(c1: P, r1: f64, c2: P, r2: f64, r: f64, gap: f64) -> Vec<P> {
    let (a, b) = (r1 + r + gap, r2 + r + gap);
    let d = dist(c1, c2);
    if d < 1e-9 || d > a + b || d < (a - b).abs() {
        return vec![];
    }
    let l = (a * a - b * b + d * d) / (2.0 * d);
    let h = (a * a - l * l).max(0.0).sqrt();
    let (ux, uy) = ((c2[0] - c1[0]) / d, (c2[1] - c1[1]) / d);
    let m = [c1[0] + ux * l, c1[1] + uy * l];
    vec![[m[0] - uy * h, m[1] + ux * h], [m[0] + uy * h, m[1] - ux * h]]
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SheetSpec {
    pub w: f64,
    pub h: f64,
    pub margin: f64,
    pub gap: f64,
    pub material: usize,
    pub thickness: f64,
    /// Automatic nesting level 1–5 (the original's LevelSys.nst configurations).
    pub level: u8,
    /// The machine the sheet is programmed for (cutting, combined or punching).
    pub machine: crate::machine::MachineKind,
    /// The job's kerf compensation choice (Machining → Compensation); unset =
    /// the machine file's (KC1).
    #[serde(default)]
    pub kerf: crate::kerf::KerfChoice,
    /// The job's gas, kept as its number (GS10). None = a job saved before
    /// jobs carried a gas: it is cut with the machine's (GS11).
    #[serde(default, skip_serializing_if = "Option::is_none", with = "crate::gas::number")]
    pub gas: Option<crate::gas::Gas>,
    /// Which sheets Nest all nests on (ST18): any size in stock, or only this
    /// sheet size once one was picked for the job.
    #[serde(default)]
    pub pick: SheetPick,
    /// The job's own list of sheets to nest on (JS1): sizes and stock
    /// sheets, remnants or drops the programmer added, in the order Nest all
    /// takes them, before the stock and the job's sheet size (JS3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sheet_list: Vec<ListSheet>,
}

/// One line of a job's sheet list (JS1): a size of its own, or a stock sheet,
/// remnant or drop by its reference, and how many of it Nest all may use.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ListSheet {
    /// Length (X) and width (Y), mm. For a stock item, its size when added
    /// (the stock's own is read again when nesting, JS4).
    pub w: f64,
    pub h: f64,
    /// The stock item, when the line is one; empty for a size of its own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stock_ref: String,
    /// The stock item is a remnant or drop (for showing it).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remnant: bool,
    /// How many sheets of it; None = as many as needed (JS2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qty: Option<u32>,
    /// A remnant's real shape when added, for drawing the line (nesting
    /// reads the stock's own, JS4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<crate::stock::Outline>,
}

impl ListSheet {
    /// A size of its own.
    pub fn size(w: f64, h: f64, qty: Option<u32>) -> Self {
        ListSheet { w, h, stock_ref: String::new(), remnant: false, qty, outline: None }
    }
    /// A stock sheet, remnant or drop.
    pub fn stock(it: &crate::stock::Item, qty: Option<u32>) -> Self {
        ListSheet { w: it.length, h: it.width, stock_ref: it.reference.clone(), remnant: it.kind.is_remnant(), qty, outline: it.outline.clone() }
    }
    /// The same sheet: the same stock item, or two sizes of their own within
    /// `SIZE_TOL` (adding it again adds to its quantity, JS1).
    pub fn same(&self, o: &ListSheet) -> bool {
        if self.stock_ref.is_empty() != o.stock_ref.is_empty() {
            return false;
        }
        if !self.stock_ref.is_empty() {
            return self.stock_ref == o.stock_ref;
        }
        (self.w - o.w).abs() < SIZE_TOL && (self.h - o.h).abs() < SIZE_TOL
    }
}

/// Which sheets Nest all nests on for a job (ST18).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SheetPick {
    /// Whatever the stock holds for the material and thickness, in the stock's
    /// order, then the job's sheet size (as the Do All options say). A new job.
    #[default]
    Stock,
    /// Only the job's sheet size: the stock's sheets of that size first, then
    /// more of it. Set by picking or typing a size, or by putting a whole stock
    /// sheet on a sheet.
    Size,
}

/// Two sheet sizes are the same within this (mm), as the size list groups them.
pub const SIZE_TOL: f64 = 0.05;

impl SheetSpec {
    pub fn fits(&self, p: &Placed) -> bool {
        let e = 1e-6;
        p.x >= self.margin - e && p.y >= self.margin - e && p.x + p.w <= self.w - self.margin + e && p.y + p.h <= self.h - self.margin + e
    }
    pub fn nest_level(&self) -> &'static NestLevel {
        &LEVELS[(self.level.clamp(1, 5) - 1) as usize]
    }
    /// Pick a sheet size for the job (ST18): Nest all nests only on it.
    pub fn pick_size(&mut self, w: f64, h: f64) {
        self.w = w;
        self.h = h;
        self.pick = SheetPick::Size;
    }
    /// A sheet put on a nesting by hand (ST18): a whole stock sheet becomes
    /// the job's sheet; a remnant or a size of its own is a one-off. True when
    /// it picked.
    pub fn pick_format(&mut self, f: &SheetFormat) -> bool {
        if f.stock_ref.is_empty() || f.remnant {
            return false;
        }
        self.pick_size(f.w, f.h);
        true
    }
    /// Is this the job's sheet size (within `SIZE_TOL`)?
    pub fn is_size(&self, w: f64, h: f64) -> bool {
        (self.w - w).abs() < SIZE_TOL && (self.h - h).abs() < SIZE_TOL
    }
}

/// One sheet's own size and shape. A plain sheet is a rectangle; a remnant
/// can have an irregular outline (stock.rs). `stock_ref` names the stock item
/// the sheet was taken from (empty = not from stock).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SheetFormat {
    pub w: f64,
    pub h: f64,
    #[serde(default)]
    pub outline: Option<crate::stock::Outline>,
    #[serde(default)]
    pub stock_ref: String,
    #[serde(default)]
    pub remnant: bool,
    /// Remnants already put in stock from this sheet (generated once, RE1).
    #[serde(default)]
    pub made: Vec<String>,
    /// Fingerprint of the remnant lines they were made from.
    #[serde(default)]
    pub made_from: u64,
    /// How many times this sheet's layout is cut (SR1): one nesting run as
    /// several identical sheets. 0 and 1 both mean once; read it with `runs`.
    #[serde(default, skip_serializing_if = "once")]
    pub cycles: u32,
    /// How many of each remnant in `made` were stored (its cycles then, SS16);
    /// 0 and 1 both mean one.
    #[serde(default, skip_serializing_if = "once")]
    pub made_each: u32,
    /// A sheet the programmer added (Add sheets, Add nesting, a stock sheet
    /// put on a job with nothing nested, agents' `sheet-add`) rather than
    /// one Nest all made: it stays while empty, and Nest all fills it first
    /// and keeps it as it is once it has parts (JS7, JS8).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own: bool,
    /// Marks made on this sheet that belong to no part, in sheet coordinates:
    /// the texts an opened program marked on it, kept as its strokes (BL87).
    /// Marked before the cut-off lines, like the remnant marks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Vec<P>>,
    /// Where the part sits (its `Placed` x, y) that the program this sheet
    /// was opened from called its cut-off subprogram right after, when it
    /// didn't call it last (BL91). None: the cut-offs are cut last (BL86).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_off_after: Option<P>,
    /// Parts the program this sheet was opened from made with one
    /// subprogram call (BL92): written back as one while they all stay put.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<ProgramBlock>,
}

/// Parts one subprogram call made (BL92): that call's ORIG point, where what
/// it cut starts (its lowest-left point, as BL77 measures it), and where the
/// parts sit (their `Placed` x, y), in the order it cut them.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProgramBlock {
    pub orig: P,
    #[serde(default)]
    pub low: P,
    pub parts: Vec<P>,
}

/// How the program a sheet was opened from laid it out, as far as it still
/// holds: the part its cut-off is called right after (BL91), and the parts
/// called as one subprogram, with that call's ORIG point and where what it
/// cut starts (BL92); indices in the sheet's parts.
#[derive(Clone, Debug, Default)]
pub struct ProgramLayout {
    pub cut_after: Option<usize>,
    pub blocks: Vec<(P, P, Vec<usize>)>,
}

fn once(c: &u32) -> bool {
    *c <= 1
}

impl SheetFormat {
    pub fn rect(w: f64, h: f64) -> Self {
        SheetFormat { w, h, ..Default::default() }
    }
    /// The part in `sheet` the cut-off subprogram is called right after
    /// (BL91): the one still where the opened program had it. None when the
    /// cut-offs go last, or that part was moved or taken off.
    pub fn cut_off_after_in(&self, sheet: &[Placed]) -> Option<usize> {
        let at = self.cut_off_after?;
        sheet.iter().position(|p| (p.x - at[0]).abs() < 1e-6 && (p.y - at[1]).abs() < 1e-6)
    }
    /// What `sheet` still keeps of the opened program's layout: a block
    /// whose parts aren't all where it had them is written part by part.
    pub fn layout_in(&self, sheet: &[Placed]) -> ProgramLayout {
        let at = |q: P| sheet.iter().position(|p| (p.x - q[0]).abs() < 1e-6 && (p.y - q[1]).abs() < 1e-6);
        let blocks = self
            .blocks
            .iter()
            .filter_map(|b| b.parts.iter().map(|&q| at(q)).collect::<Option<Vec<usize>>>().filter(|v| v.len() >= 2).map(|v| (b.orig, b.low, v)))
            .collect();
        ProgramLayout { cut_after: self.cut_off_after_in(sheet), blocks }
    }
    /// The sheet's real area in mm² (its outline's, else W × H).
    pub fn area_mm2(&self) -> f64 {
        match &self.outline {
            Some(o) if o.outer.len() >= 3 => o.area_mm2(),
            _ => self.w * self.h,
        }
    }
    /// A stock item as a sheet format.
    pub fn from_stock(it: &crate::stock::Item) -> Self {
        SheetFormat { w: it.length, h: it.width, outline: it.outline.clone(), stock_ref: it.reference.clone(), remnant: it.kind.is_remnant(), ..Default::default() }
    }
    /// How many times the sheet is cut (SR1), at least once.
    pub fn runs(&self) -> usize {
        self.cycles.max(1) as usize
    }
}

/// How many times sheet `k` is cut (SR1); once when it has no format.
pub fn runs_at(formats: &[SheetFormat], k: usize) -> usize {
    formats.get(k).map_or(1, SheetFormat::runs)
}

/// How many of a part the sheets hold, each sheet counted as often as it is
/// cut (SR1).
pub fn placed_on(sheets: &[Vec<Placed>], formats: &[SheetFormat], part: usize) -> usize {
    sheets.iter().enumerate().map(|(k, s)| s.iter().filter(|p| p.part == part).count() * runs_at(formats, k)).sum()
}

/// Every part placed, each sheet counted as often as it is cut (SR1).
pub fn pieces_on(sheets: &[Vec<Placed>], formats: &[SheetFormat]) -> usize {
    sheets.iter().enumerate().map(|(k, s)| s.len() * runs_at(formats, k)).sum()
}

/// The physical sheets the layouts are cut on (SR1).
pub fn sheets_cut(formats: &[SheetFormat], n_sheets: usize) -> usize {
    (0..n_sheets).map(|k| runs_at(formats, k)).sum()
}

/// How many more times a sheet's layout can be cut from the parts still to
/// nest (SR3): for each part on it, what is left of the part's quantity ÷
/// how many the sheet holds, the smallest of those; 0 for an empty sheet.
/// `left` is what is left once every sheet, this one at its cycles, is counted.
pub fn more_runs(sheet: &[Placed], left: &[u32]) -> usize {
    let mut on: std::collections::BTreeMap<usize, usize> = Default::default();
    for p in sheet {
        *on.entry(p.part).or_default() += 1;
    }
    on.iter().map(|(&part, &n)| left.get(part).copied().unwrap_or(0) as usize / n).min().unwrap_or(0)
}

impl NestResult {
    /// Sheet `i`'s format; the job's sheet size when it has none recorded.
    pub fn format(&self, i: usize, spec: &SheetSpec) -> SheetFormat {
        self.formats.get(i).cloned().unwrap_or_else(|| SheetFormat::rect(spec.w, spec.h))
    }
    /// One format per sheet: missing ones (jobs saved before sheets had their
    /// own formats) are the job's sheet size, extra ones are dropped.
    pub fn normalise(&mut self, spec: &SheetSpec) {
        self.formats.resize(self.sheets.len(), SheetFormat::rect(spec.w, spec.h));
    }
    /// Add an empty sheet of this format.
    pub fn push_sheet(&mut self, f: SheetFormat) {
        self.sheets.push(vec![]);
        self.formats.push(f);
    }
}

impl SheetSpec {
    /// The job's settings with the size of one sheet's format.
    pub fn for_format(&self, f: &SheetFormat) -> SheetSpec {
        SheetSpec { w: f.w, h: f.h, ..self.clone() }
    }
}

/// A format nesting may use and how many of it (None = no limit).
#[derive(Clone, Debug, PartialEq)]
pub struct FormatSlot {
    pub format: SheetFormat,
    pub qty: Option<usize>,
    /// A line of the job's sheet list with as many as needed (JS3), even
    /// when `qty` holds what the stock has of it: it makes at most
    /// `MAX_SHEETS` nestings with the other such lines.
    pub open: bool,
}

impl FormatSlot {
    /// Without a number, or a line with as many as needed (JS3).
    fn as_needed(&self) -> bool {
        self.open || self.qty.is_none()
    }
}

#[derive(Clone, Default, Debug)]
pub struct NestResult {
    pub sheets: Vec<Vec<Placed>>,
    /// Each sheet's format, in step with `sheets`.
    pub formats: Vec<SheetFormat>,
    /// Name of the method that won (for the status line).
    pub method: String,
    /// How many methods were tried.
    pub tried: usize,
}

// ---------------------------------------------------------------------------
// Nesting levels: the original's automatic nesting configurations, read from
// LevelSys.nst (lines A001-A022; MECHANICS.md "N1. The five automatic levels").
// ---------------------------------------------------------------------------

/// Main nesting direction (A002: 1 vertical, 2 horizontal, 3 both).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NestDir {
    /// Fill columns from the left: the remnant stays on the right.
    Vertical,
    /// Fill rows from the bottom: the remnant stays at the top.
    Horizontal,
    Both,
}

#[derive(Clone, Copy, Debug)]
pub struct NestLevel {
    pub name: &'static str,
    /// A001 number of nesting methods tried; the best result is kept.
    pub methods: usize,
    /// A002 main direction.
    pub dir: NestDir,
    /// A003 strip width (mm). Used only when A020 (`own_band`) is 1; it is 0 in
    /// every system level, so the machine's CT1 B057 applies.
    pub band: f64,
    /// A020: take the strip width from A003 instead of the machine (0 everywhere).
    pub own_band: bool,
    /// A004 regular nesting (tidy arrays of identical parts), A005 tests.
    pub regular: bool,
    pub regular_tests: usize,
    /// A006-A009 modules: part pairs, semi-complex (mirrored pairs),
    /// complex, staggered ("tresbolillo") rows.
    pub modules: bool,
    pub semi_complex: bool,
    pub complex: bool,
    pub staggered: bool,
    /// A011 minimum efficiency for a module to be used.
    pub min_module_eff: f64,
    /// A014 step of the free ("special") rotations, degrees.
    pub rot_step: f64,
    /// A015 level for regular nesting.
    pub regular_level: u8,
    /// A016 rotate parts to fill holes (parts nested inside other parts' holes).
    pub fill_holes: bool,
    /// A017 test each part from different corners.
    pub corners: bool,
    /// A018 special rotations 0 no / 1 yes / 2 automatic.
    pub special_rot: u8,
}

pub const LEVELS: [NestLevel; 5] = [
    NestLevel { name: "1 · Fast", methods: 4, dir: NestDir::Vertical, band: 3.0, own_band: false, regular: false, regular_tests: 99, modules: false, semi_complex: false, complex: false, staggered: false, min_module_eff: 0.8, rot_step: 30.0, regular_level: 0, fill_holes: false, corners: false, special_rot: 2 },
    NestLevel { name: "2 · Regular", methods: 7, dir: NestDir::Vertical, band: 3.0, own_band: false, regular: true, regular_tests: 99, modules: false, semi_complex: false, complex: false, staggered: false, min_module_eff: 0.8, rot_step: 30.0, regular_level: 1, fill_holes: false, corners: false, special_rot: 2 },
    NestLevel { name: "3 · Modules", methods: 11, dir: NestDir::Vertical, band: 3.0, own_band: false, regular: true, regular_tests: 99, modules: true, semi_complex: true, complex: true, staggered: true, min_module_eff: 0.8, rot_step: 30.0, regular_level: 2, fill_holes: false, corners: false, special_rot: 2 },
    NestLevel { name: "4 · Both directions", methods: 16, dir: NestDir::Both, band: 3.0, own_band: false, regular: true, regular_tests: 99, modules: true, semi_complex: true, complex: true, staggered: true, min_module_eff: 0.8, rot_step: 30.0, regular_level: 2, fill_holes: false, corners: false, special_rot: 2 },
    NestLevel { name: "5 · Maximum", methods: 18, dir: NestDir::Both, band: 3.0, own_band: false, regular: true, regular_tests: 99, modules: true, semi_complex: true, complex: true, staggered: true, min_module_eff: 0.8, rot_step: 30.0, regular_level: 3, fill_holes: true, corners: true, special_rot: 2 },
];

/// Is turn `k` (x 90°) allowed for the part, plain or mirrored? 90°/270° also
/// need the part's "may turn 90°" switch, and a part kept to the grain never
/// takes them (GR1). A beveled part is never mirrored: its bevels would end
/// up on the other face (BEV12).
pub fn turn_allowed(p: &Part, k: u8, mirror: bool) -> bool {
    if mirror && !p.bevels.is_empty() {
        return false;
    }
    let k = (k % 4) as usize;
    let set = if mirror { p.rots.mirrored } else { p.rots.plain };
    set[k] && (k % 2 == 0 || p.may_turn_90())
}

/// The original's angle normalisation (rule R2): into [0, 360).
pub fn norm_angle(a: f64) -> f64 {
    let mut a = a;
    if a >= 360.0 {
        a -= 360.0;
    }
    if a < 0.0 {
        a += 360.0;
    }
    a
}

/// One part inside an item, relative to the item's corner.
#[derive(Clone, Copy, Debug)]
struct Member {
    part: usize,
    dx: f64,
    dy: f64,
    w: f64,
    h: f64,
    turns: u8,
    mirror: bool,
}

/// What the nester places: one part, or a module of parts (pair, array,
/// staggered rows) that moves as one rectangle.
#[derive(Clone, Debug)]
struct Item {
    w: f64,
    h: f64,
    members: Vec<Member>,
}

impl Item {
    /// The item turned 90° counter-clockwise, if every member may turn.
    fn turned(&self, parts: &[Part]) -> Option<Item> {
        let mut m = Vec::with_capacity(self.members.len());
        for a in &self.members {
            let t = (a.turns + 1) % 4;
            if !turn_allowed(&parts[a.part], t, a.mirror) {
                return None;
            }
            m.push(Member { part: a.part, dx: self.h - (a.dy + a.h), dy: a.dx, w: a.h, h: a.w, turns: t, mirror: a.mirror });
        }
        Some(Item { w: self.h, h: self.w, members: m })
    }
}

/// A single part as an item, in the first allowed orientation.
fn single(parts: &[Part], i: usize) -> Option<Item> {
    let (w, h) = parts[i].bbox();
    for mirror in [false, true] {
        for k in [0u8, 2, 1, 3] {
            if turn_allowed(&parts[i], k, mirror) {
                let (fw, fh) = if k % 2 == 1 { (h, w) } else { (w, h) };
                return Some(Item { w: fw, h: fh, members: vec![Member { part: i, dx: 0.0, dy: 0.0, w: fw, h: fh, turns: k, mirror }] });
            }
        }
    }
    None
}

pub(crate) fn seg_dist(p: P, a: P, b: P) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if l2 > 0.0 { (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
    ((p[0] - a[0] - ab[0] * t).powi(2) + (p[1] - a[1] - ab[1] * t).powi(2)).sqrt()
}

pub(crate) fn segs_cross(a: P, b: P, c: P, d: P) -> bool {
    let o = |p: P, q: P, r: P| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    let (d1, d2, d3, d4) = (o(a, b, c), o(a, b, d), o(c, d, a), o(c, d, b));
    (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
}

pub fn point_in_poly(poly: &[P], p: P) -> bool {
    let mut inside = false;
    let n = poly.len();
    if n == 0 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Do two outlines come closer than `gap` (or overlap)?
fn too_close(a: &[P], b: &[P], gap: f64) -> bool {
    let (na, nb) = (a.len(), b.len());
    if na.saturating_mul(nb) <= 64 {
        return too_close_all(a, b, gap);
    }
    // The same tests on the same numbers, left out only where they cannot
    // come out true. Crossing: two edges can only test as crossing when
    // neither edge's line has the other outline's whole box on one side by
    // more than the rounding of the side test (then all four corners, and so
    // both ends of every edge in that box, test on the same side). Distance:
    // only edges whose boxes are within the gap (plus a margin far above
    // rounding) can test closer than the gap.
    let g = gap + 1e-6;
    let (ba, bb) = (bbox_of(a), bbox_of(b));
    let one_side = |p: P, q: P, o: [f64; 4]| -> bool {
        let (ex, ey) = (q[0] - p[0], q[1] - p[1]);
        let l = (o[0] - p[0]).abs().max((o[2] - p[0]).abs()).max((o[1] - p[1]).abs()).max((o[3] - p[1]).abs());
        let tol = 1e-9 * (ex.abs() + ey.abs()) * l;
        let d = [ex * (o[1] - p[1]) - ey * (o[0] - p[0]), ex * (o[1] - p[1]) - ey * (o[2] - p[0]), ex * (o[3] - p[1]) - ey * (o[2] - p[0]), ex * (o[3] - p[1]) - ey * (o[0] - p[0])];
        d.iter().all(|&v| v > tol) || d.iter().all(|&v| v < -tol)
    };
    let near = |p: P, q: P, o: [f64; 4]| !(p[0].max(q[0]) < o[0] - g || p[0].min(q[0]) > o[2] + g || p[1].max(q[1]) < o[1] - g || p[1].min(q[1]) > o[3] + g);
    let cross_b: Vec<usize> = (0..nb).filter(|&j| !one_side(b[j], b[(j + 1) % nb], ba)).collect();
    let near_b: Vec<usize> = (0..nb).filter(|&j| near(b[j], b[(j + 1) % nb], ba)).collect();
    for i in 0..na {
        let (p, q) = (a[i], a[(i + 1) % na]);
        if !cross_b.is_empty() && !one_side(p, q, bb) {
            for &j in &cross_b {
                if segs_cross(p, q, b[j], b[(j + 1) % nb]) {
                    return true;
                }
            }
        }
        if !near_b.is_empty() && near(p, q, bb) {
            for &j in &near_b {
                let (r, s) = (b[j], b[(j + 1) % nb]);
                let far = p[0].max(q[0]) < r[0].min(s[0]) - g || p[0].min(q[0]) > r[0].max(s[0]) + g || p[1].max(q[1]) < r[1].min(s[1]) - g || p[1].min(q[1]) > r[1].max(s[1]) + g;
                if !far && (seg_dist(p, r, s) < gap || seg_dist(r, p, q) < gap) {
                    return true;
                }
            }
        }
    }
    point_in_poly(a, b[0]) || point_in_poly(b, a[0])
}

/// `too_close` testing every pair of edges (the plain search; small outlines
/// use it as it is).
fn too_close_all(a: &[P], b: &[P], gap: f64) -> bool {
    let (na, nb) = (a.len(), b.len());
    for i in 0..na {
        let (p, q) = (a[i], a[(i + 1) % na]);
        for j in 0..nb {
            let (r, s) = (b[j], b[(j + 1) % nb]);
            if segs_cross(p, q, r, s) || seg_dist(p, r, s) < gap || seg_dist(r, p, q) < gap {
                return true;
            }
        }
    }
    point_in_poly(a, b[0]) || point_in_poly(b, a[0])
}

/// A pair module: the part and a copy turned 180° (or mirrored), slid as close
/// as the gap allows. Kept only if it reaches the level's minimum efficiency.
fn pair_module(parts: &[Part], i: usize, gap: f64, mirrored: bool, min_eff: f64) -> Option<Item> {
    let p = &parts[i];
    if !turn_allowed(p, 0, false) || !turn_allowed(p, 2, mirrored) {
        return None;
    }
    let (w, h) = p.bbox();
    let net = p.net_area();
    let single_eff = net / (w * h).max(1e-9);
    let outline = p.geometry().outline;
    if outline.len() < 3 {
        return None;
    }
    let a_pl = Placed { part: i, x: 0.0, y: 0.0, w, h, turns: 0, mirror: false, spin: Default::default() };
    let a: Vec<P> = outline.iter().map(|&q| a_pl.map(q)).collect();
    let mut best: Option<(f64, f64, f64)> = None; // (efficiency, dx, dy)
    let step = (w.max(h) / 160.0).max(0.5);
    for k in -8i32..=8 {
        let dy = k as f64 * h / 8.0;
        // Slide the copy in from the right until it would come too close.
        let mut dx = w + gap;
        let mut last_ok = None;
        while dx >= -w {
            let b_pl = Placed { part: i, x: dx, y: dy, w, h, turns: 2, mirror: mirrored, spin: Default::default() };
            let b: Vec<P> = outline.iter().map(|&q| b_pl.map(q)).collect();
            if too_close(&a, &b, gap) {
                break;
            }
            last_ok = Some(dx);
            dx -= step;
        }
        if let Some(dx) = last_ok {
            let (x0, x1) = (dx.min(0.0), (dx + w).max(w));
            let (y0, y1) = (dy.min(0.0), (dy + h).max(h));
            let eff = 2.0 * net / ((x1 - x0) * (y1 - y0));
            if best.is_none_or(|b| eff > b.0 + 1e-9) {
                best = Some((eff, dx, dy));
            }
        }
    }
    let (eff, dx, dy) = best?;
    if eff < min_eff || eff <= single_eff + 0.02 {
        return None;
    }
    let (ox, oy) = (dx.min(0.0), dy.min(0.0));
    let (x1, y1) = ((dx + w).max(w), (dy + h).max(h));
    Some(Item {
        w: x1 - ox,
        h: y1 - oy,
        members: vec![
            Member { part: i, dx: -ox, dy: -oy, w, h, turns: 0, mirror: false },
            Member { part: i, dx: dx - ox, dy: dy - oy, w, h, turns: 2, mirror: mirrored },
        ],
    })
}

/// Is the part a disc (round outline)?
fn is_round(p: &Part) -> bool {
    if p.shape == Shape::Disc {
        return true;
    }
    let o = p.geometry().outline;
    if o.len() < 12 {
        return false;
    }
    let c = centroid(&o);
    let rs: Vec<f64> = o.iter().map(|q| ((q[0] - c[0]).powi(2) + (q[1] - c[1]).powi(2)).sqrt()).collect();
    let r = rs.iter().sum::<f64>() / rs.len() as f64;
    rs.iter().all(|x| (x - r).abs() <= r * 0.01)
}

/// Staggered ("tresbolillo") rows of discs: every other row shifted half a
/// pitch and the rows closer together (pitch x √3/2).
fn staggered_module(parts: &[Part], i: usize, count: usize, gap: f64, uw: f64, uh: f64) -> Option<Item> {
    let (d, _) = parts[i].bbox();
    let pitch = d + gap;
    let row = pitch * 3f64.sqrt() / 2.0;
    let per_row = ((uw + gap - pitch / 2.0) / pitch).floor().max(1.0) as usize;
    let max_rows = (((uh - d) / row).floor() + 1.0).max(1.0) as usize;
    let n = count.min(per_row * max_rows);
    if n < 3 || per_row < 2 {
        return None;
    }
    if n.div_ceil(per_row) < 2 {
        return None;
    }
    let mut members = Vec::with_capacity(n);
    for k in 0..n {
        let (r, c) = (k / per_row, k % per_row);
        let shift = if r % 2 == 1 { pitch / 2.0 } else { 0.0 };
        members.push(Member { part: i, dx: c as f64 * pitch + shift, dy: r as f64 * row, w: d, h: d, turns: 0, mirror: false });
    }
    let w = members.iter().map(|m| m.dx + m.w).fold(0.0, f64::max);
    let h = members.iter().map(|m| m.dy + m.h).fold(0.0, f64::max);
    // Only worth it if it beats the square grid for the same discs.
    let rows_sq = n.div_ceil(per_row.min(n));
    let square = (per_row.min(n) as f64 * pitch - gap) * (rows_sq as f64 * pitch - gap);
    (w * h < square - 1e-6).then_some(Item { w, h, members })
}

/// A regular array of one part (cols x rows), trying at most `tests` shapes.
fn regular_block(parts: &[Part], i: usize, count: usize, gap: f64, uw: f64, uh: f64, tests: usize) -> Option<Item> {
    let base = single(parts, i)?;
    let turned = base.turned(parts);
    let mut best: Option<(usize, f64, Item)> = None;
    let mut tried = 0;
    for it in std::iter::once(base.clone()).chain(turned) {
        let max_c = ((uw + gap) / (it.w + gap)).floor().max(1.0) as usize;
        let max_r = ((uh + gap) / (it.h + gap)).floor().max(1.0) as usize;
        for c in 1..=max_c {
            for r in 1..=max_r {
                let n = c * r;
                if n > count || n < 2 {
                    continue;
                }
                if tried >= tests {
                    break;
                }
                tried += 1;
                let w = c as f64 * (it.w + gap) - gap;
                let h = r as f64 * (it.h + gap) - gap;
                // Most parts, then the squarest block.
                let waste = (w - h).abs();
                if best.as_ref().is_none_or(|b| n > b.0 || (n == b.0 && waste < b.1)) {
                    let m0 = it.members[0];
                    let members = (0..n).map(|k| Member { dx: (k % c) as f64 * (it.w + gap), dy: (k / c) as f64 * (it.h + gap), ..m0 }).collect();
                    best = Some((n, waste, Item { w, h, members }));
                }
            }
        }
    }
    best.map(|b| b.2)
}

// ---------------------------------------------------------------------------
// The automatic nesting engine: true-shape strips (bands.rs), the way Lantek
// nests (MECHANICS.md "True-shape strip nesting").
// ---------------------------------------------------------------------------

/// Strip width (mm) when the machine's CT1 has no B057 and the level doesn't set
/// its own. Rebuild's choice: real CT1s use wider strips (about 14 mm); 5 mm gives
/// finer X positions for small parts and is still fast.
pub const BAND_DEFAULT: f64 = 5.0;
/// Added to half the gap when outlines are grown (mm): covers the 0.1 mm rounding
/// of the strips (rebuild's guard, not in the original).
pub const BAND_GUARD: f64 = 0.05;
/// Size tier: the items whose size is within these shares of the largest one left
/// are candidates together (0.9 and 1.1 in the original).
pub const TIER_LO: f64 = 0.9;
pub const TIER_HI: f64 = 1.1;
/// Two candidates whose costs differ by less than this share of the strip width
/// are a tie (0.2 in the original) …
pub const COST_TIE: f64 = 0.2;
/// … and two spots along X in the full-scan methods, this many strip widths.
pub const SPOT_TIE: f64 = 2.0;
/// Methods that try every strip instead of taking the first fit.
pub const FULL_SCAN: std::ops::RangeInclusive<u8> = 8..=11;
pub const MAX_SHEETS: usize = 60;
/// Blocks of at least this many parts have their turns' profiles worked out
/// side by side (smaller ones are quicker on one thread).
const BLOCK_SIDE_BY_SIDE: usize = 3;

/// The strip width (mm) the nester uses: the level's A003 only when its A020 is 1
/// (never, in the system levels), else the machine's B057, else `BAND_DEFAULT`.
pub fn band_width(level: &NestLevel) -> f64 {
    if level.own_band {
        return level.band;
    }
    let b = crate::ct1::active().band_width;
    if b > 0.0 { b } else { BAND_DEFAULT }
}

/// One nesting method: a cost rule (the original's method index), a direction
/// (horizontal = the whole problem turned 90°, X and Y swapped and swapped
/// back afterwards) and whether modules and
/// regular arrays are offered as items (rebuild's variety, see MECHANICS).
#[derive(Clone, Copy, Debug)]
struct Method {
    code: u8,
    dir: NestDir,
    modules: bool,
    regular: bool,
}

impl Method {
    fn name(&self) -> String {
        let d = if self.dir == NestDir::Horizontal { "horizontal" } else { "vertical" };
        let mut n = format!("{d}, {}", cost_label(self.code));
        if self.modules {
            n += ", modules";
        }
        if self.regular {
            n += ", regular";
        }
        n
    }
}

fn cost_label(code: u8) -> String {
    let base = match code {
        1 | 19 | 24 => "leftmost then lowest centre",
        2 | 20 | 25 => "lowest shape centre",
        3 => "left and low shape centre",
        4 => "longest along X",
        5 => "tallest",
        6 | 8 | 12 | 21 | 26 => "lowest centre",
        7 | 9 | 13 | 22 | 27 => "lowest-left centre",
        10 | 14 | 17 => "lowest position",
        11 | 15 | 18 => "lowest-left position",
        16 => "leftmost position",
        _ => "leftmost centre",
    };
    let scan = if FULL_SCAN.contains(&code) { ", every strip" } else if (12..=15).contains(&code) { ", first strip" } else { "" };
    format!("method {} ({base}{scan})", code + 1)
}

/// The methods a level tries: A001 of them. Method k uses cost rule k ÷ (number of
/// directions) — the original passes its loop counter on as the cost case (4.6,
/// inferred) — in each direction of the level; at the module levels the rules take
/// turns with and without modules and regular arrays.
fn methods_for(level: &NestLevel) -> Vec<Method> {
    let dirs: &[NestDir] = match level.dir {
        NestDir::Both => &[NestDir::Vertical, NestDir::Horizontal],
        NestDir::Horizontal => &[NestDir::Horizontal],
        NestDir::Vertical => &[NestDir::Vertical],
    };
    let any_modules = level.modules || level.semi_complex || level.staggered;
    let mut groups: Vec<(bool, bool)> = vec![(false, false)];
    if any_modules && level.regular {
        groups.push((true, true));
    }
    if any_modules {
        groups.push((true, false));
    }
    if level.regular {
        groups.push((false, true));
    }
    (0..level.methods)
        .map(|k| {
            let code = k / dirs.len();
            let (modules, regular) = groups[code % groups.len()];
            Method { code: code as u8, dir: dirs[k % dirs.len()], modules, regular }
        })
        .collect()
}

/// Cost of a spot for cost rule `code` (the original's cost rules); lower is
/// better, with an optional second key for ties. `x`/`y`: where the profile starts,
/// from the usable area's corner; `cg`/`size`: the profile's local centre of
/// gravity and size; `l`/`w`: the sheet's length (X) and width (Y), all mm. The
/// original's constant `+L`/`+W` is left out (it doesn't change the order).
fn spot_cost(code: u8, x: f64, y: f64, cg: (f64, f64), size: (f64, f64), l: f64, w: f64) -> (f64, Option<f64>) {
    let (cx, cy) = (x + cg.0, y + cg.1);
    let (c, k2) = match code {
        1 | 19 | 24 => (cx, Some(cy)),
        2 | 20 | 25 => (cg.1, Some(cg.0)),
        3 => ((cx + cg.1) / 2.0, None),
        4 => (w - size.0, None),
        5 => (w - size.1, None),
        6 | 8 | 12 | 21 | 26 => (cy, None),
        7 | 9 | 13 | 22 | 27 => ((cx + cy) / 2.0, None),
        10 | 14 | 17 => (y + cy / w, None),
        11 | 15 | 18 => ((y + x) / 2.0 + ((cx + cy) / 2.0) / l, None),
        16 => (x + cx / l, None),
        _ => (cx, None),
    };
    if (12..=15).contains(&code) { (c / l + x, k2) } else { (c, k2) }
}

type Orients = std::sync::Arc<Vec<(Item, std::sync::Arc<crate::bands::Profile>)>>;

/// One orientation of a kind of item, with its strip profile and where its next
/// search starts (as in the original: the sheet only fills up, so strips that
/// failed before fail again).
struct Orient {
    item: Item,
    prof: std::sync::Arc<crate::bands::Profile>,
    mirror: bool,
    from_x: i32,
    memo: crate::bands::Memo,
    #[cfg(test)]
    memo_plain: crate::bands::MemoReference,
}

/// A kind of item still to nest: how many are left and its order value (B594 = 1:
/// the outline's area, holes not taken off).
struct Kind {
    orients: Vec<Orient>,
    qty: usize,
    value: f64,
    done: bool,
}

/// One sheet filled by one method.
struct Fill {
    placed: Vec<Placed>,
    /// Every part left fits on this sheet.
    complete: bool,
    /// Placed part area (mm²), used length along the nesting direction (mm) and
    /// placed area ÷ used area.
    area: f64,
    used: f64,
    eff: f64,
}

impl Fill {
    /// The better sheet. The original first compares the placed count of each
    /// priority set, then the usage: efficiency (by more than 1e-6), then
    /// the used length (by more than 0.1 mm). The rebuild has no priority sets, and
    /// a plain "more parts" first made the higher levels worse on a 306-part test
    /// job (67.6 % against 71.0 %). So (rebuild's choice): a sheet that takes every
    /// part left wins; of two such sheets the higher efficiency, then the shorter
    /// used length; otherwise the sheet carrying more part area, then more parts.
    fn better_than(&self, o: &Fill) -> bool {
        if self.complete != o.complete {
            return self.complete;
        }
        if !self.complete {
            if (self.area - o.area).abs() > 1e-6 {
                return self.area > o.area;
            }
            return self.placed.len() > o.placed.len();
        }
        if (self.eff - o.eff).abs() > 1e-6 {
            return self.eff > o.eff;
        }
        self.used < o.used - 0.1
    }
}

struct Engine<'a> {
    parts: &'a [Part],
    /// The job's settings at the size of the sheet being filled (`set_format`).
    spec: SheetSpec,
    /// A remnant's usable shape (its outline moved in by the margin), sheet
    /// coordinates; None on a plain rectangular sheet.
    region: Option<Vec<Vec<P>>>,
    level: &'a NestLevel,
    band: i32,
    band_mm: f64,
    min_hole: f64,
    /// Per part, per cut hole: shredded, so it takes no parts (HD10).
    shredded: Vec<Vec<bool>>,
    fit_border: bool,
    grow: Vec<f64>,
    outline_area: Vec<f64>,
    net: Vec<f64>,
    round: Vec<bool>,
    singles: std::collections::HashMap<(usize, bool), Orients>,
    pairs: std::collections::HashMap<(usize, bool), Option<Orients>>,
    /// The turned profiles of every module and block met so far, by the
    /// direction and the exact item (`item_key`). All methods of a sheet, and
    /// the sheets after it while enough parts are left, offer the same blocks.
    modules: std::collections::HashMap<(bool, Vec<u64>), Orients>,
    /// Work everything out the plain way: no kept blocks, the plain search and
    /// profile (to check the quicker ways against).
    #[cfg(test)]
    plain: bool,
}

#[cfg(test)]
thread_local! {
    /// Engines made on this thread work the plain way (`Engine::plain`).
    static PLAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// An item and a direction as a map key: the exact bits of its size and of
/// every member (part, place, size, turn, mirror), so two keys are equal only
/// for items the profile builder cannot tell apart.
fn item_key(it: &Item, swap: bool) -> (bool, Vec<u64>) {
    let mut k = Vec::with_capacity(2 + 6 * it.members.len());
    k.extend([it.w.to_bits(), it.h.to_bits()]);
    for m in &it.members {
        k.extend([m.part as u64, m.dx.to_bits(), m.dy.to_bits(), m.w.to_bits(), m.h.to_bits(), (m.turns as u64) << 1 | m.mirror as u64]);
    }
    (swap, k)
}

impl<'a> Engine<'a> {
    fn new(parts: &'a [Part], spec: &SheetSpec, level: &'a NestLevel) -> Self {
        let mt = crate::ct1::active();
        let band_mm = band_width(level);
        let band = ((band_mm * crate::bands::UNITS).round() as i32).max(crate::bands::MIN_STRIP);
        // Half the gap, the rounding guard, and for round parts the sagitta of
        // their polygon (the collision test uses the true circle).
        let grow = parts
            .iter()
            .map(|p| {
                let sag = part_circle(p).map_or(0.0, |(_, r)| r * (1.0 - (std::f64::consts::PI / p.geometry().outline.len().max(3) as f64).cos()));
                spec.gap.max(0.0) / 2.0 + BAND_GUARD + sag
            })
            .collect();
        Engine {
            parts,
            spec: spec.clone(),
            region: None,
            level,
            band,
            band_mm: band as f64 / crate::bands::UNITS,
            min_hole: mt.min_hole_area,
            shredded: parts.iter().map(crate::engine::shred::shredded).collect(),
            fit_border: mt.fit_border,
            grow,
            outline_area: parts.iter().map(|p| area(&p.geometry().outline)).collect(),
            net: parts.iter().map(|p| p.net_area()).collect(),
            round: parts.iter().map(is_round).collect(),
            singles: Default::default(),
            pairs: Default::default(),
            modules: Default::default(),
            #[cfg(test)]
            plain: PLAIN.get(),
        }
    }

    /// Is this engine working the plain way (tests only)?
    #[cfg(test)]
    fn plain(&self) -> bool {
        self.plain
    }
    #[cfg(not(test))]
    fn plain(&self) -> bool {
        false
    }

    /// Fill the next sheets at this format's size and, for a remnant, inside its
    /// real shape (RE26). The orientation, pair and block caches stay: they
    /// depend on the parts, the gap, the level and the strip values only.
    fn set_format(&mut self, f: &SheetFormat, base: &SheetSpec) {
        self.spec = base.for_format(f);
        let sp = &self.spec;
        // The strips may come as close to the edge as the usable area does in
        // `fill` (the margin, less the grow when parts may reach the border).
        let a = if self.fit_border { sp.gap.max(0.0) / 2.0 + BAND_GUARD } else { 0.0 };
        self.region = f.outline.as_ref().filter(|o| o.outer.len() >= 3).map(|o| {
            crate::region::offset(o, (sp.margin - a).max(0.0))
                .into_iter()
                .flat_map(|q| std::iter::once(q.outer).chain(q.holes))
                .collect()
        });
    }

    /// The contours of an item, in its footprint coordinates: every member's
    /// outline and the holes bigger than B076 (smaller holes count as solid).
    fn profile(&self, it: &Item, swap: bool) -> crate::bands::Profile {
        let mut polys: Vec<Vec<P>> = vec![];
        for m in &it.members {
            let g = self.parts[m.part].geometry();
            let pl = Placed { part: m.part, x: m.dx, y: m.dy, w: m.w, h: m.h, turns: m.turns, mirror: m.mirror, spin: Default::default() };
            polys.push(g.outline.iter().map(|&q| pl.map(q)).collect());
            // HD10: a shredded cutout takes no parts.
            let shredded = &self.shredded[m.part];
            for (_, hole) in g.holes.iter().enumerate().filter(|&(k, h)| area(h) > self.min_hole && !shredded.get(k).copied().unwrap_or(false)) {
                polys.push(hole.iter().map(|&q| pl.map(q)).collect());
            }
        }
        let grow = it.members.iter().map(|m| self.grow[m.part]).fold(0.0, f64::max);
        let (mut w, mut h) = (it.w, it.h);
        if swap {
            // Horizontal: the whole problem turned onto its side (D1).
            for p in &mut polys {
                for q in p.iter_mut() {
                    q.swap(0, 1);
                }
            }
            std::mem::swap(&mut w, &mut h);
        }
        #[cfg(test)]
        {
            if self.plain {
                return crate::bands::profile_reference(&polys, w, h, grow, self.band);
            }
        }
        crate::bands::profile(&polys, w, h, grow, self.band)
    }

    /// Every allowed quarter turn and mirror of a part (R1, `turn_allowed`); turns
    /// that give the same strips are tried once.
    fn single_orients(&mut self, i: usize, swap: bool) -> Orients {
        if let Some(v) = self.singles.get(&(i, swap)) {
            return v.clone();
        }
        let (w, h) = self.parts[i].bbox();
        let mut v: Vec<(Item, std::sync::Arc<crate::bands::Profile>)> = vec![];
        for mirror in [false, true] {
            for k in 0..4u8 {
                if !turn_allowed(&self.parts[i], k, mirror) {
                    continue;
                }
                let (fw, fh) = if k % 2 == 1 { (h, w) } else { (w, h) };
                let it = Item { w: fw, h: fh, members: vec![Member { part: i, dx: 0.0, dy: 0.0, w: fw, h: fh, turns: k, mirror }] };
                let pr = self.profile(&it, swap);
                if !v.iter().any(|(_, q)| q.same(&pr)) {
                    v.push((it, std::sync::Arc::new(pr)));
                }
            }
        }
        let v = std::sync::Arc::new(v);
        self.singles.insert((i, swap), v.clone());
        v
    }

    /// A module turned by quarters, as long as every member may turn. Worked
    /// out once per item and direction: the profiles depend on nothing else
    /// that changes while this engine lives.
    fn module_orients(&mut self, it: &Item, swap: bool) -> Orients {
        let key = item_key(it, swap);
        if !self.plain() {
            if let Some(v) = self.modules.get(&key) {
                return v.clone();
            }
        }
        // Its quarter turns, then their profiles: a block's turns are worked
        // out side by side when it has a few members (each profile is the
        // one worked out alone), and a turn giving the same strips as an
        // earlier one is left out.
        let mut turns = vec![it.clone()];
        while turns.len() < 4 {
            let Some(t) = turns[turns.len() - 1].turned(self.parts) else { break };
            turns.push(t);
        }
        let workers = if it.members.len() >= BLOCK_SIDE_BY_SIDE { workers(turns.len()) } else { 1 };
        let profiles: Vec<crate::bands::Profile> = if workers > 1 {
            let order: Vec<usize> = (0..turns.len()).collect();
            let eng: &Engine = self;
            side_by_side(turns.iter().collect(), &order, workers, |_, c: &Item| eng.profile(c, swap))
        } else {
            turns.iter().map(|c| self.profile(c, swap)).collect()
        };
        let mut v: Vec<(Item, std::sync::Arc<crate::bands::Profile>)> = vec![];
        for (c, pr) in turns.into_iter().zip(profiles) {
            if !v.iter().any(|(_, q)| q.same(&pr)) {
                v.push((c, std::sync::Arc::new(pr)));
            }
        }
        let v = std::sync::Arc::new(v);
        if !self.plain() {
            self.modules.insert(key, v.clone());
        }
        v
    }

    fn pair_orients(&mut self, i: usize, swap: bool) -> Option<Orients> {
        if let Some(v) = self.pairs.get(&(i, swap)) {
            return v.clone();
        }
        let (gap, eff) = (self.spec.gap, self.level.min_module_eff);
        let mut pair = None;
        if self.level.modules {
            pair = pair_module(self.parts, i, gap, false, eff);
        }
        if pair.is_none() && self.level.semi_complex {
            pair = pair_module(self.parts, i, gap, true, eff);
        }
        let v = pair.map(|p| self.module_orients(&p, swap));
        self.pairs.insert((i, swap), v.clone());
        v
    }

    fn kind(&self, o: &Orients, qty: usize) -> Kind {
        let value = o[0].0.members.iter().map(|m| self.outline_area[m.part]).sum();
        let orients = o.iter().map(|(it, pr)| Orient { item: it.clone(), prof: pr.clone(), mirror: it.members.iter().any(|m| m.mirror), from_x: i32::MIN, memo: Default::default(), #[cfg(test)] memo_plain: Default::default() }).collect();
        Kind { orients, qty, value, done: false }
    }

    /// The items for one method from what is left: staggered discs, pairs and
    /// regular arrays when the method uses them, then single parts.
    fn kinds(&mut self, m: &Method, left: &[u32]) -> Vec<Kind> {
        let swap = m.dir == NestDir::Horizontal;
        let sp = self.spec.clone();
        let (uw, uh) = (sp.w - 2.0 * sp.margin, sp.h - 2.0 * sp.margin);
        let mut out = vec![];
        for i in 0..self.parts.len() {
            let mut n = left[i] as usize;
            if n == 0 {
                continue;
            }
            if m.modules && self.level.staggered && n >= 3 && self.round[i] {
                while n >= 3 {
                    let Some(it) = staggered_module(self.parts, i, n, sp.gap, uw, uh) else { break };
                    n -= it.members.len();
                    let o = self.module_orients(&it, swap);
                    out.push(self.kind(&o, 1));
                }
            }
            if m.modules && n >= 2 && !self.round[i] {
                if let Some(o) = self.pair_orients(i, swap) {
                    out.push(self.kind(&o, n / 2));
                    n %= 2;
                }
            }
            if m.regular && n >= 2 + self.level.regular_level as usize {
                while n >= 2 {
                    let Some(it) = regular_block(self.parts, i, n, sp.gap, uw, uh, self.level.regular_tests) else { break };
                    n -= it.members.len();
                    let o = self.module_orients(&it, swap);
                    out.push(self.kind(&o, 1));
                }
            }
            if n > 0 {
                let o = self.single_orients(i, swap);
                if !o.is_empty() {
                    out.push(self.kind(&o, n));
                }
            }
        }
        out
    }

    /// Fill one sheet with one method: take the largest item left
    /// and every item within ±10 % of its size, find each orientation's
    /// spot, keep the lowest cost (ties within 0.2 × strip
    /// width go to the lower second key, else to the unmirrored one), place it and
    /// repeat. Items that no longer fit drop out; then the next smaller tier.
    fn fill(&mut self, m: &Method, left: &[u32]) -> Fill {
        let (sheet, kinds) = self.prepare(m, left);
        self.place_all(m, left, sheet, kinds)
    }

    /// The empty sheet and the items one method starts from. Any turned shape,
    /// pair or block met for the first time is worked out here and kept.
    fn prepare(&mut self, m: &Method, left: &[u32]) -> (crate::bands::Sheet, Vec<Kind>) {
        let swap = m.dir == NestDir::Horizontal;
        let sp = &self.spec;
        let (l, w) = if swap { (sp.h, sp.w) } else { (sp.w, sp.h) };
        // The usable area grows by the grow when parts may reach the border (B078).
        let a = if self.fit_border { sp.gap.max(0.0) / 2.0 + BAND_GUARD } else { 0.0 };
        let mut sheet = crate::bands::Sheet::new(sp.margin - a, l - sp.margin + a, sp.margin - a, w - sp.margin + a, self.band);
        if let Some(reg) = &self.region {
            // A remnant: only its real shape is free (turned with the problem).
            let reg: Vec<Vec<P>> = if swap { reg.iter().map(|p| p.iter().map(|q| [q[1], q[0]]).collect()).collect() } else { reg.clone() };
            sheet.keep_inside(&reg);
        }
        let kinds = self.kinds(m, left);
        (sheet, kinds)
    }

    /// The placing part of `fill`, from what `prepare` gave. It changes
    /// nothing the engine keeps, so the methods of one sheet can run side by
    /// side.
    fn place_all(&self, m: &Method, left: &[u32], mut sheet: crate::bands::Sheet, mut kinds: Vec<Kind>) -> Fill {
        use crate::bands::UNITS;
        let swap = m.dir == NestDir::Horizontal;
        let sp = &self.spec;
        let (l, w) = if swap { (sp.h, sp.w) } else { (sp.w, sp.h) };
        let (fx0, fy0) = (sheet.x0, sheet.y0);
        let full = FULL_SCAN.contains(&m.code);
        let (stie, ctie) = (SPOT_TIE * self.band_mm, COST_TIE * self.band_mm);
        #[cfg(test)]
        let plain = self.plain;
        let mut placed: Vec<Placed> = vec![];
        loop {
            let t = kinds.iter().filter(|k| k.qty > 0 && !k.done).map(|k| k.value).fold(0.0, f64::max);
            if t <= 0.0 {
                break;
            }
            let mut best: Option<(usize, usize, crate::bands::Spot, bool)> = None;
            for (ki, kd) in kinds.iter_mut().enumerate() {
                let r = kd.value / t;
                if kd.qty == 0 || kd.done || !(r > TIER_LO && r < TIER_HI) {
                    continue;
                }
                let mut any = false;
                for (oi, o) in kd.orients.iter_mut().enumerate() {
                    if o.from_x == i32::MAX {
                        continue;
                    }
                    let (cg, size) = (o.prof.cg, (o.prof.sx as f64 / UNITS, o.prof.sy as f64 / UNITS));
                    let cost = |px: i32, py: i32| spot_cost(m.code, (px - fx0) as f64 / UNITS, (py - fy0) as f64 / UNITS, cg, size, l, w);
                    #[cfg(not(test))]
                    let found = sheet.search(&o.prof, o.from_x, full, stie, &mut o.memo, cost);
                    #[cfg(test)]
                    let found = if plain { sheet.search_reference(&o.prof, o.from_x, full, stie, &mut o.memo_plain, cost) } else { sheet.search(&o.prof, o.from_x, full, stie, &mut o.memo, cost) };
                    let Some(s) = found else {
                        o.from_x = i32::MAX;
                        continue;
                    };
                    o.from_x = s.first;
                    any = true;
                    let better = match &best {
                        None => true,
                        Some((_, _, b, bm)) => s.cost < b.cost - ctie || ((s.cost - b.cost).abs() <= ctie && if let (Some(x), Some(y)) = (s.key2, b.key2) { x < y } else { !o.mirror && *bm }),
                    };
                    if better {
                        best = Some((ki, oi, s, o.mirror));
                    }
                }
                if !any {
                    kd.done = true;
                }
            }
            let Some((ki, oi, s, _)) = best else { continue };
            let o = &kinds[ki].orients[oi];
            sheet.place(&o.prof, s.px, s.py);
            let (fu, fv) = (s.px as f64 / UNITS + o.prof.grow, s.py as f64 / UNITS + o.prof.grow);
            let (ox, oy) = if swap { (fv, fu) } else { (fu, fv) };
            for mb in &o.item.members {
                placed.push(Placed { part: mb.part, x: ox + mb.dx, y: oy + mb.dy, w: mb.w, h: mb.h, turns: mb.turns, mirror: mb.mirror, spin: Default::default() });
            }
            kinds[ki].qty -= 1;
        }
        // Efficiency (the original's measure is unknown; rebuild's measure): placed part area ÷ (used length × usable width).
        let area: f64 = placed.iter().map(|p| self.net[p.part]).sum();
        let used = placed.iter().map(|p| if swap { p.y + p.h } else { p.x + p.w }).fold(sp.margin, f64::max) - sp.margin;
        let eff = if used > 0.0 { area / (used * (w - 2.0 * sp.margin).max(1.0)) } else { 0.0 };
        let complete = placed.len() as u64 == left.iter().map(|&q| q as u64).sum::<u64>();
        Fill { placed, complete, area, used, eff }
    }
}

/// Nest every requested part instance onto as few sheets as possible, the way the
/// chosen automatic level says, on sheets of the job's size.
pub fn nest(parts: &[Part], spec: &SheetSpec) -> NestResult {
    nest_plan(parts, spec, &[FormatSlot { format: SheetFormat::rect(spec.w, spec.h), qty: None, open: false }])
}

/// Nest sheet by sheet onto the formats given, in that order (the order comes
/// from the stock rules, stock.rs; the original's Do All takes the next sheet
/// the same way). For each sheet every method of the level fills a copy of it
/// from what is left and the best sheet is kept (the choice is made per sheet).
/// A format nothing left fits on is skipped without using it up; sheets are
/// counted against each format's quantity. A remnant is filled inside its real
/// shape.
pub fn nest_plan(parts: &[Part], spec: &SheetSpec, plan: &[FormatSlot]) -> NestResult {
    nest_plan_opt(parts, spec, plan, None, false)
}

/// One sheet of format `fmt` filled by the best method from what is left:
/// (placed parts, part area placed, method index); None when nothing fits.
fn fill_sheet(eng: &mut Engine, methods: &[Method], fmt: &SheetFormat, base: &SheetSpec, left: &[u32]) -> Option<(Vec<Placed>, f64, usize)> {
    if fmt.w - 2.0 * base.margin <= 0.0 || fmt.h - 2.0 * base.margin <= 0.0 {
        return None;
    }
    eng.set_format(fmt, base);
    let mut best: Option<(Fill, usize)> = None;
    let mut keep = |f: Fill, mi: usize| {
        if best.as_ref().is_none_or(|b| f.better_than(&b.0)) {
            best = Some((f, mi));
        }
    };
    let workers = workers(methods.len());
    if workers <= 1 {
        for (mi, m) in methods.iter().enumerate() {
            keep(eng.fill(m, left), mi);
        }
    } else {
        // Each method fills its own copy of the sheet, so they run side by
        // side; the best is still picked in method order, as above.
        let ready: Vec<_> = methods.iter().map(|m| eng.prepare(m, left)).collect();
        for (mi, f) in fill_side_by_side(eng, methods, left, ready, workers).into_iter().enumerate() {
            keep(f, mi);
        }
    }
    best.filter(|(f, _)| !f.placed.is_empty()).map(|(f, mi)| (f.placed, f.area, mi))
}

#[cfg(test)]
thread_local! {
    /// The number of threads the methods of a sheet (and the sheets to
    /// compact) run on, for work started on this thread (tests only;
    /// otherwise the processor's cores decide).
    static THREADS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// How many threads share `pieces` pieces of work (the methods of a sheet,
/// the sheets to compact): one per core, no more than there are pieces; one
/// means no helper threads at all.
fn workers(pieces: usize) -> usize {
    #[cfg(test)]
    if let Some(n) = THREADS.get() {
        return n.min(pieces).max(1);
    }
    std::thread::available_parallelism().map_or(1, |n| n.get()).min(pieces).max(1)
}

/// The placing part of every method (`Engine::place_all`) on `workers`
/// threads, from the sheets and items prepared for them; the fills come back
/// in method order. The every-strip methods take longest, so they are handed
/// out first.
fn fill_side_by_side(eng: &Engine, methods: &[Method], left: &[u32], ready: Vec<(crate::bands::Sheet, Vec<Kind>)>, workers: usize) -> Vec<Fill> {
    let mut order: Vec<usize> = (0..methods.len()).filter(|&i| FULL_SCAN.contains(&methods[i].code)).collect();
    order.extend((0..methods.len()).filter(|&i| !FULL_SCAN.contains(&methods[i].code)));
    side_by_side(ready, &order, workers, |mi, (sheet, kinds)| eng.place_all(&methods[mi], left, sheet, kinds))
}

/// `f` on every piece of `work` (with its index), on `workers` threads that
/// take the pieces in the order `order` gives; the results come back in the
/// order of `work`. Each piece is worked by one thread from start to end, so
/// its result is the one it would have on its own. A panic in a piece is
/// raised again here, as if the pieces had run one after another: the first
/// such piece's. It counts as a crash exactly when it would have on the
/// calling thread (FB7, FB8).
fn side_by_side<T: Send, R: Send>(work: Vec<T>, order: &[usize], workers: usize, f: impl Fn(usize, T) -> R + Sync) -> Vec<R> {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Mutex;
    let n = work.len();
    let work: Vec<Mutex<Option<T>>> = work.into_iter().map(|w| Mutex::new(Some(w))).collect();
    let (next, failed) = (AtomicUsize::new(0), AtomicBool::new(false));
    let window = crate::engine::feedback::closes_window();
    let mut out: Vec<Option<R>> = (0..n).map(|_| None).collect();
    let mut panics: Vec<(usize, Box<dyn std::any::Any + Send>)> = vec![];
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..workers.min(n))
            .map(|_| {
                s.spawn(|| {
                    crate::engine::feedback::for_window(window, || {
                        let mut done = vec![];
                        while !failed.load(Ordering::Relaxed) {
                            let Some(&i) = order.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                            let Some(w) = work[i].lock().ok().and_then(|mut w| w.take()) else { continue };
                            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(i, w))) {
                                Ok(r) => done.push((i, Ok(r))),
                                Err(p) => {
                                    failed.store(true, Ordering::Relaxed);
                                    done.push((i, Err(p)));
                                }
                            }
                        }
                        done
                    })
                })
            })
            .collect();
        for h in handles {
            // A piece's panic is caught above, by its index.
            for (i, r) in h.join().unwrap_or_default() {
                match r {
                    Ok(r) => out[i] = Some(r),
                    Err(p) => panics.push((i, p)),
                }
            }
        }
    });
    if let Some((_, p)) = panics.into_iter().min_by_key(|(i, _)| *i) {
        std::panic::resume_unwind(p);
    }
    out.into_iter().map(|r| r.expect("every piece worked")).collect()
}

/// `compact_contours` on every sheet given, each with its own settings. The
/// sheets don't affect each other, so they are compacted side by side, one
/// per core, the fullest sheets first.
pub fn compact_sheets(parts: &[Part], sheets: Vec<(&mut Vec<Placed>, SheetSpec)>) {
    let workers = workers(sheets.len());
    if workers <= 1 {
        for (s, sp) in sheets {
            compact_contours(parts, s, &sp);
        }
        return;
    }
    let mut order: Vec<usize> = (0..sheets.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(sheets[i].0.len()));
    side_by_side(sheets, &order, workers, |_, (s, sp)| {
        compact_contours(parts, s, &sp);
    });
}

/// `nest_plan` with Do All's "Search for the best sheet combination"
/// (`combo_min` = its minimum efficiency, rule ST13): when the next sheet in order
/// would be used less than that (part area ÷ sheet area), the other formats
/// with sheets left are filled too and the first reaching it is taken — or, if
/// none does, the one placing the most part area, when that is more.
///
/// `equal` is Do All's "Deal with equal sheets" (SR13): as soon as a sheet is
/// nested, it is cut again as many times as the parts left fill exactly the
/// same layout and that format has sheets left (SR3, SR4), and the next sheet
/// starts from what is left after those.
pub fn nest_plan_opt(parts: &[Part], spec: &SheetSpec, plan: &[FormatSlot], combo_min: Option<f64>, equal: bool) -> NestResult {
    let qty: Vec<u32> = parts.iter().map(|p| p.qty).collect();
    Nester::new(parts, spec).plan(&qty, spec, plan, combo_min, equal)
}

/// One run of the nester over a job's parts. The turned shapes, pairs and
/// blocks it works out depend only on the parts' drawings and turns, the part
/// gap, the level and the machine's strip values — not on how many of each part
/// are left, nor on the sheet. So one `Nester` serves every sheet, format and
/// repeat nest of a run (the groups of a grouped nest, the tries of the stock
/// searches) instead of working them out again for each.
pub struct Nester<'a> {
    eng: Engine<'a>,
    methods: Vec<Method>,
    /// The part gap and the level the engine's shapes were worked out for.
    gap: f64,
    level: u8,
}

impl<'a> Nester<'a> {
    /// A nester for these parts at `spec`'s part gap and level, with the active
    /// machine's strip values.
    pub fn new(parts: &'a [Part], spec: &SheetSpec) -> Self {
        let level = spec.nest_level();
        Nester { eng: Engine::new(parts, spec, level), methods: methods_for(level), gap: spec.gap, level: spec.level.clamp(1, 5) }
    }

    /// The parts this nester was made for.
    pub fn parts(&self) -> &'a [Part] {
        self.eng.parts
    }

    /// `nest_plan_opt` for `qty[i]` of part `i` (the parts' own quantities are
    /// not read). A `spec` with another part gap or level than the nester was
    /// made for is nested from scratch: nothing kept holds for it.
    pub fn plan(&mut self, qty: &[u32], spec: &SheetSpec, plan: &[FormatSlot], combo_min: Option<f64>, equal: bool) -> NestResult {
        self.plan_most(qty, spec, plan, combo_min, equal, MAX_SHEETS)
    }

    /// `plan` for the job's sheet list (JS3): a slot that counts its sheets
    /// gets every one of them, even past `MAX_SHEETS` nestings; the slots
    /// with as many as needed make at most `MAX_SHEETS` nestings together,
    /// then give way to the slots after them.
    pub fn plan_list(&mut self, qty: &[u32], spec: &SheetSpec, plan: &[FormatSlot], combo_min: Option<f64>, equal: bool) -> NestResult {
        let counted: usize = plan.iter().filter(|s| !s.as_needed()).filter_map(|s| s.qty).sum();
        self.plan_most(qty, spec, plan, combo_min, equal, counted + MAX_SHEETS)
    }

    /// `plan` making at most `most` nestings, at most `MAX_SHEETS` of them on
    /// slots with as many as needed.
    fn plan_most(&mut self, qty: &[u32], spec: &SheetSpec, plan: &[FormatSlot], combo_min: Option<f64>, equal: bool, most: usize) -> NestResult {
        if spec.gap.to_bits() != self.gap.to_bits() || spec.level.clamp(1, 5) != self.level {
            return Nester::new(self.eng.parts, spec).plan_most(qty, spec, plan, combo_min, equal, most);
        }
        nest_plan_with(&mut self.eng, &self.methods, qty, spec, plan, combo_min, equal, most)
    }
}

/// `nest_plan_opt` on an engine made for `spec`'s gap and level, for `qty[i]`
/// of part `i`.
#[allow(clippy::too_many_arguments)]
fn nest_plan_with(eng: &mut Engine, methods: &[Method], qty: &[u32], spec: &SheetSpec, plan: &[FormatSlot], combo_min: Option<f64>, equal: bool, most: usize) -> NestResult {
    let mut out = NestResult { tried: methods.len(), ..Default::default() };
    let mut left: Vec<u32> = (0..eng.parts.len()).map(|i| qty.get(i).copied().unwrap_or(0)).collect();
    let mut slots: Vec<Option<usize>> = plan.iter().map(|f| f.qty).collect();
    let mut names: Vec<String> = vec![];
    // Nestings made on slots with as many as needed: at most MAX_SHEETS.
    let mut open = 0;
    let mut si = 0;
    while si < plan.len() && left.iter().any(|&q| q > 0) && out.sheets.len() < most {
        if slots[si] == Some(0) || (plan[si].as_needed() && open >= MAX_SHEETS) {
            si += 1;
            continue;
        }
        let mut pick = si;
        let mut best = fill_sheet(eng, methods, &plan[si].format, spec, &left);
        if let (Some(min), Some(b)) = (combo_min, best.as_ref()) {
            if b.1 / plan[si].format.area_mm2().max(1.0) < min {
                // The other formats with sheets left: the first reaching the
                // minimum wins, else the one placing the most.
                let mut alt: Option<(usize, (Vec<Placed>, f64, usize))> = None;
                for (k, sl) in plan.iter().enumerate() {
                    if k == si || slots[k] == Some(0) || (sl.as_needed() && open >= MAX_SHEETS) || sl.format == plan[si].format {
                        continue;
                    }
                    if let Some(c) = fill_sheet(eng, methods, &sl.format, spec, &left) {
                        let reaches = c.1 / sl.format.area_mm2().max(1.0) >= min;
                        let more = alt.as_ref().is_none_or(|a| c.1 > a.1 .1 + 1e-6);
                        if reaches {
                            alt = Some((k, c));
                            break;
                        }
                        if more {
                            alt = Some((k, c));
                        }
                    }
                }
                if let Some((k, c)) = alt {
                    if c.1 > b.1 + 1e-6 || c.1 / plan[k].format.area_mm2().max(1.0) >= min {
                        pick = k;
                        best = Some(c);
                    }
                }
            }
        }
        match best {
            Some((placed, _, mi)) => {
                for p in &placed {
                    left[p.part] = left[p.part].saturating_sub(1);
                }
                let mut f = plan[pick].format.clone();
                if let Some(q) = slots[pick].as_mut() {
                    *q -= 1;
                }
                if plan[pick].as_needed() {
                    open += 1;
                }
                if equal {
                    let more = more_runs(&placed, &left).min(slots[pick].unwrap_or(usize::MAX));
                    if more > 0 {
                        for p in &placed {
                            left[p.part] = left[p.part].saturating_sub(more as u32);
                        }
                        if let Some(q) = slots[pick].as_mut() {
                            *q -= more;
                        }
                        f.cycles = (1 + more) as u32;
                    }
                }
                out.sheets.push(placed);
                out.formats.push(f);
                let n = methods[mi].name();
                if !names.contains(&n) {
                    names.push(n);
                }
            }
            // Nothing left fits on this format.
            None => si += 1,
        }
    }
    out.method = names.join("; ");
    out
}

/// Share of a part's size to its centre (rule GZ2).
pub const ZONE_CENTRE: f64 = 0.5;

/// Is any part already nested in the sheet's zone — the sheet less its
/// margins — judged by the part's centre (rule GZ2)?
pub fn any_part_in_zone(sheet: &[Placed], spec: &SheetSpec) -> bool {
    let (x0, y0, x1, y1) = (spec.margin, spec.margin, spec.w - spec.margin, spec.h - spec.margin);
    sheet.iter().any(|p| {
        let (cx, cy) = (p.x + p.w * ZONE_CENTRE, p.y + p.h * ZONE_CENTRE);
        cx >= x0 && cx <= x1 && cy >= y0 && cy <= y1
    })
}

/// The groups of a part list, in order of first appearance.
pub fn part_groups(parts: &[Part]) -> Vec<String> {
    let mut g: Vec<String> = vec![];
    for p in parts {
        if !g.contains(&p.group) {
            g.push(p.group.clone());
        }
    }
    g
}

/// Nest parts grouped by their attribute (v44 3.1.1; rule GZ3): the groups are nested one after another, each
/// group in its own zone. A group starts on the last sheet after the parts
/// already nested there (when any are, rule GZ2) plus
/// the part gap and the zone gap (CT1 A788); what doesn't fit goes on new sheets.
pub fn nest_grouped(parts: &[Part], spec: &SheetSpec, zone_gap: f64) -> NestResult {
    let groups = part_groups(parts);
    if groups.len() < 2 {
        return nest(parts, spec);
    }
    let mut out = NestResult::default();
    let mut methods: Vec<String> = vec![];
    // One nester for every group and zone: the groups differ only in how many
    // of each part they ask for.
    let mut nester = Nester::new(parts, spec);
    for g in groups {
        let mut sub: Vec<u32> = parts.iter().map(|p| if p.group == g { p.qty } else { 0 }).collect();
        if let Some(last) = out.sheets.last_mut() {
            if any_part_in_zone(last, spec) {
                let used = last.iter().map(|p| p.x + p.w).fold(spec.margin, f64::max);
                let x0 = used + spec.gap + zone_gap.max(0.0);
                if spec.w - spec.margin - x0 > spec.gap {
                    let zspec = SheetSpec { w: spec.w - x0 + spec.margin, ..spec.clone() };
                    // Only the zone itself is filled: one sheet of its size
                    // (what doesn't fit is nested on whole sheets below).
                    let r = nester.plan(&sub, &zspec, &[FormatSlot { format: SheetFormat::rect(zspec.w, zspec.h), qty: Some(1), open: false }], None, false);
                    out.tried += r.tried;
                    if let Some(first) = r.sheets.into_iter().next() {
                        for mut p in first {
                            p.x += x0 - spec.margin;
                            sub[p.part] = sub[p.part].saturating_sub(1);
                            last.push(p);
                        }
                    }
                }
            }
        }
        if sub.iter().any(|&q| q > 0) {
            let r = nester.plan(&sub, spec, &[FormatSlot { format: SheetFormat::rect(spec.w, spec.h), qty: None, open: false }], None, false);
            out.tried += r.tried;
            if !r.method.is_empty() {
                methods.push(r.method.clone());
            }
            out.sheets.extend(r.sheets);
        }
    }
    methods.dedup();
    out.method = format!("grouped by attribute ({})", methods.join(", "));
    out
}

/// `nest_grouped` the plain way (kept to check the quicker one against): each
/// group is nested on its own from scratch, and a zone is nested onto as many
/// zone-sized sheets as the group needs, of which only the first is used.
#[cfg(test)]
fn nest_grouped_reference(parts: &[Part], spec: &SheetSpec, zone_gap: f64) -> NestResult {
    let groups = part_groups(parts);
    if groups.len() < 2 {
        return nest(parts, spec);
    }
    let mut out = NestResult::default();
    let mut methods: Vec<String> = vec![];
    for g in groups {
        let mut sub: Vec<Part> = parts.iter().map(|p| { let mut q = p.clone(); if q.group != g { q.qty = 0; } q }).collect();
        if let Some(last) = out.sheets.last_mut() {
            if any_part_in_zone(last, spec) {
                let used = last.iter().map(|p| p.x + p.w).fold(spec.margin, f64::max);
                let x0 = used + spec.gap + zone_gap.max(0.0);
                if spec.w - spec.margin - x0 > spec.gap {
                    let zspec = SheetSpec { w: spec.w - x0 + spec.margin, ..spec.clone() };
                    let r = nest(&sub, &zspec);
                    out.tried += r.tried;
                    if let Some(first) = r.sheets.into_iter().next() {
                        for mut p in first {
                            p.x += x0 - spec.margin;
                            sub[p.part].qty = sub[p.part].qty.saturating_sub(1);
                            last.push(p);
                        }
                    }
                }
            }
        }
        if sub.iter().any(|p| p.qty > 0) {
            let r = nest(&sub, spec);
            out.tried += r.tried;
            if !r.method.is_empty() {
                methods.push(r.method.clone());
            }
            out.sheets.extend(r.sheets);
        }
    }
    methods.dedup();
    out.method = format!("grouped by attribute ({})", methods.join(", "));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_round_shapes_stay_within_the_drawing_tolerance() {
        // BL38: a big disc or slot split too coarsely would stay straight moves.
        let sag = |p: &[P], r: f64| p.windows(2).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt() / 2.0).filter(|h| *h < r / 2.0).map(|h| r - (r * r - h * h).sqrt()).fold(0.0, f64::max);
        assert!(sag(&circle(0.0, 0.0, 400.0, 64), 400.0) <= crate::dxf::ARC_CHORD_ERR + 1e-9);
        assert!(sag(&slot(0.0, 0.0, 400.0, 60.0), 60.0) <= crate::dxf::ARC_CHORD_ERR + 1e-9);
    }

    #[test]
    fn nests_without_overlap() {
        let parts = vec![
            Part { name: "A".into(), shape: Shape::Rectangle, w: 400.0, h: 300.0, qty: 12, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] },
            Part { name: "B".into(), shape: Shape::Disc, w: 250.0, h: 250.0, qty: 9, rotate: true, color: 1, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] },
        ];
        let spec = SheetSpec { w: 1500.0, h: 1000.0, margin: 10.0, gap: 8.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let res = nest(&parts, &spec);
        let total: usize = res.sheets.iter().map(|s| s.len()).sum();
        assert_eq!(total, 21);
        for s in &res.sheets {
            for (i, a) in s.iter().enumerate() {
                assert!(spec.fits(a));
                for b in &s[i + 1..] {
                    // Corrected for true-shape nesting: discs sit in each other's
                    // pockets, so their boxes may come closer than the gap; the
                    // real contours (circles) may not.
                    assert!(!clash_exact(&parts, a, b, spec.gap - 1e-6), "{a:?} and {b:?} closer than the gap");
                }
            }
        }
        assert_eq!(res.formats.len(), res.sheets.len());
    }

    #[test]
    fn a_remnant_is_used_first_and_parts_stay_inside_its_shape() {
        let parts = vec![Part { name: "A".into(), shape: Shape::Rectangle, w: 300.0, h: 200.0, qty: 30, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let spec = SheetSpec { w: 2000.0, h: 1000.0, margin: 10.0, gap: 8.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        // An L-shaped remnant: 1000 × 1000 with the top-left 600 × 600 gone.
        let l = crate::stock::Outline { outer: vec![[0.0, 0.0], [1000.0, 0.0], [1000.0, 1000.0], [600.0, 1000.0], [600.0, 400.0], [0.0, 400.0]], holes: vec![] };
        let rem = SheetFormat { w: 1000.0, h: 1000.0, outline: Some(l.clone()), stock_ref: "2-16".into(), remnant: true, ..Default::default() };
        let plan = [FormatSlot { format: rem, qty: Some(1), open: false }, FormatSlot { format: SheetFormat::rect(2000.0, 1000.0), qty: None, open: false }];
        let res = nest_plan(&parts, &spec, &plan);
        assert_eq!(res.sheets.iter().map(|s| s.len()).sum::<usize>(), 30);
        assert_eq!(res.formats[0].stock_ref, "2-16");
        assert!(res.formats[1..].iter().all(|f| !f.remnant), "only one remnant was in stock");
        assert!(!res.sheets[0].is_empty());
        // Every part on the remnant lies inside the L, at least the margin from its edge.
        let inner = crate::region::offset(&l, spec.margin);
        let rects = crate::region::free_rects(&inner[0]);
        for p in &res.sheets[0] {
            let inside = rects.iter().any(|r| p.x >= r.x - 1e-6 && p.y >= r.y - 1e-6 && p.x + p.w <= r.x + r.w + 1e-6 && p.y + p.h <= r.y + r.h + 1e-6);
            assert!(inside, "{p:?} is outside the remnant");
        }
    }

    #[test]
    fn best_combination_takes_a_smaller_format_when_the_next_would_be_poorly_used() {
        // Four 450 squares: 18 % of a 3000 × 1500 sheet, 81 % of a 1000 × 1000 one.
        let parts = vec![Part { name: "Q".into(), shape: Shape::Rectangle, w: 450.0, h: 450.0, qty: 4, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let spec = SheetSpec { w: 2000.0, h: 1000.0, margin: 10.0, gap: 8.0, material: 0, thickness: 3.0, level: 1, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let big = SheetFormat { stock_ref: "BIG".into(), ..SheetFormat::rect(3000.0, 1500.0) };
        let small = SheetFormat { stock_ref: "SMALL".into(), ..SheetFormat::rect(1000.0, 1000.0) };
        let plan = [FormatSlot { format: big, qty: Some(2), open: false }, FormatSlot { format: small, qty: Some(2), open: false }];
        let plain = nest_plan(&parts, &spec, &plan);
        assert_eq!(plain.formats.iter().map(|f| f.stock_ref.as_str()).collect::<Vec<_>>(), ["BIG"]);
        let combo = nest_plan_opt(&parts, &spec, &plan, Some(0.5), false);
        assert_eq!(combo.formats.iter().map(|f| f.stock_ref.as_str()).collect::<Vec<_>>(), ["SMALL"]);
        assert_eq!(combo.sheets[0].len(), 4);
        // Nothing reaches a 95 % minimum: the format placing more part area wins
        // (here both place all four, so the next in order stays).
        let strict = nest_plan_opt(&parts, &spec, &plan, Some(0.95), false);
        assert_eq!(strict.formats[0].stock_ref, "BIG");
    }

    #[test]
    fn shaped_parts_hook_into_a_remnant_but_stay_inside_its_outline() {
        // L brackets on the same L-shaped remnant, then a full sheet for the rest:
        // every outline stays inside the remnant's shape, at least the margin from
        // its edge, and the parts keep the gap.
        let parts = vec![Part { name: "L".into(), shape: Shape::LBracket, w: 220.0, h: 180.0, qty: 25, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let spec = SheetSpec { w: 2000.0, h: 1000.0, margin: 10.0, gap: 8.0, material: 0, thickness: 3.0, level: 1, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let l = crate::stock::Outline { outer: vec![[0.0, 0.0], [1000.0, 0.0], [1000.0, 1000.0], [600.0, 1000.0], [600.0, 400.0], [0.0, 400.0]], holes: vec![] };
        let rem = SheetFormat { w: 1000.0, h: 1000.0, outline: Some(l.clone()), stock_ref: "R".into(), remnant: true, ..Default::default() };
        let plan = [FormatSlot { format: rem, qty: Some(1), open: false }, FormatSlot { format: SheetFormat::rect(2000.0, 1000.0), qty: None, open: false }];
        let res = nest_plan(&parts, &spec, &plan);
        assert_eq!(res.sheets.iter().map(|s| s.len()).sum::<usize>(), 25);
        assert!(res.formats[0].remnant && res.sheets[0].len() >= 4, "{:?}", res.sheets.iter().map(|s| s.len()).collect::<Vec<_>>());
        for p in &res.sheets[0] {
            assert!(crate::region::poly_inside(&l, spec.margin - 1e-3, &placed_shape(&parts, p).0), "{p:?} leaves the remnant");
        }
        for s in &res.sheets {
            for (i, a) in s.iter().enumerate() {
                for b in &s[i + 1..] {
                    assert!(!clash_exact(&parts, a, b, spec.gap - 1e-6), "{a:?} and {b:?} closer than the gap");
                }
            }
        }
    }
}

#[cfg(test)]
mod level_tests {
    use super::*;

    fn part(name: &str, shape: Shape, w: f64, h: f64, qty: u32) -> Part {
        Part { name: name.into(), shape, w, h, qty, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }
    }

    #[test]
    fn a_disc_in_a_round_parts_hole_is_no_clash() {
        // A Ø300 disc has a Ø90 hole: a Ø20 disc fits in it, not on the ring.
        let parts = vec![part("Ring", Shape::Disc, 300.0, 300.0, 1), part("Pin", Shape::Disc, 20.0, 20.0, 1)];
        let at = |part, x, y, w| Placed { part, x, y, w, h: w, turns: 0, mirror: false, spin: Default::default() };
        let ring = at(0, 0.0, 0.0, 300.0);
        assert!(!clash_exact(&parts, &at(1, 140.0, 140.0, 20.0), &ring, 5.0), "in the hole");
        assert!(clash_exact(&parts, &at(1, 140.0, 40.0, 20.0), &ring, 5.0), "on the ring");
    }
    fn spec(level: u8) -> SheetSpec {
        SheetSpec { w: 2000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] }
    }
    fn check_no_overlap(parts: &[Part], res: &NestResult, sp: &SheetSpec) {
        for s in &res.sheets {
            for (i, a) in s.iter().enumerate() {
                assert!(sp.fits(a), "{a:?} off the sheet");
                let oa: Vec<P> = parts[a.part].geometry().outline.iter().map(|&q| a.map(q)).collect();
                for b in &s[i + 1..] {
                    let ob: Vec<P> = parts[b.part].geometry().outline.iter().map(|&q| b.map(q)).collect();
                    // True shapes keep the gap (a part inside another part's hole is fine).
                    let inside = point_in_poly(&oa, ob[0]) || point_in_poly(&ob, oa[0]);
                    if !inside {
                        assert!(!too_close(&oa, &ob, sp.gap - 0.2), "{a:?} and {b:?} closer than the gap");
                    }
                }
            }
        }
    }

    #[test]
    fn levels_match_the_original_configuration_file() {
        let m: Vec<usize> = LEVELS.iter().map(|l| l.methods).collect();
        assert_eq!(m, vec![4, 7, 11, 16, 18]);
        assert!(LEVELS.iter().all(|l| l.band == 3.0 && l.min_module_eff == 0.8 && l.rot_step == 30.0 && l.regular_tests == 99 && l.special_rot == 2));
        assert_eq!(LEVELS[3].dir, NestDir::Both);
        assert!(LEVELS[4].fill_holes && LEVELS[4].corners && !LEVELS[3].fill_holes);
        for l in &LEVELS {
            assert_eq!(methods_for(l).len(), l.methods);
        }
    }

    #[test]
    fn placement_turns_and_mirror_keep_the_part_in_its_footprint() {
        let p = part("T", Shape::Triangle, 100.0, 60.0, 1);
        for turns in 0..4u8 {
            for mirror in [false, true] {
                let (w, h) = if turns % 2 == 1 { (60.0, 100.0) } else { (100.0, 60.0) };
                let pl = Placed { part: 0, x: 10.0, y: 20.0, w, h, turns, mirror, spin: Default::default() };
                for q in p.geometry().outline {
                    let s = pl.map(q);
                    assert!(s[0] >= 10.0 - 1e-9 && s[0] <= 10.0 + w + 1e-9 && s[1] >= 20.0 - 1e-9 && s[1] <= 20.0 + h + 1e-9);
                }
            }
        }
        let pl = Placed { part: 0, x: 0.0, y: 0.0, w: 100.0, h: 60.0, turns: 2, mirror: false, spin: Default::default() };
        assert_eq!(pl.map([0.0, 0.0]), [100.0, 60.0]);
        assert_eq!(pl.angle(), 180.0);
    }

    #[test]
    fn a_part_keeps_any_angle() {
        // HM14: angles split into quarter turns and the rest; a turned part's
        // footprint is the box of its turned outline, at any angle and mirrored.
        assert_eq!(split_angle(0.0), (0, 0.0));
        assert_eq!(split_angle(-90.0), (3, 0.0));
        assert_eq!(split_angle(450.0), (1, 0.0));
        assert_eq!(split_angle(89.9999999), (1, 0.0));
        let (q, r) = split_angle(-30.0);
        assert!(q == 3 && (r - 60.0).abs() < 1e-9);
        assert_eq!(angle_text(32.499), "32.5°");
        assert_eq!(angle_num(-0.001), "0");
        let mut p = Part { name: "T".into(), shape: Shape::Triangle, w: 100.0, h: 60.0, qty: 1, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] };
        for a in [0.0, 17.5, 90.0, 133.0, 270.0, 301.25] {
            for mirror in [false, true] {
                let pl = Placed { x: 10.0, y: 20.0, ..oriented(&p, 0, a, mirror) };
                assert!((pl.angle() - a).abs() < 1e-9, "{a} {pl:?}");
                let b = bbox_of(&p.geometry().outline.iter().map(|&q| pl.map(q)).collect::<Vec<P>>());
                for (got, want) in b.iter().zip([10.0, 20.0, 10.0 + pl.w, 20.0 + pl.h]) {
                    assert!((got - want).abs() < 1e-6, "{a} {mirror}: {b:?} {pl:?}");
                }
            }
        }
        // A quarter turn is placed exactly as the nester places it.
        assert_eq!(oriented(&p, 0, 90.0, false), Placed { part: 0, x: 0.0, y: 0.0, w: 60.0, h: 100.0, turns: 1, mirror: false, spin: Spin::NONE });
        // Other angles need "may turn 90°"; mirrored, mirroring must be allowed.
        assert!(angle_allowed(&p, 30.0, false) && !angle_allowed(&p, 30.0, true));
        p.rotate = false;
        assert!(!angle_allowed(&p, 30.0, false) && angle_allowed(&p, 180.0, false));
        // Saved jobs: no "spin" for a quarter turn, so older files read the same.
        let q = oriented(&p, 0, 0.0, false);
        assert!(!serde_json::to_string(&q).unwrap().contains("spin"));
        let back: Placed = serde_json::from_str(&serde_json::to_string(&Placed { x: 3.0, ..oriented(&p, 0, 12.5, false) }).unwrap()).unwrap();
        assert!((back.angle() - 12.5).abs() < 1e-9 && back.x == 3.0);
    }

    #[test]
    fn rotation_permissions_are_respected() {
        let mut p = part("S", Shape::Rectangle, 300.0, 100.0, 12);
        p.rotate = false;
        let parts = vec![p];
        for lv in 1..=5 {
            let r = nest(&parts, &spec(lv));
            assert!(r.sheets.iter().flatten().all(|pl| pl.turns % 2 == 0 && !pl.mirror), "level {lv}");
        }
        let mut q = part("S", Shape::Rectangle, 300.0, 100.0, 4);
        q.rots.plain = [false, true, false, false]; // only 90°
        let r = nest(&[q], &spec(1));
        assert!(r.sheets.iter().flatten().all(|pl| pl.turns == 1));
    }

    #[test]
    fn gussets_pair_up_turned_180_degrees_at_the_module_levels() {
        let parts = vec![part("G", Shape::Triangle, 200.0, 150.0, 20)];
        let one = nest(&parts, &spec(1));
        let three = nest(&parts, &spec(3));
        let turned = three.sheets.iter().flatten().filter(|p| p.turns >= 2).count();
        assert!(turned >= 8, "half of the gussets turned to interlock: {turned}");
        let extent = |r: &NestResult| r.sheets.iter().flatten().map(|p| p.x + p.w).fold(0.0, f64::max);
        // Corrected for true-shape nesting: the strip engine already turns gussets
        // into each other at level 1 (the original needs no module for that), so
        // the module level is no longer strictly shorter — only never longer.
        assert!(one.sheets.iter().flatten().filter(|p| p.turns >= 2).count() >= 8, "level 1 interlocks too");
        assert!(extent(&three) <= extent(&one) + 1e-6, "pairs use no more sheet: {} vs {}", extent(&three), extent(&one));
        check_no_overlap(&parts, &three, &spec(3));
    }

    #[test]
    fn discs_go_in_staggered_rows() {
        // 75 discs: a square grid holds 72 per sheet, staggered rows hold more.
        let parts = vec![part("D", Shape::Disc, 150.0, 150.0, 75)];
        assert_eq!(nest(&parts, &spec(1)).sheets.len(), 2);
        let r = nest(&parts, &spec(3));
        assert_eq!(r.sheets.len(), 1, "{}", r.method);
        let ys: Vec<f64> = r.sheets[0].iter().map(|p| p.y).collect();
        let row = (150.0f64 + 5.0) * 3f64.sqrt() / 2.0;
        assert!(ys.iter().any(|&y| ((y - ys.iter().cloned().fold(f64::MAX, f64::min)) - row).abs() < 0.2), "a row at the staggered pitch: {ys:?}");
        check_no_overlap(&parts, &r, &spec(3));
    }

    #[test]
    fn small_parts_fill_holes_at_the_maximum_level() {
        // A plate with a big hole and small squares that fit inside it.
        let parts = vec![part("Plate", Shape::PlateHole, 900.0, 900.0, 1), part("Tab", Shape::Rectangle, 60.0, 60.0, 40)];
        let r = nest(&parts, &spec(5));
        let plate = r.sheets[0].iter().find(|p| p.part == 0).copied().unwrap();
        let inside = r.sheets[0].iter().filter(|p| p.part == 1 && plate.contains([p.x, p.y]) && plate.contains([p.x + p.w, p.y + p.h])).count();
        assert!(inside > 0, "some tabs sit in the plate's hole");
        check_no_overlap(&parts, &r, &spec(5));
    }

    #[test]
    fn groups_are_nested_in_their_own_zones() {
        let mut a = part("A", Shape::Rectangle, 200.0, 150.0, 6);
        a.group = "Customer 1".into();
        let mut b = part("B", Shape::Rectangle, 120.0, 100.0, 8);
        b.group = "Customer 2".into();
        let parts = vec![a, b];
        let sp = spec(3);
        assert_eq!(part_groups(&parts), vec!["Customer 1".to_string(), "Customer 2".to_string()]);
        let r = nest_grouped(&parts, &sp, 20.0);
        let n: usize = r.sheets.iter().map(|s| s.len()).sum();
        assert_eq!(n, 14);
        check_no_overlap(&parts, &r, &sp);
        // On the shared sheet every B part starts after the A zone plus gap + zone gap.
        let s = &r.sheets[0];
        let a_end = s.iter().filter(|p| p.part == 0).map(|p| p.x + p.w).fold(0.0, f64::max);
        assert!(s.iter().filter(|p| p.part == 1).all(|p| p.x >= a_end + sp.gap + 20.0 - 1e-6));
        assert!(s.iter().any(|p| p.part == 1), "group 2 shares the first sheet");
        // GZ2: "any part in the zone" is judged by the part's centre.
        assert!(any_part_in_zone(s, &sp) && !any_part_in_zone(&[], &sp));
        // One group: the plain nesting.
        assert_eq!(nest_grouped(&parts[..1], &sp, 20.0).sheets.len(), nest(&parts[..1], &sp).sheets.len());
    }

    #[test]
    fn the_machine_fills_holes_at_every_level() {
        // PstAdi06.CT1 B134 ON (test parts inside holes), B076 0.0: holes take
        // parts at level 3 too, not only at the maximum level.
        assert!(crate::ct1::active().parts_in_holes && crate::ct1::active().min_hole_area == 0.0);
        let parts = vec![part("Plate", Shape::PlateHole, 900.0, 900.0, 1), part("Tab", Shape::Rectangle, 60.0, 60.0, 40)];
        let r = nest(&parts, &spec(3));
        let plate = r.sheets[0].iter().find(|p| p.part == 0).copied().unwrap();
        assert!(r.sheets[0].iter().any(|p| p.part == 1 && plate.contains([p.x, p.y]) && plate.contains([p.x + p.w, p.y + p.h])));
        check_no_overlap(&parts, &r, &spec(3));
        assert!((area(&[[0.0, 0.0], [10.0, 0.0], [10.0, 5.0], [0.0, 5.0]]) - 50.0).abs() < 1e-9);
    }

    #[test]
    fn a_shredded_cutout_takes_no_parts() {
        // HD10: the shred lines would cut a part nested in the hole, so
        // the hole counts as solid; by hand too.
        let mut plate = part("Plate", Shape::PlateHole, 900.0, 900.0, 1);
        plate.tech = Some(PartTech { shred: Shred { auto: true, ..Shred::default() }, ..crate::cnc::auto_tech() });
        let parts = vec![plate, part("Tab", Shape::Rectangle, 60.0, 60.0, 40)];
        let r = nest(&parts, &spec(3));
        let at = r.sheets[0].iter().find(|p| p.part == 0).copied().unwrap();
        assert!(!r.sheets.iter().flatten().any(|p| p.part == 1 && at.contains([p.x, p.y]) && at.contains([p.x + p.w, p.y + p.h])), "no tab in the shredded hole");
        check_no_overlap(&parts, &r, &spec(3));
        let tab = Placed { part: 1, x: at.x + 420.0, y: at.y + 420.0, w: 60.0, h: 60.0, turns: 0, mirror: false, spin: Default::default() };
        assert!(clash_exact(&parts, &tab, &at, 5.0), "a tab put in the hole by hand clashes");
        let plain = vec![part("Plate", Shape::PlateHole, 900.0, 900.0, 1), parts[1].clone()];
        assert!(!clash_exact(&plain, &tab, &at, 5.0), "without shredding it sits in the hole");
    }

    #[test]
    fn every_level_nests_the_sample_without_overlaps() {
        let parts = vec![
            part("A", Shape::Rectangle, 400.0, 300.0, 6),
            part("B", Shape::Disc, 250.0, 250.0, 5),
            part("C", Shape::Triangle, 200.0, 160.0, 6),
            part("D", Shape::LBracket, 220.0, 180.0, 4),
            part("E", Shape::Flange, 300.0, 300.0, 2),
        ];
        for lv in 1..=5 {
            let sp = spec(lv);
            let r = nest(&parts, &sp);
            let n: usize = r.sheets.iter().map(|s| s.len()).sum();
            assert_eq!(n, 23, "level {lv}");
            assert_eq!(r.tried, LEVELS[lv as usize - 1].methods);
            check_no_overlap(&parts, &r, &sp);
        }
    }

    // The original's rules R3 and R5, kept here: the rebuild's nester only
    // turns by quarters.

    /// Special rotations (rule R3): mode 0 never,
    /// 1 always, otherwise only for angles that aren't 0/90/180/270 within `tol`.
    fn special_rotation_possible(mode: u8, angle: f64, tol: f64) -> bool {
        match mode {
            0 => false,
            1 => true,
            _ => [0.0, 90.0, 180.0, 270.0].iter().all(|q| (angle - q).abs() > tol),
        }
    }

    /// Nesting corner after the sheet axes are turned (rule R5): `rot` 1/2/3 = 90/180/270°, corner as (right?, top?).
    fn corner_after_axes(rot: u8, corner: (bool, bool)) -> (bool, bool) {
        let (x, y) = corner;
        match rot {
            1 => match (x, y) {
                (false, false) => (true, false),
                (false, true) => (false, false),
                (true, false) => (true, true),
                (true, true) => (false, true),
            },
            2 => (!x, !y),
            3 => match (x, y) {
                (false, false) => (false, true),
                (false, true) => (true, true),
                (true, false) => (false, false),
                (true, true) => (true, false),
            },
            _ => (x, y),
        }
    }

    #[test]
    fn original_angle_rules() {
        assert_eq!(norm_angle(370.0), 10.0);
        assert_eq!(norm_angle(-90.0), 270.0);
        assert!(!special_rotation_possible(0, 30.0, 0.01));
        assert!(special_rotation_possible(1, 90.0, 0.01));
        assert!(special_rotation_possible(2, 30.0, 0.01) && !special_rotation_possible(2, 180.0, 0.01));
        assert_eq!(corner_after_axes(1, (false, false)), (true, false));
        assert_eq!(corner_after_axes(2, (false, false)), (true, true));
        assert_eq!(corner_after_axes(3, (true, true)), (true, false));
    }

    #[test]
    fn special_texts_fill_in_the_part_data() {
        let p = part("BRK-12", Shape::Rectangle, 100.0, 50.0, 7);
        let t = PartText { text: "#REF/#QTY #NUM".into(), at: [0.0, 0.0], height: 5.0, angle: 0.0, curve: 0.0, kind: TextKind::Special };
        assert_eq!(t.resolved(&p, "Mild steel", 3.0, 4), "BRK-12/7 4");
        let m = PartText { kind: TextKind::Mark, ..t.clone() };
        assert_eq!(m.resolved(&p, "Mild steel", 3.0, 4), "#REF/#QTY #NUM");
        assert!(TextKind::Mark.machined() && TextKind::Special.machined() && !TextKind::Note.machined());
    }
}

/// The true-shape strip nester (bands.rs) in shop terms.
#[cfg(test)]
mod band_tests {
    use super::*;

    fn part(name: &str, shape: Shape, w: f64, h: f64, qty: u32) -> Part {
        Part { name: name.into(), shape, w, h, qty, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }
    }
    fn spec(w: f64, h: f64, level: u8) -> SheetSpec {
        SheetSpec { w, h, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] }
    }
    /// Every pair keeps the gap by the exact contour test, and every part stays
    /// inside the margins.
    fn assert_clean(parts: &[Part], r: &NestResult, sp: &SheetSpec) {
        for s in &r.sheets {
            for (i, a) in s.iter().enumerate() {
                assert!(sp.fits(a), "{a:?} crosses the margin");
                for b in &s[i + 1..] {
                    assert!(!clash_exact(parts, a, b, sp.gap - 1e-6), "{a:?} and {b:?} closer than the gap");
                }
            }
        }
    }

    #[test]
    fn a_small_l_tucks_into_a_big_ls_notch() {
        // The big L's notch is 180 × 180; nothing fits above it on this sheet.
        let parts = vec![part("Big L", Shape::LBracket, 300.0, 300.0, 1), part("Small L", Shape::LBracket, 150.0, 150.0, 1)];
        let sp = spec(1000.0, 400.0, 1);
        let r = nest(&parts, &sp);
        assert_eq!(r.sheets.len(), 1);
        let big = r.sheets[0].iter().find(|p| p.part == 0).copied().unwrap();
        let small = r.sheets[0].iter().find(|p| p.part == 1).copied().unwrap();
        // It tucks into the notch (its box overlaps the big L's box, it doesn't go
        // beside it); turned 180° its own notch may even hook round the upright.
        let overlap = small.x < big.x + big.w && big.x < small.x + small.w && small.y < big.y + big.h && big.y < small.y + small.h;
        assert!(overlap && small.x + small.w <= big.x + big.w, "the small L sits in the big one's notch: {big:?} {small:?}");
        assert_clean(&parts, &r, &sp);
    }

    #[test]
    fn a_small_part_drops_into_a_big_parts_hole() {
        // Plate 300 with a 120 hole; a 50 square would also fit right of the plate,
        // but the hole is further left, so the first fit from the left is the hole.
        let parts = vec![part("Plate", Shape::PlateHole, 300.0, 300.0, 1), part("Tab", Shape::Rectangle, 50.0, 50.0, 1)];
        let sp = spec(400.0, 320.0, 1);
        let r = nest(&parts, &sp);
        assert_eq!(r.sheets.len(), 1);
        let plate = r.sheets[0].iter().find(|p| p.part == 0).copied().unwrap();
        let tab = r.sheets[0].iter().find(|p| p.part == 1).copied().unwrap();
        let hole = &placed_shape(&parts, &plate).1[0];
        let corners = [[tab.x, tab.y], [tab.x + tab.w, tab.y], [tab.x, tab.y + tab.h], [tab.x + tab.w, tab.y + tab.h]];
        assert!(corners.iter().all(|&c| point_in_poly(hole, c)), "the tab is in the hole: {tab:?}");
        assert_clean(&parts, &r, &sp);
    }

    #[test]
    fn no_two_parts_come_closer_than_the_gap_at_any_level() {
        let parts = vec![
            part("Plate", Shape::PlateHole, 260.0, 260.0, 2),
            part("L", Shape::LBracket, 180.0, 140.0, 5),
            part("Gusset", Shape::Triangle, 150.0, 110.0, 6),
            part("Disc", Shape::Disc, 120.0, 120.0, 7),
            part("Flange", Shape::Flange, 160.0, 120.0, 3),
            part("Slot", Shape::SlottedPlate, 140.0, 60.0, 4),
            part("Tab", Shape::Rectangle, 40.0, 30.0, 12),
        ];
        let need: usize = parts.iter().map(|p| p.qty as usize).sum();
        for lv in [1u8, 4] {
            let sp = spec(1200.0, 700.0, lv);
            let r = nest(&parts, &sp);
            assert_eq!(r.sheets.iter().map(|s| s.len()).sum::<usize>(), need, "level {lv}");
            assert_clean(&parts, &r, &sp);
        }
    }

    #[test]
    fn parts_reach_the_margin_but_never_cross_it() {
        // B078 on: the usable area grows by half the gap, so the first part's real
        // edge sits on the margin, not half a gap inside it.
        let parts = vec![part("Tab", Shape::Rectangle, 90.0, 70.0, 40)];
        let sp = SheetSpec { margin: 12.0, ..spec(600.0, 400.0, 1) };
        let r = nest(&parts, &sp);
        assert_clean(&parts, &r, &sp);
        let all: Vec<&Placed> = r.sheets.iter().flatten().collect();
        assert!(all.iter().any(|p| (p.x - sp.margin).abs() < 0.2 && (p.y - sp.margin).abs() < 0.2), "a part in the corner at the margin");
        assert!(all.iter().all(|p| p.x >= sp.margin - 1e-6 && p.y >= sp.margin - 1e-6));
    }

    #[test]
    fn horizontal_nesting_is_vertical_turned_on_its_side() {
        let parts = vec![part("A", Shape::Rectangle, 300.0, 100.0, 3), part("B", Shape::Rectangle, 150.0, 120.0, 4), part("C", Shape::Rectangle, 80.0, 80.0, 5)];
        let left: Vec<u32> = parts.iter().map(|p| p.qty).collect();
        let (sv, sh) = (spec(1000.0, 600.0, 1), spec(600.0, 1000.0, 1));
        let v = Engine::new(&parts, &sv, &LEVELS[0]).fill(&Method { code: 0, dir: NestDir::Vertical, modules: false, regular: false }, &left);
        let h = Engine::new(&parts, &sh, &LEVELS[0]).fill(&Method { code: 0, dir: NestDir::Horizontal, modules: false, regular: false }, &left);
        assert_eq!(v.placed.len(), 12);
        let key = |p: &Placed| (p.part, (p.x * 1e3).round() as i64, (p.y * 1e3).round() as i64, (p.w * 1e3).round() as i64);
        let mut a: Vec<_> = v.placed.iter().map(key).collect();
        let mut b: Vec<_> = h.placed.iter().map(|p| key(&Placed { x: p.y, y: p.x, w: p.h, h: p.w, ..*p })).collect();
        a.sort();
        b.sort();
        assert_eq!(a, b);
        // Rows fill from the bottom instead of columns from the left.
        assert!(h.placed.iter().map(|p| p.y + p.h).fold(0.0, f64::max) < 1000.0 - 5.0);
    }

    #[test]
    fn methods_follow_the_level_and_cost_rules() {
        // Level 1 tries cost rules 1–4; level 5 tries rules 1–9 in both directions.
        let m1 = methods_for(&LEVELS[0]);
        assert_eq!(m1.iter().map(|m| m.code).collect::<Vec<_>>(), vec![0, 1, 2, 3]);
        let m5 = methods_for(&LEVELS[4]);
        assert_eq!(m5.len(), 18);
        assert!(m5.iter().filter(|m| m.dir == NestDir::Horizontal).count() == 9 && m5.last().unwrap().code == 8);
        // Rule 1: the centre of gravity's X; rule 7: the mean of X and Y.
        assert_eq!(spot_cost(0, 10.0, 20.0, (5.0, 6.0), (10.0, 12.0), 1000.0, 500.0), (15.0, None));
        assert_eq!(spot_cost(1, 10.0, 20.0, (5.0, 6.0), (10.0, 12.0), 1000.0, 500.0), (15.0, Some(26.0)));
        assert_eq!(spot_cost(7, 10.0, 20.0, (5.0, 6.0), (10.0, 12.0), 1000.0, 500.0).0, 20.5);
        // No CT1 strip width: the rebuild's default; A003 is not used (A020 = 0).
        assert!(LEVELS.iter().all(|l| !l.own_band && band_width(l) == BAND_DEFAULT));
    }
}

/// Release-mode measurement of the sample job (the app's demo parts on its
/// default 2000 × 1000 sheet): `cargo test --release nesting_bench -- --ignored --nocapture`.
#[cfg(test)]
mod nesting_bench {
    use super::*;

    fn sample() -> Vec<Part> {
        let p = |name: &str, shape, w, h, qty| Part { name: String::from(name), shape, w, h, qty, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] };
        let mut v = vec![
            p("810", Shape::Strip, 980.0, 60.0, 4),
            p("1210", Shape::Strip, 1440.0, 60.0, 4),
            p("Square", Shape::Rectangle, 190.0, 190.0, 2),
            p("Square hole", Shape::PlateHole, 190.0, 190.0, 2),
            p("Ring", Shape::Disc, 200.0, 200.0, 8),
            p("Bracket", Shape::LBracket, 150.0, 120.0, 12),
            p("Gusset", Shape::Triangle, 120.0, 120.0, 14),
            p("Clip", Shape::Flange, 110.0, 70.0, 16),
            p("Angle", Shape::LBracket, 60.0, 45.0, 40),
        ];
        if let Some((g, _)) = crate::dxf::read(crate::dxf::SAMPLE_DXF).ok().and_then(|d| crate::dxf::build(&d, &crate::dxf::sample_roles()).ok()) {
            let mut q = p("Plate-R60 (DXF)", Shape::Custom, g.w, g.h, 3);
            q.custom = Some(std::sync::Arc::new(g));
            v.push(q);
        }
        v
    }

    #[test]
    #[ignore]
    fn sample_job_sheets_and_utilisation() {
        let parts = sample();
        let net: f64 = parts.iter().map(|p| p.net_area() * p.qty as f64).sum();
        let need: u32 = parts.iter().map(|p| p.qty).sum();
        for lv in [1u8, 3, 5] {
            let spec = SheetSpec { w: 2000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: lv, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
            let t = std::time::Instant::now();
            let mut r = nest(&parts, &spec);
            let t_nest = t.elapsed();
            for s in r.sheets.iter_mut() {
                compact_contours(&parts, s, &spec);
            }
            let t_all = t.elapsed();
            let placed: usize = r.sheets.iter().map(|s| s.len()).sum();
            // The last sheet counts up to its farthest part along X (columns) or
            // along Y (rows), whichever leaves the bigger remnant.
            let (mx, my) = r.sheets.last().map_or((0.0, 0.0), |s| (s.iter().map(|p| p.x + p.w).fold(0.0, f64::max), s.iter().map(|p| p.y + p.h).fold(0.0, f64::max)));
            let last = (mx * spec.h).min(my * spec.w);
            let used = (r.sheets.len().saturating_sub(1)) as f64 * spec.w * spec.h + last;
            println!(
                "level {lv}: {placed}/{need} parts, {} sheet(s), last sheet used to X {mx:.0} / Y {my:.0} ({:.0}% of it), utilisation {:.1}% of the sheets, {:.1}% of the used area; nest {:.0} ms (+compaction {:.0} ms); method {}",
                r.sheets.len(),
                100.0 * last / (spec.w * spec.h),
                100.0 * net / (r.sheets.len() as f64 * spec.w * spec.h),
                100.0 * net / used.max(1.0),
                t_nest.as_secs_f64() * 1e3,
                (t_all - t_nest).as_secs_f64() * 1e3,
                r.method
            );
        }
    }
}

#[cfg(test)]
mod readable_text_tests {
    use super::*;

    #[test]
    fn text_angle_snap_follows_the_original() {
        assert_eq!(snap_text_angle(47.0, 0.0), 47.0);
        assert_eq!(snap_text_angle(47.0, 90.0), 90.0);
        assert_eq!(snap_text_angle(181.0, 360.0), 0.0);
        assert_eq!(snap_text_angle(181.0, 359.9), 0.0);
        assert_eq!(snap_text_angle(350.0, 45.0), 0.0);
    }

    #[test]
    fn marking_text_turns_with_its_part_and_is_never_mirrored() {
        // TX4: the text lands on the sheet where it was put on the part.
        let t = PartText { text: "TA".into(), at: [20.0, 10.0], height: 12.0, angle: 0.0, curve: 0.0, kind: TextKind::Mark };
        let box_of = |st: &[Vec<P>]| {
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            for p in st.iter().flatten() {
                for i in 0..2 {
                    lo[i] = lo[i].min(p[i]);
                    hi[i] = hi[i].max(p[i]);
                }
            }
            (lo, hi)
        };
        for (turns, mirror) in [(0u8, false), (1, false), (2, false), (3, false), (3, true), (0, true)] {
            let (w, h) = if turns % 2 == 1 { (60.0, 100.0) } else { (100.0, 60.0) };
            let pl = Placed { part: 0, x: 500.0, y: 300.0, w, h, turns, mirror, spin: Default::default() };
            let st = t.sheet_strokes("TA", &pl, TEXT_ANGLE_STEP);
            // The T's top bar runs the way the part's own baseline now runs.
            let (a0, a1) = (pl.map([20.0, 10.0]), pl.map([30.0, 10.0]));
            let dir = [(a1[0] - a0[0]) / 10.0, (a1[1] - a0[1]) / 10.0];
            let bar = &st[0];
            let along = [bar[1][0] - bar[0][0], bar[1][1] - bar[0][1]];
            let len = along[0].hypot(along[1]);
            assert!((along[0] / len - dir[0]).abs() < 1e-6 && (along[1] / len - dir[1]).abs() < 1e-6, "turns {turns} mirror {mirror}: {bar:?}");
            // The A comes after the T along it (reads forwards, not mirrored).
            let (tp, ap) = (st[0][0], st.last().unwrap()[0]);
            assert!((ap[0] - tp[0]) * dir[0] + (ap[1] - tp[1]) * dir[1] > 0.0);
            // Its box on the sheet is its box on the part, moved with the part.
            let mapped: Vec<Vec<P>> = t.strokes("TA").into_iter().map(|s| s.into_iter().map(|p| pl.map(p)).collect()).collect();
            let (a, b) = (box_of(&st), box_of(&mapped));
            assert!((0..2).all(|i| (a.0[i] - b.0[i]).abs() < 1e-6 && (a.1[i] - b.1[i]).abs() < 1e-6), "turns {turns} mirror {mirror}: {a:?} vs {b:?}");
        }
    }
}

/// The quicker ways of the nesting engine against the plain ones: the same
/// parts must land in the same places, to the last bit.
#[cfg(test)]
mod same_nest_tests {
    use super::geo_demo::Rng;
    use super::*;

    impl Rng {
        /// A whole number of mm in [lo, hi].
        fn mm(&mut self, lo: f64, hi: f64) -> f64 {
            self.f(lo, hi).round()
        }
    }

    /// Run `f` with engines working the plain way.
    fn plainly<T>(f: impl FnOnce() -> T) -> T {
        PLAIN.set(true);
        let r = f();
        PLAIN.set(false);
        r
    }

    /// A result with every number as its exact bits.
    #[allow(clippy::type_complexity)]
    fn exact(r: &NestResult) -> (Vec<Vec<(usize, [u64; 4], u8, bool, Spin)>>, Vec<SheetFormat>, String, usize) {
        let sheets = r.sheets.iter().map(|s| s.iter().map(|p| (p.part, [p.x.to_bits(), p.y.to_bits(), p.w.to_bits(), p.h.to_bits()], p.turns, p.mirror, p.spin)).collect()).collect();
        (sheets, r.formats.clone(), r.method.clone(), r.tried)
    }

    /// A made-up job: a handful of DEMO parts of the built-in shapes, some
    /// that may not turn or may be mirrored, on a small sheet.
    fn job(r: &mut Rng, level: u8) -> (Vec<Part>, SheetSpec) {
        let shapes = [Shape::Rectangle, Shape::LBracket, Shape::Disc, Shape::Flange, Shape::Triangle, Shape::Strip, Shape::PlateHole, Shape::SlottedPlate, Shape::Rectangle, Shape::Triangle];
        let n = 2 + r.below(5);
        let parts = (0..n)
            .map(|i| {
                let shape = r.pick(&shapes);
                let (w, h) = if shape == Shape::Strip { (r.mm(150.0, 420.0), r.mm(25.0, 60.0)) } else { (r.mm(30.0, 240.0), r.mm(30.0, 200.0)) };
                let most = if r.below(4) == 0 { 60 } else { 14 };
                let mut p = Part { name: format!("DEMO-{i}"), shape, w, h, qty: 1 + r.below(most) as u32, rotate: r.below(5) > 0, color: i, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] };
                match r.below(6) {
                    0 => p.rots.mirrored = [true; 4],
                    1 => p.rots.plain = [true, false, false, false],
                    2 => p.rots.grain = true,
                    _ => {}
                }
                p
            })
            .collect();
        let spec = SheetSpec { w: r.mm(500.0, 1300.0), h: r.mm(350.0, 800.0), margin: r.pick(&[0.0, 5.0, 10.0, 12.5]), gap: r.pick(&[0.0, 2.0, 5.0, 5.0, 8.5]), material: 0, thickness: 3.0, level, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        (parts, spec)
    }

    /// A made-up machine: its strip width, the smallest hole left open and
    /// whether parts may reach the sheet's edge.
    fn machine(r: &mut Rng) -> crate::ct1::ForNow {
        let mut t = crate::ct1::active();
        t.band_width = r.pick(&[0.0, 0.0, 14.0, 8.0, 21.5]);
        t.min_hole_area = r.pick(&[0.0, 0.0, 1500.0]);
        t.fit_border = r.below(4) > 0;
        crate::ct1::use_for_now(t)
    }

    /// The sheets to nest on: the job's size, or a remnant and stock sizes
    /// before it.
    fn formats(r: &mut Rng, sp: &SheetSpec) -> Vec<FormatSlot> {
        let own = FormatSlot { format: SheetFormat::rect(sp.w, sp.h), qty: None, open: false };
        match r.below(4) {
            0 => {
                // An L-shaped remnant, then a smaller stock size, two of it.
                let (w, h) = (sp.w * 0.8, sp.h);
                let l = crate::stock::Outline { outer: vec![[0.0, 0.0], [w, 0.0], [w, h], [w * 0.55, h], [w * 0.55, h * 0.45], [0.0, h * 0.45]], holes: vec![] };
                let rem = SheetFormat { w, h, outline: Some(l), stock_ref: "DEMO-REM".into(), remnant: true, ..Default::default() };
                vec![FormatSlot { format: rem, qty: Some(1), open: false }, FormatSlot { format: SheetFormat::rect(sp.w * 0.7, sp.h * 0.8), qty: Some(2), open: false }, own]
            }
            1 => vec![FormatSlot { format: SheetFormat::rect(sp.h, sp.w * 0.6), qty: Some(1), open: false }, own],
            _ => vec![own],
        }
    }

    #[test]
    fn full_scan_costs_never_fall_as_a_spot_moves_right_or_up() {
        // The search gives a spot up as soon as its cost can't replace the
        // best: that needs every full-scan rule to rise (or stay) with X and
        // with Y, in the computer's rounded arithmetic too, and to give a
        // second key always or never.
        let mut r = Rng(0x5eed_0010);
        for code in FULL_SCAN {
            for _ in 0..40 {
                let (l, w) = (r.mm(100.0, 6000.0), r.mm(100.0, 3000.0));
                let (cg, size) = ((r.mm(0.0, 4000.0) / 7.0, r.mm(0.0, 3000.0) / 7.0), (r.mm(1.0, 900.0) / 3.0, r.mm(1.0, 700.0) / 3.0));
                let (x0, y0) = (r.below(60_000) as i32, r.below(30_000) as i32);
                let at = |px: i32, py: i32| spot_cost(code, px as f64 / crate::bands::UNITS, py as f64 / crate::bands::UNITS, cg, size, l, w);
                let two_keys = at(0, 0).1.is_some();
                for a in 0..300 {
                    let b = r.below(60_000) as i32;
                    // One strip unit on, and a made-up jump on, along X and along Y.
                    for (px, py, qx, qy) in [(x0 + a, b, x0 + a + 1, b), (b, y0 + a, b, y0 + a + 1), (x0 + a, b, x0 + a + 1 + r.below(5000) as i32, b), (b, y0 + a, b, y0 + a + 1 + r.below(5000) as i32)] {
                        let (lo, hi) = (at(px, py), at(qx, qy));
                        assert!(lo.0 <= hi.0, "rule {code}: {lo:?} at ({px}, {py}) but {hi:?} at ({qx}, {qy})");
                        assert_eq!(hi.1.is_some(), two_keys, "rule {code}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_quick_nester_places_every_part_where_the_plain_one_does() {
        let mut r = Rng(0x5eed_0011);
        let (mut placed, mut sheets, mut modules) = (0, 0, 0);
        for n in 0..40 {
            let level = 1 + (n % 5) as u8;
            let _machine = machine(&mut r);
            let (parts, sp) = job(&mut r, level);
            let plan = formats(&mut r, &sp);
            let combo = (r.below(4) == 0).then_some(0.6);
            let equal = r.below(4) == 0;
            let quick = nest_plan_opt(&parts, &sp, &plan, combo, equal);
            let plain = plainly(|| nest_plan_opt(&parts, &sp, &plan, combo, equal));
            assert_eq!(exact(&quick), exact(&plain), "job {n}, level {level}: {parts:?} {sp:?}");
            placed += quick.sheets.iter().map(|s| s.len()).sum::<usize>();
            sheets += quick.sheets.len();
            modules += quick.method.matches("modules").count() + quick.method.matches("regular").count();
        }
        assert!(placed > 1500 && sheets > 80 && modules > 20, "{placed} parts on {sheets} sheets, {modules} block methods won");
    }

    #[test]
    fn a_kept_block_is_the_block_built_afresh() {
        // The blocks of one engine over several sheets, formats and both
        // directions: each kept profile equals the one built from scratch.
        let mut r = Rng(0x5eed_0012);
        let mut seen = 0;
        for n in 0..12 {
            let _machine = machine(&mut r);
            let (parts, sp) = job(&mut r, 4);
            let mut eng = Engine::new(&parts, &sp, sp.nest_level());
            let mut left: Vec<u32> = parts.iter().map(|p| p.qty * 3).collect();
            for round in 0..4 {
                // Another sheet size, fewer parts left: other blocks.
                let f = SheetFormat::rect(sp.w * (1.0 - 0.15 * round as f64), sp.h * (0.6 + 0.1 * round as f64));
                eng.set_format(&f, &sp);
                for m in [Method { code: 0, dir: NestDir::Vertical, modules: true, regular: true }, Method { code: 0, dir: NestDir::Horizontal, modules: true, regular: false }, Method { code: 0, dir: NestDir::Horizontal, modules: false, regular: true }] {
                    eng.kinds(&m, &left);
                }
                for q in left.iter_mut() {
                    *q = q.saturating_sub(1 + r.below(4) as u32);
                }
            }
            let kept: Vec<((bool, Vec<u64>), Orients)> = eng.modules.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            eng.plain = true;
            for ((swap, key), orients) in kept {
                let fresh = eng.module_orients(&orients[0].0, swap);
                assert_eq!(item_key(&orients[0].0, swap), (swap, key), "job {n}: a block is kept under its own item");
                assert_eq!(fresh.len(), orients.len(), "job {n}");
                for ((fi, fp), (ki, kp)) in fresh.iter().zip(orients.iter()) {
                    assert_eq!(item_key(fi, swap), item_key(ki, swap), "job {n}");
                    assert!(fp.strips == kp.strips && fp.sx == kp.sx && fp.sy == kp.sy && fp.cg.0.to_bits() == kp.cg.0.to_bits() && fp.cg.1.to_bits() == kp.cg.1.to_bits() && fp.grow.to_bits() == kp.grow.to_bits(), "job {n}");
                }
                seen += 1;
            }
        }
        assert!(seen > 60, "{seen} blocks kept");
    }

    #[test]
    fn one_nester_gives_the_same_sheets_as_a_new_one_for_every_nest() {
        let mut r = Rng(0x5eed_0013);
        let mut nests = 0;
        for n in 0..10 {
            let level = 2 + (n % 4) as u8;
            let _machine = machine(&mut r);
            let (parts, sp) = job(&mut r, level);
            let mut nester = Nester::new(&parts, &sp);
            for round in 0..5 {
                // Other quantities, another sheet size; now and then another
                // gap or level, which nothing kept holds for.
                let qty: Vec<u32> = parts.iter().map(|p| r.below(p.qty as usize + 2) as u32).collect();
                let mut sp2 = SheetSpec { w: sp.w * r.pick(&[1.0, 0.8, 0.55]), ..sp.clone() };
                match r.below(6) {
                    0 => sp2.gap += 1.5,
                    1 => sp2.level = 1 + (level % 5),
                    _ => {}
                }
                let plan = formats(&mut r, &sp2);
                let combo = (r.below(3) == 0).then_some(0.6);
                let got = nester.plan(&qty, &sp2, &plan, combo, round % 2 == 1);
                let mut asked = parts.clone();
                for (p, &q) in asked.iter_mut().zip(&qty) {
                    p.qty = q;
                }
                let want = plainly(|| nest_plan_opt(&asked, &sp2, &plan, combo, round % 2 == 1));
                assert_eq!(exact(&got), exact(&want), "job {n}, nest {round}: {asked:?} {sp2:?}");
                nests += 1;
            }
        }
        assert_eq!(nests, 50);
    }

    #[test]
    fn grouped_nesting_is_the_same_with_one_nester_and_one_zone_sheet() {
        let mut r = Rng(0x5eed_0014);
        let mut shared = 0;
        for n in 0..14 {
            let level = 1 + (n % 5) as u8;
            let _machine = machine(&mut r);
            let (mut parts, sp) = job(&mut r, level);
            let groups = 2 + r.below(3);
            for (i, p) in parts.iter_mut().enumerate() {
                p.group = format!("Order {}", if i < groups { i } else { r.below(groups) });
            }
            let zone_gap = r.pick(&[0.0, 20.0, 45.0]);
            let got = nest_grouped(&parts, &sp, zone_gap);
            let want = plainly(|| nest_grouped_reference(&parts, &sp, zone_gap));
            assert_eq!(exact(&got), exact(&want), "job {n}, level {level}: {parts:?} {sp:?}");
            // A sheet holding parts of more than one group was filled zone by zone.
            shared += got.sheets.iter().filter(|s| s.iter().any(|p| parts[p.part].group != parts[s[0].part].group)).count();
        }
        assert!(shared > 6, "{shared} sheets shared by groups");
    }

    /// Run `f` with the methods of each sheet on `n` threads.
    fn on_threads<T>(n: usize, f: impl FnOnce() -> T) -> T {
        THREADS.set(Some(n));
        let r = f();
        THREADS.set(None);
        r
    }

    #[test]
    fn methods_side_by_side_give_the_same_sheets_as_one_after_another() {
        // The test's own machine is set on this thread only, so a helper
        // thread reading it would nest with other strips and fail here.
        let mut r = Rng(0x5eed_0015);
        let (mut placed, mut won_late) = (0, 0);
        for n in 0..48 {
            let level = 1 + (n % 5) as u8;
            let _machine = machine(&mut r);
            let (parts, sp) = job(&mut r, level);
            let plan = formats(&mut r, &sp);
            let combo = (r.below(4) == 0).then_some(0.6);
            let equal = r.below(4) == 0;
            let one = on_threads(1, || nest_plan_opt(&parts, &sp, &plan, combo, equal));
            for threads in [2, 3, 8] {
                let many = on_threads(threads, || nest_plan_opt(&parts, &sp, &plan, combo, equal));
                assert_eq!(exact(&many), exact(&one), "job {n}, level {level}, {threads} threads: {parts:?} {sp:?}");
            }
            if n % 6 == 0 {
                let plain = plainly(|| on_threads(4, || nest_plan_opt(&parts, &sp, &plan, combo, equal)));
                assert_eq!(exact(&plain), exact(&one), "job {n}, the plain way on 4 threads");
            }
            placed += one.sheets.iter().map(|s| s.len()).sum::<usize>();
            // A method other than the first won a sheet.
            won_late += usize::from(one.method.split("; ").any(|m| !m.contains("method 1 (")));
        }
        assert!(placed > 1500 && won_late > 20, "{placed} parts placed, {won_late} nests won by a later method");
    }

    #[test]
    fn one_nester_and_grouped_nests_are_the_same_on_several_threads() {
        let mut r = Rng(0x5eed_0016);
        for n in 0..10 {
            let level = 2 + (n % 4) as u8;
            let _machine = machine(&mut r);
            let (mut parts, sp) = job(&mut r, level);
            let qtys: Vec<Vec<u32>> = (0..4).map(|_| parts.iter().map(|p| r.below(p.qty as usize + 2) as u32).collect()).collect();
            let plan = formats(&mut r, &sp);
            let run = |threads: usize| {
                on_threads(threads, || {
                    let mut nester = Nester::new(&parts, &sp);
                    qtys.iter().enumerate().map(|(k, q)| exact(&nester.plan(q, &sp, &plan, (k == 1).then_some(0.6), k == 2))).collect::<Vec<_>>()
                })
            };
            assert_eq!(run(4), run(1), "job {n}: {parts:?} {sp:?}");
            for (i, p) in parts.iter_mut().enumerate() {
                p.group = format!("Order {}", i % 2);
            }
            let zone_gap = r.pick(&[0.0, 20.0]);
            let one = on_threads(1, || nest_grouped(&parts, &sp, zone_gap));
            let many = on_threads(3, || nest_grouped(&parts, &sp, zone_gap));
            assert_eq!(exact(&many), exact(&one), "job {n}, grouped");
        }
    }

    #[test]
    fn block_turns_worked_out_side_by_side_are_the_same_as_one_by_one() {
        let mut r = Rng(0x5eed_0018);
        let mut big_blocks = 0;
        for n in 0..12 {
            let _machine = machine(&mut r);
            let (parts, sp) = job(&mut r, 3 + (n % 3) as u8);
            let left: Vec<u32> = parts.iter().map(|p| p.qty * 3).collect();
            let blocks = |threads: usize| {
                on_threads(threads, || {
                    let mut eng = Engine::new(&parts, &sp, sp.nest_level());
                    eng.set_format(&SheetFormat::rect(sp.w, sp.h), &sp);
                    for m in methods_for(sp.nest_level()) {
                        eng.kinds(&m, &left);
                    }
                    let mut all: Vec<_> = eng.modules.iter().map(|(k, v)| (k.clone(), v.iter().map(|(it, p)| (item_key(it, k.0), p.strips.clone(), p.sx, p.sy, p.cg.0.to_bits(), p.cg.1.to_bits(), p.grow.to_bits())).collect::<Vec<_>>())).collect();
                    all.sort_by(|a, b| a.0.cmp(&b.0));
                    all
                })
            };
            let one = blocks(1);
            assert_eq!(blocks(4), one, "job {n}");
            big_blocks += one.iter().filter(|(k, _)| (k.1.len() - 2) / 6 >= BLOCK_SIDE_BY_SIDE).count();
        }
        assert!(big_blocks > 20, "{big_blocks} blocks of several parts");
    }

    #[test]
    fn sheets_compacted_side_by_side_are_the_sheets_compacted_one_by_one() {
        let mut r = Rng(0x5eed_0017);
        let mut sheets_seen = 0;
        for n in 0..16 {
            let level = 1 + (n % 5) as u8;
            let (parts, sp) = job(&mut r, level);
            let mut nested = on_threads(1, || nest(&parts, &sp)).sheets;
            // Now and then a sheet of another size, and a part spun by a free angle.
            if let Some(p) = nested.last_mut().and_then(|s| s.first_mut()) {
                if r.below(3) == 0 {
                    p.spin = Spin { deg: 7.5, dx: 1.25, dy: -0.5 };
                }
            }
            let specs: Vec<SheetSpec> = nested.iter().map(|_| SheetSpec { w: sp.w * r.pick(&[1.0, 1.0, 0.9]), ..sp.clone() }).collect();
            let mut one = nested.clone();
            for (s, spec) in one.iter_mut().zip(&specs) {
                compact_contours(&parts, s, spec);
            }
            for threads in [1, 3, 8] {
                let mut many = nested.clone();
                on_threads(threads, || compact_sheets(&parts, many.iter_mut().zip(&specs).map(|(s, spec)| (s, spec.clone())).collect()));
                let bits = |v: &Vec<Vec<Placed>>| v.iter().map(|s| s.iter().map(|p| (p.part, [p.x.to_bits(), p.y.to_bits(), p.w.to_bits(), p.h.to_bits()], p.turns, p.mirror, p.spin)).collect::<Vec<_>>()).collect::<Vec<_>>();
                assert_eq!(bits(&many), bits(&one), "job {n}, {threads} threads");
            }
            sheets_seen += one.len();
        }
        assert!(sheets_seen > 30, "{sheets_seen} sheets compacted");
    }

    #[test]
    fn the_thread_count_is_the_cores_but_never_more_than_the_methods() {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        assert_eq!(workers(11), cores.min(11));
        assert_eq!(workers(1), 1);
        assert_eq!(on_threads(1, || workers(18)), 1);
        assert_eq!(on_threads(8, || workers(5)), 5);
    }
}

/// Made-up sheets of parts with many outline points, holes, round parts and
/// parts turned, mirrored and at free angles, for the tests that hold the
/// quicker geometry to the plain one.
#[cfg(test)]
pub(crate) mod geo_demo {
    use super::*;

    /// Made-up numbers, the same on every run.
    pub struct Rng(pub u64);

    impl Rng {
        pub fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
        }
        pub fn below(&mut self, n: usize) -> usize {
            (self.next() >> 33) as usize % n.max(1)
        }
        pub fn pick<T: Copy>(&mut self, of: &[T]) -> T {
            of[self.below(of.len())]
        }
        /// Any number in [lo, hi).
        pub fn f(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    /// A closed ring of `n` points round (cx, cy): a circle, a toothed wheel
    /// or a jagged blob; sometimes on a 0.5 mm grid, so many corners share a
    /// coordinate with other corners and edges run along the axes.
    pub fn ring(r: &mut Rng, n: usize, cx: f64, cy: f64, rad: f64) -> Vec<P> {
        let kind = r.below(4);
        let teeth = 3.0 + r.below(20) as f64;
        let grid = r.below(3) == 0;
        let mut v: Vec<P> = (0..n)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / n as f64;
                let m = match kind {
                    0 => 1.0,
                    1 => 1.0 + 0.15 * (a * teeth).sin(),
                    2 => r.f(0.55, 1.0),
                    _ => if k % 2 == 0 { 1.0 } else { 0.6 },
                };
                let p = [cx + rad * m * a.cos(), cy + rad * m * a.sin()];
                if grid { [(p[0] * 2.0).round() / 2.0, (p[1] * 2.0).round() / 2.0] } else { p }
            })
            .collect();
        if n > 4 && r.below(5) == 0 {
            // A corner given twice.
            let k = r.below(n);
            v.insert(k, v[k]);
        }
        v
    }

    pub fn part(name: &str, shape: Shape, w: f64, h: f64, custom: Option<crate::dxf::CustomGeo>) -> Part {
        Part { name: name.into(), shape, w, h, qty: 9, rotate: true, color: 0, tech: None, custom: custom.map(std::sync::Arc::new), rots: Rotations { plain: [true; 4], mirrored: [true; 4], grain: false }, texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }
    }

    /// An imported part from an outline and holes, moved so its box starts at 0, 0.
    pub fn custom(name: &str, outline: Vec<P>, holes: Vec<Vec<P>>) -> Part {
        let b = bbox_of(&outline);
        let m = |v: &Vec<P>| v.iter().map(|q| [q[0] - b[0], q[1] - b[1]]).collect::<Vec<P>>();
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        let g = crate::dxf::CustomGeo { outline: m(&outline), holes: holes.iter().map(m).collect(), fills: vec![], hole_fills: vec![], marks: vec![], texts: vec![], w, h, contours: vec![], hand_order: vec![], program_leads: vec![], program_ends: vec![], program_corners: vec![], program_end_joints: vec![], program_origin: None, program_splits: vec![], program_plain_ends: vec![], program_joints: vec![] };
        part(name, Shape::Custom, w, h, Some(g))
    }

    /// Parts of every kind: many-point wheels with holes, a many-point round
    /// part, a ring with a big hole (parts sit in it), built-in shapes.
    pub fn parts(r: &mut Rng) -> Vec<Part> {
        let mut v = vec![];
        for k in 0..3 {
            let n = r.pick(&[60, 200, 480, 1000]);
            let rad = r.f(30.0, 120.0);
            let holes = (0..r.below(4)).map(|h| ring(r, 12 + 8 * h, rad * 1.2 + rad * 0.3 * (h as f64 - 1.5), rad * 1.2, rad * 0.08)).collect();
            v.push(custom(&format!("W{k}"), ring(r, n, rad * 1.2, rad * 1.2, rad), holes));
        }
        let rad = r.f(20.0, 60.0);
        let n = r.pick(&[64, 128, 400]);
        v.push(custom("ROUND", (0..n).map(|k| { let a = std::f64::consts::TAU * k as f64 / n as f64; [rad + rad * a.cos(), rad + rad * a.sin()] }).collect(), vec![]));
        let big = r.f(120.0, 200.0);
        let circ = |n: usize, c: f64, rr: f64| (0..n).map(|k| { let a = std::f64::consts::TAU * k as f64 / n as f64; [c + rr * a.cos(), c + rr * a.sin()] }).collect::<Vec<P>>();
        v.push(custom("RING", circ(300, big, big), vec![circ(200, big, big * 0.7)]));
        v.push(part("FL", Shape::Flange, r.f(40.0, 160.0), r.f(40.0, 160.0), None));
        v.push(part("PH", Shape::PlateHole, r.f(60.0, 200.0), r.f(60.0, 200.0), None));
        v.push(part("LB", Shape::LBracket, r.f(40.0, 160.0), r.f(40.0, 160.0), None));
        v.push(part("DI", Shape::Disc, r.f(20.0, 90.0), r.f(20.0, 90.0), None));
        v.push(part("TR", Shape::Triangle, r.f(30.0, 150.0), r.f(30.0, 150.0), None));
        v.push(part("SQ", Shape::Rectangle, r.f(8.0, 30.0), r.f(8.0, 30.0), None));
        v.push(part("NONE", Shape::Custom, 40.0, 30.0, None));
        v
    }

    pub fn spec(r: &mut Rng) -> SheetSpec {
        SheetSpec { w: 3000.0, h: 1500.0, margin: r.pick(&[0.0, 5.0, 10.0]), gap: r.pick(&[0.0, 2.0, 5.0, 6.35, 12.5]), material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] }
    }

    /// Part `k` at (x, y): plain, turned, mirrored or at a free angle.
    pub fn placed(r: &mut Rng, parts: &[Part], k: usize, x: f64, y: f64) -> Placed {
        let angle = match r.below(6) {
            0 => r.f(1.0, 359.0),
            n => (n % 4) as f64 * 90.0,
        };
        let o = oriented(&parts[k], k, angle, r.below(3) == 0);
        Placed { x, y, ..o }
    }

    /// A sheet of parts on a loose grid: some touch or sit closer than the
    /// gap, small parts sometimes sit in the ring's hole.
    pub fn sheet(r: &mut Rng, parts: &[Part], sp: &SheetSpec, n: usize) -> Vec<Placed> {
        let mut v: Vec<Placed> = vec![];
        let mut x = sp.margin;
        let mut y = sp.margin;
        let mut row = 0.0f64;
        for _ in 0..n {
            let k = r.below(parts.len());
            let mut p = placed(r, parts, k, x, y);
            if x + p.w > sp.w - sp.margin {
                x = sp.margin;
                y += row + r.pick(&[0.0, sp.gap, sp.gap + 3.0, 20.0]);
                row = 0.0;
                p.x = x;
            }
            p.y = y;
            if p.y + p.h > sp.h - sp.margin {
                break;
            }
            let ring_part = parts[p.part].name == "RING";
            v.push(p);
            if ring_part && r.below(2) == 0 {
                // A small part in the ring's hole.
                let sq = parts.iter().position(|q| q.name == "SQ").expect("square");
                let c = placed_pivot(&parts[p.part], &p);
                v.push(Placed { x: c[0] + r.f(-20.0, 20.0), y: c[1] + r.f(-20.0, 20.0), ..placed(r, parts, sq, 0.0, 0.0) });
            }
            x += p.w + r.pick(&[0.0, sp.gap, sp.gap * 0.5, sp.gap + 4.0, 30.0]);
            row = row.max(p.h);
        }
        v
    }
}

/// The quicker geometry (edges looked up by where they lie, outlines kept for
/// an operation, edge pairs left out where they cannot count) against the
/// plain searches: the same answers to the last bit.
#[cfg(test)]
mod same_geometry_tests {
    use super::geo_demo::*;
    use super::*;

    fn bits(o: Option<f64>) -> Option<u64> {
        o.map(f64::to_bits)
    }

    const AXES: [P; 6] = [[-1.0, 0.0], [1.0, 0.0], [0.0, -1.0], [0.0, 1.0], [1.0, -0.0], [-0.0, -1.0]];

    /// Two rings, the second somewhere near the first: overlapping, touching,
    /// level with it, in its hole or far off.
    fn ring_pair(r: &mut Rng) -> (Vec<P>, Vec<P>) {
        let sizes = [1, 3, 4, 8, 17, 40, 120, 300, 700];
        let (na, nb) = (r.pick(&sizes), r.pick(&sizes));
        let ra = r.pick(&[5.0, 50.0, 400.0, 3000.0]);
        let rb = r.pick(&[5.0, 50.0, 400.0, 3000.0]);
        let a = ring(r, na, 0.0, 0.0, ra);
        let (dx, dy) = match r.below(5) {
            0 => (r.f(-1.0, 1.0) * (ra + rb), r.f(-1.0, 1.0) * (ra + rb)),
            1 => (ra + rb + r.f(-1.0, 1.0), 0.0),
            2 => (0.0, ra + rb + r.pick(&[0.0, 0.5, 5.0])),
            3 => (r.f(-0.3, 0.3) * ra, r.f(-0.3, 0.3) * ra),
            _ => ((r.f(-3.0, 3.0) * (ra + rb)).round(), (r.f(-3.0, 3.0) * (ra + rb)).round()),
        };
        (a, ring(r, nb, dx, dy, rb))
    }

    #[test]
    fn contact_along_an_axis_is_the_plain_search_to_the_bit() {
        let mut r = Rng(0x5eed_c0de);
        let mut hits = 0;
        for _ in 0..1500 {
            let (a, b) = ring_pair(&mut r);
            for u in AXES {
                let want = bits(contact_along_all(&a, &b, u));
                assert_eq!(bits(contact_along(&a, &b, u)), want, "{u:?} {} {}", a.len(), b.len());
                let k = if u[1] == 0.0 { 1 } else { 0 };
                assert_eq!(bits(contact_along_axis(&a, &b, u, k)), want);
                hits += want.is_some() as usize;
            }
        }
        assert!(hits > 1200, "{hits}");
        // Long edges (well over 1000 mm) meeting a corner near their ends.
        for k in 0..2000 {
            let len = r.pick(&[1500.0, 3000.0, 12000.0]);
            let a = vec![[0.0, 0.0], [len, r.f(-1.0, 1.0)], [len, 40.0], [0.0, 40.0 + r.f(-1.0, 1.0)]];
            let y = if k % 2 == 0 { r.pick(&[-1e-7, 0.0, 1e-9, 40.0, 40.0 + 1e-8]) } else { r.f(-0.01, 0.01) };
            let b = vec![[len + 5.0, y], [len + 50.0, y], [len + 50.0, y + 10.0], [len + 5.0, y + 10.0], [len + 2.0, y + 5.0], [len + 7.0, y + 3.0], [len + 4.0, y + 1.0], [len + 9.0, y + 6.0], [len + 3.0, y + 7.0]];
            for u in AXES {
                let k = if u[1] == 0.0 { 1 } else { 0 };
                assert_eq!(bits(contact_along_axis(&a, &b, u, k)), bits(contact_along_all(&a, &b, u)));
                assert_eq!(bits(contact_along_axis(&b, &a, u, k)), bits(contact_along_all(&b, &a, u)));
            }
        }
    }

    #[test]
    fn contours_within_is_the_plain_search() {
        let mut r = Rng(0xbead_5eed);
        let mut yes = 0;
        for _ in 0..1500 {
            let (a, b) = ring_pair(&mut r);
            for gap in [-1.0, 0.0, 1e-6, 0.5, 5.0, 12.5, 200.0] {
                let want = contours_within_all(&a, &b, gap);
                assert_eq!(contours_within(&a, &b, gap), want, "{gap} {} {}", a.len(), b.len());
                assert_eq!(contours_within(&b, &a, gap), contours_within_all(&b, &a, gap));
                yes += want as usize;
            }
        }
        assert!(yes > 900, "{yes}");
        // One point (a lead-in) against a long contour.
        for _ in 0..500 {
            let b = ring(&mut r, 2000, 0.0, 0.0, 100.0);
            let p = [r.f(-110.0, 110.0), r.f(-110.0, 110.0)];
            let p = if r.below(2) == 0 { b[r.below(b.len())] } else { p };
            assert_eq!(contours_within(&[p], &b, 1e-6), contours_within_all(&[p], &b, 1e-6));
        }
    }

    #[test]
    fn the_pair_search_test_is_the_plain_one() {
        let mut r = Rng(0x0a11_0ff5);
        let mut yes = 0;
        let mut cases = 0;
        for _ in 0..50 {
            let n = r.pick(&[3, 8, 30, 72, 240, 500]);
            let rad = r.f(10.0, 300.0);
            let a = ring(&mut r, n, rad, rad, rad);
            let bx = bbox_of(&a);
            let (w, h) = (bx[2] - bx[0], bx[3] - bx[1]);
            for gap in [0.0, 5.0, 12.5] {
                for k in [-8, -3, 0, 2, 8] {
                    let dy = k as f64 * h / 8.0;
                    // The copy turned a half turn, slid in from the right step by step.
                    let step = (w.max(h) / 160.0).max(0.5);
                    let mut dx = w + gap;
                    while dx >= -w {
                        let b: Vec<P> = a.iter().map(|q| [dx + w - (q[0] - bx[0]) + bx[0], dy + h - (q[1] - bx[1]) + bx[1]]).collect();
                        let want = too_close_all(&a, &b, gap);
                        assert_eq!(too_close(&a, &b, gap), want, "{n} {gap} {dx} {dy}");
                        yes += want as usize;
                        cases += 1;
                        if want && r.below(3) != 0 {
                            break;
                        }
                        dx -= step * r.pick(&[1.0, 3.0, 7.0]);
                    }
                }
            }
        }
        assert!(yes > 300 && cases > 5000, "{yes} {cases}");
        for _ in 0..1000 {
            let (a, b) = ring_pair(&mut r);
            if a.is_empty() || b.is_empty() {
                continue;
            }
            for gap in [0.0, 5.0] {
                assert_eq!(too_close(&a, &b, gap), too_close_all(&a, &b, gap));
            }
        }
        // Far-apart edges on one slanted line.
        for k in 0..400 {
            let s = r.f(0.1, 3.0);
            let line = |t: f64| [t, t * s + 0.1 * k as f64];
            let a: Vec<P> = (0..40).map(|i| if i < 20 { line(i as f64) } else { [39.0 - i as f64, -50.0 - i as f64] }).collect();
            let b: Vec<P> = (0..40).map(|i| if i < 20 { line(500.0 + i as f64) } else { [539.0 - i as f64, 900.0 + i as f64] }).collect();
            assert_eq!(too_close(&a, &b, 5.0), too_close_all(&a, &b, 5.0));
        }
    }

    #[test]
    fn a_pair_module_is_the_one_the_plain_test_finds() {
        let mut r = Rng(0x9a17_0001);
        let mut found = 0;
        for _ in 0..3 {
            let parts = geo_demo::parts(&mut r);
            for i in 0..parts.len() {
                if parts[i].geometry().outline.len() > 240 {
                    continue;
                }
                for (gap, mirrored) in [(0.0, false), (5.0, true), (12.5, false)] {
                    let quick = pair_module(&parts, i, gap, mirrored, 0.0);
                    let plain = pair_module_reference(&parts, i, gap, mirrored, 0.0);
                    assert_eq!(format!("{quick:?}"), format!("{plain:?}"), "{}", parts[i].name);
                    found += quick.is_some() as usize;
                }
            }
        }
        assert!(found > 5, "{found}");
    }

    /// `pair_module` with the plain edge test.
    fn pair_module_reference(parts: &[Part], i: usize, gap: f64, mirrored: bool, min_eff: f64) -> Option<Item> {
        let p = &parts[i];
        if !turn_allowed(p, 0, false) || !turn_allowed(p, 2, mirrored) {
            return None;
        }
        let (w, h) = p.bbox();
        let net = p.net_area();
        let single_eff = net / (w * h).max(1e-9);
        let outline = p.geometry().outline;
        if outline.len() < 3 {
            return None;
        }
        let a_pl = Placed { part: i, x: 0.0, y: 0.0, w, h, turns: 0, mirror: false, spin: Default::default() };
        let a: Vec<P> = outline.iter().map(|&q| a_pl.map(q)).collect();
        let mut best: Option<(f64, f64, f64)> = None;
        let step = (w.max(h) / 160.0).max(0.5);
        for k in -8i32..=8 {
            let dy = k as f64 * h / 8.0;
            let mut dx = w + gap;
            let mut last_ok = None;
            while dx >= -w {
                let b_pl = Placed { part: i, x: dx, y: dy, w, h, turns: 2, mirror: mirrored, spin: Default::default() };
                let b: Vec<P> = outline.iter().map(|&q| b_pl.map(q)).collect();
                if too_close_all(&a, &b, gap) {
                    break;
                }
                last_ok = Some(dx);
                dx -= step;
            }
            if let Some(dx) = last_ok {
                let (x0, x1) = (dx.min(0.0), (dx + w).max(w));
                let (y0, y1) = (dy.min(0.0), (dy + h).max(h));
                let eff = 2.0 * net / ((x1 - x0) * (y1 - y0));
                if best.is_none_or(|b| eff > b.0 + 1e-9) {
                    best = Some((eff, dx, dy));
                }
            }
        }
        let (eff, dx, dy) = best?;
        if eff < min_eff || eff <= single_eff + 0.02 {
            return None;
        }
        let (ox, oy) = (dx.min(0.0), dy.min(0.0));
        let (x1, y1) = ((dx + w).max(w), (dy + h).max(h));
        Some(Item {
            w: x1 - ox,
            h: y1 - oy,
            members: vec![
                Member { part: i, dx: -ox, dy: -oy, w, h, turns: 0, mirror: false },
                Member { part: i, dx: dx - ox, dy: dy - oy, w, h, turns: 2, mirror: mirrored },
            ],
        })
    }

    #[test]
    fn round_tests_and_sheet_outlines_read_in_place_are_the_same() {
        let mut r = Rng(0xc1c1_e5e5);
        let mut round = 0;
        for _ in 0..40 {
            let mut parts = geo_demo::parts(&mut r);
            // Near-circles either side of the tolerance.
            for n in [8, 15, 16, 17, 64, 300] {
                let j = r.pick(&[0.0, 0.001, 0.004, 0.006, 0.02]);
                let pts: Vec<P> = (0..n).map(|k| { let a = std::f64::consts::TAU * k as f64 / n as f64; let m = 1.0 + if k % 2 == 0 { j } else { -j }; [50.0 + 50.0 * m * a.cos(), 50.0 + 50.0 * m * a.sin()] }).collect();
                parts.push(custom("C", pts, vec![]));
            }
            for (k, p) in parts.iter().enumerate() {
                let want = part_circle_reference(p).map(|(c, rr)| (c.map(f64::to_bits), rr.to_bits()));
                assert_eq!(part_circle(p).map(|(c, rr)| (c.map(f64::to_bits), rr.to_bits())), want, "{}", p.name);
                round += want.is_some() as usize;
                for _ in 0..4 {
                    let (x, y) = (r.f(0.0, 2000.0), r.f(0.0, 1000.0));
                    let pl = placed(&mut r, &parts, k, x, y);
                    let (o, h) = placed_shape(&parts, &pl);
                    let (o2, h2) = placed_shape_reference(&parts, &pl);
                    let flat = |v: &[P]| v.iter().flat_map(|q| q.map(f64::to_bits)).collect::<Vec<u64>>();
                    assert_eq!(flat(&o), flat(&o2));
                    assert_eq!(flat(&placed_outline(&parts, &pl)), flat(&o2));
                    assert_eq!(h.len(), h2.len());
                    for (a, b) in h.iter().zip(&h2) {
                        assert_eq!(flat(a), flat(b));
                    }
                }
            }
        }
        assert!(round > 80, "{round}");
    }

    #[test]
    fn kept_outlines_follow_a_part_that_moves() {
        let mut r = Rng(0x00de_c0de);
        let flat = |s: &PlacedShape| s.0.iter().chain(s.1.iter().flatten()).flat_map(|q| q.map(f64::to_bits)).collect::<Vec<u64>>();
        for _ in 0..20 {
            let parts = geo_demo::parts(&mut r);
            let sp = geo_demo::spec(&mut r);
            let mut sheet = geo_demo::sheet(&mut r, &parts, &sp, 60);
            let mut memo = ShapeMemo::new(&parts);
            for step in 0..400 {
                let k = r.below(sheet.len());
                let o = sheet[k];
                assert_eq!(flat(memo.shape(k, &o)), flat(&placed_shape_reference(&parts, &o)));
                // Every kind of change: moved, moved by nothing (to -0.0),
                // turned, mirrored, another part, another angle.
                let n = &mut sheet[k];
                match step % 6 {
                    0 => n.x += r.f(-5.0, 5.0),
                    1 => {
                        n.x = if n.x == 0.0 { -0.0 } else { n.x };
                        n.y -= 1e-9;
                    }
                    2 => n.turns = (n.turns + 1) % 4,
                    3 => n.mirror = !n.mirror,
                    4 => n.part = r.below(parts.len()),
                    _ => n.spin.deg += 0.5,
                }
                let o = sheet[k];
                assert_eq!(flat(memo.shape(k, &o)), flat(&placed_shape_reference(&parts, &o)));
                let j = r.below(sheet.len());
                let gap = sp.gap - 1e-6;
                let mut mv = memo.moving(o);
                let (a, b) = (sheet[k], sheet[j]);
                assert_eq!(memo.clash(&mut mv, j, &b, gap), clash_exact_reference(&parts, &a, &b, gap));
                assert_eq!(clash_exact(&parts, &a, &b, gap), clash_exact_reference(&parts, &a, &b, gap));
            }
        }
    }

    #[test]
    fn slides_and_compaction_are_the_plain_ones_to_the_bit() {
        let mut r = Rng(0x51_1de5);
        let mut moved = 0;
        for round in 0..6 {
            let parts = geo_demo::parts(&mut r);
            let sp = geo_demo::spec(&mut r);
            let sheet = geo_demo::sheet(&mut r, &parts, &sp, if round < 1 { 120 } else { 40 });
            for i in 0..sheet.len() {
                if r.below(3) != 0 {
                    continue;
                }
                for u in [[-1.0, 0.0], [1.0, 0.0], [0.0, -1.0], [0.0, 1.0]] {
                    for limit in [f64::MAX, 3.0, 25.0] {
                        let a = free_slide(&parts, &sheet, i, sheet[i], u, &sp, limit);
                        let b = free_slide_reference(&parts, &sheet, i, sheet[i], u, &sp, limit);
                        assert_eq!(a.to_bits(), b.to_bits(), "{i} {u:?} {limit}");
                        moved += (a > 0.0) as usize;
                    }
                }
                // A part being dropped, not on the sheet yet.
                let (k, x, y) = (r.below(parts.len()), r.f(0.0, 2500.0), r.f(0.0, 1200.0));
                let c = placed(&mut r, &parts, k, x, y);
                let a = free_slide(&parts, &sheet, usize::MAX, c, [-1.0, 0.0], &sp, 40.0);
                assert_eq!(a.to_bits(), free_slide_reference(&parts, &sheet, usize::MAX, c, [-1.0, 0.0], &sp, 40.0).to_bits());
            }
            let (mut s1, mut s2) = (sheet.clone(), sheet.clone());
            let m1 = compact_contours(&parts, &mut s1, &sp);
            let m2 = compact_contours_reference(&parts, &mut s2, &sp);
            assert_eq!(m1.to_bits(), m2.to_bits());
            assert_eq!(format!("{s1:?}"), format!("{s2:?}"));
        }
        assert!(moved > 100, "{moved}");
    }
}
