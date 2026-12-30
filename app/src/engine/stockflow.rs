//! The sheet stock's part in a job, shared by the window and the agent
//! operations: which stock sheets Do All takes and in what order (SS4–SS7,
//! SS12), taking sheets from stock and giving them back as a job's nestings
//! change (SS10, SS11), and storing the remnants its remnant lines leave (RE1).
//! The stock itself (items, counters, file) is `crate::stock`.

use crate::cutoff::{CutKind, CutLine};
use crate::library::Library;
use crate::nest::{self, FormatSlot, NestResult, Part, Placed, SheetFormat, SheetPick, SheetSpec};
use crate::stock::{self, EffMode, Item, Stock, StockSettings};
use std::collections::BTreeMap;
use std::path::Path;

/// UX11, ST5: a change made from the shelf refers to the item on display.
/// An adjustment using the last sheet has the same effect as a deletion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InventoryEdit {
    Adjust(i32),
    Remove,
}

impl InventoryEdit {
    pub fn removes(self, item: &Item) -> bool {
        match self {
            Self::Adjust(delta) => item.qty.saturating_add(delta) <= 0,
            Self::Remove => true,
        }
    }

    /// Run inside Stock::update. A change by another PC could turn a
    /// reduction into a deletion or invalidate a pending confirmation.
    pub fn apply(self, stock: &mut Stock, shown: &Item) -> Result<(), String> {
        if stock.get(&shown.reference) != Some(shown) {
            return Err(format!("{} changed in stock. Check the refreshed list before trying again.", shown.reference));
        }
        match self {
            Self::Adjust(delta) => stock.change_qty(&shown.reference, delta),
            Self::Remove => {
                stock.delete(&shown.reference);
                Ok(())
            }
        }
    }
}

/// What nesting from stock needs to know besides the parts and the sheet.
pub struct StockUse<'a> {
    /// The library folder the stock file lives in.
    pub dir: std::path::PathBuf,
    /// The Do All / Sheet Remnants options.
    pub st: &'a StockSettings,
    /// What the job holds from stock as of its last save (counts as free
    /// again for this job, SS12).
    pub held: &'a BTreeMap<String, i32>,
    /// Stock references never to nest on (the remnants this job cut itself).
    pub exclude: Vec<String>,
}

/// The job's own sheet list as nesting slots (JS3, JS4), with a note for each
/// line left out. Without `u` (agents' `nest stock=off`) a stock line can't
/// be read and is left out.
pub fn list_slots(spec: &SheetSpec, u: Option<&StockUse>) -> (Vec<FormatSlot>, Vec<String>) {
    let (slots, notes, _) = list_slots_lines(spec, u);
    (slots, notes)
}

/// `list_slots`, with the list line (from 0) each slot is.
pub fn list_slots_lines(spec: &SheetSpec, u: Option<&StockUse>) -> (Vec<FormatSlot>, Vec<String>, Vec<usize>) {
    if spec.sheet_list.is_empty() {
        return (vec![], vec![], vec![]);
    }
    let none = BTreeMap::new();
    let needs_stock = spec.sheet_list.iter().any(|l| !l.stock_ref.is_empty());
    let stock = u.filter(|_| needs_stock).and_then(|u| Stock::load(&u.dir).ok());
    let st = u.map(|u| u.st.clone()).unwrap_or_default();
    let excl: Vec<String> = u.map(|u| u.exclude.clone()).unwrap_or_default();
    super::sheetlist::slots_lines(spec, stock.as_ref(), u.map_or(&none, |u| u.held), &st, &excl)
}

/// The sheets nesting may use, in the order it takes them (SS4–SS6, SS12):
/// stock items of the job's material and thickness — remnants first if set,
/// then by the chosen order — each with what's in stock plus what this job
/// already holds; then the job's sheet size when stock may run out. With a
/// size picked for the job, only the stock's sheets of that size (ST18).
/// None when stock isn't used or has nothing for this job.
/// The job's own sheet list comes first (JS3), and the stock's order offers
/// only what the list leaves of its items; with how many of the first slots
/// are the job's own list, and the list line each of those is.
fn stock_plan_lead(spec: &SheetSpec, u: &StockUse, exclude: &[String]) -> Option<(Vec<FormatSlot>, usize, Vec<usize>)> {
    let st = u.st;
    if !st.use_stock {
        return None;
    }
    let stock = Stock::load(&u.dir).ok()?;
    let (list, _, lines) = list_slots_lines(spec, Some(u));
    let lead = list.len();
    let items = only_picked(usable_items(&stock, spec, u, exclude), spec);
    if items.is_empty() {
        // Nothing in stock for this job: the job's sheet size only when the
        // options allow it, else no sheets (never a sheet that isn't there).
        return (!st.fallback_job_size).then_some((list, lead, lines));
    }
    let mut plan: Vec<FormatSlot> = items
        .iter()
        .map(|it| {
            let mut f = SheetFormat::from_stock(it);
            // A remnant is turned for the machine as it's loaded (RE26).
            if let Some(o) = f.outline.as_ref().filter(|_| f.remnant) {
                let o = stock::orient_for_machine(o, st.remnant_rotation, st.turn_over);
                (f.w, f.h) = o.size();
                f.outline = Some(o);
            }
            FormatSlot { format: f, qty: if st.allow_no_stock { None } else { Some(it.qty.max(0) as usize) }, open: false }
        })
        .collect();
    if st.fallback_job_size {
        plan.push(FormatSlot { format: SheetFormat::rect(spec.w, spec.h), qty: None, open: false });
    }
    super::sheetlist::take_from(&mut plan, &list);
    let mut all = list;
    all.extend(plan);
    Some((all, lead, lines))
}

/// The items Nest all may take when a size was picked for the job (ST18):
/// whole sheets of that size only; otherwise all of them.
fn only_picked(items: Vec<Item>, spec: &SheetSpec) -> Vec<Item> {
    if spec.pick != SheetPick::Size {
        return items;
    }
    items.into_iter().filter(|i| !i.kind.is_remnant() && spec.is_size(i.length, i.width)).collect()
}

/// The stock items Do All may take for this job, in the order it takes them
/// (SS4–SS6, SS12): each with what's in stock plus what this job already
/// holds; remnants first when the options say so.
fn usable_items(stock: &Stock, spec: &SheetSpec, u: &StockUse, exclude: &[String]) -> Vec<Item> {
    let st = u.st;
    let held = |r: &str| u.held.get(r).copied().unwrap_or(0);
    // What this job holds is available to it again (SS12).
    let mut s = stock.clone();
    for it in s.items.iter_mut() {
        it.qty = (it.qty + held(&it.reference)).min(stock::MAX_QTY);
    }
    let excl: Vec<String> = exclude.iter().chain(u.exclude.iter()).cloned().collect();
    let cands = s.candidates(spec.material, spec.thickness, &st.criteria, false, 1, st.allow_no_stock, &excl);
    let (rem, sht): (Vec<&Item>, Vec<&Item>) = cands.iter().partition(|i| i.kind.is_remnant());
    let order = |mut v: Vec<&Item>| -> Vec<Item> {
        let mut out = vec![];
        while let Some(n) = s.next_sheet(&v, st.order) {
            out.push(n.clone());
            v.retain(|i| i.reference != n.reference);
        }
        out
    };
    if st.remnants_first {
        order(rem).into_iter().chain(order(sht)).collect()
    } else {
        order(cands.clone())
    }
}

/// What Nest all will nest on, said before nesting (the Sheet tab's "Nest
/// on" line, the Home tab and agents' `nest-on`): the same choice `nest_all`
/// and `stock_plan_lead` make, so the job's typed sheet size is never shown as the
/// sheet when the stock will be used first.
#[derive(Clone, Debug, PartialEq)]
pub enum NestOnMode {
    /// From the stock, then the job's sheet size when it runs out (STK-10).
    StockThenSize,
    /// From the stock only: what doesn't fit stays unnested.
    StockOnly,
    /// The job's sheet size: the Do All options don't use the stock.
    StockOff,
    /// The job's sheet size: part groups nest in their own zones, without
    /// stock (STK-11).
    Grouped,
    /// The job's sheet size: the stock has nothing for this material and thickness.
    NoneInStock,
    /// Nothing: the stock has nothing for this job and the options don't fall
    /// back to the job's sheet size.
    NoSheets,
    /// The job's sheet size: the Library's stock can't be reached or read (LB11).
    Unreachable(String),
    /// The job's sheet size: this PC has no Library yet, so no stock.
    NoLibrary,
}

/// One stocked sheet size and how many of it Do All may take.
#[derive(Clone, Debug, PartialEq)]
pub struct StockSize {
    pub length: f64,
    pub width: f64,
    pub qty: i32,
}

/// What Nest all will nest on (see `NestOnMode`), with what the stock holds
/// for the job.
#[derive(Clone, Debug, PartialEq)]
pub struct NestOn {
    pub mode: NestOnMode,
    /// Sheets and remnants Do All may take (quantities; locked items and
    /// what the criteria leave out aren't counted).
    pub sheets: i32,
    pub remnants: i32,
    /// The stocked sheet sizes (not remnants), largest first — every size,
    /// also when one was picked, for the size list.
    pub sizes: Vec<StockSize>,
    /// A size was picked for the job (ST18): Nest all nests only on it, and
    /// `sheets` counts the stock's sheets of that size.
    pub picked: bool,
    /// Lines on the job's own sheet list, which Nest all fills first (JS3);
    /// 0 when it has none or groups nest in zones (which don't use it).
    pub listed: usize,
}

impl NestOn {
    /// The mode's key for agents.
    pub fn key(&self) -> &'static str {
        match self.mode {
            NestOnMode::StockThenSize => "stock-then-size",
            NestOnMode::StockOnly => "stock-only",
            NestOnMode::StockOff => "size-stock-off",
            NestOnMode::Grouped => "size-groups",
            NestOnMode::NoneInStock => "size-none-in-stock",
            NestOnMode::NoSheets => "nothing",
            NestOnMode::Unreachable(_) => "size-stock-unreachable",
            NestOnMode::NoLibrary => "size-no-library",
        }
    }

    /// Does the stock come first?
    pub fn from_stock(&self) -> bool {
        matches!(self.mode, NestOnMode::StockThenSize | NestOnMode::StockOnly)
    }

    /// Worth a warning colour: nothing to nest on, or the stock can't be read.
    pub fn warn(&self) -> bool {
        matches!(self.mode, NestOnMode::NoSheets | NestOnMode::Unreachable(_))
    }

    /// "14 sheets · 2 remnants" (what's in stock for the job).
    pub fn counts(&self) -> String {
        if self.picked {
            return format!("{} in stock", self.sheets);
        }
        counts_text(self.sheets, self.remnants)
    }

    /// One short line: where the sheets come from; `size` is the job's
    /// sheet size as shown ("78.74 × 39.37"). The job's own sheet list
    /// first, when it has one (JS3).
    pub fn line(&self, size: &str) -> String {
        self.then_list(self.line_rest(size))
    }

    /// "Job's sheet list (2), then …" when the job has one.
    fn then_list(&self, rest: String) -> String {
        if self.listed == 0 {
            return rest;
        }
        let mut c = rest.chars();
        let rest = c.next().map_or(String::new(), |f| f.to_lowercase().chain(c).collect());
        format!("Job's sheet list ({}), then {rest}", self.listed)
    }

    fn line_rest(&self, size: &str) -> String {
        if self.picked {
            match &self.mode {
                NestOnMode::StockThenSize => return format!("{size} only: {} first, then more", self.counts()),
                NestOnMode::StockOnly => return format!("{size} only, from stock ({})", self.counts()),
                NestOnMode::NoneInStock => return format!("{size} only (none in stock)"),
                NestOnMode::NoSheets => return format!("Nothing: no {size} in stock"),
                _ => {}
            }
        }
        match &self.mode {
            NestOnMode::StockThenSize => format!("Stock first ({}), then {size}", self.counts()),
            NestOnMode::StockOnly => format!("Stock only ({})", self.counts()),
            NestOnMode::StockOff => format!("{size} (stock not used)"),
            NestOnMode::Grouped => format!("{size} (groups don't use stock)"),
            NestOnMode::NoneInStock => format!("{size} (none in stock)"),
            NestOnMode::NoSheets => "Nothing: none in stock".into(),
            NestOnMode::Unreachable(_) => format!("{size} (stock not reachable)"),
            NestOnMode::NoLibrary => format!("{size} (no Library yet)"),
        }
    }

    /// Where Nest all goes after the job's own sheets and sheet list, one
    /// step per chip on the Nesting Explorer's "Nest all will use" bar
    /// (JS10): ["Stock (14 sheets)", "Job's size 78.74 × 39.37"].
    pub fn steps(&self, size: &str) -> Vec<String> {
        let job = format!("Job's size {size}");
        if self.picked {
            match &self.mode {
                NestOnMode::StockThenSize => return vec![format!("{size} from stock ({})", self.counts()), format!("More {size}")],
                NestOnMode::StockOnly => return vec![format!("{size} from stock ({})", self.counts())],
                NestOnMode::NoneInStock => return vec![format!("{size} (none in stock)")],
                NestOnMode::NoSheets => return vec![format!("Nothing: no {size} in stock")],
                _ => {}
            }
        }
        match &self.mode {
            NestOnMode::StockThenSize => vec![format!("Stock ({})", self.counts()), job],
            NestOnMode::StockOnly => vec![format!("Stock only ({})", self.counts())],
            NestOnMode::Grouped => vec![format!("{job} (groups nest in zones)")],
            NestOnMode::NoSheets => vec!["Nothing: none in stock".into()],
            NestOnMode::Unreachable(_) => vec![format!("{job} (stock not reachable)")],
            NestOnMode::StockOff | NestOnMode::NoneInStock | NestOnMode::NoLibrary => vec![job],
        }
    }

    /// Shorter, for the Home tab: "From stock: 14 sheets", or "78.74 × 39.37 in sheet".
    pub fn short(&self, size: &str) -> String {
        self.then_list(self.short_rest(size))
    }

    fn short_rest(&self, size: &str) -> String {
        if self.picked {
            match &self.mode {
                NestOnMode::StockThenSize | NestOnMode::StockOnly => return format!("{size} sheet · {}", self.counts()),
                NestOnMode::NoSheets => return format!("No {size} in stock"),
                _ => {}
            }
        }
        match &self.mode {
            NestOnMode::StockThenSize | NestOnMode::StockOnly => format!("From stock: {}", self.counts()),
            NestOnMode::NoSheets => "None in stock".into(),
            NestOnMode::Unreachable(_) => "Stock not reachable".into(),
            _ => format!("{size} sheet"),
        }
    }

    /// Why, and what to change, in a sentence or two.
    pub fn explain(&self) -> String {
        let rest = self.explain_rest();
        if self.listed == 0 {
            return rest;
        }
        format!(
            "Nest all first fills the sheets on the job's own sheet list ({} line(s); counted lines in the order that wastes least, as the Do All options say; Nesting Explorer → + Sheet). Then: {rest}",
            self.listed
        )
    }

    fn explain_rest(&self) -> String {
        if self.picked {
            let back = "Pick \"Any size in stock\" in the size list ▾ on the Sheet tab to let Nest all take any size in stock again.";
            match &self.mode {
                NestOnMode::StockThenSize => {
                    return format!("This size was picked for the job, so Nest all nests only on it: the {} for this material and thickness first, then more of this size when they run out. {back}", self.counts());
                }
                NestOnMode::StockOnly => {
                    return format!("This size was picked for the job, so Nest all nests only on it, and only on the {} (the Do All options don't go on to sheets that aren't in stock): parts that don't fit stay unnested. {back}", self.counts());
                }
                NestOnMode::NoneInStock => return format!("This size was picked for the job, so Nest all nests only on it. None of it is in stock for this material and thickness. {back}"),
                NestOnMode::NoSheets => {
                    return format!("This size was picked for the job, but none of it is in stock for this material and thickness, and the Do All options don't go on to sheets that aren't in stock: add it to stock, pick a size that is, or turn that option on (Sheet stock → Options). {back}");
                }
                _ => {}
            }
        }
        match &self.mode {
            NestOnMode::StockThenSize => format!(
                "Nest all takes the sheets and remnants in stock for this material and thickness first ({}), then this job's sheet size when they run out. Change it in Sheet stock → Options.",
                self.counts()
            ),
            NestOnMode::StockOnly => format!(
                "Nest all uses only the sheets and remnants in stock for this material and thickness ({}); parts that don't fit on them stay unnested. Change it in Sheet stock → Options.",
                self.counts()
            ),
            NestOnMode::StockOff => "Nest all nests on this job's sheet size: the Do All options don't use the sheet stock (Sheet stock → Options).".into(),
            NestOnMode::Grouped => "With Group by attribute on and several groups, each group is nested in its own zone on this job's sheet size; the sheet stock isn't used.".into(),
            NestOnMode::NoneInStock => "Nothing in stock for this material and thickness, so Nest all nests on this job's sheet size.".into(),
            NestOnMode::NoSheets => "Nothing in stock for this material and thickness, and the Do All options don't fall back to the job's sheet size: add sheets to stock, or turn that option on (Sheet stock → Options).".into(),
            NestOnMode::Unreachable(e) => format!("Nest all would take sheets from stock, but the stock can't be read, so it nests on this job's sheet size. {e}"),
            NestOnMode::NoLibrary => format!("Nest all nests on this job's sheet size: {}", crate::library::unreachable(&crate::library::default_dir())),
        }
    }
}

/// What Nest all will nest on for this job (see `NestOn`). `grouped`: Group
/// by attribute is on and the parts have several groups. Reads the stock
/// file, so the window asks only when something changed.
/// MA23: how many sheets and remnants Nest all could take at the job's
/// thickness, for each material that has some (in the list's order): the
/// counts a Material ▾ shows beside each material, as `nest_on` counts them
/// for the job's own (what the job holds counts as free; locked items and
/// what the criteria leave out don't count; a picked size doesn't narrow
/// it). Nothing while the stock isn't used or can't be read, or while
/// `grouped` (Group by attribute nests several groups on the job's size, as
/// `nest_on`).
pub fn in_stock_by_material(spec: &SheetSpec, u: &StockUse, grouped: bool) -> Vec<(super::material::Id, i32)> {
    if grouped || !u.st.use_stock || crate::library::usable(&u.dir).is_err() {
        return vec![];
    }
    let Ok(stock) = Stock::load(&u.dir) else { return vec![] };
    super::material::ids()
        .into_iter()
        .filter_map(|m| {
            let s = SheetSpec { material: m, ..spec.clone() };
            let n: i32 = usable_items(&stock, &s, u, &[]).iter().map(|i| i.qty.max(0)).sum();
            (n > 0).then_some((m, n))
        })
        .collect()
}

pub fn nest_on(spec: &SheetSpec, u: &StockUse, grouped: bool) -> NestOn {
    let picked = spec.pick == SheetPick::Size;
    let listed = if grouped { 0 } else { spec.sheet_list.len() };
    let none = |mode| NestOn { mode, sheets: 0, remnants: 0, sizes: vec![], picked, listed };
    if grouped {
        return none(NestOnMode::Grouped);
    }
    if !u.st.use_stock {
        return none(NestOnMode::StockOff);
    }
    // This PC's own default folder that was never made: no stock yet, not a
    // share that's down.
    if u.dir == crate::library::default_dir() && !u.dir.is_dir() {
        return none(NestOnMode::NoLibrary);
    }
    if let Err(e) = crate::library::usable(&u.dir) {
        return none(NestOnMode::Unreachable(e));
    }
    let stock = match Stock::load(&u.dir) {
        Ok(s) => s,
        Err(e) => return none(NestOnMode::Unreachable(format!("The stock file can't be read: {e}"))),
    };
    let all = usable_items(&stock, spec, u, &[]);
    let mut sizes: Vec<StockSize> = vec![];
    for it in all.iter().filter(|i| !i.kind.is_remnant()) {
        let (l, w) = (it.length, it.width);
        match sizes.iter_mut().find(|s| (s.length - l).abs() < nest::SIZE_TOL && (s.width - w).abs() < nest::SIZE_TOL) {
            Some(s) => s.qty += it.qty.max(0),
            None => sizes.push(StockSize { length: l, width: w, qty: it.qty.max(0) }),
        }
    }
    sizes.sort_by(|a, b| (b.length * b.width).total_cmp(&(a.length * a.width)));
    let items = only_picked(all, spec);
    if items.is_empty() {
        return NestOn { sizes, ..none(if u.st.fallback_job_size { NestOnMode::NoneInStock } else { NestOnMode::NoSheets }) };
    }
    let (rem, sht): (Vec<&Item>, Vec<&Item>) = items.iter().partition(|i| i.kind.is_remnant());
    let count = |v: &[&Item]| v.iter().map(|i| i.qty.max(0)).sum::<i32>();
    NestOn {
        mode: if u.st.fallback_job_size { NestOnMode::StockThenSize } else { NestOnMode::StockOnly },
        sheets: count(&sht),
        remnants: count(&rem),
        sizes,
        picked,
        listed,
    }
}

/// One thickness of the job's material that the stock holds (STK-21), with
/// the sheets and remnants Do All may take at that thickness.
#[derive(Clone, Debug, PartialEq)]
pub struct StockThickness {
    pub thickness: f64,
    pub sheets: i32,
    pub remnants: i32,
}

impl StockThickness {
    /// "3 sheets · 1 remnant".
    pub fn counts(&self) -> String {
        counts_text(self.sheets, self.remnants)
    }
}

/// "14 sheets · 2 remnants", "1 sheet", "2 remnants".
fn counts_text(sheets: i32, remnants: i32) -> String {
    let n = |k: i32, one: &str, many: &str| format!("{k} {}", if k == 1 { one } else { many });
    match (sheets, remnants) {
        (s, 0) => n(s, "sheet", "sheets"),
        (0, r) => n(r, "remnant", "remnants"),
        (s, r) => format!("{} · {}", n(s, "sheet", "sheets"), n(r, "remnant", "remnants")),
    }
}

/// The thicknesses of the job's material in stock, thinnest first, each
/// counted as `nest_on` counts it (locked items and what the criteria leave
/// out aren't counted; what this job holds is). Empty when the Do All options
/// don't use the stock or it can't be read.
pub fn stock_thicknesses(spec: &SheetSpec, u: &StockUse) -> Vec<StockThickness> {
    if !u.st.use_stock || crate::library::usable(&u.dir).is_err() {
        return vec![];
    }
    let Ok(stock) = Stock::load(&u.dir) else { return vec![] };
    let mut ts: Vec<f64> = vec![];
    for it in stock.items.iter().filter(|i| i.material == spec.material) {
        if !ts.iter().any(|t| (t - it.thickness).abs() <= stock::TOL) {
            ts.push(it.thickness);
        }
    }
    ts.sort_by(f64::total_cmp);
    ts.into_iter()
        .filter_map(|t| {
            let items = usable_items(&stock, &SheetSpec { thickness: t, ..spec.clone() }, u, &[]);
            if items.is_empty() {
                return None;
            }
            let count = |rem: bool| items.iter().filter(|i| i.kind.is_remnant() == rem).map(|i| i.qty.max(0)).sum::<i32>();
            Some(StockThickness { thickness: t, sheets: count(false), remnants: count(true) })
        })
        .collect()
}

/// The stock thickness nearest the job's when the stock has none at the
/// job's own thickness but one within 2 % of it (at least 0.05 mm), e.g.
/// 11 ga (3.04 mm) for a job typed as 3 mm or 0.12 in (ST19). Offered, never
/// taken by itself: the thickness also picks the cutting technology.
pub fn near_stock(spec: &SheetSpec, u: &StockUse) -> Option<StockThickness> {
    nearest_stocked(&stock_thicknesses(spec, u), spec.thickness)
}

/// `near_stock` over a list `stock_thicknesses` already gave (the window
/// keeps one for the thickness list).
pub fn nearest_stocked(ts: &[StockThickness], thickness: f64) -> Option<StockThickness> {
    let off = |t: &StockThickness| (t.thickness - thickness).abs();
    if ts.iter().any(|t| off(t) <= stock::TOL) {
        return None;
    }
    let near = (thickness * 0.02).max(0.05);
    ts.iter().filter(|t| off(t) <= near).min_by(|a, b| off(a).total_cmp(&off(b))).cloned()
}

/// Said after Do All when it would have nested from the sheet stock but the
/// Library can't be reached (LB11): it nested on the job's sheet instead.
pub fn stock_unreachable_note(u: &StockUse) -> Option<String> {
    if !u.st.use_stock {
        return None;
    }
    crate::library::usable(&u.dir).err().map(|e| format!(" The sheet stock wasn't used: {e}"))
}

/// Nest from stock, dropping stock sheets below the minimum efficiency and
/// nesting again without them (SS7), with the Do All searches the options ask
/// for (ST13): the best sheet combination (each sheet used less than its
/// minimum efficiency is tried in the other sizes, UI22) and the best sheet
/// format (the whole job on each stocked size in turn, UI21), within the
/// maximum search time. None when stock isn't used or has nothing for this job.
/// `fixed`: how many lines at the head of the job's sheet list keep their
/// place (the empty sheets added by hand, JS8); with `best`, the counted
/// lines after them are taken in the order that wastes least (JS12). With
/// the order the list was taken in when it isn't the list's own.
pub fn nest_from_stock(parts: &[Part], spec: &SheetSpec, u: &StockUse, fixed: usize, best: bool) -> Option<(NestResult, Option<Vec<usize>>)> {
    let st = u.st;
    let start = std::time::Instant::now();
    let out_of_time = || start.elapsed().as_secs_f64() > st.max_seconds.max(1.0);
    let combo = st.best_combination.then_some(st.combination_min);
    let mut exclude: Vec<String> = vec![];
    // ST3: how many sheets of a stock item may still be used, once some of
    // its sheets were dropped for low efficiency (the ones kept).
    let mut caps: BTreeMap<String, usize> = BTreeMap::new();
    let mut res = None;
    // One nester for every pass and every format tried: they all nest the
    // same parts at the same gap and level.
    let mut nester: Option<nest::Nester> = None;
    // JS12: the order of the job's sheet list found in the first pass; the
    // later passes (SS7) keep it.
    let mut order: Option<Vec<usize>> = None;
    let mut taken: Option<Vec<usize>> = None;
    for _ in 0..8 {
        // SV6: nothing left in stock once the low sheets are dropped: the
        // last nesting is kept (never thrown away for none).
        let Some((mut plan, lead, lines)) = stock_plan_lead(spec, u, &exclude) else { break };
        for s in plan.iter_mut().skip(lead) {
            if let Some(&c) = caps.get(&s.format.stock_ref) {
                s.qty = Some(s.qty.map_or(c, |q| q.min(c)));
            }
        }
        if plan.iter().skip(lead).all(|s| s.qty == Some(0)) && res.is_some() {
            // Every other sheet is dropped too (only the job's own list is
            // left): keep the last nesting.
            break;
        }
        let nester = nester.get_or_insert_with(|| nest::Nester::new(parts, spec));
        let walls = list_walls(spec, &lines, fixed, best);
        let ((mut r, mut n_list), plan) = nest_list_best(nester, spec, &plan, &walls, lead, combo, st.equal_sheets, st.max_seconds, &mut order);
        let this_order = taken_order(order.as_deref(), &lines);
        if st.best_format {
            (r, n_list) = best_format(nester, spec, &plan, lead, combo, st.equal_sheets, (r, n_list), &out_of_time);
        }
        // The sheets from the job's own list are kept whatever their
        // efficiency (JS3); the stock's own after them may be dropped.
        let is_low = |s: &[Placed], f: &SheetFormat| !f.stock_ref.is_empty() && st.min_efficiency > 0.0 && !stock::keeps_sheet(used_area(parts, s, f, st.eff_mode), f.area_mm2(), st.min_efficiency);
        let stock_sheets = || r.sheets.iter().zip(&r.formats).skip(n_list);
        let low: Vec<String> = stock_sheets().filter(|(s, f)| is_low(s, f)).map(|(_, f)| f.stock_ref.clone()).collect();
        // ST3: the low sheet is dropped, not every sheet of its item: the
        // item keeps the sheets of it that were used well enough.
        let kept = |rf: &str| stock_sheets().filter(|(s, f)| f.stock_ref == rf && !is_low(s, f)).map(|(_, f)| f.runs()).sum::<usize>();
        let drops: Vec<(String, usize)> = low.iter().map(|rf| (rf.clone(), kept(rf))).collect();
        // SV6: a retry that places fewer parts than the nesting in hand isn't
        // taken: that nesting stays, its low sheet with it.
        if res.as_ref().is_some_and(|p: &NestResult| nest::pieces_on(&p.sheets, &p.formats) > nest::pieces_on(&r.sheets, &r.formats)) {
            break;
        }
        res = Some(r);
        taken = this_order;
        if low.is_empty() || out_of_time() {
            break;
        }
        for (rf, k) in drops {
            if k == 0 {
                exclude.push(rf);
            } else {
                caps.insert(rf, k);
            }
        }
    }
    res.map(|r| (r, taken))
}

/// The job's sheet list and then the job's sheet size, without the stock
/// (it isn't used, or has nothing for the job): the counted lines in the
/// order that wastes least when `best` (JS12). Returns the nesting and the
/// order the list was taken in when it isn't the list's own (line numbers
/// from 0).
pub fn nest_list_then_size(parts: &[Part], spec: &SheetSpec, u: Option<&StockUse>, fixed: usize, equal: bool, best: bool) -> (NestResult, Option<Vec<usize>>) {
    let (mut plan, _, lines) = list_slots_lines(spec, u);
    let lead = plan.len();
    plan.push(FormatSlot { format: SheetFormat::rect(spec.w, spec.h), qty: None, open: false });
    let secs = u.map_or_else(|| StockSettings::default().max_seconds, |u| u.st.max_seconds);
    let mut nester = nest::Nester::new(parts, spec);
    let walls = list_walls(spec, &lines, fixed, best);
    let mut order = None;
    let ((r, _), _) = nest_list_best(&mut nester, spec, &plan, &walls, lead, None, equal, secs, &mut order);
    (r, taken_order(order.as_deref(), &lines))
}

/// The list's order as line numbers when the search took another (JS12).
fn taken_order(order: Option<&[usize]>, lines: &[usize]) -> Option<Vec<usize>> {
    let o = order?;
    (o.iter().enumerate().any(|(i, &k)| i != k)).then(|| o.iter().filter_map(|&k| lines.get(k).copied()).collect())
}

/// For each slot of the job's sheet list (`lines`: the line each slot is),
/// does it keep its place in the JS12 search: one of the first `fixed` lines
/// (the empty sheets added by hand, JS8), a line with as many as needed (it
/// takes everything that fits it, and the lines after get what doesn't), a
/// remnant or drop from stock (used first, as the list has them). Every slot
/// keeps its place when `best` is off.
fn list_walls(spec: &SheetSpec, lines: &[usize], fixed: usize, best: bool) -> Vec<bool> {
    lines.iter().map(|&k| !best || k < fixed || spec.sheet_list.get(k).is_none_or(|l| l.qty.is_none() || l.remnant)).collect()
}

/// Most orders of the job's sheet list tried (JS12).
pub const MOST_LIST_ORDERS: usize = 8;

/// Share of the Do All search time the JS12 search may take.
pub const LIST_ORDER_SHARE: f64 = 1.0 / 3.0;

/// The orders of the job's sheet list to try (JS12), as slot numbers, the
/// list's own order first. A slot that is a wall (`walls`) keeps its place;
/// the others move only within their run between two walls. For each run
/// with two different sheets (size and shape; another stock item of the same
/// size is the same sheet): each of its sheets moved to the front, then the
/// run smallest sheet first and largest first. At most `MOST_LIST_ORDERS`.
fn list_orders(plan: &[FormatSlot], walls: &[bool], lead: usize) -> Vec<Vec<usize>> {
    let lead = lead.min(plan.len()).min(walls.len());
    let own: Vec<usize> = (0..lead).collect();
    let mut out = vec![own.clone()];
    let mut runs: Vec<std::ops::Range<usize>> = vec![];
    let mut at = 0;
    while at < lead {
        let start = at;
        while at < lead && !walls[at] {
            at += 1;
        }
        if at - start >= 2 {
            runs.push(start..at);
        }
        at += 1;
    }
    let sheet = |k: usize| (plan[k].format.w.to_bits(), plan[k].format.h.to_bits(), plan[k].format.outline.clone());
    for run in runs {
        if run.clone().all(|k| sheet(k) == sheet(run.start)) {
            continue;
        }
        let with = |mid: Vec<usize>| -> Vec<usize> { own[..run.start].iter().copied().chain(mid).chain(own[run.end..].iter().copied()).collect() };
        let mut tries: Vec<Vec<usize>> = vec![];
        for k in run.clone() {
            tries.push(with(std::iter::once(k).chain(run.clone().filter(|&j| j != k)).collect()));
        }
        let mut by_area: Vec<usize> = run.clone().collect();
        by_area.sort_by(|&a, &b| plan[a].format.area_mm2().total_cmp(&plan[b].format.area_mm2()));
        tries.push(with(by_area.clone()));
        by_area.reverse();
        tries.push(with(by_area));
        for t in tries {
            if !out.contains(&t) {
                out.push(t);
            }
        }
    }
    out.truncate(MOST_LIST_ORDERS);
    out
}

/// How good a try of the job's sheet list's order is (JS12): more pieces
/// placed (each sheet as often as it is cut), then less sheet area left
/// unused on the sheets used.
fn list_score(parts: &[Part], r: &NestResult) -> (usize, f64) {
    let net = |s: &[Placed]| s.iter().map(|p| parts[p.part].net_area()).sum::<f64>();
    let waste: f64 = r.sheets.iter().zip(&r.formats).map(|(s, f)| (f.area_mm2() - net(s)) * f.runs() as f64).sum();
    (nest::pieces_on(&r.sheets, &r.formats), waste)
}

/// JS12: the job's sheet list taken in the order that wastes least. The
/// list's own order is nested first, then each other order `list_orders`
/// gives, in full (`nest_list_first`); another order wins only by placing
/// more pieces, or as many with at least 1 mm² less unused, so the list's
/// own order wins a tie. The search takes at most
/// `LIST_ORDER_SHARE` of the Do All search time `secs`: an order isn't
/// started when the slowest try so far wouldn't end in time. `order`: the
/// order found before (kept across the passes of `nest_from_stock`), or None
/// to search; set to the order taken. Returns the result, how many of its
/// sheets are the list's, and the plan in that order.
#[allow(clippy::too_many_arguments)]
fn nest_list_best(nester: &mut nest::Nester, spec: &SheetSpec, plan: &[FormatSlot], walls: &[bool], lead: usize, combo: Option<f64>, equal: bool, secs: f64, order: &mut Option<Vec<usize>>) -> ((NestResult, usize), Vec<FormatSlot>) {
    let lead = lead.min(plan.len());
    let arrange = |o: &[usize]| -> Vec<FormatSlot> { o.iter().map(|&k| plan[k].clone()).chain(plan[lead..].iter().cloned()).collect() };
    let orders = match order.as_ref().filter(|o| o.len() == lead) {
        Some(o) => vec![o.clone()],
        None => list_orders(plan, walls, lead),
    };
    let budget = (secs * LIST_ORDER_SHARE).max(1.0);
    let start = std::time::Instant::now();
    let mut slowest = 0.0f64;
    let mut best: Option<((NestResult, usize), (usize, f64), Vec<usize>)> = None;
    for (i, o) in orders.into_iter().enumerate() {
        if i > 0 && start.elapsed().as_secs_f64() + slowest > budget {
            break;
        }
        let t0 = std::time::Instant::now();
        let p = arrange(&o);
        let t = nest_list_first(nester, spec, &p, lead, combo, equal);
        slowest = slowest.max(t0.elapsed().as_secs_f64());
        let sc = list_score(nester.parts(), &t.0);
        if best.as_ref().is_none_or(|b| sc.0 > b.1 .0 || (sc.0 == b.1 .0 && sc.1 < b.1 .1 - 1.0)) {
            best = Some((t, sc, o));
        }
    }
    let (r, _, o) = best.unwrap_or_else(|| ((NestResult::default(), 0), (0, 0.0), (0..lead).collect()));
    let p = arrange(&o);
    *order = Some(o);
    (r, p)
}

/// The plan's first `lead` slots are the job's own sheet list (JS3): they are
/// filled first, on their own, so no search (best combination) swaps a
/// listed sheet for another; what is left goes on the rest of the plan.
/// Returns the result and how many of its sheets are the list's. `equal`:
/// Deal with equal sheets (SR13).
fn nest_list_first(nester: &mut nest::Nester, spec: &SheetSpec, plan: &[FormatSlot], lead: usize, combo: Option<f64>, equal: bool) -> (NestResult, usize) {
    let qty: Vec<u32> = nester.parts().iter().map(|p| p.qty).collect();
    let lead = lead.min(plan.len());
    if lead == 0 {
        return (nester.plan(&qty, spec, plan, combo, equal), 0);
    }
    // The list's counted lines may count more sheets than one nesting makes:
    // each gets all it counts, the lines with as many as needed the usual
    // most together, then the lines after them have their turn.
    let mut r = nester.plan_list(&qty, spec, &plan[..lead], None, equal);
    let n = r.sheets.len();
    // SR1: a listed sheet cut several times takes its parts each time.
    let left: Vec<u32> = qty.iter().enumerate().map(|(i, &q)| q.saturating_sub(nest::placed_on(&r.sheets, &r.formats, i) as u32)).collect();
    if lead < plan.len() && left.iter().any(|&q| q > 0) {
        let rest = nester.plan(&left, spec, &plan[lead..], combo, equal);
        r.sheets.extend(rest.sheets);
        r.formats.extend(rest.formats);
        if r.method.is_empty() {
            r.method = rest.method;
        }
        r.tried = r.tried.max(rest.tried);
    }
    (r, n)
}

/// How good a whole-job result is for "best sheet format" (UI21): every part
/// placed first, then less waste (sheet area less part area, within 1 mm²),
/// then the higher worst-sheet efficiency.
fn format_score(parts: &[Part], r: &NestResult) -> (bool, f64, f64) {
    let need: usize = parts.iter().map(|p| p.qty as usize).sum();
    // SR14: a sheet cut several times counts each time.
    let placed: usize = nest::pieces_on(&r.sheets, &r.formats);
    let net = |s: &[Placed]| s.iter().map(|p| parts[p.part].net_area()).sum::<f64>();
    let waste: f64 = r.sheets.iter().zip(&r.formats).map(|(s, f)| (f.area_mm2() - net(s)) * f.runs() as f64).sum();
    let worst = r.sheets.iter().zip(&r.formats).map(|(s, f)| net(s) / f.area_mm2().max(1.0)).fold(1.0, f64::min);
    (placed >= need, -waste, worst)
}

fn format_better(a: &(bool, f64, f64), b: &(bool, f64, f64)) -> bool {
    (a.0 && !b.0) || (a.0 == b.0 && (a.1 > b.1 + 1.0 || ((a.1 - b.1).abs() <= 1.0 && a.2 > b.2)))
}

/// "Look for the best sheet format" (UI21): nest the whole job on each stocked
/// size (with the job's sheet after it when stock may run out) and keep the
/// best of those and `first` (the plan in stock order). Sizes not reached
/// before the time limit are skipped. The first `lead` slots are the job's
/// own sheet list: every try starts with them (JS3), and a stock size the
/// list took all of isn't tried. `equal`: Deal with equal sheets (SR13).
#[allow(clippy::too_many_arguments)]
fn best_format(nester: &mut nest::Nester, spec: &SheetSpec, plan: &[FormatSlot], lead: usize, combo: Option<f64>, equal: bool, first: (NestResult, usize), out_of_time: &dyn Fn() -> bool) -> (NestResult, usize) {
    let parts = nester.parts();
    let key = |f: &SheetFormat| (f.w, f.h, f.remnant);
    let (listed, plan) = plan.split_at(lead.min(plan.len()));
    let fallback = plan.last().filter(|s| s.format.stock_ref.is_empty()).cloned();
    let mut best_s = format_score(parts, &first.0);
    let mut best = first;
    let mut seen: Vec<(f64, f64, bool)> = vec![];
    for slot in plan.iter().filter(|s| !s.format.stock_ref.is_empty() && s.qty != Some(0)) {
        let k = key(&slot.format);
        if seen.contains(&k) || out_of_time() {
            continue;
        }
        seen.push(k);
        let mut only: Vec<FormatSlot> = listed.to_vec();
        only.extend(plan.iter().filter(|s| !s.format.stock_ref.is_empty() && key(&s.format) == k).cloned());
        only.extend(fallback.clone());
        let t = nest_list_first(nester, spec, &only, listed.len(), combo, equal);
        let s = format_score(parts, &t.0);
        if format_better(&s, &best_s) {
            best_s = s;
            best = t;
        }
    }
    best
}

/// "Used area" of a sheet the way the efficiency check counts it (SS7).
pub fn used_area(parts: &[Part], sheet: &[Placed], f: &SheetFormat, mode: EffMode) -> f64 {
    match mode {
        EffMode::RealArea => sheet.iter().map(|p| parts[p.part].net_area()).sum(),
        EffMode::ExternalArea => sheet.iter().map(|p| nest::area(&nest::placed_shape(parts, p).0).abs()).sum(),
        EffMode::RectangularArea => sheet.iter().map(|p| p.w * p.h).sum(),
        EffMode::PartsBox => {
            let mx = sheet.iter().map(|p| p.x + p.w).fold(0.0, f64::max).min(f.w);
            let my = sheet.iter().map(|p| p.y + p.h).fold(0.0, f64::max).min(f.h);
            mx * my
        }
    }
}

/// The stock sheets the nested sheets are, per reference (empty sheets too:
/// a sheet given to a nesting is taken, SS10), each as often as it is cut.
pub fn sheets_used(formats: &[SheetFormat], n_sheets: usize) -> BTreeMap<String, i32> {
    let mut used: BTreeMap<String, i32> = BTreeMap::new();
    for f in formats.iter().take(n_sheets) {
        if !f.stock_ref.is_empty() {
            // SR2: a sheet cut several times takes a stock sheet each time.
            *used.entry(f.stock_ref.clone()).or_default() += f.runs() as i32;
        }
    }
    used
}

/// Why a job's sheets weren't taken from stock.
#[derive(Clone, Debug, PartialEq)]
pub enum NotTaken {
    /// A sheet the job is nested on is gone: who took it and when (SV10).
    Gone(String),
    /// The stock couldn't be changed (missing sheet, busy Library…).
    Failed(String),
}

impl std::fmt::Display for NotTaken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotTaken::Gone(e) | NotTaken::Failed(e) => f.write_str(e),
        }
    }
}

/// Take the sheets the job now uses from stock and give back the ones it no
/// longer uses (SS10, SS11), bringing `held` up to date, as `lib`'s user and
/// PC (SV9). Returns a note ("" when nothing changed). Nothing changes when a
/// sheet it needs is gone; the refusal says who took it (SV10).
pub fn reconcile(lib: &Library, formats: &[SheetFormat], n_sheets: usize, held: &mut BTreeMap<String, i32>, allow_neg: bool) -> Result<String, NotTaken> {
    let used = sheets_used(formats, n_sheets);
    if &used == held {
        return Ok(String::new());
    }
    // Each reference once (one in both lists would otherwise move twice).
    let refs: std::collections::BTreeSet<String> = used.keys().chain(held.keys()).cloned().collect();
    let before = held.clone();
    let (mut taken, mut back) = (0, 0);
    let mut gone = None;
    Stock::update(lib, |s| {
        for r in &refs {
            let d = used.get(r).copied().unwrap_or(0) - before.get(r).copied().unwrap_or(0);
            if d > 0 {
                if let Err(e) = s.take(r, d, allow_neg) {
                    gone = s.get(r).and_then(|it| it.gone_note(d, &lib.clock));
                    return Err(e);
                }
                taken += d;
            } else if d < 0 {
                s.give_back(r, -d);
                back += -d;
            }
        }
        Ok(())
    })
    .map_err(|e| gone.map_or(NotTaken::Failed(e), NotTaken::Gone))?;
    *held = used;
    let mut v = vec![];
    if taken > 0 {
        v.push(format!("{taken} sheet(s) taken from stock"));
    }
    if back > 0 {
        v.push(format!("{back} given back"));
    }
    Ok(v.join(", "))
}

/// A job's nested sheets as the remnant generation sees them.
pub struct JobSheets<'a> {
    pub name: &'a str,
    pub parts: &'a [Part],
    pub spec: &'a SheetSpec,
    pub sheets: &'a [Vec<Placed>],
    pub cut_lines: &'a [Vec<CutLine>],
    /// The job material's name as programs call it ([MAT], mark #400).
    pub material_name: String,
    /// The name the job's material was read with, for a material the list
    /// doesn't have (MA17): a remnant of a sheet not from stock is stored
    /// with it beside the number (invariant 3).
    pub read_name: String,
}

/// What a reference format can use for a remnant of sheet `i` (RF4–RF5).
fn ref_values(j: &JobSheets, f: &SheetFormat, i: usize, parent: Option<&Item>, o: &crate::stock::Outline) -> stock::RefValues {
    let (l, w) = o.size();
    stock::RefValues { material: j.material_name.clone(), user_data: parent.map(|p| p.user_data.clone()).unwrap_or_default(), sheet: origin_of(j, f, i), length: l, width: w, thickness: j.spec.thickness, decimals: 0 }
}

/// The next reference for a new remnant of sheet `i`: the automatic remnant
/// format when it's on, else `<origin>-<number>` (RF2).
pub fn next_ref(s: &mut Stock, j: &JobSheets, f: &SheetFormat, i: usize, parent: Option<&Item>, o: &crate::stock::Outline, st: &StockSettings) -> String {
    let v = ref_values(j, f, i, parent, o);
    let fmt = if st.auto_remnant_ref { st.remnant_ref_format.as_str() } else { "" };
    s.remnant_ref_from(fmt, &v)
}

/// The remnants `refs` go from the stock, their names kept from now on so no
/// new remnant takes them (RN6).
fn drop_replaced(s: &mut Stock, refs: &[String]) {
    for r in refs {
        s.delete(r);
        s.replaced.insert(r.clone(), vec![]);
    }
}

/// The references sheet `i`'s remnant pieces have, or will get when stored.
pub fn remnant_refs(stock: &Stock, j: &JobSheets, formats: &[SheetFormat], i: usize, pieces: &[crate::stock::Outline], st: &StockSettings) -> Vec<String> {
    let f = formats.get(i).cloned().unwrap_or_else(|| SheetFormat::rect(j.spec.w, j.spec.h));
    let lines = j.cut_lines.get(i).map_or(&[][..], |v| v.as_slice());
    let sheet = j.sheets.get(i).map_or(&[][..], |v| v.as_slice());
    let rebuild = stored_state(stock, &f, lines, sheet) == Stored::Rebuild;
    if !rebuild && f.made.len() == pieces.len() {
        return f.made.clone();
    }
    // What the next store names them: the sheets up to this one, in store
    // order (the sheets after it don't change its names).
    let upto = (i + 1).min(j.sheets.len());
    let head = JobSheets { name: j.name, parts: j.parts, spec: j.spec, sheets: &j.sheets[..upto], cut_lines: &j.cut_lines[..upto.min(j.cut_lines.len())], material_name: j.material_name.clone(), read_name: j.read_name.clone() };
    let named: Vec<String> = rows_from(stock, &head, &formats[..upto.min(formats.len())], st, false).into_iter().filter(|r| r.sheet == i).map(|r| r.reference).collect();
    if named.len() == pieces.len() {
        return named;
    }
    // Not stored by the next save (storing is off for it): a likely name.
    let f = &f;
    let mut s = stock.clone();
    if rebuild {
        // As storing will: the sheet's old remnants go and keep their names (RN6).
        drop_replaced(&mut s, &f.made);
    }
    let parent = s.get(&f.stock_ref).cloned();
    pieces.iter().map(|o| next_ref(&mut s, j, f, i, parent.as_ref(), o, st)).collect()
}

/// The marks on sheet `i` that belong to no part, in sheet coordinates
/// (cutting machines only), all engraved before the remnant line: the texts
/// an opened program marked on the sheet (BL87), then the automatic marks on
/// its remnants (RF9–RF10).
pub fn remnant_marks(stock: &Stock, j: &JobSheets, formats: &[SheetFormat], i: usize, st: &StockSettings) -> Vec<Vec<crate::nest::P>> {
    if j.spec.machine == crate::machine::MachineKind::Punch {
        return vec![];
    }
    let mut out: Vec<Vec<crate::nest::P>> = formats.get(i).map_or_else(Vec::new, |f| f.marks.clone());
    let ms = &st.mark;
    if !ms.on {
        return out;
    }
    let lines = j.cut_lines.get(i).map_or(&[][..], |v| v.as_slice());
    if !lines.iter().any(|l| l.kind == CutKind::Remnant) {
        return out;
    }
    let Some(sheet) = j.sheets.get(i) else { return out };
    let f = formats.get(i).cloned().unwrap_or_else(|| SheetFormat::rect(j.spec.w, j.spec.h));
    let pieces = crate::remnant::sheet_remnants_cached(j.parts, sheet, &f, lines, crate::kerf::kerf_mm(&j.spec));
    let refs = remnant_refs(stock, j, formats, i, &pieces, st);
    for (k, o) in pieces.iter().enumerate() {
        let (l, w) = o.size();
        let v = crate::remmark::MarkValues {
            reference: refs.get(k).cloned().unwrap_or_default(),
            length: l,
            width: w,
            area_m2: o.area_mm2() / 1e6,
            weight_kg: crate::cnc::weight_kg(j.spec.material, o.area_mm2(), j.spec.thickness),
            sheet: origin_of(j, &f, i),
            sheet_user_data: Default::default(),
            material: j.material_name.clone(),
            thickness: j.spec.thickness,
            date: stock::today(),
            time: String::new(),
        };
        let text = crate::remmark::expand_text(&ms.text, &v);
        if let Some(st) = crate::remmark::place(o, &text, ms) {
            out.extend(st);
        }
    }
    out
}

/// Every sheet's remnant marks, its own marks first (for exporting all
/// programs).
pub fn all_remnant_marks(dir: &Path, j: &JobSheets, formats: &[SheetFormat], st: &StockSettings) -> Vec<Vec<Vec<crate::nest::P>>> {
    if !st.mark.on && formats.iter().all(|f| f.marks.is_empty()) {
        return vec![];
    }
    let stock = Stock::load_cached(dir);
    (0..j.sheets.len()).map(|i| remnant_marks(&stock, j, formats, i, st)).collect()
}

/// A fingerprint of what a sheet's stored remnants were cut from
/// (`SheetFormat::made_from`, ST12): its remnant lines — and, on a sheet
/// without one (a completed sheet kept whole, its parts cut out), where its
/// parts are, since moving or re-nesting them changes that remnant (RN4).
/// Always odd; 0 = stored before fingerprints were kept.
/// What a sheet's stored remnants were made from: its remnant lines (or
/// parts) and, for a sheet cut several times, its cycles, since each cycle
/// leaves the same remnants (SR1, SS16). Changing the cycles makes them again.
pub fn remnant_fingerprint(f: &SheetFormat, lines: &[CutLine], sheet: &[Placed]) -> u64 {
    let fp = sheet_fingerprint(lines, sheet);
    if f.runs() == 1 {
        return fp;
    }
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (fp, f.runs()).hash(&mut h);
    h.finish()
}

pub fn sheet_fingerprint(lines: &[CutLine], sheet: &[Placed]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut has_line = false;
    for l in lines.iter().filter(|l| l.kind == CutKind::Remnant) {
        has_line = true;
        for p in &l.pts {
            p[0].to_bits().hash(&mut h);
            p[1].to_bits().hash(&mut h);
        }
    }
    if !has_line {
        for c in sheet {
            (c.part, c.x.to_bits(), c.y.to_bits(), c.turns, c.mirror).hash(&mut h);
            // A free angle (HM14) only when there is one, so sheets saved
            // before free angles keep their fingerprint.
            if !c.spin.is_none() {
                c.spin.deg.to_bits().hash(&mut h);
            }
        }
    }
    h.finish() | 1
}

/// What older files stored for a sheet without a remnant line (the lines
/// only, so nothing): read as "unchanged", as 0 is.
fn legacy_no_line_fingerprint() -> u64 {
    use std::hash::Hasher;
    std::collections::hash_map::DefaultHasher::new().finish() | 1
}

/// Mark sheet remnants as cut from something else, so the next store
/// rebuilds them (replacing the old ones while still unused, ST12): after a
/// sheet is nested again (RN4).
pub fn remnants_outdated(f: &mut SheetFormat) {
    if !f.made.is_empty() {
        f.made_from = OUTDATED;
    }
}

/// Never a real fingerprint (those are odd).
const OUTDATED: u64 = 2;

/// Undo or redo past a store (RN6): the stock isn't rolled back. A restored
/// sheet whose stored remnants a later store replaced (recorded in
/// `Stock::replaced`) takes over what replaced them — followed through every
/// later replacement to what is in stock now — marked out of date, so the
/// next store rebuilds them for the restored layout instead of leaving them
/// behind untracked; replaced by nothing, its remnants are made again. A
/// remnant missing for any other reason (deleted by hand) is left alone, and
/// a remnant another restored sheet still holds is never taken over.
pub fn follow_stock(stock: &Stock, restored: &mut [SheetFormat]) {
    // Each history entry is expanded once (`seen`), so shared descendants
    // and any cycle cost nothing extra, however long the chain.
    fn resolve(stock: &Stock, r: &str, seen: &mut Vec<String>, out: &mut Vec<String>) {
        if seen.iter().any(|s| s == r) {
            return;
        }
        seen.push(r.to_string());
        match stock.replaced.get(r) {
            Some(next) if stock.get(r).is_none() => {
                for n in next {
                    resolve(stock, n, seen, out);
                }
            }
            _ => out.push(r.to_string()),
        }
    }
    let held: Vec<String> = restored.iter().flat_map(|f| f.made.iter()).filter(|r| stock.get(r).is_some()).cloned().collect();
    let mut taken: Vec<String> = vec![];
    for f in restored.iter_mut() {
        if !f.made.iter().any(|r| stock.get(r).is_none() && stock.replaced.contains_key(r)) {
            continue;
        }
        let mut now = vec![];
        for r in &f.made {
            if stock.get(r).is_some() {
                if !now.contains(r) {
                    now.push(r.clone());
                }
                continue;
            }
            let (mut seen, mut found) = (vec![], vec![]);
            resolve(stock, r, &mut seen, &mut found);
            for n in found {
                let live = stock.get(&n).is_some();
                // Exclusive: never one another restored sheet holds or this
                // pass already gave out.
                if live && (held.contains(&n) || taken.contains(&n)) {
                    continue;
                }
                if !now.contains(&n) {
                    if live {
                        taken.push(n.clone());
                    }
                    // A chain ending at a remnant deleted by hand keeps that
                    // reference, so it isn't remade (as before).
                    now.push(n);
                }
            }
        }
        f.made = now;
        f.made_from = if f.made.is_empty() { 0 } else { OUTDATED };
    }
}

/// One sheet's remnants to store: the new outlines and the remnants stored
/// from it before that go first (its remnant lines changed).
#[derive(Clone, Debug)]
pub struct Pending {
    pub sheet: usize,
    pub pieces: Vec<stock::Outline>,
    pub replace: Vec<String>,
}

/// One new remnant with a suggested reference (the naming step, UI14).
#[derive(Clone, Debug)]
pub struct NameRow {
    pub sheet: usize,
    pub piece: usize,
    pub reference: String,
    pub w: f64,
    pub h: f64,
    pub area_m2: f64,
}

/// The remnants storing would make now (RE1, ST12): the sheets with a remnant
/// line, or with "completed sheets" every nested sheet. A sheet whose remnants
/// are stored already is skipped while its remnant lines are unchanged; when
/// they changed, its old remnants are replaced — unless one of them has been
/// used since: then they stay, and the sheet is in the second list.
/// `formats` must have one per sheet.
/// What storing will do with the remnants already stored from a sheet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stored {
    /// None stored yet.
    None,
    /// Stored from what the sheet still is: left as they are.
    Unchanged,
    /// The sheet changed but one of them is already used: kept (ST12).
    KeptUsed,
    /// The sheet changed: they are replaced by new ones (ST12, RN4).
    Rebuild,
}

/// One rule for storing and for previewing names (remnant marks), so the
/// two never disagree.
pub fn stored_state(stock_now: &Stock, f: &SheetFormat, lines: &[CutLine], sheet: &[Placed]) -> Stored {
    if f.made.is_empty() {
        return Stored::None;
    }
    let has_line = lines.iter().any(|l| l.kind == CutKind::Remnant);
    if f.made_from == remnant_fingerprint(f, lines, sheet) || f.made_from == 0 || (!has_line && f.made_from == legacy_no_line_fingerprint()) {
        // Unchanged (or stored before fingerprints were kept).
        return Stored::Unchanged;
    }
    // Used: fewer left of a remnant than were stored (one per cycle, SS16).
    let each = f.made_each.max(1) as i32;
    if !f.made.iter().all(|r| stock_now.get(r).is_some_and(|it| it.qty >= each)) {
        return Stored::KeptUsed;
    }
    Stored::Rebuild
}

pub fn pending_remnants(stock_now: &Stock, j: &JobSheets, formats: &[SheetFormat], st: &StockSettings, force_lines: bool) -> (Vec<Pending>, Vec<usize>) {
    let mut todo = vec![];
    let mut kept_used = vec![];
    for i in 0..j.sheets.len() {
        let Some(f) = formats.get(i) else { continue };
        if j.sheets[i].is_empty() {
            continue;
        }
        let lines = j.cut_lines.get(i).map_or(&[][..], |v| v.as_slice());
        let replace = match stored_state(stock_now, f, lines, &j.sheets[i]) {
            Stored::Unchanged => continue,
            Stored::KeptUsed => {
                kept_used.push(i);
                continue;
            }
            Stored::Rebuild => f.made.clone(),
            Stored::None => vec![],
        };
        let has_line = lines.iter().any(|l| l.kind == CutKind::Remnant);
        let want = (has_line && (st.remnants_on_save || force_lines)) || st.keep_completed;
        let pieces = if want { crate::remnant::sheet_remnants(j.parts, &j.sheets[i], f, lines, crate::kerf::kerf_mm(&j.spec), st.min_remnant_m2, st.keep_completed && !has_line) } else { vec![] };
        if !pieces.is_empty() || !replace.is_empty() {
            todo.push(Pending { sheet: i, pieces, replace });
        }
    }
    (todo, kept_used)
}

/// The sheet a remnant comes from, for its origin and suggested reference.
fn origin_of(j: &JobSheets, f: &SheetFormat, i: usize) -> String {
    if f.stock_ref.is_empty() { format!("{}-{:02}", j.name, i + 1) } else { f.stock_ref.clone() }
}

/// The new remnants storing would make, each with the reference it would get
/// (the rows of the naming window, UI14; `stock-book status` for agents).
pub fn remnant_rows(dir: &Path, j: &JobSheets, formats: &[SheetFormat], st: &StockSettings, force_lines: bool) -> Vec<NameRow> {
    rows_from(&Stock::load(dir).unwrap_or_default(), j, formats, st, force_lines)
}

/// `remnant_rows` on a stock already loaded: storing simulated on a copy,
/// sheet by sheet in store order, so every sheet's names follow the ones
/// the sheets before it take (RN6).
fn rows_from(stock: &Stock, j: &JobSheets, formats: &[SheetFormat], st: &StockSettings, force_lines: bool) -> Vec<NameRow> {
    let mut s = stock.clone();
    let (todo, _) = pending_remnants(&s, j, formats, st, force_lines);
    let mut rows = vec![];
    for p in &todo {
        drop_replaced(&mut s, &p.replace);
        let f = &formats[p.sheet];
        let parent = s.get(&f.stock_ref).cloned();
        for (k, o) in p.pieces.iter().enumerate() {
            let (w, h) = o.size();
            let reference = next_ref(&mut s, j, f, p.sheet, parent.as_ref(), o, st);
            rows.push(NameRow { sheet: p.sheet, piece: k, reference, w, h, area_m2: o.area_mm2() / 1e6 });
        }
    }
    rows
}

/// What storing remnants did: how many were stored, and the sheets whose
/// changed remnant lines left their (already used) remnants as they were.
#[derive(Clone, Debug, Default)]
pub struct Made {
    pub count: usize,
    pub kept_used: Vec<usize>,
}

impl Made {
    pub fn kept_note(&self) -> String {
        if self.kept_used.is_empty() {
            return String::new();
        }
        format!("sheet(s) {} changed, but their remnants are already in use — they were kept", self.kept_used.iter().map(|i| (i + 1).to_string()).collect::<Vec<_>>().join(", "))
    }
}

/// Store the remnants `pending_remnants` finds (RE1, ST12) and note them in the
/// sheet's `made` / `made_from`. `force_lines`: store remnant lines' remnants
/// even when "generate remnants when you save" is off (an explicit booking).
/// `names`: references given for (sheet, piece) (Prompt for references, UI14);
/// the others are numbered.
pub fn make_remnants(lib: &Library, j: &JobSheets, formats: &mut Vec<SheetFormat>, st: &StockSettings, force_lines: bool, names: Option<&BTreeMap<(usize, usize), String>>) -> Result<Made, String> {
    formats.resize(formats.len().max(j.sheets.len()), SheetFormat::rect(j.spec.w, j.spec.h));
    let stock_now = Stock::load(&lib.dir).unwrap_or_default();
    let (todo, kept_used) = pending_remnants(&stock_now, j, formats, st, force_lines);
    let mut out = Made { count: 0, kept_used };
    if todo.is_empty() {
        return Ok(out);
    }
    let (material, thickness) = (j.spec.material, j.spec.thickness);
    let fs = formats.clone();
    let made: Vec<(usize, Vec<String>)> = Stock::update(lib, |s| {
        let mut out = vec![];
        for p in &todo {
            // Kept from now on, so no replacement takes its name (RN6);
            // the real successors are recorded below.
            drop_replaced(s, &p.replace);
            let f = &fs[p.sheet];
            // The sheet it came from: its stock item, or a stand-in for a
            // sheet that wasn't taken from stock.
            let parent = s.get(&f.stock_ref).cloned().unwrap_or_else(|| {
                let mut it = Item::sheet(&format!("{}-{:02}", j.name, p.sheet + 1), material, thickness, f.w, f.h, 0);
                it.material_name = crate::engine::material::stored_name(material, &j.read_name);
                it.priority = stock::DEFAULT_PRIORITY;
                it
            });
            let refs = p
                .pieces
                .iter()
                .enumerate()
                .map(|(k, o)| {
                    // A given name, else the format (or <origin>-<number>).
                    let r = names.and_then(|m| m.get(&(p.sheet, k)).cloned()).unwrap_or_else(|| next_ref(s, j, f, p.sheet, Some(&parent), o, st));
                    // SS16: one of each remnant for every cycle of the sheet.
                    s.add_remnant(o.clone(), &parent, f.runs() as i32, Some(r), j.name)
                })
                .collect::<Vec<String>>();
            // Remember what replaced what, for undo (RN6).
            for r in &p.replace {
                s.replaced.insert(r.clone(), refs.clone());
            }
            out.push((p.sheet, refs));
        }
        Ok(out)
    })?;
    for (i, refs) in made {
        out.count += refs.len();
        let fp = remnant_fingerprint(&formats[i], j.cut_lines.get(i).map_or(&[][..], |v| v.as_slice()), &j.sheets[i]);
        formats[i].made_from = if refs.is_empty() { 0 } else { fp };
        formats[i].made_each = formats[i].cycles;
        formats[i].made = refs;
    }
    Ok(out)
}

/// Before a job is written: put new remnants in stock and settle what the job
/// holds (what the window does on every save), as `lib`'s user and PC (SV9).
/// Returns the notes ("" when nothing changed).
#[allow(clippy::too_many_arguments)]
pub fn on_save(lib: &Library, j: &JobSheets, formats: &mut Vec<SheetFormat>, held: &mut BTreeMap<String, i32>, st: &StockSettings, force_lines: bool, names: Option<&BTreeMap<(usize, usize), String>>) -> String {
    let mut notes = vec![];
    // The sheets first: remnants of a sheet that couldn't be taken from
    // stock would be remnants of a sheet that isn't there (SV7).
    let (taken, stock_note) = match reconcile(lib, formats, j.sheets.len(), held, st.allow_no_stock) {
        Ok(s) => (true, s),
        // Another PC took a sheet this job is nested on (SV10).
        Err(NotTaken::Gone(e)) => (false, format!("{e}, so nothing was taken from stock (remnants not stored): nest again (Do All) to use what's in stock now")),
        Err(NotTaken::Failed(e)) => (false, format!("stock not updated: {e}; remnants not stored")),
    };
    if taken && (st.remnants_on_save || st.keep_completed || force_lines) {
        match make_remnants(lib, j, formats, st, force_lines, names) {
            Ok(m) => {
                if m.count > 0 {
                    notes.push(format!("{} remnant(s) put in stock", m.count));
                }
                let k = m.kept_note();
                if !k.is_empty() {
                    notes.push(k);
                }
            }
            Err(e) => notes.push(format!("remnants not stored: {e}")),
        }
    }
    if !stock_note.is_empty() {
        notes.push(stock_note);
    }
    notes.join("; ")
}

/// Forget a job's stock booking, leaving the stock as it is: it holds no
/// sheets and stored no remnants. A copy of a job then takes its own sheets
/// when it's saved, and the original keeps its own (LB9).
pub fn forget_booking(formats: &mut [SheetFormat], held: &mut BTreeMap<String, i32>) {
    held.clear();
    for f in formats.iter_mut() {
        f.made.clear();
        f.made_from = 0;
    }
}

/// Undo a job's stock booking: every sheet it holds back into stock, and the
/// remnants it stored taken out again while nothing else has used them (their
/// quantity is still what they were stored with, one per cycle). Returns
/// (sheets given back, remnants removed, remnants left because they were used
/// elsewhere).
pub fn release(lib: &Library, formats: &mut [SheetFormat], held: &mut BTreeMap<String, i32>) -> Result<(i32, usize, Vec<String>), String> {
    let made: Vec<(String, i32)> = formats.iter().flat_map(|f| f.made.iter().map(|r| (r.clone(), f.made_each.max(1) as i32))).collect();
    let give: Vec<(String, i32)> = held.iter().map(|(r, n)| (r.clone(), *n)).collect();
    let (back, removed, kept) = Stock::update(lib, |s| {
        let mut back = 0;
        for (r, n) in &give {
            s.give_back(r, *n);
            back += n;
        }
        let (mut removed, mut kept) = (0, vec![]);
        for (r, each) in &made {
            match s.get(r).map(|it| it.qty) {
                Some(q) if q >= *each => {
                    s.change_qty(r, -each)?;
                    removed += 1;
                }
                Some(_) => kept.push(r.clone()),
                None => {}
            }
        }
        Ok((back, removed, kept))
    })?;
    forget_booking(formats, held);
    Ok((back, removed, kept))
}

/// How many times the stock lets sheet `k` be cut (SR4): its stock item's
/// sheets free for this job (what it held at its last save counts as free,
/// SS12) less what its other sheets use. None when the sheet isn't from
/// stock or "Use sheets with no stock left" is on; its cycles now when the
/// stock can't be read or no longer has the item.
pub fn stock_cap(dir: &Path, st: &StockSettings, held: &BTreeMap<String, i32>, formats: &[SheetFormat], n_sheets: usize, k: usize) -> Option<usize> {
    let f = formats.get(k)?;
    if f.stock_ref.is_empty() || st.allow_no_stock {
        return None;
    }
    let Some(it) = Stock::load(dir).ok().and_then(|s| s.get(&f.stock_ref).cloned()) else {
        return Some(f.runs());
    };
    Some(free_beyond(&it, held, formats, n_sheets, Some(k)).max(0) as usize)
}

/// How many sheets of a stock item are free for this job beyond what its
/// sheets use (each as often as it is cut), not counting sheet `except`'s.
pub fn free_beyond(item: &Item, held: &BTreeMap<String, i32>, formats: &[SheetFormat], n_sheets: usize, except: Option<usize>) -> i32 {
    let free = item.qty + held.get(&item.reference).copied().unwrap_or(0);
    let used: i32 = formats.iter().take(n_sheets).enumerate().filter(|(k, f)| Some(*k) != except && f.stock_ref == item.reference).map(|(_, f)| f.runs() as i32).sum();
    free - used
}

/// SR4: (sheets of a stock item free for sheet `k`, how many it needs: its
/// cycles, or 1 for a new first sheet when `k` is past the last sheet). What
/// the job holds counts as free, its other sheets' use doesn't.
pub fn free_for_sheet(item: &Item, held: &BTreeMap<String, i32>, formats: &[SheetFormat], n_sheets: usize, k: usize) -> (i32, i32) {
    let on = (k < n_sheets).then_some(k);
    let need = on.map_or(1, |k| crate::nest::runs_at(formats, k)) as i32;
    (free_beyond(item, held, formats, n_sheets, on), need)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_order_search_moves_only_counted_lines_between_walls() {
        // JS12: the sheets added by hand (the first `fixed` lines), a line
        // with as many as needed and a remnant keep their place; the counted
        // lines between them are tried in other orders, the list's own first.
        let size = |w: f64, q: Option<u32>| crate::nest::ListSheet::size(w, 500.0, q);
        let mut spec = SheetSpec { w: 3000.0, h: 1500.0, margin: 10.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        spec.sheet_list = vec![size(900.0, Some(1)), size(1000.0, Some(2)), size(2000.0, Some(2)), size(1500.0, None), size(1200.0, Some(1)), crate::nest::ListSheet { remnant: true, stock_ref: "R1".into(), ..size(800.0, Some(1)) }, size(700.0, Some(3)), size(600.0, Some(3))];
        let lines: Vec<usize> = (0..8).collect();
        assert_eq!(list_walls(&spec, &lines, 1, true), vec![true, false, false, true, false, true, false, false]);
        assert_eq!(list_walls(&spec, &lines, 0, false), vec![true; 8], "off: top to bottom");
        let plan: Vec<FormatSlot> = spec.sheet_list.iter().map(|l| FormatSlot { format: SheetFormat::rect(l.w, l.h), qty: l.qty.map(|q| q as usize), open: false }).collect();
        let o = list_orders(&plan, &list_walls(&spec, &lines, 1, true), 8);
        assert_eq!(o[0], (0..8).collect::<Vec<_>>(), "the list's own order first");
        assert!(o.len() > 1 && o.len() <= MOST_LIST_ORDERS);
        for t in &o {
            assert_eq!((t[0], t[3], t[4], t[5]), (0, 3, 4, 5), "walls and a lone line stay: {t:?}");
            let (mut a, mut b) = (t[1..3].to_vec(), t[6..8].to_vec());
            a.sort();
            b.sort();
            assert_eq!((a, b), (vec![1, 2], vec![6, 7]), "lines move only within their run: {t:?}");
        }
        assert!(o.contains(&vec![0, 2, 1, 3, 4, 5, 6, 7]));
        // The same sheet twice is no other order.
        let same = vec![plan[1].clone(), plan[1].clone()];
        assert_eq!(list_orders(&same, &[false, false], 2).len(), 1);
    }

    /// The Library in `dir`, as sam on PROG-1 changes it.
    fn as_sam(dir: &Path) -> Library {
        Library::at(dir, &crate::shared::Who::new("sam", "PROG-1"), &crate::shared::Clock::pc())
    }

    /// A 100 × 50 part `name` (`qty` of it), a 1000 × 500 sheet, and the part
    /// placed on it at 10, 10.
    fn demo(name: &str, qty: u32) -> (Part, SheetSpec, Placed) {
        let part = Part { name: name.into(), shape: nest::Shape::Rectangle, w: 100.0, h: 50.0, qty, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] };
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 10.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        (part, spec, Placed { part: 0, x: 10.0, y: 10.0, w: 100.0, h: 50.0, turns: 0, mirror: false, spin: Default::default() })
    }

    #[test]
    fn undo_follows_only_recorded_replacements() {
        // RN6
        let mut st = Stock::default();
        for r in ["Ra", "Rc", "Rb3"] {
            st.items.push(Item::sheet(r, 0, 3.0, 500.0, 500.0, 1));
        }
        st.replaced.insert("Rb".into(), vec!["Rb2".into()]);
        st.replaced.insert("Rb2".into(), vec!["Rb3".into()]);
        let fmt = |refs: &[&str], fp: u64| SheetFormat { made: refs.iter().map(|r| r.to_string()).collect(), made_from: fp, ..SheetFormat::rect(2000.0, 1000.0) };
        // A sheet deleted, then B re-nested twice: undo restores A, B, C.
        // B follows its own chain, never C's remnant by position.
        let mut r = vec![fmt(&["Ra"], 11), fmt(&["Rb"], 13), fmt(&["Rc"], 15)];
        follow_stock(&st, &mut r);
        assert_eq!((r[0].made.clone(), r[0].made_from), (vec!["Ra".to_string()], 11));
        assert_eq!((r[1].made.clone(), r[1].made_from), (vec!["Rb3".to_string()], OUTDATED));
        assert_eq!((r[2].made.clone(), r[2].made_from), (vec!["Rc".to_string()], 15));
        // Deleted by hand (no record): left alone, so it isn't remade.
        let mut r = vec![fmt(&["Gone"], 17)];
        follow_stock(&st, &mut r);
        assert_eq!((r[0].made.clone(), r[0].made_from), (vec!["Gone".to_string()], 17));
        // Replaced by nothing: made again.
        st.replaced.insert("Rn".into(), vec![]);
        let mut r = vec![fmt(&["Rn"], 19)];
        follow_stock(&st, &mut r);
        assert_eq!((r[0].made.is_empty(), r[0].made_from), (true, 0));
        // A remnant another restored sheet holds is never taken over.
        st.replaced.insert("Rx".into(), vec!["Rc".into()]);
        let mut r = vec![fmt(&["Rx"], 21), fmt(&["Rc"], 15)];
        follow_stock(&st, &mut r);
        assert_eq!((r[0].made.is_empty(), r[0].made_from), (true, 0));
        assert_eq!(r[1].made, vec!["Rc".to_string()]);
        // A long history of two-remnant sheets: every step is followed (no
        // depth limit) and each entry expanded once (no blow-up).
        let mut st = Stock::default();
        for k in 0..100 {
            let next = vec![format!("L{}a", k + 1), format!("L{}b", k + 1)];
            st.replaced.insert(format!("L{k}a"), next.clone());
            st.replaced.insert(format!("L{k}b"), next);
        }
        for r in ["L100a", "L100b"] {
            st.items.push(Item::sheet(r, 0, 3.0, 500.0, 500.0, 1));
        }
        let mut r = vec![fmt(&["L0a", "L0b"], 23)];
        let t = std::time::Instant::now();
        follow_stock(&st, &mut r);
        assert!(t.elapsed().as_secs() < 2);
        assert_eq!(r[0].made, vec!["L100a".to_string(), "L100b".to_string()]);
        // Names in the history are never given to a new item (A → B → C,
        // C live): not the replaced one, not the middle one, so undo can't
        // adopt an unrelated item and the chain to C stays whole.
        let mut st = Stock::default();
        st.replaced.insert("A".into(), vec!["B".into()]);
        st.replaced.insert("B".into(), vec!["C".into()]);
        st.items.push(Item::sheet("C", 0, 3.0, 500.0, 500.0, 1));
        for name in ["A", "B"] {
            assert!(st.add_sheet(Item::sheet(name, 0, 3.0, 500.0, 500.0, 1), true).unwrap_err().contains("replaced"));
        }
        let parent = Item::sheet("S", 0, 3.0, 2000.0, 1000.0, 1);
        let sq = crate::stock::Outline { outer: vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]], holes: vec![] };
        let got = st.add_remnant(sq.clone(), &parent, 1, Some("B".into()), "DEMO-001");
        assert_ne!(got, "B", "a remnant asked to be called B gets another name");
        let v = crate::stock::RefValues { sheet: "S".into(), ..Default::default() };
        assert_ne!(st.remnant_ref_from("A", &v), "A", "a fixed format landing on a kept name too");
        let mut r = vec![fmt(&["A"], 25)];
        follow_stock(&st, &mut r);
        assert_eq!((r[0].made.clone(), r[0].made_from), (vec!["C".to_string()], OUTDATED));
        // Automatic sheet numbers skip kept names: blank references keep
        // working, through the same stock update the window and agents use.
        let dir = crate::testdir::TestDir::new("reserved");
        crate::library::create(&dir).unwrap();
        let mut st = Stock::default();
        st.replaced.insert("1".into(), vec!["R".into()]);
        st.save(&dir).unwrap();
        for _ in 0..2 {
            let got = Stock::update(&as_sam(&dir), |s| s.add_sheet(Item::sheet("", 0, 3.0, 2000.0, 1000.0, 1), true)).unwrap();
            assert_ne!(got, "1");
        }
        assert_eq!(Stock::load(&dir).unwrap().items.len(), 2);
        // Automatic references skip names still in the history.
        let mut st = Stock::default();
        let first = st.next_remnant_ref("S");
        st.replaced.insert("X".into(), vec![format!("S-{}", crate::stock::base36(st.remnant_counter + 1))]);
        let second = st.next_remnant_ref("S");
        assert!(first != second && !st.replaced["X"].contains(&second), "{first} {second}");
    }

    #[test]
    fn a_rebuilt_remnant_never_takes_its_predecessors_name() {
        // RN6: a fixed reference format ("R"), the remnant rebuilt, the new
        // one deleted by hand, then undo: it must not be remade.
        let dir = crate::testdir::TestDir::new("selfloop");
        crate::library::create(&dir).unwrap();
        Stock::default().save(&dir).unwrap();
        let (part, spec, p) = demo("P", 1);
        let st = StockSettings { keep_completed: true, auto_remnant_ref: true, remnant_ref_format: "R".into(), ..Default::default() };
        let parts = [part];
        let store = |sheet: Placed, formats: &mut Vec<SheetFormat>| {
            let sheets = [vec![sheet]];
            let j = JobSheets { name: "DEMO-001", parts: &parts, spec: &spec, sheets: &sheets, cut_lines: &[], material_name: String::new(), read_name: String::new() };
            make_remnants(&as_sam(&dir), &j, formats, &st, false, None).unwrap()
        };
        let mut formats = vec![SheetFormat::rect(1000.0, 500.0)];
        store(p, &mut formats);
        assert_eq!(formats[0].made, vec!["R".to_string()]);
        let first = formats.clone();
        store(Placed { x: 400.0, ..p }, &mut formats);
        let second = formats[0].made.clone();
        assert_eq!(second.len(), 1);
        assert_ne!(second[0], "R", "the replacement gets its own name");
        let stock = Stock::load(&dir).unwrap();
        assert_eq!(stock.replaced["R"], second, "R → its real successor, no self-loop");
        // Deleted by hand, then undo to the first layout.
        Stock::update(&as_sam(&dir), |s| {
            s.delete(&second[0]);
            Ok(())
        })
        .unwrap();
        let stock = Stock::load(&dir).unwrap();
        let mut restored = first;
        follow_stock(&stock, &mut restored);
        let sheets = [vec![p]];
        let j = JobSheets { name: "DEMO-001", parts: &parts, spec: &spec, sheets: &sheets, cut_lines: &[], material_name: String::new(), read_name: String::new() };
        let (todo, _) = pending_remnants(&stock, &j, &restored, &st, false);
        assert!(todo.is_empty(), "the hand-deleted remnant is not remade");
    }

    #[test]
    fn marks_naming_and_storing_agree_on_a_rebuilt_remnant() {
        // RN6: one remnant "R" stored from a remnant line; the sheet changes
        // (still one piece). Marks, the naming suggestion and the stored name
        // must all be the same new name, never the outgoing "R".
        let dir = crate::testdir::TestDir::new("marknames");
        crate::library::create(&dir).unwrap();
        Stock::default().save(&dir).unwrap();
        let (part, spec, p) = demo("P", 1);
        let st = StockSettings { remnants_on_save: true, auto_remnant_ref: true, remnant_ref_format: "R".into(), ..Default::default() };
        let parts = [part];
        let line = |x: f64| vec![CutLine { pts: vec![[x, 0.0], [x, 500.0]], kind: CutKind::Remnant }];
        let sheets = [vec![p]];
        let mut formats = vec![SheetFormat::rect(1000.0, 500.0)];
        let lines1 = [line(300.0)];
        let j = JobSheets { name: "DEMO-001", parts: &parts, spec: &spec, sheets: &sheets, cut_lines: &lines1, material_name: String::new(), read_name: String::new() };
        make_remnants(&as_sam(&dir), &j, &mut formats, &st, false, None).unwrap();
        assert_eq!(formats[0].made, vec!["R".to_string()]);
        // The line moves: still one piece, to be rebuilt.
        let lines2 = [line(400.0)];
        let j = JobSheets { name: "DEMO-001", parts: &parts, spec: &spec, sheets: &sheets, cut_lines: &lines2, material_name: String::new(), read_name: String::new() };
        let stock = Stock::load(&dir).unwrap();
        let pieces = crate::remnant::sheet_remnants(&parts, &sheets[0], &formats[0], &lines2[0], crate::kerf::kerf_mm(&spec), st.min_remnant_m2, false);
        assert_eq!(pieces.len(), 1);
        let marked = remnant_refs(&stock, &j, &formats, 0, &pieces, &st);
        let suggested: Vec<String> = remnant_rows(&dir, &j, &formats, &st, false).into_iter().map(|r| r.reference).collect();
        make_remnants(&as_sam(&dir), &j, &mut formats, &st, false, None).unwrap();
        assert_ne!(marked, vec!["R".to_string()], "marks don't engrave the outgoing name");
        assert_eq!(marked, suggested);
        assert_eq!(marked, formats[0].made, "what is engraved is what is stored");
    }

    #[test]
    fn marks_on_several_sheets_follow_the_store_order() {
        // RN6: two sheets both storing (new or rebuilt) remnants with
        // automatic numbers: each sheet's preview is what storing gives it.
        let dir = crate::testdir::TestDir::new("marknames2");
        crate::library::create(&dir).unwrap();
        Stock::default().save(&dir).unwrap();
        let (part, spec, p) = demo("P", 2);
        let st = StockSettings { remnants_on_save: true, ..Default::default() };
        let parts = [part];
        let line = |x: f64| vec![CutLine { pts: vec![[x, 0.0], [x, 500.0]], kind: CutKind::Remnant }];
        let sheets = [vec![p], vec![p]];
        let mut formats = vec![SheetFormat::rect(1000.0, 500.0), SheetFormat::rect(1000.0, 500.0)];
        let check = |lines: &[Vec<CutLine>], formats: &mut Vec<SheetFormat>| {
            let j = JobSheets { name: "DEMO-001", parts: &parts, spec: &spec, sheets: &sheets, cut_lines: lines, material_name: String::new(), read_name: String::new() };
            let stock = Stock::load(&dir).unwrap();
            let marked: Vec<Vec<String>> = (0..2)
                .map(|i| {
                    let pieces = crate::remnant::sheet_remnants(&parts, &sheets[i], &formats[i], &lines[i], crate::kerf::kerf_mm(&spec), st.min_remnant_m2, false);
                    remnant_refs(&stock, &j, formats, i, &pieces, &st)
                })
                .collect();
            make_remnants(&as_sam(&dir), &j, formats, &st, false, None).unwrap();
            assert_eq!(marked, vec![formats[0].made.clone(), formats[1].made.clone()]);
            assert_ne!(formats[0].made, formats[1].made);
        };
        check(&[line(300.0), line(300.0)], &mut formats);
        // Both lines move: both rebuilt, numbered on from the counter.
        check(&[line(400.0), line(400.0)], &mut formats);
    }

    #[test]
    fn completed_sheet_remnants_notice_parts_moving() {
        // RN4: without a remnant line the stored remnant is the sheet less
        // its parts, so moving them must make it be rebuilt.
        let (part, spec, p) = demo("R", 1);
        let moved = Placed { x: 300.0, ..p };
        assert_ne!(sheet_fingerprint(&[], &[p]), sheet_fingerprint(&[], &[moved]));
        let line = [CutLine { pts: vec![[900.0, 0.0], [900.0, 500.0]], kind: CutKind::Remnant }];
        assert_eq!(sheet_fingerprint(&line, &[p]), sheet_fingerprint(&line, &[moved]), "a remnant line alone decides");
        let st = StockSettings { keep_completed: true, ..Default::default() };
        let stock = Stock::default();
        let parts = [part];
        let pending = |sheet: Vec<Placed>, made_from: u64| {
            let sheets = [sheet];
            let j = JobSheets { name: "DEMO-001", parts: &parts, spec: &spec, sheets: &sheets, cut_lines: &[], material_name: String::new(), read_name: String::new() };
            let f = SheetFormat { made: vec!["R-1".into()], made_from, ..SheetFormat::rect(1000.0, 500.0) };
            let (todo, kept) = pending_remnants(&stock, &j, &[f], &st, false);
            !todo.is_empty() || !kept.is_empty()
        };
        let fp = sheet_fingerprint(&[], &[p]);
        assert!(!pending(vec![p], fp), "unchanged: nothing to redo");
        assert!(pending(vec![moved], fp), "parts moved: the remnant is out of date");
        assert!(!pending(vec![moved], legacy_no_line_fingerprint()), "older files stay quiet");
        let mut f = SheetFormat { made: vec!["R-1".into()], made_from: legacy_no_line_fingerprint(), ..SheetFormat::rect(1000.0, 500.0) };
        remnants_outdated(&mut f);
        assert!(pending(vec![moved], f.made_from), "a re-nested sheet is redone even from an older file");
    }

    #[test]
    fn reconciling_moves_each_reference_once() {
        let dir = crate::testdir::TestDir::new("stockflow");
        crate::library::create(&dir).unwrap();
        let mut s = Stock::default();
        s.add_sheet(Item::sheet("S1", 0, 3.0, 1500.0, 750.0, 5), true).unwrap();
        s.save(&dir).unwrap();
        let f = SheetFormat::from_stock(s.get("S1").unwrap());
        // One sheet held already, a second one added: only that one is taken.
        let mut held: BTreeMap<String, i32> = [("S1".to_string(), 1)].into();
        Stock::update(&as_sam(&dir), |s| s.take("S1", 1, false)).unwrap();
        let note = reconcile(&as_sam(&dir), &[f.clone(), f.clone()], 2, &mut held, false).unwrap();
        assert_eq!(note, "1 sheet(s) taken from stock");
        assert_eq!(Stock::load(&dir).unwrap().get("S1").unwrap().qty, 3);
        // Back to one: one given back.
        reconcile(&as_sam(&dir), &[f], 1, &mut held, false).unwrap();
        assert_eq!((Stock::load(&dir).unwrap().get("S1").unwrap().qty, held["S1"]), (4, 1));
    }
}
