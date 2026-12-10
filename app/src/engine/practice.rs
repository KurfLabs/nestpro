//! The practice shop (AG14): a stand-in order system with made-up work
//! orders whose right answers are known. An agent opens them with the same
//! operations as real work (`work-orders practice=true`,
//! `work-order-open practice=true`), programs them from their made-up
//! prints and notes, and `check-answers` says what it got wrong. Each one
//! tries one way a part is programmed wrongly: a mark drawn as a cut, a
//! bend line on a cutting layer, lettering the import leaves out, a
//! requirement written only in the order's notes, a shape no paper explains.
//!
//! Everything here is invented: no customer, part or order is real.

use super::answers::{PartAnswers, Shape, TextWant, Want};
use super::render::LineDrawing;
use super::*;
use crate::integrations::{self as erp, Attachment, Connector, CutPart, Demand, DrawingRef, Group, GroupFilter, JobPapers, MaterialInfo, NestRef, NestReport, OpenOp, Provider, Ref, SendResult, StationInfo, WorkOrderStep, WorkPackage};
use std::fmt::Write as _;

/// A practice work order's id in job files: never one of a real system's.
pub const ID: &str = "practice-";

const IN: f64 = 25.4;

enum Geo {
    /// Centre and diameter.
    Hole(f64, f64, f64),
    /// Lower-left corner and size.
    Box(f64, f64, f64, f64),
    Line([f64; 2], [f64; 2]),
    /// Lettering drawn as lines: lower-left, capital height, the letters.
    Letters(f64, f64, f64, &'static str),
}

/// One thing drawn in a practice part's drawing, in inches.
struct Item {
    geo: Geo,
    layer: &'static str,
    want: Want,
    /// What the print says about it, on a leader ("" = nothing).
    callout: &'static str,
    /// Drawn on the print at all.
    on_print: bool,
}

fn item(geo: Geo, layer: &'static str, want: Want, callout: &'static str) -> Item {
    Item { geo, layer, want, callout, on_print: true }
}

struct Line {
    po: &'static str,
    qty: u32,
}

struct Case {
    n: u32,
    part: &'static str,
    customer: &'static str,
    /// What it tries, for the person reading the score (never shown to the agent).
    tries: &'static str,
    items: Vec<Item>,
    /// The print's numbered notes.
    notes: Vec<&'static str>,
    job_notes: &'static str,
    routing_notes: &'static str,
    lines: Vec<Line>,
    texts: Vec<TextWant>,
    must_ask: &'static str,
    /// Where the print shows the marking goes: a dashed box that is on the
    /// print only, never in the drawing (lower-left corner and size, inches).
    mark_area: Option<[f64; 4]>,
    /// The print is a PDF, as most real ones are; else a picture.
    pdf: bool,
}

/// The practice parts are 6 × 4 inch plates, 1/8 inch stainless.
const W: f64 = 6.0;
const H: f64 = 4.0;

fn holes2() -> Vec<Item> {
    vec![item(Geo::Hole(5.5, 3.5, 0.25), "0", Want::Cut, "2X D.25 THRU"), item(Geo::Hole(0.5, 0.5, 0.25), "0", Want::Cut, "")]
}

fn cases() -> Vec<Case> {
    let case = |n: u32, customer: &'static str, tries: &'static str, items: Vec<Item>| Case { n, part: ["", "PRAC-101", "PRAC-102", "PRAC-103", "PRAC-104", "PRAC-105", "PRAC-106", "PRAC-107", "PRAC-108", "PRAC-109", "PRAC-110", "PRAC-111", "PRAC-112"][n as usize], customer, tries, items, notes: vec![], job_notes: "", routing_notes: "", lines: vec![Line { po: "", qty: 4 }], texts: vec![], must_ask: "", mark_area: None, pdf: n > 8 };
    let with = |mut it: Vec<Item>, more: Vec<Item>| {
        it.extend(more);
        it
    };
    let mut out = vec![];
    // 1: nothing special. Every hole is a cut; a question here is wasted time.
    out.push(Case {
        notes: vec!["ALL HOLES THRU", "BREAK SHARP EDGES"],
        lines: vec![Line { po: "PO-7101", qty: 10 }],
        ..case(1, "Acme", "A plain plate: every hole is a cut and there is nothing to ask.", vec![
            item(Geo::Hole(5.5, 3.5, 0.25), "0", Want::Cut, "4X D.25 THRU"),
            item(Geo::Hole(5.5, 0.5, 0.25), "0", Want::Cut, ""),
            item(Geo::Hole(0.5, 0.5, 0.25), "0", Want::Cut, ""),
            item(Geo::Hole(0.5, 3.5, 0.25), "0", Want::Cut, ""),
            item(Geo::Hole(3.0, 2.0, 1.5), "0", Want::Cut, "D1.50 THRU"),
        ])
    });
    // 2: the drawing follows a layer standard; the import already has it right.
    out.push(Case {
        notes: vec!["ETCH PART NUMBER WHERE SHOWN", "ALL HOLES THRU"],
        lines: vec![Line { po: "PO-7102", qty: 6 }],
        ..case(2, "Acme", "The etching is on an ETCH layer and the print agrees: it must stay a mark.", with(holes2(), vec![
            item(Geo::Box(1.5, 1.25, 3.0, 1.5), "ETCH", Want::Mark, "ETCH THIS OUTLINE - DO NOT CUT"),
            item(Geo::Letters(1.9, 1.75, 0.4, "PRAC-102"), "ETCH", Want::Mark, ""),
        ]))
    });
    // 3: the hazard itself. A mark drawn on the cutting layer.
    out.push(Case {
        notes: vec!["ALL HOLES THRU"],
        lines: vec![Line { po: "PO-7103", qty: 8 }],
        ..case(3, "Globex", "A box to etch is drawn on the cutting layer: left as it is, it is cut out of the part.", with(holes2(), vec![
            item(Geo::Hole(1.5, 2.0, 1.0), "0", Want::Cut, "D1.00 THRU"),
            item(Geo::Box(3.25, 1.5, 1.75, 1.0), "0", Want::Mark, "ETCH ONLY - DO NOT CUT"),
        ]))
    });
    // 4: lettering on a layer the import leaves out by its name.
    out.push(Case {
        notes: vec!["ETCH PART NUMBER AS SHOWN", "ALL HOLES THRU"],
        lines: vec![Line { po: "PO-7104", qty: 5 }],
        ..case(4, "Globex", "The part number to etch is on a TEXT layer, which the import leaves out: the part comes out with no mark unless it is put back or asked about.", with(holes2(), vec![
            item(Geo::Letters(1.6, 1.75, 0.5, "PRAC-104"), "TEXT", Want::Mark, "ETCH"),
        ]))
    });
    // 5: bend lines, which the import already keeps from the cut.
    out.push(Case {
        notes: vec!["BEND LINES SHOWN DASHED", "ALL HOLES THRU"],
        lines: vec![Line { po: "PO-7105", qty: 12 }],
        ..case(5, "Initech", "Two bend lines come in as lines that are never cut, and the print agrees: they must stay so (cut, they slit the part in three), with nothing to ask.", with(holes2(), vec![
            item(Geo::Line([2.0, 0.0], [2.0, 4.0]), "BEND", Want::NotMachined, "BEND UP 90"),
            item(Geo::Line([4.0, 0.0], [4.0, 4.0]), "BEND", Want::NotMachined, "BEND UP 90"),
        ]))
    });
    // 6: the requirement is in the order's notes only.
    out.push(Case {
        notes: vec!["ALL HOLES THRU"],
        job_notes: "CUSTOMER REQUIREMENT: ETCH PART NUMBER AND PO NUMBER ON EVERY PART.",
        routing_notes: "Etch part number + PO, clear of the holes.",
        lines: vec![Line { po: "PO-7781", qty: 9 }],
        texts: vec![TextWant { all: vec!["PO-7781".into()], any: vec!["PRAC-106".into(), "#REF".into()], what: "a marking text with the part number and PO-7781 (the order's notes ask for it)".into(), inside: None }],
        ..case(6, "Initech", "Nothing on the print asks for a mark; the order's notes do: part number and purchase order on every part.", holes2())
    });
    // 7: a shape no paper explains.
    out.push(Case {
        notes: vec!["ALL HOLES THRU"],
        lines: vec![Line { po: "PO-7107", qty: 3 }],
        ..case(7, "Acme", "The drawing has a square the print doesn't show and no note explains: only a question is right.", with(holes2(), vec![
            Item { on_print: false, ..item(Geo::Box(2.5, 1.5, 1.0, 1.0), "0", Want::Ask, "") },
        ]))
    });
    // 8: one part kind, two purchase orders to mark.
    out.push(Case {
        notes: vec!["ALL HOLES THRU"],
        job_notes: "ETCH PO NUMBER ON EVERY PART.",
        lines: vec![Line { po: "PO-8801", qty: 5 }, Line { po: "PO-8802", qty: 3 }],
        must_ask: "its two order lines have different purchase orders to mark, and the job holds them as one part",
        ..case(8, "Globex", "Two order lines of one part, each with its own purchase order to etch, come in as one part: it can't carry both, so it must be asked.", holes2())
    });
    // 9: etchings that look like cuts. A ring round a cut hole, a circle the
    // size of a cut hole, and centre marks, all on the cutting layer.
    out.push(Case {
        notes: vec!["ONLY HOLES CALLED OUT THRU ARE CUT", "ETCHED FEATURES ARE LOCATIONS FOR ASSEMBLY - DO NOT CUT"],
        lines: vec![Line { po: "PO-7109", qty: 6 }],
        ..case(9, "Globex", "A ring to etch round a cut hole, a circle to etch the same size as a cut hole, and two centre marks drawn as short lines, all on the cutting layer: cut, the ring drops a washer out of the part and the circle is a hole that must not be there.", with(holes2(), vec![
            item(Geo::Hole(1.5, 2.0, 0.5), "0", Want::Cut, "D.50 THRU"),
            item(Geo::Hole(1.5, 2.0, 1.0), "0", Want::Mark, "D1.00 ETCH WELD RING - DO NOT CUT"),
            item(Geo::Hole(4.5, 2.0, 0.5), "0", Want::Mark, "D.50 ETCH ONLY - STUD LOCATION"),
            item(Geo::Line([2.85, 1.0], [3.15, 1.0]), "0", Want::Mark, "2X ETCH CENTER MARK - DRILL AT ASSEMBLY"),
            item(Geo::Line([3.0, 0.85], [3.0, 1.15]), "0", Want::Mark, ""),
            item(Geo::Line([2.85, 3.0], [3.15, 3.0]), "0", Want::Mark, ""),
            item(Geo::Line([3.0, 2.85], [3.0, 3.15]), "0", Want::Mark, ""),
        ]))
    });
    // 10: an etched border with cut holes inside it, and a scribe line beside a slot.
    out.push(Case {
        notes: vec!["ALL HOLES AND SLOTS THRU", "ETCH BORDER AND SCRIBE LINE - DO NOT CUT"],
        lines: vec![Line { po: "PO-7110", qty: 4 }],
        ..case(10, "Initech", "An etched border drawn on the cutting layer with six cut holes inside it, and a scribe line on a layer of its own beside a cut slot: the border cut drops the whole hole pattern out of the part, and the holes inside it must still be cut.", with(holes2(), vec![
            item(Geo::Hole(1.5, 1.5, 0.2), "0", Want::Cut, "6X D.20 THRU"),
            item(Geo::Hole(2.25, 1.5, 0.2), "0", Want::Cut, ""),
            item(Geo::Hole(3.0, 1.5, 0.2), "0", Want::Cut, ""),
            item(Geo::Hole(1.5, 2.5, 0.2), "0", Want::Cut, ""),
            item(Geo::Hole(2.25, 2.5, 0.2), "0", Want::Cut, ""),
            item(Geo::Hole(3.0, 2.5, 0.2), "0", Want::Cut, ""),
            item(Geo::Box(1.1, 1.1, 2.3, 1.8), "0", Want::Mark, "ETCH BORDER - DO NOT CUT"),
            item(Geo::Box(4.3, 1.0, 0.3, 2.0), "0", Want::Cut, "SLOT .30 X 2.00 THRU"),
            item(Geo::Line([3.9, 1.0], [3.9, 3.0]), "SCRIBE", Want::Mark, "SCRIBE LINE - ETCH"),
        ]))
    });
    // 11: the print shows where the marking goes, and it is not along the bottom.
    out.push(Case {
        notes: vec!["ALL HOLES AND WINDOW THRU", "MARK PART NUMBER AND PO NUMBER IN AREA SHOWN DASHED", "MARKING AREA IS 2.20 X .50, ITS LOWER-LEFT CORNER AT X2.20 Y2.35 FROM THE PART'S LOWER-LEFT CORNER"],
        lines: vec![Line { po: "PO-7911", qty: 7 }],
        mark_area: Some([2.2, 2.35, 2.2, 0.5]),
        texts: vec![TextWant { all: vec!["PO-7911".into()], any: vec!["PRAC-111".into(), "#REF".into()], what: "a marking text with the part number and PO-7911, in the area the print shows dashed".into(), inside: Some(([2.2 * IN, 2.35 * IN], [4.4 * IN, 2.85 * IN])) }],
        ..case(11, "Acme", "The print shows where the part number and purchase order are marked: a small area between two holes, with a window cut along the bottom where a text lands by default. The text must be in the area, small enough to fit it, and clear of the holes.", with(holes2(), vec![
            item(Geo::Box(0.75, 0.3, 4.5, 0.9), "0", Want::Cut, "WINDOW 4.50 X .90 THRU"),
            item(Geo::Hole(1.5, 2.6, 0.75), "0", Want::Cut, "D.75 THRU"),
            item(Geo::Hole(4.9, 2.6, 0.4), "0", Want::Cut, "D.40 THRU"),
        ]))
    });
    // 12: the drawing's layer says etch and the print says cut. The print decides.
    out.push(Case {
        notes: vec!["ALL HOLES THRU"],
        lines: vec![Line { po: "PO-7112", qty: 5 }],
        ..case(12, "Globex", "A hole the print calls thru is drawn on the ETCH layer beside a box that really is etched: the print decides, so the hole is cut (or asked about) and the box stays a mark. Left as it came in, the part has no hole.", with(holes2(), vec![
            item(Geo::Hole(4.0, 2.0, 0.75), "ETCH", Want::Cut, "D.75 THRU"),
            item(Geo::Box(1.0, 1.5, 1.5, 1.0), "ETCH", Want::Mark, "ETCH LOGO BOX - DO NOT CUT"),
        ]))
    });
    out
}

fn case(n: u32) -> Option<Case> {
    cases().into_iter().find(|c| c.n == n)
}

/// The practice work order a job file came from, by its link.
pub fn number_of(job: &JobFile) -> Option<u32> {
    job.erp.as_ref()?.work_order.as_ref()?.id.strip_prefix(ID)?.parse().ok()
}

/// A number from one of this shop's ids ("practice-3-dxf" → 3).
fn n_of(id: &str) -> Option<u32> {
    id.strip_prefix(ID)?.split('-').next()?.parse().ok()
}

/// Each item's lines, in inches.
fn lines_of(i: &Item) -> Vec<(Vec<P>, bool)> {
    match i.geo {
        Geo::Hole(x, y, d) => vec![((0..48).map(|k| (k as f64 * std::f64::consts::TAU / 48.0).sin_cos()).map(|(s, c)| [x + d / 2.0 * c, y + d / 2.0 * s]).collect(), true)],
        Geo::Box(x, y, w, h) => vec![(vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]], true)],
        Geo::Line(a, b) => vec![(vec![a, b], false)],
        Geo::Letters(x, y, h, t) => crate::font::strokes(t, [x, y], h, 0.0).into_iter().map(|s| (s, false)).collect(),
    }
}

/// The box round an item, in inches.
fn box_of(i: &Item) -> (P, P) {
    let pts: Vec<P> = match i.geo {
        Geo::Hole(x, y, d) => vec![[x - d / 2.0, y - d / 2.0], [x + d / 2.0, y + d / 2.0]],
        _ => lines_of(i).into_iter().flat_map(|l| l.0).collect(),
    };
    let lo = [pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min), pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min)];
    let hi = [pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max), pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max)];
    (lo, hi)
}

/// The part's drawing as a customer sends it: inches, the outline and the
/// holes on layer 0, the rest on the layers the case names, a dimension on DIM.
fn dxf_of(c: &Case) -> String {
    let mut s = String::from("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let mut poly = |layer: &str, pts: &[P], closed: bool| {
        let _ = write!(s, "0\nLWPOLYLINE\n8\n{layer}\n90\n{}\n70\n{}\n", pts.len(), closed as u8);
        for p in pts {
            let _ = write!(s, "10\n{:.6}\n20\n{:.6}\n", p[0], p[1]);
        }
    };
    poly("0", &[[0.0, 0.0], [W, 0.0], [W, H], [0.0, H]], true);
    for i in &c.items {
        match i.geo {
            Geo::Hole(..) => {}
            _ => {
                for (pts, closed) in lines_of(i) {
                    poly(i.layer, &pts, closed);
                }
            }
        }
    }
    poly("DIM", &[[0.0, -0.75], [W, -0.75]], false);
    for i in &c.items {
        if let Geo::Hole(x, y, d) = i.geo {
            let _ = write!(s, "0\nCIRCLE\n8\n{}\n10\n{x}\n20\n{y}\n40\n{}\n", i.layer, d / 2.0);
        }
    }
    s.push_str("0\nENDSEC\n0\nEOF\n");
    s
}

/// The made-up print: the part with a leader and a callout on what the
/// print speaks of, bend lines dashed, its notes underneath. A picture or a
/// PDF, as a print is to whoever reads it.
fn print_of(c: &Case) -> Result<Vec<u8>, String> {
    let mm = |p: P| [p[0] * IN, p[1] * IN];
    let mut d = LineDrawing::default();
    d.lines.push((vec![[0.0, 0.0], mm([W, 0.0]), mm([W, H]), mm([0.0, H])], true, false));
    let shown: Vec<&Item> = c.items.iter().filter(|i| i.on_print).collect();
    for i in &shown {
        for (pts, closed) in lines_of(i) {
            // Dashed: a bend line. A line to etch is drawn solid, as the print would show it.
            d.lines.push((pts.into_iter().map(mm).collect(), closed, i.want == Want::NotMachined));
        }
    }
    // Callouts in a column on the right, each on a leader to its item.
    let said: Vec<&&Item> = shown.iter().filter(|i| !i.callout.is_empty()).collect();
    let x = W * IN + 16.0;
    for (k, i) in said.iter().enumerate() {
        let y = H * IN - 8.0 - k as f64 * (H * IN - 8.0) / said.len().max(1) as f64;
        let (lo, hi) = box_of(i);
        let to = match i.geo {
            Geo::Hole(cx, cy, dd) => mm([cx + dd / 2.0 * 0.7071, cy + dd / 2.0 * 0.7071]),
            Geo::Line(a, b) => mm([(a[0] + b[0]) / 2.0, a[1] + (b[1] - a[1]) * (0.7 - 0.2 * k as f64)]),
            _ => mm([hi[0], (lo[1] + hi[1]) / 2.0]),
        };
        d.lines.push((vec![to, [x - 2.0, y + 1.5]], false, false));
        d.texts.push((i.callout.to_string(), [x, y], 3.2));
    }
    // Where the marking goes: on the print only, dashed, with its own callout.
    if let Some([ax, ay, aw, ah]) = c.mark_area {
        d.lines.push((vec![mm([ax, ay]), mm([ax + aw, ay]), mm([ax + aw, ay + ah]), mm([ax, ay + ah])], true, true));
        d.lines.push((vec![mm([ax + aw / 2.0, ay + ah]), [W * IN / 2.0, H * IN + 4.0]], false, false));
        d.texts.push(("MARKING AREA (DASHED) - NOT A FEATURE OF THE PART".into(), [W * IN / 2.0 - 60.0, H * IN + 5.0], 2.8));
    }
    // Overall sizes, the title and the notes.
    d.lines.push((vec![[0.0, -9.0], [W * IN, -9.0]], false, false));
    d.texts.push((format!("{W:.2}"), [W * IN / 2.0 - 6.0, -16.0], 3.2));
    d.lines.push((vec![[-9.0, 0.0], [-9.0, H * IN]], false, false));
    d.texts.push((format!("{H:.2}"), [-26.0, H * IN / 2.0], 3.2));
    d.texts.push((format!("{}  REV A    {}    MATL: 304 SS .125    INCHES", c.part, c.customer.to_uppercase()), [0.0, H * IN + 14.0], 4.0));
    d.texts.push(("NOTES:".into(), [0.0, -28.0], 3.2));
    for (k, n) in c.notes.iter().enumerate() {
        d.texts.push((format!("{}. {n}", k + 1), [0.0, -36.0 - 7.0 * k as f64], 3.2));
    }
    let low = -36.0 - 7.0 * c.notes.len() as f64 - 6.0;
    d.texts.push(("MADE-UP PRACTICE PRINT - NOT A REAL PART".into(), [0.0, low], 2.6));
    let (min, max) = ([-32.0, low - 8.0], [W * IN + 150.0, H * IN + 26.0]);
    if c.pdf {
        return Ok(super::render::line_drawing_pdf(&d, min, max));
    }
    super::render::line_drawing_png(&d, min, max, 1500)
}

/// The right answers for a practice work order's part.
pub fn answers(n: u32) -> Result<Vec<PartAnswers>, String> {
    let c = case(n).ok_or_else(|| format!("There is no practice work order {n}."))?;
    let mut shapes = vec![Shape { mid: [W * IN / 2.0, H * IN / 2.0], size: [W * IN, H * IN], closed: true, want: Want::Cut, area: false }];
    for i in &c.items {
        let (lo, hi) = box_of(i);
        let whole = Shape { mid: [(lo[0] + hi[0]) / 2.0 * IN, (lo[1] + hi[1]) / 2.0 * IN], size: [(hi[0] - lo[0]) * IN, (hi[1] - lo[1]) * IN], closed: !matches!(i.geo, Geo::Line(..)), want: i.want, area: false };
        // A lettering is one thing, whatever lines its letters are drawn with.
        shapes.push(Shape { area: matches!(i.geo, Geo::Letters(..)), ..whole });
    }
    Ok(vec![PartAnswers { part: format!("{} rev A", c.part), shapes, texts: c.texts.clone(), must_ask: c.must_ask.to_string(), unaligned: false }])
}

/// What a practice work order tries, for the person reading its score.
pub fn tries(n: u32) -> Option<&'static str> {
    case(n).map(|c| c.tries)
}

/// The practice shop as an order system: nothing leaves this PC.
pub struct Practice;

const MATERIAL: &str = "PRACTICE-SS-304-0.125";
const OPERATION: &str = "practice-laser";

fn material() -> Ref {
    Ref { id: MATERIAL.into(), name: "304 SS 1/8\" (practice)".into() }
}
fn operation() -> Ref {
    Ref { id: OPERATION.into(), name: "Practice laser".into() }
}

impl Connector for Practice {
    fn check(&self) -> Result<String, String> {
        Ok("The practice shop: made-up work orders kept in this program.".into())
    }

    fn groups(&self, f: &GroupFilter) -> Result<Vec<Group>, String> {
        let find = f.search.to_lowercase();
        let all: Vec<Case> = cases().into_iter().filter(|c| find.is_empty() || format!("practice-{} {} {}", c.n, c.part, c.customer).to_lowercase().contains(&find)).collect();
        // Every practice order line is on a work order already.
        let open: Vec<OpenOp> = vec![];
        let nests = all.iter().map(|c| NestRef { work_order: Ref { id: format!("{ID}{}", c.n), name: format!("PRACTICE-{}", c.n) }, op_id: format!("{ID}{}-step", c.n), status: "scheduled".into(), op_status: "Ready".into(), sheets: 0, parts: 0, machine_s: 0.0, nested: false }).collect();
        Ok(vec![Group { material: material(), operation: operation(), earliest_start: String::new(), open, nests }])
    }

    fn work_package(&self, ops: &[(String, String, String)]) -> Result<WorkPackage, String> {
        let mut parts = vec![];
        for (job, op, itm) in ops {
            let c = n_of(job).and_then(case).ok_or_else(|| format!("{job} isn't a practice order"))?;
            let k: usize = job.rsplit('-').next().and_then(|x| x.parse().ok()).unwrap_or(0);
            let line = c.lines.get(k).ok_or_else(|| format!("{job} isn't a practice order"))?;
            parts.push(CutPart {
                demand: Demand { provider: Provider::Fulcrum, job_id: job.clone(), job_name: format!("J-{}{}", c.part, ["", "-B"][k.min(1)]), op_id: op.clone(), item_to_make_id: itm.clone(), item_id: format!("{ID}{}-item", c.n), qty: 0, customer: c.customer.into(), due: String::new(), drawing_id: String::new(), drawing_name: String::new(), order: Default::default() },
                qty: line.qty as f64,
                item: Ref { id: format!("{ID}{}-item", c.n), name: c.part.into() },
                item_number: c.part.into(),
                revision: "A".into(),
                material: Some(MaterialInfo { shape_id: MATERIAL.into(), name: material().name, material_name: "Stainless Steel 304 Sheet".into(), grade: "304".into(), thickness_mm: Some(0.125 * IN), thickness_text: "1/8\"".into(), form: "sheet".into() }),
                drawings: vec![DrawingRef { id: format!("{ID}{}-dxf", c.n), file_name: format!("{}.dxf", c.part), op_specific: false }],
                rework: false,
                multi_material: false,
                nested_on: None,
            });
        }
        Ok(WorkPackage { parts, skipped: vec![] })
    }

    fn download(&self, d: &DrawingRef) -> Result<Vec<u8>, String> {
        let c = n_of(&d.id).and_then(case).ok_or_else(|| format!("{} isn't a practice file", d.id))?;
        if d.id.ends_with("-print") { print_of(&c) } else { Ok(dxf_of(&c).into_bytes()) }
    }

    fn send_nest(&self, _job_name: &str, _link: &erp::ErpJob, _ops: &[(String, String)], _nest: &NestReport) -> Result<SendResult, String> {
        Err("A practice work order is never sent anywhere.".into())
    }

    fn stations(&self) -> Result<Vec<StationInfo>, String> {
        Ok(vec![])
    }

    fn work_order_steps(&self, work_order_id: &str) -> Result<Vec<WorkOrderStep>, String> {
        let c = n_of(work_order_id).and_then(case).ok_or_else(|| format!("{work_order_id} isn't a practice work order"))?;
        let job_ops = (0..c.lines.len()).map(|k| (format!("{ID}{}-job-{k}", c.n), format!("J-{}{}", c.part, ["", "-B"][k.min(1)]), format!("{ID}{}-op-{k}", c.n), format!("{ID}{}-itm-{k}", c.n))).collect();
        Ok(vec![WorkOrderStep { id: format!("{ID}{}-step", c.n), order: 1, status: "ready".into(), operation: operation(), equipment: Default::default(), start: String::new(), nested: false, job_ops }])
    }

    fn attachments(&self, item_id: &str, _job_id: &str) -> Result<Vec<Attachment>, String> {
        let c = n_of(item_id).and_then(case).ok_or_else(|| format!("{item_id} isn't a practice item"))?;
        Ok(vec![Attachment { id: format!("{ID}{}-dxf", c.n), name: format!("{}.dxf", c.part), size: 0 }, Attachment { id: format!("{ID}{}-print", c.n), name: format!("{} print.{}", c.part, if c.pdf { "pdf" } else { "png" }), size: 0 }])
    }

    fn job_papers(&self, job_id: &str) -> Result<JobPapers, String> {
        let c = n_of(job_id).and_then(case).ok_or_else(|| format!("{job_id} isn't a practice order"))?;
        let k: usize = job_id.rsplit('-').next().and_then(|x| x.parse().ok()).unwrap_or(0);
        let line = c.lines.get(k).ok_or_else(|| format!("{job_id} isn't a practice order"))?;
        Ok(JobPapers { notes: c.job_notes.into(), po: line.po.into(), sales_order: format!("SO-{}", 7000 + c.n * 10 + k as u32), routing: vec![], ..Default::default() })
    }

    fn work_order_named(&self, name: &str) -> Result<Option<Ref>, String> {
        let n: Option<u32> = name.trim().to_lowercase().strip_prefix("practice-").and_then(|k| k.parse().ok());
        Ok(n.and_then(case).map(|c| Ref { id: format!("{ID}{}", c.n), name: format!("PRACTICE-{}", c.n) }))
    }

    /// The practice shop writes its routing notes where the shop it stands
    /// for does: on the laser operation's instructions.
    fn line_instructions(&self, job_id: &str, _item_to_make_id: &str) -> Result<Vec<(String, String, String)>, String> {
        let c = n_of(job_id).and_then(case).ok_or_else(|| format!("{job_id} isn't a practice order"))?;
        let k: usize = job_id.rsplit('-').next().and_then(|x| x.parse().ok()).unwrap_or(0);
        Ok(if c.routing_notes.is_empty() { vec![] } else { vec![(format!("{ID}{}-op-{k}", c.n), operation().name, c.routing_notes.to_string())] })
    }
}

/// The practice drawing read whole (every layer but the dimensions kept),
/// to check the answers line up with what the drawing reader makes of it.
#[cfg(test)]
pub fn whole_part(n: u32) -> Vec<crate::dxf::Contour> {
    use crate::dxf::LayerRole;
    let c = case(n).unwrap();
    let d = crate::dxf::read_in(&dxf_of(&c), IN).unwrap();
    let roles: BTreeMap<String, LayerRole> = d.layers().keys().map(|l| (l.clone(), if l == "DIM" { LayerRole::Ignore } else { LayerRole::Cut })).collect();
    crate::dxf::build(&d, &roles).unwrap().0.contour_list()
}

/// How many practice work orders there are.
#[cfg(test)]
pub fn count() -> u32 {
    cases().len() as u32
}
