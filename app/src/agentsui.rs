//! Settings → Agents: how to connect an AI agent (Claude Desktop, Claude
//! Code, Codex, Cursor…) to this PC's nestpro, and a check that it answers.
//! The rules are in engine::agents (AG5–AG8).

use crate::engine::agents::{self, Desktop};
use crate::settings_ui::{page_button, row};
use crate::theme::th;
use crate::App;
use eframe::egui;
use egui::{Color32, CornerRadius, RichText, Stroke};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

/// The Agents page's state.
#[derive(Default)]
pub struct AgentsUi {
    /// Claude Desktop's settings as last read: None reads them when the
    /// page is next drawn (on opening it, and after a change).
    pub desktop: Option<(Option<PathBuf>, Desktop)>,
    /// The check of the MCP server running in the background.
    pub checking: Option<Receiver<Result<agents::Checked, String>>>,
    /// How the last check went.
    pub checked: Option<Result<agents::Checked, String>>,
    /// The last Add / Remove (true: done).
    pub note: Option<(bool, String)>,
}

impl AgentsUi {
    /// AG7: start the check of the MCP server in the background.
    pub fn start_check(&mut self) {
        let (tx, rx) = std::sync::mpsc::channel();
        let exe = this_program();
        std::thread::spawn(move || {
            let _ = tx.send(agents::check_server(&exe, CHECK_WAIT));
        });
        self.checking = Some(rx);
        self.checked = None;
    }
}

/// AG7: how long the check waits for the server's answers.
const CHECK_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// This program, as an agent starts it.
pub fn this_program() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from(if cfg!(windows) { "nestpro.exe" } else { "nestpro" }))
}

/// A block of text to paste somewhere, with Copy.
fn paste_block(ui: &mut egui::Ui, text: &str) {
    ui.horizontal_top(|ui| {
        let t = th();
        egui::Frame::new()
            .fill(t.hover)
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_max_width((ui.available_width() - 70.0).max(200.0));
                ui.add(egui::Label::new(RichText::new(text).monospace().size(11.5).color(t.text_strong)).wrap());
            });
        copy_button(ui, text);
    });
}

fn copy_button(ui: &mut egui::Ui, text: &str) {
    if ui.button("Copy").on_hover_text("Copy it to the clipboard").clicked() {
        ui.ctx().copy_text(text.to_string());
    }
}

/// A card's coloured badge: its colour and the sign in it. Our own simple
/// marks in each maker's colour, not their logos.
#[derive(Clone, Copy)]
struct Badge {
    fill: Color32,
    sign: &'static str,
    ink: Color32,
    mono: bool,
}

/// Claude's terracotta.
const CLAUDE: Color32 = Color32::from_rgb(217, 119, 87);

impl Badge {
    fn this_program() -> Badge {
        Badge { fill: th().accent, sign: "🔌", ink: Color32::WHITE, mono: false }
    }
    fn claude_desktop() -> Badge {
        Badge { fill: CLAUDE, sign: "✳", ink: Color32::WHITE, mono: false }
    }
    fn claude_code() -> Badge {
        Badge { fill: CLAUDE, sign: ">_", ink: Color32::WHITE, mono: true }
    }
    fn codex() -> Badge {
        // Black on a light page, white on a dark one.
        if crate::theme::is_dark() {
            Badge { fill: Color32::from_rgb(236, 236, 236), sign: ">_", ink: Color32::from_rgb(16, 16, 16), mono: true }
        } else {
            Badge { fill: Color32::from_rgb(16, 16, 16), sign: ">_", ink: Color32::WHITE, mono: true }
        }
    }
    fn others() -> Badge {
        Badge { fill: Color32::from_rgb(13, 148, 136), sign: "{ }", ink: Color32::WHITE, mono: true }
    }
    fn scripts() -> Badge {
        Badge { fill: Color32::from_rgb(100, 116, 139), sign: "$", ink: Color32::WHITE, mono: true }
    }
}

/// A card as Settings draws them, with a coloured badge and a strip of its
/// colour down the left edge.
fn agent_card<R>(ui: &mut egui::Ui, badge: Badge, title: &str, tag: Option<&str>, sub: &str, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let t = th();
    let out = egui::Frame::new()
        .fill(t.card)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin { left: 18, right: 14, top: 14, bottom: 14 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(8), badge.fill);
                let font = if badge.mono { egui::FontId::monospace(12.5) } else { egui::FontId::proportional(16.0) };
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, badge.sign, font, badge.ink);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(title).size(14.5).strong().color(t.text_strong));
                        if let Some(tag) = tag {
                            egui::Frame::new()
                                .fill(badge.fill.gamma_multiply(0.16))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::symmetric(7, 1))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(tag).size(11.0).color(if crate::theme::is_dark() { t.text_strong } else { badge.fill }));
                                });
                        }
                    });
                    ui.add(egui::Label::new(RichText::new(sub).size(12.5).color(t.text_dim)).wrap());
                });
            });
            ui.add_space(8.0);
            body(ui)
        });
    // The strip, inside the card's rounded left edge.
    let r = out.response.rect;
    let strip = egui::Rect::from_min_max(r.left_top() + egui::vec2(1.0, 10.0), egui::pos2(r.left() + 4.0, r.bottom() - 10.0));
    ui.painter().rect_filled(strip, CornerRadius::same(2), badge.fill);
    out.inner
}

fn note(ui: &mut egui::Ui, ok: bool, text: &str) {
    let t = th();
    ui.label(RichText::new(format!("{} {text}", if ok { "✔" } else { "⚠" })).size(12.0).color(if ok { t.ok_fg } else { t.warn_fg }));
}

impl App {
    pub(crate) fn settings_agents(&mut self, ui: &mut egui::Ui) {
        let t = th();
        let exe = this_program();
        ui.label(RichText::new("Agents").size(18.0).strong().color(t.text_strong));
        ui.label(
            RichText::new(
                "Let an AI agent (Claude, Codex, Cursor…) program jobs on this PC: it starts this program in the background and uses the same \
                 operations as the window — new jobs, parts, nesting, technology, programs. It never sends anything to a machine and doesn't \
                 change these settings. A job it changes reloads here when it is open.",
            )
            .size(11.5)
            .color(t.text_dim),
        );
        ui.add_space(8.0);

        // AG8: the server, and a check that it answers.
        if let Some(rx) = &self.setui.agents.checking {
            match rx.try_recv() {
                Ok(r) => {
                    self.setui.agents.checked = Some(r);
                    self.setui.agents.checking = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(200)),
                Err(_) => self.setui.agents.checking = None,
            }
        }
        agent_card(ui, Badge::this_program(), "This program", None, "Every agent below starts it with mcp and talks to it over its input and output: nothing listens on the network.", |ui| {
            row(ui, "Program", |ui| {
                // Long paths are cut short (all of it on hover), so Copy stays in view.
                let w = (ui.available_width() - 70.0).max(120.0);
                ui.allocate_ui(egui::vec2(w, 22.0), |ui| ui.add(egui::Label::new(RichText::new(exe.display().to_string()).monospace().size(11.5)).truncate()));
                copy_button(ui, &exe.display().to_string());
            });
            row(ui, "", |ui| {
                let busy = self.setui.agents.checking.is_some();
                if page_button(ui, "Agents", "Test the connection", !busy).on_hover_text("Starts this program as an agent would, asks for its tools and stops it").clicked() {
                    self.setui.agents.start_check();
                }
                if busy {
                    ui.spinner();
                    ui.label(RichText::new("Starting it…").size(12.0).color(th().text_dim));
                }
                match &self.setui.agents.checked {
                    Some(Ok(c)) => note(ui, true, &format!("Works: nestpro {} answers with {} tools.", c.version, c.tools)),
                    Some(Err(e)) => note(ui, false, e),
                    None => {}
                }
            });
        });
        ui.add_space(10.0);

        // AG6: Claude Desktop, added in one click.
        if self.setui.agents.desktop.is_none() {
            let file = agents::desktop_config();
            let st = agents::desktop_status(file.as_deref(), &exe);
            self.setui.agents.desktop = Some((file, st));
        }
        let (file, st) = self.setui.agents.desktop.clone().unwrap_or((None, Desktop::NotInstalled));
        agent_card(ui, Badge::claude_desktop(), "Claude Desktop", Some("One click"), "Adds nestpro to Claude Desktop's own list of servers on this PC (for this Windows user).", |ui| {
            let (ok, text) = match &st {
                Desktop::NotInstalled => (false, "Claude Desktop isn't on this PC for this user. Install it, open it once, then come back here.".to_string()),
                Desktop::NotAdded(_) => (false, "Not added yet.".to_string()),
                Desktop::Added { this: true, .. } => (true, "Added: Claude Desktop starts this program.".to_string()),
                Desktop::Added { command, .. } => (false, format!("Added, but it starts another copy: {command}. Add it again to use this one.")),
                Desktop::Unreadable(_, e) => (false, format!("Its settings file can't be read ({e}), so it is left alone. Paste the block below into it by hand.")),
            };
            note(ui, ok, &text);
            if let Some(f) = &file {
                ui.label(RichText::new(f.display().to_string()).monospace().size(11.0).color(th().text_dim));
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let can = matches!(st, Desktop::NotAdded(_) | Desktop::Added { this: false, .. });
                let added = matches!(st, Desktop::Added { .. });
                if page_button(ui, "Agents", "Add to Claude Desktop", can)
                    .on_hover_text("Keeps everything else in its settings, and the file as it was beside it (.bak)")
                    .clicked()
                {
                    if let Some(f) = &file {
                        self.setui.agents.note = Some(done(agents::desktop_add(f, &exe)));
                        self.setui.agents.desktop = None;
                    }
                }
                if page_button(ui, "Agents", "Remove from Claude Desktop", added).clicked() {
                    if let Some(f) = &file {
                        self.setui.agents.note = Some(done(agents::desktop_remove(f)));
                        self.setui.agents.desktop = None;
                    }
                }
                if ui.button("Look again").on_hover_text("Read Claude Desktop's settings again").clicked() {
                    self.setui.agents.desktop = None;
                    self.setui.agents.note = None;
                }
            });
            if let Some((ok, n)) = &self.setui.agents.note {
                note(ui, *ok, n);
            }
            ui.add_space(4.0);
            egui::CollapsingHeader::new(RichText::new("Add it by hand").size(12.0)).id_salt("agents_desktop_json").show(ui, |ui| {
                ui.label(RichText::new("In Claude Desktop: Settings → Developer → Edit Config, then put this in (merged with any other servers there):").size(11.5).color(th().text_dim));
                paste_block(ui, &agents::mcp_servers_json(&exe));
            });
        });
        ui.add_space(10.0);

        // AG5: the others, to copy and paste.
        agent_card(ui, Badge::claude_code(), "Claude Code", Some("Terminal"), "Run this once in a terminal (Command Prompt, PowerShell or a shell). Then /mcp in Claude Code lists nestpro, in every project.", |ui| {
            paste_block(ui, &agents::claude_code_command(&exe));
        });
        ui.add_space(10.0);
        agent_card(ui, Badge::codex(), "Codex", Some("OpenAI"), "Put this in Codex's settings file, config.toml in the .codex folder of your user folder.", |ui| {
            paste_block(ui, &agents::codex_toml(&exe));
        });
        ui.add_space(10.0);
        agent_card(ui, Badge::others(), "Other agents", None, "Cursor, VS Code, Windsurf and most other agents read a block like this in their MCP settings. Any agent that can start a program can use the command on its own.", |ui| {
            paste_block(ui, &agents::mcp_servers_json(&exe));
            ui.add_space(6.0);
            ui.label(RichText::new("Or the command on its own:").size(11.5).color(th().text_dim));
            paste_block(ui, &agents::server_line(&exe));
        });
        ui.add_space(10.0);
        agent_card(ui, Badge::scripts(), "Scripts", Some("Command line"), "The same operations also run from a command line, one per call, with answers as JSON.", |ui| {
            paste_block(ui, &format!("\"{}\" ops", exe.display()));
            ui.label(RichText::new("Lists every operation; help <operation> explains one.").size(11.5).color(th().text_dim));
        });
    }
}

fn done(r: Result<String, String>) -> (bool, String) {
    match r {
        Ok(m) => (true, m),
        Err(e) => (false, e),
    }
}
