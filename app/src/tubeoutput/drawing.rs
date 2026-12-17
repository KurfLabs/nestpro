//! TU266. A design review can stand alone or accompany the LT8
//! programs. Attach a new comparison without modifying either source.
use super::{App, Tone, design, egui, th, tubeplan};
use crate::engine::{tube::Camera, tubebench::design::Report};

pub(super) fn choose() -> Option<std::path::PathBuf> {
    rfd::FileDialog::new().add_filter("ArTube design", &["artube", "ARTUBE"]).pick_file()
}

#[derive(Clone)]
struct Image {
    source: String,
    size: [usize; 2],
    camera: Camera,
    texture: Result<egui::TextureHandle, String>,
}

// ui-check tube-program inspect_design_dimensions_and_block_a_copy_until_the_conflict_is_cleared
fn preview(ui: &mut egui::Ui, report: &Report, height: f32) {
    let key = ui.scope_id().with("design_preview");
    let image = ui.data(|d| d.get_temp::<Image>(key)).filter(|p| p.source == report.source_sha256);
    let initial = Camera::for_section(report.section.shape);
    let mut camera = image.as_ref().map_or(initial, |img| img.camera);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::click_and_drag());
    if response.dragged_by(egui::PointerButton::Primary) {
        let d = response.drag_delta();
        camera.yaw -= f64::from(d.x) * 0.4;
        camera.pitch = (camera.pitch + f64::from(d.y) * 0.4).clamp(-89., 89.9);
    }
    if response.double_clicked() {
        camera = initial;
    }
    let scale = if response.dragged() { 1. } else { 2. };
    response.on_hover_cursor(egui::CursorIcon::Grab);
    let size = [(scale * rect.width()).round() as usize, (scale * rect.height()).round() as usize];
    let img = image.filter(|p| p.camera == camera && p.size == size).unwrap_or_else(|| {
        let texture = report.preview.raster(camera, size).map(|pixels| {
            let rgba = egui::ColorImage::from_rgba_unmultiplied(size, &pixels);
            ui.ctx().load_texture("Part preview", rgba, egui::TextureOptions::LINEAR)
        });
        Image { source: report.source_sha256.clone(), size, camera, texture }
    });
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6., th().bg);
    match &img.texture {
        Ok(tex) => {
            painter.image(
                tex.id(),
                rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                egui::Color32::WHITE,
            );
            App::tube_axes(ui, &painter, rect, camera);
        }
        Err(e) => {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Preview unavailable",
                egui::FontId::proportional(14.),
                th().warn_fg,
            );
            ui.label(e);
        }
    }
    ui.data_mut(|d| d.insert_temp(key, img));
    ui.label(design::secondary("Drag to turn  ·  Double-click to reset"));
}

fn dimensions(ui: &mut egui::Ui, r: &Report) {
    let a = &r.dimensions;
    let p = &r.preview;
    let compare = r.comparison.as_ref();
    let b = compare.map(|c| &c.bpf_stock);
    egui::Grid::new("design_size").spacing([13., 3.]).show(ui, |ui| {
        for title in ["mm", "Design", "Preview"] {
            ui.strong(title);
        }
        if b.is_some() {
            ui.strong("BPF");
        }
        ui.end_row();
        let mut row = |name: &str, x: f64, y: Option<f64>, z: Option<f64>| {
            ui.label(name);
            ui.monospace(format!("{x:.3}"));
            let field = |ui: &mut egui::Ui, v: Option<f64>| {
                if let Some(v) = v {
                    let color = if (x - v).abs() > r.tolerance_mm { th().danger_fg } else { th().text };
                    ui.label(egui::RichText::new(format!("{v:.3}")).monospace().color(color));
                } else {
                    ui.label(design::secondary("—"));
                }
            };
            field(ui, y);
            if b.is_some() {
                field(ui, z);
            }
            ui.end_row();
        };
        row("Length", a.length_mm, Some(p.size_mm[0]), b.map(|b| b.length_mm));
        row("Width", a.width_mm, Some(p.size_mm[1]), b.map(|b| b.width_mm));
        row("Height", a.height_mm, Some(p.size_mm[2]), b.map(|b| b.height_mm));
        row("Wall", a.wall_mm, None, b.map(|b| b.wall_mm));
        if a.second_wall_mm != 0. || b.is_some_and(|v| v.second_wall_mm != 0.) {
            row("Wall 2", a.second_wall_mm, None, b.map(|b| b.second_wall_mm));
        }
        if a.outside_radius_mm != 0. || b.is_some_and(|v| v.outside_radius_mm != 0.) {
            row("Outside R", a.outside_radius_mm, None, b.map(|b| b.outside_radius_mm));
        }
        if r.section.shape.is_open() || b.is_some_and(|v| v.toe_radius_mm != 0. || v.root_radius_mm != 0.) {
            row("Toe R", a.toe_radius_mm, None, b.map(|b| b.toe_radius_mm));
            row("Root R", a.root_radius_mm, None, b.map(|b| b.root_radius_mm));
        }
    });
    ui.separator();
    if let Some(c) = compare {
        ui.horizontal_wrapped(|ui| {
            if let Some(n) = c.project {
                ui.label(format!("Project {n}"));
            } else {
                ui.label("Unlinked project");
            }
            if c.target_matches {
                design::badge(ui, Tone::Info, "LT8 target agrees");
            }
        });
        ui.label(format!("Design − BPF  {:+.3} mm", c.design_minus_drawing_mm));
        if let Some(span) = c.cut_span_mm {
            ui.label(format!("Programmed span  {span:.3} mm"));
        }
    } else {
        ui.label(format!(
            "{}  ·  {}",
            design::count(r.projects.len(), "CAM project"),
            design::count(p.triangles, "triangle")
        ));
        for project in &r.projects {
            let names = project.targets.iter().map(|t| format!("{} {}", t.family, t.software)).collect::<Vec<_>>();
            let machines = if names.is_empty() { "No targets".into() } else { names.join(", ") };
            ui.label(format!("Project {}   ·   {machines}", project.number));
        }
    }
    ui.label(design::secondary(format!(
        "Material hint  {}  ·  Check within {:.3} mm",
        r.material_hint.unwrap_or("Unknown"),
        r.tolerance_mm
    )));
}

pub(super) fn show(ui: &mut egui::Ui, r: &Report, height: f32) {
    ui.horizontal(|ui| {
        ui.label(design::heading(ui, format!("ArTube {}", r.design_version), 16.));
        ui.add(egui::Label::new(&r.source).truncate())
            .on_hover_text(format!("{}\nSHA-256\n{}", r.source, r.source_sha256));
    });
    egui::ScrollArea::vertical().id_salt("source_drawing").max_height(height).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            design::badge(ui, Tone::Info, &r.section.label());
            if r.preview.matches_drawing {
                design::badge(ui, Tone::Good, "Preview size agrees");
            } else {
                design::badge(ui, Tone::Danger, "Check preview size");
            }
            if let Some(c) = &r.comparison {
                if c.matches() {
                    design::badge(ui, Tone::Good, "Linked dimensions agree");
                } else {
                    design::badge(ui, Tone::Danger, "Copy blocked");
                }
            }
        });
        let w = ui.available_width();
        let h = (height - 123.).clamp(155., 256.);
        ui.add_space(5.);
        if w >= 695. {
            ui.horizontal_top(|ui| {
                let right = if r.comparison.is_some() { 342. } else { 294. };
                ui.vertical(|ui| {
                    ui.set_width(w - right - ui.spacing().item_spacing.x - 3.);
                    preview(ui, r, h);
                });
                ui.vertical(|ui| {
                    ui.set_width(right);
                    dimensions(ui, r);
                });
            });
        } else {
            preview(ui, r, h);
            dimensions(ui, r);
        }
        if let Some(c) = &r.comparison
            && !c.matches()
        {
            design::message(
                ui,
                Tone::Danger,
                &format!(
                    "Check {}. Confirm the intended revision and end dimensions. No cuts have moved.",
                    c.differences.join(", ")
                ),
            );
        }
        ui.label(design::secondary(r.warning));
    });
}

// ui-check tube-program inspect_design_dimensions_and_block_a_copy_until_the_conflict_is_cleared
pub(super) fn compare(ui: &mut egui::Ui, r: &mut tubeplan::Lt8Review, height: f32) {
    ui.horizontal_wrapped(|ui| {
        if ui.button("Choose design…").clicked()
            && let Some(file) = choose()
        {
            let _ = r.check_design(&file);
        }
        if (r.design.is_some() || r.design_error.is_some())
            && ui.button("Remove comparison").on_hover_text("Return to BPF-only review").clicked()
        {
            r.clear_design();
        }
    });
    if let Some(e) = &r.design_error {
        design::message(ui, Tone::Danger, e);
    } else if let Some(report) = &r.design {
        show(ui, report, height);
    } else {
        ui.label("Choose the original .artube design. The app checks its drawing and preview against this BPF.");
        ui.label(design::secondary("The document, CAM project and selected LT8 target must agree. Names can differ."));
    }
}
