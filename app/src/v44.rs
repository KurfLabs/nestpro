//! The Nesting module's "Verify Machining" command for the current sheet or
//! all sheets, with the "Check safe distance" test (MECHANICS VR1–VR3, VM1–VM6).

use crate::nest::{self, dist, Part, Placed, P};
use crate::theme::th;
use crate::ui_parts::*;
use crate::App;
use eframe::egui;
use egui::{RichText, Stroke};

/// How far below the required distance still counts as respected (mm).
pub const SAFE_DIST_TOL: f64 = 0.01;

/// Verify Machining result codes, as the original numbers them; the panel
/// turns each code into its message (rule VM3; anything unknown reads as
/// "no problems found"). A sheet is correct when its only code is 0 (rule VM4).
pub const VERIFY_OK: u8 = 0;
pub const ERR_OVERLAPS: u8 = 3;
pub const ERR_OUT_OF_ZONE: u8 = 4;
pub const ERR_NO_LEADS: u8 = 8;
pub const ERR_PARTS_FALL: u8 = 10;
/// Elements not (completely) cut because of the kerf compensation (KC18; the
/// test itself is ours).
pub const ERR_KERF: u8 = 13;
pub const ERR_SEPARATION: u8 = 20;
/// A check this rebuild adds that has no code in the original.
pub const OWN_CHECK: u8 = 255;
/// A part whose drawing would be cut wrong (JOB-41, VP1; this rebuild's).
pub const OWN_PART: u8 = 254;

/// The original's message for a result code (rule VM3).
pub fn verify_message(code: u8) -> &'static str {
    match code {
        1 => "Not every machining of the sheet has been executed",
        2 => "One of the extractions has no lift data",
        3 => "The machining has overlaps",
        4 => "There is machining out of the work zone or in clamps",
        5 => "The overlap ratio of some punches are too large",
        6 => "There is shearing less than the minimum length",
        7 => "It is impossible to shear this material with this thickness",
        8 => "There are cut contours without lead-in/lead-outs.",
        9 => "There are punches or shearings on form tool hits",
        10 => "There are remnants or parts that fall",
        11 => "Invalid reposition",
        13 => "There are elements that have not been completely cut due to contour compensation",
        14 => "Some contours do not have enough micro-joints",
        15 => "Maximum head height exceeded",
        16 => "The contour has been machined with collisions",
        17 => "The number of pieces in a hole destruction has been exceeded",
        18 => "There are contours whose cuts can cause collisions",
        19 => "Collision avoidance has not been executed because there is machining of type:",
        20 => "Not enough separation between parts",
        OWN_CHECK => "Pierce check (this rebuild)",
        OWN_PART => "A part's drawing would be cut wrong (this rebuild)",
        // VM3: the no-problem result, in words that can't be read as "the
        // sheet has been cut".
        VERIFY_OK => "No problems found — all machining is in place",
        _ => verify_message(VERIFY_OK),
    }
}

/// Largest "Minimum distance" the panel accepts (mm) — the field's range is
/// 0 to this (rule VM1).
pub const MIN_DIST_MAX: f64 = 99999.999;

/// One problem on one sheet.
#[derive(Clone, Debug)]
pub struct Issue {
    /// The original's result code (see `verify_message`).
    pub code: u8,
    pub text: String,
    /// Where it is on the sheet (two points to join), when it has a place.
    pub at: Option<(P, P)>,
}

/// The result of Verify Machining.
#[derive(Clone, Debug, Default)]
pub struct NestVerify {
    pub open: bool,
    pub all_sheets: bool,
    pub check_safe: bool,
    pub by_value: bool,
    pub value: f64,
    /// One entry per sheet checked: (sheet index, issues).
    pub sheets: Vec<(usize, Vec<Issue>)>,
    pub(crate) checked: Option<Verification>,
    pub(crate) revision: u64,
}

impl NestVerify {
    fn summary(&self) -> String {
        let res = &self.sheets;
        let bad = res.iter().filter(|r| !r.1.is_empty()).count();
        if res.is_empty() {
            "Verify Machining: no sheets to check.".into()
        } else if res.len() == 1 {
            if bad == 0 { format!("Verify Machining: sheet {} is correct.", res[0].0 + 1) } else { format!("Verify Machining: sheet {} has {}.", res[0].0 + 1, crate::design::count(res[0].1.len(), "problem")) }
        } else {
            format!("Verify Machining: {} correct, {bad} incorrect.", crate::design::count(res.len() - bad, "sheet"))
        }
    }
}

/// UX10: retain the inputs of the displayed result independently of the
/// editable controls and of any subsequent export checks. Plans are immutable.
/// Weak references identify them without keeping old machining data alive.
#[derive(Clone, Debug)]
pub(crate) struct Verification {
    job: usize,
    all: bool,
    safe: Option<f64>,
    spec: nest::SheetSpec,
    layouts: Vec<CheckedLayout>,
}

#[derive(Clone, Debug)]
struct CheckedLayout {
    sheet: usize,
    size: [f64; 2],
    plan: std::sync::Weak<crate::cnc::SheetPlan>,
    cuts: Vec<crate::cutoff::CutLine>,
}

impl Verification {
    fn summary(&self, unit: crate::units::LenUnit) -> String {
        let scope = if self.all { "All sheets".into() } else { format!("Sheet {}", self.layouts[0].sheet + 1) };
        let gap = self.safe.map_or_else(|| "Spacing not checked".to_string(), |v| format!("Minimum {}", unit.len(v, 3)));
        format!("Last check  ·  {scope}  ·  {gap}")
    }
}

fn closest_on_seg(a: P, b: P, q: P) -> P {
    let v = [b[0] - a[0], b[1] - a[1]];
    let l2 = v[0] * v[0] + v[1] * v[1];
    if l2 < 1e-18 {
        return a;
    }
    let t = (((q[0] - a[0]) * v[0] + (q[1] - a[1]) * v[1]) / l2).clamp(0.0, 1.0);
    [a[0] + t * v[0], a[1] + t * v[1]]
}

/// `best` (gap, point, point) becomes the nearest pair of points of edges
/// a0–a1 and b0–b1 when that is nearer.
fn nearer(best: &mut (f64, P, P), a0: P, a1: P, b0: P, b1: P) {
    for (p, q) in [(a0, closest_on_seg(b0, b1, a0)), (a1, closest_on_seg(b0, b1, a1)), (closest_on_seg(a0, a1, b0), b0), (closest_on_seg(a0, a1, b1), b1)] {
        let d = dist(p, q);
        if d < best.0 {
            *best = (d, p, q);
        }
    }
}

/// Closest points between two closed contours.
pub fn contour_gap(a: &[P], b: &[P]) -> (f64, P, P) {
    let mut best = (f64::MAX, [0.0, 0.0], [0.0, 0.0]);
    for i in 0..a.len() {
        let (a0, a1) = (a[i], a[(i + 1) % a.len()]);
        for j in 0..b.len() {
            let (b0, b1) = (b[j], b[(j + 1) % b.len()]);
            if nest::seg_seg_dist(a0, a1, b0, b1) < 1e-9 {
                return (0.0, a0, b0);
            }
            nearer(&mut best, a0, a1, b0, b1);
        }
    }
    best
}

/// How far apart two boxes are (0 when they overlap), measured along one
/// axis: nothing in one is nearer than this to anything in the other.
fn box_dist(a: &[f64; 4], b: &[f64; 4]) -> f64 {
    let dx = (b[0] - a[2]).max(a[0] - b[2]).max(0.0);
    let dy = (b[1] - a[3]).max(a[1] - b[3]).max(0.0);
    dx.max(dy)
}

/// Room kept when edges are left out as too far apart to matter (mm): far
/// more than the rounding of a distance, far less than any distance asked.
const GAP_SLACK: f64 = 1e-6;

/// Coordinates up to this size (mm) are measured the quick way; beyond it,
/// or when one isn't a number, the plain edge-by-edge test is used.
const RING_MAX: f64 = 1e6;

/// A placed contour as the safe-distance check uses it: its points, each
/// edge's box and the boxes of runs of its edges.
struct Ring {
    pts: Vec<P>,
    seg: Vec<[f64; 4]>,
    boxes: crate::leads::EdgeBoxes,
    /// Every coordinate is a number within `RING_MAX`.
    plain: bool,
}

impl Ring {
    fn new(pts: Vec<P>) -> Ring {
        let n = pts.len();
        let seg = (0..n)
            .map(|i| {
                let (p, q) = (pts[i], pts[(i + 1) % n]);
                [p[0].min(q[0]), p[1].min(q[1]), p[0].max(q[0]), p[1].max(q[1])]
            })
            .collect();
        let plain = pts.iter().all(|p| p[0].abs() <= RING_MAX && p[1].abs() <= RING_MAX);
        Ring { boxes: crate::leads::EdgeBoxes::new(&pts), seg, plain, pts }
    }

    /// The first edge, in order, that `nest::segs_cross` says crosses a0–a1.
    /// That test wants the edge's two ends on different sides of the line
    /// through a0–a1, as it works the side out. The side is a product of the
    /// point's y less a product of its x, so over a box both products lie
    /// between their values at the box's edges, rounding included; a run of
    /// edges whose box is wholly on one side that way holds no crossing edge
    /// and is passed over.
    fn crossing(&self, a0: P, a1: P) -> Option<usize> {
        let (ux, uy) = (a1[0] - a0[0], a1[1] - a0[1]);
        let n = self.pts.len();
        let span = |v: f64, w: f64| if v <= w { (v, w) } else { (w, v) };
        self.boxes.find_edge(
            |b| {
                let (y_lo, y_hi) = span(ux * (b[1] - a0[1]), ux * (b[3] - a0[1]));
                let (x_lo, x_hi) = span(uy * (b[0] - a0[0]), uy * (b[2] - a0[0]));
                !(y_lo > x_hi || y_hi <= x_lo)
            },
            |j| nest::segs_cross(a0, a1, self.pts[j], self.pts[(j + 1) % n]),
        )
    }
}

/// `contour_gap` for the safe-distance check, which only cares about gaps
/// under `bound`: exactly what `contour_gap` gives when the contours touch
/// or their gap is under `bound`; otherwise a gap no smaller than the real
/// one and not under `bound`.
///
/// Edges whose boxes are further apart than the smallest gap found so far
/// (or than `bound`) can't be the nearest pair and can't touch, so they are
/// not measured. They are still asked the crossing question `contour_gap`
/// asks first, because that test can say yes for two far-apart edges lying
/// on one slanted line, and the answer must stay the same.
fn gap_under(a: &Ring, b: &Ring, bound: f64) -> (f64, P, P) {
    if !a.plain || !b.plain {
        return contour_gap(&a.pts, &b.pts);
    }
    let bound = bound.max(0.0);
    let mut best = (f64::MAX, [0.0, 0.0], [0.0, 0.0]);
    let (na, nb) = (a.pts.len(), b.pts.len());
    let b_box = b.boxes.bbox();
    for i in 0..na {
        let (a0, a1) = (a.pts[i], a.pts[(i + 1) % na]);
        if box_dist(&a.seg[i], &b_box) > best.0.min(bound) + GAP_SLACK {
            // All of b is too far from this edge to matter.
            if let Some(j) = b.crossing(a0, a1) {
                return (0.0, a0, b.pts[j]);
            }
            continue;
        }
        for j in 0..nb {
            let (b0, b1) = (b.pts[j], b.pts[(j + 1) % nb]);
            if box_dist(&a.seg[i], &b.seg[j]) > best.0.min(bound) + GAP_SLACK {
                if nest::segs_cross(a0, a1, b0, b1) {
                    return (0.0, a0, b0);
                }
                continue;
            }
            if nest::seg_seg_dist(a0, a1, b0, b1) < 1e-9 {
                return (0.0, a0, b0);
            }
            nearer(&mut best, a0, a1, b0, b1);
        }
    }
    best
}

/// Pairs of parts on a sheet closer than `need` mm (outline to outline; a
/// part sitting in another's hole is measured to that hole).
pub fn safe_distance_issues(parts: &[Part], sheet: &[Placed], need: f64) -> Vec<Issue> {
    let ring = |pl: &Placed| {
        let (o, holes) = nest::placed_shape(parts, pl);
        (Ring::new(o), holes.into_iter().map(Ring::new).collect::<Vec<Ring>>())
    };
    let shapes: Vec<(Ring, Vec<Ring>)> = sheet.iter().map(ring).collect();
    let mut out = vec![];
    for i in 0..sheet.len() {
        for j in i + 1..sheet.len() {
            let (a, b) = (&sheet[i], &sheet[j]);
            // Boxes further apart than the distance can't be too close.
            if a.x - (b.x + b.w) > need || b.x - (a.x + a.w) > need || a.y - (b.y + b.h) > need || b.y - (a.y + a.h) > need {
                continue;
            }
            // Only a gap under `need` is reported, and a hole only counts
            // when it is nearer than what was found before it.
            let mut g = gap_under(&shapes[i].0, &shapes[j].0, need);
            for h in &shapes[i].1 {
                let gh = gap_under(h, &shapes[j].0, g.0.min(need));
                if gh.0 < g.0 {
                    g = gh;
                }
            }
            for h in &shapes[j].1 {
                let gh = gap_under(&shapes[i].0, h, g.0.min(need));
                if gh.0 < g.0 {
                    g = gh;
                }
            }
            let nm = |pl: &Placed| parts[pl.part].name.clone();
            if g.0 <= 1e-9 {
                out.push(Issue { code: ERR_OVERLAPS, text: format!("{} and {} touch or overlap", nm(a), nm(b)), at: Some((g.1, g.2)) });
            } else if g.0 < need - SAFE_DIST_TOL {
                out.push(Issue { code: ERR_SEPARATION, text: format!("{} and {} are {:.2} mm apart (need {:.2})", nm(a), nm(b), g.0, need), at: Some((g.1, g.2)) });
            }
        }
    }
    out
}

/// `safe_distance_issues` measuring every edge against every edge. Kept to
/// check the quick version against.
#[cfg(test)]
pub fn safe_distance_issues_plain(parts: &[Part], sheet: &[Placed], need: f64) -> Vec<Issue> {
    let shapes: Vec<(Vec<P>, Vec<Vec<P>>)> = sheet.iter().map(|pl| nest::placed_shape(parts, pl)).collect();
    let mut out = vec![];
    for i in 0..sheet.len() {
        for j in i + 1..sheet.len() {
            let (a, b) = (&sheet[i], &sheet[j]);
            if a.x - (b.x + b.w) > need || b.x - (a.x + a.w) > need || a.y - (b.y + b.h) > need || b.y - (a.y + a.h) > need {
                continue;
            }
            let mut g = contour_gap(&shapes[i].0, &shapes[j].0);
            for h in &shapes[i].1 {
                let gh = contour_gap(h, &shapes[j].0);
                if gh.0 < g.0 {
                    g = gh;
                }
            }
            for h in &shapes[j].1 {
                let gh = contour_gap(&shapes[i].0, h);
                if gh.0 < g.0 {
                    g = gh;
                }
            }
            let nm = |pl: &Placed| parts[pl.part].name.clone();
            if g.0 <= 1e-9 {
                out.push(Issue { code: ERR_OVERLAPS, text: format!("{} and {} touch or overlap", nm(a), nm(b)), at: Some((g.1, g.2)) });
            } else if g.0 < need - SAFE_DIST_TOL {
                out.push(Issue { code: ERR_SEPARATION, text: format!("{} and {} are {:.2} mm apart (need {:.2})", nm(a), nm(b), g.0, need), at: Some((g.1, g.2)) });
            }
        }
    }
    out
}

/// Parts reaching outside the sheet (code 4).
pub fn out_of_zone_issues(parts: &[Part], sheet: &[Placed], w: f64, h: f64) -> Vec<Issue> {
    let mut out = vec![];
    for pl in sheet {
        let (o, _) = nest::placed_shape(parts, pl);
        if let Some(&q) = o.iter().find(|q| q[0] < -SAFE_DIST_TOL || q[1] < -SAFE_DIST_TOL || q[0] > w + SAFE_DIST_TOL || q[1] > h + SAFE_DIST_TOL) {
            out.push(Issue { code: ERR_OUT_OF_ZONE, text: format!("{} reaches outside the sheet", parts[pl.part].name), at: Some((q, q)) });
        }
    }
    out
}

/// Cut contours without a lead-in (code 8): one issue for the sheet.
pub fn no_lead_issues(plan: &crate::cnc::SheetPlan) -> Vec<Issue> {
    let n = plan.contours.iter().filter(|c| c.punch.is_none() && c.lead_path.len() < 2 && c.lead_in == c.points[0]).count();
    if n == 0 {
        return vec![];
    }
    vec![Issue { code: ERR_NO_LEADS, text: format!("{n} contour(s)"), at: None }]
}

impl App {
    /// The safe distance in force.
    pub fn safe_need(&self) -> f64 {
        let v = &self.nverify;
        if v.by_value {
            v.value
        } else {
            self.spec.gap
        }
    }

    fn checked_size(&self, k: usize) -> [f64; 2] {
        self.result.formats.get(k).map_or([self.spec.w, self.spec.h], |f| [f.w, f.h])
    }

    /// UX10: the same inputs used by sheet_issues. Do not show a passing
    /// check (or markers in the drawing) for a different sheet or clearance.
    pub(crate) fn verification_change(&self) -> Option<&'static str> {
        let v = &self.nverify;
        let Some(check) = &v.checked else { return Some("No sheets checked."); };
        if check.job != self.cur_job {
            return Some("The job changed.");
        }
        if check.all != v.all_sheets || (!check.all && check.layouts[0].sheet != self.cur_sheet) {
            return Some("The sheet selection changed.");
        }
        if check.safe != v.check_safe.then(|| self.safe_need()) {
            return Some("Clearance changed.");
        }
        if self.plans_behind || check.spec != self.spec || (check.all && check.layouts.len() != self.result.sheets.len())
            || check.layouts.iter().any(|l| {
                let k = l.sheet;
                k >= self.result.sheets.len() || l.size != self.checked_size(k)
                    || self.plans.get(k).is_none_or(|p| std::sync::Arc::as_ptr(p) != l.plan.as_ptr())
                    || l.cuts != self.cut_lines.get(k).map_or(&[][..], Vec::as_slice)
            }) {
            return Some("The layout or machining changed.");
        }
        None
    }

    /// Run Verify Machining on the current sheet or on every sheet.
    pub fn verify_nest(&mut self) {
        self.refresh();
        let all = self.nverify.all_sheets;
        let idx: Vec<usize> = if all { (0..self.result.sheets.len()).collect() } else { vec![self.cur_sheet.min(self.result.sheets.len().saturating_sub(1))] };
        let need = self.safe_need();
        // Sheets with a plan; a sheet checked on the same plan before (Export's
        // review) gives what it found then.
        let idx: Vec<usize> = idx.into_iter().filter(|&k| k < self.result.sheets.len() && k < self.plans.len()).collect();
        let safe = self.nverify.check_safe.then_some(need);
        let found = self.sheet_issues(&idx, safe);
        self.nverify.checked = (!idx.is_empty()).then(|| Verification {
            job: self.cur_job,
            all,
            safe,
            spec: self.spec.clone(),
            layouts: idx.iter().map(|&sheet| CheckedLayout {
                sheet,
                size: self.checked_size(sheet),
                plan: std::sync::Arc::downgrade(&self.plans[sheet]),
                cuts: self.cut_lines.get(sheet).cloned().unwrap_or_default(),
            }).collect(),
        });
        let res: Vec<(usize, Vec<Issue>)> = idx.into_iter().zip(found).collect();
        self.nverify.revision = self.nverify.revision.wrapping_add(1);
        self.nverify.sheets = res;
        self.status = self.nverify.summary();
        self.nverify.open = true;
    }

    /// Ribbon group in the nesting Machining tab.
    pub fn ribbon_verify(&mut self, ui: &mut egui::Ui) {
        let has = !self.result.sheets.is_empty();
        ribbon_group(ui, "Check", |ui| {
            let r = crate::drawing::dropdown(ui, Icon::Verify, "Verify\nmachining", has, "Check the machining of this sheet or of every sheet: pierces in the scrap, holes first, safe distance between parts");
            crate::design::command_menu(&r, |ui| {
                if ui.button("Verify machining in current sheet").clicked() {
                    self.nverify.all_sheets = false;
                    self.verify_nest();
                }
                if ui.button("Verify machining in all sheets").clicked() {
                    self.nverify.all_sheets = true;
                    self.verify_nest();
                }
            });
        });
    }

    /// UX10: keep the controls still while the results change, even when
    /// several hundred problems are replaced by a single warning.
    pub fn nest_verify_window(&mut self, ctx: &egui::Context) {
        if !self.nverify.open {
            return;
        }
        let mut open = true;
        let mut rerun = false;
        let mut goto = None;
        use crate::design::{self, Tone};
        let has_sheets = !self.result.sheets.is_empty();
        design::inspector(ctx, "Verify Machining", 382.0, 506.0).vscroll(false).open(&mut open).show(ctx, |ui| {
            let height = ui.available_height();
            egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                let v = &mut self.nverify;
                design::inset(ui, "", |ui| {
                    ui.checkbox(&mut v.check_safe, "Check safe distance")
                        .on_hover_text("Also check the clearance between parts against the minimum distance.");
                    ui.add_enabled_ui(v.check_safe, |ui| {
                        crate::widgets::picker_row(ui, "Rule", |ui| {
                            // VM2: "Value", then "The separation of parts".
                            crate::widgets::pick_list(ui, "safe_kind", Some(170.0), if v.by_value { "Value" } else { "The separation of parts" }, &mut v.by_value, [true, false], |&b| if b { "Value" } else { "The separation of parts" })
                        });
                        // "Minimum distance": typed for Value; for the separation of
                        // parts it shows that separation and can't be edited
                        // (rule VM2).
                        ui.horizontal(|ui| {
                            let label = ui.label("Minimum distance");
                            if v.by_value {
                                crate::units::drag_len_in(ui, &mut v.value, self.cfg.nesting.units, 0.0, MIN_DIST_MAX).labelled_by(label.id);
                            } else {
                                let mut sep = self.spec.gap;
                                ui.add_enabled_ui(false, |ui| crate::units::drag_len_in(ui, &mut sep, self.cfg.nesting.units, 0.0, f64::MAX).labelled_by(label.id));
                            }
                        });
                    });
                });
                design::actions(ui, |ui| {
                    ui.radio_value(&mut self.nverify.all_sheets, false, "Current sheet");
                    ui.radio_value(&mut self.nverify.all_sheets, true, "All sheets");
                    rerun |= design::primary(ui, "Verify", has_sheets).clicked();
                });
                ui.add_space(5.0);
                let v = &self.nverify;
                let change = self.verification_change();
                let checked = v.checked.as_ref().filter(|c| c.job == self.cur_job);
                if let Some(reason) = change {
                    if !has_sheets {
                        design::message(ui, Tone::Info, "Nest a sheet to check its machining.");
                    } else {
                        design::message(ui, Tone::Warning, &format!("{reason} Choose Verify to update the results."));
                        if let Some(c) = checked {
                            ui.label(design::secondary(c.summary(self.cfg.nesting.units)));
                        }
                    }
                } else if let Some(c) = checked {
                    let bad = v.sheets.iter().filter(|s| !s.1.is_empty()).count();
                    // VM4/VM5: show totals even for an all-sheets run on a single sheet.
                    if c.all {
                        ui.horizontal_wrapped(|ui| {
                            design::badge(ui, if bad == v.sheets.len() { Tone::Neutral } else { Tone::Good }, &format!("Correct sheets · {}", v.sheets.len() - bad));
                            design::badge(ui, if bad > 0 { Tone::Warning } else { Tone::Neutral }, &format!("Incorrect sheets · {bad}"));
                        });
                    } else {
                        ui.label(design::heading(ui, "Current sheet", 14.0));
                    }
                    design::inset(ui, &c.summary(self.cfg.nesting.units), |ui| {
                        let mut selected = self.cur_sheet;
                        if v.sheets.len() > 3 || (v.sheets.len() > 1 && bad != 0) {
                            if crate::widgets::picker_row(ui, "Jump to sheet", |ui| {
                                let name = |&k: &usize| {
                                    let n = v.sheets[k].1.len();
                                    if n == 0 { format!("Sheet {} · Correct", k + 1) }
                                    else { format!("Sheet {} · {}", k + 1, design::count(n, "problem")) }
                                };
                                selected = selected.min(v.sheets.len() - 1);
                                let width = ui.available_width().min(205.0);
                                crate::widgets::pick_list(ui, "result_sheet", Some(width), name(&selected), &mut selected, 0..v.sheets.len(), name)
                            }).changed() {
                                goto = Some(selected);
                            }
                        }
                        let cap = (height - if bad > 0 && c.all { 328.0 } else { 296.0 }).clamp(88.0, 480.0);
                        egui::ScrollArea::vertical().id_salt("findings").max_height(cap).show(ui, |ui| {
                            let reveal = design::reveal_selection(ui, (v.revision, selected));
                            for (k, issues) in &v.sheets {
                                let sheet = ui.horizontal_wrapped(|ui| {
                                    let (mark, col) = if issues.is_empty() { ("✔", th().ok_fg) } else { ("⚠", th().warn_fg) };
                                    ui.label(RichText::new(mark).color(col));
                                    if ui.link(format!("Sheet {}", k + 1)).on_hover_text("Show this sheet in the drawing").clicked() {
                                        goto = Some(*k);
                                    }
                                    let result = if issues.is_empty() { "No problems found".into() } else { design::count(issues.len(), "problem") };
                                    ui.label(RichText::new(result).color(th().text_dim));
                                });
                                if reveal && selected == *k { sheet.response.scroll_to_me(Some(egui::Align::Min)); }
                                // VM3: group by result code, with the message first.
                                let mut codes: Vec<u8> = issues.iter().map(|i| i.code).collect();
                                codes.sort_unstable();
                                codes.dedup();
                                for code in codes {
                                    ui.label(design::heading(ui, verify_message(code), 13.0).color(th().warn_fg));
                                    for i in issues.iter().filter(|i| i.code == code) {
                                        ui.label(design::secondary(format!("• {}", i.text)));
                                    }
                                }
                            }
                        });
                        ui.label(design::secondary("Checks include touching or overlapping parts, sheet boundaries and missing lead-ins."));
                    });
                }
            });
        });
        if rerun {
            self.verify_nest();
        } else if let Some(reason) = self.verification_change() {
            if self.status.starts_with("Verify Machining:") {
                self.status = if has_sheets { format!("Verify Machining: {reason} Verify again.") } else { "Verify Machining: no sheets to check.".into() };
            }
        } else if let Some(k) = goto {
            self.select_sheet(k);
        } else if self.status.starts_with("Verify Machining:") && self.status.ends_with("Verify again.") {
            self.status = self.nverify.summary();
        }
        if !open {
            self.nverify.open = false;
        }
    }

    /// Red marks between parts that are too close, on the shown sheet.
    pub fn verify_canvas(&self, painter: &egui::Painter, map: &crate::view::Map) {
        if !self.nverify.open || self.verification_change().is_some() {
            return;
        }
        let Some((_, issues)) = self.nverify.sheets.iter().find(|s| s.0 == self.cur_sheet) else { return };
        let red = egui::Color32::from_rgb(230, 50, 50);
        for (a, b) in issues.iter().filter_map(|i| i.at) {
            map.segment(painter, a, b, Stroke::new(2.5, red));
            painter.circle_stroke(map.pt([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]), 9.0, Stroke::new(2.0, red));
        }
    }
}

#[cfg(test)]
mod v44_tests {
    use super::*;
    use crate::nest::Shape;

    fn part(name: &str) -> Part {
        Part { name: name.into(), shape: Shape::Rectangle, w: 100.0, h: 50.0, qty: 2, rotate: false, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }
    }

    #[test]
    fn finds_parts_closer_than_the_safe_distance() {
        let parts = vec![part("A")];
        let pl = |x: f64| Placed { part: 0, x, y: 0.0, w: 100.0, h: 50.0, turns: 0, mirror: false, spin: Default::default() };
        // 3 mm apart: fine for 3, too close for 5.
        let sheet = vec![pl(0.0), pl(103.0)];
        assert!(safe_distance_issues(&parts, &sheet, 3.0).is_empty());
        let bad = safe_distance_issues(&parts, &sheet, 5.0);
        assert_eq!(bad.len(), 1);
        assert_eq!(bad[0].code, ERR_SEPARATION);
        assert_eq!(verify_message(bad[0].code), "Not enough separation between parts");
        // Touching parts are an overlap (code 3).
        assert_eq!(safe_distance_issues(&parts, &[pl(0.0), pl(100.0)], 5.0)[0].code, ERR_OVERLAPS);
        assert_eq!(verify_message(VERIFY_OK), "No problems found — all machining is in place");
        // A part hanging off a 150 mm sheet is out of the work zone (code 4).
        assert_eq!(out_of_zone_issues(&parts, &[pl(0.0), pl(103.0)], 150.0, 100.0).len(), 1);
        let (a, b) = bad[0].at.unwrap();
        assert!((dist(a, b) - 3.0).abs() < 1e-6);
        // Far apart: never checked in detail.
        assert!(safe_distance_issues(&parts, &[pl(0.0), pl(500.0)], 5.0).is_empty());
    }

    use crate::cnc::testrand::Rng;

    fn bits(g: (f64, P, P)) -> [u64; 5] {
        [g.0.to_bits(), g.1[0].to_bits(), g.1[1].to_bits(), g.2[0].to_bits(), g.2[1].to_bits()]
    }

    /// What `gap_under` promises: the plain answer when the contours touch
    /// or their gap is under the bound (with a little room), else a gap no
    /// smaller than the real one.
    fn check_gap(a: &[P], b: &[P], bound: f64, note: &str) -> (f64, P, P) {
        let plain = contour_gap(a, b);
        let quick = gap_under(&Ring::new(a.to_vec()), &Ring::new(b.to_vec()), bound);
        if plain.0 < bound.max(0.0) + GAP_SLACK / 2.0 {
            assert_eq!(bits(quick), bits(plain), "{note}: bound {bound}");
        } else {
            assert!(quick.0 >= plain.0 && quick.0 > 1e-9, "{note}: bound {bound}, {} against {}", quick.0, plain.0);
        }
        plain
    }

    #[test]
    fn the_quick_gap_is_the_plain_gap_wherever_it_counts() {
        let mut r = Rng(0x5EED_0041);
        let (mut touching, mut near, mut far) = (0, 0, 0);
        for case in 0..2500 {
            // Two shapes: apart, close, overlapping or one inside the other.
            let (ra, rb) = (r.range(2.0, 60.0), r.range(2.0, 60.0));
            let (na, nb) = ([0, 1, 2, 3, 4, 9, 40, 200][r.below(8)], [0, 1, 2, 3, 4, 9, 40, 200][r.below(8)]);
            let off = [0.0, 0.3, 0.9, 1.0, 1.02, 1.3, 3.0, 20.0][r.below(8)] * (ra + rb);
            let dir = r.range(0.0, std::f64::consts::TAU);
            let ca = [r.range(-500.0, 3000.0), r.range(-500.0, 1500.0)];
            let (mut a, mut b) = (r.blob(ca, ra, na), r.blob([ca[0] + off * dir.cos(), ca[1] + off * dir.sin()], rb, nb));
            // Straight-sided shapes that share a corner or lie edge to edge.
            if case % 9 == 0 {
                a = vec![[ca[0], ca[1]], [ca[0] + 100.0, ca[1]], [ca[0] + 100.0, ca[1] + 50.0], [ca[0], ca[1] + 50.0]];
                let dx = [100.0, 100.0 + 1e-7, 103.0, 99.0, 150.0][r.below(5)];
                b = a.iter().map(|p| [p[0] + dx, p[1] + [0.0, 50.0, 20.0][r.below(3)]]).collect();
            }
            // Now and then a point that isn't a number, or one far off any sheet.
            if case % 97 == 5 && na > 0 {
                a[0][0] = [f64::NAN, 1e9, f64::INFINITY][r.below(3)];
            }
            for bound in [0.0, 0.5, 5.0, r.range(0.0, 300.0), 1e12, -3.0, f64::NAN, f64::INFINITY] {
                let g = check_gap(&a, &b, bound, &format!("case {case}"));
                if g.0 == 0.0 {
                    touching += 1;
                } else if g.0 < 10.0 {
                    near += 1;
                } else {
                    far += 1;
                }
            }
        }
        assert!(touching > 2000 && near > 2000 && far > 2000, "{touching} touching, {near} near, {far} far");
    }

    #[test]
    fn far_edges_on_one_slanted_line_still_answer_as_the_plain_test_does() {
        // Two thin shapes on the same slanted line, far apart: the crossing
        // test can call such edges crossing, and the plain test then reports
        // the pair as touching. The quick one must say the same.
        let mut r = Rng(0x5EED_0042);
        let mut called_touching = 0;
        for case in 0..6000 {
            let ang = r.range(0.1, 1.4);
            let (o, c, s) = ([r.range(0.0, 3000.0), r.range(0.0, 1500.0)], ang.cos(), ang.sin());
            let on_line = |r: &mut Rng, from: f64| -> Vec<P> {
                let mut t: Vec<f64> = (0..2 + r.below(12)).map(|_| from + r.range(0.0, 200.0)).collect();
                t.sort_by(f64::total_cmp);
                t.iter().map(|t| [o[0] + t * c, o[1] + t * s]).collect()
            };
            let far = 250.0 + r.range(0.0, 500.0);
            let (a, b) = (on_line(&mut r, 0.0), on_line(&mut r, far));
            for bound in [0.0, 5.0, 40.0, 1e9] {
                let g = check_gap(&a, &b, bound, &format!("case {case}"));
                called_touching += usize::from(g.0 == 0.0);
                let g = check_gap(&b, &a, bound, &format!("case {case} turned"));
                called_touching += usize::from(g.0 == 0.0);
            }
        }
        assert!(called_touching > 50, "{called_touching}");
    }

    #[test]
    fn the_safe_distance_check_reports_what_the_plain_check_reports() {
        let mut r = Rng(0x5EED_0043);
        let shapes = Shape::ALL;
        let parts: Vec<Part> = shapes.iter().enumerate().map(|(k, &shape)| Part { name: format!("DEMO-{k}"), shape, w: 60.0 + 40.0 * k as f64, h: 50.0 + 25.0 * (k % 3) as f64, ..part("") }).collect();
        let (mut overlaps, mut close) = (0, 0);
        for case in 0..250 {
            let n = 2 + r.below(14);
            let span = [150.0, 400.0, 1200.0][r.below(3)];
            let mut sheet: Vec<Placed> = vec![];
            for _ in 0..n {
                let k = r.below(parts.len());
                let turns = r.below(4) as u8;
                let (w, h) = if turns % 2 == 0 { (parts[k].w, parts[k].h) } else { (parts[k].h, parts[k].w) };
                let mut pl = Placed { part: k, x: r.range(0.0, span), y: r.range(0.0, span), w, h, turns, mirror: r.below(3) == 0, spin: Default::default() };
                // Often right beside a part already there, a gap apart, or
                // touching it; sometimes inside it (in its hole or on it).
                if !sheet.is_empty() && r.below(3) > 0 {
                    let o = sheet[r.below(sheet.len())];
                    let gap = [0.0, 1e-7, 0.5, 2.0, 5.0, 5.0 + 1e-9, 12.0][r.below(7)];
                    match r.below(4) {
                        0 => (pl.x, pl.y) = (o.x + o.w + gap, o.y + r.range(-20.0, 20.0)),
                        1 => (pl.x, pl.y) = (o.x + r.range(-20.0, 20.0), o.y + o.h + gap),
                        2 => (pl.x, pl.y) = (o.x + o.w + gap, o.y),
                        _ => (pl.x, pl.y, pl.w, pl.h) = (o.x + o.w * 0.4, o.y + o.h * 0.4, pl.w * 0.1, pl.h * 0.1),
                    }
                }
                sheet.push(pl);
            }
            for need in [0.0, 0.5, 5.0, 12.5, 80.0, 99999.999] {
                let (quick, plain) = (safe_distance_issues(&parts, &sheet, need), safe_distance_issues_plain(&parts, &sheet, need));
                let key = |v: &[Issue]| -> Vec<(u8, String, Option<[u64; 4]>)> { v.iter().map(|i| (i.code, i.text.clone(), i.at.map(|(p, q)| [p[0].to_bits(), p[1].to_bits(), q[0].to_bits(), q[1].to_bits()]))).collect() };
                assert_eq!(key(&quick), key(&plain), "case {case}, need {need}");
                overlaps += plain.iter().filter(|i| i.code == ERR_OVERLAPS).count();
                close += plain.iter().filter(|i| i.code == ERR_SEPARATION).count();
            }
        }
        assert!(overlaps > 1000 && close > 1000, "{overlaps} overlaps, {close} too close");
    }
}
