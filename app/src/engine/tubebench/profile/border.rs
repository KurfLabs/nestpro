//! TL196. Rebuild the two display borders in their stored order. A cap
//! closes each free toe. There is no second closed loop on open stock.
use super::{DRAWING, Node, TubeCam, delta, field, index, near, number, point};
type Yz = [f64; 2];

#[derive(Debug, PartialEq)]
pub(super) enum Edge {
    Line(Yz, Yz),
    Arc { centre: Yz, axis: Yz, radius: f64, sweep: f64 },
}
use Edge::{Arc, Line};

fn outside(cam: &TubeCam, d: f64) -> Result<Vec<Edge>, String> {
    let w = cam.dim_x * 0.5;
    let h = cam.dim_y * 0.5;
    let (x, z) = (w - d, h - d);
    let r = (cam.corner_r - d).max(0.);
    let (u, v) = (x - r, z - r);
    let mut edges = Vec::new();
    let bend = |centre, axis, sweep| Arc { centre, axis, radius: r, sweep };
    let sign = if matches!(cam.section, 67 | 68) { -1. } else { 1. };
    match cam.section {
        1 => edges.push(Arc { centre: [0., 0.], axis: [0., 1.], radius: x, sweep: -360. }),
        // TL473, TU825. The same two semicircle centres on both skins.
        4 => {
            let a = w - h;
            if a <= 0. || z <= 0. {
                return Err("Check flat oval width, height and wall.".into());
            }
            edges.push(Line([-a, z], [a, z]));
            edges.push(Arc { centre: [a, 0.], axis: [0., 1.], radius: z, sweep: -180. });
            edges.push(Line([a, -z], [-a, -z]));
            edges.push(Arc { centre: [-a, 0.], axis: [0., -1.], radius: z, sweep: -180. });
        }
        2 | 3 => {
            edges.push(Line([-u, z], [u, z]));
            if r > 0. {
                edges.push(bend([u, v], [0., 1.], -90.));
            }
            edges.push(Line([x, v], [x, -v]));
            if r > 0. {
                edges.push(bend([u, -v], [1., 0.], -90.));
            }
            edges.push(Line([u, -z], [-u, -z]));
            if r > 0. {
                edges.push(bend([-u, -v], [0., -1.], -90.));
            }
            edges.push(Line([-x, -v], [-x, v]));
            if r > 0. {
                edges.push(bend([-u, v], [-1., 0.], -90.));
            }
        }
        9..=11 | 67 | 68 => {
            let side = matches!(cam.section, 11 | 68);
            let up = cam.section == 10;
            let left = -sign * x;
            if side {
                edges.push(Line([sign * w, z], [-sign * u, z]));
                if r > 0. {
                    edges.push(bend([-sign * u, v], [0., 1.], sign * 90.));
                }
            }
            edges.push(Line([left, if side { v } else { h }], [left, -v]));
            if r > 0. {
                edges.push(bend([-sign * u, -v], [-sign, 0.], sign * 90.));
            }
            edges.push(Line([-sign * u, -z], [if up { u } else { sign * w }, -z]));
            if up {
                if r > 0. {
                    edges.push(bend([u, -v], [0., -1.], 90.));
                }
                edges.push(Line([x, -v], [x, h]));
            }
        }
        _ => return Err("Cannot reconstruct the borders of this section.".into()),
    }
    Ok(edges)
}

pub(super) fn borders(cam: &TubeCam) -> Result<[Vec<Edge>; 2], String> {
    let mut front = outside(cam, 0.)?;
    let mut back = outside(cam, cam.wall)?;
    if matches!(cam.section, 9..=11 | 67 | 68) {
        // The return is traversed in reverse order. Individual records
        // still store each line or arc in its original direction.
        let (Some(Line(start, _)), Some(Line(_, end)), Some(Line(a, _)), Some(Line(_, b))) =
            (front.first(), front.last(), back.first(), back.last())
        else {
            return Err("An open display outline must start and end on flats.".into());
        };
        let first = Line(*start, *a);
        let last = Line(*end, *b);
        front.push(last);
        front.extend(back.drain(..).rev());
        front.push(first);
    }
    Ok([front, back])
}

fn check(n: &Node, e: &Edge) -> Result<(), String> {
    let vector = |name, expected, eps| -> Result<(), String> {
        if delta(point(field(n, name)?)?, expected) > eps {
            Err(format!("The border {name} disagrees with the drawing."))
        } else {
            Ok(())
        }
    };
    let yz = |name, p: &Yz| vector(name, [0., p[0], p[1]], DRAWING);
    match e {
        Line(a, b) if n.tag == "line" && n.kids.len() == 2 => {
            yz("pt1", a)?;
            yz("pt2", b)
        }
        Arc { centre, axis, radius, sweep } if n.tag == "arc" && n.kids.len() == 5 => {
            vector("norm", [1., 0., 0.], 1e-9)?;
            yz("cent", centre)?;
            vector("axis", [0., axis[0], axis[1]], 1e-9)?;
            near(number(n, "rad")?, *radius, DRAWING, "arc radius")?;
            near(number(n, "ang")?, *sweep, 1e-9, "arc sweep")
        }
        _ => Err("Expected a different line or arc.".into()),
    }
}

pub(super) fn compare(root: &Node, cam: &TubeCam) -> Result<usize, String> {
    let saved: Vec<_> = root.children("border").collect();
    if saved.len() != 2 {
        return Err("The profile needs two border records.".into());
    }
    let mut count = 0;
    for (i, (n, expected)) in saved.into_iter().zip(borders(cam)?).enumerate() {
        if index(n, "id")? != i + 1 || n.kids.len() != expected.len() {
            return Err(format!("Stock border {} should contain {} elements.", i + 1, expected.len()));
        }
        for (j, (element, edge)) in n.kids.iter().zip(&expected).enumerate() {
            check(element, edge).map_err(|e| format!("Border {}, element {}. {e}", i + 1, j + 1))?;
            count += 1;
        }
    }
    Ok(count)
}

#[test]
fn both_channel_caps_join_the_outer_and_return_edges_without_bridging_the_gap() {
    // TL196. Only the outside bend and wall determine the simplified inset.
    for (section, first, last) in [
        (10, Line([-36., 21.], [-33., 21.]), Line([36., 21.], [33., 21.])),
        (11, Line([36., 21.], [36., 18.]), Line([36., -21.], [36., -18.])),
        (68, Line([-36., 21.], [-36., 18.]), Line([-36., -21.], [-36., -18.])),
    ] {
        for (r, outer, inner) in [(0., 3, 3), (2., 5, 3), (3., 5, 3), (5., 5, 5)] {
            let cam = TubeCam {
                section,
                dim_x: 72.,
                dim_y: 42.,
                wall: 3.,
                corner_r: r,
                corner_r1: 2.,
                corner_r2: 5.,
                ..Default::default()
            };
            let [outline, void] = borders(&cam).unwrap();
            assert!(void.is_empty());
            assert_eq!(outline.len(), outer + inner + 2);
            assert_eq!(outline[outer], last);
            assert_eq!(outline[outline.len() - 1], first);
            if inner == 5 {
                assert!(matches!(outline[outer+2],Arc{radius,..} if radius==2.));
                assert!(matches!(outline[outer+4],Arc{radius,..} if radius==2.));
            }
        }
    }
}
