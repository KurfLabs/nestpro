//! The set-up (SH17–SH21): the screens a new PC is walked through before
//! the program opens, for each way it keeps its work; where each machine's
//! post files live; and every folder the program keeps, with what it holds
//! and when it is made. The window's set-up (`setupui.rs`) and agents'
//! `app-folders` both read from here.

use crate::settings::{AppSettings, Machine, Output};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// How this PC keeps its work (SH9): it starts a shop, joins one, or keeps
/// a Library of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Start,
    Join,
    ThisPc,
}

impl Way {
    pub const ALL: [Way; 3] = [Way::Start, Way::Join, Way::ThisPc];

    /// Its title and its one short line.
    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            Way::Start => ("Start a shop", "Make a folder on the server the shop's folder. This PC becomes its admin PC."),
            Way::Join => ("Join a shop", "Use the shop's folder on the server, e.g. \\\\srv\\Nesting."),
            Way::ThisPc => ("Just this PC", "A Library on this PC only. You can join a shop later."),
        }
    }

    /// Who it is for, under the line.
    pub fn best_for(self) -> &'static str {
        match self {
            Way::Start => "The first programming PC in the shop",
            Way::Join => "Every other programming PC",
            Way::ThisPc => "Trying the program, or a one-PC shop",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Way::Start => "start",
            Way::Join => "join",
            Way::ThisPc => "this_pc",
        }
    }
}

/// One screen of the set-up (SH17).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Welcome,
    Way,
    Library,
    Machines,
    Programs,
    Backups,
    Finish,
}

/// SH17: the screens for a way, in order. A joining PC has no Backups
/// screen: Keep and the second place are the shop's settings (SH3, BK4),
/// shown on the last screen as they are. Before a way is picked, all of
/// them.
pub fn steps(way: Option<Way>) -> Vec<Step> {
    let mut v = vec![Step::Welcome, Step::Way, Step::Library, Step::Machines, Step::Programs];
    if way != Some(Way::Join) {
        v.push(Step::Backups);
    }
    v.push(Step::Finish);
    v
}

/// The screen after `at` (None: `at` is the last, or isn't one of them).
pub fn next(way: Option<Way>, at: Step) -> Option<Step> {
    let s = steps(way);
    s.iter().position(|x| *x == at).and_then(|i| s.get(i + 1)).copied()
}

/// SH17: the screen Back goes to from `at`. Once the Library screen is
/// done, Back never goes to it or before it: this PC's Library or shop is
/// changed in Settings → Shop and Settings → Folders from then on.
pub fn back(way: Option<Way>, at: Step, library_done: bool) -> Option<Step> {
    let s = steps(way);
    let i = s.iter().position(|x| *x == at)?;
    let to = *s.get(i.checked_sub(1)?)?;
    let floor = s.iter().position(|x| *x == Step::Library).unwrap_or(0);
    if library_done && s.iter().position(|x| *x == to).is_some_and(|k| k <= floor) {
        return None;
    }
    Some(to)
}

impl Step {
    /// Its name in the list of screens.
    pub fn title(self, way: Option<Way>) -> &'static str {
        match self {
            Step::Welcome => "Welcome",
            Step::Way => "How this PC works",
            Step::Library if way == Some(Way::ThisPc) => "This PC's Library",
            Step::Library => "Shop folder",
            Step::Machines => "Machines & posts",
            Step::Programs => "Programs",
            Step::Backups => "Backups",
            Step::Finish => "Review & finish",
        }
    }

    /// Its line under the name.
    pub fn line(self, way: Option<Way>) -> &'static str {
        match self {
            Step::Welcome => "What the set-up covers",
            Step::Way => "Start, join or this PC only",
            Step::Library if way == Some(Way::ThisPc) => "Where this PC keeps its work",
            Step::Library => "Where the shop's work lives",
            Step::Machines => "What you cut on, and each post",
            Step::Programs => "Where finished programs go",
            Step::Backups => "A copy of the work every day",
            Step::Finish => "Every folder, and what it holds",
        }
    }
}

/// SH20: the way a set-up left unfinished goes on with, told from this
/// PC's Library: a shop whose admin PC this is was started here; another
/// shop was joined; no shop is a Library of this PC's own.
pub fn resume_way(shop_admin: Option<&str>, this_pc: &str) -> Way {
    match shop_admin {
        Some(admin) if admin.eq_ignore_ascii_case(this_pc) => Way::Start,
        Some(_) => Way::Join,
        None => Way::ThisPc,
    }
}

// ---------------------------------------------------------------------------
// Where the post files live (SH18).
// ---------------------------------------------------------------------------

/// Where one post file is, as the set-up shows it (SH18).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PostHome {
    /// No file: the program's own values.
    BuiltIn,
    /// On the server, by its `\\server\share` path: the same file for every PC.
    Share,
    /// Through a drive letter that is `share` on this PC: other PCs may map
    /// another letter, or none.
    Drive { share: String },
    /// On this PC's own disk.
    ThisPc,
    /// Named, but it can't be opened.
    Missing,
}

impl PostHome {
    /// Its short tag.
    pub fn tag(&self) -> &'static str {
        match self {
            PostHome::BuiltIn => "built-in values",
            PostHome::Share => "on the server",
            PostHome::Drive { .. } => "on a mapped drive",
            PostHome::ThisPc => "on this PC only",
            PostHome::Missing => "can't be opened",
        }
    }

    /// What it means, in a line.
    pub fn meaning(&self) -> String {
        match self {
            PostHome::BuiltIn => "No post file: programs use the program's own block numbers, units and file name.".into(),
            PostHome::Share => "Every PC can read this same file.".into(),
            PostHome::Drive { share } => format!("This drive is {share} on this PC; another PC may not have the same letter. Pick the file by its \\\\server\\share path."),
            PostHome::ThisPc => "Only this PC has this file. Keep post files in a folder on the server so every PC uses the same ones.".into(),
            PostHome::Missing => "The file isn't there, or this PC can't open it: Export CNC refuses until it can (EXP2).".into(),
        }
    }

    /// The file is where every PC can use it, or there is none to share.
    pub fn good(&self) -> bool {
        matches!(self, PostHome::BuiltIn | PostHome::Share)
    }

    pub fn key(&self) -> &'static str {
        match self {
            PostHome::BuiltIn => "built_in",
            PostHome::Share => "server",
            PostHome::Drive { .. } => "mapped_drive",
            PostHome::ThisPc => "this_pc",
            PostHome::Missing => "missing",
        }
    }
}

/// SH18: where the post file `path` is.
pub fn post_home(path: &str) -> PostHome {
    post_home_with(path, |p| crate::shop::full_folder(p).0)
}

/// `post_home`, asking `full` for the `\\server\share` path behind a
/// drive letter (the path as it is when it has none).
pub fn post_home_with(path: &str, full: impl Fn(&str) -> String) -> PostHome {
    let p = path.trim();
    if p.is_empty() {
        return PostHome::BuiltIn;
    }
    if std::fs::File::open(p).is_err() {
        return PostHome::Missing;
    }
    if p.starts_with("\\\\") || p.starts_with("//") {
        return PostHome::Share;
    }
    let f = full(p);
    if f.starts_with("\\\\") {
        let share = f.split('\\').filter(|s| !s.is_empty()).take(2).collect::<Vec<_>>().join("\\");
        return PostHome::Drive { share: format!("\\\\{share}") };
    }
    PostHome::ThisPc
}

/// The post files machine `m` writes its programs with, each with its name
/// (SH18): the post library for ISO G-code; the post settings and library
/// for BLM; none for OMAX, which writes path files. A BLM or OMAX machine
/// that still names an ISO post library lists it too: export reads it, and
/// refuses while it can't be opened (EXP2).
pub fn post_files(m: &Machine) -> Vec<(&'static str, &str)> {
    let mut files = match m.output {
        Output::Iso => return vec![("Post library", m.post_lib.as_str())],
        Output::BlmSiemens => vec![("Post settings (.PS1)", m.blm_ps1.as_str()), ("Post library (.CF1)", m.blm_cf1.as_str())],
        Output::ByStar => vec![("Post settings (.ps1)", m.bystar.ps1.as_str()), ("Post library (.CF1)", m.bystar.cf1.as_str())],
        Output::Omax => vec![],
    };
    if !m.post_lib.is_empty() {
        files.push(("ISO post library", m.post_lib.as_str()));
    }
    files
}

// ---------------------------------------------------------------------------
// The folders the program keeps (SH19).
// ---------------------------------------------------------------------------

/// Which part of the list a folder is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    /// The Library's folder: the shop folder in a shop.
    Library,
    /// This PC only.
    ThisPc,
    /// Where Export CNC writes.
    Programs,
}

impl Area {
    pub fn title(self, shop: bool) -> &'static str {
        match self {
            Area::Library if shop => "In the shop folder (every PC)",
            Area::Library => "In the Library",
            Area::ThisPc => "On this PC",
            Area::Programs => "Programs",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Area::Library => "library",
            Area::ThisPc => "this_pc",
            Area::Programs => "programs",
        }
    }
}

/// One folder the program keeps (SH19).
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub area: Area,
    /// Its name as it shows in Explorer.
    pub name: String,
    pub path: PathBuf,
    /// What it holds.
    pub holds: String,
    /// When the program makes it.
    pub made: String,
    /// It is there now.
    pub there: bool,
}

/// The folders the list is about: this PC's Library (and whether it is a
/// shop), its settings folder, its `Documents\Sheet Nesting` and where its
/// trial copies go.
#[derive(Clone, Debug)]
pub struct Roots {
    pub library: PathBuf,
    pub shop: bool,
    pub pc_dir: PathBuf,
    pub documents: PathBuf,
    pub trials: PathBuf,
}

impl Roots {
    /// This PC's, for the Library `library`.
    pub fn of(library: &Path, pc_dir: &Path) -> Roots {
        let shop = crate::shop::read(library).ok().flatten().is_some();
        Roots { library: library.to_path_buf(), shop, pc_dir: pc_dir.to_path_buf(), documents: crate::library::documents_dir(), trials: super::rollout::trials_root() }
    }
}

/// The Library's own files beside its folders, in a line (SH19).
pub const LIBRARY_FILES: &str = "Also in it: index.json (the list of jobs and parts), job-folders.json and part-folders.json (the folder trees), backup-id.txt, library.lock while a PC is saving, and shop.json in a shop.";

/// SH19: every folder the program keeps for this PC's set-up, with what
/// it holds, when it is made and whether it is there now. Nothing is made
/// by asking.
pub fn places(cfg: &AppSettings, r: &Roots) -> Vec<Place> {
    let mut out = vec![];
    let mut add = |area: Area, name: &str, path: PathBuf, holds: &str, made: &str| {
        let there = path.is_dir();
        out.push(Place { area, name: name.to_string(), path, holds: holds.to_string(), made: made.to_string(), there });
    };
    let lib = &r.library;
    let lib_name = lib.file_name().map_or_else(|| lib.display().to_string(), |n| n.to_string_lossy().into_owned());
    if r.shop {
        add(Area::Library, &lib_name, lib.clone(), "The shop folder: the Library every PC in the shop works in", "Made on the server by you; the program never makes it");
    } else {
        add(Area::Library, &lib_name, lib.clone(), "This PC's Library: its jobs, parts and sheet stock", "When the Library was made (Just this PC, or Settings → Folders)");
    }
    let sub = |n: &str| lib.join(n);
    add(Area::Library, "Jobs", sub("Jobs"), "Saved jobs, in a numbered folder for each thousand", "The first job saved to the Library");
    add(Area::Library, "Products", sub("Products"), "Library parts, numbered the same way", "The first part saved to the Library");
    add(Area::Library, crate::stock::FOLDER, sub(crate::stock::FOLDER), "The sheet stock and the material list", "The first stock or material change");
    add(Area::Library, super::inuse::FOLDER, sub(super::inuse::FOLDER), "Which PC has which job open, one small file each", "The first job opened with \"warn when someone else has it\" on");
    add(Area::Library, super::feedback::FOLDER, sub(super::feedback::FOLDER), "Notes saved with Feedback, a folder each", "The first note saved");
    if r.shop {
        add(Area::Library, crate::shop::PCS, sub(crate::shop::PCS), "One small record per PC: the shop's PCs list", "When the shop was started");
        add(Area::Library, crate::shop::UPDATES, sub(crate::shop::UPDATES), "The release every PC installs, a folder per version", "When the shop was started; filled by Roll out to the shop");
        add(Area::Library, crate::backup::FOLDER, sub(crate::backup::FOLDER), "One zip of the Library a day, kept for the shop's Keep days", "When the shop was started");
    } else if let Ok(b) = crate::backup::folder(lib, false) {
        add(Area::Library, crate::backup::FOLDER, b, "One zip of the Library a day, beside it", "The first day's backup");
    }
    // This PC.
    add(Area::ThisPc, "Settings", r.pc_dir.clone(), "This PC's settings (machines, posts, folders), its window layout and its last crash", "The first time this PC's settings are saved");
    add(Area::ThisPc, "Releases", r.pc_dir.join("Releases"), "Releases fetched to try or roll out (the admin PC)", "The first Try on this PC or Roll out");
    add(Area::ThisPc, "Trials", r.trials.clone(), "Copies of the shop a new release is tried on (the admin PC)", "The first Try on this PC");
    add(Area::ThisPc, "Sheet Nesting", r.documents.clone(), "Job files saved with Save as…, and part drawings saved as DXF (a folder per job)", "The first Save as… or DXF saved");
    add(Area::ThisPc, super::feedback::FOLDER, r.documents.join(super::feedback::FOLDER), "Feedback notes saved while the Library can't be reached", "The first such note");
    // Where programs go: each machine's folder, or the export folder.
    let mut bases: Vec<(PathBuf, Vec<String>)> = vec![];
    for (k, m) in cfg.machines.iter().enumerate() {
        let b = super::overflow::programs_base(cfg, k);
        match bases.iter_mut().find(|(p, _)| super::overflow::same_folder(p, &b)) {
            Some((_, names)) => names.push(m.name.clone()),
            None => bases.push((b, vec![m.name.clone()])),
        }
    }
    for (b, names) in bases {
        let name = b.file_name().map_or_else(|| b.display().to_string(), |n| n.to_string_lossy().into_owned());
        add(Area::Programs, &name, b, &format!("Programs for {}, a folder per job", names.join(", ")), "The first Export CNC");
    }
    out
}

/// SH19 for agents: the folders, and where each machine's post files are
/// (SH18).
pub fn report(cfg: &AppSettings, r: &Roots) -> Value {
    let places = places(cfg, r);
    json!({
        "library": r.library.display().to_string(),
        "shop": r.shop,
        "folders": places.iter().map(|p| json!({
            "area": p.area.key(), "name": p.name, "path": p.path.display().to_string(), "holds": p.holds, "made": p.made, "there": p.there,
        })).collect::<Vec<_>>(),
        "library_files": LIBRARY_FILES,
        "machines": cfg.machines.iter().enumerate().map(|(k, m)| json!({
            "machine": k + 1, "name": m.name, "does": m.kind.key(), "output": m.output.key(),
            "programs_folder": super::overflow::programs_base(cfg, k).display().to_string(),
            "post_files": post_files(m).into_iter().map(|(what, f)| {
                let h = post_home(f);
                json!({"what": what, "file": f, "where": h.key(), "note": h.meaning()})
            }).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

/// SH19: the list in lines, for `app-folders` and `--text`.
pub fn lines(cfg: &AppSettings, r: &Roots) -> String {
    let places = places(cfg, r);
    let mut s = String::new();
    for area in [Area::Library, Area::ThisPc, Area::Programs] {
        s.push_str(&format!("{}:\n", area.title(r.shop)));
        for p in places.iter().filter(|p| p.area == area) {
            let state = if p.there { "there" } else { "made when needed" };
            s.push_str(&format!("  {} — {} ({}; {}): {}\n", p.name, p.holds, state, p.made, p.path.display()));
        }
    }
    s.push_str(LIBRARY_FILES);
    for (k, m) in cfg.machines.iter().enumerate() {
        let posts = post_files(m);
        let posts = if posts.is_empty() {
            "no post file (OMAX path files)".to_string()
        } else {
            posts.iter().map(|(what, f)| format!("{what} {}", if f.is_empty() { post_home(f).tag().to_string() } else { format!("{f} ({})", post_home(f).tag()) })).collect::<Vec<_>>().join(", ")
        };
        s.push_str(&format!("\nMachine {} {}: {posts}; programs into {}", k + 1, m.name, super::overflow::programs_base(cfg, k).display()));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_joining_pc_has_no_backups_screen() {
        // SH17: Keep and the second place are the shop's (SH3).
        assert!(!steps(Some(Way::Join)).contains(&Step::Backups));
        assert!(steps(Some(Way::Start)).contains(&Step::Backups));
        assert!(steps(Some(Way::ThisPc)).contains(&Step::Backups));
        assert_eq!(steps(None).first(), Some(&Step::Welcome));
        assert_eq!(steps(Some(Way::Join)).last(), Some(&Step::Finish));
        assert_eq!(next(Some(Way::Join), Step::Programs), Some(Step::Finish));
        assert_eq!(next(Some(Way::Start), Step::Programs), Some(Step::Backups));
        assert_eq!(next(Some(Way::Start), Step::Finish), None);
    }

    #[test]
    fn back_never_goes_to_the_library_screen_once_it_is_done() {
        // SH17: the Library is changed in Settings from then on.
        assert_eq!(back(Some(Way::Start), Step::Machines, false), Some(Step::Library));
        assert_eq!(back(Some(Way::Start), Step::Machines, true), None);
        assert_eq!(back(Some(Way::Start), Step::Programs, true), Some(Step::Machines));
        assert_eq!(back(Some(Way::Join), Step::Library, false), Some(Step::Way));
        assert_eq!(back(None, Step::Welcome, false), None);
    }

    #[test]
    fn an_unfinished_set_up_goes_on_the_way_it_was_begun() {
        // SH20.
        assert_eq!(resume_way(Some("PC-A"), "pc-a"), Way::Start);
        assert_eq!(resume_way(Some("PC-A"), "PC-B"), Way::Join);
        assert_eq!(resume_way(None, "PC-B"), Way::ThisPc);
    }

    #[test]
    fn a_post_file_is_on_the_server_on_this_pc_or_missing() {
        // SH18.
        let d = crate::testdir::TestDir::made("setup_post_home");
        let f = d.join("Demo.CFF");
        std::fs::write(&f, "demo").unwrap();
        let f = f.display().to_string();
        let plain = |p: &str| p.to_string();
        assert_eq!(post_home_with("", plain), PostHome::BuiltIn);
        assert_eq!(post_home_with("  ", plain), PostHome::BuiltIn);
        assert_eq!(post_home_with(&d.join("none.CFF").display().to_string(), plain), PostHome::Missing);
        assert_eq!(post_home_with(&f, plain), PostHome::ThisPc);
        // A drive letter that is a share on this PC.
        assert_eq!(post_home_with(&f, |_| r"\\srv\Nesting\Posts\Demo.CFF".to_string()), PostHome::Drive { share: r"\\srv\Nesting".into() });
        assert!(PostHome::Share.good() && PostHome::BuiltIn.good() && !PostHome::ThisPc.good() && !PostHome::Missing.good());
    }

    #[test]
    fn each_output_names_its_own_post_files() {
        let mut m = Machine { post_lib: "a.CFF".into(), blm_ps1: "b.PS1".into(), blm_cf1: "c.CF1".into(), ..Default::default() };
        assert_eq!(post_files(&m), vec![("Post library", "a.CFF")]);
        m.output = Output::BlmSiemens;
        assert_eq!(post_files(&m).iter().map(|x| x.1).collect::<Vec<_>>(), vec!["b.PS1", "c.CF1", "a.CFF"]);
        m.output = Output::Omax;
        assert_eq!(post_files(&m), vec![("ISO post library", "a.CFF")], "export still reads it (EXP2)");
        m.post_lib.clear();
        assert!(post_files(&m).is_empty());
    }

    #[test]
    fn the_folder_list_names_the_shops_folders_only_in_a_shop() {
        // SH19.
        let d = crate::testdir::TestDir::new("setup_places");
        let lib = d.join("Nesting");
        crate::library::create(&lib).unwrap();
        let r = |shop| Roots { library: lib.clone(), shop, pc_dir: d.join("settings"), documents: d.join("Documents").join("Sheet Nesting"), trials: d.join("Trials") };
        let cfg = AppSettings { export_dir: d.join("Programs").display().to_string(), ..AppSettings::default() };
        let own = places(&cfg, &r(false));
        assert!(!own.iter().any(|p| p.name == crate::shop::PCS || p.name == crate::shop::UPDATES));
        let b = own.iter().find(|p| p.name == crate::backup::FOLDER).unwrap();
        assert_eq!(b.path, d.join(crate::backup::FOLDER), "a PC of its own backs up beside its Library (BK6)");
        let shop = places(&cfg, &r(true));
        for n in [crate::shop::PCS, crate::shop::UPDATES, crate::backup::FOLDER, "Jobs", "Products", crate::stock::FOLDER] {
            let p = shop.iter().find(|p| p.name == n).unwrap_or_else(|| panic!("{n} isn't listed"));
            assert_eq!(p.area, Area::Library);
            assert!(p.path.starts_with(&lib), "{n}: {}", p.path.display());
        }
        // Nothing is made by asking.
        assert!(!lib.join("Jobs").exists() && !d.join("settings").exists() && !d.join("Programs").exists());
        let progs: Vec<_> = shop.iter().filter(|p| p.area == Area::Programs).collect();
        assert_eq!(progs.len(), 1);
        assert_eq!(progs[0].path, d.join("Programs"));
        assert!(!progs[0].there);
    }

    #[test]
    fn machines_sharing_a_programs_folder_are_one_line() {
        let d = crate::testdir::TestDir::new("setup_programs");
        let own = d.join("Laser");
        let cfg = AppSettings {
            export_dir: d.join("Programs").display().to_string(),
            machines: vec![
                Machine { name: "Laser 01".into(), programs_dir: own.display().to_string(), ..Default::default() },
                Machine { name: "Plasma 01".into(), ..Default::default() },
                Machine { name: "Plasma 02".into(), ..Default::default() },
            ],
            ..AppSettings::default()
        };
        let r = Roots { library: d.join("Library"), shop: false, pc_dir: d.join("s"), documents: d.join("docs"), trials: d.join("t") };
        let progs: Vec<_> = places(&cfg, &r).into_iter().filter(|p| p.area == Area::Programs).collect();
        assert_eq!(progs.len(), 2);
        assert_eq!(progs[0].holds, "Programs for Laser 01, a folder per job");
        assert_eq!(progs[1].holds, "Programs for Plasma 01, Plasma 02, a folder per job");
    }
}
