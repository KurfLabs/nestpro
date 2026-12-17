//! TU392. The saved CAM replay and a newly recovered drawing have
//! different evidence. Show each complete output and its first difference.
use super::{Tone, design, egui};
use crate::engine::tubebench::{
    Checks,
    fresh::{Output, Run},
};

fn cell(ui: &mut egui::Ui, row: Option<&Output>) {
    let Some(row) = row else {
        ui.label("Unavailable");
        return;
    };
    let (tone, text) = match row.status {
        "match" => (Tone::Good, "Match".to_string()),
        "source_only" => (Tone::Info, "Source only".to_string()),
        "not_applicable" => (Tone::Neutral, "Not used".to_string()),
        "line_endings" => (Tone::Warning, "Line endings".to_string()),
        _ => {
            if let Some(d) = &row.first_difference {
                (Tone::Warning, format!("Line {}", d.line))
            } else {
                (Tone::Danger, row.status.into())
            }
        }
    };
    design::badge(ui, tone, &text)
        .on_hover_text(format!("{} saved lines  ·  {} fresh lines", row.saved_lines, row.fresh_lines));
}

fn detail(ui: &mut egui::Ui, pass: &str, run: &Run) {
    if let Some(e) = &run.error {
        design::message(ui, Tone::Warning, e);
        return;
    }
    if run.outputs.is_empty() {
        return;
    }
    if run.matches(true) {
        let message = if run.complete() {
            "All applicable records agree after clock alignment."
        } else {
            "Only the original drawing path and identifiers differ."
        };
        ui.label(format!("{pass}  ·  {message}"));
        return;
    }
    for v in &run.outputs {
        if v.agrees() || v.status == "source_only" {
            continue;
        }
        let name = v.output.replace('_', " ");
        if let Some(d) = &v.first_difference {
            let location = d.fresh_cut.map_or_else(|| d.area.to_string(), |n| format!("new cut {n}"));
            ui.strong(format!("{pass}  ·  {name}  ·  line {}  ·  {location}", d.line));
            if v.status == "line_endings" {
                ui.label(design::secondary("The text agrees, but the line endings differ."));
            } else {
                for (key, value) in [("Saved", d.saved.as_deref()), ("Fresh", d.fresh.as_deref())] {
                    ui.horizontal(|ui| {
                        ui.label(design::secondary(key));
                        ui.monospace(value.unwrap_or("(end of file)"));
                    });
                }
            }
        } else {
            ui.label(format!("{pass}  ·  {name}  ·  {}", v.error.as_deref().unwrap_or(v.status)));
        }
    }
}
pub(super) fn show(ui: &mut egui::Ui, v: &Checks, height: f32) {
    let repair = !v.editable_copy.available && v.repair.is_some();
    let study = v.study_for_check(repair);
    let f = &study.fresh;
    if repair {
        design::message(
            ui,
            Tone::Warning,
            "This comparison uses a proposed drawing repair. Review the changes before copying.",
        );
    }
    if study.status != "match" {
        design::message(
            ui,
            Tone::Warning,
            study.error.as_deref().or(v.editable_copy.reason.as_deref()).unwrap_or("No complete editable drawing."),
        );
    }
    egui::ScrollArea::both().id_salt("lt8_fresh").max_height(height).show(ui, |ui| {
        ui.strong("New drawing against saved programs");
        ui.label(design::secondary(format!(
            "Measured pass  ·  Head-down requests {}  ·  Leads {}  ·  Finishes {}  ·  Measured marks {}",
            f.head_down_requests, f.leads, f.finishes, f.mark_heights
        )));
        if let Some(v) = &f.transfers {
            super::transfer_result(ui, "New drawing", v);
            ui.label(design::secondary(format!(
                "Estimated lifts use the automatic drawing. {}/{} cut blocks match. Check clearance separately.",
                f.estimated_blocks, f.estimated_cuts
            )));
        }
        egui::Grid::new("lt8_fresh_records").spacing([17., 6.]).striped(true).show(ui, |ui| {
            for header in ["Output", "Saved CAM", "Automatic", "Est. lifts", "Measured"] {
                ui.strong(header);
            }
            ui.end_row();
            for (i, name) in ["Main", "Straight trim", "Supports", "Scrap", "Weld pre-clean"].iter().enumerate() {
                ui.label(*name);
                if let Some(o) = v.outputs.get(i) {
                    let (tone, text) = match o.status {
                        "match" => (Tone::Good, "Match"),
                        "not_applicable" => (Tone::Neutral, "Not used"),
                        _ => (Tone::Warning, o.status),
                    };
                    design::badge(ui, tone, text);
                } else {
                    ui.label("Unavailable");
                }
                cell(ui, f.automatic.outputs.get(i));
                cell(ui, f.estimated.outputs.get(i));
                cell(ui, f.measured.outputs.get(i));
                ui.end_row();
            }
        });
        ui.label(design::secondary(concat!(
            "Only generation dates and the support timer are aligned. ",
            "Source only means the new program omits exactly the original path and two IDs."
        )));
        ui.separator();
        detail(ui, "Automatic", &f.automatic);
        detail(ui, "Estimated lifts", &f.estimated);
        detail(ui, "Measured", &f.measured);
    });
}
