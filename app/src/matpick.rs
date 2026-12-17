//! The Material ▾ (MA23): the one way the window offers the shop's
//! materials, wherever a material is picked (the Sheet tab, the Home tab's
//! sheet line, the new stock sheet; the Sheet stock window's material shelf
//! uses its find box and groups). What it offers is
//! `engine::material::choose`: the materials whose name or other name holds
//! what is typed, grouped by kind; this file only draws it.

use crate::engine::material::{self, Choice, Choices, Id};
use crate::design;
use crate::theme::th;
use egui::Vec2;

/// The text typed into one picker, kept while the window runs.
fn find_id(salt: &str) -> egui::Id {
    egui::Id::unique(("material_find", salt))
}

/// The find box over a material list. Empty and focused each time the list
/// is opened (when `fresh`). Gives the text and whether Enter was pressed.
pub fn find_box(ui: &mut egui::Ui, salt: &str, fresh: bool, width: f32) -> (String, bool) {
    let id = find_id(salt);
    let mut text: String = ui.data_mut(|d| d.get_temp(id)).unwrap_or_default();
    if fresh && !shot_wanted(ui, salt) {
        text.clear();
    }
    let enter = design::search_field(ui, &mut text, "Find a material…", width, id.with("box"), fresh);
    ui.data_mut(|d| d.insert_temp(id, text.clone()));
    (text, enter)
}

/// What the picker offers for `text` now.
pub fn groups(text: &str) -> Vec<Choices> {
    material::choose(&material::current(), text)
}

/// A kind's heading in a material list.
pub fn group_heading(ui: &mut egui::Ui, g: &Choices) {
    ui.add_space(3.0);
    ui.label(design::caption(ui, g.group.label()));
}

/// "No material matches …", under an empty list.
pub fn none_match(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(design::secondary(format!("No match for “{}”. Try another name or fewer letters.", text.trim()))).wrap());
}

/// One material row: swatch, name, the other name it was found by, and how
/// many sheets of it are in stock at the job's thickness. True when clicked.
fn row(ui: &mut egui::Ui, c: &Choice, on: bool, in_stock: Option<i32>, width: f32) -> bool {
    let h = 30.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, h), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), on, &c.name));
    if !ui.is_rect_visible(rect) { return resp.clicked(); }
    if on || resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(rect, 5.0, if on { th().accent_soft } else { th().hover });
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, 5.0, egui::Stroke::new(1.0, th().accent_fg), egui::StrokeKind::Inside);
    }
    if on {
        let tick = egui::Rect::from_center_size(rect.right_center() - egui::vec2(12.0, 0.0), Vec2::splat(16.0));
        crate::controls::Mark::Check.paint(ui.painter(), tick, th().accent_fg, th().accent_fg);
    }
    let sw = egui::Rect::from_center_size(rect.left_center() + egui::vec2(14.0, 0.0), Vec2::splat(17.0));
    crate::stockpics::paint_swatch(ui.painter(), sw, c.id);
    // The count is drawn first and keeps its place; the name and the other
    // name are cut short of it (the full text shows on hover).
    let end = rect.right() - 26.0;
    let count = in_stock.map(|n| ui.painter().text(egui::pos2(end, rect.center().y), egui::Align2::RIGHT_CENTER, format!("{n} in stock"), egui::FontId::proportional(11.5), th().ok_fg));
    let text_right = count.map_or(end, |r| r.left() - 8.0);
    let p = ui.painter().with_clip_rect(rect.with_max_x(text_right));
    let font = if on { design::weight(ui, 13.0) } else { egui::FontId::proportional(13.0) };
    let left = sw.right() + 7.0;
    let (name, cut) = design::elide(ui, &c.name, font.clone(), text_right - left);
    let name = p.text(egui::pos2(left, rect.center().y), egui::Align2::LEFT_CENTER, name, font, if on { th().accent_fg } else { th().text });
    let resp = if let Some(o) = &c.matched {
        let font = egui::FontId::proportional(11.5);
        let left = name.right() + 6.0;
        let (alias, _) = design::elide(ui, &format!("· {o}"), font.clone(), text_right - left);
        p.text(egui::pos2(left, rect.center().y), egui::Align2::LEFT_CENTER, alias, font, th().text_dim);
        resp.on_hover_text(format!("{} · also called {o}", c.name))
    } else if cut {
        resp.on_hover_text(&c.name)
    } else {
        resp
    };
    resp.clicked()
}

/// The list itself: the find box, then the materials by kind, the picked
/// one marked, each with its count in stock at the job's thickness
/// (`in_stock`, as `stockflow::in_stock_by_material` gives it). Enter picks
/// the first material shown. True when a row was accepted, even when
/// it was already selected. The Home form can stay open to edit thickness.
pub fn list(ui: &mut egui::Ui, salt: &str, material: &mut Id, in_stock: &[(Id, i32)], width: f32, max_height: f32) -> bool {
    // Freshly opened: not drawn the frame before.
    let seen = egui::Id::unique(("material_list_seen", salt));
    let frame = ui.ctx().cumulative_frame_nr();
    let last: Option<u64> = ui.data_mut(|d| d.get_temp(seen));
    let fresh = last.is_none_or(|f| f + 1 < frame);
    ui.data_mut(|d| d.insert_temp(seen, frame));
    ui.set_width(width);
    let (text, enter) = find_box(ui, salt, fresh, width);
    let gs = groups(&text);
    let mut pick = if enter { gs.first().and_then(|g| g.choices.first()).map(|c| c.id) } else { None };
    if gs.is_empty() {
        none_match(ui, &text);
    }
    egui::ScrollArea::vertical().id_salt(("material_list", salt)).max_height(max_height).auto_shrink([true, true]).show(ui, |ui| {
        let width = ui.available_width().min(width);
        ui.spacing_mut().item_spacing.y = 1.0;
        for g in &gs {
            group_heading(ui, g);
            for c in &g.choices {
                let n = in_stock.iter().find(|x| x.0 == c.id).map(|x| x.1);
                if row(ui, c, *material == c.id, n, width) {
                    pick = Some(c.id);
                }
            }
        }
    });
    if let Some(id) = pick { *material = id; }
    pick.is_some()
}

/// The Material ▾ as a drop-down field: the material's name (`?` for one the
/// list doesn't have, JOB-86); its list closes once a material is picked.
/// True when the material changed.
pub fn combo(ui: &mut egui::Ui, salt: &str, material: &mut Id, width: f32, in_stock: &[(Id, i32)]) -> bool {
    combo_with_prompt(ui, salt, material, width, in_stock, "?")
}

pub fn combo_with_prompt(ui: &mut egui::Ui, salt: &str, material: &mut Id, width: f32, in_stock: &[(Id, i32)], prompt: &str) -> bool {
    let before = *material;
    let list_w = width.max(298.0);
    let height = design::picker_height(ui, 446.0);
    let r = egui::ComboBox::from_id_salt(("material_combo", salt))
        .width(width)
        .height(height)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .selected_text(material::name_or(*material, prompt))
        .show_ui(ui, |ui| {
            if list(ui, salt, material, in_stock, list_w, (height - 56.0).max(48.0)) {
                ui.close();
            }
        });
    r.response.clone().accessible_name("Material");
    design::return_picker_focus(&r);
    // Use the actual combo in reviews too. Its geometry and stacking
    // depend on whether the field sits in a window or in a folded group.
    if shot_wanted(ui, salt) && r.inner.is_none() {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&r.response));
        ui.ctx().request_repaint();
    }
    before != *material
}

/// UX8, MA12: accept a catalogue number, the displayed name, the name
/// used in a material file or its group. Keep the catalogue's order.
fn standards(query: &str) -> Vec<&'static crate::engine::catalogue::Entry> {
    use crate::engine::catalogue::{CATALOGUE, kind_name};
    let query = query.to_lowercase();
    CATALOGUE.iter().filter(|s| {
        let haystack = format!("{} {} {}", s.label(), s.file_name, kind_name(s.number)).to_lowercase();
        query.split_whitespace().all(|word| haystack.contains(word))
    }).collect()
}

/// Unlike the shop's material list, these choices are fixed. Typing is
/// local to the open list and never changes a property until a row is picked.
pub(crate) fn standard(ui: &mut egui::Ui, salt: impl egui::AsIdSalt, number: &mut u32, width: f32) {
    let name = crate::engine::catalogue::label(*number);
    design::filtered_picker(ui, "Find a standard by name or code", ("catalogue", salt), width, &name, number, |query| {
        standards(query).into_iter().map(|entry| (entry.number, format!("{}  ·  {}", entry.label(), entry.details()))).collect()
    }).accessible_name("Material standard").on_hover_text(name);
}

fn shot_id(salt: &str) -> egui::Id {
    egui::Id::unique(("material_shot", salt))
}

/// A screenshot asked for this picker's list open (kept open while the
/// screenshot is taken).
pub fn shot_wanted(ui: &egui::Ui, salt: &str) -> bool {
    ui.data(|d| d.get_temp::<bool>(shot_id(salt))).is_some()
}

/// Screenshots (`--material-open=<salt>[:<text>]`): keep this picker's list
/// open, with `text` typed in its find box.
pub fn open_for_shot(ctx: &egui::Context, salt: &str, text: &str) {
    ctx.data_mut(|d| {
        d.insert_temp(shot_id(salt), true);
        d.insert_temp(find_id(salt), text.to_string());
    });
}

/// Update a persistent material search without changing the selected item.
pub fn set_find_text(ctx: &egui::Context, salt: &str, text: &str) {
    ctx.data_mut(|d| d.insert_temp(find_id(salt), text.to_string()));
}

#[cfg(test)]
mod tests {
    #[test]
    fn standards_filter_by_number_display_and_source_name_in_catalogue_order() {
        let numbers = |s: &str| super::standards(s).into_iter().map(|e| e.number).collect::<Vec<_>>();
        assert_eq!(numbers("   ").len(), crate::engine::catalogue::CATALOGUE.len());
        assert_eq!(numbers("0210"), [210]);
        assert_eq!(numbers("STEEL  X5cr"), [100]);
        assert_eq!(numbers("galvanizado"), [300]);
        assert_eq!(numbers("Galvanized"), [300, 310]);
        assert_eq!(numbers("x3crnimo"), [110]);
        assert!(numbers("NO-RESULT").is_empty());
    }
}
