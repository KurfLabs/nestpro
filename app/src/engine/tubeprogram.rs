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
    pub warning: &'static str,
    pub units: &'static str,
    pub frame: &'static str,
    pub section: tube::Section,
    pub material_id: usize,
    pub material: String,
    /// The length of the single part or of the whole stock bar.
    pub length: f64,
    pub cut_length: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leftover: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep: Option<bool>,
    pub pieces: Vec<Placement>,
    pub cuts: Vec<Cut>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Placement {
    pub name: String,
    /// Order quantity, independent of how many are on this particular bar.
    pub ordered: u32,
    pub start: f64,
    pub end: f64,
    pub ends: [tube::EndCut; 2],
    /// The previous separation also makes this start.
    pub shared: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Cut {
    /// One-based index into the pieces in this program.
    pub piece: usize,
    pub kind: &'static str,
    pub label: String,
    pub length: f64,
    pub points: Vec<Point>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Point {
    pub position: tube::V3,
    pub tool: tube::V3,
    pub normal: tube::V3,
}

impl Program {
    fn new(p: &TubePart, stock: Option<&bars::Bar>) -> Self {
        let mut section = p.section.clone();
        if section.shape != tube::Shape::Round {
            section.corner = Some(section.corner_radius());
        }
        Self {
            format: "nestpro-tube-review-v1",
            kind: if stock.is_some() { "bar" } else { "part" },
            warning: "Offline review only. These nominal paths do not include leads, compensation, machine settings or collision checks. Do not load on a machine.",
            units: "mm",
            frame: "X from left end along tube, Y across, Z up. Positions on outside surface, normals outward, tool toward head. Pieces numbered from 1.",
            section,
            material_id: p.material,
            material: if p.material_name.is_empty() { super::material::name_or(p.material, "Unknown") } else { p.material_name.clone() },
            length: stock.map_or(p.length, |b| b.length),
            cut_length: 0.0,
            leftover: stock.map(|b| b.leftover),
            keep: stock.map(|b| b.keep),
            pieces: vec![],
            cuts: vec![],
        }
    }

    pub fn summary(&self) -> String {
        let n = self.pieces.len();
        let what = if self.kind == "bar" { "Bar" } else { "Part" };
        format!("{what} · {n} {} · {} cuts · {} mm of cut", if n == 1 { "piece" } else { "pieces" }, self.cuts.len(), tube::fmt(self.cut_length))
    }

    pub fn point_count(&self) -> usize {
        self.cuts.iter().map(|c| c.points.len()).sum()
    }

    /// TU30. Use the editor's cut order, long-point origin and both
    /// vectors at each sample. Only the position changes on a bar.
    fn append(&mut self, p: &TubePart, start: f64, shared: bool, budget: &mut usize) -> Result<(), String> {
        self.pieces.push(Placement { name: p.name.clone(), ordered: p.qty, start, end: start + p.length, ends: p.ends, shared });
        let run = tube::run(p);
        if run.cuts.len() != p.features.len() + 2 {
            return Err(format!("{} has an incomplete cut. Check the part in Part 3D.", p.name));
        }
        for mut c in run.cuts {
            let kind = match c.cut {
                tube::Cut::Start if shared => continue,
                tube::Cut::Start => "start",
                tube::Cut::Feature(_) => "feature",
                tube::Cut::Separation => "separation",
            };
            *budget = budget.checked_sub(c.path.len()).ok_or_else(too_many)?;
            // On a round section the last point at 360° can differ from
            // the first by a few ulps. Close the exported loop exactly.
            let closed = c.path.first().zip(c.path.last()).is_some_and(|(a, b)| {
                a.p.iter().zip(b.p).all(|(x, y)| (x - y).abs() < 1e-9)
            });
            if !c.length.is_finite() || c.length <= 0.0 || c.path.len() < 3 || !closed {
                return Err(format!("{} has an invalid {} path. Check it in Part 3D.", p.name, c.cut.name(p)));
            }
            let last = c.path.len() - 1;
            c.path[last] = c.path[0];
            let mut points = Vec::with_capacity(c.path.len());
            for q in c.path {
                let mut position = q.p;
                position[0] += start;
                if position.into_iter().chain(q.tool).chain(q.normal).any(|v| !v.is_finite()) || q.p[0] < -EPS || q.p[0] > p.length + EPS {
                    return Err(format!("{} has a point outside its cut range. Check it in Part 3D.", p.name));
                }
                points.push(Point { position, tool: q.tool, normal: q.normal });
            }
            self.cut_length += c.length;
            self.cuts.push(Cut { piece: self.pieces.len(), kind, label: c.cut.name(p), length: c.length, points });
        }
        Ok(())
    }
}

fn too_many() -> String {
    format!("This review program exceeds {MAX_POINTS} path points. Reduce the feature count or program fewer pieces at once.")
}

/// TU31. Saved geometry can bypass the editor. Bound dimensions before
/// sampling curves, especially a long feature wrapped on a small tube.
fn check(p: &TubePart) -> Result<(), String> {
    let s = &p.section;
    if p.qty == 0 {
        return Err("Set a positive order quantity before creating a program.".into());
    }
    if p.features.len() > 512 || p.length > 100_000.0 || s.width.max(s.height) > 10_000.0 {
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
    program.append(p, 0.0, false, &mut budget)?;
    Ok(program)
}

/// TU30. A single bar can contain several designs but must have one
/// section and material. Only inspect designs used on this bar.
pub fn bar(parts: &[TubePart], b: &bars::Bar) -> Result<Program, String> {
    let stale = "The bar no longer fits its parts. Nest bars again before creating a program.";
    let Some(first) = b.pieces.first().and_then(|piece| parts.get(piece.part)) else {
        return Err("Choose a populated bar or nest bars again.".into());
    };
    if !b.length.is_finite() || b.length <= 0.0 || !b.leftover.is_finite() || b.leftover < 0.0 {
        return Err(stale.into());
    }
    let mut program = Program::new(first, Some(b));
    let mut copies = std::collections::HashMap::<usize, u32>::new();
    let mut budget = MAX_POINTS;
    let mut end = 0.0;
    let mut square = false;
    for piece in &b.pieces {
        let p = parts.get(piece.part).ok_or(stale)?;
        let count = copies.entry(piece.part).or_default();
        if *count == 0 {
            check(p).map_err(|e| format!("{} — {e}", p.name))?;
            if !bars::compatible(first, p) {
                return Err(stale.into());
            }
        }
        *count += 1;
        let left = piece.start - bars::allowance(p, false);
        let right = piece.end + bars::allowance(p, true);
        if *count > p.qty || !left.is_finite() || !right.is_finite() || left < end - EPS || right > b.length + EPS
            || (piece.start + p.length - piece.end).abs() > EPS
            || piece.start >= piece.end
        {
            return Err(stale.into());
        }
        let coincident = square && p.ends[0].is_square() && (piece.start - end).abs() <= EPS;
        if piece.shared != coincident {
            return Err(if piece.shared {
                stale.into()
            } else {
                "Two square ends would be cut twice at the same position. Enable Share square ends or increase the part gap, then nest again.".into()
            });
        }
        program.append(p, piece.start, piece.shared, &mut budget)?;
        end = right;
        square = p.ends[1].is_square();
    }
    if end + b.leftover > b.length + EPS {
        return Err(stale.into());
    }
    Ok(program)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tube::{EndCut, Face, Feature, Kind, On, Section, Shape};

    fn design(shape: Shape) -> TubePart {
        let s = Section::new(shape, 50.0, Some(30.0), 2.0, None).unwrap();
        let mut p = TubePart::new("DEMO-RAIL", 0, "Steel", s, 200.0, 2).unwrap();
        p.add_feature(Feature { kind: Kind::Hole { diameter: 10.0 }, on: On::Face(Face::Side), along: 70.0, across: 0.0 }).unwrap();
        p
    }

    #[test]
    fn one_piece_follows_part_3d_for_both_ends_and_the_feature() {
        for shape in Shape::ALL {
            let mut p = design(shape);
            p.set_end(true, EndCut { top: 12.0, side: 8.0, bevel: 20.0 }).unwrap();
            let program = part(&p).unwrap();
            assert_eq!(program.pieces.len(), 1);
            assert_eq!(program.pieces[0].ordered, 2);
            assert_eq!(program.cuts.len(), 3);
            let run = tube::run(&p);
            assert_eq!(program.point_count(), run.cuts.iter().map(|c| c.path.len()).sum::<usize>());
            for (cut, original) in program.cuts.iter().zip(run.cuts) {
                assert_eq!(cut.label, original.cut.name(&p));
                assert_eq!(cut.length, original.length);
                assert_eq!(cut.points.first().unwrap().position, cut.points.last().unwrap().position);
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
    fn reject_bad_geometry_or_stale_layout_without_blocking_an_unrelated_bar() {
        let mut parts = [design(Shape::Square), design(Shape::Round)];
        parts[1].features[0].along = 0.0;
        let nest = bars::nest(&parts, &bars::Settings::default()).unwrap();
        assert!(bar(&parts, &nest[0]).is_ok());
        let err = bar(&parts, &nest[1]).unwrap_err();
        assert!(err.contains("Feature 1") && err.contains("Part 3D"), "{err}");
        let mut stale = nest[0].clone();
        stale.pieces[1].shared = true;
        assert!(bar(&parts, &stale).is_err());
        stale.pieces[1].shared = false;
        stale.pieces[1].start -= 10.0;
        stale.pieces[1].end -= 10.0;
        assert!(bar(&parts, &stale).is_err());
        parts[0].qty = 1;
        assert!(bar(&parts, &nest[0]).is_err());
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
