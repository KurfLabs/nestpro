//! The sheet's simulation in 3D (SM5–SM9): turning, moving and zooming the
//! view of the plate being cut, over `engine::cut3d`'s picture. The steps,
//! the times and the playback controls are the flat simulation's.

use crate::controls;
use crate::engine::cut3d::{self, Draw, Model};
use crate::engine::tube::Camera;
use crate::nest::P;
use crate::sheetsim::Op;
use crate::theme::th;
use crate::App;
use eframe::egui;
use egui::{Color32, Pos2, Rect, Stroke, Vec2};
use std::rc::Rc;
use std::sync::Arc;

/// Pixels per mm, at the least and the most.
const ZOOMS: (f64, f64) = (0.005, 400.0);

/// How the 3D simulation is looked at. It stays as it is from sheet to sheet.
pub struct Sim3d {
    /// The simulation is shown in 3D.
    pub on: bool,
    /// SM5: parts nothing holds are lifted out.
    pub lift: bool,
    /// SM9: the plate is see-through.
    pub glass: bool,
    pub cam: Camera,
    /// Pixels per mm, and the point of the plate in the middle of the view.
    pub zoom: f64,
    pub look: P,
    /// The whole sheet fills the view.
    pub fit: bool,
    /// Pixels per mm when it does.
    fitted: f64,
    /// A view being turned to: yaw and pitch.
    goal: Option<(f64, f64)>,
    kept: Option<Kept>,
}

/// The run worked out for the shown sheet, until its plan or parts change.
struct Kept {
    plan: Arc<crate::cnc::SheetPlan>,
    ops: Rc<Vec<Op>>,
    made: (f64, f64, crate::machine::MachineKind, Vec<usize>, crate::stock::Outline),
    model: Rc<Model>,
}

impl Default for Sim3d {
    fn default() -> Sim3d {
        Sim3d { on: false, lift: true, glass: false, cam: cut3d::camera(cut3d::ISO.0, cut3d::ISO.1), zoom: 1.0, look: [0.0; 2], fit: true, fitted: 1.0, goal: None, kept: None }
    }
}

impl Sim3d {
    /// Zoom by `k`, keeping what is `off` pixels from the middle in place.
    fn zoom_by(&mut self, k: f64, off: Vec2) {
        let z = (self.zoom * k).clamp(ZOOMS.0, ZOOMS.1);
        let q = |zoom: f64| [f64::from(off.x) / zoom, -f64::from(off.y) / zoom];
        let (a, b) = (cut3d::on_plate(&self.cam, q(self.zoom)), cut3d::on_plate(&self.cam, q(z)));
        self.look = [self.look[0] + a[0] - b[0], self.look[1] + a[1] - b[1]];
        self.zoom = z;
        self.fit = false;
    }

    /// Move the picture `d` pixels.
    fn pan(&mut self, d: Vec2) {
        if d == Vec2::ZERO {
            return;
        }
        let m = cut3d::on_plate(&self.cam, [-f64::from(d.x) / self.zoom, f64::from(d.y) / self.zoom]);
        self.look = [self.look[0] + m[0], self.look[1] + m[1]];
        self.fit = false;
    }

    /// The whole plate in `area`.
    fn fit_in(&mut self, m: &Model, area: Rect) {
        let [lo, hi] = m.extent(&self.cam);
        let room = area.shrink2(Vec2::new(18.0, 14.0));
        self.fitted = (f64::from(room.width()) / (hi[0] - lo[0])).min(f64::from(room.height()) / (hi[1] - lo[1])).clamp(ZOOMS.0, ZOOMS.1);
        if self.fit {
            self.zoom = self.fitted;
            self.look = cut3d::on_plate(&self.cam, [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0]);
        }
    }
}

fn paint_rgba(c: cut3d::Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

/// Paint the run's picture; `sp` takes a point of it to the screen.
fn paint(painter: &egui::Painter, picture: &[Draw], sp: impl Fn(&[f64; 2]) -> Pos2) {
    let line = |pts: &[[f64; 2]]| pts.iter().map(&sp).collect::<Vec<_>>();
    for d in picture {
        match d {
            Draw::Area { tris, rgba, .. } => {
                let (mut mesh, c) = (egui::Mesh::default(), paint_rgba(*rgba));
                for t in tris {
                    let n = mesh.vertices.len() as u32;
                    for q in t {
                        mesh.colored_vertex(sp(q), c);
                    }
                    mesh.add_triangle(n, n + 1, n + 2);
                }
                painter.add(egui::Shape::mesh(mesh));
            }
            Draw::Faces(list) => {
                let mut mesh = egui::Mesh::default();
                for (q, c) in list {
                    let n = mesh.vertices.len() as u32;
                    for p in q {
                        mesh.colored_vertex(sp(p), paint_rgba(*c));
                    }
                    mesh.add_triangle(n, n + 1, n + 2);
                    mesh.add_triangle(n, n + 2, n + 3);
                }
                painter.add(egui::Shape::mesh(mesh));
            }
            Draw::Line { pts, closed, rgba, px } => {
                let s = Stroke::new(*px, paint_rgba(*rgba));
                painter.add(if *closed { egui::Shape::closed_line(line(pts), s) } else { egui::Shape::line(line(pts), s) });
            }
            Draw::Dashed { pts, rgba, px } => {
                painter.extend(egui::Shape::dashed_line(&line(pts), Stroke::new(*px, paint_rgba(*rgba)), 5.0, 5.0));
            }
            Draw::Dot { at, px, rgba } => {
                painter.circle_filled(sp(at), *px, paint_rgba(*rgba));
            }
            Draw::Solids(faces, solid) => {
                let rgb = |c: [u8; 3]| paint_rgba([c[0], c[1], c[2], *solid]);
                for f in faces {
                    let pts = line(&f.pts);
                    let mut mesh = egui::Mesh::default();
                    for &p in &pts {
                        mesh.colored_vertex(p, rgb(f.rgb));
                    }
                    for k in 1..pts.len().saturating_sub(1) as u32 {
                        mesh.add_triangle(0, k, k + 1);
                    }
                    painter.add(egui::Shape::mesh(mesh));
                    if let Some(e) = f.edge {
                        painter.add(egui::Shape::closed_line(pts, Stroke::new(1.0, rgb(e))));
                    }
                }
            }
        }
    }
}

impl App {
    /// The shown sheet is played in 3D now. A tool that works on the flat
    /// sheet brings the drawing back.
    pub fn sim3d_shown(&self) -> bool {
        self.sim3d.on && self.ssim.is_some() && self.manual_mode.is_none() && self.cut_tool.is_none() && self.ghost.is_none() && !self.sheet_ops_total().0.is_empty()
    }

    /// The shown sheet's run, made again only when something in it changed.
    pub(crate) fn sim_model(&mut self) -> Option<Rc<Model>> {
        let plan = self.plans.get(self.cur_sheet)?.clone();
        let ops = self.sheet_ops_total().0;
        let sheet = self.result.sheets.get(self.cur_sheet)?;
        let spec = self.cur_spec();
        let f = self.result.format(self.cur_sheet, &self.spec);
        let colours: Vec<usize> = sheet.iter().map(|p| self.parts[p.part].color).collect();
        let made = (spec.thickness, crate::kerf::kerf_mm(&spec), spec.machine, colours, crate::remnant::sheet_outline(&f));
        if let Some(k) = self.sim3d.kept.as_ref().filter(|k| Arc::ptr_eq(&k.plan, &plan) && Rc::ptr_eq(&k.ops, &ops) && k.made == made) {
            return Some(k.model.clone());
        }
        let model = Rc::new(Model::of(&plan, &ops, sheet, &self.parts, &f, &spec));
        self.sim3d.kept = Some(Kept { plan, ops, made, model: model.clone() });
        Some(model)
    }

    /// Zoom the 3D view in or out about its middle.
    pub(crate) fn sim3d_zoom(&mut self, k: f64) {
        self.sim3d.zoom_by(k, Vec2::ZERO);
    }

    pub(crate) fn sim3d_pan(&mut self, d: Vec2) {
        self.sim3d.pan(d);
    }

    /// The 3D view's zoom against the whole sheet's.
    pub(crate) fn sim3d_ratio(&self) -> f64 {
        self.sim3d.zoom / self.sim3d.fitted
    }

    /// The shown sheet's simulation in 3D over the whole canvas; `rect` is
    /// what the playback controls leave of it.
    pub(crate) fn sheet_sim_3d(&mut self, ui: &mut egui::Ui, canvas: Rect, rect: Rect, resp: &egui::Response) {
        let Some(model) = self.sim_model() else { return };
        let Some(mut sim) = self.ssim.clone() else { return };
        let (ops, total) = self.sheet_ops_total();
        self.sim_advance(ui, &mut sim, total);
        let Some(now) = model.at(sim.t) else { return };
        let view = controls::sheet_view(rect);
        let dt = f64::from(ui.input(|i| i.stable_dt).clamp(0.0, 0.1));
        let v = &mut self.sim3d;
        // Turn (drag), move (right, middle or Space and drag), zoom (scroll).
        let space = ui.input(|i| i.key_down(egui::Key::Space));
        if resp.dragged_by(egui::PointerButton::Primary) && !space {
            let d = resp.drag_delta();
            v.goal = None;
            v.fit = false;
            v.cam = cut3d::camera(v.cam.yaw - f64::from(d.x) * 0.4, v.cam.pitch + f64::from(d.y) * 0.4);
        } else if resp.dragged() {
            v.pan(resp.drag_delta());
        }
        // ui-check sheets-simulation-3d the_3d_view_turns_moves_zooms_and_goes_back_to_the_drawing
        if resp.double_clicked() {
            v.fit = true;
        }
        if let Some((gy, gp)) = v.goal {
            let k = 1.0 - (-dt * 9.0).exp();
            let dy = (gy - v.cam.yaw + 180.0).rem_euclid(360.0) - 180.0;
            let done = dy.abs() < 0.05 && (gp - v.cam.pitch).abs() < 0.05;
            v.cam = if done { cut3d::camera(gy, gp) } else { cut3d::camera(v.cam.yaw + dy * k, v.cam.pitch + (gp - v.cam.pitch) * k) };
            v.goal = v.goal.filter(|_| !done);
            ui.ctx().request_repaint();
        }
        v.fit_in(&model, view);
        if let Some(p) = resp.hover_pos() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                v.zoom_by(crate::partview::wheel_factor(scroll), p - view.center());
            }
        }
        // Follow the head as in the flat view: zoomed in, it is kept in the
        // middle of the view.
        if sim.follow && sim.running && !v.fit {
            let at = cut3d::flat(&v.cam, now.jet.at);
            let c = cut3d::flat(&v.cam, v.look);
            let h = view.center() + Vec2::new(((at[0] - c[0]) * v.zoom) as f32, (-(at[1] - c[1]) * v.zoom) as f32);
            if !view.shrink2(view.size() * 0.2).contains(h) {
                // Ease over to it, or go there at once when it is out of sight.
                let k = if view.contains(h) { 1.0 - (-dt * 6.0).exp() } else { 1.0 };
                v.look = [v.look[0] + (now.jet.at[0] - v.look[0]) * k, v.look[1] + (now.jet.at[1] - v.look[1]) * k];
            }
        }
        let (cam, zoom) = (v.cam, v.zoom);
        let c = cut3d::flat(&cam, v.look);
        let mid = view.center();
        let sp = |q: &[f64; 2]| mid + Vec2::new(((q[0] - c[0]) * zoom) as f32, (-(q[1] - c[1]) * zoom) as f32);
        let picture = cut3d::picture(&model, sim.t, &cut3d::View { cam, zoom, lift: v.lift, glass: v.glass, night: th().dark });
        let painter = ui.painter_at(rect);
        paint(&painter, &picture, sp);
        // The point of the plate under the pointer, for the status bar.
        self.cursor_mm = resp.hover_pos().map(|p| {
            let d = p - mid;
            cut3d::on_plate(&cam, [c[0] + f64::from(d.x) / zoom, c[1] - f64::from(d.y) / zoom])
        });
        let free = controls::sheet_overlay(rect);
        App::tube_axes(ui, &painter, free, cam);
        self.sim3d_views(ui, free);
        self.sim_panel(ui, canvas, &mut sim, total, &ops[now.op], now.jet.at, model.tilts().then(|| now.jet.tilt()));
        self.ssim = Some(sim);
    }

    /// Screenshots: a waterjet with a tilting head, and beveled parts on it.
    pub fn demo_bevels(&mut self) {
        use crate::engine::bevel::{self, Wider};
        use crate::nest::Shape;
        self.cfg.machines = vec![crate::settings::Machine { name: "Waterjet 5-axis".into(), output: crate::settings::Output::Omax, kind: crate::machine::MachineKind::Waterjet, head_tilt: bevel::HEAD_LEAN, ..Default::default() }];
        self.cfg.active_machine = 0;
        self.apply_settings(true);
        self.spec = crate::nest::SheetSpec { w: 900.0, h: 460.0, margin: 12.0, gap: 10.0, thickness: 20.0, machine: crate::machine::MachineKind::Waterjet, ..self.spec.clone() };
        let mut parts: Vec<crate::nest::Part> = [Shape::Rectangle, Shape::PlateHole, Shape::Disc].iter().map(|&s| self.parts.iter().find(|p| p.shape == s).or(self.parts.first()).cloned().unwrap()).zip([Shape::Rectangle, Shape::PlateHole, Shape::Disc]).map(|(p, shape)| crate::nest::Part { shape, custom: None, tech: None, texts: vec![], bevels: vec![], ..p }).collect();
        for (k, (p, (w, h, qty))) in parts.iter_mut().zip([(180.0, 120.0, 3), (210.0, 200.0, 2), (120.0, 120.0, 2)]).enumerate() {
            (p.name, p.w, p.h, p.qty, p.color) = (format!("DEMO-00{}", k + 1), w, h, qty, [0, 4, 1][k]);
        }
        let _ = bevel::set(&mut parts[0], 0, None, 30.0, Wider::Top);
        let _ = bevel::set(&mut parts[1], 0, None, 30.0, Wider::Top);
        self.parts = parts;
        self.run_nesting();
    }

    /// The first sheet's run in 3D, `share` of the way through.
    pub fn demo_sim3d(&mut self, from: &str, share: f64, across: Option<f64>) {
        self.screen = crate::Screen::Nesting;
        self.tab = crate::Tab::Simulation;
        self.cur_sheet = 0;
        self.sim3d.on = true;
        let (yaw, pitch) = match from {
            "top" => cut3d::TOP,
            "front" => cut3d::FRONT,
            "side" => cut3d::SIDE,
            _ => cut3d::ISO,
        };
        self.sim3d.cam = cut3d::camera(yaw, pitch);
        self.toasts.clear();
        let t = self.sheet_ops_total().1 * share.clamp(0.0, 1.0);
        self.ssim = Some(crate::sheetsim::SheetSim { t, ..Default::default() });
        if let (Some(mm), Some(now)) = (across, self.sim_model().and_then(|m| m.at(t))) {
            self.sim3d.fit = false;
            self.sim3d.zoom = 900.0 / mm.max(1.0);
            self.sim3d.look = now.jet.at;
        }
    }

    /// The named views, top right.
    // ui-check sheets-simulation-3d the_3d_view_turns_moves_zooms_and_goes_back_to_the_drawing
    fn sim3d_views(&mut self, ui: &egui::Ui, free: Rect) {
        // A small view keeps its room for the plate: drag turns it.
        if free.width() < 330.0 || free.height() < 190.0 {
            return;
        }
        crate::design::canvas_area(ui.ctx(), egui::Id::unique("sim3d_views")).fixed_pos(free.right_top() + Vec2::new(-4.0, 6.0)).pivot(egui::Align2::RIGHT_TOP).show(ui.ctx(), |ui| {
            crate::tubeui::card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.spacing_mut().button_padding.x = 7.0;
                    let v = &mut self.sim3d;
                    let mut go = None;
                    if crate::tubeui::preset(ui, "Iso", &v.cam, cut3d::ISO).on_hover_text("From above the front left corner").clicked() {
                        go = Some(cut3d::ISO);
                    }
                    if crate::tubeui::preset(ui, "Top", &v.cam, cut3d::TOP).on_hover_text("From straight above").clicked() {
                        go = Some(cut3d::TOP);
                    }
                    if crate::tubeui::preset(ui, "Front", &v.cam, cut3d::FRONT).on_hover_text("Low, along Y").clicked() {
                        go = Some(cut3d::FRONT);
                    }
                    if crate::tubeui::preset(ui, "Side", &v.cam, cut3d::SIDE).on_hover_text("Low, from the right").clicked() {
                        go = Some(cut3d::SIDE);
                    }
                    if go.is_some() {
                        v.goal = go;
                    }
                });
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::Role;

    struct Screen {
        ctx: egui::Context,
        nodes: Vec<(egui::accesskit::NodeId, egui::accesskit::Node)>,
        time: f64,
    }

    impl Screen {
        fn frame(&mut self, a: &mut App, events: Vec<egui::Event>) {
            self.time += 0.1;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1440.0, 880.0))), time: Some(self.time), events, ..Default::default() };
            let mut out = self.ctx.run_ui(input, |ui| a.desktop_frame(ui));
            out.textures_delta.clear();
            self.nodes = out.platform_output.accesskit_update.unwrap().nodes;
        }

        fn drag(&mut self, a: &mut App, button: egui::PointerButton, from: Pos2, to: Pos2) {
            let press = |pos, pressed| egui::Event::PointerButton { pos, button, pressed, modifiers: egui::Modifiers::NONE };
            self.frame(a, vec![egui::Event::PointerMoved(from)]);
            self.frame(a, vec![press(from, true)]);
            for k in 1..=5 {
                self.frame(a, vec![egui::Event::PointerMoved(from + (to - from) * (k as f32 / 5.0))]);
            }
            self.frame(a, vec![press(to, false)]);
            self.frame(a, vec![]);
        }

        fn click(&mut self, a: &mut App, name: &str) {
            let r = self.nodes.iter().rev().filter(|(_, n)| n.role() == Role::Button && n.label().is_some_and(|l| l.replace('\n', " ") == name)).find_map(|(_, n)| n.bounds());
            let r = r.unwrap_or_else(|| panic!("no {name}"));
            let at = Pos2::new((r.x0 + r.x1) as f32 / 2.0, (r.y0 + r.y1) as f32 / 2.0);
            self.drag(a, egui::PointerButton::Primary, at, at);
        }
    }

    #[test]
    fn the_3d_view_turns_moves_zooms_and_goes_back_to_the_drawing() {
        // This thread's own machine: other tests change the shared one.
        crate::ct1::set_thread_active(Some(crate::ct1::MachineTech { head_tilt: crate::engine::bevel::HEAD_LEAN, ..Default::default() }));
        let mut a = App::new(Some("demo.png".into()));
        a.demo_bevels();
        a.tab = crate::Tab::Simulation;
        let mut s = Screen { ctx: egui::Context::default(), nodes: vec![], time: 0.0 };
        s.ctx.enable_accesskit();
        for _ in 0..10 {
            s.frame(&mut a, vec![]);
        }
        assert!(!a.sim3d_shown());
        s.click(&mut a, "3D view");
        assert!(a.sim3d_shown() && a.sim3d.fit && (a.sim3d_ratio() - 1.0).abs() < 1e-9);
        // Kept until something in the sheet changes.
        let m = a.sim_model().unwrap();
        assert!(Rc::ptr_eq(&m, &a.sim_model().unwrap()) && m.tilts());
        assert_eq!(a.plans.iter().flat_map(|p| p.bevel_issues.clone()).collect::<Vec<_>>(), [], "a demo that can be cut");
        // Drag turns it.
        let mid = Pos2::new(700.0, 330.0);
        s.drag(&mut a, egui::PointerButton::Primary, mid, mid + Vec2::new(50.0, 25.0));
        assert!((a.sim3d.cam.yaw - (cut3d::ISO.0 - 20.0)).abs() < 1.0 && (a.sim3d.cam.pitch - (cut3d::ISO.1 + 10.0)).abs() < 1.0, "{:?}", a.sim3d.cam);
        // The right button moves it, and the zoom keeps the middle.
        let look = a.sim3d.look;
        s.drag(&mut a, egui::PointerButton::Secondary, mid, mid + Vec2::new(60.0, 0.0));
        assert!(a.sim3d.look[0] < look[0] - 1.0, "{look:?} {:?}", a.sim3d.look);
        let (look, was) = (a.sim3d.look, a.sim3d_ratio());
        a.sheet_zoom(None, 2.0);
        assert!((a.sim3d_ratio() - 2.0 * was).abs() < 1e-9 && crate::nest::dist(look, a.sim3d.look) < 1e-9);
        // The wheel keeps the point of the plate under the pointer.
        s.frame(&mut a, vec![egui::Event::PointerMoved(mid)]);
        s.frame(&mut a, vec![]);
        let (under, was) = (a.cursor_mm.unwrap(), a.sim3d_ratio());
        s.frame(&mut a, vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.0, 120.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: egui::Modifiers::NONE }]);
        for _ in 0..12 {
            s.frame(&mut a, vec![]);
        }
        assert!(a.sim3d_ratio() > 1.05 * was && crate::nest::dist(under, a.cursor_mm.unwrap()) < 0.01, "{under:?} {:?}", a.cursor_mm);
        a.sheet_fit();
        s.frame(&mut a, vec![]);
        assert!((a.sim3d_ratio() - 1.0).abs() < 1e-9);
        // A double click fits it again too.
        a.sheet_zoom(None, 2.0);
        for pressed in [true, false, true, false] {
            s.frame(&mut a, vec![egui::Event::PointerButton { pos: mid, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }]);
        }
        assert!(a.sim3d.fit && (a.sim3d_ratio() - 1.0).abs() < 1e-9);
        // The named views turn it there.
        for (name, to) in [("Front", cut3d::FRONT), ("Side", cut3d::SIDE), ("Top", cut3d::TOP), ("Iso", cut3d::ISO)] {
            s.click(&mut a, name);
            for _ in 0..30 {
                s.frame(&mut a, vec![]);
            }
            assert_eq!((a.sim3d.cam.yaw, a.sim3d.cam.pitch), to, "{name}");
        }
        s.click(&mut a, "Lift cut parts");
        s.click(&mut a, "See-through plate");
        assert!(!a.sim3d.lift && a.sim3d.glass);
        // Stop goes back to the drawing; Run plays in 3D again.
        s.click(&mut a, "Stop");
        assert!(!a.sim3d_shown() && a.sim3d.on);
        s.click(&mut a, "Run");
        assert!(a.sim3d_shown() && a.ssim.as_ref().unwrap().running);
        // The flat view again, at the same moment.
        s.click(&mut a, "3D view");
        assert!(!a.sim3d_shown() && a.ssim.as_ref().unwrap().t > 0.0);
    }

    #[test]
    fn the_next_sheet_is_shown_in_3d_from_its_start() {
        let mut a = App::new(None);
        a.spec.w = 700.0;
        a.spec.h = 500.0;
        a.run_nesting();
        assert!(a.result.sheets.len() > 1);
        a.demo_sim3d("top", 0.5, None);
        assert!(a.ssim.as_ref().unwrap().t > 0.0);
        a.select_sheet(1);
        assert!(a.sim3d_shown() && a.ssim.as_ref().unwrap().t == 0.0 && a.sim3d.fit);
        // The flat view closes with its sheet, as before.
        a.sim3d.on = false;
        a.select_sheet(0);
        assert!(a.ssim.is_none());
    }
}
