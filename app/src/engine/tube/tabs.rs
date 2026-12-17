//! TU51–TU52. Position tabs on the developed outline. Split at both
//! boundaries before wrapping it onto the stock, so the head stays on
//! the surface. During preview even optional tabs hold the slug.
use super::{
    CutPoint, Doing, Feature, RUN_CUT, RUN_PIERCE, RunCut, Section, dist, flat_outline, outline_for, path_length,
    path_until, place,
};
use serde::{Deserialize, Serialize};

pub const MAX_TABS: u8 = 32;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tabs {
    pub count: u8,
    pub width: f64,
    /// Centre of the first tab as a percentage of one spacing.
    pub position: f64,
    /// TU778. An empty list keeps the equal spacing from older jobs.
    /// Each listed centre is a percentage of the entire developed cut.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub positions: Vec<f64>,
    pub optional: bool,
}

/// From one point number to the next, inclusive at both ends, counted
/// from 1 in the parent path. Distances follow the sampled 3D path.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct TabSpan {
    pub first_point: usize,
    pub last_point: usize,
    pub from_mm: f64,
    pub to_mm: f64,
    pub optional: bool,
}

impl Tabs {
    pub fn individual(&self) -> bool {
        !self.positions.is_empty()
    }

    /// Initialise from the existing centres so switching the option
    /// does not move the tabs. The standard spacing remains available.
    pub fn set_individual(&mut self, enabled: bool) {
        if !enabled {
            self.positions.clear();
        } else if !self.individual() {
            self.positions =
                (0..self.count).map(|i| (100. * f64::from(i) + self.position) / f64::from(self.count)).collect();
        }
    }

    /// TU779. Do not sort or trim a list. Its numbering follows the cut.
    pub fn centres(value: &str) -> Result<Vec<f64>, String> {
        let mut centres = Vec::new();
        for s in value.split(',') {
            if centres.len() >= MAX_TABS as usize {
                return Err(format!("Use at most {MAX_TABS} tab positions."));
            }
            let p =
                s.trim().parse::<f64>().map_err(|_| "List the tab centres in percent, e.g. tab_positions=15,41,76.")?;
            if !p.is_finite() || p <= 0. || p >= 100. || centres.last().is_some_and(|&last| p <= last) {
                return Err("Give tab positions in increasing order between 0 and 100 percent.".into());
            }
            centres.push(p);
        }
        Ok(centres)
    }

    fn intervals(&self, total: f64) -> Result<Vec<[f64; 2]>, String> {
        if !(1..=MAX_TABS).contains(&self.count) {
            return Err(format!("Use 1 to {MAX_TABS} tabs, or set tabs=0 to remove them."));
        }
        if !self.width.is_finite() || self.width < 0.001 {
            return Err("Give a tab width of at least 0.001 mm.".into());
        }
        if self.individual() {
            if self.positions.len() != usize::from(self.count) {
                return Err("Give one position for each tab, or restore equal spacing with tab_at=50.".into());
            }
            let half = self.width * 0.5;
            let mut end = 0.;
            let mut out = Vec::with_capacity(self.positions.len());
            for (i, pos) in self.positions.iter().enumerate() {
                let centre = total * pos / 100.;
                let (a, b) = (centre - half, centre + half);
                if !total.is_finite() || !centre.is_finite() || a < end + 0.001 || b > total - 0.001 {
                    return Err(format!(
                        "Move tab {} or reduce its width. Leave at least 0.001 mm of cut between tabs and on both sides of the start.",
                        i + 1
                    ));
                }
                out.push([a, b]);
                end = b;
            }
            return Ok(out);
        }
        let pitch = total / self.count as f64;
        let first = pitch * self.position / 100.0;
        let half = self.width * 0.5;
        if !pitch.is_finite() || !first.is_finite() || first - half < 0.001 || first + half > pitch - 0.001 {
            return Err("Tabs must leave room to cut on both sides of the start. Reduce the count or width, or centre the first tab at 50% of its spacing.".into());
        }
        Ok((0..self.count)
            .map(|i| {
                let centre = first + pitch * i as f64;
                [centre - half, centre + half]
            })
            .collect())
    }
    pub fn check(&self, s: &Section, f: &Feature) -> Result<(), String> {
        if f.kind.contour() || f.kind.scrap_split() {
            return Err(
                "Remove tabs from an entered contour or a scrap split. Use a hole, slot or rectangle for tabs.".into(),
            );
        }
        if f.kind.marking() {
            return Err("Marks have no cutout to hold. Remove the tabs.".into());
        }
        // TU780. Include the exact entry point and the outside arc
        // length of projected openings, as the actual splitter does.
        self.intervals(length(&flat_outline(s, f))).map(|_| ())
    }
}

type Point = [f64; 2];
fn distance(p: Point, q: Point) -> f64 {
    (p[0] - q[0]).hypot(p[1] - q[1])
}
fn length(pts: &[Point]) -> f64 {
    pts.windows(2).map(|v| distance(v[0], v[1])).sum()
}

fn split(pts: Vec<Point>, tabs: Option<&Tabs>) -> (Vec<Point>, Vec<[usize; 2]>) {
    let Some(tabs) = tabs else {
        return (pts, vec![]);
    };
    let Ok(intervals) = tabs.intervals(length(&pts)) else {
        // An invalid tab plan must never become a continuous cut.
        return (vec![], vec![]);
    };
    let mut out = Vec::with_capacity(pts.len() + intervals.len() * 2);
    let mut spans = Vec::with_capacity(intervals.len());
    let mut stops = intervals.into_iter().flatten().peekable();
    let mut from = 0;
    let mut inside = false;
    let mut at = 0.0;
    out.push(pts[0]);
    for pair in pts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let d = distance(a, b);
        if d == 0.0 {
            continue;
        }
        let end = at + d;
        while let Some(stop) = stops.next_if(|s| *s <= end + 1e-10) {
            let t = ((stop - at) / d).clamp(0.0, 1.0);
            let q = if (stop - end).abs() < 1e-10 { b } else { [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])] };
            if out.last() != Some(&q) {
                out.push(q);
            }
            if inside {
                spans.push([from, out.len() - 1]);
            } else {
                from = out.len() - 1;
            }
            inside = !inside;
        }
        if out.last() != Some(&b) {
            out.push(b);
        }
        at = end;
    }
    (out, spans)
}

pub fn flat_tabs(s: &Section, f: &Feature) -> Vec<Vec<Point>> {
    if f.tabs.is_none() {
        return Vec::new();
    }
    let (points, spans) = split(flat_outline(s, f), f.tabs.as_ref());
    spans.iter().map(|&[a, b]| points[a..=b].to_vec()).collect()
}

#[derive(Default)]
pub struct FeaturePath {
    pub points: Vec<CutPoint>,
    pub tabs: Vec<TabSpan>,
}
impl FeaturePath {
    pub fn cut_length(&self) -> f64 {
        path_length(&self.points) - self.tabs.iter().map(|t| t.to_mm - t.from_mm).sum::<f64>()
    }
}

pub fn feature_path(section: &Section, f: &Feature) -> FeaturePath {
    // TU664. Invalid previews stay on the cylinder. Fit and post both
    // check the readings independently and refuse a stale drawing.
    if let Ok(Some(points)) = super::mark_heights::path(section, f) {
        return FeaturePath { points, tabs: vec![] };
    }
    if f.kind.contour() {
        return FeaturePath { points: super::contour::cut(section, f), tabs: vec![] };
    }
    let projected = match f.on {
        super::On::Projected(a) => Some(a),
        _ => None,
    };
    let coords = if projected.is_some() { flat_outline(section, f) } else { outline_for(section, f) };
    let (flat, spans) = split(coords, f.tabs.as_ref());
    let points: Vec<_> = flat
        .into_iter()
        .map(|uv| {
            if let Some(a) = projected {
                return super::projection::contact(section, a, uv);
            }
            let (p, n) = place(section, f, uv);
            CutPoint { p, normal: n, tool: n }
        })
        .collect();
    let mut tabs = Vec::with_capacity(spans.len());
    let mut at = 0;
    let mut total = 0.0;
    let mut to = |i: usize| {
        while at < i {
            total += dist(points[at].p, points[at + 1].p);
            at += 1;
        }
        total
    };
    for [a, b] in spans {
        tabs.push(TabSpan {
            first_point: a + 1,
            last_point: b + 1,
            from_mm: to(a),
            to_mm: to(b),
            optional: f.tabs.as_ref().is_some_and(|t| t.optional),
        });
    }
    FeaturePath { points, tabs }
}

impl RunCut {
    /// Time within this cut, including each restart dwell.
    pub(super) fn position_at(&self, time: f64) -> (Doing, f64) {
        if self.tabs.is_empty() {
            return (Doing::Cutting, (time - self.start) / (self.end - self.start).max(1e-9));
        }
        let total = path_length(&self.path);
        let mut dt = time - self.start;
        for tab in &self.tabs {
            if dt < tab.from_mm / RUN_CUT {
                break;
            }
            let end = tab.to_mm / RUN_CUT;
            if dt < end {
                return (Doing::Tab, dt * RUN_CUT / total);
            }
            if dt < end + RUN_PIERCE {
                return (Doing::Piercing, tab.to_mm / total);
            }
            dt -= RUN_PIERCE;
        }
        (Doing::Cutting, (dt * RUN_CUT / total).min(1.0))
    }

    /// Only actual cutting strokes receive the playback highlight.
    pub fn trails(&self, fraction: f64) -> Vec<Vec<CutPoint>> {
        if self.tabs.is_empty() {
            return vec![path_until(&self.path, fraction)];
        }
        let total = path_length(&self.path);
        let stop = total * fraction.clamp(0.0, 1.0);
        let mut first = 0;
        let mut from = 0.0;
        let mut strokes = vec![];
        let mut add = |first: usize, last: usize, from: f64, end: f64| {
            if stop > from && end > from {
                strokes.push(path_until(&self.path[first..=last], ((stop - from) / (end - from)).min(1.0)));
            }
        };
        for t in &self.tabs {
            add(first, t.first_point - 1, from, t.from_mm);
            first = t.last_point - 1;
            from = t.to_mm;
        }
        add(first, self.path.len() - 1, from, total);
        strokes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tube::{self, Face, Kind, On, Shape, TubePart};

    fn design(shape: Shape) -> TubePart {
        let mut part =
            TubePart::new("DEMO", 1, "Demo", Section::new(shape, 72.0, Some(52.0), 3.0, None).unwrap(), 300.0, 1)
                .unwrap();
        part.add_feature(Feature {
            kind: Kind::Rectangle { width: 22.0, height: 14.0, corner: 0.0 },
            on: if shape == Shape::Round { On::Around(0.0) } else { On::Face(Face::Bottom) },
            along: 120.0,
            across: 0.0,
            lead: None,
            finish: None,
            entry_angle: None,
            tabs: Some(Tabs { positions: vec![], count: 2, width: 2.0, position: 50.0, optional: false }),
        })
        .unwrap();
        part
    }

    #[test]
    fn split_in_the_developed_face_and_keep_the_head_on_the_surface() {
        for shape in [Shape::Angle, Shape::Channel, Shape::CChannel, Shape::Round, Shape::Square] {
            let p = design(shape);
            let path = feature_path(&p.section, &p.features[0]);
            assert_eq!(path.tabs.len(), 2);
            let flat = flat_tabs(&p.section, &p.features[0]);
            assert_eq!(flat.len(), 2);
            for a in flat {
                assert!((length(&a) - 2.0).abs() < 1e-7);
            }
            for (i, t) in path.tabs.iter().enumerate() {
                assert!(t.first_point > 1 && t.last_point > t.first_point && t.last_point < path.points.len());
                if shape == Shape::Round {
                    for q in &path.points[t.first_point - 1..t.last_point] {
                        assert!((q.p[1].hypot(q.p[2]) - 36.0).abs() < 1e-8);
                    }
                } else {
                    assert!((t.from_mm - (17.0 + i as f64 * 36.0)).abs() < 1e-8);
                    assert!((t.to_mm - t.from_mm - 2.0).abs() < 1e-8);
                    assert!((path.cut_length() - 68.0).abs() < 1e-8);
                }
            }
        }
    }

    #[test]
    fn playback_switches_off_then_repierces_and_never_paints_the_tab_as_cut() {
        let p = design(Shape::Channel);
        let run = tube::run(&p);
        let cut = &run.cuts[1];
        assert_eq!(run.pierces(), 5);
        assert!((cut.length - 68.0).abs() < 1e-8);
        assert!((p.cut_length() - 68.0).abs() < 1e-8);
        for (i, tab) in cut.tabs.iter().enumerate() {
            let at =
                |v: f64, dt: f64| run.at(&p.section, cut.start + v / RUN_CUT + RUN_PIERCE * i as f64 + dt).unwrap();
            assert_eq!(at(tab.from_mm - 0.1, 0.0).doing, Doing::Cutting);
            let off = at(tab.from_mm + 0.1, 0.0);
            assert_eq!(off.doing, Doing::Tab);
            let restart = at(tab.to_mm, 0.1);
            assert_eq!(restart.doing, Doing::Piercing);
            assert!(dist(restart.head, cut.path[tab.last_point - 1].p) < 1e-8);
            assert_eq!(at(tab.to_mm + 0.1, RUN_PIERCE).doing, Doing::Cutting);
            let length: f64 = cut.trails(off.along).iter().map(|q| path_length(q)).sum();
            assert!((length - tab.from_mm + 2.0 * i as f64).abs() < 1e-8);
        }
        let strokes = cut.trails(1.0);
        assert_eq!(strokes.len(), 3);
        assert!((strokes.iter().map(|q| path_length(q)).sum::<f64>() - cut.length).abs() < 1e-8);
    }

    #[test]
    fn individual_centres_use_the_full_developed_path_and_never_disappear_on_bad_input() {
        for shape in [Shape::Channel, Shape::Round, Shape::Angle] {
            let mut p = design(shape);
            let mut f = p.features[0].clone();
            let t = f.tabs.as_mut().unwrap();
            t.set_individual(true);
            assert_eq!(t.positions, vec![25., 75.]);
            t.set_individual(false);
            assert!(t.positions.is_empty());
            t.positions = vec![5., 70.];
            if shape == Shape::Round {
                f.on = On::Projected(340.);
            }
            p.change_feature(0, f.clone()).unwrap();
            let developed = flat_outline(&p.section, &f);
            let per = length(&developed);
            if shape == Shape::Round {
                assert!(per > 72.1);
            }
            let (pts, pairs) = split(developed, f.tabs.as_ref());
            for ([i, j], fraction) in pairs.into_iter().zip([0.05, 0.7]) {
                assert!((length(&pts[..=i]) - (per * fraction - 1.)).abs() < 1e-8);
                assert!((length(&pts[i..=j]) - 2.).abs() < 1e-8);
            }
            assert_eq!(feature_path(&p.section, &f).tabs.len(), 2);
            let mut bad = f.clone();
            bad.tabs.as_mut().unwrap().positions = vec![25., 26.];
            assert!(feature_path(&p.section, &bad).points.is_empty());
            assert!(p.change_feature(0, bad).is_err());
            assert_eq!(p.features[0], f);
        }
        assert!(Tabs::centres(&(1..=33).map(|i| i.to_string()).collect::<Vec<_>>().join(",")).is_err());
    }

    #[test]
    fn a_rigid_turn_preserves_tab_distances_from_the_entry() {
        let mut p = design(Shape::Channel);
        let f = &mut p.features[0];
        f.on = On::Face(Face::Side);
        f.tabs.as_mut().unwrap().positions = vec![12., 71.];
        let a = feature_path(&p.section, f);
        let b = p.reversed().unwrap();
        let z = feature_path(&b.section, &b.features[0]);
        for (x, y) in a.tabs.iter().zip(&z.tabs) {
            assert!((x.from_mm - y.from_mm).abs() < 1e-8);
            assert!((x.to_mm - y.to_mm).abs() < 1e-8);
        }
        assert_eq!(z.tabs.len(), 2);
    }

    #[test]
    fn reject_bad_widths_counts_and_crossing_the_start_without_losing_the_original() {
        let mut p = design(Shape::Round);
        let initial = p.clone();
        for (count, width, position) in [
            (0, 1.0, 50.0),
            (33, 1.0, 50.0),
            (2, 0.0, 50.0),
            (2, f64::NAN, 50.0),
            (3, 30.0, 50.0),
            (2, 2.0, 1.0),
            (2, 2.0, 99.0),
            (2, 2.0, f64::INFINITY),
        ] {
            let mut f = p.features[0].clone();
            f.tabs = Some(Tabs { positions: vec![], count, width, position, optional: false });
            assert!(p.change_feature(0, f).is_err());
            assert_eq!(p, initial);
        }
    }
}
