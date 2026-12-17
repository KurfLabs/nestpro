//! TL215–216, TU129–131. Retain true edge boundaries and approach
//! the last part of an opening in separate spans. All curve positions
//! are constructed in the drawing, then projected onto the actual skin.
use super::{Technology, ends::face_on, linear, paths::distance};
use crate::engine::{
    tube::{Feature, Kind, TOL, entry::Edge, surface::Span},
    tubecam::{CamContour, CamPoint, face, geo},
    tubeprogram::MAX_POINTS,
};
use std::f64::consts::FRAC_PI_8;

type P = [f64; 2];
const EPS: f64 = 1e-8;

impl Edge {
    // TL215. Keep the anchors at eighths of a half-circle even if
    // the final slow spans interrupt a group of chords.
    fn stops(self, lo: f64, hi: f64, flat_slot: bool) -> Result<Vec<f64>, String> {
        match self {
            Self::Line(..) => {
                Ok(linear::stops(self.length() * (hi - lo))?.into_iter().map(|u| lo + (hi - lo) * u).collect())
            }
            Self::Arc { centre: [x, y], r, from, sweep } => {
                // TL435, TU707. Keep the cap grid tied to its
                // tangencies even if entry splits the arc. A short
                // interval may be at the start or at the end.
                let anchor = if flat_slot { (y.atan2(x) - from).rem_euclid(FRAC_PI_8) } else { 0. };
                let chord = 2. * (1. - TOL / r).clamp(-1., 1.).acos();
                let angle = chord.min(6_f64.to_radians());
                let mut u = lo * sweep;
                let mut stops = Vec::new();
                for end in (0..=8)
                    .map(|i| anchor + i as f64 * FRAC_PI_8)
                    .filter(|v| *v > lo * sweep + 1e-10 && *v < hi * sweep - 1e-10)
                    .chain([hi * sweep])
                {
                    let n = (((end - u) / angle - 1e-10).ceil() as usize).max(1);
                    if n > MAX_POINTS - stops.len() {
                        return Err("Too many arc points. Reduce the radius.".into());
                    }
                    stops.extend((1..=n).map(|i| (u + (end - u) * i as f64 / n as f64) / sweep));
                    u = end;
                }
                Ok(stops)
            }
        }
    }
}

/// TU131. A straight line or circle in a head view can be a tighter
/// curve on the cylinder. Check the actual contact and surface normals.
fn append(
    out: &mut Vec<CamPoint>,
    at: &impl Fn(f64) -> CamPoint,
    bound: Option<super::bore::Bound>,
    lo: f64,
    hi: f64,
    end: CamPoint,
    remaining: &mut usize,
    depth: u8,
) -> Result<(), String> {
    let a = out.last().unwrap();
    let t = 0.5 * (lo + hi);
    let mid = at(t);
    let chord = std::array::from_fn(|i| 0.5 * (a.p[i] + end.p[i]));
    let cosine = a.n.iter().zip(end.n).map(|(x, y)| x * y).sum::<f64>();
    if distance(mid.p, chord) > TOL + 1e-10
        || bound.is_some_and(|b| b.refine(lo, hi, a, &end))
        || cosine < 6_f64.to_radians().cos() - 1e-9
        || distance(a.p, end.p) > 10. + EPS
    {
        if depth >= 24 {
            return Err("Reduce the opening or move it away from the bore limit.".into());
        }
        append(out, at, bound, lo, t, mid, remaining, depth + 1)?;
        return append(out, at, bound, t, hi, end, remaining, depth + 1);
    }
    *remaining = remaining.checked_sub(1).ok_or("Too many points on this opening. Reduce its size.")?;
    out.push(end);
    Ok(())
}

pub(super) fn prepare(
    feature: &Feature,
    mut lead: Vec<CamPoint>,
    make: impl Fn(P) -> CamPoint,
    radius: Option<f64>,
    wall: f64,
    tech: Technology,
) -> Result<CamContour, String> {
    let fixed = super::lead::axis(feature);
    if let Some(v) = fixed && feature.arc_lead().is_none() {
        super::front::lead(&mut lead, v);
    }
    let mut first = lead.last().ok_or("Missing the opening lead.")?.clone();
    let edges = Span::outline(feature, radius)?;
    let bore = super::bore::Circle::new(feature, radius, wall, &edges)?;
    let guides = super::guides::Guides::small(feature, radius, &edges);
    let length = edges.iter().map(|e| e.length).sum::<f64>();
    let mut left = MAX_POINTS;
    let wrapped = super::wrapped::Profile::new(feature, radius, wall);
    let mut faces = vec![face_on(super::lead::face_kind(feature), true, radius, lead, 0)];
    let mut station = 0.;
    let mut travelled = 0.;
    let finish = crate::engine::tube::ClosingSpans::plan(feature).spans;
    if finish.cap_run_mm != 0. || finish.cap_reading.is_some() {
        let edge = edges.first().ok_or("Check the flat slot size.")?;
        let travelled = super::slot::grouped(feature, finish, edge.edge.sample(0.), &first, &make, &mut faces)?;
        let speed = tech.level(travelled);
        for face in &mut faces {
            face.speed = speed;
        }
        return Ok(CamContour { kind: geo::CLOSED, velo: speed, faces, ..Default::default() });
    }
    let continue_first =
        Span::crosses_zero(feature, &edges) && !finish.stations().any(|d| (length - d - edges[0].length).abs() <= EPS);
    for (index, span) in edges.iter().enumerate() {
        let cap = super::bore::Circle::slot_cap(feature, radius, wall, &edges, index)?;
        let edge = span.edge;
        let flank = super::front::Flank::for_slot(feature, radius, edges[0].edge, edge);
        let measured = finish.projection_reading.is_some();
        let profile = if measured { super::slot_projection::Cap::new(edge, radius) } else { None };
        let bound = super::bore::Bound::new(feature, radius, wall, edge);
        let end = station + span.length;
        let at = |t| {
            // Retain the exact station where the straight lead touches
            // the opening, even when it splits a sampled arc.
            let mut uv = edge.sample(t);
            if station + t * span.length > EPS
                && length - (station + t * span.length) > EPS
                && radius.is_none()
                && matches!(feature.kind, Kind::Hole { .. } | Kind::Slot { .. })
                && let Edge::Arc { centre, r, from, sweep } = edge
            {
                let [c, s] = super::circular::arc(centre, from + t * sweep);
                uv = [centre[0] + r * c, centre[1] + r * s];
            }
            let mut q = make(uv);
            if fixed.is_some() {
                if measured {
                    if let Some(fit) = &flank {
                        super::slot_projection::adjust(&mut q, fit.height(uv[1]), 0., 0.);
                    } else if let Some(fit) = &profile {
                        fit.contact(&mut q, uv, t);
                    }
                }
                super::front::edge(&mut q, edge, t);
                if let Some(fit) = &flank {
                    q.front = fit.angle(uv[1]).or(q.front);
                }
            }
            q
        };
        let mut lo = 0.;
        for stop in finish.stations().map(|d| length - d).chain([end]) {
            if stop <= station + EPS || stop > end + EPS {
                continue;
            }
            let hi = ((stop - station) / span.length).min(1.);
            if hi <= lo + 1e-10 {
                continue;
            }
            let last = faces.last().unwrap().points.last().unwrap();
            if let Some(profile) = &wrapped
                && let Some(pts) = profile.segment(edge, lo, hi, at(lo).p[0], &mut left)?
            {
                let start = faces.len() == 1 && finish.wrapped_reading.is_some();
                let allowed = if start { TOL } else { 1e-6 };
                if distance(pts[0].p, last.p) > allowed || distance(pts[0].v, last.v) > 1e-7 {
                    return Err("Check the join on the wrapped rectangle.".into());
                }
                if start {
                    first = pts[0].clone();
                    let lead = faces[0].points.last_mut().unwrap();
                    *lead = CamPoint { front: lead.front, ..first.clone() };
                }
                travelled += pts.windows(2).map(|w| distance(w[0].p, w[1].p)).sum::<f64>();
                faces.push(face_on(face::CUT, true, radius, pts, 0));
                lo = hi;
                continue;
            }
            let mut prev = span.parameter(lo);
            let start = at(prev);
            if distance(start.p, last.p) > 1e-6 {
                return Err("The opening has a gap between edges.".into());
            }
            let mut pts = vec![CamPoint { front: start.front, ..last.clone() }];
            let mut stops = if let Some(hole) = &bore {
                hole.stops(span, station, lo, hi)?
            } else if let Some(cap) = &cap {
                cap.stops(span, 0., lo, hi)?
            } else if let Some(b) = bound
                && matches!(feature.kind, Kind::Slot { .. })
            {
                b.flank(span, lo, hi)?
            } else {
                edge.stops(lo, hi, radius.is_none() && matches!(feature.kind, Kind::Slot { .. }))?
            };
            if finish.arc_spacing.is_none() && let Some(g) = &guides {
                g.apply(station == 0., lo, hi, &mut stops);
            }
            if let Some(fit) = &profile {
                fit.redistribute(lo, hi, &mut stops);
            }
            if let Some(grid) = &finish.arc_spacing {
                grid.redistribute(station, span.length, lo, hi, &mut stops)?;
            }
            for s in stops {
                let mut t = span.parameter(s);
                if measured
                    && s > lo + 1e-10
                    && s < hi - 1e-10
                    && let Some(g) = &flank
                    && let Edge::Line(a, b) = edge
                {
                    let high = span.parameter(hi);
                    let y = g.between(edge.sample(span.parameter(lo))[1], edge.sample(high)[1], (s - lo) / (hi - lo));
                    let u = (y - a[1]) / (b[1] - a[1]);
                    if u > prev && u < high {
                        t = u;
                    }
                }
                append(&mut pts, &at, bound, prev, t, at(t), &mut left, 0)?;
                prev = t;
            }
            travelled += pts.windows(2).map(|w| distance(w[0].p, w[1].p)).sum::<f64>();
            // TU704. The grid still passes through zero once. A
            // finish at that point is an explicit process boundary.
            if continue_first && index == 1 && lo == 0. {
                faces.last_mut().unwrap().points.extend(pts.into_iter().skip(1));
            } else {
                faces.push(face_on(face::CUT, true, radius, pts, 0));
            }
            lo = hi;
        }
        station = end;
    }
    if faces.len() < 2 || travelled <= EPS {
        return Err("This opening has no usable cutting edge.".into());
    }
    let end = faces.last_mut().unwrap().points.last_mut().unwrap();
    if distance(first.p, end.p) > 1e-6 {
        return Err("The opening failed to close.".into());
    }
    *end = CamPoint { front: end.front, ..first };
    if let Some(returns) = finish.rectangle_reading {
        returns.check(feature, &finish)?;
        returns.apply(&mut faces)?;
        travelled = faces.iter().skip(1).flat_map(|f| f.points.windows(2)).map(|p| distance(p[0].p, p[1].p)).sum();
    }
    let speed = tech.level(travelled);
    for f in &mut faces {
        f.speed = speed;
    }
    Ok(CamContour { kind: geo::CLOSED, velo: speed, faces, ..Default::default() })
}
