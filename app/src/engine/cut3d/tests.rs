use super::*;
use crate::engine::bevel::{self, Wider};
use crate::engine::planmemo::PlanMemo;
use crate::engine::render::{run_scene, RunView};
use crate::jobfile::JobFile;
use crate::nest::{oriented, Shape};

/// A waterjet whose head tilts, with a 1 mm wide cut.
fn waterjet() {
    crate::ct1::set_thread_active(Some(crate::ct1::MachineTech { head_tilt: 59.0, cutter_radius: Some(0.5), ..Default::default() }));
}

fn part(name: &str, shape: Shape, w: f64, h: f64, color: usize) -> Part {
    Part { name: name.into(), shape, w, h, qty: 1, rotate: true, color, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }
}

fn put(parts: &[Part], i: usize, x: f64, y: f64) -> Placed {
    Placed { x, y, ..oriented(&parts[i], i, 0.0, false) }
}

/// 20 mm plate on the waterjet: a square beveled all round and wider on top,
/// a plate with a countersunk hole, and a disc cut straight.
fn job() -> JobFile {
    waterjet();
    let mut parts = vec![part("DEMO-001", Shape::Rectangle, 160.0, 120.0, 0), part("DEMO-002", Shape::PlateHole, 240.0, 200.0, 4), part("DEMO-003", Shape::Disc, 110.0, 110.0, 1)];
    bevel::set(&mut parts[0], 0, None, 30.0, Wider::Top).unwrap();
    bevel::set(&mut parts[1], 0, None, 30.0, Wider::Top).unwrap();
    let sheet = vec![put(&parts, 0, 40.0, 40.0), put(&parts, 1, 260.0, 40.0), put(&parts, 2, 510.0, 60.0)];
    let spec = SheetSpec { w: 660.0, h: 270.0, margin: 10.0, gap: 5.0, thickness: 20.0, machine: MachineKind::Waterjet, ..Default::default() };
    JobFile { program_version: None, format: crate::jobfile::FORMAT.into(), version: crate::jobfile::VERSION, name: "DEMO".into(), week: String::new(), parts, spec, sheets: vec![sheet], formats: vec![], held: Default::default(), cut_lines: vec![], method: String::new(), manual_cuts: vec![], stale: false, booked: false, erp: None, saved: None, library: None, library_parts: Default::default(), repeats: Default::default(), material_name: String::new(), review: None, tube_parts: vec![], bar_plan: None, zoned: None }
}


/// The run worked out: its plan, its steps and the model.
fn run(j: &JobFile) -> (std::sync::Arc<SheetPlan>, Vec<Op>, Model) {
    let plan = PlanMemo::default().plan_of(j, 0);
    assert!(plan.bevel_issues.is_empty(), "{:?}", plan.bevel_issues);
    let names: Vec<String> = j.sheets[0].iter().map(|p| j.parts[p.part].name.clone()).collect();
    let ops = crate::sheetsim::ops(&plan, &names);
    let m = Model::of(&plan, &ops, &j.sheets[0], &j.parts, &j.format(0), &j.spec_at(0));
    (plan, ops, m)
}

fn off(q: P, ring: &[P]) -> f64 {
    (0..ring.len()).map(|k| crate::nest::seg_dist(q, ring[k], ring[(k + 1) % ring.len()])).fold(f64::MAX, f64::min)
}

fn view(lift: bool) -> View {
    View { cam: camera(ISO.0, ISO.1), zoom: 2.0, lift, glass: false, night: false }
}

#[test]
fn it_plays_the_flat_simulations_steps_in_the_same_time() {
    // SM5: the same moment shows the same step, with the head at the same
    // place but for the half cut the control moves it over.
    let j = job();
    let (_, ops, m) = run(&j);
    let total: f64 = ops.iter().map(|o| o.secs).sum();
    assert!((m.total() - total).abs() < 1e-6);
    for k in 0..=500 {
        let t = total * f64::from(k) / 500.0;
        let (i, p, _) = crate::sheetsim::head_at(&ops, t).unwrap();
        let now = m.at(t).unwrap();
        assert_eq!(now.op, i, "at {t}");
        // Round a corner the jet's own path is longer than the edge's.
        assert!(dist(now.jet.at, p) < 3.0 * m.kerf, "at {t}: {:?} for {p:?} in {}", now.jet.at, ops[i].label);
    }
}

#[test]
fn the_head_pierces_upright_and_is_up_with_the_jet_off_at_the_end() {
    // SM6, SM7.
    let (_, _, m) = run(&job());
    for i in (0..m.kinds.len()).filter(|&i| m.kinds[i] == OpKind::Pierce) {
        assert_eq!(m.at(m.starts[i]).unwrap().jet.tilt(), 0.0);
    }
    let end = m.at(m.total()).unwrap();
    assert_eq!((end.raised, end.jet.tilt()), (RAISED, 0.0));
    let jet = |t: f64| picture(&m, t, &view(true)).iter().filter(|d| matches!(d, Draw::Dot { .. })).count();
    assert_eq!(jet(m.total()), 0);
    assert!(jet(m.total() - 0.1) > 0);
}

#[test]
fn the_jet_comes_out_on_the_bevels_bottom_edge() {
    // SM6: half a cut off the drawn edge on top, half a cut off the bevel's
    // own edge at the bottom, on an outside and in a hole.
    let j = job();
    let (plan, ops, m) = run(&j);
    let mut seen = [0, 0];
    for (i, o) in ops.iter().enumerate().filter(|(_, o)| o.kind == OpKind::Cut) {
        let k = o.contour.unwrap();
        let c = &plan.contours[k];
        let Some(tilt) = &c.tilt else {
            assert!(m.tracks[i].iter().all(|x| x.1.lean == [0.0, 0.0]), "{} is cut upright", o.label);
            continue;
        };
        let round = m.slots[k].round();
        let (_, from, _, _) = m.slots[k].runs[0];
        for q in 0..200 {
            let at = round * (f64::from(q) + 0.5) / 200.0;
            // Away from the corners, where the head swings from edge to edge.
            if c.points.iter().any(|&p| !c.inner && dist(p, crate::cnc::Along::new(&c.points).at(at)) < 25.0) {
                continue;
            }
            let jet = track_at(&m.tracks[i], from + at);
            let low = jet.point(-m.thickness);
            let (top, bottom) = (off(jet.at, &c.points), off([low[0], low[1]], &tilt.bottom));
            assert!((top - 0.5).abs() < 0.02 && (bottom - 0.5).abs() < 0.12, "{} at {at}: {top} on top, {bottom} below", o.label);
            assert!((jet.tilt() - 30.0).abs() < 1.5, "{}", jet.tilt());
            seen[usize::from(c.inner)] += 1;
        }
    }
    assert!(seen[0] > 50 && seen[1] > 100, "{seen:?}");
    // The head stands upright to pierce, and leans on the way in (BEV7).
    let i = ops.iter().position(|o| o.kind == OpKind::Cut && plan.contours[o.contour.unwrap()].tilt.is_some()).unwrap();
    assert_eq!(m.tracks[i][0].1.tilt(), 0.0);
}

#[test]
fn a_corner_between_two_bevels_is_cut_along_the_line_they_meet_in() {
    // Two 30° edges square to each other: 30° along each, so steeper across.
    let t = track(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]], Some(&[[30.0; 2], [30.0; 2]]), 0.0, 20.0);
    let r = 30f64.to_radians().tan();
    let at = |d: f64| track_at(&t, d);
    assert!(dist(at(50.0).lean, [0.0, r]) < 1e-9 && dist(at(150.0).lean, [-r, 0.0]) < 1e-9);
    assert!(dist(at(100.0).lean, [-r, r]) < 1e-9, "{:?}", at(100.0));
    assert!((at(100.0).tilt() - (r * 2f64.sqrt()).atan().to_degrees()).abs() < 1e-9);
    // It swings within the last 20 mm.
    assert!(dist(at(80.0).lean, [0.0, r]) < 1e-9 && at(90.0).lean[0] < -0.1);
    // Upright edges stay upright.
    assert!(track(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], None, 0.5, 20.0).iter().all(|x| x.1.lean == [0.0, 0.0]));
}

#[test]
fn a_slot_opens_behind_the_head_and_the_part_is_free_when_it_closes() {
    let j = job();
    let (plan, ops, m) = run(&j);
    let mut free = 0;
    for (i, o) in ops.iter().enumerate().filter(|(_, o)| o.kind == OpKind::Cut) {
        let k = o.contour.unwrap();
        let s = &m.slots[k];
        let open = |t: f64| {
            let now = m.at(t).unwrap();
            s.cut(now.op, now.gone).iter().map(|c| c.1 - c.0).sum::<f64>()
        };
        let (a, b) = (m.starts[i], m.starts[i + 1]);
        assert_eq!(open(a), 0.0, "{} before it starts", o.label);
        let half = open((a + b) / 2.0);
        assert!(half > 0.2 * s.round() && half < 0.8 * s.round(), "{}: {half} of {}", o.label, s.round());
        assert!((open(b) - s.round()).abs() < 1e-3 && s.uncut(&s.cut(i + 1, 0.0)).is_empty(), "{}", o.label);
        // Nothing holds these parts: each is free as its outside closes.
        assert_eq!(m.parts_free(b - 1e-6), free);
        free += usize::from(!plan.contours[k].inner);
        assert_eq!(m.parts_free(b), free);
    }
    assert_eq!(free, 3);
}

#[test]
fn free_parts_are_lifted_and_one_with_micro_joints_stays() {
    let mut j = job();
    j.parts[2].tech = Some(crate::nest::PartTech { micro_joints: 3, joint_width: 1.0, ..crate::cnc::auto_tech() });
    let (plan, _, m) = run(&j);
    let end = m.total();
    let part = |no: usize| 1 + plan.contours.iter().position(|c| !c.inner && c.part_no == no).unwrap();
    let up = |no: usize, lift: bool| m.lifted(&m.pieces[part(no)], end, lift);
    // Also the last one, free only as the run ends.
    assert!(up(1, true) >= 1.8 * m.thickness && up(1, true) == up(2, true));
    assert_eq!((up(3, true), up(1, false)), (0.0, 0.0));
    assert_eq!(m.parts_free(end), 2);
    // Lifted ones are painted with their edges, after the plate.
    let areas = |lift: bool| picture(&m, end, &view(lift)).iter().filter(|d| matches!(d, Draw::Area { .. })).count();
    assert_eq!(areas(true), areas(false));
    // A cut-out's scrap has dropped out by the end.
    let before = picture(&m, 0.0, &view(true)).iter().filter(|d| matches!(d, Draw::Area { .. })).count();
    assert_eq!(before - areas(true), plan.contours.iter().filter(|c| c.inner).count());
}

#[test]
fn the_materials_area_is_the_sheet_less_the_cuts() {
    let j = job();
    let (_, _, m) = run(&j);
    let of = |p: &Piece| p.tris.iter().map(|t| ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1])).abs() / 2.0).sum::<f64>();
    let material: f64 = m.pieces.iter().map(of).sum();
    let cuts: f64 = m.slots.iter().map(|s| s.round() * m.kerf).sum();
    assert!((660.0 * 270.0 - material - cuts).abs() < 0.01 * cuts, "{material} and {cuts}");
}

#[test]
fn a_point_of_the_plate_is_found_again_on_the_picture() {
    for (yaw, pitch) in [ISO, TOP, FRONT, SIDE, (200.0, 3.0)] {
        let cam = camera(yaw, pitch);
        assert!(cam.pitch >= LOWEST);
        let q = on_plate(&cam, flat(&cam, [123.0, 45.0]));
        assert!(dist(q, [123.0, 45.0]) < 1e-6, "{q:?}");
    }
}

#[test]
fn a_sheet_with_nothing_on_it_has_no_run() {
    let mut j = job();
    j.sheets = vec![vec![]];
    let v = RunView { at: None, turn: 0.0, above: 40.0, across: None, lift: true, glass: false };
    assert!(run_scene(&j, 0, 600, v, &PlanMemo::default()).err().unwrap().contains("nothing to cut"));
}

/// The colour seen at `q` on the picture, the head left out.
fn seen(picture: &[Draw], q: [f64; 2]) -> Option<Rgba> {
    let mut out = None;
    for d in picture {
        match d {
            Draw::Area { tris, rgba, .. } if tris.iter().any(|t| point_in_poly(t, q)) => out = Some(*rgba),
            Draw::Faces(list) => out = list.iter().rev().find(|f| point_in_poly(&f.0, q)).map(|f| f.1).or(out),
            _ => {}
        }
    }
    out
}

#[test]
fn no_cut_shows_through_the_sheets_own_sides() {
    // Low, from the front left: the first part's beveled wall is behind the
    // sheet's front side, near one end of it.
    let j = job();
    let (_, _, m) = run(&j);
    for yaw in [40.0, -40.0, 0.0, 220.0] {
        let v = View { cam: camera(yaw, 12.0), zoom: 3.0, lift: false, glass: false, night: false };
        let p = picture(&m, m.total(), &v);
        let eye = Eye::new(&v.cam);
        for y in [0.0, 270.0] {
            let n = [0.0, if y == 0.0 { -1.0 } else { 1.0 }, 0.0];
            if dot(n, eye.e) <= 0.0 {
                continue;
            }
            for k in 1..66 {
                let q = eye.flat([f64::from(k) * 10.0 + 0.3, y, -6.0]);
                assert_eq!(seen(&p, q), Some(rgba(paint(m.kind, false).wall, eye.lit(n), 255)), "yaw {yaw}, x {}", k * 10);
            }
        }
    }
}
