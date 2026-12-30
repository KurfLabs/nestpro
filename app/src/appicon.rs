//! The desktop icon owns its white tile. The artwork inside the app is
//! transparent, with black or white lettering to match the surface.

use egui::{Image, TextureHandle, Ui, Vec2};

pub const ICON: &[u8] = include_bytes!("../assets/hekate.ico");
const LOGO: &[u8] = include_bytes!("../assets/hekate-logo.png");
const REVERSED: &[u8] = include_bytes!("../assets/hekate-logo-reversed.png");

/// Cache the artwork at the current display scale, including after a move
/// to a monitor with a different DPI.
fn artwork(ui: &Ui, dark: bool, height: f32) -> TextureHandle {
    let px = (height * ui.ctx().pixels_per_point()).round().max(1.0) as u32;
    let key = egui::Id::unique(("hekate_logo", dark, px));
    ui.data(|d| d.get_temp::<TextureHandle>(key)).unwrap_or_else(|| {
        let im = image::load_from_memory(if dark { REVERSED } else { LOGO })
            .expect("bundled Hekate logo")
            .resize(4 * px, px, image::imageops::FilterType::Lanczos3)
            .into_rgba8();
        let size = [im.width() as usize, im.height() as usize];
        let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &im);
        let texture = ui.ctx().load_texture("Hekate", pixels, egui::TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(key, texture.clone()));
        texture
    })
}

pub fn logo(ui: &Ui) -> Image<'static> {
    let texture = artwork(ui, crate::theme::is_dark(), 44.0);
    Image::new((texture.id(), Vec2::new(44.0 * texture.aspect_ratio(), 44.0))).alt_text("Hekate")
}

/// Both title bands are dark. The first square of the logo contains
/// the complete monogram, so the letters can drop out on smaller screens.
pub fn toolbar(ui: &Ui, show_name: bool) -> Image<'static> {
    let texture = artwork(ui, true, 27.0);
    let aspect = texture.aspect_ratio();
    let width = if show_name { aspect } else { 1.0 };
    let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(width / aspect, 1.0));
    Image::new((texture.id(), Vec2::new(27.0 * width, 27.0)))
        .uv(uv)
        .alt_text("Hekate")
}
