//! TU170–173. Follow the direction into the section, opposite to the
//! vector towards the head. Distances are measured along that line.
//! This is the uncut bar, without any end treatment or removed pieces.
use super::{Section, Shape, V3, add, dot, mul, sub};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Wall {
    pub through_mm: f64,
    /// From the original contact, not from the first exit.
    pub next_wall_mm: Option<f64>,
}

#[derive(Debug)]
enum Edge {
    Flat { normal: V3, at: f64, across: V3, lo: f64, hi: f64 },
    Root { centre: V3, r: f64, a: V3, b: V3 },
    Toe { centre: V3, r: f64, face: V3, tip: V3 },
    Bore(f64),
}

#[derive(Debug)]
pub struct Inside(Vec<Edge>);

impl Section {
    // TU837. At a free edge a tilted ray may leave through the
    // narrow face of a toe before reaching the main inside surface.
    // Count only the finite land between the outside and toe radius.
    pub(crate) fn toe_exit(&self, p: V3, tool: V3) -> Option<f64> {
        if !self.shape.is_open() {
            return None;
        }
        let mut exit = f64::INFINITY;
        for last in [false, true] {
            let (normal, end, along) = self.tip(last);
            let rate = dot(tool, along);
            if rate >= -EPS {
                continue;
            }
            let d = dot(sub(p, end), along) / rate;
            let depth = dot(sub(end, p), normal) + d * dot(tool, normal);
            if d >= -EPS && depth >= -EPS && depth <= self.wall - self.toe_at(last) + EPS {
                exit = exit.min(d.max(0.));
            }
        }
        exit.is_finite().then_some(exit)
    }

    // TU840. Measure the first exit at this exact contact. A free
    // edge can have zero travel. Keep that distinct from no crossing.
    pub(crate) fn end_wall(&self, inside: &Inside, p: V3, v: V3) -> Option<(Wall, bool)> {
        let bore = inside.travel(p, v);
        if let Some(t) = self.toe_exit(p, v)
            && bore.is_none_or(|w| t < w.through_mm)
        {
            return Some((Wall { through_mm: t, next_wall_mm: None }, true));
        }
        bore.map(|w| (w, false))
    }

    pub(in crate::engine) fn end_exit(&self, inside: &Inside, p: V3, v: V3) -> Option<(f64, bool)> {
        self.end_wall(inside, p, v).map(|(wall, toe)| (wall.through_mm, toe))
    }

    pub fn inside(&self) -> Inside {
        if self.shape == Shape::Round {
            return Inside(vec![Edge::Bore(self.width / 2. - self.wall)]);
        }
        let open = self.shape.is_open();
        let faces = self.shape.boundary_faces();
        let r = self.inner_corner();
        let inset = self.wall + r;
        let mut edges = Vec::with_capacity(8);
        for (i, &face) in faces.iter().enumerate() {
            let normal = face.normal();
            let (lo, hi) = if open {
                self.flat_limits(face, true)
            } else {
                let half = self.half_span(face) - inset;
                (-half, half)
            };
            edges.push(Edge::Flat { normal, at: self.face_out(face) - self.wall, across: face.across(), lo, hi });
            if r > 0. && (!open || i + 1 < faces.len()) {
                let next = faces[(i + 1) % faces.len()];
                let b = next.normal();
                let centre = sub(self.heel(face, next), mul(add(normal, b), inset));
                edges.push(Edge::Root { centre, r, a: normal, b });
            }
        }
        if open {
            for last in [false, true] {
                let r = self.toe_at(last);
                if r == 0. { continue; }
                let (face, p, tip) = self.tip(last);
                let centre = sub(sub(p, mul(face, self.wall - r)), mul(tip, r));
                edges.push(Edge::Toe { centre, r, face, tip });
            }
        }
        Inside(edges)
    }
}

const EPS: f64 = 1e-7;

impl Inside {
    /// A positive sign means that continuing into the section leaves
    /// metal. The reverse crossing indicates a possible further wall.
    pub fn travel(&self, p: V3, tool: V3) -> Option<Wall> {
        let scale = tool[1].hypot(tool[2]);
        if !scale.is_finite() || scale < 1e-8 || !p.into_iter().chain(tool).all(f64::is_finite) {
            return None;
        }
        let ratio = scale.hypot(tool[0]) / scale;
        let ray = [0., tool[1] / scale, tool[2] / scale];
        let mut exit = f64::INFINITY;
        let mut next = f64::INFINITY;
        let mut hit = |distance: f64, sign: f64| {
            if distance < -EPS {
                return;
            }
            if sign > EPS {
                exit = exit.min(distance.max(0.));
            } else if sign < -EPS {
                next = next.min(distance);
            }
        };
        for edge in &self.0 {
            let (centre, r) = match *edge {
                Edge::Flat { normal, at, across, lo, hi } => {
                    let sign = dot(ray, normal);
                    if sign.abs() < EPS {
                        continue;
                    }
                    let distance = (dot(p, normal) - at) / sign;
                    let u = dot(p, across) - distance * dot(ray, across);
                    if u >= lo - EPS && u <= hi + EPS {
                        hit(distance, sign)
                    }
                    continue;
                }
                Edge::Bore(r) => ([0.; 3], r),
                Edge::Toe { centre, r, .. } | Edge::Root { centre, r, .. } => (centre, r),
            };
            let delta = sub(p, centre);
            let projection = dot(delta, ray);
            let cross = delta[1] * ray[2] - delta[2] * ray[1];
            if cross.abs() > r + EPS {
                continue;
            }
            // At a free toe, rounding at a tangent must not produce a
            // pair of spurious crossings on opposite sides of the tip.
            let half = if matches!(edge, Edge::Toe { .. }) && (r - cross.abs()).abs() <= 1e-10 {
                0.
            } else {
                ((r - cross.abs()) * (r + cross.abs())).max(0.).sqrt()
            };
            for distance in [projection - half, projection + half] {
                let radial = sub(delta, mul(ray, distance));
                let sign = dot(ray, radial);
                match *edge {
                    Edge::Root { a, b, .. } if dot(radial, a) >= -EPS && dot(radial, b) >= -EPS => hit(distance, sign),
                    Edge::Toe { face, tip, .. } if dot(radial, face) <= EPS && dot(radial, tip) >= -EPS => {
                        // At the extreme toe the two roots coincide.
                        // Use the supporting face to distinguish the sides.
                        // TU838. With a fully rounded toe, the starting
                        // point can lie on the arc. Crossing into metal
                        // there is the entry, not a second wall.
                        if distance.abs() <= EPS
                            && half >= EPS
                            && sign > EPS
                            && dot(radial, face).abs() <= EPS
                            && dot(ray, face) > EPS
                        {
                            continue;
                        }
                        hit(distance, if half < EPS { dot(ray, face) } else { -sign });
                    }
                    Edge::Bore(_) => hit(distance, sign),
                    _ => {}
                }
            }
        }
        if !exit.is_finite() || next <= exit + EPS {
            return None;
        }
        Some(Wall { through_mm: exit * ratio, next_wall_mm: next.is_finite().then_some(next * ratio) })
    }
}

// TU843. Use the drawing path before a target has been selected.
// The post can add stops. Check its final contacts separately.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct EndWalls {
    pub tilted_points: usize,
    pub toe_exits: usize,
    pub unresolved: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_unresolved: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_unresolved_mm: Option<V3>,
    pub max_through_mm: f64,
    pub max_overhang_mm: f64,
    pub allowance_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
}
impl EndWalls {
    pub fn inspect(part: &super::TubePart, right: bool) -> Option<Self> {
        let e = &part.ends[usize::from(right)];
        if e.radial || (e.top == 0. && e.side == 0. && e.bevel == 0.) {
            return None;
        }
        let path = super::end_path(part, right);
        let s = &part.section;
        let inside = s.inside();
        let mut result = Self { allowance_mm: crate::engine::bars::allowance(part, right), ..Default::default() };
        let side = if right { "Right" } else { "Left" };
        for (i, q) in path.iter().enumerate() {
            if q.tool[0].abs() <= 1e-9 {
                continue;
            }
            result.tilted_points += 1;
            let Some((length, toe)) = s.end_exit(&inside, q.p, q.tool) else {
                result.unresolved += 1;
                result.first_unresolved.get_or_insert(i + 1);
                result.first_unresolved_mm.get_or_insert(q.p);
                continue;
            };
            result.toe_exits += usize::from(toe);
            let x = q.p[0] - length * q.tool[0];
            result.max_through_mm = result.max_through_mm.max(length);
            result.max_overhang_mm = result.max_overhang_mm.max(if right { x - part.length } else { -x });
        }
        result.issue = if let Some(i) = result.first_unresolved {
            Some(format!(
                "{side} end · {} tilted points have no verified exit. Check drawing point {i}, the root and the tool direction.",
                result.unresolved
            ))
        } else if path.is_empty() {
            Some(format!("{side} end · No path to check. Check the end position and start."))
        } else if result.max_overhang_mm > result.allowance_mm + 0.001 {
            Some(format!(
                "{side} end · The wall reaches {:.3} mm past the drawing. Review the {:.3} mm allowance.",
                result.max_overhang_mm, result.allowance_mm
            ))
        } else {
            None
        };
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Face, norm};
    use super::*;
    use std::f64::consts::SQRT_2;

    fn check(value: Option<Wall>, through: f64, next: Option<f64>) {
        let w = value.unwrap();
        assert!((w.through_mm - through).abs() < 1e-7, "{w:?} expected {through}");
        match (w.next_wall_mm, next) {
            (Some(a), Some(b)) => assert!((a - b).abs() < 1e-7, "{a} expected {b}"),
            (a, b) => assert_eq!(a, b),
        }
    }

    #[test]
    fn tilted_drawing_walls_distinguish_a_missing_heel_from_a_supported_exit() {
        use super::super::{EndCut, TubePart};
        let s = Section::with_radii(Shape::Angle, 116., Some(75.), 2., Some(0.), Some(4.), Some(2.)).unwrap();
        let mut p = TubePart::new("DEMO", 1, "FE", s, 500., 1).unwrap();
        assert!(EndWalls::inspect(&p, false).is_none());
        let left = EndCut { top: 30., side: -15., bevel: 10., ..Default::default() };
        let right = EndCut { bevel: 17., ..Default::default() };
        p.set_ends([left, right]).unwrap();
        let a = EndWalls::inspect(&p, false).unwrap();
        let b = EndWalls::inspect(&p, true).unwrap();
        assert!(a.unresolved > 0 && a.first_unresolved.is_some() && a.issue.is_some(), "{a:?}");
        let path = super::super::end_path(&p, false);
        let q = &path[a.first_unresolved.unwrap() - 1];
        assert_eq!(Some(q.p), a.first_unresolved_mm);
        assert!(p.section.end_wall(&p.section.inside(), q.p, q.tool).is_none());
        assert!(b.unresolved == 0 && b.issue.is_none() && b.tilted_points > 0, "{b:?}");
        assert!(b.max_overhang_mm > 0. && b.max_overhang_mm <= b.allowance_mm);
    }

    #[test]
    fn tilted_drawing_walls_check_both_ends_on_each_profile() {
        use super::super::{EndCut, TubePart};
        for shape in Shape::ALL {
            let h = if matches!(shape, Shape::Square | Shape::Round) { 80. } else { 50. };
            let s = Section::with_radii(shape, 80., Some(h), 3., None, None, None).unwrap();
            let mut p = TubePart::new("DEMO", 1, "FE", s, 500., 1).unwrap();
            let left = EndCut { top: 12., side: -7., ..Default::default() };
            let right = EndCut { top: -13., side: -24., ..Default::default() };
            p.set_ends([left, right]).unwrap();
            for side in [false, true] {
                let report = EndWalls::inspect(&p, side).unwrap();
                assert!(
                    report.tilted_points > 0 && report.max_through_mm > 0. && report.issue.is_none(),
                    "{shape:?} {report:?}"
                );
                assert_eq!(report.unresolved, 0);
                assert!(report.max_overhang_mm < 1e-6, "{shape:?} {report:?}");
            }
        }
    }

    #[test]
    fn free_tip_exits_require_the_correct_direction_and_a_point_on_the_land() {
        for shape in [Shape::Angle, Shape::AngleMirrored, Shape::Channel, Shape::CChannel] {
            let s = Section::with_radii(shape, 90., Some(50.), 4., Some(0.), Some(4.), Some(2.)).unwrap();
            for last in [false, true] {
                let (n, end, along) = s.tip(last);
                let ray = norm(sub(n, along));
                assert_eq!(s.toe_exit(end, ray), Some(0.));
                let inside = |x| sub(end, mul(along, x));
                assert!((s.toe_exit(inside(1.), ray).unwrap() - SQRT_2).abs() < 1e-10);
                assert!(s.toe_exit(inside(3.), ray).is_none());
                assert!(s.toe_exit(end, n).is_none());
                assert!(s.toe_exit(end, norm(add(n, along))).is_none());
            }
        }
    }

    #[test]
    fn the_open_side_does_not_create_a_fourth_wall() {
        for shape in Shape::ALL.into_iter().filter(|s| s.is_open()) {
            let s = Section::with_radii(shape, 100., Some(70.), 4., Some(0.), Some(6.), Some(1.)).unwrap();
            let inside = s.inside();
            let faces = shape.faces();
            for &f in faces {
                let n = f.normal();
                let p = mul(n, s.face_out(f));
                let next = faces.iter().any(|g| dot(g.normal(), n) < 0.).then_some(2. * s.face_out(f) - 4.);
                check(inside.travel(p, n), 4., next);
                check(inside.travel(p, [2., 2. * n[1], 2. * n[2]]), 4. * SQRT_2, next.map(|d| d * SQRT_2));
                assert!(inside.travel(p, mul(n, -1.)).is_none());
            }
        }
    }

    #[test]
    fn rounded_toes_and_inside_fillets_on_either_hand() {
        for shape in Shape::ALL.into_iter().filter(|s| s.is_open()) {
            let s = Section::with_radii(shape, 100., Some(70.), 4., Some(0.), Some(6.), Some(1.)).unwrap();
            let inside = s.inside();
            let round = Section::with_radii(shape, 100., Some(70.), 4., Some(7.), Some(3.), None).unwrap();
            for bend in shape.faces().windows(2) {
                let p = s.heel(bend[0], bend[1]);
                let axes = add(bend[0].normal(), bend[1].normal());
                let n = norm(axes);
                let w = inside.travel(p, n).unwrap();
                assert!((w.through_mm - (10. * SQRT_2 - 6.)).abs() < 1e-7);
                if shape.faces().len() == 2 {
                    assert!(w.next_wall_mm.is_none());
                }
                let q = add(sub(p, mul(axes, 7.)), mul(n, 7.));
                let w = round.inside().travel(q, n).unwrap();
                assert!((w.through_mm - 4.).abs() < 1e-7);
            }
            for last in [false, true] {
                let (n, p, u) = s.tip(last);
                let far = (shape.faces().len() == 3).then_some(if n[1].abs() > 0. { 97. } else { 67. });
                check(inside.travel(p, n), 3., far);
                check(inside.travel(sub(p, mul(u, 1e-12)), n), 3., far);
                check(inside.travel(sub(p, mul(u, 0.5)), n), 3. + 0.75_f64.sqrt(), far.map(|v| v - 0.75_f64.sqrt()));
                check(inside.travel(sub(p, u), n), 4., far.map(|v| v - 1.));
            }
        }
    }

    #[test]
    fn rectangular_tube_hits_opposite_flats_and_inside_corners() {
        for r in [0., 8.] {
            let s = Section::new(Shape::Rectangular, 80., Some(50.), 4., Some(r)).unwrap();
            let inside = s.inside();
            check(inside.travel([0., 0., 25.], Face::Top.normal()), 4., Some(46.));
            check(inside.travel([2., -40., 0.], Face::Side.normal()), 4., Some(76.));
            let n = norm([0., 1., 1.]);
            let p = add([0., 40. - r, 25. - r], mul(n, r));
            check(inside.travel(p, n), if r > 0. { 4. } else { 4. * SQRT_2 }, Some((p[2] + 21.) * SQRT_2));
        }
    }

    #[test]
    fn round_wall_uses_a_chord_and_accounts_for_axial_tilt() {
        let s = Section::new(Shape::Round, 50., None, 2., None).unwrap();
        let inside = s.inside();
        let p = [10., 0., 25.];
        let n = Face::Top.normal();
        check(inside.travel(p, n), 2., Some(48.));
        check(inside.travel(p, [-1., 0., 1.]), 2. * SQRT_2, Some(48. * SQRT_2));
        let (a, b) = (525_f64.sqrt(), 429_f64.sqrt());
        check(inside.travel([12., 10., a], n), a - b, Some(a + b));
        for y in [23., 24., 25.] {
            assert!(inside.travel([0., y, (625_f64 - y * y).sqrt()], n).is_none());
        }
        for t in [[0.; 3], [1., 0., 0.], [0., f64::NAN, 1.], [0., 0., -1.]] {
            assert!(inside.travel(p, t).is_none());
        }
    }
}
