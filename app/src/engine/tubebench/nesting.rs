//! TL189, TU56. A part's nesting record describes nominal ends. It is
//! independent of the program text and of a multi-part BPX bar layout.
use super::{
    bpf,
    input::Input,
    tubecam::{self, Node, TubeCam, geo},
};
use serde::Serialize;
pub(crate) mod ends;
mod profile;
mod span;

pub(super) const BLOCK: &str = "0.3.0.0";
/// Estimated from the shorter decimal fields on the original nesting record.
pub const WINDOW: f64 = 0.005;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Check {
    pub status: &'static str,
    pub lengths_match: bool,
    pub error: Option<String>,
    pub record: Option<Record>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Record {
    pub drawing_mm: f64,
    /// TL337. Span of the printed geometry limits, retained under its
    /// original report key. Zero is possible with only a separation.
    pub cut_span_mm: f64,
    /// TU831. Independent limits at the true long points, when those
    /// lie beyond the outside cutting stations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plane_limits_mm: Option<[f64; 2]>,
    pub cut_limits_mm: [f64; 2],
    pub from_mm: f64,
    pub to_mm: f64,
    pub separation: End,
    pub start: End,
    pub reversed: bool,
    pub weld_degrees: f64,
    pub offset_x_mm: f64,
    pub offset_degrees: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct End {
    pub kind: &'static str,
    pub cut: Option<usize>,
    pub x_range_mm: [f64; 2],
    pub shape_samples: usize,
    pub profile: Option<profile::Comparison>,
    pub common_cut: bool,
    /// Saved inner limit minus the raw CAM bounding limit. A doubled
    /// back cut can have a different box and a matching envelope.
    pub inner_difference_mm: f64,
}

fn child<'a>(n: &'a Node, name: &str) -> Result<&'a Node, String> {
    let mut children = n.kids.iter().filter(|v| v.tag == name);
    let Some(one) = children.next() else { return Err(format!("Missing {name} in the part's nesting record.")) };
    if children.next().is_some() {
        return Err(format!("Duplicate {name} in the part's nesting record."));
    }
    Ok(one)
}

fn number(n: &Node, name: &str) -> Result<f64, String> {
    let field = child(n, name)?;
    field
        .text
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && field.kids.is_empty())
        .ok_or_else(|| format!("Invalid number in nesting field {name}."))
}

fn check(n: &Node, name: &str, expected: f64, tol: f64) -> Result<f64, String> {
    let v = number(n, name)?;
    if (v - expected).abs() > tol {
        return Err(format!(
            "Nesting {} {name} is {v}, expected {expected} from CAM. Check the part and target.",
            n.tag
        ));
    }
    Ok(v)
}

fn samples(
    n: &Node,
    lo: f64,
    hi: f64,
    cut: &tubecam::CamContour,
    high: bool,
    wall: f64,
) -> Result<profile::Comparison, String> {
    if n.child("Values").is_none() {
        return profile::limits_only(cut, high, wall, [lo, hi]);
    }
    let values = child(n, "Values")?;
    let mut saved = [None; 360];
    let mut previous = 0;
    let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
    if values.attr("n") != Some("360")
        || values.attrs.iter().filter(|(key, _)| key == "n").count() != 1
        || values.kids.is_empty()
        || values.kids.len() > 360
    {
        return Err("A shaped end needs a nonempty series with 360 available positions.".into());
    }
    for v in &values.kids {
        let id = v.attr("id").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
        let finite = |x: &str| x.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        let x = finite(&v.text).ok_or("Invalid shaped end position.")?;
        if v.tag != "Val"
            || !v.kids.is_empty()
            || !(1..=360).contains(&id)
            || id <= previous
            || ["id", "Ang"].iter().any(|&key| v.attrs.iter().filter(|(k, _)| k == key).count() != 1)
        {
            return Err("Check that the shaped end positions are unique and ordered from 1 to 360.".into());
        }
        previous = id;
        let tilt = v.attr("Ang").and_then(finite).ok_or("Invalid shaped end angle.")?;
        if tilt.abs() > 90. {
            return Err("The saved end tilt is outside −90° to 90°.".into());
        }
        saved[id - 1] = Some((x, tilt));
        min = min.min(x);
        max = max.max(x);
    }
    if (min - lo).abs() > WINDOW || (max - hi).abs() > WINDOW {
        return Err("The shaped end samples disagree with the nesting limits.".into());
    }
    Ok(profile::compare(cut, high, wall, &saved))
}

fn end(n: &Node, cam: &TubeCam, high: bool, outer: f64) -> Result<End, String> {
    let expected = if high { cam.end_right } else { cam.end_left };
    check(n, "Type", expected as f64, 0.0)?;
    let kind = match expected {
        1 => "square",
        2 => "shaped",
        3 if high => "stock trim",
        _ => return Err("Unknown nesting end type. Check the CAM end treatments.".into()),
    };
    let index = if high { usize::from(expected != 3) } else { cam.contours.len() };
    check(n, "Geo", index as f64, 0.0)?;
    let a = number(n, "XMin")?;
    let b = number(n, "XMax")?;
    let departure = if high { b - outer } else { outer - a };
    if a > b || (expected != 2 && (departure.abs() > WINDOW || b - a > WINDOW)) {
        return Err(format!("The {} end does not meet the stock limit.", if high { "start" } else { "separation" }));
    }
    let inner_difference_mm = if index == 0 {
        0.0
    } else {
        let g = cam.contours.get(index - 1).ok_or("Missing contour for a nesting end.")?;
        if !matches!(g.kind, geo::TRIM | geo::OPEN_EDGE)
            || ((if high { g.xmax } else { g.xmin }) - outer).abs() > WINDOW
        {
            return Err(format!("Nesting cut {index} does not match the outer end of the part."));
        }
        if high { a - g.xmin } else { b - g.xmax }
    };
    let common_cut = n.child("CommonCut").is_some();
    if common_cut {
        let info = child(n, "CommonCut")?;
        if child(info, "Code")?.text.trim().is_empty() {
            return Err("Missing common-cut code.".into());
        }
        for field in ["Ang", "Gain", "OffN", "OffX"] {
            number(info, field)?;
        }
    }
    let (shape_samples, profile) = if expected == 2 {
        let check = samples(n, a, b, &cam.contours[index - 1], high, cam.wall)?;
        // TL477. A tilted tool can put the far wall outside the
        // programmed X limits. Require the actual signed correction.
        if departure.abs() > WINDOW {
            if departure < 0. || departure > check.max_shift_mm + WINDOW || check.error.is_some() {
                return Err("The tilted end does not meet its calculated wall limit.".into());
            }
            let projection = profile::project(&cam.contours[index - 1], high, cam.wall, true)?;
            let calculated = projection.limits();
            if [a, b] != calculated.map(ends::six) {
                return Err("The saved end limits disagree with the tilted wall.".into());
            }
        }
        (n.child("Values").map_or(0, |v| v.kids.len()), Some(check))
    } else {
        if n.child("Values").is_some() {
            return Err("Unexpected shaped end samples on a straight end.".into());
        }
        (0, None)
    };
    Ok(End {
        kind,
        cut: (index > 0).then_some(index),
        x_range_mm: [a, b],
        shape_samples,
        profile,
        common_cut,
        inner_difference_mm,
    })
}

fn parse(root: &Node, cam: &TubeCam, bounds: [f64; 4]) -> Result<Record, String> {
    if root.tag != "nesting" || root.attr("version") != Some("1.0") {
        return Err("Choose a version 1.0 part nesting record.".into());
    }
    if cam.cam_inch {
        return Err("Nesting comparisons need metric CAM. Check the lengths and units separately.".into());
    }
    let [lo, hi, lo_geo, hi_geo] = bounds;
    // TL337. Geometry and cutting limits may differ by less than a
    // thousandth. The short record has separate fields for the two.
    let from_mm = check(root, "XMin", lo_geo, WINDOW)?;
    let to_mm = check(root, "XMax", hi_geo, WINDOW)?;
    let cut_limits_mm = [check(root, "XCutMin", lo, WINDOW)?, check(root, "XCutMax", hi, WINDOW)?];
    let drawing_mm = check(root, "DrawLen", cam.length, WINDOW)?;
    let cut_span_mm = check(root, "Length", ends::six(hi_geo) - ends::six(lo_geo), WINDOW)?;
    // TL189. A bar trim may supply the front edge. In that case the
    // high limit is the furthest feature, even on a blank with no holes.
    if drawing_mm <= 0.0
        || cut_span_mm < 0.0
        || from_mm > to_mm
        || cut_limits_mm[0] > cut_limits_mm[1]
        || cam.length + WINDOW < hi - lo
        || (to_mm - from_mm - cut_span_mm).abs() > WINDOW
        || cam.contours.is_empty()
    {
        return Err("Check the drawing length and programmed span in the nesting record.".into());
    }
    let min = cam.contours.iter().map(|g| g.xmin).fold(f64::INFINITY, f64::min);
    let max = cam.contours.iter().map(|g| g.xmax).fold(f64::NEG_INFINITY, f64::max);
    if (min - lo).abs() > WINDOW || (max - hi).abs() > WINDOW {
        return Err("The programmed span disagrees with the limits of the individual cuts.".into());
    }
    check(root, "PartType", cam.part_kind as f64, 0.0)?;
    let reversed = match number(root, "Reversed")? {
        0.0 => false,
        1.0 => true,
        _ => return Err("Unknown reversal in the nesting record.".into()),
    };
    let plane_limits_mm = if cam.end_right != 3 && (cam.length - (hi - lo)).abs() > WINDOW {
        Some(span::limits(cam, [lo, hi])?)
    } else {
        None
    };
    Ok(Record {
        from_mm,
        plane_limits_mm,
        to_mm,
        drawing_mm,
        cut_span_mm,
        cut_limits_mm,
        separation: end(child(root, "Trim1")?, cam, false, lo)?,
        start: end(child(root, "Trim2")?, cam, true, if cam.end_right == 3 { hi_geo } else { hi })?,
        reversed,
        weld_degrees: number(root, "WeldAngle")?,
        offset_x_mm: number(root, "OffsetX")?,
        offset_degrees: number(root, "OffsetA")?,
    })
}

impl Check {
    pub(super) fn for_input(input: &Input<'_>) -> Self {
        if !input.has(BLOCK) {
            return Self { status: "missing", ..Default::default() };
        }
        let mut check = input
            .source_nesting
            .clone()
            .unwrap_or_else(|| Self::drawing(input.bytes, &input.cam, input.original_bounds));
        if input.offsets.applied && check.lengths_match {
            let prior = check.error.take().map(|e| format!("{e} ")).unwrap_or_default();
            check.status = "review";
            check.error = Some(format!(
                "{prior}The nesting dimensions match the original drawing. Check the corrected cuts and bar clearance separately."
            ));
        }
        check
    }

    pub(super) fn drawing(bytes: &[u8], cam: &TubeCam, bounds: [f64; 4]) -> Self {
        let result = bpf::block(bytes, BLOCK)
            .and_then(|bytes| tubecam::parse_xml(&bpf::xml_text(&bytes)))
            .and_then(|root| parse(&root, cam, bounds));
        let record = match result {
            Ok(v) => v,
            Err(error) => return Self { status: "unverified", error: Some(error), ..Default::default() },
        };
        let mut reasons = Vec::new();
        for (name, end) in [("Start", &record.start), ("Separation", &record.separation)] {
            if let Some(check) = &end.profile {
                if let Some(error) = &check.error {
                    reasons.push(format!("{name} {error}"));
                }
            } else if end.inner_difference_mm.abs() > WINDOW {
                reasons.push(format!("{name} inner limit differs by {:.4} mm.", end.inner_difference_mm.abs()));
            }
        }
        if record.reversed || record.weld_degrees != 0.0 || record.offset_x_mm != 0.0 || record.offset_degrees != 0.0 {
            reasons.push("Check the saved weld orientation, reversal or offsets separately.".into());
        }
        let ok = reasons.is_empty();
        Self {
            status: if ok { "match" } else { "review" },
            lengths_match: true,
            error: (!ok).then(|| reasons.join(" ")),
            record: Some(record),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubebench::demo;

    const BLANK: &str = r#"<nesting version="1.0">
      <PartType>1</PartType><DrawLen>300</DrawLen><Length>0</Length>
      <XMin>0</XMin><XMax>0</XMax><XCutMin>0</XCutMin><XCutMax>0</XCutMax>
      <Reversed>0</Reversed><WeldAngle>0</WeldAngle><OffsetX>0</OffsetX><OffsetA>0</OffsetA>
      <Trim1><Type>1</Type><Geo>1</Geo><XMin>0</XMin><XMax>0</XMax></Trim1>
      <Trim2><Type>3</Type><Geo>0</Geo><XMin>0</XMin><XMax>0</XMax></Trim2>
    </nesting>"#;
    const SHAPED: &str = r#"<nesting version="1.0">
      <PartType>2</PartType><DrawLen>300</DrawLen><Length>300</Length>
      <XMin>0</XMin><XMax>300</XMax><XCutMin>0</XCutMin><XCutMax>300</XCutMax>
      <Reversed>0</Reversed><WeldAngle>0</WeldAngle><OffsetX>0</OffsetX><OffsetA>0</OffsetA>
      <Trim1><Type>1</Type><Geo>2</Geo><XMin>0</XMin><XMax>0</XMax></Trim1>
      <Trim2><Type>2</Type><Geo>1</Geo><XMin>290</XMin><XMax>300</XMax>
        <Values n="360"><Val id="1" Ang="0">290</Val><Val id="360" Ang="0">300</Val></Values>
        <CommonCut><Code>DEMO</Code><Ang>0</Ang><Gain>2</Gain><OffN>0</OffN><OffX>0</OffX></CommonCut>
      </Trim2>
    </nesting>"#;

    fn compare(record: &str, shaped: bool) -> Check {
        let xml = demo::cam_xml();
        let b = bpf::test_file(&[
            ("0.1.0.0", xml.as_bytes()),
            ("1.2.1.1", demo::MACHINE_INI.as_bytes()),
            (BLOCK, record.as_bytes()),
        ]);
        let mut input = Input::read(&b, None).unwrap();
        let cam = &mut input.cam;
        cam.end_left = 1;
        cam.end_right = if shaped { 2 } else { 3 };
        cam.part_kind = if shaped { 2 } else { 1 };
        let g = &mut cam.contours[0];
        g.kind = geo::TRIM;
        g.xmin = 0.0;
        g.xmax = 0.0;
        if shaped {
            let mut start = g.clone();
            start.xmin = 290.0;
            start.xmax = 300.0;
            let points = [0., 90., 180., 270., 358., 359., 0.]
                .into_iter()
                .map(|deg: f64| {
                    let (s, c) = deg.to_radians().sin_cos();
                    let x = if deg == 359. { 300. } else { 290. };
                    tubecam::CamPoint { p: [x, -30. * s, 30. * c], v: [0., 0., 1.], ..Default::default() }
                })
                .collect();
            start.faces = vec![tubecam::CamFace { kind: tubecam::face::CUT, points, ..Default::default() }];
            cam.contours.insert(0, start);
            input.original_bounds = [0.0, 300.0, 0.0, 300.0];
        } else {
            input.original_bounds = [0.0; 4];
        }
        Check::for_input(&input)
    }

    #[test]
    fn a_blank_has_length_even_when_the_only_cut_is_at_zero() {
        let v = compare(BLANK, false);
        assert_eq!(v.status, "match", "{v:?}");
        let r = v.record.unwrap();
        assert_eq!((r.drawing_mm, r.cut_span_mm), (300., 0.));
        assert_eq!((r.start.cut, r.separation.cut), (None, Some(1)));
        for invalid in [
            BLANK.replace("<Length>0", "<Length>300"),
            BLANK.replace("DrawLen>300", "DrawLen>0"),
            BLANK.replace("XCutMin>0", "XCutMin>2"),
            BLANK.replace("Geo>0", "Geo>1"),
            BLANK.replace("PartType>1", "PartType>2"),
            BLANK.replace("<OffsetX>", "<OffsetX>0</OffsetX><OffsetX>"),
        ] {
            assert_eq!(compare(&invalid, false).status, "unverified", "{invalid}");
        }
    }

    #[test]
    fn shaped_end_samples_must_be_unique_and_match_their_own_extrema() {
        let v = compare(SHAPED, true);
        assert_eq!(v.status, "match", "{v:?}");
        let r = v.record.unwrap().start;
        assert!(r.common_cut && r.shape_samples == 2 && r.cut == Some(1));
        assert_eq!(r.profile.unwrap().positions_checked, 360);
        let interior = SHAPED.replace("<Val id=\"360\"", "<Val id=\"180\" Ang=\"0\">295</Val><Val id=\"360\"");
        assert_eq!(compare(&interior, true).status, "review");
        let changed_tool = compare(&SHAPED.replace("Ang=\"0\"", "Ang=\"0.001\""), true);
        assert_eq!(changed_tool.status, "review");
        assert!(changed_tool.error.unwrap().contains("tilt"));
        let diff = compare(&SHAPED.replace("290", "290.6"), true);
        assert!(diff.lengths_match && diff.status == "review");
        assert!(diff.error.unwrap().contains("0.6000"));
        assert_eq!(compare(&SHAPED.replace("WeldAngle>0", "WeldAngle>90"), true).status, "review");
        for invalid in [
            SHAPED.replace("id=\"360\"", "id=\"1\""),
            SHAPED.replace("id=\"1\"", "id=\"0\""),
            SHAPED.replace(">290</Val>", ">291</Val>"),
            SHAPED.replace("Ang=\"0\"", "Ang=\"NaN\""),
            SHAPED.replace("Ang=\"0\"", "Ang=\"-91\""),
            SHAPED.replace("Ang=\"0\"", ""),
            SHAPED.replace("Ang=\"0\"", "Ang=\"0\" Ang=\"4\""),
            SHAPED.replace("n=\"360\"", "n=\"360\" n=\"360\""),
            SHAPED.replace("n=\"360\"", "n=\"1\""),
            SHAPED.replace("Gain>2", "Gain>inf"),
        ] {
            assert_eq!(compare(&invalid, true).status, "unverified", "{invalid}");
        }
    }
}
