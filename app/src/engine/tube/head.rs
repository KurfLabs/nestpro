//! TU513–530. A geometric clearance estimate against the full,
//! uncut section. A prepared point and its tool direction are in
//! stock coordinates. No movement is sent to a controller.
use super::{Section, V3, add, dot, mul, sub};
use geometry::{Stock, Yz};
use serde::Serialize;
use std::f64::consts::PI;

mod geometry;
mod approach;
mod review;
pub use review::{Report, Request};
#[cfg(test)]
mod tests;

const LIMIT: f64 = 10_000.;
const MAX_RINGS: usize = 100;
const MAX_WORK: usize = 8_000_000;
const CURVE_ALLOWANCE: f64 = 0.025;
const ROUNDING: f64 = 1e-8;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Ring {
    pub height_mm: f64,
    pub radius_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Assembly {
    pub rings: Vec<Ring>,
    pub from_target: bool,
}

impl Assembly {
    fn checked(rings: Vec<Ring>, from_target: bool) -> Result<Self, String> {
        if !(2..=MAX_RINGS).contains(&rings.len())
            || rings.iter().any(|r| !(0.0..=LIMIT).contains(&r.height_mm) || !(0.0..=LIMIT).contains(&r.radius_mm))
        {
            return Err(
                "Give 2 to 100 height and radius pairs between 0 and 10000 mm. Include the working gap in each height."
                    .into(),
            );
        }
        if rings.windows(2).any(|r| r[0].height_mm > r[1].height_mm || r[0] == r[1])
            || rings[0].height_mm == rings.last().unwrap().height_mm
            || rings.iter().all(|r| r.radius_mm == 0.)
        {
            return Err("Start closest to the cut. Increase height along the tool and give at least one positive radius. Repeat a height only for a step.".into());
        }
        Ok(Self { rings, from_target })
    }
    /// TL385–388, TU513. Only the listed body stations have a
    /// transverse extent. Do not invent a radius at the nozzle.
    pub(crate) fn body(total_mm: f64, nodes: &[(f64, f64)]) -> Option<Self> {
        if !(0. < total_mm && total_mm <= LIMIT) {
            return None;
        }
        let mut rings: Vec<_> = nodes.iter().map(|&(x, z)| Ring { height_mm: total_mm - z, radius_mm: x }).collect();
        if rings.first()?.height_mm > rings.last()?.height_mm {
            rings.reverse()
        }
        Self::checked(rings, true).ok()
    }

    pub fn measured(text: &str) -> Result<Self, String> {
        if text.len() > 8192 {
            return Err("Shorten the head profile to at most 100 pairs.".into());
        }
        let help = "Use height:radius pairs in mm separated by commas. Measure height from the cut along the tool, including stand-off.";
        let mut rings = Vec::new();
        for pair in text.split(',') {
            let (h, r) = pair.trim().split_once(':').ok_or(help)?;
            rings.push(Ring {
                height_mm: h.trim().parse().map_err(|_| help)?,
                radius_mm: r.trim().parse().map_err(|_| help)?,
            });
            if rings.len() > MAX_RINGS {
                return Err("Use at most 100 head profile pairs.".into());
            }
        }
        Self::checked(rings, false)
    }
    fn reach(&self) -> f64 {
        self.rings.iter().map(|p| p.height_mm.hypot(p.radius_mm)).fold(0., f64::max)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Pose {
    pub position_mm: V3,
    pub tool: V3,
}
impl Pose {
    fn new(position_mm: V3, tool: V3) -> Result<Self, String> {
        // TU525. A point partway along a lead or extension can
        // carry an interpolated direction with length below one.
        let m = dot(tool, tool).sqrt();
        if !position_mm.iter().all(|v| v.is_finite() && v.abs() <= 1e8) || !m.is_finite() || m < 1e-9 {
            return Err(
                "Head clearance needs a finite contact and a nonzero tool direction. Review the path and tool.".into()
            );
        }
        Ok(Self { position_mm, tool: mul(tool, 1. / m) })
    }
    fn same_projection(self, other: Self) -> bool {
        self.tool == other.tool && self.position_mm[1..] == other.position_mm[1..]
    }

    fn between(self, end: Self, angle: f64, t: f64) -> Self {
        if t == 0. {
            return self;
        }
        if t == 1. {
            return end;
        }
        let position_mm = add(self.position_mm, mul(sub(end.position_mm, self.position_mm), t));
        let scale = |t: f64| if angle < 1e-7 { t } else { (angle * t).sin() / angle.sin() };
        let v = add(mul(self.tool, scale(1. - t)), mul(end.tool, scale(t)));
        let tool = mul(v, 1. / dot(v, v).sqrt());
        Self { position_mm, tool }
    }

    /// TU516. For a transverse tool a disk projects to a line.
    /// With lean, enclose the projected ellipse with tangents.
    fn ring(self, ring: Ring, points: &mut Vec<Yz>) {
        let [x, y, z] = self.tool;
        let u = y.hypot(z);
        let [a, b] = if u == 0. { [0., 1.] } else { [y / u, z / u] };
        let cy = self.position_mm[1] + y * ring.height_mm;
        let cz = self.position_mm[2] + z * ring.height_mm;
        let r = ring.radius_mm;
        let mut push =
            |height: f64, side: f64| points.push([cy + r * (a * height - b * side), cz + r * (b * height + a * side)]);
        if x == 0. || r == 0. {
            push(0., -1.);
            push(0., 1.);
        } else {
            // The polygon circumscribes the unit circle before
            // applying the affine projection. Keep the four axes.
            for &[h, w] in tangents(r) {
                push(h * x.abs(), w);
            }
        }
    }
}

// TU538. Increase the number of supporting planes with radius.
// For each tilted ring the maximum projection excess is bounded
// by r * (sec(pi/n) - 1). The transverse projection is exact.
fn tangents(radius: f64) -> &'static [Yz] {
    static POLYGONS: std::sync::OnceLock<[Vec<Yz>; 4]> = std::sync::OnceLock::new();
    let tables = POLYGONS.get_or_init(|| {
        [24usize, 48, 96, 192].map(|n| {
            let half = PI / n as f64;
            (0..n)
                .map(|i| {
                    let (s, c) = ((2 * i + 1) as f64 * half).sin_cos();
                    [c / half.cos(), s / half.cos()]
                })
                .collect()
        })
    });
    &tables[if radius <= 2. {
        0
    } else if radius <= 8. {
        1
    } else if radius <= 32. {
        2
    } else {
        3
    }]
}

#[derive(Clone, Debug, Serialize)]
pub struct Clearance {
    pub gap_mm: f64,
    pub first_ring: usize,
    pub stock_edge: Option<usize>,
    pub on_stock_yz_mm: Yz,
    pub on_envelope_yz_mm: Yz,
    pub rotation_allowance_mm: f64,
    pub projection_excess_mm: f64,
    pub from: Pose,
    pub to: Pose,
    pub fraction: [f64; 2],
}
impl Clearance {
    pub fn envelope(&self, head: &Assembly, ring: usize) -> Vec<Yz> {
        if ring >= head.rings.len().saturating_sub(1) {
            return Vec::new();
        }
        let mut work = Work::default();
        work.project(head, ring, self.from, self.to);
        work.boundary
    }
}
#[derive(Default)]
struct Work {
    points: Vec<Yz>,
    boundary: Vec<Yz>,
}
impl Work {
    fn project(&mut self, head: &Assembly, index: usize, a: Pose, b: Pose) {
        self.points.clear();
        for r in &head.rings[index..=index + 1] {
            a.ring(*r, &mut self.points);
            if !a.same_projection(b) {
                b.ring(*r, &mut self.points)
            }
        }
        geometry::hull(&mut self.points, &mut self.boundary)
    }
}

struct Checker<'a> {
    stock: Stock,
    head: &'a Assembly,
    reach: f64,
    work: Work,
    remaining: usize,
}
impl<'a> Checker<'a> {
    fn new(s: &Section, head: &'a Assembly) -> Result<Self, String> {
        if s.width > 1e7 || s.height > 1e7 {
            return Err("Check the outside dimensions in millimetres.".into());
        }
        let checked = Section::with_radii(s.shape, s.width, Some(s.height), s.wall, s.corner, s.root, s.toe)?;
        if checked != *s {
            return Err("The section dimensions conflict. Check this stock before the head review.".into());
        }
        let outline = s.stock_outline();
        if outline.outside.is_empty() {
            return Err("No uncut stock outline for this section.".into());
        }
        Ok(Self {
            stock: Stock::new(&outline),
            head,
            reach: head.reach(),
            work: Default::default(),
            remaining: MAX_WORK,
        })
    }

    /// TU522–524. For a rotating body the chord misses a point
    /// by at most R * angle² / 8. Split long turns, then deduct
    /// this bound and numerical tolerance from the computed gap.
    fn closest(&mut self, from: Pose, to: Pose) -> Result<Clearance, String> {
        let chord = dot(sub(from.tool, to.tool), sub(from.tool, to.tool)).sqrt().min(2.);
        let angle = 2. * (chord * 0.5).asin();
        if angle >= PI - 1e-6 {
            return Err(
                "Opposite tool directions have no unique turn. Add an intermediate point or review the original path."
                    .into(),
            );
        }
        let pieces = (angle * (self.reach / (8. * CURVE_ALLOWANCE)).sqrt()).ceil().max(1.) as usize;
        let spans = self.head.rings.len() - 1;
        let factor = if from.tool[0] == 0. && to.tool[0] == 0. { 1 } else { 12 };
        self.remaining = self
            .remaining
            .checked_sub(pieces * spans * factor)
            .ok_or("This head review exceeds the work limit. Check one part or simplify the head profile.")?;
        let mut best: Option<Clearance> = None;
        let mut a = from;
        for k in 1..=pieces {
            let t = k as f64 / pieces as f64;
            let b = from.between(to, angle, t);
            for (index, ends) in self.head.rings.windows(2).enumerate() {
                self.work.project(self.head, index, a, b);
                let pair = self.stock.closest(&self.work.boundary);
                let r = ends.iter().map(|x| x.height_mm.hypot(x.radius_mm)).fold(0., f64::max);
                let allowance = r * (angle / pieces as f64).powi(2) / 8.;
                let gap = (pair.gap() - allowance - ROUNDING).max(0.);
                if best.as_ref().is_none_or(|v| gap < v.gap_mm) {
                    let c = Clearance {
                        gap_mm: gap,
                        first_ring: index + 1,
                        stock_edge: pair.edge,
                        on_stock_yz_mm: pair.stock,
                        on_envelope_yz_mm: pair.head,
                        rotation_allowance_mm: allowance,
                        projection_excess_mm: if a.tool[0] == 0. && b.tool[0] == 0. {
                            0.
                        } else {
                            ends.iter()
                                .map(|e| e.radius_mm * (1. / (PI / tangents(e.radius_mm).len() as f64).cos() - 1.))
                                .fold(0., f64::max)
                        },
                        from: a,
                        to: b,
                        fraction: [(k - 1) as f64 / pieces as f64, t],
                    };
                    if gap == 0. {
                        return Ok(c);
                    }
                    best = Some(c);
                }
            }
            a = b;
        }
        best.ok_or_else(|| "No head geometry. Give at least two measured pairs.".into())
    }
}
