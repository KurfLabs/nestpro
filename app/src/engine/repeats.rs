//! RP1–RP5. A drawing belongs to a part, demand belongs to the current order.
//! A setup is a snapshot. Publishing never mutates a job that used an older one.
use super::{contours, material};
use crate::library::{Kind, Library, ProductFile, Record, SaveTo};
use crate::nest::{Part, SheetSpec};
use crate::settings::Machine;
use crate::shared::Saved;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub type Links = BTreeMap<String, Link>;
pub type Key = (u64, u64); // product, setup

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Process {
    pub material: String,
    pub machine: String,
    pub cutting: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub gas: String,
    pub thickness: String,
}

impl Process {
    pub fn new(spec: &SheetSpec, m: &Machine) -> Self {
        Self {
            material: material::name_or(spec.material, ""),
            thickness: spec.thickness.to_string(),
            machine: m.name.clone(),
            cutting: format!("{:?} / {:?} / {:?}", spec.machine, m.kind, spec.kerf),
            gas: spec.gas.or_else(|| m.gas()).map_or("", |g| g.name()).into(),
        }
    }
    pub fn label(&self) -> String {
        let mut label = format!("{} · {} mm", self.material, self.thickness);
        for field in [&self.machine, &self.gas] {
            if !field.is_empty() {
                label.push_str(" · ");
                label.push_str(field);
            }
        }
        label
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub item: String,
    pub reference: String,
    pub description: String,
    pub job: String,
    pub customer: String,
    // Keep a signature of the marking instructions, never copy old order notes into a job.
    pub requirements: String,
    pub uncertain: bool,
}

fn digest(data: impl Serialize) -> String {
    Sha256::digest(serde_json::to_vec(&data).expect("part data")).iter().map(|b| format!("{b:02x}")).collect()
}

impl Source {
    pub fn new(p: &Part, job: &str) -> Self {
        let mut source = Self { reference: p.name.clone(), job: job.into(), ..Default::default() };
        if let Some(first) = p.erp.first() {
            source.customer = first.customer.clone();
            source.item = format!("{}:{}", first.provider.name(), first.item_id);
            source.uncertain = first.item_id.is_empty()
                || p.erp.iter().any(|d| d.item_id != first.item_id || d.provider != first.provider || d.customer != first.customer);
            let mut notes = p
                .erp
                .iter()
                .map(|d| {
                    let o = &d.order;
                    digest((&o.job_notes, &o.routing_notes, &o.instructions, &o.line_notes, &o.customer_part, &o.line_fields))
                })
                .collect::<Vec<_>>();
            notes.sort();
            notes.dedup();
            source.uncertain |= notes.len() != 1;
            source.requirements = digest(notes);
        }
        source
    }
    fn same_item(&self, other: &Self) -> bool {
        self.item == other.item && self.reference == other.reference && self.customer == other.customer
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Draft,
    Ready,
    Legacy,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Setup {
    pub number: u64,
    pub state: State,
    pub source: Source,
    pub process: Process,
    pub saved: Option<Saved>,
    pub part: Part,
}

impl Setup {
    pub fn legacy(p: &ProductFile) -> Self {
        Self {
            number: p.revision,
            state: State::Legacy,
            source: Source::new(&p.part, &p.folder),
            saved: p.saved.clone(),
            part: p.part.clone(),
            process: Process {
                material: material::name_or(p.material, &p.material_name),
                thickness: p.thickness.to_string(),
                machine: String::new(),
                cutting: String::new(),
                gas: String::new(),
            },
        }
    }
    pub fn matches(&self, q: &str) -> bool {
        let text = format!(
            "{} {} {} {} {} {} {} {:?} {}",
            self.part.name,
            self.source.description,
            self.source.reference,
            self.source.job,
            self.source.customer,
            self.process.label(),
            self.process.cutting,
            self.state,
            self.source.item
        )
        .to_lowercase();
        q.to_lowercase().split_whitespace().all(|w| text.contains(w))
    }
}

pub fn history(p: &ProductFile) -> Vec<Setup> {
    if p.setups.is_empty() { vec![Setup::legacy(p)] } else { p.setups.clone() }
}

#[derive(Clone)]
pub struct Row {
    pub record: Record,
    pub setup: Setup,
    pub latest: bool,
}

impl Row {
    pub fn key(&self) -> Key {
        (self.record.id, self.setup.number)
    }
}

pub fn catalogue(lib: &Library) -> Result<Vec<Row>, String> {
    let mut rows = vec![];
    let generation = lib.restore_generation();
    for entry in lib.entries().into_iter().filter(|e| e.kind == Kind::Product) {
        let p = lib.load_product(entry.id)?;
        let record = Record { id: entry.id, revision: p.revision, restore: generation };
        let versions = history(&p);
        for (i, s) in versions.iter().enumerate().rev() {
            let latest = !versions[i + 1..].iter().any(|other| {
                other.state == State::Legacy || (other.process == s.process && other.source.same_item(&s.source) && (other.state == s.state || s.state == State::Draft))
            });
            rows.push(Row { record, setup: s.clone(), latest });
        }
    }
    rows.sort_by_key(|r| std::cmp::Reverse((r.setup.saved.as_ref().map(|v| v.at), r.record.id, r.setup.number)));
    Ok(rows)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub record: Option<Record>,
    pub base: Option<Key>,
    pub compare: Option<Key>,
    pub source: Source,
    pub process: Process,
    pub status: String,
    pub review: bool,
    pub draft: bool,
    pub local: bool,
    baseline: String,
}

fn fingerprint(p: &Part) -> String {
    let plain = (&p.tech, &p.custom, &p.texts, p.w, p.h, p.shape);
    // Without bevels as it always was, so links saved before them still match.
    if p.bevels.is_empty() { digest(plain) } else { digest((plain, &p.bevels)) }
}

impl Link {
    pub fn changed(&self, p: &Part, process: &Process) -> bool {
        !self.local && (&self.process != process || self.baseline != fingerprint(p))
    }
    pub fn keep(&mut self) {
        self.local = true;
        self.draft = false;
        self.review = false;
        self.status = "Job only".into();
    }
}

fn same_drawing(a: &Part, b: &Part) -> bool {
    if a.w != b.w || a.h != b.h || a.texts != b.texts || a.shape != b.shape {
        return false;
    }
    let (x, y) = (contours::list(a), contours::list(b));
    x.len() == y.len() && x.iter().zip(&y).all(|(c, d)| c.pts == d.pts && c.closed == d.closed && c.state == d.state)
}

fn family(s: &str) -> &str {
    s.rsplit_once(" rev ").map_or(s, |(base, _)| base)
}

/// In order of preference. A draft cannot hide a conflict with a published
/// version. The display text is separate from the decision to reuse.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Match {
    New,
    Similar,
    Draft,
    Revision,
    Drawing,
    Process,
    Instructions,
    Ready,
}

impl Match {
    fn label(self) -> &'static str {
        match self {
            Self::New => "New drawing",
            Self::Similar => "Similar drawing",
            Self::Draft => "Draft",
            Self::Revision => "Check revision or item",
            Self::Drawing => "Drawing changed",
            Self::Process => "Check material or machine",
            Self::Instructions => "Check order instructions",
            Self::Ready => "Setup reused",
        }
    }
}

/// A re-export can reorder holes and reverse paths. This broader check is
/// only a suggestion. Never move a lead based on approximate geometry.
fn similar(a: &Part, b: &Part) -> bool {
    if a.w != b.w || a.h != b.h {
        return false;
    }
    let x = contours::list(a);
    let mut y = contours::list(b);
    if x.len() != y.len() {
        return false;
    }
    for c in &x {
        let Some(i) = y
            .iter()
            .position(|d| c.state == d.state && crate::nest::bbox_of(&c.pts) == crate::nest::bbox_of(&d.pts) && contours::same_shape(c, d))
        else {
            return false;
        };
        y.swap_remove(i);
    }
    true
}

/// RP2: only an exact match may bring in programming without a decision.
fn find<'a>(rows: &'a [Row], p: &Part, src: &Source, process: &Process) -> (Option<&'a Row>, Match) {
    let mut best = (None, Match::New);
    for row in rows.iter().filter(|r| r.latest) {
        let s = &row.setup;
        let reason = if src.same_item(&s.source) && p.name == s.part.name {
            if !same_drawing(p, &s.part) {
                Match::Drawing
            } else if &s.process != process {
                Match::Process
            } else if s.state != State::Ready {
                Match::Draft
            } else if src.uncertain
                || s.source.uncertain
                || src.requirements != s.source.requirements
                || process.material.is_empty()
                || process.machine.is_empty()
            {
                Match::Instructions
            } else {
                Match::Ready
            }
        } else if (!src.item.is_empty() && src.item == s.source.item) || family(&s.source.reference) == family(&src.reference) {
            Match::Revision
        } else if best.1 == Match::New && similar(p, &s.part) {
            Match::Similar
        } else {
            continue;
        };
        if reason > best.1 {
            best = (Some(row), reason);
        }
        if reason == Match::Ready {
            break;
        }
    }
    best
}

/// A drawing made before setup links can be published after comparing it
/// with the current record. Never advance a stale job's read revision here.
pub fn adopt(links: &mut Links, row: &Row, part: &Part, process: &Process, job: &str) -> Result<(), String> {
    if row.setup.part.name != part.name || row.setup.number != row.record.revision {
        return Err("Compare the newest setup for this reference first.".into());
    }
    links.entry(part.name.clone()).or_insert_with(|| Link {
        record: Some(row.record),
        base: Some(row.key()),
        compare: None,
        source: Source::new(part, job),
        process: process.clone(),
        status: "Check setup".into(),
        review: true,
        draft: false,
        local: false,
        baseline: fingerprint(part),
    });
    Ok(())
}

pub fn save(lib: &Library, links: &mut Links, part: &Part, spec: &SheetSpec, m: &Machine, job: &str, ready: bool) -> Result<Key, String> {
    let process = Process::new(spec, m);
    if process.material.is_empty() || spec.thickness <= 0.0 {
        return Err("Choose a material and thickness first.".into());
    }
    let _guard = lib.lock()?;
    let old = links.get(&part.name);
    let current = lib.find_product(&part.name);
    let to = match (current, old.and_then(|l| l.record)) {
        (None, None) => SaveTo::New,
        (Some(id), Some(r)) if r.id == id => SaveTo::Read(r),
        _ => return Err("The Library reference changed. Compare the current setup before saving.".into()),
    };
    let mut source = Source::new(part, job);
    if let Some(link) = old {
        source.reference = link.source.reference.clone();
        source.description = link.source.description.clone();
        if part.erp.is_empty() && !link.source.item.is_empty() {
            source = link.source.clone();
        }
        source.uncertain |= link.source.uncertain;
    }
    let mut clean = part.clone();
    clean.erp.clear();
    clean.qty = 1;
    clean.group.clear();
    let state = if ready { State::Ready } else { State::Draft };
    let setup = Setup { number: 0, part: clean.clone(), source: source.clone(), process: process.clone(), state, saved: None };
    let rec = lib
        .write_product(&clean, job, (spec.material, &process.material), spec.thickness, to, Some(setup))
        .map_err(|e| e.words(&lib.clock))?;
    let key = (rec.id, rec.revision);
    let mut link = old.cloned().unwrap_or_else(|| Link {
        record: None,
        base: None,
        compare: None,
        source: source.clone(),
        process: process.clone(),
        status: String::new(),
        review: false,
        draft: true,
        local: false,
        baseline: String::new(),
    });
    link.record = Some(rec);
    link.source = source;
    link.process = process;
    link.draft = !ready;
    link.local = false;
    if ready || !link.review {
        link.status = if ready { "Ready for repeats" } else { "Draft saved" }.into();
        link.review = false;
    }
    link.baseline = fingerprint(part);
    if ready {
        link.compare = None;
    }
    link.base = Some(key);
    links.insert(part.name.clone(), link);
    Ok(key)
}

pub struct Batch<'a> {
    pub lib: &'a Library,
    pub spec: &'a SheetSpec,
    pub machine: &'a Machine,
    pub job: &'a str,
    pub write: bool,
}

impl Batch<'_> {
    pub fn import(
        &self,
        parts: &mut [Part],
        first: usize,
        links: &mut Links,
        sources: &BTreeMap<String, Source>,
    ) -> Result<String, String> {
        let rows = catalogue(self.lib)?;
        let process = Process::new(self.spec, self.machine);
        let mut counts = BTreeMap::<String, usize>::new();
        let mut names = BTreeMap::new();
        for p in parts.iter() {
            *names.entry(p.name.clone()).or_insert(0) += 1;
        }
        for part in &mut parts[first..] {
            if names[&part.name] > 1 {
                links.remove(&part.name);
                *counts.entry("Duplicate references — rename first".into()).or_default() += 1;
                continue;
            }
            let src = sources.get(&part.name).cloned().unwrap_or_else(|| Source::new(part, self.job));
            let (hit, why) = find(&rows, part, &src, &process);
            let reused = why == Match::Ready;
            if reused {
                transfer(&hit.unwrap().setup.part, part, true)?;
            }
            let existing = rows.iter().find(|r| r.setup.part.name == part.name);
            let base = hit.map(Row::key);
            let review = hit.is_some()
                && !reused
                && why != Match::Similar
                && (why != Match::Draft || rows.iter().any(|r| r.setup.part.name == part.name && r.setup.state == State::Ready));
            let link = Link {
                record: existing.map(|r| r.record),
                base,
                compare: if reused { None } else { base },
                source: src,
                process: process.clone(),
                status: why.label().into(),
                review,
                draft: self.write && why == Match::Draft,
                local: false,
                baseline: fingerprint(part),
            };
            links.insert(part.name.clone(), link);
            let mut status = why.label().to_string();
            if self.write && !reused && why != Match::Draft {
                match save(self.lib, links, part, self.spec, self.machine, self.job, false) {
                    Ok(_) => {
                        if hit.is_none() {
                            status = "Draft saved".into();
                        } else {
                            links.get_mut(&part.name).unwrap().status = why.label().into();
                        }
                    }
                    Err(e) => {
                        status = format!("Draft not saved · {e}");
                        links.get_mut(&part.name).unwrap().status = status.clone();
                    }
                }
            }
            *counts.entry(status).or_default() += 1;
        }
        Ok(counts.into_iter().map(|(k, v)| format!("{k} × {v}")).collect::<Vec<_>>().join(" · "))
    }
}

pub fn pending(parts: &[Part], links: &Links) -> Option<String> {
    let names = parts.iter().filter(|p| links.get(&p.name).is_some_and(|l| l.review)).map(|p| p.name.as_str()).collect::<Vec<_>>();
    (!names.is_empty())
        .then(|| format!("Check {} in Part Library before nesting. Choose Use for repeats or This job only.", names.join(", ")))
}

/// Compare in part coordinates. Equal-sized holes in different places are different.
/// A contour with ambiguous correspondence may never inherit a pick.
#[derive(Serialize)]
pub struct Diff {
    pub removed: Vec<usize>,
    pub added: Vec<usize>,
    pub unchanged: Vec<(usize, usize)>,
    pub text_changed: bool,
    pub technology_changed: bool,
}

pub fn compare(old: &Part, new: &Part) -> Diff {
    let a = contours::list(old);
    let b = contours::list(new);
    let mut used = vec![false; b.len()];
    let mut diff = Diff {
        removed: vec![],
        added: vec![],
        unchanged: vec![],
        text_changed: old.texts != new.texts,
        technology_changed: old.tech != new.tech
            || old.bevels != new.bevels
            || old.custom.as_ref().map_or(&[][..], |g| g.hand_order.as_slice())
                != new.custom.as_ref().map_or(&[][..], |g| g.hand_order.as_slice()),
    };
    for (i, c) in a.iter().enumerate() {
        let matches = |j: usize| {
            c.pts == b[j].pts && c.state == b[j].state && c.closed == b[j].closed && contours::kind(&a, i) == contours::kind(&b, j)
        };
        let mut same = (0..b.len()).filter(|&j| !used[j] && matches(j));
        if let Some(j) = same.next()
            && same.next().is_none()
        {
            diff.unchanged.push((i, j));
            diff.technology_changed |= c.quality != b[j].quality;
            used[j] = true;
        } else {
            diff.removed.push(i);
        }
    }
    diff.added = (0..b.len()).filter(|&i| !used[i]).collect();
    diff
}

/// RP5: keep job geometry, text and orders. Partial transfers drop all part-wide
/// settings and cut order. Only explicit picks and quality on unchanged paths move.
fn transfer(old: &Part, new: &mut Part, exact: bool) -> Result<(), String> {
    if exact {
        if !same_drawing(old, new) {
            return Err("The drawings differ. Compare contours first.".into());
        }
        new.tech = old.tech;
        new.bevels = old.bevels.clone();
        if let (Some(from), Some(to)) = (&old.custom, &mut new.custom) {
            let g = std::sync::Arc::make_mut(to);
            g.hand_order = from.hand_order.clone();
            if !from.contours.is_empty() {
                g.contours = from.contours.clone();
            }
        }
        return Ok(());
    }
    let diff = compare(old, new);
    let a = contours::list(old);
    let mut b = contours::list(new);
    let ac = crate::dxf::cut_order(&a);
    let bc = crate::dxf::cut_order(&b);
    let mut moved = vec![None; ac.len()];
    for (i, j) in diff.unchanged {
        b[j].quality = a[i].quality;
        if let Some(k) = ac.iter().position(|x| *x == i) {
            moved[k] = bc.iter().position(|x| *x == j).filter(|&n| n <= u8::MAX as usize);
        }
    }
    if !moved.iter().any(Option::is_some) {
        return Err("No unchanged cut contour. Program this drawing separately.".into());
    }
    if let Some(g) = &mut new.custom {
        std::sync::Arc::make_mut(g).contours = b;
    }
    // BEV1: one whose edge the new drawing no longer has stops the program
    // until it is set again; it is never dropped without a word.
    if new.bevels.is_empty() {
        new.bevels = old.bevels.clone();
    }
    if let Some(t) = old.tech {
        let mut next = new.tech.unwrap_or_default();
        let index = |i: u8| moved.get(i as usize).copied().flatten().map(|j| j as u8);
        let follow = |s: Option<(u8, crate::nest::P)>| s.and_then(|(i, p)| Some((index(i)?, p)));
        next.starts = t.starts.map(follow);
        next.joint_picks = t.joint_picks.map(follow);
        next.joint_features = t.joint_features;
        next.shred.picks = t.shred.picks;
        next.move_joint_features(&moved);
        next.lead_edits =
            t.lead_edits.map(|e| e.and_then(|e| Some(crate::nest::LeadEdit { contour: index(e.contour)?, same: false, ..e })));
        new.tech = Some(next);
    }
    Ok(())
}

pub fn apply(row: &Row, p: &mut Part, process: &Process, links: &mut Links) -> Result<(), String> {
    if !links.contains_key(&p.name) {
        return Err("Save a draft for this drawing before transferring technology.".into());
    }
    if &row.setup.process != process {
        return Err("Choose a setup for this material, thickness, machine and gas.".into());
    }
    let exact = same_drawing(&row.setup.part, p);
    transfer(&row.setup.part, p, exact)?;
    if let Some(link) = links.get_mut(&p.name) {
        link.compare = Some(row.key());
        link.draft = false;
        link.review = true;
        link.local = false;
        link.status = "Check transferred setup".into();
    }
    Ok(())
}

/// Keep the old quick picker for older parts. For versioned parts use the
/// current compatible setup or flag the drawing for manual review.
pub fn quick(pf: &ProductFile, record: Record, process: &Process, links: &mut Links) -> Part {
    if pf.setups.iter().rev().find(|s|s.state!=State::Draft).is_some_and(|s|s.state==State::Legacy) || pf.setups.is_empty() {
        return pf.part.clone();
    }
    let setup = pf
        .setups
        .iter()
        .rev()
        .find(|s| s.state == State::Ready && &s.process == process && same_drawing(&s.part, &pf.part))
        .or_else(|| pf.setups.iter().rev().find(|s| s.state != State::Draft))
        .unwrap_or_else(|| pf.setups.last().unwrap());
    let mut part = setup.part.clone();
    let key = (record.id, setup.number);
    let review = setup.state != State::Ready || &setup.process != process;
    if review {
        clear_programming(&mut part);
    }
    links.insert(
        part.name.clone(),
        Link {
            record: Some(record),
            base: Some(key),
            compare: None,
            source: setup.source.clone(),
            process: process.clone(),
            status: if review { "Check setup" } else { "Setup reused" }.into(),
            review,
            draft: false,
            local: false,
            baseline: fingerprint(&part),
        },
    );
    part
}

fn clear_programming(p: &mut Part) {
    p.tech = None;
    if let Some(g) = &mut p.custom {
        let geo = std::sync::Arc::make_mut(g);
        geo.hand_order.clear();
        for c in &mut geo.contours {
            c.quality = None;
        }
    }
}

/// Validate the entire pick list before appending any part.
pub fn pick(
    rows: &[Row],
    items: &BTreeMap<Key, u32>,
    process: &Process,
    parts: &mut Vec<Part>,
    links: &mut Links,
) -> Result<usize, String> {
    let mut selected = vec![];
    let mut names = parts.iter().map(|p| p.name.clone()).collect::<std::collections::BTreeSet<_>>();
    for (key, qty) in items.iter().filter(|(_, n)| **n > 0) {
        let row = rows.iter().find(|r| r.key() == *key).ok_or("Setup changed. Refresh Part Library and pick again.")?;
        let s = &row.setup;
        if !names.insert(s.part.name.clone()) {
            return Err(format!("{} is already selected or in this job. Change its quantity instead.", s.part.name));
        }
        if s.process.material != process.material || s.process.thickness != process.thickness {
            return Err(format!("{} needs {} mm {}. Open a matching job.", s.part.name, s.process.thickness, s.process.material));
        }
        let mut p = s.part.clone();
        p.erp.clear();
        p.group.clear();
        p.qty = *qty;
        p.color = super::next_color(parts) + selected.len();
        let review = &s.process != process || s.state != State::Ready;
        // A manually picked legacy part has no machine metadata. Keep
        // its work visible for explicit review, never use it automatically.
        if &s.process != process && s.state != State::Legacy {
            clear_programming(&mut p);
        }
        let link = Link {
            record: Some(row.record),
            base: Some(*key),
            compare: None,
            process: process.clone(),
            source: s.source.clone(),
            status: if review { "Check setup" } else { "Setup reused" }.into(),
            review,
            draft: false,
            local: false,
            baseline: fingerprint(&p),
        };
        selected.push((p, link));
    }
    let n = selected.len();
    if n == 0 {
        return Err("Enter a quantity for at least one part.".into());
    }
    for (p, l) in selected {
        links.insert(p.name.clone(), l);
        parts.push(p);
    }
    Ok(n)
}

/// RP4: repeat quantities from saved jobs. Only use the setup actually in
/// that job. A job-only edit must never be mistaken for the Library copy.
#[derive(Clone, Serialize)]
pub struct Previous {
    pub name: String,
    pub saved: u64,
    pub parts: Vec<(Key, u32)>,
    pub omitted: usize,
}

pub fn previous(lib: &Library, rows: &[Row]) -> Result<Vec<Previous>, String> {
    let mut jobs = vec![];
    for entry in lib.entries().into_iter().filter(|e| e.kind == Kind::Job) {
        let j = lib.load_job(entry.id)?;
        let mut items = vec![];
        for p in &j.parts {
            let Some(link) = j.repeats.get(&p.name) else { continue };
            let Some(key) = link.base else { continue };
            if link.review || link.local || link.baseline != fingerprint(p) || p.qty == 0 || p.qty > 99999 {
                continue;
            }
            if rows.iter().any(|r| {
                r.key() == key
                    && r.setup.state == State::Ready
                    && r.setup.part.name == p.name
                    && fingerprint(&r.setup.part) == link.baseline
            }) {
                items.push((key, p.qty));
            }
        }
        if !items.is_empty() {
            jobs.push(Previous { name: j.name, saved: entry.updated, omitted: j.parts.len() - items.len(), parts: items });
        }
    }
    jobs.sort_by_key(|j| std::cmp::Reverse(j.saved));
    Ok(jobs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeat_job_keeps_its_bevels_and_says_when_an_edge_is_gone() {
        use crate::engine::bevel::{self, Wider};
        let geo = |r: f64| crate::dxf::CustomGeo {
            w: 100.0,
            h: 50.0,
            outline: vec![[0., 0.], [100., 0.], [100., 50.], [0., 50.]],
            holes: vec![crate::nest::circle(50., 25., r, 32)],
            ..Default::default()
        };
        let mut old = Part::from_geo("DEMO-A".into(), geo(10.0), 1, 0);
        bevel::set(&mut old, 0, None, 45.0, Wider::Top).unwrap();
        bevel::set(&mut old, 1, None, 30.0, Wider::Top).unwrap();
        // The same drawing takes them as they are, and counts as changed until then.
        let mut new = Part::from_geo("DEMO-A".into(), geo(10.0), 1, 0);
        assert!(compare(&old, &new).technology_changed && fingerprint(&old) != fingerprint(&new));
        transfer(&old, &mut new, true).unwrap();
        assert_eq!(new.bevels, old.bevels);
        // A new revision with a bigger hole: the outside keeps its bevel, the
        // hole's is told as lost, not dropped.
        let mut new = Part::from_geo("DEMO-A rev B".into(), geo(12.0), 1, 0);
        transfer(&old, &mut new, false).unwrap();
        assert_eq!((new.bevels.len(), bevel::lost(&new)), (2, 1));
    }

    #[test]
    fn carry_only_picks_on_unchanged_contours_even_when_holes_change_order() {
        let mut g = crate::dxf::CustomGeo {
            w: 100.0,
            h: 50.0,
            outline: vec![[0., 0.], [100., 0.], [100., 50.], [0., 50.]],
            holes: vec![crate::nest::circle(20., 20., 5., 32), crate::nest::circle(75., 20., 5., 32)],
            ..Default::default()
        };
        let mut old = Part::from_geo("DEMO-A".into(), g.clone(), 1, 0);
        let mut tech = crate::nest::PartTech { lead_in: 9.0, ..Default::default() };
        tech.starts[0] = Some((0, [25., 20.]));
        tech.starts[1] = Some((1, [80., 20.]));
        old.tech = Some(tech);
        g.holes.reverse();
        let mut new = Part::from_geo("DEMO-B".into(), g.clone(), 1, 0);
        assert!(similar(&old, &new));
        assert!(!same_drawing(&old, &new));
        g.holes[1] = crate::nest::circle(30., 20., 5., 32);
        new.custom = Some(std::sync::Arc::new(g));
        assert!(!similar(&old, &new));
        transfer(&old, &mut new, false).unwrap();
        let updated = new.tech.unwrap();
        assert_eq!(updated.starts[0], None);
        assert_eq!(updated.starts[1], Some((0, [80., 20.])));
        assert_eq!(updated.lead_in, crate::nest::PartTech::default().lead_in);
    }
}
