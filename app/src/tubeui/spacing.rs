//! TU336. Use the same answers in the sequence and the inspector.
use super::{App, Form, Tone, TubePart, TubeView, design, egui, feature_field, tube};

pub(super) struct Review {
    part: TubePart,
    pub(super) problems: Vec<tube::Problem>,
    web: Result<tube::WebCheck, String>,
    pub(super) weld: Result<Option<tube::WeldCheck>, String>,
    pub(super) lines: Vec<tube::WeldLine>,
    pub(super) end_walls: [Option<tube::EndWalls>; 2],
}

impl TubeView {
    pub(super) fn inspection(&mut self, part: &TubePart) -> &Review {
        if self.spacing.as_ref().is_some_and(|r| r.part != *part) {
            self.spacing = None;
        }
        self.spacing.get_or_insert_with(|| {
            let (problems, web) = tube::inspect_openings(part);
            let end_walls = [false, true].map(|right| tube::EndWalls::inspect(part, right));
            Review { part: part.clone(), problems, web, weld: part.weld_check(), lines: part.weld_lines(), end_walls }
        })
    }
}

impl App {
    // ui-check tube-round inspect_measured_arc_spacing_and_restore_the_projected_hole
    pub(super) fn spacing_fields(&mut self, ui: &mut egui::Ui, i: usize, p: &TubePart) {
        design::inset(ui, "Cut spacing", |ui| {
            let mut minimum = p.min_web.unwrap_or(0.);
            let response = egui::Grid::new("web_limit")
                .num_columns(2)
                .show(ui, |ui| {
                    feature_field(ui, "Minimum web", |ui| {
                        ui.add(
                            egui::DragValue::new(&mut minimum)
                                .range(0.0..=f64::MAX)
                                .speed(0.1)
                                .max_decimals(6)
                                .suffix(" mm"),
                        )
                    })
                })
                .inner
                .on_hover_text("Required metal between openings. Set zero to clear the limit.");
            self.live_edit(
                ui,
                i,
                p,
                Form::Spacing,
                response.changed(),
                response.dragged() || response.has_focus(),
                |part| part.set_min_web(minimum),
            );
            let report = &self.tube.inspection(p).web;
            let report = match report {
                Ok(r) => r,
                Err(e) => {
                    design::message(ui, Tone::Warning, e);
                    return;
                }
            };
            let Some(pair) = report.closest else {
                ui.label(design::secondary("Add two openings to measure the web."));
                return;
            };
            let short = report.below_minimum;
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Closest · {} and {}", pair.first, pair.second));
                if short > 0 {
                    design::badge(ui, Tone::Warning, &format!("{short} below limit"));
                } else if report.minimum_mm.is_some() {
                    design::badge(ui, Tone::Good, "Within limit");
                } else {
                    ui.label(design::secondary("No limit"));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Outside {:.4} mm", pair.outside_mm));
                ui.label(format!("Inside {:.4} mm", pair.inside_mm));
            });
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("First opening").on_hover_text(&p.features[pair.first - 1].label()).clicked() {
                    self.tube.sel_feature = Some(pair.first - 1);
                }
                if ui.small_button("Second opening").on_hover_text(&p.features[pair.second - 1].label()).clicked() {
                    self.tube.sel_feature = Some(pair.second - 1);
                }
            });
            ui.label(design::secondary("Drawn edges, before kerf. Zero turns off the limit.")).on_hover_text(
                "Measured along both surfaces. End cuts, leads, marks and cuts through waste are excluded.",
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tube::{Feature, Kind, On, Section, Shape};

    #[test]
    fn opening_spacing_follows_edits_and_undo_on_the_same_part() {
        let mut view = TubeView::default();
        let mut p =
            TubePart::new("DEMO", 1, "Steel", Section::new(Shape::Round, 60., None, 3., None).unwrap(), 250., 1)
                .unwrap();
        p.set_min_web(4.).unwrap();
        for along in [80., 93.] {
            p.add_feature(Feature {
                on: On::Around(0.),
                kind: Kind::Hole { diameter: 10. },
                along,
                across: 0.,
                entry_angle: None,
                lead: None,
                finish: None,
                tabs: None,
            })
            .unwrap();
        }
        let before = p.clone();
        let c = view.inspection(&p);
        assert_eq!(c.web.as_ref().unwrap().below_minimum, 1);
        assert!(c.problems.iter().any(|q| q.rule == "TU330"));
        p.features[1].along = 94.;
        assert!(view.inspection(&p).problems.is_empty());
        assert_eq!(view.inspection(&before).web.as_ref().unwrap().below_minimum, 1);
    }
}
