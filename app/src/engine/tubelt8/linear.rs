//! TU128. Spacing between two vertices on one span of a native
//! study. The stock trimming program has its own subdivision rules.
const LIMIT: usize = 65_536;

/// Fractions after the first point, including the endpoint exactly.
pub(super) fn stops(length: f64) -> Result<Vec<f64>, String> {
    if !length.is_finite() || length < 0. || length > LIMIT as f64 * 10. {
        return Err("Shorten the span before sampling the LT8 path.".into());
    }
    let mut out = Vec::new();
    divide(&mut out, length, 0., 1.)?;
    Ok(out)
}

fn divide(out: &mut Vec<f64>, length: f64, start: f64, end: f64) -> Result<(), String> {
    // TL214. Keep the uneven division in travel order on long runs.
    if length > 62.5 {
        let mid = start + 0.56 * (end - start);
        divide(out, length * 0.56, start, mid)?;
        return divide(out, length * 0.44, mid, end);
    }
    let count = ((length * 1.2 / 10. - 1e-10).ceil() as usize).max(1);
    if count > LIMIT - out.len() {
        return Err("Too many points on one LT8 span. Shorten this run.".into());
    }
    out.extend((1..count).map(|i| start + (end - start) * i as f64 / count as f64));
    out.push(end);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flat_runs_keep_their_direction_and_exact_endpoint() {
        for (length, count) in
            [(0., 1), (5., 1), (24., 3), (25., 3), (25.1, 4), (30., 4), (65., 9), (80., 11), (160., 21)]
        {
            let t = stops(length).unwrap();
            assert_eq!(t.len(), count, "{length}");
            assert_eq!(t.last(), Some(&1.));
            let mut before = 0.;
            for u in t {
                assert!(u > before && (u - before) * length < 8.334);
                before = u;
            }
        }
        let t = stops(65.).unwrap();
        assert!((t[4] - 0.56).abs() < 1e-12);
        let t = stops(160.).unwrap();
        assert!((t[6] - 0.3136).abs() < 1e-12);
        assert!(stops(f64::INFINITY).is_err() && stops(1e6).is_err());
    }
}
