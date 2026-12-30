//! UX11: colour and type roles shared across workspaces. The sheet and tube
//! drawing colours are separate from control and notification states.

use eframe::egui;
use egui::{Color32, CornerRadius, Stroke, Vec2};

/// UX11: both title bands need light icons, including in Light mode.
pub const TITLE_HOVER: Color32 = Color32::from_rgb(53, 53, 53);
pub const TITLE_EDGE: Color32 = Color32::from_rgb(140, 140, 140);
pub const TITLE_MUTED: Color32 = Color32::from_rgb(208, 208, 208);
const TITLE_ACCENT: Color32 = Color32::from_rgb(116, 189, 255);
/// Drawing selections keep their own colour, independent of the controls.
pub const DIAGRAM_ACCENT: Color32 = Color32::from_rgb(145, 191, 255);
const SUN: Color32 = Color32::from_rgb(169, 84, 0);

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    /// Window background behind everything.
    pub bg: Color32,
    /// Panes (explorer, parts view, program).
    pub panel: Color32,
    /// Top band with workspaces, job name and quick access.
    pub title: Color32,
    title_detail: Color32,
    /// Ribbon and status bar.
    pub chrome: Color32,
    /// Screen tabs and pane title bars.
    pub pane_header: Color32,
    pub border: Color32,
    /// UX12: keep at least 3:1 against the field, card and hover fills.
    /// Outline of fields, check boxes and plain buttons: dark enough that an
    /// empty check box is still clearly a box.
    pub control_edge: Color32,
    pub text: Color32,
    pub text_strong: Color32,
    pub text_dim: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    /// Filled accent (primary buttons, toggles).
    pub accent: Color32,
    /// Accent for text and lines on the background.
    pub accent_fg: Color32,
    /// Very soft accent tint (selection, active toggles).
    pub accent_soft: Color32,
    pub accent_border: Color32,
    pub ok_bg: Color32,
    pub ok_fg: Color32,
    pub warn_bg: Color32,
    pub warn_fg: Color32,
    pub danger_bg: Color32,
    pub danger_fg: Color32,
    pub card: Color32,
    pub field: Color32,
    /// Floating bars over the sheet view.
    pub overlay: Color32,
    pub canvas_a: Color32,
    pub canvas_b: Color32,
    /// CAD selections, including tube features and handles on a lead.
    pub selected_path: Color32,
    pub sheet: Color32,
    pub sheet_edge: Color32,
    pub part_edge: Color32,
    pub shadow: u8,
}

impl Theme {
    /// Keep idle tool icons neutral on the black desktop.
    pub fn icon_detail(&self) -> Color32 {
        if self.dark { self.text_dim } else { self.accent_fg }
    }

    pub fn title_accent(&self) -> Color32 {
        self.title_detail
    }

    /// Fill and ink for the active workspace on the dark title band.
    pub fn workspace_colors(&self) -> (Color32, Color32) {
        if self.dark { (self.accent_fg, self.title) } else { (self.accent, Color32::WHITE) }
    }

    pub fn switch_colors(&self) -> (Color32, Color32) {
        if self.dark { (self.accent_fg, self.title) } else { (Color32::WHITE, SUN) }
    }
}

// Preserve the original light palette for the Blue swatch. Orange uses
// the same contrast adjustments as entering #FF780E in Appearance.
const LIGHT_BLUE: Theme = Theme {
    dark: false,
    bg: Color32::from_rgb(228, 234, 242),
    panel: Color32::from_rgb(255, 255, 255),
    title: Color32::from_rgb(10, 23, 42),
    title_detail: TITLE_ACCENT,
    chrome: Color32::from_rgb(255, 255, 255),
    pane_header: Color32::from_rgb(231, 238, 248),
    border: Color32::from_rgb(201, 213, 229),
    control_edge: Color32::from_rgb(117, 132, 152),
    text: Color32::from_rgb(34, 50, 71),
    text_strong: Color32::from_rgb(17, 33, 55),
    text_dim: Color32::from_rgb(81, 101, 125),
    hover: Color32::from_rgb(234, 240, 248),
    pressed: Color32::from_rgb(220, 230, 243),
    accent: Color32::from_rgb(20, 94, 208),
    accent_fg: Color32::from_rgb(16, 79, 173),
    accent_soft: Color32::from_rgb(228, 239, 255),
    accent_border: Color32::from_rgb(145, 186, 244),
    ok_bg: Color32::from_rgb(222, 246, 238),
    ok_fg: Color32::from_rgb(8, 100, 72),
    warn_bg: Color32::from_rgb(255, 240, 214),
    warn_fg: Color32::from_rgb(145, 68, 8),
    danger_bg: Color32::from_rgb(255, 235, 236),
    danger_fg: Color32::from_rgb(181, 41, 60),
    card: Color32::from_rgb(255, 255, 255),
    field: Color32::from_rgb(247, 249, 252),
    canvas_a: Color32::from_rgb(16, 24, 36),
    canvas_b: Color32::from_rgb(32, 46, 65),
    selected_path: Color32::from_rgb(20, 94, 208),
    sheet: Color32::from_rgb(41, 56, 79),
    sheet_edge: Color32::from_rgb(117, 137, 162),
    overlay: Color32::from_rgba_premultiplied(15, 25, 41, 229),
    part_edge: Color32::from_rgba_premultiplied(150, 150, 150, 150),
    shadow: 30,
};

// Keep the drawing background and the desktop neutral behind part colours.
const INK: Color32 = Color32::from_rgb(3, 3, 3);
const DARK_ACCENT: Color32 = Color32::from_rgb(255, 174, 111);
const GRAPHITE: Color32 = Color32::from_rgb(14, 14, 14);

pub const DARK: Theme = Theme {
    dark: true,
    bg: GRAPHITE,
    panel: GRAPHITE,
    title: INK,
    title_detail: DARK_ACCENT,
    chrome: Color32::from_rgb(23, 23, 23),
    pane_header: Color32::from_rgb(38, 38, 38),
    border: Color32::from_rgb(68, 68, 68),
    control_edge: Color32::from_rgb(130, 135, 142),
    text: Color32::from_rgb(237, 238, 240),
    text_strong: Color32::WHITE,
    text_dim: Color32::from_rgb(190, 195, 202),
    hover: Color32::from_rgb(51, 53, 56),
    pressed: Color32::from_rgb(62, 66, 72),
    accent: Color32::from_rgb(173, 70, 16),
    accent_fg: DARK_ACCENT,
    accent_soft: Color32::from_rgb(65, 38, 22),
    accent_border: Color32::from_rgb(193, 118, 68),
    ok_bg: Color32::from_rgb(16, 62, 54),
    ok_fg: Color32::from_rgb(105, 228, 189),
    warn_bg: Color32::from_rgb(62, 52, 13),
    warn_fg: Color32::from_rgb(255, 220, 94),
    danger_bg: Color32::from_rgb(76, 36, 48),
    danger_fg: Color32::from_rgb(255, 158, 168),
    card: Color32::from_rgb(28, 28, 28),
    field: INK,
    canvas_a: INK,
    canvas_b: GRAPHITE,
    selected_path: Color32::from_rgb(35, 101, 211),
    sheet: Color32::from_rgb(39, 41, 44),
    sheet_edge: Color32::from_rgb(107, 115, 126),
    overlay: Color32::from_rgba_premultiplied(13, 13, 13, 238),
    part_edge: Color32::from_rgba_premultiplied(130, 130, 130, 130),
    shadow: 90,
};

// One desktop per UI thread. Replacing a custom palette drops the old one.
thread_local! { static CURRENT: std::cell::Cell<Theme> = std::cell::Cell::new(palette(false, None)); }

#[inline]
pub fn th() -> Theme { CURRENT.get() }

pub fn is_dark() -> bool { th().dark }

const fn rgb(c: Color32) -> [u8; 3] { [c.r(), c.g(), c.b()] }

const ORANGE: [u8; 3] = [255, 120, 14];
const COPPER: [u8; 3] = rgb(DARK.accent_fg);
const BLUE: [u8; 3] = rgb(LIGHT_BLUE.accent);

pub const ACCENTS: [(&str, [u8; 3]); 9] = [
    ("Orange", ORANGE), ("Copper", COPPER), ("Gold", [232, 174, 37]),
    ("Leaf", [95, 179, 88]), ("Teal", [18, 178, 156]),
    ("Blue", BLUE), ("Violet", [153, 112, 235]),
    ("Rose", [225, 86, 140]), ("Silver", [166, 166, 166]),
];

pub fn default_accent(dark: bool) -> [u8; 3] {
    if dark { COPPER } else { ORANGE }
}

// UX12–UX13: mix towards black or white in linear light. This keeps arbitrary
// user colours legible even for a near-white or near-black hex entry.
fn luminance(c: egui::Rgba) -> f32 {
    0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
}

pub fn swatch_ink(c: Color32) -> Color32 {
    if luminance(c.into()) > 0.18 { Color32::BLACK } else { Color32::WHITE }
}

fn tone(c: egui::Rgba, target: f32) -> Color32 {
    let y = luminance(c);
    let end = if y > target { egui::Rgba::BLACK } else { egui::Rgba::WHITE };
    egui::lerp(c..=end, (target - y) / (luminance(end) - y)).into()
}

pub fn palette(dark: bool, choice: Option<[u8; 3]>) -> Theme {
    let (mut t, base) = if dark { (DARK, COPPER) } else { (LIGHT_BLUE, BLUE) };
    let rgb = choice.unwrap_or_else(|| default_accent(dark));
    if rgb == base { return t; }
    let [r, g, b] = rgb;
    let raw = Color32::from_rgb(r, g, b);
    let c = egui::Rgba::from(raw);
    let y = luminance(c);
    // White button labels, including on hover. Text and focus rings use
    // their own shade on the panel, selected row and recessed fields.
    t.accent = tone(c, 0.132);
    t.accent_fg = if dark && y < 0.48 { tone(c, 0.48) }
        else if !dark && y > 0.092 { tone(c, 0.092) } else { raw };
    t.title_detail = if dark { t.accent_fg } else { tone(c, 0.48) };
    t.accent_soft = if dark { crate::ui_parts::lerp_color(t.panel, t.accent_fg, 0.18) }
        else { crate::ui_parts::lerp_color(t.panel, t.accent, 0.10) };
    t.accent_border = crate::ui_parts::lerp_color(t.panel, t.accent_fg, 0.75);
    t
}

/// Bundle both faces so headings have a distinct weight on every PC.
/// Keep egui's fallback chain for symbols and the existing fixed-width face.
pub fn install_fonts(ctx: &egui::Context) {
    use egui::{FontData, FontDefinitions, FontFamily};
    let mut fonts = FontDefinitions::default();
    let mut headings = fonts.families[&FontFamily::Proportional].clone();
    for (name, data) in [
        ("Plex Sans", include_bytes!("../assets/IBMPlexSans-Regular.ttf").as_slice()),
        ("Plex Semibold", include_bytes!("../assets/IBMPlexSans-SemiBold.ttf").as_slice()),
    ] {
        fonts.font_data.insert(name.into(), FontData::from_static(data).into());
    }
    fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "Plex Sans".into());
    headings.insert(0, "Plex Semibold".into());
    fonts.families.insert(FontFamily::Name("Semibold".into()), headings);
    ctx.set_fonts(fonts);
}

/// Switch scheme and restyle egui's own widgets to match.
#[cfg(test)]
pub fn set_dark(ctx: &egui::Context, dark: bool) {
    apply(ctx, dark, None);
}

pub fn apply(ctx: &egui::Context, dark: bool, choice: Option<[u8; 3]>) {
    let t = palette(dark, choice);
    CURRENT.set(t);
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = t.panel;
    v.window_fill = t.panel;
    v.warn_fg_color = t.warn_fg;
    v.error_fg_color = t.danger_fg;
    v.weak_text_color = Some(t.text_dim);
    v.text_edit_bg_color = Some(t.field);
    v.text_cursor.stroke = Stroke::new(1.5, t.accent_fg);
    v.slider_trailing_fill = true;
    v.disabled_alpha = 0.56;
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    v.window_stroke = Stroke::new(1.0, t.border);
    v.extreme_bg_color = t.field;
    v.faint_bg_color = t.pane_header;
    v.code_bg_color = t.field;
    v.selection.bg_fill = t.accent_soft;
    v.selection.stroke = Stroke::new(1.0, t.accent_fg);
    v.hyperlink_color = t.accent_fg;
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 10], blur: 30, spread: 2,
        color: Color32::from_black_alpha(if dark { 144 } else { 50 }),
    };
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 5], blur: 16, spread: 1,
        color: Color32::from_black_alpha(if dark { 125 } else { 40 }),
    };
    let r = CornerRadius::same(5);
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, t.text);
    w.noninteractive.bg_fill = t.panel;
    for (st, fill) in [(&mut w.inactive, t.field), (&mut w.hovered, t.hover), (&mut w.active, t.pressed), (&mut w.open, t.accent_soft)] {
        st.corner_radius = r;
        st.weak_bg_fill = fill;
        st.bg_fill = fill;
        st.expansion = 0.0;
    }
    w.noninteractive.corner_radius = r;
    w.inactive.bg_stroke = Stroke::new(1.0, t.control_edge);
    w.inactive.fg_stroke = Stroke::new(1.0, t.text);
    w.hovered.bg_stroke = Stroke::new(1.0, t.accent_fg);
    w.hovered.fg_stroke = Stroke::new(1.5, t.text_strong);
    w.active.bg_stroke = Stroke::new(1.0, t.accent_fg);
    w.active.fg_stroke = Stroke::new(1.5, t.text_strong);
    w.open.bg_stroke = Stroke::new(1.0, t.accent_fg);
    w.open.fg_stroke = Stroke::new(1.0, t.text_strong);
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|s| {
        s.visuals = v.clone();
        s.spacing.item_spacing = Vec2::new(8.0, 4.0);
        s.spacing.button_padding = Vec2::new(9.0, 4.0);
        s.spacing.window_margin = egui::Margin::same(12);
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.tooltip_width = 310.0;
        s.spacing.combo_height = 328.0;
        s.interaction.tooltip_delay = 0.45;
        s.interaction.tooltip_grace_time = 0.15;
        s.animation_time = 0.12;
        // Scroll bars stay visible whenever there is more to scroll to, so a
        // window that continues below its edge says so.
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.spacing.scroll.floating_allocated_width = 10.0;
        s.spacing.scroll.floating_width = 5.0;
        s.spacing.scroll.bar_width = 7.0;
        s.spacing.scroll.foreground_color = true;
        s.spacing.scroll.dormant_handle_opacity = 0.42;
        s.spacing.scroll.active_handle_opacity = 0.65;
        s.spacing.scroll.bar_inner_margin = 3.0;
        s.spacing.scroll.bar_outer_margin = 2.0;
        // A size up from egui's defaults: read at arm's length on a shop PC.
        use egui::{FontFamily, FontId, TextStyle};
        s.text_styles.insert(TextStyle::Heading, FontId::new(17.0, FontFamily::Name("Semibold".into())));
        s.text_styles.insert(TextStyle::Small, FontId::new(12.0, FontFamily::Proportional));
        s.text_styles.insert(TextStyle::Body, FontId::new(13.5, FontFamily::Proportional));
        s.text_styles.insert(TextStyle::Button, FontId::new(13.5, FontFamily::Proportional));
        s.text_styles.insert(TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace));
        // egui sizes the window close button from the icon width.
        s.spacing.icon_width = 18.0;
        s.spacing.interact_size.y = 24.0;
    });
}

/// A column of small ribbon buttons, close together.
pub fn small_column(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add_space(1.0);
        add(ui);
    });
}

/// A small icon button, `h` high (the turn bar's, the play bar's).
pub fn icon_button(ui: &mut egui::Ui, icon: crate::ui_parts::Icon, enabled: bool, h: f32, tip: &str) -> egui::Response {
    use crate::ui_parts::{draw_icon_with, with_alpha};
    let t = th();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, h), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled && ui.is_enabled(), tip));
    if enabled && (resp.hovered() || resp.has_focus()) {
        let fill = if resp.is_pointer_button_down_on() { t.accent_soft } else { t.hover };
        ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
        if resp.has_focus() {
            ui.painter().rect_stroke(rect, 5, Stroke::new(1.0, t.accent_fg), egui::StrokeKind::Inside);
        }
    }
    let (ink, acc) = if enabled { (t.text, t.accent_fg) } else { (with_alpha(t.text_dim, 150), with_alpha(t.text_dim, 150)) };
    draw_icon_with(&ui.painter().with_clip_rect(rect.expand(1.0)), egui::Rect::from_center_size(rect.center(), Vec2::splat(22.0)), icon, ink, acc, false);
    resp.on_hover_text(tip).on_disabled_hover_text(tip)
}

/// `rect` shaded between the colours of its corners: left top, right top,
/// right bottom, left bottom.
pub fn paint_gradient(painter: &egui::Painter, rect: egui::Rect, [lt, rt, rb, lb]: [Color32; 4]) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), lt);
    mesh.colored_vertex(rect.right_top(), rt);
    mesh.colored_vertex(rect.right_bottom(), rb);
    mesh.colored_vertex(rect.left_bottom(), lb);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}
