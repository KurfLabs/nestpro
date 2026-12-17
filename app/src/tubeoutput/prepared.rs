//! TU603. The inventory describes an internal study. No machine
//! settings or program text are copied into this panel.
use super::{Tone, design, egui, path};
use crate::engine::tubebench::prepared::Check;

// ui-check tube-program inspect_the_first_missing_exit_from_the_package
pub(super) fn show(
    ui: &mut egui::Ui,
    c: &Check,
    program_notices: &[String],
    height: f32,
    cursor: &mut path::Cursor,
) -> bool {
    let mut jump = false;
    egui::ScrollArea::both().id_salt(("lt8_package", &c.draft_sha256)).max_height(height).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(design::heading(ui, "Part package", 17.));
            if c.status == "match" {
                design::badge(ui, Tone::Good, "Internal checks agree");
            } else if c.status == "review" {
                design::badge(ui, Tone::Warning, "Review required");
            } else {
                design::badge(ui, Tone::Warning, "Unverified");
            }
            ui.label(design::secondary("Offline study only  ·  No machine file written"));
        });
        if let Some(x) = &c.contacts
            && x.tilted_contacts + x.unresolved_tilted_contacts > 0
        {
            ui.label(format!(
                "Tilted wall exits    {} found     ·     {} at free toes     ·     {} unresolved",
                x.tilted_contacts, x.tilted_toe_exits, x.unresolved_tilted_contacts
            ));
        }
        if let Some(e) = &c.error {
            design::message(ui, Tone::Warning, &format!("Stopped at {}. {e}", c.stage));
            if let Some([cut, point]) = c.contacts.as_ref().and_then(|x| x.first_unresolved_path) {
                if ui.button("Show missing exit").on_hover_text(format!("Cut {cut}, prepared point {point}")).clicked() {
                    cursor.leave_path();
                    cursor.select_path(false);
                    cursor.cut = cut - 1;
                    cursor.point = point - 1;
                    cursor.jump = None;
                    cursor.show_setup = false;
                    jump = true;
                }
            } else {
                ui.label("Check Part ends and CAM read-back for details.");
            }
        }
        // The study already displays the program's notices below every tab.
        for notice in c.notices.iter().filter(|n| !program_notices.contains(n)) {
            design::message(ui, Tone::Warning, notice);
        }
        if !c.records.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{} records  ·  {} bytes  ·  {} of {} outputs agree  ·  {} of {} index fields checked",
                    c.records.len(),
                    c.draft_bytes,
                    c.matching_outputs,
                    c.outputs,
                    c.checked_fields,
                    c.index_fields
                ));
                if let Some(sha) = c.draft_sha256.get(..12) {
                    ui.label(design::secondary(format!("SHA-256 {sha}"))).on_hover_text(&c.draft_sha256);
                }
            });
            if c.drawing_match {
                ui.label(design::secondary(format!(
                    "Stock  ·  {} heights  ·  {} edges  ·  {} resting planes  ·  {} initial shift rows",
                    c.heights, c.borders, c.planes, c.offset_rows
                )));
            }
            if let Some(tools) = &c.stock_tools {
                let code = |v: Option<i64>| v.map_or_else(|| "auto".into(), |n| n.to_string());
                ui.label(format!(
                    "Stock check  ·  Nozzle {}  ·  Focal extension {}",
                    code(tools.nozzle),
                    code(tools.extension)
                ));
                for (plain, selected) in tools.default_tools.iter().zip(&tools.selected_tools) {
                    let status = |s| match s {
                        "not_applicable" => "not used",
                        "match" => "match",
                        _ => "different",
                    };
                    ui.label(design::secondary(format!(
                        "{}  ·  Selected tools {}  ·  Default tools {}",
                        selected.output,
                        status(selected.status),
                        status(plain.status)
                    )));
                }
            }
            ui.add_space(5.);
            egui::Grid::new(("package_entries", &c.draft_sha256)).striped(true).spacing([18., 4.]).show(ui, |ui| {
                for title in ["Record", "Storage", "Input bytes", "Stored bytes", "SHA-256"] {
                    ui.label(design::caption(ui, title));
                }
                ui.end_row();
                for item in &c.records {
                    ui.label(item.purpose).on_hover_text(format!("Block {}", item.block));
                    ui.label(design::secondary(item.storage));
                    ui.monospace(item.original_bytes.to_string());
                    ui.monospace(item.stored_bytes.to_string());
                    ui.monospace(item.sha256.get(..12).unwrap_or(&item.sha256))
                        .on_hover_text(format!("Stored bytes\n{}", item.sha256));
                    ui.end_row();
                }
            });
            if c.rebuilt_layout {
                ui.add_space(4.);
                ui.label(format!(
                    "Second rebuild  ·  {} payloads and {} lengths match  ·  Same layout",
                    c.matching_payloads, c.matching_sizes
                ));
            }
        }
        ui.add_space(6.);
        ui.separator();
        ui.label(design::heading(ui, "What still needs checking", 15.));
        for text in c.limits {
            ui.label(design::secondary(*text));
        }
    });
    jump
}
