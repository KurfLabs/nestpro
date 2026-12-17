//! TU375–379. Keep the file's declarations and the tool selection
//! for a particular drawing visible as two separate checks.
use super::{Tone, design, egui, fmt, tubelt8};
use crate::lt8::{SettingCheck, ToolSelection};

pub(super) fn head(ui: &mut egui::Ui, revision: &Option<String>, status: &str, checked: usize, supplied: usize) {
    ui.horizontal_wrapped(|ui| {
        design::badge(ui, if status == "checked" { Tone::Good } else { Tone::Warning }, status);
        if let Some(rev) = revision {
            ui.strong(format!("Hardware {rev}"));
        }
        ui.label(design::secondary(format!("{checked} required values checked  ·  {supplied} settings supplied")));
    });
    if status != "checked" {
        let msg = match status {
            "trim incomplete" => "The part and settings leave a trim tolerance unresolved. Review the trim separately.",
            "unversioned" => {
                "No hardware revision. Review uses legacy defaults. Choose a complete LT8 target to verify the settings."
            }
            _ => "A tool table is empty. Check the declared nozzle and extension lengths before using these estimates.",
        };
        design::message(ui, Tone::Warning, msg);
    }
}

fn fingerprint(ui: &mut egui::Ui, hash: &str) {
    ui.separator();
    ui.label(design::secondary("Settings fingerprint  ·  SHA-256"));
    ui.add(egui::Label::new(egui::RichText::new(hash).monospace().small()).selectable(true).wrap());
}

fn lengths(items: &[f64]) -> String {
    if items.is_empty() {
        return "No rows declared".into();
    }
    format!("{} mm", items.iter().map(|&x| fmt(x)).collect::<Vec<_>>().join("  ·  "))
}

fn mode(tilts: bool, cuts: bool, limit: f64) -> String {
    if cuts {
        format!("3D cutting to {}°", fmt(limit))
    } else if tilts {
        "Tilt head, 3D cutting disabled".into()
    } else {
        "2D head".into()
    }
}

fn line(ui: &mut egui::Ui, title: &str, text: impl Into<String>) {
    ui.label(design::secondary(title));
    ui.label(text.into());
    ui.end_row();
}

pub(super) fn catalogue(ui: &mut egui::Ui, r: &tubelt8::target::Report, height: f32) {
    let c = &r.catalogue;
    ui.horizontal_wrapped(|ui| {
        ui.label(design::heading(ui, "LT8 target", 20.));
        ui.label(design::secondary(match r.machine {
            Some(i) => format!("Machine {i}  ·  Software {}", r.software),
            None => format!("Settings file  ·  Assuming software {}", r.software),
        }));
    });
    head(ui, &c.revision, c.status, c.checked, c.supplied);
    egui::ScrollArea::both().id_salt("lt8_catalogue").max_height(height+74.).show(ui,|ui|{
        ui.set_min_width(ui.available_width().min(730.));
        ui.horizontal_wrapped(|ui|{
            ui.strong(mode(c.tilt_head,c.cutting_3d,c.max_tilt_deg));
            ui.label(format!("  ·  Section limit {} mm  ·  Head to rest {} mm",fmt(c.diameter_limit_mm),fmt(c.head_to_rest_mm)));
        });
        ui.separator();
        egui::Grid::new("lt8_sections").striped(true).spacing([19.,6.]).show(ui,|ui|{
            for title in ["Presentation","Code","Machine list","Trim study","Check before drawing"]{ui.strong(title);}
            ui.end_row();
            for p in &r.presentations{
                ui.label(p.name);
                ui.monospace(p.code.to_string());
                ui.label(match p.listed{Some(true)=>"Listed",Some(false)=>"Disabled",None=>"No list"});
                let (tone,state)=if p.eligible{(Tone::Info,"Available")}else if p.native_trim{(Tone::Neutral,"Disabled")}else{(Tone::Warning,"Turn stock")};
                design::badge(ui,tone,state);
                ui.label(design::secondary(p.instruction));
                ui.end_row();
            }
        });
        ui.separator();
        egui::Grid::new("lt8_tables").max_col_width(535.).spacing([20.,5.]).show(ui,|ui|{
            line(ui,"Material codes",c.materials.join("  ·  "));
            line(ui,"Nozzle table",installed(&r.tools.nozzles));
            line(ui,"Focal extensions",installed(&r.tools.extensions));
            line(ui,"Unload positions",lengths(&c.unload_lengths_mm));
            for (title,set) in [("Part options",&c.part_options),("Cut options",&c.cut_options),("Face options",&c.face_options)]{
                let list=match set{
                    None=>"No list restriction".into(),
                    Some(ids) if ids.is_empty()=>"None enabled".into(),
                    Some(ids)=>ids.iter().map(u32::to_string).collect::<Vec<_>>().join(", "),
                };
                line(ui,title,list);
            }
            line(ui,"Output decimals",format!("Points {}  ·  Vectors {}",c.point_decimals,c.vector_decimals));
        });
        ui.label(design::secondary("The part review checks selected tool codes and any missing drawing tolerances. Mechanical operations are unavailable on this software."));
        fingerprint(ui,&r.settings_sha256);
    });
    design::message(ui, Tone::Warning, r.warning);
}

fn tool_row(ui: &mut egui::Ui, name: &str, selection: &ToolSelection) {
    ui.strong(name);
    ui.label(selection.requested.map_or_else(|| "None".into(), |i| i.to_string()));
    ui.label(selection.code.map_or_else(|| "—".into(), |i| i.to_string()));
    ui.label(selection.row.map_or_else(|| "—".into(), |i| format!("{i} of {}", selection.entries)));
    ui.label(format!("{} mm", fmt(selection.length_mm)));
    ui.label(selection.codes_checked.to_string());
    let tone =
        if matches!(selection.basis, "unlisted" | "estimated" | "fallback") { Tone::Warning } else { Tone::Neutral };
    design::badge(ui, tone, selection.basis);
    ui.end_row();
}

pub(super) fn applied(ui: &mut egui::Ui, c: &SettingCheck, hash: &str, height: f32) {
    head(ui, &c.revision, c.status, c.checked, c.supplied);
    if c.fallback() {
        design::message(
            ui,
            Tone::Warning,
            "Substitute nozzle. The requested code was unavailable, so the first row was selected. Check its code and length.",
        );
    }
    egui::ScrollArea::both().id_salt("lt8_applied").max_height((height - 40.).max(85.)).show(ui, |ui| {
        ui.set_min_width(ui.available_width().min(730.));
        ui.strong("Tool selection");
        egui::Grid::new("lt8_selected").striped(true).spacing([17., 6.]).show(ui, |ui| {
            for name in ["Tool", "Requested", "Active", "Row", "Length", "Codes read", "Selection"] {
                ui.label(design::secondary(name));
            }
            ui.end_row();
            tool_row(ui, "Nozzle", &c.nozzle);
            tool_row(ui, "Extension", &c.extension);
        });
        ui.separator();
        let g = &c.required;
        egui::Grid::new("lt8_details").spacing([18., 6.]).show(ui, |ui| {
            line(
                ui,
                "Stock envelope",
                format!("{} mm  ·  Limit {} mm", fmt(c.section_diameter_mm), fmt(c.diameter_limit_mm)),
            );
            line(
                ui,
                "Head",
                format!(
                    "{}  ·  {} mm to rest  ·  Configuration {}",
                    mode(c.tilt_head, c.cutting_3d, c.max_tilt_deg),
                    fmt(c.head_to_rest_mm),
                    c.head_configuration
                ),
            );
            line(
                ui,
                "Unload positions",
                c.longest_unload_mm.map_or_else(
                    || "No positions declared".into(),
                    |x| format!("{} positions  ·  Longest {} mm", c.unload_positions, fmt(x)),
                ),
            );
            line(ui, "Output decimals", format!("Points {}  ·  Vectors {}", c.point_decimals, c.vector_decimals));
            line(
                ui,
                "Required values",
                format!(
                    "Parameters {}  ·  Hardware {}  ·  Part {}  ·  Cut {}  ·  Face {}",
                    g.parameters, g.hardware, g.part_options, g.cut_options, g.face_options
                ),
            );
            line(ui, "Trim tolerances", format!("{} required from target", c.tolerance_inputs));
        });
        fingerprint(ui, hash);
    });
}

fn installed(rows: &[crate::lt8::ToolRow]) -> String {
    if rows.is_empty() {
        return "No rows declared".into();
    }
    rows.iter()
        .map(|row| {
            let id = row.code.map_or_else(|| "No code".into(), |v| format!("Code {v}"));
            let detail = if row.selectable { String::new() } else { format!(" ({})", row.reason) };
            format!("{id}  ·  {} mm{detail}", fmt(row.length_mm))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn choose_tool(ui: &mut egui::Ui, name: &str, rows: &[crate::lt8::ToolRow], selected: &mut Option<i64>) {
    let label = |code, length| format!("{name} {code}  ·  {} mm", fmt(length));
    let auto = format!("Automatic {}", name.to_ascii_lowercase());
    let text = rows
        .iter()
        .find(|r| r.selectable && r.code == *selected)
        .and_then(|r| r.code.map(|c| label(c, r.length_mm)))
        .unwrap_or_else(|| auto.clone());
    let available = rows.iter().any(|r| r.selectable);
    ui.add_enabled_ui(available, |ui| {
        egui::ComboBox::from_id_salt(("study_tools", name)).width(210.).selected_text(text).show_ui(ui, |ui| {
            if super::lt8_choice(ui, name, selected.is_none(), auto) {
                *selected = None;
            }
            for row in rows.iter().filter(|r| r.selectable) {
                if let Some(code) = row.code
                    && super::lt8_choice(ui, name, *selected == Some(code), label(code, row.length_mm))
                {
                    *selected = Some(code);
                }
            }
        });
    })
    .response
    .on_disabled_hover_text("No selectable code on this target. Open LT8 target to check the tool table.");
}

pub(super) fn choose_tools(ui: &mut egui::Ui, profile: &mut tubelt8::Profile) {
    let t = &profile.tools;
    if t.nozzles.is_empty() && t.extensions.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label("Tools");
        choose_tool(ui, "Nozzle", &t.nozzles, &mut profile.choices.nozzle);
        choose_tool(ui, "Extension", &t.extensions, &mut profile.choices.extension);
    });
    ui.label(design::secondary(
        "One selection for all pieces on the bar and the stock trim. Check the active codes in Target.",
    ));
    ui.separator();
}
