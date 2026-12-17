use super::*;
use crate::engine::tube::Roll;
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-8, "{a} != {b}");
}
fn shape(k: Shape) -> Section {
    Section::with_radii(k, 90., Some(46.), 4., Some(3.), Some(6.), Some(2.)).unwrap()
}

#[test]
fn stock_area_and_two_distinct_radii() {
    let pipe = Section::new(Shape::Round, 80., None, 5., None).unwrap();
    let p = pipe.stock_properties();
    close(p.area_mm2, 375. * PI);
    assert_eq!(p.centre_yz_mm, [0., 0.]);
    close(p.outer_radius_mm, 40.);
    close(p.box_radius_mm, 40. * 2_f64.sqrt());
    assert!(pipe.resting_planes().is_empty());
    let stock = Section::new(Shape::Rectangular, 96., Some(54.), 4., Some(7.)).unwrap();
    let p = stock.stock_properties();
    close(p.area_mm2, 96. * 54. - 88. * 46. - (4. - PI) * (49. - 9.));
    close(p.outer_radius_mm, 41_f64.hypot(20.) + 7.);
    let sampled = stock.support_heights().into_iter().fold(0., f64::max);
    assert!(p.outer_radius_mm > sampled && sampled > p.outer_radius_mm - 0.002);
    let sharp = Section::new(Shape::Square, 50., None, 3., Some(0.)).unwrap();
    close(sharp.stock_properties().area_mm2, 50. * 50. - 44. * 44.);
    let thick = Section::new(Shape::Square, 50., None, 3., Some(1.)).unwrap();
    close(thick.stock_properties().area_mm2, 50. * 50. - 44. * 44. - (4. - PI));
}
#[test]
fn flat_oval_stock_uses_only_two_seats_and_the_true_minor_diameter() {
    use crate::engine::tube::Face;
    for (w, h, t) in [(80., 50., 3.), (102., 100., 1.5), (80., 50., 24.5), (170., 15., 3.)] {
        let s = Section::new(Shape::FlatOval, w, Some(h), t, None).unwrap();
        let p = s.stock_properties();
        close(p.outer_radius_mm, w * 0.5);
        close(s.cam_clearance(), w * 0.5 + 10.);
        close(p.area_mm2, 2. * t * (w - h) + PI * t * (h - t));
        close(s.perimeter(), 2. * (w - h) + PI * h);
        assert_eq!(s.shape.faces(), &[Face::Top, Face::Bottom]);
        let mut angles = s.resting_planes().into_iter().map(|p| p.angle_deg).collect::<Vec<_>>();
        angles.sort_by(f64::total_cmp);
        assert_eq!(angles, vec![0., 180.]);
        for (i, value) in s.support_heights().iter().enumerate() {
            close(*value, 0.5 * (h + (w - h) * (i as f64).to_radians().sin().abs()));
        }
        let profile = s.stock_outline();
        for (edges, r) in [(&profile.outside, h / 2.), (&profile.inside, h / 2. - t)] {
            assert_eq!(edges.len(), 4);
            for e in edges {
                if let Some(a) = e.arc {
                    close(a.radius_mm, r);
                    close(a.sweep_deg.abs(), 180.);
                } else {
                    close(e.length_mm, w - h);
                }
                for n in 0..=40 {
                    let [y, z] = e.at(n as f64 / 40.);
                    close((y.abs() - (w - h) * 0.5).max(0.).hypot(z), r);
                }
            }
        }
    }
}

#[test]
fn estimate_gross_weight_only_with_a_resolved_density() {
    let section = Section::new(Shape::Angle, 64., Some(40.), 4., None).unwrap();
    let p = section.stock_properties();
    close(p.area_mm2, 400.);
    // Two strips of area 256 and 144 with no overlap.
    close(p.centre_yz_mm[0], -30. * 144. / 400.);
    close(p.centre_yz_mm[1], (-18. * 256. + 2. * 144.) / 400.);
    let m = p.mass(7.85, 1500., 6).unwrap();
    close(m.kg_per_m, 3.14);
    close(m.blank_kg, 4.71);
    close(m.order_kg, 28.26);
    for d in [0., -1., f64::INFINITY, f64::NAN] {
        assert!(p.mass(d, 1500., 6).is_none());
    }
    let mut part = TubePart::new("DEMO", 1, "Demo", section, 800., 2).unwrap();
    part.material = material::UNRESOLVED;
    assert!(part.blank().mass.is_none());
}
#[test]
fn open_balances_include_both_tips_and_rotate_rigidly() {
    for k in Shape::ALL.into_iter().filter(|k| k.is_open()) {
        let s = shape(k);
        let p = s.stock_properties();
        let angle = matches!(k, Shape::Angle | Shape::AngleMirrored);
        let bends = if angle { 1. } else { 2. };
        let strips = if angle {
            136.
        } else if k == Shape::Channel {
            182.
        } else {
            226.
        };
        close(p.area_mm2, 4. * (strips - 4. * bends) + (1. - FRAC_PI_4) * (bends * (36. - 9.) - 8.));
        close(p.outer_radius_mm, 45_f64.hypot(23.));
        let planes = s.resting_planes();
        assert_eq!(planes.len(), if angle { 3 } else { 4 }, "{k:?}");
        for seat in &planes {
            let (sin, cos) = seat.angle_deg.to_radians().sin_cos();
            for [y, z] in seat.contacts_yz_mm {
                close(y * sin - z * cos, slope_reach(&s, sin, -cos));
            }
            for i in 0..2 {
                assert!(seat.global_deg[i] >= seat.local_deg[i] && seat.local_deg[i] > 0.);
            }
        }
        for &other in k.presentations().iter().filter(|&&m| k != m) {
            let rolled = Roll::new(k, other).unwrap().section(&s).unwrap();
            let b = rolled.stock_properties();
            close(b.area_mm2, p.area_mm2);
            let [y, z] = p.centre_yz_mm;
            let (a, c) = (other.faces()[0].angle() - k.faces()[0].angle()).to_radians().sin_cos();
            close(b.centre_yz_mm[0], c * y - a * z);
            close(b.centre_yz_mm[1], a * y + c * z);
            assert_eq!(rolled.resting_planes().len(), planes.len());
        }
    }
}

#[test]
fn an_angle_rests_across_two_rounded_tips_and_has_unequal_side_limits() {
    let s = Section::with_radii(Shape::Angle, 60., Some(60.), 4., Some(0.), Some(5.), Some(2.)).unwrap();
    let planes = s.resting_planes();
    let diagonal = planes.iter().find(|p| (p.angle_deg - 135.).abs() < 1e-8).unwrap();
    close(diagonal.contacts_yz_mm[0][0], -28. + 2_f64.sqrt());
    close(diagonal.contacts_yz_mm[0][1], 28. + 2_f64.sqrt());
    close(diagonal.local_deg[0], diagonal.local_deg[1]);
    let base = &planes[0];
    close(base.angle_deg, 0.);
    close(base.local_deg[0], 45.);
    assert!(base.local_deg[1] > 45.);
    let h = s.support_heights();
    assert!(h[225] < 5.);
    close(across(&h, 135), h[45]);
}

#[test]
fn rectangle_outer_limits_follow_the_nearest_half_degree_of_the_bend() {
    let s = Section::new(Shape::Rectangular, 96., Some(54.), 4., Some(7.)).unwrap();
    let planes = s.resting_planes();
    assert_eq!(planes.len(), 4);
    let seat = &planes[0];
    close(seat.local_deg[0], 41_f64.atan2(27.).to_degrees());
    let phi = 64_f64.to_radians();
    close(seat.global_deg[0], (41. + 7. * phi.sin()).atan2(20. + 7. * phi.cos()).to_degrees());
    close(planes[1].global_deg[0] + seat.global_deg[1], 90.);
}

#[test]
fn the_ordered_stock_edges_close_and_enclose_just_the_metal() {
    for k in Shape::ALL {
        for (bend, root, toe) in [(0., 0., 0.), (0., 5., 3.999), (5., 2., 4.), (6., 5., 0.)] {
            let s = if k.is_open() {
                Section::with_radii(k, 80., Some(44.), 4., Some(bend), Some(root), Some(toe)).unwrap()
            } else {
                Section::new(k, 80., Some(44.), 4., (!k.fixed_radius()).then_some(bend)).unwrap()
            };
            let outline = s.stock_outline();
            assert_eq!(outline.inside.is_empty(), k.is_open());
            let mut area = 0.;
            let mut length = 0.;
            for (edges, sign) in [(&outline.outside, 1.), (&outline.inside, -1.)] {
                let Some(last) = edges.last() else { continue };
                let mut prev = last.to_yz_mm;
                for e in edges {
                    let [u, v] = e.from_yz_mm;
                    let [a, b] = e.to_yz_mm;
                    close((prev[0] - u).hypot(prev[1] - v), 0.);
                    assert!(e.length_mm > 0.);
                    let twice = if let Some(c) = e.arc {
                        let [j, k] = c.centre_yz_mm;
                        for t in [0., 0.2, 0.7, 1.] {
                            let [y, z] = e.at(t);
                            close((y - j).hypot(z - k), c.radius_mm);
                        }
                        length += c.radius_mm * c.sweep_deg.to_radians().abs();
                        j * (b - v) - k * (a - u) + c.radius_mm.powi(2) * c.sweep_deg.to_radians()
                    } else {
                        length += (a - u).hypot(b - v);
                        u * b - a * v
                    };
                    area += sign * 0.5 * twice;
                    prev = e.to_yz_mm;
                }
            }
            close(area, s.stock_properties().area_mm2);
            close(length, outline.perimeter_mm);
            if k.is_open() {
                let n = outline.edges().filter(|e| e.length_mm < 0.01).count();
                assert_eq!(n, if toe == 3.999 { 2 } else { 0 });
            }
        }
    }
}
