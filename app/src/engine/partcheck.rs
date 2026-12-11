//! The part check (AG17): a part as the job has it — each contour cut,
//! marked or never machined — laid over the customer's own drawing of it,
//! read as drawn (DX5–DX7), to prove that every line the drawing says to
//! cut is cut, every line it says to etch is etched, and nothing else is
//! machined. The drawing's lines get their roles (cut, etch, ignore) from
//! `roles`, by layer, colour number or true colour; nothing is guessed. The
//! answer is failed (with what is wrong and where), unproven (with why and
//! what to give) or clean.

use super::answers::{self, Place};
use crate::dxf::{Colour, Contour, ContourState, Drawing};
use crate::nest::{Part, P};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

/// A line is sampled this often along its length (mm).
const STEP: f64 = 0.25;
/// Two lines run along each other when this near parallel (the cosine of 30°).
const ALONG: f64 = 0.866;
/// A finding stands when it is longer than this (mm) or than `SHARE` of its
/// line: the mark check's rule (AG15).
const MM: f64 = 2.0;
const SHARE: f64 = 0.1;
/// The alignment must cover this share of the drawing's cut and etch lines
/// and of the part's contours, and this share of both outlines.
const COVER: f64 = 0.5;
const COVER_OUTLINE: f64 = 0.9;
/// Two ways of laying the drawing on the part are equally good when their
/// uncovered lengths differ by less than this (mm) plus `TIE_SHARE` of all.
const TIE_MM: f64 = 1.0;
const TIE_SHARE: f64 = 0.005;
/// An open line's ends this far apart or more give an angle to try.
const CHORD_MM: f64 = 5.0;
/// Noise rules: an etch this short with an end this near a cut (× the
/// tolerance) is a tick at an edge; an etch within this of the other
/// side's etch is the same line redrawn.
const TICK_MM: f64 = 3.0;
const TICK_NEAR: f64 = 2.0;
const REDRAWN_MM: f64 = 1.0;
const CELL: f64 = 5.0;

/// What a line of the drawing must be.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Cut,
    Etch,
    Ignore,
}

impl Role {
    fn word(self) -> &'static str {
        match self {
            Role::Cut => "cut",
            Role::Etch => "etch",
            Role::Ignore => "ignore",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
enum Key {
    Layer(String),
    Aci(u8),
    Rgb(u32),
}

/// The roles given for the drawing's lines (`roles=`): `aci:7=etch`,
/// `rgb:FF8000=cut`, `layer:BEND=ignore` (or a bare layer name).
#[derive(Clone, Default, Debug)]
pub struct Roles {
    rules: Vec<(Key, Role)>,
}

/// How a line's role came out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Got {
    Role(Role),
    Unmapped,
    Conflict,
}

impl Got {
    fn word(self) -> &'static str {
        match self {
            Got::Role(r) => r.word(),
            Got::Unmapped => "none given",
            Got::Conflict => "rules disagree",
        }
    }
}

impl Roles {
    pub fn parse(s: &str) -> Result<Roles, String> {
        let mut rules = vec![];
        for item in s.split([',', ';']).map(str::trim).filter(|x| !x.is_empty()) {
            let Some((k, v)) = item.rsplit_once('=') else {
                return Err(format!("roles: '{item}' has no '=': write key=role, e.g. aci:7=etch"));
            };
            let role = match v.trim().to_ascii_lowercase().as_str() {
                "cut" => Role::Cut,
                "etch" | "mark" => Role::Etch,
                "ignore" | "leave-out" => Role::Ignore,
                other => return Err(format!("roles: '{other}' isn't a role: cut, etch or ignore")),
            };
            let k = k.trim();
            let low = k.to_ascii_lowercase();
            let num = ["aci:", "colour:", "color:"].iter().find_map(|p| low.strip_prefix(p));
            let key = if let Some(n) = num {
                Key::Aci(n.trim().parse::<u8>().ok().filter(|a| *a >= 1).ok_or_else(|| format!("roles: '{k}': a colour number is 1 to 255"))?)
            } else if let Some(h) = low.strip_prefix("rgb:").or(low.strip_prefix('#')) {
                Key::Rgb(u32::from_str_radix(h.trim(), 16).ok().filter(|c| *c <= 0xFF_FFFF).ok_or_else(|| format!("roles: '{k}': a true colour is six hex digits, e.g. rgb:FF8000"))?)
            } else {
                let name = if low.starts_with("layer:") { &k[6..] } else { k };
                Key::Layer(name.trim().to_uppercase())
            };
            rules.push((key, role));
        }
        Ok(Roles { rules })
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// A line's role from its layer row and colour. A row the drawing hides
    /// or draws dashed (DX3) takes only a rule naming that row; a line in a
    /// true colour, only a true-colour rule (or its layer's).
    fn of(&self, layer: &str, colour: Colour, hidden: bool) -> Got {
        let up = layer.to_uppercase();
        let mut found: Vec<Role> = vec![];
        for (k, r) in &self.rules {
            let hit = match k {
                Key::Layer(n) => *n == up,
                Key::Aci(a) => !hidden && colour.rgb.is_none() && colour.aci == Some(*a),
                Key::Rgb(c) => !hidden && colour.rgb == Some(*c),
            };
            if hit && !found.contains(r) {
                found.push(*r);
            }
        }
        match found[..] {
            [] => Got::Unmapped,
            [r] => Got::Role(r),
            _ => Got::Conflict,
        }
    }
}

/// What a line is, on either side: the drawing's roles (and lines with no
/// role, `Unknown`), the part's states (`Never`: no cut, bend line, left out).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
enum Class {
    Cut,
    Etch,
    Ignore,
    Unknown,
    Never,
}

/// A line of either side, as joined: its points (a closed one without its
/// first point again), what it is, and what it is made of (the drawing's
/// object ids, or the part's contour number).
#[derive(Clone, Debug)]
struct Run {
    pts: Vec<P>,
    closed: bool,
    class: Class,
    ids: Vec<String>,
    contour: Option<usize>,
}

impl Run {
    fn path(&self) -> Vec<P> {
        let mut p = self.pts.clone();
        if self.closed && !p.is_empty() {
            p.push(p[0]);
        }
        p
    }
    fn len(&self) -> f64 {
        self.path().windows(2).map(|w| dist(w[0], w[1])).sum()
    }
}

fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Pieces joined end to end (ends within `eps`) into runs. At a point where
/// ends meet, two ends of one kind join; where three or more of one kind
/// meet (a junction) none of them join, so a short branch is a run of its
/// own and is judged on its own length. An open piece no longer than `eps`
/// is a point, not a line: it joins nothing and isn't judged (the lines
/// either side of it are).
fn join(pieces: Vec<(Vec<P>, bool, Class, String)>, eps: f64) -> Vec<Run> {
    let mut out = vec![];
    let mut open: Vec<(Vec<P>, Class, String)> = vec![];
    for (pts, closed, class, id) in pieces {
        if pts.len() < 2 || (!closed && pts.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>() <= eps) {
            continue;
        }
        if closed {
            out.push(Run { pts, closed: true, class, ids: vec![id], contour: None });
        } else {
            open.push((pts, class, id));
        }
    }
    // Each open end's point, filed by place.
    let mut nodes: Vec<P> = vec![];
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let cell = |p: P| ((p[0] / eps).floor() as i64, (p[1] / eps).floor() as i64);
    let mut node_of = |p: P| -> usize {
        let (cx, cy) = cell(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(v) = grid.get(&(cx + dx, cy + dy)) {
                    if let Some(&n) = v.iter().find(|&&n| dist(nodes[n], p) <= eps) {
                        return n;
                    }
                }
            }
        }
        nodes.push(p);
        grid.entry((cx, cy)).or_default().push(nodes.len() - 1);
        nodes.len() - 1
    };
    let mut at: HashMap<(usize, Class), Vec<(usize, usize)>> = HashMap::new();
    for (i, (pts, class, _)) in open.iter().enumerate() {
        for (side, p) in [(0, pts[0]), (1, pts[pts.len() - 1])] {
            at.entry((node_of(p), *class)).or_default().push((i, side));
        }
    }
    let n = open.len();
    let mut partner: Vec<[Option<(usize, usize)>; 2]> = vec![[None, None]; n];
    for ends in at.values() {
        if let [a, b] = ends[..] {
            partner[a.0][a.1] = Some(b);
            partner[b.0][b.1] = Some(a);
        }
    }
    let mut used = vec![false; n];
    for s in 0..n {
        if used[s] {
            continue;
        }
        // Back to the chain's first piece (or round to `s` on a loop).
        let (mut i, mut side, mut cyclic, mut steps) = (s, 0, false, 0);
        while let Some((j, sj)) = partner[i][side] {
            if j == s || steps > n {
                cyclic = true;
                break;
            }
            (i, side, steps) = (j, 1 - sj, steps + 1);
        }
        let (mut i, mut from) = if cyclic { (s, 0) } else { (i, side) };
        let mut run = Run { pts: vec![], closed: cyclic, class: open[s].1, ids: vec![], contour: None };
        loop {
            used[i] = true;
            let mut p = open[i].0.clone();
            if from == 1 {
                p.reverse();
            }
            if run.pts.last().is_some_and(|l| dist(*l, p[0]) <= eps) {
                p.remove(0);
            }
            run.pts.extend(p);
            run.ids.push(open[i].2.clone());
            match partner[i][1 - from] {
                Some((j, sj)) if !used[j] => (i, from) = (j, sj),
                _ => break,
            }
        }
        if run.closed && run.pts.len() > 2 && dist(run.pts[0], run.pts[run.pts.len() - 1]) <= eps {
            run.pts.pop();
        }
        if run.pts.len() >= 2 {
            out.push(run);
        }
    }
    out
}

/// Segments of a side's runs filed by place, to ask "which line runs along
/// here?".
struct Index {
    segs: Vec<(P, P, usize)>,
    cells: HashMap<(i64, i64), Vec<u32>>,
}

impl Index {
    fn of(paths: &[Vec<P>]) -> Index {
        let mut ix = Index { segs: vec![], cells: HashMap::new() };
        for (k, path) in paths.iter().enumerate() {
            for w in path.windows(2) {
                if dist(w[0], w[1]) < 1e-9 {
                    continue;
                }
                let id = ix.segs.len() as u32;
                ix.segs.push((w[0], w[1], k));
                let steps = (dist(w[0], w[1]) / (CELL / 2.0)).ceil() as usize;
                for s in 0..=steps {
                    let t = s as f64 / steps.max(1) as f64;
                    let p = [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
                    let v = ix.cells.entry(((p[0] / CELL).floor() as i64, (p[1] / CELL).floor() as i64)).or_default();
                    if v.last() != Some(&id) {
                        v.push(id);
                    }
                }
            }
        }
        ix
    }

    /// The nearest line within `r` of `p` (`r` up to `CELL`), running along
    /// `d` when given: (line, distance, how parallel). The nearest wins;
    /// at the same distance, the more parallel.
    fn nearest(&self, p: P, d: Option<P>, r: f64, keep: impl Fn(usize) -> bool) -> Option<(usize, f64)> {
        let (cx, cy) = ((p[0] / CELL).floor() as i64, (p[1] / CELL).floor() as i64);
        let mut best: Option<(usize, f64, f64)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                let Some(ids) = self.cells.get(&(cx + dx, cy + dy)) else { continue };
                for &id in ids {
                    let (a, b, k) = self.segs[id as usize];
                    if !keep(k) {
                        continue;
                    }
                    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
                    let len = vx.hypot(vy);
                    let par = d.map_or(1.0, |d| ((vx * d[0] + vy * d[1]) / len).abs());
                    if par < ALONG {
                        continue;
                    }
                    let t = (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / (len * len)).clamp(0.0, 1.0);
                    let e = dist(p, [a[0] + vx * t, a[1] + vy * t]);
                    if e > r {
                        continue;
                    }
                    let better = best.is_none_or(|(_, be, bp)| e < be - 1e-9 || ((e - be).abs() <= 1e-9 && par > bp));
                    if better {
                        best = Some((k, e, par));
                    }
                }
            }
        }
        best.map(|(k, e, _)| (k, e))
    }
}

/// Points along a path every `STEP`: (point, unit direction, length it stands for).
fn samples(path: &[P]) -> Vec<(P, P, f64)> {
    let mut out = vec![];
    for w in path.windows(2) {
        let l = dist(w[0], w[1]);
        if l < 1e-9 {
            continue;
        }
        let d = [(w[1][0] - w[0][0]) / l, (w[1][1] - w[0][1]) / l];
        let n = ((l / STEP).ceil() as usize).max(1);
        for k in 0..n {
            let t = (k as f64 + 0.5) / n as f64;
            out.push(([w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t], d, l / n as f64));
        }
    }
    out
}

/// One thing the part does that the drawing doesn't say, or the other way round.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    /// `etch-is-cut`, `cut-is-etched`, `etch-missing`, `cut-missing`,
    /// `extra-cut`, `extra-etch` or `turned-over`.
    pub kind: &'static str,
    pub mm: f64,
    /// Where it starts and ends, in the drawing's coordinates.
    pub from: P,
    pub to: P,
    /// The drawing's objects it is about (DX6).
    pub ids: Vec<String>,
    /// The part's contour it is about (from 1, as part-info numbers them).
    pub contour: Option<usize>,
    /// The noise rule that lowered it (`lettering`, `edge-tick`,
    /// `redrawn`, `cut-edge`, or `unread`: an extra line while the drawing
    /// holds something not accounted for); it doesn't fail the part, and is
    /// listed apart.
    pub low: Option<&'static str>,
    /// The line it was found on: the drawing's run or the part's contour (its place in the list).
    of: Of,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Of {
    Drawing(usize),
    Part(usize),
    Neither,
}

impl Finding {
    fn json(&self) -> Value {
        let r = |v: f64| (v * 100.0).round() / 100.0;
        let mut v = json!({ "kind": self.kind, "mm": r(self.mm), "from": [r(self.from[0]), r(self.from[1])], "to": [r(self.to[0]), r(self.to[1])] });
        if !self.ids.is_empty() {
            v["drawing_objects"] = json!(self.ids);
        }
        if let Some(c) = self.contour {
            v["contour"] = json!(c);
        }
        if let Some(l) = self.low {
            v["rule"] = json!(l);
        }
        v
    }
}

/// Which shares of the lines one way of laying the drawing covers, and
/// what it leaves uncovered (mm).
#[derive(Clone, Copy, Debug)]
struct Cover {
    drawing: f64,
    part: f64,
    outlines: f64,
    miss: f64,
}

/// What the check found.
#[derive(Clone, Debug, Default)]
pub struct Check {
    /// `failed`, `unproven` or `clean`.
    pub verdict: &'static str,
    /// Why it isn't proven (each says what to give).
    pub reasons: Vec<String>,
    pub findings: Vec<Finding>,
    /// How the drawing lies on the part, when it could be laid.
    pub place: Option<Place>,
    pub cover: Option<(f64, f64)>,
    /// Ways tried, and how many of them fit as well as the one used.
    pub tried: usize,
    pub equal: usize,
    data: Value,
}

impl Check {
    pub fn counts(&self) -> BTreeMap<&'static str, usize> {
        let mut m = BTreeMap::new();
        for f in self.findings.iter().filter(|f| f.low.is_none()) {
            *m.entry(f.kind).or_default() += 1;
        }
        m
    }

    /// One line in shop terms.
    pub fn message(&self, part: &str, file: &str) -> String {
        let words = |k: &str| match k {
            "etch-is-cut" => "etch line(s) CUT",
            "cut-is-etched" => "cut(s) only etched",
            "etch-missing" => "etch line(s) missing",
            "cut-missing" => "cut(s) missing",
            "extra-cut" => "cut(s) not on the drawing",
            "extra-etch" => "etch line(s) not on the drawing",
            _ => "turned over (the drawing fits only mirrored)",
        };
        let c = self.counts();
        let what: Vec<String> = c.iter().map(|(k, n)| if *k == "turned-over" { words(k).to_string() } else { format!("{n} {}", words(k)) }).collect();
        match self.verdict {
            "failed" => format!("{part} against {file}: FAILED — {}.", what.join(", ")),
            "unproven" => {
                let more = if self.reasons.len() > 1 { format!(" (and {} more reason(s))", self.reasons.len() - 1) } else { String::new() };
                format!("{part} against {file}: unproven — {}{more}", self.reasons.first().cloned().unwrap_or_default())
            }
            _ => format!("{part} against {file}: clean — every line of the drawing is cut or etched as its role says, and the part machines nothing else."),
        }
    }

    pub fn json(&self) -> Value {
        let mut v = self.data.clone();
        v["verdict"] = json!(self.verdict);
        v["reasons"] = json!(self.reasons);
        v["findings"] = json!(self.findings.iter().filter(|f| f.low.is_none()).map(Finding::json).collect::<Vec<_>>());
        let low: Vec<Value> = self.findings.iter().filter(|f| f.low.is_some()).map(Finding::json).collect();
        v["lowered"] = json!({ "count": low.len(), "list": low });
        v["counts"] = json!(self.counts());
        if let Some(p) = self.place {
            let r = |v: f64| (v * 1000.0).round() / 1000.0;
            v["transform"] = json!({ "mirrored": p.mirror, "turn_deg": r(p.deg.rem_euclid(360.0)), "drawing_point": [r(p.from[0]), r(p.from[1])], "part_point": [r(p.to[0]), r(p.to[1])] });
        }
        if let Some((a, b)) = self.cover {
            v["covered"] = json!({ "drawing": (a * 1000.0).round() / 1000.0, "part": (b * 1000.0).round() / 1000.0 });
        }
        v["ways_tried"] = json!(self.tried);
        v["ways_as_good"] = json!(self.equal);
        v["next"] = json!(match self.verdict {
            "failed" => "Show the programmer each finding (drawing_objects are the drawing's own objects; contour is the part's, as part-info numbers it). An etch line cut or a cut only etched is fixed on the part with contour-tech (state=mark or state=cut), a missing line with contour-tech when the part has it unmachined, else by importing the drawing again with its rows set (drawing-layers, layers=); then run check-part again, and mark-check after nesting.",
            "unproven" => "Nothing is proven: do what each reason says (roles=…, a cleaner drawing, or a person's look at the part beside the drawing) and run check-part again.",
            _ => "The part machines what the drawing says. After nesting, run mark-check to prove the written program does too.",
        });
        v
    }
}

/// Lines of one side that make lettering: three or more small ones (up to
/// `LETTER` mm) closer together than the taller one's height (AG16).
fn lettering(runs: &[&Run]) -> Vec<bool> {
    let bb = |r: &Run| {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in &r.pts {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    };
    let b: Vec<(P, P)> = runs.iter().map(|r| bb(r)).collect();
    let small: Vec<bool> = b.iter().map(|(lo, hi)| hi[0] - lo[0] <= answers::LETTER && hi[1] - lo[1] <= answers::LETTER).collect();
    let n = runs.len();
    let mut g: Vec<usize> = (0..n).collect();
    fn root(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    for i in (0..n).filter(|&i| small[i]) {
        for j in (i + 1..n).filter(|&j| small[j]) {
            let gap = (b[i].1[1] - b[i].0[1]).max(b[j].1[1] - b[j].0[1]).max(1.0);
            let apart = (0..2).map(|k| (b[i].0[k] - b[j].1[k]).max(b[j].0[k] - b[i].1[k])).fold(f64::NEG_INFINITY, f64::max);
            if apart <= gap {
                let (ri, rj) = (root(&mut g, i), root(&mut g, j));
                g[ri] = rj;
            }
        }
    }
    let mut size: HashMap<usize, usize> = HashMap::new();
    for i in 0..n {
        *size.entry(root(&mut g, i)).or_default() += 1;
    }
    (0..n).map(|i| small[i] && size[&root(&mut g, i)] >= answers::LETTERS).collect()
}

/// The longest straight edges of a closed outline (collinear pieces in a
/// row taken as one): (length, angle in degrees), longest first.
fn long_edges(pts: &[P], n: usize) -> Vec<(f64, f64)> {
    let mut path = pts.to_vec();
    if let Some(&f) = pts.first() {
        path.push(f);
    }
    let mut edges: Vec<(f64, f64)> = vec![];
    for w in path.windows(2) {
        let l = dist(w[0], w[1]);
        if l < 1e-6 {
            continue;
        }
        let a = (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0]).to_degrees();
        match edges.last_mut() {
            Some(e) if ((a - e.1 + 180.0).rem_euclid(360.0) - 180.0).abs() < 0.5 => e.0 += l,
            _ => edges.push((l, a)),
        }
    }
    edges.sort_by(|a, b| b.0.total_cmp(&a.0));
    edges.truncate(n);
    edges
}

/// Lay the drawing's lines on the part by `t`: the paths on the part.
fn placed(runs: &[Run], t: &Place) -> Vec<Vec<P>> {
    runs.iter().map(|r| r.path().into_iter().map(|p| t.apply(p)).collect()).collect()
}

/// How much one way of laying the drawing covers, whatever the lines'
/// roles; `outlines` are the drawing's outline (on the drawing) and the part's.
fn cover(refs: &[Run], parts: &[Run], t: &Place, tol: f64, outlines: (&[P], &[P])) -> Cover {
    let rp = placed(refs, t);
    let pp: Vec<Vec<P>> = parts.iter().map(Run::path).collect();
    let (ri, pi) = (Index::of(&rp), Index::of(&pp));
    let share = |path: &[P], ix: &Index| -> (f64, f64) {
        let s = samples(path);
        let hit: f64 = s.iter().filter(|(p, d, _)| ix.nearest(*p, Some(*d), tol, |_| true).is_some()).map(|x| x.2).sum();
        (hit, s.iter().map(|x| x.2).sum())
    };
    let (mut rh, mut rt, mut ph, mut pt) = (0.0, 0.0, 0.0, 0.0);
    for (k, path) in rp.iter().enumerate() {
        // Lines with no part in the part's making only help the fit (an ignore line need not be on the part).
        if refs[k].class == Class::Ignore {
            continue;
        }
        let (h, t) = share(path, &pi);
        (rh, rt) = (rh + h, rt + t);
    }
    for path in &pp {
        let (h, t) = share(path, &ri);
        (ph, pt) = (ph + h, pt + t);
    }
    let ratio = |h: f64, t: f64| if t > 0.0 { h / t } else { 0.0 };
    let closed = |v: &[P]| v.iter().chain(v.first()).copied().collect::<Vec<P>>();
    let o_ref = {
        let (h, n) = share(&closed(outlines.0).into_iter().map(|p| t.apply(p)).collect::<Vec<_>>(), &pi);
        ratio(h, n)
    };
    let o_part = {
        let (h, n) = share(&closed(outlines.1), &ri);
        ratio(h, n)
    };
    Cover { drawing: ratio(rh, rt), part: ratio(ph, pt), outlines: o_ref.min(o_part), miss: (rt - rh) + (pt - ph) }
}

/// What the part does with the drawing's lines laid on it by `t`.
fn findings(refs: &[Run], parts: &[Run], t: &Place, tol: f64) -> Vec<Finding> {
    let rp = placed(refs, t);
    let pp: Vec<Vec<P>> = parts.iter().map(Run::path).collect();
    let (ri, pi) = (Index::of(&rp), Index::of(&pp));
    let mut out = vec![];
    // Where (on the part) the drawing's side found a part contour doing the
    // other role's work along a drawing line: (drawing line, contour).
    let mut said: HashMap<(usize, usize), Vec<P>> = HashMap::new();
    let push = |out: &mut Vec<Finding>, kind, mm: f64, len: f64, at: &[P], ids: Vec<String>, contour: Option<usize>, of: Of| {
        if mm > MM || (len > 0.0 && mm / len > SHARE) {
            out.push(Finding { kind, mm, from: at[0], to: at[at.len() - 1], ids, contour, low: None, of });
        }
    };
    // The drawing's cut and etch lines: what the part does along each.
    for (k, r) in refs.iter().enumerate() {
        if !matches!(r.class, Class::Cut | Class::Etch) {
            continue;
        }
        // Sampled once, and those samples laid on the part (sampling the laid
        // line again may give another count of samples).
        let orig = samples(&r.path());
        let placed: Vec<(P, P, f64)> = orig
            .iter()
            .map(|(p, d, w)| {
                let (a, b) = (t.apply(*p), t.apply([p[0] + d[0], p[1] + d[1]]));
                (a, [b[0] - a[0], b[1] - a[1]], *w)
            })
            .collect();
        // What runs along each 0.25 mm: the part's nearest line only.
        let mut got: Vec<(Option<usize>, Class)> = placed.iter().map(|(p, d, _)| pi.nearest(*p, Some(*d), tol, |_| true).map_or((None, Class::Unknown), |(j, _)| (Some(j), parts[j].class))).collect();
        if r.class == Class::Etch {
            // Where the drawing itself has this etch line on one of its cuts
            // (within the tolerance, running along it), no program can etch
            // it: that stretch is the cut edge, not judged. And an etch line
            // that meets a cut edge (that stretch, or an open end within 1 mm
            // of the drawing's cuts) may stop short of it: up to 3 mm not
            // etched next to where it meets the edge isn't missing. Both are
            // listed apart.
            let on_edge: Vec<bool> = placed.iter().map(|x| ri.nearest(x.0, Some(x.1), tol, |j| j != k && refs[j].class == Class::Cut).is_some()).collect();
            let n = got.len();
            let near_cut = |p: P| ri.nearest(p, None, REDRAWN_MM, |j| j != k && refs[j].class == Class::Cut).is_some();
            // Where to walk from, and which way.
            let mut from: Vec<(usize, bool)> = vec![];
            if !r.closed && n > 0 {
                if near_cut(rp[k][0]) {
                    from.push((0, true));
                }
                if near_cut(rp[k][rp[k].len() - 1]) {
                    from.push((n - 1, false));
                }
            }
            for i in 0..n {
                if on_edge[i] {
                    got[i].1 = Class::Ignore;
                    if i > 0 && !on_edge[i - 1] {
                        from.push((i - 1, false));
                    }
                    if i + 1 < n && !on_edge[i + 1] {
                        from.push((i + 1, true));
                    }
                }
            }
            for (start, up) in from {
                let (mut i, mut left) = (start, TICK_MM);
                loop {
                    match got[i].1 {
                        Class::Ignore => {}
                        Class::Unknown | Class::Never if left > 0.0 => {
                            left -= placed[i].2;
                            got[i].1 = Class::Ignore;
                        }
                        _ => break,
                    }
                    match (up, i) {
                        (true, i2) if i2 + 1 < n => i += 1,
                        (false, i2) if i2 > 0 => i -= 1,
                        _ => break,
                    }
                }
            }
        }
        let (mut cut, mut mark, mut none, mut edge, mut len) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let (mut at_cut, mut at_mark, mut at_none, mut at_edge): (Vec<P>, Vec<P>, Vec<P>, Vec<P>) = (vec![], vec![], vec![], vec![]);
        let mut by: HashMap<usize, f64> = HashMap::new();
        // The part's unmachined contours along the line (no cut, bend line).
        let mut idle: HashMap<usize, f64> = HashMap::new();
        for ((j, c), ((at, _, w), (o, _, _))) in got.iter().zip(placed.iter().zip(&orig)) {
            len += w;
            match c {
                Class::Cut => {
                    cut += w;
                    at_cut.push(*o);
                }
                Class::Etch => {
                    mark += w;
                    at_mark.push(*o);
                }
                Class::Ignore => {
                    edge += w;
                    at_edge.push(*o);
                }
                _ => {
                    none += w;
                    at_none.push(*o);
                }
            }
            if let (Some(j), Class::Cut | Class::Etch) = (j, c) {
                *by.entry(*j).or_default() += w;
                if *c != r.class {
                    said.entry((k, *j)).or_default().push(*at);
                }
            }
            if let (Some(j), Class::Never) = (j, c) {
                *idle.entry(*j).or_default() += w;
            }
        }
        let most = |want: Class| by.iter().filter(|(j, _)| parts[**j].class == want).max_by(|a, b| a.1.total_cmp(b.1)).and_then(|(j, _)| parts[*j].contour);
        let unmachined = idle.iter().max_by(|a, b| a.1.total_cmp(b.1)).and_then(|(j, _)| parts[*j].contour);
        if r.class == Class::Etch {
            if !at_cut.is_empty() {
                push(&mut out, "etch-is-cut", cut, len, &at_cut, r.ids.clone(), most(Class::Cut), Of::Drawing(k));
            }
            if !at_none.is_empty() {
                push(&mut out, "etch-missing", none, len, &at_none, r.ids.clone(), unmachined, Of::Drawing(k));
            }
            if !at_edge.is_empty() {
                let before = out.len();
                push(&mut out, "etch-missing", edge, len, &at_edge, r.ids.clone(), None, Of::Drawing(k));
                if let Some(f) = out.get_mut(before) {
                    f.low = Some("cut-edge");
                }
            }
        } else {
            if !at_mark.is_empty() {
                push(&mut out, "cut-is-etched", mark, len, &at_mark, r.ids.clone(), most(Class::Etch), Of::Drawing(k));
            }
            if !at_none.is_empty() {
                push(&mut out, "cut-missing", none, len, &at_none, r.ids.clone(), unmachined, Of::Drawing(k));
            }
        }
    }
    // The part's cuts and marks: what the drawing has along each. Along a
    // line of its role (or of none) it is as drawn; along a line of the other
    // role it is already said from the drawing's side where that line found
    // this contour, and else is a cut or mark the drawing doesn't have.
    for (j, r) in parts.iter().enumerate() {
        if !matches!(r.class, Class::Cut | Class::Etch) {
            continue;
        }
        let (mut extra, mut len, mut at, mut on) = (0.0, 0.0, vec![], vec![]);
        for (p, d, w) in samples(&pp[j]) {
            len += w;
            if ri.nearest(p, Some(d), tol, |k| refs[k].class == r.class || refs[k].class == Class::Unknown).is_some() {
                continue;
            }
            match ri.nearest(p, Some(d), tol, |_| true).map(|(k, _)| (k, refs[k].class)) {
                Some((k, Class::Cut | Class::Etch)) if said.get(&(k, j)).is_some_and(|v| v.iter().any(|q| dist(*q, p) <= tol + STEP)) => {}
                Some((k, _)) => {
                    // Along a line the roles say to ignore: not to be machined.
                    extra += w;
                    at.push(t.back(p));
                    if !on.contains(&k) {
                        on.push(k);
                    }
                }
                None => {
                    extra += w;
                    at.push(t.back(p));
                }
            }
        }
        if !at.is_empty() {
            let ids = on.iter().flat_map(|k| refs[*k].ids.clone()).collect();
            push(&mut out, if r.class == Class::Cut { "extra-cut" } else { "extra-etch" }, extra, len, &at, ids, r.contour, Of::Part(j));
        }
    }
    lower(&mut out, refs, parts, &rp, &pp, tol);
    out
}

/// The noise rules: lettering, a short tick at an edge and an etch redrawn
/// beside where the other side has it only lower a missing or extra etch;
/// they never touch a cut or a line of the wrong kind.
fn lower(out: &mut [Finding], refs: &[Run], parts: &[Run], rp: &[Vec<P>], pp: &[Vec<P>], tol: f64) {
    let letters = |runs: &[Run]| -> Vec<bool> {
        let etch: Vec<usize> = (0..runs.len()).filter(|&k| runs[k].class == Class::Etch).collect();
        let flags = lettering(&etch.iter().map(|&k| &runs[k]).collect::<Vec<_>>());
        let mut all = vec![false; runs.len()];
        for (k, f) in etch.into_iter().zip(flags) {
            all[k] = f;
        }
        all
    };
    let (ref_letter, part_letter) = (letters(refs), letters(parts));
    let (ri, pi) = (Index::of(rp), Index::of(pp));
    // (its own side's index and runs, the other side's), its path, lettering.
    let rule = |path: &[P], letter: bool, own: (&Index, &[Run]), other: (&Index, &[Run])| -> Option<&'static str> {
        let near = |ix: &Index, runs: &[Run], p: P, r: f64, c: Class| ix.nearest(p, None, r, |k| runs[k].class == c).is_some();
        if letter {
            Some("lettering")
        } else if path.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>() <= TICK_MM && [path[0], path[path.len() - 1]].iter().any(|e| near(own.0, own.1, *e, TICK_NEAR * tol, Class::Cut)) {
            Some("edge-tick")
        } else if samples(path).iter().all(|(p, _, _)| near(other.0, other.1, *p, REDRAWN_MM, Class::Etch)) {
            Some("redrawn")
        } else {
            None
        }
    };
    for f in out.iter_mut().filter(|f| f.low.is_none()) {
        f.low = match (f.kind, f.of) {
            ("etch-missing", Of::Drawing(k)) => rule(&rp[k], ref_letter[k], (&ri, refs), (&pi, parts)),
            ("extra-etch", Of::Part(j)) => rule(&pp[j], part_letter[j], (&pi, parts), (&ri, refs)),
            _ => None,
        };
    }
}

/// While something in the drawing is unaccounted for, a cut or mark the
/// drawing doesn't have may be it: listed apart (`unread`), it doesn't fail
/// the part.
fn unread(found: &mut [Finding], any: bool) {
    for f in found.iter_mut().filter(|f| any && f.low.is_none() && matches!(f.of, Of::Part(_))) {
        f.low = Some("unread");
    }
}

/// The findings that decide, for comparing two ways of laying the drawing:
/// their kinds and lengths (to 0.5 mm), not where they are.
fn signature(f: &[Finding]) -> Vec<(&'static str, i64)> {
    let mut v: Vec<(&'static str, i64)> = f.iter().filter(|f| f.low.is_none()).map(|f| (f.kind, (f.mm * 2.0).round() as i64)).collect();
    v.sort();
    v
}

/// Check `part` against the drawing `d` with `roles`, lines within `tol` mm
/// counting as the same line.
pub fn check(d: &Drawing, part: &Part, roles: &Roles, tol: f64) -> Check {
    let mut ck = Check::default();
    let mut reasons: Vec<String> = vec![];
    // The findings can be believed: the drawing lies on the part one way.
    let mut trusted = false;
    let hidden = |layer: &str| d.hidden.contains_key(layer);
    let col = |c: Colour| c.to_string();

    // The drawing's lines, each with its role, and the roles as groups.
    let mut groups: BTreeMap<(String, String), (Got, usize, f64)> = BTreeMap::new();
    let mut pieces = vec![];
    let mut classes: Vec<Class> = vec![];
    for p in &d.pieces {
        let got = roles.of(&p.layer, p.colour, hidden(&p.layer));
        let len: f64 = {
            let mut path = p.pts.clone();
            if p.closed {
                path.push(p.pts[0]);
            }
            path.windows(2).map(|w| dist(w[0], w[1])).sum()
        };
        let g = groups.entry((p.layer.clone(), col(p.colour))).or_insert((got, 0, 0.0));
        g.1 += 1;
        g.2 += len;
        let class = match got {
            Got::Role(Role::Cut) => Class::Cut,
            Got::Role(Role::Etch) => Class::Etch,
            Got::Role(Role::Ignore) => Class::Ignore,
            _ => Class::Unknown,
        };
        pieces.push((p.pts.clone(), p.closed, class, p.id.clone()));
        classes.push(class);
    }
    let key_of = |layer: &str, c: &str| if hidden(layer) || c == "unknown" { format!("layer:{layer}") } else { c.to_string() };
    if roles.is_empty() && groups.len() <= 1 {
        reasons.push("Every line of the drawing looks the same (one layer, one colour), so which are cut and which etched can't be read from the file: give roles= from the customer's print, e.g. roles=aci:7=cut.".into());
    } else {
        for ((layer, c), (got, n, mm)) in &groups {
            match got {
                Got::Unmapped => reasons.push(format!("{n} line(s) ({mm:.0} mm) on layer '{layer}' in {c} have no role{}: give roles={}=cut, etch or ignore.", if hidden(layer) { format!(" (the drawing hides them or draws them dashed: {})", d.hidden[layer]) } else { String::new() }, key_of(layer, c))),
                Got::Conflict => reasons.push(format!("The roles given disagree for the {n} line(s) on layer '{layer}' in {c}: give one role for them.")),
                Got::Role(_) => {}
            }
        }
    }
    let role_rows: Vec<Value> = groups.iter().map(|((layer, c), (got, n, mm))| json!({ "layer": layer, "colour": c, "lines": n, "mm": mm.round(), "role": got.word() })).collect();

    // Texts are listed; one that isn't ignored isn't proven (text is not compared).
    let mut texts = vec![];
    for (i, t) in d.texts.iter().enumerate() {
        let (c, id) = d.text_meta.get(i).cloned().unwrap_or_default();
        let got = roles.of(&t.0, c, hidden(&t.0));
        if got != Got::Role(Role::Ignore) {
            reasons.push(format!("The drawing's text \"{}\" (layer '{}', {}) isn't compared with the part: check it by eye, then give roles={}=ignore.", t.1, t.0, col(c), key_of(&t.0, &col(c))));
        }
        texts.push(json!({ "text": t.1, "layer": t.0, "colour": col(c), "object": id, "role": got.word() }));
    }
    let part_texts: Vec<Value> = part.texts.iter().map(|t| json!({ "text": t.text, "kind": format!("{:?}", t.kind).to_lowercase(), "machined": t.kind.machined() })).collect();

    // What the reader read but didn't draw: accounted for only when ignored.
    let mut dropped = vec![];
    for x in &d.dropped {
        let got = if x.layer.is_empty() { Got::Unmapped } else { roles.of(&x.layer, x.colour, hidden(&x.layer)) };
        if got != Got::Role(Role::Ignore) {
            reasons.push(if x.layer.is_empty() {
                format!("The file is damaged: {}{}. Ask for a clean DXF.", x.what, if x.count > 1 { format!(" ({})", x.count) } else { String::new() })
            } else {
                format!("{} {} (layer '{}', {}) were read but can't be compared: check them in the drawing, then give roles={}=ignore if they aren't part of the part.", x.count, x.what, x.layer, col(x.colour), key_of(&x.layer, &col(x.colour)))
            });
        }
        dropped.push(json!({ "what": x.what, "layer": x.layer, "colour": col(x.colour), "count": x.count, "objects": x.ids, "role": got.word() }));
    }
    let notes: Vec<String> = d.report.skipped.iter().filter(|s| s.contains("paper-space")).cloned().collect();

    // The part's contours as it has them.
    let list: Vec<Contour> = super::contours::list(part);
    let parts: Vec<Run> = list
        .iter()
        .enumerate()
        .map(|(k, c)| Run {
            pts: c.pts.clone(),
            closed: c.closed,
            class: match c.state {
                ContourState::Cut => Class::Cut,
                ContourState::Mark => Class::Etch,
                _ => Class::Never,
            },
            ids: vec![],
            contour: Some(k + 1),
        })
        .collect();
    let refs = join(pieces, tol);

    // What to lay the drawing on the part by: its cut lines made into a part
    // as the import makes one (the outline found where three ends meet and
    // gaps up to 0.5 mm closed, IM8, CS2), else the runs that close.
    let anchors = |want: &[Class]| -> Option<Vec<Contour>> {
        let pieces: Vec<crate::dxf::Piece> = d.pieces.iter().zip(&classes).filter(|(_, c)| want.contains(c)).map(|(p, _)| crate::dxf::Piece { layer: "CUT".into(), ..p.clone() }).collect();
        if pieces.is_empty() {
            return None;
        }
        let one = Drawing { pieces, ..Default::default() };
        let (g, _, o) = crate::dxf::build_shifted(&one, &[("CUT".to_string(), crate::dxf::LayerRole::Cut)].into()).ok()?;
        let back = |mut c: Contour| {
            c.pts.iter_mut().for_each(|p| *p = [p[0] + o[0], p[1] + o[1]]);
            c
        };
        Some(g.contour_list().into_iter().filter(|c| c.closed).map(back).collect())
    };
    let as_contours = |runs: &[Run]| -> Vec<Contour> { runs.iter().map(|r| Contour::new(r.pts.clone(), r.closed, ContourState::Cut)).collect() };
    let rc = anchors(&[Class::Cut, Class::Unknown]).or_else(|| anchors(&[Class::Cut, Class::Etch, Class::Unknown])).unwrap_or_else(|| as_contours(&refs));
    let pc = as_contours(&parts);
    // Every way of laying the drawing on the part: the answer sheet's
    // (quarter turns and the angle like holes agree on, AG16) and those
    // that lay the drawing's longest outline edges on the part's.
    let mut tries = answers::places(&rc, &pc);
    // The drawing's closed etch lines say an angle too, about the outline's
    // middle (a round part whose only other line is an etched box).
    let etched: Vec<Contour> = refs.iter().filter(|r| r.closed && r.class == Class::Etch).map(|r| Contour::new(r.pts.clone(), true, ContourState::Cut)).collect();
    if !etched.is_empty() {
        tries.extend(answers::places(&[rc.clone(), etched].concat(), &pc));
    }
    let biggest = |c: &[Contour]| (0..c.len()).filter(|&k| c[k].closed).max_by(|&a, &b| answers::area_mid(&c[a].pts).0.total_cmp(&answers::area_mid(&c[b].pts).0));
    let outlines = (biggest(&rc), biggest(&pc));
    if let (Some(first), Some(ro), Some(po)) = (tries.first().copied(), outlines.0, outlines.1) {
        let pe = long_edges(&pc[po].pts, 4);
        for mirror in [false, true] {
            for (lr, ar) in long_edges(&rc[ro].pts, 3) {
                let ar = if mirror { 180.0 - ar } else { ar };
                for (_, ap) in pe.iter().filter(|(lp, _)| (lp - lr).abs() <= (0.02 * lr).max(1.0)) {
                    for turn in [0.0, 180.0] {
                        tries.push(Place { mirror, deg: ap - ar + turn, ..first });
                    }
                }
            }
        }
    }
    // And those that lay the longest edges of the drawing's closed lines on
    // the part's (a round part with an etched box in its middle).
    let closed_edges = |runs: &[Run], n: usize| -> Vec<(f64, f64)> {
        let mut v: Vec<(f64, f64)> = runs.iter().filter(|r| r.closed && r.class != Class::Ignore).flat_map(|r| long_edges(&r.pts, n)).collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        v.truncate(n);
        v
    };
    if let Some(first) = tries.first().copied() {
        let pe = closed_edges(&parts, 8);
        for mirror in [false, true] {
            for (lr, ar) in closed_edges(&refs, 3) {
                let ar = if mirror { 180.0 - ar } else { ar };
                for (_, ap) in pe.iter().filter(|(lp, _)| (lp - lr).abs() <= (0.02 * lr).max(1.0)) {
                    for turn in [0.0, 180.0] {
                        tries.push(Place { mirror, deg: ap - ar + turn, ..first });
                    }
                }
            }
        }
    }
    // And the angles that lay the drawing's longest open lines (end to end)
    // on the part's of the same length: a round part's outline gives none.
    let chords = |runs: &[Run], n: usize| -> Vec<(f64, f64)> {
        let mut v: Vec<(f64, f64)> = runs
            .iter()
            .filter(|r| !r.closed && r.class != Class::Ignore && r.pts.len() >= 2)
            .map(|r| (r.pts[0], r.pts[r.pts.len() - 1]))
            .filter(|(a, b)| dist(*a, *b) >= CHORD_MM)
            .map(|(a, b)| (dist(a, b), (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees()))
            .collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        v.truncate(n);
        v
    };
    if let Some(first) = tries.first().copied() {
        let pe = chords(&parts, 8);
        for mirror in [false, true] {
            for (lr, ar) in chords(&refs, 3) {
                let ar = if mirror { 180.0 - ar } else { ar };
                for (_, ap) in pe.iter().filter(|(lp, _)| (lp - lr).abs() <= (0.02 * lr).max(1.0)) {
                    for turn in [0.0, 180.0] {
                        tries.push(Place { mirror, deg: ap - ar + turn, ..first });
                    }
                }
            }
        }
    }
    let mut uniq: Vec<Place> = vec![];
    for t in tries {
        if !uniq.iter().any(|u| u.mirror == t.mirror && ((u.deg - t.deg + 180.0).rem_euclid(360.0) - 180.0).abs() < 0.01) {
            uniq.push(t);
        }
    }
    ck.tried = uniq.len();
    if outlines.0.is_none() || outlines.1.is_none() || uniq.is_empty() {
        reasons.push("No closed outline was found in the drawing's lines (joined end to end within the tolerance) or on the part, so the drawing can't be laid on the part: ask for a drawing whose outline closes.".into());
    } else {
        let lines = (&rc[outlines.0.unwrap()].pts[..], &pc[outlines.1.unwrap()].pts[..]);
        let scored: Vec<(Place, Cover)> = uniq.iter().map(|t| (*t, cover(&refs, &parts, t, tol, lines))).collect();
        let total: f64 = refs.iter().filter(|r| r.class != Class::Ignore).map(Run::len).sum::<f64>() + parts.iter().map(Run::len).sum::<f64>();
        let best = scored.iter().map(|x| x.1.miss).fold(f64::INFINITY, f64::min);
        let margin = TIE_MM + TIE_SHARE * total;
        let ties: Vec<&(Place, Cover)> = scored.iter().filter(|x| x.1.miss <= best + margin).collect();
        // Of those as good as the best, one not turned over wins.
        let (t, c) = *ties.iter().filter(|x| !x.0.mirror).min_by(|a, b| a.1.miss.total_cmp(&b.1.miss)).or(ties.iter().min_by(|a, b| a.1.miss.total_cmp(&b.1.miss))).copied().unwrap();
        ck.place = Some(t);
        ck.cover = Some((c.drawing, c.part));
        ck.equal = ties.len();
        let open = !reasons.is_empty();
        let mut found = findings(&refs, &parts, &t, tol);
        unread(&mut found, open);
        trusted = true;
        if c.drawing < COVER || c.part < COVER || c.outlines < COVER_OUTLINE {
            trusted = false;
            // A drawing 25.4 times smaller than the part is in inches.
            let size = |v: &[P]| {
                let (lo, hi) = v.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]));
                dist(lo, hi)
            };
            let ratio = size(lines.1) / size(lines.0).max(1e-9);
            if (ratio / 25.4 - 1.0).abs() < 0.02 {
                reasons.push("The drawing is 25.4 times smaller than the part: it is drawn in inches and the file doesn't say so. Give units=inch.".into());
            }
            reasons.push(format!(
                "The drawing doesn't lie on the part: the best way found covers {:.0} % of the drawing's cut and etch lines, {:.0} % of the part's contours and {:.0} % of the outlines (at least {:.0} %, {:.0} % and {:.0} % are needed). Is it the drawing of this part, at its size (units=)?",
                c.drawing * 100.0,
                c.part * 100.0,
                c.outlines * 100.0,
                COVER * 100.0,
                COVER * 100.0,
                COVER_OUTLINE * 100.0
            ));
        } else {
            // Ways as good that find other things (kinds and lengths, not
            // places): which is right can't be told. When every one of them
            // fails the part, it fails whichever is right.
            let mine = signature(&found);
            let tied: Vec<Vec<Finding>> = ties
                .iter()
                .filter(|x| x.0 != t)
                .map(|x| {
                    let mut f = findings(&refs, &parts, &x.0, tol);
                    unread(&mut f, open);
                    f
                })
                .collect();
            let others: Vec<Vec<(&str, i64)>> = tied.iter().map(|f| signature(f)).collect();
            // The part's contours each finding names, to see whether the
            // ways that agree name the same ones.
            let named = |f: &[Finding]| {
                let mut v: Vec<(&str, Option<usize>)> = f.iter().filter(|f| f.low.is_none()).map(|f| (f.kind, f.contour)).collect();
                v.sort();
                v
            };
            if others.iter().any(|o| *o != mine) {
                if mine.is_empty() || others.iter().any(Vec::is_empty) {
                    trusted = false;
                }
                reasons.push(format!("The drawing lies on the part {} ways about as well, and they disagree about what is cut and etched: the part's shape can't tell which way it lies. A person compares the part with the drawing.", others.len() + 1));
            } else if tied.iter().any(|f| named(f) != named(&found)) {
                reasons.push(format!("The drawing lies on the part {} ways about as well; each finds the same faults, but on other contours of the part, so which contour to change can't be told from its shape. A person compares the part with the drawing.", others.len() + 1));
            }
            if t.mirror {
                found.push(Finding { kind: "turned-over", mm: 0.0, from: t.from, to: t.from, ids: vec![], contour: None, low: None, of: Of::Neither });
            }
        }
        ck.findings = found;
    }

    ck.verdict = if trusted && ck.findings.iter().any(|f| f.low.is_none()) {
        "failed"
    } else if !reasons.is_empty() {
        "unproven"
    } else {
        "clean"
    };
    ck.reasons = reasons;
    ck.data = json!({ "tolerance_mm": tol, "roles": role_rows, "texts": texts, "part_texts": part_texts, "dropped": dropped, "notes": notes });
    ck
}
