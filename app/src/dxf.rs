//! Import and export of part drawings as ASCII DXF.
//!
//! Rules taken from the original (see MECHANICS.md, "DXF"):
//! - joining tolerance 0.01 mm and arc smoothness 0.1 mm
//!   (DF4);
//! - every drawing object is looked up by its **layer** and given a machining
//!   role; the default role (code 13) is a normal cut contour, other layers can
//!   be marking or left out (DF5).
//!
//! Reads lines, arcs, circles, polylines (with bulges, old and new style),
//! ellipses, splines, texts and block inserts, each in its own plane, from model
//! space (`formats::dxfread`, the same geometry step as DWG). Cut pieces are
//! joined end-to-end into closed loops (gaps up to 0.5 mm closed, and an
//! outline's one gap up to 3 mm with a note, IM14); the largest
//! loop is the outer contour and the loops inside it are holes. Units are
//! millimetres.

use crate::nest::{area, P};
use std::collections::BTreeMap;

/// Joining tolerance in mm (original default 0.01).
pub const JOIN_TOL: f64 = 0.01;
/// Largest gap between an arc and its straight segments, in mm (original default 0.1).
pub const ARC_CHORD_ERR: f64 = 0.1;
/// Fewest straight segments for a full circle, however small (DX2), so a small
/// hole stays round and its arcs can be written as arcs. 24 keeps every bend
/// at 15° or less, under `nest::ELEMENT_CORNER_DEG`, so a small hole or corner
/// radius is one circle or arc, not a run of short lines.
pub const ARC_MIN_SEGMENTS: f64 = 24.0;
/// Most outline edges the hole tests of one drawing may look at.
const HOLE_WORK: usize = 200_000_000;

/// Gaps up to this size (mm) left after joining are closed with a straight piece
/// ("close contours", on by default with 0.5 mm in every importer, IM8).
pub const CLOSE_TOL: f64 = 0.5;
/// IM14: the widest single gap (mm) closed when it is all that keeps the
/// outline open; the import notes name it.
pub const OUTLINE_GAP_MAX: f64 = 3.0;

/// A part shape read from a drawing, moved so its bounding box starts at 0,0.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CustomGeo {
    pub outline: Vec<P>,
    pub holes: Vec<Vec<P>>,
    /// Triangles filling the outline (for drawing concave shapes).
    pub fills: Vec<Vec<P>>,
    /// Triangles filling each hole.
    pub hole_fills: Vec<Vec<P>>,
    /// Marking lines (from layers set to "Mark"), not cut through.
    pub marks: Vec<Vec<P>>,
    /// Texts from the drawing (TEXT/MTEXT), in part coordinates.
    pub texts: Vec<crate::nest::PartText>,
    pub w: f64,
    pub h: f64,
    /// Every contour of the drawing with its state, in contour-number order:
    /// the closed contours inside the outline (holes), the outline, then the
    /// open lines (CS1). `outline`, `holes`, `marks` and the fills are made
    /// from it (`apply_states`). Parts saved before contour states have none;
    /// their outline, holes and marks stay exactly as saved.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contours: Vec<Contour>,
    /// The cut order set by hand (CO3): the contours (numbers from 0, as
    /// `contours` numbers them) each command added, command by command, in
    /// the order added. The part cuts them first, the outline always last,
    /// and the rest in the automatic order (`engine::cutorder`). Empty: no
    /// order set by hand, as in every part saved before it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hand_order: Vec<Vec<usize>>,
    /// The lead-in each cut had in the machine program the part was opened
    /// from (AL18), found by where its contour starts. Empty: the tables
    /// give every lead, as for a drawing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub program_leads: Vec<ProgramLead>,
    /// Where that program ended one move and began the next (BL83), so its
    /// arcs are written back as it had them. Empty for a drawing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub program_ends: Vec<P>,
    /// Which of those ends the program marked as sharp corners (`CORNER`,
    /// BL28), so they are marked again where the angle, read from points it
    /// rounded, can't tell. Empty for a drawing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub program_corners: Vec<P>,
    /// Where the contours start that the program gave the automatic end
    /// micro-joint (`LASTLINE(1,…)`, BL68); its other contours had none
    /// (BL90). Empty for a drawing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub program_end_joints: Vec<P>,
    /// Where the zero of the subprogram it came from sits on the part, and
    /// the lowest-left point of what that subprogram cut (as BL77 measures
    /// it), when it made only this part: a copy written again at its own turn
    /// is called from that zero while its cut still starts there (BL93). None
    /// for a drawing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program_origin: Option<[P; 2]>,
    /// Where the program it came from switched compensation off inside a
    /// marking stroke's first straight (BL78): it worked those points out
    /// before rounding, so they are kept as written. Empty for a drawing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub program_splits: Vec<P>,
    /// Where the program it came from ended a marking stroke on a plain
    /// move rather than a LASTLINE (BL95): the stroke ends that way again.
    /// Empty for a drawing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub program_plain_ends: Vec<P>,
    /// The micro-joints the program it came from left in its contours
    /// (BL96): each gap and where the head pierced again after it, so the
    /// contour is cut with the same gaps when it is written again. Empty for
    /// a drawing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub program_joints: Vec<ProgramJoint>,
}

/// The lead-in one cut had in the machine program its part was opened from
/// (AL18): where the contour starts, where the head pierced, and the arc the
/// lead ran into the contour on, if any: where it began, its centre and
/// whether it turned anticlockwise. A pierce on the start itself is a cut the
/// program made with no lead-in.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProgramLead {
    pub at: P,
    pub pierce: P,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc: Option<(P, P, bool)>,
    /// How far the cut ran on past where it started (its overlap, mm; AL19).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub overlap: f64,
    /// The move it left the contour on after that (its lead-out; AL19).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<ProgramLeadOut>,
    /// The lead-out's second move, when it has two (an arc, then a straight).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out_end: Option<ProgramLeadOut>,
}

/// One move of a program's lead-out (AL19): where it began (the end of the
/// overlap, the contour's start, or the move before), where it ended, and its arc's centre and
/// whether it turned anticlockwise, when it is an arc.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProgramLeadOut {
    pub from: P,
    pub to: P,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc: Option<(P, bool)>,
}

/// A micro-joint a program left in a contour (BL96): the uncut gap from
/// where one piece stopped (`from`) to where the next went on (`to`), along
/// the contour, and where the head pierced again for it: at `to` itself for
/// a plain gap, else in the scrap, a straight lead-in to `to`.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProgramJoint {
    pub from: P,
    pub to: P,
    pub pierce: P,
    /// Where the piece before the gap ended in the scrap, its straight
    /// lead-out running there from `from`; none for a cut that stopped at the
    /// gap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<P>,
}

impl ProgramJoint {
    /// Moved by `f` (a turn, a shift, an edge moved), each point on its own.
    pub fn map(self, f: impl Fn(P) -> P) -> ProgramJoint {
        ProgramJoint { from: f(self.from), to: f(self.to), pierce: f(self.pierce), out: self.out.map(f) }
    }

    /// Whether it restarts with a lead-in of its own (not on the gap's end).
    pub fn has_lead(&self) -> bool {
        (self.pierce[0] - self.to[0]).hypot(self.pierce[1] - self.to[1]) > 1e-3
    }
}

impl ProgramLeadOut {
    /// Its path from where it began, an arc in short straights.
    pub fn path(&self) -> Vec<P> {
        let mut v = vec![self.from];
        match self.arc {
            Some((c, ccw)) => v.extend(crate::progimport::arc_points(self.from, self.to, c, ccw)),
            None => v.push(self.to),
        }
        v
    }
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

impl ProgramLead {
    /// The radius of its arc into the contour; 0 = straight in.
    pub fn radius(&self) -> f64 {
        self.arc.map_or(0.0, |(a, c, _)| (a[0] - c[0]).hypot(a[1] - c[1]))
    }
}

/// What happens to one contour of a part (CS1, `GLOSSARY.md`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ContourState {
    /// Cut through the sheet.
    #[default]
    Cut,
    /// Marked on the surface, not cut through.
    Mark,
    /// Kept on the part and shown, never machined.
    NoCut,
    /// A no-cut line where the part is bent later, shown in its own colour.
    BendLine,
    /// Not on the part at all.
    LeaveOut,
}

impl ContourState {
    pub const ALL: [ContourState; 5] = [ContourState::Cut, ContourState::Mark, ContourState::NoCut, ContourState::BendLine, ContourState::LeaveOut];
    /// The word on screen.
    pub fn label(self) -> &'static str {
        match self {
            ContourState::Cut => "Cut",
            ContourState::Mark => "Mark",
            ContourState::NoCut => "No cut",
            ContourState::BendLine => "Bend line",
            ContourState::LeaveOut => "Leave out",
        }
    }
    /// The agents' word (as saved in the job file).
    pub fn key(self) -> &'static str {
        match self {
            ContourState::Cut => "cut",
            ContourState::Mark => "mark",
            ContourState::NoCut => "no-cut",
            ContourState::BendLine => "bend-line",
            ContourState::LeaveOut => "leave-out",
        }
    }
    /// Shown on the part and the sheet, but never cut, marked, pierced or
    /// timed (CS3).
    pub fn shown_only(self) -> bool {
        matches!(self, ContourState::NoCut | ContourState::BendLine)
    }
}

/// One contour of a part as drawn, with its state (CS1). A closed contour
/// doesn't repeat its first point.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Contour {
    pub pts: Vec<P>,
    pub closed: bool,
    pub state: ContourState,
    /// The cut quality set on this contour by hand, which wins over the
    /// part's size ranges and quality and the machine's size bands (CQ6).
    /// Only a Cut contour has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<crate::nest::CutQuality>,
}

impl Contour {
    /// A contour in `state` with no quality set by hand.
    pub fn new(pts: Vec<P>, closed: bool, state: ContourState) -> Contour {
        Contour { pts, closed, state, quality: None }
    }

    /// The points to draw or mark along: a closed contour back to its start.
    pub fn path(&self) -> Vec<P> {
        let mut pts = self.pts.clone();
        if self.closed && !pts.is_empty() {
            pts.push(pts[0]);
        }
        pts
    }

    /// Its length: around a closed contour, along an open one.
    pub fn length(&self) -> f64 {
        crate::leads::path_len(&self.path())
    }
}

/// A marking line of a part saved before contour states that closes on
/// itself (its last point back on its first): numbered among the holes.
fn closed_mark(m: &[P]) -> bool {
    m.len() > 3 && close(m[0], m[m.len() - 1], JOIN_TOL)
}

/// Where the outline is in a contour list: the last closed contour (CS1
/// numbering: holes first, the outline, then the open lines).
pub fn outline_index(list: &[Contour]) -> Option<usize> {
    list.iter().rposition(|c| c.closed)
}

/// The contours the part cuts, as their places in `list`, in the order the
/// part's geometry has them: the Cut holes, then the outline (CS3). Element,
/// lead and joint contour numbers count in this order.
pub fn cut_order(list: &[Contour]) -> Vec<usize> {
    let o = outline_index(list);
    let mut v: Vec<usize> = (0..list.len()).filter(|&k| Some(k) != o && list[k].closed && list[k].state == ContourState::Cut).collect();
    v.extend(o);
    v
}

/// The open lines a part cuts through (CS9): its open contours set to Cut,
/// in number order. They aren't in `cut_order`: a sheet cuts each as an open
/// path from one end to the other, at its place in the part's order (CO32).
pub fn open_cuts(list: &[Contour]) -> Vec<usize> {
    (0..list.len()).filter(|&k| !list[k].closed && list[k].state == ContourState::Cut).collect()
}

impl CustomGeo {
    /// The program's lead-in for the contour that starts at `at` (part
    /// coordinates), if the part was opened from a program and that contour
    /// still starts where the program cut it (AL18).
    pub fn program_lead(&self, at: P) -> Option<ProgramLead> {
        self.program_leads.iter().copied().find(|l| (l.at[0] - at[0]).abs() < 1e-4 && (l.at[1] - at[1]).abs() < 1e-4)
    }

    /// Whether the program the part was opened from gave the contour that
    /// starts at `at` (part coordinates) the automatic end micro-joint
    /// (BL90); None for a part from a drawing.
    pub fn program_end_joint(&self, at: P) -> Option<bool> {
        (!self.program_ends.is_empty()).then(|| self.program_end_joints.iter().any(|q| (q[0] - at[0]).abs() < 1e-4 && (q[1] - at[1]).abs() < 1e-4))
    }

    /// The contours in number order (CS1): the part's own list, or for a part
    /// saved before contour states its holes and outline as Cut and its
    /// marking lines as Mark (closed ones among the holes).
    pub fn contour_list(&self) -> Vec<Contour> {
        if !self.contours.is_empty() {
            return self.contours.clone();
        }
        let mut list: Vec<Contour> = self.holes.iter().map(|h| Contour::new(h.clone(), true, ContourState::Cut)).collect();
        list.extend(self.marks.iter().filter(|m| closed_mark(m)).map(|m| Contour::new(m[..m.len() - 1].to_vec(), true, ContourState::Mark)));
        list.push(Contour::new(self.outline.clone(), true, ContourState::Cut));
        list.extend(self.marks.iter().filter(|m| !closed_mark(m)).map(|m| Contour::new(m.clone(), false, ContourState::Mark)));
        list
    }

    /// Each marking line's contour number (its place in `contour_list`), in
    /// the order of `marks`: the Mark contours in number order, or for a part
    /// saved before contour states its closed lines among the holes and its
    /// open ones after the outline, as `contour_list` numbers them.
    pub fn mark_numbers(&self) -> Vec<usize> {
        if !self.contours.is_empty() {
            return (0..self.contours.len()).filter(|&k| self.contours[k].state == ContourState::Mark).collect();
        }
        let closed = self.marks.iter().filter(|m| closed_mark(m)).count();
        let (mut c, mut o) = (self.holes.len(), self.holes.len() + closed + 1);
        let mut out = vec![];
        for m in &self.marks {
            let k = if closed_mark(m) { &mut c } else { &mut o };
            out.push(*k);
            *k += 1;
        }
        out
    }

    /// The open lines it cuts through (CS9), in number order, each with the
    /// quality set on it by hand (CQ6). None for a part saved before contour
    /// states.
    pub fn open_cut_paths(&self) -> Vec<(Vec<P>, Option<crate::nest::CutQuality>)> {
        open_cuts(&self.contours).into_iter().map(|k| (self.contours[k].pts.clone(), self.contours[k].quality)).collect()
    }

    /// The quality set by hand on each contour the part cuts, in the order of
    /// its geometry (holes, then the outline; `cut_order`), `None` where the
    /// part's size ranges, quality or the machine's size bands decide (CQ6).
    /// Empty for a part saved before contour states.
    pub fn cut_qualities(&self) -> Vec<Option<crate::nest::CutQuality>> {
        cut_order(&self.contours).into_iter().map(|k| self.contours[k].quality).collect()
    }

    /// Make the outline, holes, marking lines and fills from the contours'
    /// states (CS3): only Cut contours are cut, Mark contours (open or closed)
    /// become marking lines, the rest are neither. Nothing changes for a part
    /// without a contour list.
    pub fn apply_states(&mut self) {
        let order = cut_order(&self.contours);
        let Some((&o, holes)) = order.split_last() else { return };
        self.outline = self.contours[o].pts.clone();
        self.holes = holes.iter().map(|&k| self.contours[k].pts.clone()).collect();
        self.marks = self.contours.iter().filter(|c| c.state == ContourState::Mark).map(Contour::path).collect();
        self.fills = triangulate(&self.outline);
        self.hole_fills = self.holes.iter().flat_map(|h| triangulate(h)).collect();
    }

    /// The contours drawn but never machined (No cut and Bend line, CS3), in
    /// part coordinates, with their state.
    pub fn shown_only(&self) -> impl Iterator<Item = &Contour> {
        self.contours.iter().filter(|c| c.state.shown_only())
    }
}

/// What a drawing layer becomes (original: layer → machining code; 13 = cut).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayerRole {
    Cut,
    Mark,
    Ignore,
}

impl LayerRole {
    pub const ALL: [LayerRole; 3] = [LayerRole::Cut, LayerRole::Mark, LayerRole::Ignore];
    pub fn label(self) -> &'static str {
        match self {
            LayerRole::Cut => "Cut",
            LayerRole::Mark => "Mark",
            LayerRole::Ignore => "Leave out",
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct ImportReport {
    pub entities: usize,
    pub skipped: Vec<String>,
    /// Open lines left out because they aren't on the part.
    pub open_pieces: usize,
    /// Open lines kept on the part as Bend line or No cut (CS2).
    pub open_kept: usize,
    pub outside_loops: usize,
    /// Gaps between 0.01 and 0.5 mm that were closed (IM8).
    pub gaps_closed: usize,
    /// Objects drawn twice in the same place, left out once (DX4).
    pub duplicates: usize,
    /// Places where lines that ran past each other were split so the
    /// outline closes (BE13).
    pub crossings_split: usize,
    /// Objects the drawing hides or draws as drafting lines, left out (DX3):
    /// (layer row, objects).
    pub hidden_left_out: Vec<(String, usize)>,
    /// IM14: the outline's one gap wider than 0.5 mm that was closed with a
    /// straight line: its two ends, on the part (mm from its lower left).
    pub outline_gap: Option<[P; 2]>,
}

/// An object's colour as the drawing shows it (DX5): its own, its layer's
/// (BYLAYER, the default) or its block insert's (BYBLOCK). `aci` is the
/// AutoCAD colour number (1–255), `rgb` a true colour (0xRRGGBB) when the
/// object has one. Both `None`: the drawing doesn't say (a DWG, a file
/// without a layer table, BYBLOCK outside a block).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Colour {
    pub aci: Option<u8>,
    pub rgb: Option<u32>,
}

impl std::fmt::Display for Colour {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.aci, self.rgb) {
            (_, Some(c)) => write!(f, "rgb:{c:06X}"),
            (Some(a), None) => write!(f, "aci:{a}"),
            (None, None) => write!(f, "unknown"),
        }
    }
}

/// One drawn object, already turned into points.
#[derive(Debug, Clone, Default)]
pub struct Piece {
    pub layer: String,
    pub pts: Vec<P>,
    pub closed: bool,
    /// Its colour (DX5); `Colour::default()` where the reader doesn't keep one.
    pub colour: Colour,
    /// Which object of the file it is (DX6): the DXF's own handle (code 5),
    /// else `#<n>`, its place among the file's objects; an object copied by a
    /// block insert is named through the inserts, `<insert>/<object>`, a
    /// grid copy `<insert>[row,col]/<object>`. Empty where the reader doesn't
    /// name objects.
    pub id: String,
}

/// Objects the reader read but didn't draw (DX7), counted per kind, layer
/// row and colour: annotations (dimensions, hatches, attributes, points…),
/// damaged objects, objects with fewer than two points or a point that
/// isn't a number, and lines of the file that aren't group codes. The
/// import leaves annotations out without a note as before (DW11); a check
/// that must account for every object (`check-part`) reads this list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dropped {
    pub what: String,
    pub layer: String,
    pub colour: Colour,
    pub count: usize,
    /// The first few objects' ids (DX6).
    pub ids: Vec<String>,
}

/// A drawing as read, before layer roles are applied.
#[derive(Debug, Clone, Default)]
pub struct Drawing {
    pub pieces: Vec<Piece>,
    /// Texts: (layer, text, insertion point, height, angle in degrees).
    pub texts: Vec<(String, String, P, f64, f64)>,
    pub report: ImportReport,
    /// Layer rows that start as "Leave out" (DX3), with why: objects on a frozen
    /// or turned-off layer, invisible objects, and objects in a centre, hidden
    /// or other dashed line type ("0 [CENTER]", "HOLES [frozen]"…).
    pub hidden: BTreeMap<String, String>,
    /// Each text's colour and id (DX5, DX6), in the order of `texts`, where
    /// the reader keeps them (DXF); empty otherwise.
    pub text_meta: Vec<(Colour, String)>,
    /// What was read but not drawn (DX7).
    pub dropped: Vec<Dropped>,
}

impl Drawing {
    /// Layer names with how many objects each has, in name order.
    pub fn layers(&self) -> BTreeMap<String, usize> {
        let mut m = BTreeMap::new();
        for p in &self.pieces {
            *m.entry(p.layer.clone()).or_insert(0) += 1;
        }
        for t in &self.texts {
            *m.entry(t.0.clone()).or_insert(0) += 1;
        }
        m
    }

    /// The role a layer row starts with: "Leave out" for what the drawing hides
    /// or draws as drafting lines (DX3), else Cut.
    pub fn default_role(&self, layer: &str) -> LayerRole {
        if self.hidden.contains_key(layer) {
            LayerRole::Ignore
        } else {
            LayerRole::Cut
        }
    }

    /// Whether a layer row holds lines drawn in a dashed or dotted line type
    /// (DX3's `0 [CENTER]` rows; not frozen, off or invisible ones).
    pub fn dashed(&self, layer: &str) -> bool {
        self.hidden.get(layer).is_some_and(|why| why.contains("line type"))
    }
}

/// A layer named like a bend layer ("BEND", "Bend lines", "BENDING"…), CS2.
pub fn bend_layer(layer: &str) -> bool {
    layer.to_ascii_uppercase().contains("BEND")
}

/// The state an open line on a cut layer starts with (CS2): a Bend line when
/// it is dashed, on a bend layer, or straight and running from edge to edge
/// of the part (both ends within `CLOSE_TOL` of the outline); otherwise No
/// cut. Cutting an open line could split the part, so none starts as Cut.
fn open_line_start(pts: &[P], bendish: bool, mut edge: impl FnMut(P) -> bool) -> ContourState {
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
    let straight = len > CLOSE_TOL && pts.iter().all(|&p| (((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])) / len).abs() <= JOIN_TOL);
    if bendish || (straight && edge(a) && edge(b)) {
        ContourState::BendLine
    } else {
        ContourState::NoCut
    }
}

/// A piece's points on a 0.001 mm grid, the same whichever end (or, closed,
/// whichever point) it starts from and whichever way it runs: two objects
/// drawn in the same place have the same key (DX4).
fn piece_key(pts: &[P], closed: bool) -> Vec<(i64, i64)> {
    let q: Vec<(i64, i64)> = pts.iter().map(|p| ((p[0] * 1000.0).round() as i64, (p[1] * 1000.0).round() as i64)).collect();
    let mut q = q;
    if closed && q.len() > 1 && q.first() == q.last() {
        q.pop();
    }
    let forward = |v: &[(i64, i64)]| -> Vec<(i64, i64)> {
        if !closed || v.is_empty() {
            return v.to_vec();
        }
        let k = (0..v.len()).min_by_key(|&i| v[i]).unwrap_or(0);
        v[k..].iter().chain(&v[..k]).copied().collect()
    };
    let a = forward(&q);
    let mut r = q.clone();
    r.reverse();
    let b = forward(&r);
    a.min(b)
}

/// Number of straight segments for an arc so it stays within ARC_CHORD_ERR,
/// and no coarser than ARC_MIN_SEGMENTS to the full turn (DX2).
pub(crate) fn arc_segments(r: f64, sweep: f64) -> usize {
    let fine = std::f64::consts::TAU / ARC_MIN_SEGMENTS;
    let step = if r > ARC_CHORD_ERR { (2.0 * (1.0 - ARC_CHORD_ERR / r).acos()).min(fine) } else { fine };
    ((sweep.abs() / step).ceil() as usize).clamp(2, 720)
}

pub(crate) fn arc_points(c: P, r: f64, a0: f64, sweep: f64) -> Vec<P> {
    crate::formats::dwg::geom::arc_pts([c[0], c[1], 0.0], r, a0, sweep, 1.0).into_iter().map(|p| [p[0], p[1]]).collect()
}

/// Piece ends filed by grid cell (`cell` wide), for finding the pieces whose
/// end lies near a point without looking at every piece. Each cell keeps its
/// entries in number order and skips used-up ones from the front, so even many
/// ends in one cell are found quickly.
pub(crate) struct EndGrid {
    cell: f64,
    map: std::collections::HashMap<(i64, i64), (usize, Vec<usize>)>,
    /// Entries looked at so far (a drawing is held to `JOIN_WORK`).
    work: usize,
}

/// Most piece ends one drawing's joining may look at; past that the drawing is
/// refused whole rather than holding up the window.
pub(crate) const JOIN_WORK: usize = 200_000_000;

/// The message for a drawing whose joining went past `JOIN_WORK`.
pub(crate) fn join_too_complex() -> String {
    "This drawing is too complex to join its lines into contours in reasonable time (very many line ends crowded together). Nothing was imported; simplify the drawing or split it.".into()
}

impl EndGrid {
    pub(crate) fn new(cell: f64) -> Self {
        EndGrid { cell, map: std::collections::HashMap::new(), work: 0 }
    }
    fn key(&self, p: P) -> (i64, i64) {
        ((p[0] / self.cell).floor() as i64, (p[1] / self.cell).floor() as i64)
    }
    /// File entry `k` at `p`; entries must be added in increasing number order.
    pub(crate) fn add(&mut self, p: P, k: usize) {
        if p[0].is_finite() && p[1].is_finite() {
            let key = self.key(p);
            self.map.entry(key).or_default().1.push(k);
        }
    }
    /// Each of the 3 × 3 cells round `p` (none when `p` isn't a number), its
    /// entries from its first `alive` one on: the used-up ones at a cell's
    /// front are skipped for good.
    fn each_cell(&mut self, p: P, alive: &impl Fn(usize) -> bool, mut f: impl FnMut(&[usize])) {
        if !(p[0].is_finite() && p[1].is_finite()) {
            return;
        }
        let (cx, cy) = self.key(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some((start, v)) = self.map.get_mut(&(cx + dx, cy + dy)) {
                    while *start < v.len() && !alive(v[*start]) {
                        *start += 1;
                    }
                    f(&v[*start..]);
                }
            }
        }
    }
    /// The lowest-numbered entry near `p` that is still `alive` and `near`;
    /// refused once the grid has looked at more than `JOIN_WORK` entries.
    pub(crate) fn first(&mut self, p: P, alive: impl Fn(usize) -> bool, near: impl Fn(usize) -> bool) -> Result<Option<usize>, String> {
        let (mut best, mut work): (Option<usize>, usize) = (None, 0);
        self.each_cell(p, &alive, |v| {
            for &k in v {
                if best.is_some_and(|b| k >= b) {
                    break;
                }
                work += 1;
                if alive(k) && near(k) {
                    best = Some(k);
                    break;
                }
            }
        });
        self.work += work;
        if self.work > JOIN_WORK { Err(join_too_complex()) } else { Ok(best) }
    }
    /// The `alive` entry near `p` with the smallest distance `d`; ties go to the
    /// lowest number. Refused as `first` is.
    pub(crate) fn nearest(&mut self, p: P, alive: impl Fn(usize) -> bool, d: impl Fn(usize) -> f64) -> Result<Option<(usize, f64)>, String> {
        let (mut best, mut work): (Option<(usize, f64)>, usize) = (None, 0);
        self.each_cell(p, &alive, |v| {
            for &k in v {
                work += 1;
                if alive(k) {
                    let dk = d(k);
                    if best.is_none_or(|(bk, bd)| dk < bd || (dk == bd && k < bk)) {
                        best = Some((k, dk));
                    }
                }
            }
        });
        self.work += work;
        if self.work > JOIN_WORK { Err(join_too_complex()) } else { Ok(best) }
    }
}

/// Items filed by horizontal band, for quick searches by height: about 8
/// items a band; fewer bands when long items would be filed many times. The
/// filing is counted first and stored only once it fits in 16 entries an
/// item, so a jagged outline can't claim memory on its own.
struct Bands<T> {
    lo: f64,
    band: f64,
    rows: Vec<Vec<T>>,
}

impl<T: Clone> Bands<T> {
    /// File `n` items, item i spanning heights `span(i)` (low, high) and
    /// stored as `item(i)`.
    fn new(n: usize, span: impl Fn(usize) -> (f64, f64), item: impl Fn(usize) -> T) -> Self {
        let (lo, hi) = (0..n).fold((f64::MAX, f64::MIN), |(lo, hi), i| {
            let (y0, y1) = span(i);
            (lo.min(y0), hi.max(y1))
        });
        let h = (hi - lo).max(1e-9);
        let row = |nrows: usize, y: f64| (((y - lo) / (h / nrows as f64)).floor().max(0.0) as usize).min(nrows - 1);
        // Would `nrows` bands file more than the budget? Counting stops once over.
        let over = |nrows: usize| {
            let mut filed = 0usize;
            (0..n).any(|i| {
                let (y0, y1) = span(i);
                filed += row(nrows, y1) - row(nrows, y0) + 1;
                filed > 16 * n
            })
        };
        let mut nrows = (n / 8).clamp(1, 4096);
        while nrows > 1 && over(nrows) {
            nrows = (nrows / 4).max(1);
        }
        let mut rows: Vec<Vec<T>> = vec![vec![]; nrows];
        for i in 0..n {
            let (y0, y1) = span(i);
            for r in rows.iter_mut().take(row(nrows, y1) + 1).skip(row(nrows, y0)) {
                r.push(item(i));
            }
        }
        Bands { lo, band: h / nrows as f64, rows }
    }

    /// The band height `y` is in.
    fn row(&self, y: f64) -> usize {
        (((y - self.lo) / self.band).floor().max(0.0) as usize).min(self.rows.len() - 1)
    }
}

/// A polygon's edges filed by horizontal band, for quick point-in tests.
pub(crate) struct PolyIndex {
    lo: f64,
    band: f64,
    rows: Vec<Vec<(P, P)>>,
    bbox: [f64; 4],
}

impl PolyIndex {
    pub(crate) fn new(poly: &[P]) -> Self {
        let n = poly.len();
        let edge = |i: usize| (poly[i], poly[(i + n - 1) % n]);
        let Bands { lo, band, rows } = Bands::new(
            n,
            |i| {
                let (a, b) = edge(i);
                (a[1].min(b[1]), a[1].max(b[1]))
            },
            edge,
        );
        PolyIndex { lo, band, rows, bbox: crate::nest::bbox_of(poly) }
    }

    /// Whether `p` is inside the polygon (even-odd rule), adding the number of
    /// edges looked at to `work` (so callers can hold a whole drawing's tests
    /// to a budget).
    pub(crate) fn contains_counted(&self, p: P, work: &mut usize) -> bool {
        if self.rows.is_empty() || p[0] < self.bbox[0] || p[0] > self.bbox[2] || p[1] < self.bbox[1] || p[1] > self.bbox[3] {
            return false;
        }
        let r = (((p[1] - self.lo) / self.band).floor().max(0.0) as usize).min(self.rows.len() - 1);
        *work += self.rows[r].len();
        let mut inside = false;
        for &(a, b) in &self.rows[r] {
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
                inside = !inside;
            }
        }
        inside
    }

    /// Whether `p` lies within `tol` of the polygon's edge, adding the edges
    /// looked at to `work`.
    pub(crate) fn near_edge(&self, p: P, tol: f64, work: &mut usize) -> bool {
        if self.rows.is_empty() || p[0] < self.bbox[0] - tol || p[0] > self.bbox[2] + tol || p[1] < self.bbox[1] - tol || p[1] > self.bbox[3] + tol {
            return false;
        }
        let row = |y: f64| (((y - self.lo) / self.band).floor().max(0.0) as usize).min(self.rows.len() - 1);
        (row(p[1] - tol)..=row(p[1] + tol)).any(|r| {
            *work += self.rows[r].len();
            self.rows[r].iter().any(|&(a, b)| crate::nest::seg_point_dist(p, a, b) <= tol)
        })
    }
}

fn close(a: P, b: P, eps: f64) -> bool {
    (a[0] - b[0]).abs() <= eps && (a[1] - b[1]).abs() <= eps
}

pub fn signed_area(poly: &[P]) -> f64 {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

fn cleanup(mut pts: Vec<P>, eps: f64) -> Vec<P> {
    pts.dedup_by(|a, b| close(*a, *b, eps));
    if pts.len() > 1 && close(pts[0], pts[pts.len() - 1], eps) {
        pts.pop();
    }
    pts
}

/// Ear-clipping triangulation of a simple polygon.
pub fn triangulate(poly: &[P]) -> Vec<Vec<P>> {
    // Ear clipping over a linked list of corners. Only corners that turn the
    // wrong way (reflex) can lie inside an ear, so only they are tested; the
    // fills are for drawing only, so a shape that would take too long gets
    // none rather than holding up the import.
    let mut pts: Vec<P> = poly.to_vec();
    if signed_area(&pts) < 0.0 {
        pts.reverse();
    }
    let n = pts.len();
    if n < 3 {
        return vec![];
    }
    let cross = |a: P, b: P, c: P| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let mut prev: Vec<usize> = (0..n).map(|i| (i + n - 1) % n).collect();
    let mut next: Vec<usize> = (0..n).map(|i| (i + 1) % n).collect();
    let mut alive = vec![true; n];
    let mut reflex: Vec<usize> = (0..n).filter(|&i| cross(pts[prev[i]], pts[i], pts[next[i]]) <= 1e-12).collect();
    let mut tris = Vec::with_capacity(n.saturating_sub(2));
    let (mut left, mut i, mut tried, mut work, mut clips) = (n, 0usize, 0usize, 0usize, 0usize);
    const WORK: usize = 20_000_000;
    while left > 3 {
        if tried > left {
            break; // no ear in a whole turn: a damaged shape, stop
        }
        let (a, b, c) = (prev[i], i, next[i]);
        let (pa, pb, pc) = (pts[a], pts[b], pts[c]);
        let mut ear = cross(pa, pb, pc) > 1e-12;
        if ear {
            for &k in &reflex {
                work += 1;
                if !alive[k] || k == a || k == b || k == c {
                    continue;
                }
                let p = pts[k];
                if cross(pa, pb, p) >= 0.0 && cross(pb, pc, p) >= 0.0 && cross(pc, pa, p) >= 0.0 {
                    ear = false;
                    break;
                }
            }
        }
        if work > WORK {
            return vec![];
        }
        if ear {
            tris.push(vec![pa, pb, pc]);
            alive[b] = false;
            next[a] = c;
            prev[c] = a;
            left -= 1;
            tried = 0;
            clips += 1;
            if clips % 64 == 0 {
                reflex.retain(|&k| alive[k]);
            }
            i = a;
        } else {
            i = next[i];
            tried += 1;
        }
    }
    if left == 3 {
        let (a, b) = (i, next[i]);
        tris.push(vec![pts[a], pts[b], pts[next[b]]]);
    }
    tris
}

/// Read every drawable object of a DXF, keeping its layer: lines, arcs, circles,
/// polylines (with bulges), ellipses, splines, texts and block inserts, in each
/// object's own plane, model space only (JOB-20, DX1; the same geometry step as DWG).
pub fn read(text: &str) -> Result<Drawing, String> {
    read_with(text, &crate::formats::dxfread::Options::default())
}

/// `read`, with `unit_mm` for a file that doesn't say its unit (the ERP
/// integration's drawing unit). A file that says its unit is read in it.
pub fn read_in(text: &str, unit_mm: f64) -> Result<Drawing, String> {
    read_with(text, &crate::formats::dxfread::Options { unit_mm, ..Default::default() })
}

/// `read` with the reading choices (paper space, blocks, invisible objects).
pub fn read_with(text: &str, opts: &crate::formats::dxfread::Options) -> Result<Drawing, String> {
    let lines: Vec<&str> = text_lines(text).map(|l| l.trim()).collect();
    let mut pairs: Vec<(i32, &str)> = Vec::with_capacity(lines.len() / 2);
    let mut bad: Vec<String> = vec![];
    let mut nbad = 0;
    let mut i = 0;
    while i + 1 < lines.len() {
        if let Ok(code) = lines[i].parse::<i32>() {
            pairs.push((code, lines[i + 1]));
        } else {
            // DX7: a line where a group code belongs that isn't one: it and
            // the value after it are skipped, and counted.
            nbad += 1;
            if bad.len() < 10 {
                bad.push(format!("line {}", i + 1));
            }
        }
        i += 2;
    }
    let mut d = crate::formats::dxfread::read(&pairs, opts)?;
    if nbad > 0 {
        d.dropped.push(Dropped { what: "lines where a group code belongs that aren't one (skipped with the value after them)".into(), count: nbad, ids: bad, ..Default::default() });
    }
    // A file with no end mark (0 EOF) may have been cut short: what is
    // missing can't be counted.
    if !pairs.iter().any(|p| p.0 == 0 && p.1.eq_ignore_ascii_case("EOF")) {
        d.dropped.push(Dropped { what: "no end mark (0 EOF), so it may be cut short".into(), count: 1, ..Default::default() });
    }
    Ok(d)
}

/// A text file's lines after a UTF-8 byte-order mark, if any: ended by LF
/// or CR LF, or by CR alone in a file with no LF (old Mac line ends, IMP-6).
pub(crate) fn text_lines(text: &str) -> Box<dyn Iterator<Item = &str> + '_> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.contains('\n') { Box::new(text.lines()) } else { Box::new(text.split('\r')) }
}

/// Where three or more piece ends meet (within 0.01 mm), the ends alone don't
/// say which way a contour goes on: a line across the part ending on the
/// outline's corners could take a corner's place in the outline (CS2). For
/// each group of pieces joined through such a point, the outside boundary is
/// taken as the closed contour, walked from the group's lowest point keeping
/// the outside on the right (always the rightmost turn); the pieces inside it
/// are left to join as usual, so they stay open lines. Gaps up to 0.5 mm in
/// such a group are closed first (IM8), each loose end with a straight piece to
/// the nearest end within 0.5 mm, so a small gap at a corner can't send the
/// walk across the part. Returns the pieces left to join, in drawing order: all
/// of them when no three ends meet anywhere, so such drawings join exactly as
/// before.
fn take_branch_boundaries(open: Vec<Vec<P>>, loops: &mut Vec<Vec<P>>, report: &mut ImportReport) -> Result<Vec<Vec<P>>, String> {
    use std::f64::consts::{FRAC_PI_2, PI, TAU};
    let eps = JOIN_TOL;
    // Piece ends filed into points (nodes).
    let mut nodes: Vec<P> = vec![];
    let mut grid = EndGrid::new(eps);
    let mut ends: Vec<Option<[usize; 2]>> = Vec::with_capacity(open.len());
    for c in &open {
        if c.len() < 2 || !c.iter().all(|p| p[0].is_finite() && p[1].is_finite()) {
            ends.push(None);
            continue;
        }
        let mut pair = [0; 2];
        for (j, p) in [c[0], c[c.len() - 1]].into_iter().enumerate() {
            let found = grid.first(p, |_| true, |n| close(nodes[n], p, eps))?;
            pair[j] = match found {
                Some(n) => n,
                None => {
                    nodes.push(p);
                    grid.add(p, nodes.len() - 1);
                    nodes.len() - 1
                }
            };
        }
        ends.push(Some(pair));
    }
    let mut at: Vec<Vec<(usize, bool)>> = vec![vec![]; nodes.len()];
    for (k, e) in ends.iter().enumerate() {
        if let Some([a, b]) = *e {
            at[a].push((k, true));
            at[b].push((k, false));
        }
    }
    if at.iter().all(|h| h.len() < 3) {
        return Ok(open);
    }
    let branch_points: Vec<usize> = (0..nodes.len()).filter(|&n| at[n].len() >= 3).collect();
    // IM8 inside the groups: each loose end gets a straight piece to the
    // nearest other end within 0.5 mm (not its own piece's other end); these
    // pieces only exist for the walk.
    let real = open.len();
    let mut open = open;
    {
        let mut near = EndGrid::new(CLOSE_TOL);
        for (n, &p) in nodes.iter().enumerate() {
            near.add(p, n);
        }
        let dist = |a: P, b: P| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
        let mut gaps: std::collections::BTreeSet<(usize, usize)> = Default::default();
        for f in (0..nodes.len()).filter(|&n| at[n].len() == 1) {
            let (k, from_start) = at[f][0];
            let own = ends[k].map(|e| if from_start { e[1] } else { e[0] });
            let found = near.nearest(nodes[f], |n| n != f && Some(n) != own, |n| dist(nodes[n], nodes[f]))?;
            if let Some((n, _)) = found.filter(|(_, d)| *d <= CLOSE_TOL) {
                gaps.insert((f.min(n), f.max(n)));
            }
        }
        for (a, b) in gaps {
            at[a].push((open.len(), true));
            at[b].push((open.len(), false));
            ends.push(Some([a, b]));
            open.push(vec![nodes[a], nodes[b]]);
        }
    }
    // Groups of pieces joined through their ends; each group's lowest (then
    // leftmost) point.
    fn root(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    let mut parent: Vec<usize> = (0..nodes.len()).collect();
    for [a, b] in ends.iter().flatten().copied() {
        let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
        parent[ra] = rb;
    }
    let branched: std::collections::BTreeSet<usize> = branch_points.into_iter().map(|n| root(&mut parent, n)).collect();
    let mut lowest: BTreeMap<usize, usize> = BTreeMap::new();
    for n in 0..nodes.len() {
        let r = root(&mut parent, n);
        let low = lowest.entry(r).or_insert(n);
        if nodes[n][1] < nodes[*low][1] || (nodes[n][1] == nodes[*low][1] && nodes[n][0] < nodes[*low][0]) {
            *low = n;
        }
    }
    // The direction a piece leaves a node by, and arrives at its far end by.
    let leave = |(k, from_start): (usize, bool)| {
        let c = &open[k];
        let (p, q) = if from_start { (c[0], c[1]) } else { (c[c.len() - 1], c[c.len() - 2]) };
        (q[1] - p[1]).atan2(q[0] - p[0])
    };
    let arrive = |(k, from_start): (usize, bool)| {
        let c = &open[k];
        let (p, q) = if from_start { (c[c.len() - 2], c[c.len() - 1]) } else { (c[1], c[0]) };
        (q[1] - p[1]).atan2(q[0] - p[0])
    };
    let far = |(k, from_start): (usize, bool)| ends[k].map_or(0, |e| if from_start { e[1] } else { e[0] });
    let mut taken = vec![false; open.len()];
    for r in branched {
        let start = lowest[&r];
        // Walk round the outside, as if arriving at the lowest point from below.
        let (mut v, mut heading, mut came) = (start, FRAC_PI_2, None::<(usize, bool)>);
        let mut walk: Vec<(usize, bool)> = vec![];
        let ok = loop {
            let back = heading + PI;
            let turn = |h: (usize, bool)| match (leave(h) - back).rem_euclid(TAU) {
                a if a < 1e-12 => TAU,
                a => a,
            };
            let rev = came.map(|(k, s)| (k, !s));
            let next = at[v].iter().copied().filter(|h| Some(*h) != rev).min_by(|a, b| turn(*a).total_cmp(&turn(*b))).or(rev);
            let Some(h) = next else { break false };
            if walk.first() == Some(&h) {
                break true;
            }
            walk.push(h);
            if walk.len() > 2 * open.len() + 2 {
                break false;
            }
            (v, heading, came) = (far(h), arrive(h), Some(h));
        };
        // Pieces walked twice stick out of the boundary (or join two parts of
        // it); the ones walked once are the boundary.
        let mut times: BTreeMap<usize, usize> = BTreeMap::new();
        for h in &walk {
            *times.entry(h.0).or_insert(0) += 1;
        }
        let once: Vec<(usize, bool)> = walk.iter().copied().filter(|h| times[&h.0] == 1).collect();
        let joined = |i: usize| far(once[i]) == far((once[(i + 1) % once.len()].0, !once[(i + 1) % once.len()].1));
        if !ok || once.is_empty() || !(0..once.len()).all(joined) {
            continue;
        }
        let mut ring: Vec<P> = vec![];
        for &(k, from_start) in &once {
            let mut c = open[k].clone();
            if !from_start {
                c.reverse();
            }
            let skip = usize::from(!ring.is_empty());
            ring.extend(c.into_iter().skip(skip));
        }
        if ring.len() > 1 && close(ring[0], ring[ring.len() - 1], eps) {
            ring.pop();
        }
        if ring.len() >= 3 {
            loops.push(ring);
            for &(k, _) in &once {
                taken[k] = true;
            }
            report.gaps_closed += once.iter().filter(|h| h.0 >= real).count();
        }
    }
    Ok(open.into_iter().zip(taken).take(real).filter(|(_, t)| !t).map(|(c, _)| c).collect())
}

/// Join open pieces end to end into closed loops (added to `loops`): first
/// within 0.01 mm; then (IM8) only the chains still open get gaps up to 0.5 mm
/// closed, so a contour that closes on its own never loses a piece to a nearby
/// loose line. Piece ends are filed in a grid, so joining stays in step with
/// the drawing's size; the piece chosen is the same as a plain search would
/// choose. Where three or more ends meet, the outside boundary closes first
/// (`take_branch_boundaries`). Returns the chains that stay open.
fn join_pieces(pieces: Vec<Vec<P>>, loops: &mut Vec<Vec<P>>, report: &mut ImportReport) -> Result<Vec<Vec<P>>, String> {
    let open = take_branch_boundaries(pieces, loops, report)?;
    let eps = JOIN_TOL;
    let mut left: Vec<Vec<P>> = vec![];
    each_chain(open, eps, |mut chain, open, alive, ends| loop {
        let end = *chain.last().unwrap();
        if chain.len() > 2 && close(end, chain[0], eps) {
            loops.push(chain);
            return Ok(());
        }
        let next = ends.first(end, |k| alive[k], |k| close(open[k][0], end, eps) || close(*open[k].last().unwrap(), end, eps))?;
        match next {
            Some(n) => {
                alive[n] = false;
                let mut c = std::mem::take(&mut open[n]);
                if !close(c[0], end, eps) {
                    c.reverse();
                }
                chain.extend(c.into_iter().skip(1));
            }
            None => {
                left.push(chain);
                return Ok(());
            }
        }
    })?;
    let dist = |a: P, b: P| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
    let mut still_open: Vec<Vec<P>> = vec![];
    each_chain(left, CLOSE_TOL, |mut chain, left, alive, ends| loop {
        // Close to the nearest end of another open chain, or back to the chain's
        // own start when that is nearer (a lone chain closes on itself).
        let end = *chain.last().unwrap();
        let own = if chain.len() > 2 { dist(end, chain[0]) } else { f64::MAX };
        let other = ends.nearest(end, |k| alive[k], |k| dist(left[k][0], end).min(dist(*left[k].last().unwrap(), end)))?;
        match other {
            Some((n, d)) if d <= CLOSE_TOL && d < own => {
                alive[n] = false;
                let mut c = std::mem::take(&mut left[n]);
                if dist(c[0], end) > dist(*c.last().unwrap(), end) {
                    c.reverse();
                }
                if d > eps {
                    report.gaps_closed += 1;
                }
                chain.extend(c);
            }
            _ if own <= CLOSE_TOL => {
                if own > eps {
                    report.gaps_closed += 1;
                }
                loops.push(chain);
                return Ok(());
            }
            _ => {
                still_open.push(chain);
                return Ok(());
            }
        }
    })?;
    Ok(still_open)
}

/// Take the chains of `list` one at a time, the last one still unused first,
/// and `grow` each: it gets the list, which chains are still unused, and their
/// ends filed in an `EndGrid` of `cell`.
fn each_chain(mut list: Vec<Vec<P>>, cell: f64, mut grow: impl FnMut(Vec<P>, &mut [Vec<P>], &mut [bool], &mut EndGrid) -> Result<(), String>) -> Result<(), String> {
    let mut ends = EndGrid::new(cell);
    for (k, c) in list.iter().enumerate() {
        ends.add(c[0], k);
        ends.add(*c.last().unwrap(), k);
    }
    let mut alive = vec![true; list.len()];
    let mut top = list.len();
    loop {
        // The last piece still unused starts the next chain.
        while top > 0 && !alive[top - 1] {
            top -= 1;
        }
        if top == 0 {
            return Ok(());
        }
        top -= 1;
        alive[top] = false;
        grow(std::mem::take(&mut list[top]), &mut list, &mut alive, &mut ends)?;
    }
}

/// IM14: the runs of open chains that one straight line could close. A run is
/// chains linked end to end (ends within 0.5 mm, IM8) with no branch, where
/// three or more ends meet; it is a candidate when it has exactly two loose
/// ends, more than 0.5 mm and at most `OUTLINE_GAP_MAX` apart. Chains are
/// grouped as runs because joining grows a chain from one end only, so one
/// open outline can be left as two chains that meet at their starts. Each
/// candidate: its two loose ends and its chains (indexes into `open`).
fn one_gap_runs(open: &[Vec<P>]) -> Result<Vec<([P; 2], Vec<usize>)>, String> {
    fn root(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    // End `e` is chain e / 2's start (even) or end (odd).
    let end = |e: usize| {
        let c = &open[e / 2];
        if e % 2 == 0 { c[0] } else { c[c.len() - 1] }
    };
    let usable = |k: usize| open[k].len() >= 2 && open[k].iter().all(|p| p[0].is_finite() && p[1].is_finite());
    let ends: Vec<usize> = (0..2 * open.len()).filter(|&e| usable(e / 2)).collect();
    let mut grid = EndGrid::new(CLOSE_TOL);
    for &e in &ends {
        grid.add(end(e), e);
    }
    let dist = |a: P, b: P| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut parent: Vec<usize> = (0..2 * open.len()).collect();
    let mut met = vec![0usize; 2 * open.len()];
    let mut work = 0usize;
    for &e in &ends {
        let p = end(e);
        let mut near: Vec<usize> = vec![];
        grid.each_cell(p, &|_| true, |v| {
            work += v.len();
            near.extend(v.iter().copied().filter(|&f| f != e && f != (e ^ 1) && dist(end(f), p) <= CLOSE_TOL));
        });
        if work > JOIN_WORK {
            return Err(join_too_complex());
        }
        met[e] = near.len();
        for f in std::iter::once(e ^ 1).chain(near) {
            let (ra, rb) = (root(&mut parent, e), root(&mut parent, f));
            parent[ra] = rb;
        }
    }
    // Per run: its chains, its loose ends, and whether it branches.
    let mut runs: BTreeMap<usize, (Vec<usize>, Vec<usize>, bool)> = BTreeMap::new();
    for &e in &ends {
        let r = root(&mut parent, e);
        let run = runs.entry(r).or_default();
        if e % 2 == 0 {
            run.0.push(e / 2);
        }
        match met[e] {
            0 => run.1.push(e),
            1 => {}
            _ => run.2 = true,
        }
    }
    Ok(runs
        .into_values()
        .filter_map(|(chains, loose, branched)| {
            let &[a, b] = loose.as_slice() else { return None };
            let (a, b) = (end(a), end(b));
            (!branched && dist(a, b) > CLOSE_TOL && dist(a, b) <= OUTLINE_GAP_MAX).then_some(([a, b], chains))
        })
        .collect())
}

/// The most segments the open lines may have for BE13's crossing search
/// (every pair is tried); a drawing with more is read as before.
const SPLIT_SEGS: usize = 6000;

/// BE13: the open chains split at every point where one crosses another or
/// ends on another's side (within 0.01 mm), and how many such points there
/// were; `None` when none cross, or there are too many segments to try.
fn split_at_crossings(chains: &[Vec<P>]) -> Option<(Vec<Vec<P>>, usize)> {
    let total: usize = chains.iter().map(|c| c.len().saturating_sub(1)).sum();
    if chains.is_empty() || total > SPLIT_SEGS {
        return None;
    }
    let boxes: Vec<[f64; 4]> = chains.iter().map(|c| crate::nest::bbox_of(c)).collect();
    let eps = JOIN_TOL;
    // Per chain: (segment, share along it) where it is to be split.
    let mut cuts: Vec<Vec<(usize, f64)>> = vec![vec![]; chains.len()];
    // Chains against each other, and each against itself (its ends can run
    // past each other where three corners already joined).
    for a in 0..chains.len() {
        for b in a..chains.len() {
            let (ba, bb) = (boxes[a], boxes[b]);
            if ba[0] > bb[2] + eps || bb[0] > ba[2] + eps || ba[1] > bb[3] + eps || bb[1] > ba[3] + eps {
                continue;
            }
            for i in 0..chains[a].len().saturating_sub(1) {
                for j in (if a == b { i + 2 } else { 0 })..chains[b].len().saturating_sub(1) {
                    let (p0, p1, q0, q1) = (chains[a][i], chains[a][i + 1], chains[b][j], chains[b][j + 1]);
                    let (r, s) = ([p1[0] - p0[0], p1[1] - p0[1]], [q1[0] - q0[0], q1[1] - q0[1]]);
                    let (lr, ls) = (r[0].hypot(r[1]), s[0].hypot(s[1]));
                    let den = r[0] * s[1] - r[1] * s[0];
                    if lr < 1e-12 || ls < 1e-12 || den.abs() <= 1e-12 * lr * ls {
                        continue;
                    }
                    let qp = [q0[0] - p0[0], q0[1] - p0[1]];
                    let t = (qp[0] * s[1] - qp[1] * s[0]) / den;
                    let u = (qp[0] * r[1] - qp[1] * r[0]) / den;
                    if t < -eps / lr || t > 1.0 + eps / lr || u < -eps / ls || u > 1.0 + eps / ls {
                        continue;
                    }
                    // Within one chain its own pieces meet end to end: only a
                    // true crossing counts, or one of the chain's two ends
                    // landing on another of its edges.
                    if a == b {
                        let last = chains[a].len() - 2;
                        let inner = |v: f64, l: f64| v > eps / l && v < 1.0 - eps / l;
                        let chain_end = |k: usize, v: f64, l: f64| (k == 0 && v <= eps / l) || (k == last && v >= 1.0 - eps / l);
                        if !(inner(t, lr) && (inner(u, ls) || chain_end(j, u, ls)) || inner(u, ls) && chain_end(i, t, lr)) {
                            continue;
                        }
                    }
                    cuts[a].push((i, t.clamp(0.0, 1.0)));
                    cuts[b].push((j, u.clamp(0.0, 1.0)));
                }
            }
        }
    }
    // A chain's end lying on one of its own points further along (or back)
    // splits it there too.
    for (c, at) in chains.iter().zip(cuts.iter_mut()).filter(|(c, _)| c.len() >= 3) {
        let last = c.len() - 1;
        for &(e, other) in &[(c[0], 0usize), (c[last], last)] {
            for k in 1..last {
                if k.abs_diff(other) > 1 && close(c[k], e, eps) {
                    at.push((k, 0.0));
                }
            }
        }
    }
    let mut out = vec![];
    let mut n = 0;
    for (c, mut at) in chains.iter().zip(cuts) {
        at.sort_by(|x, y| (x.0, x.1).partial_cmp(&(y.0, y.1)).unwrap_or(std::cmp::Ordering::Equal));
        let mut piece = vec![c[0]];
        // The next point of the chain not yet in a piece.
        let mut v = 1;
        for (i, t) in at {
            while v <= i {
                piece.push(c[v]);
                v += 1;
            }
            let q = [c[i][0] + (c[i + 1][0] - c[i][0]) * t, c[i][1] + (c[i + 1][1] - c[i][1]) * t];
            if !close(q, piece[piece.len() - 1], eps) {
                piece.push(q);
            }
            // A split at the chain's own start or end (by place along it, not
            // by point: the chain's end can lie on its own first edge), or
            // on the last split, splits nothing.
            let seg = ((c[i + 1][0] - c[i][0]).hypot(c[i + 1][1] - c[i][1])).max(1e-12);
            let at_end = i + 2 == c.len() && t >= 1.0 - eps / seg;
            if piece.len() >= 2 && !at_end {
                out.push(std::mem::replace(&mut piece, vec![q]));
                n += 1;
            }
        }
        piece.extend(c[v..].iter().copied());
        piece.dedup_by(|a, b| close(*a, *b, eps));
        if piece.len() >= 2 {
            out.push(piece);
        }
    }
    (n > 0).then_some((out, n))
}

/// DX4 after joining (IMP-1): a loop lying on another one, every point of
/// each within the join tolerance of the other's edges (arcs read as chords
/// allowed for) and the same area, is that contour drawn twice (once closed,
/// once as lines, arcs or an open polyline): kept once and counted as drawn
/// twice. Loops that only touch or share an edge stay two.
fn drop_doubled_loops(loops: Vec<Vec<P>>, report: &mut ImportReport) -> Vec<Vec<P>> {
    let tol = JOIN_TOL + ARC_CHORD_ERR;
    let bb: Vec<[f64; 4]> = loops.iter().map(|l| crate::nest::bbox_of(l)).collect();
    let mut order: Vec<usize> = (0..loops.len()).collect();
    order.sort_by(|&a, &b| bb[a][0].total_cmp(&bb[b][0]));
    let mut gone = vec![false; loops.len()];
    let mut work = 0usize;
    let on = |a: &[P], b: &[P], work: &mut usize| {
        let ix = PolyIndex::new(b);
        a.iter().all(|&p| ix.near_edge(p, tol, work))
    };
    for (k, &i) in order.iter().enumerate() {
        if gone[i] {
            continue;
        }
        for &j in &order[k + 1..] {
            if bb[j][0] > bb[i][0] + tol {
                break;
            }
            if gone[j] || (0..4).any(|s| (bb[i][s] - bb[j][s]).abs() > tol) {
                continue;
            }
            let (a, b) = (&loops[i], &loops[j]);
            let same_area = (area(a) - area(b)).abs() <= crate::nest::perimeter(a).max(crate::nest::perimeter(b)) * tol;
            if same_area && on(b, a, &mut work) && on(a, b, &mut work) {
                gone[j] = true;
                report.duplicates += 1;
            }
        }
    }
    loops.into_iter().zip(gone).filter(|(_, g)| !g).map(|(l, _)| l).collect()
}

/// Most pieces `drop_pieces_on_others` may look at in one drawing; past that
/// the objects not yet looked at are taken as drawn.
const COVER_WORK: usize = 50_000_000;

/// One straight piece of a drawn object, for `drop_pieces_on_others`: its
/// ends, the object it belongs to, and, when it is one of an arc's straight
/// pieces, the arc's centre and radius and how far the piece lies inside it.
struct CoverSeg {
    a: P,
    b: P,
    piece: usize,
    arc: Option<(P, f64, f64)>,
}

/// The straight pieces of one open object. A piece counts as part of an arc
/// when the piece next to it is as long and turns away by no more than an
/// arc's pieces do (DX2: 15°); corners and plain lines are no arc.
fn cover_segs(pts: &[P], piece: usize) -> Vec<CoverSeg> {
    let mut pts: Vec<P> = pts.iter().copied().filter(|p| p[0].is_finite() && p[1].is_finite()).collect();
    pts.dedup_by(|a, b| a == b);
    let n = pts.len().saturating_sub(1);
    let vec = |k: usize| [pts[k + 1][0] - pts[k][0], pts[k + 1][1] - pts[k][1]];
    let len = |k: usize| vec(k)[0].hypot(vec(k)[1]);
    let most = std::f64::consts::TAU / ARC_MIN_SEGMENTS * 1.05;
    // The arc piece `j` and its neighbour `k` are two pieces of.
    let arc_with = |j: usize, k: usize| {
        let (u, v, l) = (vec(j.min(k)), vec(j.max(k)), len(j));
        let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
        if (len(k) - l).abs() > 1e-6 * l || turn.abs() < 1e-9 || turn.abs() > most {
            return None;
        }
        let (w, half) = (vec(j), turn.abs() / 2.0);
        let r = l / (2.0 * half.sin());
        let to_centre = turn.signum() * r * half.cos() / l;
        let centre = [(pts[j][0] + pts[j + 1][0]) / 2.0 - w[1] * to_centre, (pts[j][1] + pts[j + 1][1]) / 2.0 + w[0] * to_centre];
        Some((centre, r, (l / 2.0 * (half / 2.0).tan()).min(ARC_CHORD_ERR)))
    };
    (0..n)
        .map(|j| {
            let arc = j.checked_sub(1).and_then(|k| arc_with(j, k)).or_else(|| (j + 1 < n).then(|| arc_with(j, j + 1)).flatten());
            CoverSeg { a: pts[j], b: pts[j + 1], piece, arc }
        })
        .collect()
}

/// DX4 for an object that lies on another one: an open piece drawn wholly on
/// top of one other open cut object (a short arc on part of a longer one, a
/// line on part of a longer line) is that stretch drawn twice. It is left
/// out and counted as drawn twice, so it can't lead the joining off the
/// contour it lies on. Every stretch of it has to lie within the join
/// tolerance of that one object; two arcs on the same circle may differ by
/// the height of the arc over its straight pieces. A piece that only
/// crosses, touches or runs on past the other stays, and so does one that
/// several objects cover only between them. Past `COVER_WORK` looks the rest
/// is taken as drawn.
fn drop_pieces_on_others(open: Vec<Vec<P>>, report: &mut ImportReport) -> Vec<Vec<P>> {
    let mut segs: Vec<CoverSeg> = vec![];
    let mut own: Vec<std::ops::Range<usize>> = vec![];
    for (k, c) in open.iter().enumerate() {
        let from = segs.len();
        segs.extend(cover_segs(c, k));
        own.push(from..segs.len());
    }
    if segs.is_empty() {
        return open;
    }
    // Filed by horizontal band, as `PolyIndex` files a polygon's edges.
    let bands = Bands::new(segs.len(), |i| (segs[i].a[1].min(segs[i].b[1]), segs[i].a[1].max(segs[i].b[1])), |i| i);
    let reach = JOIN_TOL + ARC_CHORD_ERR;
    // How far apart two pieces may be and still be the same stretch.
    let tol = |s: &CoverSeg, o: &CoverSeg| match (s.arc, o.arc) {
        (Some((c, r, bow)), Some((oc, or, obow))) if (c[0] - oc[0]).hypot(c[1] - oc[1]) <= JOIN_TOL && (r - or).abs() <= JOIN_TOL => JOIN_TOL + bow.max(obow),
        _ => JOIN_TOL,
    };
    let mut gone = vec![false; open.len()];
    let mut work = 0usize;
    for k in 0..open.len() {
        if own[k].is_empty() {
            continue;
        }
        // The middle of each of its pieces first: a piece that only joins the
        // others end to end is told apart there, in one band.
        let near = own[k].clone().all(|i| {
            let s = &segs[i];
            let m = [(s.a[0] + s.b[0]) / 2.0, (s.a[1] + s.b[1]) / 2.0];
            work <= COVER_WORK
                && (bands.row(m[1] - reach)..=bands.row(m[1] + reach)).any(|r| {
                    work += bands.rows[r].len();
                    work <= COVER_WORK
                        && bands.rows[r].iter().any(|&j| {
                            let o = &segs[j];
                            o.piece != k && !gone[o.piece] && crate::nest::seg_point_dist(m, o.a, o.b) <= tol(s, o)
                        })
                })
        });
        // Then every stretch of every piece: the stretches one other object
        // lies along, put end to end, have to reach from one end to the
        // other. `on` holds the objects every piece so far lies on.
        let mut on: Option<Vec<usize>> = None;
        for i in own[k].clone().take_while(|_| near) {
            let s = &segs[i];
            let mut spans: BTreeMap<usize, Vec<(f64, f64)>> = BTreeMap::new();
            for r in bands.row(s.a[1].min(s.b[1]) - reach)..=bands.row(s.a[1].max(s.b[1]) + reach) {
                work += bands.rows[r].len();
                if work > COVER_WORK {
                    break;
                }
                for &j in &bands.rows[r] {
                    let o = &segs[j];
                    let (e, ol) = ([o.b[0] - o.a[0], o.b[1] - o.a[1]], (o.b[0] - o.a[0]).hypot(o.b[1] - o.a[1]));
                    if o.piece == k || gone[o.piece] || ol < 1e-12 || on.as_ref().is_some_and(|v| !v.contains(&o.piece)) {
                        continue;
                    }
                    let tol = tol(s, o);
                    // Across the other piece and along it, both change evenly
                    // from this piece's start to its end. An arc's height
                    // counts across only: past the other's end is past it.
                    let side = |p: P| ((p[0] - o.a[0]) * e[1] - (p[1] - o.a[1]) * e[0]) / ol;
                    let along = |p: P| ((p[0] - o.a[0]) * e[0] + (p[1] - o.a[1]) * e[1]) / ol;
                    let within = |v0: f64, v1: f64, min: f64, max: f64| {
                        if (v1 - v0).abs() < 1e-12 {
                            return if v0 >= min && v0 <= max { Some((0.0, 1.0)) } else { None };
                        }
                        let (t0, t1) = ((min - v0) / (v1 - v0), (max - v0) / (v1 - v0));
                        Some((t0.min(t1), t0.max(t1)))
                    };
                    let (Some(x), Some(y)) = (within(side(s.a), side(s.b), -tol, tol), within(along(s.a), along(s.b), -JOIN_TOL, ol + JOIN_TOL)) else { continue };
                    let span = (x.0.max(y.0).max(0.0), x.1.min(y.1).min(1.0));
                    if span.0 <= span.1 {
                        spans.entry(o.piece).or_default().push(span);
                    }
                }
            }
            let whole = |mut spans: Vec<(f64, f64)>| {
                spans.sort_by(|x, y| x.0.total_cmp(&y.0));
                let mut covered = 0.0;
                for (t0, t1) in spans {
                    if t0 > covered + 1e-9 {
                        break;
                    }
                    covered = t1.max(covered);
                }
                covered >= 1.0 - 1e-9
            };
            let lies_on: Vec<usize> = if work > COVER_WORK { vec![] } else { spans.into_iter().filter(|(_, v)| whole(v.clone())).map(|(p, _)| p).collect() };
            let none = lies_on.is_empty();
            on = Some(lies_on);
            if none {
                break;
            }
        }
        if on.is_some_and(|v| !v.is_empty()) {
            gone[k] = true;
            report.duplicates += 1;
        }
        if work > COVER_WORK {
            break;
        }
    }
    open.into_iter().zip(gone).filter(|(_, g)| !g).map(|(c, _)| c).collect()
}

/// Turn a read drawing into one part, using a role per layer (missing = Cut).
pub fn build(d: &Drawing, roles: &BTreeMap<String, LayerRole>) -> Result<(CustomGeo, ImportReport), String> {
    build_shifted(d, roles).map(|(g, r, _)| (g, r))
}

/// `build`, and how far the part was moved so its outline's lower left is at
/// 0,0 (subtract it from the drawing's points to get the part's).
pub fn build_shifted(d: &Drawing, roles: &BTreeMap<String, LayerRole>) -> Result<(CustomGeo, ImportReport, P), String> {
    let role = |l: &str| roles.get(l).copied().unwrap_or_else(|| d.default_role(l));
    let mut report = d.report.clone();
    let mut loops: Vec<Vec<P>> = vec![];
    let mut open: Vec<Vec<P>> = vec![];
    // Marking pieces (points, closed), and the open pieces of bend layers and
    // dashed rows (CS2).
    let mut mark_pieces: Vec<(Vec<P>, bool)> = vec![];
    let mut bend_pieces: Vec<Vec<P>> = vec![];
    // DX4: an object drawn twice in the same place is cut (or marked) once,
    // whatever its layer, so a doubled circle isn't pierced and cut twice.
    let mut seen: std::collections::HashSet<(bool, Vec<(i64, i64)>)> = Default::default();
    let mut hidden: BTreeMap<&str, usize> = BTreeMap::new();
    for p in &d.pieces {
        let r = role(&p.layer);
        if r == LayerRole::Ignore {
            if d.hidden.contains_key(&p.layer) {
                *hidden.entry(&p.layer).or_insert(0) += 1;
            }
            continue;
        }
        if !seen.insert((r == LayerRole::Mark, piece_key(&p.pts, p.closed))) {
            report.duplicates += 1;
            continue;
        }
        match r {
            LayerRole::Ignore => {}
            LayerRole::Mark => mark_pieces.push((p.pts.clone(), p.closed)),
            LayerRole::Cut => {
                if p.closed {
                    loops.push(p.pts.clone());
                } else if bend_layer(&p.layer) || d.dashed(&p.layer) {
                    bend_pieces.push(p.pts.clone());
                } else {
                    open.push(p.pts.clone());
                }
            }
        }
    }
    report.hidden_left_out = hidden.into_iter().map(|(l, n)| (l.to_string(), n)).collect();
    let eps = JOIN_TOL;
    // Cut pieces are joined into loops; the bend layers' and dashed rows'
    // pieces only with each other (CS2), so a bend line ending on an outline
    // corner can't take that corner's place in the outline, while a hole drawn
    // dashed and set to Cut still closes.
    let open = drop_pieces_on_others(open, &mut report);
    let mut open_lines = join_pieces(open, &mut loops, &mut report)?;
    let bend_lines = join_pieces(bend_pieces, &mut loops, &mut report)?;
    // BE13 (after the dashed rows' loops are in, so a dashed outline counts):
    // lines that run past each other (an overhang) don't join end to
    // end. When the lines left open close a bigger contour once they are
    // split where they cross, the drawing is read that way: the outline
    // closes, the ends that stick out of it are left off like any open
    // piece off the part, and those inside stay as open lines to cut back
    // (Modify → Cut 1).
    if let Some((pieces, n)) = split_at_crossings(&open_lines) {
        let mut more: Vec<Vec<P>> = vec![];
        let mut rep = report.clone();
        if let Ok(rest) = join_pieces(pieces, &mut more, &mut rep) {
            let biggest = |l: &[Vec<P>]| l.iter().map(|q| area(q)).fold(0.0, f64::max);
            if biggest(&more) > biggest(&loops) + JOIN_TOL {
                loops.extend(more);
                report = rep;
                report.crossings_split += n;
                open_lines = rest;
            }
        }
    }
    // IM14: an outline left open in one place, by more than IM8's 0.5 mm and
    // up to 3 mm, is closed with a straight line when that makes the biggest
    // contour in the drawing (as BE13 decides); the notes name the gap. Only
    // the run closed is joined again, so the other open lines stay as they were.
    let mut outline_gap: Option<[P; 2]> = None;
    {
        let biggest = |l: &[Vec<P>]| l.iter().map(|q| area(q)).fold(0.0, f64::max);
        // (area, gap, chains, loop, report); `tie`: two runs close equally big contours.
        let mut best: Option<(f64, [P; 2], Vec<usize>, Vec<P>, ImportReport)> = None;
        let mut tie = false;
        for (gap, chains) in one_gap_runs(&open_lines)? {
            let mut pieces: Vec<Vec<P>> = chains.iter().map(|&k| open_lines[k].clone()).collect();
            pieces.push(gap.to_vec());
            let (mut closed, mut rep) = (vec![], report.clone());
            let rest = join_pieces(pieces, &mut closed, &mut rep)?;
            let [one] = <[Vec<P>; 1]>::try_from(closed).unwrap_or_else(|_| [vec![]]);
            if !rest.is_empty() || one.is_empty() {
                continue;
            }
            let a = area(&one);
            match &best {
                Some((b, ..)) if (a - b).abs() <= JOIN_TOL => tie = true,
                Some((b, ..)) if a < *b => {}
                _ => {
                    tie = false;
                    best = Some((a, gap, chains, one, rep));
                }
            }
        }
        if let Some((_, gap, chains, one, rep)) = best.filter(|b| !tie && b.0 > biggest(&loops) + JOIN_TOL) {
            loops.push(one);
            report = rep;
            outline_gap = Some(gap);
            let gone: std::collections::BTreeSet<usize> = chains.into_iter().collect();
            open_lines = open_lines.into_iter().enumerate().filter(|(k, _)| !gone.contains(k)).map(|(_, c)| c).collect();
        }
    }
    // A loop with a point that isn't a number (a damaged file) can't be an outline.
    let loops: Vec<Vec<P>> = loops.into_iter().filter(|l| l.iter().all(|p| p[0].is_finite() && p[1].is_finite())).map(|l| cleanup(l, eps)).filter(|l| l.len() >= 3).collect();
    let loops = drop_doubled_loops(loops, &mut report);
    if loops.is_empty() {
        // IMP-5: an object the reader left out may be the missing piece.
        let left = if report.skipped.is_empty() { String::new() } else { format!(" The reader left out {}, which may be what is missing: fix it in the drawing and import it again.", report.skipped.join(", ")) };
        return Err(format!("No closed outline on the cut layers (pieces don't join within 0.5 mm, or across one gap up to 3 mm).{left}"));
    }
    let oi = (0..loops.len()).max_by(|&a, &b| area(&loops[a]).total_cmp(&area(&loops[b]))).unwrap();
    let outline = loops[oi].clone();
    let mut holes = vec![];
    // The outline's edges filed by band: each hole test looks at the few edges
    // at its height, not the whole outline.
    let inside = PolyIndex::new(&outline);
    // A deliberately jagged outline puts most edges in every band; past this
    // many edge checks the drawing is refused whole rather than holding up the
    // window (IM8, DW15).
    let mut work = 0usize;
    for (k, l) in loops.iter().enumerate() {
        if k == oi {
            continue;
        }
        if work > HOLE_WORK {
            return Err("This drawing is too complex to sort its holes from its outline in reasonable time (a very jagged outline with very many holes). Nothing was imported; simplify the drawing or split it.".into());
        }
        if inside.contains_counted(l[0], &mut work) {
            holes.push(l.clone());
        } else {
            report.outside_loops += 1;
        }
    }
    // CS2: an open line is on the part when the middle of one of its pieces
    // lies inside the outline; the others are left out, like outlines outside
    // the part.
    let mut lines: Vec<Contour> = vec![];
    for (mut pts, bendish) in open_lines.into_iter().map(|l| (l, false)).chain(bend_lines.into_iter().map(|l| (l, true))) {
        if work > HOLE_WORK {
            return Err("This drawing is too complex to sort its holes and lines from its outline in reasonable time (a very jagged outline with very many holes or lines). Nothing was imported; simplify the drawing or split it.".into());
        }
        pts.dedup_by(|a, b| close(*a, *b, eps));
        let mid = |w: &[P]| [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
        if pts.len() < 2 || !pts.iter().all(|p| p[0].is_finite() && p[1].is_finite()) || !pts.windows(2).any(|w| inside.contains_counted(mid(w), &mut work)) {
            report.open_pieces += 1;
            continue;
        }
        let state = open_line_start(&pts, bendish, |p| inside.near_edge(p, CLOSE_TOL, &mut work));
        report.open_kept += 1;
        lines.push(Contour::new(pts, false, state));
    }
    let [ox, oy, mx, my] = crate::nest::bbox_of(&outline);
    // Contour numbers (CS1): holes and other closed contours first, the
    // outline, then the open lines. Closed contours start as Cut, marking
    // layers' as Mark.
    let contour = Contour::new;
    let (closed_marks, open_marks): (Vec<_>, Vec<_>) = mark_pieces.into_iter().filter(|m| !m.0.is_empty()).partition(|m| m.1);
    let mut contours: Vec<Contour> = holes.into_iter().map(|h| contour(h, true, ContourState::Cut)).collect();
    contours.extend(closed_marks.into_iter().map(|(pts, _)| contour(pts, true, ContourState::Mark)));
    contours.push(contour(outline, true, ContourState::Cut));
    contours.extend(lines);
    contours.extend(open_marks.into_iter().map(|(pts, _)| contour(pts, false, ContourState::Mark)));
    for c in &mut contours {
        for p in c.pts.iter_mut() {
            p[0] -= ox;
            p[1] -= oy;
        }
    }
    report.outline_gap = outline_gap.map(|g| g.map(|p| [p[0] - ox, p[1] - oy]));
    // Texts on a Mark layer are marked; texts on a cut layer stay drawing notes
    // (text can't be cut through); left-out layers drop theirs.
    let texts = d
        .texts
        .iter()
        .filter_map(|(layer, text, at, height, angle)| {
            let kind = match role(layer) {
                LayerRole::Ignore => return None,
                LayerRole::Mark => crate::nest::TextKind::Mark,
                LayerRole::Cut => crate::nest::TextKind::Note,
            };
            Some(crate::nest::PartText { text: text.clone(), at: [at[0] - ox, at[1] - oy], height: *height, angle: *angle, curve: 0.0, kind })
        })
        .collect();
    let mut g = CustomGeo { outline: vec![], holes: vec![], fills: vec![], hole_fills: vec![], marks: vec![], texts, w: mx - ox, h: my - oy, contours, hand_order: vec![], program_leads: vec![], program_ends: vec![], program_corners: vec![], program_end_joints: vec![], program_origin: None, program_splits: vec![], program_plain_ends: vec![], program_joints: vec![] };
    g.apply_states();
    Ok((g, report, [ox, oy]))
}

/// Read a DXF and build it with every layer cut.
#[allow(dead_code)]
pub fn parse(text: &str) -> Result<(CustomGeo, ImportReport), String> {
    build(&read(text)?, &BTreeMap::new())
}

/// Write a part as DXF: outer contour and holes on layer CUT, marking on MARK.
pub fn write(outline: &[P], holes: &[Vec<P>], marks: &[Vec<P>]) -> String {
    use std::fmt::Write;
    let mut s = String::from("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let mut poly = |pts: &[P], layer: &str, closed: bool| {
        let _ = write!(s, "0\nLWPOLYLINE\n8\n{layer}\n90\n{}\n70\n{}\n", pts.len(), if closed { 1 } else { 0 });
        for p in pts {
            let _ = write!(s, "10\n{:.4}\n20\n{:.4}\n", p[0], p[1]);
        }
    };
    poly(outline, "CUT", true);
    for h in holes {
        poly(h, "CUT", true);
    }
    for m in marks {
        poly(m, "MARK", false);
    }
    s.push_str("0\nENDSEC\n0\nEOF\n");
    s
}

/// A small drawing used for the sample job: a plate with a rounded end, two
/// holes, and a part number to be marked (layer MARK).
pub const SAMPLE_DXF: &str = "0\nSECTION\n2\nENTITIES\n\
0\nLWPOLYLINE\n8\nCUT\n90\n6\n70\n1\n10\n0\n20\n0\n10\n180\n20\n0\n42\n1\n10\n180\n20\n120\n10\n110\n20\n120\n10\n90\n20\n80\n10\n0\n20\n80\n\
0\nCIRCLE\n8\nCUT\n10\n180\n20\n60\n40\n18\n\
0\nCIRCLE\n8\nCUT\n10\n30\n20\n40\n40\n8\n\
0\nLWPOLYLINE\n8\nMARK\n90\n4\n70\n0\n10\n60\n20\n20\n10\n60\n20\n50\n10\n75\n20\n50\n10\n75\n20\n20\n\
0\nENDSEC\n0\nEOF\n";

/// Roles for the sample drawing's layers.
pub fn sample_roles() -> BTreeMap<String, LayerRole> {
    BTreeMap::from([("MARK".to_string(), LayerRole::Mark)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A LINE on layer 0 from (a[0], a[1]) to (a[2], a[3]).
    fn line(a: [f64; 4]) -> String {
        format!("0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a[0], a[1], a[2], a[3])
    }

    /// A DXF holding `body`'s objects.
    fn file(body: &str) -> String {
        format!("0\nSECTION\n2\nENTITIES\n{body}0\nENDSEC\n0\nEOF\n")
    }

    /// IMP-5: when the outline doesn't close because the reader left a
    /// damaged object out, the refusal names it.
    #[test]
    fn no_closed_outline_names_what_the_reader_left_out() {
        let arc = |a: &str| format!("0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n90\n21\n0\n0\nARC\n8\n0\n10\n90\n20\n10\n40\n10\n50\n{a}\n51\n0\n\
0\nLINE\n8\n0\n10\n100\n20\n10\n11\n100\n21\n50\n0\nLINE\n8\n0\n10\n100\n20\n50\n11\n0\n21\n50\n0\nLINE\n8\n0\n10\n0\n20\n50\n11\n0\n21\n0\n0\nENDSEC\n0\nEOF\n");
        assert!(parse(&arc("270")).is_ok());
        let e = parse(&arc("2x70")).unwrap_err();
        assert!(e.starts_with("No closed outline") && e.contains("left out") && e.contains("ARC"), "{e}");
    }

    /// IMP-6: a DXF that starts with a UTF-8 byte-order mark, or has old
    /// Mac line ends (CR only), reads like any other.
    #[test]
    fn a_dxf_with_a_byte_order_mark_or_cr_line_ends_reads() {
        let plain = "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n100\n20\n0\n10\n100\n20\n50\n10\n0\n20\n50\n0\nENDSEC\n0\nEOF\n";
        for text in [format!("\u{feff}{plain}"), plain.replace('\n', "\r"), plain.replace('\n', "\r\n")] {
            let (g, _) = parse(&text).unwrap_or_else(|e| panic!("{e}: {text:?}"));
            assert!((area(&g.outline) - 5000.0).abs() < 1.0);
            assert_eq!(crate::formats::Format::sniff(text.as_bytes()), Some(crate::formats::Format::Dxf), "{text:?}");
        }
    }

    /// IMP-1 (DX4): an outline or hole drawn twice, once closed and once as
    /// lines, arcs or an open polyline, is one contour, counted as drawn
    /// twice; two loops that only touch or share an edge stay two.
    #[test]
    fn a_contour_drawn_twice_in_other_pieces_is_cut_once() {
        let rect_lines = "0\nLINE\n8\n0\n10\n0\n20\n0\n11\n100\n21\n0\n0\nLINE\n8\n0\n10\n100\n20\n0\n11\n100\n21\n50\n\
0\nLINE\n8\n0\n10\n100\n20\n50\n11\n0\n21\n50\n0\nLINE\n8\n0\n10\n0\n20\n50\n11\n0\n21\n0\n";
        let poly = |flag: u8, n: usize, extra: &str| format!("0\nLWPOLYLINE\n8\n0\n90\n{n}\n70\n{flag}\n10\n0\n20\n0\n10\n100\n20\n0\n10\n100\n20\n50\n10\n0\n20\n50\n{extra}");
        let hole = "0\nCIRCLE\n8\n0\n10\n30\n20\n25\n40\n10\n";
        let arcs = "0\nARC\n8\n0\n10\n30\n20\n25\n40\n10\n50\n45\n51\n225\n0\nARC\n8\n0\n10\n30\n20\n25\n40\n10\n50\n225\n51\n45\n";
        for body in [
            format!("{}{rect_lines}{hole}", poly(1, 4, "")),
            format!("{}{}{hole}", poly(1, 4, ""), poly(0, 5, "10\n0\n20\n0\n")),
            format!("{rect_lines}{hole}{arcs}"),
        ] {
            let (g, rep) = parse(&file(&body)).unwrap();
            assert_eq!(g.holes.len(), 1, "{body}");
            assert!((area(&g.outline) - 5000.0).abs() < 1.0);
            assert!(rep.duplicates >= 1, "{body}");
        }
        // Two squares side by side sharing one edge, inside a plate, and a
        // third touching the second at a corner: three holes.
        let sq = |x: f64, y: f64| format!("0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n{x}\n20\n{y}\n10\n{}\n20\n{y}\n10\n{}\n20\n{}\n10\n{x}\n20\n{}\n", x + 10.0, x + 10.0, y + 10.0, y + 10.0);
        let body = format!("{rect_lines}{}{}{}", sq(10.0, 10.0), sq(20.0, 10.0), sq(30.0, 20.0));
        let (g, rep) = parse(&file(&body)).unwrap();
        assert_eq!((g.holes.len(), rep.duplicates), (3, 0));
    }

    /// DX4: hatch marks drawn onto a notch of the outline, with short arcs
    /// lying on part of the notch's arc where the marks end on it. The short
    /// arcs are that stretch drawn twice: left out, so the outline still
    /// closes round the whole plate and the marks stay open lines.
    #[test]
    fn a_piece_drawn_on_part_of_another_is_cut_once() {
        let arc = |from: f64, to: f64| format!("0\nARC\n8\n0\n10\n50\n20\n0\n40\n10\n50\n{from}\n51\n{to}\n");
        // A 100 × 50 plate with a notch at the bottom right, rounded where it starts.
        let plate: String = [[0.0, 0.0, 40.0, 0.0], [50.0, 10.0, 100.0, 10.0], [100.0, 10.0, 100.0, 50.0], [100.0, 50.0, 0.0, 50.0], [0.0, 50.0, 0.0, 0.0]].map(line).concat() + &arc(90.0, 180.0);
        let whole = 5000.0 - 500.0 - 25.0 * std::f64::consts::PI;
        let (at150, at120) = ([50.0 - 75f64.sqrt(), 5.0], [45.0, 75f64.sqrt()]);
        let marks: String = [[40.0, 0.0, 40.0, 20.0], [at120[0], at120[1], 45.0, 20.0], [40.0, 20.0, 45.0, 20.0], [at150[0], at150[1], 40.0, at150[1] + at150[0] - 40.0]].map(line).concat();
        // Whichever is drawn first, the short arcs or the outline.
        for body in [format!("{}{}{marks}{plate}", arc(150.0, 180.0), arc(120.0, 150.0)), format!("{plate}{marks}{}{}", arc(120.0, 150.0), arc(150.0, 180.0))] {
            let (g, rep) = parse(&file(&body)).unwrap();
            assert!((area(&g.outline) - whole).abs() < 1.0, "the whole plate, not {}: {body}", area(&g.outline));
            assert_eq!((g.holes.len(), rep.duplicates, rep.outside_loops, rep.open_pieces), (0, 2, 0, 0), "{body}");
            assert!(rep.open_kept >= 1, "the marks stay on the part as open lines");
        }
        // A copy of the notch's arc that stops 0.2° short of its end: the
        // copy goes, never the outline's arc, so no gap opens where it ends.
        for body in [format!("{}{marks}{plate}", arc(90.2, 180.0)), format!("{plate}{marks}{}", arc(90.2, 180.0))] {
            let (g, rep) = parse(&file(&body)).unwrap();
            assert!((area(&g.outline) - whole).abs() < 1.0, "{body}");
            assert_eq!((rep.duplicates, rep.gaps_closed), (1, 0), "{body}");
        }
        // A line on part of a longer one; an edge drawn whole and again in
        // two halves; and again in two pieces that overlap each other (the
        // whole edge stays, though the two cover it between them).
        let rect = [[0.0, 0.0, 100.0, 0.0], [100.0, 0.0, 100.0, 50.0], [100.0, 50.0, 0.0, 50.0], [0.0, 50.0, 0.0, 0.0]].map(line).concat();
        for (extra, twice, kept) in [
            ([[20.0, 0.0, 60.0, 0.0], [60.0, 0.0, 60.0, 20.0]].map(line).concat(), 1, 1),
            ([[0.0, 0.0, 50.0, 0.0], [50.0, 0.0, 100.0, 0.0]].map(line).concat(), 2, 0),
            ([[0.0, 0.0, 60.0, 0.0], [40.0, 0.0, 100.0, 0.0]].map(line).concat(), 2, 0),
        ] {
            for body in [format!("{extra}{rect}"), format!("{rect}{extra}")] {
                let (g, rep) = parse(&file(&body)).unwrap();
                assert!((area(&g.outline) - 5000.0).abs() < 1e-6, "{body}");
                assert_eq!((g.holes.len(), rep.duplicates, rep.open_kept, rep.open_pieces), (0, twice, kept, 0), "{body}");
            }
        }
    }

    /// DX4: lines that only run close by, touch, or lie on another for part of
    /// their length are not the same stretch drawn twice.
    #[test]
    fn pieces_that_only_touch_or_run_close_by_stay() {
        let rect = [[0.0, 0.0, 100.0, 0.0], [100.0, 0.0, 100.0, 50.0], [100.0, 50.0, 0.0, 50.0], [0.0, 50.0, 0.0, 0.0]].map(line).concat();
        // A slit 0.1 mm wide, drawn as four lines: still a hole.
        let slit = [[20.0, 20.0, 60.0, 20.0], [60.0, 20.0, 60.0, 20.1], [60.0, 20.1, 20.0, 20.1], [20.0, 20.1, 20.0, 20.0]].map(line).concat();
        let (g, rep) = parse(&file(&format!("{rect}{slit}"))).unwrap();
        assert_eq!((g.holes.len(), rep.duplicates), (1, 0));
        assert!((area(&g.holes[0]) - 4.0).abs() < 1e-6);
        // A curved slit 0.1 mm wide, its two sides arcs about one centre: still a hole.
        let arc = |r: f64| format!("0\nARC\n8\n0\n10\n0\n20\n0\n40\n{r}\n50\n0\n51\n90\n");
        let curved = format!("{}{}{}{}", arc(100.0), arc(100.1), line([100.0, 0.0, 100.1, 0.0]), line([0.0, 100.0, 0.0, 100.1]));
        let plate = [[-10.0, -10.0, 120.0, -10.0], [120.0, -10.0, 120.0, 120.0], [120.0, 120.0, -10.0, 120.0], [-10.0, 120.0, -10.0, -10.0]].map(line).concat();
        let (g, rep) = parse(&file(&format!("{plate}{curved}"))).unwrap();
        assert_eq!((g.holes.len(), rep.duplicates, rep.open_kept), (1, 0, 0));
        // Two square holes sharing an edge, one a closed polyline and one four lines: two holes.
        let square = "0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n10\n20\n10\n10\n20\n20\n10\n10\n20\n20\n20\n10\n10\n20\n20\n";
        let beside = [[20.0, 10.0, 30.0, 10.0], [30.0, 10.0, 30.0, 20.0], [30.0, 20.0, 20.0, 20.0], [20.0, 20.0, 20.0, 10.0]].map(line).concat();
        let (g, rep) = parse(&file(&format!("{rect}{square}{beside}"))).unwrap();
        assert_eq!((g.holes.len(), rep.duplicates), (2, 0));
        // A line ending on an edge, and one lying on an edge for half its
        // length and running on into the part's corner and past it.
        for extra in [line([50.0, 0.0, 50.0, 20.0]), line([100.0, 30.0, 100.0, 60.0])] {
            let (g, rep) = parse(&file(&format!("{extra}{rect}"))).unwrap();
            assert!((area(&g.outline) - 5000.0).abs() < 1e-6, "{extra}");
            assert_eq!(rep.duplicates, 0, "{extra}");
        }
    }

    #[test]
    fn lines_and_circle_make_a_plate_with_a_hole() {
        let dxf = "0\nSECTION\n2\nENTITIES\n\
0\nLINE\n10\n10\n20\n10\n11\n110\n21\n10\n\
0\nLINE\n10\n110\n20\n60\n11\n110\n21\n10\n\
0\nLINE\n10\n110\n20\n60\n11\n10\n21\n60\n\
0\nLINE\n10\n10\n20\n60\n11\n10\n21\n10\n\
0\nCIRCLE\n10\n60\n20\n35\n40\n10\n\
0\nTEXT\n1\nlabel\n\
0\nENDSEC\n0\nEOF\n";
        let (g, rep) = parse(dxf).unwrap();
        assert!((g.w - 100.0).abs() < 1e-6 && (g.h - 50.0).abs() < 1e-6);
        assert_eq!(g.holes.len(), 1);
        assert!((area(&g.outline) - 5000.0).abs() < 1.0);
        assert_eq!(rep.open_pieces, 0);
        let tri: f64 = g.fills.iter().map(|t| area(t)).sum();
        assert!((tri - 5000.0).abs() < 1.0);
    }

    #[test]
    fn a_corner_whose_two_lines_both_run_past_still_closes() {
        // BE13: three corners meet end to end, the fourth's two lines run
        // past each other, so the joined chain crosses itself.
        let d = file(&[[0.0, 55.0, 0.0, 0.0], [0.0, 0.0, 100.0, 0.0], [100.0, 0.0, 100.0, 50.0], [100.0, 50.0, -5.0, 50.0]].map(line).concat());
        let (g, rep) = parse(&d).unwrap();
        assert!((area(&g.outline) - 5000.0).abs() < 1e-6, "the plate closes");
        assert!(rep.crossings_split > 0);
    }

    #[test]
    fn a_corner_where_one_line_runs_past_still_closes() {
        // BE13: the top ends on the left side, which runs 5 mm past it.
        let d = file(&[[0.0, 55.0, 0.0, 0.0], [0.0, 0.0, 100.0, 0.0], [100.0, 0.0, 100.0, 50.0], [100.0, 50.0, 0.0, 50.0]].map(line).concat());
        let (g, _) = parse(&d).unwrap();
        assert!((area(&g.outline) - 5000.0).abs() < 1e-6, "the plate closes");
        // The same with the left side a polyline that has a point where the top ends.
        let poly = "0\nLWPOLYLINE\n90\n3\n70\n0\n10\n0\n20\n55\n10\n0\n20\n50\n10\n0\n20\n0\n";
        let d2 = file(&(poly.to_string() + &[[0.0, 0.0, 100.0, 0.0], [100.0, 0.0, 100.0, 50.0], [100.0, 50.0, 0.0, 50.0]].map(line).concat()));
        let (g, _) = parse(&d2).unwrap();
        assert!((area(&g.outline) - 5000.0).abs() < 1e-6, "the plate closes at the polyline's point");
    }

    #[test]
    fn lines_running_past_each_other_still_make_the_outline() {
        // BE13: a 100 × 50 plate drawn as four lines; the top runs 5 mm past
        // both sides, the left side 5 mm below the bottom, and a 10 mm line
        // stands on the top edge inside the plate. Nothing joins end to
        // end, so before BE13 there was no outline at all.
        let d = file(&[[-5.0, 50.0, 105.0, 50.0], [0.0, -5.0, 0.0, 50.0], [0.0, 0.0, 100.0, 0.0], [100.0, 0.0, 100.0, 50.0], [50.0, 50.0, 50.0, 40.0]].map(line).concat());
        let (g, rep) = parse(&d).unwrap();
        assert!((area(&g.outline) - 5000.0).abs() < 1e-6, "the plate closes");
        assert!((g.w - 100.0).abs() < 1e-9 && (g.h - 50.0).abs() < 1e-9, "the ends sticking out aren't part of it");
        assert_eq!(rep.crossings_split, 4);
        assert_eq!(rep.open_pieces, 3, "the three ends outside are left off");
        // The line inside stays, to be cut back by hand.
        assert_eq!(g.contours.iter().filter(|c| !c.closed).count(), 1);
        // A drawing that joins as it is reads exactly as before.
        let (_, rep) = parse(SAMPLE_DXF).unwrap();
        assert_eq!(rep.crossings_split, 0);
    }

    #[test]
    fn small_gaps_are_closed_and_wide_ones_stay_open() {
        // IM8: the second line starts 0.05 mm from where the first ends (> 0.01 mm,
        // within 0.5 mm): the gap is closed and reported.
        let tri = |gap: &str| {
            format!(
                "0\nSECTION\n2\nENTITIES\n0\nLINE\n10\n0\n20\n0\n11\n100\n21\n0\n0\nLINE\n10\n{gap}\n20\n0\n11\n100\n21\n50\n0\nLINE\n10\n100\n20\n50\n11\n0\n21\n0\n0\nENDSEC\n0\nEOF\n"
            )
        };
        let (g, rep) = parse(&tri("100.05")).unwrap();
        assert_eq!((rep.gaps_closed, rep.open_pieces), (1, 0));
        assert!((g.w - 100.05).abs() < 1e-9);
        assert!(rep.outline_gap.is_none());
        // 0.6 mm is more than 0.5 mm: IM8 leaves it open, and IM14 closes it
        // as the outline's one gap, with a note.
        let (g, rep) = parse(&tri("100.6")).unwrap();
        assert_eq!((rep.gaps_closed, rep.open_pieces), (0, 0));
        assert!((g.w - 100.6).abs() < 1e-9);
        let [a, b] = rep.outline_gap.unwrap();
        assert!(((a[0] - b[0]).hypot(a[1] - b[1]) - 0.6).abs() < 1e-9);
        // Over 3 mm the pieces stay open.
        assert!(parse(&tri("103.5")).is_err());
    }

    /// IM14: an outline open in one place by more than 0.5 mm and up to 3 mm
    /// (a notch drawn without its flat bottom) is closed with a straight line
    /// when that makes the biggest contour, and the notes name the gap.
    #[test]
    fn an_outline_open_in_one_place_is_closed_with_a_note() {
        // A 100 × 50 plate with two V-notches on its top edge, each 10 wide and
        // 5 deep with a flat bottom 1.2 long, and two Ø4 holes. The right
        // notch's flat is missing. Lines in this order join into two chains
        // that meet at their starts, so the gap's ends are on different chains.
        // A notch's two sides; the left notch's flat comes last.
        let notch = |x: f64| [[x, 50.0, x + 4.4, 45.0], [x + 5.6, 45.0, x + 10.0, 50.0]];
        let mut lines = vec![[0.0, 50.0, 0.0, 0.0], [20.0, 50.0, 0.0, 50.0]];
        lines.extend(notch(20.0));
        lines.push([70.0, 50.0, 30.0, 50.0]);
        lines.extend(notch(70.0));
        lines.extend([[100.0, 50.0, 80.0, 50.0], [100.0, 0.0, 100.0, 50.0], [0.0, 0.0, 100.0, 0.0], [24.4, 45.0, 25.6, 45.0]]);
        let holes = [(50.0, 25.0), (80.0, 25.0)].map(|(x, y)| format!("0\nCIRCLE\n8\n0\n10\n{x}\n20\n{y}\n40\n2\n")).concat();
        let dxf = |l: &[[f64; 4]]| file(&format!("{holes}{}", l.iter().map(|a| line(*a)).collect::<String>()));
        let whole = 5000.0 - 2.0 * (10.0 + 1.2) / 2.0 * 5.0;
        for order in [lines.clone(), lines.iter().rev().copied().collect()] {
            let (g, rep) = parse(&dxf(&order)).unwrap();
            assert!((area(&g.outline) - whole).abs() < 1e-6, "{}", area(&g.outline));
            assert_eq!((g.holes.len(), rep.open_pieces, rep.outside_loops, rep.gaps_closed), (2, 0, 0, 0));
            let [a, b] = rep.outline_gap.unwrap();
            assert!(((a[0] - b[0]).hypot(a[1] - b[1]) - 1.2).abs() < 1e-9 && (a[1] - 45.0).abs() < 1e-9 && (b[1] - 45.0).abs() < 1e-9);
            let notes = crate::engine::import_notes("DEMO-001", &rep);
            assert_eq!(notes, vec!["DEMO-001: the outline was open by 1.20 mm at 75.0, 45.0 mm from the part's lower left; closed with a straight line, check it against the drawing".to_string()]);
        }
        // Both flats missing: open in two places, read as before (the biggest
        // closed contour, a hole, is the outline).
        let two: Vec<[f64; 4]> = lines.iter().copied().filter(|a| *a != [24.4, 45.0, 25.6, 45.0]).collect();
        let (g, rep) = parse(&dxf(&two)).unwrap();
        assert!(rep.outline_gap.is_none() && g.w < 5.0, "{} × {}", g.w, g.h);
        // A closed plate with an open C inside, its opening 2 mm: the C would
        // close a smaller contour, so it stays an open line.
        let rect = [[0.0, 0.0, 100.0, 0.0], [100.0, 0.0, 100.0, 50.0], [100.0, 50.0, 0.0, 50.0], [0.0, 50.0, 0.0, 0.0]].map(line).concat();
        let c = [[40.0, 20.0, 40.0, 30.0], [40.0, 30.0, 60.0, 30.0], [60.0, 30.0, 60.0, 20.0], [60.0, 20.0, 42.0, 20.0]].map(line).concat();
        let (g, rep) = parse(&file(&format!("{rect}{c}"))).unwrap();
        assert!((area(&g.outline) - 5000.0).abs() < 1e-6);
        assert_eq!((g.holes.len(), rep.open_kept, rep.outline_gap), (0, 1, None));
    }

    #[test]
    fn a_jagged_outline_indexes_without_huge_memory_and_answers_right() {
        // A 100 000-tooth saw: every tooth spans the full height.
        let n = 50_000;
        let mut saw: Vec<P> = vec![[0.0, -10.0]];
        for k in 0..n {
            saw.push([k as f64, 100.0]);
            saw.push([k as f64 + 0.5, 0.0]);
        }
        saw.push([n as f64, -10.0]);
        let idx = PolyIndex::new(&saw);
        let filed: usize = idx.rows.iter().map(Vec::len).sum();
        assert!(filed <= 16 * saw.len(), "{filed}");
        let plain = |p: P| {
            let mut inside = false;
            let m = saw.len();
            for i in 0..m {
                let (a, b) = (saw[i], saw[(i + m - 1) % m]);
                if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
                    inside = !inside;
                }
            }
            inside
        };
        for p in [[10.25, 50.0], [10.75, 99.0], [3.0, -5.0], [3.2, 0.0], [-1.0, 5.0], [100.0, 100.0]] {
            assert_eq!(idx.contains_counted(p, &mut 0), plain(p), "{p:?}");
        }
    }

    #[test]
    fn big_drawings_build_in_step_with_their_size() {
        // A 20 000-corner round outline, 5 000 separate loose lines and 5 000
        // small holes: each step finds its pieces through an index, so this
        // takes well under a second even in a debug build.
        let t0 = std::time::Instant::now();
        let n = 20_000;
        let ring: Vec<P> = (0..n).map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            [500.0 + 400.0 * a.cos(), 500.0 + 400.0 * a.sin()]
        }).collect();
        assert_eq!(triangulate(&ring).len(), n - 2);
        let mut d = Drawing::default();
        d.pieces.push(Piece { layer: "0".into(), pts: ring, closed: true, ..Default::default() });
        for k in 0..5_000 {
            let (x, y) = (300.0 + (k % 70) as f64 * 6.0, 300.0 + (k / 70) as f64 * 6.0);
            d.pieces.push(Piece { layer: "0".into(), pts: vec![[x, y], [x + 1.0, y], [x + 1.0, y + 1.0], [x, y + 1.0]], closed: true, ..Default::default() });
            d.pieces.push(Piece { layer: "0".into(), pts: vec![[2000.0 + k as f64 * 3.0, 0.0], [2001.0 + k as f64 * 3.0, 0.0]], closed: false, ..Default::default() });
        }
        let (g, rep) = build(&d, &BTreeMap::new()).unwrap();
        assert_eq!((g.holes.len(), rep.open_pieces), (5_000, 5_000));
        assert!(t0.elapsed().as_secs_f64() < 20.0, "{:?}", t0.elapsed());
    }

    #[test]
    fn arcs_stay_within_the_chord_error() {
        let pts = arc_points([0.0, 0.0], 50.0, 0.0, std::f64::consts::TAU);
        for w in pts.windows(2) {
            let mid = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
            let dev = 50.0 - (mid[0] * mid[0] + mid[1] * mid[1]).sqrt();
            assert!(dev <= ARC_CHORD_ERR + 1e-9, "deviation {dev}");
        }
    }

    #[test]
    fn sample_with_bulge_and_mark_layer() {
        let d = read(SAMPLE_DXF).unwrap();
        assert_eq!(d.layers().len(), 2);
        let (g, _) = build(&d, &sample_roles()).unwrap();
        assert_eq!(g.holes.len(), 2);
        assert_eq!(g.marks.len(), 1);
        assert!((g.w - 240.0).abs() < 0.5, "w = {}", g.w);
        // Leaving the marking layer out drops the mark.
        let (g2, _) = build(&d, &BTreeMap::from([("MARK".to_string(), LayerRole::Ignore)])).unwrap();
        assert!(g2.marks.is_empty());
    }

    #[test]
    fn export_reads_back_the_same_part() {
        let (g, _) = build(&read(SAMPLE_DXF).unwrap(), &sample_roles()).unwrap();
        let text = write(&g.outline, &g.holes, &g.marks);
        let d = read(&text).unwrap();
        let (g2, _) = build(&d, &BTreeMap::from([("MARK".to_string(), LayerRole::Mark)])).unwrap();
        assert_eq!(g2.holes.len(), g.holes.len());
        assert!((area(&g2.outline) - area(&g.outline)).abs() < 0.5);
        assert_eq!(g2.marks.len(), 1);
    }

    #[test]
    fn not_a_dxf_is_refused() {
        assert!(parse("hello").is_err());
    }

    #[test]
    fn an_inch_drawing_comes_in_at_its_real_size() {
        let mm = parse(SAMPLE_DXF).unwrap().0;
        let inch = parse(&format!("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n{SAMPLE_DXF}")).unwrap().0;
        assert!((inch.w - mm.w * 25.4).abs() < 1e-6 && (inch.h - mm.h * 25.4).abs() < 1e-6, "{} vs {}", inch.w, mm.w);
        // ... and its round holes stay round: within the chord error in mm.
        for h in &inch.holes {
            let n = h.len() as f64;
            let c = [h.iter().map(|q| q[0]).sum::<f64>() / n, h.iter().map(|q| q[1]).sum::<f64>() / n];
            let r = ((h[0][0] - c[0]).powi(2) + (h[0][1] - c[1]).powi(2)).sqrt();
            for k in 0..h.len() {
                let (a, b) = (h[k], h[(k + 1) % h.len()]);
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                let dev = r - ((mid[0] - c[0]).powi(2) + (mid[1] - c[1]).powi(2)).sqrt();
                assert!(dev <= ARC_CHORD_ERR + 1e-6, "hole r {r:.1}: chord {dev:.3} mm off");
            }
        }
    }

    #[test]
    fn small_holes_and_corner_radii_are_one_circle_or_arc() {
        // DX2: a 4" × 2" plate with 1/8" corner radii (bulges) and a 1/4"
        // hole. Each radius is one arc and the hole one circle, never a run
        // of short lines picked, led in or jointed one by one.
        let b = (std::f64::consts::FRAC_PI_2 / 4.0).tan();
        let v = [(0.125, 0.0, 0.0), (3.875, 0.0, b), (4.0, 0.125, 0.0), (4.0, 1.875, b), (3.875, 2.0, 0.0), (0.125, 2.0, b), (0.0, 1.875, 0.0), (0.0, 0.125, b)];
        let mut lw = String::from("0\nLWPOLYLINE\n8\n0\n90\n8\n70\n1\n");
        for (x, y, bulge) in v {
            lw += &format!("10\n{x}\n20\n{y}\n42\n{bulge}\n");
        }
        // A second 1/4" hole drawn as arcs of 116°, 116°, 116° and 12°: pieces
        // of different lengths on one circle stay one circle.
        let arcs: String = [(0.0, 116.0), (116.0, 232.0), (232.0, 348.0), (348.0, 360.0)].iter().map(|(a0, a1)| format!("0\nARC\n8\n0\n10\n3\n20\n1\n30\n0\n40\n0.125\n50\n{a0}\n51\n{a1}\n")).collect();
        let text = format!("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{lw}0\nCIRCLE\n8\n0\n10\n1\n20\n1\n30\n0\n40\n0.125\n{arcs}0\nENDSEC\n0\nEOF\n");
        let g = parse(&text).unwrap().0;
        assert_eq!(g.holes.len(), 2);
        let geo = crate::nest::Geo { outline: g.outline.clone(), fills: vec![], holes: g.holes.clone() };
        let el = crate::nest::elements_of(&geo);
        let kinds = |c: usize, k: crate::nest::ElemKind| el.iter().filter(|e| e.contour == c && e.kind == k).count();
        use crate::nest::ElemKind::*;
        for h in 0..2 {
            assert_eq!(el.iter().filter(|e| e.contour == h).count(), 1, "hole {h}: {:?}", el.iter().filter(|e| e.contour == h).map(|e| (e.kind, e.length)).collect::<Vec<_>>());
            assert_eq!(kinds(h, Circle), 1);
        }
        assert_eq!((kinds(2, Line), kinds(2, Arc)), (4, 4), "the outline: {:?}", el.iter().filter(|e| e.contour == 2).map(|e| (e.kind, e.length)).collect::<Vec<_>>());
        // The same plate drawn as LINEs and ARCs, each round corner split
        // 5° + 80° + 5°: still four lines and four arcs.
        let mut ents = String::new();
        for (x0, y0, x1, y1) in [(0.125, 0.0, 3.875, 0.0), (4.0, 0.125, 4.0, 1.875), (3.875, 2.0, 0.125, 2.0), (0.0, 1.875, 0.0, 0.125)] {
            ents += &format!("0\nLINE\n8\n0\n10\n{x0}\n20\n{y0}\n11\n{x1}\n21\n{y1}\n");
        }
        for (cx, cy, a) in [(3.875, 0.125, 270.0), (3.875, 1.875, 0.0), (0.125, 1.875, 90.0), (0.125, 0.125, 180.0)] {
            for (s, e) in [(0.0, 5.0), (5.0, 85.0), (85.0, 90.0)] {
                ents += &format!("0\nARC\n8\n0\n10\n{cx}\n20\n{cy}\n40\n0.125\n50\n{}\n51\n{}\n", a + s, a + e);
            }
        }
        let g = parse(&format!("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{ents}0\nENDSEC\n0\nEOF\n")).unwrap().0;
        let el = crate::nest::elements_of(&crate::nest::Geo { outline: g.outline.clone(), fills: vec![], holes: vec![] });
        let n = |k: crate::nest::ElemKind| el.iter().filter(|e| e.kind == k).count();
        assert_eq!((n(Line), n(Arc), el.len()), (4, 4, 8), "split corners: {:?}", el.iter().map(|e| (e.kind, e.length)).collect::<Vec<_>>());
        // Every circle, however small, bends less than a corner at each point.
        for d in [0.0625, 0.125, 0.25, 0.375, 0.4375, 0.5, 0.625] {
            let n = arc_segments(d * 25.4 / 2.0, std::f64::consts::TAU);
            assert!(360.0 / n as f64 <= 15.0 + 1e-9, "Ø{d}\": {n} pieces");
        }
    }
}
