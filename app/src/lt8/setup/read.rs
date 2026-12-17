//! TU459–462. Decode a bounded setup from the program text. This
//! reader never calls the writer or compares two rendered predictions.
use super::{Cut, Field, Review, Row};
use crate::lt8::round_to;

const EXCLUSIVE: &[&str] = &[
    "GEO_FACES_BITMASK",
    "GEO_EXT",
    "OPT_PIERCE_TYPE",
    "GEO_MCS_X_RNG",
    "GEO_ANGLES",
    "OPT_X1_POS",
    "OPT_APP_PROP",
    "OPT_TECH",
    "GEO_SCRAP",
    "OPT_USER_PROG_NAME",
    "OPT_MEAS_POS",
    "OPT_MEAS_MODE",
    "OPT_FW",
];

fn stray(line: &str) -> bool {
    let line = line.trim_start();
    if line.starts_with("pGeoInit(") || line.starts_with("pGeoTerm") {
        return true;
    }
    let Some((kind, args)) = line.split_once('(') else { return false };
    matches!(kind, "pSetNum" | "pSetNums" | "pSetStr")
        && EXCLUSIVE.contains(&args.split([',', ')']).next().unwrap_or(""))
}

pub(super) fn ranges(path: &[Cut], text: &[&str]) -> Result<(), String> {
    let mut prev = 0;
    for (i, cut) in path.iter().enumerate() {
        let [a, b] = cut.program_lines;
        if cut.number != i + 1 || a <= prev || a >= b || b > text.len() || (i > 0 && a != prev + 1) {
            return Err(format!("Check the setup line range for cut {}.", i + 1));
        }
        if let Some(k) = text[prev..a - 1].iter().position(|s| stray(s)) {
            return Err(format!("Unexpected cut setup on line {} before cut {}.", prev + k + 1, i + 1));
        }
        prev = b;
    }
    if let Some(k) = text[prev..].iter().position(|s| stray(s)) {
        return Err(format!("Unexpected cut setup on line {} after the last cut.", prev + k + 1));
    }
    Ok(())
}

struct Reader<'a, 'b> {
    lines: &'a [&'a str],
    next: usize,
    detail: bool,
    result: &'b mut Review,
}

type Why = Result<(), String>;
#[derive(Clone, Copy)]
struct Want(&'static str, f64, i32);
fn unit(name: &'static str, value: f64) -> Want {
    Want(name, value, 3)
}
fn whole(name: &'static str, value: f64) -> Want {
    Want(name, value, 0)
}
fn on(name: &'static str, value: bool) -> Want {
    whole(name, if value { 1. } else { 0. })
}

fn number(word: &str, digits: i32) -> Option<f64> {
    let raw = word.strip_prefix('-').unwrap_or(word);
    let (before, after) = match raw.split_once('.') {
        None => (raw, ""),
        Some((_, f)) if f.is_empty() || f.ends_with('0') => return None,
        Some(pair) => pair,
    };
    if before.is_empty()
        || (before.starts_with('0') && before.len() > 1)
        || word == "-0"
        || after.len() > digits as usize
        || !before.bytes().chain(after.bytes()).all(|c| c.is_ascii_digit())
    {
        return None;
    }
    word.parse::<f64>().ok().filter(|n| n.is_finite())
}

impl<'a> Reader<'a, '_> {
    fn take(&mut self, key: &str) -> Result<&'a str, String> {
        let (s, rest) = self.lines.split_first().ok_or_else(|| format!("Line {}. Missing {key}.", self.next))?;
        self.lines = rest;
        self.next += 1;
        Ok(*s)
    }
    fn exact(&mut self, word: &str, what: &str) -> Why {
        let line = self.next;
        if self.take(what)? != word {
            return Err(format!("Line {line}. Check {what}."));
        }
        Ok(())
    }
    fn body(&mut self, kind: &str, key: &str) -> Result<&'a str, String> {
        let n = self.next;
        let s = self.take(key)?;
        let fail = || format!("Line {n}. Expected {key} in the cut setup.");
        let body = s
            .strip_prefix(kind)
            .and_then(|s| s.strip_prefix('('))
            .and_then(|s| s.strip_suffix(')'))
            .ok_or_else(fail)?;
        if kind == "pGeoInit" {
            return Ok(body);
        }
        body.strip_prefix(key).and_then(|s| s.strip_prefix(',')).ok_or_else(fail)
    }
    fn row(&mut self, label: &'static str, command: &'static str, count: usize, fields: Vec<Field>) {
        self.result.totals.rows += 1;
        self.result.totals.fields += count;
        if self.detail {
            self.result.rows.push(Row { line: self.next - 1, label, command, fields });
        }
    }
    fn literal(&mut self, label: &'static str, command: &'static str, want: &str, quoted: bool) -> Why {
        let n = self.next;
        let mut s = self.body(if quoted { "pSetStr" } else { "pSetNum" }, command)?;
        if quoted {
            s = s
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .filter(|v| !v.contains(['"', '\r', '\n', '\0']))
                .ok_or_else(|| format!("Line {n}. Check the quoted {label}."))?;
        }
        if s != want {
            return Err(format!("Line {n}. Check {label} ({command})."));
        }
        let fields = if self.detail { vec![Field { label, calculated: None, printed: s.into() }] } else { Vec::new() };
        self.row(label, command, 1, fields);
        Ok(())
    }
    fn numbers(&mut self, label: &'static str, key: &'static str, expected: &[Want]) -> Why {
        let kind = match key {
            "pGeoInit" => "pGeoInit",
            "OPT_CONCAVITY_CLC_GAIN" | "GEO_EXT" | "OPT_PIERCE_TYPE" => "pSetNum",
            _ => "pSetNums",
        };
        let n = self.next;
        let mut words = self.body(kind, key)?.split(',');
        let count = || format!("Line {n}. Expected {} fields in {key}.", expected.len());
        if kind == "pSetNums" && words.next().and_then(|s| number(s, 0)) != Some(expected.len() as f64) {
            return Err(count());
        }
        let mut fields = Vec::new();
        for &Want(name, v, digits) in expected {
            let s = words.next().ok_or_else(count)?;
            if !v.is_finite() || number(s, digits) != Some(round_to(v, digits)) {
                return Err(format!("Line {n}. Check {name} in {key}. Expected {}.", round_to(v, digits)));
            }
            if self.detail {
                fields.push(Field { label: name, calculated: Some(v), printed: s.into() });
            }
        }
        if words.next().is_some() {
            return Err(count());
        }
        self.row(label, key, expected.len(), fields);
        Ok(())
    }
}
pub(super) fn cut(cut: &Cut, text: &[&str], number: usize, detail: bool, result: &mut Review) -> Why {
    let [a, b] = cut.program_lines;
    if number != cut.number || a == 0 || b <= a || b > text.len() {
        return Err("Check the cut index and program line range.".into());
    }
    let src = cut.setup.source.as_ref().ok_or("Missing setup calculation.")?;
    let plan = &src.plan;
    let mut r = Reader { lines: &text[a - 1..b], next: a, detail, result };
    r.exact(&format!(";---------------- Inizio geometria n° {number} -----------------"), "cut heading")?;
    r.exact(";pRst(0,0)", "initial restart marker")?;
    if let Some(g) = src.start_gain {
        r.numbers("Concave radius", "OPT_CONCAVITY_CLC_GAIN", &[unit("Gain", g)])?;
        r.result.totals.gains = 1;
    }
    // TU459. Construct the mask by bit number, checking all four bits.
    let mask = plan.flats.iter().enumerate().fold(0u8, |bits, (i, &used)| bits | ((used as u8) << i));
    r.literal("Face mask", "GEO_FACES_BITMASK", &format!("'B{mask:04b}'"), false)?;
    if let Some(x) = plan.drawn_exit {
        r.numbers("Drawn exit", "GEO_EXT", &[unit("Length (mm)", x)])?;
        r.result.totals.drawn_exits = 1;
    }
    if let Some(code) = plan.pierce {
        r.numbers("Pierce", "OPT_PIERCE_TYPE", &[whole("Pierce code", code as f64)])?;
        r.result.totals.pierce = 1;
    }
    r.numbers(
        "Head range",
        "GEO_MCS_X_RNG",
        &[unit("Minimum X (mm)", plan.head[0]), unit("Maximum X (mm)", cut.steady_rest.head_max_x_mm)],
    )?;
    if let Some([tilt, turn]) = plan.angles {
        r.numbers("Angles", "GEO_ANGLES", &[unit("Head angle (°)", tilt), unit("Turn span (°)", turn)])?;
        r.result.totals.angles = 1;
    }
    let rest = cut.steady_rest;
    if !rest.required_mm.is_finite()
        || !rest.limit_mm.is_finite()
        || rest.limit_mm <= 0.
        || rest.required_mm > rest.limit_mm
        || rest.head_max_x_mm != plan.head[1]
        || rest.commanded_mm != plan.rest
    {
        return Err("Check the head range and steady-rest calculation.".into());
    }
    if let Some(x) = rest.commanded_mm {
        r.numbers("Steady rest", "OPT_X1_POS", &[unit("Position (mm)", x)])?;
        r.result.totals.rest_requests = 1;
    }
    r.result.totals.rest_history = usize::from(rest.extra_mm > 0.);
    if plan.head_down != cut.head_down || plan.kerf_side != cut.kerf_side || src.marked != (cut.operation == "Mark") {
        return Err("Check travel, kerf side and marking in the prepared path.".into());
    }
    r.numbers(
        "Approach",
        "OPT_APP_PROP",
        &[
            on("Head down", cut.head_down),
            whole("Travel (mm)", plan.approach_mm),
            whole("Low X (mm)", plan.approach_low_mm),
            unit("Start angle (°)", plan.entry_deg),
        ],
    )?;
    let travel = cut.setup.travel.as_ref().ok_or("Missing the approach calculation.")?;
    r.result.totals.travel = travel.check(
        number,
        cut.requested_head_down,
        cut.head_down,
        plan.approach_mm,
        plan.approach_low_mm,
        !detail && cut.setup.stations_released,
    )?;
    r.result.totals.head_down = usize::from(cut.head_down);
    r.numbers(
        "Technology",
        "OPT_TECH",
        &[
            whole("Entry code", plan.lead.into()),
            whole("Kerf side", cut.kerf_side.into()),
            on("Slow", plan.slow),
            whole("Turn to cut (°)", plan.turn_deg),
        ],
    )?;
    r.result.totals.kerf = usize::from(cut.kerf_side != 0);
    if let Some([release, trim, unload]) = plan.scrap {
        r.numbers("Waste", "GEO_SCRAP", &[on("Release", release), on("Trim", trim), on("Unload", unload)])?;
        r.result.totals.waste = 1;
    }
    if let Some(name) = &plan.after {
        r.literal("After-cut program", "OPT_USER_PROG_NAME", name, true)?;
        r.result.totals.user_calls = 1;
    }
    let [p, pn, s, sn] = plan.measure;
    r.numbers(
        "Measurement",
        "OPT_MEAS_POS",
        &[
            unit("Precision X (mm)", p),
            unit("Nested precision X (mm)", pn),
            unit("Scan X (mm)", s),
            unit("Nested scan X (mm)", sn),
        ],
    )?;
    if let Some([precision, twist, tf, centre, cf]) = plan.modes {
        r.numbers(
            "Measurement modes",
            "OPT_MEAS_MODE",
            &[
                whole("Precision", precision),
                whole("Twist", twist),
                whole("Twist face", tf),
                whole("Centring", centre),
                whole("Centring face", cf),
            ],
        )?;
        r.result.totals.measurement_modes = 1;
    }
    if let Some([jump, w1, v1, cut, w2, v2]) = plan.follow {
        r.numbers(
            "Following",
            "OPT_FW",
            &[
                on("Travel", jump),
                on("Travel W", w1),
                on("Travel V", v1),
                on("Cut", cut),
                on("Cut W", w2),
                on("Cut V", v2),
            ],
        )?;
        r.result.totals.following = 1;
    }
    if src.marked {
        r.exact(";Marcatura", "marking indicator")?;
        r.result.totals.markings = 1;
    }
    // TU461. Apply the point precision first and the output precision
    // second. The head range above is a different pair of coordinates.
    let [x1, x2] = cut.x_range_mm.map(|v| round_to(v, src.decimals));
    r.numbers(
        "Cut start",
        "pGeoInit",
        &[whole("Number", number as f64), unit("Minimum X (mm)", x1), unit("Maximum X (mm)", x2)],
    )?;
    r.exact("bDoLbl\"pLdiInit\"eDo", "start of entry")?;
    let Some((&"pGeoTerm", body)) = r.lines.split_last() else {
        return Err(format!("Line {b}. Check the end of the cut."));
    };
    if let Some(k) =
        body.iter().position(|s| stray(s) || *s == ";Marcatura" || s.starts_with(";---------------- Inizio geometria"))
    {
        return Err(format!("Line {}. Extra setup in the cutting path.", r.next + k));
    }
    Ok(())
}
