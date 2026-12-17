//! TU71–73. An end cut without axial tool tilt has to clear the mating
//! plane on both skins. The long point belongs to the inner limit.
use super::{CutPoint, EndCut, Section, Shape, TubePart, V3, end_slopes, end_x, norm};
type Point = [f64; 2];
type Station = (Point, Point);

impl EndCut {
    pub(super) fn check_radial(&self, s: &Section) -> Result<(), String> {
        if !self.radial {
            return Ok(());
        }
        if s.shape.is_open() {
            return Err(
                "For a radial mitre choose round, square or rectangular tube. Clear radial for open stock.".into()
            );
        }
        if self.coped() || self.bevel != 0. || (self.top != 0. && self.side != 0.) {
            return Err(
                "A radial mitre needs one angle, Top or Side, and no bevel or cope. Clear radial for a tilted cut."
                    .into(),
            );
        }
        let r = s.corner_radius();
        if s.shape != Shape::Round && (r > 0. && r < 1.5 * s.wall || s.width.min(s.height) <= 3. * s.wall) {
            return Err("A radial mitre on box tube needs a sharp corner or an outside radius of at least 1.5 walls, with room to turn. Use a tilted cut or check the original.".into());
        }
        Ok(())
    }
}

/// On a radius, aim at its centre. A sharp edge has a separate pivot
/// inside the corner. Rays intersect the inside flat one wall in.
pub(in crate::engine) fn contact(s: &Section, q: Point) -> (Point, V3) {
    let r = s.corner_radius();
    let p = if r > 0. { r } else { 1.5 * s.wall };
    let [u, v] = [s.width * 0.5 - p, s.height * 0.5 - p].map(|d| d.max(0.));
    let ray = [0., q[0] - q[0].clamp(-u, u), q[1] - q[1].clamp(-v, v)];
    let tool = norm(ray);
    let f = if r > 0. { s.wall } else { s.wall / tool[1].abs().max(tool[2].abs()).max(1e-12) };
    ([q[0] - tool[1] * f, q[1] - tool[2] * f], tool)
}

impl EndCut {
    /// Setback from the long point, transverse tool and length in metal.
    pub(crate) fn radial_cut(&self, s: &Section, q: [f64; 2]) -> (f64, V3, f64) {
        let (a, b) = end_slopes(self, true);
        let (inner, tool) = contact(s, q);
        let limit = (s.width * 0.5 - s.wall) * a.abs() + (s.height * 0.5 - s.wall) * b.abs();
        let depth = limit - (q[0] * a + q[1] * b).min(inner[0] * a + inner[1] * b);
        (depth, tool, (q[0] - inner[0]).hypot(q[1] - inner[1]))
    }
}

pub(super) fn x(part: &TubePart, right: bool, q: Point) -> f64 {
    let depth = part.ends[usize::from(right)].radial_cut(&part.section, q).0;
    if right { part.length - depth } else { depth }
}

/// TU72. The length is piecewise linear on each flat. On a rounded
/// corner each contribution can come from either skin. For each pair
/// of skins test the angular stationary point inside its quadrant.
pub(super) fn shortest(part: &TubePart) -> f64 {
    let s = &part.section;
    let (w, h, r) = (s.width / 2., s.height / 2., s.corner_radius());
    let mut best = part.length;
    let mut test = |y, z| {
        best = best.min(end_x(part, true, y, z) - end_x(part, false, y, z));
    };
    for dy in [-1., 1.] {
        for dz in [-1., 1.] {
            test(dy * w, dz * (h - r));
            test(dy * (w - r), dz * h);
            if r == 0. {
                test(dy * w, dz * (h - 1.5 * s.wall));
                test(dy * (w - 1.5 * s.wall), dz * h);
            } else {
                for mask in 0..4 {
                    let (mut y, mut z) = (0., 0.);
                    for (i, e) in part.ends.iter().enumerate() {
                        let (a, b) = end_slopes(e, true);
                        let radius = if e.radial && mask & (1 << i) != 0 { r - s.wall } else { r };
                        y -= radius * a;
                        z -= radius * b;
                    }
                    if y * dy > 0. && z * dz > 0. {
                        let k = r / y.hypot(z);
                        test(dy * (w - r) + y * k, dz * (h - r) + z * k);
                    }
                }
            }
        }
    }
    best
}

/// Fractions strictly inside one flat where the tool starts or ends
/// its turn. Endpoints and the seam at the top already exist.
fn breaks(s: &Section, a: Point, b: Point) -> Vec<f64> {
    let mut marks = Vec::new();
    for (i, half) in [s.width / 2., s.height / 2.].into_iter().enumerate() {
        if (a[i] - b[i]).abs() < 1e-9 {
            continue;
        }
        let u = half - 1.5 * s.wall;
        for v in [-u, u] {
            let t = (v - a[i]) / (b[i] - a[i]);
            if t > 1e-10 && t < 1. - 1e-10 {
                marks.push(t);
            }
        }
    }
    marks.sort_by(f64::total_cmp);
    marks
}

fn mix(a: Point, b: Point, t: f64) -> Point {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

pub(super) fn sharp_path(part: &TubePart, right: bool, path: &[CutPoint]) -> Vec<CutPoint> {
    let s = &part.section;
    let mut out = Vec::new();
    for i in 0..path.len() {
        let a = &path[i];
        let q = [a.p[1], a.p[2]];
        let mut add = |p: Point| {
            let (_, tool) = contact(s, p);
            out.push(CutPoint { p: [x(part, right, p), p[0], p[1]], normal: a.normal, tool });
        };
        add(q);
        if let Some(b) = path.get(i + 1) {
            let r = [b.p[1], b.p[2]];
            for t in breaks(s, q, r) {
                add(mix(q, r, t));
            }
        }
    }
    out
}

pub(super) fn split(s: &Section, outer: &mut Vec<Station>, inner: &mut Vec<Station>) {
    if s.shape.is_open() || s.corner_radius() != 0. {
        return;
    }
    let mut o = Vec::new();
    let mut j = Vec::new();
    for i in 0..outer.len() {
        o.push(outer[i]);
        j.push(inner[i]);
        let a = outer[i].0;
        let b = outer[(i + 1) % outer.len()].0;
        for t in breaks(s, a, b) {
            let q = mix(a, b, t);
            o.push((q, outer[i].1));
            j.push((contact(s, q).0, inner[i].1));
        }
    }
    *outer = o;
    *inner = j;
}

pub(super) fn band(part: &TubePart, right: bool, at: &dyn Fn(f64) -> Point, lo: f64, hi: f64) -> Vec<Point> {
    let mut v = vec![0.];
    v.extend(breaks(&part.section, at(lo), at(hi)));
    v.push(1.);
    v.into_iter()
        .map(|t| {
            let d = lo + (hi - lo) * t;
            [x(part, right, at(d)), d]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tube::{self, Face};

    fn sample(shape: Shape, r: f64) -> TubePart {
        let s = Section::new(
            shape,
            60.,
            (shape != Shape::Round).then_some(40.),
            3.,
            if shape == Shape::Round { None } else { Some(r) },
        )
        .unwrap();
        TubePart::new("DEMO", 1, "Demo", s, 300., 1).unwrap()
    }

    #[test]
    fn sharp_mitre_has_a_pivot_before_the_corner_and_no_axial_tilt() {
        let mut part = sample(Shape::Rectangular, 0.);
        let cut = EndCut { top: 45., radial: true, ..Default::default() };
        part.set_ends(std::array::from_fn(|_| cut.clone())).unwrap();
        let path = tube::end_path(&part, false);
        for (q, x) in [([30., 0.], 0.), ([-30., 0.], 57.), ([25.5, 20.], 1.5), ([30., 20.], 0.), ([0., 20.], 27.)] {
            let (d, v, t) = cut.radial_cut(&part.section, q);
            assert!((d - x).abs() < 1e-8);
            assert_eq!(v[0], 0.);
            if q == [30., 20.] {
                assert!((t - 3. * 2f64.sqrt()).abs() < 1e-8);
            }
        }
        assert_eq!(path.first(), path.last());
        assert!(path.iter().any(|q| (q.p[0] - 1.5).abs() < 1e-8 && q.p[1] == 25.5 && q.p[2] == 20.));
        assert!(path.iter().all(|q| q.tool[0] == 0.));
        assert!((tube::shortest(&part) - 186.).abs() < 1e-8);
        let top = tube::unrolled(&part).remove(0);
        assert_eq!(top.name, Face::Top.name());
        assert_eq!(top.ends[0].len(), 4);
        let vertices = tube::mesh(&part);
        assert!(vertices.iter().any(|t| t.p.iter().any(|q| q[1] == 25.5 && (q[0] - 1.5).abs() < 1e-8)));
    }

    #[test]
    fn projected_length_extrema_match_dense_sampling_on_opposing_mitres() {
        for (shape, r) in [(Shape::Rectangular, 0.), (Shape::Rectangular, 8.), (Shape::Round, 30.)] {
            let mut p = sample(shape, r);
            for right in [
                EndCut { top: -45., radial: true, ..Default::default() },
                EndCut { side: 32., radial: true, ..Default::default() },
                EndCut { top: 30., side: 15., ..Default::default() },
            ] {
                p.set_ends([EndCut { top: 45., radial: true, ..Default::default() }, right.clone()]).unwrap();
                let shortest = tube::shortest(&p);
                let mut minimum = p.length;
                for i in 0..3600 {
                    let (s, c) = (i as f64 * std::f64::consts::PI / 1800.).sin_cos();
                    let y = (p.section.width * 0.5 - r) * s.signum() + r * s;
                    let z = (p.section.height * 0.5 - r) * c.signum() + r * c;
                    minimum = minimum.min(end_x(&p, true, y, z) - end_x(&p, false, y, z));
                }
                for q in tube::end_path(&p, false) {
                    minimum = minimum.min(end_x(&p, true, q.p[1], q.p[2]) - q.p[0]);
                }
                assert!((shortest - minimum).abs() < 0.00005, "{shape:?} {r} {right:?} {shortest} {minimum}");
            }
        }
    }

    #[test]
    fn radial_mitres_must_fit_the_stock_and_stay_transverse() {
        let mut p = sample(Shape::Rectangular, 7.);
        let end = EndCut { top: 45., radial: true, ..Default::default() };
        assert!(p.set_end(false, EndCut { side: 10., ..end.clone() }).is_err());
        assert!(p.set_end(true, EndCut { bevel: 1., ..end.clone() }).is_err());
        assert!(p.ends[0].is_square() && p.ends[1].is_square());
        p.length = 114.;
        assert!(p.set_ends(std::array::from_fn(|_| end.clone())).is_err());
        assert!(sample(Shape::Rectangular, 3.).set_end(false, end.clone()).is_err());
        assert!(sample(Shape::Angle, 0.).set_end(false, end.clone()).is_err());
    }
}
