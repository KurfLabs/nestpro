//! Manual cutting on a nested sheet. Pick contours to set a start and
//! direction (MM4), or add whole copies by click, selection, sweep or box
//! (MM8–MM11). The remaining cuts follow automatically.

use crate::cnc::{self, ManualCut};
use crate::cutpanel::{self, Gesture};
use crate::engine::sheetpick::{self, Gathered, PartSweep};
use crate::nest::P;
use crate::theme::th;
use crate::ui_parts::*;
use crate::App;
use eframe::egui;
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, Vec2};

/// Pick tolerance around a contour, in screen pixels (like element capture).
pub const PICK_PX: f32 = 8.0;

/// Half the drawn edge width in pixels (MM10).
const PART_EDGE_PX: f32 = 1.5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    Parts,
    Contours,
}

/// MM11: a click is a short sweep. Read all samples in sequence so a
/// corner made between two frames cannot cut across a different part.
fn part_gestures(ui: &egui::Ui, resp: &egui::Response, map: &crate::view::Map, sweeping: bool) -> Vec<Gesture> {
    use egui::{Event, PointerButton::Primary};
    let owns_press = resp.is_pointer_button_down_on() || resp.clicked_by(Primary);
    ui.input(|input| {
        let mut out = vec![];
        let mut held = sweeping;
        for event in &input.events {
            match *event {
                Event::PointerButton { pos, button: Primary, pressed: true, .. } if owns_press && resp.rect.contains(pos) => {
                    out.push(Gesture::SweepStart(map.world(pos)));
                    held = true;
                }
                Event::PointerMoved(pos) if held => out.push(Gesture::SweepTo(map.world(pos))),
                Event::PointerButton { pos, button: Primary, pressed: false, .. } if held => {
                    out.extend([Gesture::SweepTo(map.world(pos)), Gesture::SweepEnd]);
                    held = false;
                }
                _ => {}
            }
        }
        out
    })
}

impl App {
    fn toggle_pick(&mut self, target: Pick) {
        self.manual_box = None;
        self.manual_sweep = None;
        if self.manual_mode == Some(target) {
            self.manual_mode = None;
            self.status.clear();
            return;
        }
        self.cancel_carry();
        self.stop_ghost();
        self.cut_tool = None;
        self.cut_draft.clear();
        self.ssim = None;
        self.manual_mode = Some(target);
        self.status = "Picked cuts go first. The rest of the sheet follows automatically.".into();
    }

    /// MM10: a single placement or an existing selection in click order.
    pub(crate) fn manual_parts(&mut self, ids: &[usize]) {
        self.manual_apply(|parts, sheet, list| {
            let done = sheetpick::picked(parts, sheet, list);
            sheetpick::take(parts, sheet, list, &sheetpick::listed(&done, ids))
        });
    }

    fn manual_list(&mut self) -> &mut Vec<ManualCut> {
        let s = self.cur_sheet;
        if self.manual_cuts.len() <= s {
            self.manual_cuts.resize(s + 1, vec![]);
        }
        &mut self.manual_cuts[s]
    }

    /// The current sheet's manual cuts changed by `f`, as one undo step,
    /// with its answer on the status line; nothing without a sheet.
    fn manual_apply(&mut self, f: impl FnOnce(&[crate::nest::Part], &[crate::nest::Placed], &mut Vec<ManualCut>) -> Result<String, String>) {
        let Some(sheet) = self.result.sheets.get(self.cur_sheet).cloned() else { return };
        let parts = self.parts.clone();
        let before = self.snapshot();
        match f(&parts, &sheet, self.manual_list()) {
            Ok(msg) => {
                self.push_undo(before);
                self.mark_cam_changed();
                self.ssim = None;
                self.show_path = true;
                self.refresh();
                self.status = msg;
            }
            Err(e) => self.status = e,
        }
    }

    /// Pick the contour nearest `p` (sheet mm) as the next manual cut.
    pub fn manual_pick(&mut self, p: P, tol: f64) {
        let reverse = self.manual_reverse;
        // Each pick is its own undo step (undo restores the cut order, RN5).
        self.manual_apply(|parts, sheet, list| crate::engine::manual_pick(parts, sheet, list, p, tol, reverse));
    }

    /// Take the parts a sweep or box gathered whole, as one undo step (MM8, MM9).
    fn manual_take(&mut self, got: &Gathered) {
        self.manual_apply(|parts, sheet, list| sheetpick::take(parts, sheet, list, got));
    }

    /// The sweep in progress goes in (MM8): when the button is let go, or on Esc.
    fn manual_sweep_end(&mut self) {
        if let Some((sweep, _)) = self.manual_sweep.take() {
            if self.manual_mode == Some(Pick::Parts) && sweep.got == Gathered::default() {
                self.status = sheetpick::MISS.into();
            } else {
                self.manual_take(&sweep.got);
            }
        }
    }

    /// A sweep along `path` (sheet mm), as the pointer would make it (MM8):
    /// for screenshots (`--manual-sweep=`).
    pub fn manual_sweep_along(&mut self, path: &[P]) {
        let s = self.cur_sheet;
        let Some(sheet) = self.result.sheets.get(s).cloned() else { return };
        let done = sheetpick::picked(&self.parts, &sheet, self.manual_cuts.get(s).map_or(&[][..], |v| v.as_slice()));
        let got = sheetpick::sweep(&self.parts, &sheet, &done, path, 2.0);
        self.manual_take(&got);
    }

    /// Undo pick: the last click, or the whole last sweep or box (MM9).
    pub fn manual_undo(&mut self) {
        if !self.manual_list().is_empty() {
            self.checkpoint();
            let msg = sheetpick::undo(self.manual_list());
            self.mark_cam_changed();
            self.ssim = None;
            self.refresh();
            self.status = msg.unwrap_or_default();
        }
    }

    pub fn manual_clear(&mut self) {
        if !self.manual_list().is_empty() {
            self.checkpoint();
            self.mark_cam_changed();
            self.ssim = None;
        }
        self.manual_list().clear();
        self.refresh();
        self.status = "Manual cuts cleared — the whole sheet is cut automatically.".into();
    }

    /// Pick the next parts or contours on the current sheet.
    pub fn ribbon_manual(&mut self, ui: &mut egui::Ui) {
        let has = self.result.sheets.get(self.cur_sheet).is_some_and(|sheet| !sheet.is_empty());
        let selected = self.selection_in_order();
        let picks = self.manual_cuts.get(self.cur_sheet).map_or(0, |v| v.len());
        ribbon_group(ui, "Manual cutting", |ui| {
            // ui-check sheets-machining picking_whole_copies_changes_the_path_in_click_order
            if ribbon_button(ui, Icon::PickOrder, "Pick\nparts", self.manual_mode == Some(Pick::Parts), has,
                "Click parts or hold the left button and sweep across them in cutting order. Parts inside a hole go before the hole. The rest of the sheet follows automatically. Press Esc to finish.").clicked() {
                self.toggle_pick(Pick::Parts);
            }
            // ui-check sheets-machining add_selected_keeps_click_order_as_one_pick
            if ribbon_button(ui, Icon::Shapes, "Add\nselected", false, !selected.is_empty(),
                "Add the selected parts to the cut order in the order you selected them. Undo pick takes back this group.").clicked() {
                self.manual_parts(&selected);
            }
            if ribbon_button(ui, Icon::Contours, "Pick\ncontours", self.manual_mode == Some(Pick::Contours), has,
                "Click a contour where its cut should start. Drag across parts or box them to take them whole. Holes go before the outside.").clicked() {
                self.toggle_pick(Pick::Contours);
            }
            if ribbon_button(ui, Icon::Reverse, "Reverse\ndirection", self.manual_reverse, has && self.manual_mode != Some(Pick::Parts),
                "Cut the next picked contours the other way round (Shift+click does it for one pick)")
                .clicked()
            {
                self.manual_reverse = !self.manual_reverse;
            }
            if ribbon_button(ui, Icon::Undo, "Undo\npick", false, picks > 0, "Take back one click, selection, sweep or box").clicked() {
                self.manual_undo();
            }
            if ribbon_button(ui, Icon::Remove, "Clear", false, picks > 0, "Back to fully automatic cutting").clicked() {
                self.manual_clear();
            }
            ui.vertical(|ui| {
                ui.add_space(10.0);
                // MM11: count the same copies the live badges show.
                let preview = self.manual_sweep.as_ref().map_or(0, |(sweep, _)| sweep.got.add.len());
                ui.label(RichText::new(format!("{} picked", picks + preview)).size(12.0).color(th().text_dim));
                ui.label(RichText::new("rest automatic").size(11.0).color(th().text_dim));
            });
        });
    }

    /// Highlight and pick the whole copy or a single contour under the pointer.
    /// Pick parts always sweeps. Pick contours also allows a box from open space.
    pub fn manual_canvas(&mut self, ui: &egui::Ui, painter: &egui::Painter, resp: &egui::Response, map: &crate::view::Map, scale: f32) {
        let to_w = |q: Pos2| map.world(q);
        // A sweep or box left over from a drag this canvas didn't see end
        // (picking was switched off meanwhile) is dropped.
        if !ui.input(|i| i.pointer.primary_down() || i.pointer.primary_released()) && !resp.drag_stopped() {
            self.manual_sweep = None;
            self.manual_box = None;
        }
        if crate::design::workspace_keys(ui.ctx()) && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            // A sweep still held goes in first, as on the part screen (CO11).
            self.manual_sweep_end();
            self.manual_box = None;
            self.manual_mode = None;
            return;
        }
        let pixels = if self.manual_mode == Some(Pick::Parts) { PART_EDGE_PX } else { PICK_PX };
        let tol = (pixels / scale.max(1e-6)) as f64;
        let s = self.cur_sheet;
        let Some(sheet) = self.result.sheets.get(s) else { return };
        if let Some(hp) = resp.hover_pos() {
            if self.manual_mode == Some(Pick::Parts) {
                // MM10: allow a click on the drawn stroke as well as the material.
                let hit = sheetpick::part_at(&self.parts, sheet, to_w(hp), tol);
                if let Some(i) = hit {
                    let pl = &sheet[i];
                    let part = &self.parts[pl.part];
                    let contours = cnc::sheet_contours(part, pl);
                    let done = self.manual_cuts.get(s).is_some_and(|v| v.iter().any(|m|
                        m.placed == i && (m.whole.is_some() || m.contour == contours.len() - 1)));
                    let col = if done { th().text_dim } else { th().accent };
                    for (pts, _) in contours {
                        map.line(painter, &pts, true, Stroke::new(3.0, col));
                    }
                    ui.ctx().set_cursor_icon(if done { egui::CursorIcon::NotAllowed } else { egui::CursorIcon::PointingHand });
                }
            } else {
                if let Some((i, ci, q)) = cnc::nearest_contour(&self.parts, sheet, to_w(hp), tol) {
                    let pts = cnc::sheet_contours(&self.parts[sheet[i].part], &sheet[i]).swap_remove(ci).0;
                    let done = self.manual_cuts.get(s).is_some_and(|v| v.iter().any(|m| m.whole.is_none() && m.placed == i && m.contour == ci));
                    let col = if done { th().text_dim } else { th().accent };
                    map.line(painter, &pts, true, Stroke::new(3.0, col));
                    painter.circle_filled(map.pt(q), 5.0, Color32::from_rgb(248, 80, 90));
                    ui.ctx().set_cursor_icon(if done { egui::CursorIcon::NotAllowed } else { egui::CursorIcon::Crosshair });
                }
                if resp.clicked() {
                    let shift = ui.input(|i| i.modifiers.shift);
                    self.manual_reverse ^= shift;
                    self.manual_pick(to_w(hp), tol);
                    self.manual_reverse ^= shift;
                }
            }
        }
        self.manual_gestures(ui, painter, resp, map, tol);
    }

    /// MM8–MM11: both tools share the numbered preview and one undo step.
    fn manual_gestures(&mut self, ui: &egui::Ui, painter: &egui::Painter, resp: &egui::Response, map: &crate::view::Map, half: f64) {
        let to_w = |q: Pos2| map.world(q);
        if ui.input(|i| i.key_down(egui::Key::Space)) || self.cut_drag.is_some() {
            // Panning takes over: a sweep still held goes in first, as on Esc.
            self.manual_sweep_end();
            return;
        }
        let s = self.cur_sheet;
        let Some(sheet) = self.result.sheets.get(s).cloned() else { return };
        let picked = |app: &App| sheetpick::picked(&app.parts, &sheet, app.manual_cuts.get(s).map_or(&[][..], |v| v.as_slice()));
        let whole = self.manual_mode == Some(Pick::Parts);
        let gs = if whole {
            part_gestures(ui, resp, map, self.manual_sweep.is_some())
        } else {
            // Pick contours still draws a box from open space (MM9).
            let list = if resp.drag_started_by(egui::PointerButton::Primary) { sheetpick::contours(&self.parts, &sheet) } else { vec![] };
            cutpanel::gestures(ui, resp, painter, &list, &to_w, half, self.manual_sweep.is_some(), &mut self.manual_box)
        };
        for g in gs {
            match g {
                Gesture::Click(_) => {}
                Gesture::SweepStart(at) => {
                    let done = picked(self);
                    let start = if whole { PartSweep::press } else { PartSweep::start };
                    self.manual_sweep = Some((start(&self.parts, &sheet, &done, at, half), done));
                }
                Gesture::SweepTo(at) => {
                    if let Some((sweep, done)) = self.manual_sweep.as_mut() {
                        // Follow the stroke itself. A wide aperture can catch the next row.
                        sweep.to(&self.parts, &sheet, done, at, if whole { 0.0 } else { half });
                    }
                }
                Gesture::SweepEnd => self.manual_sweep_end(),
                Gesture::Box(w) => {
                    let got = sheetpick::boxed(&self.parts, &sheet, &self.sheet_spec(s), &picked(self), &w);
                    self.manual_take(&got);
                }
            }
        }
        // While the sweep is held: the parts it takes, outlined and numbered
        // as they will be.
        if let Some((sweep, _)) = &self.manual_sweep {
            let picks = self.manual_cuts.get(s).map_or(0, |v| v.len());
            for (k, &i) in sweep.got.add.iter().enumerate() {
                let Some(pl) = sheet.get(i) else { continue };
                map.then(|q| pl.map(q)).line(painter, &self.parts[pl.part].geometry().outline, true, Stroke::new(3.0, th().accent));
                let c = map.pt([pl.x + pl.w / 2.0, pl.y + pl.h / 2.0]);
                badge(painter, c, &format!("M{}", picks + k + 1));
            }
        }
    }

    /// Order badges on the picks, M1, M2… in the order they are cut (MM8):
    /// a picked contour with its direction, a part taken whole at the first
    /// of its contours it cuts.
    pub fn manual_badges(&self, painter: &egui::Painter, map: &crate::view::Map) {
        let to_s = |p: P| map.pt(p);
        let Some(plan) = self.plans.get(self.cur_sheet) else { return };
        let manual = self.manual_cuts.get(self.cur_sheet).map_or(&[][..], |v| v.as_slice());
        for (n, (k, arrow)) in sheetpick::badges(plan, manual).into_iter().enumerate() {
            let c = &plan.contours[k];
            let p = to_s(c.points[0]);
            if arrow {
                let dir = if c.points.len() > 1 { (to_s(c.points[1]) - p).normalized() } else { Vec2::X };
                painter.arrow(p, dir * 16.0, Stroke::new(2.0, th().accent));
            }
            badge(painter, p + Vec2::new(0.0, -14.0), &format!("M{}", n + 1));
        }
    }
}

/// One order badge, "M3", centred on `at`.
fn badge(painter: &egui::Painter, at: Pos2, text: &str) {
    let r = Rect::from_center_size(at, Vec2::new(if text.len() > 3 { 28.0 } else { 22.0 }, 16.0));
    painter.rect_filled(r, CornerRadius::same(8), th().accent);
    painter.text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional(10.5), Color32::WHITE);
}

#[cfg(test)]
mod tests {
    //! The sheet's Manual cutting driven by the pointer, frame by frame:
    //! a click picks one contour, a drag from a contour sweeps whole parts,
    //! a drag from open space boxes them (MM4, MM8, MM9).
    use super::*;
    use crate::nest::{NestResult, Part, Placed, SheetFormat, Shape};
    use eframe::egui::{Event, Modifiers, PointerButton, RawInput, Sense};

    /// Three made-up 100 × 50 plates in a row on sheet 1, #1 at the left,
    /// with Pick contours on.
    fn app() -> App {
        let mut a = App::new(None);
        a.parts = vec![Part { name: "DEMO-PLATE".into(), shape: Shape::Rectangle, w: 100.0, h: 50.0, qty: 3, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        let at = |x| Placed { part: 0, x, y: 100.0, w: 100.0, h: 50.0, turns: 0, mirror: false, spin: Default::default() };
        a.result = NestResult { sheets: vec![vec![at(100.0), at(300.0), at(500.0)]], formats: vec![SheetFormat::rect(2000.0, 1000.0)], method: String::new(), tried: 0 };
        a.cur_sheet = 0;
        a.manual_cuts.clear();
        a.manual_mode = Some(Pick::Contours);
        a.refresh();
        a.undo.clear();
        a
    }

    /// The pointer goes down at `path[0]`, through the rest, and up at the
    /// last point, one frame each (sheet mm drawn 1:1 in screen pixels).
    fn drag(a: &mut App, path: &[[f32; 2]]) {
        drag_with(a, path, None);
    }

    /// As `drag`, with Space pressed before the pointer reaches
    /// `path[space]` and let go only after the button.
    fn drag_with(a: &mut App, path: &[[f32; 2]], space: Option<usize>) {
        let ctx = egui::Context::default();
        let n = path.len();
        let mut t = 0.0;
        let mut frame = |a: &mut App, events: Vec<Event>| {
            t += 0.05;
            let raw = RawInput { events, time: Some(t), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))), ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
                a.manual_canvas(ui, &painter, &resp, &crate::view::Map::identity(), 1.0);
            });
            out.textures_delta.clear();
        };
        let pos = |k: usize| Pos2::new(path[k][0], path[k][1]);
        let button = |k: usize, pressed| Event::PointerButton { pos: pos(k), button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        let key = |pressed| Event::Key { key: egui::Key::Space, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
        frame(a, vec![Event::PointerMoved(pos(0))]);
        frame(a, vec![button(0, true)]);
        for k in 1..n {
            if space == Some(k) {
                frame(a, vec![key(true)]);
            }
            frame(a, vec![Event::PointerMoved(pos(k))]);
        }
        frame(a, vec![button(n - 1, false)]);
        if space.is_some() {
            frame(a, vec![key(false)]);
        }
        frame(a, vec![]);
    }

    fn picks(a: &App) -> Vec<(usize, Option<u32>)> {
        a.manual_cuts.first().map_or(vec![], |v| v.iter().map(|m| (m.placed, m.whole)).collect())
    }

    /// Use the ribbon's accessible label so this also exercises the actual buttons.
    fn ribbon_click(a: &mut App, name: &str) {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut frame = |events| ctx.run_ui(RawInput { events, ..Default::default() }, |ui| {
            ui.horizontal(|ui| a.ribbon_manual(ui));
        });
        frame(vec![]).textures_delta.clear();
        let tree = frame(vec![]).platform_output.accesskit_update.unwrap();
        let b = tree.nodes.iter().find(|(_, n)| n.label() == Some(name)).unwrap().1.bounds().unwrap();
        let pos = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
        frame(vec![Event::PointerMoved(pos)]).textures_delta.clear();
        for pressed in [true, false] {
            frame(vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]).textures_delta.clear();
        }
    }

    #[test]
    fn picking_whole_copies_changes_the_path_in_click_order() {
        let mut a = app();
        ribbon_click(&mut a, "Pick parts");
        assert_eq!(a.manual_mode, Some(Pick::Parts));
        for x in [550.0, 150.0, 550.0, 250.0] {
            drag(&mut a, &[[x, 125.0]]);
        }
        assert_eq!(picks(&a), vec![(2, Some(1)), (0, Some(2))]);
        assert_eq!(a.undo.len(), 2);
        assert!(a.show_path);
        assert_eq!(a.plans[0].contours.iter().map(|c| c.part_no).collect::<Vec<_>>(), [3, 1, 2]);
        ribbon_click(&mut a, "Undo pick");
        assert_eq!(picks(&a), vec![(2, Some(1))]);
        let ctx = egui::Context::default();
        let esc = Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        ctx.run_ui(RawInput { events: vec![esc], ..Default::default() }, |ui| {
            let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
            a.manual_canvas(ui, &painter, &resp, &crate::view::Map::identity(), 1.0);
        }).textures_delta.clear();
        assert_eq!(a.manual_mode, None);
        assert_eq!(picks(&a), vec![(2, Some(1))]);
    }

    #[test]
    fn pick_parts_sweeps_up_from_empty_sheet_and_previews_the_order_before_release() {
        let mut a = app();
        ribbon_click(&mut a, "Pick parts");
        // Three plates stacked vertically with the first placement at the top.
        for (i, pl) in a.result.sheets[0].iter_mut().enumerate() {
            pl.x = 100.0;
            pl.y = 100.0 + 100.0 * i as f64;
        }
        a.refresh();
        let ctx = egui::Context::default();
        let frame = |a: &mut App, events| {
            ctx.run_ui(RawInput { events, ..Default::default() }, |ui| {
                let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
                a.sheet_pointer(ui, &resp, &|p| [p.x as f64, p.y as f64], 1.0);
                a.manual_canvas(ui, &painter, &resp, &crate::view::Map::identity(), 1.0);
            }).textures_delta.clear();
        };
        let at = |y| Pos2::new(150.0, y);
        let button = |y, pressed| Event::PointerButton { pos: at(y), button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(&mut a, vec![Event::PointerMoved(at(400.0))]);
        frame(&mut a, vec![button(400.0, true)]);
        // Pass right through #3 between frames and double back over #2.
        frame(&mut a, vec![Event::PointerMoved(at(225.0)), Event::PointerMoved(at(325.0))]);
        assert!(a.manual_box.is_none());
        assert_eq!(a.manual_sweep.as_ref().unwrap().0.got.add, [2, 1]);
        assert!(picks(&a).is_empty());
        // The release alone crosses #1.
        frame(&mut a, vec![button(125.0, false)]);
        assert!(a.manual_sweep.is_none());
        assert_eq!(picks(&a), [(2, Some(1)), (1, Some(1)), (0, Some(1))]);
        assert_eq!(a.plans[0].contours.iter().map(|c| c.part_no).collect::<Vec<_>>(), [3, 2, 1]);
        a.manual_undo();
        assert!(picks(&a).is_empty());
    }

    #[test]
    fn a_sweep_can_begin_and_end_inside_a_copy_and_skip_an_already_picked_copy() {
        let mut a = app();
        a.manual_mode = Some(Pick::Parts);
        drag(&mut a, &[[330.0, 125.0], [370.0, 125.0]]);
        assert_eq!(picks(&a), [(1, Some(1))]);
        drag(&mut a, &[[550.0, 125.0], [150.0, 125.0], [550.0, 125.0]]);
        assert_eq!(picks(&a), [(1, Some(1)), (2, Some(2)), (0, Some(2))]);
        a.undo();
        assert_eq!(picks(&a), [(1, Some(1))]);
        drag(&mut a, &[[450.0, 155.0], [70.0, 155.0]]);
        assert_eq!(picks(&a), [(1, Some(1))], "a nearby row stays clear");
    }

    #[test]
    fn add_selected_keeps_click_order_as_one_pick() {
        let mut a = app();
        a.manual_mode = None;
        a.set_selection(vec![]);
        let ctx = egui::Context::default();
        ctx.run_ui(RawInput::default(), |ui| {
            let _ = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        }).textures_delta.clear();
        for x in [550.0, 150.0, 350.0] {
            let pos = Pos2::new(x, 125.0);
            let modifiers = Modifiers::SHIFT;
            for pressed in [true, false] {
                let events = vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(pos),
                    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers }];
                ctx.run_ui(RawInput { events, ..Default::default() }, |ui| {
                    let (resp, _) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
                    a.sheet_pointer(ui, &resp, &|p| [p.x as f64, p.y as f64], 1.0);
                }).textures_delta.clear();
            }
        }
        assert_eq!(a.selection(), [0, 1, 2]);
        ribbon_click(&mut a, "Add selected");
        assert_eq!(picks(&a), vec![(2, Some(1)), (0, Some(1)), (1, Some(1))]);
        assert!(a.show_path);
        ribbon_click(&mut a, "Undo pick");
        assert!(picks(&a).is_empty());
    }

    #[test]
    fn a_drag_from_a_part_sweeps_whole_parts_in_the_order_passed() {
        let mut a = app();
        // From #3's right edge to the left, over #2 and #1.
        drag(&mut a, &[[600.0, 125.0], [560.0, 125.0], [380.0, 125.0], [150.0, 125.0], [80.0, 125.0]]);
        assert_eq!(picks(&a), vec![(2, Some(1)), (1, Some(1)), (0, Some(1))], "{}", a.status);
        assert_eq!(a.status, "Manual cut: #3, #2 and #1 taken whole, each in its own cut order.");
        // The plan cuts them in that order.
        let order: Vec<usize> = a.plans[0].contours.iter().map(|c| c.part_no).collect();
        assert_eq!(order, vec![3, 2, 1]);
        // One Ctrl+Z step takes the whole sweep back.
        a.undo();
        assert_eq!(picks(&a), vec![]);
    }

    #[test]
    fn space_pressed_during_a_sweep_keeps_the_parts_swept_so_far() {
        let mut a = app();
        // From #3's right edge over #2, then Space to pan before #1: the
        // button comes up while Space is still held.
        drag_with(&mut a, &[[600.0, 125.0], [560.0, 125.0], [380.0, 125.0], [150.0, 125.0], [80.0, 125.0]], Some(3));
        assert_eq!(picks(&a), vec![(2, Some(1)), (1, Some(1))], "{}", a.status);
    }

    #[test]
    fn a_click_still_picks_one_contour_and_a_box_takes_whole_parts() {
        let mut a = app();
        // A click on #2's left edge: one contour, from there.
        drag(&mut a, &[[300.0, 125.0]]);
        assert_eq!(picks(&a), vec![(1, None)], "{}", a.status);
        // A box from open space round #1 and #3's left half: #1 only.
        drag(&mut a, &[[50.0, 50.0], [200.0, 120.0], [550.0, 200.0]]);
        assert_eq!(picks(&a), vec![(1, None), (0, Some(1))], "{}", a.status);
        // A box round everything: #2 and #1 are picked already, #3 is taken.
        drag(&mut a, &[[50.0, 50.0], [700.0, 200.0]]);
        assert_eq!(picks(&a), vec![(1, None), (0, Some(1)), (2, Some(2))], "{}", a.status);
        // Undo pick: the box, the box, then the click.
        a.manual_undo();
        a.manual_undo();
        assert_eq!(picks(&a), vec![(1, None)]);
        a.manual_undo();
        assert_eq!(picks(&a), vec![]);
    }
}
