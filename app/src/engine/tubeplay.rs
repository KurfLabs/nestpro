//! TU423–429. A review of the prepared program, in contact order.
//! Conditional ranges and restart marks are visible choices. This
//! sequence makes no decision for a control and has no machine clock.
use super::{tube::V3, tubeprogram::MAX_POINTS};
use crate::lt8::trace::Cut;
use serde::Serialize;

pub const NOTE: &str = "Review events in prepared order. All conditions are shown. Distance sums printed move chords and excludes travel between cuts. Review speed is independent of machine time.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Main(usize),
    Trim,
}

impl Target {
    pub fn parse(s: &str, programs: usize) -> Result<Self, String> {
        let s = s.trim();
        if s.eq_ignore_ascii_case("trim") {
            return Ok(Self::Trim);
        }
        if s.eq_ignore_ascii_case("main") && programs == 1 {
            return Ok(Self::Main(1));
        }
        if let Ok(v) = s.parse::<usize>()
            && (1..=programs).contains(&v)
        {
            return Ok(Self::Main(v));
        }
        let main = if programs == 1 { "main".to_string() } else { format!("a program number from 1 to {programs}") };
        Err(format!("Choose playback=trim for the stock or {main} for a part."))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Arrival,
    Height,
    Face,
    On,
    Off,
    Release,
    Restart,
    Entry,
    LeadOut,
    Tab,
    TabEntry,
    Move,
    Extension,
    Outside,
}

impl Serialize for Kind {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.label())
    }
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Arrival => "Arrival",
            Self::Height => "Height sample",
            Self::Face => "Face start",
            Self::On => "Laser on request",
            Self::Off => "Laser off request",
            Self::Release => "Release face",
            Self::Restart => "Restart marker",
            Self::Entry => "Entry",
            Self::LeadOut => "Lead out",
            Self::Tab => "Tab",
            Self::TabEntry => "Tab entry",
            Self::Move => "Move",
            Self::Extension => "Extension",
            Self::Outside => "Outside exit",
        }
    }
    fn printed(name: &str) -> Result<Self, String> {
        [Self::Entry, Self::LeadOut, Self::Tab, Self::TabEntry, Self::Move, Self::Extension, Self::Outside]
            .into_iter()
            .find(|k| k.label() == name)
            .ok_or_else(|| format!("Check the unknown movement kind {name}."))
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Event {
    pub kind: Kind,
    /// One-based links into the original trace. For a height sample,
    /// the link points at the first contact it precedes.
    pub cut: usize,
    pub face: usize,
    pub point: usize,
    pub point_in_face: usize,
    pub position_mm: V3,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<V3>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_mm: Option<f64>,
    pub row: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program_lines: Option<[usize; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restart: Option<usize>,
    pub conditional: bool,
    pub cycles: usize,
    pub chord_mm: f64,
    pub cumulative_mm: f64,
}

#[derive(Default, Debug, Serialize)]
pub struct Counts {
    pub cuts: usize,
    pub faces: usize,
    pub samples: usize,
    pub on_requests: usize,
    pub off_requests: usize,
    pub releases: usize,
    pub restarts: usize,
    pub moves: usize,
    pub guarded_moves: usize,
    pub cycles: usize,
    pub chord_mm: f64,
}

#[derive(Debug, Serialize)]
pub struct Run {
    pub note: &'static str,
    /// None for the shared stock program.
    pub program: Option<usize>,
    pub trim: bool,
    pub totals: Counts,
    pub events: Vec<Event>,
}

impl Run {
    pub fn prepare(trace: &[Cut], target: Target) -> Result<Self, String> {
        if trace.is_empty() {
            return Err("No prepared path. Check the main or trim program first.".into());
        }
        let points = trace.iter().try_fold(0usize, |n, c| n.checked_add(c.points));
        if points.is_none_or(|n| n > MAX_POINTS) {
            return Err(format!("Review at most {MAX_POINTS} prepared points. Choose a smaller part program."));
        }
        let mut run = Self {
            note: NOTE,
            program: match target {
                Target::Main(n) => Some(n),
                Target::Trim => None,
            },
            trim: target == Target::Trim,
            totals: Counts::default(),
            events: Vec::new(),
        };
        for (i, cut) in trace.iter().enumerate() {
            if cut.number != i + 1 {
                return Err(format!("Check the numbering of cut {} in this path.", i + 1));
            }
            run.add_cut(cut).map_err(|e| format!("Cut {}. {e}", cut.number))?;
        }
        Ok(run)
    }

    fn add_cut(&mut self, c: &Cut) -> Result<(), String> {
        let stats = c.motion.totals;
        if !stats.complete() || c.motion.issue.is_some() || stats.points != c.points {
            return Err(c.motion.issue.clone().unwrap_or_else(|| "Check the printed movements first.".into()));
        }
        let restart = &c.restarts;
        if !restart.totals.complete() || restart.decisions.len() != restart.totals.contacts || restart.error.is_some() {
            return Err("Check the restart contacts and include path details.".into());
        }
        let mut prior = c.from_mm;
        let (mut number, mut prior_number) = (0, 1);
        let (mut moves, mut guards, mut cycles, mut marks) = (0, 0, 0, 0);
        let mut previous_line = 0;
        for (f, face) in c.faces.iter().enumerate() {
            if face.path.is_empty() || face.path.len() != face.point_count {
                return Err("Include the prepared points for every face.".into());
            }
            self.totals.faces += 1;
            for (j, q) in face.path.iter().enumerate() {
                number += 1;
                let link = q.output.as_ref().ok_or("A point has no movement record. Check the printed moves.")?;
                if (number > 1 && link.previous != Some(prior_number)) || (number == 1 && link.previous.is_some()) {
                    return Err(format!("Check the preceding printed point for position {number}."));
                }
                let at = Event {
                    cut: c.number,
                    face: f + 1,
                    point: number,
                    point_in_face: j + 1,
                    kind: Kind::Face,
                    position_mm: q.position_mm,
                    tool: Some(q.tool),
                    group: None,
                    path_mm: None,
                    row: face.assigned_row,
                    program_lines: None,
                    restart: None,
                    conditional: false,
                    cycles: 0,
                    chord_mm: 0.,
                    cumulative_mm: self.totals.chord_mm,
                };
                if number == 1 {
                    if let Some(sample) = c.height_sample_mm {
                        self.events.push(Event { kind: Kind::Height, position_mm: sample, tool: None, ..at });
                        self.totals.samples += 1;
                    }
                    self.events.push(Event { kind: Kind::Arrival, ..at });
                } else if j == 0 {
                    self.events.push(at);
                }
                if j == 0 && c.release_face == Some(f + 1) {
                    self.events.push(Event { kind: Kind::Release, ..at });
                    self.totals.releases += 1;
                }
                if q.laser_switch == 1 {
                    self.events.push(Event { kind: Kind::On, ..at });
                    self.totals.on_requests += 1;
                }
                // A contact can own a second range and a restart comment.
                // Merge those by printed line. Keep a comment as metadata.
                let mut commands =
                    link.spans.iter().flat_map(|span| span.commands.iter().map(move |cmd| (span, cmd))).peekable();
                loop {
                    let marker = restart.decisions.get(marks).filter(|d| d.point == number);
                    let mut event = at;
                    if let Some(d) = marker
                        && commands.peek().is_none_or(|(_, cmd)| d.line < cmd.line)
                    {
                        if d.at != [f + 1, j + 1] {
                            return Err(format!("Restart {} has a different contact.", d.number));
                        }
                        event.kind = Kind::Restart;
                        event.program_lines = Some([d.line, d.line]);
                        event.restart = Some(d.number);
                        event.row = d.row;
                        marks += 1;
                    } else if let Some((span, cmd)) = commands.next() {
                        event.kind = Kind::printed(cmd.name)?;
                        event.group = Some(span.name);
                        event.conditional = cmd.condition.is_some();
                        event.cycles = usize::from(event.kind != Kind::Move);
                        event.program_lines = Some([cmd.line, cmd.line]);
                        event.position_mm = cmd.position_mm;
                        event.tool = Some(cmd.tool);
                        event.row = cmd.row.unwrap_or(face.assigned_row);
                        event.path_mm = cmd.path_mm;
                        if !(span.program_lines[0]..=span.program_lines[1]).contains(&cmd.line) {
                            return Err(format!("Check the command range for position {number}."));
                        }
                        cycles += event.cycles;
                        if event.kind == Kind::Move {
                            event.chord_mm = (0..3).map(|k| (q.position_mm[k] - prior[k]).powi(2)).sum::<f64>().sqrt();
                            self.totals.chord_mm += event.chord_mm;
                            moves += 1;
                            guards += usize::from(event.conditional);
                            prior = q.position_mm;
                            prior_number = number;
                        }
                    } else {
                        break;
                    }
                    if let Some([a, b]) = event.program_lines {
                        if a <= previous_line || a < c.program_lines[0] || a > b || b > c.program_lines[1] {
                            return Err(format!("Check the printed line range at point {number}."));
                        }
                        previous_line = b;
                    }
                    event.cumulative_mm = self.totals.chord_mm;
                    self.events.push(event);
                }
                if q.laser_switch == 2 {
                    self.events.push(Event { kind: Kind::Off, cumulative_mm: self.totals.chord_mm, ..at });
                    self.totals.off_requests += 1;
                }
            }
        }
        if number != c.points
            || marks != restart.decisions.len()
            || (moves, guards, cycles) != (stats.moves, stats.guarded, stats.cycles)
            || !self.totals.chord_mm.is_finite()
        {
            return Err("Check the prepared contacts, restarts and printed totals.".into());
        }
        self.totals.cuts += 1;
        self.totals.moves += moves;
        self.totals.cycles += cycles;
        self.totals.guarded_moves += guards;
        self.totals.restarts += marks;
        Ok(())
    }
    /// Seek by prepared point. A suppressed point selects the preceding
    /// event in its own cut. The first contact includes arrival and sample.
    pub fn locate(&self, cut: usize, point: usize) -> usize {
        let at = self.events.partition_point(|e| (e.cut, e.point) < (cut, point));
        if self.events.get(at).is_some_and(|e| (e.cut, e.point) == (cut, point)) { at } else { at.saturating_sub(1) }
    }
}

impl Run {
    pub fn saved(p: &super::tubebench::Programs, choice: &str) -> Result<Self, String> {
        let target = Target::parse(choice, 1)?;
        let trace = if target == Target::Trim { p.stock_path() } else { &p.trace };
        Self::prepare(trace, target)
    }
    pub fn study(s: &super::tubelt8::Review, choice: &str) -> Result<Self, String> {
        let target = Target::parse(choice, s.programs.len())?;
        let trace = match target {
            Target::Main(i) => &s.programs[i - 1].trace,
            Target::Trim => &s.trim_trace,
        };
        Self::prepare(trace, target)
    }
    pub fn summary(&self) -> String {
        let t = &self.totals;
        format!(
            "{} review events across {} cuts, {} moves ({} conditional) and {} cycles. {}",
            self.events.len(),
            t.cuts,
            t.moves,
            t.guarded_moves,
            t.cycles,
            self.note
        )
    }
}

impl Event {
    pub fn condition<'a>(&self, q: &'a crate::lt8::trace::Point) -> Option<&'a str> {
        let [line, _] = self.program_lines?;
        q.output.as_ref()?.spans.iter().flat_map(|s| &s.commands).find(|c| c.line == line)?.condition.as_deref()
    }
}

/// TU428. Step through records, including alternatives the control
/// might skip. A late repaint never simulates catch-up machine time.
pub struct Player {
    pub run: Run,
    pub index: usize,
    pub rate: usize,
    pub running: bool,
    fraction: f64,
}

impl Player {
    pub fn new(run: Run, cut: usize, point: usize) -> Self {
        let index = run.locate(cut, point);
        Self { run, index, rate: 20, running: false, fraction: 0. }
    }
    pub fn current(&self) -> Event {
        self.run.events[self.index]
    }
    pub fn seek(&mut self, index: usize) {
        self.index = index.min(self.run.events.len() - 1);
        self.pause();
    }
    pub fn jump_cut(&mut self, cut: usize) {
        self.seek(self.run.locate(cut.clamp(1, self.run.totals.cuts), 1));
    }
    pub fn pause(&mut self) {
        self.running = false;
        self.fraction = 0.;
    }
    pub fn start(&mut self) {
        if self.index + 1 >= self.run.events.len() {
            self.index = 0;
        }
        self.running = true;
    }
    pub fn tick(&mut self, seconds: f64) {
        if !self.running || !seconds.is_finite() || seconds <= 0. {
            return;
        }
        self.fraction += seconds.min(0.1) * self.rate as f64;
        let n = self.fraction.floor() as usize;
        self.fraction -= n as f64;
        self.index = self.index.saturating_add(n);
        if self.index + 1 >= self.run.events.len() {
            self.seek(self.run.events.len() - 1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tubebench::{self, fixture};
    fn example() -> tubebench::Programs {
        tubebench::review_paths(&fixture::compact(|_| {}), None, true).unwrap()
    }
    #[test]
    fn replay_commands_in_order_keep_comments_and_start_fresh_on_each_cut() {
        let p = example();
        for (key, trace) in [("main", &p.trace), ("trim", &p.trim_trace)] {
            let run = Run::saved(&p, key).unwrap();
            assert_eq!(run.trim, key == "trim");
            let stats = crate::lt8::motion::totals(trace).0;
            let v = &run.totals;
            assert_eq!((v.moves, v.guarded_moves, v.cycles), (stats.moves, stats.guarded, stats.cycles));
            let mut counted = 0.;
            let mut last_line = 0;
            let mut last = None;
            let mut boundary = false;
            let mut separate = false;
            for (i, e) in run.events.iter().enumerate() {
                let c = &trace[e.cut - 1];
                let face = &c.faces[e.face - 1];
                let q = &face.path[e.point_in_face - 1];
                assert!(std::ptr::eq(q, c.at(e.point - 1).unwrap().2));
                if e.kind == Kind::Height {
                    assert_eq!(Some(e.position_mm), c.height_sample_mm)
                }
                if e.kind == Kind::Arrival {
                    last = Some(c.from_mm)
                }
                if let Some([line, end]) = e.program_lines {
                    assert_eq!(line, end);
                    assert!(line > last_line);
                    last_line = line;
                    assert_eq!(e.conditional, e.condition(q).is_some());
                }
                if e.kind == Kind::Move {
                    let prior = last.unwrap();
                    counted += (0..3).map(|k| (prior[k] - q.position_mm[k]).powi(2)).sum::<f64>().sqrt();
                    last = Some(q.position_mm);
                    if !e.conditional && q.output.as_ref().unwrap().spans.iter().any(|s| s.conditional) {
                        separate = true
                    }
                } else {
                    assert_eq!(e.chord_mm, 0.)
                }
                if e.group == Some("Extension boundary") {
                    boundary = true
                }
                assert_eq!(counted, e.cumulative_mm);
                assert!(run.locate(e.cut, e.point) <= i);
            }
            assert_eq!(v.chord_mm, counted);
            assert!(v.restarts > 0);
            if key == "main" {
                assert!(boundary && separate)
            }
        }
        assert!(Run::saved(&p, "2").is_err());
        assert!(Target::parse("main", 2).is_err());
        assert_eq!(Target::parse("2", 2).unwrap(), Target::Main(2));
        assert_eq!(Target::parse("trim", 2).unwrap(), Target::Trim);
    }

    #[test]
    fn reuse_the_part_for_the_stock_trim_only_when_the_source_calls_for_it() {
        let bytes = fixture::angle(|xml, _| {
            *xml = xml.replace(
                "<info_macchina/>",
                r#"<info_macchina><opzione_cam id="11"><valore>1</valore></opzione_cam></info_macchina>"#,
            );
        });
        let p = tubebench::review_paths(&bytes, None, true).unwrap();
        assert!(p.trim_trace.is_empty());
        assert_eq!(p.straight_trim.as_deref(), Some(p.main_program.as_str()));
        let main = Run::saved(&p, "main").unwrap();
        let trim = Run::saved(&p, "trim").unwrap();
        assert!(trim.trim && trim.program.is_none());
        assert_eq!(trim.events.len(), main.events.len());
        assert_eq!(trim.totals.chord_mm, main.totals.chord_mm);
    }

    #[test]
    fn broken_links_line_order_and_incomplete_traces_are_refused() {
        let mut p = example();
        let link = p.trace[0].faces[0].path[2].output.as_mut().unwrap();
        let old = link.previous.replace(99);
        assert!(Run::saved(&p, "main").unwrap_err().contains("preceding"));
        p.trace[0].faces[0].path[2].output.as_mut().unwrap().previous = old;
        let mut p = example();
        let span = p
            .trace
            .iter_mut()
            .flat_map(|c| &mut c.faces)
            .flat_map(|f| &mut f.path)
            .flat_map(|q| &mut q.output.as_mut().unwrap().spans)
            .next()
            .unwrap();
        span.commands[0].line = 0;
        assert!(Run::saved(&p, "main").unwrap_err().contains("range"));
        let mut p = example();
        p.trim_trace[0].faces[0].path.clear();
        assert!(Run::saved(&p, "trim").is_err());
        assert!(Run::saved(&p, "main").is_ok());
        p.trace[0].restarts.decisions.clear();
        assert!(Run::saved(&p, "main").is_err());
        assert!(Run::prepare(&[], Target::Trim).is_err());
    }

    #[test]
    fn scrub_and_pause_preserve_the_exact_event_and_stop_at_the_last() {
        let p = example();
        let mut player = Player::new(Run::saved(&p, "main").unwrap(), 1, 1);
        let n = player.run.events.len();
        assert_eq!(player.index, 0);
        player.start();
        player.tick(0.025);
        player.tick(0.025);
        assert_eq!(player.index, 1);
        player.pause();
        player.tick(2.);
        assert_eq!(player.index, 1);
        player.jump_cut(2);
        assert_eq!((player.current().cut, player.current().point), (2, 1));
        assert!(!player.running);
        player.start();
        player.seek(n - 2);
        assert!(!player.running);
        player.start();
        player.tick(20.);
        assert_eq!(player.index, n - 1);
        assert!(!player.running);
        player.start();
        assert_eq!(player.index, 0);
        player.tick(f64::NAN);
        assert_eq!(player.index, 0);
        player.tick(0.2);
        assert_eq!(player.index, 2);
    }
}
