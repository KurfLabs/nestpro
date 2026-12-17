//! TU650. In the bar diagram the slant represents the axial range
//! saved at a joint. Both pieces must follow the same slant, even when
//! their nominal ranges overlap. Use the same boundary for picking.
use super::{Color32, Pos2, Rect, Stroke, egui};

pub(crate) struct Band {
    corners: [Pos2; 4],
    pub label: Rect,
}

impl Band {
    pub fn new(r: Rect, left_top: f32, right_bottom: f32) -> Self {
        let corners =
            [Pos2::new(left_top, r.top()), r.right_top(), Pos2::new(right_bottom, r.bottom()), r.left_bottom()];
        let mut label = r;
        label.min.x += (left_top - r.left()) * 0.8;
        label.max.x -= (r.right() - right_bottom) * 0.8;
        Self { corners, label }
    }
    pub fn contains(&self, pos: Pos2) -> bool {
        let [a, b, c, d] = self.corners;
        if pos.y < a.y || pos.y > d.y || d.y <= a.y {
            return false;
        }
        let t = (pos.y - a.y) / (d.y - a.y);
        pos.x >= egui::lerp(a.x..=d.x, t) && pos.x <= egui::lerp(b.x..=c.x, t)
    }
    pub fn paint(&self, p: &egui::Painter, color: Color32, edge: Color32, selected: bool) {
        let [a, b, c, d] = self.corners;
        p.add(egui::Shape::convex_polygon(self.corners.to_vec(), color, Stroke::NONE));
        if b.x - d.x >= 3. {
            p.line_segment([a, d], Stroke::new(1., edge));
        }
        // Keep a single seam visible at each joint, also when selected.
        if selected && self.label.width() > 6. {
            p.add(egui::Shape::convex_polygon(self.corners.to_vec(), Color32::from_white_alpha(26), Stroke::NONE));
            for (start, end, y) in [(a, b, a.y + 1.5), (d, c, d.y - 1.5)] {
                let left = start.x + (a.x - d.x) * 0.10 + 2.;
                let right = end.x - (b.x - c.x) * 0.10 - 2.;
                if right > left {
                    p.hline(left..=right, y, Stroke::new(1.5, Color32::WHITE));
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_side_of_the_slope_picks_its_own_piece_and_the_gap_stays_clear() {
        let point = Pos2::new;
        let a = Band::new(Rect::from_min_max(point(10., 10.), point(100., 30.)), 10., 70.);
        let b = Band::new(Rect::from_min_max(point(75., 10.), point(200., 30.)), 105., 200.);
        assert!(a.contains(point(90., 11.)) && !b.contains(point(90., 11.)));
        assert!(!a.contains(point(90., 29.)) && b.contains(point(90., 29.)));
        assert!(!a.contains(point(87., 20.)) && !b.contains(point(87., 20.)));
        assert!(!a.contains(point(40., 9.)) && !b.contains(point(180., 31.)));
    }
}
