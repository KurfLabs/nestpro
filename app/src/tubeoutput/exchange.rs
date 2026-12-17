//! TU277. Re-read and post a copy of the chosen drawing away from the UI.
use super::{App, Review, Target, Tone, design, egui, tubelt8};
use tubelt8::exchange::Check;

pub(super) fn start(app: &App, ctx: &egui::Context, target: Target, profile: &tubelt8::Profile, grade: &str) -> Review {
    let job = app.job_name.clone();
    let parts = app.tube_parts().to_vec();
    let plan = match target {
        Target::Part(_) => None,
        _ => app.bar_plan().cloned(),
    };
    let (profile, grade, ctx) = (profile.clone(), grade.to_owned(), ctx.clone());
    let (tx, rx) = std::sync::mpsc::channel();
    match std::thread::Builder::new().name("tube-cam".into()).stack_size(8 * 1024 * 1024).spawn(move || {
        let result = tubelt8::Review::make(&job, &parts, plan.as_ref(), target, &profile, &grade);
        let _ = tx.send(result);
        ctx.request_repaint();
    }) {
        Ok(_) => Review::CheckingCam(rx),
        Err(e) => Review::Problem(format!("Could not start the CAM check. {e}")),
    }
}

pub(super) fn show(ui: &mut egui::Ui, c: &Check, height: f32) {
    egui::ScrollArea::both().id_salt("cam_readback").max_height(height).show(ui,|ui|{
        ui.horizontal_wrapped(|ui| {
            ui.label(design::heading(ui,"Forward cutting paths",17.));
            let (tone,label)=match c.status {
                "match"=>(Tone::Good,"CAM agrees"),
                "different"=>(Tone::Danger,"CAM differs"),
                _=>(Tone::Warning,"Unverified"),
            };
            design::badge(ui,tone,label);
            if !c.cam_sha256.is_empty(){
                ui.label(design::secondary(format!("{} packed bytes  ·  {} streams  ·  SHA-256 {}",c.packed_bytes,c.streams,&c.cam_sha256[..12])))
                    .on_hover_text(&c.cam_sha256);
            }
        });
        if let Some(e)=&c.error {design::message(ui,Tone::Warning,e);}
        ui.label(format!("{} paths  ·  {} faces  ·  {} cutting points  ·  {} moves  ·  {} height samples",c.cuts,c.faces,c.points,c.moves,c.samples));
        ui.label(format!("{} standard tabs  ·  {} optional tabs  ·  {} head-down requests  ·  {} support heights",c.joints[0],c.joints[1],c.head_down_requests,c.supports));
        if c.fields_match {
            let f=&c.frames;
            ui.label(format!("{} positions  ·  {} forward + {} reverse endpoints  ·  {} signed limits  ·  {} peaks",f.points,f.travel.forward_endpoints,f.travel.reverse_endpoints,f.signed_limits,f.angle_peaks));
            ui.label(format!("{} estimated cutting-front angles  ·  Largest magnitude {:.5}°",f.front_angles,f.max_abs_front_deg));
            route(ui,f,true);
        }
        if let Some(stock) = &c.stock && let Some(properties) = stock.calculated {
            ui.label(format!("Stock check  ·  {}  ·  {:.3} mm²  ·  {} transverse reaches  ·  {} resting lines  ·  {} head flags",
                stock.status, properties.area_mm2, stock.across_positions, stock.planes, c.frames.travel.head_flags));
            if stock.outline.status == "match" {
                let e=&stock.outline;
                ui.label(format!("Material outline  ·  {} outside, {} inside  ·  {} lines, {} arcs, {} circles",
                    e.outside, e.inside, e.lines, e.arcs, e.circles));
            }
        }
        if !c.outputs.is_empty() {
            ui.add_space(5.);
            egui::Grid::new("readback_outputs").striped(true).spacing([22.,5.]).show(ui,|ui|{
                for t in ["Program","First post (bytes)","Read-back (bytes)","Result"] {ui.label(design::caption(ui,t));}
                ui.end_row();
                for row in &c.outputs {
                    ui.label(row.output);
                    ui.label(row.bytes.to_string());
                    ui.label(row.readback_bytes.to_string());
                    if row.matches {
                        design::badge(ui,Tone::Good,"Identical");
                    }else{
                        design::badge(ui,Tone::Danger,&format!("Line {}",row.first_different_line.unwrap_or(1)));
                    }
                    ui.end_row();
                }
            });
            if c.calculations_match {
                ui.label(design::secondary("All drawing fields and post calculations agree on the second pass."));
            }
        }
        ui.label(design::secondary("This offline check reads our own CAM again. Independent program comparison and machine validation are separate checks."));
    });
}

// TU311. Keep reverse requests visible separately from the program outputs.
// ui-check tube-program inspect_stored_records_and_return_to_the_main_program
pub(super) fn route(ui: &mut egui::Ui, frames: &crate::engine::tubecam::FrameCheck, estimated: bool) {
    let t = &frames.travel;
    let n = t.reverse_order.len();
    if n == 0 || t.error.is_some() {
        return;
    }
    let order = if estimated {
        "Estimated"
    } else {
        match t.order_matches {
            Some(true) => "Saved",
            Some(false) => "Different order",
            None => "Unclassified order",
        }
    };
    let complete = t.reverse_modes == n + 1;
    let requests = if complete {
        format!("{} head-down requests", t.reverse_down_before.len())
    } else {
        "travel types missing".into()
    };
    ui.label(format!(
        "{order} reverse travel  ·  {n} cuts  ·  {requests}  ·  {} paired height samples",
        t.reverse_samples.len()
    ));
    let preview = t.reverse_order.iter().take(12).map(usize::to_string).collect::<Vec<_>>().join(" → ");
    let more = if n > 12 { " …" } else { "" };
    let id = ui.make_persistent_id("show_reverse_travel");
    let mut show = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    ui.horizontal_wrapped(|ui| {
        if ui.checkbox(&mut show, "Show reverse travel").changed() {
            ui.data_mut(|d| d.insert_temp(id, show));
        }
        ui.label(design::secondary(format!("{preview}{more}")));
    });
    if show {
        ui.label(design::secondary(format!(
            "{} reverse moves checked  ·  {} paired values  ·  {} scrap splits before openings",
            t.reverse_modes, t.repeated_fields, t.split_pairs
        )));
        if !estimated && t.front_angles < 4 * n + t.reverse_samples.len() {
            ui.label("Some copied cutting-front angles are unavailable.");
        }
        let row = ui.text_style_height(&egui::TextStyle::Body);
        egui::ScrollArea::vertical()
            .id_salt("reverse_visits")
            .max_height(8. * row)
            .auto_shrink([false, true])
            .show_rows(ui, row, n, |ui, range| {
                for i in range {
                    let cut = t.reverse_order[i];
                    let approach = if !complete {
                        "Unspecified"
                    } else if i == 0 {
                        "Start"
                    } else if t.reverse_down_before.contains(&cut) {
                        "Head down requested"
                    } else {
                        "Lift"
                    };
                    let sample = if t.reverse_samples.contains(&cut) { "  ·  Measure height" } else { "" };
                    ui.label(format!("{}   →   Cut {}  ·  {approach}{sample}", i + 1, cut));
                }
            });
    }
    if estimated {
        ui.label(design::secondary("Reverse transfers assume a lift. Only the forward route is posted."));
    } else {
        ui.label(design::secondary(
            "Reverse requests are separate from the forward programs. Check clearance independently.",
        ));
    }
}
