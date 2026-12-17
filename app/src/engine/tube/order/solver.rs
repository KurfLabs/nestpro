//! TU444–446. Directed path between two fixed neighbours. Moving a
//! group preserves its orientation, including a split before its opening.
use std::ops::{Add, Sub};

/// Millionths of the selected units per move. The second cost only
/// breaks ties. A signed pair also represents a relocation's change.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) struct Score(pub i64, pub i64);

impl Add for Score {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(self.0 + rhs.0, self.1 + rhs.1)
    }
}
impl Sub for Score {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0 - rhs.0, self.1 - rhs.1)
    }
}

pub(super) const EXACT_LIMIT: usize = 12;

/// Nodes 0..n are the movable groups. Node n is split into two ends:
/// going out of it starts the run, returning to it completes the run.
pub(super) struct Route {
    n: usize,
    edges: Vec<Score>,
    before: Vec<Vec<bool>>,
}

impl Route {
    pub(super) fn new(n: usize, cost: impl Fn(usize, usize) -> Score) -> Self {
        let mut edges = Vec::with_capacity((n + 1) * (n + 1));
        for i in 0..=n {
            for j in 0..=n {
                edges.push(if i == j { Score::default() } else { cost(i, j) });
            }
        }
        Self { n, edges, before: vec![vec![false; n]; n] }
    }

    pub(super) fn require(&mut self, a: usize, b: usize) {
        self.before[a][b] = true;
    }

    /// TU452. A stable topological order. Eligible choices follow
    /// the candidate's priority. None means the requirements cycle.
    fn feasible(&self, priority: &[usize]) -> Option<Vec<usize>> {
        let mut counts = vec![0usize; self.n];
        for edges in &self.before {
            for (count, &edge) in counts.iter_mut().zip(edges) {
                *count += usize::from(edge);
            }
        }
        let mut path = Vec::with_capacity(self.n);
        while path.len() < self.n {
            let &v = priority.iter().find(|&&v| counts[v] == 0)?;
            counts[v] = usize::MAX;
            path.push(v);
            for (count, &edge) in counts.iter_mut().zip(&self.before[v]) {
                if edge {
                    *count -= 1;
                }
            }
        }
        Some(path)
    }
    fn edge(&self, i: usize, j: usize) -> Score {
        self.edges[i * (self.n + 1) + j]
    }
    fn total(&self, path: &[usize]) -> Score {
        let mut from = self.n;
        let mut cost = Score::default();
        for &to in path {
            cost = cost + self.edge(from, to);
            from = to;
        }
        cost + self.edge(from, self.n)
    }

    // TU444. Keep the cheapest path to each last group for each subset.
    fn exact(&self) -> Option<Vec<usize>> {
        let n = self.n;
        let all = (1usize << n) - 1;
        let unreachable = Score(i64::MAX, i64::MAX);
        let mut table = vec![(unreachable, n); (all + 1) * n];
        let mut needs = vec![0usize; n];
        for j in 0..n {
            for k in 0..n {
                if self.before[k][j] {
                    needs[j] |= 1 << k;
                }
            }
            if needs[j] == 0 {
                table[(1 << j) * n + j] = (self.edge(n, j), n);
            }
        }
        for set in 1..=all {
            for last in 0..n {
                if set & (1 << last) == 0 {
                    continue;
                }
                let prev = set ^ (1 << last);
                if prev == 0 || prev & needs[last] != needs[last] {
                    continue;
                }
                for k in 0..n {
                    if prev & (1 << k) == 0 || table[prev * n + k].0 == unreachable {
                        continue;
                    }
                    let candidate = table[prev * n + k].0 + self.edge(k, last);
                    if candidate < table[set * n + last].0 {
                        table[set * n + last] = (candidate, k);
                    }
                }
            }
        }
        let mut last = (0..n)
            .filter(|&k| table[all * n + k].0 != unreachable)
            .min_by_key(|&k| table[all * n + k].0 + self.edge(k, n))?;
        let mut set = all;
        let mut order = vec![0; n];
        for step in order.iter_mut().rev() {
            *step = last;
            let next = table[set * n + last].1;
            set ^= 1 << last;
            last = next;
        }
        Some(order)
    }

    fn greedy(&self, backwards: bool) -> Vec<usize> {
        let mut left: Vec<_> = (0..self.n).collect();
        let mut from = self.n;
        let mut path = Vec::with_capacity(self.n);
        while !left.is_empty() {
            let i = (0..left.len())
                .min_by_key(|&k| {
                    let j = left[k];
                    (if backwards { self.edge(j, from) } else { self.edge(from, j) }, j)
                })
                .unwrap();
            from = left.swap_remove(i);
            path.push(from);
        }
        if backwards {
            path.reverse();
        }
        path
    }

    // TU445. Compare removing one group and reinserting it on another
    // link. Only three directed links change. Include both boundaries.
    fn improve(&self, path: &mut Vec<usize>) {
        for _ in 0..self.n.min(24) {
            let mut best = (Score::default(), 0, 0);
            for (i, &v) in path.iter().enumerate() {
                let a = if i == 0 { self.n } else { path[i - 1] };
                let b = path.get(i + 1).copied().unwrap_or(self.n);
                let remove = self.edge(a, b) - self.edge(a, v) - self.edge(v, b);
                // Insert after every required predecessor and before
                // any required successor, even on a non-adjacent move.
                let lo = path[..i].iter().rposition(|&x| self.before[x][v]).map_or(0, |k| k + 1);
                let hi = path.iter().position(|&x| self.before[v][x]).unwrap_or(self.n);
                for j in lo..=hi {
                    if j == i || j == i + 1 {
                        continue;
                    }
                    let before = if j == 0 { self.n } else { path[j - 1] };
                    let after = path.get(j).copied().unwrap_or(self.n);
                    let change = remove + self.edge(before, v) + self.edge(v, after) - self.edge(before, after);
                    if change < best.0 {
                        best = (change, i, j);
                    }
                }
            }
            let (_, i, j) = best;
            if i == j {
                break;
            }
            let v = path.remove(i);
            path.insert(j - usize::from(j > i), v);
        }
    }

    pub(super) fn solve(&self, along: Vec<usize>, bearing: Vec<usize>) -> Option<Vec<usize>> {
        let original: Vec<_> = (0..self.n).collect();
        if self.n <= 1 {
            return self.feasible(&original);
        }
        let stable = self.feasible(&original)?;
        let candidate = if self.n <= EXACT_LIMIT {
            self.exact()?
        } else {
            let mut best = stable.clone();
            for mut priority in [along, bearing, self.greedy(false), self.greedy(true)] {
                for _ in 0..2 {
                    let path = self.feasible(&priority)?;
                    if self.total(&path) < self.total(&best) {
                        best = path;
                    }
                    priority.reverse();
                }
            }
            self.improve(&mut best);
            best
        };
        // TU446. Keep a feasible original order on a tie. Where it
        // violates a constraint, accept the feasible order on its own merits.
        Some(if stable != original || self.total(&candidate) < self.total(&original) { candidate } else { original })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Independent enumeration. Include the return to the fixed next
    // cut and make the cost in each direction different.
    fn best(r: &Route, order: &mut [usize], from: usize) -> Score {
        if from == order.len() {
            for i in 0..order.len() {
                if order[..i].iter().any(|&j| r.before[order[i]][j]) {
                    return Score(i64::MAX, i64::MAX);
                }
            }
            return std::iter::once(r.n)
                .chain(order.iter().copied())
                .zip(order.iter().copied().chain([r.n]))
                .fold(Score::default(), |sum, (a, b)| sum + r.edge(a, b));
        }
        let mut answer = Score(i64::MAX, i64::MAX);
        for j in from..order.len() {
            order.swap(j, from);
            answer = answer.min(best(r, order, from + 1));
            order.swap(j, from);
        }
        answer
    }

    #[test]
    fn exact_order_agrees_with_permutations_including_the_exit() {
        for n in 1..=7 {
            for seed in 0..13 {
                let r = Route::new(n, |a, b| {
                    Score(
                        ((23 * a + 31 * b + 11 * a * b + seed * (a * a + b)) % 19) as i64,
                        ((7 * a * b + seed * b * b) % 13) as i64,
                    )
                });
                let mut original: Vec<_> = (0..n).collect();
                let order = r.solve(original.clone(), original.clone()).unwrap();
                assert_eq!(r.total(&order), best(&r, &mut original, 0));
                if r.total(&order) == r.total(&original) {
                    assert_eq!(order, original);
                }
            }
        }
    }

    #[test]
    fn required_order_agrees_with_enumeration_and_refuses_cycles() {
        for n in [3, 6, 7, 12, 13, 35, 512] {
            for seed in 0..if n > 100 { 1 } else { 4 } {
                let mut r = Route::new(n, |a, b| {
                    Score(((a * a + 37 * b + seed + a * b * 17) % 41) as i64, ((a + 23 * b + seed * b) % 13) as i64)
                });
                let mut ids: Vec<_> = (0..n).collect();
                let mut priority = ids.clone();
                priority.reverse();
                r.require(n - 1, 0);
                for j in 1..n - 1 {
                    if (j + seed) % 3 != 0 {
                        r.require(j + 1, j);
                    }
                }
                let p = r.solve(ids.clone(), priority.clone()).unwrap();
                for (i, &a) in p.iter().enumerate() {
                    assert!(p[..i].iter().all(|&b| !r.before[a][b]));
                }
                if n <= 7 {
                    assert_eq!(r.total(&p), best(&r, &mut ids, 0));
                }
                let mut sorted = p.clone();
                sorted.sort_unstable();
                assert_eq!(sorted, ids);
                r.require(0, n - 1);
                assert!(r.solve(ids, priority).is_none());
            }
        }
    }

    #[test]
    fn large_directed_runs_keep_every_group_once_and_never_worsen_the_cost() {
        for n in [12, 13, 30, 63, 140] {
            for seed in 0..4 {
                let r = Route::new(n, |a, b| {
                    Score(
                        ((a * (b + 5) * 17 + seed * (a + 3) * b) % 81) as i64,
                        ((a * a + b * b * b + seed * a * b) % 11) as i64,
                    )
                });
                let original: Vec<_> = (0..n).collect();
                let mut bearing = original.clone();
                bearing.sort_by_key(|&i| i % 3);
                let mut result = r.solve(original.clone(), bearing).unwrap();
                assert!(r.total(&result) <= r.total(&original));
                result.sort_unstable();
                assert_eq!(result, original);
            }
        }
        let tied = Route::new(20, |_, _| Score(1, 1));
        let ids: Vec<_> = (0..20).collect();
        assert_eq!(tied.solve(ids.clone(), ids.clone()).unwrap(), ids);
    }
}
