//! TU447–449. Compare a complete order before applying it once.
use super::{App, Tone, TubePart, design, egui, feature_field, row_text, th, tube};
use crate::engine::tubelt8::{
    Profile,
    ordering::{self, Check, Plan},
};
use crate::tubeoutput::lt8_choice;
use egui::{Align2, FontId, Pos2, Sense, Stroke, Vec2};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};
use tube::order::{Goal, Hold, Proposal};

enum Target {
    Drawing,
    Choose(PathBuf, Vec<u32>),
    Ready(PathBuf, Box<Profile>),
    Problem(String),
}

impl Target {
    fn read(path: &Path, slot: Option<u32>) -> Self {
        if slot.is_none() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bpf")) {
            let slots =
                std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| crate::engine::tubebench::slots(&b));
            match slots {
                Ok(slots) if slots.len() > 1 => return Self::Choose(path.into(), slots),
                Err(e) => return Self::Problem(e),
                _ => {}
            }
        }
        match Profile::read(path, slot) {
            Ok(p) => Self::Ready(path.into(), Box::new(p)),
            Err(e) => Self::Problem(e),
        }
    }
}

type Report = Result<Plan, String>;

pub(super) struct Draft {
    job: usize,
    part: usize,
    source: TubePart,
    selected: Option<usize>,
    goal: Goal,
    fixed: String,
    target: Target,
    picker: crate::tubeoutput::presets::Picker,
    grade: String,
    review: Option<Report>,
    worker: Option<mpsc::Receiver<Report>>,
    queued: bool,
    error: Option<String>,
}

fn rest_cell(ui: &mut egui::Ui, check: Option<&Check>, position: usize) {
    if let Some(c) = check {
        let q = &c.after[usize::from(!c.stock_trim_start) + position - 1];
        ui.label(format!("{:.2}", q.required_mm)).on_hover_text(crate::tubeoutput::rest_note(q));
    }
}

fn rest_summary(ui: &mut egui::Ui, c: &Check) {
    ui.horizontal_wrapped(|ui| {
        ui.strong("Steady rest");
        ui.label(format!("{:.2} → {:.2} mm peak", c.before_peak_mm, c.after_peak_mm));
        design::badge(ui, Tone::Good, &format!("Within {:.2} mm", c.limit_mm));
        if !c.over_before.is_empty() {
            ui.colored_label(th().warn_fg, format!("{} cuts over limit in original", c.over_before.len()))
                .on_hover_text(format!("Original main cut numbers {:?}", c.over_before));
        }
        if c.required_pairs > 0 {
            ui.label(design::secondary(format!("{} order constraints", c.required_pairs)));
        }
    });
    if let Some(issue) = &c.settings_issue {
        design::message(ui, Tone::Warning, issue);
    }
    ui.label(design::secondary(format!(
        "LT8 {} · {} · Single part · CAM, end, setup and move checks passed",
        c.software, c.grade
    )))
    .on_hover_text(format!(
        "Settings {}\nNozzle {:?} · Extension {:?}\n{}",
        c.settings_sha256,
        c.nozzle,
        c.extension,
        c.notices.join("\n")
    ));
}

fn metric(ui: &mut egui::Ui, name: &str, unit: &str, a: f64, b: f64) {
    ui.vertical(|ui| {
        ui.label(design::caption(ui, name));
        ui.label(design::heading(ui, format!("{a:.1} → {b:.1}{unit}"), 15.));
        let difference = b - a;
        if difference.abs() < 0.05 {
            ui.label(design::secondary("No change"));
        } else {
            let (col, word) = if difference > 0. { (th().warn_fg, "more") } else { (th().ok_fg, "less") };
            ui.colored_label(col, format!("{:.1}{unit} {word}", difference.abs()));
        }
    });
}

/// Show reversals along the bar without implying a head trajectory.
fn along_plot(ui: &mut egui::Ui, part: &TubePart, p: &Proposal) {
    if p.steps.len() < 2 || ui.available_width() < 280. {
        return;
    }
    let (area, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 91.), Sense::hover());
    let paint = ui.painter_at(area);
    let graph = egui::Rect::from_min_max(area.min + Vec2::new(69., 10.), area.max - Vec2::new(9., 9.));
    let t = th();
    for (s, y) in [(format!("{} mm", tube::fmt(part.length)), graph.top()), ("0 mm".to_string(), graph.bottom())] {
        paint.text(Pos2::new(graph.left() - 6., y), Align2::RIGHT_CENTER, s, FontId::proportional(11.), t.text_dim);
        paint.hline(graph.x_range(), y, Stroke::new(1., t.border));
    }
    let n = p.steps.len() + 1;
    let xy = |k: usize, mm: f64| {
        Pos2::new(
            graph.left() + graph.width() * k as f32 / n as f32,
            graph.bottom() - graph.height() * (mm / part.length).clamp(0., 1.) as f32,
        )
    };
    for (source, col) in [(part, t.text_dim), (&p.part, t.accent_fg)] {
        let mut last = xy(0, 0.);
        for (i, f) in source.features.iter().enumerate() {
            let next = xy(i + 1, f.along);
            paint.line_segment([last, next], Stroke::new(1.5, col));
            if n <= 42 {
                paint.circle_filled(next, 2.6, col);
            }
            last = next;
        }
        paint.line_segment([last, xy(n, source.length)], Stroke::new(1.5, col));
    }
    if let Some(pt) = response.hover_pos() {
        let k = (((pt.x - graph.left()) / graph.width() * n as f32).round() as usize).clamp(1, n - 1);
        let point = xy(k, p.part.features[k - 1].along);
        paint.circle_stroke(point, 4.2, Stroke::new(1.5, t.accent_fg));
        response.on_hover_text(format!(
            "Position {k} · Along\nCurrent {} mm\nProposed {} mm · original {}",
            tube::fmt(part.features[k - 1].along),
            tube::fmt(p.part.features[k - 1].along),
            p.steps[k - 1].original
        ));
    }
}

fn sequence(ui: &mut egui::Ui, p: &Proposal, check: Option<&Check>) {
    egui::Grid::new("tube_order_rows").striped(true).spacing([13., 5.]).max_col_width(236.).show(ui, |ui| {
        for text in ["New", "Original", "Feature · face · along", "Hold / pair", "Move (mm)", "Turn"] {
            ui.label(design::caption(ui, text));
        }
        if check.is_some() {
            ui.label(design::caption(ui, "Rest (mm)"));
        }
        ui.end_row();
        for step in &p.steps {
            let f = &p.part.features[step.position - 1];
            ui.strong(step.position.to_string());
            let col = if step.position == step.original { th().text_dim } else { th().accent_fg };
            ui.colored_label(col, step.original.to_string());
            ui.add(egui::Label::new(row_text(f)).truncate()).on_hover_text(f.label());
            let note = match (step.hold, step.partner) {
                (Hold::Mark, _) => "Mark".into(),
                (Hold::Fixed, Some(_)) => "Fixed pair".into(),
                (Hold::Fixed, None) => "Fixed".into(),
                (Hold::Free, Some(k)) => format!("With #{k}"),
                _ => "—".into(),
            };
            ui.label(note).on_hover_text("A split and its opening stay together. The number refers to the original feature.");
            ui.label(format!("{:.2}", step.incoming.travel_mm));
            ui.label(format!("{:.1}°", step.incoming.rotation_deg));
            rest_cell(ui, check, step.position);
            ui.end_row();
        }
        ui.label("—");
        ui.label("—");
        ui.label("Separation");
        ui.label("End");
        ui.label(format!("{:.2}", p.to_separation.travel_mm));
        ui.label(format!("{:.1}°", p.to_separation.rotation_deg));
        rest_cell(ui, check, p.steps.len() + 1);
        ui.end_row();
    });
}

impl Draft {
    // TU456. Queue at most one calculation. Edits invalidate a displayed
    // or in-flight result immediately. Only the newest inputs can apply.
    fn refresh(&mut self) {
        self.review = None;
        self.error = None;
        self.queued = self.worker.is_some();
        if self.queued {
            return;
        }
        let profile = match &self.target {
            Target::Drawing if self.source.features.len() < 32 => {
                self.review = Some(ordering::propose(&self.source, self.goal, &self.fixed, None));
                return;
            }
            Target::Drawing => None,
            Target::Ready(_, _) if self.grade.is_empty() => {
                self.review = Some(Err("Choose the LT8 material code for this stock.".into()));
                return;
            }
            Target::Ready(_, p) => Some(p.clone()),
            Target::Choose(..) => {
                self.review = Some(Err("Choose a machine in the selected file.".into()));
                return;
            }
            Target::Problem(e) => {
                self.review = Some(Err(e.clone()));
                return;
            }
        };
        let (send, receive) = mpsc::channel();
        let (part, goal, fixed, grade) = (self.source.clone(), self.goal, self.fixed.clone(), self.grade.clone());
        let work = std::thread::Builder::new().name("tube-order".into()).spawn(move || {
            let setup = profile.as_deref().map(|p| (p, grade.as_str()));
            let _ = send.send(ordering::propose(&part, goal, &fixed, setup));
        });
        match work {
            Ok(_) => self.worker = Some(receive),
            Err(e) => self.review = Some(Err(format!("Cannot start the order review. {e}"))),
        }
    }
    fn update(&mut self, ctx: &egui::Context) {
        let Some(worker) = &self.worker else { return };
        let report = match worker.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(40));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("The order review stopped. Check the part and try again.".into())
            }
        };
        self.worker = None;
        if self.queued {
            self.refresh();
            ctx.request_repaint();
        } else {
            self.review = Some(report);
        }
    }
    // ui-check tube-order target_order_ignores_stale_reviews_and_detects_a_replaced_settings_file
    fn target_controls(&mut self, ui: &mut egui::Ui, library: &Path) -> bool {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.strong("Steady rest");
            if ui.selectable_label(matches!(self.target, Target::Drawing), "Drawing only").clicked()
                && !matches!(self.target, Target::Drawing)
            {
                self.picker = Default::default();
                self.target = Target::Drawing;
                self.grade.clear();
                changed = true;
            }
            if ui.button("LT8 settings…").clicked()
                && let Some(path) =
                    rfd::FileDialog::new().add_filter("LT8 settings", &["ini", "INI", "bpf", "BPF"]).pick_file()
            {
                self.picker = Default::default();
                self.target = Target::read(&path, None);
                self.grade.clear();
                changed = true;
            }
            if let Some(result) = self.picker.show(ui, library) {
                match result {
                    Ok((saved, profile)) => {
                        self.grade = saved.grade;
                        self.target = Target::Ready(saved.settings, Box::new(profile));
                    }
                    Err(e) => {
                        self.picker = Default::default();
                        self.grade.clear();
                        self.target = Target::Problem(e);
                    }
                }
                changed = true;
            }
            if let Target::Ready(path, _) | Target::Choose(path, _) = &self.target {
                ui.add(egui::Label::new(path.file_name().unwrap_or_default().to_string_lossy().as_ref()).truncate())
                    .on_hover_text(path.display().to_string());
            }
        });
        let mut selection = None;
        match &mut self.target {
            Target::Choose(path, slots) => {
                ui.horizontal_wrapped(|ui| {
                    for &slot in slots.iter() {
                        if lt8_choice(ui, "Order machine", false, format!("Machine {slot}")) {
                            selection = Some(Target::read(path, Some(slot)));
                        }
                    }
                });
            }
            Target::Ready(_, p) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Material");
                    for g in &p.grades {
                        if lt8_choice(ui, "Order material", *g == self.grade, g.clone()) && self.grade != *g {
                            self.grade.clone_from(g);
                            changed = true;
                        }
                    }
                });
                let prior = p.choices;
                egui::CollapsingHeader::new("Tools and process choices").show(ui, |ui| {
                    crate::tubeoutput::study_settings(ui, p, self.source.section.wall);
                });
                changed |= prior != p.choices;
            }
            _ => {}
        }
        if let Some(t) = selection {
            self.target = t;
            changed = true;
        }
        changed
    }

    // ui-check tube-order inspect_the_order_preserve_the_selected_hole_and_undo_in_one_step
    fn controls(&mut self, ui: &mut egui::Ui, library: &Path) {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.strong("Prefer");
            changed |= ui.selectable_value(&mut self.goal, Goal::Travel, "Shorter travel").changed();
            changed |= ui.selectable_value(&mut self.goal, Goal::Rotation, "Less rotation").changed();
        });
        egui::Grid::new("tube_order_pins").min_col_width(112.).show(ui, |ui| {
            changed |= feature_field(ui, "Hold features", |ui| {
                ui.add_sized([165., 22.], egui::TextEdit::singleline(&mut self.fixed).hint_text("e.g. 2,5-7"))
            })
            .changed();
        });
        ui.label(design::secondary(
            "Use original numbers. Marks and held features stay put. A scrap split moves with its opening.",
        ));
        changed |= self.target_controls(ui, library);
        if changed {
            self.refresh();
        }
        self.update(ui.ctx());
    }

    fn content(&self, ui: &mut egui::Ui) {
        let plan = match &self.review {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Checking the proposed order…");
                });
                return;
            }
            Some(Ok(plan)) => plan,
            Some(Err(e)) => {
                ui.colored_label(th().warn_fg, e);
                return;
            }
        };
        let p = &plan.order;
        ui.separator();
        if let Some(c) = &plan.check {
            rest_summary(ui, c);
            ui.separator();
        }
        ui.columns(3, |cols| {
            metric(&mut cols[0], "Travel between cuts", " mm", p.before.travel_mm, p.after.travel_mm);
            metric(&mut cols[1], "Stock rotation", "°", p.before.rotation_deg, p.after.rotation_deg);
            metric(&mut cols[2], "Along the bar", " mm", p.before.along_mm, p.after.along_mm);
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong("Along by cut position");
            for (col, label) in [(th().text_dim, "Current"), (th().accent_fg, "Proposed")] {
                let (area, _) = ui.allocate_exact_size(Vec2::new(17., 14.), Sense::hover());
                ui.painter().hline(area.x_range(), area.center().y, Stroke::new(2., col));
                ui.painter().circle_filled(area.center(), 2.7, col);
                ui.colored_label(col, label);
            }
        });
        along_plot(ui, &self.source, p);
        ui.horizontal_wrapped(|ui| {
            if p.changed > 0 {
                design::badge(ui, Tone::Info, &format!("{} features renumbered", p.changed));
            } else {
                design::badge(ui, Tone::Neutral, "Order unchanged");
            }
            let scope = if p.heuristic_runs > 0 {
                "Larger groups use a limited search."
            } else if p.exact_runs > 0 {
                "Best order within each free group."
            } else {
                "No group of two or more openings can move."
            };
            ui.label(design::secondary(scope));
        });
        ui.add_space(4.);
        sequence(ui, p, plan.check.as_ref());
    }
}

impl App {
    pub(crate) fn begin_tube_order(&mut self, part: usize) {
        let Some(source) = self.tube_parts().get(part) else {
            return;
        };
        let goal = Goal::Travel;
        let mut draft = Draft {
            job: self.cur_job,
            part,
            selected: self.tube.sel_feature,
            goal,
            fixed: String::new(),
            error: None,
            review: None,
            worker: None,
            queued: false,
            target: Target::Drawing,
            picker: Default::default(),
            grade: String::new(),
            source: source.clone(),
        };
        draft.refresh();
        self.tube.order = Some(draft);
        self.tube.run = None;
    }

    pub(crate) fn tube_order_settings(&mut self, path: &Path, grade: String) {
        if let Some(d) = &mut self.tube.order {
            d.picker = Default::default();
            d.target = Target::read(path, None);
            d.grade = grade;
            d.refresh();
        }
    }

    fn apply_tube_order(&mut self, d: &Draft) -> Result<(), String> {
        if self.cur_job != d.job || self.tube_parts().get(d.part) != Some(&d.source) {
            return Err("This part changed. Close the review and check the order again.".into());
        }
        let plan = d.review.as_ref().ok_or("Wait for the order review.")?.as_ref().map_err(String::clone)?;
        d.picker.verify(&self.library_dir())?;
        if let (Target::Ready(path, _), Some(c)) = (&d.target, &plan.check) {
            Profile::read(path, c.machine)?.expect_settings(Some(&c.settings_sha256))?;
        }
        let p = &plan.order;
        if p.changed == 0 {
            return Ok(());
        }
        self.change_tubes(|list| {
            list[d.part] = p.part.clone();
            Ok(())
        })?;
        self.pick_tube(d.part);
        self.tube.sel_feature = d.selected.and_then(|old| p.steps.iter().position(|s| s.original == old + 1));
        self.tube.adding = false;
        self.tube.said = None;
        self.status =
            if self.bar_error.is_some() { format!("{} · Nest bars again.", plan.message()) } else { plan.message() };
        Ok(())
    }

    // ui-check tube-order inspect_the_order_preserve_the_selected_hole_and_undo_in_one_step
    pub(crate) fn tube_order_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.tube.order.take() else {
            return;
        };
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("tube_auto_order")).show(ctx, |ui| {
            design::window_body(ui);
            let size = ctx.content_rect().size();
            ui.set_width((size.x - 64.).clamp(264., 727.));
            ui.horizontal_wrapped(|ui| {
                ui.label(design::heading(ui, "Review cut order", 19.));
                design::badge(ui, Tone::Info, &d.source.section.label());
                ui.label(design::secondary(&d.source.name));
            });
            ui.separator();
            egui::ScrollArea::both()
                .id_salt("order_proposal")
                .max_height((size.y - 202.).max(116.))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    d.controls(ui, &self.library_dir());
                    d.content(ui);
                });
            ui.separator();
            ui.label(design::secondary(
                "Drawing moves from start to separation. Check leads, shared cuts and clearances on the full bar.",
            ));
            if let Some(e) = &d.error {
                ui.colored_label(th().warn_fg, e);
            }
            ui.horizontal_wrapped(|ui| {
                let ok = matches!(&d.review, Some(Ok(plan)) if plan.order.changed > 0) && d.error.is_none();
                if design::primary(ui, "Apply order", ok).clicked() {
                    match self.apply_tube_order(&d) {
                        Ok(()) => close = true,
                        Err(e) => d.error = Some(e),
                    }
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if !close && !modal.should_close() {
            self.tube.order = Some(d);
        }
    }
}
