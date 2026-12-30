#!/usr/bin/env python3
"""Inventory, coverage and style checks for changed desktop code."""
import argparse
from collections import Counter, defaultdict
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from urllib.parse import quote

from cases import ROOT, SMOKE, cases
from verify import FLOWS, PROFILES, QUESTIONS, interactions, inventory, registry, work

# Each entry expands to every applicable case for the affected area.
AREAS = {
    "agentsui": "settings", "arrange_ui": "sheets", "barsui": "tube",
    "bevelui": "part sheets",
    "cyclesui": "sheets part", "dbui": "files", "dropsui": "stock",
    "erpui": "erp", "feedbackui": "jobs", "grainui": "sheets part",
    "importui": "files", "inuseui": "recovery", "jobs": "jobs",
    "jobtree": "jobs", "libui": "files", "libtree": "files jobs",
    "measureui": "part", "partview": "part", "refreshui": "recovery",
    "rolloutui": "updates", "settings_ui": "settings erp", "setupui": "setup",
    "resizeui": "part", "sheetlistui": "stock sheets", "smoothui": "sheets", "stockui": "stock",
    "techui": "sheets part", "tubeui": "tube", "turnbar": "sheets",
    "leadmenu": "sheets part", "matpick": "sheets stock tube",
    "cutpanel": "files part", "orderpick": "part sheets", "ui_parts": "sheets",
    "cutoff": "sheets", "dbbrowse": "files", "dock": "jobs sheets", "drawing": "part",
    "ghost": "sheets", "jointpics": "part", "manual": "sheets", "radial": "sheets",
    "sheetsim": "sheets", "stockpics": "stock", "textedit": "part", "tubeoutput": "tube",
    "units": "settings", "view": "sheets part", "filewatch": "recovery",
}
SHELL = {"main", "design", "theme", "controls", "widgets", "startup", "settings"}
# Check *new* construction sites, not the historical inventory. Match the
# API, not the spelling of the label. Moving an existing button is fine.
SITES = {
    "window": r"\b(?:(?:Window|Modal)::new|design::(?:window|short_window|inspector|prompt|removal|form_popup)|widgets::ask)\s*\(",
    "control": r"\bSense::(?:(?:click|click_and_drag|drag)\s*\(|CLICK\b|DRAG\b)|\bimpl(?:<.*?>)?\s+(?:egui::)?Widget\s+for\b",
    "screen": r"\bfn\s+\w+_(?:screen|page|dialog|window)\s*(?:<[^>]+>\s*)?\(",
    "edit": (r"\.(?:changed|double_clicked|clicked|checkbox|radio_value|toggle_value|selectable_value|text_edit_singleline|text_edit_multiline)\s*\("
             r"|\b(?:DragValue|Slider)::new\s*\(|\bTextEdit::(?:singleline|multiline)\s*\("
             r"|\b(?:widgets::(?:picker_row|pick_list|value_row)|design::filtered_picker)\s*\("),
}
STYLE = {
    "color": (r"\bColor32::(?:from_\w+\([^)]*|[A-Z_]{3,})|\b(?:egui::)?hex_color!\([^)]*",
              "Use a semantic color in app/src/theme.rs"),
    "type": (r"(?:FontId::(?:new|proportional|monospace)\(|\.size\()\s*\d+(?:\.\d+)?",
             "Use heading, caption or secondary in app/src/design.rs"),
    "menu": (r"\.(?:menu_button|context_menu)\s*\(|\bPopup::(?:new|menu)\(",
             "Use menu or command_items in app/src/design.rs"),
    "dialog": (r"(?:Window|Modal)::new\s*\(", "Use window or prompt in app/src/design.rs"),
}
DRAWING = re.compile(r"(?:draw|paint|render|simulate|swatch|quality|simulation|material_color|cut_color|part_color)(?:_|$)")
LINK = re.compile(r"//\s*ui-check\s+([a-z0-9-]+)(?:\s+([a-zA-Z_]\w*))?\s*$")
FUNCTION = re.compile(r"\bfn\s+([a-zA-Z_]\w*)\s*(?:<|\()")


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT).decode("utf-8")


def default_base():
    for ref in ("origin/main", "main"):
        if subprocess.run(["git", "rev-parse", "--verify", "--quiet", ref],
                          cwd=ROOT, stdout=subprocess.DEVNULL).returncode == 0:
            return git("merge-base", "HEAD", ref).strip()
    return "HEAD"


def sources(base):
    names = set(git("diff", "--name-only", "--no-renames", "-z", base).split("\0"))
    names.update(git("ls-files", "--others", "--exclude-standard", "-z").split("\0"))
    names.discard("")
    tracked = set(git("ls-tree", "-r", "--name-only", "-z", base).split("\0"))
    for name in sorted(names):
        if name.startswith("app/src/") and name.endswith(".rs"):
            old = git("show", f"{base}:{name}") if name in tracked else ""
            path = ROOT / name
            yield name, old, path.read_text(encoding="utf-8-sig") if path.is_file() else ""
        else:
            yield name, "", ""


def items(text):
    """Track function scope and exclude Rust test modules and unit tests."""
    function, enum, skip_indent, skip = "", None, None, False
    for n, line in enumerate(text.splitlines(), 1):
        code = line.split("//", 1)[0].rstrip()
        trimmed = code.strip()
        indent = len(code) - len(code.lstrip())
        if skip_indent is not None:
            if indent == skip_indent and trimmed.startswith("}"):
                skip_indent = None
            continue
        if trimmed in ("#[test]", "#[cfg(test)]"):
            skip = True
            continue
        if skip and trimmed and not trimmed.startswith("#"):
            skip = False
            if "{" in trimmed and not trimmed.endswith("}"):
                skip_indent = indent
            continue
        if match := FUNCTION.search(code):
            function = match[1]
            enum = None
        if match := re.search(r"\benum\s+(\w*(?:Screen|Section|Step|Tab|Page|Panel|Dialog)|Workspace)\b", code):
            enum = function = match[1]
        elif enum:
            if trimmed.startswith("}"):
                enum = None
            elif variant := re.match(r"([A-Z]\w*)\s*[,({]", trimmed):
                yield function, "screen", n, variant[1]
        for kind, pattern in SITES.items():
            for found in re.finditer(pattern, code):
                # Replacing a checkbox with a text editor changes the input
                # path even if the total number of editors stays the same.
                key = found[0].strip(". (") if kind == "edit" else ""
                yield function, kind, n, key
        for kind, (pattern, _) in STYLE.items():
            for found in re.finditer(pattern, code):
                yield function, kind, n, found[0]


def changed_tests(changes):
    """Only tests or real desktop workflows added or extended in this diff."""
    tests = set()
    for path, old, new in changes:
        if not new:
            continue
        # Keep the body so renaming an unrelated, unchanged test is insufficient.
        for match in re.finditer(r"(?m)^([ \t]*)(?:pub(?:\(\w+\))?\s+)?fn\s+(\w+)\b[^\n]*\{", new):
            indent, name = match.groups()
            end = re.search(r"(?m)^" + indent + r"\}", new[match.end():])
            body = new[match.end():match.end()+end.start()] if end else ""
            test = new[:match.start()].rstrip().endswith("#[test]")
            flow = (path == "app/src/ui_checks/flows.rs"
                    and name.replace("_", "-") in FLOWS.values())
            drives_input = re.search(
                r"\.(?:click|pointer|press|key|focus|frame|shortcut|step|run_ui|interact|type_text|space)\("
                r"|\b(?:Event::|RawInput\b|run_frame\(|run_ui\()", body)
            if ((test or flow) and body.strip() and body not in old and drives_input
                    and re.search(r"\b(?:assert\w*!|require\()", body)):
                tests.add(name)
    return tests


def examine(path, old, new, scenes, tests):
    """Return named examples, blocking errors and advisory style findings."""
    stem = Path(path).stem
    before = Counter((fn, kind, key) for fn, kind, _, key in items(old))
    lines = new.splitlines()
    examples, errors, warnings = set(), [], []
    functions = defaultdict(list)
    current = ""
    for n, line in enumerate(lines, 1):
        if match := FUNCTION.search(line.split("//", 1)[0]):
            current = match[1]
        if link := LINK.search(line):
            following = FUNCTION.search(lines[n]) if n < len(lines) else None
            functions[following[1] if following else current].append((n, *link.groups()))
    required = {}
    for fn, kind, n, key in items(new):
        site = fn, kind, key
        if before[site]:
            before[site] -= 1
            continue
        if kind in STYLE:
            if (kind == "color" and (stem in {"theme", "view", "stockpics", "simulation"}
                                     or DRAWING.match(fn))):
                continue
            if kind in {"dialog", "menu"} and stem == "design":
                continue
            if any(re.search(r"//\s*ui-style\s+\S+\s+\S+\s+\S+", s)
                   for s in lines[max(0, n-2):n]):
                continue
            warnings.append(f"{path}:{n} · {STYLE[kind][1]}")
        else:
            required.setdefault((fn, kind, key), n)
    for (fn, kind, key), n in required.items():
        # Put the annotation in the changed function or directly above it.
        links = list(functions[fn])
        for line in lines[max(0, n-3):n]:
            if link := LINK.search(line):
                links.append((n, *link.groups()))
        valid = {scene for _, scene, test in links
                 if scene in scenes and (kind != "edit" or test in tests)}
        if valid:
            examples.update(valid)
        else:
            suffix = " and a new or extended interaction test" if kind == "edit" else ""
            errors.append(f"{path}:{n} · {fn} {key or kind} needs a named scene{suffix} "
                          "(see docs/desktop-checks.md)")
    return examples, errors, warnings


def affected(changes, rows):
    tests = changed_tests(changes)
    areas, extra = set(), set()
    errors, warnings = [], []
    active = False
    for path, old, new in changes:
        if path.startswith(("tools/ui/", "examples/drawings/", "app/assets/",
                            "app/src/ui_checks/")) or path in {
                ".github/workflows/desktop.yml", "tools/shot.sh", "tools/ux-shots.sh",
                "app/Cargo.toml", "app/Cargo.lock", "app/build.rs"}:
            active = True
            continue
        if not path.startswith("app/src/") or not path.endswith(".rs"):
            continue
        stem = Path(path).stem
        # The setup wizard's pages are defined alongside its state machine.
        if path == "app/src/engine/setup.rs":
            areas.add("setup")
        elif stem not in AREAS and stem not in SHELL and not re.search(
                r"\b(?:egui|eframe|Ui|design::|RichText|Widget|Color32)\b", old + new):
            continue
        active = True
        areas.update(AREAS.get(stem, "").split())
        if stem in {"design", "widgets"}:
            extra.update(QUESTIONS.intersection(rows))
            areas.add("recovery")
        examples, missing, drift = examine(path, old, new, rows, tests)
        extra.update(examples)
        errors.extend(missing)
        warnings.extend(drift)
    extra.update(n for n in rows if n.split("-")[0] in areas)
    return active, extra, errors, warnings


def plan(base, *, full=False):
    rows = registry()
    current = {p: cases(p) for p in PROFILES}
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        (root / "tools").mkdir()
        script = git("show", f"{base}:tools/ux-shots.sh")
        (root / "tools/ux-shots.sh").write_bytes(script.encode())
        previous = {p: cases(p, root) for p in PROFILES}
    active, extra, errors, warnings = affected(list(sources(base)), rows)
    errors += inventory(rows, current, previous)
    for profile, group in current.items():
        extra.update(n for n, args in group.items() if args != previous[profile].get(n))
    if "tools/ui/scenes.tsv" in git("ls-tree", "-r", "--name-only", base, "tools/ui"):
        prior = git("show", f"{base}:tools/ui/scenes.tsv").splitlines()
        old = {s.split("\t")[0]: s for s in prior}
        for line in (ROOT / "tools/ui/scenes.tsv").read_text(encoding="utf-8").splitlines():
            name = line.split("\t")[0]
            if name in rows and old.get(name) != line:
                extra.add(name)
    jobs = {p: sorted(work(p, full=full, extra=extra, fixtures=group))
            for p, group in current.items()}
    jobs["windows"] = sorted(SMOKE)
    tasks = {p: {name: actions for name in names
                 if name in rows and (actions := interactions(p, name, rows[name]))}
             for p, names in jobs.items()}
    # Pull requests build the merge revision, not just the author's branch.
    # A rerun must never combine results from two different merges.
    return {"revision": base, "candidate": os.getenv("GITHUB_SHA", ""), "jobs": jobs,
            "interactions": tasks,
            "active": active or bool(extra), "extra": sorted(extra), "errors": errors,
            "warnings": warnings, "scenes": len(rows), "layouts": sum(map(len, current.values()))}


def linked_entry(entry, repo):
    """Link the construction site and the shared implementation in CI."""
    match = re.fullmatch(r"(app/src/[\w./-]+\.rs):(\d+) · (.*)", entry)
    if not repo or not match:
        return entry
    path, line, detail = match.groups()
    site = f"[{path}:{line}]({repo}/{quote(path)}#L{line})"
    for guide in ("app/src/theme.rs", "app/src/design.rs", "docs/desktop-checks.md"):
        detail = detail.replace(guide, f"[{guide}]({repo}/{guide})")
    return f"{site} · {detail}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--full", action="store_true")
    args = parser.parse_args()
    base = git("rev-parse", "--verify", "--end-of-options",
               (args.base or default_base()) + "^{commit}").strip()
    result = plan(base, full=args.full)
    if args.out:
        args.out.write_text(json.dumps(result, indent=2), encoding="utf-8")
    print(f"{result['scenes']} scenes · {result['layouts']} layouts · "
          f"{len(result['extra'])} affected cases")
    for level in ("errors", "warnings"):
        for message in result[level]:
            print(f"{level[:-1]} · {message}")
    if output := os.getenv("GITHUB_OUTPUT"):
        with open(output, "a", encoding="utf-8") as file:
            print("active=" + json.dumps(result["active"]), file=file)
    if summary := os.getenv("GITHUB_STEP_SUMMARY"):
        repo = ""
        if os.getenv("GITHUB_REPOSITORY"):
            repo = (f"{os.environ['GITHUB_SERVER_URL']}/{os.environ['GITHUB_REPOSITORY']}"
                    f"/blob/{os.environ['GITHUB_SHA']}")
        with open(summary, "a", encoding="utf-8") as file:
            print("## Desktop coverage\n", file=file)
            print(f"{result['scenes']} named scenes · {result['layouts']} applicable layouts\n", file=file)
            if result["active"] or args.full:
                print("Planned views including shared controls\n", file=file)
                print(" · ".join(f"{profile} {len(views)}" for profile, views in
                                 result["jobs"].items()) + "\n", file=file)
            else:
                print("No desktop changes. The rendering jobs can be skipped.\n", file=file)
            for level in ("errors", "warnings"):
                if result[level]:
                    print(f"### {level.title()}\n", file=file)
                    for entry in result[level][:50]:
                        print("- " + linked_entry(entry, repo), file=file)
    return int(bool(result["errors"]))


if __name__ == "__main__":
    sys.exit(main())
