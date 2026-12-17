//! TU665–666. Split the optional heights from the ordinary editable
//! drawing. Retain no source moves, product tools or marking rows.

use super::{
    CamContour, Feature, On, Section, Serialize, TubePart, face,
    tube::{Kind, MarkHeights},
    tubeprogram,
};

#[derive(Debug, Default, Clone, Serialize)]
pub struct Marks {
    pub wrapped: usize,
    pub measured: Vec<Measured>,
    pub skipped: Vec<Skipped>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Measured {
    pub feature: usize,
    pub cut: usize,
    pub heights: MarkHeights,
}

#[derive(Debug, Clone, Serialize)]
pub struct Skipped {
    pub feature: usize,
    pub reason: String,
}

impl Marks {
    pub(super) fn collect(
        &mut self,
        s: &Section,
        g: &CamContour,
        f: &Feature,
        feature: usize,
        cut: usize,
        length: f64,
    ) {
        if !matches!(f.on, On::Around(_)) || !f.kind.marking() {
            return;
        }
        self.wrapped += 1;
        // TU259 checked the coincidence and switch at every joint.
        let points: Vec<_> = g
            .faces
            .iter()
            .filter(|q| q.kind == face::CUT)
            .enumerate()
            .flat_map(|(i, face)| face.points.iter().skip(usize::from(i > 0)))
            .map(|p| [length - p.p[0], p.p[1], p.p[2]])
            .collect();
        // TL470, TU814. Take the factor only from consistent direct
        // evidence on the whole mark. Check both copies at every join.
        let readings = MarkHeights::recover(s, f, &points).map(|mut h| {
            h.half_gauge = !points.is_empty() && g
                .faces
                .iter()
                .filter(|q| q.kind == face::CUT)
                .flat_map(|q| std::iter::once(&q.start).chain(&q.points))
                .all(|q| {
                    let half = s.wall * q.p[1].hypot(q.p[2]) / s.width;
                    q.wall > 0. && half > 0.000002 && (q.wall - half).abs() <= 0.000001
                });
            h
        });
        match readings {
            Ok(h) if h.is_empty() => {}
            Ok(heights) => self.measured.push(Measured { feature, cut, heights }),
            Err(reason) => self.skipped.push(Skipped { feature, reason }),
        }
    }

    pub(in crate::engine) fn apply(&self, p: &mut TubePart) -> Result<(), String> {
        if self.measured.is_empty() {
            return Err(
                "No measured heights on closed, wrapped marks. Omit mark_heights to copy the nominal drawing.".into()
            );
        }
        for m in &self.measured {
            let i = m.feature.checked_sub(1).ok_or("Missing mark number.")?;
            let mut f = p.features.get(i).ok_or("A measured stroke has no matching mark.")?.clone();
            let Kind::Mark { heights, .. } = &mut f.kind else {
                return Err("The measured operation must be a mark.".into());
            };
            *heights = m.heights.clone();
            p.change_feature(i, f)?;
        }
        tubeprogram::check(p)
    }
}
