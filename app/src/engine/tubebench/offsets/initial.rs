//! TL401–403. The initial table and the user's later corrections
//! have different inputs. Rebuild only a complete ordinary zero table.
use super::{Node, Offsets, Serialize, TubeCam, trim_roles};
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Initial {
    pub status: &'static str,
    pub origin_mm: f64,
    pub rows: usize,
    pub generated_bytes: usize,
    pub retained_prefix_bytes: usize,
    pub first_different_line: Option<usize>,
}

pub(in crate::engine::tubebench) fn origin(root: &Node) -> Option<f64> {
    let group = root.at("info_pezzo/tratti_tubo")?;
    let [segment] = group.kids.as_slice() else {
        return None;
    };
    if group.attr("n") != Some("1")
        || segment.tag != "tratto_tubo"
        || segment.attr("id") != Some("0")
        || segment.attr("tipo") != Some("0")
    {
        return None;
    }
    segment.attr("x_inizio")?.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// TU581. An unshifted group can have a nonzero origin in the drawing.
/// Round the scaled number before printing, including negative ties.
pub(in crate::engine::tubebench) fn body(cam: &TubeCam, start: f64) -> Result<String, String> {
    if !start.is_finite()
        || !crate::lt8::round_to(start, 3).is_finite()
        || cam.cam_inch
        || cam.contours.is_empty()
        || cam.contours.iter().any(|c| {
            // TL406. Group membership follows the cut's extent. A
            // segment number on a scrap split can differ from its group.
            c.trims_missing > 0
                || !c.xmin.is_finite()
                || !c.xmax.is_finite()
                || (c.xmax > start && (c.xmin + c.xmax) * 0.5 < start)
        })
    {
        return Err("Use a single straight metric group with complete trims to generate initial offsets.".into());
    }
    let start = crate::lt8::round_to(start, 3);
    let start = if start == 0. { 0. } else { start };
    let mut xml = String::from("<geoOffsets>\r\n  <versione>0.0.0.3</versione>\r\n  <bend id=\"0\">\r\n");
    for (i, role) in trim_roles(cam)?.into_iter().enumerate() {
        write!(xml,"    <geometria id=\"{i}\">\r\n      <trim>{role}</trim>\r\n      <dA>0</dA>\r\n      <dX>0</dX>\r\n    </geometria>\r\n").unwrap();
    }
    write!(xml, "    <type>0</type>\r\n    <xStart>{start}</xStart>\r\n  </bend>\r\n</geoOffsets>").unwrap();
    Ok(xml)
}

// Preserve a declaration and one optional comment only. No drawing
// dimensions, cut roles or shift values come from the XML preamble.
fn prefix(raw: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(raw).ok()?;
    let (before, _) = text.split_once("<geoOffsets>")?;
    if before.len() > 1024 || !before.is_ascii() {
        return None;
    }
    let mut s = before.trim();
    if let Some(rest) = s.strip_prefix("<?xml ") {
        let (line, tail) = rest.split_once("?>")?;
        if line.contains(['<', '>']) {
            return None;
        }
        s = tail.trim();
    }
    if let Some(rest) = s.strip_prefix("<!--") {
        let (comment, tail) = rest.split_once("-->")?;
        if comment.contains("--") {
            return None;
        }
        s = tail.trim();
    }
    s.is_empty().then_some(before)
}

/// TU582. A missing field, a sparse row, a group or even a
/// uniform nonzero change makes this an input to be retained.
pub(in crate::engine::tubebench) fn reconstruct(
    saved: &[u8],
    table: &Node,
    cam: &TubeCam,
    shifts: &mut Offsets,
    origin: Option<f64>,
) -> Option<String> {
    let start = origin?;
    if table.text_at("versione") != "0.0.0.3"
        || table.at("bend/type")?.text.trim() != "0"
        || shifts.group_origin_mm.is_none()
        || shifts.rows != cam.contours.len()
        || shifts.checked_roles != shifts.rows
        || shifts
            .cuts
            .iter()
            .any(|row| row.requested_x_mm != 0. || row.requested_a_deg != Some(0.) || row.trim_from_cut.is_some())
    {
        return None;
    }
    let retained = prefix(saved)?;
    let generated = body(cam, start).ok()?;
    let original = &saved[retained.len()..];
    let first = generated
        .as_bytes()
        .iter()
        .zip(original)
        .position(|(x, y)| x != y)
        .or_else(|| (generated.len() != original.len()).then_some(generated.len().min(original.len())));
    shifts.initial = Some(Initial {
        status: if first.is_none() { "match" } else { "different" },
        origin_mm: start,
        rows: cam.contours.len(),
        retained_prefix_bytes: retained.len(),
        generated_bytes: generated.len(),
        first_different_line: first.map(|at| 1 + original[..at].iter().filter(|&&x| x == b'\n').count()),
    });
    Some(format!("{retained}{generated}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubecam::{CamContour, geo};
    fn sample() -> TubeCam {
        let mut cam = TubeCam { length: 100., x_max_iso: 100., end_left: 1, end_right: 1, ..Default::default() };
        for (kind, x, segment) in [(geo::TRIM, 100., 0), (geo::OPEN, 48., 88), (geo::TRIM, 0., 0)] {
            cam.contours.push(CamContour { kind, xmin: x, xmax: x, segment, ..Default::default() });
        }
        cam
    }
    #[test]
    fn the_group_uses_drawing_positions_and_even_thousandths() {
        let mut c = sample();
        for (x, label) in [(-1.5865, "-1.586"), (-1.5875, "-1.588"), (-0.0001, "0"), (0., "0"), (-2.75, "-2.75")] {
            let xml = body(&c, x).unwrap();
            assert!(xml.contains(&format!("<xStart>{label}</xStart>")), "{xml}");
            let list = xml.lines().map(str::trim).filter(|v| v.starts_with("<trim>")).collect::<Vec<_>>();
            assert_eq!(list, ["<trim>2</trim>", "<trim>0</trim>", "<trim>1</trim>"]);
        }
        c.contours[1].xmin = -80.;
        assert!(body(&c, 0.).is_err());
        c.contours[1].xmin = -48.;
        assert!(body(&c, 0.).is_ok());
        c.contours[1].trims_missing = 1;
        assert!(body(&c, 0.).is_err());
    }
    #[test]
    fn a_preamble_cannot_hide_an_earlier_or_alternate_body() {
        for xml in
            ["<x/>\n<geoOffsets>", "<!--a--><!--b--><geoOffsets>", "<?xml x<?a?><geoOffsets>", "<!--<geoOffsets>-->"]
        {
            assert!(prefix(xml.as_bytes()).is_none());
        }
        let base = "<?xml version=\"1.0\"?>\r\n<!--Demo-->\r\n";
        assert_eq!(prefix(format!("{base}<geoOffsets>").as_bytes()), Some(base));
    }
}
