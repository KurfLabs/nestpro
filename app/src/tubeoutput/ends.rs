//! TU371. Inspect the two original cuts in the order the bar is fed.
//! Only draw occupied stations. TL480 allows the same row on both
//! sides of a blank sector without a duplicate record.
use super::{Tone, design, egui, lt8_choice, path, th};
use crate::{
    engine::tubebench::endcheck::{End, Report},
    lt8::trace::Cut,
};
use egui::{Align2, FontId, Rect, Sense, Stroke, pos2, vec2};

fn value(x: f64) -> String {
    if x == 0. {
        return "0".into();
    }
    if x.abs() < 1e-6 {
        return format!("{x:.5e}");
    }
    format!("{x:.6}").trim_end_matches('0').trim_end_matches('.').to_string()
}
fn limits([a, b]: [f64; 2]) -> String {
    if a == b { value(a) } else { format!("{} to {}", value(a), value(b)) }
}
fn angle(x: Option<f64>) -> String {
    x.map_or("—".into(), |d| format!("{}°", value(d)))
}

fn at(e: &End, rows: &[(usize, f64)], degree: usize) -> Option<f64> {
    e.runs.iter().find(|&&[lo, hi]| (lo..=hi).contains(&degree))?;
    let before = rows.partition_point(|&(i, _)| i <= degree);
    Some(rows.get(before.checked_sub(1)?)?.1)
}

fn plot(ui: &mut egui::Ui, e: &End) {
    let tilted = !e.profile_tilt_deg.is_empty() || !e.recorded_tilt_deg.is_empty();
    let extra = if tilted { 52. } else { 0. };
    let (area, response) = ui.allocate_exact_size(vec2(ui.available_width().max(160.), 72. + extra), Sense::hover());
    let t = th();
    let draw = ui.painter_at(area);
    draw.rect_filled(area, 5., t.bg);
    let inner = Rect::from_min_max(area.min + vec2(76., 10.), area.max - vec2(24., 24.));
    let x = |degree: usize| inner.left() + inner.width() * (degree as f32 + 0.5) / 360.;
    let axis = inner.bottom() - extra;
    let [a, b] = e.limits_mm;
    let y = |v: f64| {
        if (a - b).abs() < 1e-8 {
            (inner.top() + axis) * 0.5
        } else {
            axis - (axis - inner.top()) * ((v - a) / (b - a)).clamp(0., 1.) as f32
        }
    };
    let label = |x, y, align, text: String| {
        draw.text(pos2(x, y), align, text, FontId::proportional(11.), t.text_dim);
    };
    for &[lo, hi] in &e.runs {
        let d = inner.width() / 720.;
        let band = Rect::from_min_max(pos2(x(lo) - d, inner.top()), pos2(x(hi) + d, inner.bottom()));
        draw.rect_filled(band, 0., t.accent_soft);
    }
    for d in [0, 90, 180, 270, 359] {
        draw.vline(x(d), inner.y_range(), Stroke::new(1., t.border));
        label(x(d), inner.bottom() + 6., Align2::CENTER_TOP, format!("{d}°"));
    }
    for v in [a, b] {
        label(inner.left() - 8., y(v), Align2::RIGHT_CENTER, value(v));
        draw.hline(inner.x_range(), y(v), Stroke::new(1., t.border));
        if (a - b).abs() < 1e-8 {
            break;
        }
    }
    let mut previous = None;
    for d in 0..360 {
        let Some(v) = at(e, &e.profile, d) else {
            previous = None;
            continue;
        };
        let p = pos2(x(d), y(v));
        if let Some(q) = previous {
            draw.line_segment([q, p], Stroke::new(1.8, t.accent_fg));
        } else if at(e, &e.profile, d + 1).is_none() {
            draw.circle_filled(p, 2., t.accent_fg);
        }
        previous = Some(p);
    }
    // TU830. Plot tool tilt on its own scale. Each run restarts
    // after a gap even when its first value is unchanged.
    if tilted {
        let baseline = axis + 33.;
        let peak = e.peak_tilt_deg.max(0.000001);
        let height = |v: f64| baseline - 17. * (v / peak).clamp(-1., 1.) as f32;
        draw.hline(inner.x_range(), baseline, Stroke::new(1., t.border));
        for a in [peak, 0., -peak] {
            label(inner.left() - 8., height(a), Align2::RIGHT_CENTER, format!("{}°", value(a)));
        }
        let mut previous = None;
        for d in 0..360 {
            let Some(v) = at(e, &e.profile_tilt_deg, d) else {
                previous = None;
                continue;
            };
            let p = pos2(x(d), height(v));
            if let Some(q) = previous {
                draw.line_segment([q, p], Stroke::new(1.7, t.warn_fg));
            } else if at(e, &e.profile_tilt_deg, d + 1).is_none() {
                draw.circle_filled(p, 2., t.warn_fg);
            }
            previous = Some(p);
        }
    }
    for &(d, v) in &e.recorded_profile {
        let same = at(e, &e.profile, d) == Some(v)
            && at(e, &e.profile_tilt_deg, d).unwrap_or(0.) == at(e, &e.recorded_tilt_deg, d).unwrap_or(0.);
        let color = if same { t.ok_fg } else { t.danger_fg };
        draw.circle_filled(pos2(x(d), y(v)), 2., color);
    }
    if let Some(p) = response.hover_pos().filter(|p| inner.contains(*p)) {
        let d = (((p.x - inner.left()) / inner.width() * 360.) as usize).min(359);
        draw.vline(x(d), inner.y_range(), Stroke::new(1., t.text));
        let read = |rows: &[(usize, f64)]| at(e, rows, d).map_or("open".to_string(), |x| format!("{} mm", value(x)));
        let mut tip = format!("{d}°    Calculated X    {}", read(&e.profile));
        if let Some(a) = at(e, &e.profile_tilt_deg, d) {
            tip.push_str(&format!("     Tilt    {}°", value(a)));
        }
        if !e.recorded_profile.is_empty() {
            tip.push_str(&format!("\nSaved X    {}", read(&e.recorded_profile)));
            if tilted && at(e, &e.recorded_profile, d).is_some() {
                tip.push_str(&format!("     Tilt    {}°", value(at(e, &e.recorded_tilt_deg, d).unwrap_or(0.))));
            }
        }
        response.on_hover_text_at_pointer(tip);
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    r: &Report,
    trace: &[Cut],
    shifted: bool,
    cursor: &mut path::Cursor,
    height: f32,
) -> bool {
    let mut jump = false;
    egui::ScrollArea::vertical().id_salt("lt8_end_evidence").max_height(height).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(design::heading(ui, r.description(), 17.));
            let (tone, text) = match r.status {
                "match" if r.packed_match == Some(true) => (Tone::Good, "Packed ends agree"),
                "match" => (Tone::Good, "End fields agree"),
                "estimated" => (Tone::Warning, "Estimated ends"),
                _ => (Tone::Warning, "Review ends"),
            };
            design::badge(ui, tone, text);
        });
        if let Some(problem) = &r.issue {
            design::message(ui, Tone::Warning, problem)
        }
        if shifted {
            design::message(ui, Tone::Warning, "Original ends before cut shifts. Path shows the corrected program.")
        }
        ui.label(format!(
            "Drawing  {} mm     ·     Geometry X  {} mm     ·     Cutting X  {} mm     ·     Span  {} mm",
            value(r.drawing_mm),
            limits(r.geometry_mm),
            limits(r.cut_limits_mm),
            value(r.span_mm)
        ));
        let note = if r.origin == "estimated" {
            "New drawing. Shared cuts and alignment are unconfirmed."
        } else if r.origin == "target" {
            "Type supplied by the selected target. Check both original ends."
        } else {
            "Original CAM. The bar feeds from the high end. X increases from the separation."
        };
        ui.label(design::secondary(note));
        if r.type_alone_loses_start {
            ui.label(design::secondary("Type 3 also covers two shaped ends. Keep the separate square start on this part."));
        }
        egui::ScrollArea::horizontal().id_salt("lt8_end_width").show(ui, |ui| {
            egui::Grid::new("lt8_end_table").striped(true).spacing([18., 6.]).show(ui, |ui| {
                for title in ["End", "Treatment", "Path", "Limits X (mm)", "Tool angle", "Saved angle", "Shared cut"] {
                    ui.label(design::caption(ui, title));
                }
                ui.end_row();
                for (name, e, last) in [("Start", &r.start, false), ("Separation", &r.separation, true)] {
                    ui.strong(name);
                    ui.label(e.treatment);
                    if let Some(n) = e.cut {
                        if let Some(k) = trace.iter().position(|g| g.number == n) {
                            if lt8_choice(ui, "View end cut", false, format!("Cut {n}")) {
                                cursor.select_path(false);
                                cursor.cut = k;
                                cursor.point = if last { trace[k].points.saturating_sub(1) } else { 0 };
                                cursor.jump = None;
                                jump = true;
                            }
                        } else {
                            ui.label(format!("Cut {n}"));
                        }
                    } else {
                        ui.label("Bar");
                    }
                    ui.label(limits(e.limits_mm));
                    ui.label(angle(e.angle_deg));
                    ui.label(angle(e.saved_angle_deg));
                    if let Some(c) = &e.common {
                        let mut info = format!(
                            "{}°   ·   Normal offset {} mm   ·   Axial offset {} mm\nEligibility only. Check the bar for an actual shared cut.",
                            value(c.angle_deg),
                            value(c.normal_offset_mm),
                            value(c.axial_offset_mm)
                        );
                        if let Some(g)=&c.geometry {
                            info.push_str(&format!(
                                "\nInclination {}°   ·   Measured span {} mm\nSpan error {:.7} mm   ·   Normal error {:.7} mm\nNominal wall predicts {} mm gain and {} mm axial offset.",
                                value(g.inclination_deg),value(g.contact_span_mm),g.gain_error_mm,g.normal_error_mm,value(g.nominal_gain_mm),value(g.nominal_axial_mm)
                            ));
                        }
                        let text=format!("{} mm gain",value(c.gain_mm));
                        if c.geometry.as_ref().is_some_and(|g| !g.consistent){
                            ui.colored_label(th().warn_fg,format!("Check {text}")).on_hover_text(info);
                        }else{
                            ui.label(text).on_hover_text(info);
                        }
                    } else {
                        ui.label(if r.status == "match" { "None" } else { "—" });
                    }
                    ui.end_row();
                }
            });
        });
        if let Some(limits_mm) = r.plane_limits_mm {
            ui.label(design::secondary(format!("Long points from the fitted end planes    {} mm", limits(limits_mm))));
        }
        for (name, e) in [("Start", &r.start), ("Separation", &r.separation)] {
            if e.profile.is_empty() {
                continue;
            }
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("{name}   ·   X in mm"));
                ui.label(format!("{} of 360 positions     ·     {} calculated rows", e.positions, e.profile.len()));
                if e.saved_rows > 0 {
                    ui.label(format!("{} of {} saved rows agree", e.equal_rows, e.saved_rows));
                }
                if e.limits_only {
                    ui.label(design::secondary("Only X limits stored. Angles calculated from the path."));
                } else if r.nesting_checked || e.saved_rows > 0 {
                    ui.label(design::secondary(format!("Largest difference {} mm", value(e.max_error_mm))));
                }
            });
            if e.tilted_degrees > 0 {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(th().warn_fg, format!("Tilt at {} positions", e.tilted_degrees));
                    ui.label(format!("Peak {}°     ·     Wall correction up to {} mm", value(e.peak_tilt_deg), value(e.max_shift_mm)));
                    if !e.limits_only && (r.nesting_checked || e.saved_rows > 0) {
                        ui.label(design::secondary(format!("Largest tilt difference {}°", value(e.max_angle_error_deg))));
                    }
                });
            }
            plot(ui, e);
        }
        ui.horizontal_wrapped(|ui| {
            if r.start.positions + r.separation.positions > 0 {
                let tip = if r.index_checked {
                    "Hover for X and tilt. Blank sectors are open. Dots mark saved rows."
                } else {
                    "Hover for X and tilt. Blank sectors are open."
                };
                ui.label(design::secondary(tip));
            }
            if r.nesting_checked {
                let what = if r.index_checked {
                    format!("{} fields checked", r.header_fields)
                } else {
                    "Read back in memory".into()
                };
                ui.label(design::secondary(format!("{what}    ·    {} packed bytes", r.packed_bytes)));
            }
        });
    });
    jump
}
