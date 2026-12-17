//! TU90–TU92. Measure a round step on the outside development. Its
//! shoulders stay at the same angle on the outside and on the bore.
use super::*;
use std::f64::consts::TAU;

fn delta(d: f64, turn: f64) -> f64 {
    d - turn * (d / turn).round()
}

fn angle(q: V3) -> f64 {
    (-q[1]).atan2(q[2])
}

fn station(s: &Section, q: V3) -> f64 {
    s.width * 0.5 * angle(q)
}

fn normal(a: f64) -> V3 {
    let (sin, cos) = a.sin_cos();
    [0., -sin, cos]
}

impl EndStep {
    /// A cardinal reference plus a signed distance to its left when
    /// unrolled. This is the same across convention as a round feature.
    pub fn around(self, s: &Section) -> f64 {
        (self.face.angle() - (self.across * 2. / s.width).to_degrees()).rem_euclid(360.)
    }
    pub fn set_around(&mut self, s: &Section, degrees: f64) {
        let a = degrees.rem_euclid(360.);
        self.face = Face::ALL
            .into_iter()
            .min_by(|a0, b0| delta(a - a0.angle(), 360.).abs().total_cmp(&delta(a - b0.angle(), 360.).abs()))
            .unwrap();
        self.across = delta(self.face.angle() - a, 360.).to_radians() * (s.width * 0.5);
    }
    pub(super) fn centre(self, s: &Section) -> f64 {
        self.around(s).to_radians() * (s.width * 0.5)
    }
    pub(super) fn to_arc(self, s: &Section, q: V3) -> f64 {
        delta(station(s, q) - self.centre(s), s.perimeter())
    }
    pub(super) fn arc_point(self, s: &Section, t: f64) -> V3 {
        let r = s.width / 2.;
        mul(normal(self.face.angle().to_radians() - t / r), r)
    }
    pub(super) fn arc_check(self, s: &Section, earlier: &[Self]) -> Result<(), String> {
        let turn = s.perimeter();
        if self.width >= turn - EPS || self.across.abs() > turn / 2. + EPS {
            return Err("Keep the width below one turn and place the step by its angle around the tube.".into());
        }
        for other in earlier {
            if self.kind != other.kind {
                return Err("Choose either tongues or notches on one end. Use square to clear that end.".into());
            }
            let separation = delta(self.centre(s) - other.centre(s), turn).abs();
            if separation <= 0.5 * (self.width + other.width) + EPS {
                return Err("Two steps touch or overlap around the tube. Check both sides of zero degrees.".into());
            }
        }
        Ok(())
    }
}

/// Fraction of the short circular arc, never the chord. Callers split
/// a sampled segment, not a whole turn between identical positions.
pub(super) fn breaks(e: &EndCut, s: &Section, a: V3, b: V3, marks: &mut Vec<f64>) {
    let turn = s.perimeter();
    let start = station(s, a);
    let length = delta(station(s, b) - start, turn);
    if length.abs() < 1e-10 {
        return;
    }
    for &step in e.steps.iter().flatten() {
        for edge in [-0.5, 0.5] {
            let d = delta(step.centre(s) + step.width * edge - start, turn);
            let t = d / length;
            if t > 1e-10 && t < 1. - 1e-10 {
                marks.push(t)
            }
        }
    }
}

impl EndCut {
    pub(crate) fn arc_normal(a: V3, b: V3, t: f64) -> V3 {
        let start = angle(a);
        normal(start + t * delta(angle(b) - start, TAU))
    }
}

pub(super) fn at(s: &Section, a: V3, b: V3, t: f64) -> V3 {
    mul(EndCut::arc_normal(a, b, t), s.width * 0.5)
}

pub(super) fn split_pair(s: &Section, a: V3, b: V3, t: f64) -> (Station, Station) {
    let [_, y, z] = EndCut::arc_normal(a, b, t);
    let skin = |r| ([r * y, r * z], [y, z]);
    (skin(s.width / 2.), skin(s.width / 2. - s.wall))
}

pub(in crate::engine::tube) fn band(p: &TubePart, right: bool) -> Vec<[f64; 2]> {
    let s = &p.section;
    let turn = s.perimeter();
    let e = &p.ends[usize::from(right)];
    let mut marks = vec![0., turn];
    for &step in e.steps.iter().flatten() {
        for edge in [-0.5, 0.5] {
            let z = (step.centre(s) + step.width * edge).rem_euclid(turn);
            if z > 1e-9 && z < turn - 1e-9 {
                marks.push(z)
            }
        }
    }
    let mut out = Vec::new();
    for [u, v] in spans(&mut marks) {
        let mid = normal((u + v) / s.width);
        let x = along(p, right, e.depth(s, mid, false));
        out.extend([[x, u], [x, v]]);
    }
    out
}

/// Test the actual shoulder, even if the opening jumps over a narrow
/// step in a single chord, and include the matching edge at the seam.
pub(in crate::engine::tube) fn gap(p: &TubePart, right: bool, points: &[[f64; 2]]) -> f64 {
    let s = &p.section;
    let turn = s.perimeter();
    let e = &p.ends[usize::from(right)];
    let mut least = f64::INFINITY;
    let end = band(p, right);
    let to_line = super::super::cope::to_line;
    for &[x, u] in points {
        let d = e.depth(s, normal(u * 2. / s.width), true);
        least = least.min(if right { p.length - x - d } else { x - d });
    }
    if least <= 0. {
        return least;
    }
    for edge in points.windows(2) {
        let (a, b) = (edge[0], edge[1]);
        let near = ((a[1] + b[1]) * 0.5 / turn).floor();
        for k in [near - 1., near, near + 1.] {
            let shift = |[x, u]: [f64; 2]| [x, u + turn * k];
            for pair in end.windows(2) {
                let (c, d) = (shift(pair[0]), shift(pair[1]));
                if super::super::segments_meet(a, b, c, d) {
                    return 0.;
                }
                least = least.min(to_line(a, c, d)).min(to_line(b, c, d)).min(to_line(c, a, b)).min(to_line(d, a, b));
            }
        }
    }
    least
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{
        tube::{self, Feature, Kind, On},
        tubeprogram,
    };

    fn sample() -> TubePart {
        TubePart::new("DEMO", 1, "Steel", Section::new(Shape::Round, 60., None, 3., None).unwrap(), 200., 1).unwrap()
    }
    fn step(s: &Section, kind: StepKind, angle: f64, width: f64, depth: f64) -> EndStep {
        let mut st = EndStep { face: Face::Top, across: 0., kind, width, depth };
        st.set_around(s, angle);
        st
    }
    #[test]
    fn arc_shoulders_repeat_on_the_bore_and_in_the_flat_band() {
        let mut p = sample();
        let s = p.section.clone();
        let mut e = EndCut::default();
        for (i, a) in [359., 110., 248.].into_iter().enumerate() {
            let k = step(&s, StepKind::Tongue, a, 14. + i as f64, 16.);
            assert!((k.around(&s) - a).abs() < 1e-8);
            e.set_step(&s, i, Some(k)).unwrap();
        }
        p.set_ends([e.clone(), e.clone()]).unwrap();
        let drawing = tubeprogram::part(&p).unwrap();
        for (i, c) in drawing.cuts.iter().enumerate() {
            assert!(c.closed);
            let mut edges = 0;
            for pair in c.points.windows(2) {
                let [x, y, z] = pair[0].position;
                assert!((y.hypot(z) - 30.).abs() < 1e-9);
                assert_eq!(pair[0].normal, pair[0].tool);
                assert!((pair[0].tool[1] * 30. - y).abs() < 1e-9);
                if (pair[1].position[0] - x).abs() > 1e-8 {
                    assert!(dist(pair[0].tool, pair[1].tool) < 1e-9);
                    edges += 1;
                }
            }
            assert_eq!(edges, 6);
            let b = tube::unrolled(&p);
            let profile = &b[0].ends[i];
            assert_eq!(profile.first().unwrap()[1], 0.);
            assert_eq!(profile.last().unwrap()[1], s.perimeter());
            let retained: f64 =
                profile.windows(2).filter(|w| w[0][0] == (i as f64) * p.length).map(|w| w[1][1] - w[0][1]).sum();
            assert!((retained - 45.).abs() < 1e-7);
            assert!(b[0].strips().iter().all(|strip| strip[0][0] < strip[1][0]));
        }
        let mut outer = tube::ring(&s, false);
        let mut inner = tube::ring(&s, true);
        let limits = super::super::split(&p, &mut outer, &mut inner);
        let mut jumps = 0;
        for i in 0..outer.len() {
            let j = (i + 1) % outer.len();
            if limits[i] == limits[j] {
                continue;
            }
            assert_eq!(outer[i], outer[j]);
            assert_eq!(inner[i], inner[j]);
            for k in 0..2 {
                assert!((outer[i].0[k] / 30. - inner[i].0[k] / 27.).abs() < 1e-9)
            }
            jumps += 1;
        }
        assert_eq!(jumps, 6);
        assert_eq!(tube::shortest(&p), 168.);
    }

    #[test]
    fn a_shoulder_on_zero_degrees_is_traversed_once_in_both_directions() {
        let mut p = sample();
        let s = &p.section;
        let mut e = EndCut::default();
        let k = step(s, StepKind::Notch, 10., s.perimeter() / 18., 12.);
        e.set_step(s, 0, Some(k)).unwrap();
        p.set_ends([e.clone(), e.clone()]).unwrap();
        for right in [false, true] {
            let pts = tube::end_path(&p, right);
            let returns: Vec<_> = pts.windows(2).filter(|q| (q[0].p[0] - q[1].p[0]).abs() > 1.).collect();
            assert_eq!(returns.len(), 2);
            assert!(returns.iter().any(|q| q[0].p[1].abs() < 1e-8 && q[0].p[2] > 0.));
        }
    }

    #[test]
    fn reject_steps_that_touch_across_zero_and_a_narrow_step_between_vertices() {
        let mut p = sample();
        let s = p.section.clone();
        let mut e = EndCut::default();
        let k = step(&s, StepKind::Notch, 359., 2., 25.);
        e.set_step(&s, 0, Some(k)).unwrap();
        assert!(e.set_step(&s, 1, Some(step(&s, StepKind::Notch, 1., 3., 10.))).is_err());
        assert!(e.set_step(&s, 1, Some(EndStep { width: s.perimeter(), ..k })).is_err());
        assert!(e.set_step(&s, 1, Some(step(&s, StepKind::Tongue, 180., 2., 25.))).is_err());
        assert_eq!(e.step_count(), 1);
        p.set_end(false, e).unwrap();
        for on in [On::Around(1.), On::Projected(1.)] {
            let mut trial = p.clone();
            let f = Feature {
                kind: Kind::Rectangle { width: 4., height: 19., corner: 0. },
                on,
                along: 18.,
                across: 0.,
                lead: None,
                finish: None,
                entry_angle: None,
                tabs: None,
            };
            trial.add_feature(f.clone()).unwrap();
            assert!(tube::problems(&trial).iter().any(|m| m.rule == "TU7"));
            trial.change_feature(0, Feature { along: 31., ..f }).unwrap();
            assert!(tubeprogram::part(&trial).is_ok());
        }
        let mut other = EndCut::default();
        other.set_step(&s, 0, Some(step(&s, StepKind::Notch, 0., 1., 180.))).unwrap();
        assert!(p.set_end(true, other.clone()).is_err());
        other.set_step(&s, 0, Some(step(&s, StepKind::Notch, 90., 1., 180.))).unwrap();
        p.set_end(true, other).unwrap();
        assert_eq!(tube::shortest(&p), 20.);
    }
}
