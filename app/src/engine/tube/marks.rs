//! TU84–88. One continuous mark per operation. Pen-up portions of a
//! label are moves between strokes, never part of an engraved path.
use super::{Feature, Kind, On, Section, Shape, TubePart, inside, segments_meet};
type Point = [f64; 2];
pub const MAX_MARK_POINTS: usize = 4096;

#[derive(Clone, Debug)]
pub struct Label {
    pub text: String,
    pub height: f64,
    pub angle: f64,
    pub on: On,
    pub along: f64,
    pub across: f64,
}

pub fn parse_mark(s: &str) -> Result<Vec<Point>, String> {
    let mut out = vec![];
    for item in s.split_whitespace() {
        let (a, b) =
            item.split_once(',').ok_or("Give pairs of millimetres separated by spaces, for example 0,0 10,0 10,5.")?;
        let parse = |s: &str| s.parse::<f64>().map_err(|_| "Use numbers in every mark point, for example 0,0 10,0.");
        out.push([parse(a)?, parse(b)?]);
        if out.len() > MAX_MARK_POINTS {
            break;
        }
    }
    check(&out)?;
    Ok(out)
}

pub(super) fn check(points: &[Point]) -> Result<(), String> {
    if !(2..=MAX_MARK_POINTS).contains(&points.len()) {
        return Err(format!(
            "Give 2 to {MAX_MARK_POINTS} points in a continuous mark. Repeat the first point to close it."
        ));
    }
    if !points.iter().flatten().all(|v| v.is_finite() && v.abs() <= 100_000.) {
        return Err("Use finite mark coordinates within 100000 mm of the anchor.".into());
    }
    let mut length = 0.;
    for pair in points.windows(2) {
        let d = (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]);
        if d <= 1e-7 {
            return Err("Two consecutive mark points coincide. Remove one of them.".into());
        }
        length += d;
    }
    if length > 200_000. {
        return Err("Divide marks longer than 200000 mm into shorter strokes.".into());
    }
    Ok(())
}

pub(super) fn bounds(points: &[Point]) -> [Point; 2] {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for q in points {
        for i in 0..2 {
            lo[i] = lo[i].min(q[i]);
            hi[i] = hi[i].max(q[i]);
        }
    }
    [lo, hi]
}

impl Kind {
    pub fn marking(&self) -> bool {
        matches!(self, Self::Mark { .. })
    }
    pub fn closed(&self) -> bool {
        match self {
            Self::ScrapSplit{..} => false,
            Self::Mark { points, .. } => points.len() >= 3 && points.first() == points.last(),
            _ => true,
        }
    }
    pub(crate) fn limits(&self) -> [Point; 2] {
        if let Self::Mark { points, .. } | Self::Contour {points} = self {
            return bounds(points);
        }
        let (u, v) = self.reach();
        [[-u, -v], [u, v]]
    }
}

impl TubePart {
    pub fn mark_length(&self) -> f64 {
        self.features
            .iter()
            .filter(|f| f.kind.marking())
            .map(|f| super::feature_path(&self.section, f).cut_length())
            .sum::<f64>()
            + 0.
    }

    /// TU86. Expand the font as a unit, then centre each stroke for
    /// independent editing. No part of a rejected label is added.
    pub fn add_label(&mut self, label: &Label) -> Result<std::ops::Range<usize>, String> {
        let text = label.text.as_str();
        if text.trim().is_empty() || text.chars().count() > 64 {
            return Err("Use 1 to 64 characters for the part label.".into());
        }
        if let Some(c) = text.chars().find(|c| !c.is_ascii_alphanumeric() && !" -+=.,:/#_()*".contains(*c)) {
            return Err(format!("The marking font has no {c:?}. Use letters A to Z, numbers, spaces or -+=.,:/#_()*."));
        }
        let h = label.height;
        if !h.is_finite() || h <= 0. || !label.angle.is_finite() {
            return Err("Give a positive text height and a finite angle.".into());
        }
        let (s, c) = label.angle.to_radians().sin_cos();
        let width = crate::font::width(text, h);
        let origin = [(s * h - c * width) * 0.5, (-c * h - s * width) * 0.5];
        let strokes = crate::font::strokes(text, origin, h, label.angle);
        let first = self.features.len();
        if first + strokes.len() > 512 {
            return Err("This label would exceed 512 features. Shorten it or use fewer strokes.".into());
        }
        let mut on = label.on;
        if self.section.shape == Shape::Round {
            if let On::Face(face) = on {
                on = On::Around(face.angle());
            }
            if let On::Around(_) = on {
                if label.across != 0. {
                    return Err("Use Around for a wrapped label and set Across to zero.".into());
                }
                let (lo, hi) = strokes
                    .iter()
                    .flatten()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q[1]), hi.max(q[1])));
                if hi - lo >= self.section.perimeter() - 1e-6 {
                    return Err("The label wraps a full turn. Reduce height or change its angle.".into());
                }
            }
        }
        let mut add = Vec::with_capacity(strokes.len());
        for mut points in strokes {
            let [lo, hi] = bounds(&points);
            let [dx, dy] = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
            for q in &mut points {
                q[0] -= dx;
                q[1] -= dy
            }
            let (on, across) = match on {
                On::Around(a) => (On::Around(a - (2. * dy / self.section.width).to_degrees()), 0.),
                _ => (on, label.across + dy),
            };
            add.push(self.fit(Feature {
                kind: Kind::Mark { points, joins: Default::default(), heights: Default::default() },
                on,
                along: label.along + dx,
                across,
                lead: None,
                finish: None,
                entry_angle: None,
                tabs: None,
            })?);
        }
        if add.is_empty() {
            return Err("The label needs at least one visible character.".into());
        }
        let mut preview = self.clone();
        preview.features.extend(add);
        if let Some(p) = super::problems(&preview).into_iter().find(|p| p.feature >= first) {
            return Err(format!("Move or resize the label. {}", p.text));
        }
        self.features = preview.features;
        Ok(first..self.features.len())
    }
}

/// A mark enclosing a hole is valid. Only a stroke that touches the
/// opening or lies inside it needs correction.
pub(super) fn touches(s: &Section, mark: &[Point], hole: &[Point]) -> bool {
    let crossing = |shift: f64| {
        let at = |p: Point| [p[0], p[1] + shift];
        mark.first().is_some_and(|p| inside(at(*p), hole))
            || mark.windows(2).any(|l| hole.windows(2).any(|edge| segments_meet(at(l[0]), at(l[1]), edge[0], edge[1])))
    };
    if s.shape != Shape::Round {
        return crossing(0.);
    }
    let c = s.perimeter();
    let centre = |pts: &[Point]| {
        let [lo, hi] = bounds(pts);
        (lo[1] + hi[1]) * 0.5
    };
    let nearest = ((centre(hole) - centre(mark)) / c).round();
    [nearest, nearest - 1., nearest + 1.].into_iter().any(|k| crossing(k * c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{
        tube::{self, Face, Tabs},
        tubeprogram,
    };

    fn piece(shape: Shape) -> TubePart {
        let s = Section::new(shape, 80., Some(50.), 3., None).unwrap();
        TubePart::new("DEMO", 1, "Steel", s, 300., 1).unwrap()
    }

    fn stroke(on: On, path: &str) -> Feature {
        Feature { kind: Kind::Mark { points: parse_mark(path).unwrap(), joins: Default::default(), heights: Default::default() }, on, along: 120., across: 0., finish: None, lead: None, entry_angle: None, tabs: None }
    }

    #[test]
    fn only_mark_the_stroke_on_every_available_face() {
        for shape in Shape::ALL {
            for &face in shape.faces() {
                let mut p = piece(shape);
                let on = On::Face(face);
                let blank = tube::run(&p);
                let mut f = stroke(on, "0,0 10,0 10,4");
                f.tabs = Some(Tabs { positions: vec![], count: 1, width: 1., position: 50., optional: false });
                assert!(p.add_feature(f).is_err());
                p.add_feature(stroke(on, "0,0 10,0 10,4")).unwrap();
                let run = tube::run(&p);
                assert_eq!(blank.pierces(), run.pierces());
                assert_eq!(blank.cut_length(), run.cut_length());
                assert!((run.mark_length() - 14.).abs() < 0.01);
                assert_eq!(run.cuts[1].start, run.cuts[1].pierce);
                let program = tubeprogram::part(&p).unwrap();
                let m = &program.cuts[1];
                assert_eq!(m.kind, "mark");
                assert!(!m.closed);
                assert!(m.points.iter().all(|q| !q.cut_to_next));
                assert!(!m.points.last().unwrap().mark_to_next);
                assert!(m.points[..m.points.len() - 1].iter().all(|q| q.mark_to_next));
                assert!((program.mark_length - p.mark_length()).abs() < 1e-8);
                assert!(tube::mesh(&p).iter().all(|t| !matches!(t.skin, tube::Skin::Hole | tube::Skin::InsideHole)));
            }
        }
    }

    #[test]
    fn crossing_a_hole_and_marking_in_a_hole_fail_even_across_the_seam() {
        for (shape, on, other) in [
            (Shape::Channel, On::Face(Face::Side), On::Face(Face::Side)),
            (Shape::Round, On::Around(359.), On::Around(1.)),
        ] {
            let mut p = piece(shape);
            p.add_feature(Feature { kind: Kind::Hole { diameter: 12. }, on, along: 120., across: 0., finish: None, lead: None, entry_angle: None, tabs: None })
                .unwrap();
            let n = p.add_feature(stroke(other, "-10,-10 -10,10 10,10 10,-10 -10,-10")).unwrap();
            assert!(tube::problems(&p).is_empty());
            assert!(tubeprogram::part(&p).unwrap().cuts[n + 1].closed);
            for path in ["-2,0 2,0", "-8,0 9,0", "0,0 20,2"] {
                p.change_feature(n, stroke(other, path)).unwrap();
                assert!(!tube::problems(&p).is_empty(), "{shape:?} {path}");
                assert!(tubeprogram::part(&p).is_err());
            }
        }
    }

    #[test]
    fn labelled_pieces_keep_every_stroke_or_none() {
        let mut p = piece(Shape::Angle);
        let mut label =
            Label { text: "a1".into(), height: 10., angle: 90., on: On::Face(Face::Side), along: 150., across: 0. };
        let range = p.add_label(&label).unwrap();
        assert_eq!(range.len(), crate::font::strokes("A1", [0.; 2], 10., 90.).len());
        let before = p.features.clone();
        for bad in [
            Label { along: 0., ..label.clone() },
            Label { across: 24., ..label.clone() },
            Label { text: "@".into(), ..label.clone() },
            Label { text: " ".into(), ..label.clone() },
            Label { text: "X".repeat(65), ..label.clone() },
            Label { height: f64::NAN, ..label.clone() },
        ] {
            assert!(p.add_label(&bad).is_err());
            assert_eq!(before, p.features);
        }
        let mut p = piece(Shape::Round);
        label.on = On::Around(359.);
        p.add_label(&label).unwrap();
        assert!(p.features.iter().any(|q| matches!(q.on,On::Around(a) if a<15.)));
        assert!(p.features.iter().any(|q| matches!(q.on,On::Around(a) if a>345.)));
        label.on = On::Projected(90.);
        label.across = 3.;
        label.along = 210.;
        p.add_label(&label).unwrap();
        assert!(tubeprogram::part(&p).is_ok());
        label.on = On::Around(0.);
        assert!(p.add_label(&label).is_err());
    }

    #[test]
    fn reject_broken_and_oversize_paths() {
        for path in ["", "12,0", "1,2 1,2", "1,2 NaN,0", "1,2 0,1,2", "1 0,1", "0,0 0,100001", "0,0 0,100000 0,-100000"]
        {
            assert!(parse_mark(path).is_err(), "{path}");
        }
        assert!(parse_mark(&"0,0 1,1 ".repeat(MAX_MARK_POINTS / 2 + 1)).is_err());
    }
}
