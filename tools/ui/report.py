"""Offline, self-contained review index. Only demo PNGs are linked."""
from collections import Counter
import html
import json
import os
from pathlib import Path
from cases import HERE, DISPLAYS


def changed(row):
    diff = row.get("difference", {})
    return bool(diff.get("new") or diff.get("pixels"))


def review(row):
    return changed(row) or any(metric["review"] for metric in row["metrics"])


def total(n, noun):
    return f"{n} {noun}" + ("" if n == 1 else "s")


def summary(opt, rows, counts, legacy):
    failed = [row for row in rows if row["issues"]]
    problems = Counter(issue["kind"] for row in failed for issue in row["issues"])
    return {
        "profile": opt.profile, "display": DISPLAYS[opt.profile].description(),
        "scenes": len(rows), "frames": sum(bool(r.get("image")) for r in rows),
        "completed": sorted(r["name"] for r in rows if r.get("image")),
        "comparisons": sum("difference" in r for r in rows),
        "ribbon": counts["ribbon"], "form": counts["form"],
        "interactions": {r["name"]: r["interactions"] for r in rows if r.get("interactions")},
        "flows": sum(r["flows"] for r in rows), "revealed": sum(r["revealed"] for r in rows),
        "failed": len(failed), "problems": problems,
        "changed": sum(changed(r) for r in rows),
        "tradeoffs": sum(m["review"] for r in rows for m in r["metrics"]),
        "review": [r["name"] for r in rows if review(r)],
        "legacy": legacy, "full": opt.full, "headless": opt.headless,
        "revision": opt.revision, "candidate": os.getenv("GITHUB_SHA", ""),
        "renderer": opt.renderer,
    }


def reproduce(opt, name):
    binary = "nestpro.exe" if opt.profile == "windows" else "nestpro"
    python = "python" if opt.profile == "windows" else "python3"
    command = (f"{python} -B tools/ui/desktop.py --profile {opt.profile} --only {name} "
               f"--binary app/target/debug/{binary} --out app/shots/repro-{opt.profile}-{name}")
    if opt.headless:
        command += " --headless"
    elif opt.before:
        command += " --reference ../reference --before ../reference/app/target/debug/nestpro"
    return command


def frame_links(out, name, outcome):
    links = {}
    for folder, label in (("before", "Target"), ("after", "Candidate"), ("diff", "Changed pixels"),
                          ("repeat-candidate", "Candidate repeat"), ("unstable-candidate", "Repeat difference"),
                          ("repeat-target", "Target repeat"), ("unstable-target", "Target difference"),
                          ("action", outcome)):
        path = Path(folder) / (name + ".png")
        if (out / path).is_file():
            links[label] = path.as_posix()
    return links


def change_label(row):
    diff = row.get("difference", {})
    if not changed(row) and review(row):
        return "Review task measurements"
    if diff.get("new"):
        return "New scene"
    if diff.get("pixels"):
        x, y, right, bottom = diff["bounds"]
        return f"{diff['pixels']:,} pixels · {right-x} × {bottom-y} at ({x}, {y})"
    if "difference" in row:
        return "Identical"
    return "Captured" if row.get("image") else "Layout only"


def markdown(status, rows):
    lines = [f"## Desktop · {status['display']}", "",
             f"{total(status['scenes'], 'scene')} · {total(status['frames'], 'validated image')} · "
             f"{total(status['ribbon'], 'ribbon path')} · {total(status['form'], 'form path')} · "
             f"{total(status['flows'], 'interaction')} · {total(status['revealed'], 'hidden control')} reached", "",
             f"**{status['failed']} failed · {total(status['changed'], 'visual change')} · "
             f"{total(status['tradeoffs'], 'measurement')} to review**", ""]
    if status["problems"]:
        lines.append(" · ".join(f"{kind} {n}" for kind, n in status["problems"].items()))
    if status["legacy"]:
        lines.append("The target predates the native state report and fixed demo clock. "
                     "Candidate captures were checked for repeatability.")
    if status["review"]:
        lines.append("Review the changed areas and task measurements in the desktop artifact.")
    lines.append("Extract the artifact and open **index.html** for full-size frames, "
                 "focus traces and reproduction commands.")
    metrics = [(r["name"], m) for r in rows for m in r["metrics"]]
    if metrics:
        lines += ["", "| Scene | Measure | Reference | Current |", "| --- | --- | --- | --- |"]
        for name, m in metrics:
            mark = " · review" if m["review"] else ""
            lines.append(f"| {name} | {m['name']} | {m['reference']} ({m['source']}) | {m['current']}{mark} |")
    interesting = [r for r in rows if r["issues"] or review(r)]
    if interesting:
        lines += ["", "| Scene | Result |", "| --- | --- |"]
    for row in interesting[:40]:
        label = change_label(row)
        if row["issues"]:
            first = row["issues"][0]
            label = f"{first['kind']} · {first['phase']} · {first['reasons'][0][:180]}"
        safe = html.escape(label).replace("|", "&#124;").replace("\n", " ")
        lines.append(f"| {row['name']} | {safe} |")
    if len(interesting) > 40:
        lines.append(f"\n{len(interesting)-40} more in the artifact.")
    return "\n".join(lines) + "\n"


def publish(opt, results, counts, legacy):
    rows = sorted(results.values(), key=lambda r: (not r["issues"], not review(r), r["name"]))
    status = summary(opt, rows, counts, legacy)
    for row in rows:
        name = row["name"]
        row.update(frames=frame_links(opt.out, name, row.get("outcome", "Unverified replay")),
                   reproduce=reproduce(opt, name),
                   change=change_label(row), review=review(row))
        if row["issues"]:
            print(row["reproduce"])
    data = json.dumps({"status": status, "rows": rows}, ensure_ascii=False)
    (opt.out / "report.json").write_text(data, encoding="utf-8")
    (opt.out / "status.json").write_text(json.dumps(status, indent=2), encoding="utf-8")
    template = (HERE / "report.html").read_text(encoding="utf-8")
    # Keep strings from the access tree out of executable markup.
    content = template.replace("<!--DATA-->", data.replace("<", r"\u003c"))
    (opt.out / "index.html").write_text(content, encoding="utf-8")
    note = markdown(status, rows)
    (opt.out / "summary.md").write_text(note, encoding="utf-8")
    if path := os.getenv("GITHUB_STEP_SUMMARY"):
        with open(path, "a", encoding="utf-8") as output:
            output.write(note)
    print(note.splitlines()[2], flush=True)
    print(f"{status['failed']} failed · {status['changed']} changed · {opt.out / 'index.html'}")
    return status
