//! TL330–334. The end references in the part index and in the
//! nesting record run in opposite order. Read each independently.
use super::*;

fn value(n: &Node, key: &str) -> Result<f64, String> {
    let mut candidates = n.children(key);
    let x = candidates.next().filter(|v| v.kids.is_empty() && candidates.next().is_none());
    x.and_then(|v| v.text.trim().parse::<f64>().ok())
        .filter(|q| q.is_finite())
        .ok_or_else(|| format!("Check missing, invalid or repeated {key} in the end records."))
}

/// TL331. A target-specific end index can supply an unknown CAM type.
/// Do not infer an override from the general part index or a shift table.
pub(in crate::engine) fn resolve(cam: &mut TubeCam, index: &Node) -> Result<(), String> {
    if cam.part_kind != UNRESOLVED {
        return Ok(());
    }
    if index.tag != "index" {
        return Err("Check the end index on the selected target.".into());
    }
    let mut entries = index.kids.iter().filter(|f| f.tag.eq_ignore_ascii_case("PartType"));
    let Some(n) = entries.next() else { return Ok(()) };
    if !n.kids.is_empty() || entries.next().is_some() {
        return Err("Ambiguous target part type. Save the part again.".into());
    }
    let ty = n.text.trim().parse::<i64>().map_err(|_| "Invalid part type in the target end index.")?;
    if ty <= 0 || ty == UNRESOLVED {
        return Ok(());
    }
    let Some(&(start, separation)) = FALLBACK_ENDS.get((ty - 1) as usize) else {
        return Err(format!("Unsupported type {ty} in the target end index. Review the original part."));
    };
    cam.part_kind = ty;
    cam.end_right = start;
    cam.end_left = separation;
    Ok(())
}

fn common(source: &Node, trim: &Node, kind: &str) -> Result<Option<Common>, String> {
    let mode = value(source, "irc_flag")?;
    if mode == 0. && trim.child("CommonCut").is_none() {
        return Ok(None);
    }
    if !matches!((mode, kind), (1., "square") | (3., "shaped")) {
        return Err("The common-cut setting disagrees with the end. Check both records.".into());
    }
    let target = child(trim, "CommonCut")?;
    let text = |n: &Node, k: &str| -> Result<String, String> {
        let field = child(n, k)?;
        if !field.kids.is_empty() || field.text.trim().is_empty() {
            return Err("Invalid common-cut code.".into());
        }
        Ok(field.text.trim().into())
    };
    let code = text(source, "irc_codice")?;
    if code != text(target, "Code")? {
        return Err("The common-cut codes disagree. Check both ends.".into());
    }
    let offset = |name: &str| if mode == 1. && source.child(name).is_none() { Ok(0.) } else { value(source, name) };
    let common = Common {
        geometry: None,
        code,
        mode: mode as i64,
        angle_deg: turn(value(source, "irc_angolo")?),
        gain_mm: value(source, "irc_guadagno")?,
        normal_offset_mm: offset("irc_offsetN")?,
        axial_offset_mm: offset("irc_offsetX")?,
    };
    for (key, v) in [
        ("Ang", common.angle_deg),
        ("Gain", common.gain_mm),
        ("OffN", common.normal_offset_mm),
        ("OffX", common.axial_offset_mm),
    ] {
        let stored = value(target, key)?;
        if stored != six(v) {
            return Err(format!("Common-cut {key} disagrees with the saved CAM. Check the cut and export again."));
        }
    }
    Ok(Some(common))
}

impl End {
    fn compare(&mut self, nest: &Node, part: &Node, high: bool, record: &super::super::End) -> Result<(), String> {
        let (key, group, trim) = if high { ("AngIn", "irc_dx", "Trim2") } else { ("AngOut", "irc_sx", "Trim1") };
        let angle = value(nest, key)?;
        self.saved_angle_deg = Some(angle);
        let estimate = self.angle_deg.ok_or("No starting or ending direction.")?;
        if !(0. ..=360.).contains(&angle) || angle != six(estimate) || difference(angle, estimate).abs() > 0.0005001 {
            return Err("The saved angle disagrees with the tool direction. Review the first and last contacts.".into());
        }
        let item = child(nest, trim)?;
        if record.cut != self.cut || record.profile.as_ref().is_some_and(|p| p.error.is_some()) {
            return Err("Check the saved end profile and its cut number.".into());
        }
        if self.limits_mm.map(six) != record.x_range_mm {
            return Err("The angular extremes disagree with the saved end limits.".into());
        }
        if record.profile.as_ref().is_some_and(|p| p.limits_only) != self.limits_only {
            return Err("The saved end changed between limits only and a degree table.".into());
        }
        if let Some(measure) = &record.profile
            && !self.limits_only
        {
            if measure.positions_checked != self.positions || measure.angles_checked != self.positions {
                return Err("The number of occupied profile angles changed.".into());
            }
            self.max_error_mm = measure.max_error_mm;
            self.max_angle_error_deg = measure.max_angle_error_deg;
            let values = child(item, "Values")?;
            self.saved_rows = values.kids.len();
            for row in &values.kids {
                let degree = row
                    .attr("id")
                    .and_then(|s| s.parse::<usize>().ok())
                    .and_then(|v| v.checked_sub(1))
                    .ok_or("Invalid nesting position.")?;
                let x = row.text.trim().parse::<f64>().map_err(|_| "Invalid saved end position.")?;
                let tilt = row
                    .attr("Ang")
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite() && v.abs() <= 90.)
                    .ok_or("Invalid signed tilt in the saved end record.")?;
                self.recorded_profile.push((degree, x));
                self.recorded_tilt_deg.push((degree, tilt));
                if let Ok(k) = self.profile.binary_search_by_key(&degree, |p| p.0) {
                    self.equal_degrees += 1;
                    self.equal_rows += usize::from(x == self.profile[k].1 && tilt == self.tilt_at_row(degree));
                }
            }
        }
        if self.recorded_tilt_deg.iter().all(|p| p.1 == 0.) {
            self.recorded_tilt_deg.clear();
        }
        if !self.exact_rows() {
            return Err("The sparse profile differs at the stored precision. Review the degree rows.".into());
        }
        let mut groups = part.children(group);
        let Some(source) = groups.next() else { return Err("Missing the CAM common-cut setting for this end.".into()) };
        if groups.next().is_some() {
            return Err("Repeated CAM common-cut setting.".into());
        }
        self.common = common(source, item, self.treatment)?;
        Ok(())
    }
}
impl Report {
    /// TU366. Run before applying the cut-shift table. This validates
    /// the original drawing, even when the program uses adjusted cuts.
    pub(in crate::engine::tubebench) fn saved(cam: &TubeCam, raw: i64, root: &Node, bytes: &[u8]) -> Self {
        let mut check = Self::new(cam, raw, if raw == cam.part_kind { "cam" } else { "target" });
        let mut compare = || -> Result<(), String> {
            check.derive(cam)?;
            let xml = |key: &str| -> Result<Node, String> {
                let data = bpf::block(bytes, key)?;
                tubecam::parse_xml(&bpf::xml_text(&data))
            };
            let index = xml("0.2.0.0").map_err(|_| "No readable part index to check the two ends.")?;
            if index.tag != "index" {
                return Err("Check the part index format.".into());
            }
            for (field, expected) in [("PartType", cam.part_kind), ("Trim1", cam.end_right), ("Trim2", cam.end_left)] {
                if value(&index, field)? != expected as f64 {
                    return Err(format!(
                        "Part index {field} disagrees with the end cuts. Check the drawing and target."
                    ));
                }
            }
            check.index_checked = true;
            let nest = xml(super::super::BLOCK).map_err(|_| "No readable part nesting record to check the ends.")?;
            let bounds = [cam.x_min_iso, cam.x_max_iso, cam.x_min_geo, cam.x_max_geo];
            let record = super::super::parse(&nest, cam, bounds)?;
            if record.reversed || record.weld_degrees != 0. || record.offset_degrees != 0. || record.offset_x_mm != 0. {
                return Err("Check reversal, weld alignment and nesting offsets separately.".into());
            }
            for (key, x) in [
                ("XMin", check.geometry_mm[0]),
                ("XMax", check.geometry_mm[1]),
                ("XCutMin", check.cut_limits_mm[0]),
                ("XCutMax", check.cut_limits_mm[1]),
                ("DrawLen", check.drawing_mm),
                ("Length", check.span_mm),
            ] {
                if value(&nest, key)? != six(x) {
                    return Err(format!(
                        "The saved {key} differs at the stored precision. Check geometry and cutting limits."
                    ));
                }
            }
            let part = child(root, "info_pezzo")?;
            check.start.compare(&nest, part, true, &record.start).map_err(|e| format!("Start. {e}"))?;
            check.separation.compare(&nest, part, false, &record.separation).map_err(|e| format!("Separation. {e}"))?;
            check.start.inspect_allowance(cam);
            check.separation.inspect_allowance(cam);
            check.header_fields = 13
                + 2 * 4
                + 5 * (usize::from(check.start.common.is_some()) + usize::from(check.separation.common.is_some()));
            let encoded = check.read_back(cam)?;
            check.packed_match = bpf::repack::compare_nesting(bytes, super::super::BLOCK, &encoded)?;
            if check.packed_match == Some(false) {
                return Err("The packed nesting record differs. Check field order, rounding and end settings.".into());
            }
            Ok(())
        };
        match compare() {
            Ok(()) => check.status = "match",
            Err(e) => check.issue = Some(e),
        }
        check
    }
}
