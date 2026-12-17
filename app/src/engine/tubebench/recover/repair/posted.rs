//! TL489–490, TU859–863. A face boundary may have a verified move
//! to the next start. Reconstruct that lap on a proposed copy. Keep
//! the input untouched, including every superseded measurement.
use super::{
    BRIDGE, CamContour, CamPoint, EndAdjustment, EndCut, EndRepair, FIT, MAX_CHANGES, MAX_CONTACTS, Section, Shape,
    WALL, distance, face, fit, geo, tube, where_at,
};
use crate::lt8::trace;
use std::sync::Arc;

pub(in crate::engine::tubebench::recover) struct Draft<'a> {
    pub trace: &'a [trace::Cut],
    pub changes: Vec<EndRepair>,
}

// TU860. Only a single unconditional coordinate on the earlier
// face can justify replacing that face's last contact.
fn move_line(cut: &trace::Cut, pt: &trace::Point) -> Option<usize> {
    let link = pt.output.as_deref()?;
    let [span] = link.spans.as_slice() else { return None };
    let [cmd] = span.commands.as_slice() else { return None };
    if link.status != "Move"
        || span.conditional
        || span.cycles != 0
        || cmd.name != "Move"
        || cmd.condition.is_some()
        || cmd.position_mm != pt.position_mm
        || cmd.tool != pt.tool
        || span.program_lines != [cmd.line; 2]
        || cmd.line < cut.program_lines[0]
        || cmd.line > cut.program_lines[1]
    {
        return None;
    }
    Some(cmd.line)
}

fn contact(point: &CamPoint, p: &trace::Point) -> bool {
    point.p == p.position_mm && point.v == p.tool && point.n == p.normal && point.laser == p.laser_switch && !p.joined
}

type Restored = (EndCut, Arc<tube::readings::Edge>);

impl Draft<'_> {
    pub(in crate::engine::tubebench::recover) fn posted(
        &mut self,
        s: &Section,
        g: &CamContour,
        length: f64,
        right: bool,
        cut: usize,
    ) -> Option<Restored> {
        let path = self.trace.get(cut.checked_sub(1)?)?;
        if s.shape != Shape::Round
            || g.kind != geo::TRIM
            || path.number != cut
            || path.cam_kerf_applied
            || path.faces.len() < g.faces.len()
            || g.faces.iter().zip(&path.faces).any(|(f, saved)| f.kind != saved.code)
            || path.faces[g.faces.len()..].iter().any(|f| f.code != face::EXIT_ALONG)
            || g.faces.iter().map(|f| f.points.len()).sum::<usize>() > MAX_CONTACTS
        {
            return None;
        }
        let points = super::super::product_with_gap(g, BRIDGE).ok()?;
        if distance(points.first()?.p, points.last()?.p) > 0.000005 {
            return None;
        }
        let x = if right { 0. } else { length };
        let mut log = Vec::new();
        let mut count = 0;
        let mut h = g.clone();
        let mut prepared = 0;
        let mut span = 0;
        let mut gauges = Vec::new();
        for (i, f) in h.faces.iter_mut().enumerate() {
            let saved = &path.faces[i];
            if saved.path.len() != saved.point_count || saved.point_count > path.points.saturating_sub(prepared) {
                return None;
            }
            prepared += saved.point_count;
            if f.kind != face::CUT {
                continue;
            }
            let start = f.points.first()?;
            if f.flat
                || !f.sensor
                || f.points.len() < 2
                || saved.code != face::CUT
                || !saved.tracking
                || saved.path.len() != f.points.len() + 1
                || !contact(&f.start, &saved.path[0])
                || !contact(start, &saved.path[0])
                || start.wall != f.start.wall
            {
                return None;
            }
            span += 1;
            let gauge = tube::readings::gauge::Gauge::fit(s, span, f, saved);
            gauges.extend(gauge);
            let last = f.points.len() - 1;
            for (k, (q, p)) in f.points.iter_mut().zip(&saved.path[1..]).enumerate() {
                count += 1;
                if p.joined || p.laser_switch != q.laser || q.laser != 0 && count > 1 && count < points.len() {
                    return None;
                }
                let raw = &points[count - 1];
                let mut change = |kind, amount_mm, to_mm, program_line| {
                    log.push(EndRepair {
                        cut,
                        point: count,
                        kind,
                        amount_mm,
                        at_mm: where_at(s, raw, x),
                        to_mm,
                        program_line,
                        prepared_point: program_line.map(|_| prepared),
                    });
                };
                // TU861. Check the superseded contact before considering
                // its replacement. Record the wall decision separately.
                let r = q.p[1].hypot(q.p[2]);
                let axial = [0., q.p[1] / r, q.p[2] / r];
                let wall = s.wall * r / s.corner_radius();
                let delta = (q.wall - wall).abs();
                if !r.is_finite()
                    || r <= 0.
                    || (r - s.corner_radius()).abs() > 0.001
                    || !(distance(q.n, axial) < 1e-7 && distance(q.v, axial) < 1e-7)
                    || !delta.is_finite()
                    || q.wall <= 0.
                    || delta > WALL
                {
                    return None;
                }
                if delta > FIT {
                    let kind = if gauge.is_some() { EndAdjustment::MeasuredGauge } else { EndAdjustment::Wall };
                    change(kind, delta, None, None);
                    q.wall = wall;
                    if k == 0 {
                        f.start.wall = wall;
                    }
                }
                if let Some(before) = &p.before_join {
                    let next = g.faces.get(i + 1)?;
                    let gap = distance(q.p, next.start.p);
                    if k != last
                        || next.kind != face::CUT
                        || q.laser != 0
                        || next.start.laser != 0
                        || before.position_mm != q.p
                        || before.normal != q.n
                        || before.tool != q.v
                        || (before.gap_mm - gap).abs() > 1e-9
                        || !(0.0..=BRIDGE).contains(&gap)
                        || !contact(&next.start, p)
                    {
                        return None;
                    }
                    let line = move_line(path, p)?;
                    change(EndAdjustment::PostedJoin, gap, Some(where_at(s, &next.start, x)), Some(line));
                    q.p = p.position_mm;
                    q.n = p.normal;
                    q.v = p.tool;
                    q.wall = s.wall * q.p[1].hypot(q.p[2]) / s.corner_radius();
                } else if !contact(q, p) {
                    return None;
                }
            }
            if self.changes.len() + log.len() > MAX_CHANGES {
                return None;
            }
        }
        let vertices = tube::readings::chords::survey(s, &h)?;
        let mut end = fit::chord_lap(s, &vertices, x).ok()?;
        let [_, y, z] = vertices.first()?.p;
        let u = tube::profile::station(s, [y, z]);
        if u.min(s.perimeter() - u) > 1e-6 {
            end.start_at_mm = Some(u);
        }
        let mut readings = tube::readings::chords::measure(s, length, right, &end, &h).ok()??;
        if !gauges.is_empty() {
            Arc::make_mut(&mut readings).attach_gauges(s, length, right, &end, gauges).ok()?;
        }
        self.changes.extend(log);
        Some((end, readings))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubebench::{self, fixture, input::Input};

    #[test]
    fn only_a_verified_main_with_its_companions_earns_a_posted_join() {
        for id in ["", "1.7.0.0", "1.10.0.0", "0.2.0.0"] {
            let b = fixture::round_join(0.012);
            let b = if id.is_empty() {
                b
            } else {
                fixture::with_outputs(b, |items| {
                    let v = &mut items.iter_mut().find(|(k, _)| k == id).unwrap().1;
                    if id == "0.2.0.0" {
                        *v = "<index/>".into();
                    } else {
                        v.push_str("\r\n;changed");
                    }
                })
            };
            let r = tubebench::review(&b, None).unwrap();
            assert!(!r.verification.verified(), "{id}");
            assert!(!r.verification.cases.contains("posted-join"));
            let changes = &r.verification.repair.as_ref().unwrap().changes;
            assert_eq!(changes.len(), 1);
            assert_eq!(changes[0].kind, EndAdjustment::Bridge);
            assert_eq!(changes[0].program_line, None);
            assert_eq!(changes[0].prepared_point, None);
        }
        let b = fixture::with_outputs(fixture::round_join(0.081), |_| {});
        let r = tubebench::review(&b, None).unwrap();
        assert!(r.verification.verified());
        assert!(!r.verification.cases.contains("posted-join"));
        assert!(r.repair_drawing.is_none());
    }

    #[test]
    fn a_posted_join_needs_a_single_unguarded_move_at_the_next_contact() {
        let b = fixture::with_outputs(fixture::round_join(0.012), |_| {});
        let mut r = tubebench::review_paths(&b, None, true).unwrap();
        let s = r.section.as_ref().unwrap();
        let input = Input::read(&b, None).unwrap();
        let first = &input.cam.contours[0];
        let accepts = |trace: &[trace::Cut], g: &CamContour| {
            let mut d = Draft { trace, changes: vec![] };
            let ok = d.posted(s, g, 300., false, 1).is_some();
            assert_eq!(ok, !d.changes.is_empty());
            ok
        };
        assert!(accepts(&r.trace, first));
        for change in 0..5 {
            let mut g = first.clone();
            let last = g.faces[0].points.last_mut().unwrap();
            match change {
                0 => last.laser = 2,
                1 => last.wall += 0.03,
                2 => last.v[0] += 0.001,
                3 => g.faces[1].sensor = false,
                _ => g.faces[0].start.p[0] += 0.001,
            }
            assert!(!accepts(&r.trace, &g));
        }
        for mark in 0..4 {
            let span = &mut r.trace[0].faces[0].path[91].output.as_mut().unwrap().spans[0];
            span.conditional = mark == 0;
            span.cycles = usize::from(mark == 1);
            if mark == 2 {
                span.commands[0].position_mm[0] += 0.01
            }
            if mark == 3 {
                span.commands.clear();
            }
            assert!(!accepts(&r.trace, first));
        }
    }
}
