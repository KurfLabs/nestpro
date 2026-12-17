//! TU29–TU31. A review program for one native design or one nested bar.
//! All cut points use the drawing frame. Controller-specific CAM and
//! technology are separate inputs to the machine post (TUB-12, TUB-13).

use super::bars;
use super::tube::{self, TubePart};
use serde::Serialize;

pub const MAX_POINTS: usize = 250_000;
const EPS: f64 = 1e-6;

#[derive(Clone, Debug, Serialize)]
pub struct Program {
    pub format: &'static str,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program_name: Option<String>,
    pub warning: &'static str,
    pub units: &'static str,
    pub frame: &'static str,
    pub section: tube::Section,
    pub material_id: usize,
    pub material: String,
    /// The length of the single part or of the whole stock bar.
    pub length: f64,
    pub cut_length: f64,
    pub mark_length: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leftover: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stock_ref: Option<String>,
    /// TU343. Orientation for the operator to check on the stock.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weld_position: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep: Option<bool>,
    pub pieces: Vec<Placement>,
    pub cuts: Vec<Cut>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Placement {
    pub name: String,
    pub reversed: bool,
    /// Order quantity, independent of how many are on this particular bar.
    pub ordered: u32,
    pub start: f64,
    pub end: f64,
    pub ends: [tube::EndCut; 2],
    /// The previous separation also makes this start.
    pub shared: bool,
    /// Shorter advance for a pair of nested mitres, in mm.
    pub gain: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Cut {
    /// One-based index into the pieces in this program.
    pub piece: usize,
    pub kind: &'static str,
    /// TU37. A toe-to-toe cut has two distinct endpoints.
    pub closed: bool,
    /// TU52. Retained spans, indexed from 1 in points.
    pub tabs: Vec<tube::TabSpan>,
    pub label: String,
    pub length: f64,
    pub points: Vec<Point>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Point {
    pub position: tube::V3,
    /// Laser state from this point to the next one.
    pub cut_to_next: bool,
    pub mark_to_next:bool,
    pub tool: tube::V3,
    pub normal: tube::V3,
}

impl Program {
    fn new(p: &TubePart, stock: Option<&bars::Bar>) -> Self {
        let mut section = p.section.clone();
        if !section.shape.fixed_radius() {
            section.corner = Some(section.corner_radius());
        }
        if section.shape.is_open() {
            section.root = Some(section.inner_corner());
            section.toe = Some(section.toe_radius());
        }
        Self {
            format: "nestpro-tube-review-v1",
            program_name: None,
            kind: if stock.is_some() { "bar" } else { "part" },
            warning: "Offline review only. These nominal paths do not include leads, compensation, machine settings or collision checks. Do not load on a machine.",
            units: "mm",
            frame: "X from left end along tube, Y across, Z up. Positions on outside surface, normals outward, tool toward head. Pieces numbered from 1.",
            section,
            material_id: p.material,
            material: super::material::name_or(p.material, if p.material_name.is_empty() { "Unknown" } else { &p.material_name }),
            length: stock.map_or(p.length, |b| b.length),
            cut_length: 0.0,
            mark_length:0.,
            leftover: stock.map(|b| b.leftover),
            stock_ref: stock.and_then(|b| b.stock_ref.clone()),
            weld_position: p.weld.map(tube::Weld::label),
            keep: stock.map(|b| b.keep),
            pieces: vec![],
            cuts: vec![],
        }
    }

    pub fn summary(&self) -> String {
        let n = self.pieces.len();
        let what = if self.kind == "bar" { "Bar" } else { "Part" };
        let marks=self.cuts.iter().filter(|c|c.kind=="mark").count();
        let mut message=format!("{what} · {n} {} · {} cuts · {} mm of cut", if n == 1 { "piece" } else { "pieces" }, self.cuts.len()-marks, tube::fmt(self.cut_length));
        if marks>0 {message.push_str(&format!(" · {marks} marks · {} mm of marking",tube::fmt(self.mark_length)))}
        message
    }

    pub fn point_count(&self) -> usize {
        self.cuts.iter().map(|c| c.points.len()).sum()
    }

    /// TU30. Use the editor's cut order, long-point origin and both
    /// vectors at each sample. Only the position changes on a bar.
    fn append(&mut self, p: &TubePart, start: f64, shared: bool, gain: f64, reversed:bool, budget: &mut usize) -> Result<(), String> {
        self.pieces.push(Placement {
            name: p.name.clone(),
            ordered: p.qty,
            reversed,
            start,
            end: start + p.length,
            ends: p.ends.clone(),
            shared,
            gain,
        });
        let run = tube::run(p);
        if run.cuts.len() != p.features.len() + 2 {
            return Err(format!("{} has an incomplete cut. Check the part in Part 3D.", p.name));
        }
        for mut c in run.cuts {
            let kind = match c.cut {
                tube::Cut::Start if shared => continue,
                tube::Cut::Start => "start",
                tube::Cut::Feature(k) if p.features[k].kind.scrap_split()=>"scrap-split",
                tube::Cut::Feature(_) if c.marking=>"mark",
                tube::Cut::Feature(_) => "feature",
                tube::Cut::Separation => "separation",
            };
            *budget = budget.checked_sub(c.path.len()).ok_or_else(too_many)?;
            // On a round section the last point at 360° can differ from
            // the first by a few ulps. Close the exported loop exactly.
            let closed = c.path.first().zip(c.path.last()).is_some_and(|(a, b)| {
                a.p.iter().zip(b.p).all(|(x, y)| (x - y).abs() < 1e-9)
            });
            let expect_closed=match c.cut{
                tube::Cut::Feature(k)=>p.features[k].kind.closed(),
                _=>!p.section.shape.is_open(),
            };
            if !c.length.is_finite() || c.length <= 0.0 || c.path.len() < (if !expect_closed || c.marking {2}else{3}) || closed != expect_closed {
                return Err(format!("{} has an invalid {} path. Check it in Part 3D.", p.name, c.cut.name(p)));
            }
            if closed {
                let last = c.path.len() - 1;
                c.path[last] = c.path[0];
            }
            let mut points = Vec::with_capacity(c.path.len());
            let last = c.path.len() - 1;
            let mut tab = 0;
            for (i, q) in c.path.into_iter().enumerate() {
                let mut position = q.p;
                position[0] += start;
                if position.into_iter().chain(q.tool).chain(q.normal).any(|v| !v.is_finite()) || q.p[0] < -EPS || q.p[0] > p.length + EPS {
                    return Err(format!("{} has a point outside its cut range. Check it in Part 3D.", p.name));
                }
                while c.tabs.get(tab).is_some_and(|t| i + 1 >= t.last_point) {
                    tab += 1;
                }
                let cut_to_next = i < last && c.tabs.get(tab).is_none_or(|t| i + 1 < t.first_point);
                points.push(Point { position, cut_to_next:cut_to_next && !c.marking,mark_to_next:cut_to_next && c.marking, tool: q.tool, normal: q.normal });
            }
            if c.marking {self.mark_length+=c.length}else{self.cut_length+=c.length}
            self.cuts.push(Cut { piece: self.pieces.len(), kind, closed, tabs: c.tabs, label: c.cut.name(p), length: c.length, points });
        }
        Ok(())
    }
}

fn too_many() -> String {
    format!("This review program exceeds {MAX_POINTS} path points. Reduce the feature count or program fewer pieces at once.")
}

/// TU31, TU413. Shared by review and pattern expansion.
pub const MAX_FEATURES: usize = 512;

/// TU31. Saved geometry can bypass the editor. Bound dimensions before
/// sampling curves, especially a long feature wrapped on a small tube.
pub(super) fn check(p: &TubePart) -> Result<(), String> {
    if let Some(readings) = p.flat_readings {
        readings.check(&p.section)?;
    }
    p.check_end_readings()?;
    let s = &p.section;
    if p.features.len() > MAX_FEATURES || p.length > 100_000.0 || s.width.max(s.height) > 10_000.0 {
        return Err("Review supports up to 512 features, 100000 mm length and 10000 mm section sizes per part.".into());
    }
    let mut checked = bars::check_part(p)?;
    let mut n = tube::end_path(p, false).len() + tube::end_path(p, true).len();
    for (k, f) in p.features.iter().enumerate() {
        checked.add_feature(f.clone())?;
        if checked.features[k] != *f {
            return Err("Check the feature angles in Part 3D.".into());
        }
        let (x, y) = f.kind.reach();
        if x > p.length || y > s.perimeter() || f.along.abs() > p.length || f.across.abs() > s.perimeter() {
            return Err(format!("{} extends past the tube. Move or resize it in Part 3D.", f.label()));
        }
        // A round-tube path crosses the feature twice, with short
        // chords. Reject huge spans even before allocating one path.
        if s.shape == tube::Shape::Round && 4.0 * x > (8.0 * s.width / 2.0 * tube::TOL).sqrt().max(0.2) * MAX_POINTS as f64 {
            return Err(too_many());
        }
        n += tube::cut_path(p, k).len();
        if n > MAX_POINTS {
            return Err(too_many());
        }
    }
    if let Some(problem) = tube::problems(p).first() {
        return Err(format!("{} Review the part in Part 3D.", problem.text));
    }
    Ok(())
}

/// TU29. One part is one copy, even when several were ordered.
pub fn part(p: &TubePart) -> Result<Program, String> {
    check(p).map_err(|e| format!("{} — {e}", p.name))?;
    let mut program = Program::new(p, None);
    let mut budget = MAX_POINTS;
    program.append(p, 0.0, false, 0., false, &mut budget)?;
    Ok(program)
}

/// TU30. Plan::check has verified every position, quantity and profile.
/// Inspect the geometry of only the designs used on this bar.
pub(super) fn bar(parts: &[TubePart], b: &bars::Bar) -> Result<Program, String> {
    let drawings = check_spacing(parts, b)?;
    let mut program = Program::new(drawings.get(b.pieces.first().ok_or("Nest this empty bar again.")?), Some(b));
    program.weld_position = b.weld_position(parts)?;
    let mut checked = std::collections::HashSet::new();
    let mut budget = MAX_POINTS;
    for piece in &b.pieces {
        let p = drawings.get(piece);
        if checked.insert((piece.part, piece.reversed)) {
            check(p).map_err(|e| format!("{} — {e}", p.name))?;
        }
        program.append(p, piece.start, piece.shared, piece.gain, piece.reversed, &mut budget)?;
    }
    Ok(program)
}

/// TU30, TU229. The plan and the nominal review must refuse the same duplicate cut.
pub(super) fn check_spacing<'a>(parts: &'a [TubePart], b: &bars::Bar) -> Result<bars::Drawings<'a>, String> {
    let drawings = bars::Drawings::new(parts, &b.pieces)?;
    let mut square_end: Option<f64> = None;
    let mut previous: Option<&bars::Piece> = None;
    for piece in &b.pieces {
        let p = drawings.get(piece);
        // TU646. An overlapping axial range needs a matching pair
        // across the material. Only a single plane can supply a start.
        if !piece.gain.is_finite() || piece.gain < 0. || (piece.end - piece.start - p.length).abs() > EPS {
            return Err("Check part lengths and mitre savings. Nest bars again.".into());
        }
        if piece.gain > 0. || piece.shared || previous.is_some_and(|prev| piece.start < prev.end - EPS) {
            let prev = previous.ok_or("The first piece needs its own start. Nest bars again.")?;
            if piece.gain == 0. {
                if !piece.shared
                    || !drawings.get(prev).ends[1].is_square()
                    || !p.ends[0].can_share_start()
                    || (piece.start - prev.end).abs() > EPS
                {
                    return Err("Check the preceding separation and start. Nest bars again.".into());
                }
            } else {
                let gap = piece.start - prev.end + piece.gain;
                let s = bars::Settings {
                    mitres: if piece.shared { bars::Mitres::Share } else { bars::Mitres::Fit },
                    gap: gap.max(0.),
                    ..Default::default()
                };
                let joint = bars::mitres::pair(drawings.get(prev), p, &s);
                if joint.is_none_or(|v| v.shared != piece.shared || (v.gain - piece.gain).abs() > EPS)
                    || !gap.is_finite()
                    || if piece.shared { gap.abs() > EPS } else { gap <= EPS }
                {
                    return Err("Check the mitres, start positions and the part gap. Nest bars again.".into());
                }
            }
        }
        previous = Some(piece);
        if !piece.shared && p.ends[0].is_square() && square_end.is_some_and(|x| (piece.start - x).abs() <= EPS) {
            return Err("Two square ends would be cut twice at the same position. Enable Share square ends or increase the part gap, then nest again.".into());
        }
        square_end = p.ends[1].is_square().then_some(piece.end);
    }
    Ok(drawings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tube::{EndCut, Face, Feature, Kind, On, Section, Shape};

    fn design(shape: Shape) -> TubePart {
        let s = Section::new(shape, 50.0, Some(30.0), 2.0, None).unwrap();
        let mut p = TubePart::new("DEMO-RAIL", 0, "Steel", s, 200.0, 2).unwrap();
        let face = if shape.faces().contains(&Face::Side) { Face::Side } else { shape.faces()[0] };
        p.add_feature(Feature { finish: None, lead: None, entry_angle: None, tabs: None, kind: Kind::Hole { diameter: 10.0 }, on: On::Face(face), along: 70.0, across: 0.0 }).unwrap();
        p
    }

    #[test]
    fn one_piece_follows_part_3d_for_both_ends_and_the_feature() {
        for shape in Shape::ALL {
            let mut p = design(shape);
            p.set_end(true, EndCut { top: 12.0, side: 8.0, bevel: 20.0, ..Default::default() }).unwrap();
            let program = part(&p).unwrap();
            assert_eq!(program.pieces.len(), 1);
            assert_eq!(program.pieces[0].ordered, 2);
            assert_eq!(program.cuts.len(), 3);
            let run = tube::run(&p);
            assert_eq!(program.point_count(), run.cuts.iter().map(|c| c.path.len()).sum::<usize>());
            for (cut, original) in program.cuts.iter().zip(run.cuts) {
                assert_eq!(cut.label, original.cut.name(&p));
                assert_eq!(cut.length, original.length);
                assert_eq!(cut.closed, !shape.is_open() || cut.kind == "feature");
                assert_eq!(cut.points.first().unwrap().position == cut.points.last().unwrap().position, cut.closed);
                for (point, q) in cut.points.iter().zip(original.path) {
                    for (v, expected) in point.position.into_iter().chain(point.normal).chain(point.tool).zip(q.p.into_iter().chain(q.normal).chain(q.tool)) {
                        assert!((v - expected).abs() < 1e-9);
                    }
                }
            }
            let json = serde_json::to_value(&program).unwrap();
            assert_eq!(json["format"], "nestpro-tube-review-v1");
            assert_eq!(json["kind"], "part");
            assert!(json["warning"].as_str().unwrap().contains("Do not load"));
            assert_eq!(json["cuts"][1]["kind"], "feature");
        }
    }

    #[test]
    fn stock_offsets_translate_paths_and_only_a_common_cut_removes_a_start() {
        let p = design(Shape::Square);
        let one = part(&p).unwrap();
        let parts = [p];
        for common in [false, true] {
            let settings = bars::Settings { common, ..Default::default() };
            let nest = bars::nest(&parts, &settings).unwrap();
            let program = bar(&parts, &nest[0]).unwrap();
            let second = settings.trim + parts[0].length + if common { 0.0 } else { settings.gap };
            assert_eq!(program.pieces[1].start, second);
            assert_eq!(program.pieces[1].shared, common);
            assert_eq!(program.cuts.len(), if common { 5 } else { 6 });
            let hole = &program.cuts[program.cuts.len() - 2];
            assert_eq!((hole.piece, hole.kind), (2, "feature"));
            for (q, local) in hole.points.iter().zip(&one.cuts[1].points) {
                assert_eq!(q.position[0], local.position[0] + second);
                assert_eq!(q.position[1..], local.position[1..]);
                assert_eq!(q.tool, local.tool);
                assert_eq!(q.normal, local.normal);
            }
            let expected = 2.0 * one.cut_length - if common { one.cuts[0].length } else { 0.0 };
            assert!((program.cut_length - expected).abs() < 1e-8);
        }
    }

    #[test]
    fn reject_bad_geometry_without_blocking_an_unrelated_bar() {
        let mut parts = [design(Shape::Square), design(Shape::Round)];
        parts[1].features[0].along = 0.0;
        let nest = bars::nest(&parts, &bars::Settings::default()).unwrap();
        assert!(bar(&parts, &nest[0]).is_ok());
        let err = bar(&parts, &nest[1]).unwrap_err();
        assert!(err.contains("Feature 1") && err.contains("Part 3D"), "{err}");
        parts[0].qty = 0;
        assert_eq!(part(&parts[0]).unwrap().pieces[0].ordered, 0);
        parts[0].features[0].along = f64::NAN;
        assert!(part(&parts[0]).is_err());
    }

    #[test]
    fn refuse_two_cuts_at_the_same_square_end() {
        let parts = [design(Shape::Square)];
        let settings = bars::Settings { gap: 0.0, common: false, ..Default::default() };
        let nest = bars::nest(&parts, &settings).unwrap();
        assert!(bar(&parts, &nest[0]).unwrap_err().contains("Share square ends"));
    }

    #[test]
    fn bound_path_sizes_before_generating_a_long_wrapped_slot() {
        let mut p = design(Shape::Round);
        p.section = Section::new(Shape::Round, 1.0, None, 0.1, None).unwrap();
        p.length = 80_000.0;
        p.features[0].along = 40_000.0;
        p.features[0].kind = Kind::Slot { length: 79_000.0, width: 0.1, angle: 0.0 };
        assert!(part(&p).unwrap_err().contains("path points"));
    }
}
