//! The job's own sheets on screen: the Add sheets window (stock cards, or a
//! size of its own with a preview), which puts empty sheets in the job
//! (JS7), and the Nesting Explorer's "Nest all will use" bar (JS10): the
//! empty sheets added, the job's sheet list (click a line for how many,
//! move or remove) and then the stock and the job's sheet size. The rules
//! are `engine::sheetlist`, which the agents' `sheet-add` and `sheet-list`
//! operations call too.

use crate::engine::sheetlist;
use crate::nest::ListSheet;
use crate::stock::{Item, Stock};
use crate::stockpics;
use crate::theme::th;
use crate::App;
use eframe::egui;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke};

/// Which half of the Add sheets window is shown.
#[derive(Clone, Copy, Default, PartialEq)]
enum Tab {
    #[default]
    Stock,
    Size,
}

/// Which stock cards are shown.
#[derive(Clone, Copy, Default, PartialEq)]
enum Filter {
    #[default]
    All,
    Remnants,
    Sheets,
}

/// What the Add sheets window holds between frames.
#[derive(Default)]
pub struct SheetListUi {
    pub open: bool,
    /// The stock's sheets, remnants and drops for the job's material and
    /// thickness, read when the window opens (not locked ones, SS4), each
    /// with what is free of it for this job.
    items: Vec<Item>,
    /// Why the stock couldn't be read, if it couldn't.
    stock_note: Option<String>,
    /// The job it was opened for: switching jobs closes it, so its stock
    /// cards never go on another job's list.
    job: usize,
    tab: Tab,
    filter: Filter,
    /// The stock item picked on the stock half.
    pick_ref: Option<String>,
    /// The size of its own on the size half, mm.
    w: f64,
    h: f64,
    qty: u32,
    as_needed: bool,
    /// What the last Add said (text, it worked).
    said: Option<(String, bool)>,
}

/// A line's menu choice.
enum Act {
    Qty(Option<u32>),
    Move(usize),
    Remove,
}

/// A rounded pill of text, right-aligned at `right`; returns its box.
fn pill(p: &egui::Painter, right: egui::Pos2, text: &str, bg: Color32, fg: Color32, size: f32) -> Rect {
    let g = p.layout_no_wrap(text.to_string(), FontId::proportional(size), fg);
    let r = Rect::from_min_size(pos2(right.x - g.size().x - 12.0, right.y - g.size().y / 2.0 - 2.0), g.size() + vec2(12.0, 4.0));
    p.rect_filled(r, 9.0, bg);
    p.galley(r.min + vec2(6.0, 2.0), g, fg);
    r
}

/// "×2", or "all" for as many as needed.
fn qty_pill(q: Option<u32>) -> String {
    q.map_or("all".into(), |n| format!("×{n}"))
}

/// What the line is, in two lines: the stock reference or the size, then
/// what kind of sheet.
fn line_texts(l: &ListSheet, u: crate::units::LenUnit) -> (String, String, Color32) {
    if l.stock_ref.is_empty() {
        (u.size(l.w, l.h, 0), "Size of its own".into(), th().text_dim)
    } else if l.remnant {
        // Amber like its edge says remnant; the menu and tooltip say it in words.
        (l.stock_ref.clone(), u.size(l.w, l.h, 0), stockpics::remnant_edge())
    } else {
        (l.stock_ref.clone(), u.size(l.w, l.h, 0), th().text_dim)
    }
}

/// One step of the "Nest all will use" bar (JS10): its number in a circle,
/// then what it is; a step that leads nowhere in the warning colour.
fn plan_chip(ui: &mut egui::Ui, n: usize, text: &str, click: bool, warn: bool) -> egui::Response {
    let fg = if warn { th().warn_fg } else { th().text };
    let g = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(12.0), fg);
    let (rect, r) = ui.allocate_exact_size(vec2(g.size().x + 34.0, 22.0), if click { Sense::click() } else { Sense::hover() });
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let open = click && egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&r));
        let fill = if open || (click && r.hovered()) { th().hover } else { th().field };
        let edge = if click && r.hovered() { th().accent_border } else { th().border };
        p.rect(rect, 5.0, fill, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
        let c = pos2(rect.left() + 12.0, rect.center().y);
        p.circle_filled(c, 7.5, if warn { th().warn_bg } else { th().accent_soft });
        p.text(c, Align2::CENTER_CENTER, n.to_string(), FontId::proportional(10.0), if warn { th().warn_fg } else { th().accent_fg });
        p.galley(pos2(rect.left() + 24.0, rect.center().y - g.size().y / 2.0), g, fg);
    }
    if click {
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        r
    }
}

/// The small arrow between two steps of the bar, drawn (the app's font has
/// no arrow character).
fn plan_arrow(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 22.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let (c, s) = (rect.center(), Stroke::new(1.2, th().text_dim));
        let p = ui.painter();
        p.line_segment([pos2(c.x - 4.5, c.y), pos2(c.x + 4.0, c.y)], s);
        p.line_segment([pos2(c.x + 1.0, c.y - 3.0), pos2(c.x + 4.0, c.y)], s);
        p.line_segment([pos2(c.x + 1.0, c.y + 3.0), pos2(c.x + 4.0, c.y)], s);
    }
}

/// The line's menu: how many, move, remove.
fn line_menu(ui: &mut egui::Ui, i: usize, n: usize, l: &ListSheet, u: crate::units::LenUnit) -> Option<Act> {
    let mut act = None;
    ui.set_min_width(220.0);
    let (a, b, bc) = line_texts(l, u);
    ui.label(RichText::new(a).strong().color(th().text_strong));
    let kind = match (l.stock_ref.is_empty(), l.remnant) {
        (true, _) => String::new(),
        (false, true) => "Remnant from stock · ".into(),
        (false, false) => "Stock sheet · ".into(),
    };
    ui.label(RichText::new(if l.stock_ref.is_empty() { b } else { format!("{kind}{b}") }).size(11.0).color(bc));
    ui.add_space(4.0);
    let mut as_needed = l.qty.is_none();
    let mut q = l.qty.unwrap_or(1);
    ui.horizontal(|ui| {
        ui.label("How many");
        ui.add_enabled_ui(!as_needed, |ui| {
            if let Some(v) = stepper(ui, &mut q) {
                act = Some(Act::Qty(Some(v)));
            }
        });
    });
    if ui.checkbox(&mut as_needed, "As many as needed").on_hover_text("Nest all puts on this sheet everything that fits it; the lines after it get only what doesn't").changed() {
        act = Some(Act::Qty(if as_needed { None } else { Some(q) }));
    }
    ui.separator();
    if ui.add_enabled(i > 0, egui::Button::new("⬆  Move up")).clicked() {
        act = Some(Act::Move(i - 1));
        ui.close();
    }
    if ui.add_enabled(i + 1 < n, egui::Button::new("⬇  Move down")).clicked() {
        act = Some(Act::Move(i + 1));
        ui.close();
    }
    if ui.button(RichText::new("🗑  Remove from the list").color(th().warn_fg)).clicked() {
        act = Some(Act::Remove);
        ui.close();
    }
    act
}

/// − [n] +, 1 to 999; Some(new value) when it changed.
fn stepper(ui: &mut egui::Ui, q: &mut u32) -> Option<u32> {
    let before = *q;
    ui.spacing_mut().item_spacing.x = 2.0;
    if ui.add_enabled(*q > 1, egui::Button::new("−").min_size(vec2(24.0, 22.0))).on_hover_text("One sheet fewer").clicked() {
        *q -= 1;
    }
    ui.add(egui::DragValue::new(q).range(1..=sheetlist::MAX_QTY).speed(0.2));
    if ui.add_enabled(*q < sheetlist::MAX_QTY, egui::Button::new("+").min_size(vec2(24.0, 22.0))).on_hover_text("One sheet more").clicked() {
        *q += 1;
    }
    (*q != before).then_some(*q)
}

/// A stock item as a card to pick: the sheet drawn to a shared scale, its
/// reference, kind, size, what is free and what the list already asks of it.
fn stock_card(ui: &mut egui::Ui, it: &Item, scale: f32, on: bool, listed: Option<Option<u32>>, u: crate::units::LenUnit) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(170.0, 122.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, 7.0, if on { th().accent_soft } else if r.hovered() { th().hover } else { th().card });
    let edge = if on { Stroke::new(2.0, th().accent) } else if r.hovered() { Stroke::new(1.0, th().accent_border) } else { Stroke::new(1.0, th().border) };
    p.rect_stroke(rect, 7.0, edge, egui::StrokeKind::Inside);
    let band = Rect::from_min_size(rect.min + vec2(10.0, 10.0), vec2(rect.width() - 20.0, 54.0));
    let d = vec2(it.length as f32 * scale, it.width as f32 * scale);
    let origin = pos2(band.left(), band.center().y + d.y / 2.0);
    stockpics::paint_item(&p.with_clip_rect(band.expand(1.0)), origin, scale, it);
    pill(p, pos2(band.right(), band.top() + 9.0), &format!("{} free", it.qty), Color32::from_black_alpha(170), Color32::WHITE, 11.0);
    let x = rect.left() + 10.0;
    let mut y = band.bottom() + 8.0;
    p.text(pos2(x, y), Align2::LEFT_TOP, &it.reference, FontId::proportional(13.5), th().text_strong);
    let (kind, kc) = if it.kind.is_remnant() { ("Remnant", stockpics::remnant_edge()) } else { ("Sheet", th().text_dim) };
    p.text(pos2(rect.right() - 10.0, y + 1.0), Align2::RIGHT_TOP, kind, FontId::proportional(11.0), kc);
    y += 19.0;
    p.text(pos2(x, y), Align2::LEFT_TOP, u.size(it.length, it.width, 0), FontId::proportional(11.5), th().text);
    if let Some(q) = listed {
        pill(p, pos2(rect.right() - 8.0, y + 8.0), &format!("in job {}", qty_pill(q)), th().ok_bg, th().ok_fg, 10.5);
    }
    if on {
        p.circle_filled(rect.left_top() + vec2(12.0, 12.0), 8.0, th().accent);
        p.text(rect.left_top() + vec2(12.0, 12.0), Align2::CENTER_CENTER, "✔", FontId::proportional(10.0), Color32::WHITE);
    }
    r.on_hover_text("Click to pick it, double-click to add it straight away")
}

/// A size to pick in one click: "1524 × 1219".
fn size_chip(ui: &mut egui::Ui, on: bool, text: String) -> egui::Response {
    let fill = if on { th().accent_soft } else { th().card };
    let edge = if on { th().accent } else { th().border };
    let fg = if on { th().accent_fg } else { th().text };
    // Painted rather than framed: a Frame claims its rect directly, so a row
    // of them never wraps in `horizontal_wrapped` and pushes the window wide.
    let g = ui.painter().layout_no_wrap(text, FontId::proportional(12.0), fg);
    let pad = vec2(10.0, 3.0);
    let (rect, r) = ui.allocate_exact_size(g.size() + pad * 2.0, Sense::click());
    if ui.is_rect_visible(rect) {
        let edge = if r.hovered() && !on { th().text_dim } else { edge };
        ui.painter().rect(rect, 12.0, fill, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
        ui.painter().galley(rect.min + pad, g, fg);
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A tab of the window: label and a count beside it.
fn tab(ui: &mut egui::Ui, on: bool, label: &str, count: Option<usize>) -> egui::Response {
    let text = match count {
        Some(n) => format!("{label}  {n}"),
        None => label.to_string(),
    };
    let fill = if on { th().accent } else { th().card };
    let fg = if on { Color32::WHITE } else { th().text };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, if on { th().accent } else { th().border }))
        .corner_radius(14)
        .inner_margin(egui::Margin::symmetric(14, 5))
        .show(ui, |ui| ui.add(egui::Label::new(RichText::new(text).size(13.0).strong().color(fg)).extend()))
        .response
        .interact(Sense::click())
}

impl App {
    /// Nesting Explorer → Add sheet size… (JS1).
    pub fn open_sheet_list_add(&mut self) {
        let mut u = SheetListUi { open: true, job: self.cur_job, w: self.spec.w, h: self.spec.h, qty: 1, ..Default::default() };
        match Stock::load(&self.library_dir()) {
            Ok(st) => {
                let free = |it: &Item| it.qty + self.held.get(&it.reference).copied().unwrap_or(0);
                u.items = st.items.iter().filter(|it| sheetlist::check_stock_item(&self.spec, it).is_ok() && (free(it) > 0 || self.cfg.stock.allow_no_stock)).cloned().collect();
                for it in u.items.iter_mut() {
                    it.qty = free(it);
                }
                // Drops and remnants first (they're why the list is there),
                // then the sheets; biggest first within each.
                u.items.sort_by(|a, b| b.kind.is_remnant().cmp(&a.kind.is_remnant()).then((b.length * b.width).total_cmp(&(a.length * a.width))));
            }
            Err(e) => u.stock_note = Some(format!("The sheet stock can't be read: {e}")),
        }
        u.tab = if u.items.is_empty() { Tab::Size } else { Tab::Stock };
        self.sheet_list_ui = u;
    }

    /// Screenshots: the first stock item picked in the open window.
    pub fn sheet_list_ui_pick_demo(&mut self) {
        self.sheet_list_ui.pick_ref = self.sheet_list_ui.items.first().map(|i| i.reference.clone());
        self.sheet_list_ui.qty = 1;
    }

    /// Screenshots: the size half of the open window, on a standard drop.
    pub fn sheet_list_ui_size_demo(&mut self) {
        self.cfg.stock.drops.sizes = vec![[1828.8, 1219.2], [1219.2, 1219.2], [1219.2, 609.6], [609.6, 609.6]];
        self.sheet_list_ui.tab = Tab::Size;
        self.sheet_list_ui.w = 1219.2;
        self.sheet_list_ui.h = 609.6;
        self.sheet_list_ui.qty = 2;
    }

    /// Add sheets to the job (JS7): that many empty sheets added by hand
    /// (as many as needed: one, and the line on the job's sheet list), the
    /// first of them shown. One undo step.
    pub fn add_job_sheets(&mut self, l: ListSheet) -> Result<String, String> {
        // A stock sheet: still in the stock as it is now, not locked, and at
        // most what is free of it for this job.
        let free = if l.stock_ref.is_empty() {
            None
        } else {
            let st = Stock::load(&self.library_dir()).map_err(|e| format!("The sheet stock can't be read: {e}"))?;
            let it = st.get(&l.stock_ref).ok_or_else(|| format!("'{}' is no longer in the sheet stock.", l.stock_ref))?;
            sheetlist::check_stock_item(&self.spec, it)?;
            (!self.cfg.stock.allow_no_stock).then(|| crate::engine::stockflow::free_beyond(it, &self.held, &self.result.formats, self.result.sheets.len(), None))
        };
        let before = self.snapshot();
        let nested = self.result.sheets.iter().any(|s| !s.is_empty());
        let (m, first) = sheetlist::add_sheets(&mut self.spec, &mut self.result.sheets, &mut self.result.formats, l, free)?;
        self.push_undo(before);
        if nested {
            self.stale = true;
        }
        self.mark_cam_changed();
        self.cur_sheet = first;
        self.sel_placed = None;
        self.refresh();
        Ok(m)
    }

    /// Right-click a sheet → Take the parts off (JS9): one undo step.
    pub fn take_parts_off_sheet(&mut self, i: usize) {
        if i >= self.result.sheets.len() {
            return;
        }
        let before = self.snapshot();
        let (n, stayed) = crate::engine::take_parts_off(&mut self.result.sheets, &mut self.result.formats, &mut self.cut_lines, &mut self.manual_cuts, &self.spec, i);
        self.push_undo(before);
        // The sheet shown changed: no cut line or simulation of the one before.
        self.sel_placed = None;
        self.sel_cut = None;
        self.ssim = None;
        self.stale = true;
        self.mark_cam_changed();
        if !stayed && self.cur_sheet > i {
            self.cur_sheet -= 1;
        }
        self.refresh();
        self.status = if stayed {
            format!("Took the {n} part(s) off sheet {}; it stays, empty, and Nest all fills it first (Ctrl+Z puts them back).", i + 1)
        } else {
            format!("Took the {n} part(s) off sheet {} and the sheet went; Nest all nests them again (Ctrl+Z puts them back).", i + 1)
        };
    }

    /// Right-click a sheet → Remove this sheet: one undo step.
    pub fn remove_sheet(&mut self, i: usize) {
        if i >= self.result.sheets.len() {
            return;
        }
        let before = self.snapshot();
        let n = self.result.sheets[i].len() * crate::nest::runs_at(&self.result.formats, i);
        crate::engine::remove_sheet_at(&mut self.result.sheets, &mut self.result.formats, &mut self.cut_lines, &mut self.manual_cuts, i);
        self.push_undo(before);
        // The sheet shown changed: no cut line or simulation of the one before.
        self.sel_placed = None;
        self.sel_cut = None;
        self.ssim = None;
        if n > 0 {
            self.stale = true;
        }
        self.mark_cam_changed();
        if self.cur_sheet > i {
            self.cur_sheet -= 1;
        }
        self.refresh();
        self.status = format!("Sheet {} removed{} (Ctrl+Z puts it back).", i + 1, if n > 0 { format!(" — its {n} part(s) are no longer nested") } else { String::new() });
    }

    /// Take line `i` off the job's sheet list.
    pub fn remove_sheet_list_line(&mut self, i: usize) {
        let before = self.snapshot();
        if let Ok(l) = sheetlist::remove(&mut self.spec, i) {
            self.push_undo(before);
            self.sheet_list_changed();
            self.status = format!("Took {} off the job's sheet list (Ctrl+Z puts it back).", sheetlist::describe(&l));
        }
    }

    /// Move line `i` to place `to` (the order Nest all takes them in, JS3).
    pub fn move_sheet_list_line(&mut self, i: usize, to: usize) {
        let before = self.snapshot();
        if i != to && sheetlist::move_to(&mut self.spec, i, to).is_ok() {
            self.push_undo(before);
            self.sheet_list_changed();
            self.status = format!("Line {} moved to {}: Nest all takes the list top to bottom.", i + 1, to + 1);
        }
    }

    /// Empty the job's sheet list.
    pub fn clear_sheet_list(&mut self) {
        if self.spec.sheet_list.is_empty() {
            return;
        }
        self.checkpoint();
        self.spec.sheet_list.clear();
        self.sheet_list_changed();
        self.status = "The job's sheet list is empty: Nest all uses the stock and the job's sheet size again (Ctrl+Z puts it back).".into();
    }

    fn sheet_list_changed(&mut self) {
        if !self.result.sheets.is_empty() {
            self.stale = true;
        }
        self.refresh();
    }

    /// The "Nest all will use" bar under the Nesting Explorer's tree (JS10):
    /// what Nest all nests on, in its order. First the empty sheets added by
    /// hand (they are in the tree above), then each line of the job's sheet
    /// list (click one for how many, move or remove), then the stock and
    /// the job's sheet size as the Do All options say. "+ Sheet" opens Add
    /// sheets.
    pub(crate) fn nest_plan_bar(&mut self, ui: &mut egui::Ui) {
        let u = self.unit();
        let on = self.nest_on(ui.ctx());
        let grouped = self.group_nest && crate::nest::part_groups(&self.parts).len() > 1;
        let empty: Vec<usize> = (0..self.result.sheets.len()).filter(|&k| self.result.sheets[k].is_empty() && self.result.format(k, &self.spec).own).collect();
        let list = self.spec.sheet_list.clone();
        let mut act: Option<(usize, Act)> = None;
        let mut add = false;
        egui::Frame::new().fill(th().card).stroke(Stroke::new(1.0, th().border)).corner_radius(6).inner_margin(egui::Margin::same(7)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("NEST ALL WILL USE").size(10.5).color(th().text_dim))
                    .on_hover_text("Where Nest all puts the parts that aren't on a sheet you added, in this order. Sheets you added that have parts stay as they are.");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.visuals_mut().button_frame = false;
                    let b = ui.button(RichText::new("+ Sheet").size(12.0).color(th().accent_fg));
                    if b.on_hover_text("Add sheets to the job: a size, stock sheet, remnant or drop. They show up empty in the tree; open one to place parts by hand, or Nest all fills them first.").clicked() {
                        add = true;
                    }
                });
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                let mut n = 0;
                let mut step = |ui: &mut egui::Ui| {
                    if n > 0 {
                        plan_arrow(ui);
                    }
                    n += 1;
                    n
                };
                if !grouped {
                    if !empty.is_empty() {
                        let k = step(ui);
                        let nos: Vec<String> = empty.iter().map(|i| (i + 1).to_string()).collect();
                        let text = if empty.len() == 1 { format!("Empty sheet {}", nos[0]) } else { format!("{} empty sheets", empty.len()) };
                        plan_chip(ui, k, &text, false, false).on_hover_text(format!("Sheet {} in the tree above: you added {}, and Nest all fills {} first.", nos.join(", "), if empty.len() == 1 { "it" } else { "them" }, if empty.len() == 1 { "it" } else { "them" }));
                    }
                    for (i, l) in list.iter().enumerate() {
                        let k = step(ui);
                        let (a, _, _) = line_texts(l, u);
                        let text = format!("{a} {}", if l.qty.is_none() { "as needed".to_string() } else { qty_pill(l.qty) });
                        let r = plan_chip(ui, k, &text, true, false).on_hover_text(format!("{}\nClick to change how many, move or remove it.", sheetlist::describe(l)));
                        egui::Popup::menu(&r).show(|ui| {
                            if let Some(a) = line_menu(ui, i, list.len(), l, u) {
                                act = Some((i, a));
                            }
                        });
                    }
                }
                for t in on.steps(&u.dims(self.spec.w, self.spec.h, 0)) {
                    let k = step(ui);
                    plan_chip(ui, k, &t, false, on.warn()).on_hover_text(if grouped { "Groups nest in their own zones on the job's sheet size; the sheets you added and the sheet list aren't used." } else { "Set on the Sheet tab: Nest on" });
                }
            });
        });
        match act {
            Some((i, Act::Qty(q))) => {
                let before = self.snapshot();
                let now = ui.input(|inp| inp.time);
                if sheetlist::set_qty(&mut self.spec, i, q).is_ok() {
                    // Stepping or dragging the number is one undo step.
                    self.push_undo_coalesced(before, now);
                    self.sheet_list_changed();
                }
            }
            Some((i, Act::Move(to))) => self.move_sheet_list_line(i, to),
            Some((i, Act::Remove)) => self.remove_sheet_list_line(i),
            None => {}
        }
        if add {
            self.open_sheet_list_add();
        }
    }

    /// The Add sheets window (JS1, JS6): stock cards or a size of its own,
    /// how many, Add. It stays open for the next one.
    pub fn sheet_list_window(&mut self, ctx: &egui::Context) {
        if !self.sheet_list_ui.open {
            return;
        }
        if self.sheet_list_ui.job != self.cur_job {
            self.sheet_list_ui.open = false;
            return;
        }
        let u = self.unit();
        let mut open = true;
        let mut add: Option<ListSheet> = None;
        let mut close = false;
        let mat = self.mat_thk(self.spec.material, self.spec.thickness);
        let (material, thickness) = (self.spec.material, self.spec.thickness);
        let drops = self.cfg.stock.drops.sizes.clone();
        let listed: Vec<ListSheet> = self.spec.sheet_list.clone();
        let in_job: Vec<String> = self.result.formats.iter().take(self.result.sheets.len()).map(|f| f.stock_ref.clone()).collect();
        let job_size = (self.spec.w, self.spec.h);
        let s = &mut self.sheet_list_ui;
        // What the job takes of a stock item already: its sheets, or all
        // of it when its list line asks for as many as needed.
        let on_list = |r: &str| match listed.iter().find(|l| l.stock_ref == r && l.qty.is_none()) {
            Some(_) => Some(None),
            None => Some(in_job.iter().filter(|f| *f == r).count() as u32).filter(|&n| n > 0).map(Some),
        };
        egui::Window::new("Add sheets").open(&mut open).collapsible(false).resizable(false).min_width(580.0).max_width(580.0).anchor(Align2::CENTER_TOP, [0.0, 110.0]).show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            // What the sheets are for: the job's material, and the rule.
            ui.horizontal(|ui| {
                stockpics::swatch(ui, material, vec2(18.0, 18.0));
                ui.label(RichText::new(&mat).strong().color(th().text_strong));
                ui.label(RichText::new("· They go in the job empty: place parts on them by hand, or Nest all fills them first").color(th().text_dim));
            });
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if tab(ui, s.tab == Tab::Stock, "From stock", Some(s.items.len())).on_hover_text("Sheets, remnants and drops in stock for this material and thickness").clicked() {
                    s.tab = Tab::Stock;
                }
                if tab(ui, s.tab == Tab::Size, "Size of its own", None).on_hover_text("Type a size, or pick one of your standard drops or a common sheet size").clicked() {
                    s.tab = Tab::Size;
                }
            });
            ui.separator();
            // The body keeps one height, so switching halves doesn't make the window jump.
            let body_h = 290.0;
            ui.allocate_ui(vec2(ui.available_width(), body_h), |ui| {
                ui.set_min_height(body_h);
                match s.tab {
                    Tab::Stock => {
                        if let Some(n) = &s.stock_note {
                            ui.label(RichText::new(n).color(th().warn_fg));
                            return;
                        }
                        if s.items.is_empty() {
                            ui.add_space(60.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("Nothing in stock for this material and thickness.").color(th().text_dim));
                                if ui.button("Type a size instead").clicked() {
                                    s.tab = Tab::Size;
                                }
                            });
                            return;
                        }
                        let rem = s.items.iter().filter(|i| i.kind.is_remnant()).count();
                        if rem > 0 && rem < s.items.len() {
                            ui.horizontal(|ui| {
                                for (f, t) in [(Filter::All, format!("All {}", s.items.len())), (Filter::Remnants, format!("Remnants & drops {rem}")), (Filter::Sheets, format!("Sheets {}", s.items.len() - rem))] {
                                    if size_chip(ui, s.filter == f, t).clicked() {
                                        s.filter = f;
                                    }
                                }
                            });
                        }
                        let shown: Vec<&Item> = s
                            .items
                            .iter()
                            .filter(|i| match s.filter {
                                Filter::All => true,
                                Filter::Remnants => i.kind.is_remnant(),
                                Filter::Sheets => !i.kind.is_remnant(),
                            })
                            .collect();
                        let scale = stockpics::common_scale(shown.iter().copied(), vec2(150.0, 54.0));
                        let mut pick = None;
                        let mut quick = None;
                        egui::ScrollArea::vertical().max_height(body_h - 30.0).auto_shrink([false, false]).show(ui, |ui| {
                            egui::Grid::new("sheet_list_cards").spacing([10.0, 10.0]).show(ui, |ui| {
                                for (k, it) in shown.iter().enumerate() {
                                    let on = s.pick_ref.as_deref() == Some(it.reference.as_str());
                                    let r = stock_card(ui, it, scale, on, on_list(&it.reference), u);
                                    if r.clicked() {
                                        pick = Some(it.reference.clone());
                                    }
                                    if r.double_clicked() {
                                        quick = Some((*it).clone());
                                    }
                                    if k % 3 == 2 {
                                        ui.end_row();
                                    }
                                }
                            });
                        });
                        if let Some(p) = pick {
                            s.pick_ref = Some(p);
                        }
                        if let Some(it) = quick {
                            add = Some(ListSheet::stock(&it, (!s.as_needed).then_some(s.qty.max(1))));
                        }
                    }
                    Tab::Size => {
                        // The preview's width on the right; the size fields and
                        // chips take the rest, so the window keeps its width.
                        let pic = vec2(230.0, 190.0);
                        let left_w = ui.available_width() - pic.x - 16.0;
                        ui.horizontal_top(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(left_w);
                                egui::Grid::new("sheet_list_size").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                                    ui.label("Length X");
                                    crate::units::drag_len_in(ui, &mut s.w, u, 1.0, 20000.0);
                                    ui.end_row();
                                    ui.label("Width Y");
                                    ui.horizontal(|ui| {
                                        crate::units::drag_len_in(ui, &mut s.h, u, 1.0, 20000.0);
                                        if ui.small_button("⇄").on_hover_text("Swap length and width").clicked() {
                                            std::mem::swap(&mut s.w, &mut s.h);
                                        }
                                    });
                                    ui.end_row();
                                });
                                ui.add_space(6.0);
                                let mut chips = |ui: &mut egui::Ui, title: &str, sizes: Vec<(f64, f64)>| {
                                    if sizes.is_empty() {
                                        return;
                                    }
                                    ui.label(RichText::new(title).size(11.5).color(th().text_dim));
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                                        for (w, h) in sizes {
                                            let on = (s.w - w).abs() < crate::nest::SIZE_TOL && (s.h - h).abs() < crate::nest::SIZE_TOL;
                                            if size_chip(ui, on, u.dims(w, h, 0)).clicked() {
                                                s.w = w;
                                                s.h = h;
                                            }
                                        }
                                    });
                                    ui.add_space(4.0);
                                };
                                chips(ui, "Your standard drops", drops.iter().map(|d| (d[0].max(d[1]), d[0].min(d[1]))).collect());
                                chips(ui, "Common sheet sizes", u.sheet_presets().to_vec());
                                chips(ui, "This job's sheet", vec![job_size]);
                            });
                            // 16 between the columns, item spacing included.
                            ui.add_space(16.0 - ui.spacing().item_spacing.x);
                            // The size drawn with its dimensions, in the job's material.
                            let it = Item::sheet("size", material, thickness, s.w.max(1.0), s.h.max(1.0), 1);
                            ui.vertical(|ui| {
                                ui.add_space(14.0);
                                stockpics::item_dimensioned(ui, &it, pic, u);
                            });
                        });
                    }
                }
            });
            ui.separator();
            // How many, then Add.
            ui.horizontal(|ui| {
                ui.label(RichText::new("How many").strong().color(th().text_strong));
                ui.add_enabled_ui(!s.as_needed, |ui| {
                    stepper(ui, &mut s.qty);
                });
                ui.add_space(6.0);
                ui.checkbox(&mut s.as_needed, "As many as needed").on_hover_text("One empty sheet now; Nest all adds more of it as long as parts need them");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Done").clicked() {
                        close = true;
                    }
                    let q = (!s.as_needed).then_some(s.qty.max(1));
                    let picked = match s.tab {
                        Tab::Stock => s.pick_ref.as_ref().and_then(|r| s.items.iter().find(|i| &i.reference == r)).map(|it| ListSheet::stock(it, q)),
                        Tab::Size => Some(ListSheet::size(s.w, s.h, q)),
                    };
                    let text = match &picked {
                        Some(l) => format!("Add {} {}", line_texts(l, u).0, qty_pill(q)),
                        None => "Pick a sheet".to_string(),
                    };
                    let b = egui::Button::new(RichText::new(text).strong().color(Color32::WHITE)).fill(th().accent).min_size(vec2(150.0, 30.0)).corner_radius(6);
                    if ui.add_enabled(picked.is_some(), b).clicked() {
                        add = picked;
                    }
                });
            });
            if let Some((m, ok)) = &s.said {
                let (bg, fg, icon) = if *ok { (th().ok_bg, th().ok_fg, "✔") } else { (th().warn_bg, th().warn_fg, "⚠") };
                egui::Frame::new().fill(bg).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(format!("{icon}  {m}")).color(fg));
                });
            }
        });
        if let Some(l) = add {
            let r = self.add_job_sheets(l);
            if let Ok(m) = &r {
                self.status = m.clone();
            }
            self.sheet_list_ui.said = Some(match r {
                Ok(m) => (format!("{m} Add another, or Done."), true),
                Err(e) => (e, false),
            });
        }
        if !open || close {
            self.sheet_list_ui.open = false;
        }
    }
}
