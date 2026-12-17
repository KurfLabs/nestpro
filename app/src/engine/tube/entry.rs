//! TU139–143. Geometry of a regular opening in the plane in which
//! it was drawn. Angles for the start of a cut are measured from the
//! feature centre, separately from the angle of the face or slot.
use super::{Feature, Kind};
pub mod arc;
pub(in crate::engine) mod midpoint;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const EPS: f64 = 1e-8;
type P = [f64; 2];
#[derive(Clone, Copy)]
pub(in crate::engine) enum Edge {
    Line(P, P),
    Arc { centre: P, r: f64, from: f64, sweep: f64 },
}

fn circle(c: P, r: f64, a: f64) -> P {
    let (s, k) = a.sin_cos();
    [c[0] + r * k, c[1] + r * s]
}

impl Edge {
    pub(in crate::engine) fn length(self) -> f64 {
        match self {
            Self::Line(a, b) => (b[0] - a[0]).hypot(b[1] - a[1]),
            Self::Arc { r, sweep, .. } => r * sweep,
        }
    }
    pub(in crate::engine) fn sample(self, t: f64) -> P {
        match self {
            Self::Line(a, b) => std::array::from_fn(|i| a[i] + t * (b[i] - a[i])),
            Self::Arc { centre, r, from, sweep } => circle(centre, r, from + t * sweep),
        }
    }
}
fn rounded(half_w: f64, half_h: f64, r: f64) -> Vec<Edge> {
    let (cx, cy) = (half_w - r, half_h - r);
    let start = [half_w, 0.];
    let mut last = start;
    let mut out = Vec::with_capacity(9);
    for (i, c) in [[cx, cy], [-cx, cy], [-cx, -cy], [cx, -cy]].into_iter().enumerate() {
        let from = i as f64 * FRAC_PI_2;
        out.push(Edge::Line(last, circle(c, r, from)));
        out.push(Edge::Arc { centre: c, r, from, sweep: FRAC_PI_2 });
        last = circle(c, r, from + FRAC_PI_2);
    }
    out.push(Edge::Line(last, start));
    out
}

fn slot(length: f64, width: f64, angle: f64) -> Vec<Edge> {
    // The far end is the positive axial centre. Keep this convention
    // when the long axis is specified in the opposite direction.
    let alpha = ((angle + 90.).rem_euclid(180.) - 90.).to_radians();
    let (s, c) = alpha.sin_cos();
    let (r, h) = (width / 2., (length - width) / 2.);
    if c.abs() < 1e-10 {
        // TL233. Each cap runs all the way between tangencies.
        return vec![
            Edge::Line([r, 0.], [r, h]),
            Edge::Arc { centre: [0., h], r, from: 0., sweep: PI },
            Edge::Line([-r, h], [-r, -h]),
            Edge::Arc { centre: [0., -h], r, from: PI, sweep: PI },
            Edge::Line([r, -h], [r, 0.]),
        ];
    }
    let a = [h * c, h * s];
    let b = a.map(|v| -v);
    let left = alpha + FRAC_PI_2;
    let right = left + PI;
    vec![
        Edge::Arc { centre: a, r, from: 0., sweep: left },
        Edge::Line(circle(a, r, left), circle(b, r, left)),
        Edge::Arc { centre: b, r, from: left, sweep: PI },
        Edge::Line(circle(b, r, right), circle(a, r, right)),
        Edge::Arc { centre: a, r, from: right, sweep: PI - left },
    ]
}

fn base(kind: &Kind) -> Result<Vec<Edge>, String> {
    let mut edges = match *kind {
        Kind::Hole { diameter } => slot(diameter, diameter, 0.),
        Kind::Slot { length, width, angle } => slot(length, width, angle),
        Kind::Rectangle { width, height, corner } => rounded(width / 2., height / 2., corner),
        _ => return Err("Choose a hole, slot or rectangle.".into()),
    };
    edges.retain(|e| e.length() > EPS);
    Ok(edges)
}

impl Edge {
    fn portion(self, lo: f64, hi: f64) -> Self {
        match self {
            Self::Line(..) => Self::Line(self.sample(lo), self.sample(hi)),
            Self::Arc { centre, r, from, sweep } => {
                Self::Arc { centre, r, from: from + sweep * lo, sweep: sweep * (hi - lo) }
            }
        }
    }
    // These edges are on a convex boundary. The polar angle increases
    // monotonically on each edge viewed from the centre of the opening.
    fn ray(self, angle: f64) -> Option<f64> {
        let polar = |t| {
            let [x, y] = self.sample(t);
            y.atan2(x)
        };
        let from = polar(0.);
        let extent = (polar(1.) - from).rem_euclid(TAU);
        let turn = (angle - from).rem_euclid(TAU);
        if turn.min(TAU - turn) < 1e-12 {
            return Some(0.);
        }
        if turn >= extent - 1e-12 {
            return None;
        }
        let mut low = 0.;
        let mut high = 1.;
        for _ in 0..54 {
            let t = (low + high) * 0.5;
            if (polar(t) - from).rem_euclid(TAU) < turn {
                low = t;
            } else {
                high = t;
            }
        }
        Some((low + high) / 2.)
    }
}

pub(in crate::engine) fn outline(f: &Feature) -> Result<Vec<Edge>, String> {
    // TU178. An axial diameter can be the join between the two
    // semicircles. Keep the start of the cut independent of that join.
    let projected = matches!(f.on, super::On::Projected(_)) && matches!(f.kind, Kind::Hole { .. });
    let mut edges = if let Kind::Hole { diameter } = f.kind
        && (super::ClosingSpans::selected(f).join_along || projected)
    {
        let finish = super::ClosingSpans::selected(f);
        let [a, b] = finish.arc_joins_deg.unwrap_or(if finish.join_along { [0., 180.] } else { [90., 270.] });
        let sweep = (b - a).rem_euclid(360.).to_radians();
        [(a, sweep), (b, TAU - sweep)]
            .into_iter()
            .map(|(from, sweep)| Edge::Arc { centre: [0.; 2], r: diameter / 2., from: from.to_radians(), sweep })
            .collect()
    } else {
        base(&f.kind)?
    };
    if let Some(r) = f.finish.as_ref().and_then(|v| v.wrapped_reading.as_ref())
        && let [Edge::Line(a, _), .., Edge::Line(_, b)] = edges.as_mut_slice()
    {
        a[1] = r.entry_across_mm;
        b[1] = r.entry_across_mm;
    }
    // TL300. Start between joins without leaving an extra edge at zero.
    let Some(angle) = f.entry_angle.or(projected.then_some(0.)) else { return Ok(edges) };
    if !angle.is_finite() {
        return Err("Choose a finite entry angle in degrees.".into());
    }
    let a = angle.rem_euclid(360.).to_radians();
    let (i, t) = edges
        .iter()
        .enumerate()
        .find_map(|(i, e)| e.ray(a).map(|t| (i, t)))
        .ok_or("Choose an angle meeting one edge of this opening.")?;
    edges.rotate_left(i);
    let first = edges[0];
    if t * first.length() > EPS {
        edges[0] = first.portion(t, 1.);
        edges.push(first.portion(0., t));
        edges.retain(|e| e.length() > EPS);
    }
    Ok(edges)
}

/// Point and inward approach. At a sharp corner there is no single
/// normal, so enter on the ray from the centre. A lead in a circular
/// cap never passes the cap centre.
pub(in crate::engine) fn approach(f: &Feature, limit: f64) -> Result<(P, P), String> {
    let edges = outline(f)?;
    let edge = *edges.first().ok_or("Check the size of this opening.")?;
    let point = edge.sample(0.);
    let (direction, depth) = match edge {
        Edge::Arc { centre, r, .. } => ([(point[0] - centre[0]) / r, (point[1] - centre[1]) / r], r),
        Edge::Line(a, b) => {
            let sharp = matches!(f.kind, Kind::Rectangle { width, height, corner }
                if corner <= EPS && (point[0].abs() - width / 2.).abs() < EPS && (point[1].abs() - height / 2.).abs() < EPS);
            if sharp {
                let l = point[0].hypot(point[1]);
                (point.map(|x| x / l), l / 2.)
            } else {
                let n = [(b[1] - a[1]) / edge.length(), (a[0] - b[0]) / edge.length()];
                (n, point[0] * n[0] + point[1] * n[1])
            }
        }
    };
    let step = limit.min(depth);
    if step <= 0. || !step.is_finite() {
        return Err("Move the start to a usable part of the opening.".into());
    }
    // TU298. A projected hole can meet the guide just off the
    // axial station. Keep that contact but approach it parallel to
    // the bar if the inferred direction is within one microradian.
    // An explicit lead below always has its own direction.
    if matches!((f.on, &f.kind), (super::On::Projected(_), Kind::Hole { .. }))
        && direction[0] > 0.
        && direction[1].abs() <= 1e-6
    {
        return Ok((point, [point[0] - step, point[1]]));
    }
    Ok((point, std::array::from_fn(|i| point[i] - direction[i] * step)))
}

/// TU117. Untabbed openings approach the far edge along the stock.
/// For a slot on an incline stay inside its end circle. A tab has a
/// fixed distance from the original pierce, so keep that start.
fn automatic(f: &Feature, limit: f64) -> Result<([f64; 2], [f64; 2]), String> {
    if f.entry_angle.is_some() {
        return approach(f, limit);
    }
    if f.tabs.is_some() {
        let first = *f.kind.outline(super::TOL).first().ok_or("The feature has no outline.")?;
        let span = first[0].hypot(first[1]);
        if span < 1e-6 {
            return Err("Move the feature start away from its centre.".into());
        }
        return Ok((first, first.map(|v| v * (1. - limit.min(span * 0.5) / span))));
    }
    let (x, y, depth) = match f.kind {
        Kind::Hole { diameter } => (diameter / 2., 0., diameter / 2.),
        Kind::Rectangle { width, .. } => {
            let y = f.finish.as_ref().and_then(|v| v.wrapped_reading.as_ref()).map_or(0., |r| r.entry_across_mm);
            (width / 2., y, width / 2.)
        }
        Kind::Slot { length, width, angle } => {
            let (s, c) = angle.to_radians().sin_cos();
            let r = width / 2.;
            let offset = (length - width) * 0.5;
            if c.abs() < 1e-10 {
                (r, 0., r)
            } else if s.abs() < 1e-10 {
                (length / 2., 0., length / 2.)
            } else {
                (r + offset * c.abs(), offset * c.signum() * s, r)
            }
        }
        _ => return Err("Choose a hole, slot or rectangle for a straight entry.".into()),
    };
    Ok(([x, y], [x - depth.min(limit), y]))
}

/// TU157. Direction of travel from pierce to contact, in the same
/// plane and sign convention as the entry angle.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StraightLead {
    pub length_mm: f64,
    pub angle: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midpoint: Option<midpoint::Midpoint>,
}

impl StraightLead {
    pub(in crate::engine) fn from_delta([x, y]: P) -> Self {
        Self { length_mm: x.hypot(y), angle: y.atan2(x).to_degrees(), midpoint: None }
    }
}

/// Signed distance from the analytic drawing. A negative value is
/// inside the waste. All three supported shapes are convex.
fn clearance(kind: &Kind, [x, y]: P) -> Result<f64, String> {
    Ok(match *kind {
        Kind::Hole { diameter } => x.hypot(y) - diameter / 2.,
        Kind::Slot { length, width, angle } => {
            let (s, c) = angle.to_radians().sin_cos();
            let u = (x * c + y * s).abs() - (length - width) / 2.;
            u.max(0.).hypot(y * c - x * s) - width / 2.
        }
        Kind::Rectangle { width, height, corner } => {
            let (u, v) = (x.abs() - width / 2. + corner, y.abs() - height / 2. + corner);
            u.max(0.).hypot(v.max(0.)) + u.max(v).min(0.) - corner
        }
        _ => return Err("Choose a hole, rectangle or slot for a straight lead.".into()),
    })
}

impl Feature {
    pub fn automatic_lead(&self, limit: f64) -> Result<StraightLead, String> {
        let (first, pierce) = automatic(self, limit)?;
        Ok(StraightLead::from_delta([first[0] - pierce[0], first[1] - pierce[1]]))
    }

    /// TU158. An explicit length is never silently shortened. Check the
    /// pierce against the actual arcs, before positioning or projection.
    pub(in crate::engine) fn entry_points(&self, limit: f64) -> Result<(P, P), String> {
        let (entry, auto) = automatic(self, limit)?;
        if let Some(a) = self.arc_lead() {
            let (arc, point) = a.curve(self)?;
            return Ok((point, arc.sample(0.)));
        }
        let Some(lead) = self.straight_lead() else { return Ok((entry, auto)) };
        if !lead.length_mm.is_finite() || lead.length_mm < 0.01 || !lead.angle.is_finite() || lead.angle.abs() > 360. {
            return Err("Give a straight lead at least 0.01 mm long and an angle between −360° and 360°.".into());
        }
        let (s, c) = lead.angle.to_radians().sin_cos();
        let pierce = [entry[0] - lead.length_mm * c, entry[1] - lead.length_mm * s];
        let gap = clearance(&self.kind, pierce)?;
        if !gap.is_finite() || gap >= -EPS {
            return Err(
                "Pierce strictly inside the opening. Shorten the lead, change its angle or restore the automatic lead."
                    .into(),
            );
        }
        Ok((entry, pierce))
    }

    /// Insert the exact point in the original outline before projection
    /// or tab placement. Preserve the order of its other vertices.
    pub(super) fn placed_outline(&self, tol: f64) -> Vec<P> {
        let mut pts = self.kind.outline(tol);
        let Some(deg) = self.entry_angle else { return pts };
        let Some(entry) = outline(self).ok().and_then(|p| p.first().map(|e| e.sample(0.))) else { return pts };
        let angle = deg.rem_euclid(360.).to_radians();
        let Some((i, _)) = pts.windows(2).enumerate().find(|(_, p)| Edge::Line(p[0], p[1]).ray(angle).is_some()) else {
            return pts;
        };
        pts.pop();
        let mut j = i;
        if (entry[0] - pts[i][0]).hypot(entry[1] - pts[i][1]) > EPS {
            j += 1;
            pts.insert(j, entry);
        }
        pts.rotate_left(j);
        pts[0] = entry;
        pts.push(entry);
        pts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tube::{On, TOL};

    fn drawing(kind: Kind, angle: f64) -> Feature {
        Feature {
            kind,
            lead: None,
            finish: None,
            entry_angle: Some(angle),
            on: On::Projected(34.),
            along: 100.,
            across: 2.,
            tabs: None,
        }
    }
    fn close(a: P, b: P) {
        assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-7, "{a:?} and {b:?}");
    }

    #[test]
    fn an_almost_axial_automatic_lead_keeps_the_actual_point_and_the_axial_length() {
        let mut f = drawing(Kind::Hole { diameter: 16. }, 0.00003);
        let (start, pierce) = f.entry_points(2.).unwrap();
        assert!(start[1] > 1e-6);
        assert_eq!(pierce[1], start[1]);
        assert_eq!(start[0] - pierce[0], 2.);
        f.lead = Some(arc::Lead::Straight(StraightLead { midpoint: None, length_mm: 2., angle: 0.00003 }));
        let (again, manual) = f.entry_points(2.).unwrap();
        assert_eq!(again, start);
        assert!(manual[1] < start[1]);
        let other = drawing(Kind::Hole { diameter: 16. }, 0.003);
        let (a, b) = other.entry_points(2.).unwrap();
        assert!(b[1] < a[1]);
    }

    #[test]
    fn entry_is_on_the_ray_on_each_side_and_cap_and_the_path_stays_closed() {
        let mut shapes = vec![Kind::Hole { diameter: 17. }];
        for corner in [0., 1., 5.] {
            shapes.push(Kind::Rectangle { width: 22., height: 10., corner });
        }
        for angle in [-135., -90., -77., 0., 45., 80., 90., 118., 180.] {
            shapes.push(Kind::Slot { length: 25., width: 8., angle });
        }
        for shape in shapes {
            let perimeter: f64 = base(&shape).unwrap().iter().map(|e| e.length()).sum();
            for angle in (-360..=360).step_by(3).chain([1, 35, 89, 359]) {
                let f = drawing(shape.clone(), angle as f64);
                let (first, pierce) = approach(&f, 6.).unwrap();
                let (s, c) = (angle as f64).to_radians().sin_cos();
                let r = first[0].hypot(first[1]);
                close(first, [r * c, r * s]);
                assert!(pierce[0].hypot(pierce[1]) < r);
                let path = f.placed_outline(TOL);
                close(first, path[0]);
                assert_eq!(&path[0], path.last().unwrap());
                assert!(path.windows(2).all(|p| p[0][0] * p[1][1] - p[1][0] * p[0][1] >= -EPS));
                let edges = outline(&f).unwrap();
                assert!((perimeter - edges.iter().map(|e| e.length()).sum::<f64>()).abs() < EPS);
                let mut prev = first;
                for edge in edges {
                    close(prev, edge.sample(0.));
                    prev = edge.sample(1.);
                }
                close(prev, first);
            }
        }
    }

    #[test]
    fn sharp_corners_enter_on_the_diagonal_and_arcs_stop_at_their_own_centre() {
        let angle = 5_f64.atan2(10.).to_degrees();
        let f = drawing(Kind::Rectangle { width: 20., height: 10., corner: 0. }, angle);
        let (p, lead) = approach(&f, 30.).unwrap();
        close(p, [10., 5.]);
        close(lead, [5., 2.5]);
        let f = drawing(Kind::Rectangle { width: 20., height: 10., corner: 2. }, angle);
        let (p, lead) = approach(&f, 30.).unwrap();
        close(lead, [8., 3.]);
        assert!(((p[0] - 8.).hypot(p[1] - 3.) - 2.).abs() < EPS);
        let f = drawing(Kind::Slot { length: 30., width: 6., angle: 90. }, 270.);
        let (p, lead) = approach(&f, 30.).unwrap();
        close(p, [0., -15.]);
        close(lead, [0., -12.]);
    }
}

#[cfg(test)]
mod lead_tests {
    use super::*;
    use crate::engine::tube::On;

    #[test]
    fn a_manual_line_must_start_in_the_actual_waste_even_in_a_rotated_slot_or_corner() {
        let mut f = Feature {
            kind: Kind::Hole { diameter: 10. },
            lead: None,
            finish: None,
            entry_angle: Some(0.),
            tabs: None,
            on: On::Face(super::super::Face::Top),
            along: 30.,
            across: 0.,
        };
        for (kind, entry) in [
            (Kind::Hole { diameter: 10. }, 0.),
            (Kind::Rectangle { width: 20., height: 14., corner: 5. }, 32.),
            (Kind::Slot { length: 30., width: 6., angle: 28. }, 28.),
        ] {
            f.kind = kind;
            f.entry_angle = Some(entry);
            let auto = f.automatic_lead(2.).unwrap();
            f.lead = Some(arc::Lead::Straight(auto));
            let (a, b) = f.entry_points(0.2).unwrap();
            assert!(((a[0] - b[0]).hypot(a[1] - b[1]) - 2.).abs() < EPS);
            for (length_mm, angle) in
                [(0., 0.), (0.009, 0.), (40., entry), (1., entry - 180.), (1., f64::NAN), (f64::INFINITY, entry)]
            {
                f.lead = Some(arc::Lead::Straight(StraightLead { midpoint: None, length_mm, angle }));
                assert!(f.entry_points(1.).is_err());
            }
        }
        f.kind = Kind::Rectangle { width: 20., height: 14., corner: 5. };
        f.entry_angle = Some(0.);
        f.lead = Some(arc::Lead::Straight(StraightLead::from_delta([0.25, -6.5])));
        assert!(f.entry_points(1.).is_err());
        f.kind = Kind::Hole { diameter: 10. };
        f.lead = Some(arc::Lead::Straight(StraightLead { midpoint: None, length_mm: 10., angle: 0. }));
        assert!(f.entry_points(1.).is_err());
    }
}
