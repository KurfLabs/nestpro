//! TL445–447, TU728–734. Two independent round sides of a sharp
//! wrapped rectangle. Use the developed distance to locate a finish
//! and the local two-degree guide for the radial contact and tangent.
use super::{
    paths::{distance, point},
    turn::Side,
};
use crate::engine::{
    tube::{self, ClosingSpans, Feature, Kind, On, Section, Shape, entry::Edge},
    tubecam::{CamContour, CamPoint, face, geo},
};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;
use std::sync::Arc;

const STEP: f64 = PI / 90.;
const EPS: f64 = 1e-8;
const CLEAR: &str = "The wrapped sides need the original sharp rectangle, stock diameter and axial entry. Use clear_wrapped_reading=true or Clear wrap before resizing.";

/// TU728. Only the entry across the rectangle and a direction for
/// each of the two guides. Never store the sequence of contacts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub outside_mm: f64,
    pub width_mm: f64,
    pub height_mm: f64,
    pub entry_across_mm: f64,
    pub reverse_grid: [bool; 2],
}

fn sizes(f: &Feature, r: f64) -> Option<(f64, f64, f64)> {
    let (On::Around(around), Kind::Rectangle { width, height, corner: 0. }) = (f.on, &f.kind) else { return None };
    let sweep = height / r;
    if f.tabs.is_some()
        || f.entry_angle.is_some()
        || !around.is_finite()
        || !r.is_finite()
        || r <= 0.
        || !(*width > 0. && width.is_finite())
        || !(STEP * 2. ..=PI + EPS).contains(&sweep)
        || r * 0.00007 >= tube::TOL
    {
        return None;
    }
    Some((*width, *height, -around.to_radians()))
}

impl Reading {
    pub fn description(&self) -> String {
        let direction = |rev: bool| if rev { "positive Across" } else { "negative Across" };
        format!(
            "Entry {:+.9} mm across centre. The arc grid starts from {} on the entry side and {} on the opposite side.",
            self.entry_across_mm,
            direction(self.reverse_grid[0]),
            direction(self.reverse_grid[1])
        )
    }
    pub(in crate::engine) fn check(&self, f: &Feature, s: &Section) -> Result<(), String> {
        let (width, height, _) = sizes(f, s.width * 0.5).ok_or(CLEAR)?;
        if s.shape != Shape::Round
            || self.outside_mm != s.width
            || self.width_mm != width
            || self.height_mm != height
            || !self.entry_across_mm.is_finite()
            || self.entry_across_mm.abs() > 0.0001
            || self.entry_across_mm.abs() >= height * 0.5 - EPS
        {
            return Err(CLEAR.into());
        }
        Ok(())
    }
}

impl Side {
    // TU729. The side's direction determines which end gets a
    // fractional last knot. Keep the parameter increasing in Across.
    fn new(r: f64, centre: f64, height: f64, reverse: bool) -> Option<Self> {
        let sweep = height / r;
        let n = ((sweep / STEP - 1e-8).ceil() as usize).clamp(2, 91);
        Self::fit(r,centre,sweep,reverse,n)
    }
    // TL445. Select the full eighths between the actual endpoints.
    // Clipping either end starts a fresh spacing decision.
    fn span(
        &self,
        x: f64,
        wall: f64,
        begin: f64,
        end: f64,
        nominal: bool,
        remaining: &mut usize,
    ) -> Result<Vec<CamPoint>, String> {
        let position = |u: f64| if nominal && u.abs() < 1e-10 { 0.5 } else { self.parameter(u) };
        let (mut a, b) = (position(begin), position(end));
        let sign = (b - a).signum();
        // TU735. The nominal lead is centred on the actual stock.
        // Do not create a false extra interval beside the midpoint.
        let sample = |t: f64| {
            let mut q = self.sample(t, x, wall, sign);
            if nominal && t == 0.5 {
                let (y, z) = self.centre.sin_cos();
                let v = [0., y, z];
                q = CamPoint { front: q.front, ..point([x, self.r * y, self.r * z], v, v, wall, self.r) };
            }
            q
        };
        let mut points = vec![sample(a)];
        let chord = 2. * (1. - (tube::TOL / self.r - 0.00007)).clamp(-1., 1.).acos();
        let step = 5.25_f64.to_radians().min(10. / self.r).min(chord);
        let bounds = (1..8).map(|i| if sign > 0. { i as f64 / 8. } else { 1. - i as f64 / 8. });
        let (lo, hi) = (a.min(b), a.max(b));
        let eps = 1e-10 / (self.sweep * self.r);
        for to in bounds.filter(|&v| v > lo + eps && v < hi - eps).chain([b]) {
            let count = (((to - a).abs() * self.sweep / step - 1e-10).ceil() as usize).max(1);
            *remaining = remaining.checked_sub(count).ok_or("Reduce the size of the wrapped opening.")?;
            for i in 1..count {
                points.push(sample(a + (to - a) * (i as f64 / count as f64)));
            }
            points.push(sample(to));
            a = to;
        }
        Ok(points)
    }
}

pub(super) struct Profile {
    sides: [Side; 2],
    wall: f64,
    nominal: bool,
}

impl Profile {
    pub fn new(f: &Feature, r: Option<f64>, wall: f64) -> Option<Self> {
        let r = r?;
        let (_, height, centre) = sizes(f, r)?;
        let fit = f.finish.as_ref().and_then(|v| v.wrapped_reading.as_deref());
        let reverse = fit.map_or([false, true], |fit| fit.reverse_grid);
        Some(Self {
            sides: [Side::new(r, centre, height, reverse[0])?, Side::new(r, centre, height, reverse[1])?],
            wall,
            nominal: fit.is_none(),
        })
    }
    pub fn segment(
        &self,
        edge: Edge,
        lo: f64,
        hi: f64,
        x: f64,
        remaining: &mut usize,
    ) -> Result<Option<Vec<CamPoint>>, String> {
        if let Edge::Line(a, b) = edge
            && a[0] == b[0]
            && a[1] != b[1]
        {
            let side = &self.sides[usize::from(a[0] < 0.)];
            return side.span(x, self.wall, edge.sample(lo)[1], edge.sample(hi)[1], self.nominal, remaining).map(Some);
        }
        Ok(None)
    }
}

/// TU731–733. Verify the complete perimeter. Each axial side, both
/// normals and the actual positions of the arc joins must agree.
pub(in crate::engine) fn recover(s: &Section, f: &Feature, g: &CamContour, length: f64) -> Option<ClosingSpans> {
    if g.kind != geo::CLOSED || s.shape != Shape::Round {
        return None;
    }
    let r = s.width * 0.5;
    let (width, height, centre) = sizes(f, r)?;
    let cuts = g.faces.iter().filter(|q| q.kind == face::CUT).take(8).collect::<Vec<_>>();
    let &[first, _, _, _, _, before, last] = cuts.as_slice() else { return None };
    let (sn, c) = centre.sin_cos();
    let pos = |q: &CamPoint| {
        let [x, y, z] = q.p;
        [length - x - f.along, r * (c * y - sn * z).atan2(sn * y + c * z)]
    };
    let entry = pos(first.points.first()?)[1];
    let begin = entry - pos(before.points.first()?)[1];
    let stop = entry - pos(last.points.first()?)[1];
    if entry.abs() > 0.0001
        || (begin - 5.).abs() > 0.025
        || (stop - 1.).abs() > 0.025
        || begin >= height * 0.5 + entry - EPS
    {
        return None;
    }
    let (a, b) = (width * 0.5, height * 0.5);
    let joints = [[a, entry], [a, b], [-a, b], [-a, -b], [a, -b], [a, entry - begin], [a, entry - stop], [a, entry]];
    let sides = [Side::new(r, centre, height, false)?, Side::new(r, centre, height, true)?];
    let mut error = [[0_f64; 2]; 2];
    for (i, cut) in cuts.iter().enumerate() {
        let d = joints[i];
        let e = joints[i + 1];
        if cut.points.len() < 2
            || !cut.start.p.iter().all(|x| x.is_finite())
            || distance(cut.start.p, cut.points.first()?.p) > EPS
            || !near(pos(&cut.start), d)
            || !near(pos(cut.points.last()?), e)
        {
            return None;
        }
        let k = usize::from(d[0] == e[0]);
        let sign = (e[k] - d[k]).signum();
        let mut prev = d[k];
        for (j, q) in cut.points.iter().enumerate() {
            let uv = pos(q);
            if !uv.iter().all(|n| n.is_finite())
                || (uv[1 - k] - d[1 - k]).abs() > EPS
                || (j > 0 && (uv[k] - prev) * sign <= 0.)
            {
                return None;
            }
            prev = uv[k];
            let n = q.p[1].hypot(q.p[2]);
            let v = [0., q.p[1] / n, q.p[2] / n];
            if !(n > 0. && distance(q.v, v) < EPS && distance(q.n, v) < EPS && (q.wall - s.wall * n / r).abs() < EPS) {
                return None;
            }
            if k == 0 {
                if (n - r).abs() > EPS {
                    return None;
                }
            } else {
                for (p, side) in sides.iter().enumerate() {
                    let h = side.guide.sample(side.parameter(uv[1]));
                    let peak = &mut error[usize::from(d[0] < 0.)][p];
                    *peak = peak.max((n - h[1].hypot(h[2])).abs());
                }
            }
        }
    }
    // An incomplete arc containing just the endpoints can fit either
    // direction. Only accept that ambiguity for equivalent grids.
    let intervals = height / (r * STEP);
    if (intervals - intervals.round()).abs() > 1e-7 && error.iter().any(|&[a, b]| a.max(b) <= EPS) {
        return None;
    }
    let reverse = error.map(|[a, b]| b + 1e-9 < a);
    if error.iter().any(|&[a, b]| a.min(b) > EPS) {
        return None;
    }
    let reading = Reading {
        outside_mm: s.width,
        width_mm: width,
        height_mm: height,
        entry_across_mm: entry,
        reverse_grid: reverse,
    };
    let result =
        ClosingSpans { begin_mm: begin, last_mm: stop, wrapped_reading: Some(Arc::new(reading)), ..Default::default() };
    result.check(f, s).ok()?;
    Some(result)
}
fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < EPS
}

#[cfg(test)]
pub(crate) fn demo() -> (tube::TubePart, crate::engine::tubecam::TubeCam) {
    use tube::{StraightLead, TubePart};
    let s = Section::new(Shape::Round, 50., None, 2., None).unwrap();
    let mut p = TubePart::new("Demo", 1, "Demo", s, 300., 1).unwrap();
    let (width, height) = (12., 25. * 137_f64.to_radians());
    let selection = Reading {
        outside_mm: 50.,
        width_mm: width,
        height_mm: height,
        entry_across_mm: 0.000004,
        reverse_grid: [true, false],
    };
    let finish = ClosingSpans {
        begin_mm: 5.0013,
        last_mm: 1.0007,
        wrapped_reading: Some(Arc::new(selection)),
        ..Default::default()
    };
    p.add_feature(Feature {
        kind: Kind::Rectangle { width, height, corner: 0. },
        on: On::Around(90.),
        along: 110.,
        across: 0.,
        tabs: None,
        entry_angle: None,
        lead: Some(crate::engine::tube::Lead::Straight(StraightLead { midpoint: None, length_mm: 3., angle: 0. })),
        finish: Some(finish),
    })
    .unwrap();
    let cam = super::paths::make(&p, false, &super::tests::profile(), "FE", &mut 250000).unwrap().0;
    (p, cam)
}

/// TU736. Insert one freshly prepared opening between the two hand-
/// dimensioned ends, then run the ordinary reader on a complete job.
#[cfg(test)]
pub(crate) fn demo_file() -> Vec<u8> {
    use crate::engine::{
        bpf::{self, repack::draft},
        tubebench::fixture,
    };
    let (_, cam) = demo();
    let record = draft::encode(&cam).unwrap();
    let fresh = String::from_utf8(bpf::unpack_xml(&record.bytes).unwrap()).unwrap();
    let start = fresh.match_indices("<info_geo ").nth(1).unwrap().0;
    let end = start + fresh[start..].find("</info_geo>").unwrap() + "</info_geo>".len();
    let opening = format!("<info_geo{}", &fresh[start + fresh[start..end].find('>').unwrap()..end]);
    let base = fixture::round_with_offset(0.);
    let read = |key: &str| String::from_utf8(bpf::block(&base, key).unwrap()).unwrap();
    let xml = read("0.1.0.0")
        .replacen("</info_geo>", &format!("</info_geo>{opening}"), 1)
        .replacen("<info_rapido><tipo>10", "<info_rapido><tipo>20", 1)
        .replace("<info_rapido><tipo>99", "<info_rapido><tipo>20</tipo></info_rapido><info_rapido><tipo>99");
    let nesting = read("0.3.0.0").replace("<Geo>2", "<Geo>3");
    let bytes = bpf::test_file(&[
        ("0.1.0.0", xml.as_bytes()),
        ("0.3.0.0", nesting.as_bytes()),
        ("1.2.0.0", read("1.2.0.0").as_bytes()),
        ("1.2.1.1", read("1.2.1.1").as_bytes()),
    ]);
    fixture::with_outputs(bytes, |_| {})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read_a_packed_wrapped_rectangle_and_retain_only_the_guide_and_finish_choices() {
        let file = demo_file();
        let study = crate::engine::tubebench::review(&file, None).unwrap();
        assert!(study.verification.editable_copy.available, "{:?}", study.verification.editable_copy);
        let d = study.drawing.unwrap();
        assert_eq!(d.finishes.wrapped_openings, 1, "{:?}", d.finishes);
        let [q] = d.finishes.measured.as_slice() else { panic!("{:?}", d.finishes) };
        let r = q.spans.wrapped_reading.as_ref().unwrap();
        assert_eq!(r.reverse_grid, [true, false]);
        assert!((r.entry_across_mm - 0.000004).abs() < 1e-8);
        assert!((q.spans.begin_mm - 5.0013).abs() < 1e-8 && (q.spans.last_mm - 1.0007).abs() < 1e-8);
    }

    #[test]
    fn both_guides_need_independent_support_from_the_full_opening() {
        let (p, cam) = demo();
        let s = &p.section;
        let mut f = p.features[0].clone();
        f.finish = None;
        let c = &cam.contours[1];
        let measured = recover(s, &f, c, p.length).unwrap();
        let r = measured.wrapped_reading.as_ref().unwrap();
        assert_eq!(r.reverse_grid, [true, false]);
        for i in 0..10 {
            let mut other = c.clone();
            let mut cuts: Vec<_> = other.faces.iter_mut().filter(|q| q.kind == face::CUT).collect();
            match i {
                0 => cuts[0].points[2].p[0] += 0.001,
                1 => cuts[2].points[1].p[2] += 0.00001,
                2 => cuts[2].points[1].v[0] += 0.01,
                3 => cuts[3].points[0].n[0] += 0.01,
                4 => cuts[4].points[2].wall += 0.0001,
                5 => cuts[5].start.p[0] += 0.02,
                6 => cuts[6].points.reverse(),
                7 => cuts[1].points.clear(),
                8 => cuts[1].points[0].p[2] = f64::NAN,
                _ => {
                    let end = cuts[2].points.len() - 1;
                    cuts[2].points.drain(1..end);
                }
            }
            assert!(recover(s, &f, &other, p.length).is_none(), "{i}");
        }
        let mut p = p.clone();
        let mut moved = p.features[0].clone();
        moved.on = On::Around(359.);
        moved.along += 4.;
        p.change_feature(0, moved.clone()).unwrap();
        let mut bad = moved.clone();
        bad.entry_angle = Some(20.);
        assert!(p.change_feature(0, bad).is_err());
        let mut bad = moved.clone();
        bad.kind = Kind::Rectangle { width: 14., height: r.height_mm, corner: 0. };
        assert!(p.change_feature(0, bad).is_err());
        let mut bad = moved.clone();
        Arc::make_mut(bad.finish.as_mut().unwrap().wrapped_reading.as_mut().unwrap()).entry_across_mm = f64::INFINITY;
        assert!(p.change_feature(0, bad).is_err());
        assert_eq!(p.features[0], moved);
    }

    #[test]
    fn contacts_stay_on_the_wall_and_joins_stay_connected_across_eighths() {
        let (mut p, _) = demo();
        for d in [12., 22., 90., 220., 280.] {
            let r = d * 0.5;
            p.section = Section::new(Shape::Round, d, None, d * 0.1, None).unwrap();
            for arc in [4.1_f64, 6., 110., 144.25, 155., 180.] {
                let height = r * arc.to_radians();
                for b in [height * 0.5, height * 0.5 + 0.8, height + 12.] {
                    let mut f = p.features[0].clone();
                    f.finish = Some(ClosingSpans { begin_mm: b, last_mm: height * 0.16, ..Default::default() });
                    f.kind = Kind::Rectangle { width: 12., height, corner: 0. };
                    f.on = On::Around(359.9);
                    p.change_feature(0, f.clone()).unwrap();
                    let cam = super::super::paths::make(&p, false, &super::super::tests::profile(), "FE", &mut 250000)
                        .unwrap()
                        .0;
                    let c = &cam.contours[1];
                    let mut prev = None;
                    for q in c.faces.iter().filter(|x| x.kind == face::CUT) {
                        for (i, g) in q.points.iter().enumerate() {
                            let radius = g.p[1].hypot(g.p[2]);
                            assert!((radius - r).abs() < tube::TOL);
                            assert!((radius - g.wall - (r - p.section.wall)).abs() < tube::TOL);
                            assert!(g.front.is_some());
                            if let Some((at, v)) = prev {
                                let step = distance(g.p, at);
                                if i == 0 {
                                    assert!(step < 1e-7);
                                } else {
                                    assert!(step > 1e-10 && step <= 10.0001);
                                    assert!(distance(g.v, v) < 2. * (3_f64.to_radians().sin()));
                                    let mid = (g.p[1] + at[1]).hypot(g.p[2] + at[2]) * 0.5;
                                    assert!((r - mid).abs() <= tube::TOL);
                                }
                            }
                            prev = Some((g.p, g.v));
                        }
                    }
                }
            }
        }
    }
}
