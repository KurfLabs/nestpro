//! AL20. A lead can stay inside a slot and still run too close to its far wall.

use crate::leads::{self, EdgeBoxes};
use crate::nest::{P, seg_seg_dist};

/// Check the half nearest the free end, including the bends between it and
/// the midpoint. The other half must be allowed to join the cut tangentially.
fn room(path: &[P], anchor: P, wall: &[P], boxes: &EdgeBoxes, gap: f64) -> bool {
    let end = leads::trimmed(path, anchor, leads::path_len(path) / 2.0);
    end.windows(2).all(|w| {
        let (a, b) = (w[0], w[1]);
        boxes.find_edge(
            |r| r[0] <= a[0].max(b[0]) + gap && r[2] >= a[0].min(b[0]) - gap
                && r[1] <= a[1].max(b[1]) + gap && r[3] >= a[1].min(b[1]) - gap,
            |i| seg_seg_dist(a, b, wall[i], wall[(i + 1) % wall.len()]) < gap,
        ).is_none()
    })
}

/// Prefer a kerf of room where shortening can give it. Never replace the
/// planned lead with a failed attempt, even at the machine's minimum length.
pub(crate) fn fit(path: &mut Vec<P>, anchor: P, wall: &[P], boxes: &EdgeBoxes, kerf: f64, step: f64, floor: f64, clear: impl Fn(&[P]) -> bool) {
    if leads::path_len(path) < 2.0 * kerf || room(path, anchor, wall, boxes, kerf) {
        return;
    }
    let fits = |p: &[P]| room(p, anchor, wall, boxes, kerf) && clear(p);
    let candidate = leads::shorten_until(path, anchor, step, floor.max(2.0 * kerf), fits);
    if fits(&candidate) {
        *path = candidate;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_half_circle_leaves_room_without_moving_its_foot() {
        // The top of a 2 mm radius return just fits inside a 4.01 mm slot.
        let wall = [[-10.0, 0.0], [10.0, 0.0], [10.0, 4.01], [-10.0, 4.01]];
        let boxes = EdgeBoxes::new(&wall);
        let foot = [0.0, 0.0];
        let original = leads::local_laser_in(12, 1.0, 0.0, 2.0, None);
        let mut path = original.clone();
        fit(&mut path, foot, &wall, &boxes, 0.3, 0.1, 0.5, |_| true);
        assert_eq!(path, leads::scale_path(&original, foot, 0.9));
        let clear = path.clone();
        fit(&mut path, foot, &wall, &boxes, 0.3, 0.1, 0.5, |_| true);
        assert_eq!(path, clear);
        // A collision on the shorter path or a minimum length can rule it out.
        for (floor, allowed) in [(0.5, false), (7.2, true)] {
            let mut path = original.clone();
            fit(&mut path, foot, &wall, &boxes, 0.3, 0.1, floor, |_| allowed);
            assert_eq!(path, original);
        }
    }
}
