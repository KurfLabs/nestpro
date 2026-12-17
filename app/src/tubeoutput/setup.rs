//! TU463, TU466–468. Explain a pre-cut request and open its line.
use super::{Tone, design, egui, lt8_choice, path, rest_note, th};
use crate::lt8::{num, setup::Programs, trace::Cut};

pub(super) fn overall(ui: &mut egui::Ui, generated: &Programs, saved: Option<&Programs>) {
    let mut generated_total = generated.main;
    generated_total.add(generated.trim);
    ui.horizontal_wrapped(|ui| {
        ui.strong("Cut settings");
        if generated.complete() {
            design::badge(ui, Tone::Good, "Generated rows checked");
        }
        if saved.is_some_and(Programs::complete) {
            design::badge(ui, Tone::Good, "Saved rows checked");
        }
        ui.label(generated_total.summary());
    });
    for result in std::iter::once(generated).chain(saved) {
        if let Err(e) = result.require() {
            design::message(ui, Tone::Warning, &e);
        }
    }
}

pub(super) fn show(ui: &mut egui::Ui, cut: &Cut, cursor: &mut path::Cursor) -> bool {
    let setup = &cut.setup;
    let t = setup.totals;
    let mut jump = false;
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.label(design::heading(ui, "Before cutting", 16.));
        if t.complete() {
            design::badge(ui, Tone::Good, &format!("{} rows · {} fields checked", t.rows, t.fields));
        }
        ui.label(design::secondary("Choose a line to open the generated program."));
    });
    if let Some(issue) = &setup.issue {
        design::message(ui, Tone::Warning, issue);
    }
    let rest = &cut.steady_rest;
    ui.horizontal_wrapped(|ui| {
        ui.strong(format!("Steady rest {} / {} mm", num(rest.required_mm, 3), num(rest.limit_mm, 3)))
            .on_hover_text(rest_note(rest));
        if let Some(x) = rest.commanded_mm {
            ui.label(format!("Requested {} mm", num(x, 3)));
        } else {
            ui.label("Normal position · no request");
        }
        if let Some(k) = rest.earlier_cut
            && rest.extra_mm > 0.
        {
            ui.colored_label(th().warn_fg, format!("Extra {} mm from cut {k}", num(rest.extra_mm, 3)));
        }
    });
    if let Some(t) = &setup.travel {
        let show=std::mem::take(&mut cursor.head.show_stations);
        approach(ui,t,show,cursor.head.station.take());
    }
    if setup.rows.is_empty() {
        ui.label("Request paths=true for the individual setup fields.");
        return false;
    }
    ui.add_space(4.);
    egui::ScrollArea::horizontal().id_salt("setup_fields").show(ui, |ui| {
        egui::Grid::new("post_setup").striped(true).min_col_width(54.).spacing([17., 3.]).show(ui, |ui| {
            for name in ["Program", "Request", "Field", "Calculated", "Printed"] {
                ui.label(design::caption(ui, name));
            }
            ui.end_row();
            for row in &setup.rows {
                for (i, field) in row.fields.iter().enumerate() {
                    if i == 0 {
                        if lt8_choice(ui, "Setup line", false, format!("Line {}", row.line)) {
                            cursor.jump = Some([row.line, row.line]);
                            jump = true;
                        }
                        ui.strong(row.label).on_hover_text(row.command);
                    } else {
                        ui.label("");
                        ui.label("");
                    }
                    ui.label(field.label);
                    if let Some(value) = field.calculated {
                        ui.monospace(num(value, 6)).on_hover_text(value.to_string());
                    } else {
                        ui.label("—");
                    }
                    let value = egui::RichText::new(&field.printed).monospace().color(th().accent_fg);
                    ui.add(egui::Label::new(value).extend())
                        .on_hover_text(format!("{} · {}", row.command, field.printed));
                    ui.end_row();
                }
            }
        });
    });
    ui.label(design::secondary("The first approach uses a start code of −999. Calculated values show up to six decimals. Hover for full precision. These requests do not confirm the action taken by the control."));
    jump
}

/// TU489. Construction stations belong to the approach request.
/// Playback still follows the commands that were actually written.
fn approach(ui: &mut egui::Ui, travel: &crate::lt8calc::jump::Travel, show: bool, station: Option<usize>) {
    egui::CollapsingHeader::new("Approach travel")
        .id_salt("lt8_jump")
        .open(show.then_some(true))
        .default_open(std::env::args().any(|s|s=="--tube-approach"))
        .show(ui, |ui| {
            let decision = travel.lift;
            ui.horizontal_wrapped(|ui| {
                let label=if decision.head_down {"Head down"} else {"Lift"};
                design::badge(ui, if !decision.head_down && decision.request==10 {Tone::Warning} else {Tone::Neutral}, label);
                ui.label(decision.reason());
                for test in decision.tests.iter().flatten(){
                    ui.label(format!("{} {}° · {} mm sideways",test.basis,num(test.turn_degrees,6),num(test.side_mm,6)))
                        .on_hover_text(format!("Y change {} mm. The half-turn test applies to all sections. The side limit applies above 1° and 5 mm on non-round stock.", num(test.delta_y_mm,6)));
                }
            });
            let Some(p)=travel.route.as_ref() else {
                ui.label("First approach · no distance from an earlier cut.");
                return;
            };
            ui.horizontal_wrapped(|ui| {
                ui.strong(p.note()).on_hover_text(format!("From {}° to {}° · raw turn {:+}°",p.from_turn_degrees,p.to_turn_degrees,p.raw_turn_degrees));
                if p.to_sample{ui.label("To height sample");}
                if p.added_target{ui.label("Extra target point");}
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("High point {} mm at {}°",num(p.peak_height_mm,4),num(p.peak_turn_degrees,4)));
                ui.label(format!("Extra height {} mm",num(p.extra_height_mm,4)));
                ui.label(format!("Start gap {} mm",num(p.start_gap_mm,6)))
                    .on_hover_text("The length starts at station zero. Any gap from the previous exit to that station is excluded.");
            });
            ui.label(design::secondary("These points explain the posted distance. They do not command motion or confirm clearance."));
            if p.stations.is_empty(){
                ui.label("Request paths=true for the individual stations.");
                return;
            }
            egui::ScrollArea::both().id_salt("approach_stations").max_height(174.).auto_shrink([false,true]).show(ui, |ui|{
                egui::Grid::new("lt8_jump_stations").striped(true).min_col_width(32.).spacing([18.,3.]).show(ui,|ui|{
                    for name in ["Point", "Turn °", "X", "Y", "Z", "Stock height", "Travel mm"] {
                        ui.label(design::caption(ui,name));
                    }
                    ui.end_row();
                    for (i,s) in p.stations.iter().enumerate(){
                        let last=i==p.stations.len()-1;
                        let label=if last {format!("{i} · End")} else {i.to_string()};
                        let point=if show && station==Some(i) {
                            let p=ui.strong(format!("› {label}"));p.scroll_to_me(Some(egui::Align::Center));p
                        }else{ui.label(label)};
                        point.on_hover_text(format!("Tool {:?}\nTurned Y / Z (mm) {:?}",s.tool,s.turned_yz_mm));
                        for value in [s.turn_degrees,s.position_mm[0],s.position_mm[1],s.position_mm[2],s.stock_height_mm,s.distance_mm]{
                            ui.monospace(num(value,4)).on_hover_text(value.to_string());
                        }
                        ui.end_row();
                    }
                });
            });
        });
}
