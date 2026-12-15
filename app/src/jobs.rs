//! WIP and Saved in the shared Job Explorer (JX22–JX24). The workspace
//! shows the job's sheet nests or its tube parts and bars (TU24).

use crate::engine::folderops::Stage;
use crate::library::Kind;
use crate::libui::LibItem;
use crate::theme::th;
use crate::controls::Mark;
use crate::design::{self, column, Tone};
use crate::ui_parts::*;
use crate::{cnc, App, SheetTab, Screen, Workspace};
use crate::engine::tube;
use eframe::egui;
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};

/// A Library row uses its stable record number, including while open.
/// A draft can only be dragged from this window. Recheck it on drop.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum JobRow {
    Local(usize, String),
    Library(u64),
}

/// JX24: confirm the jobs shown, including material jobs inside an order.
pub(crate) enum FolderMove {
    Local { week: String, drafts: Vec<(usize, String)> },
    Library { folder: u64, dest: Stage, ids: Vec<u64> },
}

#[derive(Clone)]
struct JobDrag {
    row: JobRow,
    from: Stage,
    name: String,
}

/// JX22: partition once by record number, never by the displayed name.
/// Open records supply live details. Even if the share disappears, all
/// work in this window is still reachable.
#[derive(Default)]
pub(crate) struct JobList {
    pub local: Vec<usize>,
    pub records: std::collections::HashMap<u64, Option<usize>>,
    pub wip: usize,
    pub saved: usize,
    pub needle: String,
}

impl JobList {
    fn new(app: &App) -> Self {
        let needle = app.job_search.trim().to_lowercase();
        let mut list = Self { needle, ..Default::default() };
        let mut open = std::collections::HashMap::new();
        for i in 0..app.jobs.len() {
            if let Some(id) = app.job_record(i) {
                open.insert(id, i);
            }
        }
        let tree = &app.libui.jobs.tree;
        let mut paths = std::collections::HashMap::new();
        if app.libui.error.is_none() {
            for e in app.libui.entries.iter().filter(|e| e.kind == Kind::Job) {
                let index = open.remove(&e.id);
                if !list.needle.is_empty()
                    && !index.map_or(e.name.as_str(), |i| app.open_name(i)).to_lowercase().contains(&list.needle)
                    && !paths.entry(tree.placed.get(&e.id).copied().unwrap_or_default()).or_insert_with(|| tree.path(tree.folder_of(e.id)).to_lowercase()).contains(&list.needle)
                    && !crate::library::auto_ref(Kind::Job, e.id).to_lowercase().contains(&list.needle)
                {
                    continue;
                }
                list.records.insert(e.id, index);
                match Stage::of(tree, e.id) {
                    Stage::Wip => list.wip += 1,
                    Stage::Saved => list.saved += 1,
                }
            }
        }
        for (i, j) in app.jobs.iter().enumerate() {
            if app.job_record(i).is_some_and(|id| !open.contains_key(&id)) {
                continue;
            }
            if list.needle.is_empty() || app.open_name(i).to_lowercase().contains(&list.needle) || j.week.to_lowercase().contains(&list.needle) {
                list.local.push(i);
            }
        }
        list.wip += list.local.len();
        list
    }
}

fn job_button(label: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label).size(12.0).strong().color(th().accent_fg))
        .wrap_mode(egui::TextWrapMode::Extend)
        .fill(th().panel).stroke(Stroke::new(1.0, th().accent_border))
}

fn job_tab(ui: &mut egui::Ui, label: &str, count: usize, width: f32, selected: bool) -> egui::Response {
    let drop = !selected && egui::DragAndDrop::has_payload_of_type::<JobDrag>(ui.ctx());
    let text = design::heading(ui, format!("{label}   {count}"), 13.5).color(if selected { Color32::WHITE } else { th().text });
    let b = egui::Button::new(text)
        .fill(if selected { th().accent } else if drop { th().accent_soft } else { th().pane_header })
        .stroke(Stroke::new(if drop { 2.0 } else { 1.0 }, if selected || drop { th().accent } else { th().border }));
    ui.add_sized([width, 29.0], b)
}

/// The route label, icon and count are one target, including on an empty job.
fn job_route(ui: &mut egui::Ui, label: &str, icon: Mark, count: String, selected: bool) -> bool {
    let ink = if selected { th().accent_fg } else { th().text };
    let name = design::heading(ui, label, 13.5).color(ink);
    let button = egui::Button::new((icon.atom(18.0), name, design::secondary(count)))
        .min_size(Vec2::new(0.0, 32.0))
        .selected(selected);
    ui.add(button).on_hover_text(format!("Show {label} in this job")).clicked()
}

/// Job Explorer actions run after drawing.
#[derive(Clone)]
pub(crate) enum Act {
    OpenFile(std::path::PathBuf),
    OpenLibrary(u64),
    Move(JobRow, Stage),
    SaveFolder(String),
    MoveFolder(u64, Stage),
    Cut(u64),
    Typing(usize, String),
    Open(usize),
    NewJob(String),
    NewFolder,
    EditFolder(String),
    DeleteFolder(String),
    EditJob(usize),
    AddNesting(usize),
    CopyJob(usize),
    SaveToLib(usize, Option<Stage>),
    CloseJob(usize),
    DeleteJob(usize),
    CommitFolder(String, String),
    CommitJob(usize, String),
    CancelEdit,
}

/// Rows picked together in the Product List (PL2). They count while the job
/// has as many products as when they were picked and the selected product
/// is still the one the list left selected (`App::picked_products`): a
/// product selected anywhere else ends them.
#[derive(Default, Clone, Debug)]
pub struct ProductPicks {
    pub rows: std::collections::BTreeSet<usize>,
    /// Where a Shift+click's range starts: the last row clicked without Shift.
    anchor: usize,
    /// How many products the job had when they were picked.
    count: usize,
    /// The product the list left selected.
    sel: Option<usize>,
    /// Screenshots (--product-menu): the row whose right-click menu is open.
    shot_menu: Option<usize>,
}

impl ProductPicks {
    /// Whether these picks are still the job's: as many products, and the
    /// selected one `sel` the one the list left selected.
    pub fn is_for(&self, count: usize, sel: usize) -> bool {
        self.count == count && self.sel == Some(sel) && self.rows.contains(&sel)
    }

    /// Whether a product was selected since anywhere but the Product List,
    /// which ends these picks (PL2).
    pub fn left(&self, sel: Option<usize>) -> bool {
        !self.rows.is_empty() && self.sel != sel
    }

    /// Screenshots: `rows` picked (from 0) and the last one's menu open.
    pub fn for_shot(rows: &[usize], count: usize) -> Self {
        let last = rows.last().copied();
        ProductPicks { rows: rows.iter().copied().collect(), anchor: last.unwrap_or(0), count, sel: last, shot_menu: last }
    }
}

/// What a Product List row's right-click menu asked for (PL1), done after drawing.
enum ProductAct {
    Open(usize),
    Delete(Vec<usize>),
}

/// A product row's right-click menu (PL1). `picked` holds the rows it acts
/// on: the picked rows when it was opened on one of them, else its own.
fn product_menu(ui: &mut egui::Ui, row: usize, picked: &[usize], act: &mut Option<ProductAct>) {
    design::menu_header(ui, if picked.len() > 1 { "Selected products" } else { "Sheet part" });
    menu_pick(action_button(ui, "Open part", Icon::OpenPart).on_hover_text("Open it on its own, to draw or give it technology (as a double-click)").clicked(), ui, act, || ProductAct::Open(row));
    ui.separator();
    if picked.len() > 1 {
        ui.label(RichText::new(format!("{} products picked", picked.len())).color(th().text_dim));
        let r = action_button(ui, "Delete products", Icon::Remove).on_hover_text("Take them out of this job, with their copies on the sheets");
        menu_pick(r.clicked(), ui, act, || ProductAct::Delete(picked.to_vec()));
    } else {
        let r = action_button(ui, "Delete product", Icon::Remove).on_hover_text("Take it out of this job, with its copies on the sheets");
        menu_pick(r.clicked(), ui, act, || ProductAct::Delete(vec![row]));
    }
}

/// What drawing an Open jobs folder needs from the tree around it.
struct TreeCx<'a> {
    local: &'a [usize],
    searching: bool,
    edit: &'a Option<crate::jobtree::TreeEdit>,
}

fn sheet_count(n: usize) -> String {
    design::count(n, "sheet")
}

fn part_count(n: usize, qty: u64) -> String {
    match n {
        0 => "None yet".into(),
        _ => format!("{} · {}", design::count(n, "design"), design::count(qty, "pc")),
    }
}

impl App {
    pub fn ribbon_jobs(&mut self, ui: &mut egui::Ui) {
        let has_sheets = !self.result.sheets.is_empty();
        ribbon_group(ui, "Jobs", |ui| {
            if ribbon_button(ui, Icon::New, "New\njob", false, true, "Start a new job in the current group.").clicked() {
                let week = self.jobs.get(self.cur_job).map_or("W01".to_string(), |j| j.week.clone());
                self.new_job_in_week(week);
            }
            if ribbon_button(ui, Icon::Copy, "Copy\njob", false, !self.jobs.is_empty(),
                "Copy the open job with its sheet parts, nests and tube parts")
                .clicked()
            {
                self.copy_job();
            }
            let saved = self.job_path.as_ref().map_or("not saved yet".to_string(), |p| p.display().to_string());
            if ribbon_button(ui, Icon::Save, "Save\njob", false, true, format!("Save the job — sheet parts, nests and tube parts (Ctrl + S; Ctrl + Shift + S to choose where)\n{saved}")).clicked() {
                self.save_job(false);
            }
            let r = crate::drawing::dropdown(ui, Icon::Folder, "Open\njob", true, "Recent jobs, the Library, or any job file (Ctrl + O)");
            crate::design::popup(&r, egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside), |ui| self.open_job_menu(ui));
        });
        if self.in_tube() {
            let part = self.shown_tube().or((!self.tube_parts().is_empty()).then_some(0));
            ribbon_group(ui, "Tube parts", |ui| {
                if ribbon_button(ui, Icon::AddTube, "New tube\npart", false, true, "Choose a section, length, material and quantity").clicked() {
                    self.open_tube(None);
                }
                if ribbon_button_ex(ui, Icon::Tube, "Open in\nPart 3D", false, part.is_some(), true, "Edit this tube part and preview its cuts").clicked() {
                    self.open_tube(part);
                }
            });
            self.tube_program_buttons(ui, part);
            self.ribbon_library(ui);
            return;
        }
        ribbon_group(ui, "Sheets", |ui| {
            if ribbon_button(ui, Icon::Stock, "Sheet\nstock", self.stockui.open, true, "Sheets and remnants in stock: quantities, priorities, locking, new sheets").clicked() {
                self.stockui.open = !self.stockui.open;
                self.stockui.loaded = false;
            }
        });
        ribbon_group(ui, "Status line", |ui| {
            if ribbon_button(ui, Icon::Tag, "Show labor\nticket", self.show_labor_ticket, true,
                "Add the labor ticket to the product line in the status bar")
                .clicked()
            {
                self.show_labor_ticket = !self.show_labor_ticket;
            }
        });
        ribbon_group(ui, "Import", |ui| {
            if ribbon_button(ui, Icon::Import, "Import\ndrawings", false, true,
                "Add part drawings: DXF, DWG, Lantek MEC, IGES, PDF, ESSI, DSTV or GEO files (or drop them on the window)")
                .clicked()
            {
                self.import_dialog();
            }
        });
        ribbon_group(ui, "Products", |ui| {
            let r = crate::drawing::dropdown(ui, Icon::AddPart, "Add\nproduct", true, "Add a shape, import a drawing or choose a product from the Library.");
            add_part_menu(self, &r);
            if ribbon_button(ui, Icon::LibraryAdd, "Parts from\nlibrary", self.libui.open && self.libui.tab == 1, true,
                "Preprogrammed parts kept in the library, with their technology")
                .clicked()
            {
                self.open_library_products();
            }
            // PL3: every product picked in the Product List.
            let picked = self.picked_products();
            if ribbon_button(ui, Icon::Remove, "Delete\nproduct", false, !picked.is_empty(),
                "Take the picked products out of the job, with their copies on the sheets")
                .clicked()
            {
                self.remove_parts(&picked);
            }
        });
        ribbon_group(ui, "Nest", |ui| {
            if ribbon_button_ex(ui, Icon::NestAll, "Nest\nsheets", false, !self.parts.is_empty(), true, "Nest all sheet parts (F5)").clicked() {
                self.run_nesting();
            }
        });
        ribbon_group(ui, "Nesting", |ui| {
            if ribbon_button(ui, Icon::Program, "Open CNC\nprogram", false, true,
                "Open a nesting from its machine programs (LC5 .zip / .XML / .SPF — Lantek's or this app's — or a ByStar Fiber laser job, .bvc) to edit it")
                .clicked()
            {
                if let Some(f) = rfd::FileDialog::new().add_filter("Machine programs or Lantek export", &["zip", "ZIP", "xml", "XML", "spf", "SPF", "nxp", "NXP", "bvc", "BVC"]).add_filter("ByStar Fiber laser job", &["bvc", "BVC"]).add_filter("Lantek nesting files", &["mec", "MEC", "chp", "CHP"]).pick_file() {
                    self.open_nesting_file(&f);
                }
            }
        });
        self.ribbon_library(ui);
        self.ribbon_erp(ui);
        self.ribbon_database(ui);
        ribbon_group(ui, "Output", |ui| {
            if ribbon_button(ui, Icon::Export, "Export\nsheets", false, has_sheets, crate::export_tip(self)).clicked() {
                self.export_checked();
            }
            self.show_times ^= ribbon_button(ui, Icon::Times, "Times and\ncosts", self.show_times, true, "Review the cutting time and cost of each sheet.").clicked();
        });
    }

    pub fn jobs_workspace(&mut self, ui: &mut egui::Ui) {
        self.dock_panels(ui);
        let compact = ui.available_height() < 355.0;
        let key = ui.scope_id().with("job_tube_preview");
        let mut preview = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
        egui::Panel::top("job_work")
            .frame(egui::Frame::new().fill(th().panel).inner_margin(egui::Margin::symmetric(10, 7)))
            .show(ui, |ui| {
                if compact {
                    self.job_pages(ui, &mut preview);
                } else {
                    self.job_overview(ui);
                }
            });
        ui.data_mut(|d| d.insert_temp(key, preview));
        if self.parts.is_empty() && self.result.sheets.is_empty() && self.tube_parts().is_empty() {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(th().bg)).show(ui, |ui| self.start_job_panel(ui));
            return;
        }
        if self.in_tube() {
            self.tube_jobs(ui, compact.then_some(preview));
            return;
        }
        if compact {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(th().panel)).show(ui, |ui| {
                if self.jobs_pick_sheet { self.sheet_area(ui); } else { self.product_list(ui); }
            });
            return;
        }
        if self.parts.is_empty() && self.result.sheets.is_empty() {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(th().panel)).show(ui, |ui| self.product_list(ui));
            return;
        }
        // Keep a full row of thumbnails without taking the space needed by
        // the product table. The edge still drags to show several rows.
        let h = if self.result.sheets.is_empty() { 136.0 } else { 196.0 };
        egui::Panel::bottom("sheet_area")
            .resizable(true)
            .default_size(h)
            .min_size(116.0)
            .max_size((ui.available_height() - 122.0).max(116.0))
            .frame(egui::Frame::new().fill(th().panel))
            .show(ui, |ui| self.sheet_area(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(th().panel))
            .show(ui, |ui| self.product_list(ui));
    }

    /// UX10: when vertical space is scarce show one table at a time.
    /// Keep both workspaces reachable and reuse the current sheet selection.
    fn job_pages(&mut self, ui: &mut egui::Ui, preview: &mut bool) {
        let tube = self.in_tube();
        let w = self.job_work();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding.x = 6.0;
            if design::tab(ui, "Sheet parts", !tube && !self.jobs_pick_sheet).on_hover_text(part_count(w.sheet_parts, w.sheet_pieces)).clicked() {
                self.switch_workspace(Workspace::Cutting2D);
                self.jobs_pick_sheet = false;
            }
            if design::tab(ui, "Sheet nests", !tube && self.jobs_pick_sheet)
                .on_hover_text(if self.stale && w.sheets > 0 { "Check nests before cutting".into() } else { sheet_count(w.sheets) }).clicked()
            {
                self.switch_workspace(Workspace::Cutting2D);
                self.jobs_pick_sheet = true;
            }
            if design::tab(ui, "Tube parts", tube && !*preview).on_hover_text(part_count(w.tube_parts, w.tube_pieces)).clicked() {
                self.switch_workspace(Workspace::Tube);
                *preview = false;
            }
            if w.tube_parts > 0 && design::tab(ui, "Preview", tube && *preview).on_hover_text("Preview the selected tube part").clicked() {
                self.switch_workspace(Workspace::Tube);
                *preview = true;
            }
            if !tube && ui.available_rect_before_wrap().width() > 116.0 {
                self.job_nest_state(ui, &w);
            } else if !tube && self.stale && w.sheets > 0 {
                design::badge(ui, Tone::Warning, "Check nests");
            }
        });
    }

    /// UX10: a part added before the first sheet sets the modified flag
    /// too. Only ask the programmer to check layouts that actually exist.
    fn job_nest_state(&self, ui: &mut egui::Ui, work: &crate::engine::JobWork) {
        if work.sheets == 0 {
            if work.sheet_pieces > 0 {
                design::badge(ui, Tone::Info, "Ready to nest").on_hover_text("Open Sheet nests to choose a size or use the current settings.");
            }
        } else if self.stale {
            design::badge(ui, Tone::Warning, "Check nests");
        }
    }

    /// TU24: one job, with both kinds of work visible and reachable even
    /// before the first part has been added.
    fn job_overview(&mut self, ui: &mut egui::Ui) {
        let w = self.job_work();
        ui.horizontal_wrapped(|ui| {
            let tube = self.in_tube();
            if job_route(ui, "Sheet parts", Mark::Sheet, part_count(w.sheet_parts, w.sheet_pieces), !tube) {
                self.switch_workspace(Workspace::Cutting2D);
            }
            if w.sheets > 0 {
                ui.label(design::secondary(sheet_count(w.sheets)));
            }
            self.job_nest_state(ui, &w);
            ui.separator();
            if job_route(ui, "Tube parts", Mark::Tube, part_count(w.tube_parts, w.tube_pieces), tube) {
                self.switch_workspace(Workspace::Tube);
            }
            if w.tube_parts > 0 {
                if let Ok(bars) = self.bar_layout() {
                    ui.label(design::secondary(format!("{} {}", bars.len(), if bars.len() == 1 { "bar" } else { "bars" })));
                } else if self.bar_settings().is_some() {
                    design::badge(ui, Tone::Warning, "Nest bars again");
                }
            }
            // The job name is also in the masthead and the Job Summary pane.
            if ui.available_rect_before_wrap().width() > 235.0 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    design::badge(ui, Tone::Info, w.kind);
                    ui.add(egui::Label::new(design::heading(ui, &self.job_name, 14.5)).truncate());
                });
            }
        });
    }

    pub(crate) fn open_tube(&mut self, part: Option<usize>) {
        if let Some(i) = part {
            self.pick_tube(i);
        }
        self.tube.full = false;
        self.tube.adding_part = part.is_none();
        self.tube.panel = crate::tubeui::TubePanel::Parts;
        self.screen = Screen::Part3D;
        self.tab = crate::Tab::Home;
    }

    fn tube_jobs(&mut self, ui: &mut egui::Ui, page: Option<bool>) {
        if self.tube_parts().is_empty() {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(th().panel)).show(ui, |ui| {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.heading("No tube parts in this job");
                    ui.label("Start with a section, length, material and quantity.");
                    ui.add_space(8.0);
                    if ui.button("New tube part").clicked() {
                        self.open_tube(None);
                    }
                });
            });
            return;
        }
        if self.shown_tube().is_none() {
            self.pick_tube(0);
        }
        let selected = self.shown_tube().unwrap();
        self.refresh_tube_checks();
        let preview = |ui: &mut egui::Ui| {
            let p = &self.tube_parts()[selected];
            let problems = &self.tube.job_checks[selected].1;
            let open = ui.horizontal_wrapped(|ui| {
                let compact = ui.available_width() < 710.0;
                ui.label(design::heading(ui, &p.name, 15.0));
                let description = format!("{}  ·  {}  ·  {} mm", p.section.shape.name(), p.section.label(), tube::fmt(p.length));
                if compact {
                    ui.label(design::secondary(format!("{}  ·  {} mm", p.section.label(), tube::fmt(p.length)))).on_hover_text(description);
                } else { ui.label(description); }
                ui.separator();
                if problems.is_empty() {
                    design::badge(ui, Tone::Good, "No feature problems");
                } else {
                    design::badge(ui, Tone::Warning, &format!("{} to review", problems.len()))
                        .on_hover_text(problems.iter().map(|x| x.text.as_str()).collect::<Vec<_>>().join("\n"));
                }
                design::primary(ui, "Open in Part 3D", true).clicked()
            }).inner;
            crate::tubeui::job_preview(ui, p);
            if open {
                self.open_tube(Some(selected));
            }
        };
        if page == Some(true) {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(th().pane_header).inner_margin(10)).show(ui, preview);
            return;
        }
        if page.is_none() {
            let preview_height = (ui.available_height() * 0.52).clamp(155.0, 336.0);
            egui::Panel::bottom("tube_preview").resizable(true).default_size(preview_height).min_size(132.0)
                .max_size((ui.available_height() - 125.0).max(132.0))
                .frame(egui::Frame::new().fill(th().pane_header).inner_margin(egui::Margin::symmetric(14, 10)))
                .show(ui, preview);
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(th().panel)).show(ui, |ui| {
            design::strip(ui, "Tube parts", |ui| {
                let review = self.tube.job_checks.iter().filter(|(_, issues)| !issues.is_empty()).count();
                if review == 0 {
                    design::badge(ui, Tone::Good, "Checks passed");
                } else {
                    design::badge(ui, Tone::Warning, &format!("{review} to review"));
                }
                if ui.available_rect_before_wrap().width() > 245.0 { ui.label(design::secondary("Double-click a row to open Part 3D.")); }
            });
            self.tube_order_table(ui);
        });
    }

    /// Jobs and Bars show the same feature checks, even before nesting.
    /// Recalculate only changed designs, once per refresh of the order.
    pub(crate) fn refresh_tube_checks(&mut self) {
        let parts = &self.jobs[self.cur_job].tube_parts;
        let checks = &mut self.tube.job_checks;
        checks.truncate(parts.len());
        for (i, part) in parts.iter().enumerate() {
            match checks.get_mut(i) {
                Some((old, _)) if old == part => {}
                Some(row) => *row = (part.clone(), tube::problems(part)),
                None => checks.push((part.clone(), tube::problems(part))),
            }
        }
    }

    /// UX10: shared order view. Refresh the checks before drawing the
    /// preview or the list. Opening a part does not apply the bar settings.
    pub(crate) fn tube_order_table(&mut self, ui: &mut egui::Ui) {
        let selected = self.shown_tube();
        let mut picked = None;
        let compact = ui.available_width() < 938.0;
        let columns = if compact {
            vec![
                column("Reference", 102.0).grow(1.0), column("Qty", 41.0).number(),
                column("Length", 78.0).number(), column("Checks", 86.0).hint("Feature checks on this tube design. Open Part 3D to inspect individual features."), column("", 71.0),
            ]
        } else {
            vec![
                column("Reference", 135.0).grow(1.5), column("Section (mm)", 217.0).grow(2.0),
                column("Material", 101.0).grow(1.0), column("Length (mm)", 94.0).number(),
                column("Quantity", 78.0).number(), column("Features", 74.0).number(),
                column("Feature checks", 119.0).hint("Open Part 3D to inspect the features that need review."), column("", 74.0),
            ]
        };
        let height = if compact { 58.0 } else { 38.0 };
        design::table("job_tube_parts", columns, height).show(ui, self.tube_parts().len(), selected, |ui, i, mut cells| {
            let t = th();
            let p = &self.tube_parts()[i];
            let issues = &self.tube.job_checks[i].1;
            let material = crate::engine::material::name_or(p.material, if p.material_name.is_empty() { "?" } else { &p.material_name });
            let section = format!("{}  {}", p.section.shape.name(), p.section.label());
            let length = tube::fmt(p.length);
            let features = design::count(p.features.len(), "feature");
            let (state, tone) = if issues.is_empty() { ("Passed".to_owned(), Tone::Good) }
                else { (format!("{} to review", issues.len()), Tone::Warning) };
            let detail = format!("{} · {} · {length} mm\n{section} mm · {material}\n{features} · {state}", p.name, design::count(p.qty, "piece"));
            let row = ui.interact(cells.rect, ui.scope_id().with(("tube_part", i, &p.name)), Sense::click());
            row.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, Some(i) == selected, &detail));
            design::table_row(ui, &row, Some(i) == selected, i % 2 == 0);
            let font = FontId::proportional(13.0);
            if compact {
                cells.y = cells.rect.top() + 16.0;
                cells.text(ui, 1, &p.qty.to_string(), font.clone(), t.text);
                cells.text(ui, 2, &format!("{length} mm"), font.clone(), t.text);
                let y = cells.rect.bottom() - 14.0;
                let summary = format!("{section} mm  ·  {material}");
                let right = ui.painter().text(Pos2::new(cells.rect.right() - 9.0, y), Align2::RIGHT_CENTER, &features, font, t.text_dim);
                design::row_label(ui, Pos2::new(cells.rect.left() + 7.0, y), right.left() - 9.0, &summary, FontId::proportional(12.5), t.text_dim);
            } else {
                for (k, v) in [section, material, length, p.qty.to_string(), p.features.len().to_string()].iter().enumerate() {
                    cells.text(ui, k + 1, v, font.clone(), t.text);
                }
            }
            cells.text(ui, 0, &p.name, design::weight(ui, 13.5), t.text_strong);
            let checks = if compact { 3 } else { 6 };
            cells.badge(ui, checks, &state, tone);
            let slot = cells.cell(checks + 1);
            let button = Rect::from_center_size(Pos2::new(slot.center().x, cells.y), Vec2::new(slot.width() + 6.0, 27.0));
            let open = ui.place(button, egui::Button::new("Part 3D").small().wrap_mode(egui::TextWrapMode::Extend))
                .accessible_name(format!("Open {} in Part 3D", p.name))
                .on_hover_text(format!("Open {} in Part 3D", p.name)).clicked() || row.double_clicked();
            if open || row.clicked() { picked = Some((i, open)); }
            row.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_ui(|ui| {
                ui.label(detail);
                for issue in issues { ui.label(&issue.text); }
                ui.label(design::secondary("Double-click to open in Part 3D."));
            });
        });
        if let Some((i, open)) = picked {
            if open {
                self.open_tube(Some(i));
            } else if Some(i) != selected {
                self.pick_tube(i);
            }
        }
    }

    /// One Open jobs folder: its own name, the folders inside it (`kids`,
    /// JX21), then its jobs; right-click for New, Change name, Delete.
    fn open_jobs_folder(&mut self, ui: &mut egui::Ui, week: &str, kids: &[String], cx: &TreeCx, act: &mut Option<Act>) {
        // Folder name being typed (New folder / Change name).
        if let Some(crate::jobtree::TreeEdit::Folder { old, text }) = cx.edit {
            if old == week {
                let (t, changed, key) = crate::libtree::name_box(ui, text);
                if changed {
                    self.tree_edit = Some(crate::jobtree::TreeEdit::Folder { old: old.clone(), text: t.clone() });
                }
                if let Some(enter) = key {
                    *act = Some(if enter { Act::CommitFolder(old.clone(), t) } else { Act::CancelEdit });
                }
                return;
            }
        }
        let inside = format!("{week}{}", crate::jobtree::SUBFOLDER);
        let contains = |j: &crate::Job| j.week == week || j.week.starts_with(&inside);
        let n = cx.local.iter().filter(|&&i| contains(&self.jobs[i])).count();
        let title = format!("{}  ({n})", crate::jobtree::folder_label(week));
        let mut header = egui::CollapsingHeader::new(title).id_salt(("week", week)).default_open(true);
        if cx.searching || (self.reveal_job && self.jobs.get(self.cur_job).is_some_and(contains)) {
            header = header.open(Some(true));
        }
        let resp = header.show(ui, |ui| {
            for k in kids {
                self.open_jobs_folder(ui, k, &[], cx, act);
            }
            self.open_jobs_rows(ui, week, cx, act);
        });
        resp.header_response.on_hover_text(format!("{} · Right-click to create a job or folder, rename or delete", design::count(n, "job"))).context_menu(|ui| {
            design::menu_header(ui, week);
            if n > 0 && !cx.searching && cx.local.iter().filter(|&&i| contains(&self.jobs[i])).all(|&i| self.job_record(i).is_none()) {
                menu_pick(action_button(ui, "Move jobs to Saved…", Icon::LibrarySave).clicked(), ui, act, || Act::SaveFolder(week.into()));
                ui.separator();
            }
            menu_pick(action_button(ui, "New job", Icon::New).clicked(), ui, act, || Act::NewJob(week.to_string()));
            menu_pick(action_button(ui, "New folder", Icon::Folder).clicked(), ui, act, || Act::NewFolder);
            ui.separator();
            menu_pick(action_button(ui, "Change name", Icon::EditText).clicked(), ui, act, || Act::EditFolder(week.to_string()));
            menu_pick(action_button(ui, "Delete", Icon::Remove).on_hover_text("Only an empty folder can be deleted").clicked(), ui, act, || Act::DeleteFolder(week.to_string()));
        });
    }

    fn open_name(&self, i: usize) -> &str {
        if i == self.cur_job { &self.job_name } else { &self.jobs[i].name }
    }

    pub(crate) fn job_record(&self, i: usize) -> Option<u64> {
        if i == self.cur_job { self.job_lib_id } else { self.jobs[i].lib_id }
    }

    /// JX23: drafts and changed WIP pass through the usual checked save.
    /// A clean record moves in either direction without rebooking sheets.
    fn move_job(&mut self, row: JobRow, to: Stage) {
        let index = match row {
            JobRow::Library(id) => {
                let open = (0..self.jobs.len()).find(|&i| self.job_record(i) == Some(id));
                match open {
                    Some(i) if to == Stage::Saved && self.library_edits(i) => i,
                    _ => {
                        self.set_job_stage(id, to);
                        return;
                    }
                }
            }
            JobRow::Local(i, name) if to == Stage::Saved && i < self.jobs.len() && self.open_name(i) == name => i,
            _ => return,
        };
        self.switch_to_job(index);
        if self.cur_job == index {
            self.save_library_job(Some(Stage::Saved));
        }
    }

    /// A single full-width hit target with the same layout for drafts,
    /// open records and jobs that haven't been loaded into the window.
    pub(crate) fn explorer_row(&self, ui: &mut egui::Ui, index: Option<usize>, entry: Option<&crate::library::Entry>, path: Option<&str>) -> Option<Act> {
        let active = index == Some(self.cur_job);
        let mut act = None;
        if let Some(crate::jobtree::TreeEdit::Job { index: i, text }) = &self.tree_edit
            && index == Some(*i)
        {
            let (t, changed, key) = crate::libtree::name_box(ui, text);
            return match key {
                Some(true) => Some(Act::CommitJob(*i, t)),
                Some(false) => Some(Act::CancelEdit),
                None => changed.then_some(Act::Typing(*i, t)),
            };
        }
        let (name, material, thickness, sheets, kind) = if let Some(i) = index {
            let j = &self.jobs[i];
            let (spec, result) = if active { (&self.spec, &self.result) } else { (&j.spec, &j.result) };
            let sheets = crate::nest::sheets_cut(&result.formats, result.sheets.len());
            let parts = if active { self.parts.len() } else { j.parts.len() };
            let kind = crate::engine::work_kind(parts, sheets, j.tube_parts.len());
            (self.open_name(i), spec.material, spec.thickness, sheets, Some(kind))
        } else {
            let e = entry?;
            (e.name.as_str(), e.material, e.thickness, e.count_b, e.work_kind())
        };
        let row = match entry {
            Some(e) => JobRow::Library(e.id),
            None => JobRow::Local(index?, name.to_string()),
        };
        let open = match index {
            Some(i) => Act::Open(i),
            None => Act::OpenLibrary(entry?.id),
        };
        let (dest, tip) = match self.job_stage {
            Stage::Wip => (Stage::Saved, "Save any edits to the Library and move this job to Saved"),
            Stage::Saved => (Stage::Wip, "Return this job to programming in the shared Library"),
        };
        // TU24: tube jobs have no sheet gauge. Show the mix of work in
        // either workspace, including before the job is opened.
        let mut detail = match kind {
            Some(label @ ("Tube" | "Empty" | "Sheet + Tube")) => label.to_owned(),
            Some("Sheet") if self.in_tube() => format!("Sheet  ·  {}", self.mat_thk(material, thickness)),
            _ => self.mat_thk(material, thickness),
        };
        if sheets > 0 {
            detail.push_str(&format!("  ·  {}", sheet_count(sheets)));
        }
        if let Some(p) = path.filter(|p| !p.is_empty()) {
            detail.push_str(&format!("  ·  {p}"));
        }
        if entry.is_none() && index.is_some_and(|i| self.jobs[i].file.is_some()) {
            detail.push_str("  ·  File");
        }
        let cut = entry.is_some_and(|e| self.libui.jobs.cut == Some(LibItem::Job(e.id)));
        let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::click_and_drag());
        let hot = r.hovered() || r.has_focus() || r.context_menu_opened();
        let p = ui.painter();
        if active || hot {
            p.rect_filled(rect, 5.0, if active { th().accent_soft } else { th().hover });
        }
        if active {
            p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(0.0, 5.0), Vec2::new(3.0, 28.0)), 2.0, th().accent);
        }
        let show_button = (active || ui.rect_contains_pointer(rect)) && rect.width() >= 142.0;
        let button_width = if dest == Stage::Saved { 72.0 } else { 60.0 };
        let mut text_rect = rect.shrink2(Vec2::new(8.0, 2.0));
        if show_button {
            text_rect.max.x -= button_width + 6.0;
        }
        let mut labels = ui.new_child(egui::UiBuilder::new().max_rect(text_rect).layout(egui::Layout::top_down(egui::Align::Min)));
        labels.spacing_mut().item_spacing.y = 0.0;
        // F35: the order heading already gives the common prefix. Leave
        // space for the material. Search, tooltips and edits use the full name.
        let parent = if let Some(e) = entry {
            let tree = &self.libui.jobs.tree;
            tree.get(tree.folder_of(e.id)).filter(|f| f.parent != crate::folders::TOP).map(|f| f.name.as_str())
        } else {
            index.map(|i| self.jobs[i].week.as_str()).filter(|w| w.contains(crate::jobtree::SUBFOLDER)).map(crate::jobtree::folder_label)
        };
        let short = parent.filter(|_| self.job_search.is_empty()).and_then(|folder| {
            // Library folder names replace slashes in an order number with dashes.
            let prefix = name.get(..folder.len())?;
            if prefix != folder && prefix.replace(['/', '\\'], "-") != folder {
                return None;
            }
            name[folder.len()..].strip_prefix(' ').filter(|s| !s.is_empty())
        }).unwrap_or(name);
        let label = if cut { format!("✂ {short}") } else { short.to_string() };
        let title = RichText::new(label).size(13.0).color(if active { th().accent_fg } else if cut { th().text_dim } else { th().text_strong });
        labels.add(egui::Label::new(if active { title.strong() } else { title }).truncate().show_tooltip_when_elided(false).selectable(false));
        labels.add(egui::Label::new(RichText::new(&detail).size(11.0).color(th().text_dim)).truncate().show_tooltip_when_elided(false).selectable(false));
        if r.clicked() {
            act = Some(open.clone());
        }
        if let Some(i) = index.filter(|_| r.double_clicked()) {
            act = Some(Act::EditJob(i));
        }
        if r.drag_started() {
            r.dnd_set_drag_payload(JobDrag { row: row.clone(), from: self.job_stage, name: name.into() });
        }
        if show_button {
            let at = Rect::from_center_size(Pos2::new(rect.right() - 6.0 - button_width * 0.5, rect.center().y), Vec2::new(button_width, 24.0));
            let b = match dest {
                Stage::Saved => job_button("To Saved"),
                Stage::Wip => job_button("To WIP"),
            };
            if ui.place(at, b).on_hover_text(tip).clicked() {
                act = Some(Act::Move(row.clone(), dest));
            }
        }
        if (active && self.reveal_job) || entry.is_some_and(|e| Some(e.id) == self.libui.jobs.focus) {
            r.scroll_to_me(None);
        }
        r.on_hover_ui(|ui| {
            if let Some(i) = index {
                ui.label(self.job_tip(i));
            } else {
                ui.strong(name);
                ui.label(detail);
            }
            if let Some(e) = entry {
                ui.label(format!("{}  ·  {}", crate::library::auto_ref(Kind::Job, e.id), e.saved_note(&self.clock)));
            }
            ui.label(format!("Drag to {} or right-click for actions.", dest.label()));
        }).context_menu(|ui| {
            design::menu_header(ui, name);
            menu_pick(action_button(ui, "Open", Icon::Folder).clicked(), ui, &mut act, || open);
            let move_to = match dest {
                Stage::Saved => action_button(ui, "Move to Saved", Icon::LibrarySave),
                Stage::Wip => action_button(ui, "Move to WIP", Icon::Undo),
            };
            menu_pick(move_to.on_hover_text(tip).clicked(), ui, &mut act, || Act::Move(row.clone(), dest));
            if let Some(i) = index {
                if !self.in_tube() && kind != Some("Tube") {
                    menu_pick(action_button(ui, "Add nesting (new sheet)", Icon::New).on_hover_text("Open Sheet nests on a new empty sheet").clicked(), ui, &mut act, || Act::AddNesting(i));
                }
                if self.job_record(i).is_none() {
                    menu_pick(action_button(ui, "Save in WIP", Icon::LibrarySave).on_hover_text("Keep this work in progress in the shared Library").clicked(), ui, &mut act, || Act::SaveToLib(i, Some(Stage::Wip)));
                } else {
                    menu_pick(action_button(ui, "Save to library", Icon::LibrarySave).on_hover_text("Update this job without moving it").clicked(), ui, &mut act, || Act::SaveToLib(i, None));
                }
                ui.separator();
                menu_pick(action_button(ui, "Copy", Icon::Copy).clicked(), ui, &mut act, || Act::CopyJob(i));
                menu_pick(action_button(ui, "Change name", Icon::EditText).clicked(), ui, &mut act, || Act::EditJob(i));
                if self.job_record(i).is_some() {
                    menu_pick(action_button(ui, "Close", Icon::Close).on_hover_text("Close here and leave the Library record in its current stage").clicked(), ui, &mut act, || Act::CloseJob(i));
                    menu_pick(action_button(ui, "Discard changes…", Icon::Remove).on_hover_text("Close without saving edits. The Library record stays in place.").clicked(), ui, &mut act, || Act::DeleteJob(i));
                } else {
                    menu_pick(action_button(ui, "Delete…", Icon::Remove).clicked(), ui, &mut act, || Act::DeleteJob(i));
                }
            }
            if let Some(e) = entry {
                menu_pick(action_button(ui, "Cut", Icon::Cut).on_hover_text("Paste into another Library folder").clicked(), ui, &mut act, || Act::Cut(e.id));
            }
        });
        if let Some(note) = entry.and_then(|e| self.in_use_note(e.id)) {
            crate::inuseui::in_use_chip(ui, &note);
        }
        act
    }

    fn open_jobs_rows(&self, ui: &mut egui::Ui, week: &str, cx: &TreeCx, act: &mut Option<Act>) {
        for &i in cx.local {
            if self.jobs[i].week == week {
                if let Some(a) = self.explorer_row(ui, Some(i), None, None) {
                    *act = Some(a);
                }
            }
        }
    }

    /// The two counts are also search results and drop targets. They stay
    /// in reach even when a long job list scrolls.
    fn job_tabs(&mut self, ui: &mut egui::Ui, list: &JobList, act: &mut Option<Act>) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let width = (ui.available_width() - 4.0) * 0.5;
            for (stage, r) in [
                (Stage::Wip, job_tab(ui, "WIP", list.wip, width, self.job_stage == Stage::Wip)
                    .on_hover_text("Work in progress on this PC and jobs returned to programming in the Library")),
                (Stage::Saved, job_tab(ui, "Saved", list.saved, width, self.job_stage == Stage::Saved)
                    .on_hover_text("Jobs filed in the Library. Open one to inspect it or move it back to WIP.")),
            ] {
                if r.clicked() {
                    self.job_stage = stage;
                    self.tree_edit = None;
                }
                if let Some(d) = r.dnd_release_payload::<JobDrag>() && d.from != stage {
                    *act = Some(Act::Move(d.row.clone(), stage));
                }
            }
        });
        if let Some(d) = egui::DragAndDrop::payload::<JobDrag>(ui.ctx()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if let Some(pos) = ui.ctx().pointer_hover_pos() {
                let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("drag_job")));
                let label = painter.layout_no_wrap(d.name.clone(), FontId::proportional(13.0), th().accent_fg);
                let at = pos + Vec2::splat(16.0);
                painter.rect_filled(Rect::from_min_size(at, label.size()).expand(4.0), 4.0, th().accent_soft);
                painter.galley(at, label, th().accent_fg);
            }
        }
    }

    pub fn job_tree_body(&mut self, ui: &mut egui::Ui) {
        if !self.libui.loaded {
            self.lib_refresh();
        }
        let mut act = None;
        let height = ui.available_height();
        if height < 190.0 {
            ui.spacing_mut().item_spacing.y = 2.0;
        } else {
            ui.add_space(5.0);
        }
        if self.reveal_job {
            self.job_stage = match self.job_lib_id.filter(|&id| self.libui.error.is_none() && self.libui.entries.iter().any(|e| e.kind == Kind::Job && e.id == id)) {
                Some(id) => {
                    self.reveal_library_job(id);
                    Stage::of(&self.libui.jobs.tree, id)
                }
                None => Stage::Wip,
            };
        }
        let list = JobList::new(self);
        let controls = |app: &mut App, ui: &mut egui::Ui, act: &mut Option<Act>| {
            app.job_tabs(ui, &list, act);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let width = ui.available_width() - 61.0;
                design::search(ui, &mut app.job_search, "Find job or folder…", width);
                if ui.add_sized([56.0, 30.0], job_button("+ New")).on_hover_text("New job in WIP").clicked() {
                    *act = Some(Act::NewJob(String::new()));
                }
            });
        };
        // In a manually shortened pane keep even the search and tabs
        // reachable by scrolling. Normally they remain pinned.
        let pinned = height >= 116.0;
        if pinned { controls(self, ui, &mut act); }
        let out = egui::ScrollArea::vertical().id_salt(("job_stage", self.job_stage.label(), pinned))
            .min_scrolled_height(1.0).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if !pinned { controls(self, ui, &mut act); }
            if self.job_stage == Stage::Wip {
                self.local_jobs(ui, &list, &mut act);
            }
            self.library_job_tree(ui, &list, &mut act);
            if self.job_stage == Stage::Saved && !self.in_tube() {
                self.db_job_tree(ui);
            }
            ui.add_space(4.0);
        });
        crate::ui_parts::fade_if_more(ui, &out);
        self.reveal_job = false;
        self.libui.jobs.focus = None;
        self.job_action(ui, act);
    }

    fn local_jobs(&mut self, ui: &mut egui::Ui, list: &JobList, act: &mut Option<Act>) {
        let edit = self.tree_edit.clone();
        let mut weeks = Vec::new();
        for week in list.local.iter().map(|&i| &self.jobs[i].week).chain(self.job_folders.iter().filter(|_| list.needle.is_empty())) {
            if !weeks.contains(week) {
                weeks.push(week.clone());
            }
        }
        let mut tops: Vec<(String, Vec<String>)> = vec![];
        for w in &weeks {
            let top = crate::jobtree::folder_parent(w).unwrap_or(w).to_string();
            let k = tops.iter().position(|t| t.0 == top).unwrap_or_else(|| {
                tops.push((top.clone(), vec![]));
                tops.len() - 1
            });
            if &top != w {
                tops[k].1.push(w.clone());
            }
        }
        let cx = TreeCx { local: &list.local, edit: &edit, searching: !list.needle.is_empty() };
        let label = "On this PC";
        if !list.local.is_empty() || list.wip == 0 || !weeks.is_empty() {
            let r = ui.add(egui::Label::new(RichText::new(label).size(11.0).strong().color(th().text_dim)).sense(Sense::click()));
            r.on_hover_text("New jobs and open files. Move to Saved to keep a job in the Library. Right-click for a new job or folder.").context_menu(|ui| {
                design::menu_header(ui, "On this PC");
                menu_pick(action_button(ui, "New job", Icon::New).clicked(), ui, act, || Act::NewJob(String::new()));
                menu_pick(action_button(ui, "New folder", Icon::Folder).clicked(), ui, act, || Act::NewFolder);
            });
        }
        if list.wip == 0 {
            let empty = if list.needle.is_empty() { "No work in progress. Start a job or move one back from Saved." } else { "No matching work in progress." };
            ui.label(RichText::new(empty).color(th().text_dim));
        }
        for (top, kids) in tops.iter().filter(|t| !t.0.is_empty()) {
            self.open_jobs_folder(ui, top, kids, &cx, act);
        }
        self.open_jobs_rows(ui, "", &cx, act);
    }

    fn job_action(&mut self, ui: &mut egui::Ui, act: Option<Act>) {
        match act {
            // A library job someone else has in use asks first (CU8).
            Some(Act::Open(i)) => self.switch_to_job(i),
            Some(Act::OpenFile(p)) => {
                self.job_search.clear();
                self.open_job_file(&p);
            }
            Some(Act::Move(row, dest)) => self.move_job(row, dest),
            Some(Act::SaveFolder(week)) => {
                let inside = format!("{week}{}", crate::jobtree::SUBFOLDER);
                let drafts = self.jobs.iter().enumerate()
                    .filter(|(i, j)| self.job_record(*i).is_none() && (j.week == week || j.week.starts_with(&inside)))
                    .map(|(i, _)| (i, self.open_name(i).to_owned())).collect();
                self.pending_job_move = Some(FolderMove::Local { week, drafts });
            }
            Some(Act::MoveFolder(folder, dest)) => {
                let ids = dest.in_folder(&self.libui.jobs.tree, &self.libui.entries, folder);
                self.pending_job_move = Some(FolderMove::Library { folder, dest, ids });
            }
            Some(Act::OpenLibrary(id)) => self.open_library_job(id),
            Some(Act::Cut(id)) => self.lib_cut(Kind::Job, LibItem::Job(id)),
            Some(Act::Typing(index, text)) => self.tree_edit = Some(crate::jobtree::TreeEdit::Job { index, text }),
            Some(Act::NewJob(w)) => self.new_job_in_week(w),
            Some(Act::NewFolder) => {
                self.job_search.clear();
                self.new_folder();
            }
            Some(Act::EditFolder(f)) => self.tree_edit = Some(crate::jobtree::TreeEdit::Folder { text: crate::jobtree::folder_label(&f).to_string(), old: f }),
            Some(Act::DeleteFolder(f)) => self.delete_folder(&f),
            Some(Act::EditJob(i)) => {
                let n = if i == self.cur_job { self.job_name.clone() } else { self.jobs[i].name.clone() };
                self.tree_edit = Some(crate::jobtree::TreeEdit::Job { index: i, text: n });
            }
            Some(Act::AddNesting(i)) => self.add_nesting_to_job(i),
            Some(Act::CopyJob(i)) => {
                self.open_job(i);
                self.copy_job();
            }
            Some(Act::DeleteJob(i)) => self.confirm_delete_job = Some(i),
            Some(Act::CloseJob(i)) => self.close_job(i),
            Some(Act::SaveToLib(i, stage)) => {
                self.switch_to_job(i);
                if self.cur_job == i {
                    self.save_library_job(stage);
                }
            }
            Some(Act::CommitFolder(old, t)) => {
                if self.rename_folder(&old, &t) {
                    self.tree_edit = None;
                }
            }
            Some(Act::CommitJob(i, t)) => {
                if self.rename_job(i, &t) {
                    self.tree_edit = None;
                }
            }
            Some(Act::CancelEdit) => self.tree_edit = None,
            None => {}
        }
        self.confirm_folder_move(ui.ctx());
        // Delete a job: asked first, as the original does.
        if let Some(i) = self.confirm_delete_job {
            let Some(_) = self.jobs.get(i) else {
                self.confirm_delete_job = None;
                return;
            };
            let linked = self.job_record(i).is_some();
            let title = if linked { "Discard unsaved changes?" } else { "Delete this job?" };
            let message = if linked {
                "Close this job and lose its unsaved edits. The shared Library record stays in place."
            } else {
                "This removes the job from this PC’s work in progress, including all sheet parts, nests and tube parts."
            };
            let answer = design::removal(ui.ctx(), "confirm_job_removal", title, &self.open_name(i), "", message, |ui| {
                if linked { design::danger(ui, "Discard changes") } else { design::danger(ui, "Delete job") }
            });
            if answer == Some(true) { self.delete_job(i); }
            if answer.is_some() { self.confirm_delete_job = None; }
        }
    }

    fn confirm_folder_move(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending_job_move.take() else { return };
        let (path, dest, names) = match &pending {
            FolderMove::Local { week, drafts } => (week.clone(), Stage::Saved, drafts.iter().map(|(_, s)| s.as_str()).collect::<Vec<_>>()),
            FolderMove::Library { folder, dest, ids } => {
                let names = self.libui.entries.iter().filter(|e| e.kind == Kind::Job && ids.binary_search(&e.id).is_ok()).map(|e| e.name.as_str()).collect();
                (self.libui.jobs.tree.path(*folder), *dest, names)
            }
        };
        let mut confirm = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::unique("move_jobs")).show(ctx, |ui| {
            design::window_body(ui);
            ui.set_width((ctx.content_rect().width() - 72.0).clamp(250.0, 464.0));
            ui.label(design::heading(ui, format!("Move {} to {}?", crate::folders::noun(Kind::Job, names.len()), dest.label()), 18.0));
            ui.label(design::secondary(path));
            let many = names.len();
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() * 0.35).min(260.0)).show(ui, |ui| {
                design::inset(ui, "", |ui| {
                    for name in names { ui.add(egui::Label::new(name).wrap()); }
                });
            });
            if matches!(pending, FolderMove::Local { .. }) {
                design::message(ui, Tone::Warning, "Each job saves to the Library and books stock. If a save needs attention, earlier saves stand and the remaining jobs stay in WIP.");
            } else {
                design::message(ui, Tone::Info, "The stage changes on every PC sharing the Library. Folders and sheet bookings stay the same.");
            }
            design::actions(ui, |ui| {
                confirm = design::primary(ui, "Move jobs", many > 0).clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if confirm {
            self.move_folder_jobs(pending);
        } else if !cancel && !modal.should_close() {
            self.pending_job_move = Some(pending);
        }
    }

    fn move_folder_jobs(&mut self, pending: FolderMove) {
        match pending {
            FolderMove::Local { drafts, .. } => {
                let count = drafts.len();
                for (done, (i, name)) in drafts.into_iter().enumerate() {
                    if i >= self.jobs.len() || self.job_record(i).is_some() || self.open_name(i) != name {
                        self.status = format!("Moved {done} of {count}. The list changed. Choose the remaining jobs again.");
                        return;
                    }
                    self.move_job(JobRow::Local(i, name), Stage::Saved);
                    if self.job_record(i).is_none() {
                        self.status = format!("Moved {done} of {count}. {}", self.status);
                        return;
                    }
                }
                self.status = format!("Moved {} to Saved in the Library.", crate::folders::noun(Kind::Job, count));
            }
            FolderMove::Library { folder, dest, ids } => {
                let Some(&first) = ids.first() else { return };
                if dest == Stage::Saved {
                    for i in 0..self.jobs.len() {
                        if self.job_record(i).is_some_and(|id| ids.binary_search(&id).is_ok()) && self.library_edits(i) {
                            self.status = format!("Save {} to the Library first or move it individually. Nothing moved.", self.open_name(i));
                            return;
                        }
                    }
                }
                if let Some(message) = self.lib_change(Kind::Job, |t, es| dest.assign_folder(t, es, folder, &ids)) {
                    self.status = message;
                    self.job_stage = dest;
                    self.job_search.clear();
                    self.reveal_library_job(self.job_lib_id.filter(|id| ids.contains(id)).unwrap_or(first));
                }
            }
        }
    }

    /// The connection's jobs (Expert's Job Explorer folders) below the local
    /// ones: loaded in the background, or a Connect row when it can't sign in
    /// by itself yet.
    fn db_job_tree(&mut self, ui: &mut egui::Ui) {
        let Some(conn) = self.cfg.conn().cloned() else { return };
        if conn.server.is_empty() {
            return;
        }
        ui.add_space(6.0);
        let loading = self.dbb.pending.is_some();
        let failed = self.dbb.status.starts_with('✖');
        let mut connect = false;
        let mut show: Option<String> = None;
        let title = format!("{} database", conn.database);
        let needle = self.job_search.to_lowercase();
        if self.dbb.jobs.rows.is_empty() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&title).color(th().text_dim)).on_hover_text(format!("The jobs in {} on {}", conn.database, conn.server));
                if loading {
                    ui.spinner();
                } else {
                    connect |= ui.small_button("Connect").on_hover_text(format!("Sign in to {} on {} and list its jobs here", conn.database, conn.server)).clicked();
                    if failed {
                        ui.label(RichText::new("⚠").color(th().warn_fg)).on_hover_text(format!("{}\n{}", self.dbb.status.trim_start_matches("✖ "), dbquery_advice(&self.dbb.status)));
                    }
                }
            });
            if connect {
                if self.db_ready() {
                    self.db_open_now();
                } else {
                    self.open_db_browser();
                }
            }
            return;
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let server_tip = format!("The jobs in {} on {}", conn.database, conn.server);
            egui::CollapsingHeader::new(RichText::new(title).strong()).id_salt("db_jobs_root").default_open(true).show(ui, |ui| {
                let t = &self.dbb.jobs;
                let row = |ui: &mut egui::Ui, k: usize, show: &mut Option<String>| {
                    let r = &t.rows[k];
                    let job = r.first().cloned().unwrap_or_default();
                    let name = r.get(1).cloned().unwrap_or_default();
                    ui.horizontal(|ui| {
                        let label = if name.is_empty() || name == job { job.clone() } else { format!("{job} {name}") };
                        if ui.selectable_label(false, crate::dbquery::cell(&label)).on_hover_text("Open in the Database window").clicked() {
                            *show = Some(job.clone());
                        }
                        ui.label(RichText::new(format!("{} nst", r.get(4).map_or("0", |s| s))).size(11.0).color(th().text_dim));
                    });
                };
                if !needle.is_empty() {
                    let (fs, js) = crate::dbquery::search(&self.dbb.tree, t, &needle);
                    for &k in &fs {
                        folder(ui, &self.dbb.tree, k, &row, &mut show, true);
                    }
                    for &k in js.iter().take(crate::dbquery::SEARCH_MAX) {
                        row(ui, k, &mut show);
                    }
                    if js.len() > crate::dbquery::SEARCH_MAX {
                        ui.label(RichText::new(format!("{} more — type more to narrow it down", js.len() - crate::dbquery::SEARCH_MAX)).size(11.0).color(th().text_dim));
                    }
                    if fs.is_empty() && js.is_empty() {
                        ui.label(RichText::new("No folder or job matches.").size(11.0).color(th().text_dim));
                    }
                    return;
                }
                fn folder(ui: &mut egui::Ui, tree: &crate::dbquery::JobTree, k: usize, row: &dyn Fn(&mut egui::Ui, usize, &mut Option<String>), show: &mut Option<String>, found: bool) {
                    let f = &tree.folders[k];
                    egui::CollapsingHeader::new(f.name.as_str()).id_salt(("dbjf", &f.id, found)).default_open(found).show(ui, |ui| {
                        for &c in &f.children {
                            folder(ui, tree, c, row, show, false);
                        }
                        for &j in f.jobs.iter().take(crate::dbquery::FOLDER_MAX) {
                            row(ui, j, show);
                        }
                        if f.jobs.len() > crate::dbquery::FOLDER_MAX {
                            ui.label(RichText::new(format!("{} more — search to find them", f.jobs.len() - crate::dbquery::FOLDER_MAX)).size(11.0).color(th().text_dim));
                        }
                    });
                }
                let tree = &self.dbb.tree;
                for &k in &tree.roots {
                    folder(ui, tree, k, &row, &mut show, false);
                }
                for &j in &tree.loose {
                    row(ui, j, &mut show);
                }
            })
            .header_response
            .on_hover_text(server_tip);
        });
        if let Some(job) = show {
            self.db_show_job(job);
        }
    }

    /// UX10: the first choice should explain what can be made here. At
    /// large interface sizes keep every route on screen and move the
    /// explanations to the same controls' hover cards.
    fn start_job_panel(&mut self, ui: &mut egui::Ui) {
        let tube = self.in_tube();
        let size = ui.available_size();
        let wide = size.x >= 414.0 && size.y >= if tube { 239.0 } else { 304.0 };
        let height = if wide { if tube { 220.0 } else { 282.0 } } else if tube { 150.0 } else { 177.0 };
        let width = (size.x - 24.0).clamp(180.0, if wide { 470.0 } else { 372.0 });
        egui::ScrollArea::vertical().id_salt("empty_job").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(((size.y - height) * 0.42).max(5.0));
            ui.vertical_centered(|ui| {
                ui.allocate_ui_with_layout(Vec2::new(width, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    design::surface().show(ui, |ui| {
                        ui.set_width((width - 26.0).max(1.0));
                        ui.horizontal(|ui| {
                            let mark = if tube { Mark::Tube } else { Mark::Sheet };
                            let rect = ui.allocate_space(Vec2::splat(24.0)).1;
                            mark.paint(ui.painter(), rect, th().accent_fg, th().accent_fg);
                            ui.label(design::heading(ui, "What are you making?", if wide { 19.0 } else { 16.0 }));
                        });
                        ui.label(design::secondary("This job can hold both sheet and tube parts."));
                        ui.add_space(if wide { 8.0 } else { 2.0 });
                        let start_option = |ui: &mut egui::Ui, label: &str, help: &str, primary: bool| {
                            if wide {
                                design::choice(ui, label, help, if primary { Tone::Info } else { Tone::Neutral })
                            } else if primary {
                                design::primary(ui, label, true).on_hover_text(help)
                            } else {
                                ui.button(label).on_hover_text(help)
                            }
                        };
                        if tube {
                            if start_option(ui, "New tube part", "Choose a section and length, then add cuts and features.", true).clicked() {
                                self.open_tube(None);
                            }
                            if start_option(ui, "Switch to 2D cutting", "Import flat drawings or add a sheet part to this job.", false).clicked() {
                                self.switch_workspace(Workspace::Cutting2D);
                            }
                        } else {
                            if start_option(ui, "Import drawings", "Review drawing files, layers and quantities before adding parts.", true).clicked() {
                                self.import_dialog();
                            }
                            let add = start_option(ui, "Add sheet part", "Start with a standard shape or a product from the Library.", false);
                            add_part_menu(self, &add);
                            if start_option(ui, "New tube part", "Switch to Tube and start with a section and length.", false).clicked() {
                                self.switch_workspace(Workspace::Tube);
                                self.open_tube(None);
                            }
                        }
                    });
                });
            });
        });
    }

    pub fn job_summary_body(&mut self, ui: &mut egui::Ui) {
        if self.in_tube() {
            let w = self.job_work();
            egui::Frame::new().inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.label(design::heading(ui, &self.job_name, 15.0));
                ui.label(part_count(w.tube_parts, w.tube_pieces));
                if let Some(p) = self.tube_parts().get(self.shown_tube().unwrap_or(0)) {
                    ui.separator();
                    ui.label(design::heading(ui, &p.name, 14.0));
                    ui.label(format!("{} · {} mm", p.section.shape.name(), p.section.label()));
                    ui.label(format!("{} mm long · {}", tube::fmt(p.length), design::count(p.qty, "pc")));
                }
                ui.separator();
                ui.label(design::secondary("Create a part program for one design, or open Bars to lay out the full order."));
                design::message(ui, Tone::Info, "Programs are for offline review only.");
            });
            return;
        }
        let need = crate::engine::ordered_pieces(&self.parts);
        let sheets = self.sheets_cut();
        let parts_area = self.parts_area_cut();
        let util = if sheets > 0 { parts_area / self.total_sheet_area().max(1.0) * 100.0 } else { 0.0 };
        let secs = self.job_seconds();
        egui::Frame::new().inner_margin(egui::Margin::symmetric(7, 5)).show(ui, |ui| {
            ui.add(egui::Label::new(design::heading(ui, &self.job_name, 15.0)).wrap());
            let placed = self.total_placed();
            ui.horizontal_wrapped(|ui| {
                let check = self.stale || (0..self.result.sheets.len()).any(|i| self.sheet_needs_attention(i));
                let state = if need > 0 && placed as u64 >= need && !check { Tone::Good } else { Tone::Neutral };
                let label = if need == 0 && placed == 0 { "No sheet parts ordered".to_owned() } else { format!("{placed} of {need} placed") };
                design::badge(ui, state, &label);
                if check && sheets > 0 { design::badge(ui, Tone::Warning, "Check nests"); }
            });
            ui.separator();
            // Values that don't fit wrap onto a second line rather than being
            // cut off: a job or part number cut short could pass for another one.
            let label_w = ["Material", "Sheet", "Products", "Sheets", "Usage", "Cut time", "Changed"]
                .iter()
                .map(|k| ui.painter().layout_no_wrap(k.to_string(), egui::TextStyle::Body.resolve(ui.style()), th().text_dim).size().x)
                .fold(0.0, f32::max);
            let value_w = (ui.available_width() - label_w - 12.0).max(60.0);
            egui::Grid::new("job_sum").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                let row = |ui: &mut egui::Ui, k: &str, v: String| {
                    crate::widgets::grid_row(ui, design::secondary(k), |ui| ui.scope(|ui| {
                        ui.set_max_width(value_w);
                        ui.add(egui::Label::new(design::heading(ui, &v, 13.0)).wrap());
                    }));
                };
                // GS16: the gas beside the material and thickness.
                row(ui, "Material", format!("{} · {} · {}", crate::engine::material::name_or(self.spec.material, "?"), self.unit().thickness(self.spec.thickness), crate::engine::job_gas(&self.spec, &self.blm).shown()));
                row(ui, "Sheet", self.unit().size(self.spec.w, self.spec.h, 0));
                if !self.parts.is_empty() {
                    row(ui, "Products", part_count(self.parts.len(), need));
                }
                if sheets > 0 {
                    row(ui, "Sheets", format!("{sheets}"));
                    row(ui, "Usage", format!("{util:.1} %"));
                    let s = secs.round() as u64;
                    row(ui, "Cut time", format!("{} min {:02} s", s / 60, s % 60));
                }
                if self.cam_changed.is_some() {
                    row(ui, "Changed", crate::jobtree::cam_date_label(self.cam_changed, &self.clock));
                }
            });
        });
    }

    fn product_list(&mut self, ui: &mut egui::Ui) {
        let compact = ui.available_width() < 1040.0;
        let picks = self.picked_products();
        let machine = self.machine_name();
        let material = crate::engine::material::name_or(self.spec.material, "?");
        let thk = self.unit().thickness(self.spec.thickness);
        let stock = format!("{machine}  ·  {material} {thk}");
        design::strip(ui, "Sheet parts", |ui| {
            if picks.len() > 1 { design::badge(ui, Tone::Info, &format!("{} selected", picks.len())); }
            if !self.parts.is_empty() {
                let help = "Double-click to edit   ·   Ctrl or Shift to select several";
                if compact {
                    ui.add(egui::Label::new(design::secondary(&stock)).truncate().show_tooltip_when_elided(false)).on_hover_text(format!("{stock}\n{help}"));
                } else {
                    ui.label(design::secondary(help));
                }
            }
        });
        if self.parts.is_empty() {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No sheet parts in this job.").color(th().text_dim));
                let r = design::primary(ui, "+ Add product", true);
                add_part_menu(self, &r);
            });
            return;
        }
        // PL1, PL2: a click anywhere on a row picks it (Ctrl or Shift for
        // several), a double-click opens it, a right-click opens its menu.
        let mut click: Option<(usize, egui::Modifiers)> = None;
        let mut act = None;
        let shot_menu = self.prod_picks.shot_menu;
        let mut columns = vec![
            column("", if compact { 59.0 } else { 78.0 }), column("Reference", 102.0).grow(1.2),
            column(if compact { "Qty" } else { "Quantity" }, if compact { 61.0 } else { 75.0 }).number(),
            column("Nested", 65.0).number().hint("Copies already placed, including repeated sheets."),
            column(if compact { "Pending" } else { "Pending quantity" }, if compact { 69.0 } else { 117.0 }).number()
                .hint("Copies still needed to fill the order."),
        ];
        if !compact {
            columns.extend([
                column("Technology", 181.0).grow(1.2), column("Machine", 92.0).grow(0.8),
                column("Material", 88.0).grow(0.8), column("Thickness", 78.0).number(),
                column("Labor ticket", 87.0).number(), column("Priority", 61.0).number(),
            ]);
        }
        let height = if compact { 54.0 } else { 38.0 };
        design::table("products", columns, height).show(ui, self.parts.len(), self.sel_part, |ui, i, mut cells| {
            let t = th();
            let p = &self.parts[i];
            let picked = picks.binary_search(&i).is_ok();
            let nested = self.placed_of(i) as u64;
            let pending = u64::from(p.qty).saturating_sub(nested);
            let tech = if p.tech.is_some() { cut_settings(p) } else { "Automatic".to_string() };
            let ticket = (101 + i).to_string();
            let detail = format!("{} · {} · {nested} nested · {pending} pending\n{tech}\n{stock}\nLabor ticket {ticket} · Priority 0", p.name, design::count(p.qty, "pc"));
            // Name the product so an open context menu cannot move to
            // another drawing when an external edit changes a row.
            let row = ui.interact(cells.rect, ui.scope_id().with(("product_row", i, &p.name)), Sense::click());
            row.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, picked, &detail));
            design::table_row(ui, &row, picked, i % 2 == 0);
            let thumb = cells.cell(0);
            let (check, picture) = thumb.split_left_right_at_x(thumb.left() + 16.0);
            if picked { Mark::Check.paint(ui.painter(), check, t.accent_fg, t.accent_fg); }
            part_thumb(ui.painter(), p, picture.shrink(2.0), 0.5, t.card);
            if compact { cells.y = cells.rect.top() + 15.0; }
            let font = FontId::proportional(13.0);
            cells.text(ui, 1, &p.name, design::weight(ui, 13.5), t.text_strong);
            cells.text(ui, 2, &p.qty.to_string(), font.clone(), t.text);
            cells.text(ui, 3, &nested.to_string(), font.clone(), t.text);
            if pending == 0 { cells.text(ui, 4, "0", font.clone(), t.text_dim); }
            else { cells.badge(ui, 4, &pending.to_string(), Tone::Warning); }
            let ink = if p.tech.is_some() { t.accent_fg } else { t.text_dim };
            if compact {
                let y = cells.rect.bottom() - 13.0;
                let meta = format!("Ticket {ticket}  ·  Priority 0");
                let face = FontId::proportional(12.0);
                let right = ui.painter().text(Pos2::new(cells.rect.right() - 6.0, y), Align2::RIGHT_CENTER, meta, face.clone(), t.text_dim);
                design::row_label(ui, Pos2::new(cells.cell(1).left(), y), right.left() - 10.0, &tech, face, ink);
            } else {
                if p.tech.is_some() { cells.badge(ui, 5, &tech, Tone::Info); }
                else { cells.text(ui, 5, &tech, font.clone(), ink); }
                for (k, text) in [machine.as_str(), &material, &thk, &ticket, "0"].into_iter().enumerate() {
                    cells.text(ui, k + 6, text, font.clone(), t.text);
                }
            }
            let row = row.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("{detail}\nDouble-click to edit · Ctrl or Shift to select several · Right-click for actions"));
            if row.clicked() {
                click = Some((i, ui.input(|x| x.modifiers)));
            }
            if row.double_clicked() {
                act = Some(ProductAct::Open(i));
            }
            // A right-click on a row that isn't picked picks it alone.
            if row.secondary_clicked() && !picked {
                click = Some((i, egui::Modifiers::NONE));
            }
            let on = if picked { &picks[..] } else { std::slice::from_ref(&i) };
            let menu = egui::Popup::context_menu(&row);
            let menu = if shot_menu == Some(i) { menu.at_position(row.rect.center()).open_memory(Some(egui::SetOpenCommand::Bool(true))) } else { menu };
            menu.show(|ui| product_menu(ui, i, on, &mut act));
        });
        if let Some((i, m)) = click {
            self.pick_product(i, m);
        }
        match act {
            // Double-clicking a product opens it on its own to apply technology,
            // like the original's drawing module (O1).
            Some(ProductAct::Open(i)) => {
                // The status line is about the product again, as after a double-click.
                self.jobs_pick_sheet = false;
                self.open_part(i);
            }
            Some(ProductAct::Delete(rows)) => self.remove_parts(&rows),
            None => {}
        }
    }

    /// A click on Product List row `i` (PL2): a plain click picks it alone,
    /// Ctrl+click adds it to the picked rows or takes it off, Shift+click
    /// picks every row from the last one clicked without Shift to this one.
    pub fn pick_product(&mut self, i: usize, m: egui::Modifiers) {
        let n = self.parts.len();
        if i >= n {
            return;
        }
        let mut rows: std::collections::BTreeSet<usize> = self.picked_products().into_iter().collect();
        let still = self.sel_part.is_some_and(|s| self.prod_picks.is_for(n, s));
        let mut anchor = if still && self.prod_picks.anchor < n { self.prod_picks.anchor } else { self.sel_part.filter(|&s| s < n).unwrap_or(i) };
        let mut focus = Some(i);
        if m.shift {
            rows = (anchor.min(i)..=anchor.max(i)).collect();
        } else if m.command {
            if rows.remove(&i) {
                // The selected product moves to the nearest row still picked.
                focus = rows.range(..i).next_back().or(rows.iter().next()).copied();
            } else {
                rows.insert(i);
            }
            anchor = i;
        } else {
            rows = std::collections::BTreeSet::from([i]);
            anchor = i;
        }
        self.sel_part = focus;
        self.prod_picks = ProductPicks { rows, anchor, count: n, sel: focus, shot_menu: self.prod_picks.shot_menu };
        self.jobs_pick_sheet = false;
    }

    fn sheet_area(&mut self, ui: &mut egui::Ui) {
        let n = self.sheets_cut();
        let rows = self.sheet_groups();
        let title = if ui.available_width() < 505.0 { "" } else { "Sheet nests" };
        design::strip(ui, title, |ui| {
            use crate::controls::view_button;
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.spacing_mut().button_padding.x = 6.0;
            ui.label(design::secondary(format!("{}  ·  {}", design::count(rows.len(), "layout"), sheet_count(n))));
            if view_button(ui, "List", Mark::List, self.sheet_tab == SheetTab::List).on_hover_text("Compare usage, sizes and quantities").clicked() {
                self.sheet_tab = SheetTab::List;
            }
            if view_button(ui, "Tiles", Mark::Tiles, self.sheet_tab == SheetTab::View).on_hover_text("Compare sheet layouts").clicked() {
                self.sheet_tab = SheetTab::View;
            }
            if self.cur_sheet < self.result.sheets.len() {
                if ui.button("Open layout").on_hover_text(format!("Open sheet {} on the nesting screen", self.cur_sheet + 1)).clicked() {
                    self.apply_sheet_pick(Some(self.cur_sheet), true);
                }
                if ui.available_rect_before_wrap().width() > 249.0 {
                    ui.label(design::secondary("Double-click a sheet to open its layout."));
                }
            }
        });
        if n == 0 {
            ui.add_space(16.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Not nested yet.").color(th().text_dim));
                if design::primary(ui, "Nest all", true).clicked() {
                    self.run_nesting();
                }
            });
            return;
        }
        match self.sheet_tab {
            SheetTab::View => self.sheet_thumbs(ui, &rows),
            SheetTab::List => self.sheet_table(ui, &rows),
        }
    }

    /// UX10: mirror the open sheet's overlap warning and flag parts
    /// outside any preview. Full machining checks stay with verification.
    fn sheet_needs_attention(&self, i: usize) -> bool {
        let Some(sheet) = self.result.sheets.get(i) else { return false };
        let spec = self.sheet_spec(i);
        (i == self.cur_sheet && !self.overlaps.is_empty()) || sheet.iter().any(|p| !spec.fits(p))
    }

    fn sheet_thumbs(&mut self, ui: &mut egui::Ui, rows: &[(usize, usize)]) {
        let mut pick = None;
        let mut open = false;
        let height = (ui.available_height() - 16.0).clamp(92.0, 136.0);
        let out = egui::ScrollArea::vertical().id_salt("sheet_thumbs").min_scrolled_height(1.0).auto_shrink([false, false]).show(ui, |ui| {
            let cols = ((ui.available_width() - 8.0) / 212.0).floor() as usize;
            let reveal = design::reveal_selection(ui, (self.cur_job, self.cur_sheet, rows.len(), cols));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_space(8.0);
                ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                for &(i, copies) in rows {
                    let sheet = &self.result.sheets[i];
                    let (slot, resp) = ui.allocate_exact_size(Vec2::new(200.0, height), Sense::click());
                    if reveal && self.cur_sheet == i { design::reveal_row(ui, &resp); }
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, self.cur_sheet == i,
                        format!("Sheet {} · {} · {}", i + 1, design::count(sheet.len(), "part"), sheet_count(copies))));
                    let hover = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
                    let card = slot.translate(Vec2::new(0.0, -2.0 * hover));
                    // A card scrolled out of view draws nothing (its shadow
                    // reaches at most a few points past the slot).
                    if ui.is_rect_visible(slot.expand(8.0)) {
                        let p = ui.painter();
                        p.rect_filled(card.translate(Vec2::new(0.0, 2.0 + 2.0 * hover)), CornerRadius::same(10), Color32::from_black_alpha((th().shadow as f32 * (0.6 + hover)) as u8));
                        p.rect_filled(card, CornerRadius::same(10), th().card);
                        let sel = i == self.cur_sheet;
                        let stroke = if resp.has_focus() { Stroke::new(2.5, th().accent_fg) }
                            else if sel { Stroke::new(2.0, th().accent) } else { Stroke::new(1.0, th().border) };
                        p.rect_stroke(card, CornerRadius::same(10), stroke, egui::StrokeKind::Inside);
                        // Mini sheet
                        let area = Rect::from_min_max(card.min + Vec2::new(10.0, 10.0), Pos2::new(card.right() - 10.0, card.bottom() - 34.0));
                        let fs = self.sheet_spec(i);
                        let s = (area.width() / fs.w as f32).min(area.height() / fs.h as f32);
                        let sw = fs.w as f32 * s;
                        let sh = fs.h as f32 * s;
                        let srect = Rect::from_center_size(area.center(), Vec2::new(sw, sh));
                        p.rect_filled(srect, CornerRadius::same(2), th().sheet);
                        let o = srect.left_bottom();
                        let preview = p.with_clip_rect(srect);
                        for pl in sheet {
                            let part = &self.parts[pl.part];
                            paint_part(
                                &preview,
                                part,
                                &crate::view::Map::scaled(o, s, srect).then(|q| pl.map(q)),
                                part_color(part.color),
                                Stroke::NONE,
                                th().sheet,
                            );
                        }
                        let check = self.sheet_needs_attention(i);
                        if check || self.stale {
                            let text = if check { "Check sheet" } else { "Modified" };
                            if self.stale { p.rect_filled(srect, CornerRadius::same(2), with_alpha(th().card, 150)); }
                            let label = p.layout_no_wrap(text.to_owned(), design::weight(ui, 11.5), th().warn_fg);
                            let badge = Rect::from_min_size(area.left_top(), label.size() + Vec2::new(14.0, 5.0));
                            p.rect_filled(badge, CornerRadius::same(5), th().warn_bg);
                            p.galley(badge.min + Vec2::new(7.0, 2.5), label, th().warn_fg);
                        }
                        if copies > 1 {
                            let label = p.layout_no_wrap(format!("×{copies}"), design::weight(ui, 12.0), Color32::WHITE);
                            let width = (label.size().x + 12.0).max(30.0);
                            let badge = Rect::from_min_size(area.right_top() - Vec2::new(width, 0.0), Vec2::new(width, 20.0));
                            p.rect_filled(badge, CornerRadius::same(6), th().accent);
                            p.galley(badge.center() - label.size() * 0.5, label, Color32::WHITE);
                        }
                        let (u, _, _) = self.sheet_usage(i);
                        p.text(Pos2::new(card.left() + 12.0, card.bottom() - 16.0), Align2::LEFT_CENTER, format!("Sheet {}", i + 1), design::weight(ui, 13.0), th().text_strong);
                        p.text(Pos2::new(card.right() - 12.0, card.bottom() - 16.0), Align2::RIGHT_CENTER, format!("{} · {u:.0}%", design::count(sheet.len(), "part")), FontId::proportional(11.5), th().text_dim);
                    }
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_ui(|ui| {
                        let f = self.result.format(i, &self.spec);
                        let (usage, _, _) = self.sheet_usage(i);
                        ui.label(design::heading(ui, format!("Sheet {}   ·   {}", i + 1, self.unit().size(f.w, f.h, 0)), 14.0));
                        ui.label(format!("{} per sheet   ·   {usage:.1}% usage   ·   {}", design::count(sheet.len(), "part"), sheet_count(copies)));
                        if !f.stock_ref.is_empty() { ui.label(&f.stock_ref); }
                        ui.label(design::secondary("Double-click to open on the nesting screen."));
                    });
                    if resp.clicked() {
                        pick = Some(i);
                    }
                    if resp.double_clicked() {
                        pick = Some(i);
                        open = true;
                    }
                }
            });
        });
        crate::ui_parts::fade_if_more(ui, &out);
        self.apply_sheet_pick(pick, open);
    }

    fn apply_sheet_pick(&mut self, pick: Option<usize>, open: bool) {
        if let Some(i) = pick {
            self.jobs_pick_sheet = true;
            if i != self.cur_sheet {
                self.cur_sheet = i;
                self.sel_placed = None;
                self.refresh();
            }
        }
        if open {
            self.screen = Screen::Nesting;
        }
    }

    /// UX10: compare the quantities and usage of whole layouts without
    /// scrolling sideways. Keep the dimensions and machine on the same row.
    fn sheet_table(&mut self, ui: &mut egui::Ui, rows: &[(usize, usize)]) {
        let mut pick = None;
        let mut open = false;
        let un = self.unit();
        let machine = self.machine_name();
        let metal = format!("{} {}", crate::engine::material::name_or(self.spec.material, "?"), un.show(self.spec.thickness));
        let compact = ui.available_width() < 940.0;
        let narrow = ui.available_width() < 525.0;
        let mut columns = vec![
            column("Layout", if compact { 94.0 } else { 132.0 }).grow(1.4),
            column("Parts", 52.0).number().hint("Pieces on one sheet of this layout."),
            column("Sheets", 56.0).number().hint("Number of times this layout is cut, including repeated sheets."),
            column("Usage", 65.0).number().hint("Part area as a share of the whole sheet. For a stock remnant, this uses its actual shape."),
            column("Excl. remnant", 96.0).number().hint("Usage up to the remnant cut (Free X). This excludes the material beyond the cut."),
        ];
        if !compact {
            columns.extend([
                column("Sheet size", 124.0).grow(0.8), column("Max X × Y", 131.0).grow(0.8),
                column("Weight", 80.0).number(), column("Material", 102.0).grow(1.0), column("Machine", 92.0).grow(1.0),
            ]);
        }
        let selected = rows.iter().position(|&(i, _)| i == self.cur_sheet);
        let height = if compact { 70.0 } else { 50.0 };
        design::table("job_layouts", columns, height).show(ui, rows.len(), selected, |ui, k, mut cells| {
            let (i, copies) = rows[k];
            let on = Some(k) == selected;
            let t = th();
            let (usage, rem, _) = self.sheet_usage(i);
            let (mx, my) = self.sheet_extent(i);
            let layout = format!("{}-{:02}", self.job_name, i + 1);
            let f = self.result.format(i, &self.spec);
            let sheet = if f.stock_ref.is_empty() {
                format!("{}{}-{:.0}x{:.0}", crate::engine::material::short_code(self.spec.material), self.spec.thickness, f.w, f.h)
            } else { f.stock_ref.clone() };
            let size = un.size(f.w, f.h, 0);
            let extent = un.size(mx, my, 1);
            let weight = format!("{:.1} kg", cnc::weight_kg(self.spec.material, f.area_mm2(), self.spec.thickness));
            let n = self.result.sheets[i].len();
            let check = self.sheet_needs_attention(i);
            let warning = if check { "Check sheet" } else if self.stale { "Modified" } else { "" };
            let detail = format!(
                "{layout} · {sheet}\n{size} · {metal} · {weight} · {machine}\n{} · {} per sheet\nUsage {usage:.1}% · To the remnant cut {rem:.1}%\nMax X × Y  {extent}",
                sheet_count(copies), design::count(n, "part"));
            let row = ui.interact(cells.rect, ui.scope_id().with(("layout", i)), Sense::click());
            row.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("{detail} {warning}")));
            design::table_row(ui, &row, on, k % 2 == 0);
            let top = cells.rect.top() + 14.0;
            let font = FontId::proportional(13.0);
            cells.y = top;
            let ink = if warning.is_empty() { t.text_strong } else { t.warn_fg };
            let title = if narrow { format!("Sheet {}", i + 1) } else { layout };
            cells.text(ui, 0, &title, design::weight(ui, 13.5), ink);
            if !compact && warning.is_empty() { cells.y = cells.rect.center().y; }
            for (j, value) in [n.to_string(), copies.to_string(), format!("{usage:.1}%"), format!("{rem:.1}%")].iter().enumerate() {
                cells.text(ui, j + 1, value, font.clone(), t.text);
            }
            let supporting = FontId::proportional(12.0);
            if compact {
                let first = cells.cell(0).left();
                let right = cells.rect.right() - 6.0;
                let line = |y, left: &str, end: &str, color| {
                    let r = ui.painter().text(Pos2::new(right, y), Align2::RIGHT_CENTER, end, supporting.clone(), color);
                    design::row_label(ui, Pos2::new(first, y), r.left() - 10.0, left, supporting.clone(), t.text_dim);
                };
                line(top + 21.0, &format!("{sheet}  ·  {size}  ·  {weight}"), warning, t.warn_fg);
                line(top + 41.0, &format!("{metal}  ·  {machine}"), &format!("Max X × Y  {extent}"), t.text_dim);
            } else {
                cells.y = cells.rect.center().y;
                for (j, value) in [&size, &extent, &weight, &metal, &machine].iter().enumerate() {
                    cells.text(ui, j + 5, value, font.clone(), t.text);
                }
                cells.y = top + 21.0;
                cells.text(ui, 0, &sheet, supporting, t.text_dim);
                if !warning.is_empty() {
                    design::row_label(ui, Pos2::new(cells.cell(1).left(), cells.y), cells.cell(4).right(), warning, design::weight(ui, 12.0), t.warn_fg);
                }
            }
            if row.clicked() { pick = Some(i); }
            if row.double_clicked() { pick = Some(i); open = true; }
            row.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_ui(|ui| {
                if !warning.is_empty() { design::badge(ui, Tone::Warning, warning); }
                ui.label(detail);
                ui.label(design::secondary("Double-click to open on the nesting screen."));
            });
        });
        self.apply_sheet_pick(pick, open);
    }

    /// Status-bar line for the selection, in the original's formats:
    /// product  "%s / %d / %s / %s / %1.4f" [+ " / %ld" labor ticket]  (#7)
    /// nesting  "%s / %d / %s (%s) / %s / %1.4f"                       (#6)
    /// (MECHANICS.md "Mechanics read from the original").
    pub fn selection_line(&self) -> String {
        // The thickness in the unit lengths are shown in (the original divides by its unit factor).
        let t = self.spec.thickness / self.unit().factor();
        let mat = crate::engine::material::name_or(self.spec.material, "?");
        let machine = self.machine_name();
        if self.jobs_pick_sheet {
            if self.cur_sheet >= self.result.sheets.len() {
                return String::new();
            }
            let copies = self.sheet_groups().iter().find(|g| g.0 == self.cur_sheet).map_or(1, |g| g.1);
            let nest = format!("{}-{:02}", self.job_name, self.cur_sheet + 1);
            let f = self.result.format(self.cur_sheet, &self.spec);
            let sheet = if f.stock_ref.is_empty() { format!("{}{}-{:.0}x{:.0}", crate::engine::material::short_code(self.spec.material), self.spec.thickness, f.w, f.h) } else { f.stock_ref };
            format!("{nest} / {copies} / {machine} ({mat}) / {sheet} / {t:.4}")
        } else if let picked @ [_, _, ..] = &self.picked_products()[..] {
            // PL2: several products picked.
            let pcs = crate::engine::ordered_pieces(picked.iter().map(|&i| &self.parts[i]));
            format!("{} products / {pcs} / {machine} / {mat} / {t:.4}", picked.len())
        } else if let Some(p) = self.sel_part.and_then(|i| self.parts.get(i).map(|p| (i, p))) {
            let (i, part) = p;
            let base = format!("{} / {} / {machine} / {mat} / {t:.4}", part.name, part.qty);
            if self.show_labor_ticket { format!("{base} / {}", 101 + i) } else { base }
        } else {
            String::new()
        }
    }

    pub fn jobs_status_bar(&mut self, ui: &mut egui::Ui) {
        if self.in_tube() {
            self.tube_status_bar(ui);
            return;
        }
        let work = self.job_work();
        ui.horizontal(|ui| {
            design::parts_badge(ui, work.sheet_parts, work.sheet_pieces, "sheet part");
            if work.sheets > 0 { ui.label(design::secondary(sheet_count(work.sheets))); }
            ui.separator();
            let line = self.selection_line();
            if !line.is_empty() {
                design::status_item(ui, &line, 240.0);
                ui.separator();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(design::caption(ui, self.unit().suffix()));
                ui.separator();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    design::status_message(ui, &self.status);
                });
            });
        });
    }
}

fn dbquery_advice(status: &str) -> String {
    crate::dbquery::advice(status).unwrap_or("").to_string()
}

#[cfg(test)]
mod product_list_tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};

    /// Draw the Product List or Job Explorer as the window draws it.
    struct List {
        draw: fn(&mut App, &mut egui::Ui),
        ctx: egui::Context,
        t: f64,
        out: Option<egui::FullOutput>,
    }

    impl List {
        fn new(a: &mut App) -> Self {
            Self::with(a, App::product_list)
        }

        fn with(a: &mut App, draw: fn(&mut App, &mut egui::Ui)) -> Self {
            let mut l = List { draw, ctx: egui::Context::default(), t: 0.0, out: None };
            l.frame(a, vec![], Modifiers::NONE);
            l.frame(a, vec![], Modifiers::NONE);
            l
        }

        /// One frame with `events`, `modifiers` held down.
        fn frame(&mut self, a: &mut App, mut events: Vec<Event>, modifiers: Modifiers) {
            self.t += 0.05;
            events.insert(0, Event::ModifiersChanged(modifiers));
            let raw = RawInput { events, time: Some(self.t), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 900.0))), ..Default::default() };
            let mut out = self.ctx.run_ui(raw, |ui| (self.draw)(a, ui));
            out.textures_delta.clear();
            self.out = Some(out);
        }

        /// Where the last frame drew `text`, or None.
        fn at(&self, text: &str) -> Option<Pos2> {
            crate::ui_parts::text_center(self.out.as_ref()?, text)
        }

        fn shows(&self, text: &str) -> bool {
            self.at(text).is_some()
        }

        /// A click with `button` on `text`, holding `modifiers`.
        fn click_on(&mut self, a: &mut App, text: &str, button: PointerButton, modifiers: Modifiers) {
            let pos = self.at(text).unwrap_or_else(|| panic!("'{text}' isn't shown"));
            self.click_at(a, pos, button, modifiers);
        }

        /// A click with `button` at `pos`; a pause first, so two clicks are
        /// never a double-click.
        fn click_at(&mut self, a: &mut App, pos: Pos2, button: PointerButton, modifiers: Modifiers) {
            self.t += 1.0;
            self.frame(a, vec![Event::PointerMoved(pos)], modifiers);
            for pressed in [true, false] {
                self.frame(a, vec![Event::PointerButton { pos, button, pressed, modifiers }], modifiers);
            }
            self.frame(a, vec![], Modifiers::NONE);
        }

        fn click(&mut self, a: &mut App, text: &str, modifiers: Modifiers) {
            self.click_on(a, text, PointerButton::Primary, modifiers);
        }

        fn right_click(&mut self, a: &mut App, text: &str) {
            self.click_on(a, text, PointerButton::Secondary, Modifiers::NONE);
        }
    }

    fn explorer(tag: &str) -> (crate::testdir::TestDir, App) {
        let dir = crate::libui::libui_tests::new_library(tag);
        let mut app = crate::libui::libui_tests::window(&dir, "demo", "DEMO-PC", &crate::shared::Clock::pc());
        app.cfg.connections.clear();
        app.cfg.recent_jobs.clear();
        app.jobs.truncate(1);
        app.jobs[0].week.clear();
        app.job_name = "DEMO-11".into();
        app.store_job();
        app.lib_refresh();
        (dir, app)
    }

    #[test]
    fn one_row_moves_both_ways_by_button_menu_and_drag_even_for_the_last_job() {
        let (_d, mut a) = explorer("one_row");
        let mut l = List::with(&mut a, App::job_tree_body);
        assert!(l.shows("WIP   1") && l.shows("Saved   0"));
        l.click(&mut a, "To Saved", Modifiers::NONE);
        let id = a.job_lib_id.expect("the draft was saved");
        assert_eq!(a.jobs.len(), 1);
        assert_eq!(a.job_stage, Stage::Saved);
        assert!(l.shows("Saved   1") && l.shows("WIP   0"));
        assert_eq!(shown_text(l.out.as_ref().unwrap()).matches("DEMO-11").count(), 1);
        let rev = a.lib_read.revision;
        l.click(&mut a, "WIP   0", Modifiers::NONE);
        assert!(!l.shows("DEMO-11"));
        l.click(&mut a, "Saved   1", Modifiers::NONE);
        l.right_click(&mut a, "DEMO-11");
        l.click(&mut a, "Move to WIP", Modifiers::NONE);
        assert_eq!(a.job_stage, Stage::Wip);
        assert!(a.libui.jobs.tree.wip.contains(&id));
        assert!(l.shows("Saved   0") && l.shows("WIP   1"));
        let start = l.at("DEMO-11").unwrap();
        let end = l.at("Saved   0").unwrap();
        let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        for frame in [
            vec![Event::PointerMoved(start)], vec![press(start, true)],
            vec![Event::PointerMoved(start + Vec2::new(12.0, 0.0))],
            vec![Event::PointerMoved(end)], vec![press(end, false)], vec![],
        ] {
            l.frame(&mut a, frame, Modifiers::NONE);
        }
        assert_eq!(a.job_stage, Stage::Saved);
        assert_eq!(a.job_lib_id, Some(id));
        assert_eq!(a.lib_read.revision, rev, "clean moves never resave the job");
        assert_eq!(a.lib_jobs().len(), 1);
        assert!(l.shows("DEMO-11") && l.shows("To WIP"));
    }

    #[test]
    fn a_two_material_order_moves_together_and_edits_are_never_left_behind() {
        let (_d, mut a) = explorer("order_move");
        a.demo_erp_two_materials();
        a.erp.open = false;
        let mut l = List::with(&mut a, App::job_tree_body);
        l.right_click(&mut a, "DEMO-7/8 Acme, LLC  (2)");
        l.click(&mut a, "Move jobs to Saved…", Modifiers::NONE);
        assert!(l.shows("Move 2 jobs to Saved?"));
        l.click(&mut a, "Move jobs", Modifiers::NONE);
        assert_eq!(a.lib_jobs().len(), 2, "{}", a.status);
        let tree = &a.libui.jobs.tree;
        let folder = tree.folder_of(a.job_lib_id.unwrap());
        let ids = Stage::Wip.in_folder(tree, &a.libui.entries, folder);
        assert_eq!(ids.len(), 2);
        let group = |dest| FolderMove::Library { folder, dest, ids: ids.clone() };
        a.move_folder_jobs(group(Stage::Wip));
        assert_eq!(a.job_stage, Stage::Wip, "{}", a.status);
        assert_eq!(a.libui.jobs.tree.wip.len(), 2);
        a.parts[0].qty += 1;
        a.move_folder_jobs(group(Stage::Saved));
        assert!(a.status.contains("Nothing moved"), "{}", a.status);
        assert_eq!(a.libui.jobs.tree.wip.len(), 2);
        a.save_job_to_library();
        a.move_folder_jobs(group(Stage::Saved));
        assert!(a.libui.jobs.tree.wip.is_empty(), "{}", a.status);
        assert_eq!(a.lib_jobs().len(), 2);
        assert!(a.erp_job.as_ref().unwrap().sent.is_none());
    }

    #[test]
    fn filed_edits_update_the_one_record_and_a_refusal_keeps_the_work_in_wip() {
        let (d, mut a) = explorer("file_edits");
        a.jobs[0].week = crate::jobtree::subfolder("Acme", "DEMO-ORDER");
        a.save_library_job(Some(Stage::Wip));
        let id = a.job_lib_id.unwrap();
        let row = JobRow::Library(id);
        assert_eq!(a.job_stage, Stage::Wip);
        let mut b = crate::libui::libui_tests::window(&d, "demo", "DEMO-PC-2", &a.clock);
        b.lib_refresh();
        assert!(b.libui.jobs.tree.wip.contains(&id));
        b.open_library_job(id);
        assert_eq!(b.libui.jobs.tree.path(b.libui.jobs.tree.folder_of(id)), "Acme/DEMO-ORDER");
        a.parts[0].qty += 1;
        a.save_job_to_library();
        assert!(a.libui.jobs.tree.wip.contains(&id), "save while programming");
        b.parts[0].qty += 2;
        b.move_job(row.clone(), Stage::Saved);
        assert!(b.libui.question.is_some(), "{}", b.status);
        assert!(b.libui.jobs.tree.wip.contains(&id));
        a.parts[0].qty += 4;
        // Saving a standalone copy does not update the Library's revision.
        a.shot = Some(d.join("unused"));
        a.save_job_to(&d.join("DEMO-copy.snjob"));
        a.move_job(row, Stage::Saved);
        let stored = a.library().unwrap().load_job(id).unwrap();
        assert_eq!(stored.parts[0].qty, a.parts[0].qty);
        assert_eq!(a.lib_jobs().len(), 1);
        assert!(!a.libui.jobs.tree.wip.contains(&id));
        assert_eq!(a.libui.jobs.tree.path(a.libui.jobs.tree.folder_of(id)), "Acme/DEMO-ORDER");
    }

    #[test]
    fn a_sheet_with_an_overlap_or_a_part_outside_the_preview_needs_attention() {
        let mut app = App::new(Some("demo.png".into()));
        assert!(app.result.sheets[0].len() >= 2);
        assert!(!app.sheet_needs_attention(0));
        app.overlaps = vec![(0, 1)];
        let sheet = List::with(&mut app, App::sheet_area);
        assert!(sheet.shows("Check sheet"));
        app.overlaps.clear();
        app.result.sheets[0][0].x = -10.0;
        assert!(app.sheet_needs_attention(0));
        let summary = List::with(&mut app, App::job_summary_body);
        assert!(summary.shows("Check nests"));
    }

    #[test]
    fn compare_sheet_usage_in_both_sizes_and_open_the_layout_from_its_counts() {
        let mut app = App::new(Some("demo.png".into()));
        app.sheet_tab = SheetTab::List;
        app.screen = Screen::Jobs;
        app.overlaps = vec![(0, 1)];
        let (used, remnant, _) = app.sheet_usage(0);
        let stock = app.result.format(0, &app.spec);
        let size = app.unit().size(stock.w, stock.h, 0);
        let (mx, my) = app.sheet_extent(0);
        let extent = app.unit().size(mx, my, 1);
        let text = [size, extent, format!("{used:.1}%"), format!("{remnant:.1}%"),
            "Usage".to_owned(), "Excl. remnant".to_owned(), "Sheets".to_owned(), "Check sheet".to_owned()];
        let narrow = List::with(&mut app, |a, ui| { ui.set_width(390.0); a.sheet_area(ui); });
        let mut wide = List::with(&mut app, App::sheet_area);
        for l in [&narrow, &wide] {
            let shown = shown_text(l.out.as_ref().unwrap());
            for item in &text {
                assert!(shown.contains(item), "missing {item} in {shown}");
            }
        }
        wide.click(&mut app, &format!("{used:.1}%"), Modifiers::NONE);
        assert!(app.jobs_pick_sheet && app.screen == Screen::Jobs);
        wide.click(&mut app, "Tiles", Modifiers::NONE);
        assert!(app.sheet_tab == SheetTab::View && wide.shows("Check sheet"));
        wide.click(&mut app, "Open layout", Modifiers::NONE);
        assert!(app.screen == Screen::Nesting && app.cur_sheet == 0);
    }

    #[test]
    fn sidebar_search_uses_live_names_and_open_files_do_not_repeat_in_recent() {
        let (dir, mut a) = explorer("job_search");
        a.shot = Some(dir.join("unused"));
        let file = dir.join("DEMO-11.snjob");
        a.save_job_to(&file);
        a.parts[0].qty += 2;
        let qty = a.parts[0].qty;
        a.open_job_file(&file);
        assert_eq!((a.jobs.len(), a.parts[0].qty), (1, qty));
        a.reveal_job = false;
        a.job_stage = Stage::Saved;
        let mut l = List::with(&mut a, App::job_tree_body);
        assert!(!shown_text(l.out.as_ref().unwrap()).contains("Recent job files"));
        a.save_job_to_library();
        let id = a.job_lib_id.unwrap();
        a.job_name = "DEMO-live".into();
        a.job_search = "LIVE".into();
        let list = JobList::new(&a);
        assert_eq!((list.wip, list.saved, list.records[&id]), (0, 1, Some(0)));
        l.frame(&mut a, vec![], Modifiers::NONE);
        assert!(l.shows("DEMO-live") && !l.shows("DEMO-11"));
        a.libui.error = Some("Offline".into());
        let list = JobList::new(&a);
        assert_eq!((list.wip, list.saved, list.local), (1, 0, vec![0]));
        a.cfg.library_dir = dir.join("offline").display().to_string();
        a.job_stage = Stage::Wip;
        a.move_job(JobRow::Local(0, a.job_name.clone()), Stage::Saved);
        assert_eq!(a.job_stage, Stage::Wip);
        assert_eq!(a.job_lib_id, Some(id));
        assert_eq!(a.job_name, "DEMO-live");
    }

    #[test]
    fn saving_mixed_work_keeps_one_row_and_the_tube_workspace() {
        let (_dir, mut a) = explorer("mixed_work");
        a.demo_tubes();
        let mut l = List::with(&mut a, App::job_tree_body);
        assert!(shown_text(l.out.as_ref().unwrap()).contains("Sheet + Tube"));
        l.click(&mut a, "To Saved", Modifiers::NONE);
        assert!(a.in_tube() && l.shows("Saved   1") && l.shows("WIP   0"), "{}", a.status);
        assert_eq!(a.lib_jobs()[0].work_kind(), Some("Sheet + Tube"));
        l.right_click(&mut a, "DEMO-11");
        assert!(l.shows("Move to WIP") && !l.shows("Add nesting (new sheet)"));
        l.click(&mut a, "Move to WIP", Modifiers::NONE);
        assert!(a.in_tube() && a.job_work().kind == "Sheet + Tube");
        assert_eq!(a.lib_jobs().len(), 1);
    }

    fn tube_window(name: &str) -> (App, List, crate::testdir::TestDir) {
        let dir = crate::testdir::TestDir::made(name);
        let mut a = App::new(Some(dir.join("demo.png")));
        a.cfg.library_dir = dir.join("library").display().to_string();
        a.demo_tubes();
        a.screen = Screen::Jobs;
        let mut l = List { ctx: egui::Context::default(), t: 0.0, out: None, draw: App::frame_ui };
        for _ in 0..3 {
            l.frame(&mut a, vec![], Modifiers::NONE);
        }
        (a, l, dir)
    }

    #[test]
    fn tube_jobs_selects_and_opens_the_right_part_and_keeps_sheet_work() {
        let (mut a, mut l, _dir) = tube_window("tube_jobs_select");
        let job = a.cur_job;
        let sheets = a.result.sheets.clone();
        assert!(l.shows("Sheet + Tube") && l.shows("3 designs · 7 pcs"));
        assert!(l.shows("DEMO-TUBE-2") && l.shows("1 to review"));
        assert!(!l.shows("Sheet nests") && !l.shows("Sheet stock"));
        l.click(&mut a, "DEMO-TUBE-2", Modifiers::NONE);
        assert_eq!(a.shown_tube(), Some(1));
        l.click(&mut a, "Open in Part 3D", Modifiers::NONE);
        assert!(a.screen == Screen::Part3D && a.shown_tube() == Some(1));
        l.click(&mut a, "Jobs", Modifiers::NONE);
        l.click(&mut a, "Sheet parts", Modifiers::NONE);
        assert!(a.screen == Screen::Jobs && !a.in_tube());
        assert!(l.shows("Sheet nests") && !l.shows("DEMO-TUBE-2"));
        l.click(&mut a, "Tube parts", Modifiers::NONE);
        assert!(a.in_tube() && a.shown_tube() == Some(1));
        assert_eq!(a.cur_job, job);
        assert_eq!(a.result.sheets, sheets);
    }

    #[test]
    fn bars_screen_nests_programs_and_undo_restores_the_previous_layout() {
        let (mut a, mut l, dir) = tube_window("bars_screen");
        let before = a.result.sheets.clone();
        l.click(&mut a, "Bars", Modifiers::NONE);
        assert!(a.screen == Screen::Bars);
        l.click(&mut a, "Nest bars", Modifiers::NONE);
        let bars = a.bar_layout().unwrap().to_vec();
        assert_eq!(bars.len(), 3);
        l.click(&mut a, "Share square ends", Modifiers::NONE);
        assert!(a.bars_draft_changed());
        l.click(&mut a, "Create bar program", Modifiers::NONE);
        assert!(a.tube_review.is_none());
        l.click(&mut a, "Create part program", Modifiers::NONE);
        assert!(matches!(&a.tube_review, Some(crate::tubeoutput::Review::Native(r, 0)) if r.first_bar.is_none()));
        a.tube_review = None;
        l.click(&mut a, "Use saved settings", Modifiers::NONE);
        assert!(!a.bars_draft_changed());
        l.click(&mut a, "Create bar program", Modifiers::NONE);
        assert!(matches!(a.tube_review, Some(crate::tubeoutput::Review::Native(_, 0))));
        a.tube_review = None;
        a.undo();
        assert!(a.bar_layout().is_err());
        a.redo();
        assert_eq!(a.bar_layout().unwrap(), bars);
        let file = dir.join("DEMO-BARS.snjob");
        a.save_job_to(&file);
        a.new_job();
        assert!(a.bar_settings().is_none());
        a.open_job_file(&file);
        assert_eq!(a.bar_layout().unwrap(), bars);
        assert_eq!(a.result.sheets, before);
    }

    #[test]
    fn tube_jobs_and_part_3d_ignore_sheet_commands() {
        let (mut a, mut l, _dir) = tube_window("tube_jobs_keys");
        a.switch_workspace(Workspace::Cutting2D);
        a.export_checked();
        assert!(matches!(a.pending, Some(crate::Pending::ExportReview { .. })));
        a.switch_workspace(Workspace::Tube);
        assert!(a.pending.is_none() && a.status.is_empty());
        a.switch_workspace(Workspace::Cutting2D);
        a.pending = Some(crate::Pending::NestedSpecChange { new_spec: a.spec.clone() });
        a.switch_workspace(Workspace::Tube);
        assert!(a.pending.is_none());
        let before = a.result.sheets.clone();
        a.set_selection(vec![0]);
        for screen in [Screen::Jobs, Screen::Part3D] {
            a.screen = screen;
            for key in [egui::Key::Delete, egui::Key::R, egui::Key::D, egui::Key::F5] {
                let modifiers = if key == egui::Key::D { Modifiers::COMMAND } else { Modifiers::NONE };
                let keys = [true, false].map(|pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
                l.frame(&mut a, keys.into(), modifiers);
                assert_eq!(a.result.sheets, before);
                assert!(a.undo.is_empty() && a.pending.is_none());
            }
        }
        a.screen = Screen::Jobs;
        a.switch_workspace(Workspace::Cutting2D);
        l.frame(&mut a, vec![Event::Key { key: egui::Key::F5, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }], Modifiers::NONE);
        assert!(!a.undo.is_empty());
    }

    #[test]
    fn first_sheet_offers_the_next_step_and_never_claims_a_nest_changed() {
        let (_dir, mut a) = explorer("initial_sheet");
        a.new_job();
        a.screen = Screen::Nesting;
        let mut view = List::with(&mut a, App::canvas);
        assert!(view.shows("Add sheet part") && view.shows("Import drawings"));
        assert!(!view.shows("0 / 0") && !view.shows("Nest all again"));
        a.add_part(crate::nest::Shape::Strip);
        assert!(a.status.contains(&a.parts[0].name));
        let mut tabs = List::with(&mut a, |a, ui| a.job_pages(ui, &mut false));
        assert!(tabs.shows("Ready to nest") && !tabs.shows("Check nests"));
        view.frame(&mut a, vec![], Modifiers::NONE);
        assert!(view.shows("Nest all") && view.shows("Add sheets…"));
        assert!(!view.shows("Nest all again"));
        view.click(&mut a, "Nest all", Modifiers::NONE);
        assert!(a.sheets_cut() > 0);
        a.add_part(crate::nest::Shape::Strip);
        view.frame(&mut a, vec![], Modifiers::NONE);
        assert!(view.shows("Nest all again") && !view.shows("Add sheets…"));
        tabs.frame(&mut a, vec![], Modifiers::NONE);
        assert!(tabs.shows("Check nests") && !tabs.shows("Ready to nest"));
    }

    #[test]
    fn single_route_jobs_open_on_their_own_side_and_new_jobs_keep_the_choice() {
        let (mut a, mut l, dir) = tube_window("tube_jobs_file");
        let tube = a.tube_parts()[0].clone();
        a.new_job();
        assert!(a.in_tube() && a.job_work().kind == "Empty");
        l.frame(&mut a, vec![], Modifiers::NONE);
        assert!(l.shows("What are you making?") && l.shows("Switch to 2D cutting"));
        l.click(&mut a, "Switch to 2D cutting", Modifiers::NONE);
        assert!(l.shows("Add sheet part"));
        l.click(&mut a, "New tube part", Modifiers::NONE);
        assert!(a.screen == Screen::Part3D && a.in_tube());
        a.add_tube_part(tube).unwrap();
        assert_eq!(a.job_work().kind, "Tube");
        let file = dir.join("DEMO-TUBE.snjob");
        a.save_job_to(&file);
        a.open_job(1);
        assert!(!a.in_tube() && a.job_work().kind == "Sheet");
        a.open_job_file(&file);
        assert!(a.in_tube() && a.screen == Screen::Jobs);
        assert_eq!(a.job_work().tube_pieces, 4);
        assert!(!a.job_tip(a.cur_job).contains("sheet(s)"));
    }

    fn names(a: &App) -> Vec<String> {
        a.parts.iter().map(|p| p.name.clone()).collect()
    }

    #[test]
    fn a_products_right_click_menu_deletes_it_and_ctrl_z_puts_it_back() {
        // PL1, PL3.
        let mut a = App::new(None);
        let before = names(&a);
        let mut l = List::new(&mut a);
        let name = before[2].clone();
        l.right_click(&mut a, &name);
        assert!(l.shows("Open part") && l.shows("Delete product"), "the row's menu is open");
        assert_eq!(a.picked_products(), [2], "a right-click picks the row it was on");
        l.click(&mut a, "Delete product", Modifiers::NONE);
        assert!(!l.shows("Delete product"), "the menu closed");
        assert_eq!(a.parts.len(), before.len() - 1);
        assert!(!names(&a).contains(&name), "{:?}", names(&a));
        assert!(a.status.starts_with(&format!("Deleted product '{name}'")), "{}", a.status);
        assert_eq!(a.sel_part, Some(2), "the product that moved up into its row is selected");
        assert!(a.result.sheets.iter().flatten().all(|p| p.part < a.parts.len()));
        a.undo();
        assert_eq!(names(&a), before, "one Ctrl+Z puts it back where it was");
    }

    #[test]
    fn ctrl_and_shift_pick_several_products_and_one_delete_takes_them_all() {
        // PL2, PL3.
        let mut a = App::new(None);
        let before = names(&a);
        let mut l = List::new(&mut a);
        l.click(&mut a, &before[1], Modifiers::NONE);
        l.click(&mut a, &before[3], Modifiers::COMMAND);
        assert_eq!(a.picked_products(), [1, 3], "Ctrl adds a row");
        l.click(&mut a, &before[5], Modifiers::SHIFT);
        assert_eq!(a.picked_products(), [3, 4, 5], "Shift picks from the last row clicked without it");
        l.click(&mut a, &before[0], Modifiers::COMMAND);
        l.click(&mut a, &before[4], Modifiers::COMMAND);
        assert_eq!(a.picked_products(), [0, 3, 5], "Ctrl takes a picked row off");
        assert!(a.selection_line().starts_with("3 products / "), "{}", a.selection_line());
        // A right-click on a picked row keeps the picks: the menu acts on all.
        l.right_click(&mut a, &before[3]);
        assert!(l.shows("3 products picked") && l.shows("Delete products"));
        assert_eq!(a.picked_products(), [0, 3, 5]);
        l.click(&mut a, "Delete products", Modifiers::NONE);
        let left: Vec<String> = before.iter().enumerate().filter(|(k, _)| ![0, 3, 5].contains(k)).map(|(_, n)| n.clone()).collect();
        assert_eq!(names(&a), left);
        assert!(a.status.starts_with("Deleted 3 products"), "{}", a.status);
        assert_eq!(a.picked_products().len(), 1, "one product is selected after");
        a.undo();
        assert_eq!(names(&a), before, "one Ctrl+Z puts all three back");
        // A right-click on a row that isn't picked picks it alone.
        l.frame(&mut a, vec![], Modifiers::NONE);
        l.click(&mut a, &before[1], Modifiers::NONE);
        l.click(&mut a, &before[2], Modifiers::COMMAND);
        l.right_click(&mut a, &before[6]);
        assert_eq!(a.picked_products(), [6]);
        assert!(l.shows("Delete product") && !l.shows("Delete products"));
    }

    #[test]
    fn a_click_between_a_rows_cells_counts_for_the_row() {
        // PL1: anywhere on the row, not only on its text.
        let mut a = App::new(None);
        let before = names(&a);
        let mut l = List::new(&mut a);
        let row_y = l.at(&before[4]).unwrap().y;
        // Right of the short labor ticket number, under its wide heading.
        let gap = Pos2::new(l.at("Labor ticket").unwrap().x + 30.0, row_y);
        l.click_at(&mut a, gap, PointerButton::Primary, Modifiers::NONE);
        assert_eq!(a.picked_products(), [4]);
        // Between two rows' text, 14 px below the name: still that row.
        l.click_at(&mut a, Pos2::new(gap.x, row_y + 14.0), PointerButton::Secondary, Modifiers::NONE);
        assert!(l.shows("Delete product"), "the row's menu opened");
        assert_eq!(a.picked_products(), [4]);
    }

    #[test]
    fn picks_end_when_another_product_is_selected_or_the_file_is_reloaded() {
        // PL2: a product selected elsewhere (a part tile, a placed copy) ends
        // the picks, even when the last one picked is selected again; so does
        // reading the job file again after an agent changed it, and a menu
        // left open then closes rather than act on the product moved into
        // its row.
        let mut a = App::new(None);
        let before = names(&a);
        let dir = crate::testdir::TestDir::made("product_picks_reload");
        let path = dir.join("p.snjob");
        a.save_job_to(&path);
        let mut l = List::new(&mut a);
        l.click(&mut a, &before[1], Modifiers::NONE);
        l.click(&mut a, &before[3], Modifiers::COMMAND);
        assert_eq!(a.picked_products(), [1, 3]);
        a.sel_part = Some(2);
        assert!(a.prod_picks.left(a.sel_part), "the next frame ends them");
        a.prod_picks = Default::default();
        a.sel_part = Some(3);
        assert_eq!(a.picked_products(), [3], "the picks don't come back");
        // Opening the last one picked (the Part tab opens the selected one).
        l.click(&mut a, &before[1], Modifiers::NONE);
        l.click(&mut a, &before[3], Modifiers::COMMAND);
        a.open_part(3);
        assert_eq!(a.picked_products(), [3]);

        l.click(&mut a, &before[1], Modifiers::NONE);
        l.click(&mut a, &before[3], Modifiers::COMMAND);
        l.right_click(&mut a, &before[3]);
        assert!(l.shows("Delete products"));
        // An agent takes part 1 out and adds one: as many products, moved up.
        crate::filewatch::filewatch_tests::wait_tick(&path);
        let mut s = crate::engine::session::Session::new(crate::engine::Ctx::builtin());
        s.call("remove-part", Some(path.to_str().unwrap()), &serde_json::json!({"part": 1})).unwrap();
        s.call("add-shape", None, &serde_json::json!({"shape": "disc", "w": 150, "qty": 2, "name": "From agent"})).unwrap();
        a.disk_poll = -10.0;
        a.watch_job_file(&l.ctx);
        assert!(a.status.starts_with("Reloaded"), "{}", a.status);
        assert_eq!(a.parts.len(), before.len());
        assert_eq!(a.picked_products(), [3], "only the selected product, not rows that hold other products now");
        l.frame(&mut a, vec![], Modifiers::NONE);
        assert!(!l.shows("Delete products") && !l.shows("Delete product"), "the menu closed");
        // The last product replaced by another of the same name: the menu
        // left open on its row closes too.
        let last = a.parts.len();
        let name = a.parts[last - 1].name.clone();
        l.right_click(&mut a, &name);
        assert!(l.shows("Delete product"));
        crate::filewatch::filewatch_tests::wait_tick(&path);
        s.call("remove-part", None, &serde_json::json!({"part": last})).unwrap();
        s.call("add-shape", None, &serde_json::json!({"shape": "disc", "w": 90, "qty": 1, "name": name})).unwrap();
        a.disk_poll = -10.0;
        a.watch_job_file(&l.ctx);
        assert!(a.status.starts_with("Reloaded"), "{}", a.status);
        l.frame(&mut a, vec![], Modifiers::NONE);
        assert!(!l.shows("Delete product"), "the menu closed");
    }

    #[test]
    fn deleting_a_product_keeps_the_shown_sheet_and_drops_an_open_question() {
        // PL3: a sheet before the shown one empties and goes; the shown one
        // stays shown. A question about a part's number goes, as after an undo.
        let mut a = App::new(None);
        let at = |a: &App, part: usize| crate::nest::Placed { part, ..crate::nest::oriented(&a.parts[part], part, 0.0, false) };
        a.result.sheets = vec![vec![at(&a, 0)], vec![at(&a, 1)], vec![at(&a, 2)], vec![at(&a, 3)]];
        a.result.formats.clear();
        a.result.normalise(&a.spec);
        a.cur_sheet = 2;
        a.refresh();
        assert_eq!(a.result.sheets.len(), 4);
        a.pending = Some(crate::Pending::TechPartEdit { idx: 2, draft: a.parts[2].clone() });
        let shown = a.parts[2].name.clone();
        a.remove_parts(&[0]);
        assert_eq!(a.result.sheets.len(), 3);
        assert_eq!(a.cur_sheet, 1);
        assert_eq!(a.parts[a.result.sheets[a.cur_sheet][0].part].name, shown, "the same sheet is shown");
        assert!(a.pending.is_none());
        assert!(a.status.contains("Sheet 1 had no parts left"), "{}", a.status);
    }
}
