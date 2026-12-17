//! TU931–935. Reuse a stock section in a part or a bar receipt.
use super::{NewTube, Tone, TubePart, design, egui, stock_field, tube};
use crate::{
    engine::{
        material,
        tubesizes::{Book, Choice, Size},
    },
    library::Library,
    tubeoutput::lt8_choice,
};
use std::path::Path;

#[derive(Default)]
pub(crate) struct Picker {
    menu: Option<Result<Book, String>>,
    search: String,
    row: Option<Size>,
    revision: String,
    grade: Option<usize>,
}

impl Picker {
    pub(crate) fn active(&self) -> bool {
        self.row.is_some()
    }
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
    fn select(&mut self, size: Size, rev: String) {
        self.grade = size.choose(None).ok().map(|c| c.material);
        self.row = Some(size);
        self.revision = rev;
    }
    pub(crate) fn load(&mut self, dir: &Path, name: &str) -> Result<(), String> {
        let b = Book::load(dir)?;
        self.select(b.get(name)?.clone(), b.revision);
        Ok(())
    }
    pub(crate) fn choice(&self) -> Result<Option<Choice>, String> {
        self.row.as_ref().map(|row| row.choose(self.grade)).transpose()
    }
    pub(crate) fn verified(&self, dir: &Path) -> Result<Option<Choice>, String> {
        let choice = self.choice()?;
        if let Some(c) = &choice {
            c.verify(dir)?;
        }
        Ok(choice)
    }
    /// Keep a single snapshot while the menu is open, even on a shared drive.
    // ui-check tube-new cancel_face_dxf_and_size_edits_keeps_the_drawing
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, dir: &Path) -> bool {
        let mut open = false;
        let mut selected = None;
        ui.menu_button("Saved sizes", |ui| {
            open = true;
            ui.set_min_width(230.);
            ui.set_max_width(385.);
            match self.menu.get_or_insert_with(|| Book::load(dir)) {
                Err(e) => design::message(ui, Tone::Warning, e),
                Ok(b) if b.entries.is_empty() => {
                    ui.label("Use Save size in a new or edited tube part.");
                }
                Ok(b) => {
                    ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Name, section or material"));
                    let key = self.search.trim().to_lowercase();
                    egui::ScrollArea::vertical().max_height(310.).show(ui, |ui| {
                        let mut matches = 0;
                        for row in &b.entries {
                            let grades = row
                                .materials
                                .iter()
                                .map(|m| m.resolve().ok().and_then(material::name).unwrap_or_else(|| m.name.clone()))
                                .collect::<Vec<_>>()
                                .join(", ");
                            let label = format!("{}\n{}  ·  {}", row.name, row.section.label(), grades);
                            if !label.to_lowercase().contains(&key) {
                                continue;
                            }
                            matches += 1;
                            let active = self.row.as_ref() == Some(row);
                            if lt8_choice(ui, "Use size", active, label) {
                                selected = Some((row.clone(), b.revision.clone()));
                                ui.close();
                            }
                        }
                        if matches == 0 {
                            ui.label(design::secondary("No saved sizes match."));
                        }
                    });
                }
            }
        });
        if !open || selected.is_some() {
            self.menu = None;
        }
        if let Some((row, rev)) = selected {
            self.select(row, rev);
            true
        } else {
            false
        }
    }
    pub(crate) fn summary(&mut self, ui: &mut egui::Ui) {
        let Some(row) = &self.row else {
            return;
        };
        ui.strong(&row.name);
        ui.label(row.section.label());
        if let Some(w) = row.weld {
            ui.label(design::secondary(format!(
                "Drawing weld {}  ·  {} mm clear",
                w.label(),
                tube::fmt(w.clearance_mm)
            )));
        }
        if let Some(l) = row.bar_mm {
            ui.label(design::secondary(format!("Full bar {} mm", tube::fmt(l))));
        }
        match row.available() {
            Ok(ids) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Material");
                    for id in ids {
                        let label = material::name_or(id, "?");
                        if lt8_choice(ui, "Size material", self.grade == Some(id), label) {
                            self.grade = Some(id);
                        }
                    }
                });
            }
            Err(e) => design::message(ui, Tone::Warning, &e),
        }
    }
}

impl NewTube {
    fn set_size(&mut self, size: &Size, id: usize) {
        let s = &size.section;
        self.shape = s.shape;
        self.width = s.width;
        self.height = s.height;
        self.wall = s.wall;
        self.corner = s.corner.map(|v| v.to_string()).unwrap_or_default();
        self.root = s.root.map(|v| v.to_string()).unwrap_or_default();
        self.square_toe = s.square_toe;
        self.toe = s.toe.map(|v| v.to_string()).unwrap_or_default();
        self.material = Some(id);
    }
}

/// Keep edits separate from the part until the operator saves a size.
struct Editor {
    draft: NewTube,
    material: usize,
    others: Vec<usize>,
    additional: usize,
    bar: String,
    name: String,
    weld: Option<tube::Weld>,
    error: Option<String>,
    confirm: bool,
}
impl Editor {
    fn start(form: &NewTube, id: usize, part: Option<&TubePart>, row: Option<&Size>) -> Self {
        let mut d = Self {
            draft: form.clone(),
            material: id,
            others: vec![],
            additional: id,
            bar: String::new(),
            name: String::new(),
            weld: part.and_then(|p| p.weld),
            error: None,
            confirm: false,
        };
        if let Some(r) = row {
            match r.available() {
                Ok(ids) => {
                    d.material = ids[0];
                    d.others.extend_from_slice(&ids[1..]);
                }
                Err(e) => {
                    d.error = Some(format!("{e} Choose the materials again."));
                    d.material = material::UNRESOLVED;
                }
            }
            d.draft.set_size(r, d.material);
            d.name = r.name.clone();
            d.bar = r.bar_mm.map(|l| l.to_string()).unwrap_or_default();
            d.weld = r.weld;
        }
        d
    }
    fn row(&self) -> Result<Size, String> {
        let section = self.draft.section()?;
        let bar = if self.bar.trim().is_empty() {
            None
        } else {
            Some(crate::engine::ops::finite(self.bar.trim()).ok_or("Use a full bar length in mm or leave it blank.")?)
        };
        let mut grades = vec![self.material];
        grades.extend_from_slice(&self.others);
        Size::new(&self.name, section, &grades, self.weld, bar)
    }
    // ui-check tube-new cancel_face_dxf_and_size_edits_keeps_the_drawing
    fn fields(&mut self, ui: &mut egui::Ui) {
        ui.label(design::heading(ui, "Save tube size", 15.));
        egui::Grid::new("size_header").num_columns(2).spacing([10., 5.]).show(ui, |ui| {
            stock_field(ui, "Size name", |ui| ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(128.)));
            stock_field(ui, "Full bar", |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.bar).hint_text("Optional mm").desired_width(128.))
            });
        });
        self.draft.fields(ui, "", &mut self.material, false, false, true);
        ui.label(design::secondary("Material above is the default. Add other grades this size comes in."));
        let mut remove = None;
        for (i, &id) in self.others.iter().enumerate() {
            ui.push_id(("accepted_material", id), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(material::name_or(id, "?"));
                    if ui.button("Remove grade").clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            self.others.remove(i);
        }
        ui.horizontal_wrapped(|ui| {
            crate::matpick::combo(ui, "size_grade", &mut self.additional, 121., &[]);
            let ok = material::exists(self.additional)
                && self.additional != self.material
                && !self.others.contains(&self.additional);
            if ui.add_enabled_ui(ok, |ui| ui.button("Add grade").clicked()).inner {
                self.others.push(self.additional);
            }
        });
        if let Some(w) = self.weld {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Weld {}  ·  {} mm clear", w.label(), tube::fmt(w.clearance_mm)));
                if ui.button("Omit weld from size").clicked() {
                    self.weld = None;
                }
            });
        } else if !self.draft.shape.is_open() {
            ui.label(design::secondary("To include a weld, set it on the part first."));
        }
    }
    // ui-check tube-new cancel_face_dxf_and_size_edits_keeps_the_drawing
    fn show(&mut self, ui: &mut egui::Ui, lib: &Library, picker: &mut Picker) -> bool {
        let mut done = false;
        self.fields(ui);
        let replace = picker.row.as_ref().is_some_and(|s| s.name.to_lowercase() == self.name.trim().to_lowercase());
        let candidate = self.row();
        if let Err(e) = &candidate {
            design::message(ui, Tone::Warning, e);
        }
        ui.horizontal_wrapped(|ui| {
            let save = if replace {
                design::primary(ui, "Replace size", candidate.is_ok())
            } else {
                design::primary(ui, "Save new size", candidate.is_ok())
            };
            if save.clicked()
                && let Ok(row) = candidate
            {
                let rev = replace.then_some(picker.revision.as_str());
                match Book::save(lib, row.clone(), rev) {
                    Err(e) => self.error = Some(e),
                    Ok(book) => {
                        picker.select(row, book.revision);
                        done = true;
                    }
                }
            }
            if ui.button("Cancel size edit").clicked() {
                done = true;
            }
            if replace && ui.button("Remove size…").clicked() {
                self.confirm = true;
            }
        });
        if self.confirm && replace {
            ui.label(format!("Remove {} from saved sizes? Existing parts and bars stay unchanged.", self.name));
            ui.horizontal_wrapped(|ui| {
                if ui.button("Confirm size removal").clicked() {
                    match Book::remove(lib, &self.name, &picker.revision) {
                        Err(e) => self.error = Some(e),
                        Ok(_) => {
                            picker.clear();
                            done = true;
                        }
                    }
                }
                if ui.button("Keep size").clicked() {
                    self.confirm = false;
                }
            });
        } else {
            self.confirm = false;
        }
        if let Some(e) = &self.error {
            design::message(ui, Tone::Warning, e);
        }
        done
    }
}
#[derive(Default)]
pub(super) struct Panel {
    pub(super) picker: Picker,
    editor: Option<Box<Editor>>,
}
impl Panel {
    pub(super) fn editing(&self) -> bool {
        self.editor.is_some()
    }
    // ui-check tube-new cancel_face_dxf_and_size_edits_keeps_the_drawing
    pub(super) fn fields(
        &mut self,
        ui: &mut egui::Ui,
        lib: &Library,
        form: &mut NewTube,
        material: &mut usize,
        source: Option<&TubePart>,
        hint: &str,
        turned: bool,
    ) {
        if let Some(ed) = &mut self.editor {
            if ed.show(ui, lib, &mut self.picker) {
                self.editor = None;
                if let Ok(Some(c)) = self.picker.choice() {
                    form.set_size(&c.size, c.material);
                    *material = c.material;
                }
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            self.picker.show(ui, &lib.dir);
            if self.picker.active() {
                if ui
                    .button("Enter dimensions")
                    .on_hover_text("Use these dimensions manually. Only existing drawing welds are kept.")
                    .clicked()
                {
                    self.picker.clear();
                }
            } else if ui.button("Save size…").clicked() {
                self.editor = Some(Box::new(Editor::start(form, *material, source, None)));
            }
        });
        if !self.picker.active() {
            form.fields(ui, hint, material, source.is_some(), turned, false);
            return;
        }
        self.picker.summary(ui);
        if ui.button("Edit saved size…").clicked() {
            self.editor = Some(Box::new(Editor::start(form, *material, None, self.picker.row.as_ref())));
        }
        if let Ok(Some(choice)) = self.picker.choice() {
            form.set_size(&choice.size, choice.material);
            *material = choice.material;
            let width = (ui.available_width() - 90.).clamp(80., 152.);
            egui::Grid::new("selected_size_order").num_columns(2).spacing([10., 5.]).show(ui, |ui| {
                stock_field(ui, "Part name", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut form.name).hint_text(hint).desired_width(width))
                });
                stock_field(ui, "Cut length", |ui| {
                    ui.add(super::size(&mut form.length).clamp_existing_to_range(false))
                });
                let min = if source.is_some() { 0 } else { 1 };
                stock_field(ui, "Quantity", |ui| ui.add(egui::DragValue::new(&mut form.qty).range(min..=u32::MAX)));
            });
            let section = &choice.size.section;
            if section.shape.is_open() {
                super::section_reference_view(ui, section, None);
            }
            if let Err(reason) = crate::engine::tubelt8::drawing_section(section) {
                design::message(ui, Tone::Warning, &reason);
            }
        }
    }
}

impl crate::App {
    pub(crate) fn demo_saved_size(&mut self, name: &str, edit: bool) {
        self.open_tube(None);
        let dir = self.library_dir();
        let panel = &mut self.tube.sizes;
        if let Err(e) = panel.picker.load(&dir, name) {
            self.tube.said = Some((super::Form::Part, e));
            return;
        }
        if edit {
            panel.editor =
                Some(Box::new(Editor::start(&self.tube.new, self.spec.material, None, panel.picker.row.as_ref())));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{engine::Ctx, library, testdir::TestDir};
    #[test]
    fn tube_size_editor_and_picker_recheck_the_drawing_and_the_latest_selection() {
        let d = TestDir::made("tube_size_form");
        let mut ctx = Ctx::builtin();
        ctx.library_dir = d.join("Library");
        library::create(&ctx.library_dir).unwrap();
        let lib = ctx.library_at();
        let mut form = NewTube {
            shape: tube::Shape::Channel,
            width: 95.,
            height: 60.,
            wall: 3.,
            root: "4".into(),
            toe: "1".into(),
            ..Default::default()
        };
        let mut ed = Editor::start(&form, 0, None, None);
        ed.name = "Rails".into();
        ed.others.push(1);
        ed.bar = "5800".into();
        let b = Book::save(&lib, ed.row().unwrap(), None).unwrap();
        let mut picker = Picker::default();
        picker.load(&lib.dir, "RAILS").unwrap();
        picker.grade = Some(1);
        let choice = picker.verified(&lib.dir).unwrap().unwrap();
        assert_eq!(choice.receipt("LOT", None, 2, false).unwrap().length, 5800.);
        assert!(choice.receipt("DROP", None, 1, true).is_err());
        form.set_size(&choice.size, choice.material);
        assert_eq!(form.material, Some(1));
        assert_eq!(form.section().unwrap(), choice.size.section);
        let mut edit = Editor::start(&form, 1, None, picker.row.as_ref());
        assert_eq!(edit.row().unwrap(), choice.size);
        edit.draft.width = 100.;
        Book::save(&lib, edit.row().unwrap(), Some(&b.revision)).unwrap();
        assert!(picker.verified(&lib.dir).unwrap_err().contains("changed"));
        picker.clear();
        assert!(picker.verified(&lib.dir).unwrap().is_none());
    }
}
