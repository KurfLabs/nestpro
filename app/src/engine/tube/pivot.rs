//! TL432. On a tight box corner the tool starts to turn on the
//! straight. The physical contact and the pivot use different radii.
use super::{CutPoint, EndCut, Face, Section, Shape, TOL, TubePart, V3, end_x, norm, profile, steps};
use std::f64::consts::FRAC_PI_2;

/// TU694. Only a transverse, level end uses this construction.
pub(in crate::engine) fn applies(s: &Section, e: &EndCut) -> bool {
    let r = s.corner_radius();
    matches!(s.shape, Shape::Square | Shape::Rectangular)
        && r > 1e-6
        && r < 1.5 * s.wall
        && s.width.min(s.height) > 3. * s.wall
        && !e.radial
        && (e.stepped() || e.is_square())
}

/// TU695. Direction from the closest point of the inset rectangle.
pub(in crate::engine) fn axis(s: &Section, p: V3) -> V3 {
    let component = |x: f64, d: f64| {
        let b = (d * 0.5 - 1.5 * s.wall).max(0.);
        x - x.clamp(-b, b)
    };
    norm([0., component(p[1], s.width), component(p[2], s.height)])
}

/// TU696. Keep the real arc and both short flanks. On a flank
/// the tool angle varies no faster than one radian per pivot radius.
pub(in crate::engine) fn grid(s: &Section) -> Vec<f64> {
    let r = s.corner_radius();
    let pivot = 1.5 * s.wall;
    let flank = pivot - r;
    let max = 5_f64.to_radians();
    let n = (flank / pivot / max).max(flank / (10. / 1.2)).ceil().clamp(1., 4096.) as usize;
    let chord = 2. * (1. - TOL / r).clamp(-1., 1.).acos();
    let m = (FRAC_PI_2 / chord.min(max)).ceil().clamp(18., 4096.) as usize;
    let mut out = Vec::with_capacity(4 * (2 * n + m + 1));
    let length = FRAC_PI_2 * r;
    for face in Face::ALL {
        let begin = profile::centre(s, face) + s.half_span(face) - pivot;
        for j in 0..n {
            out.push(begin + flank * j as f64 / n as f64);
        }
        for j in 0..=m {
            out.push(begin + flank + length * j as f64 / m as f64);
        }
        for j in 1..=n {
            out.push(begin + flank + length + flank * j as f64 / n as f64);
        }
    }
    out
}

pub(super) fn path(p: &TubePart, right: bool) -> Vec<CutPoint> {
    let s = &p.section;
    let at = |u| {
        let q = profile::at(s, u, u);
        let [_, y, z] = q.outside;
        CutPoint { p: [end_x(p, right, y, z), y, z], normal: q.normal, tool: axis(s, q.outside) }
    };
    let mut points = vec![at(0.)];
    points.extend(grid(s).into_iter().map(at));
    points.push(points[0]);
    if p.ends[usize::from(right)].stepped() {
        points = steps::cut(p, right, &points);
    }
    if !right {
        points.reverse()
    }
    points
}
