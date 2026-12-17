//! TU352. The change between the ends need not show what happened
//! to a hole. Display the saved numbers beside the actual movement.
use super::{Tone, design, egui, lt8_choice};
use crate::engine::tubebench::Programs;

fn value(v: f64) -> String {
    if v == 0. {
        return "0".into();
    }
    if v.abs() < 1e-6 || v.abs() >= 1e7 {
        return format!("{v:.4e}");
    }
    format!("{v:.6}").trim_end_matches('0').trim_end_matches('.').to_owned()
}
fn limits([lo, hi]: [f64; 2]) -> String {
    if lo == hi { value(lo) } else { format!("{} to {}", value(lo), value(hi)) }
}
fn movement(x: f64, a: f64) -> String {
    let at = |v: f64| if v > 0. { format!("+{}", value(v)) } else { value(v) };
    match (x == 0., a == 0.) {
        (true, true) => "0".into(),
        (true, false) => format!("{}°", at(a)),
        (false, true) => format!("{} mm", at(x)),
        (false, false) => format!("{} mm   {}°", at(x), at(a)),
    }
}

pub(super) fn show(ui: &mut egui::Ui, p: &Programs, height: f32) -> Option<usize> {
    let mut jump = None;
    egui::ScrollArea::vertical().id_salt("lt8_shifts").max_height(height).show(ui, |ui| {
        summary(ui,p);
        egui::ScrollArea::horizontal().id_salt("lt8_shift_columns").show(ui,|ui|{
            egui::Grid::new("lt8_shift_rows").striped(true).num_columns(7)
                .min_col_width(42.).spacing([14.,6.]).show(ui,|ui|{
                    jump=rows(ui,p);
                });
        });
        if p.verification.offsets.applied{
            ui.label(design::secondary("Check the corrected path against the available stock. Saved nesting dimensions refer to the original drawing."));
        }
    });
    jump
}

fn summary(ui: &mut egui::Ui, p: &Programs) {
    let o = &p.verification.offsets;
    ui.horizontal_wrapped(|ui| {
        ui.label(design::heading(ui, "Individual cut shifts", 17.));
        design::badge(
            ui,
            if o.applied { Tone::Warning } else { Tone::Good },
            &format!("{} shifted", design::count(o.shifted_cuts, "cut")),
        );
        ui.label(format!("Between original ends   X {} mm   ·   Turn {}°", value(o.x_mm), value(o.a_deg)));
    });
    if let (Some(low), Some(high), Some(after)) = (o.datum_cut, o.high_cut, o.adjusted_high_cut) {
        ui.label(format!(
            "Datum   Cut {low}   ·   High end   Cut {high}   ·   {} corrected   ·   {} shifted",
            design::count(o.moved_points, "point"),
            design::count(o.shifted_samples, "height sample")
        ));
        if after != high {
            design::message(
                ui,
                Tone::Warning,
                &format!(
                    "Cut {after} now reaches furthest. The reported change between ends still uses cut {high}. Check stock clearance."
                ),
            );
        }
    } else if o.rows == 0 {
        ui.label("The table contains no individual corrections.");
    } else {
        ui.label("The same effective correction applies to every cut. All positions stay as drawn.");
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(design::secondary(format!(
            "{} saved   ·   {} of {} cut roles checked   ·   {} inferred from position",
            design::count(o.rows, "row"),
            o.checked_roles,
            o.cuts.len(),
            o.inferred_ends
        )));
        if let Some(x) = o.group_origin_mm {
            ui.label(design::secondary(format!("Group origin {} mm", value(x))))
                .on_hover_text("Describes the stock group. It does not shift individual cuts.");
        }
    });
    if let Some(initial) = &o.initial {
        if let Some(line) = initial.first_different_line {
            design::message(
                ui,
                Tone::Warning,
                &format!("The initial shift table differs at body line {line}. Check the group origin and cut roles."),
            );
        } else {
            ui.label(design::secondary(format!("Initial table matched  ·  {} regenerated  ·  {} bytes",
                design::count(initial.rows,"row"),initial.generated_bytes)))
                .on_hover_text("The CAM group origin, order, roles and zero shifts reproduced the full table body. The XML header is retained separately.");
        }
    }
    if o.from_later != 0 || o.missing_at_end != 0 {
        ui.label(format!(
            "{} filled from the next entry   ·   {} at the end default to zero",
            design::count(o.from_later, "gap"),
            o.missing_at_end
        ));
    }
    if o.ignored_turns > 0 {
        design::message(
            ui,
            Tone::Warning,
            &format!(
                "Only round tube uses turn corrections. Ignored the turn on {}.",
                design::count(o.ignored_turns, "cut")
            ),
        );
    }
    if o.wrapped_turns > 0 {
        ui.label(format!(
            "{} expressed within one revolution. The correction keeps its sign.",
            design::count(o.wrapped_turns, "turn")
        ));
    }
    ui.add_space(6.);
    ui.label(design::secondary("Choose a cut number to inspect the path. X limits include entry and exit moves."));
}

fn rows(ui: &mut egui::Ui, p: &Programs) -> Option<usize> {
    let o = &p.verification.offsets;
    let mut jump = None;
    for title in ["Path", "Role", "From", "Saved", "Applied", "Original X (mm)", "Final X (mm)"] {
        ui.label(design::heading(ui, title, 13.));
    }
    ui.end_row();
    for (i, c) in o.cuts.iter().enumerate() {
        ui.push_id(i, |ui| {
            if p.trace.get(i).is_some_and(|v| v.number == c.cut) {
                if lt8_choice(ui, "View corrected cut", false, format!("Cut {}", c.cut)) {
                    jump = Some(i);
                }
            } else {
                ui.label(format!("Cut {}", c.cut));
            }
        });
        let basis = if c.role_inferred { "Assigned by end position" } else { "From the original path" };
        let check = if c.role_checked { "Role agrees with the correction table" } else { "No saved role to compare" };
        ui.label(c.role).on_hover_text(format!("{basis}\n{check}"));
        let source = match (c.trim_from_cut, c.row_for_cut) {
            (Some(n), _) => format!("Trim {n}"),
            (_, Some(n)) if n == c.cut => "Own row".into(),
            (_, Some(n)) => format!("Cut {n}"),
            _ => "Default".into(),
        };
        ui.label(source).on_hover_text(
            "Earlier gaps use the next entry. A completed trim supplies the correction for all its pieces.",
        );
        ui.label(movement(c.requested_x_mm, c.requested_a_deg.unwrap_or(0.)));
        let applied = movement(c.x_mm, c.a_deg);
        let detail = if c.moved_points > 0 {
            let sample = c
                .sample_x_mm
                .map(|[a, b]| format!("\nFirst sample X   {} to {} mm", value(a), value(b)))
                .unwrap_or_default();
            format!(
                "{} points   ·   {} travel endpoints   ·   {} turns wrapped{sample}",
                c.moved_points, c.rapid_ends, c.wrapped_turns
            )
        } else {
            "No movement".into()
        };
        if c.moved_points > 0 {
            ui.label(design::heading(ui, applied, 13.).color(super::th().accent_fg)).on_hover_text(detail);
        } else {
            ui.label(design::secondary(applied)).on_hover_text(detail);
        }
        ui.label(limits(c.before_x_mm));
        ui.label(limits(c.after_x_mm));
        ui.end_row();
    }

    jump
}
