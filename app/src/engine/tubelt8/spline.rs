//! TU206, TU319. A natural cubic through a sequence of points
//! with a common parameter for all coordinates. Use the same
//! polynomial for the position and direction at a given station.
use crate::engine::tube::V3;

pub(in crate::engine) struct Guide {
    at: Vec<f64>,
    value: Vec<V3>,
    second: Vec<V3>,
}

impl Guide {
    pub(in crate::engine) fn fit(at: Vec<f64>, value: Vec<V3>) -> Option<Self> {
        let n = at.len();
        if n < 3 || n != value.len() || at[0] != 0. || at.windows(2).any(|v| !v[1].is_finite() || v[1] <= v[0]) {
            return None;
        }
        let mut upper = vec![0.; n];
        let mut second = vec![[0.; 3]; n];
        for j in 1..n - 1 {
            let x = at[j] - at[j - 1];
            let y = at[j + 1] - at[j];
            let d = 2. * (x + y) - x * upper[j - 1];
            upper[j] = y / d;
            for k in 0..3 {
                let left = (value[j][k] - value[j - 1][k]) / x;
                let right = (value[j + 1][k] - value[j][k]) / y;
                second[j][k] = (6. * (right - left) - x * second[j - 1][k]) / d;
            }
        }
        for j in (1..n - 1).rev() {
            for k in 0..3 {
                second[j][k] -= upper[j] * second[j + 1][k];
            }
        }
        Some(Self { at, value, second })
    }

    pub(in crate::engine) fn sample(&self, t: f64) -> V3 {
        let x = t.clamp(0., 1.) * self.at[self.at.len() - 1];
        let i = self.at.partition_point(|v| *v < x).saturating_sub(1);
        let h = self.at[i + 1] - self.at[i];
        let v = (x - self.at[i]) / h;
        let u = 1. - v;
        std::array::from_fn(|k| {
            u * self.value[i][k]
                + v * self.value[i + 1][k]
                + h * h / 6. * ((u * u * u - u) * self.second[i][k] + (v * v * v - v) * self.second[i + 1][k])
        })
    }

    pub(in crate::engine) fn tangent(&self, t: f64) -> V3 {
        let x = t.clamp(0., 1.) * self.at[self.at.len() - 1];
        let i = self.at.partition_point(|v| *v < x).saturating_sub(1);
        let h = self.at[i + 1] - self.at[i];
        let v = (x - self.at[i]) / h;
        let u = 1. - v;
        std::array::from_fn(|k| {
            (self.value[i + 1][k] - self.value[i][k]) / h
                + h / 6. * ((1. - 3. * u * u) * self.second[i][k] + (3. * v * v - 1.) * self.second[i + 1][k])
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn derivatives_follow_the_curve_on_unequal_intervals() {
        let s = Guide::fit(
            vec![0., 0.2, 1.7, 2., 5.],
            vec![[0., 0., 0.], [0.2, 1., 1.], [1.7, 3., 0.], [2., 2., -1.], [5., -1., 1.]],
        )
        .unwrap();
        for t in [0., 0.04, 0.29, 0.34, 0.4, 0.5, 0.999, 1.] {
            let v = s.tangent(t);
            let h = 1e-6_f64;
            let (a, b) = ((t - h).max(0.), (t + h).min(1.));
            let (left, right) = (s.sample(a), s.sample(b));
            for i in 0..3 {
                assert!(((right[i] - left[i]) / (5. * (b - a)) - v[i]).abs() < 1e-7)
            }
        }
        assert!(Guide::fit(vec![0., 1., 1.], vec![[0.; 3]; 3]).is_none());
    }
}
