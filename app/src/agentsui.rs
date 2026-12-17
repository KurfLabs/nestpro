//! Settings → Agents: how to connect an AI agent (Claude Desktop, Claude
//! Code, Codex, Cursor…) to this PC's nestpro, and a check that it answers.
//! The rules are in engine::agents (AG5–AG8).

use crate::design::{self, Tone};
use crate::engine::agents::{self, Desktop};
use crate::settings_ui::page_button;
use crate::theme::th;
use crate::App;
use eframe::egui;
use egui::{CornerRadius, RichText};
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
        let exe = this_program();
        self.checking = Some(crate::shared::in_background(move || agents::check_server(&exe, CHECK_WAIT)));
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
    design::copy_button(ui, "Copy", "Copy to the clipboard", || text.to_string());
}

// AG5: keep the product artwork local and share a texture between the
// navigation row and the instructions, including both Claude clients.
#[derive(Clone, Copy)]
struct Logo(&'static str, &'static [u8]);

const CLAUDE: Logo = Logo("Claude", include_bytes!("../assets/agents/claude.png"));
const OPENAI: Logo = Logo("OpenAI", include_bytes!("../assets/agents/openai.png"));
const CURSOR: Logo = Logo("Cursor", include_bytes!("../assets/agents/cursor.png"));
const VSCODE: Logo = Logo("VS Code", include_bytes!("../assets/agents/vscode.png"));
const WINDSURF: Logo = Logo("Windsurf", include_bytes!("../assets/agents/windsurf.png"));

const CLIENT_LINKS: [(&str, Logo, &str); 6] = [
    ("Claude Desktop", CLAUDE, "Claude Desktop"),
    ("Claude Code", CLAUDE, "Claude Code"),
    ("Codex", OPENAI, "Codex"),
    ("Cursor", CURSOR, "Other agents"),
    ("VS Code", VSCODE, "VS Code"),
    ("Windsurf", WINDSURF, "Other agents"),
];

#[cfg(test)]
pub(crate) fn link_labels() -> impl Iterator<Item = &'static str> {
    CLIENT_LINKS.iter().map(|&(label, _, _)| label)
}

impl Logo {
    fn image(self, ui: &egui::Ui, size: f32) -> egui::Image<'static> {
        let pixels = (size * ui.ctx().pixels_per_point()).round().clamp(1.0, 256.0) as u32;
        let key = egui::Id::unique(("agent_logo", self.0, pixels));
        let texture = ui.data(|d| d.get_temp::<egui::TextureHandle>(key)).unwrap_or_else(|| {
            let png = image::load_from_memory(self.1).expect("bundled agent logo")
                .resize(pixels, pixels, image::imageops::FilterType::Lanczos3).into_rgba8();
            let size = [png.width() as usize, png.height() as usize];
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &png);
            let texture = ui.ctx().load_texture(self.0, pixels, egui::TextureOptions::LINEAR);
            ui.data_mut(|d| d.insert_temp(key, texture.clone()));
            texture
        });
        egui::Image::new((texture.id(), egui::Vec2::splat(size)))
    }
}

enum Badge {
    Clients(&'static [Logo]),
    Local(&'static str),
}

fn agent_card<R>(ui: &mut egui::Ui, badge: Badge, title: &str, tag: Option<&str>, sub: &str, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let t = th();
    crate::settings_ui::anchor(ui, title);
    crate::design::surface()
        .inner_margin(egui::Margin { left: 18, right: 14, top: 14, bottom: 14 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                match badge {
                    Badge::Clients(logos) => {
                        for logo in logos { ui.add(logo.image(ui, 30.0)); }
                    }
                    Badge::Local(sign) => {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, CornerRadius::same(7), t.accent_soft);
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, sign, egui::FontId::monospace(16.0), t.accent_fg);
                    }
                }
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(crate::design::heading(ui, title, 15.0));
                        if let Some(tag) = tag {
                            design::badge(ui, Tone::Neutral, tag);
                        }
                    });
                    ui.add(egui::Label::new(RichText::new(sub).size(12.5).color(t.text_dim)).wrap());
                });
            });
            ui.add_space(8.0);
            body(ui)
        }).inner
}

fn note(ui: &mut egui::Ui, ok: bool, text: &str) {
    design::message(ui, if ok { Tone::Good } else { Tone::Warning }, text);
}

impl App {
    // ui-check settings-agents accent_and_agent_shortcuts_work_on_the_desktop
    pub(crate) fn settings_agents(&mut self, ui: &mut egui::Ui) {
        let demo = self.shot.is_some();
        let exe = if demo { PathBuf::from(r"C:\Apps\nestpro\nestpro.exe") } else { this_program() };
        ui.label(design::secondary(
            "Connect agents and scripts to the same job, nesting and program tools you use here. \
             The app reloads an open job after an agent changes it. Agents cannot send programs to a machine or change these settings.",
        ));
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            for (label, logo, destination) in CLIENT_LINKS {
                let button = egui::Button::image_and_text(logo.image(ui, 18.0), label)
                    .min_size(egui::vec2(0.0, 31.0));
                if ui.add(button).on_hover_text(format!("Show setup for {label}")).clicked() {
                    self.setui.jump = Some(destination.into());
                    ui.ctx().request_repaint();
                }
            }
        });
        ui.add_space(8.0);

        // AG8: the server, and a check that it answers.
        if let Some(Ok(r)) = crate::shared::take_done(&mut self.setui.agents.checking) {
            self.setui.agents.checked = Some(r);
        } else if self.setui.agents.checking.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        agent_card(ui, Badge::Local("🔌"), "This program", None, "Runs locally on this PC with the mcp command.", |ui| {
            ui.horizontal_wrapped(|ui| {
                let path = exe.display().to_string();
                let width = (ui.available_width() - 230.0).clamp(110.0, 420.0);
                ui.add_sized([width, 24.0], egui::Label::new(RichText::new(&path).monospace().size(11.5)).truncate())
                    .on_hover_text(&path);
                copy_button(ui, &path);
                let busy = self.setui.agents.checking.is_some();
                if page_button(ui, "Agents", "Test the connection", !busy).on_hover_text("Starts this program as an agent would, asks for its tools and stops it").clicked() {
                    self.setui.agents.start_check();
                }
                if busy {
                    ui.spinner();
                    ui.label(RichText::new("Starting it…").size(12.0).color(th().text_dim));
                }
            });
            match &self.setui.agents.checked {
                Some(Ok(c)) => note(ui, true, &format!("Connected to nestpro {} with {} tools.", c.version, c.tools)),
                Some(Err(e)) => note(ui, false, e),
                None => {}
            }
        });
        ui.add_space(10.0);

        // AG6: Claude Desktop, added in one click.
        if self.setui.agents.desktop.is_none() {
            let file = if demo { None } else { agents::desktop_config() };
            let st = agents::desktop_status(file.as_deref(), &exe);
            self.setui.agents.desktop = Some((file, st));
        }
        let (file, st) = self.setui.agents.desktop.clone().unwrap_or((None, Desktop::NotInstalled));
        agent_card(ui, Badge::Clients(&[CLAUDE]), "Claude Desktop", Some("One click"), "Adds nestpro to Claude Desktop's own list of servers on this PC (for this Windows user).", |ui| {
            let (ok, text) = match &st {
                Desktop::NotInstalled => (false, "Claude Desktop isn't on this PC for this user. Install it, open it once, then come back here.".to_string()),
                Desktop::NotAdded(_) => (false, "Not added yet.".to_string()),
                Desktop::Added { this: true, .. } => (true, "Added: Claude Desktop starts this program.".to_string()),
                Desktop::Added { command, .. } => (false, format!("Added, but it starts another copy: {command}. Add it again to use this one.")),
                Desktop::Unreadable(_, e) => (false, format!("Its settings file can't be read ({e}), so it is left alone. Paste the block below into it by hand.")),
            };
            if matches!(st, Desktop::NotAdded(_) | Desktop::NotInstalled) {
                design::message(ui, Tone::Neutral, &text);
            } else {
                note(ui, ok, &text);
            }
            if let Some(f) = &file {
                ui.label(RichText::new(f.display().to_string()).monospace().size(11.0).color(th().text_dim));
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let can = matches!(st, Desktop::NotAdded(_) | Desktop::Added { this: false, .. });
                let added = matches!(st, Desktop::Added { .. });
                if page_button(ui, "Agents", "Add to Claude Desktop", can)
                    .on_hover_text("Keep the existing settings and save a copy of the file beside it (.bak)")
                    .on_disabled_hover_text(if added { "This program is already added." } else { "Open Claude Desktop once and check that its settings can be read." })
                    .clicked()
                {
                    if let Some(f) = &file {
                        self.setui.agents.note = Some(agents::desktop_add(f, &exe).map_or_else(|e| (false, e), |m| (true, m)));
                        self.setui.agents.desktop = None;
                    }
                }
                if page_button(ui, "Agents", "Remove from Claude Desktop", added).on_disabled_hover_text("No connection to remove.").clicked() {
                    if let Some(f) = &file {
                        self.setui.agents.note = Some(agents::desktop_remove(f).map_or_else(|e| (false, e), |m| (true, m)));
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
        agent_card(ui, Badge::Clients(&[CLAUDE]), "Claude Code", Some("Terminal"), "Run this once in a terminal (Command Prompt, PowerShell or a shell). Then /mcp in Claude Code lists nestpro, in every project.", |ui| {
            paste_block(ui, &agents::claude_code_command(&exe));
        });
        ui.add_space(10.0);
        agent_card(ui, Badge::Clients(&[OPENAI]), "Codex", Some("OpenAI"), "Put this in Codex's settings file, config.toml in the .codex folder of your user folder.", |ui| {
            paste_block(ui, &agents::codex_toml(&exe));
        });
        ui.add_space(10.0);
        agent_card(ui, Badge::Clients(&[VSCODE]), "VS Code", None, "Merge this block into your workspace’s .vscode/mcp.json file. Keep existing server entries.", |ui| {
            paste_block(ui, &agents::vscode_json(&exe));
        });
        ui.add_space(10.0);
        agent_card(ui, Badge::Clients(&[CURSOR, WINDSURF]), "Other agents", None, "Cursor, Windsurf and other clients that use mcpServers can use this block in their MCP settings.", |ui| {
            paste_block(ui, &agents::mcp_servers_json(&exe));
            ui.add_space(6.0);
            ui.label(RichText::new("Or the command on its own:").size(11.5).color(th().text_dim));
            paste_block(ui, &agents::server_line(&exe));
        });
        ui.add_space(10.0);
        agent_card(ui, Badge::Local("$"), "Scripts", Some("Command line"), "The same operations also run from a command line, one per call, with answers as JSON.", |ui| {
            paste_block(ui, &format!("\"{}\" ops", exe.display()));
            ui.label(RichText::new("Lists every operation; help <operation> explains one.").size(11.5).color(th().text_dim));
        });
    }
}
