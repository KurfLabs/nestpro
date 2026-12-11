//! Small UI pieces many screens share: grid rows and headers, labelled rows,
//! drop-downs over a list, centred question windows and notes across the top.
//! Every label comes from the caller, so each screen's own buttons stay in
//! its own file.

use crate::theme::th;
use eframe::egui;
use egui::{Color32, RichText};

/// A row of a two-column grid: its label, then what `add` puts there.
pub(crate) fn grid_row<R>(ui: &mut egui::Ui, label: impl Into<egui::WidgetText>, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.label(label);
    let r = add(ui);
    ui.end_row();
    r
}

/// A grid's header row: each title in `style`.
pub(crate) fn grid_head<S: AsRef<str>>(ui: &mut egui::Ui, titles: impl IntoIterator<Item = S>, style: impl Fn(&str) -> RichText) {
    for t in titles {
        ui.label(style(t.as_ref()));
    }
    ui.end_row();
}

/// A row: `label`, then what `add` puts beside it.
pub(crate) fn hrow<R>(ui: &mut egui::Ui, label: impl Into<egui::WidgetText>, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.label(label);
        add(ui)
    })
    .inner
}

/// A drop-down `id`, `width` wide (egui's own width when None), showing
/// `shown` and listing `all` by `label`: picking one sets `v`. Its response
/// is changed when a pick changed `v`.
pub(crate) fn pick_list<'a, T: PartialEq, L: egui::IntoAtoms<'a>>(ui: &mut egui::Ui, id: impl egui::AsIdSalt, width: Option<f32>, shown: impl egui::IntoAtoms<'a>, v: &mut T, all: impl IntoIterator<Item = T>, label: impl Fn(&T) -> L) -> egui::Response {
    let mut changed = false;
    let mut r = egui::ComboBox::from_id_salt(id).width(width.unwrap_or(ui.spacing().combo_width)).selected_text(shown).show_ui(ui, |ui| {
        for x in all {
            let text = label(&x);
            changed |= ui.selectable_value(v, x, text).changed();
        }
    }).response;
    if changed {
        r.mark_changed();
    }
    r
}

/// A question window `id` centred on the screen and in front, titled
/// `title`; its ✖ clears `open`.
pub(crate) fn question_window<'a>(ctx: &egui::Context, id: &str, title: impl Into<String>, open: &'a mut bool) -> egui::Window<'a> {
    egui::Window::new(RichText::new(title).size(16.0).strong())
        .id(egui::Id::unique(id))
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .open(open)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
}

/// A question window (`question_window`) at most `width` wide: `body`, then
/// `yes` (the accent button) and `no`. Some(true) on Yes, Some(false) on No
/// or the window closed; None while it stays open.
pub(crate) fn ask(ctx: &egui::Context, id: &str, title: impl Into<String>, width: f32, yes: &str, no: &str, body: impl FnOnce(&mut egui::Ui)) -> Option<bool> {
    let (mut said_yes, mut said_no) = (false, false);
    let mut open = true;
    question_window(ctx, id, title, &mut open).show(ctx, |ui| {
        ui.set_max_width(width);
        body(ui);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            said_yes = ui.add(egui::Button::new(RichText::new(yes).color(Color32::WHITE)).fill(th().accent).min_size(egui::Vec2::new(0.0, 30.0))).clicked();
            said_no = ui.add(egui::Button::new(no).min_size(egui::Vec2::new(0.0, 30.0))).clicked();
        });
    });
    (said_yes || said_no || !open).then_some(said_yes)
}

/// A note across the top of the window (`id`, `top` down), on `fill` edged
/// in `edge`: `head`, `text`, what `extra` adds, then ✖ (`tip` on hover).
/// Gives whether ✖ was clicked.
pub(crate) fn top_note(ctx: &egui::Context, id: &str, top: f32, fill: Color32, edge: Color32, head: RichText, text: RichText, tip: &str, extra: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut close = false;
    egui::Area::new(egui::Id::unique(id)).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_TOP, [0.0, top]).show(ctx, |ui| {
        egui::Frame::new().fill(fill).stroke(egui::Stroke::new(1.0, edge)).corner_radius(6).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(head);
                ui.label(text);
                ui.add_space(6.0);
                extra(ui);
                close = ui.small_button("✖").on_hover_text(tip).clicked();
            });
        });
    });
    close
}

/// `s`, cut to its first `n` characters and … when longer.
pub(crate) fn clip(s: &str, n: usize) -> String {
    if s.chars().count() > n { format!("{}…", s.chars().take(n).collect::<String>()) } else { s.to_string() }
}
