//! TL230, TU180–182. Recover two distances to closure and, for a
//! circle, the orientation of the diameter joining the arcs. Never
//! transfer the original point list or its subdivision counts.
use super::{CamContour, FIT, Feature, Kind, On, Serialize, TubePart, V3, distance, face};
use crate::engine::tube::{ClosingSpans, Section, entry::Edge, surface::Span};

#[derive(Clone, Debug, Default, Serialize)]
pub struct Finishes {
    pub openings: usize,
    pub projected_openings: usize,
    pub contour_openings: usize,
    pub wrapped_openings: usize,
    pub measured: Vec<Measured>,
    pub skipped: Vec<usize>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Measured {
    pub feature: usize,
    pub cut: usize,
    #[serde(flatten)]
    pub spans: ClosingSpans,
}

impl Finishes {
    pub(super) fn collect(&mut self, s: &Section, g: &CamContour, f: &Feature, number: usize, cut: usize, length: f64) {
        if !ClosingSpans::supports(f) {
            return;
        }
        self.openings += 1;
        self.projected_openings += usize::from(matches!(f.on, On::Projected(_)));
        self.contour_openings += usize::from(f.kind.contour());
        self.wrapped_openings += usize::from(matches!(f.on, On::Around(_)) && !f.kind.contour());
        if let Some(spans) = unique(s, g, f, length) {
            self.measured.push(Measured { feature: number, cut, spans });
        } else {
            self.skipped.push(number);
        }
    }

    pub(super) fn apply(&self, p: &mut TubePart) -> Result<(), String> {
        if self.measured.is_empty() {
            return Err("No unambiguous finishing spans on eligible openings. Copy with finishes=false and set the closing distances in the job.".into());
        }
        for m in &self.measured {
            let k = m.feature - 1;
            let mut f = p.features.get(k).ok_or("A measured finish has no matching opening.")?.clone();
            f.finish = Some(m.spans.clone());
            p.change_feature(k, f)?;
        }
        Ok(())
    }
}

/// TU297. Try the two ordinary diameter joins first. An oblique
/// orientation must be supported by both joins, including a join at
/// the entry. Never turn a series of samples into extra drawing arcs.
fn unique(s: &Section, g: &CamContour, f: &Feature, length: f64) -> Option<ClosingSpans> {
    if f.kind.contour() {
        return super::windows::finish(s, g, f, length);
    }
    if matches!(f.on, On::Around(_)) {
        return crate::engine::tubelt8::wrapped::recover(s, f, g, length);
    }
    let try_fit = |join_along, arc_joins_deg| {
        measure(s, g, f, length, ClosingSpans { join_along, arc_joins_deg, ..Default::default() })
    };
    let across = try_fit(false, None);
    if !matches!(f.kind, Kind::Hole { .. }) {
        return across.or_else(|| slot_runs(s, g, f, length));
    }
    match (across, try_fit(true, None)) {
        (Some(v), None) | (None, Some(v)) => return Some(v),
        (Some(_), Some(_)) => return None,
        _ => {}
    }
    let On::Projected(a) = f.on else { return None };
    let (sn, c) = a.to_radians().sin_cos();
    let starts: Vec<_> = g
        .faces
        .iter()
        .filter(|p| p.kind == face::CUT)
        .take(8)
        .enumerate()
        .map(|(i, p)| {
            if i == 0 {
                return f.entry_angle.unwrap_or(0.).rem_euclid(360.);
            }
            let [x, y, z] = p.start.p;
            (y * c + z * sn - f.across).atan2(length - x - f.along).to_degrees().rem_euclid(360.)
        })
        .collect();
    if !(4..=7).contains(&starts.len()) {
        return None;
    }
    let mut result = None;
    for (i, &a) in starts.iter().enumerate() {
        for &b in &starts[i + 1..] {
            if ((a - b).abs() - 180.).abs() > 1. {
                continue;
            }
            if let Some(fitted) = try_fit(false, Some([a, b])) {
                if result.is_some() {
                    return None;
                }
                result = Some(fitted);
            }
        }
    }
    result
}

fn measure(s: &Section, g: &CamContour, f: &Feature, length: f64, mut spans: ClosingSpans) -> Option<ClosingSpans> {
    let mut design = f.clone();
    design.finish = Some(spans.clone());
    let edges = Span::outline(&design, Some(s.width / 2.)).ok()?;
    let extended = spans.accepts_stops(f.on, &f.kind);
    let crosses = Span::crosses_zero(&design, &edges);
    let faces = edges.len() - usize::from(crosses);
    let max = faces + if extended { 4 } else { 2 };
    let cuts: Vec<_> = g.faces.iter().filter(|f| f.kind == face::CUT).take(max + 1).collect();
    if !(faces + 2..=max).contains(&cuts.len()) {
        return None;
    }
    let axis = match f.on {
        On::Face(side) => side.across(),
        On::Projected(a) => {
            let (sn, c) = a.to_radians().sin_cos();
            [0., c, sn]
        }
        On::Around(_) => return None,
    };
    let uv = |q: V3| [length - q[0] - f.along, q[1] * axis[1] + q[2] * axis[2] - f.across];
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) <= FIT;
    let start = cuts.first()?.start.p;
    if !near(uv(start), edges.first()?.edge.sample(0.)) {
        return None;
    }
    let perimeter = edges.iter().map(|e| e.length).sum::<f64>();
    let (mut index, mut station, mut previous) = (0, 0., 0.);
    if crosses {
        // TU705. Require the station inside the first span. A near
        // endpoint alone is not evidence of continuous travel.
        let pts = &cuts.first()?.points;
        let zero = edges[0].edge.sample(1.);
        let on_axis = |q: V3| {
            let [x, y] = uv(q);
            (x - zero[0]).hypot(y - zero[1]) < 1e-6
        };
        if pts.len() < 3 || pts[1..pts.len() - 1].iter().filter(|q| on_axis(q.p)).count() != 1 {
            return None;
        }
        station = edges[0].length;
        index = 1;
    }
    let mut extra = Vec::with_capacity(2);
    let mut projection = crate::engine::tubelt8::slot_projection::Evidence::start(s, f, &edges, start);
    for (i, cut) in cuts.iter().enumerate() {
        let a = cut.start.p;
        let end = cut.points.last()?.p;
        if distance(a, cut.points.first()?.p) > FIT || distance(end, cuts[(i + 1) % cuts.len()].start.p) > FIT {
            return None;
        }
        let span = edges.get(index)?;
        let edge = span.edge;
        if let Some(fit) = &mut projection
            && !fit.accept(f, edges[0].edge, edge, cut, length)
        {
            projection = None;
        }
        let xy = uv(end);
        let here = if near(xy, edge.sample(1.)) {
            station += span.length;
            index += 1;
            station
        } else {
            let circular = matches!(f.on, On::Face(_)) && matches!(f.kind, Kind::Hole { .. } | Kind::Slot { .. });
            let fraction = on_edge(edge, xy, circular);
            if !(0.0..1.0).contains(&fraction) || !near(xy, edge.sample(fraction)) {
                return None;
            }
            let pos = station + span.distance(fraction);
            extra.push(perimeter - pos);
            pos
        };
        if here <= previous + 1e-8 {
            return None;
        }
        previous = here;
    }
    let &[begin, ref between @ .., last] = extra.as_slice() else { return None };
    if between.len() > 2 {
        return None;
    }
    // TL302. Retain the ordered breaks between the measured
    // begin and last stations. An extra can lie close to the last.
    for (i, &d) in between.iter().enumerate() {
        spans.intermediate_mm[i] = Some(d);
    }
    if index != edges.len() || (begin - 5.).abs() > 0.025 || (last - 1.).abs() > 0.025 {
        return None;
    }
    // TU196. Remove arithmetic noise at nominal boundaries only.
    spans.begin_mm = if (begin - 5.).abs() < 1e-8 { 5. } else { begin };
    spans.last_mm = if (last - 1.).abs() < 1e-8 { 1. } else { last };
    spans.projection_reading = projection.and_then(|v| v.reading());
    design.finish = Some(spans.clone());
    spans.check(&design, s).ok()?;
    spans.rectangle_reading = crate::engine::tubelt8::rectangles::recover(&design, &spans, &edges, &cuts);
    spans.arc_spacing = crate::engine::tubelt8::pitch::recover(s, &design, &edges, &cuts, length);
    Some(spans)
}

// TL389, TU554–556. Infer a symmetric run only from four distinct
// matching joins. A partial straight, an inserted closing point or
// the position of a lead by itself is insufficient.
fn slot_runs(s: &Section, g: &CamContour, f: &Feature, length: f64) -> Option<ClosingSpans> {
    use crate::engine::tube::slot::Slot;
    let On::Face(side) = f.on else { return None };
    let nominal = Slot::new(f, 0.).ok()?;
    let Kind::Slot { length: size, width, .. } = f.kind else { return None };
    let half = (size - width) * 0.5;
    let axis = side.across();
    let uv = |[x, y, z]: V3| [length - x - f.along, y * axis[1] + z * axis[2] - f.across];
    let near = |a: [f64; 2], b: [f64; 2], eps: f64| (a[0] - b[0]).hypot(a[1] - b[1]) <= eps;
    let cuts: Vec<_> = g.faces.iter().filter(|v| v.kind == face::CUT).take(8).collect();
    if !(6..=7).contains(&cuts.len()) {
        return None;
    }
    let starts: Vec<_> = cuts.iter().map(|c| uv(c.start.p)).collect();
    let corners: Vec<_> = starts.iter().map(|&p| nominal.local(p)).collect();
    let tol = 1e-6;
    let mut found: Option<f64> = None;
    for &[x, y] in &corners {
        if x <= 0. || (y - nominal.radius).abs() > tol || half - x <= tol {
            continue;
        }
        if ![1., -1.]
            .into_iter()
            .all(|a| [1., -1.].into_iter().all(|b| corners.iter().any(|&q| near(q, [a * x, b * nominal.radius], tol))))
        {
            continue;
        }
        let run = half - x;
        if let Some(d) = found
            && (run - d).abs() > tol
        {
            return None;
        }
        found = Some(run);
    }
    let cap_run_mm = found?;
    let nominal = Slot::new(f, cap_run_mm).ok()?;
    let points = cuts.iter().flat_map(|face| face.points.iter().map(|q| uv(q.p)));
    let cap_reading = nominal.measure(size, points).and_then(|r| Slot::read(f, cap_run_mm, Some(r)).ok().map(|_| r));
    let slot = Slot::read(f, cap_run_mm, cap_reading).ok()?;
    let entry_uv = crate::engine::tube::entry::outline(f).ok()?.first()?.sample(0.);
    if !near(entry_uv, starts[0], FIT) {
        return None;
    }
    let entry = slot.station(entry_uv);
    let groups = slot.sections(entry);
    if groups.len() + 2 != cuts.len() {
        return None;
    }
    let mut idx = 0;
    let mut prev = 0.;
    let mut extra = Vec::with_capacity(2);
    for (k, cut) in cuts.iter().enumerate() {
        if distance(cut.start.p, cut.points.first()?.p) > FIT
            || distance(cut.points.last()?.p, cuts[(k + 1) % cuts.len()].start.p) > FIT
        {
            return None;
        }
        let q = uv(cut.points.last()?.p);
        let end = groups.get(idx)?.1;
        let at = if near(q, slot.at(entry + end), tol) {
            idx += 1;
            end
        } else {
            let at = (slot.station(q) - entry).rem_euclid(slot.length());
            if at >= end - tol || !near(q, slot.at(entry + at), FIT) {
                return None;
            }
            extra.push(slot.length() - at);
            at
        };
        if at <= prev + tol {
            return None;
        }
        prev = at;
    }
    let &[begin_mm, last_mm] = extra.as_slice() else { return None };
    if idx != groups.len() || (begin_mm - 5.).abs() > 0.025 || (last_mm - 1.).abs() > 0.025 {
        return None;
    }
    let spans = ClosingSpans { cap_run_mm, cap_reading, begin_mm, last_mm, ..Default::default() };
    spans.check(f, s).ok()?;
    Some(spans)
}

fn on_edge(edge: Edge, [x, y]: [f64; 2], circular: bool) -> f64 {
    match edge {
        Edge::Line(a, b) => {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            ((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy)
        }
        Edge::Arc { centre, from, sweep, .. } => {
            let (dx, dy) = (x - centre[0], y - centre[1]);
            let a = if circular { super::tubelt8::circular::bearing(centre, dx, dy) } else { dy.atan2(dx) };
            (a - from).rem_euclid(std::f64::consts::TAU) / sweep
        }
    }
}

#[test]
fn recover_a_measured_cap_only_when_all_four_joins_are_present() {
    use crate::engine::{
        tube::{Face, Shape, slot::Slot},
        tubecam::{CamFace, CamPoint},
    };
    let section = Section::new(Shape::Channel, 100., Some(60.), 4., None).unwrap();
    let f = Feature {
        along: 125.,
        across: 2.,
        entry_angle: None,
        lead: None,
        tabs: None,
        finish: None,
        kind: Kind::Slot { length: 18., width: 8., angle: 90. },
        on: On::Face(Face::Side),
    };
    let user = ClosingSpans::example_slot();
    let slot = Slot::read(&f, user.cap_run_mm, user.cap_reading).unwrap();
    let entry = slot.station([4., 0.]);
    let point = |s| {
        let [x, y] = slot.at(entry + s);
        CamPoint { p: [300. - f.along - x, -50., f.across + y], ..Default::default() }
    };
    let build = |step_count| {
        let mut cam = CamContour::default();
        for (start, end, cap) in slot.sections(entry) {
            let mut at = start;
            for stop in user.stations().map(|d| slot.length() - d).chain([end]) {
                if stop <= at || stop > end {
                    continue;
                }
                let n = if cap.is_some() { step_count } else { 1 };
                let points = (0..=n).map(|i| point(at + (stop - at) * i as f64 / n as f64)).collect();
                cam.faces.push(CamFace { kind: face::CUT, start: point(at), points, ..Default::default() });
                at = stop;
            }
        }
        cam
    };
    // With a different grid both orientations fit the first cap
    // within the reading tolerance. Keep the joins without a curve.
    let ambiguous = unique(&section, &build(37), &f, 300.).unwrap();
    assert!(ambiguous.cap_reading.is_none());
    assert!((ambiguous.cap_run_mm - user.cap_run_mm).abs() < 1e-8);
    let mut cam = build(32);
    let spans = unique(&section, &cam, &f, 300.).unwrap();
    assert!((spans.cap_run_mm - user.cap_run_mm).abs() < 1e-8);
    assert!((spans.begin_mm - user.begin_mm).abs() < 1e-6);
    assert!((spans.last_mm - user.last_mm).abs() < 1e-6);
    let read = spans.cap_reading.unwrap();
    assert_eq!(read.reverse_grid, [true, false]);
    let pos = spans.contact_points(&f, &section).unwrap();
    let [x, _, z] = point(slot.length() - spans.last_mm).p;
    assert!((pos[1][0] - (300. - f.along - x)).hypot(pos[1][1] + f.across - z) < 1e-6);
    // A small disagreement within the drawing fit keeps the joins
    // and removes the more precise conic.
    let mut changed = cam.clone();
    changed.faces[1].points[4].p[0] += 0.0001;
    assert!(unique(&section, &changed, &f, 300.).unwrap().cap_reading.is_none());
    cam.faces[1].start.p[2] += 0.001;
    assert!(unique(&section, &cam, &f, 300.).is_none());
}

#[test]
fn measure_closing_stations_on_the_outside_of_an_offset_projection() {
    use crate::engine::{
        tube::Shape,
        tubecam::{CamFace, CamPoint},
    };
    use std::f64::consts::{PI, TAU};
    let s = Section::new(Shape::Round, 40., None, 3., None).unwrap();
    let f = Feature {
        kind: Kind::Hole { diameter: 14. },
        on: On::Projected(90.),
        along: 75.,
        across: 3.,
        lead: None,
        entry_angle: None,
        finish: None,
        tabs: None,
    };
    let point = |a: f64| {
        let z = 3. + 7. * a.sin();
        CamPoint { p: [125. - 7. * a.cos(), -(400. - z * z).sqrt(), z], ..Default::default() }
    };
    // Angles from independent quadrature over the cylinder, in radians.
    let angles = [0., PI, TAU - 0.7143438531233193, TAU - 0.14101230697487538, TAU];
    let mut c = CamContour::default();
    for ab in angles.windows(2) {
        c.faces.push(CamFace {
            kind: face::CUT,
            start: point(ab[0]),
            points: vec![point(ab[0]), point(ab[1])],
            ..Default::default()
        });
    }
    let mut result = Finishes::default();
    result.collect(&s, &c, &f, 1, 2, 200.);
    assert_eq!(result.projected_openings, 1);
    let finish = &result.measured[0].spans;
    assert!(finish.join_along);
    assert!((finish.begin_mm - 5.013).abs() < 1e-8);
    assert!((finish.last_mm - 0.995).abs() < 1e-8);
    c.faces[2].start.p[0] += 0.05;
    result.collect(&s, &c, &f, 2, 3, 200.);
    assert_eq!(result.skipped, [2]);

    let custom = [
        0.,
        PI / 4.,
        PI * 1.25,
        TAU - 0.7143438531233193,
        TAU - 0.5840733020247442,
        TAU - 0.42839139191219194,
        TAU - 0.14101230697487538,
        TAU,
    ];
    c.faces = custom
        .windows(2)
        .map(|ab| CamFace {
            kind: face::CUT,
            start: point(ab[0]),
            points: vec![point(ab[0]), point(ab[1])],
            ..Default::default()
        })
        .collect();
    result.collect(&s, &c, &f, 3, 4, 200.);
    let measured = &result.measured[1].spans;
    let [a, b] = measured.arc_joins_deg.unwrap();
    assert!((a - 45.).abs() < 1e-8 && (b - 225.).abs() < 1e-8);
    for (actual, expected) in measured.stations().zip([5.013, 4.1, 3.01, 0.995]) {
        assert!((actual - expected).abs() < 1e-8);
    }
    assert_eq!(measured.stations().count(), 4);
    // Two unrelated drawing breaks cannot be inferred as a diameter.
    c.faces[1].points.last_mut().unwrap().p = point(PI * 1.37).p;
    c.faces[2].start = point(PI * 1.37);
    c.faces[2].points[0] = point(PI * 1.37);
    result.collect(&s, &c, &f, 4, 5, 200.);
    assert_eq!(result.skipped, [2, 4]);
}

#[test]
fn a_projected_slot_needs_both_crowns_and_two_ordered_closing_positions() {
    use crate::engine::{
        tube::Shape,
        tubecam::{CamFace, CamPoint},
    };
    let s = Section::new(Shape::Round, 60., None, 3., None).unwrap();
    let feature = Feature {
        kind: Kind::Slot { length: 22., width: 8., angle: 90. },
        along: 75.,
        across: 0.,
        on: On::Projected(0.),
        tabs: None,
        lead: None,
        entry_angle: Some(0.),
        finish: None,
    };
    let back = |d: f64| -30. * (d / 30.).sin();
    let uv =
        [[4., 0.], [4., 7.], [-4., 7.], [-4., 0.], [-4., -7.], [4., -7.], [4., back(5.01)], [4., back(0.99)], [4., 0.]];
    let point = |[x, y]: [f64; 2]| CamPoint { p: [125. - x, y, (900. - y * y).sqrt()], ..Default::default() };
    let mut c = CamContour::default();
    for pair in uv.windows(2) {
        c.faces.push(CamFace {
            kind: face::CUT,
            start: point(pair[0]),
            points: vec![point(pair[0]), point(pair[1])],
            ..Default::default()
        });
    }
    let spans = unique(&s, &c, &feature, 200.).unwrap();
    assert!((spans.begin_mm - 5.01).abs() < 1e-9 && (spans.last_mm - 0.99).abs() < 1e-9);
    assert!(!spans.join_along && spans.arc_joins_deg.is_none());
    assert_eq!(spans.intermediate_mm, [None, None]);
    c.faces.swap(5, 6);
    assert!(unique(&s, &c, &feature, 200.).is_none());
    c.faces.swap(5, 6);
    c.faces[2].points[1] = point(uv[4]);
    c.faces.remove(3);
    assert!(unique(&s, &c, &feature, 200.).is_none());
}
