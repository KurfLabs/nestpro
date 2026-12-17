#!/usr/bin/env python3
"""Exercise real desktop fixtures. See docs/desktop-checks.md for CI and local use."""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess
import sys

from cases import DISPLAYS, demo
from frames import Frames, Unstable, WrongScreen
from keyboard import OPTIONAL, RIBBONS, triggers
from verify import CONTROLS, DRAWING, FLOWS, MEASURES, interactions, metrics, registry, validate_plan, work
import report

# Existing minimums, by profile. A missing target must not make a run greener.
MINIMUM = {
    "desktop": ((70, 43), (234, 193)),
    "compact": ((75, 41), (243, 186)),
    "xl": ((79, 40), (245, 180)),
}


def options(argv=None):
    parse = argparse.ArgumentParser(description=__doc__)
    parse.add_argument("--profile", required=True, choices=DISPLAYS)
    parse.add_argument("--binary", type=Path, required=True)
    parse.add_argument("--out", type=Path, required=True, help="a new directory")
    parse.add_argument("--jobs", type=int, default=2)
    which = parse.add_mutually_exclusive_group()
    which.add_argument("--full", action="store_true")
    which.add_argument("--only", help="one scene for local reproduction")
    parse.add_argument("--plan", type=Path, help="extra screens selected by policy.py")
    parse.add_argument("--headless", action="store_true", help="local layout and input checks only")
    parse.add_argument("--before", type=Path, help="desktop binary from the target branch")
    parse.add_argument("--reference", type=Path, help="target checkout for cases and fixtures")
    parse.add_argument("--cache", type=Path, help="read-only target frames from a trusted run")
    parse.add_argument("--revision", default="", help="target SHA, current SHA for a full run")
    parse.add_argument("--renderer", default="", help="Linux renderer identity for cached frames")
    opt = parse.parse_args(argv)
    if bool(opt.before) != bool(opt.reference):
        parse.error("provide both --before and --reference")
    if opt.cache and not (opt.before and opt.revision and opt.renderer):
        parse.error("a cache needs a target revision, renderer and reference build")
    if opt.jobs < 1 or (opt.before and (opt.headless or opt.profile == "windows")):
        parse.error("invalid concurrency or comparison mode")
    for arg in ("binary", "before", "reference"):
        if path := getattr(opt, arg):
            setattr(opt, arg, path.resolve(strict=True))
    opt.out = opt.out.resolve()
    opt.out.mkdir(parents=True)
    return opt


def fail(row, kind, phase, reasons, details=None):
    details = details or {}
    row["issues"].append({"kind": kind, "phase": phase, "reasons": reasons,
                          "actions": details.get("actions", []), "focus": details.get("focus")})
    if len(row["issues"]) == 1:
        print(f"{row['name']} · {kind} · {phase} · {reasons[0][:320]}", flush=True)


def check(binary, args, command, label, *, target=None):
    try:
        result = demo(binary, args, check=command)
        for field in ("actions", "issues"):
            items = result.get(field, [] if field == "issues" else None)
            if not isinstance(items, list) or not all(isinstance(v, str) and v for v in items):
                raise ValueError(f"invalid {field} in desktop response")
        if command == "scan":
            # Fail only this case if the host stops reporting a usable
            # target. Don't abort the whole keyboard sweep before publishing.
            for item in result["targets"]:
                if (not all(isinstance(item[key], str) and item[key]
                            for key in ("id", "owner", "role", "layer", "kind", "name"))
                        or type(item["visible"]) is not bool):
                    raise ValueError("invalid keyboard target")
            for field in ("clipped", "inputs"):
                if type(result[field]) is not int or result[field] < 0:
                    raise ValueError(f"invalid {field} count")
        if command != "scan" and not result.get("issues"):
            if result.get("tested") != (target or command) or not result["actions"]:
                raise ValueError(f"expected {target or command}, got {result.get('tested')}")
        return label, result
    except (OSError, KeyError, TypeError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
        return label, {"runner": True, "issues": [str(exc)], "actions": []}


def record(row, label, result, args, command, extra=()):
    row["checks"].append({"label": label, "actions": result["actions"],
                          "focus": result.get("focus")})
    if issues := result.get("issues", []) + list(extra):
        fail(row, "runner" if result.get("runner") else "regression", label, issues, result)
    # Keep one reproducible end state per scene. A failure takes precedence
    # over the ordinary job, stock or bar result.
    if not result.get("runner") and (issues or command in FLOWS.values()):
        if "replay" not in row or (issues and not row["replay"]["failed"]):
            row["replay"] = dict(phase=label, args=args, command=command, result=result,
                                 failed=bool(issues))


def reference_metrics(frames, name):
    """Keep an improvement on the target branch as the next point of comparison."""
    if not frames or frames.legacy or name not in frames.baseline:
        return {}
    values = {}
    opt = frames.options
    args = frames.baseline[name]
    if name in DRAWING[opt.profile]:
        scan = demo(opt.before, args, root=opt.reference, check="scan")
        if errors := frames.expected[name].check(scan, opt.profile):
            raise ValueError("wrong target for drawing measurement · " + " · ".join(errors))
        values["drawing"] = scan["drawing"]
    action = FLOWS.get(name)
    if metric := MEASURES.get(action):
        result = demo(opt.before, action_args(args, action), root=opt.reference, check=action)
        if result.get("issues") or result.get("tested") != action or not result.get("actions"):
            raise ValueError(f"target could not complete {action} · {result.get('issues')}")
        values[metric] = result["metrics"][metric]
    return values


def action_args(args, action):
    return args + (["--tube-clean"] if action == "tube" else [])


def inspect_case(opt, name, args, expected, row, frames):
    scans = {}
    for optional in ([False, True] if name in OPTIONAL else [False]):
        flags = args + (["--ui-optional"] if optional else [])
        label = "Layout with optional commands" if optional else "Layout"
        _, scan = check(opt.binary, flags, "scan", label)
        if scan.get("runner"):
            record(row, label, scan, flags, "scan")
            continue
        errors = expected.check(scan, opt.profile)
        if name in RIBBONS and not scan.get("targets"):
            errors.append("all ribbon triggers disappeared")
        record(row, label, scan, flags, "scan", errors)
        if "targets" in scan:
            scans[name, optional] = scan
        if not optional:
            row["state"] = scan["state"]
            row["selection"] = scan["selection"]
            row["labels"] = scan["visible"]
            row["inputs"] = scan["inputs"]
            row["clipped"] = scan["clipped"]
        if scan.get("clipped"):
            label = "Reveal hidden controls" + (" with optional commands" if optional else "")
            _, reach = check(opt.binary, flags, "reach", label)
            errors = []
            if not reach.get("issues") and reach["reached"] != scan["clipped"]:
                errors.append(f"reached {reach['reached']} of {scan['clipped']} controls")
            record(row, label, reach, flags, "reach", errors)
            row["revealed"] += reach.get("reached", 0)
    steps = {}
    for action in interactions(opt.profile, name, expected):
        flags = action_args(args, action)
        label, result = check(opt.binary, flags, action, action)
        record(row, label, result, flags, action)
        steps[action] = result
    row["flows"] = len(steps)
    row["interactions"] = [name for name, result in steps.items() if not result.get("issues")]
    if scan := scans.get((name, False)):
        row["metrics"] = metrics(opt.profile, name, scan, steps, reference_metrics(frames, name))
    return scans


def keyboard(opt, pool, scans, rows):
    if opt.profile == "windows":
        return Counter()
    planned = list(triggers(scans))

    def exercise(t):
        args = rows[t.scene]["flags"] + (["--ui-optional"] if t.optional else [])
        label = f"{t.category} · {t.control}" + (" · optional" if t.optional else "")
        return check(opt.binary, args, "key:" + t.key, label, target=t.control)

    counts = Counter()
    print(f"Testing {len(planned)} keyboard paths", flush=True)
    for t, (label, result) in zip(planned, pool.map(exercise, planned), strict=True):
        counts[t.category] += 1
        row = rows[t.scene]
        flags = row["flags"] + (["--ui-optional"] if t.optional else [])
        record(row, label, result, flags, "key:" + t.key)
    if not opt.only:
        for category, least in zip(("ribbon", "form"), MINIMUM[opt.profile][int(opt.full)]):
            if counts[category] < least:
                fail(rows["jobs-explorer"], "coverage", "Keyboard inventory",
                     [f"{category} tests fell below {least} to {counts[category]}"])
    return counts


def run(opt):
    plan = json.loads(opt.plan.read_text(encoding="utf-8")) if opt.plan else None
    scheduled = work(opt.profile, full=opt.full, only=opt.only, extra=plan["extra"] if opt.plan else ())
    if opt.plan:
        validate_plan(plan, opt.profile, scheduled, opt.revision, os.getenv("GITHUB_SHA", ""))
    expected = registry()
    expected["controls-gallery"] = CONTROLS
    frames = None if opt.headless else Frames(opt)
    rows = {n: {"name": n, "flags": args, "issues": [], "checks": [], "metrics": [],
                "flows": 0, "revealed": 0} for n, args in scheduled.items()}
    print(f"{report.total(len(rows), 'desktop scene')} · {DISPLAYS[opt.profile].description()}", flush=True)

    def inspect(name):
        row = rows[name]
        try:
            return inspect_case(opt, name, scheduled[name], expected[name], row, frames)
        except (KeyError, ValueError, TypeError, OSError, RuntimeError, subprocess.SubprocessError) as exc:
            fail(row, "runner", "Invalid layout or interaction data", [str(exc)])
            return {}

    def capture(name):
        row = rows[name]
        try:
            frames.measure(name, scheduled[name], expected[name], row)
        except Unstable as exc:
            fail(row, "unstable", "Repeat capture", [str(exc)])
        except WrongScreen as exc:
            fail(row, "regression", "Native capture", [str(exc)])
        except (OSError, KeyError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
            fail(row, "runner", "Native capture", [str(exc)])
        if replay := row.pop("replay", None):
            try:
                frames.replay(name, replay)
                row["outcome"] = ("At failure" if replay["failed"] else "After input") + " · " + replay["phase"]
            except Unstable as exc:
                fail(row, "unstable", "Replay " + replay["phase"], [str(exc)])
            except (OSError, KeyError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
                fail(row, "runner", "Replay " + replay["phase"], [str(exc)])

    scans = {}
    with ThreadPoolExecutor(max_workers=opt.jobs) as pool:
        for i, batch in enumerate(pool.map(inspect, rows), 1):
            scans.update(batch)
            if i % 20 == 0:
                print(f"Inspected {i} of {len(rows)}", flush=True)
        counts = keyboard(opt, pool, scans, rows)
        if frames:
            print("Capturing native frames", flush=True)
            for i, _ in enumerate(pool.map(capture, rows), 1):
                if i % 10 == 0:
                    print(f"Captured {i} of {len(rows)}", flush=True)
    if opt.headless:
        for row in rows.values():
            row.pop("replay", None)
    status = report.publish(opt, rows, counts, bool(frames and frames.legacy))
    if status["failed"]:
        return 1
    if opt.full and frames and not opt.before and opt.revision and opt.renderer:
        frames.index(rows)
    return 0


if __name__ == "__main__":
    sys.exit(run(options()))
