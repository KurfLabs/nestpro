//! Resize on the Part screen (FO9): the Edit geometry group's button, its
//! window and the new size drawn over the part. The rule itself is
//! `engine::resize`; agents use `resize`.

use crate::engine::{contours, resize};
use crate::nest::P;
use crate::units::LenUnit;
use crate::widgets::value_row;
use crate::{design, App};
use eframe::egui;

/// The Resize window while it is open.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ResizeBox {
    /// How far each side moves out, mm (less than 0: in).
    pub by: f64,
    /// Every hole equal to a picked one too.
    pub same: bool,
}

/// A size box: mm to 3 decimals, inches to 4, a thousandth of an inch or
/// 0.01 mm a step. `signed` shows + on a bigger size.
// ui-check part-resize click_a_hole_type_twenty_thou_and_resize_it
fn size_drag(mm: &mut f64, unit: LenUnit, range: std::ops::RangeInclusive<f64>, signed: bool) -> egui::DragValue<'_> {
    let speed = match unit {
        LenUnit::Mm => 0.01,
        LenUnit::Inch => 0.0254,
    };
    egui::DragValue::new(mm)
        .range(range)
        .speed(speed)
        .custom_formatter(move |v, _| format!("{}{}", if signed && v > 0.0 { "+" } else { "" }, unit.len(v, 3)))
        .custom_parser(move |s| unit.parse(s.trim().trim_start_matches('+')))
}

impl App {
    /// The contours (numbers from 0) the selected lines, arcs and circles are on.
    pub fn picked_contours(&self) -> Vec<usize> {
        let Some(part) = self.shown_part().map(|i| &self.parts[i]) else { return vec![] };
        let order = crate::dxf::cut_order(&contours::list(part));
        let elems = self.part_plans.elements(part);
        let mut v: Vec<usize> = self.sel_elems.iter().filter_map(|&k| order.get(elems.get(k)?.contour).copied()).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Put down the other pointer tools, so a click on the part picks its hole.
    pub fn pick_elements(&mut self) {
        self.set_modify(None);
        self.dv.meas.stop();
        self.dv.zoom_window = false;
        self.placing_text = false;
        self.cut_panel.row = None;
        if self.order_pick.on.is_some() {
            self.order_pick_end();
        }
    }

    /// Resize the picked contours by the window's offset (FO9), as one undo
    /// step. They stay picked, and the offset goes back to 0 so a second
    /// press can't add it again.
    pub fn resize_picked(&mut self) {
        let (Some(i), Some(b)) = (self.shown_part(), self.dv.resize) else { return };
        let picks = self.picked_contours();
        let (mut parts, mut sheets, mut manual) = (self.parts.clone(), self.result.sheets.clone(), self.manual_cuts.clone());
        match resize::resize(&mut parts, &mut sheets, &mut manual, i, &picks, resize::Size::Offset(b.by), b.same, self.unit()) {
            Ok(done) => {
                if !done.contours.is_empty() {
                    self.checkpoint();
                    self.parts = parts;
                    self.result.sheets = sheets;
                    self.manual_cuts = manual;
                    self.stale |= done.nested;
                    self.sel_pick = None;
                    self.refresh();
                    // The same contours, on the new drawing's elements.
                    let order = crate::dxf::cut_order(&contours::list(&self.parts[i]));
                    let elems = self.part_plans.elements(&self.parts[i]);
                    self.sel_elems = (0..elems.len()).filter(|&k| order.get(elems[k].contour).is_some_and(|c| picks.contains(c))).collect();
                    self.dv.resize = Some(ResizeBox { by: 0.0, ..b });
                }
                self.status = done.message;
            }
            Err(e) => self.status = e,
        }
    }

    /// The Resize window: the picked contours' size, the new diameter (one
    /// round size), the change and the offset on each side, each following
    /// the others, then Resize or Close.
    // ui-check part-resize click_a_hole_type_twenty_thou_and_resize_it
    pub fn resize_window(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.dv.resize else { return };
        let Some(i) = self.shown_part() else { return };
        let unit = self.unit();
        let picks = self.picked_contours();
        let list = contours::list(&self.parts[i]);
        let mut open = !design::escape(ctx, "Resize");
        let (mut run, mut close) = (false, false);
        let round: Vec<Option<f64>> = picks.iter().map(|&k| resize::diameter(&list[k].pts)).collect();
        // One diameter for all of them, else only a change makes sense.
        let one = round.first().copied().flatten().filter(|d| round.iter().all(|r| r.is_some_and(|r| (r - d).abs() < 1e-3)));
        let all_round = !picks.is_empty() && round.iter().all(Option::is_some);
        let holes = picks.iter().any(|&k| Some(k) != crate::dxf::outline_index(&list));
        let like = resize::same_count(&list, &picks);
        // Beside the part, so the holes to click stay in view.
        design::inspector(ctx, "Resize", 262.0, 290.0)
            .min_width(262.0)
            .vscroll(false)
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                design::window_body(ui);
                design::form_spacing(ui);
                ui.set_width(262.0);
                if picks.is_empty() {
                    ui.label("Click a hole on the part. Shift+click adds more.");
                } else {
                    ui.label(match &picks[..] {
                        [k] => format!("Now {}", resize::size_label(&list[*k].pts, unit)),
                        _ => format!("{} picked", design::count(picks.len(), "contour")),
                    });
                    let most = resize::MAX_OFFSET;
                    egui::Grid::new("resize_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        if let Some(d) = one {
                            let mut new = d + 2.0 * b.by;
                            value_row(ui, "New diameter", |ui| {
                                let r = ui.add(size_drag(&mut new, unit, 0.0..=d + 2.0 * most, false));
                                if r.changed() {
                                    b.by = (new - d) / 2.0;
                                }
                                r
                            });
                        }
                        let mut change = 2.0 * b.by;
                        value_row(ui, if all_round { "Change in diameter" } else { "Change in size" }, |ui| {
                            let r = ui.add(size_drag(&mut change, unit, -2.0 * most..=2.0 * most, true));
                            if r.changed() {
                                b.by = change / 2.0;
                            }
                            r.on_hover_text("Added to the size across: a hole's diameter, a slot's length and width. Less than 0 is smaller.")
                        });
                        value_row(ui, "Offset each side", |ui| {
                            ui.add(size_drag(&mut b.by, unit, -most..=most, true)).on_hover_text("How far the edge moves on every side: half the change in size.")
                        });
                    });
                    if holes {
                        ui.add_enabled_ui(like > picks.len() || b.same, |ui| {
                            ui.checkbox(&mut b.same, format!("All the same holes ({like})"));
                        });
                    }
                }
                let plan = (!picks.is_empty() && b.by != 0.0).then(|| resize::preview(&self.parts[i], &picks, resize::Size::Offset(b.by), b.same, unit));
                match &plan {
                    Some(Ok(p)) => {
                        ui.label(design::secondary(crate::shared::cap(&p.summary)));
                    }
                    Some(Err(e)) => {
                        ui.colored_label(crate::theme::th().warn_fg, e);
                    }
                    None => {}
                }
                design::actions(ui, |ui| {
                    run |= design::primary(ui, "Resize", matches!(&plan, Some(Ok(p)) if !p.after.is_empty())).clicked();
                    close |= ui.button("Close").clicked();
                });
            });
        self.dv.resize = (open && !close).then_some(b);
        if run {
            self.resize_picked();
        }
    }

    /// The picked contours at their new size, drawn over the part before
    /// Resize is pressed (FO9).
    pub fn paint_resize(&self, painter: &egui::Painter, map: &crate::view::Map, colour: egui::Color32) {
        let (Some(i), Some(b)) = (self.shown_part(), self.dv.resize) else { return };
        let picks = self.picked_contours();
        if b.by == 0.0 || picks.is_empty() {
            return;
        }
        if let Ok(p) = resize::preview(&self.parts[i], &picks, resize::Size::Offset(b.by), b.same, self.unit()) {
            let line = |pts: &Vec<P>| map.line(painter, pts, true, egui::Stroke::new(1.6, colour));
            p.after.iter().for_each(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nest::{Part, Shape};

    /// The real window and drawing, driven by clicks and typing.
    struct Screen {
        ctx: egui::Context,
        nodes: Vec<(egui::accesskit::NodeId, egui::accesskit::Node)>,
        time: f64,
    }

    impl Screen {
        fn frame(&mut self, a: &mut App, events: Vec<egui::Event>) {
            self.time += 0.1;
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 880.0))), time: Some(self.time), events, ..Default::default() };
            let mut out = self.ctx.run_ui(input, |ui| a.desktop_frame(ui));
            out.textures_delta.clear();
            self.nodes = out.platform_output.accesskit_update.unwrap().nodes;
        }

        fn click(&mut self, a: &mut App, pos: egui::Pos2) {
            self.frame(a, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.frame(a, vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }]);
            }
            for _ in 0..6 {
                self.frame(a, vec![]);
            }
        }

        /// The middle of the last thing drawn (the window is over the ribbon)
        /// with this role and name or value.
        fn find(&self, role: egui::accesskit::Role, what: &str) -> egui::Pos2 {
            let r = self.nodes.iter().rev().filter(|(_, n)| n.role() == role && (n.label() == Some(what) || n.value() == Some(what))).find_map(|(_, n)| n.bounds());
            let r = r.unwrap_or_else(|| panic!("no {what}"));
            egui::pos2((r.x0 + r.x1) as f32 / 2.0, (r.y0 + r.y1) as f32 / 2.0)
        }

        fn type_in(&mut self, a: &mut App, box_at: egui::Pos2, text: &str) {
            self.click(a, box_at);
            self.frame(a, vec![egui::Event::Text(text.into())]);
            for pressed in [true, false] {
                self.frame(a, vec![egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE }]);
            }
            for _ in 0..4 {
                self.frame(a, vec![]);
            }
        }
    }

    #[test]
    fn click_a_hole_type_twenty_thou_and_resize_it() {
        use egui::accesskit::Role;
        let mut a = App::new(Some("demo.png".into()));
        a.cfg.nesting.units = LenUnit::Inch;
        a.parts = vec![Part { name: "DEMO-001".into(), shape: Shape::Flange, w: 200.0, h: 200.0, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        a.run_nesting();
        a.open_part(0);
        let mut s = Screen { ctx: egui::Context::default(), nodes: vec![], time: 0.0 };
        s.ctx.enable_accesskit();
        for _ in 0..10 {
            s.frame(&mut a, vec![]);
        }
        let at = s.find(Role::Button, "Resize");
        s.click(&mut a, at);
        assert_eq!(a.dv.resize, Some(ResizeBox::default()));
        let sizes = |a: &App| contours::list(&a.parts[0]).iter().map(|c| resize::diameter(&c.pts).unwrap_or(0.0)).collect::<Vec<_>>();
        let was = sizes(&a);
        let edge = contours::list(&a.parts[0])[0].pts[0];
        let f = a.part_frame.unwrap();
        s.click(&mut a, f.view.map(f.rect).pt(edge));
        assert_eq!(a.picked_contours(), [0]);
        // The change and the offset box both show 0 in; the change is the first.
        let mut zero: Vec<_> = s.nodes.iter().filter(|(_, n)| n.role() == Role::SpinButton).filter_map(|(_, n)| n.bounds()).map(|r| egui::pos2((r.x0 + r.x1) as f32 / 2.0, (r.y0 + r.y1) as f32 / 2.0)).filter(|p| s.ctx.layer_id_at(*p).is_some_and(|l| l.id == egui::Id::unique("Resize"))).collect();
        zero.sort_by(|p, q| p.y.total_cmp(&q.y));
        assert_eq!(zero.len(), 3, "new diameter, change and offset");
        s.type_in(&mut a, zero[1], "0.020");
        assert!((a.dv.resize.unwrap().by - 0.254).abs() < 1e-9, "{:?}", a.dv.resize);
        assert_eq!(sizes(&a), was, "nothing is cut differently until Resize");
        let same = s.nodes.iter().find(|(_, n)| n.role() == Role::CheckBox && n.label().is_some_and(|l| l.starts_with("All the same holes"))).and_then(|(_, n)| n.bounds()).unwrap();
        s.click(&mut a, egui::pos2(same.x0 as f32 + 8.0, (same.y0 + same.y1) as f32 / 2.0));
        assert!(a.dv.resize.unwrap().same);
        let buttons: Vec<egui::Pos2> = s.nodes.iter().filter(|(_, n)| n.role() == Role::Button && n.label() == Some("Resize")).filter_map(|(_, n)| n.bounds()).map(|r| egui::pos2((r.x0 + r.x1) as f32 / 2.0, (r.y0 + r.y1) as f32 / 2.0)).collect();
        let go = buttons.into_iter().find(|p| s.ctx.layer_id_at(*p).is_some_and(|l| l.id == egui::Id::unique("Resize"))).expect("the window's own button");
        s.click(&mut a, go);
        let now = sizes(&a);
        let same_as_first = was.iter().filter(|d| (*d - was[0]).abs() < 1e-6).count();
        assert!(same_as_first > 1);
        for (w, n) in was.iter().zip(&now) {
            let grew = if (w - was[0]).abs() < 1e-6 { 0.508 } else { 0.0 };
            assert!((n - w - grew).abs() < 1e-6, "{w} → {n}");
        }
        assert_eq!(a.dv.resize.unwrap().by, 0.0);
    }

    #[test]
    fn resizing_the_picked_hole_keeps_it_picked_and_is_one_undo_step() {
        let mut a = App::new(None);
        a.parts = vec![Part { name: "DEMO-001".into(), shape: Shape::Flange, w: 200.0, h: 200.0, qty: 1, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        a.run_nesting();
        a.open_part(0);
        a.dv.resize = Some(ResizeBox { by: 0.254, same: false });
        a.resize_picked();
        assert!(a.status.contains("Name the contours"), "{}", a.status);
        a.sel_elems = vec![0];
        let k = a.picked_contours();
        let size = |a: &App| resize::diameter(&contours::list(&a.parts[0])[k[0]].pts).unwrap();
        let was = size(&a);
        a.resize_picked();
        assert!((size(&a) - was - 0.508).abs() < 1e-6, "{}", a.status);
        assert_eq!((a.picked_contours(), a.dv.resize.unwrap().by), (k.clone(), 0.0));
        // Pressed again, it adds nothing.
        a.resize_picked();
        assert!((size(&a) - was - 0.508).abs() < 1e-6);
        a.undo();
        assert!((size(&a) - was).abs() < 1e-6);
    }
}
