//! TU290. Inspect the uncut section at the right end. Select a line
//! to see the two contacts without rotating or editing the part.
use super::{Review, Tone, design, egui, fmt, lt8_choice, th};
use crate::engine::tube::{
    TubePart,
    stock::{Edge, Plane, Review as Stock},
};
use egui::{Align2, Color32, FontId, Sense, Stroke, Vec2, vec2};

impl Review {
    pub fn stock(p: &TubePart) -> Self {
        let stock = Stock::new(p);
        let selected = stock.planes.iter().position(|v| v.angle_deg % 90. != 0.).unwrap_or(0);
        Self::Section(Box::new(stock), selected, None)
    }
}

fn plot(ui: &mut egui::Ui, r: &Stock, plane: Option<&Plane>, edge: Option<&Edge>, size: Vec2) {
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let paint = ui.painter_at(area);
    let t = th();
    let p = r.blank.section;
    let centre = area.center();
    let radius = (size.x.min(size.y) * 0.5 - 18.).max(1.);
    let pos =
        |[y, z]: [f64; 2]| centre + vec2((y / p.outer_radius_mm) as f32, -(z / p.outer_radius_mm) as f32) * radius;
    let color = if t.dark { Color32::from_rgb(100, 158, 205) } else { Color32::from_rgb(122, 164, 196) };
    let focus = if t.dark { Color32::from_rgb(255, 191, 93) } else { Color32::from_rgb(173, 71, 9) };
    paint.rect_filled(area, 6., t.bg);
    let line = |a, b, stroke| {
        paint.line_segment([a, b], stroke);
    };
    let guide = Stroke::new(1., t.border);
    let margin = area.shrink(10.);
    line(margin.left_center(), margin.right_center(), guide);
    line(margin.center_top(), margin.center_bottom(), guide);
    paint.circle_stroke(centre, radius, Stroke::new(1., t.control_edge));
    let stations = r.section.section_view();
    let mut mesh = egui::Mesh::default();
    for &[a, b] in &stations {
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos(a), color);
        mesh.colored_vertex(pos(b), color);
        if i >= 2 {
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    paint.add(egui::Shape::mesh(mesh));
    for pair in stations.windows(2) {
        for side in 0..2 {
            line(pos(pair[0][side]), pos(pair[1][side]), Stroke::new(1., t.text_dim));
        }
    }
    if r.section.shape.is_open() {
        for &[a, b] in stations.first().into_iter().chain(stations.last()) {
            line(pos(a), pos(b), Stroke::new(1., t.text_dim));
        }
    }
    let cog = pos(p.centre_yz_mm);
    if let Some(seat) = plane {
        let [a, b] = seat.contacts_yz_mm.map(pos);
        paint.add(egui::Shape::convex_polygon(vec![a, cog, b], t.accent_fg.gamma_multiply(0.08), Stroke::NONE));
        line(a, cog, Stroke::new(1., t.accent_border));
        line(b, cog, Stroke::new(1., t.accent_border));
        line(a, b, Stroke::new(2.5, t.accent_fg));
        for q in [a, b] {
            paint.circle(q, 4.0, t.card, Stroke::new(2., t.accent_fg));
        }
    }
    for v in [vec2(7., 0.), vec2(0., 7.)] {
        line(centre - v, centre + v, Stroke::new(1.6, t.text_strong));
    }
    paint.circle(cog, 5., focus, Stroke::new(1.4, t.panel));
    if let Some(e) = edge {
        let n = match e.arc {
            Some(a) if a.sweep_deg.abs() == 360. => 160,
            Some(_) => 40,
            None => 1,
        };
        let stroke = Stroke::new(3.5, t.accent_fg);
        let points = (0..=n).map(|k| pos(e.at(k as f64 / n as f64))).collect();
        paint.add(egui::Shape::line(points, stroke));
        if let Some(arc) = e.arc.filter(|a| a.sweep_deg.abs() < 360.) {
            for end in [e.from_yz_mm, e.to_yz_mm] {
                line(pos(arc.centre_yz_mm), pos(end), Stroke::new(1., t.accent_border));
            }
            paint.circle_filled(pos(arc.centre_yz_mm), 2.8, t.accent_fg);
        }
        paint.circle(pos(e.to_yz_mm), 4., t.accent_fg, Stroke::new(1.2, t.panel));
        paint.circle(pos(e.from_yz_mm), 4., t.card, Stroke::new(2., t.accent_fg));
    }
    let label = |xy, anchor, s: &str, c| {
        paint.text(xy, anchor, s, FontId::proportional(12.), c);
    };
    label(margin.left_top(), Align2::LEFT_TOP, "Right end", t.text_dim);
    label(margin.right_top(), Align2::RIGHT_TOP, "+Z ↑", t.text_dim);
    label(margin.right_bottom(), Align2::RIGHT_BOTTOM, "+Y →", t.text_dim);
    paint.circle_filled(margin.left_bottom() + vec2(4., -7.), 3.8, focus);
    label(margin.left_bottom() + vec2(13., 0.), Align2::LEFT_BOTTOM, "Balance", focus);
}

fn figures(ui: &mut egui::Ui, r: &Stock) {
    let p = &r.blank.section;
    let [y, z] = p.centre_yz_mm;
    ui.label(design::heading(ui, "Uncut section", 16.));
    let column = (ui.available_width() * 0.54).max(94.);
    egui::Grid::new("stock_properties").max_col_width(column).spacing([16., 5.]).show(ui, |ui| {
        let mut row = |name: &str, text: String| {
            ui.label(design::secondary(name));
            ui.label(text);
            ui.end_row();
        };
        row("Metal area", format!("{:.3} mm²", p.area_mm2));
        row("Balance  Y / Z", format!("{:.3}  /  {:.3} mm", y, z));
        row("Outer radius", format!("{:.5} mm", p.outer_radius_mm));
        row("360° sample max", format!("{:.5} mm", r.sampled_radius_mm));
        if let Some(m) = r.blank.mass {
            row("Density", format!("{} g/cm³", m.density_g_cm3));
            row("Weight per metre", format!("{:.3} kg/m", m.kg_per_m));
            row(&format!("{} mm blank", fmt(r.length_mm)), format!("{:.3} kg", m.blank_kg));
            row(&format!("{} ordered", r.quantity), format!("{:.3} kg", m.order_kg));
        } else {
            row("Blank length", format!("{} mm", fmt(r.length_mm)));
            row("Weight", "Choose a material with a known density.".into());
        }
    });
}

// TU304. Keep the order and units of the section report. A small
// flat can be too short to pick on the silhouette at normal zoom.
fn edges(ui: &mut egui::Ui, r: &Stock, selected: &mut usize) {
    let outline = &r.outline;
    for (label, offset, ring) in [("Outside", 0, &outline.outside), ("Inside", outline.outside.len(), &outline.inside)]
    {
        if ring.is_empty() {
            continue;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(design::caption(ui, label));
            for i in 0..ring.len() {
                let j = offset + i;
                if lt8_choice(ui, "Section edge", *selected == j, format!("{:02}", j + 1)) {
                    *selected = j;
                }
            }
        });
    }
    let Some(edge) = outline.edges().nth(*selected) else { return };
    let name = if let Some(a) = &edge.arc {
        if a.sweep_deg.abs() == 360. {
            "Circle"
        } else if a.sweep_deg < 0. {
            "Root arc"
        } else {
            "Arc"
        }
    } else {
        "Straight"
    };
    let coord = |[y, z]: [f64; 2]| format!("({y:.5}, {z:.5})");
    ui.add_space(5.);
    ui.label(design::heading(ui, &format!("Edge {}  ·  {name}", *selected + 1), 16.));
    egui::Grid::new("stock_edge_sizes").spacing([14., 5.]).show(ui, |ui| {
        let mut pair = |label: &str, value: String| {
            ui.label(design::secondary(label));
            ui.label(value);
            ui.end_row();
        };
        pair("Length", format!("{:.5} mm", edge.length_mm));
        if let Some(a) = edge.arc {
            pair("Radius", format!("{:.5} mm", a.radius_mm));
            pair("Centre", coord(a.centre_yz_mm));
            pair("Sweep", format!("{}°", fmt(a.sweep_deg)));
        }
        pair("From", coord(edge.from_yz_mm));
        pair("To", coord(edge.to_yz_mm));
    });
}

pub(super) fn show(ui: &mut egui::Ui, r: &Stock, selected: &mut usize, edge: &mut Option<usize>, height: f32) {
    ui.horizontal_wrapped(|ui| {
        ui.label(design::heading(ui, "Stock properties", 19.));
        design::badge(ui, Tone::Info, "Before cutting");
        ui.label(format!("{}  ·  {}  ·  {}", r.name, r.section.label(), r.material));
    });
    ui.horizontal_wrapped(|ui| {
        if lt8_choice(ui, "Balance and weight", edge.is_none(), "Balance and weight".into()) {
            *edge = None;
        }
        if lt8_choice(ui, "Outline edges", edge.is_some(), "Outline edges".into()) && edge.is_none() {
            *edge = Some(r.outline.edges().position(|e| e.arc.is_some_and(|a| a.sweep_deg < 0.)).unwrap_or(0));
        }
    });
    egui::ScrollArea::vertical().id_salt(("stock_detail", edge.is_some())).max_height(height + 90.).show(ui, |ui| {
        let w = ui.available_width();
        if let Some(i) = edge {
            if w >= 645. {
                ui.horizontal_top(|ui| {
                    plot(ui, r, None, r.outline.edges().nth(*i), vec2(w * 0.48, 275.));
                    ui.add_space(6.);
                    ui.vertical(|ui| edges(ui, r, i));
                });
            } else {
                plot(ui, r, None, r.outline.edges().nth(*i), vec2(w, 225.));
                edges(ui, r, i);
            }
            ui.add_space(5.);
            ui.label(format!(
                "Total perimeter  ·  {:.5} mm     ·     {} outside, {} inside",
                r.outline.perimeter_mm,
                r.outline.outside.len(),
                r.outline.inside.len()
            ));
            if r.section.shape.is_open() {
                ui.label(design::secondary(
                    "One outline follows both faces of the metal and closes across the two toes.",
                ));
            }
            ui.label(design::secondary("Positions are (Y, Z) in mm. The hollow dot marks the start of the edge."));
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(design::caption(ui, "Resting line"));
            if r.planes.is_empty() {
                ui.label(design::secondary("Round stock has no preferred flat."));
            }
            for (i, p) in r.planes.iter().enumerate() {
                if lt8_choice(ui, "Resting line", *selected == i, format!("{}°", fmt(p.angle_deg))) {
                    *selected = i;
                }
            }
        });
        ui.add_space(5.);
        let plane = r.planes.get(*selected);
        if w >= 645. {
            ui.horizontal_top(|ui| {
                plot(ui, r, plane, None, vec2(w * 0.48, 255.));
                ui.add_space(6.);
                ui.vertical(|ui| figures(ui, r));
            });
        } else {
            plot(ui, r, plane, None, vec2(w, 225.));
            figures(ui, r);
        }
        if let Some(p) = plane {
            let [[a, b], [c, d]] = p.contacts_yz_mm;
            ui.add_space(5.);
            ui.label(format!("Contacts  (Y, Z)  ·  ({a:.3}, {b:.3})  and  ({c:.3}, {d:.3}) mm"));
            let pair = |[neg, pos]: [f64; 2]| format!("−{}° / +{}°", fmt(neg), fmt(pos));
            ui.label(format!("Contact angles  {}     ·     Outer angles  {}", pair(p.local_deg), pair(p.global_deg)));
            ui.label(design::secondary(concat!(
                "0° faces down, 90° right. The bold line joins the two ",
                "supporting points. The ring shows the outer radius."
            )));
        }
        ui.add_space(3.);
        ui.label(design::secondary(r.note));
    });
}
