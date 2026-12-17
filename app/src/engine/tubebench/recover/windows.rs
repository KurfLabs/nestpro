//! TL206–207, TU110, TU115. Keep skew and multi-face windows as a
//! single outline. A scrap cut is measured independently, then checked
//! against the immediately following window by the whole drawing check.
use super::{AXIS, CamContour, FIT, Face, Feature, Kind, On, Section, Shape, distance, face, fit, geo, product};
use crate::engine::tube::{self, contour, profile};

/// TL441, TU719–721. Only measure an uninterrupted finish
/// on the last straight of the developed contour. A pair of
/// samples on an arc is not sufficient.
pub(super) fn finish(s: &Section, g: &CamContour, f: &Feature, length: f64) -> Option<tube::ClosingSpans> {
    if !matches!(f.on, On::Face(_)) || g.kind != geo::CLOSED {
        return None;
    }
    let mut cuts = g.faces.iter().rev().filter(|q| q.kind == face::CUT);
    let last = cuts.next()?;
    let begin = cuts.next()?;
    let prev = cuts.next()?;
    let ([a, b], [c, d]) = (&begin.points[..], &last.points[..]) else { return None };
    let end = g.faces.iter().find(|q| q.kind == face::CUT)?.start.p;
    if !begin.flat
        || !last.flat
        || [
            (prev.points.last()?.p, begin.start.p),
            (begin.start.p, a.p),
            (b.p, last.start.p),
            (last.start.p, c.p),
            (d.p, end),
        ]
        .iter()
        .any(|&(p, q)| distance(p, q) > 1e-7)
    {
        return None;
    }
    let path = contour::drawing(s, f);
    let [.., u, v] = path.as_slice() else { return None };
    let run = (v[0] - u[0]).hypot(v[1] - u[1]);
    let spans = tube::ClosingSpans { begin_mm: distance(a.p, d.p), last_mm: distance(c.p, d.p), ..Default::default() };
    if (spans.begin_mm - 5.).abs() > 0.025 || (spans.last_mm - 1.).abs() > 0.025 || spans.begin_mm > run + 1e-8 {
        return None;
    }
    let at = contour::sampler(s, f);
    for (q, back) in [(a, spans.begin_mm), (b, spans.last_mm), (c, spans.last_mm), (d, 0.)] {
        let (_, uv) = contour::before_end(&path, back)?;
        let z = at(uv, uv[1]);
        let mut p = z.cut.p;
        p[0] = length - p[0];
        if z.radius.is_some()
            || distance(p, q.p) > 1e-6
            || distance(z.cut.normal, q.n) > AXIS
            || distance(q.n, q.v) > AXIS
            || distance(q.n, a.n) > AXIS
            || (q.wall - s.wall).abs() > FIT
        {
            return None;
        }
    }
    spans.check(f, s).ok()?;
    Some(spans)
}

pub(super) fn is_split(g: &CamContour) -> bool {
    g.kind == geo::OPEN && !g.faces.is_empty() && g.faces.iter().all(|f| f.kind == face::SCRAP_SPLIT)
}

pub(super) fn split(s: &Section, g: &CamContour, length: f64) -> Result<Feature, String> {
    let wrong = "Check the uninterrupted axial scrap cut and its following window in the original program.";
    if !is_split(g) || g.half_bevel || g.trims_missing != 0 || g.joints != [0, 0] || s.shape == Shape::Round {
        return Err(wrong.into());
    }
    let from = g.faces[0].points.first().ok_or(wrong)?;
    let face = s.shape.faces().iter().copied().find(|f| distance(f.normal(), from.n) <= AXIS).ok_or(wrong)?;
    let [_, y, z] = from.p;
    let normal = face.normal();
    let across = face.across();
    let offset = y * across[1] + z * across[2];
    let mut prev = from;
    for (k, f) in g.faces.iter().enumerate() {
        if f.points.len() < 2 || distance(prev.p, f.start.p) > FIT || distance(f.start.p, f.points[0].p) > FIT {
            return Err(wrong.into());
        }
        for (i, q) in f.points.iter().enumerate() {
            let final_point = k + 1 == g.faces.len() && i + 1 == f.points.len();
            if q.p[0] > prev.p[0] + 1e-7
                || (q.p[1] - y).hypot(q.p[2] - z) > FIT
                || distance(normal, q.v) > AXIS
                || distance(normal, q.n) > AXIS
                || (q.wall != -1. && (q.wall - s.wall).abs() > FIT)
                || (!final_point && q.laser == 2)
            {
                return Err(wrong.into());
            }
            prev = q
        }
    }
    let result = Feature {
        lead: None,
        finish: None,
        entry_angle: None,
        tabs: None,
        kind: Kind::ScrapSplit { length: from.p[0] - prev.p[0] },
        on: On::Face(face),
        along: length - 0.5 * (from.p[0] + prev.p[0]),
        across: offset,
    };
    let (contact, _) = tube::place(s, &result, [0., 0.]);
    if (contact[1] - y).hypot(contact[2] - z) > FIT {
        return Err(wrong.into());
    }
    Ok(result)
}

// An invalid single-flat primitive on an angle must not turn into a
// custom window. Preserve the reason for the failed fit.
pub(super) fn candidate(s: &Section, g: &CamContour) -> bool {
    if !s.shape.is_open() {
        return true;
    }
    let mut points = g.faces.iter().filter(|f| f.kind == face::CUT).flat_map(|f| &f.points);
    let Some(first) = points.next() else { return false };
    distance(first.n, first.v) > AXIS || points.any(|q| distance(q.n, first.n) > AXIS || distance(q.n, q.v) > AXIS)
}

pub(super) fn opening(s: &Section, g: &CamContour, length: f64) -> Result<Feature, String> {
    if g.kind != geo::CLOSED {
        return Err("Choose one closed outline on the stock.".into());
    }
    let r = s.corner_radius();
    if !s.shape.is_open()
        && s.shape != Shape::Round
        && (s.width.min(s.height) <= 3. * s.wall || r > 0. && r < 1.5 * s.wall)
    {
        return Err("This corner pivot needs the original path.".into());
    }
    let path = product(g)?;
    let turn = s.perimeter();
    let mut developed = Vec::new();
    let mut prev: Option<f64> = None;
    let mut stations = Vec::new();
    for (i, q) in path.iter().enumerate() {
        let mut u = if s.shape.is_open() {
            let u = contour::heel::station(s, q.p);
            if let Some(last) = prev
                && !contour::heel::chord(s, last, u, FIT)
            {
                return Err(format!("Contact {} skips an open edge or heel. Keep the original path.", i + 1));
            }
            stations.push(u);
            u
        } else {
            fit::checked_station(s, q, i)?
        };
        if let Some(last) = prev
            && !s.shape.is_open()
        {
            u += turn * ((last - u) / turn).round();
            if r == 0. {
                for v in [s.width / 2., s.width / 2. + s.height].into_iter().flat_map(|v| [v, v + turn / 2.]) {
                    let k = v + turn * ((last - v) / turn).round();
                    if k > u.min(last) + FIT && k < u.max(last) - FIT {
                        return Err("The window jumps over a sharp edge. Keep the original path.".into());
                    }
                }
            }
        }
        fit::append_window(&mut developed, [length - q.p[0], u], r == 0. && !s.shape.is_open());
        if developed.len() > tube::contour::MAX_POINTS {
            return Err("Too many points to preserve this complete window.".into());
        }
        prev = Some(u);
    }
    if developed.len() < 4
        || developed.last().is_none_or(|b| (b[0] - developed[0][0]).hypot(b[1] - developed[0][1]) > FIT)
    {
        return Err("The window must return to its starting point without winding around the stock.".into());
    }
    *developed.last_mut().unwrap() = developed[0];
    let mid = |k: usize| {
        let (lo, hi) =
            developed.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q[k]), b.max(q[k])));
        (lo + hi) / 2.
    };
    let (along, centre) = (mid(0), mid(1));
    let points = developed.into_iter().map(|[x, u]| [x - along, centre - u]).collect();
    let (on, across) = if s.shape == Shape::Round {
        (On::Around((centre * 360. / turn).rem_euclid(360.)), 0.)
    } else if s.shape.is_open() {
        let face = s
            .shape
            .faces()
            .iter()
            .copied()
            .min_by(|&a, &b| {
                let gap = |f| (centre - contour::heel::centre(s, f)).abs();
                gap(a).total_cmp(&gap(b))
            })
            .unwrap();
        (On::Face(face), contour::heel::centre(s, face) - centre)
    } else {
        let u = centre.rem_euclid(turn);
        let normal = profile::at(s, u, u).normal;
        let (idx, face) = Face::ALL
            .into_iter()
            .enumerate()
            .min_by(|a, b| distance(a.1.normal(), normal).total_cmp(&distance(b.1.normal(), normal)))
            .unwrap();
        let d = idx as f64 * turn / 4. - u;
        (On::Face(face), d - turn * (d / turn).round())
    };
    let f = Feature {
        finish: None,
        lead: None,
        entry_angle: None,
        tabs: None,
        kind: Kind::Contour { points },
        on,
        along,
        across,
    };
    f.kind.check()?;
    if s.shape.is_open() {
        // TU361. This fallback is specific to bends. A flat opening
        // that fails its measured fit must keep the original diagnosis.
        if !contour::crosses_corner(s, &f) {
            return Err("Check the single-face opening against its original dimensions.".into());
        }
        for side in g.faces.iter().filter(|c| c.kind == face::CUT) {
            let points = &side.points;
            let l = points.windows(2).map(|w| distance(w[0].p, w[1].p)).sum::<f64>();
            let (a, b) =
                points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q.p[0]), b.max(q.p[0])));
            if points.len() < 2
                || distance(side.start.p, points[0].p) > FIT
                || (l - side.len).abs() > FIT
                || (a - side.xmin).abs() > FIT
                || (b - side.xmax).abs() > FIT
            {
                return Err("Check the recorded start, length and X limits of each face. Keep the original cut.".into());
            }
        }
        let at = contour::sampler(s, &f);
        for (i, (&u, point)) in stations.iter().zip(&path).enumerate() {
            // TU361. The two normals at a sharp heel share one point
            // in space. The inside exit and tool must still agree.
            let matches = [u, u - 1e-7, u + 1e-7].into_iter().any(|direction| {
                let q = at([point.p[0], u], direction);
                distance(q.cut.p, point.p) <= FIT
                    && distance(q.cut.normal, point.n) <= AXIS
                    && distance(q.cut.tool, point.v) <= AXIS
                    && (q.wall - point.wall).abs() <= FIT
            });
            if !matches {
                return Err(format!(
                    "Point {} disagrees with the surface, wall or tool on the open section. Keep the original cut.",
                    i + 1
                ));
            }
        }
    }
    Ok(f)
}
