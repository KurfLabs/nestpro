//! TU47. Distinguish the full part envelope from saved nesting gains.
//! The front scale runs opposite to the stored position in a BPX file.

use super::{design, fmt, th, tubebpx::Review};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};

pub(super) fn layout(ui: &mut egui::Ui, r: &Review, index: usize, height: f32) {
    let bar = &r.patterns[index];
    let section = &r.sections[bar.section - 1];
    let t = th();
    let copies = bar.repeat * r.job_repeat;
    ui.label(format!(
        "{} × {} × {} mm  ·  {}  ·  {} mm stock  ·  {} with this layout",
        fmt(section.width),
        fmt(section.height),
        fmt(section.wall),
        section.material,
        fmt(bar.length),
        design::count(copies, "bar")
    ));
    ui.label(design::secondary(match section.align_weld {
        Some(true) => "Weld alignment requested  ·  Verify position",
        Some(false) => "Weld alignment off",
        None => "Weld alignment not recorded",
    }));
    let verified = if bar.distinct_checked { "checked" } else { "calculated" };
    ui.label(design::secondary(format!("{} different parts ({verified})  ·  {} of {} counters checked  ·  {} overlapping pairs in this order",bar.distinct_parts,bar.counters_checked,bar.pieces.len(),r.accounting.axial_overlaps)))
        .on_hover_text("A counter includes this placement and later placements of the same part, before repeating bars. An overlap along the bar does not establish a shared cut.");
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.0), Sense::hover());
    let paint = ui.painter().with_clip_rect(rect);
    let x = |mm: f64| rect.left() + rect.width() * (mm / bar.length) as f32;
    let segment = |a, b| Rect::from_min_max(Pos2::new(x(a), rect.top() + 2.0), Pos2::new(x(b), rect.bottom() - 20.0));
    let caption = |area: Rect, s: &str, color: Color32| {
        let font = FontId::proportional(12.0);
        let galley = paint.layout_no_wrap(s.to_string(), font, color);
        if galley.size().x + 6.0 < area.width() {
            paint.galley(area.center() - galley.size() * 0.5, galley, color);
        }
    };
    paint.rect_filled(segment(0.0, bar.length), 2, t.control_edge);
    let free = segment(bar.length - bar.tail - bar.leftover, bar.length - bar.tail);
    paint.rect_filled(free, 0, t.ok_bg);
    caption(free, &format!("{} mm free", fmt(bar.leftover)), t.ok_fg);
    for (j, p) in bar.pieces.iter().enumerate() {
        let area = segment(p.start, p.end);
        paint.rect_filled(area, 0, crate::barsui::part_color(p.part - 1));
        paint.rect_stroke(area, 0, Stroke::new(1.0, t.panel), egui::StrokeKind::Inside);
        caption(area, &format!("{}    {} mm", j + 1, fmt(p.length)), Color32::WHITE);
        if j > 0 && bar.pieces[j - 1].end > p.start {
            let overlap = segment(p.start, bar.pieces[j - 1].end);
            paint.rect_filled(overlap, 0, Color32::from_rgb(215, 140, 28));
        }
    }
    for (at, align, text) in
        [(rect.left_bottom(), Align2::LEFT_BOTTOM, "Front"), (rect.right_bottom(), Align2::RIGHT_BOTTOM, "Tail")]
    {
        paint.text(at, align, text, FontId::proportional(11.5), t.text_dim);
    }
    ui.label(format!(
        "Front margin {}  ·  Trim {}  ·  Gaps {}  ·  Saved {}  ·  Free {}  ·  Tail {} mm",
        fmt(bar.front_margin),
        fmt(bar.trim),
        fmt(bar.gap),
        fmt(bar.gain),
        fmt(bar.leftover),
        fmt(bar.tail)
    ));
    ui.label(design::secondary(
        "Positions in mm from the front. Offset is from the tail. Amber shows overlap along the bar.",
    ));
    egui::ScrollArea::both().id_salt(("bpx_layout", index)).max_height((height - 85.0).max(64.0)).show(ui, |ui| {
        egui::Grid::new(("bpx_rows", index)).num_columns(9).striped(true).spacing([15.0, 5.0]).show(ui, |ui| {
            for col in ["#", "Part", "From", "To", "Offset", "Gap", "Saved", "Turn", "Left"] {
                ui.label(design::caption(ui, col));
            }
            ui.end_row();
            for (j, p) in bar.pieces.iter().enumerate() {
                let part = &section.parts[p.part - 1];
                ui.label((j + 1).to_string());
                let label = if part.name.is_empty() { format!("Part {}", p.part) } else { part.name.clone() };
                ui.label(label)
                    .on_hover_text(format!("Part {}  ·  {} of {} placed", p.part, part.placed, part.ordered));
                for v in [p.start, p.end, p.offset, p.gap, p.gain] {
                    ui.label(fmt(v));
                }
                ui.label(format!("{}°{}", fmt(p.rotation), if p.reversed { " reversed" } else { "" }));
                let message =
                    if p.counter_checked { "Saved count agrees." } else { "Calculated only. No verified count." };
                let value = p.remaining_placements.to_string();
                if p.counter_checked { ui.label(value) } else { ui.label(design::secondary(value)) }
                    .on_hover_text(format!("{message} Remaining placements of this part before repeating bars."));
                ui.end_row();
            }
        });
    });
}
