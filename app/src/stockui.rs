//! The sheet stock in the app: nesting from stock, keeping stock right when a
//! job is saved, turning remnant lines into stock remnants, and the Sheet stock
//! window (the original's Sheet selection dialog and Sheets manager, manual
//! pp. 535–539, with the Do All and Sheet Remnants options, pp. 209–213, 556).

use crate::engine::material::nearest_name;
use crate::engine::stockflow::{self, InventoryEdit, StockUse};
use crate::nest::{self, SheetFormat};
use crate::stock::{self, Criteria, EffMode, Item, Order, Stock};
use crate::stockpics;
use crate::theme::th;
use crate::widgets::{grid_head, grid_row, hrow, pick_list};
use std::collections::BTreeMap;
use crate::App;
use crate::design::{self, Tone};
use eframe::egui;
use egui::{Color32, RichText, Stroke};

/// Options are separate destinations, so Remnant options and Drop sizes
/// can open the controls they name without searching a long form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StockPage {
    #[default]
    Stock,
    Nesting,
    Remnants,
    Line,
    Drops,
}

/// The Sheet stock window's state.
pub struct StockUi {
    pub open: bool,
    pub stock: Stock,
    pub loaded: bool,
    /// What the material shelf on the left picks; None until the window
    /// opens, then the open job's material and thickness.
    pub shelf: Option<Shelf>,
    /// The list as picture cards instead of the table.
    pub cards: bool,
    /// Part of a reference to look for.
    pub find: String,
    pub crit: Criteria,
    pub sel: Option<String>,
    pub qty_step: i32,
    removal: Option<(Item, InventoryEdit)>,
    pub new_item: Item,
    pub creating: bool,
    pub msg: String,
    pub page: StockPage,
    /// What the last "use" did (text, went well), shown under the buttons.
    pub note: Option<(String, bool)>,
    /// Why the stock can't be listed: the Library can't be reached or holds
    /// no Library (LB11, LB12). Shown instead of an empty list.
    pub unreachable: Option<String>,
}

impl Default for StockUi {
    fn default() -> Self {
        StockUi {
            open: false,
            stock: Stock::default(),
            loaded: false,
            shelf: None,
            cards: false,
            find: String::new(),
            crit: Criteria::everything(),
            sel: None,
            qty_step: 1,
            removal: None,
            new_item: Item::sheet("", 0, 3.0, 3000.0, 1500.0, 1),
            creating: false,
            msg: String::new(),
            page: StockPage::Stock,
            note: None,
            unreachable: None,
        }
    }
}

impl StockUi {
    // UX11: reset both the reference and material searches. The previous
    // selection is still useful after it becomes visible again.
    fn show_everything(&mut self, ctx: &egui::Context) {
        self.shelf = Some(Shelf::All);
        self.find.clear();
        self.crit = Criteria::everything();
        crate::matpick::set_find_text(ctx, "shelf", "");
    }
}

impl App {
    /// What nesting from stock needs from the open job (engine::stockflow).
    /// The remnants this job cut itself are never nested on again.
    pub fn stock_use(&self) -> StockUse<'_> {
        StockUse { dir: self.library_dir(), st: &self.cfg.stock, held: &self.held, exclude: self.result.formats.iter().flat_map(|f| f.made.iter().cloned()).collect() }
    }

    /// The marks on sheet `i` that belong to no part: its own (BL87), then
    /// the automatic marks on its remnants (RF9–RF10).
    pub fn remnant_marks(&self, i: usize) -> Vec<Vec<nest::P>> {
        if let Some(marks) = self.marks_without_stock(i) {
            return marks;
        }
        stockflow::remnant_marks(&Stock::load_cached(&self.library_dir()), &self.job_sheets(), &self.result.formats, i, &self.cfg.stock)
    }

    /// Sheet `i`'s marks where they are known without the stock: none on a
    /// punch, and the sheet's own (BL87) with marking off or no remnant line
    /// on the sheet (as `stockflow::remnant_marks` asks first). None when the
    /// stock has to be read.
    fn marks_without_stock(&self, i: usize) -> Option<Vec<Vec<nest::P>>> {
        if self.spec.machine == crate::machine::MachineKind::Punch {
            return Some(vec![]);
        }
        let on_remnants = self.cfg.stock.mark.on && self.cut_lines.get(i).is_some_and(|v| v.iter().any(|l| l.kind == crate::cutoff::CutKind::Remnant));
        (!on_remnants).then(|| self.result.formats.get(i).map_or_else(Vec::new, |f| f.marks.clone()))
    }

    /// `remnant_marks` for drawing the sheet, every frame: the stock is
    /// looked at again (the Library folder and the stock file) at most once
    /// a second (a frame is asked for then, so the window never keeps an
    /// old mark longer), and at once when the folder or the job's booked
    /// sheets change. Programs take `remnant_marks`, which always looks.
    pub fn remnant_marks_shown(&self, ctx: &egui::Context, i: usize) -> Vec<Vec<nest::P>> {
        if let Some(marks) = self.marks_without_stock(i) {
            return marks;
        }
        type Key = (std::path::PathBuf, BTreeMap<String, i32>);
        #[derive(Clone)]
        struct Memo(Key, f64, std::sync::Arc<Stock>);
        let key: Key = (self.library_dir(), self.held.clone());
        let now = ctx.input(|i| i.time);
        let id = egui::Id::unique("remnant_marks_stock");
        let stock = match ctx.data(|d| d.get_temp::<Memo>(id)).filter(|m| m.0 == key && now - m.1 < 1.0) {
            Some(m) => {
                // A frame when it's due to be looked at again, so a change
                // made meanwhile is drawn within the second, mouse moved or not.
                ctx.request_repaint_after(std::time::Duration::from_secs_f64((1.0 - (now - m.1)).max(0.0)));
                m.2
            }
            None => {
                let s = std::sync::Arc::new(Stock::load_cached(&key.0));
                ctx.data_mut(|d| d.insert_temp(id, Memo(key, now, s.clone())));
                s
            }
        };
        stockflow::remnant_marks(&stock, &self.job_sheets(), &self.result.formats, i, &self.cfg.stock)
    }

    fn job_sheets(&self) -> stockflow::JobSheets<'_> {
        stockflow::JobSheets { name: &self.job_name, parts: &self.parts, spec: &self.spec, sheets: &self.result.sheets, cut_lines: &self.cut_lines, material_name: crate::engine::material::program_name_or_name(self.spec.material), read_name: crate::engine::material::read_name(self.spec.material, &self.job_material_names) }
    }

    /// The Library folder as whoever works at this window, without setting
    /// anything up: stock changes are signed with it (SV9).
    pub fn library_at(&self) -> crate::library::Library {
        crate::library::Library::at(&self.library_dir(), &self.who, &self.clock)
    }

    /// Before a job is written: put new remnants in stock and settle what the
    /// job holds. Returns a note for the status line ("" when nothing changed).
    pub fn stock_on_save(&mut self) -> String {
        let names = self.remnant_names.take();
        self.result.normalise(&self.spec);
        let lib = self.library_at();
        let (mut formats, mut held) = (std::mem::take(&mut self.result.formats), std::mem::take(&mut self.held));
        let note = stockflow::on_save(&lib, &self.job_sheets(), &mut formats, &mut held, &self.cfg.stock, false, names.as_ref());
        (self.result.formats, self.held) = (formats, held);
        self.stockui.loaded = false;
        if note.is_empty() { String::new() } else { format!(" — {note}.") }
    }

    /// The new remnants as rows for the naming window, with suggested references.
    pub fn remnant_rows(&mut self) -> Vec<NameRow> {
        self.result.normalise(&self.spec);
        // Overwrite (LB9) books this job as a new one once the save is under
        // the write lock: every remnant it stores is new, so each is named.
        if self.libui.overwrite.as_ref().is_some_and(|o| Some(o.id) == self.job_lib_id) {
            let mut formats = self.result.formats.clone();
            stockflow::forget_booking(&mut formats, &mut Default::default());
            return stockflow::remnant_rows(&self.library_dir(), &self.job_sheets(), &formats, &self.cfg.stock, false);
        }
        stockflow::remnant_rows(&self.library_dir(), &self.job_sheets(), &self.result.formats, &self.cfg.stock, false)
    }

    /// The stock item `reference`; when it isn't in stock the status line says so.
    fn stock_item(&mut self, reference: &str) -> Option<Item> {
        Stock::load(&self.library_dir()).ok().and_then(|s| s.get(reference).cloned()).or_else(|| {
            self.status = format!("Sheet {reference} isn't in stock.");
            None
        })
    }

    /// Put a stock item on the current sheet (Nesting → Sheets → New). The
    /// parts on it stay if they fit. A whole sheet (not a remnant) becomes
    /// the job's sheet too: Nest all nests on its size from then on (ST18).
    pub fn use_stock_item_on_sheet(&mut self, reference: &str) {
        let Some(it) = self.stock_item(reference) else { return };
        if it.material != self.spec.material || (it.thickness - self.spec.thickness).abs() > stock::TOL {
            self.status = format!("Sheet {reference} is {}; this job is {}.", self.mat_thk(it.material, it.thickness), self.mat_thk(self.spec.material, self.spec.thickness));
            return;
        }
        // SR4: the sheet needs a stock sheet for every cycle it is cut (a
        // job's first sheet: one), unless sheets with no stock left are allowed.
        let k = self.cur_sheet;
        if !self.cfg.stock.allow_no_stock {
            let (free, runs) = stockflow::free_for_sheet(&it, &self.held, &self.result.formats, self.result.sheets.len(), k);
            if free < runs {
                self.status = if runs > 1 {
                    format!("Sheet {} is cut {runs} times, but only {free} of {reference} are free for it — lower its cycles first, or add sheets to stock.", k + 1)
                } else {
                    format!("{reference} has none left in stock for this job — add sheets to stock, or turn on \"Use sheets with no stock left\".")
                };
                self.stockui.note = Some((self.status.clone(), false));
                return;
            }
        }
        self.checkpoint();
        let f = SheetFormat::from_stock(&it);
        let was = (self.spec.w, self.spec.h, self.spec.pick);
        let picked = self.spec.pick_format(&f) && (self.spec.w, self.spec.h, self.spec.pick) != was;
        if self.result.sheets.is_empty() {
            // ST17, JS7: a sheet added by hand, kept while empty so parts can
            // be put on it, and filled first by Nest all.
            self.result.push_sheet(SheetFormat { own: true, ..f });
            self.cur_sheet = 0;
            self.empty_sheet_kept = Some(0);
        } else {
            self.result.normalise(&self.spec);
            // SR1: another sheet under the same layout is still cut as often;
            // a sheet added by hand stays one (JS7).
            let (cycles, own) = (self.result.formats[self.cur_sheet].cycles, self.result.formats[self.cur_sheet].own);
            self.result.formats[self.cur_sheet] = SheetFormat { cycles, own, ..f };
        }
        let i = self.cur_sheet;
        let misfits = self.result.sheets[i].iter().filter(|p| !self.fits_sheet(p, i)).count();
        self.mark_cam_changed();
        self.refresh();
        self.status = if misfits > 0 { format!("Sheet {} is now {reference}. Outside the sheet · {}. Move the selection or nest again.", i + 1, crate::design::count(misfits, "part")) } else { format!("Sheet {} is now {reference}.", i + 1) };
        if picked {
            let size = self.unit().size(self.spec.w, self.spec.h, 0);
            self.status += &format!(" Nest all now nests on {size} sheets (to let it take any size in stock again: Sheet tab, size list → Any size in stock).");
        }
        self.stockui.note = Some((self.status.clone(), misfits == 0));
    }

    /// A stock item of another material or thickness than the job: switch the
    /// job to the item's material and thickness, then use it as a double-click
    /// would (ST16). With parts nested the usual question comes first and the
    /// item isn't used yet; the window says so.
    pub fn use_stock_switching(&mut self, reference: &str) {
        let Some(it) = self.stock_item(reference) else { return };
        let before = self.spec.clone();
        // MA17: the sheet's material name goes with its id, also when the
        // switch waits for the question about the nested sheets.
        crate::engine::material::remember_read(&mut self.job_material_names, it.material, &it.material_name);
        self.spec.material = it.material;
        self.spec.thickness = it.thickness;
        self.after_material_edit(before);
        if self.spec.material != it.material || (self.spec.thickness - it.thickness).abs() > stock::TOL {
            let w = format!("Answer the question about the nested sheets first, then use {reference}.");
            self.stockui.note = Some((w, false));
            return;
        }
        self.use_stock_default(reference);
    }

    /// How many parts on the shown sheet would not fit on a stock item.
    pub fn stock_misfits(&self, it: &Item) -> usize {
        misfits(self.result.sheets.get(self.cur_sheet).map_or(&[][..], |v| &v[..]), &self.spec, it)
    }

    /// Double-click on a stock row: the main button's action — use it, or
    /// when parts would no longer fit, use it and re-nest (all or nothing).
    pub fn use_stock_default(&mut self, reference: &str) {
        let Some(it) = self.stock_item(reference) else { return };
        let why = if it.material != self.spec.material || (it.thickness - self.spec.thickness).abs() > stock::TOL {
            Some(format!("{reference} is {}; this job is {}.", self.mat_thk(it.material, it.thickness), self.mat_thk(self.spec.material, self.spec.thickness)))
        } else if !self.cfg.stock.allow_no_stock && {
            // SR4: what the job holds counts as free; one for every cycle.
            let (free, need) = stockflow::free_for_sheet(&it, &self.held, &self.result.formats, self.result.sheets.len(), self.cur_sheet);
            free < need
        } {
            Some(format!("Not enough of {reference} is left in stock for sheet {}.", self.cur_sheet + 1))
        } else {
            None
        };
        if let Some(w) = why {
            self.status = w.clone();
            self.stockui.note = Some((w, false));
        } else if self.stock_misfits(&it) > 0 {
            self.use_stock_and_renest(reference);
        } else {
            self.use_stock_item_on_sheet(reference);
        }
    }

    /// Put a stock item on the shown sheet and nest that sheet's parts on it
    /// again — all or nothing: if they can't all fit, the sheet stays as it
    /// was and the message says why.
    pub fn use_stock_and_renest(&mut self, reference: &str) {
        let before = self.undo.len();
        self.use_stock_item_on_sheet(reference);
        if self.undo.len() == before {
            return; // not used (wrong material, not in stock): its message stands
        }
        let i = self.cur_sheet;
        let f = self.result.format(i, &self.spec);
        match crate::engine::renest_sheet(&self.parts, &self.spec, &self.result.sheets[i], &f, self.group_nest) {
            Ok(_) => {
                self.renest_sheet();
                self.stockui.note = Some((format!("✔ Sheet {} is now {reference}, and all its parts were nested on it again.", i + 1), true));
            }
            Err(e) => {
                self.undo();
                self.redo.pop();
                self.status = format!("Nothing changed — {reference} can't hold all the parts of sheet {}: {e} Pick a bigger sheet, or use it and Nest all to spread the parts over more sheets.", i + 1);
                self.stockui.note = Some((self.status.clone(), false));
            }
        }
    }

    pub(crate) fn stock_reload(&mut self) {
        let dir = self.library_dir();
        self.stockui.loaded = true;
        // Unreachable, not empty (LB11): nothing is read or made.
        if let Err(e) = crate::library::usable(&dir) {
            self.stockui.stock = Stock::default();
            self.stockui.unreachable = Some(e);
            return;
        }
        self.stockui.unreachable = None;
        match Stock::load(&dir) {
            Ok(s) => {
                self.stockui.stock = s;
                self.stockui.msg.clear();
            }
            Err(e) => self.stockui.msg = e,
        }
    }

    /// Change the stock file and refresh the window; errors go to its message line.
    fn stock_change(&mut self, f: impl FnOnce(&mut Stock) -> Result<(), String>) {
        match Stock::update(&self.library_at(), |s| f(s)) {
            Ok(()) => self.stock_reload(),
            Err(e) => self.stockui.msg = e,
        }
    }

    /// UX11: ordinary adjustments stay one click. A removal names the
    /// actual sheet or remnant, including one reached by reducing to zero.
    pub(crate) fn edit_inventory(&mut self, item: Item, change: InventoryEdit) {
        if change.removes(&item) {
            self.stockui.removal = Some((item, change));
        } else {
            self.apply_inventory(&item, change);
        }
    }

    fn apply_inventory(&mut self, item: &Item, change: InventoryEdit) {
        let result = Stock::update(&self.library_at(), |stock| change.apply(stock, item));
        self.stock_reload();
        let su = &mut self.stockui;
        su.note = None;
        if su.unreachable.is_none() && su.msg.is_empty() && su.stock.get(&item.reference).is_none() {
            su.sel = None;
        }
        match result {
            Ok(()) if change.removes(item) => self.status = format!("Removed {} from stock.", item.reference),
            Ok(()) => self.status = format!("Updated the stock count for {}.", item.reference),
            Err(e) if su.msg.is_empty() => su.msg = e,
            Err(_) => {}
        }
    }

    fn confirm_inventory(&mut self, ctx: &egui::Context, using: &BTreeMap<String, i32>) {
        let Some((it, edit)) = &self.stockui.removal else { return };
        let u = self.unit();
        let mut detail = format!("{}  ·  {} {}  ·  {}  ·  {} on hand",
            it.kind.label(), nearest_name(it.material), u.thickness(it.thickness), u.size(it.length, it.width, 0), it.qty);
        let used = using.get(&it.reference).copied().unwrap_or(0);
        let booked = self.held.get(&it.reference).copied().unwrap_or(0);
        if used > 0 || booked > 0 {
            detail.push_str(&format!("\nThis job · {used} in the layout · {booked} booked from stock"));
        }
        let effect = match edit {
            InventoryEdit::Adjust(n) => format!("The new quantity would be {}. This removes the stock record from the Library for everyone.", it.qty.saturating_add(*n)),
            InventoryEdit::Remove => "This removes the entire stock record from the Library for everyone.".into(),
        };
        if let Some(remove) = design::removal(ctx, "remove_stock", "Remove this stock item?", &it.reference, &detail, &effect,
            |ui| design::danger(ui, "Remove from stock"))
        {
            if let Some((item, edit)) = self.stockui.removal.take() && remove {
                self.apply_inventory(&item, edit);
            }
        }
    }

    pub fn stock_window(&mut self, ctx: &egui::Context) {
        if !self.stockui.open {
            // Closed (its X or the ribbon): it opens on the job's material
            // and thickness again next time.
            self.stockui.shelf = None;
            self.stockui.removal = None;
            return;
        }
        if !self.stockui.loaded {
            self.stock_reload();
        }
        let mut open = self.stockui.removal.is_some() || self.stockui.creating || !design::escape(ctx, "sheet_stock");
        let mut action: Option<Box<dyn FnOnce(&mut App)>> = None;
        let (mat, thk) = (self.spec.material, self.spec.thickness);
        let u = self.cfg.nesting.units;
        let job_mat = self.mat_thk(mat, thk);
        // What the open job uses now, and held at its last save.
        let using = stockflow::sheets_used(&self.result.formats, self.result.sheets.len());
        let held = self.held.clone();
        let clock = self.clock.clone();
        design::window(ctx, "sheet_stock", "Sheet stock", [1160.0, 720.0], [730.0, 408.0]).open(&mut open).show(ctx, |ui| {
            design::window_body(ui);
            ui.horizontal_wrapped(|ui| {
                let page = &mut self.stockui.page;
                if design::tab(ui, "Stock", *page == StockPage::Stock).clicked() { *page = StockPage::Stock; }
                if design::tab(ui, "Nesting options", *page == StockPage::Nesting).clicked() { *page = StockPage::Nesting; }
                if design::tab(ui, "Sheet remnants", *page == StockPage::Remnants).clicked() { *page = StockPage::Remnants; }
                if design::tab(ui, "Cutting line", *page == StockPage::Line).clicked() { *page = StockPage::Line; }
                if design::tab(ui, "Standard drops", *page == StockPage::Drops).clicked() { *page = StockPage::Drops; }
                ui.separator();
                ui.label(design::secondary(format!("Job · {job_mat}"))).on_hover_text(Stock::file(&self.library_dir()).display().to_string());
            });
            ui.separator();
            let page = self.stockui.page;
            if page != StockPage::Stock {
                let out = egui::ScrollArea::vertical().id_salt(("stock_opts", page)).auto_shrink([false, false]).show(ui, |ui| {
                    design::form_spacing(ui);
                    stock_options(ui, &mut self.cfg.stock, u, page);
                });
                crate::ui_parts::fade_if_more(ui, &out);
                return;
            }
            // The Library can't be reached: said so, not an empty list (LB11).
            if let Some(e) = self.stockui.unreachable.clone() {
                ui.add_space(12.0);
                let (again, folder) = crate::libui::unreachable_note(ui, &e);
                if again {
                    action = Some(Box::new(|app: &mut App| {
                        // LB18: asked again now.
                        crate::library::look_again(&app.library_dir());
                        app.stockui.loaded = false;
                    }));
                }
                if folder {
                    action = Some(Box::new(|app: &mut App| app.open_settings_at(crate::settings_ui::Section::Folders, "Library folder")));
                }
                return;
            }
            let su = &mut self.stockui;
            if !su.msg.is_empty() && !su.creating {
                design::message(ui, Tone::Danger, &su.msg);
            }
            let shelf = *su.shelf.get_or_insert(Shelf::Thickness(mat, thk));
            let cur = self.cur_sheet;
            let allow_empty = self.cfg.stock.allow_no_stock;
            let refs = self.cfg.stock.with_references;
            let on_cur: &[crate::nest::Placed] = self.result.sheets.get(cur).map_or(&[][..], |v| &v[..]);
            let (formats, n_sheets) = (&self.result.formats, self.result.sheets.len());
            let spec = &self.spec;
            let find_reference = !su.stock.items.is_empty() && design::find_requested(ui);
            let height = ui.available_height().max(220.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(SHELF_W + 18.0);
                    design::inset(ui, "Materials", |ui| {
                        egui::ScrollArea::vertical().id_salt("stock_filters").max_height((height - 50.0).max(132.0))
                            .auto_shrink([false, true]).show(ui, |ui| material_shelf(ui, su, mat, thk, u));
                    });
                });
                ui.vertical(|ui| {
                    // A new shelf starts with the shelf name and filters in view.
                    let mut workspace = egui::ScrollArea::vertical().id_salt("stock_workspace").auto_shrink([false, false]);
                    if su.shelf != Some(shelf) { workspace = workspace.vertical_scroll_offset(0.0); }
                    let shelf = su.shelf.unwrap_or(shelf);
                    workspace.show(ui, |ui| {
                        let top = ui.next_widget_position();
                        let prior = su.find.clone();
                        let mut rows = shelf_rows(&su.stock, &su.crit, shelf, &su.find);
                        let mut enter = false;
                        let mut inventory = false;
                        let compact = height < 560.0;
                        let jump = compact && su.sel.as_deref().is_some_and(|r| su.stock.get(r).is_some());
                        let job_txt = |r: &str| match (using.get(r).copied().unwrap_or(0), held.get(r).copied().unwrap_or(0)) {
                            (0, 0) => String::new(),
                            (u, h) if u == h => format!("{u}"),
                            (u, h) => format!("{u} (saved {h})"),
                        };
                        let narrow = ui.available_width() < if compact { 830.0 } else { 752.0 };
                        design::inset(ui, "", |ui| {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(egui::vec2(52.0, 28.0), egui::Sense::hover());
                                match shelf {
                                    Shelf::All => stockpics::paint_all_swatch(ui.painter(), r),
                                    Shelf::Material(m) | Shelf::Thickness(m, _) => stockpics::paint_swatch(ui.painter(), r, m),
                                }
                                let title = match shelf {
                                    Shelf::All => "All materials".to_string(),
                                    Shelf::Material(m) => format!("{} · every thickness", nearest_name(m)),
                                    Shelf::Thickness(m, t) => format!("{} {}{}", nearest_name(m), u.thickness(t), if m == mat && (t - thk).abs() <= stock::TOL { "  (this job)" } else { "" }),
                                };
                                let plates: i64 = rows.iter().map(|i| i64::from(i.qty.max(0))).sum();
                                let kg: f64 = rows.iter().map(|i| i.weight_kg() * i.qty.max(0) as f64).fold(0.0, |kg, item| kg + item);
                                ui.vertical(|ui| {
                                    let room = (ui.available_width() - if narrow { 130.0 } else { 410.0 }).max(175.0);
                                    ui.set_max_width(room);
                                    ui.add(egui::Label::new(design::heading(ui, &title, 15.0)).truncate());
                                    if rows.is_empty() {
                                        ui.label(design::secondary(if su.stock.items.is_empty() { "No stock in this Library" } else { "No matching stock" }));
                                    } else {
                                        ui.label(design::secondary(format!("{} listed · {plates} on hand · ≈ {kg:.0} kg", rows.len())));
                                    }
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if !rows.is_empty() && design::primary(ui, "+ New sheet", true).on_hover_text("Add a sheet with the material and thickness picked on the left").clicked() {
                                        start_new(su, shelf, mat, thk);
                                    }
                                    if !narrow && !su.stock.items.is_empty() {
                                        (enter, inventory) = stock_views(ui, su, find_reference, jump);
                                    }
                                });
                            });
                            if narrow && !su.stock.items.is_empty() {
                                ui.horizontal(|ui| {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        (enter, inventory) = stock_views(ui, su, find_reference, jump);
                                    });
                                });
                            }
                            if prior != su.find {
                                rows = shelf_rows(&su.stock, &su.crit, shelf, &su.find);
                            }
                            // Enter selects a match for review. Applying it remains explicit.
                            if enter && !su.find.trim().is_empty() {
                                let reference = su.find.trim().to_lowercase();
                                let exact = rows.iter().find(|it| it.reference.to_lowercase() == reference);
                                if let Some(it) = exact.or_else(|| rows.first()) {
                                    su.sel = Some(it.reference.clone());
                                    su.note = None;
                                }
                            }
                            ui.separator();
                            if rows.is_empty() {
                                let total = su.stock.items.len();
                                if total == 0 {
                                    ui.add_space(6.0);
                                    ui.label(design::heading(ui, "Add your first sheet", 16.0));
                                    ui.add(egui::Label::new(design::secondary("Choose a material and thickness on the left. Set the size and quantity when you create the sheet.")).wrap());
                                } else {
                                    // UX11: leave room to see which selection survived the search.
                                    ui.label(design::secondary("Try another reference, material or thickness."));
                                }
                                design::actions(ui, |ui| {
                                    let create = if total == 0 {
                                        design::primary(ui, "Create sheet…", true)
                                    } else {
                                        if design::primary(ui, "Show everything", true).on_hover_text("Clear both searches and show all sheets and remnants, including empty and locked stock.").clicked() {
                                            su.show_everything(ui.ctx());
                                        }
                                        ui.button("Create sheet…")
                                    };
                                    if create.clicked() {
                                        start_new(su, shelf, mat, thk);
                                    }
                                });
                                return;
                            }
                            let ctrl = ui.input(|i| i.modifiers.command);
                            let list_h = (height - if narrow { 342.0 } else { 260.0 }).clamp(if su.cards { CARD_H + 4.0 } else { 116.0 }, 470.0);
                            // A click picks an item; a double-click puts it on the sheet.
                            let mut picked: Option<String> = None;
                            let mut use_now: Option<String> = None;
                            let hint = "Click to pick; double-click to put it on the sheet you're looking at";
                            if su.cards {
                                let mut focus_list = false;
                                let cards = egui::ScrollArea::vertical().id_salt("stock_cards").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                                    let reveal = design::reveal_selection(ui, (&su.sel, &su.find, rows.len()));
                                    let scale = stockpics::common_scale(&rows, egui::vec2(CARD_W - 16.0, CARD_DRAW_H));
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                                        for it in &rows {
                                            let on = su.sel.as_deref() == Some(it.reference.as_str());
                                            let r = stock_card(ui, it, scale, on, shelf, &job_txt(&it.reference), u);
                                            focus_list |= design::reveal_nested_row(ui, &r);
                                            if on && reveal { design::reveal_row(ui, &r); }
                                            let who = if r.hovered() { it.changed_note(&clock) } else { String::new() };
                                            let r = r.on_hover_text(if who.is_empty() { hint.to_string() } else { format!("{who}\n\n{hint}") });
                                            if r.clicked() {
                                                picked = Some(it.reference.clone());
                                            }
                                            if r.double_clicked() {
                                                use_now = Some(it.reference.clone());
                                            }
                                        }
                                        let add = new_card(ui).on_hover_text("Add a sheet to stock, set to the material and thickness picked on the left");
                                        focus_list |= design::reveal_nested_row(ui, &add);
                                        if add.clicked() {
                                            start_new(su, shelf, mat, thk);
                                        }
                                    });
                                });
                                if focus_list {
                                    ui.scroll_to_rect_animation(cards.inner_rect, Some(egui::Align::Center), egui::style::ScrollAnimation::none());
                                }
                            } else {
                                let size = egui::vec2(ui.available_width(), if height < 360.0 { 110.0 } else { list_h.max(124.0) });
                                let choice = ui.allocate_ui(size, |ui| {
                                    ui.set_height(size.y);
                                    stock_table(ui, &rows, su.sel.as_deref(), shelf, u, job_txt, &clock)
                                }).inner;
                                match choice {
                                    Some(StockRow::Select(r)) => picked = Some(r),
                                    Some(StockRow::Use(r)) => use_now = Some(r),
                                    Some(StockRow::Lock(reference, locked)) => {
                                        let listed: Vec<_> = if ctrl { rows.iter().map(|it| it.reference.clone()).collect() }
                                            else { vec![reference] };
                                        action = Some(Box::new(move |app: &mut App| {
                                            app.stock_change(|s| {
                                                for r in &listed { s.set_locked(r, locked); }
                                                Ok(())
                                            })
                                        }));
                                    }
                                    None => {}
                                }
                            }
                            if let Some(r) = picked {
                                su.sel = Some(r);
                                su.note = None;
                            }
                            if let Some(rf) = use_now {
                                // The same as the main button below: when parts would
                                // no longer fit, it re-nests (all or nothing).
                                action = Some(Box::new(move |app: &mut App| app.use_stock_default(&rf)));
                            }
                        });
                        let selected = su.sel.as_deref().and_then(|r| su.stock.get(r).cloned());
                        if rows.is_empty() && selected.is_none() {
                            if let Some((text, ok)) = &su.note {
                                design::message(ui, if *ok { Tone::Good } else { Tone::Warning }, text);
                            }
                            return;
                        }
                        design::inset(ui, "", |ui| {
                            // UX11: keep a filtered selection available, but give clearing
                            // the filter priority over putting a hidden item on the job.
                            let listed = selected.as_ref().is_some_and(|it| rows.iter().any(|other| it.reference == other.reference));
                            if let Some(it) = selected.as_ref().filter(|_| !listed) {
                                let note = format!("Selected outside these filters · {}", it.reference);
                                let (short, _) = design::elide(ui, &note, design::weight(ui, 13.0), ui.available_width() - 24.0);
                                design::badge(ui, Tone::Warning, &short).on_hover_text(note);
                            }
                            if let Some(it) = &selected {
                                let title = format!("{}  ·  {}  ·  {} on hand", it.reference, u.size(it.length, it.width, 0), it.qty);
                                let jt = job_txt(&it.reference);
                                let on_job = if jt.is_empty() { String::new() } else { format!(" · used by this job  {jt}") };
                                let details = format!("{} {} · {} · ≈ {:.1} kg each{on_job}", nearest_name(it.material), u.thickness(it.thickness), u.area(it.area_m2() * 1e6), it.weight_kg());
                                let tiny = height < 408.0;
                                ui.horizontal(|ui| {
                                    let size = if tiny { egui::vec2(42.0, 24.0) } else { egui::vec2(if narrow { 78.0 } else { 116.0 }, 44.0) };
                                    stockpics::item_fit(ui, it, size);
                                    ui.vertical(|ui| {
                                        let label = egui::Label::new(design::heading(ui, &title, 14.0)).truncate().show_tooltip_when_elided(false);
                                        ui.add(label).on_hover_text(format!("{title}\n{details}"));
                                        if !tiny { ui.label(design::secondary(details)); }
                                    });
                                });
                            }
                            // 1. Put the picked item on the sheet you're looking at.
                            // A sheet of another material or thickness can't go on this job's
                            // sheets; it offers to switch the job to it instead (ST16).
                            let other = selected.as_ref().filter(|i| i.material != mat || (i.thickness - thk).abs() > stock::TOL).map(|i| format!("{} {}", nearest_name(i.material), u.thickness(i.thickness)));
                            let why = match &selected {
                                None => Some("Pick a sheet or remnant in the list (double-click puts it on straight away).".to_string()),
                                Some(i) if other.is_some() => Some(format!("{} is {}; this job is {job_mat}.", i.reference, other.as_deref().unwrap_or(""))),
                                // SR4: what the job holds counts as free; one for every cycle.
                                Some(i) if !allow_empty && { let (free, need) = stockflow::free_for_sheet(i, &held, formats, n_sheets, cur); free < need } => Some("Not enough of it left in stock for this sheet.".to_string()),
                                _ => None,
                            };
                            let placed_n = on_cur.len();
                            let off = selected.as_ref().map_or(0, |it| misfits(on_cur, spec, it));
                            // The consequence belongs above both choices, even
                            // when the lower half of the shelf needs to scroll.
                            if why.is_none() && off > 0 {
                                let text = format!("⚠  {off} of {placed_n} parts would cross the edge of sheet {}", cur + 1);
                                ui.label(design::heading(ui, text, 13.0).color(th().warn_fg))
                                    .on_hover_text("Re-nesting changes the sheet only if every part fits. Keeping the layout marks parts beyond the edge in red.");
                            }
                            if let Some(w) = &why {
                                if let (Some(o), Some(it)) = (&other, &selected) {
                                    let r = it.reference.clone();
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(design::caption(ui, "Job"));
                                        stockpics::swatch(ui, mat, egui::vec2(18.0, 18.0));
                                        ui.label(&job_mat);
                                        ui.label(design::heading(ui, "→", 15.0).color(th().warn_fg));
                                        stockpics::swatch(ui, it.material, egui::vec2(18.0, 18.0));
                                        ui.label(design::heading(ui, o, 13.5).color(th().warn_fg));
                                    }).response.on_hover_text(w);
                                    if design::named_action(ui, "Switch job and use", &format!("Switch job and use on sheet {}", cur + 1), listed).on_hover_text("Change the job's material and thickness to this sheet's, then use it on the current sheet. If parts are nested, review the change first. Ctrl + Z undoes it.").clicked() {
                                        action = Some(Box::new(move |app: &mut App| app.use_stock_switching(&r)));
                                    }
                                } else {
                                    ui.label(RichText::new(w).size(12.5).color(th().text_dim));
                                }
                            } else {
                                ui.horizontal_wrapped(|ui| {
                                    let r = su.sel.clone().unwrap_or_default();
                                    if off == 0 {
                                        if design::named_action(ui, "Use on sheet", &format!("Use on sheet {}", cur + 1), listed).on_hover_text("Put the selected sheet or remnant on the sheet you're looking at. A whole sheet also becomes the job's sheet: Nest all nests on its size from then on (Ctrl + Z undoes it)").clicked() {
                                            action = Some(Box::new(move |app: &mut App| app.use_stock_item_on_sheet(&r)));
                                        }
                                        let ok = if placed_n == 0 { "The sheet is empty — drag parts onto it from Parts View.".to_string() } else { format!("✔ Sheet {} still fits {}.", cur + 1, design::count(placed_n, "part")) };
                                        ui.label(RichText::new(ok).size(12.5).color(if placed_n == 0 { th().text_dim } else { th().ok_fg }));
                                    } else {
                                        if design::named_action(ui, "Re-nest sheet", &format!("Re-nest sheet {}", cur + 1), listed).on_hover_text("Put it on the sheet and nest that sheet's parts on it again — all or nothing: if they can't all fit, nothing changes and this line says so. Ctrl + Z undoes it.").clicked() {
                                            let r = r.clone();
                                            action = Some(Box::new(move |app: &mut App| app.use_stock_and_renest(&r)));
                                        }
                                        if design::danger(ui, "Keep parts over the edge").on_hover_text("Put it on the sheet and leave every part where it is: the parts that no longer fit stay over the edge, marked red, until you move them or nest again. Ctrl + Z undoes it.").clicked() {
                                            action = Some(Box::new(move |app: &mut App| app.use_stock_item_on_sheet(&r)));
                                        }
                                    }
                                });
                            }
                            // What the last "use" did, kept in view here (not only in the status bar).
                            if let Some((text, ok)) = &su.note {
                                design::message(ui, if *ok { Tone::Good } else { Tone::Warning }, text);
                            }
                        });
                        let Some(item) = selected else { return };
                        // Keep stock adjustments separate from job changes.
                        if inventory { ui.scroll_to_cursor(Some(egui::Align::TOP)); }
                        design::inset(ui, "", |ui| {
                            ui.horizontal(|ui| {
                                let title = format!("Inventory  ·  {}", item.reference);
                                let room = (ui.available_width() - if compact { 90.0 } else { 0.0 }).max(80.0);
                                ui.horizontal(|ui| {
                                    ui.set_width(room);
                                    ui.add(egui::Label::new(design::heading(ui, &title, 13.0)).truncate().show_tooltip_when_elided(false))
                                        .on_hover_text(format!("{title}\nThese controls change stock only. The open job stays as it is."));
                                });
                                if compact {
                                    let back = design::action_link(ui, "Back to list").on_hover_text("Show stock and reference filters");
                                    if inventory && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)) {
                                        back.request_focus();
                                    }
                                    if back.clicked() {
                                        ui.scroll_to_rect(egui::Rect::from_min_size(top, egui::Vec2::splat(1.0)), Some(egui::Align::TOP));
                                        ui.memory_mut(|m| m.request_focus(egui::Id::unique("stock_reference_search")));
                                    }
                                }
                            });
                            let notes = stock_notes(&item);
                            // Keep the labels visible while typing and leave the two
                            // stock actions in place as the quantity gains focus.
                            let stacked = ui.available_width() < 620.0;
                            ui.horizontal_wrapped(|ui| {
                                let qty = ui.label("Quantity");
                                ui.add_sized([64.0, 26.0], egui::DragValue::new(&mut su.qty_step).range(1..=stock::MAX_QTY))
                                    .labelled_by(qty.id).on_hover_text("How many sheets the two buttons beside it add to or take from stock");
                                let more = ui.button("Add to stock")
                                    .on_hover_text("Increase the inventory count. This leaves the open job unchanged.").clicked();
                                let fewer = ui.button("Reduce stock")
                                    .on_hover_text("Decrease the count. Removing the last sheet asks for confirmation.").clicked();
                                if more || fewer {
                                    let delta = if more { su.qty_step } else { -su.qty_step };
                                    let shown = item.clone();
                                    action = Some(Box::new(move |app: &mut App| app.edit_inventory(shown, InventoryEdit::Adjust(delta))));
                                }
                                if stacked { ui.end_row(); } else { ui.add_space(12.0); }
                                let priority = ui.label("Priority");
                                if stacked { ui.add_space((qty.rect.width() - priority.rect.width()).max(0.0)); }
                                let mut p = item.priority;
                                if ui.add_sized([64.0, 26.0], egui::DragValue::new(&mut p).range(1..=999))
                                    .labelled_by(priority.id).on_hover_text("1 is used first when nesting by priority").changed() {
                                    let r = item.reference.clone();
                                    action = Some(Box::new(move |app: &mut App| {
                                        app.stock_change(|s| {
                                            if let Some(x) = s.items.iter_mut().find(|i| i.reference == r) {
                                                x.priority = p;
                                            }
                                            Ok(())
                                        })
                                    }));
                                }
                                ui.add_space(12.0);
                                if design::danger(ui, "Delete sheet…")
                                    .on_hover_text("Review removing this sheet or remnant from stock, including its full quantity.").clicked()
                                {
                                    action = Some(Box::new(move |app: &mut App| app.edit_inventory(item, InventoryEdit::Remove)));
                                }
                            });
                            if !notes.is_empty() { ui.add(egui::Label::new(design::secondary(notes)).wrap()); }
                        });
                    });
                });
            });
            if su.creating {
                let mut form_open = !design::escape(ctx, "stock_create");
                let mut add = None;
                design::window(ctx, "stock_create", "New sheet", [824.0, 458.0], [696.0, 318.0]).order(egui::Order::Foreground)
                    .open(&mut form_open).vscroll(true).show(ctx, |ui| {
                        design::window_body(ui);
                        if !su.msg.is_empty() { design::message(ui, Tone::Danger, &su.msg); }
                        let fields = self.shot.is_some() && std::env::args().any(|a| a == "--stock-fields");
                        add = new_sheet_form(ui, su, mat, thk, u, fields);
                    });
                if !form_open { su.creating = false; }
                if let Some(add) = add {
                    let mut item = add;
                    item.created = stock::today();
                    action = Some(Box::new(move |app: &mut App| {
                        let mut made = String::new();
                        app.stock_change(|s| {
                            made = s.add_sheet(item, refs)?;
                            Ok(())
                        });
                        if !made.is_empty() {
                            app.stockui.sel = Some(made.clone());
                            app.stockui.creating = false;
                            app.status = format!("Sheet {made} added to stock.");
                        }
                    }));
                }
            }
        });
        if let Some(a) = action {
            a(self);
        }
        if open {
            self.confirm_inventory(ctx, &using);
        } else {
            self.stockui.open = false;
            self.stockui.creating = false;
            self.stockui.removal = None;
            let _ = self.cfg.save();
        }
    }
}

pub use crate::engine::stockflow::NameRow;

/// Where a save paused for naming remnants was going.
#[derive(Clone, Debug)]
pub enum SaveTarget {
    File(std::path::PathBuf),
    Library { stage: Option<crate::engine::folderops::Stage> },
}

/// The "name the new remnants" step of a save (Prompt for references when
/// generating remnants, UI14).
pub struct RemnantNaming {
    pub target: SaveTarget,
    pub rows: Vec<NameRow>,
}

impl App {
    /// Before a save: with "Prompt for references" on and new remnants to
    /// store, show the naming window instead and finish the save from there.
    /// True when the save may go ahead now.
    pub fn ready_to_save(&mut self, target: SaveTarget) -> bool {
        let st = &self.cfg.stock;
        if !st.prompt_remnant_ref || !(st.remnants_on_save || st.keep_completed) || self.remnant_names.is_some() {
            return true;
        }
        let rows = self.remnant_rows();
        if rows.is_empty() {
            return true;
        }
        self.status = format!("Name {} to finish saving.", crate::design::count(rows.len(), "new remnant"));
        self.naming = Some(RemnantNaming { target, rows });
        false
    }

    pub fn naming_window(&mut self, ctx: &egui::Context) {
        if self.naming.is_none() {
            return;
        }
        let taken = Stock::load(&self.library_dir()).unwrap_or_default();
        let nm_unit = self.cfg.nesting.units;
        let Some(nm) = self.naming.as_mut() else { return };
        let mut done: Option<bool> = None;
        design::prompt(ctx, "remnant_naming", "New remnants", 580.0).show(ctx, |ui| {
            design::window_body(ui);
            ui.label(design::secondary(format!("Give each remnant a unique stock reference, up to {} characters.", stock::MAX_REF)));
            let mut fields = vec![];
            design::prompt_body(ui, |ui| {
                design::overflow(ui, "remnant_names", |ui| {
                    egui::Grid::new("naming_grid").striped(true).spacing([16.0, 8.0]).show(ui, |ui| {
                        let font = design::weight(ui, 12.0);
                        grid_head(ui, ["Sheet", "Size", "Area", "Reference"], |h| RichText::new(h).font(font.clone()).color(th().text_dim));
                        for r in &mut nm.rows {
                            ui.label(format!("{}", r.sheet + 1));
                            ui.label(nm_unit.size(r.w, r.h, 0));
                            ui.label(nm_unit.area(r.area_m2 * 1e6));
                            fields.push(ui.add(egui::TextEdit::singleline(&mut r.reference).char_limit(stock::MAX_REF).min_size(egui::vec2(232.0, 26.0)))
                                .accessible_name(format!("Remnant reference for sheet {}", r.sheet + 1)));
                            ui.end_row();
                        }
                    });
                });
            });
            // Validate what is in the fields now, including the last keystroke.
            let mut counts = BTreeMap::new();
            for r in &nm.rows {
                *counts.entry(r.reference.trim()).or_insert(0) += 1;
            }
            let mut errors = vec![];
            for (r, resp) in nm.rows.iter().zip(fields) {
                let t = r.reference.trim();
                let issue = if t.is_empty() {
                    Some("enter a reference")
                } else if taken.get(t).is_some() {
                    Some("already in stock")
                } else if taken.reserved(t) {
                    Some("reserved for undo")
                } else if counts[t] > 1 {
                    Some("used more than once")
                } else {
                    None
                };
                if let Some(msg) = issue {
                    if resp.rect.intersects(resp.interact_rect) {
                        ui.painter().with_clip_rect(resp.interact_rect).rect_stroke(resp.rect, 4, egui::Stroke::new(1.5, th().danger_fg), egui::StrokeKind::Inside);
                    }
                    resp.on_hover_text(msg);
                    errors.push(format!("Sheet {} · {t}  {msg}", r.sheet + 1));
                }
            }
            if let Some(first) = errors.first() {
                let rest = if errors.len() > 1 { format!(" (+{} more)", errors.len() - 1) } else { String::new() };
                design::message(ui, Tone::Danger, &format!("{first}{rest}"));
            }
            design::actions(ui, |ui| {
                if design::primary(ui, "Save with remnants", errors.is_empty()).on_disabled_hover_text("Resolve the marked references before saving these remnants").clicked() {
                    done = Some(true);
                }
                if ui.button("Save without remnants").on_hover_text("Save the job and skip these remnants this time only").clicked() {
                    done = Some(false);
                }
            });
        });
        if let Some(ok) = done {
            let nm = self.naming.take().expect("naming");
            let names: BTreeMap<(usize, usize), String> = if ok { nm.rows.iter().map(|r| ((r.sheet, r.piece), r.reference.trim().to_string())).collect() } else { BTreeMap::new() };
            let keep = self.cfg.stock.clone();
            if !ok {
                // Skip storage for this save only.
                self.cfg.stock.remnants_on_save = false;
                self.cfg.stock.keep_completed = false;
            }
            self.remnant_names = Some(names);
            match nm.target {
                SaveTarget::File(p) => self.save_job_to(&p),
                SaveTarget::Library { stage } => self.save_library_job(stage),
            }
            self.cfg.stock = keep;
            self.remnant_names = None;
        }
    }
}

/// Preferences for this PC. As before, closing the stock window saves them.
fn stock_options(ui: &mut egui::Ui, st: &mut stock::StockSettings, u: crate::units::LenUnit, page: StockPage) {
    match page {
        StockPage::Stock => {}
        StockPage::Nesting => design::split_form(ui, st, nesting_options, |ui, st| {
            design::section(ui, "Sheet source", st.mode().help(), |ui| {
                if st.use_stock {
                    let order = if st.remnants_first { "Remnants first" } else { "Sheets and remnants together" };
                    ui.label(design::caption(ui, format!("{order}  ·  {}", st.order.label())));
                }
            });
            design::section(ui, "Minimum sheet efficiency", "Set to 0% to keep a sheet regardless of how much is used.", |ui| {
                ui.add_enabled_ui(st.use_stock, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Minimum");
                        let mut pct = st.min_efficiency * 100.0;
                        if ui.add(egui::DragValue::new(&mut pct).range(0.0..=100.0).suffix(" %")).accessible_name("Minimum efficiency to keep a sheet")
                            .on_hover_text("Below this percentage, try nesting the parts on another sheet.").changed() {
                            st.min_efficiency = pct / 100.0;
                        }
                        pick_list(ui, "eff_mode", Some(184.0), st.eff_mode.label(), &mut st.eff_mode, EffMode::ALL, |m| m.label()).accessible_name("How to measure efficiency");
                    });
                });
                ui.separator();
                ui.label(design::caption(ui, "Example sheet"));
                stockpics::efficiency(ui, st, u);
            });
        }),
        StockPage::Remnants => design::split_form(ui, st, |ui, st| remnant_options(ui, st, u), |ui, st| reference_guide(ui, st)),
        StockPage::Line => design::split_form(ui, st, |ui, st| line_options(ui, st, u), |ui, st| {
            design::section(ui, "Cutting line example", "", |ui| stockpics::cutting_line(ui, &st.line, u));
        }),
        StockPage::Drops => crate::settings_ui::card(ui, "Standard drops", "Keep offcuts in the sizes you use. The largest sizes that fit are cut first, in either orientation.", |ui| {
            standard_drops(ui, st, u);
        }),
    }
}

fn nesting_options(ui: &mut egui::Ui, st: &mut stock::StockSettings) {
    use crate::settings_ui::card;
    card(ui, "Automatic nesting", "These settings apply to Nest all on this PC.", |ui| {
        ui.checkbox(&mut st.use_stock, "Nest on sheets from stock");
        // SR13, JS12: available whether or not stock is used.
        ui.checkbox(&mut st.equal_sheets, "Repeat identical layouts as sheet cycles")
            .on_hover_text("When enough parts remain to repeat the layout, cut the same sheet layout several times.");
        ui.checkbox(&mut st.best_list_order, "Use the job's sheets in the order that wastes least")
            .on_hover_text("Try different orders for the job’s counted sheets. When off, use the list from top to bottom.");
        ui.checkbox(&mut st.with_references, "Work with sheet references")
            .on_hover_text("When off, a new sheet of the same size, material and thickness increases the existing quantity.");
    });
    card(ui, "Stock selection", "Choose which stock to try before moving to another size.", |ui| {
        ui.add_enabled_ui(st.use_stock, |ui| {
            ui.horizontal_wrapped(|ui| {
                let label = ui.label("Order of sheets");
                pick_list(ui, "stock_order", Some(165.0), st.order.label(), &mut st.order, Order::ALL, |o| o.label()).labelled_by(label.id);
                ui.checkbox(&mut st.remnants_first, "Remnants before sheets");
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut st.criteria.nest_remnants, "Use remnants from nesting");
                ui.checkbox(&mut st.criteria.user_remnants, "Use manually added remnants");
            });
            ui.checkbox(&mut st.allow_no_stock, "Use sheets with no stock left");
            ui.checkbox(&mut st.fallback_job_size, "When stock runs out, use the job's sheet size");
        });
    });
    card(ui, "Sheet search", "", |ui| {
        ui.add_enabled_ui(st.use_stock, |ui| {
            ui.checkbox(&mut st.best_format, "Look for the best sheet format")
                .on_hover_text("Try nesting the whole job on each sheet size.");
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut st.best_combination, "Search for the best sheet combination");
                ui.add_enabled_ui(st.best_combination, |ui| {
                    let mut pct = st.combination_min * 100.0;
                    ui.label("Minimum");
                    if ui.add(egui::DragValue::new(&mut pct).range(0.0..=100.0).suffix(" %")).accessible_name("Minimum efficiency for combinations")
                        .on_hover_text("Try a different size for sheets used less than this.").changed() {
                        st.combination_min = pct / 100.0;
                    }
                });
            });
            hrow(ui, "Maximum search time", |ui| ui.add(egui::DragValue::new(&mut st.max_seconds).range(1.0..=3600.0).suffix(" s")).accessible_name("Maximum sheet search time"));
        });
    });
}

fn remnant_options(ui: &mut egui::Ui, st: &mut stock::StockSettings, u: crate::units::LenUnit) {
    use crate::settings_ui::card;
    card(ui, "Sheet remnants", "What goes back into stock when a job is saved or cut.", |ui| {
        ui.checkbox(&mut st.remnants_on_save, "Generate remnants when you save").on_hover_text("Keep the material beyond each sheet’s remnant line in stock.");
        ui.checkbox(&mut st.keep_completed, "Generate remnants with the completed sheets").on_hover_text("Keep the whole used sheet, less the cut parts, for a later layout.");
        ui.checkbox(&mut st.prompt_remnant_ref, "Prompt for references when generating remnants");
        hrow(ui, "Minimum area of remnants", |ui| ui.add(egui::DragValue::new(&mut st.min_remnant_m2).range(0.0..=100.0).speed(0.01).max_decimals(3).suffix(" m²")).accessible_name("Minimum remnant area"));
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Remnants can be rotated");
            pick_list(ui, "rem_rot", Some(160.0), st.remnant_rotation.label(), &mut st.remnant_rotation, stock::RemnantRotation::ALL, |r| r.label()).labelled_by(label.id);
            if st.remnant_rotation != stock::RemnantRotation::NotAllowed {
                ui.checkbox(&mut st.turn_over, "Allow turning over the remnant");
            }
        });
    });
    card(ui, "Reference patterns", "Leave the pattern blank to use the counter.", |ui| {
        const HELP: &str = "[MAT] material, [UD1]–[UD3] user data, [SHT] origin sheet, [AUT] next number, [LNG] [WDT] [THK] sizes. Add 1 to divide by 10 or 2 to divide by 100. A third digit sets the decimal places.";
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut st.auto_remnant_ref, "Automatic remnant references");
            ui.add_enabled(st.auto_remnant_ref, egui::TextEdit::singleline(&mut st.remnant_ref_format).hint_text("e.g. [SHT]-[AUT]").desired_width(230.0))
                .accessible_name("Remnant reference pattern").on_hover_text(HELP);
        });
        // STK-5: new sheets still take the entered reference or the counter.
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut st.auto_sheet_ref, "Preview a sheet reference pattern");
            ui.add_enabled(st.auto_sheet_ref, egui::TextEdit::singleline(&mut st.sheet_ref_format).hint_text("e.g. [MAT]_[LNG]x[WDT]x[THK]").desired_width(230.0))
                .accessible_name("Sheet reference pattern").on_hover_text(HELP);
        });
        if st.auto_sheet_ref {
            ui.label(design::secondary("Preview only. New sheets use the reference you enter or the next number."));
        }
    });
    card(ui, "Remnant marking", "", |ui| {
        let mark = &mut st.mark;
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut mark.on, "Automatic mark");
            ui.add_enabled(mark.on, egui::TextEdit::singleline(&mut mark.text).desired_width(230.0))
                .accessible_name("Remnant mark pattern").on_hover_text("#300 reference, #301 length, #302 width, #303 area, #304 weight, #200 sheet, #400 material, #401 thickness, #104 date. Add a decimal count, e.g. #301.2.");
        });
        ui.add_enabled_ui(mark.on, |ui| {
            ui.horizontal_wrapped(|ui| {
                let height = ui.label("Height");
                crate::units::drag_len_in(ui, &mut mark.height, u, 1.0, 200.0).labelled_by(height.id);
                ui.add_space(6.0);
                let pos = ui.label("Position");
                let label = |n: u8| {
                    let places = ["Find room", "1 · Lower left", "2 · Lower centre", "3 · Lower right",
                        "4 · Middle left", "5 · Centre", "6 · Middle right", "7 · Upper left", "8 · Upper centre", "9 · Upper right"];
                    places.get(n as usize).copied().unwrap_or(places[0])
                };
                pick_list(ui, "mark_pos", Some(154.0), label(mark.position), &mut mark.position, 0..=9u8, |&k| label(k))
                    .labelled_by(pos.id).on_hover_text("The numbers follow the numeric keypad. Find room can turn or shrink the text to fit.");
            });
        });
    });
}

/// RF4–RF6, RF9: resolve the examples against disposable counters. Showing
/// settings never reserves a reference in the shop's Library.
fn reference_examples(st: &stock::StockSettings) -> [String; 3] {
    let mut sample = Stock::default();
    let mut fields = stock::RefValues { material: "S235".into(), length: 2000.0, width: 1000.0, thickness: 3.0,
        user_data: ["A".into(), "B".into(), "C".into()], ..Default::default() };
    let sheet = if st.auto_sheet_ref { sample.sheet_ref_from(&st.sheet_ref_format, &fields) } else { "DEMO-S1".into() };
    fields.sheet = "DEMO-S1".into();
    fields.length = 500.0;
    let remnant = sample.remnant_ref_from(if st.auto_remnant_ref { &st.remnant_ref_format } else { "" }, &fields);
    let mark = if st.mark.on {
        crate::remmark::expand_text(&st.mark.text, &crate::remmark::MarkValues {
            reference: remnant.clone(), length: fields.length, width: fields.width, area_m2: 0.5, weight_kg: 11.775,
            sheet: fields.sheet, material: fields.material, thickness: fields.thickness, date: "2026-01-01".into(), ..Default::default()
        })
    } else {
        "Off".into()
    };
    [sheet, remnant, mark]
}

fn reference_guide(ui: &mut egui::Ui, st: &stock::StockSettings) {
    design::section(ui, "Reference examples", "S235, 3 mm  ·  Sheet 2000 × 1000 mm and a 500 × 1000 mm remnant from DEMO-S1.", |ui| {
        let [sheet, remnant, mark] = reference_examples(st);
        egui::Grid::new("stock_reference_examples").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            for (name, value) in [("Sheet", &sheet), ("Remnant", &remnant), ("Mark", &mark)] {
                ui.label(design::caption(ui, name));
                ui.add(egui::Label::new(RichText::new(value).monospace().color(th().text_strong)).truncate());
                ui.end_row();
            }
        });
        if st.mark.on {
            ui.separator();
            stockpics::mark_example(ui, &st.mark, &mark);
        }
    });
    design::section(ui, "Fields in a pattern", "", |ui| {
        for (title, rows) in [
            ("References", [("[MAT]", "Material"), ("[LNG]  [WDT]  [THK]", "Length, width, thickness"), ("[SHT]  [AUT]", "Origin sheet, next number"), ("[UD1] – [UD3]", "User data")]),
            ("Marks", [("#300  #200", "Remnant, origin sheet"), ("#301  #302", "Length, width"), ("#303  #304", "Area, weight"), ("#400  #401", "Material, thickness")]),
        ] {
            ui.label(design::caption(ui, title));
            egui::Grid::new(("reference_fields", title)).spacing([14.0, 6.0]).show(ui, |ui| {
                for (token, label) in rows {
                    ui.label(RichText::new(token).monospace().size(12.0).color(th().accent_fg));
                    ui.label(design::secondary(label));
                    ui.end_row();
                }
            });
            if title == "References" { ui.separator(); }
        }
        ui.label(design::secondary("Use #104 for the date or #301.2 for a length such as 500.00. Missing mark values print as ?."));
    });
}


fn line_options(ui: &mut egui::Ui, st: &mut stock::StockSettings, u: crate::units::LenUnit) {
    crate::settings_ui::card(ui, "Remnant cutting line", "Choose the shape and clearance that separate the remnant from the parts.", |ui| {
        ui.checkbox(&mut st.lines_after_nesting, "Create the remnant line automatically after nesting");
        let l = &mut st.line;
        egui::Grid::new("remline_opts").num_columns(2).spacing([18.0, 6.0]).show(ui, |ui| {
            let label = ui.label("Cutting line shape");
            pick_list(ui, "remline_shape_opts", Some(210.0), l.shape.label(), &mut l.shape, crate::remline::LineShape::ALL, |s| s.label()).labelled_by(label.id);
            // The exact line follows the cut: no rounding (UI2).
            if l.shape == crate::remline::LineShape::Exact {
                l.round = false;
            }
            ui.end_row();
            ui.label("Part clearance");
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!l.cutter_radius, |ui| crate::units::drag_len_in(ui, &mut l.offset, u, 0.0, 500.0).accessible_name("Offset between parts and the remnant line"));
                ui.checkbox(&mut l.cutter_radius, "Cutter radius");
            });
            ui.end_row();
            ui.label("Minimum width");
            crate::units::drag_len_in(ui, &mut l.min_width, u, 0.0, 5000.0).accessible_name("Minimum remnant width").on_hover_text("A remnant strip narrower than this isn't made");
            ui.end_row();
            ui.label("Uncut at sheet edge");
            crate::units::drag_len_in(ui, &mut l.edge_offset, u, 0.0, 100.0).accessible_name("Offset from sheet edge").on_hover_text("Leave this much uncut where the line meets the sheet edge, so the remnant stays held");
            ui.end_row();
            let xy = l.shape.uses_min_xy();
            ui.label("Minimum parts side");
            ui.add_enabled_ui(xy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("X");
                    crate::units::drag_len_in(ui, &mut l.min_x, u, 0.0, 20000.0).accessible_name("Minimum X");
                    ui.label("Y");
                    crate::units::drag_len_in(ui, &mut l.min_y, u, 0.0, 6000.0).accessible_name("Minimum Y");
                });
            })
            .response
            .on_hover_text("Minimum extent of the parts side, measured from the nesting origin.")
            .on_disabled_hover_text("Only strips, L shapes and the one-step shape use these limits.");
            ui.end_row();
            ui.add_enabled_ui(l.shape != crate::remline::LineShape::Exact, |ui| ui.checkbox(&mut l.round, "Round the remnant line")).inner
                .on_disabled_hover_text("A line at the cut follows the exact profile.");
            ui.add_enabled_ui(l.round, |ui| {
                hrow(ui, "Radius", |ui| crate::units::drag_len_in(ui, &mut l.radius, u, 0.5, 500.0).accessible_name("Remnant corner radius"));
            });
            ui.end_row();
        });
    });
}

/// The shop's standard drop sizes (SD1): Cut off leftover cuts the leftover
/// into these, biggest first.
fn standard_drops(ui: &mut egui::Ui, st: &mut stock::StockSettings, u: crate::units::LenUnit) {
    let min_m2 = st.min_remnant_m2;
    let strip = st.line.shape.uses_min_xy() && st.line.shape != crate::remline::LineShape::OneStep;
    let d = &mut st.drops;
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut d.on, "Cut the leftover into standard drops")
            .on_hover_text("Cut off leftover starts with the biggest size that fits. Drop layouts on the Sheet tab shows other ways to cut it.");
        if ui.button("+ Add a size").on_hover_text("Start with the previous size, then adjust its length and width.").clicked() {
            let next = d.sizes.last().copied().unwrap_or(match u {
                crate::units::LenUnit::Inch => [1219.2, 609.6],
                crate::units::LenUnit::Mm => [1000.0, 500.0],
            });
            d.sizes.push(next);
        }
    });
    ui.checkbox(&mut d.keep_odd, "When no standard drop fits, keep the leftover as one remnant").on_hover_text("Off: it goes with the skeleton");
    if d.on && !strip {
        design::message(ui, Tone::Warning, &format!("{} uses the usual remnant line. Choose a strip or L shape on Cutting line to cut standard drops.", st.line.shape.label()));
    }
    ui.separator();
    if d.sizes.is_empty() {
        design::message(ui, Tone::Info, "No standard sizes yet. Add a size and set its length and width.");
        return;
    }
    let minimum = min_m2 * 1e6;
    ui.label(design::secondary(format!("Minimum area  ·  {}  ·  Change this in Sheet remnants.", u.area(minimum))));
    let scale = d.sizes.iter().map(|[x, y]| (60.0 / x.max(*y)).min(32.0 / x.min(*y)) as f32).fold(f32::INFINITY, f32::min);
    let mut remove = None;
    egui::Grid::new("drop_sizes").num_columns(6).spacing([16.0, 6.0]).striped(true).show(ui, |ui| {
        let font = design::weight(ui, 12.0);
        grid_head(ui, ["Scale", "Length", "Width", "Area", "Size check", ""], |h| RichText::new(h).font(font.clone()).color(th().text_dim));
        for (i, z) in d.sizes.iter_mut().enumerate() {
            let (r, sample) = ui.allocate_exact_size(egui::vec2(64.0, 36.0), egui::Sense::hover());
            crate::units::drag_len_in(ui, &mut z[0], u, 1.0, 20000.0).accessible_name(format!("Drop {} length", i + 1));
            crate::units::drag_len_in(ui, &mut z[1], u, 1.0, 20000.0).accessible_name(format!("Drop {} width", i + 1));
            let area = z[0] * z[1];
            let t = th();
            let w = z[0].max(z[1]) as f32;
            let h = z[0].min(z[1]) as f32;
            let scale = scale.min(60.0 / w).min(32.0 / h);
            let size = egui::vec2(w * scale, h * scale).max(egui::Vec2::splat(1.0));
            let rect = egui::Rect::from_center_size(r.center(), size);
            ui.painter_at(r).rect(rect, 1, t.accent_soft, Stroke::new(1.0, t.accent_fg), egui::StrokeKind::Inside);
            ui.label(u.area(area));
            if area < minimum {
                design::badge(ui, Tone::Warning, "Too small");
            } else {
                design::badge(ui, Tone::Good, "Meets minimum");
            }
            if design::danger(ui, "Remove").accessible_name(format!("Remove drop size {}", i + 1))
                .on_hover_text(format!("Take {} off the list", u.size(z[0], z[1], 1))).clicked() {
                remove = Some(i);
            }
            sample.on_hover_text("The longest edge is horizontal. All sizes use the same scale.");
            ui.end_row();
        }
    });
    if let Some(i) = remove { d.sizes.remove(i); }
}


/// What the material shelf on the left of the Sheet stock window picks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shelf {
    All,
    /// Every thickness of one material.
    Material(usize),
    /// One material and thickness (mm).
    Thickness(usize, f64),
}

/// Width of the material shelf.
const SHELF_W: f32 = 196.0;
/// A card in the Cards view, and the band its drawing sits in.
const CARD_W: f32 = 176.0;
const CARD_H: f32 = 132.0;
const CARD_DRAW_H: f32 = 60.0;
/// The drawing at the start of each table row.
const THUMB: egui::Vec2 = egui::vec2(48.0, 20.0);

enum StockRow {
    Select(String),
    Use(String),
    Lock(String, bool),
}

fn stock_notes(it: &Item) -> String {
    let data = it.user_data.iter().filter(|u| !u.is_empty()).cloned().collect::<Vec<_>>().join(" / ");
    let mut notes = Vec::new();
    if !it.origin.is_empty() { notes.push(format!("From sheet {}", it.origin)); }
    if !it.from_job.is_empty() { notes.push(format!("Job {}", it.from_job)); }
    if !data.is_empty() { notes.push(format!("User data  {data}")); }
    if !it.created.is_empty() { notes.push(format!("Added {}", it.created)); }
    notes.join("  ·  ")
}

/// UX10: stock identity, quantity, both dimensions and locking stay in
/// reach together. Keep the drawing scale common to the whole result.
fn stock_table(
    ui: &mut egui::Ui, rows: &[Item], selected: Option<&str>, shelf: Shelf, u: crate::units::LenUnit,
    job_text: impl Fn(&str) -> String, clock: &crate::shared::Clock,
) -> Option<StockRow> {
    use design::column;
    use egui::{Align2, FontId, Sense, pos2, vec2};
    let wide = ui.available_width() >= 810.0;
    let compact = ui.available_width() < 570.0;
    let mut columns = vec![
        column("", 58.0), column("Reference", 94.0).grow(1.0),
        column("Qty", 54.0).number().hint("Sheets or remnants on hand in the Library."), column("Size", 120.0).grow(0.5).number(),
    ];
    if wide { columns.extend([column("Kind", 125.0).grow(0.5), column("Area", 86.0).number()]); }
    let job = columns.len();
    if !compact {
        columns.extend([
            column("This job", 105.0).number().hint("Count used on this job. A saved count shows what was booked at the last save."),
            column("Priority", 62.0).number().hint("When nesting by priority, 1 is used first."),
        ]);
    }
    let lock = columns.len();
    columns.push(column("Locked", 60.0).hint("Keep the item out of automatic nesting. Ctrl+click a lock to change all listed items."));
    let index = rows.iter().position(|it| selected == Some(&it.reference));
    let scale = stockpics::common_scale(rows, THUMB - vec2(2.0, 2.0));
    let mut choice = None;
    let short = ui.available_height() < 120.0;
    design::table("stock_list", columns, if short { 40.0 } else { 46.0 }).show(ui, rows.len(), index, |ui, i, mut cells| {
        let t = th();
        let it = &rows[i];
        let on = index == Some(i);
        let reference = &it.reference;
        let qty = it.qty.to_string();
        let size = u.size(it.length, it.width, 0);
        let kind = it.kind.label();
        let area = u.area(it.area_m2() * 1e6);
        let metal = format!("{} {}", nearest_name(it.material), u.thickness(it.thickness));
        let usage = job_text(reference);
        let priority = format!("Priority {}", it.priority);
        let allocation = if usage.is_empty() { priority } else { format!("This job  {usage}  ·  {priority}") };
        let notes = stock_notes(it);
        let info = format!("{reference}  ·  {qty} on hand  ·  {size}\n{kind}  ·  {metal}  ·  {area}\n{allocation}\n{notes}");
        let row = ui.interact(cells.rect, ui.scope_id().with(("stock_row", reference)), Sense::click());
        row.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, info.trim()));
        design::table_row(ui, &row, on, i % 2 == 0);
        stockpics::paint_scaled(ui, it, cells.cell(0), scale);
        cells.y = cells.rect.top() + if short { 10.0 } else { 13.0 };
        let font = FontId::proportional(13.0);
        cells.text(ui, 1, reference, design::weight(ui, 13.0), t.text_strong);
        cells.text(ui, 2, &qty, font.clone(), if it.qty > 0 { t.text } else { t.text_dim });
        cells.text(ui, 3, &size, font.clone(), t.text);
        let ink = if it.kind.is_remnant() { t.warn_fg } else { t.text_dim };
        if wide {
            cells.text(ui, 4, kind, font.clone(), ink);
            cells.text(ui, 5, &area, font.clone(), t.text);
        }
        if !compact {
            cells.text(ui, job, &usage, font.clone(), t.accent_fg);
            cells.text(ui, job + 1, &it.priority.to_string(), font, t.text);
        }
        let sub = if wide && notes.is_empty() { metal }
            else if wide { format!("{metal}  ·  {notes}") }
            else if compact && matches!(shelf, Shelf::Thickness(..)) { format!("{kind}  ·  {area}") }
            else if compact { format!("{kind}  ·  {metal}") }
            else { format!("{kind}  ·  {metal}  ·  {area}") };
        let y = cells.rect.bottom() - if short { 10.0 } else { 12.0 };
        let face = FontId::proportional(12.0);
        let mut end = cells.cell(lock).left() - 4.0;
        if compact {
            let limit = (end - cells.cell(1).left()) * 0.56;
            let (tag, _) = design::elide(ui, &allocation, face.clone(), limit);
            let at = ui.painter().text(pos2(end, y), Align2::RIGHT_CENTER, tag, face.clone(),
                if usage.is_empty() { t.text_dim } else { t.accent_fg });
            end = at.left() - 10.0;
        }
        design::row_label(ui, pos2(cells.cell(1).left(), y), end, &sub, face, if wide { t.text_dim } else { ink });

        // The lock owns its click. It cannot also pick or apply the sheet.
        let mut locked = it.locked;
        let lock_box = egui::Rect::from_center_size(cells.cell(lock).center(), vec2(30.0, 30.0));
        let toggle = ui.place(lock_box, egui::Checkbox::without_text(&mut locked))
            .accessible_name(format!("Lock {reference}"))
            .on_hover_text(format!("Lock {reference} to exclude it from automatic nesting.\nCtrl + click to lock or unlock all listed stock."));
        if toggle.changed() { choice = Some(StockRow::Lock(reference.clone(), locked)); }
        else if !toggle.contains_pointer() {
            if row.double_clicked() { choice = Some(StockRow::Use(reference.clone())); }
            else if row.clicked() { choice = Some(StockRow::Select(reference.clone())); }
            row.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_ui(|ui| {
                ui.label(info.trim());
                // SV9: identify the last stock change or withdrawal.
                let who = it.changed_note(clock);
                if !who.is_empty() { ui.label(who); }
                if !usage.is_empty() { ui.label("Stock changes when this job is saved."); }
                ui.label(design::secondary("Double-click to use on the current sheet."));
            });
        }
    });
    choice
}

/// The stock items the shelf picks, that the filters let through and whose
/// reference holds `find` (any case): one thickness in reference order, or a
/// material or everything by material, thickness and reference.
pub fn shelf_rows(stock: &Stock, crit: &Criteria, shelf: Shelf, find: &str) -> Vec<Item> {
    let mut rows: Vec<Item> = match shelf {
        Shelf::Thickness(m, t) => stock.list(m, t, crit).into_iter().cloned().collect(),
        _ => {
            let mut v: Vec<Item> = stock.items.iter().filter(|i| crit.admits(i) && !matches!(shelf, Shelf::Material(m) if i.material != m)).cloned().collect();
            v.sort_by(|a, b| (a.material, (a.thickness * 1000.0) as i64, a.reference.len(), a.reference.clone()).cmp(&(b.material, (b.thickness * 1000.0) as i64, b.reference.len(), b.reference.clone())));
            v
        }
    };
    let find = find.trim().to_lowercase();
    if !find.is_empty() {
        rows.retain(|i| i.reference.to_lowercase().contains(&find));
    }
    rows
}

/// The thicknesses the shelf lists under a material: every one in stock
/// (empty or filtered out ones too) and, for the job's material, the job's.
pub fn shelf_thicknesses(stock: &Stock, m: usize, job_m: usize, job_t: f64) -> Vec<f64> {
    let mut v: Vec<f64> = stock.items.iter().filter(|i| i.material == m).map(|i| i.thickness).collect();
    if m == job_m {
        v.push(job_t);
    }
    v.sort_by(f64::total_cmp);
    v.dedup_by(|a, b| (*a - *b).abs() <= stock::TOL);
    v
}

/// The sizes offered as pictures in the New sheet form: the sheet sizes
/// already in stock, most stocked first, then the common sizes for the unit,
/// six at most.
pub fn size_tiles(stock: &Stock, u: crate::units::LenUnit) -> Vec<(f64, f64)> {
    let same = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() <= 0.5 && (a.1 - b.1).abs() <= 0.5;
    let mut seen: Vec<((f64, f64), i32)> = Vec::new();
    for i in stock.items.iter().filter(|i| i.kind == stock::Kind::Sheet) {
        match seen.iter_mut().find(|(s, _)| same(*s, (i.length, i.width))) {
            Some(e) => e.1 += 1,
            None => seen.push(((i.length, i.width), 1)),
        }
    }
    seen.sort_by(|a, b| b.1.cmp(&a.1));
    let mut v: Vec<(f64, f64)> = seen.into_iter().map(|x| x.0).take(6).collect();
    for &p in u.sheet_presets() {
        if v.len() >= 6 {
            break;
        }
        if !v.iter().any(|&s| same(s, p)) {
            v.push(p);
        }
    }
    v
}

/// Open the New sheet form set to what the shelf picks (the job's when it
/// picks everything, or a material the job isn't).
fn start_new(su: &mut StockUi, shelf: Shelf, job_m: usize, job_t: f64) {
    let (m, t) = match shelf {
        Shelf::Thickness(m, t) => (m, t),
        Shelf::Material(m) if m == job_m => (m, job_t),
        Shelf::Material(m) => (m, shelf_thicknesses(&su.stock, m, job_m, job_t).first().copied().unwrap_or(job_t)),
        Shelf::All => (job_m, job_t),
    };
    su.creating = true;
    su.new_item.material = m;
    su.new_item.thickness = t;
}

/// One clickable row of the shelf: a swatch (or none, indented), a name,
/// an indicator for the current job and a count on the right.
fn shelf_row(ui: &mut egui::Ui, on: bool, swatch: Option<&dyn Fn(&egui::Painter, egui::Rect)>, name: &str, job: bool, n: usize) -> egui::Response {
    let h = if swatch.is_some() { 28.0 } else { 22.0 };
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    let p = ui.painter();
    if on {
        p.rect_filled(rect, 4.0, th().accent_soft);
        p.rect_stroke(rect, 4.0, Stroke::new(1.0, th().accent_border), egui::StrokeKind::Inside);
    } else if r.hovered() || r.has_focus() {
        p.rect_filled(rect, 4.0, th().hover);
    }
    let mut x = rect.left() + 6.0;
    if let Some(f) = swatch {
        f(p, egui::Rect::from_center_size(egui::pos2(x + 10.0, rect.center().y), egui::vec2(20.0, 20.0)));
        x += 28.0;
    } else {
        x += 28.0;
    }
    let font = egui::FontId::proportional(if swatch.is_some() { 13.5 } else { 12.5 });
    let col = if n == 0 && swatch.is_none() { th().text_dim } else if on { th().text_strong } else { th().text };
    // The job marker and the stock count have reserved space even for
    // grades with long names. The selection can be on a different grade.
    let mut end = rect.right() - 29.0;
    if job {
        let c = egui::pos2(end - 16.0, rect.center().y);
        p.rect_filled(egui::Rect::from_center_size(c, egui::vec2(32.0, 17.0)), 4, th().ok_bg);
        p.text(c, egui::Align2::CENTER_CENTER, "Job", egui::FontId::proportional(11.0), th().ok_fg);
        end -= 38.0;
    }
    let clip = egui::Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(end, rect.bottom()));
    let (short, cut) = design::elide(ui, name, font.clone(), clip.width());
    p.with_clip_rect(clip).text(egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, short, font, col);
    let r = if cut { r.on_hover_text(name) } else { r };
    p.text(egui::pos2(rect.right() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, n.to_string(), egui::FontId::proportional(11.5), if n == 0 { th().text_dim } else { th().text });
    r
}

/// Same order at both widths, on its own line when the selection is narrow.
fn stock_views(ui: &mut egui::Ui, su: &mut StockUi, find: bool, jump: bool) -> (bool, bool) {
    use crate::controls::{Mark, view_button};
    if view_button(ui, "Tiles", Mark::Tiles, su.cards).on_hover_text("Compare sheets and remnants at the same scale").clicked() {
        su.cards = true;
    }
    if view_button(ui, "List", Mark::List, !su.cards).on_hover_text("One row per stock item").clicked() {
        su.cards = false;
    }
    let id = egui::Id::unique("stock_reference_search");
    let reserve = if jump { 80.0 } else { 0.0 };
    let width = (ui.available_width() - reserve).clamp(100.0, 158.0);
    let enter = design::search_input(ui, &mut su.find, "Find reference", width, id, false, find);
    let inventory = jump && ui.available_width() >= 66.0 && design::action_link(ui, "Inventory")
        .on_hover_text(format!("Adjust stock quantity or priority for {}", su.sel.as_deref().unwrap_or_default())).clicked();
    (enter, inventory)
}

/// The material shelf: every material with its swatch and how many items
/// show; under the picked one, its thicknesses (the job's marked, empty ones
/// greyed); then which kinds of item to show.
fn material_shelf(ui: &mut egui::Ui, su: &mut StockUi, job_m: usize, job_t: f64, u: crate::units::LenUnit) {
    let shelf = su.shelf.unwrap_or(Shelf::All);
    let shown = |f: &dyn Fn(&Item) -> bool| su.stock.items.iter().filter(|i| su.crit.admits(i) && f(i)).count();
    let mut pick: Option<Shelf> = None;
    let all: &dyn Fn(&egui::Painter, egui::Rect) = &|p, r| stockpics::paint_all_swatch(p, r);
    if shelf_row(ui, shelf == Shelf::All, Some(all), "All materials", false, shown(&|_| true)).on_hover_text("Every sheet and remnant in stock").clicked() {
        pick = Some(Shelf::All);
    }
    // MA23: the materials grouped by kind, filtered by what is typed above
    // them, as in every Material ▾.
    ui.add_space(2.0);
    let (text, _) = crate::matpick::find_box(ui, "shelf", false, ui.available_width());
    let groups = crate::matpick::groups(&text);
    if groups.is_empty() {
        crate::matpick::none_match(ui, &text);
    }
    egui::ScrollArea::vertical().id_salt("shelf_materials").max_height((ui.available_height() - 230.0).clamp(105.0, 430.0)).auto_shrink([false, true]).show(ui, |ui| {
        for g in &groups {
            crate::matpick::group_heading(ui, g);
            for c in &g.choices {
                let m = c.id;
                let open = matches!(shelf, Shelf::Material(x) | Shelf::Thickness(x, _) if x == m);
                let sw: &dyn Fn(&egui::Painter, egui::Rect) = &move |p, r| stockpics::paint_swatch(p, r, m);
                let name = c.matched.as_ref().map_or_else(|| nearest_name(m), |o| format!("{} · {o}", nearest_name(m)));
                if shelf_row(ui, shelf == Shelf::Material(m), Some(sw), &name, m == job_m, shown(&|i| i.material == m)).on_hover_text("Every thickness of this material; pick one below it").clicked() {
                    pick = Some(Shelf::Material(m));
                }
                if open {
                    for t in shelf_thicknesses(&su.stock, m, job_m, job_t) {
                        let n = shown(&|i| i.material == m && (i.thickness - t).abs() <= stock::TOL);
                        let on = matches!(shelf, Shelf::Thickness(x, y) if x == m && (y - t).abs() <= stock::TOL);
                        let job = m == job_m && (t - job_t).abs() <= stock::TOL;
                        let tip = if n == 0 { "Nothing of this thickness shows: none in stock, or hidden by the filters below" } else { "Show this thickness" };
                        if shelf_row(ui, on, None, &u.thickness(t), job, n).on_hover_text(tip).clicked() {
                            pick = Some(Shelf::Thickness(m, t));
                        }
                    }
                }
            }
        }
    });
    if let Some(p) = pick {
        su.shelf = Some(p);
    }
    ui.add_space(6.0);
    ui.separator();
    ui.label(design::caption(ui, "Show"));
    ui.checkbox(&mut su.crit.sheets, "Sheets");
    ui.checkbox(&mut su.crit.nest_remnants, "Remnants from nesting");
    ui.checkbox(&mut su.crit.user_remnants, "Remnants by user");
    ui.add_space(2.0);
    ui.label(design::caption(ui, "Include"));
    ui.checkbox(&mut su.crit.show_zero_qty, "Empty (qty 0)");
    ui.checkbox(&mut su.crit.include_locked, "Locked");
}

/// One item as a card: its drawing to the shared `scale` (lower-left aligned,
/// so sizes compare), how many are on hand, and what it is.
fn stock_card(ui: &mut egui::Ui, it: &Item, scale: f32, on: bool, shelf: Shelf, job_txt: &str, u: crate::units::LenUnit) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(CARD_W, CARD_H), egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &it.reference));
    let p = ui.painter();
    p.rect_filled(rect, 6.0, if on { th().accent_soft } else { th().card });
    let edge = if on { Stroke::new(2.0, th().accent) } else if r.hovered() || r.has_focus() { Stroke::new(1.0, th().accent_border) } else { Stroke::new(1.0, th().border) };
    p.rect_stroke(rect, 6.0, edge, egui::StrokeKind::Inside);
    let band = egui::Rect::from_min_size(rect.min + egui::vec2(8.0, 8.0), egui::vec2(CARD_W - 16.0, CARD_DRAW_H));
    stockpics::paint_item(&p.with_clip_rect(band.expand(1.0)), band.left_bottom(), scale, it);
    // How many on hand, top right over the drawing.
    let qty = format!("×{}", it.qty);
    let g = p.layout_no_wrap(qty, egui::FontId::proportional(12.0), Color32::WHITE);
    let pill = egui::Rect::from_min_size(egui::pos2(band.right() - g.size().x - 10.0, band.top()), g.size() + egui::vec2(10.0, 2.0));
    p.rect_filled(pill, 8.0, if it.qty > 0 { Color32::from_black_alpha(170) } else { Color32::from_rgba_unmultiplied(160, 60, 40, 200) });
    p.galley(pill.min + egui::vec2(5.0, 1.0), g, Color32::WHITE);
    let mut y = band.bottom() + 6.0;
    let x = rect.left() + 8.0;
    let (kind, kc) = match it.kind {
        stock::Kind::Sheet => ("Sheet", th().text_dim),
        stock::Kind::NestRemnant => ("Remnant", th().warn_fg),
        stock::Kind::UserRemnant => ("Remnant (user)", th().warn_fg),
    };
    let kind_rect = p.text(egui::pos2(rect.right() - 8.0, y + 1.0), egui::Align2::RIGHT_TOP, kind, egui::FontId::proportional(11.0), kc);
    let font = design::weight(ui, 13.0);
    let (reference, short_ref) = design::elide(ui, &it.reference, font.clone(), kind_rect.left() - x - 4.0);
    p.text(egui::pos2(x, y), egui::Align2::LEFT_TOP, reference, font, th().text_strong);
    y += 19.0;
    let what = match shelf {
        Shelf::Thickness(..) => u.size(it.length, it.width, 0),
        Shelf::Material(_) => format!("{} · {}", u.size(it.length, it.width, 0), u.num(it.thickness)),
        Shelf::All => format!("{} · {} {}", u.dims(it.length, it.width, 0), nearest_name(it.material), u.num(it.thickness)),
    };
    let font = egui::FontId::proportional(11.5);
    let (short, cut) = design::elide(ui, &what, font.clone(), rect.width() - 16.0);
    p.text(egui::pos2(x, y), egui::Align2::LEFT_TOP, short, font, th().text);
    y += 16.0;
    let mut more = format!("P{} · {}", it.priority, u.area(it.area_m2() * 1e6));
    if it.locked {
        more.push_str(" · 🔒");
    }
    if !job_txt.is_empty() { more.push_str(&format!(" · Job {job_txt}")); }
    let font = egui::FontId::proportional(11.5);
    let (short, cut_more) = design::elide(ui, &more, font.clone(), rect.width() - 16.0);
    p.text(egui::pos2(x, y), egui::Align2::LEFT_TOP, short, font, th().text_dim);
    if short_ref || cut || cut_more { r.on_hover_text(format!("{}\n{what}\n{more}", it.reference)) } else { r }
}

/// The dashed "+ New sheet" card at the end of the cards.
fn new_card(ui: &mut egui::Ui) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(CARD_W, CARD_H), egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "New sheet"));
    let p = ui.painter();
    if r.hovered() || r.has_focus() {
        p.rect_filled(rect, 6.0, th().hover);
    }
    stockpics::dashed_rect(p, rect.shrink(1.0), Stroke::new(1.5, th().accent_border));
    p.text(rect.center() - egui::vec2(0.0, 10.0), egui::Align2::CENTER_CENTER, "+", egui::FontId::proportional(24.0), th().accent_fg);
    p.text(rect.center() + egui::vec2(0.0, 16.0), egui::Align2::CENTER_CENTER, "New sheet", egui::FontId::proportional(13.0), th().accent_fg);
    r
}

/// A picture tile to pick: `draw` paints into the top part, `name` below.
fn tile(ui: &mut egui::Ui, size: egui::Vec2, on: bool, name: &str, draw: impl FnOnce(&egui::Painter, egui::Rect)) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    let p = ui.painter();
    p.rect_filled(rect, 5.0, if on { th().accent_soft } else if r.hovered() || r.has_focus() { th().hover } else { th().card });
    let pic = egui::Rect::from_min_max(rect.min + egui::vec2(5.0, 5.0), egui::pos2(rect.right() - 5.0, rect.bottom() - 20.0));
    draw(p, pic);
    let size = if name.chars().count() > 11 { 10.5 } else { 12.0 };
    p.text(egui::pos2(rect.center().x, rect.bottom() - 10.0), egui::Align2::CENTER_CENTER, name, egui::FontId::proportional(size), if on { th().text_strong } else { th().text });
    let edge = if on { Stroke::new(2.0, th().accent) } else { Stroke::new(1.0, th().border) };
    p.rect_stroke(rect, 5.0, edge, egui::StrokeKind::Inside);
    r
}

/// The New sheet form: material and size as pictures, the thicknesses in
/// stock as buttons, and a drawing of the sheet to scale. The item to add
/// when Add to stock is clicked.
fn new_sheet_form(ui: &mut egui::Ui, su: &mut StockUi, job_m: usize, job_t: f64, u: crate::units::LenUnit, show_fields: bool) -> Option<Item> {
    let mut add = None;
    let in_stock = shelf_thicknesses(&su.stock, su.new_item.material, job_m, job_t);
    let sizes = size_tiles(&su.stock, u);
    let n = &mut su.new_item;
    let label = |ui: &mut egui::Ui, t: &str| ui.label(design::caption(ui, t));
    let (width, gap) = (ui.available_width(), 10.0);
    let preview = (width * 0.34).max(205.0);
    ui.spacing_mut().item_spacing.x = gap;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(width - preview - gap);
            design::inset(ui, "Sheet details", |ui| {
                label(ui, "Material");
                // MA23: the same grouped, searchable Material ▾ as everywhere.
                ui.horizontal(|ui| {
                    stockpics::swatch(ui, n.material, egui::vec2(26.0, 26.0));
                    crate::matpick::combo(ui, "new_sheet", &mut n.material, 240.0, &[]);
                });
                ui.add_space(4.0);
                label(ui, "Thickness");
                ui.horizontal_wrapped(|ui| {
                    crate::units::thickness_box(ui, "stock_thk", &mut n.thickness, u);
                    for &t in &in_stock {
                        if in_stock.len() == 1 && (n.thickness - t).abs() <= stock::TOL { continue; }
                        let origin = if n.material == job_m && (job_t - t).abs() <= stock::TOL { "current job" } else { "stock list" };
                        if ui.selectable_label((n.thickness - t).abs() <= stock::TOL, u.num(t)).on_hover_text(format!("{} · {origin}", u.thickness(t))).clicked() {
                            n.thickness = t;
                        }
                    }
                });
                ui.add_space(4.0);
                label(ui, "Size");
                ui.horizontal_wrapped(|ui| {
                    let s = sizes.iter().fold(1.0f64, |a, &(l, w)| a.max(l / 66.0).max(w / 24.0));
                    for &(l, w) in &sizes {
                        let on = (n.length - l).abs() <= 0.5 && (n.width - w).abs() <= 0.5;
                        if tile(ui, egui::vec2(78.0, 50.0), on, &u.dims(l, w, 0), |p, r| {
                            let d = egui::vec2((l / s) as f32, (w / s) as f32);
                            let b = egui::Rect::from_min_size(egui::pos2(r.center().x - d.x / 2.0, r.bottom() - d.y), d);
                            p.rect_stroke(b, 0.0, Stroke::new(1.2, if on { th().accent } else { th().text_dim }), egui::StrokeKind::Inside);
                        })
                        .clicked()
                        {
                            n.length = l;
                            n.width = w;
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Length (X)");
                    crate::units::drag_len_in(ui, &mut n.length, u, 10.0, 20000.0).accessible_name("Sheet length (X)");
                    ui.add_space(8.0);
                    ui.label("Width (Y)");
                    crate::units::drag_len_in(ui, &mut n.width, u, 10.0, 6000.0).accessible_name("Sheet width (Y)");
                });
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label("Quantity");
                    ui.add(egui::DragValue::new(&mut n.qty).range(1..=stock::MAX_QTY)).accessible_name("Stock quantity");
                    ui.add_space(8.0);
                    ui.label("Priority");
                    ui.add(egui::DragValue::new(&mut n.priority).range(1..=999)).accessible_name("Stock priority").on_hover_text("1 is used first when nesting by priority");
                    ui.add_space(8.0);
                    ui.checkbox(&mut n.locked, "Locked").on_hover_text("Locked sheets are never used by automatic nesting");
                });
                egui::CollapsingHeader::new(design::heading(ui, "Reference and user data", 13.0)).id_salt("stock_new_more").default_open(show_fields).show(ui, |ui| {
                    let field_w = (ui.available_width() - 106.0).clamp(140.0, 360.0);
                    egui::Grid::new("stock_new").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
                        grid_row(ui, "Reference", |ui| {
                            ui.add(egui::TextEdit::singleline(&mut n.reference).hint_text("Automatic").desired_width(field_w)).accessible_name("Sheet reference")
                                .on_hover_text(if n.reference.is_empty() { "Leave blank for an automatic reference" } else { &n.reference })
                        });
                        for k in 0..3 {
                            let label = ui.label(format!("User data {}", k + 1));
                            let r = ui.add(egui::TextEdit::singleline(&mut n.user_data[k]).desired_width(field_w)).labelled_by(label.id);
                            if !n.user_data[k].is_empty() { r.on_hover_text(&n.user_data[k]); }
                            ui.end_row();
                        }
                    });
                });
            });
        });
        ui.vertical(|ui| {
            ui.set_width(preview);
            design::inset(ui, "Preview", |ui| {
                stockpics::item_dimensioned(ui, n, egui::vec2(ui.available_width(), 138.0), u);
                ui.horizontal_wrapped(|ui| {
                    stockpics::swatch(ui, n.material, egui::vec2(18.0, 18.0));
                    ui.label(design::heading(ui, format!("{} {}", nearest_name(n.material), u.thickness(n.thickness)), 13.0));
                });
                let each = n.weight_kg();
                ui.label(design::secondary(format!("{} · ≈ {each:.1} kg each", u.area(n.area_m2() * 1e6))));
                design::badge(ui, Tone::Info, &format!("{} · ≈ {:.1} kg", design::count(n.qty, "sheet"), each * n.qty as f64));
            });
            design::actions(ui, |ui| {
                if design::primary(ui, "Add to stock", true).clicked() { add = Some(n.clone()); }
                if ui.button("Cancel").clicked() { su.creating = false; }
            });
        });
    });
    add
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nest::{Part, Shape};

    fn app_with_stock(tag: &str) -> (App, crate::testdir::TestDir) {
        let dir = crate::testdir::TestDir::new(&format!("stockui-{tag}"));
        crate::library::create(&dir).unwrap();
        let mut a = App::new(None);
        a.cfg.library_dir = dir.display().to_string();
        a.cfg.stock = stock::StockSettings { remnants_on_save: true, ..Default::default() };
        a.spec.material = 0;
        a.spec.thickness = 10.0;
        a.spec.w = 3000.0;
        a.spec.h = 1500.0;
        a.parts = vec![Part { name: "A".into(), shape: Shape::Rectangle, w: 300.0, h: 200.0, qty: 20, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        a.group_nest = false;
        a.held.clear();
        let l = crate::stock::Outline { outer: vec![[0.0, 0.0], [1000.0, 0.0], [1000.0, 1000.0], [600.0, 1000.0], [600.0, 400.0], [0.0, 400.0]], holes: vec![] };
        let mut s = Stock::default();
        s.add_sheet(Item::sheet("1", 0, 10.0, 3000.0, 1500.0, 2), true).unwrap();
        let parent = s.get("1").unwrap().clone();
        s.add_remnant(l, &parent, 1, Some("1-1".into()), "old job");
        s.save(&dir).unwrap();
        (a, dir)
    }

    #[test]
    fn lock_and_selection_have_separate_hit_targets_at_every_stock_width() {
        use egui::{Event, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
        use crate::units::LenUnit;
        let rows = [
            Item::sheet("DEMO-S1", 0, 3.0, 2000.0, 1000.0, 5),
            Item::sheet("DEMO-S2", 0, 3.0, 1200.0, 1000.0, 1),
        ];
        for (width, unit) in [(404.0, LenUnit::Mm), (628.0, LenUnit::Inch), (930.0, LenUnit::Mm)] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let time = std::cell::Cell::new(0.0);
            let frame = |events| {
                time.set(time.get() + 0.04);
                let raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 155.0))),
                    events, time: Some(time.get()), ..Default::default()
                };
                let mut choice = None;
                let mut out = ctx.run_ui(raw, |ui| {
                    choice = stock_table(ui, &rows, Some("DEMO-S1"), Shelf::All, unit, |_| String::new(), &crate::shared::Clock::pc());
                });
                out.textures_delta.clear();
                (choice, out)
            };
            let click = |pos| {
                frame(vec![Event::PointerMoved(pos)]);
                let press = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
                frame(vec![press(true)]);
                frame(vec![press(false)]).0
            };
            frame(vec![]);
            let (_, out) = frame(vec![]);
            let update = out.platform_output.accesskit_update.as_ref().unwrap();
            let bounds = update.nodes.iter().find(|(_, node)| node.label() == Some("Lock DEMO-S2")).unwrap().1.bounds().unwrap();
            let lock = pos2((bounds.x0 + bounds.x1) as f32 * 0.5, (bounds.y0 + bounds.y1) as f32 * 0.5);
            assert!(lock.x < width && lock.y < 155.0, "{lock:?}");
            assert!(matches!(click(lock), Some(StockRow::Lock(r, true)) if r == "DEMO-S2"));
            // Start a new double-click gesture after testing the lock.
            time.set(time.get() + 1.0);
            let name = crate::ui_parts::text_center(&out, "DEMO-S2").unwrap();
            assert!(matches!(click(name), Some(StockRow::Select(r)) if r == "DEMO-S2"));
            assert!(matches!(click(name), Some(StockRow::Use(r)) if r == "DEMO-S2"));
        }
    }

    #[test]
    fn a_hidden_stock_selection_keeps_the_filter_reset_prominent_on_a_short_screen() {
        let (mut app, _dir) = app_with_stock("hidden-selection");
        app.spec.thickness = 3.0;
        app.stock_reload();
        app.stockui.open = true;
        app.stockui.shelf = Some(Shelf::Thickness(0, 10.0));
        app.stockui.sel = Some("1".into());
        app.stockui.find = "NO-MATCH".into();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::set_dark(&ctx, false);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(692.0, 461.0));
        let mut time = 0.0;
        let mut frame = |app: &mut App| {
            time += 0.2;
            let raw = egui::RawInput { screen_rect: Some(screen), time: Some(time), ..Default::default() };
            let mut out = ctx.run_pass(raw, |c| app.stock_window(c));
            out.textures_delta.clear();
            out
        };
        for _ in 0..4 { frame(&mut app); }
        let out = frame(&mut app);
        let prominent = |out: &egui::FullOutput, label: &str| {
            let at = crate::ui_parts::text_center(out, label).unwrap_or_else(|| panic!("Missing {label}"));
            fn accent_at(shape: &egui::Shape, at: egui::Pos2) -> bool {
                match shape {
                    egui::Shape::Rect(r) => r.rect.contains(at) && r.fill == th().accent,
                    egui::Shape::Vec(v) => v.iter().any(|s| accent_at(s, at)),
                    _ => false,
                }
            }
            out.shapes.iter().any(|s| accent_at(&s.shape, at))
        };
        let use_sheet = "Switch job and use on sheet 1";
        assert!(crate::ui_parts::shown_text(&out).contains("Selected outside these filters"));
        assert!(prominent(&out, "Show everything"));
        assert!(!prominent(&out, use_sheet));
        let at = crate::ui_parts::text_center(&out, use_sheet).unwrap();
        assert!(at.y + design::ACTION * 0.5 + 16.0 <= screen.bottom());
        app.stockui.find.clear();
        let out = frame(&mut app);
        assert!(prominent(&out, use_sheet));
        assert_eq!(app.spec.thickness, 3.0);
    }

    #[test]
    fn stock_search_selects_a_record_without_changing_the_sheet_or_stock() {
        use egui::{Event, Key, Modifiers, RawInput};
        for cards in [false, true] {
            let (mut app, dir) = app_with_stock(if cards { "search-tiles" } else { "search-list" });
            app.stockui.open = true;
            app.stockui.cards = cards;
            let ctx = egui::Context::default();
            let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(692.0, 462.0));
            let before = Stock::load(&dir).unwrap().items;
            let prior = stockflow::sheets_used(&app.result.formats, app.result.sheets.len());
            let mut time = 0.0;
            let mut frame = |app: &mut App, events| {
                time += 0.15;
                let input = RawInput { screen_rect: Some(bounds), time: Some(time), events, ..Default::default() };
                ctx.run_pass(input, |c| app.stock_window(c)).textures_delta.clear();
            };
            for _ in 0..4 { frame(&mut app, vec![]); }
            for (query, expected) in [("-1", "1-1"), (" 1 ", "1"), ("absent", "1")] {
                let key = |key, modifiers| Event::Key { key, modifiers, physical_key: None, pressed: true, repeat: false };
                frame(&mut app, vec![Event::ModifiersChanged(Modifiers::COMMAND), key(Key::F, Modifiers::COMMAND)]);
                frame(&mut app, vec![Event::ModifiersChanged(Modifiers::NONE), Event::Text(query.to_owned())]);
                frame(&mut app, vec![]);
                assert_eq!(app.stockui.find, query);
                frame(&mut app, vec![key(Key::Enter, Modifiers::NONE)]);
                frame(&mut app, vec![]);
                assert_eq!(app.stockui.sel.as_deref(), Some(expected));
                assert!(app.stockui.open);
                assert_eq!(prior, stockflow::sheets_used(&app.result.formats, app.result.sheets.len()));
            }
            assert_eq!(before, Stock::load(&dir).unwrap().items);
        }
    }

    #[test]
    fn only_an_adjustment_removing_the_record_waits_for_confirmation() {
        let (mut a, dir) = app_with_stock("review-last");
        a.stock_reload();
        a.stockui.open = true;
        a.stockui.sel = Some("1".into());
        let item = a.stockui.stock.get("1").unwrap().clone();
        a.edit_inventory(item, InventoryEdit::Adjust(-1));
        assert!(a.stockui.removal.is_none());
        assert_eq!(Stock::load(&dir).unwrap().get("1").unwrap().qty, 1);

        let last = a.stockui.stock.get("1").unwrap().clone();
        a.edit_inventory(last.clone(), InventoryEdit::Adjust(-1));
        assert_eq!(a.stockui.removal.as_ref().unwrap().0, last);
        assert_eq!(Stock::load(&dir).unwrap().get("1").unwrap().qty, 1);

        let ctx = egui::Context::default();
        for _ in 0..3 {
            ctx.run_pass(Default::default(), |c| a.stock_window(c)).textures_delta.clear();
        }
        let input = egui::RawInput {
            events: vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }],
            ..Default::default()
        };
        ctx.run_pass(input, |c| a.stock_window(c)).textures_delta.clear();
        assert!(a.stockui.open && a.stockui.removal.is_none());
        assert_eq!(Stock::load(&dir).unwrap().get("1").unwrap().qty, 1);

        a.edit_inventory(last, InventoryEdit::Remove);
        let (shown, edit) = a.stockui.removal.take().unwrap();
        a.apply_inventory(&shown, edit);
        assert!(Stock::load(&dir).unwrap().get("1").is_none());
        assert!(a.stockui.sel.is_none());
    }

    #[test]
    fn stock_removal_shows_layout_and_booked_counts_for_the_selected_record() {
        let (mut a, _dir) = app_with_stock("review-usage");
        a.stock_reload();
        a.stockui.open = true;
        a.result = Default::default();
        a.use_stock_item_on_sheet("1");
        a.held.insert("1-1".into(), 2);
        let ctx = egui::Context::default();
        for (reference, detail) in [("1", "1 in the layout · 0 booked"), ("1-1", "0 in the layout · 2 booked")] {
            a.stockui.open = true;
            a.edit_inventory(a.stockui.stock.get(reference).unwrap().clone(), InventoryEdit::Remove);
            for _ in 0..2 {
                ctx.run_pass(Default::default(), |c| a.stock_window(c)).textures_delta.clear();
            }
            let mut out = ctx.run_pass(Default::default(), |c| a.stock_window(c));
            let text = crate::ui_parts::shown_text(&out);
            out.textures_delta.clear();
            assert!(text.contains(detail), "{text}");
        }
    }

    #[test]
    fn a_stock_confirmation_cannot_remove_a_new_quantity_or_a_different_remnant() {
        let (mut a, dir) = app_with_stock("review-changed");
        a.stock_reload();
        let old = a.stockui.stock.get("1-1").unwrap().clone();
        a.edit_inventory(old.clone(), InventoryEdit::Remove);
        Stock::update(&a.library_at(), |s| s.change_qty("1-1", 4)).unwrap();
        let (shown, edit) = a.stockui.removal.take().unwrap();
        a.apply_inventory(&shown, edit);
        assert!(a.stockui.msg.contains("changed in stock"));
        assert_eq!(a.stockui.stock.get("1-1").unwrap().qty, old.qty + 4);
        assert_eq!(Stock::load(&dir).unwrap().get("1-1").unwrap().qty, old.qty + 4);

        let shown = a.stockui.stock.get("1").unwrap().clone();
        Stock::update(&a.library_at(), |s| s.change_qty("1", -1)).unwrap();
        a.edit_inventory(shown, InventoryEdit::Adjust(-1));
        assert!(a.stockui.msg.contains("changed in stock"));
        assert_eq!(a.stockui.stock.get("1").unwrap().qty, 1);
        let shown = a.stockui.stock.get("1-1").unwrap().clone();
        Stock::update(&a.library_at(), |s| { s.set_locked("1-1", true); Ok(()) }).unwrap();
        a.apply_inventory(&shown, InventoryEdit::Remove);
        assert!(a.stockui.msg.contains("changed in stock"));
        assert!(Stock::load(&dir).unwrap().get("1-1").unwrap().locked);
    }

    #[test]
    fn showing_all_stock_clears_both_searches_and_keeps_the_selection() {
        let ctx = egui::Context::default();
        let mut su = StockUi {
            shelf: Some(Shelf::Thickness(1, 4.0)),
            find: "other".into(),
            sel: Some("DEMO-01".into()),
            crit: Criteria { sheets: false, ..Default::default() },
            ..Default::default()
        };
        crate::matpick::set_find_text(&ctx, "shelf", "alu");
        crate::matpick::set_find_text(&ctx, "new_sheet", "steel");
        su.show_everything(&ctx);
        assert_eq!(su.shelf, Some(Shelf::All));
        assert_eq!(su.crit, Criteria::everything());
        assert!(su.find.is_empty());
        assert_eq!(su.sel.as_deref(), Some("DEMO-01"));
        ctx.run_ui(Default::default(), |ui| {
            assert_eq!(crate::matpick::find_box(ui, "shelf", false, 180.0).0, "");
            assert_eq!(crate::matpick::find_box(ui, "new_sheet", false, 180.0).0, "steel");
        }).textures_delta.clear();
    }

    #[test]
    fn the_shelf_opens_on_the_jobs_material_and_lists_what_it_picks() {
        let (mut a, _dir) = app_with_stock("shelf");
        crate::stock::Stock::update(&a.library_at(), |s| {
            s.add_sheet(Item::sheet("T5", 0, 5.0, 2000.0, 1000.0, 3), true)?;
            s.add_sheet(Item::sheet("SS", 1, 10.0, 2000.0, 1000.0, 1), true)
        })
        .unwrap();
        let ctx = egui::Context::default();
        a.stockui.open = true;
        ctx.run_pass(egui::RawInput::default(), |c| a.stock_window(c)).textures_delta.clear();
        assert_eq!(a.stockui.shelf, Some(Shelf::Thickness(0, 10.0)), "opens on the job's material and thickness");
        let su = &a.stockui;
        let refs = |sh: Shelf, find: &str| shelf_rows(&su.stock, &su.crit, sh, find).into_iter().map(|i| i.reference).collect::<Vec<_>>();
        assert_eq!(refs(Shelf::Thickness(0, 10.0), ""), ["1", "1-1"]);
        assert_eq!(refs(Shelf::Material(0), ""), ["T5", "1", "1-1"], "every thickness, thinnest first");
        assert_eq!(refs(Shelf::All, ""), ["T5", "1", "1-1", "SS"]);
        assert_eq!(refs(Shelf::All, "-1"), ["1-1"], "find looks in references");
        assert_eq!(shelf_thicknesses(&su.stock, 0, 0, 10.0), [5.0, 10.0]);
        assert_eq!(shelf_thicknesses(&su.stock, 2, 2, 8.0), [8.0], "the job's thickness is listed even with none in stock");
        // Another pick stays while the window is open.
        a.stockui.shelf = Some(Shelf::All);
        ctx.run_pass(egui::RawInput::default(), |c| a.stock_window(c)).textures_delta.clear();
        assert_eq!(a.stockui.shelf, Some(Shelf::All));
        // ...and closing it from the ribbon (open turned off) and opening it
        // again goes back to the job's material and thickness.
        a.stockui.open = false;
        ctx.run_pass(egui::RawInput::default(), |c| a.stock_window(c)).textures_delta.clear();
        a.stockui.open = true;
        ctx.run_pass(egui::RawInput::default(), |c| a.stock_window(c)).textures_delta.clear();
        assert_eq!(a.stockui.shelf, Some(Shelf::Thickness(0, 10.0)));
    }

    /// SR4: a stock sheet put on a nesting needs one free for every time the
    /// nesting is cut, a job's first sheet one, unless sheets with no stock
    /// left are allowed.
    #[test]
    fn a_stock_sheet_needs_one_free_for_every_cycle() {
        let (mut a, _dir) = app_with_stock("cycles_free");
        Stock::update(&a.library_at(), |s| s.add_sheet(Item::sheet("Z", 0, 10.0, 3000.0, 1500.0, 0), true)).unwrap();
        a.result = Default::default();
        a.use_stock_item_on_sheet("Z");
        assert!(a.result.sheets.is_empty() && a.status.contains("none left"), "{}", a.status);
        a.use_stock_item_on_sheet("1");
        assert_eq!(a.result.sheets.len(), 1, "{}", a.status);
        a.result.formats[0].cycles = 3;
        a.use_stock_item_on_sheet("1");
        assert!(a.status.contains("cut 3 times, but only 2"), "{}", a.status);
        a.cfg.stock.allow_no_stock = true;
        a.result = Default::default();
        a.use_stock_item_on_sheet("Z");
        assert_eq!(a.result.sheets.len(), 1, "allowed: {}", a.status);
        // None on the rack, but the job holds one since its last save: it can
        // go back on (a double-click goes the same way).
        a.cfg.stock.allow_no_stock = false;
        a.result = Default::default();
        a.held.insert("Z".into(), 1);
        a.use_stock_default("Z");
        assert_eq!(a.result.sheets.len(), 1, "held: {}", a.status);
    }

    #[test]
    fn reference_guide_uses_disposable_counters_and_the_same_fields_as_the_mark() {
        let mut st = stock::StockSettings::default();
        assert_eq!(reference_examples(&st), ["DEMO-S1", "DEMO-S1-1", "Off"]);
        st.auto_sheet_ref = true;
        st.sheet_ref_format = "[MAT]_[LNG]_[AUT]".into();
        st.auto_remnant_ref = true;
        st.remnant_ref_format = "[MAT]-[AUT]".into();
        st.mark.on = true;
        st.mark.text = "#300 #301.2".into();
        for _ in 0..2 {
            assert_eq!(reference_examples(&st), ["S235_2000_1", "S235-1", "S235-1 500.00"]);
        }
    }

    #[test]
    fn new_sheet_sizes_are_the_stocked_ones_then_the_common_ones() {
        let mut s = Stock::default();
        s.add_sheet(Item::sheet("A", 0, 3.0, 2500.0, 1250.0, 1), true).unwrap();
        s.add_sheet(Item::sheet("B", 1, 2.0, 1000.0, 500.0, 1), true).unwrap();
        s.add_sheet(Item::sheet("C", 0, 5.0, 1000.0, 500.0, 1), true).unwrap();
        let v = size_tiles(&s, crate::units::LenUnit::Mm);
        assert_eq!(v[0], (1000.0, 500.0), "the size stocked most comes first");
        assert_eq!(v[1], (2500.0, 1250.0));
        assert_eq!(v.len(), 6);
        assert_eq!(v.iter().filter(|&&x| x == (2500.0, 1250.0)).count(), 1, "a common size already stocked isn't offered twice");
    }

    #[test]
    fn use_and_renest_is_all_or_nothing() {
        let (mut a, _dir) = app_with_stock("renest");
        a.cfg.stock.use_stock = false;
        a.run_nesting();
        let before = a.result.sheets[0].clone();
        let fmt = a.result.format(0, &a.spec);
        // Far too small for the sheet's parts: nothing may change.
        Stock::update(&a.library_at(), |s| s.add_sheet(Item::sheet("TINY", 0, 10.0, 400.0, 300.0, 1), true)).unwrap();
        a.use_stock_and_renest("TINY");
        assert_eq!(a.result.sheets[0], before, "parts untouched");
        assert_eq!(a.result.format(0, &a.spec).w, fmt.w, "sheet size untouched");
        assert!(a.status.starts_with("Nothing changed"), "{}", a.status);
        // Big enough: used and nested again.
        Stock::update(&a.library_at(), |s| s.add_sheet(Item::sheet("BIG", 0, 10.0, 3000.0, 1500.0, 1), true)).unwrap();
        a.use_stock_and_renest("BIG");
        assert_eq!(a.result.formats[0].stock_ref, "BIG");
        assert!(a.result.sheets[0].iter().all(|p| a.fits_sheet(p, 0)));
    }

    #[test]
    fn a_stock_sheet_picked_for_the_job_is_what_nest_all_nests_on_again() {
        // The bug: a smaller stock sheet put on the job, then Nest all at
        // another level went back to the stock's largest sheet.
        let (mut a, _dir) = app_with_stock("pick-stock");
        Stock::update(&a.library_at(), |s| s.add_sheet(Item::sheet("SMALL", 0, 10.0, 2000.0, 1000.0, 9), true)).unwrap();
        a.run_nesting();
        assert_ne!(a.result.formats[0].stock_ref, "SMALL", "untouched, Nest all takes the stock in its order");
        a.use_stock_default("SMALL");
        assert_eq!(a.result.formats[0].stock_ref, "SMALL");
        for level in [1, 3, 5] {
            a.spec.level = level;
            a.run_nesting();
            assert!(!a.result.sheets.is_empty());
            for f in &a.result.formats {
                assert_eq!((f.w, f.h, f.stock_ref.as_str()), (2000.0, 1000.0, "SMALL"), "level {level}: every sheet is the picked one");
            }
        }
    }

    #[test]
    fn a_size_picked_from_the_list_or_typed_is_what_nest_all_nests_on() {
        // A size from the ▾ list or typed, or None for *Any size in stock*
        // (ST18); the sheets nested before it go out of date.
        fn pick(a: &mut App, size: Option<(f64, f64)>) {
            match size {
                Some((w, h)) => a.spec.pick_size(w, h),
                None => a.spec.pick = crate::nest::SheetPick::Stock,
            }
            if !a.result.sheets.is_empty() {
                a.stale = true;
            }
            a.refresh();
        }
        let (mut a, _dir) = app_with_stock("pick-size");
        Stock::update(&a.library_at(), |s| s.add_sheet(Item::sheet("SMALL", 0, 10.0, 2000.0, 1000.0, 1), true)).unwrap();
        a.parts[0].qty = 50; // more than one 2000 × 1000 sheet holds
        a.run_nesting();
        // From the ▾ list's stocked sizes: its one sheet in stock first, then
        // more of that size (the job's size when the stock runs out).
        pick(&mut a, Some((2000.0, 1000.0)));
        a.spec.level = 1;
        a.run_nesting();
        assert_eq!(a.result.formats[0].stock_ref, "SMALL");
        assert!(a.result.sheets.len() > 1);
        assert!(a.result.formats[1..].iter().all(|f| f.stock_ref.is_empty()), "the stock has one: the rest are the job's size");
        assert!(a.result.formats.iter().all(|f| (f.w, f.h) == (2000.0, 1000.0) && !f.remnant), "{:?}", a.result.formats);
        assert_eq!(a.total_placed(), 50);
        // A size not in stock: every sheet that size, none from stock.
        pick(&mut a, Some((2500.0, 1250.0)));
        a.run_nesting();
        assert!(a.result.formats.iter().all(|f| (f.w, f.h) == (2500.0, 1250.0) && f.stock_ref.is_empty()), "{:?}", a.result.formats);
        // Any size in stock again: the stock in its order (remnant first).
        pick(&mut a, None);
        a.run_nesting();
        assert_eq!(a.result.formats[0].stock_ref, "1-1");
        // A remnant put on a sheet is a one-off: it doesn't set the job's sheet.
        pick(&mut a, Some((2000.0, 1000.0)));
        a.use_stock_default("1-1");
        assert_eq!(a.spec.pick, crate::nest::SheetPick::Size);
        assert_eq!((a.spec.w, a.spec.h), (2000.0, 1000.0));
        // Undo takes the pick back with the sheet.
        pick(&mut a, None);
        a.use_stock_default("SMALL");
        assert_eq!(a.spec.pick, crate::nest::SheetPick::Size);
        a.undo();
        assert_eq!(a.spec.pick, crate::nest::SheetPick::Stock);
        // A new job keeps the size but starts with any size in stock.
        pick(&mut a, Some((2000.0, 1000.0)));
        a.new_job();
        assert_eq!((a.spec.w, a.spec.h, a.spec.pick), (2000.0, 1000.0, crate::nest::SheetPick::Stock));
    }

    #[test]
    fn a_sheet_of_another_material_switches_the_job_to_it() {
        // ST16: picking a stainless 3 mm sheet for a mild steel 10 mm job
        // switches the job and puts the sheet on (nothing nested yet).
        let (mut a, _dir) = app_with_stock("switch");
        a.result = Default::default();
        Stock::update(&a.library_at(), |s| s.add_sheet(Item::sheet("SS3", 1, 3.0, 1486.0, 724.0, 1), true)).unwrap();
        a.use_stock_default("SS3");
        assert_eq!((a.spec.material, a.spec.thickness), (0, 10.0), "a plain double-click doesn't switch");
        assert!(a.stockui.note.as_ref().is_some_and(|(t, ok)| !ok && t.contains("Stainless steel")), "{:?}", a.stockui.note);
        a.use_stock_switching("SS3");
        assert_eq!((a.spec.material, a.spec.thickness), (1, 3.0));
        assert_eq!(a.result.formats[0].stock_ref, "SS3");
        // With parts nested the usual question comes first; nothing is used yet.
        let (mut b, _dir_b) = app_with_stock("switch-nested");
        b.cfg.stock.use_stock = false;
        b.run_nesting();
        Stock::update(&b.library_at(), |s| s.add_sheet(Item::sheet("SS3", 1, 3.0, 1486.0, 724.0, 1), true)).unwrap();
        b.use_stock_switching("SS3");
        assert!(matches!(b.pending, Some(crate::Pending::NestedSpecChange { .. })));
        assert_eq!(b.spec.material, 0, "not switched until answered");
        assert!(b.result.formats.iter().all(|f| f.stock_ref != "SS3"));
    }

    #[test]
    fn double_click_on_a_stock_row_never_strands_parts() {
        // RN7: a double-click does what the main button does — when parts
        // would no longer fit it re-nests, all or nothing.
        let (mut a, _dir) = app_with_stock("dblclick");
        a.cfg.stock.use_stock = false;
        a.run_nesting();
        let before = a.result.sheets[0].clone();
        Stock::update(&a.library_at(), |s| s.add_sheet(Item::sheet("TINY", 0, 10.0, 400.0, 300.0, 1), true)).unwrap();
        a.use_stock_default("TINY");
        assert_eq!(a.result.sheets[0], before, "parts untouched");
        assert!(a.stockui.note.as_ref().is_some_and(|(t, ok)| !ok && t.starts_with("Nothing changed")), "{:?}", a.stockui.note);
        Stock::update(&a.library_at(), |s| s.add_sheet(Item::sheet("BIG", 0, 10.0, 3000.0, 1500.0, 1), true)).unwrap();
        a.use_stock_default("BIG");
        assert_eq!(a.result.formats[0].stock_ref, "BIG");
        assert!(a.result.sheets[0].iter().all(|p| a.fits_sheet(p, 0)));
        assert!(a.stockui.note.as_ref().is_some_and(|(_, ok)| *ok));
    }

    #[test]
    fn nesting_takes_the_remnant_first_and_saving_keeps_stock_right() {
        let (mut a, dir) = app_with_stock("flow");
        a.run_nesting();
        assert_eq!(a.total_placed(), 20);
        assert_eq!(a.result.formats[0].stock_ref, "1-1", "remnants before sheets");
        let used_full = a.result.formats.iter().filter(|f| f.stock_ref == "1").count() as i32;
        assert!(used_full >= 1);
        // Saving takes them from stock.
        a.stock_on_save();
        let s = Stock::load(&dir).unwrap();
        assert_eq!(s.get("1-1").unwrap().qty, 0);
        assert_eq!(s.get("1").unwrap().qty, 2 - used_full);
        // A remnant line on the last sheet: the far side goes into stock, once.
        let last = a.result.sheets.len() - 1;
        let mx = a.result.sheets[last].iter().map(|p| p.x + p.w).fold(0.0, f64::max) + 20.0;
        a.cut_lines.resize(last + 1, vec![]);
        a.cut_lines[last] = vec![crate::cutoff::CutLine { pts: vec![[mx, 0.0], [mx, 1500.0]], kind: crate::cutoff::CutKind::Remnant }];
        let note = a.stock_on_save();
        assert!(note.contains("1 remnant(s)"), "{note}");
        let made = a.result.formats[last].made.clone();
        assert_eq!(made.len(), 1);
        let s = Stock::load(&dir).unwrap();
        let r = s.get(&made[0]).unwrap();
        assert_eq!((r.kind, r.qty, r.origin.as_str()), (crate::stock::Kind::NestRemnant, 1, a.result.formats[last].stock_ref.as_str()));
        assert!((r.length - (3000.0 - mx - crate::cutoff::KERF_MM / 2.0)).abs() < 0.5, "{}", r.length);
        assert_eq!(a.stock_on_save(), "", "saving again changes nothing");
        assert_eq!(Stock::load(&dir).unwrap().items.len(), s.items.len());
        // Moving the line remakes the remnant (the old one wasn't used).
        a.cut_lines[last] = vec![crate::cutoff::CutLine { pts: vec![[mx + 100.0, 0.0], [mx + 100.0, 1500.0]], kind: crate::cutoff::CutKind::Remnant }];
        a.stock_on_save();
        let again = a.result.formats[last].made.clone();
        let s2 = Stock::load(&dir).unwrap();
        assert_eq!(s2.items.len(), s.items.len(), "replaced, not added");
        assert!(s2.get(&made[0]).is_none() && s2.get(&again[0]).is_some());
        // Once it's used, moving the line keeps it.
        Stock::update(&a.library_at(), |s| s.take(&again[0], 1, false)).unwrap();
        a.cut_lines[last] = vec![crate::cutoff::CutLine { pts: vec![[mx + 200.0, 0.0], [mx + 200.0, 1500.0]], kind: crate::cutoff::CutKind::Remnant }];
        let note = a.stock_on_save();
        assert_eq!(a.result.formats[last].made, again);
        assert!(note.contains("already in use"), "{note}");
        Stock::update(&a.library_at(), |s| {
            s.give_back(&again[0], 1);
            Ok(())
        })
        .unwrap();
        // Clearing the sheets gives the stock back.
        a.result = nest::NestResult::default();
        a.stock_on_save();
        let s = Stock::load(&dir).unwrap();
        assert_eq!((s.get("1-1").unwrap().qty, s.get("1").unwrap().qty), (1, 2));
    }

    #[test]
    fn undo_past_a_save_follows_the_remnants_in_stock() {
        // RN4, RN6: completed-sheet remnants stored, a sheet re-nested and
        // saved (its remnant replaced), then undone and saved again.
        let (mut a, dir) = app_with_stock("renest-undo");
        a.cfg.stock = stock::StockSettings { keep_completed: true, ..Default::default() };
        a.run_nesting();
        a.stock_on_save();
        let ours = |a: &App| {
            let mut v: Vec<String> = Stock::load(&dir).unwrap().items.into_iter().filter(|x| x.kind == crate::stock::Kind::NestRemnant && x.from_job != "old job").map(|x| x.reference).collect();
            v.sort();
            let mut m: Vec<String> = a.result.formats.iter().flat_map(|f| f.made.clone()).collect();
            m.sort();
            (v, m)
        };
        let (stored, tracked) = ours(&a);
        assert!(!stored.is_empty());
        assert_eq!(stored, tracked);
        let k = a.result.sheets.len() - 1;
        a.cur_sheet = k;
        let layout = a.result.sheets[k].clone();
        a.renest_sheet();
        assert!(a.status.contains("nested again"), "{}", a.status);
        a.stock_on_save();
        let (stored2, tracked2) = ours(&a);
        assert_eq!(stored2, tracked2);
        a.undo();
        assert_eq!(a.result.sheets[k], layout);
        a.stock_on_save();
        let (stored3, tracked3) = ours(&a);
        assert_eq!(stored3, tracked3, "every stored remnant is the job's — none left behind");
        assert_eq!(stored3.len(), stored.len());
    }

    #[test]
    fn a_remnant_sheet_turns_only_while_empty() {
        let (mut a, _dir) = app_with_stock("turn");
        a.run_nesting();
        assert!(a.result.formats[0].remnant);
        a.cur_sheet = 0;
        a.transform_remnant(crate::cutoff::RemnantTurn::Rotate90);
        assert_eq!(a.result.formats[0].w, 1000.0, "refused: parts on it");
        a.result.sheets[0].clear();
        a.empty_sheet_kept = Some(0);
        let area = a.result.formats[0].area_mm2();
        a.transform_remnant(crate::cutoff::RemnantTurn::Rotate90);
        let f = &a.result.formats[0];
        assert!((f.area_mm2() - area).abs() < 1e-6);
        let o = f.outline.as_ref().unwrap();
        assert!(o.outer.iter().all(|p| p[0] >= -1e-9 && p[0] <= f.w + 1e-9 && p[1] >= -1e-9 && p[1] <= f.h + 1e-9), "{o:?}");
        a.transform_remnant(crate::cutoff::RemnantTurn::MirrorX);
        assert!((a.result.formats[0].area_mm2() - area).abs() < 1e-6, "mirroring keeps the area (ring direction fixed)");
    }

    #[test]
    fn semi_automatic_click_adds_a_remnant() {
        let (mut a, _dir) = app_with_stock("semi");
        a.cfg.stock.use_stock = false;
        a.parts[0].qty = 4;
        a.run_nesting();
        a.cur_sheet = 0;
        a.semi_auto_at(crate::remline::SemiMode::ExteriorOrthogonal, [2800.0, 1400.0]);
        assert_eq!(a.remnant_pieces().len(), 1, "{}", a.status);
    }

    #[test]
    fn remnant_marks_go_into_the_program_before_the_remnant_line() {
        let (mut a, _dir) = app_with_stock("marks");
        a.cfg.stock.use_stock = false;
        a.cfg.stock.mark = crate::remmark::MarkSettings { on: true, text: "#300".into(), ..Default::default() };
        a.cfg.stock.auto_remnant_ref = true;
        a.cfg.stock.remnant_ref_format = "R[THK]-[AUT]".into();
        a.parts[0].qty = 4;
        a.run_nesting();
        a.cut_lines = vec![vec![crate::cutoff::CutLine { pts: vec![[1500.0, 0.0], [1500.0, 1500.0]], kind: crate::cutoff::CutKind::Remnant }]];
        let blocks = crate::engine::program_blocks(&a.cut_lines[0], &a.remnant_marks(0), &a.cur_spec(), 0.0);
        let labels: Vec<&str> = blocks.iter().map(|b| b.0.as_str()).collect();
        let m = labels.iter().position(|l| *l == "REMNANT MARK").expect("a mark");
        let r = labels.iter().position(|l| *l == "REMNANT LINE").unwrap();
        assert!(m < r, "{labels:?}");
        // The formatted reference is the one stored on save.
        a.cfg.stock.remnants_on_save = true;
        a.stock_on_save();
        assert_eq!(a.result.formats[0].made, vec!["R10-1".to_string()]);
    }

    /// The marks the window gives (`remnant_marks`, and `remnant_marks_shown`
    /// for drawing) are the engine's for every sheet, with and without a
    /// remnant line, marking on and off, and on a punch.
    #[test]
    fn remnant_marks_shown_and_given_are_the_engines() {
        let (mut a, _dir) = app_with_stock("marks_same");
        a.cfg.stock.use_stock = false;
        a.cfg.stock.auto_remnant_ref = true;
        a.cfg.stock.remnant_ref_format = "R[THK]-[AUT]".into();
        a.parts[0].qty = 9;
        a.run_nesting();
        let n = a.result.sheets.len();
        assert!(n >= 1);
        let ctx = egui::Context::default();
        let mut found = 0;
        for on in [true, false] {
            a.cfg.stock.mark = crate::remmark::MarkSettings { on, text: "#300".into(), ..Default::default() };
            for lines in 0..3 {
                a.cut_lines = (0..n)
                    .map(|k| match (lines + k) % 3 {
                        0 => vec![],
                        1 => vec![crate::cutoff::CutLine { pts: vec![[1500.0, 0.0], [1500.0, 1500.0]], kind: crate::cutoff::CutKind::Remnant }],
                        _ => vec![crate::cutoff::CutLine { pts: vec![[1500.0, 0.0], [1500.0, 1500.0]], kind: crate::cutoff::CutKind::Free }],
                    })
                    .collect();
                for machine in [crate::machine::MachineKind::default(), crate::machine::MachineKind::Punch] {
                    a.spec.machine = machine;
                    for i in 0..n + 1 {
                        let want = stockflow::remnant_marks(&Stock::load_cached(&a.library_dir()), &a.job_sheets(), &a.result.formats, i, &a.cfg.stock);
                        found += want.len();
                        assert_eq!(a.remnant_marks(i), want);
                        assert_eq!(a.remnant_marks_shown(&ctx, i), want);
                    }
                }
            }
        }
        assert!(found > 0, "some sheet has marks");
        // BL87: a sheet's own marks (from an opened program) are given with
        // marking off and with no remnant line, and never on a punch.
        a.result.normalise(&a.spec);
        let own = vec![vec![[10.0, 10.0], [60.0, 10.0]], vec![[10.0, 20.0], [60.0, 20.0]]];
        a.result.formats[0].marks = own.clone();
        for on in [true, false] {
            a.cfg.stock.mark.on = on;
            for line in [None, Some(crate::cutoff::CutKind::Remnant), Some(crate::cutoff::CutKind::Free)] {
                a.cut_lines = vec![line.map(|kind| crate::cutoff::CutLine { pts: vec![[1500.0, 0.0], [1500.0, 1500.0]], kind }).into_iter().collect()];
                for machine in [crate::machine::MachineKind::default(), crate::machine::MachineKind::Punch] {
                    a.spec.machine = machine;
                    let want = stockflow::remnant_marks(&Stock::load_cached(&a.library_dir()), &a.job_sheets(), &a.result.formats, 0, &a.cfg.stock);
                    let punch = machine == crate::machine::MachineKind::Punch;
                    assert_eq!(want.starts_with(&own), !punch, "the sheet's own marks come first, off a punch");
                    if !punch && !(on && line == Some(crate::cutoff::CutKind::Remnant)) {
                        assert_eq!(want, own, "its own marks alone");
                    }
                    assert_eq!(a.remnant_marks(0), want);
                    assert_eq!(a.remnant_marks_shown(&ctx, 0), want);
                }
            }
        }
    }

    /// A stock change the job's booked sheets don't show (the Sheet stock
    /// window, another PC) is drawn within a second: the window asks for a
    /// frame then itself, with no mouse or key moving.
    #[test]
    fn remnant_marks_shown_follow_a_stock_change_within_a_second() {
        let (mut a, _dir) = app_with_stock("marks_follow");
        a.cfg.stock.use_stock = false;
        a.cfg.stock.auto_remnant_ref = true;
        a.cfg.stock.remnant_ref_format = "R[THK]-[AUT]".into();
        a.cfg.stock.mark = crate::remmark::MarkSettings { on: true, text: "#300".into(), ..Default::default() };
        a.parts[0].qty = 9;
        a.run_nesting();
        a.cut_lines = vec![vec![crate::cutoff::CutLine { pts: vec![[1500.0, 0.0], [1500.0, 1500.0]], kind: crate::cutoff::CutKind::Remnant }]];
        let ctx = egui::Context::default();
        let mut shown = vec![];
        // One frame at `t` seconds; returns how soon the window asks for the next.
        let frame = |a: &App, t: f64, shown: &mut Vec<Vec<nest::P>>| {
            let mut out = ctx.run_pass(egui::RawInput { time: Some(t), ..Default::default() }, |c| *shown = a.remnant_marks_shown(c, 0));
            out.textures_delta.clear();
            out.viewport_output.values().map(|v| v.repaint_delay).min().unwrap()
        };
        frame(&a, 10.0, &mut shown);
        let before = shown.clone();
        assert!(!before.is_empty());
        assert_eq!(before, a.remnant_marks(0));
        frame(&a, 10.2, &mut shown);
        Stock::update(&a.library_at(), |s| {
            s.sheet_counter += 40;
            s.remnant_counter += 40;
            Ok(())
        })
        .unwrap();
        let now = a.remnant_marks(0);
        assert_ne!(now, before, "the change moves the mark");
        let wait = frame(&a, 10.4, &mut shown);
        assert!(wait <= std::time::Duration::from_secs_f64(0.85), "a frame is asked for within the second: {wait:?}");
        // The frame it asked for draws the stock as it is now.
        frame(&a, 10.4 + wait.as_secs_f64() + 0.001, &mut shown);
        assert_eq!(shown, now);
    }

    #[test]
    fn prompt_for_references_pauses_the_save_until_named() {
        let (mut a, dir) = app_with_stock("prompt");
        a.cfg.stock.prompt_remnant_ref = true;
        a.cfg.stock.use_stock = false;
        a.parts[0].qty = 4;
        a.run_nesting();
        a.cut_lines = vec![vec![crate::cutoff::CutLine { pts: vec![[1500.0, 0.0], [1500.0, 1500.0]], kind: crate::cutoff::CutKind::Remnant }]];
        let file = dir.join("job.snjob");
        a.save_job_to(&file);
        assert!(!file.exists(), "paused for names");
        let nm = a.naming.as_ref().expect("naming step");
        assert_eq!(nm.rows.len(), 1);
        assert!(!nm.rows[0].reference.is_empty(), "a suggestion is filled in");
        // OK with a name of our own.
        let mut names = BTreeMap::new();
        names.insert((nm.rows[0].sheet, nm.rows[0].piece), "RACK-C-7".to_string());
        a.naming = None;
        a.remnant_names = Some(names);
        a.save_job_to(&file);
        assert!(file.exists());
        assert!(Stock::load(&dir).unwrap().get("RACK-C-7").is_some());
        assert_eq!(a.result.formats[0].made, vec!["RACK-C-7".to_string()]);
        // Nothing new to name: saving goes straight through.
        a.save_job_to(&file);
        assert!(a.naming.is_none());
    }

    fn two_sizes(tag: &str) -> (App, crate::testdir::TestDir) {
        let (mut a, dir) = app_with_stock(tag);
        let mut s = Stock::default();
        s.add_sheet(Item::sheet("BIG", 0, 10.0, 3000.0, 1500.0, 5), true).unwrap();
        s.add_sheet(Item::sheet("SMALL", 0, 10.0, 1000.0, 1000.0, 5), true).unwrap();
        s.save(&dir).unwrap();
        a.parts[0].qty = 4;
        a.cfg.stock.fallback_job_size = false;
        (a, dir)
    }

    #[test]
    fn best_sheet_combination_and_best_format_pick_the_small_sheet() {
        let (mut a, _dir) = two_sizes("combo");
        a.run_nesting();
        assert_eq!(a.result.formats[0].stock_ref, "BIG", "largest first, no search");
        a.cfg.stock.best_combination = true;
        a.cfg.stock.combination_min = 0.2;
        a.run_nesting();
        assert_eq!(a.result.formats.iter().map(|f| f.stock_ref.as_str()).collect::<Vec<_>>(), ["SMALL"]);
        a.cfg.stock.best_combination = false;
        a.cfg.stock.best_format = true;
        a.run_nesting();
        assert_eq!(a.result.formats.iter().map(|f| f.stock_ref.as_str()).collect::<Vec<_>>(), ["SMALL"]);
        assert_eq!(a.total_placed(), 4);
    }

    #[test]
    fn without_stock_for_the_job_nesting_uses_the_job_size() {
        let (mut a, _dir) = app_with_stock("none");
        a.spec.thickness = 3.0; // nothing in stock at 3 mm
        a.run_nesting();
        assert!(a.result.formats.iter().all(|f| f.stock_ref.is_empty() && f.w == 3000.0));
        assert_eq!(a.stock_on_save(), "");
    }

    #[test]
    fn low_efficiency_stock_sheets_are_dropped() {
        let (mut a, _dir) = app_with_stock("eff");
        a.parts[0].qty = 1; // one small part: the remnant would be ~10 % used
        a.cfg.stock.min_efficiency = 0.5;
        a.run_nesting();
        assert!(a.result.formats.iter().all(|f| f.stock_ref != "1-1"), "{:?}", a.result.formats);
    }
}

/// Two PCs drawing on one sheet stock (STK-9): two windows on one Library
/// folder, each with its own user and PC, going by one clock the test moves.
#[cfg(test)]
mod two_pcs {
    use crate::nest::{Part, Shape};
    use crate::shared::{Clock, Who};
    use crate::stock::{self, Item, Stock};
    use crate::App;
    use std::path::Path;
    use std::time::Duration;

    /// 2026-11-09 09:20 UTC: a test clock shows UTC.
    const NOV_9_0920: u64 = 1_794_216_000;

    fn scratch(tag: &str) -> crate::testdir::TestDir {
        let dir = crate::testdir::TestDir::new(&format!("two_pcs_stock_{tag}"));
        dir
    }

    /// A Library whose sheet stock holds these 10 mm mild steel sheets
    /// (reference, length, width, how many).
    fn library_with(dir: &Path, sheets: &[(&str, f64, f64, i32)]) {
        crate::library::create(dir).unwrap();
        let mut s = Stock::default();
        for (r, l, w, n) in sheets {
            s.add_sheet(Item::sheet(r, 0, 10.0, *l, *w, *n), true).unwrap();
        }
        s.save(dir).unwrap();
    }

    /// `user`'s window on `pc`, on the Library in `dir`, with the open job
    /// `job`: 10 mm mild steel, six 300 × 200 parts (one sheet's worth),
    /// nested from the stock.
    fn window(dir: &Path, user: &str, pc: &str, clock: &Clock, job: &str) -> App {
        let mut a = App::new(None);
        a.cfg.library_dir = dir.display().to_string();
        a.who = Who::new(user, pc);
        a.clock = clock.clone();
        a.cfg.stock = stock::StockSettings::default();
        a.job_name = job.into();
        a.spec.material = 0;
        a.spec.thickness = 10.0;
        a.spec.w = 3000.0;
        a.spec.h = 1500.0;
        a.parts = vec![Part { name: "DEMO-P1".into(), shape: Shape::Rectangle, w: 300.0, h: 200.0, qty: 6, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        a.group_nest = false;
        a.held.clear();
        a
    }

    fn sheets(a: &App) -> Vec<String> {
        a.result.formats.iter().take(a.result.sheets.len()).map(|f| f.stock_ref.clone()).collect()
    }

    /// SV10: both PCs plan on the last 3000 × 1500 sheet. Sam on PROG-1
    /// saves first and takes it; Kim's save on PROG-2 ten minutes later says
    /// who took it and when, takes nothing, and says what to do.
    #[test]
    fn a_save_that_finds_the_last_sheet_gone_says_who_took_it_and_when() {
        let dir = scratch("last_sheet");
        library_with(&dir, &[("S-1", 3000.0, 1500.0, 1)]);
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = window(&dir, "sam", "PROG-1", &clock, "DEMO-001 frames");
        let mut prog2 = window(&dir, "kim", "PROG-2", &clock, "DEMO-002 brackets");
        prog1.run_nesting();
        prog2.run_nesting();
        assert_eq!((sheets(&prog1), sheets(&prog2)), (vec!["S-1".to_string()], vec!["S-1".to_string()]));
        prog1.save_job_to_library();
        assert_eq!(Stock::load(&dir).unwrap().get("S-1").map(|s| s.qty), Some(0), "{}", prog1.status);
        clock.advance(Duration::from_secs(10 * 60));
        prog2.save_job_to_library();
        assert!(prog2.job_lib_id.is_some(), "the job itself is saved: {}", prog2.status);
        assert!(prog2.status.contains("sam on PROG-1 took the last 3000 × 1500 (S-1) at 09:20"), "{}", prog2.status);
        assert!(prog2.status.contains("Do All"), "says what to do: {}", prog2.status);
        assert!(!prog2.status.contains("stock not updated"), "{}", prog2.status);
        // Nothing was taken for PROG-2's job: saving again retries (SV7).
        assert!(prog2.held.is_empty(), "{:?}", prog2.held);
        let s1 = Stock::load(&dir).unwrap().get("S-1").cloned().unwrap();
        assert_eq!(s1.qty, 0);
        // PROG-2's stock list says who changed the sheet and took it (SV9).
        assert_eq!(s1.changed_note(&prog2.clock), "Changed by sam on PROG-1, 9 Nov 09:20\nLast taken: 1 by sam on PROG-1, 9 Nov 09:20");
    }

    /// SV11: both PCs plan on the last 3000 × 1500 sheet; PROG-1 saves and
    /// takes it. Do All on PROG-2 then plans from the stock as it is now (a
    /// 2000 × 1000), and PROG-2's save takes that one without a word about
    /// PROG-1.
    #[test]
    fn do_all_plans_from_the_stock_as_it_is_now() {
        let dir = scratch("do_all");
        library_with(&dir, &[("S-1", 3000.0, 1500.0, 1), ("S-2", 2000.0, 1000.0, 3)]);
        let clock = Clock::at(NOV_9_0920);
        let mut prog1 = window(&dir, "sam", "PROG-1", &clock, "DEMO-001 frames");
        let mut prog2 = window(&dir, "kim", "PROG-2", &clock, "DEMO-002 brackets");
        prog1.run_nesting();
        prog2.run_nesting();
        assert_eq!((sheets(&prog1), sheets(&prog2)), (vec!["S-1".to_string()], vec!["S-1".to_string()]), "largest first");
        prog1.save_job_to_library();
        clock.advance(Duration::from_secs(5 * 60));
        prog2.run_nesting();
        assert_eq!(sheets(&prog2), vec!["S-2".to_string()], "{}", prog2.status);
        prog2.save_job_to_library();
        assert!(!prog2.status.contains("PROG-1") && !prog2.status.contains("stock not updated"), "{}", prog2.status);
        let s = Stock::load(&dir).unwrap();
        assert_eq!((s.get("S-1").map(|i| i.qty), s.get("S-2").map(|i| i.qty)), (Some(0), Some(2)));
    }
}

/// How many of these placed parts would not fit on a stock item.
fn misfits(placed: &[crate::nest::Placed], spec: &crate::nest::SheetSpec, it: &Item) -> usize {
    let mut sp = spec.clone();
    sp.w = it.length;
    sp.h = it.width;
    placed.iter().filter(|p| !sp.fits(p)).count()
}
