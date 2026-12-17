//! TU344. Clip the weld reference line to the developed stock ends.
//! A crossing remains visible in the drawing, independent of kerf.
use super::super::{V3, add, mul, normal_at, unrolled};
use super::{On, TubePart};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct WeldLine {
    /// Index in the unrolled view, from zero.
    pub band: usize,
    pub station: f64,
    pub normal: V3,
    pub start: V3,
    pub end: V3,
}

impl super::Weld {
    fn station(self, s: &super::Section) -> Option<(usize, f64, V3, V3)> {
        let w = self;
        Some(match w.on {
            On::Face(face) => {
                let n = face.normal();
                let origin = add(mul(n, s.face_out(face)), mul(face.across(), w.across));
                (face as usize, w.across, n, origin)
            }
            On::Around(a) => {
                let n = normal_at(a);
                (0, a.to_radians() * s.width * 0.5, n, mul(n, s.width * 0.5))
            }
            On::Projected(_) => return None,
        })
    }
    /// TU344. Share the signed Y and Z of the drawing with the bar plan.
    pub(in crate::engine) fn section_point(self, s: &super::Section) -> Option<[f64; 2]> {
        let (_, _, _, [_, y, z]) = self.station(s)?;
        Some([y, z])
    }
}

impl TubePart {
    pub fn weld_lines(&self) -> Vec<WeldLine> {
        let Some(w) = self.weld else { return vec![] };
        let s = &self.section;
        if w.validate(s).is_err() {
            return vec![];
        }
        let Some((band, station, normal, at)) = w.station(s) else { return vec![] };
        let bands = unrolled(self);
        let Some(flat) = bands.get(band) else { return vec![] };
        let mut spans = Vec::new();
        for quad in flat.strips() {
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for k in 0..4 {
                let ([x, y], [u, v]) = (quad[k], quad[(k + 1) % 4]);
                if station < y.min(v) - 1e-8 || station > y.max(v) + 1e-8 {
                    continue;
                }
                if y == v {
                    lo = lo.min(x).min(u);
                    hi = hi.max(x).max(u);
                } else {
                    let at = x + (u - x) * ((station - y) / (v - y)).clamp(0., 1.);
                    lo = lo.min(at);
                    hi = hi.max(at);
                }
            }
            if hi - lo > 1e-8 {
                spans.push((lo, hi))
            }
        }
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = Vec::<WeldLine>::new();
        for (a, b) in spans {
            if let Some(prev) = out.last_mut()
                && prev.end[0] >= a - 1e-8
            {
                prev.end[0] = prev.end[0].max(b);
                continue;
            }
            let pos = |x| [x, at[1], at[2]];
            out.push(WeldLine { band, station, normal, start: pos(a), end: pos(b) });
        }
        out
    }
}
