//! TU43. The drawing starts at the front trim. LT8 part coordinates
//! start at separation, so both X and the tool's X component reverse.
//! Keep the two real surface directions through every corner turn.

use super::{Cut, Profile};
use crate::engine::{
    tube::{self, Feature, Shape, TubePart, V3},
    tubecam::{self, CamContour, CamFace, CamPoint, CamRapid, TubeCam, face, geo},
};
use crate::lt8;

pub(super) fn distance(a: V3, b: V3) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

pub(super) fn point(p: V3, v: V3, n: V3, wall: f64, radius: f64) -> CamPoint {
    let a = v[1].atan2(v[2]);
    let (s, c) = a.sin_cos();
    let tilt = v.into_iter().zip(n).map(|(x, y)| x * y).sum::<f64>().clamp(-1.0, 1.0).acos().to_degrees();
    let ang_xz = v[0].clamp(-1.0, 1.0).asin().to_degrees();
    let ang_yz = (v[1] * n[2] - v[2] * n[1]).atan2(v[1] * n[1] + v[2] * n[2]).to_degrees();
    CamPoint {
        p,
        v,
        n,
        wall,
        radius,
        tilt,
        ang_xz,
        ang_yz,
        tilt_sr: ang_xz.abs(),
        a: a.to_degrees().rem_euclid(360.0),
        y2d: c * p[1] - s * p[2],
        z2d: s * p[1] + c * p[2],
        ..Default::default()
    }
}

/// TL48, TL182, TU254. Check a new drawing's presentation before a
/// machine is chosen. This is only the first part of target preparation.
pub(crate) fn drawing_section(s: &tube::Section) -> Result<i64, &'static str> {
    if s.shape == Shape::CChannelMirrored {
        return Err(if s.width < s.height {
            "Mirrored C has no verified LT8 straight trim. Turn the stock and its cuts to Channel (U) for LT8 review."
        } else {
            "Mirrored C has no verified LT8 straight trim. Turn the stock and its cuts to Channel (C) for LT8 review."
        });
    }
    let code = super::target::section_code(s.shape);
    if s.width < s.height {
        return Err(match s.shape {
            Shape::Channel => {
                "The LT8 needs width at least as large as height. Turn the stock and its cuts to Channel (C)."
            }
            Shape::CChannel => {
                "The LT8 needs width at least as large as height. Turn the stock and its cuts to Channel (U)."
            }
            Shape::Angle => {
                "The LT8 needs width at least as large as height. Turn the stock and its cuts to Mirrored angle."
            }
            Shape::AngleMirrored => {
                "The LT8 needs width at least as large as height. Turn the stock and its cuts to Angle (L)."
            }
            _ => "The LT8 needs width at least as large as height. Reorient the section and its features first.",
        });
    }
    Ok(code)
}

pub(super) fn stock(s: &tube::Section, length: f64, software: &str, material: &str) -> Result<TubeCam, String> {
    let section = drawing_section(s)?;
    let envelope = s.support_heights();
    // TU43. These are drawing tolerances. An existing part's own values
    // stay in force when re-posting CAM. The target's fallback tolerances
    // can differ from the drawing, especially on small corner turns.
    let cam = TubeCam {
        section,
        dim_x: s.width,
        dim_y: s.height,
        wall: s.wall,
        corner_r: if s.shape.fixed_radius() { 0.0 } else { s.corner_radius() },
        corner_r1: s.toe_radius(),
        corner_r2: s.inner_corner(),
        // TL296. Independent of the radius calculated for head travel.
        clear_radius: s.cam_clearance(),
        envelope,
        length,
        x_max_iso: length,
        x_max_geo: length,
        machine_family: "LT8".into(),
        machine_version: software.to_owned(),
        material: if material.eq_ignore_ascii_case("AL") { "Al" } else { material }.into(),
        tol_lin: 10.0,
        tol_ang: 6.0,
        tol_prec: tube::TOL,
        ..Default::default()
    };
    Ok(cam)
}

fn end(part: &TubePart, cam: &TubeCam, profile: &Profile, right: bool) -> Result<CamContour, String> {
    if part.section.shape.is_open() {
        return super::ends::open(part, right);
    }
    let mut cut = lt8::end_shape(cam, &profile.machine)?;
    cut.kind = geo::TRIM;
    cut.trim_kind = 0;
    cut.trim_id = -1;
    if let Some(path) = &part.ends[usize::from(right)].profile {
        if part.section.corner_radius() == 0. && part.section.shape != Shape::Round {
            cut.faces = super::ends::measured::sharp(part, right, path, cut.velo)?;
            return Ok(cut);
        }
        if let Some(faces) = super::ends::chords(part, right, cut.velo)? {
            cut.faces = faces;
            return Ok(cut);
        }
        cut.faces = super::ends::measured(part, right, path, cut.velo)?;
        super::ends::move_start(part, right, &mut cut.faces)?;
        super::ends::finish::apply(part, right, &mut cut.faces);
        return Ok(cut);
    }
    let end = &part.ends[usize::from(right)];
    if part.section.shape == Shape::Round && end.stepped() {
        cut.faces = super::shoulders::prepare(part, right, cut.velo)?;
        return Ok(cut);
    }
    if part.section.shape == Shape::Round && end.is_square() {
        cut.faces = super::ends::round::square(part, right, cut.velo)?;
        return Ok(cut);
    }
    let box_end = matches!(part.section.shape, Shape::Square | Shape::Rectangular)
        && (end.is_square() || end.stepped() || end.radial);
    let reshape = box_end || !end.can_share_start();
    if reshape {
        super::ends::finish::ungroup(&mut cut.faces, part.section.shape == Shape::Round);
    }
    for f in &mut cut.faces {
        for q in &mut f.points {
            // TL184. Reflect the closed profile at separation. The break
            // points near the exit must stay on the exit side of the cut.
            if right {
                q.p[1] = -q.p[1];
                q.v[1] = -q.v[1];
                q.n[1] = -q.n[1];
            }
            let end = &part.ends[usize::from(right)];
            if end.radial {
                let (depth, tool, wall) = end.radial_cut(&part.section, [q.p[1], q.p[2]]);
                let x = if right { depth } else { part.length - depth };
                *q = point([x, q.p[1], q.p[2]], tool, q.n, wall, q.radius);
                continue;
            }
            let x = part.length - tube::end_x(part, right, q.p[1], q.p[2]);
            let mut tool = tube::end_tool(part, right, q.v);
            tool[0] = -tool[0];
            *q = point([x, q.p[1], q.p[2]], tool, q.n, part.section.wall, q.radius);
        }
    }
    if part.ends[usize::from(right)].stepped() {
        cut.faces = super::ends::stepped(part, right, cut.faces)?;
    }
    super::ends::finish::turns(part, right, &mut cut.faces);
    super::ends::move_start(part, right, &mut cut.faces)?;
    if box_end {
        super::ends::spacing::join_flats(&mut cut.faces, end.radial);
        super::ends::spacing::divide(part, right, &mut cut.faces)?;
    }
    if reshape {
        super::ends::finish::apply(part, right, &mut cut.faces);
    }
    if box_end {
        super::ends::spacing::sample(part, right, &mut cut.faces)?;
        // TL469. The tool turns across both flats of a sharp
        // corner. Measure to the bore along each final axis.
        if part.section.corner_radius() == 0. {
            let inside = part.section.inside();
            for q in cut.faces.iter_mut().filter(|f| f.kind == face::CUT).flat_map(|f| &mut f.points) {
                if q.v[0].abs() < 1e-9 && q.v[1].abs().min(q.v[2].abs()) > 1e-9
                   && let Some(w) = inside.travel(q.p, q.v) {
                    q.wall = w.through_mm;
                }
            }
        }
    }
    Ok(cut)
}

/// The supported feature outlines are convex on their developed face.
/// Start a short distance inside the waste, moving toward the first
/// outline point. On round stock even the lead follows the surface.
fn feature(part: &TubePart, feature: &Feature, tech: super::Technology) -> Result<CamContour, String> {
    let stock = &part.section;
    if feature.kind.contour() {
        return super::windows::opening(part, feature, tech);
    }
    if feature.kind.scrap_split() {
        return super::windows::split(part, feature);
    }
    if feature.kind.marking() {
        return mark(part, feature, tech);
    }
    let entry = super::lead::prepare(stock, feature, tech)?;
    let rounds = stock.shape == Shape::Round;
    let radius = if rounds { stock.width / 2.0 } else { super::ends::FLAT };
    let fixed = super::lead::axis(feature);
    let contact = |p, n, v| {
        if fixed.is_some() {
            let wall = tube::projection::wall(stock, p, v);
            let mut q = point(p, v, n, wall, radius);
            q.tilt_sr = q.tilt;
            q
        } else {
            point(p, v, n, stock.wall, radius)
        }
    };
    let make = |uv| {
        let (mut p, n) = tube::place(stock, feature, uv);
        p[0] = part.length - p[0];
        contact(p, n, fixed.unwrap_or(n))
    };
    let last = entry.surface.len().saturating_sub(1).max(1);
    let lead = entry
        .surface
        .into_iter()
        .enumerate()
        .map(|(i, q)| {
            let mut p = q.p;
            p[0] = part.length - p[0];
            let mut at = contact(p, q.normal, q.tool);
            if fixed.is_some()
                && let Some(arc) = entry.curve
            {
                super::front::edge(&mut at, arc, i as f64 / last as f64);
            }
            at
        })
        .collect();
    if feature.tabs.is_none() {
        return super::openings::prepare(feature, lead, make, rounds.then_some(radius), stock.wall, tech);
    }
    // Tab locations were measured on the nominal path. Preserve its
    // points and original start on both sides of every off interval.
    let path = tube::feature_path(stock, feature);
    let mut cut: Vec<_> = path
        .points
        .into_iter()
        .map(|q| {
            let mut p = q.p;
            p[0] = part.length - p[0];
            contact(p, q.normal, q.tool)
        })
        .collect();
    if cut.len() < 3 || distance(cut[0].p, cut.last().unwrap().p) > 1e-6 {
        return Err("The feature must close on the surface.".into());
    }
    let origin = cut[0].clone();
    *cut.last_mut().unwrap() = origin;
    let len: f64 = cut.windows(2).map(|p| distance(p[0].p, p[1].p)).sum();
    let speed = tech.level(len);
    let face = |kind, points| CamFace {
        kind,
        sensor: true,
        flat: !rounds,
        r_min: radius,
        r_max: radius,
        r_mid: radius,
        speed,
        points,
        ..Default::default()
    };
    // TU51. Split at inserted points, keeping one shared point between
    // neighbouring faces. A direct restart switches on at the next face.
    let mut faces = vec![face(super::lead::face_kind(feature), lead)];
    let mut joints = [0; 2];
    let mut from = 0;
    for tab in path.tabs {
        let (a, b) = (tab.first_point - 1, tab.last_point - 1);
        let mut cutting = face(face::CUT, cut[from..=a].to_vec());
        cutting.points.last_mut().unwrap().laser = 2;
        faces.push(cutting);
        let mut joint = face(face::JOINT, cut[a..=b].to_vec());
        joint.optional_joint = tab.optional;
        joints[usize::from(tab.optional)] += 1;
        faces.push(joint);
        from = b;
    }
    faces.push(face(face::CUT, cut.split_off(from)));
    Ok(CamContour { kind: geo::CLOSED, velo: speed, faces, joints, ..Default::default() })
}


/// TL203, TU87. A mark starts at its first point. Never add a cut
/// lead, close an open stroke or join two disconnected letters.
fn mark(part: &TubePart, feature: &Feature, tech: super::Technology) -> Result<CamContour, String> {
    let s = &part.section;
    let flat = s.shape != Shape::Round;
    let r = if flat { super::ends::FLAT } else { s.width * 0.5 };
    if feature.tabs.is_some() {
        return Err("Remove the tabs from the mark.".into());
    }
    // TL276. One continuous mark. The overall length selects a single
    // speed level, including spans on either side of a shared point.
    let paths = tube::mark_paths(s, feature)?;
    // TL470. A wrapped stroke can use a different CAM point gauge.
    // This reading describes the drawing, never engraving depth.
    let wrapped = !flat && matches!(feature.on, tube::On::Around(_)) && feature.kind.closed();
    let half = matches!(&feature.kind, tube::Kind::Mark { heights, .. } if heights.half_gauge);
    let speed = tech.level(paths.iter().flat_map(|span| span.windows(2)).map(tube::path_length).sum());
    let mut faces = Vec::with_capacity(paths.len());
    for path in paths {
        let mut points = Vec::with_capacity(path.len());
        for q in path {
            let mut p = q.p;
            p[0] = part.length - p[0];
            let gauge = if wrapped {
                s.wall * (p[1].hypot(p[2]) / r) * if half { 0.5 } else { 1. }
            } else {
                s.wall
            };
            let mut pt = point(p, q.tool, q.normal, gauge, r);
            if !flat {
                pt.tilt_sr = pt.tilt;
            }
            points.push(pt);
        }
        faces.push(CamFace {
            kind: face::CUT,
            sensor: true,
            flat,
            r_min: r,
            r_max: r,
            r_mid: r,
            speed,
            points,
            ..Default::default()
        });
    }
    if wrapped {
        super::front::wrapped_mark(&mut faces, r);
    }
    let gas = if tech.marking_row == 29 { "2" } else { "1" };
    Ok(CamContour { kind: geo::MARK, velo: speed, faces, options: vec![(3, gas.into())], ..Default::default() })
}

/// TU126. The nominal path stays on the drawing. For a closed
/// opening the controller request follows the waste side. Reflecting
/// drawing X reverses the traversal. Tabbed restarts are unpaired.
fn opening_side(f: &Feature) -> &'static str {
    if let tube::Kind::Contour { points } = &f.kind {
        let a = points[0];
        let area = points
            .windows(2)
            .map(|e| (e[0][0] - a[0]) * (e[1][1] - a[1]) - (e[0][1] - a[1]) * (e[1][0] - a[0]))
            .sum::<f64>();
        if area < 0. {
            return "1";
        }
    }
    "2"
}

fn finish(
    cam: &TubeCam,
    c: &mut CamContour,
    planes: Option<tube::precision::FlatReadings>,
    mut survey: Option<&mut tube::readings::Survey<'_>>,
) -> Result<(), String> {
    // TU278. A turn may now represent only a fraction of the original
    // face. Recompute all limits from the finished numbered points.
    c.cone_max = 0.;
    c.cone_sr_max = 0.;
    c.xz_min = f64::INFINITY;
    c.xz_max = f64::NEG_INFINITY;
    c.yz_min = f64::INFINITY;
    c.yz_max = f64::NEG_INFINITY;
    c.len = 0.0;
    c.xmin = f64::INFINITY;
    c.xmax = f64::NEG_INFINITY;
    c.b3_const = true;
    let last = c.faces.len().checked_sub(1).ok_or("The cut has no faces.")?;
    let mut resume = false;
    for (i, f) in c.faces.iter_mut().enumerate() {
        if f.points.len() < 2 {
            return Err("A cut face needs at least two points.".into());
        }
        if i == last {
            f.points.last_mut().unwrap().laser = 2;
        }
        // TL209, TU281. The separate start and first numbered point
        // agree even on a direct restart after a tab. They represent
        // one switch request.
        f.points[0].laser = u8::from(i == 0 || resume);
        let mut surveyed = survey.is_some() && f.kind == face::CUT;
        if !surveyed {
            super::front::estimate(&mut f.points);
        } else if let Some(edge) = survey.as_deref_mut()
            && edge.chamfer_only()
        {
            // TU756. Keep all rounding and travel identical to a plain
            // drawing, even on the other leg of a channel.
            let chord = edge.chamfer_chord(f)?;
            super::front::estimate_with_chord(&mut f.points, chord);
            surveyed = false;
        }
        // TL217, TU132. Match the position precision of a CAM
        // exchange before distances, bounds and final rounding.
        let size = f.points.len();
        let mut previous = None;
        for (point_number, q) in f.points.iter_mut().enumerate() {
            // Keep tab boundaries exactly on the nominal path (TU51).
            if c.joints == [0, 0] {
                q.p = if let Some(flat) = planes {
                    flat.round_point([cam.dim_x, cam.dim_y], q.p)
                } else {
                    q.p.map(tube::precision::metric)
                };
            }
            // TU499. Adjust positions only. Recalculate the direction,
            // thickness and angles on the new shape before posting.
            let drawn = q.p;
            if surveyed
                && let Some(edge) = survey.as_deref_mut()
                && let Some((p, axis, wall)) = edge.contact(point_number, size, q.p, q.n, q.v)?
            {
                let switch = q.laser;
                // TU510. A round box bend uses the same radial
                // direction for the tool and the outer surface.
                let rounded = cam.corner_r > 0.;
                let front = q.front;
                *q = point(p, axis, if rounded { axis } else { q.n }, wall, q.radius);
                if rounded {
                    q.front = front;
                }
                q.laser = switch;
            }
            if surveyed {
                if let Some(last) = previous {
                    tube::readings::check_span(last, (drawn, q.p))?;
                }
                previous = Some((drawn, q.p));
            }
            // TL367, TU479. Keep full precision through drawing and
            // projection. The setup consumes metric CAM directions.
            if cam.section == 1 {
                q.v = q.v.map(tube::precision::metric);
                q.n = q.n.map(tube::precision::metric);
            }
            // TU829. A skewed plane can swing the tool off the
            // radius on round stock too. Keep both tilt readings.
            if cam.section != 1
                || (c.kind == geo::TRIM && (q.ang_xz.abs() > 1e-10 || q.ang_yz.abs() > 1e-10))
            {
                q.tilt_sr = cam.reference_angle(q).ok_or(
                    "Cannot find the reference direction at this contact. Check the section dimensions and bend.",
                )?;
            }
        }
        if surveyed {
            super::front::estimate(&mut f.points);
        }
        f.start = f.points[0].clone();
        resume = f.kind == face::JOINT;
        f.len = f.points.windows(2).map(|p| distance(p[0].p, p[1].p)).sum();
        f.xmin = f64::INFINITY;
        f.xmax = f64::NEG_INFINITY;
        f.b3_const = true;
        f.cone_max = 0.;
        f.cone_sr_max = 0.;
        f.xz_min = f.start.ang_xz;
        f.xz_max = f.start.ang_xz;
        f.yz_min = f.start.ang_yz;
        f.yz_max = f.start.ang_yz;
        for p in &f.points {
            if !p.p.into_iter().chain(p.v).chain(p.n).all(f64::is_finite) || p.v[1].hypot(p.v[2]) < 1e-8 {
                return Err("A tool direction is undefined. Check bevel and mitre angles.".into());
            }
            f.xmin = f.xmin.min(p.p[0]);
            f.xmax = f.xmax.max(p.p[0]);
            f.xz_max = f.xz_max.max(p.ang_xz);
            f.xz_min = f.xz_min.min(p.ang_xz);
            f.yz_max = f.yz_max.max(p.ang_yz);
            f.yz_min = f.yz_min.min(p.ang_yz);
            f.cone_max = f.cone_max.max(p.tilt);
            f.cone_sr_max = f.cone_sr_max.max(p.tilt_sr);
            f.b3_const &= distance(p.v, f.start.v) < 1e-9;
        }
        c.b3_const &= f.b3_const;
        c.len += f.len;
        c.xmin = c.xmin.min(f.xmin);
        c.xmax = c.xmax.max(f.xmax);
        c.xz_max = c.xz_max.max(f.xz_max);
        c.xz_min = c.xz_min.min(f.xz_min);
        c.yz_max = c.yz_max.max(f.yz_max);
        c.yz_min = c.yz_min.min(f.yz_min);
        c.cone_max = c.cone_max.max(f.cone_max);
        c.cone_sr_max = c.cone_sr_max.max(f.cone_sr_max);
    }
    c.xmin_geo = c.xmin;
    c.xmax_geo = c.xmax;
    Ok(())
}

pub(super) fn make(
    part: &TubePart,
    omit_start: bool,
    profile: &Profile,
    grade: &str,
    budget: &mut usize,
) -> Result<(TubeCam, Vec<Cut>), String> {
    let mut cam = stock(&part.section, part.length, &profile.software, grade)?;
    if let Some(data) = part.flat_readings {
        data.apply(&part.section, &mut cam.envelope)?;
    }
    cam.cad_inch = part.cad_inch;
    let tech = profile.choices.resolve(part.section.wall, grade)?;
    profile.tools.apply(&mut cam, tech.requested.nozzle, tech.requested.extension)?;
    // Check stock and target before allocating a sampled end path.
    let target = profile.machine.target(&cam)?;
    let mode = tech.requested.rapid_cut;
    if mode != crate::lt8::rapid::Mode::Auto {
        if mode != crate::lt8::rapid::Mode::Off && !crate::lt8::rapid::available(&profile.machine, &target) {
            return Err("This LT8 target does not enable rapid cutting. Use rapid_cut=off or choose a target with a tilting head and rapid cutting enabled.".into());
        }
        cam.part_options.push((56, mode.code().to_string()));
    }
    cam.end_right = if omit_start {
        3
    } else if part.ends[0].is_square() {
        1
    } else {
        2
    };
    cam.end_left = if part.ends[1].is_square() { 1 } else { 2 };
    cam.part_kind = crate::engine::tubebench::endcheck::inferred(cam.end_right, cam.end_left);
    let mut cuts = Vec::new();
    let mut previous = None;
    for i in usize::from(omit_start)..part.features.len() + 2 {
        let mut survey =
            if i == 0 || i > part.features.len() { tube::readings::Survey::for_end(part, i > 0)? } else { None };
        let (label, mut contour) = if i == 0 {
            ("Start".into(), end(part, &cam, profile, false)?)
        } else if i > part.features.len() {
            ("Separation".into(), end(part, &cam, profile, true)?)
        } else {
            let f = &part.features[i - 1];
            let mut c = feature(part, f, tech)?;
            if tech.requested.controller_kerf && c.kind == geo::CLOSED && f.tabs.is_none() {
                c.options.extend([(10, opening_side(f).into()), (15, "2".into())]);
            }
            (f.label(), c)
        };
        // TU840. On a tilted cut the bearing surface changes along the
        // path, even within a flat next to a rolled toe. Measure each
        // cutting point again after the final split.
        if matches!(contour.kind, geo::OPEN_EDGE | geo::TRIM)
            && contour.faces.iter().flat_map(|f| &f.points).any(|q| q.v[0].abs() > 1e-9)
        {
            let inside = part.section.inside();
            for q in contour.faces.iter_mut().filter(|f| f.is_cut()).flat_map(|f| &mut f.points) {
                if q.v[0].abs() > 1e-9
                    && let Some((w, _)) = part.section.end_exit(&inside, q.p, q.v)
                {
                    q.wall = w;
                }
            }
        }
        let points = contour.faces.iter().map(|f| f.points.len() + 1).sum();
        *budget = budget
            .checked_sub(points)
            .ok_or("This LT8 review exceeds the point limit. Review fewer designs or reduce sampling density.")?;
        finish(&cam, &mut contour, part.flat_readings, survey.as_mut())?;
        if survey.is_some() && cam.section == 1 && part.ends[usize::from(i > 0)].profile.is_some() {
            super::front::round_end(&mut contour.faces, cam.dim_x * 0.5);
        }
        if contour.xmin < -1e-6 || contour.xmax > part.length + 1e-6 {
            return Err("A cut falls outside the part. Check the end angles and lead positions.".into());
        }
        let open = contour.kind == geo::OPEN_EDGE;
        let sampling = if open {
            let mut q = tubecam::sample_on_cut(&contour).ok_or("No height sample on the open section.")?;
            q.tilt_sr = cam.reference_angle(&q).ok_or("No section reference for the height sample.")?;
            // TU314. No cutting direction on this approach.
            q.front = Some(0.);
            vec![q]
        } else {
            vec![]
        };
        let first = &contour.faces[0];
        cuts.push(Cut {
            standard_joints: contour.joints[0],
            optional_joints: contour.joints[1],
            label,
            marking: contour.kind == geo::MARK,
            open: open || contour.kind == geo::OPEN,
            minimum_x: contour.xmin,
            maximum_x: contour.xmax,
            points,
            height_sample: sampling.first().map(|p| p.p),
            max_tilt: contour.xz_min.abs().max(contour.xz_max.abs()),
            lead: contour.faces.iter().take_while(|f| f.is_lead_in()).map(|f| f.len).sum(),
            speed_level: contour.velo,
            end_readings: survey.map(tube::readings::Survey::result).transpose()?,
            finish_plan: i
                .checked_sub(1)
                .and_then(|k| part.features.get(k))
                .filter(|f| tube::ClosingSpans::supports(f))
                .map(tube::ClosingSpans::plan),
        });
        cam.rapids.push(CamRapid {
            kind: if previous.is_none() { 0 } else { 20 },
            start: previous,
            end: Some(first.start.clone()),
            sampling,
        });
        previous = contour.faces.last().and_then(|f| f.points.last()).cloned();
        if cam.contours.is_empty() {
            cam.xz_min = contour.xz_min;
            cam.xz_max = contour.xz_max;
            cam.yz_min = contour.yz_min;
            cam.yz_max = contour.yz_max;
        } else {
            cam.xz_min = cam.xz_min.min(contour.xz_min);
            cam.xz_max = cam.xz_max.max(contour.xz_max);
            cam.yz_min = cam.yz_min.min(contour.yz_min);
            cam.yz_max = cam.yz_max.max(contour.yz_max);
        }
        cam.cone_max = cam.cone_max.max(contour.cone_max);
        cam.cone_sr_max = cam.cone_sr_max.max(contour.cone_sr_max);
        cam.contours.push(contour);
    }
    cam.rapids.push(CamRapid { kind: 99, start: previous, ..Default::default() });
    // TU201. The stock check above still uses the full drawing length.
    cam.update_bounds();
    Ok((cam, cuts))
}

#[cfg(test)]
mod flat_tests;
#[cfg(test)]
mod projected_tests;
