//! TU46. A part end has different entry, exit and tracking distances
//! from the standard bar trim. Use the drawing's actual toe order and
//! surface normals. The two sides of a sharp heel meet at the same point.
use super::paths::{distance, point};
use crate::engine::{
    tube::{self, TubePart, V3},
    tubecam::{CamContour, CamFace, CamPoint, face, geo},
};

pub(super) mod finish;
mod heel;
pub(super) mod measured;
pub(super) mod spacing;
mod partial;
mod tight;
mod radial;
pub(super) mod round;

// TU176. Store the nominal radius on a planar sample but keep the
// surface class independent. A curved surface may have this radius too.
pub(super) const FLAT: f64 = 1000.0;

// TU216, TU234. Estimated bound for sharp product turns only.
pub(super) const SHARP_STEP: f64 = 6.35;

fn surface(part: &TubePart, q: &tube::CutPoint, radius: f64) -> CamPoint {
    let mut tool = q.tool;
    tool[0] = -tool[0];
    point([part.length - q.p[0], q.p[1], q.p[2]], tool, q.normal, part.section.wall, radius)
}

fn lerp(from: V3, to: V3, t: f64) -> V3 {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * t)
}

/// Distance along the metal in section coordinates. Outside the toe,
/// hold X at the last contact, even on an angled end.
fn on_leg(toe: &CamPoint, next: &CamPoint, at: f64) -> Result<CamPoint, String> {
    let span = (toe.p[1] - next.p[1]).hypot(toe.p[2] - next.p[2]);
    if span <= 5.0 + 1e-6 {
        return Err(
            "The leg is too short for the 5 mm tracking margin before the corner. Review its wall and bend radius."
                .into(),
        );
    }
    let mut p = lerp(toe.p, next.p, at / span);
    if at < 0.0 {
        p[0] = toe.p[0];
    }
    // TL248. The tracking changes divide an existing straight cut.
    let wall = toe.wall + (next.wall - toe.wall) * at / span;
    Ok(point(p, toe.v, toe.n, wall, FLAT))
}

pub(super) fn face_on(kind: u16, tracked: bool, radius: Option<f64>, points: Vec<CamPoint>, speed: u8) -> CamFace {
    let r = radius.unwrap_or(FLAT);
    CamFace {
        kind,
        sensor: tracked,
        flat: radius.is_none(),
        r_min: r,
        r_max: r,
        r_mid: r,
        speed,
        points,
        ..Default::default()
    }
}

fn flat(from: &CamPoint, to: &CamPoint, speed: u8) -> Result<CamFace, String> {
    straight(from, to, speed, None)
}

fn straight(from: &CamPoint, to: &CamPoint, speed: u8, radius: Option<f64>) -> Result<CamFace, String> {
    let length = distance(from.p, to.p);
    if length < 1e-9 {
        return Err("The flat between two LT8 turns has no usable span.".into());
    }
    let stops = super::linear::stops(length)?;
    let pts = std::iter::once(0.)
        .chain(stops)
        .map(|t| {
            let wall = from.wall + (to.wall - from.wall) * t;
            point(lerp(from.p, to.p, t), from.v, from.n, wall, radius.unwrap_or(FLAT))
        })
        .collect();
    Ok(face_on(face::CUT, true, radius, pts, speed))
}

pub(super) fn open(part: &TubePart, right: bool) -> Result<CamContour, String> {
    let rim = tube::end_path(part, right);
    if rim.len() < 4 {
        return Err("The open end needs two legs with a corner.".into());
    }
    let n = rim.len();
    let inside = part.section.inside();
    let contact = |p: &tube::CutPoint, r| {
        let mut q = surface(part, p, r);
        if let Some(w) = inside.travel(q.p, q.v) {
            q.wall = w.through_mm;
        }
        q
    };
    // TL468, TU811. Estimate the CAM reading where a rolled toe
    // leaves almost no land. Intersect the enlarged inner arc on the
    // original tip line. The intact section and its rays stay unchanged.
    let toe = |p: &tube::CutPoint| {
        let mut q = contact(p, FLAT);
        let r = part.section.toe_radius();
        let land = part.section.wall - r;
        let allowance = 0.1;
        if (0.0..=allowance).contains(&land)
            && (q.wall - land).abs() < 1e-5
            && q.v[0].abs() < 1e-9
            && distance(q.v, q.n) < 1e-7
        {
            let gauge = land + (allowance * (2. * r + allowance)).sqrt();
            if gauge < part.section.wall {
                q.wall = gauge;
            }
        }
        q
    };
    let start = toe(&rim[0]);
    let end = toe(&rim[n - 1]);
    let first = contact(&rim[1], FLAT);
    let last = contact(&rim[n - 2], FLAT);
    let entry = on_leg(&start, &first, -6.0)?;
    let sample = on_leg(&start, &first, 5.0)?;
    let off = on_leg(&end, &last, 5.0)?;
    let split = on_leg(&end, &last, 1.0)?;
    let exit = on_leg(&end, &last, -4.0)?;
    let speed = match part.section.perimeter() {
        v if v < 24.0 => 1,
        v if v <= 48.0 => 2,
        _ => 3,
    };
    let edge = |kind, mut a: CamPoint, mut b: CamPoint| {
        if kind != face::CUT {
            a.wall = -1.;
            b.wall = -1.;
        }
        face_on(kind, false, None, vec![a, b], speed)
    };
    let mut faces = vec![
        edge(face::LEAD_OUTSIDE, entry, start.clone()),
        edge(face::CUT, start, sample.clone()),
        flat(&sample, &first, speed)?,
    ];
    // Split at changes of surface and at each end of a pivoted turn.
    // A turn on a flat still has the flat's true normal and radius.
    let class = |i: usize| {
        let (a, b) = (&rim[i], &rim[i + 1]);
        if distance(a.p, b.p) < 1e-9 {
            0
        } else if distance(a.normal, b.normal) > 1e-8 {
            3
        } else if distance(a.tool, b.tool) > 1e-8 {
            2
        } else {
            1
        }
    };
    let mut i = 1;
    while i < n - 2 {
        let kind = class(i);
        let mut j = i + 1;
        // TU64. Preserve the shoulder and chamfer even on one flat
        // with a constant tool direction. Each is its own straight run.
        while kind != 1 && j < n - 2 && class(j) == kind {
            j += 1;
        }
        match kind {
            0 => {}
            1 => faces.push(flat(&contact(&rim[i], FLAT), &contact(&rim[j], FLAT), speed)?),
            _ => {
                let r = (kind == 3).then(|| part.section.corner_radius());
                let pts: Vec<_> = rim[i..=j].iter().map(|p| contact(p, r.unwrap_or(FLAT))).collect();
                let axial = |k: usize| {
                    let (a, b) = (rim[k].p, rim[k + 1].p);
                    (a[0] - b[0]).abs() > 1e-8 && (a[1] - b[1]).hypot(a[2] - b[2]) < 1e-8
                };
                if kind == 2
                    && let Some(pieces) = heel::turn(&part.section, &pts, axial(i - 1) || axial(j))
                {
                    faces.extend(pieces.into_iter().map(|p| face_on(face::CUT, true, r, p, speed)));
                } else {
                    faces.push(face_on(face::CUT, true, r, pts, speed));
                }
            }
        }
        i = j;
    }
    faces.extend([
        flat(&last, &off, speed)?,
        edge(face::CUT, off, split.clone()),
        edge(face::CUT, split, end.clone()),
        edge(face::EXIT_OUTSIDE, end, exit),
    ]);
    let trim = if right { 1 } else { 2 };
    Ok(CamContour { kind: geo::OPEN_EDGE, trim_kind: trim, trim_id: trim, velo: speed, faces, ..Default::default() })
}

/// TL200. A shoulder is an axial move with the laser still on. Keep
/// each original turn, split only affected flats, then join the seam.
pub(super) fn stepped(part: &TubePart, right: bool, faces: Vec<CamFace>) -> Result<Vec<CamFace>, String> {
    let end = &part.ends[usize::from(right)];
    let x = |d| if right { d } else { part.length - d };
    let mut pieces = Vec::new();
    for mut f in faces {
        let from = f.points.first().ok_or("Missing the first point of an end face.")?;
        let to = f.points.last().unwrap();
        let spans = if f.flat { end.step_spans(&part.section, from.p, to.p) } else { vec![(0., 1., end.step_base())] };
        if spans.len() == 1 {
            for q in &mut f.points {
                q.p[0] = x(spans[0].2);
            }
            pieces.push(f);
        } else {
            for (a, b, d) in spans {
                let at = |t| {
                    let mut p = lerp(from.p, to.p, t);
                    p[0] = x(d);
                    point(p, from.v, from.n, from.wall, FLAT)
                };
                pieces.push(flat(&at(a), &at(b), f.speed)?);
            }
        }
    }
    let mut out = Vec::new();
    for (i, f) in pieces.iter().enumerate() {
        out.push(f.clone());
        let prev = f.points.last().unwrap();
        let next = &pieces[(i + 1) % pieces.len()].points[0];
        if (prev.p[1] - next.p[1]).hypot(prev.p[2] - next.p[2]) > 1e-6 {
            return Err("The stepped end would bridge a gap. Check its shoulders.".into());
        }
        if (prev.p[0] - next.p[0]).abs() > 1e-7 {
            if distance(prev.v, next.v) > 1e-6 {
                return Err("Move the shoulder away from the turn at the corner.".into());
            }
            out.push(flat(prev, next, f.speed)?);
        }
    }
    Ok(out)
}

/// TU799. Recalculate both radial contacts at each measured split.
/// Only a true chord uses a straight derivative across the midpoint.
pub(super) fn chords(part: &TubePart, right: bool, speed: u8) -> Result<Option<Vec<CamFace>>, String> {
    let s = &part.section;
    let Some(data) = part.end_readings[usize::from(right)].as_deref() else { return Ok(None) };
    if s.shape != tube::Shape::Round {
        return Ok(None);
    }
    let radius = s.corner_radius();
    let mut out = Vec::new();
    for (k, span) in data.chord_spans(part, right)?.into_iter().enumerate() {
        // TL491, TU867. Recalculate against this span's gauge at the
        // full radius. Neither the part profile nor its wall changes.
        let gauge = data.gauge(k + 1, s.wall);
        let mut vertices = Vec::with_capacity(span.len());
        for p in span {
            let r = p[1].hypot(p[2]);
            let v = [0., p[1] / r, p[2] / r];
            vertices.push(point(p, v, v, gauge * r / radius, radius));
        }
        if let [a, m, b] = vertices.as_slice()
            && (m.p[1].hypot(m.p[2]) - radius).abs() > 0.001
        {
            let chord = std::array::from_fn(|i| b.p[i] - a.p[i]);
            for q in &mut vertices {
                q.front = super::front::signed(q.v, chord);
            }
        }
        out.push(face_on(face::CUT, true, Some(radius), vertices, speed));
    }
    Ok(Some(out))
}

/// TU104. Resample in developed coordinates. Every new point meets the
/// wall along the actual tool ray, even on a flat near a sharp turn.
pub(super) fn measured(
    part: &TubePart,
    right: bool,
    path: &tube::profile::EndProfile,
    speed: u8,
) -> Result<Vec<CamFace>, String> {
    let s = &part.section;
    let mut out: Vec<CamFace> = Vec::new();
    let mut remaining = super::super::tubeprogram::MAX_POINTS;
    for pair in path.developed(s, right).windows(2) {
        let ([a, x], [b, y]) = (pair[0], pair[1]);
        let middle = (a + b) / 2.;
        let contact = tube::profile::at(s, middle, middle);
        let curve = s.shape == tube::Shape::Round
            || distance(contact.normal, contact.tool) > 1e-8
            || contact.normal[1].abs().min(contact.normal[2].abs()) > 1e-8;
        let radius = if curve { s.corner_radius() } else { FLAT };
        let sample = |t: f64| {
            let d = x + t * (y - x);
            let q = tube::profile::at(s, a + t * (b - a), middle);
            let axial = if right { d } else { part.length - d };
            point([axial, q.outside[1], q.outside[2]], q.tool, q.normal, distance(q.outside, q.inside), radius)
        };
        let from = sample(0.);
        let stops = super::linear::stops((b - a).hypot(y - x))?;
        remaining =
            remaining.checked_sub(stops.len() + 1).ok_or("This end needs too many LT8 points. Shorten its returns.")?;
        let merge = out.last().is_some_and(|f| {
            f.flat != curve
                && f.r_mid == radius
                && f.points.last().is_some_and(|p| distance(p.n, from.n) < 1e-8 && distance(p.p, from.p) < 1e-8)
        });
        if !merge {
            out.push(face_on(face::CUT, true, curve.then_some(radius), vec![from], speed));
        }
        out.last_mut().unwrap().points.extend(stops.into_iter().map(sample));
    }
    Ok(out)
}

/// TU135. Split the selected face and preserve all sharp corners and
/// shoulders. Keep the original winding. The old seam is a continuous
/// part of the cut, so its previous switch requests must be cleared.
pub(super) fn move_start(part: &TubePart, right: bool, faces: &mut Vec<CamFace>) -> Result<(), String> {
    let Some(mm) = part.ends[usize::from(right)].start_at_mm else { return Ok(()) };
    let x = part.ends[usize::from(right)].start_setback_mm.map(|d| if right { d } else { part.length - d });
    let start = tube::start::locate(&part.section, mm, x, faces.iter().flat_map(|f| &f.points).map(|q| q.p))?;
    let mut i = start.segment;
    let mut index = 0;
    for f in faces.iter() {
        if i < f.points.len() {
            break;
        }
        i -= f.points.len();
        index += 1;
    }
    let f = faces
        .get_mut(index)
        .filter(|f| i + 1 < f.points.len())
        .ok_or("Move the start away from the join between end faces.")?;
    let mut split = i;
    if start.fraction > 0. {
        let (a, b) = (&f.points[i], &f.points[i + 1]);
        let q = start.contact(part, right, part.length - a.p[0], part.length - b.p[0]);
        let mut at = surface(part, &q, f.r_mid);
        if part.ends[usize::from(right)].profile.is_some() || part.ends[usize::from(right)].radial {
            let v = tube::profile::at(&part.section, start.station, start.station);
            at.wall = distance(v.outside, v.inside);
        }
        split += 1;
        f.points.insert(split, at);
    }
    if split > 0 {
        let mut tail = f.clone();
        tail.points = f.points.split_off(split);
        f.points.push(tail.points[0].clone());
        index += 1;
        faces.insert(index, tail);
    }
    faces.rotate_left(index);
    for q in faces.iter_mut().flat_map(|f| &mut f.points) {
        q.laser = 0;
    }
    if distance(faces[0].points[0].p, faces.last().unwrap().points.last().unwrap().p) > 1e-6 {
        return Err("Close the LT8 end path before moving its start.".into());
    }
    Ok(())
}
