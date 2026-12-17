//! TL394–400. A transverse slot can have measurable projection
//! departures on both long sides and at the entry. Keep one height
//! and the dimensions it belongs to. Reconstruct all other positions
//! from the drawing when preparing an offline study.
use super::{
    front::Flank,
    guides, lead,
    paths::{distance, point},
    spline::Guide,
};
use crate::engine::{
    tube::{Feature, Kind, On, ProjectionReading, Section, Shape, V3, entry::Edge, surface::Span},
    tubecam::{CamFace, CamPoint},
};
use std::f64::consts::{PI, TAU};

pub(super) const LIMIT: f64 = 0.001;
const FIT: f64 = 1e-6;

fn height(p: V3, axis: V3) -> f64 {
    axis[1] * p[1] + axis[2] * p[2]
}
fn across(p: V3, axis: V3) -> f64 {
    axis[2] * p[1] - axis[1] * p[2]
}

fn compatible(reading: ProjectionReading, f: &Feature, s: &Section, first: Edge) -> Option<()> {
    let (On::Projected(_), Kind::Slot { width, length, angle }, Edge::Line(a, _)) = (f.on, &f.kind, first) else {
        return None;
    };
    let radius = 0.5 * s.width;
    let u = a[1] + f.across;
    let h = 0.5 * (length - width);
    let r = 0.5 * width;
    // TU573. Restrict the estimate to shallow slots on the crown.
    // The estimated spacing has only been checked on one size.
    if s.shape != Shape::Round
        || f.tabs.is_some()
        || f.across.abs() > 1e-8
        || angle.to_radians().cos().abs() > 1e-9
        || !(0.2..=0.4).contains(&(r / radius))
        || !(0.0..=0.5).contains(&(h / r))
        || h + r > 0.55 * (radius - s.wall)
        || !(FIT..h - FIT).contains(&u.abs())
    {
        return None;
    }
    let expected = Flank::for_slot(f, Some(radius), first, first)?.height(a[1]);
    let ideal = ((radius - u) * (radius + u)).sqrt();
    let delta = (reading.entry_height_mm - ideal).abs();
    if !(FIT..=LIMIT).contains(&delta) {
        return None;
    }
    let same = |x: f64, y: f64| (x - y).abs() <= 1e-7;
    (same(reading.outside_mm, s.width)
        && same(reading.width_mm, *width)
        && same(reading.length_mm, *length)
        && same(reading.entry_across_mm, u)
        && same(reading.entry_height_mm, expected))
    .then_some(())
}

pub(in crate::engine) fn check(reading: ProjectionReading, f: &Feature, s: &Section) -> Result<(), String> {
    let first = Span::outline(f, Some(s.width / 2.))?.first().map(|e| e.edge);
    first.and_then(|e|compatible(reading,f,s,e)).ok_or_else(||"The projection reading needs the original round stock, centred transverse slot and entry. Use clear_projection_reading=true or auto_finish=true before changing these.".into())
}

/// TU574. Require both long sides to depart from the ideal cylinder
/// in the manner predicted by the guide. Check all intermediate
/// points too. A face boundary on its own is insufficient.
pub(in crate::engine) struct Evidence {
    reading: ProjectionReading,
    axis: V3,
    supported: [bool; 2],
    caps: [bool; 2],
}

impl Evidence {
    pub(in crate::engine) fn start(s: &Section, f: &Feature, edges: &[Span], p: V3) -> Option<Self> {
        let Kind::Slot { width, length, .. } = f.kind else { return None };
        let axis = lead::axis(f)?;
        let reading = ProjectionReading {
            outside_mm: s.width,
            width_mm: width,
            length_mm: length,
            entry_across_mm: across(p, axis),
            entry_height_mm: height(p, axis),
        };
        compatible(reading, f, s, edges.first()?.edge)?;
        Some(Self { reading, axis, supported: [false; 2], caps: [false; 2] })
    }
    pub(in crate::engine) fn accept(
        &mut self,
        f: &Feature,
        first: Edge,
        edge: Edge,
        cut: &CamFace,
        length: f64,
    ) -> bool {
        let radius = 0.5 * self.reading.outside_mm;
        let local = |p: V3| [length - p[0] - f.along, across(p, self.axis) - f.across, height(p, self.axis)];
        match edge {
            Edge::Line(a, b) => {
                let Some(guide) = Flank::for_slot(f, Some(radius), first, edge) else { return false };
                for q in &cut.points {
                    let [x, u, z] = local(q.p);
                    if (x - a[0]).abs() > FIT
                        || !(a[1].min(b[1]) - FIT..=a[1].max(b[1]) + FIT).contains(&u)
                        || (z - guide.height(u)).abs() > FIT
                    {
                        return false;
                    }
                    let drift = ((u + f.across).hypot(z) - radius).abs();
                    if drift > LIMIT {
                        return false;
                    }
                    if drift > FIT && (u - a[1]).abs() > FIT && (u - b[1]).abs() > FIT {
                        self.supported[usize::from(a[0] > 0.)] = true;
                    }
                }
            }
            Edge::Arc { centre, r, sweep, .. } => {
                if (sweep - PI).abs() > 1e-7 {
                    return false;
                }
                for q in &cut.points {
                    let [x, u, z] = local(q.p);
                    let outward = (u - centre[1]) * centre[1].signum();
                    if ((x - centre[0]).hypot(outward) - r).abs() > LIMIT
                        || outward < -FIT
                        || ((u + f.across).hypot(z) - radius).abs() > LIMIT
                        || z <= 0.
                    {
                        return false;
                    }
                    if outward > r * 0.5 {
                        self.caps[usize::from(centre[1] > 0.)] = true;
                    }
                }
            }
        }
        true
    }
    pub(in crate::engine) fn reading(self) -> Option<ProjectionReading> {
        (self.supported == [true; 2] && self.caps == [true; 2]).then_some(self.reading)
    }
}

/// TU575. Keep the true lead contact, normal and tool axis separate.
/// A shift is along the projection, with wall travel still calculated
/// between the nominal skins at the requested drawing station.
pub(super) fn at_height(mut p: V3, axis: V3, z: f64) -> Option<(V3, V3)> {
    let d = z - height(p, axis);
    if !d.is_finite() || d.abs() > LIMIT {
        return None;
    }
    p[1] += axis[1] * d;
    p[2] += axis[2] * d;
    let r = p[1].hypot(p[2]);
    (r > 0.).then_some((p, [0., p[1] / r, p[2] / r]))
}

pub(super) fn adjust(q: &mut CamPoint, z: f64, dx: f64, du: f64) {
    // TU579. Bound the displacement continuously as the closing
    // station approaches an end knot, including on larger cylinders.
    let dz = z - height(q.p, q.v);
    let length = dx.hypot(du).hypot(dz);
    let scale = if length > LIMIT { LIMIT / length } else { 1. };
    let p = [
        q.p[0] - dx * scale,
        q.p[1] + (q.v[2] * du + q.v[1] * dz) * scale,
        q.p[2] + (q.v[2] * dz - q.v[1] * du) * scale,
    ];
    let r = p[1].hypot(p[2]);
    *q = point(p, q.v, [0., p[1] / r, p[2] / r], q.wall, q.radius);
    q.tilt_sr = q.tilt;
}

/// TU576. The last short arc before tangency follows the natural
/// end of an open guide. Estimate each end from its tangent inwards.
/// All dimensions stay in the projected drawing plane.
pub(super) struct Cap {
    centre: [f64; 2],
    guide: Guide,
    ratio: f64,
}
impl Cap {
    const STEP: f64 = 1.806 * PI / 180.;
    pub fn new(edge: Edge, radius: Option<f64>) -> Option<Self> {
        let radius = radius?;
        let Edge::Arc { centre, r, sweep, .. } = edge else { return None };
        if (sweep - PI).abs() > 1e-7 {
            return None;
        }
        let mut xyz = Vec::with_capacity(21);
        let mut dist = vec![0.];
        for i in 0..=20 {
            let (s, c) = (i as f64 * Self::STEP).sin_cos();
            let u = centre[1].abs() + r * s;
            if u >= radius {
                return None;
            }
            let p = [r * c, r * s, ((radius - u) * (radius + u)).sqrt()];
            if let Some(&last) = xyz.last() {
                dist.push(dist.last()? + distance(p, last));
            }
            xyz.push(p);
        }
        Some(Self { centre, guide: Guide::fit(dist, xyz)?, ratio: r / radius })
    }
    pub fn contact(&self, q: &mut CamPoint, uv: [f64; 2], t: f64) {
        let angle = t.min(1. - t) * PI;
        if angle >= 5. * Self::STEP || angle <= 1e-10 {
            return;
        }
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..42 {
            let mid = 0.5 * (lo + hi);
            let [x, y, _] = self.guide.sample(mid);
            if y.atan2(x) < angle {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let [x, y, z] = self.guide.sample(0.5 * (lo + hi));
        let [a, b] = [uv[0] - self.centre[0], uv[1] - self.centre[1]];
        adjust(q, z, x.copysign(a) - a, y.copysign(b) - b);
    }
    // TU577. Estimate the small, periodic difference between uniform
    // guide parameter and distance on the cylinder. Neither the entry
    // nor an explicit closing position is free to move along the arc.
    pub fn redistribute(&self, lo: f64, hi: f64, stops: &mut [f64]) {
        let scale = 2.48e-6 * (self.ratio / 0.30).powi(2);
        guides::redistribute(lo, hi, stops, |s| {
            let t = TAU * s;
            scale * ((2. * t).sin() - 0.4 * t.sin())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tube::ClosingSpans;

    #[test]
    fn one_side_or_one_entry_alone_cannot_establish_a_wall_guide() {
        let stock = Section::new(Shape::Round, 40., None, 2.5, None).unwrap();
        let mut f = Feature {
            on: On::Projected(0.),
            kind: Kind::Slot { width: 12., length: 16., angle: 90. },
            along: 100.,
            across: 0.,
            entry_angle: Some(0.9_f64.atan2(6.).to_degrees()),
            lead: None,
            finish: None,
            tabs: None,
        };
        let edges = Span::outline(&f, Some(20.)).unwrap();
        let first = edges[0].edge;
        let entry = ClosingSpans::example_projection().projection_reading.unwrap();
        let p = [294., 0.9, entry.entry_height_mm];
        let ideal = |u: f64| (400. - u * u).sqrt();
        assert!(Evidence::start(&stock, &f, &edges, [294., 0.9, ideal(0.9)]).is_none());
        let fresh = || Evidence::start(&stock, &f, &edges, p).unwrap();
        assert!(fresh().reading().is_none());
        let mut fit = fresh();
        for edge in edges.iter().map(|e| e.edge) {
            let mut cut = CamFace::default();
            let [x, u] = edge.sample(0.5);
            let z = Flank::for_slot(&f, Some(20.), first, edge).map_or(ideal(u), |g| g.height(u));
            cut.points.push(CamPoint { p: [300. - x, u, z], ..Default::default() });
            assert!(fit.accept(&f, first, edge, &cut, 400.));
            cut.points[0].p[2] += 0.005;
            assert!(!fresh().accept(&f, first, edge, &cut, 400.));
        }
        assert_eq!(fit.supported, [true, true]);
        assert_eq!(fit.caps, [true, true]);
        fit.supported[1] = false;
        assert!(fit.reading().is_none());
        let wrong = ProjectionReading { entry_height_mm: f64::NAN, ..entry };
        assert!(check(wrong, &f, &stock).is_err());
        let resized = Section::new(Shape::Round, 40.5, None, 2.5, None).unwrap();
        assert!(check(entry, &f, &resized).is_err());
        f.across = 0.02;
        assert!(check(entry, &f, &stock).is_err());
    }

    #[test]
    fn a_large_correction_is_limited_in_space_and_preserves_both_depths() {
        let mut q = point([17., 0., 20.], [0., 0., 1.], [0., 0., 1.], 2., 20.);
        let before = q.clone();
        adjust(&mut q, 20.005, 0.003, 0.004);
        assert!((distance(q.p, before.p) - LIMIT).abs() < 1e-12);
        assert_eq!(q.wall, before.wall);
        assert_eq!(q.v, before.v);
        assert!((q.n[1].hypot(q.n[2]) - 1.).abs() < 1e-12);
    }
}
