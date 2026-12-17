//! TU112–TU114. The scrap split lies inside a later cut-out. The
//! full stroke, including both endpoints, must stay in that waste.
use super::*;
pub const DEFAULT_GAP: f64 = 0.1;

/// Intersect a line down the bar with the opening. Reject ambiguous
/// crossings, a line along the boundary, and a cut on the wrong flat.
fn interval(s: &Section, hole: &Feature, face: Face, across: f64) -> Result<[f64; 2], String> {
    let wrong = "Choose a straight line through one opening on a flat face, clear of the corners.";
    if s.shape == Shape::Round || !s.shape.faces().contains(&face) || !across.is_finite() {
        return Err(wrong.into());
    }
    let (lo, hi) = s.flat_limits(face, true);
    if across <= lo + EPS || across >= hi - EPS || (!wraps(s, hole) && hole.on != On::Face(face)) {
        return Err(wrong.into());
    }
    if hole.kind.marking() || hole.kind.scrap_split() || hole.tabs.is_some() {
        return Err("A scrap split must be followed by one closed opening without tabs.".into());
    }
    let path = drawing(s, hole);
    let mut u = -across;
    if s.shape.is_open() {
        u += heel::centre(s, face);
        if wraps(s, hole) && (heel::inside_station(s, u) - heel::inner_centre(s, face) + across).abs() > EPS {
            return Err("Place the split further onto the flat so it stays in the waste on both walls.".into());
        }
    } else {
        u += profile::centre(s, face);
        let [lo, hi] = marks::bounds(&path);
        let turn = s.perimeter();
        u += turn * (((lo[1] + hi[1]) * 0.5 - u) / turn).round();
    }
    let mut hits = Vec::new();
    for pair in path.windows(2) {
        let ([x, a], [y, b]) = (pair[0], pair[1]);
        if (a - u).abs() <= EPS && (b - u).abs() <= EPS {
            return Err(wrong.into());
        }
        if (a > u) != (b > u) {
            hits.push(x + (y - x) * (u - a) / (b - a))
        }
    }
    hits.sort_by(f64::total_cmp);
    let [left, right] = hits.as_slice() else { return Err(wrong.into()) };
    if path.iter().any(|&[x, v]| (v - u).abs() < EPS && x > *left + EPS && x < *right - EPS) {
        return Err(wrong.into());
    }
    Ok([*left, *right])
}

pub(in crate::engine::tube) fn check_split(p: &TubePart, k: usize) -> Result<(), String> {
    let Some(next) = p.features.get(k + 1) else {
        return Err("Move the split immediately before its opening or remove it.".into());
    };
    let f = &p.features[k];
    let (Kind::ScrapSplit { length }, On::Face(face)) = (&f.kind, f.on) else {
        return Err("Choose a flat face for the split.".into());
    };
    let [lo, hi] = interval(&p.section, next, face, f.across)?;
    if f.along - 0.5 * length <= lo + EPS || f.along + 0.5 * length >= hi - EPS {
        return Err("The scrap split reaches outside the next opening. Shorten it or move it with its opening.".into());
    }
    Ok(())
}

impl TubePart {
    /// Insert immediately before the opening. The coordinates stay in
    /// the drawing, so a later edit must recheck the full interval.
    pub fn split_scrap(&mut self, k: usize, face: Face, across: f64, gap: f64) -> Result<(), String> {
        let next = self.features.get(k).ok_or("Choose an existing opening to split its waste.")?;
        if k > 0 && self.features[k - 1].kind.scrap_split() {
            return Err("The opening already has a scrap split. Edit or remove that split first.".into());
        }
        if !gap.is_finite() || gap <= EPS {
            return Err("Give a positive gap in mm to keep the split inside the opening.".into());
        }
        let [lo, hi] = interval(&self.section, next, face, across)?;
        let length = hi - lo - 2. * gap;
        split_length(length)?;
        let feature = Feature {
            on: On::Face(face),
            kind: Kind::ScrapSplit { length },
            along: (lo + hi) / 2.,
            across,
            lead: None,
            finish: None,
            entry_angle: None,
            tabs: None,
        };
        let f = self.fit(feature)?;
        self.features.insert(k, f);
        Ok(())
    }
}
