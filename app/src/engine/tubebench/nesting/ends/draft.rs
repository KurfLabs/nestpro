//! TL338, TU367–368, TU370. Derive nominal ends and pack them from
//! CAM. Re-read them with the same checks used on other files. No
//! shared cut, alignment or machine identity is inferred from a shape.
use super::*;
use bpf::repack::draft::{Doc, Record};

fn printed(x: f64) -> String {
    let x = six(x);
    if x == 0. || (0.0001..1e6).contains(&x.abs()) {
        return x.to_string();
    }
    let text = format!("{x:.5e}");
    let Some((mantissa, power)) = text.split_once('e') else { return text };
    let Ok(power) = power.parse::<i32>() else { return text };
    let m = mantissa.trim_end_matches('0').trim_end_matches('.');
    format!("{m}e{power:+04}")
}

impl End {
    fn record(&self, name: &str, out: &mut Doc) -> Result<(), String> {
        let [a, b] = self.limits_mm;
        out.open(name)?;
        out.field("Type", self.end_type)?;
        if let Some(c) = &self.common {
            out.open("CommonCut")?;
            out.field("Code", &c.code)?;
            out.field("Ang", printed(c.angle_deg))?;
            out.field("Gain", printed(c.gain_mm))?;
            out.field("OffN", printed(c.normal_offset_mm))?;
            out.field("OffX", printed(c.axial_offset_mm))?;
            out.end()?;
        }
        out.field("Geo", self.cut.unwrap_or(0))?;
        out.field("XMin", printed(a))?;
        out.field("XMax", printed(b))?;
        if self.record_rows() > 0 {
            out.list("Values", 360)?;
            for &(degree, x) in &self.profile {
                out.open("Val")?;
                out.attr("Ang", printed(self.tilt_at_row(degree)))?;
                out.attr("id", degree + 1)?;
                out.text(printed(x))?;
            }
            out.end()?;
        }
        out.end()
    }
}

impl Report {
    pub(in crate::engine::tubebench) fn encode(&self) -> Result<Record, String> {
        let mut data = Doc::nesting()?;
        data.open("nesting")?;
        data.attr("version", "1.0")?;
        data.field("XMin", printed(self.geometry_mm[0]))?;
        data.field("XMax", printed(self.geometry_mm[1]))?;
        data.field("XCutMin", printed(self.cut_limits_mm[0]))?;
        data.field("XCutMax", printed(self.cut_limits_mm[1]))?;
        data.field("DrawLen", printed(self.drawing_mm))?;
        data.field("Length", printed(self.span_mm))?;
        data.field("WeldAngle", 0)?;
        data.field("OffsetX", 0)?;
        data.field("OffsetA", 0)?;
        data.field("PartType", self.part_type)?;
        data.field("Reversed", 0)?;
        data.field("AngIn", printed(self.start.angle_deg.ok_or("No start direction.")?))?;
        data.field("AngOut", printed(self.separation.angle_deg.ok_or("No separation direction.")?))?;
        self.separation.record("Trim1", &mut data)?;
        self.start.record("Trim2", &mut data)?;
        data.end()?;
        data.finish()
    }
    pub(super) fn read_back(&mut self, cam: &TubeCam) -> Result<Record, String> {
        let encoded = self.encode()?;
        self.packed_bytes = encoded.bytes.len();
        let xml = bpf::xml_text(&bpf::unpack_xml(&encoded.bytes)?);
        let root = tubecam::parse_xml(&xml)?;
        let r = super::super::parse(&root, cam, [cam.x_min_iso, cam.x_max_iso, cam.x_min_geo, cam.x_max_geo])?;
        if [r.from_mm, r.to_mm] != self.geometry_mm.map(six)
            || r.cut_limits_mm != self.cut_limits_mm.map(six)
            || r.drawing_mm != six(self.drawing_mm)
            || r.cut_span_mm != self.span_mm
            || r.reversed
            || r.weld_degrees != 0.
            || r.offset_degrees != 0.
            || r.offset_x_mm != 0.
        {
            return Err("Check the regenerated drawing, geometry and cutting limits.".into());
        }
        for (end, key, saved) in [(&mut self.start, "AngIn", r.start), (&mut self.separation, "AngOut", r.separation)] {
            let a = number(&root, key)?;
            if end.cut != saved.cut
                || end.limits_mm.map(six) != saved.x_range_mm
                || end.common.is_some() != saved.common_cut
                || a != six(end.angle_deg.ok_or("Missing end direction.")?)
                || saved.shape_samples != end.record_rows()
            {
                return Err("Check the regenerated end, tool direction and cut number.".into());
            }
            if let Some(m) = saved.profile {
                if let Some(e) = m.error {
                    return Err(e);
                }
                if m.limits_only != end.limits_only
                    || (!end.limits_only && (m.positions_checked != end.positions || m.angles_checked != end.positions))
                {
                    return Err("The end changed after reading the profile.".into());
                }
                if self.origin == "estimated" {
                    end.max_error_mm = m.max_error_mm;
                    end.max_angle_error_deg = m.max_angle_error_deg
                }
            }
        }
        self.plane_limits_mm = r.plane_limits_mm;
        self.nesting_checked = true;
        Ok(encoded)
    }
    pub(in crate::engine) fn estimate(cam: &TubeCam) -> Self {
        let mut report = Self::new(cam, cam.part_kind, "estimated");
        match report.derive(cam).and_then(|()| report.read_back(cam)) {
            Ok(_) => report.status = "estimated",
            Err(e) => report.issue = Some(e),
        }
        report
    }
}
