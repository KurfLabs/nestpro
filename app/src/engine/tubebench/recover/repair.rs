//! TL228, TU165–168. A second drawing proposal, never a relaxed
//! score for the original. Only a complete, normal, round end can
//! qualify. Position edits refer to the untouched product contacts.
use super::{
    CamContour, CamPoint, Drawing, EndCut, FIT, Input, PathFit, Section, Shape, Status, distance, face, fit, geo,
    nesting, study,
};
use crate::engine::tube::{self, EndAdjustment, EndRepair};
use serde::Serialize;

mod posted;
pub(super) use posted::Draft;

const RADIUS: f64 = 0.010;
const WALL: f64 = 0.020;
const BRIDGE: f64 = 0.080;
const RETRACE: f64 = 0.001;
// These are small local repairs. Bound both the extra work and the
// amount of history attached to any one imported drawing.
const MAX_CHANGES: usize = 64;
const MAX_CONTACTS: usize = 4096;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Proposal {
    pub changes: Vec<EndRepair>,
    pub fit: Status,
    pub study: study::Study,
}

pub(in crate::engine::tubebench) fn eligible(input: &Input<'_>, strict: &Status) -> bool {
    !strict.available
        && input.cam.section == 1
        && input.cam.frame_check.matches()
        && strict.paths.iter().any(|p| p.reason.is_some())
        && !strict.paths.iter().any(|p| p.reason.is_some() && !matches!(p.role, "start" | "separation"))
}

pub(in crate::engine::tubebench) fn propose(
    input: &Input<'_>,
    check: &nesting::Check,
    trace: &[crate::lt8::trace::Cut],
) -> (Option<Proposal>, Option<Drawing>) {
    let proposed = attempt(input, check, trace);
    // TU861. A posted lap that fails the whole drawing comparison
    // must not hide an independently valid conventional proposal.
    if !trace.is_empty() && proposed.1.is_none() {
        let fallback = attempt(input, check, &[]);
        if fallback.1.is_some() {
            return fallback;
        }
    }
    proposed
}

fn attempt(
    input: &Input<'_>,
    check: &nesting::Check,
    trace: &[crate::lt8::trace::Cut],
) -> (Option<Proposal>, Option<Drawing>) {
    let mut draft = Draft { trace, changes: vec![] };
    let mut paths: Vec<PathFit> = vec![];
    let fit = super::recover(input, check, &mut paths, Some(&mut draft));
    let changes = draft.changes;
    let (status, drawing) = match fit {
        Ok((d, comparison)) if !changes.is_empty() => (
            Status { paths, available: true, features: d.features.len(), comparison: Some(comparison), reason: None },
            Some(d),
        ),
        Ok(_) => return (None, None),
        Err(reason) => (Status { paths, reason: Some(reason), ..Default::default() }, None),
    };
    (Some(Proposal { changes, fit: status, study: Default::default() }), drawing)
}

fn where_at(s: &Section, q: &CamPoint, x: f64) -> [f64; 2] {
    [tube::profile::station(s, [q.p[1], q.p[2]]), (x - q.p[0]).abs()]
}

pub(super) fn end(
    s: &Section,
    g: &CamContour,
    x: f64,
    cut: usize,
    changes: &mut Vec<EndRepair>,
) -> Result<EndCut, String> {
    if s.shape != Shape::Round || g.kind != geo::TRIM {
        return Err("Only a shaped round end can be repaired.".into());
    }
    // Preserve the ordinary beam, direction, joint and face-order
    // tests. Do not treat the closing seam as a missing span.
    let points = super::product_with_gap(g, BRIDGE)?;
    if points.len() > MAX_CONTACTS || distance(points[0].p, points.last().unwrap().p) > FIT {
        return Err("Use the original path. A repair needs a closed lap with at most 4096 product contacts.".into());
    }
    let mut log = vec![];
    let mut record = |i: usize, kind: EndAdjustment, amount_mm: f64, to: Option<&CamPoint>| -> Result<(), String> {
        if log.len() + changes.len() >= MAX_CHANGES {
            return Err("More than 64 local corrections are needed. Obtain a revised drawing.".into());
        }
        log.push(EndRepair {
            cut,
            point: i + 1,
            kind,
            amount_mm,
            program_line: None,
            prepared_point: None,
            at_mm: where_at(s, points[i], x),
            to_mm: to.map(|p| where_at(s, p, x)),
        });
        Ok(())
    };
    let mut count = 0;
    for f in g.faces.iter().filter(|f| f.kind == face::CUT) {
        if f.points.first().is_none_or(|q| q.p != f.start.p || q.n != f.start.n || q.v != f.start.v) {
            return Err("The start of the product face is missing or inconsistent.".into());
        }
        if count > 0 {
            let gap = distance(points[count - 1].p, f.start.p);
            if gap > FIT {
                record(count - 1, EndAdjustment::Bridge, gap, Some(&f.start))?;
            }
        }
        count += f.points.len();
    }
    let radius = s.width / 2.;
    let mut adjusted = Vec::with_capacity(points.len());
    for (i, &q) in points.iter().enumerate() {
        let mut copy = q.clone();
        let r = q.p[1].hypot(q.p[2]);
        let offset = (r - radius).abs();
        let wall = (q.wall - s.wall).abs();
        if r <= 0. || !offset.is_finite() || !wall.is_finite() || offset > RADIUS || wall > WALL || q.wall <= 0. {
            return Err(format!("Contact {} exceeds the limits of 0.010 mm on radius and 0.020 mm on wall.", i + 1));
        }
        if offset > FIT {
            record(i, EndAdjustment::Radius, offset, None)?;
            copy.p[1] *= radius / r;
            copy.p[2] *= radius / r;
        }
        if wall > FIT {
            record(i, EndAdjustment::Wall, wall, None)?;
            copy.wall = s.wall;
        }
        // Check even a contact that might turn out to be a retrace.
        // Removing a duplicate must never hide a tilt or bad normal.
        fit::checked_station(s, &copy, i)?;
        adjusted.push(copy);
    }
    let full = adjusted.iter().collect::<Vec<_>>();
    let result = match fit::measured(s, &full, x) {
        Ok(e) => e,
        Err(original) => {
            // A short return at unchanged depth can make a following
            // incline cross the previous edge. Keep the returned point
            // where that incline starts. Never smooth a real step.
            let mut kept = Vec::with_capacity(full.len());
            for (i, &q) in full.iter().enumerate() {
                if i > 0 && i + 1 < full.len() && retraces(s, full[i - 1], q, full[i + 1]) {
                    record(i, EndAdjustment::Retrace, distance(q.p, full[i + 1].p), Some(full[i + 1]))?;
                } else {
                    kept.push(q);
                }
            }
            if full.len() == kept.len() {
                return Err(original);
            }
            fit::measured(s, &kept, x)?
        }
    };
    if log.is_empty() {
        return Err("No local repair applies to this end.".into());
    }
    log.sort_by_key(|c| c.point);
    changes.extend(log);
    Ok(result)
}

fn retraces(s: &Section, a: &CamPoint, b: &CamPoint, c: &CamPoint) -> bool {
    if (a.p[0] - b.p[0]).abs() > 1e-8 || (c.p[0] - b.p[0]).abs() > 1e-8 || distance(b.p, c.p) > RETRACE {
        return false;
    }
    let turn = s.perimeter();
    let station = |q: &CamPoint| tube::profile::station(s, [q.p[1], q.p[2]]);
    let u = station(b);
    let offset = |q| (station(q) - u + turn / 2.).rem_euclid(turn) - turn / 2.;
    let (prev, next) = (offset(a), offset(c));
    prev * next > 0. && prev.abs() > next.abs() && next.abs() <= RETRACE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubecam::CamFace;

    fn section() -> Section {
        Section::new(Shape::Round, 50., None, 2., None).unwrap()
    }

    fn point(s: &Section, u: f64, d: f64) -> CamPoint {
        let q = tube::profile::at(s, u, u);
        CamPoint { p: [d, q.outside[1], q.outside[2]], n: q.normal, v: q.tool, wall: s.wall, ..Default::default() }
    }

    fn segment(s: &Section, list: &[[f64; 2]]) -> CamFace {
        let points: Vec<_> = list.iter().map(|&[u, d]| point(s, u, d)).collect();
        CamFace { kind: face::CUT, start: points[0].clone(), points, ..Default::default() }
    }

    fn sample(gap: f64) -> CamContour {
        let s = section();
        let faces = vec![
            segment(&s, &[[0., 0.], [15., 0.], [21., 3.], [40., 3.]]),
            segment(&s, &[[40. + gap, 3.], [55., 3.], [81., 0.], [120., 0.], [s.perimeter(), 0.]]),
        ];
        CamContour { kind: geo::TRIM, faces, ..Default::default() }
    }

    #[test]
    fn a_small_missing_span_is_explicit_and_never_hides_a_stop_or_tilt() {
        let s = section();
        let g = sample(0.07);
        assert!(super::super::end(&s, &g, 0., true).is_err());
        let mut log = vec![];
        let proposal = end(&s, &g, 0., 2, &mut log).unwrap();
        assert!(proposal.profile.is_some());
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].point, 4);
        assert_eq!(log[0].kind, EndAdjustment::Bridge);
        assert!((log[0].amount_mm - 0.07).abs() < 1e-6);
        assert!((log[0].to_mm.unwrap()[0] - 40.07).abs() < 1e-7);
        for bad in 0..12 {
            let mut g = sample(0.07);
            match bad {
                0 => g.faces[0].points.last_mut().unwrap().laser = 2,
                1 => g.faces[1].points[1].n[1] *= -1.,
                2 => g.faces[1].points[1].v[0] = 0.001,
                3 => g.faces[1].points[1].wall += 0.03,
                4 => g.faces[1].points[1].p[1] *= 1.01,
                5 => g.faces[1].points.pop().map(|_| ()).unwrap(),
                6 => g.faces[1].start.p[0] += 0.001,
                7 => g.joints = [1, 0],
                8 => g.trims_missing = 1,
                9 => g = sample(0.081),
                10 => g.kind = geo::CLOSED,
                _ => g.half_bevel = true,
            }
            let mut log = vec![];
            assert!(end(&s, &g, 0., 2, &mut log).is_err(), "{bad}");
            assert!(log.is_empty());
        }
        let flat = Section::new(Shape::Square, 50., None, 2., None).unwrap();
        assert!(end(&flat, &g, 0., 2, &mut vec![]).is_err());
    }

    #[test]
    fn round_adjustments_check_actual_wall_and_do_not_mutate_contacts() {
        let s = section();
        let mut g = sample(0.);
        g.faces[0].points[1].p[1] *= 1.00032;
        g.faces[0].points[1].p[2] *= 1.00032;
        g.faces[1].points[1].wall += 0.016;
        let before = g.faces[0].points[1].p;
        let mut log = vec![];
        end(&s, &g, 0., 1, &mut log).unwrap();
        assert_eq!(g.faces[0].points[1].p, before);
        assert_eq!(g.faces[1].points[1].wall, s.wall + 0.016);
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].kind, EndAdjustment::Radius);
        assert_eq!(log[1].kind, EndAdjustment::Wall);
        assert!(log[0].description().contains("0.008000"));
        assert!(log[1].description().contains("0.016000"));
    }

    #[test]
    fn a_retrace_must_revisit_the_same_flat_edge_without_an_axial_step() {
        let s = section();
        let mut g = sample(0.);
        let trial =
            |delta: f64, depth: f64| segment(&s, &[[0., 0.], [15., 0.], [15. - delta, depth], [21., 3.], [40., 3.]]);
        g.faces[0] = trial(0.0009, 0.);
        let mut log = vec![];
        end(&s, &g, 0., 1, &mut log).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].kind, EndAdjustment::Retrace);
        assert_eq!(log[0].point, 2);
        assert!((log[0].amount_mm - 0.0009).abs() < 1e-8);
        g.faces[0].points[1].n[1] *= -1.;
        assert!(end(&s, &g, 0., 1, &mut vec![]).is_err());
        for (delta, depth) in [(0.0011, 0.), (0.0009, 0.001), (-0.0009, 0.)] {
            let f = trial(delta, depth);
            let q = &f.points;
            assert!(!retraces(&s, &q[0], &q[1], &q[2]));
            g.faces[0] = f;
            assert!(end(&s, &g, 0., 1, &mut vec![]).is_err());
        }
    }
}
