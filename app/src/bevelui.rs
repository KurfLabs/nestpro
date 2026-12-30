//! The Bevel panel on the part's drawing screen (MECHANICS BEV1–BEV4): set
//! the angle and the wider face, then click an edge or a hole. Each click goes
//! through the same engine function as the agents' `bevel`
//! (`engine::bevel::apply`); this module only draws the panel, the bottom
//! face, and turns a click into an edge.

use crate::design::{self, Tone};
use crate::engine::bevel::{self, Pick, Wider};
use crate::nest::{Element, Part, P};
use crate::App;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Stroke};

// ui-check part-bevel bevel_edges_from_the_ribbon_and_take_them_off
/// The bottom face of a beveled contour, dashed, and its angles (our own
/// colour).
// ui-style A drawing colour, like cutpanel's and orderpick's
pub const BOTTOM: Color32 = Color32::from_rgb(251, 146, 60);
/// A bevel that can't be cut as it is set.
// ui-style A drawing colour on the black canvas
const FAULT: Color32 = Color32::from_rgb(248, 80, 90);
/// Angles a shop asks for most, one click each.
const COMMON: [f64; 4] = [22.5, 30.0, 37.5, 45.0];

/// The panel's settings, kept while the app runs.
pub struct BevelPanel {
    /// The panel is shown.
    pub open: bool,
    /// Clicks on the part bevel its edges.
    pub picking: bool,
    /// Degrees from upright.
    pub angle: f64,
    pub wider: Wider,
    /// A click takes the whole contour, not the edge alone.
    pub round: bool,
    /// With a hole: every hole of the same shape too.
    pub same: bool,
}

impl Default for BevelPanel {
    fn default() -> Self {
        BevelPanel { open: false, picking: false, angle: 30.0, wider: Wider::Top, round: false, same: false }
    }
}

/// What a click on element `k` bevels, and at which angle: 0, taking the
/// bevel off, when everything it takes has this very bevel already.
fn click(panel: &BevelPanel, part: &Part, elems: &[Element], k: usize) -> Option<(Pick, f64)> {
    let ci = elems.get(k)?.contour;
    let own = |e: &usize| elems[*e].contour == ci;
    let on = bevel::by_element(part);
    let has = |e: usize| on.get(e).copied().flatten().is_some_and(|(a, w)| (a - panel.angle).abs() < 1e-9 && w == panel.wider);
    let (pick, set) = if panel.round {
        (Pick::Round { contours: vec![ci], same: panel.same }, (0..elems.len()).filter(own).all(has))
    } else {
        (Pick::Edges(vec![k]), has(k))
    };
    Some((pick, if set { 0.0 } else { panel.angle }))
}

/// The lines of `bottom_lines`, dashed, on `map`.
pub fn paint_bottoms(painter: &egui::Painter, lines: &[Vec<P>], map: &crate::view::Map, w: f32) {
    for l in lines {
        map.dashed(painter, l, false, Stroke::new(w, BOTTOM), 6.0, 4.0);
    }
}

/// Where the bottom face of a part's beveled contours differs from the
/// drawing (BEV8), as lines in part mm. A contour that can't be cut has none.
pub fn bottom_lines(part: &Part, thickness: f64) -> Vec<Vec<P>> {
    if part.bevels.is_empty() {
        return vec![];
    }
    let geo = part.geometry();
    let mut out: Vec<Vec<P>> = vec![];
    for (ci, b) in bevel::bottoms(part, thickness).into_iter().enumerate() {
        let Some(Ok(pts)) = b else { continue };
        let top = geo.holes.get(ci).unwrap_or(&geo.outline);
        let on_top = |p: P| (0..top.len()).any(|k| crate::partview::seg_dist(p, top[k], top[(k + 1) % top.len()]) < 0.02);
        // An upright edge beside a bevel is longer or shorter at the bottom:
        // cut at the drawing's own corners, only the difference is drawn.
        let mut cuts: Vec<P> = vec![];
        for k in 0..pts.len() {
            let (p, q) = (pts[k], pts[(k + 1) % pts.len()]);
            let d = [q[0] - p[0], q[1] - p[1]];
            let along = |v: &P| ((v[0] - p[0]) * d[0] + (v[1] - p[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-12);
            let mut on: Vec<P> = top.iter().copied().filter(|&v| crate::partview::seg_dist(v, p, q) < 0.02 && along(&v) > 1e-6 && along(&v) < 1.0 - 1e-6).collect();
            on.sort_by(|a, b| along(a).total_cmp(&along(b)));
            cuts.push(p);
            cuts.extend(on);
        }
        let mut line: Vec<P> = vec![];
        for k in 0..cuts.len() {
            let (p, q) = (cuts[k], cuts[(k + 1) % cuts.len()]);
            let same = on_top(p) && on_top(q) && on_top([(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]);
            if same {
                out.extend((line.len() > 1).then(|| std::mem::take(&mut line)));
                line.clear();
                continue;
            }
            if line.is_empty() {
                line.push(p);
            }
            line.push(q);
        }
        out.extend((line.len() > 1).then_some(line));
    }
    out
}

/// Each bevel's angle beside its edge, once for a contour that has the same
/// all round.
fn paint_angles(painter: &egui::Painter, part: &Part, elems: &[Element], map: &crate::view::Map) {
    let on = bevel::by_element(part);
    let contours = elems.iter().map(|e| e.contour + 1).max().unwrap_or(0);
    for ci in 0..contours {
        let own: Vec<usize> = (0..elems.len()).filter(|&k| elems[k].contour == ci).collect();
        let whole = own.iter().all(|&k| on[k].is_some() && on[k] == on[own[0]]);
        for &k in own.iter().take(if whole { 1 } else { usize::MAX }) {
            let Some((angle, _)) = on[k] else { continue };
            let at = map.pt(elems[k].midpoint());
            // ui-style The size the drawing's own numbers have
            let font = FontId::proportional(12.5);
            let text = painter.layout_no_wrap(format!("{angle}°"), font, BOTTOM);
            let rect = Align2::CENTER_CENTER.anchor_size(at, text.size());
            painter.rect_filled(rect.expand2(egui::vec2(4.0, 1.0)), 4, crate::drawing::rgb(crate::drawing::C_BACKGROUND));
            painter.galley(rect.min, text, BOTTOM);
        }
    }
}

/// One beveled contour in the panel's list.
struct Row {
    contour: usize,
    title: String,
    size: String,
}

/// The beveled contours of a part: what each is, its angles and its size on
/// both faces.
fn rows(part: &Part, elems: &[Element], thickness: f64, unit: crate::units::LenUnit) -> Vec<Row> {
    let geo = part.geometry();
    let on = bevel::by_element(part);
    let dims = |pts: &[P]| {
        let b = crate::nest::bbox_of(pts);
        unit.dims(b[2] - b[0], b[3] - b[1], 1)
    };
    bevel::bottoms(part, thickness)
        .into_iter()
        .enumerate()
        .filter_map(|(ci, b)| {
            let b = b?;
            let own: Vec<_> = (0..elems.len()).filter(|&k| elems[k].contour == ci).map(|k| on[k]).collect();
            let mut kinds: Vec<(f64, Wider)> = vec![];
            for x in own.iter().flatten() {
                if !kinds.contains(x) {
                    kinds.push(*x);
                }
            }
            let angles: Vec<String> = kinds.iter().map(|(a, w)| format!("{a}° {}", w.label())).collect();
            let edges = own.iter().flatten().count();
            let part_of = if edges < own.len() { format!(" ({} of {})", edges, design::count(own.len(), "edge")) } else { String::new() };
            let mut name = bevel::contour_name(ci, geo.holes.len());
            name = name.strip_prefix("the ").map(str::to_string).unwrap_or(name);
            name[..1].make_ascii_uppercase();
            // A round contour by its diameter: its points span it at least one way.
            let round = own.len() == 1;
            let across = |pts: &[P]| {
                let b = crate::nest::bbox_of(pts);
                format!("Ø{}", unit.num_dp((b[2] - b[0]).max(b[3] - b[1]), 1))
            };
            let size_of = |pts: &[P]| if round { across(pts) } else { dims(pts) };
            let top = size_of(geo.holes.get(ci).unwrap_or(&geo.outline));
            let size = match b {
                Err(_) => String::new(),
                Ok(pts) if edges == own.len() => format!("Top {top}, bottom {} {}", size_of(&pts), unit.suffix()),
                // Some of its edges: how far each kind of bevel moves them.
                Ok(_) => kinds.iter().map(|(a, w)| format!("{} {} at the bottom", unit.len(thickness * a.to_radians().tan(), 1), if *w == Wider::Top { "less" } else { "more" })).collect::<Vec<_>>().join(", "),
            };
            Some(Row { contour: ci, title: format!("{name}{part_of}  ·  {}", angles.join(", ")), size })
        })
        .collect()
}

impl App {
    /// Another pointer tool was taken up: clicks no longer bevel.
    pub fn bevel_yields(&mut self) {
        if self.cut_panel.painting() || self.order_pick.on.is_some() || self.dv.meas.on || self.dv.zoom_window || self.placing_text || self.dv.modify.is_some() {
            self.bevel_panel.picking = false;
        }
        self.bevel_panel.picking &= self.bevel_panel.open;
    }

    /// Clicks on the part bevel its edges: every other pointer tool goes down.
    fn bevel_pick(&mut self) {
        self.pick_elements();
        self.sel_elems.clear();
        self.bevel_panel.picking = true;
        self.status = "Click an edge to bevel it. Esc stops.".into();
    }

    /// Ribbon → Bevel: show the panel in place of the cut technology one, or
    /// put it away.
    pub fn toggle_bevel_panel(&mut self) {
        if self.bevel_panel.open {
            self.bevel_panel.open = false;
            self.bevel_panel.picking = false;
            return;
        }
        self.cut_panel.open = false;
        self.bevel_panel.open = true;
        self.bevel_pick();
    }

    /// Bevel `pick` of part `i` at `angle` (0 takes it off), as one undo step.
    fn bevel_apply(&mut self, i: usize, pick: &Pick, angle: f64) {
        let mut next = self.parts[i].clone();
        match bevel::apply(&mut next, pick, angle, self.bevel_panel.wider) {
            Ok(said) => self.set_bevels(i, next.bevels, said),
            Err(why) => self.status = why,
        }
    }

    /// Give part `i` these bevels (one undo step) and say what was done, and
    /// what stops them from being cut.
    fn set_bevels(&mut self, i: usize, bevels: Vec<bevel::Bevel>, said: String) {
        if self.parts[i].bevels != bevels {
            self.checkpoint();
            self.parts[i].bevels = bevels;
            // BEV11: the nest was made without room for a new bevel.
            self.stale |= !self.result.sheets.is_empty() && bevel::nest_note(&self.parts, &self.spec).is_some();
            self.refresh();
        }
        self.status = said;
    }

    /// While the panel's clicks bevel: the edge under the pointer lights up, a
    /// click bevels it, a click on one that has this very bevel takes it off.
    /// Esc stops.
    pub fn bevel_canvas(&mut self, ui: &egui::Ui, resp: &egui::Response, painter: &egui::Painter, i: usize, elems: &[Element], map: &crate::view::Map, at: Option<(Pos2, P)>, half: f64) {
        if design::workspace_keys(ui.ctx()) && ui.input(|x| x.key_pressed(egui::Key::Escape)) {
            self.bevel_panel.picking = false;
            self.status.clear();
            return;
        }
        let Some(k) = at.and_then(|(_, w)| crate::partview::capture(elems, w, half)) else { return };
        let ci = elems[k].contour;
        for e in elems.iter().enumerate().filter(|(j, e)| *j == k || (self.bevel_panel.round && e.contour == ci)).map(|x| x.1) {
            map.line(painter, &e.pts, false, Stroke::new(5.0, crate::ui_parts::with_alpha(BOTTOM, 150)));
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        // ui-check part-bevel bevel_edges_from_the_ribbon_and_take_them_off
        if resp.clicked() {
            if let Some((pick, angle)) = click(&self.bevel_panel, &self.parts[i], elems, k) {
                self.bevel_apply(i, &pick, angle);
            }
        }
    }

    /// The part's bevels on its drawing: the bottom face dashed, the angles,
    /// and in red the contours that can't be cut as they are set.
    pub fn paint_bevels(&self, painter: &egui::Painter, i: usize, elems: &[Element], plan: &crate::cnc::SheetPlan, map: &crate::view::Map) {
        let part = &self.parts[i];
        if part.bevels.is_empty() {
            return;
        }
        paint_bottoms(painter, &bottom_lines(part, self.spec.thickness), map, 1.5);
        for (_, ci, _) in &plan.bevel_issues {
            for e in elems.iter().filter(|e| e.contour == *ci) {
                map.line(painter, &e.pts, false, Stroke::new(2.5, FAULT));
            }
        }
        paint_angles(painter, part, elems, map);
    }

    // ui-check part-bevel bevel_edges_from_the_ribbon_and_take_them_off
    /// The Bevel panel. False when its ✖ was clicked.
    pub fn bevel_panel_body(&mut self, ui: &mut egui::Ui) -> bool {
        crate::ui_parts::pane_header(ui, "Bevel");
        let head = egui::Rect::from_min_size(ui.min_rect().left_top(), egui::Vec2::new(ui.available_width(), 24.0));
        let close = ui.put(egui::Rect::from_center_size(head.right_center() - egui::Vec2::new(14.0, 0.0), egui::Vec2::splat(20.0)), egui::Button::new("✖").small().frame(false));
        let open = !close.accessible_name("Close the bevel panel").on_hover_text("Close the bevel panel").clicked();
        let Some(i) = self.shown_part() else { return open };
        let tilts = crate::ct1::for_spec(&self.spec).head_tilt;
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt("bevel_panel").auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(6, 1)).show(ui, |ui| {
                if tilts <= 0.0 {
                    design::message(ui, Tone::Warning, "This machine is set to cut upright only.");
                    // ui-check settings-tilting-head a_machine_that_cuts_upright_sends_you_to_its_tilting_head
                    if ui.button("Set the tilting head…").on_hover_text("Settings → Machines → Tilting head").clicked() {
                        self.open_settings_at(crate::settings_ui::Section::Machines, "Machine");
                    }
                }
                self.bevel_settings(ui);
                ui.add_space(4.0);
                self.bevel_list(ui, i);
            });
        });
        open
    }

    /// The panel's angle, wider face and what a click takes.
    fn bevel_settings(&mut self, ui: &mut egui::Ui) {
        let mut pick = false;
        design::inset(ui, "", |ui| {
            // ui-check part-bevel bevel_edges_from_the_ribbon_and_take_them_off
            let b = &mut self.bevel_panel;
            ui.horizontal(|ui| {
                ui.label(design::caption(ui, "Angle from upright"));
                ui.add(egui::DragValue::new(&mut b.angle).range(1.0..=bevel::MAX_ANGLE).speed(0.25).custom_formatter(|v, _| format!("{}", (v * 100.0).round() / 100.0)).suffix("°")).accessible_name("Bevel angle");
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for a in COMMON {
                    if ui.selectable_label(b.angle == a, format!("{a}°")).clicked() {
                        b.angle = a;
                    }
                }
            });
            ui.add_space(4.0);
            ui.label(design::caption(ui, "Wider on the"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut b.wider, Wider::Top, "Top").on_hover_text("The drawing is the top face. A part gets smaller towards the bottom; a hole gets a countersink.");
                ui.selectable_value(&mut b.wider, Wider::Bottom, "Bottom").on_hover_text("The drawing is the top face. A part or a hole gets bigger towards the bottom.");
            });
            ui.add_space(4.0);
            ui.label(design::caption(ui, "A click bevels"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut b.round, false, "One edge");
                ui.selectable_value(&mut b.round, true, "All round");
            });
            ui.add_enabled(b.round, egui::Checkbox::new(&mut b.same, "Matching holes too")).on_hover_text("Every hole of the same shape gets the bevel");
            ui.add_space(4.0);
            if b.picking {
                ui.label(design::secondary("Click an edge on the part. Click it again to take the bevel off."));
            } else {
                pick = design::primary(ui, "Pick edges", true).on_hover_text("Click edges on the part to bevel them (Esc stops)").clicked();
            }
        });
        if pick {
            self.bevel_pick();
        }
    }

    /// The part's beveled contours, what stops them, and taking them off.
    fn bevel_list(&mut self, ui: &mut egui::Ui, i: usize) {
        let elems = self.part_plans.elements(&self.parts[i]);
        let list = rows(&self.parts[i], &elems, self.spec.thickness, self.cfg.nesting.units);
        let lost = bevel::lost_text(&self.parts[i]);
        if self.parts[i].bevels.is_empty() {
            return;
        }
        let plan = self.part_plans.plan(&self.parts, i, &self.spec);
        let mut off = None;
        let mut clear = false;
        let mut drop = false;
        design::inset(ui, "On this part", |ui| {
            for r in &list {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // ui-check part-bevel-refused bevel_edges_from_the_ribbon_and_take_them_off
                        if ui.small_button("✖").on_hover_text("Take this bevel off").accessible_name(format!("Take off {}", r.title)).clicked() {
                            off = Some(r.contour);
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(&r.title).wrap()));
                    });
                });
                if !r.size.is_empty() {
                    ui.add(egui::Label::new(design::secondary(&r.size)).wrap());
                }
                if let Some((_, _, why)) = plan.bevel_issues.iter().find(|x| x.1 == r.contour) {
                    design::message(ui, Tone::Danger, &sentence(why));
                }
            }
            if let Some(why) = &lost {
                design::message(ui, Tone::Danger, &sentence(why));
            }
            if let Some(note) = bevel::left_out(&self.parts[i]) {
                design::message(ui, Tone::Info, &note);
            }
            design::actions(ui, |ui| {
                // ui-check part-bevel-refused bevel_edges_from_the_ribbon_and_take_them_off
                drop = lost.is_some() && ui.button("Remove lost bevels").clicked();
                clear = design::danger(ui, "Clear bevels").on_hover_text("Take every bevel off this part (Ctrl+Z brings them back)").clicked();
            });
        });
        if let Some(ci) = off {
            self.bevel_apply(i, &Pick::Round { contours: vec![ci], same: false }, 0.0);
        }
        if drop {
            let mut next = self.parts[i].clone();
            let n = bevel::drop_lost(&mut next);
            self.set_bevels(i, next.bevels, format!("{} taken off '{}'.", design::count(n, "lost bevel"), next.name));
        }
        if clear {
            let said = format!("Bevels taken off '{}'.", self.parts[i].name);
            self.set_bevels(i, vec![], said);
        }
    }
}

/// A reason as a sentence of its own.
fn sentence(s: &str) -> String {
    let mut c = s.chars();
    let first = c.next().map(|x| x.to_uppercase().to_string()).unwrap_or_default();
    format!("{first}{}{}", c.as_str(), if s.ends_with('.') { "" } else { "." })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nest::elements_of;

    /// The window with the made-up bend plate opened, 10 mm thick, and the
    /// Bevel panel out.
    fn app() -> App {
        let mut a = crate::cutpanel::tests::app_with_plate();
        a.spec.thickness = 10.0;
        a.open_part(0);
        a.toggle_bevel_panel();
        a
    }

    /// The plate's elements, a hole's, and an edge of its outside.
    fn plate(a: &App) -> (Vec<Element>, usize, usize) {
        let e = elements_of(&a.parts[0].geometry());
        let outside = a.parts[0].geometry().holes.len();
        let hole = e.iter().position(|x| x.contour == 1).unwrap();
        let edge = e.iter().position(|x| x.contour == outside).unwrap();
        (e, hole, edge)
    }

    #[test]
    fn a_click_bevels_an_edge_and_the_same_click_takes_it_off() {
        // BEV1, BEV2: each click one undo step.
        let mut a = app();
        assert!(a.bevel_panel.open && a.bevel_panel.picking && !a.cut_panel.open);
        let (e, _, edge) = plate(&a);
        let press = |a: &mut App| {
            let (pick, angle) = click(&a.bevel_panel, &a.parts[0], &e, edge).unwrap();
            a.bevel_apply(0, &pick, angle);
        };
        press(&mut a);
        assert_eq!(bevel::by_element(&a.parts[0])[edge], Some((30.0, Wider::Top)));
        assert!(a.status.contains("30° bevel on one edge"), "{}", a.status);
        // Another angle changes it, it isn't taken off.
        a.bevel_panel.angle = 22.5;
        press(&mut a);
        assert_eq!(bevel::by_element(&a.parts[0])[edge], Some((22.5, Wider::Top)));
        press(&mut a);
        assert!(a.parts[0].bevels.is_empty(), "{}", a.status);
        a.undo();
        assert_eq!(bevel::by_element(&a.parts[0])[edge], Some((22.5, Wider::Top)));
        a.undo();
        assert_eq!(bevel::by_element(&a.parts[0])[edge], Some((30.0, Wider::Top)));
        a.undo();
        assert!(a.parts[0].bevels.is_empty());
    }

    #[test]
    fn all_round_with_matching_holes_takes_the_four_equal_holes() {
        let mut a = app();
        let (e, hole, _) = plate(&a);
        a.bevel_panel.round = true;
        a.bevel_panel.same = true;
        let (pick, angle) = click(&a.bevel_panel, &a.parts[0], &e, hole).unwrap();
        a.bevel_apply(0, &pick, angle);
        let on = bevel::by_element(&a.parts[0]);
        assert_eq!(e.iter().zip(&on).filter(|(_, b)| b.is_some()).map(|(x, _)| x.contour).collect::<Vec<_>>(), vec![1, 2, 3, 4], "{}", a.status);
        let list = rows(&a.parts[0], &e, 1.0, crate::units::LenUnit::Mm);
        assert_eq!((list.len(), list[0].title.as_str(), list[0].size.as_str()), (4, "Hole 2  ·  30° top", "Top Ø12, bottom Ø10.8 mm"));
    }

    #[test]
    fn the_bottom_is_drawn_only_where_it_differs_from_the_top() {
        // BEV8: one beveled edge draws that edge's bottom, not the whole outside.
        let mut a = app();
        let (e, _, edge) = plate(&a);
        assert!(bottom_lines(&a.parts[0], 10.0).is_empty());
        a.bevel_apply(0, &Pick::Edges(vec![edge]), 30.0);
        let lines = bottom_lines(&a.parts[0], 10.0);
        let drawn: f64 = lines.iter().flat_map(|l| l.windows(2)).map(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1])).sum();
        assert!(!lines.is_empty() && drawn < e[edge].length + 25.0, "{drawn} mm for an edge of {}", e[edge].length);
        let list = rows(&a.parts[0], &e, 10.0, crate::units::LenUnit::Mm);
        assert_eq!(list[0].size, "5.8 mm less at the bottom");
        // The upright slope beside it runs on 8.2 mm further at the bottom:
        // only that end is drawn, not the 70.7 mm the two faces share.
        let outline = vec![[0.0, 0.0], [200.0, 0.0], [200.0, 100.0], [150.0, 100.0], [100.0, 50.0], [0.0, 50.0]];
        let geo = crate::dxf::CustomGeo { w: 200.0, h: 100.0, contours: vec![crate::dxf::Contour { pts: outline.clone(), closed: true, state: Default::default(), quality: None }], outline, ..Default::default() };
        let mut p = Part::from_geo("DEMO-SLOPE".into(), geo, 1, 0);
        let e = elements_of(&p.geometry());
        let ledge = e.iter().position(|e| (e.midpoint()[0] - 50.0).abs() < 1.0 && (e.midpoint()[1] - 50.0).abs() < 1.0).unwrap();
        bevel::apply(&mut p, &Pick::Edges(vec![ledge]), 30.0, Wider::Top).unwrap();
        let lines = bottom_lines(&p, 10.0);
        let drawn: f64 = lines.iter().flat_map(|l| l.windows(2)).map(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1])).sum();
        assert!((drawn - (94.2 + 8.2)).abs() < 0.5, "{drawn} mm: {lines:?}");
    }

    #[test]
    fn another_pointer_tool_ends_beveling_and_the_paint_panel_makes_room() {
        let mut a = app();
        a.dv.meas.on = true;
        a.bevel_yields();
        assert!(!a.bevel_panel.picking && a.bevel_panel.open);
        a.bevel_pick();
        assert!(a.bevel_panel.picking && !a.dv.meas.on);
        a.cut_panel.open = true;
        a.toggle_bevel_panel();
        assert!(!a.bevel_panel.open && !a.bevel_panel.picking);
        a.toggle_bevel_panel();
        assert!(a.bevel_panel.open && !a.cut_panel.open);
    }

    /// The real window, driven by the pointer and typing.
    struct Screen {
        ctx: egui::Context,
        nodes: Vec<(egui::accesskit::NodeId, egui::accesskit::Node)>,
        time: f64,
    }

    impl Screen {
        fn new(a: &mut App) -> Screen {
            let mut s = Screen { ctx: egui::Context::default(), nodes: vec![], time: 0.0 };
            s.ctx.enable_accesskit();
            for _ in 0..10 {
                s.frame(a, vec![]);
            }
            s
        }

        fn frame(&mut self, a: &mut App, events: Vec<egui::Event>) {
            self.time += 0.1;
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1440.0, 880.0))), time: Some(self.time), events, ..Default::default() };
            let mut out = self.ctx.run_ui(input, |ui| a.desktop_frame(ui));
            out.textures_delta.clear();
            self.nodes = out.platform_output.accesskit_update.unwrap().nodes;
        }

        fn click(&mut self, a: &mut App, pos: Pos2) {
            self.frame(a, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.frame(a, vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }]);
            }
            for _ in 0..6 {
                self.frame(a, vec![]);
            }
        }

        /// Where the last control drawn with this name is.
        fn find(&self, what: &str) -> Pos2 {
            let named = |n: &egui::accesskit::Node| n.label().is_some_and(|l| l.replace('\n', " ") == what);
            let r = self.nodes.iter().rev().filter(|(_, n)| named(n)).find_map(|(_, n)| n.bounds()).unwrap_or_else(|| panic!("no {what}"));
            egui::pos2((r.x0 + r.x1) as f32 / 2.0, (r.y0 + r.y1) as f32 / 2.0)
        }

        fn press(&mut self, a: &mut App, what: &str) {
            let at = self.find(what);
            self.click(a, at);
        }

        fn type_in(&mut self, a: &mut App, what: &str, text: &str) {
            self.press(a, what);
            self.frame(a, vec![egui::Event::Text(text.into())]);
            self.key(a, egui::Key::Enter);
        }

        fn key(&mut self, a: &mut App, key: egui::Key) {
            for pressed in [true, false] {
                self.frame(a, vec![egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE }]);
            }
            for _ in 0..4 {
                self.frame(a, vec![]);
            }
        }

        /// Click the middle of element `e` on the part's drawing.
        fn click_edge(&mut self, a: &mut App, e: &Element) {
            let f = a.part_frame.unwrap();
            self.click(a, f.view.map(f.rect).pt(e.midpoint()));
        }
    }

    /// The bend plate open on an OMAX waterjet, its head's lean as given.
    fn on_a_waterjet(tilt: f64) -> App {
        let mut a = App::new(Some("demo.png".into()));
        a.parts = vec![crate::cutpanel::tests::bend_plate()];
        a.parts[0].qty = 1;
        let k = a.cfg.active_machine;
        a.cfg.machines[k].output = crate::settings::Output::Omax;
        a.cfg.machines[k].kind = crate::machine::MachineKind::Waterjet;
        a.cfg.machines[k].head_tilt = tilt;
        a.spec.machine = crate::machine::MachineKind::Waterjet;
        a.spec.thickness = 2.0;
        // The machine as Settings installs it, on this test's thread only.
        crate::ct1::set_thread_active(Some(crate::ct1::MachineTech { head_tilt: tilt, ..Default::default() }));
        a.applied_machine = Some(a.cfg.machine());
        a.run_nesting();
        a.open_part(0);
        a.tab = crate::Tab::Technology;
        a
    }

    #[test]
    fn bevel_edges_from_the_ribbon_and_take_them_off() {
        let mut a = on_a_waterjet(59.0);
        let mut s = Screen::new(&mut a);
        s.press(&mut a, "Cut technology");
        s.press(&mut a, "Bevel");
        assert!(a.bevel_panel.open && a.bevel_panel.picking);
        let (e, hole, edge) = plate(&a);
        // Type an angle, pick the face, click an edge of the outside.
        s.type_in(&mut a, "Bevel angle", "25");
        s.press(&mut a, "Bottom");
        assert_eq!((a.bevel_panel.angle, a.bevel_panel.wider), (25.0, Wider::Bottom));
        s.click_edge(&mut a, &e[edge]);
        assert_eq!(bevel::by_element(&a.parts[0])[edge], Some((25.0, Wider::Bottom)), "{}", a.status);
        // A countersink on the four equal holes: 30° from its button.
        s.press(&mut a, "30°");
        s.press(&mut a, "Top");
        s.press(&mut a, "All round");
        s.press(&mut a, "Matching holes too");
        s.click_edge(&mut a, &e[hole]);
        let holes = |a: &App| bevel::by_element(&a.parts[0]).iter().filter(|b| **b == Some((30.0, Wider::Top))).count();
        assert_eq!(holes(&a), 4, "{}", a.status);
        assert!(a.part_plans.plan(&a.parts, 0, &a.spec).bevel_issues.is_empty(), "{:?}", a.part_plans.plan(&a.parts, 0, &a.spec).bevel_issues);
        // One hole off from the list; the panel names each.
        s.press(&mut a, "Take off Hole 2  ·  30° top");
        assert_eq!(holes(&a), 3, "{}", a.status);
        // Esc stops: a click then picks an element as always.
        s.key(&mut a, egui::Key::Escape);
        assert!(a.bevel_panel.open && !a.bevel_panel.picking);
        s.click_edge(&mut a, &e[hole]);
        assert!(holes(&a) == 3 && !a.sel_elems.is_empty());
        s.press(&mut a, "Pick edges");
        assert!(a.bevel_panel.picking && a.sel_elems.is_empty());
        // Every one off, and back with one undo.
        s.press(&mut a, "Clear bevels");
        assert!(a.parts[0].bevels.is_empty());
        a.undo();
        assert_eq!(a.parts[0].bevels.len(), 4);
        s.press(&mut a, "Close the bevel panel");
        assert!(!a.bevel_panel.open);
    }

    #[test]
    fn a_machine_that_cuts_upright_sends_you_to_its_tilting_head() {
        // BEV3: the panel says so, opens the machine's settings, and one tick
        // there lets it cut the bevel.
        let mut a = on_a_waterjet(0.0);
        a.toggle_bevel_panel();
        let mut s = Screen::new(&mut a);
        let (_, _, edge) = plate(&a);
        a.bevel_apply(0, &Pick::Edges(vec![edge]), 30.0);
        assert_eq!(a.part_plans.plan(&a.parts, 0, &a.spec).bevel_issues.len(), 1);
        s.press(&mut a, "Set the tilting head…");
        assert!(a.setui.open);
        let k = a.cfg.active_machine;
        s.press(&mut a, "Cuts bevels");
        assert_eq!(a.cfg.machines[k].head_tilt, bevel::HEAD_LEAN);
        s.type_in(&mut a, "Most the head tilts", "45");
        assert_eq!(a.cfg.machines[k].head_tilt, 45.0);
        s.press(&mut a, "Cuts bevels");
        assert_eq!(a.cfg.machines[k].head_tilt, 0.0);
    }
}
