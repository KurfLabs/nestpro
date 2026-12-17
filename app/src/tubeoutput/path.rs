//! TU55. One selected prepared cut, seen from the end and in a
//! rotatable view. These are independent projections of the same point.
use super::th;
use crate::{
    engine::tube::{Camera, Section, V3},
    lt8::trace::{Cut, Point},
};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};

#[derive(Default)]
pub struct Cursor {
    pub head: super::head::Form,
    pub cut: usize,
    pub point: usize,
    pub camera: Camera,
    pub jump: Option<[usize; 2]>,
    pub show_setup: bool,
    pub playback: Option<Box<super::playback::View>>,
    pub play_issue: Option<String>,
    pub highlight: Option<(usize, usize, [usize; 2])>,
    on_trim: bool,
    other_path: (usize, usize),
}

impl Cursor {
    /// TU255. Keep a separate position in the part and stock programs.
    pub fn select_path(&mut self, trim: bool) {
        self.highlight = None;
        if self.on_trim != trim {
            self.leave_path();
            self.on_trim = trim;
            self.jump = None;
            std::mem::swap(&mut self.cut, &mut self.other_path.0);
            std::mem::swap(&mut self.point, &mut self.other_path.1);
        }
    }
}

pub fn colour(role: &str) -> Color32 {
    let dark = th().dark;
    match role {
        "Tab" | "Optional tab" => Color32::from_rgb(228, 144, 16),
        "Lead" | "Arc lead" | "Restart lead" | "Outside lead" => {
            if dark {
                Color32::from_rgb(69, 212, 161)
            } else {
                Color32::from_rgb(4, 139, 91)
            }
        }
        "Exit" | "Outside exit" => {
            if dark {
                Color32::from_rgb(255, 134, 159)
            } else {
                Color32::from_rgb(205, 61, 101)
            }
        }
        "Mark" => {
            if dark {
                Color32::from_rgb(198, 158, 255)
            } else {
                Color32::from_rgb(129, 61, 190)
            }
        }
        _ => {
            if dark {
                Color32::from_rgb(114, 181, 255)
            } else {
                Color32::from_rgb(14, 93, 210)
            }
        }
    }
}

// ui-check tube-program inspect_trim_and_return_to_the_saved_part_point_in_both_lt8_reviews
pub fn draw(
    ui: &mut egui::Ui,
    section: Option<&Section>,
    cut: &Cut,
    selected: &Point,
    cursor: &mut Cursor,
    height: f32,
) {
    let (bounds, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let w = (bounds.width() * 0.35).min(height * 1.35);
    let left = Rect::from_min_max(bounds.min, Pos2::new(bounds.left() + w, bounds.bottom()));
    let right = Rect::from_min_max(Pos2::new(left.right() + 6.0, bounds.top()), bounds.max);
    let drag =
        ui.interact(right, ui.scope_id().with("orbit_path"), Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab);
    if drag.dragged() {
        let d = drag.drag_delta();
        cursor.camera.yaw -= d.x as f64 * 0.55;
        cursor.camera.pitch = (cursor.camera.pitch + d.y as f64 * 0.55).clamp(-89.9, 89.9);
    }
    if drag.double_clicked() {
        cursor.camera = Camera::default();
    }
    let end = |p: V3| [p[1], p[2]];
    let project = |p: V3| {
        let [x, y, _] = cursor.camera.project(p);
        [x, y]
    };
    plot(
        ui,
        left,
        section,
        cut,
        selected,
        end,
        if section.is_some() { "End   Y / Z" } else { "Y / Z   ·   Path only" },
    );
    plot(ui, right, None, cut, selected, project, "3D   ·   Drag to rotate, double-click to reset");
}

fn plot(
    ui: &egui::Ui,
    area: Rect,
    section: Option<&Section>,
    cut: &Cut,
    selected: &Point,
    project: impl Fn(V3) -> [f64; 2],
    title: &str,
) {
    let t = th();
    let paint = ui.painter_at(area);
    paint.rect_filled(area, 5, t.chrome);
    paint.text(area.left_top() + Vec2::new(10.0, 7.0), Align2::LEFT_TOP, title, FontId::proportional(12.0), t.text_dim);
    let mut lo = project(cut.from_mm);
    let mut hi = lo;
    let mut include = |v: [f64; 2]| {
        for k in 0..2 {
            lo[k] = lo[k].min(v[k]);
            hi[k] = hi[k].max(v[k]);
        }
    };
    let stations = section.map(Section::section_view).unwrap_or_default();
    for pair in &stations {
        for &p in pair {
            include(p);
        }
    }
    for f in &cut.faces {
        for q in &f.path {
            include(project(q.position_mm));
        }
    }
    if let Some(sample) = cut.height_sample_mm {
        include(project(sample));
    }
    let center = area.center() + Vec2::new(0.0, 10.0);
    let scale = ((area.width() - 46.0) as f64 / (hi[0] - lo[0]).max(0.01))
        .min((area.height() - 64.0) as f64 / (hi[1] - lo[1]).max(0.01))
        .max(0.01);
    let map = |[x, y]: [f64; 2]| {
        center + Vec2::new(((x - (lo[0] + hi[0]) * 0.5) * scale) as f32, (((lo[1] + hi[1]) * 0.5 - y) * scale) as f32)
    };
    let pos = |p: V3| map(project(p));
    if !stations.is_empty() {
        let mut mesh = egui::Mesh::default();
        for [p, q] in stations {
            let i = mesh.vertices.len() as u32;
            mesh.colored_vertex(map(p), t.control_edge);
            mesh.colored_vertex(map(q), t.control_edge);
            if i > 0 {
                mesh.add_triangle(i - 2, i - 1, i);
                mesh.add_triangle(i - 1, i, i + 1);
            }
        }
        paint.add(egui::Shape::mesh(mesh));
    }
    for f in &cut.faces {
        let stroke = Stroke::new(if f.code == 11 { 4.0 } else { 2.4 }, colour(f.role));
        paint.add(egui::Shape::line(f.path.iter().map(|q| pos(q.position_mm)).collect(), stroke));
    }
    if let Some(p) = cut.height_sample_mm {
        paint.circle_stroke(pos(p), 5.0, Stroke::new(1.8, t.text_strong));
    }
    let point = pos(selected.position_mm);
    if section.is_some() && let Some(wall) = selected.stock {
        // TU172. Show the uncut cross-section only. The opposite side can
        // be much farther away than this cut is wide in the 3D view.
        let tool = selected.tool;
        let length = tool[0].hypot(tool[1]).hypot(tool[2]);
        let at = |d: f64| pos(std::array::from_fn(|i| selected.position_mm[i] - tool[i] * (d / length)));
        let exit = at(wall.through_mm);
        let amber = if t.dark { Color32::from_rgb(255, 192, 86) } else { Color32::from_rgb(177, 87, 7) };
        paint.line_segment([point, exit], Stroke::new(3.0, amber));
        paint.circle_filled(exit, 2.6, amber);
        if let Some(next) = wall.next_wall_mm {
            let opposite = at(next);
            paint.add(egui::Shape::dashed_line(&[exit, opposite], Stroke::new(1.4, amber), 4., 4.));
            paint.circle_stroke(opposite, 4., Stroke::new(1.8, amber));
        }
    }
    // Tool points from the material towards the head. Keep it a screen
    // symbol instead of drawing a physical head at an invented length.
    let [dx, dy] = project(selected.tool);
    let axis = Vec2::new(dx as f32, -dy as f32);
    if axis.length() > 0.01 {
        let v = axis.normalized() * 18.0;
        paint.arrow(point + v, -v, Stroke::new(1.8, t.text_strong));
    }
    paint.circle_filled(point, 4.0, t.panel);
    paint.circle_stroke(point, 4.0, Stroke::new(2.0, t.text_strong));
}
