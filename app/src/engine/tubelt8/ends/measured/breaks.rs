//! TL427–428, TU679–681. A rounded tip on a flat and a previous
//! finish can leave two independently measured runs on the same
//! surface. Divide a measured profile before resampling its straights.
use super::{CamFace, CamPoint, distance, point};
use crate::engine::tube::readings::Break;

const SAME: f64 = 1e-7;
const MIN: f64 = 0.001;

/// TU679. Recreate a redundant straight division only when the two
/// records agree at a point on this segment. Keep the drawing line.
fn station(a: &CamPoint, b: &CamPoint, r: &Break) -> Option<(f64, CamPoint)> {
    let length = distance(a.p, b.p);
    let along = distance(a.p, r.end);
    if along < MIN || length - along < MIN || distance(r.end, r.start) > SAME {
        return None;
    }
    let p = super::super::lerp(a.p, b.p, along / length);
    if distance(p, r.end) > SAME || distance(p, r.start) > SAME {
        return None;
    }
    Some((along, point(p, a.v, a.n, a.wall, a.radius)))
}

fn emit(f: &CamFace, pts: Vec<CamPoint>, out: &mut Vec<CamFace>) {
    let mut next = f.clone();
    next.points = pts;
    out.push(next);
}

/// TU680. The two sides of a join can be at consecutive vertices
/// rather than at one vertex. Keep their roles. Each position is
/// already present and must have a full run on its own side.
fn split(mut f: CamFace, joins: &[Break], out: &mut Vec<CamFace>) {
    let path = std::mem::take(&mut f.points);
    let mut pts = vec![path[0].clone()];
    for (i, w) in path.windows(2).enumerate() {
        let (a, b) = (&w[0], &w[1]);
        let relevant = || joins.iter().filter(|r| distance(r.normal, a.n) < SAME);
        if i > 0
            && i + 2 < path.len()
            && distance(a.p, b.p) < MIN
            && pts.len() > 1
            && relevant().any(|r| distance(r.end, a.p) < SAME && distance(r.start, b.p) < SAME)
        {
            emit(&f, pts, out);
            pts = vec![b.clone()];
            continue;
        }
        // TL437, TU709. Matching readings at a common vertex can
        // separate two runs within the same rounded shoulder.
        if i > 0
            && pts.len() > 1
            && distance(path[i - 1].p, a.p) >= MIN
            && distance(a.p, b.p) >= MIN
            && relevant().any(|r| distance(r.end, a.p) < SAME && distance(r.start, a.p) < SAME)
        {
            emit(&f, pts, out);
            pts = vec![a.clone()];
        }
        if path.len() == 2 {
            let mut divisions = relevant().filter_map(|j| station(a, b, j)).collect::<Vec<_>>();
            divisions.sort_by(|x, y| x.0.total_cmp(&y.0));
            for (_, q) in divisions {
                if distance(pts.last().unwrap().p, q.p) < MIN {
                    continue;
                }
                pts.push(q.clone());
                emit(&f, pts, out);
                pts = vec![q];
            }
        }
        pts.push(b.clone());
    }
    emit(&f, pts, out);
}

pub(super) fn apply(faces: &mut Vec<CamFace>, joins: &[Break]) {
    if joins.is_empty() {
        return;
    }
    let mut out = Vec::with_capacity(faces.len());
    for f in faces.drain(..) {
        if f.flat { split(f, joins, &mut out) } else { out.push(f) }
    }
    *faces = out;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(x: f64, y: f64) -> CamPoint {
        point([x, y, 18.], [0., 0., 1.], [0., 0., 1.], 3., 1000.)
    }
    fn run(points: Vec<CamPoint>) -> CamFace {
        super::super::super::face_on(crate::engine::tubecam::face::CUT, true, None, points, 2)
    }
    fn join(a: CamPoint, b: CamPoint) -> Break {
        Break { normal: a.n, end: a.p, start: b.p }
    }

    #[test]
    fn an_existing_pair_on_a_curve_retains_both_points_in_order() {
        let a = q(0.000000004, 2.0006);
        let b = q(0., 2.);
        let f = run(vec![q(0.15, 3.), a.clone(), b.clone(), q(0.18, 1.)]);
        let mut faces = vec![f.clone()];
        apply(&mut faces, &[join(b.clone(), a.clone())]);
        assert_eq!(faces.len(), 1);
        apply(&mut faces, &[join(a.clone(), b.clone())]);
        assert_eq!(faces.len(), 2);
        assert_eq!(faces[0].points[1].p, a.p);
        assert_eq!(faces[1].points[0].p, b.p);
        assert!(faces.iter().all(|f| f.points.len() == 2 && f.speed == 2 && f.sensor));
        let mut f = vec![f];
        f[0].flat = false;
        apply(&mut f, &[join(a, b)]);
        assert_eq!(f.len(), 1);
    }

    #[test]
    fn a_supported_vertex_on_a_curve_divides_without_replacing_either_neighbour() {
        let m = q(2., 6.);
        let f = run(vec![q(1., 7.), m.clone(), q(2.001, 5.997), q(2.2, 5.)]);
        let mut faces = vec![f.clone()];
        apply(&mut faces, &[join(m.clone(), q(2.0001, 6.))]);
        assert_eq!(faces.len(), 1);
        apply(&mut faces, &[join(m.clone(), m.clone())]);
        assert_eq!(faces.len(), 2);
        assert_eq!(faces[0].points.len(), 2);
        assert_eq!(faces[1].points.len(), 3);
        assert_eq!(faces[0].points[1].p, m.p);
        assert_eq!(faces[1].points[0].p, m.p);
        assert_eq!(faces[1].points[1].p, f.points[2].p);
    }

    #[test]
    fn shared_stations_split_only_one_flat_in_travel_order() {
        let mut faces = vec![run(vec![q(2., 20.), q(2., -15.)])];
        let at = |y| join(q(2., y), q(2., y));
        let mut other = at(6.);
        other.normal = [0., 1., 0.];
        apply(
            &mut faces,
            &[
                at(1.),
                at(19.9999),
                at(5.),
                at(30.),
                other,
                join(q(2.0001, 8.), q(2.0001, 8.)),
                join(q(2., 9.), q(2., 9.0003)),
            ],
        );
        assert_eq!(faces.len(), 3);
        assert_eq!(faces[0].points[1].p, q(2., 5.).p);
        assert_eq!(faces[1].points[1].p, q(2., 1.).p);
        assert!(faces.windows(2).all(|p| p[0].points[1].p == p[1].points[0].p));
    }
}
