//! TL452–453, TU744–748. A stepped end is still a dimensioned drawing.
//! Transfer a closing pair only after accounting for every face and
//! checking both radial surfaces and the direction of travel.
use super::*;

const BAND: f64 = 0.005;

impl Rim {
    // Distance along the developed run. Leave radius and tangent
    // checks to the independent comparison with the fitted grid.
    fn station(&self, v: Run, p: V3) -> Option<f64> {
        if !p.iter().all(|b| b.is_finite()) || (p[1].hypot(p[2]) - self.r).abs() > tube::TOL {
            return None;
        }
        let theta = p[1].atan2(p[2]);
        let d = match v.edge {
            Edge::Arc { a, x, .. } => {
                if (p[0] - x).abs() > EPS {
                    return None;
                }
                let mm = ((theta - a) * self.sign).rem_euclid(TAU) * self.r;
                if TAU * self.r - mm < EPS { 0. } else { mm }
            }
            Edge::Axial { angle, from, to } => {
                if ((theta - angle) * 0.5).sin().abs() * 2. * self.r > EPS {
                    return None;
                }
                (p[0] - from) * (to - from).signum()
            }
        };
        (d >= v.lo - EPS && d <= v.hi + EPS).then_some(d)
    }

    // TU744. Extra stops may only describe one more return pair at
    // the original middle of the same turn. Compare on the development
    // so an intervening shoulder contributes its full axial travel.
    fn closing(&self, stations: &[V3]) -> Option<Vec<f64>> {
        if !matches!(stations.len(), 3 | 5) {
            return None;
        }
        let first = self.runs[0];
        if (self.station(first, stations[0])? - first.lo).abs() > EPS {
            return None;
        }
        let mut stops = Vec::new();
        for &p in &stations[1..] {
            let mut start = 0.;
            let mut position = None;
            for &v in &self.runs {
                if let Some(d) = self.station(v, p)
                    && d > v.lo + EPS
                    && d < v.hi - EPS
                {
                    if position.is_some() {
                        return None;
                    }
                    position = Some(start + d - v.lo);
                }
                start += v.len();
            }
            stops.push(position?);
        }
        if stops.windows(2).any(|w| w[1] <= w[0] + EPS) {
            return None;
        }
        let mut expected = vec![self.length - 5., self.length - 1.];
        if stops.len() == 4 {
            let middle = first.hi * 0.5 - first.lo;
            let old = if middle > EPS { middle } else { self.length + middle };
            expected.extend([(old - 5.).rem_euclid(self.length), (old - 1.).rem_euclid(self.length)]);
            expected.sort_by(f64::total_cmp);
        }
        if stops.iter().zip(expected).any(|(a, b)| (a - b).abs() > BAND) {
            return None;
        }
        Some(stops)
    }

    pub(super) fn positions(&self, stations: &[V3], grids: &[Grid]) -> Option<Vec<Run>> {
        if grids.len() != self.arcs {
            return None;
        }
        let runs = self.divided(&self.closing(stations)?);
        let mut k = 0;
        for v in &runs {
            let points = self.sample(*v, v.id().map(|i| grids[i]))?;
            if k == 0 {
                if distance(stations[0], points.first()?.p) > EPS {
                    return None;
                }
                k += 1;
            }
            if k < stations.len() && distance(stations[k], points.last()?.p) < EPS {
                k += 1;
            }
        }
        (k == stations.len()).then_some(runs)
    }
}

// TU745. A known front can disambiguate an arc with only one
// intermediate position. Never allow it to override the radial fit.
fn agrees(p: &CamPoint, q: &CamPoint) -> bool {
    distance(p.p, q.p) < EPS
        && distance(p.v, q.v) < EPS
        && distance(p.n, q.n) < EPS
        && (p.wall - q.wall).abs() < EPS
        && q.front.is_none_or(|f| (p.front.unwrap_or(0.) - f).abs() < 1e-6)
}

fn matches(rim: &Rim, v: Run, g: Option<Grid>, f: &CamFace) -> bool {
    let Some(points) = rim.sample(v, g) else {
        return false;
    };
    points.len() == f.points.len()
        && agrees(&points[0], &f.start)
        && points.iter().zip(&f.points).all(|(p, q)| agrees(p, q))
}

pub(in crate::engine) fn recover(
    s: &Section,
    length: f64,
    right: bool,
    e: &EndCut,
    g: &CamContour,
) -> Option<(Vec<V3>, Vec<Grid>)> {
    let rim = Rim::new(s, length, right, e)?;
    if g.half_bevel || g.trims_missing != 0 || g.joints != [0, 0] || g.faces.len() > rim.runs.len() + 4 {
        return None;
    }
    let mut stations = vec![g.faces.first()?.points.first()?.p];
    let mut runs = rim.runs.iter().copied();
    let mut v = runs.next();
    for f in &g.faces {
        if f.kind != face::CUT || f.flat || !f.sensor || f.points.len() < 2 || f.points.len() > 65536 {
            return None;
        }
        let run = v?;
        let end = f.points.last()?.p;
        let to = rim.station(run, end)?;
        if to <= run.lo + EPS {
            return None;
        }
        if to < run.hi - EPS {
            stations.push(end);
            v = Some(Run { lo: to, ..run });
        } else {
            v = runs.next();
        }
    }
    if v.is_some() {
        return None;
    }
    let runs = rim.divided(&rim.closing(&stations)?);
    if runs.len() != g.faces.len() {
        return None;
    }
    let mut grids = Vec::new();
    for id in 0..rim.arcs {
        // TU748. Both sides of an interrupted arc must select one grid.
        // Prefer the undivided tip when the extra split changes nothing.
        let mut choices = Vec::new();
        for reverse in [false, true] {
            for divide_end in [false, true] {
                let grid = Grid { reverse, divide_end };
                if runs
                    .iter()
                    .zip(&g.faces)
                    .filter(|(v, _)| v.id() == Some(id))
                    .all(|(&v, f)| matches(&rim, v, Some(grid), f))
                {
                    choices.push(grid);
                    break;
                }
            }
        }
        // A whole number of two-degree intervals has the same
        // physical grid in either direction.
        if choices.len() > 1 {
            let Edge::Arc { sweep, .. } = runs.iter().find(|v| v.id() == Some(id))?.edge else {
                return None;
            };
            let n = sweep / STEP;
            if (n - n.round()).abs() > 1e-7 {
                return None;
            }
        }
        grids.push(*choices.first()?);
    }
    if runs.iter().zip(&g.faces).any(|(&v, f)| v.id().is_none() && !matches(&rim, v, None, f)) {
        return None;
    }
    Some((stations, grids))
}

pub(in crate::engine) fn valid(
    s: &Section,
    length: f64,
    right: bool,
    e: &EndCut,
    stations: &[V3],
    grids: &[Grid],
) -> bool {
    Rim::new(s, length, right, e).and_then(|rim| rim.positions(stations, grids)).is_some()
}

/// TU749. Measured distance along metal, including each axial return.
#[derive(Clone, Debug, Serialize)]
pub struct Return {
    pub before_entry_mm: f64,
    pub on_shoulder: bool,
}
impl Return {
    pub fn description(&self) -> String {
        let place = if self.on_shoulder { "Shoulder" } else { "Arc" };
        format!("{place} · {:.6} mm before entry", self.before_entry_mm)
    }
}

pub fn returns(s: &Section, length: f64, ends: &[EndCut; 2], data: &tube::readings::Ends) -> [Vec<Return>; 2] {
    std::array::from_fn(|i| {
        let Some(edge) = data[i].as_ref() else {
            return Vec::new();
        };
        let Some(rim) = Rim::new(s, length, i == 1, &ends[i]) else {
            return Vec::new();
        };
        let (stations, grids) = edge.shoulders();
        if rim.arcs != grids.len() {
            return Vec::new();
        }
        let Some(positions) = rim.closing(&stations) else {
            return Vec::new();
        };
        positions
            .into_iter()
            .map(|at| {
                let mut end = 0.;
                let at_axial = rim
                    .runs
                    .iter()
                    .find(|v| {
                        end += v.len();
                        end > at
                    })
                    .is_some_and(|v| v.id().is_none());
                Return { before_entry_mm: rim.length - at, on_shoulder: at_axial }
            })
            .collect()
    })
}
