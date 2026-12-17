//! TU164. Draw the approach that a default study would prepare.
//! Keep these samples in the part frame until the post needs them.
use super::{
    Choices, Technology,
    tube::{self, CutPoint, Feature, On, Section, Shape, V3},
};

mod arc;

pub(super) fn face_kind(feature: &Feature) -> u16 {
    use crate::engine::tubecam::face;
    if feature.arc_lead().is_some() { face::LEAD_ARC } else { face::LEAD_LINE }
}

pub struct Entry {
    pub drawing: Vec<[f64; 2]>,
    pub(super) curve: Option<tube::entry::Edge>,
    pub pierce: [f64; 2],
    pub contact: [f64; 2],
    pub surface: Vec<CutPoint>,
}

pub fn entry_preview(stock: &Section, feature: &Feature) -> Result<Entry, String> {
    let tech = Choices::default().resolve(stock.wall, "")?;
    if let tube::Kind::Contour { points } = &feature.kind {
        // TU722. Show the same waste-side pierce and developed
        // contact as the window. Keep both sides of a heel.
        let spans = tube::contour::entry(stock, feature, tech.lead_limit_mm)?;
        let Some((first, last)) = spans.first().zip(spans.last()) else {
            return Err("Give the window a clear entry in waste.".into());
        };
        let &contact = points.first().ok_or("Enter a closed outline first.")?;
        let pierce = [contact[0] + first[0][0] - last[1][0], contact[1] + last[1][1] - first[0][1]];
        let mut surface = Vec::<CutPoint>::new();
        let sample = tube::contour::sampler(stock, feature);
        for [a, b] in spans {
            for q in [a, b] {
                let at = sample(q, (a[1] + b[1]) * 0.5).cut;
                if surface.last().is_none_or(|p| p.p != at.p || p.normal != at.normal || p.tool != at.tool) {
                    surface.push(at);
                }
            }
        }
        return Ok(Entry { drawing: vec![pierce, contact], curve: None, pierce, contact, surface });
    }
    prepare(stock, feature, tech)
}

pub(super) fn axis(feature: &Feature) -> Option<V3> {
    if let On::Projected(a) = feature.on {
        let (s, c) = a.to_radians().sin_cos();
        Some([0., -s, c])
    } else {
        None
    }
}

pub(super) fn prepare(stock: &Section, feature: &Feature, tech: Technology) -> Result<Entry, String> {
    if feature.kind.marking() || feature.kind.scrap_split() || feature.kind.contour() {
        return Err("Select a hole, slot or rectangle to preview an entry.".into());
    }
    if let Some(a) = feature.arc_lead() {
        return arc::prepare(stock, feature, a, tech.requested.lead_limit_mm);
    }
    if let Some(line) = feature.straight_lead()
        && let Some(limit) = tech.requested.lead_limit_mm
        && line.length_mm > limit + 1e-8
    {
        return Err("This opening has a longer straight lead than the selected limit. Shorten the lead or clear the study limit.".into());
    }
    let (first, pierce) = feature.entry_points(tech.lead_limit_mm)?;
    let length = (first[0] - pierce[0]).hypot(first[1] - pierce[1]);
    let midpoint = feature.straight_lead().and_then(|line| line.midpoint);
    if let Some(m) = midpoint {
        m.check(stock, feature, pierce, first)?;
    }
    let rounds = stock.shape == Shape::Round;
    let radius = stock.width / 2.;
    let fixed = axis(feature);
    // TL223–224. A projected opening uses the fixed direction on the
    // product. Its pierce faces the local wall. Turn during the lead.
    let turn = fixed.map_or(0., |v| {
        let (_, n) = tube::place(stock, feature, pierce);
        (n[1] * v[2] - n[2] * v[1]).atan2(n[1] * v[1] + n[2] * v[2])
    });
    // TL238, TU193. A fitted centre can move by a few nanoradians.
    // Keep the actual normal and contact even on a one-step entry.
    let steps = if turn.abs() > 1e-7 { (turn.to_degrees().abs() / 1.5).ceil().max(2.) } else { 1. };
    let n = if rounds { ((first[1] - pierce[1]).abs() / (8.0 * radius * tube::TOL).sqrt()).ceil() } else { 1. };
    let n = n.max((length / 10.).ceil()).max(steps) as usize;
    if n > 4096 {
        return Err("Shorten the lead inside this feature.".into());
    }
    if let Some(reading) = feature.finish.as_ref().and_then(|v| v.wrapped_reading.as_ref()) {
        reading.check(feature, stock)?;
    }
    let measured = feature.finish.as_ref().and_then(|v| v.projection_reading);
    let mut last = tube::place(stock, feature, first);
    if let Some(fit) = measured {
        super::slot_projection::check(fit, feature, stock)?;
        last = super::slot_projection::at_height(
            last.0,
            fixed.ok_or("The measured slot needs a fixed projection.")?,
            fit.entry_height_mm,
        )
        .ok_or("The measured slot entry no longer meets the wall. Clear its projection reading.")?;
    }
    // TL394–395, TU572. A near-axial measured lead approaches
    // radially, then finishes at the corresponding guide height.
    let axial = measured.is_some()
        && (pierce[1] + feature.across - radius * (first[1] + feature.across) / last.0[1].hypot(last.0[2])).abs()
            <= 1e-7;
    let blend = axial && n == 2 && turn.abs() > 1.5_f64.to_radians() && length <= 10.;
    let n = if blend { 6 } else { n };
    if n != 2 && midpoint.is_some() {
        return Err("This lead has a different number of steps. Clear the measured midpoint.".into());
    }
    let mut surface = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let t = if blend { [0., 0.11, 0.22, 0.5, 0.72, 0.86, 1.][i] } else { i as f64 / n as f64 };
        let mut uv = std::array::from_fn(|k| pierce[k] + (first[k] - pierce[k]) * t);
        if axial {
            uv[1] = pierce[1];
        } else if i == 1
            && n == 2
            && fixed.is_some()
            && let tube::Kind::Hole { diameter } = feature.kind
        {
            // TL457, TU758. Halfway on the outside of the cylinder.
            // Keep a near-tangent lead strictly on the waste side.
            let mid = tube::entry::midpoint::halfway(radius, feature.across, pierce, first, midpoint);
            if (mid[1] - uv[1]).abs() <= tube::TOL && mid[0].hypot(mid[1]) < diameter * 0.5 - 1e-8 {
                uv = mid;
            }
        }
        let (p, normal) = if i == n && measured.is_some() { last } else { tube::place(stock, feature, uv) };
        let mut tool = fixed.unwrap_or(normal);
        if let Some(v) = fixed
            && i < n
        {
            // TL458. The changing inclination is relative to the
            // local normal, even on a measured intermediate station.
            let offset = if i == 1 { midpoint.map_or(0., |v| v.across_mm / radius) } else { 0. };
            let (s, c) = (turn * (1. - t) + offset).sin_cos();
            tool = if i == 0 { normal } else { [0., v[1] * c + v[2] * s, v[2] * c - v[1] * s] };
            if (p[1] * tool[2] - p[2] * tool[1]).abs() >= radius - stock.wall {
                return Err("The turning lead misses the bore. Shorten the lead or move the opening start.".into());
            }
        }
        surface.push(CutPoint { p, normal, tool });
    }
    Ok(Entry { drawing: vec![pierce, first], curve: None, pierce, contact: first, surface })
}
