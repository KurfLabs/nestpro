//! TL351–354, TU414–420. Follow prepared positions into the actual
//! printed text. This is a readback, not a controller simulation.
use super::{Geo, Pt, Writer, face, num3, round_to, trace};
use serde::Serialize;
mod check;
mod decode;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Event {
    Start,
    EntryEnd,
    Move,
    Finish,
    Outside,
}

impl Event {
    fn name(self) -> &'static str {
        match self {
            Self::Start => "Initial entry",
            Self::EntryEnd => "Entry boundary",
            Self::Move => "Move",
            Self::Finish => "Extension boundary",
            Self::Outside => "Outside exit",
        }
    }
}

/// Only record where the writer was. The verifier reconstructs the
/// sequence and the numeric expectations separately.
#[derive(Clone, Copy, Debug)]
pub(super) struct Source {
    event: Event,
    at: [usize; 2],
    lines: [usize; 2],
}
impl Writer<'_> {
    pub(super) fn position(&mut self, text: &str, event: Event, at: [usize; 2]) {
        let first = self.lines.len() + 1;
        self.out(text);
        if let Some(sources) = &mut self.motion_sources {
            sources.push(Source { event, at, lines: [first, self.lines.len()] });
        }
    }
}

/// TU423. A conditional cycle and an unconditional position can share
/// one contact. Preserve the condition on its own line. Values here
/// are the prepared values checked against the target precision.
#[derive(Debug, Serialize)]
pub struct Command {
    pub line: usize,
    pub name: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    pub position_mm: [f64; 3],
    pub tool: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_mm: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct Span {
    pub name: &'static str,
    pub program_lines: [usize; 2],
    pub conditional: bool,
    pub cycles: usize,
    pub commands: Vec<Command>,
}

#[derive(Debug, Default, Serialize)]
pub struct Link {
    pub status: &'static str,
    /// The earlier written point in this cut, counted from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spans: Vec<Span>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Stats {
    pub cuts: usize,
    pub verified: usize,
    pub points: usize,
    pub references: usize,
    pub skipped: usize,
    pub outside: usize,
    pub moves: usize,
    pub full: usize,
    pub modal: usize,
    pub guarded: usize,
    pub rounded_away: usize,
    pub cycles: usize,
    pub entry: usize,
    pub lead_out: usize,
    pub extension: usize,
    pub outside_exit: usize,
    pub tabs: usize,
    pub fields: usize,
}

impl Stats {
    pub fn add(&mut self, b: Self) {
        self.cuts += b.cuts;
        self.verified += b.verified;
        self.points += b.points;
        self.references += b.references;
        self.skipped += b.skipped;
        self.outside += b.outside;
        self.moves += b.moves;
        self.full += b.full;
        self.modal += b.modal;
        self.guarded += b.guarded;
        self.rounded_away += b.rounded_away;
        self.cycles += b.cycles;
        self.entry += b.entry;
        self.lead_out += b.lead_out;
        self.extension += b.extension;
        self.outside_exit += b.outside_exit;
        self.tabs += b.tabs;
        self.fields += b.fields;
    }
    pub fn complete(self) -> bool {
        self.cuts != 0
            && self.cuts == self.verified
            && self.points > 0
            && self.rounded_away == 0
            && self.references + self.skipped + self.outside + self.moves == self.points
            && self.moves == self.full + self.modal
            && self.guarded <= self.moves
            && self.cycles == self.entry + self.lead_out + self.extension + self.outside_exit + self.tabs
            && self.entry >= self.cuts
            && self.extension + self.outside_exit >= self.cuts
    }
    pub fn summary(self) -> String {
        format!(
            "{}/{} cuts · {} moves ({} conditional) · {} cycles · {} nearby points skipped",
            self.verified, self.cuts, self.moves, self.guarded, self.cycles, self.skipped
        )
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Review {
    pub totals: Stats,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
}

pub(super) fn review(w: &Writer<'_>, g: &Geo, sample: Option<&Pt>, cut: &mut trace::Cut) {
    let mut report = Review::default();
    report.totals.cuts = 1;
    report.totals.points = cut.points;
    if let Err(reason) = check::run(w, g, sample, cut, &mut report.totals) {
        report.issue = Some(format!("Cut {}. {reason}", cut.number));
    } else {
        report.totals.verified = 1;
        if !report.totals.complete() {
            report.totals.verified = 0;
            report.issue = Some(format!("Cut {}. Some positions or cycles have no matching line.", cut.number));
        }
    }
    cut.motion = report;
}

pub fn totals(path: &[trace::Cut]) -> (Stats, Option<String>) {
    let mut t = Stats::default();
    let mut issue = None;
    for c in path {
        t.add(c.motion.totals);
        if issue.is_none() {
            issue = c.motion.issue.clone();
        }
    }
    (t, issue)
}
/// TU420. A study of a bar can contain several distinct main programs
/// and one common trim. Reused trim programs have no second trace.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Programs {
    pub main: Stats,
    pub trim: Stats,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
}

impl Programs {
    pub fn inspect<'a>(
        mains: impl IntoIterator<Item = (&'a [trace::Cut], usize)>,
        trim: &[trace::Cut],
        separate: bool,
    ) -> Self {
        let mut out = Self::default();
        for (index, (main, n)) in mains.into_iter().enumerate() {
            let (counts, problem) = totals(main);
            out.main.add(counts);
            if out.issue.is_none() && (problem.is_some() || !counts.complete() || n != main.len() || counts.cuts != n) {
                let reason = problem.as_deref().unwrap_or("A cut or its position records are missing.");
                out.issue = Some(format!("Main program {}. {reason}", index + 1));
            }
        }
        let (counts, problem) = totals(trim);
        out.trim = counts;
        if out.issue.is_none()
            && (problem.is_some()
                || trim.len() != usize::from(separate)
                || counts.cuts != trim.len()
                || separate && !counts.complete())
        {
            let reason = problem
                .as_deref()
                .unwrap_or("Check whether this part has a separate trim and review its position records.");
            out.issue = Some(format!("Stock trim. {reason}"));
        }
        if out.issue.is_none() && out.main.cuts == 0 {
            out.issue = Some("No main program to check.".into());
        }
        out
    }

    pub fn complete(&self) -> bool {
        self.issue.is_none() && self.main.complete() && (self.trim == Stats::default() || self.trim.complete())
    }
    pub fn require(&self) -> Result<(), String> {
        if self.complete() {
            return Ok(());
        }
        let reason = self.issue.as_deref().unwrap_or("A cut or its position records are missing.");
        Err(format!("Check the printed moves. {reason} Run without move_check and request paths to inspect the lines."))
    }
}
