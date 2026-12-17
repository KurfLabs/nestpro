//! TU911–914. A reviewed target can be reused without copying a program
//! into the Library. Trips and read-back requests stay with this review.
use super::{Tone, copy_field, design, egui, fmt, lt8_choice, target, tubelt8};
use crate::{
    engine::{
        tube::TubePart,
        tubelt8::{
            Profile,
            preset::{Book, Preset},
        },
    },
    library::Library,
};
use std::path::{Path, PathBuf};

/// Select an entry on demand. A popup keeps one snapshot while open.
/// The order/status panels can then vary the settings for one use.
#[derive(Default)]
pub(crate) struct Picker {
    list: Option<Result<Book, String>>,
    active: Option<Preset>,
}
impl Picker {
    pub(crate) fn verify(&self, dir: &Path) -> Result<(), String> {
        if let Some(p) = &self.active {
            Book::unchanged(dir, p)?;
        }
        Ok(())
    }
    // ui-check tube-presets inspect_machine_presets_and_return_without_changing_the_machine
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, dir: &Path) -> Option<Result<(Preset, Profile), String>> {
        let mut picked = None;
        let mut shown = false;
        ui.menu_button("LT8 presets", |ui| {
            shown = true;
            let list = self.list.get_or_insert_with(|| Book::load(dir));
            match list {
                Err(e) => design::message(ui, Tone::Warning, e),
                Ok(b) if b.entries.is_empty() => {
                    ui.label("Save a preset under Settings → Machines.");
                }
                Ok(b) => {
                    egui::ScrollArea::vertical().max_height(260.).show(ui, |ui| {
                        for p in &b.entries {
                            let label = format!("{}  ·  {}", p.name, p.grade);
                            let active = self.active.as_ref() == Some(p);
                            if lt8_choice(ui, "Use LT8 preset", active, label) {
                                picked = Some(p.clone());
                                ui.close();
                            }
                        }
                    });
                }
            }
        });
        if !shown || picked.is_some() {
            self.list = None;
        }
        let result = picked.map(|p| {
            Book::unchanged(dir, &p)?;
            let profile = p.open()?;
            self.active = Some(p.clone());
            Ok((p, profile))
        });
        if let Some(p) = &self.active {
            ui.label(design::secondary(format!("From {}", p.name)))
                .on_hover_text("Changes here apply to this review only.");
        }
        result
    }
}

pub struct Manager {
    dir: PathBuf,
    book: Result<Book, String>,
    source: Option<Preset>,
    name: String,
    path: Option<PathBuf>,
    slots: Vec<u32>,
    grade: String,
    profile: Option<Profile>,
    report: Option<tubelt8::target::Report>,
    wall: f64,
    note: Option<(Tone, String)>,
    removing: bool,
}
impl Manager {
    pub(crate) fn new(dir: &Path, pick: Option<&str>) -> Box<Self> {
        let mut panel = Box::new(Self {
            dir: dir.to_owned(),
            book: Book::load(dir),
            source: None,
            name: String::new(),
            path: None,
            slots: Vec::new(),
            grade: String::new(),
            profile: None,
            report: None,
            wall: 3.,
            note: None,
            removing: false,
        });
        if let Some(name) = pick {
            match panel.entry(name) {
                Ok(p) => panel.select(p),
                Err(e) => panel.warn(e),
            }
        }
        panel
    }
    fn entry(&self, name: &str) -> Result<Preset, String> {
        self.book.as_ref().map_err(String::clone)?.get(name).cloned()
    }
    fn warn(&mut self, e: String) {
        self.note = Some((Tone::Warning, e));
    }
    fn reset(&mut self) {
        self.note = None;
        self.removing = false;
        self.profile = None;
        self.report = None;
        self.grade.clear();
    }
    fn install(&mut self, read: Result<Profile, String>) {
        match read.and_then(|p| Ok((p.target_report()?, p))) {
            Ok((r, p)) => {
                self.report = Some(r);
                self.profile = Some(p);
            }
            Err(e) => self.warn(e),
        }
    }
    fn select(&mut self, p: Preset) {
        self.reset();
        self.name = p.name.clone();
        self.path = Some(p.settings.clone());
        self.slots.clear();
        self.grade = p.grade.clone();
        self.install(Book::unchanged(&self.dir, &p).and_then(|_| p.open()));
        self.source = Some(p);
    }
    fn choose(&mut self, path: PathBuf) {
        self.reset();
        self.slots.clear();
        self.path = Some(path.clone());
        if path.extension().is_some_and(|s| s.eq_ignore_ascii_case("bpf")) {
            match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| crate::engine::tubebench::slots(&b)) {
                Ok(v) => self.slots = v,
                Err(e) => {
                    self.warn(e);
                    return;
                }
            }
            if self.slots.len() != 1 {
                return;
            }
        }
        self.machine(self.slots.first().copied());
    }
    fn machine(&mut self, slot: Option<u32>) {
        self.reset();
        if let Some(path) = &self.path {
            self.install(Profile::read(path, slot));
        }
    }
    fn replacing(&self) -> bool {
        self.source.as_ref().is_some_and(|p| p.name.to_lowercase() == self.name.trim().to_lowercase())
    }
    fn reviewed(&self, name: &str) -> Result<Preset, String> {
        let path = self.path.as_deref().ok_or("Choose LT8 settings.")?;
        let profile = self.profile.as_ref().ok_or("Review the machine settings first.")?;
        Preset::from_review(name, path, profile, &self.grade)
    }
    fn study(&self) -> Result<(Profile, String), String> {
        if let Some(p) = &self.source {
            Book::unchanged(&self.dir, p)?;
        }
        let now = self.reviewed("Current study")?;
        let profile = self.profile.as_ref().ok_or("Choose LT8 settings.")?;
        profile.check_travel()?;
        Ok((profile.clone(), now.grade))
    }
    fn save(&mut self, lib: &Library) -> Result<(), String> {
        let preset = self.reviewed(&self.name)?;
        let b = self.book.as_ref().map_err(String::clone)?;
        let replace = self.replacing().then_some(b.revision.as_str());
        self.book = Ok(Book::save(lib, preset.clone(), replace)?);
        self.name.clone_from(&preset.name);
        self.source = Some(preset);
        self.note = Some((Tone::Good, format!("Saved {} in the Library.", self.name)));
        self.removing = false;
        Ok(())
    }
    fn remove(&mut self, lib: &Library) -> Result<(), String> {
        let p = self.source.as_ref().ok_or("Choose the preset to remove.")?;
        let b = self.book.as_ref().map_err(String::clone)?;
        let book = Book::remove(lib, &p.name, &b.revision)?;
        let name = p.name.clone();
        self.clear();
        self.book = Ok(book);
        self.note = Some((Tone::Good, format!("Removed {name}. The settings file is unchanged.")));
        Ok(())
    }
    fn clear(&mut self) {
        self.reset();
        self.source = None;
        self.slots.clear();
        self.name.clear();
        self.path = None;
    }
    // ui-check tube-presets inspect_machine_presets_and_return_without_changing_the_machine
    fn saved(&mut self, ui: &mut egui::Ui, lib: &Library) {
        let mut select = None;
        ui.horizontal_wrapped(|ui| {
            if ui.button("New preset").clicked() {
                self.clear();
            }
            if ui.button("Refresh presets").on_hover_text("Reload the list and discard unsaved choices.").clicked() {
                self.clear();
                self.book = Book::load(&lib.dir);
            }
            match &self.book {
                Err(e) => design::message(ui, Tone::Warning, e),
                Ok(b) if b.entries.is_empty() => {
                    ui.label(design::secondary("Choose a settings file and material to save your first preset."));
                }
                Ok(b) => {
                    egui::ComboBox::from_id_salt("saved_lt8")
                        .selected_text(self.source.as_ref().map_or("Open a preset…", |p| p.name.as_str()))
                        .width(191.)
                        .show_ui(ui, |ui| {
                            for p in &b.entries {
                                let label = format!("{}  ·  {}", p.name, p.grade);
                                let active = self.source.as_ref() == Some(p);
                                if lt8_choice(ui, "Open LT8 preset", active, label) {
                                    select = Some(p.clone());
                                }
                            }
                        });
                }
            }
        });
        if let Some(p) = select {
            self.select(p);
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Choose LT8 settings…").clicked()
                && let Some(path) =
                    rfd::FileDialog::new().add_filter("LT8 settings", &["ini", "bpf", "INI", "BPF"]).pick_file()
            {
                self.choose(path);
            }
            if let Some(path) = &self.path {
                ui.label(path.file_name().unwrap_or_default().to_string_lossy())
                    .on_hover_text(path.display().to_string());
                if self.profile.is_none() && self.source.is_some() && ui.button("Review current file").clicked() {
                    self.choose(path.clone());
                }
            }
            if let Some(r) = &self.report {
                let source = r.machine.map_or_else(|| "INI  ·  assumed".to_owned(), |v| format!("Machine {v}"));
                ui.label(design::secondary(format!(
                    "{source}  ·  LT8 {}  ·  {}",
                    r.software,
                    &r.settings_sha256[..12]
                )))
                .on_hover_text(&r.settings_sha256);
            }
        });
        if self.slots.len() > 1 {
            let mut slot = None;
            ui.horizontal_wrapped(|ui| {
                for &v in &self.slots {
                    let active = self.report.as_ref().and_then(|r| r.machine) == Some(v);
                    if lt8_choice(ui, "Preset machine", active, format!("Machine {v}")) {
                        slot = Some(v);
                    }
                }
            });
            if slot.is_some() {
                self.machine(slot);
            }
        }
    }
    // ui-check tube-presets inspect_machine_presets_and_return_without_changing_the_machine
    fn actions(&mut self, ui: &mut egui::Ui, lib: &Library, valid: bool) {
        ui.horizontal_wrapped(|ui| {
            copy_field(ui, "Preset name", |ui| {
                if ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(190.)).accessible_name("Preset name").changed() {
                    self.removing = false;
                    self.note = None;
                }
            });
            let replace = self.replacing();
            let save = ui
                .add_enabled_ui(valid && !self.name.trim().is_empty() && self.book.is_ok(), |ui| {
                    if replace { ui.button("Replace preset").clicked() } else { ui.button("Save new preset").clicked() }
                })
                .inner;
            if save && let Err(e) = self.save(lib) {
                self.warn(e);
            }
            if replace && ui.button("Remove preset…").clicked() {
                self.removing = true;
            }
        });
        if self.removing {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Remove {} from the Library?", self.name));
                if ui.button("Confirm removal").clicked()
                    && let Err(e) = self.remove(lib)
                {
                    self.warn(e);
                }
                if ui.button("Keep preset").clicked() {
                    self.removing = false;
                }
            });
        }
        if let Some((tone, msg)) = &self.note {
            design::message(ui, *tone, msg);
        }
    }
    // ui-check tube-presets inspect_machine_presets_and_return_without_changing_the_machine
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        lib: &Library,
        part: Option<&TubePart>,
    ) -> Option<(Profile, String)> {
        if self.dir != lib.dir {
            *self = *Self::new(&lib.dir, None);
        }
        self.saved(ui, lib);
        if let Some(r) = &self.report {
            let c = &r.catalogue;
            target::head(ui, &c.revision, c.status, c.checked, c.supplied);
            let shapes = r.presentations.iter().filter(|p| p.eligible).map(|p| p.name).collect::<Vec<_>>().join(" · ");
            ui.label(design::secondary(format!("Section limit {} mm  ·  {shapes}", fmt(c.diameter_limit_mm))));
        }
        let valid = if let Some(p) = &mut self.profile {
            ui.horizontal_wrapped(|ui| {
                ui.strong("LT8 material");
                for grade in &p.grades {
                    if lt8_choice(ui, "Preset material", *grade == self.grade, grade.clone()) {
                        self.grade.clone_from(grade);
                        self.note = None;
                    }
                }
            });
            if let Some(stock) = part {
                self.wall = stock.section.wall;
            } else {
                copy_field(ui, "Preview wall", |ui| {
                    ui.add(egui::DragValue::new(&mut self.wall).range(0.01..=1000.).suffix(" mm").speed(0.1));
                    ui.label(design::secondary("Automatic distances follow the wall of each part."));
                });
            }
            let valid = p.choices.resolve(self.wall, &self.grade).and_then(|_| p.validate_choices());
            if let Err(e) = &valid {
                design::message(ui, Tone::Warning, e);
            }
            valid.is_ok() && !self.grade.is_empty()
        } else {
            false
        };
        self.actions(ui, lib, valid);
        if self.profile.is_none() {
            ui.label(design::secondary(
                "Presets link to a readable INI or BPF. A changed machine file needs a fresh review.",
            ));
            return None;
        }
        if part.is_some() {
            if let Some(why) = crate::engine::tubelt8::STUDY_HOLD {
                design::message(ui, Tone::Warning, why);
                return None;
            }
            let mut run = false;
            if let Some(profile) = &mut self.profile {
                ui.horizontal_wrapped(|ui| {
                    if design::primary(ui, "Study on LT8", valid).clicked() {
                        run = true;
                    }
                    super::checks(ui, profile);
                });
                super::transfer_field(ui, &mut profile.down_before);
            }
            if run {
                match self.study() {
                    Ok(study) => return Some(study),
                    Err(e) => self.warn(e),
                }
            }
        }
        if let Some(profile) = &mut self.profile {
            super::study_settings(ui, profile, self.wall);
        }
        ui.label(design::secondary(
            "Presets link to the source file. Travel overrides and package checks apply to this study only.",
        ));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{engine::Ctx, library, testdir::TestDir};
    #[test]
    fn lt8_preset_form_keeps_the_latest_checked_choice_and_rejects_old_selections() {
        let d = TestDir::made("lt8_preset_form");
        let mut ctx = Ctx::builtin();
        ctx.library_dir = d.join("Library");
        library::create(&ctx.library_dir).unwrap();
        let lib = ctx.library_at();
        let f = d.join("Demo.ini");
        std::fs::write(&f, tubelt8::target::DEMO_INI).unwrap();
        let mut form = Manager::new(&lib.dir, None);
        form.name = "Rails".into();
        form.choose(f.clone());
        assert!(form.save(&lib).is_err());
        form.grade = "FE".into();
        let p = form.profile.as_mut().unwrap();
        p.choices.nozzle = Some(9);
        p.check_package = true;
        p.down_before = "estimate".into();
        form.save(&lib).unwrap();
        let (p, g) = form.study().unwrap();
        assert_eq!(g, "FE");
        assert_eq!(p.down_before, "estimate");
        assert!(p.check_package);
        let mut second = Manager::new(&lib.dir, Some("rails"));
        let (p, g) = second.study().unwrap();
        assert_eq!(g, "FE");
        assert!(!p.check_package);
        assert!(p.down_before.is_empty());
        assert_eq!(p.choices.nozzle, Some(9));
        let picker = Picker { active: second.source.clone(), ..Default::default() };
        picker.verify(&lib.dir).unwrap();
        second.name = "Deep channel".into();
        second.save(&lib).unwrap();
        picker.verify(&lib.dir).unwrap();
        assert!(form.save(&lib).unwrap_err().contains("changed"));
        form = Manager::new(&lib.dir, Some("rails"));
        let mut old = Manager::new(&lib.dir, Some("rails"));
        form.grade = "AL".into();
        form.save(&lib).unwrap();
        assert!(old.study().err().unwrap().contains("changed"));
        assert!(old.remove(&lib).is_err());
        assert!(picker.verify(&lib.dir).is_err());
        std::fs::write(&f, format!("{}\n", tubelt8::target::DEMO_INI)).unwrap();
        assert!(form.study().err().unwrap().contains("changed"));
        assert!(form.save(&lib).unwrap_err().contains("changed"));
        let mut stale = Manager::new(&lib.dir, Some("rails"));
        assert!(stale.profile.is_none());
        assert!(stale.source.is_some());
        assert!(stale.note.is_some());
        stale.choose(f.clone());
        assert!(stale.grade.is_empty());
        stale.grade = "AL".into();
        stale.save(&lib).unwrap();
        assert_eq!(stale.study().unwrap().1, "AL");
        stale.remove(&lib).unwrap();
        assert!(f.exists());
        let b = Book::load(&lib.dir).unwrap();
        assert_eq!(b.entries.len(), 1);
        assert_eq!(b.entries[0].name, "Deep channel");
    }
}
