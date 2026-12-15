//! Shared-control fixture rendered in both native screenshots and Rust tests.
//! All controls here come from the app. There are no test doubles for input.
use crate::{
    controls,
    design::{self, Tone},
    theme::th,
};
use egui::{Sense, Ui, vec2};

const REFERENCE: &str = "DEMO-BRACKET-L-LEFT-HAND-BRACKET-ASSEMBLY-001";
const DISABLED: &str = "Select a sheet before exporting.";

#[derive(Clone, Default)]
struct Page {
    keep: bool,
    material: usize,
    question: bool,
    applied: bool,
}

pub(super) fn show(ui: &mut Ui) {
    let id = egui::Id::unique("shared controls");
    let mut page = ui.data(|d| d.get_temp::<Page>(id)).unwrap_or_default();
    let ctx = ui.ctx().clone();
    egui::CentralPanel::default().show(ui, |ui| {
        ui.add_space(8.0);
        ui.label(design::heading(ui, "Sheet and bar controls", 19.0));
        ui.horizontal_wrapped(|ui| {
            design::tab(ui, "Sheet nests", true);
            design::tab(ui, "Bars", false);
            controls::mark_button(
                ui,
                "Find part",
                controls::Mark::Search,
                true,
                design::CONTROL,
            )
            .on_hover_text("Find a part by reference");
            design::badge(ui, Tone::Good, "Ready");
            design::badge(ui, Tone::Warning, "Check stock");
            design::badge(ui, Tone::Danger, "Invalid size");
        });
        ui.add_space(10.0);
        ui.allocate_ui(vec2(338.0, 275.0), |ui| {
            design::section(ui, "Sheet stock", "One sheet selected", |ui| {
                ui.horizontal(|ui| {
                    let label = ui.label("Material");
                    let materials = ["Steel", "Aluminium"];
                    let name = materials[page.material];
                    design::filtered_picker(
                        ui,
                        "Find material",
                        "example",
                        172.0,
                        name,
                        &mut page.material,
                        |q| {
                            materials
                                .iter()
                                .enumerate()
                                .filter(|(_, m)| m.contains(q))
                                .map(|(i, m)| (i, m.to_string()))
                                .collect()
                        },
                    )
                    .labelled_by(label.id);
                });
                ui.checkbox(&mut page.keep, "Keep remnant");
                ui.allocate_ui(vec2(ui.available_width(), 78.0), |ui| {
                    design::table(
                        "demo_rows",
                        vec![
                            design::column("Reference", 192.0),
                            design::column("Pieces", 88.0),
                        ],
                        32.0,
                    )
                    .show(ui, 1, Some(0), |ui, _, row| {
                        let r = ui.interact(
                            row.rect,
                            ui.make_persistent_id("demo_row"),
                            Sense::click(),
                        );
                        r.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::RadioButton,
                                true,
                                true,
                                REFERENCE,
                            )
                        });
                        design::table_row(ui, &r, true, false);
                        row.text(ui, 0, REFERENCE, design::weight(ui, 13.0), th().text_strong);
                        row.text(ui, 1, "8", design::weight(ui, 13.0), th().text);
                        r.on_hover_text(REFERENCE);
                    });
                });
                if page.applied {
                    design::badge(ui, Tone::Good, "Applied");
                }
                design::actions(ui, |ui| {
                    if design::primary(ui, "Apply", true).clicked() {
                        page.applied = true;
                    }
                    design::primary(ui, "Export", false).on_disabled_hover_text(DISABLED);
                    if design::danger(ui, "Remove").clicked() {
                        page.question = true;
                    }
                });
            });
        });
    });
    design::inspector(&ctx, "Part inspector", 260.0, 170.0).show(&ctx, |ui| {
        design::window_body(ui);
        ui.set_width(244.0);
        design::record(
            ui,
            "Bracket",
            "Steel",
            "8 pc",
            Some(controls::Mark::Sheet),
            true,
        );
        design::message(ui, Tone::Danger, "Enter a positive length.");
    });
    if page.question
        && design::removal(
            &ctx,
            "stock_example",
            "Remove sheet?",
            "DEMO-S1",
            "One sheet",
            "This removes the last sheet from stock.",
            |ui| design::danger(ui, "Remove sheet"),
        )
        .is_some()
    {
        page.question = false;
    }
    ui.data_mut(|d| d.insert_temp(id, page));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        Color32, Context, Event, FullOutput, Key, Modifiers, PointerButton, Pos2, Rect, Response,
        Shape,
        accesskit::{self, Role, Toggled},
    };

    struct Gallery {
        ctx: Context,
        focus: design::KeyboardFocus,
        time: f64,
        output: FullOutput,
    }

    impl Gallery {
        fn new(dark: bool) -> Self {
            let ctx = Context::default();
            ctx.enable_accesskit();
            crate::theme::install_fonts(&ctx);
            crate::theme::set_dark(&ctx, dark);
            let mut this = Self {
                ctx,
                focus: Default::default(),
                time: 0.0,
                output: Default::default(),
            };
            this.step(vec![]);
            this
        }

        fn step(&mut self, events: Vec<Event>) {
            for events in [events, vec![], vec![], vec![]] {
                self.time += 0.04;
                let raw = egui::RawInput {
                    time: Some(self.time),
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 600.0))),
                    ..Default::default()
                };
                self.output = self.ctx.run_ui(raw, |ui| {
                    self.focus.begin(&self.ctx);
                    show(ui);
                    self.focus.finish(&self.ctx);
                });
                self.output.textures_delta.clear();
            }
        }

        fn key(&mut self, key: Key) {
            for pressed in [true, false] {
                self.step(vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]);
            }
        }

        fn find(&self, name: &str) -> (Response, &accesskit::Node) {
            let tree = self
                .output
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap();
            let (id, node) = tree
                .nodes
                .iter()
                .find(|(_, n)| {
                    n.label() == Some(name)
                        || n.role() == Role::ComboBox
                            && n.labelled_by().iter().any(|other| {
                                tree.nodes
                                    .iter()
                                    .any(|(id, label)| id == other && label.value() == Some(name))
                            })
                })
                .unwrap_or_else(|| {
                    panic!(
                        "missing accessible control {name} in {:?}",
                        tree.nodes
                            .iter()
                            .map(|(_, n)| (n.role(), n.label(), n.value()))
                            .collect::<Vec<_>>()
                    )
                });
            // SAFETY: the node Id comes from egui's own accessibility tree in this pass.
            let id = unsafe { egui::Id::from_high_entropy_bits(u64::from(*id)) };
            let r = self.ctx.read_response(id).unwrap();
            assert!(
                r.interact_rect.is_positive() && r.interact_rect.expand(1.0).contains_rect(r.rect),
                "{name} has clipped bounds at {:?}",
                r.rect
            );
            (r, node)
        }

        fn focus(&mut self, name: &str) {
            let id = self.find(name).0.id;
            self.step(vec![Event::AccessKitActionRequest(
                accesskit::ActionRequest {
                    action: accesskit::Action::Focus,
                    target_tree: accesskit::TreeId::ROOT,
                    target_node: id.accesskit_id(),
                    data: None,
                },
            )]);
            assert!(self.find(name).0.has_focus(), "could not focus {name}");
        }

        fn hover(&mut self, name: &str) {
            let pos = self.find(name).0.rect.center();
            self.step(vec![Event::PointerMoved(pos)]);
            for _ in 0..4 {
                self.step(vec![]);
            }
        }

        fn pointer(&mut self, name: &str, pressed: bool) {
            let pos = self.find(name).0.rect.center();
            self.step(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }

        fn painted(&self, condition: impl Fn(&Shape) -> bool) -> bool {
            fn visit(shape: &Shape, f: &impl Fn(&Shape) -> bool) -> bool {
                match shape {
                    Shape::Vec(all) => all.iter().any(|s| visit(s, f)),
                    _ => f(shape),
                }
            }
            self.output
                .shapes
                .iter()
                .any(|s| visit(&s.shape, &condition))
        }

        fn text(&self, name: &str) -> bool {
            self.painted(|s| matches!(s, Shape::Text(t) if t.galley.text() == name))
        }

        fn fill(&self, rect: Rect, color: Color32) {
            assert!(
                self.painted(
                    |shape| matches!(shape, Shape::Rect(r) if r.rect == rect && r.fill == color)
                ),
                "missing {color:?} fill at {rect:?} with {:?}",
                self.output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        Shape::Rect(r) if r.rect.contains(rect.center()) => Some((r.rect, r.fill)),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn names_states_hit_areas_and_independent_selection_and_focus() {
        for dark in [false, true] {
            let mut g = Gallery::new(dark);
            let mut controls = vec![];
            for (name, role, toggled) in [
                ("Apply", Role::Button, None),
                ("Export", Role::Button, None),
                ("Find part", Role::Button, None),
                ("Material", Role::ComboBox, None),
                ("Keep remnant", Role::CheckBox, Some(Toggled::False)),
                ("Sheet nests", Role::Tab, Some(Toggled::True)),
                ("Bars", Role::Tab, Some(Toggled::False)),
                (REFERENCE, Role::RadioButton, Some(Toggled::True)),
                ("Bracket", Role::RadioButton, Some(Toggled::True)),
            ] {
                let (r, node) = g.find(name);
                assert_eq!(node.role(), role, "{name}");
                assert_eq!(node.toggled(), toggled, "{name}");
                assert_eq!(node.is_disabled(), name == "Export", "{name}");
                assert!(
                    r.rect.width() >= 22.0 && r.rect.height() >= 20.0,
                    "{name}: {:?}",
                    r.rect
                );
                for &(prior, rect) in &controls {
                    assert!(
                        !r.rect.shrink(0.5).intersects(rect),
                        "{name} {:?} overlaps {prior} {rect:?}",
                        r.rect
                    );
                }
                controls.push((name, r.rect));
            }
            for text in [
                "Ready",
                "Check stock",
                "Invalid size",
                "Enter a positive length.",
            ] {
                assert!(g.text(text), "missing status {text}");
            }
            let row = g.find(REFERENCE).0.rect;
            assert!(
                !g.text(REFERENCE),
                "the full reference should not spill into the count"
            );
            g.hover(REFERENCE);
            assert!(
                g.text(REFERENCE),
                "the full reference must be available on hover"
            );
            g.step(vec![Event::PointerGone]);
            g.focus(REFERENCE);
            g.fill(row, th().accent_soft);
            g.fill(
                Rect::from_min_size(row.min, vec2(3.0, row.height())),
                th().accent_fg,
            );
            assert!(
                g.painted(|s| matches!(s, Shape::Rect(r) if r.rect == row.expand(3.0)
                && r.stroke.color == th().accent_fg && r.stroke.width >= 2.0)),
                "missing independent focus ring"
            );
        }
    }

    #[test]
    fn pointer_and_keyboard_apply_toggle_expand_explain_and_cancel() {
        for dark in [false, true] {
            let mut g = Gallery::new(dark);
            let rect = g.find("Apply").0.rect;
            g.fill(rect, th().accent);
            g.hover("Apply");
            g.fill(
                g.find("Apply").0.rect,
                crate::ui_parts::darker(th().accent, 0.91),
            );
            g.pointer("Apply", true);
            g.fill(
                g.find("Apply").0.rect,
                crate::ui_parts::darker(th().accent, 0.79),
            );
            assert!(!g.text("Applied"));
            g.pointer("Apply", false);
            assert!(g.text("Applied"));
            g.hover("Export");
            assert!(g.text(DISABLED));
            g.hover("Find part");
            assert!(g.text("Find a part by reference"));
            g.step(vec![Event::PointerGone]);
            g.focus("Keep remnant");
            g.key(Key::Space);
            assert_eq!(g.find("Keep remnant").1.toggled(), Some(Toggled::True));
            g.focus("Material");
            for (key, expanded) in [(Key::Space, true), (Key::Escape, false)] {
                g.key(key);
                assert_eq!(g.find("Material").1.is_expanded(), Some(expanded));
            }
            g.focus("Remove");
            g.key(Key::Space);
            for name in ["Cancel", "Remove sheet"] {
                let (r, node) = g.find(name);
                assert_eq!(node.role(), Role::Button);
                assert!(r.rect.height() >= design::ACTION);
            }
            g.key(Key::Escape);
            assert!(!g.text("Remove sheet?"));
            assert!(g.find("Remove").0.enabled());
        }
    }
}
