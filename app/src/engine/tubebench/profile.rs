//! TU67–68. A stock drawing is a separate record in the archive. Its
//! simplified borders and its support heights describe different things.
use super::{
    bpf,
    input::Input,
    tubecam::{self, Node, TubeCam},
};
use serde::Serialize;

mod border;
pub(super) mod draft;
#[cfg(test)]
mod tests;

const BLOCK: &str = "0.2.100.0";
// Estimated half a unit in the last printed place, plus float noise.
// Never use the coarse drawing tolerance to compare the two height series.
const DRAWING: f64 = 0.000500001;
const SUPPORT: f64 = 0.000001001;
const PLANE: f64 = 0.000050001;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Check {
    pub status: &'static str,
    pub error: Option<String>,
    pub support_positions: usize,
    pub min_mm: f64,
    pub max_mm: f64,
    pub greatest_height_error_mm: f64,
    pub border_elements: usize,
    pub resting_planes: usize,
    pub mass_centre: &'static str,
}

fn field<'a>(n: &'a Node, tag: &str) -> Result<&'a Node, String> {
    let mut items = n.kids.iter().filter(|v| v.tag == tag);
    let item = items.next().ok_or_else(|| format!("Missing {tag} in {}.", n.tag))?;
    if items.next().is_some() {
        return Err(format!("Repeated {tag} in {}.", n.tag));
    }
    Ok(item)
}

fn index(n: &Node, key: &str) -> Result<usize, String> {
    n.attr(key).and_then(|v| v.parse().ok()).ok_or_else(|| format!("Invalid {key} on {}.", n.tag))
}

fn numeric(text: &str, name: &str) -> Result<f64, String> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("Invalid stock profile number in {name}."))
}

fn number(n: &Node, name: &str) -> Result<f64, String> {
    let f = field(n, name)?;
    if !f.kids.is_empty() {
        return Err(format!("Unexpected records in {name}."));
    }
    numeric(&f.text, name)
}

fn near(actual: f64, expected: f64, window: f64, name: &str) -> Result<(), String> {
    if (actual - expected).abs() <= window {
        Ok(())
    } else {
        Err(format!("Stock profile {name} has {actual:.6}, expected {expected:.6}."))
    }
}

fn point(n: &Node) -> Result<[f64; 3], String> {
    let read = |k| numeric(n.attr(k).unwrap_or(""), &n.tag);
    Ok([read("x")?, read("y")?, read("z")?])
}

fn delta(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0., f64::max)
}

// TL195. Expand a run through the next explicit change. Missing the
// first value, resetting the angle or appending degree 361 is invalid.
fn supports(bounds: &Node, cam: &TubeCam, blank: &TubeCam, result: &mut Check) -> Result<(), String> {
    let values = field(bounds, "Values")?;
    if index(values, "n")? != 360 || cam.envelope.len() != 360 || blank.envelope.len() != 360 {
        return Err("Compare all 360 stock heights, the CAM and the redrawn section.".into());
    }
    let mut heights = [0.; 360];
    let mut last = 0;
    for v in &values.kids {
        let id = index(v, "id")?;
        if v.tag != "Val" || !v.kids.is_empty() || id <= last || id > 360 || (last == 0 && id != 1) {
            return Err(format!("Invalid sequence of stock heights at {id}."));
        }
        heights[id - 1..].fill(numeric(&v.text, "Val")?);
        last = id;
    }
    if last == 0 {
        return Err("Missing stock heights.".into());
    }
    result.min_mm = heights.iter().copied().fold(f64::INFINITY, f64::min);
    result.max_mm = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    near(number(bounds, "Min")?, result.min_mm, 1e-9, "minimum height")?;
    near(number(bounds, "Max")?, result.max_mm, 1e-9, "maximum height")?;
    for (i, h) in heights.into_iter().enumerate() {
        for (source, reference) in [("CAM", cam.envelope[i]), ("drawing", blank.envelope[i])] {
            let d = (h - reference).abs();
            if !d.is_finite() || d > SUPPORT {
                return Err(format!("Stock height at {i}° is {h:.6} mm, the {source} gives {reference:.6} mm."));
            }
            result.greatest_height_error_mm = result.greatest_height_error_mm.max(d);
        }
        result.support_positions += 1;
    }
    Ok(())
}

// TL197. Read the stored order. The four directional limits need not
// be symmetric and the first contact need not be at zero degrees.
fn balance(root: &Node, cam: &TubeCam, result: &mut Check) -> Result<(), String> {
    let centre = point(field(root, "MassCenter")?)?;
    let matches = |v: &Option<Node>, tol| -> Result<bool, String> {
        v.as_ref().map(point).transpose().map(|p| p.is_some_and(|q| delta(q, centre) <= tol))
    };
    result.mass_centre = match (matches(&cam.stock_centre, PLANE)?, matches(&cam.part_centre, SUPPORT)?) {
        (true, true) => "both",
        (true, false) => "stock",
        (false, true) => "part",
        _ => return Err("The centre of mass disagrees with both the stock and the finished part.".into()),
    };
    let saved = field(root, "StabPlanes")?;
    let original = cam.resting_planes.as_ref().ok_or("No CAM resting planes for comparison.")?;
    let count = saved.kids.len();
    if index(saved, "n")? != count || index(original, "n")? != count || original.kids.len() != count {
        return Err("The number of resting planes disagrees with the CAM.".into());
    }
    for (i, (a, b)) in saved.kids.iter().zip(&original.kids).enumerate() {
        if a.tag != "plane"
            || b.tag != "piano_equilibrio"
            || index(a, "id")? != i + 1
            || index(b, "id")? != i + 1
            || a.kids.len() != 7
        {
            return Err(format!("Check the resting plane at position {}.", i + 1));
        }
        for (k, j) in [("pt1", "p_ini"), ("pt2", "p_fin")] {
            if delta(point(field(a, k)?)?, point(field(b, j)?)?) > PLANE {
                return Err(format!("Contact {k} on resting plane {} disagrees with the CAM.", i + 1));
            }
        }
        for (k, j) in [
            ("ang", "angolo"),
            ("angP", "angolo_loc_pos"),
            ("angM", "angolo_loc_neg"),
            ("angExtP", "angolo_glob_pos"),
            ("angExtM", "angolo_glob_neg"),
        ] {
            near(number(a, k)?, number(b, j)?, PLANE, k)?;
        }
        result.resting_planes += 1;
    }
    Ok(())
}

fn compare(root: &Node, cam: &TubeCam, blank: &TubeCam) -> Result<Check, String> {
    if root.tag != "profile" || root.attr("version") != Some("01.03.00") || cam.cam_inch {
        return Err(
            "Check a metric CAM with a 01.03.00 stock profile. Other formats need a separate comparison.".into()
        );
    }
    if root.kids.len() != 12
        || number(root, "SecType")? != cam.section as f64
        || field(root, "Material")?.text.trim() != cam.material.trim()
    {
        return Err("Check the section type, material and fields of the stock profile.".into());
    }
    for (key, value) in [
        ("DimH", cam.dim_x),
        ("DimV", cam.dim_y),
        ("Thick", cam.wall),
        ("Radius", cam.corner_r),
        ("Radius1", cam.corner_r1),
    ] {
        near(number(root, key)?, value, DRAWING, key)?;
    }
    let mut result = Check { status: "match", ..Default::default() };
    supports(field(root, "Bounds")?, cam, blank, &mut result)?;
    result.border_elements = border::compare(root, cam)?;
    balance(root, cam, &mut result)?;
    Ok(result)
}

impl Check {
    pub(super) fn for_input(input: &Input<'_>, blank: Option<&TubeCam>) -> Self {
        if !input.has(BLOCK) {
            return Self { status: "missing", ..Default::default() };
        }
        let run = || {
            let xml = bpf::block(input.bytes, BLOCK)?;
            let root = tubecam::parse_xml(&bpf::xml_text(&xml))?;
            compare(&root, &input.cam, blank.ok_or("Cannot redraw this stock for comparison.")?)
        };
        run().unwrap_or_else(|error| Self { status: "unverified", error: Some(error), ..Default::default() })
    }
}
