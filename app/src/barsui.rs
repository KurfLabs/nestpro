//! One-dimensional tube nests. Keep the settings being edited separate
//! from the saved layout so a program always describes the bars on screen.

use crate::App;
use crate::engine::{bars::{Bar, Settings}, material, tube::{fmt, TubePart}};
use crate::theme::th;
use crate::ui_parts::{Icon, pane_header, ribbon_button, ribbon_button_ex, ribbon_group};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};

#[derive(Default)]
pub struct BarsUi {
    pub selected: usize,
    piece: usize,
    reveal: bool,
    source: Option<Settings>,
    draft: Settings,
}

impl App {
    /// Loading a job and Undo/Redo can change the saved layout independently
    /// of the controls in this workspace.
    fn sync_bar_settings(&mut self) {
        if self.bars_ui.source.as_ref() != self.bar_settings() {
            let saved = self.bar_settings().cloned();
            self.bars_ui = BarsUi { draft: saved.clone().unwrap_or_default(), source: saved, ..Default::default() };
        }
    }

    pub fn bars_draft_changed(&self) -> bool {
        self.bar_settings().is_some_and(|s| self.bars_ui.source.as_ref() == Some(s) && s != &self.bars_ui.draft)
    }

    pub fn apply_bar_settings(&mut self) {
        self.sync_bar_settings();
        self.nest_bars(self.bars_ui.draft.clone());
        self.sync_bar_settings();
    }

    pub fn ribbon_bars(&mut self, ui: &mut egui::Ui) {
        self.ribbon_job_group(ui, |_| "Save the job with its tube parts and nested bars (Ctrl + S)".into());
        self.sync_bar_settings();
        ribbon_group(ui, "Bar layout", |ui| {
            if ribbon_button(ui, Icon::AddPart, "New tube\npart", false, true).clicked() {
                self.open_tube(None);
            }
            if ribbon_button_ex(ui, Icon::NestAll, "Nest\nbars", false, !self.tube_parts().is_empty() && self.read_only().is_none(), true)
                .on_hover_text("Place the ordered tube pieces on compatible bars (F5)").clicked()
            {
                self.apply_bar_settings();
            }
        });
        let active = !self.bars_draft_changed() && self.bar_layout().is_ok_and(|bars| self.bars_ui.selected < bars.len());
        ribbon_group(ui, "Tube programs", |ui| {
            if ribbon_button(ui, Icon::Program, "Selected\nbar", false, active)
                .on_hover_text("Create an offline program for the selected bar")
                .on_disabled_hover_text("Nest the bars with the current settings first").clicked()
            {
                self.create_tube_program(None, Some(self.bars_ui.selected));
            }
            if ribbon_button(ui, Icon::Export, "All\nbars", false, active)
                .on_hover_text("Create offline programs for every bar")
                .on_disabled_hover_text("Nest the bars with the current settings first").clicked()
            {
                self.create_tube_program(None, None);
            }
        });
    }

    pub fn bars_workspace(&mut self, ui: &mut egui::Ui) {
        self.sync_bar_settings();
        let panel = egui::Frame::new().fill(th().panel);
        if self.tube_parts().is_empty() {
            egui::CentralPanel::default().frame(panel).show(ui, |ui| {
                ui.add_space(46.0);
                ui.vertical_centered(|ui| {
                    ui.heading("Add a tube part to nest on bars");
                    ui.label("Choose the section, material, length and quantity in Part 3D.");
                    ui.add_space(10.0);
                    if ui.button("New tube part").clicked() {
                        self.open_tube(None);
                    }
                });
            });
            return;
        }

        egui::Panel::left("bar_setup").resizable(true).default_size(272.0).min_size(246.0).frame(panel).show(ui, |ui| {
            pane_header(ui, "Bar settings");
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::new().inner_margin(12).show(ui, |ui| {
                    if let Some(reason) = self.read_only() {
                        ui.colored_label(th().warn_fg, reason);
                    }
                    ui.add_enabled_ui(self.read_only().is_none(), |ui| {
                        settings_editor(ui, &mut self.bars_ui.draft);
                        ui.add_space(12.0);
                        ui.vertical_centered_justified(|ui| {
                            let widgets = &mut ui.visuals_mut().widgets;
                            widgets.inactive.weak_bg_fill = th().accent;
                            widgets.hovered.weak_bg_fill = th().accent;
                            widgets.active.weak_bg_fill = th().accent;
                            ui.spacing_mut().interact_size.y = 32.0;
                            if ui.button(RichText::new("Nest bars").strong().color(Color32::WHITE)).on_hover_text("Nest the tube parts in this job (F5)").clicked() {
                                self.apply_bar_settings();
                            }
                        });
                        if self.bars_draft_changed() && ui.button("Use saved settings").clicked() {
                            self.bars_ui.draft = self.bar_settings().cloned().unwrap_or_default();
                        }
                    });
                    ui.add_space(12.0);
                    ui.colored_label(th().text_dim, "Stock lengths apply to each section and material. Check the available stock before cutting.");
                });
            });
        });

        let draft = self.bars_draft_changed();
        let layout = self.bar_layout();
        let Some((bars, settings)) = layout.as_ref().ok().filter(|b| !b.is_empty()).zip(self.bar_settings()) else {
            let why = layout.err();
            let work = self.job_work();
            egui::CentralPanel::default().frame(panel.inner_margin(20)).show(ui, |ui| {
                ui.heading(&self.job_name);
                ui.label(format!("Tube designs  {}    ·    Pieces  {}", work.tube_parts, work.tube_pieces));
                ui.add_space(14.0);
                if let Some(why) = why {
                    ui.colored_label(if self.bar_settings().is_some() { th().warn_fg } else { th().text_strong }, why);
                }
                ui.label("Check the stock lengths and allowances, then choose Nest bars. Each section and material gets its own bars.");
                ui.add_space(12.0);
                let mut open = None;
                egui::ScrollArea::both().show(ui, |ui| {
                    egui::Grid::new("requested_tubes").striped(true).spacing([24.0, 8.0]).show(ui, |ui| {
                        for h in ["Tube part", "Section (mm)", "Material", "Length", "Quantity", ""] {
                            ui.strong(h);
                        }
                        ui.end_row();
                        for (i, p) in self.tube_parts().iter().enumerate() {
                            ui.label(&p.name);
                            ui.label(p.section.label());
                            ui.label(material_name(p));
                            ui.label(format!("{} mm", fmt(p.length)));
                            ui.label(p.qty.to_string());
                            if ui.button("Part 3D").clicked() {
                                open = Some(i);
                            }
                            ui.end_row();
                        }
                    });
                });
                if let Some(i) = open {
                    self.open_tube(Some(i));
                }
            });
            return;
        };

        // Collect actions before changing the model. One frame uses one layout.
        let parts = self.tube_parts();
        let mut selected = self.bars_ui.selected.min(bars.len() - 1);
        let bar = &bars[selected];
        let mut piece = self.bars_ui.piece.min(bar.pieces.len().saturating_sub(1));
        let mut reveal = false;
        let mut open = None;
        let mut program = None;
        egui::Panel::bottom("bar_pieces").resizable(true).default_size(244.0).min_size(136.0)
            .frame(panel.inner_margin(egui::Margin::symmetric(14, 8))).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("Bar {}  ·  {} pcs", selected + 1, bar.pieces.len())).strong().size(15.0));
                    if ui.add_enabled_ui(!draft, |ui| ui.button("Create bar program").on_hover_text("Review the cuts on this bar offline").clicked()).inner {
                        program = Some((None, Some(selected)));
                    }
                    if let Some(p) = bar.pieces.get(piece) {
                        ui.separator();
                        ui.strong(&parts[p.part].name);
                        if ui.button("Part 3D").clicked() {
                            open = Some(p.part);
                        }
                        if ui.add_enabled_ui(!draft, |ui| ui.button("Create part program").on_hover_text("Review one copy of this part offline, in its own coordinates").clicked()).inner {
                            program = Some((Some(p.part), None));
                        }
                    }
                });
                ui.add_space(4.0);
                if let Some((i, edit)) = piece_table(ui, bar, parts, piece, self.bars_ui.reveal) {
                    piece = i;
                    if edit {
                        open = Some(bar.pieces[i].part);
                    }
                }
            });

        egui::CentralPanel::default().frame(panel.inner_margin(egui::Margin::symmetric(16, 12))).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&self.job_name).strong().size(18.0).color(th().text_strong));
                ui.separator();
                ui.label(RichText::new("Bar layouts").size(16.0));
                if draft {
                    ui.colored_label(th().warn_fg, "Showing the saved layout. Nest again to apply changes.");
                }
            });
            let stock = bars.iter().map(|b| b.length).sum::<f64>();
            let used = bars.iter().map(|b| b.used).sum::<f64>();
            let keep = bars.iter().filter(|b| b.keep).map(|b| b.leftover).sum::<f64>();
            let max = bars.iter().map(|b| b.length).fold(0.0, f64::max);
            let count = bars.iter().map(|b| b.pieces.len()).sum::<usize>();
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("{} {}  ·  {} pcs", bars.len(), if bars.len() == 1 { "bar" } else { "bars" }, count));
                ui.separator();
                ui.label(format!("{} mm stock", fmt(stock)));
                ui.separator();
                ui.label(format!("{:.1}% in parts", 100.0 * used / stock)).on_hover_text("Total part length divided by total bar length");
                ui.separator();
                ui.colored_label(th().ok_fg, format!("{} mm reusable", fmt(keep)));
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                swatch(ui, th().control_edge, "Trim / tail");
                swatch(ui, th().ok_fg, "Remnant");
                swatch(ui, th().text_dim, "Scrap");
                ui.separator();
                ui.colored_label(th().text_dim, "Pick a piece for its position. Double-click to open Part 3D.");
            });
            ui.add_space(10.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            egui::ScrollArea::vertical().id_salt("bar_layouts").auto_shrink([false, false]).show_rows(ui, 96.0, bars.len(), |ui, range| {
                for i in range {
                    let picked = (i == selected).then_some(piece);
                    if let Some((j, edit)) = diagram(ui, &bars[i], parts, settings, max, i, picked) {
                        selected = i;
                        piece = j;
                        reveal = true;
                        if edit {
                            open = Some(bars[i].pieces[j].part);
                        }
                    }
                }
            });
        });
        self.bars_ui.selected = selected;
        self.bars_ui.piece = piece;
        self.bars_ui.reveal = reveal;
        if let Some(i) = open {
            self.open_tube(Some(i));
        }
        if let Some((part, bar)) = program {
            self.create_tube_program(part, bar);
        }
    }
}

fn material_name(p: &TubePart) -> String {
    material::name_or(p.material, if p.material_name.is_empty() { "?" } else { &p.material_name })
}

fn settings_editor(ui: &mut egui::Ui, s: &mut Settings) {
    fn mm(ui: &mut egui::Ui, value: &mut f64) {
        ui.add(egui::DragValue::new(value).speed(0.5).range(0.0..=f64::MAX).max_decimals(3).suffix(" mm"));
    }
    ui.strong("Stock lengths");
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Bar length");
        mm(ui, &mut s.length);
    });
    let mut remove = None;
    for (i, v) in s.lengths.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.label(format!("Option {}", i + 2));
            mm(ui, v);
            if ui.small_button("Remove").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        s.lengths.remove(i);
    }
    if ui.button("Add stock length").on_hover_text("Offer another length of stock for every section").clicked() {
        s.lengths.push(s.length);
    }
    ui.add_space(12.0);
    ui.separator();
    ui.add_space(8.0);
    ui.strong("Allowances");
    ui.add_space(4.0);
    egui::Grid::new("bar_limits").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
        for (label, value, help) in [
            ("Front trim", &mut s.trim, "Length reserved at the start of every bar"),
            ("End dead zone", &mut s.tail, "Unusable stock held by the chuck"),
            ("Part gap", &mut s.gap, "Clearance between parts without a shared cut"),
            ("Keep from", &mut s.remnant, "Minimum usable length to count as a remnant"),
        ] {
            ui.label(label).on_hover_text(help);
            mm(ui, value);
            ui.end_row();
        }
    });
    ui.add_space(6.0);
    ui.checkbox(&mut s.common, "Share square ends").on_hover_text("Use one cut where two square ends meet. Other ends keep the set gap.");
}

fn swatch(ui: &mut egui::Ui, color: Color32, name: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    ui.painter().rect_filled(rect, 2, color);
    ui.colored_label(th().text_dim, name);
}

fn part_color(i: usize) -> Color32 {
    let [r, g, b] = [
        [78, 70, 194], [12, 120, 116], [172, 81, 28], [35, 104, 177],
        [164, 54, 108], [100, 102, 41], [104, 67, 155], [16, 111, 133],
    ][i % 8];
    Color32::from_rgb(r, g, b)
}

fn diagram(ui: &mut egui::Ui, bar: &Bar, parts: &[TubePart], s: &Settings, max: f64, index: usize, selected: Option<usize>) -> Option<(usize, bool)> {
    let (r, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 96.0), Sense::click());
    let part = &parts[bar.pieces.first()?.part];
    let t = th();
    let p = ui.painter().with_clip_rect(r);
    let fill = if selected.is_some() { t.accent_soft } else if response.hovered() { t.hover } else { t.pane_header };
    p.rect_filled(r, 6, fill);
    p.rect_stroke(r, 6, Stroke::new(1.0, if selected.is_some() { t.accent_fg } else { t.border }), egui::StrokeKind::Inside);
    let body = r.shrink2(Vec2::new(12.0, 9.0));
    let top = body.top() + 9.0;
    let heading = format!("Bar {}    ·    {} mm    ·    {}    ·    {}", index + 1, fmt(bar.length), part.section.label(), material_name(part));
    let right = format!("{} pcs    ·    {:.1}% in parts", bar.pieces.len(), 100.0 * bar.used / bar.length);
    let label = p.text(Pos2::new(body.right(), top), Align2::RIGHT_CENTER, right, FontId::proportional(13.0), t.text_dim);
    let clip = Rect::from_min_max(body.min, Pos2::new(label.left() - 8.0, body.bottom()));
    p.with_clip_rect(clip).text(Pos2::new(body.left(), top), Align2::LEFT_CENTER, heading, FontId::proportional(14.0), t.text_strong);

    // Draw all bars at the same scale. Even a narrow piece can be selected
    // by its numbered row in the list below.
    let x = |mm: f64| body.left() + body.width() * (mm / max) as f32;
    let segment = |a: f64, b: f64| Rect::from_min_max(Pos2::new(x(a), body.top() + 25.0), Pos2::new(x(b), body.top() + 55.0));
    let stock = segment(0.0, bar.length);
    p.rect_filled(stock, 0, t.border);
    for reserve in [segment(0.0, s.trim), segment(bar.length - s.tail, bar.length)] {
        if reserve.width() <= 0.0 {
            continue;
        }
        let hatch = p.with_clip_rect(reserve);
        hatch.rect_filled(reserve, 0, t.control_edge);
        let mut a = reserve.left() - reserve.height();
        while a < reserve.right() {
            hatch.line_segment([Pos2::new(a, reserve.bottom()), Pos2::new(a + reserve.height(), reserve.top())], Stroke::new(1.0, t.panel));
            a += 7.0;
        }
    }
    let leftover = segment(bar.length - s.tail - bar.leftover, bar.length - s.tail);
    let rest = if bar.keep { "remnant" } else { "scrap" };
    if bar.leftover > 0.0 {
        p.rect_filled(leftover, 0, if bar.keep { t.ok_bg } else { t.hover });
        let color = if bar.keep { t.ok_fg } else { t.text_dim };
        p.rect_stroke(leftover, 0, Stroke::new(1.0, color), egui::StrokeKind::Inside);
        if leftover.width() > 100.0 {
            let text = format!("{} mm {rest}", fmt(bar.leftover));
            p.with_clip_rect(leftover).text(leftover.center(), Align2::CENTER_CENTER, text, FontId::proportional(12.0), color);
        }
    }
    let hover = response.hover_pos();
    let mut hit = None;
    for (i, item) in bar.pieces.iter().enumerate() {
        let rect = segment(item.start, item.end);
        let over = hover.is_some_and(|v| rect.contains(v));
        if over {
            hit = Some(i);
        }
        if rect.width() < 0.5 && i > 0 && x(bar.pieces[i - 1].start).floor() == rect.left().floor() {
            continue;
        }
        p.rect_filled(rect, 0, part_color(item.part));
        if rect.width() >= 3.0 {
            p.vline(rect.left(), rect.y_range(), Stroke::new(1.0, Color32::WHITE));
        }
        if (selected == Some(i) || over) && rect.width() > 6.0 {
            p.rect_stroke(rect.shrink(2.0), 1, Stroke::new(1.5, Color32::WHITE), egui::StrokeKind::Inside);
        }
        if rect.width() > 23.0 {
            let name = &parts[item.part].name;
            let mut tag = p.layout_no_wrap(name.clone(), FontId::proportional(12.0), Color32::WHITE);
            if tag.size().x + 10.0 > rect.width() {
                tag = p.layout_no_wrap(format!("#{}", i + 1), FontId::proportional(12.0), Color32::WHITE);
            }
            let at = rect.center() - tag.size() / 2.0;
            p.with_clip_rect(rect).galley(at, tag, Color32::WHITE);
        }
    }
    let info = format!("{} mm front trim    ·    {} mm in parts    ·    {} mm {rest}    ·    {} mm tail",
        fmt(s.trim), fmt(bar.used), fmt(bar.leftover), fmt(s.tail));
    p.text(body.left_bottom(), Align2::LEFT_BOTTOM, info, FontId::proportional(12.0), t.text_dim);
    if response.clicked() || response.double_clicked() {
        return Some((hit.unwrap_or_else(|| selected.unwrap_or(0)), hit.is_some() && response.double_clicked()));
    }
    if let Some(i) = hit {
        let item = &bar.pieces[i];
        response.on_hover_text(format!("#{}  {}  ·  {} mm\n{} to {} mm{}", i + 1, parts[item.part].name,
            fmt(parts[item.part].length), fmt(item.start), fmt(item.end), if item.shared { "  ·  shared start" } else { "" }));
    }
    None
}

fn piece_table(ui: &mut egui::Ui, bar: &Bar, parts: &[TubePart], selected: usize, reveal: bool) -> Option<(usize, bool)> {
    let mut picked = None;
    let mut scroll = egui::ScrollArea::both().id_salt("bar_positions").auto_shrink([false, false]);
    if reveal {
        scroll = scroll.vertical_scroll_offset((selected as f32 * (26.0 + ui.spacing().item_spacing.y) - 26.0).max(0.0));
    }
    scroll.show_rows(ui, 26.0, bar.pieces.len() + 1, |ui, range| {
        for index in range {
            let (r, row) = ui.allocate_exact_size(Vec2::new(ui.available_width().max(590.0), 26.0), Sense::click());
            let t = th();
            let p = ui.painter();
            if index == 0 {
                let y = r.center().y;
                for (x, align, title) in [(r.left() + 8.0, Align2::LEFT_CENTER, "Piece"), (r.left() + 81.0, Align2::LEFT_CENTER, "Reference"),
                    (r.right() - 302.0, Align2::RIGHT_CENTER, "Length"), (r.right() - 115.0, Align2::RIGHT_CENTER, "Position from front"),
                    (r.right() - 8.0, Align2::RIGHT_CENTER, "Start cut")] {
                    p.text(Pos2::new(x, y), align, title, FontId::proportional(12.0), t.text_dim);
                }
                continue;
            }
            let i = index - 1;
            let item = &bar.pieces[i];
            let part = &parts[item.part];
            if i == selected || row.hovered() || i % 2 == 1 {
                p.rect_filled(r, 3, if i == selected { t.accent_soft } else if row.hovered() { t.hover } else { t.pane_header });
            }
            let right = r.right();
            let at = |x| Pos2::new(x, r.center().y);
            let font = FontId::proportional(13.0);
            p.text(at(r.left() + 8.0), Align2::LEFT_CENTER, format!("#{}", i + 1), font.clone(), t.text_dim);
            p.rect_filled(Rect::from_center_size(at(r.left() + 64.0), Vec2::splat(11.0)), 2, part_color(item.part));
            let clip = Rect::from_min_max(r.min, Pos2::new(right - 392.0, r.bottom()));
            p.with_clip_rect(clip).text(at(r.left() + 81.0), Align2::LEFT_CENTER, &part.name, font.clone(), t.text_strong);
            p.text(at(right - 302.0), Align2::RIGHT_CENTER, format!("{} mm", fmt(part.length)), font.clone(), t.text);
            p.text(at(right - 115.0), Align2::RIGHT_CENTER, format!("{} to {} mm", fmt(item.start), fmt(item.end)), font.clone(), t.text);
            if item.shared {
                p.text(at(right - 8.0), Align2::RIGHT_CENTER, "Shared start", font, t.ok_fg);
            }
            if row.clicked() || row.double_clicked() {
                picked = Some((i, row.double_clicked()));
            }
            if p.layout_no_wrap(part.name.clone(), FontId::proportional(13.0), t.text_strong).size().x > clip.width() - 81.0 {
                row.on_hover_text(&part.name);
            }
        }
    });
    picked
}
