//! Bevels: edges and holes cut at an angle by a waterjet's tilting head
//! (BEV1–BEV16 in MECHANICS.md). The drawing is the top face. A bevel leans
//! the cut so the bottom comes out narrower or wider than the drawing.
//!
//! Tilts are signed the way the machine reads them (BEV4): more than 0 leaves
//! more of the part at the bottom, less than 0 takes more away there. That
//! holds with the part on the right of the cut, so a beveled contour is always
//! cut that way round: outsides clockwise, holes anticlockwise (BEV5).

use crate::nest::{bbox_of, elements_of, perimeter, point_in_poly, seg_dist, ElemKind, Part, Placed, SheetSpec, P};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// The largest bevel angle that can be set, degrees (BEV2).
pub const MAX_ANGLE: f64 = 59.0;
/// How far a tilting head leans when it is switched on in Settings (BEV3).
pub const HEAD_LEAN: f64 = 59.0;
/// The smallest angle that counts as a bevel, degrees.
const MIN_ANGLE: f64 = 0.1;
/// How near its stored point and length an edge must still be (mm).
const FOUND: f64 = 0.05;
/// Depths the jet is checked at, as parts of the thickness (BEV9).
const DEPTHS: [f64; 4] = [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0];
/// How much closer than the jet's own radius a check still allows, mm: the
/// drawing's arcs are short straights.
const GRAZE: f64 = 0.05;
/// Half the width of a waterjet's cut, mm, for a machine whose own isn't set.
const JET: f64 = 0.5;
/// The upright start of a lead-in, mm (BEV7): the pierce goes straight down.
const UPRIGHT: [f64; 2] = [3.8, 2.5];
/// The straight over which the head leans to the bevel's angle, mm (BEV7).
const LEANING: f64 = 2.5;

/// Which face of the plate the part (or the hole) is wider on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wider {
    #[default]
    Top,
    Bottom,
}

impl Wider {
    pub fn label(self) -> &'static str {
        match self {
            Wider::Top => "top",
            Wider::Bottom => "bottom",
        }
    }
}

/// A bevel on one edge of a part, or all round one of its contours (BEV1).
/// It is found again by a point on the edge and the edge's length, so an
/// edit elsewhere on the part doesn't move it to another edge.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bevel {
    /// A point on the edge, part mm: its middle (all round: the middle of the
    /// contour's first edge).
    pub at: P,
    /// That edge's length, or all round the contour's, mm.
    pub length: f64,
    /// All round the contour, not one edge.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole: bool,
    /// Degrees from upright.
    pub angle: f64,
    pub wider: Wider,
}

/// How a planned contour is tilted (degrees, signed as the machine reads them).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tilt {
    /// Per edge of the contour's points (point k to the next).
    pub edges: Vec<f64>,
    /// At each point of the lead-in and the lead-out.
    pub lead_in: Vec<f64>,
    pub lead_out: Vec<f64>,
    /// The contour as it comes out on the bottom face, sheet mm.
    pub bottom: Vec<P>,
}

impl Tilt {
    /// The steepest tilt of the contour's edges, degrees.
    pub fn steepest(&self) -> f64 {
        self.edges.iter().fold(0.0, |m, t| t.abs().max(m))
    }
}

fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn unit(v: P) -> P {
    let l = v[0].hypot(v[1]).max(1e-12);
    [v[0] / l, v[1] / l]
}

fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// `p` moved by `k` along `v`.
fn along(p: P, v: P, k: f64) -> P {
    [p[0] + v[0] * k, p[1] + v[1] * k]
}

/// The left of a direction: the scrap side of a beveled cut (BEV5).
fn left(d: P) -> P {
    [-d[1], d[0]]
}

// ---------------------------------------------------------------------------
// On the part
// ---------------------------------------------------------------------------

/// One cut contour with its tilts.
#[derive(Clone, Debug)]
struct Ring {
    pts: Vec<P>,
    /// Per edge (point k to the next): signed tilt, degrees.
    tilt: Vec<f64>,
    /// Per edge: which element of the contour it belongs to, and whether that
    /// element is curved.
    elem: Vec<(usize, bool)>,
}

impl Ring {
    fn edge(&self, k: usize) -> (P, P) {
        (self.pts[k], self.pts[(k + 1) % self.pts.len()])
    }

    fn dir(&self, k: usize) -> P {
        let (a, b) = self.edge(k);
        unit([b[0] - a[0], b[1] - a[1]])
    }

    fn tilted(&self) -> bool {
        self.tilt.iter().any(|&t| t != 0.0)
    }

    /// How far the drawing's curves lie outside the short straights they are
    /// kept as, mm (at most a fifth: more is a shape of straights).
    fn sag(&self) -> f64 {
        let n = self.pts.len();
        let bow = |k: usize| {
            let next = (k + 1) % n;
            let smooth = self.elem[k].1 && self.elem[k].0 == self.elem[next].0;
            let turn = if smooth { dot(self.dir(k), self.dir(next)).clamp(-1.0, 1.0).acos() } else { 0.0 };
            dist(self.edge(k).0, self.edge(k).1) / 2.0 * (turn / 4.0).tan()
        };
        (0..n).map(bow).fold(0.0, f64::max).min(0.2)
    }

    /// Run the other way round.
    fn turned(mut self) -> Ring {
        let n = self.pts.len();
        self.pts.reverse();
        // New edge i runs along old edge n - 2 - i.
        let old = |i: usize| (2 * n - 2 - i) % n;
        self.tilt = (0..n).map(|i| self.tilt[old(i)]).collect();
        self.elem = (0..n).map(|i| self.elem[old(i)]).collect();
        self
    }

    /// Start at `q`, a point on edge `k`.
    fn from(mut self, k: usize, q: P) -> Ring {
        let n = self.pts.len();
        let (a, b) = self.edge(k);
        let start = if dist(q, a) < 1e-6 {
            k
        } else if dist(q, b) < 1e-6 {
            (k + 1) % n
        } else {
            self.pts.insert(k + 1, q);
            self.tilt.insert(k + 1, self.tilt[k]);
            self.elem.insert(k + 1, self.elem[k]);
            k + 1
        };
        self.pts.rotate_left(start);
        self.tilt.rotate_left(start);
        self.elem.rotate_left(start);
        self
    }
}

/// The tilt a bevel gives an edge (BEV4). A part wider on top loses material
/// at the bottom; a hole wider on top keeps some there.
fn signed(b: &Bevel, hole: bool) -> f64 {
    if (b.wider == Wider::Top) == hole { b.angle } else { -b.angle }
}

/// Where a bevel sits on a part: its cut contour (holes first, the outline
/// last), and the edge's place among the part's elements when it is one edge.
fn find(b: &Bevel, geo: &crate::nest::Geo, elements: &[crate::nest::Element]) -> Option<(usize, Option<usize>)> {
    let same = |l: f64| (l - b.length).abs() <= FOUND + l * 1e-4;
    let near = |pts: &[P]| pts.windows(2).map(|w| seg_dist(b.at, w[0], w[1])).fold(f64::MAX, f64::min);
    if b.whole {
        let rings = geo.holes.iter().chain(std::iter::once(&geo.outline));
        return rings.enumerate().find(|(_, r)| r.len() > 2 && same(perimeter(r)) && near(&closed(r)) <= FOUND).map(|(ci, _)| (ci, None));
    }
    elements.iter().enumerate().find(|(_, e)| same(e.length) && near(&e.pts) <= FOUND).map(|(k, e)| (e.contour, Some(k)))
}

fn closed(r: &[P]) -> Vec<P> {
    r.iter().chain(r.first()).copied().collect()
}

/// A part's cut contours (holes first, the outline last) with their tilts,
/// and the bevels (their places in `Part::bevels`) whose edge is no longer
/// there.
fn rings(part: &Part) -> (Vec<Ring>, Vec<usize>) {
    let geo = part.geometry();
    let elements = elements_of(&geo);
    let mut out: Vec<Ring> = geo.holes.iter().chain(std::iter::once(&geo.outline)).map(|r| Ring { pts: r.clone(), tilt: vec![0.0; r.len()], elem: vec![(0, false); r.len()] }).collect();
    // The edges each element holds, in its contour.
    let span = |e: &crate::nest::Element, n: usize, pts: &[P]| -> Vec<usize> {
        let first = pts.iter().position(|p| *p == e.pts[0]).unwrap_or(0);
        (0..e.pts.len() - 1).map(|i| (first + i) % n).collect()
    };
    for (k, e) in elements.iter().enumerate() {
        let n = out[e.contour].pts.len();
        for i in span(e, n, &geo_ring(&geo, e.contour)) {
            out[e.contour].elem[i] = (k, e.kind != ElemKind::Line);
        }
    }
    let mut lost = vec![];
    for (i, b) in part.bevels.iter().enumerate() {
        let Some((ci, edge)) = find(b, &geo, &elements) else {
            lost.push(i);
            continue;
        };
        let t = signed(b, ci < geo.holes.len());
        let r = &mut out[ci];
        for (tilt, elem) in r.tilt.iter_mut().zip(&r.elem) {
            if edge.is_none_or(|k| elem.0 == k) {
                *tilt = t;
            }
        }
    }
    // No zero-length edges: they have no direction.
    for r in &mut out {
        let mut k = 0;
        while r.pts.len() > 3 && k < r.pts.len() {
            let (a, b) = r.edge(k);
            if dist(a, b) < 1e-6 {
                r.pts.remove(k);
                r.tilt.remove(k);
                r.elem.remove(k);
            } else {
                k += 1;
            }
        }
    }
    (out, lost)
}

fn geo_ring(geo: &crate::nest::Geo, ci: usize) -> Vec<P> {
    geo.holes.get(ci).unwrap_or(&geo.outline).clone()
}

/// What a contour is called: "the outside", "hole 2".
pub fn contour_name(ci: usize, holes: usize) -> String {
    if ci >= holes { "the outside".into() } else { format!("hole {}", ci + 1) }
}

/// An edge of a part to bevel: the contour it is on (holes first, the outline
/// last), and its element, by a point near it.
#[cfg(test)]
pub fn edge_at(part: &Part, p: P, tol: f64) -> Option<(usize, usize)> {
    let elements = elements_of(&part.geometry());
    let near = |e: &crate::nest::Element| e.pts.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f64::MAX, f64::min);
    elements.iter().enumerate().map(|(k, e)| (k, e.contour, near(e))).filter(|x| x.2 <= tol).min_by(|a, b| a.2.total_cmp(&b.2)).map(|(k, ci, _)| (ci, k))
}

/// Bevel an edge (`Some(element)`) or all round contour `ci` (BEV1, BEV2).
/// What was set there before goes; angle 0 takes the bevel off. Returns what
/// was done, or why it can't be.
pub fn set(part: &mut Part, ci: usize, element: Option<usize>, angle: f64, wider: Wider) -> Result<String, String> {
    if !angle.is_finite() || !(0.0..=MAX_ANGLE).contains(&angle) {
        return Err(format!("A bevel is 0 to {MAX_ANGLE:.0}° from upright (0 takes it off)."));
    }
    let geo = part.geometry();
    let elements = elements_of(&geo);
    let holes = geo.holes.len();
    if ci > holes {
        return Err(format!("'{}' has {} to bevel: there is no contour {}.", part.name, crate::design::count(holes + 1, "cut contour"), ci + 1));
    }
    let own: Vec<usize> = (0..elements.len()).filter(|&k| elements[k].contour == ci).collect();
    let edge = match element {
        Some(k) if !own.contains(&k) => return Err(format!("That edge isn't on {}.", contour_name(ci, holes))),
        // A circle is one edge: that edge is the whole contour.
        Some(k) if own.len() > 1 => Some(k),
        _ => None,
    };
    let middle = |k: usize| elements[k].midpoint();
    let same_spot = |b: &Bevel| match (find(b, &geo, &elements), edge) {
        (Some((c, _)), None) => c == ci,
        (Some((c, Some(k))), Some(e)) => c == ci && k == e,
        _ => false,
    };
    let before = part.bevels.clone();
    let mut list: Vec<Bevel> = before.iter().filter(|b| !same_spot(b)).copied().collect();
    // One edge taken off a contour beveled all round: the others keep theirs.
    if let (Some(e), Some(at)) = (edge, list.iter().position(|b| b.whole && find(b, &geo, &elements).is_some_and(|f| f.0 == ci))) {
        let all = list.remove(at);
        let has_own = |k: usize, l: &[Bevel]| l.iter().any(|b| find(b, &geo, &elements) == Some((ci, Some(k))));
        for &k in own.iter().filter(|&&k| k != e) {
            if !has_own(k, &list) {
                list.push(Bevel { at: middle(k), length: elements[k].length, whole: false, ..all });
            }
        }
    }
    if angle >= MIN_ANGLE {
        list.push(match edge {
            Some(k) => Bevel { at: middle(k), length: elements[k].length, whole: false, angle, wider },
            None => Bevel { at: middle(own[0]), length: perimeter(&geo_ring(&geo, ci)), whole: true, angle, wider },
        });
    }
    let what = match edge {
        Some(k) => format!("{} of {} ({:.1} mm)", if elements[k].kind == ElemKind::Line { "one edge" } else { "one curve" }, contour_name(ci, holes), elements[k].length),
        None => contour_name(ci, holes),
    };
    part.bevels = list;
    Ok(if angle >= MIN_ANGLE {
        format!("{angle}° bevel on {what} of '{}', wider on the {}.", part.name, wider.label())
    } else if part.bevels == before {
        format!("There was no bevel on {what} of '{}'.", part.name)
    } else {
        format!("Bevel taken off {what} of '{}'.", part.name)
    })
}

/// What gets a bevel.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    /// These elements, by their places in `nest::elements_of`.
    Edges(Vec<usize>),
    /// All round these cut contours (holes first, the outline last); `same`:
    /// and every hole of the same shape as one of them.
    Round { contours: Vec<usize>, same: bool },
}

/// Bevel several edges or contours of a part at once (BEV1): the window's
/// Bevel panel and the agents' `bevel`. All of them or, refused, none.
pub fn apply(part: &mut Part, pick: &Pick, angle: f64, wider: Wider) -> Result<String, String> {
    let geo = part.geometry();
    let holes = geo.holes.len();
    let places: Vec<(usize, Option<usize>)> = match pick {
        Pick::Edges(list) => {
            let elements = elements_of(&geo);
            list.iter().map(|&k| elements.get(k).map(|e| (e.contour, Some(k))).ok_or_else(|| format!("'{}' has {}: there is no element {}.", part.name, crate::design::count(elements.len(), "element"), k + 1))).collect::<Result<_, _>>()?
        }
        Pick::Round { contours, same } => {
            let mut all = contours.clone();
            if *same {
                all.extend((0..holes).filter(|&j| contours.iter().any(|&k| geo.holes.get(k).is_some_and(|h| super::contours::same_points(h, &geo.holes[j], true)))));
            }
            all.sort_unstable();
            all.dedup();
            all.into_iter().map(|ci| (ci, None)).collect()
        }
    };
    if places.is_empty() {
        return Err("Name the edges or contours to bevel.".into());
    }
    let mut next = part.clone();
    let mut said = String::new();
    for &(ci, edge) in &places {
        said = set(&mut next, ci, edge, angle, wider)?;
    }
    part.bevels = next.bevels;
    if places.len() == 1 {
        return Ok(said);
    }
    let what = match pick {
        Pick::Edges(_) => crate::design::count(places.len(), "edge"),
        Pick::Round { .. } if places.iter().all(|p| p.0 < holes) => crate::design::count(places.len(), "hole"),
        Pick::Round { .. } => crate::design::count(places.len(), "contour"),
    };
    Ok(if angle >= MIN_ANGLE { format!("{angle}° bevel on {what} of '{}', wider on the {}.", part.name, wider.label()) } else { format!("Bevels taken off {what} of '{}'.", part.name) })
}

/// What is wrong with a part's bevels on the job's machine, thickness and
/// kerf, planned on its own: (cut contour, or None for a lost bevel; why).
pub fn problems(part: &Part, spec: &SheetSpec) -> Vec<(Option<usize>, String)> {
    if part.bevels.is_empty() {
        return vec![];
    }
    let holes = part.geometry().holes.len();
    let plan = crate::cnc::plan_part(std::slice::from_ref(part), 0, spec);
    let mut out: Vec<_> = plan.bevel_issues.iter().map(|(_, ci, why)| (Some(*ci), format!("the bevel on {}: {why}", contour_name(*ci, holes)))).collect();
    out.extend(lost_text(part).map(|t| (None, t)));
    out
}

/// Settings a beveled part has that its beveled contours don't take (BEV13);
/// None when there are none.
pub fn left_out(part: &Part) -> Option<String> {
    let t = part.tech.as_ref().filter(|_| !part.bevels.is_empty())?;
    let joints = t.micro_joints > 0 || t.joint_every > 0.0 || t.joint_picks.iter().any(Option::is_some) || t.joint_features.iter().any(Option::is_some);
    let what: Vec<&str> = [(joints, "micro-joints"), (t.loops, "corner loops"), (t.shred.any(), "shred lines")].iter().filter(|x| x.0).map(|x| x.1).collect();
    (!what.is_empty()).then(|| format!("Beveled contours are cut without {}.", what.join(", ")))
}

/// The bevel on each element of a part (`nest::elements_of`'s order): angle
/// and wider face; None where the edge is upright.
pub fn by_element(part: &Part) -> Vec<Option<(f64, Wider)>> {
    let geo = part.geometry();
    let elements = elements_of(&geo);
    let mut out = vec![None; elements.len()];
    for b in &part.bevels {
        if let Some((ci, edge)) = find(b, &geo, &elements) {
            for (k, e) in elements.iter().enumerate() {
                if e.contour == ci && edge.is_none_or(|x| x == k) {
                    out[k] = Some((b.angle, b.wider));
                }
            }
        }
    }
    out
}

/// How many of a part's bevels no longer sit on an edge of its drawing.
pub fn lost(part: &Part) -> usize {
    if part.bevels.is_empty() { 0 } else { rings(part).1.len() }
}

/// What to do about the bevels whose edge is gone; None when all have one.
pub fn lost_text(part: &Part) -> Option<String> {
    let n = lost(part);
    (n > 0).then(|| format!("{} no longer on an edge of the drawing: set it again, or take it off (Bevel → Remove lost bevels)", if n == 1 { "a bevel is".to_string() } else { format!("{n} bevels are") }))
}

/// Keep a part's bevels where they were through an edit of its drawing (BEV1).
/// `moved`: the cut contour a contour of `old` is now, and where a point of it
/// went; None when it is gone. All round a contour stays all round it. An edge
/// keeps its bevel while it is as long as it was; `resized`: whatever its
/// length is now.
pub fn follow(old: &Part, new: &mut Part, resized: bool, moved: impl Fn(usize, P) -> Option<(usize, P)>) {
    if old.bevels.is_empty() {
        return;
    }
    let (was, now) = (old.geometry(), new.geometry());
    let (before, after) = (elements_of(&was), elements_of(&now));
    let near = |e: &crate::nest::Element, p: P| e.pts.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f64::MAX, f64::min);
    let one = |b: &Bevel| {
        let (ci, edge) = find(b, &was, &before)?;
        let (ci, at) = moved(ci, b.at)?;
        let mut on = after.iter().filter(|e| e.contour == ci);
        Some(match edge {
            None => Bevel { at: on.next()?.midpoint(), length: perimeter(&geo_ring(&now, ci)), ..*b },
            Some(_) if resized => {
                let e = on.min_by(|x, y| near(x, at).total_cmp(&near(y, at))).filter(|e| near(e, at) <= 2.0 * FOUND)?;
                Bevel { at: e.midpoint(), length: e.length, ..*b }
            }
            Some(_) => Bevel { at, ..*b },
        })
    };
    new.bevels = old.bevels.iter().map(|b| one(b).unwrap_or(*b)).collect();
}

/// Take off the bevels whose edge is gone; how many there were.
pub fn drop_lost(part: &mut Part) -> usize {
    let gone = if part.bevels.is_empty() { vec![] } else { rings(part).1 };
    let mut k = 0;
    part.bevels.retain(|_| {
        k += 1;
        !gone.contains(&(k - 1))
    });
    gone.len()
}

// ---------------------------------------------------------------------------
// Through the plate
// ---------------------------------------------------------------------------

/// Why a contour can't be beveled as asked.
#[derive(Clone, Debug, PartialEq)]
enum Fault {
    /// The bevel stops where the contour runs smoothly on.
    Smooth(P),
    /// The head would lean this far at a corner, over this limit.
    Steep(P, f64, f64),
    /// An inside corner tighter than the bevel's reach.
    Tight(P, f64),
    /// The hole is closed before the bottom: how wide it must be.
    Closes(f64),
    /// The part is gone before the bottom.
    Gone(P),
}

impl Fault {
    fn text(&self) -> String {
        let at = |p: &P| format!("{:.1}, {:.1}", p[0], p[1]);
        match self {
            Fault::Smooth(p) => format!("the bevel stops at {}, where the edge runs smoothly on: bevel the edge next to it too, or the whole contour", at(p)),
            Fault::Steep(p, lean, max) => format!("the head would lean {lean:.0}° at the corner at {}, and it leans {max:.0}° at most: use a smaller angle, or bevel one of the two edges", at(p)),
            Fault::Tight(p, r) => format!("the inside corner at {} is too tight: with this angle and thickness it needs a radius of at least {r:.1} mm", at(p)),
            Fault::Closes(d) => format!("the hole closes before the bottom of the sheet: with this angle and thickness it must be wider than {d:.1} mm"),
            Fault::Gone(p) => format!("the bevels meet before the bottom of the sheet near {}: use a smaller angle, or bevel one side", at(p)),
        }
    }
}

/// How far the jet moves sideways per mm of depth at each corner (BEV6): the
/// cuts of the two edges meet in a line, and the head leans along it.
fn heads(r: &Ring, max: f64) -> Result<Vec<P>, Fault> {
    let n = r.pts.len();
    let reach = |t: f64| t.to_radians().tan();
    (0..n)
        .map(|k| {
            let j = (k + n - 1) % n;
            let (ta, tb) = (r.tilt[j], r.tilt[k]);
            if ta == 0.0 && tb == 0.0 {
                return Ok([0.0, 0.0]);
            }
            let (na, nb) = (left(r.dir(j)), left(r.dir(k)));
            let h = if ta == tb {
                let half = ((1.0 + dot(na, nb)) / 2.0).max(0.0).sqrt();
                if half < 1e-6 {
                    return Err(Fault::Steep(r.pts[k], 90.0, max));
                }
                along([0.0, 0.0], unit([na[0] + nb[0], na[1] + nb[1]]), reach(ta) / half)
            } else {
                let det = cross(na, nb);
                if det.abs() < 0.02 {
                    return Err(Fault::Smooth(r.pts[k]));
                }
                let (a, b) = (reach(ta), reach(tb));
                [(a * nb[1] - b * na[1]) / det, (na[0] * b - nb[0] * a) / det]
            };
            let lean = h[0].hypot(h[1]).atan().to_degrees();
            if lean > max + 0.05 {
                let turn = dot(na, nb).clamp(-1.0, 1.0).acos().to_degrees();
                return Err(if turn < crate::nest::ELEMENT_CORNER_DEG && ta != tb { Fault::Smooth(r.pts[k]) } else { Fault::Steep(r.pts[k], lean, max) });
            }
            Ok(h)
        })
        .collect()
}

/// The contour as it comes out `z` mm down (BEV8). A small outside round
/// runs out into a sharp corner on the way down; an inside one tighter than
/// the bevel reaches can't be cut without cutting into the part.
fn below(r: &Ring, heads: &[P], z: f64) -> Result<Vec<P>, Fault> {
    let n = r.pts.len();
    struct Edge {
        /// Its place on the contour, a point on it down there, its direction.
        k: usize,
        on: P,
        dir: P,
    }
    let mut edges: Vec<Edge> = (0..n).map(|k| Edge { k, on: along(r.pts[k], heads[k], z), dir: r.dir(k) }).collect();
    let deepest = r.tilt.iter().fold(0.0f64, |m, t| t.abs().max(m));
    let reach = z * deepest.to_radians().tan();
    loop {
        let m = edges.len();
        if m < 3 {
            return Err(Fault::Gone(r.pts[edges.first().map_or(0, |e| e.k)]));
        }
        // Where edge i starts: the corner it shares with the one before.
        let mut starts = Vec::with_capacity(m);
        for i in 0..m {
            let (a, b) = (&edges[(i + m - 1) % m], &edges[i]);
            starts.push(if (a.k + 1) % n == b.k {
                along(r.pts[b.k], heads[b.k], z)
            } else {
                let det = cross(a.dir, b.dir);
                if det > -1e-6 {
                    return Err(Fault::Gone(r.pts[b.k]));
                }
                let t = cross([b.on[0] - a.on[0], b.on[1] - a.on[1]], b.dir) / det;
                along(a.on, a.dir, t)
            });
        }
        let back: Vec<bool> = (0..m).map(|i| dot([starts[(i + 1) % m][0] - starts[i][0], starts[(i + 1) % m][1] - starts[i][1]], edges[i].dir) < -1e-7).collect();
        if !back.contains(&true) {
            return Ok(starts);
        }
        // A left turn is an inside corner of the part.
        let inside = |i: usize| cross(edges[(i + m - 1) % m].dir, edges[i].dir) > 1e-9;
        if !back.contains(&false) {
            return Err(if (0..m).any(inside) { Fault::Closes(2.0 * reach) } else { Fault::Gone(r.pts[edges[0].k]) });
        }
        if let Some(i) = (0..m).find(|&i| back[i] && (inside(i) || inside((i + 1) % m))) {
            return Err(Fault::Tight(r.pts[edges[i].k], reach));
        }
        let mut k = 0;
        edges.retain(|_| {
            k += 1;
            !back[k - 1]
        });
    }
}

/// A contour through the plate: its shape at each of `DEPTHS`.
fn through(r: &Ring, thickness: f64, max: f64) -> Result<Vec<Vec<P>>, Fault> {
    let h = heads(r, max)?;
    // The bottom first: what is wrong there is said for the whole thickness.
    let mut levels: Vec<Vec<P>> = DEPTHS.iter().rev().map(|d| if *d == 0.0 { Ok(r.pts.clone()) } else { below(r, &h, thickness * d) }).collect::<Result<_, _>>()?;
    levels.reverse();
    let bottom = &levels[DEPTHS.len() - 1];
    if crate::drawing::crosses_itself(bottom) || (crate::kerf::signed_area2(bottom) > 0.0) != (crate::kerf::signed_area2(&r.pts) > 0.0) {
        return Err(Fault::Gone(r.pts[0]));
    }
    Ok(levels)
}

/// The bottom face of each of a part's cut contours that is beveled (holes
/// first, the outline last): the contour there, or why it can't be cut.
pub fn bottoms(part: &Part, thickness: f64) -> Vec<Option<Result<Vec<P>, String>>> {
    if part.bevels.is_empty() {
        return vec![];
    }
    let (list, _) = rings(part);
    let last = list.len() - 1;
    list.into_iter()
        .enumerate()
        .map(|(ci, r)| {
            r.tilted().then(|| {
                let r = part_on_right(r, ci < last);
                through(&r, thickness, MAX_ANGLE).map(|mut l| l.pop().unwrap_or_default()).map_err(|f| f.text())
            })
        })
        .collect()
}

/// BEV5: outsides clockwise, holes anticlockwise.
fn part_on_right(r: Ring, hole: bool) -> Ring {
    if (crate::kerf::signed_area2(&r.pts) > 0.0) == hole { r } else { r.turned() }
}

// ---------------------------------------------------------------------------
// On the sheet
// ---------------------------------------------------------------------------

/// Half the width of the cut on a machine, mm: its own, else a waterjet's.
pub fn jet(mt: &crate::ct1::MachineTech) -> f64 {
    if mt.cutter_radius.is_some_and(|r| r > 0.0) { crate::kerf::cutter_radius(mt) } else { JET }
}

/// A contour of a placed part, at each depth (one entry: upright all round).
struct Wall {
    levels: Vec<Vec<P>>,
    boxed: [f64; 4],
    /// How far its curves lie outside the short straights they are drawn with.
    sag: f64,
}

impl Wall {
    fn new(levels: Vec<Vec<P>>) -> Wall {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for l in &levels {
            let q = bbox_of(l);
            b = [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[2]), b[3].max(q[3])];
        }
        Wall { levels, boxed: b, sag: 0.0 }
    }

    fn at(&self, level: usize) -> &[P] {
        self.levels.get(level).unwrap_or(&self.levels[0])
    }

    /// Is `q` within `d` of the contour at `level`?
    fn near(&self, q: P, level: usize, d: f64) -> bool {
        let b = self.boxed;
        if q[0] < b[0] - d || q[0] > b[2] + d || q[1] < b[1] - d || q[1] > b[3] + d {
            return false;
        }
        let pts = self.at(level);
        (0..pts.len()).any(|k| seg_dist(q, pts[k], pts[(k + 1) % pts.len()]) < d)
    }

    fn holds(&self, q: P, level: usize) -> bool {
        let b = self.boxed;
        q[0] > b[0] && q[0] < b[2] && q[1] > b[1] && q[1] < b[3] && point_in_poly(self.at(level), q)
    }
}

/// Every part of a sheet as the bevels leave it, to plan the beveled
/// contours among them.
pub struct SheetBevels {
    /// Per placed part, per contour (holes first, the outline last).
    walls: Vec<Vec<Wall>>,
    /// The beveled ones as they are cut, or why they can't be.
    cut: std::collections::HashMap<(usize, usize), (Ring, Option<String>)>,
    size: [f64; 2],
    thickness: f64,
    /// Half the width of the jet's cut, mm.
    jet: f64,
}

/// A beveled contour ready to cut.
pub struct Cut {
    pub pts: Vec<P>,
    pub tilt: Tilt,
    pub lead_in: Vec<P>,
    pub lead_out: Vec<P>,
    pub overlap: f64,
    /// Why it can't be cut as it is; the sheet's program is then refused.
    pub issue: Option<String>,
}

/// One way to come in to a contour and leave it (BEV7).
#[derive(Clone, Copy, Debug)]
struct Shape {
    /// Radius of the arc along which the tilted jet meets the contour, and
    /// how far round it the jet is at the bevel's angle (radians).
    arc: f64,
    sweep: f64,
    lean: Lean,
    /// The upright straight the pierce is at the end of, mm.
    upright: f64,
}

/// Where the head leans from upright to the bevel's angle.
#[derive(Clone, Copy, Debug)]
enum Lean {
    /// Nowhere: the start is upright.
    No,
    /// Along a straight this long.
    Straight(f64),
    /// Further round the arc, by this many radians: in a hole there is no
    /// room for a straight.
    Round(f64),
}

/// The lead shapes to try for a tilt, roomiest first.
fn shapes(tilt: f64, thickness: f64, jet: f64) -> Vec<Shape> {
    let reach = thickness * tilt.abs().to_radians().tan();
    // Leaning over the scrap, the jet's bottom runs on a smaller arc: that
    // must not turn inside out.
    let arcs: Vec<f64> = if tilt > 0.0 { vec![(reach + jet) * 1.3 + 0.5, reach + jet + 0.2] } else { vec![(reach * 0.7).max(4.0 * jet).max(3.0), (2.0 * jet).max(1.5)] };
    let round = |deg: f64| Lean::Round(deg.to_radians());
    let leans = if tilt == 0.0 {
        vec![Lean::No]
    } else if tilt > 0.0 {
        vec![Lean::Straight(LEANING), Lean::Straight(reach.max(LEANING)), round(60.0), round(90.0)]
    } else {
        vec![Lean::Straight(LEANING), round(60.0)]
    };
    let mut out = vec![];
    for upright in UPRIGHT {
        for &lean in &leans {
            for &arc in &arcs {
                for sweep in [90.0f64, 60.0, 45.0] {
                    out.push(Shape { arc, sweep: sweep.to_radians(), lean, upright });
                }
            }
        }
    }
    out
}

/// A lead-in or lead-out: its points, with the tilt and the direction of
/// travel at each (on an arc the arc's own, not its short straights').
struct Lead {
    pts: Vec<P>,
    tilts: Vec<f64>,
    dirs: Vec<P>,
}

impl Shape {
    /// The lead-in to `s`, where the cut runs on along `d`; `out` gives the
    /// lead-out from there instead.
    fn path(&self, s: P, d: P, tilt: f64, out: bool) -> Lead {
        let n = left(d);
        // Backwards along the lead-in is forwards along the lead-out.
        let way = if out { d } else { [-d[0], -d[1]] };
        let centre = along(s, n, self.arc);
        let on = |a: f64| along(along(centre, n, -self.arc * a.cos()), way, self.arc * a.sin());
        // Away from the contour along the lead, `a` round the arc.
        let away = |a: f64| [way[0] * a.cos() + n[0] * a.sin(), way[1] * a.cos() + n[1] * a.sin()];
        let steps = |a: f64| (a.to_degrees() / 3.0).ceil().max(2.0) as usize;
        let (mut pts, mut tilts, mut dirs) = (vec![s], vec![tilt], vec![away(0.0)]);
        let mut round = |from: f64, by: f64, end: f64| {
            let m = steps(by);
            for k in 1..=m {
                let f = k as f64 / m as f64;
                pts.push(on(from + by * f));
                dirs.push(away(from + by * f));
                tilts.push(tilt + (end - tilt) * f);
            }
        };
        round(0.0, self.sweep, tilt);
        let mut turned = self.sweep;
        if let Lean::Round(by) = self.lean {
            round(self.sweep, by, 0.0);
            turned += by;
        }
        let off = away(turned);
        let mut far = on(turned);
        // The lead-out ends once the head is upright again.
        let upright = if out && tilt != 0.0 { 0.0 } else { self.upright };
        for len in [if let Lean::Straight(l) = self.lean { l } else { 0.0 }, upright] {
            if len > 0.0 {
                far = along(far, off, len);
                pts.push(far);
                tilts.push(0.0);
                dirs.push(off);
            }
        }
        if !out {
            pts.reverse();
            tilts.reverse();
            dirs.reverse();
            dirs.iter_mut().for_each(|d| *d = [-d[0], -d[1]]);
        }
        Lead { pts, tilts, dirs }
    }
}

impl SheetBevels {
    /// None when no part on the sheet is beveled. `max`: how far the
    /// machine's head leans, 0 when it doesn't tilt.
    pub fn new(parts: &[Part], placed: &[Placed], spec: &SheetSpec, jet: f64, max: f64) -> Option<SheetBevels> {
        if !placed.iter().any(|pl| !parts[pl.part].bevels.is_empty()) {
            return None;
        }
        let drawn: Vec<Vec<Ring>> = parts.iter().map(|p| if p.bevels.is_empty() { vec![] } else { rings(p).0 }).collect();
        let lean = if max > 0.0 { max } else { HEAD_LEAN };
        let mut cut = std::collections::HashMap::new();
        let mut walls = vec![];
        for (i, pl) in placed.iter().enumerate() {
            let own = &drawn[pl.part];
            if own.is_empty() {
                walls.push(crate::cnc::sheet_contours(&parts[pl.part], pl).into_iter().map(|c| Wall::new(vec![c.0])).collect());
                continue;
            }
            let last = own.len() - 1;
            let mut mine = vec![];
            for (ci, r) in own.iter().enumerate() {
                let mut r = r.clone();
                r.pts.iter_mut().for_each(|p| *p = pl.map(*p));
                if !r.tilted() {
                    mine.push(Wall::new(vec![r.pts]));
                    continue;
                }
                let r = part_on_right(r, ci < last);
                let steepest = r.tilt.iter().fold(0.0f64, |m, t| t.abs().max(m));
                let (levels, issue) = match through(&r, spec.thickness, lean) {
                    // BEV3: said before anything else: nothing here can be cut.
                    _ if max <= 0.0 => (vec![r.pts.clone()], Some("this machine's head doesn't tilt: pick a machine that tilts, or switch its tilting head on in Settings → Machines".to_string())),
                    _ if steepest > max + 1e-9 => (vec![r.pts.clone()], Some(format!("{steepest}° is more than this machine's head tilts ({max}°, Settings → Machines)"))),
                    // BEV12: the bevel would end up on the other face.
                    _ if pl.mirror => (vec![r.pts.clone()], Some("a beveled part can't be cut mirrored, its bevel would be on the wrong face: turn the mirrored copy round, or draw a mirrored part".to_string())),
                    Ok(l) => (l, None),
                    Err(f) => (vec![r.pts.clone()], Some(f.text())),
                };
                mine.push(Wall { sag: r.sag(), ..Wall::new(levels) });
                cut.insert((i, ci), (r, issue));
            }
            walls.push(mine);
        }
        Some(SheetBevels { walls, cut, size: [spec.w, spec.h], thickness: spec.thickness, jet })
    }

    /// Is contour `ci` of placed part `i` beveled?
    pub fn has(&self, i: usize, ci: usize) -> bool {
        self.cut.contains_key(&(i, ci))
    }

    fn is_hole(&self, i: usize, ci: usize) -> bool {
        ci + 1 < self.walls[i].len()
    }

    /// BEV10: what the tilted cut would run into below the surface.
    fn runs_into(&self, i: usize, ci: usize) -> Option<String> {
        let own = &self.walls[i][ci];
        let kerf = 2.0 * self.jet;
        let bottom = DEPTHS.len() - 1;
        let [w, h] = self.size;
        if w > 0.0 && h > 0.0 && !self.is_hole(i, ci) && own.at(bottom).iter().any(|p| p[0] < -0.01 || p[1] < -0.01 || p[0] > w + 0.01 || p[1] > h + 0.01) {
            return Some("its wider bottom face runs off the sheet: move the part further from the sheet's edge".into());
        }
        let far = |a: &[f64; 4], b: &[f64; 4]| a[0] > b[2] + kerf || b[0] > a[2] + kerf || a[1] > b[3] + kerf || b[1] > a[3] + kerf;
        for (j, walls) in self.walls.iter().enumerate() {
            for (cj, other) in walls.iter().enumerate() {
                if (j == i && cj == ci) || far(&own.boxed, &other.boxed) {
                    continue;
                }
                // Which holds which must be the same on both faces.
                let inside = |a: &Wall, b: &Wall, l: usize| point_in_poly(b.at(l), a.at(l)[0]);
                let swapped = inside(own, other, 0) != inside(own, other, bottom) || inside(other, own, 0) != inside(other, own, bottom);
                if swapped || (0..DEPTHS.len()).any(|l| crate::nest::contours_within(own.at(l), other.at(l), kerf - GRAZE)) {
                    return Some(if j == i {
                        format!("it would cut into {} of the same part below the surface: use a smaller angle, or lean it the other way", contour_name(cj, walls.len() - 1))
                    } else {
                        format!("below the surface it comes closer than the width of the cut ({kerf:.1} mm) to part #{}: move the parts apart, or nest again", j + 1)
                    });
                }
            }
        }
        None
    }

    /// BEV9: does the jet stay in the scrap all the way down along a lead of
    /// contour `ci` of placed part `i`?
    fn clear(&self, i: usize, ci: usize, lead: &Lead) -> bool {
        let Lead { pts, tilts, dirs } = lead;
        let [w, h] = self.size;
        let hole = self.is_hole(i, ci);
        let keep = self.jet - GRAZE;
        for k in 0..pts.len().saturating_sub(1) {
            let (a, b) = (pts[k], pts[k + 1]);
            let steps = dist(a, b).ceil().max(1.0) as usize;
            for s in 0..=steps {
                let f = s as f64 / steps as f64;
                let n = left(unit([dirs[k][0] + (dirs[k + 1][0] - dirs[k][0]) * f, dirs[k][1] + (dirs[k + 1][1] - dirs[k][1]) * f]));
                let p = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
                if w > 0.0 && h > 0.0 && (p[0] < 0.0 || p[1] < 0.0 || p[0] > w || p[1] > h) {
                    return false;
                }
                let reach = self.thickness * (tilts[k] + (tilts[k + 1] - tilts[k]) * f).to_radians().tan();
                for (d, depth) in DEPTHS.iter().enumerate() {
                    // The path is the jet's right side; its middle is half a
                    // cut's width to the left.
                    let q = along(p, n, self.jet + reach * depth);
                    for (j, walls) in self.walls.iter().enumerate() {
                        if walls.iter().enumerate().any(|(c, x)| x.near(q, d, if (j, c) == (i, ci) { keep - x.sag } else { keep })) {
                            return false;
                        }
                        let outline = &walls[walls.len() - 1];
                        if j == i && hole {
                            if !walls[ci].holds(q, d) {
                                return false;
                            }
                        } else if outline.holds(q, d) && !walls[..walls.len() - 1].iter().any(|x| x.holds(q, d)) {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    /// Where a contour may start (BEV7): on a pick by hand the nearest place
    /// to it, else the middle of its longest upright edge, then of its
    /// longest beveled one. As (edge, point).
    fn places(&self, r: &Ring, pick: Option<P>) -> Vec<(usize, P)> {
        let n = r.pts.len();
        let len = |k: usize| dist(r.edge(k).0, r.edge(k).1);
        // Each element's edges in order (one running over the first point is
        // put back together).
        let first = (0..n).find(|&k| r.elem[k].0 != r.elem[(k + n - 1) % n].0).unwrap_or(0);
        let mut elems: Vec<Vec<usize>> = vec![];
        for i in 0..n {
            let k = (first + i) % n;
            match elems.last_mut() {
                Some(e) if r.elem[e[0]].0 == r.elem[k].0 => e.push(k),
                _ => elems.push(vec![k]),
            }
        }
        let length = |e: &[usize]| e.iter().map(|&k| len(k)).sum::<f64>();
        elems.sort_by(|a, b| (r.tilt[a[0]] != 0.0).cmp(&(r.tilt[b[0]] != 0.0)).then(length(b).total_cmp(&length(a))));
        let mut out = vec![];
        for e in &elems {
            let total = length(e);
            let round = elems.len() == 1;
            let at: &[f64] = if round { &[0.0, 0.5, 0.25, 0.75, 0.125, 0.625, 0.375, 0.875] } else { &[0.5, 0.35, 0.65, 0.2, 0.8] };
            for f in at {
                let mut left = total * f;
                for &k in e {
                    if left <= len(k) {
                        let (a, b) = r.edge(k);
                        // On a curve only its own points lie on it.
                        let t = if r.elem[k].1 { (left / len(k)).round() } else { left / len(k) };
                        out.push((k, [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]));
                        break;
                    }
                    left -= len(k);
                }
            }
        }
        if let Some(p) = pick {
            let (k, q, _) = crate::cnc::project_on(&r.pts, p);
            let (a, b) = r.edge(k);
            let q = if !r.elem[k].1 { q } else if dist(p, a) < dist(p, b) { a } else { b };
            // Not on the end of an edge: the tilt may change there.
            let corner = |at: usize| r.elem[at % n].0 != r.elem[(at + n - 1) % n].0;
            if !(corner(k) && dist(q, a) < 1.0 || corner(k + 1) && dist(q, b) < 1.0) {
                out.push((k, q));
            }
            out.sort_by(|x, y| dist(x.1, p).total_cmp(&dist(y.1, p)));
        }
        out
    }

    /// Plan beveled contour `ci` of placed part `i`: which way round, where it
    /// starts, its leads, and what is wrong with it. `pick`: a start placed by
    /// hand; `overlap`: how far the technology runs on past the start.
    pub fn plan(&self, i: usize, ci: usize, pick: Option<P>, overlap: f64) -> Option<Cut> {
        let (ring, issue) = self.cut.get(&(i, ci))?;
        let bottom = self.walls[i][ci].at(DEPTHS.len() - 1).to_vec();
        let bare = |issue: String| Cut { pts: ring.pts.clone(), tilt: Tilt { edges: ring.tilt.clone(), bottom: bottom.clone(), ..Default::default() }, lead_in: vec![], lead_out: vec![], overlap: 0.0, issue: Some(issue) };
        if let Some(why) = issue.clone().or_else(|| self.runs_into(i, ci)) {
            return Some(bare(why));
        }
        for (k, q) in self.places(ring, pick) {
            let r = ring.clone().from(k, q);
            let n = r.pts.len();
            let tilt = r.tilt[0];
            // A smooth join halves the turn between two short straights.
            let tangent = |before: P, after: P| if dot(before, after) > 0.9 { unit([before[0] + after[0], before[1] + after[1]]) } else { after };
            let here = if r.elem[0].0 == r.elem[n - 1].0 { tangent(r.dir(n - 1), r.dir(0)) } else { r.dir(0) };
            // It runs on past its start only along the edge it starts on.
            let mut room = 0.0;
            for k in 0..n {
                if r.elem[k].0 != r.elem[0].0 {
                    break;
                }
                room += dist(r.edge(k).0, r.edge(k).1);
            }
            let over = overlap.clamp(0.0, (room - 1.0).max(0.0) / 2.0);
            let run = crate::cnc::overlap_run(&r.pts, over);
            let end = run.last().copied().unwrap_or(r.pts[0]);
            // On a curve it leaves along the curve, not along the short
            // straight it is on.
            let leaving = match run.len() {
                0 => here,
                m => {
                    let k = (m - 1) % n;
                    let (a, b) = r.edge(k);
                    let f = (dist(a, end) / dist(a, b).max(1e-9)).clamp(0.0, 1.0);
                    let at = |j: usize| if r.elem[j % n].0 == r.elem[(j + n - 1) % n].0 { tangent(r.dir((j + n - 1) % n), r.dir(j % n)) } else { r.dir(k) };
                    let (p, q) = (at(k), at(k + 1));
                    unit([p[0] + (q[0] - p[0]) * f, p[1] + (q[1] - p[1]) * f])
                }
            };
            let all = shapes(tilt, self.thickness, self.jet);
            let Some(lead_in) = all.iter().map(|s| s.path(r.pts[0], here, tilt, false)).find(|p| self.clear(i, ci, p)) else { continue };
            let Some(lead_out) = all.iter().map(|s| s.path(end, leaving, tilt, true)).find(|p| self.clear(i, ci, p)) else { continue };
            return Some(Cut { pts: r.pts, tilt: Tilt { edges: r.tilt, lead_in: lead_in.tilts, lead_out: lead_out.tilts, bottom }, lead_in: lead_in.pts, lead_out: lead_out.pts, overlap: over, issue: None });
        }
        Some(bare(if self.is_hole(i, ci) {
            "there is no room in the hole to pierce and lean the head: it needs a bigger hole or a smaller angle".into()
        } else {
            "there is no room beside the part to pierce and lean the head: move the parts apart, or nest again".into()
        }))
    }
}

// ---------------------------------------------------------------------------
// Nesting
// ---------------------------------------------------------------------------

/// How far beyond the drawing a part's bottom face reaches, mm.
pub fn outreach(part: &Part, thickness: f64) -> f64 {
    if part.bevels.is_empty() {
        return 0.0;
    }
    let most = rings(part).0.iter().flat_map(|r| r.tilt.iter().copied()).fold(0.0f64, f64::max);
    thickness * most.to_radians().tan()
}

/// The room a beveled outside needs beside it for its leads, mm: the least
/// that a long straight edge at each of its tilts takes.
fn lead_room(part: &Part, thickness: f64, jet: f64) -> f64 {
    let (list, _) = rings(part);
    let Some(outline) = list.last().filter(|r| r.tilted()) else { return 0.0 };
    let mut tilts = outline.tilt.clone();
    tilts.sort_by(f64::total_cmp);
    tilts.dedup();
    let room = |t: f64| {
        let r = Ring { pts: vec![[-1e3, 0.0], [1e3, 0.0], [1e3, -1e3], [-1e3, -1e3]], tilt: vec![t; 4], elem: vec![(0, false), (1, false), (2, false), (3, false)] };
        let Ok(levels) = through(&r, thickness, 89.0) else { return 0.0 };
        let s = SheetBevels { walls: vec![vec![Wall::new(levels)]], cut: Default::default(), size: [0.0, 0.0], thickness, jet };
        shapes(t, thickness, jet)
            .iter()
            .map(|x| x.path([0.0, 0.0], [1.0, 0.0], t, false))
            .filter(|p| s.clear(0, 0, p))
            .map(|p| p.pts.iter().fold(0.0f64, |m, q| m.max(q[1])) + 2.0 * jet)
            .fold(f64::MAX, f64::min)
    };
    tilts.into_iter().map(room).fold(f64::MAX, f64::min).min(1e3)
}

/// BEV11: the settings a job with beveled parts is nested with. The parts keep
/// far enough apart for their wider bottom faces, the cut between them and
/// the leads of the beveled outsides, and that much from the sheet's edge.
pub fn nest_spec<'a>(parts: &[Part], spec: &'a SheetSpec) -> Cow<'a, SheetSpec> {
    let beveled: Vec<&Part> = parts.iter().filter(|p| p.qty > 0 && !p.bevels.is_empty()).collect();
    if beveled.is_empty() {
        return Cow::Borrowed(spec);
    }
    let kerf = 2.0 * jet(&crate::ct1::for_spec(spec));
    let out = beveled.iter().map(|p| outreach(p, spec.thickness)).fold(0.0f64, f64::max);
    let leads = beveled.iter().map(|p| lead_room(p, spec.thickness, kerf / 2.0)).fold(0.0f64, f64::max);
    // To a tenth up, so the message and the nest agree.
    let up = |v: f64| (v * 10.0).ceil() / 10.0;
    let gap = up((2.0 * out + kerf).max(if leads > 0.0 { leads + out + GRAZE } else { 0.0 }));
    Cow::Owned(SheetSpec { gap: spec.gap.max(gap), margin: spec.margin.max(up(out)), ..spec.clone() })
}

/// "Parts are nested 14.2 mm apart to leave room for the bevels", when the
/// job's own part gap is less; None when it is enough.
pub fn nest_note(parts: &[Part], spec: &SheetSpec) -> Option<String> {
    let s = nest_spec(parts, spec);
    (s.gap > spec.gap + 1e-9).then(|| format!("Parts are nested {:.1} mm apart to leave room for the bevels (the part gap is {} mm).", s.gap, spec.gap))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nest::{oriented, Shape};

    /// A waterjet whose head tilts, with a 1 mm wide cut.
    fn waterjet(tilt: f64) {
        crate::ct1::set_thread_active(Some(crate::ct1::MachineTech { head_tilt: tilt, cutter_radius: Some(0.5), ..Default::default() }));
    }

    fn part(shape: Shape, w: f64, h: f64) -> Part {
        Part { name: "DEMO-001".into(), shape, w, h, qty: 1, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }
    }

    fn drawn(outline: Vec<P>, holes: Vec<Vec<P>>) -> Part {
        let ring = |pts: Vec<P>| crate::dxf::Contour { pts, closed: true, state: crate::dxf::ContourState::Cut, quality: None };
        let contours = holes.iter().cloned().chain([outline.clone()]).map(ring).collect();
        let b = bbox_of(&outline);
        let geo = crate::dxf::CustomGeo { outline, holes, w: b[2], h: b[3], contours, ..Default::default() };
        Part::from_geo("DEMO-002".into(), geo, 1, 0)
    }

    fn sheet(thickness: f64) -> SheetSpec {
        SheetSpec { w: 1000.0, h: 600.0, margin: 10.0, gap: 5.0, thickness, ..Default::default() }
    }

    fn put(p: &Part, x: f64, y: f64) -> Placed {
        Placed { x, y, ..oriented(p, 0, 0.0, false) }
    }

    fn size(pts: &[P]) -> [f64; 2] {
        let b = bbox_of(pts);
        [b[2] - b[0], b[3] - b[1]]
    }

    /// The jet along one contour from its pierce to its end: points a short
    /// way apart, with the direction there (between two straights of a
    /// curve, half way) and the tilt.
    fn whole_path(c: &crate::cnc::Contour) -> Vec<(P, P, f64)> {
        let t = c.tilt.as_ref().unwrap();
        let mut out = vec![];
        let mut walk = |pts: &[P], tilt: &dyn Fn(usize) -> [f64; 2], round: bool| {
            let m = if round { pts.len() } else { pts.len() - 1 };
            let dir = |k: usize| { let (a, b) = (pts[k % pts.len()], pts[(k + 1) % pts.len()]); unit([b[0] - a[0], b[1] - a[1]]) };
            let curve = |k: usize, j: usize| if dot(dir(k), dir(j)) > 0.99 { unit([dir(k)[0] + dir(j)[0], dir(k)[1] + dir(j)[1]]) } else { dir(k) };
            for k in 0..m {
                let before = if k > 0 { curve(k, k - 1) } else if round { curve(0, m - 1) } else { dir(0) };
                let after = if k + 1 < m { curve(k, k + 1) } else if round { curve(k, 0) } else { dir(k) };
                let (a, b, [t0, t1]) = (pts[k], pts[(k + 1) % pts.len()], tilt(k));
                for s in 0..=10 {
                    let f = s as f64 / 10.0;
                    out.push((along(a, [b[0] - a[0], b[1] - a[1]], f), unit(along(before, [after[0] - before[0], after[1] - before[1]], f)), t0 + (t1 - t0) * f));
                }
            }
        };
        for (pts, tilts) in [(&c.lead_path, &t.lead_in), (&c.lead_out_path, &t.lead_out)] {
            assert_eq!(pts.len(), tilts.len());
            walk(pts, &|k| [tilts[k], tilts[k + 1]], false);
        }
        walk(&c.points, &|k| [t.edges[k]; 2], true);
        out
    }

    #[test]
    fn a_plate_wider_on_top_is_smaller_at_the_bottom_and_cut_clockwise() {
        waterjet(59.0);
        let mut p = part(Shape::Rectangle, 100.0, 80.0);
        assert_eq!(set(&mut p, 0, None, 30.0, Wider::Top).unwrap(), "30° bevel on the outside of 'DEMO-001', wider on the top.");
        let plan = crate::cnc::plan(&[p.clone()], &[put(&p, 100.0, 100.0)], &sheet(10.0));
        assert!(plan.bevel_issues.is_empty(), "{:?}", plan.bevel_issues);
        let c = &plan.contours[0];
        let t = c.tilt.as_ref().unwrap();
        // BEV4, BEV5: material goes at the bottom, the part on the right.
        assert!(t.edges.iter().all(|&e| e == -30.0) && crate::kerf::signed_area2(&c.points) < 0.0);
        assert_eq!(c.comp.side, crate::kerf::Side::Left);
        let less = 2.0 * 10.0 * 30f64.to_radians().tan();
        let s = size(&t.bottom);
        assert!((s[0] - (100.0 - less)).abs() < 1e-6 && (s[1] - (80.0 - less)).abs() < 1e-6, "{s:?}");
        // BEV7: an upright pierce, a straight that leans the head, an arc in.
        assert_eq!((t.lead_in[0], t.lead_in[1], t.lead_in[2]), (0.0, 0.0, -30.0));
        assert_eq!((t.lead_out[0], *t.lead_out.last().unwrap()), (-30.0, 0.0));
        // It starts away from the corners.
        assert!([[100.0, 100.0], [200.0, 100.0], [200.0, 180.0], [100.0, 180.0]].iter().all(|&q| dist(q, c.points[0]) > 15.0));
        // Wider on the bottom is the same the other way.
        set(&mut p, 0, None, 30.0, Wider::Bottom).unwrap();
        assert_eq!(p.bevels.len(), 1);
        let plan = crate::cnc::plan(&[p.clone()], &[put(&p, 100.0, 100.0)], &sheet(10.0));
        assert!(plan.bevel_issues.is_empty(), "{:?}", plan.bevel_issues);
        assert!((size(&plan.contours[0].tilt.as_ref().unwrap().bottom)[0] - (100.0 + less)).abs() < 1e-6);
    }

    #[test]
    fn a_hole_wider_on_top_is_a_countersink_cut_anticlockwise() {
        waterjet(59.0);
        let mut p = part(Shape::PlateHole, 200.0, 200.0);
        let d = size(&p.geometry().holes[0])[0];
        set(&mut p, 0, None, 30.0, Wider::Top).unwrap();
        let plan = crate::cnc::plan(&[p.clone()], &[put(&p, 100.0, 100.0)], &sheet(12.0));
        assert!(plan.bevel_issues.is_empty(), "{:?}", plan.bevel_issues);
        let c = &plan.contours[0];
        let t = c.tilt.as_ref().unwrap();
        assert!(c.inner && t.edges.iter().all(|&e| e == 30.0) && crate::kerf::signed_area2(&c.points) > 0.0);
        assert!((size(&t.bottom)[0] - (d - 24.0 * 30f64.to_radians().tan())).abs() < 0.05, "{:?} of {d}", size(&t.bottom));
        // The outside stays upright, with its ordinary leads.
        assert!(plan.contours[1].tilt.is_none());
    }

    #[test]
    fn one_beveled_edge_leaves_the_others_upright() {
        waterjet(59.0);
        let mut p = part(Shape::Rectangle, 100.0, 80.0);
        let (ci, e) = edge_at(&p, [50.0, 0.2], 1.0).unwrap();
        let m = set(&mut p, ci, Some(e), 45.0, Wider::Top).unwrap();
        assert_eq!(m, "45° bevel on one edge of the outside (100.0 mm) of 'DEMO-001', wider on the top.");
        let b = bottoms(&p, 10.0).remove(0).unwrap().unwrap();
        let bb = bbox_of(&b);
        assert!(bb.iter().zip([0.0, 10.0, 100.0, 80.0]).all(|(a, b)| (a - b).abs() < 1e-6), "only the bottom edge moved in: {bb:?}");
        let plan = crate::cnc::plan(&[p.clone()], &[put(&p, 100.0, 100.0)], &sheet(10.0));
        assert!(plan.bevel_issues.is_empty(), "{:?}", plan.bevel_issues);
        let t = plan.contours[0].tilt.as_ref().unwrap();
        let mut seen: Vec<f64> = t.edges.clone();
        seen.dedup();
        // It starts and ends upright, on the longest upright edge.
        assert_eq!(seen, vec![0.0, -45.0, 0.0]);
        assert!(t.lead_in.iter().chain(&t.lead_out).all(|&t| t == 0.0));
        assert!((plan.contours[0].points[0][1] - 180.0).abs() < 1e-6);
        // Off again.
        assert_eq!(set(&mut p, ci, Some(e), 0.0, Wider::Top).unwrap(), "Bevel taken off one edge of the outside (100.0 mm) of 'DEMO-001'.");
        assert!(p.bevels.is_empty());
    }

    #[test]
    fn one_edge_taken_off_a_contour_beveled_all_round_leaves_the_rest() {
        let mut p = part(Shape::Rectangle, 100.0, 80.0);
        set(&mut p, 0, None, 30.0, Wider::Top).unwrap();
        let (ci, e) = edge_at(&p, [50.0, 0.0], 1.0).unwrap();
        set(&mut p, ci, Some(e), 0.0, Wider::Top).unwrap();
        let on = by_element(&p);
        assert_eq!((on[e], on.iter().filter(|b| **b == Some((30.0, Wider::Top))).count()), (None, 3));
        // And another angle on one edge keeps the others too.
        set(&mut p, 0, None, 30.0, Wider::Top).unwrap();
        set(&mut p, ci, Some(e), 20.0, Wider::Bottom).unwrap();
        let on = by_element(&p);
        assert_eq!((on[e], on.iter().filter(|b| **b == Some((30.0, Wider::Top))).count()), (Some((20.0, Wider::Bottom)), 3));
    }

    #[test]
    fn angles_and_corners_the_head_cannot_lean_to_are_refused() {
        waterjet(59.0);
        let mut p = part(Shape::Rectangle, 100.0, 80.0);
        assert!(set(&mut p, 0, None, 60.0, Wider::Top).unwrap_err().contains("0 to 59°"));
        // Two 55° edges meet at a corner the head would lean 63.7° to.
        set(&mut p, 0, None, 55.0, Wider::Top).unwrap();
        let issue = |p: &Part, t: f64| crate::cnc::plan(std::slice::from_ref(p), &[put(p, 100.0, 100.0)], &sheet(t)).bevel_issues.first().map(|i| i.2.clone()).unwrap_or_default();
        assert!(issue(&p, 10.0).contains("would lean 64° at the corner"), "{}", issue(&p, 10.0));
        // BEV3: a machine that tilts less, and one that doesn't tilt.
        set(&mut p, 0, None, 30.0, Wider::Top).unwrap();
        assert_eq!(issue(&p, 10.0), "");
        waterjet(20.0);
        assert!(issue(&p, 10.0).contains("30° is more than this machine's head tilts (20°"));
        waterjet(0.0);
        assert!(issue(&p, 10.0).contains("doesn't tilt"));
        // A bevel that eats the whole plate.
        waterjet(59.0);
        assert!(issue(&p, 80.0).contains("meet before the bottom"), "{}", issue(&p, 80.0));
    }

    #[test]
    fn small_outside_rounds_run_out_and_tight_inside_ones_are_refused() {
        waterjet(59.0);
        // A 100 × 80 plate with 2 mm round corners.
        let round = |x: f64, y: f64, w: f64, h: f64, r: f64| -> Vec<P> {
            [(x + w - r, y + r, -90.0f64), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, 90.0), (x + r, y + r, 180.0)]
                .iter()
                .flat_map(|&(cx, cy, a)| (0..=8).map(move |k| { let a = (a + 90.0 * k as f64 / 8.0).to_radians(); [cx + r * a.cos(), cy + r * a.sin()] }))
                .collect()
        };
        let mut p = drawn(round(0.0, 0.0, 100.0, 80.0, 2.0), vec![round(30.0, 20.0, 40.0, 40.0, 2.0)]);
        set(&mut p, 1, None, 30.0, Wider::Top).unwrap();
        let b = bottoms(&p, 10.0).remove(1).unwrap().unwrap();
        assert_eq!(b.len(), 4, "sharp corners at the bottom: {b:?}");
        assert!((size(&b)[0] - (100.0 - 20.0 * 30f64.to_radians().tan())).abs() < 1e-6);
        // The same round in a hole that narrows downwards would be cut away.
        set(&mut p, 1, None, 0.0, Wider::Top).unwrap();
        set(&mut p, 0, None, 30.0, Wider::Top).unwrap();
        let why = bottoms(&p, 10.0).remove(0).unwrap().unwrap_err();
        assert!(why.contains("radius of at least 5.8 mm"), "{why}");
        // Widening downwards it is fine.
        set(&mut p, 0, None, 30.0, Wider::Bottom).unwrap();
        assert!(bottoms(&p, 10.0).remove(0).unwrap().is_ok());
        // A small hole closes.
        let mut p = drawn(vec![[0.0, 0.0], [100.0, 0.0], [100.0, 80.0], [0.0, 80.0]], vec![crate::nest::circle(50.0, 40.0, 5.0, 48)]);
        set(&mut p, 0, None, 30.0, Wider::Top).unwrap();
        let why = bottoms(&p, 10.0).remove(0).unwrap().unwrap_err();
        assert!(why.contains("hole closes") && why.contains("wider than 11.5 mm"), "{why}");
    }

    /// The jet itself, checked against the finished part worked out another
    /// way: a plate's faces as planes, a hole's as a cone.
    #[test]
    fn the_jet_never_cuts_into_the_finished_part() {
        waterjet(59.0);
        let (jet, thick) = (0.5, 12.0);
        for (angle, wider, hole) in [(30.0, Wider::Top, false), (30.0, Wider::Bottom, false), (45.0, Wider::Top, false), (40.0, Wider::Bottom, false), (30.0, Wider::Top, true), (30.0, Wider::Bottom, true), (45.0, Wider::Top, true)] {
            let mut p = drawn(vec![[0.0, 0.0], [150.0, 0.0], [150.0, 120.0], [0.0, 120.0]], vec![crate::nest::circle(75.0, 60.0, 20.0, 90)]);
            set(&mut p, usize::from(!hole), None, angle, wider).unwrap();
            let plan = crate::cnc::plan(&[p.clone()], &[put(&p, 200.0, 200.0)], &sheet(thick));
            assert!(plan.bevel_issues.is_empty(), "{angle} {wider:?} {hole}: {:?}", plan.bevel_issues);
            let c = plan.contours.iter().find(|c| c.tilt.is_some()).unwrap();
            assert_eq!(c.inner, hole);
            let lean = angle.to_radians().tan() * if (wider == Wider::Top) == hole { 1.0 } else { -1.0 };
            for (p, d, tilt) in whole_path(c) {
                for z in 0..=12 {
                    let z = z as f64;
                    let q = along(p, left(d), jet + z * tilt.to_radians().tan());
                    // How far the jet's middle is out of the part here.
                    let out = if hole {
                        20.0 - z * lean - dist(q, [275.0, 260.0])
                    } else {
                        let g = z * lean;
                        (200.0 - g - q[0]).max(q[0] - 350.0 - g).max(200.0 - g - q[1]).max(q[1] - 320.0 - g)
                    };
                    assert!(out > jet - 0.06, "{angle} {wider:?} hole {hole}: {out:.3} mm from the part at {q:?}, {z} mm down");
                }
            }
        }
    }

    #[test]
    fn a_nest_leaves_room_for_the_bevels() {
        waterjet(59.0);
        let sp = sheet(12.0);
        for wider in [Wider::Top, Wider::Bottom] {
            let mut p = Part { qty: 12, ..part(Shape::Rectangle, 120.0, 90.0) };
            set(&mut p, 0, None, 30.0, wider).unwrap();
            let parts = [p];
            let room = nest_spec(&parts, &sp);
            assert!(room.gap > sp.gap && nest_note(&parts, &sp).unwrap().contains("apart to leave room for the bevels"));
            let (r, _) = crate::engine::nest_all(&parts, &sp, false, None, false, false, 0);
            assert_eq!(r.sheets.iter().map(Vec::len).sum::<usize>(), 12);
            for s in &r.sheets {
                let plan = crate::cnc::plan(&parts, s, &sp);
                assert!(plan.bevel_issues.is_empty(), "{wider:?} at {:.1} mm: {:?}", room.gap, plan.bevel_issues);
            }
        }
        // BEV10: pushed together afterwards they are caught.
        let mut p = part(Shape::Rectangle, 120.0, 90.0);
        set(&mut p, 0, None, 30.0, Wider::Bottom).unwrap();
        let plan = crate::cnc::plan(&[p.clone()], &[put(&p, 100.0, 100.0), put(&p, 226.0, 100.0)], &sp);
        assert_eq!(plan.bevel_issues.len(), 2);
        assert!(plan.bevel_issues[0].2.contains("closer than the width of the cut (1.0 mm) to part #"), "{:?}", plan.bevel_issues);
        // And one whose wider bottom hangs over the sheet's edge.
        let plan = crate::cnc::plan(&[p.clone()], &[put(&p, 2.0, 100.0)], &sp);
        assert!(plan.bevel_issues[0].2.contains("runs off the sheet"), "{:?}", plan.bevel_issues);
        // Jobs without bevels are nested exactly as before.
        assert!(matches!(nest_spec(&[part(Shape::Rectangle, 10.0, 10.0)], &sp), Cow::Borrowed(_)));
    }

    #[test]
    fn a_bevel_that_reaches_a_hole_of_its_own_part_is_refused() {
        waterjet(59.0);
        let mut p = drawn(vec![[0.0, 0.0], [100.0, 0.0], [100.0, 80.0], [0.0, 80.0]], vec![crate::nest::circle(50.0, 9.0, 3.0, 48)]);
        let issues = |p: &Part| crate::cnc::plan(std::slice::from_ref(p), &[put(p, 100.0, 100.0)], &sheet(10.0)).bevel_issues;
        set(&mut p, 1, None, 30.0, Wider::Top).unwrap();
        assert!(issues(&p)[0].2.contains("cut into hole 1 of the same part"), "{:?}", issues(&p));
        set(&mut p, 1, None, 30.0, Wider::Bottom).unwrap();
        assert!(issues(&p).is_empty(), "{:?}", issues(&p));
    }

    #[test]
    fn a_mirrored_copy_is_refused_and_never_nested() {
        waterjet(59.0);
        let mut p = part(Shape::LBracket, 120.0, 90.0);
        p.rots.mirrored = [true; 4];
        assert!(crate::nest::turn_allowed(&p, 0, true));
        set(&mut p, 2, None, 20.0, Wider::Top).unwrap();
        assert!(!crate::nest::turn_allowed(&p, 0, true) && !crate::nest::free_angles_allowed(&p, true));
        let plan = crate::cnc::plan(&[p.clone()], &[Placed { x: 100.0, y: 100.0, ..oriented(&p, 0, 0.0, true) }], &sheet(6.0));
        assert!(plan.bevel_issues[0].2.contains("mirrored"), "{:?}", plan.bevel_issues);
    }

    #[test]
    fn a_turned_copy_is_beveled_on_the_same_edges() {
        waterjet(59.0);
        let mut p = part(Shape::Rectangle, 100.0, 80.0);
        let (ci, e) = edge_at(&p, [50.0, 0.0], 1.0).unwrap();
        set(&mut p, ci, Some(e), 30.0, Wider::Top).unwrap();
        for angle in [0.0, 90.0, 180.0, 270.0, 33.0] {
            let pl = Placed { x: 300.0, y: 200.0, ..oriented(&p, 0, angle, false) };
            let plan = crate::cnc::plan(&[p.clone()], &[pl], &sheet(10.0));
            assert!(plan.bevel_issues.is_empty(), "{angle}: {:?}", plan.bevel_issues);
            let back: Vec<P> = plan.contours[0].tilt.as_ref().unwrap().bottom.iter().map(|&q| pl.unmap(q)).collect();
            let b = bbox_of(&back);
            assert!((b[1] - 10.0 * 30f64.to_radians().tan()).abs() < 1e-6 && b[0].abs() < 1e-6 && (b[3] - 80.0).abs() < 1e-6, "{angle}: {b:?}");
        }
    }

    #[test]
    fn a_start_placed_by_hand_is_kept_and_an_edited_drawing_loses_its_bevel() {
        waterjet(59.0);
        let mut p = part(Shape::Rectangle, 100.0, 80.0);
        set(&mut p, 0, None, 30.0, Wider::Top).unwrap();
        let mut t = crate::cnc::auto_tech();
        t.starts[0] = Some((0, [100.0, 30.0]));
        p.tech = Some(t);
        let plan = crate::cnc::plan(&[p.clone()], &[put(&p, 100.0, 100.0)], &sheet(10.0));
        assert!(dist(plan.contours[0].points[0], [200.0, 130.0]) < 1e-6, "{:?}", plan.contours[0].points[0]);
        // BEV1: another size, another contour: the bevel isn't guessed.
        assert_eq!(lost(&p), 0);
        p.w = 120.0;
        assert_eq!(lost(&p), 1);
        assert!(lost_text(&p).unwrap().starts_with("a bevel is no longer on an edge"));
        assert_eq!((drop_lost(&mut p), p.bevels.len()), (1, 0));
    }

    #[test]
    fn a_bevel_that_stops_on_a_smooth_run_is_refused() {
        waterjet(59.0);
        // A straight running into a round end: they meet without a corner.
        let mut slot: Vec<P> = vec![[0.0, 0.0], [100.0, 0.0]];
        slot.extend((1..24).map(|k| { let a = (-90.0 + 180.0 * k as f64 / 24.0f64).to_radians(); [100.0 + 30.0 * a.cos(), 30.0 + 30.0 * a.sin()] }));
        slot.extend([[100.0, 60.0], [0.0, 60.0]]);
        let mut p = drawn(slot, vec![]);
        let (ci, e) = edge_at(&p, [50.0, 0.0], 1.0).unwrap();
        set(&mut p, ci, Some(e), 30.0, Wider::Top).unwrap();
        let why = bottoms(&p, 10.0).remove(0).unwrap().unwrap_err();
        assert!(why.contains("runs smoothly on"), "{why}");
    }

    #[test]
    fn turning_the_drawing_keeps_each_bevel_on_its_edge() {
        let mut parts = vec![part(Shape::PlateHole, 200.0, 120.0)];
        let (ci, e) = edge_at(&parts[0], [100.0, 0.0], 0.5).unwrap();
        set(&mut parts[0], ci, Some(e), 30.0, Wider::Top).unwrap();
        set(&mut parts[0], 0, None, 45.0, Wider::Top).unwrap();
        for _ in 0..4 {
            crate::engine::grain::turn_part(&mut parts, &mut [], 0, 90).unwrap();
            assert_eq!((parts[0].bevels.len(), lost(&parts[0])), (2, 0));
        }
        let (_, e) = edge_at(&parts[0], [100.0, 0.0], 0.5).unwrap();
        assert_eq!(by_element(&parts[0])[e], Some((30.0, Wider::Top)));
    }

    #[test]
    fn a_resized_hole_or_outside_keeps_its_bevels() {
        use crate::engine::resize::{resize, Size};
        let mut parts = vec![drawn(vec![[0.0, 0.0], [200.0, 0.0], [200.0, 150.0], [0.0, 150.0]], vec![crate::nest::circle(100.0, 75.0, 20.0, 64)])];
        set(&mut parts[0], 0, None, 45.0, Wider::Top).unwrap();
        let (ci, e) = edge_at(&parts[0], [100.0, 150.0], 0.5).unwrap();
        set(&mut parts[0], ci, Some(e), 30.0, Wider::Bottom).unwrap();
        for pick in [0, 1] {
            resize(&mut parts, &mut [], &mut [], 0, &[pick], Size::Offset(2.0), false, crate::units::LenUnit::Mm).unwrap();
            assert_eq!(lost(&parts[0]), 0, "contour {}", pick + 1);
        }
        let g = parts[0].geometry();
        assert!((size(&g.holes[0])[0] - 44.0).abs() < 0.1 && (size(&g.outline)[0] - 204.0).abs() < 1e-6, "{:?} {:?}", size(&g.holes[0]), size(&g.outline));
        let (_, e) = edge_at(&parts[0], [100.0, 154.0], 0.5).unwrap();
        assert_eq!(by_element(&parts[0])[e], Some((30.0, Wider::Bottom)));
        assert_eq!(by_element(&parts[0]).iter().flatten().count(), 2);
    }

    #[test]
    fn a_steep_countersink_finds_its_way_in_and_out_however_finely_the_hole_is_drawn() {
        // 45° in 12 mm leaves a Ø40 hole Ø16 at the bottom: just room to pierce.
        let ring = |n: usize, r: f64| (0..n).map(|k| k as f64 / n as f64 * std::f64::consts::TAU).map(|a| [r * a.cos() + 50.0, r * a.sin() + 75.0]).collect::<Vec<P>>();
        for n in [32usize, 48, 64, 120, 240] {
            for angle in [30.0, 40.0, 45.0] {
                let mut p = drawn(vec![[0.0, 0.0], [200.0, 0.0], [200.0, 150.0], [0.0, 150.0]], vec![ring(n, 20.0)]);
                set(&mut p, 0, None, angle, Wider::Top).unwrap();
                for jet in [0.4, 0.5, 0.6] {
                    let sheet = SheetBevels::new(std::slice::from_ref(&p), &[put(&p, 100.0, 100.0)], &sheet(12.0), jet, 59.0).unwrap();
                    for overlap in [0.0, 1.0, 2.0, 3.0] {
                        let cut = sheet.plan(0, 0, None, overlap).unwrap();
                        assert!(cut.issue.is_none(), "{n} points, {angle}°, jet {jet}, overlap {overlap}: {:?}", cut.issue);
                    }
                }
            }
        }
    }
}
