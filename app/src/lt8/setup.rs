//! TU458–467. Read back the actual cut setup and the start of its
//! cutting block. Keep qualifying existing text separate from comparing
//! the complete program with the saved independent original.
use super::trace::{Cut, Level};
use crate::lt8calc::declarations::Plan;
use serde::Serialize;
mod read;
#[cfg(test)]
mod tests;

#[derive(Debug, Default, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Stats {
    pub cuts: usize,
    pub verified: usize,
    pub rows: usize,
    pub fields: usize,
    pub markings: usize,
    pub gains: usize,
    pub drawn_exits: usize,
    pub pierce: usize,
    pub angles: usize,
    pub rest_requests: usize,
    pub rest_history: usize,
    pub travel: crate::lt8calc::jump::Totals,
    pub head_down: usize,
    pub kerf: usize,
    pub waste: usize,
    pub user_calls: usize,
    pub measurement_modes: usize,
    pub following: usize,
}

impl Stats {
    pub fn add(&mut self, t: Self) {
        self.cuts += t.cuts;
        self.verified += t.verified;
        self.rows += t.rows;
        self.fields += t.fields;
        self.markings += t.markings;
        self.gains += t.gains;
        self.drawn_exits += t.drawn_exits;
        self.pierce += t.pierce;
        self.angles += t.angles;
        self.rest_requests += t.rest_requests;
        self.rest_history += t.rest_history;
        self.travel.add(t.travel);
        self.head_down += t.head_down;
        self.kerf += t.kerf;
        self.waste += t.waste;
        self.user_calls += t.user_calls;
        self.measurement_modes += t.measurement_modes;
        self.following += t.following;
    }
    pub fn complete(self) -> bool {
        // TU462. Six mandatory rows including the cut start. The mask
        // and a quoted name each count as one field. Comments add none.
        let one = self.gains + self.drawn_exits + self.pierce + self.rest_requests + self.user_calls;
        self.cuts > 0
            && self.verified == self.cuts
            && self.travel.starts + self.travel.routes == self.cuts
            && self.rows == self.cuts * 6 + one + self.angles + self.waste + self.measurement_modes + self.following
            && self.fields
                == self.cuts * 18
                    + one
                    + 2 * self.angles
                    + 3 * self.waste
                    + 5 * self.measurement_modes
                    + 6 * self.following
    }
    pub fn summary(self) -> String {
        format!(
            "{}/{} cuts · {} setup rows · {} fields · {} rest requests",
            self.verified, self.cuts, self.rows, self.fields, self.rest_requests
        )
    }
}

/// TU463. The value before printing and the actual text of the field.
/// A mask and a name have no numerical quantity.
#[derive(Debug, Serialize)]
pub struct Field {
    pub label: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calculated: Option<f64>,
    pub printed: String,
}
#[derive(Debug, Serialize)]
pub struct Row {
    pub line: usize,
    pub label: &'static str,
    pub command: &'static str,
    pub fields: Vec<Field>,
}
#[derive(Debug)]
struct Input {
    plan: Plan,
    start_gain: Option<f64>,
    marked: bool,
    decimals: i32,
}
#[derive(Debug, Default, Serialize)]
pub struct Review {
    #[serde(skip)]
    source: Option<Box<Input>>,
    #[serde(skip)]
    stations_released: bool,
    pub totals: Stats,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Row>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub travel: Option<Box<crate::lt8calc::jump::Travel>>,
}

impl Review {
    pub(super) fn prepare(plan: &mut Plan, start_gain: Option<f64>, marked: bool, decimals: i32) -> Self {
        let travel = plan.travel.take();
        Self {
            travel,
            source: Some(Box::new(Input { plan: plan.clone(), start_gain, marked, decimals })),
            ..Self::default()
        }
    }

    pub(crate) fn omit_detail(&mut self) {
        self.rows = Vec::new();
        self.stations_released = self.totals.complete();
        if let Some(p) = self.travel.as_mut().and_then(|t| t.route.as_mut()) {
            p.stations = Vec::new();
        }
    }
}

fn inspect(cut: &Cut, text: &[&str], number: usize, detail: bool) -> Review {
    let mut out = Review::default();
    out.totals.cuts = 1;
    match read::cut(cut, text, number, detail, &mut out) {
        Ok(()) => {
            out.totals.verified = 1;
            if !out.totals.complete() {
                out.totals.verified = 0;
                out.issue = Some(format!("Cut {number}. Check the setup row and field counts."));
            }
        }
        Err(reason) => out.issue = Some(format!("Cut {number}. {reason}")),
    }
    out
}

/// TU464. Run only on the finished text. Avoid a fresh copy of the
/// text per cut. Check the regions before and after the cut list too.
pub(super) fn finish(program: &str, cuts: &mut [Cut], level: Level) {
    if cuts.is_empty() {
        return;
    }
    let text: Vec<_> = program.lines().collect();
    let borders = read::ranges(cuts, &text).err();
    for (i, c) in cuts.iter_mut().enumerate() {
        let mut result = inspect(c, &text, i + 1, level == Level::Points);
        if i == 0
            && let Some(e) = &borders
        {
            result.issue = Some(e.clone());
            result.totals.verified = 0;
        }
        result.source = c.setup.source.take();
        result.travel = c.setup.travel.take();
        if level != Level::Points {
            result.omit_detail();
        }
        c.setup = result;
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Programs {
    pub main: Stats,
    pub trim: Stats,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
}

impl Programs {
    pub fn generated<'a>(programs: impl IntoIterator<Item = (&'a [Cut], usize)>, trim: &[Cut], separate: bool) -> Self {
        let mut result = Self::default();
        for (n, (path, count)) in programs.into_iter().enumerate() {
            result.add(path, count, None, &format!("Main program {}", n + 1), false);
        }
        if separate || !trim.is_empty() {
            result.add(trim, usize::from(separate), None, "Stock trim", true);
        }
        result
    }
    /// TU465. Parse both actual stored outputs independently of the
    /// successful generation. A reused main has one set of cut numbers.
    pub fn saved_main(main: &[Cut], count: usize, original: Option<&str>) -> Self {
        let mut result = Self::default();
        result.add(main, count, Some(original.unwrap_or("")), "Saved main", false);
        result
    }
    pub fn saved_trim(&mut self, trim: &[Cut], separate: bool, stock: Option<&str>, main: &str) {
        if separate {
            self.add(trim, 1, Some(stock.unwrap_or("")), "Saved stock trim", true);
        } else if stock != Some(main) || !trim.is_empty() {
            self.issue.get_or_insert_with(|| "Check both copies of the shared trim program.".into());
        }
    }
    fn add(&mut self, path: &[Cut], count: usize, original: Option<&str>, name: &str, is_trim: bool) {
        let stats = if is_trim { &mut self.trim } else { &mut self.main };
        let mut issue = None;
        if path.len() != count || count == 0 {
            issue = Some("Check the number of cuts.".into());
        }
        let text = original.map(|s| s.lines().collect::<Vec<_>>());
        if let Some(t) = &text
            && let Err(e) = read::ranges(path, t)
        {
            issue.get_or_insert(e);
        }
        for (i, c) in path.iter().enumerate() {
            let fresh;
            let report = match &text {
                Some(t) => {
                    fresh = inspect(c, t, i + 1, false);
                    &fresh
                }
                None => &c.setup,
            };
            stats.add(report.totals);
            if issue.is_none()
                && (c.number != i + 1 || report.issue.is_some() || report.totals.cuts != 1 || !report.totals.complete())
            {
                issue = Some(report.issue.clone().unwrap_or_else(|| format!("Check the setup for cut {}.", i + 1)));
            }
        }
        if let Some(why) = issue {
            self.issue.get_or_insert_with(|| format!("{name}. {why}"));
        }
    }
    pub fn complete(&self) -> bool {
        self.issue.is_none() && self.main.complete() && (self.trim == Stats::default() || self.trim.complete())
    }
    pub fn require(&self) -> Result<(), String> {
        if self.complete() {
            return Ok(());
        }
        let why = self.issue.as_deref().unwrap_or("No complete setup is available.");
        Err(format!("Check the printed cut settings. {why} Omit setup_check and use paths=true to inspect each setup."))
    }
}
