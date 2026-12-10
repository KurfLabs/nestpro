//! Job Explorer right-click menus, laid out like the original's (JX1, JX2): on a folder "New ▸ Folder / Job, Expand, Collapse, Change
//! name, Delete"; on a job "Open, Add nesting, Copy, Change name, Delete,
//! Properties"; "New sheet…" adds a nesting as in the Nesting Explorer.
//! Folder names follow the original's new-folder and rename rules (JX4–JX6): a
//! name already used by a folder under the same parent — compared without
//! case — is refused with error 9.

use crate::App;
use eframe::egui;

/// Error the original returns for a folder name that is taken (JX4).
pub const FOLDER_NAME_TAKEN: i32 = 9;
/// Default name of a new folder (JX7).
pub const NEW_FOLDER_NAME: &str = "New folder";

/// Longest line the original reads back from the active-job record
/// (rule AJ2: 0x28 characters for the name and type).
pub const ACTIVE_JOB_LINE_MAX: usize = 40;

/// The library record named by the saved active job, if any (an empty or
/// unreadable record means no active job, as when ORDENACT.SYS is missing).
pub fn active_job_id(s: &str) -> Option<u64> {
    let t: String = s.trim().chars().take(ACTIVE_JOB_LINE_MAX).collect();
    t.parse::<u64>().ok()
}

/// A name being typed in the tree.
#[derive(Clone, Debug, PartialEq)]
pub enum TreeEdit {
    Folder { old: String, text: String },
    Job { index: usize, text: String },
}

/// Between the levels of an Open jobs folder's name (JX21): "Fulcrum › WO-7"
/// is folder WO-7 inside folder Fulcrum. Not "/", which work order and
/// customer names use.
pub const SUBFOLDER: &str = " › ";

/// The Open jobs folder `child` inside `parent` (JX21).
pub fn subfolder(parent: &str, child: &str) -> String {
    format!("{}{SUBFOLDER}{}", parent.trim(), child.trim())
}

/// The levels of an Open jobs folder's name, from the top (JX21): the
/// Library folders a job in it is filed in when first saved there.
pub fn folder_levels(week: &str) -> Vec<String> {
    week.split(SUBFOLDER.trim()).map(str::trim).filter(|n| !n.is_empty()).map(String::from).collect()
}

/// The folder a subfolder is in ("Fulcrum" for "Fulcrum › WO-7"), if any.
pub fn folder_parent(week: &str) -> Option<&str> {
    week.split_once(SUBFOLDER).map(|(p, _)| p)
}

/// A folder's own name, as the tree shows it ("WO-7" for "Fulcrum › WO-7").
pub fn folder_label(week: &str) -> &str {
    week.split_once(SUBFOLDER).map_or(week, |(_, c)| c)
}

/// Is `name` used by another folder (case-insensitive, JX6)?
pub fn folder_name_taken(folders: &[String], name: &str, except: Option<&str>) -> bool {
    let n = name.trim().to_lowercase();
    folders.iter().any(|f| Some(f.as_str()) != except && f.to_lowercase() == n)
}

/// Check a folder name: empty, or taken → the original's error 9.
pub fn check_folder_name(folders: &[String], name: &str, except: Option<&str>) -> Result<String, i32> {
    let n = name.trim();
    if n.is_empty() || folder_name_taken(folders, n, except) {
        return Err(FOLDER_NAME_TAKEN);
    }
    Ok(n.to_string())
}

/// "New folder", or "New folder (1)" … "(9)" when taken (the job-name rule,
/// MECHANICS.md #9, applied to folders).
pub fn new_folder_name(folders: &[String]) -> Option<String> {
    if !folder_name_taken(folders, NEW_FOLDER_NAME, None) {
        return Some(NEW_FOLDER_NAME.to_string());
    }
    (1..10).map(|k| format!("{NEW_FOLDER_NAME} ({k})")).find(|n| !folder_name_taken(folders, n, None))
}

impl App {
    /// The open job's nestings changed: a sheet nested, added or removed
    /// (rule ND1: the job's CAM last date is updated).
    pub fn mark_cam_changed(&mut self) {
        self.cam_changed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs());
    }

    /// The job list changed: a name being typed for a job, or a delete
    /// waiting for confirmation, would now point at another job — drop them.
    pub fn jobs_reindexed(&mut self) {
        if matches!(self.tree_edit, Some(TreeEdit::Job { .. })) {
            self.tree_edit = None;
        }
        self.confirm_delete_job = None;
    }

    /// Folders of the open jobs, in order: those holding jobs, then empty ones.
    pub fn job_folder_list(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for j in &self.jobs {
            if !out.contains(&j.week) {
                out.push(j.week.clone());
            }
        }
        for f in &self.job_folders {
            if !out.contains(f) {
                out.push(f.clone());
            }
        }
        // The folder a subfolder is in is a folder too (JX21), even holding
        // no job of its own: its name is taken.
        for k in 0..out.len() {
            if let Some(p) = folder_parent(&out[k]).map(String::from) {
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
        out
    }

    /// New ▸ Folder: an empty folder, its name ready to type.
    pub fn new_folder(&mut self) {
        let folders = self.job_folder_list();
        let Some(name) = new_folder_name(&folders) else {
            self.status = format!("Couldn't create the folder: '{NEW_FOLDER_NAME} (1)' to '(9)' are all taken.");
            return;
        };
        self.job_folders.push(name.clone());
        self.tree_edit = Some(TreeEdit::Folder { old: name.clone(), text: name });
        self.status = "New folder — type its name and press Enter.".into();
    }

    /// Change a folder's name. `new` is its own name: a subfolder stays in
    /// its folder, and the folders inside a folder go with it (JX21).
    pub fn rename_folder(&mut self, old: &str, new: &str) -> bool {
        let folders = self.job_folder_list();
        let full = match folder_parent(old) {
            Some(p) if !new.trim().is_empty() => subfolder(p, new),
            _ => new.trim().to_string(),
        };
        match check_folder_name(&folders, &full, Some(old)) {
            Ok(n) => {
                let inside = format!("{old}{SUBFOLDER}");
                let moved = |w: &str| if w == old { Some(n.clone()) } else { w.strip_prefix(&inside).map(|rest| subfolder(&n, rest)) };
                for j in self.jobs.iter_mut() {
                    if let Some(w) = moved(&j.week) {
                        j.week = w;
                    }
                }
                for f in self.job_folders.iter_mut() {
                    if let Some(w) = moved(f) {
                        *f = w;
                    }
                }
                self.status = format!("Folder renamed to {}.", folder_label(&n));
                true
            }
            Err(code) => {
                self.status = format!("A folder called '{}' already exists here (or the name is empty) — error {code}.", new.trim());
                false
            }
        }
    }

    /// Delete a folder: only when it holds no jobs (the jobs would be lost).
    pub fn delete_folder(&mut self, name: &str) {
        let inside = format!("{name}{SUBFOLDER}");
        let n = self.jobs.iter().filter(|j| j.week == name || j.week.starts_with(&inside)).count();
        if n > 0 {
            self.status = format!("'{name}' still holds {n} job(s) — move or delete them first.");
            return;
        }
        self.job_folders.retain(|f| f != name && !f.starts_with(&inside));
        self.status = format!("Folder {} deleted.", folder_label(name));
    }

    pub fn rename_job(&mut self, i: usize, new: &str) -> bool {
        let n = new.trim();
        let current = if i == self.cur_job { self.job_name.clone() } else { self.jobs.get(i).map(|j| j.name.clone()).unwrap_or_default() };
        if n == current {
            return true;
        }
        let taken = self.jobs.iter().enumerate().any(|(k, j)| k != i && (if k == self.cur_job { &self.job_name } else { &j.name }) == n);
        if n.is_empty() || taken || n.chars().count() > 250 {
            self.status = format!("Can't rename to '{n}': empty, too long or already a job.");
            return false;
        }
        // A Library job: no other job in the Library may hold the name
        // (JX16). Checked again under the write lock when it's saved.
        let lib_id = if i == self.cur_job { self.job_lib_id } else { self.jobs.get(i).and_then(|j| j.lib_id) };
        if let Some((id, Ok(lib))) = lib_id.map(|id| (id, self.library())) {
            // Not a job someone else has in use (CU11).
            if let Err(u) = crate::engine::inuse::may_change(&lib, id) {
                self.status = format!("Can't rename it: {} Try again when they've closed it.", u.said(&self.clock));
                return false;
            }
            if let Err(e) = lib.check_job_name(n, Some(id)) {
                self.status = format!("Can't rename to '{n}': {e}.");
                return false;
            }
        }
        if i == self.cur_job {
            self.job_name = n.to_string();
        }
        if let Some(j) = self.jobs.get_mut(i) {
            j.name = n.to_string();
        }
        self.status = format!("Job renamed to {n}.");
        true
    }

    /// Delete a job (at least one job stays open).
    pub fn delete_job(&mut self, i: usize) {
        if i >= self.jobs.len() {
            return;
        }
        if self.jobs.len() == 1 {
            self.status = "This is the only open job — create another one first.".into();
            return;
        }
        self.store_job();
        let name = self.jobs[i].name.clone();
        let folder = self.jobs[i].week.clone();
        self.jobs.remove(i);
        // Keep the (now maybe empty) folder in the tree.
        if !self.job_folders.contains(&folder) {
            self.job_folders.push(folder);
        }
        let next = if self.cur_job == i { i.min(self.jobs.len() - 1) } else if self.cur_job > i { self.cur_job - 1 } else { self.cur_job };
        // Load the job that is now current (open_job skips the current index).
        self.cur_job = usize::MAX;
        self.open_job_forced(next);
        self.status = format!("Job {name} deleted.");
    }

    pub(crate) fn open_job_forced(&mut self, i: usize) {
        let j = self.jobs[i].clone();
        // JS1: the Add sheets window belongs to the job it was opened for.
        self.sheet_list_ui.open = false;
        self.cur_job = i;
        self.job_name = j.name;
        self.parts = j.parts;
        self.spec = j.spec;
        self.result = j.result;
        self.stale = j.stale;
        self.job_lib_id = j.lib_id;
        self.lib_read = j.lib_read;
        self.cut_lines = j.cut_lines;
        self.manual_cuts = j.manual_cuts;
        self.cam_changed = j.cam_changed;
        self.held = j.held;
        // The job's own file and work order, not the closed or deleted job's,
        // or Save would write this job over that one's file.
        self.job_path = j.file.as_ref().map(|l| l.path.clone());
        self.job_link = j.file;
        self.erp_job = j.erp;
        self.review = j.review;
        self.job_material_names = j.material_names;
        self.ghost = None;
        self.sel_cut = None;
        self.jobs_reindexed();
        self.cur_sheet = 0;
        self.sel_placed = None;
        self.sel_part = if self.parts.is_empty() { None } else { Some(0) };
        self.undo.clear();
        self.redo.clear();
        // A question waiting about the closed or deleted job goes with it.
        self.drop_question();
        // A question about the closed or deleted job's library part goes
        // with it (LB9), as in open_job.
        if matches!(self.libui.question, Some(crate::libui::SaveQuestion::Part { .. })) {
            self.libui.question = None;
        }
        self.refresh();
        // A closed job lets go of its hold; the job now in front takes one (CU5).
        self.sync_holds();
    }

    /// Close a job: it leaves the open jobs; its saved copy stays in the library
    /// (the original's "Close the current job" deletes the active-job record,
    /// rule AJ3). A job never saved, or changed since it was saved, isn't
    /// closed silently — save it first, or delete it.
    pub fn close_job(&mut self, i: usize) {
        self.store_job();
        if i >= self.jobs.len() {
            return;
        }
        let unsaved = self.job_unsaved(i);
        let j = &self.jobs[i];
        if j.lib_id.is_none() {
            self.status = format!("{} isn't saved yet — Save to library first (or Delete it).", j.name);
            return;
        }
        if unsaved {
            self.status = format!("{} has changes that aren't saved — save it first (or Delete it to drop them).", j.name);
            return;
        }
        if self.jobs.len() == 1 {
            self.status = "This is the only open job — open or create another one first.".into();
            return;
        }
        let name = j.name.clone();
        self.jobs.remove(i);
        let next = if self.cur_job == i { i.min(self.jobs.len() - 1) } else if self.cur_job > i { self.cur_job - 1 } else { self.cur_job };
        self.cur_job = usize::MAX;
        self.open_job_forced(next);
        self.status = format!("Closed {name} — it stays in Saved jobs in the Library.");
    }

    /// Add nesting: the job opens in the Nesting module on a new, empty sheet
    /// (the original's "New sheet…" in the Nesting Explorer) — drag products
    /// onto it or nest automatically.
    pub fn add_nesting_to_job(&mut self, i: usize) {
        self.open_job(i);
        if i != self.cur_job {
            return;
        }
        self.checkpoint();
        // JS7: a sheet added by hand: it stays while empty, Nest all fills it first.
        self.result.push_sheet(crate::nest::SheetFormat { own: true, ..crate::nest::SheetFormat::rect(self.spec.w, self.spec.h) });
        self.mark_cam_changed();
        self.cur_sheet = self.result.sheets.len() - 1;
        self.empty_sheet_kept = Some(self.cur_sheet);
        self.screen = crate::Screen::Nesting;
        self.refresh();
        self.store_job();
        self.status = format!("Nesting {} added to {} — drag products from Parts View onto it, or Nest all.", self.cur_sheet + 1, self.job_name);
    }

    /// The job at `i` as it would be saved.
    fn job_file_at(&mut self, i: usize) -> crate::jobfile::JobFile {
        if i == self.cur_job {
            return self.current_jobfile();
        }
        let j = &self.jobs[i];
        crate::jobfile::JobFile {
            program_version: None,
            format: crate::jobfile::FORMAT.into(),
            version: crate::jobfile::VERSION,
            name: j.name.clone(),
            week: j.week.clone(),
            parts: j.parts.clone(),
            spec: j.spec.clone(),
            sheets: j.result.sheets.clone(),
            formats: j.result.formats.clone(),
            held: j.held.clone(),
            cut_lines: j.cut_lines.clone(),
            method: j.result.method.clone(),
            manual_cuts: j.manual_cuts.clone(),
            stale: j.stale,
            booked: true,
            erp: j.erp.clone(),
            review: j.review.clone(),
            saved: None,
            library: None,
            library_parts: Default::default(),
            material_name: crate::engine::material::read_name(j.spec.material, &j.material_names),
            tube_parts: j.tube_parts.clone(),
        }
    }

    /// Remember the job at `i` as it is now as saved (just saved or opened).
    pub fn mark_job_saved(&mut self, i: usize) {
        if i < self.jobs.len() {
            let sig = crate::engine::imports::job_sig(&self.job_file_at(i));
            self.jobs[i].saved = Some(sig);
        }
    }

    /// Does the job at `i` have changes that aren't saved? A job never saved
    /// counts when it has parts or nestings.
    pub fn job_unsaved(&mut self, i: usize) -> bool {
        if i >= self.jobs.len() {
            return false;
        }
        let sig = crate::engine::imports::job_sig(&self.job_file_at(i));
        let j = &self.jobs[i];
        match j.saved {
            Some(s) => s != sig,
            None => !j.parts.is_empty() || !j.tube_parts.is_empty() || j.result.sheets.iter().any(|s| !s.is_empty()),
        }
    }

    /// Closing the window: ask first when a job has unsaved changes. S2:
    /// while a backup or a restore of the Library runs, closing waits for it
    /// (the program closes when it's done), so its files are never left
    /// halfway.
    pub fn quit_guard(&mut self, ctx: &egui::Context) {
        if self.shot.is_some() && self.quit_wait.is_none() {
            return;
        }
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing && let Some(w) = self.handoff.working() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.quit_wait = Some(w);
        }
        if self.quit_wait.is_some() {
            match self.handoff.working() {
                Some(w) => {
                    self.quit_wait = Some(w);
                    self.closing_window(ctx, w);
                    ctx.request_repaint_after(std::time::Duration::from_millis(250));
                }
                None => {
                    // Done: the close goes on (asking about unsaved jobs, as
                    // any close does).
                    self.quit_wait = None;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            return;
        }
        if self.quit_confirmed {
            return;
        }
        if closing {
            let unsaved: Vec<usize> = (0..self.jobs.len()).filter(|&i| self.job_unsaved(i)).collect();
            let names: Vec<String> = unsaved.iter().map(|&i| self.jobs[i].name.clone()).collect();
            if !names.is_empty() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.quit_ask = Some(names);
            } else {
                // Quitting lets go of every hold (CU5).
                self.release_holds_on_quit();
            }
        }
        let Some(names) = self.quit_ask.clone() else { return };
        egui::Window::new("Unsaved changes").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(format!("{} job(s) have changes that aren't saved: {}. Closing now loses them.", names.len(), names.join(", ")));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let back = egui::Button::new(egui::RichText::new("Go back and save").color(egui::Color32::WHITE).strong()).fill(crate::theme::th().accent);
                if ui.add(back).clicked() {
                    self.quit_ask = None;
                }
                if ui.button("Close without saving").clicked() {
                    self.quit_ask = None;
                    self.quit_confirmed = true;
                    self.release_holds_on_quit();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
    }

    /// S2: "Restoring — the program closes when it's done", while closing
    /// waits for a backup or a restore.
    fn closing_window(&mut self, ctx: &egui::Context, w: crate::updates::Work) {
        egui::Window::new("Closing").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(egui::RichText::new(w.closing_text()).strong());
            });
            ui.label("Stopping it halfway would leave the Library's files half done.");
            ui.add_space(8.0);
            if ui.button("Keep the program open").clicked() {
                self.quit_wait = None;
                self.quit_confirmed = false;
            }
        });
    }

    /// Tooltip for a job row.
    pub fn job_tip(&self, i: usize) -> String {
        let Some(j) = self.jobs.get(i) else { return String::new() };
        let (name, parts, spec, sheets) = if i == self.cur_job { (&self.job_name, &self.parts, &self.spec, self.result.sheets.len()) } else { (&j.name, &j.parts, &j.spec, j.result.sheets.len()) };
        let qty: u32 = parts.iter().map(|p| p.qty).sum();
        let cam = if i == self.cur_job { self.cam_changed } else { j.cam_changed };
        format!(
            "{name}\nFolder: {}\n{} product(s), {qty} piece(s)\n{sheets} nesting(s) · {} · {} · {}\nLast nesting change: {}\nRight-click: open, add nesting, rename, delete",
            j.week,
            parts.len(),
            self.mat_thk(spec.material, spec.thickness),
            // GS16: the job's gas beside its material and thickness.
            crate::engine::job_gas(spec, &self.blm).shown(),
            self.unit().size(spec.w, spec.h, 0),
            cam_date_label(cam)
        )
    }
}

/// "today 14:05", "yesterday 09:30" or "2026-11-01" for a CAM-change time
/// (UTC; "—" when never changed in this app).
pub fn cam_date_label(t: Option<u64>) -> String {
    let Some(t) = t else { return "—".into() };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(t, |d| d.as_secs());
    let (day, today) = (t / 86400, now / 86400);
    let hm = format!("{:02}:{:02}", (t % 86400) / 3600, (t % 3600) / 60);
    if day == today {
        return format!("today {hm} UTC");
    }
    if day + 1 == today {
        return format!("yesterday {hm} UTC");
    }
    civil_date(t)
}

/// "2026-11-01" for a time in seconds since 1970 (UTC).
pub fn civil_date(t: u64) -> String {
    let day = t / 86400;
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let z = day as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y}-{m:02}-{d:02}")
}

#[cfg(test)]
mod jobtree_tests {
    use super::*;

    /// One frame of the close guard; `close`: the window's close button
    /// was pressed. Gives the commands it sent the window.
    fn close_frame(ctx: &egui::Context, a: &mut crate::App, close: bool) -> Vec<egui::ViewportCommand> {
        let mut raw = egui::RawInput::default();
        if close {
            raw.viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        }
        let mut out = ctx.run_ui(raw, |ui| a.quit_guard(ui.ctx()));
        out.textures_delta.clear();
        out.viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default()
    }

    /// S2: closing while a restore runs waits: the window stays, saying
    /// "Restoring — the program closes when it's done", and closes by
    /// itself once the restore has ended.
    #[test]
    fn closing_while_a_restore_runs_waits_until_it_is_done() {
        use crate::updates::{Handoff, Work};
        use egui::ViewportCommand::{CancelClose, Close};
        let mut a = crate::App::new(None);
        a.shot = None;
        a.handoff = Box::leak(Box::new(Handoff::new()));
        for j in 0..a.jobs.len() {
            a.mark_job_saved(j);
        }
        let ctx = egui::Context::default();
        let restore = a.handoff.begin(Work::Restore);
        let c = close_frame(&ctx, &mut a, true);
        assert!(c.contains(&CancelClose), "the window closed halfway through a restore: {c:?}");
        assert_eq!(a.quit_wait, Some(Work::Restore));
        assert_eq!(Work::Restore.closing_text(), "Restoring — the program closes when it's done.");
        let c = close_frame(&ctx, &mut a, false);
        assert!(!c.contains(&Close), "closed while the restore still runs");
        drop(restore);
        let c = close_frame(&ctx, &mut a, false);
        assert!(c.contains(&Close), "never closed once the restore ended: {c:?}");
        assert_eq!(a.quit_wait, None);
        let c = close_frame(&ctx, &mut a, true);
        assert!(!c.contains(&CancelClose), "the close after the restore was stopped: {c:?}");
        // A backup, a roll out and a roll back are waited for the same way.
        for (w, text) in [(Work::Backup, "Backing up the shop"), (Work::RollOut, "Rolling out"), (Work::RollBack, "Rolling back")] {
            let running = a.handoff.begin(w);
            let c = close_frame(&ctx, &mut a, true);
            assert!(c.contains(&CancelClose) && a.quit_wait == Some(w), "{w:?}: {c:?}");
            assert_eq!(w.closing_text(), format!("{text} — the program closes when it's done."));
            drop(running);
            let c = close_frame(&ctx, &mut a, false);
            assert!(c.contains(&Close) && a.quit_wait.is_none(), "{w:?}: {c:?}");
        }
    }

    #[test]
    fn a_folder_inside_a_folder_is_named_with_its_levels() {
        // JX21: a work order's folder inside the system's.
        let w = subfolder("Fulcrum", "DEMO-7/8 Acme, LLC");
        assert_eq!(w, "Fulcrum › DEMO-7/8 Acme, LLC");
        assert_eq!(folder_levels(&w), vec!["Fulcrum".to_string(), "DEMO-7/8 Acme, LLC".to_string()], "a / in a work order's name is no level");
        assert_eq!((folder_parent(&w), folder_label(&w)), (Some("Fulcrum"), "DEMO-7/8 Acme, LLC"));
        assert_eq!((folder_levels("W09_10"), folder_parent("W09_10"), folder_label("W09_10")), (vec!["W09_10".to_string()], None, "W09_10"));
        assert!(folder_levels("  ").is_empty());

        let mut a = crate::App::new(None);
        a.shot = None;
        a.store_job();
        let first = a.jobs[0].week.clone();
        a.jobs[0].week = w.clone();
        a.job_folders.push("Fulcrum".into());
        // Renaming the folder inside keeps it inside; the name typed is its own.
        assert!(a.rename_folder(&w, "WO-9"));
        assert_eq!(a.jobs[0].week, "Fulcrum › WO-9");
        // Renaming the outer folder takes the folders inside along.
        assert!(a.rename_folder("Fulcrum", "ERP"));
        assert_eq!((a.jobs[0].week.as_str(), a.job_folders.contains(&"ERP".to_string())), ("ERP › WO-9", true));
        // Holding no job of its own, the outer folder's name is still taken.
        a.job_folders.retain(|f| f != "ERP");
        let other = a.jobs.iter().map(|j| j.week.clone()).find(|w| !w.starts_with("ERP")).unwrap();
        assert!(!a.rename_folder(&other, "erp"), "merged into ERP");
        // A folder whose inner folder holds jobs isn't deleted.
        a.delete_folder("ERP");
        assert!(a.job_folder_list().contains(&"ERP".to_string()) && a.status.contains("still holds 1 job"), "{}", a.status);
        a.jobs[0].week = first;
        a.delete_folder("ERP");
        assert!(!a.job_folder_list().contains(&"ERP".to_string()), "{}", a.status);
    }

    #[test]
    fn folder_names_are_unique_without_case() {
        let f = vec!["W09_10".to_string(), "New folder".to_string()];
        assert!(folder_name_taken(&f, "w09_10", None));
        assert!(!folder_name_taken(&f, "W09_10", Some("W09_10")));
        assert_eq!(check_folder_name(&f, "NEW FOLDER", None), Err(FOLDER_NAME_TAKEN));
        assert_eq!(check_folder_name(&f, "  ", None), Err(9));
        assert_eq!(check_folder_name(&f, " W13 ", None), Ok("W13".to_string()));
        assert_eq!(new_folder_name(&f).as_deref(), Some("New folder (1)"));
        assert_eq!(new_folder_name(&f[..1]).as_deref(), Some("New folder"));
    }

    #[test]
    fn open_jobs_remember_their_saved_copy() {
        let dir = crate::testdir::TestDir::new("lib_link");
        crate::library::create(&dir).unwrap();
        let mut a = App::new(None);
        a.cfg.library_dir = dir.display().to_string();
        a.open_job(0);
        a.save_job_to_library();
        let id = a.job_lib_id.expect("saved");
        // Switch away and back: the link stays with the job.
        a.open_job(1);
        assert_eq!(a.job_lib_id, None);
        a.open_job(0);
        assert_eq!(a.job_lib_id, Some(id));
        // Opening the saved job again switches to the open one instead of adding a copy.
        a.open_job(1);
        let n = a.jobs.len();
        a.open_library_job(id);
        assert_eq!((a.jobs.len(), a.cur_job, a.job_lib_id), (n, 0, Some(id)));
        // Close: it leaves the open jobs but stays in the library; a job never
        // saved isn't closed.
        let n = a.jobs.len();
        a.close_job(1);
        assert_eq!(a.jobs.len(), n, "unsaved job stays open");
        a.close_job(0);
        assert_eq!(a.jobs.len(), n - 1);
        assert!(a.jobs.iter().all(|j| j.lib_id != Some(id)));
        a.open_library_job(id);
        assert_eq!(a.job_lib_id, Some(id));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_never_lands_on_another_jobs_file_or_drops_unsaved_edits() {
        let dir = crate::testdir::TestDir::made("job_files");
        let mut a = App::new(None);
        crate::library::create(&dir.join("lib")).unwrap();
        a.cfg.library_dir = dir.join("lib").display().to_string();
        // The examples are nothing to lose.
        assert!((0..a.jobs.len()).all(|i| !a.job_unsaved(i)));
        let (fa, fb) = (dir.join("a.snjob"), dir.join("b.snjob"));
        a.open_job(0);
        a.save_job_to(&fa);
        a.open_job(1);
        a.save_job_to(&fb);
        // Deleting the open job: the job that takes its place keeps its own file.
        a.open_job(0);
        a.delete_job(0);
        assert_eq!(a.job_path.as_deref(), Some(fb.as_path()));
        // A copy has no file (and isn't saved), so saving it never replaces the original.
        a.copy_job();
        assert!(a.job_path.is_none() && a.job_link.is_none());
        assert!(a.job_unsaved(a.cur_job));
        // A library job changed after saving isn't closed (its changes would go).
        a.open_job(0);
        a.save_job_to_library();
        a.parts[0].qty += 3;
        a.open_job(1);
        assert!(a.job_unsaved(0));
        let n = a.jobs.len();
        a.close_job(0);
        assert_eq!(a.jobs.len(), n, "{}", a.status);
        // Saved again, it closes.
        a.open_job(0);
        a.save_job_to_library();
        a.open_job(1);
        a.close_job(0);
        assert_eq!(a.jobs.len(), n - 1, "{}", a.status);
        // Another library folder: record numbers from the old one aren't reused.
        a.save_job_to_library();
        a.library_folder_changed();
        assert!(a.job_lib_id.is_none() && a.jobs.iter().all(|j| j.lib_id.is_none()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn switching_jobs_keeps_each_jobs_cut_lines_and_copies_are_new_records() {
        let mut a = App::new(None);
        a.open_job(0);
        a.cut_lines = vec![vec![crate::cutoff::CutLine { pts: vec![[500.0, 0.0], [500.0, 1000.0]], kind: crate::cutoff::CutKind::Remnant }]];
        a.open_job(1);
        assert!(a.cut_lines.iter().all(|s| s.is_empty()), "job 1 doesn't show job 0's remnant line");
        a.open_job(0);
        assert_eq!(a.cut_lines.first().map_or(0, |s| s.len()), 1, "job 0 gets its line back");
        // A copy is not linked to the original's library record.
        a.job_lib_id = Some(42);
        // ... nor the original's stock: it takes its own sheets when saved.
        a.held.insert("S-1".into(), 1);
        a.result.formats[0].made = vec!["R-1".into()];
        a.copy_job();
        assert_eq!(a.job_lib_id, None);
        assert_eq!(a.jobs[0].lib_id, Some(42));
        assert!(a.held.is_empty() && a.result.formats.iter().all(|f| f.made.is_empty()));
        assert_eq!(a.jobs[0].held.get("S-1"), Some(&1));
        // Typing a job name, then the job list changes: the edit is dropped.
        a.tree_edit = Some(TreeEdit::Job { index: 2, text: "x".into() });
        a.confirm_delete_job = Some(2);
        a.delete_job(0);
        assert_eq!((a.tree_edit.clone(), a.confirm_delete_job), (None, None));
    }

    #[test]
    fn an_emptied_sheet_takes_its_cut_lines_with_it() {
        let mut a = App::new(None);
        let p = a.result.sheets[0][0];
        a.result.sheets = vec![vec![p], vec![], vec![p]];
        let line = |x: f64| vec![crate::cutoff::CutLine { pts: vec![[x, 0.0], [x, 1000.0]], kind: crate::cutoff::CutKind::Remnant }];
        a.cut_lines = vec![line(100.0), line(200.0), line(300.0)];
        a.cur_sheet = 0;
        a.refresh();
        assert_eq!(a.result.sheets.len(), 2);
        assert_eq!(a.cut_lines.len(), 2);
        assert_eq!(a.cut_lines[1][0].pts[0][0], 300.0, "sheet 3's line stays with sheet 3 (now 2)");
        // Removing a nesting updates the job's last nesting change (ND1).
        assert!(a.cam_changed.is_some());
        a.cam_changed = None;
        a.add_nesting_to_job(a.cur_job);
        assert!(a.cam_changed.is_some(), "adding a nesting does too");
    }

    #[test]
    fn undoing_a_sheet_renest_brings_back_its_layout_and_cut_lines() {
        // RN1, RN5
        let mut a = App::new(None);
        a.cur_sheet = 0;
        let before = a.result.sheets[0].clone();
        let line = vec![crate::cutoff::CutLine { pts: vec![[1990.0, 0.0], [1990.0, 1000.0]], kind: crate::cutoff::CutKind::Free }];
        a.cut_lines = vec![line.clone()];
        let others: Vec<_> = a.result.sheets[1..].to_vec();
        a.renest_sheet();
        assert!(a.status.contains("nested again"), "{}", a.status);
        assert!(!a.cut_lines.first().is_some_and(|l| l.contains(&line[0])), "the sheet's cut lines go");
        assert_eq!(a.result.sheets[1..].to_vec(), others, "other sheets untouched");
        a.undo();
        assert_eq!(a.result.sheets[0], before);
        assert_eq!(a.cut_lines[0], line, "undo brings the cut lines back too");
        // A cut line drawn by hand is its own undo step.
        a.cut_lines.clear();
        assert!(a.add_cut_line(crate::cutoff::CutLine { pts: vec![[1995.0, 0.0], [1995.0, 1000.0]], kind: crate::cutoff::CutKind::Free }));
        a.undo();
        assert!(a.cut_lines.iter().all(|l| l.is_empty()));
        assert_eq!(a.result.sheets[0], before, "only the line was undone");
    }

    #[test]
    fn manual_cut_picks_are_undo_steps_of_their_own() {
        // RN5: a line, then a pick; undo takes back only the pick, and a new
        // pick after an undo ends redo.
        let mut a = App::new(None);
        a.cur_sheet = 0;
        let line = crate::cutoff::CutLine { pts: vec![[1995.0, 0.0], [1995.0, 1000.0]], kind: crate::cutoff::CutKind::Free };
        a.cut_lines.clear();
        assert!(a.add_cut_line(line.clone()));
        let c = a.result.sheets[0][0];
        a.manual_pick([c.x, c.y + c.h / 2.0], 3.0);
        assert_eq!(a.manual_cuts.first().map_or(0, |m| m.len()), 1, "{}", a.status);
        a.undo();
        assert!(a.manual_cuts.first().is_none_or(|m| m.is_empty()), "the pick is undone");
        assert_eq!(a.cut_lines[0], vec![line.clone()], "the line drawn before it stays");
        assert!(!a.redo.is_empty());
        a.manual_pick([c.x, c.y + c.h / 2.0], 3.0);
        assert!(a.redo.is_empty(), "a new pick ends redo");
        a.manual_undo();
        a.undo();
        assert_eq!(a.manual_cuts[0].len(), 1, "removing the last pick is undone too");
    }

    #[test]
    fn nesting_change_dates_read_plainly() {
        assert_eq!(cam_date_label(None), "—");
        // 2026-11-01 08:00 UTC = 1793520000 s.
        assert_eq!(cam_date_label(Some(1_793_520_000)), "2026-11-01");
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        assert!(cam_date_label(Some(now)).starts_with("today "));
        assert!(cam_date_label(Some(now - 86400)).starts_with("yesterday "));
    }

    #[test]
    fn the_active_job_record_names_a_library_job() {
        // AJ2: no record (or an unreadable one) = no active job.
        assert_eq!(active_job_id("12"), Some(12));
        assert_eq!(active_job_id(" 7 "), Some(7));
        assert_eq!(active_job_id(""), None);
        assert_eq!(active_job_id("abc"), None);
        // Lines are read up to 40 characters.
        assert_eq!(active_job_id(&"1".repeat(ACTIVE_JOB_LINE_MAX + 5)), None);
    }

    #[test]
    fn the_tree_menus_create_rename_and_delete() {
        let mut a = App::new(None);
        let n0 = a.jobs.len();
        a.new_folder();
        assert!(a.job_folder_list().contains(&"New folder".to_string()));
        assert!(a.rename_folder("New folder", "Customer A"));
        let first = a.jobs[0].week.clone();
        assert!(!a.rename_folder("Customer A", &first.to_lowercase()), "taken without case");
        a.new_job_in_week("Customer A".into());
        assert_eq!(a.jobs.len(), n0 + 1);
        let i = a.cur_job;
        assert_eq!(a.jobs[i].week, "Customer A");
        a.delete_folder("Customer A");
        assert!(a.job_folder_list().contains(&"Customer A".to_string()), "a folder with jobs stays");
        assert!(a.rename_job(i, "Order 42"));
        assert_eq!(a.job_name, "Order 42");
        let before = a.result.sheets.len();
        a.add_nesting_to_job(i);
        assert_eq!(a.result.sheets.len(), before + 1);
        assert_eq!(a.cur_sheet, before);
        a.delete_job(i);
        assert_eq!(a.jobs.len(), n0);
        a.delete_folder("Customer A");
        assert!(!a.job_folder_list().contains(&"Customer A".to_string()));
    }
}
