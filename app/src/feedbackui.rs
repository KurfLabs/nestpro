//! The Feedback window and the crash note (FB1–FB8): the window's side of
//! `engine::feedback`, which the agents' `feedback` operation calls too.

use crate::engine::feedback::{self, Crash, Kind, Note};
use crate::design::{self, Tone};
use crate::theme::th;
use crate::App;
use eframe::egui;
use egui::RichText;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

/// What the Feedback window holds between frames.
#[derive(Default)]
pub struct FeedbackUi {
    pub open: bool,
    /// The window opens after this frame: the picture of the window is
    /// taken first, without the Feedback window in it (FB1).
    opens_after: Option<u64>,
    pub kind: Kind,
    pub text: String,
    pub with_picture: bool,
    pub with_job: bool,
    /// The window as it was when Feedback was pressed, as PNG.
    picture: Option<Vec<u8>>,
    picture_rx: Option<Receiver<Option<Vec<u8>>>>,
    /// The screen in front when Feedback was pressed ("Nesting › Home").
    screen: String,
    /// The crash this note goes with (FB7).
    pub crash: Option<Crash>,
    /// The crash remembered from last time, not answered yet (FB7).
    pub crash_card: Option<Crash>,
    /// What the last Save note or Post on GitHub said.
    said: Option<Result<String, String>>,
    saved_folder: Option<PathBuf>,
}

/// The window's picture as PNG bytes.
fn png(img: &egui::ColorImage) -> Option<Vec<u8>> {
    let [w, h] = img.size;
    let mut bytes = Vec::with_capacity(w * h * 4);
    for c in &img.pixels {
        bytes.extend_from_slice(&[c.r(), c.g(), c.b(), 255]);
    }
    let im = image::RgbaImage::from_raw(w as u32, h as u32, bytes)?;
    let mut out = std::io::Cursor::new(Vec::new());
    im.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// This PC's settings folder: the last crash is kept there (FB7).
pub fn pc_dir() -> PathBuf {
    crate::settings::AppSettings::file().parent().map(std::path::Path::to_path_buf).unwrap_or_default()
}

/// Open a web link in the PC's own browser.
pub fn open_link(url: &str) {
    #[cfg(windows)]
    let r = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(not(windows))]
    let r = std::process::Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(url).spawn();
    let _ = r;
}

impl App {
    /// The screen and ribbon tab in front, as a person names them.
    pub fn screen_name(&self) -> String {
        use crate::{Tab, Screen};
        let screen = match self.screen {
            Screen::Jobs => "Jobs",
            Screen::Nesting => "Nesting",
            Screen::Part => "Part",
            Screen::Part3D => "Part 3D",
            Screen::Bars => "Bars",
        };
        let tab = match self.tab {
            Tab::Home => "Home",
            Tab::Sheet => "Sheet",
            Tab::Technology => "Technology",
            Tab::View => "View",
            Tab::Machining => "Machining",
            Tab::Simulation => "Simulation",
            Tab::Notes => "Notes",
            Tab::Utilities => "Utilities",
        };
        if self.screen == Screen::Jobs { screen.into() } else { format!("{screen} › {tab}") }
    }

    /// The Feedback button (FB1): a picture of the window is taken as it is
    /// now, then the window opens.
    pub fn open_feedback(&mut self, ctx: &egui::Context) {
        let f = &mut self.feedback;
        f.said = None;
        f.saved_folder = None;
        if f.open || f.opens_after.is_some() {
            return;
        }
        // FB1: both tick boxes start off each time.
        f.picture = None;
        f.with_picture = false;
        f.with_job = false;
        let (tx, rx) = channel();
        ctx.request_screenshot(move |img| {
            let _ = tx.send(png(&img));
        });
        f.picture_rx = Some(rx);
        f.opens_after = Some(ctx.cumulative_frame_nr());
        self.feedback.screen = self.screen_name();
    }

    /// FB7: the note at the top of the window after a crash.
    pub fn crash_card(&mut self, ctx: &egui::Context) {
        let Some(c) = self.feedback.crash_card.clone() else { return };
        if self.feedback.open {
            return;
        }
        let mut write = false;
        let top = 70.0 + crate::ui_parts::RIBBON_H;
        let close = crate::widgets::top_note(ctx, "crash_card", top, th().warn_bg, th().border, RichText::new(format!("The program closed unexpectedly {}.", self.clock.when(c.when))).strong().color(th().text_strong), RichText::new("A short note on what you were doing helps fix it.").color(th().text), "Not now: don't ask about this crash again", |ui| {
            write = ui.button("Write a note…").on_hover_text("Opens Feedback with the error's details added to the note").clicked();
        });
        if write {
            self.feedback.crash = self.feedback.crash_card.take();
            self.feedback.kind = Kind::Problem;
            self.open_feedback(ctx);
        }
        if close {
            self.feedback.crash_card = None;
            if self.shot.is_none() {
                feedback::forget_crash(&pc_dir());
            }
        }
    }

    /// The Feedback window (FB1–FB6).
    pub fn feedback_window(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.feedback.picture_rx {
            if let Ok(p) = rx.try_recv() {
                self.feedback.picture = p;
                self.feedback.picture_rx = None;
            }
        }
        if let Some(f) = self.feedback.opens_after {
            if ctx.cumulative_frame_nr() > f {
                self.feedback.opens_after = None;
                self.feedback.open = true;
            }
            ctx.request_repaint();
        }
        if !self.feedback.open {
            return;
        }
        let (target, in_library) = feedback::target(&self.library_dir());
        let mut open = !crate::design::escape(ctx, "feedback");
        let (mut save, mut post, mut show) = (false, false, false);
        let has_job = !self.parts.is_empty() || !self.result.sheets.is_empty() || !self.tube_parts().is_empty();
        let shot = self.shot.is_some();
        // ui-check jobs-feedback
        design::short_window(ctx, "feedback", "Feedback", 592.0).open(&mut open).show(ctx, |ui| {
            design::window_body(ui);
            let f = &mut self.feedback;
            ui.horizontal_wrapped(|ui| {
                for k in Kind::ALL {
                    if design::tab(ui, k.label(), f.kind == k).on_hover_text(k.hint()).clicked() {
                        f.kind = k;
                    }
                }
            });
            let hint = match f.kind {
                Kind::Problem => "What were you doing, what happened, and what did you expect?",
                Kind::Idea => "What should the program do, and what would it save you?",
                Kind::Question => "What are you trying to do?",
            };
            design::prompt_body(ui, |ui| {
                let rows = if ui.ctx().content_rect().height() < 760.0 { 4 } else { 6 };
                let label = ui.label(design::heading(ui, "Your note", 14.0));
                ui.add(egui::TextEdit::multiline(&mut f.text).hint_text(hint).desired_rows(rows).desired_width(f32::INFINITY)).labelled_by(label.id);
                if let Some(c) = &f.crash {
                    design::message(ui, Tone::Warning, &format!("Error details included with the saved note\n{}", c.text(&self.clock)));
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(design::heading(ui, "Attachments", 14.0));
                    ui.label(design::secondary("Optional · saved with the note only"));
                });
                ui.add_enabled_ui(f.picture.is_some(), |ui| {
                    ui.checkbox(&mut f.with_picture, "Attach a picture of the window")
                        .on_hover_text("The window as it was when you pressed Feedback")
                        .on_disabled_hover_text(if f.picture_rx.is_some() { "Capturing the window…" } else { "No picture of the window could be taken" });
                });
                ui.add_enabled_ui(has_job, |ui| {
                    ui.checkbox(&mut f.with_job, "Attach the open job")
                        .on_hover_text("Includes sheet and tube work and any unsaved changes")
                        .on_disabled_hover_text("Open a job first");
                });
                if !has_job { f.with_job = false; }
                let (tone, destination) = if in_library {
                    (Tone::Info, "Save note writes to the shop’s Library › Feedback folder.")
                } else {
                    (Tone::Warning, "Library unavailable. Save note writes to Documents › Sheet Nesting › Feedback on this PC.")
                };
                design::message(ui, tone, destination);
                egui::CollapsingHeader::new(design::heading(ui, "What gets saved", 13.0)).id_salt("feedback_saved").default_open(shot).show(ui, |ui| {
                    let machine = self.cfg.machines.get(self.cfg.active_machine).map_or_else(|| self.spec.machine.label().to_string(), |m| m.name.clone());
                    let who = if shot { "Demo on PC-A".to_owned() } else { self.who.label() };
                    let mut lines = vec![
                        format!("{} · your text, date and time, {who}", f.kind.label()),
                        format!("Version {} · {} · {} · {machine}", crate::updates::VERSION, feedback::system(), f.screen),
                    ];
                    if !self.job_name.is_empty() { lines.push(format!("Job name · {}", self.job_name)); }
                    if f.with_picture { lines.push("Window picture".into()); }
                    if f.with_job { lines.push("Copy of the open job".into()); }
                    if f.crash.is_some() { lines.push("Error details".into()); }
                    for line in lines { ui.label(design::secondary(format!("• {line}"))); }
                    ui.add(egui::Label::new(design::secondary(target.display().to_string())).wrap());
                });
                if let Some(said) = &f.said {
                    match said {
                        Ok(m) => design::message(ui, Tone::Good, m),
                        Err(m) => design::message(ui, Tone::Warning, m),
                    }
                }
            });
            ui.add_space(4.0);
            ui.label(design::secondary("GitHub is public. It receives your text, category and version. Leave out customer names and job details."));
            design::actions(ui, |ui| {
                let typed = !f.text.trim().is_empty();
                save = design::primary(ui, "Save note", typed || f.crash.is_some())
                    .on_hover_text(if in_library { "Save in the Library’s Feedback folder" } else { "Save on this PC" })
                    .on_disabled_hover_text("Write a note first").clicked();
                if f.saved_folder.is_some() {
                    show = ui.button("Show folder").on_hover_text("Open the saved note’s folder").clicked();
                }
                post = ui.add_enabled_ui(typed, |ui| {
                    ui.button("Post on GitHub…")
                        .on_hover_text("Review a public issue in your browser. Posting requires a GitHub account. Attachments stay here.")
                        .on_disabled_hover_text("Write a note first").clicked()
                }).inner;
            });
        });
        if save {
            self.save_feedback();
        }
        if post {
            let f = &mut self.feedback;
            open_link(&feedback::github_link(f.kind, &f.text, crate::updates::VERSION));
            f.said = Some(Ok("Your web browser opens GitHub with the text filled in: check it, then press Create there to post it.".into()));
        }
        if show {
            if let Some(d) = &self.feedback.saved_folder {
                crate::open_folder(d);
            }
        }
        if !open {
            self.feedback.open = false;
            self.feedback.picture = None;
        }
    }

    /// Save note (FB2–FB4).
    fn save_feedback(&mut self) {
        let job = if self.feedback.with_job { crate::jobfile::to_text_on(&self.current_jobfile(), crate::updates::VERSION).ok().map(String::into_bytes) } else { None };
        let f = &self.feedback;
        let note = Note {
            kind: f.kind,
            text: f.text.clone(),
            when: self.clock.now(),
            who: self.who.clone(),
            version: crate::updates::VERSION.into(),
            system: feedback::system(),
            screen: f.screen.clone(),
            machine: self.machine_name(),
            job: self.job_name.clone(),
            crash: f.crash.clone(),
            attached: vec![],
        };
        let picture = if f.with_picture { f.picture.clone() } else { None };
        let r = feedback::save(&self.library_dir(), &note, &self.clock, picture.as_deref(), job.as_deref());
        let f = &mut self.feedback;
        match r {
            Ok(s) => {
                f.said = Some(Ok(s.message()));
                f.saved_folder = Some(s.folder);
                f.text.clear();
                f.with_job = false;
                f.with_picture = false;
                if f.crash.take().is_some() && self.shot.is_none() {
                    feedback::forget_crash(&pc_dir());
                }
            }
            Err(e) => f.said = Some(Err(e)),
        }
    }

    /// Screenshots (`--feedback`): the window open on made-up text.
    pub fn demo_feedback(&mut self) {
        let has_job = !self.parts.is_empty() || !self.result.sheets.is_empty() || !self.tube_parts().is_empty();
        let f = &mut self.feedback;
        f.open = true;
        f.kind = Kind::Problem;
        f.text = "Nest all put two DEMO-001 brackets on top of each other on sheet 2.\nI expected them side by side.".into();
        f.with_job = has_job;
        self.feedback.screen = self.screen_name();
    }

    /// Screenshots (`--crash-note`): the note after a made-up crash.
    pub fn demo_crash_note(&mut self) {
        self.feedback.crash_card = Some(Crash { when: self.clock.now().saturating_sub(5 * 60), version: crate::updates::VERSION.into(), message: "index out of bounds".into(), place: "src/nest.rs:120".into() });
    }
}
