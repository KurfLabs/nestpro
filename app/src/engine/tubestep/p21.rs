//! TU247. A bounded Part 21 reader for the geometry used by the tube shop.
//! Keep references as labels. Resolving an edge never recursively expands
//! a product graph. Descriptions and original filenames stay out of the job.
use super::Result;
use std::collections::BTreeMap;

pub(super) type Id = u64;
pub(super) const LIMIT: usize = 32 * 1024 * 1024;
const MAX_NODES: usize = 2_000_000;
const MAX_DEPTH: usize = 24;

#[derive(Debug)]
pub(super) enum Value<'a> {
    Ref(Id),
    Number(f64),
    Enum(&'a str),
    Str(&'a [u8]),
    List(Vec<Value<'a>>),
    Typed(Record<'a>),
    Absent,
    Derived,
    Binary,
}
impl<'a> Value<'a> {
    pub fn id(&self) -> Result<Id> {
        if let Self::Ref(ref_id) = self { Ok(*ref_id) } else { Err("Expected a STEP reference.".into()) }
    }
    pub fn flag(&self) -> Result<bool> {
        match self {
            Self::Enum("T") => Ok(true),
            Self::Enum("F") => Ok(false),
            _ => Err("A STEP orientation is missing.".into()),
        }
    }
    pub fn number(&self) -> Result<f64> {
        if let Self::Number(n) = self { Ok(*n) } else { Err("Expected a STEP number.".into()) }
    }
    pub fn list(&self) -> Result<&[Value<'a>]> {
        if let Self::List(items) = self { Ok(items) } else { Err("Expected a STEP list.".into()) }
    }
    pub fn refs(&self) -> Result<Vec<Id>> {
        self.list()?.iter().map(Value::id).collect()
    }
}
#[derive(Debug)]
pub(super) struct Record<'a> {
    pub kind: &'a str,
    pub args: Vec<Value<'a>>,
}
impl<'a> Record<'a> {
    pub fn fields(&self, n: usize) -> Result<&[Value<'a>]> {
        if self.args.len() == n { Ok(&self.args) } else { Err(format!("Expected {n} fields in STEP {}.", self.kind)) }
    }
}
fn mechanical_schema(raw: &[u8]) -> bool {
    // Some writers append the object identifier in braces.
    let Ok(s) = std::str::from_utf8(raw) else { return false };
    let name = match s.trim().split_once('{') {
        Some((name, suffix)) => {
            let Some(oid) = suffix.strip_suffix('}') else { return false };
            if oid.trim().is_empty() || !oid.bytes().all(|c| c.is_ascii_digit() || c.is_ascii_whitespace()) {
                return false;
            }
            name.trim()
        }
        None => s.trim(),
    };
    matches!(
        name.to_ascii_uppercase().as_str(),
        "CONFIG_CONTROL_DESIGN"
            | "AP203_CONFIGURATION_CONTROLLED_3D_DESIGN_OF_MECHANICAL_PARTS_AND_ASSEMBLIES_MIM_LF"
            | "AUTOMOTIVE_DESIGN"
            | "AUTOMOTIVE_DESIGN_CC2"
            | "AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF"
    )
}

pub(super) struct Document<'a> {
    rows: BTreeMap<Id, Vec<Record<'a>>>,
}
impl<'a> Document<'a> {
    pub fn parse(input: &'a [u8]) -> Result<Self> {
        if input.len() > LIMIT {
            return Err("Choose a single STEP part up to 32 MiB.".into());
        }
        let mut p = Reader { src: input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input), budget: MAX_NODES };
        p.require(b"ISO-10303-21")?;
        p.require(b";")?;
        p.require(b"HEADER")?;
        p.require(b";")?;
        let mut schema = false;
        while !p.take(b"ENDSEC")? {
            let r = p.record(0)?;
            if r.kind == "FILE_SCHEMA" {
                if schema || !matches!(r.fields(1)?[0].list()?, [Value::Str(s)] if mechanical_schema(s)) {
                    return Err("Choose one supported mechanical STEP schema (AP203, AP214 or AP242).".into());
                }
                schema = true;
            }
            p.require(b";")?;
        }
        if !schema {
            return Err("STEP header has no schema.".into());
        }
        p.require(b";")?;
        p.require(b"DATA")?;
        p.require(b";")?;
        let mut rows = BTreeMap::new();
        while !p.take(b"ENDSEC")? {
            let id = p.id()?;
            p.require(b"=")?;
            let mut entries = Vec::new();
            if p.take(b"(")? {
                while !p.take(b")")? {
                    let r = p.record(0)?;
                    if entries.len() >= 48 || entries.iter().any(|old: &Record| old.kind == r.kind) {
                        return Err(format!("Invalid complex entity at STEP #{id}."));
                    }
                    entries.push(r);
                }
            } else {
                entries.push(p.record(0)?)
            }
            p.require(b";")?;
            if entries.is_empty() || rows.insert(id, entries).is_some() {
                return Err(format!("Missing or repeated STEP entity #{id}."));
            }
        }
        p.require(b";")?;
        p.require(b"END-ISO-10303-21")?;
        p.require(b";")?;
        p.space()?;
        if !p.src.is_empty() {
            return Err("Choose one complete STEP exchange file without extra sections.".into());
        }
        Ok(Self { rows })
    }
    pub fn all(&self) -> impl Iterator<Item = (Id, &Record<'a>)> {
        self.rows.iter().flat_map(|(&id, rs)| rs.iter().map(move |r| (id, r)))
    }
    pub fn one(&self, id: Id) -> Result<&Record<'a>> {
        match self.rows.get(&id).map(Vec::as_slice) {
            Some([record]) => Ok(record),
            Some(_) => Err(format!("Unsupported complex STEP geometry at #{id}.")),
            None => Err(format!("Missing STEP reference #{id}.")),
        }
    }
    pub fn component(&self, id: Id, kind: &str) -> Result<Option<&Record<'a>>> {
        Ok(self.rows.get(&id).ok_or_else(|| format!("Missing STEP reference #{id}."))?.iter().find(|r| r.kind == kind))
    }
    pub fn get(&self, id: Id, kind: &str, n: usize) -> Result<&[Value<'a>]> {
        self.component(id, kind)?.ok_or_else(|| format!("Expected STEP {kind} at #{id}."))?.fields(n)
    }
    pub fn simple(&self, id: Id, kind: &str, n: usize) -> Result<&[Value<'a>]> {
        let r = self.one(id)?;
        if r.kind != kind {
            return Err(format!("Expected STEP {kind} at #{id}, found {}.", r.kind));
        }
        r.fields(n)
    }
}

struct Reader<'a> {
    src: &'a [u8],
    budget: usize,
}
impl<'a> Reader<'a> {
    fn spend(&mut self) -> Result<()> {
        self.budget = self.budget.checked_sub(1).ok_or("Too much STEP data. Export one simpler part.")?;
        Ok(())
    }
    fn space(&mut self) -> Result<()> {
        loop {
            self.src = self.src.trim_ascii_start();
            let Some(comment) = self.src.strip_prefix(b"/*") else { return Ok(()) };
            let n = comment.windows(2).position(|w| w == b"*/").ok_or("Unclosed STEP comment.")?;
            self.src = &comment[n + 2..];
        }
    }
    fn take(&mut self, s: &[u8]) -> Result<bool> {
        self.space()?;
        if let Some(rest) = self.src.strip_prefix(s) {
            self.src = rest;
            Ok(true)
        } else {
            Ok(false)
        }
    }
    fn require(&mut self, s: &[u8]) -> Result<()> {
        if self.take(s)? {
            Ok(())
        } else {
            Err(format!("Incomplete or unsupported STEP data. Expected '{}'.", String::from_utf8_lossy(s)))
        }
    }
    fn word(&mut self, pred: impl Fn(u8) -> bool) -> Result<&'a str> {
        let n = self.src.iter().take_while(|&&b| pred(b)).count();
        if n == 0 || n > 100 {
            return Err("Missing or oversized STEP field.".into());
        }
        let (field, rest) = self.src.split_at(n);
        self.src = rest;
        std::str::from_utf8(field).map_err(|_| "Invalid STEP field.".into())
    }
    fn name(&mut self) -> Result<&'a str> {
        self.word(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    }
    fn id(&mut self) -> Result<Id> {
        self.require(b"#")?;
        self.word(|b| b.is_ascii_digit())?.parse().map_err(|_| "Invalid STEP label.".into())
    }
    fn record(&mut self, depth: usize) -> Result<Record<'a>> {
        self.spend()?;
        self.space()?;
        let kind = self.name()?;
        let args = self.args(depth)?;
        Ok(Record { kind, args })
    }
    fn args(&mut self, depth: usize) -> Result<Vec<Value<'a>>> {
        if depth > MAX_DEPTH {
            return Err("STEP lists are nested too deeply.".into());
        }
        self.require(b"(")?;
        let mut args = Vec::new();
        if !self.take(b")")? {
            loop {
                args.push(self.value(depth + 1)?);
                if self.take(b")")? {
                    break;
                }
                self.require(b",")?;
            }
        }
        Ok(args)
    }
    fn quoted(&mut self, b: u8) -> Result<&'a [u8]> {
        let start = &self.src[1..];
        let mut n = 0;
        while n < start.len() {
            if start[n] == b {
                if b == b'\'' && start.get(n + 1) == Some(&b) {
                    n += 2;
                    continue;
                }
                self.src = &start[n + 1..];
                return Ok(&start[..n]);
            }
            n += 1;
        }
        Err("Unclosed STEP text.".into())
    }
    fn value(&mut self, depth: usize) -> Result<Value<'a>> {
        self.spend()?;
        self.space()?;
        use Value::*;
        match self.src.first().copied() {
            Some(b'#') => self.id().map(Ref),
            Some(b'(') => self.args(depth).map(List),
            Some(b'$') => {
                self.src = &self.src[1..];
                Ok(Absent)
            }
            Some(b'*') => {
                self.src = &self.src[1..];
                Ok(Derived)
            }
            Some(b'\'') => self.quoted(b'\'').map(Str),
            Some(b'"') => self.quoted(b'"').map(|_| Binary),
            Some(b'.') if self.src.get(1).is_some_and(u8::is_ascii_uppercase) => {
                self.src = &self.src[1..];
                let word = self.name()?;
                self.require(b".")?;
                Ok(Enum(word))
            }
            Some(b'0'..=b'9' | b'+' | b'-' | b'.') => {
                let word = self.word(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'E' | b'e'))?;
                word.parse::<f64>().ok().filter(|v| v.is_finite()).map(Number).ok_or("Invalid STEP number.".into())
            }
            Some(b'A'..=b'Z' | b'_') => self.record(depth).map(Typed),
            _ => Err("Unknown or incomplete STEP parameter.".into()),
        }
    }
}
