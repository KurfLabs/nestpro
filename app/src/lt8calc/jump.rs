//! TL146–148, TL372–377, TU482–491. The decision about lifting and
//! the distance request use different stages of cut preparation.
//! Stations explain the programmed distance. They are not extra moves.
use super::{Envelope, Kind, Pt, angle_between, dist, from_turned, modp, rad, round_int, round_to, turn_of};
use serde::Serialize;

type V3 = [f64; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rule {
    LiftRequested,
    FirstCut,
    DownAccepted,
    HalfTurn,
    SideTravel,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Test {
    pub basis: &'static str,
    pub turn_degrees: f64,
    pub delta_y_mm: f64,
    pub side_mm: f64,
    pub half_turn: bool,
    pub exceeds_side_limit: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Decision {
    pub request: i64,
    pub rule: Rule,
    pub head_down: bool,
    pub round_stock: bool,
    pub tests: [Option<Test>; 2],
}
impl Decision {
    pub(super) fn determine(request: i64, kind: Kind, previous: Option<&Pt>, next: &Pt) -> Self {
        let mut out = Self {
            request,
            head_down: request == 10,
            round_stock: kind == Kind::Round,
            rule: Rule::LiftRequested,
            tests: [None; 2],
        };
        if request != 10 {
            return out;
        }
        let Some(s) = previous else {
            out.rule = Rule::FirstCut;
            return out;
        };
        out.rule = Rule::DownAccepted;
        let dy = (next.p[1] - s.p[1]).abs();
        for (slot, (basis, ea, sa)) in
            out.tests.iter_mut().zip([("Tool", turn_of(next.v), turn_of(s.v)), ("Prepared turn", next.a, s.a)])
        {
            let d = (ea - sa).abs() % 360.;
            let half_turn = round_to(d, 3) == 180.;
            let mut turn = ((ea - sa).abs() + 360.) % 360.;
            if turn > 180. {
                turn = 360. - turn;
            }
            let side_mm = rad(turn).sin() * dy;
            let exceeds_side_limit = round_to(turn, 3) > 1. && !out.round_stock && side_mm > 5.;
            *slot = Some(Test { basis, turn_degrees: turn, delta_y_mm: dy, side_mm, half_turn, exceeds_side_limit });
            if half_turn || exceeds_side_limit {
                out.head_down = false;
                out.rule = if half_turn { Rule::HalfTurn } else { Rule::SideTravel };
                break;
            }
        }
        out
    }
    pub fn reason(&self) -> &'static str {
        match self.rule {
            Rule::LiftRequested => "No low move requested.",
            Rule::FirstCut => "First cut. No preceding turn to test.",
            Rule::DownAccepted => "Low move retained after both turn checks.",
            Rule::HalfTurn => "Lift required by the half-turn check.",
            Rule::SideTravel => "Lift required by the sideways travel check.",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Station {
    pub position_mm: V3,
    pub tool: V3,
    pub turn_degrees: f64,
    pub turned_yz_mm: [f64; 2],
    pub stock_height_mm: f64,
    pub distance_mm: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Route {
    pub from_mm: V3,
    pub to_mm: V3,
    pub to_sample: bool,
    pub from_turn_degrees: f64,
    pub to_turn_degrees: f64,
    pub raw_turn_degrees: f64,
    pub turn_degrees: f64,
    pub half_turn_margin_degrees: f64,
    pub intervals: usize,
    pub peak_turn_degrees: f64,
    pub peak_height_mm: f64,
    pub extra_height_mm: f64,
    pub start_gap_mm: f64,
    pub added_target: bool,
    pub distance_mm: f64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stations: Vec<Station>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Travel {
    pub lift: Decision,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<Route>,
}
impl Route {
    /// TU485. Use the same display band as the lift test. The selected
    /// direction above still uses the unrounded difference.
    pub fn near_half_turn(&self) -> bool {
        round_to(self.raw_turn_degrees.abs(), 3) == 180.
    }
    pub fn note(&self) -> String {
        let mut note =
            format!("Turn {:+.9}° · {} intervals · {:.6} mm", self.turn_degrees, self.intervals, self.distance_mm);
        if self.near_half_turn() {
            if self.half_turn_margin_degrees == 0. {
                note.push_str(" · exact half turn");
            } else {
                note += &format!(" · {:.3e}° from half turn", self.half_turn_margin_degrees);
            }
        }
        note
    }
}

/// TL372–377. Compute the request even if the post chose a lift.
pub(super) fn calculate(from: &Pt, to: &Pt, env: &Envelope, to_sample: bool) -> Route {
    let (sx, sy, sz, sa) = (from.p[0], from.y, from.z, from.a);
    let (ex, ey, ez) = (to.p[0], to.y, to.z);
    let mut da = to.a - sa;
    if da > 180.0 {
        da -= 360.0;
    } else if da < -180.0 {
        da += 360.0;
    }
    let ea = sa + da;
    let (dx, dy) = (ex - sx, ey - sy);
    let sv = from.v[0].clamp(-1.0, 1.0).asin();
    let ev = to.v[0].clamp(-1.0, 1.0).asin();
    let dir = if da < 0.0 { -1.0 } else { 1.0 };
    let steps = ((da / 10.0).abs().ceil() as i64).max(6);
    let nf = steps as f64;
    let mut peak = env.highest(sa, sa + da);
    let peak_turn_degrees = peak;
    let mut clear = env.at(peak);
    let peak_height_mm = clear;
    let lift = (ez.max(sz) - clear).max(0.0);
    clear += lift;
    let up = round_to(clear - env.at(sa), 3);
    let down = round_to(clear - (env.at(ea) + lift), 3);
    let step = (da / nf).abs();
    let bulge = 1f64.to_radians().tan() * up.abs().max(down.abs());
    let bx = if dx != 0.0 { bulge.abs() * dx.signum() } else { bulge };
    let by = if dy != 0.0 { bulge.abs() * dy.signum() } else { bulge };
    let (mut last_z, mut last_out) = (sz, sz);
    let mut frac = 0.0f64;
    let mut pts = Vec::with_capacity(steps as usize + 2);
    for i in 0..=steps {
        let k = i as f64 / nf;
        let a = sa + da * i as f64 / nf;
        let mut z = env.at(a) + lift * i as f64 / nf;
        if z < last_z {
            if a * dir > peak * dir {
                peak = env.highest(a, ea);
            }
            let rise = env.at(peak) - last_z;
            let n = if step == 0.0 { 1.0 } else { round_int((round_int(peak - a)).abs() / step) };
            z = if n < 1.0 { last_z + rise } else { last_z + rise / n };
        }
        let out = z;
        if i > 0 {
            if up != 0.0 {
                if out > last_out {
                    let dz = out - env.at(sa);
                    if dz >= 0.0 {
                        frac = (dz / up).abs();
                    }
                }
            } else {
                frac = 1.0;
            }
            if out < last_out && down != 0.0 {
                let dz = out - (env.at(ea) + lift);
                if dz >= 0.0 {
                    frac = (dz / down).abs();
                }
            }
        }
        if i == steps && frac != 0.0 {
            frac = 0.0;
        }
        last_z = z;
        last_out = out;
        let y = sy + dy * i as f64 / nf + by * frac;
        let x = sx + dx * i as f64 / nf + bx * frac;
        let p = from_turned(x, y, out, a);
        let b = sv + (ev - sv) * k;
        let ar = rad(modp(a, 360.0));
        let v = [b.sin(), ar.sin() * b.cos(), ar.cos() * b.cos()];
        pts.push(Station {
            position_mm: p,
            tool: v,
            turn_degrees: a,
            turned_yz_mm: [y, out],
            stock_height_mm: env.at(a),
            distance_mm: 0.,
        });
    }
    let last = pts.last_mut().unwrap();
    let (lp, lv, [ly, lz]) = (last.position_mm, last.tool, last.turned_yz_mm);
    let miss = (to.p[0] - lp[0]).powi(2) + (to.y - ly).powi(2) > 0.01f64.powi(2)
        || (to.z - lz).abs() > 0.2
        || angle_between(lv, to.v) > 1.0;
    if miss {
        pts.push(Station {
            position_mm: to.p,
            tool: to.v,
            turn_degrees: ea,
            turned_yz_mm: [to.y, to.z],
            stock_height_mm: env.at(ea),
            distance_mm: 0.,
        });
    } else {
        last.position_mm = to.p;
        last.turned_yz_mm = [to.y, to.z];
    }
    // TL377. There is no extra length from the input point to the first construction station.
    let start_gap_mm = dist(from.p, pts[0].position_mm);
    let mut distance_mm = 0.;
    for i in 1..pts.len() {
        distance_mm += dist(pts[i - 1].position_mm, pts[i].position_mm);
        pts[i].distance_mm = distance_mm;
    }
    Route {
        from_mm: from.p,
        to_mm: to.p,
        to_sample,
        from_turn_degrees: sa,
        to_turn_degrees: to.a,
        raw_turn_degrees: to.a - sa,
        turn_degrees: da,
        half_turn_margin_degrees: ((to.a - sa).abs() - 180.).abs(),
        intervals: steps as usize,
        peak_turn_degrees,
        peak_height_mm,
        extra_height_mm: lift,
        start_gap_mm,
        added_target: miss,
        distance_mm,
        stations: pts,
    }
}

/// TU486. Check the construction against the distance request
/// independently of the spelling of the setup row.
#[derive(Default, Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct Totals {
    pub starts: usize,
    pub routes: usize,
    pub stations: usize,
    pub sample_targets: usize,
    pub added_targets: usize,
    pub first_station_shifted: usize,
    pub near_half_turns: usize,
    pub exact_half_turns: usize,
    pub wrapped: usize,
    pub forced_half_turn: usize,
    pub forced_side: usize,
}
impl Totals {
    pub fn add(&mut self, r: Self) {
        self.starts += r.starts;
        self.routes += r.routes;
        self.stations += r.stations;
        self.sample_targets += r.sample_targets;
        self.added_targets += r.added_targets;
        self.first_station_shifted += r.first_station_shifted;
        self.near_half_turns += r.near_half_turns;
        self.exact_half_turns += r.exact_half_turns;
        self.wrapped += r.wrapped;
        self.forced_half_turn += r.forced_half_turn;
        self.forced_side += r.forced_side;
    }
}
impl Travel {
    pub(crate) fn check(
        &self,
        number: usize,
        requested: bool,
        down: bool,
        mm: f64,
        low: f64,
        stations_released: bool,
    ) -> Result<Totals, String> {
        let mut totals = Totals::default();
        let l = &self.lift;
        if l.head_down != down || (l.request == 10) != requested || down && !requested {
            return Err("Check the requested and final lift.".into());
        }
        for d in l.tests.iter().flatten() {
            if !(0.0..=180.).contains(&d.turn_degrees)
                || !d.delta_y_mm.is_finite()
                || d.delta_y_mm < 0.
                || d.side_mm != rad(d.turn_degrees).sin() * d.delta_y_mm
                || d.exceeds_side_limit != (!l.round_stock && round_to(d.turn_degrees, 3) > 1. && d.side_mm > 5.)
            {
                return Err("Check the sideways distance in the lift decision.".into());
            }
        }
        match l.rule {
            Rule::LiftRequested if !requested && l.tests == [None, None] => {}
            Rule::FirstCut if number == 1 && down && l.tests == [None, None] => {}
            Rule::DownAccepted
                if number > 1
                    && down
                    && l.tests.iter().all(|t| t.is_some_and(|d| !d.half_turn && !d.exceeds_side_limit)) => {}
            Rule::HalfTurn if number > 1 && requested && !down && l.tests.iter().flatten().any(|d| d.half_turn) => {
                totals.forced_half_turn = 1;
            }
            Rule::SideTravel
                if number > 1
                    && requested
                    && !down
                    && !l.round_stock
                    && l.tests.iter().flatten().any(|d| d.exceeds_side_limit) =>
            {
                totals.forced_side = 1;
            }
            _ => return Err("Check the lift decision and its turn tests.".into()),
        }
        if number == 1 && self.route.is_none() && mm == -999. {
            totals.starts = 1;
            return Ok(totals);
        }
        let Some(p) = self.route.as_ref().filter(|_| number > 1) else {
            return Err("Check the first approach and subsequent travel.".into());
        };
        let turn = p.to_turn_degrees - p.from_turn_degrees;
        let count = p.intervals + 1 + usize::from(p.added_target);
        if !mm.is_finite()
            || mm < 0.
            || mm != p.distance_mm
            || p.from_mm[0].min(p.to_mm[0]) != low
            || p.raw_turn_degrees != turn
            || !p.start_gap_mm.is_finite()
            || p.start_gap_mm < 0.
            || !p.peak_turn_degrees.is_finite()
            || !p.peak_height_mm.is_finite()
            || !p.extra_height_mm.is_finite()
            || p.extra_height_mm < 0.
            || p.turn_degrees.abs() > 180.
            || (if turn.abs() > 180. { turn - 360. * turn.signum() } else { turn }) != p.turn_degrees
            || p.intervals != ((p.turn_degrees.abs() / 10.).ceil() as usize).max(6)
            || p.half_turn_margin_degrees != (turn.abs() - 180.).abs()
        {
            return Err("Check the length, X range and signed travel turn.".into());
        }
        // With summary detail the stations are released after this first
        // check. A second read of saved text can still check the inputs.
        if p.stations.is_empty() && !stations_released {
            return Err("Missing the construction points for the approach.".into());
        }
        if !p.stations.is_empty() {
            let a = &p.stations[0];
            let b = p.stations.last().unwrap();
            if p.stations.len() != count
                || a.distance_mm != 0.
                || dist(a.position_mm, p.from_mm) != p.start_gap_mm
                || b.position_mm != p.to_mm
                || b.distance_mm != mm
                || (b.turn_degrees - (p.from_turn_degrees + p.turn_degrees)).abs() > 1e-9
            {
                return Err("Check travel stations and the final destination.".into());
            }
            let mut previous = a;
            let mut lengths = 0.;
            for (i, q) in p.stations.iter().enumerate() {
                let progress = i.min(p.intervals) as f64 / p.intervals as f64;
                lengths += dist(previous.position_mm, q.position_mm);
                if !lengths.is_finite()
                    || lengths != q.distance_mm
                    || q.tool.iter().chain(&q.turned_yz_mm).any(|v| !v.is_finite())
                    || (q.tool.iter().map(|v| v * v).sum::<f64>() - 1.).abs() > 0.001 && i <= p.intervals
                    || !q.stock_height_mm.is_finite()
                    || !q.turn_degrees.is_finite()
                    || (q.turn_degrees - p.from_turn_degrees - p.turn_degrees * progress).abs() > 1e-9
                {
                    return Err(format!("Check travel station {} and its distance.", i + 1));
                }
                previous = q;
            }
        }
        totals.routes = 1;
        totals.stations = count;
        totals.sample_targets = usize::from(p.to_sample);
        totals.added_targets = usize::from(p.added_target);
        totals.first_station_shifted = usize::from(p.start_gap_mm > 0.0001);
        totals.near_half_turns = usize::from(p.near_half_turn());
        totals.exact_half_turns = usize::from(p.half_turn_margin_degrees == 0.);
        totals.wrapped = usize::from(p.turn_degrees != p.raw_turn_degrees);
        Ok(totals)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubecam::CamPoint;
    fn point(x: f64, y: f64, z: f64, a: f64) -> Pt {
        let mut p = Pt::from_cam(&CamPoint::default());
        p.p = from_turned(x, y, z, a);
        p.v = [0., rad(a).sin(), rad(a).cos()];
        p.n = p.v;
        p.a = a;
        p.y = y;
        p.z = z;
        p
    }
    fn stock() -> Envelope {
        let w: Vec<_> = (0..360)
            .map(|i| {
                let (s, c) = rad(i as f64).sin_cos();
                20. * s.abs() + 12. * c.abs()
            })
            .collect();
        Envelope::new(&w).unwrap()
    }
    #[test]
    fn lifting_tests_both_turns_and_the_strict_side_limit() {
        let mut start = point(5., 0., 12., 0.);
        let mut end = point(20., 0., 5., 90.);
        start.p[1] = 0.;
        end.p[1] = 5.;
        let decide = |stock, end: &Pt| Decision::determine(10, stock, Some(&start), end);
        assert_eq!(decide(Kind::Angle, &end).rule, Rule::DownAccepted);
        end.p[1] += 0.0000001;
        let a = decide(Kind::Channel, &end);
        assert_eq!(a.rule, Rule::SideTravel);
        assert!(!a.head_down);
        assert!(a.tests[1].is_none());
        assert_eq!(decide(Kind::Round, &end).rule, Rule::DownAccepted);
        end.v = start.v;
        assert_eq!(decide(Kind::Channel, &end).tests[1].unwrap().basis, "Prepared turn");
        end.p[1] = 400.;
        end.a = 1.00049;
        assert_eq!(decide(Kind::Angle, &end).rule, Rule::DownAccepted);
        end.a = 1.00051;
        assert_eq!(decide(Kind::Angle, &end).rule, Rule::SideTravel);
        end.a = 180.00049;
        assert_eq!(decide(Kind::Round, &end).rule, Rule::HalfTurn);
        end.a = 180.00051;
        assert_eq!(decide(Kind::Round, &end).rule, Rule::DownAccepted);
        assert_eq!(Decision::determine(10, Kind::Round, None, &end).rule, Rule::FirstCut);
        assert_eq!(Decision::determine(20, Kind::Round, None, &end).rule, Rule::LiftRequested);
    }
    #[test]
    fn exact_half_turns_keep_their_sign_and_nearby_turns_take_the_short_side() {
        let env = stock();
        for (a, b, s, n) in [
            (0., 180., 1., 18),
            (180., 0., -1., 18),
            (0., 180. + 1e-10, -1., 18),
            (180. + 1e-10, 0., 1., 18),
            (0., 180. - 1e-10, 1., 18),
            (180. - 1e-10, 0., -1., 18),
            (350., 10., 1., 6),
            (10., 350., -1., 6),
            (0., 60., 1., 6),
            (0., 60. + 1e-10, 1., 7),
        ] {
            let from = point(2., 0., 12., a);
            let to = point(20., 3., 12., b);
            let p = calculate(&from, &to, &env, false);
            assert_eq!(p.turn_degrees.signum(), s);
            assert_eq!(p.intervals, n);
            assert_eq!(p.near_half_turn(), n == 18);
            let expected = p.distance_mm;
            let travel = Travel { lift: Decision::determine(20, Kind::Channel, Some(&from), &to), route: Some(p) };
            let t = travel.check(2, false, false, expected, 2., false).unwrap();
            assert_eq!(t.routes, 1);
            assert_eq!(t.exact_half_turns, usize::from((a - b).abs() == 180.));
        }
    }
    #[test]
    fn travel_starts_at_the_first_station_and_retains_a_low_sample_target() {
        let env = stock();
        let from = point(2., 0., 12., 0.);
        let to = point(22., 0., 17., 90.);
        let p = calculate(&from, &to, &env, true);
        assert!(p.start_gap_mm > 0.1 && p.added_target && p.to_sample);
        assert_eq!(p.stations.len(), 11);
        assert_eq!(p.stations.last().unwrap().position_mm, to.p);
        let expected = p.stations.windows(2).map(|w| dist(w[0].position_mm, w[1].position_mm)).sum();
        let mut t = Travel { lift: Decision::determine(10, Kind::CSection, Some(&from), &to), route: Some(p) };
        let check = |t: &Travel, pruned| t.check(2, true, false, expected, 2., pruned);
        let totals = check(&t, false).unwrap();
        assert_eq!((totals.added_targets, totals.sample_targets, totals.first_station_shifted), (1, 1, 1));
        assert!(t.check(2, true, false, expected + 0.01, 2., false).is_err());
        assert!(t.check(2, true, true, expected, 2., false).is_err());
        t.route.as_mut().unwrap().stations[2].distance_mm += 0.01;
        assert!(check(&t, false).is_err());
        t.route.as_mut().unwrap().stations.clear();
        assert!(check(&t, false).is_err());
        assert_eq!(check(&t, true).unwrap(), totals);
    }
    #[test]
    fn the_first_approach_has_no_route_and_stationary_travel_has_zero_length() {
        let env = stock();
        let p = point(0., 0., 12., 0.);
        let t = Travel { lift: Decision::determine(10, Kind::Angle, None, &p), route: None };
        assert_eq!(t.check(1, true, true, -999., 0., false).unwrap().starts, 1);
        assert!(t.check(2, true, true, -999., 0., false).is_err());
        assert!(t.check(1, true, true, 0., 0., false).is_err());
        let route = calculate(&p, &p, &env, false);
        assert_eq!(route.intervals, 6);
        assert!(route.distance_mm < 1e-9);
        assert!(!route.added_target);
    }
}
