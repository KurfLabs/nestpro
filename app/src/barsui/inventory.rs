//! TU209–213. Deliberate Library changes. No inventory access on a
//! paint pass, only when opening, refreshing, planning or recording.
use crate::{
    App,
    design::{self, Tone, column},
    engine::{
        bars::Lot,
        barstock::{Book, Change},
        material,
        tube::fmt,
    },
    theme::th,
};
use eframe::egui::{self, FontId, Sense};
use std::collections::BTreeMap;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    // ui-check tube-bar-stock
    OnHand,
    Receive,
    // ui-check tube-bar-stock
    Use,
    History,
}

pub(super) struct Dialog {
    book: Result<Book, String>,
    tab: Tab,
    selected: Option<usize>,
    count: u32,
    part: usize,
    size: crate::tubeui::sizes::Picker,
    reference: String,
    qty: u32,
    length: f64,
    remnant: bool,
    measurements: BTreeMap<usize, f64>,
    confirmed: bool,
    notice: Option<(Tone, String)>,
}

impl App {
    pub(crate) fn open_bar_stock(&mut self, usage: bool) {
        self.sync_bar_settings();
        self.bars_ui.stock = Some(Dialog {
            book: Book::load(&self.library_dir()),
            tab: if usage { Tab::Use } else { Tab::OnHand },
            selected: None,
            count: 0,
            part: self.shown_tube().unwrap_or(0),
            size: Default::default(),
            reference: String::new(),
            qty: 1,
            length: self.bars_ui.draft.length,
            remnant: false,
            measurements: BTreeMap::new(),
            confirmed: false,
            notice: None,
        });
    }

    // ui-check tube-bar-stock bar_stock_tabs_and_plan_scope_leave_the_nested_order_alone
    pub(super) fn bar_stock_window(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.bars_ui.stock.take() else {
            return;
        };
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("bar_inventory")).show(ctx, |ui| {
            design::window_body(ui);
            let size = ctx.content_rect().size();
            ui.set_width((size.x - 70.).clamp(260., 820.));
            ui.horizontal_wrapped(|ui| {
                ui.label(design::heading(ui, "Bar stock", 19.));
                if let Ok(book) = &dialog.book {
                    let bars = book.stock.lots.iter().map(|l| l.qty as u64).sum::<u64>();
                    design::badge(ui, Tone::Info, &format!("{bars} on hand"));
                    ui.label(design::secondary(format!("{} lots", book.stock.lots.len())));
                }
                if ui.button("Refresh stock").clicked() {
                    dialog.book = Book::load(&self.library_dir());
                    dialog.selected = None;
                    dialog.confirmed = false;
                    dialog.notice = None;
                }
            });
            if let Err(e) = &dialog.book {
                design::message(ui, Tone::Warning, e);
            } else {
                ui.horizontal_wrapped(|ui| {
                    for (page, button) in [
                        (Tab::OnHand, design::tab(ui, "On hand", dialog.tab == Tab::OnHand)),
                        (Tab::Receive, design::tab(ui, "Receive bars", dialog.tab == Tab::Receive)),
                        (Tab::Use, design::tab(ui, "Record use", dialog.tab == Tab::Use)),
                        (Tab::History, design::tab(ui, "History", dialog.tab == Tab::History)),
                    ] {
                        if button.clicked() {
                            dialog.tab = page;
                            dialog.notice = None;
                            dialog.confirmed = false;
                        }
                    }
                });
                if let Some((tone, note)) = &dialog.notice {
                    design::message(ui, *tone, note);
                }
                let editable = self.read_only().is_none();
                if let Some(reason) = self.read_only() {
                    design::message(ui, Tone::Warning, &reason);
                }
                let height = (size.y - 346.).clamp(92., 346.);
                egui::ScrollArea::vertical().max_height((size.y - 215.).max(120.)).id_salt("stock_content").show(
                    ui,
                    |ui| {
                        ui.set_min_width(ui.available_width());
                        match dialog.tab {
                            Tab::OnHand => dialog.on_hand(ui, self, height, editable),
                            Tab::Receive => dialog.receive(ui, self, editable),
                            Tab::Use => dialog.usage(ui, self, height, editable),
                            Tab::History => dialog.history(ui, self, height),
                        }
                    },
                );
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                close = ui.button("Close").clicked();
                ui.label(design::secondary("Library stock changes independently of saving or undoing a job."));
            });
        });
        if !close && !modal.should_close() {
            self.bars_ui.stock = Some(dialog);
        }
    }
}

impl Dialog {
    fn changed(&mut self, result: Result<Book, String>) {
        self.confirmed = false;
        match result {
            Err(e) => self.notice = Some((Tone::Warning, e)),
            Ok(book) => {
                let record = book.history.last().unwrap();
                self.notice = Some((Tone::Good, record.summary()));
                self.tab = if matches!(record.change, Change::Use { .. }) { Tab::History } else { Tab::OnHand };
                self.selected = None;
                self.book = Ok(book);
                self.measurements.clear();
                self.reference.clear();
            }
        }
    }

    // ui-check tube-bar-stock bar_stock_tabs_and_plan_scope_leave_the_nested_order_alone
    fn on_hand(&mut self, ui: &mut egui::Ui, app: &App, height: f32, editable: bool) {
        let book = self.book.as_ref().unwrap();
        let lots = &book.stock.lots;
        if lots.is_empty() {
            design::message(
                ui,
                Tone::Info,
                "No bars on hand. Receive bars from a saved size or a part in this job.",
            );
            return;
        }
        ui.label(design::secondary("Pick a lot to check its section or correct its count."));
        let cols = vec![
            column("Reference", 112.).grow(1.),
            column("Section (mm)", 176.).grow(2.),
            column("Material", 87.).grow(1.),
            column("Type", 72.),
            column("Length (mm)", 93.).number(),
            column("Qty", 60.).number(),
        ];
        ui.scope(|ui| {
            ui.set_height(height.min(44. + lots.len() as f32 * 39.));
            design::table("bar_stock_lots", cols, 36.).show(ui, lots.len(), self.selected, |ui, i, cells| {
                let l = &lots[i];
                let grade = material::name_or(l.grade(), &l.material_name);
                let section = l.section.label();
                let detail = format!("{}  ·  {section}  ·  {grade}  ·  {} mm  × {}", l.reference, fmt(l.length), l.qty);
                let row = ui.interact(cells.rect, ui.scope_id().with(("lot", &l.reference)), Sense::click());
                row.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::RadioButton, true, self.selected == Some(i), &detail)
                });
                design::table_row(ui, &row, self.selected == Some(i), i % 2 == 0);
                let t = th();
                let font = FontId::proportional(13.);
                cells.text(ui, 0, &l.reference, design::weight(ui, 13.), t.text_strong);
                cells.text(ui, 1, &section, font.clone(), t.text);
                cells.text(ui, 2, &grade, font.clone(), t.text);
                if l.remnant {
                    cells.badge(ui, 3, "Drop", Tone::Good);
                } else {
                    cells.text(ui, 3, "Full", font.clone(), t.text_dim);
                }
                cells.text(ui, 4, &fmt(l.length), font.clone(), t.text);
                cells.text(ui, 5, &l.qty.to_string(), font, t.text_strong);
                if row.clicked() {
                    self.selected = Some(i);
                    self.count = l.qty;
                    self.notice = None;
                }
                row.on_hover_text(detail);
            });
        });
        if let Some(item) = self.selected.and_then(|i| lots.get(i)) {
            ui.label(format!("{}  ·  {}  ·  {} mm", item.reference, item.section.label(), fmt(item.length)));
            let save = ui
                .horizontal_wrapped(|ui| {
                    ui.label("Count on hand");
                    ui.add(egui::DragValue::new(&mut self.count).speed(0.1));
                    let go = design::primary(ui, "Update count", editable && self.count != item.qty).clicked();
                    if self.count == 0 {
                        ui.label(design::secondary("Zero removes this lot."));
                    }
                    go
                })
                .inner;
            if save {
                self.changed(Book::count(&app.library_at(), &book.stock.revision, &item.reference, self.count));
            }
        }
    }

    // ui-check tube-bar-stock bar_stock_tabs_and_plan_scope_leave_the_nested_order_alone
    fn receive(&mut self, ui: &mut egui::Ui, app: &App, editable: bool) {
        let parts = app.tube_parts();
        let dir = app.library_dir();
        ui.horizontal_wrapped(|ui| {
            if self.size.show(ui, &dir) {
                self.length = if self.remnant { 0. } else {
                    self.size.choice().ok().flatten().and_then(|c| c.size.bar_mm).unwrap_or(0.)
                };
            }
            if self.size.active() && ui.button("Use job part").clicked() {
                self.size.clear();
                self.length = 0.;
            }
        });
        self.size.summary(ui);
        if parts.is_empty() && !self.size.active() {
            ui.label("Choose a saved size or add a tube part.");
            return;
        }
        self.part = self.part.min(parts.len().saturating_sub(1));
        let width = (ui.available_width() - 150.).clamp(120., 390.);
        let title = |i: usize| format!("{}   ·   {}", i + 1, parts[i].name);
        ui.label(design::secondary(
            "Check the section and material. Enter the measured length for drops.",
        ));
        egui::Grid::new("stock_receive").num_columns(2).spacing([14., 8.]).show(ui, |ui| {
            if !self.size.active() {
                ui.label("Match part");
                let caption = title(self.part);
                design::filtered_picker(ui, "Find a tube part", "stock_part", width, &caption, &mut self.part, |search| {
                    (0..parts.len())
                        .map(|i| (i, title(i)))
                        .filter(|(_, v)| v.to_lowercase().contains(&search.to_lowercase()))
                        .collect()
                });
                ui.end_row();
                let part = &parts[self.part];
                ui.label("Stock");
                ui.label(format!("{}  ·  {}", part.section.label(), super::material_name(part)));
                ui.end_row();
            }
            ui.label("Lot reference");
            ui.add(
                egui::TextEdit::singleline(&mut self.reference)
                    .desired_width(width)
                    .char_limit(64)
                    .hint_text("Unique reference"),
            );
            ui.end_row();
            ui.label("Raw length");
            ui.add(egui::DragValue::new(&mut self.length).range(0.0..=f64::MAX).max_decimals(4).suffix(" mm"));
            ui.end_row();
            ui.label("Quantity");
            ui.add(egui::DragValue::new(&mut self.qty).speed(0.1).range(1..=u32::MAX));
            ui.end_row();
            ui.label("Type");
            if ui.checkbox(&mut self.remnant, "Measured drops").changed() && self.size.active() {
                self.length = if self.remnant { 0. } else {
                    self.size.choice().ok().flatten().and_then(|c| c.size.bar_mm).unwrap_or(0.)
                };
            }
            ui.end_row();
        });
        ui.add_space(8.);
        if design::primary(ui, "Add to stock", editable && self.length > 0. && !self.reference.trim().is_empty())
            .clicked()
        {
            let result = self.size.verified(&dir).and_then(|choice| match choice {
                Some(c) => c.receipt(&self.reference, Some(self.length), self.qty, self.remnant),
                None => Lot::receive(&parts[self.part], &self.reference, self.length, self.qty, self.remnant),
            }).and_then(|lot| Book::receive(&app.library_at(), lot));
            self.changed(result);
        }
    }

    // ui-check tube-bar-stock bar_stock_tabs_and_plan_scope_leave_the_nested_order_alone
    fn usage(&mut self, ui: &mut egui::Ui, app: &App, height: f32, editable: bool) {
        let book = self.book.as_ref().unwrap();
        let Some(plan) =
            app.jobs.get(app.cur_job).and_then(|j| j.bar_plan.as_deref()).filter(|p| p.settings.inventory.is_some())
        else {
            design::message(
                ui,
                Tone::Info,
                "Select Use Library stock, then nest the order to see which bars it needs.",
            );
            return;
        };
        if app.bars_draft_changed() || app.bar_layout().is_err() {
            design::message(ui, Tone::Warning, "Check the order and nest the bars again before recording use.");
            return;
        }
        let saved = plan.settings.inventory.as_ref().unwrap();
        if book.stock.revision != saved.revision {
            let used = book.history.iter().rev().find_map(|entry| match &entry.change {
                Change::Use { job, from_revision, .. } if saved.revision == *from_revision => Some(job),
                _ => None,
            });
            let note=used.map_or_else(||"Stock has changed. Nest again to check the quantities on hand.".into(),|name|format!("Stock from this count has already been used on {name}. Check History before nesting another order."));
            design::message(ui, Tone::Warning, &note);
            return;
        }
        ui.label(design::heading(ui, format!("{}  ·  {}", app.job_name, design::count(plan.bars.len(), "bar")), 15.));
        ui.label(design::secondary(
            "The plan excludes the tail. Only check Return for a drop measured after cutting. Enter its full length.",
        ));
        let mut changed = false;
        let cols = vec![
            column("Bar", 53.),
            column("Reference", 90.).grow(1.),
            column("Raw (mm)", 87.).number(),
            column("Left (mm)", 97.).number().hint("Expected free length before the tail reserve."),
            column("Limit (mm)", 98.)
                .number()
                .hint("Maximum raw length after the last part, including the tail reserve."),
            column("Return drop", 94.),
            column("Measured (mm)", 125.).grow(0.3),
        ];
        ui.scope(|ui| {
            ui.set_height(height.min(44. + plan.bars.len() as f32 * 39.));
            design::table("used_bars", cols, 36.).show(ui, plan.bars.len(), None, |ui, i, cells| {
                let b = &plan.bars[i];
                let n = i + 1;
                let name = b.stock_ref.as_deref().unwrap_or("?");
                let limit = b.return_limit(&plan.settings);
                let row = ui.interact(cells.rect, ui.scope_id().with(("used", n)), Sense::hover());
                design::table_row(ui, &row, false, i % 2 == 0);
                let t = th();
                let label = design::weight(ui, 13.);
                let number = FontId::proportional(13.);
                cells.text(ui, 0, &n.to_string(), label.clone(), t.text_strong);
                cells.text(ui, 1, name, label, t.text_strong);
                cells.text(ui, 2, &fmt(b.length), number.clone(), t.text);
                cells.text(ui, 3, &fmt(b.leftover), number.clone(), t.text);
                cells.text(ui, 4, &fmt(limit), number, t.text_dim);
                row.on_hover_text(format!(
                    "Bar {n}   ·   {name}   ·   {} mm raw   ·   {} mm left   ·   {} mm maximum return",
                    fmt(b.length),
                    fmt(b.leftover),
                    fmt(limit)
                ));
                let mut back = self.measurements.contains_key(&n);
                // Keep field identities tied to the physical bar when scrolling.
                let ui = &mut ui.new_child(egui::UiBuilder::new().id_salt(n).max_rect(cells.rect));
                if ui
                    .new_child(
                        egui::UiBuilder::new()
                            .max_rect(cells.cell(5))
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    )
                    .checkbox(&mut back, "Return")
                    .accessible_name(format!("Return a drop from bar {n}"))
                    .changed()
                {
                    changed = true;
                    if back {
                        self.measurements.insert(n, 0.);
                    } else {
                        self.measurements.remove(&n);
                    }
                }
                if let Some(v) = self.measurements.get_mut(&n) {
                    changed |= ui
                        .place(
                            cells.cell(6).shrink2(egui::vec2(0., 4.)),
                            egui::DragValue::new(v).range(0.0..=f64::MAX).max_decimals(4),
                        )
                        .accessible_name(format!("Measured return from bar {n} in mm"))
                        .changed();
                }
            });
        });
        if changed {
            self.confirmed = false;
        }
        let valid = self.measurements.iter().all(|(&n, &len)| {
            n > 0 && plan.bars.get(n - 1).is_some_and(|b| len > 0. && len <= b.return_limit(&plan.settings) + 1e-8)
        });
        if !valid {
            design::message(
                ui,
                Tone::Warning,
                "Check the measured lengths. Include only the remaining raw length of each bar.",
            );
        }
        ui.checkbox(&mut self.confirmed, "All listed bars have been used");
        ui.horizontal_wrapped(|ui| {
            if design::primary(ui, "Record bars used", editable && valid && self.confirmed).clicked() {
                let measured: Vec<_> = self.measurements.iter().map(|(&n, &mm)| (n, mm)).collect();
                self.changed(Book::issue(&app.library_at(), &app.job_name, app.tube_parts(), plan, &measured));
            }
            ui.label(format!(
                "Deduct {}   ·   Return {}",
                design::count(plan.bars.len(), "bar"),
                design::count(self.measurements.len(), "drop")
            ));
        });
    }

    fn history(&self, ui: &mut egui::Ui, app: &App, height: f32) {
        let history = &self.book.as_ref().unwrap().history;
        if history.is_empty() {
            ui.label("No stock changes recorded.");
            return;
        }
        egui::ScrollArea::vertical().id_salt("bar_stock_history").auto_shrink([false, true]).max_height(height).show(
            ui,
            |ui| {
                for (i, record) in history.iter().enumerate().rev() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(design::secondary(format!("#{}   ·   {}", i + 1, app.clock.shown(record.saved.at))))
                            .on_hover_text(record.saved.by.label());
                        ui.label(record.summary());
                    });
                    if let Change::Use { usage, .. } = &record.change {
                        ui.label(design::secondary(
                            usage.taken.iter().map(|(r, n)| format!("{n} × {r}")).collect::<Vec<_>>().join("   ·   "),
                        ));
                        for back in &usage.returned {
                            ui.label(format!(
                                "Bar {}   ·   {}  →  {}   ·   {} mm",
                                back.bar,
                                back.source,
                                back.stock_ref,
                                fmt(back.length)
                            ));
                        }
                    }
                    ui.separator();
                }
            },
        );
    }
}
