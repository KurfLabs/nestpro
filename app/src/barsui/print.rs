//! TU228–230. Save a copy of the checked operator plan. A draft must be
//! nested first. Printing and measured stock returns are separate actions.
use crate::{
    App,
    design::{self, Tone},
    engine::{
        barpaper::{self, Paper},
        tubeplan,
    },
};
use eframe::egui;

#[derive(Default)]
pub(super) struct Dialog {
    all: bool,
    paper: Paper,
    error: Option<String>,
}

impl App {
    pub(crate) fn open_bar_print(&mut self) {
        self.sync_bar_settings();
        self.bars_ui.print = Some(Dialog::default());
    }
    // ui-check tube-bar-print bar_stock_tabs_and_plan_scope_leave_the_nested_order_alone
    pub(super) fn bar_print_window(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.bars_ui.print.take() else { return };
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("bar_print")).show(ctx, |ui| {
            design::window_body(ui);
            let size = ctx.content_rect().size();
            ui.set_width((size.x - 72.).clamp(265., 560.));
            ui.horizontal_wrapped(|ui| {
                ui.label(design::heading(ui, "Bar plan", 19.));
                design::badge(ui, Tone::Info, "PDF");
                ui.label(design::secondary(&self.job_name));
            });
            let active =
                !self.bars_draft_changed() && self.bar_layout().is_ok_and(|bars| self.bars_ui.selected < bars.len());
            egui::ScrollArea::vertical().max_height((size.y - 206.).max(105.)).show(ui, |ui| {
                if active {
                    dialog.options(ui, self);
                } else {
                    design::message(ui, Tone::Warning, "Nest bars with the current settings before saving the plan.");
                }
                if let Some(e) = &dialog.error {
                    design::message(ui, Tone::Danger, e);
                }
            });
            design::actions(ui, |ui| {
                if design::primary(ui, "Save PDF…", active).clicked() {
                    match dialog.save(self) {
                        Ok(Some(message)) => {
                            self.status = message;
                            close = true;
                        }
                        Ok(None) => {}
                        Err(e) => dialog.error = Some(e),
                    }
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if !close && !modal.should_close() {
            self.bars_ui.print = Some(dialog);
        }
    }
}

impl Dialog {
    // ui-check tube-bar-print bar_stock_tabs_and_plan_scope_leave_the_nested_order_alone
    fn options(&mut self, ui: &mut egui::Ui, app: &App) {
        let Some(plan) = app.bar_plan() else { return };
        let index = app.bars_ui.selected;
        let bars = &plan.bars;
        let selected = &bars[index];
        let previous = (self.all, self.paper);
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.all, false, "Selected bar");
            ui.selectable_value(&mut self.all, true, "All bars");
            ui.separator();
            ui.selectable_value(&mut self.paper, Paper::A4, "A4");
            ui.selectable_value(&mut self.paper, Paper::Letter, "US Letter");
        });
        if previous != (self.all, self.paper) {
            self.error = None;
        }
        let scope = if self.all { &bars[..] } else { std::slice::from_ref(selected) };
        let count = scope.iter().map(|b| b.pieces.len()).sum::<usize>();
        let pages = barpaper::page_count(scope, self.paper);
        let drops = scope.iter().filter(|b| b.keep).count();
        let shared = scope.iter().flat_map(|b| &b.pieces).filter(|p| p.shared).count();
        let title =
            if self.all { design::count(scope.len(), "bar") } else { tubeplan::bar_name(&app.job_name, index + 1) };
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            ui.label(design::heading(ui, title, 15.));
            ui.label(design::secondary(format!(
                "{}   ·   {}   ·   {}   ·   {} to keep",
                design::count(pages, "page"),
                design::count(count, "piece"),
                design::count(shared, "shared start"),
                design::count(drops, "drop")
            )));
        });
        if !self.all {
            super::diagram(ui, selected, app.tube_parts(), &plan.settings, selected.length, index, None, 110.);
        } else {
            ui.label("Each bar starts on a new page with its program reference, profile and ordered cuts.");
        }
        ui.add_space(4.);
        design::message(
            ui,
            Tone::Info,
            "The plan shows the free drop separately from the reserved tail. Check actual stock and record measured returns in Bar stock.",
        );
    }
    fn save(&self, app: &App) -> Result<Option<String>, String> {
        let bar = (!self.all).then_some(app.bars_ui.selected);
        let name = bar.map_or_else(|| "bar-plan.pdf".to_string(), |i| format!("bar-{:03}.pdf", i + 1));
        let Some(out) = rfd::FileDialog::new().set_file_name(name).add_filter("Bar plan", &["pdf"]).save_file() else {
            return Ok(None);
        };
        let out = if out.extension().is_none() { out.with_extension("pdf") } else { out };
        crate::shared::may_write_in(&out, &app.versions(), "Bar plan")?;
        let report = barpaper::save(&out, &app.job_name, app.tube_parts(), app.bar_plan(), bar, self.paper)?;
        Ok(Some(format!("{}  {}", report.summary(), out.display())))
    }
}
