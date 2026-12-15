"""Desktop fixtures shared by the layout, interaction and native screenshot checks."""
from contextlib import contextmanager
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
DRAWING_TIME = 1_794_216_000  # 2026-11-09 09:20 UTC, the desktop review clock.
SAMPLE = frozenset("""
jobs-explorer jobs-options sheets-export-issues sheets-home sheets-material
part-contours part-joints tube-bar-review tube-bars tube-part files-database-jobs
files-import stock-list stock-remove settings-appearance settings-find settings-machines
settings-sizes erp-connector erp-queue erp-waiting setup-welcome recovery-save updates-notes
""".split())
SMOKE = frozenset("""
jobs-explorer sheets-home sheets-material part-joints tube-part tube-bars tube-bar-review
settings-appearance erp-connector stock-remove
""".split())


@dataclass(frozen=True)
class Display:
    width: int
    height: int
    scale: float
    flags: tuple[str, ...]

    def description(self):
        theme = "dark" if "--dark" in self.flags else "light"
        return f"{self.width} × {self.height} at {self.scale:.0%}, {theme}"


DISPLAYS = {
    "desktop": Display(1440, 880, 1, ()),
    "compact": Display(900, 680, 1, ("--narrow", "--dark")),
    "xl": Display(900, 600, 1.3, ("--extra-large",)),
    "windows": Display(1920, 1200, 2, ("--ui-2x",)),
}


# The first comparison target shipped the same scene functions but only
# --list. Only adapt that exact script. All newer targets must speak --cases.
BOOTSTRAP = "1cc26c8e430ba1294ea2c60e7ba35c1e538aeb05f8d58f4603f158c73dc858a8"


def bootstrap(root):
    return hashlib.sha256((root / "tools/ux-shots.sh").read_bytes()).hexdigest() == BOOTSTRAP


def cases(profile, root=ROOT, *, names_only=False):
    """Use Git Bash on Windows, without going through the Windows shell or WSL."""
    display = DISPLAYS[profile]
    bash = "bash"
    if os.name == "nt":
        git = shutil.which("git")
        if not git:
            raise RuntimeError("Install Git for Windows to list desktop fixtures")
        # git.exe can live in cmd or mingw64/bin. Avoid the WSL launcher.
        shell = next((p / "bin/bash.exe" for p in Path(git).parents
                      if (p / "bin/bash.exe").is_file()), None)
        if not shell:
            raise RuntimeError("Git Bash was not found beside git.exe")
        bash = str(shell)
    mode = "--list" if names_only else "--cases"
    script = (root / "tools/ux-shots.sh").read_text(encoding="utf-8")
    if not names_only and root != ROOT and bootstrap(root):
        script = script.replace("run=\n", "run=.\n").replace(
            'if $list; then echo "$name"; return; fi', r'''
            local base=()
            case "$group" in jobs|sheets|part|tube) base=(--shop-demo=none) ;; esac
            printf '%s' "$name"
            printf '\t%s' "${flags[@]}" "${base[@]}" "$@"
            printf '\n'
            return''')
        mode = "--list"
    # Git Bash can truncate a long -c argument. Feed the whole script on
    # stdin as bytes so Windows cannot turn the normalized LF back into CRLF.
    command = [bash, "-s", "--", mode]
    command.extend(flag for flag in display.flags if flag != "--ui-2x")
    output = subprocess.check_output(command, cwd=root, input=script.encode("utf-8"))
    rows = output.decode("utf-8").splitlines()
    result = {}
    for row in rows:
        name, *args = row.split("\t")
        if not re.fullmatch("[a-z0-9]+(-[a-z0-9]+)+", name) or name in result:
            raise ValueError(f"invalid or duplicate desktop case {name!r}")
        if not names_only and (not args or args[0] != "--ui-review"):
            raise ValueError(f"{name} must use the isolated demo fixtures")
        if profile == "windows":
            args.append("--ui-2x")
        result[name] = args
    if missing := SAMPLE.difference(result):
        raise ValueError(f"{profile} is missing review cases {sorted(missing)}")
    return result


def environment(home):
    # Pass down only the display, platform runtime, locale and renderer.
    # Never forward credentials, release overrides, or a configured Library.
    keep = """PATH SYSTEMROOT WINDIR COMSPEC PATHEXT SystemDrive
              LD_LIBRARY_PATH LIBGL_DRIVERS_PATH __EGL_VENDOR_LIBRARY_FILENAMES
              VK_DRIVER_FILES VK_ICD_FILENAMES LP_NUM_THREADS FONTCONFIG_FILE
              WGPU_BACKEND WGPU_ADAPTER_NAME DISPLAY XAUTHORITY""".split()
    env = {k: os.environ[k] for k in keep if k in os.environ}
    env.update(dict.fromkeys(("USER", "USERNAME", "LOGNAME"), "Programmer"))
    env.update(dict.fromkeys(("TMPDIR", "TEMP", "TMP", "HOME", "USERPROFILE",
                              "APPDATA", "LOCALAPPDATA", "XDG_CONFIG_HOME",
                              "XDG_CACHE_HOME", "XDG_DATA_HOME", "XDG_RUNTIME_DIR"), str(home)))
    # All user-visible folders are inside this unique working directory.
    env.update(USERPROFILE="Home", APPDATA="Settings", XDG_CONFIG_HOME="Settings",
               NESTPRO_UI_FIXTURE="1")
    env.update(HOSTNAME="DEMO-PC", COMPUTERNAME="DEMO-PC", LANG="C.UTF-8", TZ="UTC",
               LANTEK_DIR=str(home / "no-install"))
    return env


@contextmanager
def disposable():
    # Give repeats different physical paths too. A folder leaking into
    # a label must not appear stable just because it was used twice.
    with tempfile.TemporaryDirectory(prefix="nestpro-ui-") as directory:
        yield Path(directory)


def demo(binary, args, *, check=None, png=None, root=ROOT):
    """A fresh, disposable home even for repeats of the very same frame."""
    if check is None and png is None:
        raise ValueError("request a headless check or a native image")
    legacy = root != ROOT and bootstrap(root)
    with disposable() as home:
        folder = str(home)
        app = home / "app"
        (app / "Library").mkdir(parents=True)
        (app / "Home").mkdir()
        (app / "Settings").mkdir()
        if any(arg.startswith("--import=../examples/") for arg in args):
            drawings = home / "examples" / "drawings"
            drawings.mkdir(parents=True)
            for source in (root / "examples" / "drawings").glob("DEMO-*.dxf"):
                # Import displays each file's modification date. Neither the
                # checkout time nor the time of this copy is part of the demo.
                drawing = shutil.copyfile(source, drawings / source.name)
                os.utime(drawing, (DRAWING_TIME, DRAWING_TIME))
        if legacy:
            script = (root / "tools/ux-shots.sh").read_text(encoding="utf-8")
            data = script.split("<<'RELEASES'\n")[1].split("\nRELEASES")[0]
            (app / "releases.json").write_text(data, encoding="utf-8")
        else:
            shutil.copyfile(root / "tools/ui/releases.json", app / "releases.json")
        # These paths are deliberately relative. They stay the same length in
        # the status bar on both hosts and the two revisions never share data.
        command = [str(binary.resolve()), "--screenshot", "frame.png", "--library-dir=Library", *args]
        if check is not None:
            command.append("--ui-check=" + check)
            if png is not None:
                command.append("--ui-snapshot")
        try:
            run = subprocess.run(command, cwd=app, env=environment(home), timeout=120,
                                 capture_output=True, encoding="utf-8", errors="replace")
        except subprocess.TimeoutExpired as exc:
            raise RuntimeError("the desktop did not finish in 120 seconds") from exc
        if run.returncode:
            error = (run.stderr + run.stdout)[-1200:].replace(folder, "DEMO")
            raise RuntimeError(f"desktop exited {run.returncode} · {error}")
        if not legacy and home.name in run.stdout:
            raise RuntimeError("a temporary folder name appeared in the desktop evidence")
        if check is not None:
            try:
                result = json.loads(run.stdout.splitlines()[-1])
            except (IndexError, ValueError) as exc:
                raise RuntimeError("desktop did not report the requested check") from exc
            if not isinstance(result, dict) or "actions" not in result:
                raise RuntimeError("incomplete desktop check")
            if png is None:
                return result
        frame = app / "frame.png"
        if not frame.is_file() or not frame.stat().st_size:
            raise RuntimeError("desktop exited without writing a new frame")
        if png.exists():
            raise FileExistsError(f"refusing to replace earlier evidence {png}")
        png.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(frame, png)
        if check is not None:
            return result
        if legacy:
            return None
        try:
            state = json.loads(run.stdout.splitlines()[-1])
        except (IndexError, ValueError) as exc:
            raise RuntimeError("missing native scene state at capture") from exc
        if not isinstance(state, dict) or "state" not in state:
            raise RuntimeError("invalid native scene state")
        return state
