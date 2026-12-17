//! TU133–135. Locate the start on the outside of a closed section.
//! A distance around the section stays fixed when a mitre changes.
//! A return can have two or more depths at the same distance.
use super::{CutPoint, Section, TubePart, V3, dist, end_tool, end_x, fmt, profile};

const EPS: f64 = 1e-7;

#[derive(Clone, Copy, Debug)]
pub(in crate::engine) struct Start {
    pub segment: usize,
    pub fraction: f64,
    pub station: f64,
}

fn wrapped(d: f64, perimeter: f64) -> f64 {
    (d + perimeter / 2.).rem_euclid(perimeter) - perimeter / 2.
}

/// Use the directed span leaving the requested position. A repeated
/// vertex between two faces does not itself define another cut.
pub(in crate::engine) fn locate(
    s: &Section,
    mm: f64,
    at_x: Option<f64>,
    points: impl IntoIterator<Item = V3>,
) -> Result<Start, String> {
    if s.shape.is_open() {
        return Err(
            "A free edge fixes the start on angle and channel. Use an outside start distance only on closed tube."
                .into(),
        );
    }
    let lap = s.perimeter();
    if !mm.is_finite() || mm < 0. || mm > lap || lap <= EPS {
        return Err(format!(
            "Choose a start from 0 to {} mm around the outside, measured from Top toward Side.",
            fmt(lap)
        ));
    }
    let position = |q: V3| profile::station(s, [q[1], q[2]]);
    let mut points = points.into_iter();
    let mut a = points.next().ok_or("Missing the end path.")?;
    let mut u = position(a);
    let mut found = None;
    let ambiguous = "This start meets several edges. On a measured end give start_setback in mm to select one crossing, or choose another position.";
    for (i, b) in points.enumerate() {
        let v = position(b);
        let du = wrapped(v - u, lap);
        let before = wrapped(mm - u, lap);
        // TU630. Test a join the same way on arrival and departure.
        // Subtracting two wrapped values can disagree at the tolerance.
        let at_next = wrapped(mm - v, lap).abs() < EPS;
        if before.abs() < EPS && du.abs() < EPS {
            if dist(a, b) > EPS && at_x.is_none_or(|x| (a[0].min(b[0]) - 0.005..=a[0].max(b[0]) + 0.005).contains(&x)) {
                return Err("Move the start off the axial shoulder to a single edge.".into());
            }
        } else if du.abs() >= EPS && (before.abs() < EPS || (!at_next && (0.0..1.0).contains(&(before / du)))) {
            let fraction = if before.abs() < EPS { 0. } else { before / du };
            let x = a[0] + fraction * (b[0] - a[0]);
            if at_x.is_none_or(|v| (x - v).abs() <= 0.005) {
                if found.is_some() {
                    return Err(ambiguous.into());
                }
                found = Some(Start { segment: i, fraction, station: mm.rem_euclid(lap) });
            }
        }
        a = b;
        u = v;
    }
    found.ok_or_else(|| "Choose a start on a continuous closed end. Check the setback at this position.".into())
}

impl Start {
    /// Intersect the exact section with the cut. Preserve the selected
    /// shoulder or measured slope when it differs from the deepest edge.
    pub(in crate::engine) fn contact(self, p: &TubePart, right: bool, a: f64, b: f64) -> CutPoint {
        let e = &p.ends[usize::from(right)];
        let q = profile::at(&p.section, self.station, self.station);
        let [_, y, z] = q.outside;
        let x = if e.profile.is_some() || e.stepped() { a + self.fraction * (b - a) } else { end_x(p, right, y, z) };
        let tool = if super::pivot::applies(&p.section, e) {
            super::pivot::axis(&p.section, q.outside)
        } else {
            end_tool(p, right, q.tool)
        };
        CutPoint { p: [x, y, z], normal: q.normal, tool }
    }
}

pub(super) fn apply(p: &TubePart, right: bool, points: &mut Vec<CutPoint>) -> Result<(), String> {
    let Some(mm) = p.ends[usize::from(right)].start_at_mm else { return Ok(()) };
    let x = p.ends[usize::from(right)].start_setback_mm.map(|d| if right { p.length - d } else { d });
    let start = locate(&p.section, mm, x, points.iter().map(|q| q.p))?;
    let i = start.segment;
    let mut j = i;
    if start.fraction > 0. {
        let q = start.contact(p, right, points[i].p[0], points[i + 1].p[0]);
        points.insert(i + 1, q);
        j += 1;
    }
    // Rotate only a full lap, retaining two distinct normals if the
    // chosen start coincides with the edge between two flats.
    if dist(points[0].p, points.last().unwrap().p) > EPS {
        return Err("Close the end before changing its start.".into());
    }
    points.pop();
    points.rotate_left(j);
    points.push(points[0]);
    Ok(())
}
