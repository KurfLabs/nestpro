//! TU428–432. Walk one complete prepared program. The control may
//! skip conditional lines. Markers are never counted as extra cuts.
use super::{
    Tone, design, fmt,
    path::{self, Cursor},
    th,
};
use crate::{
    engine::{
        tube::{Camera, Section, V3},
        tubeplay::{Kind, Player, Run, Target},
    },
    lt8::trace::Cut,
};
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Sense, Stroke, Vec2};

pub struct View {
    player: Player,
    follow: bool,
    close_up: bool,
    // Cut-start indexes keep the end view and local view bounded.
    first: Vec<usize>,
}

impl Cursor {
    pub fn play(&mut self, trace: &[Cut], trim: bool, program: usize, at: Option<usize>) {
        self.select_path(trim);
        self.play_issue = None;
        self.playback = None;
        let target = if trim { Target::Trim } else { Target::Main(program) };
        let run = match Run::prepare(trace, target) {
            Ok(r) => r,
            Err(e) => {
                self.play_issue = Some(e);
                return;
            }
        };
        let mut first = Vec::with_capacity(trace.len() + 1);
        for (i, e) in run.events.iter().enumerate() {
            if e.cut > first.len() {
                first.push(i)
            }
        }
        first.push(run.events.len());
        let mut player = Player::new(run, self.cut + 1, self.point + 1);
        if let Some(event) = at {
            player.seek(event.saturating_sub(1))
        } else {
            player.start()
        }
        self.playback = Some(Box::new(View { player, follow: true, close_up: false, first }));
    }
    pub fn leave_path(&mut self) {
        self.playback = None;
        self.play_issue = None;
    }
}

// ui-check tube-program play_the_whole_prepared_angle_and_check_trim_has_its_own_cursor
fn event_picker(ui: &mut egui::Ui, label: &str, p: &mut Player) {
    let total = p.run.events.len();
    let mut k = p.index + 1;
    ui.spacing_mut().slider_width = (ui.available_width() - 355.).clamp(90., 430.);
    let drag = ui.add(egui::Slider::new(&mut k, 1..=total).show_value(false));
    let edit = ui.add(egui::DragValue::new(&mut k).range(1..=total).prefix(format!("{label} ")));
    if drag.changed() || edit.changed() {
        p.seek(k - 1)
    }
    ui.label(format!("of {total}"));
}

// ui-check tube-program play_the_whole_prepared_angle_and_check_trim_has_its_own_cursor
pub fn show(ui: &mut egui::Ui, trace: &[Cut], section: Option<&Section>, cursor: &mut Cursor, height: f32) -> bool {
    let Some(mut view) = cursor.playback.take() else { return false };
    let mut leave = false;
    let mut jump = None;
    let p = &mut view.player;
    if p.running {
        p.tick(ui.input(|i| i.stable_dt) as f64);
        ui.ctx().request_repaint();
    }
    let total = p.run.events.len();
    egui::ScrollArea::vertical().id_salt(("lt8_play", p.run.trim)).max_height(height).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            if p.running {
                if ui.button("Pause").clicked() {
                    p.pause()
                }
            } else if ui.button("Play").clicked() {
                p.start()
            }
            if ui.button("Rewind").clicked() {
                p.seek(0)
            }
            if ui.add_enabled(p.index > 0, egui::Button::new("Previous event")).clicked() {
                p.seek(p.index - 1)
            }
            if ui.add_enabled(p.index + 1 < total, egui::Button::new("Next event")).clicked() {
                p.seek(p.index + 1)
            }
            ui.label("Review speed");
            ui.selectable_value(&mut p.rate, 5, "5/s").on_hover_text("Five events per second");
            ui.selectable_value(&mut p.rate, 20, "20/s").on_hover_text("Twenty events per second");
            ui.selectable_value(&mut p.rate, 80, "80/s").on_hover_text("Eighty events per second");
            if ui.button("Point details").clicked() {
                leave = true
            }
        });
        ui.horizontal_wrapped(|ui| {
            event_picker(ui, "Event", p);
            ui.checkbox(&mut view.follow, "Turn stock")
                .on_hover_text("Rotate the section to the prepared tool direction");
            ui.checkbox(&mut view.close_up, "Focus cut").on_hover_text("Fit the current cut in the 3D view");
        });
        ui.horizontal_wrapped(|ui| {
            let cut = p.current().cut;
            if ui.add_enabled(cut > 1, egui::Button::new("Previous cut")).clicked() {
                p.jump_cut(cut - 1)
            }
            if ui.add_enabled(cut < trace.len(), egui::Button::new("Next cut")).clicked() {
                p.jump_cut(cut + 1)
            }
            let e = p.current();
            let c = &trace[e.cut - 1];
            ui.label(design::heading(ui, format!("Cut {} of {}  ·  {}", e.cut, trace.len(), c.operation), 14.));
            let f = &c.faces[e.face - 1];
            ui.colored_label(path::colour(f.role), f.role);
            ui.strong(e.kind.label());
            if e.conditional {
                design::badge(ui, Tone::Warning, "Conditional");
            }
            if let Some([line, _]) = e.program_lines {
                ui.label(format!("Line {line}"));
                if ui.button("Open line").clicked() {
                    jump = e.program_lines
                }
            }
        });
        let e = p.current();
        let c = &trace[e.cut - 1];
        let f = &c.faces[e.face - 1];
        let q = &f.path[e.point_in_face - 1];
        cursor.cut = e.cut - 1;
        cursor.point = e.point - 1;
        draw(
            ui,
            trace,
            section,
            p,
            &view.first,
            &mut cursor.camera,
            view.follow,
            view.close_up,
            (height - 192.).clamp(149., 350.),
        );
        let [x, y, z] = e.position_mm.map(fmt);
        let tracking = if f.tracking { "Tracking on" } else { "Tracking off" };
        let mut description =
            format!("Face {} of {}  ·  Point {}  ·  Row {}  ·  {tracking}", e.face, c.faces.len(), e.point, e.row);
        if let Some(number) = e.restart {
            description.push_str(&format!("  ·  Restart {number}"));
        }
        if let Some(name) = e.group
            && name != "Move"
        {
            description.push_str(&format!("  ·  {name}"));
        }
        if let Some(d) = e.path_mm {
            description.push_str(&format!("  ·  Path {} mm", fmt(d)));
        }
        ui.label(description);
        let mut position = format!("X {x}   Y {y}   Z {z} mm");
        if let Some(axis) = e.tool {
            let [u, v, w] = axis.map(|x| crate::lt8::num(x, 5));
            position
                .push_str(&format!("  ·  Axis [{u}, {v}, {w}]  ·  Turn {}°", fmt(crate::engine::tube::roll_for(axis))));
        }
        ui.label(design::secondary(position));
        let action = if let Some(guard) = e.condition(q) {
            format!("Condition  {guard}")
        } else if e.kind == Kind::Restart {
            "Restart marker only. The review adds no pierce.".into()
        } else if matches!(e.kind, Kind::Height | Kind::Arrival) {
            if e.cut == 1 {
                "First approach".into()
            } else if c.head_down {
                "Incoming travel with head down".into()
            } else if c.requested_head_down {
                "Lift overrides the head-down request".into()
            } else {
                "Lift before the cut".into()
            }
        } else if e.kind == Kind::Release {
            "First face of the release segment".into()
        } else {
            f.row_selection.description()
        };
        ui.label(design::secondary(format!(
            "{}  ·  Printed chords {} of {} mm",
            action,
            fmt(e.cumulative_mm),
            fmt(p.run.totals.chord_mm)
        )));
        ui.label(design::secondary(
            "Review speed in events per second. Includes conditional commands. Travel between cuts is omitted.",
        ))
        .on_hover_text(p.run.note);
    });
    if !leave && jump.is_none() {
        cursor.playback = Some(view)
    }
    if let Some(range) = jump {
        cursor.jump = Some(range)
    }
    jump.is_some()
}

/// TU430–431. Fit the end to the active cut, and the oblique view
/// to all cuts or just one. Only movement events connect contacts.
// ui-check tube-program play_the_whole_prepared_angle_and_check_trim_has_its_own_cursor
fn draw(
    ui: &mut egui::Ui,
    trace: &[Cut],
    section: Option<&Section>,
    p: &Player,
    first: &[usize],
    camera: &mut Camera,
    follow: bool,
    focus: bool,
    height: f32,
) {
    let (area, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let w = (area.width() * 0.32).min(height * 1.35);
    let left = Rect::from_min_max(area.min, Pos2::new(area.left() + w, area.bottom()));
    let right = Rect::from_min_max(Pos2::new(left.right() + 6., area.top()), area.max);
    let drag =
        ui.interact(right, ui.scope_id().with("turn_run"), Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab);
    if drag.dragged() {
        let d = drag.drag_delta();
        camera.yaw -= f64::from(d.x) * 0.55;
        camera.pitch = (camera.pitch + f64::from(d.y) * 0.55).clamp(-89.9, 89.9);
    }
    if drag.double_clicked() {
        *camera = Camera::default()
    }
    let current = p.current();
    let axis = current.tool.unwrap_or(trace[current.cut - 1].faces[0].path[0].tool);
    let roll = if follow { crate::engine::tube::roll_for(axis) } else { 0. };
    let mut cam = *camera;
    cam.roll = roll;
    let (s, c) = roll.to_radians().sin_cos();
    let end = |q: V3| [q[1] * c - q[2] * s, q[1] * s + q[2] * c];
    // Use the linear basis only once per repaint.
    let [a, b, d] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]].map(|u| cam.project(u));
    let iso = |q: V3| std::array::from_fn(|j| q[0] * a[j] + q[1] * b[j] + q[2] * d[j]);
    let local = first[current.cut - 1]..first[current.cut];
    let all = 0..p.run.events.len();
    let stations = section.map(Section::section_view).unwrap_or_default();
    let plot = |bounds: Rect,
                title: &str,
                range: std::ops::Range<usize>,
                project: &dyn Fn(V3) -> [f64; 2],
                end_view: bool| {
        let paint = ui.painter_at(bounds);
        let t = th();
        paint.rect_filled(bounds, 5., t.chrome);
        paint.text(
            bounds.left_top() + Vec2::new(9., 6.),
            Align2::LEFT_TOP,
            title,
            FontId::proportional(12.),
            t.text_dim,
        );
        let active = &p.run.events[range.clone()];
        let mut lo = project(current.position_mm);
        let mut hi = lo;
        let mut include = |q: V3| {
            let u = project(q);
            for i in 0..2 {
                lo[i] = lo[i].min(u[i]);
                hi[i] = hi[i].max(u[i]);
            }
        };
        let mut x = [current.position_mm[0]; 2];
        for event in active {
            if matches!(event.kind, Kind::Move | Kind::Arrival | Kind::Outside | Kind::Height) {
                let q = event.position_mm;
                include(q);
                x[0] = x[0].min(q[0]);
                x[1] = x[1].max(q[0]);
            }
        }
        let stock = end_view || !focus;
        if stock {
            for wall in &stations {
                for &[y, z] in wall {
                    for xx in x {
                        include([xx, y, z]);
                    }
                }
            }
        }
        let scale = ((bounds.width() - 39.) as f64 / (hi[0] - lo[0]).max(0.01))
            .min((bounds.height() - 58.) as f64 / (hi[1] - lo[1]).max(0.01))
            .max(0.001);
        let center = bounds.center() + Vec2::new(0., 11.);
        let map = |q: V3| {
            let [a, b] = project(q);
            center
                + Vec2::new(((a - (lo[0] + hi[0]) * 0.5) * scale) as f32, (((lo[1] + hi[1]) * 0.5 - b) * scale) as f32)
        };
        // The stock outlines are references at the extremes of the
        // prepared path. They do not assert the shape of a cut end.
        if stock {
            let mut envelope = [(f32::INFINITY, 0usize), (f32::NEG_INFINITY, 0usize)];
            for (side, xx) in x.into_iter().enumerate() {
                if side == 1 && end_view {
                    break;
                }
                let mut mesh = egui::Mesh::default();
                for (j, wall) in stations.iter().enumerate() {
                    let at = mesh.vertices.len() as u32;
                    for &[y, z] in wall {
                        mesh.colored_vertex(map([xx, y, z]), t.control_edge)
                    }
                    if at > 0 {
                        mesh.add_triangle(at - 2, at - 1, at);
                        mesh.add_triangle(at, at - 1, at + 1)
                    }
                    if !end_view && side == 0 {
                        let u = map([xx, wall[0][0], wall[0][1]]);
                        let dir = map([x[1], 0., 0.]) - map([x[0], 0., 0.]);
                        let h = u.y * dir.x - u.x * dir.y;
                        if h < envelope[0].0 {
                            envelope[0] = (h, j)
                        }
                        if h > envelope[1].0 {
                            envelope[1] = (h, j)
                        }
                    }
                }
                if !mesh.vertices.is_empty() {
                    paint.add(egui::Shape::mesh(mesh));
                }
            }
            if !end_view && !stations.is_empty() {
                for (_, j) in envelope {
                    let [y, z] = stations[j][0];
                    paint.line_segment(x.map(|xx| map([xx, y, z])), Stroke::new(1., t.border));
                }
            }
        }
        // Reset at every arrival. Repeated points and comments do not
        // draw a line to a different cut or move the previous endpoint.
        let mut previous = None;
        let mut last = vec![];
        let mut role = None;
        let flush = |points: &mut Vec<Pos2>, stroke: Option<Stroke>| {
            if points.len() > 1
                && let Some(stroke) = stroke
            {
                paint.add(egui::Shape::line(std::mem::take(points), stroke));
            }
            points.clear();
        };
        for (i, event) in active.iter().enumerate() {
            if event.kind == Kind::Arrival {
                flush(&mut last, role);
                previous = Some(map(event.position_mm));
            }
            if event.kind != Kind::Move {
                continue;
            }
            let at = i + range.start;
            let face = trace[event.cut - 1].faces[event.face - 1].role;
            let pen = if at > p.index {
                Stroke::new(1.2, t.control_edge)
            } else if event.cut == current.cut {
                Stroke::new(if at == p.index { 3.6 } else { 2.45 }, path::colour(face))
            } else {
                Stroke::new(1.45, path::colour(face).gamma_multiply(0.72))
            };
            let dot = map(event.position_mm);
            if Some(pen) != role {
                flush(&mut last, role);
                role = Some(pen);
            }
            if let Some(old) = previous {
                if last.is_empty() {
                    last.push(old)
                }
                last.push(dot);
            }
            previous = Some(dot);
        }
        flush(&mut last, role);
        let dot = map(current.position_mm);
        if let Some(axis) = current.tool {
            let [u, v] = project(axis);
            let axis = Vec2::new(u as f32, -v as f32);
            if axis.length() > 0.01 {
                let v = axis.normalized() * 17.;
                paint.arrow(dot + v, -v, Stroke::new(1.7, t.text_strong));
            }
        }
        paint.circle_filled(dot, 4.6, t.panel);
        paint.circle_stroke(dot, 4.6, Stroke::new(2.1, t.text_strong));
    };
    plot(left, if follow { "End   ·   Turning" } else { "End   ·   Y / Z" }, local.clone(), &end, true);
    plot(
        right,
        if focus { "3D   ·   Current cut" } else { "3D   ·   Whole path   ·   Drag to rotate" },
        if focus { local } else { all },
        &iso,
        false,
    );
}
