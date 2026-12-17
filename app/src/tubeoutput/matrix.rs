//! TU404–406. Review local evidence without opening a job or retaining
//! every decoded reference in memory.
use super::{Review, Tone, design, egui};
use crate::engine::tubebench::{
    Inspection,
    coverage::{Reference, Totals},
};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};

enum Event {
    Progress(usize, usize),
    Done(Result<Box<Inspection>, String>),
}
pub struct Reading {
    events: Receiver<Event>,
    done: usize,
    total: usize,
}
impl Reading {
    pub(super) fn start(dir: PathBuf, ctx: &egui::Context) -> Review {
        let (tx, events) = mpsc::channel();
        let repaint = ctx.clone();
        let task = std::thread::Builder::new().name("LT8 folder review".into()).spawn(move || {
            let report = Inspection::read(&dir, None, |i, n| {
                if tx.send(Event::Progress(i, n)).is_err() {
                    return false;
                }
                repaint.request_repaint();
                true
            });
            let _ = tx.send(Event::Done(report.map(Box::new)));
            repaint.request_repaint();
        });
        if let Err(e) = task {
            return Review::Problem(format!("Cannot start the folder check. {e}"));
        }
        Review::ReadingSet(Self { events, done: 0, total: 0 })
    }
    pub(super) fn poll(&mut self) -> Option<Review> {
        loop {
            match self.events.try_recv() {
                Ok(Event::Progress(i, n)) => {
                    self.done = i;
                    self.total = n;
                }
                Ok(Event::Done(r)) => return Some(Panel::finish(r)),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    return Some(Review::Problem("The LT8 folder check stopped before it finished.".into()));
                }
            }
        }
    }
    // ui-check tube-program inspect_an_lt8_reference_folder_without_changing_the_job
    pub(super) fn show(&self, ui: &mut egui::Ui) {
        ui.label(design::heading(ui, "Checking the LT8 reference folder", 19.));
        if self.total == 0 {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Looking for BPF files…");
            });
        } else {
            ui.add(
                egui::ProgressBar::new(self.done as f32 / self.total as f32)
                    .text(format!("{} of {} files checked", self.done, self.total)),
            );
        }
        ui.label(design::secondary("Close to stop after the current file. The folder and job stay unchanged."));
    }
}

pub struct Panel {
    pub(super) report: Box<Inspection>,
    page: usize,
    missing: bool,
    target: Option<usize>,
    filter: String,
}
impl Panel {
    pub(super) fn finish(report: Result<Box<Inspection>, String>) -> Review {
        report.map_or_else(Review::Problem, |report| {
            Review::Coverage(Box::new(Self { report, page: 0, missing: false, target: None, filter: String::new() }))
        })
    }
    // ui-check tube-program inspect_an_lt8_reference_folder_without_changing_the_job
    pub(super) fn show(&mut self, ui: &mut egui::Ui, height: f32) -> Option<Review> {
        let c = &self.report.coverage;
        let t = &c.total;
        ui.horizontal_wrapped(|ui| {
            ui.label(design::heading(ui, "LT8 coverage", 20.));
            let tone = if t.verified == t.files { Tone::Good } else { Tone::Warning };
            design::badge(ui, tone, &format!("Saved replay   {} / {}", t.verified, t.files));
            design::badge(ui, Tone::Info, &format!("{} distinct CAM inputs", c.distinct_cam_inputs));
            design::badge(ui, Tone::Neutral, &format!("Settings files   {}", c.distinct_verified_settings));
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.page, 0, "Stock sections");
            ui.selectable_value(&mut self.page, 1, "Targets");
            ui.selectable_value(&mut self.page, 2, "Cases");
            ui.selectable_value(&mut self.page, 3, "Files");
        });
        ui.separator();
        let mut open = None;
        let page = self.page;
        match page {
            0 => {
                let target = self.target.and_then(|n| c.targets.get(n));
                if let Some(target) = target {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Show all targets").clicked() {
                            self.target = None;
                        }
                        ui.label(format!("{}   ·   {}", target.software, short(&target.settings_sha256)))
                            .on_hover_text(&target.settings_sha256);
                    });
                }
                let (sections, totals) = target.map_or((&c.sections, t), |v| (&v.sections, &v.total));
                ui.label(design::secondary("Automatic and measured count complete content, allowing only the original file identity to differ."));
                egui::ScrollArea::both().id_salt(("lt8_stock_table", self.target)).max_height(height).show(ui, |ui| {
                    egui::Grid::new("lt8_stock_matrix").striped(true).spacing([12., 5.]).show(ui, |ui| {
                        for label in [
                            "Section", "Files", "Replay", "Distinct", "Stock", "Inputs", "Rebuilt", "Editable",
                            "Study", "Auto", "Measured",
                        ] {
                            ui.strong(label);
                        }
                        ui.end_row();
                        section(ui, "All sections", totals, true);
                        let mut rows: Vec<_> = sections.iter().collect();
                        rows.sort_by_key(|(k, _)| ORDER.iter().position(|n| n == *k).unwrap_or(ORDER.len()));
                        for (key, v) in rows {
                            section(ui, name(key), v, false);
                        }
                    });
                });
                ui.label(design::secondary(format!(
                    "Exact after clock alignment   ·   Automatic {}   ·   Measured {}   ·   Separate repair studies {}",
                    totals.automatic, totals.measured, totals.repairs
                )));
            }
            1 => {
                ui.label("Choose a settings fingerprint for its stock sections. Numbers identify file slots.");
                egui::ScrollArea::both().id_salt("lt8_target_table").max_height(height).show(ui, |ui| {
                    egui::Grid::new("lt8_coverage_targets").striped(true).spacing([13., 6.]).show(ui, |ui| {
                        for key in ["Settings", "Software", "Slots", "Files", "Replay", "Checked inputs", "Rebuilt"] {
                            ui.strong(key);
                        }
                        ui.end_row();
                        for (i, target) in c.targets.iter().enumerate() {
                            let n = &target.total;
                            let id = short(&target.settings_sha256);
                            let active = self.target == Some(i);
                            if super::lt8_choice(ui, "Target breakdown", active, id) {
                                self.target = Some(i);
                                self.page = 0;
                            }
                            ui.label(&target.software).on_hover_text(&target.settings_sha256);
                            ui.label(target.slots.iter().map(u32::to_string).collect::<Vec<_>>().join(", "));
                            for v in [n.files, n.verified, n.checked_settings, n.rebuilt] {
                                ui.label(v.to_string());
                            }
                            ui.end_row();
                        }
                    });
                    if c.targets.is_empty() {
                        ui.label("No target could be read. Inspect Files for details.");
                    }
                    if let Some(hash) = &c.set_sha256 {
                        ui.separator();
                        ui.label("Reference set SHA-256");
                        ui.monospace(hash);
                    }
                });
            }
            2 => {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.missing, "Missing examples only");
                    filter(ui, &mut self.filter);
                });
                let q = self.filter.trim().to_ascii_lowercase();
                egui::ScrollArea::both().id_salt(("lt8_cases", self.missing)).max_height(height).show(ui, |ui| {
                    egui::Grid::new("lt8_coverage_cases").striped(true).spacing([19., 5.]).show(ui, |ui| {
                        for label in ["Case", "Seen", "Verified", "Distinct CAM", "Also redrawn"] {
                            ui.strong(label);
                        }
                        ui.end_row();
                        for (key, n) in &c.cases {
                            if (self.missing && n.verified != 0) || !key.contains(&q) {
                                continue;
                            }
                            ui.monospace(*key);
                            for v in [n.seen, n.verified, n.distinct_verified, n.verified_and_redrawn] {
                                ui.label(v.to_string());
                            }
                            ui.end_row();
                        }
                    });
                });
            }
            _ => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Choose a file to open its full review.");
                    filter(ui, &mut self.filter);
                });
                let q = self.filter.trim().to_lowercase();
                egui::ScrollArea::both().id_salt("lt8_checked_files").max_height(height).show(ui, |ui| {
                    egui::Grid::new("lt8_coverage_files").striped(true).spacing([13., 5.]).show(ui, |ui| {
                        for label in ["BPF file", "Section", "Replay", "Stock", "Auto", "Measured", "Details"] {
                            ui.strong(label);
                        }
                        ui.end_row();
                        for row in &self.report.files {
                            if !includes(row, &q) {
                                continue;
                            }
                            if super::lt8_choice(ui, "Open checked BPF", false, row.file.clone()) {
                                open = Some(Review::open_lt8(&row.path));
                            }
                            ui.label(name(row.section));
                            verdict(ui, row.verified);
                            verdict(ui, row.redrawn);
                            for state in [row.automatic, row.measured] {
                                ui.label(match state {
                                    "match" => "Match",
                                    "source_only" => "Source only",
                                    "different" => "Different",
                                    _ => "—",
                                });
                            }
                            ui.label(row.problem.as_deref().unwrap_or(""));
                            ui.end_row();
                        }
                    });
                });
            }
        }
        ui.separator();
        ui.label(design::secondary(
            "Offline comparisons only. Repeated CAM inputs count once in Distinct. No machine release.",
        ));
        open
    }
}

fn filter(ui: &mut egui::Ui, value: &mut String) {
    design::search(ui, value, "Find a case, section or file", 210.);
}
fn includes(r: &Reference, q: &str) -> bool {
    q.is_empty()
        || r.file.to_lowercase().contains(q)
        || name(r.section).to_lowercase().contains(q)
        || r.cases.iter().any(|k| k.contains(q))
}
fn short(hash: &str) -> String {
    hash.chars().take(14).collect()
}
fn verdict(ui: &mut egui::Ui, verified: bool) {
    if verified {
        design::badge(ui, Tone::Good, "Match");
    } else {
        design::badge(ui, Tone::Warning, "Check");
    }
}

const ORDER: &[&str] =
    &["angle", "angle-mirrored", "channel", "c-channel", "c-channel-mirrored", "round", "square", "rectangular"];
fn name(k: &str) -> &str {
    match k {
        "angle" => "L angle",
        "angle-mirrored" => "Mirrored L",
        "channel" => "U channel",
        "c-channel" => "C channel",
        "c-channel-mirrored" => "Mirrored C",
        "square" => "Square",
        "rectangular" => "Rectangular",
        "round" => "Round",
        "flat-oval" => "Flat oval",
        "semi-flat-oval" => "Semi-flat oval",
        "special-closed" => "Special closed",
        "elliptic" => "Elliptic",
        "flat-bar" => "Flat bar",
        "h-beam" => "H beam",
        "special-open" => "Special open",
        "unclassified" => "Unclassified",
        v => v,
    }
}
fn section(ui: &mut egui::Ui, label: &str, t: &Totals, summary: bool) {
    if summary {
        ui.strong(label);
    } else {
        ui.label(label);
    }
    if t.files == 0 {
        ui.weak("0");
        design::badge(ui, Tone::Neutral, "No data");
        for _ in 0..8 {
            ui.weak("—");
        }
    } else {
        ui.label(t.files.to_string());
        design::badge(ui, if t.verified == t.files { Tone::Good } else { Tone::Warning }, &t.verified.to_string());
        for v in [
            t.distinct_verified,
            t.redrawn,
            t.checked_settings,
            t.rebuilt,
            t.editable,
            t.study,
            t.automatic_content,
            t.measured_content,
        ] {
            if summary {
                ui.strong(v.to_string());
            } else {
                ui.label(v.to_string());
            }
        }
    }
    ui.end_row();
}
