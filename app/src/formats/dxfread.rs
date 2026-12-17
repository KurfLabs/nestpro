//! The DXF reader's objects (JOB-20): every drawing object of the ENTITIES and
//! BLOCKS sections becomes the same object the DWG reader makes, and both go
//! through one geometry step — object planes (DW7, a −Z extrusion mirrors),
//! block inserts (DW8), ellipses (DW9), splines (DW10), texts (DW11), smoothed
//! and 3D polylines (DW12). Only model space is read (DW6, DX1).

use super::dwg::geom::{draw, Db};
use super::dwg::objects::{Kind, Obj, Spline, V3};
use crate::dxf::Drawing;
use std::collections::HashMap;

/// Reading choices (the DWG reader's, DW6 / DW8 / DW13).
#[derive(Debug, Clone)]
pub struct Options {
    /// Also read paper space (title blocks, sheet borders).
    pub paper_space: bool,
    pub explode_blocks: bool,
    pub skip_invisible: bool,
    /// mm per drawing unit for a file that doesn't say (`$INSUNITS`); 1 = mm.
    pub unit_mm: f64,
}

impl Default for Options {
    fn default() -> Self {
        Options { paper_space: false, explode_blocks: true, skip_invisible: false, unit_mm: 1.0 }
    }
}

/// Group codes of one object: (code, value) in file order.
struct Rec<'a> {
    name: &'a str,
    data: &'a [(i32, &'a str)],
}

impl<'a> Rec<'a> {
    fn f(&self, c: i32) -> Option<f64> {
        self.data.iter().find(|x| x.0 == c).and_then(|x| x.1.parse::<f64>().ok()).filter(|v| v.is_finite())
    }
    /// A coordinate, size or angle (codes 10–59, 210–239) written but not a
    /// number: the object is damaged (left out and named, DW5), never drawn
    /// with a 0 in its place. A value left out keeps its default.
    fn has_bad_number(&self) -> bool {
        self.data.iter().any(|&(c, v)| ((10..=59).contains(&c) || (210..=239).contains(&c)) && !v.parse::<f64>().is_ok_and(f64::is_finite))
    }
    /// Whether a code the object needs is left out (a LINE without its end's
    /// y, a CIRCLE without its radius…): the object is damaged (DW5).
    fn lacks(&self, codes: &[i32]) -> bool {
        codes.iter().any(|&c| !self.data.iter().any(|x| x.0 == c))
    }
    fn n(&self, c: i32, def: f64) -> f64 {
        self.f(c).unwrap_or(def)
    }
    fn i(&self, c: i32) -> i64 {
        self.f(c).map_or(0, |v| v as i64)
    }
    fn s(&self, c: i32) -> Option<&'a str> {
        self.data.iter().find(|x| x.0 == c).map(|x| x.1)
    }
    fn p(&self, c: i32) -> V3 {
        [self.n(c, 0.0), self.n(c + 10, 0.0), self.n(c + 20, 0.0)]
    }
    /// Extrusion direction (210/220/230), default +Z.
    fn ext(&self) -> V3 {
        [self.n(210, 0.0), self.n(220, 0.0), self.n(230, 1.0)]
    }
    /// Every value of a code, in order (spline knots, weights).
    fn all(&self, c: i32) -> Vec<f64> {
        self.data.iter().filter(|x| x.0 == c).filter_map(|x| x.1.parse::<f64>().ok()).collect()
    }
    /// Every point of a code (spline control / fit points): x from `c`, y from
    /// c+10, z from c+20 (z may be left out). `None` when a point has no y, or
    /// a y with no x before it: the object is damaged (DW5), never drawn with a
    /// 0 in place of a missing coordinate.
    fn points(&self, c: i32) -> Option<Vec<V3>> {
        let mut out: Vec<V3> = vec![];
        let mut has_y = true;
        for &(code, v) in self.data {
            let v = v.parse::<f64>().unwrap_or(0.0);
            if code == c {
                if !has_y {
                    return None;
                }
                out.push([v, 0.0, 0.0]);
                has_y = false;
            } else if code == c + 10 {
                let p = out.last_mut().filter(|_| !has_y)?;
                p[1] = v;
                has_y = true;
            } else if code == c + 20 {
                if let Some(p) = out.last_mut() {
                    p[2] = v;
                }
            }
        }
        has_y.then_some(out)
    }
}

/// Split the group-code pairs from `start` into objects (each starts at code 0)
/// until ENDSEC.
fn records<'a>(pairs: &'a [(i32, &'a str)], start: usize) -> Vec<Rec<'a>> {
    let mut out = vec![];
    let mut k = start;
    while k < pairs.len() {
        if pairs[k].0 != 0 {
            k += 1;
            continue;
        }
        if pairs[k].1 == "ENDSEC" {
            break;
        }
        let mut j = k + 1;
        while j < pairs.len() && pairs[j].0 != 0 {
            j += 1;
        }
        out.push(Rec { name: pairs[k].1, data: &pairs[k + 1..j] });
        k = j;
    }
    out
}

fn section(pairs: &[(i32, &str)], name: &str) -> Option<usize> {
    pairs.windows(2).position(|w| w[0] == (0, "SECTION") && w[1] == (2, name)).map(|i| i + 2)
}

struct Builder {
    db: Db,
    next: u64,
    layer_ids: HashMap<String, u64>,
    block_ids: HashMap<String, u64>,
}

impl Builder {
    fn handle(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn layer(&mut self, r: &Rec) -> u64 {
        let name = r.s(8).unwrap_or("0");
        *self.layer_ids.entry(name.to_string()).or_insert_with(|| {
            self.next += 1;
            self.db.layers.insert(self.next, name.to_string());
            self.next
        })
    }

    fn block(&mut self, name: &str) -> u64 {
        *self.block_ids.entry(name.to_uppercase()).or_insert_with(|| {
            self.next += 1;
            self.next
        })
    }

    fn add(&mut self, kind: Kind, r: &Rec, owner: Option<u64>, entmode: u8) -> u64 {
        let handle = self.handle();
        let layer = Some(self.layer(r));
        let invisible = r.i(60) == 1;
        if let Some(o) = owner {
            self.db.owned.entry(o).or_default().push(handle);
        }
        // DX3: the object's own line type (6), when it isn't its layer's.
        if let Some(t) = r.s(6).map(str::trim).filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("BYLAYER")) {
            self.db.ltypes.insert(handle, t.to_string());
        }
        // DX5: its own colour (62: 0 BYBLOCK, 256 BYLAYER, left out BYLAYER;
        // 420 a true colour). DX6: its handle (5), else its place in the file.
        let aci = r.f(62).map_or(256, |v| v as i64);
        let rgb = r.f(420).map(|v| (v as i64 & 0xFF_FFFF) as u32);
        if aci != 256 || rgb.is_some() {
            self.db.colours.insert(handle, (aci, rgb));
        }
        let name = r.s(5).map(|h| h.trim().to_ascii_uppercase()).filter(|h| !h.is_empty()).unwrap_or_else(|| format!("#{}", self.db.order.len() + 1));
        self.db.names.insert(handle, name);
        self.db.order.push(handle);
        self.db.objs.insert(handle, Obj { handle, kind, entmode, owner, layer, invisible, next: None });
        handle
    }

    /// The drawing's layer and line type tables (DX3): which layers are frozen
    /// or off, each layer's line type, and which line types have dashes.
    fn tables(&mut self, recs: &[Rec]) {
        let mut broken = std::collections::HashSet::new();
        let mut any_ltype = false;
        for r in recs {
            match r.name {
                "LTYPE" => {
                    any_ltype = true;
                    // 73 = number of dash elements; 0 is a solid line.
                    if let Some(n) = r.s(2).filter(|_| r.i(73) > 0) {
                        broken.insert(n.trim().to_ascii_uppercase());
                    }
                }
                "LAYER" => {
                    let Some(name) = r.s(2) else { continue };
                    let info = super::dwg::geom::LayerInfo {
                        frozen: r.i(70) & 1 != 0,
                        // A negative colour number is how a layer is turned off.
                        off: r.i(62) < 0,
                        ltype: r.s(6).unwrap_or("").trim().to_string(),
                        // DX5: the colour its BYLAYER objects take (the number
                        // without the sign that turns the layer off).
                        colour: crate::dxf::Colour { aci: u8::try_from(r.i(62).unsigned_abs()).ok().filter(|a| *a >= 1), rgb: r.f(420).map(|v| (v as i64 & 0xFF_FFFF) as u32) },
                    };
                    self.db.layer_info.insert(name.chars().take(255).collect::<String>().to_uppercase(), info);
                }
                _ => {}
            }
        }
        if any_ltype {
            self.db.broken = Some(broken);
        }
    }

    /// The objects of one section; `owner` = the block they belong to, if any.
    fn entities(&mut self, recs: &[Rec], mut owner: Option<u64>, in_blocks: bool) {
        // An old-style POLYLINE collects its VERTEX objects until SEQEND.
        let mut poly: Option<(usize, Vec<u64>, bool)> = None;
        for (idx, r) in recs.iter().enumerate() {
            // DX1: paper-space objects (code 67 = 1) are marked so they're left out.
            let entmode = entmode_of(owner, r);
            match r.name {
                "BLOCK" if in_blocks => {
                    let name = r.s(2).or(r.s(3)).unwrap_or("");
                    let h = self.block(name);
                    // External references (flag 4) bring no geometry of their own.
                    if r.i(70) & 4 == 0 {
                        self.db.blocks.insert(h, (name.to_string(), r.p(10)));
                    }
                    owner = Some(h);
                }
                "ENDBLK" if in_blocks => owner = None,
                "VERTEX" => {
                    if let Some((_, v, bad)) = poly.as_mut() {
                        *bad |= r.has_bad_number() || r.lacks(&[10, 20]);
                        let kind = Kind::Vertex { flags: r.i(70) as u8, pt: r.p(10), bulge: r.n(42, 0.0) };
                        let h = self.add(kind, r, None, 0);
                        v.push(h);
                    }
                }
                "SEQEND" => {
                    if let Some((pi, verts, bad)) = poly.take() {
                        self.polyline(&recs[pi], verts, bad, owner, entmode_of(owner, &recs[pi]));
                    }
                }
                _ => {
                    if let Some((pi, verts, bad)) = poly.take() {
                        // A POLYLINE without SEQEND ends at the next object.
                        self.polyline(&recs[pi], verts, bad, owner, entmode_of(owner, &recs[pi]));
                    }
                    if r.name == "POLYLINE" {
                        poly = Some((idx, vec![], r.has_bad_number()));
                        continue;
                    }
                    if let Some(kind) = self.kind(r) {
                        self.add(kind, r, owner, entmode);
                    }
                }
            }
        }
        if let Some((pi, verts, bad)) = poly.take() {
            self.polyline(&recs[pi], verts, bad, owner, entmode_of(owner, &recs[pi]));
        }
    }

    fn polyline(&mut self, r: &Rec, verts: Vec<u64>, bad: bool, owner: Option<u64>, entmode: u8) {
        let flags = r.i(70);
        // DW12: polygon meshes (16) and polyface meshes (64) aren't outlines.
        let kind = if bad {
            Kind::Skip { name: "damaged POLYLINE".into(), annotation: false }
        } else if flags & (16 | 64) != 0 {
            Kind::Skip { name: "POLYLINE mesh".into(), annotation: false }
        } else {
            Kind::Poly { three_d: flags & 8 != 0, closed: flags & 1 != 0, spline_fit: flags & 4 != 0, elev: r.n(30, 0.0), ext: r.ext(), owned: verts, first: None, last: None }
        };
        self.add(kind, r, owner, entmode);
    }

    fn kind(&mut self, r: &Rec) -> Option<Kind> {
        let deg = |v: f64| v.to_radians();
        let drawn = matches!(r.name, "LINE" | "CIRCLE" | "ARC" | "LWPOLYLINE" | "ELLIPSE" | "SPLINE" | "TEXT" | "MTEXT" | "INSERT");
        // The codes each kind of object can't do without (z values, extrusion
        // and angles of text may be left out and take their defaults).
        let needs: &[i32] = match r.name {
            "LINE" => &[10, 20, 11, 21],
            "CIRCLE" => &[10, 20, 40],
            "ARC" => &[10, 20, 40, 50, 51],
            "ELLIPSE" => &[10, 20, 11, 21, 40],
            "TEXT" | "MTEXT" | "INSERT" => &[10, 20],
            _ => &[],
        };
        if drawn && (r.has_bad_number() || r.lacks(needs)) {
            return Some(Kind::Skip { name: format!("damaged {}", r.name), annotation: false });
        }
        Some(match r.name {
            "LINE" => Kind::Line { a: r.p(10), b: r.p(11) },
            "CIRCLE" => Kind::Circle { c: r.p(10), r: r.n(40, 0.0), ext: r.ext() },
            "ARC" => Kind::Arc { c: r.p(10), r: r.n(40, 0.0), a0: deg(r.n(50, 0.0)), a1: deg(r.n(51, 360.0)), ext: r.ext() },
            "LWPOLYLINE" => {
                // Each corner is 10 (x) then 20 (y), with an optional bulge (42). A
                // corner without its y, a number that isn't one, or fewer corners than
                // the count (90) says makes the polyline damaged: it is left out and
                // named in the notes (DW5), never drawn with a corner missing.
                let mut verts: Vec<([f64; 2], f64)> = vec![];
                let mut cur: Option<([f64; 2], bool)> = None;
                let mut bad = false;
                for &(c, v) in r.data {
                    let x = v.parse::<f64>().ok().filter(|x| x.is_finite());
                    match c {
                        10 => {
                            if let Some((p, has_y)) = cur.take() {
                                bad |= !has_y;
                                verts.push((p, 0.0));
                            }
                            bad |= x.is_none();
                            cur = Some(([x.unwrap_or(0.0), 0.0], false));
                        }
                        20 => match cur.as_mut() {
                            Some((p, has_y)) if !*has_y => {
                                bad |= x.is_none();
                                p[1] = x.unwrap_or(0.0);
                                *has_y = true;
                            }
                            _ => bad = true,
                        },
                        42 => match cur.take() {
                            Some((p, true)) => {
                                bad |= x.is_none();
                                verts.push((p, x.unwrap_or(0.0)));
                            }
                            _ => bad = true,
                        },
                        _ => {}
                    }
                }
                if let Some((p, has_y)) = cur.take() {
                    bad |= !has_y;
                    verts.push((p, 0.0));
                }
                if r.f(90).is_some_and(|n| n as usize != verts.len()) {
                    bad = true;
                }
                if bad {
                    Kind::Skip { name: "damaged LWPOLYLINE".into(), annotation: false }
                } else {
                    Kind::LwPoly { closed: r.i(70) & 1 == 1, elev: r.n(38, 0.0), ext: r.ext(), verts }
                }
            }
            "ELLIPSE" => Kind::Ellipse { c: r.p(10), major: r.p(11), ext: r.ext(), ratio: r.n(40, 1.0), t0: r.n(41, 0.0), t1: r.n(42, std::f64::consts::TAU) },
            "SPLINE" => {
                let (Some(ctrl), Some(fit)) = (r.points(10), r.points(11)) else {
                    return Some(Kind::Skip { name: "damaged SPLINE".into(), annotation: false });
                };
                let knots = r.all(40);
                let mut weights = r.all(41);
                let flags = r.i(70);
                // DW10: counts the spline declares (72 knots, 73 control points,
                // 74 fit points) must match what it holds, and weights, when
                // given, one per control point (left out they are all 1, which
                // DXF allows even for a rational spline); otherwise it is damaged
                // (left out and named), never drawn some other way.
                let declared = |c: i32, have: usize| r.f(c).is_none_or(|n| n as usize == have);
                if !declared(72, knots.len()) || !declared(73, ctrl.len()) || !declared(74, fit.len()) || (!weights.is_empty() && weights.len() != ctrl.len()) {
                    return Some(Kind::Skip { name: "damaged SPLINE".into(), annotation: false });
                }
                if weights.is_empty() {
                    weights = vec![1.0; ctrl.len()];
                }
                Kind::Spline(Spline {
                    degree: r.i(71).clamp(1, 25) as usize,
                    closed: flags & 1 != 0,
                    knots,
                    ctrl,
                    weights,
                    fit,
                    beg_tan: r.p(12),
                    end_tan: r.p(13),
                })
            }
            "TEXT" => Kind::Text { pt: r.p(10), ext: r.ext(), rot: deg(r.n(50, 0.0)), h: r.n(40, 5.0), s: r.s(1).unwrap_or("").to_string() },
            "MTEXT" => {
                // The text comes in pieces: 3 (any number), then 1.
                let s: String = r.data.iter().filter(|x| x.0 == 3 || x.0 == 1).map(|x| x.1).collect();
                // Direction from 11/21/31, else the rotation (50, in radians for MTEXT).
                let xdir = if r.f(11).is_some() || r.f(21).is_some() {
                    r.p(11)
                } else {
                    let a = r.n(50, 0.0);
                    [a.cos(), a.sin(), 0.0]
                };
                // IMP-2: the point is the attachment point (71).
                Kind::MText { pt: r.p(10), xdir, h: r.n(40, 5.0), attach: super::dwg::objects::mtext_attach(r.i(71)), s }
            }
            "INSERT" => {
                let block = self.block(r.s(2).unwrap_or(""));
                Kind::Insert {
                    block,
                    pt: r.p(10),
                    scale: [r.n(41, 1.0), r.n(42, 1.0), r.n(43, 1.0)],
                    rot: deg(r.n(50, 0.0)),
                    ext: r.ext(),
                    cols: r.i(70).clamp(1, u16::MAX as i64) as u16,
                    rows: r.i(71).clamp(1, u16::MAX as i64) as u16,
                    dc: r.n(44, 0.0),
                    dr: r.n(45, 0.0),
                }
            }
            // Annotations: not part geometry, not reported (as before, DF5).
            "DIMENSION" | "POINT" | "HATCH" | "ATTRIB" | "ATTDEF" | "VIEWPORT" | "LEADER" | "MLEADER" | "MULTILEADER" | "TOLERANCE" | "WIPEOUT" | "IMAGE" => {
                Kind::Skip { name: r.name.to_string(), annotation: true }
            }
            other => Kind::Skip { name: other.to_string(), annotation: false },
        })
    }
}

fn entmode_of(owner: Option<u64>, r: &Rec) -> u8 {
    if owner.is_some() { 0 } else if r.i(67) == 1 { 1 } else { 2 }
}

/// Read the drawing objects of a DXF's group-code pairs.
/// mm per unit from the HEADER's `$INSUNITS` (9 $INSUNITS, then 70 <value>).
fn header_units(pairs: &[(i32, &str)]) -> Option<f64> {
    let i = pairs.iter().position(|p| *p == (9, "$INSUNITS"))?;
    let v = pairs.get(i + 1).filter(|p| p.0 == 70)?.1.parse().ok()?;
    crate::integrations::insunits_mm(v)
}

fn database(pairs: &[(i32, &str)]) -> Result<Db, String> {
    let start = section(pairs, "ENTITIES").ok_or("This file has no drawing (ENTITIES section) — is it an ASCII DXF?")?;
    let mut b = Builder { db: Db::default(), next: 0, layer_ids: HashMap::new(), block_ids: HashMap::new() };
    if let Some(ts) = section(pairs, "TABLES") {
        b.tables(&records(pairs, ts));
    }
    if let Some(bs) = section(pairs, "BLOCKS") {
        b.entities(&records(pairs, bs), None, true);
    }
    b.entities(&records(pairs, start), None, false);

    Ok(b.db)
}

/// TU869–871. Use the same object reader for a group of features.
/// Work in one plane in model space. Preserve provenance until placement.
pub(crate) struct FaceDrawing {
    pub drawing: Drawing,
    pub details: Vec<super::dwg::geom::FlatDetail>,
    pub mm_per_unit: f64,
    pub declared_units: bool,
    pub paper: usize,
}

// TU871. The general drawing reader can recover incomplete drafting data.
// A face pattern must never borrow a vertex from the next outline or
// silently choose the first of two definitions of the same block.
fn face_records(pairs: &[(i32, &str)], section_name: &str) -> Result<(), String> {
    let Some(start) = section(pairs, section_name) else { return Ok(()) };
    if pairs.get(start).is_none_or(|p| p.0 != 0) {
        return Err(format!("Check the first record in the DXF {section_name} section."));
    }
    let blocks = section_name == "BLOCKS";
    let mut names = std::collections::BTreeSet::new();
    let mut inside = false;
    let mut polyline = false;
    for r in records(pairs, start) {
        let bad = || format!("Check the {} record in DXF {section_name}. Export a complete outline.", r.name);
        if r.name.is_empty() || (polyline && !matches!(r.name, "VERTEX" | "SEQEND")) {
            return Err(bad());
        }
        for &(c, v) in r.data {
            if matches!(c, 60 | 62 | 66 | 67 | 70..=74 | 90) && v.parse::<i32>().is_err() {
                return Err(bad());
            }
            if section_name != "TABLES" && matches!(c, 60 | 67) && !matches!(v.parse::<i32>(), Ok(0 | 1)) {
                return Err(bad());
            }
        }
        if section_name == "TABLES" {
            continue;
        }
        if r.s(8).is_some_and(|v| v.is_empty() || v.len() > 1024) {
            return Err(bad());
        }
        match r.name {
            "BLOCK" => {
                let name = r.s(2).or_else(|| r.s(3)).filter(|v| !v.is_empty()).ok_or_else(bad)?;
                if !blocks || inside || r.has_bad_number() || !names.insert(name.to_uppercase()) {
                    return Err(bad());
                }
                inside = true;
            }
            "ENDBLK" if inside => inside = false,
            "ENDBLK" => return Err(bad()),
            _ if blocks && !inside => return Err(bad()),
            "VERTEX" if !polyline => return Err(bad()),
            "SEQEND" => polyline = false,
            "POLYLINE" => {
                if r.i(70) & 6 != 0 {
                    return Err("Explode fitted polylines into plain outlines before placing a DXF pattern.".into());
                }
                polyline = true;
            }
            "INSERT"
                if r.s(2).is_none_or(str::is_empty)
                    || [70, 71].iter().any(|&c| r.s(c).is_some() && !(1..=10000).contains(&r.i(c)))
                    || [41, 42, 43].iter().any(|&c| r.f(c) == Some(0.)) =>
            {
                return Err(bad());
            }
            _ => {}
        }
        if matches!(
            r.name,
            "LINE" | "CIRCLE" | "ARC" | "ELLIPSE" | "INSERT" | "LWPOLYLINE" | "POLYLINE" | "SPLINE" | "VERTEX"
        ) {
            let mut seen = std::collections::BTreeSet::new();
            for &(c, _) in r.data {
                let repeated = match r.name {
                    "LWPOLYLINE" => matches!(c, 10 | 20 | 40..=42),
                    "SPLINE" => matches!(c, 10 | 11 | 20 | 21 | 30 | 31 | 40 | 41),
                    _ => false,
                };
                if !repeated
                    && matches!(c,8|10..=13|20..=23|30..=33|38..=45|50|51|60|67|70..=74|90|210|220|230)
                    && !seen.insert(c)
                {
                    return Err(bad());
                }
            }
            // A polyline width is an area. A thickness extrudes a path.
            // The pattern accepts unambiguous planar curves and centrelines.
            if r.n(39, 0.) != 0.
                || (matches!(r.name, "POLYLINE" | "LWPOLYLINE" | "VERTEX")
                    && r.data.iter().any(|&(c, v)| matches!(c, 40 | 41 | 43) && v.parse::<f64>() != Ok(0.)))
            {
                return Err("Export the outlines as planar curves without thickness or polyline width.".into());
            }
            if r.ext().iter().all(|v| v.abs() < 1e-12) {
                return Err(bad());
            }
        }
    }
    if inside || polyline {
        return Err("Finish each DXF block and polyline before importing.".into());
    }
    Ok(())
}

pub(crate) fn face_drawing(text: &str, fallback: f64) -> Result<FaceDrawing, String> {
    if text.contains('\0') {
        return Err("Export the face drawing as an ASCII DXF.".into());
    }
    let mut lines = crate::dxf::text_lines(text);
    let mut pairs = Vec::new();
    let mut section_name = None;
    let mut sections = std::collections::BTreeSet::new();
    let mut line_number = 0;
    let mut unit = None;
    let mut end = false;
    while let Some(line) = lines.next() {
        if line.trim().is_empty() && end {
            continue;
        }
        line_number += 2;
        let malformed = || format!("Check the DXF code and value at line {}.", line_number - 1);
        let code = line.trim().parse::<i32>().map_err(|_| malformed())?;
        let value = lines.next().ok_or_else(malformed)?.trim();
        if code == 999 {
            continue;
        }
        if end || pairs.len() >= 500_000 {
            return Err("Export one complete DXF with at most 500000 group pairs.".into());
        }
        if !(0..=1071).contains(&code)
            || (section_name.is_none()
                && !matches!((code, value), (0, "SECTION" | "EOF"))
                && pairs.last() != Some(&(0, "SECTION")))
        {
            return Err(malformed());
        }
        if pairs.last() == Some(&(0, "SECTION")) {
            if code != 2 || section_name.is_some() {
                return Err("Check the DXF section headings.".into());
            }
            section_name = Some(value);
            if value.is_empty() || !sections.insert(value) {
                return Err("Give each DXF section a unique name.".into());
            }
        }
        if section_name == Some("HEADER") && pairs.last() == Some(&(9, "$INSUNITS")) {
            if code != 70 || unit.is_some() {
                return Err("Give the face drawing one valid drawing unit.".into());
            }
            unit = Some(value.parse::<i32>().map_err(|_| "Check the DXF drawing unit.")?);
        }
        if code == 0 && value == "ENDSEC" && section_name.take().is_none() {
            return Err("Check the DXF section endings.".into());
        }
        end = code == 0 && value == "EOF";
        pairs.push((code, value));
    }
    if section_name.is_some() || !sections.contains("ENTITIES") || !end {
        return Err("Export a complete ASCII DXF with one ENTITIES section and a final EOF.".into());
    }
    let declared_units = unit.is_some_and(|v| v != 0);
    let mm_per_unit = if let Some(v) = unit.filter(|v| *v != 0) {
        crate::integrations::insunits_mm(v)
            .ok_or("Export in mm, cm, metres, feet or inches. The stated DXF unit is unsupported.")?
    } else {
        fallback
    };
    for name in ["TABLES", "BLOCKS", "ENTITIES"] {
        face_records(&pairs, name)?;
    }
    let db = database(&pairs)?;
    let paper = db.order.iter().filter(|h| db.objs[h].entmode == 1).count();
    let (drawing, details) = super::dwg::geom::flat_drawing(&db, mm_per_unit)?;
    if drawing.pieces.is_empty() || drawing.pieces.len() != details.len() {
        return Err("No usable paths in DXF model space. Export the outlines or mark strokes.".into());
    }
    Ok(FaceDrawing { drawing, details, mm_per_unit, declared_units, paper })
}

pub fn read(pairs: &[(i32, &str)], opts: &Options) -> Result<Drawing, String> {
    let db = database(pairs)?;
    // The drawing's own unit ($INSUNITS), else the caller's: everything is
    // placed in mm, so arcs are split within ARC_CHORD_ERR mm and an inch
    // drawing comes in at size with round holes (IU1).
    let u = header_units(pairs).unwrap_or(opts.unit_mm);
    let (mut d, depth_hit) = draw(&db, u, opts.paper_space, opts.explode_blocks, opts.skip_invisible)?;
    let paper = db.order.iter().map(|h| &db.objs[h]).filter(|o| o.entmode == 1 && !opts.paper_space && !matches!(o.kind, Kind::Skip { annotation: true, .. })).count();
    if paper > 0 {
        d.report.skipped.push(format!("{paper} paper-space objects"));
    }
    if depth_hit {
        d.report.skipped.push("blocks nested more than 16 deep".into());
    }
    if d.pieces.is_empty() {
        return Err("No lines, arcs, circles or polylines were found in the drawing.".into());
    }
    Ok(d)
}

#[cfg(test)]
mod tests {
    use crate::dxf::{build, read, read_with};
    use std::collections::BTreeMap;

    fn dxf(blocks: &str, entities: &str) -> String {
        let b = if blocks.is_empty() { String::new() } else { format!("0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n") };
        format!("{b}0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n")
    }

    fn bbox(d: &crate::dxf::Drawing) -> [f64; 4] {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for p in d.pieces.iter().flat_map(|p| &p.pts) {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        b
    }

    #[test]
    fn the_header_gives_the_drawing_unit() {
        let width = |header: &str| {
            let text = format!("0\nSECTION\n2\nHEADER\n{header}0\nENDSEC\n{}", dxf("", "0\nLINE\n8\nCUT\n10\n0\n20\n0\n11\n1\n21\n0\n"));
            let b = bbox(&read(&text).unwrap());
            b[2] - b[0]
        };
        assert!((width("9\n$INSUNITS\n70\n1\n") - 25.4).abs() < 1e-9, "inch");
        assert!((width("  9\n$INSUNITS\n 70\n     4\n") - 1.0).abs() < 1e-9, "mm, padded as CAD programs write it");
        assert!((width("  9\n$INSUNITS\n 70\n     1\n") - 25.4).abs() < 1e-9, "inch, padded");
        assert!((width("9\n$INSUNITS\n70\n0\n") - 1.0).abs() < 1e-9, "unitless: the caller's unit");
    }

    #[test]
    fn a_mirrored_arc_lands_on_the_mirrored_side() {
        // DW7: centre (50,0) in a plane seen from below (extrusion 0,0,-1) is at x = -50.
        let d = read(&dxf("", "0\nARC\n8\nCUT\n10\n50\n20\n0\n30\n0\n40\n10\n50\n0\n51\n180\n210\n0\n220\n0\n230\n-1\n")).unwrap();
        let b = bbox(&d);
        assert!((b[0] + 60.0).abs() < 1e-6 && (b[2] + 40.0).abs() < 1e-6, "{b:?}");
        assert!((b[3] - 10.0).abs() < 1e-6, "the arc still bulges up: {b:?}");
    }

    #[test]
    fn an_ellipse_is_a_closed_piece() {
        // DW9: 40 × 20 mm ellipse round the origin.
        let d = read(&dxf("", "0\nELLIPSE\n8\n0\n10\n0\n20\n0\n30\n0\n11\n20\n21\n0\n31\n0\n40\n0.5\n41\n0\n42\n6.283185307179586\n")).unwrap();
        assert!(d.pieces[0].closed);
        let b = bbox(&d);
        assert!((b[2] - 20.0).abs() < 1e-6 && (b[3] - 10.0).abs() < 0.1, "{b:?}");
        let (g, _) = build(&d, &BTreeMap::new()).unwrap();
        assert!((g.w - 40.0).abs() < 1e-6);
    }

    #[test]
    fn a_spline_follows_its_control_points() {
        // DW10: clamped quadratic (0,0) (10,20) (20,0) peaks at (10,10).
        let s = "0\nSPLINE\n8\n0\n70\n8\n71\n2\n72\n6\n73\n3\n40\n0\n40\n0\n40\n0\n40\n1\n40\n1\n40\n1\n\
10\n0\n20\n0\n30\n0\n10\n10\n20\n20\n30\n0\n10\n20\n20\n0\n30\n0\n";
        let d = read(&dxf("", s)).unwrap();
        let b = bbox(&d);
        assert!((b[2] - 20.0).abs() < 1e-9 && (b[3] - 10.0).abs() < 0.1, "{b:?}");
    }

    #[test]
    fn blocks_are_exploded_with_their_insert() {
        // DW8: a 10 mm hole block (on layer 0) inserted twice into a plate, the second
        // time through another block, scaled ×2 and turned 90°.
        let blocks = "0\nBLOCK\n2\nHOLE\n70\n0\n10\n0\n20\n0\n30\n0\n0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n5\n0\nENDBLK\n\
0\nBLOCK\n2\nWRAP\n70\n0\n10\n0\n20\n0\n30\n0\n0\nINSERT\n8\n0\n2\nHOLE\n10\n0\n20\n0\n30\n0\n0\nENDBLK\n";
        let plate = "0\nLWPOLYLINE\n8\nCUT\n90\n4\n70\n1\n10\n0\n20\n0\n10\n200\n20\n0\n10\n200\n20\n100\n10\n0\n20\n100\n";
        let ents = format!("{plate}0\nINSERT\n8\nHOLES\n2\nHOLE\n10\n50\n20\n50\n30\n0\n0\nINSERT\n8\nHOLES\n2\nwrap\n10\n150\n20\n50\n30\n0\n41\n2\n42\n2\n43\n1\n50\n90\n");
        let d = read(&dxf(blocks, &ents)).unwrap();
        // The circles on layer 0 take the insert's layer.
        assert_eq!(d.layers().get("HOLES"), Some(&2));
        let (g, rep) = build(&d, &BTreeMap::new()).unwrap();
        assert_eq!((g.holes.len(), rep.open_pieces), (2, 0));
        let wide = g.holes.iter().map(|h| h.iter().map(|p| p[0]).fold(f64::MIN, f64::max) - h.iter().map(|p| p[0]).fold(f64::MAX, f64::min)).fold(0.0, f64::max);
        assert!((wide - 20.0).abs() < 0.1, "the doubled hole is 20 mm across: {wide}");
    }

    #[test]
    fn paper_space_is_left_out_unless_asked() {
        // DX1: a title-block frame in paper space (67 = 1) isn't part of the part.
        let ents = "0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n5\n0\nLINE\n8\nFRAME\n67\n1\n10\n-500\n20\n-500\n30\n0\n11\n500\n21\n-500\n31\n0\n";
        let d = read(&dxf("", ents)).unwrap();
        assert_eq!(d.pieces.len(), 1);
        assert!(d.report.skipped.iter().any(|s| s.contains("paper-space")), "{:?}", d.report.skipped);
        let all = read_with(&dxf("", ents), &super::Options { paper_space: true, ..Default::default() }).unwrap();
        assert_eq!(all.pieces.len(), 2);
    }

    #[test]
    fn a_drawing_over_the_limits_is_refused_not_cut_short() {
        // 100 000 large bulged segments would make tens of millions of points;
        // a block grid of 200 × 200 copies is over the 10 000-copy limit.
        let mut lw = String::from("0\nLWPOLYLINE\n8\n0\n70\n1\n");
        for i in 0..100_000 {
            lw.push_str(&format!("10\n{}\n20\n0\n42\n0.9\n", i as f64 * 1000.0));
        }
        let e = read(&dxf("", &lw)).unwrap_err();
        assert!(e.contains("bigger than the import"), "{e}");
        let blocks = "0\nBLOCK\n2\nB\n70\n0\n10\n0\n20\n0\n30\n0\n0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n1\n0\nENDBLK\n";
        let grid = "0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n5000\n0\nINSERT\n8\n0\n2\nB\n10\n0\n20\n0\n30\n0\n70\n200\n71\n200\n44\n5\n45\n5\n";
        assert!(read(&dxf(blocks, grid)).unwrap_err().contains("bigger than the import"));
    }

    #[test]
    fn a_polyline_with_a_corner_missing_is_left_out_and_named() {
        // Four corners declared, one without its y: not drawn as a triangle.
        let ents = "0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n5\n0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n100\n10\n100\n20\n50\n10\n0\n20\n50\n";
        let d = read(&dxf("", ents)).unwrap();
        assert_eq!(d.pieces.len(), 1);
        assert!(d.report.skipped.iter().any(|s| s.contains("damaged LWPOLYLINE")), "{:?}", d.report.skipped);
    }

    #[test]
    fn objects_with_unreadable_numbers_are_left_out_and_named() {
        // A LINE end written as "bad" and a CIRCLE radius "bad": not drawn at 0.
        let ents = "0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n5\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\nbad\n21\n5\n0\nCIRCLE\n8\n0\n10\n50\n20\n0\n40\nbad\n";
        let d = read(&dxf("", ents)).unwrap();
        assert_eq!(d.pieces.len(), 1);
        assert!(d.report.skipped.iter().any(|s| s == "damaged LINE"), "{:?}", d.report.skipped);
        assert!(d.report.skipped.iter().any(|s| s == "damaged CIRCLE"), "{:?}", d.report.skipped);
    }

    #[test]
    fn an_insert_of_a_missing_block_is_named() {
        let ents = "0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n50\n0\nINSERT\n8\n0\n2\nNOHOLE\n10\n0\n20\n0\n30\n0\n";
        let d = read(&dxf("", ents)).unwrap();
        assert!(d.report.skipped.iter().any(|s| s.contains("isn't in the file")), "{:?}", d.report.skipped);
    }

    #[test]
    fn damaged_splines_and_radii_are_named_not_drawn() {
        // A quadratic spline with 5 knots for 3 control points (needs 6), and a
        // circle of radius -5, next to a good outline.
        let spline = "0\nSPLINE\n8\n0\n70\n9\n71\n2\n40\n0\n40\n0\n40\n0\n40\n1\n40\n1\n10\n0\n20\n0\n30\n0\n10\n10\n20\n20\n30\n0\n10\n20\n20\n0\n30\n0\n";
        let ents = format!("0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n100\n{spline}0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n-5\n");
        let d = read(&dxf("", &ents)).unwrap();
        assert_eq!(d.pieces.len(), 1);
        assert!(d.report.skipped.iter().any(|s| s == "damaged SPLINE"), "{:?}", d.report.skipped);
        assert!(d.report.skipped.iter().any(|s| s == "damaged CIRCLE"), "{:?}", d.report.skipped);
    }

    #[test]
    fn texts_copied_through_a_block_grid_have_a_budget() {
        // A block with a 1 MB text, inserted as a 100 × 100 grid: refused, not
        // 10 GB of text.
        let big = "A".repeat(1 << 20);
        let blocks = format!("0\nBLOCK\n2\nT\n70\n0\n10\n0\n20\n0\n30\n0\n0\nMTEXT\n8\n0\n10\n0\n20\n0\n30\n0\n40\n5\n1\n{big}\n0\nENDBLK\n");
        let ents = "0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n50\n0\nINSERT\n8\n0\n2\nT\n10\n0\n20\n0\n30\n0\n70\n100\n71\n100\n44\n1\n45\n1\n";
        assert!(read(&dxf(&blocks, ents)).unwrap_err().contains("bigger than the import"));
    }

    #[test]
    fn a_spline_point_missing_a_coordinate_is_named_not_drawn() {
        // A closed degree-1 spline square whose third control point has no y.
        let s = "0\nSPLINE\n8\n0\n70\n9\n71\n1\n40\n0\n40\n0\n40\n1\n40\n2\n40\n3\n40\n4\n40\n4\n\
10\n0\n20\n0\n30\n0\n10\n20\n20\n0\n30\n0\n10\n20\n30\n0\n10\n0\n20\n20\n30\n0\n10\n0\n20\n0\n30\n0\n";
        let ents = format!("0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n100\n{s}");
        let d = read(&dxf("", &ents)).unwrap();
        assert_eq!(d.pieces.len(), 1);
        assert!(d.report.skipped.iter().any(|s| s == "damaged SPLINE"), "{:?}", d.report.skipped);
    }

    #[test]
    fn objects_missing_a_coordinate_are_named_not_drawn_at_zero() {
        // A LINE without its end's y and a CIRCLE without a radius.
        let ents = "0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n100\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n50\n0\nCIRCLE\n8\n0\n10\n5\n20\n5\n";
        let d = read(&dxf("", ents)).unwrap();
        assert_eq!(d.pieces.len(), 1);
        assert!(d.report.skipped.iter().any(|s| s == "damaged LINE"), "{:?}", d.report.skipped);
        assert!(d.report.skipped.iter().any(|s| s == "damaged CIRCLE"), "{:?}", d.report.skipped);
    }

    #[test]
    fn rational_splines_may_leave_out_weights_and_flat_ellipses_are_named() {
        // A closed degree-1 rational spline square (flags 13) with no weights:
        // the weights are 1, as DXF allows; it imports.
        let sq = "0\nSPLINE\n8\n0\n70\n13\n71\n1\n40\n0\n40\n0\n40\n1\n40\n2\n40\n3\n40\n4\n40\n4\n\
10\n0\n20\n0\n30\n0\n10\n20\n20\n0\n30\n0\n10\n20\n20\n20\n30\n0\n10\n0\n20\n20\n30\n0\n10\n0\n20\n0\n30\n0\n";
        let flat = "0\nELLIPSE\n8\n0\n10\n50\n20\n50\n30\n0\n11\n0\n21\n0\n31\n0\n40\n0.5\n";
        let ents = format!("0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n100\n{sq}{flat}");
        let d = read(&dxf("", &ents)).unwrap();
        assert_eq!(d.pieces.len(), 2, "{:?}", d.report.skipped);
        assert!(d.report.skipped.iter().any(|s| s == "damaged ELLIPSE"), "{:?}", d.report.skipped);
    }

    #[test]
    fn texts_and_annotations() {
        // DW11: MTEXT codes removed; a dimension is neither drawn nor reported.
        let ents = "0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n5\n0\nMTEXT\n8\nMARK\n10\n1\n20\n2\n30\n0\n40\n3\n1\n{\\fArial;DEMO-001}\n0\nDIMENSION\n8\n0\n";
        let d = read(&dxf("", ents)).unwrap();
        assert_eq!(d.texts.len(), 1);
        assert_eq!(d.texts[0].1, "DEMO-001");
        assert!(d.report.skipped.is_empty(), "{:?}", d.report.skipped);
        // DX7: the dimension is counted where a check reads it, not in the import's notes.
        assert_eq!(d.dropped.iter().map(|x| (x.what.as_str(), x.count)).collect::<Vec<_>>(), [("DIMENSION", 1)]);
    }

    #[test]
    fn each_object_keeps_its_colour_and_its_name() {
        // DX5: a layer table (CUTL is colour 3, OFFL turned off in colour 5).
        // DX6: objects without a handle are named by their place in the file,
        // the block's own objects (in BLOCKS, before ENTITIES) counted first.
        let tables = "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n0\nLAYER\n2\n0\n70\n0\n62\n7\n0\nLAYER\n2\nCUTL\n70\n0\n62\n3\n0\nLAYER\n2\nOFFL\n70\n0\n62\n-5\n0\nENDTAB\n0\nENDSEC\n";
        // A block whose circle is BYBLOCK and whose line is on layer 0, BYLAYER.
        let blocks = "0\nBLOCK\n2\nB\n70\n0\n10\n0\n20\n0\n30\n0\n0\nCIRCLE\n5\nC1\n8\n0\n62\n0\n10\n0\n20\n0\n30\n0\n40\n2\n0\nLINE\n5\nC2\n8\n0\n10\n0\n20\n0\n11\n1\n21\n0\n0\nENDBLK\n";
        let line = |extra: &str, layer: &str| format!("0\nLINE\n{extra}8\n{layer}\n10\n0\n20\n0\n11\n10\n21\n0\n");
        let ents = [
            line("5\n1A\n62\n142\n", "0"),
            line("", "CUTL"),
            line("62\n7\n420\n16744448\n", "0"),
            line("", "OFFL"),
            line("62\n0\n", "0"),
            // Inserted on CUTL in colour 1: once, then as a 1 × 2 grid.
            "0\nINSERT\n5\n2B\n8\nCUTL\n62\n1\n2\nB\n10\n50\n20\n50\n30\n0\n".to_string(),
            "0\nINSERT\n8\nCUTL\n2\nB\n10\n50\n20\n80\n30\n0\n70\n2\n44\n10\n".to_string(),
        ]
        .concat();
        let d = read(&format!("{tables}{}", dxf(blocks, &ents))).unwrap();
        let got: Vec<(String, String, String)> = d.pieces.iter().map(|p| (p.id.clone(), p.layer.clone(), p.colour.to_string())).collect();
        let want = [
            ("1A", "0", "aci:142"),
            ("#4", "CUTL", "aci:3"),
            ("#5", "0", "rgb:FF8000"),
            ("#6", "OFFL [off]", "aci:5"),
            // BYBLOCK outside a block: the drawing doesn't say.
            ("#7", "0", "unknown"),
            // In the block: BYBLOCK takes the insert's colour, BYLAYER on layer 0 the insert's layer's.
            ("2B/C1", "CUTL", "aci:1"),
            ("2B/C2", "CUTL", "aci:3"),
            ("#9[0,0]/C1", "CUTL", "aci:3"),
            ("#9[0,0]/C2", "CUTL", "aci:3"),
            ("#9[0,1]/C1", "CUTL", "aci:3"),
            ("#9[0,1]/C2", "CUTL", "aci:3"),
        ]
        .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()));
        assert_eq!(got, want);
        // Without a layer table, a BYLAYER object's colour isn't known.
        let bare = read(&dxf("", &line("", "CUTL"))).unwrap();
        assert_eq!(bare.pieces[0].colour, crate::dxf::Colour::default());
        // A text keeps its colour and name too.
        let t = read(&dxf("", &format!("{}0\nTEXT\n5\nT9\n8\nMARK\n62\n2\n10\n1\n20\n1\n40\n3\n1\nDEMO\n", line("", "0")))).unwrap();
        assert_eq!(t.text_meta, vec![(crate::dxf::Colour { aci: Some(2), rgb: None }, "T9".to_string())]);
    }

    #[test]
    fn what_is_read_but_not_drawn_is_counted_by_layer_and_colour() {
        // DX7: a hatch and an attribute (annotations, left out of the import's
        // notes as before), a damaged line, a polyline of one corner and a
        // line of the file that isn't a group code.
        let ents = "0\nCIRCLE\n8\n0\n10\n0\n20\n0\n30\n0\n40\n5\n0\nHATCH\n5\nH1\n8\nETCH\n62\n7\n0\nATTDEF\n8\n0\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\nbad\n21\n5\n0\nLWPOLYLINE\n8\nCUT\n90\n1\n10\n5\n20\n5\n";
        let text = dxf("", ents).replacen("0\nCIRCLE", "x\nnot a code\n0\nCIRCLE", 1);
        let d = read(&text).unwrap();
        let got: Vec<(&str, &str, String, usize)> = d.dropped.iter().map(|x| (x.what.as_str(), x.layer.as_str(), x.colour.to_string(), x.count)).collect();
        assert_eq!(got.len(), 5, "{got:?}");
        assert!(got.contains(&("HATCH", "ETCH", "aci:7".into(), 1)) && d.dropped.iter().any(|x| x.what == "HATCH" && x.ids == ["H1"]), "{got:?}");
        assert!(got.contains(&("ATTDEF", "0", "unknown".into(), 1)), "{got:?}");
        assert!(got.contains(&("damaged LINE", "0", "unknown".into(), 1)), "{got:?}");
        assert!(got.contains(&("objects with fewer than two points", "CUT", "unknown".into(), 1)), "{got:?}");
        assert!(got.iter().any(|x| x.0.contains("aren't one") && x.3 == 1), "{got:?}");
        // The import's notes are as before: the damaged line only.
        assert_eq!(d.report.skipped, ["damaged LINE"]);
    }

    /// IMP-2: an MTEXT's point is its attachment point (71: 1–3 top row,
    /// 4–6 middle, 7–9 bottom; left, centre, right in each), top left when
    /// not given; a mark's place is the lower left of its first letter.
    #[test]
    fn an_mtext_is_placed_by_its_attachment_point() {
        let w = crate::font::width("ABC", 5.0);
        for (a, dx, dy) in [(1, 0.0, -5.0), (2, -w / 2.0, -5.0), (3, -w, -5.0), (4, 0.0, -2.5), (5, -w / 2.0, -2.5), (6, -w, -2.5), (7, 0.0, 0.0), (8, -w / 2.0, 0.0), (9, -w, 0.0), (0, 0.0, -5.0)] {
            let code = if a == 0 { String::new() } else { format!("71\n{a}\n") };
            let ents = format!("{}0\nMTEXT\n8\nMARK\n10\n10\n20\n40\n30\n0\n40\n5\n{code}1\nABC\n", square());
            let d = read(&dxf("", &ents)).unwrap();
            let at = d.texts[0].2;
            assert!((at[0] - (10.0 + dx)).abs() < 1e-6 && (at[1] - (40.0 + dy)).abs() < 1e-6, "71={a}: {at:?}");
        }
        // Turned a quarter: the shift turns with it.
        let d = read(&dxf("", &format!("{}0\nMTEXT\n8\nMARK\n10\n10\n20\n40\n30\n0\n40\n5\n71\n1\n11\n0\n21\n1\n31\n0\n1\nABC\n", square()))).unwrap();
        let at = d.texts[0].2;
        assert!((at[0] - 15.0).abs() < 1e-6 && (at[1] - 40.0).abs() < 1e-6, "{at:?}");
        // A TEXT's point is its baseline's start, as before.
        let d = read(&dxf("", &format!("{}0\nTEXT\n8\nMARK\n10\n10\n20\n40\n30\n0\n40\n5\n1\nABC\n", square()))).unwrap();
        assert_eq!(d.texts[0].2, [10.0, 40.0]);
    }

    /// A 100 × 100 square on layer 0 and a Ø10 circle at x, with extra codes.
    fn square() -> String {
        "0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n100\n20\n0\n10\n100\n20\n100\n10\n0\n20\n100\n".to_string()
    }
    fn circle(x: f64, layer: &str, extra: &str) -> String {
        format!("0\nCIRCLE\n8\n{layer}\n{extra}10\n{x}\n20\n50\n30\n0\n40\n5\n")
    }

    #[test]
    fn what_the_drawing_hides_or_draws_as_centre_lines_starts_left_out() {
        // DX3: line types (CENTER has dashes, SOLIDX none) and layers (CL drawn in
        // CENTER, OFFL turned off, FRZ frozen) from the drawing's tables.
        let tables = "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n\
0\nLTYPE\n2\nCONTINUOUS\n70\n0\n73\n0\n0\nLTYPE\n2\nCENTER\n70\n0\n73\n4\n0\nLTYPE\n2\nSOLIDX\n70\n0\n73\n0\n0\nENDTAB\n\
0\nTABLE\n2\nLAYER\n0\nLAYER\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n0\nLAYER\n2\nCL\n70\n0\n62\n1\n6\nCENTER\n\
0\nLAYER\n2\nOFFL\n70\n0\n62\n-7\n6\nCONTINUOUS\n0\nLAYER\n2\nFRZ\n70\n1\n62\n7\n6\nCONTINUOUS\n0\nENDTAB\n0\nENDSEC\n";
        // A bolt circle as a block: its circle is BYBLOCK, the insert is CENTER.
        let blocks = "0\nBLOCK\n8\n0\n2\nBOLT\n70\n0\n10\n0\n20\n0\n30\n0\n0\nCIRCLE\n8\n0\n6\nBYBLOCK\n10\n0\n20\n0\n30\n0\n40\n8\n0\nENDBLK\n";
        let ents = [
            square(),
            circle(15.0, "0", "6\nCENTER\n"),
            circle(30.0, "CL", ""),
            circle(45.0, "OFFL", ""),
            circle(60.0, "FRZ", ""),
            circle(75.0, "0", "60\n1\n"),
            circle(90.0, "0", "6\nSOLIDX\n"),
            "0\nINSERT\n8\n0\n6\nCENTER\n2\nBOLT\n10\n50\n20\n20\n30\n0\n".to_string(),
        ]
        .concat();
        let text = format!("{tables}{}", dxf(blocks, &ents));
        let d = read(&text).unwrap();
        let rows: Vec<&String> = d.hidden.keys().collect();
        assert_eq!(rows, ["0 [CENTER]", "0 [invisible]", "CL [CENTER]", "FRZ [frozen]", "OFFL [off]"], "{:?}", d.layers());
        assert_eq!(d.layers().get("0 [CENTER]"), Some(&2), "the CENTER circle and the bolt circle");
        assert!(d.hidden["FRZ [frozen]"].contains("frozen"));
        // Left out unless asked: the square and the solid circle are cut.
        let (g, rep) = build(&d, &BTreeMap::new()).unwrap();
        assert_eq!(g.holes.len(), 1, "only the SOLIDX circle is a hole");
        let out: usize = rep.hidden_left_out.iter().map(|x| x.1).sum();
        assert_eq!(out, 6, "{:?}", rep.hidden_left_out);
        let notes = crate::engine::import_notes("DEMO-001", &rep);
        assert!(notes.iter().any(|n| n.contains("centre / dashed") && n.contains("'0 [CENTER]'")), "{notes:?}");
        // Set to Cut, a row is cut like any layer.
        let roles: BTreeMap<String, crate::dxf::LayerRole> = [("0 [CENTER]".to_string(), crate::dxf::LayerRole::Cut)].into();
        assert_eq!(build(&d, &roles).unwrap().0.holes.len(), 3, "the solid circle, the CENTER circle and the bolt circle");
        // The same file without tables: any line type but CONTINUOUS is broken.
        let bare = read(&dxf(blocks, &ents)).unwrap();
        assert!(bare.hidden.contains_key("0 [SOLIDX]") && bare.hidden.contains_key("0 [CENTER]"), "{:?}", bare.hidden);
        assert!(!bare.hidden.keys().any(|k| k.starts_with("FRZ") || k.starts_with("OFFL")));
    }

    #[test]
    fn an_object_drawn_twice_is_cut_once() {
        // DX4: the same hole twice (once as a circle, once as the same circle
        // drawn the other way round on another layer) and one edge drawn twice.
        let line = |a: [f64; 2], b: [f64; 2]| format!("0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a[0], a[1], b[0], b[1]);
        let ents = [
            line([0.0, 0.0], [100.0, 0.0]),
            line([100.0, 0.0], [100.0, 100.0]),
            line([100.0, 100.0], [0.0, 100.0]),
            line([0.0, 100.0], [0.0, 0.0]),
            line([100.0, 0.0], [0.0, 0.0]),
            circle(50.0, "0", ""),
            circle(50.0, "HOLES", ""),
        ]
        .concat();
        let d = read(&dxf("", &ents)).unwrap();
        let (g, rep) = build(&d, &BTreeMap::new()).unwrap();
        assert_eq!((g.holes.len(), rep.duplicates, rep.open_pieces), (1, 2, 0), "{rep:?}");
        assert!((g.w - 100.0).abs() < 1e-9 && (g.h - 100.0).abs() < 1e-9);
        assert!(crate::engine::import_notes("DEMO-001", &rep).iter().any(|n| n.contains("2 object(s) drawn twice")));
    }
}
