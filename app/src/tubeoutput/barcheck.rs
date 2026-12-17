//! TU623. Use one scale for the entire selected bar. A program link
//! opens the corresponding package check, including its start treatment.
use super::{Tone, design, egui, fmt, th, tubelt8};
use egui::{Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use tubelt8::layout::Check;

fn diagram(ui: &mut egui::Ui, c: &Check, length: f64, tail: f64) {
    let (area, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 58.), Sense::hover());
    let paint = ui.painter().with_clip_rect(area);
    let t = th();
    let x = |u: f64| area.left() + area.width() * (u / length) as f32;
    let band = |start: f64, end: f64| {
        Rect::from_min_max(Pos2::new(x(start), area.top() + 1.), Pos2::new(x(end), area.top() + 34.))
    };
    let label = |r: Rect, title: String, color: Color32| {
        let text = paint.layout_no_wrap(title, FontId::proportional(12.), color);
        if text.size().x + 6. < r.width() {
            paint.galley(r.center() - text.size() * 0.5, text, color);
        }
    };
    let free = band(length - tail - c.leftover_mm, length - tail);
    paint.rect_filled(band(0., length), 2, t.control_edge);
    paint.rect_filled(free, 0, t.ok_bg);
    label(free, format!("{} mm free", fmt(c.leftover_mm)), t.ok_fg);
    label(band(length - tail, length), "Tail".into(), t.text);
    for (i, row) in c.rows.iter().enumerate() {
        let r = band(row.front_mm[0], row.front_mm[1]);
        let color = crate::barsui::part_color(row.part - 1);
        let next = c.rows.get(i + 1).map_or(0., |v| v.gain_mm);
        let r = if row.gain_mm > 0. || next > 0. {
            let span = crate::barsui::band::Band::new(r, x(row.front_mm[0] + row.gain_mm), x(row.front_mm[1] - next));
            span.paint(&paint, color, t.panel, false);
            span.label
        } else {
            paint.rect_filled(r, 1, color);
            paint.rect_stroke(r, 1, Stroke::new(1., t.panel), StrokeKind::Inside);
            r
        };
        label(r, format!("#{}   P{}", row.placement, row.program), Color32::WHITE);
    }
    for (at, align, text) in [
        (area.left_bottom(), egui::Align2::LEFT_BOTTOM, "Stock front".into()),
        (area.right_bottom(), egui::Align2::RIGHT_BOTTOM, format!("{} mm  ·  Tail", fmt(length))),
    ] {
        paint.text(at, align, text, FontId::proportional(11.5), t.text_dim);
    }
}
fn span([lo, hi]: [f64; 2]) -> String {
    if (lo - hi).abs() < 0.00001 { fmt(lo) } else { format!("{} – {}", fmt(lo), fmt(hi)) }
}

fn comparisons(ui: &mut egui::Ui, c: &Check) {
    if c.end_pairs.is_empty() {
        return;
    }
    ui.add_space(8.);
    ui.label(design::heading(ui, "Facing mitres and profiles", 15.));
    ui.label(design::secondary(
        "Placed is the saving used on this bar. Samples are estimates at whole degrees, in mm.",
    ));
    egui::Grid::new(("lt8_bar_pairs", &c.layout_sha256)).striped(true).spacing([13., 5.]).show(ui, |ui| {
        for h in ["Programs", "Pairs", "Placed", "Sampled", "Mean extra", "Degrees", "Trial rotation"] {
            ui.label(design::caption(ui, h));
        }
        ui.end_row();
        for p in &c.end_pairs {
            let [a, b] = p.programs;
            ui.label(format!("P{a} → P{b}")).on_hover_text(format!(
                "First at pieces {} and {}",
                p.first_placement,
                p.first_placement + 1
            ));
            ui.label(p.occurrences.to_string());
            ui.label(fmt(p.placed_gain_mm));
            if let Some(f) = p.estimate {
                ui.label(fmt(f.current.gain_mm)).on_hover_text(format!(
                    "Separation tilt over {} mm of wall\nPeak axial reach {} mm\nPast the sampled end {} mm",
                    fmt(f.test_depth_mm),
                    fmt(f.peak_tilt_mm),
                    fmt(f.past_limit_mm)
                ));
                ui.label(fmt(f.current.mean_extra_mm))
                    .on_hover_text("Average additional space above the smallest sampled separation.");
                ui.label(format!("{} / 360", f.common_degrees))
                    .on_hover_text("Only positions occupied by both ends count. Empty sectors are skipped.");
                if let Some(best) = f.best {
                    ui.label(format!("{}°  ·  {} mm", best.rotation_deg, fmt(best.gain_mm))).on_hover_text(format!(
                        "Relative rotation of the first profile in {}° steps. The bar stays as placed.",
                        f.step_deg
                    ));
                } else {
                    ui.label("Fixed").on_hover_text(
                        "Keep the drawn rotation for open profiles, incomplete rows and bars with a weld position.",
                    );
                }
            } else {
                ui.label("No common degrees");
            }
            ui.end_row();
        }
    });
    ui.label(design::secondary("Samples do not change the bar. Check cut width and head clearance separately."));
}

// ui-check tube-bar-review inspect_bar_links_open_the_package_for_each_placement
pub(super) fn show(ui: &mut egui::Ui, r: &tubelt8::Review, c: &Check, height: f32) -> Option<usize> {
    ui.horizontal_wrapped(|ui| {
        ui.label(design::heading(ui, "Bar layout", 17.));
        if c.status == "match" {
            design::badge(ui, Tone::Good, "Internal checks agree");
        } else {
            design::badge(ui, Tone::Warning, "Unverified");
        }
        ui.label(design::secondary("Offline only  ·  No machine file written"));
    });
    if let Some(e) = &c.error {
        design::message(ui, Tone::Warning, &format!("Stopped at {}. {e}", c.stage));
    }
    if c.status == "match"
        && let (Some(m), Some(length)) = (&r.settings, r.stock_length)
    {
        diagram(ui, c, length, m.tail);
        if c.gain_mm > 0. {
            ui.label(design::secondary(format!(
                "Nested mitres save {} mm along the bar. Slants show the saved range.",
                fmt(c.gain_mm)
            )));
        }
        ui.label(format!(
            "Front trim {}  ·  Gaps {}  ·  Free {}  ·  Tail reserve {} mm",
            fmt(m.trim),
            fmt(c.gap_mm),
            fmt(c.leftover_mm),
            fmt(m.tail)
        ));
    }
    let mut chosen = None;
    let scroll = egui::ScrollArea::both().max_height((height - 118.).max(84.)).id_salt(("lt8_bar", &c.layout_sha256));
    scroll.show(ui, |ui| {
        if !c.rows.is_empty() {
            ui.label(design::secondary(
                "Positions from front, offset from tail (mm). Select a program for its package.",
            ));
            ui.add_space(2.);
            egui::Grid::new(("lt8_bar_rows", &c.layout_sha256)).striped(true).spacing([13., 5.]).show(ui, |ui| {
                for v in ["#", "Program", "Start from", "Piece", "Offset", "Gap", "Gain", "Outside", "Inside"] {
                    ui.label(design::caption(ui, v));
                }
                ui.end_row();
                for row in &c.rows {
                    ui.label(row.placement.to_string());
                    if design::named_button(ui, "Show part package", &format!("P{}", row.program)).clicked() {
                        chosen = Some(row.program - 1);
                    }
                    let source = if row.reversed {
                        format!("Reversed · {}", row.start_source)
                    } else {
                        row.start_source.to_string()
                    };
                    ui.label(source).on_hover_text(format!(
                        "{} · Separation at cut {}",
                        r.programs[row.program - 1].name,
                        row.separation_cut
                    ));
                    ui.label(span(row.front_mm)).on_hover_text(format!(
                        "Reserved {} mm\nBevel at start {} mm\nBevel at separation {} mm",
                        span(row.reserved_mm),
                        fmt(row.bevel_allowance_mm[0]),
                        fmt(row.bevel_allowance_mm[1])
                    ));
                    ui.label(fmt(row.tail_offset_mm));
                    ui.label(fmt(row.gap_mm));
                    ui.label(fmt(row.gain_mm));
                    ui.label(span(row.outside_mm));
                    let label = ui.label(span(row.inside_mm));
                    if let Some(x) = row.tilted_wall_mm {
                        label.on_hover_text(format!("Tilted contacts on the inner wall    {} mm", span(x)));
                    }
                    ui.end_row();
                }
            });
            ui.add_space(6.);
            ui.label(format!(
                "Program links {}  ·  Counters {}  ·  Shared starts {}  ·  Surface contacts {}",
                c.linked_programs, c.counters, c.shared_starts, c.contacts
            ));
            if c.bevel_allowance_mm > 0. {
                ui.label(design::secondary(format!(
                    "Bevel allowance    {} mm total     ·     Hover over a piece for its reserved stock.",
                    fmt(c.bevel_allowance_mm)
                )));
            }
            comparisons(ui, c);
            ui.label(design::secondary(format!(
                "Largest position difference {:.6} mm  ·  {} bytes  ·  SHA-256 {}",
                c.max_position_error_mm,
                c.layout_bytes,
                c.layout_sha256.get(..12).unwrap_or_default()
            )))
            .on_hover_text(&c.layout_sha256);
        }
        ui.separator();
        ui.label(design::heading(ui, "Scope of the check", 15.));
        for text in c.limits {
            ui.label(design::secondary(*text));
        }
    });
    chosen
}
