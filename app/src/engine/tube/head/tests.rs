use super::*;
use crate::engine::tube::Shape;

fn shape(s: Shape) -> Section {
    let r = match s {
        Shape::Round => None,
        _ => Some(0.),
    };
    Section::new(s, 80., Some(60.), 4., r).unwrap()
}
fn pose(y: f64, z: f64) -> Pose {
    Pose::new([0., y, z], [0., 0., 1.]).unwrap()
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 2e-7, "{a} versus {b}");
}
fn gap(stock: &Section, polygon: &[Yz]) -> f64 {
    let s = Stock::new(&stock.stock_outline());
    let mut h = Vec::new();
    geometry::hull(&mut polygon.to_vec(), &mut h);
    s.closest(&h).gap()
}

#[test]
fn reject_a_missing_or_unbounded_assembly() {
    for s in [
        "",
        "1:4",
        "1,2,3",
        "1:2,1:2",
        "3:1,2:5",
        "-1:2,2:3",
        "0:-1,2:3",
        "NaN:1,2:2",
        "1:inf,2:4",
        "0:0,2:0",
        "1:3,2:4,",
        "1:1,2:2:5",
        "1:1,10001:4",
    ] {
        assert!(Assembly::measured(s).is_err(), "{s}");
    }
    assert!(Assembly::measured(&(0..101).map(|i| format!("{i}:1")).collect::<Vec<_>>().join(",")).is_err());
    let a = Assembly::measured(" 1:2 , 3:2,3:4,5:4 ").unwrap();
    assert!(!a.from_target);
    assert_eq!(a.rings[2].radius_mm, 4.);
    assert!(Assembly::body(50., &[(5., 14.)]).is_none());
    assert!(Assembly::body(50., &[(5., 55.), (6., 0.)]).is_none());
    let b = Assembly::body(50., &[(5., 14.), (4., 42.)]).unwrap();
    assert!(b.from_target);
    assert_eq!((b.rings[0].height_mm, b.rings[1].height_mm), (8., 36.));
    for bad in [-0.1, f64::INFINITY, f64::NAN] {
        assert!(Request::parse("report", bad, None).is_err());
    }
    assert!(Request::parse("ignore", 0., None).is_err());
}

#[test]
fn check_the_actual_strip_bore_and_enclosed_stock_in_both_directions() {
    let s = shape(Shape::Channel);
    near(gap(&s, &[[0., 0.]]), 26.);
    near(gap(&s, &[[0., 30.]]), 36.);
    near(gap(&s, &[[-32., 0.], [30., 0.]]), 4.);
    near(gap(&s, &[[-38., 1.]]), 0.);
    near(gap(&s, &[[-42., -1.], [42., 1.]]), 0.);
    near(gap(&s, &[[-44., -36.], [-44., 36.], [44., 36.], [44., -36.]]), 0.);
    let hollow = shape(Shape::Rectangular);
    near(gap(&hollow, &[[0., 0.], [1., 0.], [1., 2.], [0., 2.]]), 24.);
    near(gap(&hollow, &[[0., 26.], [0., 32.]]), 0.);
    let circle = shape(Shape::Round);
    near(gap(&circle, &[[0., 0.]]), 36.);
    near(gap(&circle, &[[-5., 42.], [5., 42.]]), 2.);
    near(gap(&circle, &[[-50., 40.], [50., 40.]]), 0.);
    near(gap(&circle, &[[-50., 38.], [50., 38.]]), 0.);
    near(gap(&circle, &[[0., 38.], [0., 39.]]), 0.);
}

#[test]
fn measure_the_rounded_toe_inside_root_and_outer_heel_without_faceting() {
    let s = Section::with_radii(Shape::Channel, 80., Some(60.), 4., Some(7.), Some(5.), Some(3.)).unwrap();
    let outline = s.stock_outline();
    let mut arcs = 0;
    for e in &outline.outside {
        let Some(a) = e.arc else { continue };
        arcs += 1;
        let c = a.centre_yz_mm;
        // A concave inside root is approached from the centre side.
        let sign = if a.radius_mm == 5. { -1. } else { 1. };
        for u in [0.15, 0.375, 0.5, 0.7, 0.85] {
            let p = e.at(u);
            let dir = [(p[0] - c[0]) / a.radius_mm, (p[1] - c[1]) / a.radius_mm];
            let q = |h: f64| [p[0] + h * dir[0], p[1] + h * dir[1]];
            near(gap(&s, &[q(0.35 * sign)]), 0.35);
            near(gap(&s, &[q(-0.35 * sign)]), 0.);
            near(gap(&s, &[q(0.2), q(-0.2)]), 0.);
        }
    }
    assert_eq!(arcs, 6);
}

#[test]
fn the_gap_is_a_bound_between_stations_and_through_steps() {
    let s = shape(Shape::Angle);
    let h = Assembly::measured("1:2,4:2,4:4,8:4").unwrap();
    let mut c = Checker::new(&s, &h).unwrap();
    let from = pose(-48., 0.);
    let to = pose(-28., 0.);
    near(c.closest(from, from).unwrap().gap_mm, 4.);
    near(c.closest(to, to).unwrap().gap_mm, 4.);
    near(c.closest(from, to).unwrap().gap_mm, 0.);
    let m = Checker::new(&shape(Shape::AngleMirrored), &h).unwrap().closest(from, to).unwrap();
    assert!(m.gap_mm > 20.);
    let q = pose(0., 30.);
    let top = shape(Shape::Rectangular);
    near(Checker::new(&top, &h).unwrap().closest(q, q).unwrap().gap_mm, 1. - ROUNDING);
    c.remaining = 0;
    assert!(c.closest(from, to).is_err());
}

#[test]
fn a_turn_can_have_less_clearance_than_both_stationary_disks() {
    let s = shape(Shape::CChannel);
    let h = Assembly::measured("0.5:0.1,10:0.1").unwrap();
    let v = |a: f64| Pose::new([0., 0., 16.5], [a.sin(), 0., a.cos()]).unwrap();
    let a = v(-0.6);
    let b = v(0.6);
    let mut c = Checker::new(&s, &h).unwrap();
    for q in [a, b] {
        assert!(c.closest(q, q).unwrap().gap_mm > 1.)
    }
    let g = c.closest(a, b).unwrap();
    near(g.gap_mm, 0.);
    assert!(g.rotation_allowance_mm <= CURVE_ALLOWANCE + 1e-10);
    assert!(g.fraction[0] > 0. && g.fraction[1] < 1.);
    assert!(c.closest(v(0.), v(PI)).is_err());
    assert!(Pose::new([0.; 3], [0., 0., 0.]).is_err());
    assert!(Pose::new([0.; 3], [f64::NAN, 0., 1.]).is_err());
    assert!(Pose::new([f64::INFINITY; 3], [0., 0., 1.]).is_err());
}

#[test]
fn tilted_profile_and_a_rigid_translation_along_the_bar() {
    let h = Assembly::measured("1:4,20:4").unwrap();
    let s = shape(Shape::Square);
    let mut c = Checker::new(&s, &h).unwrap();
    let top = |x: f64, tilt: f64| Pose::new([x, 0., 40.], [tilt.sin(), 0., tilt.cos()]).unwrap();
    near(c.closest(top(0., 0.), top(210., 0.)).unwrap().gap_mm, 1.);
    for t in [0.08, 0.23, 0.64, PI / 2.] {
        let q = top(0., t);
        near(c.closest(q, q).unwrap().gap_mm, (t.cos() - 4. * t.sin()).max(0.));
    }
}

#[test]
fn interpolate_a_direction_without_changing_the_height() {
    let s = shape(Shape::Round);
    let h = Assembly::measured("2:1,10:3").unwrap();
    let mut c = Checker::new(&s, &h).unwrap();
    for k in [0.9986, 0.9999, 1., 1.000001] {
        let a = Pose::new([0., 0., 40.], [0., 0., k]).unwrap();
        near(c.closest(a, a).unwrap().gap_mm, 2.);
    }
}

#[test]
fn an_oblique_disk_projection_bounds_every_rim_point() {
    for radius in [0.5, 5., 27., 85.] {
        let ring = Ring { height_mm: 9., radius_mm: radius };
        let from = Pose::new([0.; 3], [0.6, 0., 0.8]).unwrap();
        let mut poly = Vec::new();
        from.ring(ring, &mut poly);
        for i in 0..256 {
            let (s, c) = (2. * PI * i as f64 / 256.).sin_cos();
            let ideal = 0.6_f64.mul_add(s, 0.).hypot(c) * radius;
            let bound = poly.iter().map(|v| c * v[0] + s * (v[1] - 7.2)).fold(f64::NEG_INFINITY, f64::max);
            assert!(ideal - 1e-10 <= bound && bound <= ideal + 0.02);
        }
    }
}

#[test]
fn a_short_contact_in_a_channel_occurs_between_sparse_checks() {
    let s = Section::with_radii(Shape::Channel, 67., Some(54.), 3., Some(6.), Some(3.), Some(1.)).unwrap();
    let h = Assembly::measured("3.125:1.306,31.904:12.53").unwrap();
    let mut c = Checker::new(&s, &h).unwrap();
    let a = Pose::new([300., -28.5162, -23.8226], [0., -0.577866, -0.816132]).unwrap();
    let b = Pose::new([315., -50.4884, -4.7388], [-0.036071, -0.305187, -0.951609]).unwrap();
    let angle = dot(a.tool, b.tool).acos();
    for k in 0..=6 {
        let sample = a.between(b, angle, k as f64 / 6.);
        assert!(c.closest(sample, sample).unwrap().gap_mm > 0.);
    }
    let inside = a.between(b, angle, 0.08);
    near(c.closest(inside, inside).unwrap().gap_mm, 0.);
    near(c.closest(a, b).unwrap().gap_mm, 0.);
}
