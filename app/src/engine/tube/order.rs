//! TU438–449. Optional cut ordering on one editable drawing. A saved
//! program is never reordered. Nominal moves omit leads and machine setup.
mod solver;
use super::{CutPoint, TubePart, cut_path, end_path, move_length, roll_for};
use crate::engine::tubeprogram;
use serde::Serialize;
use solver::{EXACT_LIMIT, Route, Score};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Goal {
    Travel,
    Rotation,
}

#[derive(Default, Clone, Copy, Debug, Serialize)]
pub struct Motion {
    pub travel_mm: f64,
    pub rotation_deg: f64,
    pub along_mm: f64,
}

impl Motion {
    fn between(part: &TubePart, a: CutPoint, b: CutPoint) -> Self {
        let turn = (roll_for(b.tool) - roll_for(a.tool) + 180.).rem_euclid(360.) - 180.;
        Self {
            travel_mm: move_length(&part.section, (a.p, a.tool), (b.p, b.tool)),
            rotation_deg: turn.abs(),
            along_mm: (a.p[0] - b.p[0]).abs(),
        }
    }
    fn add(&mut self, other: Self) {
        self.travel_mm += other.travel_mm;
        self.rotation_deg += other.rotation_deg;
        self.along_mm += other.along_mm;
    }
    // TU443. Quantise individual moves, not the reported physical totals.
    fn score(self, goal: Goal) -> Score {
        let length = (self.travel_mm * 1e6).round() as i64;
        let turn = (self.rotation_deg * 1e6).round() as i64;
        match goal {
            Goal::Travel => Score(length, turn),
            Goal::Rotation => Score(turn, length),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Hold {
    Free,
    Mark,
    Fixed,
}

/// Numbers follow the feature list, omitting start and separation.
/// A partner number always refers to the original list.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Step {
    pub original: usize,
    pub position: usize,
    pub hold: Hold,
    pub partner: Option<usize>,
    pub incoming: Motion,
}

#[derive(Debug, Serialize)]
pub struct Proposal {
    #[serde(skip)]
    pub part: TubePart,
    pub goal: Goal,
    pub before: Motion,
    pub after: Motion,
    pub to_separation: Motion,
    pub steps: Vec<Step>,
    pub changed: usize,
    pub pairs: usize,
    pub exact_runs: usize,
    pub heuristic_runs: usize,
}

impl Proposal {
    pub fn message(&self) -> String {
        let lead = if self.changed == 0 {
            "Order unchanged".to_owned()
        } else {
            format!("{} features renumbered", self.changed)
        };
        format!(
            "{lead} · Drawing travel {:.2} → {:.2} mm · Turn {:.2}° → {:.2}°",
            self.before.travel_mm, self.after.travel_mm, self.before.rotation_deg, self.after.rotation_deg
        )
    }
}

#[derive(Clone, Copy)]
struct Ends {
    start: CutPoint,
    end: CutPoint,
}

impl Ends {
    fn new(points: Vec<CutPoint>) -> Result<Self, String> {
        let Some((&start, &end)) = points.first().zip(points.last()) else {
            return Err("One cut has no path. Review the part before ordering it.".into());
        };
        if [start.p, end.p, start.tool, end.tool].into_iter().flatten().any(|v| !v.is_finite()) {
            return Err("Check the cut positions and directions before ordering this part.".into());
        }
        Ok(Self { start, end })
    }
}

#[derive(Clone, Copy)]
struct Group {
    first: usize,
    last: usize,
    hold: Hold,
}

fn pins(input: &str, n: usize) -> Result<Vec<bool>, String> {
    let mut result = vec![false; n];
    if input.trim().is_empty() {
        return Ok(result);
    }
    let error =
        || format!("Enter fixed feature numbers from 1 to {n}, separated by commas. Keep ranges in ascending order.");
    let index =
        |s: &str| s.trim().parse::<usize>().ok().filter(|i| (1..=n).contains(i)).map(|i| i - 1).ok_or_else(error);
    for item in input.split(',') {
        let (a, b) = item.split_once('-').unwrap_or((item, item));
        let (a, b) = (index(a)?, index(b)?);
        if b < a {
            return Err(error());
        }
        result[a..=b].fill(true);
    }
    Ok(result)
}

fn groups(part: &TubePart, fixed: &str) -> Result<Vec<Group>, String> {
    let pins = pins(fixed, part.features.len())?;
    let mut groups = Vec::new();
    let mut i = 0;
    while i < part.features.len() {
        let f = &part.features[i];
        // TU439. check() has already checked this exact opening against
        // its preceding split. Keep both even if one number is pinned.
        let last = i + usize::from(f.kind.scrap_split());
        let hold = if f.kind.marking() {
            Hold::Mark
        } else if pins[i] || pins[last] {
            Hold::Fixed
        } else {
            Hold::Free
        };
        groups.push(Group { first: i, last, hold });
        i = last + 1;
    }
    Ok(groups)
}

/// TU440. Optimise only between fixed neighbours. The interior move in
/// a split pair is constant and enters the final totals exactly once.
fn optimise_run(
    part: &TubePart,
    cuts: &[Ends],
    run: &mut [Group],
    goal: Goal,
    required: &[(usize, usize)],
) -> Result<(), String> {
    let n = run.len();
    // cuts[0] is the drawing start. Feature k is cuts[k+1].
    let incoming = cuts[run[0].first].end;
    let outgoing = cuts[run[n - 1].last + 2].start;
    let start = |i: usize| if i == n { outgoing } else { cuts[run[i].first + 1].start };
    let end = |i: usize| if i == n { incoming } else { cuts[run[i].last + 1].end };
    let mut route = Route::new(n, |i, j| Motion::between(part, end(i), start(j)).score(goal));
    // TU452. Fold requirements on either member into the whole group.
    // Constraints between different runs are checked on the final list.
    if !required.is_empty() {
        let mut group = vec![None; part.features.len()];
        for (k, g) in run.iter().enumerate() {
            group[g.first..=g.last].fill(Some(k));
        }
        for &(a, b) in required {
            if let (Some(i), Some(j)) = (group[a], group[b])
                && i != j
            {
                route.require(i, j);
            }
        }
    }
    let mut along: Vec<_> = (0..n).collect();
    along.sort_by(|&i, &j| start(i).p[0].total_cmp(&start(j).p[0]));
    let mut bearing = along.clone();
    bearing.sort_by(|&i, &j| roll_for(start(i).tool).total_cmp(&roll_for(start(j).tool)));
    let order = route.solve(along, bearing).ok_or("No cut order meets all steady-rest limits in this group. Check the section, splits and cut-outs against the selected target.")?;
    let original = run.to_vec();
    for (target, i) in run.iter_mut().zip(order) {
        *target = original[i];
    }
    Ok(())
}

pub fn propose(part: &TubePart, goal: Goal, fixed: &str) -> Result<Proposal, String> {
    constrained(part, goal, fixed, &[])
}

/// TU452–453. Each requirement is an ordered pair of original indices.
pub(in crate::engine) fn constrained(
    part: &TubePart,
    goal: Goal,
    fixed: &str,
    required: &[(usize, usize)],
) -> Result<Proposal, String> {
    tubeprogram::check(part)?;
    if required.iter().any(|&(a, b)| a >= part.features.len() || b >= part.features.len() || a == b) {
        return Err("Check the feature numbers in the steady-rest requirements.".into());
    }
    let mut order = groups(part, fixed)?;
    let mut cuts = Vec::with_capacity(part.features.len() + 2);
    cuts.push(Ends::new(end_path(part, false))?);
    for k in 0..part.features.len() {
        cuts.push(Ends::new(cut_path(part, k))?);
    }
    cuts.push(Ends::new(end_path(part, true))?);
    let mut before = Motion::default();
    for pair in cuts.windows(2) {
        before.add(Motion::between(part, pair[0].end, pair[1].start));
    }
    let (mut exact_runs, mut heuristic_runs) = (0, 0);
    for run in order.split_mut(|g| g.hold != Hold::Free).filter(|s| s.len() > 1) {
        if run.len() <= EXACT_LIMIT {
            exact_runs += 1;
        } else {
            heuristic_runs += 1;
        }
        optimise_run(part, &cuts, run, goal, required)?;
    }

    let mut candidate = part.clone();
    let mut steps = Vec::with_capacity(part.features.len());
    let mut previous = cuts[0].end;
    let mut after = Motion::default();
    let mut pairs = 0;
    let mut changed = 0;
    for g in order {
        let paired = g.first != g.last;
        pairs += usize::from(paired);
        for k in g.first..=g.last {
            let incoming = Motion::between(part, previous, cuts[k + 1].start);
            after.add(incoming);
            let position = steps.len();
            if k != position {
                candidate.features[position] = part.features[k].clone();
                changed += 1;
            }
            let partner = paired.then_some(if k == g.first { g.last + 1 } else { g.first + 1 });
            steps.push(Step { original: k + 1, position: position + 1, hold: g.hold, partner, incoming });
            previous = cuts[k + 1].end;
        }
    }
    let mut positions = vec![0; steps.len()];
    for step in &steps {
        positions[step.original - 1] = step.position;
    }
    for &(a, b) in required {
        if positions[a] >= positions[b] {
            return Err(format!(
                "The steady rest requires feature {} before feature {}. Review the held features, marks and split pairs.",
                a + 1,
                b + 1
            ));
        }
    }
    let to_separation = Motion::between(part, previous, cuts[cuts.len() - 1].start);
    after.add(to_separation);
    if changed > 0 {
        tubeprogram::check(&candidate)?;
    }
    Ok(Proposal {
        part: candidate,
        goal,
        before,
        after,
        to_separation,
        steps,
        changed,
        pairs,
        exact_runs,
        heuristic_runs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tube::{self, Face, Feature, Kind, MarkJoins, On, Section, Shape, Tabs};

    fn drawing(shape: Shape) -> TubePart {
        let s = Section::new(shape, 100., Some(70.), 3., None).unwrap();
        TubePart::new("DEMO", 1, "Steel", s, 800., 2).unwrap()
    }
    fn opening(along: f64, on: On) -> Feature {
        Feature {
            on,
            kind: Kind::Hole { diameter: 12. },
            along,
            across: 0.,
            entry_angle: None,
            lead: None,
            finish: None,
            tabs: None,
        }
    }
    fn travel(p: &TubePart) -> f64 {
        tube::run(p).cuts.windows(2).map(|q| (q[1].pierce - q[0].end) * tube::RUN_MOVE).sum()
    }
    fn original_numbers(plan: &Proposal) -> Vec<usize> {
        plan.steps.iter().map(|v| v.original).collect()
    }

    #[test]
    fn includes_both_end_moves_on_open_and_closed_sections() {
        for shape in [
            Shape::Angle,
            Shape::AngleMirrored,
            Shape::Channel,
            Shape::CChannel,
            Shape::CChannelMirrored,
            Shape::Square,
            Shape::Rectangular,
            Shape::Round,
        ] {
            let mut p = drawing(shape);
            let on = if shape == Shape::Round { On::Projected(25.) } else { On::Face(shape.faces()[0]) };
            for along in [490., 100., 680., 310., 210.] {
                p.add_feature(opening(along, on)).unwrap();
            }
            p.features[3].tabs = Some(Tabs { positions: vec![], count: 2, width: 1., position: 50., optional: true });
            let a = propose(&p, Goal::Travel, "").unwrap();
            assert_eq!(original_numbers(&a), [2, 5, 4, 1, 3]);
            assert_eq!(a.exact_runs, 1);
            assert_eq!(a.heuristic_runs, 0);
            assert_eq!(a.part.features[2].tabs, p.features[3].tabs);
            assert_eq!(a.part.ends, p.ends);
            assert!(a.after.travel_mm < a.before.travel_mm);
            assert!((travel(&p) - a.before.travel_mm).abs() < 1e-7);
            assert!((travel(&a.part) - a.after.travel_mm).abs() < 1e-7);
            assert!(a.to_separation.travel_mm > 0.);
            assert_eq!(propose(&a.part, Goal::Travel, "").unwrap().changed, 0);
        }
    }

    #[test]
    fn pinning_either_member_keeps_the_directed_pair_and_blocks_crossings() {
        let mut p = drawing(Shape::Channel);
        let on = On::Face(Face::Bottom);
        for along in [200., 85., 450., 280., 320., 630., 520.] {
            p.add_feature(opening(along, on)).unwrap();
        }
        p.features[4].kind = Kind::Mark { points: vec![[-3., 0.], [3., 2.]], joins: MarkJoins::default(), heights: Default::default() };
        p.split_scrap(2, Face::Bottom, 0., 0.4).unwrap();
        // The opening alone forces the whole pair ahead. A mark
        // forbids crossings even when the user supplies no numbers.
        let forced = constrained(&p, Goal::Travel, "", &[(3, 0), (3, 1), (3, 4)]).unwrap();
        assert_eq!(&original_numbers(&forced)[..2], &[3, 4]);
        for (fixed, pairs) in [
            ("", vec![(3, 2)]),
            ("", vec![(7, 4)]),
            ("4", vec![(3, 0)]),
            ("", vec![(2, 0), (0, 3)]),
            ("", vec![(0, 8)]),
        ] {
            assert!(constrained(&p, Goal::Travel, fixed, &pairs).is_err());
        }
        let free = propose(&p, Goal::Travel, "").unwrap();
        assert_eq!(free.pairs, 1);
        assert_eq!(free.steps[5].hold, Hold::Mark);
        assert_eq!(free.steps[5].original, 6);
        assert!(free.steps[..5].iter().all(|v| v.original <= 5));
        assert!(free.steps[6..].iter().all(|v| v.original >= 7));
        let pair = free.steps.iter().position(|v| v.original == 3).unwrap();
        assert_eq!(free.steps[pair + 1].original, 4);
        assert_eq!(free.steps[pair + 1].partner, Some(3));
        assert_eq!(free.steps[pair].partner, Some(4));
        for fixed in ["3", "4", " 3 - 4 ", "4,4,3"] {
            let result = propose(&p, Goal::Travel, fixed).unwrap();
            for k in [2, 3] {
                assert_eq!(result.steps[k].hold, Hold::Fixed);
                assert_eq!(result.steps[k].original, k + 1);
            }
            assert_eq!(result.steps[4].original, 5);
            assert_eq!(result.steps[5].original, 6);
            assert_eq!(result.exact_runs, 2);
        }
        assert_eq!(propose(&p, Goal::Travel, "1-8").unwrap().part, p);
        for bad in ["0", "2,", "1-4-7", "3-1", "9", "1-9999999999", "-1", "1.1", "0-2"] {
            assert!(propose(&p, Goal::Travel, bad).unwrap_err().contains("fixed"));
        }
        p.features.swap(2, 3);
        assert!(propose(&p, Goal::Travel, "").is_err());
    }

    #[test]
    fn rotating_between_opposite_flanges_is_a_separate_choice() {
        let mut p = drawing(Shape::Channel);
        for (i, x) in [45., 270., 485., 740.].into_iter().enumerate() {
            p.add_feature(opening(x, On::Face(if i % 2 == 0 { Face::Side } else { Face::OtherSide }))).unwrap();
        }
        let move_plan = propose(&p, Goal::Travel, "").unwrap();
        let roll_plan = propose(&p, Goal::Rotation, "").unwrap();
        assert!(roll_plan.after.rotation_deg < roll_plan.before.rotation_deg);
        assert!(roll_plan.after.rotation_deg <= move_plan.after.rotation_deg);
        assert!(move_plan.after.travel_mm <= roll_plan.after.travel_mm + 1e-8);
        assert!(roll_plan.changed > 0);
    }

    #[test]
    fn wraps_the_short_way_and_handles_zero_or_one_feature() {
        let mut p = drawing(Shape::Round);
        let empty = propose(&p, Goal::Rotation, "").unwrap();
        assert_eq!(empty.changed, 0);
        assert_eq!(empty.before.travel_mm, empty.to_separation.travel_mm);
        p.add_feature(opening(80., On::Around(355.))).unwrap();
        assert_eq!(propose(&p, Goal::Rotation, "").unwrap().changed, 0);
        p.add_feature(opening(220., On::Around(5.))).unwrap();
        let route = propose(&p, Goal::Rotation, "1-2").unwrap();
        assert!((route.steps[1].incoming.rotation_deg - 10.).abs() < 1e-7);
        p.features[0].along = f64::NAN;
        assert!(propose(&p, Goal::Travel, "").is_err());
    }
}
