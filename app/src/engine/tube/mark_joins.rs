//! TU259–261. A mark is a continuous stroke. Its spans meet at
//! numbered drawing vertices, even when a curved surface needs
//! intermediate contacts between two such vertices.

use super::{CutPoint, Feature, Kind, MAX_MARK_POINTS, Section, feature_path};
use serde::{Deserialize, Serialize};

/// One-based numbers of shared interior points in drawing order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MarkJoins(Vec<usize>);

impl MarkJoins {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn spans(&self) -> usize {
        self.0.len() + 1
    }

    pub fn parse(s: &str) -> Result<Self, String> {
        if s.trim().eq_ignore_ascii_case("none") {
            return Ok(Self::default());
        }
        let mut out = Vec::new();
        for v in s.split(',') {
            let i = v
                .trim()
                .parse::<usize>()
                .map_err(|_| "Give comma-separated mark point numbers such as 2,5 or none.")?;
            out.push(i);
            if out.len() > MAX_MARK_POINTS - 2 {
                return Err("There are too many joins for one mark.".into());
            }
        }
        Ok(Self(out))
    }
    pub(super) fn check(&self, points: usize) -> Result<(), String> {
        let mut last = 1;
        for &i in &self.0 {
            if i <= last || i >= points {
                return Err(format!(
                    "A mark join must be an interior point. Give increasing point numbers between 1 and {points}, excluding both ends, or none."
                ));
            }
            last = i;
        }
        Ok(())
    }

    pub fn contains(&self, i: usize) -> bool {
        self.0.binary_search(&i).is_ok()
    }
    pub fn set(&mut self, i: usize, on: bool) {
        match (self.0.binary_search(&i), on) {
            (Ok(at), false) => {
                self.0.remove(at);
            }
            (Err(at), true) => self.0.insert(at, i),
            _ => {}
        }
    }
    pub fn inserted(&mut self, i: usize) {
        for n in &mut self.0 {
            if *n >= i {
                *n = n.saturating_add(1);
            }
        }
    }
    pub fn removed(&mut self, i: usize, remaining: usize) {
        self.0.retain_mut(|n| {
            if *n == i {
                return false;
            }
            if *n > i {
                *n -= 1;
            }
            *n > 1 && *n < remaining
        });
    }
}

/// Use the ordinary drawing path on each side of a shared vertex. Its
/// two copies belong to distinct spans of one mark. On round stock the
/// number of inserted points depends on the diameter and projection.
pub(in crate::engine) fn mark_paths(s: &Section, f: &Feature) -> Result<Vec<Vec<CutPoint>>, String> {
    let Kind::Mark { points, joins, .. } = &f.kind else { return Err("Select a mark before preparing its spans.".into()) };
    f.kind.check()?;
    // TU664. Split a measured path only after resolving the chord
    // across the two end spans. Both copies of each join agree.
    if let Some(path) = super::mark_heights::path(s, f)? {
        let mut out = Vec::with_capacity(joins.spans());
        let mut start = 0;
        for end in joins.0.iter().copied().chain([points.len()]) {
            out.push(path[start..end].to_vec());
            start = end - 1;
        }
        return Ok(out);
    }
    if joins.is_empty() {
        return Ok(vec![feature_path(s, f).points]);
    }
    let mut out = Vec::with_capacity(joins.spans());
    let mut span = f.clone();
    let mut start = 0;
    for end in joins.0.iter().copied().chain([points.len()]) {
        span.kind = Kind::Mark { points: points[start..end].to_vec(), joins: MarkJoins::default(), heights: Default::default() };
        out.push(feature_path(s, &span).points);
        start = end - 1;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn updates_follow_the_same_point_when_a_neighbour_is_changed() {
        let mut joins = MarkJoins::parse("2, 4,5").unwrap();
        assert!(joins.check(6).is_ok());
        assert!(joins.contains(2));
        joins.set(3, true);
        joins.set(4, false);
        joins.inserted(2);
        assert_eq!(joins.0, [3, 4, 6]);
        joins.removed(4, 6);
        assert_eq!(joins.0, [3, 5]);
        joins.removed(6, 5);
        assert_eq!(joins.0, [3]);
        joins.removed(1, 4);
        joins.removed(1, 3);
        assert!(joins.is_empty());
        for t in ["0", "1", "3,2", "2,2", "5", "3,", "2.0", "", "4,7", "18446744073709551615"] {
            assert!(MarkJoins::parse(t).and_then(|j| j.check(5)).is_err(), "{t}");
        }
        assert!(MarkJoins::parse("none").unwrap().is_empty());
    }
    #[test]
    fn an_old_job_stays_unsegmented_and_an_invalid_join_cannot_be_prepared() {
        let payload = serde_json::json!({"mark":{"points":[[0.,0.],[3.,1.],[6.,0.]]}});
        let mut k: Kind = serde_json::from_value(payload.clone()).unwrap();
        assert_eq!(serde_json::to_value(&k).unwrap(), payload);
        assert!(k.check().is_ok());
        let Kind::Mark { joins, .. } = &mut k else { panic!() };
        joins.set(3, true);
        assert!(k.check().unwrap_err().contains("interior"));
    }
}
