//! TL418–420. The saved allowance is independent of how two copies
//! were placed. Check it without assuming that adjacent cuts are shared.
use super::{Common, End, TubeCam, tubecam::face};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Geometry {
    pub inclination_deg: f64,
    pub contact_span_mm: f64,
    pub gain_error_mm: f64,
    pub normal_error_mm: f64,
    pub consistent: bool,
    pub nominal_gain_mm: f64,
    pub nominal_axial_mm: f64,
    pub nominal_gain_error_mm: f64,
    pub nominal_axial_error_mm: f64,
}

impl End {
    pub(super) fn inspect_allowance(&mut self, cam: &TubeCam) {
        let Some(c) = &mut self.common else {
            return;
        };
        c.geometry = self.cut.and_then(|i| i.checked_sub(1)).and_then(|i| c.inspect(cam, i));
    }
}
impl Common {
    fn inspect(&self, cam: &TubeCam, i: usize) -> Option<Geometry> {
        if self.mode != 3 || !matches!(cam.section, 2 | 3) || cam.cam_inch {
            return None;
        }
        let inclination_deg = self.code.strip_prefix("PLANE_")?.parse::<f64>().ok()?;
        if !(inclination_deg > 0. && inclination_deg < 90.) {
            return None;
        }
        let a = self.angle_deg.rem_euclid(180.);
        let dimension = if (a - 90.).abs() < 1e-7 {
            cam.dim_x
        } else if a.min(180. - a) < 1e-7 {
            cam.dim_y
        } else {
            return None;
        };
        if !dimension.is_finite() || !(cam.wall > 0. && dimension > 2. * cam.wall) {
            return None;
        }
        let cut = cam.contours.get(i)?;
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for q in cut.faces.iter().filter(|f| f.kind == face::CUT).flat_map(|f| &f.points) {
            let x = q.p[0];
            if !x.is_finite() {
                return None;
            }
            lo = lo.min(x);
            hi = hi.max(x);
        }
        let contact_span_mm = hi - lo;
        let r = inclination_deg.to_radians();
        let nominal_axial_mm = cam.wall * r.tan();
        let nominal_gain_mm = (dimension - cam.wall) * r.tan();
        let gain_error_mm = (self.gain_mm - contact_span_mm).abs();
        let normal_error_mm = (self.normal_offset_mm - self.axial_offset_mm * r.cos()).abs();
        let nominal_gain_error_mm = (self.gain_mm - nominal_gain_mm).abs();
        let nominal_axial_error_mm = (self.axial_offset_mm - nominal_axial_mm).abs();
        if ![contact_span_mm, gain_error_mm, normal_error_mm, nominal_gain_error_mm, nominal_axial_error_mm]
            .into_iter()
            .all(f64::is_finite)
        {
            return None;
        }
        let consistent = contact_span_mm > 0.
            && self.gain_mm > 0.
            && self.axial_offset_mm > 0.
            && self.normal_offset_mm > 0.
            && gain_error_mm <= 1e-6
            && normal_error_mm <= 1e-6;
        Some(Geometry {
            inclination_deg,
            contact_span_mm,
            gain_error_mm,
            normal_error_mm,
            consistent,
            nominal_gain_mm,
            nominal_axial_mm,
            nominal_gain_error_mm,
            nominal_axial_error_mm,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubecam::{CamContour, CamFace, CamPoint};
    #[test]
    fn compare_product_contacts_separately_from_the_nominal_wall() {
        let q = |x| CamPoint { p: [x, 10., 20.], ..Default::default() };
        let mut cam = TubeCam {
            section: 3,
            dim_x: 60.,
            dim_y: 45.,
            wall: 3.,
            contours: vec![CamContour {
                faces: vec![
                    CamFace { kind: face::CUT, points: vec![q(2.), q(59.), q(45.)], ..Default::default() },
                    CamFace { kind: 0, points: vec![q(-20.), q(125.)], ..Default::default() },
                ],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut c = Common {
            mode: 3,
            code: "PLANE_45".into(),
            angle_deg: 270.,
            gain_mm: 57.,
            axial_offset_mm: 3.,
            normal_offset_mm: 3. / 2f64.sqrt(),
            geometry: None,
        };
        let r = c.inspect(&cam, 0).unwrap();
        assert!(r.consistent && r.nominal_gain_error_mm < 1e-9 && r.nominal_axial_error_mm < 1e-9);
        cam.wall = 3.5;
        let r = c.inspect(&cam, 0).unwrap();
        assert!(r.consistent && (r.nominal_gain_error_mm - 0.5).abs() < 1e-9);
        assert!((r.nominal_axial_error_mm - 0.5).abs() < 1e-9);
        c.angle_deg = 180.;
        assert!((c.inspect(&cam, 0).unwrap().nominal_gain_mm - 41.5).abs() < 1e-8);
        c.gain_mm += 0.000002;
        assert!(!c.inspect(&cam, 0).unwrap().consistent);
        c.gain_mm = 57.;
        c.normal_offset_mm -= 0.000002;
        assert!(!c.inspect(&cam, 0).unwrap().consistent);
        c.code = "other".into();
        assert!(c.inspect(&cam, 0).is_none());
        c.code = "PLANE_NaN".into();
        assert!(c.inspect(&cam, 0).is_none());
        c.code = "PLANE_20".into();
        c.angle_deg = 25.;
        assert!(c.inspect(&cam, 0).is_none());
        c.angle_deg = 0.;
        cam.section = 10;
        assert!(c.inspect(&cam, 0).is_none());
    }
}
