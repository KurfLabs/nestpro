//! Compact controls shared by the ribbon, lists and drawing overlays.
//! UX1, UX6: draw at the actual control size, independent of installed fonts.
use crate::engine::arrange::Dir;
use crate::theme::th;
use egui::{Color32, Painter, Pos2, Rect, Response, Shape, Stroke, Ui, Vec2, vec2};

#[derive(Clone, Copy)]
pub enum Mark {
    Arrow(Dir),
    Slide(Dir),
    Chevron(Dir),
    /// Spread toward a side: the side that stays, then a double arrow (HM22).
    Spread(Dir),
    /// Explode from the middle / pull back in (HM22, HM25).
    Explode,
    PullIn,
    List,
    Tiles,
    Settings,
    Origin,
    Check,
    Refresh,
    Swap,
    Reset,
    PreviousView,
    Sheet,
    Tube,
    Search,
}

impl Mark {
    pub fn atom(self, size: f32) -> egui::Atom<'static> {
        egui::Atom::paint(Vec2::splat(size), move |ui, a| {
            self.paint(ui.painter(), a.rect, a.fallback_text_color, th().accent_fg);
        })
    }

    pub fn paint(self, p: &Painter, rect: Rect, ink: Color32, accent: Color32) {
        let center = rect.center();
        let scale = rect.width().min(rect.height()) / 20.0;
        let v = |x: f32, y: f32| center + vec2(x, y) * scale;
        let s = Stroke::new((1.9 * scale).max(1.35), ink);
        let a = Stroke::new(s.width, accent);
        let line = |pts: &[Pos2], stroke| {
            p.add(Shape::line(pts.to_vec(), stroke));
        };
        match self {
            Self::Arrow(d) | Self::Slide(d) | Self::Chevron(d) => {
                let [x, y] = d.u();
                let along = vec2(x as f32, -y as f32) * scale;
                let across = along.rot90();
                let at = |u: f32, w: f32| center + along * u + across * w;
                let tip = match self {
                    Self::Slide(_) => {
                        p.line_segment([at(7.5, -7.0), at(7.5, 7.0)], a);
                        3.5
                    }
                    Self::Chevron(_) => 2.5,
                    _ => 7.0,
                };
                if !matches!(self, Self::Chevron(_)) {
                    p.line_segment([at(-7.5, 0.0), at(tip, 0.0)], s);
                }
                line(&[at(tip - 5.0, -5.0), at(tip, 0.0), at(tip - 5.0, 5.0)], s);
            }
            Self::Spread(d) => {
                let [x, y] = d.u();
                let along = vec2(x as f32, -y as f32) * scale;
                let across = along.rot90();
                let at = |u: f32, w: f32| center + along * u + across * w;
                // The column that stays, then the others moving off.
                p.line_segment([at(-8.0, -7.0), at(-8.0, 7.0)], a);
                p.line_segment([at(-4.5, 0.0), at(7.5, 0.0)], s);
                line(&[at(-1.0, -4.5), at(3.5, 0.0), at(-1.0, 4.5)], s);
                line(&[at(3.0, -4.5), at(7.5, 0.0), at(3.0, 4.5)], s);
            }
            Self::Explode | Self::PullIn => {
                p.rect_filled(Rect::from_center_size(center, Vec2::splat(3.6 * scale)), 1, accent);
                for d in [Dir::Left, Dir::Right, Dir::Down, Dir::Up] {
                    let [x, y] = d.u();
                    let along = vec2(x as f32, -y as f32) * scale;
                    let across = along.rot90();
                    let at = |u: f32, w: f32| center + along * u + across * w;
                    p.line_segment([at(4.0, 0.0), at(9.0, 0.0)], s);
                    let tip = if matches!(self, Self::Explode) { 9.0 } else { 4.0 };
                    let back = if matches!(self, Self::Explode) { -2.8 } else { 2.8 };
                    line(&[at(tip + back, -2.8), at(tip, 0.0), at(tip + back, 2.8)], s);
                }
            }
            Self::Sheet => {
                p.rect_stroke(Rect::from_min_max(v(-8.0, -7.0), v(8.0, 7.0)), 2, s, egui::StrokeKind::Middle);
                p.circle_stroke(v(-3.0, -2.0), 1.6 * scale, a);
                line(&[v(4.0, -2.0), v(4.0, 3.0), v(-3.0, 3.0)], a);
            }
            Self::Tube => {
                line(&[v(-8.0, -1.0), v(2.0, -8.0), v(8.0, -5.0), v(8.0, 2.0), v(-2.0, 9.0)], s);
                p.line_segment([v(-2.0, 2.0), v(8.0, -5.0)], s);
                line(&[v(-8.0, -1.0), v(-2.0, 2.0), v(-2.0, 9.0), v(-8.0, 6.0), v(-8.0, -1.0)], a);
            }
            Self::Search => {
                p.circle_stroke(v(-2.0, -2.0), 5.8 * scale, s);
                p.line_segment([v(2.2, 2.2), v(8.0, 8.0)], s);
            }
            Self::List => {
                for y in [-6.0, 0.0, 6.0] {
                    p.circle_filled(v(-7.0, y), 1.6 * scale, ink);
                    p.line_segment([v(-3.0, y), v(8.0, y)], s);
                }
            }
            Self::Tiles => {
                for x in [-5.0, 5.0] {
                    for y in [-5.0, 5.0] {
                        p.rect_stroke(
                            Rect::from_center_size(v(x, y), Vec2::splat(6.5 * scale)),
                            1,
                            s,
                            egui::StrokeKind::Middle,
                        );
                    }
                }
            }
            Self::Settings => {
                for (x, y) in [(-3.0, -4.0), (3.0, 4.0)] {
                    p.line_segment([v(-9.0, y), v(x - 2.5, y)], s);
                    p.line_segment([v(x + 2.5, y), v(9.0, y)], s);
                    p.circle_stroke(v(x, y), 2.5 * scale, a);
                }
            }
            Self::Origin => {
                line(&[v(-5.0, 8.0), v(-5.0, -8.0), v(-2.0, -5.0)], s);
                line(&[v(-8.0, 5.0), v(8.0, 5.0), v(5.0, 2.0)], s);
                p.circle_filled(v(-5.0, 5.0), 2.5 * scale, accent);
            }
            Self::Check => line(&[v(-7.0, 0.0), v(-2.0, 5.0), v(7.0, -6.0)], s),
            Self::Swap => {
                for d in [-1.0, 1.0] {
                    let stroke = if d < 0.0 { s } else { a };
                    line(
                        &[
                            v(-8.0 * d, -3.0 * d),
                            v(8.0 * d, -3.0 * d),
                            v(3.5 * d, -7.5 * d),
                        ],
                        stroke,
                    );
                }
            }
            Self::PreviousView => {
                line(
                    &[
                        v(-5.0, -4.0),
                        v(-5.0, -8.0),
                        v(8.0, -8.0),
                        v(8.0, 7.0),
                        v(-5.0, 7.0),
                        v(-5.0, 4.0),
                    ],
                    s,
                );
                p.line_segment([v(4.0, 0.0), v(-9.0, 0.0)], a);
                line(&[v(-5.0, -4.0), v(-9.0, 0.0), v(-5.0, 4.0)], a);
            }
            Self::Refresh | Self::Reset => {
                let side = if matches!(self, Self::Refresh) {
                    1.0
                } else {
                    -1.0
                };
                let points = (0..=24)
                    .map(|i| {
                        let t = 0.12 + i as f32 * 5.38 / 24.0;
                        v(side * 7.0 * t.cos(), 7.0 * t.sin())
                    })
                    .collect();
                p.add(Shape::line(points, s));
                line(
                    &[
                        v(5.0 * side, -9.0),
                        v(5.0 * side, -5.0),
                        v(1.0 * side, -5.0),
                    ],
                    a,
                );
            }
        }
    }
}

/// A native selectable for keyboard navigation, with a painted view icon.
pub fn view_button(ui: &mut Ui, label: &str, mark: Mark, on: bool) -> Response {
    let col = if on { th().accent_fg } else { th().text_dim };
    ui.selectable_label(on, (mark.atom(16.0), egui::RichText::new(label).color(col)))
}

/// A square button whose accessible name doesn't rely on a symbol font.
pub fn mark_button(ui: &mut Ui, label: &str, mark: Mark, enabled: bool, size: f32) -> Response {
    let r = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding = Vec2::splat(3.0);
            ui.add_enabled(
                enabled,
                egui::Button::new(mark.atom(size - 8.0)).min_size(Vec2::splat(size)),
            )
        })
        .inner;
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    r
}

/// The drawing and sheet share zoom commands. Only the bottom group
/// differs, with sheet navigation or the last view of the open drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ViewAction { In, Out, Fit, Back, PrevSheet, NextSheet }

fn sheet_bar_width(canvas: Rect) -> f32 {
    if canvas.height() < 174.0 { 94.0 } else { 48.0 }
}

pub fn sheet_view(mut canvas: Rect) -> Rect {
    // The fit already has a 20 point margin on either side.
    canvas.max.x -= sheet_bar_width(canvas).min((canvas.width() - 64.0).max(0.0));
    canvas
}

/// UX10: annotations and floating controls stay off the zoom and sheet
/// navigation buttons. This never changes the drawing's hit area or scale.
pub fn sheet_overlay(mut canvas: Rect) -> Rect {
    canvas.max.x -= (sheet_bar_width(canvas) + 14.0).min((canvas.width() - 24.0).max(0.0));
    canvas.shrink(4.0)
}

/// Prefer above and to the right of the pointer, then switch sides near
/// the drawing edge. Keep the same gap after moving to the other side.
pub fn near_pointer(bounds: Rect, at: Pos2, size: Vec2) -> Rect {
    let x = if at.x + size.x + 16.0 <= bounds.right() { at.x + 16.0 } else { at.x - size.x - 16.0 };
    let y = if at.y - size.y - 12.0 >= bounds.top() { at.y - size.y - 12.0 } else { at.y + 12.0 };
    let pos = Pos2::new(x, y).clamp(bounds.min, (bounds.max - size).max(bounds.min));
    Rect::from_min_size(pos, size)
}

/// The same readout follows a placement, a pattern or a turn. Keep the
/// outline on the actual part even when the text has to change sides.
pub fn sheet_readout(p: &Painter, at: Pos2, text: String, tone: crate::design::Tone) {
    let bounds = sheet_overlay(p.clip_rect());
    if bounds.width() < 36.0 || bounds.height() < 18.0 { return; }
    let (bg, ink) = tone.colors();
    let galley = p.layout(text, egui::FontId::proportional(12.5), ink, (bounds.width() - 18.0).min(358.0));
    let size = galley.size() + vec2(16.0, 8.0);
    let rect = near_pointer(bounds, at, size);
    if !bounds.expand(0.5).contains_rect(rect) || crate::design::window_over(p.ctx(), rect) { return; }
    let p = p.with_clip_rect(bounds);
    p.rect_filled(rect.translate(vec2(0.0, 2.0)), 6, Color32::from_black_alpha(70));
    p.rect_filled(rect, 6, bg);
    p.rect_stroke(rect, 6, Stroke::new(1.0, ink.gamma_multiply(0.5)), egui::StrokeKind::Inside);
    p.galley(rect.min + vec2(8.0, 4.0), galley, ink);
}

pub fn view_bar(ui: &mut Ui, canvas: Rect, zoom: String, sheet: Option<(usize, usize)>) -> Option<ViewAction> {
    use egui::{Align2, FontId, Sense, StrokeKind, WidgetInfo};
    use ViewAction::*;
    let (idx, count) = sheet.unwrap_or_default();
    let (back, back_tip) = if sheet.is_some() { (PrevSheet, "Previous sheet") } else { (Back, "Previous view") };
    let page = format!("{} / {count}", if count == 0 { 0 } else { idx + 1 });
    let items = [
        (Some(In), "+", "Zoom in (scroll up)", true, 32.0),
        (None, zoom.as_str(), "Zoom relative to Fit", false, 22.0),
        (Some(Out), "−", "Zoom out (scroll down)", true, 32.0),
        (Some(Fit), "Fit", "Fit to view. Pan with the middle mouse button or Space + drag.", true, 32.0),
        (Some(back), "", back_tip, sheet.is_none() || idx > 0, 30.0),
        (None, page.as_str(), "Current sheet / total sheets", false, 22.0),
        (Some(NextSheet), "", "Next sheet", idx + 1 < count, 30.0),
    ];
    let pages = sheet.is_some() && count > 0;
    let shown = &items[..if pages { 7 } else if sheet.is_none() { 5 } else { 4 }];
    // Use two short columns when a sheet toolbar would cover the ribbon
    // or tray. Keep the zoom controls together, and the page controls together.
    let width = if pages { sheet_bar_width(canvas) } else { 48.0 };
    let split = width > 48.0;
    let count = if split { 4 } else { shown.len() };
    let total = shown[..count].iter().map(|i| i.4).sum::<f32>() + 12.0;
    let scale = ((canvas.height() - 8.0) / total).clamp(0.55, 1.0);
    let size = vec2(width, total * scale);
    let bar = Rect::from_center_size(Pos2::new(canvas.right() - 12.0 - size.x / 2.0, canvas.center().y), size);
    let p = ui.painter_at(canvas);
    p.rect_filled(bar.translate(vec2(0.0, 3.0)), 11, Color32::from_black_alpha(60));
    p.rect_filled(bar, 11, th().overlay);
    p.rect_stroke(bar, 11, Stroke::new(1.0, Color32::from_white_alpha(44)), StrokeKind::Inside);
    let mut y = bar.top() + 6.0 * scale;
    let mut action = None;
    for (k, &(cmd, text, tip, enabled, height)) in shown.iter().enumerate() {
        if k == 4 && split {
            y = bar.top() + 6.0 * scale;
            p.vline(bar.center().x, bar.shrink(5.0).y_range(), Stroke::new(1.0, Color32::from_white_alpha(60)));
        }
        let x = if split && k >= 4 { bar.right() - 44.0 } else { bar.left() + 4.0 };
        let r = Rect::from_min_size(Pos2::new(x, y), vec2(40.0, height * scale));
        y += r.height();
        if k == 4 && !split {
            p.line_segment([r.left_top() + vec2(5.0, -1.0), r.right_top() - vec2(5.0, 1.0)], Stroke::new(1.0, Color32::from_white_alpha(60)));
        }
        let resp = ui.interact(r, ui.scope_id().with(("view_bar", sheet.is_some(), k)), if enabled { Sense::click() } else { Sense::hover() });
        if cmd.is_some() {
            resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, tip));
        }
        let hot = enabled && (resp.hovered() || resp.has_focus());
        if hot {
            p.rect_filled(r.shrink(1.0), 6, Color32::from_white_alpha(if resp.is_pointer_button_down_on() { 75 } else { 38 }));
            if resp.has_focus() { p.rect_stroke(r, 6, Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside); }
        }
        let col = if enabled { Color32::WHITE } else if cmd.is_none() { Color32::from_rgb(194, 214, 239) } else { Color32::from_white_alpha(110) };
        let icon = match cmd {
            Some(Back) => Some(Mark::PreviousView),
            Some(PrevSheet) => Some(Mark::Chevron(Dir::Left)),
            Some(NextSheet) => Some(Mark::Chevron(Dir::Right)),
            _ => None,
        };
        if let Some(icon) = icon {
            icon.paint(&p, Rect::from_center_size(r.center(), Vec2::splat(18.0)), col, col);
        } else {
            let font = if matches!(cmd, Some(In | Out)) { FontId::proportional(20.0) }
                else { crate::design::weight(ui, if text.chars().count() > 6 { 10.0 } else { 11.5 }) };
            let (label, cut) = crate::design::elide(ui, text, font.clone(), r.width());
            p.text(r.center(), Align2::CENTER_CENTER, label, font, col);
            if cut { resp.clone().on_hover_text(text); }
        }
        if resp.on_hover_text(tip).clicked() && enabled { action = cmd; }
    }
    action
}

pub fn settings_mark(p: &Painter, center: Pos2) {
    Mark::Settings.paint(
        p,
        Rect::from_center_size(center, Vec2::splat(16.0)),
        th().accent_fg,
        th().accent_fg,
    );
}

pub fn settings_badge(ui: &mut Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
    settings_mark(ui.painter(), rect.center());
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_readouts_fit_at_corners_and_stay_clear_of_zoom_and_sheet_buttons() {
        for h in [410.0, 205.0, 160.0, 94.0] {
            let canvas = Rect::from_min_size(Pos2::new(258.0, 172.0), vec2(430.0, h));
            let bounds = sheet_overlay(canvas);
            for at in [canvas.min, canvas.max, canvas.right_top(), canvas.left_bottom(), canvas.center()] {
                let r = near_pointer(bounds, at, vec2(146.0, 38.0));
                assert!(bounds.contains_rect(r));
                assert!(r.right() <= canvas.right() - sheet_bar_width(canvas) - 12.0);
                assert!(!r.contains(at));
            }
        }
    }

    #[test]
    fn fitting_a_wide_sheet_clears_both_sizes_of_zoom_bar() {
        for (w, h) in [(1150.0, 520.0), (425.0, 210.0), (421.0, 138.0), (283.0, 96.0)] {
            let canvas = Rect::from_min_size(Pos2::new(258.0, 172.0), vec2(w, h));
            let frame = sheet_view(canvas);
            let fit = crate::view::View::fit([0.0, 0.0, 5000.0, 850.0], frame, vec2(40.0, 24.0), 0.0001);
            let map = fit.map_clip(frame, canvas);
            let corner = map.pt([5000.0, 0.0]);
            assert!(corner.x < canvas.right() - sheet_bar_width(canvas) - 12.0);
            assert!(canvas.contains(corner) && canvas.contains(map.pt([0.0, 850.0])));
            assert!((map.world(corner)[0] - 5000.0).abs() < 0.01);
        }
    }
}
