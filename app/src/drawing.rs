//! Opening a part: the original's Drawing module (ribbon in
//! Ui\Drawing.xml). It has its own tab set — Home (drawing and editing),
//! Technology, Machining, View, Simulation, Notes, Utilities — and its own look:
//! the part on a black background, contours in the cut colour, marking texts in
//! green, red dashed axes through the origin and a full-screen cross cursor.
//! See MECHANICS.md "Opening a part (Drawing module)".

use crate::design::ChoiceList;
use crate::nest::{self, Part, TextKind, P};
use crate::orderpick::ContoursItem;
use crate::theme::th;
use crate::ui_parts::*;
use crate::{cnc, App, Tab, Screen};
use eframe::egui;
use egui::{Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, Vec2};

// Colours from the original's LANTEKIN.CNI (lines "Cnnn R G B style width",
// rule DR2).
/// C002 255 0 0, style 2 (dashed): the axes.
pub const C_AXES: [u8; 3] = [255, 0, 0];
/// C008 255 255 0: the original's cut contour colour. Here a cut contour
/// takes it until the part is machined, then its cut quality's colour (CS7,
/// CS8).
pub const C_CUT: [u8; 3] = [255, 255, 0];
/// C011 255 255 255, style 2: the cross cursor.
pub const C_CURSOR: [u8; 3] = [255, 255, 255];
/// C053 0 255 0: marking (machined) texts.
pub const C_MARK: [u8; 3] = [0, 255, 0];
/// C057 0 200 0, style 2: contours already cut in the simulation.
pub const C_DONE: [u8; 3] = [0, 200, 0];
/// Drawing background (near-black navy, as in the original).
pub const C_BACKGROUND: [u8; 3] = [0, 0, 16];
/// The part's simulation speeds, × real time: slower than the sheet's, so a
/// lead-in can be followed into its contour (our choice).
pub const PART_SIM_SPEEDS: [f64; 5] = [0.1, 0.25, 0.5, 1.0, 5.0];
/// The part's default simulation speed: real time.
pub const PART_SIM_SPEED: f64 = 1.0;
/// Snap aperture for the measuring tool (screen px).
pub const SNAP_PX: f32 = 10.0;

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// The Modify → Break elements tool in use on the part (BE1–BE8).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Modify {
    Break,
    Cut1,
    CutSeveral,
    Join,
    Bridge,
}

impl Modify {
    /// The tool's name, its old name and what it is for, then the clicks.
    fn info(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Modify::Break => ("Split at point", "Break", "Split a line, arc or circle in two where you click. Nothing is cut away: use it to trim or bridge from that spot afterwards.\n1. Click the line where it should split."),
            Modify::Cut1 => ("Trim overhang", "Cut 1", "Cut back a line that runs past another.\n1. Click the line it should stop at.\n2. Click the bit sticking out past it.\nRed dashes show what will be cut before you click."),
            Modify::CutSeveral => ("Trim several", "Cut several", "Cut back several lines to the same line.\n1. Click the line they should stop at.\n2. Click each bit sticking out past it, one after another.\nEsc picks a new line to stop at; Esc again puts the tool down."),
            Modify::Join => ("Make corner", "Join", "Two lines that cross become a clean corner.\n1. Click the first line, on the bit past the crossing.\n2. Click the second line, on the bit past the crossing.\nBoth bits are cut away."),
            Modify::Bridge => ("Add bridge", "Bridges", "Leave a strip of material across a hole or slot, so it is cut as two holes.\n1. Click the edge where the bridge starts.\n2. Click the edge across from it.\nThe width is set below. From a hole to the outline it opens the hole to the outside instead."),
        }
    }

    /// The tool's name, as on its button: what it does, in plain words
    /// (the original's names are in `old_name`).
    pub fn label(self) -> &'static str {
        self.info().0
    }

    /// The original program's name for the tool, given in its tooltip for
    /// those who know it by that name.
    pub fn old_name(self) -> &'static str {
        self.info().1
    }

    /// The tooltip on the tool's button: what it is for, then the clicks.
    pub fn help(self) -> String {
        let (_, old, how) = self.info();
        format!("{how}\nOld name: {old}.")
    }

    /// What to click next, after `picks` clicks (the note in the Part view
    /// and the status bar).
    pub fn prompt(self, picks: usize) -> &'static str {
        match (self, picks) {
            (Modify::Break, _) => "Click the line where it should split (the white ring shows the spot).",
            (Modify::Cut1 | Modify::CutSeveral, 0) => "Click the line the overhang should stop at.",
            (Modify::Cut1, _) => "Click the bit sticking out past it. Red dashes show what will be cut.",
            (Modify::CutSeveral, _) => "Click each bit sticking out past it. Red dashes show what will be cut.",
            (Modify::Join, 0) => "Click the first line, on the bit past the crossing (that bit is cut away).",
            (Modify::Join, _) => "Click the second line, on the bit past the crossing. Red dashes show what will be cut.",
            (Modify::Bridge, 0) => "Click the edge where the bridge starts (it runs square off that edge).",
            (Modify::Bridge, _) => "Click the edge across from it. Green sides become cuts; the label says if the strip stays.",
        }
    }

    /// The edit the clicks so far make with one more click at `next` (the
    /// last click, or the point under the pointer for the preview); `None`
    /// while the tool needs more clicks.
    pub fn edit(self, picks: &[P], next: P, width: f64) -> Option<crate::engine::breakelems::Edit> {
        use crate::engine::breakelems::Edit;
        if picks.len() + 1 < self.picks() {
            return None;
        }
        Some(match self {
            Modify::Break => Edit::Break(next),
            Modify::Cut1 | Modify::CutSeveral => Edit::Cut { base: picks[0], pieces: vec![next] },
            Modify::Join => Edit::Join(picks[0], next),
            Modify::Bridge => Edit::Bridge { first: picks[0], second: next, width },
        })
    }

    /// The edit the clicks make with one more at `next`, and whether it was
    /// taken the other way round: Cut's base and piece may be clicked in
    /// either order — when the edit as clicked would be refused or would
    /// open a hole, and the second click's line works as the base without
    /// that, that is the edit (BE4).
    /// Only the first pair of clicks may swap: Cut several's kept base
    /// (`kept`) stays the base.
    #[allow(clippy::too_many_arguments)]
    pub fn edit_either_way(self, part: &crate::nest::Part, picks: &[P], next: P, width: f64, tol: f64, kept: bool) -> Option<(crate::engine::breakelems::Edit, bool)> {
        use crate::engine::breakelems::{preview, Edit};
        let edit = self.edit(picks, next, width)?;
        if let (Modify::Cut1 | Modify::CutSeveral, [first], false) = (self, picks, kept) {
            let other = Edit::Cut { base: next, pieces: vec![*first] };
            let opens = |v: &crate::engine::breakelems::Preview| v.holes.1 < v.holes.0;
            let worse = preview(part, &edit, tol).map_or(true, |v| opens(&v));
            if worse && preview(part, &other, tol).is_ok_and(|v| !opens(&v)) {
                return Some((other, true));
            }
        }
        Some((edit, false))
    }

    /// Clicks it takes before the tool acts.
    pub fn picks(self) -> usize {
        match self {
            Modify::Break => 1,
            _ => 2,
        }
    }
}

/// What a Break elements click did, for the note under the tool's prompt.
#[derive(Clone, Debug)]
pub struct ModifyNote {
    pub text: String,
    /// Done (true) or refused.
    pub ok: bool,
    /// A refused click: where, so the view can ring it.
    pub spot: Option<P>,
}

/// The bridge width the Bridges tool starts with, mm (our choice; BE7).
pub const BRIDGE_WIDTH: f64 = 3.0;

/// State of the drawing view.
#[derive(Clone, Debug)]
pub struct DrawView {
    pub axes: bool,
    /// The original's colours (black background, contour/marking colours).
    pub lantek_colors: bool,
    pub dims: bool,
    pub texts_dims: bool,
    /// Machining (cut order, pierces) shown; "Delete instructions" hides it.
    pub machining: bool,
    pub info: bool,
    pub vertices: bool,
    /// The measuring tools (DR7–DR11).
    pub meas: crate::measureui::Measurer,
    /// The "What's still missing" window.
    pub show_missing: bool,
    /// The last check of the shown part (Verify part / Verify machining):
    /// part, title, passed, findings. Shown on the drawing until closed.
    pub check: Option<(usize, String, bool, Vec<String>)>,
    /// Show the original's commands this rebuild doesn't have, greyed out. Off
    /// by default: the original leaves out commands that aren't available and
    /// drops groups and tabs left empty (rules RB4, RB5).
    pub show_unbuilt: bool,
    /// Label every contour with the standard shape it was recognised as.
    pub std_shapes: bool,
    pub zoom_window: bool,
    pub full_screen: bool,
    /// Simulation: seconds into the part's program (None = not simulating).
    pub sim: Option<f64>,
    pub sim_run: bool,
    pub sim_last: f64,
    /// Simulation speed, × real time (the Speed group).
    pub sim_speed: f64,
    /// Bring the head into view on the next frame (after Beginning,
    /// Previous, Next or End, when zoomed in).
    pub sim_follow: bool,
    pub cursor: Option<P>,
    /// The Smooth window, open with the values being set (SM21).
    pub smooth: Option<crate::engine::smooth::Smooth>,
    /// The Resize window, open with the offset being set (FO9).
    pub resize: Option<crate::resizeui::ResizeBox>,
    /// The Break elements tool in use, and the points clicked for it so far
    /// (each on the element it picked, so zooming between clicks keeps it).
    pub modify: Option<Modify>,
    pub modify_picks: Vec<P>,
    /// What the last click did (done or refused), shown under the tool's
    /// prompt in the Part view until the next click.
    pub modify_note: Option<ModifyNote>,
    /// Where Break put element ends while the tool is in hand (white ticks).
    pub modify_marks: Vec<P>,
    /// The part those clicks, the note and the marks are on (its number,
    /// and how many parts there were, so a part removed starts clean too).
    pub modify_part: Option<(usize, usize)>,
    /// Cut several's base is kept from an earlier cut (it no longer swaps).
    pub modify_base_kept: bool,
    /// Screenshots: the pointer is taken to be here (part mm) for the
    /// Break elements preview.
    pub shot_hover: Option<P>,
    /// The Bridges tool's width, mm: kept for the next bridge (BE7).
    pub bridge_width: f64,
}

impl Default for DrawView {
    fn default() -> Self {
        DrawView {
            axes: true,
            lantek_colors: true,
            dims: true,
            texts_dims: true,
            machining: true,
            info: true,
            vertices: false,
            meas: Default::default(),
            show_missing: false,
            check: None,
            show_unbuilt: false,
            std_shapes: false,
            zoom_window: false,
            full_screen: false,
            sim: None,
            sim_run: false,
            sim_last: 0.0,
            sim_speed: PART_SIM_SPEED,
            sim_follow: false,
            cursor: None,
            smooth: None,
            resize: None,
            modify: None,
            modify_picks: vec![],
            modify_note: None,
            modify_marks: vec![],
            modify_part: None,
            modify_base_kept: false,
            shot_hover: None,
            bridge_width: BRIDGE_WIDTH,
        }
    }
}

impl DrawView {
    /// A Break elements tool's clicks, note and marks go (BE1).
    pub fn forget_modify_clicks(&mut self) {
        self.modify_picks.clear();
        self.modify_note = None;
        self.modify_marks.clear();
    }
}

/// What the original's Drawing module has that this rebuild doesn't yet, tab by
/// tab and group by group (Ui\Drawing.xml with the original's captions).
pub const MISSING: &[(&str, &str, &[&str])] = &[
    ("Home", "Draw", &["Delete Geometry", "2D points", "Line segments", "Lines", "Continuous line/arc", "Arc segments", "Full circles", "Squares", "Rectangles", "Modified rectangles", "Polygons", "Obround slots", "Radial slots", "Ovals", "Ellipses", "Pulleys"]),
    ("Home", "Access to points", &["Center point contour", "Intersection point", "Double intersection", "Tangent point", "Projected point"]),
    ("Home", "Modify", &["Fillets", "Chamfer", "Offset", "Lengthen elements", "Join elements", "Fitting: By points, Make tangent, Reduce overlappings", "Shorten-lengthen", "Join and fillet"]),
    ("Home", "One-touch Figures", &["One-touch figures 1–12"]),
    ("Home", "Transform", &["Copy", "Move", "Stretch", "Rotate", "Scale", "Place Near", "Mirror", "Break Parts", "Union", "Subtraction", "Intersection", "Change Cutting Direction", "Contour Ordering", "Transform One-Touch Figures"]),
    ("Home", "Review", &["Detect part", "View Verify Geometry Points"]),
    ("Home", "Macros", &["Macros", "Record a macro"]),
    ("Technology", "Lead-in/Lead-outs", &["12 more lead types (16 in all)", "Dynamic lead-in/outs", "Custom lead-in/outs", "Move point of lead-in or lead-out", "Lead-out like the lead-in", "Add element", "Tangent arc by 2 segments", "Lead-in/out in bisector"]),
    ("Technology", "Micro-Joints", &["Nano-joints", "Move point of a micro-joint lead", "Transform to geometry"]),
    ("Technology", "Loops", &["Second loop type", "Round angles"]),
    ("Technology", "Bevel", &["3D bevel (lower face, connections)"]),
    ("Technology", "Cut Technology", &["Marking", "No cut", "Clean cut", "Cutting (per contour)", "Micro-joint", "Dynamic", "Auxiliary geometry", "Hatch pattern", "Bending geometry", "Colour per technology type"]),
    ("Technology", "Punch Technology", &["Punches, nibbling, shear (punch machines)"]),
    ("Technology", "Texts", &["Written text", "QR codes", "Templates", "Vectorize text"]),
    ("Machining", "Machining", &["Initialize", "Postprocess", "Rapids (dry run)", "Goto"]),
    ("Machining", "Contours", &["All Drill Cycles", "Automatic Cycles", "Flying cut in holes", "Semi-automatic hole destruction", "Hatch pattern machining"]),
    ("Machining", "Cycles", &["Simple, circular, linear, grid and irregular cycles", "Milling pockets and nibbling"]),
    ("Machining", "Modify", &["Order machining", "Micro-joints at the end of the contour", "Regenerate", "Modify lead-in/outs", "Avoid holes already cut", "Continuous cut", "Copy / transform machining", "Modify compensation"]),
    ("Machining", "Options", &["Optimize", "Speed rates", "Postprocessor words", "Contour attributes"]),
    ("Machining", "Component Extraction", &["Automatic", "Manual stop / trap / lift", "Semiautomatic stop / trap / lift", "Assign extractions", "Assign boxes"]),
    ("View", "Display", &["Part Machining List", "Simulation Window", "Machining Explorer", "3D view", "Change co-ordinates", "Auxiliary geometry", "Bending geometry", "Redraw"]),
    ("View", "Zoom", &["Zoom Dynamic", "Zoom Scale", "Zoom Base", "Define limits"]),
    ("Simulation", "Simulate", &["Program (step by G-code line)", "ISN position", "Mouse positioning", "Previous / next tool", "Previous / next reposition", "Multihead", "Previous / next extraction"]),
    ("Notes", "Dimension Notes", &["Semi-automatic", "Dimension note styles 1–7", "Configuration", "Change data", "Modify dimension", "Dimension size", "Dimension constraints", "Explode dimensions"]),
    ("Utilities", "Utilities", &["Cut of double or triple bevels", "Partial cut of a contour", "Open Drafting", "Compare Geometries", "Bitmap", "Mosaic", "Search all lift positions", "Delete all lift positions", "Add arcs in pockets", "Add arcs in pockets manually"]),
];

/// What the rebuild already has in the Drawing module.
pub const BUILT: &[(&str, &str)] = &[
    ("Home", "Back/previous/next part, Access to points (picked, end, mid, centre, near), Smooth (Fitting → Smooth), Resize (holes and contours bigger or smaller), Break elements (the Fix lines group: Split at point, Trim overhang, Trim several, Make corner, Add bridge), Verify Part, Time and cost, View Geometry, Distance and Angle, Angle between three points, Orthogonal"),
    ("Technology", "Lead-ins (4 types, keypad position, on element), micro-joints (gap, leads, corner; edit leads), shred cutouts (the original's automatic and manual hole destruction: grid or cross lines through any cutout's scrap, by size or picked), loops, cut quality, marking / special / note texts (curved), apply to selected or all parts"),
    ("Machining", "Automatic, Delete instructions, Contours (Manual Contours by click, box or sweep, Automatic, Parts, All Marks, All Cut, All Contours of one Quality), cut order numbers and rapids, CN and system (kerf) compensation, Current status, Verify the Machining"),
    ("View", "Axis, Color Display, Machining Window, Restore Panels, Full Screen, Show Parts, Zoom All / Window / Previous / In / Out"),
    ("Simulation", "Beginning, Previous, Run/Pause, Next, End, Stop"),
    ("Notes", "Automatic / Delete dimension notes, Texts, Modify text, Text and Dimensions"),
];

fn soon(name: &str) -> String {
    format!("{name} — not available yet.")
}

/// Is the Utilities tab shown? None of its commands are built, so — like the
/// original dropping a tab with no groups (rule RB5) —
/// it only appears when unbuilt commands are shown.
pub fn utility_tab_shown(v: &DrawView) -> bool {
    v.show_unbuilt
}

/// One small ribbon command (the original's small-icon rows).
pub struct Mini {
    pub label: &'static str,
    pub enabled: bool,
    /// Some(on) for an on/off setting (shows a check box), None for a command.
    pub state: Option<bool>,
    /// One of several tools that exclude each other (shows a radio dot).
    pub radio: bool,
    /// A command's small picture (on/off settings show their box instead).
    pub icon: Option<Icon>,
    pub tip: String,
}

impl Mini {
    pub fn with_icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
}

pub fn act(label: &'static str, enabled: bool, tip: &str) -> Mini {
    Mini { label, enabled, state: None, radio: false, icon: None, tip: tip.to_string() }
}

pub fn toggle(label: &'static str, on: bool, tip: &str) -> Mini {
    Mini { label, enabled: true, state: Some(on), radio: false, icon: None, tip: tip.to_string() }
}

/// One of a set of tools of which only one is on at a time.
pub fn choice(label: &'static str, on: bool, tip: &str) -> Mini {
    Mini { label, enabled: true, state: Some(on), radio: true, icon: None, tip: tip.to_string() }
}

/// Height of a small ribbon command; three fill a ribbon group exactly.
pub const MINI_H: f32 = 22.0;

/// Small commands stacked three to a column, lined up with the big buttons:
/// text left-aligned, a soft highlight on hover, on/off settings with a check
/// box (ticked when on). Returns the clicked index.
pub fn minis(ui: &mut egui::Ui, items: &[Mini]) -> Option<usize> {
    let t = th();
    let mut hit = None;
    // Columns go straight into the group's row (a nested row would be
    // centred in a taller line and sit lower than the big buttons).
    {
        for (c, chunk) in items.chunks(3).enumerate() {
            if c > 0 {
                ui.add_space(4.0);
            }
            let font = FontId::proportional(12.0);
            let colw = chunk.iter().map(|m| ui.painter().layout_no_wrap(m.label.to_string(), font.clone(), t.text).size().x).fold(0.0, f32::max) + 30.0;
            // The column is exactly as tall as a big ribbon button (3 rows + 2 gaps).
            let (col, _) = ui.allocate_exact_size(Vec2::new(colw, 3.0 * MINI_H + 4.0), egui::Sense::hover());
            {
                for (k, m) in chunk.iter().enumerate() {
                    let sense = if m.enabled { egui::Sense::click() } else { egui::Sense::hover() };
                    let r = Rect::from_min_size(Pos2::new(col.left(), col.top() + k as f32 * (MINI_H + 2.0)), Vec2::new(colw, MINI_H));
                    let resp = ui.interact(r, ui.scope_id().with(("mini", c, k, m.label)), sense);
                    let on = m.state == Some(true);
                    let hover = ui.ctx().animate_bool_with_time(resp.id.with("mh"), m.enabled && resp.hovered(), 0.1);
                    let p = ui.painter();
                    if on {
                        p.rect_filled(r, CornerRadius::same(6), t.accent_soft);
                    } else if hover > 0.0 {
                        p.rect_filled(r, CornerRadius::same(6), with_alpha(t.hover, (hover * 255.0) as u8));
                    }
                    let col = if !m.enabled { with_alpha(t.text_dim, 160) } else if on { t.accent_fg } else { t.text };
                    let dot = Pos2::new(r.left() + 11.0, r.center().y);
                    // On/off settings show a check box (radio dots are for one-of-several choices).
                    let bx = Rect::from_center_size(dot, Vec2::splat(11.0));
                    match m.state {
                        Some(on) if m.radio => {
                            p.circle_stroke(dot, 5.0, Stroke::new(1.2, if on { t.accent_fg } else { t.text_dim }));
                            if on {
                                p.circle_filled(dot, 2.8, t.accent_fg);
                            }
                        }
                        Some(true) => {
                            p.rect_filled(bx, CornerRadius::same(3), t.accent);
                            let s = Stroke::new(1.6, Color32::WHITE);
                            p.line_segment([dot + Vec2::new(-3.0, 0.2), dot + Vec2::new(-0.8, 2.6)], s);
                            p.line_segment([dot + Vec2::new(-0.8, 2.6), dot + Vec2::new(3.2, -2.4)], s);
                        }
                        Some(false) => {
                            p.rect_stroke(bx, CornerRadius::same(3), Stroke::new(1.2, t.text_dim), egui::StrokeKind::Inside);
                        }
                        // A command: its small picture, if it has one.
                        None => {
                            if let Some(ic) = m.icon {
                                let ir = Rect::from_center_size(dot + Vec2::new(1.0, 0.0), Vec2::splat(20.0));
                                let (ink, acc) = if m.enabled { (t.text, t.accent_fg) } else { (with_alpha(t.text_dim, 150), with_alpha(t.text_dim, 150)) };
                                // Drawn a little smaller than a big button's picture.
                                let p2 = p.clone().with_clip_rect(r.expand(2.0));
                                crate::ui_parts::draw_icon_with(&p2, ir, ic, ink, acc, false);
                            }
                        }
                    }
                    p.text(Pos2::new(r.left() + 22.0, r.center().y), egui::Align2::LEFT_CENTER, m.label, font.clone(), col);
                    let role = if m.radio { egui::Role::RadioButton } else { egui::Role::CheckBox };
                    if let Some(checked) = m.state {
                        resp.widget_info(|| egui::WidgetInfo::selected(role, m.enabled, checked, m.label));
                    } else {
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, m.enabled, m.label));
                    }
                    if resp.has_focus() {
                        p.rect_stroke(r, 4, Stroke::new(1.5, t.accent_fg), egui::StrokeKind::Inside);
                    }
                    let icon = m.icon.unwrap_or(if m.state.is_some() { Icon::Preferences } else { Icon::Info });
                    let resp = crate::ui_parts::command_help(resp, icon, m.label, &m.tip, m.enabled);
                    if resp.clicked() {
                        hit = Some(c * 3 + k);
                    }
                }
            }
        }
    }
    hit
}

/// A big ribbon button that opens a menu (caret beside the icon).
pub fn dropdown(ui: &mut egui::Ui, icon: Icon, label: &str, enabled: bool, help: impl AsRef<str>) -> egui::Response {
    let r = ribbon_button(ui, icon, label, false, enabled, help);
    let c = Pos2::new(r.rect.right() - 7.0, r.rect.top() + 18.0);
    crate::ui_parts::ribbon_caret(ui, &r, c, enabled);
    r
}

/// UX7: these optional menus list future commands. State availability
/// once and keep labels legible, even on the longest shape list.
pub fn soon_menu(r: &egui::Response, title: &str, items: &[&str]) {
    crate::design::command_menu(r, |ui| {
        ui.set_width(256.0);
        ui.horizontal(|ui| {
            ui.label(crate::design::heading(ui, title, 13.5));
            crate::design::badge(ui, crate::design::Tone::Neutral, "Planned");
        });
        ui.horizontal(|ui| {
            ui.label(crate::design::caption(ui, "Not available yet."));
            // There is no selectable command in this menu. Keep a real
            // keyboard target here so Tab does not go behind the list.
            if ui.button("Close list").on_hover_text("Close this list · Esc").clicked() { ui.close(); }
        });
        ui.separator();
        let height = (ui.ctx().content_rect().height() - 228.0).max(115.0);
        egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            ui.spacing_mut().item_spacing.y = 2.0;
            for name in items {
                ui.add_enabled(false, egui::Button::new(*name).frame(false));
            }
        });
    });
}

/// Problems found by "Verify Part": outline closed and simple, holes inside
/// the outline, holes apart from each other, texts on the part.
pub fn verify_part(part: &Part) -> Vec<String> {
    let mut out = cut_problems(part);
    let (w, h) = part.bbox();
    for t in &part.texts {
        if t.strokes(&t.text).iter().flatten().any(|q| q[0] < -1e-6 || q[1] < -1e-6 || q[0] > w + 1e-6 || q[1] > h + 1e-6) {
            out.push(format!("text '{}' sticks out of the part", t.text));
        }
    }
    out
}

/// Whether a closed contour crosses or touches itself away from its corners.
/// Edges are swept by x, so a long outline is checked in step with its size.
/// A crossing that closes off a loop of under GLITCH_AREA doesn't count
/// (VP1): a glitch in the drawing narrower than any kerf, which the beam
/// cuts away and the original's posts write as drawn.
pub(crate) fn crosses_itself(poly: &[P]) -> bool {
    let n = poly.len();
    let mut segs: Vec<(f64, f64, usize)> = (0..n).map(|i| (poly[i][0].min(poly[(i + 1) % n][0]), poly[i][0].max(poly[(i + 1) % n][0]), i)).collect();
    segs.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (k, &(_, x1, i)) in segs.iter().enumerate() {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        for &(x0j, _, j) in &segs[k + 1..] {
            if x0j > x1 + 1e-9 {
                break;
            }
            // Neighbouring edges share a corner.
            if j == (i + 1) % n || i == (j + 1) % n {
                continue;
            }
            let (c, d) = (poly[j], poly[(j + 1) % n]);
            if a[1].max(b[1]) < c[1].min(d[1]) - 1e-9 || c[1].max(d[1]) < a[1].min(b[1]) - 1e-9 {
                continue;
            }
            if nest::seg_seg_dist(a, b, c, d) < 1e-9 && !glitch_loop(poly, i, j) {
                return true;
            }
        }
    }
    false
}

/// How close a hole may come to the outline (mm) before it counts as
/// touching it.
const HOLE_EDGE_GAP: f64 = 1e-6;

/// For each hole: is it not wholly inside the outline (a point of it outside,
/// or an edge of it touching or crossing the outline)? (JOB-41, VP1)
fn holes_outside(outline: &[P], holes: &[Vec<P>]) -> Vec<bool> {
    let one_by_one = |h: &Vec<P>| !h.iter().all(|&q| nest::point_in_poly(outline, q)) || nest::contours_within(h, outline, HOLE_EDGE_GAP);
    if outline.iter().any(|q| !(q[0].is_finite() && q[1].is_finite())) {
        return holes.iter().map(one_by_one).collect();
    }
    let edges = nest::EdgeIndex::new(outline, HOLE_EDGE_GAP);
    holes
        .iter()
        .map(|h| {
            if h.iter().any(|q| !(q[0].is_finite() && q[1].is_finite())) {
                return one_by_one(h);
            }
            !h.iter().all(|&q| edges.holds(q)) || edges.near(h)
        })
        .collect()
}

/// The largest loop a self-crossing may close off and still be cut as drawn
/// (mm², VP1): a fifth of a 0.5 mm square.
const GLITCH_AREA: f64 = 0.05;

/// Whether edges `i` and `j` of a closed contour, crossing or touching,
/// close off a loop of under GLITCH_AREA on one side of the crossing.
fn glitch_loop(poly: &[P], i: usize, j: usize) -> bool {
    let n = poly.len();
    let (lo, hi) = (i.min(j), i.max(j));
    let (a, b, c, d) = (poly[lo], poly[(lo + 1) % n], poly[hi], poly[(hi + 1) % n]);
    // Where they cross; where they only touch, near enough the first's end.
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    let x = if den.abs() < 1e-12 {
        b
    } else {
        let t = ((c[0] - a[0]) * s[1] - (c[1] - a[1]) * s[0]) / den;
        [a[0] + t * r[0], a[1] + t * r[1]]
    };
    // The loop between them, and what is left: the two add up to the whole.
    let mut l = vec![x];
    l.extend_from_slice(&poly[lo + 1..=hi]);
    let (part, all) = (crate::dxf::signed_area(&l), crate::dxf::signed_area(poly));
    part.abs().min((all - part).abs()) < GLITCH_AREA
}

/// The part's geometry problems that would cut it wrong (JOB-41, VP1): an
/// outline that isn't closed or crosses itself, a hole that isn't wholly
/// inside the outline, holes that overlap. Export stops on these.
pub fn cut_problems(part: &Part) -> Vec<String> {
    let g = part.geometry();
    let mut out = vec![];
    if g.outline.len() < 3 {
        out.push("the outside contour is not closed".into());
        return out;
    }
    if crosses_itself(&g.outline) {
        out.push("the outside contour crosses itself".into());
    }
    // Holes are named by their contour numbers, as part-info lists them (CS1).
    let order = crate::dxf::cut_order(&crate::engine::contours::list(part));
    let no = |k: usize| order.get(k).map_or(k, |n| *n) + 1;
    let boxes: Vec<[f64; 4]> = g.holes.iter().map(|h| nest::bbox_of(h)).collect();
    let outside = holes_outside(&g.outline, &g.holes);
    for (k, h) in g.holes.iter().enumerate() {
        if outside[k] {
            out.push(format!("hole {} is not inside the outside contour", no(k)));
        }
        for (j, h2) in g.holes.iter().enumerate().skip(k + 1) {
            let (a, b) = (boxes[k], boxes[j]);
            if a[2] < b[0] - 1e-6 || b[2] < a[0] - 1e-6 || a[3] < b[1] - 1e-6 || b[3] < a[1] - 1e-6 {
                continue;
            }
            if nest::contours_within(h, h2, 1e-6) || nest::point_in_poly(h2, h[0]) || nest::point_in_poly(h, h2[0]) {
                out.push(format!("holes {} and {} overlap", no(k), no(j)));
            }
        }
    }
    out
}

/// Pierce points off the sheet (MAC-46, VP2): a lead-in that starts outside
/// the sheet's edges (a lead longer than the margin), or a lead path that
/// leaves it. (contour number from 1, placed part index, the point.)
pub fn pierces_off_sheet(plan: &cnc::SheetPlan, w: f64, h: f64) -> Vec<(usize, usize, P)> {
    let off = |q: &P| off_sheet(q, w, h);
    plan.contours
        .iter()
        .enumerate()
        .filter(|(_, c)| c.punch.is_none())
        .filter_map(|(k, c)| std::iter::once(&c.lead_in).chain(&c.lead_path).find(|q| off(q)).map(|q| (k + 1, c.part_no.saturating_sub(1), *q)))
        .collect()
}

/// VP2: a contour's lead-out, or a lead of one of its micro-joints, that
/// leaves the sheet: (contour from 1, placed part index, which, the point).
pub fn leads_off_sheet(plan: &cnc::SheetPlan, w: f64, h: f64) -> Vec<(usize, usize, &'static str, P)> {
    let off = |q: &&P| off_sheet(q, w, h);
    let mut out = vec![];
    for (k, c) in plan.contours.iter().enumerate().filter(|(_, c)| c.punch.is_none()) {
        let joint = c.joint_leads.iter().flat_map(|(o, i)| o.iter().chain(i)).find(off);
        for (what, q) in [("lead-out", c.lead_out_path.iter().find(off)), ("micro-joint lead", joint)] {
            out.extend(q.map(|q| (k + 1, c.part_no.saturating_sub(1), what, *q)));
        }
    }
    out
}

/// More than 0.01 mm outside the sheet's edges (VP2).
fn off_sheet(q: &P, w: f64, h: f64) -> bool {
    const TOL: f64 = 0.01;
    q[0] < -TOL || q[1] < -TOL || q[0] > w + TOL || q[1] > h + TOL
}

/// Problems found by "Verify the Machining": every contour pierced in its
/// scrap (outside the outline, inside a hole), holes cut before the outside, and
/// parts sitting in a hole cut before that hole (CO2).
pub fn verify_machining(plan: &cnc::SheetPlan) -> Vec<String> {
    let mut out = vec![];
    // Parts whose outside is already cut (holes are checked per part, so a
    // sheet with many parts isn't flagged for the next part's holes).
    let mut outer_done = std::collections::HashSet::new();
    for (k, c) in plan.contours.iter().enumerate() {
        let inside = nest::point_in_poly(&c.points, c.lead_in);
        let on = nest::contours_within(&[c.lead_in], &c.points, 1e-6);
        if c.inner && !inside && !on {
            out.push(format!("contour {} (a hole) is pierced outside the hole", k + 1));
        }
        if !c.inner && inside {
            out.push(format!("contour {} (the outside) is pierced on the part", k + 1));
        }
        if c.inner && outer_done.contains(&c.part_no) {
            out.push(format!("contour {} (a hole) is cut after the outside — the part may drop first", k + 1));
        }
        if !c.inner {
            outer_done.insert(c.part_no);
        }
    }
    // CO2: a part cut after a hole it sits in drops with the hole's scrap.
    for (k, c) in plan.contours.iter().enumerate().filter(|(_, c)| c.inner) {
        let bb = nest::bbox_of(&c.points);
        let mut late: Vec<usize> = vec![];
        for o in &plan.contours[k + 1..] {
            let Some(&q) = o.points.first() else { continue };
            if o.part_no != c.part_no && !late.contains(&o.part_no) && q[0] >= bb[0] && q[0] <= bb[2] && q[1] >= bb[1] && q[1] <= bb[3] && nest::point_in_poly(&c.points, q) {
                late.push(o.part_no);
            }
        }
        if !late.is_empty() {
            let list = late.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", ");
            out.push(format!("contour {} (a hole of part {}) is cut before the part(s) sitting in it ({list}) — they may drop first", k + 1, c.part_no));
        }
    }
    // HD11: a shredded cutout left whole because parts sit in it.
    for (part, ci, held) in &plan.shred_held {
        let list = held.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", ");
        let which = match plan.contours.iter().position(|c| c.part_no == *part && c.inner && c.contour == *ci) {
            Some(k) => format!("contour {} (a cutout of part {part})", k + 1),
            None => format!("a cutout of part {part}"),
        };
        out.push(format!("{which} is set to shred but holds part(s) {list}, so it is cut whole (its shred lines would cut them) — nest them elsewhere to shred it"));
    }
    // KC18 (our check): what system compensation can't cut.
    for (part, inner, what) in &plan.kerf_issues {
        out.push(format!("part {part}: {} {what}", if *inner { "a hole —" } else { "the outside —" }));
    }
    out
}

/// Decimals shown by the original's "Distance and Angle" box (its four
/// read-only fields are created with precision 2, rule DR7).
pub const MEASURE_DECIMALS: usize = 2;

/// The part as the Drawing module shows it: each contour in its state or
/// cut quality's colour (CS7; Leave out ones too with `left_out`, while the
/// cut technology panel is open), cut contours yellow until `machined`
/// (CS8), marking texts in green, notes thin and grey.
pub fn paint_drawing_part(painter: &egui::Painter, part: &Part, mt: &crate::ct1::MachineTech, map: &crate::view::Map, texts: bool, left_out: bool, machined: bool) {
    crate::cutpanel::paint_contour_colours(painter, part, mt, map, 1.4, left_out, (!machined).then(|| rgb(C_CUT)));
    if !texts {
        return;
    }
    for t in &part.texts {
        let s = match t.kind {
            TextKind::Mark | TextKind::Special => Stroke::new(1.3, rgb(C_MARK)),
            TextKind::Note => Stroke::new(1.0, Color32::from_gray(150)),
        };
        for line in t.strokes(&t.text) {
            map.line(painter, &line, false, s);
        }
    }
}

impl App {
    /// The ribbon while a part is open: the Drawing module's own tabs.
    pub fn ribbon_drawing(&mut self, ui: &mut egui::Ui) {
        match self.tab {
            Tab::Technology => self.ribbon_part_tech(ui),
            Tab::Machining => self.ribbon_draw_machining(ui),
            Tab::View => self.ribbon_draw_view(ui),
            Tab::Simulation => self.ribbon_draw_sim(ui),
            Tab::Notes => self.ribbon_draw_notes(ui),
            Tab::Utilities => self.ribbon_draw_utilities(ui),
            _ => self.ribbon_draw_home(ui),
        }
    }

    fn ribbon_draw_home(&mut self, ui: &mut egui::Ui) {
        let many = self.open_set.len() > 1;
        ribbon_group(ui, "Parts", |ui| {
            if ribbon_button(ui, Icon::Prev, "Back to\nnesting", false, true, "Return to the sheet layout for this job.").clicked() {
                self.screen = Screen::Nesting;
                self.tab = Tab::Home;
            }
            if ribbon_button(ui, Icon::Prev, "Previous\npart", false, many, "Open the previous part in this drawing set.").clicked() {
                self.open_part_step(-1);
            }
            if ribbon_button(ui, Icon::Next, "Next\npart", false, many, "Open the next part in this drawing set.").clicked() {
                self.open_part_step(1);
            }
        });
        self.grain_group(ui);
        ribbon_group(ui, "Draw", |ui| {
            let r = dropdown(ui, Icon::Points, "Points", true, format!("Access to points — snap: {}", self.dv.meas.snap.label()));
            crate::design::command_menu(&r, |ui| {
                self.dv.meas.snap_menu(ui);
                let more: &[&str] = if self.dv.show_unbuilt { &["Center point contour", "Intersection point", "Double intersection", "Tangent point", "Projected point"] } else { &[] };
                if !more.is_empty() {
                    ui.separator();
                }
                for &name in more {
                    ui.add_enabled(false, egui::Button::new(name).frame(false)).on_disabled_hover_text(soon(name));
                }
            });
            if !self.dv.show_unbuilt {
                return;
            }
            let r = dropdown(ui, Icon::Shapes, "Shapes", true, "See the planned shapes commands. These tools are not available yet.");
            soon_menu(&r, "Draw", &["2D points", "Line segments", "Lines", "Continuous line/arc", "Arc segments", "Full circles", "Squares", "Rectangles", "Modified rectangles", "Polygons", "Obround slots", "Radial slots", "Ovals", "Ellipses", "Pulleys"]);
            ribbon_button(ui, Icon::Remove, "Delete\ngeometry", false, false, soon("Delete Geometry"));
        });
        self.modify_group(ui);
        self.edit_geometry_group(ui);
        // Kept apart by kind: a check (a command), what is shown (on/off), and
        // the measuring tools (one at a time).
        ribbon_group(ui, "Check", |ui| {
            if ribbon_button(ui, Icon::CheckDrawing, "Check\ngeometry", false, true, "Check the drawing itself: its contours (closed, not crossing) and texts. To check the machining (lead-ins, pierces, cut order), use Machining → Verify machining.").clicked() {
                self.verify_part_now();
            }
        });
        ribbon_group(ui, "Show", |ui| {
            let items = [
                toggle("Time and cost", self.dv.info, "Show the cut length, pierces and time"),
                toggle("View geometry", self.dv.vertices, "Show every element's points and direction"),
            ];
            match minis(ui, &items) {
                Some(0) => self.dv.info = !self.dv.info,
                Some(1) => self.dv.vertices = !self.dv.vertices,
                _ => {}
            }
        });
        self.measure_group(ui, false);
        if self.dv.show_unbuilt {
            ribbon_group(ui, "Macros", |ui| {
                let r = dropdown(ui, Icon::Program, "Macros", true, "See the planned macros commands. These tools are not available yet.");
                soon_menu(&r, "Macros", &["Macros", "Record a macro"]);
            });
            // "Coming soon" sits with the other unavailable commands, not in
            // the everyday ribbon (Settings → General shows them).
            self.missing_group(ui);
        }
    }

    /// Modify → Break elements (BE1–BE8): the tools that cut the part's own
    /// lines back, split them, join them at a corner or cut a bridge. One
    /// tool at a time; clicking the lit one, or Esc, puts it down.
    fn modify_group(&mut self, ui: &mut egui::Ui) {
        let mut chose = None;
        let cur = self.dv.modify;
        let unit = self.unit();
        ribbon_group(ui, "Fix lines", |ui| {
            // The labels are written out (the agent-parity check reads them);
            // a test keeps them the same as Modify::label.
            crate::theme::small_column(ui, |ui| {
                if ribbon_small(ui, Icon::Trim, "Trim overhang", cur == Some(Modify::Cut1), true, Modify::Cut1.help()).clicked() {
                    chose = Some(Modify::Cut1);
                }
                if ribbon_small(ui, Icon::TrimMany, "Trim several", cur == Some(Modify::CutSeveral), true, Modify::CutSeveral.help()).clicked() {
                    chose = Some(Modify::CutSeveral);
                }
                if ribbon_small(ui, Icon::BreakAt, "Split at point", cur == Some(Modify::Break), true, Modify::Break.help()).clicked() {
                    chose = Some(Modify::Break);
                }
            });
            crate::theme::small_column(ui, |ui| {
                if ribbon_small(ui, Icon::Corner, "Make corner", cur == Some(Modify::Join), true, Modify::Join.help()).clicked() {
                    chose = Some(Modify::Join);
                }
                if ribbon_small(ui, Icon::Bridge, "Add bridge", cur == Some(Modify::Bridge), true, Modify::Bridge.help()).clicked() {
                    chose = Some(Modify::Bridge);
                }
                crate::widgets::hrow(ui, RichText::new("Width").size(12.0).color(th().text_dim), |ui| crate::units::drag_len_in(ui, &mut self.dv.bridge_width, unit, 0.1, 1000.0).on_hover_text("The bridge's width (Add bridge keeps it for the next one)"));
            });
        });
        if let Some(m) = chose {
            self.set_modify(if cur == Some(m) { None } else { Some(m) });
        }
    }

    /// Pick up a Break elements tool (or put it down with `None`): the other
    /// pointer tools (measuring, zoom window, placing a text, painting
    /// contours, picking the cut order) stop, and the Part view says what to
    /// click (BE1).
    pub fn set_modify(&mut self, m: Option<Modify>) {
        self.dv.modify = m;
        self.dv.forget_modify_clicks();
        self.dv.modify_base_kept = false;
        if let Some(m) = m {
            self.dv.meas.stop();
            self.dv.zoom_window = false;
            self.placing_text = false;
            self.cut_panel.row = None;
            if self.order_pick.on.is_some() {
                self.order_pick_end();
            }
            self.status = format!("{}: {} Esc stops.", m.label(), m.prompt(0));
        } else {
            self.status.clear();
        }
    }

    /// Esc or right-click with a Break elements tool in hand (BE1): the
    /// clicks so far go and the tool stays; with none, the tool is put down.
    pub fn modify_back(&mut self) {
        let Some(m) = self.dv.modify else { return };
        if self.dv.modify_picks.is_empty() {
            self.set_modify(None);
        } else {
            self.dv.modify_picks.clear();
            self.dv.modify_base_kept = false;
            self.dv.modify_note = None;
            self.status = format!("{}: {}", m.label(), m.prompt(0));
        }
    }

    /// A click on the part with a Break elements tool in hand: it is noted
    /// (as the point on the element it picked), and once the tool has its
    /// clicks the part is changed (one undo step). A refused last click is
    /// taken back, so the clicks before it stay (BE1).
    pub fn modify_click(&mut self, at: P, tol: f64) {
        let (Some(m), Some(i)) = (self.dv.modify, self.shown_part()) else { return };
        use crate::engine::breakelems as be;
        self.dv.modify_part = Some((i, self.parts.len()));
        let picks = self.dv.modify_picks.clone();
        let Some(hit) = be::element_at(&self.parts[i], at, tol, &picks) else {
            self.dv.modify_note = Some(ModifyNote { text: "No line there: click right on a line of the part.".into(), ok: false, spot: Some(at) });
            self.status = format!("No line there. {}", m.prompt(picks.len()));
            return;
        };
        let Some((edit, swapped)) = m.edit_either_way(&self.parts[i], &picks, hit.at, self.dv.bridge_width, tol, self.dv.modify_base_kept) else {
            self.dv.modify_picks.push(hit.at);
            self.dv.modify_base_kept = false;
            self.dv.modify_note = None;
            self.status = format!("{}: {}", m.label(), m.prompt(self.dv.modify_picks.len()));
            return;
        };
        // Where Break puts its element end (beside a point of an arc).
        let marks = be::preview(&self.parts[i], &edit, tol).map(|v| v.marks).unwrap_or_default();
        let mut parts = self.parts.clone();
        let mut sheets = self.result.sheets.clone();
        let mut manual = self.manual_cuts.clone();
        match be::apply(&mut parts, &mut sheets, &mut manual, i, &edit, tol, true) {
            Ok(e) => {
                self.checkpoint();
                self.parts = parts;
                self.result.sheets = sheets;
                self.manual_cuts = manual;
                self.stale |= e.nested;
                self.refresh();
                // Cut several keeps its base for the next piece (the second
                // click's line when the two were taken the other way round);
                // the others start over.
                if m == Modify::CutSeveral {
                    self.dv.modify_picks = vec![if swapped { hit.at } else { picks[0] }];
                    self.dv.modify_base_kept = true;
                } else {
                    self.dv.modify_picks.clear();
                }
                self.dv.modify_marks.extend(marks);
                let first = if swapped { "Took the second line as the one to stop at. " } else { "" };
                self.dv.modify_note = Some(ModifyNote { text: format!("{first}{} Ctrl+Z undoes it.", e.short), ok: true, spot: None });
                self.status = e.message;
            }
            Err(e) => {
                self.dv.modify_note = Some(ModifyNote { text: format!("Nothing changed: {e}"), ok: false, spot: Some(hit.at) });
                self.status = format!("{e} {}", m.prompt(self.dv.modify_picks.len()));
            }
        }
    }

    /// Ribbon group with the "What's still missing" button.
    fn missing_group(&mut self, ui: &mut egui::Ui) {
        ribbon_group(ui, "Help", |ui| {
            let n: usize = MISSING.iter().map(|g| g.2.len()).sum();
            if ribbon_button(ui, Icon::Missing, "Coming\nsoon", self.dv.show_missing, true,
                format!("{n} drawing commands that aren't available yet — see the list"))
                .clicked()
            {
                self.dv.show_missing = !self.dv.show_missing;
            }
        });
    }

    /// Window listing what the original's Drawing module has and this rebuild
    /// doesn't yet, tab by tab, with what is already built.
    pub fn missing_window(&mut self, ctx: &egui::Context) {
        if !self.dv.show_missing {
            return;
        }
        let mut open = !crate::design::escape(ctx, "drawing_missing");
        let total: usize = MISSING.iter().map(|g| g.2.len()).sum();
        use crate::design;
        design::window(ctx, "drawing_missing", "Drawing commands coming soon", [648.0, 640.0], [380.0, 245.0])
            .open(&mut open)
            .show(ctx, |ui| {
                design::window_body(ui);
                design::inset(ui, "Ribbon visibility", |ui| {
                    ui.checkbox(&mut self.dv.show_unbuilt, "Show unavailable drawing commands on the ribbon");
                    ui.label(design::secondary(format!("{total} commands are still in development. These appear disabled when shown.")));
                });
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let mut last_tab = "";
                    for (tab, _, _) in MISSING {
                        if *tab == last_tab { continue; }
                        last_tab = tab;
                        let built = BUILT.iter().find(|b| b.0 == *tab).map_or("", |b| b.1);
                        let n: usize = MISSING.iter().filter(|g| g.0 == *tab).map(|g| g.2.len()).sum();
                        design::section(ui, &format!("{tab}  ·  {n} planned"), "", |ui| {
                            if !built.is_empty() {
                                design::message(ui, design::Tone::Good, &format!("Available now · {built}"));
                            }
                            for (_, group, items) in MISSING.iter().filter(|g| g.0 == *tab) {
                                ui.label(design::caption(ui, *group));
                                ui.label(items.join(" · "));
                            }
                        });
                    }
                });
            });
        if !open {
            self.dv.show_missing = false;
        }
    }

    /// Status line: how many contours of the shown part are standard shapes.
    pub fn report_std_shapes(&mut self) {
        let Some(i) = self.shown_part() else { return };
        let g = self.parts[i].geometry();
        let all: Vec<&Vec<P>> = g.holes.iter().chain(std::iter::once(&g.outline)).collect();
        let found: Vec<String> = all.iter().filter_map(|c| crate::machine::recognise(c)).map(|s| s.label()).collect();
        self.status = if found.is_empty() {
            format!("No standard shapes among the {} contour(s).", all.len())
        } else {
            format!("{} of {} contour(s) are standard shapes: {}.", found.len(), all.len(), found.join(", "))
        };
    }

    pub fn verify_part_now(&mut self) {
        let Some(i) = self.shown_part() else { return };
        let mut probs = verify_part(&self.parts[i]);
        // CQ10: contours cut through at the quality the machine etches at.
        probs.extend(crate::engine::contours::cut_at_marking(&self.parts[i], &crate::ct1::for_spec(&self.spec), crate::engine::contours::marking_quality(&self.cfg.machine())));
        let g = self.parts[i].geometry();
        let summary = [
            crate::design::count(g.holes.len() + 1, "contour"),
            crate::design::count(nest::elements_of(&g).len(), "element"),
            crate::design::count(self.parts[i].texts.len(), "text label"),
        ].join(", ");
        self.show_check(i, "Verify part", "Verify Part", probs, summary);
    }

    /// A check's answer on part `i`: its window (`title`) lists the problems,
    /// or says there are none and what was checked (`ok`); the status line
    /// says the same after the check's `name`.
    fn show_check(&mut self, i: usize, title: &str, name: &str, probs: Vec<String>, ok: String) {
        self.dv.check = Some((i, title.into(), probs.is_empty(), if probs.is_empty() { vec![format!("No problems — {ok}.")] } else { probs.clone() }));
        self.status = if probs.is_empty() {
            format!("{name}: OK — {ok}.")
        } else {
            format!("{name}: {}.", probs.join("; "))
        };
    }

    fn ribbon_draw_machining(&mut self, ui: &mut egui::Ui) {
        ribbon_group(ui, "Machining", |ui| {
            if ribbon_button_ex(ui, Icon::Toolpath, "Machine\npart", self.dv.machining, true, true,
                "Machine the part automatically: pierces and leads, and every contour in the automatic order (a cut order set by hand is cleared; Ctrl+Z brings it back)")
                .clicked()
            {
                self.machine_part();
            }
            if ribbon_button(ui, Icon::Remove, "Clear\nmachining", false, self.dv.machining, "Hide the calculated cuts for this part.").clicked() {
                self.dv.machining = false;
                self.dv.sim = None;
                self.order_pick.on = None;
                self.status = "Machining deleted — Automatic machines the part again.".into();
            }
        });
        ribbon_group(ui, "Machine", |ui| {
            if self.machine_picker(ui) {
                self.refresh();
            }
        });
        ribbon_group(ui, "Standard shapes", |ui| {
            if ribbon_button(ui, Icon::Shapes, "Recognise\nshapes", self.dv.std_shapes, true,
                "Label each contour that is a standard shape (circle, rectangle, obround slot) — what a punch tool or cycle can do in one go")
                .clicked()
            {
                self.dv.std_shapes = !self.dv.std_shapes;
                if self.dv.std_shapes {
                    self.report_std_shapes();
                }
            }
        });
        ribbon_group(ui, "Contours", |ui| {
            let r = dropdown(ui, Icon::Contours, "Contours", true, "The part's cut order: set it by hand, or cut the contours in the automatic order");
            // The items, with their hover cards (CO11). `live` is the real
            // menu; screenshots show a copy that stays open (--order-menu).
            let m = self.contours_menu();
            let menu = |ui: &mut egui::Ui, live: bool| -> Option<ContoursItem> {
                use crate::orderpick::ContoursItem as C;
                let mut pick = None;
                let why = m.why_not.as_deref();
                let w = 270.0;
                ui.label(RichText::new("Contours").strong().color(th().text_strong));
                // An item's hover card shown for a screenshot (--order-card).
                let card = |ui: &egui::Ui, r: &egui::Response, it: C| {
                    if !live && m.demo_card == Some(it) {
                        let (title, icon, sentence) = it.card();
                        egui::Area::new(egui::Id::unique("demo_contours_card")).order(egui::Order::Tooltip).fixed_pos(r.rect.right_top() + Vec2::new(8.0, 0.0)).show(ui.ctx(), |ui| {
                            egui::Frame::popup(ui.style()).show(ui, |ui| crate::ui_parts::command_card(ui, icon, title, sentence, why.filter(|_| it.sets_order())));
                        });
                    }
                };
                // Its sentence, and why it can't be used on this part.
                let says = |it: C| (it.card().2, why.filter(|_| it.sets_order()));
                let (s, n) = says(C::Manual);
                let r = menu_item(ui, Icon::PickOrder, "Manual Contours", s, n, w, false);
                card(ui, &r, C::Manual);
                pick = pick.or(r.clicked().then_some(C::Manual));
                let (s, n) = says(C::Automatic);
                let r = menu_item(ui, Icon::Toolpath, "Automatic Contours", s, n, w, false);
                card(ui, &r, C::Automatic);
                pick = pick.or(r.clicked().then_some(C::Automatic));
                let (s, n) = says(C::Parts);
                let r = menu_item(ui, Icon::Contours, "Parts", s, n, w, false);
                card(ui, &r, C::Parts);
                pick = pick.or(r.clicked().then_some(C::Parts));
                if m.show_unbuilt {
                    ui.add_enabled(false, egui::Button::new("All Drill Cycles").frame(false)).on_disabled_hover_text(soon("All Drill Cycles"));
                }
                let (s, n) = says(C::AllMarks);
                let r = menu_item(ui, Icon::OrderMarks, "All Marks", s, n, w, false);
                card(ui, &r, C::AllMarks);
                pick = pick.or(r.clicked().then_some(C::AllMarks));
                let (s, n) = says(C::AllCut);
                let r = menu_item(ui, Icon::OrderCut, "All Cut", s, n, w, false);
                card(ui, &r, C::AllCut);
                pick = pick.or(r.clicked().then_some(C::AllCut));
                // The item opens the machine's qualities; a quality in it adds.
                let quality = C::Quality(crate::nest::CutQuality::FALLBACK);
                let (s, n) = says(quality);
                let r = menu_item(ui, Icon::OrderQuality, "All Contours of one Quality", s, n, w, true);
                card(ui, &r, quality);
                if !live && m.demo_quality {
                    egui::Area::new(egui::Id::unique("demo_contours_quality")).order(egui::Order::Foreground).fixed_pos(r.rect.right_top() + Vec2::new(6.0, -6.0)).show(ui.ctx(), |ui| {
                        egui::Frame::menu(ui.style()).show(ui, |ui| crate::orderpick::quality_list(ui, &m));
                    });
                } else if live && n.is_none() {
                    let q = egui::containers::menu::SubMenu::new().show(ui, &r, |ui| crate::orderpick::quality_list(ui, &m)).and_then(|ir| ir.inner);
                    pick = pick.or(q.map(C::Quality));
                }
                if m.show_unbuilt {
                    for name in ["Automatic Cycles", "Flying cut in holes", "Semi-automatic hole destruction", "Hatch pattern machining"] {
                        ui.add_enabled(false, egui::Button::new(name).frame(false)).on_disabled_hover_text(soon(name));
                    }
                }
                pick
            };
            let mut pick = crate::design::command_menu(&r, |ui| menu(ui, true)).and_then(|ir| ir.inner);
            if self.order_pick.demo_menu {
                egui::Area::new(egui::Id::unique("demo_contours_menu")).order(egui::Order::Foreground).fixed_pos(r.rect.left_bottom() + Vec2::new(0.0, 4.0)).show(ui.ctx(), |ui| {
                    egui::Frame::menu(ui.style()).show(ui, |ui| pick = pick.or(menu(ui, false)));
                });
            }
            if let Some(it) = pick {
                self.contours_item(it);
            }
            if !self.dv.show_unbuilt {
                return;
            }
            let r = dropdown(ui, Icon::Loop, "Cycles", true, "See the planned cycles commands. These tools are not available yet.");
            soon_menu(&r, "Cycles", &["Simple cycle", "Circular cycle", "Linear cycle", "Grid cycle", "Irregular cycle", "Milling pockets", "Milling nibblings"]);
        });
        ribbon_group(ui, "Compensation", |ui| {
            let r = dropdown(ui, Icon::Kerf, "Kerf", true, crate::kerf::status_line(&self.spec));
            crate::design::popup(&r, egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside), |ui| self.kerf_menu(ui));
        });
        if self.dv.show_unbuilt {
        ribbon_group(ui, "Settings", |ui| {
            let r = dropdown(ui, Icon::Gear, "Options", true, "See the planned options commands. These tools are not available yet.");
            soon_menu(&r, "Options", &["Optimize", "Speed rates", "Postprocessor words", "Contour attributes"]);
            let r = dropdown(ui, Icon::Export, "Extraction", true, "See the planned extraction commands. These tools are not available yet.");
            soon_menu(&r, "Component Extraction", &["Automatic", "Manual stop", "Manual trap", "Manual lift", "Semiautomatic stop / trap / lift", "Assign extractions", "Assign boxes"]);
        });
        }
        // The same "Check" group as on the sheet's Machining tab.
        ribbon_group(ui, "Check", |ui| {
            if ribbon_button(ui, Icon::Verify, "Verify\nmachining", false, self.dv.machining, "Check pierces are in the scrap and holes are cut first").clicked() {
                self.verify_machining_now();
            }
            self.dv.info ^= ribbon_button(ui, Icon::Info, "Current\nstatus", self.dv.info, true, "Show the machining summary on the drawing").clicked();
        });
        // The part can be measured while machining it, too (DR7–DR11).
        self.measure_group(ui, true);
    }

    /// Machining → Compensation → Kerf: the job's control / system
    /// compensation (KC1), each defaulting to the machine file's.
    pub fn kerf_menu(&mut self, ui: &mut egui::Ui) {
        crate::design::menu_header(ui, "Kerf compensation");
        ui.set_max_width(360.0);
        ui.add(egui::Label::new(crate::design::secondary(crate::kerf::status_line(&self.spec))).wrap());
        ui.add_space(3.0);
        let mt = crate::ct1::for_spec(&self.spec);
        let mut control = self.spec.kerf.control.unwrap_or(mt.comp.control);
        let mut system = self.spec.kerf.system.unwrap_or(mt.comp.system);
        let mut changed = false;
        if ui.checkbox(&mut control, "CN compensation").on_hover_text("The program writes G41/G42 and the corrector number; the CNC offsets the drawn path by the radius in that corrector").changed() {
            self.spec.kerf.control = Some(control);
            changed = true;
        }
        if ui.checkbox(&mut system, "System compensation").on_hover_text("The program carries the path already offset by the cutter radius (no G41/G42): corners, leads, joints and the pierce move with it").changed() {
            self.spec.kerf.system = Some(system);
            changed = true;
        }
        if ui.add_enabled(self.spec.kerf != Default::default(), egui::Button::new("Use the machine's settings")).clicked() {
            self.spec.kerf = Default::default();
            changed = true;
        }
        if self.dv.show_unbuilt {
            ui.add_enabled(false, egui::Button::new("Modify compensation").frame(false)).on_disabled_hover_text(soon("Modify compensation (per contour)"));
        }
        if changed {
            self.refresh();
            self.status = format!("{}.", crate::kerf::status_line(&self.spec));
        }
    }

    /// The machine the job is cut on: one of the shop's machines from
    /// Settings → Machines & output, by name (MK1). Picking one makes it the
    /// machine Export CNC writes for and sets the job to what it does (laser,
    /// plasma, punch …). Returns true when the job's process changed.
    pub fn machine_combo(&mut self, ui: &mut egui::Ui, width: f32) -> bool {
        let cur = self.cfg.active_machine.min(self.cfg.machines.len().saturating_sub(1));
        let shown = self.cfg.machines.get(cur).map_or("—".to_string(), |m| m.name.clone());
        let mut pick = None;
        let mut setup = false;
        egui::ComboBox::from_id_salt(("machine", ui.scope_id())).width(width).selected_text(shown).show_choices(ui, |ui| {
            ui.set_min_width(220.0);
            for (k, m) in self.cfg.machines.iter().enumerate() {
                let text = format!("{}   ·  {}, {}", m.name, m.kind.process(), crate::settings_ui::output_name(m.output));
                if ui.selectable_label(k == cur, text).on_hover_text(m.kind.describe()).clicked() {
                    pick = Some(k);
                }
            }
            ui.separator();
            setup |= ui.button("Add or change machines…").on_hover_text("Settings → Machines & output: each machine's name, what it does and its program format").clicked();
        })
        .response
        .accessible_name("Job machine")
        .on_hover_text("The machine this job is cut on. Its process (laser, plasma, punch…) decides how parts are machined, and Export CNC writes its program format.");
        if setup {
            self.open_settings(crate::settings_ui::Section::Machines);
        }
        let Some(k) = pick else { return false };
        // The same machine again still puts the job back on its process.
        let kind = self.cfg.machines[k].kind;
        let changed = self.spec.machine != kind;
        self.cfg.active_machine = k;
        self.spec.machine = kind;
        let _ = self.cfg.save();
        self.status = format!("Machine: {} — {}; programs are written in its format.", self.cfg.machines[k].name, kind.describe().to_lowercase());
        changed
    }

    pub fn machine_picker(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.spacing_mut().interact_size.y = 21.0;
            ui.add_space(6.0);
            changed = self.machine_combo(ui, 150.0);
            let active = self.cfg.machines.get(self.cfg.active_machine).map(|m| (m.kind, m.output));
            let job = self.spec.machine;
            match active {
                // A job made for another kind of machine says so; picking the
                // machine again sets the job to it.
                Some((kind, _)) if kind != job => {
                    ui.label(RichText::new(format!("⚠ job set for {}", job.process().to_lowercase())).size(11.0).color(th().warn_fg))
                        .on_hover_text(format!("This job is machined as on a {} ({}). Pick the machine in the list to set the job to it.", job.process().to_lowercase(), job.describe().to_lowercase()));
                }
                Some((kind, out)) => {
                    ui.label(RichText::new(format!("{} · {}", kind.process(), crate::settings_ui::output_name(out))).size(11.0).color(th().text_dim)).on_hover_text(kind.describe());
                }
                None => {}
            }
        });
        changed
    }

    pub fn verify_machining_now(&mut self) {
        let Some(i) = self.shown_part() else { return };
        let plan = cnc::plan_part(&self.parts, i, &self.spec);
        let ok = format!("{} checked, every pierce in scrap, holes before the outline", crate::design::count(plan.contours.len(), "contour"));
        self.show_check(i, "Verify machining", "Verify the Machining", verify_machining(&plan), ok);
    }

    fn ribbon_draw_view(&mut self, ui: &mut egui::Ui) {
        ribbon_group(ui, "Display", |ui| {
            let items = [
                toggle("Axis", self.dv.axes, "Red dashed axes through the drawing origin"),
                toggle("Classic colours", self.dv.lantek_colors, "The original's colours: black background, yellow contours, green marking"),
                toggle("Machining window", self.show_program, "The part's machine program"),
                toggle("Full screen", self.dv.full_screen, "Hide the side panels"),
                act("Restore panels", true, "Put the side panels back where they started").with_icon(Icon::Panels),
            ];
            let items: Vec<Mini> = if self.dv.show_unbuilt { items.into_iter().chain([act("3D view", false, &soon("3D view of the part"))]).collect() } else { items.into_iter().collect() };
            match minis(ui, &items) {
                Some(0) => self.dv.axes = !self.dv.axes,
                Some(1) => self.dv.lantek_colors = !self.dv.lantek_colors,
                Some(2) => self.show_program = !self.show_program,
                Some(3) => self.dv.full_screen = !self.dv.full_screen,
                Some(4) => {
                    self.dock.reset(Screen::Part);
                    self.dv.full_screen = false;
                }
                _ => {}
            }
            let many = self.open_set.len() > 1;
            let r = dropdown(ui, Icon::Next, "Parts", many, "Show parts: first, previous, next, last");
            crate::design::command_menu(&r, |ui| {
                let n = self.open_set.len();
                for (label, to) in [("First part", Some(0)), ("Previous part", None), ("Next part", None), ("Last part", Some(n.saturating_sub(1)))] {
                    if ui.button(label).clicked() {
                        match (label, to) {
                            (_, Some(k)) => self.show_open_part(k),
                            ("Previous part", _) => self.open_part_step(-1),
                            _ => self.open_part_step(1),
                        }
                    }
                }
            });
        });
        ribbon_group(ui, "Zoom", |ui| {
            if ribbon_button(ui, Icon::Fit, "Zoom\nall", false, true, "Fit the whole drawing and its cuts in the view.").clicked() {
                self.zoom_part(None);
            }
            let items = [
                toggle("Zoom window", self.dv.zoom_window, "Drag a box to zoom to it"),
                act("Zoom previous", !self.part_view_hist.is_empty(), "Back to the view before").with_icon(Icon::Undo),
                act("Zoom in", true, "Zoom in").with_icon(Icon::ZoomIn),
                act("Zoom out", true, "Zoom out").with_icon(Icon::ZoomOut),
            ];
            match minis(ui, &items) {
                Some(0) => {
                    self.dv.zoom_window = !self.dv.zoom_window;
                    self.dv.meas.stop();
                }
                Some(1) => self.previous_part_view(),
                Some(2) => self.zoom_part(Some(true)),
                Some(3) => self.zoom_part(Some(false)),
                _ => {}
            }
        });
    }

    fn ribbon_draw_sim(&mut self, ui: &mut egui::Ui) {
        // The part's program, played like the sheet's: the head moves along
        // each beam run (pierce, lead-in, contour, lead-out) in real time.
        let (ops, n) = self.part_sim_ops();
        let total: f64 = ops.iter().map(|o| o.secs).sum();
        let on = self.dv.machining && !ops.is_empty();
        let now = ui.input(|i| i.time);
        ribbon_group(ui, "Simulate", |ui| {
            let t = self.dv.sim.unwrap_or(0.0);
            if ribbon_button(ui, Icon::SkipStart, "Beginning", false, on, "Pause at the start of the program.").clicked() {
                self.dv.sim = Some(0.0);
                self.dv.sim_run = false;
                self.dv.sim_follow = true;
            }
            if ribbon_button(ui, Icon::StepBack, "Previous", false, on && t > 0.0, "Back to the previous pierce").clicked() {
                self.dv.sim = Some(crate::sheetsim::step_time(&ops, t, -1));
                self.dv.sim_run = false;
                self.dv.sim_follow = true;
            }
            if ribbon_button_ex(ui, if self.dv.sim_run { Icon::Pause } else { Icon::Play }, if self.dv.sim_run { "Pause" } else { "Run" }, self.dv.sim_run, on, true, if self.dv.sim_run { "Pause playback at this point." } else { "Play the cut sequence at the selected speed." }).clicked() {
                if self.dv.sim.is_none_or(|s| s >= total - 1e-6) {
                    self.dv.sim = Some(0.0);
                }
                self.dv.sim_run = !self.dv.sim_run;
                self.dv.sim_last = now;
            }
            if ribbon_button(ui, Icon::StepFwd, "Next", false, on && t < total - 1e-6, "On to the next pierce").clicked() {
                self.dv.sim = Some(crate::sheetsim::step_time(&ops, t, 1));
                self.dv.sim_run = false;
                self.dv.sim_follow = true;
            }
            if ribbon_button(ui, Icon::SkipEnd, "End", false, on, "Pause at the end of the program.").clicked() {
                self.dv.sim = Some(total);
                self.dv.sim_run = false;
                self.dv.sim_follow = true;
            }
            if ribbon_button(ui, Icon::Stop, "Stop", false, self.dv.sim.is_some(), "Stop the simulation and return to the drawing.").clicked() {
                self.dv.sim = None;
                self.dv.sim_run = false;
            }
            ui.vertical(|ui| {
                ui.add_space(10.0);
                let txt = match self.dv.sim {
                    Some(t) => format!("{} of {n} contours cut", crate::sheetsim::contours_done(&ops, n, t)),
                    None => format!("{n} contours"),
                };
                ui.label(RichText::new(txt).size(12.0).color(th().text_dim));
                if let Some(t) = self.dv.sim {
                    ui.label(RichText::new(format!("{t:.1} of {total:.1} s")).size(12.0).color(th().text_dim));
                }
            });
        });
        // Like the sheet's Speed group (× real time), with slow motion.
        ribbon_group(ui, "Speed", |ui| {
            ui.vertical(|ui| {
                ui.add_space(8.0);
                let label = |s: f64| if s < 1.0 { format!("{s}× real time") } else { format!("{s:.0}× real time") };
                let speed = egui::ComboBox::from_id_salt("part_sim_speed").width(110.0).selected_text(label(self.dv.sim_speed)).show_choices(ui, |ui| {
                    for s in PART_SIM_SPEEDS {
                        if ui.selectable_label((self.dv.sim_speed - s).abs() < 1e-9, label(s)).clicked() {
                            self.dv.sim_speed = s;
                        }
                    }
                }).response;
                let label = ui.label(RichText::new("Simulation speed").size(12.0).color(th().text_dim));
                speed.labelled_by(label.id);
            });
        });
        if !self.dv.show_unbuilt {
            return;
        }
        ribbon_group(ui, "More", |ui| {
            let r = dropdown(ui, Icon::Times, "Steps", true, "See the planned steps commands. These tools are not available yet.");
            soon_menu(&r, "Simulate by", &["Program (G-code line)", "ISN position", "Mouse positioning", "Previous / next tool", "Previous / next reposition", "Multihead", "Previous / next extraction"]);
        });
    }

    fn ribbon_draw_notes(&mut self, ui: &mut egui::Ui) {
        ribbon_group(ui, "Dimension notes", |ui| {
            self.dv.dims |= ribbon_button(ui, Icon::Dimension, "Auto\ndimensions", self.dv.dims, true, "Overall width and height of the part").clicked();
            if ribbon_button(ui, Icon::Remove, "Delete", false, self.dv.dims, "Remove the overall dimensions from this view.").clicked() {
                self.dv.dims = false;
            }
        });
        ribbon_group(ui, "Texts", |ui| {
            if ribbon_button(ui, Icon::Text, "Texts", false, true, "Write a text on the part").clicked() {
                let at = ui.ctx().content_rect().center();
                self.open_text_editor(at, crate::textedit::TextTarget::New { on_element: false });
            }
            let one = self.sel_texts.len() == 1;
            if ribbon_button(ui, Icon::EditText, "Modify", false, one, "Edit the selected text (or double-click a text)").clicked() {
                if let (Some(i), Some(&k)) = (self.shown_part(), self.sel_texts.first()) {
                    let at = ui.ctx().content_rect().center();
                    self.edit_text_at(at, i, k);
                }
            }
        });
        ribbon_group(ui, "View", |ui| {
            self.dv.texts_dims ^= ribbon_button(ui, Icon::Text, "Texts and\ndimensions", self.dv.texts_dims, true, "Show or hide the text and dimension notes on this part.").clicked();
        });
    }

    fn ribbon_draw_utilities(&mut self, ui: &mut egui::Ui) {
        if !self.dv.show_unbuilt {
            self.missing_group(ui);
            return;
        }
        ribbon_group(ui, "Utilities", |ui| {
            let r = dropdown(ui, Icon::Bevel, "Bevels", true, "See the planned bevels commands. These tools are not available yet.");
            soon_menu(&r, "Bevels", &["Cut of double or triple bevels"]);
            let r = dropdown(ui, Icon::Contours, "Contours", true, "See the planned contours commands. These tools are not available yet.");
            soon_menu(&r, "Contours", &["Partial cut of a contour", "Add arcs in pockets", "Add arcs in pockets manually"]);
            let r = dropdown(ui, Icon::Copy, "Compare", true, "See the planned compare commands. These tools are not available yet.");
            soon_menu(&r, "Geometry", &["Compare geometries", "Bitmap", "Mosaic", "Open Drafting"]);
            let r = dropdown(ui, Icon::Export, "Lifting", true, "See the planned lifting commands. These tools are not available yet.");
            soon_menu(&r, "Two-head lifting", &["Search all lift positions", "Delete all lift positions"]);
        });
        self.missing_group(ui);
    }

    /// Simulation: advance the part's program clock while running (the
    /// program lasts `total` seconds at real time).
    pub fn sim_tick(&mut self, now: f64, total: f64, ctx: &egui::Context) {
        if !self.dv.sim_run {
            return;
        }
        ctx.request_repaint();
        let t = (self.dv.sim.unwrap_or(0.0) + (now - self.dv.sim_last).clamp(0.0, 0.25) * self.dv.sim_speed).min(total);
        self.dv.sim_last = now;
        self.dv.sim = Some(t);
        if t >= total {
            self.dv.sim_run = false;
            self.status = format!("Simulation finished: {total:.1} s of machining.");
        }
    }

    /// Axes, cross cursor and measuring overlay on the drawing.
    pub fn paint_drawing_overlays(&self, painter: &egui::Painter, rect: Rect, map: &crate::view::Map, hover: Option<Pos2>) {
        if self.dv.axes {
            // Two full-view lines through the origin (DR1), when it is near the view.
            let o = map.pt([0.0, 0.0]);
            let st = Stroke::new(1.0, rgb(C_AXES));
            if (rect.top()..=rect.bottom()).contains(&o.y) {
                painter.extend(egui::Shape::dashed_line(&[Pos2::new(rect.left(), o.y), Pos2::new(rect.right(), o.y)], st, 6.0, 4.0));
            }
            if (rect.left()..=rect.right()).contains(&o.x) {
                painter.extend(egui::Shape::dashed_line(&[Pos2::new(o.x, rect.top()), Pos2::new(o.x, rect.bottom())], st, 6.0, 4.0));
            }
        }
        if let (true, Some(hp)) = (self.dv.lantek_colors, hover) {
            let st = Stroke::new(1.0, with_alpha(rgb(C_CURSOR), 150));
            painter.line_segment([Pos2::new(rect.left(), hp.y), Pos2::new(rect.right(), hp.y)], st);
            painter.line_segment([Pos2::new(hp.x, rect.top()), Pos2::new(hp.x, rect.bottom())], st);
        }
    }
}

#[cfg(test)]
mod drawing_tests {
    use super::*;
    use crate::nest::Shape;

    fn part(shape: Shape) -> Part {
        Part { name: "P".into(), shape, w: 200.0, h: 120.0, qty: 1, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }
    }

    /// The hole check as it was before the outline's edges were filed by
    /// height: every hole point and edge against the whole outline.
    fn holes_outside_every_edge(outline: &[P], holes: &[Vec<P>]) -> Vec<bool> {
        holes.iter().map(|h| !h.iter().all(|&q| nest::point_in_poly(outline, q)) || nest::contours_within(h, outline, 1e-6)).collect()
    }

    #[test]
    fn filing_the_outline_by_height_finds_the_same_holes_outside() {
        // JOB-41, VP1: the same answer for every hole on many made-up plates:
        // holes well inside, outside, across the outline, a hair from it, with
        // corners on the outline's own points and edges, and odd short holes.
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let tau = std::f64::consts::TAU;
        let ring = |c: P, r: f64, n: usize, a0: f64| -> Vec<P> { (0..n).map(|k| { let a = a0 + k as f64 / n as f64 * tau; [c[0] + r * a.cos(), c[1] + r * a.sin()] }).collect() };
        let mut checked = 0;
        for case in 0..150 {
            let outline: Vec<P> = match case % 5 {
                0 => vec![[0.0, 0.0], [400.0, 0.0], [400.0, 300.0], [0.0, 300.0]],
                // Gear: many short edges turning back and forth.
                1 => {
                    let n = 200 + (rnd() * 4000.0) as usize;
                    (0..n).map(|k| { let a = k as f64 / n as f64 * tau; let r = 200.0 + if k % 10 < 5 { 6.0 } else { 0.0 }; [250.0 + r * a.cos(), 250.0 + r * a.sin()] }).collect()
                }
                // Concave comb: long straight teeth with flat tops at whole heights.
                2 => {
                    let mut o = vec![[0.0, 0.0], [500.0, 0.0], [500.0, 100.0]];
                    for t in (0..10).rev() {
                        let x = t as f64 * 50.0;
                        o.extend([[x + 40.0, 100.0], [x + 40.0, 300.0], [x + 10.0, 300.0], [x + 10.0, 100.0]]);
                    }
                    o.push([0.0, 100.0]);
                    o
                }
                // Random star: concave, spiky, made of points at random radii.
                3 => {
                    let n = 20 + (rnd() * 600.0) as usize;
                    (0..n).map(|k| { let a = k as f64 / n as f64 * tau; let r = 80.0 + rnd() * 170.0; [250.0 + r * a.cos(), 250.0 + r * a.sin()] }).collect()
                }
                // Polylined round plate.
                _ => ring([250.0, 250.0], 240.0, 64 + (rnd() * 3000.0) as usize, rnd()),
            };
            let bb = nest::bbox_of(&outline);
            let mut holes: Vec<Vec<P>> = vec![];
            for _ in 0..(5 + (rnd() * 200.0) as usize) {
                let c = [bb[0] - 20.0 + rnd() * (bb[2] - bb[0] + 40.0), bb[1] - 20.0 + rnd() * (bb[3] - bb[1] + 40.0)];
                let kind = (rnd() * 8.0) as usize;
                let hole = match kind {
                    0 => ring(c, 0.5 + rnd() * 20.0, 3 + (rnd() * 70.0) as usize, rnd()),
                    // Corners on the outline's own points.
                    1 => {
                        let k = (rnd() * outline.len() as f64) as usize % outline.len();
                        let q = outline[k];
                        vec![q, [q[0] + 3.0, q[1] + 1.0], [q[0] + 1.0, q[1] + 3.0]]
                    }
                    // A corner on an outline edge, or a hair inside or outside it.
                    2 => {
                        let k = (rnd() * outline.len() as f64) as usize % outline.len();
                        let (a, b) = (outline[k], outline[(k + 1) % outline.len()]);
                        let t = rnd();
                        let off = [0.0, 1e-7, -1e-7, 5e-7, 2e-6][(rnd() * 5.0) as usize % 5];
                        let q = [a[0] + t * (b[0] - a[0]) + off, a[1] + t * (b[1] - a[1]) + off];
                        vec![q, [q[0] - 2.0, q[1] - 0.5], [q[0] - 0.5, q[1] - 2.0]]
                    }
                    // A point at the exact height of an outline point.
                    3 => {
                        let k = (rnd() * outline.len() as f64) as usize % outline.len();
                        let y = outline[k][1];
                        vec![[c[0], y], [c[0] + 4.0, y], [c[0] + 2.0, y + 3.0]]
                    }
                    4 => vec![c],
                    5 => vec![c, [c[0] + 1.0, c[1]]],
                    6 => vec![c, c, [c[0] + 2.0, c[1] + 1.0], [c[0] + 2.0, c[1] + 1.0]],
                    // A long slot.
                    _ => vec![c, [c[0] + 120.0 * rnd(), c[1]], [c[0] + 120.0 * rnd(), c[1] + 3.0], [c[0], c[1] + 3.0]],
                };
                holes.push(hole);
            }
            let (fast, every) = (holes_outside(&outline, &holes), holes_outside_every_edge(&outline, &holes));
            assert_eq!(fast, every, "plate {case}");
            checked += fast.iter().filter(|&&o| o).count();
        }
        assert!(checked > 100, "too few holes outside to test: {checked}");
    }

    #[test]
    fn a_sliver_where_an_outline_crosses_itself_is_cut_as_drawn() {
        // VP1: a 0.3 mm loop a few microns wide where the outline's top
        // edge doubles back across itself is cut as drawn; a bow tie isn't.
        let sliver = vec![[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [59.91, 49.215], [59.515, 50.0], [59.805, 50.005], [56.3, 49.925], [0.0, 50.0]];
        assert!(nest::seg_seg_dist(sliver[3], sliver[4], sliver[5], sliver[6]) < 1e-9, "the edges cross");
        assert!(!crosses_itself(&sliver));
        let bow = vec![[0.0, 0.0], [100.0, 50.0], [100.0, 0.0], [0.0, 50.0]];
        assert!(crosses_itself(&bow));
        // A crossing near the start closes the same small loop the other way.
        let mut turned = sliver.clone();
        turned.rotate_left(4);
        assert!(!crosses_itself(&turned));
    }

    #[test]
    fn built_in_parts_verify_clean() {
        for sh in Shape::ALL {
            if sh == Shape::Custom {
                continue;
            }
            assert!(verify_part(&part(sh)).is_empty(), "{sh:?}: {:?}", verify_part(&part(sh)));
        }
    }

    #[test]
    fn a_text_off_the_part_is_reported() {
        let mut p = part(Shape::Rectangle);
        p.texts.push(nest::PartText { text: "LONG TEXT".into(), at: [190.0, 60.0], height: 20.0, angle: 0.0, curve: 0.0, kind: TextKind::Mark });
        assert!(verify_part(&p).iter().any(|m| m.contains("sticks out")));
    }

    #[test]
    fn automatic_machining_verifies() {
        let parts = vec![part(Shape::PlateHole), part(Shape::Flange)];
        let spec = nest::SheetSpec { w: 1000.0, h: 500.0, margin: 5.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        for i in 0..parts.len() {
            let pl = nest::Placed { part: i, x: 0.0, y: 0.0, w: 200.0, h: 120.0, turns: 0, mirror: false, spin: Default::default() };
            let plan = cnc::plan(&parts, &[pl], &spec);
            assert!(verify_machining(&plan).is_empty(), "{:?}", verify_machining(&plan));
        }
    }

    #[test]
    fn unbuilt_commands_are_left_out_by_default() {
        // The original adds only available controls and drops empty groups/tabs.
        assert!(!DrawView::default().show_unbuilt);
        assert!(!utility_tab_shown(&DrawView::default()));
        let mut v = DrawView::default();
        v.show_unbuilt = true;
        assert!(utility_tab_shown(&v));
    }

    #[test]
    fn three_point_angle_and_missing_list() {
        // Every tab of the Drawing module is covered, and nothing listed as built is also missing.
        for tab in ["Home", "Technology", "Machining", "View", "Simulation", "Notes", "Utilities"] {
            assert!(MISSING.iter().any(|g| g.0 == tab), "{tab}");
        }
        assert!(MISSING.iter().all(|g| !g.2.contains(&"Distance and Angle")));
    }

    #[test]
    fn measuring_snaps_and_reads_angles() {
        let f = crate::engine::measure::features(&crate::engine::contours::list(&part(Shape::Rectangle)));
        use crate::engine::measure::{distance, snap, Snap};
        assert_eq!(snap(&f, [198.0, 2.0], 5.0, Snap::End), ([200.0, 0.0], Snap::End));
        let (d, _, _, a) = distance([0.0, 0.0], [0.0, 10.0]);
        assert!((d - 10.0).abs() < 1e-9 && (a - 90.0).abs() < 1e-9);
    }

    /// A 100 × 50 plate with a 40 × 20 hole and a line standing on the
    /// hole's top edge, 15 mm long, open in the window's Part view.
    fn app_with_stub() -> crate::App {
        use crate::dxf::{Contour, ContourState, CustomGeo};
        let rect = |x0: f64, y0: f64, x1: f64, y1: f64| vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        let contours = vec![Contour::new(rect(20.0, 10.0, 60.0, 30.0), true, ContourState::Cut), Contour::new(rect(0.0, 0.0, 100.0, 50.0), true, ContourState::Cut), Contour::new(vec![[30.0, 30.0], [30.0, 45.0]], false, ContourState::NoCut)];
        let mut g = CustomGeo { outline: vec![], holes: vec![], fills: vec![], hole_fills: vec![], marks: vec![], texts: vec![], w: 100.0, h: 50.0, contours, hand_order: vec![], program_leads: vec![], program_ends: vec![], program_corners: vec![], program_end_joints: vec![], program_origin: None, program_splits: vec![], program_plain_ends: vec![], program_joints: vec![] };
        g.apply_states();
        let mut a = crate::App::new(None);
        a.parts = vec![Part { name: "DEMO-001".into(), shape: Shape::Custom, w: 100.0, h: 50.0, qty: 1, rotate: true, color: 0, tech: None, custom: Some(std::sync::Arc::new(g)), rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] }];
        a.result = Default::default();
        a.manual_cuts.clear();
        a.open_set = vec![0];
        a.open_idx = 0;
        a.refresh();
        a.undo.clear();
        a
    }

    #[test]
    fn a_refused_click_keeps_the_base_and_esc_steps_back() {
        // BE1: the base stays picked after a refused piece; Esc takes the
        // clicks back, then puts the tool down.
        let mut a = app_with_stub();
        a.set_modify(Some(Modify::Cut1));
        a.modify_click([50.0, 30.3], 1.0);
        assert_eq!(a.dv.modify_picks, vec![[50.0, 30.0]], "kept on the line it picked");
        a.modify_click([0.3, 25.0], 1.0);
        assert!(a.dv.modify_note.as_ref().is_some_and(|n| !n.ok), "the outline edge doesn't cross the base");
        assert_eq!(a.dv.modify_picks.len(), 1, "the base is still picked");
        a.modify_click([30.0, 40.0], 1.0);
        assert!(a.dv.modify_note.as_ref().is_some_and(|n| n.ok && n.text.contains("Ctrl+Z")));
        assert_eq!(crate::engine::contours::list(&a.parts[0]).len(), 2, "the stub is gone");
        a.set_modify(Some(Modify::Cut1));
        a.modify_click([50.0, 30.0], 1.0);
        a.modify_back();
        assert_eq!(a.dv.modify, Some(Modify::Cut1));
        assert!(a.dv.modify_picks.is_empty());
        a.modify_back();
        assert_eq!(a.dv.modify, None);
    }

    /// The Fix lines buttons say the same names as the note on the drawing.
    #[test]
    fn the_fix_lines_buttons_use_the_tools_names() {
        let src = include_str!("drawing.rs");
        for m in [Modify::Break, Modify::Cut1, Modify::CutSeveral, Modify::Join, Modify::Bridge] {
            assert!(src.contains(&format!("\"{}\", cur == Some(Modify::{m:?})", m.label())), "{m:?}'s button isn't labelled {:?}", m.label());
            assert!(m.help().contains(m.old_name()));
        }
    }

    #[test]
    fn cut_takes_its_two_clicks_in_either_order() {
        // BE4: the stub clicked first, then the hole's edge it stands on.
        let mut a = app_with_stub();
        a.set_modify(Some(Modify::CutSeveral));
        a.modify_click([30.0, 40.0], 1.0);
        a.modify_click([50.0, 30.0], 1.0);
        let n = a.dv.modify_note.clone().unwrap();
        assert!(n.ok && n.text.starts_with("Took the second line as the one to stop at"), "{}", n.text);
        assert_eq!(crate::engine::contours::list(&a.parts[0]).len(), 2, "the stub is gone");
        assert_eq!(a.dv.modify_picks, vec![[50.0, 30.0]], "the hole's edge is Cut several's base now");
    }

    #[test]
    fn cut_several_keeps_its_kept_base_the_base() {
        // BE4: only the first pair of clicks may be taken the other way round.
        let a = app_with_stub();
        let (_, swapped) = Modify::CutSeveral.edit_either_way(&a.parts[0], &[[30.0, 40.0]], [50.0, 30.0], 3.0, 1.0, false).unwrap();
        assert!(swapped);
        let (_, swapped) = Modify::CutSeveral.edit_either_way(&a.parts[0], &[[30.0, 40.0]], [50.0, 30.0], 3.0, 1.0, true).unwrap();
        assert!(!swapped);
    }

    #[test]
    fn undo_with_cut_several_keeps_the_base_and_says_so() {
        // BE1: after Ctrl+Z the note says the drawing is back; Cut several's
        // base stays picked while it is still on a line.
        let mut a = app_with_stub();
        a.set_modify(Some(Modify::CutSeveral));
        a.modify_click([50.0, 30.0], 1.0);
        a.modify_click([30.0, 40.0], 1.0);
        assert!(a.dv.modify_note.as_ref().is_some_and(|n| n.ok && n.text.starts_with("Cut away 1 piece")), "{:?}", a.dv.modify_note);
        a.undo();
        assert_eq!(crate::engine::contours::list(&a.parts[0]).len(), 3, "the stub is back");
        assert_eq!(a.dv.modify_picks, vec![[50.0, 30.0]]);
        assert!(a.dv.modify_note.as_ref().is_some_and(|n| n.text.starts_with("Undone")));
        // The view names lines by what they are, not by number.
        a.modify_click([0.3, 25.0], 1.0);
        let n = a.dv.modify_note.clone().unwrap();
        assert!(!n.ok && n.text.contains("The outline doesn't cross") && !n.text.contains("contour"), "{}", n.text);
    }
}
