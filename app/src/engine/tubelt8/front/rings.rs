//! TL494–495. Some measured cylindrical ends follow an arc through
//! more than one face, even through the start of the cut. Recover
//! its tangent only if the positions identify a guide.
use super::super::paths::distance;
use super::{Guide, V3, bearing, parameter, signed};
use crate::engine::tubecam::{CamFace, CamPoint, face};
use std::ops::Range;

const POSITION: f64 = 5e-9;

fn radius(p: V3) -> f64 {
    p[1].hypot(p[2])
}

fn candidate(face: &CamFace) -> bool {
    face.kind == face::CUT
        && face.points.len() >= 2
        && face.points.iter().all(|q| {
            let d = radius(q.p);
            d > 0.
                && (q.p[0] - face.points[0].p[0]).abs() <= POSITION
                && distance(q.v, q.n) < 1e-8
                && distance(q.v, [0., q.p[1] / d, q.p[2] / d]) < 1e-8
                && q.front.is_none_or(|v| v == 0.)
        })
}

fn guide(a: V3, r: f64, sweep: f64, steps: impl Iterator<Item = f64>) -> Option<Guide> {
    let mut points = Vec::new();
    let mut stations = Vec::new();
    let mut along = 0.;
    let start = a[2].atan2(a[1]);
    for fraction in steps {
        let (s, c) = (start + fraction * sweep).sin_cos();
        let p = [a[0], r * c, r * s];
        if let Some(&prev) = points.last() {
            along += distance(prev, p);
        }
        points.push(p);
        stations.push(along);
    }
    Guide::fit(stations, points)
}

fn count(angle: f64) -> usize {
    (angle.abs().to_degrees() / 2. - 1e-9).ceil() as usize
}
fn by_bearing(a: V3, r: f64, sweep: f64) -> Option<Guide> {
    let step = 2_f64.to_radians() / sweep.abs();
    guide(a, r, sweep, (0..count(sweep)).map(|i| i as f64 * step).chain([1.]))
}

// TU886. Equal subdivisions of the arc or of its eighths, or
// two unequal spans repeated in each quarter. These are hypotheses
// for the knot spacing, never directions to resample the cut.
fn guides(a: V3, r: f64, sweep: f64) -> impl Iterator<Item = Guide> {
    let equal = |n: usize| guide(a, r, sweep, (0..=n).map(|i| i as f64 / n as f64));
    let n = count(sweep);
    let m = 8 * count(sweep / 8.);
    let left = count(0.14 * sweep);
    let right = count(0.11 * sweep);
    let knots = (0..4)
        .flat_map(|k| {
            let u = k as f64 * 0.25;
            (0..left)
                .map(move |i| u + 0.14 * i as f64 / left as f64)
                .chain((0..right).map(move |i| u + 0.14 + 0.11 * i as f64 / right as f64))
        })
        .chain([1.]);
    [by_bearing(a, r, sweep), equal(n), if n != m { equal(m) } else { None }, guide(a, r, sweep, knots)]
        .into_iter()
        .flatten()
}

fn match_guide(g: &Guide, q: &[&CamPoint], sweep: f64) -> Option<Vec<f64>> {
    let a = q[0].p;
    q.iter()
        .map(|p| {
            let t = parameter(g, a, sweep, bearing(a, p.p) / sweep);
            if distance(p.p, g.sample(t)) > POSITION {
                return None;
            }
            signed(p.v, g.tangent(t))
        })
        .collect()
}

// TU887. A short terminal adjustment can leave the other stations
// at equal parameter intervals. Recover the missing length from the
// penultimate contact and cross-check every other interior station.
fn shortened(q: &[&CamPoint], r: f64, sweep: f64) -> Option<Vec<f64>> {
    let a = q[0].p;
    let end = q.len() - 1;
    let step = 1. / end as f64;
    let station = q[end - 1].p;
    let target = bearing(a, station).abs();
    if (target / sweep.abs() - (1. - step)).abs() > 0.001 {
        return None;
    }
    let (mut lo, mut hi) = (sweep.abs(), sweep.abs() + 0.0011 / r);
    if count(lo) != count(hi) || hi >= std::f64::consts::PI {
        return None;
    }
    for _ in 0..32 {
        let mid = (lo + hi) / 2.;
        let g = by_bearing(a, r, mid.copysign(sweep))?;
        if bearing(a, g.sample(1. - step)).abs() < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let g = by_bearing(a, r, lo.copysign(sweep))?;
    if !(1e-7..=0.0011).contains(&distance(g.sample(1.), q[end].p)) {
        return None;
    }
    q.iter()
        .enumerate()
        .map(|(i, p)| {
            let t = i as f64 * step;
            if i != end && distance(g.sample(t), p.p) > POSITION {
                return None;
            }
            // Both directions belong to the last knot. The machining
            // contact and tool remain at the shortened position.
            let axis = if i == end {
                let [_, y, z] = g.sample(1.);
                [0., y / r, z / r]
            } else {
                p.v
            };
            signed(axis, g.tangent(t))
        })
        .collect()
}

fn angles(q: &[&CamPoint], r: f64) -> Option<Vec<f64>> {
    let a = q[0].p;
    let b = q.last()?.p;
    let sweep = bearing(a, b);
    if !(4.0..175.).contains(&sweep.abs().to_degrees())
        || (radius(a) - r).abs() > POSITION
        || (radius(b) - r).abs() > POSITION
        || !q.iter().any(|p| (radius(p.p) - r).abs() > 1e-6)
    {
        return None;
    }
    let mut previous = 0.;
    let mut distinct = 1;
    for p in q {
        let t = bearing(a, p.p) / sweep;
        if !(-1e-10..=1. + 1e-10).contains(&t) || t < previous - 1e-10 {
            return None;
        }
        if t > previous + 1e-7 {
            distinct += 1;
        }
        previous = t;
    }
    if distinct < 4 {
        return None;
    }
    let mut matches = guides(a, r, sweep).filter_map(|g| match_guide(&g, q, sweep));
    if let Some(first) = matches.next() {
        if matches.any(|other| first.iter().zip(&other).any(|(a, b)| (a - b).abs() > 1e-5)) {
            return None;
        }
        return Some(first);
    }
    if distinct >= 5 && distinct == q.len() { shortened(q, r, sweep) } else { None }
}

fn apply(faces: &mut [CamFace], span: Range<usize>, r: f64) -> bool {
    let n = faces.len();
    let points: Vec<_> = span.clone().flat_map(|i| faces[i % n].points.iter()).collect();
    let Some(values) = angles(&points, r) else { return false };
    let mut values = values.into_iter();
    for i in span {
        let f = &mut faces[i % n];
        for q in &mut f.points {
            q.front = values.next();
        }
        f.start.front = f.points[0].front;
    }
    true
}

pub(in crate::engine::tubelt8) fn round_end(faces: &mut [CamFace], r: f64) {
    let n = faces.len();
    let eligible: Vec<_> = faces.iter().map(candidate).collect();
    let connected = |i: usize, j: usize| {
        eligible[i] && eligible[j] && distance(faces[i].points.last().unwrap().p, faces[j].points[0].p) <= POSITION
    };
    let Some(start) = (0..n).find(|&i| !connected((i + n - 1) % n, i)) else { return };
    let mut spans = Vec::new();
    let mut i = start;
    while i < start + n {
        let mut end = i + 1;
        while end < start + n && connected((end - 1) % n, end % n) {
            end += 1;
        }
        if eligible[i % n] {
            spans.push(i..end);
        }
        i = end;
    }
    for span in spans {
        if !apply(faces, span.clone(), r) && span.len() > 1 {
            for i in span {
                apply(faces, i..i + 1, r);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::super::super::paths::point;
    use super::*;

    // Independent natural cubic samples at R30. Each triple holds the
    // two offsets and the expected signed angle.
    type Sample = (f64, f64, f64);
    const ARC: &[Sample] = &[
        (30.000000000000, 0.000000000000, 0.57705363279),
        (29.997659024190, 0.224832226777, 0.20611365011),
        (29.913922796333, 2.269838042524, 0.01646379279),
        (29.738398981904, 3.952635948036, -0.00782746107),
        (29.501599312542, 5.442508555868, 0.12505154468),
        (29.418439756398, 5.878384327276, -0.38653914389),
    ];
    const EQUAL: &[Sample] = &[
        (30.000000000000, 0.000000000000, 0.51445677542),
        (29.998015522784, 0.212893723514, 0.16666196606),
        (29.922811041850, 2.149522294477, 0.00210383361),
        (29.765482432845, 3.743895197930, -0.03685980671),
        (29.552138635200, 5.156324936849, 0.05893342544),
        (29.478383896308, 5.569998461567, -0.51445677542),
    ];
    const SHORT: &[Sample] = &[
        (30.000000000000, 0.000000000000, 0.57738878651),
        (29.904290558590, 2.392921641952, 0.00766299934),
        (29.618254557306, 4.770594720568, -0.00080724384),
        (29.143374593846, 7.117869122601, 0.00162340611),
        (28.483046909650, 9.418919191854, -0.09629933699),
    ];
    const GROUPS: &[Sample] = &[
        (30.000000000000, 0.000000000000, 0.57392456165),
        (29.967219166812, 1.412148580206, -0.00654073835),
        (26.667155162758, 13.742737430237, -0.00002030146),
        (20.240666307710, 22.143067237065, 0.00001329821),
        (12.357335492887, 27.336646702685, 0.01444701678),
        (9.767044633715, 28.365557267980, -0.56367492208),
    ];

    fn span(data: &[Sample], dir: f64) -> CamFace {
        let points = data
            .iter()
            .map(|&(y, z, _)| {
                let r = y.hypot(z);
                let n = [0., -y / r, -dir * z / r];
                point([25., -y, -dir * z], n, n, 2., 30.)
            })
            .collect::<Vec<_>>();
        CamFace { kind: face::CUT, start: points[0].clone(), points, ..Default::default() }
    }
    fn check(f: &CamFace, expected: &[Sample]) {
        assert_eq!(f.start.front, f.points[0].front);
        assert_eq!(f.points.len(), expected.len());
        for (p, &(_, _, target)) in f.points.iter().zip(expected) {
            assert!((p.front.unwrap() - target).abs() < 1e-7);
        }
    }

    #[test]
    fn measured_round_front_follows_the_arc_across_the_start_in_either_direction() {
        for data in [ARC, EQUAL, GROUPS] {
            for dir in [-1., 1.] {
                let mut f = [span(&data[3..], dir), CamFace::default(), span(&data[..=3], dir)];
                let geometry = |f: &[CamFace]| {
                    f.iter().flat_map(|s| s.points.iter().map(|p| (p.p, p.v, p.n, p.wall, p.laser))).collect::<Vec<_>>()
                };
                let before = geometry(&f);
                round_end(&mut f, 30.);
                assert_eq!(before, geometry(&f));
                check(&f[0], &data[3..]);
                check(&f[2], &data[..=3]);
                assert!(f[1].start.front.is_none());
            }
        }
    }

    #[test]
    fn a_short_end_retains_the_full_guide_tangent_only_on_verified_stations() {
        let mut f = [span(SHORT, 1.), CamFace::default()];
        round_end(&mut f, 30.);
        check(&f[0], SHORT);
        for bad in 0..7 {
            let mut f = [span(SHORT, 1.), CamFace::default()];
            let face = &mut f[0];
            match bad {
                0 => face.points[2].p[0] += 0.0002,
                1 => face.points[2].v[0] += 0.002,
                2 => face.points.swap(2, 3),
                3 => face.points[2].p[1] += 0.00000003,
                4 => {
                    face.points.drain(1..3);
                }
                5 => face.kind = 1,
                _ => face.points[2].n[2] -= 0.01,
            }
            round_end(&mut f, 30.);
            assert!(f[0].points.iter().all(|q| q.front.is_none()), "{bad}");
        }
    }
}
