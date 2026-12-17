//! TL231, TU186. The last decimal of a posted vector can depend on
//! how its endpoints were sampled. Use a periodic cubic at two-degree
//! intervals for CAM on flat holes. The drawing stays analytical.
use std::f64::consts::PI;

/// Periodic unit circle, with matching second derivatives at the knots.
pub(super) fn unit(angle: f64) -> [f64; 2] {
    frame(angle).0
}

/// TL415. Position and derivative with respect to the fractional
/// knot span. The direction is sufficient for the cutting front.
pub(super) fn frame(angle: f64) -> ([f64; 2], [f64; 2]) {
    let h = PI / 90.;
    let k = (angle / h).floor();
    let t = angle / h - k;
    let u = 1. - t;
    let (sa, ca) = (k * h).sin_cos();
    let (sb, cb) = ((k + 1.) * h).sin_cos();
    // On a uniform circle neighbouring tangents sum to 2 cos(h)
    // times the middle tangent. Solve for its length on a unit span.
    let m = 3. * h.sin() / (2. + h.cos());
    let blend = |a: f64, da: f64, b: f64, db: f64| {
        u * u * ((1. + 2. * t) * a + t * m * da) + t * t * ((1. + 2. * u) * b - u * m * db)
    };
    let slope =
        |a: f64, da: f64, b: f64, db: f64| 6. * u * t * (b - a) + m * (u * (1. - 3. * t) * da + t * (1. - 3. * u) * db);
    ([blend(ca, -sa, cb, -sb), blend(sa, ca, sb, cb)], [slope(ca, -sa, cb, -sb), slope(sa, ca, sb, cb)])
}

/// TL242. A rounded box end has two straight tangencies at right
/// angles. Correct the periodic first and second coordinates at the
/// respective boundaries for a natural quarter of a circle.
pub(super) fn quarter(angle: f64) -> [f64; 2] {
    let h = PI / 90.;
    let k = ((angle / h).floor() as i32).min(44);
    let t = angle / h - f64::from(k);
    let u = 1. - t;
    let root = 3_f64.sqrt() - 2.;
    let boundary = |i| (root.powi(i) - root.powi(90 - i)) / (1. - root.powi(90));
    let z = (1. - h.cos()) / (2. + h.cos());
    let [c, s] = unit(angle);
    [
        c + z * ((u * u * u - u) * boundary(k) + (t * t * t - t) * boundary(k + 1)),
        s + z * ((u * u * u - u) * boundary(45 - k) + (t * t * t - t) * boundary(44 - k)),
    ]
}

/// TL232. A slot cap is a natural cubic between tangencies. Correct
/// the periodic second derivatives with the decaying solution of
/// M[i-1] + 4 M[i] + M[i+1] = 0. The two end directions are opposite.
pub(super) fn arc(centre: [f64; 2], angle: f64) -> [f64; 2] {
    let [x, y] = centre;
    if x == 0. && y == 0. {
        return unit(angle);
    }
    let start = y.atan2(x) - PI / 2.;
    let phase = ((angle - start + 1e-10).rem_euclid(2. * PI) - 1e-10).clamp(0., PI);
    let h = PI / 90.;
    let k = ((phase / h).floor() as i32).min(89);
    let t = phase / h - f64::from(k);
    let u = 1. - t;
    let root = 3_f64.sqrt() - 2.;
    let boundary = |i| (root.powi(i) - root.powi(90 - i)) / (1. - root.powi(90));
    let adjust = (1. - h.cos()) / (2. + h.cos()) * ((u * u * u - u) * boundary(k) + (t * t * t - t) * boundary(k + 1));
    let [c, s] = unit(phase);
    let (sin, cos) = start.sin_cos();
    [(c + adjust) * cos - s * sin, (c + adjust) * sin + s * cos]
}

/// Invert the small difference between the parameter angle and the
/// bearing of an interpolated position. Repeat at the slot tangencies.
pub(in crate::engine) fn bearing(centre: [f64; 2], x: f64, y: f64) -> f64 {
    let mut a = y.atan2(x);
    for _ in 0..3 {
        let [c, s] = arc(centre, a);
        a += (y * c - x * s).atan2(x * c + y * s);
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slot_caps_are_natural_at_both_tangencies_and_rotate_with_the_slot() {
        // Solve the two uniform cubic spline systems directly here,
        // independent of the closed form used for production sampling.
        let h = PI / 90.;
        for offset in [-3.11_f64, -1.75, 0., 0.264, 1.57, 3.05] {
            let (sin, cos) = offset.sin_cos();
            let centre = [-7. * sin, 7. * cos];
            let nodes: Vec<_> = (0..=90)
                .map(|k| {
                    let a = offset + k as f64 * h;
                    [a.cos(), a.sin()]
                })
                .collect();
            let mut diagonal = [4.; 91];
            let mut m = [[0.; 2]; 91];
            for i in 1..90 {
                for j in 0..2 {
                    m[i][j] = 6. * (nodes[i - 1][j] - 2. * nodes[i][j] + nodes[i + 1][j]);
                    if i > 1 {
                        m[i][j] -= m[i - 1][j] / diagonal[i - 1];
                    }
                }
                if i > 1 {
                    diagonal[i] -= 1. / diagonal[i - 1];
                }
            }
            for i in (1..90).rev() {
                for j in 0..2 {
                    m[i][j] = (m[i][j] - m[i + 1][j]) / diagonal[i];
                }
            }
            for i in 0..90 {
                for t in [0., 0.06, 0.3, 0.5, 0.83, 1.] {
                    let u = 1. - t;
                    let a = offset + (i as f64 + t) * h;
                    let q = arc(centre, a);
                    for j in 0..2 {
                        let expected = nodes[i][j] * u
                            + nodes[i + 1][j] * t
                            + ((u * u * u - u) * m[i][j] + (t * t * t - t) * m[i + 1][j]) / 6.;
                        assert!((q[j] - expected).abs() < 1e-13);
                    }
                    assert!((bearing(centre, q[0], q[1]) - a).sin().abs() < 1e-12);
                }
            }
        }
    }

    #[test]
    fn knots_repeat_and_a_bearing_inverts_positions_between_knots() {
        for i in -3600..=3600 {
            let a = (i as f64 / 5.).to_radians();
            let [x, y] = unit(a);
            let error = x.hypot(y) - 1.;
            assert!(error.abs() < 3.87e-9 && error < 1e-14);
            if i % 10 == 0 {
                assert!(error.abs() < 1e-14);
            }
            let b = bearing([0.; 2], x, y);
            assert!((a - b).sin().abs() < 1e-14);
            let [v, w] = unit(a + 2. * PI);
            assert!((x - v).hypot(y - w) < 1e-14);
        }
        let [x, y] = unit(PI / 4.);
        assert!((1. - x.hypot(y) - 3.8675e-9).abs() < 1e-13);
    }
}
