//! TU539–545. Review the closest projected clearance and jump to
//! the corresponding station, with one form for drawing or BPF.
use super::{Tone, design, path::Cursor, th};
use crate::engine::{
    tube::{
        Section,
        head::{Assembly, Clearance, Report, Request},
    },
    tubebench, tubelt8,
};
use eframe::egui::{self, Align2, Color32, FontId, Sense, Stroke, vec2};

#[derive(Default)]
pub struct Form {
    pub profile: String,
    pub margin: f64,
    pub error: Option<String>,
    pub index: Option<usize>,
    first: bool,
    pub include_approaches: bool,
    pub show_approaches: bool,
    approach_index: Option<usize>,
    first_approach: bool,
    pub(super) show_stations: bool,
    pub(super) station: Option<usize>,
}
impl Form {
    pub fn request(&self) -> Result<Request, String> {
        let s = self.profile.trim();
        let mut req = Request::parse("report", self.margin, (!s.is_empty()).then_some(s))?;
        req.approaches = self.include_approaches;
        Ok(req)
    }
    // ui-check tube-program review_head_clearance_and_jump_to_the_limiting_station
    fn controls(&mut self, ui: &mut egui::Ui, body: bool) -> (bool, bool) {
        let mut changed = false;
        let mut check = false;
        ui.horizontal_wrapped(|ui| {
            super::copy_field(ui, "Head profile", |ui| {
                changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut self.profile)
                            .desired_width((ui.available_width() - 422.).clamp(114., 296.))
                            .hint_text(if body { "Use target body only" } else { "height:radius, height:radius" }),
                    )
                    .accessible_name("Head profile")
                    .changed();
            });
            super::copy_field(ui, "Head margin", |ui| {
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut self.margin)
                            .range(0.0..=10000.)
                            .speed(0.05)
                            .max_decimals(5)
                            .suffix(" mm"),
                    )
                    .accessible_name("Head margin")
                    .changed();
            });
            changed |= ui.checkbox(&mut self.include_approaches,"Include approaches")
                .on_hover_text("Screen distance stations, incoming gaps and sample poses. The actual controller movement remains unknown.").changed();
            check = ui.button("Check head").clicked();
        });
        if changed || check {
            self.index = None;
            self.approach_index = None;
            self.first_approach = false;
            self.show_approaches = self.include_approaches;
            self.show_stations = false;
            self.station = None;
            self.first = false;
            self.error = None;
        }
        (changed, check)
    }
}

pub(super) fn study(
    ui: &mut egui::Ui,
    r: &mut tubelt8::Review,
    program: &mut usize,
    selected: &mut usize,
    cursor: &mut Cursor,
    height: f32,
) {
    let body = r.programs.first().is_some_and(|p| p.calculated.setting_check.head_body.is_some());
    let (changed, check) = cursor.head.controls(ui, body);
    if changed {
        r.head_check = None
    }
    if check {
        cursor.head.error = cursor.head.request().and_then(|q| r.check_head(&q)).err();
    }
    show(ui, r.head_check.as_ref(), body, Some(&r.section), Some(program), selected, cursor, height);
}
pub(super) fn saved(
    ui: &mut egui::Ui,
    r: &mut tubebench::Programs,
    selected: &mut usize,
    cursor: &mut Cursor,
    height: f32,
) {
    let body = r.verification.calculated.as_ref().is_some_and(|f| f.setting_check.head_body.is_some());
    let (changed, check) = cursor.head.controls(ui, body);
    if changed {
        r.head_check = None
    }
    if check {
        cursor.head.error = cursor.head.request().and_then(|q| r.check_head(&q)).err();
    }
    show(ui, r.head_check.as_ref(), body, r.section.as_ref(), None, selected, cursor, height);
}

// ui-check tube-program review_head_clearance_and_jump_to_the_limiting_station
fn show(
    ui: &mut egui::Ui,
    report: Option<&Report>,
    body: bool,
    s: Option<&Section>,
    program: Option<&mut usize>,
    selected: &mut usize,
    cursor: &mut Cursor,
    height: f32,
) {
    let mut open = None;
    let f = &mut cursor.head;
    egui::ScrollArea::vertical().max_height((height-24.).max(90.)).id_salt("head_check").show(ui,|ui|{
        if let Some(e)=&f.error{design::message(ui,Tone::Warning,e);}
        let (Some(r),Some(s))=(report,s)else{
            ui.add_space(8.);
            ui.label(design::heading(ui,"Measure from the cutting point",16.));
            ui.label("Enter height:radius pairs in mm, separated by commas. Start with the nearest edge of the nozzle. Include the working gap in each height.");
            ui.label("Use two heights for a cylinder or taper. Repeat a height to describe a shoulder. The margin is the extra space required outside this outline.");
            if body{
                ui.label("Leave the profile blank to estimate only the body between the listed target heights. This excludes the nozzle.");
            }else{
                ui.label("The target has no usable body profile. Enter the measurements of the installed assembly.");
            }
            ui.add_space(6.);
            design::message(ui,Tone::Warning,"Checks the entered profile against uncut stock. Include approaches to screen distance stations and sample moves. Controller travel, restart and chuck clearance remain unknown.");
            return;
        };
        if r.approaches.is_some(){
            ui.horizontal(|ui|{
                ui.selectable_value(&mut f.show_approaches,false,"Cuts");
                ui.selectable_value(&mut f.show_approaches,true,"Approaches");
            });
            if f.show_approaches {
                open=approach(ui,f,r,s);
                return;
            }
        }
        ui.horizontal_wrapped(|ui|{
            let flagged=r.cuts_within_margin;
            let tone=if flagged==0{Tone::Info}else{Tone::Warning};
            design::badge(ui,tone,&format!("{flagged} / {} cuts within margin",r.cuts.len()));
            ui.label(format!("{} positions  ·  {} in-cut moves",r.positions,r.intervals));
            ui.label(design::secondary(if r.assembly.from_target{"Target body only"}else{"Entered profile"})).on_hover_ui(|ui|{
                ui.label(r.profile_scope);
                ui.label("Height and radius in mm, nearest first");
                for chunk in r.assembly.rings.chunks(4){
                    ui.monospace(chunk.iter().map(|p|format!("{:.3} : {:.3}",p.height_mm,p.radius_mm)).collect::<Vec<_>>().join("    "));
                }
            });
        });
        let index=f.index.get_or_insert(r.closest_cut_index-1);
        *index=(*index).min(r.cuts.len()-1);
        let mut jump=false;
        ui.horizontal_wrapped(|ui|{
            let old=*index;
            super::copy_field(ui, "Head cut", |ui| {
            egui::ComboBox::from_id_salt("head_cut").width(255.).selected_text(r.cuts[*index].label()).show_ui(ui,|ui|{
                for (i,c) in r.cuts.iter().enumerate(){
                    let marker=if c.first_within.is_some(){" • Check"}else{""};
                    ui.selectable_value(index,i,format!("{}   {:.4} mm{marker}",c.label(),c.closest.geometry.gap_mm));
                }
            });
            });
            if ui.small_button("Closest gap").clicked(){*index=r.closest_cut_index-1;f.first=false;}
            if r.cuts_within_margin>1 && ui.small_button("Next warning").clicked(){
                *index=(1..=r.cuts.len()).map(|j|(*index+j)%r.cuts.len()).find(|&i|r.cuts[i].first_within.is_some()).unwrap_or(*index);
            }
            if *index!=old{f.first=false;}
            if r.cuts[*index].first_within.is_some(){
                ui.checkbox(&mut f.first,"First warning");
            }
            jump=ui.small_button("Open on path").clicked();
        });
        let c=&r.cuts[*index];
        let at=if f.first{c.first_within.as_ref().unwrap_or(&c.closest)}else{&c.closest};
        if jump{open=Some((c.program,c.cut,at.point_in_cut));}
        let g=&at.geometry;
        let details=|ui:&mut egui::Ui|{
            let alert=g.gap_mm<=r.margin_mm;
            let msg=if g.gap_mm==0.{"Possible contact"}else if alert{"Within margin"}else{"Above margin"};
            ui.horizontal(|ui|{
                ui.label(design::heading(ui,format!("{:.4} mm",g.gap_mm),20.));
                design::badge(ui,if alert{Tone::Warning}else{Tone::Info},msg);
            });
            ui.label(design::secondary("Lower bound on gap to uncut stock")).on_hover_text(format!(
                "Projection excess at these rings up to {:.6} mm. Rotation allowance {:.6} mm. Between stations the full hull can reduce the bound further.",g.projection_excess_mm,g.rotation_allowance_mm));
            ui.add_space(4.);
            ui.label(format!("{} face {}  ·  point {}",if at.from_previous{"Move to"}else{"At"},at.face,at.point));
            ui.label(format!("{}  ·  path point {}",at.role,at.point_in_cut));
            let [_,y,z]=g.to.position_mm;
            if at.from_previous{
                ui.label(format!("From {:.2}% to {:.2}% of move",g.fraction[0]*100.,g.fraction[1]*100.));
            }
            let end=if at.from_previous{"To  "}else{""};
            ui.label(format!("{end}Y {y:.3}   Z {z:.3} mm"));
            ui.separator();
            let i=g.first_ring-1;let a=r.assembly.rings[i];let b=r.assembly.rings[i+1];
            ui.label(format!("Height {:.3} to {:.3} mm",a.height_mm,b.height_mm));
            ui.label(format!("Radius {:.3} to {:.3} mm",a.radius_mm,b.radius_mm));
            ui.label(design::secondary(format!("{} and {} within margin",design::count(c.within_positions,"point"),design::count(c.within_intervals,"move"))));
        };
        let width=ui.available_width();
        if width>590.{
            ui.horizontal_top(|ui|{
                plot(ui,width*0.55,s,&r.assembly,g);
                ui.vertical(details);
            });
        }else{
            plot(ui,width,s,&r.assembly,g);
            details(ui);
        }
        ui.label(design::secondary(r.profile_scope));
        ui.label(design::secondary("Estimate for straight tip travel and shortest tool rotation within each cut. Excludes transfers, restart moves, clamps and chuck.")).on_hover_text(r.scope);
    });
    if let Some((p, cut, point)) = open {
        if let (Some(n), Some(which)) = (p, program) {
            *which = n - 1;
        }
        cursor.select_path(p.is_none());
        cursor.show_setup = cursor.head.show_stations;
        cursor.cut = cut - 1;
        cursor.point = point - 1;
        cursor.jump = None;
        *selected = if p.is_none() { 9 } else { 6 };
    }
}

// ui-check tube-program review_head_clearance_and_jump_to_the_limiting_station
fn approach(ui: &mut egui::Ui, f: &mut Form, r: &Report, s: &Section) -> Option<(Option<usize>, usize, usize)> {
    let a = r.approaches.as_ref()?;
    egui::Frame::NONE.show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            let flagged = a.within_margin;
            design::badge(
                ui,
                if flagged == 0 { Tone::Info } else { Tone::Warning },
                &format!("{flagged} / {} within margin", a.items.len()),
            );
            ui.label(format!(
                "{}  ·  {}  ·  {} at sample",
                design::count(a.stations, "station"),
                design::count(a.samples, "sample"),
                design::count(a.turned_samples, "turn")
            ));
        });
        ui.label(design::secondary(format!(
            "{}  ·  {}  ·  {}",
            design::count(a.routes, "route"),
            design::count(a.shifted_starts, "shifted start"),
            design::count(a.unknown_arrivals, "unknown first arrival")
        )))
        .on_hover_text(a.scope);
    });
    let Some(best) = a.closest_approach else {
        ui.label("No known incoming route or height sample. First arrival unknown.");
        return None;
    };
    let index = f.approach_index.get_or_insert(best - 1);
    *index = (*index).min(a.items.len() - 1);
    let mut jump = false;
    ui.horizontal_wrapped(|ui| {
        let was = *index;
        super::copy_field(ui, "Head approach", |ui| {
            egui::ComboBox::from_id_salt("head_approach").width(280.).selected_text(a.items[*index].label()).show_ui(
                ui,
                |ui| {
                    for (i, c) in a.items.iter().enumerate() {
                        let marker = if c.first_within.is_some() { " • Check" } else { "" };
                        ui.selectable_value(
                            index,
                            i,
                            format!("{}   {:.4} mm{marker}", c.label(), c.closest.geometry.gap_mm),
                        );
                    }
                },
            );
        });
        if ui.small_button("Closest approach").clicked() {
            *index = best - 1;
            f.first_approach = false;
        }
        if a.within_margin > 1 && ui.small_button("Next approach warning").clicked() {
            *index = (1..=a.items.len())
                .map(|j| (*index + j) % a.items.len())
                .find(|&i| a.items[i].first_within.is_some())
                .unwrap_or(*index);
        }
        if *index != was {
            f.first_approach = false;
        }
        if a.items[*index].first_within.is_some() {
            ui.checkbox(&mut f.first_approach, "First approach warning");
        }
        jump = ui.small_button("Show approach setup").clicked();
    });
    let item = &a.items[*index];
    let at = if f.first_approach { item.first_within.as_ref().unwrap_or(&item.closest) } else { &item.closest };
    let g = &at.geometry;
    let details = |ui: &mut egui::Ui| {
        ui.horizontal(|ui| {
            ui.label(design::heading(ui, format!("{:.4} mm", g.gap_mm), 20.));
            if g.gap_mm <= r.margin_mm {
                design::badge(ui, Tone::Warning, "Check clearance");
            } else {
                design::badge(ui, Tone::Info, "Above margin");
            }
        });
        ui.label(design::secondary("Estimated lower bound to uncut stock")).on_hover_text(format!(
            "Projection excess up to {:.6} mm. Rotation allowance {:.6} mm.",
            g.projection_excess_mm, g.rotation_allowance_mm
        ));
        ui.strong(at.label());
        if at.direct_sample_entry {
            ui.label("Direct from sample, without a turn in place.");
        }
        if at.from.is_some() {
            ui.label(format!("From {:.2}% to {:.2}% of the interval", g.fraction[0] * 100., g.fraction[1] * 100.));
        }
        let [x, y, z] = g.to.position_mm;
        ui.label(format!("X {x:.3}   Y {y:.3}   Z {z:.3} mm"));
        let i = g.first_ring - 1;
        let lo = r.assembly.rings[i];
        let hi = r.assembly.rings[i + 1];
        ui.label(format!("Height {:.3} to {:.3} mm", lo.height_mm, hi.height_mm));
        ui.label(format!("Radius {:.3} to {:.3} mm", lo.radius_mm, hi.radius_mm));
        if let Some(gap) = item.start_gap_mm {
            let lift = if item.head_down { "Head down" } else { "Lift requested" };
            ui.label(format!("{lift}  ·  {gap:.4} mm to station 0"));
        } else {
            ui.label("First arrival unknown. Sample to entry only.");
        }
        ui.label(design::secondary(format!(
            "{} and {} within margin",
            design::count(item.within_positions, "position"),
            design::count(item.within_intervals, "move")
        )));
    };
    let width = ui.available_width();
    if width > 590. {
        ui.horizontal_top(|ui| {
            plot(ui, width * 0.55, s, &r.assembly, g);
            ui.vertical(details);
        });
    } else {
        plot(ui, width, s, &r.assembly, g);
        details(ui);
    }
    ui.label(design::secondary(r.profile_scope));
    ui.label(design::secondary(
        "Distance stations and sample links only. Actual travel, first arrival and fixtures remain unverified.",
    ))
    .on_hover_text(a.scope);
    if jump {
        f.show_stations = true;
        f.station = at.to.station.or_else(|| at.from.as_ref().and_then(|v| v.station));
        Some((item.program, item.cut, 1))
    } else {
        None
    }
}

fn plot(ui: &mut egui::Ui, width: f32, s: &Section, head: &Assembly, g: &Clearance) {
    let (area, _) = ui.allocate_exact_size(vec2(width, 208.), Sense::hover());
    let paint = ui.painter_at(area);
    let t = th();
    paint.rect_filled(area, 6., t.bg);
    let steel = if t.dark { Color32::from_rgb(100, 158, 205) } else { Color32::from_rgb(100, 149, 190) };
    let tool = if t.dark { Color32::from_rgb(255, 182, 86) } else { Color32::from_rgb(180, 79, 7) };
    let gap = if t.dark { Color32::from_rgb(52, 225, 196) } else { Color32::from_rgb(0, 118, 98) };
    let shapes: Vec<_> = (0..head.rings.len() - 1).map(|i| g.envelope(head, i)).collect();
    let tips = [g.from, g.to].map(|p| [p.position_mm[1], p.position_mm[2]]);
    let mut lo = [-s.width / 2., -s.height / 2.];
    let mut hi = [s.width / 2., s.height / 2.];
    for p in shapes.iter().flatten().chain(&tips) {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let chart = egui::Rect::from_min_max(area.min + vec2(12., 27.), area.max - vec2(12., 10.));
    let scale = (chart.width() as f64 / (hi[0] - lo[0])).min(chart.height() as f64 / (hi[1] - lo[1]));
    let map = |p: [f64; 2]| {
        chart.center()
            + vec2(((p[0] - (lo[0] + hi[0]) / 2.) * scale) as f32, (((lo[1] + hi[1]) / 2. - p[1]) * scale) as f32)
    };
    let mut mesh = egui::Mesh::default();
    for [a, b] in s.section_view() {
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(map(a), steel);
        mesh.colored_vertex(map(b), steel);
        if i >= 2 {
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    paint.add(egui::Shape::mesh(mesh));
    for e in s.stock_outline().edges() {
        let n = if let Some(a) = e.arc { if a.sweep_deg.abs() > 180. { 128 } else { 24 } } else { 1 };
        paint.add(egui::Shape::line(
            (0..=n).map(|i| map(e.at(i as f64 / n as f64))).collect(),
            Stroke::new(1., t.text_dim),
        ));
    }
    for (i, poly) in shapes.iter().enumerate() {
        let points: Vec<_> = poly.iter().rev().copied().map(map).collect();
        let strong = i + 1 == g.first_ring;
        let line = Stroke::new(if strong { 1.8 } else { 1. }, tool);
        if points.len() >= 3 {
            paint.add(egui::Shape::convex_polygon(points, tool.gamma_multiply(if strong { 0.4 } else { 0.14 }), line));
        } else if points.len() == 2 {
            paint.line_segment([points[0], points[1]], line);
        }
    }
    paint.line_segment(tips.map(map), Stroke::new(1., tool));
    let pair = [g.on_envelope_yz_mm, g.on_stock_yz_mm].map(map);
    let marker = if g.gap_mm == 0. { Tone::Danger.colors().1 } else { gap };
    paint.line_segment(pair, Stroke::new(2.5, marker));
    for p in pair {
        paint.circle(p, 3.4, marker, Stroke::new(1.2, t.card));
    }
    let mut x = area.left() + 11.;
    for (name, color) in [("Stock", steel), ("Head", tool), ("Gap", marker)] {
        let p = egui::pos2(x, area.top() + 13.);
        paint.circle_filled(p, 3.4, color);
        x = paint.text(p + vec2(7., 0.), Align2::LEFT_CENTER, name, FontId::proportional(11.5), t.text_strong).right()
            + 16.;
    }
    if area.width() > 260. {
        paint.text(
            area.right_top() + vec2(-10., 14.),
            Align2::RIGHT_CENTER,
            "End view   Y / Z",
            FontId::proportional(11.5),
            t.text_dim,
        );
    }
}
