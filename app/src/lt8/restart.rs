//! TL316–318. Link each interior restart to the last written contact.
//! Recheck the decision against the unrounded path and the printed line.
//! This is a trace of forward restarts, independent of lead and tail cycles.
use super::{Geo, V3, Writer, num, trace, trc_step};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Pick {
    First,
    Second,
    Tie,
    AtAnchor,
    UndefinedAngle,
}

impl Pick {
    pub fn label(self) -> &'static str {
        match self {
            Self::First => "first side closer",
            Self::Second => "second side closer",
            Self::Tie => "equal angles, first side",
            Self::AtAnchor => "on approach point, second side",
            Self::UndefinedAngle => "undefined angle, first side",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Step {
    /// One-based [face, point] beyond the 0.1 mm search distance.
    pub next: Option<[usize; 2]>,
    pub fallback_axis: bool,
    pub pick: Pick,
    /// Signed distance of the incoming anchor along the first candidate.
    pub projection_mm: f64,
    /// Clearance at the proposed step, before the X check.
    pub margin_mm: f64,
    pub reversed: bool,
    pub direction: V3,
}

// TU320. A flag for review at the TU78 position scale. Never feed
// these flags back into direction selection or program comparisons.
const REVIEW_MM: f64 = 0.0001;
impl Step {
    pub fn small_projection(self) -> bool {
        self.projection_mm.abs() <= REVIEW_MM
    }
    pub fn near_limit(self) -> bool {
        self.margin_mm.abs() <= REVIEW_MM
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Decision {
    pub number: usize,
    pub line: usize,
    /// One-based point in the whole cut including face joins.
    pub point: usize,
    pub row: i64,
    /// One-based [face, point]. The row can come from another face.
    pub at: [usize; 2],
    pub row_face: usize,
    pub step: Step,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Totals {
    pub cuts: usize,
    pub contacts: usize,
    pub verified: usize,
    pub cross_face: usize,
    pub small_projection: usize,
    pub tied: usize,
    pub at_anchor: usize,
    pub undefined_angles: usize,
    pub near_limit: usize,
    pub reversed: usize,
    pub no_next: usize,
    pub fallback_axis: usize,
    pub errors: usize,
}

impl Totals {
    pub fn complete(self) -> bool {
        self.cuts > 0 && self.errors == 0 && self.verified == self.contacts
    }
    pub fn summary(self) -> String {
        format!(
            "{} of {} interior restarts traced · {} small projections · {} tied angles · {} close to the left limit · {} reversed by the limit",
            self.verified, self.contacts, self.small_projection, self.tied, self.near_limit, self.reversed
        )
    }
    pub fn add(&mut self, b: Self) {
        self.cuts += b.cuts;
        self.contacts += b.contacts;
        self.verified += b.verified;
        self.cross_face += b.cross_face;
        self.small_projection += b.small_projection;
        self.tied += b.tied;
        self.at_anchor += b.at_anchor;
        self.undefined_angles += b.undefined_angles;
        self.near_limit += b.near_limit;
        self.reversed += b.reversed;
        self.no_next += b.no_next;
        self.fallback_axis += b.fallback_axis;
        self.errors += b.errors;
    }
    fn count(&mut self, d: &Decision) {
        let s = d.step;
        self.contacts += 1;
        self.cross_face += usize::from(d.at[0] != d.row_face);
        self.small_projection += usize::from(s.small_projection());
        self.tied += usize::from(s.pick == Pick::Tie);
        self.at_anchor += usize::from(s.pick == Pick::AtAnchor);
        self.undefined_angles += usize::from(s.pick == Pick::UndefinedAngle);
        self.near_limit += usize::from(s.near_limit());
        self.reversed += usize::from(s.reversed);
        self.no_next += usize::from(s.next.is_none());
        self.fallback_axis += usize::from(s.fallback_axis);
    }
}

#[derive(Default, Serialize)]
pub struct Review {
    pub anchor: &'static str,
    pub anchor_mm: V3,
    pub min_x_mm: f64,
    pub step_mm: f64,
    pub totals: Totals,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub decisions: Vec<Decision>,
}

impl Review {
    fn fail(&mut self, msg: String) {
        self.totals.errors += 1;
        self.error.get_or_insert(msg);
    }
    /// TU324. One-based point numbers, with the nearest restart on each side.
    pub fn around(&self, point: usize) -> (Option<usize>, Option<&Decision>, Option<usize>) {
        let at = self.decisions.partition_point(|d| d.point < point);
        let before = at.checked_sub(1).map(|i| self.decisions[i].point);
        let current = self.decisions.get(at).filter(|d| d.point == point);
        let after = self.decisions.get(at + usize::from(current.is_some())).map(|d| d.point);
        (before, current, after)
    }
    pub fn decision(&self, number: usize, line: usize) -> Option<&Decision> {
        self.decisions.get(number.checked_sub(1)?).filter(|d| d.number == number && d.line == line)
    }
}

pub(super) struct Source {
    pub line: usize,
    pub at: [usize; 2],
    pub row_face: usize,
}

/// TU321. Replay on the source geometry only after writing the cut.
/// Each expected record must occur in order on its recorded line.
pub(super) fn review(w: &Writer<'_>, g: &Geo, cut: &trace::Cut, level: trace::Level, anchor: V3, min_x: f64) -> Review {
    let sources = w.restart_sources.as_deref().unwrap_or_default();
    let mut out = Review {
        anchor: if cut.height_sample_mm.is_some() {
            "height sample"
        } else if cut.number == 1 {
            "initial lift"
        } else {
            "previous cut"
        },
        anchor_mm: anchor,
        min_x_mm: min_x,
        step_mm: w.st().trc_len,
        ..Default::default()
    };
    out.totals.cuts = 1;
    let [first, last] = cut.program_lines;
    let mut count = 0;
    let offsets: Vec<_> = g
        .faces
        .iter()
        .map(|face| {
            let start = count;
            count += face.pts.len();
            start
        })
        .collect();
    let mut previous = 0;
    let mut travel = 0.;
    let mut printed = w.lines[first - 1..last]
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.trim_start().starts_with(";pRst").then_some((first + i, s.as_str())));
    if !matches!(printed.next(), Some((_, ";pRst(0,0)"))) {
        out.fail(format!("Check the opening restart on cut {}.", cut.number));
    }
    for (index, source) in sources.iter().enumerate() {
        let number = index + 1;
        let [fi, pi] = source.at;
        let q = &g.faces[fi].pts[pi];
        let step = trc_step(g, out.step_mm, false, fi, pi, anchor, min_x);
        let d = Decision {
            number,
            line: source.line,
            point: offsets[fi] + pi + 1,
            row: g.faces[source.row_face].row,
            at: [fi + 1, pi + 1],
            row_face: source.row_face + 1,
            step,
        };
        out.totals.count(&d);
        let v = step.direction;
        let done = w.n(g.start().to_end - q.to_end);
        let distance = done.parse::<f64>().unwrap_or(f64::NAN);
        let text = format!(
            ";pRst({number},{done},{},{},{},{},{})",
            w.wks(q),
            num(v[0], 3),
            num(v[1], 3),
            num(v[2], 3),
            g.faces[source.row_face].row
        );
        if printed.next() == Some((source.line, text.as_str()))
            && q.trc[1] == Some(v)
            && d.point > previous
            && distance.is_finite()
            && distance >= travel
            && v.iter().all(|x| x.is_finite())
            && step.projection_mm.is_finite()
            && step.margin_mm.is_finite()
        {
            out.totals.verified += 1;
        } else {
            out.fail(format!(
                "Check cut {}, restart {number} on line {} against its source contact.",
                cut.number, source.line
            ));
        }
        previous = d.point;
        travel = distance;
        if level == trace::Level::Points {
            out.decisions.push(d);
        }
    }
    let end = format!(";pRst(-{},", sources.len() + 1);
    if !printed.next().is_some_and(|(_, line)| {
        line.strip_prefix(&end)
            .and_then(|t| t.strip_suffix(')'))
            .and_then(|t| t.parse::<f64>().ok())
            .is_some_and(|t| t.is_finite() && t >= travel)
    }) || printed.next().is_some()
    {
        out.fail(format!("Check the closing restart on cut {}.", cut.number));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubebench::{demo, fixture, review_paths};
    use crate::engine::tubecam;
    use crate::lt8::{Face, Machine, Pt, Settings, inspect, set_trc};

    fn leg() -> Geo {
        let face = |ys: &[f64]| Face {
            row: 21,
            pts: ys
                .iter()
                .map(|y| Pt { p: [0., *y, 0.], n: [0., 0., 1.], v: [0., 0., 1.], ..Default::default() })
                .collect(),
            ..Default::default()
        };
        Geo { faces: vec![face(&[0., 0., -0.1]), face(&[-0.1, -0.1, -1.])], ..Default::default() }
    }

    #[test]
    fn strictly_larger_spacing_and_both_fallbacks() {
        let mut g = leg();
        let step = trc_step(&g, 1., false, 0, 0, [1., 0., 0.], -1.);
        assert_eq!(step.next, Some([2, 3]));
        assert_eq!(step.pick, Pick::First);
        assert_eq!(step.direction, [1., 0., 0.]);
        let end = trc_step(&g, 1., false, 1, 2, [0., 0., 1.], -1.);
        assert_eq!(end.next, None);
        assert_eq!(end.pick, Pick::Tie);
        assert_eq!(end.direction, [1., 0., 0.]);
        g.faces[0].pts[0].n = [0., 1., 0.];
        let a = trc_step(&g, 1., false, 0, 0, [0.; 3], -1.);
        assert!(a.fallback_axis);
        assert_eq!(a.pick, Pick::AtAnchor);
        assert_eq!(a.direction, [-1., 0., 0.]);
        assert!(!a.reversed && a.near_limit());
        let b = trc_step(&g, 1., true, 1, 2, [1., 0., 0.], -1.);
        assert_eq!(b.next, Some([2, 2]));
        assert_eq!(b.pick, Pick::Second);
    }

    #[test]
    fn tiny_projection_can_change_the_pick_and_a_tiny_margin_can_reverse_it_again() {
        let g = leg();
        let choose = |x: f64, min_x: f64| trc_step(&g, 1., false, 0, 0, [x, 0., 1.], min_x);
        let a = choose(0., -1.);
        assert_eq!(a.pick, Pick::Tie);
        assert_eq!(a.direction, [1., 0., 0.]);
        let b = choose(-1e-9, -1.);
        assert_eq!(b.pick, Pick::Second);
        assert!(b.small_projection() && b.near_limit() && !b.reversed);
        assert_eq!(b.direction, [-1., 0., 0.]);
        let c = choose(-1e-9, -1. + 1e-12);
        assert_eq!(c.pick, b.pick);
        assert!(c.small_projection() && c.near_limit() && c.reversed);
        assert_eq!(c.direction, a.direction);
        let d = choose(-10., -1. + 1e-12);
        assert!(!d.small_projection() && d.reversed);
        assert_eq!(d.direction, a.direction);
    }

    #[test]
    fn traced_hole_preserves_program_and_can_find_each_exact_occurrence() {
        let cam = tubecam::from_xml(&demo::cam_xml()).unwrap();
        let m = Machine::from_ini(demo::MACHINE_INI);
        let full = inspect(&cam, &m, "DEMO", trace::Level::Points).unwrap();
        let cut = &full.trace[0];
        let r = &cut.restarts;
        assert_eq!(r.anchor, "initial lift");
        assert!(r.totals.complete() && r.totals.contacts > 0, "{:?}", r.error);
        assert_eq!(r.totals.contacts, r.decisions.len());
        for d in &r.decisions {
            let (face, _, p) = cut.at(d.point - 1).unwrap();
            assert_eq!(face, d.at[0]);
            assert_eq!(p.position_mm, cut.faces[face - 1].path[d.at[1] - 1].position_mm);
            assert_eq!(r.decision(d.number, d.line), Some(d));
            assert_eq!(r.decision(d.number, d.line + 1), None);
            assert_eq!(r.around(d.point).1, Some(d));
            assert_eq!(r.around(d.point + 1).0, Some(d.point));
            assert_eq!(r.around(d.point - 1).2, Some(d.point));
            assert!(full.main.lines().nth(d.line - 1).unwrap().starts_with(&format!(";pRst({},", d.number)));
        }
        let brief = inspect(&cam, &m, "DEMO", trace::Level::Summary).unwrap();
        let silent = inspect(&cam, &m, "DEMO", trace::Level::Off).unwrap();
        assert_eq!(full.main, brief.main);
        assert_eq!(full.main, silent.main);
        assert!(silent.trace.is_empty() && brief.trace[0].restarts.decisions.is_empty());
        assert_eq!(r.totals, brief.trace[0].restarts.totals);
    }

    #[test]
    fn replay_rejects_wrong_side_lost_mark_wrong_row_and_extra_line() {
        let cam = tubecam::from_xml(&demo::cam_xml()).unwrap();
        let m = Machine::from_ini(demo::MACHINE_INI);
        let settings = Settings::of(&m);
        let mut cut = inspect(&cam, &m, "DEMO", trace::Level::Points).unwrap().trace.remove(0);
        let mut g = leg();
        g.faces[1].row = 42;
        let a = Pt { p: [10., 0., 0.], ..Default::default() };
        set_trc(&mut g, settings.trc_len, &a, &a, -10.);
        let mut w = Writer {
            s: Some(&settings),
            restart_sources: Some(vec![Source { line: 2, at: [0, 0], row_face: 1 }]),
            lines: vec![";pRst(0,0)".into(), ";pRst(1,0,0,0,0,0,0,1,1,0,0,42)".into(), ";pRst(-2,10)".into()],
            ..Default::default()
        };
        cut.program_lines = [1, 3];
        let check = |w: &Writer<'_>| review(w, &g, &cut, trace::Level::Points, a.p, -10.);
        let ok = check(&w);
        assert!(ok.totals.complete(), "{:?}", ok.error);
        assert_eq!(ok.totals.cross_face, 1);
        assert_eq!(ok.decisions[0].row, 42);
        let good = w.lines[1].clone();
        for bad in
            [good.replace(",1,1,", ",1,-1,"), good.replace("42)", "21)"), String::new(), good.replace("(1,", "(2,")]
        {
            w.lines[1] = bad;
            assert!(!check(&w).totals.complete());
        }
        w.lines[1] = good.clone();
        w.lines[2] = good;
        assert!(!check(&w).totals.complete());
    }

    #[test]
    fn summaries_omit_contacts_and_include_the_trim_once() {
        let b = fixture::compact(|_| {});
        let a = review_paths(&b, None, false).unwrap();
        let p = review_paths(&b, None, true).unwrap();
        assert!(a.verification.restarts_complete());
        assert_eq!(a.verification.restart_main, p.verification.restart_main);
        assert_eq!(a.verification.restart_trim, p.verification.restart_trim);
        assert_eq!(a.verification.restart_trim.cuts, 1);
        assert!(a.trace.iter().chain(&a.trim_trace).all(|c| c.restarts.decisions.is_empty()));
        assert!(p.trace.iter().any(|c| !c.restarts.decisions.is_empty()));
        assert_eq!(a.main_program, p.main_program);
        assert_eq!(a.straight_trim, p.straight_trim);
    }
}
