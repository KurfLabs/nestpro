//! CI host for the same egui pass and demo startup as the native desktop.
//! Each case runs in an isolated process. No test command is in a normal build.
use crate::App;
use egui::{Context, Event, Id, Key, Modifiers, Order, Pos2, Rect, Vec2, accesskit};
use serde_json::{Value, json};
use std::collections::BTreeSet;

mod compare;
mod flows;
pub(crate) mod labels;
mod layout;
mod snapshot;
pub(super) use compare::compare;

/// Both the live and replay windows request physical pixels. The platform
/// supplies a native scale and egui viewport commands use logical points.
/// Apply zoom before sizing so an already scaled host is never scaled twice.
pub(super) fn fit_viewport(ctx: &Context, pixels: Vec2, scale: f32) {
    let zoom = scale / ctx.native_pixels_per_point().unwrap_or(1.0);
    if (ctx.zoom_factor() - zoom).abs() > 0.001 {
        ctx.set_zoom_factor(zoom);
    } else {
        let points = pixels / scale;
        if (ctx.content_rect().size() - points).length() > 0.5 {
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(points));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(points));
        }
    }
}

/// Report the actual model bounds after subtracting ribbons, inspectors,
/// the playback band and view controls. These are in logical points.
pub(crate) fn canvas(ctx: &Context, rect: Rect) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("drawing area"), rect));
}

pub(crate) fn program_view(ui: &egui::Ui, text: Rect) {
    let clip = ui.clip_rect();
    ui.data_mut(|d| d.insert_temp(Id::unique("program area"), (text, clip)));
}

pub(crate) fn settings_body(ui: &egui::Ui) {
    let region = (ui.layer_id(), ui.min_rect());
    ui.data_mut(|d| d.insert_temp(Id::unique("settings body"), region));
}

fn view(app: &App) -> String {
    if std::env::args().any(|s| s == "--ui-components") {
        return "Controls".into();
    }
    let mut state = format!("{:?}/{:?}", app.screen, app.tab);
    if app.in_tube() {
        state.push_str("/Tube");
    }
    if let Some(wizard) = &app.wizard {
        state.push_str(&format!("/Setup:{:?}", wizard.step));
    }
    if app.dbb.open {
        state.push_str("/Database");
    }
    if app.libui.open {
        state.push_str("/Library");
    }
    if app.libui.browser.open {
        state.push_str("/PartLibrary");
    }
    if app.importui.open {
        state.push_str("/Import");
    }
    if app.stockui.open {
        state.push_str(&format!("/Stock:{:?}", app.stockui.page));
    }
    if app.sheet_list_ui.open {
        state.push_str("/Sheets");
    }
    if app.erp.open {
        state.push_str(&format!("/Orders:{:?}", app.erp.tab));
    }
    if app.setui.open {
        state.push_str(&format!("/Settings:{:?}", app.setui.section));
    }
    if app.pending.is_some() {
        state.push_str("/Question");
    }
    if app.tube_review.is_some() {
        state.push_str("/Program");
    }
    if app.ribbon_collapsed {
        state.push_str("/Folded");
    }
    state
}

// Report the model state independently of the visible heading. A screenshot
// of another bar or an unfiltered queue can have exactly the same title.
fn selection(app: &App) -> BTreeSet<String> {
    let mut tags = BTreeSet::new();
    tags.insert(format!("job-{}", app.cur_job + 1));
    if let Some(i) = app.sel_placed {
        tags.insert(format!("placed-{}", i + 1));
    }
    if app.screen == crate::Screen::Nesting {
        tags.insert(format!("sheet-{}", app.cur_sheet + 1));
    }
    if app.screen == crate::Screen::Part
        && let Some(part) = app.shown_part()
    {
        tags.insert(format!("part-{}", part + 1));
    }
    if app.in_tube() {
        if let Some(i) = app.tube.sel {
            tags.insert(format!("tube-{}", i + 1));
        }
        if let Some(i) = app.tube.sel_feature {
            tags.insert(format!("feature-{}", i + 1));
        }
        if app.screen == crate::Screen::Bars {
            tags.insert(format!("bar-{}", app.bars_ui.selected + 1));
        }
        if let Some(crate::tubeoutput::Review::Native(review, _)) = &app.tube_review {
            tags.insert(format!("programs-{}", review.programs.len()));
        }
    }
    if app.stockui.open
        && let Some(reference) = &app.stockui.sel
    {
        tags.insert(format!("stock-{reference}"));
        // The compact card can hide the date even when the item is selected.
        if let Some(item) = app.stockui.stock.get(reference) {
            tags.insert(format!("stock-added-{}", item.created));
        }
    }
    if app.erp.open {
        tags.insert(format!("picked-{}", app.erp.picked.len()));
        tags.insert(format!("order-{}", app.erp.sel_group + 1));
    }
    if app.setui.open && !app.setui.filter.is_empty() {
        tags.insert(format!("filter-{}", app.setui.filter));
    }
    if let Some(tool) = app.dv.modify {
        tags.insert(format!("modify-{tool:?}"));
    }
    for (name, active) in [
        ("window", app.window_sel.is_some()),
        ("turn", app.turn_drag.is_some()),
        ("pattern", app.pattern_on()),
        ("path", app.show_path),
        ("ring", app.radial.is_some()),
        ("ghost", app.ghost.is_some()),
        ("manual", app.manual_mode.is_some()),
        ("program", app.show_program),
        ("options", app.options_open),
        ("notice", !app.toasts.is_empty()),
        ("floating", !app.dock.floating(app.screen).is_empty()),
        (
            "sheet-zoom",
            !matches!(app.sheet_view, crate::view::ViewState::Fit),
        ),
        (
            "part-zoom",
            !matches!(app.part_view, crate::view::ViewState::Fit),
        ),
        ("cleared", !app.dv.machining),
        ("cut-order", app.order_pick.on.is_some()),
        ("full", app.tube.full),
        ("unrolled", app.in_tube() && app.tube.strip),
        ("new-tube", app.tube.adding_part),
        ("new-feature", app.tube.adding),
        ("tube-run", app.tube.run.is_some()),
    ] {
        if active {
            tags.insert(name.into());
        }
    }
    tags
}

/// A title or workspace can be shared by many different dialogs. Read
/// the accessible controls and drawn text from the actual captured pass.
struct NativeEvidence(Option<Value>);

impl egui::Plugin for NativeEvidence {
    fn debug_name(&self) -> &'static str {
        "Desktop evidence"
    }

    fn output_hook(&mut self, ctx: &Context, output: &mut egui::FullOutput) {
        if let Some(mut state) = self.0.take() {
            inspect(ctx, output).landmarks(&mut state);
            println!("{state}");
        }
    }
}

pub(crate) fn native_state(app: &App, ctx: &Context) {
    let state = json!({"state":view(app), "selection":selection(app), "scale":ctx.pixels_per_point(),
        "dark":crate::theme::is_dark(), "popup_open":egui::Popup::is_any_open(ctx)});
    ctx.add_plugin(NativeEvidence(Some(state)));
}

struct Desktop {
    app: App,
    ctx: Context,
    size: Vec2,
    native_scale: f32,
    frame: u32,
    actions: Vec<String>,
    focus_name: Option<String>,
    snapshot: Option<snapshot::Snapshot>,
}

struct Frame {
    controls: Vec<Control>,
    text: BTreeSet<String>,
    issues: Vec<String>,
    program: Option<(Rect, Rect)>,
}

struct Control {
    id: Id,
    name: String,
    role: accesskit::Role,
    layer: egui::LayerId,
    rect: Rect,
    hit: Rect,
    enabled: bool,
    popup: Option<accesskit::HasPopup>,
    expanded: Option<bool>,
    toggled: Option<accesskit::Toggled>,
}

impl Control {
    fn visible(&self) -> bool {
        self.hit.is_positive() && self.hit.expand(1.0).contains_rect(self.rect)
    }
}

fn key_event(key: Key, modifiers: Modifiers, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

impl Desktop {
    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        let screen = Rect::from_min_size(
            Pos2::ZERO,
            self.size / (self.ctx.zoom_factor() * self.native_scale),
        );
        let mut raw = egui::RawInput {
            screen_rect: Some(screen),
            events,
            time: Some(self.frame as f64 / 10.0),
            ..Default::default()
        };
        self.frame += 1;
        raw.viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(self.native_scale);
        let mut out = self.ctx.run_ui(raw, |ui| self.app.desktop_frame(ui));
        if let Some(snapshot) = &mut self.snapshot {
            snapshot.remember(&mut out, self.size);
        }
        out.textures_delta.clear();
        out
    }

    fn settle(&mut self, frames: u32) -> Frame {
        for _ in 1..frames {
            self.frame(Vec::new());
        }
        let output = self.frame(Vec::new());
        let frame = inspect(&self.ctx, &output);
        self.focus_name = self.focused().and_then(|id| {
            frame
                .controls
                .iter()
                .find(|c| c.id == id)
                .map(|c| format!("{} ({:?})", c.name, c.role))
        });
        frame
    }

    fn focus(&mut self, id: Id) -> Frame {
        self.frame(vec![Event::AccessKitActionRequest(
            accesskit::ActionRequest {
                action: accesskit::Action::Focus,
                target_tree: accesskit::TreeId::ROOT,
                target_node: id.accesskit_id(),
                data: None,
            },
        )]);
        self.settle(6)
    }

    fn press(&mut self, key: Key, modifiers: Modifiers) -> Frame {
        let prefix = if modifiers.shift {
            "Shift+"
        } else if modifiers.ctrl {
            "Ctrl+"
        } else {
            ""
        };
        self.actions.push(format!("{prefix}{key:?}"));
        self.frame(vec![
            Event::ModifiersChanged(modifiers),
            key_event(key, modifiers, true),
        ]);
        self.frame(vec![
            key_event(key, modifiers, false),
            Event::ModifiersChanged(Modifiers::NONE),
        ]);
        self.settle(5)
    }

    fn key(&mut self, key: Key) -> Frame {
        self.press(key, Modifiers::NONE)
    }

    fn focused(&self) -> Option<Id> {
        self.ctx.memory(|m| m.focused())
    }

    fn check_focus(&self, stage: &str) -> Result<egui::Response, String> {
        let result = self
            .focused()
            .and_then(|id| self.ctx.read_response(id))
            .ok_or_else(|| format!("{stage}: no keyboard focus"))?;
        if !result.interact_rect.is_positive()
            || !result.interact_rect.expand(1.0).contains_rect(result.rect)
        {
            return Err(format!(
                "{stage}: focused control {:?} at {:?} is clipped to {:?}",
                result.id, result.rect, result.interact_rect
            ));
        }
        Ok(result)
    }

    // After a screenshot fixture has settled, keyboard input must be in charge.
    // Never reopen the fixture's picker or navigate back to its original anchor.
    fn release_fixture(&mut self) {
        self.app.review_shot = false;
        self.ctx.data_mut(|d| {
            for salt in ["sheet_tab", "new_sheet", "tube_new"] {
                d.remove::<bool>(egui::Id::unique(("material_shot", salt)));
            }
        });
        let settings = &mut self.app.setui;
        settings.jump = None;
        settings.show_sizes = false;
        settings.show_qualities = false;
        settings.show_switches = false;
        settings.show_own_switches = false;
        settings.show_order = false;
        self.app.rollout.show_card = false;
        crate::cutpanel::ABOUT_OPEN.store(false, std::sync::atomic::Ordering::Relaxed);
    }

    fn popup_sequence(&mut self, button: &Control) -> Result<(), String> {
        self.release_fixture();
        // A prompt may cover this Settings page. First prove it owns focus.
        // Then dismiss only that prompt and exercise the same underlying ID.
        let allowed = |ctx: &Context| ctx.memory(|m| m.allows_interaction(button.layer));
        if !allowed(&self.ctx) {
            self.actions
                .push(format!("Try {} behind the question", button.name));
            self.focus(button.id);
            if self.focused() == Some(button.id) || allowed(&self.ctx) {
                return Err("focus passed through the question".into());
            }
            self.key(Key::Escape);
            if !allowed(&self.ctx) {
                return Err("Escape did not return to the parent window".into());
            }
        }
        // A material demo starts inside its child. Return to the parent
        // first so Space exercises the intended trigger rather than the search box.
        if egui::Popup::is_any_open(&self.ctx) && button.layer.order == Order::Foreground {
            self.key(Key::Escape);
        }
        self.actions.push(format!("Focus {}", button.name));
        self.focus(button.id);
        let trigger = self.check_focus("focus trigger")?;
        if trigger.id != button.id {
            return Err(format!(
                "focus moved to {:?} instead of {:?}",
                trigger.id, button.id
            ));
        }
        let menu = self.key(Key::Space);
        // A folded ribbon and the Options menu own their open flag.
        // An unrelated, already-open egui popup is not proof of activation.
        if !menu
            .controls
            .iter()
            .any(|c| c.id == trigger.id && c.expanded == Some(true))
        {
            return Err("Space did not expand the requested popup".into());
        }
        if !menu.issues.is_empty() {
            return Err(menu.issues.join(" / "));
        }
        self.key(Key::Tab);
        let selection = self.check_focus("Tab into popup")?;
        if selection.layer_id.order != Order::Foreground || selection.id == trigger.id {
            return Err("Tab left the popup".into());
        }
        let back = self.key(Key::Escape);
        if self.check_focus("Escape")?.id != trigger.id {
            return Err("Escape did not return to the trigger".into());
        }
        if !back
            .controls
            .iter()
            .any(|c| c.id == trigger.id && c.expanded == Some(false))
        {
            return Err("dismissed popup reported as expanded".into());
        }
        self.key(Key::Tab);
        if self.focused().is_some() {
            let next = self.check_focus("Tab after Escape")?;
            if next.layer_id.order > trigger.layer_id.order {
                return Err("Tab returned to a closed popup".into());
            }
        }
        Ok(())
    }
}

// AccessKit stores physical pixel bounds. Use live egui responses (points)
// when checking clipping and pointer targets across UI scales.
fn inspect(ctx: &Context, out: &egui::FullOutput) -> Frame {
    let program = ctx.data(|data| data.get_temp::<(Rect, Rect)>(Id::unique("program area")));
    let mut frame = Frame {
        controls: vec![],
        text: BTreeSet::new(),
        issues: vec![],
        program,
    };
    let tree = out
        .platform_output
        .accesskit_update
        .as_ref()
        .expect("accessibility tree missing");
    for (node_id, node) in &tree.nodes {
        let role = node.role();
        if !egui::accessibility::is_input(role) {
            if node.has_popup().is_some() {
                frame
                    .issues
                    .push(format!("popup {:?} has no input role", node.label()));
            }
            continue;
        }
        let label = node.label().unwrap_or_default().trim();
        let name = if !label.is_empty() {
            label.to_owned()
        } else {
            node.labelled_by()
                .iter()
                .filter_map(|other| {
                    tree.nodes
                        .iter()
                        .find(|(id, _)| id == other)
                        .and_then(|(_, v)| v.label().or(v.value()))
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let raw = u64::from(*node_id);
        if raw == 0 {
            continue;
        }
        // SAFETY: only round-trip the high-entropy Ids produced by egui in
        // this pass. No command-line argument is ever converted into an Id.
        let id = unsafe { Id::from_high_entropy_bits(raw) };
        if name.trim().is_empty() {
            frame.issues.push(format!(
                "{role:?} {id:?} at {:?} has no accessible name",
                node.bounds()
            ));
        }
        let Some(r) = ctx.read_response(id) else {
            continue;
        };
        if r.enabled() && !r.rect.is_finite() {
            frame
                .issues
                .push(format!("{role:?} {name} has invalid bounds"));
        }
        let hit = r.interact_rect.intersect(ctx.content_rect());
        frame.controls.push(Control {
            id,
            role,
            name: name.split_whitespace().collect::<Vec<_>>().join(" "),
            layer: r.layer_id,
            rect: r.rect,
            hit,
            enabled: r.enabled() && !node.is_disabled(),
            popup: node.has_popup(),
            expanded: node.is_expanded(),
            toggled: node.toggled(),
        });
    }
    frame.layout(ctx);
    for shape in &out.shapes {
        frame.paint(&shape.shape, shape.clip_rect.intersect(ctx.content_rect()));
    }
    frame
}

impl Frame {
    fn paint(&mut self, shape: &egui::Shape, clip: Rect) {
        match shape {
            egui::Shape::Vec(v) => {
                for s in v {
                    self.paint(s, clip);
                }
            }
            egui::Shape::Text(t) if t.angle.abs() < 0.01 => {
                let galley = &t.galley;
                let rect = galley.rect.translate(t.pos.to_vec2());
                let text = galley.text().trim();
                if !clip.intersects(rect) || text.is_empty() {
                    return;
                }
                self.text
                    .insert(text.split_whitespace().collect::<Vec<_>>().join(" "));
                // Program blocks are deliberately wider than the pane.
                // Only the very same label may extend past its horizontal
                // clip. Its two ends are reached by a separate wheel test.
                if self.program.is_some_and(|(body, area)| {
                    (rect.min - body.min).length() < 1.0
                        && (rect.width() - body.width()).abs() < 1.0
                        && area.intersects(rect)
                }) {
                    return;
                }
                let visible = rect.intersect(clip);
                if visible.width() > 6.0
                    && rect.height() > 7.0
                    && rect.width() - visible.width() > 7.0
                    && text.chars().any(char::is_alphabetic)
                {
                    self.issues.push(format!(
                        "clipped text {:?} at {rect:?} inside {clip:?}",
                        text.chars().take(90).collect::<String>()
                    ));
                }
            }
            _ => {}
        }
    }

    fn landmarks(&self, state: &mut Value) {
        let names = |test: fn(&Control) -> bool| {
            self.controls
                .iter()
                .filter(|c| test(c))
                .map(|c| &c.name)
                .collect::<BTreeSet<_>>()
        };
        state["visible"] = json!(names(|c| c.hit.is_positive()));
        state["selected"] = json!(names(|c| c.toggled == Some(accesskit::Toggled::True)));
        state["open"] = json!(names(|c| c.expanded == Some(true)));
        state["text"] = json!(self.text);
    }

    fn report(&self, d: &Desktop) -> Value {
        let app = &d.app;
        let popups: Vec<_> = self.controls.iter()
            .filter(|c| c.enabled && c.popup.is_some() && (c.expanded == Some(false) ||
                c.name=="Material" && c.layer.order==Order::Foreground && c.expanded == Some(true)))
            .map(|c| json!({
                "id": c.id.value().to_string(), "name": c.name, "kind": format!("{:?}",c.popup.unwrap()),
                "role": format!("{:?}",c.role), "layer": format!("{:?}", c.layer.order),
                "owner": c.layer.id.value().to_string(), "visible": c.visible(),
            })).collect();
        let state = view(app);
        let drawing = d
            .ctx
            .data(|data| data.get_temp::<Rect>(Id::unique("drawing area")));
        let mut report = json!({
            "clipped":self.clipped(&d.ctx).len(),
            "drawing":drawing.map(|r|[r.width().round() as i32,r.height().round() as i32]),
            "state": state, "selection":selection(app), "popup_open": egui::Popup::is_any_open(&d.ctx), "targets":popups,
            "scale":d.ctx.pixels_per_point(), "dark":crate::theme::is_dark(), "inputs":self.controls.len(),
            "issues":self.issues,
        });
        self.landmarks(&mut report);
        report
    }
}

pub(super) fn run(
    create: impl FnOnce(&Context) -> App + 'static,
    size: [f32; 2],
    check: &str,
    options: eframe::NativeOptions,
) -> eframe::Result {
    let capture = std::env::args().any(|a| a == "--ui-snapshot");
    let ctx = Context::default();
    ctx.enable_accesskit();
    let mut app = create(&ctx);
    let native_scale = if std::env::args().any(|s| s == "--ui-2x") {
        2.0
    } else {
        1.0
    };
    if std::env::args().any(|s| s == "--ui-optional") {
        app.dv.show_unbuilt = true;
    }
    let mut d = Desktop {
        app,
        ctx,
        size: size.into(),
        native_scale,
        frame: 0,
        actions: Vec::new(),
        focus_name: None,
        snapshot: capture.then(snapshot::Snapshot::default),
    };
    // Selection and drag fixtures run halfway to the native capture.
    let frame = d.settle(d.app.capture_frame());
    let mut report = match check {
        "scan" => frame.report(&d),
        "reach" => d.reach(&frame),
        "inspect" => json!({"controls":frame.controls.iter().map(|c|json!({
            "id": c.id.value().to_string(), "name":c.name, "role":format!("{:?}",c.role),
            "layer":format!("{:?}",c.layer.order),"owner":c.layer.id.value().to_string(),
            "rect":[c.rect.left(),c.rect.top(),c.rect.width(),c.rect.height()],
            "hit":[c.hit.left(),c.hit.top(),c.hit.width(),c.hit.height()],
            "enabled":c.enabled,"visible":c.visible(),"open":c.expanded,
        })).collect::<Vec<_>>()}),
        _ if let Some(id) = check.strip_prefix("key:") => match frame
            .controls
            .iter()
            .find(|c| format!("{}:{}:{:?}", c.id.value(), c.layer.id.value(), c.role) == id)
        {
            Some(c) => match d.popup_sequence(c) {
                Ok(()) => json!({"tested":c.name}),
                Err(reason) => json!({"issues":[format!("{}: {reason}", c.name)]}),
            },
            None => json!({"issues":["popup trigger, owning layer or role changed after scan"]}),
        },
        _ => flows::run(&mut d, &frame, check),
    };
    if let Some(r) = d.focused().and_then(|id| d.ctx.read_response(id)) {
        report["focus"] = json!(format!(
            "{} · {:?} at {:?}",
            d.focus_name
                .unwrap_or_else(|| format!("Control {}", r.id.value())),
            r.layer_id.order,
            r.rect
        ));
    }
    report["actions"] = json!(d.actions);
    report["size"] = json!([d.size.x as u32, d.size.y as u32]);
    println!("{report}");
    if let Some(shot) = d.snapshot {
        shot.paint(&d.ctx, options)?;
    }
    Ok(())
}
