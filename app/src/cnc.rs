//! Cutting sequence, cost estimate and a simple ISO (G-code) machine program
//! for one nested sheet. Speeds, pierce times and the time of every move come
//! from the machine's files (`techtable`, `cuttime`).

use crate::ct1::HoleOrder;
use crate::engine::cutorder::{HoleAt, Step};
use crate::leads::LeadRec;
use crate::nest::{perimeter, CutQuality, LeadType, Part, PartTech, Placed, SheetSpec, P};

pub const THICKNESSES: [f64; 7] = [1.0, 2.0, 3.0, 5.0, 8.0, 10.0, 15.0];

/// Typical fibre-laser cutting speed (mm/min), used only when the machine
/// file gives no speed at all (estimate), by the material's kind.
pub fn cut_speed(material: usize, t: f64) -> f64 {
    use crate::engine::material::Kind;
    let table: [[f64; 7]; 3] = [
        [20000.0, 9000.0, 5000.0, 3000.0, 1800.0, 1300.0, 800.0],
        [22000.0, 10000.0, 4500.0, 2000.0, 900.0, 600.0, 300.0],
        [25000.0, 12000.0, 6000.0, 2500.0, 1000.0, 700.0, 400.0],
    ];
    // A thickness between two in the list (any can be typed, TH1) is read
    // in a straight line between them; outside the list, the nearest end.
    let row = &table[match crate::engine::material::kind(material) {
        Kind::MildSteel => 0,
        Kind::Stainless => 1,
        Kind::Aluminium => 2,
    }];
    let t = t.clamp(THICKNESSES[0], THICKNESSES[THICKNESSES.len() - 1]);
    let i = THICKNESSES.iter().position(|&x| x >= t - 1e-9).unwrap_or(THICKNESSES.len() - 1);
    if i == 0 || (THICKNESSES[i] - t).abs() < 1e-9 {
        return row[i];
    }
    let f = (t - THICKNESSES[i - 1]) / (THICKNESSES[i] - THICKNESSES[i - 1]);
    row[i - 1] + f * (row[i] - row[i - 1])
}

pub fn weight_kg(material: usize, area_mm2: f64, t: f64) -> f64 {
    area_mm2 * t * crate::engine::material::density(material) / 1.0e6
}

pub struct Contour {
    /// Pierce point (start of the lead-in path).
    pub lead_in: P,
    /// Lead-in path from the pierce point to points[0] (line, line+arc or arc).
    pub lead_path: Vec<P>,
    /// End of the lead-out (None = no lead-out) …
    pub lead_out: Option<P>,
    /// … and its whole path from the overlap point (straight, arc or arc + straight).
    pub lead_out_path: Vec<P>,
    /// Loops at sharp corners: (vertex index, extra points cut after that vertex).
    pub loops: Vec<(usize, Vec<P>)>,
    pub points: Vec<P>,
    pub inner: bool,
    pub part_no: usize,
    /// Micro-joints as (start, end) distances along the contour from points[0].
    pub joints: Vec<(f64, f64)>,
    /// Per joint, when the joint type has leads: (lead-out, lead-in) paths.
    pub joint_leads: Vec<(Vec<P>, Vec<P>)>,
    /// Cut by hand (picked in manual machining).
    pub manual: bool,
    /// Feed rate for this contour (mm/min), from the part's cut quality.
    pub feed: f64,
    /// Punched instead of cut (combined and punching machines): the tool and
    /// its hits.
    pub punch: Option<crate::machine::Punch>,
    /// Cut past the start by this much before the lead-out (CT1 B156), mm.
    pub overlap: f64,
    /// The contour starts at its first joint's lead-in and ends at that
    /// joint's lead-out (rule MJ5): the
    /// last joint closes the contour.
    pub closing: bool,
    /// Kerf compensation (KC1–KC6): the scrap side, the control's corrector,
    /// and whether `points`, the leads and the joints are already the offset
    /// path of the beam's centre (system compensation).
    pub comp: crate::kerf::ContourComp,
    /// The cut quality 1–12 the machine's tables use for this contour (AL1, TT8).
    pub quality: usize,
    /// Its machining time by kind, rapid to it not included (CTM1–CTM12).
    pub time: TimeSplit,
    /// Its pierces: one per beam run (CTM10); 0 when punched.
    pub pierces: usize,
    /// Which of its part's contours it is (cut holes first, outline last, as
    /// `PartTech::starts` and `lead_edits` count them).
    pub contour: usize,
    /// The lead record (0–7, by contour class) its leads were built from.
    pub lead_rec: usize,
    /// Its micro-joint at the end of the contour, mm (BL68: the machine's
    /// automatic end micro-joint by contour size); None = none.
    pub end_micro: Option<f64>,
    /// Its lead-in or lead-out end was placed by hand (LE1).
    pub lead_hand: bool,
    /// Where its lead-in and lead-out meet the drawn contour, and their ends
    /// (LE1, LE2): what a drag and part-info measure from, compensation or not.
    pub lead_spots: [crate::leads::LeadSpot; 2],
    /// Its points where the program its part was opened from ended one move
    /// and began the next (BL83): the LC5 post runs no arc past one.
    pub ends: Vec<P>,
    /// Those of `ends` that program marked as sharp corners (BL28).
    pub corners: Vec<P>,
    /// Both leads were built tangent to the cut for this process (LE14).
    pub smooth_join: bool,
    /// Cut at an angle (BEV1): how the head tilts along it. None: upright.
    pub tilt: Option<Box<crate::engine::bevel::Tilt>>,
}

/// A point of a part's drawing as a key to a tenth of a micron, so a point
/// placed on a sheet and taken back finds itself.
fn end_key(q: P) -> (i64, i64) {
    ((q[0] * 1e4).round() as i64, (q[1] * 1e4).round() as i64)
}

/// Point at distance `d` along the closed polyline `pts` (starting at pts[0]).
pub fn point_at(pts: &[P], d: f64) -> P {
    let n = pts.len();
    let mut acc = 0.0;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let l = dist(a, b);
        if acc + l >= d || i == n - 1 {
            let t = if l > 0.0 { ((d - acc) / l).clamp(0.0, 1.0) } else { 0.0 };
            return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        }
        acc += l;
    }
    pts[0]
}

/// `point_at` for many distances along one contour, in any order: the
/// lengths up to each point are added up once, and each point is then found
/// by halving instead of walking from the start.
pub struct Along<'a> {
    pts: &'a [P],
    /// `upto[i]`: the length from pts[0] to point i, summed edge by edge as
    /// `point_at` sums it (one more entry for the way back to pts[0]). Empty
    /// when a length isn't a number: `at` then walks like `point_at`.
    upto: Vec<f64>,
}

impl<'a> Along<'a> {
    pub fn new(pts: &'a [P]) -> Self {
        let n = pts.len();
        let mut upto = Vec::with_capacity(n + 1);
        let mut acc = 0.0;
        upto.push(acc);
        for i in 0..n {
            acc += dist(pts[i], pts[(i + 1) % n]);
            upto.push(acc);
        }
        if upto.iter().any(|l| l.is_nan()) {
            upto.clear();
        }
        Along { pts, upto }
    }

    /// The point at distance `d` along the contour: exactly `point_at(pts, d)`.
    pub fn at(&self, d: f64) -> P {
        let n = self.pts.len();
        if n == 0 || self.upto.is_empty() {
            return point_at(self.pts, d);
        }
        // The first edge whose end is at or past `d` (the sums never go
        // down), else the last edge.
        let i = self.upto[1..].partition_point(|&end| !(end >= d)).min(n - 1);
        let a = self.pts[i];
        let b = self.pts[(i + 1) % n];
        let l = dist(a, b);
        let t = if l > 0.0 { ((d - self.upto[i]) / l).clamp(0.0, 1.0) } else { 0.0 };
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    }
}

/// The points a closed contour's overlap runs through: on from its start
/// along `pts` for `overlap` mm, ending where the overlap ends (the start
/// itself not included). Empty for no overlap.
pub fn overlap_run(pts: &[P], overlap: f64) -> Vec<P> {
    let mut out = vec![];
    let n = pts.len();
    if overlap <= 0.0 || n < 2 {
        return out;
    }
    let mut left = overlap;
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let l = dist(a, b);
        if l >= left {
            out.push([a[0] + (b[0] - a[0]) * left / l, a[1] + (b[1] - a[1]) * left / l]);
            return out;
        }
        left -= l;
        out.push(b);
    }
    out
}

/// Points along a closed polyline at distances that never go backwards: one
/// pass over the edges for a whole walk (`point_at` starts from the
/// beginning every time).
struct Walker<'a> {
    pts: &'a [P],
    edge: usize,
    start: f64,
}

impl<'a> Walker<'a> {
    fn new(pts: &'a [P]) -> Self {
        Walker { pts, edge: 0, start: 0.0 }
    }

    /// The point at distance `d` from pts[0]; `d` at least the last asked.
    fn at(&mut self, d: f64) -> P {
        let n = self.pts.len();
        while self.edge + 1 < n {
            let l = dist(self.pts[self.edge], self.pts[(self.edge + 1) % n]);
            if self.start + l >= d {
                break;
            }
            self.start += l;
            self.edge += 1;
        }
        let (a, b) = (self.pts[self.edge], self.pts[(self.edge + 1) % n]);
        let l = dist(a, b);
        let t = if l > 0.0 { ((d - self.start) / l).clamp(0.0, 1.0) } else { 0.0 };
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    }
}

/// Sharp outer corners (interior angle at most this) get a loop (estimate).
pub const LOOP_MAX_ANGLE_DEG: f64 = 95.0;

/// VP5: does a corner loop's cut path leave the `w` × `h` sheet (not tested
/// when it has no size) or come within `clear` of one of `others` (the other
/// parts' contours)?
pub fn loop_clash(path: &[P], others: &[&[P]], w: f64, h: f64, clear: f64) -> bool {
    let off = |q: &P| q[0] < -0.01 || q[1] < -0.01 || q[0] > w + 0.01 || q[1] > h + 0.01;
    if w > 0.0 && h > 0.0 && path.iter().any(off) {
        return true;
    }
    path.windows(2).any(|s| others.iter().any(|o| (0..o.len()).any(|k| crate::nest::seg_seg_dist(s[0], s[1], o[k], o[(k + 1) % o.len()]) < clear)))
}

/// VP5: the corner loops on a sheet's plan that leave the sheet or run into
/// another part, as (contour from 1, placed part index, the corner).
pub fn loops_astray(plan: &SheetPlan, w: f64, h: f64, clear: f64) -> Vec<(usize, usize, P)> {
    let mut out = vec![];
    if plan.contours.iter().all(|c| c.loops.is_empty()) {
        return out;
    }
    let boxes: Vec<[f64; 4]> = plan.contours.iter().map(|o| bbox_of(&o.points)).collect();
    for (k, c) in plan.contours.iter().enumerate() {
        for (_, lp) in &c.loops {
            let Some(&v) = lp.last() else { continue };
            let path: Vec<P> = std::iter::once(v).chain(lp.iter().copied()).collect();
            let lb = bbox_of(&path);
            let near = |b: &[f64; 4]| !(b[0] > lb[2] + clear || lb[0] > b[2] + clear || b[1] > lb[3] + clear || lb[1] > b[3] + clear);
            let others: Vec<&[P]> = plan.contours.iter().zip(&boxes).filter(|(o, b)| o.part_no != c.part_no && near(b)).map(|(o, _)| o.points.as_slice()).collect();
            if loop_clash(&path, &others, w, h, clear) {
                out.push((k + 1, c.part_no.saturating_sub(1), v));
            }
        }
    }
    out
}

fn signed_area2(pts: &[P]) -> f64 {
    let n = pts.len();
    (0..n).map(|i| pts[i][0] * pts[(i + 1) % n][1] - pts[(i + 1) % n][0] * pts[i][1]).sum()
}

/// Does the contour run anticlockwise (its signed area is not negative)?
pub fn runs_ccw(pts: &[P]) -> bool {
    signed_area2(pts) >= 0.0
}

/// Interior angle (degrees) at vertex i, and whether the vertex is convex.
pub fn corner_at(pts: &[P], i: usize) -> (f64, bool) {
    corner_at_dir(pts, i, runs_ccw(pts))
}

/// `corner_at` for a contour whose direction is already known (`ccw` =
/// `runs_ccw(pts)`), for asking about many of its corners.
pub fn corner_at_dir(pts: &[P], i: usize, ccw: bool) -> (f64, bool) {
    let n = pts.len();
    let (pa, v, pb) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
    let a = norm([v[0] - pa[0], v[1] - pa[1]]);
    let b = norm([pb[0] - v[0], pb[1] - v[1]]);
    let cross = a[0] * b[1] - a[1] * b[0];
    let dot = (a[0] * b[0] + a[1] * b[1]).clamp(-1.0, 1.0);
    let turn = dot.acos().to_degrees(); // 0 = straight on
    let convex = if ccw { cross > 0.0 } else { cross < 0.0 };
    let interior = if convex { 180.0 - turn } else { 180.0 + turn };
    (interior, convex)
}

/// Nearest point on the closed polyline to `p`: (edge index, point, distance along the contour).
pub fn project_on(pts: &[P], p: P) -> (usize, P, f64) {
    let n = pts.len();
    let mut best = (0usize, pts[0], f64::MAX, 0.0);
    let mut acc = 0.0;
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let ab = [b[0] - a[0], b[1] - a[1]];
        let l2 = ab[0] * ab[0] + ab[1] * ab[1];
        let t = if l2 > 0.0 { (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let q = [a[0] + ab[0] * t, a[1] + ab[1] * t];
        let d = dist(p, q);
        if d < best.2 {
            best = (i, q, d, acc + l2.sqrt() * t);
        }
        acc += l2.sqrt();
    }
    (best.0, best.1, best.3)
}

/// Make the contour start at the point nearest `p` (inserting it if needed) —
/// used for lead-ins picked on an element.
pub fn start_at_point(mut pts: Vec<P>, p: P) -> Vec<P> {
    let (i, q, _) = project_on(&pts, p);
    let n = pts.len();
    let k = if dist(q, pts[i]) < 1e-6 {
        i
    } else if dist(q, pts[(i + 1) % n]) < 1e-6 {
        (i + 1) % n
    } else {
        pts.insert(i + 1, q);
        i + 1
    };
    pts.rotate_left(k);
    pts
}

/// Marking runs faster than cutting (estimate).
pub const MARK_SPEED_FACTOR: f64 = 2.0;

/// Lead angle against the contour, in degrees (original default 45°).
pub const LEAD_ANGLE_DEG: f64 = 45.0;

/// Zone 5 ("a given point") for automatic leads: the part-level caller passes
/// (0, 0); we use the sheet origin.
pub const LEAD_ZONE5_POINT: P = [0.0, 0.0];

/// The technology a part without its own is cut with: the machine's
/// automatic leads by contour class, no joints.
pub fn auto_tech() -> PartTech {
    PartTech { lead_in: 0.0, lead_out: 0.0, micro_joints: 0, joint_width: 0.0, quality: None, lead_type: LeadType::Machine, corner_start: true, position: 0, ..PartTech::default() }
}

/// Part `idx`'s machining on its own, at its drawing's origin (the Part view,
/// part-info): no sheet around it, so no sheet edge moves or shortens its
/// leads (VP3 applies on a sheet only).
pub fn plan_part(parts: &[Part], idx: usize, spec: &SheetSpec) -> SheetPlan {
    let (w, h) = parts[idx].bbox();
    let placed = Placed { part: idx, x: 0.0, y: 0.0, w, h, turns: 0, mirror: false, spin: Default::default() };
    plan(parts, &[placed], &SheetSpec { w: 0.0, h: 0.0, ..spec.clone() })
}

/// The eight lead records a part uses: the machine's tables (`LeadType::Machine`)
/// or one of the original's types with the part's own distances (our mapping:
/// Line → 5 inclined, Arc → 8 tangent arc in, LineArc → 13, Perpendicular → 1,
/// Corner → 10). Other shapes fall back to a perpendicular lead (contour 2).
pub fn lead_recs(tech: &PartTech, lq: &crate::leads::LeadQuality) -> [LeadRec; 8] {
    let Some(one) = type_rec(tech.lead_type, tech.lead_in.max(0.0), tech.lead_out.max(0.0)) else { return lq.recs };
    let one = LeadRec { overlap: tech.overlap, ..one };
    let mut r = [one; 8];
    r[6] = LeadRec { kind: 1, ..one };
    r[7].kind = 0;
    r
}

/// The lead record of a fixed shape with lead-in and lead-out `din`, `dout`
/// mm off the contour (our mapping, see `lead_recs`); `None` for `Machine`,
/// whose record comes from the machine's tables.
pub fn type_rec(k: LeadType, din: f64, dout: f64) -> Option<LeadRec> {
    let a = LEAD_ANGLE_DEG;
    Some(match k {
        LeadType::Machine => return None,
        LeadType::Line => LeadRec::new(5, (din, dout), (a, a), (0.0, 0.0)),
        LeadType::Arc => LeadRec::new(8, (din, dout), (a, a), (din, 0.0)),
        LeadType::LineArc => LeadRec::new(13, (din / 2.0, dout / 2.0), (0.0, 0.0), (din / 2.0, dout / 2.0)),
        LeadType::Perpendicular => LeadRec::new(1, (din, dout), (90.0, 90.0), (0.0, 0.0)),
        LeadType::Corner => LeadRec::new(10, (din, dout), (a, a), (0.0, 0.0)),
    })
}

/// A lead given its own shape `k` (LE9): `Machine` takes the machine
/// table's record for the contour's class (`table`); a fixed shape keeps how
/// far the lead it replaces reached off the contour (a laser lead's straight
/// part and arc together), and its overlap. A contour that had no lead takes
/// the table's reach, else the part defaults' (5 mm in, 2 mm out).
pub fn reshaped(old: LeadRec, k: LeadType, table: LeadRec) -> LeadRec {
    let reach = |r: &LeadRec| {
        let laser = matches!(r.kind, 12 | 13);
        let f = |d: f64, arc: f64| if laser { d + arc } else { d };
        (f(r.d_in, r.r_in), f(r.d_out, r.r_out))
    };
    let base = PartTech::default();
    let (mut din, mut dout) = if old.kind == 0 { (0.0, 0.0) } else { reach(&old) };
    if din <= 0.0 {
        (din, dout) = reach(&table);
    }
    if din <= 0.0 {
        (din, dout) = (base.lead_in, base.lead_out);
    }
    match type_rec(k, din, dout.max(0.0)) {
        Some(r) => LeadRec { overlap: old.overlap, ..r },
        None => table,
    }
}

fn bbox_of(pts: &[P]) -> [f64; 4] {
    pts.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}

/// Does a lead (anchored on contour `ci` of placed part `i` at `anchor`) cross a
/// contour, or start inside material? `all` = test every part on the sheet
/// (the original's lead overlap test, rule AL11); otherwise only its own part.
/// `boxes`: the edge boxes of every contour in `obst`, so only the edges near
/// the lead are looked at.
#[allow(clippy::too_many_arguments)]
fn lead_hits(path: &[P], anchor: P, i: usize, ci: usize, inner: bool, obst: &[([f64; 4], Vec<(Vec<P>, bool)>)], boxes: &[Vec<crate::leads::EdgeBoxes>], all: bool, tol: f64) -> bool {
    if path.len() < 2 {
        return false;
    }
    let lb = bbox_of(path);
    let free = if dist(path[0], anchor) > dist(path[path.len() - 1], anchor) { path[0] } else { path[path.len() - 1] };
    let trim = (10.0 * tol).max(0.05);
    for (j, (b, cs)) in obst.iter().enumerate() {
        if j != i && (!all || b[0] > lb[2] + tol || lb[0] > b[2] + tol || b[1] > lb[3] + tol || lb[1] > b[3] + tol) {
            continue;
        }
        let polys = cs.iter().zip(&boxes[j]).enumerate().filter(|(k, _)| j != i || *k != ci).map(|(_, (c, e))| (c.0.as_slice(), e));
        if crate::leads::path_hits_boxed(path, anchor, polys, trim) {
            return true;
        }
        if j == i {
            // Its own contour: a polyline only approximates arcs, so a lead arriving
            // tangentially may graze the chords next to its foot. Those first
            // 2 segment lengths (at most half the lead) don't count (our tolerance).
            let own = &cs[ci].0;
            let n = own.len();
            let seg = (0..n).map(|k| (own[k], own[(k + 1) % n])).map(|(a, b)| (dist(a, b), seg_dist(anchor, a, b))).min_by(|x, y| x.1.total_cmp(&y.1)).map_or(0.0, |x| x.0);
            let own_trim = (2.0 * seg).min(crate::leads::path_len(path) / 2.0).max(trim);
            if crate::leads::path_hits_boxed(path, anchor, [(own.as_slice(), &boxes[j][ci])], own_trim) {
                return true;
            }
        }
        // The free end must lie in scrap: outside every part's material; a hole's
        // lead inside its own hole.
        let outline = &cs[cs.len() - 1].0;
        if j == i && inner {
            if !crate::nest::point_in_poly(&cs[ci].0, free) {
                return true;
            }
        } else if crate::nest::point_in_poly(outline, free) {
            // In a hole of that part it is in scrap after all. A point above
            // or below a hole's box is not in the hole.
            let in_hole = cs[..cs.len() - 1].iter().zip(&boxes[j]).any(|(h, e)| !e.clear_in_y(free[1]) && crate::nest::point_in_poly(&h.0, free));
            if !in_hole {
                return true;
            }
        }
    }
    false
}

/// `lead_hits` as it was before the edge boxes: every edge of every contour
/// near the lead, one by one. Kept to check the quick test against.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn lead_hits_plain(path: &[P], anchor: P, i: usize, ci: usize, inner: bool, obst: &[([f64; 4], Vec<(Vec<P>, bool)>)], all: bool, tol: f64) -> bool {
    if path.len() < 2 {
        return false;
    }
    let lb = bbox_of(path);
    let free = if dist(path[0], anchor) > dist(path[path.len() - 1], anchor) { path[0] } else { path[path.len() - 1] };
    let trim = (10.0 * tol).max(0.05);
    for (j, (b, cs)) in obst.iter().enumerate() {
        if j != i && (!all || b[0] > lb[2] + tol || lb[0] > b[2] + tol || b[1] > lb[3] + tol || lb[1] > b[3] + tol) {
            continue;
        }
        let polys: Vec<&[P]> = cs.iter().enumerate().filter(|(k, _)| j != i || *k != ci).map(|(_, c)| c.0.as_slice()).collect();
        if crate::leads::path_hits(path, anchor, &polys, trim) {
            return true;
        }
        if j == i {
            let own = &cs[ci].0;
            let n = own.len();
            let seg = (0..n).map(|k| (own[k], own[(k + 1) % n])).map(|(a, b)| (dist(a, b), seg_dist(anchor, a, b))).min_by(|x, y| x.1.total_cmp(&y.1)).map_or(0.0, |x| x.0);
            let own_trim = (2.0 * seg).min(crate::leads::path_len(path) / 2.0).max(trim);
            if crate::leads::path_hits(path, anchor, &[own.as_slice()], own_trim) {
                return true;
            }
        }
        let outline = &cs[cs.len() - 1].0;
        let in_hole = cs[..cs.len() - 1].iter().any(|h| crate::nest::point_in_poly(&h.0, free));
        if j == i && inner {
            if !crate::nest::point_in_poly(&cs[ci].0, free) {
                return true;
            }
        } else if crate::nest::point_in_poly(outline, free) && !in_hole {
            return true;
        }
    }
    false
}

fn seg_dist(p: P, a: P, b: P) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if l2 > 0.0 { (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
    dist(p, [a[0] + ab[0] * t, a[1] + ab[1] * t])
}

/// Elements as (start, end) distances along the contour, from the break list.
fn element_spans(breaks: &[f64], per: f64) -> Vec<(f64, f64)> {
    if breaks.is_empty() {
        return vec![(0.0, per)];
    }
    let mut v: Vec<f64> = breaks.to_vec();
    if v[0] > 1e-9 {
        v.insert(0, 0.0);
    }
    v.push(per);
    v.windows(2).filter(|w| w[1] - w[0] > 1e-9).map(|w| (w[0], w[1])).collect()
}

/// Number of polyline segments between two distances along the contour.
fn segment_count(pts: &[P], s0: f64, s1: f64) -> usize {
    let n = pts.len();
    let mut acc = 0.0;
    let mut k = 0;
    for i in 0..n {
        let l = dist(pts[i], pts[(i + 1) % n]);
        if acc + l > s0 + 1e-9 && acc < s1 - 1e-9 {
            k += 1;
        }
        acc += l;
    }
    k
}

/// The vertex at distance `d` along the contour (nearest).
fn vertex_at_distance(pts: &[P], d: f64) -> usize {
    let n = pts.len();
    let mut acc = 0.0;
    let mut best = (0, f64::MAX);
    for i in 0..n {
        if (acc - d).abs() < best.1 {
            best = (i, (acc - d).abs());
        }
        acc += dist(pts[i], pts[(i + 1) % n]);
    }
    if (acc - d).abs() < best.1 {
        best = (0, 0.0);
    }
    best.0
}

/// Cut length of a planned contour: the contour less its micro-joint gaps,
/// plus its leads, loops, joint leads and overlap (a negative overlap = the
/// cut stops that much before its start, KC13).
pub fn contour_cut_len(c: &Contour) -> f64 {
    let per = perimeter(&c.points);
    let uncut: f64 = c.joints.iter().map(|j| j.1 - j.0).sum();
    let lead = if c.closing { 0.0 } else { crate::leads::path_len(&c.lead_path) };
    let joint_leads: f64 = c.joint_leads.iter().map(|(o, i)| crate::leads::path_len(o) + crate::leads::path_len(i)).sum();
    let loops: f64 = c
        .loops
        .iter()
        .map(|(i, l)| {
            let mut prev = c.points[*i];
            l.iter()
                .map(|q| {
                    let d = dist(prev, *q);
                    prev = *q;
                    d
                })
                .sum::<f64>()
        })
        .sum();
    per - uncut + lead + crate::leads::path_len(&c.lead_out_path) + loops + joint_leads + c.overlap
}

/// The beam's path for one contour, as the program cuts it (CTM1): each run
/// starts with a pierce and ends with the beam off; the head jumps from the
/// end of one run to the start of the next across a micro-joint. Follows
/// `program_mm`'s walk (lead-in, contour, joints with or without their own
/// leads, loops, overlap, lead-out).
pub fn beam_runs(c: &Contour) -> Vec<Vec<P>> {
    let mut runs: Vec<Vec<P>> = vec![];
    let mut run: Vec<P> = if c.lead_path.len() >= 2 { c.lead_path.clone() } else { vec![c.lead_in] };
    let n = c.points.len();
    if n == 0 {
        return vec![];
    }
    // Room for the whole contour, its overlap and lead-out in one go.
    run.reserve(n + 2 + c.lead_out_path.len());
    if dist(*run.last().unwrap(), c.points[0]) > 1e-6 {
        run.push(c.points[0]);
    }
    let mut events: Vec<f64> = Vec::with_capacity(n + 2 * c.joints.len() + 1);
    let mut vertex_at: Vec<f64> = Vec::with_capacity(n + 1);
    vertex_at.push(0.0);
    let mut acc = 0.0;
    for k in 0..n {
        acc += dist(c.points[k], c.points[(k + 1) % n]);
        events.push(acc);
        vertex_at.push(acc);
    }
    for j in &c.joints {
        events.push(j.0);
        events.push(j.1);
    }
    if c.overlap < 0.0 {
        let end = acc + c.overlap;
        events.retain(|&e| e < end - 1e-6);
        events.push(end);
    }
    events.sort_by(|a, b| a.partial_cmp(b).unwrap());
    events.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let mut prev = 0.0;
    let mut prev_pt = c.points[0];
    let mut walk = Walker::new(&c.points);
    let mut beam_on = true;
    let mut done_joint: Option<usize> = None;
    let mut ended = false;
    for d in events {
        let p = walk.at(d);
        let mid = (prev + d) / 2.0;
        let joint_k = c.joints.iter().position(|j| mid > j.0 && mid < j.1);
        if joint_k.is_some() && joint_k == done_joint {
            (prev, prev_pt) = (d, p);
            continue;
        }
        if let Some((out, back)) = joint_k.and_then(|k| c.joint_leads.get(k)).filter(|_| beam_on) {
            done_joint = joint_k;
            run.extend(out.iter().skip(1).copied());
            if c.closing && joint_k == Some(c.joints.len() - 1) {
                ended = true;
                break;
            }
            runs.push(std::mem::take(&mut run));
            run = back.iter().take(2).copied().collect();
            (prev, prev_pt) = (d, p);
            continue;
        }
        if joint_k.is_some() {
            if beam_on {
                runs.push(std::mem::take(&mut run));
                beam_on = false;
            }
        } else {
            if !beam_on {
                // Pierce again where the gap ends.
                run = vec![prev_pt];
                beam_on = true;
            }
            run.push(p);
            for (vi, pts) in &c.loops {
                if (vertex_at[*vi] - d).abs() < 1e-6 {
                    run.extend(pts.iter().copied());
                }
            }
        }
        (prev, prev_pt) = (d, p);
    }
    if !ended && beam_on {
        // The overlap runs on along the contour, round its curves too.
        run.extend(overlap_run(&c.points, c.overlap));
        run.extend(c.lead_out_path.iter().skip(1).copied());
    }
    if run.len() >= 2 {
        runs.push(run);
    }
    runs
}

/// One beam run of a contour, taken apart: what a post writes between a
/// pierce and the beam going off.
pub struct BeamPiece {
    /// Its lead-in, from the pierce to the cut (the contour's, or a joint's
    /// own); empty where it pierces on the cut.
    pub lead: Vec<P>,
    /// The cut along the contour, a joint's lead-out at its end included.
    pub cut: Vec<P>,
    /// How the contour runs on past its start, from `cut`'s end.
    pub past: Vec<P>,
    /// The contour's lead-out from there, its first point included; empty for
    /// none.
    pub out: Vec<P>,
}

/// A contour's beam runs (`beam_runs`) taken apart.
pub fn beam_pieces(c: &Contour) -> Vec<BeamPiece> {
    let runs = beam_runs(c);
    let n = runs.len();
    let over = overlap_run(&c.points, c.overlap);
    runs.into_iter()
        .enumerate()
        .map(|(k, mut cut)| {
            let own = if k == 0 { c.lead_path.len() } else { c.joint_leads.get(k - 1).map_or(0, |l| l.1.len().min(2)) };
            let lead = if own >= 2 && cut.len() > own { let rest = cut.split_off(own - 1); let mut l = std::mem::replace(&mut cut, rest); l.push(cut[0]); l } else { vec![] };
            // The last run goes on past the start and out, unless it ended
            // on a joint.
            let out = if c.lead_out_path.len() >= 2 { c.lead_out_path.clone() } else { vec![] };
            let more = over.len() + out.len().saturating_sub(1);
            let end = out.last().or(over.last());
            if k + 1 < n || more == 0 || cut.len() <= more || cut.last() != end {
                return BeamPiece { lead, cut, past: vec![], out: vec![] };
            }
            let mut past = cut.split_off(cut.len() - more);
            past.truncate(over.len());
            BeamPiece { lead, cut, past, out }
        })
        .collect()
}

/// Whether a contour's overlap runs on into a micro-joint: it would cut the
/// bridge the joint leaves.
pub fn overlap_cuts_joint(c: &Contour) -> bool {
    c.joints.iter().any(|j| j.0 < c.overlap)
}

/// Whether a contour's micro-joints have leads of their own: the beam goes
/// off and pierces again in the scrap at each.
pub fn joints_have_leads(c: &Contour) -> bool {
    c.closing || c.joint_leads.iter().any(|(o, i)| o.len() >= 2 || i.len() >= 2)
}

/// The kinds of time in a sheet's machining (CTM14), seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TimeSplit {
    pub cut: f64,
    pub mark: f64,
    pub rapid: f64,
    pub pierce: f64,
    /// Head up / down and beam off.
    pub head: f64,
}

impl std::ops::AddAssign for TimeSplit {
    fn add_assign(&mut self, o: TimeSplit) {
        self.cut += o.cut;
        self.mark += o.mark;
        self.rapid += o.rapid;
        self.pierce += o.pierce;
        self.head += o.head;
    }
}

impl TimeSplit {
    pub fn total(&self) -> f64 {
        self.cut + self.mark + self.rapid + self.pierce + self.head
    }
}

pub struct SheetPlan {
    pub contours: Vec<Contour>,
    /// Contours system compensation can't cut (fully or in part), our check:
    /// (part number, hole?, what).
    pub kerf_issues: Vec<(usize, bool, String)>,
    /// Beveled contours that can't be cut as they are (BEV9, BEV10): (part
    /// number, its contour, why). The sheet's program is refused.
    pub bevel_issues: Vec<(usize, usize, String)>,
    /// The open paths the parts make, in program order: their marking lines
    /// (from contours set to Mark) and the open lines they cut through (CS9).
    pub paths: Vec<OpenPath>,
    /// Per open path: how many contours are cut before it (program order).
    pub path_before: Vec<usize>,
    /// Cutouts left whole because another part sits in them on this sheet
    /// (HD11): (placed part from 1, its cut contour, the parts in it from 1).
    pub shred_held: Vec<(usize, usize, Vec<usize>)>,
    pub mark_len: f64,
    pub cut_len: f64,
    pub rapid_len: f64,
    pub pierces: usize,
    pub seconds: f64,
    /// `seconds` by kind (CTM14).
    pub times: TimeSplit,
    /// How this sheet is timed: its speeds and the machine's time settings.
    pub timing: Timing,
}

/// One thing a part's program makes (CO9): an open path, a marking line or
/// an open line cut through (its place in `SheetPlan::paths`), or a contour
/// (its place in `SheetPlan::contours`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    Path(usize),
    Contour(usize),
}

/// A path a part's program makes that isn't a closed contour (CO9): a
/// marking line, or an open line cut through the sheet (CS9).
#[derive(Clone, Debug, PartialEq)]
pub struct OpenPath {
    /// The placed part, from 1.
    pub part_no: usize,
    /// Its points on the sheet, from where it starts.
    pub pts: Vec<P>,
    /// Cut through at this quality (1–12) and speed (mm/min): pierced at its
    /// first point and cut to its last, with no lead-in, lead-out or kerf
    /// compensation (CS9). None: marked.
    pub cut: Option<(usize, f64)>,
    /// Its points where the program its part was opened from ended one move
    /// and began the next (BL83): no arc runs past one.
    pub ends: Vec<P>,
    /// Those of `ends` that program marked as sharp corners (BL28).
    pub corners: Vec<P>,
    /// That program ended this marking stroke on a plain move, not a
    /// LASTLINE (BL95).
    pub plain_end: bool,
    /// A shred line through a cutout's scrap (HD1), cut just before the cutout.
    pub shred: bool,
}

impl OpenPath {
    /// A marking line of part `part_no`.
    pub fn mark(part_no: usize, pts: Vec<P>) -> OpenPath {
        OpenPath { part_no, pts, cut: None, ends: vec![], corners: vec![], plain_end: false, shred: false }
    }
}

impl SheetPlan {
    /// The open paths of part `part_no` (from 1) the plan makes before its
    /// contour `k` (`path_before`) and not yet `written`, in plan order; they
    /// count as written now (CO9).
    pub fn paths_due(&self, part_no: usize, k: usize, written: &mut [bool]) -> Vec<usize> {
        let mut out = vec![];
        for (j, m) in self.paths.iter().enumerate() {
            if m.part_no == part_no && !written[j] && self.path_before.get(j).is_none_or(|&b| b <= k) {
                written[j] = true;
                out.push(j);
            }
        }
        out
    }

    /// What part `part_no` (from 1) makes, in program order (CO9): each
    /// open path before the contour the plan makes it before, any left after
    /// its last contour. A part's own program (the LC5 subprogram) writes it
    /// in this order.
    pub fn part_order(&self, part_no: usize) -> Vec<Made> {
        let mut written = vec![false; self.paths.len()];
        let mut out = vec![];
        for k in (0..self.contours.len()).filter(|&k| self.contours[k].part_no == part_no) {
            out.extend(self.paths_due(part_no, k, &mut written).into_iter().map(Made::Path));
            out.push(Made::Contour(k));
        }
        out.extend(self.paths_due(part_no, usize::MAX, &mut written).into_iter().map(Made::Path));
        out
    }

    /// The pierces of its open lines cut through (CS9): one each.
    fn open_pierces(&self) -> usize {
        self.paths.iter().filter(|p| p.cut.is_some()).count()
    }
}

/// How a sheet's machining is timed (MECHANICS "Machining time and speeds"):
/// its speeds (the machine's technology table or default speeds, CTM8–CTM10)
/// and the machine's time settings (accelerations, corners, head, CTM2–CTM12).
#[derive(Clone, Debug)]
pub struct Timing {
    pub speeds: crate::techtable::Speeds,
    pub settings: crate::cuttime::TimeSettings,
    rapid_acc: crate::cuttime::Accel,
    line_acc: crate::cuttime::Accel,
}

impl Timing {
    pub fn for_spec(spec: &SheetSpec, mt: &crate::ct1::MachineTech) -> Timing {
        let files = &mt.speed_files;
        let keys = crate::techtable::Keys::for_spec(spec, files.gas);
        let mut speeds = crate::techtable::Speeds::resolve(files, &keys, mt.cut_speed, cut_speed(spec.material, spec.thickness), mt.mark_speed, mt.rapid_speed);
        // BL19: the record's film burning, else the machine's.
        speeds.vaporize = Some(speeds.vaporize.unwrap_or(mt.vaporize));
        let settings = files.time.clone();
        let rapid_acc = crate::cuttime::accel_for(&settings.rapid_acc, spec.thickness);
        let line_acc = crate::cuttime::accel_for(&settings.line_acc, spec.thickness);
        Timing { speeds, settings, rapid_acc, line_acc }
    }

    /// The cutting speed of a contour of quality `q`: the machine's (CTM8);
    /// with no machine speed at all, our typical laser speeds × the quality's
    /// factor (CQ3, estimate).
    pub fn feed(&self, q: CutQuality) -> f64 {
        match self.speeds.source {
            crate::techtable::SpeedSource::Estimate => self.speeds.cut_for(1) * q.speed_factor(),
            _ => self.speeds.cut_for(q.number()),
        }
    }

    /// A rapid move (CTM3), seconds.
    pub fn rapid(&self, a: P, b: P) -> f64 {
        crate::cuttime::rapid_secs(a, b, self.speeds.rapid, self.settings.rapid_straight, &self.rapid_acc) * self.settings.factors[crate::cuttime::F_RAPID]
    }

    /// A marking path (CTM9) with the head going down before and up after, seconds.
    pub fn mark(&self, path: &[P]) -> TimeSplit {
        let s = &self.settings;
        TimeSplit { mark: crate::cuttime::path_secs(path, self.speeds.mark, s.v90, &self.line_acc) * s.factors[crate::cuttime::F_MARK], head: s.head_down + s.head_up, ..Default::default() }
    }

    /// An open line cut through (CS9) at quality `quality` and speed `feed`:
    /// head down, one pierce, the cut along it, beam off and head up, as one
    /// beam run of a contour (CTM10, CTM11).
    pub fn open_cut(&self, path: &[P], quality: usize, feed: f64) -> TimeSplit {
        let s = &self.settings;
        TimeSplit {
            pierce: self.speeds.pierce_for(quality) * s.factors[crate::cuttime::F_PIERCE],
            cut: crate::cuttime::path_secs(path, feed, s.v90, &self.line_acc) * s.factors[crate::cuttime::F_CUT],
            head: s.cut_off + s.head_down + s.head_up,
            ..Default::default()
        }
    }

    /// One contour (CTM4, CTM5, CTM10–CTM12): head down, then each beam run —
    /// pierce, cut with the corner slow-downs, beam off — with the jumps over
    /// micro-joints between runs (head kept down), and the head up at the end.
    /// Also returns the contour's pierce count (its beam runs).
    pub fn contour(&self, c: &Contour) -> (TimeSplit, usize) {
        if let Some(p) = &c.punch {
            let mut t = TimeSplit::default();
            t.cut = p.hits.len() as f64 * crate::machine::HIT_SECONDS;
            for w in p.hits.windows(2) {
                t.rapid += self.rapid(w[0], w[1]);
            }
            return (t, 0);
        }
        self.cut_runs(c, &beam_runs(c))
    }

    /// `contour` for a cut contour whose beam runs (`beam_runs(c)`) are
    /// already worked out.
    fn cut_runs(&self, c: &Contour, runs: &[Vec<P>]) -> (TimeSplit, usize) {
        let s = &self.settings;
        let mut t = TimeSplit::default();
        let mut last: Option<P> = None;
        for run in runs {
            if let Some(e) = last {
                t.rapid += self.rapid(e, run[0]);
            }
            t += self.run(c, run);
            last = run.last().copied();
        }
        if !runs.is_empty() {
            t.head += s.head_down + s.head_up;
        }
        (t, runs.len())
    }

    /// One beam run of a contour (CTM10, CTM11): its pierce, the cut along
    /// it, and the beam going off at its end. Head down / up and the jumps
    /// between runs are the contour's (`contour`).
    pub fn run(&self, c: &Contour, run: &[P]) -> TimeSplit {
        let s = &self.settings;
        TimeSplit {
            pierce: self.speeds.pierce_for(c.quality) * s.factors[crate::cuttime::F_PIERCE],
            cut: crate::cuttime::path_secs(run, c.feed, s.v90, &self.line_acc) * s.factors[crate::cuttime::F_CUT],
            head: s.cut_off,
            ..Default::default()
        }
    }
}

/// Where the beam stops on a contour: the end of its last run (after the
/// lead-out, the overlap or the closing joint's lead-out). The next rapid
/// starts here.
pub fn beam_end(c: &Contour) -> P {
    beam_runs(c).last().and_then(|r| r.last().copied()).unwrap_or(c.lead_in)
}

fn dist(a: P, b: P) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn norm(v: P) -> P {
    let l = (v[0] * v[0] + v[1] * v[1]).sqrt().max(1e-9);
    [v[0] / l, v[1] / l]
}

/// Order parts nearest-first from the machine origin; inside each part cut its
/// contours in its cut order (CO8), the holes before the outer contour so the
/// part never drops early.
pub fn plan(parts: &[Part], placed: &[Placed], spec: &SheetSpec) -> SheetPlan {
    plan_manual(parts, placed, spec, &[])
}

/// A contour cut by hand (the original's manual machining, rule MM1: contours
/// labelled ##CNTMAN / ##MANINT / ##MANCOM). `contour` counts the part's holes
/// first, the outer contour last; `start` is where it was picked (sheet mm).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ManualCut {
    pub placed: usize,
    pub contour: usize,
    pub start: P,
    pub reverse: bool,
    /// A part taken whole by a sweep or a box (MM8, MM9): that command's
    /// number on the sheet (1, 2…), so undo takes the command back together.
    /// The part is cut whole there, in its own cut order; `contour` is its
    /// outline when it was taken and `start` its corner, and neither sets
    /// where a cut starts. `None` for one contour picked by a click (MM4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole: Option<u32>,
}

/// Contours of a placed part on the sheet: holes first, then the outer contour.
pub fn sheet_contours(part: &Part, pl: &Placed) -> Vec<(Vec<P>, bool)> {
    let g = part.geometry();
    let mut list: Vec<(Vec<P>, bool)> = g.holes.iter().map(|h| (h.iter().map(|&p| pl.map(p)).collect::<Vec<P>>(), true)).collect();
    list.push((g.outline.iter().map(|&p| pl.map(p)).collect(), false));
    list
}

/// The contour nearest a point within `tol` (sheet mm): (placed index, contour, point on it).
/// Like picking a contour on the sheet (rule MM4).
pub fn nearest_contour(parts: &[Part], placed: &[Placed], p: P, tol: f64) -> Option<(usize, usize, P)> {
    let mut best: Option<(usize, usize, P, f64)> = None;
    for (i, pl) in placed.iter().enumerate() {
        if p[0] < pl.x - tol || p[0] > pl.x + pl.w + tol || p[1] < pl.y - tol || p[1] > pl.y + pl.h + tol {
            continue;
        }
        for (ci, (pts, _)) in sheet_contours(&parts[pl.part], pl).iter().enumerate() {
            let (_, q, _) = project_on(pts, p);
            let d = dist(p, q);
            if d <= tol && best.is_none_or(|b| d < b.3) {
                best = Some((i, ci, q, d));
            }
        }
    }
    best.map(|b| (b.0, b.1, b.2))
}

/// The cutting jobs in order: manual picks first, as picked. Before a part's outer
/// contour, any of its holes not cut yet go first (a hole is every contour not
/// labelled ##EXTCUT, rule MM2, and holes are cut before
/// the outside so the part doesn't drop). A contour is cut once
/// (rule MM3). A picked hole, or a hole pulled in by a picked outside, first
/// cuts every part sitting in it, whole, so none drops with its scrap (CO2).
/// A part taken whole by a sweep or a box is cut whole at its place among
/// the picks (MM8, MM9). Then the rest automatically. Each part's contours
/// that aren't picked follow its own cut order (CO8, CO10): the holes set
/// by hand first (`hand` by part, from `hand_holes`), then the rest as the
/// machine's hole order `holes` orders them where the copy sits, from where
/// the head is (CO14, CO15), the outline last. A part cut whole, picked by
/// its outline or taken by a sweep or a box, orders its holes the same way.
pub fn cut_jobs(parts: &[Part], placed: &[Placed], hand: &[Vec<usize>], holes: &HoleOrder, order: &[usize], manual: &[ManualCut]) -> Vec<CutJob> {
    let mut jobs: Vec<CutJob> = vec![];
    let mut busy = vec![false; placed.len()];
    let pick = Picks { parts, placed, hand, holes, manual };
    for m in manual {
        if m.whole.is_some() && m.placed < placed.len() {
            // MM8, MM9: a part taken whole is cut here, what is left of it,
            // in its own cut order, each hole after the parts sitting in it.
            pick.cut_whole(m.placed, &mut jobs, &mut busy);
            continue;
        }
        if m.placed >= placed.len() || m.contour >= contour_count(parts, placed, m.placed) || job_done(&jobs, m.placed, m.contour) {
            continue;
        }
        if m.contour + 1 == contour_count(parts, placed, m.placed) {
            // The outside: the whole part, holes first (MM2).
            pick.cut_whole(m.placed, &mut jobs, &mut busy);
        } else {
            busy[m.placed] = true;
            pick.pull_in(m.placed, m.contour, &mut jobs, &mut busy);
            busy[m.placed] = false;
            jobs.push((m.placed, m.contour, Some((m.start, m.reverse))));
        }
    }
    for &i in order {
        for ci in pick.cuts(i, &jobs) {
            if !job_done(&jobs, i, ci) {
                jobs.push((i, ci, None));
            }
        }
    }
    jobs
}

/// Each part's cut order as the sheet makes it (CO8, CO9), by part number:
/// worked out once for each part placed on the sheet.
pub fn part_steps(parts: &[Part], placed: &[Placed]) -> Vec<Vec<Step>> {
    by_part(parts, placed, crate::engine::cutorder::sheet_steps)
}

/// Each part's holes set by hand in its cut order (CO3), as the sheet
/// numbers them, by part number.
pub fn hand_holes(parts: &[Part], placed: &[Placed]) -> Vec<Vec<usize>> {
    by_part(parts, placed, crate::engine::cutorder::sheet_hand_holes)
}

/// `f` of every part placed on the sheet, by part number, worked out once each.
fn by_part<T: Clone + Default>(parts: &[Part], placed: &[Placed], f: fn(&Part) -> T) -> Vec<T> {
    let mut out = vec![T::default(); parts.len()];
    let mut done = vec![false; parts.len()];
    for pl in placed {
        if !std::mem::replace(&mut done[pl.part], true) {
            out[pl.part] = f(&parts[pl.part]);
        }
    }
    out
}

/// One cut: placed part, contour (holes first, outside last), and for a
/// picked contour where it starts and whether it runs the other way.
pub type CutJob = (usize, usize, Option<(P, bool)>);

fn contour_count(parts: &[Part], placed: &[Placed], i: usize) -> usize {
    parts[placed[i].part].geometry().holes.len() + 1
}

fn job_done(jobs: &[CutJob], i: usize, ci: usize) -> bool {
    jobs.iter().any(|j| j.0 == i && j.1 == ci)
}

/// What a sheet's cutting jobs are made from: its parts, where they sit,
/// each part's holes set by hand (`hand_holes`), the machine's hole order
/// and the contours picked by hand.
struct Picks<'a> {
    parts: &'a [Part],
    placed: &'a [Placed],
    hand: &'a [Vec<usize>],
    holes: &'a HoleOrder,
    manual: &'a [ManualCut],
}

impl Picks<'_> {
    /// Placed part `i`'s holes not yet cut (`jobs`), then its outline (as
    /// `sheet_contours` numbers them), in its cut order (CO8, CO14), each
    /// once: the holes set by hand, then the others as the machine's hole
    /// order takes them where the copy sits, from where the head is.
    fn cuts(&self, i: usize, jobs: &[CutJob]) -> Vec<usize> {
        let pl = &self.placed[i];
        let list = sheet_contours(&self.parts[pl.part], pl);
        let n = list.len();
        // The holes set by hand still to cut: one the sheet has cut already
        // (picked in Manual cutting) has no place left in the part's run.
        let mut hand: Vec<usize> = vec![];
        for &c in &self.hand[pl.part] {
            if c + 1 < n && !hand.contains(&c) && !job_done(jobs, i, c) {
                hand.push(c);
            }
        }
        // The head after those holes, else where the sheet's last cut was
        // (CO14, CO27; MAC-61).
        let head = match hand.last() {
            Some(&c) => self.point(i, c, &list[c].0),
            None => self.head(jobs),
        };
        let rest: Vec<usize> = (0..n - 1).filter(|c| !hand.contains(c) && !job_done(jobs, i, *c)).collect();
        let found: Vec<HoleAt> = rest.iter().map(|&c| HoleAt::new(&list[c].0, self.start(i, c))).collect();
        let ordered = crate::engine::cutorder::hole_order(&found, pl.bbox4(), head, self.holes).into_iter().map(|k| rest[k]);
        hand.into_iter().chain(ordered).chain([n - 1]).collect()
    }

    /// Where placed part `i`'s contour `ci` starts when that is set by hand,
    /// on the sheet: picked in Manual cutting (a part taken whole by a sweep
    /// or a box sets no start, MM8), else set on the part (a lead moved by
    /// hand, a start picked on an element).
    fn start(&self, i: usize, ci: usize) -> Option<P> {
        let pl = &self.placed[i];
        let picked = self.manual.iter().find(|m| m.whole.is_none() && m.placed == i && m.contour == ci).map(|m| m.start);
        picked.or_else(|| crate::engine::cutorder::hand_start(&self.parts[pl.part], ci).map(|p| pl.map(p)))
    }

    /// The point of placed part `i`'s contour `ci` (`pts` on the sheet) the
    /// head is taken to stand at once it is cut: where it starts when that
    /// is set by hand, else the middle of its box (CO21; MAC-61).
    fn point(&self, i: usize, ci: usize, pts: &[P]) -> P {
        HoleAt::new(pts, self.start(i, ci)).at
    }

    /// Where the head is taken to be after `jobs`: at the point of the last
    /// contour cut (`point`), or at the sheet's origin before the first.
    fn head(&self, jobs: &[CutJob]) -> P {
        match jobs.last() {
            Some(&(_, _, Some((start, _)))) => start,
            Some(&(j, cj, None)) => {
                let pl = &self.placed[j];
                self.point(j, cj, &sheet_contours(&self.parts[pl.part], pl)[cj].0)
            }
            None => [0.0, 0.0],
        }
    }

    /// What is left of placed part `i`, in its cut order (CO8): each hole
    /// after the parts sitting in it, then the outside. A contour picked by
    /// hand keeps its start and direction.
    fn cut_whole(&self, i: usize, jobs: &mut Vec<CutJob>, busy: &mut [bool]) {
        busy[i] = true;
        let n = contour_count(self.parts, self.placed, i);
        for ci in self.cuts(i, jobs) {
            if job_done(jobs, i, ci) {
                continue;
            }
            if ci + 1 < n {
                self.pull_in(i, ci, jobs, busy);
            }
            let pick = self.manual.iter().find(|m| m.whole.is_none() && m.placed == i && m.contour == ci).map(|m| (m.start, m.reverse));
            jobs.push((i, ci, pick));
        }
        busy[i] = false;
    }

    /// CO2: every part sitting in hole `h` of placed part `i` is cut whole before
    /// that hole, or it drops with the hole's scrap uncut. `busy` marks the parts
    /// being cut, so parts moved over each other by hand can't loop.
    fn pull_in(&self, i: usize, h: usize, jobs: &mut Vec<CutJob>, busy: &mut [bool]) {
        let (parts, placed) = (self.parts, self.placed);
        let hole = sheet_contours(&parts[placed[i].part], &placed[i]).swap_remove(h).0;
        let lo = hole.iter().fold([f64::MAX; 2], |a, p| [a[0].min(p[0]), a[1].min(p[1])]);
        let hi = hole.iter().fold([f64::MIN; 2], |a, p| [a[0].max(p[0]), a[1].max(p[1])]);
        for (j, pl) in placed.iter().enumerate() {
            if j == i || busy[j] {
                continue;
            }
            // Parts never overlap, so one point of the outline in the hole puts the part in it.
            let Some(&first) = parts[pl.part].geometry().outline.first() else { continue };
            let q = pl.map(first);
            if q[0] >= lo[0] && q[0] <= hi[0] && q[1] >= lo[1] && q[1] <= hi[1] && crate::nest::point_in_poly(&hole, q) {
                self.cut_whole(j, jobs, busy);
            }
        }
    }
}

/// Where a cut contour's quality comes from (CQ1, CQ6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QualityFrom {
    /// Set on the contour by hand (CQ6).
    Hand,
    /// The part's own size-range row that holds the contour (CT1).
    SizeRange,
    /// The part's own quality.
    Part,
    /// The machine section's size band (MTL10, TT8).
    SizeBand,
    /// Nothing sets one: quality 3 (estimate).
    Fallback,
}

impl QualityFrom {
    /// For people and agents (part-info, Cut technology by size).
    pub fn label(self) -> &'static str {
        match self {
            QualityFrom::Hand => "by hand",
            QualityFrom::SizeRange => "part size range",
            QualityFrom::Part => "part",
            QualityFrom::SizeBand => "machine size band",
            QualityFrom::Fallback => "default",
        }
    }
}

/// A closed contour's size as the size ranges and bands measure it: the
/// radius of the circle with the same area, mm (CT1).
pub fn contour_radius(pts: &[P]) -> f64 {
    crate::nest::equivalent_radius(signed_area2(pts) / 2.0)
}

/// The cut quality of a closed contour `pts` of a part with technology
/// `tech` on the machine's tables `mt` (CQ1): the quality set on the contour
/// by hand, `hand` (CQ6); else the part's own size-range row for the
/// contour's equivalent radius; else the part's own quality; else, when the
/// part has no size ranges of its own, the machine's size band; else quality 3.
pub fn contour_quality(tech: &PartTech, mt: &crate::ct1::MachineTech, pts: &[P], hand: Option<CutQuality>) -> (CutQuality, QualityFrom) {
    if let Some(q) = hand {
        return (q, QualityFrom::Hand);
    }
    let r_eq = contour_radius(pts);
    if let Some(q) = crate::nest::quality_for_radius(&tech.cut_ranges, r_eq, 0.0) {
        return (q, QualityFrom::SizeRange);
    }
    if let Some(q) = tech.quality {
        return (q, QualityFrom::Part);
    }
    let own_ranges = tech.cut_ranges.iter().any(|c| c.on);
    match mt.band_quality(r_eq).and_then(CutQuality::new) {
        Some(q) if !own_ranges => (q, QualityFrom::SizeBand),
        _ => (CutQuality::FALLBACK, QualityFrom::Fallback),
    }
}

/// The cut quality of an open line a part cuts through (CS9): the quality
/// set on it by hand (CQ6), else its outline's (`outline`, CQ1), as the
/// original's programs cut them (estimated).
pub fn open_cut_quality(tech: &PartTech, mt: &crate::ct1::MachineTech, outline: &[P], hand: Option<CutQuality>) -> CutQuality {
    hand.unwrap_or_else(|| contour_quality(tech, mt, outline, None).0)
}

/// The marks and open lines cut through of a part (`Step::Mark` and
/// `Step::Open`, by their place in its drawing's lists) to make before its
/// next cut (CO9, CO32), following its cut order `steps`: those before the
/// first of its cuts not yet `cut`, and before its outline (`last`) every
/// one left. Each is given once: `marks` and `open` keep which are.
fn paths_to_make(steps: &[Step], cut: &[bool], marks: &mut [bool], open: &mut [bool], last: bool) -> Vec<Step> {
    let upto = steps.iter().position(|s| matches!(*s, Step::Cut(c) if !cut.get(c).copied().unwrap_or(true))).unwrap_or(steps.len());
    let mut due: Vec<Step> = steps[..upto].iter().copied().filter(|s| !matches!(s, Step::Cut(_))).collect();
    if last {
        due.extend((0..marks.len()).map(Step::Mark).chain((0..open.len()).map(Step::Open)));
    }
    due.retain(|s| match *s {
        Step::Mark(m) => m < marks.len() && !std::mem::replace(&mut marks[m], true),
        Step::Open(m) => m < open.len() && !std::mem::replace(&mut open[m], true),
        Step::Cut(_) => false,
    });
    due
}

/// The sheet's automatic part order: the parts in their order on the sheet
/// (CO31), or zone by zone, nearest first (CZ4, CZ5); either way a part
/// sitting in another part's hole goes before it (CO1). A box in Manual
/// cutting takes its parts in this order among themselves (MM9).
pub fn sheet_order(parts: &[Part], placed: &[Placed], spec: &SheetSpec) -> Vec<usize> {
    auto_order(parts, placed, spec, &crate::ct1::for_spec(spec))
}

/// How many other parts' boxes hold part `i`'s box (CO1): 0 for a part on
/// open sheet, 1 for one in another part's hole, 2 for a ring in a ring.
fn depth_in_others(placed: &[Placed], i: usize) -> usize {
    let p = &placed[i];
    placed.iter().enumerate().filter(|(j, o)| *j != i && o.contains([p.x, p.y]) && o.contains([p.x + p.w, p.y + p.h])).count()
}

fn auto_order(parts: &[Part], placed: &[Placed], spec: &SheetSpec, mt: &crate::ct1::MachineTech) -> Vec<usize> {
    if mt.sheet_order.as_placed {
        return placed_order(parts, placed);
    }
    let mut left: Vec<usize> = (0..placed.len()).collect();
    let mut order = Vec::new();
    let mut at: P = [0.0, 0.0];
    // A part nested inside another part's hole is cut before that part,
    // or it would drop with the scrap of the hole. With parts in holes of
    // parts in holes (rings in rings) the deepest goes first.
    // Where the parts sit does not change while they are ordered, so each
    // part's depth is counted once.
    let depths: Vec<usize> = (0..placed.len()).map(|i| depth_in_others(placed, i)).collect();
    let depth = |i: usize| depths[i];
    let inside_other = |i: usize| depth(i) > 0;
    // Zone by zone (rules CZ4, CZ5): the parts of each zone, nearest first,
    // with parts sitting in another part's hole before the rest.
    let zones = crate::ct1::zones(spec.w, spec.h, &mt.sheet_order);
    let mut zi = 0;
    while !left.is_empty() {
        while zi < zones.len() && !left.iter().any(|&i| crate::ct1::box_in_zone(placed[i].bbox4(), zones[zi])) {
            zi += 1;
        }
        let in_zone = |i: usize| zi >= zones.len() || crate::ct1::box_in_zone(placed[i].bbox4(), zones[zi]);
        let (k, _) = left
            .iter()
            .enumerate()
            .filter(|&(_, &i)| in_zone(i) || inside_other(i))
            .map(|(k, &i)| {
                let p = &placed[i];
                let first = -(depth(i) as f64) * 1e9;
                (k, first + dist(at, [p.x, p.y]))
            })
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .unwrap();
        let i = left.remove(k);
        at = [placed[i].x + placed[i].w, placed[i].y];
        order.push(i);
    }
    order
}

/// CO31: the parts in their order on the sheet (as nested, opened or placed),
/// each one sitting in another part's hole moved just before that part, so
/// the whole part is cut after it (CO1; the LC5 calls a part once). Parts in
/// holes of parts in holes go deepest first. A part merely inside another
/// part's box, not in one of its holes, keeps its place.
fn placed_order(parts: &[Part], placed: &[Placed]) -> Vec<usize> {
    // The parts sitting in each part's holes, in their order on the sheet.
    let inside: Vec<Vec<usize>> = placed
        .iter()
        .enumerate()
        .map(|(i, pl)| {
            let holes: Vec<(Vec<P>, [f64; 4])> = sheet_contours(&parts[pl.part], pl)
                .into_iter()
                .filter(|c| c.1)
                .map(|(h, _)| {
                    let b = h.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
                    (h, b)
                })
                .collect();
            if holes.is_empty() {
                return vec![];
            }
            placed
                .iter()
                .enumerate()
                .filter(|&(j, o)| {
                    // Parts never overlap, so one point of the outline in a hole puts the part in it.
                    let Some(&first) = parts[o.part].geometry().outline.first() else { return false };
                    let q = o.map(first);
                    j != i && holes.iter().any(|(h, b)| q[0] >= b[0] && q[0] <= b[2] && q[1] >= b[1] && q[1] <= b[3] && crate::nest::point_in_poly(h, q))
                })
                .map(|(j, _)| j)
                .collect()
        })
        .collect();
    fn visit(i: usize, inside: &[Vec<usize>], state: &mut [u8], order: &mut Vec<usize>) {
        if state[i] != 0 {
            return;
        }
        state[i] = 1;
        for &j in &inside[i] {
            visit(j, inside, state, order);
        }
        state[i] = 2;
        order.push(i);
    }
    let mut state = vec![0u8; placed.len()];
    let mut order = Vec::with_capacity(placed.len());
    for i in 0..placed.len() {
        visit(i, &inside, &mut state, &mut order);
    }
    order
}

/// Like `plan`, with some contours cut by hand first.
pub fn plan_manual(parts: &[Part], placed: &[Placed], spec: &SheetSpec, manual: &[ManualCut]) -> SheetPlan {
    let (plan, made, clear) = plan_with(parts, placed, spec, manual, &[]);
    // VP5: system compensation moves a loop with its corner and the other
    // parts' paths too, so a loop clear of the drawn parts can stray once the
    // paths are offset. The sheet is then planned again without those loops,
    // so their corners are offset as plain ones (the machine's corner
    // setting), as if they never had a loop.
    let astray = loops_astray(&plan, spec.w, spec.h, clear);
    if astray.is_empty() {
        return plan;
    }
    let skip: Vec<LoopKey> = astray
        .iter()
        .filter_map(|&(k, _, v)| {
            let j = plan.contours[k - 1].loops.iter().position(|l| l.1.last() == Some(&v))?;
            made[k - 1].get(j).copied()
        })
        .collect();
    let mut plan = if skip.is_empty() { plan } else { plan_with(parts, placed, spec, manual, &skip).0 };
    drop_astray_loops(&mut plan, spec.w, spec.h, clear);
    plan
}

/// A corner loop by where it is made: (placed part, contour, the corner's
/// point number on the drawn contour as cut).
type LoopKey = (usize, usize, usize);

/// The sheet's plan with no loop made at the corners in `skip`; with it, per
/// planned contour the corners its loops were made at (empty when system
/// compensation lost one of them), and the clearance a loop keeps (VP5).
fn plan_with(parts: &[Part], placed: &[Placed], spec: &SheetSpec, manual: &[ManualCut], skip: &[LoopKey]) -> (SheetPlan, Vec<Vec<LoopKey>>, f64) {
    // The machine's tables for this sheet's material and thickness (MTL1–MTL7).
    let mt = crate::ct1::for_spec(spec);
    let order = auto_order(parts, placed, spec, &mt);

    // Speeds and time settings for this sheet (CTM1–CTM16, TT1–TT10).
    let timing = Timing::for_spec(spec, &mt);
    let mut times = TimeSplit::default();
    let mut contours = Vec::new();
    let mut made: Vec<Vec<LoopKey>> = vec![];
    let mut cut_len = 0.0;
    let mut rapid_len = 0.0;
    let mut paths: Vec<OpenPath> = vec![];
    let mut mark_len = 0.0;
    let mut path_before: Vec<usize> = vec![];
    let mut pos: P = [0.0, 0.0];
    // Each part's cut order (CO8, CO9): the jobs follow it, and its marks
    // are made at their place in it.
    let steps = part_steps(parts, placed);
    let jobs = cut_jobs(parts, placed, &hand_holes(parts, placed), &mt.hole_order, &order, manual);
    let mut marked = vec![false; placed.len()];
    let auto_tech = auto_tech();
    let tol = mt.leads.lin_tol;
    // Kerf compensation for this sheet's material and thickness (KC1–KC14).
    let cutter_r = crate::kerf::cutter_radius(&mt);
    let sys_opts = crate::kerf::SystemOpts { corners: mt.comp.corners(), lead_mode: mt.comp.lead_mode, joint_mode: mt.comp.joint_mode, tol: tol.clamp(1e-4, 0.01) };
    let mut kerf_issues: Vec<(usize, bool, String)> = vec![];
    // The sheet's parts as their bevels leave them (BEV8); None without any.
    let bevels = crate::engine::bevel::SheetBevels::new(parts, placed, spec, crate::engine::bevel::jet(&mt), mt.head_tilt);
    let mut bevel_issues: Vec<(usize, usize, String)> = vec![];
    // HD1: each part type's shred lines, made once, in part mm, one kerf
    // clear of its edges (HD6).
    let shreds: Vec<std::cell::OnceCell<Vec<crate::engine::shred::CutoutLines>>> = parts.iter().map(|_| Default::default()).collect();
    let mut shred_held: Vec<(usize, usize, Vec<usize>)> = vec![];
    // Every placed part's contours (holes first, outline last), for the leads' collision test.
    let obst: Vec<([f64; 4], Vec<(Vec<P>, bool)>)> = placed.iter().map(|pl| (pl.bbox4(), sheet_contours(&parts[pl.part], pl))).collect();
    // The edge boxes of each of those contours, so a lead is tested against
    // the edges near it only.
    let edge_boxes: Vec<Vec<crate::leads::EdgeBoxes>> = obst.iter().map(|o| o.1.iter().map(|c| crate::leads::EdgeBoxes::new(&c.0)).collect()).collect();
    // Per placed part: which of its contours are cut and its marks made.
    let mut cut_done: Vec<Vec<bool>> = obst.iter().map(|o| vec![false; o.1.len()]).collect();
    let mut mark_done: Vec<Vec<bool>> = placed.iter().map(|pl| vec![false; parts[pl.part].custom.as_ref().map_or(0, |g| g.marks.len())]).collect();
    // Each part's open lines cut through (CS9), with their qualities set by
    // hand, and which each placed part has cut.
    let open_cuts: Vec<Vec<(Vec<P>, Option<CutQuality>)>> = parts.iter().map(|p| if p.shape == crate::nest::Shape::Custom { p.custom.as_ref().map_or_else(Vec::new, |g| g.open_cut_paths()) } else { vec![] }).collect();
    let mut open_done: Vec<Vec<bool>> = placed.iter().map(|pl| vec![false; open_cuts[pl.part].len()]).collect();
    // Each part's qualities set by hand, by cut contour (CQ6).
    let hand: Vec<Vec<Option<CutQuality>>> = parts.iter().map(Part::cut_qualities).collect();
    // Each placed part's leads moved by hand, by cut contour: its own, or one
    // shared by the holes of its shape (LE1, LE8).
    let hand_leads = by_part(parts, placed, crate::engine::hand_leads);
    // Where the program each part was opened from ended its moves (BL83).
    let program_ends: Vec<std::collections::HashSet<(i64, i64)>> = parts.iter().map(|p| p.custom.as_ref().map_or_else(Default::default, |c| c.program_ends.iter().map(|&q| end_key(q)).collect())).collect();
    // And which of those ends it marked as sharp corners (BL28).
    let program_corners: Vec<std::collections::HashSet<(i64, i64)>> = parts.iter().map(|p| p.custom.as_ref().map_or_else(Default::default, |c| c.program_corners.iter().map(|&q| end_key(q)).collect())).collect();
    // Each part's first copy in the cut order: its automatic leads are placed
    // there, as it lies on the sheet, and every other copy takes the same
    // leads turned with it (AL14).
    let mut first_copy: Vec<Option<usize>> = vec![None; parts.len()];
    for &(i, _, _) in &jobs {
        first_copy[placed[i].part].get_or_insert(i);
    }
    for (i, ci, man) in jobs {
        let pl = &placed[i];
        let part = &parts[pl.part];
        // Parts without their own technology get the machine's automatic leads
        // (tables by contour class) and no joints.
        let base = part.tech.unwrap_or(auto_tech);
        let (mut pts, inner) = obst[i].1[ci].clone();
        // Holes and outline may have leads of their own (LE12).
        let side = base.side(inner);
        let tech = base.for_side(inner);
        // The contour's cut quality (CQ1, CQ6), which picks its leads (AL1),
        // kerf row (KC5), joint distance, speed (CTM8) and LC5 codes (BL22).
        let (cq, _) = contour_quality(&tech, &mt, &pts, hand[pl.part].get(ci).copied().flatten());
        let qn = cq.number();
        let feed = timing.feed(cq);
        let lq = mt.leads.quality(qn);
        // The part's marks due before this cut (CO9): with no order set by
        // hand, all of them before its first cut, while the part is still
        // held by the sheet.
        let due = paths_to_make(&steps[pl.part], &cut_done[i], &mut mark_done[i], &mut open_done[i], ci + 1 == cut_done[i].len());
        cut_done[i][ci] = true;
        if let Some(c) = &part.custom {
            for step in due {
                let (m, cut) = match step {
                    Step::Mark(m) => (&c.marks[m], None),
                    // CS9: cut through at its outline's quality, or its own.
                    Step::Open(m) => {
                        let (pts, q) = &open_cuts[pl.part][m];
                        let outline = obst[i].1.last().map_or(&[][..], |o| &o.0[..]);
                        let q = open_cut_quality(&base.for_side(false), &mt, outline, *q);
                        (pts, Some((q.number(), timing.feed(q))))
                    }
                    Step::Cut(_) => continue,
                };
                let pts: Vec<P> = m.iter().map(|&p| pl.map(p)).collect();
                if pts.len() < 2 {
                    continue;
                }
                let (ends_at, corners_at) = (&program_ends[pl.part], &program_corners[pl.part]);
                let mut ends: Vec<P> = m.iter().zip(&pts).filter(|(p, _)| ends_at.contains(&end_key(**p))).map(|(_, &q)| q).collect();
                // BL78: and where the program switched compensation off on it.
                if let Some(c) = &part.custom {
                    ends.extend(c.program_splits.iter().filter(|&&q| m.windows(2).any(|w| crate::nest::seg_dist(q, w[0], w[1]) <= 0.0075)).map(|&q| pl.map(q)));
                }
                let corners: Vec<P> = m.iter().zip(&pts).filter(|(p, _)| corners_at.contains(&end_key(**p))).map(|(_, &q)| q).collect();
                // BL95: a stroke the program ended on a plain move.
                let plain_end = cut.is_none() && part.custom.as_ref().is_some_and(|c| m.last().is_some_and(|&e| c.program_plain_ends.iter().any(|&q| end_key(q) == end_key(e))));
                rapid_len += dist(pos, pts[0]);
                let l: f64 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
                times.rapid += timing.rapid(pos, pts[0]);
                match cut {
                    Some((q, feed)) => {
                        cut_len += l;
                        times += timing.open_cut(&pts, q, feed);
                    }
                    None => {
                        mark_len += l;
                        times += timing.mark(&pts);
                    }
                }
                pos = *pts.last().unwrap();
                path_before.push(contours.len());
                paths.push(OpenPath { part_no: i + 1, pts, cut, ends, corners, plain_end, shred: false });
            }
        }
        // Marking and special texts are marked with the marking technology;
        // notes are not machined (rule T1). They have no place in the cut
        // order: they are made with the part's first cut (CO9).
        if !std::mem::replace(&mut marked[i], true) {
            let material = crate::engine::material::name_or(spec.material, "");
            for t in part.texts.iter().filter(|t| t.kind.machined()) {
                let txt = t.resolved(part, &material, spec.thickness, i + 1);
                for pts in t.sheet_strokes(&txt, pl, crate::nest::TEXT_ANGLE_STEP) {
                    rapid_len += dist(pos, pts[0]);
                    let l: f64 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
                    mark_len += l;
                    times.rapid += timing.rapid(pos, pts[0]);
                    times += timing.mark(&pts);
                    pos = *pts.last().unwrap();
                    path_before.push(contours.len());
                    paths.push(OpenPath::mark(i + 1, pts));
                }
            }
        }
        // BEV5, BEV7: a beveled contour has its own direction, start and
        // leads. No micro-joints, corner loops or shred lines (BEV13).
        if let Some(b) = bevels.as_ref().filter(|b| b.has(i, ci)) {
            let edit = hand_leads[pl.part].get(ci).copied().flatten();
            let pick = man.map(|m| m.0).or(edit.map(|e| pl.map(e.at))).or_else(|| tech.starts.iter().flatten().find(|s| s.0 as usize == ci).map(|s| pl.map(s.1)));
            let (class, circle) = crate::leads::classify(&pts, inner);
            let Some(cut) = b.plan(i, ci, pick, lead_recs(&tech, &lq)[class.rec()].overlap) else { continue };
            if let Some(why) = cut.issue {
                bevel_issues.push((i + 1, ci, why));
            }
            // The control puts the jet beside the path, on the scrap's side.
            let mut comp = crate::kerf::resolve(&mt.comp, spec.kerf, inner, qn, cutter_r, crate::kerf::side_for(&cut.pts, inner, true));
            comp.control |= comp.system;
            comp.system = false;
            let geo = crate::leads::LeadGeo { lead_in: if cut.lead_in.is_empty() { vec![cut.pts[0]] } else { cut.lead_in }, lead_out: cut.lead_out, overlap: cut.overlap };
            // BEV14: the jet has further to go through the plate.
            let feed = feed * cut.tilt.steepest().to_radians().cos();
            let mut con = Contour { lead_in: geo.lead_in[0], lead_spots: crate::leads::spots(&cut.pts, inner, circle, &geo, tol, true), lead_path: geo.lead_in, lead_out: geo.lead_out.last().copied(), lead_out_path: geo.lead_out, loops: vec![], points: cut.pts, inner, part_no: i + 1, joints: vec![], joint_leads: vec![], feed, manual: man.is_some(), punch: None, overlap: geo.overlap, closing: false, comp, quality: qn, time: TimeSplit::default(), pierces: 0, contour: ci, lead_rec: class.rec(), lead_hand: edit.is_some(), end_micro: None, ends: vec![], corners: vec![], smooth_join: false, tilt: Some(Box::new(cut.tilt)) };
            let runs = beam_runs(&con);
            (con.time, con.pierces) = timing.cut_runs(&con, &runs);
            times.rapid += timing.rapid(pos, con.lead_in);
            times += con.time;
            rapid_len += dist(pos, con.lead_in);
            cut_len += contour_cut_len(&con);
            pos = runs.last().and_then(|r| r.last().copied()).unwrap_or(con.lead_in);
            made.push(vec![]);
            contours.push(con);
            continue;
        }
        // HD1, HD9: a shredded cutout's lines are cut just before it, at its
        // quality and speed, while its scrap is still held all round. A
        // cutout that is punched has no scrap to shred.
        let shred_lines = (inner && part.tech.is_some_and(|t| t.shred.any()))
            .then(|| shreds[pl.part].get_or_init(|| crate::engine::shred::part_lines(part, 2.0 * cutter_r)).iter().find(|c| c.contour == ci))
            .flatten()
            .filter(|_| crate::machine::punch_for(spec.machine, &pts, inner).is_none());
        let mut shred_now = None;
        if let Some(cl) = shred_lines {
            // HD11: never through a part sitting in the cutout, or (moved
            // there with collision off) reaching into it or lying over it. A
            // part this one sits in, in its window, holds nothing.
            let hb = bbox_of(&pts);
            let held: Vec<usize> = (0..placed.len())
                .filter(|&j| j != i)
                .filter(|&j| {
                    let Some((o, holes)) = obst[j].1.split_last() else { return false };
                    let b = bbox_of(&o.0);
                    b[0] < hb[2] && hb[0] < b[2] && b[1] < hb[3] && hb[1] < b[3]
                        && (crate::nest::point_in_poly(&pts, o.0[0])
                            || crate::nest::contours_within(&o.0, &pts, 1e-6)
                            || crate::nest::inside_clash(&pts, &(o.0.clone(), holes.iter().map(|h| h.0.clone()).collect()), 1e-6))
                })
                .map(|j| j + 1)
                .collect();
            if held.is_empty() {
                shred_now = Some(cl);
            } else {
                shred_held.push((i + 1, ci, held));
            }
        }
        {
            // A manual pick sets the start and direction; then a lead moved by
            // hand (LE4); then a lead-in picked on an element; otherwise the
            // automatic placement by contour class.
            let own = hand_leads[pl.part].get(ci).copied().flatten();
            // A lead removed by hand stays off whoever picks the start (LE11).
            let removed = own.is_some_and(|e| e.off);
            let edit = own.filter(|_| man.is_none());
            let picked = tech.starts.iter().flatten().find(|s| s.0 as usize == ci).map(|s| pl.map(s.1)).filter(|_| edit.is_none());
            let (class, circle) = crate::leads::classify(&pts, inner);
            let recs = lead_recs(&tech, &lq);
            let zone = lq.zone_for(inner, (tech.position >= 1).then_some(tech.position as i32));
            // Leads deleted on this side alone (LE12): no lead unless one is
            // picked on an element or placed by hand with a shape or ends of
            // its own (a pierce only slid along stays bare, LE10).
            let bare = side.off && picked.is_none() && edit.is_none_or(|e| e.kind.is_none() && e.lead_in.is_none() && e.lead_out.is_none());
            let auto = tech.corner_start && !bare && man.is_none() && picked.is_none() && edit.is_none() && pts.len() >= 3;
            // AL15: with corner starts off the contour starts where it is
            // drawn (a program's part, where its leads were), with the lead
            // the tables give there.
            let kept = !tech.corner_start && !bare && man.is_none() && picked.is_none() && edit.is_none() && pts.len() >= 3;
            // AL18: there, a part opened from a program keeps the lead-in the
            // program cut each contour with, while its leads come from the
            // machine's tables.
            let program = if kept && tech.lead_type == LeadType::Machine { part.custom.as_ref().and_then(|c| c.program_lead(pl.unmap(pts[0]))) } else { None };
            // BL90: and the end micro-joint the program gave each contour.
            let program_joint = part.custom.as_ref().and_then(|c| c.program_end_joint(pl.unmap(pts[0])));
            let smooth = tech.smooth_leads.enabled(spec.machine, inner) && program.is_none() && edit.is_none() && !bare && !removed;
            let mut placement = None;
            if let Some((sp, rev)) = man {
                if rev {
                    pts.reverse();
                }
                pts = start_at_point(pts, sp);
            } else if let Some(e) = edit {
                pts = start_at_point(pts, pl.map(e.at));
            } else if let Some(mp) = picked {
                pts = start_at_point(pts, mp);
            } else if auto {
                // AL14: placed on the part's first copy as it lies on the
                // sheet; another copy takes that place on itself.
                let r = first_copy[pl.part].filter(|&r| obst[r].1.get(ci).is_some_and(|c| c.0.len() == pts.len())).unwrap_or(i);
                let (at_pts, at_circle) = if r == i { (&pts, circle) } else { (&obst[r].1[ci].0, crate::leads::classify(&obst[r].1[ci].0, inner).1) };
                let place = |records: &[LeadRec; 8]| crate::leads::place(at_pts, inner, class, at_circle, &lq, records, zone, LEAD_ZONE5_POINT, tol, mt.leads.ang_tol);
                // LE14: a sharp corner has no common tangent. Prefer an
                // element for a matched pair, keeping normal placement as
                // fallback when there isn't a long enough element.
                if smooth {
                    let mut edge = recs;
                    for r in &mut edge {
                        if matches!(r.kind, 10 | 11) && crate::leads::smooth_radii(*r, tol).is_some() {
                            r.kind = 9;
                        }
                    }
                    placement = place(&edge);
                }
                placement = placement.or_else(|| place(&recs));
                if r != i {
                    placement = placement.map(|p| crate::leads::Placement { at: pl.map(placed[r].unmap(p.at)), ..p });
                }
                if let Some(p) = placement {
                    pts = start_at_point(pts, p.at);
                }
            } else if kept {
                placement = crate::leads::at_start(&pts, inner, class, circle, &lq, &recs, mt.leads.ang_tol);
            }
            // Punching / combined machines: a standard shape is one hit, other
            // contours on a punching machine are nibbled (see machine.rs).
            if let Some(p) = crate::machine::punch_for(spec.machine, &pts, inner) {
                if let Some(&h) = p.hits.first() {
                    times.rapid += timing.rapid(pos, h);
                }
                for &h in &p.hits {
                    rapid_len += dist(pos, h);
                    pos = h;
                }
                let first = p.hits.first().copied().unwrap_or(pts[0]);
                let mut con = Contour { lead_in: first, lead_path: vec![], lead_out: None, lead_out_path: vec![], loops: vec![], points: pts, inner, part_no: i + 1, joints: vec![], joint_leads: vec![], feed, manual: man.is_some(), punch: Some(p), overlap: 0.0, closing: false, comp: Default::default(), quality: qn, time: TimeSplit::default(), pierces: 0, contour: ci, lead_rec: class.rec(), lead_hand: false, lead_spots: Default::default(), end_micro: None, ends: vec![], corners: vec![], smooth_join: false, tilt: None };
                (con.time, con.pierces) = timing.contour(&con);
                times += con.time;
                contours.push(con);
                made.push(vec![]);
                continue;
            }
            // The lead record: the placement's, else the one a lead moved by
            // hand was built from (LE4), else the class's. An automatic
            // placement that found nothing gets no lead (AL3); a corner
            // type away from a corner is built perpendicular (our choice).
            let lead_rec = placement.map_or(edit.map_or(class.rec(), |e| (e.rec as usize).min(7)), |p| p.rec);
            let mut rec = recs[lead_rec];
            // A lead given its own shape on the Part view (LE9).
            if let Some(k) = edit.and_then(|e| e.kind) {
                rec = reshaped(rec, k, lq.recs[lead_rec]);
            }
            // No lead: found no place (AL3), deleted on this side (LE12), or
            // removed from this contour by hand (LE11).
            if ((auto || kept) && placement.is_none()) || bare || removed {
                rec.kind = 0;
            }
            let at_corner = |q: &[P]| (corner_at(q, 0).0 - 180.0).abs() > crate::nest::ELEMENT_CORNER_DEG;
            if matches!(rec.kind, 10 | 11) && !placement.is_some_and(|p| p.corner) && !at_corner(&pts) {
                rec.kind = 1;
            }
            let mut hand = edit.map_or_else(crate::leads::Hand::default, |e| crate::leads::Hand { lead_in: e.lead_in, lead_out: e.lead_out });
            // AL18: from the program's pierce, straight or with its arc into
            // the contour; none where it pierced on the start. Its lead-out, if
            // it had one, goes on below (AL19).
            if let Some(k) = program {
                let (len, deg) = crate::leads::hand_from(&pts, inner, circle, pl.map(k.pierce));
                let kind = if len <= 1e-6 { 0 } else if k.arc.is_some() { 13 } else { 1 };
                rec = LeadRec { kind, d_in: len, a_in: 90.0, r_in: k.radius(), d_out: 0.0, a_out: 0.0, r_out: 0.0, overlap: 0.0, ..rec };
                hand = crate::leads::Hand { lead_in: (kind != 0).then_some((len, deg)), lead_out: None };
            }
            // LE14: keep hand shapes and program paths. A fixed start on
            // a sharp corner keeps its original lead too.
            let radii = crate::leads::smooth_radii(rec, tol).filter(|_| smooth && !at_corner(&pts));
            let build = |q: &[P], r: &LeadRec| {
                if let Some(pair) = radii {
                    crate::leads::smooth_pair(q, inner, circle, lq.limit_to_centre, pair, r.overlap)
                } else {
                    crate::leads::build_hand(q, inner, r, circle, lq.limit_to_centre && program.is_none(), tol, hand)
                }
            };
            let mut geo = build(&pts, &rec);
            // On a copy that isn't mirrored the lead is the program's, move
            // for move; a mirrored one, cut the other way, is built from it.
            if let Some(k) = program.filter(|_| rec.kind != 0 && !pl.mirror) {
                let mut lead = vec![pl.map(k.pierce)];
                match k.arc {
                    Some((a, c, ccw)) => {
                        lead.push(pl.map(a));
                        lead.extend(crate::progimport::arc_points(pl.map(a), pts[0], pl.map(c), ccw));
                    }
                    None => lead.push(pts[0]),
                }
                geo.lead_in = lead;
            }
            // AL19: and it runs on past its start and leaves the contour as the
            // program did; a mirrored copy, cut the other way, has neither.
            if let Some(k) = program {
                geo.overlap = if pl.mirror { 0.0 } else { k.overlap };
                let mut out = k.out.map_or(vec![], |o| o.path());
                out.extend(k.out_end.iter().flat_map(|o| o.path().split_off(1)));
                geo.lead_out = if pl.mirror { vec![] } else { out.into_iter().map(|q| pl.map(q)).collect() };
            }
            // Collision test (B185, AL11): automatic leads move along the
            // contour (B187 tries) and/or shorten (B186 per step, floor
            // max(2·tol, B295)) until clear of every contour on the sheet. Without
            // the test (or for picked leads) a lead is still shortened when it
            // crosses its own part (our safety rule). A lead moved, reshaped
            // or placed by hand keeps its start and is only shortened, against
            // every part when the machine tests leads (LE5, LE10).
            let full = (auto || edit.is_some()) && mt.leads.test > 0;
            // VP3: a lead that leaves the sheet collides with its edge, so it
            // moves or shortens like one that hits a part (ours; MAC-46).
            let off_sheet = |path: &[P]| spec.w > 0.0 && spec.h > 0.0 && path.iter().any(|q| q[0] < -0.01 || q[1] < -0.01 || q[0] > spec.w + 0.01 || q[1] > spec.h + 0.01);
            let test = |path: &[P], anchor: P, all: bool| off_sheet(path) || lead_hits(path, anchor, i, ci, inner, &obst, &edge_boxes, all, tol);
            // The answers for the leads tested where they were built: the
            // same lead asked about again (shortening starts by testing it
            // whole) gets the answer it got.
            let tested: std::cell::RefCell<Vec<(Vec<P>, P, bool, bool)>> = Default::default();
            let same = |a: P, b: P| a[0].to_bits() == b[0].to_bits() && a[1].to_bits() == b[1].to_bits();
            let hits = |path: &[P], anchor: P, all: bool| {
                let known = tested.borrow().iter().find(|t| t.2 == all && same(t.1, anchor) && t.0.len() == path.len() && t.0.iter().zip(path).all(|(a, b)| same(*a, *b))).map(|t| t.3);
                known.unwrap_or_else(|| test(path, anchor, all))
            };
            let built = |path: &[P], anchor: P, all: bool| {
                let hit = test(path, anchor, all);
                tested.borrow_mut().push((path.to_vec(), anchor, all, hit));
                hit
            };
            let floor = (2.0 * tol).max(lq.min_lead);
            let (mv, sh) = if full && auto { crate::leads::test_steps(mt.leads.test) } else { (false, true) };
            let bad = |g: &crate::leads::LeadGeo, q: &[P]| built(&g.lead_in, q[0], full) || (!g.lead_out.is_empty() && built(&g.lead_out, g.lead_out[0], full));
            if mv && bad(&geo, &pts) {
                let per0 = perimeter(&pts);
                let tries = mt.leads.tries.max(1);
                for k in 1..tries {
                    let p2 = start_at_point(pts.clone(), point_at(&pts, per0 * k as f64 / tries as f64));
                    let mut r2 = rec;
                    if matches!(r2.kind, 10 | 11) && !at_corner(&p2) {
                        r2.kind = 1;
                    }
                    if radii.is_some() && at_corner(&p2) {
                        continue;
                    }
                    let g2 = build(&p2, &r2);
                    if !bad(&g2, &p2) {
                        pts = p2;
                        geo = g2;
                        break;
                    }
                }
            }
            if sh {
                let a = pts[0];
                geo.lead_in = crate::leads::shorten_until(&geo.lead_in, a, mt.leads.shorten, floor, |p| !hits(p, a, full));
                if let Some(&o) = geo.lead_out.first() {
                    geo.lead_out = crate::leads::shorten_until(&geo.lead_out, o, mt.leads.shorten, floor, |p| !hits(p, o, full));
                }
                // AL20: once clear of collisions, give generated hole leads
                // room at the opposite wall. Honour hand and program paths.
                if inner && (auto || kept) && program.is_none() {
                    let fit = |path: &mut Vec<P>, anchor| {
                        crate::engine::leadclearance::fit(path, anchor, &obst[i].1[ci].0, &edge_boxes[i][ci],
                            2.0 * cutter_r, mt.leads.shorten, floor, |p| !hits(p, anchor, full));
                    };
                    fit(&mut geo.lead_in, a);
                    if let Some(&o) = geo.lead_out.first() {
                        fit(&mut geo.lead_out, o);
                    }
                }
            }
            // The leads as built on the drawn contour, before joints or kerf
            // compensation move them (LE1, LE2).
            let lead_spots = crate::leads::spots(&pts, inner, circle, &geo, tol, radii.is_some());
            let mut path = geo.lead_in.clone();
            let mut lead_len = crate::leads::path_len(&path);
            let mut lead_in = path[0];
            let per = perimeter(&pts);
            let mut overlap = geo.overlap;
            let mut lead_out_path = geo.lead_out.clone();
            let mut lead_out = lead_out_path.last().copied();
            // AM3: part-wide spacing includes eligible holes. A fixed
            // part-wide count applies to the outline only.
            let jcode = tech.joint_type.code();
            let gap = tech.joint_width;
            let with_leads = tech.joint_type.has_leads();
            let (reached, corner_mode) = crate::joints::reaches(jcode, circle.is_some());
            let b4 = bbox_of(&pts);
            // AM7: feature counts may also target a hole. Spacing follows
            // the same machine limits as part-wide automatic placement.
            use crate::nest::JointRule;
            let (every, fixed) = match tech.joint_rule(ci) {
                Some(JointRule::Off) => (0.0, 0),
                Some(JointRule::Count(n)) => (0.0, if reached { n } else { 0 }),
                Some(JointRule::Every(d)) => (d, 0),
                None if tech.joint_every > 0.0 => (tech.joint_every, 0),
                None => (0.0, if inner { 0 } else { tech.micro_joints }),
            };
            let (n_joints, clamped) = if every > 0.0 && reached {
                let (lo, hi) = mt.joint_sizes.limits(b4[2] - b4[0], b4[3] - b4[1], inner);
                crate::joints::count(per, every, lo, hi, tol)
            } else {
                (fixed, false)
            };
            let breaks = element_breaks(&pts);
            // BL96: a part opened from a program keeps the micro-joints the
            // program left in each contour while it has its technology of its
            // own, they weren't deleted and no joint rule is set for that
            // contour; joints spaced part-wide leave such a contour as it is.
            let prog: Vec<JointSpan> = match &part.custom {
                Some(c) if part.tech.is_some() && !tech.program_joints_off && tech.joint_rule(ci).is_none() => program_joint_spans(c, pl, &pts, per),
                _ => vec![],
            };
            let mut spans: Vec<((f64, f64), bool)> = vec![];
            if n_joints > 0 && gap > 0.0 && prog.is_empty() {
                if corner_mode {
                    for sp in corner_joint_spans(&pts, n_joints, gap) {
                        spans.push((sp, true));
                    }
                } else {
                    let dist_q = mt.joint_dist[qn.clamp(1, 12) - 1];
                    let w = crate::joints::Walk { every: every.max(per / n_joints as f64), corner_min: dist_q[1], between_min: dist_q[2], tol };
                    let elems: Vec<(f64, f64)> = if circle.is_some() { vec![(0.0, per)] } else { element_spans(&breaks, per) };
                    let lens: Vec<f64> = elems.iter().map(|e| e.1 - e.0).collect();
                    for mut c in crate::joints::walk(&lens, n_joints, clamped, &w) {
                        // On a circle the joint's angle snaps to the step (F153, AM4).
                        if let (Some((cc, _)), true) = (circle, dist_q[3] > 0.0 && dist_q[3] >= mt.leads.ang_tol) {
                            let q = point_at(&pts, c);
                            let th = (q[1] - cc[1]).atan2(q[0] - cc[0]).to_degrees();
                            let th = ((th / dist_q[3]).round() * dist_q[3]).to_radians();
                            let r = dist(q, cc);
                            c = project_on(&pts, [cc[0] + r * th.cos(), cc[1] + r * th.sin()]).2;
                        }
                        let k = elems.iter().position(|e| c >= e.0 - 1e-9 && c <= e.1 + 1e-9).unwrap_or(0);
                        let (s0, s1) = elems[k];
                        // A joint on an element end moves 2 × the gap along it (AM4).
                        if c - s0 <= tol && s1 - s0 > 2.0 * gap {
                            c = s0 + 2.0 * gap;
                        }
                        let line = circle.is_none() && segment_count(&pts, s0, s1) == 1;
                        match crate::joints::fit(c, s0, s1, line, gap, with_leads, tol) {
                            crate::joints::Fit::Refused => {}
                            crate::joints::Fit::Edge(a, b) => spans.push(((a, b), false)),
                            crate::joints::Fit::Corner(at) if with_leads => {
                                let vi = vertex_at_distance(&pts, at);
                                let ang = corner_at(&pts, vi).0;
                                spans.push((crate::joints::corner_span(at, ang, gap), true));
                            }
                            crate::joints::Fit::Corner(at) => {
                                let sp = if (at - s0).abs() < 1e-9 { (s0, s0 + gap) } else { (s1 - gap, s1) };
                                spans.push((sp, false));
                            }
                        }
                    }
                }
            }
            // Micro-joints picked on elements of this contour.
            let jw = tech.joint_width.max(0.1);
            for jp in tech.joint_picks.iter().flatten().filter(|j| j.0 as usize == ci) {
                let (_, _, s) = project_on(&pts, pl.map(jp.1));
                let (a, b) = ((s - jw / 2.0).max(0.0), (s + jw / 2.0).min(per));
                if b > a {
                    if let Some(f) = fit_joint(&breaks, per, a, b) {
                        spans.push((f, false));
                    }
                }
            }
            // Spans across the contour's start (the lead point) are refused.
            spans.retain(|((a, b), _)| *a >= -1e-9 && *b <= per + 1e-9 && b > a);
            spans.sort_by(|x, y| x.0 .0.partial_cmp(&y.0 .0).unwrap());
            spans.dedup_by(|x, y| x.0 .0 < y.0 .1 + 1e-6);
            // A joint too near the lead-in point or a joint already placed is
            // refused (rules MJ1, MJ2). The lead point's size is the lead-out length
            // (estimated: the original's field for it isn't known).
            let mut near: Vec<(P, f64)> = if lead_len > 0.0 || tech.lead_in > 0.0 { vec![(pts[0], tech.lead_out.max(0.0))] } else { vec![] };
            near.extend(prog.iter().map(|((a, b), _)| (point_at(&pts, (a + b) / 2.0), b - a)));
            let spans: Vec<((f64, f64), bool)> = spans
                .into_iter()
                .filter(|&((a, b), _)| {
                    let c = point_at(&pts, (a + b) / 2.0);
                    let ok = !crate::nest::joint_too_near(c, b - a, &near);
                    if ok {
                        near.push((c, b - a));
                    }
                    ok
                })
                .collect();
            let mut joints: Vec<(f64, f64)> = spans.iter().map(|s| s.0).collect();
            // Joint leads (AM6): free ends D off the contour in the scrap, leaning
            // away from the gap; no lead-out when its D ≤ 2·tol. Without the
            // machine's joint overlap test (F133 ≤ 0) outer leads stay inside 0.8 ×
            // the part gap (our safety rule); with it they shorten by F134 per try.
            let mut joint_leads: Vec<(Vec<P>, Vec<P>)> = if with_leads {
                let reach = if inner || mt.joint_test > 0 { f64::MAX } else { spec.gap * crate::nest::JOINT_LEAD_REACH };
                let d_in = tech.joint_lead.min(reach).max(0.0);
                let d_out = tech.joint_lead_out.unwrap_or(tech.joint_lead).min(reach).max(0.0);
                let full = mt.joint_test > 0;
                let step = if mt.joint_shorten > 0.0 && mt.joint_shorten < 1.0 { mt.joint_shorten } else { mt.leads.shorten };
                spans
                    .iter()
                    .map(|&((a, b), corner)| {
                        let forms = crate::joints::lead_forms(crate::joints::type_at(jcode, corner));
                        let (o, bk) = joint_lead_paths(&pts, inner, a, b, d_in, d_out, tech.joint_angle, forms, tol);
                        let o = if o.len() > 1 { crate::leads::shorten_until(&o, o[0], step, floor, |p| !hits(p, o[0], full)) } else { o };
                        let foot = bk[1];
                        let bk = crate::leads::shorten_until(&bk, foot, step, floor, |p| !hits(p, foot, full));
                        (o, bk)
                    })
                    .collect()
            } else {
                vec![]
            };
            // BL96: the program's joints among them, each gap pierced again
            // as the program did: on its end, or with its straight lead-in
            // from the scrap, and left on its lead-out if it had one.
            let has_prog = !prog.is_empty();
            if has_prog {
                let mut all: Vec<JointSpan> = joints.iter().enumerate().map(|(k, &(a, b))| ((a, b), joint_leads.get(k).cloned().unwrap_or_else(|| (vec![point_at(&pts, a)], vec![point_at(&pts, b)])))).collect();
                all.extend(prog);
                all.sort_by(|x, y| x.0 .0.total_cmp(&y.0 .0));
                joints = all.iter().map(|x| x.0).collect();
                joint_leads = all.into_iter().map(|x| x.1).collect();
            }
            // A contour with joints that have leads starts at its first joint's
            // lead-in (rule MJ5):
            // no separate lead-in; the cut ends at that joint's lead-out.
            // BL96: a program's contour keeps its own start: it closes on a
            // joint only where the program's last joint ends at its start.
            let closing = if has_prog { joints.last().is_some_and(|j| j.1 >= per - 1e-6) } else { !inner && man.is_none() && picked.is_none() && edit.is_none() && !joint_leads.is_empty() };
            if closing && has_prog {
                lead_out = None;
                lead_out_path.clear();
                overlap = 0.0;
            } else if closing {
                let (ja, jb) = joints[0];
                let w = jb - ja;
                let sp = point_at(&pts, jb);
                pts = start_at_point(pts, sp);
                let per2 = perimeter(&pts);
                for j in joints.iter_mut().skip(1) {
                    *j = ((j.0 - jb).rem_euclid(per2), (j.1 - jb).rem_euclid(per2));
                }
                joints[0] = (per2 - w, per2);
                joints.rotate_left(1);
                joint_leads.rotate_left(1);
                let back = joint_leads.last().map(|l| l.1.clone()).unwrap_or_default();
                path = back;
                lead_in = path[0];
                lead_len = 0.0; // counted with the joint leads
                lead_out = None;
                lead_out_path.clear();
                overlap = 0.0;
            }
            // Loops at sharp convex outer corners: run past the corner, swing round
            // outside the part and come back in along the next side.
            let mut loops: Vec<(usize, Vec<P>)> = vec![];
            if tech.loops && !inner {
                let n = pts.len();
                let own = i;
                let ccw = runs_ccw(&pts);
                for i in 1..n {
                    let (ang, cvx) = corner_at_dir(&pts, i, ccw);
                    // VP5: a loop that strayed once the paths were offset is
                    // not made at all, so its corner is offset as a plain one.
                    if cvx && ang <= LOOP_MAX_ANGLE_DEG && !skip.contains(&(own, ci, i)) {
                        let v = pts[i];
                        let ia = norm([v[0] - pts[i - 1][0], v[1] - pts[i - 1][1]]);
                        let ob = norm([pts[(i + 1) % n][0] - v[0], pts[(i + 1) % n][1] - v[1]]);
                        let s = tech.loop_size;
                        let out = norm([ia[0] - ob[0], ia[1] - ob[1]]);
                        let path = vec![v, [v[0] + ia[0] * s, v[1] + ia[1] * s], [v[0] + out[0] * s * 1.4, v[1] + out[1] * s * 1.4], [v[0] - ob[0] * s, v[1] - ob[1] * s], v];
                        // VP5: a loop that would run into another part (closer
                        // than half the kerf) or off the sheet is made smaller
                        // until it is clear, else left out (a plain corner).
                        let lb = bbox_of(&path);
                        let near = |b: &[f64; 4]| !(b[0] > lb[2] + cutter_r || lb[0] > b[2] + cutter_r || b[1] > lb[3] + cutter_r || lb[1] > b[3] + cutter_r);
                        let others: Vec<&[P]> = obst.iter().enumerate().filter(|(j, o)| *j != own && near(&o.0)).flat_map(|(_, o)| o.1.iter().map(|c| c.0.as_slice())).collect();
                        let clear = |p: &[P]| !loop_clash(p, &others, spec.w, spec.h, cutter_r);
                        let path = crate::leads::shorten_until(&path, v, mt.leads.shorten, floor, clear);
                        if clear(&path) {
                            loops.push((i, path[1..].to_vec()));
                        }
                    }
                }
            }
            // Kerf compensation (KC1–KC6): the side from the real cutting
            // direction, the corrector, and — with system compensation — the
            // offset path in place of the drawn one (KC8–KC15).
            let side = crate::kerf::side_for(&pts, inner, true);
            let comp = crate::kerf::resolve(&mt.comp, spec.kerf, inner, qn, cutter_r, side);
            let loop_at: Vec<usize> = loops.iter().map(|l| l.0).collect();
            // BL68: the end micro-joint goes by the contour's box in the part's
            // own orientation (before the nest turned it), on contours without
            // micro-joints. BL90: a part opened from a program has it where
            // the program wrote one (`LASTLINE(1,…)`, a 0 mm joint); the
            // original classed the part as drawn, which a program written
            // turned no longer shows.
            let end_micro = if has_prog && !closing {
                // BL96: a program's jointed contour ends as the program ended it.
                program_joint.and_then(|had| had.then_some(0.0))
            } else if !joints.is_empty() {
                None
            } else if let Some(had) = program_joint {
                had.then_some(0.0)
            } else {
                let (s, c) = (-pl.angle()).to_radians().sin_cos();
                let own: Vec<P> = pts.iter().map(|p| [p[0] * c - p[1] * s, p[0] * s + p[1] * c]).collect();
                let b = bbox_of(&own);
                mt.end_micro.length(b[2] - b[0], b[3] - b[1], inner, mt.joint_gap)
            };
            let ends_at = &program_ends[pl.part];
            let ends: Vec<P> = if ends_at.is_empty() { vec![] } else { pts.iter().copied().filter(|&q| ends_at.contains(&end_key(pl.unmap(q)))).collect() };
            let corners_at = &program_corners[pl.part];
            let corners: Vec<P> = if corners_at.is_empty() { vec![] } else { pts.iter().copied().filter(|&q| corners_at.contains(&end_key(pl.unmap(q)))).collect() };
            let mut con = Contour { lead_in, lead_path: path, lead_out, lead_out_path, loops, points: pts, inner, part_no: i + 1, joints, joint_leads, feed, manual: man.is_some(), punch: None, overlap, closing, comp, quality: qn, time: TimeSplit::default(), pierces: 0, contour: ci, lead_rec, lead_hand: edit.is_some(), lead_spots, end_micro, ends, corners, smooth_join: radii.is_some() && !closing, tilt: None };
            match crate::kerf::compensate(&mut con, &comp, &sys_opts) {
                Err(t) => {
                    // Not cut at all: no pierce, no time (our check, KC18).
                    kerf_issues.push((i + 1, inner, t.describe(2.0 * comp.radius)));
                    continue;
                }
                Ok(Some(t)) => kerf_issues.push((i + 1, inner, t.describe(2.0 * comp.radius))),
                Ok(None) => {}
            }
            // HD1: the shred lines, once the cutout itself is to be cut.
            for line in shred_now.iter().flat_map(|cl| &cl.lines) {
                let lp: Vec<P> = line.iter().map(|&q| pl.map(q)).collect();
                rapid_len += dist(pos, lp[0]);
                times.rapid += timing.rapid(pos, lp[0]);
                cut_len += lp.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>();
                times += timing.open_cut(&lp, qn, feed);
                pos = *lp.last().unwrap();
                path_before.push(contours.len());
                paths.push(OpenPath { part_no: i + 1, pts: lp, cut: Some((qn, feed)), ends: vec![], corners: vec![], plain_end: false, shred: true });
            }
            let open_leads = con.joint_leads.len() - usize::from(con.closing);
            for (o, b) in con.joint_leads.iter().take(open_leads) {
                rapid_len += dist(*o.last().unwrap(), b[0]);
            }
            let len = contour_cut_len(&con);
            times.rapid += timing.rapid(pos, con.lead_in);
            rapid_len += dist(pos, con.lead_in);
            cut_len += len;
            // The contour's beam runs, for its time and for where it ends.
            let runs = beam_runs(&con);
            (con.time, con.pierces) = timing.cut_runs(&con, &runs);
            times += con.time;
            // The next rapid starts where the beam stopped (after the
            // lead-out, the overlap, or the closing joint's lead-out).
            pos = runs.last().and_then(|r| r.last().copied()).unwrap_or(con.lead_in);
            // Compensation keeps the loops in order; one it lost leaves the
            // rest untraced.
            made.push(if con.loops.len() == loop_at.len() { loop_at.iter().map(|&v| (i, ci, v)).collect() } else { vec![] });
            contours.push(con);
        }
    }
    // Every beam-on is a pierce, joint re-pierces and open lines cut through
    // included (CTM10, CS9).
    let mut plan = SheetPlan { contours, kerf_issues, bevel_issues, paths, path_before, shred_held, mark_len, cut_len, rapid_len, pierces: 0, seconds: times.total(), times, timing };
    plan.pierces = plan.contours.iter().map(|c| c.pierces).sum::<usize>() + plan.open_pierces();
    (plan, made, cutter_r)
}

/// VP5: a loop still astray after the sheet was planned again (one that
/// couldn't be traced to its corner) is taken off the plan as it is, so the
/// plan never holds a loop the stop check refuses; the rest is left as it is.
fn drop_astray_loops(plan: &mut SheetPlan, w: f64, h: f64, clear: f64) {
    let astray = loops_astray(plan, w, h, clear);
    if astray.is_empty() {
        return;
    }
    for (k, _, v) in astray {
        let c = &mut plan.contours[k - 1];
        let (len0, t0) = (contour_cut_len(c), c.time);
        c.loops.retain(|(_, lp)| lp.last() != Some(&v));
        (c.time, c.pierces) = plan.timing.contour(c);
        plan.cut_len += contour_cut_len(c) - len0;
        let t = c.time;
        plan.times += TimeSplit { cut: t.cut - t0.cut, mark: t.mark - t0.mark, rapid: t.rapid - t0.rapid, pierce: t.pierce - t0.pierce, head: t.head - t0.head };
    }
    plan.pierces = plan.contours.iter().map(|c| c.pierces).sum::<usize>() + plan.open_pierces();
    plan.seconds = plan.times.total();
}

/// Write the sheet's machine program as ISO G-code.
#[cfg_attr(not(test), allow(dead_code))]
pub fn program(sheet_no: usize, parts: &[Part], placed: &[Placed], spec: &SheetSpec, plan: &SheetPlan) -> String {
    program_lines(sheet_no, parts, placed, spec, plan, &[], &crate::post::PostConfig::default(), 1)
}

/// The program plus cut lines that belong to no part (free paths, then the
/// remnant line), cut after every part; `runs`: how many times the sheet is
/// cut (SR22).
#[allow(clippy::too_many_arguments)]
pub fn program_lines(sheet_no: usize, parts: &[Part], placed: &[Placed], spec: &SheetSpec, plan: &SheetPlan, lines: &[(String, Vec<P>)], post: &crate::post::PostConfig, runs: usize) -> String {
    // Written in mm with N10, N20… then put into the machine's post form.
    post.apply(&program_mm(sheet_no, parts, placed, spec, plan, lines, post.circles_one_move, runs))
}

/// EXP9: a name as a G-code comment can carry it: a control ends a comment at
/// its first ')' and reads plain ASCII, so brackets become square ones,
/// accented letters their plain letter and anything else '?'. A plain ASCII
/// name without brackets is left as it is.
fn comment_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '(' => out.push('['),
            ')' => out.push(']'),
            c if c.is_ascii_control() => out.push(' '),
            c if c.is_ascii() => out.push(c),
            'ß' => out.push_str("ss"),
            'Æ' => out.push_str("AE"),
            'æ' => out.push_str("ae"),
            '×' => out.push('x'),
            _ => out.push(match c {
                'À'..='Å' => 'A',
                'à'..='å' => 'a',
                'Ç' => 'C',
                'ç' => 'c',
                'È'..='Ë' => 'E',
                'è'..='ë' => 'e',
                'Ì'..='Ï' => 'I',
                'ì'..='ï' => 'i',
                'Ñ' => 'N',
                'ñ' => 'n',
                'Ò'..='Ö' | 'Ø' => 'O',
                'ò'..='ö' | 'ø' => 'o',
                'Ù'..='Ü' => 'U',
                'ù'..='ü' => 'u',
                'Ý' => 'Y',
                'ý' | 'ÿ' => 'y',
                _ => '?',
            }),
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn program_mm(sheet_no: usize, parts: &[Part], placed: &[Placed], spec: &SheetSpec, plan: &SheetPlan, lines: &[(String, Vec<P>)], circles_one_move: bool, runs: usize) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    let mut n = 10;
    let mut line = |s: &mut String, t: String| {
        let _ = writeln!(s, "N{n} {t}");
        n += 10;
    };
    let _ = writeln!(
        s,
        "( SHEET {} - {:.0} x {:.0} x {} mm {} )",
        sheet_no,
        spec.w,
        spec.h,
        spec.thickness,
        comment_text(&crate::engine::material::nearest_name(spec.material)).to_uppercase()
    );
    // SR22: one program per nesting; one cut several times says so.
    if runs > 1 {
        let _ = writeln!(s, "( RUN {runs} TIMES - {runs} SHEETS )");
    }
    let _ = writeln!(s, "( {} PARTS, {} PIERCES, CUT {:.0} MM )", placed.len(), plan.pierces, plan.cut_len);
    let _ = writeln!(s, "( MACHINE {} - TYPE {} )", comment_text(spec.machine.label()).to_uppercase(), spec.machine.family().code());
    if let Some(c) = plan.contours.iter().find(|c| c.comp.control || c.comp.system) {
        let how = match (c.comp.control, c.comp.system) {
            (true, true) => "CONTROL G41/G42 AND OFFSET PATH",
            (true, false) => "CONTROL G41/G42",
            _ => "OFFSET PATH",
        };
        let _ = writeln!(s, "( KERF {:.2} MM - {how} )", 2.0 * c.comp.radius);
    }
    line(&mut s, "G90 G21 G17".into());
    // The first contour's speed (CTM8); every contour and marking with
    // another speed sets its own.
    let mut last_f = plan.contours.first().map_or(plan.timing.speeds.cut_for(1), |c| c.feed);
    line(&mut s, format!("F{last_f:.0}"));
    let feed_word = |last_f: &mut f64, f: f64| {
        if (f - *last_f).abs() < 0.5 {
            String::new()
        } else {
            *last_f = f;
            format!(" F{f:.0}")
        }
    };
    // Control compensation (KC4, KC17): the side word and corrector go on the
    // first lead-in move and stay on while the next contour needs the same; G40
    // goes on the rapid to whatever needs none (a contour without it, marking,
    // a free cut line, the end). The same word is never written twice in a row.
    let mut active: Option<(crate::kerf::Side, u32)> = None;
    let g0 = |active: &mut Option<(crate::kerf::Side, u32)>, p: P| {
        let off = if active.take().is_some() { "G40 " } else { "" };
        format!("G0 {off}X{:.2} Y{:.2}", p[0], p[1])
    };
    let mut last_part = 0;
    let mut written = vec![false; plan.paths.len()];
    for (k, c) in plan.contours.iter().enumerate() {
        if c.manual {
            let _ = writeln!(s, "( MANUAL CUT )");
        }
        if c.part_no != last_part {
            let pl = &placed[c.part_no - 1];
            let _ = writeln!(s, "( PART {} : {}{} )", c.part_no, comment_text(&parts[pl.part].name), if pl.angle() == 0.0 && !pl.mirror { String::new() } else { format!(" ROT{}{}", crate::nest::angle_num(pl.angle()), if pl.mirror { " MIRROR" } else { "" }) });
            last_part = c.part_no;
        }
        // The part's marks and open lines cut through made before this
        // contour (CO9, CO32): with no order set by hand, all of them at its
        // first contour.
        for j in plan.paths_due(c.part_no, k, &mut written) {
            let m = &plan.paths[j].pts;
            line(&mut s, g0(&mut active, m[0]));
            // CS9: an open line is pierced at its start and cut to its end,
            // with no lead and no compensation.
            let (on, off, feed) = match plan.paths[j].cut {
                // HD12: a shred line says so.
                Some((_, feed)) if plan.paths[j].shred => ("M07 ( PIERCE SHRED LINE )", "M08", feed),
                Some((_, feed)) => ("M07 ( PIERCE OPEN LINE )", "M08", feed),
                None => ("M10 ( MARK ON )", "M11 ( MARK OFF )", plan.timing.speeds.mark),
            };
            line(&mut s, on.into());
            for (n, q) in m.iter().skip(1).enumerate() {
                let f = if n == 0 { feed_word(&mut last_f, feed) } else { String::new() };
                line(&mut s, format!("G1 X{:.2} Y{:.2}{f}", q[0], q[1]));
            }
            line(&mut s, off.into());
        }
        if let Some(p) = &c.punch {
            // One hit per standard shape, a row of hits when nibbling.
            let _ = writeln!(s, "( {} )", comment_text(&p.label()));
            for h in &p.hits {
                line(&mut s, g0(&mut active, *h));
                line(&mut s, "M12 ( HIT )".into());
            }
            continue;
        }
        let want = c.comp.word();
        if want.is_some() {
            line(&mut s, format!("G0 X{:.2} Y{:.2}", c.lead_in[0], c.lead_in[1]));
        } else {
            line(&mut s, g0(&mut active, c.lead_in));
        }
        line(&mut s, format!("M07 ( PIERCE{} )", if c.inner { " INNER" } else { "" }));
        let mut comp_word = match want {
            Some((side, d)) if want != active => {
                active = want;
                format!("{} D{d} ", side.word())
            }
            _ => String::new(),
        };
        if c.lead_path.len() < 2 {
            // No lead-in: the contour's speed on a block of its own before it.
            let f = feed_word(&mut last_f, c.feed);
            if !f.is_empty() {
                line(&mut s, f.trim_start().to_string());
            }
        } else {
            // The lead-in's first move carries it.
            last_f = c.feed;
        }
        if c.lead_path.len() < 2 && !comp_word.is_empty() {
            // No lead-in: the word on a block of its own before the contour.
            line(&mut s, comp_word.trim_end().to_string());
            comp_word.clear();
        }
        // Lead-in path (line, line + arc, arc or from the hole centre).
        for (k, q) in c.lead_path.iter().enumerate().skip(1) {
            if k == 1 {
                line(&mut s, format!("G1 {comp_word}X{:.2} Y{:.2} F{:.0} ( LEAD-IN )", q[0], q[1], c.feed));
            } else {
                line(&mut s, format!("G1 X{:.2} Y{:.2}", q[0], q[1]));
            }
        }
        // A full circle in one move (post setting A024), when nothing interrupts it.
        let full_circle = if circles_one_move && c.joints.is_empty() && c.loops.is_empty() {
            match crate::machine::recognise(&c.points) {
                Some(crate::machine::StdShape::Circle { c: cc, .. }) => Some(cc),
                _ => None,
            }
        } else {
            None
        };
        if let Some(cc) = full_circle {
            let st = c.points[0];
            let g = if signed_area2(&c.points) >= 0.0 { "G3" } else { "G2" };
            line(&mut s, format!("{g} X{:.2} Y{:.2} I{:.2} J{:.2} ( FULL CIRCLE )", st[0], st[1], cc[0] - st[0], cc[1] - st[1]));
        } else {
        // Walk the contour; inside a micro-joint the beam is off and the head jumps across.
        let n = c.points.len();
        let mut events: Vec<f64> = vec![];
        let mut vertex_at: Vec<f64> = vec![0.0];
        let mut acc = 0.0;
        for k in 0..n {
            acc += dist(c.points[k], c.points[(k + 1) % n]);
            events.push(acc);
            vertex_at.push(acc);
        }
        for j in &c.joints {
            events.push(j.0);
            events.push(j.1);
        }
        // With system compensation the cut may stop short of its start (KC13).
        if c.overlap < 0.0 {
            let end = acc + c.overlap;
            events.retain(|&e| e < end - 1e-6);
            events.push(end);
        }
        events.sort_by(|a, b| a.partial_cmp(b).unwrap());
        events.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        let mut prev = 0.0;
        let mut walk = Walker::new(&c.points);
        let mut beam_on = true;
        let mut done_joint: Option<usize> = None;
        for d in events {
            let p = walk.at(d);
            let mid = (prev + d) / 2.0;
            let joint_k = c.joints.iter().position(|j| mid > j.0 && mid < j.1);
            let in_joint = joint_k.is_some();
            // A joint with leads: lead out into the scrap, beam off, jump over,
            // pierce in the scrap and lead back in to the gap's end.
            if joint_k.is_some() && joint_k == done_joint {
                prev = d;
                continue;
            }
            if let Some((out, back)) = joint_k.and_then(|k| c.joint_leads.get(k)).filter(|_| beam_on) {
                done_joint = joint_k;
                // At the gap's start: the lead-out (if any).
                for q in out.iter().skip(1) {
                    line(&mut s, format!("G1 X{:.2} Y{:.2} ( JOINT LEAD-OUT )", q[0], q[1]));
                }
                // The closing joint: the contour ends here.
                if c.closing && joint_k == Some(c.joints.len() - 1) {
                    break;
                }
                line(&mut s, "M08 ( MICRO-JOINT )".into());
                line(&mut s, format!("G0 X{:.2} Y{:.2}", back[0][0], back[0][1]));
                line(&mut s, "M07 ( PIERCE JOINT )".into());
                line(&mut s, format!("G1 X{:.2} Y{:.2} ( JOINT LEAD-IN )", back[1][0], back[1][1]));
                prev = d;
                continue;
            }
            if in_joint && beam_on {
                line(&mut s, "M08 ( MICRO-JOINT )".into());
                beam_on = false;
            } else if !in_joint && !beam_on {
                line(&mut s, "M07".into());
                beam_on = true;
            }
            line(&mut s, format!("{} X{:.2} Y{:.2}", if in_joint { "G0" } else { "G1" }, p[0], p[1]));
            // A loop at this corner: cut it before carrying on along the next side.
            if beam_on {
                for (vi, pts) in &c.loops {
                    if (vertex_at[*vi] - d).abs() < 1e-6 {
                        let _ = writeln!(s, "( LOOP )");
                        for q in pts {
                            line(&mut s, format!("G1 X{:.2} Y{:.2}", q[0], q[1]));
                        }
                    }
                }
            }
            prev = d;
        }
        }
        // The overlap follows the contour round its corners and curves.
        for q in overlap_run(&c.points, c.overlap) {
            line(&mut s, format!("G1 X{:.2} Y{:.2} ( OVERLAP )", q[0], q[1]));
        }
        for (k, q) in c.lead_out_path.iter().enumerate().skip(1) {
            line(&mut s, format!("G1 X{:.2} Y{:.2}{}", q[0], q[1], if k == 1 { " ( LEAD-OUT )" } else { "" }));
        }
        line(&mut s, "M08".into());
    }
    for (label, pts) in lines {
        let Some(first) = pts.first() else { continue };
        let mark = label.ends_with("MARK");
        let _ = writeln!(s, "( {label} )");
        line(&mut s, g0(&mut active, *first));
        line(&mut s, if mark { "M10 ( MARK ON )".into() } else { "M07 ( PIERCE )".into() });
        // Its own speed, not the last contour's: marking, or the plain cut.
        let mut f = feed_word(&mut last_f, if mark { plan.timing.speeds.mark } else { plan.timing.speeds.cut_for(1) });
        for q in pts.iter().skip(1) {
            line(&mut s, format!("G1 X{:.2} Y{:.2}{f}", q[0], q[1]));
            f.clear();
        }
        line(&mut s, if mark { "M11 ( MARK OFF )".into() } else { "M08".into() });
    }
    line(&mut s, g0(&mut active, [0.0, 0.0]));
    line(&mut s, "M30".into());
    s
}

// ---------------------------------------------------------------------------
// Micro-joints (see MECHANICS.md J1–J8)
// ---------------------------------------------------------------------------

/// Distances along the contour where an element (a line, or a run of short
/// segments = an arc) starts: the vertices that turn more than
/// `nest::ELEMENT_CORNER_DEG`, or where a straight meets an arc, and the
/// contour's start (`leads::is_break`).
pub fn element_breaks(pts: &[P]) -> Vec<f64> {
    let n = pts.len();
    let mut out = vec![];
    let mut acc = 0.0;
    for i in 0..n {
        if crate::leads::is_break(pts, i) {
            out.push(acc);
        }
        acc += dist(pts[i], pts[(i + 1) % n]);
    }
    out
}

/// The element (start, end distance) holding distance `d` along the contour.
fn element_around(breaks: &[f64], per: f64, d: f64) -> (f64, f64) {
    if breaks.is_empty() {
        return (0.0, per); // a circle: one element all round
    }
    let mut s = *breaks.last().unwrap() - per;
    for &b in breaks {
        if b > d {
            return (s, b);
        }
        s = b;
    }
    (s, breaks[0] + per)
}

/// Fit a gap on one element (rule J4: both ends of the gap must lie on the same
/// element) that is longer than the gap (rule AM5: refused when `len ≤ S`; the
/// old "10 × the gap" was the nano-joint size, 10 × tolerance, J5). A gap running
/// past the element's end slides flush against it (AM5); `None` if the element is
/// too short.
pub fn fit_joint(breaks: &[f64], per: f64, a: f64, b: f64) -> Option<(f64, f64)> {
    let w = b - a;
    let c = (a + b) / 2.0;
    let (s, e) = element_around(breaks, per, c);
    if e - s <= w {
        return None;
    }
    let a2 = a.max(s).min(e - w);
    let a2 = if a2 < 0.0 { a2 + per } else { a2 };
    (a2 + w <= per + 1e-9).then_some((a2, a2 + w))
}

/// Joints on convex corners (the original's corner joint types), straddling
/// each corner (rule AM5; corrected: not placed just after it).
pub fn corner_joint_spans(pts: &[P], n: u32, w: f64) -> Vec<(f64, f64)> {
    let count = pts.len();
    let mut corners = vec![];
    let mut acc = 0.0;
    let ccw = runs_ccw(pts);
    for i in 0..count {
        let (ang, cvx) = corner_at_dir(pts, i, ccw);
        if cvx && ang < 180.0 - crate::nest::ELEMENT_CORNER_DEG {
            corners.push((acc, ang));
        }
        acc += dist(pts[i], pts[(i + 1) % count]);
    }
    if corners.is_empty() || n == 0 {
        return vec![];
    }
    // The start corner holds the lead-in, where a joint would be refused
    // (rule MJ2): use the other corners when there are enough.
    let corners: Vec<(f64, f64)> = if corners.len() > n as usize && corners[0].0 < 1e-9 { corners[1..].to_vec() } else { corners };
    let n = (n as usize).min(corners.len());
    (0..n).map(|k| corners[k * corners.len() / n]).map(|(d, ang)| crate::joints::corner_span(d, ang, w)).collect()
}

/// A joint's gap (from, to, mm along the contour) and its lead-out and lead-in.
type JointSpan = ((f64, f64), (Vec<P>, Vec<P>));

/// BL96: the micro-joints the program a part was opened from left in the
/// contour `pts` (sheet coordinates, `per` long) of the copy `pl`: each gap's
/// span along it, the one that ends where it starts ending at `per`, and
/// where the head pierces again after it: its lead-in from the scrap to the
/// gap's end, or the gap's end alone. Joints the contour doesn't run through
/// (edited away) are left out.
fn program_joint_spans(c: &crate::dxf::CustomGeo, pl: &Placed, pts: &[P], per: f64) -> Vec<JointSpan> {
    c.program_joints
        .iter()
        .filter_map(|j| {
            let (from, to) = (pl.map(j.from), pl.map(j.to));
            let (_, qa, a) = project_on(pts, from);
            let (_, qb, mut b) = project_on(pts, to);
            if dist(qa, from) > 0.01 || dist(qb, to) > 0.01 {
                return None;
            }
            if b <= a && (b < 1e-6 || per - b < 1e-6) {
                b = per;
            }
            if b <= a + 1e-9 {
                return None;
            }
            let end = point_at(pts, b);
            let mut out = vec![point_at(pts, a)];
            out.extend(j.out.map(|q| pl.map(q)));
            Some(((a, b), (out, if j.has_lead() { vec![pl.map(j.pierce), end] } else { vec![end] })))
        })
        .collect()
}

/// A joint's lead-out (from the gap's start out into the scrap) and lead-in
/// (from the scrap back to the gap's end), see `joints::lead_paths` (AM6):
/// D off the contour, leaning away from the gap by D / tan(angle) for the
/// inclined forms; the lead-out is just the gap start when D_out ≤ 2·tol.
#[allow(clippy::too_many_arguments)]
pub fn joint_lead_paths(pts: &[P], inner: bool, a: f64, b: f64, d_in: f64, d_out: f64, angle: f64, forms: (bool, bool), tol: f64) -> (Vec<P>, Vec<P>) {
    let pa = point_at(pts, a);
    let pb = point_at(pts, b);
    let ta = crate::leads::dir_at(pts, a, true);
    let tb = crate::leads::dir_at(pts, b, false);
    let na = crate::leads::scrap_normal(pts, inner, ta);
    let nb = crate::leads::scrap_normal(pts, inner, tb);
    crate::joints::lead_paths(pa, ta, na, pb, tb, nb, d_in, d_out, angle, forms, tol)
}

/// Edit a joint's lead by dragging its free end (rule J8): the lead keeps its foot at the gap; its angle from the contour is
/// kept between 0° and 90° (the original limits it to −90…90 and falls back to 0),
/// and its length is the distance to the pointer. Returns (length, angle).
pub fn edit_joint_lead(foot: P, back_tangent: P, scrap_normal: P, pointer: P) -> (f64, f64) {
    let v = [pointer[0] - foot[0], pointer[1] - foot[1]];
    let along = v[0] * back_tangent[0] + v[1] * back_tangent[1];
    let across = v[0] * scrap_normal[0] + v[1] * scrap_normal[1];
    let len = (along * along + across * across).sqrt();
    let mut ang = across.atan2(along).to_degrees();
    if !(-90.0..=90.0).contains(&ang) {
        ang = 0.0;
    }
    (len, ang.clamp(0.0, 90.0))
}

#[cfg(test)]
mod joint_tests {
    use super::*;
    use crate::nest::{JointType, Part, PartTech, Placed, Shape, SheetSpec};

    fn plan_for(tech: PartTech) -> SheetPlan {
        let parts = vec![Part { name: "S".into(), shape: Shape::Rectangle, w: 200.0, h: 100.0, qty: 1, rotate: false, color: 0, tech: Some(tech), custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let pl = Placed { part: 0, x: 50.0, y: 50.0, w: 200.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() };
        let spec = SheetSpec { w: 1000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        plan(&parts, &[pl], &spec)
    }

    #[test]
    fn fallback_speed_follows_any_thickness() {
        // TH1: a typed thickness between two in the list is read between them.
        assert_eq!(cut_speed(0, 3.0), 5000.0);
        assert_eq!(cut_speed(0, 4.0), 4000.0);
        assert_eq!(cut_speed(0, 0.5), 20000.0, "thinner than the list: its first value");
        assert_eq!(cut_speed(0, 40.0), 800.0, "thicker: its last");
        let quarter = cut_speed(0, 6.35);
        assert!(quarter < 3000.0 && quarter > 1800.0, "{quarter}");
    }

    #[test]
    fn joint_types_follow_the_original_numbering() {
        assert_eq!([1, 2, 7, 8, 3, 6, 9, 11, 12, -1].map(JointType::category), [1, 1, 2, 2, 4, 4, 4, 4, 0, 0]);
        assert!(JointType::in_corner(JointType::Corner.code()) && !JointType::in_corner(JointType::Leads.code()));
        assert_eq!(JointType::category(JointType::Gap.code()), 4);
        let d = PartTech::default();
        assert_eq!((d.joint_type, d.joint_lead, d.joint_angle, d.joint_width), (JointType::Gap, 10.0, 45.0, 0.5));
    }

    #[test]
    fn a_gap_slides_off_a_corner_and_needs_a_long_enough_element() {
        let sq = vec![[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]];
        let breaks = element_breaks(&sq);
        assert_eq!(breaks, vec![0.0, 100.0, 150.0, 250.0]);
        // Straddling the corner at 100: moved wholly onto the edge holding its middle.
        assert_eq!(fit_joint(&breaks, 300.0, 98.5, 100.5), Some((98.0, 100.0)));
        assert_eq!(fit_joint(&breaks, 300.0, 99.0, 101.0), Some((100.0, 102.0)));
        // Corrected (J5): the element only has to be longer
        // than the gap — a 6 mm gap fits the 50 mm side; a 60 mm one doesn't.
        assert_eq!(fit_joint(&breaks, 300.0, 120.0, 126.0), Some((120.0, 126.0)));
        assert_eq!(fit_joint(&breaks, 300.0, 100.0, 160.0), None);
        assert!(fit_joint(&breaks, 300.0, 40.0, 46.0).is_some());
    }

    #[test]
    fn joints_with_leads_cut_out_into_the_scrap_and_re_pierce() {
        let t = PartTech { micro_joints: 4, joint_type: JointType::Leads, ..PartTech::default() };
        let p = plan_for(t);
        let c = &p.contours[0];
        assert_eq!(c.joints.len(), 4);
        assert_eq!(c.joint_leads.len(), 4);
        // The contour starts at its first joint's lead-in and ends at that
        // joint's lead-out (MJ5): 4 pierces, not 1 + 4.
        assert!(c.closing);
        assert_eq!(p.pierces, 4);
        assert_eq!(c.lead_in, c.joint_leads[3].1[0]);
        assert!((c.joints[3].1 - perimeter(&c.points)).abs() < 1e-6, "the closing joint ends the contour");
        let body = [[50.0, 50.0], [250.0, 50.0], [250.0, 150.0], [50.0, 150.0]];
        for (out, back) in &c.joint_leads {
            assert!(!crate::nest::point_in_poly(&body, out[1]), "lead-out ends in the scrap");
            assert!(!crate::nest::point_in_poly(&body, back[0]), "lead-in starts in the scrap");
            // Kept inside the 5 mm part gap.
            let reach = |q: P| (q[0] - 50.0).min(250.0 - q[0]).min(q[1] - 50.0).min(150.0 - q[1]).abs();
            assert!(reach(out[1]) <= 5.0 * crate::nest::JOINT_LEAD_REACH + 1e-6);
        }
        let plain = plan_for(PartTech { micro_joints: 4, ..PartTech::default() });
        assert!(p.cut_len > plain.cut_len);
        let parts = vec![Part { name: "S".into(), shape: Shape::Rectangle, w: 200.0, h: 100.0, qty: 1, rotate: false, color: 0, tech: Some(t), custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let pl = Placed { part: 0, x: 50.0, y: 50.0, w: 200.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() };
        let spec = SheetSpec { w: 1000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let prog = program(1, &parts, &[pl], &spec, &p);
        assert_eq!(prog.matches("JOINT LEAD-OUT").count(), 4);
        assert_eq!(prog.matches("PIERCE JOINT").count(), 3);
        assert!(!prog.contains("( LEAD-OUT )"), "the closing joint's lead-out ends the cut");
    }

    #[test]
    fn overlap_cuts_past_the_start_and_joints_space_by_distance() {
        let base = plan_for(PartTech { lead_out: 0.0, ..PartTech::default() });
        let ov = plan_for(PartTech { lead_out: 0.0, overlap: 0.5, ..PartTech::default() });
        assert!((ov.cut_len - base.cut_len - 0.5).abs() < 1e-6);
        assert_eq!(ov.contours[0].overlap, 0.5);
        let parts = vec![Part { name: "S".into(), shape: Shape::Rectangle, w: 200.0, h: 100.0, qty: 1, rotate: false, color: 0, tech: Some(PartTech { overlap: 0.5, ..PartTech::default() }), custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let pl = Placed { part: 0, x: 50.0, y: 50.0, w: 200.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() };
        let spec = SheetSpec { w: 1000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        assert!(program(1, &parts, &[pl], &spec, &plan(&parts, &[pl], &spec)).contains("( OVERLAP )"));
        // 600 mm round at one per 100 mm (CT1 F150): 6 joints.
        let every = plan_for(PartTech { joint_every: 100.0, micro_joints: 0, ..PartTech::default() });
        assert_eq!(every.contours[0].joints.len(), 6);
    }

    #[test]
    fn joints_near_the_lead_or_each_other_are_refused() {
        use crate::nest::joint_too_near;
        // MJ2: refused when distance <= own width + other's size.
        assert!(joint_too_near([0.0, 2.5], 0.5, &[([0.0, 0.0], 2.0)]));
        assert!(!joint_too_near([0.0, 2.6], 0.5, &[([0.0, 0.0], 2.0)]));
        // Two joints picked on the same spot of the long side: only one is kept.
        let mut t = PartTech::default();
        t.joint_picks[0] = Some((0, [100.0, 0.0]));
        t.joint_picks[1] = Some((0, [100.6, 0.0]));
        assert_eq!(plan_for(t).contours[0].joints.len(), 1);
        t.joint_picks[1] = Some((0, [140.0, 0.0]));
        assert_eq!(plan_for(t).contours[0].joints.len(), 2);
    }

    #[test]
    fn small_holes_take_their_own_quality() {
        use crate::nest::{equivalent_radius, quality_for_radius, CutQuality, CutRange};
        // A circle of radius 4 has equivalent radius 4.
        assert!((equivalent_radius(std::f64::consts::PI * 16.0) - 4.0).abs() < 1e-9);
        let q = |n| CutQuality::new(n).unwrap();
        let rows = [CutRange { on: true, min_r: 0.0, max_r: 5.0, quality: q(1) }, CutRange { on: true, min_r: 5.0, max_r: 50.0, quality: q(3) }, CutRange::default()];
        assert_eq!(quality_for_radius(&rows, 4.0, 0.0), Some(q(1)));
        assert_eq!(quality_for_radius(&rows, 5.0, 0.0), Some(q(3)), "upper limit not included");
        assert_eq!(quality_for_radius(&rows, 60.0, 0.0), None);
        let late = [CutRange { on: true, min_r: 10.0, max_r: 20.0, quality: q(1) }, CutRange::default(), CutRange::default()];
        assert_eq!(quality_for_radius(&late, 4.0, 0.0), None, "first row starts above the radius");
        // In the plan: the part's outside (r ≈ 79.8) keeps quality 3, a quality-1 row slows a matching contour.
        let t = PartTech { cut_ranges: [CutRange { on: true, min_r: 0.0, max_r: 100.0, quality: q(1) }, CutRange::default(), CutRange::default()], ..PartTech::default() };
        let (slow, normal) = (plan_for(t), plan_for(PartTech::default()));
        assert!(slow.contours[0].feed < normal.contours[0].feed);
    }

    #[test]
    fn corner_joints_straddle_corners() {
        // Corrected (AM5): a corner joint straddles the corner.
        let p = plan_for(PartTech { micro_joints: 2, joint_type: JointType::Corner, ..PartTech::default() });
        let c = &p.contours[0];
        assert_eq!(c.joints.len(), 2);
        let breaks = element_breaks(&c.points);
        for j in &c.joints {
            let mid = (j.0 + j.1) / 2.0;
            assert!(breaks.iter().any(|b| (b - mid).abs() < 1e-6), "joint {j:?} centred on a corner {breaks:?}");
            assert!((j.1 - j.0 - 0.5 * 2.0f64.sqrt()).abs() < 1e-6, "S / sin 45° across a 90° corner");
        }
    }

    #[test]
    fn automatic_joints_are_centred_on_the_sides() {
        // 200 × 100 from its corner, one per 100 mm: 2 on each long side, 1 in
        // the middle of each short side (AM4).
        let p = plan_for(PartTech { joint_every: 100.0, ..PartTech::default() });
        let c = &p.contours[0];
        let mids: Vec<f64> = c.joints.iter().map(|j| (j.0 + j.1) / 2.0).collect();
        let want = [50.0, 150.0, 250.0, 350.0, 450.0, 550.0];
        assert!(mids.len() == 6 && mids.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6), "{mids:?}");
    }

    #[test]
    fn holes_get_automatic_joints_too() {
        // Plate 200 × 200 with a Ø80 hole (251 mm round): ceil 2.5 = 3 → 4 joints;
        // the outside (800 mm): 8. A fixed count stays on the outside only.
        let parts = vec![Part { name: "H".into(), shape: Shape::PlateHole, w: 200.0, h: 200.0, qty: 1, rotate: false, color: 0, tech: Some(PartTech { joint_every: 100.0, ..PartTech::default() }), custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let pl = Placed { part: 0, x: 50.0, y: 50.0, w: 200.0, h: 200.0, turns: 0, mirror: false, spin: Default::default() };
        let spec = SheetSpec { w: 1000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let p = plan(&parts, &[pl], &spec);
        let hole = p.contours.iter().find(|c| c.inner).unwrap();
        let outer = p.contours.iter().find(|c| !c.inner).unwrap();
        assert_eq!((hole.joints.len(), outer.joints.len()), (4, 8));
        let mut fixed = parts.clone();
        fixed[0].tech = Some(PartTech { micro_joints: 4, ..PartTech::default() });
        let p = plan(&fixed, &[pl], &spec);
        assert!(p.contours.iter().find(|c| c.inner).unwrap().joints.is_empty());
    }

    #[test]
    fn machine_leads_reach_the_program_and_keep_clear_of_neighbours() {
        // Parts without technology get the machine's tables: a rectangle's lead is a
        // 7 mm corner lead extending its first side (laser template B209/B232).
        let r = |x: f64| Placed { part: 0, x, y: 20.0, w: 100.0, h: 50.0, turns: 0, mirror: false, spin: Default::default() };
        let parts = vec![Part { name: "R".into(), shape: Shape::Rectangle, w: 100.0, h: 50.0, qty: 2, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let spec = SheetSpec { w: 1000.0, h: 1000.0, margin: 5.0, gap: 3.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let alone = plan(&parts, &[r(200.0)], &spec);
        let c = &alone.contours[0];
        assert_eq!(c.points[0], [200.0, 20.0]);
        assert!((c.lead_in[0] - 193.0).abs() < 1e-6 && (c.lead_in[1] - 20.0).abs() < 1e-6, "{:?}", c.lead_in);
        let prog = program(1, &parts, &[r(200.0)], &spec, &alone);
        assert!(prog.contains("( LEAD-IN )") && prog.contains("( LEAD-OUT )"));
        // A neighbour 3 mm to the left: the 7 mm lead would cut into it, so it is
        // moved along the contour (B185 = 3) and stays clear.
        let both = [Placed { y: 10.0, ..r(97.0) }, r(200.0)];
        let p = plan(&parts, &both, &spec);
        let left: Vec<P> = vec![[97.0, 10.0], [197.0, 10.0], [197.0, 60.0], [97.0, 60.0]];
        assert!(crate::leads::path_hits(&c.lead_path, c.points[0], &[&left], 0.05), "the unmoved lead would hit it");
        for c in p.contours.iter().filter(|c| c.part_no == 2) {
            assert!(!crate::leads::path_hits(&c.lead_path, c.points[0], &[&left], 0.05), "{:?}", c.lead_path);
            assert!(!crate::nest::point_in_poly(&left, c.lead_in));
        }
    }

    #[test]
    fn dragging_a_joint_lead_sets_its_length_and_angle() {
        let foot = [0.0, 0.0];
        let (l, a) = edit_joint_lead(foot, [-1.0, 0.0], [0.0, 1.0], [-3.0, 3.0]);
        assert!((l - 18f64.sqrt()).abs() < 1e-9 && (a - 45.0).abs() < 1e-9);
        let (_, a) = edit_joint_lead(foot, [-1.0, 0.0], [0.0, 1.0], [0.0, 4.0]);
        assert!((a - 90.0).abs() < 1e-9);
        // Pointing forward over the gap: outside −90…90, the original falls back to 0.
        let (_, a) = edit_joint_lead(foot, [-1.0, 0.0], [0.0, 1.0], [3.0, -1.0]);
        assert_eq!(a, 0.0);
    }
}

#[cfg(test)]
mod manual_tests {
    use super::*;
    use crate::nest::{Part, Placed, Shape, SheetSpec};

    fn setup() -> (Vec<Part>, Vec<Placed>, SheetSpec) {
        let p = |shape, w, h| Part { name: "P".into(), shape, w, h, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] };
        let parts = vec![p(Shape::PlateHole, 200.0, 200.0), p(Shape::Rectangle, 100.0, 50.0)];
        let placed = vec![
            Placed { part: 0, x: 10.0, y: 10.0, w: 200.0, h: 200.0, turns: 0, mirror: false, spin: Default::default() },
            Placed { part: 1, x: 300.0, y: 10.0, w: 100.0, h: 50.0, turns: 0, mirror: false, spin: Default::default() },
        ];
        (parts, placed, SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] })
    }

    #[test]
    fn picking_finds_the_nearest_contour() {
        let (parts, placed, _) = setup();
        let (i, ci, q) = nearest_contour(&parts, &placed, [10.5, 100.0], 2.0).unwrap();
        assert_eq!((i, ci), (0, 1), "the plate's outside");
        assert!((q[0] - 10.0).abs() < 1e-6);
        let (i, ci, _) = nearest_contour(&parts, &placed, [400.0, 30.0], 2.0).unwrap();
        assert_eq!((i, ci), (1, 0));
        assert!(nearest_contour(&parts, &placed, [700.0, 300.0], 2.0).is_none());
    }

    #[test]
    fn manual_picks_go_first_holes_before_the_outside_and_once_only() {
        let (parts, placed, _) = setup();
        let outer = ManualCut { placed: 0, contour: 1, start: [10.0, 100.0], reverse: false, whole: None };
        let small = ManualCut { placed: 1, contour: 0, start: [400.0, 30.0], reverse: true, whole: None };
        let jobs = cut_jobs(&parts, &placed, &hand_holes(&parts, &placed), &HoleOrder::default(), &[0, 1], &[small, outer, outer]);
        let order: Vec<(usize, usize, bool)> = jobs.iter().map(|j| (j.0, j.1, j.2.is_some())).collect();
        // The small part, then the plate's hole (automatic, inserted), then its outside.
        assert_eq!(order, vec![(1, 0, true), (0, 0, false), (0, 1, true)]);
    }

    /// A 600 plate with a Ø240 hole, a 50 square in the hole and one beside it.
    fn frame() -> (Vec<Part>, Vec<Placed>, SheetSpec) {
        let (mut parts, _, spec) = setup();
        parts[0].w = 600.0;
        parts[0].h = 600.0;
        parts[1].w = 50.0;
        parts[1].h = 50.0;
        let at = |part, x, y, w, h| Placed { part, x, y, w, h, turns: 0, mirror: false, spin: Default::default() };
        (parts, vec![at(0, 10.0, 10.0, 600.0, 600.0), at(1, 285.0, 285.0, 50.0, 50.0), at(1, 700.0, 10.0, 50.0, 50.0)], spec)
    }

    #[test]
    fn a_picked_frame_cuts_the_part_in_its_hole_first() {
        // CO2: picking the plate's outside or its hole cuts the part sitting
        // in the hole first, and a pick on that part keeps its start.
        let (parts, placed, _) = frame();
        let outer = ManualCut { placed: 0, contour: 1, start: [10.0, 300.0], reverse: false, whole: None };
        let hole = ManualCut { placed: 0, contour: 0, start: [430.0, 310.0], reverse: false, whole: None };
        let inner = ManualCut { placed: 1, contour: 0, start: [285.0, 300.0], reverse: true, whole: None };
        let order = |m: &[ManualCut]| cut_jobs(&parts, &placed, &hand_holes(&parts, &placed), &HoleOrder::default(), &[1, 0, 2], m).iter().map(|j| (j.0, j.1, j.2.is_some())).collect::<Vec<_>>();
        assert_eq!(order(&[outer, inner]), vec![(1, 0, true), (0, 0, false), (0, 1, true), (2, 0, false)]);
        assert_eq!(order(&[hole]), vec![(1, 0, false), (0, 0, true), (0, 1, false), (2, 0, false)]);
    }

    #[test]
    fn verify_flags_a_part_cut_after_the_hole_it_sits_in() {
        let (parts, placed, spec) = frame();
        let late = |t: &String| t.contains("sitting in it (2)") && t.contains("drop first");
        let pick = ManualCut { placed: 0, contour: 1, start: [10.0, 300.0], reverse: false, whole: None };
        let mut p = plan_manual(&parts, &placed, &spec, &[pick]);
        assert!(!crate::drawing::verify_machining(&p).iter().any(late));
        // The part in the hole moved to the end, after the plate's hole.
        let k = p.contours.iter().position(|c| c.part_no == 2).unwrap();
        let c = p.contours.remove(k);
        p.contours.push(c);
        let probs = crate::drawing::verify_machining(&p);
        assert!(probs.iter().any(late), "{probs:?}");
    }

    #[test]
    fn the_plan_starts_where_picked_and_can_cut_the_other_way() {
        let (parts, placed, spec) = setup();
        let auto = plan(&parts, &placed, &spec);
        let pick = ManualCut { placed: 1, contour: 0, start: [350.0, 10.0], reverse: false, whole: None };
        let p = plan_manual(&parts, &placed, &spec, &[pick]);
        let c = &p.contours[0];
        assert!(c.manual && c.part_no == 2);
        assert!((c.points[0][0] - 350.0).abs() < 1e-6 && (c.points[0][1] - 10.0).abs() < 1e-6);
        assert_eq!(p.contours.len(), auto.contours.len());
        let rev = plan_manual(&parts, &placed, &spec, &[ManualCut { reverse: true, ..pick }]);
        let a = signed_area2(&c.points);
        let b = signed_area2(&rev.contours[0].points);
        assert!(a * b < 0.0, "reversed direction");
        let prog = program(1, &parts, &placed, &spec, &p);
        assert_eq!(prog.matches("MANUAL CUT").count(), 1);
    }
}

#[cfg(test)]
mod kerf_plan_tests {
    //! Kerf compensation through the cut plan and the programs (KC1–KC15).
    use super::*;
    use crate::kerf::Side;
    use crate::nest::{Part, Placed, Shape, SheetSpec};

    fn part(shape: Shape, w: f64, h: f64, custom: Option<crate::dxf::CustomGeo>) -> Part {
        Part { name: "P".into(), shape, w, h, qty: 1, rotate: false, color: 0, tech: None, custom: custom.map(std::sync::Arc::new), rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }
    }
    fn at(x: f64, y: f64, w: f64, h: f64, mirror: bool) -> Placed {
        Placed { part: 0, x, y, w, h, turns: 0, mirror, spin: Default::default() }
    }
    fn spec() -> SheetSpec {
        SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] }
    }
    /// A drawing part from outline and holes as drawn (direction kept).
    fn drawn(outline: Vec<P>, holes: Vec<Vec<P>>) -> Part {
        let g = crate::dxf::CustomGeo { w: 100.0, h: 60.0, outline, holes, fills: vec![], hole_fills: vec![], marks: vec![], texts: vec![], contours: vec![], hand_order: vec![], program_leads: vec![], program_ends: vec![], program_corners: vec![], program_end_joints: vec![], program_origin: None, program_splits: vec![], program_plain_ends: vec![], program_joints: vec![] };
        part(Shape::Custom, 100.0, 60.0, Some(g))
    }
    fn sides(p: &SheetPlan) -> Vec<(bool, Side)> {
        p.contours.iter().map(|c| (c.inner, c.comp.side)).collect()
    }
    fn machine(text: &str) {
        crate::ct1::set_thread_active(Some(crate::ct1::MachineTech::from_text(text)));
    }

    #[test]
    fn a_mirrored_part_is_compensated_on_the_other_side() {
        crate::ct1::set_thread_active(None);
        let parts = vec![part(Shape::PlateHole, 100.0, 60.0, None)];
        let plain = plan(&parts, &[at(10.0, 10.0, 100.0, 60.0, false)], &spec());
        let mirrored = plan(&parts, &[at(10.0, 10.0, 100.0, 60.0, true)], &spec());
        // Built-in shapes run counter-clockwise: hole left (G41), outside right (G42).
        assert_eq!(sides(&plain), vec![(true, Side::Left), (false, Side::Right)]);
        // Mirrored they run clockwise: the scrap is on the other side.
        assert_eq!(sides(&mirrored), vec![(true, Side::Right), (false, Side::Left)]);
        let prog = program(1, &parts, &[at(10.0, 10.0, 100.0, 60.0, true)], &spec(), &mirrored);
        assert!(prog.contains("G42 D1") && prog.contains("G41 D2"), "{prog}");
        // The BLM post: the same sides, no corrector number.
        let sub = crate::blm::subprogram("P", &mirrored, 1, [10.0, 10.0]);
        let words: Vec<&str> = sub.lines().filter_map(|l| l.split_whitespace().nth(1).filter(|w| w.starts_with("G4"))).collect();
        assert_eq!(words, vec!["G42", "G41"], "{sub}");
        let sub = crate::blm::subprogram("P", &plain, 1, [10.0, 10.0]);
        let words: Vec<&str> = sub.lines().filter_map(|l| l.split_whitespace().nth(1).filter(|w| w.starts_with("G4"))).collect();
        assert_eq!(words, vec!["G41", "G42"], "{sub}");
    }

    #[test]
    fn a_clockwise_drawing_is_compensated_on_its_scrap_side() {
        crate::ct1::set_thread_active(None);
        // Outline drawn clockwise, hole drawn clockwise.
        let outline = vec![[0.0, 0.0], [0.0, 60.0], [100.0, 60.0], [100.0, 0.0]];
        let hole = vec![[40.0, 20.0], [40.0, 40.0], [60.0, 40.0], [60.0, 20.0]];
        let parts = vec![drawn(outline, vec![hole])];
        let p = plan(&parts, &[at(10.0, 10.0, 100.0, 60.0, false)], &spec());
        assert_eq!(sides(&p), vec![(true, Side::Right), (false, Side::Left)]);
        let prog = program(1, &parts, &[at(10.0, 10.0, 100.0, 60.0, false)], &spec(), &p);
        assert!(prog.contains("G42 D1") && prog.contains("G41 D2"), "{prog}");
    }

    #[test]
    fn a_contour_reversed_by_hand_flips_its_side() {
        crate::ct1::set_thread_active(None);
        let parts = vec![part(Shape::Rectangle, 100.0, 60.0, None)];
        let pl = [at(10.0, 10.0, 100.0, 60.0, false)];
        let fwd = plan_manual(&parts, &pl, &spec(), &[ManualCut { placed: 0, contour: 0, start: [60.0, 10.0], reverse: false, whole: None }]);
        let rev = plan_manual(&parts, &pl, &spec(), &[ManualCut { placed: 0, contour: 0, start: [60.0, 10.0], reverse: true, whole: None }]);
        assert_eq!((fwd.contours[0].comp.side, rev.contours[0].comp.side), (Side::Right, Side::Left));
    }

    #[test]
    fn control_words_are_written_once_per_change_and_cancelled_at_the_end() {
        crate::ct1::set_thread_active(None);
        let parts = vec![part(Shape::PlateHole, 100.0, 60.0, None)];
        let pl = [at(10.0, 10.0, 100.0, 60.0, false), Placed { part: 0, ..at(150.0, 10.0, 100.0, 60.0, false) }];
        let p = plan(&parts, &pl, &spec());
        let prog = program(1, &parts, &pl, &spec(), &p);
        // hole, outside, hole, outside: the word changes every contour.
        assert_eq!(prog.matches("G41 D1").count(), 2, "{prog}");
        assert_eq!(prog.matches("G42 D2").count(), 2);
        assert_eq!(prog.matches("G40").count(), 1, "one cancel, on the way home: {prog}");
        assert!(prog.contains("G0 G40 X0.00 Y0.00"), "{prog}");
        // The word rides on the first lead-in move.
        assert!(prog.lines().any(|l| l.contains("G1 G41 D1 X") && l.contains("LEAD-IN")), "{prog}");
        // Two plain rectangles: one word for both.
        let parts = vec![part(Shape::Rectangle, 100.0, 60.0, None)];
        let p = plan(&parts, &pl, &spec());
        let prog = program(1, &parts, &pl, &spec(), &p);
        assert_eq!(prog.matches("G42 D2").count(), 1, "{prog}");
        assert!(prog.contains("( KERF 0.30 MM - CONTROL G41/G42 )"));
    }

    #[test]
    fn a_material_section_sets_its_own_correctors_and_cutter_radius() {
        machine("B002 0.12\nB124 1\nB125 2\nZ000 \"*\"\nZ001 -1\nZ002 99\nZ004 0.2\nZ024 5\nZ025 6\nZ999 0\n");
        let parts = vec![part(Shape::PlateHole, 100.0, 60.0, None)];
        let p = plan(&parts, &[at(10.0, 10.0, 100.0, 60.0, false)], &spec());
        let c: Vec<(u32, f64)> = p.contours.iter().map(|c| (c.comp.corrector, c.comp.radius)).collect();
        assert_eq!(c, vec![(5, 0.2), (6, 0.2)]);
        assert!((crate::kerf::kerf_mm(&spec()) - 0.4).abs() < 1e-12);
        crate::ct1::set_thread_active(None);
    }

    #[test]
    fn system_compensation_cuts_the_offset_path_and_moves_the_pierce() {
        machine("B116 ON\nB117 OFF\nB002 0.5\nA017 2\n");
        let parts = vec![part(Shape::Rectangle, 100.0, 60.0, None)];
        let pl = [at(10.0, 10.0, 100.0, 60.0, false)];
        let p = plan(&parts, &pl, &spec());
        let c = &p.contours[0];
        assert!(c.comp.system && !c.comp.control);
        // The beam's centre runs 0.5 mm outside the part, sharp corners.
        let (lo, hi) = c.points.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), q| ([lo[0].min(q[0]), lo[1].min(q[1])], [hi[0].max(q[0]), hi[1].max(q[1])]));
        assert!((lo[0] - 9.5).abs() < 1e-9 && (lo[1] - 9.5).abs() < 1e-9 && (hi[0] - 110.5).abs() < 1e-9 && (hi[1] - 70.5).abs() < 1e-9, "{lo:?} {hi:?}");
        // The pierce moved off the drawn lead with it, out in the scrap.
        assert_eq!(c.lead_in, c.lead_path[0]);
        assert!(!crate::nest::point_in_poly(&c.points, c.lead_in));
        // Time and length follow the longer path; the program has no G41/G42.
        let nominal = { crate::ct1::set_thread_active(None); plan(&parts, &pl, &spec()) };
        assert!(p.cut_len > nominal.cut_len + 2.0, "{} vs {}", p.cut_len, nominal.cut_len);
        machine("B116 ON\nB117 OFF\nB002 0.5\nA017 2\n");
        let prog = program(1, &parts, &pl, &spec(), &p);
        assert!(!prog.contains("G41") && !prog.contains("G42") && !prog.contains("G40"), "{prog}");
        assert!(prog.contains("( KERF 1.00 MM - OFFSET PATH )"));
        assert!(prog.contains("X9.50 Y9.50") || prog.contains("X110.50 Y9.50"), "{prog}");
        // The job can switch it off again: the drawn path, control words back.
        let sp = SheetSpec { kerf: crate::kerf::KerfChoice { control: Some(true), system: Some(false) }, ..spec() };
        let p2 = plan(&parts, &pl, &sp);
        assert_eq!(p2.contours[0].comp.word(), Some((Side::Right, 2)));
        assert!(p2.contours[0].points.iter().all(|q| q[0] >= 10.0 - 1e-9 && q[1] >= 10.0 - 1e-9));
        crate::ct1::set_thread_active(None);
    }

    #[test]
    fn a_hole_no_bigger_than_the_kerf_is_reported_and_not_cut() {
        machine("B116 ON\nB117 OFF\nB002 0.15\n");
        let tiny: Vec<P> = (0..24).map(|k| {
            let t = std::f64::consts::TAU * k as f64 / 24.0;
            [50.0 + 0.1 * t.cos(), 30.0 + 0.1 * t.sin()]
        }).collect();
        let outline = vec![[0.0, 0.0], [100.0, 0.0], [100.0, 60.0], [0.0, 60.0]];
        let parts = vec![drawn(outline, vec![tiny])];
        let p = plan(&parts, &[at(10.0, 10.0, 100.0, 60.0, false)], &spec());
        assert_eq!(p.contours.len(), 1, "only the outside is cut");
        assert_eq!(p.pierces, 1);
        assert_eq!(p.kerf_issues.len(), 1);
        assert!(p.kerf_issues[0].1 && p.kerf_issues[0].2.contains("not cut"), "{:?}", p.kerf_issues);
        crate::ct1::set_thread_active(None);
    }

    /// A 200 × 100 plate with a 6 mm hole, as one part without technology of its own.
    fn plate_with_hole(material: usize, thickness: f64) -> SheetPlan {
        let (parts, placed, spec) = plate_job(material, thickness);
        plan(&parts, &placed, &spec)
    }

    fn plate_job(material: usize, thickness: f64) -> (Vec<Part>, Vec<Placed>, SheetSpec) {
        let mut part = Part { name: "P".into(), shape: Shape::Rectangle, w: 200.0, h: 100.0, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] };
        let hole: Vec<P> = (0..48).map(|k| {
            let a = k as f64 * std::f64::consts::TAU / 48.0;
            [100.0 + 3.0 * a.cos(), 50.0 + 3.0 * a.sin()]
        }).collect();
        part.custom = Some(std::sync::Arc::new(crate::dxf::CustomGeo { outline: vec![[0.0, 0.0], [200.0, 0.0], [200.0, 100.0], [0.0, 100.0]], holes: vec![hole], fills: vec![], hole_fills: vec![], marks: vec![], texts: vec![], w: 200.0, h: 100.0, contours: vec![], hand_order: vec![], program_leads: vec![], program_ends: vec![], program_corners: vec![], program_end_joints: vec![], program_origin: None, program_splits: vec![], program_plain_ends: vec![], program_joints: vec![] }));
        part.shape = Shape::Custom;
        let pl = Placed { part: 0, x: 50.0, y: 50.0, w: 200.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() };
        let spec = SheetSpec { w: 1000.0, h: 1000.0, margin: 5.0, gap: 5.0, material, thickness, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        (vec![part], vec![pl], spec)
    }

    #[test]
    fn times_come_from_the_machines_table_and_time_file() {
        // Stainless 3 mm, nitrogen (gas 1); the section's size bands send the
        // hole (Ø6, r 3) to quality 2 and the outside to quality 3 (MTL10, TT8).
        let mut mt = crate::ct1::MachineTech::from_text("A051 40000\nA058 3000\nZ000 \"##MATEXP0100##\"\nZ001 2.7\nZ002 3.2\nZ010 0\nZ011 2\nZ012 0\nZ010 2\nZ011 5\nZ012 1\nZ010 5\nZ011 99999\nZ012 2\nZ999 0\n");
        let time = crate::cuttime::TimeSettings::from_text("D014 3\nD017 2\nD018 2\nD168 3\nH006 0.7\nP001 0 999999 10000 10000 10000 10000 114000 140000\nO001 0 999999 10000 10000 10000 10000 114000 140000\n");
        mt.speed_files = std::sync::Arc::new(crate::techtable::SpeedFiles { time, table: Some(crate::techtable::Table::from_text(crate::techtable::demo_table())), fields: Default::default(), gas: 1 });
        crate::ct1::set_thread_active(Some(mt));
        let p = plate_with_hole(1, 3.0);
        let feeds: Vec<(bool, usize, f64)> = p.contours.iter().map(|c| (c.inner, c.quality, c.feed)).collect();
        assert_eq!(feeds, vec![(true, 2, 5000.0), (false, 3, 9500.0)]);
        // Pierce times by quality (TT5): 0.2 s for the hole, 0.3 s + pierce type 1 (5 s) outside.
        assert!((p.times.pierce - 5.5).abs() < 1e-9, "{:?}", p.times);
        // Head down once per contour (H006, CTM12).
        assert!((p.times.head - 1.4).abs() < 1e-9, "{:?}", p.times);
        // The outside's cut takes its length at 9500 mm/min plus the corner stops.
        let out = &p.contours[1];
        let len = contour_cut_len(out);
        assert!(out.time.cut > len / 9500.0 * 60.0 && out.time.cut < len / 9500.0 * 60.0 + 0.5, "{} vs {}", out.time.cut, len / 9500.0 * 60.0);
        assert!((p.seconds - p.times.total()).abs() < 1e-9);
        assert!(matches!(p.timing.speeds.source, crate::techtable::SpeedSource::Table(..)));
        // Every contour is cut at its own speed, with or without a lead-in.
        let (parts, placed, spec) = plate_job(1, 3.0);
        let mut bare = plan(&parts, &placed, &spec);
        for c in &mut bare.contours {
            c.lead_path.clear();
            c.lead_in = c.points[0];
        }
        let prog = program_mm(1, &parts, &placed, &spec, &bare, &[], false, 1);
        let feeds: Vec<&str> = prog.lines().filter_map(|l| l.split_whitespace().find(|w| w.starts_with('F') && w[1..].parse::<f64>().is_ok())).collect();
        assert_eq!(feeds, vec!["F5000", "F9500"], "{prog}");
        // A part with size ranges of its own keeps its quality where none of
        // its ranges fits: the machine's bands don't apply to it (MTL10).
        let (mut parts, placed, spec) = plate_job(1, 3.0);
        let mut ranges: [crate::nest::CutRange; 3] = Default::default();
        ranges[0] = crate::nest::CutRange { on: true, min_r: 0.0, max_r: 5.0, quality: CutQuality::new(1).unwrap() };
        parts[0].tech = Some(PartTech { cut_ranges: ranges, ..PartTech::default() });
        let own = plan(&parts, &placed, &spec);
        let q: Vec<usize> = own.contours.iter().map(|c| c.quality).collect();
        assert_eq!(q, vec![1, CutQuality::FALLBACK.number()]);
        // No table record for 5 mm: the machine's default speed for every contour.
        let p5 = plate_with_hole(1, 5.0);
        assert!(p5.contours.iter().all(|c| c.feed == 3000.0));
        assert_eq!(p5.timing.speeds.source, crate::techtable::SpeedSource::Machine);
        crate::ct1::set_thread_active(None);
    }

    #[test]
    fn the_forward_walk_finds_the_same_points() {
        // A contour with a plain joint and a joint with leads: the beam runs
        // match a walk that measures every point from the start.
        let mut p = plate_with_hole(0, 3.0);
        let mut c = p.contours.remove(1);
        c.joints = vec![(150.0, 151.0), (400.0, 401.0)];
        c.joint_leads = vec![];
        let runs = beam_runs(&c);
        assert_eq!(runs.len(), 3);
        assert!(dist(runs[1][0], point_at(&c.points, 151.0)) < 1e-9 && dist(runs[2][0], point_at(&c.points, 401.0)) < 1e-9);
        assert!(dist(*runs[0].last().unwrap(), point_at(&c.points, 150.0)) < 1e-9);
    }

    #[test]
    fn the_simulation_lasts_as_long_as_the_sheet() {
        let p = plate_with_hole(0, 3.0);
        let total: f64 = crate::sheetsim::ops(&p, &["P".into()]).iter().map(|o| o.secs).sum();
        assert!((total - p.seconds).abs() < 1e-6, "{total} vs {}", p.seconds);
    }

    #[test]
    fn the_installers_template_machine_gives_its_table_speeds() {
        // The template laser of the original's installer (PSTadi02), when this
        // checkout has it: its CF file names the table and the time file.
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../vendor/installer/V44_SP01_METAL/Expert/Exe/DBIMPORT/D200004/FilesCfg");
        let (ct1, cf) = (dir.join("PSTadi02.CT1"), dir.join("PSTadi02.CF1"));
        let Some(mut mt) = crate::ct1::MachineTech::load(&ct1) else { return };
        mt.speed_files = std::sync::Arc::new(crate::techtable::SpeedFiles::find(Some(&ct1), Some(&cf), 1));
        assert!(mt.speed_files.table.as_ref().is_some_and(|t| t.records.len() > 50));
        assert_eq!(mt.speed_files.time.pierce_mode, crate::cuttime::PierceMode::Table);
        crate::ct1::set_thread_active(Some(mt));
        let p = plate_with_hole(1, 3.0);
        // Stainless 2.7–3.2 mm with nitrogen: 5000 mm/min for the Ø6 hole's
        // band, 9500 outside; this record's pierce time is 0.
        let feeds: Vec<f64> = p.contours.iter().map(|c| c.feed).collect();
        assert_eq!(feeds, vec![5000.0, 9500.0], "{}", p.timing.speeds.label());
        assert_eq!(p.times.pierce, 0.0);
        crate::ct1::set_thread_active(None);
    }

    #[test]
    fn rings_in_rings_are_cut_from_the_inside_out() {
        crate::ct1::set_thread_active(None);
        // A frame in a frame's hole with a part in its hole, placed outside
        // in: the innermost first, or the middle frame's hole drops with the
        // uncut part in it (CO31, CO2).
        let square = |a: f64, b: f64| vec![[a, a], [b, a], [b, b], [a, b]];
        let frame = |size: f64, hole: Option<(f64, f64)>| {
            let mut p = drawn(square(0.0, size), hole.map(|(a, b)| vec![square(a, b)]).unwrap_or_default());
            p.w = size;
            p.h = size;
            p
        };
        let parts = vec![frame(300.0, Some((30.0, 270.0))), frame(200.0, Some((40.0, 160.0))), frame(50.0, None)];
        let placed = [(0, 10.0, 300.0), (1, 50.0, 200.0), (2, 100.0, 50.0)].map(|(k, xy, size)| Placed { part: k, ..at(xy, xy, size, size, false) });
        let p = plan(&parts, &placed, &spec());
        let mut order: Vec<usize> = p.contours.iter().map(|c| c.part_no).collect();
        order.dedup();
        assert_eq!(order, vec![3, 2, 1]);
        // A part only inside another's box, not in a hole, keeps its place.
        let solid = vec![part(Shape::Rectangle, 300.0, 300.0, None)];
        let boxed = vec![at(10.0, 10.0, 300.0, 300.0, false), at(50.0, 50.0, 200.0, 200.0, false), at(100.0, 100.0, 50.0, 50.0, false)];
        let mut order: Vec<usize> = plan(&solid, &boxed, &spec()).contours.iter().map(|c| c.part_no).collect();
        order.dedup();
        assert_eq!(order, vec![1, 2, 3]);
    }

    #[test]
    fn remnant_marks_and_lines_run_at_their_own_speed() {
        crate::ct1::set_thread_active(None);
        let parts = vec![part(Shape::Rectangle, 100.0, 60.0, None)];
        let placed = vec![at(10.0, 10.0, 100.0, 60.0, false)];
        let mut p = plan(&parts, &placed, &spec());
        for c in &mut p.contours {
            c.feed = 1234.0;
        }
        let lines = vec![("REMNANT MARK".to_string(), vec![[200.0, 0.0], [200.0, 10.0]]), ("REMNANT LINE".to_string(), vec![[300.0, 0.0], [300.0, 500.0]])];
        let prog = program_mm(1, &parts, &placed, &spec(), &p, &lines, false, 1);
        let tail = &prog[prog.find("( REMNANT MARK )").unwrap()..];
        let feeds: Vec<&str> = tail.lines().filter_map(|l| l.split_whitespace().find(|w| w.starts_with('F'))).collect();
        assert_eq!(feeds, vec![format!("F{:.0}", p.timing.speeds.mark), format!("F{:.0}", p.timing.speeds.cut_for(1))], "{prog}");
    }

    #[test]
    fn blm_without_a_lead_in_still_compensates_and_copies_keep_their_own_leads() {
        crate::ct1::set_thread_active(None);
        let parts = vec![part(Shape::Rectangle, 100.0, 100.0, None)];
        let placed = vec![at(50.0, 50.0, 100.0, 100.0, false), at(250.0, 50.0, 100.0, 100.0, false)];
        let mut p = plan(&parts, &placed, &spec());
        // BL24: no lead-in, control compensation on: the word goes on a short
        // move along the first straight before PROFILE.
        let mut bare = plan(&parts, &placed, &spec());
        for c in &mut bare.contours {
            c.lead_path.clear();
            c.comp.control = true;
            c.comp.side = Side::Right;
        }
        let sub = crate::blm::subprogram("P", &bare, 1, [50.0, 50.0]);
        let at_profile = sub.find("PROFILE").unwrap();
        assert!(sub[..at_profile].contains("G01 G42 X"), "{sub}");
        // Two copies whose leads differ get a subprogram each.
        let set = crate::blm::BlmSettings::for_spec(&spec(), "LC5", "J");
        let one = crate::blm::sheet_set(1, &parts, &placed, &spec(), &p, &[], &[], &Default::default(), &set, 1);
        assert_eq!(one.spf.iter().filter(|f| f.0.contains("70")).count(), 1, "same leads: one subprogram");
        let c2 = p.contours.iter_mut().find(|c| c.part_no == 2).unwrap();
        c2.lead_path[0][0] -= 3.0;
        let two = crate::blm::sheet_set(1, &parts, &placed, &spec(), &p, &[], &[], &Default::default(), &set, 1);
        assert_eq!(two.spf.iter().filter(|f| f.0.contains("70")).count(), 2, "{:?}", two.spf.iter().map(|f| &f.0).collect::<Vec<_>>());
    }
}
#[cfg(test)]
mod edge_lead_tests {
    use crate::nest::*;

    fn plate(corner_start: bool) -> Part {
        let t = PartTech { lead_type: LeadType::Machine, corner_start, ..Default::default() };
        Part { name: "DEMO-001".into(), shape: Shape::Rectangle, w: 100.0, h: 100.0, qty: 1, rotate: true, color: 0, tech: Some(t), custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }
    }

    #[test]
    fn a_lead_that_would_leave_the_sheet_moves_or_shortens() {
        // VP3: the sheet's edge is an obstacle for leads, like another part.
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 0.0, gap: 5.0, material: 0, thickness: 5.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let on = |q: &P| q[0] >= -0.01 && q[1] >= -0.01 && q[0] <= spec.w + 0.01 && q[1] <= spec.h + 0.01;
        // Flush in the sheet's corner, an automatic lead moves to a free side.
        let flush = vec![Placed { part: 0, x: 0.0, y: 0.0, w: 100.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() }];
        let plan = super::plan(&[plate(true)], &flush, &spec);
        let c = &plan.contours[0];
        assert!(c.lead_path.iter().all(on) && crate::leads::path_len(&c.lead_path) > 5.0, "{:?}", c.lead_path);
        // 3 mm in from the edges, a fixed-position lead is shortened to fit.
        let near = vec![Placed { part: 0, x: 3.0, y: 3.0, w: 100.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() }];
        let c = &super::plan(&[plate(false)], &near, &spec).contours[0];
        assert!(c.lead_path.iter().all(on), "{:?}", c.lead_path);
        assert!(crate::drawing::pierces_off_sheet(&super::plan(&[plate(false)], &near, &spec), spec.w, spec.h).is_empty());
        // Flush with no room at all, it can't be: the check names it.
        let off = crate::drawing::pierces_off_sheet(&super::plan(&[plate(false)], &flush, &spec), spec.w, spec.h);
        assert_eq!(off.len(), 1, "{off:?}");
    }

    #[test]
    fn a_lead_out_or_micro_joint_lead_off_the_sheet_stops_the_export() {
        // VP2: the shortest lead-out still leaves the sheet, or a joint's
        // lead does; the lead-in is on it.
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 0.0, gap: 5.0, material: 0, thickness: 5.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let sheet = vec![Placed { part: 0, x: 10.0, y: 10.0, w: 100.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() }];
        let parts = [plate(false)];
        let good = super::plan(&parts, &sheet, &spec);
        let stops = |p: &super::SheetPlan| -> Vec<String> { crate::engine::stop_issues(&parts, &sheet, &spec, p, &[]).into_iter().map(|i| i.text).collect() };
        assert!(stops(&good).is_empty(), "{:?}", stops(&good));
        let mut p = super::plan(&parts, &sheet, &spec);
        p.contours[0].lead_out_path = vec![[10.0, 10.0], [10.0, -2.0]];
        let why = stops(&p);
        assert!(why.len() == 1 && why[0].contains("lead-out of contour 1") && why[0].contains("10.00, -2.00"), "{why:?}");
        for leads in [(vec![[60.0, 10.0], [60.0, -1.0]], vec![]), (vec![], vec![[60.6, -1.0], [60.6, 10.0]])] {
            let mut p = super::plan(&parts, &sheet, &spec);
            p.contours[0].joint_leads = vec![leads];
            let why = stops(&p);
            assert!(why.len() == 1 && why[0].contains("micro-joint") && why[0].contains("-1.00"), "{why:?}");
        }
    }

    #[test]
    fn every_copy_takes_the_leads_of_the_first_copy_cut_turned_with_it() {
        // AL14: the lead goes by the zone (here bottom-left) on the copy cut
        // first, as it lies; a copy turned 180° has it at its own top right.
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 0.0, gap: 5.0, material: 0, thickness: 5.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let mut p = plate(true);
        (p.w, p.h) = (200.0, 100.0);
        p.tech = p.tech.map(|t| PartTech { position: 1, ..t });
        let sheet = vec![Placed { part: 0, x: 50.0, y: 50.0, w: 200.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() }, Placed { part: 0, x: 400.0, y: 50.0, w: 200.0, h: 100.0, turns: 2, mirror: false, spin: Default::default() }];
        let plan = super::plan(&[p], &sheet, &spec);
        let start = |n: usize| plan.contours.iter().find(|c| c.part_no == n && !c.inner).unwrap().points[0];
        let (a, b) = (start(1), start(2));
        assert!(a[0] < 150.0 && a[1] < 100.0, "the first copy's lead is at its bottom left: {a:?}");
        let want = sheet[1].map(sheet[0].unmap(a));
        assert!((b[0] - want[0]).abs() < 1e-6 && (b[1] - want[1]).abs() < 1e-6, "{b:?} is not {want:?}");
        assert!(b[0] > 500.0 && b[1] > 100.0, "the turned copy has it at its top right: {b:?}");
    }
}

#[cfg(test)]
mod hand_lead_tests {
    use super::*;
    use crate::nest::{LeadEdit, Shape};

    fn part(shape: Shape, w: f64, h: f64, tech: Option<PartTech>) -> Part {
        Part { name: "H".into(), shape, w, h, qty: 1, rotate: false, color: 0, tech, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }
    }

    fn spec() -> SheetSpec {
        SheetSpec { w: 1000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] }
    }

    fn with_edit(e: LeadEdit) -> PartTech {
        let mut t = auto_tech();
        t.lead_edits[0] = Some(e);
        t
    }

    fn polar_in(c: &Contour) -> (f64, f64) {
        let (_, circle) = crate::leads::classify(&c.points, c.inner);
        crate::leads::polar_of(crate::leads::in_frame(&c.points, c.inner, circle), true, c.lead_path[0])
    }

    #[test]
    fn smooth_joins_follow_the_cut_at_both_contacts_instead_of_retracing() {
        let mut tech = PartTech { lead_type: LeadType::Perpendicular, corner_start: true, ..Default::default() };
        let plate = |t| part(Shape::PlateHole, 200.0, 150.0, Some(t));
        let before = plan_part(&[plate(tech)], 0, &spec());
        let c = before.contours.iter().find(|c| !c.inner).unwrap();
        let dir = |a: P, b: P| norm([b[0] - a[0], b[1] - a[1]]);
        let dot = |a: P, b: P| a[0] * b[0] + a[1] * b[1];
        assert!(dot(dir(c.lead_in, c.points[0]), dir(c.points[0], c.lead_out.unwrap())) < -0.999);
        tech.smooth_leads.set(spec().machine, crate::nest::LeadScope::All, true);
        for (mirror, overlap) in [(false, 0.0), (true, 0.7)] {
            tech.overlap = overlap;
            let pl = Placed { part: 0, x: 50.0, y: 50.0, w: 200.0, h: 150.0, turns: 0, mirror, spin: Default::default() };
            let parts = [plate(tech)];
            let p = plan(&parts, &[pl], &spec());
            assert_eq!(p.contours.len(), 2);
            for c in &p.contours {
                let (_, circle) = crate::leads::classify(&c.points, c.inner);
                let (a, t, n) = crate::leads::in_frame(&c.points, c.inner, circle);
                let (b, u, m) = crate::leads::out_frame(&c.points, c.inner, circle, overlap);
                assert!(c.smooth_join);
                assert!(dist(*c.lead_path.last().unwrap(), a) < 1e-8);
                assert!(dist(c.lead_out_path[0], b) < 1e-8);
                assert!(dot(dir(c.lead_path[c.lead_path.len() - 2], a), t) > 0.999);
                assert!(dot(dir(b, c.lead_out_path[1]), u) > 0.999);
                assert!(dot(dir(a, c.lead_in), n) > 0.7 && dot(dir(b, c.lead_out.unwrap()), m) > 0.7);
                assert!((dist(a, c.lead_in) / dist(b, c.lead_out.unwrap()) - 2.5).abs() < 1e-6);
            }
            let iso = program(1, &parts, &[pl], &spec(), &p);
            assert!(iso.contains("( LEAD-OUT )"));
        }
        tech.lead_out = 0.0;
        assert!(plan_part(&[plate(tech)], 0, &spec()).contours.iter().all(|c| !c.smooth_join && c.lead_out.is_none()));
    }

    #[test]
    fn smooth_joins_measure_both_ends_from_the_same_tangent_on_a_slot() {
        let mut t = PartTech { lead_type: LeadType::Perpendicular, corner_start: true, ..Default::default() };
        t.smooth_leads.set(spec().machine, crate::nest::LeadScope::Holes, true);
        let slot = part(Shape::SlottedPlate, 120.0, 80.0, Some(t));
        let p = plan_part(&[slot], 0, &spec());
        let c = p.contours.iter().find(|c| c.inner).unwrap();
        assert!(c.smooth_join && crate::leads::starts_inside_curve(&c.points));
        for spot in c.lead_spots {
            assert!((spot.end.unwrap().1 - 45.0).abs() < 1e-6);
        }
        assert!(p.contours.iter().all(|c| c.smooth_join == c.inner));
    }

    #[test]
    fn a_part_on_its_own_keeps_its_leads_where_the_tables_put_them() {
        // Zone 1 puts a rectangle's corner lead at its bottom-left corner. On
        // its own (Part view, part-info) no sheet edge moves it away from there.
        let parts = vec![part(Shape::Rectangle, 200.0, 100.0, None)];
        let p = plan_part(&parts, 0, &spec());
        let c = &p.contours[0];
        assert!(dist(c.points[0], [0.0, 0.0]) < 1e-9, "{:?}", c.points[0]);
        assert!((crate::leads::path_len(&c.lead_path) - 7.0).abs() < 1e-6);
        // At the sheet's own corner the same lead would leave the sheet (VP3), so it moves.
        let pl = Placed { part: 0, x: 0.0, y: 0.0, w: 200.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() };
        assert!(dist(plan(&parts, &[pl], &spec()).contours[0].points[0], [0.0, 0.0]) > 1.0);
    }

    #[test]
    fn a_lead_moved_by_hand_keeps_its_start_and_lean_when_the_part_is_turned_or_mirrored() {
        // Plate with a hole: contour 0 the hole, 1 the outline. The outline's
        // lead-in swung round its bottom-left corner to −45° (LE1, LE2).
        let e = LeadEdit { contour: 1, at: [0.0, 0.0], rec: 3, lead_in: Some((10.0, -45.0)), lead_out: None, same: false, kind: None, off: false };
        let parts = vec![part(Shape::PlateHole, 200.0, 150.0, Some(with_edit(e)))];
        for (turns, mirror) in [(0, false), (1, false), (2, true), (3, true)] {
            let (w, h) = if turns % 2 == 1 { (150.0, 200.0) } else { (200.0, 150.0) };
            let pl = Placed { part: 0, x: 300.0, y: 300.0, w, h, turns, mirror, spin: Default::default() };
            let p = plan(&parts, &[pl], &spec());
            let c = p.contours.iter().find(|c| c.contour == 1).unwrap();
            assert!(c.lead_hand && c.lead_rec == 3);
            assert!(dist(c.points[0], pl.map([0.0, 0.0])) < 1e-6, "turns {turns} mirror {mirror}: {:?}", c.points[0]);
            let (l, a) = polar_in(c);
            assert!((l - 10.0).abs() < 1e-6 && (a + 45.0).abs() < 1e-6, "turns {turns} mirror {mirror}: {l} {a}");
            // The pierce is in the scrap, off the part.
            let (o, _) = crate::nest::placed_shape(&parts, &pl);
            assert!(!crate::nest::point_in_poly(&o, c.lead_in));
            // The hole is untouched: still the automatic lead.
            assert!(!p.contours.iter().find(|c| c.contour == 0).unwrap().lead_hand);
        }
    }

    #[test]
    fn a_lead_moved_by_hand_is_shortened_not_moved_when_it_would_hit_a_neighbour() {
        // A 20 mm lead-in square off the right side, toward a part 5 mm away (LE5).
        let e = LeadEdit { contour: 0, at: [100.0, 50.0], rec: 3, lead_in: Some((20.0, 90.0)), lead_out: None, same: false, kind: None, off: false };
        let parts = vec![part(Shape::Rectangle, 100.0, 100.0, Some(with_edit(e))), part(Shape::Rectangle, 100.0, 100.0, None)];
        let a = Placed { part: 0, x: 100.0, y: 100.0, w: 100.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() };
        let b = Placed { part: 1, x: 205.0, y: 100.0, w: 100.0, h: 100.0, turns: 0, mirror: false, spin: Default::default() };
        let p = plan(&parts, &[a, b], &spec());
        let c = p.contours.iter().find(|c| c.part_no == 1).unwrap();
        assert!(dist(c.points[0], [200.0, 150.0]) < 1e-6, "the start stays: {:?}", c.points[0]);
        let l = crate::leads::path_len(&c.lead_path);
        assert!(l < 5.0 && l > 0.0, "{l}");
        // On its own the part keeps the full 20 mm.
        assert!((crate::leads::path_len(&plan_part(&parts, 0, &spec()).contours[0].lead_path) - 20.0).abs() < 1e-6);
    }
}

/// Made-up numbers for tests, the same on every run.
#[cfg(test)]
pub(crate) mod testrand {
    pub struct Rng(pub u64);

    impl Rng {
        pub fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        /// A number from 0 up to (not including) 1.
        pub fn unit(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }

        pub fn range(&mut self, a: f64, b: f64) -> f64 {
            a + (b - a) * self.unit()
        }

        pub fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }

        /// A closed shape of `n` points round `c`, its radius wobbling.
        pub fn blob(&mut self, c: [f64; 2], rad: f64, n: usize) -> Vec<[f64; 2]> {
            let wobble = self.range(0.0, 0.3);
            (0..n)
                .map(|k| {
                    let a = k as f64 / n as f64 * std::f64::consts::TAU;
                    let q = rad * (1.0 + wobble * self.range(-1.0, 1.0));
                    [c[0] + q * a.cos(), c[1] + q * a.sin()]
                })
                .collect()
        }
    }
}

/// The quicker ways of working out a plan give what the plain ways gave.
#[cfg(test)]
mod same_answer_tests {
    use super::testrand::Rng;
    use super::*;
    use crate::leads::EdgeBoxes;
    use crate::nest::{Part, Placed, Shape, SheetSpec};

    fn spec(w: f64, h: f64) -> SheetSpec {
        SheetSpec { w, h, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] }
    }

    /// The sheet order with every part's depth counted again at every pick.
    fn auto_order_plain(placed: &[Placed], spec: &SheetSpec, mt: &crate::ct1::MachineTech) -> Vec<usize> {
        let mut left: Vec<usize> = (0..placed.len()).collect();
        let mut order = Vec::new();
        let mut at: P = [0.0, 0.0];
        let depth = |i: usize| {
            let p = &placed[i];
            placed.iter().enumerate().filter(|(j, o)| *j != i && o.contains([p.x, p.y]) && o.contains([p.x + p.w, p.y + p.h])).count()
        };
        let inside_other = |i: usize| depth(i) > 0;
        let zones = crate::ct1::zones(spec.w, spec.h, &mt.sheet_order);
        let mut zi = 0;
        while !left.is_empty() {
            while zi < zones.len() && !left.iter().any(|&i| crate::ct1::box_in_zone(placed[i].bbox4(), zones[zi])) {
                zi += 1;
            }
            let in_zone = |i: usize| zi >= zones.len() || crate::ct1::box_in_zone(placed[i].bbox4(), zones[zi]);
            let (k, _) = left
                .iter()
                .enumerate()
                .filter(|&(_, &i)| in_zone(i) || inside_other(i))
                .map(|(k, &i)| {
                    let p = &placed[i];
                    let first = -(depth(i) as f64) * 1e9;
                    (k, first + dist(at, [p.x, p.y]))
                })
                .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
                .unwrap();
            let i = left.remove(k);
            at = [placed[i].x + placed[i].w, placed[i].y];
            order.push(i);
        }
        order
    }

    #[test]
    fn the_sheet_order_is_the_same_with_each_depth_counted_once() {
        let mut r = Rng(0x5EED_0001);
        let mut nested = 0;
        for case in 0..400 {
            let n = if case % 80 == 79 { 250 } else { 1 + r.below(60) };
            let (w, h) = (r.range(500.0, 3000.0), r.range(300.0, 1500.0));
            let mut placed: Vec<Placed> = vec![];
            for _ in 0..n {
                // On a 10 mm grid, so equal distances and shared corners turn
                // up; one part in four sits inside a part placed before it.
                let snap = |v: f64| (v / 10.0).round() * 10.0;
                let pl = if !placed.is_empty() && r.below(4) == 0 {
                    let o = placed[r.below(placed.len())];
                    let (pw, ph) = (o.w * r.range(0.2, 0.9), o.h * r.range(0.2, 0.9));
                    Placed { x: o.x + (o.w - pw) * r.unit(), y: o.y + (o.h - ph) * r.unit(), w: pw, h: ph, ..o }
                } else {
                    Placed { part: 0, x: snap(r.range(0.0, w)), y: snap(r.range(0.0, h)), w: snap(r.range(10.0, 300.0)), h: snap(r.range(10.0, 300.0)), turns: 0, mirror: false, spin: Default::default() }
                };
                placed.push(pl);
            }
            let mut mt = crate::ct1::MachineTech::default();
            mt.sheet_order = crate::ct1::SheetOrder { zones_x: [0, 1, 4, 20][r.below(4)], zones_y: [0, 1, 2, 10][r.below(4)], start_left: r.below(2) == 0, start_bottom: r.below(2) == 0, horizontal: r.below(2) == 0, zigzag: r.below(2) == 0, as_placed: false };
            let s = spec(w, h);
            assert_eq!(auto_order(&[], &placed, &s, &mt), auto_order_plain(&placed, &s, &mt), "case {case}");
            nested += (0..n).filter(|&i| depth_in_others(&placed, i) > 0).count();
        }
        assert!(nested > 500, "{nested} parts inside others");
    }

    #[test]
    fn a_lead_is_tested_the_same_against_the_edges_near_it_as_against_every_edge() {
        let mut r = Rng(0x5EED_0002);
        let (mut yes, mut no) = (0, 0);
        for case in 0..150 {
            // A few parts side by side, each an outline with holes.
            let mut obst: Vec<([f64; 4], Vec<(Vec<P>, bool)>)> = vec![];
            for p in 0..1 + r.below(4) {
                let c = [150.0 + 230.0 * p as f64 + r.range(-20.0, 20.0), 150.0 + r.range(-20.0, 20.0)];
                let mut cs: Vec<(Vec<P>, bool)> = vec![];
                for _ in 0..r.below(30) {
                    let hc = [c[0] + r.range(-70.0, 70.0), c[1] + r.range(-70.0, 70.0)];
                    let (rad, n) = (r.range(2.0, 15.0), [3, 4, 8, 12, 24, 100][r.below(6)]);
                    let mut h = r.blob(hc, rad, n);
                    // Now and then a hole point that isn't a number.
                    if r.below(25) == 0 {
                        let k = r.below(n);
                        h[k][r.below(2)] = f64::NAN;
                    }
                    cs.push((h, true));
                }
                let n = [4, 7, 8, 9, 33, 64, 65, 300, 1500][r.below(9)];
                cs.push((r.blob(c, 120.0, n), false));
                obst.push((bbox_of(&cs[cs.len() - 1].0), cs));
            }
            let boxes: Vec<Vec<EdgeBoxes>> = obst.iter().map(|o| o.1.iter().map(|c| EdgeBoxes::new(&c.0)).collect()).collect();
            for _ in 0..80 {
                let i = r.below(obst.len());
                let ci = r.below(obst[i].1.len());
                let (con, inner) = (&obst[i].1[ci].0, obst[i].1[ci].1);
                let k = r.below(con.len());
                let (a, b) = (con[k], con[(k + 1) % con.len()]);
                let t = [0.0, 0.5, r.unit()][r.below(3)];
                let anchor = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                // A lead of a few moves from there, short or long, sometimes
                // given from its free end.
                let reach = [0.3, 2.0, 10.0, 60.0, 400.0][r.below(5)];
                let mut path = vec![anchor];
                for _ in 0..1 + r.below(5) {
                    let q = path[path.len() - 1];
                    path.push([q[0] + r.range(-reach, reach), q[1] + r.range(-reach, reach)]);
                }
                if r.below(3) == 0 {
                    path.reverse();
                }
                let (all, tol) = (r.below(2) == 0, [0.001, 0.01, 0.5][r.below(3)]);
                let quick = lead_hits(&path, anchor, i, ci, inner, &obst, &boxes, all, tol);
                assert_eq!(quick, lead_hits_plain(&path, anchor, i, ci, inner, &obst, all, tol), "case {case}: {path:?} on part {i} contour {ci}");
                if quick {
                    yes += 1;
                } else {
                    no += 1;
                }
            }
        }
        assert!(yes > 1000 && no > 1000, "{yes} leads hit, {no} were clear");
    }

    #[test]
    fn a_point_along_a_contour_is_the_same_found_by_halving() {
        let same = |a: P, b: P| (0..2).all(|k| a[k].to_bits() == b[k].to_bits() || (a[k].is_nan() && b[k].is_nan()));
        let mut r = Rng(0x5EED_0003);
        for case in 0..400 {
            let n = 1 + r.below(40);
            let mut pts: Vec<P> = (0..n).map(|_| [r.range(-50.0, 50.0), r.range(-50.0, 50.0)]).collect();
            // Some points twice in a row: edges with no length.
            for k in 1..n {
                if r.below(5) == 0 {
                    pts[k] = pts[k - 1];
                }
            }
            // Now and then a point that isn't a number.
            if case % 40 == 7 {
                pts[r.below(n)][0] = f64::NAN;
            }
            let along = Along::new(&pts);
            let per = crate::nest::perimeter(&pts);
            let mut ds = vec![0.0, -1.0, per, per * 2.0, per / 2.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
            let mut acc = 0.0;
            for k in 0..n {
                acc += dist(pts[k], pts[(k + 1) % n]);
                ds.extend([acc, acc - 1e-9, acc + 1e-9]);
            }
            for _ in 0..50 {
                ds.push(r.range(-0.1, 1.1) * per);
            }
            for d in ds {
                assert!(same(along.at(d), point_at(&pts, d)), "case {case}: at {d} of {pts:?}");
            }
        }
    }

    #[test]
    fn a_corner_measures_the_same_with_the_direction_worked_out_once() {
        let mut r = Rng(0x5EED_0004);
        for case in 0..200 {
            let (c, rad, n) = ([r.range(-100.0, 100.0), r.range(-100.0, 100.0)], r.range(1.0, 80.0), 3 + r.below(60));
            let mut pts = r.blob(c, rad, n);
            if case % 2 == 1 {
                pts.reverse();
            }
            let ccw = runs_ccw(&pts);
            for i in 0..pts.len() {
                let (a, b) = (corner_at(&pts, i), corner_at_dir(&pts, i, ccw));
                assert_eq!((a.0.to_bits(), a.1), (b.0.to_bits(), b.1), "case {case} corner {i}");
            }
        }
    }

    #[test]
    fn a_planned_contour_carries_the_time_and_pierces_of_its_beam_runs() {
        let tech = crate::nest::PartTech { micro_joints: 3, joint_width: 1.0, ..crate::nest::PartTech::default() };
        let parts: Vec<Part> = Shape::ALL.iter().enumerate().map(|(k, &shape)| Part { name: format!("DEMO-{k}"), shape, w: 120.0, h: 80.0, qty: 1, rotate: false, color: 0, tech: (k % 2 == 0).then_some(tech), custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }).collect();
        let placed: Vec<Placed> = (0..parts.len()).map(|k| Placed { part: k, x: 10.0 + 130.0 * k as f64, y: 10.0, w: 120.0, h: 80.0, turns: 0, mirror: false, spin: Default::default() }).collect();
        let plan = plan(&parts, &placed, &spec(1500.0, 500.0));
        assert!(plan.contours.len() > parts.len());
        for c in &plan.contours {
            assert_eq!(plan.timing.contour(c), (c.time, c.pierces), "part {}", c.part_no);
        }
        // The head goes on from where each contour's beam stopped.
        let rapid: f64 = plan.contours.iter().scan([0.0, 0.0], |at, c| Some(dist(std::mem::replace(at, beam_end(c)), c.lead_in))).sum();
        assert!((rapid - plan.rapid_len).abs() < 1e-6 * rapid.max(1.0), "{rapid} against {}", plan.rapid_len);
    }
}

#[cfg(test)]
mod shred_tests {
    use super::*;
    use crate::nest::{Shape, Shred};

    fn plate(tech: Option<PartTech>) -> Part {
        Part { name: "DEMO-SHRED".into(), shape: Shape::PlateHole, w: 300.0, h: 300.0, qty: 1, rotate: false, color: 0, tech, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }
    }

    fn spec() -> SheetSpec {
        SheetSpec { w: 1000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] }
    }

    fn shredding() -> Option<PartTech> {
        Some(PartTech { shred: Shred { auto: true, ..Shred::default() }, ..auto_tech() })
    }

    fn at(part: usize, x: f64, y: f64, w: f64, h: f64) -> Placed {
        Placed { part, x, y, w, h, turns: 0, mirror: false, spin: Default::default() }
    }

    #[test]
    fn shred_lines_are_cut_just_before_their_cutout() {
        // HD1, HD9: the 120 mm hole's scrap is cut up first, at the hole's
        // quality, every line inside the hole; then the hole, then the outline.
        let parts = vec![plate(shredding())];
        let placed = [at(0, 100.0, 100.0, 300.0, 300.0)];
        let p = plan(&parts, &placed, &spec());
        let plain = plan(&[plate(None)], &placed, &spec());
        let shred: Vec<usize> = (0..p.paths.len()).filter(|&j| p.paths[j].shred).collect();
        assert_eq!(shred.len(), 8, "a grid of 25.4 mm pieces over 120 mm: four lines each way");
        let hole = p.contours.iter().position(|c| c.inner).unwrap();
        for &j in &shred {
            let m = &p.paths[j];
            assert_eq!(p.path_before[j], hole, "cut before the hole");
            assert_eq!(m.cut.map(|c| c.0), Some(p.contours[hole].quality), "at the hole's quality");
            assert!(m.pts.iter().all(|&q| crate::nest::point_in_poly(&p.contours[hole].points, q)), "inside the hole: {:?}", m.pts);
        }
        assert_eq!(p.part_order(1), shred.iter().map(|&j| Made::Path(j)).chain([Made::Contour(0), Made::Contour(1)]).collect::<Vec<_>>());
        // Each line is a pierce and its length is cut.
        assert_eq!(p.pierces, plain.pierces + 8);
        assert!(p.cut_len > plain.cut_len + 8.0 * 80.0, "{} vs {}", p.cut_len, plain.cut_len);
        assert!(p.seconds > plain.seconds);
        // HD12: the G-code post names them.
        let g = program(1, &parts, &placed, &spec(), &p);
        assert_eq!(g.matches("PIERCE SHRED LINE").count(), 8);
    }

    #[test]
    fn a_cutout_holding_a_part_is_left_whole() {
        // HD11: a part sitting in the hole would be cut by the shred lines.
        let small = Part { name: "DEMO-SMALL".into(), shape: Shape::Rectangle, w: 40.0, h: 40.0, ..plate(None) };
        let parts = vec![plate(shredding()), small];
        let placed = [at(0, 100.0, 100.0, 300.0, 300.0), at(1, 230.0, 230.0, 40.0, 40.0)];
        let p = plan(&parts, &placed, &spec());
        assert!(!p.paths.iter().any(|m| m.shred));
        assert_eq!(p.shred_held, vec![(1, 0, vec![2])]);
        assert!(crate::drawing::verify_machining(&p).iter().any(|m| m.contains("holds part(s) 2")), "{:?}", crate::drawing::verify_machining(&p));
        assert!(crate::engine::overlapping(&parts, &placed, &spec()).is_empty(), "cut whole, the hole holds it clear");
        // Reaching only partly in (moved with collision off), it is held too.
        let p = plan(&parts, &[at(0, 100.0, 100.0, 300.0, 300.0), at(1, 170.0, 230.0, 40.0, 40.0)], &spec());
        assert!(!p.paths.iter().any(|m| m.shred) && p.shred_held.len() == 1);
        // Lying over the whole hole, it is held too.
        let cover = Part { w: 140.0, h: 140.0, ..parts[1].clone() };
        let p = plan(&[parts[0].clone(), cover], &[at(0, 100.0, 100.0, 300.0, 300.0), at(1, 180.0, 180.0, 140.0, 140.0)], &spec());
        assert!(!p.paths.iter().any(|m| m.shred) && p.shred_held.len() == 1);
        // Beside it instead, the hole is shredded.
        let placed = [at(0, 100.0, 100.0, 300.0, 300.0), at(1, 500.0, 100.0, 40.0, 40.0)];
        let p = plan(&parts, &placed, &spec());
        assert!(p.paths.iter().any(|m| m.shred) && p.shred_held.is_empty());
        // And with the plate nested in a frame's window.
        let frame = Part { name: "DEMO-FRAME".into(), w: 1200.0, h: 1200.0, ..plate(None) };
        let p = plan(&[parts[0].clone(), frame], &[at(0, 450.0, 450.0, 300.0, 300.0), at(1, 0.0, 0.0, 1200.0, 1200.0)], &spec());
        assert!(p.paths.iter().any(|m| m.shred) && p.shred_held.is_empty());
    }

    #[test]
    fn a_turned_part_takes_its_lines_with_it() {
        // HD4: the pattern is the part's own, turned with it.
        let parts = vec![plate(shredding())];
        let p = plan(&parts, &[at(0, 100.0, 100.0, 300.0, 300.0)], &spec());
        let t = plan(&parts, &[Placed { turns: 1, ..at(0, 100.0, 100.0, 300.0, 300.0) }], &spec());
        assert_eq!(p.paths.iter().filter(|m| m.shred).count(), t.paths.iter().filter(|m| m.shred).count());
        let hole = t.contours.iter().find(|c| c.inner).unwrap();
        assert!(t.paths.iter().filter(|m| m.shred).all(|m| m.pts.iter().all(|&q| crate::nest::point_in_poly(&hole.points, q))));
    }
}
