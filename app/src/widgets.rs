//! Small UI pieces many screens share: grid rows and headers, labelled rows,
//! drop-downs over a list, centred question windows and notes across the top.
//! Every label comes from the caller, so each screen's own buttons stay in
//! its own file.

use crate::design::ChoiceList;
use crate::design;
use eframe::egui;
use egui::{Color32, RichText};

/// A row of a two-column grid: its label, then what `add` puts there.
pub(crate) fn grid_row<R>(ui: &mut egui::Ui, label: impl Into<egui::WidgetText>, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let label = ui.label(label);
    let r = ui.label_inputs_by(label.id, add);
    ui.end_row();
    r
}

/// A single editor in a grid. Prefer the visible name even when a hint
/// or a unit such as “mm” already gave the input a fallback name.
pub(crate) fn value_row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> egui::Response) -> egui::Response {
    let label = ui.label(label);
    let editor = add(ui).labelled_by(label.id);
    ui.end_row();
    editor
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
        let label = ui.label(label);
        ui.label_inputs_by(label.id, add)
    })
    .inner
}

/// A compact named picker. Return the choice's response, including changes.
pub(crate) fn picker_row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> egui::Response) -> egui::Response {
    ui.horizontal_wrapped(|ui| {
        let name = ui.label(label);
        add(ui).labelled_by(name.id)
    }).inner
}

/// A drop-down `id`, `width` wide (egui's own width when None), showing
/// `shown` and listing `all` by `label`: picking one sets `v`. Its response
/// is changed when a pick changed `v`.
pub(crate) fn pick_list<'a, T: PartialEq, L: egui::IntoAtoms<'a>>(ui: &mut egui::Ui, id: impl egui::AsIdSalt, width: Option<f32>, shown: impl egui::IntoAtoms<'a>, v: &mut T, all: impl IntoIterator<Item = T>, label: impl Fn(&T) -> L) -> egui::Response {
    let mut changed = false;
    let mut r = egui::ComboBox::from_id_salt(id).width(width.unwrap_or(ui.spacing().combo_width)).selected_text(shown).show_choices(ui, |ui| {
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

/// A simple question, with a scrolling explanation and a visible action row.
/// Closing the window has the same effect as the negative answer.
pub(crate) fn ask(ctx: &egui::Context, id: &str, title: impl Into<String>, width: f32, yes: &str, no: &str, body: impl FnOnce(&mut egui::Ui)) -> Option<bool> {
    let (mut said_yes, mut said_no) = (false, false);
    let mut open = !design::escape(ctx, id);
    design::prompt(ctx, id, title, width).open(&mut open).show(ctx, |ui| {
        design::window_body(ui);
        design::prompt_body(ui, body);
        design::actions(ui, |ui| {
            said_yes = design::primary(ui, yes, true).clicked();
            said_no = ui.add(egui::Button::new(no).wrap()).clicked();
        });
    });
    (said_yes || said_no || !open).then_some(said_yes)
}

/// A note across the top of the window (`id`, `top` down), on `fill` edged
/// in `edge`: `head`, `text`, what `extra` adds, then ✖ (`tip` on hover).
/// Gives whether ✖ was clicked.
pub(crate) fn top_note(ctx: &egui::Context, id: &str, top: f32, fill: Color32, edge: Color32, head: RichText, text: RichText, tip: &str, extra: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut close = false;
    let rect = ctx.content_rect();
    let pass = ctx.cumulative_pass_nr();
    let key = egui::Id::unique("notice_stack");
    // Each notice knows the real height of the one above it. Long paths,
    // names and translated messages can take more than one line.
    let last = ctx.data(|d| d.get_temp::<(u64, f32)>(key)).filter(|(nr, _)| *nr == pass);
    let top = last.map_or(top, |(_, bottom)| top.max(bottom + 6.0));
    let area = egui::Area::new(egui::Id::unique(id)).order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_TOP, [0.0, top]).show(ctx, |ui| {
        let p = egui::Frame::new().fill(fill).stroke(egui::Stroke::new(1.0, edge)).corner_radius(7)
            .inner_margin(egui::Margin::symmetric(12, 8));
        p.show(ui, |ui| {
            let w = (rect.width() - 74.0).clamp(230.0, 833.0);
            ui.set_width(w);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(w - 42.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::Label::new(head).wrap());
                        ui.add(egui::Label::new(text).wrap());
                        extra(ui);
                    });
                });
                close = ui.small_button("✖").on_hover_text(tip).clicked();
            });
        });
    });
    ctx.data_mut(|d| d.insert_temp(key, (pass, area.response.rect.bottom() - rect.top())));
    close
}

/// `s`, cut to its first `n` characters and … when longer.
pub(crate) fn clip(s: &str, n: usize) -> String {
    if s.chars().count() > n { format!("{}…", s.chars().take(n).collect::<String>()) } else { s.to_string() }
}
