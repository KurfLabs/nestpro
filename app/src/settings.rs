//! The app's own settings, saved in %APPDATA%\nestpro\settings.ini (~/.config/nestpro/settings.ini on Linux): database
//! connections, machine profiles (how each machine's programs are written),
//! material codes and folders. Nothing here is tied to one install — Lantek
//! Expert's settings can be imported, but every value can be changed.

use std::path::{Path, PathBuf};

/// How a machine's programs are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// ISO G-code (.CNC etc.), shaped by a post library (.CFF/.CF1) or the
    /// built-in defaults.
    Iso,
    /// BLM / Siemens 840D: sheet .SPF + one .SPF per part + list, zipped,
    /// with the .XML job sheet (see blm.rs).
    BlmSiemens,
    /// ByStar Fiber laser: one `.bvc` (job file + XML cut program) per nest,
    /// written as the original's ByStar Fiber post writes it (see bystar.rs).
    ByStar,
    /// OMAX waterjet: one `.omx` path file per sheet, the points with their
    /// cut quality and kerf side, no G-code (see omax.rs).
    Omax,
}

impl Output {
    pub fn key(self) -> &'static str {
        crate::engine::posts::of(self).id
    }
    pub fn from_key(s: &str) -> Self {
        crate::engine::posts::POSTS.iter().find(|p| p.id.eq_ignore_ascii_case(s)).map_or(Output::Iso, |p| p.output)
    }
}

/// A SQL Server database the app can open.
#[derive(Clone, Debug, PartialEq)]
pub struct Connection {
    pub name: String,
    /// `host`, `host\instance` or `host,port`.
    pub server: String,
    pub database: String,
    /// Sign in with the Windows account (otherwise `user` + password).
    pub windows: bool,
    pub user: String,
    /// The password encrypted for this Windows account (DPAPI), or empty.
    pub password_enc: String,
}

impl Default for Connection {
    fn default() -> Self {
        Connection { name: "New connection".into(), server: String::new(), database: String::new(), windows: true, user: String::new(), password_enc: String::new() }
    }
}

/// A machine and how its programs are written.
#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    pub name: String,
    pub output: Output,
    /// Post library (.CFF/.CF1) for ISO output; empty = built-in values.
    pub post_lib: String,
    /// For BLM output: the post's .PS1 and .CF1 (trim overruns, corner angle,
    /// arc tolerance); empty = built-in values.
    pub blm_ps1: String,
    pub blm_cf1: String,
    pub gas_id: u32,
    pub gas_name: String,
    /// What the machine does (laser, plasma, punch …): picking the machine
    /// on the Sheet tab sets the job to it (MK1).
    pub kind: crate::machine::MachineKind,
    /// The sheet and hole order changed in Settings → Machines: they win over
    /// the machine file's (CO16, CO17). Empty = the file's (settings saved
    /// before them have none).
    pub order: crate::ct1::OrderChanges,
    /// The shop's own names for the machine's cut qualities and a note on
    /// what each is for (CQ7). Empty = the machine file's names only.
    pub qualities: crate::qualities::ShopQualities,
    /// The shop's own "pick quality by size" rows (CQ9). Empty = the machine
    /// file's size bands only.
    pub sizes: Vec<crate::qualities::SizeRule>,
    /// EXP3: the folder this machine's programs go under (`<folder>\<job>`);
    /// empty = Settings → Folders' export folder, as for every machine before.
    pub programs_dir: String,
    /// PO5: the post this machine was saved with when this version doesn't
    /// have it (a newer version's); empty when it has. Kept and saved as
    /// read, and its programs are refused until another post is picked.
    pub unknown_post: String,
    /// BV61: a ByStar Fiber machine's post files, the switches changed here
    /// and its technology table's columns; empty = the original's defaults
    /// (settings saved before have none).
    pub bystar: crate::bystar::MachinePost,
    /// BEV3: how far this machine's head tilts for bevels, degrees; 0 = it
    /// doesn't (settings saved before have none).
    pub head_tilt: f64,
}

impl Machine {
    /// BEV3: how far the head tilts, degrees; 0 when it doesn't, or when this
    /// machine's programs have no word for it (only OMAX files do).
    pub fn tilts(&self) -> f64 {
        if self.output == Output::Omax && self.head_tilt.is_finite() { self.head_tilt.clamp(0.0, crate::engine::bevel::HEAD_LEAN) } else { 0.0 }
    }

    /// PO1, PO5: the post this machine is saved with, by its key.
    pub fn post_key(&self) -> &str {
        if self.unknown_post.is_empty() { self.output.key() } else { &self.unknown_post }
    }

    /// The post's name for lists ("BLM LC5"), or the key it was saved with
    /// when this version doesn't have it (PO5).
    pub fn post_name(&self) -> String {
        if self.unknown_post.is_empty() { crate::engine::posts::of(self.output).name.to_string() } else { format!("{} (not in this version)", self.unknown_post) }
    }

    /// GS17: the gas of the list this machine is saved with, when its saved
    /// number and name are one of the list's pairs as the LC5 writes them
    /// (GS2, GS12). None for a pair that isn't (2 named Oxygen, 5 named
    /// Water): it is kept and written as saved until someone picks a gas.
    pub fn gas(&self) -> Option<crate::gas::Gas> {
        crate::gas::Gas::listed(self.gas_id, &self.gas_name)
    }

    /// GS17: pick the machine's gas from the list. It writes both the number
    /// and the name the LC5 program writes (Water: 5 named H2O). Picking the
    /// gas it already has changes nothing (false).
    pub fn pick_gas(&mut self, g: crate::gas::Gas) -> bool {
        let (id, name) = (g.number(), g.program_name());
        let changed = self.gas_id != id || self.gas_name != name;
        self.gas_id = id;
        self.gas_name = name.to_string();
        changed
    }

    /// GS17: what Settings → Machines says about a saved gas number and name
    /// that aren't one of the list's pairs; None when they are.
    pub fn gas_mismatch(&self) -> Option<String> {
        self.gas().is_none().then(|| {
            format!(
                "Saved as gas {} named \"{}\", which isn't one of the list's gases ({}, as programs write them). Jobs without a gas of their own keep being written with {} \"{}\", and new jobs start without one, until you pick a gas here.",
                self.gas_id,
                self.gas_name,
                crate::gas::program_words(),
                self.gas_id,
                self.gas_name
            )
        })
    }
}

impl Default for Machine {
    fn default() -> Self {
        Machine { name: "Laser 01".into(), output: Output::Iso, post_lib: String::new(), blm_ps1: String::new(), blm_cf1: String::new(), gas_id: 1, gas_name: "Nitrogen".into(), kind: Default::default(), order: Default::default(), qualities: Default::default(), sizes: vec![], programs_dir: String::new(), unknown_post: String::new(), bystar: Default::default(), head_tilt: 0.0 }
    }
}

/// Everything saved.
#[derive(Clone, Debug, PartialEq)]
pub struct AppSettings {
    /// A Lantek Expert install to import from (optional).
    pub lantek_dir: String,
    /// Where programs are exported; empty = Documents\Sheet Nesting.
    pub export_dir: String,
    /// The app's own product and job library (a local or shared folder);
    /// empty = Documents\Sheet Nesting\Library.
    pub library_dir: String,
    /// SH9: the first-run screen hasn't been answered yet: these settings are
    /// kept in memory only (`save` writes nothing), so a PC whose person
    /// closes the program before choosing gets the screen again. Never saved.
    pub setup_pending: bool,
    /// SH20: the set-up was begun and its Library screen done, but it
    /// wasn't finished: the next start opens it again where the Library
    /// screen left it. Saved only while true.
    pub setup_open: bool,
    /// LIB-2: the settings file is there but couldn't be read (why, in
    /// words): these are defaults, or what could be read of a file with
    /// letters that aren't UTF-8, kept in memory, and nothing is saved over
    /// the file until a start that reads it. Never saved.
    pub unreadable: Option<String>,
    /// Start with the example jobs (W09_10 … W12).
    pub examples: bool,
    /// The active job: its library record, reopened at start (the original's
    /// ORDENACT.SYS, AJ1–AJ2). Empty = none.
    pub active_job: String,
    /// Job files opened or saved lately, newest first (the Open job menu).
    pub recent_jobs: Vec<String>,
    pub favorite_parts: Vec<String>,
    /// Folders part drawings were imported from lately, newest first (the
    /// import window opens in the first, IM10).
    pub import_dirs: Vec<String>,
    /// Show the selected drawing in the import window (IM5, IM10; default on).
    pub import_preview: bool,
    /// Part data in drawing file names, e.g. [Reference]_[Quantity]_[Material]; empty = off.
    pub name_format: String,
    /// Text put before / after every imported part's reference (FN5).
    pub ref_prefix: String,
    pub ref_suffix: String,
    pub connections: Vec<Connection>,
    pub active_conn: usize,
    pub machines: Vec<Machine>,
    pub active_machine: usize,
    /// PO2: the posts someone turned on (true) or off on this PC, by key; a
    /// post not here is as the program ships it. Kept as read, keys this
    /// version doesn't know too.
    pub posts: std::collections::BTreeMap<String, bool>,
    /// Per material of the app (mild steel, stainless, aluminium): the name
    /// and code written into machine programs.
    pub materials: Vec<(String, String)>,
    /// Other names each material goes by (comma-separated): grades, norms,
    /// shop names. A name that is an alias stands for its main material, as
    /// in the original (MA6).
    pub material_aliases: Vec<String>,
    /// Per material: its key in the machine file's material × thickness
    /// sections (a catalogue number such as 0010, or a plain name; empty = the
    /// material's name in programs). MTL2.
    pub material_refs: Vec<String>,
    /// A new install: this PC's own material list starts with the
    /// original's starter materials, not just the first three (MA29).
    /// Settings saved before it keep their three.
    pub starter_materials: bool,
    /// Appearance: "system" (follow Windows), "light" or "dark".
    pub theme: String,
    /// UX13: this PC's Light and Dark accent choices, independent of job files.
    pub accents: [Option<[u8; 3]>; 2],
    /// Ask before changing a part that has its own technology.
    pub warn_tech: bool,
    /// Concurrency management (CU1), kept on this PC only: warn when a job
    /// is in use by someone else (on in a new install: the rebuild's own
    /// default, spec #44), and allow opening it anyway (the original's
    /// default, on). With warn off this PC neither holds the jobs it opens
    /// nor checks anyone else's on opening.
    pub in_use_warn: bool,
    pub in_use_allow: bool,
    /// Show the original's commands that aren't built yet (greyed).
    pub show_unbuilt: bool,
    /// At start-up, load the active database's jobs into the Job Explorer
    /// when the connection can sign in by itself.
    pub auto_db: bool,
    /// Interface size, as Expert's "Ribbon font" (LANTEKIN.CNI A213):
    /// 0 system default, 1 normal, 2 large, 3 extra large.
    pub ui_size: u8,
    /// Mouse-wheel scroll speed, × egui's 40 px per wheel line.
    pub scroll_speed: f32,
    /// Sheet stock and remnant options.
    pub stock: crate::stock::StockSettings,
    /// Moving parts by hand, units, and the part gap and edge margin new jobs start with.
    pub nesting: NestPrefs,
    /// ERP / MES systems the app talks to (one per provider).
    pub integrations: Vec<crate::integrations::Integration>,
    /// Auto-refresh (the original's Z076, JX8, JX9): 0 = off, as on a fresh
    /// install; else the full reload's period in whole minutes, 1 to 1440.
    /// While on, a quick check every few seconds shows other PCs' saves
    /// (LB14). Kept on each PC.
    pub refresh_minutes: u32,
    /// Keep and the second place of this PC's own backups, when it isn't in
    /// a shop (BK6; a shop keeps its own in the shop file).
    pub backups: crate::backup::Settings,
    /// Smoothing drawings: on import, and the part screen's Smooth command
    /// (SM10, SM21).
    pub smooth: crate::engine::smooth::SmoothSettings,
    /// The smallest marking text an agent may make, capital height in mm
    /// (TX2): smaller letters burn shut on the laser. Kept on each PC.
    pub mark_text_min: f64,
}

/// TX2: the smallest marking text until the shop sets its own, and the
/// range a setting is kept in.
pub const MARK_TEXT_MIN_DEFAULT: f64 = 2.0;
pub fn mark_text_min_from(v: f64) -> f64 {
    if v.is_finite() { v.clamp(0.5, 50.0) } else { MARK_TEXT_MIN_DEFAULT }
}

/// Moving parts by hand on the sheet, and the units lengths are shown in
/// (Settings → Nesting; MECHANICS "Moving parts by hand", HM1–HM12).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct NestPrefs {
    /// Units for the part gap, edge margin and moves (the app keeps mm inside).
    pub units: crate::units::LenUnit,
    /// Part gap a new job starts with, mm.
    pub part_gap: f64,
    /// Edge margin (distance from the sheet edge) a new job starts with, mm.
    pub edge_margin: f64,
    /// The movement value: how far Alt+arrow moves the selected parts, mm (HM3, HM4).
    pub step: f64,
    /// Ctrl+9 turns clockwise: the original's "drag rotation direction" switched
    /// off, which negates its fixed-angle turn keys (HM5).
    pub keys_clockwise: bool,
    /// Snap dragged parts to one part gap from a neighbour or the margin (HM9).
    pub snap: bool,
    /// How near (screen pixels) a dragged part must come before it snaps.
    pub snap_px: f32,
    /// Show the part-gap halo around parts being moved (HM11).
    pub halo: bool,
    /// The rotation step, degrees: what the turn bar's buttons and Ctrl+Q /
    /// Ctrl+W turn by and what a turn by the handle snaps to; 0 = free (HM16).
    pub turn_step: f64,
    /// Show the turn bar under the selected parts (HM17).
    pub turn_bar: bool,
}

/// Rotation step the app starts with, degrees (HM16).
pub const TURN_STEP_DEFAULT: f64 = 15.0;
/// The largest rotation step, degrees.
pub const TURN_STEP_MAX: f64 = 180.0;

/// Movement value the app starts with, mm: the original's factory value (HM4).
pub const STEP_DEFAULT: f64 = 10.0;

impl Default for NestPrefs {
    fn default() -> Self {
        // The gap outline starts off, as in the original (HM11).
        NestPrefs { units: Default::default(), part_gap: 5.0, edge_margin: 5.0, step: STEP_DEFAULT, keys_clockwise: false, snap: true, snap_px: crate::ghost::SNAP_PX, halo: false, turn_step: TURN_STEP_DEFAULT, turn_bar: true }
    }
}

impl NestPrefs {
    /// Take the original's own values for moving parts from its LANTEKPR.CFG
    /// text: A222 movement value (mm), A074 turn direction (OFF = the
    /// fixed-angle keys turn clockwise), V025 gap outline.
    pub fn import_cfg(&mut self, cfg: &str) {
        let val = |k: &str| cfg.lines().find(|l| l.split_whitespace().next() == Some(k)).and_then(|l| l.split_whitespace().nth(1)).map(str::to_string);
        if let Some(v) = val("A222").and_then(|v| v.parse::<f64>().ok()).filter(|v| *v > 0.0 && *v <= 1000.0) {
            self.step = v;
        }
        if let Some(v) = val("A074") {
            self.keys_clockwise = v.eq_ignore_ascii_case("OFF");
        }
        if let Some(v) = val("V025") {
            self.halo = v.eq_ignore_ascii_case("ON");
        }
    }

    /// Values kept in their ranges (a hand-edited settings file).
    pub fn sane(mut self) -> Self {
        let d = NestPrefs::default();
        let fix = |v: f64, lo: f64, hi: f64, def: f64| if v.is_finite() && (lo..=hi).contains(&v) { v } else { def };
        self.part_gap = fix(self.part_gap, 0.0, 50.0, d.part_gap);
        self.edge_margin = fix(self.edge_margin, 0.0, 100.0, d.edge_margin);
        self.step = fix(self.step, 0.001, 1000.0, d.step);
        self.turn_step = fix(self.turn_step, 0.0, TURN_STEP_MAX, d.turn_step);
        self.snap_px = if self.snap_px.is_finite() && (2.0..=60.0).contains(&self.snap_px) { self.snap_px } else { d.snap_px };
        self
    }
}

/// The mouse-wheel scroll speed the app starts with (× 40 px per line).
pub const SCROLL_SPEED_DEFAULT: f32 = 2.0;

/// Interface sizes (LANTEKIN.CNI A213; LK4).
pub const UI_SIZES: [&str; 4] = ["System default", "Normal", "Large", "Extra large"];

/// A213 as Expert reads it: anything above 3 is 0 (system default).
pub fn ui_size_from(v: i64) -> u8 {
    if (0..=3).contains(&v) { v as u8 } else { 0 }
}

/// How much bigger each interface size draws the app.
pub fn ui_zoom(size: u8) -> f32 {
    match size {
        2 => UI_ZOOM_LARGE,
        3 => UI_ZOOM_XLARGE,
        _ => 1.0,
    }
}
pub const UI_ZOOM_LARGE: f32 = 1.15;
pub const UI_ZOOM_XLARGE: f32 = 1.3;

/// Expert's ribbon styles (LANTEKIN.CNI A212; each has its own theme file,
/// LK2). Only
/// "Office 2013 Gray Dark" is a dark style.
pub const LANTEK_STYLES: [(&str, bool); 5] = [
    ("Office 2013 Blue", false),
    ("Office 2013 Gray Dark", true),
    ("Office 2013 Gray Light", false),
    ("Office 2016 Blue", false),
    ("Office 2016 White", false),
];

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            lantek_dir: String::new(),
            export_dir: String::new(),
            library_dir: String::new(),
            setup_pending: false,
            setup_open: false,
            unreadable: None,
            examples: true,
            active_job: String::new(),
            recent_jobs: vec![],
            favorite_parts: vec![],
            import_dirs: vec![],
            import_preview: true,
            name_format: String::new(),
            ref_prefix: String::new(),
            ref_suffix: String::new(),
            connections: vec![],
            active_conn: 0,
            machines: vec![Machine::default()],
            active_machine: 0,
            posts: Default::default(),
            materials: crate::engine::material::default_pc_programs(),
            material_aliases: crate::engine::material::default_pc_other_names(),
            material_refs: crate::engine::material::default_pc_machine_refs(),
            starter_materials: false,
            theme: "system".into(),
            accents: [None; 2],
            warn_tech: true,
            in_use_warn: true,
            in_use_allow: true,
            show_unbuilt: false,
            auto_db: true,
            ui_size: 0,
            scroll_speed: SCROLL_SPEED_DEFAULT,
            stock: Default::default(),
            nesting: Default::default(),
            integrations: default_integrations(),
            refresh_minutes: 0,
            backups: Default::default(),
            smooth: Default::default(),
            mark_text_min: MARK_TEXT_MIN_DEFAULT,
        }
    }
}

/// One entry per known system, ready to fill in.
pub fn default_integrations() -> Vec<crate::integrations::Integration> {
    crate::integrations::Provider::ALL.into_iter().map(crate::integrations::Integration::new).collect()
}

/// Where a Lantek Expert install usually is on Windows.
pub const LANTEK_DEFAULT_DIR: &str = r"C:\Lantek\Expert";

/// The Lantek install folder to look in when none is set: `LANTEK_DIR` from
/// the environment, else the usual Windows folder (on other systems, a copy
/// of the install has to be pointed at with `LANTEK_DIR`).
pub fn lantek_default_dir() -> String {
    match std::env::var("LANTEK_DIR") {
        Ok(d) if !d.trim().is_empty() => d,
        _ => LANTEK_DEFAULT_DIR.to_string(),
    }
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n")
}

fn unesc(s: &str) -> String {
    let mut o = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => o.push('\n'),
                Some(x) => o.push(x),
                None => {}
            }
        } else {
            o.push(c);
        }
    }
    o
}

/// The settings file's name, in this PC's settings folder.
pub const FILE_NAME: &str = "settings.ini";

pub fn parse_accent(value: &str) -> Option<[u8; 3]> {
    let s = value.trim();
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

pub fn accent_hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

impl AppSettings {
    pub fn file() -> PathBuf {
        // Tests never touch this PC's own settings: what they save goes to a
        // folder of the test run's own.
        if cfg!(test) {
            return crate::testdir::run_dir().join("settings").join(FILE_NAME);
        }
        // %APPDATA% on Windows; $XDG_CONFIG_HOME or ~/.config elsewhere.
        let base = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("nestpro").join(FILE_NAME)
    }

    pub fn conn(&self) -> Option<&Connection> {
        self.connections.get(self.active_conn)
    }

    /// A system's settings (always present after load).
    pub fn integration(&self, p: crate::integrations::Provider) -> crate::integrations::Integration {
        self.integrations.iter().find(|i| i.provider == p).cloned().unwrap_or_else(|| crate::integrations::Integration::new(p))
    }

    pub fn integration_mut(&mut self, p: crate::integrations::Provider) -> &mut crate::integrations::Integration {
        if !self.integrations.iter().any(|i| i.provider == p) {
            self.integrations.push(crate::integrations::Integration::new(p));
        }
        self.integrations.iter_mut().find(|i| i.provider == p).expect("just added")
    }

    pub fn machine(&self) -> Machine {
        self.machines.get(self.active_machine).cloned().unwrap_or_default()
    }

    /// The settings as text (`[section]` + `key = value` lines).
    pub fn to_text(&self) -> String {
        let mut s = String::from("# nestpro settings\n[general]\n");
        s += &format!("lantek_dir = {}\nexport_dir = {}\nactive_conn = {}\nactive_machine = {}\n", esc(&self.lantek_dir), esc(&self.export_dir), self.active_conn, self.active_machine);
        s += &format!("library_dir = {}\nexamples = {}\nname_format = {}\n", esc(&self.library_dir), self.examples, esc(&self.name_format));
        if self.setup_open {
            s += "setup_open = true\n";
        }
        s += &format!("ref_prefix = {}\nref_suffix = {}\nactive_job = {}\n", esc(&self.ref_prefix), esc(&self.ref_suffix), esc(&self.active_job));
        for r in &self.favorite_parts { s += &format!("favorite_part = {}\n", esc(r)); }
        for r in &self.recent_jobs {
            s += &format!("recent_job = {}\n", esc(r));
        }
        for d in &self.import_dirs {
            s += &format!("import_dir = {}\n", esc(d));
        }
        s += &format!("import_preview = {}\n", self.import_preview);
        s += &format!("theme = {}\nwarn_tech = {}\nshow_unbuilt = {}\nauto_db = {}\n", self.theme, self.warn_tech, self.show_unbuilt, self.auto_db);
        for (key, color) in ["accent_light", "accent_dark"].into_iter().zip(self.accents) {
            if let Some(rgb) = color {
                s += &format!("{key} = {}\n", accent_hex(rgb));
            }
        }
        s += &format!("in_use_warn = {}\nin_use_allow = {}\n", self.in_use_warn, self.in_use_allow);
        s += &format!("ui_size = {}\nscroll_speed = {}\n", self.ui_size, self.scroll_speed);
        s += &format!("refresh_minutes = {}\n", self.refresh_minutes);
        for (id, on) in &self.posts {
            s += &format!("post = {} {}\n", esc(id), if *on { "on" } else { "off" });
        }
        s += &format!("mark_text_min = {}\n", self.mark_text_min);
        s += &format!("stock = {}\n", serde_json::to_string(&self.stock).unwrap_or_default());
        s += &format!("nesting = {}\n", serde_json::to_string(&self.nesting).unwrap_or_default());
        s += &format!("smooth = {}\n", serde_json::to_string(&self.smooth).unwrap_or_default());
        s += &format!("backups = {}\n", esc(&serde_json::to_string(&self.backups).unwrap_or_default()));
        crate::engine::material::write_pc(self, &mut s, |x| esc(x));
        for c in &self.connections {
            s += &format!(
                "[connection]\nname = {}\nserver = {}\ndatabase = {}\nwindows = {}\nuser = {}\npassword_enc = {}\n",
                esc(&c.name),
                esc(&c.server),
                esc(&c.database),
                c.windows,
                esc(&c.user),
                esc(&c.password_enc)
            );
        }
        for m in &self.machines {
            s += &format!(
                "[machine]\nname = {}\noutput = {}\npost_lib = {}\nblm_ps1 = {}\nblm_cf1 = {}\ngas_id = {}\ngas_name = {}\nkind = {}\n",
                esc(&m.name),
                esc(m.post_key()),
                esc(&m.post_lib),
                esc(&m.blm_ps1),
                esc(&m.blm_cf1),
                m.gas_id,
                esc(&m.gas_name),
                m.kind.key()
            );
            // Only a machine whose order was changed in Settings → Machines
            // writes it (CO16, CO17): an unchanged one saves as before.
            if !m.order.is_empty() {
                s += &format!("order = {}\n", serde_json::to_string(&m.order).unwrap_or_default());
            }
            // Likewise the shop's quality names and notes (CQ7).
            if !m.qualities.is_empty() {
                s += &format!("qualities = {}\n", esc(&m.qualities.to_line()));
            }
            if !m.sizes.is_empty() {
                s += &format!("sizes = {}\n", esc(&crate::qualities::sizes_to_line(&m.sizes)));
            }
            // EXP3: only a machine with its own programs folder writes one.
            if !m.programs_dir.is_empty() {
                s += &format!("programs_dir = {}\n", esc(&m.programs_dir));
            }
            // BV61: only a ByStar Fiber post with something set writes it.
            if !m.bystar.is_empty() {
                s += &format!("bystar = {}\n", esc(&serde_json::to_string(&m.bystar).unwrap_or_default()));
            }
            // BEV3: only a machine with a tilting head writes it.
            if m.head_tilt > 0.0 {
                s += &format!("head_tilt = {}\n", m.head_tilt);
            }
        }
        for i in &self.integrations {
            s += &format!(
                "[integration]\nprovider = {}\nenabled = {}\nbase_url = {}\ntoken_enc = {}\nunits = {}\ndrawing_units = {}\napprove = {}\nsoftware = {}\n",
                i.provider.key(),
                i.enabled,
                esc(&i.base_url),
                esc(&i.token_enc),
                i.units.key(),
                i.drawing_units.key(),
                i.approve,
                esc(&i.software)
            );
            s += &format!("work_orders = {}\n", i.work_orders.key());
            // id|name|machine (the id never holds a bar; the machine is last).
            for st in &i.stations {
                s += &format!("station = {}|{}|{}\n", esc(&st.id), esc(&st.name), esc(&st.machine));
            }
            for st in &i.equipment {
                s += &format!("equipment = {}|{}|{}\n", esc(&st.id), esc(&st.name), esc(&st.machine));
            }
            // length|width|material id (F47).
            for (m, w, h) in &i.sizes_used {
                s += &format!("size_used = {w}|{h}|{}\n", esc(m));
            }
        }
        s
    }

    pub fn parse(text: &str) -> Self {
        let mut st = AppSettings { machines: vec![], integrations: vec![], ..Default::default() };
        let mut sec = String::new();
        // An [integration] for a provider this build doesn't know is skipped.
        let mut skip_integration = false;
        for line in text.lines() {
            let l = line.trim();
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            if l.starts_with('[') && l.ends_with(']') {
                sec = l[1..l.len() - 1].to_string();
                match sec.as_str() {
                    "connection" => st.connections.push(Connection::default()),
                    "machine" => st.machines.push(Machine::default()),
                    "integration" => skip_integration = true,
                    _ => {}
                }
                continue;
            }
            let Some((k, v)) = l.split_once('=') else { continue };
            // The stock, nesting and smooth lines are plain JSON, written
            // without escaping: read as written (LIB-1).
            let raw = v.trim();
            let (k, v) = (k.trim(), unesc(raw));
            match sec.as_str() {
                "general" => match k {
                    "lantek_dir" => st.lantek_dir = v,
                    "export_dir" => st.export_dir = v,
                    "library_dir" => st.library_dir = v,
                    "examples" => st.examples = v != "false",
                    "setup_open" => st.setup_open = v == "true",
                    "name_format" => st.name_format = v,
                    "ref_prefix" => st.ref_prefix = v,
                    "ref_suffix" => st.ref_suffix = v,
                    "active_job" => st.active_job = v,
                    "favorite_part" => st.favorite_parts.push(v),
                    "recent_job" => st.recent_jobs.push(v),
                    "import_dir" => st.import_dirs.push(v),
                    "import_preview" => st.import_preview = v != "false",
                    "active_conn" => st.active_conn = v.parse().unwrap_or(0),
                    "active_machine" => st.active_machine = v.parse().unwrap_or(0),
                    "theme" => st.theme = if ["light", "dark", "system"].contains(&v.as_str()) { v } else { "system".into() },
                    "accent_light" => st.accents[0] = parse_accent(&v),
                    "accent_dark" => st.accents[1] = parse_accent(&v),
                    "warn_tech" => st.warn_tech = v != "false",
                    "in_use_warn" => st.in_use_warn = v != "false",
                    "in_use_allow" => st.in_use_allow = v != "false",
                    "show_unbuilt" => st.show_unbuilt = v == "true",
                    "auto_db" => st.auto_db = v != "false",
                    "ui_size" => st.ui_size = ui_size_from(v.parse().unwrap_or(0)),
                    "stock" => st.stock = serde_json::from_str(raw).unwrap_or_default(),
                    "backups" => st.backups = serde_json::from_str(&v).unwrap_or_default(),
                    "nesting" => st.nesting = serde_json::from_str::<NestPrefs>(raw).unwrap_or_default().sane(),
                    "smooth" => st.smooth = serde_json::from_str::<crate::engine::smooth::SmoothSettings>(raw).unwrap_or_default().sane(),
                    // PO2: `post = <key> on|off`.
                    "post" => {
                        if let Some((id, state)) = v.trim().rsplit_once(' ') {
                            st.posts.insert(id.trim().to_string(), state.trim() == "on");
                        }
                    }
                    "refresh_minutes" => st.refresh_minutes = crate::engine::refresh::period(v.parse::<i64>().unwrap_or(0)),
                    "mark_text_min" => st.mark_text_min = mark_text_min_from(v.parse::<f64>().unwrap_or(f64::NAN)),
                    "scroll_speed" => st.scroll_speed = v.parse::<f32>().ok().filter(|x| (0.5..=6.0).contains(x)).unwrap_or(SCROLL_SPEED_DEFAULT),
                    _ if k.starts_with("material") => {
                        crate::engine::material::read_pc(&mut st, k, v);
                    }
                    _ => {}
                },
                "connection" => {
                    if let Some(c) = st.connections.last_mut() {
                        match k {
                            "name" => c.name = v,
                            "server" => c.server = v,
                            "database" => c.database = v,
                            "windows" => c.windows = v == "true",
                            "user" => c.user = v,
                            "password_enc" => c.password_enc = v,
                            _ => {}
                        }
                    }
                }
                "integration" => {
                    use crate::integrations::{Integration, Provider, Units};
                    if k == "provider" {
                        skip_integration = true;
                        if let Some(p) = Provider::from_key(&v) {
                            if !st.integrations.iter().any(|i| i.provider == p) {
                                st.integrations.push(Integration::new(p));
                                skip_integration = false;
                            }
                        }
                        continue;
                    }
                    if skip_integration {
                        continue;
                    }
                    if let Some(i) = st.integrations.last_mut() {
                        match k {
                            "enabled" => i.enabled = v != "false",
                            "base_url" => i.base_url = v,
                            "token_enc" => i.token_enc = v,
                            "units" => i.units = Units::from_key(&v),
                            "drawing_units" => i.drawing_units = Units::from_key(&v),
                            "approve" => i.approve = v == "true",
                            "software" => i.software = v,
                            "work_orders" => i.work_orders = crate::integrations::WorkOrders::from_key(&v),
                            "station" | "equipment" => {
                                if let Some((id, rest)) = v.split_once('|') {
                                    if let Some((name, machine)) = rest.rsplit_once('|') {
                                        let st = crate::integrations::Station { id: id.into(), name: name.into(), machine: machine.into() };
                                        if !st.id.is_empty() && !st.machine.is_empty() {
                                            if k == "station" { i.stations.push(st) } else { i.equipment.push(st) }
                                        }
                                    }
                                }
                            }
                            "size_used" => {
                                let mut f = v.splitn(3, '|');
                                if let (Some(Ok(w)), Some(Ok(h)), Some(m)) = (f.next().map(str::parse::<f64>), f.next().map(str::parse::<f64>), f.next()) {
                                    i.sizes_used.push((m.to_string(), w, h));
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "machine" => {
                    if let Some(m) = st.machines.last_mut() {
                        match k {
                            // Settings saved before machines said what they do: guessed
                            // from the name (MK2); a `kind` line after it wins.
                            "name" => {
                                m.kind = crate::machine::MachineKind::guess_from_name(&v);
                                m.name = v;
                            }
                            "output" => {
                                m.output = Output::from_key(&v);
                                // PO5: a post this version doesn't have is kept as saved.
                                m.unknown_post = if v.trim().is_empty() || crate::engine::posts::find(&v).is_some() { String::new() } else { v.trim().to_string() };
                            }
                            "post_lib" => m.post_lib = v,
                            "blm_ps1" => m.blm_ps1 = v,
                            "blm_cf1" => m.blm_cf1 = v,
                            "gas_id" => m.gas_id = v.parse().unwrap_or(1),
                            "gas_name" => m.gas_name = v,
                            "kind" => m.kind = crate::machine::MachineKind::from_key(&v).unwrap_or_default(),
                            // Each value on its own: one that can't be read or
                            // taken is left out, the others kept (CO16).
                            "order" => m.order = crate::ct1::OrderChanges::read(&v),
                            "qualities" => m.qualities = crate::qualities::ShopQualities::read(&v),
                            "sizes" => m.sizes = crate::qualities::sizes_read(&v),
                            "programs_dir" => m.programs_dir = v,
                            "bystar" => m.bystar = serde_json::from_str(&v).unwrap_or_default(),
                            "head_tilt" => m.head_tilt = v.parse::<f64>().ok().filter(|t| t.is_finite()).unwrap_or(0.0).clamp(0.0, crate::engine::bevel::HEAD_LEAN),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        if st.machines.is_empty() {
            st.machines.push(Machine::default());
        }
        for p in crate::integrations::Provider::ALL {
            st.integration_mut(p);
        }
        st.active_conn = st.active_conn.min(st.connections.len().saturating_sub(1));
        st.active_machine = st.active_machine.min(st.machines.len() - 1);
        st
    }

    /// Saved settings, or — the first time — an import of a Lantek install
    /// if there is one, else empty defaults.
    pub fn load() -> Self {
        // A test starts from the defaults: never from what another test
        // saved, nor from a Lantek install on the PC running it.
        if cfg!(test) {
            return AppSettings::default();
        }
        match Self::read_from(&Self::file()) {
            Some(s) => {
                if let Some(why) = &s.unreadable {
                    eprintln!("{why}");
                }
                s
            }
            None => {
                let mut s = Self::load_from(&Self::file());
                let dir = lantek_default_dir();
                if Path::new(&dir).join("LANTEKIN.CNI").exists() {
                    s.import_lantek(&dir);
                }
                s
            }
        }
    }

    /// The settings saved in `f`; with none there, a new install's: its
    /// material list starts with the starter materials (MA29).
    pub fn load_from(f: &Path) -> Self {
        Self::read_from(f).unwrap_or_else(|| AppSettings { starter_materials: true, ..AppSettings::default() })
    }

    /// The settings saved in `f`, None when there are none. Bytes that
    /// aren't UTF-8 are read as far as they can be; a file there that can't
    /// be read at all gives defaults. Either way they are marked
    /// `unreadable`, which never saves over the file (LIB-2).
    pub fn read_from(f: &Path) -> Option<Self> {
        match std::fs::read(f) {
            Ok(b) => Some(match String::from_utf8(b) {
                Ok(t) => Self::parse(&t),
                // A save would write the letters it couldn't read as '?' for good.
                Err(e) => AppSettings {
                    unreadable: Some(format!("This PC's settings ({}) have letters that aren't UTF-8 (saved by another editor?). They are used as read, but nothing is saved over the file, so changes made now are lost at the next start; close the program, save the file as UTF-8, and start it again.", f.display())),
                    ..Self::parse(&String::from_utf8_lossy(e.as_bytes()))
                },
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => Some(AppSettings {
                unreadable: Some(format!("This PC's settings ({}) couldn't be read ({e}). The program is running on its defaults and saves nothing over them; close it, make sure the file can be opened, and start it again.", f.display())),
                ..AppSettings::default()
            }),
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_unless_pending(&Self::file())
    }

    /// SH9: save in `f`, unless the first-run screen hasn't been answered
    /// yet: then nothing is written.
    pub fn save_unless_pending(&self, f: &Path) -> std::io::Result<()> {
        if self.setup_pending {
            return Ok(());
        }
        self.save_to(f)
    }

    /// Save the settings in `f`.
    pub fn save_to(&self, f: &Path) -> std::io::Result<()> {
        if let Some(why) = &self.unreadable {
            return Err(std::io::Error::other(why.clone()));
        }
        if let Some(d) = f.parent() {
            std::fs::create_dir_all(d)?;
        }
        // Write next to it, then rename, so a crash or a full disk never
        // leaves half a settings file (machines, posts and materials lost).
        let tmp = f.with_extension("tmp");
        std::fs::write(&tmp, self.to_text())?;
        std::fs::rename(&tmp, f)
    }

    /// Add Lantek Expert's database connection and machines from an install
    /// folder (LANTEKIN.CNI, DBConnect.lst, LANTEKPR.CFG, MchFiles). Returns
    /// what was added.
    pub fn import_lantek(&mut self, dir: &str) -> String {
        let p = Path::new(dir);
        let Some(db) = crate::dbconn::read(p) else {
            return format!("No Lantek Expert settings (LANTEKIN.CNI) in {dir}.");
        };
        self.lantek_dir = dir.to_string();
        let name = format!("Lantek — {}", if db.database.is_empty() { "database" } else { &db.database });
        let conn = Connection { name: name.clone(), server: db.server.clone(), database: db.database.clone(), windows: db.user.is_empty(), user: db.user.clone(), password_enc: String::new() };
        match self.connections.iter().position(|c| c.server == conn.server && c.database == conn.database) {
            Some(k) => self.active_conn = k,
            None => {
                self.connections.push(conn);
                self.active_conn = self.connections.len() - 1;
            }
        }
        let mch = p.join("MchFiles");
        let file_if = |f: &Path| if f.exists() { f.display().to_string() } else { String::new() };
        let cff = file_if(&p.join(crate::post::EXPERT_CFF));
        let mut added = 0;
        for m in &db.machines {
            if self.machines.iter().any(|x| &x.name == m) {
                continue;
            }
            let u = m.to_uppercase();
            let blm = u.contains("LC5") || u.contains("BLM");
            self.machines.push(Machine {
                name: m.clone(),
                output: if blm { Output::BlmSiemens } else { Output::Iso },
                post_lib: cff.clone(),
                blm_ps1: if blm { file_if(&mch.join("PstAdi06.PS1")) } else { String::new() },
                blm_cf1: if blm { file_if(&mch.join("PstAdi06.CF1")) } else { String::new() },
                kind: crate::machine::MachineKind::guess_from_name(m),
                ..Default::default()
            });
            added += 1;
        }
        // Drop the untouched starter profile once real machines exist.
        if added > 0 && self.machines.len() > added && self.machines[0] == Machine::default() {
            self.machines.remove(0);
        }
        if let Some(k) = self.machines.iter().position(|x| x.name == db.active_machine) {
            self.active_machine = k;
        }
        // Look: A212 ribbon style (dark only for Office 2013 Gray Dark) and
        // A213 ribbon font size.
        if let Ok(b) = std::fs::read(p.join("LANTEKIN.CNI")) {
            let cni: String = b.iter().map(|&c| c as char).collect();
            let val = |k: &str| cni.lines().find(|l| l.split_whitespace().next() == Some(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<i64>().ok());
            if let Some(st) = val("A212").and_then(|v| LANTEK_STYLES.get(v as usize)) {
                self.theme = if st.1 { "dark" } else { "light" }.into();
            }
            if let Some(f) = val("A213") {
                self.ui_size = ui_size_from(f);
            }
            // Z076: the Job Explorer's auto-refresh, minutes (0 = off; JX8, JX9).
            if let Some(m) = val("Z076") {
                self.refresh_minutes = crate::engine::refresh::period(m);
            }
        }
        // Moving parts by hand (LANTEKPR.CFG): the movement value, the turn
        // direction of the fixed-angle keys and the gap outline (HM4, HM5, HM11).
        let mut moves = String::new();
        if let Ok(b) = std::fs::read(p.join("LANTEKPR.CFG")) {
            self.nesting.import_cfg(&b.iter().map(|&c| c as char).collect::<String>());
            moves = format!(" Moving parts: step {}.", self.nesting.units.show_long(self.nesting.step));
        }
        // Smoothing (SM10, SM21): the DXF reading settings and the drawing
        // settings' Fitting values.
        let latin = |f: &str| std::fs::read(p.join(f)).map(|b| b.iter().map(|&c| c as char).collect::<String>()).unwrap_or_default();
        self.smooth.import_cfg(&latin("DXFASYSW.CFG"), &latin("LANTEKPR.CFG"));
        format!("Imported {name} and {added} machine(s) from {dir}.{moves}")
    }
}

/// Encrypt a password for this Windows account (DPAPI, through PowerShell's
/// ConvertFrom-SecureString); only this user on this PC can read it back.
pub fn protect(password: &str) -> Result<String, String> {
    if !cfg!(windows) {
        return Err("remembering passwords needs Windows (DPAPI)".into());
    }
    let script = "$ProgressPreference='SilentlyContinue'; $s = ConvertTo-SecureString $env:NESTPRO_PW -AsPlainText -Force; [Console]::Out.Write(($s | ConvertFrom-SecureString))";
    let (ok, s) = powershell(script, "NESTPRO_PW", password)?;
    if ok && !s.is_empty() && s.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(s)
    } else {
        Err("couldn't encrypt the password".into())
    }
}

/// Read back a secret saved with [`protect`] (Windows only, same user and PC).
/// Each one is read once per run and kept in memory, so searching or
/// refreshing ERP work doesn't start PowerShell again every time.
pub fn unprotect(enc: &str) -> Result<String, String> {
    if !cfg!(windows) {
        return Err("reading a remembered token needs Windows (DPAPI) — set it for this session or in the environment instead".into());
    }
    if !enc.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("the remembered token is damaged — enter it again".into());
    }
    read_once(enc, |enc| {
        let script = "$ProgressPreference='SilentlyContinue'; $ss = ConvertTo-SecureString $env:NESTPRO_PWENC; [Console]::Out.Write([Runtime.InteropServices.Marshal]::PtrToStringBSTR([Runtime.InteropServices.Marshal]::SecureStringToBSTR($ss)))";
        let (ok, s) = powershell(script, "NESTPRO_PWENC", enc)?;
        if ok && !s.is_empty() {
            Ok(s)
        } else {
            Err("couldn't read the remembered token (saved by another Windows user or PC?) — enter it again".into())
        }
    })
}

/// Run PowerShell `script` (hidden, no profile, nothing on its input) with
/// `val` in the environment variable `var`: whether it succeeded, and what
/// it wrote, trimmed.
fn powershell(script: &str, var: &str, val: &str) -> Result<(bool, String), String> {
    let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let out = crate::dbquery::no_window(&mut std::process::Command::new("powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &crate::mcp::base64(&utf16)])
        .env(var, val)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    Ok((out.status.success(), String::from_utf8_lossy(&out.stdout).trim().to_string()))
}

/// `read` a remembered secret the first time it is asked for; after that,
/// the copy kept in memory. A failed read is tried again next time.
fn read_once(enc: &str, read: impl FnOnce(&str) -> Result<String, String>) -> Result<String, String> {
    static READ: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());
    if let Some((_, s)) = READ.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(e, _)| e == enc) {
        return Ok(s.clone());
    }
    let s = read(enc)?;
    READ.lock().unwrap_or_else(|e| e.into_inner()).push((enc.to_string(), s.clone()));
    Ok(s)
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn accent_settings_accept_six_digits_and_ignore_corrupt_or_missing_entries() {
        for invalid in ["", "FFF", "##FFEEDD", "gghhii", "1234567", "#é0000", "-12345"] {
            assert_eq!(parse_accent(invalid), None);
        }
        assert_eq!(parse_accent(" #0e0e0E "), Some([14, 14, 14]));
        assert_eq!(AppSettings::parse("[general]\ntheme = dark").accents, [None; 2]);
        let cfg = AppSettings::parse("[general]\naccent_light = invalid\naccent_dark = 03ee0A");
        assert_eq!(cfg.accents, [None, Some([3, 238, 10])]);
        assert_eq!(AppSettings::parse(&cfg.to_text()).accents, cfg.accents);
    }

    /// PO2, PO5: the posts turned on or off, and a machine's post this
    /// version doesn't have, are saved as they were read.
    #[test]
    fn post_choices_and_a_post_this_version_lacks_are_kept() {
        let text = "[general]\npost = omax off\npost = newjet on\n[machine]\nname = Demo fiber\noutput = newjet\n[machine]\nname = Demo laser\noutput = iso\n";
        let s = AppSettings::parse(text);
        assert_eq!(s.posts.get("omax"), Some(&false));
        assert_eq!(s.posts.get("newjet"), Some(&true));
        assert_eq!((s.machines[0].unknown_post.as_str(), s.machines[0].post_key()), ("newjet", "newjet"));
        assert!(s.machines[0].post_name().contains("not in this version"));
        assert_eq!((s.machines[1].unknown_post.as_str(), s.machines[1].post_key()), ("", "iso"));
        let again = AppSettings::parse(&s.to_text());
        assert_eq!(again, s);
        assert!(s.to_text().contains("output = newjet\n"), "{}", s.to_text());
        // Settings saved before posts: nothing chosen, every machine on a post it has.
        let old = AppSettings::parse("[machine]\nname = Demo LC5\noutput = blm\n[machine]\nname = Demo\noutput = \n");
        assert!(old.posts.is_empty() && old.machines.iter().all(|m| m.unknown_post.is_empty()));
    }

    /// A remembered token is decrypted once per run, not on every ERP
    /// search or refresh (each read starts PowerShell); a failed read is
    /// tried again.
    #[test]
    fn remembered_secret_is_read_once() {
        let calls = std::cell::Cell::new(0);
        let read = |_: &str| {
            calls.set(calls.get() + 1);
            Ok("DEMO-token".to_string())
        };
        assert_eq!(read_once("demo01", read).unwrap(), "DEMO-token");
        assert_eq!(read_once("demo01", read).unwrap(), "DEMO-token");
        assert_eq!(calls.get(), 1);
        let fails = |_: &str| -> Result<String, String> {
            calls.set(calls.get() + 1);
            Err("no".into())
        };
        assert!(read_once("demo02", fails).is_err());
        assert_eq!(read_once("demo02", read).unwrap(), "DEMO-token");
        assert_eq!(calls.get(), 3);
    }

    /// LIB-2: a settings file that is there but can't be read is never taken
    /// for a new install: bytes that aren't UTF-8 are read as far as they
    /// can be, and any other read error stops every save over the file
    /// (the window's saves and `setup join`).
    #[test]
    fn a_settings_file_that_cant_be_read_is_never_overwritten() {
        let d = crate::testdir::TestDir::made("settings_unreadable");
        let f = d.join(FILE_NAME);
        let mut text = b"[general]\nexport_dir = C:\\\\Programmes\\\\D".to_vec();
        text.push(0xE9); // é saved by an ANSI editor
        text.extend_from_slice(b"coupe\nstock = {\"remnants_on_save\":true,\"min_remnant_m2\":0.5}\n");
        std::fs::write(&f, &text).unwrap();
        let s = AppSettings::read_from(&f).expect("read as far as it can be");
        assert!(s.stock.remnants_on_save);
        assert_eq!(s.stock.min_remnant_m2, 0.5);
        assert!(s.export_dir.starts_with("C:\\Programmes\\D"));
        // Used as read, but a save would turn the é into '?' for good:
        // nothing is saved over the file, and nobody is told it's defaults.
        let why = s.unreadable.clone().expect("the file is kept from saves");
        assert!(why.contains("UTF-8") && !why.contains("defaults"), "{why}");
        assert!(s.save().is_err() && s.save_to(&f).is_err());
        let r = crate::engine::shop::use_library_folder(&d, &AppSettings::default(), &d.join("Library"));
        assert!(r.is_err(), "{r:?}");
        assert_eq!(std::fs::read(&f).unwrap(), text, "the file was left as it was");
        // Not there: a new install, as before.
        assert!(AppSettings::read_from(&d.join("none.ini")).is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o000)).unwrap();
            // Run as root, the file still reads: nothing to show then.
            if std::fs::read(&f).is_err() {
                let s = AppSettings::load_from(&f);
                let why = s.unreadable.clone().expect("said it couldn't be read");
                assert!(why.contains("couldn't be read"), "{why}");
                assert!(s.save().is_err() && s.save_to(&f).is_err());
                let lib = d.join("Library");
                let r = crate::engine::shop::use_library_folder(&d, &AppSettings::default(), &lib);
                assert!(r.is_err(), "{r:?}");
                std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
                assert_eq!(std::fs::read(&f).unwrap(), text, "the file was left as it was");
            }
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
    }

    /// LIB-1: a `"` or `\` in the stock settings' free text (remnant mark,
    /// reference formats) survives a save and a start; a line saved by an
    /// earlier version (the same plain JSON) reads the same.
    #[test]
    fn stock_text_with_quotes_and_backslashes_survives_a_restart() {
        let mut s = AppSettings::default();
        s.stock.remnants_on_save = true;
        s.stock.min_remnant_m2 = 0.5;
        s.stock.mark.text = "#301\" x #302\"".into();
        s.stock.remnant_ref_format = "C:\\new".into();
        let back = AppSettings::parse(&s.to_text());
        assert_eq!(back.stock.mark.text, "#301\" x #302\"");
        assert_eq!(back.stock.remnant_ref_format, "C:\\new");
        assert!(back.stock.remnants_on_save);
        assert_eq!(back.stock.min_remnant_m2, 0.5);
        // An earlier version wrote the JSON as it is, as now.
        let line = format!("stock = {}\n", serde_json::to_string(&s.stock).unwrap());
        assert!(s.to_text().contains(&line));
        let back = AppSettings::parse(&format!("[general]\n{line}"));
        assert_eq!(back.stock.mark.text, "#301\" x #302\"");
        assert_eq!(back.stock.remnant_ref_format, "C:\\new");
        assert_eq!(back.stock.min_remnant_m2, 0.5);
        // A backslash alone ("C:\\new" in the JSON) is never read as a new line.
        let mut t = AppSettings::default();
        t.stock.remnant_ref_format = "C:\\new".into();
        let back = AppSettings::parse(&format!("[general]\nstock = {}\n", serde_json::to_string(&t.stock).unwrap()));
        assert_eq!(back.stock.remnant_ref_format, "C:\\new");
        let plain = AppSettings::parse("[general]\nstock = {\"remnants_on_save\":true,\"min_remnant_m2\":0.5}\n");
        assert!(plain.stock.remnants_on_save);
        assert_eq!(plain.stock.min_remnant_m2, 0.5);
    }

    #[test]
    fn material_names_and_aliases_give_the_main_material() {
        // MA6: an alias gives its
        // main material; an unknown name gives none.
        assert_eq!(crate::engine::material::find("Mild steel"), Some(0));
        assert_eq!(crate::engine::material::find("s355"), Some(0));
        assert_eq!(crate::engine::material::find(" AISI316 "), Some(1));
        assert_eq!(crate::engine::material::find("0100"), Some(1), "the program code");
        assert_eq!(crate::engine::material::find("STAINLESS"), Some(1), "the name in programs");
        assert_eq!(crate::engine::material::find("5754"), Some(2));
        assert_eq!(crate::engine::material::find("Copper"), None);
        assert_eq!(crate::engine::material::find(""), None);
    }

    #[test]
    fn moving_part_values_come_from_the_originals_cfg() {
        // HM4, HM5, HM11: a factory file and a shop that works in inches.
        let mut n = NestPrefs::default();
        assert_eq!((n.step, n.keys_clockwise, n.halo), (10.0, false, false));
        n.import_cfg("A074 OFF                   ; x\r\nA222 1.270000              ; y\r\nV025 ON ; z\r\n");
        assert_eq!((n.step, n.keys_clockwise, n.halo), (1.27, true, true));
        n.import_cfg("A222 0.0 ; ignored\nA074 ON\n");
        assert_eq!((n.step, n.keys_clockwise), (1.27, false));
    }

    /// JX8, JX9: importing a Lantek install takes its auto-refresh period
    /// (Z076, whole minutes, 0 = off), kept in 1–1440.
    #[test]
    fn importing_a_lantek_install_takes_its_auto_refresh_period() {
        let dir = crate::testdir::TestDir::made("z076");
        for (line, want) in [("Z076 5                     ; auto-refresh", 5), ("Z076 0 ; off", 0), ("Z076 9000", 1440)] {
            std::fs::write(dir.join("LANTEKIN.CNI"), format!("R001 \"srv\\SQL\" ; server\r\nR002 \"DEMO\" ; db\r\n{line}\r\n")).unwrap();
            let mut s = AppSettings { refresh_minutes: 7, ..Default::default() };
            s.import_lantek(&dir.display().to_string());
            assert_eq!(s.refresh_minutes, want, "{line}");
        }
    }

    /// Tests start from the defaults even on a PC with a Lantek install:
    /// `load` never imports one there. Checked in a process of its own, so
    /// LANTEK_DIR is set for it alone.
    #[test]
    fn tests_start_from_the_defaults_even_with_a_lantek_install() {
        if std::env::var_os("NESTPRO_LOAD_CHILD").is_some() {
            assert_eq!(AppSettings::load().to_text(), AppSettings::default().to_text(), "the Lantek install in LANTEK_DIR was imported");
            return;
        }
        let dir = crate::testdir::TestDir::made("load_install");
        std::fs::write(dir.join("LANTEKIN.CNI"), "R001 \"srv\\SQL\" ; server\r\nR002 \"DEMO\" ; db\r\nZ076 5 ; auto-refresh\r\n").unwrap();
        // Imported on purpose, the install does change the settings.
        let mut imported = AppSettings::default();
        imported.import_lantek(&dir.display().to_string());
        assert_ne!(imported.to_text(), AppSettings::default().to_text());
        let name = "settings::settings_tests::tests_start_from_the_defaults_even_with_a_lantek_install";
        let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", name, "--test-threads=1"]).env("LANTEK_DIR", dir.as_os_str()).env("NESTPRO_LOAD_CHILD", "1").output().unwrap();
        let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success() && said.contains("1 passed"), "{said}");
    }

    #[test]
    fn a_machines_gas_is_picked_from_the_list_and_an_odd_saved_pair_stays_as_saved() {
        use crate::gas::Gas;
        // GS17: settings saved before the gas was a pick: 2 named Oxygen and 5
        // named Water aren't pairs the LC5 list writes (3 Oxygen, 5 H2O).
        let text = "[machine]\nname = LC5\noutput = blm\ngas_id = 2\ngas_name = Oxygen\nkind = laser\n[machine]\nname = Waterjet\noutput = blm\ngas_id = 5\ngas_name = Water\nkind = laser\n";
        let s = AppSettings::parse(text);
        let lc5 = s.machines.iter().find(|m| m.name == "LC5").unwrap();
        assert_eq!((lc5.gas_id, lc5.gas_name.as_str(), lc5.gas()), (2, "Oxygen", None));
        let note = lc5.gas_mismatch().unwrap();
        assert!(note.contains("gas 2 named \"Oxygen\"") && note.contains("1 Nitrogen, 2 Air, 3 Oxygen, 4 Argon, 5 H2O") && note.contains("until you pick a gas"), "{note}");
        let water = s.machines.iter().find(|m| m.name == "Waterjet").unwrap();
        assert_eq!((water.gas(), water.gas_mismatch().is_some()), (None, true));
        // Read and written back, they stay exactly as saved.
        assert!(s.to_text().contains("gas_id = 2\ngas_name = Oxygen\n") && s.to_text().contains("gas_id = 5\ngas_name = Water\n"), "{}", s.to_text());
        assert_eq!(AppSettings::parse(&s.to_text()), s);
        // Picking writes the number and the name programs write.
        let mut m = lc5.clone();
        assert!(m.pick_gas(Gas::Oxygen));
        assert_eq!((m.gas_id, m.gas_name.as_str(), m.gas(), m.gas_mismatch()), (3, "Oxygen", Some(Gas::Oxygen), None));
        assert!(!m.pick_gas(Gas::Oxygen), "picking the gas it has is no change");
        assert!(m.pick_gas(Gas::Water));
        assert_eq!((m.gas_id, m.gas_name.as_str(), m.gas()), (5, "H2O", Some(Gas::Water)));
        // The built-in machine is on the list: nitrogen.
        assert_eq!((Machine::default().gas(), Machine::default().gas_mismatch()), (Some(Gas::Nitrogen), None));
    }

    /// SH9: settings kept while the first-run screen is unanswered are
    /// never written; once it is answered they are.
    #[test]
    fn settings_are_not_saved_until_the_first_run_screen_is_answered() {
        let d = crate::testdir::TestDir::new("setup_pending");
        let f = d.join("nestpro").join(FILE_NAME);
        let mut s = AppSettings { setup_pending: true, recent_jobs: vec!["DEMO-001.snjob".into()], ..AppSettings::default() };
        s.save_unless_pending(&f).unwrap();
        assert!(!f.exists() && !d.exists(), "settings were saved before the first-run screen was answered");
        s.setup_pending = false;
        s.save_unless_pending(&f).unwrap();
        let back = AppSettings::read_from(&f).unwrap();
        assert!(!back.setup_pending && back.recent_jobs == ["DEMO-001.snjob"]);
    }

    #[test]
    fn settings_round_trip_through_text() {
        let s = AppSettings {
            lantek_dir: r"D:\Lantek\Expert".into(),
            export_dir: r"\\server\cnc\out".into(),
            library_dir: r"\\server\shop\library".into(),
            setup_pending: false,
            setup_open: true,
            unreadable: None,
            examples: false,
            name_format: "[Reference]_[Quantity]_*".into(),
            ref_prefix: "J88-".into(),
            active_job: "12".into(),
            favorite_parts: vec!["DEMO-PLATE".into()],
            recent_jobs: vec![r"C:\Jobs\DEMO-001.snjob".into(), r"\\server\jobs\Acme.snjob".into()],
            import_dirs: vec![r"\\server\dxf\Acme".into(), r"C:\Lantek\Expert\Samples\DXF".into()],
            import_preview: false,
            ref_suffix: String::new(),
            connections: vec![
                Connection { name: "Shop".into(), server: r"srv\SQL".into(), database: "SHOP".into(), windows: false, user: "lantek".into(), password_enc: "01000000d08c".into() },
                Connection { name: "Test = 2".into(), ..Default::default() },
            ],
            active_conn: 1,
            machines: vec![Machine { name: "LC5".into(), output: Output::BlmSiemens, blm_ps1: r"C:\x\PstAdi06.PS1".into(), gas_id: 2, gas_name: "Oxygen".into(), ..Default::default() }, Machine { name: "Plasma table".into(), kind: crate::machine::MachineKind::Plasma, ..Default::default() }],
            active_machine: 0,
            posts: [("omax".to_string(), false), ("newjet".to_string(), true)].into_iter().collect(),
            materials: vec![("S235".into(), "0010".into()), ("304".into(), "0100".into()), ("5052".into(), "0200".into())],
            material_aliases: vec!["A36, S275".into(), String::new(), "AL".into()],
            material_refs: vec!["10".into(), "AISI304".into(), String::new()],
            starter_materials: true,
            mark_text_min: 1.5,
            theme: "dark".into(),
            accents: [Some([18, 102, 201]), Some([255, 151, 25])],
            warn_tech: false,
            in_use_warn: false,
            in_use_allow: false,
            show_unbuilt: true,
            auto_db: false,
            ui_size: 2,
            scroll_speed: 3.0,
            refresh_minutes: 15,
            backups: crate::backup::Settings { keep_days: 14, second_place: r"\\nas\Backups".into() },
            smooth: crate::engine::smooth::SmoothSettings { on_import: true, import: crate::engine::smooth::Smooth { tol: 0.08, max_r: 9000.0, min_lines: 4 }, command: crate::engine::smooth::Smooth { tol: 1.5, max_r: 20000.0, min_lines: 10 } },
            stock: crate::stock::StockSettings { order: crate::stock::Order::ByPriority, min_efficiency: 0.6, ..Default::default() },
            nesting: NestPrefs { units: crate::units::LenUnit::Inch, part_gap: 6.35, edge_margin: 6.35, step: 25.4 / 16.0, keys_clockwise: true, snap: false, snap_px: 20.0, halo: true, turn_step: 7.5, turn_bar: false },
            integrations: vec![crate::integrations::Integration {
                provider: crate::integrations::Provider::Fulcrum,
                enabled: false,
                base_url: "https://api.example.com".into(),
                token_enc: "01000000d08c".into(),
                units: crate::integrations::Units::Millimeter,
                drawing_units: crate::integrations::Units::Inch,
                approve: true,
                software: "lantek".into(),
                work_orders: crate::integrations::WorkOrders::App,
                stations: vec![crate::integrations::Station { id: "op1".into(), name: "Laser | fiber".into(), machine: "Fiber 1".into() }],
                equipment: vec![crate::integrations::Station { id: "eq1".into(), name: "FL 6kW".into(), machine: "Fiber 2".into() }],
                sizes_used: vec![("SS | 304".into(), 3048.0, 1524.0)],
            }],
        };
        assert_eq!(AppSettings::parse(&s.to_text()), s);
        // MK2: settings saved before machines said what they do guess it from the name.
        let old = AppSettings::parse("[machine]\nname = Plasma 2\noutput = iso\n");
        assert_eq!(old.machines.iter().find(|m| m.name == "Plasma 2").map(|m| m.kind), Some(crate::machine::MachineKind::Plasma));
        // A system this build doesn't know is skipped; every known one is there.
        let odd = AppSettings::parse("[integration]\nprovider = sap\nbase_url = x\n");
        assert_eq!(odd.integrations, default_integrations());
        assert_eq!((ui_size_from(3), ui_size_from(7), ui_size_from(-1)), (3, 0, 0));
        // JX8, JX9: auto-refresh is off unless set; a period outside 1–1440
        // minutes written by hand is off below 1, a day above.
        assert_eq!(AppSettings::default().refresh_minutes, 0);
        assert_eq!(AppSettings::parse("[general]\nrefresh_minutes = 0\n").refresh_minutes, 0);
        assert_eq!(AppSettings::parse("[general]\nrefresh_minutes = -3\n").refresh_minutes, 0);
        assert_eq!(AppSettings::parse("[general]\nrefresh_minutes = 99999\n").refresh_minutes, 1440);
        assert_eq!(AppSettings::parse("[general]\nrefresh_minutes = x\n").refresh_minutes, 0);
        assert!(LANTEK_STYLES[1].1 && !LANTEK_STYLES[3].1);
        // Empty or missing text gives one starter machine and no connection.
        let e = AppSettings::parse("");
        assert_eq!(e.machines.len(), 1);
        assert!(e.connections.is_empty() && e.conn().is_none());
        // CU1: a new install warns when a job is in use (the rebuild's own
        // default) and allows opening it anyway (the original's); settings
        // saved before the switches get the same.
        assert!(AppSettings::default().in_use_warn && AppSettings::default().in_use_allow);
        assert!(e.in_use_warn && e.in_use_allow);
        let off = AppSettings::parse("[general]\nin_use_warn = false\nin_use_allow = false\n");
        assert!(!off.in_use_warn && !off.in_use_allow);
    }

    #[test]
    fn a_machines_order_changes_survive_a_restart_and_use_the_machine_file_puts_the_files_values_back() {
        use crate::ct1::{HoleMode, MachineTech, OrderChanges, OrderSettings};
        let d = crate::testdir::TestDir::new("settings_order");
        std::fs::create_dir_all(d.join("MchFiles")).unwrap();
        // A made-up machine file: start bottom off (not followed, CZ6), 20 × 10
        // zones, By proximity.
        std::fs::write(d.join("MchFiles").join("PstAdi06.CT1"), "# Demo laser\nB110 ON\nB111 OFF\nB114 OFF\nB115 OFF\nB122 20\nB123 10\nB565 1\n").unwrap();
        let lantek = d.to_str().unwrap();
        let file_order = |m: &Machine| MachineTech::for_machine(m, lantek).file_order();
        let in_use = |m: &Machine| MachineTech::for_machine(m, lantek).order();
        let file = file_order(&Machine::default());
        assert_eq!((file.sheet.corner_label(), file.sheet.horizontal, file.sheet.zones_x, file.holes.mode), ("lower left", false, 20, HoleMode::Proximity));

        // Settings saved before this: no order line, so every value is the file's.
        let path = d.join("settings.ini");
        std::fs::write(&path, "# nestpro settings\n[general]\nlantek_dir = x\nactive_machine = 0\n[machine]\nname = Laser 01\noutput = iso\n[machine]\nname = Laser 02\noutput = blm\n").unwrap();
        let mut s = AppSettings::read_from(&path).unwrap();
        assert!(s.machines.iter().all(|m| m.order.is_empty()));
        assert_eq!(in_use(&s.machines[0]), file);
        assert!(!s.to_text().contains("\norder = "), "nothing new is written for an unchanged machine");

        // Two machines, each changed its own way, as Settings → Machines does:
        // the values wanted, kept where they differ from the file's.
        let mut a: OrderSettings = file;
        (a.sheet.start_left, a.sheet.start_bottom, a.sheet.horizontal, a.sheet.zigzag, a.sheet.zones_x, a.sheet.zones_y) = (false, false, true, true, 4, 0);
        s.machines[0].order = OrderChanges::between(&file, &a);
        let mut b = file;
        (b.holes.mode, b.holes.corner, b.holes.columns, b.holes.ortho_tol) = (HoleMode::Direction, 3, true, 0.5);
        (b.holes.small_first, b.holes.big_length, b.holes.big_width, b.holes.big_offset) = (true, 40.0, 30.0, 2.5);
        // A value set to what the file says isn't a change: it follows the file.
        b.sheet.zones_x = 20;
        s.machines[1].order = OrderChanges::between(&file, &b);
        assert!(s.machines[1].order.zones_x.is_none() && !s.machines[1].order.sheet_changed());
        s.save_to(&path).unwrap();

        // A restart: each machine cuts with its own changes.
        let mut s = AppSettings::read_from(&path).unwrap();
        assert_eq!((in_use(&s.machines[0]), in_use(&s.machines[1])), (a, b));
        assert_eq!(s.machines[0].order, OrderChanges { start_left: Some(false), start_bottom: Some(false), rows: Some(true), zigzag: Some(true), zones_x: Some(4), zones_y: Some(0), ..Default::default() });
        // Switching the active machine switches the order it cuts with.
        s.active_machine = 1;
        assert_eq!(in_use(&s.machine()), b);

        // "Use the machine file" on the first: the file's values come back,
        // after a restart too; the second keeps its changes.
        s.machines[0].order = OrderChanges::default();
        s.save_to(&path).unwrap();
        let s = AppSettings::read_from(&path).unwrap();
        assert_eq!((in_use(&s.machines[0]), in_use(&s.machines[1])), (file, b));
        assert_eq!(file_order(&s.machines[1]), file, "the file's own values stay the file's");
    }

    #[test]
    fn a_saved_order_value_that_cant_be_taken_is_left_out_and_the_machines_other_changes_are_kept() {
        use crate::ct1::OrderChanges;
        let d = crate::testdir::TestDir::made("settings_bad_order");
        let path = d.join("settings.ini");
        // A hand-edited line: a negative zone count, a mode and a corner the
        // settings don't have, a negative tolerance, too many zones, a word
        // for a switch; and two changes that are fine.
        let line = r#"{"start_bottom":false,"zones_x":-1,"zones_y":100000,"hole_mode":0,"hole_start_corner":9,"orthogonality_tolerance":-1.0,"zigzag":"yes","big_hole_offset":2.5}"#;
        std::fs::write(&path, format!("[machine]\nname = Demo laser\noutput = iso\norder = {line}\n[machine]\nname = Demo plasma\norder = not a list\n")).unwrap();
        let s = AppSettings::read_from(&path).unwrap();
        let kept = OrderChanges { start_bottom: Some(false), hole_mode: Some(0), big_hole_offset: Some(2.5), ..Default::default() };
        assert_eq!(s.machines[0].order, kept);
        // A line that can't be read at all leaves every value the file's.
        assert!(s.machines[1].order.is_empty());
        // Saved and read again, the good changes are still there, and only them.
        s.save_to(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(r#"order = {"start_bottom":false,"hole_mode":0,"big_hole_offset":2.5}"#), "{text}");
        assert_eq!(AppSettings::read_from(&path).unwrap().machines[0].order, kept);
        // Settings with no changes save back exactly as they were read.
        let old = AppSettings::default().to_text();
        assert_eq!(AppSettings::parse(&old).to_text(), old);
    }

    #[test]
    fn settings_saved_before_the_bystar_machine_load_and_save_unchanged() {
        // BV61: a file from before has no ByStar Fiber lines; read and saved
        // again it is the same, and no machine gets a ByStar post.
        let before = "# nestpro settings\n[general]\nlantek_dir = x\nactive_machine = 1\n[machine]\nname = Laser 01\noutput = iso\npost_lib = \ngas_id = 1\ngas_name = Nitrogen\nkind = laser\n[machine]\nname = LC5\noutput = blm\nblm_ps1 = C:\\\\x\\\\PstAdi06.PS1\nblm_cf1 = \ngas_id = 3\ngas_name = Oxygen\nkind = laser\nprograms_dir = D:\\\\cnc\n";
        let s = AppSettings::parse(before);
        assert!(s.machines.iter().all(|m| m.bystar.is_empty() && m.output != Output::ByStar));
        let again = AppSettings::parse(&s.to_text());
        assert_eq!(again, s);
        assert!(!s.to_text().contains("bystar"), "{}", s.to_text());
        // A ByStar Fiber machine keeps its post files, switches and table.
        let mut m = Machine { name: "Demo ByStar Fiber laser".into(), output: Output::ByStar, ..Default::default() };
        m.bystar.ps1 = r"C:\Lantek\Expert\MchFiles\DEMO.ps1".into();
        m.bystar.set_switch("b015", "1").unwrap();
        m.bystar.set_switch("C004", "P").unwrap();
        m.bystar.modes.insert(4, 9);
        m.bystar.pierces.insert(0, String::new());
        let s = AppSettings { machines: vec![m.clone()], ..AppSettings::default() };
        let back = AppSettings::parse(&s.to_text());
        assert_eq!(back.machines[0], m, "{}", s.to_text());
        assert!(m.bystar.set_switch("B099", "1").is_err());
        assert!(m.bystar.set_switch("B015", "on").is_err());
        // Setting a switch back to the value it has without a change drops it.
        m.bystar.ps1.clear();
        m.bystar.set_switch("B015", "0").unwrap();
        assert!(!m.bystar.set.contains_key("B015"));
    }
}
