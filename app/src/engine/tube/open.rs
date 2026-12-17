//! Outside and inside contours of angle and channel. The faces form one
//! ordered strip. Only the cross-section of the metal closes at the toes.
//! A separating cut follows the outside strip once (TU35–TU37).

use super::{CutPoint, Face, Section, Shape, TOL, TubePart, V3, add, dot, end_tool, end_x, fmt, mul, norm, sub};
use std::f64::consts::FRAC_PI_2;

impl Section {
    pub(super) fn check_open(&self) -> Result<(), String> {
        let (r, root, toe) = (self.corner_radius(), self.inner_corner(), self.toe_radius());
        for (name, radius) in [("Outside", r), ("Root", root), ("Toe", toe)] {
            if !radius.is_finite() || radius < 0.0 {
                return Err(format!("{name} radius must be zero or more in mm."));
            }
        }
        if toe > self.wall {
            return Err(format!(
                "Reduce the toe radius to the wall thickness ({} mm) or less.",
                fmt(self.wall)
            ));
        }
        if self.wall + root < r - 1e-9 {
            return Err(format!(
                "Increase the root radius to at least {} mm for this outside bend, or leave it blank.",
                fmt(r - self.wall)
            ));
        }
        for &face in self.shape.faces() {
            let (lo, hi) = self.flat_limits(face, true);
            if hi <= lo {
                return Err(format!(
                    "No flat remains on {}. Reduce the wall thickness or radii, or increase the section size.",
                    face.name()
                ));
            }
        }
        Ok(())
    }

    // TL181. Both ends of the strip have one unconnected edge. Return
    // the face, the tip of its outside surface and the free-edge normal.
    pub(super) fn tip(&self, last: bool) -> (V3, V3, V3) {
        let faces = self.shape.faces();
        let f = faces[if last { faces.len() - 1 } else { 0 }];
        let a = f.normal();
        let b = mul(f.across(), if last { -1.0 } else { 1.0 });
        (a, add(mul(a, self.face_out(f)), mul(b, self.half_span(f))), b)
    }

    pub(super) fn tip_normal(&self, last: bool) -> V3 {
        self.tip(last).2
    }

    pub(super) fn heel(&self, a: Face, b: Face) -> V3 {
        add(mul(a.normal(), self.face_out(a)), mul(b.normal(), self.face_out(b)))
    }

    /// Two pivots on a short web must not pass one another.
    pub(in crate::engine) fn turn_radius(&self, i: usize) -> f64 {
        let faces = self.shape.faces();
        let before = self.half_span(faces[i]) * if i == 0 { 2.0 } else { 1.0 };
        let after = self.half_span(faces[i+1]) * if i + 2 == faces.len() { 2.0 } else { 1.0 };
        self.corner_radius().max(1.5 * self.wall).min(before).min(after)
    }

    /// TL183. Farthest metal along a transverse direction. The long
    /// point of a compound mitre may be on either rounded toe. Inside
    /// roots are concave, so they never extend the supporting plane.
    pub(super) fn reach(&self, ky: f64, kz: f64) -> f64 {
        let dir = [0.0, ky, kz];
        let arc = |centre, a, b, r| {
            let (u, v) = (dot(a, dir), dot(b, dir));
            dot(centre, dir) + r * if u > 0.0 && v > 0.0 { u.hypot(v) } else { u.max(v) }
        };
        let r = self.corner_radius();
        let mut best = f64::NEG_INFINITY;
        for pair in self.shape.faces().windows(2) {
            let (a, b) = (pair[0].normal(), pair[1].normal());
            let centre = sub(self.heel(pair[0], pair[1]), mul(add(a, b), r));
            best = best.max(arc(centre, a, b, r));
        }
        for last in [false, true] {
            let t = self.toe_at(last);
            let (a, tip, b) = self.tip(last);
            let centre = sub(sub(tip, mul(a, self.wall - t)), mul(b, t));
            best = best.max(dot(tip, dir)).max(arc(centre, b, mul(a, -1.0), t));
        }
        best
    }

    /// Matching outside and inside stations, including flat or rounded
    /// toes. The outside point stays put while a rounded toe turns in.
    pub(super) fn strip(&self, inside: bool) -> Vec<([f64; 2], [f64; 2])> {
        let mut points = Vec::new();
        let mut push = |p: V3, n: V3| points.push(([p[1], p[2]], [n[1], n[2]]));
        let depth = if inside { self.wall } else { 0.0 };
        let r = if inside {
            self.inner_corner()
        } else {
            self.corner_radius()
        };
        for last in [false, true] {
            let toe = self.toe_at(last);
            let steps = if toe > 0.0 { 8 } else { 0 };
            if last {
                for pair in self.shape.faces().windows(2) {
                    let (a, b) = (pair[0].normal(), pair[1].normal());
                    let centre = sub(self.heel(pair[0], pair[1]), mul(add(a, b), r + depth));
                    for k in 0..=8 {
                        let normal = quarter(a, b, k, 8);
                        push(add(centre, mul(normal, r)), normal);
                    }
                }
            }
            let (a, tip, b) = self.tip(last);
            let centre = sub(sub(tip, mul(a, self.wall - toe)), mul(b, toe));
            for i in 0..=steps {
                if inside && steps > 0 {
                    let normal = quarter(mul(b, -1.0), a, if last { steps - i } else { i }, steps);
                    push(sub(centre, mul(normal, toe)), normal);
                } else {
                    push(sub(tip, mul(a, depth)), a);
                }
            }
        }
        points
    }
}

// Exact axes at either end keep sharp edges coincident.
fn quarter(a: V3, b: V3, i: usize, n: usize) -> V3 {
    if i == 0 {
        return a;
    }
    if i == n {
        return b;
    }
    let (sin, cos) = (FRAC_PI_2 * i as f64 / n as f64).sin_cos();
    add(mul(a, cos), mul(b, sin))
}

/// TL182, TU37. The tool can turn before the surface normal does. Aim
/// outwards from the bend pivot through the true profile, then apply
/// the end's inclination and bevel. No lead, over-travel or closing chord.
pub(super) fn end_path(part: &TubePart, right: bool) -> Vec<CutPoint> {
    let s = &part.section;
    let mut path = Vec::new();
    let mut push = |p: V3, normal, aim| {
        let p = [end_x(part, right, p[1], p[2]), p[1], p[2]];
        path.push(CutPoint {
            p,
            normal,
            tool: end_tool(part, right, aim),
        });
    };
    let (first, tip, _) = s.tip(false);
    push(tip, first, first);
    let r = s.corner_radius();
    // Chord tolerance plus enough samples for the tool to turn smoothly.
    let steps = if r > TOL {
        (FRAC_PI_2 / (2.0 * (1.0 - TOL / r).acos())).ceil() as usize
    } else {
        1
    };
    let steps = if r > 0.0 { steps.clamp(18, 4096) } else { 1 };
    let faces = s.shape.faces();
    for (i, pair) in faces.windows(2).enumerate() {
        let (a, b) = (pair[0].normal(), pair[1].normal());
        let q = s.heel(pair[0], pair[1]);
        let centre = sub(q, mul(add(a, b), r));
        let turn = s.turn_radius(i);
        let pivot = sub(q, mul(add(a, b), turn));
        let flank = |k: usize| turn - (turn - r) * k as f64 / 10.0;
        if turn > r {
            for k in 0..10 {
                let p = sub(q, mul(b, flank(k)));
                push(p, a, norm(sub(p, pivot)));
            }
        }
        for k in 0..=steps {
            let n = quarter(a, b, k, steps);
            let p = add(centre, mul(n, r));
            push(p, n, norm(sub(p, pivot)));
        }
        if turn > r {
            for k in (0..10).rev() {
                let p = sub(q, mul(a, flank(k)));
                push(p, b, norm(sub(p, pivot)));
            }
        }
    }
    let (last, tip, _) = s.tip(true);
    push(tip, last, last);
    // TL184. Drawing X runs opposite LT8 X. The drawing start (high
    // machine X) enters an L at the bottom toe, separation at the side.
    if right != matches!(s.shape, Shape::Angle | Shape::CChannelMirrored) {
        path.reverse();
    }
    super::cope::cut(part,right,path)
}

#[cfg(test)]
mod tests {
    use super::super::{
        EndCut, Feature, Kind, On, Skin, dist, end_path, flat_at, mesh, path_length, problems, shortest, unrolled,
    };
    use super::*;

    fn part(shape: Shape, r: f64, root: f64, toe: f64) -> TubePart {
        let s = Section::with_radii(shape, 80.0, Some(50.0), 4.0, Some(r), Some(root), Some(toe)).unwrap();
        TubePart::new("DEMO-OPEN", 0, "Steel", s, 300.0, 2).unwrap()
    }

    #[test]
    fn open_dimensions_leave_metal_and_usable_flats() {
        let shape = Shape::Channel;
        let s = Section::new(shape, 100.0, Some(40.0), 4.0, None).unwrap();
        assert_eq!((s.corner_radius(), s.inner_corner(), s.toe_radius()), (0.0, 0.0, 0.0));
        assert_eq!(s.flat_limits(Face::Side, true), (-16.0, 20.0));
        assert_eq!(s.flat_limits(Face::OtherSide, true), (-20.0, 16.0));
        assert_eq!(s.flat_limits(Face::Bottom, true), (-46.0, 46.0));
        assert!(Section::new(shape, 8.0, Some(40.0), 4.0, None).is_err());
        assert!(Section::new(Shape::Angle, 8.0, Some(40.0), 4.0, None).is_ok());
        assert!(Section::new(Shape::CChannel, 60.0, Some(8.0), 4.0, None).is_err());
        assert!(Section::new(shape, 60.0, None, 4.0, None).is_err());
        let radii = |r, root, toe| Section::with_radii(shape, 60.0, Some(40.0), 4.0, Some(r), Some(root), Some(toe));
        for (r, root, toe) in [
            (0.0, 5.0, 4.1),
            (-1.0, 0.0, 0.0),
            (8.0, 1.0, 0.0),
            (0.0, 26.0, 0.0),
            (0.0, f64::NAN, 1.0),
        ] {
            assert!(radii(r, root, toe).is_err());
        }
        let p = part(shape, 9.0, 6.0, 2.0);
        assert_eq!(p.section.flat_limits(Face::Side, false), (-16.0, 25.0));
        assert_eq!(p.section.flat_limits(Face::Side, true), (-15.0, 23.0));
    }

    #[test]
    fn drawing_start_uses_the_entry_toe_of_the_high_x_trim() {
        use Shape::*;
        for (shape, start, separation) in [
            (Angle, [40.0, -25.0], [-40.0, 25.0]),
            (AngleMirrored, [-40.0, -25.0], [40.0, 25.0]),
            (Channel, [-40.0, 25.0], [40.0, 25.0]),
            (CChannel, [40.0, 25.0], [40.0, -25.0]),
            (CChannelMirrored, [-40.0, 25.0], [-40.0, -25.0]),
        ] {
            let p = part(shape, 0.0, 6.0, 2.0);
            assert_eq!(end_path(&p, false)[0].p[1..], start, "{shape:?}");
            assert_eq!(end_path(&p, true)[0].p[1..], separation, "{shape:?}");
        }
    }

    #[test]
    fn toes_and_heel_turns_follow_the_actual_opening() {
        use Shape::*;
        let (h, w) = (25.0, 40.0);
        for (shape, start, end, length) in [
            (Angle, [-w, h], [w, -h], 130.0),
            (AngleMirrored, [-w, -h], [w, h], 130.0),
            (Channel, [-w, h], [w, h], 180.0),
            (CChannel, [w, h], [w, -h], 210.0),
            (CChannelMirrored, [-w, -h], [-w, h], 210.0),
        ] {
            let p = part(shape, 0.0, 6.0, 2.0);
            let mut left = end_path(&p, false);
            let right = end_path(&p, true);
            assert_eq!(p.section.perimeter(), length);
            assert!((path_length(&left) - length).abs() < 1e-9);
            assert!(left.len() == right.len() && left.len() >= 4);
            for (a, b) in left.iter().zip(right.iter().rev()) {
                assert_eq!((&a.p[1..], a.tool, a.normal), (&b.p[1..], b.tool, b.normal));
                assert_eq!((a.p[0], b.p[0]), (0.0, p.length));
            }
            if left[0].p[1..] != start {
                left.reverse();
            }
            assert_eq!(left[0].p[1..], start);
            assert_eq!(left.last().unwrap().p[1..], end);
            let mut heels = 0;
            for w in left.windows(2) {
                assert!(dot(w[0].tool, w[1].tool) > 0.99);
                if w[0].normal != w[1].normal {
                    assert_eq!(w[0].p, w[1].p);
                    assert_eq!(w[0].tool, w[1].tool);
                    assert!((w[0].tool[1].abs() - 0.5f64.sqrt()).abs() < 1e-9);
                    heels += 1;
                }
            }
            assert_eq!(heels, shape.faces().len() - 1);
        }
    }

    #[test]
    fn features_and_flat_view_share_only_existing_faces() {
        for shape in Shape::ALL.into_iter().filter(|s| s.is_open()) {
            let mut p = part(shape, 8.0, 5.0, 2.0);
            let bands = unrolled(&p);
            assert_eq!(bands.len(), shape.faces().len());
            for face in Face::ALL {
                let f = Feature {
                    lead: None,
                    finish: None,
                    entry_angle: None,
                    tabs: None,
                    kind: Kind::Hole { diameter: 6.0 },
                    along: 100.0,
                    across: 0.0,
                    on: On::Face(face),
                };
                let Some(i) = shape.faces().iter().position(|&g| g == face) else {
                    assert!(p.add_feature(f).unwrap_err().contains("open"));
                    continue;
                };
                assert_eq!(bands[i].name, face.name());
                let k = p.add_feature(f).unwrap();
                let path = super::super::cut_path(&p, k);
                assert_eq!(flat_at(&p, path[0].p, path[0].normal).0, i);
                assert!(problems(&p).is_empty());
                let (lo, hi) = p.section.flat_limits(face, true);
                for (x, valid) in [(lo + 3.0, true), (hi - 3.0, true), (lo + 2.9, false), (hi - 2.9, false)] {
                    p.features[k].across = x;
                    assert_eq!(problems(&p).is_empty(), valid);
                }
                p.features[k].across = 0.0;
            }
        }
    }

    #[test]
    fn end_mesh_area_excludes_the_opening_and_includes_the_root_and_toes() {
        for shape in Shape::ALL.into_iter().filter(|s| s.is_open()) {
            for (r, root, toe) in [(0.0, 0.0, 0.0), (0.0, 6.0, 3.0), (9.0, 5.0, 4.0)] {
                let p = part(shape, r, root, toe);
                let s = &p.section;
                let joins = (shape.faces().len() - 1) as f64;
                let length = shape.faces().iter().map(|&f| s.half_span(f) * 2.0).sum::<f64>();
                let expected = s.wall * (length - joins * s.wall)
                    + (1.0 - std::f64::consts::FRAC_PI_4) * (joins * (root * root - r * r) - 2.0 * toe * toe);
                let area = mesh(&p)
                    .iter()
                    .filter(|t| t.skin == Skin::End && t.n[0] < 0.0)
                    .map(|t| {
                        let [a, b, c] = t.p;
                        0.5 * ((b[1] - a[1]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[1] - a[1])).abs()
                    })
                    .sum::<f64>();
                assert!(
                    (area - expected).abs() < 1.0,
                    "{shape:?} area {area}, expected {expected}"
                );
            }
        }
    }

    #[test]
    fn compound_mitres_use_extreme_metal_in_each_direction() {
        let mut angle = part(Shape::Angle, 0.0, 6.0, 0.0);
        assert_eq!(angle.section.reach(1.0, 1.0), 19.0);
        assert_eq!(angle.section.reach(-1.0, -1.0), 65.0);
        angle
            .set_ends(
                std::array::from_fn(|_| EndCut {
                    top: 45.0,
                    side: -45.0,
                    bevel: 0.0,
                    ..Default::default()
                }),
            )
            .unwrap();
        assert!((shortest(&angle) - 132.0).abs() < 1e-9);
        for shape in Shape::ALL.into_iter().filter(|s| s.is_open()) {
            for (top, side) in [(32.0, 22.0), (32.0, -22.0), (-32.0, -22.0), (-32.0, 22.0)] {
                let mut p = part(shape, 8.0, 5.0, 3.0);
                p.set_ends(std::array::from_fn(|_| EndCut { top, side, bevel: 0.0, ..Default::default() })).unwrap();
                let tris = mesh(&p);
                let (min, max) = tris
                    .iter()
                    .flat_map(|t| t.p)
                    .map(|v| v[0])
                    .fold((p.length, 0.0f64), |(a, b), x| (a.min(x), b.max(x)));
                assert!(min >= -1e-8 && max <= p.length + 1e-8);
                assert!(min < 0.04 && max > p.length - 0.04);
                for q in end_path(&p, true) {
                    assert!((dist(q.tool, [0.0; 3]) - 1.0).abs() < 1e-9);
                    assert!(dot(q.tool, super::super::end_normal(&p, true)).abs() < 1e-9);
                }
            }
        }
    }
}
