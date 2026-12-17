//! TL404–405, TU591–593. Generate a display profile independently
//! from the cutting outline. It has its own border directions and
//! uses a support height for each whole degree around the stock.
use super::{
    TubeCam,
    border::{Edge, borders},
};
use std::fmt::Write;
fn n(v: f64) -> String {
    let s = format!("{v:.6}");
    let t = s.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" { "0".into() } else { t.into() }
}
fn point(xml: &mut String, tag: &str, [y, z]: [f64; 2]) {
    write!(xml, "<{tag} x=\"0\" y=\"{}\" z=\"{}\" />", n(y), n(z)).unwrap();
}
fn border(xml: &mut String, i: usize, edges: Vec<Edge>) {
    if edges.is_empty() {
        write!(xml, "  <border id=\"{i}\" />\r\n").unwrap();
        return;
    }
    write!(xml, "  <border id=\"{i}\">\r\n").unwrap();
    for edge in edges {
        match edge {
            Edge::Line(a, b) => {
                xml.push_str("    <line>");
                point(xml, "pt1", a);
                point(xml, "pt2", b);
                xml.push_str("</line>\r\n");
            }
            Edge::Arc { centre, axis, radius, sweep } => {
                xml.push_str("    <arc><norm x=\"1\" y=\"0\" z=\"0\" />");
                point(xml, "cent", centre);
                point(xml, "axis", axis);
                write!(xml, "<rad>{}</rad><ang>{}</ang></arc>\r\n", n(radius), n(sweep)).unwrap();
            }
        }
    }
    xml.push_str("  </border>\r\n");
}
pub(in crate::engine::tubebench) fn encode(cam: &TubeCam) -> Result<String, String> {
    let stock = crate::engine::tubelt8::section(cam)?;
    if cam.cam_inch || cam.envelope.len() != 360 || cam.envelope.iter().any(|v| !v.is_finite()) {
        return Err("Generate a metric stock profile with all 360 heights.".into());
    }
    if cam.material.is_empty() || cam.material.chars().any(char::is_control) {
        return Err("Choose a single material code.".into());
    }
    let grade = cam.material.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\r\n<profile version=\"01.03.00\">\r\n");
    write!(xml, "  <SecType>{}</SecType>\r\n  <Material>{grade}</Material>\r\n", cam.section).unwrap();
    for (key, v) in [
        ("Thick", cam.wall),
        ("DimH", cam.dim_x),
        ("DimV", cam.dim_y),
        ("Radius", cam.corner_r),
        ("Radius1", cam.corner_r1),
    ] {
        write!(xml, "  <{key}>{}</{key}>\r\n", n(v)).unwrap();
    }
    let heights = stock.support_heights();
    let min = heights.iter().copied().fold(f64::INFINITY, f64::min);
    let max = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    write!(xml, "  <Bounds>\r\n    <Min>{min:.6}</Min>\r\n    <Max>{max:.6}</Max>\r\n    <Values n=\"360\">\r\n")
        .unwrap();
    for (i, h) in heights.iter().enumerate() {
        if cam.section == 1 && i > 0 {
            break;
        }
        write!(xml, "      <Val id=\"{}\">{h:.6}</Val>\r\n", i + 1).unwrap();
    }
    xml.push_str("    </Values>\r\n  </Bounds>\r\n");
    for (i, edges) in borders(cam)?.into_iter().enumerate() {
        border(&mut xml, i + 1, edges);
    }
    xml.push_str("  ");
    point(&mut xml, "MassCenter", stock.stock_properties().centre_yz_mm);
    let planes = stock.resting_planes();
    write!(xml, "\r\n  <StabPlanes n=\"{}\">\r\n", planes.len()).unwrap();
    for (i, p) in planes.iter().enumerate() {
        write!(xml, "    <plane id=\"{}\">", i + 1).unwrap();
        point(&mut xml, "pt1", p.contacts_yz_mm[0]);
        point(&mut xml, "pt2", p.contacts_yz_mm[1]);
        for (key, v) in [
            ("ang", p.angle_deg),
            ("angP", p.local_deg[1]),
            ("angM", p.local_deg[0]),
            ("angExtP", p.global_deg[1]),
            ("angExtM", p.global_deg[0]),
        ] {
            write!(xml, "<{key}>{}</{key}>", n(v)).unwrap();
        }
        xml.push_str("</plane>\r\n");
    }
    xml.push_str("  </StabPlanes>\r\n</profile>");
    Ok(xml)
}
