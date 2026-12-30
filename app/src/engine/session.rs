//! A working session on job files, shared by the command line and the MCP
//! server. The job file is the truth: a job is read from disk when it is named
//! (or changed on disk since), and every change is saved straight back, the
//! previous version kept beside it as `<job>.snjob~` for one-step undo across
//! runs. Inside one session every step can be undone.

use super::ops::{self, refuse_if, Kind, Outcome};
use super::*;
use serde_json::{json, Value};
use std::time::SystemTime;

pub struct Session {
    pub ctx: Ctx,
    pub job: Option<JobFile>,
    pub path: Option<PathBuf>,
    /// When the open job's file was last read or written by us, and its
    /// size then: another PC's save within the same clock tick keeps the
    /// time but almost never the size.
    stamp: Option<(SystemTime, u64)>,
    undo: Vec<JobFile>,
    /// The material list this session read last (MA34): whether the open
    /// job's material was in it, whatever list another session in the same
    /// process installed since.
    seen: Option<std::sync::Arc<super::material::List>>,
    /// Why the open job is read-only (UP9): a newer version saved its file
    /// last. Operations that change it are refused; reading it works.
    read_only: Option<crate::shared::Newer>,
    /// S10: follow this PC's Library as its settings name it now (the MCP
    /// server, which runs for a long time beside the window). Off for one
    /// command and in tests that give their own Library.
    pub follow: bool,
    /// Give `render`'s picture back as PNG with the answer, also when it was
    /// written as SVG (the MCP server shows it). Off for one command, which
    /// prints only the answer.
    pub image: bool,
}

/// What a call gave back: the JSON answer and, for render, the PNG.
pub struct Reply {
    pub json: Value,
    pub image: Option<Vec<u8>>,
}

/// Undo copy of a job file.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push("~");
    PathBuf::from(s)
}

fn mtime(p: &Path) -> Option<(SystemTime, u64)> {
    std::fs::metadata(p).and_then(|m| Ok((m.modified()?, m.len()))).ok()
}

/// Numbers written as JSON with 0 and -0 alike, as JSON values compare
/// them (a job whose only change is the sign of a zero is unchanged).
struct ZeroSignless;

impl serde_json::ser::Formatter for ZeroSignless {
    fn write_f64<W: ?Sized + std::io::Write>(&mut self, w: &mut W, v: f64) -> std::io::Result<()> {
        serde_json::ser::CompactFormatter.write_f64(w, if v == 0.0 { 0.0 } else { v })
    }

    fn write_f32<W: ?Sized + std::io::Write>(&mut self, w: &mut W, v: f32) -> std::io::Result<()> {
        serde_json::ser::CompactFormatter.write_f32(w, if v == 0.0 { 0.0 } else { v })
    }
}

/// Takes written text while it matches `rest`, and stops the writing at
/// the first byte that differs.
struct SameAs<'a> {
    rest: &'a [u8],
    differs: bool,
}

impl std::io::Write for SameAs<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self.rest.strip_prefix(buf) {
            Some(r) => {
                self.rest = r;
                Ok(buf.len())
            }
            None => {
                self.differs = true;
                Err(std::io::Error::other("differs"))
            }
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Do two jobs hold the same, as their JSON values compare (numbers by
/// value, 0 and -0 alike)? Compared as written text: every map in a job is
/// ordered, so equal values are equal text. Anything that can't be written
/// is compared as JSON values.
fn same_job(a: &JobFile, b: &JobFile) -> bool {
    use serde::Serialize;
    let mut text = Vec::new();
    if a.serialize(&mut serde_json::Serializer::with_formatter(&mut text, ZeroSignless)).is_err() {
        return same_job_by_value(a, b);
    }
    let mut cmp = SameAs { rest: &text, differs: false };
    match b.serialize(&mut serde_json::Serializer::with_formatter(&mut cmp, ZeroSignless)) {
        Ok(()) => cmp.rest.is_empty(),
        Err(_) if cmp.differs => false,
        Err(_) => same_job_by_value(a, b),
    }
}

/// Two jobs compared as JSON values.
fn same_job_by_value(a: &JobFile, b: &JobFile) -> bool {
    serde_json::to_value(a).ok() == serde_json::to_value(b).ok()
}

/// A job path as given, with the job extension added when it has none.
pub fn job_path(s: &str) -> PathBuf {
    let p = PathBuf::from(s);
    if p.extension().is_none() { p.with_extension(jobfile::EXT) } else { p }
}

impl Session {
    pub fn new(ctx: Ctx) -> Session {
        Session { ctx, job: None, path: None, stamp: None, undo: vec![], seen: None, read_only: None, follow: false, image: true }
    }

    /// Close the open job: its undo steps and what was read of it go too.
    /// Gives its file.
    fn close_job(&mut self) -> Option<PathBuf> {
        self.job = None;
        self.undo.clear();
        self.stamp = None;
        self.read_only = None;
        self.path.take()
    }

    /// S10: this PC's Library as its settings name it now. The window
    /// changes it (Try on this PC, Stop trying, joining a shop) while an
    /// agent's session runs: the session follows before anything it does,
    /// so it never writes jobs or stock in the Library this PC left. Its
    /// open job is closed then (as when joining, SH10): its undo steps and
    /// stock booking are the old Library's. Gives what to say, and the job
    /// closed.
    fn follow_library(&mut self) -> Option<(String, Option<PathBuf>)> {
        if !self.follow {
            return None;
        }
        let cfg = crate::settings::AppSettings::read_from(&self.ctx.pc_dir.join(crate::settings::FILE_NAME))?;
        let now = if cfg.library_dir.is_empty() { crate::library::default_dir() } else { PathBuf::from(&cfg.library_dir) };
        if now == self.ctx.library_dir {
            return None;
        }
        let old = std::mem::replace(&mut self.ctx.library_dir, now.clone());
        self.ctx.cfg.library_dir = cfg.library_dir;
        // What was seen of the old Library's holds on jobs (CU7).
        self.ctx.watch = Default::default();
        let closed = self.close_job();
        Some((format!("This PC's Library changed from {} to {} in its settings (in the window: Try on this PC, Stop trying, or joining a shop). This session works in {} from now on.", old.display(), now.display(), now.display()), closed))
    }

    /// Open a job file (again, when it changed on disk).
    pub fn open(&mut self, path: &Path) -> Result<(), String> {
        let same = self.path.as_deref() == Some(path);
        if same && self.job.is_some() && mtime(path) == self.stamp {
            return Ok(());
        }
        let (j, written) = jobfile::load_versioned(path).map_err(|e| format!("Couldn't open {}: {e}", path.display()))?;
        // UP21: a job file outside the shop folder is never read-only for
        // being in the shop.
        self.read_only = self.ctx.versions().at(path).newer(written.as_deref());
        // Changed on disk by someone else (the window, another agent):
        // undoing to a copy from before that would drop their change. A job
        // a newer version saved is only read here (UP9): its undo copy is
        // that version's, and stays.
        if same && self.job.is_some() && self.read_only.is_none() {
            let _ = std::fs::remove_file(backup_path(path));
        }
        self.undo.clear();
        self.job = Some(j);
        self.path = Some(path.to_path_buf());
        self.stamp = mtime(path);
        Ok(())
    }

    /// The job file's save lock (`jobfile::save_lock`), taken once the file
    /// is checked under it: not one a newer version saved (UP7). Held from
    /// before anything the change books or stores until the file is written.
    fn lock_job_file(&self) -> Result<Option<crate::shared::WriteLock>, String> {
        let path = self.path.as_ref().ok_or("no job open")?;
        let lock = jobfile::save_lock(&self.ctx.library_dir)?;
        jobfile::may_save(path, &self.ctx.versions())?;
        Ok(lock)
    }

    /// Save the open job (under `lock`, from `lock_job_file`), keeping the
    /// file as it was beside it for undo. Checked first, so the undo copy
    /// is never changed for a save that is refused (UP7). `checked`: the
    /// caller made that check under this same hold of `lock`
    /// (`lock_job_file`), so with the lock held it isn't made again.
    fn save(&mut self, before: Option<JobFile>, lock: Option<&crate::shared::WriteLock>, checked: bool) -> Result<(), String> {
        let (Some(job), Some(path)) = (&self.job, &self.path) else { return Err("no job open".into()) };
        let versions = self.ctx.versions();
        let held = checked && lock.is_some();
        if !held {
            jobfile::may_save(path, &versions)?;
        }
        if path.exists() && before.is_some() {
            let _ = std::fs::copy(path, backup_path(path));
        }
        if held {
            jobfile::save_checked(path, job, &versions, lock)?;
        } else {
            jobfile::save_under(path, job, &versions, lock)?;
        }
        self.stamp = mtime(path);
        if let Some(b) = before {
            self.undo.push(b);
            if self.undo.len() > 100 {
                self.undo.remove(0);
            }
        }
        Ok(())
    }

    /// Run an operation. `job` names the job file (needed for `new`, and when
    /// no job is open yet).
    pub fn call(&mut self, name: &str, job: Option<&str>, args: &Value) -> Result<Reply, String> {
        if let Some(why) = ops::find(name).and_then(|op| tubelt8::conversion_hold(op.name)) {
            return Err(why.into());
        }
        self.dispatch(name, job, args)
    }

    // Keep raw dispatch inside the engine. The offline comparison fixtures
    // exercise the two held conversions independently of client access.
    pub(super) fn dispatch(&mut self, name: &str, job: Option<&str>, args: &Value) -> Result<Reply, String> {
        // S10: first, the Library this PC works in now. A call that would
        // have gone to the job it closed changes nothing, and says so.
        let followed = self.follow_library();
        if let Some((said, Some(closed))) = &followed {
            let needs_job = ops::find(name).is_some_and(|o| !matches!(o.kind, Kind::Global | Kind::Create));
            refuse_if!(job.is_none() && needs_job, format!("{said} The job open in this session ({}) was closed: it belongs to the Library this PC left. Nothing was changed. Open it again (job=) to work on it.", closed.display()));
        }
        // SH11: setup looks at a folder before it changes anything, so it
        // writes no Library's material list first; a join writes the shop's
        // only once the shop passed its checks (below).
        let mut joined = if name == "setup" { None } else { self.reload_materials() };
        let library = self.ctx.library_dir.clone();
        let mut r = self.run_call(name, job, args)?;
        // SH10: joining a shop points this session's Library at it: this
        // PC's materials join the shop's list now (MA28), not at the next
        // call. When they can't, that is said; they join at the next read.
        let mut not_joined = None;
        if self.ctx.library_dir != library {
            match self.reload_materials_checked() {
                Ok(j) => joined = j.or(joined),
                Err(e) => not_joined = Some(format!("This PC's materials couldn't join the shop's material list just now ({e}). They join the next time the list is read: at this session's next call, or when the program opens.")),
            }
        }
        if let Some(o) = r.json.as_object_mut() {
            if let Some((said, closed)) = followed {
                o.insert("library_changed".into(), json!(said));
                if let Some(p) = closed {
                    o.insert("closed_job".into(), json!(p.display().to_string()));
                }
            }
            if let Some(n) = joined {
                o.insert("materials_joined".into(), json!(n.note()));
            }
            if let Some(e) = not_joined {
                o.insert("materials_not_joined".into(), json!(e));
            }
        }
        Ok(r)
    }

    /// `reload_materials`, saying why this PC's materials couldn't join the
    /// Library's list when they couldn't (SH10).
    fn reload_materials_checked(&mut self) -> Result<Option<crate::materials::JoinedNow>, String> {
        let r = self.ctx.reload_materials_checked();
        self.seen = Some(super::material::current());
        r
    }

    /// The material list may have changed on another PC since (MA14); the
    /// first time this PC points at a Library its own list joins it (MA28),
    /// and a job open in this PC's numbering takes the Library's.
    fn reload_materials(&mut self) -> Option<crate::materials::JoinedNow> {
        // MA34: whether the open job's material was in the list read before.
        let known = self.job.as_ref().map(|j| self.seen.as_ref().map_or_else(|| super::material::exists(j.spec.material), |l| l.get(j.spec.material).is_some()));
        let joined = self.ctx.reload_materials();
        self.seen = Some(super::material::current());
        if let (Some(j), Some(known)) = (self.job.as_mut(), known) {
            // MA30: a material added since the job was read is found by the
            // name the job came with; never by its number alone (MA34).
            j.spec.material = crate::materials::after_reload(joined.as_ref(), j.spec.material, &j.material_name, known);
        }
        joined
    }

    fn run_call(&mut self, name: &str, job: Option<&str>, args: &Value) -> Result<Reply, String> {
        let op = ops::find(name).ok_or_else(|| format!("unknown operation '{name}' — see `nestpro ops`"))?;
        let args = if args.is_null() { json!({}) } else { args.clone() };
        ops::check_args(op, &args)?;
        let done = |o: Outcome| Reply { json: o.to_json(), image: None };
        // BV61: a ByStar Fiber laser's post switches are changed here and saved.
        if op.name == "machine-switches" {
            // Made on this PC's settings file as it is now (in tests, the
            // test's own folder): the window may have saved other changes
            // since this session read it, so the change asked for is made
            // over those, and only this machine's post settings change.
            let f = self.ctx.pc_dir.join(crate::settings::FILE_NAME);
            let which = ops::Args(&args).str("machine").ok_or("'machine' is needed")?;
            let j = super::find_machine(&self.ctx.cfg, &which)?;
            let name = self.ctx.cfg.machines[j].name.clone();
            let mut now = crate::settings::AppSettings::read_from(&f).unwrap_or_else(|| self.ctx.cfg.clone());
            // Named as find_machine names them (AG4): trimmed, any case.
            let named = |c: &crate::settings::AppSettings| c.machines.iter().enumerate().filter(|(_, x)| x.name.trim().eq_ignore_ascii_case(name.trim())).map(|(i, _)| i).collect::<Vec<usize>>();
            let (here, saved) = (named(&self.ctx.cfg), named(&now));
            let i = match saved[..] {
                [i] if here.len() == 1 => i,
                [] => return Err(format!("{name} isn't in this PC's settings any more (changed in the window since this session started), so nothing was changed. Start the session again to work with the settings as they are.")),
                _ => return Err(format!("{} machines are named {name}, so which one is meant isn't known and nothing was changed. Give them different names in Settings → Machines.", here.len().max(saved.len()))),
            };
            let (was, is) = (self.ctx.cfg.machines[j].output, now.machines[i].output);
            refuse_if!(was != is, format!("{name} writes {} programs as saved now but {} programs in this session (changed in the window since it started), so nothing was changed. Start the session again to work with the settings as they are.", is.key(), was.key()));
            let mut on_disk = args.clone();
            on_disk["machine"] = json!((i + 1).to_string());
            let (o, changed) = ops::machine_switches_on(&mut now, &ops::Args(&on_disk))?;
            if changed {
                now.save_unless_pending(&f).map_err(|e| format!("The switches couldn't be saved, so nothing was changed: {e}"))?;
            }
            // The session takes the machine's post as saved; the machine in
            // use writes with it from the next call, and its technology file
            // is the one beside its post files (BV61).
            self.ctx.cfg.machines[j].bystar = now.machines[i].bystar.clone();
            let m = self.ctx.cfg.machine();
            if m.output == crate::settings::Output::ByStar {
                self.ctx.post = super::load_post(&m);
                self.ctx.tech = super::install_machine(&m, &self.ctx.cfg.lantek_dir);
            }
            return Ok(done(Outcome { changed, ..o }));
        }
        if name == "setup" {
            // SH10: a PC that joined a shop works in the shop folder from now on.
            let st = super::shop::setup_in(&self.ctx, &ops::Args(&args))?;
            let mut outcome = st.outcome;
            if let Some(d) = st.library {
                self.ctx.cfg.library_dir = d.display().to_string();
                self.ctx.library_dir = d;
                // SH10: the open job, its undo steps and its stock booking
                // are the old Library's: never saved into the shop's.
                if let Some(p) = self.close_job() {
                    outcome.message.push_str(&format!("\nThe job open in this session ({}) was closed: it belongs to the Library this PC left. Open it again to work on it.", p.display()));
                    outcome.data["closed_job"] = json!(p.display().to_string());
                }
            }
            return Ok(done(outcome));
        }
        // AG18: with no job open or named, `ready` looks at this PC alone.
        if op.job_optional() && job.is_none() && self.path.is_none() {
            return ops::run_global(&self.ctx, op, &args, None).map(done);
        }
        match op.kind {
            Kind::Global => {
                // The open job as its file is now (the window or another
                // agent may have changed its material since it was read): a
                // material it uses isn't deleted (MA20, JOB-88).
                let now = if name == "material" { self.path.as_deref().and_then(|p| jobfile::load(p).ok()) } else { None };
                return ops::run_global(&self.ctx, op, &args, now.as_ref().or(self.job.as_ref())).map(done);
            }
            Kind::Create => {
                let p = job_path(job.ok_or_else(|| format!("{name} needs the job file to make (job)"))?);
                let force = ops::Args(&args).bool("force")?.unwrap_or(false);
                refuse_if!(p.exists() && !force, format!("{} already exists — pick another name, or force=true to overwrite it.", p.display()));
                // UP7: force never writes over a job a newer version saved.
                let file = p.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned());
                crate::shared::may_write_over(&p, &self.ctx.versions(), &format!("The job file {file}"))?;
                let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "New job".into());
                let mut a = args.clone();
                if let Some(m) = a.as_object_mut() {
                    m.remove("force");
                }
                let (j, message) = ops::create(&self.ctx, op, &stem, &a)?;
                if let Some(d) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
                    std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
                }
                let lock = jobfile::save_lock(&self.ctx.library_dir)?;
                self.job = Some(j);
                self.path = Some(p.clone());
                self.read_only = None;
                self.undo.clear();
                self.save(None, lock.as_ref(), false)?;
                let mut reply = done(Outcome::msg(message).with_files(vec![p]));
                self.say_next(&mut reply);
                return Ok(reply);
            }
            _ => {}
        }
        match job {
            Some(p) => self.open(&job_path(p))?,
            None => match self.path.clone() {
                Some(p) => self.open(&p)?,
                None => return Err("No job open — give the job file (job).".into()),
            },
        }
        // UP9: a job a newer version saved is read-only here: nothing that
        // changes it runs (nor books stock for it), and its file stays as it
        // is. Listing the Library changes nothing, so it still answers.
        if let Some(n) = &self.read_only {
            let listing = op.name == "library" && ops::Args(&args).str("mode").as_deref() == Some("list");
            if op.kind == Kind::Write && !listing {
                let file = self.path.as_ref().and_then(|p| p.file_name()).map_or_else(String::new, |f| f.to_string_lossy().into_owned());
                return Err(n.refusal(&format!("The job file {file}")));
            }
        }
        match op.name {
            "undo" => return self.undo_step().map(done),
            "render" => return self.render(&args),
            _ => {}
        }
        // UP7: a change is never made to a job file a newer version saved,
        // nor anything booked or stored for it. Operations that store in the
        // Library or the stock themselves (library, stock-book) are short:
        // they run under the job file's save lock, checked first. Others
        // (a nest can take a while) are checked now, and again under the
        // lock before anything is booked or written.
        let listing = op.name == "library" && ops::Args(&args).str("mode").as_deref() == Some("list");
        let early = match op.kind {
            Kind::Write if listing => None,
            Kind::Write if matches!(op.name, "library" | "part-library" | "stock-book" | "tube-receive" | "tube-issue") => {
                let lock = self.lock_job_file()?;
                // A booked job's change is booked after the call (below): a
                // stock a newer version changed is refused now, under the
                // lock, before the call stores anything in the Library.
                if op.name == "library" && self.job.as_ref().is_some_and(|j| j.booked) {
                    crate::shared::may_write_over(&crate::stock::Stock::file(&self.ctx.library_dir), &self.ctx.versions(), "The sheet stock")?;
                }
                Some(lock)
            }
            Kind::Write => {
                let path = self.path.as_ref().ok_or("no job open")?;
                jobfile::may_save(path, &self.ctx.versions())?;
                None
            }
            _ => None,
        };
        let job = self.job.as_mut().unwrap();
        let before = job.clone();
        let mut out = match ops::run(job, &self.ctx, op, &args) {
            Ok(o) => o,
            Err(e) => {
                // Refused: nothing it changed before refusing stays, or the
                // next change would save it.
                *job = before;
                return Err(e);
            }
        };
        // Whether the job file was checked under the lock after the call ran.
        let mut checked = false;
        let lock = match early {
            Some(l) => l,
            None if out.changed && op.kind == Kind::Write => match self.lock_job_file() {
                Ok(l) => {
                    checked = true;
                    l
                }
                Err(e) => {
                    self.job = Some(before);
                    return Err(e);
                }
            },
            None => None,
        };
        let job = self.job.as_mut().unwrap();
        // A booked job keeps the stock in step with every change (as the
        // window does on every save); not with a stock a newer version
        // changed (UP7): the change is refused and the job left as it was.
        if out.changed && op.kind == Kind::Write && job.booked && op.name != "stock-book" {
            if let Err(e) = crate::shared::may_write_over(&crate::stock::Stock::file(&self.ctx.library_dir), &self.ctx.versions(), "The sheet stock") {
                *job = before;
                return Err(e);
            }
            let note = job.book_stock(&self.ctx, true);
            if !note.is_empty() {
                out.message = format!("{} Stock: {note}.", out.message);
            }
        }
        if out.changed && op.kind == Kind::Write && job.review.is_none() && !matches!(op.name,"part-library" | "library" | "import-drawing") {
            let machine = self.ctx.cfg.machine();
            let process = repeats::Process::new(&job.spec,&machine);
            for p in &job.parts {
                if let Some(link) = job.repeats.get(&p.name) && link.changed(p,&process) {
                    if link.draft && link.process == process {
                        let result=ops::library(&self.ctx).and_then(|lib|repeats::save(&lib,&mut job.repeats,p,&job.spec,&machine,&job.name,false));
                        if let Err(e)=result {out.message.push_str(&format!(" Draft not saved · {e}"));}
                    } else {
                        if link.process != process {
                            let link = job.repeats.get_mut(&p.name).unwrap();
                            link.review = true;
                            link.status = "Process changed".into();
                        }
                        out.message.push_str(&format!(" {} differs from the Library. Use part-library mode=publish or local.",p.name));
                    }
                }
            }
        }
        // A job saved into the Library (LB10) has booked the stock, and its
        // record holds the sheets (or, when the record couldn't be written,
        // this file does): undo can't step back past it to a file that holds
        // none of them (a save or stock-book would take them again).
        let into_library = name == "library" && out.changed && ops::Args(&args).str("mode").as_deref() == Some("save-job");
        // A call that left the job as it was (sheets cleared on a job with
        // none, a booking that already matched) isn't saved: it would use up
        // the undo step of the last real change.
        if out.changed && op.kind == Kind::Write && !into_library && same_job(job, &before) {
            out.changed = false;
        }
        if out.changed && op.kind == Kind::Write {
            self.save(Some(before), lock.as_ref(), checked)?;
        }
        drop(lock);
        if into_library {
            self.undo.clear();
            if let Some(p) = &self.path {
                let _ = std::fs::remove_file(backup_path(p));
            }
            // The record couldn't be written: the booking is kept in the job
            // file (LB13), but the call failed and says so.
            refuse_if!(out.data.get("saved") == Some(&json!(false)), format!("{} Undo can't go back past it: this job file holds what was booked.", out.message));
            out.message.push_str(" Undo can't go back past this save: the record keeps it.");
        }
        let said = (out.changed && op.kind == Kind::Write) || matches!(op.name, "info" | "verify");
        let mut reply = done(out);
        if said {
            self.say_next(&mut reply);
        }
        if let Some(p) = &self.path {
            reply.json["job"] = json!(p.display().to_string());
        }
        if let Some(n) = &self.read_only {
            reply.json["read_only"] = json!(format!("This job is read-only on this PC. {}", n.message()));
        }
        Ok(reply)
    }

    /// AG19: an answer that changed a sheet job, and `info` and `verify`,
    /// says what is left before the job is ready (`next`), unless the
    /// operation says its own (`work-order`, `check-part`).
    fn say_next(&self, reply: &mut Reply) {
        if reply.json.get("next").is_some() || reply.json["data"].get("next").is_some() {
            return;
        }
        if let Some(n) = self.job.as_ref().and_then(super::ready::next_step) {
            reply.json["next"] = json!(n);
        }
    }

    fn undo_step(&mut self) -> Result<Outcome, String> {
        let path = self.path.clone().ok_or("no job open")?;
        // UP7: checked under the save lock before the stock is touched.
        let lock = self.lock_job_file()?;
        let mut prev = match self.undo.pop() {
            Some(j) => j,
            // Across runs: the copy kept beside the file.
            None => jobfile::load(&backup_path(&path)).map_err(|_| "Nothing to undo.".to_string())?,
        };
        // AG10: only a programmer ends a review; undo takes back a question
        // and leaves the job waiting, as unask does.
        if prev.review.is_none() && self.job.as_ref().is_some_and(|j| j.review.is_some()) {
            prev.review = Some(jobfile::Review::default());
        }
        let note = self.restock_for_undo(prev)?;
        let versions = self.ctx.versions();
        jobfile::save_under(&path, self.job.as_ref().unwrap(), &versions, lock.as_ref())?;
        // The copy beside the file moves one step back too, so a later run
        // can undo once more.
        match self.undo.last() {
            Some(older) => jobfile::save_under(&backup_path(&path), older, &versions, lock.as_ref())?,
            None => {
                let _ = std::fs::remove_file(backup_path(&path));
            }
        }
        self.stamp = mtime(&path);
        Ok(Outcome { message: format!("Undone — the job is back to before the last change.{note}"), data: Value::Null, changed: true, files: vec![] })
    }

    /// Undo doesn't roll the shared stock back: the stock follows the job
    /// again instead. What the job holds stays what is really taken, then a
    /// booked job is booked against its restored sheets (undoing a booking
    /// gives everything back).
    fn restock_for_undo(&mut self, mut prev: JobFile) -> Result<String, String> {
        let (was_booked, mut held, mut formats) = match self.job.as_ref() {
            Some(cur) => (cur.booked, cur.held.clone(), cur.formats.clone()),
            None => (false, Default::default(), vec![]),
        };
        let note = if prev.booked {
            // Remnants the undone change replaced: the restored sheets take
            // over their replacements, to be rebuilt (RN6).
            if let Ok(stock) = crate::stock::Stock::load(&self.ctx.library_dir) {
                prev.normalise_formats();
                stockflow::follow_stock(&stock, &mut prev.formats);
            }
            // Remnants the undone change stored go out of stock again.
            let mut gone: Vec<SheetFormat> = formats.into_iter().filter(|f| f.made.iter().any(|r| !prev.formats.iter().any(|p| p.made.contains(r)))).collect();
            for f in gone.iter_mut() {
                f.made.retain(|r| !prev.formats.iter().any(|p| p.made.contains(r)));
            }
            if !gone.is_empty() {
                stockflow::release(&self.ctx.library_at(), &mut gone, &mut Default::default())?;
            }
            prev.held = held;
            prev.book_stock(&self.ctx, true)
        } else if was_booked {
            let (back, removed, _) = stockflow::release(&self.ctx.library_at(), &mut formats, &mut held)?;
            prev.held.clear();
            format!("{back} sheet(s) given back to stock, {removed} remnant(s) taken out")
        } else {
            String::new()
        };
        self.job = Some(prev);
        Ok(if note.is_empty() { String::new() } else { format!(" Stock: {note}.") })
    }

    fn render(&mut self, args: &Value) -> Result<Reply, String> {
        let a = ops::Args(args);
        let job = self.job.as_ref().unwrap();
        let width = a.int("size")?.unwrap_or(1400).clamp(200, 6000) as u32;
        let path = a.bool("path")?.unwrap_or(true);
        let stem = self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "job".into());
        let dir = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf).unwrap_or_default();
        let given = |k: &str| args.get(k).is_some_and(|v| !v.is_null());
        // SM5: a sheet's own run, in 3D.
        let solid = !given("tube") && a.str("view").as_deref() == Some("3d");
        refuse_if!(solid && given("part"), "view=3d plays a sheet's cutting run: give sheet=, not part=.");
        refuse_if!(!solid && !given("tube") && (given("view") || given("run") || given("feature")), "Name the tube with tube=… when using view=, feature= or run=, or use view=3d for a sheet's cutting run.");
        refuse_if!(given("tube") && a.str("view").as_deref() == Some("3d"), "view=3d is a sheet's cutting run. For a tube use view=front (the default), back, end or unrolled.");
        refuse_if!(solid && given("feature"), "feature= is a tube's opening: use it with tube=….");
        let only_solid = ["turn", "above", "across", "lift", "see_through"].into_iter().find(|k| given(k));
        refuse_if!(!solid && only_solid.is_some(), format!("{}= goes with view=3d (a sheet's cutting run).", only_solid.unwrap_or_default()));
        let mut data = Value::Null;
        let (scene, what, default_out) = if solid {
            let k = a.int("sheet")?.unwrap_or(1);
            refuse_if!(k < 1, "sheets are numbered from 1");
            let across = a.num("across")?;
            refuse_if!(across.is_some_and(|x| !x.is_finite() || x < 1.0), "across= is how many mm of the sheet to show round the head, 1 or more.");
            let (turn, above) = (a.num("turn")?.unwrap_or(super::cut3d::ISO.0), a.num("above")?.unwrap_or(super::cut3d::ISO.1));
            refuse_if!(!turn.is_finite(), "turn= is degrees round the sheet.");
            refuse_if!(!(super::cut3d::LOWEST..=90.0).contains(&above), format!("above= is how far above the plate to look from, {:.0} to 90 degrees (90: straight down).", super::cut3d::LOWEST));
            let v = render::RunView { at: a.num("run")?, turn, above, across, lift: a.bool("lift")?.unwrap_or(true), glass: a.bool("see_through")?.unwrap_or(false) };
            let (scene, said, found) = render::run_scene(job, k as usize - 1, width, v, &self.ctx.plans)?;
            data = found;
            (scene, said, dir.join(format!("{stem}-sheet{k}-3d.png")))
        } else if given("tube") {
            refuse_if!(given("part") || given("sheet"), "Give tube (a tube part) or part / sheet (the sheet work), not both.");
            let i = super::tube::find_part(&job.tube_parts, &a.str("tube").unwrap_or_default())?;
            let p = &job.tube_parts[i];
            let view = if let Some(number) = a.int("feature")? {
                refuse_if!(given("view") || given("run"), "Use feature= alone for the wall view. Omit view= and run=.");
                refuse_if!(number < 1 || number > p.features.len() as i64, "Choose an opening or mark by number from tube-info.");
                render::TubeView::Feature(number as usize - 1)
            } else {
                render::TubeView::parse(a.str("view").as_deref())?
            };
            let run_at = a.num("run")?;
            let mut what = format!("tube part {} '{}' ({})", i + 1, p.name, view.says(p.section.shape.is_open()));
            if let render::TubeView::Feature(k) = view {
                what += &format!(" · feature {} · {}", k + 1, p.features[k].on.label());
            }
            if let Some(t) = run_at {
                refuse_if!(matches!(view, render::TubeView::Back | render::TubeView::End), "run= draws the head above the tube: use view=front (the default) or view=unrolled.");
                let run = super::tube::run(p);
                refuse_if!(!t.is_finite() || t < 0.0, format!("run= is seconds into the cutting run: 0 to {:.2} for this part.", run.total));
                let doing = match run.at(&p.section, t) {
                    Some(s) => match s.doing {
                        super::tube::Doing::Done => "every cut made".to_string(),
                        super::tube::Doing::Tab => format!("crossing a tab with the laser off on {}", run.cuts[s.cut].cut.name(p)),
                        super::tube::Doing::Moving => format!("moving to {}", run.cuts[s.cut].cut.name(p)),
                        super::tube::Doing::Piercing => format!("piercing for {}", run.cuts[s.cut].cut.name(p)),
                        super::tube::Doing::Cutting => format!("cutting {}, {:.0}% round", run.cuts[s.cut].cut.name(p), s.along * 100.0),
                    },
                    None => "no cuts".into(),
                };
                what += &format!(" at {:.2} s of its {:.2} s cutting run: {doing}, {} of {} cuts made", t.min(run.total), run.total, run.done(t), run.cuts.len());
            }
            let suffix = if let render::TubeView::Feature(k) = view { format!("-feature{}", k + 1) } else { String::new() };
            (render::tube_scene(p, view, width, run_at), what, dir.join(format!("{stem}-tube{}{suffix}.png", i + 1)))
        } else if given("part") {
            let v = ops::parts_sel(&job.parts, args.get("part"), false)?;
            let i = *v.first().ok_or("name one part")?;
            (render::part_scene(job, i, width, path), format!("part {} '{}'", i + 1, job.parts[i].name), dir.join(format!("{stem}-part{}.png", i + 1)))
        } else {
            let k = a.int("sheet")?.unwrap_or(1);
            refuse_if!(k < 1, "sheets are numbered from 1");
            let k = k as usize - 1;
            (render::sheet_scene(job, k, width, path, &self.ctx.plans)?, format!("sheet {}", k + 1), dir.join(format!("{stem}-sheet{}.png", k + 1)))
        };
        let out = a.str("out").map(PathBuf::from).unwrap_or(default_out);
        ops::refuse_protected(&self.ctx, &out)?;
        let png = render::write(&scene, &out)?;
        let image = match png {
            Some(p) => Some(p),
            None if self.image => Some(scene.png()?),
            None => {
                // Refused as before when the picture couldn't be made.
                scene.png_fits()?;
                None
            }
        };
        let colours = if solid {
            "Parts take their colour once nothing holds them. Orange walls are cut at an angle, blue is the jet."
        } else if given("tube") {
            if given("run") {
                "The grey tube turns under the head. Dark areas are cut-outs, grey lines are completed cuts, red lines are cuts to come and teal lines are surface marks. Orange shows progress. In the unrolled view the orange dot tracks the head."
            } else {
                "The tube is grey. Dark areas are openings, red lines are cut paths and teal lines are surface marks. The unrolled view numbers openings as listed in tube-info."
            }
        } else {
            "Colours: parts filled with #numbers; red = cut contour, green = lead-in and pierce (with cut order), indigo = lead-out, yellow = micro-joint, blue dashed = rapid move, magenta = cut/remnant line, light green = remnant; on a part, blue numbers are its elements."
        };
        let o = Outcome::read(format!("Drew {what} to {}. {colours}", out.display()), data).with_files(vec![out]);
        Ok(Reply { json: o.to_json(), image })
    }
}

#[cfg(test)]
mod same_job_tests {
    use super::*;
    use crate::cnc::testrand::Rng;

    /// The text comparison of two jobs gives the JSON values' answer, for
    /// jobs that differ in all sorts of small ways (a zero's sign among them).
    #[test]
    fn jobs_compared_as_text_give_the_json_values_answer() {
        let d = crate::testdir::TestDir::made("session_same_job");
        let job = d.join("same.snjob");
        let jp = job.to_str().unwrap();
        let mut s = Session::new(Ctx::builtin());
        for (op, args) in [
            ("new", json!({"w": 1200, "h": 800, "material": "steel", "thickness": 3})),
            ("add-shape", json!({"shape": "disc", "w": 140, "qty": 4, "name": "DEMO-A"})),
            ("add-shape", json!({"shape": "rectangle", "w": 300, "h": 90, "qty": 5, "name": "DEMO-B"})),
            ("nest", json!({})),
        ] {
            s.call(op, Some(jp), &args).unwrap_or_else(|e| panic!("{op}: {e}"));
        }
        let base = crate::jobfile::load(&job).unwrap();
        let mut r = Rng(0x5eed_1234_abcd_0001);
        let (mut equal, mut differ) = (0, 0);
        for _ in 0..600 {
            let mut a = base.clone();
            let mut b = base.clone();
            for j in [&mut a, &mut b] {
                for _ in 0..r.below(3) {
                    let s = r.below(j.sheets.len().max(1)).min(j.sheets.len().saturating_sub(1));
                    match r.below(9) {
                        0 if !j.sheets.is_empty() && !j.sheets[s].is_empty() => j.sheets[s][0].x = [0.0, -0.0, 1.0][r.below(3)],
                        1 if !j.sheets.is_empty() && !j.sheets[s].is_empty() => j.sheets[s][0].spin.dy = [0.0, -0.0][r.below(2)],
                        2 => j.spec.gap = [0.0, -0.0, 5.0][r.below(3)],
                        3 => j.parts[0].name = ["DEMO-A", "DEMO-C"][r.below(2)].into(),
                        4 => j.held.insert(["S1", "S2"][r.below(2)].into(), r.below(3) as i32 - 1).map_or((), drop),
                        5 => j.stale = r.below(2) == 0,
                        6 => j.parts[1].w = [300.0, 300.0000000000001, f64::NAN, f64::INFINITY][r.below(4)],
                        7 if !j.sheets.is_empty() => {
                            j.sheets.remove(s);
                        }
                        _ => j.method = ["", "x"][r.below(2)].into(),
                    }
                }
            }
            let got = same_job(&a, &b);
            assert_eq!(got, same_job_by_value(&a, &b));
            assert_eq!(got, same_job(&b, &a));
            if got { equal += 1 } else { differ += 1 }
        }
        assert!(equal > 50 && differ > 50, "{equal} equal, {differ} different");
        // A zero's sign alone is no change, as before.
        let mut a = base.clone();
        a.spec.gap = 0.0;
        let mut b = a.clone();
        b.spec.gap = -0.0;
        assert!(same_job(&a, &b) && same_job_by_value(&a, &b));
    }
}
