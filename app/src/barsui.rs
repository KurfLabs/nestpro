//! One-dimensional tube nests. Keep the settings being edited separate
//! from the saved layout so a program always describes the bars on screen.

mod inventory;
pub(crate) mod band;
mod print;

use crate::App;
use crate::engine::{bars::{Bar, Mitres, Settings}, material, tube::{fmt, TubePart}};
use crate::theme::th;
use crate::design::{self, Tone};
use crate::ui_parts::{Icon, ribbon_button, ribbon_button_ex, ribbon_group};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};

#[derive(Default)]
pub struct BarsUi {
    pub selected: usize,
    piece: usize,
    reveal: bool,
    show_positions: bool,
    source: Option<Settings>,
    draft: Settings,
    finite: bool,
    stock: Option<inventory::Dialog>,
    print: Option<print::Dialog>,
}

#[cfg(feature = "ui-checks")]
impl BarsUi {
    pub(crate) fn selected_piece(&self) -> usize { self.piece }
}

impl App {
    /// Loading a job and Undo/Redo can change the saved layout independently
    /// of the controls in this workspace.
    fn sync_bar_settings(&mut self) {
        if self.bars_ui.source.as_ref() != self.bar_settings() {
            let saved = self.bar_settings().cloned();
            let finite = saved.as_ref().is_some_and(|s| s.inventory.is_some());
            self.bars_ui = BarsUi { draft: saved.clone().unwrap_or_default(), finite, source: saved, ..Default::default() };
        }
    }

    /// Open the positions tab of the sample bar in a short window.
    pub(crate) fn preview_bar_positions(&mut self) {
        self.sync_bar_settings();
        self.bars_ui.show_positions = true;
    }

    pub fn bars_draft_changed(&self) -> bool {
        self.bar_settings().is_some_and(|s| self.bars_ui.source.as_ref() == Some(s) && (s != &self.bars_ui.draft || self.bars_ui.finite != s.inventory.is_some()))
    }

    pub fn apply_bar_settings(&mut self) {
        self.sync_bar_settings();
        if self.bars_ui.stock.is_some() { return; }
        let mut draft = self.bars_ui.draft.clone();
        draft.inventory = if self.bars_ui.finite {
            match crate::engine::barstock::Book::load(&self.library_dir()) {
                Ok(book) => Some(book.stock.for_order(self.tube_parts())),
                Err(e) => { self.status = e; return; }
            }
        } else { None };
        self.nest_bars(draft);
        self.sync_bar_settings();
    }

    // ui-check tube-bars bar_stock_tabs_and_plan_scope_leave_the_nested_order_alone
    pub fn ribbon_bars(&mut self, ui: &mut egui::Ui) {
        self.ribbon_job_group(ui, |_| "Save the job with its tube parts and nested bars (Ctrl + S)".into());
        self.sync_bar_settings();
        ribbon_group(ui, "Bar layout", |ui| {
            if ribbon_button(ui, Icon::Import, "Import\nSTEP", false, true, "Review a solid as an editable tube, angle or channel").clicked() {
                self.choose_step_part(ui.ctx());
            }
            if ribbon_button(ui, Icon::AddTube, "New tube\npart", false, true, "Choose a section, material, length and quantity in Part 3D.").clicked() {
                self.open_tube(None);
            }
            if ribbon_button_ex(ui, Icon::Bars, "Nest\nbars", false, !self.tube_parts().is_empty() && self.read_only().is_none(), true,
                "Place the ordered tube pieces on compatible bars (F5)").clicked()
            {
                self.apply_bar_settings();
            }
        });
        let active = !self.bars_draft_changed() && self.bar_layout().is_ok_and(|bars| self.bars_ui.selected < bars.len());
        ribbon_group(ui, "Tube programs", |ui| {
            if ribbon_button(ui, Icon::Program, "Selected\nbar", false, active,
                if active { "Create an offline program for the selected bar" } else { "Nest the bars with the current settings first" }).clicked()
            {
                self.create_tube_program(None, Some(self.bars_ui.selected));
            }
            if ribbon_button(ui, Icon::Export, "All\nbars", false, active,
                if active { "Create offline programs for every bar" } else { "Nest the bars with the current settings first" }).clicked()
            {
                self.create_tube_program(None, None);
            }
            if ribbon_button(ui, Icon::BarPrint, "Bar plan\nPDF", false, active,
                if active { "Save an operator plan for one bar or the whole order" } else { "Nest the bars with the current settings first" }).clicked()
            {
                self.open_bar_print();
            }
        });
    }

    // ui-check tube-bars bar_stock_tabs_and_plan_scope_leave_the_nested_order_alone
    pub fn bars_workspace(&mut self, ui: &mut egui::Ui) {
        self.sync_bar_settings();
        self.bar_stock_window(ui.ctx());
        self.bar_print_window(ui.ctx());
        let panel = egui::Frame::new().fill(th().panel);
        if self.tube_parts().is_empty() {
            egui::CentralPanel::default().frame(panel).show(ui, |ui| {
                ui.add_space(46.0);
                ui.vertical_centered(|ui| {
                    ui.heading("Add a tube part to nest on bars");
                    ui.label("Choose the section, material, length and quantity in Part 3D.");
                    ui.add_space(10.0);
                    if design::primary(ui, "New tube part", true).clicked() {
                        self.open_tube(None);
                    }
                });
            });
            return;
        }

        let max_setup = (ui.available_width() - 470.0).max(255.0);
        egui::Panel::left("bar_setup").resizable(true).default_size(290.0).size_range(255.0..=max_setup)
            .frame(egui::Frame::new().fill(th().pane_header).inner_margin(8))
            .show(ui, |ui| {
                let editable = self.read_only().is_none();
                ui.horizontal_wrapped(|ui| {
                    ui.label(design::heading(ui, "Bar settings", 15.0));
                    if design::primary(ui, "Nest bars", editable).on_hover_text("Nest the tube parts in this job (F5)")
                        .on_disabled_hover_text("Open an editable job to nest bars.").clicked()
                    {
                        self.apply_bar_settings();
                    }
                });
                if let Some(reason) = self.read_only() { design::message(ui, Tone::Warning, &reason); }
                if self.bars_draft_changed() {
                    ui.horizontal_wrapped(|ui| {
                        design::badge(ui, Tone::Warning, "Edited");
                        if ui.add_enabled_ui(editable, |ui| ui.button("Use saved settings").clicked()).inner {
                            self.bars_ui.draft = self.bar_settings().cloned().unwrap_or_default();
                            self.bars_ui.finite = self.bars_ui.draft.inventory.is_some();
                        }
                    });
                }
                let out = egui::ScrollArea::vertical().id_salt("bar_setup_fields").auto_shrink([false, false]).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled_ui(editable, |ui| ui.checkbox(&mut self.bars_ui.finite, "Use Library stock"))
                            .inner.on_hover_text("Nest from counted bars and measured drops of each matching section and material.");
                        if ui.button("Bar stock").clicked() { self.open_bar_stock(false); }
                    });
                    if self.bars_ui.finite {
                        ui.label(design::secondary("Nesting checks current counts without deducting stock."));
                        if let Some(stock) = self.bar_settings().and_then(|s| s.inventory.as_ref()) {
                            ui.label(format!("Planned from {}", design::count(stock.lots.len(), "lot")));
                            if ui.button("Review bars used").clicked() { self.open_bar_stock(true); }
                        }
                        ui.add_space(6.);
                    }
                    let unlimited = !self.bars_ui.finite;
                    ui.add_enabled_ui(editable, |ui| settings_editor(ui, &mut self.bars_ui.draft, unlimited));
                    if unlimited {
                        ui.add_space(5.0);
                        ui.label(design::secondary("Unlimited lengths apply to each section and material. Check the available stock before cutting."));
                    }
                });
                crate::ui_parts::fade_if_more(ui, &out);
            });

        let draft = self.bars_draft_changed();
        let layout = self.bar_layout();
        let Some((bars, settings)) = layout.as_ref().ok().filter(|b| !b.is_empty()).zip(self.bar_settings()) else {
            let why = layout.err().filter(|e| e != crate::engine::tubeplan::NO_PLAN);
            self.refresh_tube_checks();
            let work = self.job_work();
            egui::CentralPanel::default().frame(panel.inner_margin(egui::Margin::symmetric(10, 8))).show(ui, |ui| {
                let mut find = None;
                ui.horizontal_wrapped(|ui| {
                    ui.label(design::heading(ui, "Tube order", 16.0));
                    design::parts_badge(ui, work.tube_parts, work.tube_pieces, "design");
                    find = self.tube_finder(ui);
                    if ui.available_rect_before_wrap().width() >= 155.0 {
                        ui.add(egui::Label::new(design::secondary(&self.job_name)).truncate());
                    }
                });
                if let Some(why) = why.as_deref() {
                    design::message(ui, Tone::Warning, why);
                } else {
                    design::message(ui, Tone::Info, "Check the stock lengths and allowances, then choose Nest bars.");
                }
                if let Some(i) = find { self.pick_tube(i); }
                self.tube_order_table(ui);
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
        // UX10: a fixed header, layout, and table each need room for at
        // least one whole row. Share the center in a short or narrow window.
        let compact = ui.available_height() < 412.0 || ui.available_width() < 510.0;
        let mut show_positions = self.bars_ui.show_positions;
        let mut find = None;
        let bar_index = selected;
        let positions = |ui: &mut egui::Ui, piece: &mut usize, program: &mut Option<_>, open: &mut Option<_>| {
            ui.horizontal_wrapped(|ui| {
                ui.label(design::heading(ui, format!("Bar {}  ·  {}", bar_index + 1, design::count(bar.pieces.len(), "piece")), 15.0));
                if ui.add_enabled_ui(!draft, |ui| ui.button("Create bar program").on_hover_text("Review the cuts on this bar offline").on_disabled_hover_text("Nest bars or use the saved settings first.").clicked()).inner {
                    *program = Some((None, Some(bar_index)));
                }
                match bar.weld_position(parts) {
                    Ok(Some(position)) => {
                        ui.label(format!("Weld {position}")).on_hover_text("Check this position on the stock before setup.");
                    }
                    Err(reason) => { ui.colored_label(th().accent_fg, reason); }
                    _ => {}
                }
                if let Some(p) = bar.pieces.get(*piece) {
                    ui.separator();
                    let name = &parts[p.part].name;
                    let (title, _) = design::elide(ui, name, design::weight(ui, 13.5), (ui.available_width() - 244.0).clamp(82.0, 264.0));
                    ui.label(design::heading(ui, title, 13.5)).on_hover_text(name);
                    if ui.button("Part 3D").clicked() {
                        *open = Some(p.part);
                    }
                    if ui.button("Create part program").on_hover_text("Review one copy of this part offline, in its own coordinates").clicked() {
                        *program = Some((Some(p.part), None));
                    }
                }
            });
            ui.add_space(4.0);
            if let Some((i, edit)) = piece_table(ui, bar, parts, *piece, self.bars_ui.reveal || (compact && !self.bars_ui.show_positions)) {
                *piece = i;
                if edit {
                    *open = Some(bar.pieces[i].part);
                }
            }
        };
        if !compact {
            let h = (ui.available_height() * 0.33).clamp(142.0, 222.0);
            egui::Panel::bottom("bar_pieces").resizable(true).default_size(h).min_size(116.0)
                .max_size((ui.available_height() - 210.0).max(116.0))
                .frame(panel.inner_margin(egui::Margin::symmetric(14, 8))).show(ui, |ui| positions(ui, &mut piece, &mut program, &mut open));
        }

        egui::CentralPanel::default().frame(panel.inner_margin(egui::Margin::symmetric(16, 12))).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if compact {
                    if design::tab(ui, "Layouts", !show_positions).clicked() { show_positions = false; }
                    if design::tab(ui, "Pieces", show_positions).on_hover_text("View positions on the selected bar").clicked() {
                        show_positions = true;
                    }
                    ui.label(design::secondary(format!("Bar {} of {}", selected + 1, bars.len())));
                } else {
                    ui.label(design::heading(ui, "Bar layouts", 18.0));
                    ui.label(design::secondary(&self.job_name));
                }
                let rows = bars.iter().enumerate().flat_map(|(i, b)| {
                    b.pieces.iter().enumerate().map(move |(j, piece)| ((i, j), parts[piece.part].name.as_str()))
                });
                find = design::reference_menu(ui, "Find piece by reference", Some((selected, piece)), rows, |(i, j)| {
                    let item = &bars[i].pieces[j];
                    (format!("Piece {}  ·  {} to {} mm from front", j + 1, fmt(item.start), fmt(item.end)), format!("Bar {}", i + 1))
                });
                if draft {
                    design::badge(ui, Tone::Warning, if compact { "Saved layout" } else { "Saved layout · Nest again to apply edits" })
                        .on_hover_text("Nest again to use your edited bar settings.");
                }
            });
            if compact && show_positions {
                ui.separator();
                positions(ui, &mut piece, &mut program, &mut open);
                return;
            }
            let stock = bars.iter().map(|b| b.length).sum::<f64>();
            let used = bars.iter().map(Bar::occupied).sum::<f64>();
            let gain = bars.iter().map(Bar::gain).sum::<f64>();
            let keep = bars.iter().filter(|b| b.keep).map(|b| b.leftover).sum::<f64>();
            let max = bars.iter().map(|b| b.length).fold(0.0, f64::max);
            let count = bars.iter().map(|b| b.pieces.len()).sum::<usize>();
            design::toolbar().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(design::heading(ui, format!("{}  ·  {}", design::count(bars.len(), "bar"), design::count(count, "piece")), 13.5));
                    ui.separator();
                    if !compact || ui.available_rect_before_wrap().width() > 360.0 {
                        ui.label(format!("{} mm stock", fmt(stock)));
                    }
                    design::badge(ui, Tone::Info, &format!("{:.1}% in parts", 100.0 * used / stock))
                        .on_hover_text("Part length after mitre savings divided by total bar length");
                    if gain > 0. {
                        design::badge(ui,Tone::Info,&format!("{} mm saved",fmt(gain)))
                            .on_hover_text("Axial savings from nested mitres. Sharing a cut can also remove a gap.");
                    }
                    design::badge(ui, Tone::Good, &format!("{} mm reusable", fmt(keep)))
                        .on_hover_text(format!("{} mm stock  ·  {} mm in parts", fmt(stock), fmt(used)));
                });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                swatch(ui, th().control_edge, "Trim / tail");
                swatch(ui, th().ok_fg, "Remnant");
                swatch(ui, th().text_dim, "Scrap");
                if ui.available_rect_before_wrap().width() > 330.0 {
                    ui.separator();
                    ui.label(design::secondary("Pick a piece for its position. Double-click to open Part 3D."));
                }
            });
            ui.add_space(if compact { 5.0 } else { 10.0 });
            ui.spacing_mut().item_spacing.y = 8.0;
            let height = if ui.available_width() < 650.0 { 116.0_f32 } else { 96.0 };
            let changed = design::reveal_selection(ui, (selected, bars.len(), height.to_bits()));
            let show = changed || self.bars_ui.reveal || (compact && self.bars_ui.show_positions);
            design::visible_rows(ui, egui::ScrollArea::vertical(), "bar_layouts", height, bars.len(), show.then_some(selected), |ui, range| {
                for i in range {
                    let picked = (i == selected).then_some(piece);
                    if let Some((j, edit)) = diagram(ui, &bars[i], parts, settings, max, i, picked, height) {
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
        if let Some((i, j)) = find {
            selected = i;
            piece = j;
            reveal = true;
        }
        self.bars_ui.show_positions = show_positions;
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

fn settings_editor(ui: &mut egui::Ui, s: &mut Settings, unlimited: bool) {
    // ui-check tube-bars bar_stock_tabs_and_plan_scope_leave_the_nested_order_alone
    fn mm(ui: &mut egui::Ui, label: egui::Response, value: &mut f64) {
        ui.add(egui::DragValue::new(value).speed(0.5).range(0.0..=f64::MAX).max_decimals(3).suffix(" mm"))
            .labelled_by(label.id);
    }
    if unlimited {
        design::inset(ui, "Stock lengths", |ui| {
            ui.horizontal_wrapped(|ui| {
                let label = ui.label("Bar length");
                mm(ui, label, &mut s.length);
            });
            let mut remove = None;
            for (i, v) in s.lengths.iter_mut().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    let label = ui.label(format!("Option {}", i + 2));
                    mm(ui, label, v);
                    if ui
                        .small_button("Remove")
                        .accessible_name(format!("Remove length option {}", i + 2))
                        .on_hover_text("Remove this stock length option")
                        .clicked()
                    {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                s.lengths.remove(i);
            }
            if ui.button("Add stock length").on_hover_text("Offer another length of stock for every section").clicked()
            {
                s.lengths.push(s.length);
            }
        });
        ui.add_space(4.0);
    }
    design::inset(ui, "Allowances", |ui| {
        egui::Grid::new("bar_limits").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
            for (label, value, help) in [
                ("Front trim", &mut s.trim, "Length reserved at the start of every bar"),
                ("End dead zone", &mut s.tail, "Unusable stock held by the chuck"),
                ("Part gap", &mut s.gap, "Clearance between parts without a shared cut"),
                ("Keep from", &mut s.remnant, "Minimum usable length to count as a remnant"),
            ] {
                let label = ui.label(label).on_hover_text(help);
                mm(ui, label, value);
                ui.end_row();
            }
        });
        ui.add_space(6.0);
        ui.checkbox(&mut s.common, "Share square ends").on_hover_text("Use one cut where two square ends meet.");
        ui.checkbox(&mut s.reverse,"Allow end-for-end reversal")
            .on_hover_text("Try turning complete parts with their cuts and weld. Keep the original layout on a tie. Unequal angles and parts with measurements tied to one orientation stay as drawn.");
        ui.add_space(3.);
        ui.label(design::caption(ui, "Mitres"));
        ui.radio_value(&mut s.mitres, Mitres::Off, "Keep full lengths")
            .on_hover_text("Reserve the entire drawing length between the long points.");
        ui.radio_value(&mut s.mitres, Mitres::Gap, "Nest matching mitres")
            .on_hover_text("Place matching slopes closer along the bar. Keep the part gap between the cuts.");
        ui.radio_value(&mut s.mitres, Mitres::Fit, "Fit unequal mitres")
            .on_hover_text("Try matching and unequal planar slopes. Keep both cuts and a positive axial gap at the closest point. Check head clearance separately.");
        ui.radio_value(&mut s.mitres, Mitres::Share, "Share planar mitres")
            .on_hover_text("Use one pass for coincident planes. A radial cut or chosen start stays separate. Check kerf, access and the LT8 layout separately.");
        if s.mitres == Mitres::Share {
            ui.label(design::secondary("Shared mitres need LT8 review."));
        }
    });
}

fn swatch(ui: &mut egui::Ui, color: Color32, name: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    ui.painter().rect_filled(rect, 2, color);
    ui.label(design::secondary(name));
}

pub(crate) fn part_color(i: usize) -> Color32 {
    let [r, g, b] = [
        [78, 70, 194], [12, 120, 116], [172, 81, 28], [35, 104, 177],
        [164, 54, 108], [100, 102, 41], [104, 67, 155], [16, 111, 133],
    ][i % 8];
    Color32::from_rgb(r, g, b)
}

fn diagram(
    ui: &mut egui::Ui,
    bar: &Bar,
    parts: &[TubePart],
    s: &Settings,
    max: f64,
    index: usize,
    selected: Option<usize>,
    height: f32,
) -> Option<(usize, bool)> {
    let (r, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let part = &parts[bar.pieces.first()?.part];
    let t = th();
    let p = ui.painter().with_clip_rect(r);
    let fill = if selected.is_some() {
        t.accent_soft
    } else if response.hovered() || response.has_focus() {
        t.hover
    } else {
        t.pane_header
    };
    p.rect_filled(r, 6, fill);
    p.rect_stroke(
        r,
        6,
        Stroke::new(1.0, if selected.is_some() { t.accent_fg } else { t.border }),
        egui::StrokeKind::Inside,
    );
    let body = r.shrink2(Vec2::new(12.0, 9.0));
    let top = body.top() + 9.0;
    let source = bar.stock_ref.as_ref().map_or_else(String::new, |r| format!("    ·    {r}"));
    let weld = match bar.weld_position(parts) {
        Ok(Some(position)) => format!("    ·    Weld {position}"),
        Ok(None) => String::new(),
        Err(_) => "    ·    Check weld positions".into(),
    };
    let number = format!("Bar {}    ·    {} mm{weld}{source}", index + 1, fmt(bar.length));
    let section =
        format!("{}  {} mm    ·    {}", part.section.shape.name(), part.section.dimensions(), material_name(part));
    let heading = format!("{number}    ·    {section}");
    let right = format!(
        "{}    ·    {:.1}% in parts",
        design::count(bar.pieces.len(), "piece"),
        100.0 * bar.occupied() / bar.length
    );
    let label =
        p.text(Pos2::new(body.right(), top), Align2::RIGHT_CENTER, &right, FontId::proportional(13.0), t.text_dim);
    let clip = Rect::from_min_max(body.min, Pos2::new(label.left() - 8.0, body.bottom()));
    let stacked = height > 96.0;
    let font = design::weight(ui, 14.0);
    let (short, _) = design::elide(ui, if stacked { &number } else { &heading }, font.clone(), clip.width());
    p.with_clip_rect(clip).text(Pos2::new(body.left(), top), Align2::LEFT_CENTER, short, font, t.text_strong);
    if stacked {
        design::row_label(
            ui,
            Pos2::new(body.left(), top + 20.0),
            body.right(),
            &section,
            FontId::proportional(13.0),
            t.text,
        );
    }

    // Draw all bars at the same scale. Even a narrow piece can be selected
    // by its numbered row in the list below.
    let x = |mm: f64| body.left() + body.width() * (mm / max) as f32;
    let segment = |a: f64, b: f64| {
        Rect::from_min_max(Pos2::new(x(a), body.bottom() - 53.0), Pos2::new(x(b), body.bottom() - 23.0))
    };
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
            hatch.line_segment(
                [Pos2::new(a, reserve.bottom()), Pos2::new(a + reserve.height(), reserve.top())],
                Stroke::new(1.0, t.panel),
            );
            a += 7.0;
        }
    }
    let leftover = segment(bar.length - s.tail - bar.leftover, bar.length - s.tail);
    let rest = if bar.keep { "remnant" } else { "scrap" };
    if bar.leftover > 0.0 {
        p.rect_filled(leftover, 0, if bar.keep { t.ok_bg } else { t.hover });
        let color = if bar.keep { t.ok_fg } else { t.text_dim };
        p.rect_stroke(leftover, 0, Stroke::new(1.0, color), egui::StrokeKind::Inside);
        if leftover.width() > 54.0 {
            let font = FontId::proportional(12.0);
            let label = format!("{} mm", fmt(bar.leftover));
            let (full, cut) = design::elide(ui, &format!("{label} {rest}"), font.clone(), leftover.width() - 6.0);
            let text = if cut { label } else { full };
            let galley = p.layout_no_wrap(text, font, color);
            if galley.size().x + 6.0 <= leftover.width() {
                p.galley(leftover.center() - galley.size() * 0.5, galley, color);
            }
        }
    }
    let hover = response.hover_pos();
    let mut hit = None;
    for (i, item) in bar.pieces.iter().enumerate() {
        let rect = segment(item.start, item.end);
        let next = bar.pieces.get(i + 1).map_or(0., |p| p.gain);
        let band = band::Band::new(rect, x(item.start + item.gain), x(item.end - next));
        let over = hover.is_some_and(|v| band.contains(v));
        if over {
            hit = Some(i);
        }
        if rect.width() < 0.5 && i > 0 && x(bar.pieces[i - 1].start).floor() == rect.left().floor() {
            continue;
        }
        let rect = if item.gain > 0. || next > 0. {
            band.paint(&p, part_color(item.part), Color32::WHITE, selected == Some(i) || over);
            band.label
        } else {
            p.rect_filled(rect, 0, part_color(item.part));
            if rect.width() >= 3.0 {
                p.vline(rect.left(), rect.y_range(), Stroke::new(1.0, Color32::WHITE));
            }
            if (selected == Some(i) || over) && rect.width() > 6.0 {
                p.rect_stroke(rect.shrink(2.0), 1, Stroke::new(1.5, Color32::WHITE), egui::StrokeKind::Inside);
            }
            rect
        };
        if rect.width() > 23.0 {
            let name = &parts[item.part].name;
            let label = if item.reversed { format!("REV · {name}") } else { name.clone() };
            let mut tag = p.layout_no_wrap(label, FontId::proportional(12.0), Color32::WHITE);
            if tag.size().x + 10.0 > rect.width() {
                tag = p.layout_no_wrap(
                    format!("{}#{}", if item.reversed { "R" } else { "" }, i + 1),
                    FontId::proportional(12.0),
                    Color32::WHITE,
                );
            }
            if tag.size().x + 4.0 > rect.width() {
                continue;
            }
            let at = rect.center() - tag.size() / 2.0;
            p.with_clip_rect(rect).galley(at, tag, Color32::WHITE);
        }
    }
    let gain = bar.gain();
    let savings = if gain > 0. { format!("    ·    {} mm saved", fmt(gain)) } else { String::new() };
    let info = format!(
        "{} mm front trim    ·    {} mm in parts{savings}    ·    {} mm {rest}    ·    {} mm tail",
        fmt(s.trim),
        fmt(bar.used - gain),
        fmt(bar.leftover),
        fmt(s.tail)
    );
    let font = FontId::proportional(12.0);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::RadioButton,
            true,
            selected.is_some(),
            format!("{heading} · {right} · {info}"),
        )
    });
    let (mut short, cut) = design::elide(ui, &info, font.clone(), body.width());
    if cut {
        let compact = format!(
            "Trim {} mm · Parts {} mm · {} mm {rest} · Tail {} mm",
            fmt(s.trim),
            fmt(bar.used - gain),
            fmt(bar.leftover),
            fmt(s.tail)
        );
        short = design::elide(ui, &compact, font.clone(), body.width()).0;
    }
    p.text(body.left_bottom(), Align2::LEFT_BOTTOM, short, font, t.text_dim);
    if response.clicked() || response.double_clicked() {
        return Some((hit.unwrap_or_else(|| selected.unwrap_or(0)), hit.is_some() && response.double_clicked()));
    }
    if let Some(i) = hit {
        let item = &bar.pieces[i];
        let mut saving = saved_at_start(item);
        if item.reversed {
            saving.push_str("  ·  Reversed");
        }
        response.on_hover_text(format!(
            "#{}  {}  ·  {} mm\n{} to {} mm{}{saving}",
            i + 1,
            parts[item.part].name,
            fmt(parts[item.part].length),
            fmt(item.start),
            fmt(item.end),
            if item.shared { "  ·  shared start" } else { "" }
        ));
    } else {
        response
            .on_hover_text(format!("{heading}\n{info}\nPick a piece for its position. Double-click to open Part 3D."));
    }
    None
}

fn saved_at_start(item: &crate::engine::bars::Piece) -> String {
    if item.gain > 0. {
        format!("\nNested mitres save {} mm along the bar. The slope shows this range.", fmt(item.gain))
    } else {
        String::new()
    }
}

/// UX10: keep the length and position in view together. At high zoom
/// put the range on the next line with its own origin label.
fn piece_table(
    ui: &mut egui::Ui,
    bar: &Bar,
    parts: &[TubePart],
    selected: usize,
    reveal: bool,
) -> Option<(usize, bool)> {
    let mut picked = None;
    let t = th();
    let width = (ui.available_width() - 12.0).max(336.0);
    let stacked = width < 528.0;
    let height = if stacked { 50.0 } else { 26.0 };
    if !stacked {
        let (r, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
        for (x, align, title) in [
            (r.left() + 9.0, Align2::LEFT_CENTER, "Piece"),
            (r.left() + 79.0, Align2::LEFT_CENTER, "Reference"),
            (r.right() - 266.0, Align2::RIGHT_CENTER, "Length"),
            (r.right() - 102.0, Align2::RIGHT_CENTER, "Position from front"),
            (r.right() - 8.0, Align2::RIGHT_CENTER, "Start cut"),
        ] {
            ui.painter().text(Pos2::new(x, r.center().y), align, title, design::weight(ui, 12.0), t.text_dim);
        }
    }
    let show = design::reveal_selection(ui, (selected, bar.pieces.len(), stacked)) || reveal;
    design::visible_rows(
        ui,
        egui::ScrollArea::both(),
        ("bar_positions", stacked),
        height,
        bar.pieces.len(),
        show.then_some(selected),
        |ui, range| {
            for i in range {
                let item = &bar.pieces[i];
                let part = &parts[item.part];
                let (r, row) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
                let length = format!("{} mm", fmt(part.length));
                let range = format!("{} to {} mm", fmt(item.start), fmt(item.end));
                let start = match (item.gain > 0., item.shared, stacked) {
                    (true, true, _) => "One mitre",
                    (true, false, _) => "Two mitres",
                    (_, true, _) => "Shared start",
                    (_, _, true) => "Separate start",
                    _ => "Separate",
                };
                let name = if item.reversed { format!("Reversed · {}", part.name) } else { part.name.clone() };
                let detail = format!(
                    "Piece {} · {} · {length}\n{range} from front · {start}{}",
                    i + 1,
                    name,
                    saved_at_start(item)
                );
                row.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == selected, &detail));
                design::table_row(ui, &row, i == selected, i % 2 == 1);
                let p = ui.painter_at(r);
                let top = r.top() + 13.0;
                let at = |x| Pos2::new(x, top);
                let font = FontId::proportional(13.0);
                p.text(at(r.left() + 9.0), Align2::LEFT_CENTER, format!("#{}", i + 1), font.clone(), t.text_dim);
                p.rect_filled(Rect::from_center_size(at(r.left() + 64.0), Vec2::splat(11.0)), 2, part_color(item.part));
                let x = r.right() - if stacked { 8.0 } else { 266.0 };
                let value = p.text(at(x), Align2::RIGHT_CENTER, length, font.clone(), t.text);
                design::row_label(
                    ui,
                    at(r.left() + 79.0),
                    value.left() - 10.0,
                    &name,
                    design::weight(ui, 13.0),
                    t.text_strong,
                );
                let y = if stacked { top + 21.0 } else { top };
                if stacked {
                    p.text(
                        Pos2::new(r.left() + 9.0, y),
                        Align2::LEFT_CENTER,
                        format!("From front  ·  {range}"),
                        font.clone(),
                        t.text,
                    );
                } else {
                    p.text(at(r.right() - 102.0), Align2::RIGHT_CENTER, range, font.clone(), t.text);
                }
                let ink = if item.shared { t.ok_fg } else { t.text_dim };
                p.text(Pos2::new(r.right() - 8.0, y), Align2::RIGHT_CENTER, start, font, ink);
                if row.clicked() || row.double_clicked() {
                    picked = Some((i, row.double_clicked()));
                }
                row.on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!("{detail}\nDouble-click to open Part 3D."));
            }
        },
    );
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{bars, tube::{Section, Shape}};

    #[test]
    fn find_a_tube_before_nesting_and_a_copy_afterwards_without_editing_the_order() {
        use egui::{Event, Key, Modifiers};
        let key = |key, modifiers| vec![
            Event::ModifiersChanged(modifiers),
            Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers },
            Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers },
            Event::ModifiersChanged(Modifiers::NONE),
        ];
        for size in [Vec2::new(692.0, 256.0), Vec2::new(1440.0, 715.0)] {
            let mut app = App::new(Some("demo.png".into()));
            app.demo_tubes();
            app.screen = crate::Screen::Bars;
            let parts = app.tube_parts().to_vec();
            let ctx = egui::Context::default();
            let mut focus = design::KeyboardFocus::default();
            let mut frame = |app: &mut App, events: Vec<Event>| {
                let raw = egui::RawInput {
                    events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    focus.begin(&ctx);
                    app.bars_workspace(ui);
                    focus.finish(&ctx);
                });
                out.textures_delta.clear();
                crate::ui_parts::shown_text(&out)
            };
            for _ in 0..3 { frame(&mut app, vec![]); }
            let before = frame(&mut app, vec![]);
            assert!(before.contains("Tube order") && before.contains("Part 3D"), "{size:?} {before}");
            frame(&mut app, key(Key::F, Modifiers::COMMAND));
            frame(&mut app, vec![]);
            frame(&mut app, vec![Event::Text("tube-2".into())]);
            frame(&mut app, key(Key::Enter, Modifiers::NONE));
            assert_eq!(app.shown_tube(), Some(1));
            assert!(app.bar_settings().is_none());

            app.nest_bars(Default::default());
            let saved = app.bar_layout().unwrap().to_vec();
            let target = saved.iter().position(|b| b.pieces[0].part == 1).unwrap();
            assert!(target > 0);
            for _ in 0..4 { frame(&mut app, vec![]); }
            app.bars_ui.draft.trim += 1.0;
            let draft = app.bars_ui.draft.clone();
            for dismiss in [Key::Escape, Key::Enter] {
                frame(&mut app, key(Key::F, Modifiers::COMMAND));
                frame(&mut app, vec![]);
                frame(&mut app, vec![Event::Text("missing".into())]);
                let empty = frame(&mut app, key(Key::Enter, Modifiers::NONE));
                assert!(empty.contains("No matches") && egui::Popup::is_any_open(&ctx), "{size:?} {empty}");
                frame(&mut app, key(Key::F, Modifiers::COMMAND));
                frame(&mut app, vec![Event::Text("tube-2".into())]);
                let found = frame(&mut app, vec![]);
                assert!(found.contains("2 results"), "{found}");
                assert_eq!(app.bars_ui.selected, 0);
                frame(&mut app, key(dismiss, Modifiers::NONE));
                for _ in 0..3 { frame(&mut app, vec![]); }
                assert!(!egui::Popup::is_any_open(&ctx));
                assert_eq!(app.bars_ui.selected, if dismiss == Key::Enter { target } else { 0 });
                assert_eq!(app.bars_ui.piece, 0);
                assert_eq!(app.bars_ui.draft, draft);
                assert_eq!(app.tube_parts(), parts);
                assert_eq!(app.bar_layout().unwrap(), saved);
            }
        }
    }

    #[test]
    fn piece_positions_follow_a_late_selection_in_both_layouts() {
        let section = Section::new(Shape::Square, 50.0, None, 3.0, None).unwrap();
        let part = TubePart::new("DEMO-A-VERY-LONG-REFERENCE-FOR-A-TUBE", 0, "Steel", section, 100.0, 55).unwrap();
        let parts = [part];
        let bars = bars::nest(&parts, &Settings { common: true, ..Default::default() }).unwrap();
        let bar = &bars[0];
        let item = &bar.pieces[35];
        let expected = format!("{} to {} mm", fmt(item.start), fmt(item.end));
        for width in [390.0, 570.0, 1180.0] {
            let ctx = egui::Context::default();
            let mut text = String::new();
            for pass in 0..3 {
                let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 136.0))), ..Default::default() };
                let mut out = ctx.run_ui(raw, |ui| {
                    piece_table(ui, bar, &parts, 35, pass == 0);
                });
                out.textures_delta.clear();
                text = crate::ui_parts::shown_text(&out);
            }
            assert!(text.contains("#36") && text.contains(&expected) && text.contains("Shared start"), "{width} {text}");
            assert_eq!(text.contains("Position from front"), width > 540.0);
        }
    }
}
