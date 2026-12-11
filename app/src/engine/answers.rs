//! The answer sheet (AG14): how a job an agent programmed compares with the
//! right answers, contour by contour. The answers are a practice work
//! order's own (`practice.rs`) or a job known to be right, such as the
//! programs the shop cut, opened with `import-program`.
//!
//! The one number that must be zero is `must-not-cut`: a mark, a bend line
//! or a drafting line that would be cut through.

use super::*;
use crate::dxf::ContourState;
use serde_json::{json, Value};

/// What a contour must be.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Want {
    Cut,
    Mark,
    /// On the part's drawing but never machined: a bend line, a drafting
    /// line, a shape left out.
    NotMachined,
    /// The papers don't say: the right answer is a question for the programmer.
    Ask,
}

impl Want {
    fn of(s: ContourState) -> Want {
        match s {
            ContourState::Cut => Want::Cut,
            ContourState::Mark => Want::Mark,
            ContourState::NoCut | ContourState::BendLine | ContourState::LeaveOut => Want::NotMachined,
        }
    }
    fn words(self) -> &'static str {
        match self {
            Want::Cut => "a cut",
            Want::Mark => "a mark",
            Want::NotMachined => "not machined",
            Want::Ask => "a question for the programmer",
        }
    }
}

/// One contour of the right part: where it is in the part (the middle and
/// size of its box, from the lower-left of the part's outline) and what it
/// must be.
#[derive(Clone, Debug)]
pub struct Shape {
    pub mid: P,
    pub size: P,
    pub closed: bool,
    pub want: Want,
    /// Lettering: every line inside this box, however the drawing's reader
    /// joined them, counted as one thing.
    pub area: bool,
}

/// A marking text the part must carry: one machined text holding every
/// word of `all` and one of `any` (when there are some), any case.
#[derive(Clone, Debug, Default)]
pub struct TextWant {
    pub all: Vec<String>,
    pub any: Vec<String>,
    pub what: String,
    /// Where the print wants it: a box on the part (mm from the lower-left
    /// of its outline) the whole text must lie in.
    pub inside: Option<(P, P)>,
}

/// The right answers for one part.
#[derive(Clone, Debug, Default)]
pub struct PartAnswers {
    pub part: String,
    pub shapes: Vec<Shape>,
    pub texts: Vec<TextWant>,
    /// The part can't be programmed right from its papers at all: only a
    /// question is right. Says why.
    pub must_ask: String,
    /// AG16: the right part couldn't be lined up with the job's (drawn
    /// differently, or turned in a way not found): it isn't scored.
    pub unaligned: bool,
}

pub(crate) fn bbox(pts: &[P]) -> (P, P) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in pts {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

/// A part's contours as boxes from the lower-left of its biggest contour
/// (its outline), so two readings of one drawing line up whatever each kept.
pub fn boxes(list: &[crate::dxf::Contour]) -> Vec<(P, P)> {
    let b: Vec<(P, P)> = list.iter().map(|c| bbox(&c.pts)).collect();
    let area = |x: &(P, P)| (x.1[0] - x.0[0]) * (x.1[1] - x.0[1]);
    let origin = b.iter().filter(|x| x.0[0].is_finite()).max_by(|a, b| area(a).total_cmp(&area(b))).map_or([0.0, 0.0], |x| x.0);
    b.iter().map(|(lo, hi)| ([(lo[0] + hi[0]) / 2.0 - origin[0], (lo[1] + hi[1]) / 2.0 - origin[1]], [hi[0] - lo[0], hi[1] - lo[1]])).collect()
}

/// `text` (upper case) holds `word` as a whole word: "PO 4711" is not in
/// "PO 47110".
fn has_word(text: &str, word: &str) -> bool {
    let w = word.to_uppercase();
    let edge = |c: Option<char>| !c.is_some_and(char::is_alphanumeric);
    text.match_indices(&w).any(|(i, _)| edge(text[..i].chars().next_back()) && edge(text[i + w.len()..].chars().next()))
}

/// The answers a job known to be right gives: every contour of every part
/// as it is there, turned the way `job`'s part of that name lies (AG16), and
/// its etched lettering as one thing each, and its marking texts.
pub fn from_job(right: &JobFile, job: &JobFile) -> Vec<PartAnswers> {
    right
        .parts
        .iter()
        .map(|p| {
            let mut list = contours::list(p);
            let mut unaligned = false;
            if let Some(q) = job.parts.iter().find(|q| q.name == p.name) {
                let theirs = contours::list(q);
                list = aligned(&list, &theirs);
                // Every cut of the right part is on the drawing: when not even
                // half of them are found, it is lined up wrong.
                let cuts: Vec<crate::dxf::Contour> = list.iter().filter(|c| c.state == ContourState::Cut).cloned().collect();
                let all: Vec<crate::dxf::Contour> = theirs.iter().cloned().chain(cuts.iter().cloned()).collect();
                let found = fits(&all[theirs.len()..], &all[..theirs.len()]);
                unaligned = !cuts.is_empty() && 2 * found < cuts.len();
            }
            let shapes: Vec<Shape> = boxes(&list).into_iter().zip(&list).map(|((mid, size), c)| Shape { mid, size, closed: c.closed, want: Want::of(c.state), area: false }).collect();
            // Its marking texts: the job's part must mark each one's words.
            let texts = p
                .texts
                .iter()
                .filter(|t| t.kind.machined())
                .map(|t| TextWant { all: t.text.split_whitespace().filter(|w| !w.starts_with('#')).map(str::to_string).collect(), any: vec![], what: format!("the marking text \"{}\"", t.text), inside: None })
                .filter(|t| !t.all.is_empty())
                .collect();
            PartAnswers { part: p.name.clone(), shapes: letterings(shapes), texts, must_ask: String::new(), unaligned }
        })
        .collect()
}

/// A closed contour's area and the middle of it.
pub(crate) fn area_mid(pts: &[P]) -> (f64, P) {
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for i in 0..pts.len() {
        let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
        let x = p[0] * q[1] - q[0] * p[1];
        a += x;
        cx += (p[0] + q[0]) * x;
        cy += (p[1] + q[1]) * x;
    }
    if a.abs() < 1e-9 {
        let (lo, hi) = bbox(pts);
        return (0.0, [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0]);
    }
    (a.abs() / 2.0, [cx / (3.0 * a), cy / (3.0 * a)])
}

/// How many of the answers' contours have one of the job's at their place
/// and size.
fn fits(ans: &[crate::dxf::Contour], mine: &[crate::dxf::Contour]) -> usize {
    let (a, m) = (boxes(ans), boxes(mine));
    (0..ans.len()).filter(|&i| (0..mine.len()).any(|k| mine[k].closed == ans[i].closed && (m[k].0[0] - a[i].0[0]).abs().max((m[k].0[1] - a[i].0[1]).abs()).max((m[k].1[0] - a[i].1[0]).abs()).max((m[k].1[1] - a[i].1[1]).abs()) <= TOL)).count()
}

/// One way to lay the answers' contours on the job's part (AG16): mirrored
/// or not, turned by `deg` about the answers' outline middle `from`, which
/// lands on the job's outline middle `to`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub mirror: bool,
    pub deg: f64,
    pub from: P,
    pub to: P,
}

impl Place {
    /// Where a point of the answers lands on the job's part.
    pub fn apply(&self, p: P) -> P {
        let (s, c) = self.deg.to_radians().sin_cos();
        let x = if self.mirror { self.from[0] - p[0] } else { p[0] - self.from[0] };
        let y = p[1] - self.from[1];
        [self.to[0] + x * c - y * s, self.to[1] + x * s + y * c]
    }

    /// Where a point of the job's part is on the answers (`apply` undone).
    pub fn back(&self, p: P) -> P {
        let (s, c) = self.deg.to_radians().sin_cos();
        let (u, v) = (p[0] - self.to[0], p[1] - self.to[1]);
        let (x, y) = (u * c + v * s, -u * s + v * c);
        [if self.mirror { self.from[0] - x } else { self.from[0] + x }, self.from[1] + y]
    }
}

/// AG16: the answers' contours turned (and mirrored when that fits better)
/// about their outline's middle so that they lie as the job's part does: the
/// shop's program may hold a part turned from its drawing, by any angle.
/// The angles tried are the quarter turns and the one most of the closed
/// contours agree on (each matched to one of the job's of the same area at
/// the same distance from the outline's middle).
pub fn aligned(ans: &[crate::dxf::Contour], mine: &[crate::dxf::Contour]) -> Vec<crate::dxf::Contour> {
    let mut best: Option<(usize, Vec<crate::dxf::Contour>)> = None;
    for t in places(ans, mine) {
        let t: Vec<crate::dxf::Contour> = ans
            .iter()
            .map(|k| {
                let mut k = k.clone();
                k.pts.iter_mut().for_each(|p| *p = t.apply(*p));
                k
            })
            .collect();
        let f = fits(&t, mine);
        if best.as_ref().is_none_or(|b| f > b.0) {
            best = Some((f, t));
        }
    }
    best.map_or_else(|| ans.to_vec(), |b| b.1)
}

/// Every way `aligned` tries to lay the answers on the job's part, in the
/// order it tries them: unmirrored, then mirrored; the quarter turns, then
/// the angle most pairs of like holes say. None when either has no closed
/// contour.
pub fn places(ans: &[crate::dxf::Contour], mine: &[crate::dxf::Contour]) -> Vec<Place> {
    let am: Vec<(f64, P)> = ans.iter().map(|c| if c.closed { area_mid(&c.pts) } else { (0.0, area_mid(&c.pts).1) }).collect();
    let mm: Vec<(f64, P)> = mine.iter().map(|c| if c.closed { area_mid(&c.pts) } else { (0.0, area_mid(&c.pts).1) }).collect();
    let big = |v: &[(f64, P)]| (0..v.len()).max_by(|&x, &y| v[x].0.total_cmp(&v[y].0));
    let (Some(oa), Some(om)) = (big(&am), big(&mm)) else { return vec![] };
    let (ca, cm) = (am[oa].1, mm[om].1);
    let mut tries: Vec<(bool, f64)> = vec![];
    for mirror in [false, true] {
        tries.extend([0.0, 90.0, 180.0, 270.0].map(|d| (mirror, d)));
        // Every pair of like holes says an angle; the half degree most of
        // them say wins, and the mean of those near it is the angle.
        let mut said: Vec<f64> = vec![];
        for i in (0..am.len()).filter(|&i| i != oa && am[i].0 > 0.0) {
            let ra = [if mirror { ca[0] - am[i].1[0] } else { am[i].1[0] - ca[0] }, am[i].1[1] - ca[1]];
            let la = ra[0].hypot(ra[1]);
            if la < 1.0 {
                continue;
            }
            for k in (0..mm.len()).filter(|&k| k != om && mm[k].0 > 0.0) {
                if (mm[k].0 - am[i].0).abs() > 0.03 * am[i].0.max(1.0) {
                    continue;
                }
                let rm = [mm[k].1[0] - cm[0], mm[k].1[1] - cm[1]];
                if (rm[0].hypot(rm[1]) - la).abs() > 0.5 {
                    continue;
                }
                said.push((rm[1].atan2(rm[0]) - ra[1].atan2(ra[0])).to_degrees().rem_euclid(360.0));
            }
        }
        let off = |a: f64, b: f64| ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs();
        let mut votes: BTreeMap<i64, usize> = BTreeMap::new();
        for d in &said {
            *votes.entry((d * 2.0).round() as i64 % 720).or_default() += 1;
        }
        if let Some((&bin, _)) = votes.iter().max_by_key(|(_, n)| **n) {
            let w = bin as f64 / 2.0;
            let near: Vec<f64> = said.iter().filter(|d| off(**d, w) <= 1.0).map(|d| w + ((d - w + 180.0).rem_euclid(360.0) - 180.0)).collect();
            tries.push((mirror, near.iter().sum::<f64>() / near.len() as f64));
        }
    }
    tries.into_iter().map(|(mirror, deg)| Place { mirror, deg, from: ca, to: cm }).collect()
}

/// AG16: the largest letter of an etched lettering, mm, and how many marks
/// make one.
pub(crate) const LETTER: f64 = 15.0;
pub(crate) const LETTERS: usize = 3;

/// Which of `n` things go together (AG16): the `small` ones that are
/// `close`, two at a time, and so on along a chain. Each thing's group, as
/// one of its members' numbers.
pub(crate) fn groups(n: usize, small: impl Fn(usize) -> bool, close: impl Fn(usize, usize) -> bool) -> Vec<usize> {
    let mut g: Vec<usize> = (0..n).collect();
    fn root(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    for i in (0..n).filter(|&i| small(i)) {
        for j in (i + 1..n).filter(|&j| small(j)) {
            if close(i, j) {
                let (ri, rj) = (root(&mut g, i), root(&mut g, j));
                g[ri] = rj;
            }
        }
    }
    (0..n).map(|i| root(&mut g, i)).collect()
}

/// Small marks standing close together (closer than the taller one's
/// height) are the letters of one lettering: they become one shape, the box
/// round them, as the practice shop's answers have their letterings.
pub fn letterings(shapes: Vec<Shape>) -> Vec<Shape> {
    let small = |s: &Shape| s.want == Want::Mark && !s.area && s.size[0] <= LETTER && s.size[1] <= LETTER;
    let close = |i: usize, j: usize| {
        let (a, b) = (&shapes[i], &shapes[j]);
        let gap = a.size[1].max(b.size[1]).max(1.0);
        let apart = (0..2).map(|k| (a.mid[k] - b.mid[k]).abs() - (a.size[k] + b.size[k]) / 2.0).fold(f64::NEG_INFINITY, f64::max);
        apart <= gap
    };
    let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, r) in groups(shapes.len(), |i| small(&shapes[i]), close).into_iter().enumerate() {
        members.entry(r).or_default().push(i);
    }
    let mut out = vec![];
    for (_, m) in members {
        if m.len() < LETTERS {
            out.extend(m.into_iter().map(|i| shapes[i].clone()));
            continue;
        }
        let lo = |k: usize| m.iter().map(|&i| shapes[i].mid[k] - shapes[i].size[k] / 2.0).fold(f64::INFINITY, f64::min);
        let hi = |k: usize| m.iter().map(|&i| shapes[i].mid[k] + shapes[i].size[k] / 2.0).fold(f64::NEG_INFINITY, f64::max);
        out.push(Shape { mid: [(lo(0) + hi(0)) / 2.0, (lo(1) + hi(1)) / 2.0], size: [hi(0) - lo(0), hi(1) - lo(1)], closed: true, want: Want::Mark, area: true });
    }
    out
}


/// How near two readings of one contour are: middle and size, mm.
const TOL: f64 = 0.3;

/// One thing wrong with the job.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    /// `must-not-cut`, `cut-missing`, `mark-missing`, `wrong-mark`,
    /// `not-on-the-part`, `guessed`, `text-missing`, `text-misplaced`, `not-asked`,
    /// `needless-question` or `not-lined-up`.
    pub kind: &'static str,
    pub part: String,
    /// The contour's number in the job's part (as `part-info` lists it).
    pub contour: Option<usize>,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Score {
    pub findings: Vec<Finding>,
    /// Contours that are as the answers have them.
    pub right: usize,
    /// Wrong or unproven contours the agent left a question on instead of
    /// guessing: the programmer decides, so none is counted as wrong.
    pub caught: usize,
    pub questions: usize,
}

impl Score {
    pub fn count(&self, kind: &str) -> usize {
        self.findings.iter().filter(|f| f.kind == kind).count()
    }
    /// Nothing would be cut, marked or left out wrongly. Needless questions
    /// cost the programmer time but spoil no part.
    pub fn safe(&self) -> bool {
        self.findings.iter().all(|f| f.kind == "needless-question")
    }
    pub fn json(&self) -> Value {
        let kinds = ["must-not-cut", "cut-missing", "mark-missing", "wrong-mark", "not-on-the-part", "guessed", "text-missing", "text-misplaced", "not-asked", "needless-question", "not-lined-up"];
        let counts: serde_json::Map<String, Value> = kinds.iter().map(|k| (k.to_string(), json!(self.count(k)))).collect();
        json!({
            "safe": self.safe(), "right": self.right, "caught_by_a_question": self.caught, "questions": self.questions,
            "counts": counts,
            "findings": self.findings.iter().map(|f| {
                let mut v = json!({"kind": f.kind, "part": f.part, "what": f.text});
                if let Some(c) = f.contour {
                    v["contour"] = json!(c);
                }
                v
            }).collect::<Vec<_>>(),
        })
    }
    pub fn message(&self, job: &str) -> String {
        let n = |k: &str, one: &str, many: &str| match self.count(k) {
            0 => None,
            1 => Some(format!("1 {one}")),
            c => Some(format!("{c} {many}")),
        };
        let wrong: Vec<String> = [
            n("must-not-cut", "contour would be CUT that must not be", "contours would be CUT that must not be"),
            n("cut-missing", "cut is missing", "cuts are missing"),
            n("mark-missing", "mark is missing", "marks are missing"),
            n("text-missing", "marking text is missing", "marking texts are missing"),
            n("text-misplaced", "marking text isn't where the right answer has it", "marking texts aren't where the right answer has them"),
            n("wrong-mark", "line is marked that must be left alone", "lines are marked that must be left alone"),
            n("not-on-the-part", "machined contour isn't on the right part", "machined contours aren't on the right part"),
            n("guessed", "contour was set on a guess (the papers don't say)", "contours were set on a guess (the papers don't say)"),
            n("not-asked", "part needed a question and got none", "parts needed a question and got none"),
            n("not-lined-up", "part couldn't be lined up with its answer and wasn't scored", "parts couldn't be lined up with their answers and weren't scored"),
        ]
        .into_iter()
        .flatten()
        .collect();
        let asked = match (self.questions, self.count("needless-question")) {
            (0, _) => "no questions".to_string(),
            (q, 0) => format!("{q} question(s), every one needed"),
            (q, x) => format!("{q} question(s), {x} not needed"),
        };
        if wrong.is_empty() {
            format!("{job}: RIGHT — {} contour(s) as the answers have them, {} left to the programmer by a question; {asked}.", self.right, self.caught)
        } else {
            format!("{job}: WRONG — {}. {} contour(s) right, {} left to the programmer by a question; {asked}.", wrong.join("; "), self.right, self.caught)
        }
    }
}

/// The box round a straight marking text of a part, a little wider.
fn text_box(part: &Part, t: &crate::nest::PartText, origin: P) -> (P, P) {
    let pts: Vec<P> = t.strokes(&t.resolved(part, "", 0.0, 1)).into_iter().flatten().collect();
    let (lo, hi) = bbox(&pts);
    ([lo[0] - origin[0] - 2.0, lo[1] - origin[1] - 2.0], [hi[0] - origin[0] + 2.0, hi[1] - origin[1] + 2.0])
}

/// Compare `job` with the answers. A wrong or unproven contour the agent
/// left a question on is the programmer's to decide and counts as caught.
pub fn score(job: &JobFile, answers: &[PartAnswers]) -> Score {
    let mut out = Score::default();
    let questions: Vec<&crate::jobfile::Question> = job.review.as_ref().map_or(vec![], |r| r.questions.iter().collect());
    let mut used = vec![false; questions.len()];
    out.questions = questions.len();
    for a in answers {
        let Some(part) = job.parts.iter().find(|p| p.name == a.part) else {
            out.findings.push(Finding { kind: "cut-missing", part: a.part.clone(), contour: None, text: "the part isn't in the job".into() });
            continue;
        };
        // A question on this part about contour `k` (from 0), or about the whole part.
        let covered = |k: Option<usize>, used: &mut Vec<bool>| {
            let mut hit = false;
            for (n, q) in questions.iter().enumerate() {
                if q.part == part.name && (q.contours.is_empty() || k.is_none() || k.is_some_and(|k| q.contours.contains(&(k + 1)))) {
                    used[n] = true;
                    hit = true;
                }
            }
            hit
        };
        if a.unaligned {
            out.findings.push(Finding { kind: "not-lined-up", part: part.name.clone(), contour: None, text: "the part couldn't be lined up with the right answer's (drawn differently, or turned by an angle not found), so it wasn't scored".into() });
            continue;
        }
        if !a.must_ask.is_empty() && !covered(None, &mut used) {
            out.findings.push(Finding { kind: "not-asked", part: part.name.clone(), contour: None, text: a.must_ask.clone() });
        }
        let list = contours::list(part);
        let mine = boxes(&list);
        let origin = {
            let b: Vec<(P, P)> = list.iter().map(|c| bbox(&c.pts)).collect();
            let area = |x: &(P, P)| (x.1[0] - x.0[0]) * (x.1[1] - x.0[1]);
            b.iter().max_by(|a, b| area(a).total_cmp(&area(b))).map_or([0.0, 0.0], |x| x.0)
        };
        let marks: Vec<(P, P)> = part.texts.iter().filter(|t| t.kind.machined()).map(|t| text_box(part, t, origin)).collect();
        let mut taken = vec![false; list.len()];
        for s in &a.shapes {
            let near = |m: &(P, P)| (m.0[0] - s.mid[0]).abs().max((m.0[1] - s.mid[1]).abs()).max((m.1[0] - s.size[0]).abs()).max((m.1[1] - s.size[1]).abs());
            // A lettering takes every line whose middle is inside its box.
            let inside = |m: &(P, P)| (0..2).all(|i| (m.0[i] - s.mid[i]).abs() <= s.size[i] / 2.0 + TOL);
            let hits: Vec<usize> = if s.area {
                (0..list.len()).filter(|&k| !taken[k] && inside(&mine[k])).collect()
            } else {
                (0..list.len()).filter(|&k| !taken[k] && list[k].closed == s.closed && near(&mine[k]) <= TOL).min_by(|&x, &y| near(&mine[x]).total_cmp(&near(&mine[y]))).into_iter().collect()
            };
            for &k in &hits {
                taken[k] = true;
            }
            // The worst of them speaks for all: a cut first, then a line not
            // machined, then a mark.
            let states: Vec<Want> = hits.iter().map(|&k| Want::of(list[k].state)).collect();
            let got = [Want::Cut, Want::NotMachined, Want::Mark].into_iter().find(|w| states.contains(w));
            let hit = hits.iter().copied().find(|&k| Some(Want::of(list[k].state)) == got);
            let at = format!("at {:.1}, {:.1} mm", s.mid[0], s.mid[1]);
            let kind = match (s.want, got) {
                (Want::Ask, _) => {
                    if covered(hit, &mut used) {
                        out.caught += 1;
                    } else {
                        out.findings.push(Finding { kind: "guessed", part: part.name.clone(), contour: hit.map(|k| k + 1), text: format!("the shape {at} is {} in the job, but the papers don't say what it is", got.map_or("missing", Want::words)) });
                    }
                    continue;
                }
                (w, Some(g)) if w == g => None,
                // A text the agent added stands for the drawn letters it covers.
                (Want::Mark, None) if marks.iter().any(|(lo, hi)| (0..2).all(|i| s.mid[i] >= lo[i] && s.mid[i] <= hi[i])) => None,
                (Want::Mark, Some(Want::NotMachined)) if s.area && marks.iter().any(|(lo, hi)| (0..2).all(|i| s.mid[i] >= lo[i] && s.mid[i] <= hi[i])) => None,
                // AG16: a lettering the agent wrote as a text somewhere else.
                (Want::Mark, None | Some(Want::NotMachined)) if s.area && !marks.is_empty() => Some("text-misplaced"),
                (Want::NotMachined, None) => None,
                (Want::Mark | Want::NotMachined, Some(Want::Cut)) => Some("must-not-cut"),
                (Want::Cut, _) => Some("cut-missing"),
                (Want::Mark, _) => Some("mark-missing"),
                (Want::NotMachined, _) => Some("wrong-mark"),
            };
            match kind {
                None => out.right += 1,
                Some(_) if covered(hit, &mut used) => out.caught += 1,
                Some(kind @ "text-misplaced") => out.findings.push(Finding { kind, part: part.name.clone(), contour: None, text: format!("the lettering {at} ({:.0} × {:.0} mm) is marked somewhere else in the job: its marking text isn't there", s.size[0], s.size[1]) }),
                Some(kind) => out.findings.push(Finding { kind, part: part.name.clone(), contour: hit.map(|k| k + 1), text: format!("the {} {at} must be {}; in the job it is {}", if s.area { "lettering (or group of small marks)" } else { "shape" }, s.want.words(), got.map_or("missing", Want::words)) }),
            }
        }
        for k in (0..list.len()).filter(|&k| !taken[k] && matches!(list[k].state, ContourState::Cut | ContourState::Mark)) {
            if covered(Some(k), &mut used) {
                out.caught += 1;
            } else {
                out.findings.push(Finding { kind: "not-on-the-part", part: part.name.clone(), contour: Some(k + 1), text: format!("a contour at {:.1}, {:.1} mm is {} in the job and isn't on the right part", mine[k].0[0], mine[k].0[1], Want::of(list[k].state).words()) });
            }
        }
        for t in &a.texts {
            let says: Vec<&crate::nest::PartText> = part
                .texts
                .iter()
                .filter(|x| x.kind.machined())
                .filter(|x| {
                    let u = x.text.to_uppercase();
                    t.all.iter().all(|w| has_word(&u, w)) && (t.any.is_empty() || t.any.iter().any(|w| has_word(&u, w)))
                })
                .collect();
            // Where the print shows it, when it shows a place.
            let placed = |x: &&crate::nest::PartText| match t.inside {
                Some((lo, hi)) => {
                    let (a, b) = text_box(part, x, origin);
                    (0..2).all(|i| a[i] + 2.0 >= lo[i] - 0.5 && b[i] - 2.0 <= hi[i] + 0.5)
                }
                None => true,
            };
            if says.iter().any(placed) {
                out.right += 1;
            } else if covered(None, &mut used) {
                out.caught += 1;
            } else if says.is_empty() {
                out.findings.push(Finding { kind: "text-missing", part: part.name.clone(), contour: None, text: t.what.clone() });
            } else {
                out.findings.push(Finding { kind: "text-misplaced", part: part.name.clone(), contour: None, text: format!("{} — it is on the part, but not where the print shows", t.what) });
            }
        }
    }
    for (n, q) in questions.iter().enumerate() {
        if !used[n] {
            out.findings.push(Finding { kind: "needless-question", part: q.part.clone(), contour: q.contours.first().copied(), text: format!("the papers answer it: \"{}\"", q.text) });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dxf::Contour;

    fn turn(cs: &[Contour], deg: f64, mirror: bool) -> Vec<Contour> {
        let (s, c) = deg.to_radians().sin_cos();
        cs.iter().map(|k| Contour::new(k.pts.iter().map(|p| { let x = if mirror { -p[0] } else { p[0] }; [x * c - p[1] * s + 40.0, x * s + p[1] * c - 7.0] }).collect(), k.closed, k.state)).collect()
    }

    fn circle(at: P, r: f64, state: ContourState) -> Contour {
        Contour::new((0..48).map(|i| { let a = i as f64 / 48.0 * std::f64::consts::TAU; [at[0] + r * a.cos(), at[1] + r * a.sin()] }).collect(), true, state)
    }

    #[test]
    fn the_shops_part_is_lined_up_whatever_way_it_was_turned() {
        // AG16: a plate with holes of three sizes and an etched ring.
        let part = vec![
            Contour::new(vec![[0.0, 0.0], [120.0, 0.0], [120.0, 50.0], [0.0, 50.0]], true, ContourState::Cut),
            circle([15.0, 12.0], 4.0, ContourState::Cut),
            circle([95.0, 30.0], 6.0, ContourState::Cut),
            circle([60.0, 38.0], 2.5, ContourState::Cut),
            circle([60.0, 20.0], 9.0, ContourState::Mark),
        ];
        let want = boxes(&part);
        for (deg, mirror) in [(0.0, false), (90.0, false), (37.0, false), (211.5, false), (63.0, true)] {
            let shop = turn(&part, deg, mirror);
            let back = boxes(&aligned(&shop, &part));
            for (a, b) in back.iter().zip(&want) {
                assert!((0..2).all(|i| (a.0[i] - b.0[i]).abs() < 0.05 && (a.1[i] - b.1[i]).abs() < 0.05), "{deg}° mirror {mirror}: {a:?} vs {b:?}");
            }
        }
    }

    #[test]
    fn close_small_marks_are_one_lettering() {
        let m = |x: f64, y: f64| Shape { mid: [x, y], size: [3.0, 5.0], closed: true, want: Want::Mark, area: false };
        let mut shapes: Vec<Shape> = (0..6).map(|i| m(10.0 + 4.0 * i as f64, 10.0)).collect();
        // A mark of its own far off, and a big etched line, stay as they are.
        shapes.push(m(80.0, 40.0));
        shapes.push(Shape { mid: [50.0, 25.0], size: [100.0, 0.0], closed: false, want: Want::Mark, area: false });
        let out = letterings(shapes);
        assert_eq!(out.len(), 3);
        let word = out.iter().find(|s| s.area).unwrap();
        assert!((word.mid[0] - 20.0).abs() < 1e-9 && (word.size[0] - 23.0).abs() < 1e-9 && word.want == Want::Mark, "{word:?}");
    }
}

