//! TL201, TU78. The same contact is recorded in part coordinates and
//! after turning the stock. Compare them before applying offsets, adding
//! samples or selecting the forward travel list.
use super::{CamPoint, Node, TubeCam, point, units::MM_PER_INCH, validate::finite};
use serde::Serialize;

mod links;

const MM: f64 = 0.0001;
const DEGREES: f64 = 0.0001;
const UNIT: f64 = 0.00001;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FrameCheck {
    pub points: usize,
    pub face_starts: usize,
    pub reverse_points: usize,
    pub complete_angles: usize,
    pub front_angles: usize,
    pub max_abs_front_deg: f64,
    pub reference_angles: usize,
    pub angle_peaks: usize,
    pub incomplete_peaks: usize,
    pub signed_limits: usize,
    pub incomplete_limits: usize,
    pub max_limit_error_deg: f64,
    pub travel: links::Check,
    pub max_reference_error_deg: f64,
    pub max_peak_error_deg: f64,
    pub max_position_error_mm: f64,
    pub max_turn_error_deg: f64,
    pub max_angle_error_deg: f64,
    pub max_vector_error: f64,
    pub discrepancies: usize,
    pub error: Option<String>,
}

fn length([x, y, z]: [f64; 3]) -> f64 {
    x.hypot(y).hypot(z)
}
fn turn_error(a: f64, b: f64) -> f64 {
    ((a - b + 180.).rem_euclid(360.) - 180.).abs()
}

impl TubeCam {
    /// TL212. The reference ray points away from the nearest point on
    /// the inset profile. Leave each free side unbounded at an opening.
    /// This does not rotate the tool or change the physical wall normal.
    pub(in crate::engine) fn reference_angle(&self, q: &CamPoint) -> Option<f64> {
        let [_, y, z] = q.p;
        let (y, z) = if self.section == 1 {
            (y, z)
        } else if self.section == 4 {
            // TU826. The centres of the two returns bound a straight
            // segment. Its nearest point defines the local radial axis.
            let half = (self.dim_x - self.dim_y) * 0.5;
            if !half.is_finite() || half <= 0. {
                return None;
            }
            (y - y.clamp(-half, half), z)
        } else {
            let (left, right, bottom, top) = match self.section {
                2 | 3 => (true, true, true, true),
                9 => (true, false, true, false),
                67 => (false, true, true, false),
                10 => (true, true, true, false),
                11 => (true, false, true, true),
                68 => (false, true, true, true),
                _ => return None,
            };
            let inset = self
                .corner_r
                .max(self.wall * 1.5)
                .min(self.dim_x / if left && right { 2. } else { 1. })
                .min(self.dim_y / if bottom && top { 2. } else { 1. });
            let ray = |pos: f64, dim: f64, lo: bool, hi: bool| {
                let limit = dim * 0.5 - inset;
                if lo && pos < -limit {
                    pos + limit
                } else if hi && pos > limit {
                    pos - limit
                } else {
                    0.
                }
            };
            (ray(y, self.dim_x, left, right), ray(z, self.dim_y, bottom, top))
        };
        let [a, b, c] = q.v;
        let r = y.hypot(z);
        if !r.is_finite() || r <= 1e-12 {
            return None;
        }
        Some((b * z - c * y).hypot(a * r).atan2(b * y + c * z).to_degrees())
    }
}

// TU120. Check recorded peaks at each level against the original
// sampled points. A missing angle is not a measurement of zero.
#[derive(Default)]
struct Peaks {
    count: usize,
    seen: [usize; 2],
    max: [f64; 2],
    axes: [Axis; 2],
}

// TL292. Zero is part of the interval only when the samples span it.
#[derive(Default)]
struct Axis {
    seen: usize,
    lo: f64,
    hi: f64,
}

impl Axis {
    fn include(&mut self, count: usize, lo: f64, hi: f64) {
        if count == 0 {
            return;
        }
        if self.seen == 0 {
            self.lo = lo;
            self.hi = hi;
        } else {
            self.lo = self.lo.min(lo);
            self.hi = self.hi.max(hi);
        }
        self.seen += count;
    }
}

impl Peaks {
    fn add(&mut self, q: &Node) {
        self.count += 1;
        for (a, key) in self.axes.iter_mut().zip(["ang_xz", "ang_yz"]) {
            if q.child(key).is_some() {
                let v = q.num(key);
                a.include(1, v, v);
            }
        }
        for (i, k) in ["ang_vers_norm", "ang_vers_norm_SR"].into_iter().enumerate() {
            if q.child(k).is_some() {
                self.seen[i] += 1;
                self.max[i] = self.max[i].max(q.num(k));
            }
        }
    }
    fn merge(&mut self, other: &Self) {
        self.count += other.count;
        for i in 0..2 {
            self.seen[i] += other.seen[i];
            self.max[i] = self.max[i].max(other.max[i]);
            let a = &other.axes[i];
            self.axes[i].include(a.seen, a.lo, a.hi);
        }
    }
    fn check(&self, n: &Node, kind: &str, report: &mut FrameCheck) {
        let Some(block) = n.child("angoli") else { return };
        if n.children("angoli").count() != 1 {
            report.discrepancies += 1;
            report.error.get_or_insert_with(|| format!("The saved {kind} has more than one block of angles."));
            return;
        }
        let invalid = |key: &str| {
            block.children(key).count() != 1 || block.child(key).is_none_or(|q| !q.kids.is_empty() || !finite(&q.text))
        };
        // TU279. Compare the signed limits to the points, independent of
        // any ranges reported on the intervening cuts or faces.
        for (axis, which, keys) in [
            (&self.axes[0], "axial", ["ang_xz_min", "ang_xz_max"]),
            (&self.axes[1], "transverse", ["ang_yz_min", "ang_yz_max"]),
        ] {
            for (key, want) in keys.into_iter().zip([axis.lo, axis.hi]) {
                if block.child(key).is_none() {
                    continue;
                }
                if self.count == 0 || self.count != axis.seen {
                    report.incomplete_limits += 1;
                    continue;
                }
                let error = (block.num(key) - want).abs();
                report.signed_limits += 1;
                report.max_limit_error_deg = report.max_limit_error_deg.max(error);
                if !error.is_finite() || error > DEGREES || invalid(key) {
                    report.discrepancies += 1;
                    report.error.get_or_insert_with(|| {
                        format!(
                            "The saved {kind} {which} angle range disagrees with its points. Check the original CAM."
                        )
                    });
                }
            }
        }
        for (i, k) in ["ang_conico_max", "ang_conico_SR_max"].into_iter().enumerate() {
            if block.child(k).is_none() {
                continue;
            }
            if self.count == 0 || self.count != self.seen[i] {
                report.incomplete_peaks += 1;
                continue;
            }
            let recorded = block.num(k);
            let error = (recorded - self.max[i]).abs();
            report.angle_peaks += 1;
            report.max_peak_error_deg = report.max_peak_error_deg.max(error);
            if !error.is_finite() || error > DEGREES || invalid(k) {
                report.discrepancies += 1;
                let which = ["surface", "section reference"][i];
                report.error.get_or_insert_with(|| {
                    format!("The saved {kind} {which} angle maximum disagrees with its path. Check the original CAM.")
                });
            }
        }
    }
}

impl FrameCheck {
    pub(super) fn inspect(root: &Node, cam: &TubeCam, targets: [&str; 2]) -> Self {
        let mut out = Self::default();
        out.walk(root, "", false, cam);
        out.check_peaks(root);
        out.travel = links::Check::inspect(root, cam.cam_inch, targets);
        if let Some(reason) = &out.travel.error {
            out.discrepancies += 1;
            out.error.get_or_insert_with(|| reason.clone());
        }
        if out.points == 0 {
            out.error = Some("No saved path points. Export complete CAM.".into());
        }
        out
    }
    pub fn matches(&self) -> bool {
        self.points > 0 && self.error.is_none()
    }

    fn check_peaks(&mut self, root: &Node) {
        let Some(contours) = root.child("geometrie") else { return };
        let mut part = Peaks::default();
        for g in contours.children("info_geo") {
            let mut cut = Peaks::default();
            if let Some(faces) = g.child("facce") {
                for f in faces.children("info_faccia") {
                    let mut face = Peaks::default();
                    if let Some(pts) = f.child("punti") {
                        for q in pts.children("punto") {
                            face.add(q)
                        }
                    }
                    face.check(f, "face", self);
                    cut.merge(&face);
                }
            }
            cut.check(g, "cut", self);
            part.merge(&cut);
        }
        if let Some(info) = root.child("info_pezzo") {
            part.check(info, "part", self)
        }
    }

    fn walk(&mut self, node: &Node, parent: &str, reverse: bool, cam: &TubeCam) {
        let reverse = reverse || node.tag == "rapidi_invertiti";
        if matches!(node.tag.as_str(), "pt_inizio" | "pt_fine" | "punto") {
            self.points += 1;
            self.reverse_points += usize::from(reverse);
            self.face_starts += usize::from(node.tag == "pt_inizio" && parent == "info_faccia");
            if let Err(problem) = self.test(node, cam) {
                self.discrepancies += 1;
                self.error.get_or_insert_with(|| {
                    format!(
                        "{}CAM point {}. {problem} Check the original path and export it again.",
                        if reverse { "Reverse travel, " } else { "" },
                        self.points
                    )
                });
            }
            return;
        }
        if node.tag == "info_faccia"
            && let (Some(a), Some(b)) = (node.child("pt_inizio"), node.at("punti/punto"))
            && {
                let (mut a, mut b) = (point(a), point(b));
                let angle = a.front.take().zip(b.front.take());
                a != b || angle.is_some_and(|(x, y)| (x - y).abs() > DEGREES)
            }
        {
            self.discrepancies += 1;
            self.error.get_or_insert_with(|| {
                format!(
                    "The start of face {} disagrees with its first point. Export the whole path again.",
                    self.face_starts + 1
                )
            });
        }
        for kid in &node.kids {
            self.walk(kid, &node.tag, reverse, cam);
        }
    }

    fn test(&mut self, n: &Node, cam: &TubeCam) -> Result<(), &'static str> {
        let scale = if cam.cam_inch { MM_PER_INCH } else { 1. };
        for tag in ["pt_3d", "versore", "normale", "pt_2d", "accensione"] {
            if n.children(tag).count() != 1 {
                return Err("A position, direction or laser state is missing or repeated.");
            }
        }
        let turned = n.child("pt_2d").unwrap();
        if ["a", "y_disass", "z"].iter().any(|s| turned.children(s).count() != 1) {
            return Err("A turned coordinate is missing or repeated.");
        }
        let angle_tags = ["ang_xz", "ang_yz", "ang_vers_norm", "ang_vers_norm_SR"];
        for &tag in angle_tags.iter().chain(["spessore", "raggiatura", "ang_fronte"].iter()) {
            if n.children(tag).count() > 1 || n.child(tag).is_some_and(|v| !v.kids.is_empty() || !finite(&v.text)) {
                return Err("A path value is invalid or repeated.");
            }
        }
        self.complete_angles += usize::from(angle_tags.iter().all(|tag| n.child(tag).is_some()));
        let q = point(n);
        if let Some(a) = q.front {
            self.front_angles += 1;
            self.max_abs_front_deg = self.max_abs_front_deg.max(a.abs());
        }
        let normal = n.xyz_or("normale", f64::NAN);
        if !q.p.iter().chain(&q.v).chain(&normal).all(|v| v.is_finite()) {
            return Err("The point, tool and normal each need three finite coordinates.");
        }
        let unit = (length(q.v) - 1.).abs().max((length(normal) - 1.).abs());
        if !unit.is_finite() || unit > UNIT {
            return Err("The tool or surface normal is not a unit vector.");
        }
        self.max_vector_error = self.max_vector_error.max(unit);
        let [vx, vy, vz] = q.v;
        let [nx, ny, nz] = normal;
        if vy.hypot(vz) < UNIT || ny.hypot(nz) < UNIT {
            return Err("The direction along the bar has no well-defined turn.");
        }
        let turn = turn_error(q.a, vy.atan2(vz).to_degrees());
        let (s, c) = q.a.to_radians().sin_cos();
        let [_, y, z] = q.p;
        let gap = ((c * y - s * z - q.y2d).hypot(s * y + c * z - q.z2d)) * scale;
        if !gap.is_finite() || !turn.is_finite() {
            return Err("The turned position cannot be calculated.");
        }
        self.max_turn_error_deg = self.max_turn_error_deg.max(turn);
        self.max_position_error_mm = self.max_position_error_mm.max(gap);
        if turn > DEGREES {
            return Err("The saved turn disagrees with the tool direction.");
        }
        if gap > MM {
            return Err("The turned coordinates disagree with the 3D position.");
        }
        let cross = [vy * nz - vz * ny, vz * nx - vx * nz, vx * ny - vy * nx];
        let dot = vx * nx + vy * ny + vz * nz;
        // The reference cone can differ from both the physical surface
        // angle and the axial head angle, even on a sharp box.
        if n.child("ang_vers_norm_SR").is_some()
            && let Some(expected) = cam.reference_angle(&q)
        {
            let diff = (q.tilt_sr - expected).abs();
            self.reference_angles += 1;
            self.max_reference_error_deg = self.max_reference_error_deg.max(diff);
            if diff > DEGREES {
                return Err("The recorded reference angle disagrees with the section pivot and tool direction.");
            }
        }
        let mut angle = 0.0_f64;
        if n.child("ang_xz").is_some() {
            angle = angle.max((q.ang_xz - vx.atan2(vy.hypot(vz)).to_degrees()).abs());
        }
        if n.child("ang_yz").is_some() {
            angle = angle.max(turn_error(q.ang_yz, cross[0].atan2(vy * ny + vz * nz).to_degrees()));
        }
        if n.child("ang_vers_norm").is_some() {
            angle = angle.max((q.tilt - length(cross).atan2(dot).to_degrees()).abs());
        }
        self.max_angle_error_deg = self.max_angle_error_deg.max(angle);
        if angle > DEGREES {
            return Err("The recorded angles disagree with the tool and surface normal.");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubecam::parse_xml;

    // A fixed transverse head on a curved wall. The turn is zero, the
    // cone is 30 degrees and the normal is 30 degrees to the right.
    const Q: &str = r#"<punto><pt_3d x="121" y="5" z="8.660254038"/><versore x="0" y="0" z="1"/><normale x="0" y="0.5" z="0.8660254038"/><ang_xz>0</ang_xz><ang_yz>-30</ang_yz><ang_vers_norm>30</ang_vers_norm><ang_vers_norm_SR>30</ang_vers_norm_SR><pt_2d><a>360</a><y_disass>5</y_disass><z>8.660254038</z></pt_2d><accensione>1</accensione></punto>"#;
    fn check(s: &str, inch: bool) -> FrameCheck {
        FrameCheck::inspect(&parse_xml(s).unwrap(), &TubeCam { cam_inch: inch, ..Default::default() }, ["", ""])
    }
    #[test]
    fn fixed_axis_turn_and_tilt_are_independent() {
        let result = check(Q, false);
        assert!(result.matches() && result.complete_angles == 1);
        assert!(check(&Q.replace(">30</ang_vers_norm_SR>", ">0</ang_vers_norm_SR>"), false).matches());
        let v = check(&Q.replace("y_disass>5", "y_disass>5.00001"), true);
        assert!(!v.matches() && (v.max_position_error_mm - 0.000254).abs() < 1e-9);
        assert!(check(&Q.replace("y_disass>5", "y_disass>5.00001"), false).matches());
    }
    #[test]
    fn section_reference_checks_include_travel_and_independent_peaks() {
        let cam = TubeCam { section: 1, dim_x: 20., dim_y: 20., wall: 1., ..Default::default() };
        let run = |text: &str| FrameCheck::inspect(&parse_xml(text).unwrap(), &cam, ["", ""]);
        let maxima = "<angoli><ang_conico_max>30</ang_conico_max><ang_conico_SR_max>30</ang_conico_SR_max></angoli>";
        let xml = format!(
            "<Progetto><info_pezzo>{maxima}</info_pezzo><geometrie><info_geo>{maxima}<facce><info_faccia>{maxima}<punti>{Q}</punti></info_faccia></facce></info_geo></geometrie><rapidi_invertiti>{Q}</rapidi_invertiti></Progetto>"
        );
        let ok = run(&xml);
        assert!(ok.matches());
        assert_eq!((ok.reference_angles, ok.angle_peaks, ok.reverse_points, ok.incomplete_peaks), (2, 6, 1, 0));
        let missing = run(&xml.replace("<ang_vers_norm_SR>30</ang_vers_norm_SR>", ""));
        assert_eq!((missing.reference_angles, missing.angle_peaks, missing.incomplete_peaks), (0, 3, 3));
        let changed = run(&xml.replacen("<ang_conico_max>30", "<ang_conico_max>39", 1));
        assert!(!changed.matches() && changed.max_peak_error_deg == 9.);
        let changed = run(&xml.replace(">30</ang_vers_norm_SR>", ">3</ang_vers_norm_SR>"));
        assert_eq!(changed.discrepancies, 5);
        assert!(changed.error.unwrap().contains("reference angle"));
    }

    #[test]
    fn angle_limits_exclude_zero_for_a_one_sided_face_and_incomplete_data_earns_no_check() {
        let lo = "<ang_yz_min>-30</ang_yz_min>";
        let limits = format!(
            "<angoli>{lo}<ang_yz_max>-30</ang_yz_max><ang_xz_min>0</ang_xz_min><ang_xz_max>0</ang_xz_max></angoli>"
        );
        let xml = format!(
            "<cam><info_pezzo>{limits}</info_pezzo><geometrie><info_geo>{limits}<facce><info_faccia>{limits}<punti>{Q}</punti></info_faccia></facce></info_geo></geometrie></cam>"
        );
        let compare = |s: &str| check(s, false);
        let r = compare(&xml);
        assert!(r.matches());
        assert_eq!((r.signed_limits, r.incomplete_limits), (12, 0));
        let incomplete = compare(&xml.replace("<ang_xz>0</ang_xz>", ""));
        assert_eq!((incomplete.signed_limits, incomplete.incomplete_limits), (6, 6));
        for (a, b) in [
            ("<ang_yz_max>-30", "<ang_yz_max>0".into()),
            ("<ang_xz_min>0", "<ang_xz_min>NaN".into()),
            ("<ang_xz_max>0", "<ang_xz_max><x/>".into()),
            (lo, lo.repeat(2)),
            (limits.as_str(), limits.repeat(2)),
        ] {
            let r = compare(&xml.replacen(a, &b, 1));
            assert!(!r.matches() && r.discrepancies == 1, "{r:?}");
        }
    }

    #[test]
    fn corner_rays_include_only_real_heels() {
        let mut cam = TubeCam { section: 3, dim_x: 80., dim_y: 50., wall: 4., ..Default::default() };
        let ray =
            |c: &TubeCam, y, z, v| c.reference_angle(&CamPoint { p: [128., y, z], v, ..Default::default() }).unwrap();
        let side = [0., -1., 0.];
        let bottom = [0., 0., -1.];
        let expected = 0.5_f64.atan().to_degrees();
        assert!((ray(&cam, -40., 22., side) - expected).abs() < 1e-10);
        assert_eq!(ray(&cam, -40., 19., side), 0.);
        cam.section = 10;
        assert_eq!(ray(&cam, -40., 25., side), 0.);
        assert!((ray(&cam, -40., -22., side) - expected).abs() < 1e-10);
        cam.section = 11;
        assert_eq!(ray(&cam, 40., -25., bottom), 0.);
        assert!((ray(&cam, -37., -25., bottom) - expected).abs() < 1e-10);
        cam.section = 67;
        assert_eq!(ray(&cam, -40., -25., bottom), 0.);
        assert!((ray(&cam, 37., -25., bottom) - expected).abs() < 1e-10);
    }

    #[test]
    fn reverse_movements_and_duplicate_fields_are_checked() {
        for (a, b) in [
            (">360<", ">359<"),
            (">-30<", ">30<"),
            ("30</ang_vers_norm>", "0</ang_vers_norm>"),
            ("<a>", "<a>0</a><a>"),
            ("x=\"0\" y=\"0.5\"", "y=\"0.5\""),
            ("0.8660254038", "0.8661"),
            ("<versore x=\"0\" y=\"0\" z=\"1\"", "<versore x=\"1\" y=\"0\" z=\"0\""),
            ("<ang_xz>0", "<ang_xz>1"),
        ] {
            let r = check(&format!("<root>{Q}<rapidi_invertiti>{}</rapidi_invertiti></root>", Q.replace(a, b)), false);
            assert_eq!((r.points, r.reverse_points, r.discrepancies), (2, 1, 1), "{a}");
            assert!(r.error.unwrap().contains("Reverse"));
        }
    }
}
