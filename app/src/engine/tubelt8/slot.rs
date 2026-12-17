//! TU551–553. Keep an eighth grid on each complete rounded end,
//! including the straight runs, before splitting for entry and finish.
use super::{ends::face_on, linear, paths::distance};
use crate::engine::{
    tube::{ClosingSpans, Feature, TOL, slot::Slot},
    tubecam::{CamFace, CamPoint, face},
    tubeprogram::MAX_POINTS,
};
const EPS: f64 = 1e-8;

pub(super) fn grouped(
    f: &Feature,
    finish: ClosingSpans,
    first_uv: [f64; 2],
    first: &CamPoint,
    make: &impl Fn([f64; 2]) -> CamPoint,
    faces: &mut Vec<CamFace>,
) -> Result<f64, String> {
    let slot = Slot::read(f, finish.cap_run_mm, finish.cap_reading)?;
    let entry = slot.station(first_uv);

    let chord = 2. * (1. - TOL / slot.radius).clamp(-1., 1.).acos();
    let step = (slot.radius * chord.min(6_f64.to_radians())).min(10.);
    let error = "Reduce the slot size or the cap run. Too many contacts are needed.";
    if step <= 0. || !step.is_finite() {
        return Err(error.into());
    }
    let mut left = MAX_POINTS;
    let mut travelled = 0.;
    let mut last = first.clone();
    for (mut start, end, origin) in slot.sections(entry) {
        for stop in finish.stations().map(|v| slot.length() - v).chain([end]) {
            if stop <= start + EPS || stop > end + EPS {
                continue;
            }
            let stop = stop.min(end);
            let mut points = vec![last.clone()];
            let mut emit = |s: f64| -> Result<(), String> {
                left = left.checked_sub(1).ok_or(error)?;
                let q = if s >= slot.length() - EPS { first.clone() } else { make(slot.at(entry + s)) };
                travelled += distance(last.p, q.p);
                points.push(q.clone());
                last = q;
                Ok(())
            };
            if let Some(a) = origin {
                let prev0 = slot.to_parameter(entry + start) - entry;
                let hi = slot.to_parameter(entry + stop) - entry;
                let mut prev = prev0;
                for next in (1..8)
                    .map(|k| a + slot.cap * k as f64 / 8.)
                    .filter(|s| *s > prev0 + EPS && *s < hi - EPS)
                    .chain([hi])
                {
                    let n = (((next - prev) / step - 1e-10).ceil() as usize).max(1);
                    if n > MAX_POINTS {
                        return Err(error.into());
                    }
                    for i in 1..=n {
                        emit(slot.to_distance(entry + prev + (next - prev) * i as f64 / n as f64) - entry)?
                    }
                    prev = next;
                }
            } else {
                for t in linear::stops(stop - start)? {
                    emit(start + (stop - start) * t)?
                }
            }
            faces.push(face_on(face::CUT, true, None, points, 0));
            start = stop;
        }
    }
    if travelled <= EPS || distance(last.p, first.p) > 1e-6 {
        return Err("Check the slot size and the cap joins. The cut did not close.".into());
    }
    Ok(travelled)
}
