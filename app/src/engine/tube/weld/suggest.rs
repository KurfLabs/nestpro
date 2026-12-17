//! TU341. Find the longitudinal line furthest from any feature.
use super::{EPS, Face, On, Range, Shape, Stations, TubePart, Weld, WeldCheck, flat};

impl Stations {
    fn free(&self, on: On, domain: [f64; 2], clearance: f64, occupied: &mut Vec<(f64, f64)>) -> Option<f64> {
        let [left, right] = domain;
        let centre = (left + right) * 0.5;
        occupied.clear();
        let mut add = |b: Range, d: f64| {
            let b = b.near(centre);
            let grow = d / b.scale;
            for shift in [-b.period, 0., b.period] {
                let lo = b.lo + shift - grow;
                let hi = b.hi + shift + grow;
                if lo < right && hi > left {
                    occupied.push((lo.max(left), hi.min(right)))
                }
            }
        };
        for feature in &self.occupied {
            if let Some(q) = feature.projected {
                add(q.band(clearance), 0.);
            } else {
                add(Range::new(self.turns[0], on, feature.outside), clearance);
                if let Some(inner) = feature.inside {
                    add(Range::new(self.turns[1], on, inner), clearance)
                }
            }
        }
        occupied.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut last = left;
        let mut longest = 0.;
        let mut best = None;
        for (lo, hi) in occupied.iter().copied().chain(std::iter::once((right, right))) {
            if lo - last > longest {
                longest = lo - last;
                best = Some((last + lo) * 0.5)
            }
            last = last.max(hi);
        }
        best
    }
}

impl TubePart {
    /// Only propose a location. Moving a hole never moves the saved weld.
    pub fn suggest_weld(&self, clearance_mm: f64) -> Result<WeldCheck, String> {
        let s = &self.section;
        let stations = Stations::for_part(self)?;
        let round = s.shape == Shape::Round;
        let mut best: Option<WeldCheck> = None;
        if stations.occupied.is_empty() {
            let on = if round { On::Around(0.) } else { On::Face(Face::Top) };
            return Ok(stations.report(Weld::new(s, on, 0., clearance_mm)?));
        }
        let mut occupied = Vec::new();
        for &face in s.shape.faces() {
            let (on, domain) = if round {
                (On::Around(0.), [0., 1.])
            } else {
                let end = flat(s, face);
                (On::Face(face), [-end, end])
            };
            let mut low = 0.;
            let mut high = stations.turns[0] * 0.5;
            let mut candidate = None;
            for _ in 0..48 {
                let d = 0.5 * (low + high);
                if let Some(t) = stations.free(on, domain, d, &mut occupied) {
                    low = d;
                    candidate = Some(t);
                } else {
                    high = d;
                }
            }
            if let Some(t) = candidate {
                let (on, across) =
                    if round { (On::Around((360e9 * t).round() / 1e9), 0.) } else { (on, (t * 1e9).round() / 1e9) };
                let position = Weld::new(s, on, across, clearance_mm)?;
                let report = stations.report(position);
                if let Some(closest) = report.closest
                    && best.as_ref().and_then(|r| r.closest).is_none_or(|old| closest.gap() > old.gap() + EPS)
                {
                    best = Some(report)
                }
            }
            if round {
                break;
            }
        }
        let report = best.ok_or(
            "Every possible weld position meets a feature. Move a feature or choose the weld position manually.",
        )?;
        if let Some(g) = report.closest
            && (g.gap() <= EPS || !report.conflicts.is_empty())
        {
            return Err(format!(
                "The most room available at the weld is {:.4} mm. Move an opening or mark, or review the required clearance.",
                g.gap()
            ));
        }
        Ok(report)
    }
}
