//! UX11: shared desktop controls and dialog focus for 2D and Tube. Callers
//! own their labels, enablement and the work done on each action.

use crate::theme::th;
use egui::{self, Color32, FontId, Frame, Margin, Response, RichText, Stroke, Ui, vec2};

pub const INSET: i8 = 12;
pub const RADIUS: u8 = 8;
pub const CONTROL: f32 = 28.0;
pub const ACTION: f32 = 32.0;

/// Resolve through the active style so a plain egui context works in tests too.
pub fn weight(ui: &Ui, size: f32) -> FontId {
    FontId::new(size, egui::TextStyle::Heading.resolve(ui.style()).family)
}

pub fn heading(ui: &Ui, text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(weight(ui, size)).color(th().text_strong)
}

/// Fit a single line using measured text. Long paths and references must not
/// require a fresh layout for every removed character on every frame.
pub fn truncate(text: &str, min_chars: usize, fits: impl Fn(&str) -> bool) -> String {
    if text.is_empty() || fits(text) || (min_chars > 0 && text.chars().count() <= min_chars + 1) {
        return text.to_owned();
    }
    if min_chars == 0 && !fits("…") {
        return String::new();
    }
    let ends: Vec<_> = text.char_indices().map(|(i, _)| i).collect();
    let prefix = |n| format!("{}…", text[..ends[n]].trim_end_matches([' ', '…']));
    let mut low = min_chars;
    let mut high = ends.len();
    while high - low > 1 {
        let mid = (low + high) / 2;
        if fits(&prefix(mid)) { low = mid; } else { high = mid; }
    }
    prefix(low)
}

/// `text` cut short with "…" to fit `width`, and whether it was.
pub(crate) fn elide(ui: &egui::Ui, text: &str, font: egui::FontId, width: f32) -> (String, bool) {
    let fits = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), egui::Color32::WHITE).size().x <= width;
    let label = truncate(text, 0, fits);
    let cut = label != text;
    (label, cut)
}

/// A short count for regular English nouns in toolbars and result rows.
pub fn count(n: impl std::fmt::Display, noun: &str) -> String {
    let n = n.to_string();
    let suffix = if n == "1" { "" } else { "s" };
    format!("{n} {noun}{suffix}")
}

/// Keep the command's name stable while its item count or position varies.
pub fn count_button(ui: &mut Ui, label: &str, value: impl std::fmt::Display) -> Response {
    ui.button(format!("{label}  ·  {value}"))
}

/// UX8: in a scrolling form, wrap a long path or note at the edge
/// of its field. The editor still owns one value, including when pasted.
/// In particular Enter still finishes editing, with no added line breaks.
pub fn wrap_input(ui: &Ui, text: &dyn egui::TextBuffer, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.as_str().into(), FontId::proportional(13.5), ui.visuals().text_color());
    job.wrap.max_width = width.max(16.0);
    job.keep_trailing_whitespace = true;
    ui.painter().layout_job(job)
}

pub fn secondary(text: impl Into<String>) -> RichText {
    RichText::new(text).size(12.5).color(th().text_dim)
}

pub fn caption(ui: &Ui, text: impl Into<String>) -> RichText {
    heading(ui, text, 12.0).color(th().text_dim)
}

pub fn surface() -> Frame {
    Frame::new()
        .fill(th().card)
        .stroke(Stroke::new(1.0, th().border))
        .corner_radius(RADIUS)
        .inner_margin(INSET)
}

pub fn toolbar() -> Frame {
    surface().fill(th().pane_header).inner_margin(Margin::symmetric(10, 7))
}

/// Small cards for inspectors which share space with a drawing.
pub fn inset<R>(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui) -> R) -> R {
    surface().inner_margin(9).show(ui, |ui| {
        ui.set_width(ui.available_width().max(1.0));
        if !title.is_empty() {
            ui.add(egui::Label::new(heading(ui, title, 14.0)).wrap());
            ui.add_space(2.0);
        }
        body(ui)
    }).inner
}

/// UX8: place related controls and examples beside the primary form.
/// On smaller displays stack them in the same reading order.
pub fn split_form<T>(ui: &mut Ui, options: &mut T, edit: impl FnOnce(&mut Ui, &mut T), details: impl FnOnce(&mut Ui, &mut T)) {
    form_columns(ui, options, [544.0, 336.0], edit, details);
}

/// Use the space each side actually needs. The form runs first, so its
/// example always shows the most recent edit, including while dragging.
pub fn form_columns<T>(ui: &mut Ui, options: &mut T, minimum: [f32; 2], edit: impl FnOnce(&mut Ui, &mut T), details: impl FnOnce(&mut Ui, &mut T)) {
    let room = ui.available_width() - ui.spacing().item_spacing.x;
    if room < minimum[0] + minimum[1] {
        edit(ui, options);
        details(ui, options);
    } else {
        let left = (room * 0.59).max(minimum[0]).min(room - minimum[1]);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(left);
                edit(ui, options);
            });
            ui.vertical(|ui| {
                ui.set_width(room - left);
                details(ui, options);
            });
        });
    }
}

/// A style scope can inherit the last few pixels of a wrapping row
/// before its button has a chance to request a new line. Start the line
/// before entering the scope, leaving the whole action clickable.
fn reserve_action(ui: &mut Ui, label: &str, font: FontId, min_width: f32) {
    if !ui.layout().is_horizontal() || !ui.layout().main_wrap() { return; }
    let left = ui.available_size_before_wrap().x;
    if left >= ui.available_width() { return; }
    let text = ui.painter().layout_no_wrap(label.into(), font, th().text).size().x;
    let width = min_width.max(text + 2.0 * ui.spacing().button_padding.x);
    if left < width.ceil() { ui.end_row(); }
}

/// UX11: a short action link belongs on one line. Links in running
/// prose can still flow across lines with the surrounding sentence.
pub fn action_link(ui: &mut Ui, title: &str) -> Response {
    reserve_action(ui, title, egui::TextStyle::Body.resolve(ui.style()), 0.0);
    ui.link(title)
}

/// A destructive action always has a verb and a distinct hover treatment.
pub fn danger(ui: &mut Ui, label: &str) -> Response {
    reserve_action(ui, label, egui::TextStyle::Button.resolve(ui.style()), 0.0);
    ui.scope(|ui| {
        let t = th();
        let w = &mut ui.visuals_mut().widgets;
        w.hovered.weak_bg_fill = t.danger_bg;
        w.hovered.bg_stroke = Stroke::new(1.0, t.danger_fg);
        w.active.weak_bg_fill = t.danger_bg;
        w.active.bg_stroke = Stroke::new(1.5, t.danger_fg);
        ui.button(RichText::new(label).color(t.danger_fg))
    }).inner
}

/// A view switch in a window or inspector. The label stays readable with
/// mouse, keyboard and touch-sized desktop settings.
pub fn tab(ui: &mut Ui, label: &str, active: bool) -> Response {
    let color = if active { th().accent_fg } else { th().text };
    let r = ui.add(egui::Button::selectable(active, heading(ui, label, 13.0).color(color)).min_size(vec2(0.0, 30.0)));
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, ui.is_enabled(), active, label));
    r
}

/// UX10: follow the selected record on a new selection and when a shorter
/// pane could put it out of sight. Scrolling through other rows is then
/// entirely under the operator's control. Call once inside the scrolling UI.
pub fn reveal_selection(ui: &Ui, selection: impl egui::AsIdSalt) -> bool {
    if ui.is_sizing_pass() { return false; }
    let key = ui.scope_id().with("visible_selection");
    let current = (key.with(selection), ui.clip_rect().height().round() as i32);
    ui.data_mut(|data| {
        let prior = data.get_temp::<(egui::Id, i32)>(key);
        data.insert_temp(key, current);
        prior.is_none_or(|(id, height)| id != current.0 || height > current.1)
    })
}

/// Leave a little room below the record for the scroll fade. Align as
/// little as necessary so stepping to the next cut keeps its neighbours.
pub fn reveal_row(ui: &Ui, response: &Response) {
    ui.scroll_to_rect(row_bounds(ui, response), None);
}

/// A list inside another scrolling page needs two reveals. First make
/// the list visible on its page. Once it has its full height, center the
/// focused row inside it. Only follow a new focus, never a manual scroll.
pub fn reveal_nested_row(ui: &Ui, row: &Response) -> bool {
    if !row.has_focus() { return false; }
    let key = row.id.with("reveal_in_list");
    let through = ui.data_mut(|d| d.remove_temp::<u64>(key));
    let pass = ui.ctx().cumulative_pass_nr();
    if (!row.gained_focus() && through.is_none_or(|end| end < pass))
        || row.interact_rect.expand(1.0).contains_rect(row.rect)
        || ui.input(|i| i.pointer.any_pressed() || i.smooth_scroll_delta.y != 0.0)
    { return false; }
    // The page scroll settles one pass after ScrollIntoView. A row which
    // started entirely off screen must be positioned using that new clip.
    if row.gained_focus() { ui.data_mut(|d| d.insert_temp(key, pass + 2)); }
    else if let Some(end) = through { ui.data_mut(|d| d.insert_temp(key, end)); }
    ui.scroll_to_rect_animation(row.rect, Some(egui::Align::Center), egui::style::ScrollAnimation::none());
    ui.ctx().request_repaint();
    true
}

fn row_bounds(ui: &Ui, response: &Response) -> egui::Rect {
    let mut rect = response.rect;
    rect.max.y += 22.0_f32.min(ui.clip_rect().height() * 0.13);
    rect
}

/// Header and its actions stay together when a pane is resized.
pub fn strip<R>(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui) -> R) -> R {
    strip_frame(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            if !title.is_empty() { ui.label(heading(ui, title, 13.5)); }
            body(ui)
        }).inner
    })
}

/// Header of a fixed-height tray. Callers shorten optional details and
/// leave the controls in place instead of wrapping them into a second row.
pub fn single_strip<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    strip_frame(ui, |ui| ui.horizontal(body).inner)
}

fn strip_frame<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = Frame::new().fill(th().pane_header).inner_margin(Margin::symmetric(10, 5));
    let row = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui)
    });
    let r = row.response.rect;
    ui.painter().line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, th().border));
    row.inner
}

/// UX10: on-canvas tools belong immediately above the drawing, below
/// windows and menus. A newly opened tool must never cover a dialog or
/// receive clicks through one, even when both appeared in the same frame.
pub fn canvas_area(ctx: &egui::Context, id: egui::Id) -> egui::Area {
    let parent = egui::LayerId::background();
    let area = egui::Area::new(id).order(parent.order);
    ctx.set_sublayer(parent, area.layer());
    area
}

/// Leave the field visible when a list opens near the middle of a short
/// screen. A longer list gets a scrollbar inside the popup.
pub(crate) fn picker_height(ui: &Ui, preferred: f32) -> f32 {
    let screen = ui.ctx().content_rect();
    let top = ui.next_widget_position().y;
    let down = screen.bottom() - top - ui.spacing().interact_size.y;
    let up = top - screen.top();
    (up.max(down) - 24.0).max(104.0).min(preferred)
}

/// UX7: a plain picker accepts the highlighted row with Enter or Space.
/// egui handles the click, navigation and painting. Match pointer dismissal
/// on a keyboard choice, even when it is the already selected value.
pub trait ChoiceList {
    fn show_choices<R>(self, ui: &mut Ui, choices: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<Option<R>>;
}

impl ChoiceList for egui::ComboBox<'_> {
    fn show_choices<R>(self, ui: &mut Ui, choices: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<Option<R>> {
        let height = picker_height(ui, ui.spacing().combo_height);
        let out = self.height(height).show_ui(ui, |ui| command_items(ui, choices));
        return_picker_focus(&out);
        out
    }
}

/// UX7: filtering a long list is local to this opening. Enter chooses the
/// first match. Keyboard navigation and Escape return focus to the field.
/// Keep keys stable as the matching rows change underneath the pointer.
pub(crate) fn filtered_picker<T: Copy + PartialEq + egui::AsIdSalt>(
    ui: &mut Ui, hint: &str, salt: impl egui::AsIdSalt, width: f32, caption: &str,
    current: &mut T, matching: impl FnOnce(&str) -> Vec<(T, String)>,
) -> Response {
    let id = ui.make_persistent_id(("filtered_picker", salt));
    let before = *current;
    let height = picker_height(ui, 405.0);
    let mut output = egui::ComboBox::from_id_salt(id)
        .width(width).truncate().height(height)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .selected_text(caption)
        .show_ui(ui, |ui| {
            let width = (ui.ctx().content_rect().width() - 48.0).clamp(180.0, 360.0);
            ui.set_width(width);
            let previous = ui.data(|d| d.get_temp::<String>(id));
            let fresh = previous.is_none();
            let mut query = previous.unwrap_or_default();
            let field = id.with("search");
            let enter = search_field(ui, &mut query, hint, width, field, fresh);
            let rows = matching(&query);
            let mut pick = None;
            if rows.is_empty() {
                ui.label(secondary("No matches. Try a shorter search or clear the field."));
                if enter { ui.memory_mut(|m| m.request_focus(field)); }
            } else {
                if enter { pick = Some(rows[0].0); }
                egui::ScrollArea::vertical().id_salt(id.with("choices")).max_height((height - 56.0).max(48.0)).auto_shrink([false, true]).show(ui, |ui| {
                    let reveal = fresh || reveal_selection(ui, &query);
                    for (index, (key, text)) in rows.into_iter().enumerate() {
                        let selected = key == *current;
                        let row = ui.push_id(key, |ui| ui.selectable_label(selected, text)).inner;
                        if reveal && (if query.is_empty() { selected } else { index == 0 }) {
                            row.scroll_to_me(Some(egui::Align::Center));
                        }
                        if row.clicked() { pick = Some(key); }
                    }
                });
            }
            ui.data_mut(|d| d.insert_temp(id, query));
            if let Some(value) = pick {
                *current = value;
                ui.close();
            }
        });
    return_picker_focus(&output);
    if !egui::ComboBox::is_open(ui.ctx(), output.response.id) {
        ui.data_mut(|d| d.remove::<String>(id));
    }
    if before != *current { output.response.mark_changed(); }
    output.response
}

/// Exact references come first, followed by prefixes and then other
/// matches. Keep copies in drawing or cutting order within each group.
fn reference_hits<'a, T>(rows: impl IntoIterator<Item = (T, &'a str)>, query: &str) -> Vec<(T, &'a str)> {
    let query = query.trim().to_lowercase();
    if query.is_empty() { return rows.into_iter().collect(); }
    let mut found = Vec::new();
    let mut prefix = Vec::new();
    let mut other = Vec::new();
    for row in rows {
        let reference = row.1.to_lowercase();
        if reference == query { found.push(row); }
        else if reference.starts_with(&query) { prefix.push(row); }
        else if reference.contains(&query) { other.push(row); }
    }
    found.extend(prefix);
    found.extend(other);
    found
}

/// UX7: go to a drawing, tube or piece by reference. Browsing the
/// matches does not move the selection or change the scope of an action.
/// Only format the details of records currently in view.
pub fn reference_menu<'a, T: Copy + Eq + egui::AsIdSalt>(
    ui: &mut Ui, hint: &'static str, current: Option<T>, rows: impl IntoIterator<Item = (T, &'a str)>,
    describe: impl Fn(T) -> (String, String),
) -> Option<T> {
    let button = crate::controls::mark_button(ui, hint, crate::controls::Mark::Search, true, 25.0)
        .on_hover_text(format!("{hint}  ·  Ctrl + F"));
    let id = egui::Popup::default_response_id(&button);
    if find_requested(ui) {
        button.scroll_to_me(None);
        egui::Popup::open_id(ui.ctx(), id);
    }
    let mut pick = None;
    let height = (picker_height(ui, 438.0) - 94.0).max(65.0);
    let key = id.with("reference_filter");
    form_popup(&button, 372.0, |ui| {
        let prior = ui.data(|d| d.get_temp::<String>(key));
        let fresh = prior.is_none();
        let mut query = prior.unwrap_or_default();
        let field = key.with("field");
        let enter = search_field(ui, &mut query, hint, ui.available_width(), field, fresh);
        let choices = reference_hits(rows, &query);
        if choices.is_empty() {
            ui.label(secondary("No matches. Try part of the reference or clear the search."));
            if enter { ui.memory_mut(|m| m.request_focus(field)); }
        } else {
            let initial = if query.trim().is_empty() {
                choices.iter().position(|(k, _)| Some(*k) == current).unwrap_or_default()
            } else { 0 };
            ui.label(caption(ui, format!("{}  ·  Enter to select", count(choices.len(), "result"))));
            if enter { pick = Some(choices[initial].0); }
            let mut scroll = egui::ScrollArea::vertical().id_salt(key).auto_shrink([false, true]).max_height(height);
            if reveal_selection(ui, &query) || fresh {
                let pitch = RECORD_H + ui.spacing().item_spacing.y;
                let offset = initial as f32 * pitch + (RECORD_H - height) * 0.5;
                scroll = scroll.vertical_scroll_offset(offset.max(0.0));
            }
            scroll.show_rows(ui, RECORD_H, choices.len(), |ui, visible| {
                ui.set_width((ui.available_width() - 12.0).max(110.0));
                for i in visible {
                    let (index, reference) = choices[i];
                    let (detail, tag) = describe(index);
                    let selected = Some(index) == current;
                    let row = ui.push_id(index, |ui| record(ui, reference, &detail, &tag, None, selected)).inner
                        .accessible_name(format!("{reference} · {tag} · {detail}"));
                    if row.clicked() { pick = Some(index); }
                }
            });
        }
        ui.data_mut(|d| d.insert_temp(key, query));
        if pick.is_some() { ui.close(); }
    });
    if !egui::Popup::is_id_open(ui.ctx(), id) { ui.data_mut(|d| d.remove::<String>(key)); }
    pick
}

/// A searchable picker handles its own typing and calls this after drawing.
/// The next Tab should continue from the field and leave its window open.
pub fn return_picker_focus<R>(out: &egui::InnerResponse<Option<R>>) {
    let button = &out.response;
    let open = egui::ComboBox::is_open(&button.ctx, button.id);
    popup_state(button, egui::accesskit::HasPopup::Listbox, open);
    if out.inner.is_some() && !open
        && button.ctx.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space))
    {
        button.request_focus();
    }
}

/// UX7: use the modifiers held at the press. A quick shortcut can be
/// released before the next redraw. Holding it must not reopen a dialog
/// or repeatedly fold the ribbon.
pub fn command_press(input: &egui::InputState, key: egui::Key) -> Option<egui::Modifiers> {
    input.events.iter().find_map(|event| match event {
        egui::Event::Key { key: pressed, modifiers, pressed: true, repeat: false, .. }
            if *pressed == key && modifiers.command => Some(*modifiers),
        _ => None,
    })
}

/// UX11: Tab can reach an item outside a scroll area. On the next pass,
/// let that item's own scroll containers reveal it, once. A mouse click
/// returns to pointer feedback and cancels any outstanding reveal.
#[derive(Default)]
pub struct KeyboardFocus {
    by_key: bool,
    reveal: Option<egui::Id>,
    activation: Option<u64>,
    windows: Vec<(egui::Id, Option<egui::Id>)>,
}

impl KeyboardFocus {
    pub fn begin(&mut self, ctx: &egui::Context) {
        use egui::{Event, Key, accesskit};
        let mode = ctx.input(|i| i.events.iter().rev().find_map(|event| match event {
            Event::PointerButton { pressed: true, .. } => Some(false),
            Event::Key { key: Key::Tab | Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight, pressed: true, .. } => Some(true),
            Event::AccessKitActionRequest(r) if r.action == accesskit::Action::Focus => Some(true),
            _ => None,
        }));
        if let Some(by_key) = mode { self.by_key = by_key; }
        // Typing a space in a search or panning with Space is not a
        // command to open a window. An opening key must not repeat into it.
        let command = ctx.input(|i| command_press(i, Key::Comma).is_some() || command_press(i, Key::R).is_some());
        let activate = ctx.egui_wants_keyboard_input() && !ctx.text_edit_focused()
            && ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Key {
                key: Key::Enter | Key::Space, pressed: true, repeat: false, ..
            })));
        if command || activate {
            self.by_key = true;
            self.activation = Some(ctx.cumulative_pass_nr());
        }
        if !self.by_key { self.activation = None; }
        if let Some(id) = self.reveal.take()
            && self.by_key
            && ctx.memory(|m| m.has_focus(id))
        {
            ctx.input_mut(|i| i.events.push(Event::AccessKitActionRequest(accesskit::ActionRequest {
                action: accesskit::Action::ScrollIntoView,
                target_tree: accesskit::TreeId::ROOT,
                target_node: id.accesskit_id(),
                data: None,
            })));
        }
    }

    /// UX7: a keyboard command can open a window before or after its
    /// contents are drawn in this pass. Enter that window on the next
    /// pass, so the opening keystroke cannot also activate its first action.
    /// Remember the source of each nested window for the return trip.
    fn follow_windows(&mut self, ctx: &egui::Context) {
        let drawn = ctx.data_mut(|d| d.remove_temp::<Vec<egui::Id>>(egui::Id::unique("drawn_windows"))).unwrap_or_default();
        let mut restore = None;
        self.windows.retain(|(id, origin)| {
            if drawn.contains(id) { return true; }
            if restore.is_none() { restore = *origin; }
            false
        });
        if self.windows.is_empty() && drawn.is_empty() && restore.is_none() { return; }
        let activated = self.activation.is_some_and(|pass| ctx.cumulative_pass_nr() <= pass + 1);
        let focused = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id));
        let mut enter = None;
        for id in drawn {
            if self.windows.iter().any(|(key, _)| *key == id) { continue; }
            let origin = if activated && focused.as_ref().is_none_or(|r| r.layer_id.id != id) {
                enter = Some(id);
                focused.as_ref().map(|r| r.id)
            } else { None };
            self.windows.push((id, origin));
        }
        if let Some(id) = enter {
            self.activation = None;
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("enter_window"), id));
            ctx.request_repaint();
        } else if self.by_key && let Some(source) = restore
            && focused.as_ref().is_none_or(|r| !r.visible())
            && let Some(button) = ctx.read_response(source)
            && button.visible() && button.enabled()
        {
            button.request_focus();
            ctx.request_repaint();
        }
    }

    /// Draw on the widget's own layer so the focus outline never shows through
    /// a popup. The gap distinguishes a selected button from the focused one.
    pub fn finish(&mut self, ctx: &egui::Context) {
        self.follow_windows(ctx);
        if !self.by_key { return; }
        let Some(r) = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id)) else { return; };
        if !r.enabled() || !r.has_focus() || !r.visible() || !r.rect.is_finite() { return; }
        if r.gained_focus() && !r.interact_rect.expand(1.0).contains_rect(r.rect) {
            self.reveal = Some(r.id);
            ctx.request_repaint();
        }
        if r.interact_rect.is_positive() {
            let p = ctx.layer_painter(r.layer_id).with_clip_rect(r.interact_rect.expand(3.0));
            p.rect_stroke(r.rect.expand(1.0), 6, Stroke::new(1.0, th().panel), egui::StrokeKind::Inside);
            p.rect_stroke(r.rect.expand(3.0), 7, Stroke::new(2.0, th().accent_fg), egui::StrokeKind::Inside);
        }
    }
}

/// UX11: a dialog can be drawn before or after the workspace in a pass.
/// Remember its presence through the next input pass so that closing it
/// cannot also delete, rotate or place a part underneath it. Inspectors
/// remain modeless and allow work on the drawing.
pub(crate) fn dialog_seen(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("dialog_pass"), pass));
}

pub fn dialog_active(ctx: &egui::Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(egui::Id::unique("dialog_pass")))
        .is_some_and(|last| last.saturating_add(1) >= pass)
        || ctx.memory(|m| m.top_modal_layer().is_some())
        || egui::Popup::is_any_open(ctx)
}

pub fn workspace_keys(ctx: &egui::Context) -> bool {
    !ctx.egui_wants_keyboard_input() && !dialog_active(ctx)
}

/// UX10: transient readouts on the canvas must be legible as a whole.
pub fn window_over(ctx: &egui::Context, rect: egui::Rect) -> bool {
    ctx.memory(|m| m.layer_ids().any(|layer| {
        matches!(layer.order, egui::Order::Middle | egui::Order::Foreground)
            && m.areas().visible_last_frame(&layer)
            && m.area_rect(layer.id).is_some_and(|r| r.intersects(rect))
    }))
}

/// UX8: a link can return to a window already open underneath its caller.
/// Raise it once per explicit request. Later clicks can change focus again.
pub fn raise(ctx: &egui::Context, id: &str, requested: &mut bool) {
    if !*requested { return; }
    // A short click can press and release in one input pass. egui raises
    // the window under the press there, so give the link its own pass.
    if !ctx.input(|i| i.pointer.any_pressed()) {
        ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, egui::Id::unique(id)));
        *requested = false;
    }
    ctx.request_repaint();
}

/// Only the top visible window should react to Enter or Escape. A popup,
/// including a combo box inside that window, gets its own first dismissal.
pub fn window_keys(ctx: &egui::Context, id: &str) -> bool {
    !egui::Popup::is_any_open(ctx) && front_window(ctx).is_some_and(|layer| layer.id == egui::Id::unique(id))
}

fn front_window(ctx: &egui::Context) -> Option<egui::LayerId> {
    ctx.memory(|m| {
        m.layer_ids().filter(|layer| {
            matches!(layer.order, egui::Order::Middle | egui::Order::Foreground)
                && m.areas().visible_last_frame(layer)
                && m.is_above_modal_layer(*layer)
        }).last()
    })
}

/// UX7: Ctrl+F belongs to the first search in the front window or menu.
/// A picker without a search must not pass it to a window underneath.
pub fn find_requested(ui: &Ui) -> bool {
    if !ui.is_enabled() || !ui.input(|i| i.key_pressed(egui::Key::F)) { return false; }
    if dialog_active(ui.ctx()) && front_window(ui.ctx()) != Some(ui.layer_id()) { return false; }
    ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F))
}

/// Use only for a window where closing is already a safe choice.
pub fn escape(ctx: &egui::Context, id: &str) -> bool {
    !ctx.egui_wants_keyboard_input() && window_keys(ctx, id)
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

/// The screen size can change between the first sizing pass and the
/// first visible pass, e.g. when a saved interface scale takes effect.
/// Centre once at the new size and leave the title bar free for dragging.
fn center_window(ctx: &egui::Context, key: &str, title: impl Into<String>) -> egui::Window<'static> {
    dialog_seen(ctx);
    let id = egui::Id::unique(key);
    let bounds = ctx.content_rect();
    // UX7: on a compact display the window can cover every command in
    // the workspace. Keep Tab within this layer and its children until
    // the workspace is visible again. A floating inspector stays modeless.
    // Skip the title's drag target in the tab order while there is no
    // room to move the window. Edge resizing still works.
    let covered = ctx.memory_mut(|m| {
        let layer = m.layer_ids().find(|l| l.id == id && m.areas().visible_last_frame(l));
        if let Some(layer) = layer
            && m.area_rect(id).is_some_and(|r| r.contains_rect(bounds.shrink(f32::from(INSET))))
        {
            m.set_modal_layer(layer);
            return true;
        }
        false
    });
    let resized = ctx.data_mut(|d| {
        let last = d.get_temp_mut_or_default::<Option<egui::Rect>>(id.with("bounds"));
        last.replace(bounds) != Some(bounds)
    });
    let window = egui::Window::new(title.into())
        .id(id)
        .movable(!covered)
        .pivot(egui::Align2::CENTER_CENTER)
        .frame(Frame::window(&ctx.global_style()).fill(th().pane_header))
        .collapsible(false);
    if resized { window.anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO) } else { window.default_pos(bounds.center()) }
}

/// Call inside a window, after its title and resize handles. Keyboard
/// entry starts at the first enabled control within the content.
pub fn window_body(ui: &Ui) {
    let ctx = ui.ctx();
    let id = ui.layer_id().id;
    let enter = ui.data_mut(|d| {
        let windows = egui::Id::unique("drawn_windows");
        let seen = d.get_temp_mut_or_default::<Vec<egui::Id>>(windows);
        if !seen.contains(&id) { seen.push(id); }
        let target = egui::Id::unique("enter_window");
        if d.get_temp::<egui::Id>(target) != Some(id) { return false; }
        d.remove::<egui::Id>(target);
        true
    });
    if enter && !ctx.input(|i| i.pointer.any_pressed()) && !egui::Popup::is_any_open(ctx) {
        ctx.memory_mut(|m| {
            if let Some(current) = m.focused() { m.surrender_focus(current); }
            m.move_focus(egui::FocusDirection::Next);
        });
    }
}

/// Start a large workspace window centered and inside the available display.
/// The caller chooses its identity, resizing and close behavior.
pub fn window<'a>(ctx: &egui::Context, key: &str, title: impl Into<String>, size: [f32; 2], min: [f32; 2]) -> egui::Window<'a> {
    let bounds = ctx.content_rect();
    // UX11: retain a useful page of settings after scaling. A short
    // display gives up the surrounding workspace before it gives up
    // room for the search, the matching field and the window actions.
    let margin = (bounds.height() - 490.0).clamp(16.0, 148.0);
    let width = (bounds.width() - margin.min(56.0)).max(280.0).min(size[0]);
    let height = (bounds.height() - margin).max(180.0).min(size[1]);
    center_window(ctx, key, title)
        .default_size([width, height])
        .min_size([width.min(min[0]), height.min(min[1])])
}

/// A short decision in front of the current task. Keep the question's id
/// stable even when the title names a different job. Each caller decides
/// whether a close control is appropriate and what closing means.
// ui-check recovery-save unsaved
pub fn prompt<'a>(ctx: &egui::Context, id: &str, title: impl Into<String>, width: f32) -> egui::Window<'a> {
    // UX12: the modal layer limits keyboard focus. A backdrop on that same
    // layer, registered before the window, also catches clicks and drags
    // outside it. Keep the normal window title, scrolling and close policy.
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique(id));
    ctx.memory_mut(|m| m.set_modal_layer(layer));
    let bounds = ctx.content_rect();
    let mut backdrop = Ui::new(ctx.clone(), layer.id.with("backdrop"),
        egui::UiBuilder::new().layer_id(layer).max_rect(bounds)
            .sense(egui::Sense::CLICK | egui::Sense::DRAG));
    backdrop.set_min_size(bounds.size());
    backdrop.painter().rect_filled(bounds, 0, egui::Modal::new(layer.id).backdrop_color);
    short_window(ctx, id, title, width).order(egui::Order::Foreground)
}

/// A compact form like Feedback leaves the rest of the workspace available.
// ui-check jobs-feedback
pub fn short_window<'a>(ctx: &egui::Context, id: &str, title: impl Into<String>, width: f32) -> egui::Window<'a> {
    let width = width.min((ctx.content_rect().width() - 56.0).max(260.0));
    center_window(ctx, id, title)
        .resizable(false)
        .min_width(width)
        .max_width(width)
}

/// Leave room for the title and the action row, including on short displays.
pub fn prompt_body<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    egui::ScrollArea::vertical()
        .id_salt("prompt_body")
        .max_height((ui.ctx().content_rect().height() - 218.0).max(100.0))
        .auto_shrink([false, true])
        .show(ui, |ui| inset(ui, "", body)).inner
}

/// Destructive decisions share one focus boundary. None keeps the
/// question open. A click away or Escape has the same outcome as Cancel.
pub fn removal(
    ctx: &egui::Context, id: &str, title: &str, item: &str, detail: &str, consequence: &str,
    action: impl FnOnce(&mut Ui) -> Response,
) -> Option<bool> {
    let mut answer = None;
    let modal = egui::Modal::new(egui::Id::unique(id)).show(ctx, |ui| {
        window_body(ui);
        ui.set_width((ctx.content_rect().width() - 72.0).clamp(234.0, 456.0));
        ui.label(heading(ui, title, 18.0));
        egui::ScrollArea::vertical().id_salt("delete_details")
            .max_height((ctx.content_rect().height() - 192.0).max(100.0))
            .auto_shrink([false, true]).show(ui, |ui| {
                if !detail.is_empty() { ui.add(egui::Label::new(secondary(detail)).wrap()); }
                ui.add(egui::Label::new(heading(ui, item, 15.0)).wrap());
                message(ui, Tone::Warning, consequence);
            });
        actions(ui, |ui| {
            if ui.button("Cancel").clicked() { answer = Some(false); }
            if action(ui).clicked() { answer = Some(true); }
        });
    });
    if modal.should_close() { Some(false) } else { answer }
}

const RECORD_H: f32 = 54.0;

/// Two-line navigator used for tube pieces and database records. Reserve
/// the trailing value before shortening the name. The tooltip retains both.
pub fn record(ui: &mut Ui, name: &str, detail: &str, value: &str, icon: Option<crate::controls::Mark>, selected: bool) -> Response {
    record_with_hint(ui, name, detail, value, icon, selected, detail)
}

pub fn record_with_hint(ui: &mut Ui, name: &str, detail: &str, value: &str, icon: Option<crate::controls::Mark>, selected: bool, hint: &str) -> Response {
    use egui::{Align2, Rect};
    let t = th();
    let h = if detail.is_empty() { 34.0 } else { RECORD_H };
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), selected, name));
    if !ui.is_rect_visible(r) { return response; }
    let ink = if selected { t.accent_fg } else { t.text_strong };
    let bg = if selected { t.accent_soft } else if response.hovered() { t.hover } else { t.card };
    let stroke = if selected || response.has_focus() { Stroke::new(1.5, t.accent_fg) } else { Stroke::new(1.0, t.border) };
    let painter = ui.painter_at(r);
    painter.rect(r, 6, bg, stroke, egui::StrokeKind::Inside);
    let left = if let Some(icon) = icon {
        let mark = Rect::from_center_size(r.left_top() + vec2(18.0, 17.0), egui::Vec2::splat(18.0));
        icon.paint(&painter, mark, ink, t.accent_fg);
        32.0
    } else { 10.0 };
    let face = weight(ui, 13.5);
    let (end, _) = elide(ui, value, face.clone(), r.width() * 0.44);
    let right = painter.text(r.right_top() + vec2(-10.0, 8.0), Align2::RIGHT_TOP, end, face.clone(), ink);
    let (title, _) = elide(ui, name, face.clone(), r.width() - left - 18.0 - right.width());
    painter.text(r.min + vec2(left, 8.0), Align2::LEFT_TOP, title, face, ink);
    if !detail.is_empty() {
        let font = FontId::proportional(12.0);
        let (line, _) = elide(ui, detail, font.clone(), r.width() - 20.0);
        painter.text(r.min + vec2(10.0, 29.0), Align2::LEFT_TOP, line, font, t.text_dim);
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let tip = format!("{name}  {value}\n{hint}");
    response.on_hover_text(tip.trim_end())
}

/// One multi-select record, including the details needed to decide. Size
/// from the text so a long item or date wraps inside the click target.
pub fn check_record(ui: &mut Ui, name: &str, sub: &str, attention: &str, on: bool) -> Response {
    use egui::{Rect, Sense, StrokeKind, TextFormat, WidgetInfo};
    let t = th();
    let ink = if on { t.accent_fg } else { t.text_strong };
    let mut text = egui::text::LayoutJob::default();
    text.wrap.max_width = (ui.available_width() - 52.0).max(30.0);
    text.append(name, 0.0, TextFormat::simple(weight(ui, 14.0), ink));
    if !sub.is_empty() { text.append(&format!("\n{sub}"), 0.0, TextFormat::simple(FontId::proportional(12.5), t.text_dim)); }
    if !attention.is_empty() { text.append(&format!("\n{attention}"), 0.0, TextFormat::simple(weight(ui, 12.5), t.warn_fg)); }
    let g = ui.painter().layout_job(text);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), (g.size().y + 18.0).max(42.0)), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), on, format!("{name} {sub} {attention}")));
    if ui.is_rect_visible(r) {
        let fill = if on { t.accent_soft } else if resp.hovered() { t.hover } else { t.card };
        let border = if resp.has_focus() || resp.hovered() || on { Stroke::new(1.5, t.accent_fg) }
            else { Stroke::new(1.0, t.border) };
        let p = ui.painter_at(r);
        p.rect(r, 6, fill, border, StrokeKind::Inside);
        let mark = Rect::from_center_size(r.left_top() + vec2(21.0, 19.0), egui::Vec2::splat(17.0));
        if on {
            p.rect_filled(mark, 4, t.accent);
            crate::controls::Mark::Check.paint(&p, mark, Color32::WHITE, Color32::WHITE);
        } else {
            p.rect_stroke(mark, 4, Stroke::new(1.0, t.control_edge), StrokeKind::Inside);
        }
        p.galley(r.min + vec2(40.0, 9.0), g, ink);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A decision with its consequence always visible. The entire row is one
/// keyboard-focusable control, including the explanation underneath.
pub fn choice(ui: &mut Ui, label: &str, detail: &str, tone: Tone) -> Response {
    let t = th();
    let width = ui.available_width().max(1.0);
    let wrap = (width - 52.0).max(1.0);
    let (fill, ink) = tone.colors();
    let title = ui.painter().layout(label.to_owned(), weight(ui, 14.0), if tone == Tone::Neutral { t.text_strong } else { ink }, wrap);
    let body = ui.painter().layout(detail.to_owned(), FontId::proportional(12.5), t.text_dim, wrap);
    let size = vec2(width, (title.size().y + body.size().y + 19.0).max(52.0));
    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), format!("{label}. {detail}")));
    let active = r.hovered() || r.has_focus();
    let edge = if active { Stroke::new(1.5, if tone == Tone::Neutral { t.accent_fg } else { ink }) } else { Stroke::new(1.0, t.border) };
    let bg = if r.is_pointer_button_down_on() { fill } else if active { t.hover } else { t.card };
    ui.painter().rect(rect, 6, bg, edge, egui::StrokeKind::Inside);
    let at = rect.left_top() + vec2(12.0, 8.0);
    ui.painter().galley(at + vec2(0.0, title.size().y + 2.0), body, t.text_dim);
    ui.painter().galley(at, title, ink);
    let arrow = crate::controls::Mark::Chevron(crate::engine::arrange::Dir::Right);
    arrow.paint(ui.painter(), egui::Rect::from_center_size(rect.right_center() - vec2(18.0, 0.0), vec2(14.0, 14.0)), ink, ink);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Relocatable inspector over a drawing. Start on the right below the
/// ribbon and leave enough space to change tools on a compact display.
pub fn inspector<'a>(ctx: &egui::Context, title: &str, width: f32, height: f32) -> egui::Window<'a> {
    let bounds = ctx.content_rect();
    let height = height.min((bounds.height() - 250.0).max(215.0));
    egui::Window::new(title.to_owned())
        .id(egui::Id::unique(title))
        .pivot(egui::Align2::RIGHT_TOP)
        .default_pos(bounds.right_top() + vec2(-14.0, 182.0))
        .frame(Frame::window(&ctx.global_style()).fill(th().pane_header))
        .default_size([width, height])
        .min_width(width.min(300.0))
        .max_height((bounds.height() - 100.0).max(height))
        .collapsible(false)
        .vscroll(true)
}

/// Wide grids scroll within their section. Ordinary labels and wrapped
/// toolbars still receive the actual width of the panel.
pub fn overflow<R>(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, body: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width().max(1.0);
    // A horizontal scroll area consumes both axes of a reveal request.
    // Pass the row on to the surrounding page only if this card handled it.
    let ctx = ui.ctx().clone();
    let requested = |id| ctx.input(|i| i.has_accesskit_action_request(id, egui::accesskit::Action::ScrollIntoView));
    let pending = ui.memory(|m| m.focused()).filter(|&id| requested(id));
    let result = egui::ScrollArea::horizontal().id_salt(salt).auto_shrink([false, true]).show(ui, |ui| {
        ui.set_max_width(width);
        body(ui)
    });
    if let Some(id) = pending
        && !requested(id)
        && let Some(r) = ui.ctx().read_response(id)
        && r.layer_id == ui.layer_id()
    {
        // UX11: keep the immediate scroll requested by the keyboard.
        // Otherwise a second Tab can occur while the first field is hidden.
        ui.scroll_to_rect_animation(row_bounds(ui, &r), None, egui::style::ScrollAnimation::none());
    }
    result.inner
}

/// A titled section in an inspector or page. Label and summary can wrap
/// independently of the controls and do not claim horizontal scroll space.
pub fn section<R>(ui: &mut Ui, title: &str, sub: &str, body: impl FnOnce(&mut Ui) -> R) -> R {
    surface().show(ui, |ui| {
        ui.set_width(ui.available_width().max(1.0));
        if !title.is_empty() {
            ui.label(heading(ui, title, 15.0));
        }
        if !sub.is_empty() {
            ui.label(secondary(sub));
        }
        if !title.is_empty() || !sub.is_empty() {
            ui.add_space(3.0);
        }
        body(ui)
    }).inner
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Info,
    Good,
    Warning,
    Danger,
}

impl Tone {
    pub fn colors(self) -> (Color32, Color32) {
        let t = th();
        match self {
            Self::Neutral => (t.hover, t.text_dim),
            Self::Info => (t.accent_soft, t.accent_fg),
            Self::Good => (t.ok_bg, t.ok_fg),
            Self::Warning => (t.warn_bg, t.warn_fg),
            Self::Danger => (t.danger_bg, t.danger_fg),
        }
    }
}

/// For a short state. Always include its name so colour isn't the only cue.
pub fn badge(ui: &mut Ui, tone: Tone, text: &str) -> Response {
    let (fill, ink) = tone.colors();
    crate::ui_parts::chip(ui, text, fill, ink)
}

/// Distinguish part designs from the total number of pieces ordered.
pub fn parts_badge(ui: &mut Ui, designs: usize, pieces: u64, noun: &str) {
    let text = if designs == 0 {
        format!("No {noun}s")
    } else {
        format!("{} · {}", count(designs, noun), count(pieces, "pc"))
    };
    badge(ui, Tone::Info, &text);
}

/// In-flow feedback. Long messages wrap inside the panel instead of widening it.
pub fn message(ui: &mut Ui, tone: Tone, text: &str) {
    notice(ui, tone, text, true);
}

/// UX10: an inspector changes the current selection as the operator edits.
/// Keep that selection visible above the scrolling fields even on a short
/// display. Long references have a full tooltip and can't displace the form.
pub fn scope_line(ui: &mut Ui, ready: bool, text: &str) {
    notice(ui, if ready { Tone::Info } else { Tone::Warning }, text, false);
}

fn notice(ui: &mut Ui, tone: Tone, text: &str, wrap: bool) {
    if text.is_empty() {
        return;
    }
    let (fill, ink) = tone.colors();
    let area = Frame::new()
        .fill(fill)
        .inner_margin(Margin::symmetric(12, 8))
        .corner_radius(5)
        .show(ui, |ui| {
            ui.set_width(ui.available_width().max(1.0));
            let label = egui::Label::new(RichText::new(text).size(13.0).color(ink));
            if wrap {
                ui.add(label.wrap());
            } else {
                ui.add(label.truncate());
            }
        }).response.rect;
    let bar = egui::Rect::from_min_max(area.left_top() + vec2(2.0, 4.0), area.left_bottom() + vec2(5.0, -4.0));
    ui.painter().rect_filled(bar, 2, ink);
}

/// Keep the action stable while confirming the copy at the source. Large
/// programs and clipboard formats are created only when requested.
pub fn copy_button(ui: &mut Ui, label: &str, hint: &str, contents: impl FnOnce() -> String) -> bool {
    let id = ui.next_auto_id().with("copied");
    let now = ui.input(|i| i.time);
    let copied = ui.data(|d| d.get_temp::<f64>(id).is_some_and(|until| until > now));
    let title = if copied { RichText::new("Copied").color(th().ok_fg) } else { RichText::new(label) };
    let clicked = ui.add(egui::Button::new(title).min_size(vec2(62.0, CONTROL))).on_hover_text(hint).clicked();
    if clicked {
        ui.ctx().copy_text(contents());
        ui.data_mut(|d| d.insert_temp(id, now + 1.6));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(1650));
    }
    clicked
}

/// The same magnifier, clear target and keyboard behavior for each list.
/// Return true on Enter so a single-result search can go straight to it.
pub fn search(ui: &mut Ui, query: &mut String, hint: &str, width: f32) -> bool {
    let id = ui.next_auto_id().with("search");
    search_field(ui, query, hint, width, id, false)
}

/// A popup can request focus once when it opens. Subsequent frames keep
/// keyboard navigation available to its results.
pub fn search_field(ui: &mut Ui, query: &mut String, hint: &str, width: f32, id: egui::Id, focus: bool) -> bool {
    let find = find_requested(ui);
    search_input(ui, query, hint, width, id, focus, find)
}

/// A split view can reserve Ctrl+F for its main list before it draws a
/// secondary filter. Keep the same select-all and scroll behaviour.
pub fn search_input(ui: &mut Ui, query: &mut String, hint: &str, width: f32, id: egui::Id, focus: bool, find: bool) -> bool {
    use crate::controls::Mark;
    let width = width.min(ui.available_width()).max(64.0);
    let field = ui.add(
        egui::TextEdit::singleline(query)
            .id(id)
            .desired_width(width)
            .margin(Margin { left: 26, right: 24, top: 6, bottom: 6 })
            .hint_text(hint),
    ).accessible_name(hint);
    if focus || find { field.request_focus(); }
    if find {
        // A second search replaces the text only when the user types.
        // Cursor positions count characters, including non-ASCII names.
        use egui::text::{CCursor, CCursorRange};
        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(query.chars().count()))));
            state.store(ui.ctx(), id);
        }
        field.scroll_to_me(None);
    }
    let center = field.rect.left_center() + vec2(14.0, 0.0);
    Mark::Search.paint(ui.painter(), egui::Rect::from_center_size(center, egui::Vec2::splat(16.0)), th().text_dim, th().accent);
    if !query.is_empty() {
        let clear = egui::Rect::from_center_size(field.rect.right_center() - vec2(13.0, 0.0), egui::Vec2::splat(21.0));
        let resp = ui.interact(clear, id.with("clear"), egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Clear search"));
        if resp.hovered() || resp.has_focus() {
            ui.painter().rect_filled(clear, 4, th().hover);
        }
        for sign in [-1.0, 1.0] {
            let v = vec2(3.5, sign * 3.5);
            ui.painter().line_segment([clear.center() - v, clear.center() + v], Stroke::new(1.5, th().text_dim));
        }
        if resp.on_hover_text("Clear search").clicked() {
            query.clear();
            field.request_focus();
        }
    }
    field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// UX11: keep numeric columns aligned while references and descriptions
/// share the extra room. A zero weight leaves a column at its minimum.
#[derive(Clone, Copy)]
pub struct Column {
    heading: &'static str,
    hint: &'static str,
    width: f32,
    weight: f32,
    right: bool,
}

pub fn column(heading: &'static str, width: f32) -> Column {
    Column { heading, hint: "", width, weight: 0.0, right: false }
}

impl Column {
    pub fn grow(mut self, weight: f32) -> Self { self.weight = weight; self }
    pub fn number(mut self) -> Self { self.right = true; self }
    pub fn hint(mut self, hint: &'static str) -> Self { self.hint = hint; self }
}

pub struct TableRow<'a> {
    pub rect: egui::Rect,
    pub y: f32,
    columns: &'a [Column],
}

impl TableRow<'_> {
    pub fn cell(&self, i: usize) -> egui::Rect {
        let x = self.columns[..i].iter().map(|c| c.width).sum::<f32>();
        egui::Rect::from_min_size(self.rect.min + vec2(x + 6.0, 0.0), vec2(self.columns[i].width - 12.0, self.rect.height()))
    }

    pub fn text(&self, ui: &Ui, i: usize, text: &str, face: FontId, ink: Color32) {
        let cell = self.cell(i);
        if self.columns[i].right {
            let (line, _) = elide(ui, text, face.clone(), cell.width());
            ui.painter().text(egui::pos2(cell.right(), self.y), egui::Align2::RIGHT_CENTER, line, face, ink);
        } else {
            row_label(ui, egui::pos2(cell.left(), self.y), cell.right(), text, face, ink);
        }
    }

    pub fn badge(&self, ui: &Ui, i: usize, text: &str, tone: Tone) {
        let cell = self.cell(i);
        let (bg, ink) = tone.colors();
        let face = weight(ui, 12.0);
        let (line, _) = elide(ui, text, face.clone(), cell.width() - 12.0);
        let label = ui.painter().layout_no_wrap(line, face, ink);
        let size = label.size() + vec2(12.0, 5.0);
        let x = if self.columns[i].right { cell.right() - size.x } else { cell.left() };
        let at = egui::pos2(x, self.y - size.y / 2.0);
        ui.painter().rect_filled(egui::Rect::from_min_size(at, size), 5, bg);
        ui.painter().galley(at + vec2(6.0, 2.5), label, ink);
    }
}

/// UX10: reveal a row selected in another view without moving the list
/// if the entire record is already visible. Pass None for ordinary scrolling.
pub fn visible_rows(
    ui: &mut Ui, area: egui::ScrollArea, id: impl egui::AsIdSalt + Copy,
    height: f32, count: usize, reveal: Option<usize>,
    draw: impl FnOnce(&mut Ui, std::ops::Range<usize>),
) {
    let key = ui.scope_id().with(("record_offset", id));
    let mut area = area.id_salt(id).min_scrolled_height(1.0).auto_shrink([false, false]);
    if let Some(index) = reveal.filter(|&i| i < count) {
        let offset = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or_default();
        let y = index as f32 * (height + ui.spacing().item_spacing.y);
        let first = (y + height - ui.available_height()).clamp(0.0, y);
        if offset < first || offset > y {
            area = area.vertical_scroll_offset(offset.clamp(first, y));
        }
    }
    let out = area.show_rows(ui, height, count, draw);
    ui.data_mut(|d| d.insert_temp(key, out.state.clamped_offset().y));
}

/// Read-only data with a fixed header and one hit target per record.
/// Only create the visible rows. Reveal a selection made elsewhere once,
/// with the smallest scroll needed to show the entire record.
pub struct Table {
    id: &'static str,
    columns: Vec<Column>,
    height: f32,
    requested: Option<usize>,
}

pub fn table(id: &'static str, columns: Vec<Column>, height: f32) -> Table {
    Table { id, columns, height, requested: None }
}

impl Table {
    /// A search or import may bring even the same row back into view.
    pub fn reveal(mut self, requested: Option<usize>) -> Self {
        self.requested = requested;
        self
    }

    pub fn show(
        self, ui: &mut Ui, count: usize, selected: Option<usize>,
        mut draw: impl FnMut(&mut Ui, usize, TableRow<'_>),
    ) {
        let Self { id, mut columns, height, requested } = self;
        let minimum = columns.iter().map(|c| c.width).sum::<f32>();
        let stretch = columns.iter().map(|c| c.weight).sum::<f32>();
        let width = (ui.available_width() - 12.0).max(minimum);
        if stretch > 0.0 {
            for c in &mut columns { c.width += (width - minimum) * c.weight / stretch; }
        }
        ui.push_id((id, height.to_bits()), |ui| {
            egui::ScrollArea::horizontal().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_min_width(width);
                ui.spacing_mut().item_spacing.y = 3.0;
                let (_, rect) = ui.allocate_space(vec2(width, 24.0));
                let header = TableRow { rect, y: rect.center().y, columns: &columns };
                let face = weight(ui, 12.0);
                for (i, c) in columns.iter().enumerate() {
                    if c.heading.is_empty() { continue; }
                    // Include the padding in the hover target, without adding
                    // a tab stop or making the heading look like a sort button.
                    let area = header.cell(i).expand2(vec2(6.0, 0.0));
                    let r = ui.interact(area, ui.make_persistent_id((id, "column", i)), egui::Sense::hover());
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColumnHeader, true, c.heading));
                    let help = !c.hint.is_empty();
                    let ink = if help && r.hovered() { th().accent_fg } else { th().text_dim };
                    header.text(ui, i, c.heading, face.clone(), ink);
                    if help { r.on_hover_text(c.hint); }
                }
                let changed = reveal_selection(ui, (selected, count));
                let reveal = if requested.is_some() { requested } else if changed { selected } else { None };
                visible_rows(ui, egui::ScrollArea::vertical(), "records", height, count, reveal, |ui, range| {
                    for i in range {
                        let (_, rect) = ui.allocate_space(vec2(width, height));
                        draw(ui, i, TableRow { rect, y: rect.center().y, columns: &columns });
                    }
                });
            });
        });
    }
}

/// UX11: compact tables use the same hit area, keyboard outline and
/// selection cues in Jobs and Bars. A selection has a rail as well as a tint.
pub fn table_row(ui: &Ui, row: &Response, selected: bool, alternate: bool) {
    let t = th();
    let r = row.rect;
    let painter = ui.painter_at(r);
    let bg = if selected { t.accent_soft } else if row.hovered() { t.hover }
        else if alternate { t.pane_header } else { t.panel };
    painter.rect_filled(r, 3, bg);
    if selected {
        painter.rect_filled(egui::Rect::from_min_size(r.min, vec2(3.0, r.height())), 2, t.accent_fg);
    }
    if row.has_focus() {
        painter.rect_stroke(r, 3, Stroke::new(1.5, t.accent_fg), egui::StrokeKind::Inside);
    }
}

/// Leave the rest of the row to its numbers and actions. The caller
/// supplies the unabridged value in the row's hover text and accessible name.
pub fn row_label(ui: &Ui, left: egui::Pos2, end: f32, text: &str, font: FontId, ink: Color32) {
    let (line, _) = elide(ui, text, font.clone(), (end - left.x).max(0.0));
    ui.painter().text(left, egui::Align2::LEFT_CENTER, line, font, ink);
}

/// The object being acted on, especially useful after a right-click on
/// an unselected row. Keep the full reference available on hover.
pub fn menu_header(ui: &mut Ui, title: &str) {
    ui.set_min_width(210.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    let (short, _) = elide(ui, title, weight(ui, 12.0), 255.0);
    ui.add(egui::Label::new(caption(ui, short)).selectable(false)).on_hover_text(title);
    ui.separator();
}

/// UX7: egui closes command menus on a pointer click. Give an activated
/// row in this popup the same effect from the keyboard. A key used by
/// the trigger or an editor in another layer must not dismiss the menu.
pub fn command_items<R>(ui: &mut Ui, draw: impl FnOnce(&mut Ui) -> R) -> R {
    let result = draw(ui);
    if ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space))
        && let Some(row) = ui.memory(|m| m.focused()).and_then(|id| ui.ctx().read_response(id))
        && row.layer_id == ui.layer_id() && row.clicked()
    {
        ui.close();
    }
    result
}

/// A drawn chevron has no text. Expose its purpose and the same open
/// state on the button for assistive technology.
pub fn popup_state(trigger: &Response, kind: egui::accesskit::HasPopup, open: bool) {
    // The first Tab after a pointer click starts at this menu. Leave a
    // search field that took focus during opening ready for typing.
    if open && (trigger.clicked() || trigger.secondary_clicked()) && !trigger.ctx.egui_wants_keyboard_input() {
        trigger.request_focus();
    } else if !open && trigger.has_focus() && trigger.ctx.input(|i| i.pointer.any_click()) {
        trigger.surrender_focus();
    }
    trigger.ctx.accesskit_node_builder(trigger.id, |n| {
        n.set_has_popup(kind);
        n.set_expanded(open);
    });
}

fn menu_dismissed(trigger: &Response) {
    let ctx = &trigger.ctx;
    // Give Escape to the front menu only. A folded group, a dialog or
    // an active drawing operation may also be listening for this key.
    let cancel = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if cancel || ctx.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)) {
        trigger.request_focus();
    }
}

/// UX7: a menu with checkboxes, a search or an editor owns its dismissal.
/// When the user leaves it with the keyboard, resume Tab at its button.
pub fn popup<R>(trigger: &Response, popup: egui::Popup<'_>, draw: impl FnOnce(&mut Ui) -> R) -> Option<egui::InnerResponse<R>> {
    let out = popup.show(draw);
    let closed = out.as_ref().is_some_and(|r| r.response.should_close());
    popup_state(trigger, egui::accesskit::HasPopup::Menu, out.is_some() && !closed);
    if closed { menu_dismissed(trigger); }
    out
}

/// A list of commands closes on the first choice. For multiple settings
/// in one menu, use popup with CloseOnClickOutside instead.
pub fn command_menu<R>(trigger: &Response, draw: impl FnOnce(&mut Ui) -> R) -> Option<egui::InnerResponse<R>> {
    popup(trigger, egui::Popup::menu(trigger), |ui| command_items(ui, draw))
}

/// UX11: a short editor attached to a button. Keep field borders, button
/// padding and a stable width when the text or feedback changes. Clicking
/// an input does not dismiss the form.
pub fn form_popup(trigger: &Response, width: f32, draw: impl FnOnce(&mut Ui)) {
    let ctx = &trigger.ctx;
    let width = width.min((ctx.content_rect().width() - 48.0).max(120.0));
    let form = egui::Popup::from_toggle_button_response(trigger)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .layout(egui::Layout::top_down(egui::Align::Min))
        .frame(Frame::popup(&ctx.global_style()).inner_margin(INSET))
        .gap(4.0);
    let out = popup(trigger, form, |ui| {
        ui.set_width(width);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        form_spacing(ui);
        draw(ui);
    });
    popup_state(trigger, egui::accesskit::HasPopup::Dialog, out.is_some_and(|r| !r.response.should_close()));
}

/// A menu trigger you can recognize before opening it, in either font.
pub fn menu<R>(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<Option<R>> {
    let chevron = crate::controls::Mark::Chevron(crate::engine::arrange::Dir::Down);
    let out = ui.menu_button((title, chevron.atom(14.0)), |ui| command_items(ui, body));
    let id = egui::Popup::default_response_id(&out.response);
    let open = egui::Popup::is_id_open(ui.ctx(), id);
    popup_state(&out.response, egui::accesskit::HasPopup::Menu, open);
    if out.inner.is_some() && !open { menu_dismissed(&out.response); }
    out
}

/// An action whose visible label includes a quantity, part or destination.
/// Keep the keyboard target stable and the command visible to GUI_MAP.
pub fn named_primary(ui: &mut Ui, action: &'static str, label: &str, enabled: bool) -> Response {
    ui.push_id(action, |ui| primary(ui, label, enabled)).inner
}

/// Keep the action available when the current selection is no longer
/// the primary task, for example when a search has filtered it out.
pub fn named_action(ui: &mut Ui, action: &'static str, label: &str, prominent: bool) -> Response {
    if prominent {
        named_primary(ui, action, label, true)
    } else {
        named_button_sized(ui, action, label, true, vec2(0.0, ACTION))
    }
}

pub fn named_button(ui: &mut Ui, action: &'static str, label: &str) -> Response {
    named_button_sized(ui, action, label, true, egui::Vec2::ZERO)
}

pub fn named_button_sized(ui: &mut Ui, action: &'static str, label: &str, enabled: bool, size: egui::Vec2) -> Response {
    ui.push_id(action, |ui| ui.add_enabled(enabled, egui::Button::new(label).min_size(size))).inner
}

/// The primary action uses native button interaction, including keyboard
/// activation and disabled state. Keep hover, press and focus visible on fill.
pub fn primary(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    primary_sized(ui, label, enabled, vec2(0.0, ACTION))
}

pub fn primary_sized(ui: &mut Ui, label: &str, enabled: bool, size: egui::Vec2) -> Response {
    reserve_action(ui, label, weight(ui, 13.5), size.x);
    ui.scope(|ui| {
        let t = th();
        let w = &mut ui.visuals_mut().widgets;
        for (v, fill) in [
            (&mut w.inactive, t.accent),
            (&mut w.hovered, crate::ui_parts::darker(t.accent, 0.91)),
            (&mut w.active, crate::ui_parts::darker(t.accent, 0.79)),
        ] {
            v.bg_stroke = Stroke::NONE;
            v.weak_bg_fill = fill;
            v.fg_stroke.color = Color32::WHITE;
        }
        w.hovered.bg_stroke = Stroke::new(1.5, t.accent_border);
        let ink = if enabled {
            Color32::WHITE
        } else {
            w.inactive.weak_bg_fill = t.hover;
            w.inactive.bg_stroke = Stroke::new(1.0, t.border);
            ui.visuals_mut().disabled_alpha = 1.0;
            t.text_dim
        };
        let text = heading(ui, label, 13.5).color(ink);
        ui.add_enabled(enabled, egui::Button::new(text).min_size(size))
    }).inner
}

/// Keep the original order of actions. Allow a second line for long captions.
pub fn actions<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = ACTION;
        body(ui)
    }).inner
}

/// Keep space for the status message even with long job and part names.
pub fn status_item(ui: &mut Ui, text: &str, reserve: f32) -> Response {
    let limit = (ui.available_width() - reserve).max(55.0);
    let font = weight(ui, 13.0);
    let (title, _) = elide(ui, text, font.clone(), limit);
    ui.label(RichText::new(title).font(font).color(th().text_strong)).on_hover_text(text)
}

pub fn status_message(ui: &mut Ui, text: &str) {
    if !text.is_empty() {
        ui.add(egui::Label::new(RichText::new(text).size(13.0).color(th().text_dim)).truncate());
    }
}

/// Position readouts occupy the same slots in the sheet and part views.
/// Keep the precision provided by each view, even when zoomed in.
pub fn with_position(ui: &mut Ui, unit: crate::units::LenUnit, at: Option<[f64; 2]>, dp: usize, body: impl FnOnce(&mut Ui)) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.label(caption(ui, unit.suffix())).on_hover_text("Length unit · Settings → Nesting → Units");
        let slot = if ui.available_width() < 790.0 { 82.0 } else { 104.0 };
        for (idx, axis) in [(1, "Y"), (0, "X")] {
            ui.separator();
            let v = at.map_or_else(|| "—".to_owned(), |p| unit.num_dp(p[idx], dp));
            let text = format!("{axis}  {v}");
            let label = egui::Label::new(RichText::new(&text).monospace().size(12.5)).truncate();
            ui.add_sized([slot, 20.0], label);
        }
        ui.separator();
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), body);
    });
}

/// Scope form spacing to the dialog. Dense tables and ribbon fields keep
/// their own row heights.
pub fn form_spacing(ui: &mut Ui) {
    let spacing = ui.spacing_mut();
    spacing.interact_size.y = CONTROL;
    spacing.item_spacing = vec2(8.0, 6.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |c: Color32| {
            let rgb = egui::Rgba::from(c);
            0.2126 * rgb.r() + 0.7152 * rgb.g() + 0.0722 * rgb.b()
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn a_quick_shortcut_uses_the_modifiers_at_the_key_press() {
        use egui::{Event, Key, Modifiers};
        let press = |key, modifiers, pressed| Event::Key {
            key, physical_key: None, pressed, repeat: false, modifiers,
        };
        for (key, modifiers) in [
            (Key::Comma, Modifiers::COMMAND),
            (Key::F1, Modifiers::COMMAND),
            (Key::R, Modifiers::COMMAND),
            (Key::O, Modifiers::COMMAND),
            (Key::S, Modifiers::COMMAND),
            (Key::S, Modifiers::COMMAND | Modifiers::SHIFT),
        ] {
            let ctx = egui::Context::default();
            let mut focus = KeyboardFocus::default();
            let input = egui::RawInput {
                events: vec![press(key, modifiers, true), press(key, Modifiers::NONE, false)],
                ..Default::default()
            };
            ctx.run_pass(input, |ctx| {
                focus.begin(ctx);
                ctx.input(|i| {
                    assert!(!i.modifiers.command);
                    assert_eq!(command_press(i, key), Some(modifiers));
                });
                assert_eq!(focus.by_key, matches!(key, Key::Comma | Key::R));
            }).textures_delta.clear();
        }
    }

    #[test]
    fn a_later_control_press_and_key_repeat_cannot_trigger_a_command() {
        use egui::{Event, Key, Modifiers};
        let mut input = egui::InputState::default();
        input.modifiers = Modifiers::COMMAND;
        for (modifiers, repeat) in [(Modifiers::NONE, false), (Modifiers::COMMAND, true)] {
            input.events = vec![Event::Key {
                key: Key::S, physical_key: None, pressed: true, repeat, modifiers,
            }];
            assert_eq!(command_press(&input, Key::S), None);
        }
    }

    #[test]
    fn long_path_wraps_in_the_field_and_enter_keeps_it_one_value() {
        let ctx = egui::Context::default();
        let path = r"\\srv\Sheet Nesting\Library\Demo drawings\Large plate\Revision 2";
        let mut value = path.to_string();
        let mut draw = |events| {
            let mut result = None;
            let input = egui::RawInput { events, ..Default::default() };
            ctx.run_ui(input, |ui| {
                let edit = egui::TextEdit::singleline(&mut value).desired_width(181.0)
                    .layouter(&mut wrap_input).show(ui);
                assert!(edit.galley.rows.len() > 1);
                assert!(edit.galley.size().x <= edit.text_clip_rect.width() + 1.0);
                result = Some((edit.response.id, edit.response.lost_focus()));
            }).textures_delta.clear();
            result.unwrap()
        };
        let (id, _) = draw(vec![]);
        ctx.memory_mut(|m| m.request_focus(id));
        draw(vec![]);
        let (_, done) = draw(vec![egui::Event::Key {
            key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert!(done);
        assert_eq!(value, path);
    }

    #[test]
    fn tables_reveal_external_selections_without_building_hidden_records() {
        let ctx = egui::Context::default();
        for selected in [0, 35, 1, 9999, 5010] {
            let mut shown = false;
            let mut drawn = 0;
            for _ in 0..3 {
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(410.0, 144.0))),
                    ..Default::default()
                };
                shown = false;
                drawn = 0;
                ctx.run_ui(raw, |ui| {
                    table("materials", vec![column("Name", 144.0).grow(1.0)], 42.0).show(ui, 10000, Some(selected), |ui, i, row| {
                        drawn += 1;
                        if i == selected { shown = ui.clip_rect().expand(1.0).contains_rect(row.rect); }
                    });
                }).textures_delta.clear();
            }
            assert!(shown && drawn < 8, "row {selected}, {drawn} drawn");
        }
    }

    #[test]
    fn reveal_follows_the_selection_or_a_shorter_list_once() {
        let ctx = egui::Context::default();
        for (height, selection, expected) in [
            (520.0, 2, true), (520.0, 2, false), (250.0, 2, true), (250.0, 2, false),
            (350.0, 2, false), (350.0, 6, true), (350.0, 6, false),
        ] {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, height));
            let input = egui::RawInput { screen_rect: Some(rect), ..Default::default() };
            let mut reveal = false;
            ctx.run_pass(input, |ctx| {
                let ui = egui::Ui::new(ctx.clone(), egui::Id::unique("list"), egui::UiBuilder::new().max_rect(rect));
                reveal |= reveal_selection(&ui, selection);
            }).textures_delta.clear();
            assert_eq!(reveal, expected, "height {height}, selection {selection}");
        }
    }

    #[test]
    fn a_decision_opens_at_the_center_after_the_window_or_scale_changes() {
        let ctx = egui::Context::default();
        for size in [vec2(1440.0, 880.0), vec2(692.0, 461.0), vec2(900.0, 680.0)] {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let mut rect = egui::Rect::NOTHING;
            for _ in 0..4 {
                ctx.run_pass(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ctx| {
                    rect = prompt(ctx, "change", "Changed on disk", 498.0).show(ctx, |ui| {
                        ui.label("Choose which copy to keep.");
                    }).unwrap().response.rect;
                }).textures_delta.clear();
            }
            assert!(screen.contains_rect(rect), "{rect:?}");
            assert!(rect.center().distance(screen.center()) <= 2.0, "{rect:?} on {screen:?}");
        }
    }

    #[test]
    fn a_short_action_wraps_intact_after_a_nearly_full_row() {
        let ctx = egui::Context::default();
        ctx.run_ui(Default::default(), |ui| {
            ui.set_width(226.0);
            ui.horizontal_wrapped(|ui| {
                let first = ui.allocate_response(vec2(177.0, CONTROL), egui::Sense::hover());
                let button = danger(ui, "Delete part");
                assert!(button.rect.top() >= first.rect.bottom(), "{:?}", button.rect);
                assert!(button.rect.right() <= ui.max_rect().right());
                assert!(button.rect.height() <= ACTION);
            });
        }).textures_delta.clear();
    }

    #[test]
    fn visible_labels_name_inputs_in_grids_ribbons_and_both_settings_layouts() {
        use crate::widgets::{grid_row, hrow, value_row};
        for width in [320.0, 720.0] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut value = 4;
            let mut out = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(width);
                egui::Grid::new("properties").show(ui, |ui| {
                    grid_row(ui, "Quantity", |ui| ui.add(egui::DragValue::new(&mut value)));
                    value_row(ui, "Wall thickness", |ui| ui.add(egui::DragValue::new(&mut value).suffix(" mm")));
                });
                hrow(ui, "Priority", |ui| ui.add(egui::DragValue::new(&mut value)));
                crate::ui_parts::form_field(ui, "Material", |ui| {
                    egui::ComboBox::from_id_salt("metal").selected_text("Steel").show_choices(ui, |_| {});
                });
                crate::settings_ui::row(ui, "Description", |ui| {
                    ui.text_edit_singleline(&mut String::new());
                });
                crate::settings_ui::row(ui, "Limits", |ui| {
                    ui.add(egui::DragValue::new(&mut value)).accessible_name("Upper limit");
                });
            });
            out.textures_delta.clear();
            let nodes = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
            let mut names: Vec<_> = nodes.iter()
                .filter(|(_, n)| egui::accessibility::is_input(n.role()))
                .map(|(_, n)| {
                    n.label().or_else(|| {
                        let id = n.labelled_by().first()?;
                        let (_, label) = nodes.iter().find(|(candidate, _)| candidate == id)?;
                        label.value().or(label.label())
                    }).unwrap_or_default()
                }).collect();
            names.sort_unstable();
            assert_eq!(names, ["Description", "Material", "Priority", "Quantity", "Upper limit", "Wall thickness"]);
        }
    }

    #[test]
    fn exact_references_and_prefixes_come_first_and_keep_duplicate_positions_in_order() {
        let rows = [(3, "Back-AX"), (0, "Axle"), (4, "AX"), (2, "ax"), (5, "Axe"), (9, "Clip")];
        let ids = |query| reference_hits(rows, query).into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids(" aX "), [4, 2, 0, 5, 3]);
        assert_eq!(ids(" "), [3, 0, 4, 2, 5, 9]);
        assert!(ids("Unlisted").is_empty());
    }

    #[test]
    fn a_visible_record_stays_in_place_when_selected_from_another_view() {
        let ctx = egui::Context::default();
        let top = |pick| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(420.0, 285.0))),
                ..Default::default()
            };
            let mut y = None;
            ctx.run_ui(raw, |ui| {
                visible_rows(ui, egui::ScrollArea::vertical(), "layouts", 40.0, 2000, Some(pick), |ui, range| {
                    for i in range {
                        let (_, r) = ui.allocate_space(vec2(230.0, 40.0));
                        if i == 1988 { y = Some(r.top()); }
                    }
                });
            }).textures_delta.clear();
            y
        };
        assert_eq!(top(0), None);
        let anchor = top(1990).unwrap();
        assert_eq!(top(1988), Some(anchor));
        assert_eq!(top(1990), Some(anchor));
        assert_eq!(top(2), None);
    }

    #[test]
    fn find_replaces_the_query_in_the_front_window_only_after_typing() {
        use egui::{Event, Key, Modifiers};
        let ctx = egui::Context::default();
        let field = egui::Id::unique("sample_job_filter");
        let mut tasks = "Pôle 8".to_owned();
        let mut sheets = "Plate".to_owned();
        let mut frame = |events: Vec<Event>, open: bool| {
            let input = egui::RawInput { events, ..Default::default() };
            ctx.run_ui(input, |ui| {
                search_field(ui, &mut sheets, "Find on a sheet", 200.0, field.with("below"), false);
                if open {
                    window(&ctx, "sample_dialog", "Work orders", [600.0, 410.0], [410.0, 270.0]).show(&ctx, |ui| {
                        search_field(ui, &mut tasks, "Find work", 200.0, field, false);
                        let mut extra = String::new();
                        search_field(ui, &mut extra, "Further filter", 200.0, field.with("later"), false);
                    });
                }
            }).textures_delta.clear();
            (tasks.clone(), sheets.clone())
        };
        let find = || vec![
            Event::ModifiersChanged(Modifiers::COMMAND),
            Event::Key { key: Key::F, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND },
            Event::Key { key: Key::F, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::COMMAND },
            Event::ModifiersChanged(Modifiers::NONE),
        ];
        for _ in 0..4 { frame(vec![], true); }
        assert_eq!(frame(find(), true).0, "Pôle 8");
        assert_eq!(ctx.memory(|m| m.focused()), Some(field));
        assert_eq!(frame(vec![Event::Text("DEMO".into())], true), ("DEMO".into(), "Plate".into()));
        for _ in 0..4 { frame(vec![], false); }
        assert_eq!(frame(find(), false).1, "Plate");
        assert_eq!(ctx.memory(|m| m.focused()), Some(field.with("below")));
        assert_eq!(frame(vec![Event::Text("Ring".into())], false), ("DEMO".into(), "Ring".into()));
    }

    #[test]
    fn a_keyboard_window_enters_the_first_control_and_escape_goes_back_to_its_source() {
        use egui::Key;
        for size in [vec2(1440.0, 880.0), vec2(690.0, 460.0)] {
            let ctx = egui::Context::default();
            let mut focus = KeyboardFocus::default();
            let mut open = false;
            let mut frame = |key: Option<Key>| {
                let events = key.map(|key| egui::Event::Key {
                    key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
                }).into_iter().collect();
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
                let mut ids = [egui::Id::NULL; 4];
                ctx.run_ui(egui::RawInput { events, screen_rect: Some(screen), ..Default::default() }, |ui| {
                    focus.begin(&ctx);
                    if open && !escape(&ctx, "child") {
                        window(&ctx, "child", "Library", [680.0, 470.0], [640.0, 360.0]).show(&ctx, |ui| {
                            window_body(ui);
                            ui.set_min_size(ui.available_size());
                            let a = ui.allocate_response(vec2(90.0, 28.0), egui::Sense::click());
                            assert!(!a.clicked(), "Opening a window must not activate the first control");
                            ids[2] = a.id;
                            ids[3] = ui.allocate_response(vec2(90.0, 28.0), egui::Sense::click()).id;
                        });
                    } else { open = false; }
                    let button = ui.allocate_response(vec2(100.0, 28.0), egui::Sense::click());
                    if button.clicked() { open = true; }
                    ids[0] = button.id;
                    ids[1] = ui.allocate_response(vec2(105.0, 28.0), egui::Sense::click()).id;
                    focus.finish(&ctx);
                }).textures_delta.clear();
                ids
            };
            let [source, next, ..] = frame(None);
            frame(Some(Key::Tab));
            frame(Some(Key::Space));
            frame(None);
            frame(None);
            let [_, _, first, second] = frame(None);
            assert_eq!(ctx.memory(|m| m.focused()), Some(first), "First control at {size:?}");
            frame(Some(Key::Tab));
            assert_eq!(ctx.memory(|m| m.focused()), Some(second));
            frame(Some(Key::Escape));
            frame(None);
            frame(None);
            assert_eq!(ctx.memory(|m| m.focused()), Some(source));
            frame(Some(Key::Tab));
            assert_eq!(ctx.memory(|m| m.focused()), Some(next));
        }
    }

    #[test]
    fn tab_after_a_pointer_click_enters_the_open_menu_before_another_workspace_button() {
        use egui::{Event, Key, Modifiers, PointerButton};
        let ctx = egui::Context::default();
        let frame = |event: Option<Event>| {
            let mut trigger = egui::Pos2::ZERO;
            let mut first = None;
            let input = egui::RawInput { events: event.into_iter().collect(), ..Default::default() };
            ctx.run_ui(input, |ui| {
                let _ = ui.allocate_response(vec2(100.0, 26.0), egui::Sense::click());
                let menu = ui.allocate_response(vec2(100.0, 26.0), egui::Sense::click());
                trigger = menu.rect.center();
                command_menu(&menu, |ui| {
                    first = Some(ui.allocate_response(vec2(149.0, 26.0), egui::Sense::click()).id);
                });
                let _ = ui.allocate_response(vec2(100.0, 26.0), egui::Sense::click());
            }).textures_delta.clear();
            (trigger, first)
        };
        let pos = frame(None).0;
        frame(Some(Event::PointerMoved(pos)));
        for pressed in [true, false] {
            frame(Some(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }));
        }
        frame(None);
        let first = frame(None).1.unwrap();
        frame(Some(Event::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }));
        frame(None);
        assert_eq!(ctx.memory(|m| m.focused()), Some(first));
    }

    #[test]
    fn a_menu_button_reports_its_expanded_state_throughout_keyboard_navigation() {
        use egui::{Key, accesskit::HasPopup};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let frame = |key: Option<Key>| {
            let events = key.map(|key| egui::Event::Key {
                key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
            }).into_iter().collect();
            let mut id = egui::Id::NULL;
            let mut output = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                let trigger = ui.allocate_response(vec2(104.0, 26.0), egui::Sense::click());
                id = trigger.id;
                command_menu(&trigger, |ui| ui.label("Menu"));
            });
            output.textures_delta.clear();
            let nodes = &output.platform_output.accesskit_update.unwrap().nodes;
            let (_, trigger) = nodes.iter().find(|(n, _)| *n == id.accesskit_id()).unwrap();
            assert_eq!(trigger.has_popup(), Some(HasPopup::Menu));
            trigger.is_expanded()
        };
        assert_eq!(frame(None), Some(false));
        frame(Some(Key::Tab));
        frame(Some(Key::Space));
        assert_eq!(frame(None), Some(true));
        frame(Some(Key::Escape));
        assert_eq!(frame(None), Some(false));
    }

    #[test]
    fn keyboard_command_or_escape_returns_to_the_menu_and_leaves_forms_open_for_more_changes() {
        use egui::Key;
        for multi in [false, true] {
            for key in [Key::Escape, Key::Enter, Key::Space] {
                let ctx = egui::Context::default();
                let mut fired = 0;
                let mut frame = |key: Option<Key>| {
                    let events = key.map(|key| egui::Event::Key {
                        key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
                    }).into_iter().collect();
                    let mut ids = [egui::Id::NULL; 2];
                    ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                        let trigger = ui.allocate_response(vec2(89.0, 26.0), egui::Sense::click());
                        ids[0] = trigger.id;
                        let item = |ui: &mut Ui| {
                            if ui.allocate_response(vec2(120.0, 32.0), egui::Sense::click()).clicked() { fired += 1; }
                        };
                        if multi {
                            let menu = egui::Popup::menu(&trigger).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                            popup(&trigger, menu, item);
                        } else {
                            command_menu(&trigger, item);
                        }
                        ids[1] = ui.allocate_response(vec2(104.0, 26.0), egui::Sense::click()).id;
                    }).textures_delta.clear();
                    ids
                };
                let [button, next] = frame(None);
                frame(Some(Key::Tab));
                frame(Some(Key::Space));
                frame(None);
                frame(Some(Key::ArrowDown));
                frame(None);
                assert!(egui::Popup::is_any_open(&ctx));
                frame(Some(key));
                frame(None);
                if multi && key != Key::Escape {
                    assert!(egui::Popup::is_any_open(&ctx));
                    frame(Some(Key::Escape));
                    frame(None);
                }
                assert!(!egui::Popup::is_any_open(&ctx), "{multi} / {key:?}");
                assert_eq!(ctx.memory(|m| m.focused()), Some(button));
                frame(Some(Key::Tab));
                assert_eq!(ctx.memory(|m| m.focused()), Some(next));
                assert_eq!(fired, usize::from(key != Key::Escape));
            }
        }
    }

    #[test]
    fn keyboard_picks_or_cancels_then_tabs_to_the_next_field() {
        use egui::Key;
        for (key, expected) in [(Key::Escape, 2), (Key::Enter, 0), (Key::Space, 0)] {
            let ctx = egui::Context::default();
            let mut value = 2;
            let mut frame = |key: Option<Key>| {
                let events = key.map(|key| egui::Event::Key {
                    key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
                }).into_iter().collect();
                let input = egui::RawInput { events, ..Default::default() };
                let mut ids = [egui::Id::NULL; 2];
                ctx.run_ui(input, |ui| {
                    let menu = egui::ComboBox::from_id_salt("demo_picker").selected_text(value.to_string()).show_choices(ui, |ui| {
                        for k in 0..3 { ui.selectable_value(&mut value, k, k.to_string()); }
                    });
                    ids[0] = menu.response.id;
                    ids[1] = ui.allocate_response(vec2(100.0, 26.0), egui::Sense::click()).id;
                }).textures_delta.clear();
                ids
            };
            let [picker, next] = frame(None);
            frame(Some(Key::Tab));
            frame(Some(Key::Space));
            frame(None);
            frame(Some(Key::ArrowDown));
            frame(None);
            assert!(egui::ComboBox::is_open(&ctx, picker));
            frame(Some(key));
            frame(None);
            assert!(!egui::Popup::is_any_open(&ctx), "{key:?}");
            assert_eq!(ctx.memory(|m| m.focused()), Some(picker));
            frame(Some(Key::Tab));
            assert_eq!(ctx.memory(|m| m.focused()), Some(next));
            assert_eq!(value, expected);
        }
    }

    #[test]
    fn tab_reveals_a_clipped_control_once_and_clicking_resets_keyboard_feedback() {
        let ctx = egui::Context::default();
        let mut focus = KeyboardFocus::default();
        let mut frame = |events: Vec<egui::Event>, offset: Option<f32>| {
            let mut first = egui::Id::NULL;
            let mut last = egui::Rect::NOTHING;
            let mut visible = egui::Rect::NOTHING;
            let input = egui::RawInput { events, ..Default::default() };
            ctx.run_ui(input, |ui| {
                focus.begin(&ctx);
                let mut area = egui::ScrollArea::vertical().max_height(125.0);
                if let Some(y) = offset { area = area.vertical_scroll_offset(y); }
                area.show(ui, |ui| {
                    visible = ui.clip_rect();
                    first = ui.allocate_response(vec2(92.0, 25.0), egui::Sense::click()).id;
                    ui.add_space(300.0);
                    overflow(ui, "wide_card", |ui| {
                        last = ui.allocate_response(vec2(92.0, 25.0), egui::Sense::click()).rect;
                    });
                    ui.add_space(118.0);
                });
                focus.finish(&ctx);
            }).textures_delta.clear();
            (first, visible.contains_rect(last))
        };
        let (first, visible) = frame(vec![], None);
        assert!(!visible);
        ctx.memory_mut(|m| m.request_focus(first));
        frame(vec![egui::Event::Key {
            key: egui::Key::Tab, physical_key: None, pressed: true,
            repeat: false, modifiers: egui::Modifiers::NONE,
        }], None);
        // Allow the focus request and the nested scroll areas to lay out.
        // A normal scroll animation would still be in progress at this point.
        for _ in 0..4 { frame(vec![], None); }
        assert!(frame(vec![], None).1);
        frame(vec![], Some(0.0));
        assert!(!frame(vec![], None).1);
        frame(vec![egui::Event::PointerButton {
            pos: egui::pos2(10.0, 10.0), button: egui::PointerButton::Primary,
            pressed: true, modifiers: egui::Modifiers::NONE,
        }], None);
        assert!(!focus.by_key && focus.reveal.is_none());
    }

    #[test]
    fn tab_stays_with_a_window_covering_the_workspace_and_returns_after_resize() {
        let ctx = egui::Context::default();
        let small = vec2(640.0, 430.0);
        let wide = vec2(1440.0, 880.0);
        let frame = |size, tab, shift| {
            let modifiers = egui::Modifiers { shift, ..Default::default() };
            let events = if tab {
                vec![egui::Event::Key { key: egui::Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers }]
            } else { vec![] };
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut ids = [egui::Id::NULL; 3];
            ctx.run_ui(input, |ui| {
                ids[0] = ui.allocate_response(vec2(92.0, 25.0), egui::Sense::click()).id;
                window(&ctx, "task", "Work orders", [720.0, 480.0], [500.0, 310.0])
                    .fixed_size(small).show(&ctx, |ui| {
                        ui.set_min_size(ui.available_size());
                        ids[1] = ui.allocate_response(vec2(92.0, 25.0), egui::Sense::click()).id;
                        ids[2] = ui.allocate_response(vec2(92.0, 25.0), egui::Sense::click()).id;
                    });
            }).textures_delta.clear();
            ids
        };
        for _ in 0..4 { frame(small, false, false); }
        let [workspace, first, last] = frame(small, false, false);
        assert!(window_keys(&ctx, "task"));
        ctx.memory_mut(|m| m.request_focus(last));
        frame(small, true, false);
        frame(small, false, false);
        assert_eq!(ctx.memory(|m| m.focused()), Some(first));
        frame(small, true, true);
        frame(small, false, false);
        assert_eq!(ctx.memory(|m| m.focused()), Some(last));
        for _ in 0..4 { frame(wide, false, false); }
        ctx.memory_mut(|m| m.request_focus(last));
        frame(wide, true, false);
        frame(wide, false, false);
        assert_eq!(ctx.memory(|m| m.focused()), Some(workspace));
    }

    #[test]
    fn questions_capture_outside_clicks_and_release_the_workspace_on_close() {
        use egui::{Event, Modifiers, PointerButton, Pos2};
        let ctx = egui::Context::default();
        let frame = |question: bool, event: Option<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(900.0, 600.0))),
                events: event.into_iter().collect(), ..Default::default()
            };
            let mut workspace = (Pos2::ZERO, false);
            let mut decision = (Pos2::ZERO, false);
            ctx.run_ui(input, |ui| {
                if question {
                    prompt(&ctx, "save", "Changed on disk", 300.0).show(&ctx, |ui| {
                        let cancel = ui.button("Cancel");
                        decision = (cancel.rect.center(), cancel.clicked());
                    });
                } else {
                    short_window(&ctx, "feedback_form", "Feedback", 300.0).show(&ctx, |ui| {
                        ui.label("Describe what happened");
                    });
                }
                let background = ui.allocate_response(vec2(92.0, 25.0), egui::Sense::click_and_drag());
                workspace = (background.rect.center(), background.clicked() || background.dragged());
            }).textures_delta.clear();
            (workspace, decision)
        };
        let click = |question, pos| {
            frame(question, Some(Event::PointerMoved(pos)));
            let button = |pressed| Some(Event::PointerButton {
                pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            });
            frame(question, button(true));
            frame(question, button(false))
        };
        let drag = |question, pos| {
            frame(question, Some(Event::PointerMoved(pos)));
            let end = pos + vec2(30.0, 0.0);
            let button = |pos, pressed| Some(Event::PointerButton {
                pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            });
            frame(question, button(pos, true));
            let moving = frame(question, Some(Event::PointerMoved(end)));
            frame(question, button(end, false));
            moving.0.1
        };
        for _ in 0..5 { frame(true, None); }
        let ((tab, _), (cancel, _)) = frame(true, None);
        let ((_, switched), (_, dismissed)) = click(true, tab);
        assert!(!switched && !dismissed);
        assert!(!drag(true, tab));
        assert!(click(true, cancel).1.1);
        for _ in 0..5 { frame(false, None); }
        assert!(click(false, tab).0.1);
        assert!(drag(false, tab));
    }

    #[test]
    fn escape_belongs_to_the_front_child_and_workspace_keys_resume_after_close() {
        let ctx = egui::Context::default();
        let size = vec2(640.0, 430.0);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let base = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let show = |ctx: &egui::Context, child: bool| {
            window(ctx, "parent", "Parent", [720.0, 480.0], [210.0, 160.0])
                .fixed_size(size).show(ctx, |ui| { ui.set_min_size(ui.available_size()); });
            if child {
                prompt(ctx, "child", "Child", 260.0).show(ctx, |ui| { ui.label("Child"); });
            }
        };
        for _ in 0..3 {
            ctx.run_pass(base.clone(), |ctx| show(ctx, true)).textures_delta.clear();
        }
        let input = egui::RawInput {
            events: vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }],
            ..base.clone()
        };
        ctx.run_pass(input, |ctx| {
            assert!(!workspace_keys(ctx));
            assert!(!escape(ctx, "parent"));
            assert!(escape(ctx, "child"));
            assert!(!ctx.input(|i| i.key_pressed(egui::Key::Escape)));
            show(ctx, false);
        }).textures_delta.clear();
        for _ in 0..2 {
            ctx.run_pass(base.clone(), |ctx| show(ctx, false)).textures_delta.clear();
        }
        ctx.run_pass(base.clone(), |ctx| {
            assert!(window_keys(ctx, "parent"));
            assert!(!workspace_keys(ctx));
        }).textures_delta.clear();
        ctx.run_pass(base.clone(), |ctx| assert!(workspace_keys(ctx))).textures_delta.clear();
    }

    #[test]
    fn long_references_fit_in_one_line_without_splitting_a_character() {
        let fit = |text: &str| text.chars().count() <= 5;
        assert_eq!(truncate("Équerre", 0, fit), "Éque…");
        assert_eq!(truncate("Clip", 0, fit), "Clip");
        assert_eq!(truncate("Ø", 0, |_| false), "");
        assert_eq!(truncate("長さ", 0, |s| s.chars().count() == 1), "…");
        let calls = std::cell::Cell::new(0);
        let result = truncate(&"x".repeat(16_384), 0, |s| { calls.set(calls.get() + 1); fit(s) });
        assert_eq!(result, "xxxx…");
        assert!(calls.get() < 20);
    }

    #[test]
    fn controls_remain_distinct_in_both_themes() {
        for dark in [false, true] {
            let ctx = egui::Context::default();
            crate::theme::set_dark(&ctx, dark);
            let t = th();
            let style = ctx.global_style();
            let w = &style.visuals.widgets;
            for (name, widget) in [
                ("idle", &w.inactive), ("hovered", &w.hovered),
                ("pressed", &w.active), ("open", &w.open),
            ] {
                let edge = widget.bg_stroke;
                let fill = widget.weak_bg_fill;
                assert!(edge.width >= 1.0 && contrast(edge.color, fill) >= 3.0,
                    "{name} outline on {fill:?} in dark={dark}");
                assert!(contrast(widget.fg_stroke.color, fill) >= 4.5,
                    "{name} text on {fill:?} in dark={dark}");
            }
            for surface in [t.field, t.panel, t.card, t.pane_header, t.hover] {
                assert!(contrast(t.control_edge, surface) >= 3.0, "control outline on {surface:?}");
                assert!(contrast(t.accent_fg, surface) >= 3.0, "focus ring on {surface:?}");
            }
            assert!(contrast(t.accent_fg, t.accent_soft) >= 3.0, "selected row marker");
            for fill in [0.91, 0.79] {
                assert!(contrast(Color32::WHITE, crate::ui_parts::darker(t.accent, fill)) >= 4.5);
            }
            for state in [Tone::Neutral, Tone::Info, Tone::Good, Tone::Warning, Tone::Danger] {
                let (fill, ink) = state.colors();
                assert!(contrast(ink, fill) >= 4.5, "{ink:?} on {fill:?}");
            }
            for (ink, fill) in [
                (t.text_dim, t.field), (t.text, t.pressed), (t.danger_fg, t.field),
                (t.text_strong, t.accent_soft), (t.text_dim, t.card),
            ] {
                assert!(contrast(ink, fill) >= 4.5, "{ink:?} on {fill:?}");
            }
        }
    }

    #[test]
    fn accent_choices_keep_the_controls_legible_and_the_drawing_independent() {
        use crate::theme::{ACCENTS, palette, swatch_ink, TITLE_HOVER};
        for dark in [false, true] {
            let base = palette(dark, None);
            let levels = [0, 3, 14, 68, 128, 192, 255];
            let sample = levels.into_iter().flat_map(|r| levels.into_iter().flat_map(move |g|
                levels.into_iter().map(move |b| [r, g, b])));
            for rgb in ACCENTS.map(|(_, c)| c).into_iter().chain(sample) {
                let t = palette(dark, Some(rgb));
                let (fill, ink) = t.workspace_colors();
                let raw = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                assert!(contrast(swatch_ink(raw), raw) >= 4.5);
                assert!(contrast(fill, t.title) >= 3.0, "selected workspace {rgb:?}");
                assert!(contrast(ink, fill) >= 4.5);
                assert!(contrast(t.title_accent(), TITLE_HOVER) >= 4.5);
                for bg in [t.panel, t.pane_header, t.accent_soft, t.field, t.hover, t.card, t.bg] {
                    assert!(contrast(t.accent_fg, bg) >= 4.5, "{rgb:?} dark={dark} on {bg:?}");
                }
                for bg in [t.accent, crate::ui_parts::lerp_color(t.accent, Color32::WHITE, 0.10)] {
                    assert!(contrast(Color32::WHITE, bg) >= 4.5, "{rgb:?} on {bg:?}");
                }
                assert_eq!((t.selected_path, t.sheet, t.canvas_a), (base.selected_path, base.sheet, base.canvas_a));
                assert_eq!((t.warn_fg, t.danger_fg, t.ok_fg), (base.warn_fg, base.danger_fg, base.ok_fg));
            }
        }
    }

    #[test]
    fn title_controls_stand_out_in_both_workspaces_and_themes() {
        use crate::theme::{palette, TITLE_EDGE, TITLE_HOVER, TITLE_MUTED};
        for t in [palette(false, None), palette(true, None)] {
            let (fill, ink) = t.workspace_colors();
            assert!(contrast(fill, t.title) >= 3.0);
            assert!(contrast(ink, fill) >= 4.5);
            let (knob, icon) = t.switch_colors();
            assert!(contrast(icon, knob) >= 4.5);
            for band in [t.title, TITLE_HOVER] {
                for color in [TITLE_EDGE, knob] {
                    assert!(contrast(color, band) >= 3.0, "{color:?} on {band:?}");
                }
                for color in [TITLE_MUTED, t.title_accent(), Color32::WHITE] {
                    assert!(contrast(color, band) >= 4.5, "{color:?} on {band:?}");
                }
            }
        }
    }

    #[test]
    fn text_states_remain_legible_in_both_themes() {
        for t in [crate::theme::palette(false, None), crate::theme::palette(true, None)] {
            for (ink, fill) in [
                (t.icon_detail(), t.chrome), (t.text_dim, t.bg), (t.accent_fg, t.pane_header),
                (Color32::WHITE, crate::ui_parts::lerp_color(t.accent, Color32::WHITE, 0.10)),
                (t.text, t.field), (t.text_strong, t.card), (t.text_dim, t.panel),
                (t.text_dim, t.pane_header), (t.text_dim, t.hover),
                (t.accent_fg, t.accent_soft), (Color32::WHITE, t.accent),
                (t.ok_fg, t.ok_bg), (t.warn_fg, t.warn_bg), (t.danger_fg, t.danger_bg),
            ] {
                assert!(contrast(ink, fill) >= 4.5, "{ink:?} on {fill:?}");
            }
        }
    }
}
