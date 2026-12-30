//! The part Technology tab, laid out like the original's drawing module:
//! Lead-in/Lead-outs, Micro-Joints, Loops and Cut Technology, each with
//! Automatic and Delete. The rules it follows are in MECHANICS.md.

use crate::design::ChoiceList;
use crate::design::{self, Tone};
use crate::engine::TechEdit;
use crate::nest::{JointRule, Part, PartTech};
use crate::theme::th;
use crate::ui_parts::*;
use crate::widgets::{grid_head, grid_row, hrow, pick_list};
use crate::App;
use eframe::egui;
use egui::{Color32, CornerRadius, Rect, RichText, Sense, Stroke, Vec2};

impl App {
    /// Parts the Technology buttons act on: the selected one, or all.
    /// Run an automatic technology command and say what it changed (and,
    /// when it changed one part type of several, offer it for all of them).
    pub fn run_tech(&mut self, k: TechRerun) {
        match k {
            TechRerun::AutoLeads => self.auto_leads(),
            TechRerun::StandardLeads => self.apply_machine_leads(),
            TechRerun::AutoJoints => self.auto_joints_now(),
            TechRerun::AutoLoops => self.auto_loops(),
        }
        let targets = self.tech_targets();
        let pcs = crate::engine::ordered_pieces(targets.iter().filter_map(|&i| self.parts.get(i)));
        let words = if k == TechRerun::AutoLeads { scope_words(self.lead_scope) } else { "" };
        let what = format!("{}{words}", k.label());
        let pieces = crate::design::count(pcs, "piece");
        let (title, again) = if self.tech_all || targets.len() != 1 {
            (format!("{what} · {} · {pieces}", crate::design::count(targets.len(), "part type")), None)
        } else {
            let name = self.parts.get(targets[0]).map_or(String::new(), |p| p.name.clone());
            (format!("{what} · {name} · {pieces}"), (self.parts.len() > 1).then_some(k))
        };
        self.result_card = Some(crate::ResultCard {
            title,
            lines: vec![],
            warn: false,
            actions: again.map(|k| vec![(format!("Apply to all {} part types", self.parts.len()), crate::CardAct::TechAll(k))]).unwrap_or_default(),
        });
    }

    pub(crate) fn tech_targets(&self) -> Vec<usize> {
        if self.tech_all {
            (0..self.parts.len()).collect()
        } else {
            self.sel_part.filter(|&i| i < self.parts.len()).into_iter().collect()
        }
    }

    /// Automatic lead-ins: placed by contour class (leads.rs), with the chosen
    /// type (by default the machine's tables) and position.
    pub fn auto_leads(&mut self) {
        let scope = self.lead_scope;
        let e = TechEdit::AutoLeads { lead_type: self.lead_choice, position: self.lead_pos, scope };
        self.edit_tech(&format!("Automatic lead-ins{}", scope_words(scope)), |t, h| e.apply(t, h));
    }

    /// The active machine's technology file (CT1), or the BLM file's values,
    /// for the job's material and thickness (its fitting section, MTL1–MTL7).
    pub fn machine_tech(&self) -> crate::ct1::MachineTech {
        crate::ct1::for_spec(&self.spec)
    }

    /// Standard leads' tooltip: what the button puts on, in shop words.
    pub fn machine_tech_tip(&self) -> String {
        let mt = self.machine_tech();
        let u = self.unit();
        let overlap = if mt.overlap > 0.0 { format!(", and the cut runs {} past its start before it leaves", u.len(mt.overlap, 1)) } else { String::new() };
        let from = if mt.source.is_some() { "Sizes from the machine's technology file." } else { "Built-in sizes (no machine file found)." };
        format!(
            "Put the machine's standard lead on every cut, holes and outside alike: a {} lead-in and a {} lead-out{overlap}.\n{from}\nAuto lead-ins picks a lead for each kind of contour instead.",
            u.len(mt.lead_in, 1),
            u.len(mt.lead_out, 1),
        )
    }

    /// The last line of every Technology command's tooltip: which parts it
    /// changes.
    fn scope_line(&self) -> String {
        let t = self.tech_targets();
        let pcs = crate::engine::ordered_pieces(t.iter().filter_map(|&i| self.parts.get(i)));
        match t.as_slice() {
            [] => "Pick a part first.".into(),
            [i] if !self.tech_all => format!("Changes {} only ({pcs} pcs).", self.parts[*i].name),
            _ => format!("Changes all {} part types in the job ({pcs} pcs).", t.len()),
        }
    }

    /// Lead-in, lead-out, overlap and position from the machine's CT1
    /// (E044, E045, B156, E000).
    pub fn apply_machine_leads(&mut self) {
        let mt = self.machine_tech();
        self.lead_pos = mt.zone;
        let e = TechEdit::MachineLeads(mt);
        self.edit_tech("Machine lead-ins", |t, h| e.apply(t, h));
    }

    /// Automatic micro-joints: one per the machine's maximum distance (F150, by
    /// the part's quality) on every contour the joint type reaches, holes too,
    /// within the size class's fewest/most (Settings → count by size).
    pub fn auto_joints_now(&mut self) {
        let mt = self.machine_tech();
        let e = TechEdit::auto_joints(&mt, None);
        self.edit_tech("Automatic micro-joints", |t, h| e.apply(t, h));
    }

    /// HD3: shred the cutouts of the selected edges, or keep them whole when
    /// they are all shredded already. A part without shred settings takes
    /// the tab's.
    pub fn shred_on_elements(&mut self) {
        let Some(i) = self.shown_part() else { return };
        let holes = crate::engine::cut_holes(&self.parts[i]);
        let mut cis: Vec<usize> = self.sel_elem_info.iter().map(|e| e.0).filter(|&ci| ci < holes).collect();
        cis.sort_unstable();
        cis.dedup();
        if cis.is_empty() {
            self.status = "Select an edge of a cutout first: the outline itself can't be shredded.".into();
            return;
        }
        let now = crate::engine::shred::shredded(&self.parts[i]);
        let on = !cis.iter().all(|&ci| now.get(ci).copied().unwrap_or(false));
        // All the picks or none, like the agents' `shred`.
        let mut shred = self.parts[i].tech.map_or_else(crate::nest::Shred::default, |t| t.shred);
        if shred.is_default() {
            shred = crate::nest::Shred { auto: false, picks: shred.picks, ..self.shred_draft };
        }
        for &ci in &cis {
            if let Err(e) = shred.set_pick(ci, Some(on)) {
                self.status = e;
                return;
            }
        }
        self.checkpoint();
        self.parts[i].tech.get_or_insert_with(crate::cnc::auto_tech).shred = shred;
        self.refresh();
        let n = crate::design::count(cis.len(), "cutout");
        self.status = if on { format!("Shredding {n}.") } else { format!("{n} kept whole.") };
    }

    /// Loops at sharp outer corners (toggles them).
    pub fn auto_loops(&mut self) {
        let on = self.tech_targets().first().and_then(|&i| self.parts[i].tech).is_some_and(|t| t.loops);
        let e = TechEdit::Loops(!on);
        self.edit_tech(if on { "Loops removed" } else { "Loops added at sharp corners" }, |t, h| e.apply(t, h));
    }

    /// Run `f` on every part the commands work on, as one undo step: their
    /// numbers, or none (the status line says to pick a part) when there are none.
    fn on_targets(&mut self, mut f: impl FnMut(&mut Part)) -> Option<Vec<usize>> {
        let targets = self.tech_targets();
        if targets.is_empty() {
            self.status = "Pick a part first, or choose All part types.".into();
            return None;
        }
        self.checkpoint();
        for &i in &targets {
            f(&mut self.parts[i]);
        }
        self.refresh();
        Some(targets)
    }

    pub(crate) fn edit_tech(&mut self, what: &str, f: impl Fn(&mut Option<PartTech>, usize)) {
        let Some(targets) = self.on_targets(|p| {
            let holes = crate::engine::cut_holes(p);
            f(&mut p.tech, holes);
        }) else {
            return;
        };
        let who = if targets.len() == 1 { format!("'{}'", self.parts[targets[0]].name) } else { format!("{} parts", targets.len()) };
        self.status = format!("{what} for {who}.");
    }

    /// HD1–HD8, HD14: the Technology tab's Shred cutouts group.
    // ui-check part-shred shred_cutouts_from_the_ribbon
    pub(crate) fn shred_cutouts_group(&mut self, ui: &mut egui::Ui, note: Option<&str>, has: bool) {
        let in_part = self.screen == crate::Screen::Part;
        let picked = in_part && !self.sel_elem_info.is_empty();
        let scope = self.scope_line();
        let tip = |main: &str| format!("{main}\n\n{scope}");
        ribbon_group_noted(ui, "Shred cutouts", note, |ui| {
            // HD14: the fields show the shown part's own settings once it has
            // any, again whenever they change (another job, undo, an agent).
            if let Some(i) = self.shown_part() {
                let own = self.parts[i].tech.map(|t| t.shred).filter(|s| !s.is_default());
                if self.shred_seen != Some((i, own)) {
                    self.shred_seen = Some((i, own));
                    if let Some(s) = own {
                        self.shred_draft = crate::nest::Shred { auto: false, picks: [None; crate::nest::SHRED_PICKS], ..s };
                    }
                }
            }
            let u = self.unit();
            let d = self.shred_draft;
            let pieces = match d.pattern {
                crate::nest::ShredPattern::Grid => format!("pieces about {} square", u.len(d.piece, 2)),
                crate::nest::ShredPattern::Cross => format!("strips about {} wide", u.len(d.piece, 2)),
            };
            if ribbon_button(ui, Icon::Shred, "Auto\nshred", false, has,
                tip(&format!("Cut lines through the scrap of every cutout bigger than {} (holes, slots, letters), just before the cutout itself, so the scrap falls out as {pieces} instead of one slug that can tip up into the head. No part is nested in a shredded cutout. Cutouts set by hand stay as they are.", u.len(d.larger_than, 2))))
                .clicked()
            {
                let e = TechEdit::AutoShred(self.shred_draft);
                self.edit_tech("Shred cutouts on", |t, h| e.apply(t, h));
            }
            if ribbon_button(ui, Icon::Remove, "Delete\nshred", false, has, tip("Take every shred line off, cutouts set by hand included.")).clicked() {
                self.edit_tech("Shred lines removed", |t, h| TechEdit::DeleteShred.apply(t, h));
            }
            if in_part
                && ribbon_button(ui, Icon::PlaceShred, "Shred\npicked", false, picked,
                    "Shred the cutouts of the selected edges, whatever their size. When they are all shredded already, keep them whole instead.")
                    .clicked()
            {
                self.shred_on_elements();
            }
            ui.add_space(4.0);
            ui.vertical(|ui| {
                // Three compact rows, like the Lead-ins group.
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.spacing_mut().interact_size.y = 20.0;
                ui.spacing_mut().button_padding.y = 1.0;
                let units = self.cfg.nesting.units;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    use crate::nest::ShredPattern;
                    let on = self.shred_draft.pattern;
                    if ui.selectable_label(on == ShredPattern::Grid, "Grid").on_hover_text("Auto shred cuts lines both ways: the scrap falls as small squares.").clicked() {
                        self.shred_draft.pattern = ShredPattern::Grid;
                    }
                    if ui.selectable_label(on == ShredPattern::Cross, "Cross").on_hover_text("Auto shred cuts lines across the cutout's longer way only: fewer pierces, the scrap falls as strips.").clicked() {
                        self.shred_draft.pattern = ShredPattern::Cross;
                    }
                    ui.add_space(6.0);
                    ui.label(crate::design::caption(ui, "Lead"));
                    crate::units::drag_len_in(ui, &mut self.shred_draft.lead, units, 0.0, crate::nest::SHRED_LEAD_MAX).accessible_name("Shred lead")
                        .on_hover_text("How far into the scrap each shred line is pierced, so the pierce stays off the part's edge. 0 pierces at the line's end.");
                });
                ui.horizontal(|ui| {
                    ui.label(crate::design::caption(ui, "Pieces"));
                    crate::units::drag_len_in(ui, &mut self.shred_draft.piece, units, crate::nest::SHRED_PIECE_MIN, crate::nest::SHRED_PIECE_MAX).accessible_name("Shred piece size")
                        .on_hover_text("The largest piece Auto shred cuts the scrap into: lines no further apart than this.");
                });
                ui.horizontal(|ui| {
                    ui.label(crate::design::caption(ui, "Bigger than"));
                    crate::units::drag_len_in(ui, &mut self.shred_draft.larger_than, units, 0.0, 100_000.0).accessible_name("Shred cutouts bigger than")
                        .on_hover_text("Auto shred takes the cutouts longer than this either way; smaller ones fall out whole.");
                });
            });
        });
    }

    // ui-check part-lead-type smooth_joins_follow_the_selected_cuts_and_process
    fn smooth_joins(&mut self, ui: &mut egui::Ui) {
        let machine = self.spec.machine;
        let scope = self.lead_scope;
        let (mut any, mut all) = (false, true);
        let targets = self.tech_targets();
        for &i in &targets {
            for inner in [false, true].into_iter().filter(|&inner| scope.takes(inner)) {
                let on = self.parts[i].tech.is_some_and(|t| t.smooth_leads.enabled(machine, inner));
                any |= on;
                all &= on;
            }
        }
        let mut enabled = all && !targets.is_empty();
        let can_cut = machine != crate::machine::MachineKind::Punch;
        let tip = format!("{} · {}\nCurve onto and off the edge in the direction of the cut. Applies immediately to automatic leads with both ends. Keeps separate lengths and hand edits. Clear to use the base shapes.\n\n{}", machine.process(), scope.label(), self.scope_line());
        if ui.add_enabled(can_cut && !targets.is_empty(), egui::Checkbox::new(&mut enabled, "Smooth joins").indeterminate(any && !all))
            .on_hover_text(tip).on_disabled_hover_text("Select a part and a cutting process.").changed()
        {
            let edit = TechEdit::SmoothLeads { machine, scope, enabled };
            let state = if enabled { "enabled" } else { "disabled" };
            self.edit_tech(&format!("{} smooth joins {state}{}", machine.process(), scope_words(scope)), |t, h| edit.apply(t, h));
        }
    }

    pub fn ribbon_part_tech(&mut self, ui: &mut egui::Ui) {
        // On the sheet the commands work on all part types until the user
        // picks "This part type" by hand; that choice is then kept. (Picking a
        // part on the sheet does not change it.) An opened part's commands work
        // on that part. With no part picked, "this part" means nothing.
        if self.screen == crate::Screen::Nesting {
            self.tech_all = self.tech_nest_all.unwrap_or(true);
        }
        self.tech_all |= !self.tech_all && self.sel_part.is_none_or(|i| i >= self.parts.len()) && !self.parts.is_empty();
        let has = !self.tech_targets().is_empty();
        let in_part = self.screen == crate::Screen::Part;
        // Every command's tooltip ends with which parts it changes; with All
        // part types chosen, each group's name says so too (no badge on the
        // buttons themselves, where it hid their icons).
        let scope = self.scope_line();
        let tip = |main: &str| format!("{main}\n\n{scope}");
        let note = (self.tech_all && self.parts.len() > 1).then_some("all parts");
        let picked = in_part && !self.sel_elem_info.is_empty();
        // What the commands work on comes first, so it is always in view
        // (the ribbon folds groups from the right when the window is narrow).
        ribbon_group(ui, "Apply to", |ui| {
            ui.vertical(|ui| {
                // Two clear choices with what each changes: one part (all its
                // pieces) or every part in the job.
                ui.set_width(262.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                let sel = self.sel_part.and_then(|i| self.parts.get(i));
                let pieces = crate::engine::ordered_pieces(&self.parts);
                let one = ui.add_enabled_ui(sel.is_some(), |ui| {
                    scope_choice(ui, "This part", sel.map_or("Pick a part", |p| &p.name), sel.map(|p| u64::from(p.qty)), !self.tech_all, "Change every copy of this part on every sheet.")
                }).inner;
                if one.on_disabled_hover_text("Pick a part in the drawing or parts list.").clicked() {
                    self.tech_all = false;
                    if self.screen == crate::Screen::Nesting {
                        self.tech_nest_all = Some(false);
                    }
                }
                let types = design::count(self.parts.len(), "type");
                if scope_choice(ui, "All parts", &types, Some(pieces), self.tech_all, "Change every part in the job.").clicked() {
                    self.tech_all = true;
                    if self.screen == crate::Screen::Nesting {
                        self.tech_nest_all = Some(true);
                    }
                }
            });
        });
        ribbon_group_noted(ui, "Lead-ins", note, |ui| {
            let scope = self.lead_scope;
            let cuts = match scope {
                crate::nest::LeadScope::All => "every cut, holes and outside",
                crate::nest::LeadScope::Holes => "the holes only (the outside keeps its leads)",
                crate::nest::LeadScope::Outline => "the outside only (the holes keep their leads)",
            };
            if ribbon_button_ex(ui, Icon::LeadIn, "Auto\nlead-ins", false, has, true,
                tip(&format!("Put a lead-in and lead-out on {cuts}, in the shape picked under Type, near the spot picked under Position. With Machine tables, each kind of contour (round hole, slot, rectangle…) gets the lead the machine is set up for. Leads you changed by hand stay as they are.")))
                .clicked()
            {
                self.run_tech(TechRerun::AutoLeads);
            }
            if ribbon_button(ui, Icon::Remove, "Delete\nlead-ins", false, has,
                tip(&format!("Take the lead-ins and lead-outs off {cuts}, including ones changed by hand. Each of those cuts then pierces right on the part's edge.")))
                .clicked()
            {
                self.edit_tech(&format!("Lead-ins removed{}", scope_words(scope)), |t, h| TechEdit::DeleteLeads(scope).apply(t, h));
            }
            if ribbon_button(ui, Icon::StandardLeads, "Standard\nleads", false, has, tip(&self.machine_tech_tip())).clicked() {
                self.run_tech(TechRerun::StandardLeads);
            }
            if in_part
                && ribbon_button(ui, Icon::PlaceLead, "Place\nlead-in", false, picked,
                    "Start the cut at the first selected edge.")
                    .clicked()
            {
                self.lead_on_element();
            }
            ui.add_space(4.0);
            ui.vertical(|ui| {
                // Fit the three rows above the ribbon group caption.
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.spacing_mut().interact_size.y = 20.0;
                ui.spacing_mut().button_padding.y = 1.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(design::caption(ui, "Type"));
                    self.smooth_joins(ui);
                });
                let table = crate::leadmenu::table_lines(&self.machine_tech().leads.quality(1).recs, self.unit());
                crate::leadmenu::picker(ui, &mut self.lead_choice, self.lead_menu_demo, "The lead shape Auto lead-ins puts on. Click to see each one.\nTo change just one lead, click that lead on the part.", &table);
                // LE12: which cuts Auto and Delete lead-ins act on.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    use crate::nest::LeadScope;
                    let on = self.lead_scope;
                    let mut to = on;
                    if ui.selectable_label(on == LeadScope::All, "All").on_hover_text("Auto lead-ins and Delete lead-ins act on every cut: holes and the outside.").clicked() {
                        to = LeadScope::All;
                    }
                    if ui.selectable_label(on == LeadScope::Holes, "Holes").on_hover_text("Auto lead-ins and Delete lead-ins act on the holes only; the outside keeps the leads it has.").clicked() {
                        to = LeadScope::Holes;
                    }
                    if ui.selectable_label(on == LeadScope::Outline, "Outline").on_hover_text("Auto lead-ins and Delete lead-ins act on the outside only; the holes keep the leads they have.").clicked() {
                        to = LeadScope::Outline;
                    }
                    self.lead_scope = to;
                });
            });
            ui.add_space(6.0);
            self.position_pad(ui);
        });

        let every = self.unit().len(self.machine_tech().joint_every, 0);
        ribbon_group_noted(ui, "Micro-joints", note, |ui| {
            if ribbon_button(ui, Icon::Joint, "Auto\njoints", false, has,
                tip(&format!("Add micro-joints (small uncut tabs that hold the part in the sheet) on every cut, holes too: about one every {every}, spread evenly. Feature settings stay in effect.")))
                .clicked()
            {
                self.run_tech(TechRerun::AutoJoints);
            }
            if ribbon_button(ui, Icon::Remove, "Delete\njoints", false, has, tip("Take every micro-joint off.")).clicked() {
                self.edit_tech("Micro-joints removed", |t, h| TechEdit::DeleteJoints.apply(t, h));
            }
            if in_part
                && ribbon_button(ui, Icon::PlaceJoint, "Place\nmicro-joint", false, picked,
                    "Leave an uncut tab on each selected edge.")
                    .clicked()
            {
                self.joint_on_elements();
            }
            if ribbon_button(ui, Icon::Gear, "Joint\nsettings", self.show_joint_sizes, true, "Set type, gap and leads. Choose Features to set a count or spacing for individual holes and outlines.").clicked() {
                if !self.show_joint_sizes {
                    self.auto_joints = crate::ct1::for_spec(&self.spec).joint_sizes;
                }
                self.show_joint_sizes = !self.show_joint_sizes;
            }
        });
        self.shred_cutouts_group(ui, note, has);
        ribbon_group_noted(ui, "Loops", note, |ui| {
            if ribbon_button(ui, Icon::Loop, "Auto\nloops", false, has,
                tip("Add a small loop outside every sharp outside corner (90° or tighter), so the corner comes out crisp instead of burnt round. Click again to take them off."))
                .clicked()
            {
                self.run_tech(TechRerun::AutoLoops);
            }
            if ribbon_button(ui, Icon::Remove, "Delete\nloops", false, has, tip("Take the corner loops off.")).clicked() {
                self.edit_tech("Loops removed", |t, h| TechEdit::Loops(false).apply(t, h));
            }
        });
        ribbon_group_noted(ui, "Cut technology", note, |ui| {
            if ribbon_button(ui, Icon::CutTech, "Own\ntechnology", false, has,
                tip("Give the part its own lead, joint and cut settings, starting from the defaults. Without them it is cut with the machine's automatic leads and no joints."))
                .clicked()
            {
                self.edit_tech("Own cut technology", |t, h| TechEdit::Own.apply(t, h));
            }
            if ribbon_button(ui, Icon::Remove, "Remove own\ntechnology", false, has,
                tip("Drop the part's own settings: it goes back to the machine's automatic leads, no joints and no shred lines."))
                .clicked()
            {
                self.edit_tech("Technology removed (automatic again)", |t, h| TechEdit::Delete.apply(t, h));
            }
            if ribbon_button(ui, Icon::SizeBands, "Quality\nby size", self.show_cut_ranges, true,
                "Pick a cut quality by contour size, e.g. cut small holes at a finer, slower quality.")
                .clicked()
            {
                self.show_cut_ranges = !self.show_cut_ranges;
            }
            // The cut technology panel (CS6): on an opened part only.
            if in_part {
                let custom = self.shown_part().is_some_and(|i| self.parts[i].shape == crate::nest::Shape::Custom);
                let tip = if custom {
                    "Choose how each contour is made (cut at a quality, marked, not cut, bend line or left out), then click or drag over the contours."
                } else {
                    "A built-in shape is always cut all round. Open an imported drawing to choose per contour."
                };
                if ribbon_button(ui, Icon::Brush, "Paint\ncontours", self.cut_panel.open, custom, tip).clicked() {
                    self.cut_panel.open = !self.cut_panel.open;
                    self.bevel_panel.open = false;
                    if !self.cut_panel.open {
                        self.cut_panel.row = None;
                    }
                }
                // The Bevel panel (BEV1–BEV3): only an OMAX file tilts the head.
                // ui-check part-bevel bevel_edges_from_the_ribbon_and_take_them_off
                let omax = self.cfg.machine().output == crate::settings::Output::Omax;
                let beveled = self.shown_part().is_some_and(|i| !self.parts[i].bevels.is_empty());
                let tip = if omax { "Cut edges or holes at an angle: weld preparations and countersinks. Set the angle, then click the edges." } else { "Bevels are cut on an OMAX waterjet with a tilting head. Pick that machine on the Sheet tab." };
                if ribbon_button(ui, Icon::Bevel, "Bevel", self.bevel_panel.open, omax || beveled || self.bevel_panel.open, tip).clicked() {
                    self.toggle_bevel_panel();
                }
            }
        });
        // Texts: in the original a text is an element with a type (marking,
        // special or plain note) and gets the marking technology; see MECHANICS.md.
        ribbon_group_noted(ui, "Text", note, |ui| {
            ui.vertical(|ui| {
                // Three compact rows fill exactly a big button's height, so
                // this group's title lines up with the others.
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.spacing_mut().interact_size.y = 21.0;
                ui.spacing_mut().button_padding.y = 1.0;
                ui.add(egui::TextEdit::singleline(&mut self.text_draft).desired_width(118.0).hint_text("Text or #REF")).accessible_name("Part text")
                    .on_hover_text(format!("The text to put on the part. These fill themselves in: {}", crate::nest::TEXT_PARAMS.iter().map(|(k, v)| format!("{k} = {v}")).collect::<Vec<_>>().join(", ")));
                pick_list(ui, "text_kind", Some(118.0), short_kind(self.text_kind), &mut self.text_kind, crate::nest::TextKind::ALL, |k| k.label()).accessible_name("Text technology");
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Height").size(11.0).color(th().text_dim));
                    crate::units::drag_len_in(ui, &mut self.text_height, self.cfg.nesting.units, 2.0, 100.0).accessible_name("Text height");
                    ui.label(RichText::new("Arc").size(11.0).color(th().text_dim));
                    ui.add(egui::DragValue::new(&mut self.text_curve).range(-2000.0..=2000.0).speed(0.5).suffix(" r")).accessible_name("Text curve radius")
                        .on_hover_text("Bend the text round an arc of this radius (mm): 0 = straight, more than 0 = over the top of a circle, less than 0 = round the bottom. Or click a line, arc or circle and press Text on edge.");
                });
            });
            let in_part = self.screen == crate::Screen::Part;
            let on_elem = in_part && !self.sel_elems.is_empty();
            let tip = if on_elem {
                "Put the text beside the line you clicked (along it), or round the arc or circle, inside the material."
            } else if in_part {
                "Then click on the part where the text goes. (Click a line or arc first to put it along that.)"
            } else {
                "Add the text along the bottom of the part."
            };
            let enabled = has && !self.text_draft.trim().is_empty();
            let place_tip = if !enabled { "Select a part and enter the text first.".to_string() }
                else if in_part { tip.to_string() } else { format!("{tip}\n\n{scope}") };
            let place = if on_elem {
                ribbon_button(ui, Icon::TextOnEdge, "Text on\nedge", false, enabled, &place_tip)
            } else if in_part {
                ribbon_button(ui, Icon::Text, "Place\ntext", self.placing_text, enabled, &place_tip)
            } else {
                ribbon_button(ui, Icon::Text, "Add\ntext", false, enabled, &place_tip)
            };
            if place.clicked() {
                if on_elem {
                    self.text_on_element();
                } else if in_part {
                    self.placing_text = !self.placing_text;
                    self.status = if self.placing_text { "Click on the part where the text should start.".into() } else { String::new() };
                } else {
                    let (txt, h, kind) = (self.text_draft.clone(), self.text_height, self.text_kind);
                    self.add_text_to_targets(&txt, h, kind);
                }
            }
            if ribbon_button(ui, Icon::Remove, "Delete\ntexts", false, has, format!("Remove every text from the part.\n\n{scope}")).clicked() && self.on_targets(|p| p.texts.clear()).is_some() {
                self.status = "Texts removed.".into();
            }
        });
        // An opened part can be measured from this tab too (DR7–DR11).
        if in_part {
            self.measure_group(ui, true);
        }
    }

    /// UX5: the middle choice uses the origin in the active coordinate system (AL4, AL14).
    fn position_pad(&mut self, ui: &mut egui::Ui) {
        use crate::controls::Mark;
        let t = th();
        let (pad, _) = ui.allocate_exact_size(Vec2::splat(66.0), Sense::hover());
        let p = ui.painter();
        p.rect(pad.shrink(11.0), 3, t.field, Stroke::new(1.0, t.text_dim), egui::StrokeKind::Middle);
        let cells = [7_u8, 8, 9, 4, 5, 6, 1, 2, 3].map(|pos| {
            let xy = Vec2::new(((pos - 1) % 3) as f32, ((9 - pos) / 3) as f32);
            let r = Rect::from_min_size(pad.min + xy * 22.0, Vec2::splat(22.0));
            let resp = ui.interact(r, ui.scope_id().with(("pos", pos)), Sense::click());
            if resp.clicked() { self.lead_pos = pos; }
            (pos, r, resp)
        });
        for (pos, r, resp) in cells {
            let on = self.lead_pos == pos;
            let ink = if on { Color32::WHITE } else { t.text_dim };
            if on || resp.hovered() || resp.has_focus() {
                p.rect(r.shrink(1.0), 5, if on { t.accent } else { t.accent_soft }, Stroke::new(1.0, t.accent_fg), egui::StrokeKind::Inside);
            }
            if pos == 5 {
                Mark::Origin.paint(p, r.shrink(3.0), ink, ink);
            } else {
                p.circle(r.center(), 3.8, ink, Stroke::new(1.0, if on { t.accent } else { t.panel }));
            }
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, position_words(pos)));
            resp.on_hover_text(position_words(pos));
        }
        let (r, resp) = ui.allocate_exact_size(Vec2::new(84.0, 66.0), Sense::hover());
        let p = ui.painter();
        let at = |x, y| r.min + Vec2::new(x, y);
        p.text(at(42.0, 6.0), egui::Align2::CENTER_CENTER, "Start near", egui::FontId::proportional(11.5), t.text_dim);
        p.text(at(42.0, 20.0), egui::Align2::CENTER_CENTER, position_name(self.lead_pos), egui::FontId::proportional(12.5), t.accent_fg);
        p.rect_filled(Rect::from_min_max(at(2.0, 29.0), r.max), 5, t.canvas_b);
        let plate = Rect::from_min_max(at(22.0, 35.0), at(70.0, 56.0));
        p.rect(plate, 1, Color32::from_rgb(50, 62, 84), Stroke::new(1.0, crate::theme::DARK.text_dim), egui::StrokeKind::Middle);
        for x in [32.0, 60.0] {
            p.circle(at(x, 45.5), 3.3, t.canvas_b, Stroke::new(1.0, crate::theme::DARK.text_dim));
        }
        let origin = at(10.0, 61.0);
        let col = crate::theme::DIAGRAM_ACCENT;
        p.add(egui::Shape::line(vec![at(10.0, 49.0), origin, at(22.0, 61.0)], Stroke::new(1.0, col)));
        if self.lead_pos == 5 {
            p.line_segment([origin, plate.left_bottom()], Stroke::new(1.5, col));
            p.circle_filled(origin, 2.0, col);
        }
        // A schematic of the preference, not a promise about the final
        // pierce. Machine tables and available edges still govern it.
        if (1..=9).contains(&self.lead_pos) {
            let [x, y] = crate::leads::zone_point([0.0, 0.0, 1.0, 1.0], self.lead_pos.into(), crate::cnc::LEAD_ZONE5_POINT);
            let dot = plate.left_bottom() + Vec2::new(x as f32 * plate.width(), -y as f32 * plate.height());
            p.circle(dot, 3.5, t.accent, Stroke::new(1.4, Color32::WHITE));
        }
        resp.on_hover_text("Preferred start for Auto lead-ins. The machine settings and usable edges determine the final position.");
    }

    /// The Micro-joints window: a *Joint* tab (type and sizes, set on a
    /// drawing of one joint), How many (P7) and Features (AM7).
    // ui-check part-joint-features edit_feature_joints
    pub fn joint_sizes_window(&mut self, ctx: &egui::Context) {
        self.cut_ranges_window(ctx);
        if !self.show_joint_sizes {
            return;
        }
        let mut open = true;
        let targets = self.tech_targets();
        let cur = targets.first().and_then(|&i| self.parts[i].tech).unwrap_or_default();
        let mut edit = cur;
        let mt = self.machine_tech();
        let sizes_before = self.auto_joints;
        let mut change = None;
        let unit = self.cfg.nesting.units;
        let applies = self.scope_line();
        let height = if self.joint_tab == 0 { 512.0 } else { 602.0 };
        technology_window(ctx, "Micro-joints", JW + 22.0, height).min_width(JW + 20.0).open(&mut open).show(ctx, |ui| {
            ui.set_width(JW + 20.0);
            design::scope_line(ui, !targets.is_empty(), &applies);
            let rules_on = self.auto_joints != crate::nest::AutoJoints::default();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                if joint_tab(ui, "Joint", self.joint_tab == 0, false).on_hover_text("Joint type, gap and leads").clicked() {
                    self.joint_tab = 0;
                }
                let tip = if rules_on { "Spacing and the count by contour size (size rules are on)" } else { "Spacing and the count by contour size" };
                if joint_tab(ui, "How many", self.joint_tab == 1, rules_on).on_hover_text(tip).clicked() {
                    self.joint_tab = 1;
                }
                if joint_tab(ui, "Features", self.joint_tab == 2, false).on_hover_text("Set micro-joints on individual holes or outlines").clicked() {
                    self.joint_tab = 2;
                }
            });
            if self.joint_tab == 2 {
                if let [i] = targets.as_slice() {
                    change = self.joint_features_ui(ui, *i, mt.joint_every);
                } else {
                    joint_hint(ui, "Choose This part in the Technology ribbon to edit individual features.");
                }
                return;
            }
            // Joint and How many keep separate scroll positions.
            egui::ScrollArea::vertical().id_salt(("micro_joint_options", self.joint_tab)).auto_shrink([false, false]).show(ui, |ui| {
                design::inset(ui, "", |ui| {
                    if self.joint_tab == 0 {
                        ui.add_enabled_ui(!targets.is_empty(), |ui| joint_type_ui(ui, &mut edit, unit));
                    } else {
                        joint_count_ui(ui, &mut edit, &mut self.auto_joints, unit, !targets.is_empty());
                        ui.label(design::secondary("Size limits apply to this machine until it is reloaded."));
                    }
                });
                design::actions(ui, |ui| {
                    let u = self.unit();
                    if self.joint_tab == 0 {
                        let tip = format!(
                            "Use the machine's joint settings: {}, a {} gap, lead-in {} at {}°, lead-out {}.",
                            crate::nest::JointType::from_code(mt.joint_type).map_or("plain gap", |j| j.label()).to_lowercase(),
                            u.len(mt.joint_gap, 2),
                            u.len(mt.joint_lead, 1),
                            mt.joint_angle,
                            u.len(mt.joint_lead_out, 1),
                        );
                        if ui.add_enabled(!targets.is_empty(), egui::Button::new("Machine values")).on_hover_text(tip).on_disabled_hover_text("Select a part first").clicked() {
                            edit.joint_width = mt.joint_gap;
                            edit.joint_lead = mt.joint_lead;
                            edit.joint_lead_out = Some(mt.joint_lead_out);
                            edit.joint_angle = mt.joint_angle;
                            if let Some(jt) = crate::nest::JointType::from_code(mt.joint_type) {
                                edit.joint_type = jt;
                            }
                        }
                    } else {
                        let tip = format!("Use the machine's spacing (one joint every {}) and its joint counts by contour size.", u.len(mt.joint_every, 0));
                        if ui.button("Machine values").on_hover_text(tip).clicked() {
                            self.auto_joints = mt.joint_sizes;
                            if !targets.is_empty() {
                                edit.joint_every = mt.joint_every;
                            }
                        }
                        if ui.button("No size rules").on_hover_text("Every contour counts as medium, with no limit on the number of joints.").clicked() {
                            self.auto_joints = crate::nest::AutoJoints::default();
                        }
                    }
                });
            });
        });
        // The size rules edited here act on the active machine's tables.
        if self.auto_joints != sizes_before {
            crate::ct1::set_joint_sizes(self.auto_joints);
        }
        if !open {
            self.show_joint_sizes = false;
        }
        if let Some((i, picks, rule)) = change {
            match crate::engine::feature_joints(&self.parts[i], &picks, rule) {
                Ok(tech) if tech != self.parts[i].tech => {
                    self.checkpoint();
                    self.parts[i].tech = tech;
                    self.refresh();
                    self.status = format!("Updated micro-joints on {}.", design::count(picks.len(), "feature"));
                }
                Ok(_) => {}
                Err(e) => self.status = e,
            }
        }
        if edit != cur && !targets.is_empty() {
            let (jt, w, l, lo, a, every) = (edit.joint_type, edit.joint_width, edit.joint_lead, edit.joint_lead_out, edit.joint_angle, edit.joint_every);
            // A gap or spacing set here is the programmer's: a gas change
            // leaves it (GS14).
            let (own_w, own_every) = (w != cur.joint_width, every != cur.joint_every);
            self.edit_tech(&format!("Micro-joints: {}", jt.label().to_lowercase()), |t, _| {
                let mut x = t.unwrap_or_default();
                x.joint_type = jt;
                x.joint_width = w;
                x.joint_lead = l;
                x.joint_lead_out = lo;
                x.joint_angle = a;
                x.joint_every = every;
                if own_w {
                    x.joint_width_machine = None;
                }
                if own_every {
                    x.joint_every_machine = None;
                }
                *t = Some(x);
            });
        }
    }

    /// AM7: part drawing selections count edges, but the rule applies once per cut.
    fn joint_features_ui(&self, ui: &mut egui::Ui, i: usize, machine_every: f64) -> Option<(usize, Vec<usize>, Option<JointRule>)> {
        let part = &self.parts[i];
        let tech = part.tech.unwrap_or_default();
        let unit = self.unit();
        let list = crate::engine::contours::list(part);
        let cuts = crate::dxf::cut_order(&list);
        let plan = self.part_plans.plan(&self.parts, i, &self.spec);
        let mut planned = vec![0; cuts.len()];
        for c in &plan.contours {
            if let Some(n) = planned.get_mut(c.contour) {
                *n = c.joints.len();
            }
        }
        let mut selected = vec![];
        if self.screen == crate::Screen::Part && self.shown_part() == Some(i) {
            selected.extend(self.sel_elem_info.iter().filter_map(|e| cuts.get(e.0).copied()));
            selected.sort_unstable();
            selected.dedup();
        }
        let every = if tech.joint_every > 0.0 { tech.joint_every } else { machine_every };
        let mut change = None;
        joint_section(ui, "Joints by feature", "Count sets a target. Every uses the machine’s size limits. Short edges and nearby leads can reduce the planned count. Hand-placed joints are included in the total.");
        joint_hint(ui, "Pick edges in Part or edit a row below. Choose Part to follow the part settings. Off also clears hand picks.");
        if !selected.is_empty() {
            let title = if selected.len() == 1 { format!("Selected feature {}", selected[0] + 1) } else { format!("{} selected features", selected.len()) };
            ui.label(design::heading(ui, &title, 14.0));
            let first = tech.joint_rule(self.sel_elem_info[0].0);
            let common = self.sel_elem_info.iter().all(|e| tech.joint_rule(e.0) == first);
            if let Some(rule) = feature_controls(ui, &title, common.then_some(first), every, unit) {
                change = Some((i, selected.clone(), rule));
            }
        }
        egui::ScrollArea::vertical().id_salt(("joint_features", i)).show(ui, |ui| {
            for (ci, &k) in cuts.iter().enumerate() {
                ui.push_id(k, |ui| {
                    ui.separator();
                    let kind = if ci + 1 == cuts.len() { "Outline" } else { "Hole" };
                    let picked = selected.binary_search(&k).is_ok();
                    let n = planned[ci];
                    let rule = tech.joint_rule(ci);
                    let feature = format!("{kind} {}", k + 1);
                    let title = format!("{feature}{}  ·  {n} planned", if picked { " (selected)" } else { "" });
                    ui.label(design::heading(ui, title, 14.0));
                    let [x, y, x1, y1] = crate::nest::bbox_of(&list[k].pts);
                    joint_hint(ui, &format!("{}  ·  Centre X {}  Y {}", unit.size(x1 - x, y1 - y, 1), unit.num((x + x1) / 2.0), unit.num((y + y1) / 2.0)));
                    if let Some(rule) = feature_controls(ui, &feature, Some(rule), every, unit) {
                        change = Some((i, vec![k], rule));
                    }
                });
            }
        });
        change
    }
}

/// Mixed picks have no active button. Return only explicit edits, including
/// choosing Part (None) to remove the override.
// ui-check part-joint-features edit_feature_joints
fn feature_controls(ui: &mut egui::Ui, feature: &str, current: Option<Option<JointRule>>, every: f64, unit: crate::units::LenUnit) -> Option<Option<JointRule>> {
    use JointRule::*;
    let mut change = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let rule = current.flatten();
        if ui.selectable_label(current == Some(None), "Part").clicked() {
            change = Some(None);
        }
        if ui.selectable_label(rule == Some(Off), "Off").on_hover_text("Remove all joints on this feature, including hand picks").clicked() {
            change = Some(Some(Off));
        }
        let by_count = matches!(rule, Some(Count(_)));
        if ui.selectable_label(by_count, "Count").clicked() && !by_count {
            change = Some(Some(Count(1)));
        }
        if let Some(Count(mut n)) = rule {
            if ui.add(egui::DragValue::new(&mut n).range(1..=999)).accessible_name(format!("{feature} joint count")).changed() {
                change = Some(Some(Count(n)));
            }
        }
        let by_spacing = matches!(rule, Some(Every(_)));
        if ui.selectable_label(by_spacing, "Every").clicked() && !by_spacing {
            change = Some(Some(Every(every.clamp(0.1, 5000.0))));
        }
        if let Some(Every(mut d)) = rule {
            if ui.add(crate::units::len_drag(&mut d, unit, 0.1, 5000.0)).accessible_name(format!("{feature} joint spacing")).changed() {
                change = Some(Some(Every(d)));
            }
        }
    });
    change
}

/// UX10: keep the quantity aligned and the scope readable even when the
/// selected reference is much longer than the space left on the ribbon.
fn scope_choice(ui: &mut egui::Ui, label: &str, item: &str, count: Option<u64>, selected: bool, hint: &str) -> egui::Response {
    let title = format!("{label} · {item}");
    let pieces = count.map_or_else(String::new, |n| design::count(n, "pc"));
    let icon = selected.then_some(crate::controls::Mark::Check);
    design::record_with_hint(ui, &title, "", &pieces, icon, selected, hint)
}

/// Pinned scope and tabs sit above an independently scrolling form.
/// A short screen needs enough room for a full dimensioned diagram.
fn technology_window<'a>(ctx: &egui::Context, name: &str, width: f32, height: f32) -> egui::Window<'a> {
    let available = ctx.content_rect().height();
    let room = (available - (available - 448.0).clamp(18.0, 250.0)).max(200.0);
    design::inspector(ctx, name, width, height)
        .vscroll(false)
        .min_height(200.0)
        .max_height((available - 18.0).max(200.0))
        .default_height(height.min(room))
}

/// Width of the Micro-joints window's content.
const JW: f32 = 368.0;

/// Size rules are identified on their tab even when editing the joint.
fn joint_tab(ui: &mut egui::Ui, text: &str, on: bool, rules: bool) -> egui::Response {
    let label = if rules { format!("{text} · Rules on") } else { text.to_owned() };
    design::tab(ui, &label, on)
}

/// A section title with an (i) that explains it on hover.
fn joint_section(ui: &mut egui::Ui, title: &str, tip: &str) {
    ui.horizontal(|ui| {
        ui.label(design::heading(ui, title, 14.0));
        if !tip.is_empty() {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
            let c = if resp.hovered() { th().text } else { th().text_dim };
            ui.painter().circle_stroke(r.center(), 6.0, Stroke::new(1.0, c));
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "i", egui::FontId::proportional(9.5), c);
            resp.on_hover_text(tip);
        }
    });
}

fn joint_hint(ui: &mut egui::Ui, s: &str) {
    ui.label(design::secondary(s));
}

/// The Joint tab: the four types as pictures, then one joint drawn large
/// with its size boxes on the sizes they set.
fn joint_type_ui(ui: &mut egui::Ui, edit: &mut PartTech, unit: crate::units::LenUnit) {
    use crate::jointpics as jp;
    use crate::nest::JointType;
    joint_section(ui, "Type", "");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let tw = (JW - 18.0) / 4.0;
        for (jt, name) in JointType::ALL.into_iter().zip(["Plain gap", "Square leads", "Angled leads", "Corner"]) {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(tw, tw / 2.0 + 24.0), Sense::click());
            let on = edit.joint_type == jt;
            let p = ui.painter();
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), on, name));
            let fill = if on { th().accent_soft } else if resp.hovered() || resp.has_focus() { th().hover } else { th().card };
            p.rect_filled(r, CornerRadius::same(7), fill);
            p.rect_stroke(r, CornerRadius::same(7), Stroke::new(if on || resp.has_focus() { 1.5 } else { 1.0 }, if on || resp.has_focus() { th().accent } else { th().border }), egui::StrokeKind::Inside);
            jp::type_tile(p, Rect::from_min_size(r.min + Vec2::splat(4.0), Vec2::new(tw - 8.0, (tw - 8.0) / 2.0)), jt);
            p.text(r.center_bottom() - Vec2::new(0.0, 5.0), egui::Align2::CENTER_BOTTOM, name, egui::FontId::proportional(11.0), if on { th().text_strong } else { th().text });
            if resp.on_hover_text(jt.label()).clicked() {
                edit.joint_type = jt;
            }
        }
    });
    ui.add_space(4.0);
    joint_section(
        ui,
        "Sizes",
        "Type a size in the box on the drawing. Each gap sits on one line or arc longer than the gap; a joint next to a corner goes on the corner.",
    );
    let jt = edit.joint_type;
    let r = Rect::from_min_size(ui.cursor().min, Vec2::new(JW, jp::joint_height(jt, JW)));
    let m = jp::joint(ui.painter(), r, jt);
    // A child ui over the drawing: boxes placed on it leave the rest of the
    // window where it was.
    ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
        let fw = if unit == crate::units::LenUnit::Inch { 74.0 } else { 66.0 };
        let at = |c: egui::Pos2, w: f32| Rect::from_center_size(c, Vec2::new(w, 18.0));
        ui.put(at(m.gap, fw), crate::units::len_drag(&mut edit.joint_width, unit, 0.05, 10.0)).on_hover_text("Gap: the bit left uncut that holds the part in the sheet");
        if let Some(c) = m.lead_out {
            let mut out = edit.joint_lead_out.unwrap_or(edit.joint_lead);
            let field = crate::units::len_drag_word(&mut out, unit, 0.0, 50.0, "None", |v| v <= 0.0, 0.0);
            if ui.put(at(c, fw), field).accessible_name("Joint lead-out").on_hover_text("Lead-out: how far the cut runs out into the scrap before the gap, square to the contour. None = the beam just stops at the gap").changed() {
                edit.joint_lead_out = Some(out);
            }
        }
        if let Some(c) = m.lead_in {
            ui.put(at(c, fw), crate::units::len_drag(&mut edit.joint_lead, unit, 0.0, 50.0)).accessible_name("Joint lead-in").on_hover_text("Lead-in: how far off the contour the cut re-pierces after the gap, square to the contour");
        }
        if let Some(c) = m.angle {
            ui.put(at(c, 48.0), egui::DragValue::new(&mut edit.joint_angle).range(1.0..=90.0).speed(0.5).suffix("°")).accessible_name("Joint lead angle").on_hover_text("The leads' angle to the contour: 90° is square to it, less leans them further away from the gap");
        }
    });
    ui.advance_cursor_after_rect(r);
    ui.add_space(2.0);
    jp::legend(ui, jt.has_leads());
    joint_hint(
        ui,
        match jt {
            JointType::Gap => "The beam goes off across the gap and back on after it. No leads.",
            JointType::Corner => "Joints go on the outside corners first. Drag the red handle on a joint in the Part view to bend its leads.",
            _ => "Cuts out into the scrap, stops, re-pierces and cuts back in. Drag the red handle on a joint in the Part view to bend its leads.",
        },
    );
}

/// The colors identify regions on a dark diagram. Put a sample of each
/// beside its name so the lettering stays legible on a light surface.
fn size_key(ui: &mut egui::Ui, name: &str, c: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
        ui.painter().rect_filled(r, 2, c);
        ui.painter().rect_stroke(r, 2, Stroke::new(1.0, Color32::from_black_alpha(64)), egui::StrokeKind::Inside);
        ui.label(design::heading(ui, name, 12.0));
    });
}

/// The How many tab: the spacing, the size map with its limits and the
/// fewest / most joints for each size class (rule P7).
fn joint_count_ui(ui: &mut egui::Ui, edit: &mut PartTech, aj: &mut crate::nest::AutoJoints, unit: crate::units::LenUnit, has_part: bool) {
    use crate::jointpics as jp;
    joint_section(ui, "Spacing", "Auto joints puts one joint per this length of each contour, holes too. Off = a fixed number of joints, on the outside only.");
    let (r, _) = ui.allocate_exact_size(Vec2::new(JW, 80.0 * JW / 336.0), Sense::hover());
    jp::spacing(ui.painter(), r);
    ui.add_enabled_ui(has_part, |ui| {
        hrow(ui, "One joint every", |ui| ui.add_sized([84.0, 18.0], crate::units::len_drag_word(&mut edit.joint_every, unit, 0.0, 5000.0, "Off", |v| v <= 0.0, 0.0)));
    });
    ui.separator();
    joint_section(
        ui,
        "Size classes",
        "Each contour is sorted by its box: small if it fits inside the small size, large if it reaches the large size both ways, otherwise medium. Holes and parts each have their own counts.",
    );
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(92.0, 92.0), Sense::hover());
        jp::size_map(ui.painter(), r, aj);
        ui.vertical(|ui| {
            let none = |v: f64| v <= 0.0;
            let pair = |ui: &mut egui::Ui, name: &str, c: Color32, v: &mut [f64; 2], large: bool| {
                size_key(ui, name, c);
                for (k, axis) in ["Width", "Height"].into_iter().enumerate() {
                    if k == 1 {
                        ui.label("×");
                    }
                    let f = if large {
                        crate::units::len_drag_word(&mut v[k], unit, 0.0, jp::NO_LIMIT_MM, "No limit", jp::is_no_limit, jp::NO_LIMIT_MM)
                    } else {
                        crate::units::len_drag_word(&mut v[k], unit, 0.0, jp::NO_LIMIT_MM, "None", none, 0.0)
                    };
                    ui.add_sized([76.0, 18.0], f).accessible_name(format!("{name} {axis}")).on_hover_text(axis);
                }
                ui.end_row();
            };
            // A grid, so the boxes and × line up whatever each box shows.
            egui::Grid::new("aj_sizes").num_columns(4).min_col_width(0.0).spacing([3.0, 6.0]).show(ui, |ui| {
                pair(ui, "Small up to", jp::SMALL, &mut aj.small, false);
                pair(ui, "Large from", jp::LARGE, &mut aj.large, true);
            });
            size_key(ui, "Medium · all other sizes", jp::MEDIUM);
        });
    });
    ui.add_space(4.0);
    joint_section(ui, "Joints per contour", "Click a box to set the fewest and most joints for that size. Grey = it follows Every contour.");
    let general = *aj;
    egui::Grid::new("aj_counts").num_columns(4).spacing([6.0, 5.0]).show(ui, |ui| {
        ui.label("");
        for (name, c) in [("Small", jp::SMALL), ("Medium", jp::MEDIUM), ("Large", jp::LARGE)] {
            size_key(ui, name, c);
        }
        ui.end_row();
        for (row, hole) in [("Parts", false), ("Holes", true)] {
            ui.label(row);
            for k in 0..3 {
                let pair = if hole { &mut aj.holes[k] } else { &mut aj.parts[k] };
                count_cell(ui, pair, &general, if hole { "Holes" } else { "Parts" }, ["small", "medium", "large"][k]);
            }
            ui.end_row();
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Every contour").color(th().text_dim)).on_hover_text("The limits a size class follows when it has none of its own");
        ui.label("fewest");
        ui.add(egui::DragValue::new(&mut aj.min).range(0..=999)).accessible_name("Fewest joints per contour");
        ui.label("most");
        ui.add(egui::DragValue::new(&mut aj.max).range(0..=99999).custom_formatter(|v, _| if v >= jp::NO_LIMIT_COUNT as f64 { "No limit".into() } else { format!("{v:.0}") }).custom_parser(no_limit_count)).accessible_name("Most joints per contour");
    });
}

/// "no limit" typed in a count box.
fn no_limit_count(s: &str) -> Option<f64> {
    let t = s.trim().to_ascii_lowercase();
    if t.is_empty() || (t.len() >= 2 && "no limit".starts_with(&t)) { Some(99999.0) } else { t.parse().ok() }
}

/// One size class's count, as words ("any", "0–2"); a click opens its
/// fewest / most.
fn count_cell(ui: &mut egui::Ui, pair: &mut [i32; 2], general: &crate::nest::AutoJoints, what: &str, size: &str) {
    use crate::jointpics as jp;
    let (text, follows) = jp::range_text(*pair, general);
    let state = if follows { "follows Every contour" } else { "custom limits" };
    let label = format!("{what}, {size} · {text} · {state}");
    let resp = ui.add_sized([82.0, 26.0], egui::Button::new(RichText::new(text).color(if follows { th().text_dim } else { th().text_strong })));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &label));
    let resp = resp.on_hover_text(format!("{label}\nSet the fewest and most joints for each contour."));
    // A plain popup (not a menu, whose buttons have no frame), above the cell
    // so it stays over the window.
    let menu = egui::Popup::from_toggle_button_response(&resp)
        .align(egui::RectAlign::TOP_START)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    design::popup(&resp, menu, |ui| {
        ui.set_min_width(240.0);
        ui.label(design::heading(ui, format!("{what} · {size}"), 14.0));
        ui.label(design::secondary("Joints per contour"));
        let same = |v: f64, _: std::ops::RangeInclusive<usize>| if v < 0.0 { "as Every contour".into() } else if v >= jp::NO_LIMIT_COUNT as f64 { "No limit".into() } else { format!("{v:.0}") };
        egui::Grid::new("cell").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            grid_row(ui, "Fewest", |ui| ui.add(egui::DragValue::new(&mut pair[0]).range(-1..=999).custom_formatter(same)));
            grid_row(ui, "Most", |ui| ui.add(egui::DragValue::new(&mut pair[1]).range(-1..=99999).custom_formatter(same).custom_parser(no_limit_count)));
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button("None").on_hover_text("No joints on these contours").clicked() {
                *pair = [0, 0];
            }
            if ui.button("Any").on_hover_text("No limit either way").clicked() {
                *pair = [0, jp::NO_LIMIT_COUNT];
            }
            if ui.button("As Every contour").on_hover_text("Inherit the limits in Every contour").clicked() {
                *pair = [-1, -1];
            }
        });
    });
}

impl App {
    /// Cut quality by contour size (CT1): each contour's equivalent radius √(area / π) picks the first
    /// matching row; contours outside every row take the part's quality or the machine's size band (CQ1).
    /// Says what the rows are for, what Auto does without them and what each quality means (CQ8).
    pub fn cut_ranges_window(&mut self, ctx: &egui::Context) {
        if !self.show_cut_ranges {
            return;
        }
        let mut open = true;
        let targets = self.tech_targets();
        let cur = targets.first().and_then(|&i| self.parts[i].tech).unwrap_or_default();
        let mut edit = cur;
        // The first target's contours, to show the quality each one takes.
        let mt = self.machine_tech();
        let guide = crate::engine::qualityguide::guide(&self.spec, &mt, &self.cfg.machine());
        let u = self.cfg.nesting.units;
        let ex = crate::cutpanel::Explain { guide: &guide, unit: u };
        // With the qualities set on its contours by hand (CQ6).
        let geo = targets.first().map(|&i| (self.parts[i].geometry(), self.parts[i].cut_qualities()));
        technology_window(ctx, "Quality by size", 480.0, 538.0).min_width(438.0).open(&mut open).show(ctx, |ui| {
            design::scope_line(ui, !targets.is_empty(), &self.scope_line());
            egui::ScrollArea::vertical().id_salt("quality_by_size").auto_shrink([false, false]).show(ui, |ui| {
                design::section(ui, "Contour ranges", "Use the radius of a circle with the same area. From includes the limit and Up to excludes it. A painted quality takes priority.", |ui| {
                    ui.add_enabled_ui(!targets.is_empty(), |ui| {
                        egui::Grid::new("cut_ranges").num_columns(4).spacing([10.0, 6.0]).show(ui, |ui| {
                            ui.label("");
                            grid_head(ui, ["From r", "Up to r", "Quality"], |h| RichText::new(h).strong());
                            for (k, row) in edit.cut_ranges.iter_mut().enumerate() {
                                ui.checkbox(&mut row.on, format!("Row {}", k + 1));
                                crate::units::drag_len_in(ui, &mut row.min_r, self.cfg.nesting.units, 0.0, 99999.0).accessible_name(format!("Row {} minimum radius", k + 1));
                                crate::units::drag_len_in(ui, &mut row.max_r, self.cfg.nesting.units, 0.0, 99999.0).accessible_name(format!("Row {} upper radius limit", k + 1));
                                egui::ComboBox::from_id_salt(("cut_q", k)).width(150.0).selected_text(quality_text(&mt.qualities, row.quality)).show_choices(ui, |ui| {
                                    for q in offered_qualities(&mt.qualities) {
                                        ui.selectable_value(&mut row.quality, q, quality_text(&mt.qualities, q)).on_hover_ui(|ui| quality_card(ui, ex, &mt.qualities, q));
                                    }
                                }).response.accessible_name(format!("Row {} cut quality", k + 1));
                                ui.end_row();
                            }
                        });
                    });
                    for why in crate::engine::qualityguide::range_warnings(&edit.cut_ranges, u) {
                        design::message(ui, Tone::Warning, &why);
                    }
                });
                if let Some((g, hand)) = &geo {
                    let name = &self.parts[targets[0]].name;
                    ui.label(design::heading(ui, format!("{name} · Contour preview"), 14.0));
                    // Equal contours that get the same quality the same way show as one line.
                    let mut lines: Vec<(String, crate::nest::CutQuality, String, bool, usize)> = vec![];
                    for (k, (hole, pts)) in g.holes.iter().map(|h| (true, h)).chain(std::iter::once((false, &g.outline))).enumerate() {
                        let (q, from) = crate::cnc::contour_quality(&edit, &mt, pts, hand.get(k).copied().flatten());
                        let r = crate::cnc::contour_radius(pts);
                        let what = format!("{} r {}", if hole { "Hole" } else { "Outside" }, u.len(r, 1));
                        let why = from_words(from, &edit.cut_ranges, r);
                        let by_row = from == crate::cnc::QualityFrom::SizeRange;
                        match lines.iter_mut().find(|l| l.0 == what && l.1 == q && l.2 == why) {
                            Some(l) => l.4 += 1,
                            None => lines.push((what, q, why, by_row, 1)),
                        }
                    }
                    egui::ScrollArea::vertical().max_height(180.0).id_salt("cut_ranges_contours").show(ui, |ui| {
                        for (what, q, why, by_row, n) in lines {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let count = if n > 1 { format!("{n} × ") } else { String::new() };
                                ui.label(RichText::new(format!("{count}{what} →")).size(11.5).color(th().text_dim));
                                quality_dot(ui, &mt.qualities, q);
                                ui.label(RichText::new(mt.qualities.label(q)).size(11.5).color(if by_row { th().text_strong } else { th().text }))
                                    .on_hover_ui(|ui| quality_card(ui, ex, &mt.qualities, q));
                                ui.label(RichText::new(format!("({why})")).size(11.5).color(th().text_dim));
                            });
                        }
                    });
                }
                design::inset(ui, "", |ui| {
                    // CQ1: even one enabled part range bypasses machine size bands.
                    // This preview, like the contour list, describes the first part.
                    let explanation = match (edit.cut_ranges.iter().any(|r| r.on), edit.quality) {
                        (true, Some(q)) => format!("Outside these rows the part uses its own quality, {}. Machine size bands are off.", mt.qualities.label(q)),
                        (true, None) => format!("Outside these rows the part uses the default, {}. Machine size bands are off.", mt.qualities.label(crate::nest::CutQuality::FALLBACK)),
                        (false, Some(q)) => format!("No rows are on. The part uses its own quality, {}.", mt.qualities.label(q)),
                        (false, None) => guide.auto_sentence(u, &mt.qualities),
                    };
                    ui.label(design::secondary(explanation));
                    crate::cutpanel::about_qualities(ui, ex, &mt.qualities, "cut_ranges_about");
                });
                ui.add_space(4.0);
                let example = crate::nest::CutRange::default();
                let note = format!("Replace the current rows with one rule. Contours below {} radius use {}.", u.show(example.max_r), mt.qualities.label(example.quality));
                design::inset(ui, "Small contour example", |ui| {
                    ui.label(design::secondary(&note));
                    if ui.add_enabled(!targets.is_empty(), egui::Button::new("Apply example"))
                        .on_hover_text(&note).on_disabled_hover_text("Select a part first").clicked() {
                        edit.cut_ranges = Default::default();
                        edit.cut_ranges[0].on = true;
                    }
                });
            });
        });
        if !open {
            self.show_cut_ranges = false;
        }
        if edit.cut_ranges != cur.cut_ranges && !targets.is_empty() {
            let ranges = edit.cut_ranges;
            self.edit_tech("Cut technology by size", |t, _| {
                let mut x = t.unwrap_or_default();
                x.cut_ranges = ranges;
                *t = Some(x);
            });
        }
    }
}

/// Why a contour is cut at its quality, in the words of the Quality by size
/// window (CQ1): which of this part's rows, by hand, the part's quality,
/// the machine's size band, or nothing.
fn from_words(from: crate::cnc::QualityFrom, rows: &[crate::nest::CutRange], r: f64) -> String {
    use crate::cnc::QualityFrom as F;
    match from {
        F::Hand => "painted by hand".into(),
        F::SizeRange => match rows.iter().position(|c| c.on && c.min_r <= r && r < c.max_r) {
            Some(k) => format!("row {}", k + 1),
            None => "a size row".into(),
        },
        F::Part => "part's quality".into(),
        F::SizeBand => "Auto by size".into(),
        F::Fallback => "Auto's default".into(),
    }
}

/// A quality's hover card in the pickers: its name, then what it means for
/// the sheet in hand (CQ8).
pub fn quality_card(ui: &mut egui::Ui, ex: crate::cutpanel::Explain, names: &crate::qualities::CutQualities, q: crate::nest::CutQuality) {
    ui.set_max_width(290.0);
    ui.label(RichText::new(names.label(q)).strong().size(13.0).color(th().text_strong));
    let row = ex.guide.row(q);
    for s in row.explain(ex.guide, ex.unit) {
        ui.add(egui::Label::new(RichText::new(s).size(12.0)).wrap());
    }
    if !row.known() {
        ui.add(egui::Label::new(RichText::new("Not set up yet: name it in Settings → Machines → Cut qualities.").size(11.5).color(th().text_dim)).wrap());
    }
}

/// A part's own cut quality on screen: the machine's name for it (CQ4), or
/// "Auto" when the machine picks by contour size (CQ1; agents' `auto`).
pub fn part_quality_label(q: Option<crate::nest::CutQuality>, names: &crate::qualities::CutQualities) -> String {
    q.map_or_else(|| "Auto".to_string(), |q| names.label(q))
}

/// A cut quality's colour on screen (CQ5).
pub fn quality_colour(names: &crate::qualities::CutQualities, q: crate::nest::CutQuality) -> egui::Color32 {
    let [r, g, b] = names.colour(q);
    egui::Color32::from_rgb(r, g, b)
}

/// CQ4, CQ5: a bordered swatch remains visible even for a white or
/// black quality on a matching theme.
fn draw_quality(p: &egui::Painter, rect: Rect, colour: Color32) {
    p.circle(rect.center(), 5.0, colour, Stroke::new(1.0, th().control_edge));
}

pub fn quality_dot(ui: &mut egui::Ui, names: &crate::qualities::CutQualities, q: crate::nest::CutQuality) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
    draw_quality(ui.painter(), r, quality_colour(names, q));
}

pub fn quality_text(names: &crate::qualities::CutQualities, q: crate::nest::CutQuality) -> (egui::Atom<'static>, String) {
    let colour = quality_colour(names, q);
    let mark = egui::Atom::paint(Vec2::splat(13.0), move |ui, a| draw_quality(ui.painter(), a.rect, colour));
    (mark, names.label(q))
}

/// The qualities a picker lists: every one the machine doesn't hide (CQ4). A
/// hidden quality already chosen stays chosen and shows as the picker's text.
pub fn offered_qualities(names: &crate::qualities::CutQualities) -> Vec<crate::nest::CutQuality> {
    crate::nest::CutQuality::all().filter(|&q| names.offered(q)).collect()
}

#[cfg(test)]
mod picker_tests {
    use eframe::egui;

    #[test]
    fn technology_scope_counts_copies_and_limits_a_long_reference_to_its_row() {
        let mut app = crate::App::new(Some("demo.png".into()));
        app.parts.truncate(2);
        app.parts[0].qty = u32::MAX;
        app.parts[1].qty = 8;
        app.tech_all = true;
        assert!(app.scope_line().contains("4294967303 pcs"));
        let ctx = egui::Context::default();
        let name = "DEMO flange extension ".repeat(16);
        let mut sizes = vec![];
        ctx.run_ui(Default::default(), |ui| {
            ui.set_width(262.0);
            sizes.clear();
            for (item, count, on) in [(&name[..], 8, true), ("2 types", 4_294_967_303, false)] {
                sizes.push(super::scope_choice(ui, "This part", item, Some(count), on, "Every copy").rect.size());
            }
        }).textures_delta.clear();
        assert_eq!(sizes, vec![egui::vec2(262.0, 34.0); 2]);
    }

    #[test]
    fn edit_feature_joints() {
        use crate::nest::JointRule;
        use egui::{Event, PointerButton};
        let mut app = crate::App::new(Some("demo.png".into()));
        let i = app.parts.iter().position(|p| p.name == "Square hole").unwrap();
        app.sel_part = Some(i);
        app.tech_all = false;
        app.show_joint_sizes = true;
        app.parts[i].tech.as_mut().unwrap().joint_every = 80.0;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut time = 0.0;
        let mut frame = |app: &mut crate::App, events| {
            time += 0.1;
            let input = egui::RawInput { events, time: Some(time), ..Default::default() };
            let mut out = ctx.run_pass(input, |ctx| app.joint_sizes_window(ctx));
            out.textures_delta.clear();
            out
        };
        for (label, want) in [("Features", None), ("Count", Some(JointRule::Count(1))), ("Every", Some(JointRule::Every(80.0))), ("Off", Some(JointRule::Off)), ("Part", None)] {
            for _ in 0..4 {
                frame(&mut app, vec![]);
            }
            let out = frame(&mut app, vec![]);
            let pos = crate::ui_parts::text_center(&out, label).unwrap_or_else(|| panic!("Missing {label}: {}", crate::ui_parts::shown_text(&out)));
            frame(&mut app, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(&mut app, vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() }]);
            }
            assert_eq!(app.joint_tab, 2);
            let t = app.parts[i].tech.unwrap();
            assert_eq!(t.joint_rule(0), want, "{label}");
            assert_eq!(t.joint_rule(1), None);
            assert_eq!(t.micro_joints, 4);
            let field = match want {
                Some(JointRule::Count(_)) => "Hole 1 joint count",
                Some(JointRule::Every(_)) => "Hole 1 joint spacing",
                _ => continue,
            };
            let out = frame(&mut app, vec![]);
            let tree = out.platform_output.accesskit_update.unwrap();
            assert!(tree.nodes.iter().any(|(_, n)| egui::accessibility::is_input(n.role()) && n.label() == Some(field)), "Missing {field}");
        }
    }

    #[test]
    fn technology_inspectors_keep_the_target_and_tabs_visible_while_scrolling() {
        use egui::{Event, MouseWheelSource, MouseWheelUnit, RawInput, TouchPhase};
        use crate::ui_parts::text_center;
        for joints in [true, false] {
            let ctx = egui::Context::default();
            let mut app = crate::App::new(Some("demo.png".into()));
            app.show_joint_sizes = joints;
            app.joint_tab = 1;
            app.show_cut_ranges = !joints;
            app.tech_all = false;
            app.sel_part = Some(1);
            app.parts[1].name = "DEMO frame extension ".repeat(12);
            let title = app.scope_line();
            let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(692.0, 462.0));
            let mut top = None;
            for frame in 0..15 {
                let mut events = vec![Event::PointerMoved(egui::pos2(410.0, 330.0))];
                if frame == 7 {
                    events.push(Event::MouseWheel {
                        unit: MouseWheelUnit::Point, delta: egui::vec2(0.0, -1200.0),
                        phase: TouchPhase::Move, source: MouseWheelSource::Unknown, modifiers: egui::Modifiers::NONE,
                    });
                }
                let input = RawInput { screen_rect: Some(bounds), time: Some(frame as f64 * 0.14), events, ..Default::default() };
                let mut out = ctx.run_pass(input, |c| app.joint_sizes_window(c));
                out.textures_delta.clear();
                let action = if joints { "No size rules" } else { "Apply example" };
                if frame == 6 {
                    top = text_center(&out, &title);
                    assert!(top.is_some_and(|pos| bounds.contains(pos)), "{top:?}");
                    assert!(text_center(&out, action).is_none_or(|p| !bounds.contains(p)));
                }
                if frame == 14 {
                    assert_eq!(top, text_center(&out, &title));
                    if joints { assert!(text_center(&out, "Joint").is_some_and(|p| bounds.contains(p))); }
                    assert!(text_center(&out, action).is_some_and(|p| bounds.contains(p)), "{action} must be reachable");
                }
            }
        }
    }

    #[test]
    fn smooth_joins_follow_the_selected_cuts_and_process() {
        use crate::machine::MachineKind;
        let mut app = crate::App::new(Some("demo.png".into()));
        app.sel_part = Some(0);
        app.tech_all = false;
        app.lead_scope = crate::nest::LeadScope::Holes;
        app.spec.machine = MachineKind::Laser;
        let ctx = egui::Context::default();
        let frame = |app: &mut crate::App, events| {
            let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| app.smooth_joins(ui));
            out.textures_delta.clear();
            crate::ui_parts::text_center(&out, "Smooth joins").unwrap()
        };
        for on in [true, false] {
            let pos = frame(&mut app, vec![]);
            let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            frame(&mut app, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(&mut app, vec![button(false)]);
            let setting = app.parts[0].tech.unwrap_or_default().smooth_leads;
            assert_eq!(setting.enabled(MachineKind::Laser, true), on);
            assert!(!setting.enabled(MachineKind::Laser, false));
            assert!(!setting.enabled(MachineKind::Plasma, true));
        }
    }

    #[test]
    fn shred_cutouts_from_the_ribbon() {
        // HD2, HD4, HD13: Cross, Auto shred, then Delete shred, clicked.
        use crate::nest::ShredPattern;
        use egui::{Event, PointerButton};
        let mut app = crate::App::new(Some("demo.png".into()));
        let i = app.parts.iter().position(|p| p.name == "Square hole").unwrap();
        app.sel_part = Some(i);
        app.tech_all = false;
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let mut click = |app: &mut crate::App, label: &str| {
            let mut pos = None;
            for k in 0..5 {
                time += 0.1;
                let events = match (k, pos) {
                    (2, Some(p)) => vec![Event::PointerMoved(p)],
                    (3 | 4, Some(p)) => vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: k == 3, modifiers: Default::default() }],
                    _ => vec![],
                };
                let mut out = ctx.run_ui(egui::RawInput { events, time: Some(time), ..Default::default() }, |ui| app.shred_cutouts_group(ui, None, true));
                out.textures_delta.clear();
                if k == 1 {
                    pos = Some(crate::ui_parts::text_center(&out, label).unwrap_or_else(|| panic!("Missing {label}: {}", crate::ui_parts::shown_text(&out))));
                }
            }
        };
        let shredded = |app: &crate::App| crate::engine::shred::shredded(&app.parts[i]).into_iter().filter(|&s| s).count();
        click(&mut app, "Cross");
        assert_eq!(app.shred_draft.pattern, ShredPattern::Cross);
        assert_eq!(shredded(&app), 0, "picking the pattern alone changes no part");
        click(&mut app, "Auto\nshred");
        let t = app.parts[i].tech.unwrap();
        assert!(t.shred.auto && t.shred.pattern == ShredPattern::Cross, "{:?}", t.shred);
        assert_eq!(shredded(&app), 1, "the square hole is shredded");
        click(&mut app, "Delete\nshred");
        assert!(app.parts[i].tech.is_none_or(|t| t.shred.is_default()));
        assert_eq!(shredded(&app), 0);
    }

    #[test]
    fn every_position_click_shows_its_name_and_keeps_the_keypad_number() {
        let mut app = crate::App::new(None);
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let mut frame = |app: &mut crate::App, events| {
            time += 0.1;
            let input = egui::RawInput { events, time: Some(time), ..Default::default() };
            let mut origin = egui::Pos2::ZERO;
            let mut out = ctx.run_ui(input, |ui| {
                origin = ui.next_widget_position();
                app.position_pad(ui);
            });
            out.textures_delta.clear();
            (origin, out)
        };
        let (origin, _) = frame(&mut app, vec![]);
        for (i, n) in [7, 8, 9, 4, 5, 6, 1, 2, 3].into_iter().enumerate() {
            let pos = origin + egui::vec2((i % 3) as f32, (i / 3) as f32) * 22.0 + egui::Vec2::splat(11.0);
            frame(&mut app, vec![egui::Event::PointerMoved(pos)]);
            let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            frame(&mut app, vec![button(true)]);
            let (_, out) = frame(&mut app, vec![button(false)]);
            assert_eq!(app.lead_pos, n);
            assert!(crate::ui_parts::shown_text(&out).contains(super::position_name(n)));
        }
        assert_eq!(super::position_name(5), "Origin");
    }

    use crate::nest::CutQuality;

    #[test]
    fn a_hidden_quality_stays_out_of_the_picker_even_when_chosen() {
        let codes = [("A923".to_string(), "\"<HIDE>\"".to_string())].into_iter().collect();
        let names = crate::qualities::CutQualities::from_codes(&codes);
        let listed = super::offered_qualities(&names);
        assert_eq!(listed.len(), 11);
        assert!(!listed.iter().any(|q| q.number() == 2));
        assert!(listed.contains(&CutQuality::all().next().unwrap()));
    }
}

fn short_kind(k: crate::nest::TextKind) -> &'static str {
    match k {
        crate::nest::TextKind::Mark => "Marking text",
        crate::nest::TextKind::Special => "Special text",
        crate::nest::TextKind::Note => "Note only",
    }
}

impl App {
    /// Add a text along the bottom of each target part, centred (shrunk to fit).
    pub fn add_text_to_targets(&mut self, txt: &str, height: f64, kind: crate::nest::TextKind) {
        let Some(targets) = self.on_targets(|p| crate::engine::add_text(p, txt, height, kind)) else { return };
        self.status = format!("Text '{txt}' added to {} part(s) as {}.", targets.len(), kind.label().to_lowercase());
    }
}

/// UX4: a magnified edge distinguishes the entry path from a tab.
pub(crate) fn edge_example(ui: &mut egui::Ui, icon: Icon) {
    let lead = icon == Icon::PlaceLead;
    ui.set_width(230.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(230.0, 60.0), Sense::hover());
    let p = ui.painter();
    let at = |x, y| r.center() + Vec2::new(x, y);
    let ink = crate::theme::DARK.text_strong;
    let accent = crate::theme::DIAGRAM_ACCENT;
    p.rect_filled(r, 5, crate::theme::DARK.canvas_b);
    p.rect_filled(Rect::from_min_max(at(-100.0, 4.0), at(100.0, 24.0)), 2, Color32::from_rgb(50, 62, 84));
    for d in [-1.0, 1.0] {
        p.line_segment([at(d * 100.0, 4.0), at(d * if lead { 0.0 } else { 10.0 }, 4.0)], Stroke::new(2.0, ink));
    }
    if lead {
        p.circle_filled(at(-45.0, -17.0), 4.0, accent);
        p.add(egui::epaint::CubicBezierShape::from_points_stroke(
            [at(-45.0, -17.0), at(-9.0, -17.0), at(-25.0, 4.0), at(0.0, 4.0)], false, Color32::TRANSPARENT, Stroke::new(3.0, accent),
        ));
        p.line_segment([at(0.0, 4.0), at(38.0, 4.0)], Stroke::new(3.0, accent));
        p.add(egui::Shape::line(vec![at(31.0, -3.0), at(38.0, 4.0), at(31.0, 11.0)], Stroke::new(3.0, accent)));
        ui.label("Select a line, arc or circle. The cut starts on the first selected edge.");
    } else {
        p.rect_filled(Rect::from_min_max(at(-10.0, -8.0), at(10.0, 20.0)), 1, accent);
        p.text(at(0.0, -18.0), egui::Align2::CENTER_CENTER, "Uncut tab", egui::FontId::proportional(12.0), ink);
        ui.label("Select one or more edges with Shift. A tab holds the part at the middle of each edge.");
    }
}

fn position_name(pos: u8) -> &'static str {
    match pos {
        1 => "Bottom left", 2 => "Bottom edge", 3 => "Bottom right",
        4 => "Left edge", 5 => "Origin", 6 => "Right edge",
        7 => "Top left", 8 => "Top edge", 9 => "Top right",
        _ => "Machine",
    }
}

/// A Position cell's tooltip: where Auto lead-ins starts each cut.
fn position_words(pos: u8) -> &'static str {
    match pos {
        7 => "Start each cut near the top-left corner",
        8 => "Start each cut near the middle of the top",
        9 => "Start each cut near the top-right corner",
        4 => "Start each cut near the middle of the left side",
        5 => "Favor the drawing origin on a loose part. On a sheet, use the sheet origin for the first copy cut. Later copies repeat that start.",
        6 => "Start each cut near the middle of the right side",
        1 => "Start each cut near the bottom-left corner",
        2 => "Start each cut near the middle of the bottom",
        _ => "Start each cut near the bottom-right corner",
    }
}

/// The automatic technology commands that can be run again on all part types.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TechRerun {
    AutoLeads,
    StandardLeads,
    AutoJoints,
    AutoLoops,
}

impl TechRerun {
    pub fn label(self) -> &'static str {
        match self {
            TechRerun::AutoLeads => "Auto lead-ins",
            TechRerun::StandardLeads => "Standard leads",
            TechRerun::AutoJoints => "Auto joints",
            TechRerun::AutoLoops => "Auto loops",
        }
    }
}

/// " on the holes" / " on the outline" after a lead command's name (LE12).
fn scope_words(s: crate::nest::LeadScope) -> &'static str {
    match s {
        crate::nest::LeadScope::All => "",
        crate::nest::LeadScope::Holes => " on the holes",
        crate::nest::LeadScope::Outline => " on the outline",
    }
}
