//! TL202, TU80–83. A drawing perpendicular to a fixed tool projects
//! onto two cylinders. Measure the width in the drawing and retain the
//! two different developed widths on the outer wall and the bore.
use super::{CutPoint, Feature, Section, TOL, V3, fmt, normal_at, overlap};

type Point = [f64; 2];

pub(super) fn check(s: &Section, f: &Feature) -> Result<(), String> {
    if f.kind.marking() {
        let [lo, hi] = f.kind.limits();
        return if (f.across + lo[1]).abs().max((f.across + hi[1]).abs()) >= s.width * 0.5 - 1e-7 {
            Err("The fixed mark reaches the edge of the cylinder. Reduce Across or wrap the stroke.".into())
        } else {
            Ok(())
        };
    }
    let r = s.width * 0.5 - s.wall;
    if f.across.abs() + f.kind.reach().1 >= r - 1e-7 {
        return Err(format!(
            "The projected cut misses or grazes the bore. Keep its far edge less than {} mm from the head centre line. Reduce the width or Across, or wrap it around the tube.",
            fmt(r)
        ));
    }
    Ok(())
}

fn angle(r: f64, u: f64) -> f64 {
    (u / r).clamp(-1., 1.).asin()
}

pub(super) fn place(s: &Section, f: &Feature, a: f64, [dx, u]: Point) -> (V3, V3) {
    let r = s.width * 0.5;
    let n = normal_at(a - angle(r, f.across + u).to_degrees());
    ([f.along + dx, r * n[1], r * n[2]], n)
}

pub(super) fn contact(s: &Section, a: f64, [x, d]: Point) -> CutPoint {
    let r = s.width * 0.5;
    let normal = normal_at((d / r).to_degrees());
    CutPoint { p: [x, r * normal[1], r * normal[2]], normal, tool: normal_at(a) }
}

pub(in crate::engine) fn wall(s: &Section, p: V3, tool: V3) -> f64 {
    let r = s.width * 0.5;
    let u = tool[2] * p[1] - tool[1] * p[2];
    let z = |rr: f64| ((rr - u) * (rr + u)).max(0.).sqrt();
    z(r) - z(r - s.wall)
}

/// Divide each chord by angle. Steps near the edge of the bore need
/// closer spacing in the drawing than those crossing the centre.
pub(super) fn outline(s: &Section, f: &Feature) -> Vec<Point> {
    let inner = s.width * 0.5 - if f.kind.marking() { 0. } else { s.wall };
    let edge = f.across.abs() + f.kind.reach().1;
    let cosine = angle(inner, edge).cos().max(0.02);
    let pts = f.placed_outline(0.45 * TOL * cosine);
    let step = (4. * TOL / inner).sqrt();
    let mut out = Vec::with_capacity(pts.len());
    for pair in pts.windows(2) {
        let (p, q) = (pair[0], pair[1]);
        out.push(p);
        let (lo, hi) = (f.across + p[1], f.across + q[1]);
        let (a, b) = (angle(inner, lo), angle(inner, hi));
        let count = ((a - b).abs() / step).ceil().clamp(1., 720.) as usize;
        if (hi - lo).abs() > 1e-10 {
            for k in 1..count {
                let theta = a + (b - a) * k as f64 / count as f64;
                let t = ((inner * theta.sin() - lo) / (hi - lo)).clamp(0., 1.);
                out.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
            }
        }
    }
    if let Some(&q) = pts.last() {
        out.push(q);
    }
    out
}

/// Both developed outlines use outside arc length as the common
/// angular coordinate, including across the 0/360 degree seam.
pub(super) fn develop(s: &Section, f: &Feature, a: f64, inside: bool) -> Vec<Point> {
    let outer = s.width * 0.5;
    let r = if inside { outer - s.wall } else { outer };
    outline(s, f).iter().map(|p| [f.along + p[0], outer * (a.to_radians() - angle(r, f.across + p[1]))]).collect()
}

fn lower(points: &[Point], x: f64) -> f64 {
    points
        .windows(2)
        .filter_map(|p| {
            let ([x1, y1], [x2, y2]) = (p[0], p[1]);
            if x < x1.min(x2) - 1e-8 || x > x1.max(x2) + 1e-8 {
                return None;
            }
            Some(if (x1 - x2).abs() < 1e-10 {
                y1.min(y2)
            } else {
                y1 + (y2 - y1) * ((x - x1) / (x2 - x1)).clamp(0., 1.)
            })
        })
        .fold(f64::INFINITY, f64::min)
}

/// At a common X, every supported outline has a single interval in
/// angle. The difference of two edge angles changes monotonically with
/// radius (the derivative of asin(u/r) is ordered by u). If two separate
/// intervals swap sides from outside to inside, their cuts cross in metal.
pub(super) fn clash(c: f64, outer: [&[Point]; 2], inner: [&[Point]; 2]) -> bool {
    let bounds =
        |pts: &[Point]| pts.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |v, p| [v[0].min(p[0]), v[1].max(p[0])]);
    let [a, b] = outer.map(bounds);
    let (left, right) = (a[0].max(b[0]), a[1].min(b[1]));
    if right < left - 1e-8 {
        return false;
    }
    let x = (left + right) * 0.5;
    let mid = |p: &[Point]| p.iter().map(|q| q[1]).sum::<f64>() / p.len().max(1) as f64;
    let near = ((mid(outer[0]) - mid(outer[1])) / c).round();
    for turns in [near, near - 1., near + 1.] {
        let shift = turns * c;
        let mut order = None;
        for [first, second] in [outer, inner] {
            let other: Vec<_> = second.iter().map(|p| [p[0], p[1] + shift]).collect();
            if overlap(first, &other) {
                return true;
            }
            let before = lower(first, x) < lower(&other, x);
            if order.is_some_and(|old| old != before) {
                return true;
            }
            order = Some(before);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::super::{self as tube, Kind, On, Shape, Tabs, TubePart};
    use super::*;

    fn sample() -> TubePart {
        let s = Section::new(Shape::Round, 40., None, 5., None).unwrap();
        TubePart::new("DEMO", 1, "Steel", s, 300., 1).unwrap()
    }
    fn hole(angle: f64, u: f64, d: f64) -> Feature {
        Feature { on: On::Projected(angle), along: 80., across: u, kind: Kind::Hole { diameter: d }, finish: None, lead: None, entry_angle: None, tabs: None }
    }
    #[test]
    fn the_projected_circle_keeps_its_diameter_on_both_skins_and_the_axis_is_fixed() {
        for angle in [0., 90., 173., 270., 345.] {
            let mut p = sample();
            p.add_feature(hole(angle, 2., 16.)).unwrap();
            let path = tube::cut_path(&p, 0);
            assert_eq!(path.first(), path.last());
            let mut longest = 0.0_f64;
            for q in &path {
                assert_eq!(q.tool, normal_at(angle));
                let [x, y, z] = q.p;
                let u = q.tool[2] * y - q.tool[1] * z;
                assert!(((x - 80.).hypot(u - 2.) - 8.).abs() < 0.015);
                assert!((y.hypot(z) - 20.).abs() < 1e-8);
                let t = wall(&p.section, q.p, q.tool);
                longest = longest.max(t);
                let (iy, iz) = (y - t * q.tool[1], z - t * q.tool[2]);
                assert!((iy.hypot(iz) - 15.).abs() < 1e-7);
                assert!((q.tool[2] * iy - q.tool[1] * iz - u).abs() < 1e-7);
            }
            assert!(longest > 6.);
            let outline = &tube::unrolled(&p)[0].features[0].1;
            let min = outline.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min);
            let max = outline.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max);
            assert!((min - 20. * (angle.to_radians() - 0.5_f64.asin())).abs() < 0.015);
            assert!(max - min > 16.5);
        }
    }
    #[test]
    fn wrapped_and_fixed_cuts_can_cross_between_the_skins() {
        for (around, crosses) in [(330., true), (325., true), (318., true), (300., false)] {
            let mut p = sample();
            p.add_feature(hole(0., 10., 1.)).unwrap();
            p.add_feature(Feature { on: On::Around(around), ..hole(0., 0., 1.) }).unwrap();
            assert_eq!(tube::problems(&p).iter().any(|x| x.rule == "TU8"), crosses, "{around}");
            p.features.reverse();
            assert_eq!(tube::problems(&p).iter().any(|x| x.rule == "TU8"), crosses);
        }
        let mut p = sample();
        p.add_feature(hole(359., 0., 4.)).unwrap();
        p.add_feature(hole(1., 0., 4.)).unwrap();
        assert!(tube::problems(&p).iter().any(|x| x.rule == "TU8"));
        p.features[1].along += 6.;
        assert!(tube::problems(&p).is_empty());
    }
    #[test]
    fn rotated_slots_and_windows_are_checked_against_the_bore() {
        let mut p = sample();
        let mut slot = hole(0., 0., 30.);
        assert!(p.add_feature(slot.clone()).unwrap_err().contains("bore"));
        slot.kind = Kind::Slot { length: 35., width: 5., angle: 90. };
        assert!(p.add_feature(slot.clone()).is_err());
        slot.kind = Kind::Slot { length: 35., width: 5., angle: 20. };
        p.add_feature(slot.clone()).unwrap();
        slot.along = 200.;
        slot.kind = Kind::Rectangle { width: 20., height: 28., corner: 2. };
        slot.tabs = Some(Tabs { positions: vec![], count: 2, width: 3., position: 50., optional: false });
        p.add_feature(slot).unwrap();
        let path = tube::feature_path(&p.section, &p.features[1]);
        assert_eq!(path.tabs.len(), 2);
        for t in path.tabs {
            assert!((t.to_mm - t.from_mm - 3.).abs() < 0.005);
        }
        assert_eq!(tube::flat_tabs(&p.section, &p.features[1]).len(), 2);
        p.features[1].across = 1.;
        assert!(tube::problems(&p).iter().any(|p| p.rule == "TU80"));
    }
}
