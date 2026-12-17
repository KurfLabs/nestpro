//! Exercise the same pointer, key, file and Library paths used in the shop.
//! Fixture setup may prepare a job, but every gesture under test is real input.
use super::*;
use crate::{Workspace, engine::tube, stock::Stock};
use egui::{
    PointerButton,
    accesskit::{Role, Toggled},
};
use std::path::Path;

type Check<T = ()> = Result<T, String>;

fn require(condition: bool, message: &str) -> Check {
    if condition {
        Ok(())
    } else {
        Err(message.to_string())
    }
}

impl Frame {
    fn named(&self, name: &str) -> Check<&Control> {
        self.find(name, |c| c.name == name)
    }

    fn find(&self, what: &str, matches: impl Fn(&Control) -> bool) -> Check<&Control> {
        self.controls
            .iter()
            .filter(|c| c.enabled && matches(c))
            .min_by_key(|c| {
                (
                    std::cmp::Reverse(c.layer.order),
                    !c.visible(),
                    c.rect.top() as i32,
                )
            })
            .ok_or_else(|| format!("no enabled {what}"))
    }

    fn no_issues(&self) -> Check {
        if self.issues.is_empty() {
            Ok(())
        } else {
            Err(self.issues.join(" / "))
        }
    }
}

impl Desktop {
    fn shortcut(&mut self, key: Key) -> Frame {
        self.press(key, Modifiers::CTRL | Modifiers::COMMAND)
    }

    fn text(&mut self, text: &str) -> Frame {
        self.actions.push(format!("Type {text}"));
        self.frame(vec![Event::Text(text.into())]);
        self.settle(4)
    }

    fn resize(&mut self, width: f32, height: f32) -> Frame {
        self.actions.push(format!("Resize to {width} × {height}"));
        self.size = egui::vec2(width, height);
        self.frame(vec![Event::PointerGone]);
        self.settle(10)
    }

    fn reveal(&mut self, target: &Control) -> Check<egui::Response> {
        self.actions.push(format!("Focus {}", target.name));
        self.focus(target.id);
        let r = self.check_focus(&target.name)?;
        if r.id != target.id {
            return Err(format!("focus missed {}", target.name));
        }
        Ok(r)
    }

    fn space(&mut self, target: &Control) -> Check<Frame> {
        self.reveal(target)?;
        Ok(self.key(Key::Space))
    }

    fn click(&mut self, target: &Control) -> Check<Frame> {
        let center = if target.visible() {
            target.rect.center()
        } else {
            self.reveal(target)?.rect.center()
        };
        self.actions.push(format!("Click {}", target.name));
        self.frame(vec![Event::PointerMoved(center)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: center,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        Ok(self.settle(7))
    }

    fn scroll_program(&mut self, clip: Rect, delta: egui::Vec2) -> Frame {
        self.frame(vec![
            Event::PointerMoved(clip.center()),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: Modifiers::NONE,
            },
        ]);
        self.settle(15)
    }

    fn program(&mut self, start: &Frame) -> Check {
        let (line, clip) = start.program.ok_or("machine program did not open")?;
        require(
            line.width() > clip.width() && line.left() >= clip.left() - 1.0,
            "expected a wide program at the start of a line",
        )?;
        for direction in [-1.0, 1.0] {
            self.actions.push(
                if direction < 0.0 {
                    "Scroll right"
                } else {
                    "Scroll left"
                }
                .into(),
            );
            let view = self.scroll_program(clip, egui::vec2(direction * line.width() * 2.0, 0.0));
            let (body, area) = view.program.ok_or("program disappeared when scrolling")?;
            if direction < 0.0 {
                require(
                    body.right() <= area.right() + 1.0 && body.left() < line.left() - 1.0,
                    "right end of program text is unreachable",
                )?;
            } else {
                require(
                    body.left() >= area.left() - 1.0,
                    "left end of program text is unreachable",
                )?;
            }
        }
        self.actions
            .push("Scroll to the final program block".into());
        let lines = self.app.program_text().lines().count();
        let end = self.scroll_program(clip, egui::vec2(0.0, -(lines as f32) * 32.0));
        let (body, area) = end.program.ok_or("lost the program when scrolling down")?;
        let last = self
            .app
            .program_text()
            .trim_end()
            .lines()
            .next_back()
            .ok_or("empty program")?;
        let last = last.split_whitespace().collect::<Vec<_>>().join(" ");
        require(
            body.bottom() <= area.bottom() + 1.0 && end.text.iter().any(|t| t.ends_with(&last)),
            "the last program block could not be read",
        )
    }

    fn material(&mut self, start: &Frame) -> Check {
        start.no_issues()?;
        let before = (self.app.spec.material, self.app.result.sheets.clone());
        let group = start.named("Material & machine")?;
        let menu = self.space(group)?;
        let material = menu.find("material picker in folded group", |c| {
            c.layer.order == Order::Foreground && c.role == Role::ComboBox && c.name == "Material"
        })?;
        let list = self.space(material)?;
        require(
            list.controls
                .iter()
                .any(|c| c.id == material.id && c.expanded == Some(true)),
            "material picker never expanded",
        )?;
        let back = self.key(Key::Escape);
        require(
            self.check_focus("first Escape")?.id == material.id
                && back
                    .controls
                    .iter()
                    .any(|c| c.id == group.id && c.expanded == Some(true))
                && !egui::Popup::is_any_open(&self.ctx),
            "first Escape must close only the picker",
        )?;
        let final_view = self.key(Key::Escape);
        require(
            self.check_focus("second Escape")?.id == group.id
                && final_view
                    .controls
                    .iter()
                    .any(|c| c.id == group.id && c.expanded == Some(false)),
            "second Escape must close the group and focus its trigger",
        )?;
        require(
            before.0 == self.app.spec.material && before.1 == self.app.result.sheets,
            "dismissing the picker changed the material or drawing",
        )
    }

    fn find_part(&mut self, metrics: &mut Value) -> Check {
        let search = self.shortcut(Key::F);
        require(
            search
                .controls
                .iter()
                .any(|c| c.name == "Find drawing by reference" && c.expanded == Some(true)),
            "Ctrl+F did not open the drawing finder",
        )?;
        self.text("Square");
        self.key(Key::Enter);
        require(
            self.app
                .shown_part()
                .is_some_and(|i| self.app.parts[i].name == "Square"),
            "Enter did not select the exact reference Square",
        )?;
        metrics["find-part"] = json!(self.actions.len());
        let selected = self.app.shown_part();
        self.resize(1440.0, 880.0);
        self.resize(900.0, 600.0);
        require(
            self.app.shown_part() == selected && self.app.sel_part == selected,
            "resizing lost the selected drawing or its properties",
        )?;
        require(
            self.app.status.contains("“Square”"),
            "the opening message names a different drawing",
        )
    }

    fn orders(&mut self, start: &Frame, metrics: &mut Value) -> Check {
        use crate::integrations::Units;
        let filter = start.named("Job, customer, item or work order")?;
        self.click(filter)?;
        let queue = self.text("Cover");
        let row = queue.find("waiting operation", |c| {
            c.name.starts_with("J-1050") && c.role == Role::CheckBox
        })?;
        let picked = self.click(row)?;
        let provider = self.app.erp.provider;
        let queue_state = |app: &App| {
            (
                app.erp.tab,
                app.erp.sel_group,
                app.erp.filter.search.clone(),
                app.erp.machine_filter.clone(),
                app.erp.picked.clone(),
                app.erp
                    .groups
                    .iter()
                    .map(|g| g.material.name.clone())
                    .collect::<Vec<_>>(),
            )
        };
        let before = queue_state(&self.app);
        require(
            before.2 == "Cover" && before.4.len() == 1,
            "filter or waiting operation was not selected",
        )?;
        let from = self.actions.len();
        self.click(picked.named("Settings…")?)?;
        require(self.app.setui.open, "Settings did not open from the queue")?;
        self.shortcut(Key::F);
        self.text("equipment");
        require(
            self.app.setui.filter == "equipment",
            "Ctrl+F did not focus Find settings",
        )?;
        self.key(Key::Enter);
        // Settings animates across the entire section at large type sizes.
        let results = self.settle(10);
        let mapping = results.named("Machine for Laser Cut")?;
        require(
            self.app.setui.filter.is_empty() && mapping.visible(),
            &format!(
                "equipment search did not reveal the work station mapping at {:?}, visible {:?}",
                mapping.rect, mapping.hit
            ),
        )?;
        metrics["equipment"] = json!(self.actions.len() - from);
        // Two cards have the same unit labels. Reporting precedes drawing
        // import. Resolve the first pair in the Settings window only.
        let reporting = |name: &str| {
            results
                .controls
                .iter()
                .filter(|c| {
                    c.enabled
                        && c.name == name
                        && c.layer.order == Order::Middle
                        && c.role == Role::RadioButton
                })
                .min_by_key(|c| c.rect.top() as i32)
                .ok_or_else(|| format!("missing reporting unit {name}"))
        };
        let inches = reporting("inches")?;
        let metric = reporting("millimetres")?;
        require(
            inches.toggled == Some(Toggled::True),
            "reporting did not start in inches",
        )?;
        self.reveal(inches)?;
        let next = self.key(Key::Tab);
        require(
            self.check_focus("Tab from reporting inches")?.id == metric.id,
            "Tab did not focus reporting millimetres",
        )?;
        require(
            next.controls
                .iter()
                .any(|c| c.id == inches.id && c.toggled == Some(Toggled::True))
                && self.app.cfg.integration(provider).units == Units::Inch,
            "Tab changed reporting units",
        )?;
        self.key(Key::Escape);
        require(
            !self.app.setui.open && self.app.erp.open && queue_state(&self.app) == before,
            "returning to the queue lost the filter, ordering or operation selection",
        )
    }

    fn stock(&mut self) -> Check {
        // Make the first standard sheet the last one of its size.
        let library = self.app.library_at();
        Stock::update(&library, |s| s.change_qty("DEMO-S1", -4))?;
        self.app.stock_reload();
        let shelf = self.settle(5);
        let stock = self.click(shelf.find("one remaining sheet", |c| {
            c.name.starts_with("DEMO-S1 · 1 on hand")
        })?)?;
        require(
            self.app.stockui.sel.as_deref() == Some("DEMO-S1"),
            "wrong stock row selected",
        )?;
        let quantity = |app: &App| -> Check<i32> {
            Ok(Stock::load(&app.library_dir())?
                .get("DEMO-S1")
                .ok_or("stock record disappeared")?
                .qty)
        };
        require(quantity(&self.app)? == 1, "expected one remaining sheet")?;
        let prompt = self.click(stock.named("Reduce stock")?)?;
        require(
            prompt.text.contains("Remove this stock item?"),
            "last sheet removed without a question",
        )?;
        let stock = self.click(prompt.named("Cancel")?)?;
        require(quantity(&self.app)? == 1, "Cancel altered stock on disk")?;
        let again = self.click(stock.named("Reduce stock")?)?;
        self.actions.push("Another writer adds four sheets".into());
        Stock::update(&library, |s| s.change_qty("DEMO-S1", 4))?;
        self.click(again.named("Remove from stock")?)?;
        require(
            quantity(&self.app)? == 5
                && self
                    .app
                    .stockui
                    .stock
                    .get("DEMO-S1")
                    .is_some_and(|s| s.qty == 5)
                && self.app.stockui.msg.contains("changed in stock"),
            "stale removal changed stock or failed to refresh the row",
        )
    }

    fn tube(&mut self, start: &Frame, metrics: &mut Value) -> Check {
        use crate::tubeui::TubePanel;
        let mut details =
            self.click(start.find("fourth feature", |c| c.name.starts_with("4 60 × 14 slot"))?)?;
        if let Ok(tab) = details.named("Details") {
            details = self.click(tab)?;
        }
        require(
            self.app.tube.sel == Some(0) && self.app.tube.sel_feature == Some(3),
            "wrong slot selected",
        )?;
        self.click(details.named("Length")?)?;
        self.shortcut(Key::A);
        self.text("54");
        self.key(Key::Enter);
        let edited = |app: &App| {
            matches!(
                app.tube_parts()[0].features[3].kind,
                tube::Kind::Slot {
                    length: 54.0,
                    width: 14.0,
                    ..
                }
            )
        };
        require(
            edited(&self.app),
            "editing the slot did not set its length to 54 mm",
        )?;
        let narrow = self.resize(900.0, 600.0);
        let unrolled = self.click(narrow.find("Unrolled tab", |c| {
            c.role == Role::Tab && c.name == "Unrolled"
        })?)?;
        require(
            self.app.tube.panel == TubePanel::Unrolled
                && self.app.tube.sel_feature == Some(3)
                && edited(&self.app),
            "lost the selected slot in the unrolled view",
        )?;
        self.click(unrolled.named("Bars")?)?;
        self.key(Key::F5);
        require(
            self.app.bar_layout()?.len() == 2,
            "expected a square and a round bar",
        )?;
        let from = self.actions.len();
        self.shortcut(Key::F);
        self.text("DEMO-TUBE-2");
        self.key(Key::Enter);
        metrics["find-bar"] = json!(self.actions.len() - from);
        let bars = self.resize(1440.0, 880.0);
        require(
            self.app.bars_ui.selected == 1
                && self.app.bars_ui.selected_piece() == 0
                && self.app.bar_layout()?[1].pieces[0].part == 1,
            "reference search or resize lost the first round piece on the second bar",
        )?;
        let files = program_files()?;
        let review = self.click(bars.named("Selected bar")?)?;
        match &self.app.tube_review {
            Some(crate::tubeoutput::Review::Native(r, 0))
                if r.first_bar == Some(2)
                    && r.programs.len() == 1
                    && r.programs[0].pieces.len() == 2 => {}
            _ => return Err("program review must contain only bar 2 and its two pieces".into()),
        }
        self.click(review.named("Close")?)?;
        require(
            self.app.tube_review.is_none()
                && program_files()? == files
                && edited(&self.app)
                && self.app.bars_ui.selected == 1,
            "closing wrote a file or altered the part or bar",
        )
    }

    fn mixed(&mut self) -> Check {
        let mut sheet_part = self
            .app
            .parts
            .first()
            .ok_or("missing sheet example")?
            .clone();
        sheet_part.qty = 8;
        self.app.new_job();
        self.app.parts = vec![sheet_part];
        self.app.run_nesting();
        let section = tube::Section::new(tube::Shape::Square, 50.0, None, 3.0, None)?;
        let mut tube =
            tube::TubePart::new("DEMO-TUBE", self.app.spec.material, "", section, 600.0, 12)?;
        let slot = tube::Feature {
            entry_angle: None,
            lead: None,
            finish: None,
            tabs: None,
            kind: tube::Kind::Slot {
                length: 30.0,
                width: 10.0,
                angle: 0.0,
            },
            on: tube::On::Face(tube::Face::Top),
            along: 100.0,
            across: 0.0,
        };
        tube.add_feature(slot.clone())?;
        self.app.add_tube_part(tube)?;
        let start = self.settle(5);
        let jobs = self.click(start.named("Tube cutting")?)?;
        self.click(jobs.named("Bars")?)?;
        self.key(Key::F5);
        let verify = |app: &App| -> Check {
            let job = app.job_work();
            require(
                job.sheet_pieces == 8
                    && app.total_placed() == 8
                    && job.tube_pieces == 12
                    && app.tube_parts().len() == 1
                    && app.tube_parts()[0].features.as_slice() == [slot.clone()],
                "wrong sheet quantities, tube order or slot in the mixed job",
            )?;
            let bars = app.bar_layout()?;
            require(
                bars.len() == 2
                    && bars[0].pieces.len() == 9
                    && bars[1].pieces.len() == 3
                    && bars[1].keep
                    && (bars[1].leftover - 3980.0).abs() < 1e-6,
                "expected nine and three pieces and a reusable 3980 mm remnant",
            )
        };
        verify(&self.app)?;
        let path = Path::new("DEMO-MIXED.snjob");
        self.actions.push("Save mixed job".into());
        self.app.save_job_to(path);
        require(path.is_file(), "mixed job was not saved")?;
        // A second desktop has no open file index or cached bar plan.
        self.actions.push("Reopen in a fresh desktop".into());
        let clock = self.app.clock.clone();
        self.app = App::new(Some("frame.png".into()));
        self.app.clock = clock;
        self.app.open_job_file(path);
        verify(&self.app)?;
        let start = self.settle(6);
        let tube = self.click(start.named("Tube cutting")?)?;
        require(
            self.app.workspace == Workspace::Tube,
            "Tube workspace did not open",
        )?;
        verify(&self.app)?;
        self.click(tube.named("2D cutting")?)?;
        require(
            self.app.workspace == Workspace::Cutting2D,
            "2D workspace did not open",
        )?;
        verify(&self.app)
    }

    fn unsaved(&mut self) -> Check {
        let current = self.app.cur_job;
        require(
            self.app.job_unsaved(current) && self.app.libui.question.is_some(),
            "fixture must open a conflicting save with a local edit",
        )?;
        self.app.held.insert("DEMO-BOOKED".into(), 1);
        self.app.libui.open = true;
        let modal = self.settle(7);
        let signature = crate::engine::imports::job_sig(&self.app.current_jobfile());
        let held = self.app.held.clone();
        let sheets = self.app.result.sheets.clone();
        let before = self.app.screen;
        let workspace = self.app.workspace;
        let behind = modal
            .controls
            .iter()
            .find(|c| c.name == "Tube cutting" && c.layer.order == Order::Background && c.visible())
            .ok_or("no visible workspace switch behind the question")?;
        self.click(behind)?;
        require(
            self.app.libui.question.is_some()
                && self.app.workspace == workspace
                && self.app.screen == before,
            "a click passed through the question to the workspace switch",
        )?;
        self.key(Key::Delete);
        self.shortcut(Key::Comma);
        self.key(Key::F5);
        require(
            self.app.libui.question.is_some()
                && !self.app.setui.open
                && self.app.screen == before
                && self.app.result.sheets == sheets,
            "a workspace shortcut reached the job behind the question",
        )?;
        self.key(Key::Escape);
        require(
            self.app.libui.question.is_none() && self.app.libui.open,
            "Escape must cancel the question and leave the parent open",
        )?;
        require(
            self.app.cur_job == current
                && self.app.held == held
                && self.app.job_unsaved(current)
                && crate::engine::imports::job_sig(&self.app.current_jobfile()) == signature,
            "Cancel lost a local change, a sheet booking or the selected job",
        )
    }

    fn last_control(&mut self, start: &Frame) -> Check {
        // A vertical scroll area may legitimately start with hidden rows.
        // Reach the last one, then exercise the normal Tab order back to it.
        let page = self
            .ctx
            .data(|d| d.get_temp::<(egui::LayerId, Rect)>(Id::unique("settings body")));
        let last = start
            .controls
            .iter()
            .filter(|c| {
                c.enabled
                    && c.layer.order >= Order::Middle
                    && c.role != Role::Splitter
                    && c.name != "Close window"
                    && c.rect.is_finite()
                    && c.rect.is_positive()
                    && page.is_none_or(|(layer, body)| {
                        c.layer.order > layer.order
                            || c.layer == layer && body.contains(c.rect.center())
                    })
            })
            .max_by_key(|c| (c.layer.order, c.rect.bottom() as i32, c.rect.right() as i32))
            .ok_or("no final page or confirmation action")?;
        self.reveal(last)?;
        self.press(Key::Tab, Modifiers::SHIFT);
        self.key(Key::Tab);
        let target = self.check_focus("Tab to final action")?;
        require(
            target.id == last.id,
            &format!("Tab failed to return to {}", last.name),
        )
    }
}

fn program_files() -> Check<BTreeSet<std::path::PathBuf>> {
    fn walk(dir: &Path, result: &mut BTreeSet<std::path::PathBuf>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                walk(&entry.path(), result)?;
            } else {
                result.insert(entry.path());
            }
        }
        Ok(())
    }
    let mut paths = BTreeSet::new();
    walk(Path::new("."), &mut paths).map_err(|e| e.to_string())?;
    Ok(paths)
}

pub(super) fn run(d: &mut Desktop, frame: &Frame, name: &str) -> Value {
    d.release_fixture();
    let mut metrics = json!({});
    let result = match name {
        "material" => d.material(frame),
        "orders" => d.orders(frame, &mut metrics),
        "stock" => d.stock(),
        "tube" => d.tube(frame, &mut metrics),
        "mixed" => d.mixed(),
        "unsaved" => d.unsaved(),
        "find-part" => d.find_part(&mut metrics),
        "program" => d.program(frame),
        "last" => d.last_control(frame),
        _ => Err(format!("unknown interaction {name}")),
    };
    match result {
        Ok(()) => json!({"tested":name,"metrics":metrics}),
        Err(reason) => {
            json!({"issues":[reason],"state":view(&d.app),"selection":selection(&d.app)})
        }
    }
}
