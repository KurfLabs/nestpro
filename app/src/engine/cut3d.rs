//! A sheet's cutting run seen in 3D (SM5–SM9 in MECHANICS.md): the plate at
//! its real thickness, the cuts opening through it as the head makes them,
//! the head leaning where an edge is beveled, and the parts lifted out once
//! nothing holds them. It plays the same steps and times as the flat
//! simulation (`sheetsim::ops`). The window and `render` paint the same
//! picture (`picture`).
//!
//! The plate's top face is z = 0, z up, x and y the sheet's own.

use super::tube::{add, dot, head_box, head_ring, head_solids, mul, norm, shade, Camera, Facet, Finish, HeadFace, V3};
use crate::cnc::{Contour, SheetPlan};
use crate::formats::dwg::geom::cross as cross3;
use crate::machine::MachineKind;
use crate::nest::{bbox_of, point_in_poly, Part, Placed, SheetFormat, SheetSpec, P};
use crate::sheetsim::{Op, OpKind};
use crate::stock::Outline;

pub type Rgba = [u8; 4];

/// SM7: how high the head is raised to cross the sheet, mm, and the share of
/// a crossing over which it goes up (and comes down).
const RAISED: f64 = 25.0;
const RAISING: f64 = 0.18;
/// SM7: the nozzle's tip above the plate, mm.
const STAND_OFF: f64 = 2.0;
/// The furthest a head is drawn leaning, degrees.
const MOST_LEAN: f64 = 60.0;
/// The table under the plate, mm: its slats, and how far down the water is.
const SLAT_STEP: f64 = 60.0;
const SLAT_WIDTH: f64 = 3.0;
const WATER: f64 = 32.0;
/// The head's height as drawn at full size, mm.
const HEAD_TALL: f64 = 420.0;
/// Shorter than this on the picture (px) a wall isn't drawn, nor a slot
/// narrower than `THIN_SLOT`: the cut is then a line.
const THIN_WALL: f64 = 0.7;
const THIN_SLOT: f64 = 2.5;

fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn lerp(a: P, b: P, t: f64) -> P {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn dir(a: P, b: P) -> P {
    let l = dist(a, b).max(1e-12);
    [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
}

fn left(d: P) -> P {
    [-d[1], d[0]]
}

/// The move that goes `a` to the left of direction `da` and `b` to the left
/// of `db` at once: where two edges moved sideways meet, at most `most` long.
fn meeting(da: P, a: f64, db: P, b: f64, most: f64) -> P {
    if a == 0.0 && b == 0.0 {
        return [0.0, 0.0];
    }
    let (na, nb) = (left(da), left(db));
    let det = na[0] * nb[1] - na[1] * nb[0];
    let v = if det.abs() < 0.02 {
        // Straight on (or straight back): between the two.
        let m = [na[0] + nb[0], na[1] + nb[1]];
        let n = if m[0].hypot(m[1]) < 0.5 { na } else { dir([0.0, 0.0], m) };
        let k = (a + b) / 2.0;
        [n[0] * k, n[1] * k]
    } else {
        [(a * nb[1] - b * na[1]) / det, (na[0] * b - nb[0] * a) / det]
    };
    let l = v[0].hypot(v[1]);
    if l > most { [v[0] * most / l, v[1] * most / l] } else { v }
}

/// How far the jet goes sideways per mm of depth at a tilt in degrees
/// (BEV4: more than 0 to the left of the cut).
fn reach(tilt: f64) -> f64 {
    tilt.clamp(-MOST_LEAN, MOST_LEAN).to_radians().tan()
}

/// Where the jet is: the point it goes into the plate and how far it moves
/// sideways per mm of depth.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Jet {
    pub at: P,
    pub lean: P,
}

impl Jet {
    /// Degrees from upright.
    pub fn tilt(&self) -> f64 {
        self.lean[0].hypot(self.lean[1]).atan().to_degrees()
    }

    /// The jet `z` mm above the plate's top face (under it: less than 0).
    fn point(&self, z: f64) -> V3 {
        [self.at[0] - self.lean[0] * z, self.at[1] - self.lean[1] * z, z]
    }

    /// Up along the jet.
    fn axis(&self) -> V3 {
        norm([-self.lean[0], -self.lean[1], 1.0])
    }
}

/// The jet along one step's path: (distance along the path, the jet there).
type Track = Vec<(f64, Jet)>;

fn track_at(track: &[(f64, Jet)], d: f64) -> Jet {
    let k = track.partition_point(|x| x.0 < d);
    let (Some(b), Some(a)) = (track.get(k), k.checked_sub(1).and_then(|i| track.get(i))) else {
        return track.get(k.min(track.len().saturating_sub(1))).map_or_else(Jet::default, |x| x.1);
    };
    let t = (d - a.0) / (b.0 - a.0).max(1e-12);
    Jet { at: lerp(a.1.at, b.1.at, t), lean: lerp(a.1.lean, b.1.lean, t) }
}

/// SM6: the jet along `path`, cut `beside` mm to the left of it, tilted
/// `tilts` degrees at the start and end of each of its straights. Where two
/// straights meet at an angle the head leans along the line their cuts meet
/// in, and swings square to the edge again within `swing` mm.
fn track(path: &[P], tilts: Option<&[[f64; 2]]>, beside: f64, swing: f64) -> Track {
    // Straights with a length: the others have no direction.
    let segs: Vec<(P, P, [f64; 2])> = path.windows(2).enumerate().filter(|(_, w)| dist(w[0], w[1]) > 1e-9).map(|(k, w)| (w[0], w[1], tilts.map_or([0.0; 2], |t| t[k]))).collect();
    if segs.is_empty() {
        return path.first().map(|&at| (0.0, Jet { at, lean: [0.0; 2] })).into_iter().collect();
    }
    let n = segs.len();
    let dirs: Vec<P> = segs.iter().map(|s| dir(s.0, s.1)).collect();
    let most = MOST_LEAN.to_radians().tan();
    let at = |j: usize| -> Jet {
        let (i, o) = (j.saturating_sub(1), j.min(n - 1));
        let p = if j == n { segs[n - 1].1 } else { segs[j].0 };
        let off = meeting(dirs[i], beside, dirs[o], beside, 3.0 * beside.abs());
        let (ti, to) = if j == 0 { (segs[0].2[0], segs[0].2[0]) } else if j == n { (segs[n - 1].2[1], segs[n - 1].2[1]) } else { (segs[i].2[1], segs[o].2[0]) };
        Jet { at: [p[0] + off[0], p[1] + off[1]], lean: meeting(dirs[i], reach(ti), dirs[o], reach(to), most) }
    };
    let ends: Vec<Jet> = (0..=n).map(at).collect();
    let mut out = vec![(0.0, ends[0])];
    let mut d = 0.0;
    for k in 0..n {
        let l = dist(segs[k].0, segs[k].1);
        let square = |t: f64| {
            let r = reach(segs[k].2[0] + (segs[k].2[1] - segs[k].2[0]) * t);
            [left(dirs[k])[0] * r, left(dirs[k])[1] * r]
        };
        let w = swing.min(l / 2.0);
        let (a, b) = (ends[k], ends[k + 1]);
        for (t, end) in [(w / l, a.lean), (1.0 - w / l, b.lean)] {
            let lean = square(t);
            let edge = square(if t < 0.5 { 0.0 } else { 1.0 });
            if dist(end, edge) > 0.02 && out.last().is_none_or(|x| x.0 < d + l * t - 1e-9) {
                out.push((d + l * t, Jet { at: lerp(a.at, b.at, t), lean }));
            }
        }
        d += l;
        out.push((d, b));
    }
    out
}

/// The tilt at the start and end of each straight of a beveled contour's one
/// beam run: lead-in, contour, overlap, lead-out (BEV7).
fn run_tilts(c: &Contour, run: &[P]) -> Option<Vec<[f64; 2]>> {
    let t = c.tilt.as_ref()?;
    let n = c.points.len();
    if t.edges.len() != n || n < 2 {
        return None;
    }
    let mut upto = vec![0.0];
    for k in 0..n {
        upto.push(upto[k] + dist(c.points[k], c.points[(k + 1) % n]));
    }
    let round = upto[n];
    let edge = |d: f64| t.edges[upto[1..].partition_point(|&e| e <= d % round.max(1e-9)).min(n - 1)];
    let lead: f64 = c.lead_path.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>() + c.lead_path.last().map_or_else(|| dist(c.lead_in, c.points[0]), |&e| dist(e, c.points[0]));
    let end = lead + round + c.overlap;
    // Tilts given point by point along a lead.
    let along = |pts: &[P], tilts: &[f64], d: f64, else_: f64| -> f64 {
        let mut acc = 0.0;
        for (w, t) in pts.windows(2).zip(tilts.windows(2)) {
            let l = dist(w[0], w[1]);
            if d <= acc + l + 1e-9 {
                return t[0] + (t[1] - t[0]) * ((d - acc) / l.max(1e-9)).clamp(0.0, 1.0);
            }
            acc += l;
        }
        tilts.last().copied().unwrap_or(else_)
    };
    let mut d = 0.0;
    Some(
        run.windows(2)
            .map(|w| {
                let (a, b) = (d, d + dist(w[0], w[1]));
                d = b;
                let mid = (a + b) / 2.0;
                if mid < lead {
                    [a, b].map(|x| along(&c.lead_path, &t.lead_in, x, t.edges[0]))
                } else if mid < end {
                    [edge(mid - lead); 2]
                } else {
                    [a, b].map(|x| along(&c.lead_out_path, &t.lead_out, x - end, t.edges[0]))
                }
            })
            .collect(),
    )
}

/// One cut contour as the slot it leaves: from the edge that stays on the
/// part to the edge of the scrap, one kerf apart.
struct Slot {
    part_side: Vec<P>,
    scrap_side: Vec<P>,
    /// At each point: sideways per mm of depth.
    leans: Vec<P>,
    /// The way each edge's two walls face: the part's, the scrap's.
    faces: Vec<[V3; 2]>,
    /// The length up to each point, back round to the first.
    upto: Vec<f64>,
    tilted: bool,
    /// The pieces of material on its two sides.
    body: usize,
    scrap: usize,
    /// When its last step ends, s.
    done: f64,
    /// The stretches its steps cut: (step, from and to along the step's path,
    /// where on the contour it starts).
    runs: Vec<(usize, f64, f64, f64)>,
    /// Punched out whole.
    punched: bool,
}

impl Slot {
    fn round(&self) -> f64 {
        self.upto.last().copied().unwrap_or(0.0)
    }

    /// The edges (index, from, to as shares of the edge) between `a` and `b`
    /// mm along the contour.
    fn edges(&self, a: f64, b: f64) -> impl Iterator<Item = (usize, f64, f64)> + '_ {
        let n = self.part_side.len();
        let first = self.upto[1..].partition_point(|&e| e <= a + 1e-9);
        (first..n).take_while(move |&k| self.upto[k] < b - 1e-9).filter_map(move |k| {
            let l = self.upto[k + 1] - self.upto[k];
            (l > 1e-9).then(|| (k, ((a - self.upto[k]) / l).clamp(0.0, 1.0), ((b - self.upto[k]) / l).clamp(0.0, 1.0)))
        })
    }

    /// The stretches cut by the time step `cur` is `gone` mm along its path,
    /// in order and joined.
    fn cut(&self, cur: usize, gone: f64) -> Vec<(f64, f64)> {
        let mut out: Vec<(f64, f64)> = vec![];
        for &(op, from, to, s) in &self.runs {
            let to = if op < cur { to } else if op == cur { to.min(gone) } else { continue };
            if to <= from {
                continue;
            }
            match out.last_mut() {
                Some(l) if (l.1 - s).abs() < 1e-6 => l.1 = s + to - from,
                _ => out.push((s, s + to - from)),
            }
        }
        out
    }

    /// Along the contour, what `cut` leaves.
    fn uncut(&self, cut: &[(f64, f64)]) -> Vec<(f64, f64)> {
        let mut out = vec![];
        let mut at = 0.0;
        for &(a, b) in cut {
            if a > at + 1e-6 {
                out.push((at, a));
            }
            at = b.max(at);
        }
        if at < self.round() - 1e-3 {
            out.push((at, self.round()));
        }
        out
    }

    fn line(&self, side: &[P], a: f64, b: f64) -> Vec<P> {
        let n = side.len();
        let mut out: Vec<P> = vec![];
        for (k, t0, t1) in self.edges(a, b) {
            let (p, q) = (side[k], side[(k + 1) % n]);
            if out.is_empty() {
                out.push(lerp(p, q, t0));
            }
            out.push(lerp(p, q, t1));
        }
        out
    }
}

/// One piece of material: the sheet's skeleton, a part, or the scrap of a
/// cut-out.
struct Piece {
    rings: Vec<Vec<P>>,
    tris: Vec<[P; 3]>,
    /// The part's colour; none for scrap.
    colour: Option<usize>,
    /// When nothing holds it any more, s (never: infinite).
    free: f64,
    middle: P,
}

impl Piece {
    fn new(outer: Vec<P>, holes: Vec<Vec<P>>, colour: Option<usize>) -> Piece {
        use geo::TriangulateEarcut;
        let b = bbox_of(&outer);
        let holes: Vec<Vec<P>> = holes.into_iter().filter(|h| h.len() > 2).collect();
        let poly = crate::region::to_polygon(&Outline { outer: outer.clone(), holes: holes.clone() });
        let raw = poly.earcut_triangles_raw();
        let tris = raw.triangle_indices.chunks_exact(3).map(|t| [raw.vertices[t[0]], raw.vertices[t[1]], raw.vertices[t[2]]]).collect();
        let mut rings = vec![outer];
        rings.extend(holes);
        Piece { rings, tris, colour, free: f64::INFINITY, middle: [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0] }
    }

    fn gone() -> Piece {
        Piece { rings: vec![], tris: vec![], colour: None, free: 0.0, middle: [0.0; 2] }
    }
}

/// What a step draws besides a contour's slot: its lead-ins, loops and
/// lead-outs, marks and open lines, by distance along its path.
struct Extra {
    op: usize,
    /// Its contour's slot.
    slot: Option<usize>,
    /// (from, to) along the step's path.
    spans: Vec<(f64, f64)>,
    mark: bool,
}

/// A sheet's run ready to be drawn at any moment: worked out once per plan.
pub struct Model {
    pub thickness: f64,
    pub kerf: f64,
    pub kind: MachineKind,
    size: [f64; 4],
    edges: Vec<Vec<P>>,
    slots: Vec<Slot>,
    pieces: Vec<Piece>,
    tracks: Vec<Track>,
    kinds: Vec<OpKind>,
    extras: Vec<Extra>,
    /// When each step starts, then the end.
    starts: Vec<f64>,
}

/// The run at a moment.
#[derive(Clone, Copy, Debug)]
pub struct At {
    /// The step being made, in the run's steps.
    pub op: usize,
    pub jet: Jet,
    /// mm above the plate the head is raised.
    pub raised: f64,
    /// mm along the step's path.
    gone: f64,
    /// The run is over: nothing is cut any more.
    over: bool,
}

impl Model {
    /// `colours`: each placed part's colour, in the plan's part numbers.
    pub fn new(plan: &SheetPlan, ops: &[Op], sheet: &Outline, thickness: f64, kerf: f64, kind: MachineKind, colours: &[usize]) -> Model {
        let kerf = kerf.max(0.01);
        let thickness = thickness.max(0.1);
        let mut starts = Vec::with_capacity(ops.len() + 1);
        let mut acc = 0.0;
        for o in ops {
            starts.push(acc);
            acc += o.secs;
        }
        starts.push(acc);
        // The contours as slots.
        let mut slots: Vec<Slot> = plan.contours.iter().map(|c| slot_of(c, kerf)).collect();
        let mut tracks: Vec<Track> = Vec::with_capacity(ops.len());
        let mut extras = vec![];
        let mut run_no = vec![0usize; slots.len()];
        for (i, o) in ops.iter().enumerate() {
            if let Some(s) = o.contour.and_then(|k| slots.get_mut(k)) {
                s.done = starts[i + 1];
            }
            let contour = o.contour.filter(|_| o.kind == OpKind::Cut).and_then(|k| plan.contours.get(k).map(|c| (k, c)));
            let Some((k, c)) = contour else {
                tracks.push(track(&o.path, None, 0.0, thickness));
                if matches!(o.kind, OpKind::Cut | OpKind::Mark) {
                    extras.push(Extra { op: i, slot: None, spans: vec![(0.0, f64::MAX)], mark: o.kind == OpKind::Mark });
                }
                continue;
            };
            let tilts = run_tilts(c, &o.path);
            tracks.push(track(&o.path, tilts.as_deref(), scrap_left(c) * (kerf / 2.0 - on_line(c, kerf)), thickness));
            // Which of the step's path runs along the contour.
            let r = run_no[k];
            run_no[k] += 1;
            let mut s = r.checked_sub(1).and_then(|j| c.joints.get(j)).map_or(0.0, |j| j.1);
            let ring = crate::cnc::Along::new(&c.points);
            let round = slots[k].round();
            let (mut d, mut other): (f64, Vec<(f64, f64)>) = (0.0, vec![]);
            for w in o.path.windows(2) {
                let l = dist(w[0], w[1]);
                if s < round - 1e-6 && s + l <= round + 1e-3 && dist(w[0], ring.at(s)) < 1e-3 && dist(w[1], ring.at((s + l).min(round))) < 1e-3 {
                    match slots[k].runs.last_mut() {
                        Some(x) if x.0 == i && (x.2 - d).abs() < 1e-9 => x.2 = d + l,
                        _ => slots[k].runs.push((i, d, d + l, s)),
                    }
                    s += l;
                } else if s < round - 1e-6 || dist(w[1], ring.at((s + l) % round.max(1e-9))) > 1e-3 {
                    // The overlap runs in the slot that is there already.
                    match other.last_mut() {
                        Some(x) if (x.1 - d).abs() < 1e-9 => x.1 = d + l,
                        _ => other.push((d, d + l)),
                    }
                }
                d += l;
            }
            extras.push(Extra { op: i, slot: Some(k), spans: other, mark: false });
        }
        // The jet stands where the next cut starts while it pierces, and the
        // head crosses from where one step left it to where the next begins.
        for i in (0..tracks.len()).rev() {
            if ops[i].kind == OpKind::Pierce && let Some(j) = tracks.get(i + 1).and_then(|t| t.first()).map(|x| x.1) {
                tracks[i] = vec![(0.0, j)];
            }
        }
        for i in 0..tracks.len() {
            if ops[i].kind == OpKind::Rapid {
                let from = i.checked_sub(1).and_then(|k| tracks[k].last()).map(|x| x.1.at);
                let to = tracks.get(i + 1).and_then(|t| t.first()).map(|x| x.1.at);
                let t = &mut tracks[i];
                if let (Some(f), Some(a)) = (t.first_mut(), from) {
                    f.1 = Jet { at: a, lean: [0.0; 2] };
                }
                if let (Some(l), Some(b)) = (t.last_mut(), to) {
                    l.1 = Jet { at: b, lean: [0.0; 2] };
                }
            }
        }
        let pieces = pieces_of(plan, &mut slots, sheet, colours);
        let mut edges = vec![sheet.outer.clone()];
        edges.extend(sheet.holes.iter().cloned());
        Model { thickness, kerf, kind, size: bbox_of(&sheet.outer), edges, slots, pieces, tracks, kinds: ops.iter().map(|o| o.kind).collect(), extras, starts }
    }

    /// A placed sheet's run, for the window and for `render`.
    pub fn of(plan: &SheetPlan, ops: &[Op], sheet: &[Placed], parts: &[Part], f: &SheetFormat, spec: &SheetSpec) -> Model {
        let colours: Vec<usize> = sheet.iter().map(|p| parts[p.part].color).collect();
        Model::new(plan, ops, &crate::remnant::sheet_outline(f), spec.thickness, 2.0 * crate::sheetsim::cut_radius(spec), spec.machine, &colours)
    }

    /// How many parts nothing holds any more at time `t`.
    pub fn parts_free(&self, t: f64) -> usize {
        self.pieces.iter().filter(|p| p.colour.is_some() && t >= p.free).count()
    }

    pub fn total(&self) -> f64 {
        self.starts.last().copied().unwrap_or(0.0)
    }

    /// The run at time `t` (a step owns its start, as in the flat view).
    pub fn at(&self, t: f64) -> Option<At> {
        let n = self.tracks.len();
        let op = self.starts[1..].partition_point(|&e| e <= t).min(n.checked_sub(1)?);
        let (a, b) = (self.starts[op], self.starts[op + 1]);
        let f = if b > a { ((t - a) / (b - a)).clamp(0.0, 1.0) } else { 1.0 };
        let track = &self.tracks[op];
        let gone = track.last().map_or(0.0, |x| x.0) * f;
        let over = t >= self.total();
        // SM7: up, across, down; and up once the sheet is done.
        let raised = if over {
            RAISED
        } else if self.kinds[op] == OpKind::Rapid && track.last().is_some_and(|x| x.0 > 1e-6) {
            let k = (f.min(1.0 - f) / RAISING).min(1.0);
            RAISED * k * k * (3.0 - 2.0 * k)
        } else {
            0.0
        };
        let mut jet = track_at(track, gone);
        if over {
            jet.lean = [0.0; 2];
        }
        Some(At { op, jet, raised, gone, over })
    }

    /// Are any of the sheet's cuts at an angle?
    pub fn tilts(&self) -> bool {
        self.slots.iter().any(|s| s.tilted)
    }

    /// SM5: how far a part is lifted out at time `t`, mm.
    fn lifted(&self, piece: &Piece, t: f64, lift: bool) -> f64 {
        if !lift || piece.colour.is_none() || t < piece.free {
            return 0.0;
        }
        let secs = (self.total() / 100.0).clamp(0.5, 20.0);
        // The last part is free just as the run ends.
        let k = if t >= self.total() { 1.0 } else { ((t - piece.free) / secs).clamp(0.0, 1.0) };
        self.lift_height() * k * k * (3.0 - 2.0 * k)
    }

    fn lift_height(&self) -> f64 {
        (1.8 * self.thickness).max(0.02 * (self.size[2] - self.size[0]).min(self.size[3] - self.size[1])).max(8.0)
    }

    /// The box the plate and the table round it take on the picture from
    /// `cam`: [least, most].
    pub fn extent(&self, cam: &Camera) -> [[f64; 2]; 2] {
        let eye = Eye::new(cam);
        let m = self.rim();
        let [x0, y0, x1, y1] = self.size;
        let mut out = [[f64::MAX; 2], [f64::MIN; 2]];
        for x in [x0 - m, x1 + m] {
            for y in [y0 - m, y1 + m] {
                for z in [-self.thickness - WATER, self.lift_height()] {
                    let q = eye.flat([x, y, z]);
                    for i in 0..2 {
                        out[0][i] = out[0][i].min(q[i]);
                        out[1][i] = out[1][i].max(q[i]);
                    }
                }
            }
        }
        out
    }

    /// How far the table reaches past the sheet, mm.
    fn rim(&self) -> f64 {
        (0.03 * (self.size[2] - self.size[0]).max(self.size[3] - self.size[1])).clamp(8.0, 80.0)
    }
}

/// +1 when the scrap is on the left of the way the contour is cut.
fn scrap_left(c: &Contour) -> f64 {
    if (crate::kerf::signed_area2(&c.points) >= 0.0) == c.inner { 1.0 } else { -1.0 }
}

/// How far inside the slot, from the part's edge, the planned path runs: on
/// that edge when the control puts the jet beside it (KC2), in the middle
/// when the path is the jet's own.
fn on_line(c: &Contour, kerf: f64) -> f64 {
    if c.comp.system || c.comp.side == crate::kerf::Side::Off { kerf / 2.0 } else { 0.0 }
}

fn slot_of(c: &Contour, kerf: f64) -> Slot {
    let n = c.points.len();
    let mut upto = vec![0.0];
    for k in 0..n {
        upto.push(upto[k] + dist(c.points[k], c.points[(k + 1) % n]));
    }
    // A point's edges, past any of no length.
    let way = |k: usize, back: bool| {
        (0..n).map(|i| if back { (k + 2 * n - 1 - i) % n } else { (k + i) % n }).find(|&e| upto[e + 1] - upto[e] > 1e-9).map_or((k, [1.0, 0.0]), |e| (e, dir(c.points[e], c.points[(e + 1) % n])))
    };
    let s = scrap_left(c);
    let near = on_line(c, kerf);
    let tilt = |e: usize| c.tilt.as_ref().and_then(|t| t.edges.get(e)).copied().unwrap_or(0.0);
    let (mut part_side, mut scrap_side, mut leans) = (vec![], vec![], vec![]);
    for (k, &p) in c.points.iter().enumerate() {
        let ((i, di), (o, d_o)) = (way(k, true), way(k, false));
        let off = |by: f64| {
            let v = meeting(di, by, d_o, by, 3.0 * by.abs());
            [p[0] + v[0], p[1] + v[1]]
        };
        part_side.push(off(-s * near));
        scrap_side.push(off(s * (kerf - near)));
        leans.push(meeting(di, reach(tilt(i)), d_o, reach(tilt(o)), MOST_LEAN.to_radians().tan()));
    }
    let faces = (0..n)
        .map(|k| {
            let d = way(k, false).1;
            let l = left(d);
            let r = reach(tilt(way(k, false).0));
            // Square to the edge and to the jet beside it.
            let across = norm([l[0], l[1], r]);
            [mul(across, s), mul(across, -s)]
        })
        .collect();
    Slot { part_side, scrap_side, leans, faces, upto, tilted: c.tilt.as_ref().is_some_and(|t| t.steepest() > 0.0), body: 0, scrap: 0, done: f64::INFINITY, runs: vec![], punched: c.punch.is_some() }
}

/// The material between the cuts: the skeleton first, then each part and
/// each cut-out's scrap.
fn pieces_of(plan: &SheetPlan, slots: &mut [Slot], sheet: &Outline, colours: &[usize]) -> Vec<Piece> {
    let cs = &plan.contours;
    let held = |c: &Contour| !c.joints.is_empty() || c.end_micro.is_some_and(|m| m > 0.0) || c.overlap < -1e-6;
    // Numbers first: 0 the skeleton, then one per contour that has a part or
    // scrap inside.
    let body_of: std::collections::HashMap<usize, usize> = cs.iter().enumerate().filter(|(_, c)| !c.inner).map(|(k, c)| (c.part_no, k + 1)).collect();
    let boxes: Vec<[f64; 4]> = cs.iter().map(|c| bbox_of(&c.points)).collect();
    for (k, c) in cs.iter().enumerate() {
        if c.inner {
            slots[k].body = body_of.get(&c.part_no).copied().unwrap_or(0);
            slots[k].scrap = k + 1;
        } else {
            slots[k].body = k + 1;
            // In another part's cut-out: the smallest that holds it.
            let Some(&q) = c.points.first() else { continue };
            let inside = |j: usize| cs[j].inner && cs[j].part_no != c.part_no && {
                let (b, o) = (boxes[j], boxes[k]);
                b[0] <= o[0] && b[1] <= o[1] && b[2] >= o[2] && b[3] >= o[3] && point_in_poly(&cs[j].points, q)
            };
            slots[k].scrap = (0..cs.len()).filter(|&j| inside(j)).min_by(|&a, &b| crate::kerf::signed_area2(&cs[a].points).abs().total_cmp(&crate::kerf::signed_area2(&cs[b].points).abs())).map_or(0, |j| j + 1);
        }
    }
    let holes_in = |piece: usize| -> Vec<Vec<P>> { slots.iter().filter_map(|s| if s.body == piece && s.scrap != 0 && s.scrap != piece { None } else if s.scrap == piece { Some(s.scrap_side.clone()) } else { None }).collect() };
    let mut out = vec![{
        let mut holes: Vec<Vec<P>> = sheet.holes.clone();
        // Cut-outs of a part whose outside isn't cut open the skeleton.
        holes.extend(slots.iter().filter(|s| s.body == 0).map(|s| s.part_side.clone()));
        holes.extend(holes_in(0));
        Piece::new(sheet.outer.clone(), holes, None)
    }];
    for (k, c) in cs.iter().enumerate() {
        let s = &slots[k];
        let mut piece = if c.points.len() < 3 {
            Piece::gone()
        } else if c.inner {
            // Scrap narrower than the cut leaves nothing.
            let turned = (crate::kerf::signed_area2(&s.scrap_side) > 0.0) != (crate::kerf::signed_area2(&c.points) > 0.0);
            if turned { Piece::gone() } else { Piece::new(s.scrap_side.clone(), slots.iter().enumerate().filter(|(j, o)| *j != k && o.scrap == k + 1).map(|(_, o)| o.scrap_side.clone()).collect(), None) }
        } else {
            let holes = slots.iter().enumerate().filter(|(j, o)| *j != k && o.body == k + 1).map(|(_, o)| o.part_side.clone()).collect();
            Piece::new(s.part_side.clone(), holes, Some(colours.get(c.part_no.wrapping_sub(1)).copied().unwrap_or(0)))
        };
        piece.free = if held(c) { f64::INFINITY } else { s.done };
        out.push(piece);
    }
    out
}

/// The eye, worked out once per picture.
struct Eye {
    r: V3,
    u: V3,
    e: V3,
    light: V3,
}

impl Eye {
    fn new(cam: &Camera) -> Eye {
        let (r, u, e) = cam.basis();
        Eye { r, u, e, light: norm(add(add(mul(r, -0.45), mul(u, 0.75)), mul(e, 0.6))) }
    }
    fn flat(&self, p: V3) -> [f64; 2] {
        [dot(p, self.r), dot(p, self.u)]
    }
    fn lit(&self, n: V3) -> f64 {
        0.48 + 0.52 * dot(n, self.light).max(0.0)
    }
}

/// The named views: yaw and pitch, degrees.
pub const ISO: (f64, f64) = (24.0, 38.0);
pub const TOP: (f64, f64) = (0.0, 89.9);
pub const FRONT: (f64, f64) = (0.0, 14.0);
pub const SIDE: (f64, f64) = (-90.0, 14.0);
/// SM5: the plate is seen from above, never edge-on or from below.
pub const LOWEST: f64 = 8.0;
pub const HIGHEST: f64 = 89.9;

/// A camera `yaw` degrees round and `pitch` above the plate.
pub fn camera(yaw: f64, pitch: f64) -> Camera {
    Camera { yaw, pitch: pitch.clamp(LOWEST, HIGHEST), roll: 0.0, slide: 0.0 }
}

/// A point of the plate's top face on the picture.
pub fn flat(cam: &Camera, p: P) -> [f64; 2] {
    Eye::new(cam).flat([p[0], p[1], 0.0])
}

/// The point of the plate's top face seen at `q` on the picture.
pub fn on_plate(cam: &Camera, q: [f64; 2]) -> P {
    let (r, u, _) = cam.basis();
    let det = r[0] * u[1] - r[1] * u[0];
    [(q[0] * u[1] - q[1] * r[1]) / det, (r[0] * q[1] - u[0] * q[0]) / det]
}

/// How the run is looked at.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub cam: Camera,
    /// Pixels per mm, for what is drawn as a line and for the head's size.
    pub zoom: f64,
    /// SM5: parts nothing holds are lifted out.
    pub lift: bool,
    /// SM9: the plate see-through.
    pub glass: bool,
    pub night: bool,
}

/// A drawing in the picture's mm (x right, y up), in the order to paint it.
pub enum Draw {
    /// An area with holes, and the same as triangles.
    Area { rings: Vec<Vec<[f64; 2]>>, tris: Vec<[[f64; 2]; 3]>, rgba: Rgba },
    /// Flat four-cornered faces.
    Faces(Vec<([[f64; 2]; 4], Rgba)>),
    Line { pts: Vec<[f64; 2]>, closed: bool, rgba: Rgba, px: f32 },
    Dashed { pts: Vec<[f64; 2]>, rgba: Rgba, px: f32 },
    Dot { at: [f64; 2], px: f32, rgba: Rgba },
    /// The head, and how solid it is drawn (255: hides what is behind it).
    Solids(Vec<HeadFace>, u8),
}

/// The paint for the dark window, or the light one and an agent's picture.
struct Paint {
    plate: [f64; 3],
    wall: [f64; 3],
    bevel: [f64; 3],
    table: [f64; 3],
    water: Rgba,
    slat: [f64; 3],
    edge: Rgba,
    plan: Rgba,
    slot: Rgba,
    jet: Rgba,
}

fn paint(kind: MachineKind, night: bool) -> Paint {
    let wet = kind == MachineKind::Waterjet;
    if night {
        Paint { plate: [128.0, 138.0, 152.0], wall: [168.0, 178.0, 192.0], bevel: [250.0, 176.0, 84.0], table: [58.0, 66.0, 80.0], water: if wet { [16, 52, 78, 255] } else { [20, 23, 30, 255] }, slat: [84.0, 94.0, 108.0], edge: [16, 22, 32, 230], plan: [18, 26, 40, 120], slot: [12, 17, 26, 255], jet: if wet { [128, 224, 255, 255] } else { [255, 170, 70, 255] } }
    } else {
        Paint { plate: [196.0, 204.0, 214.0], wall: [150.0, 160.0, 174.0], bevel: [240.0, 158.0, 60.0], table: [150.0, 160.0, 172.0], water: if wet { [122, 176, 204, 255] } else { [92, 100, 112, 255] }, slat: [172.0, 182.0, 194.0], edge: [40, 50, 66, 230], plan: [40, 50, 66, 110], slot: [34, 42, 56, 255], jet: if wet { [0, 142, 205, 255] } else { [240, 110, 20, 255] } }
    }
}

fn rgba(base: [f64; 3], light: f64, a: u8) -> Rgba {
    let c = |v: f64| (v * light).clamp(0.0, 255.0) as u8;
    [c(base[0]), c(base[1]), c(base[2]), a]
}

fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// Faces with how near the eye they are.
type Sorted = Vec<(f64, [[f64; 2]; 4], Rgba)>;

fn sorted(mut v: Sorted) -> Draw {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    Draw::Faces(v.into_iter().map(|x| (x.1, x.2)).collect())
}

/// SM5–SM9: the run at time `t`, seen by `v`.
pub fn picture(m: &Model, t: f64, v: &View) -> Vec<Draw> {
    let mut out = vec![];
    let Some(mut now) = m.at(t) else { return out };
    if now.over && v.lift {
        // Clear of the parts lifted out.
        now.raised += m.lift_height();
    }
    let eye = Eye::new(&v.cam);
    let look = paint(m.kind, v.night);
    let deep = m.thickness;
    // On the picture: the plate's thickness, and a slot's width.
    let wall_px = deep * v.zoom * dot([0.0, 0.0, 1.0], eye.u).abs();
    let slot_px = m.kerf * v.zoom;
    let walls = wall_px >= THIN_WALL;
    let up = eye.lit([0.0, 0.0, 1.0]);
    let quad = |list: &mut Sorted, p: [V3; 4], n: V3, base: [f64; 3], a: u8| {
        if dot(n, eye.e) > 1e-6 {
            let mid = mul(add(add(p[0], p[1]), add(p[2], p[3])), 0.25);
            list.push((dot(mid, eye.e), p.map(|q| eye.flat(q)), rgba(base, eye.lit(n), a)));
        }
    };

    table(m, &eye, &look, &quad, &mut out);

    // What each slot has open by now, and where each piece is.
    let cut: Vec<Vec<(f64, f64)>> = m.slots.iter().map(|s| if s.punched { if t >= s.done { vec![(0.0, s.round())] } else { vec![] } } else { s.cut(now.op, now.gone) }).collect();
    let height: Vec<f64> = m.pieces.iter().map(|p| m.lifted(p, t, v.lift)).collect();
    // Scrap is taken away once it is free; parts stay.
    let there = |k: usize| k == 0 || m.pieces[k].colour.is_some() || t < m.pieces[k].free;
    let tint = |k: usize| -> [f64; 3] {
        match m.pieces[k].colour {
            Some(c) => {
                let (r, g, b) = crate::ui_parts::PALETTE[c % crate::ui_parts::PALETTE.len()];
                mix(look.plate, [f64::from(r), f64::from(g), f64::from(b)], if t >= m.pieces[k].free { 0.8 } else { 0.28 })
            }
            None => look.plate,
        }
    };
    let (top_a, wall_a) = if v.glass { (74, 205) } else { (255, 255) };
    // Walls are painted far to near by their middles, so a long one goes in
    // pieces: its middle says little about its ends.
    let longest = (3.0 * deep).max(0.01 * (m.size[2] - m.size[0]).max(m.size[3] - m.size[1]));
    let pieces = |l: f64| (l / longest).ceil().max(1.0) as u32;
    // One side of a slot, `z` mm up.
    let side = |list: &mut Sorted, s: &Slot, spans: &[(f64, f64)], part: bool, z: f64, solid: u8| {
        let ring = if part { &s.part_side } else { &s.scrap_side };
        let n = ring.len();
        for &(a, b) in spans {
            for (k, t0, t1) in s.edges(a, b).flat_map(|(k, t0, t1)| {
                let c = pieces((t1 - t0) * (s.upto[k + 1] - s.upto[k]));
                (0..c).map(move |i| (k, t0 + (t1 - t0) * f64::from(i) / f64::from(c), t0 + (t1 - t0) * f64::from(i + 1) / f64::from(c)))
            }) {
                let j = (k + 1) % n;
                let corner = |f: f64, z0: f64| {
                    let (p, h) = (lerp(ring[k], ring[j], f), lerp(s.leans[k], s.leans[j], f));
                    [p[0] - h[0] * z0, p[1] - h[1] * z0, z0 + z]
                };
                let base = if s.tilted && s.faces[k][0][2].abs() > 1e-6 { look.bevel } else { look.wall };
                quad(list, [corner(t0, 0.0), corner(t1, 0.0), corner(t1, -deep), corner(t0, -deep)], s.faces[k][usize::from(!part)], base, solid);
            }
        }
    };
    if walls {
        let ring_walls = |list: &mut Sorted, ring: &[P], sign: f64| {
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                let l = left(dir(a, b));
                let c = pieces(dist(a, b));
                for i in 0..c {
                    let (p, q) = (lerp(a, b, f64::from(i) / f64::from(c)), lerp(a, b, f64::from(i + 1) / f64::from(c)));
                    quad(list, [[p[0], p[1], 0.0], [q[0], q[1], 0.0], [q[0], q[1], -deep], [p[0], p[1], -deep]], [l[0] * sign, l[1] * sign, 0.0], look.wall, wall_a);
                }
            }
        };
        let out_of = |ring: &[P]| if crate::kerf::signed_area2(ring) > 0.0 { -1.0 } else { 1.0 };
        let mut list: Sorted = vec![];
        for ring in &m.edges[1..] {
            ring_walls(&mut list, ring, -out_of(ring));
        }
        for (s, c) in m.slots.iter().zip(&cut) {
            if height[s.body] == 0.0 {
                side(&mut list, s, c, true, 0.0, wall_a);
            }
            if there(s.scrap) {
                side(&mut list, s, c, false, 0.0, wall_a);
            }
        }
        out.push(sorted(list));
        // The sheet's own sides stand in front of every cut in it.
        let mut list: Sorted = vec![];
        ring_walls(&mut list, &m.edges[0], out_of(&m.edges[0]));
        out.push(sorted(list));
    }
    // The top faces, with the slots not cut yet closed.
    let area = |p: &Piece, z: f64, base: [f64; 3], a: u8| {
        let flat = |q: &P| eye.flat([q[0], q[1], z]);
        Draw::Area { rings: p.rings.iter().map(|r| r.iter().map(flat).collect()).collect(), tris: p.tris.iter().map(|t| [flat(&t[0]), flat(&t[1]), flat(&t[2])]).collect(), rgba: rgba(base, up, a) }
    };
    for (k, p) in m.pieces.iter().enumerate() {
        if height[k] == 0.0 && there(k) && !p.tris.is_empty() {
            out.push(area(p, 0.0, tint(k), top_a));
        }
    }
    let mut closed = vec![];
    let mut lines = vec![];
    let top = |pts: Vec<P>, z: f64| pts.into_iter().map(|q| eye.flat([q[0], q[1], z])).collect::<Vec<_>>();
    for (s, c) in m.slots.iter().zip(&cut) {
        let n = s.part_side.len();
        for (a, b) in s.uncut(c) {
            for (k, t0, t1) in s.edges(a, b) {
                let j = (k + 1) % n;
                let q = [lerp(s.part_side[k], s.part_side[j], t0), lerp(s.part_side[k], s.part_side[j], t1), lerp(s.scrap_side[k], s.scrap_side[j], t1), lerp(s.scrap_side[k], s.scrap_side[j], t0)];
                closed.push((q.map(|q| eye.flat([q[0], q[1], 0.0])), rgba(look.plate, up, top_a)));
            }
            lines.push(Draw::Line { pts: top(s.line(&s.part_side, a, b), 0.0), closed: false, rgba: look.plan, px: 1.0 });
        }
        let lifted = height[s.body] > 0.0;
        for &(a, b) in c {
            if slot_px >= THIN_SLOT {
                if there(s.scrap) || s.scrap == 0 {
                    lines.push(Draw::Line { pts: top(s.line(&s.scrap_side, a, b), 0.0), closed: false, rgba: look.edge, px: 1.0 });
                }
                if !lifted {
                    lines.push(Draw::Line { pts: top(s.line(&s.part_side, a, b), 0.0), closed: false, rgba: look.edge, px: 1.0 });
                }
            } else {
                lines.push(Draw::Line { pts: top(s.line(&s.part_side, a, b), 0.0), closed: false, rgba: look.slot, px: 1.6 });
            }
        }
    }
    if !closed.is_empty() {
        out.push(Draw::Faces(closed));
    }
    for ring in &m.edges {
        lines.push(Draw::Line { pts: top(ring.clone(), 0.0), closed: true, rgba: look.edge, px: 1.0 });
    }
    out.append(&mut lines);
    // Leads, loops and open lines: slots of their own through the scrap.
    for x in m.extras.iter().take_while(|x| x.op <= now.op) {
        // Those in a cut-out's scrap go with it.
        if x.slot.is_some_and(|k| !there(m.slots[k].scrap)) {
            continue;
        }
        for &(a, b) in &x.spans {
            let b = if x.op == now.op { b.min(now.gone) } else { b };
            let pts = stretch(&m.tracks[x.op], a, b);
            if pts.len() > 1 {
                let (c, px) = if x.mark { ([60, 190, 120, 255], 1.6) } else { (look.slot, slot_px.max(1.4) as f32) };
                out.push(Draw::Line { pts: top(pts, 0.0), closed: false, rgba: c, px });
            }
        }
    }
    // SM5: the parts lifted out, far ones first.
    let mut up_now: Vec<usize> = (0..m.pieces.len()).filter(|&k| height[k] > 0.0).collect();
    let near = |k: usize| dot([m.pieces[k].middle[0], m.pieces[k].middle[1], height[k]], eye.e);
    up_now.sort_by(|&a, &b| near(a).total_cmp(&near(b)));
    // One in front of the point being cut is seen through.
    let foot = eye.flat([now.jet.at[0], now.jet.at[1], 0.0]);
    let hides = |k: usize| !now.over && m.pieces[k].rings.first().is_some_and(|r| [0.0, -deep / 2.0, -deep].iter().any(|z| point_in_poly(&r.iter().map(|q| eye.flat([q[0], q[1], height[k] + z])).collect::<Vec<_>>(), foot)));
    for k in up_now {
        let (top_a, wall_a) = if hides(k) { (70, 90) } else { (top_a, wall_a) };
        if walls {
            let mut list: Sorted = vec![];
            for (s, c) in m.slots.iter().zip(&cut).filter(|(s, _)| s.body == k) {
                side(&mut list, s, c, true, height[k], wall_a);
            }
            out.push(sorted(list));
        }
        out.push(area(&m.pieces[k], height[k], tint(k), top_a));
        for r in &m.pieces[k].rings {
            out.push(Draw::Line { pts: top(r.clone(), height[k]), closed: true, rgba: look.edge, px: 1.0 });
        }
    }
    head(m, &now, v, &eye, &look, &mut out);
    out
}

/// The path of a step between `a` and `b` mm along it.
fn stretch(track: &[(f64, Jet)], a: f64, b: f64) -> Vec<P> {
    let b = b.min(track.last().map_or(0.0, |x| x.0));
    if b <= a {
        return vec![];
    }
    let mut out = vec![track_at(track, a).at];
    out.extend(track.iter().filter(|x| x.0 > a + 1e-9 && x.0 < b - 1e-9).map(|x| x.1.at));
    out.push(track_at(track, b).at);
    out
}

/// The table under the plate: a tank of water with slats for a waterjet,
/// slats over a dark bed otherwise.
fn table(m: &Model, eye: &Eye, look: &Paint, quad: &impl Fn(&mut Sorted, [V3; 4], V3, [f64; 3], u8), out: &mut Vec<Draw>) {
    let g = m.rim();
    let [x0, y0, x1, y1] = [m.size[0] - g, m.size[1] - g, m.size[2] + g, m.size[3] + g];
    let (z, low) = (-m.thickness, -m.thickness - WATER);
    let ring = |d: f64, z: f64| [[x0 - d, y0 - d, z], [x1 + d, y0 - d, z], [x1 + d, y1 + d, z], [x0 - d, y1 + d, z]];
    let frame = (0.35 * g).max(3.0);
    let floor = ring(0.0, low).map(|p| eye.flat(p));
    out.push(Draw::Faces(vec![(floor, look.water)]));
    let mut list: Sorted = vec![];
    let (inner, inner_low, outer, outer_low) = (ring(0.0, z), ring(0.0, low), ring(frame, z), ring(frame, low));
    let ways = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]];
    for k in 0..4 {
        let j = (k + 1) % 4;
        quad(&mut list, [inner[k], inner[j], inner_low[j], inner_low[k]], mul(ways[k], -1.0), look.table, 255);
    }
    let slats = ((x1 - x0) / SLAT_STEP).floor().min(400.0) as usize;
    for i in 0..slats {
        let x = x0 + (x1 - x0) * (i as f64 + 0.5) / slats as f64;
        let (a, b) = (x - SLAT_WIDTH / 2.0, x + SLAT_WIDTH / 2.0);
        for (at, n) in [(a, [-1.0, 0.0, 0.0]), (b, [1.0, 0.0, 0.0])] {
            quad(&mut list, [[at, y0, z], [at, y1, z], [at, y1, low], [at, y0, low]], n, look.slat, 255);
        }
        quad(&mut list, [[a, y0, z], [b, y0, z], [b, y1, z], [a, y1, z]], [0.0, 0.0, 1.0], look.slat, 255);
    }
    // Only their order along the eye's level direction matters.
    out.push(sorted(list));
    let mut list: Sorted = vec![];
    for k in 0..4 {
        let j = (k + 1) % 4;
        quad(&mut list, [outer[k], outer[j], outer_low[j], outer_low[k]], ways[k], look.table, 255);
        quad(&mut list, [outer[k], outer[j], inner[j], inner[k]], [0.0, 0.0, 1.0], look.table, 255);
    }
    out.push(sorted(list));
}

/// SM8: the jet and the head over it.
fn head(m: &Model, now: &At, v: &View, eye: &Eye, look: &Paint, out: &mut Vec<Draw>) {
    let kind = m.kinds[now.op];
    let jet = now.jet;
    let on = !now.over && matches!(kind, OpKind::Cut | OpKind::Pierce | OpKind::Mark);
    // Full size, but never lost on a large sheet nor over the whole view.
    let tall = HEAD_TALL * v.zoom.max(1e-9);
    let size = if tall < 110.0 { 110.0 / tall } else { (360.0 / tall).clamp(0.55, 1.0) };
    if !now.over && kind == OpKind::Rapid {
        let track = &m.tracks[now.op];
        out.push(Draw::Dashed { pts: track.iter().map(|x| eye.flat([x.1.at[0], x.1.at[1], 0.0])).collect(), rgba: with(look.jet, 190), px: 1.2 });
    }
    // The cut being made: bright behind the head.
    if on && kind != OpKind::Pierce {
        let pts = stretch(&m.tracks[now.op], (now.gone - 60.0 / v.zoom.max(1e-9)).max(0.0), now.gone);
        if pts.len() > 1 {
            out.push(Draw::Line { pts: pts.into_iter().map(|q| eye.flat([q[0], q[1], 0.0])).collect(), closed: false, rgba: with(look.jet, 150), px: 2.0 });
        }
    }
    if on {
        let width = (m.kerf * v.zoom).clamp(2.0, 60.0) as f32;
        let low = if kind == OpKind::Mark { 0.0 } else { -m.thickness };
        if kind != OpKind::Mark {
            // Through the plate and on into the water.
            out.push(Draw::Line { pts: vec![eye.flat(jet.point(0.0)), eye.flat(jet.point(low))], closed: false, rgba: with(look.jet, 170), px: width });
            out.push(Draw::Line { pts: vec![eye.flat(jet.point(low)), eye.flat(jet.point(low - WATER))], closed: false, rgba: with(look.jet, 90), px: width });
            out.push(Draw::Dot { at: eye.flat(jet.point(low - WATER)), px: width * 1.6 + 1.0, rgba: with(look.jet, 60) });
        }
        out.push(Draw::Line { pts: vec![eye.flat(jet.point(STAND_OFF * size)), eye.flat(jet.point(0.0))], closed: false, rgba: look.jet, px: width });
        out.push(Draw::Dot { at: eye.flat(jet.point(0.0)), px: width * 0.9 + 2.0, rgba: with(look.jet, 110) });
    }
    let foot = [jet.at[0], jet.at[1], now.raised];
    let solids = if m.kind == MachineKind::Waterjet { waterjet_head(foot, jet.axis(), size) } else { head_solids(foot, jet.axis(), size) };
    let cam = Camera { slide: 0.0, roll: 0.0, ..v.cam };
    // Seen from above the head stands over its own cut: it fades, and the
    // point it cuts shows through.
    let fade = ((v.cam.pitch - 52.0) / 22.0).clamp(0.0, 1.0);
    out.push(Draw::Solids(shade(&cam, solids, v.night), (255.0 - 205.0 * fade) as u8));
    if fade > 0.0 {
        let at = eye.flat(jet.point(now.raised));
        out.push(Draw::Dot { at, px: 5.5, rgba: [255, 255, 255, (230.0 * fade) as u8] });
        out.push(Draw::Dot { at, px: 3.5, rgba: with(look.jet, (255.0 * fade) as u8) });
    }
}

fn with(c: Rgba, a: u8) -> Rgba {
    [c[0], c[1], c[2], a]
}

/// SM8: a tilting waterjet head: the nozzle, mixing chamber and valve turn
/// about the point the jet goes in; the column over their pivot stays upright
/// and an arm joins the two.
fn waterjet_head(foot: V3, axis: V3, g: f64) -> Vec<Vec<Facet>> {
    // Square to the tool, the same way round however little it leans.
    let e1 = norm(add([1.0, 0.0, 0.0], mul(axis, -axis[0])));
    let f = (axis, e1, cross3(axis, e1));
    let on = |z: f64, x: f64, y: f64| add(add(foot, mul(axis, z * g)), add(mul(f.1, x * g), mul(f.2, y * g)));
    let ring = |z0: f64, z1: f64, r0: f64, r1: f64, fin: Finish| head_ring(on(z0, 0.0, 0.0), f, r0 * g, r1 * g, (z1 - z0) * g, fin);
    let level = ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let pivot = on(196.0, 0.0, 0.0);
    let above = |z: f64, x: f64| add(pivot, [x * g, 0.0, z * g]);
    // The arm: from the valve's side up to the column's.
    let (a, b) = (on(196.0, 25.0, 0.0), above(104.0, 34.0));
    let way = add(b, mul(a, -1.0));
    let along = norm(way);
    let e2 = norm(cross3(along, if along[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }));
    let arm = head_box(a, (along, e2, cross3(along, e2)), 16.0 * g, 44.0 * g, dot(way, way).sqrt(), Finish::Body);
    vec![
        ring(STAND_OFF, 6.0, 2.2, 3.6, Finish::Trim),
        ring(6.0, 72.0, 3.6, 3.6, Finish::Trim),
        ring(72.0, 88.0, 6.5, 10.0, Finish::Chrome),
        ring(88.0, 104.0, 13.0, 13.0, Finish::Chrome),
        ring(104.0, 142.0, 15.0, 15.0, Finish::Body),
        head_box(on(118.0, -26.0, 0.0), f, 26.0 * g, 10.0 * g, 10.0 * g, Finish::Chrome),
        ring(142.0, 156.0, 18.0, 18.0, Finish::Band),
        ring(156.0, 236.0, 21.0, 21.0, Finish::Body),
        ring(236.0, 250.0, 14.0, 14.0, Finish::Cap),
        arm,
        head_ring(above(82.0, 0.0), level, 40.0 * g, 40.0 * g, 14.0 * g, Finish::Chrome),
        head_box(above(96.0, 0.0), level, 84.0 * g, 72.0 * g, 110.0 * g, Finish::Body),
    ]
}

#[cfg(test)]
#[path = "cut3d/tests.rs"]
mod tests;
