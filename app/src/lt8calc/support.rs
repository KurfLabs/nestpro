//! TL122–TL125. Support heights come from CAM, in the support frame.
//! A bar can give very different readings with an opening facing down.

use super::{Machine, TubeCam, num, num3};
use crate::lt8::{POST_VERSION, machine_version};

pub(super) fn heights(w: &[f64]) -> Result<Vec<f64>, String> {
    if w.len() != 360 || w.iter().any(|v| !v.is_finite()) {
        return Err(format!("the section outline must come in 360 finite one-degree steps; the file has {}", w.len()));
    }
    Ok(w.iter().enumerate().map(|(i, &v)| v - i as f64 * 1e-14).collect())
}

/// In both directions, the next strict peak or valley including the
/// present degree. Two laps cover the wrap through zero. The bias
/// can be smaller than a step between representable heights. With
/// no strict extremum anywhere, use the head's zero in this frame (TL208).
pub(super) fn turns(w: &[f64], high: bool, head_zero: i64) -> Vec<i64> {
    let mut result = vec![0; 720];
    let beyond = |a, b| if high { a > b } else { a < b };
    let extremum = |i: usize| beyond(w[i], w[(i + 359) % 360]) && beyond(w[i], w[(i + 1) % 360]);
    for direction in [0, 360] {
        let mut next = head_zero;
        for k in 0..720 {
            let i = if direction == 0 { 359 - k % 360 } else { k % 360 };
            if extremum(i) {
                next = i as i64;
            }
            result[direction + i] = next;
        }
    }
    result
}

fn range(values: &[f64]) -> (f64, f64) {
    values.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &h| (lo.min(h), hi.max(h)))
}

/// Roller too short to span the toes of an angle. The ramp runs the
/// other way on the mirrored section.
fn roller(cam: &TubeCam, length: f64) -> [f64; 4] {
    let (h, v, t) = (cam.dim_x, cam.dim_y, cam.wall);
    if (h - t).powi(2) + (v - t).powi(2) > length.powi(2) {
        match cam.section {
            9 => return [180.0, 270.0, (h - v) / 180.0, 1.5 * v - h],
            67 => return [90.0, 180.0, (v - h) / 180.0, h - 0.5 * v],
            _ => (),
        }
    }
    [0.0; 4]
}

fn column(row: &mut String, offset: usize, value: String) {
    row.extend(std::iter::repeat_n(' ', offset.saturating_sub(row.len()).max(1)));
    row.push_str(&value);
}

/// TL122. A round or angled template touches the hull at a different
/// point from a flat support. Intersect consecutive tangent lines in the
/// head frame, then rotate those corners onto each template.
fn templates(lines: &mut Vec<String>, w: &[f64], radius: f64, angle: f64) -> Result<(), String> {
    let circular = radius > 0.0 && radius >= range(w).1;
    let vee = angle > 0.0;
    if !circular && !vee {
        return Ok(());
    }
    if angle >= 90.0 {
        return Err("The V support angle must be below 90 degrees. Check the support settings.".into());
    }
    let slope = angle.to_radians().tan();
    let (sin, cos) = 1f64.to_radians().sin_cos();
    let mut hull = Vec::with_capacity(360);
    for i in 0..360 {
        let z = w[(i + 180) % 360];
        let y = (w[(i + 181) % 360] - z * cos) / sin;
        let (s, c) = (i as f64).to_radians().sin_cos();
        hull.push((y * c + z * s, z * c - y * s));
    }
    let mut round = vec![f64::NEG_INFINITY; 360];
    let mut v = round.clone();
    for j in 0..360 {
        let (s, c) = (j as f64).to_radians().sin_cos();
        for &(y, z) in &hull {
            let (across, up) = (y * c - z * s, y * s + z * c);
            if circular {
                if across.abs() > radius + 1e-8 {
                    return Err("The round support template does not clear the whole section. Check its radius.".into());
                }
                round[j] = round[j].max(radius - up - (radius * radius - across * across).max(0.0).sqrt());
            }
            if vee {
                v[j] = v[j].max(slope * across.abs() - up);
            }
        }
    }
    for (key, active, values) in [("V", vee, &v), ("C", circular, &round)] {
        if active {
            let (lo, hi) = range(values);
            let change = values.iter().zip(w).map(|(x, base)| x - base).fold(f64::NEG_INFINITY, f64::max);
            for (suffix, value) in [("TabMax", hi), ("TabMin", lo), ("DltMax", change)] {
                lines.push(format!("rFw{key}{suffix}={}", num(value, 4)));
            }
        }
        lines.push(String::new());
    }
    for i in 0..360 {
        let mut row = String::new();
        if circular {
            row = format!("rFwCTab[{i}]={}", num(round[i], 4));
        }
        if vee {
            let field = format!("rFwVTab[{i}]={}", num(v[i], 4));
            if circular {
                column(&mut row, 30, field);
            } else {
                row = field;
            }
        }
        lines.push(row);
    }
    Ok(())
}

/// An offline review has no control-side elapsed time. Use zero. Only the
/// comparator substitutes a validated reference time for this field.
pub fn support_table(cam: &TubeCam, m: &Machine) -> Result<String, String> {
    let w = heights(&cam.envelope)?;
    let mut lines = vec![
        "; Definizione quote degli assi di sostegno.".into(),
        String::new(),
        format!("; pSetStr(INFO_PP_VER,\"{POST_VERSION}\")"),
        String::new(),
    ];
    let height = |i: usize| num(w[i % 360].max(0.0), 4);
    let section = format!("parametri{}", machine_version(cam));
    if m.flag(&section, "bVecchiaScritturaSostegni", false) {
        lines.push("CTabDel(ikCvTabFwOn)".into());
        lines.push("CTabDef(V,lkRotAxSupp,ikCvTabFwOn,1)".into());
        for i in 0..360 {
            lines.push(format!("lkRotAxSupp={i} V{}", height(i)));
        }
        lines.push(format!("lkRotAxSupp=359.999 V{}", height(0)));
        lines.push("CTabEnd".into());
    } else {
        let (lo, hi) = range(&w);
        lines.push(format!("rFwTabMax={}", num(hi, 4)));
        lines.push(format!("rFwTabMin={}", num(lo, 4)));
        lines.push(String::new());
        let length = m.num("hardware", "rSuppRollLength", 0.0);
        if length > 0.0 {
            for (field, value) in ["Amin", "Amax", "Slp", "Cnst"].into_iter().zip(roller(cam, length)) {
                lines.push(format!("rFwV{field}={}", num3(value)));
            }
            lines.push(String::new());
        }
        let maxima = turns(&w, true, 180);
        let minima = turns(&w, false, 180);
        for i in 0..360 {
            let mut row = format!("rFwTab[{i}]={}", height(i));
            for (name, offset, indexes) in [("Max", 30, &maxima), ("Min", 90, &minima)] {
                column(&mut row, offset, format!("rFwPost{name}Ang[{i}]={}", indexes[i]));
                column(&mut row, offset + 30, format!("rFwPost{name}Ang[360+{i}]={}", indexes[i + 360]));
            }
            lines.push(row);
        }
        lines.push(String::new());
    }
    templates(&mut lines, &w, m.num("hardware", "dCTemplateRadius", 0.0), m.num("hardware", "dVTemplateAngle", 0.0))?;
    lines.extend(["", ";Calculation time: 0s", "", "Ret", "", ""].map(str::to_string));
    Ok(lines.join("\r\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn angle() -> TubeCam {
        TubeCam {
            machine_version: "V02.01.00".into(),
            section: 9,
            dim_x: 80.0,
            dim_y: 44.0,
            wall: 4.0,
            envelope: vec![20.0; 360],
            ..Default::default()
        }
    }

    #[test]
    fn peaks_and_valleys_wrap_and_include_the_current_degree() {
        let mut cam = angle();
        cam.envelope[4] = 22.0;
        cam.envelope[240] = 27.0;
        cam.envelope[200] = -1.0;
        let w = heights(&cam.envelope).unwrap();
        let hi = turns(&w, true, 180);
        let lo = turns(&w, false, 180);
        assert_eq!((hi[4], hi[364], hi[5], hi[365]), (4, 4, 201, 4));
        assert_eq!((lo[200], lo[560], lo[0], lo[360]), (200, 200, 3, 359));
        let text = support_table(&cam, &Machine::default()).unwrap();
        assert_eq!(text.lines().count(), 373);
        assert!(text.contains("rFwTabMax=27\r\nrFwTabMin=-1\r\n"));
        let row = text.lines().nth(207).unwrap();
        assert!(row.starts_with("rFwTab[200]=0 "));
        for (i, field) in [
            (30, "rFwPostMaxAng[200]=201"),
            (60, "rFwPostMaxAng[360+200]=4"),
            (90, "rFwPostMinAng[200]=200"),
            (120, "rFwPostMinAng[360+200]=200"),
        ] {
            assert!(row[i..].starts_with(field), "{row}");
        }
        assert!(text.ends_with("\r\n\r\n;Calculation time: 0s\r\n\r\nRet\r\n\r\n"));
        cam.envelope.pop();
        assert!(support_table(&cam, &Machine::default()).is_err());
    }

    #[test]
    fn a_missing_extremum_keeps_head_zero_in_both_reference_frames() {
        // TL208. Only the missing kind falls back. Stress the bias
        // against several floating-point spacings independently of stock limits.
        for (height, high, low) in [(83., 0, 359), (131., 180, 180), (1000., 180, 359)] {
            let cam =
                TubeCam { section: 1, dim_x: height * 2., dim_y: height * 2., envelope: vec![height; 360], ..angle() };
            let envelope = super::super::Envelope::new(&cam.envelope).unwrap();
            let head = (high + 180) % 360;
            assert_eq!(envelope.next_peak, vec![head; 720]);
            let text = support_table(&cam, &Machine::default()).unwrap();
            let rows: Vec<_> = text.lines().filter(|s| s.starts_with("rFwTab[")).collect();
            assert_eq!(rows.len(), 360);
            for row in rows {
                let indices: Vec<i64> = row
                    .split_ascii_whitespace()
                    .skip(1)
                    .map(|s| s.split_once('=').unwrap().1.parse().unwrap())
                    .collect();
                assert_eq!(indices, [high, high, low, low], "{row}");
            }
        }
    }

    #[test]
    fn roller_limit_and_mirror_direction_are_specific_to_angle() {
        let mut cam = angle();
        let m = Machine::from_ini("[hardware]\nrSuppRollLength=50");
        assert!(
            support_table(&cam, &m).unwrap().contains("rFwVAmin=180\r\nrFwVAmax=270\r\nrFwVSlp=0.2\r\nrFwVCnst=-14")
        );
        cam.section = 67;
        assert!(
            support_table(&cam, &m).unwrap().contains("rFwVAmin=90\r\nrFwVAmax=180\r\nrFwVSlp=-0.2\r\nrFwVCnst=58")
        );
        assert_eq!(roller(&cam, 100.0), [0.0; 4]);
        cam.section = 10;
        assert_eq!(roller(&cam, 25.0), [0.0; 4]);
        let m = Machine::from_ini("[parametri02.01.00]\nbVecchiaScritturaSostegni=1");
        let text = support_table(&cam, &m).unwrap();
        assert!(text.contains("lkRotAxSupp=359.999 V20\r\nCTabEnd") && !text.contains("rFwTab["));
    }

    #[test]
    fn template_intersections_on_a_square() {
        let mut cam = angle();
        cam.section = 2;
        cam.envelope = (0..360)
            .map(|a| {
                let (s, c) = (a as f64).to_radians().sin_cos();
                20.0 * (s.abs() + c.abs())
            })
            .collect();
        let m = Machine::from_ini("[hardware]\ndCTemplateRadius=50\ndVTemplateAngle=45");
        let text = support_table(&cam, &m).unwrap();
        assert!(text.contains("rFwVTabMax=40\r\nrFwVTabMin=28.2843\r\nrFwVDltMax=20"));
        assert!(text.contains("rFwCTab[0]=24.1742"));
        assert!(text.contains("rFwVTab[45]=28.2843"));
    }
}
