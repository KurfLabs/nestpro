//! TU111, TU114. One contour can have several faces and change
//! direction more than once on a face. A scrap split has its own
//! switch-on, switch-off and travel path ahead of a window.
use super::{
    ends::{FLAT, face_on},
    paths::{distance, point},
};
use crate::engine::{
    tube::{self, Feature, TubePart, contour},
    tubecam::{CamContour, CamFace, CamPoint, face, geo},
    tubeprogram::MAX_POINTS,
};

mod sharp;
#[cfg(test)]
mod tests;
type Uv = [f64; 2];

// TL439–440, TU714–716. Plan the closing stations before
// subdividing the individual lines. The flag starts a new face.
fn product_spans(mut path: Vec<Uv>, plane: bool, sharp: bool, f: &Feature) -> Vec<([Uv; 2], bool)> {
    let finish = tube::ClosingSpans::selected(f);
    let mut divide = vec![plane; path.len()];
    if !plane && !sharp {
        // TU725. Preserve bends in the entered path without making
        // a separate face at each sampled position on a radius.
        for (i, w) in path.windows(3).enumerate() {
            let [x, y] = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
            let [u, v] = [w[2][0] - w[1][0], w[2][1] - w[1][1]];
            divide[i + 1] = x * u + y * v <= 0. || (x * v - y * u).abs() >= 0.001 * x.hypot(y) * u.hypot(v);
        }
    }
    for d in finish.stations() {
        if let Some((i, q)) = contour::before_end(&path, d) {
            if q == path[i] {
                divide[i] = true;
            } else {
                path.insert(i, q);
                divide.insert(i, true);
            }
        }
    }
    path.windows(2).zip(divide).map(|(p, mark)| ([p[0], p[1]], mark)).collect()
}

// TU726. Evenly spaced distances are uneven turns at a sharp
// pivot or where the root and heel radii differ. Subdivide only
// the long angles and sample the true wall again at each midpoint.
fn refine(
    path: &mut Vec<CamPoint>,
    end: CamPoint,
    span: [f64; 2],
    limit: f64,
    sample: &impl Fn(f64) -> (CamPoint, Option<f64>),
    spare: &mut usize,
) -> Result<(), String> {
    if path.last().is_some_and(|p| distance(p.v, end.v) > limit + 1e-12) {
        let [lo, hi] = span;
        let mid = (lo + hi) * 0.5;
        if hi - lo < 1e-10 {
            return Err("Check the window where the cutting direction changes abruptly.".into());
        }
        *spare = spare.checked_sub(1).ok_or("Reduce the number of points in the developed opening.")?;
        refine(path, sample(mid).0, [lo, mid], limit, sample, spare)?;
        refine(path, end, [mid, hi], limit, sample, spare)?;
    } else {
        path.push(end);
    }
    Ok(())
}

pub(super) fn opening(part: &TubePart, f: &Feature, tech: super::Technology) -> Result<CamContour, String> {
    let s = &part.section;
    tube::ClosingSpans::selected(f).check(f, s)?;
    let mut budget = MAX_POINTS;
    let mut faces: Vec<CamFace> = Vec::new();
    let mut length = 0.;
    let at = contour::sampler(s, f);
    let mut path = contour::divided(s, f);
    let plane = !contour::crosses_corner(s, f)
        && !path.is_empty()
        && path.windows(2).all(|w| at(w[0], (w[0][1] + w[1][1]) * 0.5).radius.is_none());
    let sharp = !plane && sharp::supported(s);
    if plane {
        path = contour::drawing(s, f);
    } else if sharp {
        path = contour::sharp_path(s, f);
    }
    let mut group_start = 0;
    let entry = contour::entry(s, f, tech.lead_limit_mm)?.into_iter().map(|span| (span, false)).collect();
    for (kind, spans) in [(face::LEAD_LINE, entry), (face::CUT, product_spans(path, plane, sharp, f))] {
        for ([[x, u], [y, v]], divide) in spans {
            let mid = (u + v) * 0.5;
            let turn = sharp && kind == face::CUT && at([x, u], mid).radius.is_some();
            let sample = |t: f64| {
                // TU717. The centre of a flat can be the section
                // seam. Locate each station on its own turn there.
                let station = u + (v - u) * t;
                let toward = if (plane || (sharp && !turn)) && kind == face::CUT { station } else { mid };
                let p = at([x + (y - x) * t, station], toward);
                let q = p.cut;
                (
                    point([part.length - q.p[0], q.p[1], q.p[2]], q.tool, q.normal, p.wall, p.radius.unwrap_or(FLAT)),
                    p.radius,
                )
            };
            let (a, radius) = sample(0.);
            let (b, _) = sample(1.);
            let l = (y - x).hypot(v - u);
            let stops = if turn { sharp::stops(&a, &b, l)? } else { super::linear::stops(l)? };
            budget =
                budget.checked_sub(stops.len() + 1).ok_or("Reduce the number of points in the developed opening.")?;
            if kind == face::CUT {
                length += distance(a.p, b.p)
            }
            if sharp && kind == face::CUT && (divide || group_start == 0) {
                sharp::smooth(&mut faces, &mut group_start);
            }
            let merge = !divide
                && (!sharp || kind != face::CUT || turn)
                && faces.last().is_some_and(|prev| {
                    prev.kind == kind
                        && (!turn || sharp::continues(prev, &a, &b))
                        && prev.flat == radius.is_none()
                        && prev.r_mid == a.radius
                        && prev.points.last().is_some_and(|q| distance(q.p, a.p) < 1e-7 && distance(q.n, a.n) < 1e-7)
                });
            if !merge {
                faces.push(face_on(kind, true, radius, vec![a], 0));
            }
            let path = &mut faces.last_mut().unwrap().points;
            if turn && stops.len() == 10 && sharp::full(path.last().unwrap(), &b) {
                let from = path.last().unwrap().clone();
                path.extend((1..10).map(|i| sharp::step(s, &from, &b, i)));
                path.push(b);
            } else if radius.is_some() {
                let degrees = if sharp { super::ends::SHARP_STEP } else { 6. };
                let limit = 2. * (degrees.to_radians() * 0.5).sin();
                let mut lo = 0.;
                for &t in &stops[..stops.len() - 1] {
                    refine(path, sample(t).0, [lo, t], limit, &sample, &mut budget)?;
                    lo = t;
                }
                refine(path, b, [lo, 1.], limit, &sample, &mut budget)?;
            } else {
                path.extend(stops.iter().take(stops.len() - 1).map(|&t| sample(t).0));
                path.push(b);
            }
        }
    }
    if sharp {
        sharp::smooth(&mut faces, &mut group_start);
    }
    let speed = tech.level(length);
    for face in &mut faces {
        face.speed = speed;
    }
    let from = faces
        .iter()
        .find(|f| f.kind == face::CUT)
        .and_then(|f| f.points.first())
        .ok_or("The window has no contact points.")?;
    let end = faces.last().and_then(|f| f.points.last()).ok_or("The window does not close.")?;
    if distance(from.p, end.p) > 1e-7 {
        return Err("Close the contour before studying this window.".into());
    }
    Ok(CamContour { kind: geo::CLOSED, velo: speed, faces, ..Default::default() })
}

pub(super) fn split(part: &TubePart, f: &Feature) -> Result<CamContour, String> {
    let tube::Kind::ScrapSplit { length } = f.kind else { return Err("Choose a scrap split.".into()) };
    let (from, normal) = tube::place(&part.section, f, [-length * 0.5, 0.]);
    let mut faces = Vec::new();
    // TL207. The final 5 mm and 1 mm break points are measured
    // from the stop. The wall field on a split is left unspecified.
    for (a, b) in [(0., length - 5.), (length - 5., length - 1.), (length - 1., length)] {
        let points = std::iter::once(0.)
            .chain(super::linear::stops(b - a)?)
            .map(|t| {
                let x = part.length - from[0] - a - (b - a) * t;
                point([x, from[1], from[2]], normal, normal, -1., FLAT)
            })
            .collect();
        faces.push(face_on(face::SCRAP_SPLIT, true, None, points, 3));
    }
    Ok(CamContour { kind: geo::OPEN, velo: 3, faces, ..Default::default() })
}
