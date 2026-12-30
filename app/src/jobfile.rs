//! Saving and reopening a job: its products (with their own technology,
//! texts and imported drawings), the sheet settings, every nested sheet and
//! the cut lines, in one readable JSON file (`.snjob`). Lantek keeps a job in
//! its database plus per-record files on the server (Nestings\<n/1000>\<n>
//! .chp/.mec/.ret…, MECHANICS.md "How Lantek stores nestings"); this app keeps
//! each job in one file the person chooses.

use crate::cutoff::CutLine;
use crate::nest::{Part, Placed, SheetSpec};
use serde::{Deserialize, Serialize};

/// What a job file says it is, and the newest layout version this build
/// reads. Layout 2: a part on a sheet may sit at an angle that isn't a
/// quarter turn (HM14), which older builds would show and cut at the wrong
/// angle, so they refuse it ("made by a newer version"). Layout 3: a part
/// opened from a machine program keeps the micro-joints the program left
/// (BL96), which older builds would cut through. Layout 4: a part has beveled
/// edges (BEV15), which older builds would cut upright.
pub const FORMAT: &str = "nestpro-job";
pub const VERSION: u32 = 4;
/// A job with a program's micro-joints and no bevels is written as layout 3.
pub const VERSION_PROGRAM_JOINTS: u32 = 3;
/// A job with a part at a free angle and neither of those is written as
/// layout 2.
pub const VERSION_FREE_ANGLES: u32 = 2;
/// A job with every part on a quarter turn is written as layout 1, which
/// older builds still open.
pub const VERSION_QUARTER_TURNS: u32 = 1;
/// The job file extension.
pub const EXT: &str = "snjob";

/// A question an agent leaves for the programmer about a part (AG11).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Question {
    /// The part, by its name in the job.
    pub part: String,
    /// The contours it is about, as part-info numbers them (from 1); none:
    /// the whole part.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contours: Vec<usize>,
    pub text: String,
}

/// A job an agent prepared, waiting for a programmer (AG10): until a
/// programmer marks it reviewed, no agent writes its programs to a folder,
/// books its stock or sends its nest.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Review {
    /// What the agent wasn't sure of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<Question>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct JobFile {
    /// The program version that last wrote the file (UP5), first in it.
    /// None for a job saved before versions were recorded, which counts as
    /// old. Every save records the saving program's own (`to_text_on`). A
    /// program older than it opens the job read-only and never saves over
    /// it (UP7, UP9).
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::shared::version_field")]
    pub program_version: Option<String>,
    pub format: String,
    pub version: u32,
    pub name: String,
    pub week: String,
    pub parts: Vec<Part>,
    pub spec: SheetSpec,
    pub sheets: Vec<Vec<Placed>>,
    /// Each sheet's format (size, remnant outline, stock reference). Older
    /// files have none: every sheet is then the job's sheet size.
    #[serde(default)]
    pub formats: Vec<crate::nest::SheetFormat>,
    /// Sheets taken from stock, per reference, when the job was saved.
    #[serde(default)]
    pub held: std::collections::BTreeMap<String, i32>,
    #[serde(default)]
    pub cut_lines: Vec<Vec<CutLine>>,
    #[serde(default)]
    pub method: String,
    /// Contours picked by hand, in cutting order, per sheet.
    #[serde(default)]
    pub manual_cuts: Vec<Vec<crate::cnc::ManualCut>>,
    /// Parts or sheet changed since the last nest.
    #[serde(default)]
    pub stale: bool,
    /// The sheet stock follows this job: its sheets are taken (`held`) and its
    /// remnants stored. The window books a job on every save; an agent books
    /// it with `stock-book` (until then its nestings leave the stock alone),
    /// except a job file that is a library job, which the window books (LB10).
    #[serde(default)]
    pub booked: bool,
    /// The ERP/MES work the job came from (integrations::ErpJob), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub erp: Option<crate::integrations::ErpJob>,
    /// A Library job: who saved it, and when (LB5). Set by the Library when
    /// it stores the job; None for a job file, and for a Library job saved
    /// before saves recorded it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<crate::shared::Saved>,
    /// The Library record this job is, at the revision it was read or last
    /// saved at (LB7). Set by the Library; a job file an agent opened from the
    /// Library keeps it, so its next save goes over that record while nobody
    /// else has saved it since. None for a job never in the Library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<crate::library::Record>,
    /// Library parts in the job, by name: the record each was added from or
    /// last saved to, at its revision then (LB7).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub library_parts: std::collections::BTreeMap<String, crate::library::Record>,
    /// RP3: the exact setup used, independent of later Library saves.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub repeats: crate::engine::repeats::Links,
    /// The name of the job's material (`spec.material`), written on every
    /// save from the material list, so a job from another Library finds its
    /// material again by name (MA17). Empty in a job saved before names were
    /// stored. Readers go by `spec.material`.
    #[serde(default)]
    pub material_name: String,
    /// Waiting for a programmer's review (AG10): an agent prepared the job.
    /// None once a programmer marked it reviewed, and for a job a person made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<Review>,
    /// The job's tube parts (TUB-3), programmed in the Tube cutting
    /// workspace. Older jobs have none; a job without any is written as
    /// before, so older program versions read it unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tube_parts: Vec<crate::engine::tube::TubePart>,
    /// TU32: the approved layout input and exact piece positions. Rechecked on use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar_plan: Option<std::sync::Arc<crate::engine::tubeplan::Plan>>,
    /// Whether the last Nest all (the window's or agents' `nest`) nested the
    /// part groups in zones of their own: then what each line of the job's
    /// sheet list gave isn't said (JS13). None in an older job: read as the
    /// Group by attribute tick (agents: the machine's setting).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoned: Option<bool>,
}

/// The layout a job needs: 4 only when a part is beveled, 3 only when a part
/// keeps a program's micro-joints, 2 only when a part sits at a free angle.
pub fn layout_for(job: &JobFile) -> u32 {
    if job.parts.iter().any(|p| !p.bevels.is_empty()) {
        VERSION
    } else if job.parts.iter().any(|p| p.custom.as_ref().is_some_and(|c| !c.program_joints.is_empty())) {
        VERSION_PROGRAM_JOINTS
    } else if job.sheets.iter().flatten().any(|p| !p.spin.is_none()) {
        VERSION_FREE_ANGLES
    } else {
        VERSION_QUARTER_TURNS
    }
}

/// The job as written to its file, marked with the layout it needs, with
/// its material's id and name (invariant 3, MA17), by a program on
/// `version`, which the file records (UP5).
pub fn to_text_on(job: &JobFile, version: &str) -> Result<String, String> {
    let v = layout_for(job);
    let name = crate::engine::material::stored_name(job.spec.material, &job.material_name);
    // MA31: an unresolved material is saved with the file's own number.
    let id = crate::engine::material::file_id(job.spec.material);
    let stamp = Some(version.to_string());
    // MA17: each tube part with its own material's number and name too.
    let tubes = || {
        job.tube_parts.iter().map(|t| {
            let mut t = t.clone();
            t.material_name = crate::engine::material::stored_name(t.material, &t.material_name);
            t.material = crate::engine::material::file_id(t.material);
            t
        })
    };
    let tubes_as_read = tubes().eq(job.tube_parts.iter().cloned());
    if job.version == v && job.material_name == name && id == job.spec.material && job.program_version == stamp && tubes_as_read {
        return serde_json::to_string_pretty(job).map_err(|e| e.to_string());
    }
    let mut out = JobFile { version: v, material_name: name, program_version: stamp, tube_parts: tubes().collect(), ..job.clone() };
    out.spec.material = id;
    serde_json::to_string_pretty(&out).map_err(|e| e.to_string())
}

/// Save a job file by this program, outside a shop and any Library.
pub fn save(path: &std::path::Path, job: &JobFile) -> Result<(), String> {
    save_under(path, job, &crate::shared::Versions::this(crate::updates::VERSION), None)
}

/// The write lock a job save holds from its version check through the
/// write (UP7): the Library's, while its folder `library_dir` can be used,
/// so a PC on a newer version can't save in between (a job file in the
/// Library, or anywhere the PCs sharing it save jobs). None while it can't
/// be reached: a job file elsewhere is still saved then.
pub fn save_lock(library_dir: &std::path::Path) -> Result<Option<crate::shared::WriteLock>, String> {
    if crate::library::usable(library_dir).is_err() {
        return Ok(None);
    }
    crate::shared::WriteLock::take(library_dir).map(Some)
}

/// UP7: may a program on `versions` save a job over `path`? Not when a newer
/// version wrote the file there. Checked under the save's write lock
/// before anything else the save does (stock, Library records, undo copy).
pub fn may_save(path: &std::path::Path, versions: &crate::shared::Versions) -> Result<(), String> {
    crate::shared::may_write_over(path, versions, &what(path))
}

/// Save a job file by a program on `versions.this`, which the file records
/// (UP5), while `lock` (the save's write lock, `save_lock`) is held: the
/// version check and the write under one hold of it. Refused, saying to
/// update this PC, when the file there was last written by a newer version
/// (UP7, UP8).
pub fn save_under(path: &std::path::Path, job: &JobFile, versions: &crate::shared::Versions, lock: Option<&crate::shared::WriteLock>) -> Result<(), String> {
    may_save(path, versions)?;
    save_checked(path, job, versions, lock)
}

/// `save_under` for a caller that has made its version check (`may_save`)
/// under this same hold of `lock` already: nobody can have saved the file
/// in between, so the write follows straight away.
pub fn save_checked(path: &std::path::Path, job: &JobFile, versions: &crate::shared::Versions, lock: Option<&crate::shared::WriteLock>) -> Result<(), String> {
    let text = to_text_on(job, &versions.this)?;
    // Write next to it, then rename, so a crash never leaves half a file
    // (as Expert rewrites LANTEKIN.CNI through a temporary file, LK3); the
    // temporary file is this writer's own (LB3), and with the lock, only
    // while it is still this writer's (LB2).
    crate::shared::write_file(path, text.as_bytes(), lock)
}

/// "The job file DEMO-001.snjob", as a refusal names it.
pub fn what(path: &std::path::Path) -> String {
    format!("The job file {}", path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned()))
}



pub fn load(path: &std::path::Path) -> Result<JobFile, String> {
    load_versioned(path).map(|(j, _)| j)
}

/// A job file and the program version that last wrote it, from the same
/// read (UP5: None for a job saved before versions were recorded). A
/// program older than that version opens the job read-only and never saves
/// over it (UP7, UP9).
pub fn load_versioned(path: &std::path::Path) -> Result<(JobFile, Option<String>), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
    let j: JobFile = serde_json::from_str(text).map_err(|e| format!("not a job file ({e})"))?;
    if j.format != FORMAT {
        return Err("not a sheet-nesting job file".into());
    }
    if j.version > VERSION {
        return Err(format!("made by a newer version (layout {} > {VERSION})", j.version));
    }
    // Every placed part is one of the job's parts (a hand edit or a sync
    // clash can break that): refused, naming it, rather than read and crash.
    for (s, sheet) in j.sheets.iter().enumerate() {
        if let Some(p) = sheet.iter().find(|p| p.part >= j.parts.len()) {
            return Err(format!("damaged: sheet {} places part {}, but the job has {} part(s); open an earlier copy of the job (the .snjob~ beside it, or a backup)", s + 1, p.part.saturating_add(1), j.parts.len()));
        }
    }
    let written = j.program_version.clone();
    Ok((with_material(j), written))
}

/// The materials a job uses: its sheets' and each tube part's (TU12, MA20).
pub fn materials(sheets: usize, tubes: &[crate::engine::tube::TubePart]) -> Vec<usize> {
    std::iter::once(sheets).chain(tubes.iter().map(|t| t.material)).collect()
}

impl JobFile {
    pub fn materials(&self) -> Vec<usize> {
        materials(self.spec.material, &self.tube_parts)
    }
}

/// MA17: the job's material as the list has it: by id, else by the name it
/// was saved with; each tube part's the same way. The file itself is left
/// as it is until it is saved.
pub fn with_material(mut j: JobFile) -> JobFile {
    j.spec.material = crate::engine::material::read_material(j.spec.material, &j.material_name);
    for t in &mut j.tube_parts {
        t.material = crate::engine::material::read_material(t.material, &t.material_name);
    }
    j
}

#[cfg(test)]
mod jobfile_tests {
    use super::*;
    use crate::nest::Shape;

    #[test]
    fn a_job_survives_saving_and_reopening() {
        let geo = crate::dxf::parse(crate::dxf::SAMPLE_DXF).unwrap().0;
        let mut tech = crate::nest::PartTech::default();
        tech.micro_joints = 3;
        let parts = vec![
            Part { name: "Plate".into(), shape: Shape::PlateHole, w: 120.0, h: 80.0, qty: 2, rotate: true, color: 3, tech: Some(tech), custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] },
            Part { name: "Drawn".into(), shape: Shape::Custom, w: geo.w, h: geo.h, qty: 1, rotate: false, color: 4, tech: None, custom: Some(std::sync::Arc::new(geo)), rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] },
        ];
        let spec = SheetSpec { w: 2000.0, h: 1000.0, margin: 5.0, gap: 5.0, material: 1, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let sheets = vec![vec![Placed { part: 0, x: 5.0, y: 5.0, w: 120.0, h: 80.0, turns: 1, mirror: true, spin: Default::default() }]];
        let cuts = vec![vec![CutLine { pts: vec![[300.0, 0.0], [300.0, 1000.0]], kind: crate::cutoff::CutKind::Remnant }]];
        // The sheet is an L-shaped remnant from stock.
        let outline = crate::stock::Outline { outer: vec![[0.0, 0.0], [2000.0, 0.0], [2000.0, 1000.0], [800.0, 1000.0], [800.0, 400.0], [0.0, 400.0]], holes: vec![] };
        let formats = vec![crate::nest::SheetFormat { w: 2000.0, h: 1000.0, outline: Some(outline), stock_ref: "2-16".into(), remnant: true, ..Default::default() }];
        let j = JobFile { program_version: None, format: FORMAT.into(), version: VERSION, name: "Frames".into(), week: "W12".into(), parts, spec, sheets, formats, held: Default::default(), cut_lines: cuts, method: "Modules".into(), manual_cuts: vec![vec![crate::cnc::ManualCut { placed: 0, contour: 0, start: [5.0, 5.0], reverse: true, whole: None }]], stale: true, booked: false, erp: None, saved: None, library: None, library_parts: Default::default(), repeats: Default::default(), material_name: String::new(), review: None, tube_parts: vec![], bar_plan: None, zoned: None };
        let d = crate::testdir::TestDir::made("test_job");
        let path = d.join("test_job.snjob");
        save(&path, &j).unwrap();
        let k = load(&path).unwrap();
        assert_eq!((k.name.as_str(), k.week.as_str(), k.parts.len()), ("Frames", "W12", 2));
        assert_eq!(k.parts[0].tech.unwrap().micro_joints, 3);
        let (a, b) = (j.parts[1].custom.as_ref().unwrap(), k.parts[1].custom.as_ref().unwrap());
        assert_eq!(a.outline, b.outline);
        assert_eq!(a.holes.len(), b.holes.len());
        assert_eq!(k.sheets, j.sheets);
        assert_eq!(k.formats, j.formats);
        assert_eq!(k.cut_lines, j.cut_lines);
        assert_eq!((k.manual_cuts.clone(), k.stale), (j.manual_cuts.clone(), true));
        assert_eq!((k.spec.w, k.spec.material), (2000.0, 1));
        // A job saved before sheets had formats opens with the job's size.
        let mut old: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        old.as_object_mut().unwrap().remove("formats");
        std::fs::write(&path, old.to_string()).unwrap();
        let k = load(&path).unwrap();
        let mut r = crate::nest::NestResult { sheets: k.sheets, formats: k.formats, method: String::new(), tried: 0 };
        r.normalise(&k.spec);
        assert_eq!(r.formats, vec![crate::nest::SheetFormat::rect(2000.0, 1000.0)]);
        // Something else is refused.
        std::fs::write(&path, "{\"format\":\"other\"}").unwrap();
        assert!(load(&path).is_err());
    }

    #[test]
    fn only_a_job_with_a_part_at_a_free_angle_needs_the_new_layout() {
        // HM14: a part at 30° is written as layout 2, which older builds
        // refuse rather than cut at the wrong angle; quarter turns stay at 1.
        let part = Part { name: "P".into(), shape: Shape::Rectangle, w: 100.0, h: 40.0, qty: 1, rotate: true, color: 0, tech: None, custom: None, rots: Default::default(), texts: vec![], group: String::new(), erp: vec![], bevels: vec![] };
        let spec = SheetSpec { w: 1000.0, h: 500.0, margin: 10.0, gap: 5.0, material: 0, thickness: 3.0, level: 3, machine: Default::default(), kerf: Default::default(), gas: None, pick: Default::default(), sheet_list: vec![] };
        let quarter = Placed { x: 10.0, y: 10.0, ..crate::nest::oriented(&part, 0, 90.0, false) };
        let mut j = JobFile { program_version: None, format: FORMAT.into(), version: VERSION, name: "DEMO-001".into(), week: String::new(), parts: vec![part.clone()], spec, sheets: vec![vec![quarter]], formats: vec![], held: Default::default(), cut_lines: vec![], method: String::new(), manual_cuts: vec![], stale: false, booked: false, erp: None, saved: None, library: None, library_parts: Default::default(), repeats: Default::default(), material_name: String::new(), review: None, tube_parts: vec![], bar_plan: None, zoned: None };
        let version = |j: &JobFile| serde_json::from_str::<serde_json::Value>(&to_text_on(j, crate::updates::VERSION).unwrap()).unwrap()["version"].as_u64();
        assert_eq!(version(&j), Some(1));
        j.sheets[0].push(Placed { x: 300.0, y: 10.0, ..crate::nest::oriented(&part, 0, 30.0, false) });
        assert_eq!(version(&j), Some(2));
        // BL96: a part that keeps a program's micro-joints needs layout 3,
        // which older builds refuse rather than cut through the joints.
        let mut with_joints = j.clone();
        let geo = crate::dxf::CustomGeo { program_joints: vec![crate::dxf::ProgramJoint { from: [100.0, 10.0], to: [100.0, 10.5], pierce: [105.0, 10.5], out: None }], ..Default::default() };
        with_joints.parts[0].custom = Some(std::sync::Arc::new(geo));
        assert_eq!(version(&with_joints), Some(3));
        // BEV15: a beveled part needs layout 4: older builds would cut its
        // edges upright.
        let mut beveled = with_joints.clone();
        crate::engine::bevel::set(&mut beveled.parts[0], 0, None, 30.0, crate::engine::bevel::Wider::Top).unwrap();
        assert_eq!(version(&beveled), Some(4));
        let d = crate::testdir::TestDir::new("layout");
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("DEMO-001.snjob");
        save(&path, &j).unwrap();
        assert_eq!(load(&path).unwrap().sheets, j.sheets);
        let _ = std::fs::remove_dir_all(&d);
    }
}
