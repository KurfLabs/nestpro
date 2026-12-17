//! TU610. Track both sides of each restored product path along
//! the stock. These are contact extrema, not a collision envelope.
use crate::engine::tubecam::{TubeCam, geo};
use serde::Serialize;
#[derive(Debug, Serialize, PartialEq)]
pub struct ContactLimits {
    pub outer_contacts: usize,
    pub inner_contacts: usize,
    pub outside_x_mm: [f64; 2],
    pub inside_x_mm: [f64; 2],
    /// TU835. The CAM gauge can differ from the actual distance
    /// through the wall, especially on a turn near an open toe.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tilted_wall_x_mm: Option<[f64; 2]>,
    pub tilted_contacts: usize,
    pub tilted_toe_exits: usize,
    pub unresolved_tilted_contacts: usize,
    /// One-based cut, face and contact within the prepared CAM.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_unresolved_tilt: Option<[usize; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_unresolved_mm: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_unresolved_tool: Option<[f64; 3]>,
    /// TU842. Cut and point in the prepared path, both starting at 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_unresolved_path: Option<[usize; 2]>,
}
fn include(pair: &mut [f64; 2], x: f64) -> Option<()> {
    if !x.is_finite() {
        return None;
    }
    pair[0] = pair[0].min(x);
    pair[1] = pair[1].max(x);
    Some(())
}
impl ContactLimits {
    // TU842. A join can change both CAM face and point numbers.
    // On the same cut, require agreement of all three coordinates
    // and the direction. Never snap to the nearest point in air.
    pub(in crate::engine) fn locate(&self, trace: &[crate::lt8::trace::Cut]) -> Option<[usize; 2]> {
        let [cut, ..] = self.first_unresolved_tilt?;
        let p = self.first_unresolved_mm?;
        let v = self.first_unresolved_tool?;
        let c = trace.get(cut.checked_sub(1)?)?;
        if c.number != cut {
            return None;
        }
        let same = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-7);
        let mut skip = 0;
        for f in &c.faces {
            if f.role == "Cut"
                && let Some(k) = f.path.iter().position(|q| {
                    q.stock.is_none() && same(q.position_mm, p) && same(q.tool, v)
                })
            {
                return Some([cut, skip + k + 1]);
            }
            skip += f.path.len();
        }
        None
    }

    pub(in crate::engine) fn issue(&self) -> Option<String> {
        let [cut, face, point] = self.first_unresolved_tilt?;
        let [x, y, z] = self.first_unresolved_mm?;
        Some(format!(
            "{} tilted contacts have no verified exit. Check cut {cut}, face {face}, point {point} at X {x:.3}, Y {y:.3}, Z {z:.3} mm. Review the root and the tool direction.",
            self.unresolved_tilted_contacts
        ))
    }

    pub(in crate::engine) fn from_cam(cam: &TubeCam) -> Option<Self> {
        if cam.cam_inch {
            return None;
        }
        let empty = [f64::INFINITY, f64::NEG_INFINITY];
        let mut out = Self {
            outer_contacts: 0,
            inner_contacts: 0,
            outside_x_mm: empty,
            inside_x_mm: empty,
            tilted_wall_x_mm: None,
            tilted_contacts: 0,
            tilted_toe_exits: 0,
            unresolved_tilted_contacts: 0,
            first_unresolved_tilt: None,
            first_unresolved_mm: None,
            first_unresolved_tool: None,
            first_unresolved_path: None,
        };
        let stock = crate::engine::tubelt8::section(cam).ok();
        let inside = stock.as_ref().map(|s| s.inside());
        for (cut, path) in cam.contours.iter().enumerate() {
            let cutting = path.faces.iter().enumerate().filter(|(_, f)| f.is_cut());
            for (face, point, p) in cutting.flat_map(|(i, f)| f.points.iter().enumerate().map(move |(k, p)| (i, k, p)))
            {
                include(&mut out.outside_x_mm, p.p[0])?;
                out.outer_contacts += 1;
                if path.kind != geo::MARK {
                    include(&mut out.inside_x_mm, p.p[0] - p.v[0] * p.wall)?;
                    out.inner_contacts += 1;
                    if matches!(path.kind, geo::OPEN_EDGE | geo::TRIM) && p.v[0].abs() > 1e-9 {
                        let through = stock.as_ref()?.end_exit(inside.as_ref()?, p.p, p.v);
                        if let Some((w, toe)) = through {
                            out.tilted_toe_exits += usize::from(toe);
                            let limits = out.tilted_wall_x_mm.get_or_insert(empty);
                            include(limits, p.p[0] - p.v[0] * w)?;
                            out.tilted_contacts += 1;
                        } else {
                            out.unresolved_tilted_contacts += 1;
                            out.first_unresolved_tilt.get_or_insert([cut + 1, face + 1, point + 1]);
                            out.first_unresolved_mm.get_or_insert(p.p);
                            out.first_unresolved_tool.get_or_insert(p.v);
                        }
                    }
                }
            }
        }
        (out.inner_contacts > 0).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubecam::{CamContour, CamFace, CamPoint, face};
    #[test]
    fn ignore_extensions_and_keep_only_the_surface_of_a_mark() {
        let one = |x: f64| CamPoint { p: [x, 1., 25.], v: [0.6, 0., 0.8], wall: 5., ..Default::default() };
        let pass = |kind, at| CamFace { kind, points: vec![one(at)], ..Default::default() };
        let path = |kind, faces| CamContour { kind, faces, ..Default::default() };
        let mut cam = TubeCam::default();
        cam.contours.push(path(geo::MARK, vec![pass(face::CUT, 1.)]));
        assert!(ContactLimits::from_cam(&cam).is_none());
        cam.contours.push(path(
            geo::OPEN_EDGE,
            vec![
                pass(face::LEAD_OUTSIDE, -2.),
                pass(face::CUT, 2.),
                pass(face::CUT, 100.),
                pass(face::EXIT_OUTSIDE, 103.),
            ],
        ));
        // A tilted exit cannot be checked against unspecified stock.
        assert!(ContactLimits::from_cam(&cam).is_none());
        cam.section = 2;
        cam.dim_x = 50.;
        cam.dim_y = 50.;
        cam.corner_r = 6.;
        cam.wall = 4.;
        let x = ContactLimits::from_cam(&cam).unwrap();
        assert_eq!(x.tilted_contacts, 2);
        assert_eq!(x.tilted_wall_x_mm, Some([-1., 97.]));
        assert_eq!(x.unresolved_tilted_contacts, 0);
        assert_eq!((x.outer_contacts, x.inner_contacts), (3, 2));
        assert_eq!(x.outside_x_mm, [1., 100.]);
        assert_eq!(x.inside_x_mm, [-1., 97.]);
        cam.contours[1].faces[1].points[0].wall = f64::NAN;
        assert!(ContactLimits::from_cam(&cam).is_none());
    }
}
