//! RP3–RP5. Browse by drawing or check the current order against a saved setup.
use crate::{
    App, design,
    engine::{
        contours,
        repeats::{self, Key, Process, Row, State},
    },
    nest::Part,
    theme::th,
};
use egui::{RichText, Stroke, Ui, Vec2};
use std::collections::BTreeMap;

#[cfg(test)]
pub const CONTROL_KEYS: &[&str] =
    &["repeatui.rs/Quantity", "repeatui.rs/Compare setup", "repeatui.rs/Favorite on this PC", "ui_parts.rs/Review count"];

#[derive(Default)]
pub struct Browser {
    pub open: bool,
    review: bool,
    rows: Vec<Row>,
    query: String,
    previous: Option<Vec<repeats::Previous>>,
    frequent: bool,
    recent: bool,
    picks: BTreeMap<Key, u32>,
    selected: Option<Key>,
    index: usize,
    history: bool,
    favorites: bool,
    compatible: bool,
    exceptions: bool,
    notice: String,
    folder: std::path::PathBuf,
    job: usize,
    seen: Vec<Part>,
    process: Option<Process>,
}

enum Action {
    Reload,
    Add,
    Publish,
    Local,
    Transfer(Key),
}

impl App {
    /// A changed hole in a demo plate, only in the screenshot sandbox.
    pub fn repeat_demo(&mut self) {
        let Some(p) = self.parts.iter_mut().find(|p| p.name == "Square hole") else { return };
        let mut g = crate::engine::grain::drawn(p);
        for pt in &mut g.holes[0] {
            pt[0] += 25.0;
        }
        g.contours = g.contour_list();
        g.apply_states();
        p.shape = crate::nest::Shape::Custom;
        p.custom = Some(std::sync::Arc::new(g));
        self.sel_part = self.parts.iter().position(|p| p.name == "Square hole");
    }

    pub fn open_repeat_library(&mut self, review: bool) {
        let mut b = std::mem::take(&mut self.libui.browser);
        b.open = true;
        b.review = review;
        b.folder = self.library_dir();
        b.job = self.cur_job;
        b.index = self.sel_part.unwrap_or(0).min(self.parts.len().saturating_sub(1));
        if review && let Some(i) = self.parts.iter().position(|p| self.lib_read.repeats.get(&p.name).is_some_and(|l| l.review)) {
            b.index = i;
        }
        b.previous = None;
        b.recent = false;
        b.frequent = false;
        b.query.clear();
        b.selected = None;
        b.picks.clear();
        b.notice.clear();
        b.rows = self.library().and_then(|lib| repeats::catalogue(&lib)).unwrap_or_else(|e| {
            b.notice = e;
            vec![]
        });
        self.libui.browser = b;
    }

    /// Compare cheap handles each frame. Only hash changed parts, and never
    /// write to the share in the middle of a drag.
    // ui-check files-repeat part_library_review_and_pick
    fn track_setups(&mut self, ctx: &egui::Context) {
        if self.lib_read.repeats.is_empty() || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let machine = self.cfg.machine();
        let process = Process::new(&self.spec, &machine);
        let b = &self.libui.browser;
        let mut changes = vec![];
        for (i, p) in self.parts.iter().enumerate() {
            let Some(link) = self.lib_read.repeats.get(&p.name) else { continue };
            if b.process.as_ref() == Some(&process)
                && b.seen.get(i).is_some_and(|q| {
                    p.name == q.name
                        && p.tech == q.tech
                        && p.texts == q.texts
                        && p.w == q.w
                        && p.h == q.h
                        && p.shape == q.shape
                        && p.custom.as_ref().map(std::sync::Arc::as_ptr) == q.custom.as_ref().map(std::sync::Arc::as_ptr)
                })
            {
                continue;
            }
            changes.push((i, link.changed(p, &process)));
        }
        if changes.is_empty() {
            return;
        }
        self.libui.browser.seen = self.parts.clone();
        self.libui.browser.process = Some(process.clone());
        let may_write = self.review.is_none() && self.read_only().is_none();
        for (i, changed) in changes {
            let p = &self.parts[i];
            let link = &self.lib_read.repeats[&p.name];
            if !changed {
                continue;
            }
            if link.draft && link.process == process && may_write {
                let result = self
                    .library()
                    .and_then(|lib| repeats::save(&lib, &mut self.lib_read.repeats, p, &self.spec, &machine, &self.job_name, false));
                if let Err(e) = result {
                    self.status = format!("{} · Draft not saved · {e}", p.name);
                    let link = self.lib_read.repeats.get_mut(&p.name).unwrap();
                    link.status = self.status.clone();
                    link.draft = false;
                } else {
                    self.libui.loaded = false;
                }
            } else {
                let link = self.lib_read.repeats.get_mut(&p.name).unwrap();
                link.review |= link.process != process;
                link.status = if link.process != process { "Process changed" } else { "Programming changed" }.into();
                self.status = format!("{} · {}. Review in Part Library or keep on this job.", p.name, link.status);
            }
        }
    }

    // ui-check files-repeat part_library_review_and_pick
    pub fn repeat_tick(&mut self, ctx: &egui::Context) {
        self.track_setups(ctx);
        if !self.libui.browser.open {
            return;
        }
        if self.libui.browser.folder != self.library_dir() || self.libui.browser.job != self.cur_job {
            self.libui.browser = Default::default();
            return;
        }
        let mut b = std::mem::take(&mut self.libui.browser);
        let mut open = !design::escape(ctx, "part_library");
        let mut action = None;
        let process = Process::new(&self.spec, &self.cfg.machine());
        design::window(ctx, "part_library", "Part Library", [1060.0, 645.0], [570.0, 350.0]).open(&mut open).show(ctx, |ui| {
            design::window_body(ui);
            ui.horizontal_wrapped(|ui| {
                let browse = ui.selectable_value(&mut b.review, false, "Find parts").clicked();
                let review = ui.selectable_value(&mut b.review, true, "This job").clicked();
                if browse || review {
                    b.query.clear();
                    b.selected = None;
                    b.notice.clear();
                }
                ui.separator();
                ui.label(design::heading(ui, &self.job_name, 14.0));
                ui.label(design::secondary(process.label()));
                if ui.button("Refresh").clicked() {
                    action = Some(Action::Reload);
                }
            });
            ui.separator();
            if !b.notice.is_empty() {
                ui.label(RichText::new(&b.notice).color(th().warn_fg));
            }
            if b.review { b.check(ui, self, &process, &mut action) } else { b.browse(ui, self, &process, &mut action) }
        });
        b.open = open;
        if let Some(a) = action {
            let result = b.act(self, a, &process);
            match result {
                Ok(msg) => {
                    self.status = msg.clone();
                    b.notice = msg;
                    if b.open {
                        b.rows = self.library().and_then(|lib| repeats::catalogue(&lib)).unwrap_or_else(|e| {
                            b.notice = e;
                            vec![]
                        });
                    }
                }
                Err(e) => b.notice = e,
            }
        }
        self.libui.browser = b;
    }
}

impl Browser {
    fn act(&mut self, app: &mut App, action: Action, process: &Process) -> Result<String, String> {
        if matches!(action, Action::Reload) {
            return Ok("Library refreshed.".into());
        }
        if let Some(e) = app.read_only() {
            return Err(e);
        }
        let i = self.index;
        match action {
            Action::Add => {
                let lib = app.library()?;
                let rows = repeats::catalogue(&lib)?;
                for (key, _) in self.picks.iter().filter(|(_, n)| **n > 0) {
                    let old = self.rows.iter().find(|r| r.key() == *key).ok_or("Refresh the list.")?;
                    if !rows.iter().any(|r| r.record == old.record) {
                        return Err("A selected setup changed. Refresh and check the selection.".into());
                    }
                }
                let mut parts = app.parts.clone();
                let mut links = app.lib_read.repeats.clone();
                let n = repeats::pick(&rows, &self.picks, process, &mut parts, &mut links)?;
                app.checkpoint();
                app.parts = parts;
                app.lib_read.repeats = links;
                app.color_seq += n;
                app.follow_product(app.parts.len().checked_sub(1));
                app.stale = true;
                app.refresh();
                self.picks.clear();
                self.open = false;
                Ok(format!("Added {n} part types from the Library."))
            }
            Action::Publish => {
                let p = app.parts.get(i).ok_or("Choose a part first.")?;
                if app.review.is_some() {
                    return Err("Mark the job reviewed before publishing a setup.".into());
                }
                if app.parts.iter().filter(|q| q.name == p.name).count() != 1 {
                    return Err("Give duplicate parts distinct references first.".into());
                }
                let lib = app.library()?;
                if !app.lib_read.repeats.contains_key(&p.name)
                    && let Some(row)=self.rows.iter().find(|r|r.setup.part.name==p.name && self.selected.is_none_or(|k|k==r.key())) {
                    repeats::adopt(&mut app.lib_read.repeats,row,p,process,&app.job_name)?;
                }
                let (_, v) = repeats::save(&lib, &mut app.lib_read.repeats, p, &app.spec, &app.cfg.machine(), &app.job_name, true)?;
                self.selected = None;
                app.libui.loaded = false;
                Ok(format!("{} · Setup {v} ready for repeat orders. Earlier jobs keep their own setup.", p.name))
            }
            Action::Local => {
                let p = app.parts.get(i).ok_or("Choose a part first.")?;
                app.lib_read.repeats.get_mut(&p.name).ok_or("No setup to review.")?.keep();
                Ok(format!("{} · Changes kept on this job.", p.name))
            }
            Action::Transfer(key) => {
                let row = self.rows.iter().find(|r| r.key() == key).ok_or("Choose a setup first.")?;
                app.checkpoint();
                repeats::apply(row, &mut app.parts[i], process, &mut app.lib_read.repeats)?;
                app.stale = true;
                app.refresh();
                Ok("Check the transferred settings on the new drawing before publishing.".into())
            }
            Action::Reload => unreachable!(),
        }
    }

    // ui-check files-repeat part_library_review_and_pick
    fn browse(&mut self, ui: &mut Ui, app: &mut App, process: &Process, action: &mut Option<Action>) {
        ui.horizontal_wrapped(|ui| {
            design::search(ui, &mut self.query, "Part, revision, job, customer or machine", 300.0);
            ui.checkbox(&mut self.compatible, "Matching setup");
            ui.checkbox(&mut self.favorites, "Favorites");
            ui.checkbox(&mut self.history, "Include history");
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("Recent jobs").clicked() {
                match app.library().and_then(|lib| repeats::previous(&lib, &self.rows)) {
                    Ok(jobs) => {
                        self.previous = Some(jobs);
                        self.recent = true;
                        self.frequent = false;
                    }
                    Err(e) => self.notice = e,
                }
            }
            if let Some(jobs) = &self.previous {
                ui.checkbox(&mut self.frequent, "Frequently used");
                if ui.button("All parts").clicked() {
                    self.previous = None;
                    self.recent = false;
                    self.frequent = false;
                } else if jobs.is_empty() {
                    ui.label("No saved jobs with reusable setups yet.");
                }
            }
        });
        let mut uses = BTreeMap::<Key, (usize, u64)>::new();
        if let Some(jobs) = &self.previous {
            for job in jobs {
                for (key, _) in &job.parts {
                    let entry = uses.entry(*key).or_insert((0, job.saved));
                    entry.0 += 1;
                }
            }
            if self.recent && !jobs.is_empty() {
                let search = self.query.to_lowercase();
                egui::ScrollArea::vertical().id_salt("prior_jobs").max_height(86.0).show(ui, |ui| {
                    for job in jobs.iter().filter(|j| j.name.to_lowercase().contains(&search)) {
                        ui.horizontal(|ui| {
                            if ui.button("Repeat quantities").clicked() {
                                self.picks = job.parts.iter().copied().collect();
                                self.query.clear();
                                self.favorites = false;
                                self.compatible = false;
                                self.history = true;
                                self.notice = format!(
                                    "{} · Review the selected quantities. {} parts without a matching published setup left out.",
                                    job.name, job.omitted
                                );
                            }
                            ui.label(format!("{} · {} part types · {}", job.name, job.parts.len(), app.clock.shown(job.saved)));
                        });
                    }
                });
            }
        }
        let favorite = &mut app.cfg.favorite_parts;
        let mut found = self
            .rows
            .iter()
            .filter(|r| {
                (self.history || r.latest)
                    && (!self.compatible || &r.setup.process == process)
                    && (!self.favorites || favorite.contains(&r.setup.part.name))
                    && (r.setup.matches(&self.query)
                        || self.previous.as_ref().is_some_and(|jobs| {
                            jobs.iter().any(|j| {
                                j.name.to_lowercase().contains(&self.query.to_lowercase()) && j.parts.iter().any(|(k, _)| *k == r.key())
                            })
                        }))
            })
            .collect::<Vec<_>>();
        if self.previous.is_some() {
            found.sort_by_key(|r| {
                let (count, last) = uses.get(&r.key()).copied().unwrap_or_default();
                std::cmp::Reverse((if self.frequent { count } else { 0 }, last))
            });
        }
        let n = self.picks.values().filter(|v| **v > 0).count();
        let pieces = self.picks.values().map(|q| *q as u64).sum::<u64>();
        design::strip(ui, "", |ui| {
            ui.label(format!("{} results   ·   {n} selected   ·   {pieces} pieces", found.len()));
            if ui.button("Clear quantities").clicked() {
                self.picks.clear();
            }
            if design::primary(ui, "Add to job", n > 0).clicked() {
                *action = Some(Action::Add)
            }
        });
        if found.is_empty() {
            ui.label(if self.rows.is_empty() {
                "Import a drawing to start a draft, then review it under This job."
            } else {
                "No matching parts. Try clearing the search or including history."
            });
            return;
        }
        egui::ScrollArea::vertical().id_salt("repeat_results").auto_shrink([false, false]).show_rows(ui, 68.0, found.len(), |ui, range| {
            for r in &found[range] {
                let s = &r.setup;
                let p = &s.part;
                // show_rows skips one widget ID per offscreen row. Keep the
                // separator inside that row so scrolling preserves focus.
                ui.push_id(r.key(), |ui| {
                    ui.horizontal(|ui| {
                        ui.set_min_height(58.0);
                        let saved = favorite.contains(&p.name);
                        if ui.selectable_label(saved, if saved { "★" } else { "☆" }).on_hover_text("Favorite on this PC").clicked() {
                            if saved { favorite.retain(|x| x != &p.name) } else { favorite.push(p.name.clone()) }
                        }
                        thumb(ui, p);
                        let w = (ui.available_width() - if self.previous.is_some() { 315.0 } else { 245.0 }).max(110.0);
                        ui.allocate_ui_with_layout(Vec2::new(w, 52.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(w);
                            let title = format!("{}   ·   Setup {}   {}", p.name, s.number, s.source.description);
                            ui.add(egui::Label::new(design::heading(ui, title, 14.0)).truncate()).on_hover_text(&s.source.reference);
                            let label = format!("{}   ·   {}  {}", s.process.label(), s.source.job, s.source.customer);
                            ui.add(egui::Label::new(design::secondary(&label)).truncate()).on_hover_text(label);
                        });
                        ui.vertical(|ui| {
                            ui.set_width(133.0);
                            let label = if !r.latest {
                                "Previous"
                            } else {
                                match s.state {
                                    State::Ready => "Ready",
                                    State::Draft => "Draft",
                                    State::Legacy => "Check machine",
                                }
                            };
                            ui.label(RichText::new(label).color(if s.state == State::Ready { th().ok_fg } else { th().warn_fg }));
                            if let Some(save) = &s.saved {
                                ui.label(design::secondary(app.clock.shown(save.at))).on_hover_text(save.by.label());
                            }
                        });
                        if let Some((count, last)) = uses.get(&r.key()) {
                            ui.label(format!("{count} jobs")).on_hover_text(app.clock.shown(*last));
                        }
                        ui.label("Qty");
                        ui.add(egui::DragValue::new(self.picks.entry(r.key()).or_default()).range(0..=99999))
                            .accessible_name(format!("Quantity of {} setup {}", p.name, s.number));
                    });
                    ui.separator();
                });
            }
        });
    }

    // ui-check files-repeat part_library_review_and_pick
    fn check(&mut self, ui: &mut Ui, app: &App, process: &Process, action: &mut Option<Action>) {
        if app.parts.is_empty() {
            ui.label("Add a part to this job first.");
            return;
        }
        self.index = self.index.min(app.parts.len() - 1);
        ui.horizontal_wrapped(|ui| {
            design::search(ui, &mut self.query, "Find a job part", 220.0);
            ui.checkbox(&mut self.exceptions, "Needs review");
            ui.label(design::secondary("Select a part to compare its drawing and setup."));
        });
        let h = ui.available_height().max(180.0);
        let left = (ui.available_width() * 0.31).clamp(152.0, 325.0);
        ui.horizontal_top(|ui|{
            ui.allocate_ui_with_layout(Vec2::new(left+14.0,h),egui::Layout::top_down(egui::Align::Min),|ui| {
            egui::ScrollArea::vertical().id_salt("job_drawings").max_width(left+14.0).max_height(h).auto_shrink([true,false]).show(ui,|ui|{
                ui.set_width(left);
                for (i,p) in app.parts.iter().enumerate(){
                    let link=app.lib_read.repeats.get(&p.name);
                    if self.exceptions && !link.is_some_and(|l|l.review || l.status.contains("changed")) {continue}
                    if !p.name.to_lowercase().contains(&self.query.to_lowercase()){continue}
                    let label=link.map_or("Job part",|l|&l.status);
                    if ui.add_sized([left,48.0],egui::Button::selectable(i==self.index,format!("{}  × {}\n{label}",p.name,p.qty))).clicked(){
                        self.index=i; self.selected=None; self.notice.clear();
                    }
                }
            });
            });
            ui.separator();
            ui.vertical(|ui|{
                let p=&app.parts[self.index];
                let link=app.lib_read.repeats.get(&p.name);
                let key=self.selected.or_else(||link.and_then(|l|l.compare.or(l.base))).or_else(||self.rows.iter().find(|r|r.setup.part.name==p.name).map(Row::key));
                let row=key.and_then(|key|self.rows.iter().find(|r|r.key()==key));
                ui.horizontal_wrapped(|ui|{
                    ui.label(design::heading(ui,&p.name,16.0));
                    if design::primary(ui, "Use for repeats",app.review.is_none()).on_hover_text("Publish the current job setup. Other jobs keep their versions.").clicked(){*action=Some(Action::Publish)}
                    if link.is_some() && ui.button("This job only").clicked(){*action=Some(Action::Local)}
                });
                egui::ScrollArea::vertical().id_salt("setup_review").max_height((h-44.0).max(110.0)).auto_shrink([false,false]).show(ui,|ui|{
                    if let Some(l)=link {ui.label(RichText::new(&l.status).color(if l.review{th().warn_fg}else{th().accent_fg}));}
                    if let Some(r)=row {
                        let s=&r.setup;
                        ui.label(format!("Compared with {} · Setup {} · {:?}",s.part.name,s.number,s.state));
                        ui.label(design::secondary(s.process.label()));
                        paint_diff(ui,&s.part,p,(h*0.40).clamp(140.0,285.0));
                        if &s.process==process && link.is_some() && ui.button("Transfer matching technology").on_hover_text("Replace picked leads, joints and qualities with those on identical contours. On an identical drawing, use the whole setup.").clicked(){*action=Some(Action::Transfer(r.key()))}
                    } else {ui.label("No earlier setup selected. Publish this part when programming is complete.");}
                    ui.separator();
                    ui.label(design::heading(ui,"Drawing and setup history",14.0));
                    for r in self.rows.iter().filter(|r|r.setup.part.name==p.name || link.is_some_and(|l| l.compare.is_some_and(|k|k.0==r.record.id) || (!l.source.item.is_empty() && l.source.item==r.setup.source.item)) || r.setup.part.name.split(" rev ").next()==p.name.split(" rev ").next()) {
                        let s=&r.setup;
                        let by=s.saved.as_ref().map(|v|format!("{} · {}",v.by.label(),app.clock.shown(v.at))).unwrap_or_default();
                        if ui.selectable_label(key==Some(r.key()),format!("{} · Setup {} · {:?} · {} · {by}",s.part.name,s.number,s.state,s.process.machine)).clicked(){self.selected=Some(r.key());}
                    }
                });
            });
        });
    }
}

fn thumb(ui: &mut Ui, p: &Part) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(65.0, 48.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 4.0, th().card);
    crate::ui_parts::part_thumb(ui.painter(), p, r.shrink(5.0), 0.5, th().card);
}

fn paint_diff(ui: &mut Ui, old: &Part, new: &Part, h: f32) {
    let d = repeats::compare(old, new);
    let a = contours::list(old);
    let b = contours::list(new);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), egui::Sense::hover());
    let painter = ui.painter_at(r);
    painter.rect_filled(r, 5.0, th().card);
    let size = Vec2::new(old.w.max(new.w) as f32, old.h.max(new.h) as f32).max(Vec2::splat(1.0));
    let scale = (r.shrink(16.0).width() / size.x).min((h - 32.0) / size.y);
    let at = r.center() + Vec2::new(-size.x, size.y) * scale * 0.5;
    let line = |c: &crate::dxf::Contour, color, width| {
        let pts = c.path().iter().map(|p| at + Vec2::new(p[0] as f32, -p[1] as f32) * scale).collect();
        painter.add(egui::Shape::line(pts, Stroke::new(width, color)));
    };
    for &(i, j) in &d.unchanged {
        line(&a[i], if a[i].quality != b[j].quality { th().warn_fg } else { th().text_dim }, 1.5);
    }
    for &i in &d.removed {
        line(&a[i], th().danger_fg, 3.5)
    }
    for &i in &d.added {
        line(&b[i], th().ok_fg, 2.0)
    }
    ui.horizontal_wrapped(|ui| {
        for (n, label, color) in [
            (d.added.len(), "added", th().ok_fg),
            (d.removed.len(), "removed", th().danger_fg),
            (d.unchanged.len(), "unchanged paths", th().text_dim),
        ] {
            ui.label(RichText::new(format!("{n} {label}")).color(color));
        }
        if d.text_changed {
            ui.label(RichText::new("Marking text changed").color(th().warn_fg));
        }
        if d.technology_changed {
            ui.label(RichText::new("Technology changed").color(th().warn_fg));
        }
    });
    if old.tech != new.tech {
        let detail = |p: &Part| {
            p.tech.map_or_else(
                || "Automatic".to_string(),
                |t| {
                    format!(
                        "Lead in {} mm · out {} mm · {} joints · {} picked",
                        t.lead_in,
                        t.lead_out,
                        t.micro_joints,
                        t.joint_picks.iter().flatten().count()
                    )
                },
            )
        };
        ui.label(format!("Saved   {}\nJob        {}", detail(old), detail(new)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn part_library_review_and_pick() {
        use crate::libui::libui_tests::{new_library, window};
        let dir = new_library("repeat_browse");
        let mut app = window(&dir, "sam", "DEMO", &crate::shared::Clock::at(42));
        app.clear_sheets();
        app.parts.truncate(1);
        app.open_repeat_library(true);
        let ctx = egui::Context::default();
        let frame = |a: &mut App| {
            ctx.run_pass(egui::RawInput::default(), |c| a.repeat_tick(c)).textures_delta.clear();
        };
        frame(&mut app);
        let process = Process::new(&app.spec, &app.cfg.machine());
        let mut b = std::mem::take(&mut app.libui.browser);
        b.act(&mut app, Action::Publish, &process).unwrap();
        app.parts.clear();
        app.open_repeat_library(false);
        frame(&mut app);
        let mut b = std::mem::take(&mut app.libui.browser);
        assert_eq!(b.rows.len(), 1);
        b.picks.insert(b.rows[0].key(), 17);
        b.act(&mut app, Action::Add, &process).unwrap();
        assert_eq!(app.parts[0].qty, 17);
        app.open_repeat_library(true);
        frame(&mut app);
        assert!(app.libui.browser.open);
    }
}
