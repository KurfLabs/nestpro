//! TL290, TL293, TU280. A forward move uses the adjacent cut endpoints.
//! The return list can keep a waste split ahead of its window. Follow
//! its recorded links and verify that it visits each cut exactly once.
use super::{DEGREES, MM, MM_PER_INCH, Node, UNIT, length, point, turn_error};
use serde::Serialize;

mod alternate;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Check {
    pub forward_endpoints: usize,
    pub reverse_endpoints: usize,
    pub forward_modes: usize,
    pub reverse_modes: usize,
    pub repeated_fields: usize,
    pub front_angles: usize,
    pub reverse_down_before: Vec<usize>,
    pub reverse_samples: Vec<usize>,
    pub order_matches: Option<bool>,
    pub split_pairs: usize,
    pub head_flags: usize,
    pub requested_transfers: usize,
    pub max_position_error_mm: f64,
    pub max_direction_error: f64,
    pub max_turn_error_deg: f64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reverse_order: Vec<usize>,
    pub error: Option<String>,
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    length([a[0] - b[0], a[1] - b[1], a[2] - b[2]])
}

impl Check {
    pub(super) fn inspect(root: &Node, inch: bool, targets: [&str; 2]) -> Self {
        let mut r = Self::default();
        let Some(cuts) = root.child("geometrie") else { return r };
        let scale = if inch { MM_PER_INCH } else { 1. };
        for (reverse, key) in [(false, "rapidi"), (true, "rapidi_invertiti")] {
            let Some(group) = root.child(key) else {
                continue;
            };
            let label = if reverse { "Reverse" } else { "Forward" };
            if root.children(key).count() != 1 {
                r.error = Some(format!("{label} travel occurs more than once. Export a single travel list."));
                return r;
            }
            // TL299. Compare the request before the post can force a lift.
            if !reverse && let Err(e) = r.head_requests(&cuts.kids, group) {
                r.error = Some(format!("{label} travel. {e} Check the saved head-down requests."));
                return r;
            }
            // Some older documents declare travel modes only. Avoid
            // crediting those with a successful endpoint comparison.
            if !group.kids.iter().any(|m| m.child("geo_iniziale").is_some() || m.child("geo_finale").is_some()) {
                continue;
            }
            if let Err(e) = r.list(&cuts.kids, group, reverse, scale) {
                r.error = Some(format!("{label} travel. {e} Check the saved cut sequence."));
                return r;
            }
        }
        if let Err(e) = r.alternate(root, &cuts.kids, targets, scale) {
            r.error = Some(e);
        }
        r
    }

    fn head_requests(&mut self, cuts: &[Node], group: &Node) -> Result<(), String> {
        for (i, cut) in cuts.iter().enumerate() {
            for (j, tag, side) in [(i, "tb_in", "incoming"), (i + 1, "tb_out", "outgoing")] {
                let Some(n) = cut.child(tag) else { continue };
                let flag = n.text.trim();
                if cut.children(tag).count() != 1 || !n.kids.is_empty() || !matches!(flag, "0" | "1") {
                    return Err(format!("Cut {} needs a single {side} head flag.", i + 1));
                }
                let m = group.kids.get(j).ok_or_else(|| format!("Move {} is missing.", j + 1))?;
                if m.children("tipo").count() != 1 || m.child("tipo").is_none_or(|k| !k.kids.is_empty()) {
                    return Err(format!("Move {} needs one travel type.", j + 1));
                }
                let kind =
                    m.text_at("tipo").parse::<i64>().map_err(|_| format!("Move {} has an invalid type.", j + 1))?;
                let down = kind == 10;
                if (flag == "1") != down {
                    return Err(format!("The {side} flag of cut {} disagrees with move {}.", i + 1, j + 1));
                }
                self.head_flags += 1;
                self.requested_transfers += usize::from(tag == "tb_in" && down);
            }
        }
        Ok(())
    }

    fn list(&mut self, cuts: &[Node], group: &Node, reverse: bool, scale: f64) -> Result<(), String> {
        let n = cuts.len();
        if group.kids.len() != n + 1 || group.attr("n").is_some_and(|v| v.trim().parse() != Ok(n + 1)) {
            return Err(format!("Expected {} moves for {n} cuts.", n + 1));
        }
        let indexed = group.kids.iter().any(|m| m.attr("id").is_some());
        let declared = group.kids.iter().any(|m| m.child("tipo").is_some());
        let mut used = vec![false; n + 1];
        let mut last = 0;
        for (i, m) in group.kids.iter().enumerate() {
            let number = i + 1;
            if m.tag != "info_rapido" || (indexed && m.attr("id").and_then(|k| k.trim().parse().ok()) != Some(number)) {
                return Err(format!("Move {number} is missing or out of sequence."));
            }
            let index = |key: &str| -> Result<usize, String> {
                if m.children(key).count() == 1
                    && let Some(q) = m.child(key)
                    && q.kids.is_empty()
                    && let Ok(idx) = q.text.trim().parse::<usize>()
                    && idx <= n
                {
                    return Ok(idx);
                }
                Err(format!("Move {number} has a missing or invalid cut number."))
            };
            let from = index("geo_iniziale")?;
            let to = index("geo_finale")?;
            if from != last || (to == 0) != (i == n) || used[to] || (!reverse && i < n && to != number) {
                return Err(format!("Move {number} does not connect the expected cuts."));
            }
            if declared {
                self.record_mode(m, i, n, to, reverse)?;
            }
            last = to;
            used[to] = true;
            if reverse && to != 0 {
                self.reverse_order.push(to);
            }
            for (tag, id) in [("pt_inizio", from), ("pt_fine", to)] {
                if m.children(tag).count() != usize::from(id > 0) {
                    return Err(format!("Move {number} has a missing or extra endpoint."));
                }
                if id == 0 {
                    continue;
                }
                let cut = &cuts[id - 1];
                let other = if tag == "pt_inizio" {
                    cut.child("facce")
                        .and_then(|f| f.kids.last())
                        .and_then(|f| f.child("punti"))
                        .and_then(|p| p.kids.last())
                } else {
                    cut.at("facce/info_faccia/pt_inizio")
                };
                let Some(reference) = other else {
                    return Err(format!("Cut {id} has no matching endpoint."));
                };
                let actual = m.child(tag).unwrap();
                self.same_point(actual, reference, scale)
                    .map_err(|why| format!("Move {number} disagrees with the endpoint of cut {id}. {why}"))?;
                if reverse {
                    self.reverse_endpoints += 1;
                } else {
                    self.forward_endpoints += 1;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
