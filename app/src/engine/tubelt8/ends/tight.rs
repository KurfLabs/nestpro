//! TU697–700. Apply the pivot to the finished product intervals,
//! including an entry or closing point on either straight flank.
use super::{CamFace, point, tube};
use crate::engine::tube::{Section, pivot, profile};

pub(super) fn sample(s: &Section, face: &mut CamFace, grid: &[f64], inside: &tube::Inside) -> Result<(), String> {
    let a = face.points.first().ok_or("Missing the beginning of the corner.")?;
    let b = face.points.last().unwrap();
    let x = a.p[0];
    if face.points.iter().any(|q| (q.p[0] - x).abs() > 1e-7) {
        return Err("The tight corner changes depth. Move the step fully onto a flat.".into());
    }
    let u = profile::station(s, [a.p[1], a.p[2]]);
    let v = profile::station(s, [b.p[1], b.p[2]]);
    let (lo, hi) = (u.min(v), u.max(v));
    if !lo.is_finite() || !hi.is_finite() || hi - lo < 1e-9 || hi - lo > s.perimeter() / 4. + 1e-7 {
        return Err("Check the end start and wall thickness at this tight corner.".into());
    }
    let mut stops = vec![lo];
    stops.extend(grid.iter().copied().filter(|&t| t > lo + 1e-8 && t < hi - 1e-8));
    stops.push(hi);
    let dir = if u < v {
        1.
    } else {
        stops.reverse();
        -1.
    };
    let mut out = Vec::with_capacity(stops.len());
    for t in stops {
        let contact = profile::at(s, t, t);
        let mut p = contact.outside;
        p[0] = x;
        let tool = pivot::axis(s, p);
        let n = contact.normal;
        let radius = if n[1].abs().min(n[2].abs()) < 1e-10 { super::FLAT } else { s.corner_radius() };
        let depth = inside
            .travel(p, tool)
            .ok_or("Cannot reach the bore at this tight turn. Check the wall and corner radius.")?
            .through_mm;
        let mut q = point(p, tool, n, depth, radius);
        q.front = super::super::front::signed(tool, [0., -n[2] * dir, n[1] * dir]);
        out.push(q);
    }
    face.points = out;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{
        tube::{EndCut, EndStep, Face, Shape, StepKind, TubePart},
        tubecam::face,
        tubelt8::{paths, tests::profile},
    };

    // TU701. Independent ray intersection from the pivot. Enter a
    // flat first or solve the circle about the true corner centre.
    fn ray(pivot: f64, r: f64, y: f64, z: f64) -> f64 {
        let offset = pivot - r;
        if r == 0. || pivot * y.min(z) <= offset * y.max(z) {
            return pivot / y.max(z);
        }
        let along = offset * (y + z);
        let cross = offset * (y - z);
        along + (r * r - cross * cross).max(0.).sqrt()
    }

    #[test]
    fn a_moved_start_on_a_tight_corner_keeps_the_same_pivot() {
        let mut cases = 0;
        for radius in [0.25, 1.8, 2.5] {
            let section = Section::new(Shape::Rectangular, 77., Some(54.), 1.8, Some(radius)).unwrap();
            let mut p = TubePart::new("Demo", 1, "Demo", section, 320., 1).unwrap();
            let pivot = 1.5 * p.section.wall;
            for t in [0.00051, 0.67, 0.99] {
                let mut e = EndCut::default();
                e.set_step(
                    &p.section,
                    0,
                    Some(EndStep { kind: StepKind::Tongue, face: Face::Top, across: 0., width: 16., depth: 6. }),
                )
                .unwrap();
                e.start_at_mm = Some(38.5 - radius + t * radius * std::f64::consts::FRAC_PI_2);
                p.set_ends([e.clone(), e]).unwrap();
                let (cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
                for (side, c) in cam.contours.iter().enumerate() {
                    let rim = tube::end_path(&p, side == 1);
                    let first = c.faces[0].points.first().unwrap();
                    assert!(paths::distance(first.v, rim[0].tool) < 1e-8);
                    let turns = c.faces.iter().filter(|f| f.kind == face::CUT && !f.flat);
                    for f in turns {
                        let mut previous = None;
                        for q in &f.points {
                            let (y, z) = (q.v[1].abs(), q.v[2].abs());
                            let ro = ray(pivot, radius, y, z);
                            let ri = ray(pivot - p.section.wall, p.section.inner_corner(), y, z);
                            assert!((q.p[1].abs() - (38.5 - pivot + ro * y)).abs() < 1e-7);
                            assert!((q.p[2].abs() - (27. - pivot + ro * z)).abs() < 1e-7);
                            assert!((q.wall - (ro - ri)).abs() < 1e-7);
                            if let Some(a) = previous {
                                assert!(paths::distance(a, q.v) < 2. * 2.501_f64.to_radians().sin());
                            }
                            previous = Some(q.v);
                            cases += 1;
                        }
                    }
                    assert!(
                        c.faces
                            .windows(2)
                            .all(|a| paths::distance(a[0].points.last().unwrap().p, a[1].points[0].p) < 1e-7)
                    );
                }
            }
        }
        assert!(cases > 1000);
    }
}
