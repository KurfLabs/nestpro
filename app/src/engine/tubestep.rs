//! TU247–254. Read one CAD solid into an ordinary editable tube drawing.
//! The review carries the original frame and unit conversion. A job
//! keeps the dimensions and features independently of the STEP file.
mod border;
mod geometry;
mod opening;
mod p21;
mod recognize;
mod shell;
mod spline;
#[cfg(test)]
pub(crate) mod tests;
mod units;
mod work;

use super::{
    material,
    tube::{self, Shape, TubePart},
};
use serde::{Serialize, Serializer};
use sha2::{Digest, Sha256};
use std::{io::Read, path::Path};
type Result<T> = std::result::Result<T, String>;

fn clean(v: f64) -> f64 {
    let n = (v * 1e7).round() / 1e7;
    if n == 0. { 0. } else { n }
}

pub const WARNING: &str = "Check the section, direction, ends and cuts against the model. Material, cut order and machine settings need separate review.";

pub struct Source {
    name: String,
    digest: String,
    shell: shell::Shell,
}

#[derive(Serialize)]
pub struct Frame {
    /// Left long point projected onto the centreline, in source axes.
    pub origin_mm: [f64; 3],
    pub along: [f64; 3],
    pub across: [f64; 3],
    pub up: [f64; 3],
}
#[derive(Serialize)]
pub struct Review {
    pub format: &'static str,
    pub source: String,
    pub source_sha256: String,
    pub mm_per_source_unit: f64,
    pub faces: usize,
    pub frame: Frame,
    pub orientations: &'static [Shape],
    #[serde(serialize_with = "drawing")]
    pub drawing: TubePart,
    pub lt8_orientation_problem: Option<&'static str>,
    pub warning: &'static str,
}

// There is no job number, material or quantity until the operator adds it.
fn drawing<S: Serializer>(part: &TubePart, out: S) -> std::result::Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Drawing<'a> {
        section: &'a tube::Section,
        length_mm: f64,
        ends: &'a [tube::EndCut; 2],
        features: &'a [tube::Feature],
    }
    Drawing { section: &part.section, length_mm: part.length, ends: &part.ends, features: &part.features }
        .serialize(out)
}

impl Source {
    pub fn read(path: &Path) -> Result<Self> {
        let mut input = Vec::new();
        let file = std::fs::File::open(path).map_err(|e| format!("Cannot open STEP part. {e}"))?;
        if !file.metadata().is_ok_and(|m| m.is_file()) {
            return Err("Choose a single STEP part file.".into());
        }
        file.take(p21::LIMIT as u64 + 1).read_to_end(&mut input).map_err(|e| format!("Cannot read STEP part. {e}"))?;
        Self::parse(&path.to_string_lossy(), &input)
    }
    fn parse(path: &str, input: &[u8]) -> Result<Self> {
        let name = path.rsplit(['\\', '/']).next().unwrap_or("STEP").to_owned();
        let doc = p21::Document::parse(input)?;
        let shell = shell::Shell::read(&doc)?;
        let digest = Sha256::digest(input).iter().map(|b| format!("{b:02x}")).collect();
        Ok(Self { name, digest, shell })
    }
    pub fn review(&self, shape: Option<Shape>) -> Result<Review> {
        let mut fit = recognize::stock(&self.shell, shape)?;
        work::apply(&self.shell, &mut fit)?;
        let axes = fit.axes;
        let frame = Frame { origin_mm: axes.p.xyz(), along: axes.x.xyz(), across: axes.y.xyz(), up: axes.z.xyz() };
        // TU395. The shell is already scaled. Keep the original unit label.
        fit.part.cad_inch = (self.shell.scale - 25.4).abs() <= 1e-9;
        let orientations = fit.part.section.shape.presentations();
        Ok(Review {
            format: "tube-step-v1",
            source: self.name.clone(),
            source_sha256: self.digest.clone(),
            mm_per_source_unit: self.shell.scale,
            faces: self.shell.faces.len(),
            frame,
            orientations,
            lt8_orientation_problem: super::tubelt8::drawing_section(&fit.part.section).err(),
            drawing: fit.part,
            warning: WARNING,
        })
    }
}
impl Review {
    pub fn summary(&self) -> String {
        let p = &self.drawing;
        let issue = self.lt8_orientation_problem.map_or(String::new(), |m| format!(" {m}"));
        format!(
            "{} · {} mm · {} opening(s) · {} mm per source unit.{issue} {WARNING}",
            p.section.label(),
            tube::fmt(p.length),
            p.features.len(),
            self.mm_per_source_unit
        )
    }
    pub fn editable_part(&self, name: &str, grade: usize, qty: u32, expect: Option<&str>) -> Result<TubePart> {
        if expect.is_some_and(|v| !self.source_sha256.eq_ignore_ascii_case(v.trim())) {
            return Err("STEP source differs from the reviewed file. Check tube-step and its source_sha256.".into());
        }
        if qty == 0 {
            return Err("Add at least one piece.".into());
        }
        if !material::exists(grade) {
            return Err("Choose the job material for the STEP drawing.".into());
        }
        let p = &self.drawing;
        let mut part = TubePart::new(name, grade, &material::stored_name(grade, ""), p.section.clone(), p.length, qty)?;
        part.cad_inch = p.cad_inch;
        part.ends = p.ends.clone();
        part.features = p.features.clone();
        Ok(part)
    }
}
