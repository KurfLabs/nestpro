//! TU414–420. Walk all prepared faces again. Reconstruct the
//! candidate order, check line ownership and read the motion fields.
use super::{
    Event, Geo, Link, Pt, Source, Span, Stats, Writer,
    decode::{self, Cycle},
    face, num3, round_to, trace,
};

struct Stream<'a> {
    all: &'a [String],
    pending: &'a [Source],
    next: usize,
    limit: usize,
    detail: bool,
}

impl<'a> Stream<'a> {
    fn skip_to(&self, line: usize) -> Result<(), String> {
        if line < self.next || line > self.limit + 1 {
            return Err("Motion ranges overlap or fall outside this cut.".into());
        }
        for n in self.next..line {
            if decode::outside(&self.all[n - 1]) {
                return Err(format!("Line {n} is an unclaimed motion command."));
            }
        }
        Ok(())
    }
    fn take(&mut self, event: Event, at: [usize; 2]) -> Result<Block<'a>, String> {
        let (src, tail) = self.pending.split_first().ok_or_else(|| format!("Missing {} group.", event.name()))?;
        self.pending = tail;
        let [a, b] = src.lines;
        self.skip_to(a)?;
        if src.event != event || src.at != at || b < a || b > self.limit {
            return Err(format!("Check the lines for {} at face {}, point {}.", event.name(), at[0] + 1, at[1] + 1));
        }
        self.next = b + 1;
        Ok(Block {
            all: self.all,
            i: a,
            span: Span { name: event.name(), program_lines: [a, b], conditional: false, cycles: 0, commands: vec![] },
            detail: self.detail,
        })
    }
}
struct Block<'a> {
    all: &'a [String],
    i: usize,
    span: Span,
    detail: bool,
}
impl<'a> Block<'a> {
    fn peek(&self) -> Option<&'a str> {
        (self.i <= self.span.program_lines[1]).then(|| self.all[self.i - 1].as_str())
    }
    fn expect(&mut self, label: &str) -> Result<(), String> {
        if self.peek() != Some(label) {
            return Err(format!("Expected the positioning label at line {}.", self.i));
        }
        self.i += 1;
        Ok(())
    }
    fn body(&mut self, guard: &str) -> Result<&'a str, String> {
        let Some(text) = self.peek() else { return Err(format!("Missing motion at line {}.", self.i)) };
        let (condition, body) = decode::command(text);
        if condition != guard {
            return Err(format!("Line {} uses a different motion condition.", self.i));
        }
        self.span.conditional |= !guard.is_empty();
        self.i += 1;
        Ok(body)
    }
    fn record(&mut self, line: usize, name: &'static str, guard: &str, q: &Pt, row: Option<i64>, path: Option<f64>) {
        if self.detail {
            self.span.commands.push(super::Command {
                line,
                name,
                condition: (!guard.is_empty()).then(|| guard.to_owned()),
                position_mm: q.p,
                tool: q.v,
                row,
                path_mm: path,
            });
        }
    }
    fn cycle(
        &mut self,
        s: &super::super::Settings,
        stats: &mut Stats,
        guard: &str,
        cycle: Cycle<'_>,
    ) -> Result<(), String> {
        let line = self.i;
        cycle.read(self.body(guard)?, s, stats).map_err(|e| format!("Line {line}. {e}"))?;
        let name = match cycle.name {
            "pLeadIn" => "Entry",
            "pLeadOut" => "Lead out",
            "pGeoExt" => "Extension",
            "pJntPt" => "Tab",
            "pJntLd" => "Tab entry",
            "pCutOut" => "Outside exit",
            _ => return Err(format!("Unknown cycle at line {line}.")),
        };
        self.record(line, name, guard, cycle.point, cycle.row, (cycle.name != "pCutOut").then_some(cycle.path));
        self.span.cycles += 1;
        Ok(())
    }
    fn attach(self, cut: &mut trace::Cut, [i, j]: [usize; 2]) -> Result<(), String> {
        if self.peek().is_some() {
            return Err(format!("Line {} adds an unexpected command to this point.", self.i));
        }
        if let Some(p) = cut.faces[i].path.get_mut(j)
            && let Some(link) = p.output.as_mut()
        {
            link.spans.push(self.span);
        }
        Ok(())
    }
}

/// Strict comparisons in both dimensions. The previous candidate
/// that did not produce a move never advances this reference.
fn close(a: &Pt, b: &Pt) -> bool {
    let d2 = (0..3).map(|i| (a.p[i] - b.p[i]).powi(2)).sum::<f64>();
    if d2 >= 0.005f64.powi(2) {
        return false;
    }
    let dot = (0..3).map(|i| a.v[i] * b.v[i]).sum::<f64>();
    let cross2 = (0..3)
        .map(|i| {
            let j = (i + 1) % 3;
            (a.v[i] * b.v[j] - a.v[j] * b.v[i]).powi(2)
        })
        .sum::<f64>();
    dot > 0. && cross2.sqrt().atan2(dot).to_degrees() < 0.1
}

fn link(cut: &mut trace::Cut, [i, j]: [usize; 2], status: &'static str, previous: Option<usize>) {
    if let Some(p) = cut.faces[i].path.get_mut(j) {
        p.output = Some(Box::new(Link { status, previous, spans: vec![] }));
    }
}

#[derive(Default)]
struct Pass {
    moved: bool,
    extended: bool,
    departing: bool,
    joint: bool,
    last_back: Option<f64>,
}

fn gate(lo: f64, hi: f64, name: &str, kind: &str, first: bool) -> String {
    if first {
        format!("{kind}({name}>{})", num3(lo))
    } else {
        format!("{kind}(({name}>{})And({name}<={}))", num3(lo), num3(hi))
    }
}

impl Pass {
    fn motion(
        &mut self,
        ctx: &Context<'_>,
        at: [usize; 2],
        prev: &Pt,
        block: &mut Block<'_>,
        stats: &mut Stats,
    ) -> Result<(), String> {
        let [i, j] = at;
        let Context { g, s, outside } = *ctx;
        let f = &g.faces[i];
        let q = &f.pts[j];
        let step = prev.to_last - q.to_last;
        let back = if q.join && f.kind == face::JOINT && g.faces.get(i + 1).is_some_and(|v| v.lead_in()) {
            Some(self.last_back.unwrap_or(0.) + step)
        } else {
            q.joint_back
        };
        self.last_back = back;
        let mut full = !self.moved;
        let mut guard = String::new();
        let mut cycle = |b: &mut Block<'_>, name, condition: &str, path, shift, row| {
            b.cycle(s, stats, condition, Cycle { name, point: q, previous: Some(prev), path, shift, row })
        };
        let different = |x, y| round_to(x, 3) != round_to(y, 3);
        let primary = i < g.first_cut && f.kind != face::LEAD_OUTSIDE;
        if f.kind == face::EXIT_ALONG && q.after_end >= 0. {
            if !self.extended {
                block.expect("bDoLbl\"pExtInit\"eDo")?;
                block.cycle(
                    s,
                    stats,
                    "bDoCnd(gExt<=0)",
                    Cycle { name: "pGeoExt", point: prev, previous: None, path: 0., shift: prev.trc[0], row: None },
                )?;
                self.extended = true;
            }
            let hi = q.after_end;
            if different(hi, hi - step) {
                let cond = gate(hi - step, hi, "gExt", "bDoCnd", false);
                block.cycle(
                    s,
                    stats,
                    &cond,
                    Cycle { name: "pGeoExt", point: q, previous: Some(prev), path: hi, shift: q.trc[0], row: None },
                )?;
            }
            guard = format!("bDoCnd(gExt>={})", num3(hi));
        } else if let Some(hi) = back {
            self.joint = false;
            let kind = f.tab.lead();
            if different(hi, hi - step) {
                cycle(
                    block,
                    "pJntLd",
                    &format!("{kind}((jLd>{})And(jLd<{}))", num3(hi - step), num3(hi)),
                    hi,
                    None,
                    None,
                )?;
            }
            guard = format!("{kind}(jLd>={})", num3(hi));
            full = true;
        } else if q.lead_end >= 0. && (primary || f.joint_lead()) {
            let lo = q.lead_end;
            if primary {
                full = false;
                if !self.moved || different(lo, lo + step) {
                    let cond = gate(lo, lo + step, "gIn", "bDoCnd", !self.moved);
                    cycle(block, "pLeadIn", &cond, lo, prev.trc[0], Some(f.row))?;
                    if block.peek().is_some_and(|l| decode::command(l).1.starts_with("tClcGain(")) {
                        if block.body(&cond)? != f.controls.gain_call() {
                            return Err("Unexpected gain after the entry position.".into());
                        }
                    }
                }
                guard = format!("bDoCnd(gIn>{})", num3(lo));
            } else {
                self.joint = false;
                full = true;
                let op = if round_to(step, 3) == 0. { ">=" } else { ">" };
                guard = format!("{}(jLd{op}{})", f.tab.lead(), num3(lo));
            }
        } else {
            let tab = q.joint_end.filter(|&d| f.kind == face::JOINT || (!f.lead_in() && d <= 5.));
            let lo = q.to_end;
            if !g.marked
                && !outside
                && !f.exit()
                && lo >= 0.
                && lo <= s.lead_out.min(g.len * 0.2)
                && (tab.is_none() || f.tab.at_end)
                && different(lo, lo + step)
            {
                if !self.departing {
                    block.expect("bDoLbl\"pLdoInit\"eDo")?;
                }
                let cond = gate(lo, lo + step, "gOut", "bDoCnd", !self.departing);
                cycle(block, "pLeadOut", &cond, lo, None, None)?;
                self.departing = true;
            }
            if let Some(left) = tab
                && (!self.joint || different(left, left + step))
            {
                let cond = gate(left, left + step, "jLn", f.tab.point(), !self.joint);
                cycle(block, "pJntPt", &cond, left, None, None)?;
                self.joint = true;
            }
        }
        let line = block.i;
        decode::movement(block.body(&guard)?, s, q, prev, full, stats).map_err(|e| format!("Line {line}. {e}"))?;
        block.record(line, "Move", &guard, q, None, None);
        stats.moves += 1;
        stats.guarded += usize::from(!guard.is_empty());
        self.moved = true;
        Ok(())
    }
}
struct Context<'a> {
    g: &'a Geo,
    s: &'a super::super::Settings,
    outside: bool,
}

pub(super) fn run(
    w: &Writer<'_>,
    g: &Geo,
    sample: Option<&Pt>,
    cut: &mut trace::Cut,
    stats: &mut Stats,
) -> Result<(), String> {
    let [start, end] = cut.program_lines;
    if start == 0 || end < start || end > w.lines.len() || cut.faces.len() != g.faces.len() || g.faces.is_empty() {
        return Err("Check the cut range and prepared faces.".into());
    }
    let mut stream = Stream {
        all: &w.lines,
        pending: w.motion_sources.as_deref().unwrap_or_default(),
        next: start,
        limit: end,
        detail: !cut.faces[0].path.is_empty(),
    };
    let s = w.st();
    let outside = g.faces.last().is_some_and(|f| f.kind == face::EXIT_OUTSIDE);
    let ctx = Context { g, s, outside };
    let mut last = g.start();
    let mut location = [0, 0];
    let mut number = 1;
    let mut point = 0;
    let mut pass = Pass::default();
    let mut entry_pending = sample.is_none() && g.faces[0].lead_in();
    for (i, f) in g.faces.iter().enumerate() {
        let saved = &cut.faces[i];
        if saved.point_count != f.pts.len() || (!saved.path.is_empty() && saved.path.len() != f.pts.len()) {
            return Err(format!("The point count on face {} changed.", i + 1));
        }
        // TL355. A laser-on boundary also closes the entry on a cutting face.
        if !f.lead_in() && (f.pts[0].laser == 1 || (i > 0 && g.faces[i - 1].lead_in())) {
            pass.joint = false;
        }
        for (j, q) in f.pts.iter().enumerate() {
            point += 1;
            let at = [i, j];
            if point == 1 {
                stats.references += 1;
                link(cut, at, "Cut start", None);
                if !entry_pending {
                    let mut b = stream.take(Event::Start, at)?;
                    b.cycle(
                        s,
                        stats,
                        "",
                        Cycle {
                            name: "pLeadIn",
                            point: q,
                            previous: sample,
                            path: 0.,
                            shift: q.trc[0],
                            row: Some(f.row),
                        },
                    )?;
                    b.attach(cut, at)?;
                }
            } else if f.kind == face::EXIT_OUTSIDE {
                stats.outside += 1;
                link(cut, at, if point == cut.points { "Outside target" } else { "Outside reference" }, Some(number));
            } else if j < 2 {
                stats.references += 1;
                link(cut, at, if j == 0 { "Face start" } else { "First sample" }, Some(number));
            } else if close(last, q) {
                stats.skipped += 1;
                link(cut, at, "Near previous move", Some(number));
            } else {
                let mut b = stream.take(Event::Move, at)?;
                link(cut, at, "Move", Some(number));
                pass.motion(&ctx, at, last, &mut b, stats)?;
                b.attach(cut, at)?;
                location = at;
                last = q;
                number = point;
            }
        }
        if entry_pending && g.faces.get(i + 1).is_none_or(|next| !next.lead_in()) {
            let row = g.faces.get(i + 1).unwrap_or(f).row;
            let guard =
                if pass.moved { format!("bDoCnd(gIn<={})", num3(last.lead_end.max(0.))) } else { String::new() };
            let mut b = stream.take(Event::EntryEnd, location)?;
            b.cycle(
                s,
                stats,
                &guard,
                Cycle { name: "pLeadIn", point: last, previous: None, path: 0., shift: last.trc[0], row: Some(row) },
            )?;
            b.attach(cut, location)?;
            entry_pending = false;
        }
    }
    if outside {
        let i = g.faces.len() - 1;
        location = [i, g.faces[i].pts.len() - 1];
        let mut b = stream.take(Event::Outside, location)?;
        b.cycle(
            s,
            stats,
            "",
            Cycle {
                name: "pCutOut",
                point: g.end(),
                previous: None,
                path: 0.,
                shift: Some(g.end().trc[0].unwrap_or_default()),
                row: None,
            },
        )?;
        b.attach(cut, location)?;
    } else {
        let guard = if pass.extended { format!("bDoCnd(gExt>{})", num3(last.after_end)) } else { String::new() };
        let mut b = stream.take(Event::Finish, location)?;
        b.cycle(
            s,
            stats,
            &guard,
            Cycle { name: "pGeoExt", point: last, previous: None, path: last.after_end, shift: last.trc[0], row: None },
        )?;
        b.attach(cut, location)?;
    }
    if !stream.pending.is_empty() {
        return Err("Unexpected motion after the end of the cut.".into());
    }
    stream.skip_to(end + 1)
}
