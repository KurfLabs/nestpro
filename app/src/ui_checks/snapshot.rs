//! Paint the final interaction frame, including transient menus and focus.
//! Re-running the app with fresh window input would change that state.
use super::*;
use egui::{
    LayerId, Shape,
    epaint::{ClippedShape, Primitive},
};

#[derive(Default)]
pub(super) struct Snapshot {
    textures: egui::TexturesDelta,
    shapes: Vec<ClippedShape>,
    size: Vec2,
}

impl Snapshot {
    pub(super) fn remember(&mut self, output: &mut egui::FullOutput, size: Vec2) {
        self.size = size;
        self.textures
            .append(std::mem::take(&mut output.textures_delta));
        self.shapes.clone_from(&output.shapes);
    }

    pub(super) fn paint(
        mut self,
        ctx: &Context,
        mut options: eframe::NativeOptions,
    ) -> eframe::Result {
        let scale = ctx.pixels_per_point();
        let primitives = ctx.tessellate(self.shapes, scale);
        options.viewport = options.viewport.with_inner_size(self.size);
        eframe::run_native(
            "Desktop evidence",
            options,
            Box::new(move |cc| {
                let ctx = &cc.egui_ctx;
                // The window has its own font atlas. Give the fixture's atlas
                // and images fresh IDs so the first window pass cannot erase them.
                let manager = ctx.tex_manager();
                let mut manager = manager.write();
                let mut ids = std::collections::HashMap::new();
                for (id, updates) in self.textures.set.drain() {
                    let mut updates = updates.into_iter();
                    let full = updates.next().unwrap();
                    assert!(full.is_whole());
                    let new = manager.alloc("fixture".into(), full.image, full.options);
                    for delta in updates {
                        manager.set(new, delta);
                    }
                    ids.insert(id, new);
                }
                self.textures.clear();
                let mut shapes = Vec::new();
                for clip in primitives {
                    let Primitive::Mesh(mut mesh) = clip.primitive else {
                        panic!("cannot replay an external paint callback");
                    };
                    mesh.texture_id = ids[&mesh.texture_id];
                    shapes.push(ClippedShape::new(clip.clip_rect, Shape::mesh(mesh)));
                }
                Ok(Box::new(Replay {
                    shapes,
                    pixels: self.size,
                    scale,
                }))
            }),
        )
    }
}

struct Replay {
    shapes: Vec<ClippedShape>,
    pixels: Vec2,
    scale: f32,
}

impl eframe::App for Replay {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx();
        fit_viewport(ctx, self.pixels, self.scale);
        let p = ctx.layer_painter(LayerId::background());
        for shape in &self.shapes {
            p.with_clip_rect(shape.clip_rect).add(shape.shape.clone());
        }
        if ctx.cumulative_frame_nr() == 6 {
            crate::request_shot(ctx, "frame.png".into());
        }
        ctx.request_repaint();
    }
}
