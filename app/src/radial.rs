//! A circular tool menu on the canvas, like a CAD program's mouse gestures:
//! press the right mouse button (or S) and eight tools appear in a ring.
//! - Flick: keep the right button down, move toward a tool, let go — it runs.
//! - Click: a plain right-click leaves the ring open; click a tool to run it,
//!   click the middle, press Esc or right-click again to close it.
//!
//! The ring shows the tools for where it was opened (QR1): the Part view's
//! technology tools, the moving tools on a part on the sheet, or the sheet
//! tools on empty sheet. A tool found in several rings keeps its direction in
//! each (QR2), and a tool that can't run is greyed, never moved.

use crate::nest::P;
use crate::theme::th;
use crate::ui_parts::{draw_icon_with, with_alpha, Icon};
use crate::{App, Screen};
use eframe::egui;
use egui::{Align2, Color32, CornerRadius, FontId, Id, Order, PointerButton, Pos2, Rect, Sense, Shape as EShape, Stroke, Vec2};

/// Ring size (screen pixels).
const INNER: f32 = 30.0;
const OUTER: f32 = 120.0;
const ICON_R: f32 = 80.0;
/// Moving at least this far with the button held makes it a flick.
const FLICK: f32 = 26.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    // Part view (technology).
    LeadAuto,
    LeadOnElement,
    JointsAuto,
    JointOnElement,
    PlaceText,
    TextOnElement,
    Loops,
    // A part on the sheet.
    Turn,
    TurnBack,
    CopyHere,
    MirrorLr,
    MirrorTb,
    Delete,
    // Empty sheet.
    RenestSheet,
    NextSheet,
    PrevSheet,
    CutOff,
    Stock,
    // Shared, at the same place in every ring that has them (QR2).
    Undo,
    Redo,
    FitView,
}

/// Which ring opens (QR1): decided by where the right-click landed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ring {
    /// The Part view: technology on the part and its elements.
    Part,
    /// On a part on the sheet: move, turn, mirror, copy, delete the selection.
    OnPart,
    /// On empty sheet: the sheet and the view.
    Sheet,
}

impl Ring {
    /// The tools clockwise from the top (N, NE, E, SE, S, SW, W, NW).
    pub fn slots(self) -> [Act; 8] {
        use Act::*;
        match self {
            Ring::Part => [LeadAuto, LeadOnElement, JointsAuto, JointOnElement, PlaceText, TextOnElement, Loops, FitView],
            Ring::OnPart => [Turn, TurnBack, CopyHere, MirrorTb, MirrorLr, Undo, Delete, FitView],
            Ring::Sheet => [RenestSheet, Redo, NextSheet, CutOff, Stock, Undo, PrevSheet, FitView],
        }
    }
}

impl Act {
    /// The tool's hover text, its short name on the ring ("here" = on the
    /// selected element) and its icon.
    fn info(self) -> (&'static str, &'static str, Icon) {
        match self {
            Act::LeadAuto => ("Automatic lead-ins", "Auto leads", Icon::LeadIn),
            Act::LeadOnElement => ("Put a lead-in exactly where you right-clicked (every piece of this part type gets it)", "Lead here", Icon::PlaceLead),
            Act::JointsAuto => ("Automatic micro-joints", "Auto joints", Icon::Joint),
            Act::JointOnElement => ("Place a micro-joint on this element (every piece of this part type gets it)", "Joint here", Icon::PlaceJoint),
            Act::PlaceText => ("Place text", "Add text", Icon::Text),
            Act::TextOnElement => ("Text on element", "Text here", Icon::TextOnEdge),
            Act::Loops => ("Automatic loops", "Auto loops", Icon::Loop),
            // The next allowed turn is counter-clockwise, the way back clockwise.
            Act::Turn => ("Turn to the next allowed angle", "Turn", Icon::RotateLeft),
            Act::TurnBack => ("Turn back to the previous angle", "Turn back", Icon::Rotate),
            Act::CopyHere => ("Copy — click to drop it", "Copy", Icon::Copy),
            Act::MirrorLr => ("Mirror left ↔ right", "Mirror ↔", Icon::Mirror),
            Act::MirrorTb => ("Mirror top ↕ bottom", "Mirror ↕", Icon::MirrorTb),
            Act::Delete => ("Take off the sheet", "Delete", Icon::Remove),
            Act::RenestSheet => ("Re-nest this sheet (its parts only)", "Re-nest sheet", Icon::NestSheet),
            Act::NextSheet => ("Next sheet", "Next sheet", Icon::Next),
            Act::PrevSheet => ("Previous sheet", "Prev sheet", Icon::Prev),
            Act::CutOff => ("Cut off the leftover as a remnant", "Cut off", Icon::CutLine),
            Act::Stock => ("Sheet stock — put a sheet or remnant on this sheet", "Sheet stock", Icon::Stock),
            Act::Undo => ("Undo", "Undo", Icon::Undo),
            Act::Redo => ("Redo", "Redo", Icon::Redo),
            Act::FitView => ("Fit view", "Fit", Icon::Fit),
        }
    }
    pub fn label(self) -> &'static str {
        self.info().0
    }
    /// Short name on the ring ("here" = on the selected element).
    fn short(self) -> &'static str {
        self.info().1
    }
    fn icon(self) -> Icon {
        self.info().2
    }
    /// Element tools work on the selected line/arc in the Part view.
    fn on_element(self) -> bool {
        matches!(self, Act::LeadOnElement | Act::JointOnElement | Act::TextOnElement)
    }
}

/// A click menu needs all eight tools on screen. A held gesture still
/// measures from the press, even in a corner. The pick on the drawing
/// never moves with the menu.
fn menu_center(pick: Pos2, held: bool, screen: Rect) -> Pos2 {
    if held { return pick; }
    let radius = OUTER + 8.0;
    let fit = |p: f32, lo: f32, hi: f32| {
        if hi - lo >= 2.0 * radius { p.clamp(lo + radius, hi - radius) } else { (lo + hi) * 0.5 }
    };
    Pos2::new(fit(pick.x, screen.left(), screen.right()), fit(pick.y, screen.top(), screen.bottom()))
}

/// Which slot a pointer offset from the centre points at (None in the middle).
pub fn slot_at(d: Vec2) -> Option<usize> {
    if d.length() < INNER {
        return None;
    }
    // Screen y grows downwards; slot 0 is straight up, then clockwise.
    let a = d.y.atan2(d.x).to_degrees() + 90.0;
    Some(((a / 45.0).round() as i32).rem_euclid(8) as usize)
}

#[derive(Clone, Copy, Debug)]
pub struct Radial {
    pub center: Pos2,
    pub opened: f64,
    /// The right button is still down since it opened (a flick is possible).
    pub held: bool,
    /// A text on the part under the pointer when the ring opened (Text edits it).
    pub text_under: Option<usize>,
    /// Which tools it shows.
    pub ring: Ring,
    /// Where it opened on the sheet (mm), for Copy.
    pub at: Option<P>,
}

impl Radial {
    pub fn new(center: Pos2, ring: Ring) -> Radial {
        Radial { center, opened: -1.0, held: false, text_under: None, ring, at: None }
    }
}

impl App {
    /// Right button pressed (or S) over a hovered canvas.
    pub fn radial_trigger(&self, ui: &egui::Ui) -> bool {
        // Not while parts are being dragged or carried (right-click cancels a carry).
        if self.radial.is_some() || self.dock.dragging.is_some() || self.drag.is_some() || self.turn_drag.is_some() || self.carry.is_some() {
            return false;
        }
        let right = ui.input(|i| i.pointer.button_pressed(PointerButton::Secondary));
        let s_key = crate::design::workspace_keys(ui.ctx()) && ui.input(|i| i.key_pressed(egui::Key::S) && i.modifiers.is_none());
        right || s_key
    }

    pub fn open_radial(&mut self, ctx: &egui::Context, at: Pos2, ring: Ring) {
        // A quick click may arrive as press and release in one frame.
        // Handle that release as the end of this opening gesture.
        let held = ctx.input(|i| i.pointer.button_pressed(PointerButton::Secondary) || i.pointer.button_down(PointerButton::Secondary));
        self.radial = Some(Radial { opened: ctx.input(|i| i.time), held, ..Radial::new(at, ring) });
        self.placing_text = false;
    }

    fn sheet_len(&self) -> usize {
        self.result.sheets.get(self.cur_sheet).map_or(0, |s| s.len())
    }

    pub(crate) fn radial_enabled(&self, a: Act) -> bool {
        let in_part = self.screen == Screen::Part;
        let has_sel = !in_part && !self.selection().is_empty();
        match a {
            Act::FitView | Act::Stock => true,
            Act::PlaceText => in_part,
            a if a.on_element() => in_part && !self.sel_elems.is_empty(),
            Act::LeadAuto | Act::JointsAuto | Act::Loops => !self.tech_targets().is_empty(),
            // Greyed when the selection's rotations don't allow it (QR2).
            Act::Turn | Act::TurnBack => has_sel && self.can_step_turn(a == Act::TurnBack),
            Act::MirrorLr | Act::MirrorTb => {
                has_sel && self.result.sheets.get(self.cur_sheet).is_some_and(|s| crate::engine::arrange::can_mirror(&self.parts, s, &self.selection(), a == Act::MirrorLr))
            }
            Act::CopyHere | Act::Delete => has_sel,
            Act::RenestSheet | Act::CutOff => self.sheet_len() > 0,
            Act::NextSheet => self.cur_sheet + 1 < self.result.sheets.len(),
            Act::PrevSheet => self.cur_sheet > 0,
            Act::Undo => !self.undo.is_empty(),
            Act::Redo => !self.redo.is_empty(),
            _ => false,
        }
    }

    fn radial_hint(&self, action: Act, rm: &Radial, enabled: bool) -> &'static str {
        if enabled {
            return if action == Act::PlaceText && rm.text_under.is_some() { "Edit this text" } else { action.label() };
        }
        match action {
            a if a.on_element() => "Right-click a line or arc to use this tool.",
            Act::Undo => "No changes to undo.",
            Act::Redo => "No changes to redo.",
            Act::NextSheet => "No more sheets after this one.",
            Act::PrevSheet => "No sheets before this one.",
            Act::RenestSheet | Act::CutOff => "Nest parts on this sheet first.",
            Act::Turn | Act::TurnBack => "Check the allowed angles for the selected parts.",
            Act::MirrorLr | Act::MirrorTb => "Check whether the selected parts allow this mirror direction.",
            _ => "Select a part first.",
        }
    }

    pub(crate) fn radial_run(&mut self, a: Act, rm: Radial) {
        match a {
            // On a part, the ring works on that part type (the ribbon's
            // "Apply to" is for the ribbon), and says what it changed.
            Act::LeadAuto | Act::JointsAuto | Act::Loops => {
                let k = match a {
                    Act::LeadAuto => crate::techui::TechRerun::AutoLeads,
                    Act::JointsAuto => crate::techui::TechRerun::AutoJoints,
                    _ => crate::techui::TechRerun::AutoLoops,
                };
                let keep = self.tech_all;
                if self.sel_part.is_some_and(|i| i < self.parts.len()) {
                    self.tech_all = false;
                }
                self.run_tech(k);
                self.tech_all = keep;
            }
            Act::LeadOnElement => self.lead_here(),
            Act::JointOnElement => self.joint_on_elements(),
            // The text tools open the quick editor, ready to type.
            Act::PlaceText => match (rm.text_under, self.shown_part()) {
                (Some(k), Some(p)) => self.edit_text_at(rm.center, p, k),
                _ => self.open_text_editor(rm.center, crate::textedit::TextTarget::New { on_element: false }),
            },
            Act::TextOnElement => self.open_text_editor(rm.center, crate::textedit::TextTarget::New { on_element: true }),
            Act::Turn => self.rotate_selected(),
            Act::TurnBack => self.turn_back_selected(),
            Act::CopyHere => {
                if let Some(w) = rm.at {
                    self.start_carry_copy(w);
                }
            }
            Act::MirrorLr => self.mirror_selected(true),
            Act::MirrorTb => self.mirror_selected(false),
            Act::Delete => self.remove_selected(),
            Act::RenestSheet => self.renest_sheet(),
            Act::NextSheet => self.select_sheet(self.cur_sheet + 1),
            Act::PrevSheet => self.select_sheet(self.cur_sheet.saturating_sub(1)),
            Act::CutOff => self.auto_remnant_edge(),
            Act::Stock => self.stockui.open = true,
            Act::Undo => self.undo(),
            Act::Redo => self.redo(),
            Act::FitView => {
                if self.screen == Screen::Part {
                    // Like the zoom bar's Fit: the view before is kept (V3).
                    self.zoom_part(None);
                } else {
                    self.sheet_view = crate::view::ViewState::Fit;
                }
            }
        }
    }

    /// Draw the ring and handle flicks and clicks. Call once per frame, after the canvas.
    pub fn radial_ui(&mut self, ctx: &egui::Context) {
        let Some(rm) = self.radial else { return };
        let slots = rm.ring.slots();
        let c = menu_center(rm.center, rm.held, ctx.content_rect());
        let p = ctx.pointer_latest_pos().unwrap_or(c);
        let d = p - c;
        let enabled = slots.map(|action| self.radial_enabled(action));
        // Only a held flick can run a tool beyond its drawn wedge.
        let reach = if rm.held { OUTER * 1.6 } else { OUTER };
        let pointed = slot_at(d).filter(|_| d.length() <= reach);
        let hover = pointed.filter(|&k| enabled[k]);
        let (right_up, left_click, right_click, esc) = ctx.input(|i| {
            (
                i.pointer.button_released(PointerButton::Secondary),
                i.pointer.button_pressed(PointerButton::Primary),
                i.pointer.button_pressed(PointerButton::Secondary),
                i.key_pressed(egui::Key::Escape),
            )
        });

        // Draw.
        let t = ((ctx.input(|i| i.time) - rm.opened) / 0.12).clamp(0.0, 1.0) as f32;
        let ease = 1.0 - (1.0 - t).powi(3);
        let scale = 0.7 + 0.3 * ease;
        let rect = Rect::from_center_size(c, Vec2::splat(OUTER * 2.0 + 40.0));
        egui::Area::new(Id::unique("radial_menu")).order(Order::Foreground).fixed_pos(rect.min).constrain(false).show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(rect.size(), Sense::click_and_drag());
            let painter = ui.painter_at(r.expand(4.0));
            let th = th();
            // Nearly opaque, so busy geometry under the ring doesn't show through.
            let alpha = (252.0 * ease) as u8;
            painter.circle_filled(c + Vec2::new(0.0, 6.0), OUTER * scale + 2.0, Color32::from_black_alpha((60.0 * ease) as u8));
            painter.circle_filled(c, OUTER * scale, with_alpha(th.panel, alpha));
            painter.circle_stroke(c, OUTER * scale, Stroke::new(1.0, with_alpha(th.border, alpha)));
            let wedge = |k: usize, col: Color32| {
                let mid = (k as f32 * 45.0 - 90.0).to_radians();
                let mut mesh = egui::Mesh::default();
                let steps = 12;
                for s in 0..=steps {
                    let a = mid - 22.5f32.to_radians() + 45f32.to_radians() * s as f32 / steps as f32;
                    let u = Vec2::new(a.cos(), a.sin());
                    mesh.colored_vertex(c + u * INNER * scale, col);
                    mesh.colored_vertex(c + u * OUTER * scale, col);
                }
                for s in 0..steps as u32 {
                    let i = s * 2;
                    mesh.add_triangle(i, i + 1, i + 2);
                    mesh.add_triangle(i + 1, i + 3, i + 2);
                }
                painter.add(EShape::mesh(mesh));
            };
            // Highlight the wedge being pointed at.
            if let Some(k) = hover {
                let fill = if slots[k] == Act::Delete { th.danger_bg } else { th.accent_soft };
                wedge(k, with_alpha(fill, alpha));
            }
            // Dividers between the tools.
            for k in 0..8 {
                let a = (k as f32 * 45.0 - 90.0 + 22.5).to_radians();
                let u = Vec2::new(a.cos(), a.sin());
                painter.line_segment([c + u * (INNER + 4.0) * scale, c + u * (OUTER - 6.0) * scale], Stroke::new(1.0, with_alpha(th.border, (160.0 * ease) as u8)));
            }
            // Tools.
            for (k, a) in slots.iter().enumerate() {
                let ang = (k as f32 * 45.0 - 90.0).to_radians();
                let pos = c + Vec2::new(ang.cos(), ang.sin()) * ICON_R * scale;
                let en = enabled[k];
                let hot = hover == Some(k);
                let ir = Rect::from_center_size(pos - Vec2::new(0.0, 7.0), Vec2::splat(24.0));
                let accent = if !en { with_alpha(th.text_dim, 168) } else if *a == Act::Delete { th.danger_fg } else { th.accent_fg };
                let ink = if en && !hot { th.text } else { accent };
                draw_icon_with(&painter, ir, a.icon(), ink, accent, false);
                painter.text(pos + Vec2::new(0.0, 14.0), Align2::CENTER_CENTER, self.radial_short(*a, &rm), crate::design::weight(ui, 11.5), ink);
            }
            // Closing is always available. Keep Esc visible while pointing at a tool.
            let middle = d.length() < INNER;
            let fill = if middle { th.hover } else { th.pane_header };
            painter.circle_filled(c, INNER * scale, with_alpha(fill, alpha));
            painter.circle_stroke(c, INNER * scale, Stroke::new(1.0, with_alpha(th.border, alpha)));
            let x = c - Vec2::new(0.0, 7.0);
            let k = 4.5 * scale;
            let ink = if middle { th.accent_fg } else { th.text_dim };
            let st = Stroke::new(1.6, ink);
            painter.line_segment([x + Vec2::new(-k, -k), x + Vec2::new(k, k)], st);
            painter.line_segment([x + Vec2::new(-k, k), x + Vec2::new(k, -k)], st);
            painter.text(c + Vec2::new(0.0, 8.0), Align2::CENTER_CENTER, "Esc", FontId::proportional(11.0), ink);
            if rm.held && d.length() > 4.0 {
                painter.line_segment([c, p], Stroke::new(2.0, with_alpha(th.accent, 180)));
            }
            if let Some(k) = pointed {
                let label = self.radial_hint(slots[k], &rm, enabled[k]);
                let galley = painter.layout(label.to_string(), FontId::proportional(12.0), Color32::WHITE, 290.0);
                let size = galley.size() + Vec2::new(20.0, 10.0);
                let mut at = c + Vec2::new(-size.x / 2.0, OUTER * scale + 5.0);
                let screen = ctx.content_rect().shrink(4.0);
                if at.y + size.y > screen.bottom() {
                    at.y = c.y - OUTER * scale - size.y - 5.0;
                }
                let tip = Rect::from_min_size(at.min(screen.max - size).max(screen.min), size);
                // The hint can extend beyond the ring's hit area, especially
                // when the action also explains which pieces it affects.
                let mut painter = painter.clone();
                painter.set_clip_rect(screen);
                painter.rect_filled(tip, CornerRadius::same(6), th.overlay);
                painter.galley(tip.min + Vec2::new(10.0, 5.0), galley, Color32::WHITE);
            }
        });
        if t < 1.0 { ctx.request_repaint(); }

        // Input.
        let run = |me: &mut App, k: Option<usize>| {
            me.radial = None;
            if let Some(k) = k {
                me.radial_run(slots[k], rm);
            }
        };
        if esc {
            self.radial = None;
        } else if rm.held && right_up {
            if d.length() >= FLICK && hover.is_some() {
                run(self, hover); // a flick
            } else {
                // A plain right-click: keep the ring open for a click.
                if let Some(r) = self.radial.as_mut() {
                    r.held = false;
                }
            }
        } else if !rm.held && (left_click || right_click) {
            run(self, if left_click { hover } else { None });
        }
    }

    /// The name under a tool, which for some tools shows their state.
    fn radial_short(&self, a: Act, rm: &Radial) -> &'static str {
        match a {
            Act::PlaceText if rm.text_under.is_some() => "Edit text",
            _ => a.short(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Up-left in every ring.
    const FIT_SLOT: usize = 7;
    /// Down-left in every ring that has it.
    const UNDO_SLOT: usize = 5;

    #[test]
    fn manual_commands_show_the_effect_on_the_selected_edge() {
        assert!(Act::LeadOnElement.icon() == Icon::PlaceLead);
        assert!(Act::JointOnElement.icon() == Icon::PlaceJoint);
        assert!(Act::TextOnElement.icon() == Icon::TextOnEdge);
        assert!(Act::JointOnElement.icon() != Act::JointsAuto.icon());
        assert!(Act::TextOnElement.icon() != Act::PlaceText.icon());
    }

    #[test]
    fn every_tool_fits_after_a_click_but_a_flick_starts_at_the_pick() {
        let screen = Rect::from_min_size(Pos2::new(5.0, 10.0), Vec2::new(900.0, 680.0));
        for pick in [screen.left_top(), screen.right_bottom(), screen.left_bottom(), screen.right_top(), screen.center()] {
            let c = menu_center(pick, false, screen);
            assert!(screen.contains_rect(Rect::from_center_size(c, Vec2::splat(2.0 * OUTER))));
            assert_eq!(menu_center(pick, true, screen), pick);
        }
        let tiny = Rect::from_min_size(Pos2::ZERO, Vec2::splat(40.0));
        assert_eq!(menu_center(tiny.max, false, tiny), tiny.center());
    }

    #[test]
    fn a_quick_right_click_opens_the_ring_and_a_click_outside_cancels_it() {
        let mut app = App::new(None);
        let ctx = egui::Context::default();
        let pick = Pos2::new(880.0, 660.0);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 680.0));
        let click = |pos, button| [true, false].map(|pressed| egui::Event::PointerButton { pos, button, pressed, modifiers: egui::Modifiers::NONE });
        let events = click(pick, PointerButton::Secondary).to_vec();
        ctx.run_pass(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |c| {
            app.open_radial(c, pick, Ring::Sheet);
            app.radial_ui(c);
        }).textures_delta.clear();
        let rm = app.radial.unwrap();
        assert_eq!(rm.center, pick);
        assert!(!rm.held);
        // Below the circle would otherwise select Sheet stock.
        let p = Pos2::new(350.0, 320.0);
        app.radial = Some(Radial::new(p, Ring::Sheet));
        let events = click(p + Vec2::new(0.0, OUTER + 10.0), PointerButton::Primary).to_vec();
        ctx.run_pass(egui::RawInput { events, ..Default::default() }, |c| app.radial_ui(c)).textures_delta.clear();
        assert!(app.radial.is_none());
        assert!(!app.stockui.open);
    }

    #[test]
    fn directions_map_to_the_eight_slots() {
        assert_eq!(slot_at(Vec2::new(0.0, -60.0)), Some(0)); // up: lead-ins
        assert_eq!(slot_at(Vec2::new(60.0, 0.0)), Some(2)); // right
        assert_eq!(slot_at(Vec2::new(0.0, 60.0)), Some(4)); // down
        assert_eq!(slot_at(Vec2::new(-60.0, 0.0)), Some(6)); // left
        assert_eq!(slot_at(Vec2::new(-42.0, -42.0)), Some(7)); // up-left
        assert_eq!(slot_at(Vec2::new(5.0, 5.0)), None); // the middle cancels
        assert_eq!(Ring::Part.slots()[4], Act::PlaceText);
    }

    #[test]
    fn shared_tools_keep_their_direction_in_every_ring() {
        // QR2: a tool in several rings sits in the same slot in each.
        let rings = [Ring::Part, Ring::OnPart, Ring::Sheet];
        for a in rings.iter().flat_map(|r| r.slots()) {
            let at: Vec<usize> = rings.iter().filter_map(|r| r.slots().iter().position(|&b| b == a)).collect();
            assert!(at.windows(2).all(|w| w[0] == w[1]), "{a:?} moves between rings: {at:?}");
        }
        for r in rings {
            assert_eq!(r.slots()[FIT_SLOT], Act::FitView);
        }
        assert_eq!(Ring::OnPart.slots()[UNDO_SLOT], Act::Undo);
        assert_eq!(Ring::Sheet.slots()[UNDO_SLOT], Act::Undo);
        // No tool twice in one ring.
        for r in rings {
            let s = r.slots();
            for i in 0..8 {
                assert!(!s[i + 1..].contains(&s[i]), "{r:?} has {:?} twice", s[i]);
            }
        }
    }

    #[test]
    fn element_tools_need_a_selected_element() {
        let mut a = App::new(None);
        a.open_part(3);
        assert!(!a.radial_enabled(Act::LeadOnElement));
        a.sel_elems = vec![0];
        assert!(a.radial_enabled(Act::LeadOnElement));
        assert!(a.radial_enabled(Act::FitView));
        a.radial_run(Act::LeadAuto, Radial::new(Pos2::ZERO, Ring::Part));
        assert!(a.parts[3].tech.is_some_and(|t| t.corner_start));
    }
}
