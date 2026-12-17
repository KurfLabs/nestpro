"""Fail closed on empty evidence, silent skips, missing coverage and stale approvals."""
from collections import Counter
from contextlib import redirect_stdout
from io import BytesIO, StringIO
import json
import os
from pathlib import Path
import shutil
from types import SimpleNamespace
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import cases
import desktop
from frames import Frames, Unstable, WrongScreen, cache_key, digest
import keyboard
import policy
import report
import review
import verify


class Inventory(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.rows = verify.registry()
        cls.views = {p: cases.cases(p) for p in verify.PROFILES}

    def test_all_applicable_layouts_have_a_contract(self):
        self.assertEqual(verify.inventory(self.rows, self.views), [])
        self.assertTrue((set(verify.FLOWS) | cases.SAMPLE) <= set(verify.work("compact")))
        self.assertIn("controls-gallery", verify.work("desktop"))
        self.assertIn("erp-mapping", verify.work("xl", extra=["erp-mapping"]))
        self.assertEqual(set(verify.work("windows")), cases.SMOKE)
        for profile, views in self.views.items():
            self.assertTrue(views.keys() <= self.rows.keys())
            self.assertTrue(all("--ui-review" in args for args in views.values()))
            self.assertTrue(all(set(cases.DISPLAYS[profile].flags) <= set(args)
                                for args in views.values()))

    def test_long_windows_fixture_list_survives_crlf_and_command_line_limits(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "tools").mkdir()
            script = Path("tools/ux-shots.sh")
            source = (cases.ROOT / script).read_text(encoding="utf-8")
            source += "\nshot updates last '--label=End of list'\n"
            (root / script).write_bytes(source.replace("\n", "\r\n").encode())
            with patch("cases.subprocess.check_output", wraps=subprocess.check_output) as run:
                views = cases.cases("windows", root)
            self.assertLess(len(subprocess.list2cmdline(run.call_args.args[0])), 8192)
            self.assertEqual(views.pop("updates-last"), ["--ui-review", "--label=End of list", "--ui-2x"])
            self.assertEqual(views, {name: [*args, "--ui-2x"]
                                     for name, args in self.views["desktop"].items()})

    def test_omitted_added_and_silently_removed_cases(self):
        changed = {k: dict(v) for k, v in self.views.items()}
        changed["compact"].pop("jobs-explorer")
        changed["desktop"]["another-screen"] = []
        messages = " ".join(verify.inventory(self.rows, changed, self.views))
        for text in ("compact skipped", "removed from target", "needs a named expectation"):
            self.assertIn(text, messages)

    def test_sample_keeps_the_eight_job_and_navigation_checks(self):
        for profile in verify.PROFILES:
            actions = {task for name in verify.work(profile) if name in self.rows
                       for task in verify.interactions(profile, name, self.rows[name])}
            required = {"orders", "stock", "tube", "mixed", "unsaved", "find-part", "program", "last"}
            if profile != "desktop":
                required.add("material")
            self.assertFalse(required - actions, profile)
        self.assertGreaterEqual(len(verify.QUESTIONS), 24)

    def test_wrong_revision_or_substituting_a_planned_view_is_an_error(self):
        job = {"desktop": ["jobs-explorer", "tube-part"]}
        plan = {"errors": [], "revision": "base", "candidate": "merge", "jobs": job}
        verify.validate_plan(plan, "desktop", job["desktop"], "base", "merge")
        with self.assertRaisesRegex(ValueError, "stale"):
            verify.validate_plan(plan, "desktop", job["desktop"], "base", "older-merge")
        for revision, names in [("stale", job["desktop"]), ("base", ["jobs-explorer"]),
                                ("base", ["jobs-explorer", "sheets-home"])]:
            with self.assertRaises(ValueError):
                verify.validate_plan(plan, "desktop", names, revision, "merge")

    def test_duplicate_rows_invalid_metadata_and_missing_landmarks(self):
        case = "sheet-preview\tdcx\tNesting/Home\t0\t-\t=Save\n"
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "scenes.tsv"
            for text in (case + case, case.replace("dcx", "y"), case.replace("=Save", ""),
                         case.replace("\t0\t", "\tmaybe\t")):
                path.write_text(text, encoding="utf-8")
                with self.assertRaises(ValueError):
                    verify.registry(path)
        with patch("cases.subprocess.check_output", return_value=b"jobs-home\njobs-home\n"):
            with self.assertRaisesRegex(ValueError, "duplicate"):
                cases.cases("desktop", names_only=True)

    def test_wrong_page_selection_picker_theme_scale_and_missing_targets(self):
        expected = verify.Expect("dcx", "Tube", True, frozenset(["bar-2"]),
                                 ("=Stock", "@Sizes", "+Bars", "~Review", "*60 mm"))
        good = dict(state="Tube", popup_open=True, dark=False, scale=1.3, inputs=4,
                    size=[900, 600],
                    selection=["bar-2"], visible=["Stock"], open=["Sizes"], selected=["Bars"],
                    text=["Review", "Width 60 mm"], targets=[], clipped=0)
        self.assertFalse(expected.check(good, "xl"))
        for key, value in [("state", "Sheet"), ("selection", ["bar-1"]), ("scale", 1),
                           ("dark", True), ("inputs", 0), ("targets", None), ("size", [900, 680]),
                           ("popup_open", False), ("visible", []), ("open", []),
                           ("selected", []), ("text", [])]:
            self.assertTrue(expected.check({**good, key: value}, "xl"), key)
        self.assertTrue(expected.check({**good, "selection": []}, "xl", native=True))
        for field in ("visible", "selected", "open", "text"):
            self.assertTrue(expected.check({**good, field: []}, "xl", native=True), field)

    def test_control_identity_includes_owner_role_and_state(self):
        target = dict(kind="Listbox", name="Size", layer="Middle", role="ComboBox",
                      owner="settings", id="1", visible=True)
        view = {"popup_open": False, "targets": [
            target, target, {**target, "owner": "sheet"}, {**target, "id": "2"},
            {**target, "visible": False}, {**target, "role": "Button"}]}
        probes = list(keyboard.triggers({("settings-sizes", False): view}))
        self.assertEqual(len(probes), 5)

    def test_task_costs_and_drawing_space_are_not_pixel_thresholds(self):
        def measurements(width, actions):
            return verify.metrics("desktop", "sheets-home", {"drawing": [width, 521]},
                                  {"orders": {"metrics": {"equipment": actions}}})
        self.assertEqual([m["review"] for m in measurements(1136, 4)], [False, False])
        self.assertEqual([m["review"] for m in measurements(1135, 5)], [True, True])
        with self.assertRaises(ValueError):
            measurements(0, 4)
        with self.assertRaises(ValueError):
            measurements(1100, 0)

    def test_a_previous_improvement_becomes_the_new_reference(self):
        results = verify.metrics("desktop", "tube-part", {"drawing": [840, 357]},
                                 {"tube": {"metrics": {"find-bar": 3}}},
                                 {"drawing": [860, 360], "find-bar": 2})
        self.assertTrue(all(m["source"] == "target" and m["review"] for m in results))
        self.assertEqual([m["reference"] for m in results], ["860 × 360", 2])
        frames = SimpleNamespace(legacy=False, baseline={"erp-waiting": ["--target-fixture"]},
                                 options=SimpleNamespace(profile="compact", before="target",
                                                         reference=Path("reference")))
        with patch("desktop.demo", return_value={
                "tested": "orders", "actions": ["Settings"], "metrics": {"equipment": 1}}) as demo:
            self.assertEqual(desktop.reference_metrics(frames, "erp-waiting"), {"equipment": 1})
            demo.assert_called_once_with("target", ["--target-fixture"], root=Path("reference"),
                                         check="orders")
        with patch("desktop.demo", return_value={"tested": "wrong"}):
            with self.assertRaisesRegex(ValueError, "target could not complete"):
                desktop.reference_metrics(frames, "erp-waiting")
        frames.legacy = True
        self.assertEqual(desktop.reference_metrics(frames, "erp-waiting"), {})


class Policy(unittest.TestCase):
    def examine(self, text, old="", tests=()):
        return policy.examine("app/src/editor.rs", old, text, {"part-drawing"}, tests)

    def test_new_screens_custom_controls_and_edits_need_live_examples(self):
        for code in ("fn parts_screen() {\n}", "design::prompt(ctx, id, title, width);",
                     "fn open_window<'a>(ui: &mut Ui) {}", "widgets::ask(ctx, id, title);",
                     "design::short_window(ctx, id, title, width);", "Sense::CLICK | Sense::DRAG",
                     "egui::Window::new(title)", "impl egui::Widget for Part {}",
                     "ui.interact(rect, id, Sense::click());", "enum Screen {\n    Parts,\n}"):
            self.assertTrue(self.examine(code)[1], code)
            self.assertFalse(self.examine("// ui-check part-drawing\n" + code)[1], code)
        edit = 'fn edit(ui: &mut Ui) {\n    ui.checkbox(&mut enabled, "Nest");\n}'
        self.assertTrue(self.examine(edit)[1])
        self.assertTrue(self.examine("// ui-check missing-case nest\n" + edit, tests={"nest"})[1])
        marked = "// ui-check part-drawing nest\n" + edit
        self.assertTrue(self.examine(marked)[1])
        self.assertEqual(self.examine(marked, tests={"nest"}), ({"part-drawing"}, [], []))
        self.assertFalse(self.examine(edit, old=edit)[1])
        self.assertTrue(self.examine(edit.replace("checkbox", "text_edit_singleline"), old=edit)[1])

    def test_workspace_tabs_wizard_pages_and_the_shared_editors_need_coverage(self):
        for kind in ("ErpTab", "SheetTab", "TubePanel", "StockPage", "Section", "Step"):
            old = f"enum {kind} {{\n    First,\n}}"
            new = old.replace("First,", "First,\n    Another,")
            self.assertTrue(self.examine(new, old=old)[1], kind)
            linked = new.replace("    Another,", "    // ui-check part-drawing\n    Another,")
            self.assertFalse(self.examine(linked, old=old)[1], kind)
        self.assertTrue(policy.affected([("app/src/engine/setup.rs", old, new)], {"setup-welcome"})[2])
        for call in ("widgets::value_row", "widgets::picker_row", "widgets::pick_list", "design::filtered_picker"):
            marked = "// ui-check part-drawing nest\nfn panel() {\n    " + call + "(ui, field);\n}"
            self.assertTrue(self.examine(marked)[1])
            self.assertFalse(self.examine(marked, tests={"nest"})[1])

    def test_interaction_test_must_drive_input_and_check_its_effect(self):
        source = "#[test]\nfn nest() {\n    ui.click();\n    assert!(sheet.nested());\n}"
        def changed(old, new):
            return policy.changed_tests([("app/src/editor.rs", old, new)])
        self.assertEqual(changed("", source), {"nest"})
        self.assertFalse(changed("", source.replace("ui.click();", "")))
        self.assertFalse(changed("", source.replace("assert!", "ignore!")))
        self.assertFalse(changed(source, source))
        self.assertFalse(self.examine(source)[1])

    def test_style_advice_is_local_and_leaves_drawing_colors_alone(self):
        color = "Color32::from_rgb(8, 9, 10)"
        other = "FontId::proportional(18.0)\nui.menu_button(title, menu);\nWindow::new(title);"
        self.assertEqual(len(self.examine(color + "\n" + other)[2]), 4)
        self.assertFalse(self.examine("fn paint_sheet() {\n" + color + "\n}")[2])
        self.assertFalse(self.examine("#[cfg(test)]\nmod tests {\n    " + color + "\n}")[2])
        self.assertFalse(self.examine(color, old=color)[2])
        justified = "// ui-style Matches the current material swatch\n" + color
        self.assertEqual(len(self.examine(justified + "\n" + color)[2]), 1)
        self.assertTrue(self.examine("// ui-style ignore\n" + color)[2])

    def test_non_ui_diff_and_targeted_plan(self):
        rows = {"tube-part", "jobs-explorer", "erp-mapping", "settings-machines"}
        self.assertFalse(policy.affected([("README.md", "", "")], rows)[0])
        result = policy.affected([("app/src/settings_ui.rs", "", "")], rows)
        self.assertTrue(result[0])
        self.assertEqual(result[1], {"settings-machines", "erp-mapping"})
        shared = policy.affected([("app/src/design.rs", "", "")],
                                 rows | {"recovery-save", "stock-remove", "recovery-file"})
        self.assertEqual(shared[1], {"recovery-save", "stock-remove", "recovery-file"})

    def test_style_warnings_link_both_the_call_site_and_the_reusable_design(self):
        repo = "https://example.com/repo/blob/current"
        for source in ("Color32::BLACK", "Window::new(title)"):
            warning = self.examine(source)[2][0]
            linked = policy.linked_entry(warning, repo)
            self.assertIn(repo + "/app/src/editor.rs#L1", linked)
            self.assertIn(repo + "/" + warning.split()[-1], linked)


class Host(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.home = Path(temp.name)
        self.out = self.home / "frame.png"
        self.binary = self.home / "nestpro"
        self.binary.touch()

    def test_disposable_working_directory_never_inherits_a_token_or_old_data(self):
        with patch.dict(os.environ, FULCRUM_API_TOKEN="unused", GITHUB_TOKEN="unused",
                        USERNAME="unused", NESTPRO_FAKE_RELEASES="unused"):
            env = cases.environment(self.home)
            self.assertNotIn("unused", env.values())
        with cases.disposable() as folder:
            (folder / "data").touch()
            with cases.disposable() as concurrent:
                self.assertNotEqual(folder, concurrent)
                self.assertFalse((concurrent / "data").exists())
            self.assertTrue((folder / "data").exists())
        self.assertFalse(folder.exists())
        with cases.disposable() as again:
            self.assertNotEqual(again, folder)
            self.assertFalse((again / "data").exists())

    def test_runner_paths_must_not_appear_in_demo_evidence(self):
        def leak(command, *, cwd, **options):
            (cwd / "frame.png").write_bytes(b"frame")
            response = json.dumps({"state": "Shop", "actions": [], "text": [str(cwd / "Backups")]})
            return subprocess.CompletedProcess(command, 0, response, "")
        with patch("cases.subprocess.run", side_effect=leak):
            for flags in (dict(check="scan"), dict(png=self.out), dict(check="stock", png=self.out)):
                with self.assertRaisesRegex(RuntimeError, "temporary folder"):
                    cases.demo(self.binary, [], **flags)
                self.assertFalse(self.out.exists())

    def test_import_dates_only_change_on_the_disposable_copies(self):
        root = self.home / "target"
        drawings = root / "examples/drawings"
        drawings.mkdir(parents=True)
        source = drawings / "DEMO-PLATE.dxf"
        source.write_bytes(b"demo")
        os.utime(source, (1_700_000_000, 1_700_000_000))
        for path in ("tools/ux-shots.sh", "tools/ui/releases.json"):
            (root / path).parent.mkdir(parents=True, exist_ok=True)
            (root / path).touch()

        def inspect(command, *, cwd, **options):
            copy = cwd.parent / "examples/drawings" / source.name
            self.assertEqual(copy.read_bytes(), source.read_bytes())
            self.assertEqual(copy.stat().st_mtime, 1_794_216_000)
            return subprocess.CompletedProcess(command, 0, '{"actions":[]}', "")

        with patch("cases.subprocess.run", side_effect=inspect):
            cases.demo(self.binary, ["--import=../examples/drawings"], check="scan", root=root)
        self.assertEqual(source.stat().st_mtime, 1_700_000_000)

    @unittest.skipUnless(sys.platform.startswith("linux"), "the Linux gallery uses Xvfb")
    def test_shot_script_cannot_report_yesterdays_frame_or_a_failed_process(self):
        # Exercise the real pipeline and cleanup without a compiler or a display.
        tools = self.home / "tools"
        tools.mkdir()
        shot = tools / "shot.sh"
        shutil.copyfile(cases.ROOT / "tools/shot.sh", shot)
        cargo = self.home / ".cargo/bin/cargo"
        binary = self.home / "app/target/debug/nestpro"
        for executable in (cargo, binary):
            executable.parent.mkdir(parents=True)
            executable.touch(mode=0o755)
        cargo.write_text("#!/bin/sh\nexit 0\n")
        output = self.home / "new folder/frame.png"
        def run(script):
            binary.write_text("#!/bin/sh\n" + script + "\n")
            env = {**os.environ, "HOME": str(self.home), "TMPDIR": str(self.home),
                   "SHOT_DISPLAY": ":999", "LANTEK_DIR": str(self.home / "no-install")}
            return subprocess.run(["bash", str(shot), str(output)], cwd=self.home, env=env,
                                  capture_output=True, timeout=10)
        result = run('echo fresh > "$2"')
        self.assertEqual(result.returncode, 0, result.stderr)
        for script in ("exit 0", 'echo bad > "$2"; exit 7'):
            self.assertNotEqual(run(script).returncode, 0)
            self.assertEqual(output.read_text().strip(), "fresh")
            self.assertFalse(list(self.home.glob("tmp.*")))

    def test_exit_timeout_stale_frame_missing_state_and_missing_frame(self):
        def fake(command, **kw):
            self.assertEqual(Path(kw["cwd"]).name, "app")
            (kw["cwd"] / "frame.png").write_bytes(b"frame")
            return subprocess.CompletedProcess(command, 0, "", "")
        with patch("cases.subprocess.run", side_effect=fake):
            with self.assertRaisesRegex(RuntimeError, "native scene state"):
                cases.demo(self.binary, [], png=self.out)
            self.out.write_bytes(b"old")
            with self.assertRaises(FileExistsError):
                cases.demo(self.binary, [], png=self.out)
            self.assertEqual(self.out.read_bytes(), b"old")
        for code, message in ((9, "exited 9"), (0, "without writing")):
            with patch("cases.subprocess.run", return_value=subprocess.CompletedProcess(
                    [], code, "", "")):
                with self.assertRaisesRegex(RuntimeError, message):
                    cases.demo(self.binary, [], png=self.out)
        with patch("cases.subprocess.run", side_effect=subprocess.TimeoutExpired([], 120)):
            with self.assertRaisesRegex(RuntimeError, "120 seconds"):
                cases.demo(self.binary, [], png=self.out)

    def test_empty_or_wrong_interaction_fails(self):
        for value in ({"actions": []}, {"actions": ["Click"], "tested": "other"}):
            with patch("desktop.demo", return_value=value):
                _, result = desktop.check(self.binary, [], "tube", "tube")
                self.assertTrue(result["issues"])

    def test_malformed_keyboard_inventory_becomes_a_case_failure(self):
        scan = {"actions": [], "targets": [], "clipped": 0, "inputs": 1}
        for change in ({"targets": [{}]}, {"targets": None}, {"inputs": -1},
                       {"issues": "failed"}, {"clipped": 0.5}, {"actions": [None]}):
            with patch("desktop.demo", return_value={**scan, **change}):
                _, result = desktop.check(self.binary, [], "scan", "Layout")
                self.assertTrue(result["runner"] and result["issues"], change)

    def test_stale_directory_is_rejected(self):
        args = ["--binary", str(self.binary), "--profile", "compact", "--out", str(self.home)]
        with self.assertRaises(FileExistsError):
            desktop.options(args)

    def test_reference_key_and_repeat(self):
        self.assertEqual(len({tuple(cache_key(*args)) for args in [
            ("desktop", "a", "mesa"), ("compact", "a", "mesa"),
            ("desktop", "b", "mesa"), ("desktop", "a", "other")]}), 4)
        host = Frames(SimpleNamespace(profile="desktop", before=None, out=self.home,
                                      binary=self.binary))
        with patch("frames.demo", return_value={"state": "wrong"}):
            with self.assertRaises(WrongScreen):
                host.capture([], verify.CONTROLS, self.out)
        with patch.object(host, "capture"), patch("frames.compare", return_value={
                "pixels": 1, "bounds": [1, 2, 2, 3]}):
            with self.assertRaises(Unstable):
                host.repeat([], verify.CONTROLS, self.out)

    def test_replay_keeps_the_first_failure_and_checks_its_actions_and_viewport(self):
        row = {"name": "tube-part", "checks": [], "issues": []}
        outcome = {"actions": ["Click Bars"], "size": [900, 600], "tested": "tube"}
        desktop.record(row, "Tube", outcome, [], "tube")
        self.assertFalse(row["replay"]["failed"])
        failure = dict(outcome, issues=["unexpected focus"], focus="Nest")
        with patch("builtins.print"):
            desktop.record(row, "Keyboard", failure, ["--ui-optional"], "key:123")
            desktop.record(row, "Other", failure, [], "key:456")
        request = row["replay"]
        self.assertEqual((request["command"], request["args"]), ("key:123", ["--ui-optional"]))
        host = Frames(SimpleNamespace(profile="desktop", before=None, out=self.home,
                                      binary=self.binary))
        with patch("frames.demo", return_value=failure), patch("frames.compare") as compare:
            host.replay("tube-part", request)
            self.assertEqual(compare.call_args.args[1], cases.Display(900, 600, 1, ()))
        for changed in ({"issues": []}, {"focus": "Other"}, {"actions": []}, {"size": [1, 1]}):
            with patch("frames.demo", return_value={**failure, **changed}):
                with self.assertRaises(Unstable):
                    host.replay("tube-part", request)

    def test_cached_frames_are_bound_to_revision_display_renderer_contents_and_state(self):
        name = "controls-gallery"
        cache = self.home / "cache"
        cache.mkdir()
        source = cache / (name + ".png")
        source.write_bytes(b"original demo")
        state = dict(state="Controls", dark=False, scale=1, selection=[], popup_open=False,
                     visible=["Apply", "Find part", "Keep remnant"],
                     selected=["Sheet nests"], text=["Invalid size"])
        opt = SimpleNamespace(profile="desktop", before=self.binary, reference=cases.ROOT,
                              cache=cache, out=self.home / "report", binary=self.binary,
                              revision="trusted", renderer="mesa", full=False)
        index = {"key": cache_key(opt.profile, opt.revision, opt.renderer),
                 "cases": {name: {"sha256": digest(source), "state": state}}}
        manifest = cache / "frames.json"
        manifest.write_text(json.dumps(index))
        for field, stale in (("revision", "old"), ("profile", "xl"), ("renderer", "other")):
            self.assertFalse(Frames(SimpleNamespace(**{**vars(opt), field: stale})).cached)
        host = Frames(opt)
        self.assertIn(name, host.cached)
        with patch.object(host, "capture", return_value=state) as capture, \
             patch("frames.compare", return_value={"pixels": 0}):
            result = {}
            host.measure(name, [], verify.CONTROLS, result)
            self.assertEqual(capture.call_count, 1)
            self.assertEqual(result["difference"]["pixels"], 0)
            self.assertEqual((opt.out / "before" / source.name).read_bytes(), source.read_bytes())
            host.cached[name]["state"]["dark"] = True
            with self.assertRaisesRegex(ValueError, "cached target"):
                host.measure(name, [], verify.CONTROLS, {})
            host.cached[name]["state"]["dark"] = False
            source.write_bytes(b"other demo")
            with self.assertRaisesRegex(ValueError, "cached target"):
                host.measure(name, [], verify.CONTROLS, {})


class Approval(unittest.TestCase):
    def setUp(self):
        self.author = dict(type="User", id=9)
        self.admin = dict(self.author, permissions=dict(admin=True))
        self.head = "a1" * 20
        self.pr = dict(number=8, user=self.author, base=dict(repo=dict(id=7), sha="target"),
                       head=dict(repo=dict(id=7), sha=self.head))
        self.command = f"/desktop-signoff {self.head}"
        self.comment = dict(id=123, user=self.author, body=self.command)

    def test_solo_requires_the_only_human_collaborator_to_be_the_author_and_admin(self):
        bot = dict(id=2, type="Bot")
        with patch("review.github_items") as fetch:
            fetch.return_value = [bot, self.admin]
            self.assertTrue(review.solo_maintainer(self.pr, []))
            fetch.assert_called_once_with("collaborators")
            for people in ([], [bot], [self.author], [dict(self.admin, id=10)],
                           [dict(self.admin, permissions=dict(admin=False))],
                           [self.admin, dict(type="User", id=10)], [self.admin, {}]):
                fetch.return_value = people
                self.assertFalse(review.solo_maintainer(self.pr, []), people)
            fetch.reset_mock()
            for invalid in (dict(user=bot), dict(user=dict(id=9)),
                            dict(head=dict(repo=None, sha=self.head)),
                            dict(head=dict(repo=dict(id=8), sha=self.head)),
                            dict(head=dict(repo=dict(id=7), sha=self.head[:7]))):
                self.assertFalse(review.solo_maintainer({**self.pr, **invalid}, []))
            objection = dict(user=dict(type="User", id=42), state="CHANGES_REQUESTED")
            self.assertFalse(review.solo_maintainer(self.pr, [objection]))
            fetch.assert_not_called()
            fetch.return_value = [self.admin]
            self.assertTrue(review.solo_maintainer(
                self.pr, [objection, dict(objection, state="DISMISSED")]))

    def test_solo_requires_a_standalone_command_by_the_author_for_this_revision(self):
        with patch("review.github_items") as fetch:
            for bad in (dict(user=None), dict(user=dict(id=9, type="Bot")),
                        dict(user=dict(id=10, type="User")), dict(performed_via_github_app={"id": 2}),
                        dict(body=None), dict(body=self.command[:-1]), dict(body="> " + self.command),
                        dict(body=self.command + "\nother text"), dict(body="/desktop-signoff " + "b" * 40)):
                fetch.return_value = [dict(self.comment, **bad)]
                self.assertIsNone(review.signoff_comment(self.pr), bad)
            revoke = dict(self.comment, id=124, body=f"/desktop-revoke {self.head}")
            fetch.return_value = [self.comment, revoke]
            self.assertIsNone(review.signoff_comment(self.pr))
            fetch.return_value = [self.comment, revoke, dict(self.comment, id=125),
                                  dict(revoke, user=dict(id=42, type="User"))]
            self.assertEqual(review.signoff_comment(self.pr), 125)
            fetch.assert_called_with("issues/8/comments")

    def test_collaborator_lookup_checks_all_pages_and_fails_closed(self):
        first = [self.admin] + [dict(id=i, type="Bot") for i in range(100, 199)]
        last = [dict(id=42, type="User")]
        replies = [BytesIO(json.dumps(page).encode()) for page in (first, last, {"error": 403})]
        with patch.dict(os.environ, GITHUB_API_URL="https://example.com", GITHUB_TOKEN="demo",
                        GITHUB_REPOSITORY="example/repo"), patch("review.urlopen", side_effect=replies) as api:
            self.assertFalse(review.solo_maintainer(self.pr, []))
            self.assertTrue(api.call_args.args[0].full_url.endswith("/collaborators?per_page=100&page=2"))
            with self.assertRaises(ValueError):
                review.solo_maintainer(self.pr, [])

    def test_solo_signoff_is_checked_only_after_validation_and_logged(self):
        with tempfile.TemporaryDirectory() as temp:
            event, note = Path(temp) / "event", Path(temp) / "note"
            event.write_text(json.dumps({"pull_request": self.pr}))
            responses = {"pulls/8/reviews": [], "collaborators": [self.admin], "issues/8/comments": []}
            with patch.dict(os.environ, GITHUB_EVENT_PATH=str(event), GITHUB_SHA="merge",
                            GITHUB_STEP_SUMMARY=str(note)), redirect_stdout(StringIO()), \
                 patch("review.sys.argv", ["review.py", temp]), \
                 patch("review.github_items", side_effect=responses.__getitem__) as fetch, \
                 patch("review.validate", return_value=["xl/stock-list"]) as validate:
                self.assertEqual(review.main(), 1)
                self.assertIn(self.command, note.read_text())
                responses["issues/8/comments"].append(self.comment)
                self.assertEqual(review.main(), 0)
                self.assertIn("PR comment 123", note.read_text())
                fetch.reset_mock()
                validate.side_effect = ValueError("stale desktop plan")
                with self.assertRaisesRegex(ValueError, "stale desktop plan"):
                    review.main()
                fetch.assert_not_called()

    def test_only_changed_pull_requests_ask_for_an_approval_and_explain_how_to_rerun(self):
        pr = {"number": 8, "user": {"id": 9}, "base": {"sha": "target"}, "head": {"sha": "branch"}}
        good = dict(state="APPROVED", user=dict(type="User", id=42),
                    commit_id="branch", author_association="MEMBER")
        with tempfile.TemporaryDirectory() as temp:
            event, note = Path(temp) / "event", Path(temp) / "note"
            event.write_text(json.dumps({"pull_request": pr}))
            with patch.dict(os.environ, GITHUB_EVENT_PATH=str(event), GITHUB_SHA="merge",
                            GITHUB_STEP_SUMMARY=str(note)), redirect_stdout(StringIO()), \
                 patch("review.sys.argv", ["review.py", temp]), patch("review.reviews") as fetch, \
                 patch("review.validate", return_value=[]) as validate:
                self.assertEqual(review.main(), 0)
                validate.assert_called_with(Path(temp), "target", full=False, candidate="merge")
                fetch.assert_not_called()
                validate.return_value = ["xl/stock-list"]
                fetch.return_value = []
                self.assertEqual(review.main(), 1)
                self.assertIn("re-run", note.read_text())
                fetch.return_value = [good]
                self.assertEqual(review.main(), 0)
                fetch.assert_called_with(8)
                # A tag, schedule or manual run has no PR to approve.
                fetch.reset_mock()
                event.write_text("{}")
                self.assertEqual(review.main(), 0)
                validate.assert_called_with(Path(temp), "merge", full=True, candidate="merge")
                fetch.assert_not_called()

    def test_review_history_includes_later_objections_on_another_page(self):
        vote = dict(state="APPROVED", user=dict(type="User", id=42),
                    commit_id="branch", author_association="MEMBER")
        first = [vote] + [dict(vote, state="COMMENTED")] * 99
        last = [dict(vote, state="CHANGES_REQUESTED")]
        replies = [BytesIO(json.dumps(data).encode()) for data in (first, last)]
        with patch.dict(os.environ, GITHUB_API_URL="https://example.com", GITHUB_TOKEN="demo",
                        GITHUB_REPOSITORY="example/repo"), patch("review.urlopen", side_effect=replies) as api:
            self.assertFalse(review.approved(review.reviews(8), 9, "branch"))
            self.assertEqual(api.call_count, 2)
            self.assertTrue(api.call_args.args[0].full_url.endswith("/pulls/8/reviews?per_page=100&page=2"))

    def test_latest_verdict_must_be_a_trusted_non_author_on_the_current_head(self):
        good = dict(state="APPROVED", user=dict(type="User", id=42),
                    commit_id="current", author_association="COLLABORATOR")
        self.assertTrue(review.approved([good], 1, "current"))
        self.assertFalse(review.approved([good], 42, "current"))
        self.assertFalse(review.approved([good], 1, "next"))
        for state in ("DISMISSED", "CHANGES_REQUESTED"):
            self.assertFalse(review.approved([good, {**good, "state": state}], 1, "current"))
        for invalid in (dict(user=None), dict(user=dict(id=2, type="Bot")),
                        dict(author_association="CONTRIBUTOR"), dict(state="COMMENTED")):
            self.assertFalse(review.approved([{**good, **invalid}], 1, "current"))

    def test_aggregate_rejects_skips_missing_images_and_stale_revisions(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            plan = dict(revision="target", candidate="", errors=[], jobs={}, interactions={})
            for profile, count in review.PROFILES.items():
                path = folder / ("desktop-status-" + profile) / "status.json"
                path.parent.mkdir()
                plan["jobs"][profile] = sorted(f"scene-{i}" for i in range(count))
                tasks = {} if profile == "windows" else {"scene-1": ["stock", "last"]}
                plan["interactions"][profile] = tasks
                value = dict(profile=profile, revision="target", candidate="", full=True, failed=0,
                             headless=False, scenes=count, frames=count, flows=2 if tasks else 0,
                             interactions=tasks, tradeoffs=0,
                             completed=plan["jobs"][profile], comparisons=0,
                             revealed=1, ribbon=1, form=1, review=[], changed=0)
                path.write_text(json.dumps(value))
            (folder / "desktop-plan").mkdir()
            (folder / "desktop-plan/plan.json").write_text(json.dumps(plan))
            self.assertFalse(review.validate(folder, "target", full=True))
            desktop_path = folder / "desktop-status-desktop/status.json"
            desktop_result = json.loads(desktop_path.read_text())
            wrong = {**desktop_result, "interactions": {"scene-1": ["stock", "different"]}}
            desktop_path.write_text(json.dumps(wrong))
            with self.assertRaisesRegex(ValueError, "desktop"):
                review.validate(folder, "target", full=True)
            desktop_path.write_text(json.dumps(desktop_result))
            with self.assertRaisesRegex(ValueError, "plan"):
                review.validate(folder, "target", full=True, candidate="other")
            for field, bad in [("headless", True), ("revision", "other"), ("scenes", 0),
                               ("candidate", "other"), ("changed", 1), ("review", ["unknown"]),
                               ("flows", 42), ("interactions", {"scene-1": ["last"]}), ("tradeoffs", 1),
                               ("review", ["scene-1", "scene-1"]),
                               ("frames", 1), ("failed", 1), ("completed", []),
                               ("completed", ["wrong"] * count)]:
                path.write_text(json.dumps({**value, field: bad}))
                with self.assertRaises(ValueError):
                    review.validate(folder, "target", full=True)
            path.unlink()
            with self.assertRaises(FileNotFoundError):
                review.validate(folder, "target", full=True)

    def test_lost_drawing_area_needs_review_even_for_an_identical_image(self):
        row = {"difference": {"pixels": 0}, "metrics": [{"name": "Drawing area", "review": True}]}
        self.assertFalse(report.changed(row))
        self.assertTrue(report.review(row))
        self.assertIn("Review", report.change_label(row))

    def test_offline_report_escapes_labels_and_keeps_exact_differences(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            opt = SimpleNamespace(out=root, before=True, revision="target", renderer="mesa",
                                  headless=False, profile="xl", full=False)
            row = dict(name="tube-part", issues=[], flows=1, image=True, checks=[],
                       revealed=2, metrics=[], state="</script><script>bad",
                       difference=dict(pixels=1, bounds=[0, 0, 1, 1]))
            with patch.dict(os.environ, GITHUB_STEP_SUMMARY=""), patch("builtins.print"):
                status = report.publish(opt, {"tube-part": row}, Counter(), False)
            self.assertEqual(status["review"], ["tube-part"])
            self.assertNotIn("</script><script>bad", (root / "index.html").read_text())
            self.assertIn("1 × 1", (root / "summary.md").read_text())
