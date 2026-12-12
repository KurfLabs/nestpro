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
    List,
    Tiles,
    Settings,
    Origin,
    Check,
    Refresh,
    Swap,
    Reset,
    PreviousView,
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
