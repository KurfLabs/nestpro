//! TU247. Follow the context of the actual solid. Some files assign
//! both length and angle by conversion, others use separate 2D contexts.
use super::{
    Result,
    p21::{Document, Id, Value},
};
impl Document<'_> {
    pub(super) fn solid(&self) -> Result<(Id, f64)> {
        let mut rep = None;
        let mut stock = None;
        let mut shell = None;
        let multiple = "Export one solid part from STEP, without an assembly, extra bodies or surface models.";
        for (id, r) in self.all() {
            match r.kind {
                "MANIFOLD_SOLID_BREP" => {
                    if stock.replace(id).is_some() {
                        return Err(multiple.into());
                    }
                }
                "CLOSED_SHELL" => {
                    if shell.replace(id).is_some() {
                        return Err(multiple.into());
                    }
                }
                "ADVANCED_BREP_SHAPE_REPRESENTATION" => {
                    if rep.replace(id).is_some() {
                        return Err(multiple.into());
                    }
                }
                "BREP_WITH_VOIDS"
                | "FACETED_BREP"
                | "OPEN_SHELL"
                | "SHELL_BASED_SURFACE_MODEL"
                | "MAPPED_ITEM"
                | "REPRESENTATION_MAP"
                | "NEXT_ASSEMBLY_USAGE_OCCURRENCE"
                | "ITEM_DEFINED_TRANSFORMATION"
                | "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION"
                | "TESSELLATED_SOLID"
                | "MANIFOLD_SURFACE_SHAPE_REPRESENTATION"
                | "EXTRUDED_AREA_SOLID"
                | "CSG_SOLID"
                | "REVOLVED_AREA_SOLID"
                | "BOOLEAN_RESULT" => return Err(multiple.into()),
                _ => {}
            }
        }
        let sid = stock.ok_or(multiple)?;
        let body = self.simple(sid, "MANIFOLD_SOLID_BREP", 2)?[1].id()?;
        if shell != Some(body) {
            return Err("A STEP tube needs one closed shell.".into());
        }
        // TU937. Some AP242 writers put the solid directly in a plain
        // shape representation. Ignore placement-only contexts.
        let mut shape = rep.map(|id| self.simple(id, "ADVANCED_BREP_SHAPE_REPRESENTATION", 3)).transpose()?;
        for (_, r) in self.all().filter(|(_, r)| r.kind == "SHAPE_REPRESENTATION") {
            let fields = r.fields(3)?;
            if fields[1].refs()?.contains(&sid) && shape.replace(fields).is_some() {
                return Err(multiple.into());
            }
        }
        let shape = shape.ok_or("STEP requires a solid B-rep with its own units.")?;
        let items = shape[1].refs()?;
        if items.iter().filter(|&&i| i == sid).count() != 1 {
            return Err(multiple.into());
        }
        for id in items {
            if id != sid && self.one(id)?.kind != "AXIS2_PLACEMENT_3D" {
                return Err(multiple.into());
            }
        }
        let ctx = shape[2].id()?;
        if self.get(ctx, "GEOMETRIC_REPRESENTATION_CONTEXT", 1)?[0].number()? != 3.0 {
            return Err("Choose a 3D STEP part.".into());
        }
        let mut length = None;
        for id in self.get(ctx, "GLOBAL_UNIT_ASSIGNED_CONTEXT", 1)?[0].refs()? {
            if self.component(id, "LENGTH_UNIT")?.is_some() && length.replace(id).is_some() {
                return Err("Several STEP length units are assigned. Export with one length unit.".into());
            }
        }
        let scale = self.scale(length.ok_or("No STEP length unit is assigned to the part.")?, 0)?;
        if !(1e-6..=1e6).contains(&scale) {
            return Err("Invalid STEP length scale.".into());
        }
        Ok((body, scale))
    }
    fn scale(&self, id: Id, depth: usize) -> Result<f64> {
        if depth > 4 {
            return Err("Circular or excessive STEP unit conversion.".into());
        }
        self.get(id, "LENGTH_UNIT", 0)?;
        let si = self.component(id, "SI_UNIT")?;
        let conversion = self.component(id, "CONVERSION_BASED_UNIT")?;
        match (si, conversion) {
            (Some(si), None) => match si.fields(2)? {
                [prefix, Value::Enum("METRE")] => match prefix {
                    Value::Enum("MILLI") => Ok(1.),
                    Value::Enum("CENTI") => Ok(10.),
                    Value::Enum("DECI") => Ok(100.),
                    Value::Absent => Ok(1000.),
                    Value::Enum("MICRO") => Ok(0.001),
                    _ => Err("Export STEP lengths in mm or inches.".into()),
                },
                _ => Err("The STEP length is not a metric base unit.".into()),
            },
            (None, Some(c)) => {
                let measure = c.fields(2)?[1].id()?;
                let r = self.one(measure)?;
                if !matches!(r.kind, "LENGTH_MEASURE_WITH_UNIT" | "MEASURE_WITH_UNIT") {
                    return Err("STEP length conversion needs a measured length.".into());
                }
                let f = r.fields(2)?;
                let factor = match &f[0] {
                    Value::Typed(item) if matches!(item.kind, "LENGTH_MEASURE" | "POSITIVE_LENGTH_MEASURE") => {
                        item.fields(1)?[0].number()?
                    }
                    v if r.kind == "LENGTH_MEASURE_WITH_UNIT" => v.number()?,
                    _ => return Err("Unsupported STEP length conversion.".into()),
                };
                if factor <= 0. {
                    return Err("STEP length conversion must be positive.".into());
                }
                Ok(factor * self.scale(f[1].id()?, depth + 1)?)
            }
            _ => Err("Ambiguous STEP length. Export with one metric or converted length unit.".into()),
        }
    }
}
