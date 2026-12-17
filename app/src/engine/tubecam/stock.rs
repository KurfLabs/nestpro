//! TL294–298, TU286. Check stock fields against the *drawn* stock.
//! The paired profile and index may agree with each other even when
//! the same value is wrong in both records.
use super::{Node, TubeCam};
use crate::engine::{
    tube::stock::{self, Plane, Properties},
    tubelt8,
};
use serde::Serialize;
use std::collections::BTreeSet;

mod outline;
pub use outline::Edges;

const MM: f64 = 0.00001;
const DEG: f64 = 0.00001;
const AREA: f64 = 0.00001;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Check {
    pub status: &'static str,
    pub error: Option<String>,
    pub missing: Vec<&'static str>,
    pub outline: Edges,
    pub calculated: Option<Properties>,
    pub area_error_mm2: Option<f64>,
    pub centre_error_mm: Option<f64>,
    pub sampled_radius_mm: Option<f64>,
    pub sampled_radius_error_mm: Option<f64>,
    pub box_clearance_error_mm: Option<f64>,
    pub support_positions: usize,
    pub across_positions: usize,
    pub max_support_error_mm: f64,
    pub max_across_error_mm: f64,
    pub planes: usize,
    pub max_contact_error_mm: f64,
    pub max_angle_error_deg: f64,
}

fn one<'a>(n: &'a Node, key: &str) -> Result<Option<&'a Node>, String> {
    let value = n.child(key);
    if n.children(key).count() > 1 {
        return Err(format!("Repeated stock field {key}."));
    }
    Ok(value)
}
fn field<'a>(n: &'a Node, key: &str) -> Result<&'a Node, String> {
    one(n, key)?.ok_or_else(|| format!("Missing stock field {key}."))
}
fn value(s: &str) -> Result<f64, String> {
    s.trim().parse::<f64>().ok().filter(|x| x.is_finite()).ok_or("Invalid stock number.".into())
}
fn read(n: &Node) -> Result<f64, String> {
    if !n.kids.is_empty() {
        return Err(format!("Unexpected entries in stock field {}.", n.tag));
    }
    value(&n.text)
}
fn difference(actual: f64, expected: f64, tol: f64, what: &str) -> Result<f64, String> {
    let error = (actual - expected).abs();
    if error <= tol {
        Ok(error)
    } else {
        Err(format!("The {what} differs from the stock drawing. Found {actual:.7}, expected {expected:.7}."))
    }
}
fn point(n: &Node, [y, z]: [f64; 2], what: &str) -> Result<f64, String> {
    let mut error: f64 = 0.;
    if !n.kids.is_empty() || !n.text.trim().is_empty() {
        return Err(format!("Check the {what} coordinates."));
    }
    for (key, v) in [("x", 0.), ("y", y), ("z", z)] {
        let d = difference(value(n.attr(key).unwrap_or(""))?, v, MM, what)?;
        error = error.max(d);
    }
    Ok(error)
}

impl Check {
    pub(in crate::engine) fn inspect(root: &Node, cam: &TubeCam) -> Self {
        let mut r = Self {
            status: "unverified",
            outline: Edges { status: "unverified", ..Default::default() },
            ..Default::default()
        };
        if cam.cam_inch {
            r.error = Some("Use a metric CAM drawing for the stock comparison.".into());
            return r;
        }
        let section = match tubelt8::section(cam) {
            Ok(s) => s,
            Err(e) => {
                r.error = Some(e);
                return r;
            }
        };
        let p = section.stock_properties();
        r.calculated = Some(p);
        match r.compare(root, &section, p) {
            Err(e) => {
                r.status = "different";
                r.error = Some(e);
            }
            Ok(()) if r.missing.is_empty() => r.status = "match",
            Ok(()) => {
                r.status = "incomplete";
                r.error = Some(format!("Missing stock evidence for {}.", r.missing.join(", ")));
            }
        }
        r
    }
    fn compare(&mut self, root: &Node, s: &crate::engine::tube::Section, p: Properties) -> Result<(), String> {
        let tube = field(root, "info_tubo")?;
        let section = field(tube, "sezione")?;
        self.outline = Edges::inspect(section, &s.stock_outline());
        if let Some(err) = &self.outline.error {
            return Err(err.clone());
        }
        if self.outline.status == "missing" {
            self.missing.push("stock outline");
        }
        if let Some(n) = one(section, "superficie")? {
            self.area_error_mm2 = Some(difference(read(n)?, p.area_mm2, AREA, "section area in mm²")?);
        } else {
            self.missing.push("area");
        }
        if let Some(n) = one(section, "baricentro")? {
            self.centre_error_mm = Some(point(n, p.centre_yz_mm, "section centre in mm")?);
        } else {
            self.missing.push("section centre");
        }
        let support = s.support_heights();
        let radius = support.iter().copied().fold(0., f64::max);
        self.sampled_radius_mm = Some(radius);
        if let Some(n) = one(tube, "raggio_ingombro")? {
            self.sampled_radius_error_mm = Some(difference(read(n)?, radius, MM, "sampled radius in mm")?);
        } else {
            self.missing.push("sampled radius");
        }
        if let Some(n) = one(tube, "raggio_svincolo")? {
            self.box_clearance_error_mm =
                Some(difference(read(n)?, s.cam_clearance(), MM, "CAM clearance field in mm")?);
        } else {
            self.missing.push("CAM clearance");
        }
        if let Some(list) = one(tube, "ingombri")? {
            if list.kids.len() != 360 {
                return Err("Expected 360 positions for the stock drawing.".into());
            }
            for (i, q) in list.kids.iter().enumerate() {
                let d = difference(read(field(q, "w")?)?, support[i], MM, "stock height in mm")?;
                self.max_support_error_mm = self.max_support_error_mm.max(d);
                self.support_positions += 1;
                if let Some(w) = one(q, "w1")? {
                    let d = difference(read(w)?, stock::across(&support, i), MM, "transverse reach in mm")?;
                    self.max_across_error_mm = self.max_across_error_mm.max(d);
                    self.across_positions += 1;
                }
            }
        } else {
            self.missing.push("support heights");
        }
        if self.across_positions != 360 {
            self.missing.push("transverse reaches");
        }
        if let Some(n) = one(section, "piani_equilibrio")? {
            self.contacts(n, &s.resting_planes())?;
        } else {
            self.missing.push("resting planes");
        }
        Ok(())
    }

    fn contacts(&mut self, list: &Node, planes: &[Plane]) -> Result<(), String> {
        if list.attr("n").and_then(|s| s.trim().parse().ok()) != Some(planes.len()) || list.kids.len() != planes.len() {
            return Err(format!("The stock drawing has {} resting planes. Check the recorded count.", planes.len()));
        }
        let mut seen = BTreeSet::new();
        for (i, seat) in list.kids.iter().enumerate() {
            if seat.tag != "piano_equilibrio"
                || seat.attr("id").and_then(|s| s.trim().parse().ok()) != Some(i + 1)
                || seat.kids.len() != 7
            {
                return Err(format!("Check resting plane {} and its contacts.", i + 1));
            }
            let angle = read(field(seat, "angolo")?)?;
            let err = |p: &Plane| ((angle - p.angle_deg + 180.).rem_euclid(360.) - 180.).abs();
            let Some((j, p)) = planes.iter().enumerate().find(|(_, p)| err(p) <= DEG) else {
                return Err(format!("No matching resting plane at {angle:.6} degrees."));
            };
            if !seen.insert(j) {
                return Err(format!("Repeated resting plane at {angle:.6} degrees."));
            }
            self.max_angle_error_deg = self.max_angle_error_deg.max(err(p));
            for (tag, expected) in ["p_ini", "p_fin"].into_iter().zip(p.contacts_yz_mm) {
                let d = point(field(seat, tag)?, expected, "resting contact in mm")?;
                self.max_contact_error_mm = self.max_contact_error_mm.max(d);
            }
            for (tag, expected) in [
                ("angolo_loc_neg", p.local_deg[0]),
                ("angolo_loc_pos", p.local_deg[1]),
                ("angolo_glob_neg", p.global_deg[0]),
                ("angolo_glob_pos", p.global_deg[1]),
            ] {
                let d = difference(read(field(seat, tag)?)?, expected, DEG, "resting limit in degrees")?;
                self.max_angle_error_deg = self.max_angle_error_deg.max(d);
            }
            self.planes += 1;
        }
        Ok(())
    }
}

#[derive(Default, Serialize)]
pub struct Totals {
    pub checked: usize,
    pub outlines: usize,
    pub outside_edges: usize,
    pub inside_edges: usize,
    pub max_edge_error_mm: f64,
    pub matched: usize,
    pub different: usize,
    pub incomplete: usize,
    pub unverified: usize,
    pub planes: usize,
    pub support_positions: usize,
    pub across_positions: usize,
    pub max_area_error_mm2: f64,
    pub max_centre_error_mm: f64,
    pub max_contact_error_mm: f64,
    pub max_angle_error_deg: f64,
    pub max_support_error_mm: f64,
    pub max_across_error_mm: f64,
}
impl Totals {
    pub(in crate::engine) fn add(&mut self, r: &Check) {
        self.checked += 1;
        if r.outline.status == "match" {
            self.outlines += 1;
            self.outside_edges += r.outline.outside;
            self.inside_edges += r.outline.inside;
            self.max_edge_error_mm = self.max_edge_error_mm.max(r.outline.max_error_mm);
        }
        match r.status {
            "match" => self.matched += 1,
            "different" => self.different += 1,
            "incomplete" => self.incomplete += 1,
            _ => self.unverified += 1,
        }
        self.planes += r.planes;
        self.support_positions += r.support_positions;
        self.across_positions += r.across_positions;
        self.max_area_error_mm2 = self.max_area_error_mm2.max(r.area_error_mm2.unwrap_or(0.));
        self.max_centre_error_mm = self.max_centre_error_mm.max(r.centre_error_mm.unwrap_or(0.));
        self.max_contact_error_mm = self.max_contact_error_mm.max(r.max_contact_error_mm);
        self.max_angle_error_deg = self.max_angle_error_deg.max(r.max_angle_error_deg);
        self.max_support_error_mm = self.max_support_error_mm.max(r.max_support_error_mm);
        self.max_across_error_mm = self.max_across_error_mm.max(r.max_across_error_mm);
    }
}
