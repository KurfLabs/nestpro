//! TL84–91, TL361–366. Values computed from the prepared contour,
//! stock, previous cut and target before formatting the program.
use super::{Envelope, Kind, Part, Section, Settings, Trim, face, jump, round_int};
use crate::lt8::{num, num3};

#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub flats: [bool; 4],
    pub drawn_exit: Option<f64>,
    pub pierce: Option<i64>,
    pub head: [f64; 2],
    pub angles: Option<[f64; 2]>,
    pub rest: Option<f64>,
    pub head_down: bool,
    pub approach_mm: f64,
    pub travel: Option<Box<jump::Travel>>,
    pub approach_low_mm: f64,
    pub entry_deg: f64,
    pub lead: u8,
    pub kerf_side: u8,
    pub slow: bool,
    pub turn_deg: f64,
    pub scrap: Option<[bool; 3]>,
    pub after: Option<String>,
    pub measure: [f64; 4],
    pub modes: Option<[f64; 5]>,
    pub follow: Option<[bool; 6]>,
}

impl Part {
    pub(super) fn declarations(
        &self,
        i: usize,
        set: &Settings,
        sec: &Section,
        env: &Envelope,
        rest: Option<f64>,
        measure: [f64; 4],
    ) -> Plan {
        let c = &self.cuts[i];
        let (lo, hi) = c.head_range(set.head_len);
        let angles = (c.sr_max > set.tilt_tol || c.a_span > set.tilt_tol).then_some([c.sr_max, c.a_span]);

        // TL87, TL148, TL362. Distance is measured by the same jump
        // calculation whether or not the low move was retained.
        let to = c.sampling.first().unwrap_or(c.start());
        let from = &self.rapid_from[i];
        let route = (i > 0).then(|| jump::calculate(from, to, env, !c.sampling.is_empty()));
        let approach_mm = route.as_ref().map_or(-999., |r| r.distance_mm);
        let enabled = |k| set.geo_opt_enabled(k) && c.opt_on(k);
        let pierce = (set.geo_opt_enabled(55) && c.has_opt(55) && round_int(c.opt(55)) != 1.)
            .then(|| round_int(c.opt(55)) as i64);

        // TL88, TL143. Map the effective side after all suppressions.
        let lead = if c.faces[0].kind == face::LEAD_OUTSIDE {
            2
        } else if c.marked() {
            1
        } else {
            0
        };
        let kerf_side = if c.marked()
            || self.cut_kerf_forced_off
            || !set.geo_opt_enabled(10)
            || round_int(c.opt(15)) == 1.
            || !set.trc_on
        {
            0
        } else {
            match round_int(c.opt(10)) as i64 {
                2 => 1,
                1 => 2,
                _ => 0,
            }
        };
        let turn_deg = c.faces.get(c.first_cut).map(|f| f.start.tilt).unwrap_or(0.) - c.start().tilt;
        let unload = c.crop(set);
        let scrap = (c.detaches() || c.trim != Trim::None || (unload && i + 1 != self.cuts.len())).then_some([
            c.detaches(),
            c.trim != Trim::None,
            unload,
        ]);
        let after =
            enabled(53).then(|| c.options.iter().find(|(k, _)| *k == 54).map(|(_, v)| v.clone()).unwrap_or_default());

        // TL365. The two face numbers alone do not activate this row.
        let mode = |k| if set.geo_opt_enabled(k) && c.has_opt(k) { round_int(c.opt(k)) } else { 1. };
        let (precision, centre, twist) = (mode(36), mode(37), mode(39));
        let modes = (precision != 1. || centre != 1. || twist != 1.).then_some([
            precision,
            twist,
            c.opt(40),
            centre,
            c.opt(38),
        ]);
        Plan {
            flats: if sec.kind == Kind::Round { [true, false, false, false] } else { c.flat },
            drawn_exit: (c.drawn_exit > 0.).then_some(c.drawn_exit),
            pierce,
            head: [lo, hi],
            angles,
            rest,
            head_down: self.travel[i].head_down,
            travel: Some(Box::new(jump::Travel { lift: self.travel[i], route })),
            approach_mm,
            approach_low_mm: from.p[0].min(to.p[0]),
            entry_deg: c.start().tilt,
            lead,
            kerf_side,
            slow: enabled(4),
            turn_deg,
            scrap,
            after,
            measure,
            modes,
            follow: enabled(30).then(|| [30, 32, 34, 30, 31, 33].map(enabled)),
        }
    }
}

impl Plan {
    pub(super) fn lines(&self) -> Vec<String> {
        let mask: String = self.flats.iter().rev().map(|&b| if b { '1' } else { '0' }).collect();
        let mut out = vec![format!("pSetNum(GEO_FACES_BITMASK,'B{mask}')")];
        if let Some(x) = self.drawn_exit {
            out.push(format!("pSetNum(GEO_EXT,{})", num3(x)));
        }
        if let Some(p) = self.pierce {
            out.push(format!("pSetNum(OPT_PIERCE_TYPE,{p})"));
        }
        let [lo, hi] = self.head.map(num3);
        out.push(format!("pSetNums(GEO_MCS_X_RNG,2,{lo},{hi})"));
        if let Some([a, b]) = self.angles {
            out.push(format!("pSetNums(GEO_ANGLES,2,{},{})", num3(a), num3(b)));
        }
        if let Some(x) = self.rest {
            out.push(format!("pSetNums(OPT_X1_POS,1,{})", num3(x)));
        }
        out.push(format!(
            "pSetNums(OPT_APP_PROP,4,{},{},{},{})",
            self.head_down as u8,
            num(round_int(self.approach_mm), 0),
            num(round_int(self.approach_low_mm), 0),
            num3(self.entry_deg)
        ));
        out.push(format!(
            "pSetNums(OPT_TECH,4,{},{},{},{})",
            self.lead,
            self.kerf_side,
            self.slow as u8,
            num(self.turn_deg, 0)
        ));
        if let Some([a, b, c]) = self.scrap {
            out.push(format!("pSetNums(GEO_SCRAP,3,{},{},{})", a as u8, b as u8, c as u8));
        }
        if let Some(name) = &self.after {
            out.push(format!("pSetStr(OPT_USER_PROG_NAME,\"{name}\")"));
        }
        let [a, b, c, d] = self.measure.map(num3);
        out.push(format!("pSetNums(OPT_MEAS_POS,4,{a},{b},{c},{d})"));
        if let Some(m) = self.modes {
            let [a, b, c, d, e] = m.map(|v| num(v, 0));
            out.push(format!("pSetNums(OPT_MEAS_MODE,5,{a},{b},{c},{d},{e})"));
        }
        if let Some(f) = self.follow {
            let [a, b, c, d, e, g] = f.map(u8::from);
            out.push(format!("pSetNums(OPT_FW,6,{a},{b},{c},{d},{e},{g})"));
        }
        out
    }
}
