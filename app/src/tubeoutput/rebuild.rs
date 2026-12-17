//! TU270. Keep saved inputs, derived records and clocks visible while
//! reviewing the representation of the paired part.
use super::{Tone, design, egui};
use crate::engine::tubebench::rebuild::Rebuild;

fn label(id: &str) -> &str {
    match id {
        "0.1.0.0" => "CAM drawing",
        "0.2.0.0" => "Part index",
        "0.2.100.0" => "Stock profile",
        "0.3.0.0" => "Nesting",
        "0.4.0.0" => "Offsets",
        "0.6.0.0" => "Part messages",
        _ => match id.split_once('.').map(|x| x.1) {
            Some("2.0.0") => "Machine index",
            Some("2.1.1") => "Settings",
            Some("2.1.2") => "Effective options",
            Some("6.0.0") => "Run messages",
            Some("7.0.0") => "Main program",
            Some("8.0.0") => "Straight trim",
            Some("9.0.0") => "Supports",
            Some("10.0.0") => "Scrap",
            Some("11.0.0") => "Weld pre-clean",
            _ => id,
        },
    }
}

pub(super) fn show(ui: &mut egui::Ui, r: &Rebuild, height: f32) {
    egui::ScrollArea::vertical().id_salt("stored_records").max_height(height).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(design::heading(ui, "Stored records", 17.));
            let (tone, label) = match r.status {
                "match" => (Tone::Good, "Rebuild matches"),
                "different" => (Tone::Danger, "Rebuild differs"),
                _ => (Tone::Warning, "Unverified"),
            };
            design::badge(ui, tone, label);
            if let Some(s) = &r.storage {
                ui.label(design::secondary(format!(
                    "{} of {} stored records  ·  {} sizes  ·  {} bytes in file",
                    s.payloads_matched,
                    s.checks.len(),
                    s.original_sizes_matched,
                    s.source_bytes
                )));
            }
        });
        if let Some(e) = &r.error {
            design::message(ui, Tone::Danger, e);
        }
        let Some(s) = &r.storage else { return };
        ui.label("Rebuilt in memory from the saved CAM, nest, stock and settings. No machine file is written.");
        ui.horizontal_wrapped(|ui| {
            design::badge(
                ui,
                if s.layout_matches { Tone::Good } else { Tone::Warning },
                if s.layout_matches { "Layout agrees" } else { "Layout differs" },
            )
            .on_hover_text(format!(
                "SHA-256 after excluding owner text and padding\nSource   {}\nRebuilt  {}",
                s.reference_layout_sha256, s.rebuilt_layout_sha256
            ));
            design::badge(
                ui,
                if s.readback_matches { Tone::Good } else { Tone::Warning },
                if s.readback_matches { "Read-back agrees" } else { "Read-back differs" },
            );
            ui.label(design::secondary(format!(
                "{} owner and padding bytes excluded  ·  {} gzip members  ·  {} XML streams",
                s.ignored_bytes, s.gzip_members, s.xml_streams
            )));
        });
        ui.add_space(6.);
        egui::ScrollArea::horizontal().id_salt("stored_detail").show(ui, |ui| {
            egui::Grid::new("storage_rows").spacing([16., 3.]).striped(true).show(ui, |ui| {
                for title in ["Record", "Source", "Stored bytes", "Original size", "Result"] {
                    ui.strong(title);
                }
                ui.end_row();
                for c in &s.checks {
                    ui.label(label(&c.block)).on_hover_text(format!("Block {}  ·  {} stream(s)", c.block, c.streams));
                    ui.label(match c.origin {
                        "source-xml" => "Repacked XML",
                        "calculated-ends" => "Calculated ends",
                        "index" => "Rebuilt index",
                        "messages" => "Clean run",
                        "initial-offsets" => "Initial shifts",
                        "source-data" => "Saved input",
                        "post" => "Regenerated",
                        _ => "Unknown",
                    });
                    let sizes = |a: usize, b: usize| if a == b { a.to_string() } else { format!("{a} → {b}") };
                    ui.monospace(sizes(c.source_bytes, c.rebuilt_bytes))
                        .on_hover_text("Stored length in bytes, saved → rebuilt");
                    ui.monospace(sizes(c.recorded_size, c.calculated_size))
                        .on_hover_text("Original length before compression, recorded → calculated");
                    let problem = if !c.readback_match {
                        Some("Read-back differs".into())
                    } else if let Some(n) = c.first_difference {
                        Some(format!("Differs at byte {n}"))
                    } else if c.recorded_size != c.calculated_size {
                        Some("Size differs".into())
                    } else {
                        None
                    };
                    if let Some(why) = problem {
                        design::badge(ui, Tone::Danger, &why);
                    } else {
                        ui.colored_label(Tone::Good.colors().1, "Match");
                    }
                    ui.end_row();
                }
            });
        });
        ui.add_space(6.);
        ui.label(format!(
            "{} index fields calculated  ·  {} document and run fields retained",
            r.generated_fields, r.retained_fields
        ));
        ui.label(design::secondary(format!(
            "Kept the record order, {} program date(s){} and {} optional empty XML group(s) from the source.",
            r.program_dates,
            if r.support_timer { " and the support timer" } else { "" },
            s.empty_xml_columns
        )));
    });
}
