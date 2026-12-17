//! TU222–TU224. Change the stock and order without re-entering the cuts.
use super::{Section, Shape, TubePart, add_part, next_name, problems};

pub struct Revision {
    pub name: String,
    /// None keeps the original id and its recorded grade, even if the current
    /// material catalogue cannot resolve that id.
    pub material: Option<(usize, String)>,
    pub section: Section,
    pub length: f64,
    pub qty: u32,
    pub copy: bool,
    pub from_right: bool,
    pub roll: bool,
    pub reverse: bool,
}

impl Shape {
    pub fn shares_radii_with(self, other: Self) -> bool {
        self.is_open() == other.is_open() && self.fixed_radius() == other.fixed_radius()
    }
}

/// The first available related name for the next size of this part.
pub fn copy_name(parts: &[TubePart], source: &str) -> String {
    (2..)
        .map(|n| format!("{source} ({n})"))
        .find(|name| !parts.iter().any(|p| p.name.eq_ignore_ascii_case(name)))
        .unwrap_or_else(|| next_name(parts))
}

pub fn revise_part(parts: &mut Vec<TubePart>, index: usize, draft: Revision) -> Result<usize, String> {
    revise_stock(parts, index, draft, None)
}

/// TU926. A named size may require a weld. Preserve any requirement
/// already on the drawing, including after turning the part.
pub(in crate::engine) fn revise_stock(
    parts: &mut Vec<TubePart>,
    index: usize,
    draft: Revision,
    weld: Option<super::Weld>,
) -> Result<usize, String> {
    let source = parts.get(index).ok_or("Select a tube part to change.")?;
    let Revision { name, material, section, length, qty, copy, from_right, roll, reverse } = draft;
    // TU258. Apply the turn before any other size or order changes.
    let reversed;
    let source = if reverse {
        reversed = source.reversed()?;
        if !roll && section.shape != reversed.section.shape {
            return Err("To change the section orientation too, use Turn with cuts or roll=true.".into());
        }
        &reversed
    } else {
        source
    };
    let turned;
    let source = if roll {
        turned = super::Roll::new(source.section.shape, section.shape)?.apply(source)?;
        &turned
    } else {
        source
    };
    let (id, grade) = material.unwrap_or_else(|| (source.material, source.material_name.clone()));
    let mut part = TubePart::new(&name, id, &grade, section, length, qty)?;
    if parts.iter().enumerate().any(|(i, p)| (copy || i != index) && p.name.eq_ignore_ascii_case(&part.name)) {
        return Err(format!(
            "This job already has a tube part named '{}'. Give another name, for example '{}'.",
            part.name,
            copy_name(parts, &source.name)
        ));
    }
    part.min_web = source.min_web;
    if weld.is_some() && source.weld.is_some() && weld != source.weld {
        return Err("The drawing and the saved size specify different welds. Review or clear the drawing weld first.".into());
    }
    if let Some(w) = weld.or(source.weld) {
        w.validate(&part.section)
            .map_err(|e| format!("Check the weld location or clear it before changing the part. {e}"))?;
        part.weld = Some(w);
    }
    // Metadata-only changes leave the exact drawing alone, including
    // measurements saved before the current drafting rules.
    if !roll && source.section == part.section && length == source.length {
        part.ends = source.ends.clone();
        part.features = source.features.clone();
        part.end_readings = source.end_readings.clone();
    } else {
        if !source.features.is_empty() && (source.section.shape == Shape::Round) != (part.section.shape == Shape::Round)
        {
            return Err("A feature on a face and a feature positioned by rotation use different dimensions. Create the new section separately and place its features again.".into());
        }
        part.set_ends(source.ends.clone()).map_err(|e| format!("Check the end cuts first. {e}"))?;
        let shift = if from_right { length - source.length } else { 0. };
        for (k, mut f) in source.features.iter().cloned().enumerate() {
            if shift != 0. {
                f.along += shift;
            }
            part.add_feature(f).map_err(|e| format!("Feature {}. {e}", k + 1))?;
        }
        if let Some(p) = problems(&part).first() {
            return Err(format!(
                "This size would leave a feature outside its limits. {} Move or resize it first, or choose another size.",
                p.text
            ));
        }
    }
    if weld.is_some() && let Some(issue) = problems(&part).first() {
        return Err(format!("Check the saved size before applying it. {}", issue.text));
    }
    part.cad_inch = source.cad_inch;
    if source.section == part.section {
        part.flat_readings = source.flat_readings;
    }
    part.import_repairs = source.import_repairs.clone();
    if copy {
        add_part(parts, part)
    } else {
        parts[index] = part;
        Ok(index)
    }
}
