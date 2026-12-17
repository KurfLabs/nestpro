//! TL103, TL145, TL254, TU218–221. Inspect the marks in the two
//! independently generated programs. No controller commands are run.
use super::{Cut, POSITION_MM, TOOL_DEGREES, V3, distance};
use crate::lt8::restart::{Decision, Pick};
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Totals {
    pub original_marks: usize,
    pub native_marks: usize,
    pub identical_marks: usize,
    pub original_contacts: usize,
    pub native_contacts: usize,
    pub paired_contacts: usize,
    pub changed_sides: usize,
    pub opposite_sides: usize,
    pub traced_changes: usize,
    pub opposite_tie_changes: usize,
    pub opposite_limit_changes: usize,
    pub invalid_cuts: usize,
}
impl Totals {
    pub fn summary(&self) -> String {
        let mut text = format!(
            "{} original and {} prepared restart marks · {} identical",
            self.original_marks, self.native_marks, self.identical_marks
        );
        if self.original_contacts + self.native_contacts > 0 {
            let missing = self.original_contacts + self.native_contacts - 2 * self.paired_contacts;
            text.push_str(&format!(
                " · {} paired positions · {missing} unpaired · {} changed sides ({} opposite)",
                self.paired_contacts, self.changed_sides, self.opposite_sides
            ));
        }
        if self.traced_changes > 0 {
            text.push_str(&format!(" · {} changes traced", self.traced_changes));
            if self.opposite_sides > 0 {
                text.push_str(&format!(
                    " · {} opposite with a tie on one path · {} opposite with a limit reversal on one path",
                    self.opposite_tie_changes, self.opposite_limit_changes
                ));
            }
        }
        if self.invalid_cuts > 0 {
            text.push_str(&format!(" · {} incomplete sequences", self.invalid_cuts));
        }
        text
    }

    pub(super) fn add(&mut self, other: &Self) {
        self.original_marks += other.original_marks;
        self.native_marks += other.native_marks;
        self.identical_marks += other.identical_marks;
        self.original_contacts += other.original_contacts;
        self.native_contacts += other.native_contacts;
        self.paired_contacts += other.paired_contacts;
        self.changed_sides += other.changed_sides;
        self.opposite_sides += other.opposite_sides;
        self.traced_changes += other.traced_changes;
        self.opposite_tie_changes += other.opposite_tie_changes;
        self.opposite_limit_changes += other.opposite_limit_changes;
        self.invalid_cuts += other.invalid_cuts;
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Contact {
    pub position_mm: V3,
    pub tool: V3,
    pub side: V3,
    pub row: i64,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Mark {
    pub number: i64,
    pub line: usize,
    pub travel_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact: Option<Contact>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Difference {
    pub original: Option<Mark>,
    pub native: Option<Mark>,
    pub fields: Vec<&'static str>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Check {
    pub totals: Totals,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub side_changes: Vec<SideChange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_difference: Option<Box<Difference>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_side_difference: Option<Box<Difference>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_opposite: Option<Box<Difference>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// TU322. Compare the two selections on the actual programs. The two
/// sensitivity counts may overlap. Neither excuses a different side.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SideChange {
    pub opposite: bool,
    pub original: Decision,
    pub native: Decision,
}

impl SideChange {
    pub fn summary(&self) -> String {
        let a = self.original.step;
        let b = self.native.step;
        let pick = |s: crate::lt8::restart::Step| {
            if s.reversed {
                format!("{}, then reversed at left end", s.pick.label())
            } else {
                s.pick.label().to_string()
            }
        };
        format!(
            "Restart {} · {} → {} · Projection {:.3e} → {:.3e} mm · Left clearance {:.3e} → {:.3e} mm",
            self.original.number,
            pick(a),
            pick(b),
            a.projection_mm,
            b.projection_mm,
            a.margin_mm,
            b.margin_mm
        )
    }
}

fn parse(text: &str, line: usize) -> Option<Mark> {
    let body = text.trim_end().strip_prefix(";pRst(")?.strip_suffix(')')?;
    let mut values = body.split(',');
    let number = values.next()?.parse().ok()?;
    let travel_mm = values.next()?.parse::<f64>().ok().filter(|d| d.is_finite() && *d >= 0.)?;
    let contact = if number > 0 {
        let mut vector = || {
            let mut v = [0.; 3];
            for x in &mut v {
                *x = values.next()?.parse::<f64>().ok().filter(|n| n.is_finite())?;
            }
            Some(v)
        };
        let c = Contact { position_mm: vector()?, tool: vector()?, side: vector()?, row: values.next()?.parse().ok()? };
        let tool = distance(c.tool, [0.; 3]);
        let side = distance(c.side, [0.; 3]);
        if (tool - 1.).abs() > 0.01 || (side != 0. && (side - 1.).abs() > 0.01) {
            return None;
        }
        Some(c)
    } else {
        None
    };
    if values.next().is_some() {
        return None;
    }
    Some(Mark { number, line, travel_mm, contact })
}

fn read<'a>(block: &[&'a str], first: usize, name: &str) -> Result<Vec<(Mark, &'a str)>, String> {
    let mut result = Vec::<(Mark, &'a str)>::new();
    for (i, &s) in block.iter().enumerate() {
        if !s.trim_start().starts_with(";pRst") {
            continue;
        }
        let line = first + i;
        let bad = || format!("Check the {name} restart mark on program line {line}.");
        let m = parse(s, line).ok_or_else(bad)?;
        if m.number.unsigned_abs() != result.len() as u64
            || (m.number == 0 && m.travel_mm != 0.)
            || result.last().is_some_and(|(last, _)| last.number < 0 || m.travel_mm < last.travel_mm)
        {
            return Err(bad());
        }
        result.push((m, s));
    }
    if result.last().is_none_or(|(q, _)| q.number >= 0) {
        return Err(format!("Missing a complete restart sequence in the {name} cut starting on line {first}."));
    }
    Ok(result)
}

fn cosine(a: V3, b: V3) -> Option<f64> {
    let length = distance(a, [0.; 3]) * distance(b, [0.; 3]);
    (length > 0.).then(|| (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) / length)
}

impl Check {
    pub(super) fn exact(&self) -> bool {
        self.error.is_none() && self.totals.original_marks >= 2 && self.first_difference.is_none()
    }
    pub(super) fn sides(&self) -> bool {
        let t = &self.totals;
        self.error.is_none()
            && t.original_marks >= 2
            && t.changed_sides == 0
            && t.paired_contacts == t.original_contacts
            && t.paired_contacts == t.native_contacts
    }

    /// TU221. For side-step checks show an opposite vector first.
    /// Program line numbers include the header and preceding cuts.
    pub fn note(&self, sides: bool) -> Option<String> {
        if let Some(e) = &self.error {
            return Some(e.clone());
        }
        let r = if sides {
            self.first_opposite.as_ref().or(self.first_side_difference.as_ref())
        } else {
            self.first_difference.as_ref()
        }?;
        let number = r.original.as_ref().or(r.native.as_ref())?.number.unsigned_abs();
        let line = |m: &Option<Mark>| m.as_ref().map_or("missing".into(), |m| m.line.to_string());
        let issue = if sides && self.first_opposite.is_some() {
            "opposite side direction".to_string()
        } else {
            r.fields.join(", ")
        };
        Some(format!(
            "Restart {number} · {issue} · original line {} · prepared line {}",
            line(&r.original),
            line(&r.native)
        ))
    }

    pub(super) fn compare(a: &Cut, left: &[&str], b: &Cut, right: &[&str]) -> Self {
        let l = read(left, a.program_lines[0], "original");
        let r = read(right, b.program_lines[0], "prepared");
        match (l, r) {
            (Ok(l), Ok(r)) => Self::compare_valid(a, &l, b, &r),
            (Err(e), _) | (_, Err(e)) => {
                Self { error: Some(e), totals: Totals { invalid_cuts: 1, ..Default::default() }, ..Default::default() }
            }
        }
    }

    fn compare_valid(left: &Cut, l: &[(Mark, &str)], right: &Cut, r: &[(Mark, &str)]) -> Self {
        let mut review = Self::default();
        let t = &mut review.totals;
        t.original_marks = l.len();
        t.native_marks = r.len();
        t.original_contacts = l.len() - 2;
        t.native_contacts = r.len() - 2;
        // Compare like indices only. Never pair a closing boundary
        // with an intermediate contact when one program has fewer marks.
        for i in 0..l.len().max(r.len()) {
            let (a, b) = (l.get(i), r.get(i));
            let mut opposite = false;
            let mut fields = Vec::new();
            match (a, b) {
                (Some((u, x)), Some((v, y))) if x == y => {
                    t.identical_marks += 1;
                    t.paired_contacts += usize::from(u.contact.is_some() && v.contact.is_some());
                    continue;
                }
                (Some((u, _)), Some((v, _))) if u.number == v.number => {
                    if u.travel_mm != v.travel_mm {
                        fields.push("travel");
                    }
                    if let (Some(p), Some(q)) = (&u.contact, &v.contact) {
                        if p.position_mm != q.position_mm {
                            fields.push("position");
                        }
                        if p.tool != q.tool {
                            fields.push("tool");
                        }
                        if p.side != q.side {
                            fields.push("side");
                        }
                        if p.row != q.row {
                            fields.push("row");
                        }
                        if distance(p.position_mm, q.position_mm) <= POSITION_MM
                            && cosine(p.tool, q.tool).is_some_and(|v| v >= TOOL_DEGREES.to_radians().cos())
                        {
                            t.paired_contacts += 1;
                            if p.side != q.side {
                                t.changed_sides += 1;
                                opposite = cosine(p.side, q.side).is_some_and(|v| v <= -1_f64.to_radians().cos());
                                t.opposite_sides += usize::from(opposite);
                                if left.restarts.totals.complete()
                                    && right.restarts.totals.complete()
                                    && let Some(&a) = left.restarts.decision(i, u.line)
                                    && let Some(&b) = right.restarts.decision(i, v.line)
                                {
                                    t.traced_changes += 1;
                                    let tie_change = (a.step.pick == Pick::Tie) != (b.step.pick == Pick::Tie);
                                    t.opposite_tie_changes += usize::from(opposite && tie_change);
                                    t.opposite_limit_changes +=
                                        usize::from(opposite && a.step.reversed != b.step.reversed);
                                    review.side_changes.push(SideChange { opposite, original: a, native: b });
                                }
                            }
                        } else {
                            fields.push("unpaired");
                        }
                    }
                    if fields.is_empty() {
                        fields.push("text");
                    }
                }
                _ => fields.push("sequence"),
            }
            let side = fields.iter().any(|s| matches!(*s, "side" | "unpaired" | "sequence"));
            if review.first_difference.is_none()
                || (opposite && review.first_opposite.is_none())
                || (side && review.first_side_difference.is_none())
            {
                let detail = Box::new(Difference {
                    original: a.map(|(x, _)| x.clone()),
                    native: b.map(|(y, _)| y.clone()),
                    fields,
                });
                if side && review.first_side_difference.is_none() {
                    review.first_side_difference = Some(detail.clone());
                }
                if opposite && review.first_opposite.is_none() {
                    review.first_opposite = Some(detail.clone());
                }
                if review.first_difference.is_none() {
                    review.first_difference = Some(detail);
                }
            }
        }
        review
    }
}
