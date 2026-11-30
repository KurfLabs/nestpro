//! Measuring a part's drawing (DR9–DR15): the lines, arcs and circles its
//! contours are made of, the points a measuring click snaps to, and the
//! readouts (distance and angle, angle between three points, radius). Plain
//! functions shared by the part screen's Measure tools and the
//! `part-measure` operation.
//!
//! A part keeps its contours as points: the drawing reader turns every arc
//! into short straight pieces (DX2). To measure the drawing as it was drawn,
//! the runs of points that lie on one circle are taken back as arcs (DR9).

use crate::dxf::Contour;
use crate::nest::P;

/// DR9: the most a flattened arc turns at one point. The drawing reader
/// splits a full circle into at least 16 pieces (DX2), so 22.5°, with room
/// for rounding. A turn sharper than this is a corner.
pub const ARC_STEP_MAX_DEG: f64 = 23.0;
/// DR9: the pieces of one flattened arc are the same length, within this share.
pub const ARC_CHORD_SHARE: f64 = 0.01;
/// DR9: how far a point may sit off the circle and still be on the arc (mm),
/// plus this share of the radius.
pub const ARC_ON_CIRCLE_MM: f64 = 0.002;
pub const ARC_ON_CIRCLE_SHARE: f64 = 1e-5;
/// DR9: straight pieces that turn less than this where they meet are one line.
pub const STRAIGHT_DEG: f64 = 0.05;
/// Radii above this are taken as straight (mm).
const R_MAX: f64 = 100_000.0;

/// What a measured piece of a contour is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Line { a: P, b: P },
    /// From `a` to `b` around `center`, counter-clockwise when `ccw`.
    Arc { a: P, b: P, center: P, r: f64, ccw: bool },
    Circle { center: P, r: f64 },
}

/// A line, arc or circle of a part's drawing (DR9), with the points it was
/// read from (for drawing it and for Near).
#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    /// The contour it belongs to, from 0, in the part's contour order (CS1).
    pub contour: usize,
    pub shape: Shape,
    pub pts: Vec<P>,
}

fn dist(a: P, b: P) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn ang(c: P, p: P) -> f64 {
    (p[1] - c[1]).atan2(p[0] - c[0])
}

/// Signed turn at `b` going a → b → c (degrees, left positive).
fn turn(a: P, b: P, c: P) -> f64 {
    let u = [b[0] - a[0], b[1] - a[1]];
    let w = [c[0] - b[0], c[1] - b[1]];
    (u[0] * w[1] - u[1] * w[0]).atan2(u[0] * w[0] + u[1] * w[1]).to_degrees()
}

impl Feature {
    pub fn kind(&self) -> &'static str {
        match self.shape {
            Shape::Line { .. } => "line",
            Shape::Arc { .. } => "arc",
            Shape::Circle { .. } => "circle",
        }
    }

    /// Its two ends (a circle has none).
    pub fn ends(&self) -> Option<(P, P)> {
        match self.shape {
            Shape::Line { a, b } | Shape::Arc { a, b, .. } => Some((a, b)),
            Shape::Circle { .. } => None,
        }
    }

    /// Centre and radius of an arc or circle.
    pub fn circle(&self) -> Option<(P, f64)> {
        match self.shape {
            Shape::Arc { center, r, .. } | Shape::Circle { center, r } => Some((center, r)),
            Shape::Line { .. } => None,
        }
    }

    /// Start angle and signed sweep (radians) of an arc or circle.
    fn span(&self) -> Option<(f64, f64)> {
        let tau = std::f64::consts::TAU;
        match self.shape {
            Shape::Arc { a, b, center, ccw, .. } => {
                let (a0, a1) = (ang(center, a), ang(center, b));
                let s = if ccw { (a1 - a0).rem_euclid(tau) } else { -(a0 - a1).rem_euclid(tau) };
                Some((a0, s))
            }
            Shape::Circle { .. } => Some((0.0, tau)),
            Shape::Line { .. } => None,
        }
    }

    /// How far round an arc goes (degrees); 360 for a circle.
    pub fn sweep_deg(&self) -> Option<f64> {
        self.span().map(|(_, s)| s.abs().to_degrees())
    }

    pub fn length(&self) -> f64 {
        match self.shape {
            Shape::Line { a, b } => dist(a, b),
            _ => self.circle().zip(self.span()).map_or(0.0, |((_, r), (_, s))| r * s.abs()),
        }
    }

    /// The point halfway along it: a line's middle, an arc's middle on the
    /// arc (DR10). A circle has none.
    pub fn mid(&self) -> Option<P> {
        match self.shape {
            Shape::Line { a, b } => Some([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]),
            Shape::Arc { center, r, .. } => {
                let (a0, s) = self.span()?;
                let m = a0 + s / 2.0;
                Some([center[0] + r * m.cos(), center[1] + r * m.sin()])
            }
            Shape::Circle { .. } => None,
        }
    }

    /// Its points at 0°, 90°, 180° and 270° round the centre that the arc
    /// passes through (DR10).
    pub fn quadrants(&self) -> Vec<P> {
        let (Some((c, r)), Some((a0, s))) = (self.circle(), self.span()) else { return vec![] };
        let tau = std::f64::consts::TAU;
        (0..4)
            .filter_map(|k| {
                let q = k as f64 * std::f64::consts::FRAC_PI_2;
                // How far along the sweep the quadrant sits.
                let t = if s >= 0.0 { (q - a0).rem_euclid(tau) } else { (a0 - q).rem_euclid(tau) };
                let t = if t > tau - 1e-9 { 0.0 } else { t };
                (t <= s.abs() + 1e-9).then(|| [c[0] + r * q.cos(), c[1] + r * q.sin()])
            })
            .collect()
    }

    /// The point on it nearest `w`, and how far that is: on the true arc or
    /// circle, not on the drawing's chords (DR10).
    pub fn nearest(&self, w: P) -> (P, f64) {
        if let (Some((c, r)), Some((a0, s))) = (self.circle(), self.span()) {
            let t = ang(c, w);
            let along = if s >= 0.0 { (t - a0).rem_euclid(std::f64::consts::TAU) } else { (a0 - t).rem_euclid(std::f64::consts::TAU) };
            let q = if along <= s.abs() + 1e-12 {
                [c[0] + r * t.cos(), c[1] + r * t.sin()]
            } else {
                let (a, b) = self.ends().unwrap_or((self.pts[0], self.pts[0]));
                if dist(a, w) <= dist(b, w) { a } else { b }
            };
            return (q, dist(q, w));
        }
        let mut b = (self.pts[0], f64::MAX);
        for s in self.pts.windows(2) {
            let (a, c) = (s[0], s[1]);
            let v = [c[0] - a[0], c[1] - a[1]];
            let l2 = (v[0] * v[0] + v[1] * v[1]).max(1e-18);
            let t = (((w[0] - a[0]) * v[0] + (w[1] - a[1]) * v[1]) / l2).clamp(0.0, 1.0);
            let q = [a[0] + v[0] * t, a[1] + v[1] * t];
            if dist(q, w) < b.1 {
                b = (q, dist(q, w));
            }
        }
        b
    }
}

/// Do the points lie on one circle as a flattened arc does (DR9)? Each
/// piece the same length, each turn the same way and no sharper than
/// `ARC_STEP_MAX_DEG`, every point on the circle. Three points at least.
fn arc_fit(s: &[P]) -> Option<(P, f64, bool)> {
    if s.len() < 3 {
        return None;
    }
    let (c, r) = crate::partview::circle_through(s[0], s[s.len() / 2], s[s.len() - 1])?;
    if r > R_MAX {
        return None;
    }
    let l0 = dist(s[0], s[1]);
    let tol = ARC_ON_CIRCLE_MM + r * ARC_ON_CIRCLE_SHARE;
    let ccw = turn(s[0], s[1], s[2]) > 0.0;
    for k in 0..s.len() {
        if (dist(s[k], c) - r).abs() > tol {
            return None;
        }
        if k + 1 < s.len() && (dist(s[k], s[k + 1]) - l0).abs() > l0 * ARC_CHORD_SHARE + 1e-9 {
            return None;
        }
        if k + 2 < s.len() {
            let t = turn(s[k], s[k + 1], s[k + 2]);
            if t.abs() <= STRAIGHT_DEG || t.abs() > ARC_STEP_MAX_DEG || (t > 0.0) != ccw {
                return None;
            }
        }
    }
    Some((c, r, ccw))
}

/// The contour's points without repeats (and without the closing repeat).
fn clean(c: &Contour) -> Vec<P> {
    let mut p: Vec<P> = vec![];
    for &q in &c.pts {
        if p.last().is_none_or(|&l| dist(l, q) > 1e-9) {
            p.push(q);
        }
    }
    if c.closed && p.len() > 2 && dist(p[0], p[p.len() - 1]) <= 1e-9 {
        p.pop();
    }
    p
}

/// A vertex where a closed ring surely starts a new piece: a corner, or
/// where pieces of different lengths meet (a line into an arc).
fn is_break(p: &[P], i: usize) -> bool {
    let n = p.len();
    let (a, v, b) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
    let (la, lb) = (dist(a, v), dist(v, b));
    turn(a, v, b).abs() > ARC_STEP_MAX_DEG || (la - lb).abs() > la.max(lb) * ARC_CHORD_SHARE * 2.0
}

/// Every line, arc and circle of the contours, in contour order (DR9).
pub fn features(contours: &[Contour]) -> Vec<Feature> {
    let mut out = vec![];
    for (ci, c) in contours.iter().enumerate() {
        let p = clean(c);
        let n = p.len();
        if n < 2 {
            continue;
        }
        if c.closed && n >= 3 {
            // A whole ring on one circle is a circle.
            let mut ring = p.clone();
            ring.extend([p[0], p[1]]);
            if let Some((center, r, _)) = arc_fit(&ring) {
                let mut pts = p.clone();
                pts.push(p[0]);
                out.push(Feature { contour: ci, shape: Shape::Circle { center, r }, pts });
                continue;
            }
        }
        // A closed ring starts at a vertex that surely ends a piece, so no arc
        // or line is split where the contour happens to start.
        let s: Vec<P> = if c.closed {
            let k = (0..n).find(|&i| is_break(&p, i)).unwrap_or(0);
            p[k..].iter().chain(&p[..k]).copied().chain(std::iter::once(p[k])).collect()
        } else {
            p
        };
        let mut pieces: Vec<Feature> = vec![];
        let mut i = 0;
        while i + 1 < s.len() {
            let mut best = None;
            let mut j = i + 2;
            while j < s.len() {
                match arc_fit(&s[i..=j]) {
                    Some(f) => best = Some((j, f)),
                    None => break,
                }
                j += 1;
            }
            if let Some((j, (center, r, ccw))) = best {
                pieces.push(Feature { contour: ci, shape: Shape::Arc { a: s[i], b: s[j], center, r, ccw }, pts: s[i..=j].to_vec() });
                i = j;
            } else {
                // Straight pieces in line are one line.
                if let Some(Feature { shape: Shape::Line { a, b }, pts, .. }) = pieces.last_mut() {
                    if turn(*a, *b, s[i + 1]).abs() <= STRAIGHT_DEG {
                        *b = s[i + 1];
                        pts.push(s[i + 1]);
                        i += 1;
                        continue;
                    }
                }
                pieces.push(Feature { contour: ci, shape: Shape::Line { a: s[i], b: s[i + 1] }, pts: vec![s[i], s[i + 1]] });
                i += 1;
            }
        }
        // The last line runs on into the first when they are in line.
        if c.closed && pieces.len() > 2 {
            if let (Shape::Line { a: la, b: lb }, Shape::Line { a: fa, b: fb }) = (pieces[pieces.len() - 1].shape, pieces[0].shape) {
                if lb == fa && turn(la, lb, fb).abs() <= STRAIGHT_DEG {
                    let last = pieces.pop().unwrap_or_else(|| unreachable!());
                    let mut pts = last.pts;
                    pts.extend_from_slice(&pieces[0].pts[1..]);
                    pieces[0] = Feature { contour: ci, shape: Shape::Line { a: la, b: fb }, pts };
                }
            }
        }
        out.extend(pieces);
    }
    out
}

/// What a measuring click takes (the original's "Access to points").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Snap {
    /// The point clicked.
    Picked,
    /// A line's or arc's end.
    End,
    /// Halfway along a line or arc (on the arc).
    Mid,
    /// An arc's or circle's centre.
    Center,
    /// Where an arc or circle crosses 0°, 90°, 180° or 270° round its centre.
    Quadrant,
    /// The nearest point on any line, arc or circle.
    Near,
    /// The nearest end, middle, centre or quadrant.
    Mixed,
}

impl Snap {
    pub const ALL: [Snap; 7] = [Snap::Picked, Snap::End, Snap::Mid, Snap::Center, Snap::Quadrant, Snap::Near, Snap::Mixed];
    pub fn label(self) -> &'static str {
        match self {
            Snap::Picked => "Picked point",
            Snap::End => "End point",
            Snap::Mid => "Mid-point",
            Snap::Center => "Center point",
            Snap::Quadrant => "Quadrant point",
            Snap::Near => "Near point",
            Snap::Mixed => "Mixed point",
        }
    }
    /// Short name shown beside the snap marker.
    pub fn tag(self) -> &'static str {
        match self {
            Snap::Picked => "",
            Snap::End => "End",
            Snap::Mid => "Mid",
            Snap::Center => "Center",
            Snap::Quadrant => "Quadrant",
            Snap::Near => "Near",
            Snap::Mixed => "",
        }
    }
    /// The name agents use.
    pub fn key(self) -> &'static str {
        match self {
            Snap::Picked => "picked",
            Snap::End => "end",
            Snap::Mid => "mid",
            Snap::Center => "center",
            Snap::Quadrant => "quadrant",
            Snap::Near => "near",
            Snap::Mixed => "mixed",
        }
    }
    pub fn from_key(s: &str) -> Option<Snap> {
        let s = s.trim().to_lowercase();
        let s = if s == "centre" { "center".to_string() } else { s };
        Snap::ALL.into_iter().find(|m| m.key() == s)
    }
}

/// DR10: where a click at `w` lands in snap `mode`, and what it took: the
/// nearest point of that kind within `tol`, else the point clicked
/// (`Snap::Picked`). Center also takes the centre of an arc or circle the
/// click is on. Mixed takes the nearest end, middle, centre or quadrant, an
/// end first when two are as near.
pub fn snap(feats: &[Feature], w: P, tol: f64, mode: Snap) -> (P, Snap) {
    let pick = |cands: &mut dyn Iterator<Item = (P, Snap)>| -> Option<(P, Snap)> {
        cands.filter(|c| dist(c.0, w) <= tol).fold(None, |b: Option<(P, Snap)>, c| match b {
            Some(b) if dist(b.0, w) <= dist(c.0, w) + 1e-12 => Some(b),
            _ => Some(c),
        })
    };
    let ends = || feats.iter().filter_map(Feature::ends).flat_map(|(a, b)| [(a, Snap::End), (b, Snap::End)]);
    let mids = || feats.iter().filter_map(Feature::mid).map(|m| (m, Snap::Mid));
    let centres = || feats.iter().filter_map(Feature::circle).map(|(c, _)| (c, Snap::Center));
    let quads = || feats.iter().flat_map(Feature::quadrants).map(|q| (q, Snap::Quadrant));
    let hit = match mode {
        Snap::Picked => None,
        Snap::End => pick(&mut ends()),
        Snap::Mid => pick(&mut mids()),
        Snap::Quadrant => pick(&mut quads()),
        Snap::Center => pick(&mut centres()).or_else(|| {
            feats
                .iter()
                .filter(|f| f.circle().is_some())
                .map(|f| (f, f.nearest(w).1))
                .filter(|x| x.1 <= tol)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .and_then(|(f, _)| f.circle().map(|(c, _)| (c, Snap::Center)))
        }),
        Snap::Near => feats.iter().map(|f| f.nearest(w)).filter(|x| x.1 <= tol).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| (x.0, Snap::Near)),
        Snap::Mixed => pick(&mut ends().chain(mids()).chain(centres()).chain(quads())),
    };
    hit.unwrap_or((w, Snap::Picked))
}

/// DR11: the line, arc or circle under `w` (within `tol`), the nearest.
pub fn feature_at(feats: &[Feature], w: P, tol: f64) -> Option<usize> {
    feats.iter().enumerate().map(|(i, f)| (i, f.nearest(w).1)).filter(|x| x.1 <= tol).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
}

/// Distance, dX, dY and angle (degrees, 0..360) from a to b (DR7).
pub fn distance(a: P, b: P) -> (f64, f64, f64, f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    (dx.hypot(dy), dx, dy, crate::nest::norm_angle(dy.atan2(dx).to_degrees()))
}

/// Angle at `v` between the lines to `a` and to `c` (degrees, 0..180) —
/// "Angle between three points" (DR8).
pub fn angle3(a: P, v: P, c: P) -> f64 {
    let (u, w) = ([a[0] - v[0], a[1] - v[1]], [c[0] - v[0], c[1] - v[1]]);
    let (lu, lw) = (u[0].hypot(u[1]), w[0].hypot(w[1]));
    if lu < 1e-12 || lw < 1e-12 {
        return 0.0;
    }
    ((u[0] * w[0] + u[1] * w[1]) / (lu * lw)).clamp(-1.0, 1.0).acos().to_degrees()
}

/// A line's direction (degrees, 0..360).
pub fn line_angle(f: &Feature) -> Option<f64> {
    match f.shape {
        Shape::Line { a, b } => Some(distance(a, b).3),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dxf::{arc_points, ContourState};

    fn closed(pts: Vec<P>) -> Contour {
        Contour::new(pts, true, ContourState::Cut)
    }

    /// A 100 × 60 plate with 10 mm rounded corners, flattened as the drawing
    /// reader does.
    fn rounded_rect() -> Contour {
        use std::f64::consts::FRAC_PI_2 as Q;
        let mut p = vec![];
        for (c, a0) in [([90.0, 10.0], -Q), ([90.0, 50.0], 0.0), ([10.0, 50.0], Q), ([10.0, 10.0], 2.0 * Q)] {
            p.extend(arc_points(c, 10.0, a0, Q));
        }
        closed(p)
    }

    #[test]
    fn a_rounded_plate_reads_as_four_lines_and_four_arcs() {
        let f = features(&[rounded_rect()]);
        let kinds: Vec<&str> = f.iter().map(Feature::kind).collect();
        assert_eq!(kinds.iter().filter(|k| **k == "arc").count(), 4, "{kinds:?}");
        assert_eq!(kinds.iter().filter(|k| **k == "line").count(), 4, "{kinds:?}");
        for a in f.iter().filter(|f| f.kind() == "arc") {
            let (_, r) = a.circle().unwrap();
            assert!((r - 10.0).abs() < 1e-6, "{r}");
            assert!((a.sweep_deg().unwrap() - 90.0).abs() < 1e-6);
        }
        // The bottom edge: from where the corner arcs end, 80 long.
        let bottom = f.iter().find(|f| matches!(f.shape, Shape::Line { a, b } if a[1].abs() < 1e-9 && b[1].abs() < 1e-9)).unwrap();
        assert!((bottom.length() - 80.0).abs() < 1e-9);
    }

    #[test]
    fn a_hole_is_a_circle_and_its_centre_snaps() {
        let hole = closed(crate::nest::circle(30.0, 20.0, 6.35, 16));
        let f = features(&[hole]);
        assert_eq!(f.len(), 1);
        let (c, r) = f[0].circle().unwrap();
        assert!((r - 6.35).abs() < 1e-6 && dist(c, [30.0, 20.0]) < 1e-6);
        // Center snaps from the rim, too; Quadrant to the top of the hole.
        assert_eq!(snap(&f, [36.3, 20.1], 0.5, Snap::Center).1, Snap::Center);
        let (q, k) = snap(&f, [30.1, 26.2], 0.5, Snap::Quadrant);
        assert_eq!(k, Snap::Quadrant);
        assert!(dist(q, [30.0, 26.35]) < 1e-6);
        // Near between two flattening points lands on the hole, not its chord.
        let t = 11.25f64.to_radians();
        let (q, k) = snap(&f, [30.0 + 6.0 * t.cos(), 20.0 + 6.0 * t.sin()], 0.5, Snap::Near);
        assert_eq!(k, Snap::Near);
        assert!((dist(q, [30.0, 20.0]) - 6.35).abs() < 1e-9);
    }

    #[test]
    fn ends_and_middles_are_the_drawings() {
        let f = features(&[rounded_rect()]);
        // The end where the bottom line meets the corner arc, not a flattening point.
        let (p, k) = snap(&f, [90.3, 0.2], 1.0, Snap::End);
        assert_eq!(k, Snap::End);
        assert!(dist(p, [90.0, 0.0]) < 1e-9, "{p:?}");
        // An arc's middle is on the arc.
        let (m, k) = snap(&f, [97.0, 3.0], 1.0, Snap::Mid);
        assert_eq!(k, Snap::Mid);
        let s = std::f64::consts::FRAC_1_SQRT_2 * 10.0;
        assert!(dist(m, [90.0 + s, 10.0 - s]) < 1e-6, "{m:?}");
        // Nothing near: the point as clicked.
        assert_eq!(snap(&f, [50.0, 30.0], 1.0, Snap::End), ([50.0, 30.0], Snap::Picked));
        // Mixed takes the nearest key point.
        assert_eq!(snap(&f, [50.2, 0.1], 1.0, Snap::Mixed).1, Snap::Mid);
    }

    #[test]
    fn corners_and_polygons_stay_straight() {
        // An octagon turns 45° at each corner: eight lines, not a circle.
        let oct: Vec<P> = (0..8).map(|k| {
            let a = k as f64 * std::f64::consts::FRAC_PI_4;
            [50.0 * a.cos(), 50.0 * a.sin()]
        }).collect();
        let f = features(&[closed(oct)]);
        assert_eq!(f.len(), 8);
        assert!(f.iter().all(|f| f.kind() == "line"));
        // A square started half way along an edge: four lines, the split edge joined.
        let sq = closed(vec![[50.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0], [0.0, 0.0]]);
        let f = features(&[sq]);
        assert_eq!(f.len(), 4, "{f:?}");
        assert!(f.iter().all(|f| (f.length() - 100.0).abs() < 1e-9));
    }

    #[test]
    fn readouts() {
        assert_eq!(distance([0.0, 0.0], [3.0, 4.0]), (5.0, 3.0, 4.0, 53.13010235415598));
        assert!((angle3([10.0, 0.0], [0.0, 0.0], [0.0, 5.0]) - 90.0).abs() < 1e-9);
        assert!((angle3([1.0, 0.0], [0.0, 0.0], [-1.0, 0.0]) - 180.0).abs() < 1e-9);
    }
}
