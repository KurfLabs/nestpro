"""Native captures and comparison against the exact target revision."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess

from cases import DISPLAYS, ROOT, Display, bootstrap, cases, demo, environment
from verify import CONTROLS, registry


class Unstable(ValueError):
    """Two independent captures of a single revision differ."""


class WrongScreen(ValueError):
    """The window opened but did not show the requested scene."""


def compare(binary, display, before, after, diff):
    """Count decoded pixels including a change as small as one focus marker."""
    # A decoder can return all pixels before the final chunk has arrived.
    # Check both ends even for a frame loaded from the trusted cache.
    for path in (before, after):
        if path:
            with path.open("rb") as stream:
                if stream.read(8) != b"\x89PNG\r\n\x1a\n" or path.stat().st_size < 20:
                    raise ValueError("invalid PNG header")
                stream.seek(-12, 2)
                if stream.read() != b"\0\0\0\0IEND\xaeB\x60\x82":
                    raise ValueError("missing or corrupt PNG end marker")
    diff.parent.mkdir(exist_ok=True, parents=True)
    pair = {"before": str(before) if before else None, "after": str(after),
            "diff": str(diff), "size": [display.width, display.height]}
    run = subprocess.run([str(binary), "--ui-compare"], input=json.dumps(pair) + "\n",
                         env=environment(diff.parent.resolve()), capture_output=True,
                         encoding="utf-8", timeout=45, check=True)
    result = json.loads(run.stdout)
    if "error" in result:
        raise ValueError(result["error"])
    if before:
        count = result.get("pixels")
        if type(count) is not int or not 0 <= count <= display.width * display.height:
            raise ValueError("no valid comparison returned")
        if count and (len(result.get("bounds", [])) != 4 or not diff.is_file()):
            raise ValueError("missing highlighted difference")
    elif result.get("new") is not True:
        raise ValueError("no image validation returned")
    return result


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def cache_key(profile, revision, renderer):
    display = DISPLAYS[profile]
    return [revision, renderer, profile, display.description()]


class Frames:
    def __init__(self, options):
        self.options = options
        self.profile = options.profile
        self.display = DISPLAYS[self.profile]
        self.baseline = {}
        self.legacy = False
        self.cached = {}
        if options.before:
            self.legacy = bootstrap(options.reference)
            self.baseline = cases(self.profile, options.reference)
            if not self.legacy:
                self.baseline["controls-gallery"] = [
                    "--ui-review", "--ui-components", *self.display.flags]
                self.expected = registry(options.reference / "tools/ui/scenes.tsv")
                self.expected["controls-gallery"] = CONTROLS
            if not self.legacy and options.cache and (options.cache / "frames.json").is_file():
                index = json.loads((options.cache / "frames.json").read_text(encoding="utf-8"))
                key = cache_key(self.profile, options.revision, options.renderer)
                if index["key"] == key:
                    self.cached = index["cases"]

    def capture(self, name, args, expected, dest, *, base=False):
        opt = self.options
        subject = "Target" if base else "Candidate"
        state = demo(opt.before if base else opt.binary, args, png=dest,
                     root=opt.reference if base else ROOT, key=self.profile + "/" + name)
        if base and self.legacy:
            return None
        if errors := expected.check(state, self.profile, native=True):
            raise WrongScreen(f"{subject} · " + " · ".join(errors))
        return state

    def repeat(self, name, args, expected, first, *, base=False):
        opt = self.options
        side = "target" if base else "candidate"
        second = opt.out / ("repeat-" + side) / first.name
        self.capture(name, args, expected, second, base=base)
        diff = opt.out / ("unstable-" + side) / first.name
        result = compare(opt.binary, self.display, first, second, diff)
        if result["pixels"]:
            raise Unstable(f"{side} changed on repeat · {result['pixels']:,} pixels "
                           f"within {result['bounds']}")
        second.unlink()

    def measure(self, name, args, expected, row):
        opt = self.options
        after = opt.out / "after" / (name + ".png")
        before = None
        state = self.capture(name, args, expected, after)
        row["native"] = state
        if name in self.baseline:
            before = opt.out / "before" / after.name
            previous = None if self.legacy else self.expected[name]
            if name in self.cached:
                item = self.cached[name]
                source = opt.cache / before.name
                if digest(source) != item["sha256"] or previous.check(
                        item["state"], self.profile, native=True):
                    raise ValueError("invalid cached target frame or state")
                before.parent.mkdir(exist_ok=True, parents=True)
                shutil.copyfile(source, before)
            else:
                self.capture(name, self.baseline[name], previous, before, base=True)
        change = compare(opt.binary, self.display, before, after, opt.out / "diff" / after.name)
        # Nightly captures must repeat. A PR can reuse an exact match.
        # A new or changed scene needs a second, independent rendering.
        if self.profile != "windows" and (opt.full or change.get("pixels") != 0):
            self.repeat(name, args, expected, after)
            if before and not self.legacy and name not in self.cached:
                self.repeat(name, self.baseline[name], previous, before, base=True)
        if opt.before:
            row["difference"] = change
        row["image"] = True

    def replay(self, name, request):
        # Some interactions resize the window. Use the observed final dimensions.
        dest = self.options.out / "action" / (name + ".png")
        first = request["result"]
        result = demo(self.options.binary, request["args"], check=request["command"], png=dest)
        for key in ("tested", "issues", "actions", "focus", "state", "selection", "metrics",
                    "reached", "size"):
            if first.get(key) != result.get(key):
                raise Unstable(f"interaction changed on replay · {key}")
        display = Display(*first["size"], 1, ())
        compare(self.options.binary, display, None, dest, dest.with_suffix(".diff.png"))

    def index(self, rows):
        """Called only after the full suite and the repeat pass both succeed.
        The workflow saves this directory only on the trusted default branch.
        """
        opt = self.options
        folder = opt.out / "after"
        entries = {name: {"sha256": digest(folder / (name + ".png")), "state": row["native"]}
                   for name, row in rows.items()}
        key = cache_key(self.profile, opt.revision, opt.renderer)
        (folder / "frames.json").write_text(json.dumps({"key": key, "cases": entries}),
                                            encoding="utf-8")
