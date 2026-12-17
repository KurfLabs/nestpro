//! TL106, TL107, TL188. Track the distance to a tab separately from
//! both the lead-out at the end of a cut and the path back to a restart.
use super::{Face, Geo, Pt, Writer, angle_deg, dist, face, num};

#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Tab {
    pub optional: bool,
    pub at_end: bool,
}

impl Tab {
    pub fn point(self) -> &'static str {
        if self.optional { "bDoMjOpt" } else { "bDoMjStd" }
    }
    pub fn lead(self) -> &'static str {
        if self.optional { "bDoMiOpt" } else { "bDoMiStd" }
    }
}

impl Face {
    pub(super) fn joint_lead(&self) -> bool {
        matches!(self.kind, 5..=7)
    }
}

pub(super) fn prepare(g: &mut Geo) -> Result<(), String> {
    if !g.faces.iter().any(|f| f.kind == face::JOINT) {
        return Ok(());
    }
    if g.marked {
        return Err("Micro-joints cannot be applied to a marking path.".into());
    }
    // TL188. A joint window may start on the preceding cut. Never
    // include an appended link or the return to the lead in its length.
    let mut left = None;
    let mut next = Tab::default();
    let mut in_run = false;
    for (i, f) in g.faces.iter_mut().enumerate().rev() {
        if f.kind == face::JOINT {
            if !in_run {
                left = Some(0.0);
            }
            f.tab.at_end = i == g.last_cut;
            in_run = true;
        } else {
            f.tab = next;
            in_run = false;
        }
        next = f.tab;
        let mut after = None;
        for p in f.pts.iter_mut().rev() {
            if let (Some(d), Some((q, false))) = (&mut left, after) {
                *d += dist(p.p, q);
            }
            p.joint_end = if p.join { None } else { left };
            after = Some((p.p, p.join));
        }
    }
    for i in 1..g.faces.len() {
        if g.faces[i].joint_lead() {
            g.faces[i].tab = g.faces[i - 1].tab;
        }
    }
    Ok(())
}

impl Writer<'_> {
    pub(super) fn joint_start(&mut self, f: &Face) {
        if f.kind == face::JOINT && !self.in_joint {
            self.in_joint = true;
            let length = num(f.pts[0].joint_end.unwrap_or(0.0).max(0.0), self.st().nd);
            let opt = if f.tab.optional { ",1" } else { "" };
            self.out(&format!("pJntInit({length}{opt})"));
        }
    }

    pub(super) fn joint_finish(&mut self, g: &Geo, i: usize) {
        if !self.in_joint {
            return;
        }
        let f = &g.faces[i];
        let tilt = |p: &Pt| angle_deg(p.v, p.n);
        let delta = (tilt(g.start()) - tilt(&g.faces[g.first_cut].pts[0])).abs();
        let lead = num(f.pts[0].lead_end.max(0.0), self.st().nd);
        self.select_row(f.row);
        self.out(&format!("pJntTerm({},{lead},{})", self.n(delta), f.row));
        self.out("bDoLbl\"pLdiInit\"eDo");
        self.in_joint = false;
    }

    /// Return to the start of a restart lead with the laser off. This
    /// point is absolute even when the preceding point was modal.
    pub(super) fn joint_back(&mut self, f: &Face, q: &Pt, seg: f64, at: f64) -> String {
        let guard = f.tab.lead();
        let mut text = String::new();
        let (lo, hi) = (self.n(at - seg), self.n(at));
        if lo != hi {
            let cycle = self.cycle("pJntLd(", q, Some(&self.last), at, None, ")");
            text.push_str(&format!("{guard}((jLd>{lo})And(jLd<{hi}))iDo\"{cycle}\"eDo\r\n"));
        }
        self.flags[1] = false;
        format!("{text}{guard}(jLd>={hi})iDo\"{}\"eDo", self.full_point(q))
    }

    pub(super) fn joint_cycle(&mut self, f: &Face, q: &Pt, left: f64, seg: f64, mark: &mut bool) -> String {
        let (lo, hi) = (self.n(left), self.n(left + seg));
        let cond = if !self.flags[1] {
            *mark = true;
            self.flags[1] = true;
            format!("jLn>{lo}")
        } else if lo != hi {
            format!("(jLn>{lo})And(jLn<={hi})")
        } else {
            return String::new();
        };
        let call = self.cycle("pJntPt(", q, Some(&self.last), left, None, ")");
        format!("{}({cond})iDo\"{call}\"eDo\r\n", f.tab.point())
    }
}
