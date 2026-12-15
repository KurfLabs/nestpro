"""What each desktop case must show, regardless of its pixels."""
from dataclasses import dataclass
from pathlib import Path
import re

from cases import DISPLAYS, HERE, SAMPLE, SMOKE, cases

PROFILES = {"desktop": "d", "compact": "c", "xl": "x"}
# Reference dimensions, in points, after subtracting the actual view controls.
# A smaller area calls for review, even when the complete frame still fits.
DRAWING = {
    "desktop": {"sheets-home": (1136, 521), "part-drawing": (1184, 671), "tube-part": (840, 357)},
    "compact": {"sheets-home": (596, 321), "part-drawing": (644, 471), "tube-part": (590, 335)},
    "xl": {"sheets-home": (388, 209), "part-drawing": (436, 253), "tube-part": (382, 117)},
}
ACTIONS = {"find-part": 3, "equipment": 4, "find-bar": 3}
MEASURES = {"orders": "equipment", "find-part": "find-part", "tube": "find-bar"}
FLOWS = {
    "sheets-home": "mixed", "sheets-sheet": "material", "sheets-program": "program",
    "part-drawing": "find-part", "erp-waiting": "orders", "stock-list": "stock",
    "tube-part": "tube", "recovery-save": "unsaved",
}
# As well as every Settings page, check the end of questions and reviews.
QUESTIONS = frozenset("""
stock-remove stock-committed setup-ownership tube-bar-review tube-selected tube-program tube-held
sheets-export sheets-export-issues sheets-export-spacing recovery-close recovery-save recovery-product
recovery-in-use recovery-in-use-warning recovery-reload recovery-material recovery-file
recovery-technology recovery-movement recovery-confirm-restore recovery-takeover
updates-warning updates-rollback
""".split())


@dataclass(frozen=True)
class Expect:
    displays: str
    state: str
    popup: bool
    selection: frozenset[str]
    landmarks: tuple[str, ...]

    def check(self, result, profile, *, native=False):
        errors = []
        display = DISPLAYS[profile]
        if result.get("state") != self.state:
            errors.append(f"expected {self.state}, reached {result.get('state')}")
        if result.get("popup_open") is not self.popup:
            errors.append("expected an open picker" if self.popup else "unexpected picker")
        if result.get("dark") is not ("--dark" in display.flags):
            errors.append("wrong theme")
        if abs(result.get("scale", 0) - display.scale) > 0.001:
            errors.append(f"expected scale {display.scale}, got {result.get('scale')}")
        if missing := self.selection.difference(result.get("selection", [])):
            errors.append(f"missing state {sorted(missing)}")
        if not native:
            # The native pass checks the dimensions of the decoded PNG.
            if result.get("size") != [display.width, display.height]:
                errors.append(f"expected {display.width} × {display.height}, got {result.get('size')}")
            if not result.get("inputs"):
                errors.append("no accessible controls")
            if not isinstance(result.get("targets"), list) or "clipped" not in result:
                errors.append("keyboard targets were not inspected")
        for token in self.landmarks:
            op, term = token[0], token[1:]
            field = {"=": "visible", "+": "selected", "@": "open", "~": "text", "*": "text"}[op]
            values = result.get(field, [])
            if not (any(term in t for t in values) if op == "*" else term in values):
                errors.append(f"missing {field} · {term}")
        return errors


CONTROLS = Expect("dcx", "Controls", False, frozenset(),
                  ("=Apply", "=Find part", "=Keep remnant", "+Sheet nests", "~Invalid size"))


def registry(path=HERE / "scenes.tsv"):
    rows = {}
    for number, line in enumerate(Path(path).read_text(encoding="utf-8").splitlines(), 1):
        if line.startswith("#"):
            continue
        name, displays, state, popup, selection, landmarks = line.split("\t")
        tokens = tuple(landmarks.split("|"))
        if (name in rows or not re.fullmatch("[a-z]+(-[a-z0-9]+)+", name) or
                not displays or not re.fullmatch("d?c?x?", displays) or not state or
                popup not in ("0", "1") or not selection or
                any(len(t) < 2 or t[0] not in "=+@~*" for t in tokens)):
            raise ValueError(f"{path}:{number} invalid or duplicate case {name!r}")
        tags = frozenset() if selection == "-" else frozenset(selection.split())
        rows[name] = Expect(displays, state, popup == "1", tags, tokens)
    return rows


def inventory(rows, fixtures, previous=None):
    """Both sides must change together. Look for deletions on the trusted side too."""
    errors = []
    if len(SAMPLE) < 24 or len(rows) < 289:
        errors.append("desktop inventory fell below 289 cases or 24 sample cases")
    for profile, key in PROFILES.items():
        wanted = {name for name, row in rows.items() if key in row.displays}
        seen = set(fixtures[profile])
        if absent := wanted - seen:
            errors.append(f"{profile} skipped {sorted(absent)}")
        if new := seen - wanted:
            errors.append(f"{profile} needs a named expectation for {sorted(new)}")
        if previous and (removed := set(previous[profile]) - seen):
            errors.append(f"{profile} removed from target branch {sorted(removed)}")
        if missing := (SAMPLE | SMOKE | FLOWS.keys() | QUESTIONS) - seen:
            errors.append(f"{profile} lost required cases {sorted(missing)}")
    if sum(map(len, fixtures.values())) < 850:
        errors.append("fewer than 850 applicable layouts")
    return errors


def work(profile, *, full=False, extra=(), only=None, fixtures=None):
    all_cases = fixtures if fixtures is not None else cases(profile)
    if only:
        required = {only}
    elif profile == "windows":
        required = SMOKE
    elif full:
        required = set(all_cases)
    else:
        required = SAMPLE | set(FLOWS) | set(extra).intersection(all_cases)
    planned = {n: args for n, args in all_cases.items() if n in required}
    if (not only or only == "controls-gallery") and profile != "windows":
        planned["controls-gallery"] = ["--ui-review", "--ui-components", *DISPLAYS[profile].flags]
    if not planned:
        raise ValueError(f"no applicable case for {profile} · {only}")
    return planned


def validate_plan(plan, profile, scheduled, revision, candidate):
    """A lost plan or silently skipped scene must not turn into a sample run."""
    if plan["errors"] or plan["candidate"] != candidate or (revision and plan["revision"] != revision):
        raise ValueError("invalid or stale desktop plan")
    if sorted(scheduled) != plan["jobs"][profile]:
        raise ValueError(f"{profile} scheduled scenes do not match the desktop plan")


def interactions(profile, name, expected):
    if profile == "windows":
        return []
    tests = []
    if name in FLOWS and not (name == "sheets-sheet" and profile == "desktop"):
        tests.append(FLOWS[name])
    if name in QUESTIONS or "/Settings:" in expected.state:
        tests.append("last")
    return tests


def metrics(profile, name, scan, steps, reference=None):
    reference = reference or {}
    values = []
    if default := DRAWING.get(profile, {}).get(name):
        ref = reference.get("drawing", default)
        w, h = scan["drawing"]
        if len(ref) != 2 or any(type(v) is not int or v <= 0 for v in (w, h, *ref)):
            raise ValueError(f"{name} has no usable drawing area")
        values.append({"name": "Drawing area", "reference": f"{ref[0]} × {ref[1]}",
                       "source": "target" if "drawing" in reference else "design",
                       "current": f"{w} × {h}", "review": w * h < ref[0] * ref[1]})
    for action, result in steps.items():
        metric = MEASURES.get(action)
        if metric and not result.get("issues"):
            current = result["metrics"][metric]
            ref = reference.get(metric, ACTIONS[metric])
            if any(type(v) is not int or v < 1 for v in (ref, current)):
                raise ValueError(f"{name} returned no usable action count")
            values.append({"name": metric + " actions", "reference": ref,
                           "source": "target" if metric in reference else "design",
                           "current": current, "review": current > ref})
    return values
