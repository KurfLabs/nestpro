//! TL491. A local CAM gauge can follow the original contact radius
//! without changing either skin of the tube or the program thickness.
use super::{Edge, Ends, Place};
use crate::engine::{
    tube::{EndCut, Section, Shape},
    tubecam::CamFace,
};
use crate::lt8::trace;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gauge {
    /// Numbered within the product portion of the round end, from one.
    pub span: usize,
    /// Gauge at the stock radius. Actual contacts scale with radius.
    pub effective_mm: f64,
}

impl Gauge {
    pub fn description(&self) -> String {
        format!("Span {} · measured CAM gauge {:.7} mm at the outside radius", self.span, self.effective_mm)
    }

    fn valid(&self, s: &Section) -> bool {
        let w = self.effective_mm;
        let delta = (s.wall - w).abs();
        w.is_finite() && w > 0. && w < s.corner_radius() && delta > 0.005 && delta <= 0.020
    }

    // TU865. The start sets a single measurement. Include the repeated
    // first point, every later point and any replacement at the join.
    pub(in crate::engine) fn fit(s: &Section, span: usize, original: &CamFace, path: &trace::Face) -> Option<Self> {
        let r = s.corner_radius();
        let a = &original.start;
        let gauge = Self { span, effective_mm: a.wall * r / a.p[1].hypot(a.p[2]) };
        if s.shape != Shape::Round
            || !gauge.valid(s)
            || original.points.len() < 2
            || path.path.len() != original.points.len() + 1
            || span == 0
        {
            return None;
        }
        let mut separate = false;
        for (q, p) in std::iter::once(a).chain(&original.points).zip(&path.path) {
            let at = |v: [f64; 3]| gauge.effective_mm * v[1].hypot(v[2]) / r;
            if !(p.saved_wall_mm == Some(q.wall)
                && (at(q.p) - q.wall).abs() <= 1e-7
                && (at(p.position_mm) - q.wall).abs() <= 0.0002)
            {
                return None;
            }
            separate |= super::dist(a.p, q.p) > 0.000005;
        }
        separate.then_some(gauge)
    }
}

pub fn summaries(ends: &Ends) -> [Vec<Gauge>; 2] {
    ends.each_ref().map(|d| d.as_ref().map_or_else(Vec::new, |e| e.gauges.clone()))
}

impl Edge {
    pub(in crate::engine) fn attach_gauges(
        &mut self,
        s: &Section,
        length: f64,
        right: bool,
        end: &EndCut,
        gauges: Vec<Gauge>,
    ) -> Result<(), String> {
        self.gauges = gauges;
        if !self.gauges_valid(s, end) {
            return Err("Check the measured gauges on the round end.".into());
        }
        self.basis = self.fingerprint(s, length, right, end)?;
        Ok(())
    }

    // TU866. A measure belongs to one span only. Unindexed edges,
    // shoulders and readings from a different basis cannot select it.
    pub(super) fn gauges_valid(&self, s: &Section, end: &EndCut) -> bool {
        if self.gauges.is_empty() {
            return true;
        }
        if s.shape != Shape::Round || end.profile.is_none() || !self.grids.is_empty() {
            return false;
        }
        let n = self.readings.iter().filter(|q| q.place == Place::Start).count();
        self.gauges.len() <= n
            && self.gauges.windows(2).all(|p| p[0].span < p[1].span)
            && self.gauges.iter().all(|q| (1..=n).contains(&q.span) && q.valid(s))
    }

    pub(in crate::engine) fn gauge(&self, span: usize, nominal: f64) -> f64 {
        self.gauges.binary_search_by_key(&span, |q| q.span).map_or(nominal, |i| self.gauges[i].effective_mm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{
        bpf,
        tubebench::{self, fixture},
        tubecam,
    };

    #[test]
    fn a_measured_span_gauge_must_predict_the_rest_and_travel_with_its_drawing() {
        let b = fixture::with_outputs(fixture::round_join_gauge(1.987), |_| {});
        let r = tubebench::review_paths(&b, None, true).unwrap();
        let s = r.section.as_ref().unwrap();
        let cam = tubecam::from_xml(&bpf::xml_text(&bpf::block(&b, "0.1.0.0").unwrap())).unwrap();
        let mut f = cam.contours[0].faces[1].clone();
        let path = &r.trace[0].faces[1];
        let gauge = Gauge::fit(s, 2, &f, path).unwrap();
        assert!((gauge.effective_mm - 1.987).abs() < 1e-9);
        for a in [0., 1.97, 2., 2.003, 2.021, f64::NAN, f64::INFINITY] {
            assert!(!Gauge { span: 2, effective_mm: a }.valid(s));
        }
        f.points[5].wall += 0.0001;
        assert!(Gauge::fit(s, 2, &f, path).is_none());
        let d = r.repair_drawing.as_ref().unwrap();
        let mut p = d.copy("Test", 0, "Steel", 1, false, false).unwrap();
        let mut copy = p.end_readings[0].as_deref().unwrap().clone();
        assert_eq!(copy.gauges, vec![gauge]);
        assert!(copy.check(&p, false).is_ok());
        let end = &p.ends[0];
        copy.gauges.push(gauge);
        assert!(!copy.gauges_valid(s, end));
        copy.gauges.pop();
        copy.gauges[0].span = 4;
        assert!(!copy.gauges_valid(s, end));
        copy.gauges[0].span = 1;
        assert!(copy.check(&p, false).is_err());
        copy.gauges[0] = gauge;
        copy.gauges[0].effective_mm += 0.001;
        assert!(copy.check(&p, false).is_err());
        copy.gauges.clear();
        assert!(copy.check(&p, false).is_err());
        p.set_end(false, EndCut::default()).unwrap();
        assert!(p.end_readings[0].is_none());
    }
}
