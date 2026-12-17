//! TL294–296, TU282–284. Gross properties of uniform stock before cutting.
//! The origin is the centre of the size box. A drawn length includes
//! the metal that the end cuts and openings would remove.
use super::{Section, Shape, TubePart, V3, add, mul, slope_reach, sub};
use crate::engine::material;
use serde::Serialize;
use std::f64::consts::{FRAC_PI_4, PI};

mod outline;
pub use outline::{Arc, Edge, Outline};
mod planes;
pub use planes::Plane;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Properties {
    pub area_mm2: f64,
    pub centre_yz_mm: [f64; 2],
    pub outer_radius_mm: f64,
    pub box_radius_mm: f64,
}

#[derive(Default)]
struct Moments {
    area: f64,
    first: [f64; 2],
}
impl Moments {
    fn band(&mut self, area: f64, centre: V3) {
        self.area += area;
        self.first[0] += area * centre[1];
        self.first[1] += area * centre[2];
    }
    // Integrate the square left outside a quarter circle. Its centroid
    // lies on the bisector at this distance along each of the two axes.
    fn corner(&mut self, sign: f64, sharp: V3, inward: V3, r: f64) {
        let k = 1. - FRAC_PI_4;
        let shift = r * (5. / 6. - FRAC_PI_4) / k;
        self.band(sign * k * r * r, add(sharp, mul(inward, shift)));
    }
}

impl Section {
    fn open_moments(&self) -> Moments {
        let t = self.wall;
        let faces = self.shape.faces();
        let mut m = Moments::default();
        for &f in faces {
            m.band(2. * self.half_span(f) * t, mul(f.normal(), self.face_out(f) - t / 2.));
        }
        for pair in faces.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            let heel = self.heel(a, b);
            let into = mul(add(a.normal(), b.normal()), -1.);
            m.band(-t * t, add(heel, mul(into, t / 2.)));
            m.corner(-1., heel, into, self.corner_radius());
            m.corner(1., add(heel, mul(into, t)), into, self.inner_corner());
        }
        for last in [false, true] {
            let (face, tip, cap) = self.tip(last);
            m.corner(-1., sub(tip, mul(face, t)), sub(face, cap), self.toe_radius());
        }
        m
    }
    pub fn stock_properties(&self) -> Properties {
        let (w, h, t, r) = (self.width, self.height, self.wall, self.corner_radius());
        let box_radius_mm = w.hypot(h) / 2.;
        let (area_mm2, centre_yz_mm, outer_radius_mm) = match self.shape {
            Shape::Round => (PI * (w - t) * t, [0., 0.], w / 2.),
            Shape::Square | Shape::Rectangular | Shape::FlatOval => {
                let inner = self.inner_corner();
                let area = 2. * t * (w + h - 2. * t) - (4. - PI) * (r - inner) * (r + inner);
                (area, [0., 0.], (w / 2. - r).hypot(h / 2. - r) + r)
            }
            _ => {
                let m = self.open_moments();
                let centre = m.first.map(|q| if q.abs() < m.area * 1e-12 { 0. } else { q / m.area });
                (m.area, centre, box_radius_mm)
            }
        };
        Properties { area_mm2, centre_yz_mm, outer_radius_mm, box_radius_mm }
    }

    // TL296, TL474. This drawing field and the post's head clearance
    // calculation are independent. The oval has no extra corner offset.
    pub(in crate::engine) fn cam_clearance(&self) -> f64 {
        let radius = if self.shape == Shape::FlatOval { self.width * 0.5 } else { self.width.hypot(self.height) * 0.5 };
        radius + 10.
    }

    pub fn resting_planes(&self) -> Vec<Plane> {
        planes::calculate(self, self.stock_properties().centre_yz_mm)
    }

    /// TL195. Index zero faces the bottom, 90 the negative Y side.
    pub(in crate::engine) fn support_heights(&self) -> Vec<f64> {
        (0..360)
            .map(|i| {
                let (sin, cos) = (i as f64).to_radians().sin_cos();
                slope_reach(self, -sin, -cos)
            })
            .collect()
    }
}

/// TL295. Largest absolute projection onto the axis across the bar.
pub(in crate::engine) fn across(heights: &[f64], i: usize) -> f64 {
    heights[(i + 90) % 360].max(heights[(i + 270) % 360])
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Mass {
    pub density_g_cm3: f64,
    pub kg_per_m: f64,
    pub blank_kg: f64,
    pub order_kg: f64,
}

impl Properties {
    pub fn mass(&self, density: f64, length: f64, quantity: u32) -> Option<Mass> {
        let kg_per_m = self.area_mm2 * density / 1000.;
        let blank_kg = kg_per_m * length / 1000.;
        let order_kg = blank_kg * f64::from(quantity);
        [density, kg_per_m, blank_kg, order_kg].into_iter().all(|n| n.is_finite() && n > 0.).then_some(Mass {
            density_g_cm3: density,
            kg_per_m,
            blank_kg,
            order_kg,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Blank {
    pub section: Properties,
    pub mass: Option<Mass>,
}

impl TubePart {
    pub fn blank(&self) -> Blank {
        let section = self.section.stock_properties();
        let mass = material::exists(self.material)
            .then(|| material::density(self.material))
            .and_then(|d| section.mass(d, self.length, self.qty));
        Blank { section, mass }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Review {
    pub format: &'static str,
    pub name: String,
    pub material: String,
    pub section: Section,
    pub length_mm: f64,
    pub quantity: u32,
    pub blank: Blank,
    pub sampled_radius_mm: f64,
    pub planes: Vec<Plane>,
    pub outline: Outline,
    pub convention: &'static str,
    pub support_mm: Vec<f64>,
    pub across_mm: Vec<f64>,
    pub note: &'static str,
}

impl Review {
    pub fn new(part: &TubePart) -> Self {
        let support_mm = part.section.support_heights();
        let across_mm = (0..360).map(|i| across(&support_mm, i)).collect();
        let sampled_radius_mm = support_mm.iter().copied().fold(0., f64::max);
        Self {
            format: "nestpro-tube-stock-v1",
            name: part.name.clone(),
            material: material::name_or(part.material, &part.material_name),
            section: part.section.clone(),
            length_mm: part.length,
            quantity: part.qty,
            blank: part.blank(),
            sampled_radius_mm,
            planes: part.section.resting_planes(),
            outline: part.section.stock_outline(),
            convention: "Seen from the right end, +Y points right and +Z up. Resting directions start down and reach right at 90°. Each pair of angle limits is negative then positive, given as magnitudes. The sample arrays run from 0° down to 90° left and on to 359°.",
            support_mm,
            across_mm,
            note: "Estimated for uniform, uncut stock at drawing length. Excludes holes, end cuts, stock allowances and welds. Contact lines are geometric estimates only.",
        }
    }
    pub fn summary(&self) -> String {
        let p = &self.blank.section;
        let mass = self.blank.mass.map_or_else(
            || "Choose a known material to calculate weight.".into(),
            |m| {
                format!(
                    "{:.3} kg/m, {:.3} kg per blank and {:.3} kg for {}.",
                    m.kg_per_m, m.blank_kg, m.order_kg, self.quantity
                )
            },
        );
        format!(
            "{} · {}. Section area {:.3} mm². Outer radius {:.3} mm. {mass}",
            self.name,
            self.section.label(),
            p.area_mm2,
            p.outer_radius_mm
        )
    }
}
