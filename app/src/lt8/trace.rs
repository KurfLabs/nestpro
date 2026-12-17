//! TU55. Inspect what the post prepared, after corrections, face joins
//! and row selection. A controller can still choose conditional cycles.
//! Trace collection must never change a point or a line of the program.
use super::{Geo, Pt, V3, face, geo};
use crate::engine::tubecam::CamContour;
use serde::Serialize;

#[derive(Clone, Copy, PartialEq)]
pub enum Level {
    Off,
    Summary,
    Points,
}

impl Level {
    pub fn review(points: bool) -> Self {
        if points { Self::Points } else { Self::Summary }
    }
}

#[derive(Serialize)]
pub struct Cut {
    pub number: usize,
    pub operation: &'static str,
    /// TL143. Code emitted by the post, zero when suppressed.
    pub kerf_side: u8,
    /// TL270. These two declarations belong to the supplied path.
    pub cam_kerf_requested: bool,
    pub cam_kerf_applied: bool,
    /// Incoming travel, before and after the LT8 turn checks.
    pub requested_head_down: bool,
    pub head_down: bool,
    /// One-based, inclusive, from the first setup line to the cut terminator.
    pub program_lines: [usize; 2],
    pub restarts: super::restart::Review,
    pub steady_rest: crate::lt8calc::rest::Position,
    pub setup: super::setup::Review,
    pub motion: super::motion::Review,
    pub x_range_mm: [f64; 2],
    pub from_mm: V3,
    pub to_mm: V3,
    pub height_sample_mm: Option<V3>,
    /// TL421–422. Entry references the first sample. The head extent can
    /// include a second orientation at the same material point.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height_sample_tool: Option<V3>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turned_sample_tool: Option<V3>,
    pub turn_degrees: f64,
    pub max_head_tilt_degrees: f64,
    /// TU227. Head lean on a cut is independent of the move into it.
    pub rapid_cut: bool,
    pub release_face: Option<usize>,
    pub points: usize,
    pub faces: Vec<Face>,
}

/// TU256. Captured when the post chooses the row. A special row may
/// have the same number as an automatically selected one.
#[derive(Clone, Copy, Default, Debug, PartialEq, Serialize)]
#[serde(tag = "basis", rename_all = "kebab-case")]
pub enum RowSelection {
    #[default]
    Marking,
    ContourOverride,
    FaceOverride,
    Automatic {
        by_face: bool,
        angle_degrees: f64,
        band: i64,
        corner: bool,
        speed_level: u8,
    },
}

impl RowSelection {
    pub fn description(self) -> String {
        match self {
            Self::Marking => "Marking row".into(),
            Self::ContourOverride => "Contour override".into(),
            Self::FaceOverride => "Special face row".into(),
            Self::Automatic { by_face, angle_degrees, band, corner, speed_level } => {
                let source = if by_face { "Face" } else { "Contour" };
                let how = if corner { "corner +3".to_string() } else { format!("flat at level {speed_level}") };
                format!("{source} {}°  ·  Band {band}, {how}", super::num3(angle_degrees))
            }
        }
    }
}

#[derive(Serialize)]
pub struct Face {
    pub role: &'static str,
    pub code: u16,
    pub assigned_row: i64,
    pub row_selection: RowSelection,
    /// TU255. Angle to the surface used for per-face parameter bands.
    /// Independent of axial head tilt and the contour's projected angle.
    pub max_surface_angle_degrees: f64,
    pub tracking: bool,
    pub point_count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<Point>,
}

/// TU318. Geometry of the preceding endpoint before a small gap
/// was closed to the next face. The trace shows the corrected move.
#[derive(Clone, Debug, Serialize)]
pub struct BeforeJoin {
    pub position_mm: V3,
    pub tool: V3,
    pub normal: V3,
    pub gap_mm: f64,
    pub tool_gap_deg: f64,
}

#[derive(Serialize)]
pub struct Point {
    pub position_mm: V3,
    pub tool: V3,
    pub normal: V3,
    pub turn_degrees: f64,
    /// A switch request at this point. Zero leaves the state alone.
    pub laser_switch: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<Box<super::motion::Link>>,
    pub joined: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_wall_mm: Option<f64>,
    /// TU815. A CAM point estimate. Keep separate from stock rays.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prepared_wall_mm: Option<f64>,
    /// TL207. An explicit blank on a scrap split, distinct from missing data.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub split_gauge_unset: bool,
    /// TU312. Recorded in a saved file or estimated in a new study.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cam_front_degrees: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before_join: Option<Box<BeforeJoin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stock: Option<crate::engine::tube::Wall>,
}

fn role(kind: u16, optional: bool, mark: bool) -> &'static str {
    match kind {
        face::JOINT if optional => "Optional tab",
        face::JOINT => "Tab",
        face::SCRAP_SPLIT => "Scrap split",
        face::LEAD_ARC => "Arc lead",
        face::LEAD_OUTSIDE => "Outside lead",
        face::EXIT_OUTSIDE => "Outside exit",
        5..=7 => "Restart lead",
        1..=9 => "Lead",
        20..=29 => "Exit",
        _ if mark => "Mark",
        _ => "Cut",
    }
}

pub(super) fn capture(
    level: Level,
    source: &CamContour,
    g: &Geo,
    sample: Option<&Pt>,
    number: usize,
    lines: [usize; 2],
    setup: crate::lt8calc::CutSettings,
) -> Cut {
    let operation = match source.kind {
        geo::MARK => "Mark",
        geo::OPEN_EDGE if source.trim_kind == 2 => "Open start",
        geo::OPEN_EDGE if source.trim_kind == 1 => "Open separation",
        geo::OPEN_EDGE => "Open end",
        geo::OPEN => "Open cut",
        geo::TRIM => "End cut",
        _ => "Closed cut",
    };
    let mut cut = Cut {
        number,
        operation,
        kerf_side: setup.kerf_side,
        cam_kerf_requested: source.cam_kerf_requested,
        cam_kerf_applied: source.cam_kerf_applied,
        requested_head_down: setup.requested_head_down,
        head_down: setup.head_down,
        program_lines: lines,
        restarts: Default::default(),
        steady_rest: Default::default(),
        setup: Default::default(),
        motion: Default::default(),
        x_range_mm: [g.xmin, g.xmax],
        from_mm: g.start().p,
        to_mm: g.end().p,
        height_sample_mm: sample.map(|p| p.p),
        height_sample_tool: sample.map(|p| p.v),
        turned_sample_tool: setup.sample_turn,
        turn_degrees: 0.0,
        max_head_tilt_degrees: 0.0,
        rapid_cut: setup.rapid_cut,
        release_face: g.release_face.map(|i| i + 1),
        points: 0,
        faces: Vec::with_capacity(g.faces.len()),
    };
    let mut previous = g.start().a;
    for f in &g.faces {
        let mut path = Vec::new();
        if level == Level::Points {
            path.reserve(f.pts.len());
        }
        for q in &f.pts {
            cut.turn_degrees += (q.a - previous + 180.0).rem_euclid(360.0) - 180.0;
            previous = q.a;
            let tilt = q.v[0].abs().atan2(q.v[1].hypot(q.v[2])).to_degrees();
            cut.max_head_tilt_degrees = cut.max_head_tilt_degrees.max(tilt);
            if level == Level::Points {
                path.push(Point {
                    position_mm: q.p,
                    tool: q.v,
                    normal: q.n,
                    turn_degrees: q.a,
                    laser_switch: q.laser,
                    output: None,
                    joined: q.join,
                    saved_wall_mm: q.saved_wall,
                    prepared_wall_mm: q.prepared_wall,
                    split_gauge_unset: q.split_gauge_unset,
                    cam_front_degrees: q.cam_front,
                    before_join: q.before_join.clone(),
                    stock: None,
                });
            }
        }
        cut.points += f.pts.len();
        cut.faces.push(Face {
            role: role(f.kind, f.tab.optional, g.marked),
            code: f.kind,
            assigned_row: f.row,
            row_selection: f.row_selection,
            max_surface_angle_degrees: f.cone_max,
            tracking: f.sensor,
            point_count: f.pts.len(),
            path,
        });
    }
    cut
}

/// TU173. Work on an existing trace after writing the program. A
/// surface mark, an off move or travel in free space has no through cut.
pub fn inspect_stock(cuts: &mut [Cut], section: &crate::engine::tube::Section) {
    let inside = section.inside();
    for c in cuts {
        if c.operation == "Mark" {
            continue;
        }
        for f in &mut c.faces {
            if !matches!(f.code, 1..=3 | 5..=10 | face::SCRAP_SPLIT) {
                continue;
            }
            for q in &mut f.path {
                q.stock = if q.tool[0].abs() > 1e-9
                    && matches!(c.operation, "Open start" | "Open separation" | "Open end")
                {
                    section.end_wall(&inside, q.position_mm, q.tool).map(|(w, _)| w)
                } else {
                    inside.travel(q.position_mm, q.tool)
                };
            }
        }
    }
}

impl Cut {
    /// TU421. Return neighboring positions with a printed command in
    /// this cut. The point numbers include reference samples.
    pub fn printed_neighbors(&self, point: usize) -> (Option<usize>, Option<usize>) {
        let mut previous = None;
        for (k, p) in self.faces.iter().flat_map(|f| &f.path).enumerate() {
            if !p.output.as_ref().is_some_and(|v| !v.spans.is_empty()) {
                continue;
            }
            if k > point {
                return (previous, Some(k));
            }
            if k < point {
                previous = Some(k)
            }
        }
        (previous, None)
    }

    /// Point numbers in the review include face starts and joins. A
    /// repeated coordinate can carry a different row, switch or normal.
    pub fn at(&self, mut point: usize) -> Option<(usize, &Face, &Point)> {
        for (i, f) in self.faces.iter().enumerate() {
            if point < f.point_count {
                return f.path.get(point).map(|p| (i + 1, f, p));
            }
            point -= f.point_count;
        }
        None
    }
}
