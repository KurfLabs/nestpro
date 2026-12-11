//! Bringing work in from outside, shared by the window and the agents:
//! a Lantek import XML (products grouped into one job per material and
//! thickness) and a BLM LC5 machine program set turned back into a job.

use super::*;
use crate::xmlimport::{parse, XmlProduct};

/// One job the XML import makes: products of one material and thickness.
pub struct XmlJob {
    /// The file name, or "<file> · <material> <thickness>" when the file holds several groups.
    pub name: String,
    /// The material as written in the file, and the app's material for it (None = not recognised).
    pub material_text: String,
    pub material: Option<usize>,
    /// 0 = not given.
    pub thickness: f64,
    pub parts: Vec<Part>,
}

pub struct XmlImport {
    pub jobs: Vec<XmlJob>,
    /// Products in the file, and how many became parts.
    pub products: usize,
    pub added: usize,
    pub notes: Vec<String>,
}

fn key(p: &XmlProduct) -> (String, f64) {
    (p.material.to_lowercase(), (p.thickness * 1000.0).round() / 1000.0)
}

/// Read a Lantek import XML (DXF Import / Parts Import). Each product's drawing
/// (Fich, relative to the XML) is read with every layer cut; without one, the
/// library product of the same reference is used. Quantity 0 is skipped.
/// Part colours start at `color0`.
pub fn xml_import(cfg: &AppSettings, lib: Option<&crate::library::Library>, path: &Path, color0: usize) -> Result<XmlImport, String> {
    let text = std::fs::read(path).map(|b| String::from_utf8_lossy(&b).to_string()).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
    let products = parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    if products.is_empty() {
        return Err(format!("{} has no products.", path.display()));
    }
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "XML".into());
    // Groups of material and thickness, in file order.
    let mut groups: Vec<(String, f64)> = vec![];
    for p in &products {
        if !groups.contains(&key(p)) {
            groups.push(key(p));
        }
    }
    let several = groups.len() > 1;
    let mut out = XmlImport { jobs: vec![], products: products.len(), added: 0, notes: vec![] };
    let mut color = color0;
    for (mat, thk) in groups {
        let first = products.iter().find(|p| p.material.to_lowercase() == mat).map(|p| p.material.clone()).unwrap_or_default();
        // MA32: any material of the list, by name, other name, name or code
        // in programs, grade or look; none keeps the job's (it says so).
        let material = crate::engine::material::like(&first);
        let mut job = XmlJob { name: if several { format!("{stem} · {first} {thk}") } else { stem.clone() }, material_text: first, material, thickness: thk, parts: vec![] };
        for p in products.iter().filter(|p| key(p) == (mat.clone(), thk)) {
            // Quantity 0 (or not a number, which reads as 0, XI6): nothing to make.
            if p.quantity == 0 {
                out.notes.push(format!("{}: quantity 0 — skipped", p.reference));
                continue;
            }
            let name = crate::filename::part_reference(&cfg.ref_prefix, &p.reference, &cfg.ref_suffix);
            let part = match &p.fich {
                Some(f) => {
                    let fp = PathBuf::from(f.trim());
                    let fp = if fp.is_absolute() { fp } else { dir.join(fp) };
                    // Any drawing format, one part per product: a file holding several
                    // parts (a Lantek nesting, a VULCAN program) can't stand for one.
                    let one = crate::formats::read_file(&fp, None, cfg).and_then(|mut v| {
                        if v.len() == 1 {
                            Ok(v.swap_remove(0))
                        } else {
                            Err(format!("{} holds {} parts, and a product takes one drawing — import the file with Import drawings instead", fp.display(), v.len()))
                        }
                    });
                    match one {
                        // Every layer cut, except a format's marking layers and what the drawing hides (DX3).
                        Ok(rp) => match dxf::build(&rp.drawing, &crate::formats::default_roles([&rp])) {
                            Ok((mut g, rep)) => {
                                // What the drawing's import left out, named per product.
                                out.notes.extend(super::import_notes(&p.reference, &rep));
                                out.notes.extend(super::smooth::on_import(&mut g, &cfg.smooth, &p.reference));
                                Some(Part {
                                name: name.clone(),
                                shape: Shape::Custom,
                                w: g.w,
                                h: g.h,
                                qty: p.quantity,
                                rotate: true,
                                color,
                                tech: None,
                                texts: g.texts.clone(),
                                custom: Some(std::sync::Arc::new(g)),
                                rots: Default::default(),
                                group: String::new(),
                                erp: vec![],
                            })
                            }
                            Err(e) => {
                                out.notes.push(format!("{}: {e}", p.reference));
                                None
                            }
                        },
                        Err(e) => {
                            // The message already names the drawing's file.
                            out.notes.push(format!("{}: {e}", p.reference));
                            None
                        }
                    }
                }
                // Parts Import: the part from the database (here: the library).
                None => match lib.and_then(|l| l.find_product(&p.reference).and_then(|id| l.load_product(id).ok())) {
                    Some(pf) => {
                        let mut part = pf.part;
                        part.name = name.clone();
                        part.qty = p.quantity;
                        part.color = color;
                        Some(part)
                    }
                    None => {
                        out.notes.push(format!("{}: no drawing (Fich) and not in the library", p.reference));
                        None
                    }
                },
            };
            if let Some(mut part) = part {
                if let Some(r) = p.rotations {
                    part.rots = r;
                    part.rotate = r.plain[1] || r.plain[3] || r.mirrored[1] || r.mirrored[3];
                }
                job.parts.push(part);
                color += 1;
                out.added += 1;
            }
        }
        out.jobs.push(job);
    }
    Ok(out)
}

/// The app's material for a material name in a machine program header: any
/// material of the list (MA32); a header that names none (or no header) is
/// guessed by its words as always, which gives one of the first three.
pub fn program_material(name: &str) -> usize {
    let mu = name.to_uppercase();
    crate::engine::material::like(name).unwrap_or(if mu.contains("STAIN") || mu.contains("INOX") || mu.contains("X5CR") || mu.contains("304") || mu.contains("316") {
        1
    } else if mu.starts_with("AL") {
        2
    } else {
        0
    })
}

/// The part of the line a→b inside the sheet 0..w × 0..h (Liang–Barsky).
pub fn clip_to_sheet(a: P, b: P, w: f64, h: f64) -> Option<(P, P)> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
    for (p, q) in [(-d[0], a[0]), (d[0], w - a[0]), (-d[1], a[1]), (d[1], h - a[1])] {
        if p.abs() < 1e-12 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    if !t0.is_finite() || !t1.is_finite() || t1 - t0 < 1e-9 {
        return None;
    }
    Some(([a[0] + d[0] * t0, a[1] + d[1] * t0], [a[0] + d[0] * t1, a[1] + d[1] * t1]))
}

/// A cut read from a program as a cut line on the sheet (MAC-41, OUT-7). An
/// end the program runs to or from outside the sheet (a cut-off's way in and
/// run-on) is on the sheet edge; an end inside is where the cut stops — on
/// another cut-off, for an L-shaped one. A cut with an end on the edge is a
/// remnant line: its first and last pieces run to the edge, its corners stay
/// (a stepped cut-off); one with no end on the edge is a free cut.
pub fn program_cut(c: &[P], w: f64, h: f64) -> Option<CutLine> {
    let mut pts: Vec<P> = c.to_vec();
    pts.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6);
    if pts.len() < 2 {
        return None;
    }
    let out = |p: P| p[0] <= 0.0 || p[1] <= 0.0 || p[0] >= w || p[1] >= h;
    // Points of one straight run with the end's piece (the way in, the cut's
    // start 10 mm in, its stop before the edge, the run-on) collapse onto it;
    // a run's points further in stay as the program had them (BL86).
    let straight = |a: P, b: P, c: P| ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() < 1e-3 * (1.0 + (c[0] - a[0]).hypot(c[1] - a[1]));
    let p = crate::blm::adi();
    let reach = 2.0 * p.trim_pos.max(p.trim_neg) + crate::blm::TRIM_STOP_BEFORE_END + 0.1;
    let (first, last) = (pts[0], pts[pts.len() - 1]);
    let by_end = |q: P| (q[0] - first[0]).hypot(q[1] - first[1]) <= reach || (q[0] - last[0]).hypot(q[1] - last[1]) <= reach;
    let mut v: Vec<P> = vec![pts[0]];
    for i in 1..pts.len() {
        if v.len() >= 2 && straight(v[v.len() - 2], v[v.len() - 1], pts[i]) && by_end(v[v.len() - 1]) {
            v.pop();
        }
        v.push(pts[i]);
    }
    let (sa, sb) = (out(v[0]), out(*v.last().unwrap()));
    if !sa && !sb {
        return Some(CutLine { pts: v, kind: CutKind::Free });
    }
    let n = v.len();
    if sa {
        let (p, _) = clip_to_sheet(v[0], v[1], w, h)?;
        v[0] = p;
    }
    if sb {
        let (_, q) = clip_to_sheet(v[n - 2], v[n - 1], w, h)?;
        v[n - 1] = q;
    }
    Some(CutLine { pts: v, kind: CutKind::Remnant })
}

/// A cut-off that stops a hair off the one it meets (the original's programs
/// round the two to a few hundredths apart, and run it 0.02 mm past, BL84)
/// is ended on it, so the two are read as meeting.
pub(crate) fn meet_up(cuts: &mut [CutLine], w: f64, h: f64) {
    let inside = |p: P| p[0] > 0.0 && p[1] > 0.0 && p[0] < w && p[1] < h;
    for i in 0..cuts.len() {
        if cuts[i].kind != CutKind::Remnant {
            continue;
        }
        for end in [0, cuts[i].pts.len() - 1] {
            let p = cuts[i].pts[end];
            if !inside(p) {
                continue;
            }
            let near = (0..cuts.len()).filter(|&j| j != i && cuts[j].kind == CutKind::Remnant).find_map(|j| {
                cuts[j].pts.windows(2).find_map(|s| {
                    let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
                    let l2 = dx * dx + dy * dy;
                    let t = if l2 < 1e-12 { 0.0 } else { (((p[0] - s[0][0]) * dx + (p[1] - s[0][1]) * dy) / l2).clamp(0.0, 1.0) };
                    let q = [s[0][0] + t * dx, s[0][1] + t * dy];
                    ((q[0] - p[0]).hypot(q[1] - p[1]) <= MEET_SNAP).then_some(q)
                })
            });
            if let Some(q) = near {
                cuts[i].pts[end] = q;
            }
        }
    }
}

/// How far apart a stopping cut-off's end and the cut it meets may be read
/// as meeting (mm).
const MEET_SNAP: f64 = 0.1;

/// A nesting read back from a machine program set.
pub struct ProgramJob {
    pub name: String,
    pub spec: SheetSpec,
    pub parts: Vec<Part>,
    /// Each sheet's placed parts. An LC5 set is one sheet; a ByStar Fiber
    /// job (`.bvc`) one per nest.
    pub sheets: Vec<Vec<Placed>>,
    /// Each sheet's format: its size, how often it is cut (SR1), the marks
    /// on it that belong to no part (BL87), where the program called its
    /// cut-off subprogram (BL91) and the parts one call made (BL92).
    pub formats: Vec<nest::SheetFormat>,
    /// Each sheet's cut lines.
    pub cuts: Vec<Vec<CutLine>>,
    pub notes: Vec<String>,
}

/// A `.bvc`'s cut-offs on a `w` × `h` sheet as cut lines: a straight one
/// (the reader joins a cut-off's pieces) as a remnant line from edge to edge,
/// any other as a free cut.
fn bvc_cut_lines(paths: &[Vec<P>], w: f64, h: f64) -> Vec<CutLine> {
    paths
        .iter()
        .filter_map(|c| {
            let (a, b) = (*c.first()?, *c.last()?);
            Some(match clip_to_sheet(a, b, w, h).filter(|_| c.len() == 2) {
                Some((p, q)) => CutLine { pts: vec![p, q], kind: CutKind::Remnant },
                None => CutLine { pts: c.clone(), kind: CutKind::Free },
            })
        })
        .collect()
}

/// Is this file a ByStar Fiber job: a `.bvc`, or a zip holding a job file
/// (`JobInfo.xml`) under another name?
pub fn is_bvc(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    ext == "bvc"
        || ext == "zip"
            && std::fs::read(path).ok().and_then(|b| crate::progimport::read_zip(&b).ok()).is_some_and(|f| f.iter().any(|(n, _)| n.rsplit(['/', '\\']).next().unwrap_or(n).eq_ignore_ascii_case("JobInfo.xml")))
}

/// Open a ByStar Fiber job (`.bvc`, BV1–BV20) as an editable nesting: its
/// parts with their contours, cut qualities, marks, cut starts and joints,
/// quantities, material and thickness, and every nest as a sheet, cut as
/// often as the nest is run (SR1), with its parts where they sit and its
/// cut-offs as remnant lines. The sheet is a new job's (`with_prefs` over
/// `base`, GS12) with the file's sheet, material and thickness; its programs
/// are the machine in use's, as for any job (BV62).
pub fn bvc_job(cfg: &AppSettings, base: &SheetSpec, path: &Path, color0: usize) -> Result<ProgramJob, String> {
    let fail = |e: String| format!("Couldn't open {}: {e}", path.display());
    let bytes = std::fs::read(path).map_err(|e| fail(e.to_string()))?;
    let b = crate::bvc::read(&bytes).map_err(fail)?;
    let n = crate::bvc::nesting(&b, color0).map_err(fail)?;
    let mut spec = with_prefs(base, cfg);
    if let Some(s) = n.sheets.first().filter(|s| s.w > 0.0 && s.h > 0.0) {
        spec.w = s.w;
        spec.h = s.h;
    }
    if n.thickness > 0.0 {
        spec.thickness = n.thickness;
    }
    spec.material = program_material(&n.material);
    let mut notes = vec![];
    if !n.material.is_empty() && cfg.material_for(&n.material).is_none() {
        notes.push(format!("material \"{}\" taken as {}", n.material, crate::engine::material::name_or(spec.material, "?")));
    }
    if !n.gas.is_empty() {
        // JOB-74: the file's gas isn't taken; the job keeps a new job's gas (GS12).
        notes.push(format!("gas {} (the job's gas comes from the machine)", n.gas));
    }
    if n.inch {
        notes.push("inch file, opened in mm".into());
    }
    notes.extend(n.notes);
    // BV62: its programs are written for the machine in use, as any job's.
    let m = cfg.machine();
    if m.output != crate::settings::Output::ByStar {
        match cfg.machines.iter().find(|x| x.output == crate::settings::Output::ByStar) {
            Some(b) => notes.push(format!("its programs are written for the machine in use, {}; pick {} to write them for the ByStar Fiber laser", m.name, b.name)),
            None => notes.push(format!("there is no ByStar Fiber laser in Settings → Machines, so its programs would be written for {}; add one (its post is turned on in Settings → Posts) before writing them for the ByStar Fiber laser", m.name)),
        }
    }
    let (mut sheets, mut formats, mut cuts) = (vec![], vec![], vec![]);
    for s in &n.sheets {
        let (w, h) = if s.w > 0.0 && s.h > 0.0 { (s.w, s.h) } else { (spec.w, spec.h) };
        if s.count == 0 {
            continue;
        }
        sheets.push(s.placed.clone());
        // SR1: a nest run several times is one sheet cut that often.
        formats.push(nest::SheetFormat { cycles: u32::try_from(s.count).unwrap_or(u32::MAX), ..nest::SheetFormat::rect(w, h) });
        cuts.push(bvc_cut_lines(&s.cutoffs, w, h));
    }
    let name = if n.name.is_empty() { path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() } else { n.name };
    Ok(ProgramJob { name, spec, parts: n.parts, sheets, formats, cuts, notes })
}

/// GS18: the gas a job opened from an LC5 program set takes, and what to
/// say about it. The set names its gas in the sheet program's header
/// (`;IDGAS=` number, `;NOMEGAS=` name), else in its XML job sheet (`GasId`,
/// `GasName`); a number and name that are a pair the LC5 list writes (GS2)
/// give the job that gas. None when the set names no gas (empty, GS2), none
/// at all, or a pair off the list: the job keeps a new job's gas (GS12),
/// `new_job`, and the note says so. When the sheet program and the XML name
/// different gases, the sheet program's wins: it is what the machine runs
/// (FEATURES MAC-71).
pub fn program_gas(program: Option<&(String, String)>, xml: Option<&(String, String)>, new_job: &crate::gas::JobGas) -> (Option<crate::gas::Gas>, Vec<String>) {
    let listed = |p: &(String, String)| p.0.trim().parse::<u32>().ok().and_then(|n| crate::gas::Gas::listed(n, p.1.trim()));
    let words = |p: &(String, String)| match (listed(p), p.0.trim(), p.1.trim()) {
        (Some(g), ..) => g.label(),
        (None, "", "") => "no gas".to_string(),
        (None, n, name) => format!("gas {n} \"{name}\""),
    };
    let mut notes = vec![];
    if let (Some(p), Some(x)) = (program, xml) {
        if (p.0.trim(), p.1.trim()) != (x.0.trim(), x.1.trim()) {
            notes.push(format!("the sheet program names {} and its XML job sheet {}: the job takes the sheet program's", words(p), words(x)));
        }
    }
    let named = program.or(xml);
    let gas = named.and_then(listed);
    if gas.is_none() {
        let said = match named.filter(|p| !(p.0.trim().is_empty() && p.1.trim().is_empty())) {
            Some(p) => format!("the programs name {}, which isn't one of the LC5's gases ({})", words(p), crate::gas::program_words()),
            None => "the programs name no gas".to_string(),
        };
        let then = if new_job.own { format!("so the job starts with the machine's gas, {}", new_job.shown()) } else { format!("so the job has none of its own and is cut with the machine's: {}", new_job.shown()) };
        notes.push(format!("{said}, {then}"));
    }
    (gas, notes)
}

/// Open a BLM LC5 program set (`<NEST>.zip`, its `.XML`, or a Lantek `.nxp`
/// list), or a ByStar Fiber job (`.bvc`, `bvc_job`), as an editable nesting.
/// An LC5 set: each part subprogram a part, each call a
/// placed part, and cut-offs back as remnant lines (edge to edge) or free
/// cuts. The sheet is a new job's (`with_prefs` over `base`, GS12) with the
/// header's sheet, material and thickness and the set's gas (GS18).
pub fn program_job(cfg: &AppSettings, base: &SheetSpec, path: &Path, color0: usize) -> Result<ProgramJob, String> {
    if is_bvc(path) {
        return bvc_job(cfg, base, path, color0);
    }
    let im = crate::progimport::open(path).map_err(|e| format!("Couldn't open {}: {e}", path.display()))?;
    let mut spec = with_prefs(base, cfg);
    let m = cfg.machine();
    let (gas, gas_notes) = program_gas(im.gas.as_ref(), im.xml_gas.as_ref(), &crate::gas::JobGas::of(spec.gas, m.gas_id, &m.gas_name));
    if gas.is_some() {
        spec.gas = gas;
    }
    if im.sheet_w > 0.0 && im.sheet_h > 0.0 {
        spec.w = im.sheet_w;
        spec.h = im.sheet_h;
    }
    if im.thickness > 0.0 {
        spec.thickness = im.thickness;
    }
    spec.material = program_material(&im.material);
    // AL15: each contour starts where the program cut it, where the leads
    // were put when its technology was applied; every copy keeps them.
    let kept = nest::PartTech { corner_start: false, ..crate::cnc::auto_tech() };
    let parts: Vec<Part> = im
        .parts
        .iter()
        .enumerate()
        .map(|(k, (pname, _sub, g))| Part {
            name: pname.clone(),
            shape: Shape::Custom,
            w: g.w,
            h: g.h,
            qty: im.placed.iter().filter(|p| p.0 == k).count() as u32,
            rotate: true,
            color: color0 + k,
            tech: Some(kept),
            texts: vec![],
            group: String::new(),
            erp: vec![],
            custom: Some(std::sync::Arc::new(g.clone())),
            rots: Default::default(),
        })
        .collect();
    // Each call at its turn, the part's own origin where the call puts it.
    let sheet: Vec<Placed> = im
        .placed
        .iter()
        .map(|&(k, x, y, turn)| {
            let mut pl = crate::nest::oriented(&parts[k], k, turn, false);
            let at = pl.map([0.0, 0.0]);
            pl.x += x - at[0];
            pl.y += y - at[1];
            pl
        })
        .collect();
    let mut cuts: Vec<CutLine> = im.cuts.iter().filter_map(|c| program_cut(c, spec.w, spec.h)).collect();
    meet_up(&mut cuts, spec.w, spec.h);
    let mut notes = im.notes;
    notes.extend(gas_notes);
    let cut_off_after = im.cut_after.and_then(|k| sheet.get(k)).map(|p| [p.x, p.y]);
    // BL92: the parts one call made, where they sit.
    let blocks = im.blocks.iter().map(|(o, low, ks)| nest::ProgramBlock { orig: *o, low: *low, parts: ks.iter().filter_map(|&k| sheet.get(k)).map(|p| [p.x, p.y]).collect() }).collect();
    let format = nest::SheetFormat { marks: im.marks, cut_off_after, blocks, ..nest::SheetFormat::rect(spec.w, spec.h) };
    Ok(ProgramJob { name: im.name, spec, parts, sheets: vec![sheet], formats: vec![format], cuts: vec![cuts], notes })
}

impl ProgramJob {
    /// As a job file (one sheet, the cut-offs on it).
    pub fn into_jobfile(self) -> JobFile {
        let mut j = JobFile::new_job(&self.name, self.spec);
        j.week = "Opened programs".into();
        j.parts = self.parts;
        j.sheets = self.sheets;
        j.formats = self.formats;
        j.cut_lines = self.cuts;
        j.method = "opened from machine program".into();
        j
    }
}

/// A signature of a job's content, to tell whether a job file on disk is the
/// one the window last read or wrote. The stock booking and who saved it are
/// left out (saving books the stock and records who saved, which doesn't make
/// the job different).
pub fn job_sig(j: &JobFile) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut c = j.clone();
    c.held = Default::default();
    c.saved = None;
    // Which Library records it was read at isn't a change to the job (LB7).
    c.library = None;
    c.library_parts.clear();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(&c).unwrap_or_default().hash(&mut h);
    h.finish()
}

/// One part of a drawing file as the import window shows it before it's
/// imported (IM10).
pub struct PreviewPart {
    /// The part's name: the file's, or numbered for a file of several parts.
    pub name: String,
    /// Everything the file draws for this part, each piece with the role its
    /// layer starts with (every layer cut, a format's marking layers marked),
    /// and whether it closes on itself.
    pub pieces: Vec<(dxf::LayerRole, Vec<P>, bool)>,
    /// Lower-left and upper-right corners of everything drawn.
    pub min: P,
    pub max: P,
    pub layers: usize,
    /// The part those roles make with its notes (what's left out, part data
    /// that doesn't match the job), or why no part can be made.
    pub part: Result<(Part, Vec<String>), String>,
}

/// A drawing file read for the preview: its format and each part in it.
pub struct DrawingPreview {
    pub format: crate::formats::Format,
    pub parts: Vec<PreviewPart>,
    /// Each part as read, to make it again with other layer roles and
    /// contour choices (IM11).
    pub reads: Vec<crate::formats::Incoming>,
    /// A fingerprint of the bytes read (`fingerprint`): Import compares it
    /// with the file as it is then (IM11).
    pub fingerprint: u64,
}

/// A fingerprint of a file's bytes, to tell whether it changed since it was
/// read, whatever its size and time say (IM11).
pub fn fingerprint(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

/// Read a drawing file for the import window's preview (IM10): the same
/// reading, part names and starting layer roles as Import drawings and
/// `import-drawing`, without adding anything to the job.
pub fn drawing_preview(cfg: &AppSettings, spec: &SheetSpec, path: &Path) -> Result<DrawingPreview, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: couldn't read ({e})", path.display()))?;
    let (format, parts) = crate::formats::read_path_bytes(path, &bytes, None, cfg, Default::default())?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Drawing".into());
    let reads = crate::formats::incoming(&stem, parts);
    let roles = DrawingChoices::default().roles(&reads);
    let parts = reads
        .iter()
        .map(|inc| {
            let (mut min, mut max) = ([f64::MAX; 2], [f64::MIN; 2]);
            let pieces = inc
                .part
                .drawing
                .pieces
                .iter()
                .map(|p| {
                    for q in &p.pts {
                        min = [min[0].min(q[0]), min[1].min(q[1])];
                        max = [max[0].max(q[0]), max[1].max(q[1])];
                    }
                    (roles.get(&p.layer).copied().unwrap_or(dxf::LayerRole::Cut), p.pts.clone(), p.closed)
                })
                .collect();
            if min[0] > max[0] {
                (min, max) = ([0.0; 2], [0.0; 2]);
            }
            let part = part_from_read(cfg, spec, &inc.file, &inc.name, &inc.part.drawing, &inc.part.meta, &roles, 0);
            PreviewPart { name: inc.name.clone(), pieces, min, max, layers: inc.part.drawing.layers().len(), part }
        })
        .collect();
    Ok(DrawingPreview { format, parts, reads, fingerprint: fingerprint(&bytes) })
}

/// One contour choice made before a drawing is imported (IM11, IM12):
/// contours by number on the part its layer roles make, painted as
/// `contour-tech` paints them.
#[derive(Clone, Debug, PartialEq)]
pub struct ContourChoice {
    /// Contour numbers, from 0.
    pub contours: Vec<usize>,
    pub paint: contours::Paint,
    /// All the same contours (CS5).
    pub same: bool,
}

/// The part one part of a drawing makes with layer roles `roles`, then each
/// of `choices` painted in turn with `contours::paint` (IM11, IM12): the import
/// preview's panel and `import-drawing contours=` both make parts this way. A
/// choice the part can't take is refused as `contour-tech` refuses it.
pub fn chosen_part(cfg: &AppSettings, spec: &SheetSpec, read: &crate::formats::Incoming, roles: &BTreeMap<String, dxf::LayerRole>, choices: &[ContourChoice], color: usize) -> Result<(Part, Vec<String>), String> {
    let (part, notes) = part_from_read(cfg, spec, &read.file, &read.name, &read.part.drawing, &read.part.meta, roles, color)?;
    let mut parts = vec![part];
    for c in choices {
        contours::paint(&mut parts, &[], &mut [], 0, &c.contours, c.paint, c.same).map_err(|e| format!("{}: {e}", read.name))?;
    }
    Ok((parts.swap_remove(0), notes))
}

/// What the programmer set in the import preview for one drawing file
/// (IM11): layer rows set in the cut technology panel, and each part's
/// contour choices in the order they were painted.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct DrawingChoices {
    /// Layer rows set by hand; the others keep the role they start with.
    pub roles: BTreeMap<String, dxf::LayerRole>,
    /// Each part's contour choices, by its place in the file.
    pub contours: BTreeMap<usize, Vec<ContourChoice>>,
}

impl DrawingChoices {
    /// The layer roles for the file's parts `reads`: the ones they start
    /// with, as `import-drawing` gives them (DF5, DX3), with the rows set here.
    pub fn roles(&self, reads: &[crate::formats::Incoming]) -> BTreeMap<String, dxf::LayerRole> {
        let mut roles = crate::formats::default_roles(reads.iter().map(|r| &r.part));
        for (l, r) in &self.roles {
            if let Some(role) = roles.get_mut(l) {
                *role = *r;
            }
        }
        roles
    }

    /// Part `ix`'s contour choices.
    pub fn of(&self, ix: usize) -> &[ContourChoice] {
        self.contours.get(&ix).map_or(&[], Vec::as_slice)
    }
}

/// Whether two contours are the same shape in the same place.
fn same_place(a: &dxf::Contour, b: &dxf::Contour) -> bool {
    let (ba, bb) = (crate::nest::bbox_of(&a.pts), crate::nest::bbox_of(&b.pts));
    contours::same_shape(a, b) && (ba[0] - bb[0]).abs() <= dxf::JOIN_TOL && (ba[1] - bb[1]).abs() <= dxf::JOIN_TOL
}

/// The contours painted by hand on `painted` (made from `start`), as choices
/// for `now`, the part the drawing makes after a layer row changed: each one
/// `now` still has in the same place, starting as it did, keeps its paint;
/// one the change left out, or made start as something else (it is on that
/// layer), takes the layer's. Also says how many gave way.
fn carry(start: &Part, painted: &Part, now: &Part) -> (Vec<ContourChoice>, usize) {
    let (s, p, n) = (contours::list(start), contours::list(painted), contours::list(now));
    let mut part = now.clone();
    let (mut out, mut gave_way) = (vec![], 0);
    for (k, (sk, pk)) in s.iter().zip(&p).enumerate() {
        if (sk.state, sk.quality) == (pk.state, pk.quality) {
            continue;
        }
        let paint = if pk.state == dxf::ContourState::Cut { contours::Paint::cut_at(pk.quality) } else { contours::Paint::state(pk.state) };
        let Some(j) = n.iter().position(|c| c.state == s[k].state && same_place(c, pk)) else {
            gave_way += 1;
            continue;
        };
        let mut parts = vec![part.clone()];
        match contours::paint(&mut parts, &[], &mut [], 0, &[j], paint, false) {
            Ok(_) => {
                part = parts.swap_remove(0);
                out.push(ContourChoice { contours: vec![j], paint, same: false });
            }
            Err(_) => gave_way += 1,
        }
    }
    (out, gave_way)
}

/// A layer row set to `role` in the import preview's panel (IM11): the
/// file's parts are made again with it, so every contour on that layer takes
/// it (DF5, CS2). A contour painted by hand that the change leaves in place,
/// starting as before, keeps its paint; one on that layer takes the layer's.
/// The new choices, and how many contours painted by hand gave way.
pub fn set_layer(cfg: &AppSettings, spec: &SheetSpec, reads: &[crate::formats::Incoming], choices: &DrawingChoices, layer: &str, role: dxf::LayerRole) -> (DrawingChoices, usize) {
    let before = choices.roles(reads);
    let mut next = choices.clone();
    next.roles.insert(layer.to_string(), role);
    let after = next.roles(reads);
    let mut gave_way = 0;
    for (&ix, list) in &choices.contours {
        let Some(read) = reads.get(ix) else { continue };
        let made = |roles: &BTreeMap<String, dxf::LayerRole>, ch: &[ContourChoice]| chosen_part(cfg, spec, read, roles, ch, 0).ok().map(|r| r.0);
        let (kept, lost) = match (made(&before, &[]), made(&before, list), made(&after, &[])) {
            (Some(start), Some(painted), Some(now)) => carry(&start, &painted, &now),
            _ => (vec![], list.iter().map(|c| c.contours.len()).sum()),
        };
        gave_way += lost;
        if kept.is_empty() {
            next.contours.remove(&ix);
        } else {
            next.contours.insert(ix, kept);
        }
    }
    (next, gave_way)
}

#[cfg(test)]
mod program_cut_tests {
    use super::*;

    /// OUT-7, BL40: a stepped cut-off read from a program keeps its corners,
    /// its ends on the sheet edges; a cut with no end outside is a free cut.
    #[test]
    fn a_stepped_cut_off_keeps_its_corners() {
        // The way in from below the sheet, the cut 10 mm in, the steps, the
        // stop 10 mm before the top edge and the run-on past it.
        let path = vec![[700.0, -10.0], [700.0, 10.0], [700.0, 300.0], [650.0, 300.0], [650.0, 490.0], [650.0, 510.0]];
        let c = program_cut(&path, 1000.0, 500.0).unwrap();
        assert_eq!(c.kind, CutKind::Remnant);
        assert_eq!(c.pts, vec![[700.0, 0.0], [700.0, 300.0], [650.0, 300.0], [650.0, 500.0]]);
        let free = program_cut(&[[100.0, 100.0], [200.0, 100.0]], 1000.0, 500.0).unwrap();
        assert_eq!(free.kind, CutKind::Free);
        assert_eq!(free.pts, vec![[100.0, 100.0], [200.0, 100.0]]);
    }
}
