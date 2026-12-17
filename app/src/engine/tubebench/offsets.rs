//! TL187, TU49. The placement on a bar and the corrections to individual
//! cut paths are independent. Use the original low-X cut as the datum.
use super::tubecam::{CamContour, CamPoint, Node, TubeCam, geo};
use serde::Serialize;
use std::collections::BTreeMap;
pub(super) mod initial;

// TU347–349. One-based cut numbers throughout the review, including
// the row that supplies a gap and the final piece that controls a trim.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Offsets {
    pub table: bool,
    pub applied: bool,
    pub shifted_cuts: usize,
    pub x_mm: f64,
    pub a_deg: f64,
    pub rows: usize,
    pub checked_roles: usize,
    pub inferred_ends: usize,
    pub group_origin_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initial: Option<initial::Initial>,
    pub from_later: usize,
    pub missing_at_end: usize,
    pub ignored_turns: usize,
    pub datum_cut: Option<usize>,
    pub high_cut: Option<usize>,
    pub adjusted_high_cut: Option<usize>,
    pub before_x_mm: Option<[f64; 2]>,
    pub after_x_mm: Option<[f64; 2]>,
    pub moved_points: usize,
    pub wrapped_turns: usize,
    pub shifted_samples: usize,
    pub cuts: Vec<Correction>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Correction {
    pub cut: usize,
    pub role: &'static str,
    pub role_inferred: bool,
    pub role_checked: bool,
    pub row_for_cut: Option<usize>,
    pub trim_from_cut: Option<usize>,
    pub requested_x_mm: f64,
    pub requested_a_deg: Option<f64>,
    pub x_mm: f64,
    pub a_deg: f64,
    pub before_x_mm: [f64; 2],
    pub after_x_mm: [f64; 2],
    pub moved_points: usize,
    pub wrapped_turns: usize,
    pub rapid_ends: usize,
    pub sample_x_mm: Option<[f64; 2]>,
}

#[derive(Clone, Copy, Default)]
struct Row {
    source: Option<usize>,
    saved_role: Option<u8>,
    request_x: f64,
    request_a: Option<f64>,
    trim_from: Option<usize>,
    effective: Shift,
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Shift {
    x: f64,
    a: f64,
}

impl Shift {
    fn relative(self, base: Self) -> Result<Self, String> {
        let delta = Self { x: self.x - base.x, a: self.a - base.a };
        if !delta.x.is_finite() || !delta.a.is_finite() {
            return Err("The difference between two cut offsets is out of range.".into());
        }
        Ok(delta)
    }

    fn apply(self, p: &mut CamPoint) -> Result<(), String> {
        p.p[0] += self.x;
        if self.a != 0.0 {
            // Round only. Preserve the turned coordinates and inclination.
            // TL324. The correction itself is signed. A contact uses a
            // single turn, including when a correction crosses zero.
            p.a = (p.a.rem_euclid(360.0) - self.a).rem_euclid(360.0);
            let (s, c) = p.a.to_radians().sin_cos();
            p.p[1] = c * p.y2d + s * p.z2d;
            p.p[2] = -s * p.y2d + c * p.z2d;
            let [x, y, z] = p.v;
            let (sb, cb) = (x / (x * x + y * y + z * z).sqrt()).clamp(-1.0, 1.0).asin().sin_cos();
            p.v = [sb, s * cb, c * cb];
        }
        if !p.p.iter().chain(&p.v).all(|v| v.is_finite()) {
            return Err("A cut offset moves a point beyond the coordinate range.".into());
        }
        Ok(())
    }
}

fn id(n: &Node) -> Result<usize, String> {
    n.attr("id")
        .and_then(|v| v.trim().parse().ok())
        .ok_or_else(|| format!("Invalid {} id in the cut offset table.", n.tag))
}

// TL328–329. Earlier files identify a trim by its position. A later
// explicit end takes precedence over an earlier unlabelled candidate.
// Compare the separate table only after assigning the path roles.
fn trim_roles(cam: &TubeCam) -> Result<Vec<u8>, String> {
    let mut roles = Vec::with_capacity(cam.contours.len());
    for (i, c) in cam.contours.iter().enumerate() {
        if !(0..=3).contains(&c.trim_kind) {
            return Err(format!("Unknown trim role on cut {}. Check the saved CAM.", i + 1));
        }
        roles.push(c.trim_kind as u8);
    }
    let mut low = cam.end_left != 3 && !roles.contains(&1);
    let mut high = cam.end_right != 3 && !roles.contains(&2);
    for (role, c) in roles.iter_mut().zip(&cam.contours) {
        if *role != 0 || c.kind != geo::TRIM {
            continue;
        }
        if high && (c.xmax - cam.x_max_iso).abs() < 0.1 {
            *role = 2;
            high = false;
        }
        if low && (c.xmin - cam.x_min_iso).abs() < 0.1 {
            *role = 1;
            low = false;
        }
    }
    Ok(roles)
}

fn role_name(value: u8) -> &'static str {
    match value {
        1 => "Separation",
        2 => "Start",
        3 => "Intermediate trim",
        _ => "Feature",
    }
}

fn read(root: &Node, count: usize, round: bool) -> Result<(Vec<Row>, Option<f64>), String> {
    if root.tag != "geoOffsets"
        || root.children("versione").count() > 1
        || root.child("versione").is_some_and(|v| v.text.trim() != "0.0.0.3")
        || root.kids.iter().any(|v| !matches!(v.tag.as_str(), "bend" | "versione"))
    {
        return Err("Unknown cut offset table. Export a part with 0.0.0.3 offsets.".into());
    }
    let bend = root.child("bend").ok_or("The cut offset table has no group.")?;
    if root.children("bend").count() != 1 || id(bend)? != 0 {
        return Err("Only one straight stock group is supported for cut offsets (FEATURES TUB-32).".into());
    }
    for key in ["type", "xStart"] {
        if bend.children(key).count() > 1 {
            return Err(format!("Repeated {key} in the cut offset group. Check the offset file."));
        }
    }
    let origin = bend
        .child("xStart")
        .map(|n| {
            n.text
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or("Check the group origin in the cut offset table.")
        })
        .transpose()?;
    if let Some(t) = bend.child("type")
        && t.text.trim() != "0"
    {
        return Err("Unknown cut correction group type. Export a type 0 group for straight stock.".into());
    }
    let mut rows = vec![Row::default(); count];
    let mut next = 0;
    for row in &bend.kids {
        // Group origin is descriptive. It can be nonzero on unadjusted parts.
        if matches!(row.tag.as_str(), "type" | "xStart") && row.kids.is_empty() {
            continue;
        }
        if row.tag != "geometria" {
            return Err("Unexpected entry in the cut offset table. Export the part again.".into());
        }
        let i = id(row)?;
        if i < next || i >= count {
            return Err(format!(
                "Cut offset id {i} is repeated, out of sequence or outside the part. Export the part again."
            ));
        }
        let value = |key: &str| -> Result<f64, String> {
            let mut fields = row.children(key);
            fields
                .next()
                .filter(|n| n.kids.is_empty() && fields.next().is_none())
                .and_then(|n| n.text.trim().parse::<f64>().ok())
                .filter(|x| x.is_finite())
                .ok_or_else(|| format!("Missing, repeated or invalid {key} offset on cut {}.", i + 1))
        };
        // The next recorded correction fills a gap. A missing suffix stays at zero.
        let x = value("dX")?;
        let a = if round || row.child("dA").is_some() { Some(value("dA")?) } else { None };
        if row.kids.iter().any(|n| !matches!(n.tag.as_str(), "dX" | "dA" | "trim")) {
            return Err(format!("Unknown correction on cut {}. Check the offset format before posting.", i + 1));
        }
        rows[next..=i].fill(Row {
            source: Some(i + 1),
            saved_role: None,
            request_x: x,
            request_a: a,
            trim_from: None,
            effective: Shift { x, a: if round { a.unwrap_or(0.) } else { 0. } },
        });
        if row.child("trim").is_some() {
            let role = value("trim")?;
            if role.fract() != 0. || !(0.0..=3.).contains(&role) {
                return Err(format!("Unknown trim role in the offset table on cut {}.", i + 1));
            }
            // A role describes its own cut. Only the numbers fill gaps.
            rows[i].saved_role = Some(role as u8);
        }
        next = i + 1;
    }
    Ok((rows, origin))
}

// The last piece of a split trim controls all the pieces. Its extent for
// selecting the end cuts includes the pieces that have already been cut.
fn end_cuts(cam: &TubeCam, rows: &mut [Row]) -> Result<(usize, usize, usize), String> {
    let mut groups: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    let mut bounds: Vec<_> = cam.contours.iter().map(|c| (c.xmin, c.xmax)).collect();
    for (i, c) in cam.contours.iter().enumerate() {
        if c.trim_kind == 0 || c.trim_id <= 0 {
            continue;
        }
        let group = groups.entry(c.trim_id).or_default();
        if let Some(&prev) = group.last() {
            if cam.contours[prev].trims_missing.checked_sub(1) != Some(c.trims_missing) {
                return Err("The split trim sequence is incomplete. Check the CAM before applying cut offsets.".into());
            }
        }
        group.push(i);
        if c.trims_missing == 0 {
            for &j in group.iter() {
                if i != j {
                    rows[j].effective = rows[i].effective;
                    rows[j].trim_from = Some(i + 1);
                }
                bounds[i].0 = bounds[i].0.min(bounds[j].0);
                if c.kind != geo::TRIM {
                    bounds[i].1 = bounds[i].1.max(bounds[j].1);
                }
            }
        }
    }
    if groups.values().any(|g| g.last().is_some_and(|&i| cam.contours[i].trims_missing != 0)) {
        return Err("A split trim has no final cut. Export all trim pieces with their offsets.".into());
    }
    let ends = |moved: bool| {
        let dx = |i: usize| if moved { rows[i].effective.x } else { 0.0 };
        let (mut lo, mut hi) = (0, 0);
        for i in 1..bounds.len() {
            if bounds[i].0 + dx(i) < bounds[lo].0 + dx(lo) {
                lo = i;
            }
            if bounds[i].1 + dx(i) > bounds[hi].1 + dx(hi) {
                hi = i;
            }
        }
        (lo, hi)
    };
    let (lo, hi) = ends(false);
    let (new_lo, new_hi) = ends(true);
    if lo != new_lo || (hi != new_hi && (cam.end_right != 3 || cam.part_kind == 99)) {
        return Err(
            "The cut offsets change which cut defines a required end. Check the nest and regenerate the offsets."
                .into(),
        );
    }
    Ok((lo, hi, new_hi))
}

fn move_cut(c: &mut CamContour, d: Shift) -> Result<(), String> {
    for centre in [&mut c.barycentre, &mut c.bary_out, &mut c.bary_out_se] {
        centre[0] += d.x;
        if d.a != 0.0 {
            let (s, co) = d.a.to_radians().sin_cos();
            let [_, y, z] = *centre;
            centre[1] = co * y - s * z;
            centre[2] = s * y + co * z;
        }
    }
    c.xmin = f64::INFINITY;
    c.xmax = f64::NEG_INFINITY;
    c.xmin_geo = c.xmin;
    c.xmax_geo = c.xmax;
    for f in &mut c.faces {
        f.xmin = f64::INFINITY;
        f.xmax = f64::NEG_INFINITY;
        for p in std::iter::once(&mut f.start).chain(&mut f.points) {
            d.apply(p)?;
            f.xmin = f.xmin.min(p.p[0]);
            f.xmax = f.xmax.max(p.p[0]);
        }
        c.xmin = c.xmin.min(f.xmin);
        c.xmax = c.xmax.max(f.xmax);
        if !f.is_lead_in() && !f.is_exit() {
            c.xmin_geo = c.xmin_geo.min(f.xmin);
            c.xmax_geo = c.xmax_geo.max(f.xmax);
        }
    }
    Ok(())
}

pub(super) fn apply(cam: &mut TubeCam, table: &Node) -> Result<Offsets, String> {
    let count = cam.contours.len();
    if count == 0 || cam.rapids.len() != count + 1 {
        return Err("Check the cuts and the travel between them before applying corrections.".into());
    }
    let round = cam.section == 1;
    let (mut rows, origin) = read(table, count, round)?;
    let roles = trim_roles(cam)?;
    for (i, row) in rows.iter().enumerate() {
        if let Some(code) = row.saved_role
            && roles[i] != code
        {
            return Err(format!(
                "Cut {} has conflicting trim roles. The offset table says {} and the path says {}. Export the matching CAM and cut corrections together.",
                i + 1,
                role_name(code),
                role_name(roles[i])
            ));
        }
    }
    let mut result = Offsets {
        table: true,
        group_origin_mm: origin,
        before_x_mm: Some([cam.x_min_iso, cam.x_max_iso]),
        applied: rows.windows(2).any(|v| v[0].effective != v[1].effective),
        cuts: Vec::with_capacity(count),
        ..Default::default()
    };
    let base = if result.applied {
        let (lo, hi, adjusted) = end_cuts(cam, &mut rows)?;
        let base = rows[lo].effective;
        let span = rows[hi].effective.relative(base)?;
        result.datum_cut = Some(lo + 1);
        result.high_cut = Some(hi + 1);
        result.adjusted_high_cut = Some(adjusted + 1);
        result.x_mm = span.x;
        result.a_deg = span.a;
        base
    } else {
        rows[0].effective
    };
    for (i, (c, row)) in cam.contours.iter_mut().zip(rows).enumerate() {
        match row.source {
            None => result.missing_at_end += 1,
            Some(n) if n != i + 1 => result.from_later += 1,
            _ => result.rows += 1,
        }
        if !round && row.request_a.is_some_and(|a| a != 0.) {
            result.ignored_turns += 1;
        }
        let d = row.effective.relative(base)?;
        let inferred = roles[i] != 0 && c.trim_kind == 0;
        result.checked_roles += usize::from(row.saved_role.is_some());
        result.inferred_ends += usize::from(inferred);
        let mut report = Correction {
            role: role_name(roles[i]),
            role_inferred: inferred,
            role_checked: row.saved_role.is_some(),
            cut: i + 1,
            row_for_cut: row.source,
            trim_from_cut: row.trim_from,
            requested_x_mm: row.request_x,
            requested_a_deg: row.request_a,
            x_mm: d.x,
            a_deg: d.a,
            before_x_mm: [c.xmin, c.xmax],
            ..Default::default()
        };
        if d != Shift::default() {
            // TL326–327. The two travel endpoints follow the moved
            // cut. Only the first height sample follows its X shift.
            for f in &c.faces {
                report.moved_points += 1 + f.points.len();
                if d.a != 0. {
                    report.wrapped_turns += std::iter::once(&f.start)
                        .chain(&f.points)
                        .filter(|p| !(0.0..360.0).contains(&(p.a.rem_euclid(360.0) - d.a)))
                        .count();
                }
            }
            move_cut(c, d)?;
            let first = c.faces.first().ok_or("A shifted cut has no faces. Regenerate its CAM.")?;
            let last = c.faces.last().unwrap();
            cam.rapids[i].end = Some(first.start.clone());
            cam.rapids[i + 1].start = Some(last.points.last().unwrap_or(&last.start).clone());
            report.rapid_ends = 2;
            if let Some(sample) = cam.rapids[i].sampling.first_mut() {
                let x = sample.p[0];
                let after = x + d.x;
                if !after.is_finite() {
                    return Err(format!("The correction on cut {} puts its height sample out of range.", i + 1));
                }
                sample.p[0] = after;
                report.sample_x_mm = Some([x, after]);
                result.shifted_samples += usize::from(d.x != 0.);
            }
            result.shifted_cuts += 1;
            result.moved_points += report.moved_points;
            result.wrapped_turns += report.wrapped_turns;
        }
        report.after_x_mm = [c.xmin, c.xmax];
        result.cuts.push(report);
    }
    if result.applied {
        cam.update_bounds();
    }
    result.after_x_mm = Some([cam.x_min_iso, cam.x_max_iso]);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::super::{demo, tubecam};
    use super::*;

    fn part() -> TubeCam {
        let mut cam = tubecam::from_xml(&demo::two_holes()).unwrap();
        let mut third = cam.contours[1].clone();
        move_cut(&mut third, Shift { x: 100.0, a: 0.0 }).unwrap();
        cam.contours.push(third);
        cam.rapids.push(Default::default());
        cam
    }
    fn xml(rows: &[(usize, f64, f64)]) -> Node {
        let mut text = String::from("<geoOffsets><bend id=\"0\">");
        for &(i, x, a) in rows {
            text.push_str(&format!("<geometria id=\"{i}\"><dX>{x}</dX><dA>{a}</dA></geometria>"));
        }
        text.push_str("</bend></geoOffsets>");
        tubecam::parse_xml(&text).unwrap()
    }

    #[test]
    fn the_display_uses_one_turn_but_keeps_signed_machine_differences() {
        for (turn, stored) in [(90., 270.), (360., 0.), (-450., 90.), (1080., 0.), (-720.125, 0.125)] {
            let mut cam = part();
            cam.section = 1;
            cam.rapids[1].sampling = vec![cam.contours[1].faces[0].start.clone(); 2];
            let before = cam.rapids[1].sampling.clone();
            let r = apply(&mut cam, &xml(&[(0, 1., 0.), (1, 3., turn), (2, 1., turn)])).unwrap();
            let moved = &r.cuts[1];
            assert_eq!(moved.rapid_ends, 2);
            assert_eq!(moved.sample_x_mm, Some([150., 152.]));
            assert_eq!(cam.rapids[1].sampling[1], before[1]);
            assert_eq!(cam.rapids[1].sampling[0].a, before[0].a);
            assert!(moved.wrapped_turns > 0);
            assert_eq!(r.shifted_samples, 1);
            assert_eq!((r.x_mm, r.a_deg), (0., turn));
            assert_eq!((r.datum_cut, r.high_cut, r.adjusted_high_cut), (Some(1), Some(3), Some(3)));
            for c in cam.contours.iter().skip(1) {
                for p in c.faces.iter().flat_map(|f| std::iter::once(&f.start).chain(&f.points)) {
                    assert!((p.a - stored).abs() < 1e-8);
                }
            }
        }
    }

    #[test]
    fn a_sparse_table_only_inherits_values_and_reports_a_missing_suffix() {
        let mut c = part();
        let t = "<geoOffsets><bend id=\"0\"><geometria id=\"1\"><trim>0</trim><dX>3</dX><dA>5</dA></geometria><xStart>10</xStart></bend></geoOffsets>";
        let r = apply(&mut c, &tubecam::parse_xml(t).unwrap()).unwrap();
        assert_eq!((r.rows, r.from_later, r.missing_at_end, r.checked_roles, r.ignored_turns), (1, 1, 1, 1, 2));
        assert_eq!(r.group_origin_mm, Some(10.));
        assert_eq!(r.cuts[0].row_for_cut, Some(2));
        assert_eq!(r.cuts[1].row_for_cut, Some(2));
        assert_eq!(r.cuts[2].row_for_cut, None);
        assert!(!r.cuts[0].role_checked && r.cuts[1].role_checked);
        assert_eq!(r.cuts[0].requested_a_deg, Some(5.));
        assert_eq!((r.cuts[2].x_mm, r.cuts[2].a_deg), (-3., 0.));
        assert_eq!(r.cuts[2].after_x_mm, [242., 252.]);
        for (key, replacement) in [
            ("<trim>0</trim>", "<trim>1</trim>"),
            ("<trim>0</trim>", "<trim>0</trim><trim>1</trim>"),
            ("<trim>0</trim>", "<trim>1.5</trim>"),
            ("<trim>0</trim>", "<trim>4</trim>"),
            ("<dA>5</dA>", "<dA>NaN</dA>"),
            ("<dA>5</dA>", "<dZ>1</dZ>"),
            ("<xStart>10</xStart>", "<xStart>1</xStart><xStart>2</xStart>"),
            ("<xStart>10</xStart>", "<xStart>bad</xStart>"),
            ("<xStart>10</xStart>", "<type>1</type>"),
        ] {
            let mut cam = part();
            let copy = cam.contours.clone();
            assert!(
                apply(&mut cam, &tubecam::parse_xml(&t.replace(key, replacement)).unwrap()).is_err(),
                "{replacement}"
            );
            assert_eq!(copy, cam.contours);
        }
    }

    #[test]
    fn end_roles_use_explicit_designations_before_proximity() {
        let mut c = part();
        c.end_left = 1;
        c.end_right = 1;
        c.x_min_iso = 0.;
        c.x_max_iso = 300.;
        for g in &mut c.contours {
            g.kind = geo::TRIM;
        }
        c.contours[0].xmin = 0.1;
        c.contours[2].xmax = 299.901;
        assert_eq!(trim_roles(&c).unwrap(), [0, 0, 2]);
        c.contours[0].xmin = 0.099;
        assert_eq!(trim_roles(&c).unwrap(), [1, 0, 2]);
        c.contours[1].trim_kind = 1;
        assert_eq!(trim_roles(&c).unwrap(), [0, 1, 2]);
        c.end_right = 3;
        assert_eq!(trim_roles(&c).unwrap(), [0, 1, 0]);
        c.end_right = 1;
        c.contours[2].kind = geo::OPEN;
        assert_eq!(trim_roles(&c).unwrap(), [0, 1, 0]);
        c.contours[1].trim_kind = 0;
        c.contours[0].xmax = 300.;
        assert_eq!(trim_roles(&c).unwrap(), [1, 0, 0]);
    }

    #[test]
    fn split_trim_can_cancel_every_correction_after_the_flag_was_decided() {
        let mut cam = part();
        for (i, c) in cam.contours.iter_mut().enumerate().skip(1) {
            c.trim_kind = 2;
            c.trim_id = 4;
            c.trims_missing = 2 - i as i64;
        }
        let r = apply(&mut cam, &xml(&[(0, 0., 0.), (1, 9., 0.), (2, 0., 0.)])).unwrap();
        assert!(r.applied);
        assert_eq!(r.shifted_cuts, 0);
        assert_eq!(r.cuts[1].trim_from_cut, Some(3));
        assert_eq!((r.cuts[1].requested_x_mm, r.cuts[1].x_mm), (9., 0.));
        assert_eq!(r.cuts[1].rapid_ends, 0);
        assert_eq!(r.cuts[2].trim_from_cut, None);
    }

    #[test]
    fn a_contour_can_overtake_the_original_high_cut_only_with_a_free_end() {
        let mut cam = part();
        cam.end_right = 3;
        cam.part_kind = 1;
        let r = apply(&mut cam, &xml(&[(0, 0., 0.), (1, 105., 0.)])).unwrap();
        assert_eq!((r.high_cut, r.adjusted_high_cut), (Some(3), Some(2)));
        assert_eq!(r.x_mm, 0.);
        assert_eq!(r.after_x_mm, Some([45., 260.]));
    }

    #[test]
    fn review_a_shifted_angle_against_the_original_nest_and_the_corrected_path() {
        use super::super::{fixture, review};
        let bytes = fixture::shifted_window();
        let p = review(&bytes, None).unwrap();
        let v = &p.verification;
        let o = &v.offsets;
        assert_eq!(o.checked_roles, 3);
        assert_eq!((o.datum_cut, o.high_cut, o.shifted_cuts), (Some(3), Some(1), 1));
        assert_eq!(o.cuts[1].before_x_mm, [200., 220.]);
        assert_eq!(o.cuts[1].after_x_mm, [203.5, 223.5]);
        assert_eq!((o.x_mm, o.a_deg, o.ignored_turns), (0., 0., 1));
        assert!(v.nesting.lengths_match, "{:?}", v.nesting);
        assert_eq!(v.nesting.status, "review");
        assert_eq!(v.nesting.record.as_ref().unwrap().cut_span_mm, 300.);
        assert!(v.verified(), "{:?} {:?}", v.outputs, v.indexes);
        assert!(p.drawing.is_none());
    }

    #[test]
    fn preserve_the_saved_turn_until_a_turn_correction_is_applied() {
        for a in [-360., 360., 720.] {
            let text = demo::two_holes().replace("<a>0</a>", &format!("<a>{a}</a>"));
            let mut cam = tubecam::from_xml(&text).unwrap();
            cam.section = 1;
            let before = cam.contours[0].faces[0].start.clone();
            assert_eq!(before.a, a);
            let r = apply(&mut cam, &xml(&[(0, 1., -15.), (1, 1., 75.)])).unwrap();
            assert_eq!(cam.contours[0].faces[0].start, before);
            assert_eq!(cam.contours[1].faces[0].start.a, 270.);
            assert_eq!(r.a_deg, 90.);
            assert_eq!(r.wrapped_turns, r.moved_points);
        }
    }

    #[test]
    fn round_adjustments_use_turned_coordinates_and_keep_the_tool_inclination() {
        let mut cam = part();
        cam.section = 1;
        cam.rapids[1].sampling.push(cam.contours[1].faces[0].start.clone());
        cam.contours[1].faces[0].start.v = [0.6, 0.0, 0.8];
        let r = apply(&mut cam, &xml(&[(0, 3.0, 45.0), (1, 8.0, 135.0), (2, 4.0, -45.0)])).unwrap();
        assert_eq!((r.x_mm, r.a_deg, r.shifted_cuts), (1.0, -90.0, 2));
        let p = cam.rapids[1].end.as_ref().unwrap();
        assert!((p.p[1] + 25.0).abs() < 1e-8 && p.p[2].abs() < 1e-8);
        assert!((p.v[0] - 0.6).abs() < 1e-8 && (p.v[1] + 0.8).abs() < 1e-8 && p.v[2].abs() < 1e-8);
        assert_eq!((p.p[0], p.a), (155.0, 270.0));
        assert_eq!(p.n, [0.0, 0.0, 1.0]);
        assert_eq!(cam.rapids[1].sampling[0].p, [155.0, 0.0, 25.0]);
        assert_eq!(cam.rapids[1].sampling[0].a, 0.0);
        assert_eq!(cam.contours[2].faces[1].points[1].a, 90.0);
    }
    #[test]
    fn gaps_take_the_next_value_and_uniform_shifts_cancel() {
        let mut cam = part();
        let r = apply(&mut cam, &xml(&[(1, 2.0, 9.0)])).unwrap();
        assert_eq!((r.x_mm, r.a_deg, r.shifted_cuts), (-2.0, 0.0, 1));
        assert_eq!(cam.contours[1].xmax, 155.0);
        assert_eq!(cam.x_max_geo, 253.0);
        let r = apply(&mut cam, &xml(&[(2, 2.0, 90.0)])).unwrap();
        assert!(!r.applied);
        let r = apply(&mut cam, &xml(&[(0, 0.0, 0.0), (1, 7.0, 90.0)])).unwrap();
        assert!(r.applied);
        assert_eq!((r.shifted_cuts, r.x_mm, r.a_deg), (1, 0.0, 0.0));
        assert_eq!(cam.contours[1].xmax_geo, 162.0);
        assert_eq!(cam.contours[1].faces[0].start.a, 0.0);
    }
    #[test]
    fn trim_pieces_follow_the_final_cut_and_the_required_ends_cannot_change() {
        let mut cam = part();
        for (i, c) in cam.contours.iter_mut().enumerate().skip(1) {
            c.trim_kind = 2;
            c.trim_id = 17;
            c.trims_missing = 2 - i as i64;
        }
        let r = apply(&mut cam, &xml(&[(0, 0.0, 0.0), (1, -200.0, 0.0), (2, 5.0, 0.0)])).unwrap();
        assert_eq!((r.shifted_cuts, r.x_mm), (2, 5.0));
        assert_eq!(cam.contours[1].xmax, 160.0);
        let change_high = xml(&[(0, 0.0, 0.0), (1, 105.0, 0.0)]);
        for (end, kind, can_move) in [(1, 1, false), (3, 1, true), (3, 99, false)] {
            let mut cam = part();
            cam.end_right = end;
            cam.part_kind = kind;
            assert_eq!(apply(&mut cam, &change_high).is_ok(), can_move);
            assert!(apply(&mut cam, &xml(&[(0, 0.0, 0.0), (1, -250.0, 0.0)])).is_err());
        }
    }
}
