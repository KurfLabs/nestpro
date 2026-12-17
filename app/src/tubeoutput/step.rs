//! TU252. One reviewed drawing. Unit conversion and orientation stay
//! visible while the operator chooses a grade and quantity for the job.
use super::{App, Path, Review, Tone, copy_field, design, egui, fmt, tubeplan};
use crate::engine::{
    material,
    tube::{self, Camera, On},
    tubestep,
};

pub struct Form {
    source: tubestep::Source,
    review: tubestep::Review,
    camera: Camera,
    selected: Option<usize>,
    name: String,
    qty: u32,
    material: usize,
    error: Option<String>,
}
impl Form {
    pub(super) fn read(file: &Path) -> Result<Box<Self>, String> {
        let source = tubestep::Source::read(file)?;
        let review = source.review(None)?;
        Ok(Box::new(Self {
            source,
            camera: Camera::for_section(review.drawing.section.shape),
            review,
            selected: None,
            name: String::new(),
            qty: 1,
            material: material::UNRESOLVED,
            error: None,
        }))
    }
    pub(super) fn save(&self, file: &Path) -> Result<(), String> {
        tubeplan::save(file, &self.review)
    }
    fn select(&mut self, k: usize) {
        let on = self.review.drawing.features[k].on;
        let angle = match on {
            On::Face(face) => face.angle(),
            On::Around(a) | On::Projected(a) => a,
        };
        self.camera = Camera { yaw: 19., pitch: 24., roll: 66. - angle, ..Default::default() };
        self.selected = Some(k);
    }
    fn preview(&mut self, ui: &mut egui::Ui, h: f32) {
        crate::tubeui::step_preview(ui, h, &self.review.drawing, &mut self.camera, &mut self.selected);
        ui.label(design::secondary("Drag to turn · Double-click to reset · X runs along the bar"));
    }
    fn cuts(&mut self, ui: &mut egui::Ui, h: f32) {
        let part = &self.review.drawing;
        for (name, e) in ["Left", "Right"].into_iter().zip(&part.ends) {
            if e.coped() {
                ui.label(format!("{name}  ·  {}", e.label()));
            } else if e.is_square() {
                ui.label(format!("{name}  ·  Square"));
            } else {
                ui.label(format!("{name} mitre  ·  Top {}°  ·  Side {}°", fmt(e.top), fmt(e.side)));
            }
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(design::heading(ui, design::count(part.features.len(), "opening"), 14.));
            if !part.features.is_empty() {
                ui.label(design::secondary("Along / across in mm"));
            }
        });
        let mut pick = None;
        egui::ScrollArea::vertical().id_salt("step_openings").max_height((h - 52.).max(75.)).show(ui, |ui| {
            for (i, f) in part.features.iter().enumerate() {
                let face = match f.on {
                    On::Projected(angle) => format!("Fixed {}°", fmt(angle)),
                    _ => f.on.label(),
                };
                let text = format!("{}  {}  ·  {face}  ·  {} / {}", i + 1, f.kind.label(), fmt(f.along), fmt(f.across));
                if super::lt8_choice(ui, "Turn to opening", self.selected == Some(i), text) {
                    pick = Some(i)
                }
            }
        });
        if let Some(i) = pick {
            self.select(i)
        }
    }
    fn orient(&mut self, ui: &mut egui::Ui) {
        let current = self.review.drawing.section.shape;
        let choices = self.review.orientations;
        if choices.len() == 1 {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Orientation");
            for &shape in choices {
                if super::lt8_choice(ui, "Orientation", shape == current, shape.name().into()) && shape != current {
                    match self.source.review(Some(shape)) {
                        Ok(r) => {
                            self.review = r;
                            self.camera = Camera::for_section(shape);
                            self.selected = None;
                            self.error = None;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
            }
        });
        if let Some(issue) = self.review.lt8_orientation_problem {
            design::message(ui, Tone::Warning, issue);
        }
    }
    // ui-check tube-new turn_the_step_channel_and_pick_the_grade_before_the_job_changes
    pub(super) fn show(&mut self, app: &App, ui: &mut egui::Ui, height: f32) {
        ui.horizontal(|ui| {
            ui.label(design::heading(ui, "Import STEP", 18.));
            ui.add(egui::Label::new(&self.review.source).truncate()).on_hover_text(&self.review.source);
        });
        egui::ScrollArea::vertical().id_salt("step_drawing").max_height(height + 64.).show(ui, |ui| {
            self.orient(ui);
            let r = &self.review;
            let part = &r.drawing;
            ui.horizontal_wrapped(|ui| {
                design::badge(ui, Tone::Info, &part.section.label());
                ui.label(design::heading(ui, format!("{} mm long", fmt(part.length)), 15.));
                ui.label(design::secondary(format!(
                    "{} faces  ·  {} mm per source unit",
                    r.faces, r.mm_per_source_unit
                )))
                .on_hover_text(format!("File SHA-256\n{}", r.source_sha256));
            });
            ui.add_space(5.);
            let w = ui.available_width();
            let h = (height * 0.65).clamp(154., 264.);
            if w >= 660. {
                ui.horizontal_top(|ui| {
                    let left = w * 0.57;
                    ui.vertical(|ui| {
                        ui.set_width(left);
                        self.preview(ui, h);
                    });
                    ui.vertical(|ui| {
                        ui.set_width((w - left - ui.spacing().item_spacing.x - 2.).max(190.));
                        self.cuts(ui, h);
                    });
                });
            } else {
                self.preview(ui, h);
                self.cuts(ui, h);
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                copy_field(ui, "Part name", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.name)
                            .desired_width(139.)
                            .hint_text(tube::next_name(app.tube_parts())),
                    )
                    .accessible_name("STEP part name");
                });
                copy_field(ui, "Quantity", |ui| {
                    ui.add(egui::DragValue::new(&mut self.qty).range(1..=100_000)).accessible_name("STEP quantity");
                });
                copy_field(ui, "Material", |ui| {
                    crate::matpick::combo_with_prompt(
                        ui,
                        "step_material",
                        &mut self.material,
                        176.,
                        &[],
                        "Choose material…",
                    );
                });
            });
            if let Some(e) = Self::unavailable(app) {
                design::message(ui, Tone::Warning, &e)
            } else if !material::exists(self.material) {
                ui.label(design::secondary("Choose the job material to add this part."));
            }
            if let Some(e) = &self.error {
                design::message(ui, Tone::Danger, e);
            }
        });
        design::message(ui, Tone::Warning, tubestep::WARNING);
    }
    fn unavailable(app: &App) -> Option<String> {
        app.read_only().or_else(|| (app.cur_job >= app.jobs.len()).then(|| "Open a job to add a STEP part.".into()))
    }
    fn add(&self, app: &mut App) -> Result<(), String> {
        if let Some(e) = Self::unavailable(app) {
            return Err(e);
        }
        let next = tube::next_name(app.tube_parts());
        let name = if self.name.trim().is_empty() { &next } else { self.name.trim() };
        let part = self.review.editable_part(name, self.material, self.qty, None)?;
        let i = app.add_tube_part(part)?;
        app.open_tube(Some(i));
        Ok(())
    }
    // ui-check tube-new turn_the_step_channel_and_pick_the_grade_before_the_job_changes
    pub(super) fn action(&mut self, app: &mut App, ui: &mut egui::Ui) -> bool {
        if design::primary(ui, "Add STEP part", Self::unavailable(app).is_none() && material::exists(self.material))
            .clicked()
        {
            match self.add(app) {
                Ok(()) => return true,
                Err(e) => self.error = Some(e),
            }
        }
        false
    }
}

impl App {
    pub(crate) fn choose_step_part(&mut self, ctx: &egui::Context) {
        let Some(file) = rfd::FileDialog::new().add_filter("STEP solid", &["step", "stp", "STEP", "STP"]).pick_file()
        else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        self.tube_review = Some(
            match std::thread::Builder::new().name("tube-step".into()).spawn(move || {
                let _ = tx.send(Form::read(&file));
                ctx.request_repaint();
            }) {
                Ok(_) => Review::ReadingStep(rx),
                Err(e) => Review::StepError(format!("Could not open the STEP reader. {e}")),
            },
        );
    }
}
