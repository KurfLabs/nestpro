//! TU344–345. Show the drawing requirement separately from the path.
use super::{
    App, Color32, Form, On, Pos2, Shape, Stroke, Tone, TubePart, design, egui, feature_field, pick_list, th, tube,
};

fn colour() -> Color32 {
    if th().dark { Color32::from_rgb(210, 170, 255) } else { Color32::from_rgb(113, 54, 180) }
}
pub(super) fn line(p: &egui::Painter, ends: [Pos2; 2]) {
    p.extend(egui::Shape::dashed_line(&ends, Stroke::new(2.1, colour()), 8., 4.));
}

fn label(on: &Option<On>) -> &'static str {
    match *on {
        Some(On::Face(f)) => f.name(),
        Some(On::Around(_)) => "Round",
        _ => "Not set",
    }
}

impl App {
    // ui-check tube-details inspect_stock_properties_and_select_a_different_contact_line
    pub(super) fn weld_fields(&mut self, ui: &mut egui::Ui, i: usize, p: &TubePart) {
        if p.section.shape.is_open() && p.weld.is_none() {
            return;
        }
        design::inset(ui, "Weld seam", |ui| {
            let round = p.section.shape == Shape::Round;
            let mut chosen = p.weld.map(|w| w.on);
            let mut across = p.weld.map_or(0., |w| w.across);
            let mut clearance = p.weld.map_or(0., |w| w.clearance_mm);
            let mut choices = vec![None];
            if round {
                choices.push(chosen.or(Some(On::Around(0.))));
            } else if !p.section.shape.is_open() {
                choices.extend(p.section.shape.faces().iter().copied().map(|f| Some(On::Face(f))))
            }
            let mut busy = false;
            let mut changed = false;
            egui::Grid::new("seam_location").num_columns(2).show(ui, |ui| {
                if feature_field(ui, "Weld position", |ui| {
                    pick_list(ui, "weld", Some(113.), label(&chosen), &mut chosen, choices, label)
                })
                .changed()
                {
                    changed = true;
                    across = 0.;
                }
                if let Some(on) = &mut chosen {
                    let r = match on {
                        On::Around(angle) | On::Projected(angle) => feature_field(ui, "Weld angle", |ui| {
                            ui.add(
                                egui::DragValue::new(angle)
                                    .speed(0.25)
                                    .range(-360.0..=360.)
                                    .max_decimals(6)
                                    .suffix("°"),
                            )
                        }),
                        On::Face(_) => feature_field(ui, "Weld across", |ui| {
                            ui.add(egui::DragValue::new(&mut across).speed(0.1).max_decimals(6).suffix(" mm"))
                        }),
                    };
                    changed |= r.changed();
                    busy |= r.dragged() || r.has_focus();
                    let r = feature_field(ui, "Keep clear", |ui| {
                        ui.add(
                            egui::DragValue::new(&mut clearance)
                                .speed(0.1)
                                .range(0.0..=f64::MAX)
                                .max_decimals(6)
                                .suffix(" mm"),
                        )
                    })
                    .on_hover_text("Minimum distance from the weld centre line. Zero records only its location.");
                    changed |= r.changed();
                    busy |= r.dragged() || r.has_focus();
                }
            });
            let mut auto = false;
            ui.horizontal_wrapped(|ui| {
                auto = ui
                    .small_button("Find position")
                    .on_hover_text(
                        "Place the weld as far as possible from openings, marks and waste splits on this drawing.",
                    )
                    .clicked();
                if p.weld.is_some() {
                    ui.label(design::secondary("Dashed line").color(colour()));
                }
            });
            self.live_edit(ui, i, p, Form::Weld, changed || auto, busy, |draft| {
                draft.weld = if auto {
                    Some(draft.suggest_weld(clearance)?.position)
                } else {
                    chosen.map(|on| tube::Weld::new(&draft.section, on, across, clearance)).transpose()?
                };
                Ok(())
            });
            if let Ok(Some(report)) = &self.tube.inspection(p).weld {
                if let Some(c) = report.closest {
                    ui.label(format!("Closest · Feature {} · {:.4} mm", c.feature, c.gap()));
                    if !report.conflicts.is_empty() {
                        design::badge(ui, Tone::Warning, &format!("{} below limit", report.conflicts.len()));
                    } else if !report.crossing.is_empty() {
                        design::badge(ui, Tone::Warning, &format!("{} at the weld", report.crossing.len()));
                    }
                }
                ui.label(design::secondary("Check orientation on the stock. End cuts cross the weld."))
                    .on_hover_text(report.note);
            }
        });
    }
}
