//! An absolute path in a setup or backup message must look the same on
//! different runners. Change only display values after the real file work.
//! The Library, backup destinations and command arguments remain untouched.
use std::path::{Path, PathBuf};

use crate::App;

pub(crate) struct DemoFolders {
    actual: PathBuf,
    shown: &'static Path,
}

impl DemoFolders {
    pub(crate) fn current() -> Option<Self> {
        if std::env::var("NESTPRO_UI_FIXTURE").as_deref() != Ok("1") {
            return None;
        }
        Some(Self {
            actual: std::env::current_dir().ok()?,
            shown: Path::new(if cfg!(windows) {
                r"C:\Demo\Sheet Nesting"
            } else {
                "/Demo/Sheet Nesting"
            }),
        })
    }

    pub(crate) fn folder(&self, label: &mut PathBuf) {
        if let Ok(relative) = label.strip_prefix(&self.actual) {
            *label = self.shown.join(relative);
        }
    }

    fn message(&self, label: &mut String) {
        let separator = std::path::MAIN_SEPARATOR;
        let prefix = format!("{}{separator}", self.actual.display());
        *label = label.replace(&prefix, &format!("{}{separator}", self.shown.display()));
    }
}

pub(crate) fn prepare(app: &mut App) {
    let Some(root) = DemoFolders::current() else {
        return;
    };
    let first = if let Some(wizard) = &mut app.wizard {
        wizard.label_demo_folders(&root);
        Some(&mut wizard.fr)
    } else {
        app.firstrun.as_mut()
    };
    if let Some(form) = first {
        for check in &mut form.checks {
            root.message(&mut check.said);
        }
        if let Some(done) = &mut form.done {
            root.message(done);
        }
    }
    if let Ok(mut backup) = app.setui.backup_run.lock()
        && let Some((_, note)) = &mut backup.note
    {
        root.message(note);
    }
}
