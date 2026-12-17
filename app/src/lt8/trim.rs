//! TL126, TL127. The bar-end trim and weld cleaning are separate,
//! single-contour programs sampled from the section at X=0. They do not
//! inherit holes, lead choices or bevels from the manufactured part.

use super::{CamPoint, Geo, Machine, TubeCam, Writer, dist, face, geo, points_equal, turn_of, unit, write_program};
use crate::engine::tubecam::{CamContour, CamFace, CamRapid};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const TRIM_NOTE: &str = "Taglio parametrico di Intestatura Barra generato dal Post Processor";
const WELD_NOTE: &str = "Taglio parametrico di Pulizia del Tubo Pre-Ricerca-Saldatura generato dal Post Processor";

struct Path {
    faces: Vec<CamFace>,
    linear: f64,
    angular: f64,
    chord: f64,
    speed: u8,
    wall: f64,
}

/// TL275. Length of the stock edge, before outside approach and exit.
fn speed(length: f64) -> u8 {
    if length < 24.0 {
        1
    } else if length <= 48.0 {
        2
    } else {
        3
    }
}

fn sample(y: f64, z: f64, direction: [f64; 2], normal: [f64; 2]) -> CamPoint {
    let v = [0.0, direction[0], direction[1]];
    let a = turn_of(v);
    let (s, c) = a.to_radians().sin_cos();
    CamPoint {
        p: [0.0, y, z],
        v,
        n: [0.0, normal[0], normal[1]],
        a,
        y2d: c * y - s * z,
        z2d: s * y + c * z,
        ..Default::default()
    }
}

/// A point on a flat expressed in the frame turned under the head.
fn on_flat(a: f64, u: f64, depth: f64) -> CamPoint {
    let (s, c) = a.sin_cos();
    sample(c * u + s * depth, c * depth - s * u, [s, c], [s, c])
}

impl Path {
    fn new(cam: &TubeCam, m: &Machine) -> Self {
        let tolerance = |input: f64, key, default, fallback| {
            let v = if input > 0.0 {
                input
            } else {
                m.num("Parameters", key, default)
            };
            if v > 0.0 && v.is_finite() { v } else { fallback }
        };
        Self {
            faces: Vec::new(),
            linear: tolerance(cam.tol_lin, "dTolleranzaLineare", 10.0, 5.0),
            angular: tolerance(cam.tol_ang, "dTolleranzaAngolare", 5.0, 4.0),
            chord: tolerance(cam.tol_prec, "dTolleranzaCordaCurva", 0.02, 0.01),
            wall: cam.wall,
            speed: 3,
        }
    }

    fn end(&self) -> &CamPoint {
        self.faces.last().and_then(|f| f.points.last()).expect("a sampled face")
    }

    fn add(&mut self, kind: u16, sensor: bool, radius: Option<f64>, mut points: Vec<CamPoint>) -> &mut CamFace {
        let r = radius.unwrap_or(1000.0);
        for p in &mut points {
            p.wall = self.wall;
            p.radius = r;
        }
        let len = points.windows(2).map(|p| dist(p[0].p, p[1].p)).sum();
        self.faces.push(CamFace {
            kind,
            sensor,
            speed: self.speed,
            b3_const: true,
            r_min: r,
            r_max: r,
            r_mid: r,
            flat: radius.is_none(),
            len,
            start: points[0].clone(),
            points,
            ..Default::default()
        });
        self.faces.last_mut().unwrap()
    }

    /// Bound sampling before allocating, including when the tolerance
    /// rounds to zero in the angular conversion.
    fn count(steps: f64) -> Result<usize, String> {
        if !(1.0..=65536.0).contains(&steps) {
            return Err(
                "The trim would have an empty or excessively dense path. Check section dimensions and CAM tolerances."
                    .into(),
            );
        }
        Ok(steps as usize)
    }

    fn arc_steps(&self, degrees: f64, radius: f64, max_angle: f64) -> f64 {
        let mut step = max_angle;
        if self.chord < radius {
            step = step.min((2.0 * (1.0 - self.chord / radius).acos()).to_degrees());
        }
        (degrees / step).ceil().abs()
    }

    fn line(&mut self, a: f64, from: (f64, f64), to: f64, kind: u16, sensor: bool) -> Result<(), String> {
        let (u, z) = from;
        let n = Self::count(((to - u).abs() / self.linear).ceil())?;
        let pts = (0..=n)
            .map(|j| on_flat(a, u + j as f64 / n as f64 * (to - u), z))
            .collect();
        self.add(kind, sensor, None, pts);
        Ok(())
    }

    /// Invert the actual last point at each boundary. Reconstructing the
    /// next start from nominal dimensions changes half-unit rounding.
    fn local(&self, a: f64) -> (f64, f64) {
        let [_, y, z] = self.end().p;
        let (s, c) = a.sin_cos();
        (c * y - s * z, s * y + c * z)
    }

    fn flat(&mut self, a: f64, to: f64, sensor: bool) -> Result<(), String> {
        self.line(a, self.local(a), to, face::CUT, sensor)
    }

    /// TL272. Open stock is dimensioned by stations on each real flat.
    /// The last sample of a bend is the next line's measured start.
    /// Keep declared line endpoints independent of interpolation roundoff.
    fn span(&mut self, from: CamPoint, to: &CamPoint, kind: u16, sensor: bool) -> Result<(), String> {
        let length = dist(from.p, to.p);
        let n = Self::count((length / self.linear).ceil())?;
        let mut points = Vec::with_capacity(n + 1);
        let (u, z, a) = (from.y2d, from.z2d, from.a * PI / 180.);
        points.push(from);
        for j in 1..=n {
            points.push(on_flat(a, u + j as f64 / n as f64 * (to.y2d - u), z));
        }
        self.add(kind, sensor, None, points).len = length;
        Ok(())
    }

    /// TL182. Cast rays from the tool pivot. At a small outside radius
    /// the first and last rays intersect a flat, with a fixed surface
    /// normal, even though the tool direction is already changing.
    fn bend(&mut self, a: f64, sweep: f64, pivot: f64, r: f64, step: f64) -> Result<(), String> {
        self.bend_from(a, sweep, pivot, r, step, self.local(a))
    }
    fn bend_from(
        &mut self,
        a: f64,
        sweep: f64,
        pivot: f64,
        r: f64,
        step: f64,
        (u, v): (f64, f64),
    ) -> Result<(), String> {
        let [_, y, z] = on_flat(a, u, v - pivot).p;
        let n = Self::count(((2.0 - r / pivot) * self.arc_steps(sweep.to_degrees(), pivot, step)).ceil())?;
        let n = n + n % 2;
        let dy = (pivot - r).copysign(y);
        let dz = (pivot - r).copysign(z);
        let edge = ((pivot - r) / pivot).atan();
        let mut pts = Vec::with_capacity(n + 1);
        for j in 0..=n {
            let b = j as f64 * (sweep / n as f64);
            let (s, c) = (a + b).sin_cos();
            let left = b.abs();
            let right = sweep.abs() - left;
            let (d, normal) = if r == 0.0 || left < edge || right <= edge {
                let (sn, cn) = if left < edge { a } else { a + sweep }.sin_cos();
                (pivot / left.min(right).cos(), [sn, cn])
            } else {
                let proj = dy * s + dz * c;
                let d = proj + (r * r - dy * dy - dz * dz + proj * proj).max(0.0).sqrt();
                (d, [(d * s - dy) / r, (d * c - dz) / r])
            };
            pts.push(sample(y + d * s, z + d * c, [s, c], normal));
        }
        let f = self.add(face::CUT, true, Some(r), pts);
        // TL273. The ray changes direction before leaving the flat.
        // The exact sharp-corner contact belongs to the outgoing face.
        if pivot > r {
            f.r_max = 1000.;
        }
        for (j, q) in f.points.iter_mut().enumerate() {
            let turn = (j as f64 * (sweep / n as f64)).abs();
            if turn < edge || turn > sweep.abs() - edge {
                q.radius = 1000.;
            }
            f.cone_max = f.cone_max.max(super::angle_deg(q.v, q.n));
        }
        // TL274. Physical travel includes both straight shoulders and
        // the actual bend. A sum of chords cuts across the corner.
        f.len = 2. * (pivot - r) + r * sweep.abs();
        Ok(())
    }

    fn ellipse(&mut self, w: f64, h: f64) -> Result<(), String> {
        if TAU * w <= 5.0 {
            return Err("The tube is too small for a 5 mm end approach.".into());
        }
        self.speed = if w == h { speed(TAU * w) } else { 3 };
        for (start, sweep) in [(0.0, TAU - 5.0 / w), (TAU - 5.0 / w, 4.0 / w), (TAU - 1.0 / w, 1.0 / w)] {
            let n = Self::count(self.arc_steps(sweep.to_degrees(), w, self.angular))?;
            let pts = (0..=n)
                .map(|i| {
                    let (s, c) = (start + i as f64 * (sweep / n as f64)).sin_cos();
                    let [_, b, d] = unit([0.0, h * s, w * c]);
                    sample(w * s, h * c, [b, d], [b, d])
                })
                .collect();
            self.add(face::CUT, true, Some((w + h) / 2.0), pts);
        }
        Ok(())
    }

    fn closed(&mut self, section: i64, w: f64, h: f64, r: f64, p: f64) -> Result<(), String> {
        let left = if section == 4 { h } else { p };
        let right = if matches!(section, 4 | 5) { h } else { p };
        let start = (left - right) / 2.0;
        if w <= start + right || (section != 4 && h <= p) {
            return Err("No room for the trim's corner turns. Check the radius, wall and section sizes.".into());
        }
        let perimeter = match section {
            4 => 4.0 * (w - h) + TAU * h,
            5 => 2.0 * (2.0 * w - h - r) + 2.0 * (h - r) + PI * (h + r),
            _ => 4.0 * (w + h - 2.0 * r) + TAU * r,
        };
        self.speed = speed(perimeter);
        self.line(0.0, (start, h), w - right, face::CUT, true)?;
        for (i, pivot) in [right, left].into_iter().enumerate() {
            let a = i as f64 * PI;
            if (section == 4) || (section == 5 && i == 0) {
                let step = if section == 4 { self.linear } else { self.angular };
                self.bend(a, PI, h, h, step)?;
            } else {
                self.bend(a, FRAC_PI_2, pivot, r, self.angular)?;
                self.flat(a + FRAC_PI_2, h - pivot, true)?;
                self.bend(a + FRAC_PI_2, FRAC_PI_2, pivot, r, self.angular)?;
            }
            if i == 0 {
                self.flat(PI, w - left, true)?;
            }
        }
        for d in [5.0, 1.0, 0.0] {
            if w - left + start > d {
                self.flat(0.0, start - d, true)?;
            }
        }
        Ok(())
    }

    /// The first and last flats each have a free edge. In the turned
    /// frame an L goes in the positive direction and U and C in the
    /// negative direction. Tracking is off at both toes.
    fn open(&mut self, section: i64, w: f64, h: f64, r: f64, p: f64) -> Result<(), String> {
        let (mut a, sign, first, depth, last, turns, perimeter) = match section {
            8 => (0.0, -1.0, w, self.wall / 2.0, w, 0, 2.0 * w),
            9 | 67 => (
                PI,
                if section == 9 { 1.0 } else { -1.0 },
                w,
                h,
                h,
                1,
                2.0 * (w + h - r) + FRAC_PI_2 * r,
            ),
            10 => (3.0 * FRAC_PI_2, -1.0, h, w, h, 2, 2.0 * w + 4.0 * (h - r) + PI * r),
            11 => (0.0, -1.0, w, h, w, 2, 4.0 * (w - r) + 2.0 * h + PI * r),
            _ => return Err("This opening has no standard LT8 bar-end trim (FEATURES TUB-39).".into()),
        };
        self.speed = speed(perimeter);
        let extension = (self.wall + 2.0).clamp(3.0, 8.0);
        let margin = 5.0_f64.min(if turns == 0 { w - 1.0 } else { 2.0 * last - p - 1.0 });
        if margin <= 1.0 || (turns == 2 && depth <= p) {
            return Err("The free edge is too short for the trim's height sample and exit. Check the section.".into());
        }
        let station = |a: f64, u: f64, z: f64| CamPoint { y2d: u, z2d: z, a: a.to_degrees(), ..on_flat(a, u, z) };
        let toe = station(a, -sign * first, depth);
        self.span(station(a, -sign * (first + extension), depth), &toe, face::LEAD_OUTSIDE, false)?;
        let mut from = station(a, -sign * (first - margin), depth);
        self.span(toe, &from, face::CUT, false)?;
        for i in 0..turns {
            let (along, across) = if i == 0 { (first, depth) } else { (depth, first) };
            let tangent = station(a, sign * (along - p), across);
            self.span(from, &tangent, face::CUT, true)?;
            self.bend_from(a, sign * FRAC_PI_2, p, r, self.angular, (tangent.y2d, tangent.z2d))?;
            a = (a + sign * FRAC_PI_2).rem_euclid(TAU);
            from = self.end().clone();
        }
        let out = if turns == 1 { first } else { depth };
        for (d, kind, sensor) in [
            (-margin, face::CUT, true),
            (-1., face::CUT, false),
            (0., face::CUT, false),
            (extension, face::EXIT_OUTSIDE, false),
        ] {
            let to = station(a, sign * (last + d), out);
            self.span(from, &to, kind, sensor)?;
            from = to;
        }
        Ok(())
    }

    fn contour(mut self, cam: &TubeCam, weld: bool) -> Result<CamContour, String> {
        let (w, h, r) = (cam.dim_x / 2.0, cam.dim_y / 2.0, cam.corner_r);
        if ![w, h, r, self.wall].into_iter().all(f64::is_finite) || w < h || h <= 0.0 || r < 0.0 || self.wall <= 0.0 {
            return Err("Check section width, height, outside radius and wall before making the straight trim.".into());
        }
        let p = r.max(1.5 * self.wall);
        match cam.section {
            1 | 7 => self.ellipse(w, h)?,
            2..=5 => self.closed(cam.section, w, h, r, p)?,
            8..=11 | 67 => self.open(cam.section, w, h, r, p)?,
            _ => {
                return Err(format!(
                    "No standard straight trim for LT8 section {} (FEATURES TUB-39).",
                    cam.section
                ));
            }
        }
        self.faces[0].start.laser = 1;
        self.faces.last_mut().unwrap().points.last_mut().unwrap().laser = 2;
        let mut contour = CamContour {
            kind: if weld { geo::WELD_CLEAN } else { geo::TRIM },
            b3_const: true,
            velo: self.speed,
            trim_kind: 1,
            len: self.faces.iter().map(|f| f.len).sum(),
            faces: self.faces,
            ..Default::default()
        };
        if weld {
            contour.options.push((3, "2".into()));
        }
        Ok(contour)
    }
}

/// Standard end traversal, before a native design's plane, bevel or
/// opposite end direction is applied (TU43).
pub(crate) fn end_shape(cam: &TubeCam, machine: &Machine) -> Result<CamContour, String> {
    Path::new(cam, machine).contour(cam, false)
}

fn make_part(cam: &TubeCam, machine: &Machine, weld: bool) -> Result<TubeCam, String> {
    machine.check_trim_inputs(cam)?;
    let contour = Path::new(cam, machine).contour(cam, weld)?;
    let mut approach = CamRapid {
        end: Some(contour.faces[0].start.clone()),
        ..Default::default()
    };
    if let Some(pair) = contour.faces.windows(2).find(|f| !f[0].sensor && f[1].sensor) {
        approach.sampling.push(pair[1].start.clone());
    }
    let exit = CamRapid {
        kind: 99,
        start: contour.faces.last().and_then(|f| f.points.last()).cloned(),
        ..Default::default()
    };
    let mut options = cam.part_options.clone();
    options.retain(|(k, _)| !matches!(k, 11 | 14 | 48));
    options.push((14, if weld { WELD_NOTE } else { TRIM_NOTE }.into()));
    Ok(TubeCam {
        part_kind: if weld { 101 } else { 100 },
        material: cam.material.clone(),
        section: cam.section,
        dim_x: cam.dim_x,
        dim_y: cam.dim_y,
        wall: cam.wall,
        corner_r: cam.corner_r,
        corner_r1: cam.corner_r1,
        cad_inch: cam.cad_inch,
        envelope: cam.envelope.clone(),
        part_options: options,
        contours: vec![contour],
        rapids: vec![approach, exit],
        machine_family: cam.machine_family.clone(),
        machine_version: cam.machine_version.clone(),
        guid_doc: cam.guid_doc.clone(),
        guid_cam: cam.guid_cam.clone(),
        path_doc: cam.path_doc.clone(),
        ..Default::default()
    })
}

pub fn straight_trim(cam: &TubeCam, machine: &Machine, stamp: &str) -> Result<super::Posted, String> {
    inspect_trim(cam, machine, stamp, super::trace::Level::Off)
}

pub(crate) fn inspect_trim(
    cam: &TubeCam,
    machine: &Machine,
    stamp: &str,
    level: super::trace::Level,
) -> Result<super::Posted, String> {
    let part = make_part(cam, machine, false)?;
    let mut post = write_program(&part, machine, stamp, None, level)?;
    for c in &mut post.trace {
        c.operation = "Straight trim";
    }
    Ok(post)
}

/// TL274. The height switch counts back over signed turns on a newly
/// generated bar trim. Keep that bookkeeping out of distances in the
/// drawing and leave a supplied CAM span unchanged.
pub(super) fn switch_length(cam: &TubeCam, face: &CamFace) -> f64 {
    if cam.part_kind == 100 && cam.source_points == 0 && matches!(cam.section, 10 | 11 | 67) && !face.flat {
        let r = face.r_mid;
        2. * ((1.5 * cam.wall).max(r) - r) - r * FRAC_PI_2
    } else {
        face.len
    }
}

pub fn weld_eligible(cam: &TubeCam) -> bool {
    matches!(cam.section, 1..=5 | 7)
}

pub(super) struct Weld {
    pub step: String,
    pub repeats: String,
    index: String,
}

pub fn weld_clean(cam: &TubeCam, machine: &Machine, stamp: &str) -> Result<String, String> {
    if !weld_eligible(cam) {
        return Err("This section has no weld pre-clean program.".into());
    }
    let variable = |key, default| -> Result<String, String> {
        let s = machine
            .text("Parameters", key)
            .unwrap_or(default)
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        if s.is_empty() || !s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!(
                "Check the weld pre-clean variable {key} in the machine settings."
            ));
        }
        Ok(s.into())
    };
    let pass = Weld {
        step: variable("sWeldPreCleanCicleDXRep", "lkWeldPreCleanStep")?,
        repeats: variable("sWeldPreCleanCicleNumRep", "lkWeldPreCleanRep")?,
        index: variable("sWeldPreCleanCicleIndexRep", "lkWeldPreCleanCount")?,
    };
    write_program(&make_part(cam, machine, true)?, machine, stamp, Some(&pass), super::trace::Level::Off).map(|x| x.main)
}

impl Writer<'_> {
    /// TL127. The loop advances X between passes. Each move in its body
    /// therefore carries only the transverse position and tool direction.
    pub(super) fn cleaning_pass(&mut self, pass: &Weld, g: &Geo, setup: &[String]) -> Result<(), String> {
        let Weld { step, repeats, index } = pass;
        self.out(";---------------- Inizio geometria n° 1 -----------------");
        for line in setup {
            self.out(line);
        }
        self.out(";Marcatura");
        self.out(&format!("pGeoInit(1,0,{step}*{repeats})"));
        self.out("bDoLbl\"pLdiInit\"eDo");
        let mut last = g.start();
        self.out(&self.cycle("pLeadIn(", last, None, 0.0, last.trc[0], ",29)"));
        self.out("bDoFix\"pLdiTerm(29)\"eDo");
        self.out(&format!("For {index}=0 to {repeats}-1"));
        self.out(&format!("   If ({index}>0)"));
        self.out(&format!("      G1 X=IC({step})"));
        self.out("   EndIf");
        let mut first = true;
        for q in g.faces.iter().flat_map(|f| f.pts.iter().skip(2)) {
            if points_equal(q, last) {
                continue;
            }
            if super::angle_deg(q.v, last.v).abs() > 91.0 {
                return Err("The weld pre-clean turns the tool more than 91 degrees between points.".into());
            }
            let text = if first {
                self.full_point(q)
            } else {
                self.modal_point(q, last)
            };
            self.out(&format!("   {}", text.strip_prefix("X0 ").unwrap_or(&text)));
            last = q;
            first = false;
        }
        self.out("EndFor");
        self.out("bDoLbl\"pExtInit\"eDo");
        let end = self.cycle("pGeoExt(", last, None, 0.0, last.trc[0], ")");
        self.out(&end.replacen("pGeoExt(0,", &format!("pGeoExt({step}*{repeats},"), 1));
        self.out("bDoLbl\"pExtTerm\"eDo");
        self.out("pGeoTerm");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubebench::demo;

    fn profile(section: i64) -> TubeCam {
        let mut cam = crate::engine::tubecam::from_xml(&demo::cam_xml()).unwrap();
        cam.dim_x = 80.0;
        cam.dim_y = if section == 1 || section == 2 { 80.0 } else { 48.0 };
        cam.wall = 4.0;
        cam.corner_r = if matches!(section, 2 | 3 | 5) { 6.0 } else { 0.0 };
        cam.section = section;
        cam
    }

    #[test]
    fn free_edges_have_separate_approach_tracking_and_escape() {
        let machine = Machine::from_ini(demo::MACHINE_INI);
        for (section, start, end, mask, span, heels) in [
            (9, [40.0, -24.0], [-40.0, 24.0], "1100", 90, 1),
            (67, [-40.0, -24.0], [40.0, 24.0], "0110", 90, 1),
            (10, [-40.0, 24.0], [40.0, 24.0], "1110", 180, 2),
            (11, [40.0, 24.0], [40.0, -24.0], "1101", 180, 2),
        ] {
            let cam = profile(section);
            let part = make_part(&cam, &machine, false).unwrap();
            let f = &part.contours[0].faces;
            let a = f[0].points.last().unwrap().p;
            let b = f.last().unwrap().start.p;
            assert!(
                dist(a, [0.0, start[0], start[1]]) < 1e-8 && dist(b, [0.0, end[0], end[1]]) < 1e-8,
                "section {section}: {a:?} to {b:?}"
            );
            assert_eq!(f[0].kind, face::LEAD_OUTSIDE);
            assert_eq!(f.last().unwrap().kind, face::EXIT_OUTSIDE);
            assert!((f[0].len - 6.0).abs() < 1e-8);
            assert_eq!(part.rapids[0].sampling, vec![f[2].start.clone()]);
            assert!(!f[0].sensor && !f[1].sensor && f[2].sensor && !f.last().unwrap().sensor);
            assert_eq!(f.iter().filter(|f| !f.flat).count(), heels);
            for q in f.iter().flat_map(|f| &f.points) {
                let [x, y, z] = q.p;
                assert_eq!(x, 0.0);
                let side = y.abs() - 40.0;
                let bottom = (z + 24.0).abs() < 1e-7;
                let on_surface = match section {
                    9 => bottom || (y + 40.0).abs() < 1e-7,
                    67 => bottom || (y - 40.0).abs() < 1e-7,
                    10 => bottom || side.abs() < 1e-7,
                    _ => bottom || (y + 40.0).abs() < 1e-7 || (z - 24.0).abs() < 1e-7,
                };
                assert!(on_surface, "section {section}: {y}, {z}");
            }
            let code = straight_trim(&cam, &machine, "01/01/2000 00:00:00").unwrap().main;
            assert!(
                code.contains(&format!("pSetNum(GEO_FACES_BITMASK,'B{mask}')")),
                "section {section}: {code}"
            );
            assert!(code.contains(&format!("GEO_ANGLES,2,0,{span})")));
            assert_eq!(code.matches("pCutOut(").count(), 1);
            assert!(!code.contains("pGeoExt("));
            assert!(!weld_eligible(&cam));
            assert!(weld_clean(&cam, &machine, "").is_err());
        }
        assert!(straight_trim(&profile(68), &machine, "").is_err());
    }

    #[test]
    fn trim_does_not_inherit_the_parts_hole_or_marking_settings() {
        let m = Machine::from_ini(&format!(
            "{}\n[Parameters]\nsWeldPreCleanCicleDXRep=Step\nsWeldPreCleanCicleIndexRep=Pass\nsWeldPreCleanCicleNumRep=Count",
            demo::MACHINE_INI
        ));
        for section in [1, 2, 3, 4, 5, 7] {
            let mut cam = profile(section);
            let trim = straight_trim(&cam, &m, "01/01/2000 00:00:00").unwrap().main;
            cam.contours.clear();
            cam.rapids.clear();
            cam.part_options.push((14, "ignore this note".into()));
            assert_eq!(trim, straight_trim(&cam, &m, "01/01/2000 00:00:00").unwrap().main);
            assert!(trim.contains("pSetNum(PART_MIN_LEN,0)") && trim.contains("pSetNums(GEO_ANGLES,2,0,360)"));
            assert!(trim.contains("pGeoExt(") && trim.contains(";pRst("));
            let weld = weld_clean(&cam, &m, "01/01/2000 00:00:00").unwrap();
            assert!(weld.contains("pSetNum(PART_MIN_LEN,Step*(Count-1))"));
            assert!(weld.contains("For Pass=0 to Count-1\r\n   If (Pass>0)\r\n      G1 X=IC(Step)"));
            assert!(weld.contains("pGeoExt(Step*Count,") && !weld.contains(";pRst("));
            assert!(!weld.contains("X0 ") && !weld.contains("ignore this note"));
        }
    }

    #[test]
    fn open_stock_uses_the_actual_distance_between_turned_stations() {
        let mut cam = profile(10);
        cam.dim_x = 28.;
        cam.dim_y = 19.;
        cam.wall = 0.8;
        cam.tol_lin = 5.;
        cam.tol_ang = 4.5;
        let path = end_shape(&cam, &Machine::default()).unwrap();
        let span = &path.faces[1];
        let length = dist(span.start.p, span.points.last().unwrap().p);
        assert!((length - 5.).abs() < 1e-12);
        assert_eq!(span.points.len(), 1 + (span.len / cam.tol_lin).ceil() as usize);
        assert!(span.points.windows(2).all(|p| dist(p[0].p, p[1].p) <= cam.tol_lin + 1e-12));
        cam.tol_lin = 4.999;
        assert_eq!(end_shape(&cam, &Machine::default()).unwrap().faces[1].points.len(), 3);
    }

    #[test]
    fn across_a_sharp_heel_the_row_angle_uses_the_surface_normal() {
        let default = Machine::from_ini(demo::MACHINE_INI);
        let by_face = Machine::from_ini(&format!(
            "{}\n[Parameters]\nbConsidera_angoli_nei_parametri_di_taglio=True",
            demo::MACHINE_INI
        ));
        for shape in [9, 10, 11, 67] {
            let mut cam = profile(shape);
            cam.tol_ang = 6.;
            let stock = make_part(&cam, &by_face, false).unwrap();
            let f = &stock.contours[0].faces[3];
            let apex = &f.points[f.points.len() / 2];
            assert!(dist(apex.n, f.points.last().unwrap().n) < 1e-10);
            assert_eq!((f.start.radius, f.points[0].radius, f.r_min, f.r_mid, f.r_max), (0., 1000., 0., 0., 1000.));
            assert!((f.cone_max - 45.).abs() < 1e-6);
            let baseline = inspect_trim(&cam, &default, "DEMO", super::super::trace::Level::Summary).unwrap();
            let review = inspect_trim(&cam, &by_face, "DEMO", super::super::trace::Level::Points).unwrap();
            assert_eq!(baseline.trace[0].faces[3].assigned_row, 22);
            let cut = &review.trace[0];
            assert_eq!(cut.operation, "Straight trim");
            assert_eq!(cut.max_head_tilt_degrees, 0.);
            assert_eq!(cut.faces[3].assigned_row, 10);
            assert!(matches!(cut.faces[3].row_selection, super::super::trace::RowSelection::Automatic {
                by_face: true, band: 7, corner: true, ..
            }));
            assert!((cut.faces[3].max_surface_angle_degrees - 45.).abs() < 1e-6);
            assert!(review.facts.rows.contains(&10));
            assert_eq!(review.main, straight_trim(&cam, &by_face, "DEMO").unwrap().main);
        }
    }

    #[test]
    fn the_switch_distance_can_be_signed_while_travel_stays_positive() {
        for shape in [9, 10, 11, 67] {
            let mut cam = profile(shape);
            cam.corner_r = 5.;
            let part = make_part(&cam, &Machine::default(), false).unwrap();
            let f = &part.contours[0].faces[3];
            assert_eq!(f.len, 2. + 5. * FRAC_PI_2);
            assert_eq!(switch_length(&part, f), 2. + if shape == 9 { 5. } else { -5. } * FRAC_PI_2);
            assert_eq!(switch_length(&cam, f), f.len);
            assert_eq!(f.r_max, 1000.);
            assert!(f.points.iter().any(|p| p.radius == 5.));
            assert!(f.points.iter().any(|p| p.radius == 1000.));
            assert_eq!(switch_length(&part, &part.contours[0].faces[2]), part.contours[0].faces[2].len);
        }
    }

    #[test]
    fn speeds_sampling_limits_and_asymmetric_radii() {
        assert_eq!([23.9, 24.0, 48.0, 48.1].map(speed), [1, 2, 2, 3]);
        let mut cam = profile(10);
        cam.corner_r = 2.0;
        let machine = Machine::default();
        let part = make_part(&cam, &machine, false).unwrap();
        for f in part.contours[0].faces.iter().filter(|f| !f.flat) {
            assert!(f.points.iter().any(|p| dist(p.n, p.v) > 0.1));
            assert!(f.points.iter().all(|p| (super::super::length(p.n) - 1.0).abs() < 1e-8));
        }
        cam.tol_prec = 1e-25;
        assert!(make_part(&cam, &machine, false).is_err());
        cam.tol_prec = 0.02;
        cam.tol_lin = 1e-30;
        assert!(make_part(&cam, &machine, false).is_err());
    }
}
