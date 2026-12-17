use super::*;
use crate::engine::{
    tube::{EndStep, Face},
    tubecam::geo,
    tubelt8,
};

fn step(s: &Section, around: f64, width: f64, depth: f64) -> EndStep {
    let mut f = EndStep { kind: StepKind::Tongue, face: Face::Top, across: 0., width, depth };
    f.set_around(s, around);
    f
}

fn example() -> TubePart {
    let s = Section::new(Shape::Round, 50., None, 2., None).unwrap();
    let mut p = TubePart::new("Demo", 1, "Demo", s, 300., 1).unwrap();
    for i in 0..2 {
        let mut end = EndCut::default();
        end.set_step(&p.section, 0, Some(step(&p.section, 0., 9.3, 6.))).unwrap();
        end.set_step(&p.section, 1, Some(step(&p.section, 169., 17., 6.))).unwrap();
        // The two earlier stops straddle the shoulder. The later pair
        // belongs to the entry after a quarter-millimetre shift.
        end.start_at_mm = Some(if i == 0 { p.section.perimeter() - 0.25 } else { 0. });
        p.set_end(i > 0, end).unwrap();
    }
    p
}

fn recorded(p: &TubePart, right: bool) -> CamContour {
    let rim = Rim::new(&p.section, p.length, right, &p.ends[usize::from(right)]).unwrap();
    let left = if right { vec![5.0008, 1.0004] } else { vec![5.2505, 5.0003, 1.2503, 1.0006] };
    let stations: Vec<_> = left.iter().map(|d| rim.length - d).collect();
    let mut faces = Vec::new();
    for v in rim.divided(&stations) {
        let choice = v.id().map(|i| Grid { reverse: i % 2 == 1, divide_end: i == 1 });
        let points = rim.sample(v, choice).unwrap();
        let mut f = face_on(face::CUT, true, Some(rim.r), points, 3);
        f.start = f.points[0].clone();
        faces.push(f);
    }
    CamContour { kind: geo::TRIM, faces, ..Default::default() }
}

fn read(p: &TubePart, right: bool, g: &CamContour) -> Option<std::sync::Arc<tube::readings::Edge>> {
    tube::readings::Edge::recover(&p.section, p.length, right, &p.ends[usize::from(right)], g).unwrap()
}

pub(in crate::engine) fn demo() -> (TubePart, crate::engine::tubecam::TubeCam) {
    let mut p = example();
    for j in 0..2 {
        let g = recorded(&p, j > 0);
        p.end_readings[j] = read(&p, j > 0, &g);
    }
    assert_eq!(p.end_reading_counts(), [5, 3]);
    let cam = tubelt8::paths::make(&p, false, &tubelt8::tests::profile(), "FE", &mut 250000).unwrap().0;
    (p, cam)
}

#[test]
fn the_round_end_starts_and_finishes_on_one_guide_and_keeps_both_pairs() {
    let (p, cam) = demo();
    let shown = returns(&p.section, p.length, &p.ends, &p.end_readings);
    for (i, values) in shown.iter().enumerate() {
        let left = if i == 0 { vec![5.2505, 5.0003, 1.2503, 1.0006] } else { vec![5.0008, 1.0004] };
        assert_eq!(left.len(), values.len());
        for (d, m) in left.iter().zip(values) {
            assert!((m.before_entry_mm - d).abs() < 1e-8);
            assert_eq!(m.on_shoulder, *d > 4.9);
            assert!(m.description().contains("before entry"));
        }
        let source = recorded(&p, i > 0);
        let actual = &cam.contours[i];
        assert_eq!(actual.faces.len(), source.faces.len());
        let mut turn = 0.;
        for (a, b) in actual.faces.iter().zip(&source.faces) {
            assert_eq!(a.points.len(), b.points.len());
            for (q, k) in a.points.iter().zip(&b.points) {
                assert!(distance(q.p, k.p) < 1e-8 && distance(q.n, k.n) < 1e-8);
                assert!((q.front.unwrap() - k.front.unwrap()).abs() < 1e-8);
            }
            for w in a.points.windows(2) {
                let (v, u) = (w[0].v, w[1].v);
                let d = (u[1] * v[2] - u[2] * v[1]).atan2(v[1] * u[1] + v[2] * u[2]);
                assert!(d.abs() < 5.001_f64.to_radians());
                turn += d;
            }
        }
        assert!((turn - if i == 1 { -TAU } else { TAU }).abs() < 1e-8);
    }
    let bytes = serde_json::to_vec(&p).unwrap();
    let mut q: TubePart = serde_json::from_slice(&bytes).unwrap();
    q.check_end_readings().unwrap();
    q.ends[0].steps[0].as_mut().unwrap().width += 0.01;
    assert!(q.check_end_readings().is_err());
}

#[test]
fn the_closing_pairs_need_every_shoulder_both_surfaces_and_their_fronts() {
    let p = example();
    let a = recorded(&p, false);
    assert!(read(&p, false, &a).is_some());
    assert!(read(&p, true, &a).is_none());
    for case in 0..13 {
        let mut g = a.clone();
        match case {
            0 => g.faces[0].points[1].n[1] += 0.001,
            1 => g.faces[0].points[1].v[2] += 0.001,
            2 => g.faces[0].points[1].front = Some(12.),
            3 => g.faces[1].points[1].wall += 0.001,
            4 => g.joints = [1, 0],
            5 => g.faces[1].start.p[0] += 0.01,
            6 => g.faces[2].points.reverse(),
            7 => {
                g.faces.pop();
            }
            8 => g.faces[0].flat = true,
            9 => g.faces[0].sensor = false,
            10 => g.faces[0].points[1].p[1] = f64::NAN,
            11 => g.faces[0].kind = face::JOINT,
            _ => {
                g.faces[2].points.remove(1);
            }
        }
        assert!(read(&p, false, &g).is_none(), "{case}");
    }
}

#[test]
fn nominal_shoulders_hold_both_skins_the_lap_and_the_seam() {
    for diameter in [12., 38., 120., 280.] {
        let r = diameter * 0.5;
        let s = Section::new(Shape::Round, diameter, None, 1.5, None).unwrap();
        for count in 1..=4 {
            for kind in [StepKind::Tongue, StepKind::Notch] {
                let mut p = TubePart::new("Demo", 1, "Demo", s.clone(), 300., 1).unwrap();
                let mut end = EndCut::default();
                for j in 0..count {
                    let mut f = step(
                        &p.section,
                        1. + j as f64 * 360. / count as f64,
                        0.35 * s.perimeter() / count as f64,
                        4. + 0.37 * j as f64,
                    );
                    f.kind = kind;
                    end.set_step(&s, j, Some(f)).unwrap();
                }
                p.set_ends([end.clone(), end]).unwrap();
                for right in [false, true] {
                    let list = prepare(&p, right, 3).unwrap();
                    let mut turn = 0.;
                    let mut prev = list.last().unwrap().points.last().unwrap();
                    for f in &list {
                        assert!(distance(prev.p, f.points[0].p) < EPS);
                        for q in &f.points[1..] {
                            let (a, b) = (prev.p, q.p);
                            assert!(distance(a, b) <= 10.000001);
                            let mid = (a[1] + b[1]).hypot(a[2] + b[2]) * 0.5;
                            assert!(r - mid <= tube::TOL + EPS);
                            assert!((b[1].hypot(b[2]) - r).abs() < EPS && q.n == q.v);
                            assert!((q.wall - s.wall).abs() < EPS);
                            let change = (b[1] * a[2] - b[2] * a[1]).atan2(a[1] * b[1] + a[2] * b[2]);
                            turn += change;
                            assert!((if right { -change } else { change }) >= -1e-10);
                            prev = q;
                        }
                    }
                    assert!((turn - if right { -TAU } else { TAU }).abs() < EPS);
                }
            }
        }
    }
}
