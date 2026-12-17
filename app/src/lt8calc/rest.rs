//! TL131–138, TL358–360. The unrounded rest demand depends on the
//! lowest relevant edge from all earlier cuts. Keep the limit check
//! separate from the subsequent rounding and optional output line.
use super::{Machine, Part, Section, Settings, TubeCam, head_clearance, jet_reach, num3};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Position {
    pub head_max_x_mm: f64,
    pub head_mm: f64,
    pub jet_mm: f64,
    pub slug_mm: f64,
    pub earlier_cut: Option<usize>,
    pub earlier_edge_mm: Option<f64>,
    pub extra_mm: f64,
    pub shift_mm: f64,
    pub offset_mm: f64,
    pub required_mm: f64,
    pub limit_mm: f64,
    pub commanded_mm: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
struct Demand {
    head_x: f64,
    head: f64,
    jet: f64,
    slug: f64,
}

#[derive(Clone, Copy, Debug)]
struct Edge {
    x: f64,
    cut: Option<usize>,
}

impl Edge {
    fn include(&mut self, cut: usize, d: Demand) {
        let x = d.head_x - d.slug;
        if x < self.x {
            self.x = x;
            self.cut = Some(cut + 1);
        }
    }
}

pub(crate) struct Table {
    offset: f64,
    limit: f64,
    natural: f64,
    initial: Edge,
    cuts: Vec<Demand>,
}

impl Table {
    pub(super) fn new(part: &Part, set: &Settings, section: &Section) -> Self {
        let mut initial = Edge { x: 1e6, cut: None };
        let mut cuts = Vec::with_capacity(part.cuts.len());
        for (i, c) in part.cuts.iter().enumerate() {
            let mut head = 0.0f64;
            let mut jet = 0.0f64;
            for p in c.points() {
                head = head.max(head_clearance(p, set));
                jet = jet.max(jet_reach(p, set, section));
            }
            for p in &c.sampling {
                head = head.max(head_clearance(p, set));
            }
            let d = Demand { head_x: c.head_range(set.head_len).1, head, jet, slug: part.slug_shift(i, set, section) };
            // TL358. The front-trim pre-pass also includes zero shifts.
            if part.is_front_trim(i) {
                initial.include(i, d);
            }
            cuts.push(d);
        }
        Self { offset: set.rest_offset, limit: set.x1_limit, natural: set.rest_dist, initial, cuts }
    }

    fn demand(&self, cut: usize, edge: Edge) -> Position {
        let d = self.cuts[cut];
        let mut shift = d.head.max(d.slug);
        if d.jet > shift {
            shift = d.jet;
        }
        let x = d.head_x - (shift + self.offset);
        // TL359. Retain the subtraction and addition in this order.
        let mut extra = 0.;
        if x > edge.x {
            extra = x - edge.x;
            shift += extra;
        }
        let command = (shift * 10.).ceil() / 10. + self.offset;
        Position {
            head_max_x_mm: d.head_x,
            head_mm: d.head,
            jet_mm: d.jet,
            slug_mm: d.slug,
            earlier_cut: edge.cut,
            earlier_edge_mm: edge.cut.map(|_| edge.x),
            extra_mm: extra,
            shift_mm: shift,
            offset_mm: self.offset,
            required_mm: shift + self.offset,
            limit_mm: self.limit,
            commanded_mm: (command > self.natural + 0.1).then_some(command),
        }
    }

    pub(crate) fn positions(&self) -> Vec<Position> {
        let mut edge = self.initial;
        self.cuts
            .iter()
            .copied()
            .enumerate()
            .map(|(i, d)| {
                let p = self.demand(i, edge);
                if d.slug > 0. {
                    edge.include(i, d);
                }
                p
            })
            .collect()
    }

    pub(super) fn checked(&self) -> Result<Vec<Position>, String> {
        let positions = self.positions();
        let over: Vec<_> = positions
            .iter()
            .enumerate()
            .filter(|(_, p)| p.required_mm > self.limit)
            .map(|(i, _)| (i + 1).to_string())
            .collect();
        if !over.is_empty() {
            return Err(format!(
                "cut {} needs the steady rest further back than its travel ({} mm): change the cut order or hold earlier slugs with micro-joints (TL138)",
                over.join(", "),
                num3(self.limit)
            ));
        }
        Ok(positions)
    }

    /// TU450. Test B after A using exactly the same calculation as the
    /// writer. If several earlier openings matter, one is the lowest.
    pub(crate) fn requires_before(&self, later: usize, earlier: usize) -> bool {
        let mut edge = self.initial;
        let d = self.cuts[earlier];
        if d.slug <= 0. {
            return false;
        }
        edge.include(earlier, d);
        self.demand(later, edge).required_mm > self.limit
    }

    pub(crate) fn check_individual(&self) -> Result<(), String> {
        if !self.limit.is_finite() || self.limit <= 0. {
            return Err("Check the steady-rest travel in the selected LT8 settings.".into());
        }
        for i in 0..self.cuts.len() {
            let q = self.demand(i, self.initial);
            if !q.required_mm.is_finite() || q.required_mm > self.limit {
                return Err(format!(
                    "Cut {} exceeds the {} mm steady-rest travel even before other openings. Check the stock, tool and settings.",
                    i + 1,
                    num3(self.limit)
                ));
            }
        }
        Ok(())
    }
}

/// TU451. Use the same target, rapid selection, tool length and path
/// preparation as the program. The proposed order is posted in full
/// before it is offered to the operator.
pub(crate) fn for_order(cam: &TubeCam, m: &Machine) -> Result<Table, String> {
    let mut target = m.target(cam)?;
    let prepared = crate::lt8::rapid::prepare(cam, m, &mut target)?;
    let (set, _, section, part) = super::prepare(prepared.as_ref(), m, &mut target)?;
    Ok(Table::new(&part, &set, &section))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn table() -> Table {
        Table {
            offset: 10.,
            limit: 200.,
            natural: 30.,
            initial: Edge { x: 1e6, cut: None },
            cuts: vec![
                Demand { head_x: 120., head: 20., jet: 16., slug: 20. },
                Demand { head_x: 70., head: 16., jet: 20.01, slug: 0. },
                Demand { head_x: 200., head: 20.11, jet: 9., slug: 13. },
                Demand { head_x: 300., head: 20., jet: 8., slug: 12. },
            ],
        }
    }
    #[test]
    fn lowest_released_edge_survives_a_higher_release_and_an_inactive_cut() {
        let mut t = table();
        let q = t.checked().unwrap();
        assert_eq!(q[0].commanded_mm, None);
        assert_eq!(q[1].commanded_mm, None);
        assert_eq!(q[2].earlier_cut, Some(1));
        assert_eq!(q[2].commanded_mm, Some(100.));
        assert_eq!(q[3].earlier_cut, Some(1));
        assert_eq!(q[3].earlier_edge_mm, Some(100.));
        assert_eq!(q[3].extra_mm, 170.);
        assert_eq!(q[3].required_mm, 200.);
        assert!(!t.requires_before(3, 0));
        t.limit = 199.99999;
        assert!(t.checked().unwrap_err().contains("cut 4"));
        t.check_individual().unwrap();
        assert!(t.requires_before(3, 0));
        assert!(!t.requires_before(3, 1));
        assert!(!t.requires_before(3, 2));
        t.cuts.swap(0, 3);
        t.checked().unwrap();
    }

    #[test]
    fn compare_before_rounding_and_emit_only_past_the_normal_allowance() {
        let mut t = table();
        for cut in &mut t.cuts {
            cut.slug = 0.;
        }
        t.limit = 30.11;
        assert!(t.check_individual().is_ok());
        let p = t.checked().unwrap();
        assert_eq!(p[1].commanded_mm, None);
        assert_eq!(p[2].required_mm, 30.11);
        assert_eq!(p[2].commanded_mm, Some(30.2));
        t.limit = 30.1099;
        assert!(t.check_individual().is_err());
        assert!(t.checked().is_err());
        t.limit = 125.;
        t.initial.include(1, t.cuts[1]);
        let p = t.positions();
        assert_eq!(p[0].earlier_cut, Some(2));
        assert_eq!(p[0].required_mm, 50.);
        assert!(t.check_individual().is_err());
    }
}
