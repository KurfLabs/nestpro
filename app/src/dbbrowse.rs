//! The Database window: sign in to the chosen connection's SQL Server
//! database (read-only). For a Lantek Expert database it shows the Job
//! Explorer tree and each job's parts, nestings and CNC programs; for any
//! database it lists the tables with row counts and shows their first rows.

use crate::design::ChoiceList;
use crate::dbquery::{self, Table};
use crate::design::{self, Tone};
use crate::theme::th;
use crate::ui_parts::*;
use crate::App;
use eframe::egui;
use egui::RichText;
use std::sync::mpsc::Receiver;

/// Keep the preview, automatic reads and Open action in agreement: an
/// empty SQL login must never look like a selected Windows account.
pub(crate) fn connection_hint(c: &crate::settings::Connection) -> Option<&'static str> {
    if c.server.trim().is_empty() {
        Some("Enter a server in Connections to test or open the database.")
    } else if !c.windows && c.user.trim().is_empty() {
        Some("Enter a user name in Connections to sign in with SQL Server.")
    } else {
        None
    }
}

/// What a running query will fill in.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    Tables,
    Rows(String),
    Jobs,
    Folders,
    /// (job, view in dbquery::JOB_VIEWS)
    JobDetail(String, usize),
}

#[derive(Default)]
pub struct DbBrowser {
    pub open: bool,
    raise: bool,
    /// Typed for a SQL login without a remembered password; memory only.
    pub password: String,
    pub tables: Vec<(String, String)>,
    pub filter: String,
    pub job_filter: String,
    pub current: Option<String>,
    pub data: Table,
    pub status: String,
    pub pending: Option<(Want, Receiver<Result<Table, String>>)>,
    /// Shown page: 0 jobs, 1 all tables.
    pub page: usize,
    pub jobs: Table,
    pub tree: dbquery::JobTree,
    pub job: Option<String>,
    pub job_view: usize,
    pub job_data: Table,
}

impl DbBrowser {
    pub(crate) fn show(&mut self) {
        self.raise = self.open;
        self.open = true;
    }

    /// Folder indices refer to one particular job list. Until its folders
    /// arrive (or if reading them fails) show the new list without grouping.
    fn replace_jobs(&mut self, jobs: Table) {
        self.tree = dbquery::job_tree(&Table::default(), &jobs);
        self.jobs = jobs;
        if self.job.as_ref().is_some_and(|id| !self.jobs.rows.iter().any(|r| r.first() == Some(id))) {
            self.job = None;
            self.job_data = Table::default();
        }
    }

    /// Drop the previous connection’s rows, password and pending reply.
    pub fn reset_connection(&mut self) {
        *self = Self { open: self.open, ..Default::default() };
    }
}

impl App {
    pub(crate) fn db_query(&mut self, want: Want, sql: String) {
        let Some(db) = self.cfg.conn().cloned() else {
            self.dbb.status = "No connection yet — add one in Settings → Connections.".into();
            return;
        };
        if let Some(hint) = connection_hint(&db) {
            self.dbb.status = hint.into();
            return;
        }
        let pw = self.dbb.password.clone();
        self.dbb.status = match &want {
            Want::Tables => format!("Signing in to {} on {}…", db.database, db.server),
            Want::Rows(t) => format!("Reading {t}…"),
            Want::Jobs => "Reading jobs…".into(),
            Want::Folders => "Reading the Job Explorer folders…".into(),
            Want::JobDetail(j, _) => format!("Reading job {j}…"),
        };
        self.dbb.pending = Some((want, crate::shared::in_background(move || dbquery::run_conn(&db, &pw, &sql))));
    }

    /// Can the active connection sign in without asking (Windows account or
    /// a remembered / typed password)?
    pub(crate) fn db_ready(&self) -> bool {
        self.cfg.conn().is_some_and(|c| connection_hint(c).is_none() && (c.windows || !c.password_enc.is_empty() || !self.dbb.password.is_empty()))
    }

    /// Show the database window; it loads the jobs right away when the
    /// connection can sign in by itself (otherwise it waits for a password —
    /// failed sign-ins can lock a SQL account).
    pub fn open_db_browser(&mut self) {
        self.dbb.show();
        if self.shot_mode_now() {
            return;
        }
        if self.db_ready() && self.dbb.jobs.rows.is_empty() && self.dbb.pending.is_none() {
            self.db_open_now();
        } else if self.cfg.conn().is_none() {
            self.dbb.status = "No connection yet — add one in Settings → Connections.".into();
        } else if let Some(hint) = self.cfg.conn().and_then(connection_hint) {
            self.dbb.status = hint.into();
        } else if !self.db_ready() && self.dbb.status.is_empty() {
            self.dbb.status = "Type the password (or set one up in Settings → Connections), then Open.".into();
        }
    }

    /// Sign in and read the jobs (then the folders).
    pub fn db_open_now(&mut self) {
        self.dbb.page = 0;
        self.db_query(Want::Jobs, dbquery::jobs_sql());
    }

    /// The Jobs page: recent jobs on the left; for the chosen job, its parts,
    /// its nestings with their CNC programs, or the parts on them.
    fn db_jobs_page(&mut self, ui: &mut egui::Ui, pick: &mut Option<(String, usize)>) {
        let listed = std::cell::Cell::new(false);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                let w = (ui.available_width() * 0.34).clamp(242.0, 354.0);
                ui.set_width(w);
                design::search(ui, &mut self.dbb.job_filter, "Find a job or folder", w - 8.0);
                let needle = self.dbb.job_filter.trim().to_lowercase();
                let t = &self.dbb.jobs;
                if t.rows.is_empty() {
                    ui.label(design::secondary("Open a database to browse job folders and part counts."));
                }
                let db_name = self.cfg.conn().map(|d| d.database.clone()).unwrap_or_default();
                let cur = self.dbb.job.clone();
                let view = self.dbb.job_view;
                egui::ScrollArea::vertical().id_salt(("db_jobs", needle.is_empty())).max_height(ui.available_height().max(94.0)).show(ui, |ui| {
                    let job_row = |ui: &mut egui::Ui, j: usize, pick: &mut Option<(String, usize)>| {
                        let r = &t.rows[j];
                        let job = r.first().cloned().unwrap_or_default();
                        let name = r.get(1).cloned().unwrap_or_default();
                        let counts = format!("{} · {}", design::count(r.get(3).map_or("0", |s| s), "part"), design::count(r.get(4).map_or("0", |s| s), "nesting"));
                        let label = if name.is_empty() || name == job { job.clone() } else { format!("{job}  {name}") };
                        let selected = cur.as_ref() == Some(&job);
                        if selected { listed.set(true); }
                        let row = design::record(ui, &label, &counts, "", None, selected);
                        if row.on_hover_text(r.get(2).cloned().unwrap_or_default()).clicked() {
                            *pick = Some((job, view));
                        }
                    };
                    if !needle.is_empty() {
                        let (fs, js) = dbquery::search(&self.dbb.tree, t, &needle);
                        for &k in &fs {
                            folder(ui, &self.dbb.tree, k, &job_row, pick, true);
                        }
                        for &j in js.iter().take(dbquery::SEARCH_MAX) {
                            job_row(ui, j, pick);
                        }
                        if js.len() > dbquery::SEARCH_MAX {
                            ui.label(RichText::new(format!("{} more jobs — type more to narrow it down", js.len() - dbquery::SEARCH_MAX)).size(11.0).color(th().text_dim));
                        }
                        if fs.is_empty() && js.is_empty() {
                            ui.label(RichText::new("No folder or job matches.").size(11.5).color(th().text_dim));
                        }
                        return;
                    }
                    if t.rows.is_empty() {
                        return;
                    }
                    fn folder(ui: &mut egui::Ui, tree: &dbquery::JobTree, k: usize, row: &dyn Fn(&mut egui::Ui, usize, &mut Option<(String, usize)>), pick: &mut Option<(String, usize)>, found: bool) {
                        let f = &tree.folders[k];
                        egui::CollapsingHeader::new(RichText::new(format!("{}  ({})", f.name, f.jobs.len())).size(12.0)).id_salt(("dbfolder", &f.id, found)).default_open(found).show(ui, |ui| {
                            for &c in &f.children {
                                folder(ui, tree, c, row, pick, false);
                            }
                            for &j in f.jobs.iter().take(dbquery::FOLDER_MAX) {
                                row(ui, j, pick);
                            }
                            if f.jobs.len() > dbquery::FOLDER_MAX {
                                ui.label(RichText::new(format!("{} more — search to find them", f.jobs.len() - dbquery::FOLDER_MAX)).size(11.0).color(th().text_dim));
                            }
                        });
                    }
                    let tree = &self.dbb.tree;
                    egui::CollapsingHeader::new(design::heading(ui, format!("Jobs · {db_name}"), 13.5)).id_salt("dbjobsroot").default_open(true).show(ui, |ui| {
                        for &k in &tree.roots {
                            folder(ui, tree, k, &job_row, pick, false);
                        }
                        for &j in &tree.loose {
                            job_row(ui, j, pick);
                        }
                    });
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                let Some(job) = self.dbb.job.clone() else {
                    design::section(ui, "Job details", "Select a job to see parts ordered, nests, CNC programs and the parts on each nest.", |_| {});
                    return;
                };
                preview_heading(ui, &format!("Job {job}"), !listed.get() && !self.dbb.job_filter.trim().is_empty());
                ui.horizontal_wrapped(|ui| {
                    for (k, name) in dbquery::JOB_VIEWS.iter().enumerate() {
                        if design::tab(ui, name, self.dbb.job_view == k).clicked() {
                            *pick = Some((job.clone(), k));
                        }
                    }
                });
                table_grid(ui, "db_job_rows", "db_job_detail", &self.dbb.job_data);
            });
        });
    }

    /// Collect finished database queries — every frame, so the Job Explorer
    /// fills in even when the Database window is closed.
    pub fn db_poll(&mut self, ctx: &egui::Context) {
        let mut then_folders = false;
        if let Some((want, rx)) = &self.dbb.pending {
            match rx.try_recv() {
                Ok(res) => {
                    let want = want.clone();
                    self.dbb.pending = None;
                    match (want, res) {
                        (Want::Tables, Ok(t)) => {
                            let mut v: Vec<(String, String)> = t.rows.iter().filter(|r| !r.is_empty()).map(|r| (r[0].clone(), r.get(1).cloned().unwrap_or_default())).collect();
                            // Expert's main tables first.
                            v.sort_by_key(|(n, _)| (dbquery::describe(n).is_none(), n.clone()));
                            self.dbb.status = format!("Signed in — {} tables.", v.len());
                            if self.dbb.current.as_ref().is_some_and(|name| !v.iter().any(|row| &row.0 == name)) {
                                self.dbb.current = None;
                                self.dbb.data = Table::default();
                            }
                            self.dbb.tables = v;
                        }
                        (Want::Rows(name), Ok(t)) => {
                            self.dbb.status = format!("{name}: first {} rows.", t.rows.len());
                            self.dbb.current = Some(name);
                            self.dbb.data = t;
                        }
                        (Want::Jobs, Ok(t)) => {
                            self.dbb.status = format!("Signed in — {} jobs.", t.rows.len());
                            self.dbb.replace_jobs(t);
                            then_folders = true;
                        }
                        (Want::Folders, Ok(t)) => {
                            self.dbb.tree = dbquery::job_tree(&t, &self.dbb.jobs);
                            self.dbb.status = format!("Signed in — {} jobs in {} folders.", self.dbb.jobs.rows.len(), self.dbb.tree.folders.len());
                        }
                        (Want::JobDetail(j, v), Ok(t)) => {
                            self.dbb.status = format!("Job {j}: {} — {} rows.", dbquery::JOB_VIEWS[v.min(2)].to_lowercase(), t.rows.len());
                            self.dbb.job = Some(j);
                            self.dbb.job_view = v;
                            self.dbb.job_data = t;
                        }
                        (_, Err(e)) => self.dbb.status = format!("✖ {e}"),
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
                Err(_) => {
                    self.dbb.status = "✖ The database request stopped. Open the database to try again.".into();
                    self.dbb.pending = None;
                }
            }
        }
        if then_folders {
            self.db_query(Want::Folders, dbquery::folders_sql());
        }
    }

    /// Open a database job in the Database window (its parts first).
    pub fn db_show_job(&mut self, job: String) {
        self.dbb.show();
        self.dbb.page = 0;
        let sql = dbquery::job_sql(0, &job);
        self.db_query(Want::JobDetail(job, 0), sql);
    }

    pub fn db_browser(&mut self, ctx: &egui::Context) {
        self.db_poll(ctx);
        if !self.dbb.open {
            return;
        }
        design::raise(ctx, "db_browser", &mut self.dbb.raise);
        let mut open = !crate::design::escape(ctx, "db_browser");
        let mut pick: Option<String> = None;
        let mut reload = false;
        let mut job_pick: Option<(String, usize)> = None;
        let mut settings = false;
        let mut switch: Option<usize> = None;
        let conns: Vec<String> = self.cfg.connections.iter().map(|c| c.name.clone()).collect();
        let cur = self.cfg.conn().cloned().unwrap_or_default();
        design::window(ctx, "db_browser", "Database", [1116.0, 684.0], [700.0, 444.0]).open(&mut open).show(ctx, |ui| {
            design::window_body(ui);
            let busy = self.dbb.pending.is_some();
            let ready = self.db_ready();
            let hint = connection_hint(&cur);
            let signed_in = !self.dbb.jobs.rows.is_empty() || !self.dbb.tables.is_empty();
            let mut open_now = false;
            design::inset(ui, "", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(design::heading(ui, "Connection", 14.0));
                    if conns.is_empty() {
                        ui.label(design::secondary("None configured"));
                    } else {
                        egui::ComboBox::from_id_salt("db_conn_pick").width(192.0).truncate()
                            .selected_text(&cur.name).show_choices(ui, |ui| {
                            for (k, n) in conns.iter().enumerate() {
                                if ui.selectable_label(k == self.cfg.active_conn, n).clicked() {
                                    switch = Some(k);
                                }
                            }
                        }).response.accessible_name("Database connection");
                        if !cur.windows && cur.password_enc.is_empty() {
                            let r = ui.add(egui::TextEdit::singleline(&mut self.dbb.password).password(true).hint_text("Password").desired_width(136.0)).accessible_name("Database password")
                                .on_hover_text("Kept in memory only. Use Settings → Connections → Remember to store it encrypted.");
                            open_now |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        }
                        let label = if signed_in { "Reload" } else { "Open database" };
                        open_now |= design::named_primary(ui, "Open or reload database", label, !busy && hint.is_none())
                            .on_disabled_hover_text(if busy { "A request is running." } else { hint.unwrap_or_default() }).clicked();
                    }
                    settings |= action_button(ui, "Connection…", Icon::Plug).on_hover_text("Manage connections, sign-in and server tests").clicked();
                    design::badge(ui, Tone::Neutral, "Read only");
                });
                if !conns.is_empty() && hint.is_none() {
                    let account = if cur.windows { "Windows account".to_string() } else { format!("SQL login · {}", cur.user) };
                    ui.add(egui::Label::new(design::secondary(format!("{}  /  {}  ·  {account}", cur.server, cur.database))).wrap());
                }
            });
            if open_now && !busy && hint.is_none() {
                if self.dbb.page == 0 {
                    job_pick = Some((String::new(), usize::MAX));
                } else {
                    reload = true;
                }
            }
            let status = &self.dbb.status;
            if !busy && (status.starts_with('✖') || !ready || !signed_in) {
                let mut text = if conns.is_empty() {
                    "Add a connection to browse jobs and tables.".to_owned()
                } else if let Some(hint) = hint {
                    hint.to_owned()
                } else if status.is_empty() {
                    if ready { "Open the database to load jobs and tables.".to_owned() }
                    else { "Enter your password, then open the database.".to_owned() }
                } else {
                    status.trim_start_matches("✖ ").to_string()
                };
                if let Some(advice) = dbquery::advice(status) {
                    text.push('\n');
                    text.push_str(advice);
                }
                egui::ScrollArea::vertical().id_salt("db_message").max_height(92.0).auto_shrink([false, true]).show(ui, |ui| {
                    design::message(ui, if status.starts_with('✖') { Tone::Warning } else { Tone::Info }, &text);
                });
            }
            ui.horizontal_wrapped(|ui| {
                if design::tab(ui, "Jobs", self.dbb.page == 0).clicked() {
                    self.dbb.page = 0;
                }
                if design::tab(ui, "All tables", self.dbb.page == 1).clicked() {
                    self.dbb.page = 1;
                    reload |= self.dbb.tables.is_empty() && !busy && ready;
                }
                if busy { ui.spinner(); }
                if busy || (signed_in && !status.starts_with('✖')) {
                    ui.add(egui::Label::new(design::secondary(status)).truncate());
                }
            });
            ui.separator();
            if self.dbb.page == 0 {
                self.db_jobs_page(ui, &mut job_pick);
                return;
            }
            let mut listed = false;
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    let w = (ui.available_width() * 0.29).clamp(232.0, 306.0);
                    ui.set_width(w);
                    design::search(ui, &mut self.dbb.filter, "Find a table", w - 8.0);
                    egui::ScrollArea::vertical().id_salt("db_tables").max_height(ui.available_height().max(86.0)).show(ui, |ui| {
                        let needle = self.dbb.filter.trim().to_lowercase();
                        let mut any = false;
                        let mut row = |ui: &mut egui::Ui, name: &str, count: &str, detail: &str| {
                            if !needle.is_empty() && !name.to_lowercase().contains(&needle) && !detail.to_lowercase().contains(&needle) {
                                return;
                            }
                            any = true;
                            let selected = self.dbb.current.as_deref() == Some(name);
                            listed |= selected;
                            if design::record(ui, name, detail, count, None, selected).clicked() {
                                pick = Some(name.to_string());
                            }
                        };
                        if self.dbb.tables.is_empty() {
                            ui.label(design::caption(ui, "Common tables"));
                            for (name, detail, _) in dbquery::LANTEK_TABLES {
                                row(ui, name, "", detail);
                            }
                        }
                        for (name, rows) in &self.dbb.tables {
                            row(ui, name, rows, dbquery::describe(name).unwrap_or_default());
                        }
                        if !any { ui.label(design::secondary("No tables match this search.")); }
                    });
                });
                ui.separator();
                ui.vertical(|ui| {
                    if let Some(cur) = &self.dbb.current {
                        preview_heading(ui, cur, !listed && !self.dbb.filter.trim().is_empty());
                        if let Some(d) = dbquery::describe(cur) {
                            ui.label(design::secondary(d));
                        }
                        table_grid(ui, "db_rows", "db_grid_rows", &self.dbb.data);
                    } else {
                        design::section(ui, "Table preview", "Choose a table to see its first rows. Hover over a shortened value to read the full cell.", |_| {});
                    }
                });
            });
        });
        if settings {
            self.open_settings(crate::settings_ui::Section::Connections);
        }
        if let Some(k) = switch {
            if k != self.cfg.active_conn {
                self.cfg.active_conn = k;
                self.dbb.reset_connection();
                self.open_db_browser();
            }
        }
        if reload {
            self.db_query(Want::Tables, dbquery::tables_sql());
        }
        match job_pick {
            Some((_, usize::MAX)) => self.db_query(Want::Jobs, dbquery::jobs_sql()),
            Some((j, v)) => {
                let sql = dbquery::job_sql(v, &j);
                self.db_query(Want::JobDetail(j, v), sql);
            }
            None => {}
        }
        if let Some(n) = pick {
            if let Some(sql) = dbquery::browse_sql(&n) {
                self.db_query(Want::Rows(n), sql);
            }
        }
        if !open {
            self.dbb.open = false;
        }
    }
}

/// UX10: filtering the directory keeps the last records available for
/// comparison. Identify them even when their row is outside the results.
fn preview_heading(ui: &mut egui::Ui, title: &str, hidden: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::Label::new(design::heading(ui, title, 15.0)).truncate());
        if hidden {
            design::badge(ui, Tone::Warning, "Outside search results")
                .on_hover_text("The preview stays open while you search. Clear the search or select another result.");
        }
    });
}

/// Keep the column names still when moving down the records. Only lay out
/// visible rows and cells. A shortened value remains available on hover.
fn table_grid(ui: &mut egui::Ui, scroll_id: &str, grid_id: &str, t: &Table) {
    if t.rows.is_empty() {
        design::message(ui, Tone::Neutral, "This query returned no rows.");
        return;
    }
    // Size short columns from the actual typefaces. On a scaled display
    // a narrow quantity column can be the difference between one page and two.
    let header = design::weight(ui, 12.5);
    let digit = ui.painter().layout_no_wrap("0".into(), egui::FontId::monospace(12.5), th().text).size().x;
    let widths: Vec<f32> = t.cols.iter().enumerate().map(|(index, name)| {
        let max = t.rows.iter().take(36).filter_map(|r| r.get(index))
            .map(|cell| cell.chars().take(36).count()).max().unwrap_or(0);
        let title = ui.painter().layout_no_wrap(name.clone(), header.clone(), th().text).size().x;
        ((max as f32 * digit).max(title) + 18.0).ceil().clamp(54.0, 264.0)
    }).collect();
    let width = widths.iter().sum::<f32>().max(ui.available_width() - 12.0);
    let h = (ui.available_height() - 46.0).max(60.0);
    let row = |ui: &mut egui::Ui, fields: &[String], header: bool, even: bool| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(width, 29.0), egui::Sense::hover());
        let fill = if header { th().accent_soft } else if ui.rect_contains_pointer(r) { th().hover }
            else if even { th().card } else { th().pane_header };
        ui.painter().rect_filled(r, 1, fill);
        let mut x = r.left();
        for (field, &w) in fields.iter().zip(&widths) {
            let cell = egui::Rect::from_min_size(egui::pos2(x + 7.0, r.top()), egui::vec2(w - 14.0, r.height()));
            x += w;
            if !ui.is_rect_visible(cell) { continue; }
            let label = if header { design::heading(ui, field, 12.5).color(th().accent_fg) }
                else { RichText::new(dbquery::cell(field)).monospace().size(12.5) };
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cell).layout(egui::Layout::left_to_right(egui::Align::Center)));
            child.add(egui::Label::new(label).truncate().show_tooltip_when_elided(false)).on_hover_text(field);
        }
    };
    egui::ScrollArea::horizontal().id_salt(scroll_id).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        row(ui, &t.cols, true, true);
        egui::ScrollArea::vertical().id_salt(grid_id).max_height(h).auto_shrink([false, true]).show_rows(ui, 29.0, t.rows.len(), |ui, range| {
            for k in range {
                row(ui, &t.rows[k], false, k % 2 == 0);
            }
        });
    });
}

impl App {
    /// Desktop review data. This path never opens a server connection.
    pub fn demo_database(&mut self, page: &str) {
        if self.shot.is_none() { return; }
        self.cfg.connections = vec![crate::settings::Connection {
            name: "Sample database".into(), server: "srv".into(), database: "Demo".into(), ..Default::default()
        }];
        self.cfg.active_conn = 0;
        if matches!(page, "connection" | "login") {
            self.cfg.connections[0].windows = page != "login";
            return;
        }
        let db = &mut self.dbb;
        db.open = true;
        if page == "error" {
            db.status = "✖ The server was not found.".into();
            return;
        }
        db.replace_jobs(dbquery::parse_tsv("Reference\tJob\tDate\tParts\tNests\nDEMO-001\tFrame\t2026-01-07\t12\t2\nDEMO-002\tCover\t2026-01-09\t4\t1"));
        db.job = Some("DEMO-001".into());
        db.job_data = dbquery::parse_tsv("Reference\tDescription\tQty\tMaterial\tThickness\nDEMO-P1\tFrame plate\t8\tMild steel\t3 mm\nDEMO-P2\tGusset\t4\tMild steel\t3 mm");
        db.page = usize::from(page == "tables");
        db.tables = vec![("Sheets".into(), "2".into()), ("Products".into(), "12".into())];
        db.current = Some("Sheets".into());
        db.data = dbquery::parse_tsv("Sheet\tMaterial\tLength\tWidth\tQuantity\nDEMO-S1\tMild steel\t3000 mm\t1500 mm\t12\nDEMO-S2\tStainless steel\t2000 mm\t1000 mm\t4");
        db.status = "Showing sample records".into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_identifies_an_open_preview_outside_the_results_without_reading_again() {
        let mut app = App::new(Some("demo.png".into()));
        let ctx = egui::Context::default();
        let draw = |app: &mut App| {
            let mut text = String::new();
            for _ in 0..4 {
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 680.0))), ..Default::default() };
                let mut out = ctx.run_pass(input, |ctx| app.db_browser(ctx));
                out.textures_delta.clear();
                text = crate::ui_parts::shown_text(&out);
            }
            text
        };
        app.demo_database("tables");
        assert!(!draw(&mut app).contains("Outside search results"));
        app.dbb.filter = "products".into();
        let text = draw(&mut app);
        assert!(text.contains("Outside search results") && text.contains("DEMO-S1"), "{text}");
        app.dbb.filter.clear();
        assert!(!draw(&mut app).contains("Outside search results"));
        app.dbb.page = 0;
        app.dbb.job_filter = "cover".into();
        let text = draw(&mut app);
        assert!(text.contains("Outside search results") && text.contains("DEMO-P1"), "{text}");
        app.dbb.job_filter = "frame".into();
        assert!(!draw(&mut app).contains("Outside search results"));
        assert!(app.dbb.pending.is_none());
    }

    #[test]
    fn returning_from_connections_brings_the_browser_back_in_tube() {
        let mut app = App::new(Some("demo.png".into()));
        app.switch_workspace(crate::Workspace::Tube);
        app.demo_database("tables");
        let ctx = egui::Context::default();
        let frame = |app: &mut App, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1160.0, 850.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.frame_ui(ui));
            out.textures_delta.clear();
            out
        };
        let draw = |app: &mut App| {
            for _ in 0..3 { frame(app, vec![]); }
            frame(app, vec![])
        };
        draw(&mut app);
        assert!(design::window_keys(&ctx, "db_browser"));
        app.open_settings(crate::settings_ui::Section::Connections);
        let settings = draw(&mut app);
        assert!(design::window_keys(&ctx, "settings_window"));
        let pos = crate::ui_parts::text_center(&settings, "Open database…").unwrap();
        frame(&mut app, vec![egui::Event::PointerMoved(pos)]);
        let click = |pressed| egui::Event::PointerButton {
            pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut app, vec![click(true), click(false)]);
        draw(&mut app);
        assert_eq!(app.dbb.page, 0);
        assert!(design::window_keys(&ctx, "db_browser"));
        assert!(app.in_tube() && app.dbb.pending.is_none());
    }

    #[test]
    fn incomplete_sign_in_explains_what_to_enter_without_starting_a_read() {
        let mut a = App::new(Some("demo.png".into()));
        a.demo_database("login");
        a.dbb.password = "sample".into();
        assert!(!a.db_ready());
        a.db_open_now();
        assert!(a.dbb.pending.is_none());
        assert!(a.dbb.status.contains("user name"));
        a.cfg.connections[0].user = "demo".into();
        assert!(a.db_ready());
        a.dbb.password.clear();
        assert!(!a.db_ready());
        a.cfg.connections[0].windows = true;
        assert!(a.db_ready());
        a.cfg.connections[0].server = " ".into();
        assert!(!a.db_ready());
        a.db_open_now();
        assert!(a.dbb.pending.is_none() && a.dbb.status.contains("server"));
    }

    #[test]
    fn refreshed_jobs_are_browsable_while_the_new_folder_tree_loads() {
        let mut db = DbBrowser::default();
        db.replace_jobs(dbquery::parse_tsv("Job\nDEMO-001\nDEMO-002"));
        db.job = Some("DEMO-002".into());
        db.job_data = dbquery::parse_tsv("Part\nDEMO-P1");
        db.replace_jobs(dbquery::parse_tsv("Job\nDEMO-001"));
        assert_eq!(db.tree.loose, vec![0]);
        assert!(db.job.is_none() && db.job_data.rows.is_empty());
    }

    #[test]
    fn changing_database_drops_rows_pending_reply_and_typed_password() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut db = DbBrowser {
            open: true, password: "sample".into(), jobs: dbquery::parse_tsv("Job\nDEMO-001"),
            pending: Some((Want::Jobs, rx)), ..Default::default()
        };
        db.reset_connection();
        assert!(db.open && db.password.is_empty() && db.jobs.rows.is_empty());
        assert!(tx.send(Ok(Table::default())).is_err());
    }
}
