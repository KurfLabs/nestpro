//! WIP and Saved in the shared Job Explorer (JX22–JX24). The workspace
//! shows the job's sheet nests or its tube parts and bars (TU24).

use crate::engine::folderops::Stage;
use crate::library::Kind;
use crate::libui::LibItem;
use crate::theme::th;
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
    let text = if label == "Clear" { "×" } else { label };
    egui::Button::new(RichText::new(text).size(12.0).strong().color(th().accent_fg))
        .wrap_mode(egui::TextWrapMode::Extend)
        .fill(th().panel).stroke(Stroke::new(1.0, th().accent_border))
}

fn job_tab(ui: &mut egui::Ui, label: &str, count: usize, width: f32, selected: bool) -> egui::Response {
    let drop = !selected && egui::DragAndDrop::has_payload_of_type::<JobDrag>(ui.ctx());
    let text = RichText::new(format!("{label}   {count}")).strong().color(if selected { Color32::WHITE } else { th().text });
    let b = egui::Button::new(text)
        .fill(if selected { th().accent } else if drop { th().accent_soft } else { th().pane_header })
        .stroke(Stroke::new(if drop { 2.0 } else { 1.0 }, if selected || drop { th().accent } else { th().border }));
    ui.add_sized([width, 29.0], b)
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
    menu_pick(ui.button("Open part").on_hover_text("Open it on its own, to draw or give it technology (as a double-click)").clicked(), ui, act, || ProductAct::Open(row));
    ui.separator();
    if picked.len() > 1 {
        ui.label(RichText::new(format!("{} products picked", picked.len())).color(th().text_dim));
        let r = ui.button(RichText::new("Delete products").color(th().warn_fg)).on_hover_text("Take them out of this job, with their copies on the sheets");
        menu_pick(r.clicked(), ui, act, || ProductAct::Delete(picked.to_vec()));
    } else {
        let r = ui.button(RichText::new("Delete product").color(th().warn_fg)).on_hover_text("Take it out of this job, with its copies on the sheets");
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
    if n == 1 { "1 sheet".into() } else { format!("{n} sheets") }
}

fn part_count(n: usize, qty: u64) -> String {
    match n {
        0 => "None yet".into(),
        1 => format!("1 design · {qty} pcs"),
        _ => format!("{n} designs · {qty} pcs"),
    }
}

impl App {
    pub fn ribbon_jobs(&mut self, ui: &mut egui::Ui) {
        let has_sheets = !self.result.sheets.is_empty();
        ribbon_group(ui, "Jobs", |ui| {
            if ribbon_button(ui, Icon::New, "New\njob", false, true).clicked() {
                let week = self.jobs.get(self.cur_job).map_or("W01".to_string(), |j| j.week.clone());
                self.new_job_in_week(week);
            }
            if ribbon_button(ui, Icon::Copy, "Copy\njob", false, !self.jobs.is_empty())
                .on_hover_text("Copy the open job with its sheet parts, nests and tube parts")
                .clicked()
            {
                self.copy_job();
            }
            let saved = self.job_path.as_ref().map_or("not saved yet".to_string(), |p| p.display().to_string());
            if ribbon_button(ui, Icon::Save, "Save\njob", false, true).on_hover_text(format!("Save the job — sheet parts, nests and tube parts (Ctrl + S; Ctrl + Shift + S to choose where)\n{saved}")).clicked() {
                self.save_job(false);
            }
            let r = crate::drawing::dropdown(ui, Icon::Folder, "Open\njob", true).on_hover_text("Recent jobs, the Library, or any job file (Ctrl + O)");
            egui::Popup::menu(&r).show(|ui| self.open_job_menu(ui));
        });
        if self.in_tube() {
            let part = self.shown_tube().or((!self.tube_parts().is_empty()).then_some(0));
            ribbon_group(ui, "Tube parts", |ui| {
                if ribbon_button(ui, Icon::AddPart, "New tube\npart", false, true).on_hover_text("Choose a section, length, material and quantity").clicked() {
                    self.open_tube(None);
                }
                if ribbon_button_ex(ui, Icon::OpenPart, "Open in\nPart 3D", false, part.is_some(), true).on_hover_text("Edit this tube part and preview its cuts").clicked() {
                    self.open_tube(part);
                }
            });
            self.tube_program_buttons(ui, part);
            self.ribbon_library(ui);
            return;
        }
        ribbon_group(ui, "Sheets", |ui| {
            if ribbon_button(ui, Icon::Stock, "Sheet\nstock", self.stockui.open, true).on_hover_text("Sheets and remnants in stock: quantities, priorities, locking, new sheets").clicked() {
                self.stockui.open = !self.stockui.open;
                self.stockui.loaded = false;
            }
        });
        ribbon_group(ui, "Status line", |ui| {
            if ribbon_button(ui, Icon::Tag, "Show labor\nticket", self.show_labor_ticket, true)
                .on_hover_text("Add the labor ticket to the product line in the status bar")
                .clicked()
            {
                self.show_labor_ticket = !self.show_labor_ticket;
            }
        });
        ribbon_group(ui, "Import", |ui| {
            if ribbon_button(ui, Icon::Import, "Import\ndrawings", false, true)
                .on_hover_text("Add part drawings: DXF, DWG, Lantek MEC, IGES, PDF, ESSI, DSTV or GEO files (or drop them on the window)")
                .clicked()
            {
                self.import_dialog();
            }
        });
        ribbon_group(ui, "Products", |ui| {
            let r = ribbon_button(ui, Icon::AddPart, "Add\nproduct", false, true);
            add_part_menu(self, &r);
            if ribbon_button(ui, Icon::LibraryAdd, "Parts from\nlibrary", self.libui.open && self.libui.tab == 1, true)
                .on_hover_text("Preprogrammed parts kept in the library, with their technology")
                .clicked()
            {
                self.open_library_products();
            }
            // PL3: every product picked in the Product List.
            let picked = self.picked_products();
            if ribbon_button(ui, Icon::Remove, "Delete\nproduct", false, !picked.is_empty())
                .on_hover_text("Take the picked products out of the job, with their copies on the sheets")
                .clicked()
            {
                self.remove_parts(&picked);
            }
        });
        ribbon_group(ui, "Nest", |ui| {
            if ribbon_button_ex(ui, Icon::NestAll, "Nest\nsheets", false, !self.parts.is_empty(), true).on_hover_text("Nest all sheet parts (F5)").clicked() {
                self.run_nesting();
            }
        });
        ribbon_group(ui, "Nesting", |ui| {
            if ribbon_button(ui, Icon::Program, "Open CNC\nprogram", false, true)
                .on_hover_text("Open a nesting from its machine programs (LC5 .zip / .XML / .SPF — Lantek's or this app's — or a ByStar Fiber laser job, .bvc) to edit it")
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
            if ribbon_button(ui, Icon::Export, "Export\nsheets", false, has_sheets).on_hover_text(crate::export_tip(self)).clicked() {
                self.export_checked();
            }
            self.show_times ^= ribbon_button(ui, Icon::Times, "Times and\ncosts", self.show_times, true).clicked();
        });
    }

    pub fn jobs_workspace(&mut self, ui: &mut egui::Ui) {
        self.dock_panels(ui);
        egui::Panel::top("job_work")
            .frame(egui::Frame::new().fill(th().panel).inner_margin(egui::Margin::symmetric(12, 10)))
            .show(ui, |ui| self.job_overview(ui));
        if self.parts.is_empty() && self.result.sheets.is_empty() && self.tube_parts().is_empty() {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(th().panel)).show(ui, |ui| {
                ui.add_space(36.0);
                ui.vertical_centered(|ui| {
                    ui.heading("What are you making?");
                    ui.label("This job can hold both sheet and tube parts.");
                    ui.add_space(14.0);
                    if self.in_tube() {
                        if ui.button("New tube part").clicked() {
                            self.open_tube(None);
                        }
                        if ui.button("Switch to 2D cutting").clicked() {
                            self.switch_workspace(Workspace::Cutting2D);
                        }
                    } else {
                        let add = ui.button("Add sheet part");
                        add_part_menu(self, &add);
                        if ui.button("New tube part").clicked() {
                            self.switch_workspace(Workspace::Tube);
                            self.open_tube(None);
                        }
                    }
                });
            });
            return;
        }
        if self.in_tube() {
            self.tube_jobs(ui);
            return;
        }
        if self.parts.is_empty() && self.result.sheets.is_empty() {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(th().panel)).show(ui, |ui| self.product_list(ui));
            return;
        }
        egui::Panel::bottom("sheet_tabs")
            .frame(egui::Frame::new().fill(th().pane_header).inner_margin(egui::Margin::symmetric(6, 2)))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    use crate::controls::{Mark, view_button};
                    ui.spacing_mut().item_spacing.x = 3.0;
                    if view_button(ui, "List", Mark::List, self.sheet_tab == SheetTab::List).clicked() {
                        self.sheet_tab = SheetTab::List;
                    }
                    if view_button(ui, "Tiles", Mark::Tiles, self.sheet_tab == SheetTab::View).clicked() {
                        self.sheet_tab = SheetTab::View;
                    }
                });
            });
        // The product list is the main work; the sheet thumbnails get what
        // one row of cards needs (drag the edge for more).
        egui::Panel::bottom("sheet_area")
            .resizable(true)
            .default_size(240.0)
            .min_size(180.0)
            .frame(egui::Frame::new().fill(th().panel))
            .show(ui, |ui| self.sheet_area(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(th().panel))
            .show(ui, |ui| self.product_list(ui));
    }

    /// TU24: one job, with both kinds of work visible and reachable even
    /// before the first part has been added.
    fn job_overview(&mut self, ui: &mut egui::Ui) {
        let w = self.job_work();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&self.job_name).size(18.0).strong().color(th().text_strong));
            egui::Frame::new().fill(th().accent_soft).corner_radius(5).inner_margin(egui::Margin::symmetric(7, 2))
                .show(ui, |ui| ui.label(RichText::new(w.kind).color(th().accent_fg).size(12.0).strong()));
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let tube = self.in_tube();
            if ui.selectable_label(!tube, RichText::new("Sheet parts").strong()).clicked() {
                self.switch_workspace(Workspace::Cutting2D);
            }
            ui.label(part_count(w.sheet_parts, w.sheet_pieces));
            if w.sheets > 0 {
                ui.label(format!("· {}", sheet_count(w.sheets)));
            }
            if self.stale && w.sheets > 0 {
                ui.colored_label(th().warn_fg, "Check nests");
            }
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);
            if ui.selectable_label(tube, RichText::new("Tube parts").strong()).clicked() {
                self.switch_workspace(Workspace::Tube);
            }
            ui.label(part_count(w.tube_parts, w.tube_pieces));
            if w.tube_parts > 0 {
                if let Ok(bars) = self.bar_layout() {
                    ui.label(format!("· {} {}", bars.len(), if bars.len() == 1 { "bar" } else { "bars" }));
                } else if self.bar_settings().is_some() {
                    ui.colored_label(th().warn_fg, "Nest bars again");
                }
            }
        });
    }

    pub(crate) fn open_tube(&mut self, part: Option<usize>) {
        if let Some(i) = part {
            self.pick_tube(i);
        }
        self.tube.full = false;
        self.tube.adding_part = part.is_none();
        self.screen = Screen::Part3D;
        self.tab = crate::Tab::Home;
    }

    fn tube_jobs(&mut self, ui: &mut egui::Ui) {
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
        egui::Panel::bottom("tube_preview").resizable(true).default_size(280.0).min_size(150.0)
            .frame(egui::Frame::new().fill(th().pane_header).inner_margin(egui::Margin::symmetric(14, 10)))
            .show(ui, |ui| {
                let p = &self.tube_parts()[selected];
                let problems = &self.tube.job_checks[selected].1;
                let open = ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&p.name).strong().size(15.0));
                    ui.label(format!("{}  ·  {}  ·  {} mm", p.section.shape.name(), p.section.label(), tube::fmt(p.length)));
                    ui.separator();
                    if problems.is_empty() {
                        ui.colored_label(th().ok_fg, "No feature problems");
                    } else {
                        ui.colored_label(th().warn_fg, format!("{} to review", problems.len()))
                            .on_hover_text(problems.iter().map(|x| x.text.as_str()).collect::<Vec<_>>().join("\n"));
                    }
                    ui.button("Open in Part 3D").clicked()
                }).inner;
                crate::tubeui::job_preview(ui, p);
                if open {
                    self.open_tube(Some(selected));
                }
            });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(th().panel)).show(ui, |ui| {
            pane_header(ui, "Tube parts");
            let mut picked = None;
            egui::ScrollArea::both().id_salt("job_tube_parts").auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 4)).show(ui, |ui| {
                    egui::Grid::new("tube_grid").striped(true).num_columns(8).spacing([24.0, 6.0]).min_row_height(34.0).show(ui, |ui| {
                        ui.style_mut().interaction.selectable_labels = false;
                        crate::widgets::grid_head(ui, ["Reference", "Section (mm)", "Material", "Length (mm)", "Quantity", "Features", "Feature checks", ""],
                            |h| RichText::new(h).strong().color(th().text_dim).size(12.0));
                        for (i, p) in self.tube_parts().iter().enumerate() {
                            let mut row = ui.selectable_label(selected == i, RichText::new(&p.name).strong());
                            let material = crate::engine::material::name_or(p.material, if p.material_name.is_empty() { "?" } else { &p.material_name });
                            for v in [format!("{}  {}", p.section.shape.name(), p.section.label()), material, tube::fmt(p.length), p.qty.to_string(), p.features.len().to_string()] {
                                row |= ui.add(egui::Label::new(v).sense(Sense::click()));
                            }
                            let issues = &self.tube.job_checks[i].1;
                            let label = if issues.is_empty() { RichText::new("Passed").color(th().ok_fg) } else { RichText::new(format!("{} to review", issues.len())).color(th().warn_fg) };
                            row |= ui.add(egui::Label::new(label).sense(Sense::click()));
                            let open = ui.small_button("Part 3D").clicked() || row.double_clicked();
                            if open || row.clicked() {
                                picked = Some((i, open));
                            }
                            ui.end_row();
                        }
                    });
                });
            });
            if let Some((i, open)) = picked {
                if open {
                    self.open_tube(Some(i));
                } else {
                    self.pick_tube(i);
                }
            }
        });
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
        resp.header_response.on_hover_text(format!("{n} job(s) — right-click for New job, New folder, Change name, Delete")).context_menu(|ui| {
            if n > 0 && !cx.searching && cx.local.iter().filter(|&&i| contains(&self.jobs[i])).all(|&i| self.job_record(i).is_none()) {
                menu_pick(ui.button("Move jobs to Saved…").clicked(), ui, act, || Act::SaveFolder(week.into()));
                ui.separator();
            }
            ui.menu_button("New", |ui| {
                menu_pick(action_button(ui, "Folder", Icon::Folder).clicked(), ui, act, || Act::NewFolder);
                menu_pick(ui.button("Job").clicked(), ui, act, || Act::NewJob(week.to_string()));
            });
            ui.separator();
            menu_pick(ui.button("Change name").clicked(), ui, act, || Act::EditFolder(week.to_string()));
            menu_pick(ui.button("Delete").on_hover_text("Only an empty folder can be deleted").clicked(), ui, act, || Act::DeleteFolder(week.to_string()));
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
        labels.add(egui::Label::new(if active { title.strong() } else { title }).truncate().selectable(false));
        labels.add(egui::Label::new(RichText::new(&detail).size(11.0).color(th().text_dim)).truncate().selectable(false));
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
            menu_pick(ui.button("Open").clicked(), ui, &mut act, || open);
            let move_to = match dest {
                Stage::Saved => ui.button("Move to Saved"),
                Stage::Wip => ui.button("Move to WIP"),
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
                menu_pick(ui.button("Copy").clicked(), ui, &mut act, || Act::CopyJob(i));
                menu_pick(ui.button("Change name").clicked(), ui, &mut act, || Act::EditJob(i));
                if self.job_record(i).is_some() {
                    menu_pick(ui.button("Close").on_hover_text("Close here and leave the Library record in its current stage").clicked(), ui, &mut act, || Act::CloseJob(i));
                    menu_pick(ui.button("Discard changes…").on_hover_text("Close without saving edits. The Library record stays in place.").clicked(), ui, &mut act, || Act::DeleteJob(i));
                } else {
                    menu_pick(ui.button("Delete…").clicked(), ui, &mut act, || Act::DeleteJob(i));
                }
            }
            if let Some(e) = entry {
                menu_pick(ui.button("Cut").on_hover_text("Paste into another Library folder").clicked(), ui, &mut act, || Act::Cut(e.id));
            }
        });
        if let Some(note) = entry.and_then(|e| self.in_use_note(e.id)) {
            ui.label(RichText::new(format!("🔒 {note}")).size(11.0).color(th().warn_fg));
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
        ui.add_space(5.0);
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
        self.job_tabs(ui, &list, &mut act);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let clear = !self.job_search.is_empty();
            let w = (ui.available_width() - if clear { 84.0 } else { 56.0 }).max(40.0);
            let search = egui::TextEdit::singleline(&mut self.job_search).hint_text("Find job or folder…");
            if ui.add_sized([w, 24.0], search).changed() {
                ui.ctx().request_repaint();
            }
            if clear && ui.add_sized([24.0, 24.0], job_button("Clear")).on_hover_text("Clear search").clicked() {
                self.job_search.clear();
            }
            if ui.add_sized([51.0, 24.0], job_button("+ New")).on_hover_text("New job in WIP").clicked() {
                act = Some(Act::NewJob(String::new()));
            }
        });
        let out = egui::ScrollArea::vertical().id_salt(("job_stage", self.job_stage.label())).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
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
                ui.menu_button("New", |ui| {
                    menu_pick(action_button(ui, "Folder", Icon::Folder).clicked(), ui, act, || Act::NewFolder);
                    menu_pick(ui.button("Job").clicked(), ui, act, || Act::NewJob(String::new()));
                });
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
            let name = if i == self.cur_job { self.job_name.clone() } else { self.jobs.get(i).map(|j| j.name.clone()).unwrap_or_default() };
            let mut keep = true;
            let linked = self.job_record(i).is_some();
            egui::Window::new(if linked { "Discard changes" } else { "Delete job" }).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ui.ctx(), |ui| {
                if linked {
                    ui.label(format!("Close '{name}' and discard unsaved changes? Its Library record stays in place."));
                } else {
                    ui.label(format!("Delete the job '{name}' with all its sheet parts, nests and tube parts?"));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let confirm = if linked { ui.button("Discard changes") } else { ui.button("Delete") };
                    if confirm.clicked() {
                        self.delete_job(i);
                        keep = false;
                    }
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                });
            });
            if !keep {
                self.confirm_delete_job = None;
            }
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
            ui.set_width(340.0);
            ui.heading(format!("Move {} to {}?", crate::folders::noun(Kind::Job, names.len()), dest.label()));
            ui.strong(path);
            egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                for name in names {
                    ui.label(name);
                }
            });
            if matches!(pending, FolderMove::Local { .. }) {
                ui.label("Each job saves to the Library and books stock as usual. If a save needs attention, earlier saves stand and the rest stay in WIP.");
            } else {
                ui.label("This changes the stage on every PC sharing the Library. The jobs keep their folders and sheet bookings.");
            }
            ui.horizontal(|ui| {
                confirm = ui.button("Move jobs").clicked();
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

    pub fn job_summary_body(&mut self, ui: &mut egui::Ui) {
        if self.in_tube() {
            let w = self.job_work();
            egui::Frame::new().inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.label(RichText::new(&self.job_name).strong().size(15.0));
                ui.label(part_count(w.tube_parts, w.tube_pieces));
                if let Some(p) = self.tube_parts().get(self.shown_tube().unwrap_or(0)) {
                    ui.separator();
                    ui.label(RichText::new(&p.name).strong());
                    ui.label(format!("{} · {} mm", p.section.shape.name(), p.section.label()));
                    ui.label(format!("{} mm long · {} pcs", tube::fmt(p.length), p.qty));
                }
                ui.separator();
                ui.colored_label(th().text_dim, "Create a part program for one design, or open Bars to lay out the full order.");
                ui.label("Programs are for offline review only.");
            });
            return;
        }
        let need: u32 = self.parts.iter().map(|p| p.qty).sum();
        let sheets = self.sheets_cut();
        let parts_area = self.parts_area_cut();
        let util = if sheets > 0 { parts_area / self.total_sheet_area().max(1.0) * 100.0 } else { 0.0 };
        let secs = self.job_seconds();
        egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 2)).show(ui, |ui| {
            // Values that don't fit wrap onto a second line rather than being
            // cut off: a job or part number cut short could pass for another one.
            let label_w = ["Job", "Material", "Sheet", "Products", "Sheets", "Usage", "Cut time", "Nestings changed"]
                .iter()
                .map(|k| ui.painter().layout_no_wrap(k.to_string(), egui::TextStyle::Body.resolve(ui.style()), th().text_dim).size().x)
                .fold(0.0, f32::max);
            let value_w = (ui.available_width() - label_w - 12.0).max(60.0);
            egui::Grid::new("job_sum").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                let row = |ui: &mut egui::Ui, k: &str, v: String| {
                    crate::widgets::grid_row(ui, RichText::new(k).color(th().text_dim), |ui| ui.scope(|ui| {
                        ui.set_max_width(value_w);
                        ui.add(egui::Label::new(RichText::new(&v).strong()).wrap());
                    }));
                };
                row(ui, "Job", self.job_name.clone());
                // GS16: the gas beside the material and thickness.
                row(ui, "Material", format!("{} · {} · {}", crate::engine::material::name_or(self.spec.material, "?"), self.unit().thickness(self.spec.thickness), crate::engine::job_gas(&self.spec, &self.blm).shown()));
                row(ui, "Sheet", self.unit().size(self.spec.w, self.spec.h, 0));
                row(ui, "Products", format!("{} / {} pcs", self.parts.len(), need));
                row(ui, "Sheets", format!("{sheets}"));
                row(ui, "Usage", format!("{util:.1} %"));
                row(ui, "Cut time", {
                    let s = secs.round() as u64;
                    format!("{} min {:02} s", s / 60, s % 60)
                });
                row(ui, "Nestings changed", crate::jobtree::cam_date_label(self.cam_changed));
            });
        });
    }

    fn product_list(&mut self, ui: &mut egui::Ui) {
        pane_header(ui, "Sheet parts");
        if self.parts.is_empty() {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No sheet parts in this job.").color(th().text_dim));
                let r = ui.button("+ Add product");
                add_part_menu(self, &r);
            });
            return;
        }
        // PL1, PL2: a click anywhere on a row picks it (Ctrl or Shift for
        // several), a double-click opens it, a right-click opens its menu.
        let picks = self.picked_products();
        let mut click: Option<(usize, egui::Modifiers)> = None;
        let mut act = None;
        let shot_menu = self.prod_picks.shot_menu;
        let nested: Vec<u32> = (0..self.parts.len()).map(|i| self.placed_of(i) as u32).collect();
        let (machine, thk) = (self.machine_name(), self.unit().thickness(self.spec.thickness));
        // A plain cell that takes clicks for its row.
        let cell = |ui: &mut egui::Ui, t: RichText| ui.add(egui::Label::new(t).sense(Sense::click()));
        egui::ScrollArea::both().id_salt("products").auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
                // The table's width last frame: each row takes clicks all across.
                let width_id = ui.scope_id().with("product_grid_width");
                let width = ui.data(|d| d.get_temp::<f32>(width_id)).unwrap_or(0.0);
                let selected = picks.clone();
                let grid = egui::Grid::new("product_grid").with_row_color(move |row, style| {
                    if row > 0 && selected.binary_search(&(row - 1)).is_ok() {
                        Some(th().accent_soft)
                    } else {
                        (row % 2 == 1).then_some(style.visuals.faint_bg_color)
                    }
                }).num_columns(11).spacing([22.0, 6.0]).min_row_height(34.0).show(ui, |ui| {
                    // Clicks pick rows, so no cell's text is picked instead.
                    ui.style_mut().interaction.selectable_labels = false;
                    crate::widgets::grid_head(ui, ["", "Reference", "Machine", "Material", "Thickness", "Quantity", "Labor ticket", "Priority", "Pending quantity", "Nested", "Technology"], |h| RichText::new(h).strong().color(th().text_dim).size(12.0));
                    for (i, p) in self.parts.iter().enumerate() {
                        let picked = picks.binary_search(&i).is_ok();
                        // The whole row, the gaps between its cells too, under
                        // the cells (they come after it), with an id of its own:
                        // where the row's stripe is (34 high, half the 6 between).
                        let across = Rect::from_min_size(ui.cursor().min, Vec2::new(width, 34.0)).expand2(Vec2::new(2.0, 3.0));
                        // The id names the product: a menu left open closes when
                        // another product moves into the row (a reload).
                        let mut row = ui.interact(across, ui.scope_id().with(("product_row", i, &p.name)), Sense::click());
                        let (r, thumb) = ui.allocate_exact_size(Vec2::new(80.0, 30.0), Sense::click());
                        let (check, picture) = r.split_left_right_at_x(r.left() + 16.0);
                        if picked {
                            crate::controls::Mark::Check.paint(ui.painter(), check, th().accent_fg, th().accent_fg);
                        }
                        part_thumb(ui.painter(), p, picture.shrink(2.0), 0.5, th().card);
                        row |= thumb;
                        row |= ui.selectable_label(picked, RichText::new(&p.name).strong());
                        row |= cell(ui, RichText::new(&machine));
                        row |= cell(ui, RichText::new(crate::engine::material::name_or(self.spec.material, "?")));
                        row |= cell(ui, RichText::new(&thk));
                        row |= cell(ui, RichText::new(format!("{}", p.qty)));
                        row |= cell(ui, RichText::new(format!("{}", 101 + i)));
                        row |= cell(ui, RichText::new("0"));
                        let pend = p.qty.saturating_sub(nested[i]);
                        // Only parts still waiting stand out; 0 left is plain text.
                        row |= if pend == 0 {
                            cell(ui, RichText::new("0").color(th().text_dim))
                        } else {
                            chip(ui, &format!("{pend}"), th().warn_bg, th().warn_fg).interact(Sense::click())
                        };
                        row |= cell(ui, RichText::new(format!("{}", nested[i])));
                        row |= match p.tech {
                            Some(_) => chip(ui, &cut_settings(p), th().accent_soft, th().accent_fg).interact(Sense::click()),
                            None => cell(ui, RichText::new("Automatic").color(th().text_dim)),
                        };
                        ui.end_row();
                        let row = row.on_hover_text("Double-click to open it · Ctrl+click or Shift+click picks several · Right-click: Open part, Delete product");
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
                    }
                });
                ui.data_mut(|d| d.insert_temp(width_id, grid.response.rect.width()));
            });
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
        let rows = self.sheet_groups().len();
        pane_header(ui, &format!("Sheet nests: {rows} / Sheets: {n}"));
        if n == 0 {
            ui.add_space(16.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Not nested yet.").color(th().text_dim));
                if ui.add(egui::Button::new(RichText::new("Nest all").color(Color32::WHITE).strong()).fill(th().accent)).clicked() {
                    self.run_nesting();
                }
            });
            return;
        }
        match self.sheet_tab {
            SheetTab::View => self.sheet_thumbs(ui),
            SheetTab::List => self.sheet_table(ui),
        }
    }

    fn sheet_thumbs(&mut self, ui: &mut egui::Ui) {
        let mut pick = None;
        let mut open = false;
        egui::ScrollArea::vertical().id_salt("sheet_thumbs").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_space(8.0);
                ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                for (i, copies) in self.sheet_groups() {
                    let sheet = &self.result.sheets[i];
                    let (slot, resp) = ui.allocate_exact_size(Vec2::new(200.0, 136.0), Sense::click());
                    let hover = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
                    let card = slot.translate(Vec2::new(0.0, -2.0 * hover));
                    // A card scrolled out of view draws nothing (its shadow
                    // reaches at most a few points past the slot).
                    if ui.is_rect_visible(slot.expand(8.0)) {
                        let p = ui.painter();
                        p.rect_filled(card.translate(Vec2::new(0.0, 2.0 + 2.0 * hover)), CornerRadius::same(10), Color32::from_black_alpha((th().shadow as f32 * (0.6 + hover)) as u8));
                        p.rect_filled(card, CornerRadius::same(10), th().card);
                        let sel = i == self.cur_sheet;
                        p.rect_stroke(card, CornerRadius::same(10), if sel { Stroke::new(2.0, th().accent) } else { Stroke::new(1.0, th().border) }, egui::StrokeKind::Inside);
                        // Mini sheet
                        let area = Rect::from_min_max(card.min + Vec2::new(10.0, 10.0), Pos2::new(card.right() - 10.0, card.bottom() - 34.0));
                        let fs = self.sheet_spec(i);
                        let s = (area.width() / fs.w as f32).min(area.height() / fs.h as f32);
                        let sw = fs.w as f32 * s;
                        let sh = fs.h as f32 * s;
                        let srect = Rect::from_center_size(area.center(), Vec2::new(sw, sh));
                        p.rect_filled(srect, CornerRadius::same(2), th().sheet);
                        let o = srect.left_bottom();
                        for pl in sheet {
                            let part = &self.parts[pl.part];
                            paint_part(
                                p,
                                part,
                                &crate::view::Map::scaled(o, s, srect).then(|q| pl.map(q)),
                                part_color(part.color),
                                Stroke::NONE,
                                th().sheet,
                            );
                        }
                        // Original marks the picture of a modified nesting (MECHANICS.md "Mechanics read from the original" #5).
                        if self.stale {
                            p.rect_filled(srect, CornerRadius::same(2), with_alpha(th().card, 150));
                            let badge = Rect::from_min_size(srect.left_top() + Vec2::new(4.0, 4.0), Vec2::new(62.0, 18.0));
                            p.rect_filled(badge, CornerRadius::same(9), th().warn_bg);
                            p.text(badge.center(), Align2::CENTER_CENTER, "Modified", FontId::proportional(11.0), th().warn_fg);
                        }
                        if copies > 1 {
                            let badge = Rect::from_min_size(Pos2::new(srect.right() - 34.0, srect.top() + 4.0), Vec2::new(30.0, 18.0));
                            p.rect_filled(badge, CornerRadius::same(9), th().accent);
                            p.text(badge.center(), Align2::CENTER_CENTER, format!("×{copies}"), FontId::proportional(11.0), Color32::WHITE);
                        }
                        let (u, _, _) = self.sheet_usage(i);
                        p.text(Pos2::new(card.left() + 12.0, card.bottom() - 16.0), Align2::LEFT_CENTER, format!("Sheet {}", i + 1), FontId::proportional(13.0), th().text_strong);
                        p.text(Pos2::new(card.right() - 12.0, card.bottom() - 16.0), Align2::RIGHT_CENTER, format!("{} parts · {u:.0}%", sheet.len()), FontId::proportional(11.5), th().text_dim);
                    }
                    let resp = resp.on_hover_text("Double-click to open on the nesting screen");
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

    fn sheet_table(&mut self, ui: &mut egui::Ui) {
        let mut pick = None;
        let mut open = false;
        let un = self.unit();
        let machine = self.machine_name();
        egui::ScrollArea::both().id_salt("sheet_list").auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                egui::Grid::new("sheet_grid").striped(true).num_columns(14).spacing([20.0, 5.0]).show(ui, |ui| {
                    let sfx = un.suffix();
                    let heads = [format!("Thickness {sfx}"), format!("Length {sfx}"), format!("Width {sfx}"), format!("Max X {sfx}"), format!("Max Y {sfx}")];
                    crate::widgets::grid_head(ui, ["Nesting", "Sheet", "Material", &heads[0], &heads[1], &heads[2], "Parts", "Quantity", "Usage %", "Remnant %", &heads[3], &heads[4], "Weight kg", "Machine"], |h| RichText::new(h).strong().color(th().text_dim).size(12.0));
                    for (i, copies) in self.sheet_groups() {
                        let (u, rem, _) = self.sheet_usage(i);
                        let (mx, my) = self.sheet_extent(i);
                        let nest_ref = format!("{}-{:02}", self.job_name, i + 1);
                        let r = ui.selectable_label(i == self.cur_sheet, RichText::new(nest_ref).strong());
                        if r.clicked() {
                            pick = Some(i);
                        }
                        if r.double_clicked() {
                            pick = Some(i);
                            open = true;
                        }
                        let f = self.result.format(i, &self.spec);
                        let sheet_ref = if f.stock_ref.is_empty() { format!("{}{}-{:.0}x{:.0}", crate::engine::material::short_code(self.spec.material), self.spec.thickness, f.w, f.h) } else { f.stock_ref.clone() };
                        ui.label(sheet_ref);
                        ui.label(crate::engine::material::name_or(self.spec.material, "?"));
                        ui.label(un.num(self.spec.thickness));
                        ui.label(un.num_dp(f.w, 0));
                        ui.label(un.num_dp(f.h, 0));
                        ui.label(format!("{}", self.result.sheets[i].len()));
                        ui.label(format!("{copies}"));
                        ui.label(format!("{u:.1}"));
                        ui.label(format!("{rem:.1}"));
                        ui.label(un.num_dp(mx, 1));
                        ui.label(un.num_dp(my, 1));
                        ui.label(format!("{:.1}", cnc::weight_kg(self.spec.material, f.area_mm2(), self.spec.thickness)));
                        ui.label(&machine);
                        ui.end_row();
                    }
                });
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
            let pcs: u32 = picked.iter().map(|&i| self.parts[i].qty).sum();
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
        let need: u32 = self.parts.iter().map(|p| p.qty).sum();
        ui.horizontal(|ui| {
            ui.label(format!("Sheet parts: {} / Total Qty: {}", self.parts.len(), need));
            ui.separator();
            ui.label(format!("Sheets: {}", self.sheets_cut()));
            ui.separator();
            let line = self.selection_line();
            if !line.is_empty() {
                let width = (ui.available_width() - 240.0).max(80.0);
                ui.scope(|ui| {
                    ui.set_max_width(width);
                    ui.add(egui::Label::new(RichText::new(&line).monospace().color(th().text_strong)).truncate()).on_hover_text(line);
                });
                ui.separator();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(self.unit().suffix());
                ui.separator();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(&self.status).color(th().text_dim)).truncate()).on_hover_text(&self.status);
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
            fn walk(s: &egui::Shape, text: &str) -> Option<Pos2> {
                match s {
                    egui::Shape::Text(x) if x.galley.text() == text => Some(x.pos + x.galley.rect.center().to_vec2()),
                    egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, text)),
                    _ => None,
                }
            }
            self.out.as_ref()?.shapes.iter().find_map(|c| walk(&c.shape, text))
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
