//! TL35–36, TL45–47, TL75, TL171. The unit on a drawing is independent
//! of the unit on the CAM points. Convert only lengths. All downstream
//! geometry, including any separate per-cut corrections, uses mm.

use super::{CamPoint, Node, TubeCam};

pub const MM_PER_INCH: f64 = 25.4;

pub(super) fn header(root: &Node) -> Result<(TubeCam, f64), String> {
    for name in [
        "versione_output_xml",
        "unita_di_misura",
        "unita_di_misura_cad",
        "info_tubo",
        "info_pezzo",
        "geometrie",
        "rapidi",
    ] {
        if root.children(name).count() > 1 {
            return Err(format!("The CAM repeats <{name}>. Export one unambiguous part."));
        }
    }
    let xml_version = root.text_at("versione_output_xml");
    let version: f64 = xml_version.trim().parse().unwrap_or(0.0);
    if !version.is_finite() || version < 1.8 {
        return Err(format!("CAM data version {xml_version} is too old (1.8 or newer is needed)"));
    }
    let cam_inch = match root.text_at("unita_di_misura").trim().to_ascii_lowercase().as_str() {
        "mm" => false,
        "in" => true,
        _ => return Err("Missing or unknown CAM length unit. Export in mm or in.".into()),
    };
    if cam_inch {
        // TU53. Never treat an inch drawing without the scale trigger as metric.
        let pos = |name: &str| root.kids.iter().position(|n| n.tag == name).unwrap_or(usize::MAX);
        let tube = pos("info_tubo");
        if pos("versione_output_xml") >= tube
            || pos("unita_di_misura") >= tube
            || ["info_pezzo", "geometrie", "rapidi"].iter().any(|name| pos(name) <= tube)
            || !root.child("info_tubo").is_some_and(|t| {
                t.children("ingombri").count() == 1
                    && t.child("ingombri").is_some_and(|e| e.children("ingombro").count() == 360)
            })
        {
            return Err("Inch CAM needs the version and unit first, then 360 support heights before the part and cuts. Export the complete part again.".into());
        }
    }
    let cad_inch = match root.text_at("unita_di_misura_cad").trim().to_ascii_lowercase().as_str() {
        "mm" if version >= 3.0 => false,
        "in" if version >= 3.0 => true,
        _ => cam_inch,
    };
    Ok((TubeCam { xml_version, cam_inch, cad_inch, ..Default::default() }, version))
}

fn mm(n: f64) -> Result<f64, String> {
    let converted = n * MM_PER_INCH;
    if !converted.is_finite() {
        return Err("Invalid length in inch CAM. Check the drawing dimensions.".into());
    }
    Ok(converted)
}

fn convert<'a>(fields: impl IntoIterator<Item = &'a mut f64>) -> Result<(), String> {
    for value in fields {
        *value = mm(*value)?;
    }
    Ok(())
}

fn point(q: &mut CamPoint) -> Result<(), String> {
    convert(&mut q.p)?;
    // Local point radius, vectors and angles are already in their final units.
    convert([&mut q.y2d, &mut q.z2d, &mut q.wall])
}

fn option(value: &mut String, id: u32) -> Result<(), String> {
    let n = value.trim().parse::<f64>().map_err(|_| format!("Linear CAM option {id} needs a number in inches."))?;
    *value = mm(n)?.to_string();
    Ok(())
}

impl TubeCam {
    pub fn part_option_mm(&self, id: u32, value: &mut String) -> Result<(), String> {
        if self.cam_inch && matches!(id, 2 | 4 | 7 | 22 | 26 | 35 | 38 | 44) {
            option(value, id)?;
        }
        Ok(())
    }

    /// Ratio from the input's lengths to internal mm. It does not apply
    /// to separate machine settings or the post's calculated fields.
    pub fn source_scale(&self) -> f64 {
        if self.cam_inch { MM_PER_INCH } else { 1.0 }
    }
}

pub(super) fn normalize(c: &mut TubeCam, version: f64) -> Result<(), String> {
    if version < 2.0 {
        c.length = c.x_max_iso;
    }
    if version <= 2.0 {
        c.corner_r1 = 0.0;
    }
    if !c.cam_inch {
        return Ok(());
    }
    convert([
        &mut c.dim_x,
        &mut c.dim_y,
        &mut c.wall,
        &mut c.corner_r,
        &mut c.corner_r1,
        &mut c.corner_r2,
        &mut c.second_wall,
        &mut c.clear_radius,
        &mut c.length,
        &mut c.x_min_iso,
        &mut c.x_max_iso,
        &mut c.x_min_geo,
        &mut c.x_max_geo,
        &mut c.tol_lin,
        &mut c.tol_prec,
    ])?;
    // 1.9 stored these heights in mm even when the path is in inches.
    if version != 1.9 {
        convert(&mut c.envelope)?;
    }
    for g in &mut c.contours {
        convert([&mut g.len, &mut g.xmin, &mut g.xmax, &mut g.xmin_geo, &mut g.xmax_geo])?;
        for p in [&mut g.barycentre, &mut g.bary_out, &mut g.bary_out_se] {
            convert(p)?;
        }
        for (id, value) in &mut g.options {
            if matches!(*id, 9 | 17 | 22 | 27 | 29) {
                option(value, *id)?;
            }
        }
        for f in &mut g.faces {
            convert([&mut f.len, &mut f.xmin, &mut f.xmax, &mut f.r_min, &mut f.r_mid, &mut f.r_max])?;
            for (id, value) in &mut f.options {
                if *id == 7 {
                    option(value, *id)?;
                }
            }
            point(&mut f.start)?;
            for q in &mut f.points {
                point(q)?;
            }
        }
    }
    for r in &mut c.rapids {
        for q in r.start.iter_mut().chain(&mut r.end).chain(&mut r.sampling) {
            point(q)?;
        }
    }
    Ok(())
}
