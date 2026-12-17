//! TL153. A reduction request, the resulting part option and the table
//! of X limits describe different things. None certifies safe operation.
use super::{Machine, Part, Pt, Settings, Target, TubeCam, rad};

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Reduction {
    pub requested: bool,
    pub supported: bool,
    pub effective: bool,
    pub disengaged_z: Option<f64>,
    pub tail_difference: f64,
    pub reasons: Vec<&'static str>,
    pub possible_contact: bool,
}

struct Nodes {
    head: Vec<(f64, f64)>,
    rest: Vec<(f64, f64)>,
}

impl Nodes {
    fn read(m: &Machine) -> Self {
        let read = |name: &str| -> Vec<_> {
            if m.hardware() <= (1, 1, 0) {
                return Vec::new();
            }
            (0..m.int("hardware", &format!("iNum{name}"), 0).clamp(0, 100))
                .map(|i| {
                    let point = name.replacen("Nodi", "Nodo", 1);
                    (
                        m.num("hardware", &format!("dY{point}({i})"), 0.0),
                        m.num("hardware", &format!("dZ{point}({i})"), 0.0),
                    )
                })
                .collect()
        };
        Self {
            head: read("NodiScrapR"),
            rest: read("NodiLunettaScrapR"),
        }
    }

    fn contact(&self, p: &Pt, set: &Settings, margin: f64, disengaged: bool) -> bool {
        let centre = p.head_centre(set.head_len).1;
        let drop = (margin * rad(p.b).cos()).abs();
        let paired = !self.head.is_empty() && !self.rest.is_empty();
        // TL153. At disengagement the post uses the complementary test
        // at zero margin. The XZ and YZ boundary conditions differ.
        if paired != disengaged {
            self.head.iter().any(|&(y, z)| {
                self.rest.is_empty()
                    || self
                        .rest
                        .iter()
                        .any(|&(ry, rz)| y + p.y <= ry && z + centre - drop <= rz)
            })
        } else {
            set.shoulder_nodes
                .iter()
                .any(|&(x, z)| x > 0.0 && set.rest_nodes.iter().any(|&(rx, rz)| x > rx && z + centre - drop < rz))
        }
    }
}

impl Part {
    pub(super) fn reduction(
        &self,
        cam: &TubeCam,
        set: &Settings,
        m: &Machine,
        target: &mut Target,
    ) -> Result<Reduction, String> {
        let requested = match cam.option(18).map(str::trim) {
            None => false,
            Some(s) if s.eq_ignore_ascii_case("true") => true,
            Some(s) if s.eq_ignore_ascii_case("false") => false,
            Some(s) => {
                s.parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or("Invalid scrap reduction request in part option 18.")?
                    != 0.0
            }
        };
        let supported = target.part.has(18);
        let disable_tilt = m.flag("Parameters", "DisableScrapRedOnGeo3D", true);
        let tail_difference = if disable_tilt {
            0.0
        } else {
            (m.num("hardware", "rScrapMinWithoutScrapRed", 268.0) - m.num("hardware", "rScrapMinWithScrapRed", 90.0))
                .abs()
        };
        let point = (m.hardware() > (1, 0, 0)).then(|| Pt {
            z: m.num("Parameters", "dScrapRedMinDisengaged", 0.0),
            ..Pt::default()
        });
        let disengaged_z = point.as_ref().map(|p| {
            if target.tilt {
                p.head_centre(set.head_len).1 - m.num("hardware", "dLaserHeadJointOffset", 250.0)
            } else {
                p.z + target.nozzle
            }
        });
        let mut result = Reduction {
            requested,
            supported,
            effective: false,
            tail_difference,
            disengaged_z,
            reasons: vec![],
            possible_contact: false,
        };
        if !requested {
            return Ok(result);
        }
        if !supported {
            result.reasons.push("Part option 18 is disabled for this target.");
        } else {
            if disable_tilt && cam.xz_min.abs().max(cam.xz_max.abs()) > set.tilt_tol {
                result.reasons.push("The part needs head tilt.");
            }
            // TL269. The target's tilt restriction also covers crops.
            if disable_tilt && !target.crops.is_empty() {
                result.reasons.push("The program has an intermediate unload.");
            }
            let nodes = Nodes::read(m);
            let mut contact = false;
            let mut possible = false;
            for (c, g) in self.cuts.iter().zip(&cam.contours) {
                if g.xz_min.abs().max(g.xz_max.abs()) > set.tilt_tol || c.crop(set) {
                    contact = false;
                    possible = false;
                    continue;
                }
                if !contact {
                    contact = c.points().any(|p| nodes.contact(p, set, 4.0, false));
                    possible |= c.points().any(|p| nodes.contact(p, set, 8.0, false));
                }
            }
            contact |= point.as_ref().is_some_and(|p| nodes.contact(p, set, 0.0, true));
            if contact {
                result
                    .reasons
                    .push("The carriage and steady rest may meet during scrap reduction.");
            }
            if let Some(z) = disengaged_z {
                if z >= m.num("hardware", "dMKSmaxZ", 200.0) {
                    result.reasons.push("Disengaged Z reaches the upper travel limit.");
                }
                if z <= m.num("hardware", "dMKSminZ", -80.0) {
                    result.reasons.push("Disengaged Z reaches the lower travel limit.");
                }
            }
            result.effective = result.reasons.is_empty();
            result.possible_contact = result.effective && possible;
        }
        if result.possible_contact {
            target.notices.push(
                "Check scrap reduction clearance at the steady rest. The wider margin shows possible contact.".into(),
            );
        }
        if !result.effective {
            target
                .notices
                .push(format!("Scrap reduction disabled. {}", result.reasons.join(" ")));
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Section;
    use super::*;
    use crate::engine::{tubebench::demo, tubecam};

    fn scenario() -> (TubeCam, Target, Settings, Part) {
        let mut cam = tubecam::from_xml(&demo::cam_xml()).unwrap();
        cam.part_options = vec![(18, "1".into())];
        let m = Machine::default();
        let mut target = m.target(&cam).unwrap();
        target.part = Default::default();
        let set = Settings::read(&m, &target);
        let part = Part::load(&cam, &set, &Section::of(&cam).unwrap()).unwrap();
        (cam, target, set, part)
    }

    #[test]
    fn activation_requires_enable_and_respects_both_tilt_extremes() {
        let (mut cam, mut target, set, part) = scenario();
        let m = Machine::default();
        let disabled = part.reduction(&cam, &set, &m, &mut m.target(&cam).unwrap()).unwrap();
        assert!(disabled.requested && !disabled.supported && !disabled.effective);
        cam.xz_max = set.tilt_tol;
        cam.xz_min = -set.tilt_tol;
        assert!(part.reduction(&cam, &set, &m, &mut target).unwrap().effective);
        cam.xz_min -= 0.00001;
        assert!(!part.reduction(&cam, &set, &m, &mut target).unwrap().effective);
        let allow = Machine::from_ini(
            "[Parameters]\nDisableScrapRedOnGeo3D=false\n[hardware]\nrScrapMinWithoutScrapRed=220\nrScrapMinWithScrapRed=100",
        );
        let active = part.reduction(&cam, &set, &allow, &mut target).unwrap();
        assert!(active.effective && active.tail_difference == 120.0);
        cam.xz_min = 0.0;
        cam.xz_max += 0.00001;
        assert!(!part.reduction(&cam, &set, &m, &mut target).unwrap().effective);
        cam.part_options[0].1 = "NaN".into();
        assert!(part.reduction(&cam, &set, &m, &mut target).is_err());
    }

    #[test]
    fn disengaged_height_at_either_switch_disables_reduction() {
        let (cam, mut target, set, part) = scenario();
        target.nozzle = 10.0;
        for (z, enabled) in [(-20, false), (-19, true), (49, true), (50, false)] {
            let m = Machine::from_ini(&format!(
                "[Parameters]\nsHWCam=01.01.00\ndScrapRedMinDisengaged={z}\n[hardware]\ndMKSminZ=-10\ndMKSmaxZ=60"
            ));
            target.tilt = false;
            let r = part.reduction(&cam, &set, &m, &mut target).unwrap();
            assert_eq!(r.disengaged_z, Some(z as f64 + 10.0));
            assert_eq!(r.effective, enabled);
            target.tilt = true;
            assert_eq!(
                part.reduction(&cam, &set, &m, &mut target).unwrap().disengaged_z,
                Some(z as f64 + set.head_len - 250.0)
            );
        }
    }

    #[test]
    fn the_two_node_tests_differ_at_equality_and_disengagement() {
        let (_, _, mut set, _) = scenario();
        let p = Pt {
            y: 1.0,
            z: 10.0,
            ..Default::default()
        };
        let nodes = Nodes {
            head: vec![(4.0, 0.0)],
            rest: vec![(5.0, set.head_len + 6.0)],
        };
        assert!(nodes.contact(&p, &set, 4.0, false));
        assert!(!nodes.contact(&p, &set, 3.99, false));
        assert!(!nodes.contact(&p, &set, 4.0, true));
        set.shoulder_nodes = vec![(14.0, 0.0)];
        set.rest_nodes = vec![(12.0, set.head_len + 6.0)];
        let plain = Nodes {
            head: vec![],
            rest: vec![],
        };
        assert!(!plain.contact(&p, &set, 4.0, false));
        assert!(plain.contact(&p, &set, 4.01, false));
        assert!(nodes.contact(&p, &set, 4.01, true));
        assert!(!plain.contact(&p, &set, 8.0, true));
    }

    #[test]
    fn a_crop_uses_the_configured_reduction_check_and_forced_tail() {
        let (mut cam, mut target, mut set, _) = scenario();
        let m = Machine::default();
        let allow = Machine::from_ini(
            "[Parameters]\nDisableScrapRedOnGeo3D=false\n[hardware]\nrScrapMinWithoutScrapRed=220\nrScrapMinWithScrapRed=100",
        );
        cam.contours[0].options.push((23, "True".into()));
        target.crops.push(1);
        let part = Part::load(&cam, &set, &Section::of(&cam).unwrap()).unwrap();
        let blocked = part.reduction(&cam, &set, &m, &mut target).unwrap();
        assert!(!blocked.effective && blocked.reasons == ["The program has an intermediate unload."]);
        let active = part.reduction(&cam, &set, &allow, &mut target).unwrap();
        assert!(active.effective && active.tail_difference == 120.);
        let short = [set.rest_dist - set.rest_offset + 10.];
        assert_eq!(part.bounds(&cam, &set, &short, active.tail_difference).tilt_bound, 0.);
        let shift = [set.rest_dist - set.rest_offset + 60.];
        let a = part.bounds(&cam, &set, &shift, 0.);
        let b = part.bounds(&cam, &set, &shift, active.tail_difference);
        assert_eq!(a.spindle_shift, b.spindle_shift);
        assert_eq!(b.scrap_min_geometry, a.scrap_min_shift - 120.);
        assert_eq!(b.tilt_bound, 120. - a.scrap_min_shift);
        let z = part.cuts[0].points().map(|p| p.head_centre(set.head_len).1).fold(f64::INFINITY, f64::min);
        set.shoulder_nodes = vec![(15., 0.)];
        set.rest_nodes = vec![(10., z - 3.)];
        assert!(part.reduction(&cam, &set, &allow, &mut target).unwrap().effective);
        cam.contours[0].options.retain(|(id, _)| *id != 23);
        target.crops.clear();
        let plain = Part::load(&cam, &set, &Section::of(&cam).unwrap()).unwrap();
        assert!(!plain.reduction(&cam, &set, &allow, &mut target).unwrap().effective);
    }

    #[test]
    fn wider_margin_only_warns_and_tilt_allowance_is_applied_once() {
        let (mut cam, mut target, mut set, part) = scenario();
        let m = Machine::default();
        let z = part.cuts[0]
            .points()
            .map(|p| p.head_centre(set.head_len).1)
            .fold(f64::INFINITY, f64::min);
        set.shoulder_nodes = vec![(15.0, 0.0)];
        set.rest_nodes = vec![(10.0, z - 6.0)];
        let r = part.reduction(&cam, &set, &m, &mut target).unwrap();
        assert!(r.effective && r.possible_contact);
        set.rest_nodes[0].1 += 3.0;
        let r = part.reduction(&cam, &set, &m, &mut target).unwrap();
        assert!(!r.effective && !r.possible_contact);
        cam.contours[0].xz_min = -10.0;
        cam.contours.push(cam.contours[0].clone());
        let two = Part::load(&cam, &set, &Section::of(&cam).unwrap()).unwrap();
        let shifts = [set.rest_dist - set.rest_offset + 10.0; 2];
        let without = two.bounds(&cam, &set, &shifts, 0.0);
        let with = two.bounds(&cam, &set, &shifts, 200.0);
        assert_eq!(with.scrap_min_geometry, without.scrap_min_shift - 200.0);
        assert_eq!(with.tilt_bound, 200.0 - without.scrap_min_shift);
    }
}
