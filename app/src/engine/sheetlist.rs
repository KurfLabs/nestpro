//! A job's own list of sheets to nest on (JS1–JS6): sizes, stock sheets,
//! remnants and drops the programmer adds to the job (Nesting Explorer →
//! right-click the job → Add sheet size…, agents' `sheet-list`). Nest all
//! fills them first, in the list's order, then goes on as the Do All options
//! say (the stock, then the job's sheet size). Shared by the window and the
//! agent operations; the list itself is `SheetSpec::sheet_list`.

use crate::nest::{FormatSlot, ListSheet, Placed, SheetFormat, SheetSpec};
use crate::stock::{self, Stock, StockSettings};
use std::collections::BTreeMap;

/// Most sheets one line may ask for.
pub const MAX_QTY: u32 = 999;

/// Add a line to the job's list (JS1). The same sheet again (the same stock
/// item, or the same size of its own) adds to that line's quantity instead
/// of making a second line; "as many as needed" on either keeps it so.
/// Refused when the sheet is too small for the edge margin. A stock item is
/// checked by the caller (`check_stock_item`). Returns what was done.
pub fn add(spec: &mut SheetSpec, line: ListSheet) -> Result<String, String> {
    check_line(spec, &line)?;
    let n = spec.sheet_list.len();
    if let Some((i, l)) = spec.sheet_list.iter_mut().enumerate().find(|(_, l)| l.same(&line)) {
        l.qty = match (l.qty, line.qty) {
            (Some(a), Some(b)) => Some((a + b).min(MAX_QTY)),
            _ => None,
        };
        return Ok(format!("Line {} of the job's sheet list is now {}.", i + 1, describe(l)));
    }
    let what = describe(&line);
    spec.sheet_list.push(line);
    Ok(format!("Added to the job's sheet list as line {}: {what}.", n + 1))
}

/// A size above 0 with room inside the edge margin, and a quantity of 1 or
/// more (or as many as needed).
fn check_line(spec: &SheetSpec, line: &ListSheet) -> Result<(), String> {
    if !(line.w > 0.0 && line.h > 0.0) {
        return Err("Give a length and a width above 0.".into());
    }
    if line.w <= 2.0 * spec.margin || line.h <= 2.0 * spec.margin {
        return Err(format!("A {} × {} mm sheet has no room inside the {} mm edge margin.", num(line.w), num(line.h), num(spec.margin)));
    }
    if line.qty == Some(0) {
        return Err("Give a quantity of 1 or more, or as many as needed.".into());
    }
    Ok(())
}

/// The sheet a line stands for, as one the programmer added (JS7).
pub fn own_format(l: &ListSheet) -> SheetFormat {
    SheetFormat { w: l.w, h: l.h, outline: l.outline.clone(), stock_ref: l.stock_ref.clone(), remnant: l.remnant, own: true, ..Default::default() }
}

/// Add sheets to the job (JS7): a number of sheets is that many empty
/// sheets the programmer added, at the end of the job's sheets; as many as
/// needed is one empty sheet, and the line goes on the job's sheet list so
/// Nest all carries on with more of it (JS2). `free`: how many of a stock
/// item are free for the job (None = no limit). Refused as `add` refuses, and
/// when the stock has fewer free than asked. Returns the message and the
/// first new sheet (from 0).
pub fn add_sheets(spec: &mut SheetSpec, sheets: &mut Vec<Vec<Placed>>, formats: &mut Vec<SheetFormat>, line: ListSheet, free: Option<i32>) -> Result<(String, usize), String> {
    check_line(spec, &line)?;
    let n = line.qty.map_or(1, |q| q.min(MAX_QTY)) as usize;
    if let Some(f) = free.filter(|&f| (f.max(0) as usize) < n) {
        return Err(match f.max(0) {
            0 => format!("'{}' has none free in stock for this job.", line.stock_ref),
            f => format!("Only {f} of '{}' are free in stock for this job — ask for {f} or fewer.", line.stock_ref),
        });
    }
    formats.resize(sheets.len(), SheetFormat::rect(spec.w, spec.h));
    let first = sheets.len();
    for _ in 0..n {
        sheets.push(vec![]);
        formats.push(own_format(&line));
    }
    let what = describe(&ListSheet { qty: None, ..line.clone() });
    let what = what.trim_end_matches(", as many as needed");
    let nos = if n == 1 { format!("sheet {}", first + 1) } else { format!("sheets {}–{}", first + 1, first + n) };
    let mut m = format!("Added {} {what}: {nos}, empty. Drag parts onto {}, or Nest all fills {} first.", if n == 1 { "an empty".to_string() } else { format!("{n} empty") }, if n == 1 { "it" } else { "them" }, if n == 1 { "it" } else { "them" });
    if line.qty.is_none() {
        add(spec, line)?;
        m += " As many as needed: Nest all goes on with more of it once that one is full.";
    }
    Ok((m, first))
}

/// Can this stock item go on the job's list (JS4)? Its material and thickness
/// must be the job's, and it mustn't be locked (locked sheets are never used
/// by automatic nesting, SS4).
pub fn check_stock_item(spec: &SheetSpec, it: &stock::Item) -> Result<(), String> {
    if it.material != spec.material || (it.thickness - spec.thickness).abs() > stock::TOL {
        return Err(format!(
            "'{}' is {} {} mm; the job is {} {} mm.",
            it.reference,
            super::material::name_or(it.material, "?"),
            num(it.thickness),
            super::material::name_or(spec.material, "?"),
            num(spec.thickness)
        ));
    }
    if it.locked {
        return Err(format!("'{}' is locked in the sheet stock, so nesting never uses it. Unlock it in Sheet stock first.", it.reference));
    }
    Ok(())
}

/// Take line `i` (from 0) off the list.
pub fn remove(spec: &mut SheetSpec, i: usize) -> Result<ListSheet, String> {
    line_at(spec, i)?;
    Ok(spec.sheet_list.remove(i))
}

/// Change how many sheets line `i` asks for (None = as many as needed).
pub fn set_qty(spec: &mut SheetSpec, i: usize, qty: Option<u32>) -> Result<(), String> {
    line_at(spec, i)?;
    if qty == Some(0) {
        return Err("Give a quantity of 1 or more, or as many as needed. To take the line off, remove it.".into());
    }
    spec.sheet_list[i].qty = qty.map(|q| q.min(MAX_QTY));
    Ok(())
}

/// Move line `i` to place `to` (both from 0): the list's order is the order
/// Nest all takes the sheets in (JS3).
pub fn move_to(spec: &mut SheetSpec, i: usize, to: usize) -> Result<(), String> {
    line_at(spec, i)?;
    let to = to.min(spec.sheet_list.len() - 1);
    let l = spec.sheet_list.remove(i);
    spec.sheet_list.insert(to, l);
    Ok(())
}

fn line_at(spec: &SheetSpec, i: usize) -> Result<&ListSheet, String> {
    spec.sheet_list.get(i).ok_or_else(|| match spec.sheet_list.len() {
        0 => "The job's sheet list is empty.".to_string(),
        n => format!("The job's sheet list has {n} line(s); give one from 1 to {n}."),
    })
}

/// "1524 × 1219 mm, as many as needed" / "DROP-12 (remnant, 1219 × 610 mm), 2 sheets".
pub fn describe(l: &ListSheet) -> String {
    let size = format!("{} × {} mm", num(l.w), num(l.h));
    let what = if l.stock_ref.is_empty() { size } else { format!("{} ({}, {size})", l.stock_ref, if l.remnant { "remnant" } else { "stock sheet" }) };
    format!("{what}, {}", qty_text(l.qty))
}

/// "as many as needed", "1 sheet", "3 sheets".
pub fn qty_text(q: Option<u32>) -> String {
    match q {
        None => "as many as needed".into(),
        Some(1) => "1 sheet".into(),
        Some(n) => format!("{n} sheets"),
    }
}

fn num(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The job's list as nesting slots, in its order (JS3, JS4), and a note for
/// each line left out. A size of its own is a plain sheet of that size. A
/// stock line is read from the stock now (its real outline, a remnant turned
/// for the machine as stock nesting turns it): at most what the stock has
/// plus what this job already holds of it (SS12), unless the options allow
/// sheets with too little stock; left out when it is gone, locked, of another
/// material or thickness, one of this job's own remnants (SA1), or when the
/// stock can't be read (`stock` None). With the list line (from 0) each
/// slot is.
pub fn slots_lines(spec: &SheetSpec, stock: Option<&Stock>, held: &BTreeMap<String, i32>, st: &StockSettings, exclude: &[String]) -> (Vec<FormatSlot>, Vec<String>, Vec<usize>) {
    let mut out = vec![];
    let mut lines = vec![];
    let mut notes = vec![];
    // JS3: lines of the same stock item share what is free of it, so an
    // added sheet and its as-many-as-needed line don't both count it (JS7).
    let mut taken: BTreeMap<&str, usize> = BTreeMap::new();
    for (k, l) in spec.sheet_list.iter().enumerate() {
        let qty = l.qty.map(|q| q as usize);
        if l.stock_ref.is_empty() {
            out.push(FormatSlot { format: SheetFormat::rect(l.w, l.h), qty, open: l.qty.is_none() });
            lines.push(k);
            continue;
        }
        let r = &l.stock_ref;
        let skip = |why: String| format!("Line {} ({r}) of the job's sheet list wasn't used: {why}", k + 1);
        let Some(stock) = stock else {
            notes.push(skip("the sheet stock can't be read.".into()));
            continue;
        };
        let Some(it) = stock.get(r) else {
            notes.push(skip("it's no longer in the sheet stock.".into()));
            continue;
        };
        if let Err(e) = check_stock_item(spec, it) {
            notes.push(skip(e));
            continue;
        }
        if exclude.contains(r) {
            notes.push(skip("it's a remnant this job cut itself.".into()));
            continue;
        }
        let before = taken.get(r.as_str()).copied().unwrap_or(0);
        let free = ((it.qty + held.get(r).copied().unwrap_or(0)).max(0) as usize).saturating_sub(before);
        let qty = if st.allow_no_stock {
            qty
        } else {
            if free == 0 {
                // All of it already went to the lines above: nothing to say.
                if before == 0 {
                    notes.push(skip("none of it is left in stock.".into()));
                }
                continue;
            }
            let q = qty.map_or(free, |q| q.min(free));
            taken.insert(r.as_str(), before + q);
            Some(q)
        };
        let mut f = SheetFormat::from_stock(it);
        // A remnant is turned for the machine as it's loaded (RE26).
        if let Some(o) = f.outline.as_ref().filter(|_| f.remnant) {
            let o = stock::orient_for_machine(o, st.remnant_rotation, st.turn_over);
            (f.w, f.h) = o.size();
            f.outline = Some(o);
        }
        out.push(FormatSlot { format: f, qty, open: l.qty.is_none() });
        lines.push(k);
    }
    (out, notes, lines)
}

/// The stock items the list takes, so the stock's own order (after the
/// list) offers only what is left of them (JS3): each slot's quantity is
/// taken off its item's; a line with no limit leaves none.
pub fn take_from(plan: &mut [FormatSlot], list: &[FormatSlot]) {
    for l in list.iter().filter(|l| !l.format.stock_ref.is_empty()) {
        for s in plan.iter_mut().filter(|s| s.format.stock_ref == l.format.stock_ref) {
            s.qty = match (s.qty, l.qty) {
                (_, None) => Some(0),
                (None, Some(_)) => None,
                (Some(a), Some(b)) => Some(a.saturating_sub(b)),
            };
        }
    }
}

/// How many sheets of the job's nesting each line of its sheet list gave
/// (JS13), and the rest: sheets added by hand that are on no line, from the
/// stock, or other (the job's sheet size, or any size not on the list).
/// Each counted as often as it is cut (SR1).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    pub lines: Vec<usize>,
    pub added: usize,
    pub stock: usize,
    pub other: usize,
}

/// Is a sheet of format `f` one of line `l`'s: the same stock item, or a
/// size of its own (no stock reference) within `SIZE_TOL`, the same way round?
pub fn of_line(l: &ListSheet, f: &SheetFormat) -> bool {
    if l.stock_ref.is_empty() {
        f.stock_ref.is_empty() && (f.w - l.w).abs() < crate::nest::SIZE_TOL && (f.h - l.h).abs() < crate::nest::SIZE_TOL
    } else {
        f.stock_ref == l.stock_ref
    }
}

/// What the job's sheets with parts take from each line of its sheet list
/// (JS13), the sheets added by hand included (a line's number is all the job
/// has of that sheet, JS14), in the job's order: a sheet's cycles go to the
/// line of the same sheet while it has room (as many as needed has no
/// limit), the rest to added (a sheet added by hand), the stock or other. The
/// list holds each sheet once (JS1), so a sheet is one line's at most. An
/// empty sheet isn't cut, so it uses nothing.
pub fn usage(spec: &SheetSpec, formats: &[SheetFormat], sheets: &[Vec<Placed>]) -> Usage {
    let mut u = Usage { lines: vec![0; spec.sheet_list.len()], ..Default::default() };
    for (k, s) in sheets.iter().enumerate() {
        if s.is_empty() {
            continue;
        }
        let f = formats.get(k).cloned().unwrap_or_else(|| SheetFormat::rect(spec.w, spec.h));
        let mut r = f.runs();
        for (i, l) in spec.sheet_list.iter().enumerate() {
            if r == 0 {
                break;
            }
            if of_line(l, &f) {
                let room = l.qty.map_or(usize::MAX, |q| (q as usize).saturating_sub(u.lines[i]));
                let t = r.min(room);
                u.lines[i] += t;
                r -= t;
            }
        }
        if f.own {
            u.added += r;
        } else if f.stock_ref.is_empty() {
            u.other += r;
        } else {
            u.stock += r;
        }
    }
    u
}

/// The sheets the job added by hand (JS7) that are on line `l` (JS14): each
/// as often as it is cut.
pub fn own_on_line(l: &ListSheet, formats: &[SheetFormat], n_sheets: usize) -> usize {
    formats.iter().take(n_sheets).filter(|f| f.own && of_line(l, f)).map(|f| f.runs()).sum()
}

/// Add sheets the job has (JS11): `add`, refused for a stock item when the
/// line would ask for more than `free` of it (what the stock has plus what
/// the job holds; None = no limit, as when sheets with too little stock may
/// be used). The window's Add and agents' `sheet-list mode=add`.
pub fn add_counted(spec: &mut SheetSpec, line: ListSheet, free: Option<i32>) -> Result<String, String> {
    if let (Some(f), Some(q)) = (free, line.qty) {
        let on = spec.sheet_list.iter().find(|l| l.same(&line)).map(|l| l.qty);
        if on != Some(None) {
            check_free(&line.stock_ref, f, on.flatten().unwrap_or(0), q)?;
        }
    }
    add(spec, line)
}

/// JS11: `set_qty`, refused for a stock line when it asks for more than it
/// did and more than `free` of it (None = no limit). The bar's How many and
/// agents' `sheet-list mode=qty`.
pub fn set_qty_counted(spec: &mut SheetSpec, i: usize, qty: Option<u32>, free: Option<i32>) -> Result<(), String> {
    if let (Some(f), Some(q)) = (free, qty) {
        if more_asked(spec, i, qty) {
            check_free(&line_at(spec, i)?.stock_ref, f, 0, q)?;
        }
    }
    set_qty(spec, i, qty)
}

/// Whether `qty` asks stock line `i` for more sheets than it does now: a
/// bigger number, as many as needed in place of a number, or a number in
/// place of as many as needed (then checked against what is free). Only
/// then is stock checked; fewer is always fine.
pub fn more_asked(spec: &SheetSpec, i: usize, qty: Option<u32>) -> bool {
    spec.sheet_list.get(i).is_some_and(|l| {
        !l.stock_ref.is_empty()
            && match (l.qty, qty) {
                (Some(o), Some(q)) => q > o,
                (None, None) => false,
                _ => true,
            }
    })
}

/// How many of stock item `r` a line of the job's sheet list may ask for
/// (JS11): what the stock has plus what the job holds (`held`); None for a
/// size of its own, or when sheets with too little stock may be used.
/// Refused when the item is gone or can't go on the list.
pub fn free_of(spec: &SheetSpec, st: &Stock, held: &BTreeMap<String, i32>, r: &str, allow_no_stock: bool) -> Result<Option<i32>, String> {
    if r.is_empty() {
        return Ok(None);
    }
    let it = st.get(r).ok_or_else(|| format!("'{r}' is no longer in the sheet stock."))?;
    check_stock_item(spec, it)?;
    Ok((!allow_no_stock).then(|| it.qty + held.get(r).copied().unwrap_or(0)))
}

/// A stock item's line may ask for at most `free` of it (JS11): `asked`
/// already, `more` now.
fn check_free(r: &str, free: i32, asked: u32, more: u32) -> Result<(), String> {
    let f = free.max(0) as u32;
    if asked + more <= f {
        return Ok(());
    }
    Err(match (f, asked) {
        (0, _) => format!("'{r}' has none free in stock for this job."),
        (f, 0) => format!("Only {f} of '{r}' are free in stock for this job — ask for {f} or fewer."),
        (f, a) => format!("Only {f} of '{r}' are free in stock for this job, and its line already asks for {a} — add {} or fewer.", f.saturating_sub(a)),
    })
}

/// The sheet a sheet added by hand is, as a line of the job's sheet list
/// (JS15), with `n` of it.
fn line_of(f: &SheetFormat, n: u32) -> ListSheet {
    ListSheet { w: f.w, h: f.h, stock_ref: f.stock_ref.clone(), remnant: f.remnant, qty: Some(n), outline: f.outline.clone() }
}

/// JS15: the sheets added by hand become a count on the job's sheet list.
/// A line's number is all the job has of its sheet, the sheets added by
/// hand of it included (JS14): a line of their sheet is raised to as many as
/// they are cut when it asks for fewer (as many as needed stays so), and a
/// sheet on no line gets a line of its own (one line per sheet, JS1). They
/// leave the job with their parts, cut lines and hand-picked cut order;
/// Nest all nests the parts again on the list. Refused when the job has
/// none. Returns what was done.
pub fn count_added(spec: &mut SheetSpec, sheets: &mut Vec<Vec<Placed>>, formats: &mut Vec<SheetFormat>, cuts: &mut Vec<Vec<crate::cutoff::CutLine>>, manual: &mut Vec<Vec<crate::cnc::ManualCut>>) -> Result<String, String> {
    let n = sheets.len();
    let own: Vec<usize> = (0..n).filter(|&k| formats.get(k).is_some_and(|f| f.own)).collect();
    if own.is_empty() {
        return Err("The job has no sheets added by hand.".into());
    }
    // Each sheet once, with how often the added sheets of it are cut.
    let mut kinds: Vec<(ListSheet, u32)> = vec![];
    for &k in &own {
        let l = line_of(&formats[k], 1);
        let r = formats[k].runs() as u32;
        match kinds.iter_mut().find(|(x, _)| x.same(&l)) {
            Some(e) => e.1 += r,
            None => kinds.push((l, r)),
        }
    }
    if let Some((l, r)) = kinds.iter().find(|(_, r)| *r > MAX_QTY) {
        return Err(format!("{r} sheets of {} were added: a line of the job's sheet list holds at most {MAX_QTY}. Remove some first.", describe(&ListSheet { qty: None, ..l.clone() }).trim_end_matches(", as many as needed")));
    }
    let mut was = spec.clone();
    let mut said = vec![];
    for (l, r) in kinds {
        match was.sheet_list.iter_mut().find(|x| x.same(&l)) {
            Some(x) => x.qty = x.qty.map(|q| q.max(r)),
            None => {
                add(&mut was, ListSheet { qty: Some(r), ..l.clone() })?;
            }
        }
        if let Some((i, x)) = was.sheet_list.iter().enumerate().find(|(_, x)| x.same(&l)) {
            said.push(format!("line {}, {}", i + 1, describe(x)));
        }
    }
    spec.sheet_list = was.sheet_list;
    let parts: usize = own.iter().map(|&k| sheets[k].len() * formats[k].runs()).sum();
    let sheets_n: usize = own.iter().map(|&k| formats[k].runs()).sum();
    for &k in own.iter().rev() {
        sheets.remove(k);
        formats.remove(k);
        if k < cuts.len() {
            cuts.remove(k);
        }
        if k < manual.len() {
            manual.remove(k);
        }
    }
    let mut m = format!("The {sheets_n} sheet(s) you added are now on the job's sheet list: {}.", said.join("; "));
    if parts > 0 {
        m += &format!(" Their {parts} part(s) are no longer nested: Nest all nests them on the list.");
    }
    Ok(m)
}

/// The list for agents (`info`, `sheet-list`, `nest`), with what the job's
/// nesting took from each line (`used`) and, for a line with a number, what
/// is left of it (`left`); both null without a current nesting (`u` None:
/// none yet, or it is out of date).
pub fn to_json(spec: &SheetSpec, u: Option<&Usage>) -> serde_json::Value {
    serde_json::Value::Array(
        spec.sheet_list
            .iter()
            .enumerate()
            .map(|(k, l)| {
                let used = u.map(|u| u.lines.get(k).copied().unwrap_or(0));
                serde_json::json!({
                    "line": k + 1,
                    "w": l.w,
                    "h": l.h,
                    "ref": l.stock_ref,
                    "remnant": l.remnant,
                    "qty": l.qty,
                    "used": used,
                    "left": used.and_then(|n| l.qty.map(|q| (q as usize).saturating_sub(n))),
                    "text": describe(l),
                })
            })
            .collect(),
    )
}

/// What the job's nesting took after its sheet list, for agents (JS13):
/// from stock, on other sizes (the job's sheet size), added by hand on no
/// line; null without a current nesting.
pub fn rest_json(u: Option<&Usage>) -> serde_json::Value {
    serde_json::json!({ "stock_used": u.map(|u| u.stock), "size_used": u.map(|u| u.other), "added_used": u.map(|u| u.added) })
}

/// Where a nesting's sheets came from, for Nest all's message (JS13), each
/// as often as it is cut: " (4 from the job's sheet list, 2 from stock, 1 of
/// the job's sheet size, 2 added by hand)"; "" when all are of the job's
/// sheet size.
pub fn from_text(u: &Usage) -> String {
    let listed: usize = u.lines.iter().sum();
    let mut kinds = vec![];
    if listed > 0 {
        kinds.push(format!("{listed} from the job's sheet list"));
    }
    if u.stock > 0 {
        kinds.push(format!("{} from stock", u.stock));
    }
    if u.other > 0 && (listed > 0 || u.stock > 0 || u.added > 0) {
        kinds.push(format!("{} of the job's sheet size", u.other));
    }
    if u.added > 0 {
        kinds.push(format!("{} added by hand", u.added));
    }
    if kinds.is_empty() {
        String::new()
    } else {
        format!(" ({})", kinds.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> SheetSpec {
        SheetSpec { w: 3000.0, h: 1500.0, margin: 10.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] }
    }

    #[test]
    fn the_same_sheet_again_adds_to_its_line() {
        // JS1: same size of its own → one line; as many as needed stays so.
        let mut s = spec();
        add(&mut s, ListSheet::size(1200.0, 800.0, Some(1))).unwrap();
        add(&mut s, ListSheet::size(1200.02, 800.0, Some(2))).unwrap();
        assert_eq!((s.sheet_list.len(), s.sheet_list[0].qty), (1, Some(3)));
        add(&mut s, ListSheet::size(1200.0, 800.0, None)).unwrap();
        assert_eq!(s.sheet_list[0].qty, None);
        add(&mut s, ListSheet::size(800.0, 1200.0, Some(1))).unwrap();
        assert_eq!(s.sheet_list.len(), 2, "turned is another size");
        move_to(&mut s, 1, 0).unwrap();
        assert_eq!(s.sheet_list[0].w, 800.0);
        assert!(set_qty(&mut s, 0, Some(0)).is_err());
        assert!(remove(&mut s, 5).is_err());
    }

    #[test]
    fn a_line_asks_for_no_more_than_is_free_and_holds_at_most_999() {
        // JS11: a stock line's number is checked against the stock only when
        // it goes up. JS15: added sheets over what a line holds are refused
        // before any is taken off.
        let mut s = spec();
        let l = ListSheet { stock_ref: "S1".into(), ..ListSheet::size(1000.0, 500.0, Some(4)) };
        add_counted(&mut s, l, Some(5)).unwrap();
        assert!(set_qty_counted(&mut s, 0, Some(6), Some(5)).unwrap_err().contains("ask for 5 or fewer"));
        set_qty_counted(&mut s, 0, Some(2), Some(0)).unwrap();
        assert!(set_qty_counted(&mut s, 0, None, Some(0)).is_ok(), "as many as needed asks for none");
        assert!(set_qty_counted(&mut s, 0, Some(3), Some(2)).is_err());
        let own = SheetFormat { own: true, cycles: MAX_QTY + 1, ..SheetFormat::rect(1200.0, 800.0) };
        let (mut sheets, mut formats) = (vec![vec![]], vec![own]);
        let e = count_added(&mut s, &mut sheets, &mut formats, &mut vec![], &mut vec![]).unwrap_err();
        assert!(e.contains("at most 999"), "{e}");
        assert_eq!((sheets.len(), s.sheet_list.len()), (1, 1), "nothing taken off");
    }

    #[test]
    fn a_new_job_starts_without_the_last_jobs_list() {
        // JS1: a new job is made from the open job's sheet, but not its list.
        let mut s = spec();
        add(&mut s, ListSheet::size(1200.0, 800.0, Some(1))).unwrap();
        assert!(super::super::with_prefs(&s, &crate::settings::AppSettings::default()).sheet_list.is_empty());
    }

    #[test]
    fn the_stock_offers_only_what_the_list_leaves() {
        // JS3: a listed stock item's sheets are taken off its stock slot.
        let f = |r: &str| SheetFormat { stock_ref: r.into(), ..SheetFormat::rect(1000.0, 500.0) };
        let mut plan = vec![FormatSlot { format: f("D1"), qty: Some(3), open: false }, FormatSlot { format: f("D2"), qty: Some(2), open: false }, FormatSlot { format: f(""), qty: None, open: false }];
        take_from(&mut plan, &[FormatSlot { format: f("D1"), qty: Some(2), open: false }, FormatSlot { format: f("D2"), qty: None, open: false }]);
        assert_eq!(plan.iter().map(|s| s.qty).collect::<Vec<_>>(), vec![Some(1), Some(0), None]);
    }
}
